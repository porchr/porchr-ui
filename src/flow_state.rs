//! 흐름 화면: 사용자가 직접 넘기기(`flow.handoff`: 입력창의 글이 보고, 비었으면 에이전트의 마지막 글),
//! 단계 표시 글(`② 분석`: 대화 창의 이어짐 줄 등).
//!
//! 흐름 목록은 코어의 `flow.list`·`flows.changed`·`flows.removed`를 세션 목록 곁에 둔다 (`Sessions.flows`). 흐름 보기 창(`flow.view`)은
//! 화면 플러그인이 `porchr.flows()`·`porchr.flow.report`로 그린다 (lists_api.rs)

use crate::model::Item;
use crate::overlay::Confirm;
use crate::state::{Effect, UiState};
use porchr_proto::{FlowInfo, FlowStepInfo, HandoffState};

/// 단계 번호 (①…⑳, 그 뒤는 `21.`)
pub fn circled(n: u32) -> String {
    match n {
        1..=20 => char::from_u32(0x2460 + n - 1).map(String::from).unwrap_or_default(),
        _ => format!("{n}."),
    }
}

/// 단계 표시 (`② 분석`): 트리 main 줄·머리줄·흐름 보기
pub fn step_badge(index: u32, name: &str) -> String {
    format!("{} {name}", circled(index))
}

/// 이 세션(또는 `/clear` 앞에 그 단계를 쓰던 세션)의 단계
pub fn step_of<'a>(flow: &'a FlowInfo, session: &str) -> Option<&'a FlowStepInfo> {
    flow.steps.iter().find(|s| s.session_id == session || s.earlier_session_ids.iter().any(|e| e == session))
}

/// 이 세션의 단계를 코어가 넘기지 않을 까닭 (이미 넘겼다, 넘기기가 걸려 있다, `/clear`로 갈린 새 세션이 그 단계를 잇는다)
fn handoff_refused(flow: &FlowInfo, session: &str) -> Option<String> {
    let st = step_of(flow, session)?;
    if st.session_id != session {
        return Some(t!("flow_state.refused_cleared", id = crate::sessions::short(&st.session_id)).into_owned());
    }
    if let Some(next) = flow.steps.iter().find(|x| x.index == st.index + 1) {
        return Some(t!("flow_state.refused_done", step = step_badge(next.index, &next.name), id = crate::sessions::short(&next.session_id)).into_owned());
    }
    match st.handoff.as_ref().map(|h| h.state) {
        Some(HandoffState::Awaiting) => Some(t!("flow_state.refused_awaiting").into_owned()),
        Some(HandoffState::Approved) => Some(t!("flow_state.refused_approved").into_owned()),
        _ => None,
    }
}

impl UiState {
    /// 지금 세션이 든 흐름 (sub면 그 main이 든 흐름)
    pub fn current_flow(&self) -> Option<&FlowInfo> {
        let main = self.sessions.get(&self.session_id).and_then(|i| i.parent_session_id.clone()).unwrap_or_else(|| self.session_id.clone());
        self.sessions.flow_of(&main)
    }

