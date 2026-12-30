//! 화면 묶음 porchr-code의 모델·effort·권한 모드 창(`session.spec`, pickers spec.lua)과 머리줄의 spec 시험. 엔진이 읽어 주는 것·동작·
//! 입력창 `/model`·`/effort` 가로채기는 plugin.rs `spec_reads_action_and_slash_commands_open_the_window`. 옆 저장소 porchr-code·porchr-nvim을
//! 찾기대로 읽는다 (code_lists_tests.rs의 틀)
use super::code_lists_tests::T;
use super::*;
use crate::sessions::tests::info;
use porchr_proto::{AgentModel, AgentSpec, AppliedEffort, SessionState, ValueOrigin};
use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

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

/// 쉬는 세션: 에이전트가 알린 모델 claude-opus-5-5 · effort high · 권한 default, 별칭 셋 (haiku는 effort를 받지 않는다)과 판 둘
/// (값이 곧 모델 id)
fn idle(spec: Option<AgentSpec>) -> UiState {
    let mut st = UiState::new("s".into(), "/w".into(), None);
    let mut me = info("s", SessionState::Idle, 1, 1);
    me.spec = spec;
    st.sessions.set_all(vec![me]);
    let pin = |value: &str, name: &str| AgentModel { resolved_model: Some(value.into()), ..model(value, name, "Older version", &["low", "medium", "high", "max"]) };
    st.transcript.models = vec![
        model("default", "Default (recommended)", "Opus 5.5 · Best for everyday, complex tasks", &["low", "medium", "high", "xhigh", "max"]),
        model("sonnet", "Sonnet 5.5", "Everyday tasks", &["low", "medium", "high"]),
        model("haiku", "Haiku 5.5", "Fastest for quick answers", &[]),
        pin("claude-opus-4-8", "Opus 4.8"),
        pin("claude-sonnet-4-6", "Sonnet 4.6"),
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

/// 입력창 `/model`로 연다 (조작 플러그인 없음: 치면 거른다): 지금 값·spec 줄은 없다 (머리줄이 보인다). 에이전트 이름 머리 줄 아래 별칭,
/// 판은 감추고 수만, 처음 커서는 에이전트가 알린 모델, effort 줄은 커서 모델이 받는 것만 (지금 값이 [ ]), 받지 않는 모델은 그렇다고,
/// 권한 줄은 머리줄과 같은 글리프·이름 (default는 manual). 움직이지 않고 Enter면 보내지 않고 닫는다. ↓ → Tab Enter면 바꾼 칸만 보낸다
#[test]
fn slash_model_opens_the_window_and_sends_only_changed_fields() {
    let mut t = T::new(false, None, idle(None));
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model", None);
    let e = t.press("<CR>");
    assert!(!e.iter().any(|x| matches!(x, Effect::Prompt(_))), "에이전트에 보내지 않는다: {e:?}");
    let scr = t.frame();
    assert!(scr.contains("┌ 모델·effort "), "{scr}");
    assert!(scr.contains("거르기 › "), "조작 플러그인이 없으면 거르기 줄이 있다: {scr}");
    assert!(!scr.contains("지금  ") && !scr.contains("spec  "), "지금 값·spec 줄은 없다: {scr}");
    assert!(scr.contains("│ Claude "), "에이전트 이름 머리 줄: {scr}");
    assert!(scr.contains("❯ Default (recommended)  Opus 5.5 · Best for everyday"), "처음 커서는 알린 모델의 줄: {scr}");
    assert!(scr.contains("  Haiku 5.5              Fastest for quick answers"), "이름 칸은 줄마다 같다: {scr}");
    assert!(!scr.contains("Opus 4.8") && scr.contains("+ 판 2개 더 (글자로 찾기)"), "판은 감추고 수만: {scr}");
    assert!(scr.find("Claude").unwrap() < scr.find("Default (recommended)").unwrap(), "머리 줄이 위: {scr}");
    assert!(scr.contains("effort  low · medium · [high] · xhigh · max"), "{scr}");
    assert!(scr.contains("권한    ⏸ manual"), "권한은 머리줄과 같은 글리프·이름 (default는 manual): {scr}");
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
    assert!(t.frame().contains("권한    ⏸ manual → ⏵⏵ acceptEdits"), "바꾸면 처음 모드 → 고른 모드: {}", t.frame());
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

/// `/model 값`·`/effort 값`: 그 값을 골라 둔 채로 연다. 커서는 spec 모델. 목록에 없는 이름은 입력한 값 줄. spec·받은 값이 판이면
/// 감춰도 그 줄은 보인다. 거르는 글은 판까지 거른다
#[test]
fn slash_args_preselect_and_version_rows() {
    let spec = AgentSpec { model: Some("sonnet".into()), model_origin: Some(ValueOrigin::Session), effort: Some("max".into()), ..Default::default() };
    let mut t = T::new(false, None, idle(Some(spec)));
    t.w = 130;
    t.st.focus = WinName::INPUT;
    t.st.input_set("/effort low", None);
    t.press("<CR>");
    let scr = t.frame();
    assert!(scr.contains("❯ Sonnet 5.5"), "커서는 spec 모델: {scr}");
    assert!(scr.contains("effort  [low] · medium · high"), "받은 effort: {scr}");
    let (m, f, p, cb) = spec_set(&t.press("<CR>")).expect("보낸다");
    assert_eq!((m, f.as_deref(), p), (None, Some("low"), None), "모델은 그대로라 effort만");
    t.h.callback(cb.unwrap(), true, Some(serde_json::json!({ "spec": { "effort": "low", "pending": true }, "delivery": "turn_end" })), &mut t.st);
    assert!(!t.frame().contains("┌ 모델·effort "), "턴 끝에 보내도 닫힌다");
    // 판 값을 받으면: 감춰도 그 줄은 보이고 커서
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model claude-opus-4-8", None);
    t.press("<CR>");
    let scr = t.frame();
    assert!(scr.contains("❯ Opus 4.8") && !scr.contains("Sonnet 4.6") && scr.contains("+ 판 1개 더"), "받은 판만 보인다: {scr}");
    assert!(scr.find("Haiku 5.5").unwrap() < scr.find("Opus 4.8").unwrap(), "판은 별칭 뒤: {scr}");
    t.press("<Esc>");
    // spec이 판이면 그 줄은 늘 보인다
    t.st.sessions.list[0].spec = Some(AgentSpec { model: Some("claude-sonnet-4-6".into()), ..Default::default() });
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("❯ Sonnet 4.6") && !scr.contains("Opus 4.8"), "spec 판: {scr}");
    // 거르는 글은 판까지
    t.press("opus");
    let scr = t.frame();
    assert!(scr.contains("Opus 4.8") && !scr.contains("+ 판 "), "거르면 판도: {scr}");
    t.press("<Esc>");
    // 목록에 없는 이름: 입력한 값 줄에 커서
    t.st.sessions.list[0].spec = None;
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model claude-opus-9", None);
    t.press("<CR>");
    let scr = t.frame();
    assert!(scr.contains("❯ claude-opus-9 (입력한 값)"), "{scr}");
    let (m, f, _, cb) = spec_set(&t.press("<CR>")).expect("보낸다");
    assert_eq!((m.as_deref(), f), (Some("claude-opus-9"), None));
    t.h.callback(cb.unwrap(), true, Some(serde_json::json!({ "spec": { "model": "claude-opus-9" }, "delivery": "now" })), &mut t.st);
    // 받은 이름이 목록에 없지만 맞는 모델이 있으면: 입력한 값 줄은 맨 아래, 커서는 그 줄 (사용자가 그 이름을 적었다)
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model son", None);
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

/// 머리줄의 모델·effort는 porchr의 spec 값, 정한 것이 없는 칸만 에이전트가 알린 값. 받아들였지만 다르게 알린 칸은 경고 표시와 알린 값,
/// 턴 끝에 바뀔 spec은 그렇다고. spec 모델로 돌고 있으면 그 CLI가 알린 표시 이름 (별칭 default도 지금 모델 이름)
#[test]
fn header_shows_the_spec_and_warns_when_the_agent_reports_otherwise() {
    let header = |t: &mut T| t.frame().lines().find(|l| l.contains(" | w ")).unwrap_or_default().to_string();
    let mut t = T::new(false, None, idle(Some(AgentSpec { model: Some("default".into()), effort: Some("high".into()), ..Default::default() })));
    t.w = 130;
    let h = header(&mut t);
    assert!(h.contains("[Opus 5.5] | w | eff high ") && !h.contains("⚠"), "같으면 알린 이름: {h}");
    t.st.sessions.list[0].spec = Some(AgentSpec {
        model: Some("sonnet".into()),
        effort: Some("max".into()),
        model_differs: true,
        effort_differs: true,
        ..Default::default()
    });
    let h = header(&mut t);
    assert!(h.contains("[Sonnet 5.5] ⚠ 알린 값 Opus 5.5 | w | eff max ⚠ 알린 값 high"), "{h}");
    t.st.sessions.list[0].spec = Some(AgentSpec { model: Some("haiku".into()), effort: Some("low".into()), pending: true, ..Default::default() });
    let h = header(&mut t);
    assert!(h.contains("[Haiku 5.5] | w | eff low | 턴 끝에 바뀜"), "턴 끝에 보낼 spec: {h}");
    // 정한 effort가 없으면 알린 값
    t.st.sessions.list[0].spec = Some(AgentSpec { model: Some("sonnet".into()), pending: true, ..Default::default() });
    let h = header(&mut t);
    assert!(h.contains("[Sonnet 5.5] | w | eff high | 턴 끝에 바뀜"), "{h}");
    // claude가 떠 있지 않을 때 바꿨다 (다음에 띄울 때 간다: 턴 끝 표시도 다름 표시도 없다): 알린 값은 지난 프로세스 것이라 spec 값
    t.st.sessions.list[0].spec = Some(AgentSpec { model: Some("sonnet".into()), ..Default::default() });
    let h = header(&mut t);
    assert!(h.contains("[Sonnet 5.5] | w | eff high") && !h.contains("Opus") && !h.contains("⚠"), "에이전트가 아직 spec 모델로 돌지 않는다: {h}");
    // effort만 턴 끝을 기다린다: 모델은 spec 모델로 돌고 있으니 알린 이름 그대로
    t.st.sessions.list[0].spec = Some(AgentSpec { model: Some("default".into()), effort: Some("low".into()), pending: true, ..Default::default() });
    let h = header(&mut t);
    assert!(h.contains("[Opus 5.5] | w | eff low | 턴 끝에 바뀜"), "{h}");
    // 알린 모델 id 끝의 [1m] 꼬리는 떼고 맞댄다
    t.st.transcript.status.model = Some("claude-opus-5-5[1m]".into());
    t.st.sessions.list[0].spec = Some(AgentSpec { model: Some("default".into()), ..Default::default() });
    let h = header(&mut t);
    assert!(h.contains("[Opus 5.5] | w"), "{h}");
    // effort를 받지 않는다고 알렸다 (알린 effort 없음): 경고와 없음
    t.st.transcript.status.effort = None;
    t.st.sessions.list[0].spec = Some(AgentSpec { model: Some("default".into()), effort: Some("high".into()), effort_differs: true, ..Default::default() });
    let h = header(&mut t);
    assert!(h.contains("eff high ⚠ 알린 값 없음"), "{h}");
}

/// 대화 전 (에이전트를 띄우기 전): 머리줄은 띄울 때 넘길 spec(설정 파일 값)과 처음 띄울 때 넘길 권한 모드
#[test]
fn header_shows_the_launch_spec_before_the_agent_starts() {
    let mut st = idle(Some(AgentSpec { model: Some("sonnet".into()), model_origin: Some(ValueOrigin::Config), effort: Some("medium".into()), effort_origin: Some(ValueOrigin::Config), ..Default::default() }));
    st.transcript.status = Default::default();
    st.sessions.list[0].permission_mode = None;
    st.sessions.list[0].launch_permission_mode = Some(porchr_proto::EffectiveMode { mode: "auto".into(), origin: ValueOrigin::Setup });
    let mut t = T::new(false, None, st);
    t.w = 130;
    let h = t.frame().lines().find(|l| l.contains(" | w ")).unwrap_or_default().to_string();
    assert!(h.contains("[Sonnet 5.5] | w | eff medium"), "띄우기 전에도 spec: {h}");
    assert!(h.contains("⏵⏵ auto"), "처음 띄울 때 넘길 권한 모드: {h}");
}

/// porchr-nvim `<leader>bm`: 거르기 줄 없이 연다. j k 모델, h l effort (한글 상태의 ㅓ ㅏ ㅗ ㅣ도), H 판, gg G, Ctrl+F 거르기 줄 켜고
/// 끄기 (끄면 거르는 글을 지운다, 켠 동안 글자는 거르는 글), q 닫기. 권한 manual을 고르면 manual을 보낸다
#[test]
fn nvim_leader_bm_moves_with_vim_keys_and_toggles_the_filter() {
    let mut t = T::new(true, None, idle(None));
    t.w = 130;
    t.st.transcript.status.permission_mode = Some("plan".into());
    t.st.focus = WinName::TRANSCRIPT;
    t.press("<Esc>");
    t.press("<Space>bm");
    let scr = t.frame();
    assert!(scr.contains("┌ 모델·effort "), "{scr}");
    assert!(!scr.contains("거르기 › "), "거르기 줄 없이 연다: {scr}");
    assert!(scr.contains("+ 판 2개 더 (H)"), "{scr}");
    assert!(scr.contains("j k 모델 · h l effort · Tab 권한 · H 판 · Ctrl+F 거르기 · Enter 정하기 · q 닫기"), "{scr}");
    assert!(scr.contains("❯ Default (recommended)"), "{scr}");
    t.press("j");
    assert!(t.frame().contains("❯ Sonnet 5.5"), "j 아래: {}", t.frame());
    t.press("ㅓ");
    assert!(t.frame().contains("❯ Haiku 5.5"), "한글 상태 ㅓ도 아래: {}", t.frame());
    t.press("k");
    t.press("h");
    assert!(t.frame().contains("effort  low · [medium] · high"), "h effort 아래: {}", t.frame());
    t.press("ㅣ");
    assert!(t.frame().contains("effort  low · medium · [high]"), "ㅣ effort 위: {}", t.frame());
    t.press("H");
    let scr = t.frame();
    assert!(scr.contains("│   판 ") && scr.contains("Opus 4.8") && scr.contains("Sonnet 4.6") && !scr.contains("+ 판 "), "H 판: {scr}");
    assert!(scr.contains("❯ Sonnet 5.5"), "커서는 그대로: {scr}");
    t.press("G");
    assert!(t.frame().contains("❯ Sonnet 4.6"), "G 맨 아래: {}", t.frame());
    t.press("H");
    let scr = t.frame();
    assert!(!scr.contains("Sonnet 4.6") && scr.contains("❯ Haiku 5.5"), "감추면 가까운 줄로: {scr}");
    t.press("gg");
    assert!(t.frame().contains("❯ Default (recommended)"), "gg 맨 위: {}", t.frame());
    // Ctrl+F: 거르기 줄, 글자는 거르는 글 (판까지). 그동안 H는 글자라 감춘 수 줄은 글자로 찾으라고
    t.press("<C-f>");
    assert!(t.frame().contains("거르기 › "), "{}", t.frame());
    assert!(t.frame().contains("+ 판 2개 더 (글자로 찾기)"), "{}", t.frame());
    assert!(t.frame().contains("↑↓ 모델 · ←→ effort · Tab 권한 · Ctrl+F 거르기 끄기 · Enter 정하기 · Esc 닫기"), "{}", t.frame());
    t.press("opus 4");
    let scr = t.frame();
    assert!(scr.contains("거르기 › opus 4") && scr.contains("❯ Opus 4.8") && !scr.contains("Sonnet 5.5"), "j·k·h·l도 글자: {scr}");
    t.press("<C-f>");
    let scr = t.frame();
    assert!(!scr.contains("거르기 › ") && scr.contains("Sonnet 5.5") && scr.contains("❯ Opus 4.8"), "끄면 거르는 글을 지우고 커서는 같은 모델: {scr}");
    t.press("gg");
    // 권한: plan에서 Shift+Tab 둘 → manual을 보낸다
    t.key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
    t.key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
    assert!(t.frame().contains("권한    ⏸ plan → ⏸ manual"), "{}", t.frame());
    let (m, _, p, _) = spec_set(&t.press("<CR>")).expect("보낸다");
    assert_eq!((m, p.as_deref()), (None, Some("manual")), "manual은 그 이름 그대로");
    // q 닫기 (다시 열어)
    t.st.focus = WinName::TRANSCRIPT;
    t.press("<Esc>");
    t.press("<Space>bm");
    t.press("q");
    assert!(!t.frame().contains("┌ 모델·effort "), "q 닫기: {}", t.frame());
}

/// 별칭이 하나도 없는 목록이면 판을 감추지 않는다
#[test]
fn versions_show_when_there_are_no_aliases() {
    let mut st = idle(None);
    st.transcript.models.retain(|m| m.resolved_model.as_deref() == Some(m.value.as_str()));
    let mut t = T::new(true, None, st);
    t.w = 130;
    t.st.focus = WinName::TRANSCRIPT;
    t.press("<Esc>");
    t.press("<Space>bm");
    let scr = t.frame();
    assert!(scr.contains("Opus 4.8") && scr.contains("Sonnet 4.6") && !scr.contains("+ 판 ") && !scr.contains("맞는 모델이 없다"), "{scr}");
}

fn agent(found: Option<bool>, login: Option<bool>) -> porchr_proto::rpc::AgentStatus {
    porchr_proto::rpc::AgentStatus { agent: "claude".into(), command: "claude".into(), found, version: Some("2.1.335".into()), login, login_checked: login.is_some(), display_name: None, permission_modes: vec![], models: vec![] }
}

/// 로그인 안 됨이면 창 전체가 로그인 안내 (거르기 줄 없이, 치는 글자·화살표·Tab은 아무것도 하지 않는다). 열 때 코어에 로그인을 다시 묻고,
/// Enter는 창을 닫고 로그인 (agent.login). 그사이 로그인해 상태가 바뀌면 받은 인자 그대로 목록으로
#[test]
fn logged_out_turns_the_window_into_a_login_guide() {
    let mut st = idle(None);
    st.agents.set_all(vec![agent(Some(true), Some(false))], None, "claude");
    let mut t = T::new(false, None, st);
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model sonnet", None);
    let e = t.press("<CR>");
    assert!(e.iter().any(|x| matches!(x, Effect::Fetch { name, args, .. } if name == "agent_check" && args["agent"] == "claude")), "열 때 로그인을 다시 묻는다: {e:?}");
    let scr = t.frame();
    assert!(scr.contains("┌ 모델·effort "), "{scr}");
    assert!(scr.contains("Claude Code에 로그인하지 않았다") && scr.contains("로그인한 뒤에 모델·effort·권한을 고른다"), "{scr}");
    assert!(scr.contains("Enter  로그인") && scr.contains("셸에서: porchr login"), "{scr}");
    assert!(scr.contains("로그인을 다시 보는 중…") && scr.contains("Enter 로그인 · Esc 닫기"), "{scr}");
    assert!(!scr.contains("거르기 › ") && !scr.contains("Sonnet 5.5") && !scr.contains("effort  "), "목록·거르기 줄·effort 줄이 없다: {scr}");
    let e = t.press("x<Tab><Down>");
    assert!(spec_set(&e).is_none() && t.frame().contains("Claude Code에 로그인하지 않았다"), "{e:?}");
    // 코어의 답: 아직 로그인 안 됨 → 다시 보는 중 줄이 빠진다
    let cb = e.iter().chain(t.effects.iter()).find_map(|x| match x { Effect::Fetch { id, .. } => Some(*id), _ => None });
    assert!(cb.is_none(), "다시 묻지 않는다");
    // 그사이 로그인했다 (agents.changed): 받은 인자 그대로 목록 (sonnet에 커서)
    t.st.agents.update(agent(Some(true), Some(true)), "claude");
    let scr = t.frame();
    assert!(scr.contains("❯ Sonnet 5.5") && scr.contains("거르기 › ") && !scr.contains("로그인하지 않았다"), "목록으로: {scr}");
    // 다시 로그인 안 됨: Enter는 닫고 로그인
    t.st.agents.update(agent(Some(true), Some(false)), "claude");
    let scr = t.frame();
    assert!(scr.contains("Claude Code에 로그인하지 않았다") && !scr.contains("로그인을 다시 보는 중…"), "{scr}");
    assert!(!t.effects.iter().any(|x| matches!(x, Effect::Fetch { .. })), "상태가 바뀌어 다시 열 때는 다시 묻지 않는다: {:?}", t.effects);
    let e = t.press("<CR>");
    assert!(e.iter().any(|x| matches!(x, Effect::AgentLogin { agent } if agent == "claude")), "{e:?}");
    assert!(!t.frame().contains("┌ 모델·effort "), "닫힌다");
}

/// porchr-nvim 조작: 로그인 키 이름을 보이고 q로 닫는다. 코어 답이 오면 다시 보는 중 줄이 빠지고, 묻지 못했으면 그 글
#[test]
fn login_guide_with_nvim_keys_and_check_answer() {
    let mut st = idle(None);
    st.agents.set_all(vec![agent(Some(true), Some(false))], None, "claude");
    let mut t = T::new(true, None, st);
    let e = t.run("session.spec");
    let id = e.iter().find_map(|x| match x { Effect::Fetch { name, id, .. } if name == "agent_check" => Some(*id), _ => None }).expect("다시 묻는다");
    let scr = t.frame();
    assert!(scr.contains("Enter  로그인 (<leader>al)") && scr.contains("Enter 로그인 · q 닫기"), "{scr}");
    t.h.callback(id, false, Some(serde_json::json!("에이전트 로그인을 다시 보지 못했다: 시험")), &mut t.st);
    let scr = t.frame();
    assert!(!scr.contains("로그인을 다시 보는 중…") && scr.contains("에이전트 로그인을 다시 보지 못했다: 시험"), "{scr}");
    assert!(t.press("hlH").iter().all(|x| !matches!(x, Effect::SpecSet { .. })));
    assert!(t.frame().contains("Claude Code에 로그인하지 않았다"), "h l H는 아무것도 하지 않는다");
    t.press("q");
    assert!(!t.frame().contains("┌ 모델·effort "), "q로 닫는다");
}

/// CLI를 찾지 못했으면 창 전체가 그 안내 (로그인보다 먼저). 다시 묻지 않고 Enter는 닫기만. 상태를 모르면 지금처럼 목록
#[test]
fn missing_cli_guide_and_unknown_status_keeps_the_list() {
    let mut st = idle(None);
    st.agents.set_all(vec![porchr_proto::rpc::AgentStatus { command: "/opt/x/claude".into(), ..agent(Some(false), Some(false)) }], None, "claude");
    let mut t = T::new(false, None, st);
    let e = t.run("session.spec");
    assert!(!e.iter().any(|x| matches!(x, Effect::Fetch { .. })), "찾지 못함은 다시 묻지 않는다: {e:?}");
    let scr = t.frame();
    assert!(scr.contains("Claude Code(/opt/x/claude)를 찾지 못했다") && scr.contains("설치했는지, 코어의 PATH에 있는지 확인"), "{scr}");
    assert!(!scr.contains("로그인하지 않았다") && scr.contains("Esc 닫기"), "{scr}");
    let e = t.press("<CR>");
    assert!(!e.iter().any(|x| matches!(x, Effect::AgentLogin { .. })) && !t.frame().contains("┌ 모델·effort "), "닫기만: {e:?}");
    // 모름 (확인 전, 옛 코어): 목록
    t.st.agents.set_all(vec![agent(None, None)], None, "claude");
    t.run("session.spec");
    assert!(t.frame().contains("❯ Default (recommended)"), "{}", t.frame());
}

fn pin(name: &str, agent: &str, model: Option<&str>, effort: Option<&str>, mode: Option<&str>) -> porchr_proto::rpc::PinnedSpec {
    porchr_proto::rpc::PinnedSpec { name: name.into(), agent: agent.into(), model: model.map(Into::into), effort: effort.map(Into::into), permission_mode: mode.map(Into::into) }
}

/// 설정 파일 [[pinned]] 셋 (가운데는 다른 에이전트)
fn with_pinned(mut st: UiState) -> UiState {
    st.pinned = vec![
        pin("코딩용", "claude", Some("sonnet"), Some("high"), Some("auto")),
        pin("남의도구", "codex", Some("gpt-9"), Some("high"), None),
        pin("간단한질문", "claude", Some("haiku"), None, Some("default")),
    ];
    st
}

/// 화면 줄에서 그 글이 시작하는 칸의 글자색·꾸밈
fn cell_style(t: &mut T, needle: &str) -> (ratatui::style::Color, ratatui::style::Modifier) {
    let scr = t.frame();
    let (y, line) = scr.lines().enumerate().find(|(_, l)| l.contains(needle)).unwrap_or_else(|| panic!("{needle} 없음: {scr}"));
    let x = unicode_width::UnicodeWidthStr::width(&line[..line.find(needle).unwrap()]) as u16;
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(t.w, t.ht)).unwrap();
    term.draw(|f| crate::view::draw(f, &mut t.st)).unwrap();
    let c = term.backend().buffer().cell((x, y as u16)).unwrap().clone();
    (c.fg, c.modifier)
}

/// porchr-nvim <leader>bm: 맨 위 Pinned 머리 줄(에이전트 머리 줄과 같은 모양) 아래 적은 차례의 항목 (왼쪽 이름, 오른쪽 모델 표시 이름·effort·
/// 권한, 적은 칸만, default는 manual), 빈 줄, 그 아래 Claude 영역. 다른 에이전트 항목은 흐리고 커서가 건너뛴다. 처음 커서는 에이전트 영역의
/// 지금 모델. Pinned 줄에 서면 effort·권한 줄은 그 항목의 값이고 h l Tab은 아무것도 하지 않는다. Enter는 다른 칸만 보내고, 다 같으면 닫기만
#[test]
fn pinned_area_on_top_dims_other_agents_and_sends_only_differences() {
    let mut t = T::new(true, None, with_pinned(idle(None)));
    t.w = 130;
    t.st.focus = WinName::TRANSCRIPT;
    t.press("<Esc>");
    t.press("<Space>bm");
    let scr = t.frame();
    assert!(scr.contains("│ Pinned "), "Pinned 머리 줄: {scr}");
    // 이름 칸은 모든 줄에 같다 (가장 긴 이름 Default (recommended) 21칸 + 2)
    let row = |name: &str, desc: &str| format!("  {name}{}{desc}", " ".repeat(21 + 2 - unicode_width::UnicodeWidthStr::width(name)));
    assert!(scr.contains(&row("코딩용", "Sonnet 5.5·high·auto")), "이름 칸, 모델 표시 이름·effort·권한: {scr}");
    assert!(scr.contains(&row("남의도구", "gpt-9·high")), "다른 에이전트 항목은 값 그대로: {scr}");
    assert!(scr.contains(&row("간단한질문", "Haiku 5.5·manual")), "적은 칸만, default는 manual: {scr}");
    let at = |n: &str| scr.find(n).unwrap_or_else(|| panic!("{n}: {scr}"));
    assert!(at("Pinned") < at("코딩용") && at("코딩용") < at("남의도구") && at("남의도구") < at("간단한질문") && at("간단한질문") < at("│ Claude "), "차례: {scr}");
    let lines: Vec<&str> = scr.lines().collect();
    let claude = lines.iter().position(|l| l.contains("│ Claude ")).unwrap();
    assert!(lines[claude - 1].trim_matches(|c| c == '│' || c == ' ').is_empty(), "두 영역 사이 빈 줄: {scr}");
    assert!(scr.contains("❯ Default (recommended)"), "처음 커서는 에이전트 영역의 지금 모델: {scr}");
    assert!(scr.contains(&row("Sonnet 5.5", "Everyday tasks")), "모델 줄도 같은 이름 칸: {scr}");
    // 흐림: 다른 에이전트 항목의 이름은 설명 글과 같은 Dim, 고를 수 있는 항목의 이름은 아니다
    let dim = cell_style(&mut t, "Everyday tasks");
    assert_eq!(cell_style(&mut t, "남의도구"), dim, "다른 에이전트 항목은 흐리다");
    assert_ne!(cell_style(&mut t, "코딩용"), dim, "고를 수 있는 항목은 흐리지 않다");
    // k: Pinned 줄로, 다른 에이전트 항목은 건너뛴다
    t.press("k");
    let scr = t.frame();
    assert!(scr.contains("❯ 간단한질문"), "{scr}");
    assert!(scr.contains("effort  이 모델은 effort를 받지 않는다") && scr.contains("권한    ⏸ manual "), "그 항목의 모델·권한 (default는 manual): {scr}");
    t.press("k");
    let scr = t.frame();
    assert!(scr.contains("❯ 코딩용") && !scr.contains("❯ 남의도구"), "다른 에이전트 항목에는 커서가 서지 않는다: {scr}");
    assert!(scr.contains("effort  low · medium · [high]"), "Pinned 줄: effort 줄은 그 항목의 값: {scr}");
    assert!(scr.contains("권한    ⏸ manual → ⏵⏵ auto"), "Pinned 줄: 권한 줄은 그 항목의 값: {scr}");
    assert!(t.press("hl<Tab>").iter().all(|x| !matches!(x, Effect::SpecSet { .. })));
    t.key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
    let after = t.frame();
    assert!(after.contains("effort  low · medium · [high]") && after.contains("권한    ⏸ manual → ⏵⏵ auto"), "h l Tab은 그 줄의 값을 바꾸지 않는다: {after}");
    t.press("k");
    assert!(t.frame().contains("❯ 코딩용"), "맨 위");
    // Enter: 그 항목의 칸 가운데 지금과 다른 칸 (spec이 없다: 모델·effort, 권한은 manual과 다르다)
    let (m, f, p, cb) = spec_set(&t.press("<CR>")).expect("보낸다");
    assert_eq!((m.as_deref(), f.as_deref(), p.as_deref()), (Some("sonnet"), Some("high"), Some("auto")));
    // 일부만 됐어도 ok면 닫는다 (엔진이 된 칸과 안 된 칸을 알린다)
    t.h.callback(cb.unwrap(), true, Some(serde_json::json!({ "spec": { "model": "sonnet" }, "failed": [{ "field": "permission_mode", "error": "x" }] })), &mut t.st);
    assert!(!t.frame().contains("┌ 모델·effort "), "닫힌다");
    // 적지 않은 칸은 보내지 않는다, default는 manual로 맞댄다 (지금 manual이라 보내지 않는다)
    t.press("<Space>bm");
    t.press("ggj");
    assert!(t.frame().contains("❯ 간단한질문"), "{}", t.frame());
    let (m, f, p, _) = spec_set(&t.press("<CR>")).expect("보낸다");
    assert_eq!((m.as_deref(), f, p), (Some("haiku"), None, None));
    t.press("<Esc>");
    // 다 같으면 보내지 않고 닫는다
    t.st.sessions.list[0].spec = Some(AgentSpec { model: Some("sonnet".into()), effort: Some("high".into()), ..Default::default() });
    t.st.transcript.status.permission_mode = Some("auto".into());
    t.press("<Space>bm");
    assert!(t.frame().contains("❯ Sonnet 5.5"), "처음 커서는 spec 모델 (Pinned 줄의 모델 값이 아니다): {}", t.frame());
    t.press("gg");
    assert!(spec_set(&t.press("<CR>")).is_none(), "다 같으면 보내지 않는다");
    assert!(!t.frame().contains("┌ 모델·effort "), "닫힌다");
}

/// 세션을 바꾼 뒤에도 모델 창 맨 위에 Pinned 영역, 에이전트 상태(로그인 안 됨)도 그대로 (porchr-ui#43: 전에는 세션을 바꾸면 둘 다 비어
/// Claude 영역부터 보였다)
#[test]
fn pinned_and_agent_status_stay_after_a_session_switch() {
    let mut st = with_pinned(idle(None));
    st.sessions.set_all(vec![info("s", SessionState::Idle, 1, 1), info("t", SessionState::Idle, 2, 2)]);
    let mut t = T::new(false, None, st);
    t.w = 130;
    t.run("session.spec");
    assert!(t.frame().contains("│ Pinned "), "{}", t.frame());
    t.press("<Esc>");
    // 세션을 바꾼다 (app.rs attach와 같은 길). 새 세션의 모델 목록·지금 모델은 그 세션이 받은 것으로
    let models = t.st.transcript.models.clone();
    let next = t.st.sessions.get("t").unwrap().clone();
    t.h.before_switch(&mut t.st);
    t.st = t.st.for_session(&next);
    let more = t.h.start(&mut t.st);
    t.effects.extend(more);
    t.frame();
    t.st.transcript.models = models;
    t.st.transcript.status.model = Some("claude-opus-5-5".into());
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("│ Pinned ") && scr.contains("  코딩용 "), "세션을 바꿔도 Pinned 영역: {scr}");
    t.press("<Esc>");
    // 에이전트 상태도 따라간다: 로그인 안 됨이면 바꾼 세션에서도 로그인 안내
    t.st.agents.set_all(vec![agent(Some(true), Some(false))], None, "claude");
    let back = t.st.sessions.get("s").unwrap().clone();
    t.h.before_switch(&mut t.st);
    t.st = t.st.for_session(&back);
    let more = t.h.start(&mut t.st);
    t.effects.extend(more);
    t.frame();
    t.run("session.spec");
    assert!(t.frame().contains("로그인하지 않았다"), "{}", t.frame());
}

/// 거르는 글은 Pinned 줄의 이름·값도 거르지만 (흐린 줄은 보이기만), 거르는 글이 바뀌면 커서는 맞은 첫 모델 줄 (없으면 Pinned가 아닌 첫 줄,
/// 그것도 없으면 맨 위): 거르다 Enter로 Pinned 항목이 골라지지 않는다. 지울 것이 없는 BS·Ctrl+C도 같은 줄로. Pinned 이름과 같은 글이면 입력한
/// 값 줄이 없다
#[test]
fn filter_matches_pinned_but_the_cursor_goes_to_the_first_model() {
    let mut t = T::new(false, None, with_pinned(idle(None)));
    t.w = 130;
    t.run("session.spec");
    t.press("sonnet");
    let scr = t.frame();
    assert!(scr.contains("│ Pinned ") && scr.contains("  코딩용 ") && !scr.contains("간단한질문") && !scr.contains("남의도구"), "모델 표시 이름으로 Pinned도 거른다: {scr}");
    assert!(scr.contains("❯ Sonnet 5.5 ") && scr.contains("│ Claude "), "커서는 맞은 첫 모델 줄 (Pinned 줄이 위에 있어도): {scr}");
    let (m, f, p, cb) = spec_set(&t.press("<CR>")).expect("보낸다");
    assert_eq!((m.as_deref(), f, p), (Some("sonnet"), None, None), "거르다 Enter는 모델 줄 (Pinned 항목의 effort·권한이 따라가지 않는다)");
    t.h.callback(cb.unwrap(), true, Some(serde_json::json!({ "spec": { "model": "sonnet" }, "delivery": "now" })), &mut t.st);
    t.st.sessions.list[0].spec = None;
    t.run("session.spec");
    t.press("high");
    let scr = t.frame();
    assert!(scr.contains("  코딩용 ") && scr.contains("남의도구") && !scr.contains("간단한질문") && !scr.contains("│ Claude "), "effort 값으로, 다른 에이전트 항목도 (흐리게): {scr}");
    assert!(scr.contains("❯ high (입력한 값)"), "맞은 모델이 없으면 Pinned가 아닌 첫 줄 (입력한 값 줄): {scr}");
    t.press("<BS><BS><BS><BS>");
    assert!(t.frame().contains("❯ Default (recommended)"), "다 지우면 맞은 첫 모델 줄: {}", t.frame());
    t.press("<Up>");
    assert!(t.frame().contains("❯ 간단한질문"), "{}", t.frame());
    t.press("<BS>");
    assert!(t.frame().contains("❯ Default (recommended)"), "지울 것이 없는 BS도 맨 위 Pinned가 아니라 첫 모델 줄: {}", t.frame());
    t.press("<Up><C-c>");
    assert!(t.frame().contains("❯ Default (recommended)"), "Ctrl+C도: {}", t.frame());
    t.press("간단한질문");
    let scr = t.frame();
    assert!(scr.contains("❯ 간단한질문") && !scr.contains("(입력한 값)"), "Pinned 이름과 같으면 입력한 값 줄이 없고, 다른 줄이 없으면 그 줄: {scr}");
    let (m, _, _, _) = spec_set(&t.press("<CR>")).expect("이름을 다 쳐서 선 Pinned 줄은 Enter로 정한다");
    assert_eq!(m.as_deref(), Some("haiku"));
}

/// 모델 목록이 없어 처음 커서가 선 Pinned 줄에서 움직이지 않고 Enter면 닫기만 (열자마자 Enter로 그 항목이 정해지지 않게). 옮겼다 돌아오면,
/// 그 줄을 두 번 누르면 정한다. 그 항목을 설정에서 지워 커서가 다른 항목에 서도 고른 적 없으니 닫기만. `/model <Pinned 이름>`은 그 Pinned
/// 줄에 커서를 두고 (이름에 맞는 다른 모델 줄이 있어도) 이름으로 댔으니 Enter로 정한다
#[test]
fn enter_on_the_pinned_row_the_window_opened_on_just_closes() {
    let mut st = with_pinned(idle(None));
    st.transcript.models.clear();
    let mut t = T::new(true, None, st);
    t.w = 130;
    t.run("session.spec");
    assert!(t.frame().contains("❯ 코딩용"), "모델이 없으면 첫 Pinned 줄: {}", t.frame());
    let e = t.press("<CR>");
    assert!(spec_set(&e).is_none() && !t.frame().contains("┌ 모델·effort "), "열자마자 Enter는 닫기만: {e:?}");
    t.run("session.spec");
    t.press("jk");
    assert!(t.frame().contains("❯ 코딩용"), "{}", t.frame());
    let (m, f, p, _) = spec_set(&t.press("<CR>")).expect("옮겼다 돌아오면 정한다");
    assert_eq!((m.as_deref(), f.as_deref(), p.as_deref()), (Some("sonnet"), Some("high"), Some("auto")));
    // 열자마자 그 줄을 두 번 누르기: 고른 것
    t.press("<Esc>");
    t.run("session.spec");
    let scr = t.frame();
    let (y, line) = scr.lines().enumerate().find(|(_, l)| l.contains("❯ 코딩용")).unwrap();
    let x = unicode_width::UnicodeWidthStr::width(&line[..line.find("코딩용").unwrap()]) as u16;
    let now = std::time::Instant::now();
    let mut e = vec![];
    for _ in 0..2 {
        for kind in [MouseEventKind::Down(MouseButton::Left), MouseEventKind::Up(MouseButton::Left)] {
            let ev = MouseEvent { kind, column: x, row: y as u16, modifiers: KeyModifiers::NONE };
            e.extend(crate::mouse::handle(&mut t.st, Some(&mut t.h), &ev, now));
            t.frame();
            e.append(&mut t.effects);
        }
    }
    let (m, _, _, _) = spec_set(&e).expect("두 번 누르면 정한다");
    assert_eq!(m.as_deref(), Some("sonnet"));
    t.press("<Esc>");
    // 연 자리의 항목을 설정에서 지웠다: 커서가 다른 항목에 서도 고른 적 없다
    t.run("session.spec");
    t.st.pinned.remove(0);
    assert!(t.frame().contains("❯ 간단한질문"), "{}", t.frame());
    let e = t.press("<CR>");
    assert!(spec_set(&e).is_none() && !t.frame().contains("┌ 모델·effort "), "고른 적 없는 항목은 정하지 않는다: {e:?}");
    // /model <Pinned 이름>: 이름에 맞는 모델 줄(Haiku 5.5 · Fastest …)이 있어도 그 Pinned 줄에 커서, 이름으로 댔으니 Enter로 정한다
    let mut st = with_pinned(idle(None));
    st.pinned.push(pin("fast", "claude", Some("haiku"), Some("low"), None));
    let mut t = T::new(false, None, st);
    t.w = 130;
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model fast", None);
    t.press("<CR>");
    let scr = t.frame();
    assert!(scr.contains("❯ fast ") && scr.contains("  Haiku 5.5 ") && !scr.contains("(입력한 값)"), "{scr}");
    let (m, f, _, _) = spec_set(&t.press("<CR>")).expect("이름으로 댄 Pinned 줄은 Enter로 정한다");
    assert_eq!((m.as_deref(), f.as_deref()), (Some("haiku"), Some("low")));
    t.press("<Esc>");
    // 목록에 없는 다른 이름은 지금처럼 입력한 값 줄
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model fas", None);
    t.press("<CR>");
    assert!(t.frame().contains("❯ fas (입력한 값)"), "{}", t.frame());
}

/// 짧은 화면: 커서가 맨 위 Pinned 줄로 오면 그 위 흐린 줄·Pinned 머리 줄도 다시 보인다
#[test]
fn short_screen_shows_the_dim_rows_and_head_above_the_first_pinned_row() {
    let mut st = idle(None);
    st.pinned = vec![pin("남의도구", "codex", Some("gpt-9"), None, None), pin("코딩용", "claude", Some("sonnet"), Some("high"), Some("auto"))];
    let mut t = T::new(true, None, st);
    t.w = 130;
    // 목록 4줄: 처음 커서(Default)가 보이게 맨 위 줄이 흐린 줄 다음
    t.ht = 11;
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("❯ Default (recommended)") && !scr.contains("│ Pinned ") && !scr.contains("남의도구"), "처음엔 아래로 넘겨 있다: {scr}");
    t.press("gg");
    let scr = t.frame();
    assert!(scr.contains("❯ 코딩용") && scr.contains("│ Pinned ") && scr.contains("남의도구"), "위 흐린 줄과 머리 줄도: {scr}");
}

