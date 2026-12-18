//! 화면 묶음 porchr-code의 normal 조작 플러그인 시험: `keymap/`(style = "normal", Claude Code처럼 모드 없는 입력)을
//! 조작 플러그인으로 읽은 호스트로 키·동작을 본다. 화면 플러그인(트리)의 normal 모양 키, 처음 실행 창의 조작 고르기 쪽(pickers setup.lua)도.
//! 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)를 찾기대로 읽는다 (code_lists_tests.rs의 틀)
use super::code_lists_tests::{list_window, T};
use super::*;
use crate::sessions::tests::info;
use porchr_proto::SessionState;

fn code() -> std::path::PathBuf {
    match std::env::var_os("PORCHR_CODE_DIR") {
        Some(d) => std::path::PathBuf::from(d),
        None => std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-code")),
    }
}

/// 조작 플러그인 porchr-code keymap(설정 파일 `[ui] plugins = ["porchr-code.keymap"]`와 같은 길: 묶음 안 이름) → 화면 묶음
pub(crate) fn normal(st: UiState) -> T {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let code = code();
    let dir = crate::testdir::TestDir::new("code-keymap");
    let config = dir.join("config.toml");
    std::fs::write(&config, "[ui]\nplugins = [\"porchr-code.keymap\"]\n").unwrap();
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: false, cli: &[], screen: Some(&code), config: &config, plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    assert_eq!((found.plugins[0].keymap.as_deref(), found.keymap_from), (Some("normal"), crate::discover::KeymapFrom::Config), "{found:?}");
    let mut h = PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다");
    let mut st = st;
    h.start(&mut st);
    let mut t = T { h, st, w: 100, ht: 30, effects: vec![] };
    t.frame();
    t
}

fn state() -> UiState {
    let mut st = UiState::new("s".into(), "/w".into(), None);
    st.ask_settle = std::time::Duration::ZERO;
    st.sessions.set_all(vec![porchr_proto::SessionInfo { cwd: "/w".into(), ..info("s", SessionState::Idle, 1, 1) }]);
    st
}

fn shift_tab() -> KeyEvent {
    KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)
}

/// 모드 없이 바로 입력, Enter 보내기, ?는 빈 입력창에서만 키 목록, Ctrl+C 지우기 → 두 번 나가기, 쉬는 턴의 Esc는 아무것도, 턴 중 Esc는 멈추기,
/// Shift+Tab 다음 권한 모드, 진행 줄의 멈추기 키는 Esc
#[test]
fn normal_keys_type_right_away_and_follow_claude_code() {
    let mut t = normal(state());
    assert_eq!(t.h.lua.load("return porchr.style()").eval::<String>().unwrap(), "normal");
    assert_eq!(t.st.mode_label, None, "입력창 제목에 모드가 없다");
    t.press("hi");
    assert_eq!(t.st.input.text(), "hi", "i 없이 바로 입력");
    t.press("?");
    assert_eq!(t.st.input.text(), "hi?", "글이 있으면 ?는 글자");
    assert!(list_window(&t.h).is_none());
    assert!(t.press("<C-c>").is_empty() && t.st.input.text().is_empty(), "Ctrl+C는 쓰던 글을 지운다");
    assert!(!t.notices().iter().any(|n| n.contains("한 번 더")), "글을 지운 Ctrl+C는 나가기를 묻지 않는다");
    t.press("?");
    assert!(list_window(&t.h).is_some_and(|(title, _)| title.contains("키맵")), "빈 입력창의 ?는 키 목록: {:?}", list_window(&t.h));
    t.press("<Esc>");
    assert!(list_window(&t.h).is_none(), "Esc로 닫는다");
    assert!(t.press("<Esc>").is_empty(), "쉬는 턴의 Esc는 멈추기를 보내지 않는다");
    assert_eq!(t.key(shift_tab()), vec![Effect::PermissionModeNext], "Shift+Tab 다음 권한 모드 (Claude Code와 같다)");
    t.press("abc");
    assert_eq!(t.press("<CR>"), vec![Effect::Prompt("abc".into())], "Enter 보내기");
    t.st.input.clear();
    t.st.transcript.status.state = Some(SessionState::Running);
    assert_eq!(t.press("<Esc>"), vec![Effect::Cancel], "턴 중 Esc는 멈추기");
    assert_eq!(t.press("<C-c>"), vec![Effect::Cancel], "빈 입력창·턴 중 Ctrl+C도 멈추기");
    assert_eq!(t.st.key_names.get(&crate::keymap::Action::Cancel).map(String::as_str), Some("Esc"), "진행 줄의 멈추기 키 (Esc to stop)");
    t.st.transcript.status.state = Some(SessionState::Idle);
    assert!(t.press("<C-c>").is_empty() && t.notices().iter().any(|n| n.contains("Ctrl+C를 한 번 더 누르면 나간다")), "{:?}", t.notices());
    assert_eq!(t.press("<C-c>"), vec![Effect::Quit], "두 번이면 나간다");
    assert!(t.press("<C-d>").is_empty() && t.notices().iter().any(|n| n.contains("Ctrl+D를 한 번 더")), "{:?}", t.notices());
    assert_eq!(t.press("<C-d>"), vec![Effect::Quit]);
    t.press("xy");
    t.st.input.set_cursor(0);
    t.press("<C-d>");
    assert_eq!(t.st.input.text(), "y", "글이 있으면 Ctrl+D는 커서 글자 지우기");
}

