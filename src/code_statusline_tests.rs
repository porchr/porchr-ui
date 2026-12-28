//! 화면 묶음 porchr-code의 상태 줄 플러그인 시험: 머리줄·진행 줄·작업 줄·sub 줄·바닥 안내 줄.
//! 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)와 porchr-nvim(`PORCHR_NVIM_DIR`)을 찾기(discover.rs)대로 읽은 호스트로 그림을 본다.
//! 이것들이 Rust(view.rs)였을 때의 단위 시험을 옮겼다. 그릴 때마다 고리 한 번(on_ui → 그리기)을 돈다 (main.rs와 같다)
use super::*;
use crate::view::tests::{bg_list, bg_task, header_of, push, state_with, with_sessions, CWD};
use porchr_proto::{EventBody, McpServerStatus, SessionState, SessionStatePatch};
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::Terminal;
use std::path::PathBuf;
use unicode_width::UnicodeWidthStr;

fn nvim_dir() -> PathBuf {
    match std::env::var_os("PORCHR_NVIM_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-nvim")),
    }
}

fn code_dir() -> PathBuf {
    match std::env::var_os("PORCHR_CODE_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-code")),
    }
}

/// 조작 플러그인 porchr-nvim(`nvim`이 true면) → 화면 묶음 porchr-code
fn host(nvim: bool) -> PluginHost {
    let cli = if nvim { vec![nvim_dir()] } else { vec![] };
    let code = code_dir();
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: !nvim, cli: &cli, screen: Some(&code), config: &missing, plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다")
}

/// 화면 묶음을 읽은 호스트와 상태
struct S {
    h: PluginHost,
    st: UiState,
}

impl S {
    /// 머리줄 트리 버튼은 끄고 본다: 옮겨 온 머리줄 시험은 버튼이 없던 때의 줄이다 (버튼은 `tree_button_at_the_left_end_of_the_header`)
    fn new(nvim: bool, st: UiState) -> S {
        let s = S::with_buttons(nvim, st);
        s.h.lua.load("porchr.opt.header_buttons = false").exec().unwrap();
        s
    }

    fn with_buttons(nvim: bool, mut st: UiState) -> S {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut h = host(nvim);
        h.start(&mut st);
        S { h, st }
    }

    /// 고리 한 번(on_ui) 뒤 그린 글
    fn screen(&mut self, w: u16, ht: u16) -> String {
        let _ = self.h.fire_ui(&mut self.st, Rect::new(0, 0, w, ht));
        crate::view::screen(&mut self.st, w, ht)
    }

    /// 고리 한 번 뒤 그린 터미널 (칸의 색을 본다)
    fn term(&mut self, w: u16, ht: u16) -> Terminal<TestBackend> {
        let _ = self.h.fire_ui(&mut self.st, Rect::new(0, 0, w, ht));
        let mut t = Terminal::new(TestBackend::new(w, ht)).unwrap();
        t.draw(|f| crate::view::draw(f, &mut self.st)).unwrap();
        t
    }