/// 처음 커서는 에이전트 영역: 알린 모델을 모르면 그 영역의 첫 줄. Pinned가 없으면 영역도 없다. 모델 목록이 아직 없으면 Pinned 아래에 그 안내
#[test]
fn first_cursor_is_in_the_agent_area_and_no_models_note_stays() {
    let mut st = with_pinned(idle(None));
    st.transcript.status.model = None;
    let mut t = T::new(true, None, st);
    t.w = 130;
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("❯ Default (recommended)") && !scr.contains("❯ 코딩용"), "{scr}");
    t.press("<Esc>");
    t.st.pinned.clear();
    t.run("session.spec");
    assert!(!t.frame().contains("Pinned"), "{}", t.frame());
    t.press("<Esc>");
    t.st.pinned = with_pinned(idle(None)).pinned;
    t.st.transcript.models.clear();
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("│ Pinned ") && scr.contains("   sonnet·high·auto"), "목록에 없으면 모델 값 그대로: {scr}");
    assert!(scr.contains("모델 목록이 아직 없다: 에이전트를 한 번 띄우면 온다. Ctrl+F로 이름을 쓰면 그대로 넘긴다"), "{scr}");
    assert!(scr.find("코딩용").unwrap() < scr.find("모델 목록이 아직 없다").unwrap(), "안내는 에이전트 영역 자리에: {scr}");
}

