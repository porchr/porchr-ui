//! 화면 묶음 porchr-code의 which-key 창·자동완성 창·찾기 줄 시험: pickers 플러그인이 which-key 창(`which_key`)과
//! 자동완성 메뉴(`completion`)·설명 창(`completion_docs`)을, statusline 플러그인이 머리줄 자리에 찾기 줄을 그린다. 키와 상태는 엔진이다.
//! 엔진이 지키는 것(맡기·최소판)은 pick_claim_tests.rs. 옆 저장소 porchr-code(`PORCHR_CODE_DIR`)·porchr-nvim(`PORCHR_NVIM_DIR`)을 찾기대로 읽는다
use super::*;
use porchr_proto::{AvailableCommand, AvailableCommandInput};
use ratatui::layout::{Position, Rect};
use std::path::PathBuf;

fn dir(k: &str, def: &str) -> PathBuf {
    match std::env::var_os(k) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).join(def),
    }
}

fn setup(nvim: bool) -> (PluginHost, UiState) {
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.transcript.items.push(crate::model::Item::Agent { text: "바나나 바구니 바다 항목".into(), message_id: None, open: false });
    st.transcript.last_seq = 1;
    setup_with(nvim, st)
}

fn setup_with(nvim: bool, mut st: UiState) -> (PluginHost, UiState) {
    porchr_client::lang::pin(porchr_proto::Lang::Ko);
    let code = dir("PORCHR_CODE_DIR", "porchr-code");
    let cli = if nvim { vec![dir("PORCHR_NVIM_DIR", "porchr-nvim")] } else { vec![] };
    let missing = code.join("없는-설정.toml");
    let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: !nvim, cli: &cli, screen: Some(&code), config: &missing, plugins_dirs: &[] });
    assert!(found.notices.is_empty(), "{:?}", found.notices);
    let mut h = PluginHost::load(&found.plugins).expect("porchr-code를 읽어야 한다");
    h.start(&mut st);
    frame(&mut h, &mut st, 100, 30);
    (h, st)
}

/// 고리 한 번 (on_ui → 그리기): 화면 글, 터미널 커서, 버퍼
fn draw(h: &mut PluginHost, st: &mut UiState, w: u16, ht: u16) -> (String, Option<Position>, ratatui::buffer::Buffer) {
    h.fire_ui(st, Rect::new(0, 0, w, ht));
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, ht)).unwrap();
    t.draw(|f| crate::view::draw(f, st)).unwrap();
    let cur = {
        use ratatui::backend::Backend;
        t.backend_mut().get_cursor_position().ok()
    };
    let bad: Vec<&str> = st.history.iter().filter(|n| n.level >= crate::state::Level::Warn && n.msg.contains("플러그인")).map(|n| n.msg.as_str()).collect();
    assert!(bad.is_empty(), "플러그인 오류: {bad:?}");
    (crate::view::screen(st, w, ht), cur, t.backend().buffer().clone())
}

fn frame(h: &mut PluginHost, st: &mut UiState, w: u16, ht: u16) -> String {
    draw(h, st, w, ht).0
}

fn we(key: &str, label: &str, group: bool) -> crate::overlay::WhichEntry {
    crate::overlay::WhichEntry { key: key.into(), label: label.into(), group }
}

fn slash(st: &mut UiState, text: &str) {
    st.transcript.commands = vec![
        AvailableCommand { name: "compact".into(), description: "Free up context by summarizing the conversation so far.".into(), input: Some(AvailableCommandInput { hint: "<지시>".into() }), meta: None },
        AvailableCommand::named("context").with_aliases(vec!["ctx".into()]),
        AvailableCommand::named("computer-use").with_skill(true),
    ];
    st.focus = WinName::INPUT;
    st.input.clear();
    for c in text.chars() {
        st.input.insert_char(c);
    }
    st.completion_refresh();
}