    /// 사용자가 직접 넘기기 (`flow.handoff`): 입력창의 글이 보고, 비었으면 마지막으로 끝난 턴의 마지막 에이전트 글
    /// (`porchr handoff --last`처럼 끝난 턴의 글. 턴이 도는 동안은 입력창의 글만: 흘러 들어오는 글이나 중간 글이 보고가 되지 않게).
    /// 확인 창을 거친다. 코어가 받지 않을 것(sub, 이미 넘긴 단계, 넘기기가 걸린 단계, `/clear`로 갈린 앞 세션)은 미리 알리기만
    pub fn flow_handoff_confirm(&mut self) {
        if let Some(main) = self.sessions.get(&self.session_id).and_then(|i| i.parent_session_id.clone()) {
            self.warn(t!("flow_state.sub_cannot", main = crate::sessions::short(&main)));
            return;
        }
        if let Some(why) = self.current_flow().and_then(|f| handoff_refused(f, &self.session_id)) {
            self.warn(why);
            return;
        }
        let typed = self.input.text().trim().to_string();
        let in_turn = self.transcript.status.state.is_some_and(|s| s.in_turn());
        let (report, from_input) = if !typed.is_empty() {
            (self.input.text().to_string(), true)
        } else if in_turn {
            self.warn(t!("flow_state.no_report_in_turn"));
            return;
        } else {
            // 마지막 턴의 마지막 에이전트 글: 작업 과정 밖의 글 (코어의 `porchr handoff --last`·`session_wait`와 같은 경계). 턴은 턴 끝 줄로
            // 나눈다: 백그라운드 작업 알림으로 에이전트가 스스로 연 턴은 여는 글이 없다
            let items = &self.transcript.items;
            let ends: Vec<usize> = (0..items.len()).filter(|&i| matches!(items[i], Item::TurnEnd { .. })).collect();
            let after = ends.last().map_or(0, |e| e + 1);
            let open_text = (after..items.len()).any(|i| matches!(items[i], Item::Agent { .. }));
            let turn = match ends.len() {
                n if n > 0 && !open_text => (if n > 1 { ends[n - 2] + 1 } else { 0 })..ends[n - 1],
                _ => after..items.len(),
            };
            let work = self.transcript.work_spans();
            let texts: Vec<&str> = turn
                .filter(|i| !work.iter().any(|w| w.contains(i)))
                .filter_map(|i| match &items[i] {
                    Item::Agent { text, .. } if !text.trim().is_empty() => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            match texts.join("\n\n") {
                t if !t.is_empty() => (t, false),
                _ => {
                    self.warn(t!("flow_state.no_report_text"));
                    return;
                }
            }
        };
        let n = report.trim_end().lines().count().max(1);
        let what = if from_input { t!("flow_state.confirm_input", n = n) } else { t!("flow_state.confirm_last", n = n) };
        let step = self.current_flow().and_then(|f| step_of(f, &self.session_id)).map(|s| step_badge(s.index, &s.name));
        let mut lines = vec![what.into_owned()];
        lines.push(match step {
            Some(s) => t!("flow_state.confirm_from_step", step = s).into_owned(),
            None => t!("flow_state.confirm_new_flow").into_owned(),
        });
        if in_turn {
            lines.push(t!("flow_state.confirm_after_turn").into_owned());
        }
        // 끝낸 흐름: 사용자가 넘기면 다시 열린다
        if self.current_flow().is_some_and(|f| f.ended_ts.is_some()) {
            lines.push(t!("flow_state.confirm_reopens").into_owned());
        }
        let first = report.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
        lines.push(format!("  {}", crate::view::truncate(first, 60)));
        self.open_confirm(Confirm {
            kind: "flow_handoff",
            title: t!("flow_state.confirm_title").into_owned(),
            lines,
            yes: vec![Effect::FlowHandoff { report, from_input }],
            hint: Some(t!("flow_state.confirm_hint").into_owned()),
            ..Default::default()
        });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::sessions::tests::info;
    use porchr_proto::{FlowHandoffInfo, HandoffBy, SessionState};

    pub fn flow(steps: Vec<(&str, &str, Option<HandoffState>)>) -> FlowInfo {
        FlowInfo { ended_ts: None,
            flow_id: "f1".into(),
            cwd: "/w".into(),
            created_ts: 1,
            path: "/state/flows/f1".into(),
            steps: steps
                .into_iter()
                .enumerate()
                .map(|(i, (sid, name, h))| FlowStepInfo {
                    index: i as u32 + 1,
                    name: name.into(),
                    session_id: sid.into(),
                    earlier_session_ids: vec![],
                    started_ts: 1,
                    report_path: None,
                    handoff: h.map(|state| FlowHandoffInfo {
                        handoff_id: format!("h{i}"),
                        state,
                        by: HandoffBy::Agent,
                        requested_ts: 1,
                        approved_ts: None,
                        next_step: "다음".into(),
                        edited: i == 0,
                    }),
                })
                .collect(),
        }
    }

    #[test]
    fn badges_count_up_in_circles() {
        assert_eq!(step_badge(2, "분석"), "② 분석");
        assert_eq!(circled(20), "⑳");
        assert_eq!(circled(21), "21.");
    }

    #[test]
    fn sub_steps_use_the_main_flow() {
        let mut s = UiState::new("sub1".into(), "/w".into(), None);
        let mut sub = info("sub1", SessionState::Idle, 2, 2);
        sub.parent_session_id = Some("s1".into());
        s.sessions.set_all(vec![info("s1", SessionState::Idle, 1, 1), sub]);
        assert!(s.current_flow().is_none());
        s.sessions.set_flows(vec![flow(vec![("s1", "요청 파악", None)])]);
        assert_eq!(s.current_flow().map(|f| f.flow_id.as_str()), Some("f1"), "sub는 그 main의 흐름");
        s.flow_handoff_confirm();
        assert!(s.confirm.is_none(), "sub는 넘기지 못한다");
    }

    #[test]
    fn user_handoff_takes_the_input_or_the_last_agent_text() {
        use crate::model::tests::raw;
        use porchr_proto::{ContentChunk, EventBody};
        let mut s = UiState::new("s1".into(), "/w".into(), None);
        s.sessions.set_all(vec![info("s1", SessionState::Idle, 1, 1)]);
        s.flow_handoff_confirm();
        assert!(s.confirm.is_none(), "보고로 쓸 글이 없으면 묻지 않는다");
        s.apply_event(&raw(1, EventBody::AgentMessageChunk(ContentChunk::text("## 정리\n끝난 것", Some("m1".into())))));
        s.flow_handoff_confirm();
        let c = s.confirm.take().expect("확인 창");
        assert!(c.lines[0].contains("에이전트의 마지막 글(2줄)"), "{:?}", c.lines);
        assert!(c.lines[1].contains("새 흐름"), "흐름에 없는 세션은 새 흐름의 1단계: {:?}", c.lines);
        assert_eq!(c.yes, vec![Effect::FlowHandoff { report: "## 정리\n끝난 것".into(), from_input: false }]);
        s.input.insert_str("입력창의 보고");
        s.sessions.set_flows(vec![flow(vec![("s1", "요청 파악", None)])]);
        s.flow_handoff_confirm();
        let c = s.confirm.take().expect("확인 창");
        assert!(c.lines[0].contains("입력창의 글(1줄)"), "{:?}", c.lines);
        assert!(c.lines[1].contains("① 요청 파악"), "{:?}", c.lines);
        assert_eq!(c.yes, vec![Effect::FlowHandoff { report: "입력창의 보고".into(), from_input: true }]);
        assert!(!c.lines.iter().any(|l| l.contains("다시 열린다")), "{:?}", c.lines);
        // 끝낸 흐름이면 넘기면 다시 열린다고
        let mut ended = flow(vec![("s1", "요청 파악", None)]);
        ended.ended_ts = Some(3);
        s.sessions.set_flows(vec![ended]);
        s.flow_handoff_confirm();
        let c = s.confirm.take().expect("끝낸 흐름도 사용자는 넘긴다");
        assert!(c.lines.iter().any(|l| l.contains("끝낸 흐름이다: 넘기면 다시 열린다")), "{:?}", c.lines);
        s.sessions.set_flows(vec![flow(vec![("s1", "요청 파악", None)])]);
        // 턴이 도는 동안은 입력창의 글만 (흘러 들어오는 글이 보고가 되지 않게)
        s.input.clear();
        s.apply_event(&raw(2, EventBody::SessionState(porchr_proto::SessionStatePatch { state: Some(SessionState::Running), ..Default::default() })));
        s.flow_handoff_confirm();
        assert!(s.confirm.is_none(), "턴 중에 빈 입력창이면 넘기지 않는다");
        s.input.insert_str("턴 중에 쓴 보고");
        s.flow_handoff_confirm();
        let c = s.confirm.take().expect("턴 중에도 입력창의 글이면 넘긴다");
        assert!(c.lines.iter().any(|l| l.contains("그 턴이 끝나면")), "{:?}", c.lines);
    }

    /// 보고는 마지막 턴의 것만: 에이전트가 스스로 연 턴(백그라운드 작업 알림)은 앞 턴의 답을 붙이지 않고, 도구로 끝난 턴은 중간 글을 쓰지 않는다
    #[test]
    fn the_report_is_the_last_message_of_the_last_turn_only() {
        use crate::model::tests::raw;
        use porchr_proto::EventBody;
        let body = |kind: &str, payload: serde_json::Value| serde_json::from_value::<EventBody>(serde_json::json!({"kind": kind, "payload": payload})).unwrap();
        let agent = |t: &str, id: &str| body("agent_message_chunk", serde_json::json!({"content": {"type": "text", "text": t}, "messageId": id}));
        let end = || body("turn_ended", serde_json::json!({"stopReason": "end_turn", "isError": false}));
        let mut s = UiState::new("s1".into(), "/w".into(), None);
        s.sessions.set_all(vec![info("s1", SessionState::Idle, 1, 1)]);
        let user = body("user_message_chunk", serde_json::json!({"content": {"type": "text", "text": "해 줘"}}));
        let done = body("agent_output", serde_json::json!({"kind": "task_notification", "source": "system/task_notification", "text": "작업 끝", "raw": {}}));
        let tool = body("tool_call", serde_json::json!({"toolCallId": "t1", "title": "Bash"}));
        let mut seq = 0;
        let mut feed = |s: &mut UiState, evs: Vec<EventBody>| {
            for e in evs {
                seq += 1;
                s.apply_event(&raw(seq, e));
            }
        };
        feed(&mut s, vec![user, agent("답 A", "m1"), end(), done, agent("답 B", "m2"), end()]);
        s.flow_handoff_confirm();
        assert_eq!(s.confirm.take().expect("확인 창").yes, vec![Effect::FlowHandoff { report: "답 B".into(), from_input: false }]);
        feed(&mut s, vec![agent("찾아보겠다", "m3"), tool, end()]);
        s.flow_handoff_confirm();
        assert!(s.confirm.is_none(), "도구로 끝난 턴에는 마지막 글이 없다 (앞 턴의 답도 아니다)");
    }

    /// 코어가 받지 않을 넘기기는 확인 창 없이 알린다
    #[test]
    fn handoff_refusals_are_told_before_asking() {
        let mut s = UiState::new("s1".into(), "/w".into(), None);
        s.sessions.set_all(vec![info("s1", SessionState::Idle, 1, 1), info("s2", SessionState::Idle, 2, 2)]);
        s.input.insert_str("보고");
        let done = flow(vec![("s1", "요청 파악", Some(HandoffState::Done)), ("s2", "분석", None)]);
        assert!(handoff_refused(&done, "s1").is_some_and(|w| w.contains("이미 넘긴 단계") && w.contains("② 분석")));
        assert!(handoff_refused(&done, "s2").is_none(), "마지막 단계는 넘긴다");
        let awaiting = flow(vec![("s1", "요청 파악", Some(HandoffState::Awaiting))]);
        assert!(handoff_refused(&awaiting, "s1").is_some_and(|w| w.contains("승인을 기다린다")));
        let mut cleared = flow(vec![("s9", "요청 파악", None)]);
        cleared.steps[0].earlier_session_ids = vec!["s1".into()];
        assert!(handoff_refused(&cleared, "s1").is_some_and(|w| w.contains("s9")), "/clear로 갈린 앞 세션은 넘기지 않는다");
        s.sessions.set_flows(vec![done]);
        s.flow_handoff_confirm();
        assert!(s.confirm.is_none());
    }
}