/// Ctrl+O 대화 창 ↔ 입력창, 대화 창 j k·Esc, Ctrl+X 묶음(세션 고르기·나가기·조작 다시 고르기·로그인)
#[test]
fn ctrl_o_transcript_and_the_ctrl_x_group() {
    let mut t = normal(state());
    t.press("<C-o>");
    assert_eq!(t.st.focus, WinName::TRANSCRIPT, "Ctrl+O로 대화 창");
    t.press("<Esc>");
    assert_eq!(t.st.focus, WinName::INPUT, "대화 창 Esc는 입력창으로");
    t.press("<C-o>");
    t.press("<C-o>");
    assert_eq!(t.st.focus, WinName::INPUT, "Ctrl+O 다시면 입력창으로");
    t.press("<C-x>s");
    assert!(t.st.panels.borrow().win(WinName::intern("session_pick")).is_some(), "Ctrl+X s 세션 고르기 (pickers)");
    t.press("<Esc>");
    // (사용자 키인가는 App이 키를 받을 때 켠다: 이 틀은 켜지 않는다)
    assert!(matches!(t.press("<C-x>k").as_slice(), [Effect::SetupKeymapOpen(_)]), "Ctrl+X k 조작 다시 고르기");
    assert_eq!(t.press("<C-x>L"), vec![Effect::AgentLogin { agent: "claude".into() }], "Ctrl+X L 에이전트 CLI 로그인 (porchr login)");
    // Ctrl+X Q 에이전트 프로세스 닫기: 한글 상태에서도 ㅃ(Shift+ㅂ)라 ㅂ(q, window 닫기)과 갈린다 (Shift+ㅌ은 ㅌ이라 X는 탭 닫기 x가 됐다)
    assert_eq!(t.press("<C-x>Q"), vec![Effect::CloseAgent("s".into())], "Ctrl+X Q 에이전트 프로세스 닫기 (쉰다: 바로)");
    assert_eq!(t.press("<C-x>ㅃ"), vec![Effect::CloseAgent("s".into())], "한글 상태 Ctrl+X ㅃ = Ctrl+X Q");
    t.press("<C-x>E");
    assert!(t.notices().iter().any(|m| m.contains("아직 에이전트가 쓴 캔버스가 없다")), "Ctrl+X E 쓴 캔버스 열기: {:?}", t.notices());
    assert_eq!(t.press("<C-x><C-c>"), vec![Effect::Quit], "Ctrl+X Ctrl+C 나가기");
    t.press("<C-x>");
    t.press("z");
    assert_eq!(t.st.input.text(), "z", "묶음에 없는 키는 글자 그대로");
    t.press("<C-x>ㄴ");
    assert!(t.st.panels.borrow().win(WinName::intern("session_pick")).is_some(), "한글 상태 Ctrl+X ㄴ = Ctrl+X s");
    t.press("<Esc>");
    t.press("<C-x>ㅎ");
    assert_eq!(t.st.input.text(), "zㅎ", "묶음에 없으면 그 키는 혼자 다시 (입력창에서는 한글 그대로)");
}

