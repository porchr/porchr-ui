//! 탭에 보이는 다른 세션의 상태 (porchr#52).
//!
//! - window마다 buffer가 따로라 한 탭에 다른 세션을 보이는 window가 나란히 있을 수 있다. 엔진의 지금 상태(`UiState`)는 지금 세션(lead window의
//!   세션, 입력창이 보내는 곳) 하나의 것이고, 다른 window가 보이는 세션의 상태는 여기 세션마다 든다 (`UiState::held`). 코어 구독도 보이는
//!   세션마다 두어(app.rs `sync_visible`) 포커스가 없는 window의 세션도 글이 바로 흘러 들어온다
//! - 든 상태는 세션의 몫만이다 ([`UiState::swap_session`]의 칸: 대화 글·답 대기·구독 seq …). 쓰던 글·마크·보낸 글 불러오기는 지금처럼
//!   세션마다 맡겨 두는 곳(`other_inputs` …)에 있다
//! - 포커스가 다른 세션의 window로 가면(sessionwin.rs `sync_lead`) 다시 받지 않고 바꿔 끼운다 ([`UiState::swap_current`]). 그리기는 그 세션의
//!   몫을 잠깐 지금 상태 자리에 바꿔 끼워 대화 창 길 그대로 한다 ([`UiState::with_session`]). 이벤트는 든 상태에 바로 넣는다
//!   ([`UiState::apply_held`]: 지금 상태의 포커스·답 창·보기를 건드리지 않게)

use crate::keymap::WinName;
use crate::state::UiState;
use porchr_proto::RawEvent;
use std::mem::{swap, take};


impl UiState {
    /// 세션의 몫을 `o`(다른 세션의 든 상태)와 맞바꾼다
    pub(crate) fn swap_session(&mut self, o: &mut UiState) {
        swap(&mut self.session_id, &mut o.session_id);
        swap(&mut self.cwd, &mut o.cwd);
        swap(&mut self.requested_mode, &mut o.requested_mode);
        swap(&mut self.transcript, &mut o.transcript);
        swap(&mut self.ask, &mut o.ask);
        swap(&mut self.gate_file, &mut o.gate_file);
        swap(&mut self.ask_minimal_shown, &mut o.ask_minimal_shown);
        swap(&mut self.peek, &mut o.peek);
        swap(&mut self.rewind_wanted, &mut o.rewind_wanted);
        swap(&mut self.pending_wait, &mut o.pending_wait);
        swap(&mut self.replay_seq, &mut o.replay_seq);
        swap(&mut self.stale_floor, &mut o.stale_floor);
        swap(&mut self.before_sub, &mut o.before_sub);
        swap(&mut self.compl_index, &mut o.compl_index);
        swap(&mut self.tasks_jump, &mut o.tasks_jump);
    }

    /// 세션 `id`의 새 든 상태: 폴더·권한 모드·상태는 세션 목록의 것, 대화 글은 구독하면 온다 (app.rs `sync_visible`)
    pub(crate) fn fresh_held(&self, id: &str) -> Box<UiState> {
        let info = self.sessions.get(id);
        let cwd = info.map(|i| i.cwd.clone()).unwrap_or_else(|| self.launch_cwd.clone().unwrap_or_else(|| self.cwd.clone()));
        let mut p = UiState::new(id.to_string(), cwd, info.and_then(|i| i.permission_mode.clone()));
        p.transcript.status.state = info.map(|i| i.state);
        p.stale_floor = self.dropped_seqs.get(id).copied();
        // 앞 상태를 버린 세션이면 구독하기 전에 온 이벤트는 끊은 구독의 것이다 (버린 적이 없으면 구독 전에 올 이벤트가 없다)
        p.before_sub = p.stale_floor.is_some();
        p.ask_settle = self.ask_settle;
        p.panels = self.panels.clone();
        Box::new(p)
    }

