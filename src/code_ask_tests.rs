//! 화면 묶음 porchr-code의 답 고르기 플러그인 시험: 권한 요청·질문·계획 승인·흐름 문·잡아 둔 글의 답 창
//! (이름 permission의 Lua 창)과 그 키. 엔진이 지키는 것(보인 뒤 잠깐·글자 뒤 Enter)은 ask_claim_tests.rs. 옆 저장소 porchr-code
//! (`PORCHR_CODE_DIR`)를 찾기(discover.rs)대로 읽은 호스트로 본다. 답 창이 엔진에 있었을 때(ask.rs·view.rs)의 단위 시험을 옮겼다
use super::*;
use crate::view::tests::{flow_gate_request, push, state_with};
use porchr_proto::{ElicitationMode, ElicitationProperty, ElicitationRequest, ElicitationSchema, ElicitationValue, EnumOption, EventBody, MultiSelectProperty, NumberProperty, StringProperty, TitledMultiSelectItems};
use ratatui::layout::Rect;
use std::collections::BTreeMap;
use std::time::Duration;

fn host(nvim: bool) -> PluginHost {
    let code = crate::plugin::tests::code_dir();
    let missing = code.join("없는-설정.toml");
    let cli = if nvim { vec![crate::plugin::tests::nvim_dir()] } else { vec![] };
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: !nvim, cli: &cli, screen: Some(&code), config: &missing, plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다")
}

struct T {
    h: PluginHost,
    st: UiState,
}

impl T {
    fn new(nvim: bool, mut st: UiState) -> T {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        st.ask_settle = Duration::ZERO;
        let mut t = T { h: host(nvim), st };
        t.h.start(&mut t.st);
        t.frame();
        t
    }

    fn frame(&mut self) -> String {
        self.h.fire_ui(&mut self.st, Rect::new(0, 0, 100, 36));
        // 플러그인 오류는 알림으로 온다: 하나도 없어야 한다
        let errors: Vec<&str> = self.st.history.iter().filter(|n| n.level == crate::state::Level::Error).map(|n| n.msg.as_str()).collect();
        assert!(errors.is_empty(), "플러그인 오류: {errors:?}");
        crate::view::screen(&mut self.st, 100, 36)
    }

    fn key(&mut self, ev: KeyEvent) -> Vec<Effect> {
        let effects = match self.st.ask_key(&ev) {
            Some(e) => e,
            None => self.h.on_key(&ev, &mut self.st),
        };
        self.frame();
        effects
    }

    fn press(&mut self, keys: &str) -> Vec<Effect> {
        let mut out = vec![];
        for tok in crate::plugin::parse_keys(keys).unwrap() {
            let ev = match tok.as_str() {
                "<CR>" => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                "<Esc>" => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                "<Space>" | "<leader>" => KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
                "<Up>" => KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
                "<Down>" => KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
                "<Left>" => KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
                "<Right>" => KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
                "<End>" => KeyEvent::new(KeyCode::End, KeyModifiers::NONE),
                "<PageDown>" => KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE),
                "<BS>" => KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
                "<C-n>" => KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL),
                "<C-p>" => KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL),
                "<C-c>" => KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
                t if t.chars().count() == 1 => KeyEvent::new(KeyCode::Char(t.chars().next().unwrap()), KeyModifiers::NONE),
                t => panic!("모르는 키 {t}"),
            };
            out.extend(self.key(ev));
        }
        out
    }

    fn text(&mut self, s: &str) {
        for c in s.chars() {
            self.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
    }

    fn screen(&mut self) -> String {
        self.frame()
    }
}

fn respond(e: &[Effect]) -> Option<(String, Option<String>)> {
    match e {
        [Effect::RespondPermission { option_id, message, .. }] => Some((option_id.clone(), message.clone())),
        _ => None,
    }
}

