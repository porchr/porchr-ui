//! 에이전트 CLI의 상태 (찾음·판·로그인·고를 수 있는 모델): 코어가 뜰 때 뒤에서 확인한 것 (`agents.get`, `agents.changed`). 화면 플러그인이
//! `porchr.agents()`로 읽는다 (porchr-code 모델 창: 로그인 안 됨·CLI 없음이면 창 전체를 안내로)
//!
//! - 사용자가 할 일이 있는 것(CLI를 찾지 못함, 로그인 안 됨)은 엔진이 오른쪽 위에 주의 알림을 한 번 띄운다: 붙을 때 이미 그렇거나,
//!   붙은 뒤 확인이 끝나 그렇게 됐을 때. 같은 문제는 다시 알리지 않는다 (풀렸다가 다시 생기면 알린다). 로그인 안 됨은 이 코어가 본
//!   로그인일 때만 (`login_checked`: 코어가 막 뜬 동안은 지난번 코어가 적어 둔 값이다)
//! - 알리는 것은 기본 에이전트와 지금 세션의 에이전트뿐이다: 깔지 않은(쓰지 않는) 에이전트로 켤 때마다 알리지 않게
//! - 옛 코어(`agents.get`을 모른다)면 모두 모름: 모델 창은 지금처럼 목록

use porchr_proto::rpc::AgentStatus;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// 사용자가 할 일이 있는 상태
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// 실행 파일을 찾지 못했거나 실행하지 못했다
    Missing,
    /// 로그인하지 않았다
    LoggedOut,
}

pub fn problem(s: &AgentStatus) -> Option<Problem> {
    if s.found == Some(false) {
        return Some(Problem::Missing);
    }
    (s.login == Some(false) && s.login_checked).then_some(Problem::LoggedOut)
}

/// 코어에서 받은 에이전트 상태
#[derive(Debug, Default, Clone)]
pub struct Agents {
    /// 에이전트 이름 → 상태
    pub agents: BTreeMap<String, AgentStatus>,
    /// 에이전트를 고르지 않고 연 새 세션의 에이전트 (코어의 설정 파일 값). 모르면 없다 (옛 코어)
    pub default: Option<String>,
    /// 코어가 `agents.get`을 모른다 (옛 코어)
    pub unsupported: bool,
    /// 권한 모드를 이미 물은 에이전트: 닫으면(Esc) 세션을 옮길 때마다 다시 묻지 않는다
    pub asked_mode: std::collections::BTreeSet<String>,
    /// 이미 알린 문제 (에이전트마다)
    warned: BTreeMap<String, Problem>,
}

/// 플러그인에 보이는 것 ([`agents_json`]이 읽는 칸): 바뀌었는지 맞대려고 남겨 둔다
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    agents: BTreeMap<String, AgentStatus>,
    default: Option<String>,
}

impl Agents {
    pub fn shown(&self) -> Shown {
        Shown { agents: self.agents.clone(), default: self.default.clone() }
    }

    /// 그때 보인 것 그대로인가
    pub fn is_shown(&self, s: &Shown) -> bool {
        self.agents == s.agents && self.default == s.default
    }

    /// 기본 에이전트의 이름
    pub fn default_agent(&self) -> &str {
        self.default.as_deref().unwrap_or("claude")
    }

    /// 에이전트를 고르지 않은 새 세션을 만들 때 코어에 보낼 이름: 코어가 그때의 설정으로 정하게 비운다. 그것을 모르는 옛 코어면 claude
    pub fn unpicked(&self) -> &'static str {
        if self.default.is_some() { "" } else { "claude" }
    }

    /// 사람에게 보이는 이름: 코어가 알린 것, 모르면 아는 이름
    pub fn label(&self, agent: &str) -> String {
        self.agents.get(agent).and_then(|s| s.display_name.clone()).unwrap_or_else(|| crate::usage::agent_label(agent))
    }

    /// 붙을 때 받은 목록. `current`: 지금 세션의 에이전트. 새로 알릴 것을 돌려준다 (에이전트, 문제)
    pub fn set_all(&mut self, list: Vec<AgentStatus>, default: Option<String>, current: &str) -> Vec<(AgentStatus, Problem)> {
        self.unsupported = false;
        self.default = default;
        self.agents.clear();
        list.into_iter().filter_map(|s| self.update(s, current)).collect()
    }

    /// 한 에이전트의 새 상태 (`agents.changed`, `agents.check`의 답). 새로 알릴 것
    pub fn update(&mut self, s: AgentStatus, current: &str) -> Option<(AgentStatus, Problem)> {
        let p = problem(&s);
        self.agents.insert(s.agent.clone(), s.clone());
        if s.agent != self.default_agent() && s.agent != current {
            return None;
        }
        match p {
            None => {
                self.warned.remove(&s.agent);
                None
            }
            Some(p) if self.warned.get(&s.agent) == Some(&p) => None,
            Some(p) => {
                self.warned.insert(s.agent.clone(), p);
                Some((s, p))
            }
        }
    }

    /// 옛 코어: 모두 모름 (앞 코어에서 받은 값을 버린다)
    pub fn set_unsupported(&mut self) {
        self.agents.clear();
        self.unsupported = true;
    }
}

