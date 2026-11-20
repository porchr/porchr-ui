//! 확인 창의 맡기·엔진이 지키는 것·최소판 시험 (로드맵 UP-6a2, confirm_api.rs, ADR-0039): 화면 플러그인이 이름이 confirm인 Lua 창으로
//! 지금 확인 창을 맡아 다 보이면 그 창이 확인 창이고 키는 모두 그 창으로 간다. 아니면 엔진의 최소판이 뜨고 그 창은 그리지 않는다.
//! 예·둘째 갈래는 지난 그림에 다 보인 확인 창에만, 사용자가 누른 키·마우스로만
use super::*;
use crate::view::tests::state_with;
use ratatui::layout::Rect;

/// 시험 확인 창 플러그인: 확인 창이 뜨면 confirm 창에 번호·종류를 보이고 (`mode`에 따라) 맡는다. y n m은 답, x는 받지 않는 키
const PLUGIN: &str = r#"
  mode = mode or "claim"
  last = {}
  local b = porchr.buf.create()
  porchr.win.open(b, { name = "confirm", float = { relative = "screen", anchor = "upper", width = 50, height = "content", zindex = 60 },
    border = "single", title = " 시험 확인 창 ", focusable = false })
  porchr.win.hide("confirm", mode ~= "stale")
  porchr.buf.set_lines(b, { "STALE 옛 확인 창" })
  porchr.on_ui("confirm", function()
    local c = porchr.confirm.get()
    if not c then
      if mode ~= "stale" then porchr.win.hide("confirm", true) end
      return
    end
    if mode == "stale" then return end
    local lines = { "시험 확인 창 " .. c.id .. " · " .. c.kind, "제목" .. c.title, c.hint, c.alt and ("둘째 " .. c.alt.key .. " " .. table.concat(c.alt.keys, ",")) or "둘째 없음" }
    if mode == "tall" then for i = 1, 40 do lines[#lines + 1] = "긴 줄 " .. i end end
    porchr.buf.set_lines(b, lines)
    porchr.win.hide("confirm", mode == "hide")
    if mode == "claim" or mode == "hide" or mode == "tall" or mode == "error" then porchr.confirm.claim(c.id) end
    if mode == "old" then porchr.confirm.claim(c.id - 1) end
    if mode == "error" then error("일부러 낸 확인 창 오류") end
  end)
  function answer(choice)
    local c = porchr.confirm.get()
    if not c then return end
    last.ok, last.why = porchr.confirm.answer(c.id, choice)
  end
  porchr.keymap.set("normal", "y", function() answer("yes") end, { win = "confirm" })
  porchr.keymap.set("normal", "m", function() answer("alt") end, { win = "confirm" })
  porchr.keymap.set("normal", "n", function() answer("no") end, { win = "confirm" })
"#;

fn host(mode: &str) -> (crate::plugin::tests::Loaded, UiState) {
    let mut l = crate::plugin::tests::plugin_src(&format!("mode = \"{mode}\"\n{PLUGIN}")).expect("읽기");
    let mut st = state_with("multiturn", false);
    // 시험이 여는 확인 창은 사용자 키로 연 것이 아니다: 보인 뒤 잠깐 막기는 따로 본다 (아래 시험)
    st.ask_settle = std::time::Duration::ZERO;
    l.host.start(&mut st);
    (l, st)
}

fn frame_at(h: &mut PluginHost, st: &mut UiState, w: u16, ht: u16) -> String {
    h.fire_ui(st, Rect::new(0, 0, w, ht));
    crate::view::screen(st, w, ht)
}

fn frame(h: &mut PluginHost, st: &mut UiState) -> String {
    frame_at(h, st, 100, 30)
}

/// 키 하나 (App::handle_key 차례: 사용자 입력 → 옮기는 동안의 내장 떠 있는 창 → 맡아 보이는 확인 창 → 플러그인 키맵)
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

fn ch(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn last(h: &PluginHost) -> (Option<bool>, Option<String>) {
    let ok: Option<bool> = h.lua.load("return last.ok").eval().unwrap();
    let why: Option<String> = h.lua.load("return last.why").eval().unwrap();
    (ok, why)
}

/// 사용자가 누른 키로 연 확인 창 (트리 d처럼: 보인 뒤 잠깐 막기가 없다)
fn delete_by_key(st: &mut UiState, id: &str) {
    st.ask_gate.borrow_mut().user_input(true);
    st.confirm_delete(vec![id.into()]);
    st.ask_gate.borrow_mut().user_input(false);
}

fn delete(id: &str) -> Effect {
    Effect::DeleteSessions(vec![id.into()])
}

/// 맡아 다 보이는 플러그인 창이 확인 창: 엔진 최소판은 없고 키는 모두 그 창의 키맵 (묶지 않은 키는 삼킨다, 포커스와 상관없이)
#[test]
fn a_claimed_shown_window_is_the_confirm_window() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    delete_by_key(&mut st, "s-1");
    let scr = frame(h, &mut st);
    assert!(scr.contains("시험 확인 창 1 · delete") && scr.contains("제목 세션 1개 지우기"), "{scr}");
    assert!(scr.contains("둘째 없음") && scr.contains("y·Enter 지우기 · n·Esc 그만두기"), "엔진 글 안내 줄: {scr}");
    assert!(!scr.contains("┌ 세션 1개 지우기"), "맡아 보이면 엔진 최소판은 없다\n{scr}");
    assert!(st.confirm_by_plugin());
    assert_ne!(st.focus, WinName::CONFIRM, "포커스는 옮기지 않는다 (키만 그 창으로)");
    assert!(key(h, &mut st, ch('x')).is_empty() && st.confirm.is_some(), "묶지 않은 키는 삼킨다");
    assert!(key(h, &mut st, KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL)).is_empty() && st.confirm.is_some(), "Ctrl 키도");
    let e = key(h, &mut st, ch('y'));
    assert_eq!(e, vec![delete("s-1")]);
    assert_eq!(last(h), (Some(true), None));
    assert!(st.confirm.is_none());
    let scr = frame(h, &mut st);
    assert!(!scr.contains("시험 확인 창"), "답하면 플러그인이 창을 숨긴다\n{scr}");
}

