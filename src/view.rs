//! 그리기. 블록은 평문으로 그린다 (Markdown은 단계 2). 색은 터미널 테마의 ANSI 색을 써서 사용자 테마를 따른다.

use crate::describe::{first_line, shorten, ToolView};
use crate::keymap::Focus;
use crate::model::{Item, PermissionItem, Status, ToolItem};
use crate::state::UiState;
use crate::wrap::{str_width, wrap};
use porchr_proto::{Decision, PermissionOptionKind, PlanEntryStatus, SessionState, ToolCallStatus, ToolCallUpdate};
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block as Panel, Padding, Paragraph};
use ratatui::Frame;

const INPUT_MAX_LINES: usize = 6;
/// 펼친 도구 블록에서 보여 줄 결과·diff 줄 수
const EXPANDED_MAX_LINES: usize = 30;

pub fn draw(f: &mut Frame, s: &mut UiState) {
    let area = f.area();
    let inner_w = area.width.saturating_sub(2) as usize;
    let (input_lines, (crow, ccol)) = s.input.layout(inner_w.max(2));
    let input_h = input_lines.len().clamp(1, INPUT_MAX_LINES) as u16 + 2;
    let perm_h = if s.transcript.pending.is_empty() { 0 } else { 5 };
    let status_h = if s.plugin_status.is_some() { 1 } else { 0 };
    let [header, body, perm, input, status, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(perm_h),
        Constraint::Length(input_h),
        Constraint::Length(status_h),
        Constraint::Length(1),
    ])
    .areas(area);
    if let Some(line) = &s.plugin_status {
        // 플러그인이 그린 상태줄 (vim의 statusline처럼 반전해서 그린다)
        f.render_widget(Paragraph::new(truncate(line, status.width as usize)).style(Style::new().add_modifier(Modifier::REVERSED)), status);
    }
    draw_header(f, header, s);
    draw_transcript(f, body, s);
    if perm_h > 0 {
        draw_permission(f, perm, s);
    }
    draw_input(f, input, s, &input_lines, crow, ccol);
    draw_footer(f, footer, s);
}

fn dim() -> Style {
    Style::new().fg(Color::DarkGray)
}

fn pct(v: Option<f64>) -> String {
    v.map(|x| format!("{:.0}%", x * 100.0)).unwrap_or_else(|| "?".into())
}

