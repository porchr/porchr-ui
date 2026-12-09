//! 에이전트 CLI의 상태 (찾음·판·로그인): 코어가 뜰 때 뒤에서 확인한 것 (`agents.get`, `agents.changed`). 화면 플러그인이
//! `porchr.agents()`로 읽는다 (porchr-code 모델 창: 로그인 안 됨·CLI 없음이면 창 전체를 안내로)
//!
//! - 사용자가 할 일이 있는 것(CLI를 찾지 못함, 로그인 안 됨)은 엔진이 오른쪽 위에 주의 알림을 한 번 띄운다: 붙을 때 이미 그렇거나,
//!   붙은 뒤 확인이 끝나 그렇게 됐을 때. 같은 문제는 다시 알리지 않는다 (풀렸다가 다시 생기면 알린다). 로그인 안 됨은 이 코어가 본
//!   로그인일 때만 (`login_checked`: 코어가 막 뜬 동안은 지난번 코어가 적어 둔 값이다)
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
    /// 코어가 `agents.get`을 모른다 (옛 코어)
    pub unsupported: bool,
    /// 이미 알린 문제 (에이전트마다)
    warned: BTreeMap<String, Problem>,
}

impl Agents {
    /// 붙을 때 받은 목록. 새로 알릴 것을 돌려준다 (에이전트, 문제)
    pub fn set_all(&mut self, list: Vec<AgentStatus>) -> Vec<(AgentStatus, Problem)> {
        self.unsupported = false;
        self.agents.clear();
        list.into_iter().filter_map(|s| self.update(s)).collect()
    }

    /// 한 에이전트의 새 상태 (`agents.changed`, `agents.check`의 답). 새로 알릴 것
    pub fn update(&mut self, s: AgentStatus) -> Option<(AgentStatus, Problem)> {
        let p = problem(&s);
        self.agents.insert(s.agent.clone(), s.clone());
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

/// `porchr.agents()`·`agent_check`의 한 에이전트: `{ agent, command, found, version, login, login_checked }` (모르면 nil)
pub fn status_json(s: &AgentStatus) -> Value {
    json!({ "agent": s.agent, "command": s.command, "found": s.found, "version": s.version, "login": s.login, "login_checked": s.login_checked })
}

/// `porchr.agents()`: 에이전트 이름 → 상태
pub fn agents_json(a: &Agents) -> Value {
    Value::Object(a.agents.iter().map(|(k, s)| (k.clone(), status_json(s))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(found: Option<bool>, login: Option<bool>) -> AgentStatus {
        AgentStatus { agent: "claude".into(), command: "claude".into(), found, version: None, login, login_checked: login.is_some() }
    }

    #[test]
    fn warns_once_per_problem_and_again_after_it_clears() {
        let mut a = Agents::default();
        assert!(a.set_all(vec![st(None, None)]).is_empty(), "모름은 알리지 않는다");
        assert_eq!(a.update(st(Some(false), None)).map(|w| w.1), Some(Problem::Missing), "확인이 끝나 찾지 못함");
        assert!(a.update(st(Some(false), None)).is_none(), "같은 문제는 한 번");
        assert_eq!(a.set_all(vec![st(Some(false), None)]).len(), 0, "다시 붙어도 같은 문제는 알리지 않는다");
        assert_eq!(a.update(st(Some(true), Some(false))).map(|w| w.1), Some(Problem::LoggedOut), "다른 문제");
        assert!(a.update(st(Some(true), Some(true))).is_none());
        assert_eq!(a.update(st(Some(true), Some(false))).map(|w| w.1), Some(Problem::LoggedOut), "풀렸다가 다시 생기면 알린다");
        assert_eq!(problem(&st(Some(false), Some(false))), Some(Problem::Missing), "찾지 못함이 먼저");
        let stale = AgentStatus { login_checked: false, ..st(None, Some(false)) };
        assert_eq!(problem(&stale), None, "지난번 코어가 적어 둔 로그인만으로는 알리지 않는다");
        let mut b = Agents::default();
        assert!(b.set_all(vec![stale]).is_empty());
        assert_eq!(b.update(st(Some(true), Some(false))).map(|w| w.1), Some(Problem::LoggedOut), "이 코어가 보면");
    }

    #[test]
    fn json_keeps_unknown_as_null() {
        let mut a = Agents::default();
        a.set_all(vec![AgentStatus { version: Some("2.1.335".into()), ..st(Some(true), None) }]);
        let v = agents_json(&a);
        assert_eq!(v["claude"]["version"], "2.1.335");
        assert!(v["claude"]["login"].is_null());
        assert_eq!(v["claude"]["found"], true);
        a.set_unsupported();
        assert_eq!(agents_json(&a), json!({}));
    }
}
