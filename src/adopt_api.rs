//! 플러그인 API 3의 에이전트 세션 이어받기 (로드맵 UP-6c2, ADR-0038·0039): 화면 묶음이 이어받기 창을 그릴 때 쓰는 읽기·동작.
//! 무엇을 이어받을 수 있나·이어받기는 코어(그 CLI 기록을 읽기만 한다)가 하고, 어떤 글로 어떻게 보이나·답을 받고 어디로 가나는 플러그인이 정한다.
//!
//! - `porchr.fetch("agent_sessions", { agent? })` → `{ sessions = { entry, … }, skipped, unreadable }` (코어 `agent_session.list`, 뒤에서:
//!   그 CLI 기록을 읽는 데 걸린다). 고친 때가 늦은 것부터. 에이전트를 주지 않으면 지금 세션의 에이전트. 묻지 못했으면 ok = false와 까닭 글
//!   (창에 그대로 보일 글). 도는 코어가 이어받기를 모르면(옛 코어) ok = true, `{ sessions = {}, unsupported = "까닭 글" }` (친 id·이름으로도
//!   이어받을 수 없다)
//! - entry = `{ agent_session_id, cwd, title, first_prompt, git_branch, created_ts, modified_ts, porchr_session_id, open }`,
//!   `open` = `{ pid, kind, entrypoint, cwd, text }` (porchr 밖에서 그 대화를 연 프로세스, `text`는 `pid 123 · interactive · cli · ~/폴더`)
//! - 동작 `session.adopt_id{ key, label?, agent?, fork?, cwd? }`: 이어받는다 (코어 `session.adopt`, 뒤에서: 앞 대화를 받을 때까지 30초까지).
//!   `key`는 에이전트 세션 id나 그 CLI의 이름, `label`은 알림에 쓰는 보이는 이름, `cwd`는 기록을 읽지 못했을 때 그 세션의 시작 폴더.
//!   콜백 `fn(ok, 답)`: 답 = `{ status, session_id, agent_session_id, open }`, status는 `adopted`·`forked`(새 porchr 세션 `session_id`)·
//!   `taken`(그 대화를 이미 가진 porchr 세션 `session_id`)·`open_elsewhere`(porchr 밖에서 열려 있다: 아무것도 만들지 않았다). 코어가 거절했거나
//!   알 수 없는 답이면 엔진이 오류로 알리고 ok = false (값은 그 글). 화면을 옮기는 일(그 세션으로 가기)은 플러그인이 한다: 엔진은 옮기지 않는다
//! - 동작 `session.adopt_conflict{ key, agent_session_id, label?, agent?, cwd?, open? }`: 충돌 창 (엔진 확인 창, ADR-0038 결정 4): y·Enter 그
//!   프로세스를 닫은 뒤 다시, f fork(원래 세션은 그대로 두고 그 대화를 이어받은 새 대화로), n·Esc 그만. 콜백은 다시 한 이어받기의 답
//!   (`session.adopt_id`와 같은 모양), 그만두었거나 다른 확인 창이 떠 있어 띄우지 않았으면 ok = false. porchr는 남의 프로세스를 끄지 않는다
//!
//! 막힌 질문의 충돌 창(질문이 `AGENT_SESSION_OPEN`)과 fork 오류 글도 여기 있다 (이어받기 창과 상관없이 엔진이 띄운다).
//! 표는 UI API라 Lua식 snake_case다. JSON null은 Lua nil.

use crate::overlay::{Confirm, ALT_FORK};
use crate::state::{Effect, UiState};
use porchr_proto::rpc::{AdoptResult, AdoptStatus, AgentSessionEntry, AgentSessionListParams, AgentSessionListResult, AgentSessionOpen};
use serde_json::{json, Value};

/// `~/경로` (집 폴더 아래면). 집 폴더를 모르면(빈 `HOME`) 그대로
pub fn tilde(path: &str) -> String {
    let home = std::env::var("HOME").ok();
    match home.as_deref().filter(|h| !h.is_empty()) {
        Some(h) if path == h => "~".into(),
        Some(h) => match path.strip_prefix(h).filter(|rest| rest.starts_with('/')) {
            Some(rest) => format!("~{rest}"),
            None => path.to_string(),
        },
        None => path.to_string(),
    }
}

