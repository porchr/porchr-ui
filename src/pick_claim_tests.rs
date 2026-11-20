//! which-key 창·자동완성 창·찾기 줄의 읽기와 맡기 시험 (로드맵 UP-6b, pickers_api.rs, ADR-0039): 화면 플러그인이 `porchr.keys.pending()`·
//! `porchr.completion()`·`porchr.cmdline()`으로 읽어 그리고 `claim(rev, win)`으로 맡으면 엔진은 그리지 않는다. 지금 것을 맡은 창이 보이지
//! 않으면(맡지 않았다·숨음·오류·옛 rev) 엔진이 그린다. 찾기 줄을 맡은 창은 포커스가 없어도 터미널 커서를 갖는다
use super::*;
use crate::view::tests::state_with;
use ratatui::layout::{Position, Rect};

/// 시험 플러그인: 자동완성 메뉴는 떠 있는 창 `completion`(화면 위쪽), 찾기 줄은 떠 있는 창 `cmdbox`. `mode`에 따라 맡는다
const PLUGIN: &str = r#"
  mode = mode or "claim"
  log = {}
  local mb = porchr.buf.create()
  porchr.win.open(mb, { name = "completion", float = { relative = "screen", row = 1, col = 1, width = 40, height = "content", zindex = 40 },
    border = "single", focusable = false })
  porchr.win.hide("completion", true)
  local hb = porchr.buf.create()
  porchr.win.open(hb, { name = "cmdbox", float = { relative = "screen", row = 0, col = 50, width = 30, height = 1, zindex = 45 }, focusable = false })
  porchr.win.hide("cmdbox", true)
  porchr.on_ui("keys", function(ev)
    local p = porchr.keys.pending()
    log.keys = ev.pending and (ev.pending.prefix .. " " .. #ev.pending.items .. " " .. ev.pending.items[1].key .. " " .. ev.pending.items[1].desc
      .. " " .. tostring(ev.pending.items[1].group) .. " / " .. p.prefix) or "none"
  end)
  porchr.on_ui("completion", function()
    local c = porchr.completion()
    if not c then
      porchr.win.hide("completion", true)
      log.compl = "none"
      return
    end
    local e = c.items[1]
    log.compl = c.kind .. " " .. #c.items .. " sel " .. tostring(c.selected) .. " top " .. c.top .. " max " .. c.max_rows .. " kw "
      .. c.keyword_width .. " " .. e.label .. " m " .. table.concat(e.matched, ",") .. " hint " .. tostring(e.hint) .. " docs "
      .. tostring(c.docs and c.docs.scroll) .. " anchor " .. tostring(c.anchor and (c.anchor.col .. "," .. c.anchor.row .. "," .. tostring(c.anchor.first_row)))
    log.rev = c.rev
    porchr.buf.set_lines(mb, { "PLUGIN MENU " .. e.label })
    porchr.win.hide("completion", mode == "hide")
    if mode == "top" then porchr.win.set_config("completion", { float = { relative = "screen", row = 1, col = 1, width = 40, height = "content", zindex = 250 } }) end
    if mode == "empty" then porchr.buf.set_lines(mb, {}) end
    if mode == "error" then error("일부러 낸 메뉴 오류") end
    if mode == "old" then porchr.completion.claim(c.rev - 1, "completion") end
    if mode == "claim" or mode == "hide" or mode == "top" or mode == "empty" then porchr.completion.claim(c.rev, "completion") end
  end)
  porchr.on_ui("cmdline", function()
    local c = porchr.cmdline()
    if not c then
      porchr.win.hide("cmdbox", true)
      porchr.win.set_term_cursor("cmdbox", nil)
      log.cmd = "none"
      return
    end
    log.cmd = c.prompt .. c.text .. " cur " .. c.cursor .. " found " .. tostring(c.found and (c.found.index .. "/" .. c.found.total)) .. " inc " .. tostring(c.incsearch)
    porchr.buf.set_lines(hb, { "PLUGIN CMD " .. c.prompt .. c.text })
    porchr.win.set_term_cursor("cmdbox", 0, 11 + 1 + #c.text)
    porchr.win.hide("cmdbox", false)
    if mode == "claim" then porchr.cmdline.claim(c.rev, "cmdbox") end
  end)
"#;

fn host(mode: &str) -> (crate::plugin::tests::Loaded, UiState) {
    let mut l = crate::plugin::tests::plugin_src(&format!("mode = \"{mode}\"\n{PLUGIN}")).expect("읽기");
    let mut st = state_with("multiturn", false);
    l.host.start(&mut st);
    (l, st)
}

/// 고리 한 번 (on_ui → 그리기): 화면 글과 터미널 커서
fn frame(h: &mut PluginHost, st: &mut UiState) -> (String, Option<Position>) {
    h.fire_ui(st, Rect::new(0, 0, 100, 30));
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    let mut cur = None;
    t.draw(|f| {
        crate::view::draw(f, st);
    })
    .unwrap();
    {
        use ratatui::backend::Backend;
        if let Ok(p) = t.backend_mut().get_cursor_position() {
            cur = Some(p);
        }
    }
    let scr = crate::view::screen(st, 100, 30);
    (scr, cur)
}

fn log(h: &PluginHost, k: &str) -> String {
    h.lua.load(format!("return tostring(log.{k})")).eval().unwrap()
}

fn slash_menu(st: &mut UiState) {
    use porchr_proto::{AvailableCommand, AvailableCommandInput};
    st.transcript.commands = vec![
        AvailableCommand { name: "compact".into(), description: "Free up context".into(), input: Some(AvailableCommandInput { hint: "<지시>".into() }), meta: None },
        AvailableCommand::named("context"),
    ];
    st.focus = WinName::INPUT;
    st.input.clear();
    for c in "/co".chars() {
        st.input.insert_char(c);
    }
    st.completion_refresh();
}

/// which-key: 엔진이 정한 다음 키 목록을 on_ui("keys")의 pending과 porchr.keys.pending()으로 (닫히면 nil)
#[test]
fn keys_pending_reaches_the_plugin() {
    let (mut l, mut st) = host("claim");
    let _ = frame(&mut l, &mut st);
    assert_eq!(log(&l, "keys"), "none", "처음에는 없다");
    st.which_key = Some(crate::overlay::WhichKey {
        prefix: "<leader>".into(),
        entries: vec![
            crate::overlay::WhichEntry { key: "q".into(), label: "나가기".into(), group: true },
            crate::overlay::WhichEntry { key: "e".into(), label: "세션 트리".into(), group: false },
        ],
    });
    let _ = frame(&mut l, &mut st);
    assert_eq!(log(&l, "keys"), "<leader> 2 q 나가기 true / <leader>");
    st.which_key = None;
    let _ = frame(&mut l, &mut st);
    assert_eq!(log(&l, "keys"), "none", "닫히면 nil");
}

/// 자동완성: 맡아 보이면 엔진은 메뉴를 그리지 않는다. 메뉴 자리는 이 프레임의 입력창 커서
#[test]
fn claimed_completion_menu_is_the_plugin_window() {
    let (mut l, mut st) = host("claim");
    let _ = frame(&mut l, &mut st);
    slash_menu(&mut st);
    let (scr, _) = frame(&mut l, &mut st);
    assert!(scr.contains("PLUGIN MENU compact"), "{scr}");
    assert!(!scr.contains("<지시>"), "맡아 보이면 엔진 메뉴는 없다\n{scr}");
    let lg = log(&l, "compl");
    assert!(lg.starts_with("slash 2 sel 1 top 1 max 10 kw 3 compact m 1,2 hint <지시> docs nil anchor "), "{lg}");
    // 메뉴 자리 = 입력창 안 커서 칸 (입력창 첫 글 줄)
    let a = st.compl_anchor.expect("자리");
    let (row, col) = (a.cursor.1 as usize, a.cursor.0 as usize);
    let line = scr.lines().nth(row).unwrap();
    assert!(line.contains("/co"), "커서 줄은 입력창 글 줄 {row}: {line}\n{scr}");
    assert!(a.first_row && lg.ends_with(&format!("anchor {col},{row},true")), "{lg}");
    // 설명 창이 뜰 때가 되면 다시 알린다
    st.completion.as_mut().unwrap().selected_at -= crate::complete::DOCS_DELAY;
    let _ = frame(&mut l, &mut st);
    assert!(log(&l, "compl").contains(" docs 0 "), "{}", log(&l, "compl"));
    // 닫으면 nil, 창을 숨긴다
    st.completion = None;
    let (scr, _) = frame(&mut l, &mut st);
    assert_eq!(log(&l, "compl"), "none");
    assert!(!scr.contains("PLUGIN MENU"), "{scr}");
}

/// 지금 메뉴를 맡은 창이 보이지 않으면 엔진이 그린다: 맡지 않음·숨음·옛 rev·오류로 끝난 함수의 맡기
#[test]
fn unclaimed_completion_menu_is_drawn_by_the_engine() {
    for mode in ["noclaim", "hide", "old", "error"] {
        let (mut l, mut st) = host(mode);
        let _ = frame(&mut l, &mut st);
        slash_menu(&mut st);
        let (scr, _) = frame(&mut l, &mut st);
        assert!(scr.contains("<지시>"), "{mode}: 엔진 메뉴\n{scr}");
    }
    // 맡던 창이 다음 메뉴를 맡지 않으면 그 창은 그리지 않고 엔진 메뉴 (옛 메뉴가 엔진 메뉴 위에 남지 않게)
    let (mut l, mut st) = host("claim");
    let _ = frame(&mut l, &mut st);
    slash_menu(&mut st);
    let (scr, _) = frame(&mut l, &mut st);
    assert!(scr.contains("PLUGIN MENU") && !scr.contains("<지시>"), "{scr}");
    l.lua.load("mode = 'noclaim'").exec().unwrap();
    st.completion_action(crate::complete::Compl::Next);
    let (scr, _) = frame(&mut l, &mut st);
    assert!(!scr.contains("PLUGIN MENU") && scr.contains("<지시>"), "맡지 않은 창은 그리지 않는다\n{scr}");
}

/// 찾기 줄: 맡아 보이면 엔진은 그리지 않고, 맡은 창이 놓은 터미널 커서를 쓴다 (포커스가 없는 창이어도)
#[test]
fn claimed_cmdline_owns_the_terminal_cursor() {
    let (mut l, mut st) = host("claim");
    let _ = frame(&mut l, &mut st);
    // 입력창에서 연 찾기 줄 (대화 창은 본문 버퍼가 있는 조작에서만 연다)
    st.focus = WinName::INPUT;
    st.search_open(false, None);
    for c in "항목".chars() {
        let _ = st.cmdline_key(&KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    let (scr, cur) = frame(&mut l, &mut st);
    assert!(scr.contains("PLUGIN CMD /항목"), "{scr}");
    let lg = log(&l, "cmd");
    assert!(lg.starts_with("/항목 cur 6 found ") && lg.ends_with(" inc true"), "{lg}");
    assert_eq!(cur, Some(Position::new(50 + 11 + 1 + 6, 0)), "맡은 창이 놓은 터미널 커서\n{scr}");
    assert!(!scr.lines().any(|l| l.starts_with("/항목")), "엔진 찾기 줄은 없다\n{scr}");
    st.cmdline = None;
    let (scr, _) = frame(&mut l, &mut st);
    assert_eq!(log(&l, "cmd"), "none");
    assert!(!scr.contains("PLUGIN CMD"), "{scr}");
    // 맡지 않으면 엔진 찾기 줄 (머리줄 자리)
    let (mut l, mut st) = host("noclaim");
    let _ = frame(&mut l, &mut st);
    st.focus = WinName::INPUT;
    st.search_open(false, None);
    let _ = st.cmdline_key(&KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    let (scr, cur) = frame(&mut l, &mut st);
    let row = scr.lines().position(|l| l.starts_with("/x")).unwrap_or_else(|| panic!("엔진 찾기 줄\n{scr}"));
    assert_eq!(cur, Some(Position::new(2, row as u16)), "엔진 찾기 줄의 커서\n{scr}");
}

/// 글 칸이 없는 창(테두리만), 답을 기다리는 동안의 맨 위 층 창(보이는 답 창과 겹치면 그리지 않는다)은 메뉴를 보인 것으로 치지 않는다 (검토 R3)
#[test]
fn menu_in_an_empty_or_top_layer_window_is_not_shown() {
    let (mut l, mut st) = host("empty");
    let _ = frame(&mut l, &mut st);
    slash_menu(&mut st);
    let (scr, _) = frame(&mut l, &mut st);
    assert!(scr.contains("<지시>"), "글 칸이 없는 창: 엔진 메뉴\n{scr}");
    let mut l = crate::plugin::tests::plugin_src(&format!("mode = \"top\"\n{PLUGIN}")).expect("읽기");
    let mut st = state_with("permission", true);
    l.host.start(&mut st);
    let _ = frame(&mut l, &mut st);
    slash_menu(&mut st);
    let (scr, _) = frame(&mut l, &mut st);
    assert!(scr.contains("<지시>"), "답을 기다리는 동안 맨 위 층 창: 엔진 메뉴\n{scr}");
    // 기다리는 요청이 없으면 맨 위 층 창도 보인 것
    let (mut l, mut st) = host("top");
    let _ = frame(&mut l, &mut st);
    slash_menu(&mut st);
    let (scr, _) = frame(&mut l, &mut st);
    assert!(scr.contains("PLUGIN MENU") && !scr.contains("<지시>"), "{scr}");
}

/// 설명 창을 보일 때는 고리 처음에 한 번 정한다: on_ui와 그리기 사이에 시각이 지나도 그 고리의 맡기는 그대로 (검토 R1)
#[test]
fn docs_time_is_settled_once_per_loop() {
    let (mut l, mut st) = host("claim");
    let _ = frame(&mut l, &mut st);
    slash_menu(&mut st);
    let _ = frame(&mut l, &mut st);
    // 설명 창 때 바로 앞에서 고리를 돌고, 그 때가 지난 뒤에 그린다
    st.completion.as_mut().unwrap().selected_at = std::time::Instant::now() - crate::complete::DOCS_DELAY + std::time::Duration::from_millis(30);
    l.fire_ui(&mut st, Rect::new(0, 0, 100, 30));
    std::thread::sleep(std::time::Duration::from_millis(40));
    let scr = crate::view::screen(&mut st, 100, 30);
    assert!(scr.contains("PLUGIN MENU") && !scr.contains("<지시>"), "그 고리는 맡은 메뉴 그대로\n{scr}");
    assert!(st.completion.as_ref().unwrap().docs_deadline().is_some(), "설명 창 때에 다시 깨어난다");
    let _ = frame(&mut l, &mut st);
    assert!(log(&l, "compl").contains(" docs 0 "), "다음 고리에 설명 창: {}", log(&l, "compl"));
}