/// 맡지 않았다·옛 확인 창을 맡았다·숨었다·글이 다 들어가지 않는다·맡은 뒤 오류: 엔진 최소판이 뜨고 키를 받는다. 옛 글의 창은 그리지 않는다
#[test]
fn without_a_shown_claim_the_engine_minimal_confirm_shows() {
    for mode in ["none", "old", "hide", "tall", "error", "stale"] {
        let (mut l, mut st) = host(mode);
        let h = &mut l.host;
        if mode == "stale" {
            assert!(frame(h, &mut st).contains("STALE 옛 확인 창"), "확인 창이 없을 때는 그 창도 그린다");
        }
        st.confirm_delete(vec!["s-1".into()]);
        let scr = frame(h, &mut st);
        assert!(scr.contains("┌ 세션 1개 지우기") && scr.contains("y·Enter 지우기 · n·Esc 그만두기"), "{mode}: 최소판\n{scr}");
        assert!(!scr.contains("시험 확인 창") && !scr.contains("STALE"), "{mode}: 맡아 보이지 않는 confirm 창은 그리지 않는다\n{scr}");
        assert!(!st.confirm_by_plugin(), "{mode}");
        if mode == "error" {
            assert!(st.history.iter().any(|n| n.msg.contains("일부러 낸 확인 창 오류")), "오류를 알린다");
        }
        assert_eq!(key(h, &mut st, ch('y')), vec![delete("s-1")], "{mode}: 최소판이 y를 받는다");
        if mode == "stale" {
            assert!(frame(h, &mut st).contains("STALE 옛 확인 창"), "답하면 그 창이 다시 보인다");
        }
    }
}

/// 최소판도 다 보인 뒤에만 예: 그리기 전·화면이 낮아 다 보이지 않으면 y·Enter는 받지 않고 알린다 (n·Esc는 늘 된다)
#[test]
fn the_minimal_confirm_takes_yes_only_when_fully_shown() {
    let (mut l, mut st) = host("none");
    let h = &mut l.host;
    delete_by_key(&mut st, "s-1");
    assert!(key(h, &mut st, ch('y')).is_empty() && st.confirm.is_some(), "그리기 전의 y는 답이 아니다");
    assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("다 보이지 않아")), "{:?}", st.notice);
    // 낮은 화면: 글 줄이 다 들어가지 않는다
    frame_at(h, &mut st, 100, 5);
    assert!(key(h, &mut st, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)).is_empty() && st.confirm.is_some(), "다 보이지 않으면 Enter도 아니다");
    frame(h, &mut st);
    assert_eq!(key(h, &mut st, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), vec![delete("s-1")], "다 보이면 Enter");
    // 아니오는 그리기 전에도
    delete_by_key(&mut st, "s-2");
    assert!(key(h, &mut st, ch('n')).is_empty() && st.confirm.is_none(), "n은 늘 된다");
}