/// 머리줄 (내장 상태줄): 세션, 상태, 모델, 로그인, 권한 모드, 문맥, 사용률, MCP 연결 중, 연결·버전 문제
fn draw_header(f: &mut Frame, area: Rect, s: &UiState) {
    let st = &s.transcript.status;
    let sep = || Span::styled(" · ", dim());
    let mut spans = vec![Span::styled("porchr", Style::new().add_modifier(Modifier::BOLD)), sep()];
    spans.push(Span::raw(s.session_id.chars().take(8).collect::<String>()));
    let state = st.state.unwrap_or(SessionState::Idle);
    let state_color = match state {
        SessionState::Idle => Color::Green,
        SessionState::Running => Color::Yellow,
        SessionState::AwaitingPermission => Color::Magenta,
        SessionState::Exited | SessionState::Unknown => Color::DarkGray,
    };
    spans.push(sep());
    spans.push(Span::styled(state.name(), Style::new().fg(state_color).add_modifier(Modifier::BOLD)));
    if let Some(m) = &st.model {
        spans.push(sep());
        spans.push(Span::raw(m.clone()));
    }
    if let Some(l) = &st.login {
        spans.push(sep());
        spans.push(Span::raw(if l == "subscription" { "구독".to_string() } else { l.clone() }));
    }
    // 실제 모드(에이전트가 알려 준 것)가 먼저, 아직 모르면 porchr가 넘긴 값
    let mode = st.permission_mode.clone().or_else(|| s.requested_mode.clone());
    if let Some(m) = mode {
        spans.push(sep());
        let style = if m == "bypassPermissions" { Style::new().fg(Color::Red).add_modifier(Modifier::BOLD) } else { Style::new() };
        spans.push(Span::styled(format!("권한 {m}"), style));
    }
    for (text, style) in status_extras(st) {
        spans.push(sep());
        spans.push(Span::styled(text, style));
    }
    if let Some(c) = &s.compat {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(c.tag.clone(), Style::new().fg(Color::Red).add_modifier(Modifier::BOLD)));
    }
    if !s.connected {
        spans.push(Span::raw("  "));
        spans.push(Span::styled("[코어와 연결 끊김]", Style::new().fg(Color::Red).add_modifier(Modifier::BOLD)));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// 문맥 사용량, 5시간·7일 사용률, MCP 연결 중
fn status_extras(st: &Status) -> Vec<(String, Style)> {
    let mut v = vec![];
    if let Some(r) = st.context_ratio() {
        let style = if r >= 0.8 { Style::new().fg(Color::Yellow) } else { Style::new() };
        v.push((format!("문맥 {}", pct(Some(r))), style));
    }
    if let Some(u) = &st.rate_limit {
        v.push((format!("5h {} 7d {}", pct(u.five_hour), pct(u.seven_day)), Style::new()));
    }
    let waiting = st.mcp_pending();
    if waiting > 0 {
        v.push((format!("MCP 연결 중 {waiting}"), Style::new().fg(Color::Yellow)));
    }
    v
}

/// 대화 창. 선택한 블록은 왼쪽에 막대를 그리고, 화면 안에 보이게 스크롤한다
fn draw_transcript(f: &mut Frame, area: Rect, s: &mut UiState) {
    let width = area.width.saturating_sub(2) as usize;
    let focused = s.focus == Focus::Transcript;
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut ranges = Vec::new();
    if s.transcript.items.is_empty() {
        lines.push(Line::styled("  질문을 입력하고 Enter. Tab으로 입력창 ↔ 대화 창을 오간다.", dim()));
    }
    for (i, item) in s.transcript.items.iter().enumerate() {
        if i > 0 {
            lines.push(Line::raw(""));
        }
        let start = lines.len();
        let selected = focused && i == s.selected;
        for l in item_lines(item, width.max(4), &s.cwd) {
            let gutter = if selected { Span::styled("▌ ", Style::new().fg(Color::Blue)) } else { Span::raw("  ") };
            let mut spans = vec![gutter];
            spans.extend(l.spans);
            lines.push(Line::from(spans));
        }
        ranges.push((start, lines.len()));
    }
    let h = area.height as usize;
    let max_scroll = lines.len().saturating_sub(h);
    if focused {
        if let Some(&(start, end)) = ranges.get(s.selected) {
            if start < s.scroll {
                s.scroll = start;
            } else if end > s.scroll + h {
                s.scroll = end.saturating_sub(h).min(start);
            }
        }
        s.scroll = s.scroll.min(max_scroll);
    } else {
        // 입력 중에는 늘 맨 아래를 보여 준다
        s.scroll = max_scroll;
    }
    let visible: Vec<Line> = lines.into_iter().skip(s.scroll).take(h).collect();
    f.render_widget(Paragraph::new(visible), area);
}

fn tool_view(t: &ToolCallUpdate) -> ToolView<'_> {
    ToolView { name: t.name.as_deref(), kind: t.kind, raw_input: t.raw_input.as_ref(), diffs: &[] }
}

/// 권한 요청의 제목: 도구 제목, 없으면 도구 이름
fn permission_title(t: &ToolCallUpdate, cwd: &str) -> String {
    let title = t.title.clone().or_else(|| t.name.clone()).unwrap_or_else(|| "?".into());
    shorten(&title, cwd)
}

/// 권한 요청에서 무엇을 하려는가. diff는 ToolCallUpdate의 content에 있다
fn permission_detail(t: &ToolCallUpdate) -> String {
    let diffs: Vec<porchr_proto::Diff> = t
        .content
        .iter()
        .flatten()
        .filter_map(|c| match c {
            porchr_proto::ToolCallContent::Diff(d) => Some(d.clone()),
            _ => None,
        })
        .collect();
    ToolView { diffs: &diffs, ..tool_view(t) }.detail()
}

