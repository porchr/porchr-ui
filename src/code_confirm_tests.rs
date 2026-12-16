//! 화면 묶음 porchr-code의 확인 창 플러그인 시험: 엔진 동작이 연 확인 창(세션 지우기·이어받기 충돌 …)을 이름이
//! confirm인 Lua 창에 그리고 y·Enter·n·Esc·q와 둘째 갈래 m(main만)·f(fork), 한글 상태의 자모로 답한다. 엔진이 지키는 것(다 보인 확인 창에만,
//! 사용자 키로만)은 confirm_claim_tests.rs. 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)·porchr-nvim(`PORCHR_NVIM_DIR`)을 찾기(discover.rs)대로 읽는다
use super::*;
use crate::sessions::tests::info;
use porchr_proto::SessionState;
use ratatui::layout::Rect;
use std::path::PathBuf;

fn dir(k: &str, def: &str) -> PathBuf {
    match std::env::var_os(k) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).join(def),
    }
}

/// 화면 묶음 porchr-code (+ porchr-nvim), 지금 세션 "s"와 main "m"(sub 둘)
fn setup(nvim: bool) -> (PluginHost, UiState) {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let code = dir("PORCHR_CODE_DIR", "porchr-code");
    let cli = if nvim { vec![dir("PORCHR_NVIM_DIR", "porchr-nvim")] } else { vec![] };
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: !nvim, cli: &cli, screen: Some(&code), config: &missing, plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    let mut h = PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다");
    let mut st = UiState::new("s".into(), "/".into(), None);
    let mut subs = vec![info("s", SessionState::Idle, 1, 1), info("m", SessionState::Idle, 2, 2)];
    for id in ["m-sub1", "m-sub2"] {
        let mut i = info(id, SessionState::Idle, 3, 3);
        i.parent_session_id = Some("m".into());
        subs.push(i);
    }
    st.sessions.set_all(subs);
    // 시험이 여는 확인 창은 사용자 키로 연 것이 아니다 (보인 뒤 잠깐 막기는 confirm_claim_tests.rs)
    st.ask_settle = std::time::Duration::ZERO;
    h.start(&mut st);
    frame(&mut h, &mut st, 100, 30);
    (h, st)
}

fn frame(h: &mut PluginHost, st: &mut UiState, w: u16, ht: u16) -> String {
    h.fire_ui(st, Rect::new(0, 0, w, ht));
    let scr = crate::view::screen(st, w, ht);
    // 플러그인 오류 알림이 있으면 그 자리에서 (단위 시험이 오류를 놓치지 않게)
    let bad: Vec<&str> = st.history.iter().filter(|n| n.level >= crate::state::Level::Warn && n.msg.contains("플러그인")).map(|n| n.msg.as_str()).collect();
    assert!(bad.is_empty(), "플러그인 오류: {bad:?}");
    scr
}

/// 키 하나 (App::handle_key 차례)
fn key(h: &mut PluginHost, st: &mut UiState, k: KeyEvent) -> Vec<Effect> {
    st.ask_gate.borrow_mut().user_input(true);
    let e = match st.overlay_key(&k) {
        Some(e) => e,
        None if st.confirm_by_plugin() => h.confirm_key(&k, st),
        None => h.on_key(&k, st),
    };
    st.ask_gate.borrow_mut().user_input(false);
    e
}

/// 사용자가 누른 키로 연 확인 창 (트리 d처럼: 사용자 키로 열지 않은 확인 창의 잠깐 막기는 confirm_claim_tests.rs)
fn delete_by_key(st: &mut UiState, id: &str) {
    st.ask_gate.borrow_mut().user_input(true);
    st.confirm_delete(vec![id.into()]);
    st.ask_gate.borrow_mut().user_input(false);
}

