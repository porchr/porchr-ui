//! 답 고르기의 맡기·엔진이 지키는 것·최소판 시험 (ask_api.rs): 화면 플러그인이 이름이 permission인 Lua 창으로
//! 맨 앞 요청을 맡아 보이면 그 창이 답 창이고, 아니면 엔진의 최소판이 뜬다. 답은 맡은 창에 지금 보이는 맨 앞 요청에만, 보인 뒤 잠깐은 받지
//! 않고, 창이 받지 않은 글자 키 바로 뒤의 Enter로 부른 답은 받지 않는다
use super::*;
use crate::view::tests::{push, state_with};
use ratatui::layout::Rect;

/// 시험 답 창 플러그인: 요청이 오면 permission 창에 맨 앞 요청 id를 보이고 (`mode`에 따라) 맡는다. Enter는 고른 답, x는 받지 않는 키
const PLUGIN: &str = r#"
  mode = "claim"
  last = {}
  local b = porchr.buf.create()
  porchr.win.open(b, { name = "permission", border = "single", title = " 시험 답 창 ", keys_first = true })
  porchr.win.hide("permission", true)
  porchr.on_ui("asks", function()
    local a = (porchr.asks() or {})[1]
    if not a then porchr.win.hide("permission", true) return end
    porchr.buf.set_lines(b, { "시험 답 창 " .. a.request_id .. " · " .. a.kind, "답 " .. #(a.options or {}) .. "개" })
    porchr.win.hide("permission", mode == "hide")
    if mode == "claim" or mode == "hide" then porchr.ask.claim(a.request_id) end
    if mode == "old" then porchr.ask.claim("옛-요청") end
  end)
  local function answer(id)
    local a = (porchr.asks() or {})[1]
    if not a then return end
    last.ok, last.why = porchr.ask.respond(a.request_id, { option_id = id })
  end
  porchr.keymap.set("normal", "<CR>", function() answer("allow") end, { win = "permission" })
  porchr.keymap.set("normal", "1", function() answer("allow") end, { win = "permission" })
  porchr.keymap.set("normal", "x", function() return false end, { win = "permission" })
"#;

fn host(mode: &str) -> (crate::plugin::tests::Loaded, UiState) {
    let mut l = crate::plugin::tests::plugin_src(&format!("{PLUGIN}\nmode = \"{mode}\"")).expect("읽기");
    let mut st = state_with("permission", true);
    st.ask_settle = std::time::Duration::ZERO;
    if let Some(a) = st.ask.as_mut() {
        a.settle = std::time::Duration::ZERO;
    }
    l.host.start(&mut st);
    (l, st)
}

fn frame(h: &mut PluginHost, st: &mut UiState) -> String {
    h.fire_ui(st, Rect::new(0, 0, 100, 30));
    crate::view::screen(st, 100, 30)
}

fn key(h: &mut PluginHost, st: &mut UiState, k: KeyEvent) -> Vec<Effect> {
    match st.ask_key(&k) {
        Some(e) => e,
        None => h.on_key(&k, st),
    }
}

fn ch(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}
fn enter() -> KeyEvent {
    KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
}

fn last(h: &PluginHost) -> (Option<bool>, Option<String>) {
    let ok: Option<bool> = h.lua.load("return last.ok").eval().unwrap();
    let why: Option<String> = h.lua.load("return last.why").eval().unwrap();
    (ok, why)
}

/// 맡아 보이는 플러그인 창이 답 창: 엔진 최소판은 없고 키는 그 창의 키맵이 받는다. 보이기 전에는 답을 받지 않는다
#[test]
fn a_claimed_visible_window_is_the_answer_pane() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    assert_eq!(st.focus, WinName::PERMISSION, "새 요청이 오면 엔진이 답 창으로 (입력창이 비어 있다)");
    assert!(st.ask_minimal(), "아직 그리지 않았으면 최소판");
    let scr = frame(h, &mut st);
    assert!(scr.contains("시험 답 창 ") && scr.contains("· permission"), "{scr}");
    assert!(!scr.contains("❯ 1. 허용"), "맡아 보이면 엔진 최소판은 없다\n{scr}");
    assert!(!st.ask_minimal());
    let e = key(h, &mut st, enter());
    assert!(matches!(e.as_slice(), [Effect::RespondPermission { option_id, .. }] if option_id == "allow"), "{e:?}");
}

/// 보이기 시작한 뒤 잠깐(SETTLE)은 답을 받지 않는다 (까닭을 돌려준다)
#[test]
fn just_shown_requests_are_not_answered() {
    let (mut l, mut st) = host("claim");
    st.ask_settle = std::time::Duration::from_secs(60);
    let h = &mut l.host;
    frame(h, &mut st);
    assert!(key(h, &mut st, ch('1')).is_empty());
    let (ok, why) = last(h);
    assert_eq!(ok, Some(false));
    assert!(why.unwrap_or_default().contains("방금 뜬"), "까닭");
}

/// 창이 받지 않은 글자 키 바로 뒤의 Enter로 부른 답은 받지 않는다 (한글 상태 ㅛ+Enter). 그다음 Enter·묶인 글자 키 뒤는 받는다
#[test]
fn enter_right_after_an_unbound_letter_is_not_an_answer() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    frame(h, &mut st);
    key(h, &mut st, ch('ㅛ'));
    assert!(key(h, &mut st, enter()).is_empty(), "글자 바로 뒤 Enter");
    let (ok, why) = last(h);
    assert_eq!(ok, Some(false));
    assert!(why.unwrap_or_default().contains("글자 키는 답이 아니다"));
    assert_eq!(key(h, &mut st, enter()).len(), 1, "그다음 Enter는 받는다");
    // 창이 받지 않은(false) 글자도 받지 않은 글자다
    key(h, &mut st, ch('x'));
    assert!(key(h, &mut st, enter()).is_empty(), "false를 돌려준 글자 키 뒤");
    // 숫자(창이 받는 키)는 글자 막기를 푼다
    key(h, &mut st, ch('ㅛ'));
    assert_eq!(key(h, &mut st, ch('1')).len(), 1, "숫자는 바로 답");
}