/// 권한 요청: 플러그인 창이 맡아 그리고(최소판이 아니다), ↑↓·Ctrl+N/P·숫자·Enter, 4 = 거절하고 할 말 쓰기, Esc는 나가기(요청은 기다린다)
#[test]
fn permission_pane_keys_and_reject_with_message() {
    let mut t = T::new(false, state_with("permission", true));
    let scr = t.screen();
    assert_eq!(t.st.focus, WinName::PERMISSION);
    assert!(!t.st.ask_minimal(), "플러그인 창이 맡았다");
    assert!(scr.contains("┌ 권한 요청 ─") && scr.contains("❯ 1. 허용") && scr.contains("4. 거절하고 할 말 쓰기…"), "{scr}");
    assert!(scr.contains("쓸 내용: allowed"), "엔진 글 (도구 블록과 같은 자세히)\n{scr}");
    assert!(scr.contains("↑↓ 고르기 · 1~4 바로 답 · Enter 확정 · Esc 나가기 (요청은 기다린다)"), "{scr}");
    t.press("<Down><C-n><C-p>");
    assert!(t.screen().contains("❯ 2. 이번 세션"), "↓·Ctrl+N/P");
    assert_eq!(respond(&t.press("<CR>")).map(|r| r.0).as_deref(), Some("allow_session"));
    assert_eq!(respond(&t.press("3")).map(|r| r.0).as_deref(), Some("reject"), "숫자는 바로 답");
    t.press("9");
    assert!(t.screen().contains("9번 답은 없다"));
    t.press("4");
    let scr = t.screen();
    assert!(scr.contains("거절 이유 (에이전트에게 보여 준다) · Enter 보내기 · Esc 그만두기") && scr.contains("› "), "{scr}");
    t.text("다르게 해 1");
    assert!(t.screen().contains("› 다르게 해 1"), "글 받는 칸에는 숫자도 글로");
    assert_eq!(respond(&t.press("<CR>")), Some(("reject".into(), Some("다르게 해 1".into()))));
    t.press("<Esc>");
    assert_eq!(t.st.focus, WinName::INPUT, "Esc는 답 창에 오기 전 창으로");
    assert!(t.screen().contains("요청은 기다린다 (Tab 답 창으로)"), "나와도 요청은 기다린다");
    t.press("<Esc>");
}

/// 글자 키는 답이 아니다: 한글 상태 ㅛ+Enter는 받지 않고 알린다 (엔진이 막는다), 그다음 Enter는 받는다
#[test]
fn letters_guard_the_next_enter() {
    let mut t = T::new(false, state_with("permission", true));
    t.text("ㅛ");
    assert!(t.press("<CR>").is_empty());
    assert!(t.screen().contains("글자 키는 답이 아니다"), "{}", t.screen());
    assert_eq!(respond(&t.press("<CR>")).map(|r| r.0).as_deref(), Some("allow"));
}

/// 막 뜬 창은 잠깐 확정을 받지 않는다 (숫자는 그 줄로 옮기고 까닭을 보인다)
#[test]
fn just_shown_pane_takes_no_answer() {
    let mut t = T::new(false, state_with("permission", true));
    t.st.ask_settle = Duration::from_secs(60);
    t.st.ask_gate.borrow_mut().visible = None;
    t.frame();
    assert!(t.press("2").is_empty());
    let scr = t.screen();
    assert!(scr.contains("방금 뜬 창이라 확정을 받지 않았다") && scr.contains("❯ 2. 이번 세션"), "{scr}");
}

fn questions_request() -> ElicitationRequest {
    let opt = |v: &str, d: Option<&str>| EnumOption { value: v.into(), title: v.into(), description: d.map(String::from) };
    let other = Some(serde_json::json!({"porchr": {"allowOther": true}}));
    let mut props = BTreeMap::new();
    props.insert("q1".into(), ElicitationProperty::String(StringProperty { title: Some("색".into()), one_of: Some(vec![opt("빨강", Some("빨간색")), opt("파랑", None)]), meta: other.clone(), ..Default::default() }));
    props.insert("q2".into(), ElicitationProperty::Array(MultiSelectProperty { items: TitledMultiSelectItems { any_of: vec![opt("a", None), opt("b", None), opt("c", None)] }, meta: other, ..Default::default() }));
    props.insert("q3".into(), ElicitationProperty::Number(NumberProperty { minimum: Some(1.0), maximum: Some(5.0), ..Default::default() }));
    ElicitationRequest {
        request_id: "e1".into(),
        mode: ElicitationMode::Form,
        tool_call_id: None,
        message: "?".into(),
        requested_schema: ElicitationSchema { type_: Default::default(), title: None, description: None, properties: props, required: vec![] },
        meta: None,
    }
}

