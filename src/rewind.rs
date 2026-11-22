//! 멈춘 턴의 글을 입력창으로 (porchr#27, Claude Code 터미널과 같다).
//!
//! - 멈추기(`session.cancel`)를 보낼 때 입력창이 비었으면 `allowRewind`를 싣는다. 나머지 조건(사용자가 보낸 글로 연 턴, 그 글 뒤 에이전트
//!   글·도구 호출이 없다, 쌓인 글이 없다)은 코어가 보고, 맞으면 에이전트의 대화를 그 글 앞으로 되감은 뒤 `turn_rewound`를 낸다
//! - 대화 창은 `turn_rewound`가 가리키는 사용자 글부터 그 턴을 뺀다 (model.rs `Transcript::rewind`): 지난 이벤트를 다시 받아도 같다.
//!   이벤트·원본 기록은 코어에 그대로 남는다 (`porchr events`, 보낸 글 목록)
//! - 글은 멈춘 이 UI의 입력창이 아직 비었을 때만 넣는다 (보내지 않는다). 그사이 글을 썼으면 넣지 않고 알린다: 그 글은 보낸 글 목록(앞 보낸
//!   글)에 있다. 다른 UI·지난 이벤트(세션을 다시 열 때)는 대화 창에서만 뺀다

use crate::state::UiState;
use porchr_proto::{Event, EventBody, RawEvent};

impl UiState {
    /// 멈추기를 보낼 때: 입력창이 비었으면 되감아도 된다 (`allowRewind`). 되감으면 이 입력창에 글을 받는다
    pub fn cancel_allows_rewind(&mut self) -> bool {
        self.rewind_wanted = self.input.is_empty();
        self.rewind_wanted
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
        self.blocks_cut();
        if ev.seq <= self.replay_seq || !std::mem::take(&mut self.rewind_wanted) {
            return;
        }
        if self.input.is_empty() {
            self.input_set(&r.text);
        } else {
            self.notify(t!("rewind.not_empty"));
        }
    }

    /// 대화 창 블록이 줄었다: 고른 블록·마크·뛰기 목록·찾기 결과가 없는 블록을 가리키지 않게
    fn blocks_cut(&mut self) {
        let n = self.transcript.items.len();
        self.selected = self.selected.min(n.saturating_sub(1));
        self.marks.letters.retain(|_, m| m.item < n);
        if self.marks.context.as_ref().is_some_and(|m| m.item >= n) {
            self.marks.context = None;
        }
        let jumps = &mut self.marks.jumps;
        jumps.list.retain(|m| m.item < n);
        jumps.idx = jumps.idx.min(jumps.list.len());
        self.found = None;
        self.body.items_cut(n);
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
