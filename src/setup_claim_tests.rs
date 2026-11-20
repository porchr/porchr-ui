//! 처음 실행 창의 맡기·엔진이 지키는 것·최소판 시험 (로드맵 UP-6c2, setup_api.rs, ADR-0024·0039): 화면 플러그인이 이름이 setup인 Lua 창으로
//! 지금 창을 맡아 다 보이면 그 창이 처음 실행 창이고 키는 모두 그 창으로 간다. 아니면 엔진의 최소판(색 없이)이 뜨고 그 창은 그리지 않는다.
//! 답은 지난 그림에 다 보인 창에만, 사용자가 누른 키로만, 치던 글 뒤의 첫 답은 받지 않는다
use super::*;
use crate::view::tests::state_with;
use ratatui::layout::Rect;

/// 시험 처음 실행 창 플러그인: 창이 뜨면 setup 창에 번호·답들을 보이고 (`mode`에 따라) 맡는다. 1~3은 고르기, Enter는 답, Esc는 닫기,
/// Up은 위 줄, x는 받지 않는 키
const PLUGIN: &str = r#"
  mode = mode or "claim"
  last = {}
  pick = nil
  local b = porchr.buf.create()
  porchr.win.open(b, { name = "setup", float = { relative = "screen", anchor = "upper", width = 60, height = "content", zindex = 60 },
    border = "single", title = " 시험 처음 실행 창 ", focusable = false })
  porchr.win.hide("setup", mode ~= "stale")
  porchr.buf.set_lines(b, { "STALE 옛 처음 실행 창" })
  porchr.on_ui("setup", function()
    local s = porchr.setup.get()
    if not s then
      if mode ~= "stale" then porchr.win.hide("setup", true) end
      pick = nil
      return
    end
    if mode == "stale" then return end
    if seen ~= s.id then pick, seen = nil, s.id end
    local lines = { "시험 처음 실행 창 " .. s.id .. " · " .. s.agent .. (s.auto and " · 켤 때" or "") }
    for i, c in ipairs(s.choices) do lines[#lines + 1] = i .. ". " .. c.choice .. (c.current and " (지금)" or "") .. (c.warning and (" ! " .. c.warning.title) or "") end
    if mode == "tall" then for i = 1, 40 do lines[#lines + 1] = "긴 줄 " .. i end end
    porchr.buf.set_lines(b, lines)
    porchr.win.hide("setup", false)
    if mode == "claim" or mode == "tall" or mode == "error" then porchr.setup.claim(s.id) end
    if mode == "old" then porchr.setup.claim(s.id - 1) end
    if mode == "error" then error("일부러 낸 처음 실행 창 오류") end
  end)
  local function choose(i) pick = i end
  for i = 1, 3 do porchr.keymap.set("normal", tostring(i), function() choose(i) end, { win = "setup" }) end
  porchr.keymap.set("normal", "<Up>", function() pick = math.max((pick or 2) - 1, 1) end, { win = "setup" })
  porchr.keymap.set("normal", "<CR>", function()
    local s = porchr.setup.get()
    if not (s and pick) then return end
    last.ok, last.why = porchr.setup.answer(s.id, s.choices[pick].choice)
  end, { win = "setup" })
  porchr.keymap.set("normal", "<Esc>", function()
    local s = porchr.setup.get()
    if s then porchr.setup.close(s.id) end
  end, { win = "setup" })
  ANSWER_NOW = function(choice)
    local s = porchr.setup.get()
    last.ok, last.why = porchr.setup.answer(s.id, choice)
  end
"#;

fn host(mode: &str) -> (crate::plugin::tests::Loaded, UiState) {
    let mut l = crate::plugin::tests::plugin_src(&format!("mode = \"{mode}\"\n{PLUGIN}")).expect("읽기");
    let mut st = state_with("multiturn", false);
    st.ask_settle = std::time::Duration::ZERO;
    l.host.start(&mut st);
    (l, st)
}

fn frame_at(h: &mut PluginHost, st: &mut UiState, w: u16, ht: u16) -> String {
    h.fire_ui(st, Rect::new(0, 0, w, ht));
    crate::view::screen(st, w, ht)
}

fn frame(h: &mut PluginHost, st: &mut UiState) -> String {
    frame_at(h, st, 100, 40)
}

/// 키 하나 (App::handle_key 차례: 사용자 입력 → 처음 실행 창(엔진 최소판) → 맡아 보이는 처음 실행 창 → 플러그인 키맵)
fn key(h: &mut PluginHost, st: &mut UiState, k: KeyEvent) -> Vec<Effect> {
    st.ask_gate.borrow_mut().user_input(true);
    let e = match st.overlay_key(&k) {
        Some(e) => e,
        None if st.setup_by_plugin() => h.setup_key(&k, st),
        None if st.confirm_by_plugin() => h.confirm_key(&k, st),
        None => h.on_key(&k, st),
    };
    st.ask_gate.borrow_mut().user_input(false);
    e
}

fn ch(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn code(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

fn last(h: &PluginHost) -> (Option<bool>, Option<String>) {
    let ok: Option<bool> = h.lua.load("return last.ok").eval().unwrap();
    let why: Option<String> = h.lua.load("return last.why").eval().unwrap();
    (ok, why)
}

fn show(st: &mut UiState, auto: bool, by_user: bool) {
    st.setup_show(crate::setup::tests::info(None), auto, by_user);
}

fn set(choice: &str) -> Vec<Effect> {
    vec![Effect::SetupSet("claude".into(), choice.into())]
}

/// 맡아 다 보이는 플러그인 창이 처음 실행 창: 엔진 최소판은 없고 키는 모두 그 창의 키맵 (묶지 않은 키는 삼킨다)
#[test]
fn a_claimed_shown_window_is_the_first_run_window() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    show(&mut st, true, false);
    let scr = frame(h, &mut st);
    assert!(scr.contains("시험 처음 실행 창 1 · claude · 켤 때") && scr.contains("3. bypass"), "{scr}");
    assert!(!scr.contains("┌ 처음 실행 · 권한 모드"), "맡아 보이면 엔진 최소판은 없다\n{scr}");
    assert!(st.setup_by_plugin());
    assert!(key(h, &mut st, KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL)).is_empty() && st.setup.open, "묶지 않은 키는 삼킨다");
    key(h, &mut st, code(KeyCode::Up));
    assert!(key(h, &mut st, ch('2')).is_empty());
    assert_eq!(key(h, &mut st, code(KeyCode::Enter)), set("auto"));
    assert_eq!(last(h), (Some(true), None));
    assert!(!st.setup.open, "답하면 닫힌다");
    let scr = frame(h, &mut st);
    assert!(!scr.contains("시험 처음 실행 창"), "닫히면 플러그인도 숨긴다\n{scr}");
}

/// 치던 글이 답이 되지 않게: 창이 받지 않은 키 뒤의 첫 답은 받지 않는다 (숫자는 풀지 않고, ↑는 푼다)
#[test]
fn typing_before_enter_is_not_an_answer() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    show(&mut st, true, false);
    frame(h, &mut st);
    for c in "fix ".chars() {
        key(h, &mut st, ch(c));
    }
    key(h, &mut st, ch('3'));
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty(), "… 3⏎: 3이 bypass를 골랐어도 답이 아니다");
    assert!(st.setup.open && last(h).0 == Some(false) && last(h).1.is_some_and(|m| m.contains("치던")), "{:?}", last(h));
    assert_eq!(key(h, &mut st, code(KeyCode::Enter)), set("bypass"), "다시 Enter면 답");
    // 고르지 않은 Enter는 막기를 풀지 않는다: "abc⏎3⏎"의 둘째 Enter도 답이 아니다
    show(&mut st, true, false);
    frame(h, &mut st);
    for c in "abc".chars() {
        key(h, &mut st, ch(c));
    }
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty(), "고른 줄이 없다");
    key(h, &mut st, ch('3'));
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty() && st.setup.open, "치던 글 뒤의 Enter");
    // ↑로 고르면 풀린다
    show(&mut st, false, true);
    frame(h, &mut st);
    key(h, &mut st, ch('x'));
    key(h, &mut st, code(KeyCode::Up));
    assert_eq!(key(h, &mut st, code(KeyCode::Enter)), set("manual"));
}