    /// 떠난 지금 상태를 든 상태로 (app.rs `attach_as`: 앞 세션을 다른 window가 아직 보인다). 세션의 몫만 쓰므로 그 window의 보기(본문 버퍼·그린
    /// Markdown …)는 비운다
    pub(crate) fn into_held(mut self) -> Box<UiState> {
        self.body = Default::default();
        self.md_cache.clear();
        self.rows_cache = Default::default();
        self.flow_boxes.clear();
        self.link_cells.clear();
        self.link_map.clear();
        self.session_views.clear();
        Box::new(self)
    }

    /// 세션 `id`의 든 상태 (없으면 새로 든다: 구독은 app.rs가)
    fn held_of(&mut self, id: &str) -> Box<UiState> {
        match self.held.remove(id) {
            Some(p) => p,
            None => self.fresh_held(id),
        }
    }

    /// 세션 `id`의 몫으로 `f`를 한다 (다른 세션을 보이는 window 그리기): 그 세션의 몫을 잠깐 지금 상태 자리에 바꿔 끼운다. 지금 세션이면 그대로
    pub(crate) fn with_session<R>(&mut self, id: &str, f: impl FnOnce(&mut UiState) -> R) -> R {
        if id == self.session_id {
            return f(self);
        }
        let mut p = self.held_of(id);
        self.swap_session(&mut p);
        let r = f(self);
        self.swap_session(&mut p);
        self.held.insert(id.to_string(), p);
        r
    }

    /// 다른 window가 보이는 세션의 이벤트 (app.rs): 든 상태에 넣는다. 그 세션의 쓰던 글·마크도 잠깐 넣는다 (멈춘 턴의 되감은 글은 그 세션의
    /// 입력창으로). 지금 상태(포커스·답 창·지금 window의 보기)는 건드리지 않는다. 든 세션이 아니면 false
    pub fn apply_held(&mut self, ev: &RawEvent) -> bool {
        let id = ev.session_id.as_str();
        let Some(mut p) = self.held.remove(id) else { return false };
        if p.stale_event(ev) {
            self.held.insert(id.to_string(), p);
            return false;
        }
        p.stale_floor = None;
        if let Some((i, m)) = self.other_inputs.remove(id) {
            p.input = i;
            p.input_marks = m;
        }
        p.marks = self.other_marks.remove(id).unwrap_or_default();
        let applied = p.apply_event(ev);
        self.other_inputs.insert(id.to_string(), (take(&mut p.input), take(&mut p.input_marks)));
        self.other_marks.insert(id.to_string(), take(&mut p.marks));
        // 되감기로 블록이 빠졌다: 그 세션을 보이는 window의 보기는 새로 (맨 아래를 따라간다)
        if applied && ev.kind == "turn_rewound" {
            self.session_views.retain(|_, v| v.session() != id);
        }
        self.held.insert(id.to_string(), p);
        applied
    }

    /// 구독으로 온 지금 세션의 이벤트 (app.rs). 앞 구독의 늦은 이벤트는 버린다 ([`UiState::stale_event`])
    pub fn apply_live(&mut self, ev: &RawEvent) -> bool {
        if self.stale_event(ev) {
            return false;
        }
        self.stale_floor = None;
        self.apply_event(ev)
    }

    /// 앞 구독의 늦은 이벤트인가 (porchr-ui#27): 세션을 보이지 않게 해 구독을 끊고 상태를 버린 뒤 곧 다시 보이면, 새 상태로 처음부터 다시
    /// 구독한다. 그때 앞 구독에서 와 알림 채널에 남은 이벤트가 다시 받는 지난 이벤트보다 먼저 든다. 대화 글은 받은 마지막 seq 이하를 버리므로
    /// 그대로 넣으면 그 뒤 처음부터 오는 지난 이벤트가 모두 버려져 앞 기록이 빠진다.
    /// 늦은 이벤트는 (채널은 온 차례라) 이번 구독의 어느 이벤트보다 먼저 오고, 버린 앞 상태가 받은 것 뒤(`stale_floor`)이며 구독한 때의 마지막
    /// seq(`replay_seq`) 이하다. 그래서 이번 구독의 이벤트를 하나 받기 전까지만 그 범위에서 받은 마지막 seq 바로 다음이 아닌 것을 버린다.
    /// 앞 상태를 버린 적이 없으면 거르지 않는다. 코어가 저장소에서 읽지 못한 이벤트를 건너뛰어 seq가 비어도, 다시 받는 첫 이벤트는 대개 앞
    /// 상태가 받은 것 안이라 받고, 그 뒤로는 거르지 않는다 (빈 번호에서 멈추지 않는다)
    /// 구독하기 전에 든 새 상태(`before_sub`)면 모두 늦은 이벤트다: 구독한 때의 마지막 seq를 아직 몰라 위 범위로는 가리지 못한다 (porchr-ui#40)
    pub fn stale_event(&self, ev: &RawEvent) -> bool {
        self.before_sub || self.stale_floor.is_some_and(|floor| ev.seq > floor && ev.seq <= self.replay_seq && ev.seq > self.transcript.last_seq + 1)
    }

