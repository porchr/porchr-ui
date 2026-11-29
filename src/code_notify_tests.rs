//! 화면 묶음 porchr-code의 데스크톱 알림 플러그인 시험: 턴 끝 알림을 언제·어떤 글로 낼지. 내보내기
//! (`[ui] notify` 방법·tmux 감싸기)는 엔진(sessions.rs `Notifier::sequence_for`). 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)를
//! 찾기(discover.rs)대로 읽은 호스트로 본다. 턴 끝 알림이 엔진(sessions.rs `turn_end_alert`·`Sessions::update`)에 있었을 때의 단위 시험을 옮겼다
use super::*;
use crate::sessions::tests::info;
use crate::sessions::{NotifyMode, NotifyScope};
use porchr_proto::{EventBody, SessionState, TurnEnded};
use ratatui::layout::Rect;
use std::path::PathBuf;

fn code_dir() -> PathBuf {
    match std::env::var_os("PORCHR_CODE_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-code")),
    }
}

/// 화면 묶음 porchr-code만 (조작 플러그인 없이 내장 키맵), 보는 세션 "s"(이름 "세션 s")와 다른 세션 "o"(돌던 중)
fn setup() -> (PluginHost, UiState) {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let code = code_dir();
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: true, cli: &[], screen: Some(&code), config: &missing, plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    let mut h = PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다");
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.sessions.set_all(vec![info("s", SessionState::Running, 1, 1), info("o", SessionState::Running, 2, 2)]);
    h.start(&mut st);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    (h, st)
}

/// 낸 데스크톱 알림 (제목, 글)
fn notes(effects: Vec<Effect>) -> Vec<(String, String)> {
    effects
        .into_iter()
        .filter_map(|e| match e {
            Effect::DesktopNotify { title, body } => Some((title, body)),
            _ => None,
        })
        .collect()
}

fn turn_end(h: &mut PluginHost, st: &mut UiState, seq: u64, reason: &str, is_error: bool) -> Vec<(String, String)> {
    let ev = crate::model::tests::raw(seq, EventBody::TurnEnded(TurnEnded::new(reason, is_error)));
    st.apply_event(&ev);
    notes(h.on_event(&ev, st))
}

/// 보는 세션의 턴 끝 이벤트: 끝남·오류로 끝남·에이전트가 턴 도중에 끝남을 가르고, 멈춘 턴은 알리지 않는다. 에이전트 글은 넣지 않는다
#[test]
fn turn_end_event_of_the_viewed_session() {
    let (mut h, mut st) = setup();
    let t = || "porchr · 세션 s".to_string();
    assert_eq!(turn_end(&mut h, &mut st, 1, "end_turn", false), vec![(t(), "턴이 끝났다".into())]);
    assert_eq!(turn_end(&mut h, &mut st, 2, "cancelled", false), vec![], "멈춘 턴은 알리지 않는다");
    assert_eq!(turn_end(&mut h, &mut st, 3, "process_exited", true), vec![(t(), "에이전트가 턴 도중에 끝났다".into())]);
    assert_eq!(turn_end(&mut h, &mut st, 4, "max_turn_requests", true), vec![(t(), "턴이 오류로 끝났다".into())]);
    // 이름이 없는 세션은 세션 id 앞 8글자
    let mut me = info("s", SessionState::Idle, 1, 5);
    me.title = None;
    st.sessions.update(me);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    assert_eq!(turn_end(&mut h, &mut st, 5, "end_turn", false), vec![("porchr · s".into(), "턴이 끝났다".into())]);
}

/// 세션을 열 때 다시 받는 지난 이벤트(`replay_seq`까지)는 알리지 않는다, `[ui] notify_turn_end = false`·`notify = "off"`면 알리지 않는다
#[test]
fn replayed_turn_ends_and_settings() {
    let (mut h, mut st) = setup();
    st.replay_seq = 3;
    assert_eq!(turn_end(&mut h, &mut st, 3, "end_turn", false), vec![], "지난 이벤트 (마지막 것까지)");
    assert_eq!(turn_end(&mut h, &mut st, 4, "end_turn", false).len(), 1, "그 뒤 이벤트");
    st.notifier.turn_end = false;
    assert_eq!(turn_end(&mut h, &mut st, 5, "end_turn", false), vec![], "notify_turn_end = false");
    st.notifier.turn_end = true;
    st.notifier.mode = NotifyMode::Off;
    assert_eq!(turn_end(&mut h, &mut st, 6, "end_turn", false), vec![], "notify = off");
}