/// 사용자 키가 아닌 답(타이머·이벤트 함수)은 받지 않는다. 다 보이기 전(그리기 전)의 답도
#[test]
fn answers_only_from_user_keys_after_it_is_shown() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    show(&mut st, true, false);
    h.fire_ui(&mut st, Rect::new(0, 0, 100, 40));
    st.ask_gate.borrow_mut().user_input(true);
    let _ = h.lua.load(r#"ANSWER_NOW("auto")"#).exec();
    st.ask_gate.borrow_mut().user_input(false);
    assert!(last(h).1.is_some_and(|m| m.contains("다 보이지 않아")), "그리기 전: {:?}", last(h));
    frame(h, &mut st);
    let _ = h.lua.load(r#"ANSWER_NOW("auto")"#).exec();
    assert!(last(h).1.is_some_and(|m| m.contains("사용자가 누른")), "사용자 키가 아니면: {:?}", last(h));
    assert!(st.setup.open);
    // 보기 전에 친 키도 가드를 건다: 새 창은 보이기 전 키를 받으면 다음 답을 한 번 막는다
    show(&mut st, false, true);
    let id = st.setup.id;
    st.setup_gate.borrow_mut().key(id, crate::setup_api::KeyKind::BoundOther);
    frame(h, &mut st);
    key(h, &mut st, ch('1'));
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty(), "보이기 전에 친 키 뒤 첫 답");
    assert_eq!(key(h, &mut st, code(KeyCode::Enter)), set("manual"));
}