/// 설정 파일 [[pinned]]가 바뀌면(on_ui("pinned")) 열린 창을 다시 그리고 커서는 같은 줄에
#[test]
fn pinned_changes_redraw_with_the_cursor_on_the_same_row() {
    let mut t = T::new(true, None, with_pinned(idle(None)));
    t.w = 130;
    t.run("session.spec");
    t.press("gg");
    assert!(t.frame().contains("❯ 코딩용"), "{}", t.frame());
    // Pinned와 상태 묶음이 같은 고리에 바뀐다 (on_ui("status")가 on_ui("pinned")보다 먼저 그려도)
    t.st.pinned.insert(0, pin("새것", "claude", Some("default"), None, None));
    t.st.transcript.status.effort = Some(AppliedEffort { level: Some("max".into()) });
    let scr = t.frame();
    assert!(scr.contains("새것") && scr.contains("Default (recommended)") && scr.contains("❯ 코딩용"), "새 줄이 위에 와도 커서는 같은 줄: {scr}");
    t.st.pinned.clear();
    let scr = t.frame();
    assert!(!scr.contains("Pinned") && !scr.contains("코딩용") && scr.contains("┌ 모델·effort "), "비면 영역이 없다: {scr}");
}

/// Grok 세션: 머리 줄과 고를 권한 모드는 코어가 알린 그 에이전트의 것 (manual → auto → bypass), 로그인 안내도 그 에이전트의 이름과 명령
#[test]
fn another_agent_brings_its_own_name_and_permission_modes() {
    let grok = |login| porchr_proto::rpc::AgentStatus {
        agent: "grok".into(),
        command: "grok".into(),
        display_name: Some("Grok".into()),
        permission_modes: ["manual", "auto", "bypassPermissions"].map(String::from).to_vec(),
        ..agent(Some(true), Some(login))
    };
    let mut st = idle(None);
    st.sessions.set_all(vec![porchr_proto::SessionInfo { agent: "grok".into(), ..info("s", SessionState::Idle, 1, 1) }]);
    st.transcript.models = vec![AgentModel { resolved_model: None, ..model("grok-4.7", "Grok 4.7", "Latest", &["low", "high"]) }];
    st.agents.set_all(vec![grok(true)], None, "grok");
    let mut t = T::new(false, None, st);
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("│ Grok ") && scr.contains("❯ Grok 4.7") && !scr.contains("판 "), "{scr}");
    let mut seen = vec![];
    for _ in 0..3 {
        t.press("<Tab>");
        let scr = t.frame();
        seen.push(["→ ⏵⏵ auto", "→ ⏵⏵ bypass", "acceptEdits", "plan"].into_iter().filter(|m| scr.contains(m)).collect::<Vec<_>>());
    }
    assert_eq!(seen, [vec!["→ ⏵⏵ auto"], vec!["→ ⏵⏵ bypass"], vec![]], "한 바퀴 돌아 manual");
    t.press("<Tab>");
    assert_eq!(spec_set(&t.press("<CR>")).expect("보낸다").2.as_deref(), Some("auto"));
    t.st.agents.update(grok(false), "grok");
    t.press("<Esc>");
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("Grok에 로그인하지 않았다") && scr.contains("셸에서: porchr login --agent grok"), "{scr}");
    assert!(t.press("<CR>").iter().any(|x| matches!(x, Effect::AgentLogin { agent } if agent == "grok")));
}