/// 열고 있는 프로세스 한 줄: `pid 123 · interactive · cli · ~/폴더` (그 CLI가 적은 그대로)
pub fn open_text(o: &AgentSessionOpen) -> String {
    let mut parts = vec![format!("pid {}", o.pid)];
    parts.extend(o.kind.clone());
    parts.extend(o.entrypoint.clone());
    parts.extend(o.cwd.as_deref().map(tilde));
    parts.join(" · ")
}

fn open_json(o: &AgentSessionOpen) -> Value {
    json!({ "pid": o.pid, "kind": o.kind, "entrypoint": o.entrypoint, "cwd": o.cwd, "text": open_text(o) })
}

fn entry_json(e: &AgentSessionEntry) -> Value {
    json!({
        "agent_session_id": e.agent_session_id,
        "cwd": e.cwd,
        "title": e.title,
        "first_prompt": e.first_prompt,
        "git_branch": e.git_branch,
        "created_ts": e.created_ts,
        "modified_ts": e.modified_ts,
        "porchr_session_id": e.porchr_session_id,
        "open": e.open.as_ref().map(open_json),
    })
}

/// `porchr.fetch("agent_sessions")`의 답
pub fn list_json(r: &AgentSessionListResult) -> Value {
    json!({ "sessions": r.sessions.iter().map(entry_json).collect::<Vec<_>>(), "skipped": r.skipped, "unreadable": r.unreadable })
}

/// 지금 세션의 에이전트 (모르면 claude)
fn current_agent(st: &UiState) -> String {
    st.sessions.get(&st.session_id).map(|i| i.agent.clone()).unwrap_or_else(|| "claude".into())
}

/// 있어도 되는 글 칸 (없거나 nil이면 None)
fn opt_str(args: &Value, k: &str, name: &str) -> Result<Option<String>, String> {
    match args.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(v)) => Ok(Some(v.clone())),
        Some(_) => Err(t!("plugin.action_arg_missing", name = name, arg = k).into_owned()),
    }
}

/// `porchr.fetch("agent_sessions", { agent? })`의 인자 → 코어에 물을 것 (폴더로 거르지 않는다: 지금 폴더 아래가 먼저인 것은 플러그인이 정한다)
pub fn list_params(args: &Value, st: &UiState) -> Result<AgentSessionListParams, String> {
    let agent = opt_str(args, "agent", "agent_sessions")?.unwrap_or_else(|| current_agent(st));
    Ok(AgentSessionListParams { agent, cwd: None })
}

/// 이어받을 것 (`session.adopt_id`·`session.adopt_conflict`의 인자)
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub agent: String,
    pub key: String,
    pub label: String,
    pub fork: bool,
    pub cwd: Option<String>,
}

impl Asked {
    /// 인자 표 → 이어받을 것 (`key`가 있는가는 `missing_arg`가 봤다). `label`이 없으면 `key`
    pub fn from_args(name: &str, args: &Value, st: &UiState) -> Result<Asked, String> {
        let key = opt_str(args, "key", name)?.unwrap_or_default();
        let fork = match args.get("fork") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(t!("plugin.action_arg_missing", name = name, arg = "fork").into_owned()),
        };
        Ok(Asked {
            agent: opt_str(args, "agent", name)?.unwrap_or_else(|| current_agent(st)),
            label: opt_str(args, "label", name)?.unwrap_or_else(|| key.clone()),
            key,
            fork,
            cwd: opt_str(args, "cwd", name)?,
        })
    }

    pub fn effect(self, cb: Option<u64>) -> Effect {
        Effect::Adopt { agent: self.agent, key: self.key, label: self.label, fork: self.fork, cwd: self.cwd, cb }
    }
}