/// 플러그인의 답: 사용자가 누른 키·마우스로만, 예는 지난 그림에 다 보인 그 확인 창에만. 새 확인 창으로 바뀌면 그리기 전 키는 최소판이 받는다
#[test]
fn plugin_answers_need_user_input_and_the_shown_confirm() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    st.confirm_delete(vec!["s-1".into()]);
    frame(h, &mut st);
    // 키 밖 (타이머·고리 안과 같다): 받지 않는다
    h.lua.load(r#"answer("yes")"#).exec().unwrap();
    assert!(st.confirm.is_some());
    assert_eq!(last(h).0, Some(false));
    assert!(last(h).1.is_some_and(|w| w.contains("누른 키")), "{:?}", last(h));
    // 다른 확인 창으로 바뀌었는데 아직 그리지 않았다: 키는 최소판으로 (그리기 전이라 예는 받지 않는다)
    delete_by_key(&mut st, "s-2");
    assert!(!st.confirm_by_plugin(), "지난 그림에 보인 것은 앞 확인 창");
    assert!(key(h, &mut st, ch('y')).is_empty() && st.confirm.as_ref().is_some_and(|c| c.yes == vec![delete("s-2")]));
    frame(h, &mut st);
    assert_eq!(key(h, &mut st, ch('y')), vec![delete("s-2")]);
    // 옛 번호로 답하면: 받지 않는다 (지금 확인 창이 아니다)
    st.confirm_delete(vec!["s-3".into()]);
    frame(h, &mut st);
    st.ask_gate.borrow_mut().user_input(true);
    let (ok, _): (bool, Option<String>) = h.lua.load("return porchr.confirm.answer(1, 'yes')").eval().unwrap();
    st.ask_gate.borrow_mut().user_input(false);
    assert!(!ok, "앞 확인 창 번호");
    assert!(st.confirm.is_some());
}

/// 둘째 갈래와 연 동작의 콜백 (트리의 `session.delete{ids}`): m은 둘째 갈래 + 콜백 "main_only", n은 콜백 ok = false. 둘째 갈래가 없으면 m은 그대로
#[test]
fn the_alt_branch_and_the_opening_callback() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    st.open_confirm(crate::overlay::Confirm {
        kind: "delete",
        title: " 세션 1개 지우기 ".into(),
        yes: vec![delete("m-1")],
        alt: Some(vec![Effect::DeleteSessionsKeepSubs(vec!["m-1".into()])]),
        cb: Some(7),
        ..Default::default()
    });
    let scr = frame(h, &mut st);
    assert!(scr.contains("둘째 m m,M,ㅡ") && scr.contains("y·Enter 같이 지우기 · m main만"), "{scr}");
    let e = key(h, &mut st, ch('m'));
    assert_eq!(e, vec![Effect::DeleteSessionsKeepSubs(vec!["m-1".into()]), Effect::PluginCallback { id: 7, ok: true, value: Some(serde_json::json!("main_only")) }]);
    st.open_confirm(crate::overlay::Confirm { kind: "delete", yes: vec![delete("m-2")], cb: Some(8), ..Default::default() });
    frame(h, &mut st);
    assert!(key(h, &mut st, ch('m')).is_empty() && st.confirm.is_some(), "둘째 갈래가 없으면 창은 그대로");
    assert_eq!(key(h, &mut st, ch('n')), vec![Effect::PluginCallback { id: 8, ok: false, value: None }]);
}

/// 세션을 바꾸면 확인 창은 닫히고 (세션마다 상태) 플러그인도 on_ui("confirm")으로 창을 숨긴다. 번호는 세션을 바꿔도 이어 센다
#[test]
fn switching_sessions_closes_the_confirm() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    st.confirm_delete(vec!["s-1".into()]);
    assert!(frame(h, &mut st).contains("시험 확인 창 1"));
    let info = crate::sessions::tests::info("other-0001", porchr_proto::SessionState::Idle, 1, 1);
    let mut next = st.for_session(&info);
    h.start(&mut next);
    assert!(next.confirm.is_none());
    assert!(!frame(h, &mut next).contains("시험 확인 창"), "플러그인이 숨긴다");
    next.confirm_delete(vec!["s-2".into()]);
    assert!(frame(h, &mut next).contains("시험 확인 창 2"), "번호는 이어 센다");
}