/// 맡지 않은 창·숨은 창·옛 요청을 맡은 창이면 엔진 최소판이 그 창 위에 뜨고 키도 엔진이 받는다. 플러그인의 답은 받지 않는다
#[test]
fn unclaimed_hidden_or_stale_windows_get_the_minimal_picker() {
    for mode in ["none", "hide", "old"] {
        let (mut l, mut st) = host(mode);
        let h = &mut l.host;
        let scr = frame(h, &mut st);
        assert!(scr.contains("❯ 1. 허용"), "{mode}: 엔진 최소판\n{scr}");
        assert!(!scr.contains("시험 답 창 "), "{mode}: 맡지 않은 창의 글은 덮는다\n{scr}");
        assert!(st.ask_minimal(), "{mode}");
        assert!(st.mouse_wins.last().is_some_and(|(n, _)| *n == WinName::PERMISSION), "{mode}: 마우스도 최소판이 맨 위");
        // 플러그인이 답하려 해도 받지 않는다 (지금 보이는 것은 최소판)
        h.lua.load("last = {}; last.ok, last.why = porchr.ask.respond((porchr.asks() or {})[1].request_id, { option_id = 'allow' })").exec().unwrap();
        assert_eq!(last(h).0, Some(false), "{mode}");
        let e = key(h, &mut st, ch('2'));
        assert!(matches!(e.as_slice(), [Effect::RespondPermission { option_id, .. }] if option_id == "allow_session"), "{mode}: 키는 최소판이 받는다 {e:?}");
    }
}

/// 지난 이벤트를 다시 받는 동안은 맡기를 따지지 않는다 (플러그인 창이 있으면 최소판을 띄우지 않는다). 플러그인 창이 아예 없으면 최소판 그대로
#[test]
fn replay_does_not_pop_the_minimal_picker_over_a_plugin() {
    let (mut l, mut st) = host("none");
    st.replay_seq = st.transcript.last_seq + 100;
    let scr = frame(&mut l.host, &mut st);
    assert!(!scr.contains("❯ 1. 허용"), "{scr}");
    let mut plain = state_with("permission", true);
    plain.replay_seq = plain.transcript.last_seq + 100;
    let scr = crate::view::screen(&mut plain, 100, 30);
    assert!(scr.contains("❯ 1. 허용"), "플러그인 창이 없으면 최소판\n{scr}");
}

/// 맡은 요청이 아닌 것(뒤에 기다리는 요청, 이미 답한 요청)에는 답할 수 없다
#[test]
fn only_the_front_request_shown_now_is_answered() {
    use porchr_proto::{PermissionResolved, Decision};
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    frame(h, &mut st);
    let id = st.transcript.pending[0].request_id().to_string();
    h.lua.load("last = {}; last.ok, last.why = porchr.ask.respond('다른-요청', { option_id = 'allow' })").exec().unwrap();
    assert_eq!(last(h).0, Some(false));
    push(&mut st, porchr_proto::EventBody::PermissionResolved(PermissionResolved { request_id: id.clone(), decision: Decision::Allow, option_id: Some("allow".into()), by: "porchr-ui".into(), message: None, sent_message: None , sent_after_turn: false}));
    frame(h, &mut st);
    h.lua.load(format!("last = {{}}; last.ok, last.why = porchr.ask.respond('{id}', {{ option_id = 'allow' }})")).exec().unwrap();
    assert_eq!(last(h).0, Some(false), "답한 요청");
    assert_ne!(st.focus, WinName::PERMISSION, "요청이 없으면 답 창에서 나온다");
}