/// 다른 세션은 `[ui] notify_scope = "all"`일 때 엔진이 알려 준 턴을 마친 세션으로 (쉼이면 턴 끝, 끝남이면 에이전트가 턴 도중에 끝남).
/// 보는 세션은 턴 끝 이벤트가 알리므로 여기서는 빼고, 끝나자마자 다음 턴이 이어져도 알린다
#[test]
fn other_sessions_turn_ends_with_scope_all() {
    let (mut h, mut st) = setup();
    let fire = |h: &mut PluginHost, st: &mut UiState| notes(h.fire_ui(st, Rect::new(0, 0, 80, 24)));
    st.sessions.update(info("o", SessionState::Idle, 2, 3));
    assert_eq!(fire(&mut h, &mut st), vec![], "notify_scope = this(기본)면 다른 세션은 알리지 않는다");
    st.notifier.scope = NotifyScope::All;
    st.sessions.update(info("o", SessionState::Running, 2, 4));
    st.sessions.update(info("o", SessionState::Idle, 2, 5));
    st.sessions.update(info("o", SessionState::Running, 2, 6));
    st.sessions.update(info("s", SessionState::Idle, 1, 6));
    assert_eq!(fire(&mut h, &mut st), vec![("porchr · 세션 o".into(), "턴이 끝났다".into())], "보는 세션 s는 빼고, 다음 턴이 이어져도");
    st.sessions.update(info("o", SessionState::Exited, 2, 7));
    assert_eq!(fire(&mut h, &mut st), vec![("porchr · 세션 o".into(), "에이전트가 턴 도중에 끝났다".into())]);
    assert_eq!(fire(&mut h, &mut st), vec![], "한 번만");
}

/// 세션을 바꿔도 알림 설정은 설정 파일 값 그대로 (`porchr.state().notify`: 기본값으로 돌아가면 notify_turn_end = false가 풀린다)
#[test]
fn settings_survive_a_session_switch() {
    let (mut h, mut st) = setup();
    st.notifier.turn_end = false;
    st.notifier.scope = NotifyScope::All;
    let o = st.sessions.get("o").cloned().unwrap();
    let mut st = st.for_session(&o);
    h.start(&mut st);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    assert_eq!((st.notifier.turn_end, st.notifier.scope), (false, NotifyScope::All));
    let mut ev = crate::model::tests::raw(9, EventBody::TurnEnded(TurnEnded::new("end_turn", false)));
    ev.session_id = "o".into();
    st.apply_event(&ev);
    assert_eq!(notes(h.on_event(&ev, &mut st)), vec![], "notify_turn_end = false는 세션을 바꿔도");
}

