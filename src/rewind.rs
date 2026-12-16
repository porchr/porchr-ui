//! 멈춘 턴의 글을 입력창으로 (porchr#27, Claude Code 터미널과 같다).
//!
//! - 멈추기(`session.cancel`)를 보낼 때 입력창이 비었으면 `allowRewind`를 싣는다. 나머지 조건(사용자가 보낸 글로 연 턴, 그 글 뒤 에이전트
//!   글·도구 호출이 없다, 쌓인 글이 없다)은 코어가 보고, 맞으면 에이전트의 대화를 그 글 앞으로 되감은 뒤 `turn_rewound`를 낸다
//! - 대화 창은 `turn_rewound`가 가리키는 사용자 글과 그 뒤 그 턴의 대화(생각·빈 글·멈춤 줄·턴 끝)를 뺀다 (model.rs `Transcript::rewind`,
//!   그 사이 에이전트 CLI의 다른 출력은 남는다): 지난 이벤트를 다시 받아도 같다.
//!   이벤트·원본 기록은 코어에 그대로 남는다 (`porchr events`, 보낸 글 목록)
//! - 글은 멈춘 이 UI의 입력창이 아직 비었을 때만 넣는다 (보내지 않는다). 그사이 글을 썼으면 넣지 않고 알린다: 그 글은 보낸 글 목록(앞 보낸
//!   글)에 있다. 다른 UI·지난 이벤트(세션을 다시 열 때)는 대화 창에서만 뺀다

use crate::state::UiState;
use porchr_proto::{Event, EventBody, RawEvent};

impl UiState {
    /// 멈추기를 보낼 때: 입력창이 비었으면 되감아도 된다 (`allowRewind`). 되감으면 이 입력창에 글을 받는다
    /// 이미 바란 멈추기 뒤 글을 쓰고 또 멈춰도 바람은 거두지 않는다: 코어가 앞 멈추기로 되감으면 그 글을 넣지 못한다고 알린다
    pub fn cancel_allows_rewind(&mut self) -> bool {
        let allow = self.input.is_empty();
        self.rewind_wanted |= allow;
        allow
    }

    /// 이벤트를 반영한 뒤 (`apply_event`): 턴이 새로 열리면 받을 마음을 거둔다 (그 턴은 되감기와 상관없다). 되감았으면 잘린 블록을
    /// 가리키던 것을 맞추고, 새 이벤트면 글을 입력창에
    pub(crate) fn after_rewind_event(&mut self, ev: &RawEvent, was_in_turn: bool) {
        if !was_in_turn && self.transcript.status.state.is_some_and(|s| s.in_turn()) {
            self.rewind_wanted = false;
        }
        if ev.kind != "turn_rewound" {
            return;
        }
        let Some(Event { body: EventBody::TurnRewound(r), .. }) = ev.typed() else { return };
        let gone = std::mem::take(&mut self.transcript.rewound);
        let images = std::mem::take(&mut self.transcript.rewound_images);
        self.blocks_cut(&gone);
        if ev.seq <= self.replay_seq || !std::mem::take(&mut self.rewind_wanted) {
            return;
        }
        if self.input.is_empty() {
            // 글과 그림을 통째로 (남아 있던 그림이 같은 번호로 가지 않게: 읽지 못한 그림의 자리 글은 아무 그림도 데려가지 않는다)
            let read = self.read_images(&images, |name, error| t!("rewind.image_lost", name = name, error = error));
            self.input_replace(&r.text);
            self.input.set_images(read);
        } else {
            self.notify(t!("rewind.not_empty"));
        }
    }