/// `porchr.asks()`: 권한 요청의 엔진 글(제목·자세히)·답, 계획·흐름 문·잡아 둔 글의 종류
#[test]
fn asks_carry_the_engine_text_and_options() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    frame(h, &mut st);
    let v: String = h.lua.load("local a = porchr.asks()[1] return a.kind .. '|' .. a.title .. '|' .. a.detail .. '|' .. a.options[3].kind .. '|' .. a.options[2].name").eval().unwrap();
    assert!(v.starts_with("permission|Write target.txt|쓸 내용: allowed|reject_once|"), "{v}");
    let mut gate = state_with("multiturn", false);
    push(&mut gate, porchr_proto::EventBody::PermissionRequest(crate::view::tests::flow_gate_request("보고")));
    let a = crate::ask_api::asks(&gate);
    assert_eq!(a[0]["kind"], "flow_gate");
    assert_eq!(a[0]["report"], "보고");
    assert_eq!(a[0]["edit_option_id"], "edit");
}

/// 지난 이벤트를 다시 받는 동안: 그리지 않은 최소판은 키를 받지 않는다 (보이지 않는 요청에 답하지 않게), 맨 앞 요청이 아닌 요청을 맡은
/// 플러그인 창은 그리지 않는다 (세션을 바꾼 뒤 앞 세션의 요청이 이 세션의 답 창처럼 보이지 않게)
#[test]
fn replay_takes_no_answer_and_hides_a_stale_pane() {
    for mode in ["none", "old"] {
        let (mut l, mut st) = host(mode);
        st.replay_seq = st.transcript.last_seq + 100;
        let scr = frame(&mut l.host, &mut st);
        assert!(!scr.contains("❯ 1. 허용"), "{mode}: 다시 받는 동안 최소판을 띄우지 않는다\n{scr}");
        if mode == "old" {
            assert!(!scr.contains("시험 답 창 "), "옛 요청을 맡은 창은 그리지 않는다\n{scr}");
        }
        assert!(!st.ask_minimal_keys(), "{mode}");
        let e = key(&mut l.host, &mut st, ch('2'));
        assert!(!e.iter().any(|x| matches!(x, Effect::RespondPermission { .. })), "{mode}: 보이지 않는 요청에 답하지 않는다 {e:?}");
        // 다 받으면 최소판이 뜨고 키를 받는다
        st.replay_seq = 0;
        let scr = frame(&mut l.host, &mut st);
        assert!(scr.contains("❯ 1. 허용"), "{mode}\n{scr}");
        assert_eq!(key(&mut l.host, &mut st, ch('2')).len(), 1, "{mode}");
    }
}

/// 맡은 뒤 그리다 오류가 난 on_ui 함수의 맡기는 버린다: 옛 글이 남은 창이 새 요청을 맡지 않아 최소판이 뜬다
#[test]
fn a_claim_from_a_failing_handler_is_dropped() {
    let mut l = crate::plugin::tests::plugin_src(&format!("{PLUGIN}\nmode = \"none\"\nporchr.on_ui('asks', function() local a = (porchr.asks() or {{}})[1] if a then porchr.ask.claim(a.request_id) error('그리다 고장') end end)")).expect("읽기");
    let mut st = state_with("permission", true);
    st.ask_settle = std::time::Duration::ZERO;
    if let Some(a) = st.ask.as_mut() {
        a.settle = std::time::Duration::ZERO;
    }
    l.host.start(&mut st);
    let scr = frame(&mut l.host, &mut st);
    assert!(scr.contains("❯ 1. 허용"), "오류로 끝난 함수의 맡기는 없다: 최소판\n{scr}");
    assert!(st.ask_minimal_keys());
}