/// 새로 생긴 답 대기 (엔진의 `Notifier::wants`·`sequence`에서 옮겼다): 보는 세션 것은 데스크톱 알림, notify_scope = "all"이면
/// 다른 세션 것도. 다른 세션 것은 화면 알림으로도 (다음 답 대기 세션으로 가는 키와). 붙을 때 이미 기다리던 것은 알리지 않는다,
/// notify_turn_end = false여도 답 대기는 알린다, notify = "off"면 데스크톱 알림이 없다 (화면 알림은 있다)
#[test]
fn new_waits_are_notified() {
    use crate::sessions::tests::perm;
    let (mut h, mut st) = setup();
    let fire = |h: &mut PluginHost, st: &mut UiState| notes(h.fire_ui(st, Rect::new(0, 0, 80, 24)));
    let mut me = info("s", SessionState::AwaitingPermission, 1, 2);
    me.pending_permissions.push(perm("p1"));
    st.sessions.update(me.clone());
    assert_eq!(fire(&mut h, &mut st), vec![("porchr · 세션 s".into(), "권한 요청: Bash ls".into())]);
    assert_eq!(fire(&mut h, &mut st), vec![], "한 번만");
    st.notifier.turn_end = false;
    me.pending_elicitations.push(porchr_proto::PendingElicitation { request_id: "q1".into(), tool_call_id: None, message: "색은?".into() });
    st.sessions.update(me.clone());
    assert_eq!(fire(&mut h, &mut st), vec![("porchr · 세션 s".into(), "질문: 색은?".into())], "notify_turn_end는 답 대기와 상관없다");
    // 다른 세션: 화면 알림은 늘, 데스크톱 알림은 notify_scope = "all"일 때
    let mut o = info("o", SessionState::AwaitingPermission, 2, 3);
    o.pending_permissions.push(perm("p2"));
    st.sessions.update(o.clone());
    assert_eq!(fire(&mut h, &mut st), vec![], "notify_scope = this");
    assert!(st.notice.as_ref().is_some_and(|(m, _)| m == "다른 세션이 답을 기다린다: 세션 o · 권한 요청: Bash ls (Ctrl+G 가기)"), "{:?}", st.notice);
    st.notifier.scope = NotifyScope::All;
    o.pending_permissions.push(perm("p3"));
    st.sessions.update(o.clone());
    assert_eq!(fire(&mut h, &mut st), vec![("porchr · 세션 o".into(), "권한 요청: Bash ls".into())]);
    st.notifier.mode = NotifyMode::Off;
    o.pending_permissions.push(perm("p4"));
    st.sessions.update(o);
    assert_eq!(fire(&mut h, &mut st), vec![], "notify = off");
    assert!(st.notice.as_ref().is_some_and(|(m, _)| m.starts_with("다른 세션이 답을 기다린다")));
}

/// 답 대기 알림의 터미널 바이트 (엔진의 `Notifier::sequence`가 쓰던 것과 같다): 방법·tmux 감싸기·제어 문자와 구분자 빼기는 엔진
#[test]
fn wait_notification_bytes() {
    use crate::sessions::tests::perm;
    let (mut h, mut st) = setup();
    let mut me = info("s", SessionState::AwaitingPermission, 1, 2);
    me.title = Some("작업;하나".into());
    let mut p = perm("p1");
    p.tool_call.title = Some("Bash\nls".into());
    me.pending_permissions.push(p);
    st.sessions.update(me);
    let (title, body) = notes(h.fire_ui(&mut st, Rect::new(0, 0, 80, 24))).into_iter().next().expect("알림");
    let mut n = crate::sessions::Notifier::default();
    assert_eq!(n.sequence_for(&title, &body).as_deref(), Some("\x07"));
    n.mode = NotifyMode::Osc9;
    assert_eq!(n.sequence_for(&title, &body).as_deref(), Some("\x1b]9;porchr · 작업,하나: 권한 요청: Bashls\x07"));
    n.mode = NotifyMode::Osc777;
    n.in_tmux = true;
    assert_eq!(n.sequence_for(&title, &body).as_deref(), Some("\x1bPtmux;\x1b\x1b]777;notify;porchr · 작업,하나;권한 요청: Bashls\x07\x1b\\"));
}

fn screen_at(h: &mut PluginHost, st: &mut UiState, w: u16, ht: u16) -> String {
    h.fire_ui(st, Rect::new(0, 0, w, ht));
    crate::view::screen(st, w, ht)
}

