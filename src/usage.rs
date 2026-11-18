//! 구독 사용량 (로드맵 U-c): 코어가 모든 세션의 `rate_limit` 이벤트에서 모은 에이전트마다 가장 최근 값
//! (`usage.get`, `usage.changed`). 머리줄의 `ses 5% (4h32m) | wk 7% (4d23h)`와 사용량 창(`usage.view`)이 쓴다.
//!
//! - 값은 에이전트 CLI가 준 그대로 그린다 (PHILOSOPHY 1번: 바꾸는 것은 표현뿐). 창 이름·상태 글도 받은 그대로
//! - 남은 시간 글과 색 셋은 사용자 Claude Code 상태줄과 같다: 1시간 안(`ResetSoon`) / 12시간 안(`ResetMid`) / 그 밖(`ResetFar`)
//! - 옛 코어(`usage.get`을 모른다)면 지금 세션의 `rate_limit`만 쓴다

use crate::overlay::{ListKind, ListRow, ListView};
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

/// 풀리는 때가 없는 옛 기록(U-c 전)의 창이 낡았나: 받은 때에서 그 창의 길이(5시간·7일)가 지났다
pub fn stale_legacy(name: &str, received: u64, now: u64) -> bool {
    let len = match name {
        FIVE_HOUR => 5 * 3_600,
        SEVEN_DAY => 7 * 86_400,
        _ => return false,
    };
    received + len <= now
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

/// 창 이름의 보이는 글 (Claude의 둘만 옮긴다, 나머지는 받은 이름 그대로)
fn window_label(name: &str) -> String {
    match name {
        FIVE_HOUR => t!("usage.window_five_hour").into_owned(),
        SEVEN_DAY => t!("usage.window_seven_day").into_owned(),
        other => other.to_string(),
    }
}

/// 에이전트 이름의 보이는 글
pub(crate) fn agent_label(agent: &str) -> String {
    match agent {
        "claude" => "Claude Code".into(),
        other => other.to_string(),
    }
}

/// 시각 (`MM-DD HH:MM`, 초는 버린다)
fn at(secs: u64) -> String {
    crate::search_all::local_time(secs * 1000)
}

/// 사용량 창 (`usage.view`): 에이전트마다 머리 줄 하나, 창마다 한 줄, 추가 사용량, 받은 때, 알린 세션.
/// `own`은 코어가 모은 값이 없을 때(옛 코어) 지금 세션의 값
pub fn panel(usage: &Usage, own: Option<(&str, &RateLimit)>, sessions: &crate::sessions::Sessions, now: u64) -> ListView {
    let mut rows = vec![];
    let mut agents: Vec<(String, &RateLimit, Option<&AgentUsage>)> = usage.agents.values().map(|u| (u.agent.clone(), &u.rate_limit, Some(u))).collect();
    if agents.is_empty() {
        if let Some((a, r)) = own {
            agents.push((a.to_string(), r, None));
        }
    }
    for (agent, r, from) in agents {
        rows.push(ListRow::new([agent_label(&agent), String::new()]));
        for (name, w) in windows(r) {
            let pct = w.utilization.map(|u| format!("{:.0}%", u * 100.0)).unwrap_or_else(|| "?".into());
            let reset = w.resets_at.map(|t| match countdown(t, now) {
                Some(left) => t!("usage.resets_in", left = left, at = at(t)).into_owned(),
                None => t!("usage.reset_passed", at = at(t)).into_owned(),
            });
            let mut v = vec![pct];
            v.extend(reset);
            v.extend(w.status.clone());
            rows.push(ListRow::new([format!("  {}", window_label(&name)), v.join(" · ")]));
        }
        if r.overage_status.is_some() || r.using_overage.is_some() {
            let mut v = vec![];
            v.extend(r.overage_status.clone());
            v.extend(r.overage_disabled_reason.clone().map(|x| format!("({x})")));
            if r.using_overage == Some(true) {
                v.push(t!("usage.using_overage").into_owned());
            }
            rows.push(ListRow::new([format!("  {}", t!("usage.overage")), v.join(" ")]));
        }
        if let Some(u) = from {
            let received = match countdown(now + now.saturating_sub(u.ts / 1000), now) {
                Some(ago) if ago != "0m" => t!("usage.received_value", at = at(u.ts / 1000), ago = ago),
                _ => t!("usage.received_just_now", at = at(u.ts / 1000)),
            };
            rows.push(ListRow::new([format!("  {}", t!("usage.received")), received.into_owned()]));
            let who = sessions.get(&u.session_id).map(crate::sessions::label).unwrap_or_else(|| crate::sessions::short(&u.session_id));
            rows.push(ListRow::new([format!("  {}", t!("usage.from_session")), format!("{who} ({})", crate::sessions::short(&u.session_id))]));
        } else {
            rows.push(ListRow::new([format!("  {}", t!("usage.received")), t!("usage.this_session_only").into_owned()]));
        }
    }
    let empty = if usage.unsupported { t!("usage.unsupported") } else { t!("usage.empty") };
    let mut l = ListView::new(t!("usage.title"), rows, empty);
    l.kind = ListKind::Usage;
    // 거르기 줄이 없는 창 (porchr-ui#7)
    l.hint = t!("usage.hint").into_owned();
    l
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
        assert_eq!(windows(&new).iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["seven_day", "five_hour"], "받은 차례 그대로");
        let old = RateLimit { five_hour: Some(0.04), seven_day: Some(0.09), resets_at: Some(99), limit_type: None, ..Default::default() };
        assert_eq!(window(&old, FIVE_HOUR), Some(WindowView { utilization: Some(0.04), resets_at: None, status: None }), "옛 resets_at은 어느 창 것인지 모르면 쓰지 않는다");
        let old = RateLimit { limit_type: Some("five_hour".into()), ..old };
        assert_eq!(window(&old, FIVE_HOUR).unwrap().resets_at, Some(99));
        assert_eq!(window(&old, SEVEN_DAY).unwrap().resets_at, None);
        assert_eq!(windows(&old).len(), 2);
        assert_eq!(window(&RateLimit::default(), FIVE_HOUR), None);
        // 옛 기록의 창은 받은 때에서 창 길이가 지나면 낡았다 (검토 R6)
        assert!(!stale_legacy(FIVE_HOUR, 1_000, 1_000 + 5 * 3_600 - 1) && stale_legacy(FIVE_HOUR, 1_000, 1_000 + 5 * 3_600));
        assert!(!stale_legacy(SEVEN_DAY, 0, 6 * 86_400) && stale_legacy(SEVEN_DAY, 0, 7 * 86_400));
        assert!(!stale_legacy("other", 0, u64::MAX / 2));
    }

    #[test]
    fn panel_rows() {
        let now = 1_794_720_000;
        let r = RateLimit {
            windows: vec![RateWindow { name: "five_hour".into(), utilization: Some(0.09), resets_at: Some(now + 3 * 3_600 + 12 * 60), status: Some("allowed".into()) }],
            overage_status: Some("rejected".into()),
            overage_disabled_reason: Some("org_level_disabled_until".into()),
            using_overage: Some(false),
            ..Default::default()
        };
        let mut u = Usage::default();
        u.update(AgentUsage { agent: "claude".into(), rate_limit: r, ts: (now - 125) * 1000, session_id: "9da9b80e-0000".into(), source: Default::default() });
        let l = panel(&u, None, &crate::sessions::Sessions::default(), now);
        let rows: Vec<String> = l.rows.iter().map(|r| r.cells.join(" | ")).collect();
        assert_eq!(rows[0], "Claude Code | ");
        assert!(rows[1].starts_with("  5시간 | 9% · 3h12m 뒤 풀림 (") && rows[1].ends_with(") · allowed"), "{rows:?}");
        assert_eq!(rows[2], "  추가 사용량 | rejected (org_level_disabled_until)");
        assert!(rows[3].starts_with("  받은 때 | ") && rows[3].ends_with("(2m 전)"), "{rows:?}");
        assert_eq!(rows[4], "  알린 세션 | 9da9b80e (9da9b80e)");
        assert!(matches!(l.kind, ListKind::Usage));
        let none = panel(&Usage::default(), None, &crate::sessions::Sessions::default(), now);
        assert!(none.rows.is_empty() && none.empty.contains("아직"), "{}", none.empty);
        let old = Usage { unsupported: true, ..Default::default() };
        assert!(panel(&old, None, &crate::sessions::Sessions::default(), now).empty.contains("usage.get을 모른다"), "옛 코어");
        let own = RateLimit { five_hour: Some(0.04), ..Default::default() };
        let rows = panel(&old, Some(("claude", &own)), &crate::sessions::Sessions::default(), now).rows;
        assert!(rows.iter().any(|r| r.cells.join("|") == "  5시간|4%") && rows.iter().any(|r| r.cells[1].contains("이 세션 값만")), "옛 코어면 이 세션 값");
    }
}
