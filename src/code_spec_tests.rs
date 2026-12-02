//! 화면 묶음 porchr-code의 모델·effort·권한 모드 창(`session.spec`, pickers spec.lua)과 머리줄의 spec 시험. 엔진이 읽어 주는 것·동작·
//! 입력창 `/model`·`/effort` 가로채기는 plugin.rs `spec_reads_action_and_slash_commands_open_the_window`. 옆 저장소 porchr-code·porchr-nvim을
//! 찾기대로 읽는다 (code_lists_tests.rs의 틀)
use super::code_lists_tests::T;
use super::*;
use crate::sessions::tests::info;
use porchr_proto::{AgentModel, AgentSpec, AppliedEffort, SessionState, ValueOrigin};

fn model(value: &str, name: &str, desc: &str, levels: &[&str]) -> AgentModel {
    AgentModel {
        value: value.into(),
        display_name: Some(name.into()),
        description: Some(desc.into()),
        resolved_model: Some(format!("claude-{value}-5-5")),
        supports_effort: Some(!levels.is_empty()),
        effort_levels: levels.iter().map(|l| l.to_string()).collect(),
    }
}

/// 쉬는 세션: 에이전트가 알린 모델 claude-opus-5-5 · effort high · 권한 default, 모델 셋 (haiku는 effort를 받지 않는다)
fn idle(spec: Option<AgentSpec>) -> UiState {
    let mut st = UiState::new("s".into(), "/w".into(), None);
    let mut me = info("s", SessionState::Idle, 1, 1);
    me.spec = spec;
    st.sessions.set_all(vec![me]);
    st.transcript.models = vec![
        model("default", "Default (recommended)", "Opus 5.5 · Best for everyday, complex tasks", &["low", "medium", "high", "xhigh", "max"]),
        model("sonnet", "Sonnet 5.5", "Everyday tasks", &["low", "medium", "high"]),
        model("haiku", "Haiku 5.5", "Fastest for quick answers", &[]),
    ];
    st.transcript.models[0].resolved_model = Some("claude-opus-5-5".into());
    let s = &mut st.transcript.status;
    s.state = Some(SessionState::Idle);
    s.model = Some("claude-opus-5-5".into());
    s.model_name = Some("Opus 5.5".into());
    s.effort = Some(AppliedEffort { level: Some("high".into()) });
    s.permission_mode = Some("default".into());
    st
}