    /// 플러그인이 읽은 git 브랜치를 정한다 (폴더 → 글 | false: 저장소가 아니다). 시험에서는 git 작업의 답이 오지 않는다
    fn set_branch(&self, cwd: &str, v: Option<&str>) {
        let m: Table = self.h.lua.load(r#"return require("porchr_code.statusline")"#).eval().unwrap();
        let b: Table = m.get("branch").unwrap();
        match v {
            Some(v) => b.set(cwd, v).unwrap(),
            None => b.set(cwd, false).unwrap(),
        }
    }
}

fn fg_at(t: &Terminal<TestBackend>, line: &str, text: &str, row: usize) -> Color {
    let x = line.find(text).map(|b| UnicodeWidthStr::width(&line[..b])).unwrap_or_else(|| panic!("{text}: {line}")) as u16;
    t.backend().buffer().cell((x, row as u16)).unwrap().fg
}

fn color(name: &str) -> Color {
    crate::theme::hl_name(name).fg.unwrap_or(Color::Reset)
}

#[test]
fn multiturn_header_and_footer() {
    let mut s = S::new(false, state_with("multiturn", false));
    let scr = s.screen(100, 24);
    let (_, header) = header_of(&scr, "9da9b80e");
    assert!(header.contains("9da9b80e · idle") && !header.contains("구독") && !header.starts_with("porchr"), "로그인·porchr 글은 머리줄에 없다\n{scr}");
    assert!(header.contains("ctx 3%"), "usage_update는 머리줄의 ctx %로\n{scr}");
    assert!(header.contains(" | ses 4% | wk 9%"), "rate_limit은 ses/wk로 (옛 기록이라 남은 시간은 없다)\n{scr}");
    assert!(!scr.contains("MCP 연결 중"), "연결 중인 MCP가 없으면 안 보인다\n{scr}");
    assert!(scr.contains("Ctrl+Q 나가기"), "{scr}");
}

#[test]
fn compat_warning_in_header_and_mcp_in_progress_only_during_turn() {
    let mut s = S::new(false, state_with("multiturn", false));
    let srv = |n: &str, st: &str| McpServerStatus { name: n.into(), status: st.into() };
    push(&mut s.st, EventBody::SessionState(SessionStatePatch { mcp_servers: Some(vec![srv("a", "pending"), srv("b", "connected")]), ..Default::default() }));
    s.st.compat = Some(crate::state::CompatWarning { tag: "[프로토콜 다름: 코어 2 · UI 1]".into(), message: "올린다".into() });
    let scr = s.screen(140, 10);
    let (_, header) = header_of(&scr, "9da9b80e");
    assert!(header.contains("[프로토콜 다름: 코어 2 · UI 1]"), "{header}");
    assert!(!scr.contains("Connecting MCP"), "턴이 끝난 뒤의 MCP 연결 중은 낡은 값이라 안 보인다\n{scr}");
    push(&mut s.st, EventBody::SessionState(SessionStatePatch::state(SessionState::Running)));
    let scr = s.screen(140, 10);
    assert!(scr.contains("Connecting MCP servers (1)"), "턴 동안은 진행 줄에\n{scr}");
    assert!(!scr.lines().next().unwrap().contains("MCP"), "머리줄에는 없다\n{scr}");
}

#[test]
fn version_gap_stays_in_the_progress_line_even_when_idle() {
    let mut s = S::new(false, state_with("multiturn", false));
    s.st.core_gap = porchr_client::VersionGap::of("0.1.0", "0.1.0");
    assert!(s.st.core_gap.is_none(), "판이 같으면 차이가 없다");
    assert!(!s.screen(100, 14).contains("installed"), "판이 같으면 줄이 없다");
    s.st.core_gap = porchr_client::VersionGap::of("0.1.0", "0.1.1");
    let scr = s.screen(100, 14);
    assert!(scr.contains("  porchr 0.1.1 installed · core 0.1.0 running · porchr stop when no turn is running"), "idle에도 진행 줄에 남는다\n{scr}");
    assert!(!header_of(&scr, "9da9b80e").1.contains("0.1.1"), "머리줄에는 없다\n{scr}");
    push(&mut s.st, EventBody::SessionState(SessionStatePatch::state(SessionState::Running)));
    let scr = s.screen(140, 14);
    assert!(scr.contains("Thinking…") && scr.contains("porchr 0.1.1 installed"), "턴 동안은 진행 뒤에\n{scr}");
}

#[test]
fn progress_line_shows_turn_progress_and_waits() {
    let mut s = S::new(false, state_with("multiturn", false));
    let scr = s.screen(100, 14);
    assert!(!scr.contains("Thinking…") && !scr.contains('◆'), "idle이면 진행 줄이 없다\n{scr}");
    let mut ev = crate::model::tests::raw(s.st.transcript.last_seq + 1, EventBody::SessionState(SessionStatePatch::state(SessionState::Running)));
    ev.ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64 - 75_000;
    s.st.apply_event(&ev);
    let scr = s.screen(100, 14);
    let line = scr.lines().find(|l| l.contains("Thinking…")).expect(&scr);
    // 설정 lang(시험은 한국어)과 상관없이 영어 하나. 도는 글리프는 시험에서 첫 칸(⠋)에 멈춰 있다
    assert!(line.contains("⠋ Thinking… (1m 15s) · Ctrl+X to stop"), "{line}");
    let input_top = scr.lines().position(|l| l.starts_with("┌ 입력")).unwrap();
    assert_eq!(scr.lines().position(|l| l.contains("Thinking…")), Some(input_top - 2), "대화 창 맨 아래, 대화 창과 입력창 사이는 한 줄\n{scr}");
    assert!(scr.lines().nth(input_top - 1).unwrap().trim().is_empty(), "띄운 줄은 비어 있다\n{scr}");
    assert!(scr.lines().nth(input_top - 3).unwrap().trim().is_empty(), "본문과 진행 줄 사이도 빈 줄 하나 (Claude Code와 같다)\n{scr}");
    // 응답 길이 ÷ 4가 토큰 (코어 알림 session.turn_progress)
    s.st.transcript.status.set_turn_chars(4_800);
    let scr = s.screen(100, 14);
    assert!(scr.contains("⠋ Thinking… (1m 15s · ↓ 1.2k tokens) · Ctrl+X to stop"), "{scr}");
    // 대화 창이 아주 낮으면 띄우지 않는다
    let scr = s.screen(100, 9);
    let input_top = scr.lines().position(|l| l.starts_with("┌ 입력")).unwrap();
    assert_eq!(scr.lines().position(|l| l.contains("Thinking…")), Some(input_top - 1), "낮은 화면\n{scr}");
    // idle이어도 대화 창과 입력창 사이는 한 줄
    let mut idle = S::new(false, state_with("multiturn", false));
    let scr = idle.screen(100, 14);
    let input_top = scr.lines().position(|l| l.starts_with("┌ 입력")).unwrap();
    assert!(scr.lines().nth(input_top - 1).unwrap().trim().is_empty(), "idle: 입력창 바로 위는 빈 줄\n{scr}");
    assert!(scr.lines().nth(input_top - 2).unwrap().contains("✻ Worked"), "idle: 그 위가 대화 마지막 줄\n{scr}");
    // 다른 세션 답 대기도 진행 줄에, 조작 플러그인의 키로 안내
    let mut st = state_with("multiturn", false);
    push(&mut st, EventBody::SessionState(SessionStatePatch::state(SessionState::Running)));
    with_sessions(&mut st);
    let mut n = S::new(true, st);
    let scr = n.screen(160, 14);
    assert!(scr.contains("1 other session waiting · <leader>aj to go"), "{scr}");
    assert!(scr.contains("<leader>ac to stop"), "멈추기 키도 porchr-nvim 것\n{scr}");
    assert!(!scr.lines().next().unwrap().contains("other session"), "머리줄에서는 뺐다\n{scr}");
    // 답 대기 (답 창에 있으면 답 창 키는 안내하지 않는다)
    let mut p = S::new(false, state_with("permission", true));
    let scr = p.screen(100, 30);
    assert!(scr.contains("◆ Waiting for permission (1)"), "답 대기\n{scr}");
    assert!(!scr.contains("Tab to answer"), "답 창에 있으면 답 창 키는 안내하지 않는다\n{scr}");
    p.st.handle(crate::keymap::Action::FocusInput);
    assert!(p.screen(100, 30).contains("◆ Waiting for permission (1) · Tab to answer"), "답 창 밖이면 답 창으로 가는 키");
}

#[test]
fn input_hides_while_the_answer_pane_is_up_and_the_mode_moves_to_the_progress_line() {
    let mut s = S::new(false, state_with("permission", true));
    s.st.mode_label = Some("NORMAL".into());
    assert_eq!(s.st.focus, WinName::PERMISSION);
    let scr = s.screen(100, 30);
    assert!(!scr.contains("┌ 입력"), "답 창이 뜨면 입력창을 숨긴다\n{scr}");
    assert!(scr.contains("  NORMAL · ◆ Waiting for permission (1)"), "숨었을 때 모드는 진행 줄 맨 앞\n{scr}");
    s.st.handle(crate::keymap::Action::FocusInput);
    let scr = s.screen(100, 30);
    assert!(scr.contains("┌ 입력 · NORMAL"), "입력창에 가면 보인다\n{scr}");
    // 꺼 둔 입력창
    let mut s = S::new(false, state_with("multiturn", false));
    s.st.mode_label = Some("NORMAL".into());
    s.st.handle(crate::keymap::Action::InputToggle);
    let scr = s.screen(100, 14);
    assert!(!scr.contains("┌ 입력"), "{scr}");
    assert!(scr.lines().nth(11).unwrap().contains("NORMAL"), "idle이어도 모드는 대화 맨 아래 진행 줄에\n{scr}");
}

#[test]
fn header_follows_the_claude_code_status_line() {
    use porchr_proto::rpc::AgentUsage;
    use porchr_proto::{RateLimit, RateWindow};
    let mut st = state_with("multiturn", false);
    with_sessions(&mut st);
    push(&mut st, EventBody::SessionState(SessionStatePatch { model_name: Some("Opus 5.5".into()), effort: Some(porchr_proto::AppliedEffort { level: Some("high".into()) }), ..Default::default() }));
    let mut s = S::new(false, st);
    s.set_branch(CWD, Some("main*"));
    let now = crate::usage::now_secs();
    let w = |n: &str, u: f64, t: u64, st: &str| RateWindow { name: n.into(), utilization: Some(u), resets_at: Some(t), status: Some(st.into()) };
    let usage = |five: &str| RateLimit {
        windows: vec![w("five_hour", 0.09, now + 3 * 3600 + 12 * 60 + 30, five), w("seven_day", 0.22, now + 3 * 86_400 + 4 * 3600 + 30, "allowed")],
        ..Default::default()
    };
    s.st.usage.update(AgentUsage { agent: "claude".into(), rate_limit: usage("allowed"), ts: 1, session_id: "bbbbbbbb-2".into(), source: Default::default() });
    let t = s.term(160, 10);
    let scr = s.screen(160, 10);
    let (row, header) = header_of(&scr, "지금 세션 이름");
    assert!(header.contains("[Opus 5.5] | sandbox | main* | ctx 3% | ses 9% (3h12m) | wk 22% (3d4h) | eff high "), "이 세션의 rate_limit(4%)이 아니라 코어가 모은 값\n{header}");
    assert!(header.trim_end().contains("⏸ manual · 9da9b80e · idle · 지금 세션 이름"), "{header}");
    // 색: 남은 시간 셋, effort
    assert_eq!(fg_at(&t, header, "(3h12m)", row), color("Warn"), "12시간 안은 주의 색");
    assert_eq!(fg_at(&t, header, "(3d4h)", row), color("Dim"), "그 밖은 흐리게");
    assert_eq!(fg_at(&t, header, "high ", row), color("Warn"), "effort high");
    assert_eq!(fg_at(&t, header, "sandbox", row), Color::Reset, "글은 보통 글 색 (terminal 테마는 터미널 기본 글자색)");
    // 막힌 창은 경고 색
    s.st.usage.update(AgentUsage { agent: "claude".into(), rate_limit: usage("rejected"), ts: 2, session_id: "bbbbbbbb-2".into(), source: Default::default() });
    let t = s.term(160, 10);
    assert_eq!(fg_at(&t, header, "ses 9%", row), color("HeaderAlert"));
    // 좁으면: 폴더 → 브랜치 → effort → 남은 시간 괄호 … 차례로 빠지고, 권한·id·상태·세션 이름(8칸까지)은 남는다
    let narrow = s.screen(80, 10);
    let (_, h) = header_of(&narrow, "지금 세션");
    assert!(!h.contains("sandbox") && !h.contains("main*") && !h.contains("eff") && h.contains("[Opus 5.5] | ctx 3% | ses 9%"), "{h}");
    let mut shortened = false;
    for w in 60..=100u16 {
        let scr = s.screen(w, 10);
        let (_, h) = header_of(&scr, "지금");
        if !h.contains("(3d4h)") {
            assert!(!h.contains("eff"), "{w}칸: {h}");
            shortened |= h.contains("ses 9% (3h12m) | wk 22%");
        }
        if !h.contains("(3h12m)") {
            assert!(!h.contains("(3d4h)"), "{w}칸: {h}");
        }
    }
    assert!(shortened, "남은 시간 괄호만 빼고 창 %는 남는 폭이 있다");
    let narrow = s.screen(80, 10);
    let (_, h) = header_of(&narrow, "지금 세션");
    assert!(h.contains("idle · 지금 세션") && crate::wrap::str_width(h.trim_end()) <= 80, "{h}");
    let tiny = s.screen(40, 10);
    let line = tiny.lines().find(|l| l.contains(" · 지금 세션")).unwrap_or_else(|| panic!("{tiny}"));
    assert!(line.contains("idle") && crate::wrap::str_width(line.trim_end()) <= 40, "{line}");
    // 풀리는 때가 지난 창은 빠지고, 100%를 넘은 값은 100%로
    let mut r = usage("allowed");
    r.windows[0].resets_at = Some(now - 5);
    r.windows[1].utilization = Some(1.07);
    s.st.usage.update(AgentUsage { agent: "claude".into(), rate_limit: r, ts: 3, session_id: "bbbbbbbb-2".into(), source: Default::default() });
    let h = header_of(&s.screen(160, 10), "지금 세션 이름").1.to_string();
    assert!(!h.contains("ses ") && h.contains("ctx 3% | wk 100% (3d4h)"), "{h}");
    // 코어가 모은 값이 없으면 이 세션 값. 풀리는 때가 없는 옛 기록은 받은 때에서 창 길이가 지나면 뺀다
    s.st.usage.agents.clear();
    s.st.transcript.status.rate_limit_ts = Some((now - 6 * 3600) * 1000);
    let h = header_of(&s.screen(160, 10), "지금 세션 이름").1.to_string();
    assert!(!h.contains("ses ") && h.contains("ctx 3% | wk 9% | eff"), "옛 5시간 값은 6시간 뒤면 빠지고 7일 값은 남는다: {h}");
    // 브랜치를 모르는 폴더(저장소가 아니다)면 칸이 없다
    s.set_branch(CWD, None);
    s.st.transcript.status.rate_limit_ts = Some(now * 1000 + 1);
    assert!(header_of(&s.screen(160, 10), "지금 세션 이름").1.contains("[Opus 5.5] | sandbox | ctx 3%"));
}

#[test]
fn running_subs_line() {
    use crate::sessions::tests::{info, perm};
    let st = state_with("multiturn", false);
    let me = st.session_id.clone();
    let sub = |id: &str, st, created, title: &str| {
        let mut i = info(id, st, created, created);
        i.parent_session_id = Some(me.clone());
        i.title = Some(title.into());
        i
    };
    let mut waiting = sub("sub-b", SessionState::AwaitingPermission, 3, "둘째 일");
    waiting.pending_permissions.push(perm("r"));
    let mut queued = sub("sub-c", SessionState::Idle, 4, "셋째 일");
    queued.queued_messages = 2;
    let main = info(&me, SessionState::Idle, 1, 1);
    let mut s = S::new(true, st);
    s.st.sessions.set_all(vec![main.clone(), sub("sub-a", SessionState::Running, 2, "첫 일"), waiting, queued, sub("sub-d", SessionState::Idle, 5, "쉬는 일")]);
    let scr = s.screen(120, 24);
    let rows: Vec<&str> = scr.lines().collect();
    let h = header_of(&scr, &crate::sessions::label(&main)).0;
    assert_eq!(rows[h - 1].trim_end(), "  ⇉ 도는 sub 3 · 첫 일 도는 중 · 둘째 일 답 대기 1 · 셋째 일 우편함 2 · <leader>as 가기", "머리줄 바로 위, 쉬는 sub는 빼고\n{scr}");
    let narrow = s.screen(40, 24);
    let line = narrow.lines().find(|l| l.contains("도는 sub 3")).expect(&narrow).trim_end().to_string();
    assert!(line.ends_with("… · <leader>as 가기") && crate::wrap::str_width(&line) <= 40, "좁으면 뒤를 줄이고 키 안내는 남긴다: {line:?}");
    for w in 20..=120u16 {
        let scr = s.screen(w, 24);
        let l = scr.lines().find(|l| l.contains("도는 sub")).expect(&scr);
        assert!(crate::wrap::str_width(l.trim_end()) <= w as usize && !l.contains("……"), "{w}: {l:?}");
    }
    // sub에서도 그 main의 도는 sub 줄
    let sub_b = s.st.sessions.get("sub-b").unwrap().clone();
    let mut in_sub = S::new(true, s.st.for_session(&sub_b));
    assert!(in_sub.screen(120, 24).contains("⇉ 도는 sub 3"), "sub에서도 그 main의 도는 sub 줄");
    // 도는 sub가 없으면 줄이 없다
    in_sub.st.sessions.set_all(vec![main]);
    assert!(!in_sub.screen(120, 24).contains("⇉"));
}

#[test]
fn background_tasks_line_sits_under_the_input_and_effort_by_the_model() {
    let mut s = S::new(true, state_with("multiturn", false));
    let before = s.screen(120, 24);
    assert!(!before.contains("백그라운드"), "도는 작업이 없으면 줄이 없다: {before}");
    push(&mut s.st, bg_list(vec![
        bg_task("a1", "local_agent", Some("general-purpose"), "Review the diff", Some("toolu_a"), Some((3, 41787))),
        bg_task("b1", "local_bash", None, "Build the core", Some("toolu_b"), None),
    ]));
    push(&mut s.st, EventBody::SessionState(SessionStatePatch { effort: Some(porchr_proto::AppliedEffort { level: Some("xhigh".into()) }), ..Default::default() }));
    let scr = s.screen(120, 24);
    let rows: Vec<&str> = scr.lines().collect();
    let h = header_of(&scr, "9da9b80e").0;
    assert_eq!(
        rows[h - 1].trim_end(),
        "  ↻ 백그라운드 2 · general-purpose Review the diff (도구 3 · 토큰 41.8k) · local_bash Build the core · <leader>ab 가기",
        "머리줄 바로 위:\n{scr}"
    );
    assert!(rows[h - 2].starts_with('└'), "그 위는 입력창 테두리: {scr}");
    assert!(rows[h].contains(" | eff xhigh"), "머리줄 왼쪽 끝 (사용자 Claude Code 상태줄과 같은 자리): {}", rows[h]);
    let mut line = |w: u16| {
        let scr = s.screen(w, 24);
        scr.lines().find(|l| l.contains("백그라운드 2")).expect(&scr).trim_end().to_string()
    };
    // 진행 수는 다 들어갈 때만 (괄호 안에서 자르지 않는다), 뺀 것이 있으면 …
    // 조작 플러그인(porchr-nvim)의 키 이름 `<leader>ab`
    assert_eq!(line(100), "  ↻ 백그라운드 2 · general-purpose Review the diff (도구 3 · 토큰 41.8k) · local… · <leader>ab 가기");
    assert_eq!(line(90), "  ↻ 백그라운드 2 · general-purpose Review the diff… · <leader>ab 가기", "진행 수가 다 들어가지 않으면 거기서 멈춘다");
    assert_eq!(line(60), "  ↻ 백그라운드 2 · general-purpose Revie… · <leader>ab 가기");
    assert_eq!(line(40), "  ↻ 백그라운드 2 · general-purpose Rev…", "키 안내가 들어가지 않으면 뺀다");
    assert_eq!(line(30), "  ↻ 백그라운드 2 · general-p…");
    for w in 30..=130u16 {
        let l = line(w);
        assert!(!l.contains("……") && crate::wrap::str_width(&l) <= w as usize, "{w}: {l:?}");
    }
    // 서브에이전트가 띄운 작업은 ↳, 프로세스가 끝나면 줄이 없다
    let mut child = bg_task("c1", "local_bash", None, "Run tests", None, None);
    child.parent_task_id = Some("a1".into());
    push(&mut s.st, bg_list(vec![bg_task("a1", "local_agent", Some("Explore"), "Look", None, None), child]));
    assert!(s.screen(120, 24).contains("Explore Look · ↳ local_bash Run tests"));
    push(&mut s.st, EventBody::SessionState(SessionStatePatch::state(SessionState::Exited)));
    assert!(!s.screen(120, 24).contains("백그라운드"));
    // effort를 보내지 않으면(level 없음) 머리줄에 없다
    push(&mut s.st, EventBody::SessionState(SessionStatePatch { effort: Some(porchr_proto::AppliedEffort { level: None }), ..Default::default() }));
    assert!(!s.screen(120, 24).contains("eff "));
    // 새 세션: 첫 init(모델)보다 effort 답이 먼저 온다. 모델을 알 때까지 기다린다
    let mut n = S::new(false, UiState::new("9da9b80e-0000".into(), CWD.into(), None));
    push(&mut n.st, EventBody::SessionState(SessionStatePatch { effort: Some(porchr_proto::AppliedEffort { level: Some("high".into()) }), ..Default::default() }));
    assert!(!n.screen(120, 10).contains("eff "));
    push(&mut n.st, EventBody::SessionState(SessionStatePatch { model: Some("claude-opus-5-5".into()), ..Default::default() }));
    let scr = n.screen(120, 10);
    assert!(scr.contains("[claude-opus-5-5] | sandbox | eff high"), "{scr}");
    // 표시 이름이 오면 그것. 모델이 바뀌면 옛 이름을 버린다
    push(&mut n.st, EventBody::SessionState(SessionStatePatch { model_name: Some("Opus 5.5".into()), ..Default::default() }));
    assert!(n.screen(120, 10).contains("[Opus 5.5] | sandbox"));
    push(&mut n.st, EventBody::SessionState(SessionStatePatch { model: Some("claude-haiku-5-5".into()), ..Default::default() }));
    assert!(n.screen(120, 10).contains("[claude-haiku-5-5] | sandbox"));
}

#[test]
fn header_shows_title() {
    let mut st = state_with("multiturn", false);
    with_sessions(&mut st);
    let mut s = S::new(false, st);
    let scr = s.screen(160, 10);
    let (_, header) = header_of(&scr, "지금 세션 이름");
    assert!(header.trim_end().ends_with("9da9b80e · idle · 지금 세션 이름"), "이름은 맨 오른쪽, 세션 id 8자는 권한 바로 오른쪽\n{header}");
    assert_eq!(header.matches("9da9b80e").count(), 1, "{header}");
}

/// 머리줄 오른쪽: 글 "권한" 없이 글리프 + 모드 이름(색은 모드마다), 세션 id 8자는 늘 흐리게, 이름이 없으면 이름 칸을 비운다
/// (id를 두 번 쓰지 않는다), 좁으면 이름이 먼저 줄고 빠지며 id는 남는다, 모드를 모르면 id부터. 이름 앞 출처 아이콘
#[test]
fn header_shows_mode_glyph_session_id_and_name() {
    let mut st = state_with("multiturn", false);
    with_sessions(&mut st);
    let mut s = S::new(false, st);
    let header = |s: &mut S, w: u16| -> (String, Terminal<TestBackend>, usize) {
        let t = s.term(w, 10);
        let scr = s.screen(w, 10);
        let (row, h) = scr.lines().enumerate().filter(|(_, l)| l.contains("9da9b80e · ")).last().map(|(r, l)| (r, l.to_string())).unwrap_or_else(|| panic!("{scr}"));
        (h, t, row)
    };
    for (mode, shown, h) in [
        ("auto", "⏵⏵ auto", "PermissionAuto"),
        ("plan", "⏸ plan", "PermissionPlan"),
        ("acceptEdits", "⏵⏵ acceptEdits", "PermissionAcceptEdits"),
        ("bypassPermissions", "⏵⏵ bypass", "PermissionDanger"),
        ("default", "⏸ manual", "PermissionDefault"),
        ("manual", "⏸ manual", "PermissionDefault"),
        ("dontAsk", "⏵ dontAsk", "PermissionDefault"),
        // 모드를 고르지 않은 Codex 세션: 승인 정책/샌드박스/승인하는 쪽. 코어가 묻지 않는 세션으로 보는 것은 bypass와 같은 색
        ("on-request/danger-full-access/user", "⏵⏵ on-request/danger-full-access/user", "PermissionDanger"),
        ("on-request/profile:my/wide/user", "⏵⏵ on-request/profile:my/wide/user", "PermissionDanger"),
        ("on-request/read-only/auto_review", "⏵⏵ on-request/read-only/auto_review", "PermissionAuto"),
        ("untrusted/workspace-write/user", "⏵⏵ untrusted/workspace-write/user", "PermissionAuto"),
        ("never/read-only/user", "⏵⏵ never/read-only/user", "PermissionAuto"),
        ("untrusted/danger-full-access/user", "⏵ untrusted/danger-full-access/user", "PermissionDefault"),
        ("granular/read-only/user", "⏵ granular/read-only/user", "PermissionDefault"),
    ] {
        s.st.transcript.status.permission_mode = Some(mode.into());
        let (line, t, row) = header(&mut s, 160);
        assert!(line.trim_end().ends_with(&format!("{shown} · 9da9b80e · idle · 지금 세션 이름")), "{mode}: {line}");
        assert!(!line.contains("권한"), "{line}");
        assert_eq!(fg_at(&t, &line, shown, row), color(h), "{mode} 색");
        assert_eq!(fg_at(&t, &line, "9da9b80e", row), color("Dim"), "세션 id는 흐리게");
    }
    // terminal 테마의 Claude Code 색 (2.1.327 모드 줄): porchr-code theme의 terminal 테마
    let cat = crate::theme::Catalog::for_tests();
    crate::theme::set_current(cat.get("terminal").unwrap().theme.clone());
    for (h, c) in [("PermissionAuto", 220), ("PermissionPlan", 73), ("PermissionAcceptEdits", 147), ("PermissionDefault", 246)] {
        assert_eq!(crate::theme::hl_name(h).fg, Some(Color::Indexed(c)), "{h}");
    }
    crate::theme::set_current(crate::theme::test_terminal());
    // 이름이 없으면 이름 칸이 빈다: id는 한 번, 끝에 가름점이 없다
    s.st.transcript.status.permission_mode = Some("auto".into());
    s.st.sessions.list[0].title = None;
    let (line, _, _) = header(&mut s, 160);
    assert!(line.trim_end().ends_with("⏵⏵ auto · 9da9b80e · idle"), "{line}");
    assert_eq!(line.matches("9da9b80e").count(), 1, "{line}");
    // 좁으면 이름이 먼저 준다: 30칸까지 → 8칸까지 → 권한·id·상태를 빼기 전에 이름을 뺀다
    s.st.sessions.list[0].title = Some("아주 긴 세션 이름 하나 둘 셋 넷 다섯 여섯".into());
    let (wide, _, _) = header(&mut s, 160);
    assert!(wide.contains("· 아주 긴 세션") && !wide.contains("여섯"), "30칸까지: {wide}");
    let (narrow, _, _) = header(&mut s, 40);
    let name_part = narrow.trim_end().rsplit(" · ").next().unwrap();
    assert!(narrow.contains("⏵⏵ auto · 9da9b80e · idle · 아주") && name_part.ends_with('…') && UnicodeWidthStr::width(name_part) <= 12, "남는 칸만큼 (40 - 권한·id·상태 28): {narrow}");
    let (tight, _, _) = header(&mut s, 28);
    assert!(tight.trim_end().ends_with("⏵⏵ auto · 9da9b80e · idle") && !tight.contains("아주"), "이름부터 빠지고 id는 남는다: {tight}");
    // 이름을 뺀 뒤 다른 조각까지 빼서 칸이 남으면 이름이 그 칸을 쓴다: 이름이 없으면 빈칸은 가름점 + 3칸보다 적다
    s.st.transcript.status.model = Some("claude-opus-5-5".into());
    for w in 24..=90u16 {
        let scr = s.screen(w, 10);
        let Some(line) = scr.lines().rfind(|l| l.contains(" · idle")) else { continue };
        if !line.contains("아주") {
            let run = line.trim_end().split(|c| c != ' ').map(str::len).max().unwrap_or(0);
            assert!(run < 2 + 3 + 3, "{w}칸: 남는 칸이 있는데 이름이 없다: [{line}]");
        }
    }
    s.st.transcript.status.model = None;
    // 연결이 끊겨 조각이 많아도 이름은 세션 id·상태보다 오래 남지 않는다
    s.st.connected = false;
    for w in 18..=120u16 {
        let scr = s.screen(w, 10);
        let Some(line) = scr.lines().rfind(|l| l.contains("[코어와 연결 끊김]")) else { continue };
        if line.contains("아주") {
            assert!(line.contains("9da9b80e") && line.contains("idle"), "{w}칸: 이름이 id·상태보다 오래 남았다: [{line}]");
        }
    }
    s.st.connected = true;
    // 모드를 모르면(아직 띄우지 않았고 CLI 설정을 따른다) 글리프 없이 id부터
    s.st.transcript.status.permission_mode = None;
    s.st.requested_mode = None;
    let (line, _, _) = header(&mut s, 160);
    assert!(!line.contains('⏵') && !line.contains('⏸') && line.contains("9da9b80e · idle"), "{line}");
    // 이름 앞 출처 아이콘: 이어받기 ⤷, fork(세션 fork·fork로 이어받기) ⑂, 이름이 없으면 아이콘만
    s.st.sessions.list[0].title = Some("바깥 이름".into());
    s.st.sessions.list[0].adopted_from = Some(porchr_proto::AdoptedFrom { agent_session_id: "dddd".into(), fork: false, title: None });
    assert!(header(&mut s, 160).0.trim_end().ends_with("9da9b80e · idle · ⤷ 바깥 이름"));
    s.st.sessions.list[0].adopted_from.as_mut().unwrap().fork = true;
    assert!(header(&mut s, 160).0.trim_end().ends_with("· idle · ⑂ 바깥 이름"));
    s.st.sessions.list[0].adopted_from = None;
    s.st.sessions.list[0].forked_from = Some("bbbbbbbb-2".into());
    s.st.sessions.list[0].title = None;
    assert!(header(&mut s, 160).0.trim_end().ends_with("9da9b80e · idle · ⑂"), "이름이 없으면 아이콘만");
}

#[test]
fn state_is_bold_in_its_color() {
    let mut s = S::new(false, state_with("multiturn", false));
    let t = s.term(120, 10);
    let scr = s.screen(120, 10);
    let (row, line) = header_of(&scr, "9da9b80e");
    let x = UnicodeWidthStr::width(&line[..line.find("idle").unwrap()]) as u16;
    let cell = t.backend().buffer().cell((x, row as u16)).unwrap().clone();
    let want = crate::theme::hl(crate::theme::Hl::StateIdle).add_modifier(ratatui::style::Modifier::BOLD);
    assert_eq!((cell.fg, cell.modifier), (want.fg.unwrap_or(Color::Reset), want.add_modifier), "상태는 그 상태 색 + 굵게");
}

#[test]
fn footer_keeps_important_hints_when_narrow() {
    let mut s = S::new(false, state_with("multiturn", false));
    for w in [60u16, 80, 120] {
        let scr = s.screen(w, 20);
        let footer = scr.lines().last().unwrap();
        assert!(footer.contains("Enter 보내기") && footer.contains("Ctrl+Q 나가기"), "{w}칸: {footer}");
    }
    // 키를 묶은 플러그인(porchr-nvim)은 바닥 안내 줄을 끈다 (porchr.opt.hintline = false)
    let mut n = S::new(true, state_with("multiturn", false));
    assert!(!n.screen(100, 20).contains("Ctrl+Q 나가기"));
}

#[test]
fn notices_float_top_right_and_footer_keeps_hints() {
    let mut s = S::new(false, state_with("multiturn", false));
    // 알림 창 자리는 위 여백 없이 센다 (배치는 layout 플러그인: porchr.opt.transcript_padding_top)
    s.h.lua.load("porchr.opt.transcript_padding_top = 0; porchr.layout.refresh()").exec().unwrap();
    s.st.notify("첫 알림");
    s.st.notify("둘째 알림은 조금 길다");
    let scr = s.screen(100, 20);
    let lines: Vec<&str> = scr.lines().collect();
    let second = lines.iter().position(|l| l.contains("둘째 알림은 조금 길다")).expect(&scr);
    let first = lines.iter().position(|l| l.contains("첫 알림")).expect(&scr);
    assert!(second < first, "새 알림이 위에\n{scr}");
    assert_eq!(second, 2, "머리줄 아래 테두리 다음 줄\n{scr}");
    assert!(lines[second].trim_end().ends_with('│'), "오른쪽 끝에 붙는다\n{scr}");
    assert!(lines.last().unwrap().contains("Enter 보내기"), "알림이 떠도 바닥 줄은 안내를 보여 준다\n{scr}");
    // 바닥 줄을 끄면 (porchr.opt.hintline = false) 그 줄만큼 입력창이 내려온다
    s.h.lua.load(r#"porchr.opt.hintline = false; require("porchr_code.statusline").render()"#).exec().unwrap();
    s.st.notify("셋째");
    let scr = s.screen(100, 20);
    assert!(!scr.contains("Enter 보내기"), "바닥 줄을 끄면 안 보인다\n{scr}");
    assert!(scr.lines().nth(18).unwrap().starts_with('└'), "그 줄만큼 입력창이 내려온다\n{scr}");
    assert_eq!(header_of(&scr, "9da9b80e").0, 19, "머리줄은 입력창 아래, 맨 아래 줄\n{scr}");
}

/// statusline 플러그인이 없으면(또는 머리줄 창을 열지 않으면) 머리줄 자리에 엔진의 최소 상태 한 줄
#[test]
fn engine_status_line_without_the_plugin() {
    let mut s = state_with("multiturn", false);
    let scr = crate::view::screen(&mut s, 100, 20);
    let (_, line) = header_of(&scr, "idle");
    assert_eq!(line.trim_end(), "9da9b80e · idle · manual", "id · 상태 · 권한 모드 (Claude Code의 default는 manual)\n{scr}");
    s.transcript.status.permission_mode = None;
    s.requested_mode = None;
    let scr = crate::view::screen(&mut s, 100, 20);
    assert_eq!(header_of(&scr, "idle").1.trim_end(), "9da9b80e · idle", "모드를 모르면 id · 상태\n{scr}");
    assert!(!scr.contains("Enter 보내기") && !scr.contains("sandbox"), "바닥 줄·폴더 없이\n{scr}");
    s.transcript.status.permission_mode = Some("default".into());
    s.connected = false;
    let scr = crate::view::screen(&mut s, 100, 20);
    assert!(scr.contains("9da9b80e · idle · manual · [코어와 연결 끊김] · Ctrl+R 코어를 띄우고 붙기"), "끊기면 다시 붙는 키도 (바닥 안내 줄이 없다)\n{scr}");
    s.transcript.status.permission_mode = Some("bypassPermissions".into());
    let mut t = Terminal::new(TestBackend::new(100, 20)).unwrap();
    t.draw(|f| crate::view::draw(f, &mut s)).unwrap();
    let scr = crate::view::screen(&mut s, 100, 20);
    let (row, line) = header_of(&scr, "idle");
    let x = UnicodeWidthStr::width(&line[..line.find("bypass").unwrap()]) as u16;
    assert!(t.backend().buffer().cell((x, row as u16)).unwrap().modifier.contains(ratatui::style::Modifier::REVERSED), "bypass는 뒤집어 눈에 띄게");
}

/// statusline 플러그인이 놓은 이름표 기본값은 엔진에 있던 때와 테마마다 같다 (`fixtures/theme-snapshot.tsv`)
#[test]
fn statusline_highlights_match_the_old_snapshot() {
    let _s = S::new(false, state_with("multiturn", false));
    let cat = crate::theme::Catalog::for_tests();
    let snap = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/theme-snapshot.tsv")).unwrap();
    let moved = ["Header", "Permission", "UsageHigh", "Reset", "Effort", "SearchWrap", "AgentVerb", "AgentDetail", "AgentWaiting", "AgentMode"];
    let mut n = 0;
    for line in snap.lines() {
        let mut f = line.splitn(3, '\t');
        let (theme, name, want) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
        if crate::theme::Hl::from_name(name).is_some() || !moved.iter().any(|m| name.starts_with(m)) {
            continue;
        }
        crate::theme::set_current(cat.get(theme).unwrap().theme.clone());
        assert_eq!(format!("{:?}", crate::theme::hl_name(name)), want, "{theme} {name}");
        n += 1;
    }
    crate::theme::set_current(crate::theme::test_terminal());
    assert_eq!(n, 63, "옮긴 이름표 21 × 테마 셋");
}

/// 줄 규칙 (model.lua): Claude Code와 같은 토큰 수·걸린 시간
#[test]
fn model_counts_like_claude_code() {
    let s = S::new(false, state_with("multiturn", false));
    let eval = |src: &str| -> String { s.h.lua.load(format!(r#"local m = require("porchr_code.statusline.model"); return {src}"#)).eval().unwrap() };
    assert_eq!(eval(r#"m.count(999) .. "|" .. m.count(1000) .. "|" .. m.count(1234) .. "|" .. m.count(12345) .. "|" .. m.count(999960) .. "|" .. m.count(1250000)"#), "999|1k|1.2k|12.3k|1m|1.3m");
    assert_eq!(eval(r#"m.detail(9, 4800) .. "|" .. m.detail(9, 1) .. "|" .. tostring(m.detail(nil, nil))"#), "9s · ↓ 1.2k tokens|9s|nil", "토큰 0은 보이지 않는다");
    assert_eq!(eval(r#"m.duration(0) .. "|" .. m.duration(59600) .. "|" .. m.duration(3723000) .. "|" .. m.duration(93780000)"#), "0s|1m 0s|1h 2m 3s|1d 2h 3m");
    let now = 1_000_000;
    let cd = |secs: u64| eval(&format!("tostring(m.countdown({}, {now}))", now + secs));
    assert_eq!([cd(2 * 86_400 + 5 * 3_600 + 59), cd(2 * 86_400 + 30 * 60), cd(3 * 3_600 + 12 * 60), cd(3 * 3_600 + 30), cd(12 * 60), cd(30), cd(0)], ["2d5h", "2d", "3h12m", "3h", "12m", "0m", "nil"]);
    assert_eq!(eval(r#"m.reset_hl(3599, 0) .. m.reset_hl(3600, 0) .. m.reset_hl(43199, 0) .. m.reset_hl(43200, 0)"#), "ResetSoonResetMidResetMidResetFar");
    assert_eq!(eval(r#"m.effort_hl("low") .. m.effort_hl("medium") .. m.effort_hl("high") .. m.effort_hl("xhigh")"#), "EffortLowEffortMediumEffortHighEffortMax");
    assert_eq!(eval(r#"m.effort_hl("none") .. m.effort_hl("minimal") .. m.effort_hl("ultra") .. m.effort_hl("persistent")"#), "EffortLowEffortLowEffortMaxEffortMax", "Codex의 이름");
    assert_eq!(eval(r#"m.status_hl("rejected") .. m.status_hl("allowed_warning") .. m.status_hl("allowed")"#), "HeaderAlertUsageHighHeaderText");
    assert_eq!(eval(r#"tostring(m.stale_legacy("five_hour", 1000, 1000 + 5 * 3600 - 1)) .. tostring(m.stale_legacy("five_hour", 1000, 1000 + 5 * 3600)) .. tostring(m.stale_legacy("other", 0, 1e12))"#), "falsetruefalse");
}

/// 찾은 결과는 머리줄 오른쪽 (nvim의 `/글  W [1/3]`): 끝에서 돌았으면 W, 칠하기를 끄면 없다 (on_ui("search"))
#[test]
fn search_result_on_the_header() {
    use crate::search::{Found, LastSearch, Opts, Pattern};
    let mut s = S::new(false, state_with("multiturn", false));
    s.screen(100, 20);
    s.st.last_search = Some(LastSearch { pattern: Pattern::typed("alpha", Opts::default()), backward: false });
    s.st.found = Some(Found { index: 1, total: 3, wrapped: true });
    s.st.hl_on = true;
    let t = s.term(100, 20);
    let scr = s.screen(100, 20);
    let (row, h) = header_of(&scr, "9da9b80e");
    assert!(h.contains("  /alpha W [1/3]  ") || h.contains("/alpha W [1/3]"), "{h}");
    assert_eq!(fg_at(&t, h, "/alpha", row), color("Dim"), "찾은 글은 흐리게");
    assert_eq!(fg_at(&t, h, "W ", row), color("SearchWrap"), "돈 표시 W");
    s.st.found = Some(Found { index: 2, total: 3, wrapped: false });
    let scr = s.screen(100, 20);
    assert!(header_of(&scr, "9da9b80e").1.contains("/alpha [2/3]"), "옮기면 바뀐다 (W 없이)\n{scr}");
    s.st.last_search.as_mut().unwrap().backward = true;
    assert!(header_of(&s.screen(100, 20), "9da9b80e").1.contains("?alpha [2/3]"), "뒤로 찾았으면 ?");
    s.st.hl_on = false;
    assert!(!header_of(&s.screen(100, 20), "9da9b80e").1.contains("alpha"), "칠하기를 끄면 없다");
}

/// 머리줄 왼쪽 끝의 세션 트리 켜기 버튼: ◧, 열려 있으면 다른 색, 누르면 tree.toggle. 버튼 칸만큼 가운데가 좁다
#[test]
fn tree_button_at_the_left_end_of_the_header() {
    let mut s = S::with_buttons(false, state_with("multiturn", false));
    let t = s.term(120, 20);
    let scr = s.screen(120, 20);
    let (row, h) = header_of(&scr, "9da9b80e");
    assert!(h.starts_with("◧ ") && !h.contains('◨'), "{h}");
    assert_eq!(fg_at(&t, h, "◧", row), color("HeaderButton"), "닫혀 있으면 흐리게");
    // 누르면 그 동작 (트리 플러그인의 tree.toggle)
    let _ = s.h.mouse_click(&mut s.st, WinName::HEADER, 0, row as u16);
    let scr = s.screen(120, 20);
    assert!(s.st.panels.borrow().win(WinName::TREE).is_some(), "◧를 누르면 트리가 열린다\n{scr}");
    let t = s.term(120, 20);
    let scr = s.screen(120, 20);
    let (row, h) = header_of(&scr, "9da9b80e");
    assert_eq!(fg_at(&t, h, "◧", row), color("HeaderButtonOn"), "열려 있으면 다른 색\n{h}");
    // 좁아도 머리줄은 폭을 넘지 않는다
    for w in 20..=100u16 {
        let scr = s.screen(w, 20);
        if let Some(l) = scr.lines().rfind(|l| l.starts_with("◧")) {
            assert!(crate::wrap::str_width(l.trim_end()) <= w as usize, "{w}: {l}");
        }
    }
    // 끌 수 있다 (porchr.opt.header_buttons = false)
    s.h.lua.load(r#"porchr.opt.header_buttons = false; require("porchr_code.statusline").render()"#).exec().unwrap();
    assert!(!s.screen(120, 20).contains('◧'));
}

/// 입력창 제목: statusline이 엔진 창 input의 제목을 ` 입력 · NORMAL · d2 `로 정한다 (테두리·여백은 엔진 기본 그대로).
/// 누르는 중인 키는 입력창에 포커스가 있을 때만, 키를 누른 그 프레임에 (on_ui keys). 조작 플러그인이 없으면 ` 입력 `
#[test]
fn input_title_shows_mode_and_pending_keys() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let title = |out: &str| out.lines().find(|l| l.starts_with("┌ 입력")).map(|l| l.trim_end_matches(['─', '┐']).to_string()).unwrap_or_else(|| panic!("입력창 제목:\n{out}"));
    let mut s = S::new(true, UiState::new("9da9b80e-0000".into(), CWD.into(), None));
    assert_eq!(title(&s.screen(60, 20)), "┌ 입력 · NORMAL ");
    for c in ['d', '2'] {
        let _ = s.h.on_key(&KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), &mut s.st);
    }
    assert_eq!(title(&s.screen(60, 20)), "┌ 입력 · NORMAL · d2 ");
    let _ = s.h.on_key(&KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &mut s.st);
    assert_eq!(title(&s.screen(60, 20)), "┌ 입력 · NORMAL ");
    let _ = s.h.on_key(&KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE), &mut s.st);
    assert_eq!(title(&s.screen(60, 20)), "┌ 입력 · INSERT ");
    // 입력창 밖이면 누르는 중인 키는 보이지 않는다
    s.st.set_focus(WinName::TRANSCRIPT);
    s.st.showcmd = Some("d2".into());
    assert_eq!(title(&s.screen(60, 20)), "┌ 입력 · INSERT ");
    // 조작 플러그인이 없으면 모드가 없다
    let mut b = S::new(false, UiState::new("9da9b80e-0000".into(), CWD.into(), None));
    assert_eq!(title(&b.screen(60, 20)), "┌ 입력 ");
    // porchr.opt.input_title = false면 정하지 않는다: 사용자 init.lua가 읽힐 때 정한 제목이 남는다
    let mut u = S::new(true, UiState::new("9da9b80e-0000".into(), CWD.into(), None));
    u.h.lua.load(r#"porchr.opt.input_title = false porchr.win.set_config("input", { title = " 내 제목 " })"#).exec().unwrap();
    assert_eq!(title_of(&u.screen(60, 20), "┌ 내 제목"), "┌ 내 제목 ");
    let _ = u.h.on_key(&KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE), &mut u.st);
    assert_eq!(title_of(&u.screen(60, 20), "┌ 내 제목"), "┌ 내 제목 ", "모드가 바뀌어도");
}

/// 입력창 제목의 보내는 세션: 보이는 window가 하나이고 지금 세션을 보일 때만 뺀다. 나눴으면 같은 세션 둘이어도, canvas가 곁에
/// 있어도, canvas만 보여도(크게 보기) 지금 세션 이름
#[test]
fn input_title_names_the_target_unless_one_window_shows_it() {
    use crate::layout::Dir;
    use crate::splits::Buf;
    let mut s = S::new(true, UiState::new("9da9b80e-0000".into(), CWD.into(), None));
    let a = Buf::Session("9da9b80e-0000".into());
    assert_eq!(title_of(&s.screen(80, 20), "┌ 입력"), "┌ 입력 · NORMAL ", "window 하나");
    let w2 = s.st.tab.split(1, Dir::Row, a.clone()).unwrap();
    assert_eq!(title_of(&s.screen(80, 20), "┌ 입력"), "┌ 입력 → 9da9b80e · NORMAL ", "같은 세션을 두 window에");
    s.st.tab.toggle_zoom(w2);
    assert_eq!(title_of(&s.screen(80, 20), "┌ 입력"), "┌ 입력 · NORMAL ", "크게 보기로 window 하나만 보이면");
    s.st.tab.toggle_zoom(w2);
    // 나눈 window가 다른 세션을 보이면 그 세션이 탭의 지금 세션(보내는 곳)
    s.st.tab.show(w2, Buf::Session("7c41aa02-0000".into()));
    assert_eq!(title_of(&s.screen(80, 20), "┌ 입력"), "┌ 입력 → 7c41aa02 · NORMAL ", "다른 세션도 보이면");
    // canvas를 보이면 남은 session window의 세션이 보내는 곳
    let dir = crate::testdir::TestDir::new("input-title");
    let p = crate::canvas::tests::canvas_file(&dir, "a.md", "# 가\n");
    s.st.tab.show(w2, Buf::Canvas(p));
    assert_eq!(title_of(&s.screen(80, 20), "┌ 입력"), "┌ 입력 → 9da9b80e · NORMAL ", "세션 하나 + canvas");
    s.st.tab.toggle_zoom(w2);
    assert_eq!(title_of(&s.screen(80, 20), "┌ 입력"), "┌ 입력 → 9da9b80e · NORMAL ", "canvas만 보이면");
    s.st.tab.toggle_zoom(w2);
    s.st.tab.toggle_zoom(1);
    assert_eq!(title_of(&s.screen(80, 20), "┌ 입력"), "┌ 입력 · NORMAL ", "크게 보기로 세션 window 하나만 보이면");
}

fn title_of(out: &str, head: &str) -> String {
    out.lines().find(|l| l.starts_with(head)).map(|l| l.trim_end_matches(['─', '┐']).to_string()).unwrap_or_else(|| panic!("{head}:\n{out}"))
}

/// welcome 상태 (porchr#46): 머리줄 오른쪽은 welcome, 대화 자리에 porchr-code welcome 글 (porchr-nvim 키: <leader>는 Space로),
/// welcome window 하나만 보이는 것이 아니면(canvas가 곁에, canvas만) 입력창 제목에 "→ 새 세션"
#[test]
fn welcome_header_text_and_input_title() {
    let mut w = UiState::new(String::new(), CWD.into(), None);
    w.launch_cwd = Some(CWD.into());
    let mut s = S::new(true, w);
    let scr = s.screen(100, 30);
    let header = scr.lines().rev().find(|l| l.contains("welcome")).unwrap_or_else(|| panic!("{scr}"));
    assert!(header.trim_end().ends_with("welcome") && !header.contains(" · idle"), "{header}");
    assert!(scr.contains("새 세션을 연다"), "{scr}");
    for line in ["세션 고르기", "canvas 열기", "나가기"] {
        let l = scr.lines().find(|l| l.contains(line)).unwrap_or_else(|| panic!("{line}\n{scr}"));
        assert!(l.contains("Space "), "{l}");
    }
    assert!(!scr.contains("<leader>"), "{scr}");
    assert_eq!(title_of(&scr, "┌ 입력"), "┌ 입력 · NORMAL ", "welcome window가 보이면 제목은 그대로");
    // 좁으면 긴 줄은 자르지 않고 감는다 (긴 폴더 경로)
    let keep = s.st.launch_cwd.replace("/very/long/folder/name/for/the/welcome/test".into());
    let narrow = s.screen(40, 30);
    assert!(narrow.contains("/very/long") && narrow.contains("연다"), "{narrow}");
    s.st.launch_cwd = keep;
    let dir = crate::testdir::TestDir::new("welcome");
    let p = crate::canvas::tests::canvas_file(&dir, "a.md", "# 가\n");
    // welcome 상태: 캔버스 폴더는 아는 세션의 것
    let mut owner = crate::sessions::tests::info("owner", porchr_proto::SessionState::Idle, 1, 1);
    owner.cwd = dir.display().to_string();
    s.st.sessions.set_all(vec![owner]);
    s.st.set_focus(WinName::TRANSCRIPT);
    s.st.open_canvas(p.clone(), crate::bufwin::Where::Right);
    let scr = s.screen(100, 30);
    assert_eq!(title_of(&scr, "┌ 입력"), "┌ 입력 → 새 세션 · NORMAL ", "welcome window 곁에 canvas가 있어도 보내는 곳은 새 세션\n{scr}");
    s.st.handle(crate::keymap::Action::WindowOnly);
    assert_eq!(s.st.tab.shown().len(), 1, "canvas window만 남는다");
    let scr = s.screen(100, 30);
    assert_eq!(title_of(&scr, "┌ 입력"), "┌ 입력 → 새 세션 · NORMAL ", "welcome window가 숨으면 보내는 곳은 새 세션\n{scr}");
}