/// 맡지 않았다·옛 창을 맡았다·오류·글이 다 들어가지 않는다·옛 글(맡지 않은 채 보이는 창): 엔진 최소판, 그 창은 그리지 않는다
#[test]
fn without_a_fitting_claimed_window_the_engine_draws_the_minimal_one() {
    for mode in ["none", "old", "error", "tall", "stale"] {
        let (mut l, mut st) = host(mode);
        let h = &mut l.host;
        show(&mut st, true, false);
        let scr = frame_at(h, &mut st, 100, 30);
        assert!(scr.contains("┌ 처음 실행 · 권한 모드 ") && scr.contains("3. bypass  bypass 설명"), "{mode}: 최소판\n{scr}");
        assert!(!scr.contains("시험 처음 실행 창") && !scr.contains("STALE"), "{mode}: 그 창은 그리지 않는다\n{scr}");
        assert!(!st.setup_by_plugin(), "{mode}");
        // 최소판의 키 (엔진): 숫자로 고르고 Enter
        key(h, &mut st, ch('2'));
        assert_eq!(key(h, &mut st, code(KeyCode::Enter)), set("auto"), "{mode}");
        assert!(!st.setup.open);
    }
}

/// 최소판은 색이 없다 (테두리·제목은 굵게, 테마와 상관없이). 낮아서 셋이 다 보이지 않으면 Esc만
#[test]
fn minimal_window_has_no_colors_and_takes_only_esc_when_too_small() {
    let (mut l, mut st) = host("none");
    let h = &mut l.host;
    show(&mut st, true, false);
    h.fire_ui(&mut st, Rect::new(0, 0, 100, 30));
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    term.draw(|f| crate::view::draw(f, &mut st)).unwrap();
    let buf = term.backend().buffer().clone();
    let scr = crate::view::screen(&mut st, 100, 30);
    let row = scr.lines().position(|l| l.contains("┌ 처음 실행 · 권한 모드")).expect("제목 줄") as u16;
    let title_cells: Vec<_> = (0..100).map(|x| &buf[(x, row)]).filter(|c| c.symbol() != " ").collect();
    assert!(title_cells.iter().all(|c| c.fg == ratatui::style::Color::Reset && c.bg == ratatui::style::Color::Reset), "제목 줄은 색 없이");
    assert!(title_cells.iter().any(|c| c.modifier.contains(ratatui::style::Modifier::BOLD)), "제목은 굵게");
    // 낮은 화면: 셋과 경고가 다 들어가지 않으면 Esc만 (고른 줄이 있어도 답하지 못한다)
    let scr = frame_at(h, &mut st, 100, 6);
    assert!(scr.contains("창이 작아서") && st.setup.too_small, "{scr}");
    key(h, &mut st, ch('3'));
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty() && st.setup.open);
    key(h, &mut st, code(KeyCode::Esc));
    assert!(!st.setup.open, "Esc는 된다");
}

/// 플러그인·타이머가 연 창(사용자 키로도 켤 때도 아닌 때): 보인 뒤 잠깐은 답을 받지 않는다 (답 창·확인 창과 같다). 그 잠깐 안의 키는 창에 넘기지
/// 않는다 (로드맵 UP-7: 보지 못한 숫자가 고른 줄을 옮겨 두면 그 뒤 Enter 둘로 답이 됐다), 그 뒤 첫 답도 막는다
#[test]
fn a_window_not_opened_by_the_user_settles_first() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    st.ask_settle = std::time::Duration::from_millis(80);
    show(&mut st, false, false);
    frame(h, &mut st);
    key(h, &mut st, ch('1'));
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty(), "막 보였다");
    assert_eq!(last(h).0, None, "잠깐 안의 1은 창에 가지 않는다 (고른 줄 없음)");
    std::thread::sleep(std::time::Duration::from_millis(100));
    frame(h, &mut st);
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty(), "고른 줄이 없다");
    key(h, &mut st, ch('1'));
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty(), "잠깐 안에 친 키 뒤의 첫 답");
    assert_eq!(key(h, &mut st, code(KeyCode::Enter)), set("manual"));
}

