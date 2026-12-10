//! 플러그인 API 3의 목록 창 읽기: 화면 묶음이 목록 창(키맵 목록·창 도움말·흐름 보기·보드 가져오기 …)을
//! 그릴 때 읽는 것. 무엇이 있나는 엔진이 알고, 어떤 글로 어떻게 보이나는 플러그인이 정한다.
//!
//! - `porchr.keymap.list()`: 키맵 목록 `{ leader, items = { {place, keys, desc} } }` (엔진이 모은 키맵: 같은 키·설명·창이면 모드를 합친 줄,
//!   숨긴 키는 뒤로, 키를 묶은 플러그인이 없으면 내장 키맵 줄도). `place`는 그 키가 듣는 곳의 엔진 글 (모드 이름표·창 이름)
//! - `porchr.keymap.list({ win = name })`: 지금 모드에서 그 창에만 묶인 키 `{ label, items = { {keys, desc} } }` (숨긴 것 빼고, 정의한 차례).
//!   `label`은 그 창의 엔진 이름 (트리·대화 창 …)
//! - `porchr.flows()`: 엔진이 아는 흐름 (코어의 `flow.list`·`flows.changed`), 바뀌면 `on_ui("flows")` (`$EDITOR`로 파일을 고친 뒤에도:
//!   보고 파일 글이 바뀌었을 수 있다)
//! - `porchr.flow.report(flow_id, index)`: 그 단계 보고 파일의 지금 글 (보고 파일이 없으면 nil, 읽지 못하면 nil과 까닭)
//! - 엔진 동작 `flow.end{flow_id, reopen}`: 흐름을 끝낸다 (`reopen`이면 다시 연다, 코어 `flow.end`). 바뀐 흐름은 `on_ui("flows")`로 온다
//! - `porchr.fetch("board", { session })`: 그 세션의 맥락 보드 `{ session_id, items, sections }` (`porchr.board()`·`board_sections()`와 같은 모양)
//!
//! 표는 UI API라 Lua식 snake_case다. JSON null은 Lua nil.

use crate::state::UiState;
use porchr_proto::{Board, FlowInfo};
use serde_json::{json, Value};

/// 맥락 보드 항목 (`porchr.board()`와 같은 모양)
pub fn board_items(board: &Board) -> Value {
    Value::Array(
        board
            .items
            .iter()
            .map(|i| json!({"id": i.id, "kind": i.kind.name(), "text": i.text, "detail": i.detail, "done": i.done, "seq": i.seq, "seq_session": i.seq_session}))
            .collect(),
    )
}

/// 맥락 보드의 칸 (`porchr.board_sections()`와 같은 모양): 기본 넷 → 설정 칸 → 세션 칸, 칸이 없는 항목의 칸은 뒤에
pub fn board_sections(board: &Board) -> Value {
    Value::Array(
        crate::board::sections(board)
            .into_iter()
            .map(|c| {
                json!({"kind": c.kind.name(), "title": c.title, "desc": c.desc, "source": match c.source {
                    porchr_proto::SectionSource::Builtin => "builtin",
                    porchr_proto::SectionSource::Config => "config",
                    _ => "session",
                }})
            })
            .collect(),
    )
}

/// `porchr.fetch("board", { session })`의 답
pub fn board_fetched(session_id: &str, board: &Board) -> Value {
    json!({ "session_id": session_id, "items": board_items(board), "sections": board_sections(board) })
}

/// 흐름 하나 (`porchr.flows()`의 한 칸). 넘기기 상태는 `awaiting` | `approved` | `done` | `unknown`, 넘긴 이는 `agent` | `user` | `unknown`.
/// `ended_ts`: 사용자가 흐름을 끝낸 시각 (끝내지 않았으면 nil)
fn flow(f: &FlowInfo) -> Value {
    let steps: Vec<Value> = f
        .steps
        .iter()
        .map(|s| {
            json!({
                "index": s.index,
                "name": s.name,
                "session_id": s.session_id,
                "earlier_session_ids": s.earlier_session_ids,
                "started_ts": s.started_ts,
                "report_path": s.report_path,
                "handoff": s.handoff.as_ref().map(|h| json!({
                    "state": serde_json::to_value(h.state).unwrap_or(Value::Null),
                    "by": serde_json::to_value(h.by).unwrap_or(Value::Null),
                    "edited": h.edited,
                    "next_step": h.next_step,
                })),
            })
        })
        .collect();
    json!({ "flow_id": f.flow_id, "cwd": f.cwd, "created_ts": f.created_ts, "ended_ts": f.ended_ts, "steps": steps })
}

