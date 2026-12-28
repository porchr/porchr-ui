//! 화면 묶음 porchr-code의 목록 창 시험: pickers 플러그인이 porchr.ui.select·porchr.ui.input을 놓고 그 위에 목록 창
//! (키맵 목록·창 도움말·지난 알림·테마 고르기·흐름 보기·세션 정보·구독 사용량)을 연다.
//! 엔진이 읽어 주는 것은 lists_api_tests.rs. 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)·porchr-nvim(`PORCHR_NVIM_DIR`)을 찾기대로 읽는다
use super::*;
use crate::sessions::tests::info;
use porchr_proto::{FlowInfo, FlowStepInfo, SessionInfo, SessionState::Idle};
use ratatui::layout::{Position, Rect};
use std::path::PathBuf;

fn dir(k: &str, def: &str) -> PathBuf {
    match std::env::var_os(k) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).join(def),
    }
}

pub(crate) struct T {
    pub(crate) h: PluginHost,
    pub(crate) st: UiState,
    pub(crate) w: u16,
    pub(crate) ht: u16,
    pub(crate) effects: Vec<Effect>,
}

impl T {
    /// 화면 묶음 (+ porchr-nvim) (+ 뒤에 읽는 시험 플러그인)
    pub(crate) fn new(nvim: bool, extra: Option<&str>, mut st: UiState) -> T {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let code = dir("PORCHR_CODE_DIR", "porchr-code");
        let cli = if nvim { vec![dir("PORCHR_NVIM_DIR", "porchr-nvim")] } else { vec![] };
        let missing = code.join("없는-설정.toml");
        let mut found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: !nvim, cli: &cli, screen: Some(&code), config: &missing, plugins_dirs: &[] });
        assert!(found.notices.is_empty(), "{:?}", found.notices);
        if let Some(name) = extra {
            let p = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins")).join(name).join("init.lua");
            found.plugins.push(PluginSource::new(name, p));
        }
        let mut h = PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다");
        h.start(&mut st);
        let mut t = T { h, st, w: 100, ht: 30, effects: vec![] };
        t.frame();
        t
    }

    pub(crate) fn draw(&mut self) -> (String, Option<Position>) {
        let more = self.h.fire_ui(&mut self.st, Rect::new(0, 0, self.w, self.ht));
        self.effects.extend(more);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(self.w, self.ht)).unwrap();
        term.draw(|f| crate::view::draw(f, &mut self.st)).unwrap();
        let cur = {
            use ratatui::backend::Backend;
            term.backend_mut().get_cursor_position().ok()
        };
        let bad: Vec<&str> = self.st.history.iter().filter(|n| n.level >= crate::state::Level::Warn && n.msg.contains("플러그인")).map(|n| n.msg.as_str()).collect();
        assert!(bad.is_empty(), "플러그인 오류: {bad:?}");
        (crate::view::screen(&mut self.st, self.w, self.ht), cur)
    }

    pub(crate) fn frame(&mut self) -> String {
        self.draw().0
    }

    pub(crate) fn run(&mut self, name: &str) -> Vec<Effect> {
        let mut e = self.h.run_named(name, &mut self.st, None);
        self.frame();
        e.append(&mut self.effects);
        e
    }

    pub(crate) fn key(&mut self, ev: KeyEvent) -> Vec<Effect> {
        let st = &mut self.st;
        // App::handle_key와 같은 차례: 엔진이 지키는 창 → 맡아 보이는 처음 실행 창·확인 창 → 답 창 → 플러그인 키맵
        let mut effects = if let Some(e) = st.overlay_key(&ev) {
            e
        } else if st.setup_by_plugin() {
            self.h.setup_key(&ev, st)
        } else if st.confirm_by_plugin() {
            self.h.confirm_key(&ev, st)
        } else {
            match st.ask_key(&ev) {
                Some(e) => e,
                None => self.h.on_key(&ev, st),
            }
        };
        self.frame();
        effects.append(&mut self.effects);
        effects
    }

    /// 키 글: 글자 하나씩, `<CR>` `<Esc>` `<Tab>` `<Up>` `<Down>` `<Left>` `<Right>` `<BS>` `<C-x>`
    pub(crate) fn press(&mut self, keys: &str) -> Vec<Effect> {
        let mut effects = vec![];
        let mut rest = keys;
        while let Some(c) = rest.chars().next() {
            let (ev, len) = if c == '<' && rest.contains('>') {
                let end = rest.find('>').unwrap();
                let ev = match &rest[1..end] {
                    "CR" => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                    "Esc" => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                    "Tab" => KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
                    "Up" => KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
                    "Down" => KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
                    "Left" => KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
                    "Right" => KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
                    "BS" => KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
                    "Space" => KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
                    t if t.starts_with("C-") => KeyEvent::new(KeyCode::Char(t.chars().nth(2).unwrap()), KeyModifiers::CONTROL),
                    t => panic!("모르는 키 {t}"),
                };
                (ev, end + 1)
            } else {
                (KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), c.len_utf8())
            };
            effects.extend(self.key(ev));
            rest = &rest[len..];
        }
        effects
    }

    pub(crate) fn notices(&self) -> Vec<String> {
        self.st.history.iter().map(|n| n.msg.clone()).collect()
    }
}