fn ch(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn code(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

/// 지우기 확인 창: 엔진 글(제목·설명·안내 줄)을 가운데에, 예 y·Y·ㅛ·Enter, 아니오 n·N·ㅜ·q·ㅂ·Esc, 묶지 않은 키는 그대로
#[test]
fn delete_confirm_draws_engine_text_and_takes_yes_no() {
    for nvim in [false, true] {
        let (mut h, mut st) = setup(nvim);
        for (k, yes) in [(ch('y'), true), (ch('Y'), true), (ch('ㅛ'), true), (code(KeyCode::Enter), true), (ch('n'), false), (ch('N'), false), (ch('ㅜ'), false), (ch('q'), false), (ch('ㅂ'), false), (code(KeyCode::Esc), false)] {
            delete_by_key(&mut st, "s");
            let scr = frame(&mut h, &mut st, 100, 30);
            assert!(scr.contains("┌ 세션 1개 지우기 ") && scr.contains("· 세션 s (지금 세션)") && scr.contains("y·Enter 지우기 · n·Esc 그만두기"), "{scr}");
            assert!(st.confirm_by_plugin(), "porchr-code confirm이 맡아 보인다");
            assert!(key(&mut h, &mut st, ch('x')).is_empty() && st.confirm.is_some(), "묶지 않은 키는 창을 그대로");
            let e = key(&mut h, &mut st, k);
            if yes {
                assert_eq!(e, vec![Effect::DeleteSessions(vec!["s".into()])], "{k:?}");
            } else {
                assert!(e.is_empty(), "{k:?}");
            }
            assert!(st.confirm.is_none(), "{k:?}로 닫힌다");
            assert!(!frame(&mut h, &mut st, 100, 30).contains("세션 1개 지우기"), "답하면 창이 사라진다: {k:?} nvim {nvim}");
        }
    }
}

/// 둘째 갈래: sub가 딸린 main 지우기는 m·M·ㅡ (main만), 이어받기·보내기 충돌은 f·F·ㄹ (fork). 그 확인 창의 키가 아니면 그대로
#[test]
fn alt_keys_follow_the_confirm() {
    let (mut h, mut st) = setup(false);
    delete_by_key(&mut st, "m");
    let scr = frame(&mut h, &mut st, 100, 30);
    assert!(scr.contains("y·Enter 같이 지우기 · m main만 · n·Esc 그만두기"), "{scr}");
    assert!(key(&mut h, &mut st, ch('f')).is_empty() && st.confirm.is_some(), "지우기에 f는 없다");
    assert_eq!(key(&mut h, &mut st, ch('ㅡ')), vec![Effect::DeleteSessionsKeepSubs(vec!["m".into()])]);
    st.prompt_conflict("보낼 글".into(), "porchr 밖에서 열려 있다 (pid 42)".into());
    let scr = frame(&mut h, &mut st, 100, 30);
    assert!(scr.contains("porchr 밖에서 열려 있다 (pid 42)"), "{scr}");
    assert!(key(&mut h, &mut st, ch('m')).is_empty() && st.confirm.is_some(), "충돌 창에 m은 없다");
    assert_eq!(key(&mut h, &mut st, ch('ㄹ')), vec![Effect::ForkSession { session_id: "s".into(), then_prompt: Some("보낼 글".into()) }]);
}

/// 창 폭은 화면 폭 - 4를 20~64로 (엔진의 확인 창과 같다), 화면 크기가 바뀌면 다시. 낮아서 다 보이지 않으면 엔진 최소판
#[test]
fn width_follows_the_screen_and_a_low_screen_falls_back() {
    let (mut h, mut st) = setup(false);
    delete_by_key(&mut st, "s");
    let wide = frame(&mut h, &mut st, 100, 30);
    let top = wide.lines().find(|l| l.contains("┌ 세션 1개 지우기")).unwrap();
    assert_eq!(crate::wrap::str_width(top.trim()), 64, "{top:?}");
    let narrow = frame(&mut h, &mut st, 40, 30);
    let top = narrow.lines().find(|l| l.contains("┌ 세션 1개 지우기")).unwrap();
    assert_eq!(crate::wrap::str_width(top.trim()), 36, "{top:?}");
    assert!(st.confirm_by_plugin());
    frame(&mut h, &mut st, 100, 5);
    assert!(!st.confirm_by_plugin(), "글이 다 들어가지 않으면 맡아 보인 것이 아니다");
    assert!(key(&mut h, &mut st, ch('y')).is_empty() && st.confirm.is_some(), "낮은 화면에서는 예를 받지 않는다 (최소판도 다 보이지 않는다)");
}

/// nvim 조작에서도 확인 창이 떠 있는 동안은 leader·숫자가 확인 창 밖으로 가지 않는다 (옛 엔진 확인 창처럼 모든 키를 먼저 받는다)
#[test]
fn nvim_keys_do_not_leak_while_confirm_is_open() {
    let (mut h, mut st) = setup(true);
    delete_by_key(&mut st, "s");
    frame(&mut h, &mut st, 100, 30);
    for k in [ch(' '), ch('2'), ch('j'), ch('d')] {
        assert!(key(&mut h, &mut st, k).is_empty(), "{k:?}");
    }
    h.on_deadline(&mut st);
    assert!(st.which_key.is_none() && st.confirm.is_some(), "leader 창이 뜨지 않는다");
    assert_eq!(key(&mut h, &mut st, ch('y')), vec![Effect::DeleteSessions(vec!["s".into()])], "숫자·leader가 남지 않는다");
}


/// 닫기 확인 창 (코어 설정 `[core] on_ui_quit = "stop"`이고 도는 턴이 있다, kind `quit`): 엔진 글을 그리고 y면 코어도 끄고 닫기, 아니오면 아무것도
#[test]
fn quit_confirm_draws_engine_text_and_takes_yes_no() {
    use porchr_proto::rpc::{OnUiQuitResult, UiQuitAction};
    for nvim in [false, true] {
        let (mut h, mut st) = setup(nvim);
        st.sessions.update(info("s", SessionState::Running, 1, 2));
        let r = OnUiQuitResult { action: UiQuitAction::Stop, turns: 1, waiting: 0, background: 0, busy: true, started_by_ui: true, ui_clients: 1, draining: false };
        for (k, yes) in [(ch('y'), true), (code(KeyCode::Enter), true), (ch('n'), false), (code(KeyCode::Esc), false)] {
            assert_eq!(st.quit_asked(Some(&r), false), crate::quit::QuitStep::Asked);
            let scr = frame(&mut h, &mut st, 100, 30);
            assert!(
                scr.contains("┌ porchr-ui 닫기: 코어도 끈다 ") && scr.contains("코어도 같이 꺼져 하던 일이 멈춘다: 도는 턴 1개") && scr.contains("· 세션 s") && scr.contains("y·Enter 닫기 · n·Esc 그만두기"),
                "{scr}"
            );
            assert!(st.confirm_by_plugin(), "porchr-code confirm이 맡아 보인다");
            assert_eq!(crate::confirm_api::get(&st)["kind"], "quit", "porchr.confirm.get().kind");
            let e = key(&mut h, &mut st, k);
            assert_eq!(e, if yes { vec![Effect::QuitStop] } else { vec![] }, "{k:?} nvim {nvim}");
            assert!(st.confirm.is_none());
        }
    }
}