/// 사용자 키로 열지 않은 확인 창 (이어받기·보내기 충돌, 타이머가 부른 지우기): 보인 뒤 0.3초 안의 예와, 그 안에(또는 보이기 전에) 친 키 뒤 첫 예를
/// 받지 않는다 (치던 글자가 답이 되지 않게). 사용자 키로 연 확인 창(트리 d)은 바로 된다. 최소판도 플러그인 창도
#[test]
fn confirms_not_opened_by_a_key_settle_like_the_answer_pane() {
    for mode in ["claim", "none"] {
        let (mut l, mut st) = host(mode);
        let h = &mut l.host;
        st.ask_settle = std::time::Duration::from_millis(150);
        // 키 밖에서 연다 (보내기 충돌: 코어의 답으로 뜬다)
        st.prompt_conflict("보낼 글".into(), "porchr 밖에서 열려 있다".into());
        frame(h, &mut st);
        assert!(key(h, &mut st, ch('y')).is_empty() && st.confirm.is_some(), "{mode}: 막 보인 확인 창의 y는 답이 아니다");
        std::thread::sleep(std::time::Duration::from_millis(200));
        frame(h, &mut st);
        assert!(key(h, &mut st, ch('y')).is_empty() && st.confirm.is_some(), "{mode}: 잠깐 안에 친 키 뒤 첫 y도 아니다");
        assert_eq!(key(h, &mut st, ch('y')), vec![Effect::Prompt("보낼 글".into())], "{mode}: 그다음 y");
        // 사용자 키로 연 확인 창은 바로 (옛 엔진 확인 창과 같다: 트리에서 d y)
        st.ask_gate.borrow_mut().user_input(true);
        st.confirm_delete(vec!["s-1".into()]);
        st.ask_gate.borrow_mut().user_input(false);
        frame(h, &mut st);
        assert_eq!(key(h, &mut st, ch('y')), vec![delete("s-1")], "{mode}: 키로 연 확인 창");
    }
}