/// `porchr.flows()`: 엔진이 아는 흐름 전부 (코어가 준 차례)
pub fn flows(st: &UiState) -> Value {
    Value::Array(st.sessions.flows.iter().map(flow).collect())
}

/// 바뀌었나를 보는 지문 (`on_ui("flows")`): 흐름 목록과 `$EDITOR`로 파일을 고친 수 (보고 파일을 고쳤으면 흐름 보기가 다시 읽는다)
pub fn flows_fingerprint(st: &UiState) -> u64 {
    crate::status_api::fingerprint(&json!([flows(st), st.report_edits]))
}

/// 그 단계의 보고 파일 자리 (흐름·단계·보고 파일이 없으면 None): 엔진 동작 `flow.edit_report{flow_id, index}`.
/// 글(`porchr.flow.report`)은 `porchr.flows()`의 `report_path`를 Lua 함수가 읽는다
pub fn report_path(st: &UiState, flow_id: &str, index: u32) -> Option<String> {
    st.sessions.flows.iter().find(|f| f.flow_id == flow_id)?.steps.iter().find(|s| s.index == index)?.report_path.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use porchr_proto::{FlowHandoffInfo, FlowStepInfo, HandoffBy, HandoffState};

    fn step(index: u32, report: Option<&str>, handoff: Option<HandoffState>) -> FlowStepInfo {
        FlowStepInfo {
            index,
            name: format!("단계{index}"),
            session_id: format!("s{index}"),
            earlier_session_ids: vec![],
            started_ts: 0,
            report_path: report.map(String::from),
            handoff: handoff.map(|state| FlowHandoffInfo {
                handoff_id: "h".into(),
                state,
                by: HandoffBy::User,
                requested_ts: 0,
                approved_ts: None,
                next_step: "다음".into(),
                edited: true,
            }),
        }
    }

    /// 흐름의 단계·넘기기 상태 이름, 보고 파일 자리
    #[test]
    fn flows_and_reports() {
        let dir = std::path::PathBuf::from("/flows/f1");
        let p = dir.join("01-a.md");
        let mut st = UiState::new("s1".into(), "/".into(), None);
        st.sessions.flows = vec![FlowInfo { ended_ts: None,
            flow_id: "f1".into(),
            cwd: "/w".into(),
            created_ts: 1,
            path: dir.display().to_string(),
            steps: vec![step(1, Some(p.to_str().unwrap()), Some(HandoffState::Done)), step(2, Some("/없는/곳.md"), None), step(3, None, Some(HandoffState::Awaiting))],
        }];
        let v = flows(&st);
        assert_eq!(v[0]["steps"][0]["handoff"]["state"], "done");
        assert_eq!(v[0]["steps"][0]["handoff"]["by"], "user");
        assert_eq!(v[0]["steps"][0]["handoff"]["edited"], true);
        assert_eq!(v[0]["steps"][2]["handoff"]["state"], "awaiting");
        assert!(v[0]["steps"][1]["handoff"].is_null());
        assert_eq!(report_path(&st, "f1", 1).as_deref(), p.to_str());
        assert_eq!(report_path(&st, "f1", 3), None, "보고 파일이 없다");
        assert_eq!(report_path(&st, "없는 흐름", 1), None);
        let fp = flows_fingerprint(&st);
        st.sessions.flows[0].steps[2].handoff = None;
        assert_ne!(flows_fingerprint(&st), fp, "넘기기 상태가 바뀌면 지문도");
        assert!(flows(&st)[0]["ended_ts"].is_null(), "끝내지 않은 흐름");
        let fp = flows_fingerprint(&st);
        st.sessions.flows[0].ended_ts = Some(9);
        assert_eq!(flows(&st)[0]["ended_ts"], 9, "끝낸 시각");
        assert_ne!(flows_fingerprint(&st), fp, "끝내면 지문도");
    }
}