/// 알림 창: 새 알림을 맡아 대화 창 오른쪽 위에, 주의·오류는 테두리 제목, 새것이 위에 셋까지. 넷째도 맡는다 (엔진이 맨 아래 줄에 보이지 않는다)
#[test]
fn notice_windows_take_and_show_notices() {
    let (mut h, mut st) = setup();
    st.warn("시험 주의");
    let scr = screen_at(&mut h, &mut st, 80, 24);
    let rows: Vec<&str> = scr.lines().collect();
    assert!(rows[2].ends_with("┌ 주의 ─────┐ ") && rows[3].ends_with("│ 시험 주의 │ "), "대화 창 오른쪽 위 (위 여백 1 + 한 줄)\n{scr}");
    assert!(st.unclaimed_notices(9).is_empty(), "notify 플러그인이 맡았다");
    for m in ["하나", "둘"] {
        st.notify(m);
    }
    st.error("셋째는 오류");
    let scr = screen_at(&mut h, &mut st, 80, 24);
    let (a, b, c) = (scr.find("셋째는 오류").unwrap(), scr.find("│ 둘 ").unwrap(), scr.find("│ 하나 ").unwrap());
    assert!(a < b && b < c, "새것이 위\n{scr}");
    assert!(scr.contains("┌ 오류 ") && !scr.contains("시험 주의"), "셋까지 (넷째는 밀려난다)\n{scr}");
    assert!(st.unclaimed_notices(9).is_empty(), "밀려난 것도 맡은 채");
    st.log("기록은 뜨지 않는다");
    assert!(!screen_at(&mut h, &mut st, 80, 24).contains("기록은 뜨지 않는다"));
    // 낮은 화면(대화 창 글 칸 위부터 화면 아래까지가 6줄보다 낮다)에는 띄우지 않는다 (엔진이 그리던 알림 창과 같다)
    assert!(!screen_at(&mut h, &mut st, 80, 5).contains("셋째는 오류"));
    assert!(screen_at(&mut h, &mut st, 80, 24).contains("셋째는 오류"), "다시 커지면 다시 보인다");
    // 띄울 칸이 없을 때 온 알림은 맡지 않는다: porchr-ui가 맨 아래 줄 끝에 보인다 (아무 데도 안 보인 채 사라지지 않게)
    screen_at(&mut h, &mut st, 80, 5);
    st.notify("낮은 화면의 알림");
    let scr = screen_at(&mut h, &mut st, 80, 5);
    assert!(st.unclaimed_notices(9).iter().any(|n| n.msg == "낮은 화면의 알림") && scr.lines().last().unwrap().contains("낮은 화면의 알림"), "{scr}");
}

/// 맥락 보드가 붙어 있으면 알림 창은 그 왼쪽(대화 칸 오른쪽 위)에
#[test]
fn notice_windows_stay_left_of_a_docked_board() {
    let (mut h, mut st) = setup();
    st.component_calls.push(("board.toggle".into(), serde_json::Value::Null, false));
    screen_at(&mut h, &mut st, 120, 30);
    st.notify("보드 왼쪽 알림");
    let scr = screen_at(&mut h, &mut st, 120, 30);
    let row = scr.lines().find(|l| l.contains("보드 왼쪽 알림")).unwrap_or_default();
    let board = h.lua.load("return porchr.win.get_view('board').rect.width").eval::<u16>().unwrap();
    assert!(board > 0, "보드가 붙었다");
    let right = crate::wrap::str_width(row.split("보드 왼쪽 알림").next().unwrap()) + crate::wrap::str_width("보드 왼쪽 알림 │");
    assert_eq!(right, 120 - board as usize - 1, "보드 앞 한 칸까지\n{scr}");
}

/// 알림 창의 테두리 색·제목은 수준마다 (terminal 테마: 오류 Error 빨강, 주의 Warn 노랑: 엔진이 그리던 알림 창과 같다), 대화 창 위 여백만큼 같이 내려온다
#[test]
fn notice_window_colors_and_padding() {
    use ratatui::style::Color;
    let (mut h, mut st) = setup();
    st.error("보내지 못했다");
    st.warn("설정 값이 틀렸다");
    let scr = screen_at(&mut h, &mut st, 80, 24);
    let lines: Vec<&str> = scr.lines().collect();
    let warn = lines.iter().position(|l| l.contains("설정 값이 틀렸다")).expect(&scr);
    let err = lines.iter().position(|l| l.contains("보내지 못했다")).expect(&scr);
    assert!(warn < err && lines[warn - 1].contains("┌ 주의 ") && lines[err - 1].contains("┌ 오류 "), "{scr}");
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    t.draw(|f| crate::view::draw(f, &mut st)).unwrap();
    let buf = t.backend().buffer();
    let corner = |y: usize| {
        let x = (0..80u16).rev().find(|&x| buf.cell((x, y as u16)).unwrap().symbol() == "┌").unwrap();
        let c = buf.cell((x, y as u16)).unwrap();
        let title = buf.cell((x + 2, y as u16)).unwrap();
        (c.fg, title.modifier.contains(ratatui::style::Modifier::BOLD))
    };
    assert_eq!(corner(err - 1), (Color::Red, true), "오류 테두리는 Error 색, 제목은 굵게");
    assert_eq!(corner(warn - 1), (Color::Yellow, true), "주의 테두리는 Warn 색");
    // 배치 플러그인(porchr-code layout)이 대화 창 위 여백을 놓는다
    h.lua.load("porchr.opt.transcript_padding_top = 2; porchr.layout.refresh()").exec().unwrap();
    let scr = screen_at(&mut h, &mut st, 80, 24);
    assert_eq!(scr.lines().position(|l| l.contains("설정 값이 틀렸다")), Some(warn + 1), "여백이 한 줄 늘면 한 줄 내려온다\n{scr}");
}