fn answers(e: &[Effect]) -> Option<(porchr_proto::ElicitationAction, BTreeMap<String, ElicitationValue>)> {
    match e {
        [Effect::RespondQuestion { action, content, .. }] => Some((*action, content.clone())),
        _ => None,
    }
}

/// 질문 창의 제목은 묻는 에이전트의 이름
#[test]
fn the_question_title_names_the_agent() {
    let mut st = state_with("multiturn", false);
    let mut me = crate::sessions::tests::info(&st.session_id, porchr_proto::SessionState::Running, 1, 1);
    me.agent = "codex".into();
    st.sessions.set_all(vec![me]);
    push(&mut st, EventBody::ElicitationRequest(questions_request()));
    let scr = T::new(false, st).screen();
    assert!(scr.contains("┌ Codex의 질문 ─") && !scr.contains("Claude의"), "{scr}");
}

/// 질문 여럿: 고르기·여러 개 체크(숫자·Space)·수 쓰기(범위 안내)·직접 쓰기·←→·건너뛰기, 마지막에 답을 한 번에
#[test]
fn questions_step_through_and_send_answers() {
    let mut st = state_with("multiturn", false);
    push(&mut st, EventBody::ElicitationRequest(questions_request()));
    let mut t = T::new(false, st);
    let scr = t.screen();
    assert!(scr.contains("┌ Claude의 질문 ─") && scr.contains("질문 1/3 · 색") && scr.contains("1. 빨강  빨간색") && scr.contains("3. 직접 쓰기…"), "{scr}");
    assert!(scr.contains("←→ 질문"), "{scr}");
    t.press("2");
    let scr = t.screen();
    assert!(scr.contains("질문 2/3") && scr.contains("여러 개 고를 수 있다") && scr.contains("[ ] "), "{scr}");
    t.press("1<Down><Down><Space>");
    assert!(t.screen().contains("[x] a") && t.screen().contains("[x] c"), "{}", t.screen());
    t.press("<CR>");
    let scr = t.screen();
    assert!(scr.contains("질문 3/3") && scr.contains("› ") && scr.contains("답 · Enter 보내기"), "수 질문은 바로 쓴다\n{scr}");
    t.text("9");
    t.press("<CR>");
    assert!(t.screen().contains("1~5 사이의 수다"), "{}", t.screen());
    t.press("<BS>");
    t.text("3");
    let (action, c) = answers(&t.press("<CR>")).expect("답");
    assert_eq!(action, porchr_proto::ElicitationAction::Accept);
    assert_eq!(c["q1"], ElicitationValue::String("파랑".into()));
    assert_eq!(c["q2"], ElicitationValue::StringArray(vec!["a".into(), "c".into()]));
    assert_eq!(c["q3"], ElicitationValue::Number(3.0));
}

/// 직접 쓰기, ←로 돌아가 바꾸기, 건너뛰기, Esc로 쓰기를 그만두고 답하지 않기
#[test]
fn other_back_skip_and_decline() {
    let mut st = state_with("multiturn", false);
    push(&mut st, EventBody::ElicitationRequest(questions_request()));
    let mut t = T::new(false, st);
    t.press("3");
    t.text("초록");
    t.press("<CR>");
    t.press("<Left>");
    assert!(t.screen().contains("질문 1/3"), "←로 돌아간다");
    t.press("<End><Up><CR>");
    assert!(t.screen().contains("질문 2/3"), "건너뛰기는 다음 질문");
    t.press("<Right>");
    t.press("<Esc>");
    let scr = t.screen();
    assert!(scr.contains("1. 수 쓰기…  1~5") && scr.contains("3. 답하지 않기  질문을 닫는다"), "Esc면 줄 고르기\n{scr}");
    let (action, c) = answers(&t.press("3")).expect("답하지 않기");
    assert_eq!(action, porchr_proto::ElicitationAction::Decline);
    assert!(c.is_empty());
}