/// 떠 있던 확인 창을 다른 확인 창이 바꾸면, 앞 확인 창을 연 동작의 콜백은 "하지 않았다"로. 확인 창을 띄우지 못한 동작의 콜백은 떠 있던 다른 확인
/// 창에 붙지 않는다
#[test]
fn replaced_or_unopened_confirms_resolve_their_callbacks() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    h.lua.load(r#"porchr.action("session.delete", { ids = { "s-1" } }, function(ok, v) seen = tostring(ok) .. ":" .. tostring(v) end)"#).exec().unwrap();
    let e = h.drain(&mut st);
    assert!(e.is_empty() && st.confirm.as_ref().is_some_and(|c| c.cb.is_some()));
    // 보내기 충돌이 덮는다: 지우기 콜백은 하지 않았다로
    st.prompt_conflict("글".into(), "열려 있다".into());
    let e = h.drain(&mut st);
    assert!(matches!(e.as_slice(), [Effect::PluginCallback { ok: false, .. }]), "{e:?}");
    // 없는 보드 항목 지우기: 확인 창을 띄우지 못했다. 떠 있는 보내기 충돌 창에 콜백을 붙이지 않는다
    h.lua.load(r#"porchr.action("board.item.remove", { id = "없는-항목" }, function(ok) gone = ok end)"#).exec().unwrap();
    let e = h.drain(&mut st);
    assert!(matches!(e.as_slice(), [Effect::PluginCallback { ok: false, .. }]), "{e:?}");
    assert!(st.confirm.as_ref().is_some_and(|c| c.kind == "prompt_open" && c.cb.is_none()), "충돌 창은 그대로, 콜백 없음");
}

/// 맨 위 층(zindex 200 이상)의 창은 보이는 답 창을 가리지 않고 (겹치면 그동안 그리지 않는다), 확인 창은 그 위에 그린다
#[test]
fn the_top_layer_does_not_cover_the_answer_pane_or_the_confirm() {
    let mut l = crate::plugin::tests::plugin_src(
        r#"
        local b = porchr.buf.create()
        porchr.buf.set_lines(b, { "COVER 맨 위 층" })
        porchr.win.open(b, { name = "cover", float = { relative = "screen", row = 0, col = 0, width = "100%", height = "100%", zindex = 300 }, focusable = false })
        "#,
    )
    .unwrap();
    let h = &mut l.host;
    let mut st = state_with("permission", true);
    st.ask_settle = std::time::Duration::ZERO;
    h.start(&mut st);
    let scr = frame(h, &mut st);
    assert!(scr.contains("❯ 1. 허용") && !scr.contains("COVER"), "답 창과 겹치는 맨 위 층 창은 그리지 않는다\n{scr}");
    // 그리지 못한 알림 창 대신 떠 있는 새 알림 하나를 맨 아래 줄 끝에 (맡은 알림이라도)
    st.notify_gate.borrow_mut().claimed.insert(st.history.last().map_or(0, |n| n.id) + 1);
    st.warn("답 창 때문에 가린 알림");
    let scr = frame(h, &mut st);
    assert!(scr.lines().last().unwrap().contains("주의: 답 창 때문에 가린 알림"), "{scr}");
    // 요청이 없으면 그린다, 확인 창은 그 위
    let mut st = state_with("multiturn", false);
    st.ask_settle = std::time::Duration::ZERO;
    h.start(&mut st);
    assert!(frame(h, &mut st).contains("COVER"));
    delete_by_key(&mut st, "s-1");
    let scr = frame(h, &mut st);
    assert!(scr.contains("┌ 세션 1개 지우기") && scr.contains("y·Enter 지우기 · n·Esc 그만두기"), "확인 창은 맨 위 층 위에\n{scr}");
    assert_eq!(key(h, &mut st, ch('y')), vec![delete("s-1")]);
}

/// on_ui 밖(타이머·키 함수·작업·콜백)에서 맡은 뒤 오류로 끝나도 그 맡기는 버린다: 엔진 최소판이 뜬다
#[test]
fn claims_from_a_failing_timer_are_dropped() {
    let (mut l, mut st) = host("stale");
    let h = &mut l.host;
    h.lua.load(r#"porchr.on_ui("confirm", function() local c = porchr.confirm.get(); if c then porchr.timer.start(1, function() porchr.confirm.claim(c.id); error("맡고 일부러") end) end end)"#).exec().unwrap();
    st.confirm_delete(vec!["s-1".into()]);
    frame(h, &mut st);
    std::thread::sleep(std::time::Duration::from_millis(20));
    h.fire_timers(&mut st);
    assert!(st.history.iter().any(|n| n.msg.contains("맡고 일부러")));
    let scr = frame(h, &mut st);
    assert!(scr.contains("┌ 세션 1개 지우기") && !scr.contains("STALE"), "맡기를 버려 최소판\n{scr}");
    assert!(!st.confirm_by_plugin());
}

/// 사용자 키로 열지 않은 확인 창에 계속 치는 동안(답이 아닌 키마다 잠깐을 다시 잰다)은 글 속의 y·f가 답이 되지 않는다
#[test]
fn typing_on_into_a_confirm_not_opened_by_a_key_does_not_answer() {
    for mode in ["claim", "none"] {
        let (mut l, mut st) = host(mode);
        let h = &mut l.host;
        st.ask_settle = std::time::Duration::from_millis(120);
        st.prompt_conflict("보낼 글".into(), "porchr 밖에서 열려 있다".into());
        frame(h, &mut st);
        // "ix the yes": 0.3초(여기서는 0.12초)를 넘겨 이어 치는 동안의 y도 답이 아니다
        for c in "ix the yes".chars() {
            std::thread::sleep(std::time::Duration::from_millis(60));
            frame(h, &mut st);
            assert!(key(h, &mut st, ch(c)).is_empty() && st.confirm.is_some(), "{mode}: {c:?}");
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
        frame(h, &mut st);
        assert!(key(h, &mut st, ch('y')).is_empty(), "{mode}: 치다 멈춘 뒤 첫 y는 아직 (이른 키 뒤 첫 예)");
        assert_eq!(key(h, &mut st, ch('y')), vec![Effect::Prompt("보낼 글".into())], "{mode}: 그다음 y");
    }
}