/// 떠 있는 화면 묶음 고르기 창 (porchr-code pickers의 select.current()): (제목, 걸러진 줄의 칸들). 없으면 None
pub(crate) fn list_window(h: &PluginHost) -> Option<(String, Vec<Vec<String>>)> {
    let v: Option<(String, Vec<Vec<String>>)> = h
        .lua
        .load(r#"
            local c = require("porchr_code.pickers.select").current()
            if not c then return nil end
            return { c.prompt, c.rows }
        "#)
        .eval::<Option<mlua::Table>>()
        .unwrap()
        .map(|t| (t.get::<String>(1).unwrap(), t.get::<mlua::Table>(2).unwrap().sequence_values::<Vec<String>>().map(|r| r.unwrap()).collect()));
    v
}

/// 화면 묶음 pickers의 이름 바꾸기 창이 바꾸는 세션 id (떠 있지 않으면 None)
pub(crate) fn renaming(h: &PluginHost) -> Option<String> {
    h.lua.load(r#"local r = require("porchr_code.pickers.sessions").renaming(); return r and r.id"#).eval::<Option<String>>().unwrap()
}

fn state() -> UiState {
    let mut st = UiState::new("s1".into(), "/w".into(), None);
    st.sessions.set_all(vec![info("s1", Idle, 1, 1)]);
    st
}

/// 테마 고르기: 지금 테마 줄에서 시작, 커서를 옮기면 바로 입혀 보고 Esc는 되돌린다, Enter는 정하고 알린다
#[test]
fn theme_pick_previews_reverts_and_picks() {
    let mut t = T::new(false, None, state());
    let before = crate::theme::current().name.clone();
    t.run("theme.pick");
    let scr = t.frame();
    assert!(scr.contains("┌ 테마 고르기 (3개) "), "{scr}");
    assert!(scr.contains("거르기 › "), "맨 위 거르기 줄: {scr}");
    assert!(scr.contains("↑↓ 미리 보기 · Enter 정하기 · Esc 되돌리기 · 글자로 거르기 · 1/3"), "{scr}");
    assert!(scr.lines().any(|l| l.contains("❯ ") && l.contains(&before) && l.contains("지금 테마")), "커서는 지금 테마 줄: {scr}");
    t.press("<Down>");
    assert_ne!(crate::theme::current().name, before, "커서를 옮기면 그 테마를 입혀 본다");
    t.press("<Esc>");
    assert_eq!(crate::theme::current().name, before, "Esc로 되돌린다");
    assert!(!t.frame().contains("테마 고르기"), "닫는다");
    t.run("theme.pick");
    t.press("<Down><CR>");
    let now = crate::theme::current().name.clone();
    assert_ne!(now, before);
    assert!(t.notices().iter().any(|m| m.contains(&format!("테마 {now}. 이 창을 닫을 때까지 간다"))), "{:?}", t.notices());
    crate::theme::set_current(crate::theme::test_terminal());
}

/// 키맵 목록: 엔진이 모은 줄, 제목에 leader, 글자로 거르고 커서는 거르기 줄 끝 (한글 조합 자리). 창 도움말: 지금 창에만 묶인 키 + 모든 키 보기
#[test]
fn keymap_list_filters_and_window_help() {
    let mut t = T::new(true, None, state());
    t.run("keymap.list");
    let (scr, cur) = t.draw();
    assert!(scr.contains("· <leader> = Space ") && scr.contains("┌ 키맵 ("), "{scr}");
    t.press("qq");
    let (scr, cur2) = t.draw();
    assert!(scr.contains("거르기 › qq"), "{scr}");
    assert!(scr.lines().filter(|l| l.contains("❯ ")).count() == 1, "{scr}");
    let (c1, c2) = (cur.unwrap(), cur2.unwrap());
    assert_eq!((c2.x, c2.y), (c1.x + 2, c1.y), "터미널 커서는 거르는 글 끝");
    t.press("<BS><BS>");
    assert!(t.frame().contains("거르기 › "), "BS로 지운다");
    t.press("<Esc>");
    assert!(!t.frame().contains("┌ 키맵 ("), "Esc로 닫는다");
    t.st.focus = WinName::TRANSCRIPT;
    t.run("keymap.window");
    let scr = t.frame();
    assert!(scr.contains("┌ 대화 창 키 "), "{scr}");
    assert!(scr.contains("모든 키 보기"), "맨 끝에 모든 키 보기: {scr}");
    t.press("<Esc>");
}

/// 지난 알림: 새것부터, 나이·수준 이름·글
#[test]
fn notify_history_newest_first() {
    let mut t = T::new(false, None, state());
    t.st.notify("첫 알림".to_string());
    t.st.warn("둘째 알림".to_string());
    t.run("notify.history");
    let scr = t.frame();
    let a = scr.find("둘째 알림").expect("둘째");
    let b = scr.find("첫 알림").expect("첫");
    assert!(a < b, "새것부터: {scr}");
    assert!(scr.lines().any(|l| l.contains("초 전") && l.contains("주의") && l.contains("둘째 알림")), "{scr}");
    t.press("<CR>");
    assert!(!t.frame().contains("지난 알림 ("), "Enter도 닫는다");
}

/// 세션 정보: 거르기 줄 없이 j k, Enter 값 복사(알림 + 레지스터), y id 복사, r 이름 바꾸기 창
#[test]
fn session_info_keys() {
    let mut t = T::new(false, None, state());
    t.st.sessions_dir = Some("/st/sessions".into());
    t.run("session.info");
    let (scr, cur) = t.draw();
    assert!(scr.contains("┌ 세션 정보 · 세션 s1 "), "{scr}");
    assert!(!scr.contains("거르기 › "), "거르기 줄이 없다");
    assert!(scr.contains("porchr 세션 id") && scr.contains("세션 폴더 (원본 raw.jsonl)") && scr.contains("/st/sessions/s1"), "이름 칸과 값: {scr}");
    assert!(scr.contains("Enter 값 복사 · y id 복사 · r 이름 바꾸기 · j k · q 닫기 · 1/"), "{scr}");
    t.press("j");
    let (_, cur2) = t.draw();
    assert_eq!(cur2.unwrap().y, cur.unwrap().y + 1, "터미널 커서는 커서 줄의 ❯ 자리");
    t.press("<CR>");
    assert!(t.notices().iter().any(|m| m == "레지스터에 복사했다 (porchr 세션 id, 시스템 클립보드는 꺼져 있다): s1"), "커서 줄의 값 (클립보드 옵션이 없으면 레지스터에만): {:?}", t.notices());
    assert!(!t.frame().contains("세션 정보 ·"), "Enter로 닫는다");
    t.run("session.info");
    t.press("ㄱ");
    assert_eq!(renaming(&t.h).as_deref(), Some("s1"), "r(ㄱ)로 이름 바꾸기 창 (화면 묶음 pickers)");
}

/// 구독 사용량: 열 때 코어에 다시 묻는다, 에이전트 머리 줄·창마다 한 줄·받은 때·알린 세션, 사용량이 바뀌면 다시 그린다
#[test]
fn usage_view_rows_and_refresh() {
    let mut t = T::new(false, None, state());
    let now = crate::usage::now_secs();
    let mut u = porchr_proto::rpc::AgentUsage {
        agent: "claude".into(),
        rate_limit: porchr_proto::RateLimit {
            windows: vec![porchr_proto::RateWindow { name: "five_hour".into(), utilization: Some(0.09), resets_at: Some(now + 3 * 3600 + 29 * 60 + 30), status: None }],
            ..Default::default()
        },
        ts: now * 1000,
        session_id: "s1".into(),
        source: Default::default(),
    };
    t.st.usage.update(u.clone());
    let e = t.run("usage.view");
    assert!(e.contains(&Effect::LoadUsage), "{e:?}");
    let scr = t.frame();
    assert!(scr.contains("┌구독 사용량─") && scr.contains("Claude Code"), "옛 엔진 그대로 제목에 빈칸이 없다: {scr}");
    assert!(scr.contains("5시간") && scr.contains("9% · 3h29m 뒤 풀림"), "{scr}");
    assert!(scr.contains("받은 때") && scr.contains("(방금)") && scr.contains("세션 s1 (s1)"), "{scr}");
    u.rate_limit.windows[0].utilization = Some(0.5);
    t.st.usage.update(u);
    assert!(t.frame().contains("50% · "), "바뀌면 다시 그린다");
    t.press("q");
    assert!(!t.frame().contains("구독 사용량"), "q로 닫는다");
}

/// 흐름 보기: 단계 줄(보는 세션 ●·상태·세션), 커서 줄 보고 미리 보기, Ctrl+G 보고 파일을 $EDITOR로, Enter 그 단계 세션
#[test]
fn flow_view_preview_edit_and_go() {
    let dir = crate::testdir::TestDir::new("code-lists-flow");
    let p = dir.join("01-요청.md");
    std::fs::write(&p, "# 첫 단계 보고\n미리 보기 글").unwrap();
    let mut st = state();
    st.sessions.set_all(vec![info("s0", Idle, 0, 0), info("s1", Idle, 1, 1)]);
    let step = |index: u32, sid: &str, report: Option<String>, done: bool| FlowStepInfo {
        index,
        name: if index == 1 { "요청 파악".into() } else { "분석".into() },
        session_id: sid.into(),
        earlier_session_ids: vec![],
        started_ts: 0,
        report_path: report,
        handoff: done.then(|| porchr_proto::FlowHandoffInfo {
            handoff_id: "h".into(),
            state: porchr_proto::HandoffState::Done,
            by: porchr_proto::HandoffBy::Agent,
            requested_ts: 0,
            approved_ts: None,
            next_step: "분석".into(),
            edited: true,
        }),
    };
    st.sessions.flows = vec![FlowInfo { ended_ts: None, flow_id: "f1".into(), cwd: "/w".into(), created_ts: 1, path: "/flows/f1".into(), steps: vec![step(1, "s0", Some(p.display().to_string()), true), step(2, "s1", None, false)] }];
    let mut t = T::new(false, None, st);
    t.run("flow.view");
    let scr = t.frame();
    assert!(scr.contains("┌ 흐름 · /w · 단계 2개 "), "{scr}");
    assert!(scr.lines().any(|l| l.contains("① 요청 파악") && l.contains("넘김 · 고침") && l.contains("세션 s0 \"세션 s0\"")), "{scr}");
    assert!(scr.lines().any(|l| l.contains("❯ ● ") && l.contains("② 분석") && l.contains("진행 중")), "커서는 보는 세션의 단계: {scr}");
    assert!(scr.contains("(아직 보고가 없다: 이 단계는 넘기지 않았다)"), "커서 줄의 보고 미리 보기: {scr}");
    t.press("<Up>");
    assert!(t.frame().contains("미리 보기 글"), "앞 단계의 보고");
    let e = t.press("<C-g>");
    assert_eq!(e, vec![Effect::EditFile { path: p.display().to_string(), then: None }]);
    assert!(t.frame().contains("Ctrl+E 흐름 끝내기"), "안내 줄에 끝내기 키");
    let e = t.press("<C-e>");
    assert_eq!(e, vec![Effect::FlowEnd { flow_id: "f1".into(), reopen: false }], "Ctrl+E: 흐름을 끝낸다");
    // 코어가 끝낸 흐름을 알리면(flows.changed) 제목·마지막 단계 줄·안내 줄에 끝 표시, Ctrl+E는 다시 열기
    t.st.sessions.flows[0].ended_ts = Some(5);
    let scr = t.frame();
    assert!(scr.contains("┌ 흐름 · /w · 단계 2개 · 끝남 "), "{scr}");
    assert!(scr.lines().any(|l| l.contains("② 분석") && l.contains("흐름 끝")), "{scr}");
    assert!(scr.contains("Ctrl+E 흐름 다시 열기"), "{scr}");
    let e = t.press("<C-e>");
    assert_eq!(e, vec![Effect::FlowEnd { flow_id: "f1".into(), reopen: true }]);
    t.st.sessions.flows[0].ended_ts = None;
    let scr = t.frame();
    assert!(scr.contains("┌ 흐름 · /w · 단계 2개 ") && !scr.contains("끝남") && !scr.contains("흐름 끝 "), "다시 열면 끝 표시가 없다: {scr}");
    let e = t.press("<CR>");
    assert_eq!(e, vec![Effect::SwitchSession("s0".into())]);
}

/// porchr.ui.input: 머리 글·처음 글, 한글을 치고 Enter는 그 글, Esc는 nil. 뒤에 읽은 플러그인이 porchr.ui.select를 덮으면 목록 창이 그것을 부른다
#[test]
fn ui_input_and_overridden_select() {
    let mut t = T::new(false, Some("ui_select"), state());
    t.h.lua.load(r#"porchr.ui.input({ prompt = "이름: ", default = "기본" }, function(v) RES = tostring(v) end)"#).exec().unwrap();
    t.effects.extend(t.h.drain(&mut t.st));
    let scr = t.frame();
    assert!(scr.contains("이름: 기본"), "{scr}");
    t.press("가<CR>");
    assert_eq!(t.h.lua.globals().get::<String>("RES").unwrap(), "기본가");
    assert!(!t.frame().contains("이름: 기본"), "닫는다");
    t.h.lua.load(r#"porchr.ui.input({ prompt = "이름: " }, function(v) RES = tostring(v) end)"#).exec().unwrap();
    t.effects.extend(t.h.drain(&mut t.st));
    t.frame();
    t.press("<Esc>");
    assert_eq!(t.h.lua.globals().get::<String>("RES").unwrap(), "nil");
    t.run("theme.pick");
    assert!(t.notices().iter().any(|m| m == "남의 고르기: 테마 고르기 (3개) · 3줄"), "{:?}", t.notices());
    assert!(!t.frame().contains("┌ 테마 고르기"));
}

/// 세션 정보 줄 (옛 엔진 info_list와 같다): 이름(출처)·ids·종류·모델 · effort·세션 폴더, Enter는 맨 값(출처 글 없이), 값이 없는 줄은 복사하지
/// 않는다, Claude Code 안쪽 값 default는 manual로. 터미널 커서는 커서 줄의 ❯ 칸
#[test]
fn session_info_rows_values_and_cursor() {
    let mut st = UiState::new("aaaa1111-2222".into(), "/w".into(), None);
    let mut i = info("aaaa1111-2222", Idle, 1, 1);
    (i.title, i.title_source, i.agent_session_id) = (Some("이름".into()), Some(porchr_proto::TitleSource::User), Some("cccc3333".into()));
    let mut m = info("mmmm0000", Idle, 1, 1);
    m.title = Some("메인".into());
    i.parent_session_id = Some(m.session_id.clone());
    st.sessions.set_all(vec![i, m]);
    st.sessions_dir = Some("/st/sessions".into());
    st.transcript.status.model = Some("claude-opus-5-5".into());
    st.transcript.status.effort = Some(porchr_proto::AppliedEffort { level: Some("high".into()) });
    st.transcript.status.permission_mode = Some("default".into());
    let mut t = T::new(false, None, st);
    t.w = 120;
    t.run("session.info");
    let (_, rows) = list_window(&t.h).expect("세션 정보 창");
    let row = |k: &str| rows.iter().find(|r| r[0].contains(k)).map(|r| r[1].clone()).unwrap_or_else(|| panic!("{k}: {rows:?}"));
    assert_eq!(row("이름"), "이름 (사용자가 정함)");
    assert_eq!(row("porchr 세션 id"), "aaaa1111-2222");
    assert_eq!(row("claude 세션 id"), "cccc3333");
    assert_eq!(row("종류"), "sub (main mmmm0000 메인)");
    assert_eq!(row("모델"), "claude-opus-5-5 · high");
    assert_eq!(row("권한 모드"), "manual", "Claude Code 안쪽 값 default는 사람에게 manual로");
    assert_eq!(row("세션 폴더"), "/st/sessions/aaaa1111-2222");
    assert!(!rows.iter().any(|r| r[0].contains("fork") || r[0].contains("이어받은")), "출처가 없으면 출처 줄도 없다");
    assert!(!rows.iter().any(|r| r[0].contains("spec")), "정한 spec이 없으면 spec 줄도 없다");
    assert_eq!(row("대화 압축"), "0번 (/compact·자동 압축, 이 porchr 세션에서)", "옛 코어·압축이 없으면 0");
    assert_eq!(row("상태"), "쉼");
    // 이름이 없으면: 첫 질문 뒤에 제목을 짓는 것은 Claude뿐이다
    for (agent, want) in [("claude", "(없음: 첫 질문을 보내면 claude가 세션 제목을 짓는다)"), ("codex", "(없음)")] {
        t.press("<Esc>");
        (t.st.sessions.list[0].title, t.st.sessions.list[0].agent) = (None, agent.into());
        t.run("session.info");
        let (_, rows) = list_window(&t.h).expect("세션 정보 창");
        assert_eq!(rows.iter().find(|r| r[0].contains("이름")).map(|r| r[1].as_str()), Some(want));
    }
    (t.st.sessions.list[0].title, t.st.sessions.list[0].agent) = (Some("이름".into()), "claude".into());
    // 압축 횟수, 쉬지만 도는 백그라운드 작업 (porchr#56)
    t.press("<Esc>");
    (t.st.sessions.list[0].compactions, t.st.sessions.list[0].background_task_count) = (3, 2);
    t.run("session.info");
    let (_, rows) = list_window(&t.h).expect("세션 정보 창");
    let row = |k: &str| rows.iter().find(|r| r[0].contains(k)).map(|r| r[1].clone()).unwrap_or_else(|| panic!("{k}: {rows:?}"));
    assert_eq!(row("대화 압축"), "3번 (/compact·자동 압축, 이 porchr 세션에서)");
    assert_eq!(row("상태"), "쉼 · 백그라운드 작업 2");
    // 정한 spec이 있으면 값과 정한 곳 (모델 창·머리줄에는 정한 곳이 없다)
    t.press("<Esc>");
    t.st.sessions.list[0].spec = Some(porchr_proto::AgentSpec {
        model: Some("sonnet".into()),
        model_origin: Some(porchr_proto::ValueOrigin::Session),
        effort: Some("low".into()),
        effort_origin: Some(porchr_proto::ValueOrigin::Config),
        effort_differs: true,
        ..Default::default()
    });
    t.run("session.info");
    let (_, rows) = list_window(&t.h).expect("세션 정보 창");
    let spec = rows.iter().find(|r| r[0].contains("spec")).map(|r| r[1].clone()).unwrap_or_else(|| panic!("{rows:?}"));
    assert_eq!(spec, "sonnet (세션) · effort low (설정 파일) · 알린 값과 다름");
    // 터미널 커서는 커서 줄의 ❯ 칸 (칸 단위로 센다)
    t.press("j");
    let (scr, cur) = t.draw();
    let p = cur.unwrap();
    let line: Vec<&str> = scr.lines().collect();
    assert!(line[p.y as usize].contains("❯ porchr 세션 id"), "커서 y가 ❯ 줄: {p:?}\n{scr}");
    let mut col = 0;
    let at = line[p.y as usize].chars().find(|c| {
        let hit = col == p.x as usize;
        col += unicode_width::UnicodeWidthChar::width(*c).unwrap_or(0);
        hit
    });
    assert_eq!(at, Some('❯'), "커서 x가 ❯: {p:?}");
    // Enter는 맨 값 (이름 줄이면 출처 글 없이), 값이 없는 줄은 복사하지 않는다
    t.press("k<CR>");
    assert!(t.notices().iter().any(|m| m.ends_with("(이름, 시스템 클립보드는 꺼져 있다): 이름")), "{:?}", t.notices());
    t.st.transcript.status.permission_mode = Some("auto".into());
    t.st.sessions.set_all(vec![SessionInfo { started: false, agent_session_id: None, ..info("aaaa1111-2222", Idle, 1, 1) }]);
    t.frame();
    t.run("session.info");
    t.press("jj<CR>");
    assert!(t.notices().iter().any(|m| m == "복사할 값이 없다 (claude 세션 id)"), "{:?}", t.notices());
}

/// 토큰 줄 (porchr#28): 머리 줄은 턴 수·어림 비용 합(정가 기준)·서브에이전트 빠짐, 모델마다 Claude Code /usage 모양(1000 넘으면 k·m 소수 한 자리,
/// 비용은 $0.5 넘으면 소수 둘째·아니면 넷째 자리, 모르면 괄호 없이), main이면 sub 합 한 줄(모든 sub·모델을 더해), sub에는 sub 합 줄이 없다
#[test]
fn session_info_token_rows() {
    use porchr_proto::{ModelTokens, SessionTokens};
    let mt = |model: &str, i: u64, o: u64, r: u64, w: u64, c: Option<f64>| ModelTokens {
        model: model.into(),
        input_tokens: i,
        output_tokens: o,
        cache_read_tokens: r,
        cache_write_tokens: w,
        cost_usd: c,
    };
    let mut st = UiState::new("mmmm0000".into(), "/w".into(), None);
    let mut m = info("mmmm0000", Idle, 1, 1);
    m.tokens = Some(SessionTokens {
        turns: 3,
        models: vec![mt("claude-opus-5-5", 4, 41, 28623, 21763, Some(0.6806646)), mt("claude-haiku-4-5", 999, 1000, 2_400_000, 999_950, Some(0.0012))],
        main_loop_only: false,
    });
    let mut s1 = info("ssss0001", Idle, 1, 1);
    s1.parent_session_id = Some("mmmm0000".into());
    s1.tokens = Some(SessionTokens { turns: 1, models: vec![mt("claude-opus-5-5", 2, 4, 13416, 10620, Some(0.0877312))], main_loop_only: false });
    let mut s2 = info("ssss0002", Idle, 1, 1);
    s2.parent_session_id = Some("mmmm0000".into());
    s2.tokens = Some(SessionTokens { turns: 1, models: vec![mt("claude-opus-5-5", 1, 1, 1, 1, None)], main_loop_only: true });
    st.sessions.set_all(vec![m, s1, s2]);
    let mut t = T::new(false, None, st);
    t.w = 140;
    t.run("session.info");
    let (_, rows) = list_window(&t.h).expect("세션 정보 창");
    let row = |k: &str| rows.iter().find(|r| r[0].contains(k)).map(|r| r[1].clone()).unwrap_or_else(|| panic!("{k}: {rows:?}"));
    assert_eq!(row("토큰"), "턴 3 · 어림 $0.68 (정가 기준)");
    assert_eq!(row("claude-opus-5-5"), "입력 4, 출력 41, 캐시 읽기 28.6k, 캐시 쓰기 21.8k ($0.68)");
    assert_eq!(row("claude-haiku-4-5"), "입력 999, 출력 1.0k, 캐시 읽기 2.4m, 캐시 쓰기 1.0m ($0.0012)");
    // 다섯은 올린다 (Claude Code의 Intl compact와 같다: %.1f는 1250을 1.2로 내리기도 한다)
    let tc = |n: i64| -> String { t.h.lua.load(format!("return require('porchr_code.pickers.lists').token_count({n})")).eval().unwrap() };
    assert_eq!([tc(1250), tc(28650), tc(13450), tc(999_950), tc(1_050_000)], ["1.3k", "28.7k", "13.5k", "1.0m", "1.1m"]);
    assert_eq!(row("sub 2개 합"), "입력 3, 출력 5, 캐시 읽기 13.4k, 캐시 쓰기 10.6k ($0.0877) · 서브에이전트 빠짐", "모든 sub를 더하고, 본 고리만 센 sub가 있으면");
    t.press("<Esc>");
    // 옛 판으로 센 sub: 비용 없이 서브에이전트 빠짐, sub에는 sub 합 줄이 없다
    t.st.session_id = "ssss0002".into();
    t.frame();
    t.run("session.info");
    let (_, rows) = list_window(&t.h).expect("세션 정보 창 (sub)");
    let row = |k: &str| rows.iter().find(|r| r[0].contains(k)).map(|r| r[1].clone()).unwrap_or_else(|| panic!("{k}: {rows:?}"));
    assert_eq!(row("토큰"), "턴 1 · 서브에이전트 빠짐");
    assert_eq!(row("claude-opus-5-5"), "입력 1, 출력 1, 캐시 읽기 1, 캐시 쓰기 1");
    assert!(!rows.iter().any(|r| r[0].contains("개 합")), "sub에는 sub 합 줄이 없다: {rows:?}");
    t.press("<Esc>");
    // 아직 센 턴이 없다
    t.st.sessions.list[2].tokens = None;
    t.frame();
    t.run("session.info");
    let (_, rows) = list_window(&t.h).expect("세션 정보 창 (토큰 없음)");
    assert!(rows.iter().any(|r| r[0].contains("토큰") && r[1] == "(아직 센 턴이 없다)"), "{rows:?}");
}

/// 출처 줄 (porchr#10): 이어받은·fork로 이어받은 Claude 세션, fork한 앞 세션, fork해 간 세션(여럿이면 줄마다), 값은 `<id> (<이름>)`, 종류 바로 뒤
#[test]
fn session_info_origin_rows() {
    let mut st = UiState::new("bbbb3333".into(), "/w".into(), None);
    let mut b = info("bbbb3333", Idle, 1, 1);
    b.adopted_from = Some(porchr_proto::AdoptedFrom { agent_session_id: "dddd2222".into(), fork: true, title: None });
    b.forked_from = Some("aaaa0000".into());
    b.forked_to = vec!["cccc0001".into(), "cccc0002".into()];
    let mut a = info("aaaa0000", Idle, 1, 1);
    a.title = Some("앞 세션".into());
    let mut c = info("cccc0001", Idle, 1, 1);
    c.title = Some("간 세션".into());
    st.sessions.set_all(vec![b, a, c]);
    let mut t = T::new(false, None, st);
    t.run("session.info");
    let (_, rows) = list_window(&t.h).expect("세션 정보 창");
    let of = |k: &str| rows.iter().filter(|r| r[0] == k).map(|r| r[1].clone()).collect::<Vec<_>>();
    assert_eq!(of("fork로 이어받은 Claude 세션"), ["dddd2222"], "이름이 없으면 id만");
    assert_eq!(of("fork한 앞 세션"), ["aaaa0000 (앞 세션)"]);
    assert_eq!(of("fork해 간 세션"), ["cccc0001 (간 세션)", "cccc0002"], "연 차례로 줄마다, 목록에 없는 세션은 id만");
    let order: Vec<&str> = rows.iter().map(|r| r[0].as_str()).collect();
    let at = |k: &str| order.iter().position(|o| *o == k).unwrap();
    assert!(at("종류") < at("fork한 앞 세션") && at("fork한 앞 세션") < at("fork해 간 세션") && at("fork해 간 세션") < at("만든 때"), "{order:?}");
    t.press("q");
    t.st.sessions.set_all(vec![SessionInfo { adopted_from: Some(porchr_proto::AdoptedFrom { agent_session_id: "dddd2222".into(), fork: false, title: Some("바깥 이름".into()) }), ..info("bbbb3333", Idle, 1, 1) }]);
    t.frame();
    t.run("session.info");
    let (_, rows) = list_window(&t.h).unwrap();
    assert!(rows.iter().any(|r| r[0] == "이어받은 Claude 세션" && r[1] == "dddd2222 (바깥 이름)"), "{rows:?}");
}

/// 구독 사용량 줄 (옛 엔진 usage::panel과 같다)·남은 시간 글 (사용자 Claude Code 상태줄과 같은 모양). 받은 것이 없으면 빈 창 글, 커서는 그 줄
#[test]
fn usage_rows_countdown_and_empty() {
    let mut t = T::new(false, None, state());
    let v: String = t
        .h
        .lua
        .load(r#"
            local L = require("porchr_code.pickers.lists")
            local now = 1794720000
            local c = L.countdown
            local out = { c(now + 2 * 86400 + 5 * 3600 + 59, now), c(now + 2 * 86400 + 30 * 60, now), c(now + 3 * 3600 + 12 * 60, now),
              c(now + 3 * 3600 + 30, now), c(now + 12 * 60, now), c(now + 30, now), tostring(c(now, now)), tostring(c(now - 5, now)) }
            local rows = L.usage_rows({ claude = { windows = { { name = "five_hour", utilization = 0.09, resets_at = now + 3 * 3600 + 12 * 60, status = "allowed" } },
              overage_status = "rejected", overage_disabled_reason = "org_level_disabled_until", using_overage = false, ts = (now - 125) * 1000,
              session_id = "9da9b80e-0000" } }, nil, {}, now)
            for _, r in ipairs(rows) do out[#out + 1] = r[1] .. " | " .. r[2] end
            local own = L.usage_rows({}, { agent = "claude", limits = { windows = { { name = "five_hour", utilization = 0.04 } } } }, {}, now)
            for _, r in ipairs(own) do out[#out + 1] = r[1] .. " | " .. r[2] end
            return table.concat(out, "\n")
        "#)
        .eval()
        .unwrap();
    let lines: Vec<&str> = v.lines().collect();
    assert_eq!(lines[..8], ["2d5h", "2d", "3h12m", "3h", "12m", "0m", "nil", "nil"], "시간이 0이면 날만, 분이 0이면 시간만, 지났으면 없다");
    assert_eq!(lines[8], "Claude Code | ");
    assert!(lines[9].starts_with("  5시간 | 9% · 3h12m 뒤 풀림 (") && lines[9].ends_with(") · allowed"), "{lines:?}");
    assert_eq!(lines[10], "  추가 사용량 | rejected (org_level_disabled_until)");
    assert!(lines[11].starts_with("  받은 때 | ") && lines[11].ends_with("(2m 전)"), "{lines:?}");
    assert_eq!(lines[12], "  알린 세션 | 9da9b80e (9da9b80e)");
    assert_eq!(lines[13..], ["Claude Code | ", "  5시간 | 4%", "  받은 때 | 이 세션 값만 (코어가 사용량을 모으지 않는다)"], "옛 코어면 이 세션 값");
    // 받은 것이 없으면 빈 창 글 (옛 코어면 그 말), 커서는 그 줄
    t.st.usage.unsupported = true;
    t.run("usage.view");
    let (scr, cur) = t.draw();
    let p = cur.unwrap();
    assert!(scr.lines().nth(p.y as usize).is_some_and(|l| l.contains("이 코어는 usage.get을 모른다")), "빈 창 글 줄: {p:?}\n{scr}");
}

/// 보는 세션이 바뀌면 고르기 창·글 받는 창은 그만둔다 (줄은 앞 세션 것: 앞 세션에서 고른 것을 새 세션에 하지 않게).
/// 테마 고르기면 되돌린다
#[test]
fn lists_close_when_the_session_changes() {
    let mut st = state();
    st.sessions.set_all(vec![info("s1", Idle, 1, 1), info("s2", Idle, 2, 2)]);
    let mut t = T::new(false, None, st);
    t.h.lua.load(r#"porchr.ui.select({ "앞 세션의 줄" }, { prompt = "고르기" }, function(v) PICKED = tostring(v) end)"#).exec().unwrap();
    t.effects.extend(t.h.drain(&mut t.st));
    t.frame();
    assert!(list_window(&t.h).is_some(), "고르기 창");
    // 세션을 바꾼다 (app.rs attach와 같은 길)
    let next = t.st.sessions.get("s2").unwrap().clone();
    t.h.before_switch(&mut t.st);
    t.st = t.st.for_session(&next);
    let more = t.h.start(&mut t.st);
    t.effects.extend(more);
    t.frame();
    assert!(list_window(&t.h).is_none(), "세션을 바꾸면 닫는다");
    t.press("<CR>");
    assert_ne!(t.h.lua.globals().get::<Option<String>>("PICKED").unwrap().as_deref(), Some("앞 세션의 줄"), "앞 세션의 고르기가 새 세션에서 돌지 않는다");
    // 테마 고르기는 되돌린다
    let before = crate::theme::current().name.clone();
    t.run("theme.pick");
    t.press("<Down>");
    assert_ne!(crate::theme::current().name, before);
    let back = t.st.sessions.get("s1").unwrap().clone();
    t.h.before_switch(&mut t.st);
    t.st = t.st.for_session(&back);
    let more = t.h.start(&mut t.st);
    t.effects.extend(more);
    t.frame();
    assert!(list_window(&t.h).is_none());
    assert_eq!(crate::theme::current().name, before, "그만두면 되돌린다");
    crate::theme::set_current(crate::theme::test_terminal());
}

fn win_open(h: &PluginHost, name: &str) -> bool {
    h.lua.load(format!("return porchr.win.get('{name}') ~= nil")).eval::<bool>().unwrap()
}

/// 트리에서 연 목록 창(? 도움말): 떠 있는 트리도 닫히지 않고(좁은 화면), 붙은 트리도 그동안 포커스 모양 그대로, Esc로 돌아온다
#[test]
fn the_tree_stays_under_a_list_window() {
    let mut t = T::new(true, None, state());
    // 좁은 화면 (80칸): 트리는 떠 있는 창
    t.w = 80;
    t.frame();
    t.press("<Space>e");
    assert!(win_open(&t.h, "tree") && t.st.focus.name() == "tree", "트리 (떠 있는 창)");
    t.press("?");
    assert!(list_window(&t.h).is_some(), "? 도움말");
    assert!(win_open(&t.h, "tree"), "떠 있는 트리는 목록 창을 열어도 닫히지 않는다");
    assert!(t.st.looks_focused(WinName::TREE), "트리는 포커스 모양 그대로");
    t.press("<Esc>");
    assert!(list_window(&t.h).is_none());
    assert!(win_open(&t.h, "tree") && t.st.focus.name() == "tree", "Esc로 트리에 돌아온다");
    t.press("q");
    assert!(!win_open(&t.h, "tree") && t.st.focus == WinName::INPUT, "q는 트리를 닫고 들어오기 전 창으로 (닫힌 목록 창이 아니라)");
    // 붙은 트리 (넓은 화면): 포커스 모양 그대로
    t.w = 140;
    t.frame();
    t.press("<Space>e");
    assert_eq!(t.st.focus.name(), "tree");
    t.press("?");
    assert!(t.st.looks_focused(WinName::TREE) && !t.st.looks_focused(WinName::INPUT), "붙은 트리도 포커스 모양 그대로 (그 앞 창이 아니라)");
    t.press("<Esc>");
}

/// canvas 고르기 창 (pickers canvas.lua): 캔버스만 (main 세션 폴더의 `.porchr/canvas/` 아래 `.md`, 하위 폴더·숨은 폴더까지, sub는 main의 것),
/// 세션 폴더의 다른 `.md`·`.md`가 아닌 파일은 없다. Enter는 고른 캔버스를 canvas buffer로
#[test]
fn canvas_picker_lists_only_canvases_of_the_main_folder() {
    let dir = crate::testdir::TestDir::new("canvas-pick");
    crate::canvas::tests::canvas_file(&dir, "plan.md", "# 계획\n");
    crate::canvas::tests::canvas_file(&dir, "f-1/결정.md", "# 결정\n");
    crate::canvas::tests::canvas_file(&dir, ".hidden/숨은.md", "# 숨은\n");
    crate::canvas::tests::canvas_file(&dir, "notes.txt", "x");
    std::fs::write(dir.join("README.md"), "# 밖\n").unwrap();
    // 캔버스 폴더 안에서 밖을 가리키는 링크 폴더 (porchr-ui가 열지 않는다: 고르기 창에도 없다)
    let outside = crate::testdir::TestDir::new("canvas-pick-out");
    std::fs::write(outside.join("밖.md"), "x").unwrap();
    std::os::unix::fs::symlink(&*outside, dir.join(crate::canvas::DIR).join("링크")).unwrap();
    std::fs::create_dir_all(dir.join("sub").join(crate::canvas::DIR)).unwrap();
    std::fs::write(dir.join("sub").join(crate::canvas::DIR).join("sub만.md"), "x").unwrap();
    let cwd = |d: &std::path::Path| d.display().to_string();
    // sub 세션 (하위 폴더): main 폴더의 캔버스
    let mut st = UiState::new("sub1".into(), cwd(&dir.join("sub")), None);
    let mut main = info("m1", Idle, 1, 1);
    main.cwd = cwd(&dir);
    let mut sub = info("sub1", Idle, 1, 1);
    sub.cwd = cwd(&dir.join("sub"));
    sub.parent_session_id = Some("m1".into());
    st.sessions.set_all(vec![main, sub]);
    let mut t = T::new(false, None, st);
    t.run("canvas.pick");
    let (title, rows) = list_window(&t.h).expect("canvas 고르기 창");
    assert!(title.contains("캔버스 열기"), "{title}");
    let mut shown: Vec<String> = rows.iter().map(|r| r.join(" ")).collect();
    shown.sort();
    assert_eq!(shown, [".hidden/숨은.md", "f-1/결정.md", "plan.md"], "캔버스만 (main 폴더의 것, 밖을 가리키는 링크는 빼고)");
    t.press("plan<CR>");
    let want = std::fs::canonicalize(dir.join(crate::canvas::DIR).join("plan.md")).unwrap();
    assert!(t.st.tab.list.contains(&crate::splits::Buf::Canvas(want)), "Enter로 연다: {:?} {:?}", t.st.tab.list, t.notices());
    // 세션이 없는 탭(welcome): 그 폴더가 아는 세션의 main 폴더면 그 캔버스, 아니면 없다 (porchr-ui가 열지 않는 것을 보이지 않게)
    let mut w = t.st.for_welcome();
    w.cwd = cwd(&dir);
    let mut t2 = T::new(false, None, w);
    t2.run("canvas.pick");
    assert_eq!(list_window(&t2.h).map(|(_, r)| r.len()), Some(3), "아는 세션의 main 폴더");
    let mut w = t2.st.for_welcome();
    let lone = crate::testdir::TestDir::new("canvas-pick-lone");
    crate::canvas::tests::canvas_file(&lone, "혼자.md", "x");
    w.cwd = cwd(&lone);
    let mut t3 = T::new(false, None, w);
    t3.run("canvas.pick");
    assert_eq!(list_window(&t3.h).map(|(_, r)| r.len()), Some(0), "세션이 없는 폴더의 캔버스는 없다");
}

/// 고르기 창이 더한 키(opts.keys)는 그 창에서만: 기본 키(Enter·j …)를 더해도 다른 고르기 창의 기본 키는 그대로. 손잡이는 그 창에만
#[test]
fn picker_keys_and_handles_are_per_picker() {
    let mut t = T::new(false, None, state());
    t.h.lua.load(r#"
        H1 = porchr.ui.select({ "a", "b" }, { prompt = "첫 창", filter = false, keys = { ["<CR>"] = function() HIT = "enter" end, j = function() HIT = "j" end } }, function() end)
    "#).exec().unwrap();
    t.effects.extend(t.h.drain(&mut t.st));
    t.frame();
    t.press("<CR>");
    assert_eq!(t.h.lua.globals().get::<String>("HIT").unwrap(), "enter", "그 창에서는 더한 키");
    t.press("<Esc>");
    t.st.notify("알림 하나".to_string());
    t.run("notify.history");
    assert!(list_window(&t.h).is_some());
    t.press("<CR>");
    assert!(list_window(&t.h).is_none(), "다른 목록 창의 Enter는 기본 그대로 (닫는다)");
    t.run("session.info");
    let before = t.draw().1;
    t.press("j");
    assert_ne!(t.draw().1, before, "다른 목록 창의 j는 기본 그대로 (아래 줄)");
    t.press("q");
    // 옛 손잡이: 다른 고르기 창이 떠 있어도 그 창에는 하지 않는다
    t.h.lua.load(r#"H1 = porchr.ui.select({ "a" }, { prompt = "첫 창" }, function() end)"#).exec().unwrap();
    t.effects.extend(t.h.drain(&mut t.st));
    t.frame();
    let theme = crate::theme::current().name.clone();
    t.run("theme.pick");
    t.press("<Down>");
    let stale: String = t.h.lua.load(r#"local o = tostring(H1.is_open()); H1.close(); H1.update({ "x" }); return o"#).eval().unwrap();
    t.frame();
    assert_eq!(stale, "false", "바뀐 고르기 창의 손잡이는 닫힌 것");
    assert!(list_window(&t.h).is_some_and(|(title, _)| title.contains("테마 고르기")), "옛 손잡이로 지금 창을 닫거나 바꾸지 않는다");
    t.press("<Esc>");
    assert_eq!(crate::theme::current().name, theme, "Esc로 되돌린다");
    crate::theme::set_current(crate::theme::test_terminal());
}

/// 화면 플러그인 동작을 Lua에서 부르는데 등록한 플러그인이 없으면: 모르는 동작이 아니라 그렇다고 (키·버튼과 같은 글, 같은 정보 알림).
/// Lua 오류가 아니다 (다른 플러그인의 동작을 부른 플러그인이 멈추지 않게: 트리의 session.rename{id}), 콜백은 ok = false
#[test]
fn calling_a_missing_screen_action_from_lua_says_so() {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let mut l = crate::plugin::tests::plugin_src(r#"
        function go()
          OK = pcall(porchr.action, "keymap.list")
          porchr.action("session.rename", { id = "s1" }, function(ok, v) CB = tostring(ok) .. ":" .. tostring(v) end)
        end
    "#)
    .unwrap();
    let mut st = state();
    l.host.start(&mut st);
    l.host.lua.load("go()").exec().unwrap();
    let effects = l.host.drain(&mut st);
    assert!(l.host.lua.load("return OK").eval::<bool>().unwrap(), "Lua 오류가 아니다");
    let msgs: Vec<(crate::state::Level, String)> = st.history.iter().map(|n| (n.level, n.msg.clone())).collect();
    assert!(msgs.iter().any(|(lv, m)| *lv == crate::state::Level::Info && m.contains("keymap.list을(를) 등록한 플러그인이 없다")), "{msgs:?}");
    assert!(msgs.iter().any(|(_, m)| m.contains("session.rename을(를) 등록한 플러그인이 없다")), "인자를 주어도: {msgs:?}");
    for e in effects {
        if let Effect::PluginCallback { id, ok, value } = e {
            let _ = l.host.callback(id, ok, value, &mut st);
        }
    }
    let cb: String = l.host.lua.load("return CB").eval().unwrap();
    assert!(cb.starts_with("false:") && cb.contains("session.rename"), "콜백은 ok = false: {cb}");
}

/// 고르기 창이 더한 키를 기본 키의 다른 표기(`<enter>`)로 주어도 그 창에서만 (다른 고르기 창의 Enter는 그대로). porchr.keymap.normalize
#[test]
fn picker_keys_compare_normalized_names() {
    let mut t = T::new(false, None, state());
    let n: String = t.h.lua.load(r#"return porchr.keymap.normalize("<enter>") .. " " .. porchr.keymap.normalize("<c-d>") .. " " .. porchr.keymap.normalize("<leader>a")"#).eval().unwrap();
    assert_eq!(n, "<CR> <C-d> <leader>a");
    t.h.lua.load(r#"porchr.ui.select({ "a" }, { prompt = "첫 창", keys = { ["<enter>"] = function() HIT = "enter" end } }, function() end)"#).exec().unwrap();
    t.effects.extend(t.h.drain(&mut t.st));
    t.frame();
    t.press("<CR>");
    assert_eq!(t.h.lua.globals().get::<String>("HIT").unwrap(), "enter");
    t.press("<Esc>");
    t.st.notify("알림 하나".to_string());
    t.run("notify.history");
    t.press("<CR>");
    assert!(list_window(&t.h).is_none(), "다른 목록 창의 Enter는 기본 그대로");
}

/// 인자를 받는 엔진 동작(canvas.open·buffer.select)을 인자 없이 부르면 빠진 인자를 (화면 플러그인 동작이라고 하지 않는다). 인자가 없어도
/// 되는 엔진 동작(session.new)은 그대로
#[test]
fn engine_arg_actions_without_args_say_the_missing_arg() {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let mut l = crate::plugin::tests::plugin_src(r#"
        function try(name) local ok, e = pcall(porchr.action, name); return tostring(ok) .. " " .. tostring(e) end
    "#)
    .unwrap();
    let mut st = state();
    l.host.start(&mut st);
    let a: String = l.host.lua.load(r#"return try("canvas.open")"#).eval().unwrap();
    assert!(a.starts_with("false") && a.contains("path") && !a.contains("등록한 플러그인"), "{a}");
    let b: String = l.host.lua.load(r#"return try("buffer.select")"#).eval().unwrap();
    assert!(b.contains("index") && !b.contains("등록한 플러그인"), "{b}");
    let c: String = l.host.lua.load(r#"return try("session.new")"#).eval().unwrap();
    assert!(c.starts_with("true"), "{c}");
}

/// 화면 묶음이 알린 슬래시 명령의 표 (pickers slash.lua): 입력창에서 보내면 Claude에 보내지 않고 porchr 동작. `/status` 세션 정보,
/// `/help` 키맵 목록, `/resume <글>` 그 글로 거른 이어받기 창, `/plan` 권한 모드 plan, `/login` 로그인, `/branch` fork, `/exit` 닫기.
/// 표에 없는 명령(`/compact`)과 받을 칸이 없는 명령 뒤의 글(`/plan 계획`)은 그대로 보낸다
#[test]
fn the_screen_bundle_slash_table_runs_porchr_actions() {
    let mut t = T::new(false, None, state());
    let names: Vec<&str> = t.st.slash_commands.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["model", "effort", "plan", "login", "status", "resume", "branch", "tasks", "help", "exit"]);
    let send = |t: &mut T, text: &str| {
        t.st.focus = WinName::INPUT;
        t.st.input_set(text, None);
        let e = t.press("<CR>");
        (e, t.frame())
    };
    let (e, scr) = send(&mut t, "/status");
    assert!(!e.iter().any(|x| matches!(x, Effect::Prompt(_))) && scr.contains("┌ 세션 정보 · 세션 s1 ") && t.st.input.is_empty(), "{e:?}\n{scr}");
    t.press("q");
    let (_, scr) = send(&mut t, "/help");
    assert!(scr.contains("┌ 키맵 ("), "{scr}");
    t.press("<Esc>");
    let (e, scr) = send(&mut t, "/continue 1a2b");
    assert!(e.iter().any(|x| matches!(x, Effect::Fetch { name, .. } if name == "agent_sessions")) && scr.contains("에이전트 세션 이어받기") && scr.contains("거르기 › 1a2b"), "{e:?}\n{scr}");
    t.press("<Esc>");
    let (e, _) = send(&mut t, "/plan");
    assert!(matches!(e.as_slice(), [Effect::SpecSet { permission_mode: Some(m), model: None, effort: None, .. }] if m == "plan"), "{e:?}");
    let (e, _) = send(&mut t, "/login");
    assert_eq!(e, vec![Effect::AgentLogin { agent: "claude".into() }]);
    let (e, _) = send(&mut t, "/branch");
    assert!(matches!(e.as_slice(), [Effect::ForkSession { session_id, .. }] if session_id == "s1"), "{e:?}");
    let (e, _) = send(&mut t, "/quit");
    assert_eq!(e, vec![Effect::Quit]);
    let (e, _) = send(&mut t, "/plan 이걸 계획해줘");
    assert_eq!(e, vec![Effect::Prompt("/plan 이걸 계획해줘".into())], "받을 칸이 없는 명령 뒤에 글이 있으면 Claude에 그대로");
    let (e, _) = send(&mut t, "/compact");
    assert_eq!(e, vec![Effect::Prompt("/compact".into())], "표에 없는 명령은 Claude에");
}

/// 입력창 화면 줄 이동의 폭은 그린 입력창 글 폭과 같다 (트리를 열거나 window를 나눠도: 그린 줄과 이동이 같은 줄을 센다)
#[test]
fn input_wrap_width_is_the_drawn_width() {
    use crate::wins::WinName as W;
    let mut t = T::new(true, None, UiState::new("s1".into(), "/w".into(), None));
    let mut check = |t: &mut T, what: &str| {
        t.frame();
        let r = t.st.wins.rect(W::INPUT).expect("입력창");
        let fh = t.st.panels.borrow().engine_frame(W::INPUT).cfg.frame_h() as usize;
        assert_eq!(t.st.input.wrap_width(), (r.width as usize).saturating_sub(fh).max(2), "{what}: 입력창 {r:?}");
    };
    check(&mut t, "처음");
    t.press("<Space>e");
    check(&mut t, "트리");
    t.press("<C-l><C-w>v");
    check(&mut t, "window 나눔");
    t.w = 50;
    check(&mut t, "좁은 화면");
}