/// 코어가 띄울 수 있는 에이전트들: 이름순으로 주어도 창의 차례는 따로다
fn fleet() -> Vec<porchr_proto::rpc::AgentStatus> {
    let one = |name: &str, label: &str, modes: &[&str], models: Vec<AgentModel>| porchr_proto::rpc::AgentStatus {
        agent: name.into(),
        command: name.into(),
        display_name: Some(label.into()),
        permission_modes: modes.iter().map(|m| m.to_string()).collect(),
        models,
        ..agent(Some(true), Some(true))
    };
    let plain = |value: &str, name: &str, desc: &str, levels: &[&str]| AgentModel { resolved_model: None, ..model(value, name, desc, levels) };
    vec![
        one("aider", "Aider", &["manual"], vec![plain("a-1", "A One", "Other", &[])]),
        one("antigravity", "Antigravity", &["manual", "accept-edits", "auto", "plan"], vec![plain("gemini-4-hydrogen", "Gemini 4 Hydrogen", "Big", &["low", "high"])]),
        one("claude", "Claude Code", &["manual", "acceptEdits", "plan", "bypassPermissions", "auto"], vec![model("default", "Remembered", "", &["low"])]),
        one("codex", "Codex", &["manual"], vec![plain("gpt-9", "GPT 9", "Code", &["low"])]),
        one("grok", "Grok", &["manual", "auto", "bypassPermissions"], vec![plain("grok-4.7", "Grok 4.7", "Latest", &["low", "high"]), plain("grok-4.6", "Grok 4.6", "Older", &[])]),
    ]
}

