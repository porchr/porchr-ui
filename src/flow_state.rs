//! 흐름 화면 (ADR-0036 결정 2·7, 로드맵 P4-3b): 흐름 보기 창(`flow.view`: 단계 줄·상태·보고 미리 보기, Enter로 그 단계 세션,
//! Ctrl+G로 보고 파일을 `$EDITOR`로), 사용자가 직접 넘기기(`flow.handoff`: 입력창의 글이 보고, 비었으면 에이전트의 마지막 글),
//! 단계 표시 글(`② 분석`: 트리 main 줄·머리줄).
//!
//! 흐름 목록은 코어의 `flow.list`·`flows.changed`·`flows.removed`를 세션 목록 곁에 둔다 (`Sessions.flows`). 보고 글은 코어 상태 폴더의
//! 보고 파일(원본)을 창을 열 때 읽는다

use crate::model::Item;
use crate::overlay::{Confirm, ListKind, ListRow, ListView};
use crate::sessions::Sessions;
use crate::state::{Effect, UiState};
use porchr_proto::{FlowInfo, FlowStepInfo, HandoffBy, HandoffState};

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

/// 흐름 보기의 단계 상태
fn step_status(flow: &FlowInfo, st: &FlowStepInfo) -> String {
    match &st.handoff {
        Some(h) => match h.state {
            HandoffState::Awaiting => t!("flow_state.awaiting").into_owned(),
            HandoffState::Approved => t!("flow_state.approved").into_owned(),
            HandoffState::Done | HandoffState::Unknown => {
                let mut v = vec![t!("flow_state.done")];
                if h.edited {
                    v.push(t!("flow_state.edited"));
                }
                if h.by == HandoffBy::User {
                    v.push(t!("flow_state.by_user"));
                }
                v.join(" · ")
            }
        },
        // 넘기지 않은 마지막 단계가 지금 단계다. 넘기기 기록이 없는 앞 단계는 비워 둔다
        None if flow.steps.last().is_some_and(|l| l.index == st.index) => t!("flow_state.current").into_owned(),
        None => String::new(),
    }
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

/// 흐름 보기의 줄들: (보는 세션 표시, `① 요청 파악`, 상태, 세션 이름). key는 단계 세션, 미리 보기는 보고 파일 글
fn flow_rows(flow: &FlowInfo, sessions: &Sessions, here: &str) -> Vec<ListRow> {
    flow.steps
        .iter()
        .map(|st| {
            let mark = if step_of(flow, here).is_some_and(|h| h.index == st.index) { "●" } else { "" };
            let who = match sessions.get(&st.session_id) {
                // 이름이 길면 줄인다 (마지막 칸은 감싸서 그린다: 첫 글이 이름인 단계 세션은 길다)
                Some(i) => t!("flow_state.session", id = crate::sessions::short(&st.session_id), title = crate::view::truncate(&crate::sessions::label(i), 40)).into_owned(),
                None => t!("flow_state.session_gone", id = crate::sessions::short(&st.session_id)).into_owned(),
            };
            let report = match st.report_path.as_deref() {
                Some(p) => std::fs::read_to_string(p).unwrap_or_else(|e| t!("flow_state.report_unreadable", path = crate::view::home_short(p), error = e).into_owned()),
                None => t!("flow_state.no_report").into_owned(),
            };
            let mut row = ListRow::keyed(st.session_id.clone(), [mark.to_string(), step_badge(st.index, &st.name), step_status(flow, st), who]);
            row.detail = Some(report);
            row
        })
        .collect()
}

impl UiState {
    /// 지금 세션이 든 흐름 (sub면 그 main이 든 흐름)
    pub fn current_flow(&self) -> Option<&FlowInfo> {
        let main = self.sessions.get(&self.session_id).and_then(|i| i.parent_session_id.clone()).unwrap_or_else(|| self.session_id.clone());
        self.sessions.flow_of(&main)
    }

    /// 흐름 보기 창 (`flow.view`): 지금 세션이 든 흐름의 단계 줄. 커서는 지금 세션의 단계에
    pub fn flow_view_open(&mut self) {
        let Some(flow) = self.current_flow().cloned() else {
            let hint = self.hint(crate::keymap::Action::FlowHandoff, &t!("flow_state.hint_handoff"));
            self.notify(t!("flow_state.no_flow", hint = hint));
            return;
        };
        let rows = flow_rows(&flow, &self.sessions, &self.session_id);
        let title = t!("flow_state.title", path = crate::view::home_short(&flow.cwd), n = flow.steps.len());
        let mut l = ListView::new(title, rows, t!("flow_state.empty"));
        l.hint = t!("flow_state.list_hint").into_owned();
        l.picker.cursor = step_of(&flow, &self.session_id).and_then(|h| flow.steps.iter().position(|s| s.index == h.index)).unwrap_or(0);
        l.kind = ListKind::Flow { flow_id: flow.flow_id.clone() };
        self.list = Some(l);
    }

    /// 흐름 목록이 바뀌었다: 흐름 보기 창이 그 흐름이면 줄을 다시 만든다 (커서 줄은 그 단계 그대로). 흐름이 없어졌으면 닫는다
    pub fn flow_view_refresh(&mut self) {
        let Some(l) = self.list.as_ref() else { return };
        let ListKind::Flow { flow_id } = &l.kind else { return };
        let Some(flow) = self.sessions.flows.iter().find(|f| &f.flow_id == flow_id).cloned() else {
            self.list = None;
            return;
        };
        let keep = l.cursor_row().and_then(|r| r.key.clone());
        let rows = flow_rows(&flow, &self.sessions, &self.session_id);
        let n = flow.steps.len();
        if let Some(l) = self.list.as_mut() {
            l.rows = rows;
            l.title = t!("flow_state.title", path = crate::view::home_short(&flow.cwd), n = n).into_owned();
            if let Some(k) = keep {
                if let Some(i) = l.visible().iter().position(|r| r.key.as_deref() == Some(k.as_str())) {
                    l.picker.cursor = i;
                }
            }
        }
    }

    /// 흐름 보기 창에서 Enter: 그 단계 세션으로 (지운 세션이면 알린다)
    pub(crate) fn flow_view_go(&mut self, session: &str) -> Option<Effect> {
        if session == self.session_id {
            return None;
        }
        if self.sessions.get(session).is_none() {
            self.notify(t!("flow_state.step_gone", id = crate::sessions::short(session)));
            return None;
        }
        Some(Effect::SwitchSession(session.to_string()))
    }

    /// 흐름 보기 창에서 Ctrl+G: 커서 줄 단계의 보고 파일을 `$EDITOR`로 (승인 전에 고치면 그 글이 넘어간다, ADR-0036 "추가")
    pub(crate) fn flow_view_edit(&mut self, flow_id: &str) -> Option<Effect> {
        let session = self.list.as_ref()?.cursor_row()?.key.clone()?;
        let flow = self.sessions.flows.iter().find(|f| f.flow_id == flow_id)?;
        match flow.steps.iter().find(|s| s.session_id == session).and_then(|s| s.report_path.clone()) {
            Some(path) => Some(Effect::EditFile { path, then: None }),
            None => {
                self.notify(t!("flow_state.no_report_to_edit"));
                None
            }
        }
    }

    /// 사용자가 직접 넘기기 (`flow.handoff`, ADR-0036 결정 2): 입력창의 글이 보고, 비었으면 마지막으로 끝난 턴의 마지막 에이전트 글
    /// (`porchr handoff --last`처럼 끝난 턴의 글. 턴이 도는 동안은 입력창의 글만: 흘러 들어오는 글이나 중간 글이 보고가 되지 않게, 검토 R1).
    /// 확인 창을 거친다. 코어가 받지 않을 것(sub, 이미 넘긴 단계, 넘기기가 걸린 단계, `/clear`로 갈린 앞 세션)은 미리 알리기만 (검토 R8)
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
            // 마지막 턴(턴을 연 마지막 블록 뒤)의 마지막 에이전트 글
            let start = self.transcript.turn_starts().last().copied().unwrap_or(0);
            match self.transcript.items[start..].iter().rev().find_map(|i| match i {
                Item::Agent { text, .. } if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            }) {
                Some(t) => (t, false),
                None => {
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
        let first = report.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
        lines.push(format!("  {}", crate::view::truncate(first, 60)));
        self.confirm = Some(Confirm {
            title: t!("flow_state.confirm_title").into_owned(),
            lines,
            yes: vec![Effect::FlowHandoff { report, from_input }],
            alt: None,
            hint: Some(t!("flow_state.confirm_hint").into_owned()),
            alt_keys: None,
            cb: None,
        });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::sessions::tests::info;
    use porchr_proto::{FlowHandoffInfo, SessionState};

    pub fn flow(steps: Vec<(&str, &str, Option<HandoffState>)>) -> FlowInfo {
        FlowInfo {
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
    fn flow_view_lists_steps_with_state_and_goes_to_the_step() {
        let mut s = UiState::new("s2".into(), "/w".into(), None);
        s.sessions.set_all(vec![info("s1", SessionState::Idle, 1, 1), info("s2", SessionState::Idle, 2, 2)]);
        let dir = std::env::temp_dir().join(format!("porchr-flow-view-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let report = dir.join("01-요청-파악.md");
        std::fs::write(&report, "# 요청 파악 보고\n- 목표").unwrap();
        let mut f = flow(vec![("s1", "요청 파악", Some(HandoffState::Done)), ("s2", "분석", None)]);
        f.steps[0].report_path = Some(report.to_string_lossy().into_owned());
        s.sessions.set_flows(vec![f.clone()]);
        s.flow_view_open();
        let l = s.list.as_ref().expect("흐름 보기 창");
        assert!(matches!(&l.kind, ListKind::Flow { flow_id } if flow_id == "f1"));
        assert_eq!(l.rows[0].cells[1..3], ["① 요청 파악".to_string(), "넘김 · 고침".to_string()]);
        assert_eq!(l.rows[1].cells[..3], ["●".to_string(), "② 분석".to_string(), "진행 중".to_string()], "지금 세션의 단계, 넘기지 않은 마지막 단계");
        assert_eq!(l.picker.cursor, 1, "커서는 지금 세션의 단계");
        assert_eq!(l.rows[0].detail.as_deref(), Some("# 요청 파악 보고\n- 목표"), "미리 보기는 보고 파일 글");
        assert!(l.rows[1].detail.as_deref().is_some_and(|d| d.contains("보고가 없다")));
        // 흐름이 바뀌면 다시 만든다 (커서 줄은 그 단계 그대로)
        s.list.as_mut().unwrap().picker.cursor = 0;
        f.steps[1].handoff = Some(FlowHandoffInfo { handoff_id: "h9".into(), state: HandoffState::Awaiting, by: HandoffBy::Agent, requested_ts: 2, approved_ts: None, next_step: "리서치".into(), edited: false });
        s.sessions.update_flow(f.clone());
        s.flow_view_refresh();
        let l = s.list.as_ref().unwrap();
        assert_eq!(l.rows[1].cells[2], "승인 기다림");
        assert_eq!(l.picker.cursor, 0);
        assert_eq!(s.flow_view_go("s1"), Some(Effect::SwitchSession("s1".into())));
        assert_eq!(s.flow_view_go("gone"), None, "지운 단계 세션은 알리기만");
        assert_eq!(s.flow_view_edit("f1"), Some(Effect::EditFile { path: report.to_string_lossy().into_owned(), then: None }), "Ctrl+G: 보고 파일을 $EDITOR로");
        s.sessions.remove_flow("f1");
        s.flow_view_refresh();
        assert!(s.list.is_none(), "흐름이 없어지면 닫는다");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_flow_says_how_to_start_one_and_sub_steps_use_the_main_flow() {
        let mut s = UiState::new("sub1".into(), "/w".into(), None);
        let mut sub = info("sub1", SessionState::Idle, 2, 2);
        sub.parent_session_id = Some("s1".into());
        s.sessions.set_all(vec![info("s1", SessionState::Idle, 1, 1), sub]);
        s.flow_view_open();
        assert!(s.list.is_none());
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
        // 턴이 도는 동안은 입력창의 글만 (흘러 들어오는 글이 보고가 되지 않게, 검토 R1)
        s.input.clear();
        s.apply_event(&raw(2, EventBody::SessionState(porchr_proto::SessionStatePatch { state: Some(SessionState::Running), ..Default::default() })));
        s.flow_handoff_confirm();
        assert!(s.confirm.is_none(), "턴 중에 빈 입력창이면 넘기지 않는다");
        s.input.insert_str("턴 중에 쓴 보고");
        s.flow_handoff_confirm();
        let c = s.confirm.take().expect("턴 중에도 입력창의 글이면 넘긴다");
        assert!(c.lines.iter().any(|l| l.contains("그 턴이 끝나면")), "{:?}", c.lines);
    }

    /// 코어가 받지 않을 넘기기는 확인 창 없이 알린다 (검토 R8)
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
