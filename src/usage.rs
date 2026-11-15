//! 구독 사용량 (로드맵 U-c): 코어가 모든 세션의 `rate_limit` 이벤트에서 모은 에이전트마다 가장 최근 값
//! (`usage.get`, `usage.changed`). 머리줄의 `ses 5% (4h32m) | wk 7% (4d23h)`가 쓴다.
//!
//! - 값은 에이전트 CLI가 준 그대로 그린다 (PHILOSOPHY 1번: 바꾸는 것은 표현뿐). 창 이름·상태 글도 받은 그대로
//! - 남은 시간 글과 색 셋은 사용자 Claude Code 상태줄과 같다: 1시간 안(`ResetSoon`) / 12시간 안(`ResetMid`) / 그 밖(`ResetFar`)
//! - 옛 코어(`usage.get`을 모른다)면 지금 세션의 `rate_limit`만 쓴다

use crate::theme::Hl;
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

    /// 이 에이전트의 가장 최근 값. 코어가 모은 것이 없으면 `own`(지금 세션이 받은 것)
    pub fn latest<'a>(&'a self, agent: &str, own: Option<&'a RateLimit>) -> Option<&'a RateLimit> {
        self.agents.get(agent).map(|u| &u.rate_limit).or(own)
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

/// 풀릴 때까지 남은 시간: `2d5h`, `3h12m`, `12m` (사용자 Claude Code 상태줄과 같은 모양). 지났으면 None
pub fn countdown(resets_at: u64, now: u64) -> Option<String> {
    let left = resets_at.checked_sub(now).filter(|l| *l > 0)?;
    let (d, h, m) = (left / 86_400, (left % 86_400) / 3_600, (left % 3_600) / 60);
    Some(match (d, h, m) {
        (d, 0, _) if d > 0 => format!("{d}d"),
        (d, h, _) if d > 0 => format!("{d}d{h}h"),
        (_, h, 0) if h > 0 => format!("{h}h"),
        (_, h, m) if h > 0 => format!("{h}h{m}m"),
        (_, _, m) => format!("{m}m"),
    })
}

/// 남은 시간의 색: 1시간 안 / 12시간 안 / 그 밖
pub fn reset_hl(resets_at: u64, now: u64) -> Hl {
    let left = resets_at.saturating_sub(now);
    if left < 3_600 {
        Hl::ResetSoon
    } else if left < 43_200 {
        Hl::ResetMid
    } else {
        Hl::ResetFar
    }
}

/// 쓴 비율의 색: 에이전트가 알린 창 상태로 (막힘은 경고 색, 경고는 주의 색)
pub fn status_hl(status: Option<&str>) -> Hl {
    match status {
        Some("rejected") => Hl::HeaderAlert,
        Some("allowed_warning") => Hl::UsageHigh,
        _ => Hl::HeaderText,
    }
}

/// effort 글의 색: 높을수록 눈에 띄게 (사용자 Claude Code 상태줄과 같다)
pub fn effort_hl(level: &str) -> Hl {
    match level {
        "low" => Hl::EffortLow,
        "medium" => Hl::EffortMedium,
        "high" => Hl::EffortHigh,
        _ => Hl::EffortMax,
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use porchr_proto::RateWindow;

    #[test]
    fn countdown_matches_the_status_line_script() {
        let now = 1_000_000;
        assert_eq!(countdown(now + 2 * 86_400 + 5 * 3_600 + 59, now).as_deref(), Some("2d5h"));
        assert_eq!(countdown(now + 2 * 86_400 + 30 * 60, now).as_deref(), Some("2d"), "시간이 0이면 날만");
        assert_eq!(countdown(now + 3 * 3_600 + 12 * 60, now).as_deref(), Some("3h12m"));
        assert_eq!(countdown(now + 3 * 3_600 + 30, now).as_deref(), Some("3h"), "분이 0이면 시간만");
        assert_eq!(countdown(now + 12 * 60, now).as_deref(), Some("12m"));
        assert_eq!(countdown(now + 30, now).as_deref(), Some("0m"));
        assert_eq!(countdown(now, now), None, "지났으면 없다");
        assert_eq!(countdown(now - 5, now), None);
    }

    #[test]
    fn reset_color_tiers_and_effort_colors() {
        let now = 0;
        assert_eq!(reset_hl(3_599, now), Hl::ResetSoon);
        assert_eq!(reset_hl(3_600, now), Hl::ResetMid);
        assert_eq!(reset_hl(43_199, now), Hl::ResetMid);
        assert_eq!(reset_hl(43_200, now), Hl::ResetFar);
        assert_eq!([effort_hl("low"), effort_hl("medium"), effort_hl("high"), effort_hl("xhigh"), effort_hl("max")], [Hl::EffortLow, Hl::EffortMedium, Hl::EffortHigh, Hl::EffortMax, Hl::EffortMax]);
        assert_eq!(status_hl(Some("rejected")), Hl::HeaderAlert);
        assert_eq!(status_hl(Some("allowed_warning")), Hl::UsageHigh);
        assert_eq!(status_hl(Some("allowed")), Hl::HeaderText);
    }

    #[test]
    fn windows_prefer_the_new_shape_and_fall_back_to_old_records() {
        let w = |n: &str, u: f64, t: u64| RateWindow { name: n.into(), utilization: Some(u), resets_at: Some(t), status: Some("allowed".into()) };
        let new = RateLimit { five_hour: Some(0.5), windows: vec![w("seven_day", 0.22, 20), w("five_hour", 0.09, 10)], ..Default::default() };
        assert_eq!(window(&new, FIVE_HOUR), Some(WindowView { utilization: Some(0.09), resets_at: Some(10), status: Some("allowed".into()) }), "windows가 먼저");
        let old = RateLimit { five_hour: Some(0.04), seven_day: Some(0.09), resets_at: Some(99), limit_type: None, ..Default::default() };
        assert_eq!(window(&old, FIVE_HOUR), Some(WindowView { utilization: Some(0.04), resets_at: None, status: None }), "옛 resets_at은 어느 창 것인지 모르면 쓰지 않는다");
        let old = RateLimit { limit_type: Some("five_hour".into()), ..old };
        assert_eq!(window(&old, FIVE_HOUR).unwrap().resets_at, Some(99));
        assert_eq!(window(&old, SEVEN_DAY).unwrap().resets_at, None);
        assert_eq!(window(&RateLimit::default(), FIVE_HOUR), None);
    }

    #[test]
    fn latest_prefers_the_core_value() {
        let mut u = Usage::default();
        let own = RateLimit { five_hour: Some(0.01), ..Default::default() };
        assert_eq!(u.latest("claude", Some(&own)), Some(&own), "코어가 모은 것이 없으면 이 세션 값");
        let core = RateLimit { five_hour: Some(0.3), ..Default::default() };
        u.update(AgentUsage { agent: "claude".into(), rate_limit: core.clone(), ts: 1, session_id: "s".into() });
        assert_eq!(u.latest("claude", Some(&own)), Some(&core));
        assert_eq!(u.latest("other", None), None);
    }
}