/// which-key 창: 아래 오른쪽(바닥 안내 줄 위), 키 → 설명, 묶음은 +이름, 낮으면 여러 칸, 없으면 "묶인 키가 없다"
#[test]
fn which_key_window_is_the_pickers_plugin() {
    let (mut h, mut st) = setup(false);
    st.which_key = Some(crate::overlay::WhichKey { prefix: "Space".into(), entries: vec![we(",", "세션 고르기", false), we("a", "에이전트", true), we("q", "나가기", true)] });
    let scr = frame(&mut h, &mut st, 100, 20);
    assert!(scr.contains("┌ Space ") && scr.contains("└ Esc 그만두기 · BS 뒤로 "), "{scr}");
    assert!(scr.contains(", → 세션 고르기") && scr.contains("a → +에이전트") && scr.contains("q → +나가기"), "{scr}");
    // 내장 키맵의 바닥 안내 줄 위에
    let lines: Vec<&str> = scr.lines().collect();
    let bottom = lines.iter().position(|l| l.contains("└ Esc 그만두기")).unwrap();
    assert!(bottom + 1 < lines.len() && lines[bottom + 1].contains("Ctrl+Q"), "바닥 안내 줄 위\n{scr}");
    let many: Vec<_> = (b'a'..=b'p').map(|c| we(&(c as char).to_string(), "동작", false)).collect();
    st.which_key = Some(crate::overlay::WhichKey { prefix: "Space".into(), entries: many });
    let scr = frame(&mut h, &mut st, 100, 12);
    let row = scr.lines().find(|l| l.contains("a → 동작")).expect(&scr);
    assert!(row.matches("→ 동작").count() >= 2, "한 줄에 여러 칸\n{scr}");
    st.which_key = Some(crate::overlay::WhichKey { prefix: "g".into(), entries: vec![] });
    let scr = frame(&mut h, &mut st, 100, 20);
    assert!(scr.contains("묶인 키가 없다"), "{scr}");
    st.which_key = None;
    let scr = frame(&mut h, &mut st, 100, 20);
    assert!(!scr.contains("Esc 그만두기"), "닫는다\n{scr}");
}