fn with_fleet(mut st: UiState) -> UiState {
    let current = st.login_agent();
    st.agents.set_all(fleet(), Some("claude".into()), &current);
    st
}

/// 그 글들이 화면에 이 차례로 있나
fn in_order(scr: &str, words: &[&str]) -> bool {
    let at: Vec<Option<usize>> = words.iter().map(|w| scr.find(w)).collect();
    at.iter().all(Option::is_some) && at.is_sorted()
}

fn picked(e: &[Effect]) -> Option<[Option<&str>; 4]> {
    e.iter().find_map(|x| match x {
        Effect::NewPickedSession { pick: p, cwd: None } => Some([p.agent.as_deref(), p.model.as_deref(), p.effort.as_deref(), p.permission_mode.as_deref()]),
        _ => None,
    })
}

/// 모든 에이전트의 영역이 정한 차례(claude·codex·antigravity·grok, 그 밖은 이름순)로 나오고 커서는 지금 세션의 에이전트·모델. 다른 에이전트의
/// 줄이면 안내 줄·effort·권한이 그 에이전트의 것이고, Enter는 그 spec으로 새 세션 (고르지 않은 칸은 넘기지 않는다). 지금 세션은 바꾸지 않는다
#[test]
fn every_agent_has_a_group_and_another_agents_model_opens_a_new_session() {
    let mut t = T::new(true, None, with_fleet(idle(None)));
    t.ht = 40;
    t.run("session.spec");
    let scr = t.frame();
    assert!(in_order(&scr, &["│ Claude ", "│ Codex ", "│ Antigravity ", "│ Grok ", "│ Aider "]), "{scr}");
    assert!(scr.contains("❯ Default (recommended)") && !scr.contains("Remembered"), "커서는 지금 모델, 목록은 이 세션의 CLI가 알린 것: {scr}");
    assert!(scr.contains("Enter 정하기") && !scr.contains("새 세션"), "{scr}");
    t.press("jjj");
    let scr = t.frame();
    assert!(scr.contains("❯ GPT 9") && scr.contains("Enter 새 세션 (Codex)"), "{scr}");
    t.press("jj");
    let scr = t.frame();
    assert!(scr.contains("❯ Grok 4.7") && scr.contains("Enter 새 세션 (Grok)"), "{scr}");
    assert!(scr.contains("effort  low · high  (고르지 않음)") && scr.contains("권한    (고르지 않음)"), "새 세션의 것은 고르지 않은 채로: {scr}");
    let e = t.press("<CR>");
    assert_eq!(picked(&e), Some([Some("grok"), Some("grok-4.7"), None, None]), "{e:?}");
    assert!(spec_set(&e).is_none() && !t.frame().contains("┌ 모델·effort "), "지금 세션은 그대로, 창은 닫는다");
    // effort와 권한 모드를 고르면 같이. 다른 영역에 다녀와도 남고 지금 세션의 것과 섞이지 않는다
    t.run("session.spec");
    t.press("jjjjjl<Tab><Tab>");
    let scr = t.frame();
    assert!(scr.contains("effort  [low] · high") && scr.contains("권한    ⏵⏵ auto"), "{scr}");
    t.press("gg");
    let scr = t.frame();
    assert!(scr.contains("[high] · xhigh") && scr.contains("권한    ⏸ manual") && scr.contains("Enter 정하기"), "{scr}");
    t.press("jjjjj");
    assert_eq!(picked(&t.press("<CR>")), Some([Some("grok"), Some("grok-4.7"), Some("low"), Some("auto")]));
    // effort를 받지 않는 모델에는 넘기지 않는다. 권한은 한 바퀴 돌면 다시 고르지 않음
    t.run("session.spec");
    t.press("jjjjjlj<Tab><Tab><Tab><Tab>");
    assert!(t.frame().contains("권한    (고르지 않음)"), "{}", t.frame());
    assert_eq!(picked(&t.press("<CR>")), Some([Some("grok"), Some("grok-4.6"), None, None]));
}

