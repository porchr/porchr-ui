//! 플러그인 `porchr.transcript.*`의 엔진 쪽: 그 메시지 블록으로 가기(`jump`, 다른 세션이면 그 세션의 그 메시지로), 미리 보기(`peek`),
//! 대화 창의 지금 블록(`current_block`).

use crate::keymap::WinName;
use crate::state::{Effect, UiState};

/// `current_block`의 블록 글 길이 (글자)
pub const BLOCK_TEXT_MAX: usize = 200;
/// `current_block`의 고른 글 길이 (글자)
pub const SELECTION_TEXT_MAX: usize = 1000;

/// 한 줄 글: 줄바꿈과 겹친 빈칸을 빈칸 하나로, 앞뒤 빈칸을 빼고, `max`글자까지 (넘치면 …)
pub fn one_line(s: &str, max: usize) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= max {
        return joined;
    }
    let mut out: String = joined.chars().take(max).collect();
    out.push('…');
    out
}

impl UiState {
    /// 그 메시지가 다른 세션에 있다: 그 세션으로 바꾸고 그 메시지로 간다 (세션 찾기의 Enter와 같은 길)
    fn jump_other(&mut self, sid: &str, seq: u64) -> Option<Effect> {
        if self.sessions.get(sid).is_none() {
            self.notify(t!("transcript_api.source_session_gone", id = crate::app::short_id(sid)));
            return None;
        }
        self.search_all_go(crate::search_all::seq_hit(sid, seq)).into_iter().next()
    }

    /// 그 메시지로: 대화 창으로 가서 그 블록 처음에 커서를 둔다 (뛰기 전 자리는 마크 `'`에)
    fn jump_to(&mut self, seq: u64) {
        let Some(i) = self.transcript.item_at_seq(seq) else {
            self.notify(t!("transcript_api.source_not_found"));
            return;
        };
        // 전에 미리 보던 블록이 아니라 지금 커서 자리에서 뛴다 (뛰기 전 자리가 맞게)
        self.peek = None;
        self.show_conversation();
        self.set_focus(WinName::TRANSCRIPT);
        self.reveal_block(i);
        self.body_jump(|s| {
            s.selected = i;
            if s.body_cursor() {
                s.body.goto_item(i);
            }
        });
    }

    /// 지금 블록 (플러그인 `porchr.transcript.current_block()`): (seq, 한 줄 글, 블록 번호).
    /// 대화 창에서 고른 범위가 있으면 그 글, 아니면 고른 블록의 첫 줄. 블록이 없으면 None
    pub fn current_block(&self) -> Option<(Option<u64>, String, usize)> {
        if self.transcript.items.is_empty() {
            return None;
        }
        // 고른 범위는 [a, b) (줄 단위면 끝 줄의 줄 끝까지)
        let picked = self
            .body
            .visual_range()
            .filter(|_| self.focus == WinName::TRANSCRIPT && self.body_cursor())
            .and_then(|(a, _, _)| Some((one_line(&self.body.visual_text()?, SELECTION_TEXT_MAX), self.body.item_of(a))));
        let (text, item) = match picked {
            Some(p) => p,
            None => {
                // 고른 블록이 그사이 자란 작업 과정에 들었으면 줄 있는 블록 (이 읽기는 대화 창의 동작을 지나지 않는다, porchr#62)
                let i = self.shown_block(self.selected.min(self.transcript.items.len() - 1));
                // 접힌 작업 과정 줄이거나 숨긴 작업 과정(porchr#62)이면 보인 글 대신 그 블록의 원문
                // (canvas window에 포커스가 있으면 대화 창 본문 버퍼는 바꿔 둔 것)
                let body = self.transcript_body();
                let shown = body.item_range(i).map(|(s, e)| body.text()[s..e].to_string()).filter(|_| !self.is_hidden(i));
                let src = shown.or_else(|| crate::view::item_source(&self.transcript.items[i], &self.cwd)).unwrap_or_default();
                let first = src.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
                (one_line(first, BLOCK_TEXT_MAX), i)
            }
        };
        Some((self.transcript.seqs.get(item).copied(), text, item))
    }

    /// 플러그인 `porchr.transcript.jump(seq)`: 그 메시지 블록으로
    pub fn transcript_goto(&mut self, seq: u64) {
        self.jump_to(seq);
    }

    /// 플러그인 `porchr.transcript.jump(seq, session)`: 다른 세션의 그 메시지로 (세션 찾기의 Enter와 같은 길).
    /// 그 세션이 목록에 없으면(지웠다) 알리기만
    pub fn transcript_goto_other(&mut self, session: &str, seq: u64) -> Vec<Effect> {
        self.jump_other(session, seq).into_iter().collect()
    }