    /// 되감은 글·불러온 보낸 글에 붙어 있던 그림을 같은 번호로 읽는다 (코어가 세션 폴더에 둔 파일에서: 자리 글 `[Image #N]`은 글에 그대로
    /// 있다). 읽지 못한 그림은 `lost`(이름, 까닭)로 알리고 건너뛴다 (자리 글만 남아 보낼 때 가지 않는다). 붙이기는 부르는 쪽이 글과 같이 통째로
    pub(crate) fn read_images<'a>(&mut self, images: &[crate::model::UserImage], lost: impl Fn(&str, &str) -> std::borrow::Cow<'a, str>) -> Vec<crate::attach::InputImage> {
        let mut out = vec![];
        for i in images {
            let Some(n) = i.name.strip_prefix("Image #").and_then(|n| n.parse::<u32>().ok()) else {
                let msg = lost(&i.name, &t!("rewind.image_bad_name")).into_owned();
                self.warn(msg);
                continue;
            };
            let read = i.path.as_deref().ok_or_else(|| i.uri.clone()).and_then(|p| crate::attach::read_file(p)).and_then(|b| crate::attach::InputImage::new(n, b));
            match read {
                Ok(img) => out.push(img),
                Err(e) => {
                    let msg = lost(&i.name, &e).into_owned();
                    self.warn(msg);
                }
            }
        }
        out
    }

    /// 대화 창 블록이 빠졌다 (`gone`: 뺀 블록의 옛 번호, 오름차순): 고른 블록·마크·뛰기 목록은 남은 블록의 새 번호로 (빠진 블록이면 그 앞
    /// 블록, 마크·뛰기는 버린다), 찾기 결과·블록 번호로 담아 둔 그림·아직 그리지 않은 블록으로 가기는 버린다
    fn blocks_cut(&mut self, gone: &[usize]) {
        let Some(&first) = gone.first() else { return };
        let moved = |i: usize| -> Option<usize> {
            match gone.binary_search(&i) {
                Ok(_) => None,
                Err(k) => Some(i - k),
            }
        };
        let n = self.transcript.items.len();
        self.selected = match moved(self.selected) {
            Some(i) => i,
            None => (0..self.selected).rev().find_map(moved).unwrap_or(0),
        }
        .min(n.saturating_sub(1));
        let marks = &mut self.marks;
        marks.letters = std::mem::take(&mut marks.letters).into_iter().filter_map(|(c, mut m)| moved(m.item).map(|i| { m.item = i; (c, m) })).collect();
        marks.context = marks.context.take().and_then(|mut m| moved(m.item).map(|i| { m.item = i; m }));
        let jumps = &mut marks.jumps;
        // 뛰기 목록의 지금 자리는 그 앞에서 빠진 항목 수만큼 당긴다
        let before = jumps.list.iter().take(jumps.idx).filter(|m| moved(m.item).is_none()).count();
        jumps.list = std::mem::take(&mut jumps.list).into_iter().filter_map(|mut m| moved(m.item).map(|i| { m.item = i; m })).collect();
        jumps.idx = (jumps.idx - before).min(jumps.list.len());
        self.peek = self.peek.and_then(moved);
        self.found = None;
        // 블록 번호로 담아 둔 그림: 빠진 자리부터는 번호가 바뀌었다 (같은 번호의 다른 블록이 같은 길이면 지난 그림을 다시 쓴다)
        self.md_cache.retain(|i, _| *i < first);
        self.rows_cache = Default::default();
        self.body.items_cut(gone);
        // 같은 세션을 보이는 다른 session window도 (porchr#51)
        self.views_cut(gone);
    }
}

#[cfg(test)]
mod tests {
    use crate::state::UiState;
    use porchr_proto::{ContentChunk, EventBody, RawEvent, SessionState, SessionStatePatch, TurnEnded, TurnRewound};

    fn raw(seq: u64, body: EventBody) -> RawEvent {
        let v = serde_json::to_value(porchr_proto::Event { seq, session_id: "s".into(), ts: seq * 1000, body }).unwrap();
        serde_json::from_value(v).unwrap()
    }

    fn state(s: SessionState) -> EventBody {
        EventBody::SessionState(SessionStatePatch { state: Some(s), ..Default::default() })
    }

    /// 앞 턴 하나(질문·답·턴 끝) 뒤에 되감을 턴(질문·생각·멈춤·턴 끝), 그리고 turn_rewound
    fn turns() -> Vec<RawEvent> {
        vec![
            raw(1, state(SessionState::Running)),
            raw(2, EventBody::UserMessageChunk(ContentChunk::text("앞 질문", None))),
            raw(3, EventBody::AgentMessageChunk(ContentChunk::text("앞 답", Some("m1".into())))),
            raw(4, EventBody::TurnEnded(TurnEnded::new("end_turn", false))),
            raw(5, state(SessionState::Idle)),
            raw(6, state(SessionState::Running)),
            raw(7, EventBody::UserMessageChunk(ContentChunk::text("되돌릴 글", None))),
            raw(8, EventBody::AgentThoughtChunk(ContentChunk::text("생각", Some("m2".into())))),
            raw(9, EventBody::TurnEnded(TurnEnded::new("cancelled", false))),
            raw(10, EventBody::TurnRewound(TurnRewound { prompt_seq: 7, text: "되돌릴 글".into() })),
            raw(11, state(SessionState::Idle)),
        ]
    }