fn draw_permission(f: &mut Frame, area: Rect, s: &UiState) {
    let Some(p) = s.transcript.pending.first() else { return };
    let focused = s.focus == Focus::Permission;
    let border = if focused { Style::new().fg(Color::Magenta).add_modifier(Modifier::BOLD) } else { Style::new().fg(Color::Magenta) };
    let more = if s.transcript.pending.len() > 1 { format!(" (+{}개 더)", s.transcript.pending.len() - 1) } else { String::new() };
    let panel = Panel::bordered().title(format!(" 권한 요청{more} ")).border_style(border).padding(Padding::horizontal(1));
    let inner_w = area.width.saturating_sub(4) as usize;
    // 단계 0은 y/n만 받는다. 고를 수 있는 답(p.options)은 단계 1 선택 위젯이 쓴다
    let hint = if focused { "y 허용 · n 거절 · Esc 입력창으로 (요청은 기다린다)" } else { "Tab으로 와서 y/n으로 답한다" };
    let lines = vec![
        Line::styled(truncate(&permission_title(&p.tool_call, &s.cwd), inner_w), Style::new().add_modifier(Modifier::BOLD)),
        Line::styled(truncate(&permission_detail(&p.tool_call), inner_w), dim()),
        Line::styled(hint, Style::new().fg(Color::Magenta)),
    ];
    f.render_widget(Paragraph::new(lines).block(panel), area);
}

/// 바닥 줄 안내. 폭이 모자라면 중요한 것부터 넣고, 보여 줄 때는 원래 순서로 둔다
fn fit_hints(items: &[(u8, &str)], width: usize) -> String {
    let mut by_priority: Vec<usize> = (0..items.len()).collect();
    by_priority.sort_by_key(|&i| items[i].0);
    let mut chosen = vec![false; items.len()];
    let mut used = 0;
    for i in by_priority {
        let w = str_width(items[i].1) + if used == 0 { 0 } else { 3 };
        if used + w <= width {
            chosen[i] = true;
            used += w;
        }
    }
    items.iter().zip(chosen).filter(|(_, c)| *c).map(|((_, s), _)| *s).collect::<Vec<_>>().join(" · ")
}

fn draw_input(f: &mut Frame, area: Rect, s: &UiState, lines: &[String], crow: usize, ccol: usize) {
    let focused = s.focus == Focus::Input;
    let border = if focused { Style::new().fg(Color::Cyan) } else { dim() };
    let mode = s.mode_label.as_ref().map(|m| format!(" · {m}")).unwrap_or_default();
    let title = if s.in_turn() { format!(" 입력{mode} · 턴 도는 중 (Ctrl+X 멈추기) ") } else { format!(" 입력{mode} ") };
    let visible_h = (area.height.saturating_sub(2)) as usize;
    let top = crow.saturating_sub(visible_h.saturating_sub(1));
    let shown: Vec<Line> = lines.iter().skip(top).take(visible_h).map(|l| Line::raw(l.clone())).collect();
    f.render_widget(Paragraph::new(shown).block(Panel::bordered().title(title).border_style(border)), area);
    if focused {
        // 한글 조합 중인 글자는 터미널이 이 자리에 그린다
        f.set_cursor_position(Position::new(area.x + 1 + ccol as u16, area.y + 1 + (crow - top) as u16));
    }
}