    /// 플러그인 `porchr.transcript.peek(seq)`: 그 블록을 보이고 미리 보기 (대화 창만 그 블록으로 옮긴다)
    pub fn transcript_peek(&mut self, seq: u64) {
        match self.transcript.item_at_seq(seq) {
            Some(i) => {
                self.reveal_block(i);
                self.peek = Some(i);
            }
            None => self.notify(t!("transcript_api.source_not_found")),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::keymap::{Action, WinName};
    use crate::model::tests::{fixture, raw};
    use crate::state::{Effect, UiState};
    use porchr_proto::EventBody;

    fn state() -> UiState {
        let mut s = UiState::new("s".into(), "/w".into(), None);
        for ev in fixture("multiturn") {
            s.apply_event(&ev);
        }
        s
    }

    /// `/clear`: 대화의 이어짐 줄은 Enter로 그 세션에. 앞 세션 끝(`clearedTo`)과 새 세션 맨 앞(`clearedFrom`)
    #[test]
    fn clear_link_line_goes_to_the_other_session() {
        use porchr_proto::SessionCleared;
        let mut s = state();
        let next = s.transcript.last_seq + 1;
        s.apply_event(&raw(next, EventBody::SessionCleared(SessionCleared { cleared_to: Some("new-0001".into()), trigger: Some("clear".into()), ..Default::default() })));
        let last = s.transcript.items.len() - 1;
        assert_eq!(s.transcript.items[last].cleared_target(), Some("new-0001"));
        s.set_focus(WinName::TRANSCRIPT);
        s.selected = last;
        assert_eq!(s.handle(Action::BlockToggle), None, "가리키는 세션이 목록에 없으면(지웠다) 알리기만");
        s.sessions.set_all(vec![crate::sessions::tests::info("new-0001", porchr_proto::SessionState::Idle, 1, 1)]);
        assert_eq!(s.handle(Action::BlockToggle), Some(Effect::SwitchSession("new-0001".into())), "이어짐 줄의 Enter는 그 세션으로");
        assert_eq!(crate::view::item_source(&s.transcript.items[last], "/w").as_deref(), Some("new-0001"), "복사하면 세션 id");
        let mut t = crate::model::Transcript::default();
        t.apply(&raw(1, EventBody::SessionCleared(SessionCleared { cleared_from: Some("old-0001".into()), ..Default::default() })));
        assert_eq!(t.items[0].cleared_target(), Some("old-0001"), "새 세션 맨 앞 줄은 앞 세션으로");
        assert!(!t.items[0].foldable(), "접는 블록이 아니다");
    }

    /// fork: 이어짐 줄은 `/clear` 줄처럼 Enter로 그 세션에
    #[test]
    fn fork_link_line() {
        use porchr_proto::SessionForked;
        let mut t = crate::model::Transcript::default();
        t.apply(&raw(1, EventBody::SessionForked(SessionForked { forked_from: Some("aaaa0001".into()), ..Default::default() })));
        t.apply(&raw(2, EventBody::SessionForked(SessionForked { forked_to: Some("bbbb0002".into()), ..Default::default() })));
        assert_eq!((t.items[0].cleared_target(), t.items[1].cleared_target()), (Some("aaaa0001"), Some("bbbb0002")), "새 세션 맨 앞은 앞 세션, 앞 세션 끝은 새 세션");
        assert_eq!(crate::view::item_source(&t.items[0], "/w").as_deref(), Some("aaaa0001"), "복사하면 세션 id");
        assert!(!t.items[0].foldable());
    }

    /// 다른 세션의 메시지 (`porchr.transcript.jump(seq, session)`): 그 세션의 그 메시지로, 지운 세션이면 알리기만
    #[test]
    fn jump_to_a_message_of_the_session_before() {
        let mut s = state();
        let mut me = crate::sessions::tests::info("s", porchr_proto::SessionState::Idle, 1, 1);
        me.cleared_from = Some("old-0001".into());
        s.sessions.set_all(vec![me, crate::sessions::tests::info("old-0001", porchr_proto::SessionState::Exited, 0, 0)]);
        assert_eq!(s.transcript_goto_other("old-0001", 12), vec![Effect::SwitchSession("old-0001".into())]);
        assert_eq!(s.pending_hit.as_ref().map(|h| (h.session_id.as_str(), h.seq)), Some(("old-0001", Some(12))), "가서 그 seq로");
        s.pending_hit = None;
        assert!(s.transcript_goto_other("gone-0001", 3).is_empty(), "지운 세션이면 알리기만");
    }

    /// 그 메시지로 (`porchr.transcript.jump`)·미리 보기(`peek`): jump는 대화 창의 그 블록으로, peek는 대화 창만 옮긴다
    #[test]
    fn jump_and_peek_to_the_original_block() {
        let mut s = state();
        let users: Vec<usize> = s.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, crate::model::Item::User { .. })).map(|(i, _)| i).collect();
        let second = users[1];
        let seq = s.transcript.seqs[second];
        s.set_focus(WinName::INPUT);
        s.transcript_peek(seq);
        assert_eq!((s.peek, s.focus), (Some(second), WinName::INPUT), "peek는 대화 창만 옮긴다");
        s.transcript_goto(seq);
        assert_eq!((s.focus, s.selected, s.peek), (WinName::TRANSCRIPT, second, None), "jump는 대화 창의 그 블록으로");
        assert_eq!(s.transcript.turn_of(second), 2);
    }

    #[test]
    fn one_line_joins_and_cuts() {
        assert_eq!(super::one_line("  a\n b  c ", 10), "a b c");
        assert_eq!(super::one_line("가나다라마", 3), "가나다…");
    }
}