/// 작업 과정(porchr#62)은 normal 조작에서도 같은 블록 키: 대화 창 ←(block.close)는 이미 접힌 블록이면 그 작업 과정을 한 줄로 접고, 그 줄의
/// Enter·→는 편다, Ctrl+E는 모든 작업 과정도 접고 편다, Ctrl+X t는 숨김
#[test]
fn normal_keys_fold_and_hide_work() {
    let mut st = state();
    let tool = serde_json::from_value::<porchr_proto::EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": "t1", "title": "읽기", "status": "completed"}})).unwrap();
    for (seq, b) in [
        porchr_proto::EventBody::UserMessageChunk(porchr_proto::ContentChunk::text("질문", Some("u1".into()))),
        tool,
        porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text("답 글", Some("m1".into()))),
        porchr_proto::EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false)),
    ]
    .into_iter()
    .enumerate()
    {
        st.apply_event(&crate::model::tests::raw(seq as u64 + 1, b));
    }
    let mut t = normal(st);
    let folded = |t: &T| t.st.transcript.work.folded(t.st.transcript.block_key(1));
    t.press("<C-o>");
    t.st.selected = 1;
    t.press("<Left>");
    assert!(folded(&t) && t.st.selected == 1, "←: 접힌 도구 블록이면 작업 과정을 접는다");
    let scr = t.frame();
    assert!(scr.contains("⋯ 작업 과정 · 도구 1"), "{scr}");
    t.press("<CR>");
    assert!(!folded(&t), "접힌 줄의 Enter는 편다");
    t.press("<Left>");
    t.press("<Right>");
    assert!(!folded(&t), "접힌 줄의 →도 편다");
    t.press("<C-e>");
    assert!(!folded(&t), "Ctrl+E 처음은 모두 펴기");
    t.press("<C-e>");
    assert!(folded(&t), "Ctrl+E 다시면 모든 블록과 작업 과정을 접는다");
    t.press("<C-x>t");
    assert!(t.st.hide_work, "Ctrl+X t 작업 과정 숨김");
    let scr = t.frame();
    assert!(!scr.contains("작업 과정 ·") && scr.contains("답 글"), "{scr}");
}

/// 트리(Ctrl+T)는 화면 플러그인의 normal 모양 키: 창 안 글자 키, 한글 자모도, q 닫기, Esc 입력창
#[test]
fn the_tree_has_normal_keys() {
    let mut t = normal(state());
    t.press("<C-t>");
    assert!(t.st.panels.borrow().win(WinName::TREE).is_some() && t.st.focus == WinName::TREE, "Ctrl+T 트리");
    t.press("ㅂ");
    assert!(t.st.panels.borrow().win(WinName::TREE).is_none(), "한글 상태 ㅂ = q 트리 닫기");
    t.press("<C-t>");
    t.press("<Esc>");
    assert_eq!(t.st.focus, WinName::INPUT, "트리 Esc는 입력창으로 (고르는 중이 아니면)");
    t.press("한글");
    assert_eq!(t.st.input.text(), "한글", "입력창에서는 한글 그대로");
    // 트리에서 Ctrl+C는 입력창으로 돌아가기만 (보이지 않는 쓰던 글을 지우지 않는다), Ctrl+D는 아무것도 (vim 습관으로 나가지 않게)
    // (붙어 있는 트리가 열린 채 다른 창에 있으면 Ctrl+T는 닫는다: 트리에 들어갈 때까지)
    for _ in 0..2 {
        if t.st.focus != WinName::TREE {
            t.press("<C-t>");
        }
    }
    assert_eq!(t.st.focus, WinName::TREE);
    assert!(t.press("<C-d><C-d>").is_empty() && t.st.panels.borrow().win(WinName::TREE).is_some(), "트리의 Ctrl+D 두 번은 나가지 않는다");
    t.press("<C-c>");
    assert_eq!((t.st.focus, t.st.input.text()), (WinName::INPUT, "한글"), "트리의 Ctrl+C는 입력창으로, 쓰던 글은 그대로");
}