fn draw_footer(f: &mut Frame, area: Rect, s: &UiState) {
    let line = match &s.notice {
        Some((msg, _)) => Line::styled(msg.clone(), Style::new().fg(Color::Yellow)),
        None if !s.connected => Line::styled(
            fit_hints(&[(0, "코어와 연결 끊김"), (2, "1초마다 다시 붙어 본다"), (1, "Ctrl+R 코어를 띄우고 붙기"), (1, "Ctrl+Q 나가기")], area.width as usize),
            Style::new().fg(Color::Red),
        ),
        None if s.hints.is_some() => {
            // 플러그인 모드: 이 모드에 묶인 키를 정의한 순서대로 보여 준다
            let hints = s.hints.as_ref().expect("있다");
            let mut items: Vec<(u8, &str)> = hints.iter().enumerate().map(|(i, h)| (i.min(200) as u8, h.as_str())).collect();
            items.push((0, "Ctrl+Q 나가기"));
            Line::styled(fit_hints(&items, area.width as usize), dim())
        }
        None => {
            // (중요도, 안내). 숫자가 작을수록 먼저 넣는다
            let items: &[(u8, &str)] = match s.focus {
                Focus::Input => &[
                    (0, "Enter 보내기"),
                    (4, "Alt+Enter 줄바꿈"),
                    (2, "Tab 대화 창"),
                    (5, "Ctrl+C 지우기"),
                    (3, "Ctrl+X 멈추기"),
                    (6, "Ctrl+N 새 세션"),
                    (1, "Ctrl+Q 나가기"),
                ],
                Focus::Transcript => &[
                    (0, "↑↓ 블록"),
                    (3, "Home/End 처음/끝"),
                    (2, "Enter 펼치기/접기"),
                    (1, "Esc 입력창"),
                    (4, "Ctrl+X 멈추기"),
                    (1, "Ctrl+Q 나가기"),
                ],
                Focus::Permission => &[(0, "y 허용"), (0, "n 거절"), (1, "Tab 다른 곳으로"), (2, "Ctrl+X 멈추기")],
            };
            Line::styled(fit_hints(items, area.width as usize), dim())
        }
    };
    f.render_widget(Paragraph::new(line), area);
}

fn truncate(s: &str, width: usize) -> String {
    let one = s.replace('\n', " ");
    if str_width(&one) <= width {
        return one;
    }
    let mut out = String::new();
    for c in one.chars() {
        if str_width(&out) + crate::wrap::char_width(c) + 1 > width {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

fn styled_lines(text: &str, width: usize, style: Style) -> Vec<Line<'static>> {
    wrap(text, width).into_iter().map(|l| Line::styled(l, style)).collect()
}

/// 첫 줄에 머리표를 붙이고, 다음 줄은 같은 폭만큼 들여 쓴다
fn prefixed(prefix: &str, text: &str, width: usize, prefix_style: Style, style: Style) -> Vec<Line<'static>> {
    let pw = str_width(prefix);
    wrap(text, width.saturating_sub(pw).max(1))
        .into_iter()
        .enumerate()
        .map(|(i, l)| {
            let head = if i == 0 { Span::styled(prefix.to_string(), prefix_style) } else { Span::raw(" ".repeat(pw)) };
            Line::from(vec![head, Span::styled(l, style)])
        })
        .collect()
}

/// 글의 앞 n줄 (넘치면 "… (m줄 더)")
fn head_lines(text: &str, n: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    if all.len() <= n {
        return text.to_string();
    }
    format!("{}\n… ({}줄 더)", all[..n].join("\n"), all.len() - n)
}

fn tool_lines(t: &ToolItem, width: usize, cwd: &str) -> Vec<Line<'static>> {
    let (icon, color) = match t.status {
        ToolCallStatus::Pending | ToolCallStatus::InProgress => ("…", Color::Yellow),
        ToolCallStatus::Completed => ("✓", Color::Green),
        ToolCallStatus::Failed => ("✗", Color::Red),
        // 더 새 코어가 보낸 모르는 상태
        ToolCallStatus::Unknown => ("?", Color::DarkGray),
    };
    let tv = ToolView { name: t.name.as_deref(), kind: t.kind, raw_input: t.raw_input.as_ref(), diffs: &t.diffs };
    let mut v = prefixed(&format!("{icon} "), &shorten(&t.title, cwd), width, Style::new().fg(color), Style::new().add_modifier(Modifier::BOLD));
    if let Some(sum) = tv.diff_summary() {
        v.extend(prefixed("  ", &sum, width, Style::new(), dim()));
    }
    let out_style = if t.status == ToolCallStatus::Failed { Style::new().fg(Color::Red) } else { dim() };
    if t.collapsed {
        if let Some(first) = t.output.as_deref().and_then(first_line) {
            v.extend(prefixed("  → ", &truncate(first, width.saturating_sub(4)), width, dim(), out_style));
        }
        return v;
    }
    // 펼친 블록: 명령 전체, diff, 입력, 결과
    if let Some(cmd) = tv.command() {
        v.extend(prefixed("  $ ", cmd, width, dim(), Style::new()));
    } else if !t.diffs.is_empty() {
        for d in &t.diffs {
            v.extend(prefixed("  ", &shorten(&d.path, cwd), width, Style::new(), dim()));
            let mut diff_lines: Vec<(String, Style)> = vec![];
            for l in d.old_text.as_deref().unwrap_or("").lines() {
                diff_lines.push((format!("- {l}"), Style::new().fg(Color::Red)));
            }
            for l in d.new_text.lines() {
                diff_lines.push((format!("+ {l}"), Style::new().fg(Color::Green)));
            }
            let extra = diff_lines.len().saturating_sub(EXPANDED_MAX_LINES);
            for (l, st) in diff_lines.into_iter().take(EXPANDED_MAX_LINES) {
                v.extend(prefixed("  ", &l, width, Style::new(), st));
            }
            if extra > 0 {
                v.extend(prefixed("  ", &format!("… ({extra}줄 더)"), width, Style::new(), dim()));
            }
        }
    } else if let Some(input) = &t.raw_input {
        v.extend(prefixed("  ", &serde_json::to_string_pretty(input).unwrap_or_default(), width, Style::new(), dim()));
    }
    if let Some(o) = &t.output {
        v.extend(prefixed("  ", &head_lines(o, EXPANDED_MAX_LINES), width, Style::new(), out_style));
    }
    v
}