/// 이어받기의 답 → 콜백 값. 엔진이 알릴 오류(모르는 답·답에 세션이 없음)면 그 글
pub fn answer_json(r: &AdoptResult) -> Result<Value, String> {
    let status = match (r.status, &r.session_id) {
        (AdoptStatus::Adopted, Some(_)) => "adopted",
        (AdoptStatus::Forked, Some(_)) => "forked",
        (AdoptStatus::Taken, Some(_)) => "taken",
        (AdoptStatus::OpenElsewhere, _) => "open_elsewhere",
        (status, id) => {
            let status = serde_json::to_value(status).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| "?".into());
            return Err(t!("app.adopt_unknown", status = status, id = id.as_deref().unwrap_or("-")).into_owned());
        }
    };
    Ok(json!({ "status": status, "session_id": r.session_id, "agent_session_id": r.agent_session_id, "open": r.open.as_ref().map(open_json) }))
}

/// 코어가 거절한 이어받기의 알림 글 (옛 코어는 그렇다고, 그 밖은 코어 글 그대로)
pub fn failed_text(code: Option<i64>, message: &str, label: &str) -> String {
    match code {
        Some(porchr_proto::rpc::code::METHOD_NOT_FOUND) => t!("app.adopt_unsupported").into_owned(),
        _ => t!("app.adopt_failed", name = label, error = message).into_owned(),
    }
}

/// fork 오류의 알림 글 (`session.fork`): 턴 도중·아직 대화 없음·옛 코어는 까닭을, 그 밖은 코어 글 그대로
pub fn fork_error_text(code: Option<i64>, message: &str, session_id: &str) -> String {
    use porchr_proto::rpc::code;
    let id = crate::sessions::short(session_id);
    match code {
        Some(code::SESSION_BUSY) => t!("app.fork_busy", id = id).into_owned(),
        Some(code::INVALID_PARAMS) => t!("app.fork_no_conversation", id = id).into_owned(),
        Some(code::METHOD_NOT_FOUND) => t!("app.fork_unsupported").into_owned(),
        _ => t!("app.fork_failed", id = id, error = message).into_owned(),
    }
}

/// `open` 인자 표 → 열고 있는 프로세스 (`pid`가 수가 아니면 모르는 것으로)
fn open_from(v: Option<&Value>) -> Option<AgentSessionOpen> {
    let v = v?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(String::from);
    Some(AgentSessionOpen { pid: u32::try_from(v.get("pid")?.as_u64()?).ok()?, kind: s("kind"), entrypoint: s("entrypoint"), cwd: s("cwd") })
}

impl UiState {
    /// 충돌 창 (`session.adopt_conflict`, ADR-0038 결정 4): 이어받으려는 에이전트 세션이 porchr 밖에서 열려 있다. y·Enter 그 프로세스를
    /// 닫은 뒤 다시, f fork, n·Esc 그만 (아무것도 만들지 않았다). 콜백은 다시 한 이어받기의 답에 실리고, 그만두면 ok = false.
    /// 다른 확인 창이 떠 있으면 덮지 않고 알리기만 한다 (콜백도 ok = false)
    pub(crate) fn adopt_conflict_action(&mut self, args: &Value, cb: Option<u64>) -> Result<Vec<Effect>, String> {
        let asked = Asked::from_args("session.adopt_conflict", args, self)?;
        let agent_session_id = opt_str(args, "agent_session_id", "session.adopt_conflict")?.unwrap_or_default();
        let open = open_from(args.get("open"));
        let who = open.as_ref().map(open_text).unwrap_or_else(|| t!("adopt.open_unknown").into_owned());
        if self.confirm.is_some() {
            self.warn(t!("app.adopt_open_later", name = asked.label, who = who));
            return Ok(cb.map(|id| Effect::PluginCallback { id, ok: false, value: None }).into_iter().collect());
        }
        let short = crate::sessions::short(&agent_session_id);
        let again = |fork| Asked { fork, ..asked.clone() }.effect(cb);
        let (yes, alt) = (again(false), again(true));
        self.open_confirm(Confirm {
            kind: "adopt_open",
            title: t!("adopt.conflict_title").into_owned(),
            lines: vec![t!("adopt.conflict_line", name = asked.label, id = short, who = who).into_owned(), String::new(), t!("adopt.conflict_why").into_owned()],
            yes: vec![yes],
            alt: Some(vec![alt]),
            hint: Some(t!("adopt.conflict_hint").into_owned()),
            alt_keys: Some(ALT_FORK),
            cb,
            cb_in_effects: true,
            ..Default::default()
        });
        Ok(vec![])
    }