/// 옵션 sounds: 데스크톱 알림과 같은 때 소리를 낸다 (턴 끝 → turn_end, 오류·에이전트가 턴 도중에 끝남 → error, 답 대기 → wait,
/// volume 그대로). `[ui] notify = "off"`여도 낸다, 멈춘 턴·지난 이벤트·notify_turn_end = false의 턴 끝은 없다. 시험 빌드의 소리는 적기만 한다
#[test]
fn sounds_play_at_the_notification_moments() {
    use crate::sessions::tests::perm;
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let dir = crate::testdir::TestDir::new("code-sounds");
    let f = |n: &str| {
        let p = dir.join(n);
        std::fs::write(&p, b"RIFF").unwrap();
        std::fs::canonicalize(&p).unwrap()
    };
    let (end, err, wait) = (f("end.wav"), f("err.wav"), f("wait.wav"));
    let code = code_dir();
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: true, cli: &[], screen: Some(&code), config: &missing, plugins_dirs: &[] });
    let mut h = PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다");
    // 사용자 init.lua처럼 읽은 뒤에 옵션을 놓는다 (처음 화면 크기를 받을 때 읽는다)
    h.lua.load(format!("porchr.opt.sounds = {{ turn_end = {:?}, error = {:?}, wait = {:?}, volume = 0.4 }}", end.to_str().unwrap(), err.to_str().unwrap(), wait.to_str().unwrap())).exec().unwrap();
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.sessions.set_all(vec![info("s", SessionState::Running, 1, 1), info("o", SessionState::Running, 2, 2)]);
    h.start(&mut st);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    turn_end(&mut h, &mut st, 1, "end_turn", false);
    turn_end(&mut h, &mut st, 2, "cancelled", false);
    turn_end(&mut h, &mut st, 3, "max_turn_requests", true);
    st.notifier.mode = NotifyMode::Off;
    turn_end(&mut h, &mut st, 4, "process_exited", true);
    st.replay_seq = 5;
    turn_end(&mut h, &mut st, 5, "end_turn", false);
    st.notifier.turn_end = false;
    turn_end(&mut h, &mut st, 6, "end_turn", false);
    let mut me = info("s", SessionState::AwaitingPermission, 1, 7);
    me.pending_permissions.push(perm("p1"));
    me.pending_permissions.push(perm("p2"));
    st.sessions.update(me);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    let v = 0.4;
    assert_eq!(h.sounds_played(), vec![(end.clone(), v), (err.clone(), v), (err, v), (wait, v)], "답 대기 둘이 한 번에 오면 소리는 하나");
}

/// 옵션 sounds의 경로가 틀리면 알린다 (상대 경로는 읽은 뒤라 쓸 수 없다)
#[test]
fn bad_sound_paths_are_noticed() {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let code = code_dir();
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: true, cli: &[], screen: Some(&code), config: &missing, plugins_dirs: &[] });
    let mut h = PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다");
    h.lua.load(r#"porchr.opt.sounds = { turn_end = "end.wav" }"#).exec().unwrap();
    let mut st = UiState::new("s".into(), "/".into(), None);
    h.start(&mut st);
    h.fire_ui(&mut st, Rect::new(0, 0, 80, 24));
    assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("end.wav")), "{:?}", st.notice);
    assert!(h.sounds_played().is_empty());
}