    fn kinds(st: &UiState) -> Vec<&'static str> {
        st.transcript.items.iter().map(crate::model::Transcript::kind_name).collect()
    }

    #[test]
    fn rewound_turn_leaves_the_transcript_and_the_text_goes_to_the_empty_input() {
        let mut st = UiState::new("s".into(), "/w".into(), None);
        let evs = turns();
        for ev in &evs[..8] {
            st.apply_event(ev);
        }
        st.selected = st.transcript.items.len() - 1;
        assert!(st.cancel_allows_rewind(), "빈 입력창이면 되감아도 된다");
        for ev in &evs[8..] {
            st.apply_event(ev);
        }
        assert_eq!(kinds(&st), ["user", "agent", "turn_end"], "되감은 턴(사용자 글·생각·멈춤 줄)은 빠지고 앞 턴은 그대로");
        assert_eq!(st.input.text(), "되돌릴 글", "글은 입력창에");
        assert!(st.selected < st.transcript.items.len(), "고른 블록이 빠진 블록을 가리키지 않는다");
        assert!(!st.rewind_wanted, "한 번만 받는다");
    }

    #[test]
    fn replayed_or_other_clients_rewind_only_cut_the_transcript() {
        // 지난 이벤트를 다시 받을 때 (세션을 다시 열었다)
        let mut st = UiState::new("s".into(), "/w".into(), None);
        st.replay_seq = 11;
        st.rewind_wanted = true;
        for ev in turns() {
            st.apply_event(&ev);
        }
        assert_eq!(kinds(&st), ["user", "agent", "turn_end"], "다시 받아도 대화 창은 같다");
        assert_eq!(st.input.text(), "", "지난 이벤트로는 입력창에 넣지 않는다");
        // 멈추기를 보내지 않은 UI (옆 UI가 멈췄다)
        let mut other = UiState::new("s".into(), "/w".into(), None);
        for ev in turns() {
            other.apply_event(&ev);
        }
        assert_eq!(kinds(&other), ["user", "agent", "turn_end"]);
        assert_eq!(other.input.text(), "", "멈춘 UI가 아니면 입력창에 넣지 않는다");
    }

    #[test]
    fn typed_input_is_kept_and_a_new_turn_drops_the_wish() {
        let mut st = UiState::new("s".into(), "/w".into(), None);
        let evs = turns();
        for ev in &evs[..8] {
            st.apply_event(ev);
        }
        assert!(st.cancel_allows_rewind());
        st.input.replace_all("그사이 쓴 글".into(), false);
        for ev in &evs[8..] {
            st.apply_event(ev);
        }
        assert_eq!(st.input.text(), "그사이 쓴 글", "그사이 쓴 글은 그대로");
        assert_eq!(kinds(&st), ["user", "agent", "turn_end"], "대화 창에서는 뺀다 (에이전트가 모르는 글)");
        // 입력창에 글이 있으면 되감아도 된다고 싣지 않는다
        assert!(!st.cancel_allows_rewind());
        // 되감지 않은 멈추기 뒤 새 턴이 열리면 받을 마음을 거둔다 (뒤에 다른 UI가 되감은 턴의 글을 받지 않게)
        let mut st = UiState::new("s".into(), "/w".into(), None);
        for ev in &evs[..5] {
            st.apply_event(ev);
        }
        assert!(st.cancel_allows_rewind());
        st.apply_event(&evs[5]);
        assert!(!st.rewind_wanted, "턴이 새로 열리면 거둔다");
    }

    /// 사용자 글 뒤에 온 그 턴이 아닌 출력(claude를 띄울 때의 표준 에러 등)은 남기고, 그 뒤 블록을 가리키던 것은 새 번호로
    #[test]
    fn other_output_in_the_range_stays_and_indices_follow() {
        let mut st = UiState::new("s".into(), "/w".into(), None);
        let stderr = EventBody::AgentOutput(porchr_proto::AgentOutput {
            kind: porchr_proto::AgentOutputKind::Stderr,
            source: "stderr".into(),
            text: Some("시작 때 나온 경고".into()),
            raw: serde_json::Value::Null,
            meta: None,
        });
        let interrupted = EventBody::AgentOutput(porchr_proto::AgentOutput {
            kind: porchr_proto::AgentOutputKind::Interrupted,
            source: "user/text".into(),
            text: Some("[Request interrupted by user]".into()),
            raw: serde_json::Value::Null,
            meta: None,
        });
        let mut evs = turns();
        evs.splice(7..8, [raw(8, stderr), raw(80, EventBody::AgentThoughtChunk(ContentChunk::text("생각", Some("m2".into())))), raw(81, EventBody::AgentMessageChunk(ContentChunk::text(" \n", Some("m2".into())))), raw(82, interrupted)]);
        for e in evs.iter_mut().skip(11) {
            e.seq += 100;
        }
        let at_cancel = 12;
        for ev in &evs[..8] {
            st.apply_event(ev);
        }
        // 마크는 앞 턴의 답과 남을 표준 에러 줄에, 고른 블록은 생각에
        let mark = |item| crate::jump::BodyMark { item, off: 0, open: false };
        st.marks.letters.insert('a', mark(1));
        st.marks.letters.insert('b', mark(4));
        st.md_cache.insert(1, (1, 1, vec![]));
        st.md_cache.insert(5, (1, 1, vec![]));
        for ev in &evs[8..at_cancel - 1] {
            st.apply_event(ev);
        }
        st.marks.letters.insert('c', mark(5));
        st.selected = 5;
        st.peek = Some(5);
        st.marks.jumps.list = vec![mark(5), mark(4), mark(1)];
        st.marks.jumps.idx = 2;
        assert!(st.cancel_allows_rewind());
        for ev in &evs[at_cancel - 1..] {
            st.apply_event(ev);
        }
        assert_eq!(kinds(&st), ["user", "agent", "turn_end", "output"], "표준 에러 줄은 남고 사용자 글·생각·빈 글·멈춤 줄·턴 끝은 빠진다");
        assert_eq!(st.input.text(), "되돌릴 글");
        assert_eq!(st.marks.letters.get(&'a').map(|m| m.item), Some(1), "앞 블록의 마크는 그대로");
        assert_eq!(st.marks.letters.get(&'b').map(|m| m.item), Some(3), "남은 블록의 마크는 새 번호로");
        assert!(!st.marks.letters.contains_key(&'c'), "빠진 블록의 마크는 버린다");
        assert_eq!(st.selected, 3, "빠진 블록을 골랐으면 그 앞 남은 블록");
        assert!(st.md_cache.contains_key(&1) && !st.md_cache.contains_key(&5), "빠진 자리부터 담아 둔 그림은 버린다");
        assert_eq!(st.peek, None, "빠진 블록의 미리 보기는 버린다");
        assert_eq!(st.marks.jumps.list.iter().map(|m| m.item).collect::<Vec<_>>(), [3, 1], "뛰기 목록은 새 번호로, 빠진 블록은 버린다");
        assert_eq!(st.marks.jumps.idx, 1, "지금 자리는 그 앞에서 빠진 수만큼 당긴다");
    }

    /// 바란 멈추기 뒤 글을 쓰고 또 멈춰도 바람은 남는다: 코어가 앞 멈추기로 되감으면 넣지 못한다고 알린다 (조용히 사라지지 않게)
    #[test]
    fn a_second_stop_after_typing_keeps_the_wish() {
        let mut st = UiState::new("s".into(), "/w".into(), None);
        let evs = turns();
        for ev in &evs[..8] {
            st.apply_event(ev);
        }
        assert!(st.cancel_allows_rewind());
        st.input.replace_all("그사이 쓴 글".into(), false);
        assert!(!st.cancel_allows_rewind(), "두 번째 멈추기는 입력창에 글이 있어 싣지 않는다");
        assert!(st.rewind_wanted, "그래도 앞 바람은 남는다");
        for ev in &evs[8..] {
            st.apply_event(ev);
        }
        assert_eq!(st.input.text(), "그사이 쓴 글");
        assert!(st.notice.is_some(), "넣지 못한 것을 알린다");
    }

    #[test]
    fn rewind_needs_the_user_block_of_that_seq() {
        let mut st = UiState::new("s".into(), "/w".into(), None);
        let mut evs = turns();
        evs[9] = raw(10, EventBody::TurnRewound(TurnRewound { prompt_seq: 8, text: "x".into() }));
        for ev in &evs {
            st.apply_event(ev);
        }
        assert_eq!(kinds(&st), ["user", "agent", "turn_end", "user", "thought", "turn_end"], "가리킨 seq의 블록이 사용자 글이 아니면 빼지 않는다");
    }
}