/// 영역의 차례는 옵션 `porchr.opt.agent_order`: 적은 것이 먼저, 나머지는 기본 차례. 목록이 아니면 기본. 찾지 못한 CLI는 나오지 않는다
#[test]
fn the_group_order_is_an_option_and_missing_clis_are_left_out() {
    let mut t = T::new(true, None, with_fleet(idle(None)));
    t.ht = 40;
    let mut order = |t: &mut T, lua: &str, want: &[&str]| {
        t.h.lua.load(lua).exec().unwrap();
        t.run("session.spec");
        let scr = t.frame();
        assert!(in_order(&scr, want), "{lua}: {scr}");
        assert!(scr.contains("❯ Default (recommended)"), "커서는 늘 지금 에이전트: {scr}");
        t.press("q");
    };
    order(&mut t, "porchr.opt.agent_order = { 'grok', 'aider' }", &["│ Grok ", "│ Aider ", "│ Claude ", "│ Codex ", "│ Antigravity "]);
    order(&mut t, "porchr.opt.agent_order = 'grok'", &["│ Claude ", "│ Codex ", "│ Antigravity ", "│ Grok ", "│ Aider "]);
    let gone = porchr_proto::rpc::AgentStatus { found: Some(false), ..fleet().remove(3) };
    t.st.agents.update(gone, "claude");
    t.run("session.spec");
    assert!(!t.frame().contains("Codex"), "{}", t.frame());
}

