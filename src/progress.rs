//! 턴 끝 줄의 글 (porchr#8): Claude Code 2.1.326 터미널의 턴 끝 줄(`✻ Worked for 30s · done 3:10 AM`) 모양을 따른다.
//! 진행 줄(`✳ Mulling… (9s · ↓ 1.2k tokens)`)은 화면 플러그인이 그린다 (로드맵 UP-5a, porchr-code statusline).
//!
//! **설정 `lang`과 상관없이 영어 하나다** (ADR-0028 "추가 (2026-11-18)"): 그래서 이 파일의 글은 `locales/`에 두지 않는다.

/// 턴 끝 줄 맨 앞 글리프 (턴 끝 줄은 아이콘 세트와 상관없이 이것, Claude Code와 같다)
pub const GLYPH: &str = "✻";

/// 걸린 시간 (Claude Code `formatDuration`): `30s`, `1m 5s`, `1h 2m 3s`, `1d 2h 3m`
pub fn duration(ms: u64) -> String {
    let mut d = ms / 86_400_000;
    let mut h = ms % 86_400_000 / 3_600_000;
    let mut m = ms % 3_600_000 / 60_000;
    // 초는 반올림 (Claude Code와 같다): 59.6초는 1m 0s
    let mut s = (ms % 60_000 + 500) / 1000;
    if s == 60 {
        s = 0;
        m += 1;
    }
    if m == 60 {
        m = 0;
        h += 1;
    }
    if h == 24 {
        h = 0;
        d += 1;
    }
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m {s}s")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// 시각 (Claude Code처럼 12시간제 `3:10 AM`). 오늘이 아니면 앞에 날짜 `Nov 17 3:10 AM` (지난 세션을 다시 볼 때)
pub fn clock(ms: u64, now_ms: u64) -> String {
    let (Some(at), Some(now)) = (local(ms), local(now_ms)) else { return "?".into() };
    let h12 = match at.hour % 12 {
        0 => 12,
        h => h,
    };
    let hm = format!("{h12}:{:02} {}", at.min, if at.hour < 12 { "AM" } else { "PM" });
    if (at.year, at.month, at.day) == (now.year, now.month, now.day) {
        hm
    } else {
        format!("{} {} {hm}", MONTHS[at.month as usize % 12], at.day)
    }
}

struct Local {
    year: i32,
    /// 0부터
    month: i32,
    day: i32,
    hour: i32,
    min: i32,
}

fn local(ms: u64) -> Option<Local> {
    let secs = (ms / 1000) as libc::time_t;
    // SAFETY: localtime_r은 넘긴 tm에만 쓴다
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        return None;
    }
    Some(Local { year: tm.tm_year, month: tm.tm_mon, day: tm.tm_mday, hour: tm.tm_hour, min: tm.tm_min })
}

/// 턴 끝 줄 한 줄. `took_ms`는 턴 시작부터 턴 끝까지(이벤트 시각), `at_ms`는 턴 끝 시각. 모르면 그 칸을 뺀다.
/// 오류 글이 있으면 ` · errors 2` (펴면 글 전부, ADR-0023)
pub fn turn_end(stop_reason: &str, is_error: bool, errors: usize, took_ms: Option<u64>, at_ms: Option<u64>, now_ms: u64) -> String {
    // 코어가 다시 떠서 닫은 턴은 새 코어가 뜰 때 끝난다: 그 사이 코어가 꺼져 있던 시간은 일한 시간이 아니라 걸린 시간을 뺀다
    let took = took_ms.filter(|_| stop_reason != "core_restarted").map(duration);
    let at = at_ms.map(|t| clock(t, now_ms));
    let (head, after) = match stop_reason {
        "end_turn" if !is_error => ("Worked".to_string(), false),
        "cancelled" => ("Interrupted".to_string(), true),
        "process_exited" => ("The agent process exited".to_string(), true),
        "core_restarted" => ("The porchr core restarted".to_string(), true),
        other if is_error => (format!("Ended with an error ({other})"), true),
        other => (format!("Ended ({other})"), true),
    };
    let mut out = format!("{GLYPH} {head}");
    if let Some(t) = took {
        out.push_str(if after { " after " } else { " for " });
        out.push_str(&t);
    }
    if let Some(a) = at {
        out.push_str(if after { " · " } else { " · done " });
        out.push_str(&a);
    }
    if errors > 0 {
        out.push_str(&format!(" · errors {errors}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_like_claude_code() {
        assert_eq!(duration(0), "0s");
        assert_eq!(duration(30_400), "30s");
        assert_eq!(duration(59_600), "1m 0s", "반올림한 60초는 1분");
        assert_eq!(duration(65_000), "1m 5s");
        assert_eq!(duration(3_723_000), "1h 2m 3s");
        assert_eq!(duration(93_780_000), "1d 2h 3m");
    }

    #[test]
    fn turn_end_lines() {
        let now = 1_763_400_000_000;
        let at = clock(now, now);
        assert!(at.ends_with(" AM") || at.ends_with(" PM"), "{at}");
        assert!(!at.contains(' ') || at.split(' ').count() == 2, "오늘은 시각만: {at}");
        assert_eq!(turn_end("end_turn", false, 0, Some(30_000), Some(now), now), format!("✻ Worked for 30s · done {at}"));
        assert_eq!(turn_end("cancelled", false, 1, Some(12_000), Some(now), now), format!("✻ Interrupted after 12s · {at} · errors 1"));
        assert_eq!(turn_end("process_exited", true, 0, Some(1_000), None, now), "✻ The agent process exited after 1s");
        assert_eq!(turn_end("core_restarted", true, 0, None, None, now), "✻ The porchr core restarted");
        assert_eq!(turn_end("core_restarted", true, 0, Some(10_800_000), Some(now), now), format!("✻ The porchr core restarted · {at}"), "꺼져 있던 시간은 걸린 시간이 아니다");
        assert_eq!(turn_end("max_tokens", true, 2, None, Some(now), now), format!("✻ Ended with an error (max_tokens) · {at} · errors 2"));
        assert_eq!(turn_end("refusal", false, 0, Some(2_000), None, now), "✻ Ended (refusal) after 2s");
        assert_eq!(turn_end("end_turn", false, 0, None, Some(now), now), format!("✻ Worked · done {at}"), "시작을 모르면 걸린 시간 없이");
        // 다른 날은 날짜를 붙인다
        let old = clock(now - 3 * 86_400_000, now);
        assert!(MONTHS.iter().any(|m| old.starts_with(m)) && (old.ends_with(" AM") || old.ends_with(" PM")), "{old}");
    }
}
