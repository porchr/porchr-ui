//! 답 고르기의 맡기·엔진이 지키는 것·최소판 시험 (로드맵 UP-6a, ask_api.rs, ADR-0039): 화면 플러그인이 이름이 permission인 Lua 창으로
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
    push(&mut st, porchr_proto::EventBody::PermissionResolved(PermissionResolved { request_id: id.clone(), decision: Decision::Allow, option_id: Some("allow".into()), by: "porchr-ui".into(), message: None, sent_message: None }));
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