/// 거르기: 지금 에이전트의 맞은 줄이 먼저, 없으면 다른 에이전트의 것. 에이전트 이름의 앞부분이면 그 영역 모두. 친 이름을 지금 에이전트에 그대로
/// 넘기는 줄은 지금 에이전트의 영역에. `/model <다른 에이전트의 모델>`은 그 줄에 커서를 두고 연다
#[test]
fn filter_and_slash_model_reach_other_agents() {
    let mut t = T::new(false, None, with_fleet(idle(None)));
    t.ht = 40;
    t.run("session.spec");
    t.press("grok");
    let scr = t.frame();
    assert!(in_order(&scr, &["│ Claude ", "grok (입력한 값)", "│ Grok ", "❯ Grok 4.7", "Grok 4.6"]) && !scr.contains("GPT 9"), "{scr}");
    t.press("<BS><BS><BS><BS>an");
    assert!(!t.frame().contains("Gemini") && t.frame().contains("❯ Haiku 5.5"), "이름의 한두 글자로는 그 영역(Antigravity)을 다 부르지 않는다: {}", t.frame());
    t.press("<BS><BS>l");
    assert!(t.frame().contains("Enter 정하기"), "지금 에이전트에 맞은 줄이 있으면 거기: {}", t.frame());
    t.press("<Esc>");
    t.st.focus = WinName::INPUT;
    t.st.input_set("/model grok-4.6", None);
    t.press("<CR>");
    assert!(t.frame().contains("❯ Grok 4.6"), "{}", t.frame());
    assert_eq!(picked(&t.press("<CR>")), Some([Some("grok"), Some("grok-4.6"), None, None]), "이름으로 댔으니 고른 것");
}

/// 다른 에이전트의 Pinned 항목도 고를 수 있다: 그 spec으로 새 세션, 적지 않은 칸은 고르지 않은 것. 코어가 모르는 에이전트의 것은 흐리다
#[test]
fn a_pinned_spec_of_another_agent_opens_a_new_session() {
    let mut st = with_fleet(idle(None));
    st.pinned = vec![pin("빠른그록", "grok", Some("grok-4.7"), Some("high"), None), pin("모름", "nope", Some("x"), None, None)];
    let mut t = T::new(true, None, st);
    t.ht = 44;
    t.run("session.spec");
    t.press("gg");
    let scr = t.frame();
    assert!(scr.contains("❯ 빠른그록") && scr.contains("Grok 4.7·high") && scr.contains("Enter 새 세션 (Grok)"), "{scr}");
    assert!(scr.contains("effort  low · [high]") && scr.contains("권한    (고르지 않음)"), "{scr}");
    t.press("j");
    assert!(t.frame().contains("❯ Default (recommended)"), "모르는 에이전트의 항목은 건너뛴다: {}", t.frame());
    t.press("k");
    assert_eq!(picked(&t.press("<CR>")), Some([Some("grok"), Some("grok-4.7"), Some("high"), None]));
}

