//! 맥락 보드와 나머지 UI 상태를 잇는 엔진 쪽. 보드 창·더하기/고치기 창은 화면 플러그인이 그린다 (porchr-code의
//! board 플러그인: 동작 `board.*`). 여기서 하는 것: 코어가 보낸 보드를 받아 두기, 보드 데이터 동작의 확인 창(지우기), 원래 메시지로 가기·
//! 미리 보기(`porchr.transcript.jump`·`peek`, 다른 세션이면 그 세션의 그 메시지로), 대화 창의 지금 블록(`porchr.transcript.current_block`),
//! 세션 찾기의 보드 항목을 보드 플러그인에 여는 것(`board.show`). 앞 세션 보드에서 골라 가져오는 창은 화면 플러그인이 `porchr.fetch("board")`·
//! `porchr.ui.select`로 열고 고른 항목을 `board.copy{from, ids}`로 가져온다.

use crate::board::{one_line, BLOCK_TEXT_MAX, SELECTION_TEXT_MAX};
use crate::keymap::WinName;
use crate::overlay::Confirm;
use crate::state::{Effect, UiState};
use porchr_proto::{Board, SectionSource};

impl UiState {
    /// 코어가 보낸 보드 (`board.get`, `board.changed`). 보드 창 플러그인은 `on_ui("board")`로 다시 읽는다
    pub fn set_board(&mut self, board: Board) {
        self.board = Some(board);
        self.board_err = None;
    }

    /// 보드 창을 열고 그 항목에 커서를 둔다 (세션 찾기의 보드 항목): 보드 플러그인의 `board.show{id}`를 부른다. 보드는 세션에 붙을 때 읽어 두니,
    /// 없으면 읽지 못한 것이다: 알리고 그만둔다 (기다렸다가 나중에 포커스를 빼앗지 않게)
    pub(crate) fn board_show_item(&mut self, id: &str) {
        let Some(board) = self.board.as_ref() else {
            let why = self.board_err.clone().unwrap_or_else(|| t!("board_state.not_read_yet").into_owned());
            self.error(t!("board_state.show_item_failed", error = why));
            return;
        };
        if board.get(id).is_none() {
            self.notify(t!("board_state.no_item"));
            return;
        }
        self.component_calls.push(("board.show".into(), serde_json::json!({ "id": id }), false));
    }

    /// 보드 항목 지우기 확인 창 (플러그인 `board.item.remove{id}`): 예면 코어 `board.remove`. 보드에 없으면 알리기만
    pub(crate) fn confirm_board_remove(&mut self, id: &str) {
        let Some(i) = self.board.as_ref().and_then(|b| b.get(id)).cloned() else {
            self.notify(t!("board_state.no_item"));
            return;
        };
        self.open_confirm(Confirm {
            kind: "board_item",
            title: t!("board_state.delete_item_title").into_owned(),
            lines: vec![format!("· {}: {}", i.kind.title(porchr_client::lang::current()), i.text), String::new(), t!("board_state.delete_item_note").into_owned()],
            yes: vec![Effect::BoardRemove(i.id.clone())],
            ..Default::default()
        });
    }

    /// 이 세션의 칸 지우기 확인 창 (플러그인 `board.section.remove{name}`): 항목은 메모로. 기본 칸·설정 파일 칸은 알리기만
    pub(crate) fn confirm_section_remove(&mut self, name: &str) {
        let Some(board) = self.board.clone() else {
            self.notify(t!("board_state.not_loaded"));
            return;
        };
        let Some(sec) = crate::board::sections(&board).into_iter().find(|s| s.kind.name() == name) else {
            self.notify(t!("board_state.no_item"));
            return;
        };
        match sec.source {
            SectionSource::Builtin => self.warn(t!("board_state.builtin_no_delete")),
            SectionSource::Config => self.warn(t!("board_state.config_section_delete", title = sec.title)),
            _ => {
                let n = board.of_kind(&sec.kind).count();
                let what = if n > 0 { t!("board_state.delete_section_moves", n = n) } else { t!("board_state.delete_section_empty") };
                self.open_confirm(Confirm {
                    kind: "board_section",
                    title: t!("board_state.delete_section_title").into_owned(),
                    lines: vec![t!("board_state.delete_section_line", title = sec.title).into_owned(), String::new(), what.into_owned()],
                    yes: vec![Effect::BoardSectionRemove(sec.kind.name().to_string())],
                    ..Default::default()
                });
            }
        }
    }

    /// 원래 메시지가 다른 세션에 있다 (앞 세션에서 복사한 항목): 그 세션으로 바꾸고 그 메시지로 간다 (세션 찾기의 Enter와 같은 길)
    fn board_jump_other(&mut self, sid: &str, seq: u64) -> Option<Effect> {
        if self.sessions.get(sid).is_none() {
            self.notify(t!("board_state.source_session_gone", id = crate::app::short_id(sid)));
            return None;
        }
        self.search_all_go(crate::search_all::seq_hit(sid, seq)).into_iter().next()
    }