/// `agent_check`의 한 에이전트: `{ agent, command, found, version, login, login_checked, display_name, permission_modes, models }` (모르면 nil)
pub fn status_json(s: &AgentStatus) -> Value {
    let modes = (!s.permission_modes.is_empty()).then_some(&s.permission_modes);
    let models = (!s.models.is_empty()).then(|| crate::status_api::models_json(&s.models));
    json!({ "agent": s.agent, "command": s.command, "found": s.found, "version": s.version, "login": s.login, "login_checked": s.login_checked,
        "display_name": s.display_name, "permission_modes": modes, "models": models })
}

/// `porchr.agents()`: 에이전트 이름 → 상태 ([`status_json`]의 칸과 `default`: 기본 에이전트인가)
pub fn agents_json(a: &Agents) -> Value {
    let one = |(k, s): (&String, &AgentStatus)| {
        let mut v = status_json(s);
        v["default"] = json!(k == a.default_agent());
        (k.clone(), v)
    };
    Value::Object(a.agents.iter().map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(found: Option<bool>, login: Option<bool>) -> AgentStatus {
        AgentStatus { agent: "claude".into(), command: "claude".into(), found, version: None, login, login_checked: login.is_some(), display_name: None, permission_modes: vec![], models: vec![] }
    }

    #[test]
    fn warns_once_per_problem_and_again_after_it_clears() {
        let mut a = Agents::default();
        assert!(a.set_all(vec![st(None, None)], None, "claude").is_empty(), "모름은 알리지 않는다");
        assert_eq!(a.update(st(Some(false), None), "claude").map(|w| w.1), Some(Problem::Missing), "확인이 끝나 찾지 못함");
        assert!(a.update(st(Some(false), None), "claude").is_none(), "같은 문제는 한 번");
        assert_eq!(a.set_all(vec![st(Some(false), None)], None, "claude").len(), 0, "다시 붙어도 같은 문제는 알리지 않는다");
        assert_eq!(a.update(st(Some(true), Some(false)), "claude").map(|w| w.1), Some(Problem::LoggedOut), "다른 문제");
        assert!(a.update(st(Some(true), Some(true)), "claude").is_none());
        assert_eq!(a.update(st(Some(true), Some(false)), "claude").map(|w| w.1), Some(Problem::LoggedOut), "풀렸다가 다시 생기면 알린다");
        assert_eq!(problem(&st(Some(false), Some(false))), Some(Problem::Missing), "찾지 못함이 먼저");
        let stale = AgentStatus { login_checked: false, ..st(None, Some(false)) };
        assert_eq!(problem(&stale), None, "지난번 코어가 적어 둔 로그인만으로는 알리지 않는다");
        let mut b = Agents::default();
        assert!(b.set_all(vec![stale], None, "claude").is_empty());
        assert_eq!(b.update(st(Some(true), Some(false)), "claude").map(|w| w.1), Some(Problem::LoggedOut), "이 코어가 보면");
    }

    #[test]
    fn json_keeps_unknown_as_null() {
        let mut a = Agents::default();
        a.set_all(vec![AgentStatus { version: Some("2.1.335".into()), ..st(Some(true), None) }], None, "claude");
        let v = agents_json(&a);
        assert_eq!(v["claude"]["version"], "2.1.335");
        assert!(v["claude"]["login"].is_null());
        assert_eq!(v["claude"]["found"], true);
        assert!(v["claude"]["models"].is_null(), "받은 목록이 없으면 nil");
        let m = porchr_proto::AgentModel { value: "opus".into(), display_name: None, description: None, resolved_model: None, supports_effort: None, effort_levels: vec!["low".into()] };
        a.update(AgentStatus { models: vec![m], ..st(Some(true), None) }, "claude");
        assert_eq!((&agents_json(&a)["claude"]["models"][0]["value"], &agents_json(&a)["claude"]["models"][0]["effort_levels"][0]), (&json!("opus"), &json!("low")));
        a.set_unsupported();
        assert_eq!(agents_json(&a), json!({}));
    }

    /// 알리는 것은 기본 에이전트와 지금 세션의 에이전트뿐이다: 깔지 않은 다른 에이전트로 켤 때마다 알리지 않는다. 상태는 그래도 안다
    #[test]
    fn only_agents_in_use_are_warned_about() {
        let grok = |found, login| AgentStatus { agent: "grok".into(), display_name: Some("Grok".into()), permission_modes: vec!["manual".into(), "auto".into()], ..st(found, login) };
        let mut a = Agents::default();
        assert!(a.set_all(vec![st(Some(true), Some(true)), grok(Some(false), None)], None, "claude").is_empty());
        let v = agents_json(&a);
        assert_eq!((&v["grok"]["found"], &v["grok"]["default"], &v["claude"]["default"]), (&json!(false), &json!(false), &json!(true)));
        assert_eq!((&v["grok"]["permission_modes"], &v["claude"]["permission_modes"]), (&json!(["manual", "auto"]), &json!(null)), "모르면 nil");
        assert_eq!((a.label("grok"), a.label("claude"), a.label("새것")), ("Grok".into(), "Claude Code".into(), "새것".into()));
        assert_eq!(a.update(grok(Some(true), Some(false)), "grok").map(|w| w.1), Some(Problem::LoggedOut), "지금 세션의 에이전트");
        assert_eq!(a.set_all(vec![grok(Some(false), None)], Some("grok".into()), "claude").len(), 1, "기본 에이전트");
        assert_eq!((a.default_agent(), a.unpicked()), ("grok", ""));
        assert_eq!(Agents::default().unpicked(), "claude", "옛 코어");
    }
}