/// 계획 승인: 계획 글은 엔진 Markdown, 높이가 모자라면 PgDn으로 넘기며 본다
#[test]
fn plan_pane_renders_markdown_and_scrolls() {
    let mut t = T::new(false, state_with("plan", true));
    let scr = t.screen();
    assert!(scr.contains("┌ 계획 승인 ─") && scr.contains("Claude가 계획을 승인받으려 한다") && scr.contains("PgUp/PgDn 계획"), "{scr}");
}

/// 흐름의 문: 보고 전부·보고 파일, "고쳐서 승인"은 $EDITOR로 보고 파일을 열고 닫으면 그 답
#[test]
fn flow_gate_edit_opens_the_report_file() {
    let mut st = state_with("multiturn", false);
    push(&mut st, EventBody::PermissionRequest(flow_gate_request("# 요청 파악 보고\n\n- 하나\n- 다섯째 줄")));
    let mut t = T::new(false, st);
    let scr = t.screen();
    assert!(scr.contains("┌ 흐름 넘기기") && scr.contains("다섯째 줄") && scr.contains("보고 파일: /tmp/f1/01-요청-파악.md"), "{scr}");
    assert!(scr.contains("2. 보고를 고쳐서 승인  $EDITOR로 보고 파일을 열고, 닫으면 승인"), "{scr}");
    let e = t.press("2");
    let want = Effect::RespondPermission { request_id: "porchr-flow-h1".into(), option_id: "edit".into(), message: None };
    assert_eq!(e, vec![Effect::EditFile { path: "/tmp/f1/01-요청-파악.md".into(), then: Some(Box::new(want)) }]);
}

/// porchr-nvim 조작: j k도 답 줄, 숫자는 숫자 접두가 아니라 바로 답, 여러 개 고르기가 아니면 Space는 leader
#[test]
fn nvim_j_k_digits_and_leader() {
    let mut t = T::new(true, state_with("permission", true));
    assert_eq!(t.st.focus, WinName::PERMISSION);
    t.press("j");
    assert!(t.screen().contains("❯ 2. 이번 세션"), "{}", t.screen());
    t.press("k");
    assert!(t.screen().contains("❯ 1. 허용"));
    t.press("ㅓ");
    assert!(t.screen().contains("❯ 2. 이번 세션"), "한글 상태 ㅓ도 j");
    assert_eq!(respond(&t.press("<CR>")).map(|r| r.0).as_deref(), Some("allow_session"), "묶인 글자 뒤 Enter는 받는다");
    assert_eq!(respond(&t.press("3")).map(|r| r.0).as_deref(), Some("reject"), "숫자 접두가 아니다");
    t.press("<Space>e");
    assert!(t.st.panels.borrow().win(WinName::TREE).is_some(), "Space는 leader (Space e 트리)");
}

/// Esc(엔진 동작 ask.leave)는 답 창에 오기 전 창으로: 곁 창(트리)을 지나 창 이동으로 들어왔으면 그 앞 창, 그 창이 없으면(숨은 Lua 창) 대화 창
#[test]
fn esc_returns_like_the_engine_pane() {
    let mut t = T::new(true, state_with("permission", true));
    t.press("<Esc>");
    assert_eq!(t.st.focus, WinName::INPUT);
    t.press("<Space>aa");
    assert_eq!(t.st.focus, WinName::PERMISSION);
    t.press("<Space>e");
    assert_eq!(t.st.focus, WinName::TREE, "트리로");
    t.key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::CONTROL));
    assert_eq!(t.st.focus, WinName::PERMISSION, "트리 오른쪽은 답 창");
    t.press("<Esc>");
    assert_eq!(t.st.focus, WinName::INPUT, "트리는 지나는 길이었다");
    // 돌아갈 창이 숨은 Lua 창이면 대화 창
    t.h.lua.load("local b = porchr.buf.create(); porchr.buf.set_lines(b, {'x'}); porchr.win.open(b, { name = 'side', float = { width = 10, height = 3 }, enter = true })").exec().unwrap();
    t.frame();
    assert_eq!(t.st.focus, WinName::intern("side"));
    t.st.prev_focus = WinName::intern("side");
    t.st.set_focus(WinName::PERMISSION);
    t.h.lua.load("porchr.win.hide('side', true)").exec().unwrap();
    t.frame();
    t.press("<Esc>");
    assert_eq!(t.st.focus, WinName::TRANSCRIPT, "숨은 창이면 대화 창 (입력창은 답 창이 떠 있는 동안 숨는다: usable)");
}