/// 글 칸이 없는 낮은 답 창은 보인 것이 아니다, 배치 함수가 답 창 자리를 놓지 않아도 최소판은 뜬다 (못 그리면 키를 받지 않는다)
#[test]
fn tiny_or_missing_slots() {
    let (mut l, mut st) = host("claim");
    for h in [6u16, 4, 2] {
        l.host.fire_ui(&mut st, Rect::new(0, 0, 100, h));
        let scr = crate::view::screen(&mut st, 100, h);
        assert!(st.ask_minimal(), "{h}줄: 테두리만 남은 플러그인 창은 맡아 보인 것이 아니다\n{scr}");
        // 최소판은 고른 답 줄이 보이게 넘기고, 그 줄이 보이면 키를 받고 아니면 받지 않는다
        assert_eq!(st.ask_minimal_keys(), scr.contains("❯ 1. 허용"), "{h}줄\n{scr}");
    }
    assert!(!st.ask_minimal_keys(), "2줄이면 최소판도 글 칸이 없다");
    assert!(key(&mut l.host, &mut st, enter()).is_empty(), "확정 키는 삼킨다");
    assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("보이지 못해")), "까닭을 알린다 {:?}", st.notice);
    // 배치에 답 창 자리가 없다 (플러그인 창도 없다)
    let mut l2 = crate::plugin::tests::plugin_src("porchr.layout.set(function() return { dir = 'col', { win = 'transcript' }, { win = 'input', size = 3 } } end)").expect("읽기");
    let mut st = state_with("permission", true);
    if let Some(a) = st.ask.as_mut() {
        a.settle = std::time::Duration::ZERO;
    }
    l2.host.start(&mut st);
    let scr = frame(&mut l2.host, &mut st);
    assert!(scr.contains("❯ 1. 허용"), "자리가 없으면 띄운다\n{scr}");
    assert_eq!(key(&mut l2.host, &mut st, enter()).len(), 1, "그린 최소판은 키를 받는다");
}

/// 배치 함수가 입력창·답 창 자리를 고정 크기로 놓아도 글을 그린다 (porchr-ui#24: 원하는 크기를 묻지 않으면 세지 않아 자리만 있었다)
#[test]
fn fixed_size_input_and_answer_slots_draw_text() {
    let src = "porchr.layout.set(function() return { dir = 'col', { win = 'transcript', grow = 1 }, { win = 'permission', size = 8 }, { win = 'input', size = 3 } } end)";
    // 입력창: 친 글이 보인다
    let mut l = crate::plugin::tests::plugin_src(src).expect("읽기");
    let mut st = UiState::new("s".into(), "/".into(), None);
    l.host.start(&mut st);
    st.input.set_text("고정 크기 입력창 글");
    let scr = frame(&mut l.host, &mut st);
    let rows: Vec<&str> = scr.lines().collect();
    let at = rows.iter().position(|r| r.contains("고정 크기 입력창 글"));
    assert!(at.is_some_and(|y| y >= 27), "입력창 자리(맨 아래 3줄)에 글\n{scr}");
    // 최소판 답 창: 떠서 그리지 않고 그 자리(입력창 위 8줄)에
    let mut l = crate::plugin::tests::plugin_src(src).expect("읽기");
    let mut st = state_with("permission", true);
    if let Some(a) = st.ask.as_mut() {
        a.settle = std::time::Duration::ZERO;
    }
    l.host.start(&mut st);
    let scr = frame(&mut l.host, &mut st);
    let rows: Vec<&str> = scr.lines().collect();
    let at = rows.iter().position(|r| r.contains("❯ 1. 허용"));
    assert!(at.is_some_and(|y| (19..27).contains(&y)), "답 창 자리에 최소판\n{scr}");
    assert!(st.ask_minimal_keys(), "그 자리에 그린 최소판은 키를 받는다");
}

/// 답은 사용자가 누른 키·마우스를 처리하는 동안에만: 고리·타이머 안의 답은 받지 않는다
#[test]
fn answers_only_from_user_input() {
    let (mut l, mut st) = host("claim");
    frame(&mut l.host, &mut st);
    l.host.lua.load("porchr.on_ui('win', function() local a = (porchr.asks() or {})[1] if a then last.ok, last.why = porchr.ask.respond(a.request_id, { option_id = 'allow' }) end end)").exec().unwrap();
    let e = l.host.fire_ui(&mut st, Rect::new(0, 0, 90, 30));
    assert!(!e.iter().any(|x| matches!(x, Effect::RespondPermission { .. })), "{e:?}");
    let (ok, why) = last(&l.host);
    assert_eq!(ok, Some(false));
    assert!(why.unwrap_or_default().contains("사용자가 누른"));
}