/// Claude Code의 Ctrl+X Ctrl+K(백그라운드 에이전트 끄기)는 알리기만 (Ctrl+K가 혼자 다시 처리되어 줄 끝까지 지우지 않게)
#[test]
fn claude_codes_ctrl_x_ctrl_k_only_explains() {
    let mut t = normal(state());
    t.press("abc");
    t.st.input.set_cursor(1);
    t.press("<C-x><C-k>");
    assert_eq!(t.st.input.text(), "abc", "쓰던 글은 그대로");
    assert!(t.notices().iter().any(|n| n.contains("Ctrl+X Ctrl+K")), "{:?}", t.notices());
}

/// 처음 실행 창의 조작 고르기 쪽 (pickers setup.lua): 이름 차례·설명·고른 줄 없음, 숫자·Enter는 답(엔진이 다시 읽기), 적은 것이 이기면 알림
#[test]
fn setup_keymap_page_is_drawn_by_pickers() {
    use crate::discover::{KeymapChoice, KeymapFrom};
    let page = |forced: Option<KeymapFrom>, then_permission: bool| crate::setup::KeymapPage {
        choices: vec![
            KeymapChoice { name: "porchr-code.keymap".into(), style: "normal".into(), description: "Claude Code처럼: 모드 없이".into() },
            KeymapChoice { name: "porchr-nvim".into(), style: "nvim".into(), description: String::new() },
        ],
        answer: Some("porchr-code.keymap".into()),
        loaded: Some("porchr-code.keymap".into()),
        forced,
        then_permission,
    };
    let mut t = normal(state());
    t.ht = 34;
    t.st.setup_show_keymap(page(None, true), true, false);
    let scr = t.frame();
    assert!(t.st.setup_by_plugin(), "pickers가 맡아 다 보인다\n{scr}");
    assert!(scr.contains("┌ 처음 실행 · 조작 ") && scr.contains("porchr-ui를 어떤 조작으로 쓸까"), "{scr}");
    assert!(scr.contains("1. porchr-code.keymap (지금)  Claude Code처럼: 모드 없이") && scr.contains("2. porchr-nvim  (nvim)"), "{scr}");
    assert!(!scr.contains('❯'), "처음엔 고른 줄 없음\n{scr}");
    assert!(scr.contains("나중에 바꾸기: Ctrl+x k · porchr setup --keymap <이름> · 설정 파일 [ui] plugins") && scr.contains("↑↓·1~2 고르기"), "{scr}");
    // 켤 때의 조작 쪽 Esc는 이번만 건너뛴다: 권한 모드에 답하면 다음에 켤 때 조작은 묻지 않으니 "다음에 다시"가 아니다
    assert!(scr.contains("Esc 이번에는 건너뛰기 (porchr-code.keymap 그대로)") && !scr.contains("다음에 다시"), "{scr}");
    t.ht = 5;
    let small = t.frame();
    assert!(small.contains("창이 작아서") && small.contains("Esc 이번에는 건너뛰기"), "작아도 Esc가 하는 일은 같다\n{small}");
    t.ht = 34;
    t.frame();
    assert!(t.press("<CR>").is_empty() && t.st.setup.open, "고르지 않은 Enter");
    t.press("2");
    assert!(t.frame().contains("❯ 2. porchr-nvim"));
    assert_eq!(t.press("<CR>"), vec![Effect::SetupKeymapSet { name: "porchr-nvim".into(), chain: true }]);
    t.st.setup_show_keymap(page(None, true), true, false);
    t.frame();
    assert_eq!(t.press("<Esc>"), vec![Effect::SetupChain], "Esc는 기억하지 않고 권한 모드 쪽으로");
    t.st.setup_show_keymap(page(Some(KeymapFrom::Config), false), false, true);
    let scr = t.frame();
    assert!(scr.contains("설정 파일 [ui] plugins가 이긴다"), "적은 것이 이기면 알린다\n{scr}");
    assert!(scr.contains("Esc 바꾸지 않고 닫기"), "동작으로 연 조작 쪽은 지금 조작 그대로\n{scr}");
    // 읽은 조작 플러그인이 없으면 건너뛰기 글에 이름을 붙이지 않는다
    let mut p = page(None, true);
    p.loaded = None;
    t.st.setup_show_keymap(p, true, false);
    let scr = t.frame();
    assert!(scr.contains("Esc 이번에는 건너뛰기") && !scr.contains("건너뛰기 ("), "{scr}");
}