/// porchr-code ask 창이 맨 앞 요청을 맡지 않아 엔진 최소판이 그 위에 떴으면 j k는 최소판의 답 줄을 옮긴다 (가려진 플러그인 창이 아니라)
#[test]
fn nvim_j_k_move_the_minimal_picker_over_the_plugin_pane() {
    let mut t = T::new(true, state_with("permission", true));
    // 맡기를 다른 요청으로 바꾼다 (고장 난 플러그인 흉내): 최소판이 덮는다
    t.st.ask_gate.borrow_mut().claimed = Some("다른 요청".into());
    t.h.lua.load("porchr.on_ui('asks', function() end)").exec().unwrap();
    crate::view::screen(&mut t.st, 100, 36);
    if let Some(a) = t.st.ask.as_mut() {
        a.settle = Duration::ZERO;
    }
    assert!(t.st.ask_minimal_keys());
    t.key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
    assert_eq!(t.st.ask.as_ref().unwrap().cursor, 1, "j는 최소판의 답 줄");
}

/// 답 창에서 사용자 키로 연 세션 찾기 창(엔진 동작 search.sessions_word가 화면 플러그인의 search.sessions{text}를 부른다)은 포커스를 받는다:
/// 그 뒤 친 숫자는 찾는 말이지 권한 요청의 답이 아니다 (다음 고리에서 열려 포커스를 못 받았다)
#[test]
fn a_window_opened_by_the_users_key_takes_focus_from_the_answer_pane() {
    let mut t = T::new(true, state_with("permission", true));
    assert_eq!(t.st.focus, WinName::PERMISSION);
    t.press("<Space>sw");
    assert_eq!(t.st.focus.name(), "session_search", "사용자 키로 연 창은 답 창의 포커스도 가져간다");
    assert!(t.screen().contains("세션 찾기"), "{}", t.screen());
    assert_eq!(respond(&t.press("1")), None, "숫자는 찾는 말");
    assert!(t.screen().contains("찾기 › 1"), "{}", t.screen());
    t.press("<Esc>");
    assert!(!t.screen().contains("┌ 세션 찾기"), "Esc로 닫는다");
}

/// 사용자 키가 아닌 길(이벤트·타이머·다른 플러그인의 함수)로 연 고르기 창은 답 창의 포커스를 가져가지 못한다: 다음 고리에 그만둔다
/// (포커스 없는 modal 창이 떠 있으면 그 창에 친다고 본 키가 답 창으로 간다)
#[test]
fn a_picker_opened_without_the_users_key_gives_up() {
    let mut t = T::new(true, state_with("permission", true));
    t.h.lua.load(r#"porchr.action("search.sessions")"#).exec().unwrap();
    let _ = t.h.drain(&mut t.st);
    t.screen();
    assert_eq!(t.st.focus, WinName::PERMISSION, "답 창의 포커스는 그대로");
    std::thread::sleep(Duration::from_millis(3));
    let _ = t.h.fire_timers(&mut t.st);
    assert!(!t.screen().contains("┌ 세션 찾기"), "포커스를 받지 못한 고르기 창은 그만둔다: {}", t.screen());
    assert_eq!(respond(&t.press("1")).map(|r| r.0).as_deref(), Some("allow"), "답 창은 그대로 답을 받는다");
}