    /// 원래 메시지로: 대화 창으로 가서 그 블록 처음에 커서를 둔다 (뛰기 전 자리는 마크 `'`에)
    fn board_jump(&mut self, seq: u64) {
        let Some(i) = self.transcript.item_at_seq(seq) else {
            self.notify(t!("board_state.source_not_found"));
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

    /// 지금 블록 (보드 더하기가 쓰는 것, 플러그인 `porchr.transcript.current_block()`): (seq, 한 줄 글, 블록 번호).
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
                let i = self.selected.min(self.transcript.items.len() - 1);
                // 숨긴 도구 블록의 자리 줄(porchr#9)이면 보인 글(자리 줄) 대신 그 블록의 원문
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

    /// 플러그인 `porchr.transcript.jump(seq)`: 그 메시지 블록으로 (보드 창 Enter)
    pub fn transcript_goto(&mut self, seq: u64) {
        self.board_jump(seq);
    }

    /// 플러그인 `porchr.transcript.jump(seq, session)`: 다른 세션의 그 메시지로 (앞 세션에서 가져온 보드 항목, 세션 찾기의 Enter와 같은 길).
    /// 그 세션이 목록에 없으면(지웠다) 알리기만
    pub fn transcript_goto_other(&mut self, session: &str, seq: u64) -> Vec<Effect> {
        self.board_jump_other(session, seq).into_iter().collect()
    }

    /// 플러그인 `porchr.transcript.peek(seq)`: 그 블록을 보이고 미리 보기 (보드 창 `p`)
    pub fn transcript_peek(&mut self, seq: u64) {
        match self.transcript.item_at_seq(seq) {
            Some(i) => {
                self.reveal_block(i);
                self.peek = Some(i);
            }
            None => self.notify(t!("board_state.source_not_found")),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::board::tests::item;
    use crate::keymap::{Action, WinName};
    use crate::model::tests::{fixture, raw};
    use crate::state::{Effect, UiState};
    use porchr_proto::{Board, BoardKind, EventBody};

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

    /// fork: 이어짐 줄은 `/clear` 줄처럼 Enter로 그 세션에 (가져오기 창 제목 "fork 앞"은 화면 플러그인:
    /// code_lists_tests.rs)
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

    /// 앞 세션을 가리키는 항목의 원래 메시지 (`porchr.transcript.jump(seq, session)`): 그 세션의 그 메시지로, 지운 세션이면 알리기만
    /// (앞 세션 보드에서 골라 가져오는 창은 화면 플러그인: code_lists_tests.rs)
    #[test]
    fn jump_to_a_message_of_the_session_before() {
        let mut s = state();
        let mut me = crate::sessions::tests::info("s", porchr_proto::SessionState::Idle, 1, 1);
        me.cleared_from = Some("old-0001".into());
        s.sessions.set_all(vec![me, crate::sessions::tests::info("old-0001", porchr_proto::SessionState::Exited, 0, 0)]);
        // 앞 세션을 가리키는 항목의 원래 메시지 (porchr.transcript.jump(seq, session)): 그 세션의 그 메시지로, 지운 세션이면 알리기만
        assert_eq!(s.transcript_goto_other("old-0001", 12), vec![Effect::SwitchSession("old-0001".into())]);
        assert_eq!(s.pending_hit.as_ref().map(|h| (h.session_id.as_str(), h.seq)), Some(("old-0001", Some(12))), "가서 그 seq로");
        s.pending_hit = None;
        assert!(s.transcript_goto_other("gone-0001", 3).is_empty(), "지운 세션이면 알리기만");
    }

    /// 원래 메시지로 (`porchr.transcript.jump`)·미리 보기(`peek`): jump는 대화 창의 그 블록으로, peek는 대화 창만 옮긴다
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

    /// 지우기 확인 창 (`board.item.remove`·`board.section.remove`): 항목·세션 칸은 확인 창, 기본 칸·설정 칸은 알리기만, 없는 것은 알리기만
    #[test]
    fn remove_confirms() {
        use porchr_proto::{BoardSection, SectionSource};
        let mut s = state();
        let risk = BoardKind::Custom("위험".into());
        let mut sections: Vec<BoardSection> = BoardKind::ALL.into_iter().map(|k| BoardSection::builtin(k, porchr_proto::Lang::Ko)).collect();
        sections.push(BoardSection { kind: BoardKind::Custom("요구사항".into()), title: "요구사항".into(), desc: None, source: SectionSource::Config });
        sections.push(BoardSection { kind: risk.clone(), title: "위험".into(), desc: None, source: SectionSource::Session });
        s.set_board(Board { items: vec![item("b1", risk.clone(), "소켓 길이", false, None)], sections });
        s.confirm_section_remove("위험");
        let c = s.confirm.take().expect("칸 지우기 확인 창");
        assert!(c.lines.iter().any(|l| l == "항목 1개는 메모로 옮긴다"), "{:?}", c.lines);
        assert_eq!(c.yes, vec![Effect::BoardSectionRemove("위험".into())]);
        s.confirm_section_remove("decision");
        assert!(s.confirm.is_none() && s.notice.as_ref().is_some_and(|(n, _)| n.contains("기본 칸")));
        s.confirm_section_remove("요구사항");
        assert!(s.confirm.is_none() && s.notice.as_ref().is_some_and(|(n, _)| n.contains("설정 파일")));
        s.confirm_board_remove("b1");
        assert!(s.confirm.as_ref().is_some_and(|c| c.yes == vec![Effect::BoardRemove("b1".into())] && c.lines[0] == "· 위험: 소켓 길이"));
        s.confirm = None;
        s.confirm_board_remove("b9");
        assert!(s.confirm.is_none(), "없는 항목은 알리기만");
        // 세션 찾기의 보드 항목: 보드 플러그인의 board.show로
        s.board_show_item("b1");
        assert_eq!(s.component_calls.last().map(|(n, a, _)| (n.as_str(), a["id"].as_str())), Some(("board.show", Some("b1"))));
    }
}