    /// 이어 가기가 막혔다 (`prompt`가 `AGENT_SESSION_OPEN`, ADR-0038 결정 4): 그 대화가 porchr 밖에서 열려 있다. 코어 글(pid·폴더) 그대로.
    /// y·Enter 그 프로세스를 닫은 뒤 다시 보내기, f 이 세션을 fork해서 그 글을 새 세션에 보내기, n·Esc 그만 (글은 입력창에 남는다)
    pub fn prompt_conflict(&mut self, text: String, message: String) {
        self.open_confirm(Confirm {
            kind: "prompt_open",
            title: t!("adopt.conflict_title").into_owned(),
            lines: vec![message],
            yes: vec![Effect::Prompt(text.clone())],
            alt: Some(vec![Effect::ForkSession { session_id: self.session_id.clone(), then_prompt: Some(text) }]),
            hint: Some(t!("adopt.prompt_conflict_hint").into_owned()),
            alt_keys: Some(ALT_FORK),
            ..Default::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::ConfirmOutcome;

    fn entry(id: &str, open: Option<AgentSessionOpen>) -> AgentSessionEntry {
        AgentSessionEntry {
            agent_session_id: id.into(),
            cwd: "/w".into(),
            title: Some("이름".into()),
            first_prompt: None,
            git_branch: Some("main".into()),
            created_ts: None,
            modified_ts: 7,
            porchr_session_id: None,
            open,
        }
    }

    /// 목록의 표: Lua식 칸, 열린 프로세스는 글 한 줄도 (그 CLI가 적은 그대로)
    #[test]
    fn list_json_has_lua_fields_and_open_text() {
        let o = AgentSessionOpen { pid: 7, kind: Some("interactive".into()), entrypoint: Some("cli".into()), cwd: Some("/w".into()) };
        let v = list_json(&AgentSessionListResult { sessions: vec![entry("a1", Some(o)), entry("a2", None)], skipped: 2, unreadable: None });
        assert_eq!(v["skipped"], 2);
        assert_eq!(v["sessions"][0]["agent_session_id"], "a1");
        assert_eq!(v["sessions"][0]["git_branch"], "main");
        assert_eq!(v["sessions"][0]["open"]["text"], "pid 7 · interactive · cli · /w");
        assert!(v["sessions"][1]["open"].is_null());
    }

    /// 답의 표: 세션이 없는 adopted·모르는 답은 엔진이 알릴 오류 글
    #[test]
    fn answers_become_lua_tables_or_error_texts() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let r = |status, id: Option<&str>| AdoptResult { status, session_id: id.map(String::from), agent_session_id: "aaaa1111-x".into(), open: None };
        assert_eq!(answer_json(&r(AdoptStatus::Adopted, Some("n1"))).unwrap()["status"], "adopted");
        assert_eq!(answer_json(&r(AdoptStatus::Forked, Some("n1"))).unwrap()["status"], "forked");
        assert_eq!(answer_json(&r(AdoptStatus::Taken, Some("o1"))).unwrap()["session_id"], "o1");
        assert_eq!(answer_json(&r(AdoptStatus::OpenElsewhere, None)).unwrap()["status"], "open_elsewhere");
        assert!(answer_json(&r(AdoptStatus::Adopted, None)).unwrap_err().contains("상태 adopted, 세션 -"));
        assert!(answer_json(&r(AdoptStatus::Unknown, Some("z"))).unwrap_err().contains("알 수 없다"));
        assert!(failed_text(Some(porchr_proto::rpc::code::METHOD_NOT_FOUND), "x", "바깥").contains("옛 코어"));
        assert!(failed_text(Some(porchr_proto::rpc::code::AGENT_SESSION_TAKEN), "이어받지 않았다: 지우는 중인 …", "바깥").contains("바깥을 이어받지 못했다: 이어받지 않았다: 지우는 중인"));
    }

    /// 충돌 창: y 다시·f fork의 이어받기가 콜백을 싣고, n은 콜백만 (ok = false). 다른 확인 창이 떠 있으면 덮지 않고 알리기만
    #[test]
    fn conflict_window_carries_the_callback_in_its_adopt() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut s = UiState::new("s".into(), "/w".into(), None);
        let args = json!({ "key": "a1", "label": "바깥", "agent_session_id": "aaaa1111-x", "open": { "pid": 7, "kind": "interactive", "entrypoint": "cli", "cwd": "/w" } });
        assert_eq!(s.adopt_conflict_action(&args, Some(9)).unwrap(), vec![]);
        let c = s.confirm.as_ref().unwrap();
        assert!(c.lines[0].contains("바깥 (aaaa1111)") && c.lines[0].contains("pid 7 · interactive · cli · /w"), "{:?}", c.lines);
        let adopt = |fork| Effect::Adopt { agent: "claude".into(), key: "a1".into(), label: "바깥".into(), fork, cwd: None, cb: Some(9) };
        assert_eq!(c.yes, vec![adopt(false)]);
        assert_eq!(c.alt, Some(vec![adopt(true)]));
        assert_eq!(c.key(&ratatui::crossterm::event::KeyEvent::new(ratatui::crossterm::event::KeyCode::Char('f'), ratatui::crossterm::event::KeyModifiers::NONE)), ConfirmOutcome::Alt);
        assert_eq!(s.confirm_answer(ConfirmOutcome::Yes), vec![adopt(false)], "예는 이어받기만 (콜백은 그 답에)");
        s.adopt_conflict_action(&args, Some(9)).unwrap();
        assert_eq!(s.confirm_answer(ConfirmOutcome::No), vec![Effect::PluginCallback { id: 9, ok: false, value: None }], "그만이면 콜백만");
        // 다른 확인 창이 떠 있으면 덮지 않는다
        s.open_confirm(Confirm { title: "지우기".into(), yes: vec![Effect::DeleteSessions(vec!["x".into()])], ..Default::default() });
        assert_eq!(s.adopt_conflict_action(&args, Some(9)).unwrap(), vec![Effect::PluginCallback { id: 9, ok: false, value: None }]);
        assert_eq!(s.confirm.as_ref().map(|c| c.yes.clone()), Some(vec![Effect::DeleteSessions(vec!["x".into()])]), "지우기 확인 창은 그대로");
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("porchr 밖에서 열려 있다")), "{:?}", s.notice);
    }

    /// 막힌 질문의 충돌 창: y 다시 보내기, f fork해서 보내기
    #[test]
    fn prompt_conflict_window() {
        let mut s = UiState::new("s".into(), "/w".into(), None);
        s.prompt_conflict("막힌 질문".into(), "이어 가지 않았다: …".into());
        let c = s.confirm.as_ref().unwrap();
        assert_eq!(c.yes, vec![Effect::Prompt("막힌 질문".into())]);
        assert_eq!(c.alt, Some(vec![Effect::ForkSession { session_id: "s".into(), then_prompt: Some("막힌 질문".into()) }]));
    }

    /// fork 오류 글: 턴 도중·아직 대화 없음·옛 코어는 까닭, 그 밖은 코어 글 그대로
    #[test]
    fn fork_error_texts() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        use porchr_proto::rpc::code;
        assert!(fork_error_text(Some(code::SESSION_BUSY), "busy", "abcdefgh-1").contains("턴 도중"));
        assert!(fork_error_text(Some(code::INVALID_PARAMS), "x", "abcdefgh-1").contains("아직 대화가 없다"));
        assert!(fork_error_text(Some(code::METHOD_NOT_FOUND), "x", "abcdefgh-1").contains("옛 코어"));
        let missing = fork_error_text(Some(code::AGENT_SESSION_MISSING), "fork하지 않았다: fork할 에이전트 대화 …의 기록이 없다", "abcdefgh-1");
        assert!(missing.contains("abcdefgh") && missing.contains("기록이 없다"), "{missing}");
    }
}