fn arrow(t: &mut T, code: KeyCode) -> Vec<Effect> {
    t.key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn spec_set(e: &[Effect]) -> Option<(Option<String>, Option<String>, Option<String>, Option<u64>)> {
    e.iter().find_map(|x| match x {
        Effect::SpecSet { model, effort, permission_mode, cb, .. } => Some((model.clone(), effort.clone(), permission_mode.clone(), *cb)),
        _ => None,
    })
}

/// 입력창 `/model`로 연다: 지금 값 줄, 목록은 CLI가 알린 차례·설명, 처음 커서는 에이전트가 알린 모델, effort 줄은 커서 모델이 받는 것만
/// (지금 값이 [ ]), 받지 않는 모델은 그렇다고. 움직이지 않고 Enter면 보내지 않고 닫는다. ↓ → Tab Enter면 바꾼 칸만 보낸다
#[test]
fn slash_model_opens_the_window_and_sends_only_changed_fields() {
    let mut t = T::new(false, None, idle(None));
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model");
    let e = t.press("<CR>");
    assert!(!e.iter().any(|x| matches!(x, Effect::Prompt(_))), "에이전트에 보내지 않는다: {e:?}");
    let scr = t.frame();
    assert!(scr.contains("┌ 모델·effort "), "{scr}");
    assert!(scr.contains("지금  Opus 5.5 · effort high · 권한 default"), "{scr}");
    assert!(scr.contains("❯ Default (recommended)  Opus 5.5 · Best for everyday"), "처음 커서는 알린 모델의 줄: {scr}");
    assert!(scr.contains("  Haiku 5.5              Fastest for quick answers"), "이름 칸은 줄마다 같다: {scr}");
    assert!(scr.contains("effort  low · medium · [high] · xhigh · max"), "{scr}");
    assert!(scr.contains("↑↓ 모델 · ←→ effort · Tab 권한 · Enter 정하기 · Esc 닫기"), "{scr}");
    assert!(t.st.input.is_empty(), "쓴 명령은 지운다");
    assert!(spec_set(&t.press("<CR>")).is_none(), "바꾼 것이 없으면 보내지 않는다");
    assert!(!t.frame().contains("┌ 모델·effort "), "닫힌다");
    // 다시: haiku는 effort를 받지 않는다, sonnet으로 effort 한 칸 위(→), 권한 다음(Tab)
    t.run("session.spec");
    t.press("<Down><Down>");
    assert!(t.frame().contains("effort  이 모델은 effort를 받지 않는다"), "{}", t.frame());
    arrow(&mut t, KeyCode::Up);
    arrow(&mut t, KeyCode::Right);
    let scr = t.frame();
    assert!(scr.contains("effort  low · medium · [high]"), "sonnet의 상한 high에서 멈춘다: {scr}");
    arrow(&mut t, KeyCode::Left);
    assert!(t.frame().contains("effort  low · [medium] · high"), "{}", t.frame());
    t.press("<Tab>");
    assert!(t.frame().contains("권한  acceptEdits"), "{}", t.frame());
    let e = t.press("<CR>");
    let (m, f, p, cb) = spec_set(&e).expect("보낸다");
    assert_eq!((m.as_deref(), f.as_deref(), p.as_deref()), (Some("sonnet"), Some("medium"), Some("acceptEdits")));
    assert!(t.frame().contains("보내는 중…"), "답을 기다린다: {}", t.frame());
    // 코어가 거절: 창에 그 글
    let e = t.h.callback(cb.unwrap(), false, Some(serde_json::json!("모델·effort를 바꾸지 못했다: Unknown model")), &mut t.st);
    assert!(e.is_empty());
    let scr = t.frame();
    assert!(scr.contains("모델·effort를 바꾸지 못했다: Unknown model") && scr.contains("┌ 모델·effort "), "거절이면 창이 남는다: {scr}");
    let (_, _, _, cb) = spec_set(&t.press("<CR>")).expect("다시 보낸다");
    t.h.callback(cb.unwrap(), true, Some(serde_json::json!({ "spec": { "model": "sonnet" }, "delivery": "now" })), &mut t.st);
    assert!(!t.frame().contains("┌ 모델·effort "), "맞으면 닫힌다");
}

/// `/model 값`·`/effort 값`: 그 값을 골라 둔 채로 연다. 목록에 없는 이름은 입력한 값 줄. spec이 있으면 spec 줄(정한 곳, 턴 끝에 바뀜,
/// 받아들였지만 다름), 커서는 spec 모델
#[test]
fn slash_args_preselect_and_spec_line() {
    let spec = AgentSpec {
        model: Some("sonnet".into()),
        model_origin: Some(ValueOrigin::Session),
        effort: Some("max".into()),
        effort_origin: Some(ValueOrigin::Config),
        pending: true,
        effort_differs: true,
        ..Default::default()
    };
    let mut t = T::new(false, None, idle(Some(spec)));
    t.w = 130;
    t.st.focus = WinName::INPUT;
    t.st.input_set("/effort low");
    t.press("<CR>");
    let scr = t.frame();
    assert!(scr.contains("spec  Sonnet 5.5 (세션) · effort max (설정 파일) · 턴 끝에 바뀜 · 알린 값과 다름"), "{scr}");
    assert!(scr.contains("❯ Sonnet 5.5"), "커서는 spec 모델: {scr}");
    assert!(scr.contains("effort  [low] · medium · high"), "받은 effort: {scr}");
    let (m, f, p, cb) = spec_set(&t.press("<CR>")).expect("보낸다");
    assert_eq!((m, f.as_deref(), p), (None, Some("low"), None), "모델은 그대로라 effort만");
    t.h.callback(cb.unwrap(), true, Some(serde_json::json!({ "spec": { "effort": "low", "pending": true }, "delivery": "turn_end" })), &mut t.st);
    assert!(!t.frame().contains("┌ 모델·effort "), "턴 끝에 보내도 닫힌다");
    // 목록에 없는 이름: 입력한 값 줄에 커서
    t.st.sessions.list[0].spec = None;
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model claude-opus-4-8");
    t.press("<CR>");
    let scr = t.frame();
    assert!(scr.contains("❯ claude-opus-4-8 (입력한 값)"), "{scr}");
    let (m, f, _, cb) = spec_set(&t.press("<CR>")).expect("보낸다");
    assert_eq!((m.as_deref(), f), (Some("claude-opus-4-8"), None));
    t.h.callback(cb.unwrap(), true, Some(serde_json::json!({ "spec": { "model": "claude-opus-4-8" }, "delivery": "now" })), &mut t.st);
    // 받은 이름이 목록에 없지만 맞는 모델이 있으면: 입력한 값 줄은 맨 아래, 커서는 그 줄 (사용자가 그 이름을 적었다)
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model son");
    t.press("<CR>");
    let scr = t.frame();
    assert!(scr.contains("  Sonnet 5.5") && scr.contains("❯ son (입력한 값)"), "{scr}");
    assert!(scr.find("Sonnet 5.5").unwrap() < scr.find("son (입력한 값)").unwrap(), "입력한 값 줄은 맞는 모델 뒤: {scr}");
    t.press("<Esc>");
}

/// 거르는 글을 치고 Enter: 맞은 첫 모델로 간다 (친 글 조각이 모델 이름으로 가지 않게). 입력한 값 줄은 맨 아래에 남는다
#[test]
fn filter_then_enter_picks_the_first_matching_model() {
    let mut t = T::new(false, None, idle(None));
    t.w = 130;
    t.run("session.spec");
    t.press("son");
    let scr = t.frame();
    assert!(scr.contains("❯ Sonnet 5.5"), "커서는 맞은 첫 모델: {scr}");
    assert!(scr.contains("  son (입력한 값)"), "입력한 값 줄은 맨 아래: {scr}");
    let (m, _, _, cb) = spec_set(&t.press("<CR>")).expect("보낸다");
    assert_eq!(m.as_deref(), Some("sonnet"), "친 글(son)이 아니라 고른 모델");
    t.h.callback(cb.unwrap(), true, Some(serde_json::json!({ "spec": { "model": "sonnet" }, "delivery": "now" })), &mut t.st);
    assert!(!t.frame().contains("┌ 모델·effort "), "닫힌다");
    // 맞는 모델이 없으면 입력한 값 줄 하나
    t.run("session.spec");
    t.press("nosuch");
    let scr = t.frame();
    assert!(scr.contains("❯ nosuch (입력한 값)") && !scr.contains("Sonnet 5.5  "), "{scr}");
}

/// 머리줄: 받아들였지만 다르게 알린 칸은 spec 값을 옆에 (주의 색), 턴 끝에 바뀔 spec은 따로 한 조각. 정한 것이 없거나 같으면 그대로
#[test]
fn header_shows_spec_when_it_differs_or_waits_for_the_turn_end() {
    let header = |t: &mut T| t.frame().lines().find(|l| l.contains("[Opus 5.5]")).unwrap_or_default().to_string();
    let mut t = T::new(false, None, idle(Some(AgentSpec { model: Some("default".into()), effort: Some("high".into()), ..Default::default() })));
    t.w = 130;
    let h = header(&mut t);
    assert!(h.contains("[Opus 5.5] | w | eff high ") && !h.contains("spec"), "같으면 그대로: {h}");
    t.st.sessions.list[0].spec = Some(AgentSpec {
        model: Some("sonnet".into()),
        effort: Some("max".into()),
        model_differs: true,
        effort_differs: true,
        ..Default::default()
    });
    let h = header(&mut t);
    assert!(h.contains("[Opus 5.5] (spec Sonnet 5.5) | w | eff high (spec max)"), "{h}");
    t.st.sessions.list[0].spec = Some(AgentSpec { model: Some("haiku".into()), effort: Some("low".into()), pending: true, ..Default::default() });
    let h = header(&mut t);
    assert!(h.contains("eff high | 턴 끝에 → Haiku 5.5 · eff low"), "{h}");
}

/// porchr-nvim `<leader>bm`도 같은 창 (Esc로 닫는다)
#[test]
fn nvim_leader_bm_opens_the_window() {
    let mut t = T::new(true, None, idle(None));
    t.st.focus = WinName::TRANSCRIPT;
    t.press("<Esc>");
    t.press("<Space>bm");
    assert!(t.frame().contains("┌ 모델·effort "), "{}", t.frame());
    t.press("<Esc>");
    assert!(!t.frame().contains("┌ 모델·effort "), "{}", t.frame());
}