fn permission_lines(p: &PermissionItem, width: usize, cwd: &str) -> Vec<Line<'static>> {
    let head = format!("권한 요청 · {}", permission_title(&p.request.tool_call, cwd));
    let mut v = prefixed("⚑ ", &head, width, Style::new().fg(Color::Magenta), Style::new().fg(Color::Magenta));
    let who = p.by.clone().unwrap_or_default();
    let why = p.message.clone().map(|m| format!(" {m}")).unwrap_or_default();
    // "이번 세션 동안 허용"처럼 한 번이 아닌 답을 골랐으면 그 이름을 보여 준다
    let chosen = p.option_id.as_ref().and_then(|id| p.request.options.iter().find(|o| &o.option_id == id));
    let allow_name = match chosen {
        Some(o) if o.kind == PermissionOptionKind::AllowAlways => o.name.clone(),
        _ => "허용".into(),
    };
    let (text, style) = match p.decision {
        None => ("  기다리는 중".to_string(), Style::new().fg(Color::Magenta).add_modifier(Modifier::BOLD)),
        Some(Decision::Allow) => (format!("  → {allow_name} ({who})"), Style::new().fg(Color::Green)),
        Some(Decision::Deny) => (format!("  → 거절 ({who}){why}"), Style::new().fg(Color::Red)),
        Some(Decision::Cancelled) => (format!("  → 닫힘 ({who}){why}"), dim()),
        Some(Decision::Unknown) => (format!("  → 끝남 ({who}){why}"), dim()),
    };
    v.extend(styled_lines(&text, width, style));
    v
}