/// 자동완성 메뉴: 커서 줄 위에 이름 첫 글자를 /에 맞춰, 고른 줄은 PmenuSel, 맞은 글자는 PmenuMatch, 아래 테두리에 고른 줄/모두.
/// 고른 줄에 잠깐 머물면 설명 창. porchr가 맡는 명령(화면 묶음의 표: `/resume`, 다른 이름 continue)은 설명 끝에 `(porchr)`, 설명 창에
/// porchr가 맡는다는 줄. 글 가운데면 스킬만과 아래 테두리 " 스킬 "
#[test]
fn completion_menu_and_docs_are_the_pickers_plugin() {
    let (mut h, mut st) = setup(false);
    slash(&mut st, "/co");
    let (scr, _, buf) = draw(&mut h, &mut st, 100, 24);
    assert!(scr.contains("/compact") && scr.contains("<지시>") && scr.contains("/context") && scr.contains("1/4"), "{scr}");
    let ours = scr.lines().find(|l| l.contains("/resume (continue)")).expect(&scr);
    assert!(ours.contains("[id or name]") && ours.contains("대화 이어받기 (Claude Code만) (porchr)"), "{ours}");
    assert!(!scr.contains("/compact ─"), "설명 창은 아직\n{scr}");
    let lines: Vec<&str> = scr.lines().collect();
    let input_row = lines.iter().position(|l| l.contains("│/co")).expect("입력창");
    let menu_row = lines.iter().position(|l| l.contains("/compact") && l.contains("<지시>")).unwrap();
    assert!(menu_row < input_row, "{scr}");
    // 고른 줄은 PmenuSel (terminal 테마: 뒤집기), 맞은 글자는 PmenuMatch (Accent 굵게)
    let row: Vec<&ratatui::buffer::Cell> = (0..100).map(|x| buf.cell((x, menu_row as u16)).unwrap()).collect();
    let s = row.iter().position(|c| c.symbol() == "/").unwrap();
    let want_match = crate::theme::hl_name("Pmenu").patch(crate::theme::hl_name("PmenuSel")).patch(crate::theme::hl_name("PmenuMatch"));
    assert_eq!(row[s + 1].modifier, want_match.add_modifier, "맞은 글자 c: {:?}", row[s + 1]);
    st.completion.as_mut().unwrap().selected_at -= crate::complete::DOCS_DELAY;
    let scr = frame(&mut h, &mut st, 100, 24);
    assert!(scr.contains("┌ /compact ─") && scr.contains("인자: <지시>"), "설명 창\n{scr}");
    // 다음 줄 (별칭이 있는 명령): 설명이 없으면 (설명 없음)과 다른 이름
    st.completion_action(crate::complete::Compl::Next);
    st.completion.as_mut().unwrap().selected_at -= crate::complete::DOCS_DELAY;
    let scr = frame(&mut h, &mut st, 100, 24);
    assert!(scr.contains("2/4") && scr.contains("┌ /computer-use ─") && scr.contains("(설명 없음)"), "{scr}");
    st.completion_action(crate::complete::Compl::Next);
    st.completion_action(crate::complete::Compl::Next);
    st.completion.as_mut().unwrap().selected_at -= crate::complete::DOCS_DELAY;
    let scr = frame(&mut h, &mut st, 100, 24);
    assert!(scr.contains("4/4") && scr.contains("┌ /resume ─") && scr.contains("porchr가 맡는다: 에이전트에 보내지 않는다") && scr.contains("다른 이름: continue"), "{scr}");
    // 글 가운데: 스킬만
    slash(&mut st, "xx /co");
    let scr = frame(&mut h, &mut st, 100, 24);
    assert!(scr.contains("/computer-use") && !scr.contains("/compact") && scr.contains("└ 스킬 "), "{scr}");
    // 닫으면 창도
    st.completion = None;
    let scr = frame(&mut h, &mut st, 100, 24);
    assert!(!scr.contains("/computer-use"), "{scr}");
    for (w, ht) in [(30, 12), (24, 8), (19, 8)] {
        slash(&mut st, "/c");
        st.completion.as_mut().unwrap().selected_at -= crate::complete::DOCS_DELAY;
        for line in frame(&mut h, &mut st, w, ht).lines() {
            assert!(unicode_width::UnicodeWidthStr::width(line) <= w as usize, "{w}x{ht} 넘친 줄: {line}");
        }
    }
}

/// 파일 후보: 기준 폴더가 세션 폴더와 다르면 위 테두리에 ` @ · 폴더 `, 좁으면 폴더 앞을 줄인다
#[test]
fn file_menu_title_is_the_pickers_plugin() {
    let (mut h, mut st) = setup(false);
    st.focus = WinName::INPUT;
    for c in "@ma".chars() {
        st.input.insert_char(c);
    }
    // 옛 코어의 CLI 후보 (경로가 셸 폴더 기준 상대): 그 폴더를 제목에
    st.file_answer = Some(crate::complete::FileAnswer { agent: true, ..crate::complete::FileAnswer::paths("s", "ma", &["main.rs"], Some("/porchr-docs/docs/deeper")) });
    st.completion_action(crate::complete::Compl::Show);
    let scr = frame(&mut h, &mut st, 80, 20);
    assert!(scr.contains("┌ @ · ./porchr-docs/docs/deeper ┐") && scr.contains("@main.rs"), "{scr}");
    let scr = frame(&mut h, &mut st, 24, 12);
    assert!(scr.contains("┌ @ · …s/docs/deeper ┐"), "좁으면 폴더 앞을 줄인다\n{scr}");
}