/// 로그인 안 된 에이전트는 모델 대신 로그인 줄: Enter는 그 에이전트로 로그인. 열 때 코어에 다시 묻는다. 지금 에이전트가 그래도 고를 다른
/// 에이전트가 있으면 목록이다 (없으면 창 전체가 안내)
#[test]
fn a_logged_out_agent_shows_a_login_row() {
    let out = |i: usize| porchr_proto::rpc::AgentStatus { login: Some(false), ..fleet().remove(i) };
    let mut st = with_fleet(idle(None));
    st.agents.update(out(4), "claude");
    let mut t = T::new(true, None, st);
    t.ht = 40;
    let e = t.run("session.spec");
    let asked: Vec<_> = e.iter().filter_map(|x| if let Effect::Fetch { name, args, .. } = x { Some((name.as_str(), args["agent"].as_str())) } else { None }).collect();
    assert_eq!(asked, [("agent_check", Some("grok"))], "{e:?}");
    let scr = t.frame();
    assert!(scr.contains("Grok  로그인 안 됨") && scr.contains("porchr login --agent grok") && !scr.contains("Grok 4.7"), "{scr}");
    t.press("jjjjj");
    assert!(t.frame().contains("❯ 로그인") && t.frame().contains("Enter 로그인"), "{}", t.frame());
    let e = t.press("<CR>");
    assert!(matches!(e.as_slice(), [Effect::AgentLogin { agent }] if agent == "grok"), "{e:?}");
    // 그사이 로그인했다: 모델이 나온다. 이번에는 지금 에이전트가 로그인 안 됨
    t.st.agents.update(fleet().remove(4), "claude");
    t.st.agents.update(out(2), "claude");
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("Claude  로그인 안 됨") && scr.contains("❯ 로그인") && scr.contains("Grok 4.7"), "{scr}");
}

/// 세션이 없으면 기본 에이전트의 영역에 커서가 있고, 고르면 새 세션이다 (움직이지 않은 Enter도: 보이는 대로)
#[test]
fn without_a_session_the_default_agent_is_focused_and_enter_opens_one() {
    let mut st = UiState::new(String::new(), "/w".into(), None);
    st.agents.set_all(fleet(), Some("grok".into()), "grok");
    let mut t = T::new(true, None, st);
    t.ht = 40;
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("❯ Grok 4.7") && scr.contains("Enter 새 세션 (Grok)"), "{scr}");
    assert_eq!(picked(&t.press("<CR>")), Some([Some("grok"), Some("grok-4.7"), None, None]));
}

/// 지금 에이전트의 목록이 아직 없으면 커서가 다른 에이전트의 줄에 서지만, 움직이지 않고 Enter면 닫기만 한다. 목록이 오면 지금 에이전트로 온다
#[test]
fn an_untouched_cursor_never_opens_another_agent() {
    let mut st = idle(None);
    let list = std::mem::take(&mut st.transcript.models);
    let mut agents = fleet();
    agents[2].models.clear();
    st.agents.set_all(agents, Some("claude".into()), "claude");
    let mut t = T::new(true, None, st);
    t.ht = 40;
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("모델 목록이 아직 없다") && scr.contains("❯ GPT 9"), "{scr}");
    assert!(scr.contains("Enter 닫기") && !scr.contains("새 세션"), "안내 줄도 그렇게: {scr}");
    let e = t.press("<CR>");
    assert!(picked(&e).is_none() && !t.frame().contains("┌ 모델·effort "), "{e:?}");
    // effort나 권한을 고르면 그 줄을 고른 것이다
    t.run("session.spec");
    t.press("l");
    assert!(t.frame().contains("Enter 새 세션 (Codex)"), "{}", t.frame());
    assert_eq!(picked(&t.press("<CR>")), Some([Some("codex"), Some("gpt-9"), Some("low"), None]));
    t.run("session.spec");
    // 세션의 CLI가 목록을 알리면 코어는 agents.changed도 보낸다
    t.st.transcript.models = list;
    t.st.agents.update(fleet().remove(2), "claude");
    let scr = t.frame();
    assert!(scr.contains("❯ Default (recommended)") && scr.contains("Enter 정하기"), "{scr}");
    assert!(spec_set(&t.press("<CR>")).is_none(), "목록이 와서 옮긴 커서는 고른 것이 아니다");
}

/// 창이 열린 채 로그인 줄이 모델로 바뀌면 커서는 처음 열 때처럼 지금 모델(받은 값이 있으면 그 모델)로 가고, 움직이지 않은 Enter는 받은 값만 보낸다
#[test]
fn models_that_replace_the_login_row_put_the_cursor_on_the_current_model() {
    let spec = || Some(AgentSpec { model: Some("sonnet".into()), model_origin: Some(ValueOrigin::Session), ..Default::default() });
    for (typed, row, sent) in [("/model", "❯ Sonnet 5.5", None), ("/model haiku", "❯ Haiku 5.5", Some("haiku"))] {
        let mut st = with_fleet(idle(spec()));
        st.agents.update(porchr_proto::rpc::AgentStatus { login: Some(false), ..fleet().remove(2) }, "claude");
        let mut t = T::new(true, None, st);
        t.ht = 40;
        t.st.focus = WinName::INPUT;
        t.st.input_set(typed, None);
        t.press("<CR>");
        assert!(t.frame().contains("❯ 로그인"), "{typed}: {}", t.frame());
        t.st.agents.update(fleet().remove(2), "claude");
        assert!(t.frame().contains(row), "{typed}: {}", t.frame());
        let got = spec_set(&t.press("<CR>"));
        assert_eq!(got.as_ref().and_then(|g| g.0.as_deref()), sent, "{typed}: {got:?}");
    }
}

/// 커서가 있던 줄이 없어지면 같은 에이전트의 영역에 남는다: 다른 에이전트의 줄로 밀려 Enter가 새 세션을 열지 않는다
#[test]
fn a_vanished_row_keeps_the_cursor_in_its_group() {
    let mut t = T::new(true, None, with_fleet(idle(None)));
    t.ht = 40;
    t.run("session.spec");
    t.press("Hjjjj");
    assert!(t.frame().contains("❯ Sonnet 4.6"), "{}", t.frame());
    t.press("H");
    assert!(t.frame().contains("❯ Haiku 5.5"), "판을 감추면 그 영역의 끝 줄: {}", t.frame());
    // 고른 줄이 바깥에서 바뀌어 없어지면 다시 골라야 한다
    t.st.transcript.models.truncate(2);
    t.st.agents.update(porchr_proto::rpc::AgentStatus { version: Some("2.1.999".into()), ..fleet().remove(2) }, "claude");
    assert!(t.frame().contains("❯ Sonnet 5.5"), "{}", t.frame());
    let e = t.press("<CR>");
    assert!(spec_set(&e).is_none() && picked(&e).is_none(), "{e:?}");
    // Grok 세션 (위에 다른 에이전트의 영역이 있다): 입력한 값 줄에서 거르기를 꺼도 Grok에
    let mut st = idle(None);
    st.sessions.set_all(vec![porchr_proto::SessionInfo { agent: "grok".into(), ..info("s", SessionState::Idle, 1, 1) }]);
    st.transcript.models = fleet().remove(4).models;
    let mut t = T::new(true, None, with_fleet(st));
    t.ht = 40;
    t.run("session.spec");
    t.press("<C-f>xyz");
    assert!(t.frame().contains("❯ xyz (입력한 값)"), "{}", t.frame());
    t.press("<C-f>");
    assert!(t.frame().contains("❯ Grok 4.7"), "{}", t.frame());
}

/// 에이전트마다의 목록을 주지 않는 옛 코어면 지금 에이전트의 영역만 있다
#[test]
fn an_older_core_without_model_lists_shows_only_the_current_agent() {
    let mut st = idle(None);
    let bare = fleet().into_iter().map(|a| porchr_proto::rpc::AgentStatus { models: vec![], login: Some(a.agent != "grok"), ..a }).collect();
    st.agents.set_all(bare, Some("claude".into()), "claude");
    let mut t = T::new(true, None, st);
    t.ht = 40;
    t.run("session.spec");
    let scr = t.frame();
    assert!(scr.contains("❯ Default (recommended)") && !scr.contains("Codex") && !scr.contains("Grok") && !scr.contains("로그인"), "{scr}");
}