fn item_lines(item: &Item, width: usize, cwd: &str) -> Vec<Line<'static>> {
    match item {
        Item::User { text, .. } => {
            prefixed("› ", text, width, Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD), Style::new().fg(Color::Cyan))
        }
        Item::Agent { text, .. } => styled_lines(text, width, Style::new()),
        Item::Thought { text, collapsed, .. } => {
            let style = dim().add_modifier(Modifier::ITALIC);
            if *collapsed {
                vec![Line::styled(format!("▸ 생각 ({}자)", text.chars().count()), style)]
            } else {
                let mut v = vec![Line::styled("▾ 생각", style)];
                v.extend(styled_lines(text, width, style));
                v
            }
        }
        Item::Tool(t) => tool_lines(t, width, cwd),
        Item::Plan { entries } => {
            let done = entries.iter().filter(|e| e.status == PlanEntryStatus::Completed).count();
            let mut v = vec![Line::styled(format!("☰ 계획 ({}개 중 {done}개 끝)", entries.len()), Style::new().add_modifier(Modifier::BOLD))];
            for e in entries {
                let (mark, mark_style, style) = match e.status {
                    PlanEntryStatus::Completed => ("  ✓ ", Style::new().fg(Color::Green), dim()),
                    PlanEntryStatus::InProgress => ("  ▸ ", Style::new().fg(Color::Yellow), Style::new().add_modifier(Modifier::BOLD)),
                    PlanEntryStatus::Pending | PlanEntryStatus::Unknown => ("  ○ ", dim(), Style::new()),
                };
                v.extend(prefixed(mark, &e.content, width, mark_style, style));
            }
            v
        }
        Item::Permission(p) => permission_lines(p, width, cwd),
        Item::TurnEnd { stop_reason, is_error } => match stop_reason.as_str() {
            "end_turn" if !is_error => vec![Line::styled("── 턴 끝 ──", dim())],
            "cancelled" => vec![Line::styled("── 중단됨 ──", Style::new().fg(Color::Yellow))],
            "process_exited" => vec![Line::styled("── 에이전트 프로세스가 끝났다 ──", Style::new().fg(Color::Red))],
            "core_restarted" => vec![Line::styled("── 코어가 다시 떠서 턴이 끊겼다 ──", Style::new().fg(Color::Red))],
            other if *is_error => vec![Line::styled(format!("── 턴 끝 · 오류 ({other}) ──"), Style::new().fg(Color::Red))],
            other => vec![Line::styled(format!("── 턴 끝 · {other} ──"), dim())],
        },
        Item::Error { message } => prefixed("! ", message, width, Style::new().fg(Color::Red), Style::new().fg(Color::Red)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{fixture, raw};
    use crate::state::CompatWarning;
    use porchr_proto::{ContentChunk, EventBody, McpServerStatus, Plan, PlanEntry, PlanEntryPriority, SessionStatePatch};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use unicode_width::UnicodeWidthStr;

    /// 녹화의 도구 경로는 /work/sandbox 로 가려 두었다
    const CWD: &str = "/work/sandbox";

    fn screen(s: &mut UiState, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, s)).unwrap();
        let b = t.backend().buffer();
        let mut out = String::new();
        for y in 0..h {
            let mut skip = 0;
            for x in 0..w {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                let sym = b.cell((x, y)).map(|c| c.symbol()).unwrap_or(" ");
                out.push_str(sym);
                skip = sym.width().saturating_sub(1);
            }
            out.push('\n');
        }
        out
    }

    /// stop_at_first_permission: 첫 권한 요청 뒤 awaiting_permission 상태가 된 곳에서 멈춘다
    fn state_with(name: &str, stop_at_first_permission: bool) -> UiState {
        let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        for ev in fixture(name) {
            let stop = stop_at_first_permission
                && matches!(ev.typed().map(|e| e.body), Some(EventBody::SessionState(p)) if p.state == Some(SessionState::AwaitingPermission));
            s.apply_event(&ev);
            if stop {
                break;
            }
        }
        s
    }

    fn push(s: &mut UiState, body: EventBody) {
        let seq = s.transcript.last_seq + 1;
        s.apply_event(&raw(seq, body));
    }

    #[test]
    fn multiturn_screen() {
        let mut s = state_with("multiturn", false);
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("› 암호는 '바나나'야."), "{scr}");
        assert!(scr.contains("바나나"), "{scr}");
        assert!(scr.contains("── 턴 끝 ──"), "{scr}");
        assert!(scr.contains("idle") && scr.contains("구독"), "{scr}");
        assert!(scr.contains("문맥 3%"), "usage_update는 상태줄의 문맥 %로\n{scr}");
        assert!(scr.contains("5h 4% 7d 9%"), "rate_limit은 5h/7d로\n{scr}");
        assert!(!scr.contains("MCP 연결 중"), "연결 중인 MCP가 없으면 안 보인다\n{scr}");
        assert!(scr.contains("Ctrl+Q 나가기"), "{scr}");
    }

    #[test]
    fn mcp_pending_and_compat_warning_in_header() {
        let mut s = state_with("multiturn", false);
        let srv = |n: &str, st: &str| McpServerStatus { name: n.into(), status: st.into() };
        push(&mut s, EventBody::SessionState(SessionStatePatch { mcp_servers: Some(vec![srv("a", "pending"), srv("b", "connected")]), ..Default::default() }));
        s.compat = Some(CompatWarning { tag: "[프로토콜 다름: 코어 2 · UI 1]".into(), message: "올린다".into() });
        let scr = screen(&mut s, 140, 10);
        let header = scr.lines().next().unwrap();
        assert!(header.contains("MCP 연결 중 1"), "{header}");
        assert!(header.contains("[프로토콜 다름: 코어 2 · UI 1]"), "{header}");
    }

    #[test]
    fn permission_bar_and_tool_summary() {
        let mut s = state_with("permission", true);
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("권한 요청"), "{scr}");
        assert!(scr.contains("y 허용 · n 거절"), "{scr}");
        assert!(scr.contains("Write target.txt"), "작업 폴더 경로는 줄인다\n{scr}");
        assert!(scr.contains("쓸 내용: allowed"), "무엇을 하려는지 보여 준다\n{scr}");
        assert!(scr.contains("새 내용 1줄"), "Write 블록에 diff 요약\n{scr}");
        assert!(scr.contains("awaiting_permission"), "{scr}");
    }

    #[test]
    fn tool_blocks_after_turn() {
        let mut s = state_with("permission", false);
        let scr = screen(&mut s, 100, 60);
        assert!(scr.contains("✓ Read target.txt"), "{scr}");
        assert!(scr.contains("→ 1\tbefore") || scr.contains("→ 1"), "결과 첫 줄\n{scr}");
        assert!(scr.contains("✗ Write target.txt"), "거절된 도구는 실패로\n{scr}");
        assert!(scr.contains("→ 허용 (porchr-cli)"), "{scr}");
        assert!(scr.contains("→ 거절 (porchr-cli) 그건 안 돼"), "{scr}");
        // 펼치면 diff가 보인다
        let write = s.transcript.items.iter().position(|i| matches!(i, Item::Tool(t) if t.name.as_deref() == Some("Write"))).unwrap();
        s.transcript.items[write].toggle();
        s.handle(crate::keymap::Action::FocusNext);
        s.selected = write;
        let scr = screen(&mut s, 100, 60);
        assert!(scr.contains("+ allowed"), "{scr}");
    }

    #[test]
    fn plan_and_thought_blocks() {
        let mut s = UiState::new("s".into(), CWD.into(), None);
        let entry = |c: &str, st| PlanEntry { content: c.into(), priority: PlanEntryPriority::Medium, status: st };
        push(&mut s, EventBody::AgentThoughtChunk(ContentChunk::text("음", None)));
        push(&mut s, EventBody::Plan(Plan { entries: vec![entry("읽기", PlanEntryStatus::Completed), entry("고치기", PlanEntryStatus::InProgress), entry("시험", PlanEntryStatus::Pending)] }));
        let scr = screen(&mut s, 60, 16);
        assert!(scr.contains("▸ 생각 (1자)"), "{scr}");
        assert!(scr.contains("☰ 계획 (3개 중 1개 끝)"), "{scr}");
        assert!(scr.contains("✓ 읽기") && scr.contains("▸ 고치기") && scr.contains("○ 시험"), "{scr}");
    }

    #[test]
    fn footer_keeps_important_hints_when_narrow() {
        let mut s = state_with("multiturn", false);
        for w in [60u16, 80, 120] {
            let scr = screen(&mut s, w, 20);
            let footer = scr.lines().last().unwrap();
            assert!(footer.contains("Enter 보내기") && footer.contains("Ctrl+Q 나가기"), "{w}칸: {footer}");
        }
    }

    #[test]
    fn cancelled_turn_and_narrow_wrap() {
        let mut s = state_with("interrupt", false);
        let scr = screen(&mut s, 40, 20);
        assert!(scr.contains("── 중단됨 ──"), "{scr}");
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 40, "넘친 줄: {line}");
        }
    }

    #[test]
    fn selected_block_is_visible_when_scrolled() {
        let mut s = state_with("permission", false);
        s.handle(crate::keymap::Action::FocusNext);
        s.handle(crate::keymap::Action::BlockFirst);
        let scr = screen(&mut s, 80, 12);
        assert!(scr.contains("▌ › target.txt"), "첫 블록이 보여야 한다\n{scr}");
    }
}