/// 닫기(Esc)는 늘 된다: 아무것도 기억하지 않는다. 닫힌 창·바뀐 창의 답은 받지 않는다
#[test]
fn close_always_works_and_stale_answers_are_dropped() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    show(&mut st, true, false);
    frame(h, &mut st);
    assert!(key(h, &mut st, code(KeyCode::Esc)).is_empty());
    assert!(!st.setup.open, "Esc로 닫는다");
    // 바뀐 창: 옛 번호의 답은 엔진이 버린다
    show(&mut st, false, true);
    frame(h, &mut st);
    let old = st.setup.id;
    show(&mut st, false, true);
    frame(h, &mut st);
    assert!(st.setup_answered(old, "auto").is_empty() && st.setup.open, "옛 창의 답");
    assert!(st.setup_answered(st.setup.id, "없는-답").is_empty() && st.setup.open, "창이 보이지 않은 답");
}

/// 엔진 최소판도 0.3초 안에 막은 답 뒤에 막기를 다시 건다 (플러그인 창과 같다: 그 뒤 Enter 하나로 정해지지 않게)
#[test]
fn minimal_window_rearms_after_a_refused_answer_in_the_settle_time() {
    let (mut l, mut st) = host("none");
    let h = &mut l.host;
    st.ask_settle = std::time::Duration::from_millis(80);
    show(&mut st, false, false);
    frame(h, &mut st);
    key(h, &mut st, ch('3'));
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty(), "막 보였다");
    assert_eq!(st.setup.cursor, None, "잠깐 안의 3은 최소판에도 가지 않는다 (bypass를 고르지 않는다)");
    std::thread::sleep(std::time::Duration::from_millis(100));
    frame(h, &mut st);
    key(h, &mut st, ch('3'));
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty(), "잠깐 안의 키(3, Enter) 뒤 첫 답");
    assert_eq!(key(h, &mut st, code(KeyCode::Enter)), set("bypass"));
}

/// 같은 창이 플러그인 창 ↔ 최소판으로 바뀌어 보이면 다시 재고 첫 답을 막는다 (둘은 고른 줄을 따로 갖는다). 최소판으로 바뀌면 최소판의 고른 줄은 빈다
#[test]
fn switching_between_the_plugin_window_and_the_minimal_one_blocks_the_next_answer() {
    let (mut l, mut st) = host("claim");
    let h = &mut l.host;
    show(&mut st, true, false);
    frame(h, &mut st);
    key(h, &mut st, ch('3'));
    h.lua.load(r#"porchr.win.hide("setup", true)"#).exec().unwrap();
    let scr = frame(h, &mut st);
    let picked = scr.lines().any(|l| l.contains("❯ 1.") || l.contains("❯ 2.") || l.contains("❯ 3."));
    assert!(scr.contains("┌ 처음 실행 · 권한 모드") && !picked, "최소판, 고른 줄 없음\n{scr}");
    key(h, &mut st, ch('1'));
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty(), "바뀐 뒤 첫 답");
    assert!(st.history.iter().any(|n| n.msg.contains("다시 그려져")), "{:?}", st.history.last());
    // 다시 플러그인 창으로 (그 창은 3을 고른 채): 첫 답은 막는다
    h.lua.load(r#"porchr.win.hide("setup", false)"#).exec().unwrap();
    frame(h, &mut st);
    assert!(st.setup_by_plugin());
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty() && st.setup.open, "플러그인 창으로 바뀐 뒤 첫 답");
    assert_eq!(key(h, &mut st, code(KeyCode::Enter)), set("bypass"), "보고 다시 Enter");
}

/// 화면 플러그인의 답은 그 플러그인 창이 다 보였을 때만 (최소판이 보인 창에는 받지 않는다). 최소판은 꾸밈 없는 Enter만 답
#[test]
fn plugin_answers_need_the_plugin_window_and_the_minimal_takes_only_a_plain_enter() {
    let (mut l, mut st) = host("none");
    let h = &mut l.host;
    show(&mut st, true, false);
    frame(h, &mut st);
    st.ask_gate.borrow_mut().user_input(true);
    let _ = h.lua.load(r#"ANSWER_NOW("auto")"#).exec();
    st.ask_gate.borrow_mut().user_input(false);
    assert!(last(h).1.is_some_and(|m| m.contains("다 보이지 않아")) && st.setup.open, "최소판이 보인 창: {:?}", last(h));
    key(h, &mut st, ch('2'));
    assert!(key(h, &mut st, KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT)).is_empty() && st.setup.open, "Shift+Enter는 답이 아니다");
    assert!(key(h, &mut st, code(KeyCode::Enter)).is_empty(), "받지 않은 키(Shift+Enter) 뒤 첫 답");
    assert_eq!(key(h, &mut st, code(KeyCode::Enter)), set("auto"));
}