/// 찾기 줄: statusline이 머리줄 자리에 `/글`과 찾은 결과, 터미널 커서는 찾기 줄. 닫으면 머리줄로 돌아온다
#[test]
fn cmdline_is_the_statusline_plugin() {
    let (mut h, mut st) = setup(true);
    st.focus = WinName::INPUT;
    for c in "항목 하나 항목 둘".chars() {
        st.input.insert_char(c);
    }
    st.search_open(false, None);
    for c in "항목".chars() {
        let _ = st.cmdline_key(&KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    let (scr, cur, buf) = draw(&mut h, &mut st, 100, 30);
    let row = scr.lines().position(|l| l.starts_with("/항목")).unwrap_or_else(|| panic!("찾기 줄\n{scr}"));
    assert!(scr.lines().nth(row).unwrap().trim_end().ends_with("[1/2]"), "{scr}");
    assert_eq!(cur, Some(Position::new(5, row as u16)), "터미널 커서는 찾기 줄의 글 끝 (/ + 항목 네 칸)\n{scr}");
    let p = buf.cell((0, row as u16)).unwrap();
    assert_eq!(p.modifier, crate::theme::hl_name("CmdlinePrompt").add_modifier, "머리표는 CmdlinePrompt");
    assert!(!scr.contains("9da9") && !scr.lines().nth(row).unwrap().contains(" · idle"), "찾기 줄이 머리줄 자리를 덮는다\n{scr}");
    let _ = st.cmdline_key(&KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE));
    let scr = frame(&mut h, &mut st, 100, 30);
    assert!(scr.lines().any(|l| l.starts_with("/항목z") && l.trim_end().ends_with("[없음]")), "{scr}");
    st.cmdline = None;
    let (scr, cur, _) = draw(&mut h, &mut st, 100, 30);
    assert!(!scr.lines().any(|l| l.starts_with("/항목")), "{scr}");
    assert!(scr.lines().any(|l| l.contains(" · idle") || l.contains("idle")), "머리줄로 돌아온다\n{scr}");
    assert_ne!(cur.map(|c| c.y), Some(row as u16), "터미널 커서는 찾기 줄 자리에 남지 않는다");
}

/// 답 창에 포커스가 있으면 which-key 창은 그 위에 뜬다 (porchr-ui는 포커스가 있는 답 창을 떠 있는 창 위에 다시 그린다: 그 밑에 숨지 않게)
#[test]
fn which_key_stays_above_a_focused_answer_pane() {
    let mut st = crate::view::tests::state_with("permission", true);
    st.ask_settle = std::time::Duration::ZERO;
    let (mut h, mut st) = setup_with(true, st);
    let _ = frame(&mut h, &mut st, 100, 30);
    assert_eq!(st.focus, WinName::PERMISSION, "요청이 오면 답 창으로");
    st.which_key = Some(crate::overlay::WhichKey { prefix: "<leader>".into(), entries: (b'a'..=b'h').map(|c| we(&(c as char).to_string(), "동작", false)).collect() });
    let scr = frame(&mut h, &mut st, 100, 30);
    let ask_top = st.panels.borrow().win(WinName::PERMISSION).map(|w| w.rect.y).expect("답 창");
    let lines: Vec<&str> = scr.lines().collect();
    let bottom = lines.iter().position(|l| l.contains("└ Esc 그만두기")).unwrap_or_else(|| panic!("which-key 창이 보여야 한다\n{scr}"));
    assert!((bottom as u16) < ask_top, "답 창(맨 위 {ask_top}) 위에 (아래 테두리 {bottom})\n{scr}");
    assert!(scr.contains("a → 동작") && scr.contains("h → 동작"), "{scr}");
}

/// 긴 찾기 글은 커서가 보이게 앞을 자르되 글자 모음 단위로 (NFD 한글이 모음 가운데서 시작하지 않게)
#[test]
fn long_cmdline_scrolls_by_grapheme() {
    let (mut h, mut st) = setup(true);
    st.focus = WinName::INPUT;
    st.search_open(false, None);
    // NFD 한글 "한"(ᄒ ᅡ ᆫ) 60자: 120칸이라 머리줄 폭을 넘는다
    for c in "\u{1112}\u{1161}\u{11AB}".repeat(60).chars() {
        let _ = st.cmdline_key(&KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    let scr = frame(&mut h, &mut st, 100, 30);
    let line = scr.lines().find(|l| l.starts_with('/')).unwrap_or_else(|| panic!("찾기 줄\n{scr}"));
    let second = line.chars().nth(1).unwrap();
    assert!(!matches!(second, '\u{1161}' | '\u{11AB}'), "보이는 첫 글자가 모음 가운데: {line:?}");
}
