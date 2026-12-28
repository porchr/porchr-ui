//! 구독 사용량: 코어가 모든 세션의 `rate_limit` 이벤트에서 모은 에이전트마다 가장 최근 값
//! (`usage.get`, `usage.changed`). 화면 플러그인이 `porchr.usage()`로 읽는다 (머리줄의 `ses 5% (4h32m) | wk 7% (4d23h)`,
//! porchr-code statusline. 사용량 창 `usage.view`도 화면 플러그인: porchr-code pickers)
//!
//! - 값은 에이전트 CLI가 준 그대로 그린다 (바꾸는 것은 표현뿐). 창 이름·상태 글도 받은 그대로
//! - 남은 시간 글은 사용자 Claude Code 상태줄과 같다 (머리줄의 색 셋은 화면 플러그인 것)
//! - 옛 코어(`usage.get`을 모른다)면 지금 세션의 `rate_limit`만 쓴다

use porchr_proto::rpc::AgentUsage;
use porchr_proto::RateLimit;
use std::collections::BTreeMap;

/// Claude 창 이름 (`unifiedWindows`의 키). 머리줄은 이 둘을 쓴다
pub const FIVE_HOUR: &str = "five_hour";
pub const SEVEN_DAY: &str = "seven_day";

/// 코어에서 받은 사용량
#[derive(Debug, Default, Clone)]
pub struct Usage {
    /// 에이전트 이름 → 가장 최근 값
    pub agents: BTreeMap<String, AgentUsage>,
    /// 코어가 `usage.get`을 모른다 (옛 코어). 그때는 지금 세션의 값만 쓴다
    pub unsupported: bool,
}

impl Usage {
    pub fn set_all(&mut self, list: Vec<AgentUsage>) {
        self.agents = list.into_iter().map(|u| (u.agent.clone(), u)).collect();
        self.unsupported = false;
    }

    pub fn update(&mut self, u: AgentUsage) {
        self.agents.insert(u.agent.clone(), u);
    }
}

/// 창 하나의 값 (새 모양 `windows`가 먼저, 옛 기록이면 `fiveHour`·`sevenDay`)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WindowView {
    pub utilization: Option<f64>,
    pub resets_at: Option<u64>,
    pub status: Option<String>,
}

pub fn window(r: &RateLimit, name: &str) -> Option<WindowView> {
    if let Some(w) = r.windows.iter().find(|w| w.name == name) {
        return Some(WindowView { utilization: w.utilization, resets_at: w.resets_at, status: w.status.clone() });
    }
    let legacy = match name {
        FIVE_HOUR => r.five_hour,
        SEVEN_DAY => r.seven_day,
        _ => None,
    }?;
    // 옛 모양의 resets_at은 "지금 가장 가까운 한도"의 것이라 그 창일 때만
    let resets_at = r.resets_at.filter(|_| r.limit_type.as_deref() == Some(name));
    Some(WindowView { utilization: Some(legacy), resets_at, status: None })
}

/// 모든 창 (받은 차례 그대로. 옛 모양이면 5시간·7일)
pub fn windows(r: &RateLimit) -> Vec<(String, WindowView)> {
    if !r.windows.is_empty() {
        return r.windows.iter().map(|w| (w.name.clone(), WindowView { utilization: w.utilization, resets_at: w.resets_at, status: w.status.clone() })).collect();
    }
    [FIVE_HOUR, SEVEN_DAY].iter().filter_map(|n| window(r, n).map(|w| (n.to_string(), w))).collect()
}

/// 지금 (유닉스 초): 시험이 사용량 값을 만들 때
#[cfg(test)]
pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// 에이전트 이름의 보이는 글 (코어가 알린 이름은 [`crate::agents::Agents::label`])
pub(crate) fn agent_label(agent: &str) -> String {
    match agent {
        "claude" => "Claude Code".into(),
        "grok" => "Grok".into(),
        "antigravity" => "Antigravity".into(),
        "codex" => "Codex".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use porchr_proto::RateWindow;

    #[test]
    fn windows_prefer_the_new_shape_and_fall_back_to_old_records() {
        let w = |n: &str, u: f64, t: u64| RateWindow { name: n.into(), utilization: Some(u), resets_at: Some(t), status: Some("allowed".into()) };
        let new = RateLimit { five_hour: Some(0.5), windows: vec![w("seven_day", 0.22, 20), w("five_hour", 0.09, 10)], ..Default::default() };
        assert_eq!(window(&new, FIVE_HOUR), Some(WindowView { utilization: Some(0.09), resets_at: Some(10), status: Some("allowed".into()) }), "windows가 먼저");
        assert_eq!(windows(&new).iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["seven_day", "five_hour"], "받은 차례 그대로");
        let old = RateLimit { five_hour: Some(0.04), seven_day: Some(0.09), resets_at: Some(99), limit_type: None, ..Default::default() };
        assert_eq!(window(&old, FIVE_HOUR), Some(WindowView { utilization: Some(0.04), resets_at: None, status: None }), "옛 resets_at은 어느 창 것인지 모르면 쓰지 않는다");
        let old = RateLimit { limit_type: Some("five_hour".into()), ..old };
        assert_eq!(window(&old, FIVE_HOUR).unwrap().resets_at, Some(99));
        assert_eq!(window(&old, SEVEN_DAY).unwrap().resets_at, None);
        assert_eq!(windows(&old).len(), 2);
        assert_eq!(window(&RateLimit::default(), FIVE_HOUR), None);
    }
}