/// 시작 화면 (porchr-ui를 세션 없이 켰을 때): 화면 묶음 start 플러그인이 제목과 메뉴를 그린다 (이름 왼쪽, 키 오른쪽 열, 메뉴 차례), 입력창이
/// 없다. 조작 플러그인과 상관없이 같은 한 글자 키 (porchr-nvim·normal 조작): s는 되살리기, q는 나가기, n은 welcome(입력창, 그 뒤 글자는 입력)
#[test]
fn start_screen_has_the_same_keys_for_both_controls() {
    let start = || {
        let mut st = UiState::new(String::new(), "/w".into(), None);
        st.launch_cwd = Some("/w".into());
        st.tab = crate::splits::Tab::start();
        st.focus = WinName::START;
        st
    };
    for nvim in [true, false] {
        let mut t = if nvim { T::new(true, None, start()) } else { normal(start()) };
        let scr = t.frame();
        let title = scr.lines().position(|l| l.trim() == "porchr").unwrap_or_else(|| panic!("{scr}"));
        let lead = |l: &str| l.len() - l.trim_start().len();
        let menu = scr.lines().find(|l| l.contains("세션 찾기")).unwrap();
        assert!(lead(scr.lines().nth(title).unwrap()) > lead(menu) + 4, "제목은 메뉴 폭 가운데에: {scr}");
        let mut last = 0;
        let mut col = None;
        for (label, key) in [("세션 찾기", "f"), ("캔버스 찾기", "c"), ("Restore", "s"), ("최근 세션", "r"), ("새 세션", "n"), ("세션 글 찾기", "/"), ("세션 트리", "e"), ("나가기", "q")] {
            let (i, l) = scr.lines().enumerate().find(|(_, l)| l.contains(label) && l.trim_end().ends_with(key)).unwrap_or_else(|| panic!("{label} {key} (nvim {nvim})\n{scr}"));
            assert!(i > last, "메뉴 차례: {label}\n{scr}");
            last = i;
            let at = unicode_width::UnicodeWidthStr::width(l.trim_end());
            assert_eq!(*col.get_or_insert(at), at, "키는 한 열: {label}\n{scr}");
        }
        assert!(!scr.contains("┌ 입력"), "입력창이 없다 (nvim {nvim}): {scr}");
        if !nvim {
            // normal 조작: 시작 화면의 Ctrl+C·Ctrl+D는 두 번 누르면 나가기 (입력창으로 가지 않는다)
            assert!(t.press("<C-c>").is_empty());
            assert_eq!(t.press("<C-c>"), vec![Effect::Quit]);
            assert!(t.press("<C-d>").is_empty());
            assert_eq!(t.press("<C-d>"), vec![Effect::Quit]);
            assert_eq!(t.st.focus, WinName::START);
        }
        assert_eq!(t.press("s"), vec![Effect::RestoreSnapshot], "nvim {nvim}");
        assert_eq!(t.press("q"), vec![Effect::Quit], "nvim {nvim}");
        t.press("n");
        assert_eq!(t.st.focus, WinName::INPUT, "n: welcome의 입력창 (nvim {nvim})");
        let scr = t.frame();
        assert!(scr.contains("┌ 입력") && t.st.tab.welcome_win().is_some(), "{scr}");
        if !nvim {
            t.press("q");
            assert_eq!(t.st.input.text(), "q", "welcome 입력창에서 q는 글자");
        }
    }
}