/// 보이기 시작한 뒤 잠깐 안에 무슨 키든 왔으면 그 뒤 첫 확정은 한 번 받지 않는다 (모르고 친 j 뒤 Enter). 플러그인 창과 최소판 둘 다
#[test]
fn keys_right_after_it_shows_block_the_next_confirm_once() {
    let (mut l, mut st) = host("claim");
    st.ask_settle = std::time::Duration::from_millis(150);
    frame(&mut l.host, &mut st);
    key(&mut l.host, &mut st, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(key(&mut l.host, &mut st, enter()).is_empty(), "잠깐 안에 친 키 뒤 첫 Enter");
    assert_eq!(key(&mut l.host, &mut st, enter()).len(), 1, "그다음 Enter는 받는다");
    // 최소판
    let (mut l, mut st) = host("none");
    if let Some(a) = st.ask.as_mut() {
        a.settle = std::time::Duration::from_millis(150);
    }
    frame(&mut l.host, &mut st);
    if let Some(a) = st.ask.as_mut() {
        a.shown_at = std::time::Instant::now();
    }
    key(&mut l.host, &mut st, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(key(&mut l.host, &mut st, enter()).is_empty(), "최소판도");
    assert_eq!(key(&mut l.host, &mut st, enter()).len(), 1);
}

/// 엔진 동작 permission.allow·deny(답 창을 거치지 않는 답)도 답 창에 보인 지 잠깐이 지난 맨 앞 요청에만, 세션을 바꾸면 답 창 포커스는 가져가지 않는다
#[test]
fn direct_permission_actions_and_session_switch() {
    let (mut l, mut st) = host("claim");
    st.ask_gate.borrow_mut().user = true;
    assert_eq!(st.handle(crate::keymap::Action::PermissionAllow), None, "그리기 전 (보이지 않았다)");
    frame(&mut l.host, &mut st);
    st.ask_gate.borrow_mut().user = false;
    assert_eq!(st.handle(crate::keymap::Action::PermissionAllow), None, "사용자 키·마우스가 아니면 (타이머·고리 안)");
    st.ask_gate.borrow_mut().user = true;
    assert!(matches!(st.handle(crate::keymap::Action::PermissionAllow), Some(Effect::RespondPermission { .. })), "사용자 키로");
    let other = crate::sessions::tests::info("other", porchr_proto::SessionState::Idle, 2, 2);
    let mut next = st.for_session(&other);
    l.host.start(&mut next);
    assert_ne!(next.focus, WinName::PERMISSION, "답 창 포커스는 세션을 넘어가지 않는다");
}

/// 최소판은 고른 줄이 창 밖으로 가면 그 줄이 보이게 넘긴다: 낮은 창에서도 끝 줄까지 옮겨 답할 수 있다 (넘기지 않으면 키를 받지 않아 막혔다)
#[test]
fn the_minimal_picker_scrolls_to_the_selected_row() {
    let mut st = state_with("permission", true);
    if let Some(a) = st.ask.as_mut() {
        a.settle = std::time::Duration::ZERO;
    }
    for _ in 0..3 {
        crate::view::screen(&mut st, 100, 9);
        st.ask_key(&KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    let scr = crate::view::screen(&mut st, 100, 9);
    assert!(scr.contains("❯ 4. 거절하고 할 말 쓰기"), "끝 줄이 보이게 넘긴다\n{scr}");
    assert!(st.ask_minimal_keys());
    st.ask_key(&KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    let scr = crate::view::screen(&mut st, 100, 9);
    assert!(scr.contains("❯ 3. 거절"), "{scr}");
    let e = st.ask_key(&enter()).unwrap_or_default();
    assert!(matches!(e.as_slice(), [Effect::RespondPermission { option_id, .. }] if option_id == "reject"), "{e:?}");
}

/// 0.3초 안의 키 막기는 그 요청 것: 다른 요청이 보이기 시작하면 풀린다 (보이는 것이 없을 때 친 키는 다음에 보이는 요청을 지킨다)
#[test]
fn early_keys_belong_to_the_request_they_were_typed_on() {
    let mut g = crate::ask_api::Gate::default();
    g.settle = std::time::Duration::from_secs(60);
    g.note_visible(Some("a"));
    g.key_begin(false);
    g.key_end(false);
    assert!(g.early.is_some());
    g.note_visible(None);
    g.note_visible(Some("b"));
    assert!(g.early.is_none(), "a를 보며 친 키는 b를 막지 않는다");
    g.note_visible(None);
    g.key_begin(false);
    g.key_end(false);
    g.note_visible(Some("c"));
    assert!(g.early.is_some(), "아무것도 보이지 않을 때 친 키는 다음 요청을 지킨다");
}