    /// 세션 `id`의 상태(지금 상태나 든 상태)가 구독 전 표시를 달았나
    pub(crate) fn awaits_sub(&self, id: &str) -> bool {
        if id == self.session_id {
            return self.before_sub;
        }
        self.held.get(id).is_some_and(|h| h.before_sub)
    }

    /// 이 세션을 구독했다 (app.rs): 이제 이벤트를 받는다. `replay`는 처음부터 받을 때 구독한 때의 마지막 seq (거기까지는 지난 이벤트다)
    pub(crate) fn note_subscribed(&mut self, replay: Option<u64>) {
        if let Some(last) = replay {
            self.replay_seq = last;
        }
        self.before_sub = false;
    }

    /// 탭의 지금 세션이 다른 window가 보이던 세션 `to`로 바뀌었다 (포커스가 그 window로): 다시 받지 않고 든 상태를 바꿔 끼운다. 지금 세션은
    /// 든 상태로 (다른 window가 보이지 않으면 app.rs가 구독을 끊고 버린다). 쓰던 글·마크·보낸 글 불러오기는 세션마다 (`for_session`과 같다).
    /// `to`를 아직 들지 않았으면 새 상태로 바꾸고 app.rs가 구독한다
    pub(crate) fn swap_current(&mut self, to: &str) {
        if to == self.session_id {
            return;
        }
        let from = self.session_id.clone();
        // 글을 받는 모드였으면 나가는 입력창의 INSERT를 마무리하고 들어오는 입력창에서 다시 연다 (플러그인 `before_switch`·`start`와 같다)
        let inserting = !self.vi_normal && self.input.in_insert();
        let replace = self.input.replacing();
        // 들여쓰기 옵션은 플러그인이 붙을 때 입력창에 넣는다: 붙은 적 없이 포커스로 처음 오는 세션의 입력창에도 (같은 옵션이다)
        let (autoindent, shiftwidth) = self.input.indent_opts();
        if inserting {
            self.input.keep_cursor_on_end();
            self.end_insert();
        }
        let mut p = self.held_of(to);
        self.swap_session(&mut p);
        // 쓰던 글·마크·보낸 글 불러오기 (welcome에서 쓰던 글은 빈 id 자리에)
        self.other_inputs.insert(from.clone(), (take(&mut self.input), take(&mut self.input_marks)));
        if let Some((i, m)) = self.other_inputs.remove(to) {
            self.input = i;
            self.input_marks = m;
        }
        self.input.set_indent_opts(autoindent, shiftwidth);
        if !from.is_empty() {
            self.other_marks.insert(from.clone(), take(&mut self.marks));
        }
        self.marks = self.other_marks.remove(to).unwrap_or_default();
        if let Some(b) = self.browse.take() {
            self.other_browse.insert(from.clone(), b);
        }
        self.browse = self.other_browse.remove(to);
        self.compl_seen = (self.input.text().to_string(), self.input.cursor());
        // 그 세션의 글에 매인 것은 새로 (찾기 결과·자동완성·@경로 후보·확인 창)
        self.found = None;
        self.completion = None;
        self.compl_ghost = None;
        self.file_ask = None;
        self.file_answer = None;
        self.file_wanted = None;
        let dropped = self.confirm.take().and_then(|c| c.cb);
        self.confirm_dropped.extend(dropped);
        if self.focus == WinName::PERMISSION {
            self.focus = self.usable(self.prev_focus);
        }
        if !from.is_empty() {
            self.prev_session = Some(from.clone());
            self.held.insert(from, p);
        }
        if inserting {
            self.begin_insert();
            self.input.set_replace(replace);
        }
    }

    /// 이 탭에 보이지 않게 된 세션의 든 상태를 버린다 (app.rs가 구독을 끊은 뒤). 버린 세션
    pub(crate) fn drop_unshown(&mut self) -> Vec<String> {
        let shown = self.tab.sessions_shown();
        let gone: Vec<String> = self.held.keys().filter(|id| !shown.contains(id) || **id == self.session_id).cloned().collect();
        for id in &gone {
            if let Some(h) = self.held.remove(id) {
                // 다시 받을 때 앞 구독의 늦은 이벤트를 가린다 (지금 세션의 것이면 지금 상태가 이미 받고 있다)
                if *id != self.session_id {
                    self.dropped_seqs.insert(id.clone(), h.transcript.last_seq);
                }
            }
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use crate::keymap::WinName;
    use crate::splits::{session_name, Buf};
    use crate::state::UiState;
    use crate::view::screen;
    use crate::view::tests::push;
    use porchr_proto::{ContentChunk, EventBody, RawEvent};

    fn info(id: &str) -> porchr_proto::SessionInfo {
        crate::sessions::tests::info(id, porchr_proto::SessionState::Idle, 1, 1)
    }

    fn ev(id: &str, seq: u64, text: &str) -> RawEvent {
        let e = porchr_proto::Event { seq, session_id: id.into(), ts: seq * 1000, body: EventBody::AgentMessageChunk(ContentChunk::text(text, Some(format!("m{seq}")))) };
        serde_json::from_value(serde_json::to_value(e).unwrap()).unwrap()
    }

    /// 세션 a를 보이는 window 1과 세션 b를 보이는 오른쪽 window: 지금 세션은 a (window 1에 포커스), b는 든 상태
    fn two() -> (UiState, u32) {
        let mut s = UiState::new("a".into(), "/".into(), None);
        s.ask_settle = std::time::Duration::ZERO;
        s.sessions.set_all(vec![info("a"), info("b")]);
        push(&mut s, EventBody::AgentMessageChunk(ContentChunk::text("에이 세션의 답", Some("ma".into()))));
        let w2 = s.tab.split(1, crate::layout::Dir::Row, Buf::Session("a".into())).unwrap();
        s.tab.show(w2, Buf::Session("b".into()));
        // app.rs가 하는 일: 지금 세션이 b로 (붙기), a는 다른 window가 보여 든다
        let mut b = s.for_session(&info("b"));
        let old = std::mem::replace(&mut s, UiState::new(String::new(), String::new(), None));
        b.held.insert("a".into(), Box::new(old));
        let mut s = b;
        assert!(s.apply_event(&ev("b", 1, "비 세션의 답")));
        s.set_focus(WinName::TRANSCRIPT);
        s.set_focus(session_name(1));
        (s, w2)
    }

    #[test]
    fn focus_swaps_the_current_session_without_reloading() {
        let (mut s, w2) = two();
        assert_eq!(s.session_id, "a", "포커스가 a를 보이는 window로: 지금 세션은 a");
        assert_eq!(s.tab.session, "a");
        assert!(s.held.contains_key("b"), "b는 든 상태로 (다시 받지 않는다)");
        assert!(!s.held.contains_key("a"));
        // 두 window가 서로 다른 세션을 보인다
        let scr = screen(&mut s, 80, 12);
        assert!(scr.contains("에이 세션의 답") && scr.contains("비 세션의 답"), "{scr}");
        // 포커스를 b의 window로: b의 글을 그대로 바꿔 끼운다
        s.set_focus(session_name(w2));
        assert_eq!(s.session_id, "b");
        assert!(s.transcript.items.len() == 1 && s.held.contains_key("a"));
        assert_eq!(s.prev_session.as_deref(), Some("a"));
    }

    #[test]
    fn unfocused_window_gets_events_live_and_drafts_stay_per_session() {
        let (mut s, w2) = two();
        // 포커스가 없는 window의 세션(b)에 온 글: 든 상태에 바로 (지금 세션 a는 그대로)
        assert!(s.apply_held(&ev("b", 2, "새로 온 글")));
        assert_eq!(s.session_id, "a");
        let scr = screen(&mut s, 80, 12);
        assert!(scr.contains("새로 온 글"), "포커스가 없는 window도 실시간: {scr}");
        // 든 세션이 아니면 받지 않는다
        assert!(!s.apply_held(&ev("c", 1, "모르는 세션")));
        // 쓰던 글은 세션마다
        s.input_set("에이에 쓰던 글", None);
        s.set_focus(session_name(w2));
        assert_eq!((s.session_id.as_str(), s.input.text()), ("b", ""));
        s.input_set("비에 쓰던 글", None);
        s.set_focus(session_name(1));
        assert_eq!((s.session_id.as_str(), s.input.text()), ("a", "에이에 쓰던 글"));
        s.set_focus(session_name(w2));
        assert_eq!(s.input.text(), "비에 쓰던 글");
    }

    #[test]
    fn swapping_back_and_forth_keeps_new_events_and_drafts() {
        let (mut s, w2) = two();
        assert!(s.apply_held(&ev("b", 2, "비 밖에서 온 글")));
        assert!(s.apply_event(&ev("a", 2, "에이 둘째 글")));
        screen(&mut s, 80, 12);
        s.input_set("에이 쓰던 글", None);
        s.set_focus(session_name(w2));
        screen(&mut s, 80, 12);
        s.set_focus(session_name(1));
        let scr = screen(&mut s, 80, 12);
        assert!(scr.contains("에이 둘째 글") && scr.contains("비 밖에서 온 글"), "{scr}");
        assert_eq!(s.input.text(), "에이 쓰던 글");
    }

    #[test]
    fn a_session_first_reached_by_focus_keeps_the_input_options() {
        // 붙은 적 없이 포커스로 처음 오는 세션(다른 window가 이어진 새 세션을 보인다 …)의 입력창도 플러그인이 넣은 들여쓰기 옵션 그대로
        let (mut s, _) = two();
        s.input.set_indent_opts(true, 4);
        let w3 = s.tab.split(1, crate::layout::Dir::Col, Buf::Session("c".into())).unwrap();
        s.tab.show(w3, Buf::Session("c".into()));
        s.set_focus(session_name(1));
        s.set_focus(session_name(w3));
        assert_eq!(s.session_id, "c");
        assert_eq!(s.input.indent_opts(), (true, 4));
    }

    /// 보이지 않게 했다 곧 다시 보인 세션 (porchr-ui#27): 앞 구독의 늦은 이벤트가 처음부터 다시 받는 이벤트보다 먼저 와도 앞 기록이 잘리지 않는다
    #[test]
    fn late_events_of_an_old_subscription_do_not_cut_the_replay() {
        let (mut s, w2) = two();
        // b를 보이지 않게 했다 다시 보인다: app.rs가 새 상태를 들고 처음부터 구독한다 (구독한 때의 마지막 seq 5)
        s.tab.close(w2).unwrap();
        s.drop_unshown();
        let w3 = s.tab.split(1, crate::layout::Dir::Row, Buf::Session("a".into())).unwrap();
        s.tab.show(w3, Buf::Session("b".into()));
        let mut h = s.fresh_held("b");
        h.note_subscribed(Some(5));
        s.held.insert("b".into(), h);
        // 채널에 남은 앞 구독의 이벤트 (seq 4)가 먼저, 그다음 처음부터 다시 받는 이벤트
        assert!(!s.apply_held(&ev("b", 4, "늦게 온 옛 글")), "다시 받는 중에 이어지지 않는 seq는 앞 구독의 것: 버린다");
        for seq in 1..=5 {
            assert!(s.apply_held(&ev("b", seq, &format!("다시 받은 글 {seq}"))), "seq {seq}");
        }
        assert_eq!(s.held["b"].transcript.items.len(), 5, "앞 기록이 모두 있다");
        // 다 받은 뒤의 새 글은 그대로 (번호가 비어도: 다 받은 뒤에는 거르지 않는다)
        assert!(s.apply_held(&ev("b", 7, "새 글")));
        // 지금 세션도 같다 (세션을 바꿨다 곧 돌아옴: 새 상태로 처음부터)
        let info = |id: &str| crate::sessions::tests::info(id, porchr_proto::SessionState::Idle, 1, 1);
        let mut c = UiState::new("b".into(), "/".into(), None);
        assert!(c.apply_live(&ev("b", 1, "받은 글 1")));
        let mut o = c.for_session(&info("a"));
        let mut c = o.for_session(&info("b"));
        assert_eq!(c.stale_floor, Some(1), "버린 앞 상태가 받은 마지막 seq");
        c.replay_seq = 3;
        assert!(!c.apply_live(&ev("b", 2, "늦게 온 옛 글")));
        assert!(c.apply_live(&ev("b", 1, "다시 받은 글 1")));
        assert!(c.apply_live(&ev("b", 2, "다시 받은 글 2")));
        assert_eq!(c.transcript.items.len(), 2);
    }

    /// 버렸던 세션의 새 상태를 구독하기 전에 들었다 (그리기가 다시 보이게 된 window를 그렸다, 포커스로 바꿔 끼웠다): 그동안 온 앞 구독의 늦은
    /// 이벤트는 받지 않는다 (porchr-ui#40: 구독 전이라 구독한 때의 마지막 seq를 몰라 거르지 못했고, 다음 구독이 다시 보내는 앞 기록이 모두
    /// 버려졌다)
    #[test]
    fn late_events_before_the_new_subscription_are_dropped() {
        let (mut s, w2) = two();
        s.tab.close(w2).unwrap();
        s.drop_unshown();
        let w3 = s.tab.split(1, crate::layout::Dir::Row, Buf::Session("a".into())).unwrap();
        s.tab.show(w3, Buf::Session("b".into()));
        // 그리기: 포커스가 새 window로 가 b의 새 상태를 지금 상태로 바꿔 끼운다 (app.rs가 구독하기 전)
        screen(&mut s, 80, 12);
        assert_eq!(s.session_id, "b");
        assert!(!s.apply_live(&ev("b", 4, "늦게 온 옛 글")), "구독 전에 온 것은 앞 구독의 것");
        // 포커스를 a로: b는 든 상태로 (구독 전 그대로)
        s.set_focus(session_name(1));
        assert_eq!(s.session_id, "a");
        assert!(!s.apply_held(&ev("b", 4, "늦게 온 옛 글")), "든 상태도 구독 전에는 받지 않는다");
        assert_eq!(s.held["b"].transcript.last_seq, 0);
        // app.rs가 처음부터 구독한다 (구독한 때의 마지막 seq 5): 다시 받는 앞 기록이 모두 든다
        s.held.get_mut("b").unwrap().note_subscribed(Some(5));
        for seq in 1..=5 {
            assert!(s.apply_held(&ev("b", seq, &format!("다시 받은 글 {seq}"))), "seq {seq}");
        }
        assert_eq!(s.held["b"].transcript.items.len(), 5, "앞 기록이 모두 있다");
        // 버린 상태가 아무것도 받지 않았던 빈 세션: 구독한 뒤의 첫 이벤트는 받는다 (구독한 때의 마지막 seq 0)
        s.dropped_seqs.insert("c".into(), 0);
        let mut c = s.fresh_held("c");
        assert!(c.apply_live(&ev("c", 1, "늦게 온 옛 글")) == false);
        c.note_subscribed(Some(0));
        assert!(c.apply_live(&ev("c", 1, "첫 글")));
        // 버린 적이 없는 세션의 새 상태는 구독 전 표시가 없다 (올 이벤트가 없다)
        assert!(!s.fresh_held("d").before_sub);
    }

    /// 지운 세션의 버린 상태 seq·window마다의 자리는 남기지 않는다 (porchr-ui#40)
    #[test]
    fn removed_sessions_leave_no_seqs_or_spots() {
        let (mut s, w2) = two();
        s.tab.close(w2).unwrap();
        s.drop_unshown();
        assert!(s.dropped_seqs.contains_key("b"));
        let spot = crate::sessionwin::Spot { cursor: (0, 0), top: (0, 0) };
        s.spots.insert((1, "b".into()), spot.clone());
        s.spots.insert((1, "a".into()), spot);
        s.spots.insert((w2, "a".into()), crate::sessionwin::Spot { cursor: (0, 0), top: (0, 0) });
        s.remove_session("b");
        assert!(!s.dropped_seqs.contains_key("b"));
        let mut left: Vec<(u32, String)> = s.spots.keys().cloned().collect();
        left.sort();
        assert_eq!(left, vec![(1, "a".to_string()), (w2, "a".to_string())]);
        // 닫힌 window(w2)의 자리도 남기지 않는다
        s.sync_body();
        assert_eq!(s.spots.keys().cloned().collect::<Vec<_>>(), vec![(1, "a".to_string())]);
    }

    /// 코어가 저장소에서 읽지 못한 이벤트를 건너뛰어 seq가 비어도 다시 받기가 멈추지 않는다 (늦은 이벤트 거르기는 이번 구독의 이벤트를 하나
    /// 받기 전까지만, 버린 앞 상태가 받은 것 뒤·구독한 때의 마지막 seq 이하만)
    #[test]
    fn seq_holes_from_the_core_do_not_stop_the_replay() {
        let info = |id: &str| crate::sessions::tests::info(id, porchr_proto::SessionState::Idle, 1, 1);
        let fresh_again = |last: u64, replay: u64| {
            let mut c = UiState::new("b".into(), "/".into(), None);
            for seq in 1..=last {
                c.apply_live(&ev("b", seq, &format!("받은 글 {seq}")));
            }
            let mut o = c.for_session(&info("a"));
            let mut c = o.for_session(&info("b"));
            c.replay_seq = replay;
            c
        };
        // 2가 빈 기록: 늦은 이벤트 5는 버리고, 다시 받는 1·3·4·5·6과 새 7은 모두 받는다
        let mut c = fresh_again(4, 6);
        assert!(!c.apply_live(&ev("b", 5, "늦게 온 옛 글")));
        for seq in [1, 3, 4, 5, 6, 7] {
            assert!(c.apply_live(&ev("b", seq, &format!("다시 받은 글 {seq}"))), "seq {seq}");
        }
        assert_eq!(c.transcript.last_seq, 7);
        // 처음이 빈 기록 (1을 읽지 못함): 2부터 받는다
        let mut c = fresh_again(4, 6);
        for seq in 2..=6 {
            assert!(c.apply_live(&ev("b", seq, &format!("다시 받은 글 {seq}"))), "seq {seq}");
        }
        // 지난 이벤트를 하나도 받지 못하고 새 이벤트만 온다: 구독한 때의 마지막 seq 뒤라 받는다
        let mut c = fresh_again(4, 6);
        assert!(c.apply_live(&ev("b", 7, "새 글")));
        assert!(c.apply_live(&ev("b", 8, "새 글 2")));
        // 앞 상태를 버린 적이 없는 세션은 거르지 않는다
        let mut n = UiState::new("c".into(), "/".into(), None);
        n.replay_seq = 5;
        assert!(n.apply_live(&ev("c", 3, "빈 번호 뒤의 글")));
    }

    #[test]
    fn unshown_sessions_are_dropped() {
        let (mut s, w2) = two();
        assert!(s.drop_unshown().is_empty(), "b는 아직 보인다");
        s.tab.close(w2).unwrap();
        assert_eq!(s.drop_unshown(), vec!["b".to_string()]);
        assert!(s.held.is_empty());
    }
}
