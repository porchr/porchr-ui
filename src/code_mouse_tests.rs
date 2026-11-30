//! 마우스 시험 (mouse.rs): 화면 묶음 porchr-code (+ porchr-nvim)을 읽고 그린 화면의 칸으로 마우스 이벤트를 넣는다
use super::code_lists_tests::T;
use super::*;
use crate::model::Item;
use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind as K};
use std::time::{Duration, Instant};

fn agent(t: &str) -> Item {
    Item::Agent { text: t.into(), message_id: None, open: false }
}

/// 마우스 이벤트 하나를 넣고 다시 그린다
fn mouse(t: &mut T, kind: K, (x, y): (u16, u16), now: Instant) -> Vec<Effect> {
    let ev = MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::NONE };
    let mut e = crate::mouse::handle(&mut t.st, Some(&mut t.h), &ev, now);
    t.frame();
    e.append(&mut t.effects);
    e
}

/// 누르고 떼기
fn click(t: &mut T, at: (u16, u16), now: Instant) -> Vec<Effect> {
    let mut e = mouse(t, K::Down(MouseButton::Left), at, now);
    e.extend(mouse(t, K::Up(MouseButton::Left), at, now));
    e
}

/// 화면 글이 처음 보이는 칸 (`skip`째 글자, 넓은 글자는 두 칸)
fn cell(screen: &str, text: &str, skip: usize) -> (u16, u16) {
    for (y, line) in screen.lines().enumerate() {
        if let Some(i) = line.find(text) {
            let at = i + text.char_indices().nth(skip).map(|(b, _)| b).unwrap_or(0);
            return (crate::wrap::str_width(&line[..at]) as u16, y as u16);
        }
    }
    panic!("{text} 없음\n{screen}");
}

fn body_selection(st: &UiState) -> Option<String> {
    st.body.visual_text()
}

fn with_transcript(items: Vec<Item>) -> UiState {
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.transcript.items = items;
    st
}

#[test]
fn nvim_click_puts_the_cursor_and_drag_stays_in_visual() {
    let mut t = T::new(true, None, with_transcript(vec![agent("alpha beta gamma delta"), agent("second block 둘째 줄")]));
    let scr = t.frame();
    let now = Instant::now();
    let b = cell(&scr, "beta", 0);
    click(&mut t, b, now);
    assert_eq!(t.st.focus, WinName::TRANSCRIPT, "누른 창으로");
    assert_eq!(t.h.mode.as_deref(), Some("normal"));
    assert_eq!(&t.st.body.text()[t.st.body.cursor()..t.st.body.cursor() + 4], "beta", "누른 글자로 글자 커서");
    // 끌기: 누른 글자부터 뗀 글자까지 VISUAL로 남는다 (놓아도 그대로), y로 복사
    let later = now + Duration::from_secs(1);
    let g = cell(&scr, "gamma", 4);
    mouse(&mut t, K::Down(MouseButton::Left), b, later);
    assert!(t.st.body.visual().is_none(), "누르기만으로는 고르지 않는다");
    mouse(&mut t, K::Drag(MouseButton::Left), (b.0 + 2, b.1), later);
    mouse(&mut t, K::Drag(MouseButton::Left), g, later);
    mouse(&mut t, K::Up(MouseButton::Left), g, later);
    assert_eq!(t.h.mode.as_deref(), Some("visual"), "끌어 고르면 visual 모드");
    assert_eq!(body_selection(&t.st).as_deref(), Some("beta gamma"));
    let e = t.press("y");
    assert_eq!(e, vec![Effect::Copy("beta gamma".into())], "y로 복사 (porchr-nvim은 클립보드에도)");
    assert_eq!(t.h.mode.as_deref(), Some("normal"));
    // 한글 넓은 글자 둘째 칸을 눌러도 그 글자
    let k = cell(&scr, "둘째", 1);
    click(&mut t, (k.0 + 1, k.1), later + Duration::from_secs(1));
    assert_eq!(&t.st.body.text()[t.st.body.cursor()..t.st.body.cursor() + 3], "째");
    // visual에서 누르면 고르기는 끝나고 normal (nvim과 같다)
    t.press("v");
    assert_eq!(t.h.mode.as_deref(), Some("visual"));
    click(&mut t, b, later + Duration::from_secs(2));
    assert_eq!(t.h.mode.as_deref(), Some("normal"));
    assert!(t.st.body.visual().is_none());
}

#[test]
fn nvim_input_double_click_word_triple_click_line_and_insert_leaves_on_transcript() {
    let mut t = T::new(true, None, with_transcript(vec![agent("본문 글")]));
    t.press("ihello wide 세계 world<Esc>");
    let scr = t.frame();
    let now = Instant::now();
    let w = cell(&scr, "world", 2);
    click(&mut t, w, now);
    assert_eq!(t.st.focus, WinName::INPUT);
    assert_eq!(&t.st.input.text()[t.st.input.cursor()..], "rld", "입력창을 누르면 그 글자로");
    // 두 번: 낱말 (visual), 세 번: 줄 (V-LINE)
    let later = now + Duration::from_secs(1);
    let s = cell(&scr, "세계", 0);
    click(&mut t, s, later);
    click(&mut t, s, later + Duration::from_millis(100));
    assert_eq!(t.h.mode.as_deref(), Some("visual"));
    let (a, b, _) = t.st.input.visual_range().unwrap();
    assert_eq!(&t.st.input.text()[a..b], "세계", "두 번 누르면 낱말");
    click(&mut t, s, later + Duration::from_millis(200));
    assert_eq!(t.h.mode.as_deref(), Some("vline"), "세 번 누르면 줄");
    // 넷째는 다시 한 번 (고르기 끝)
    click(&mut t, s, later + Duration::from_millis(300));
    assert_eq!(t.h.mode.as_deref(), Some("normal"));
    // 줄 끝 너머를 누르면 끝 글자 (normal)
    click(&mut t, (w.0 + 30, w.1), later + Duration::from_secs(1));
    assert_eq!(&t.st.input.text()[t.st.input.cursor()..], "d");
    // INSERT에서 대화 창을 누르면 normal로 (글자 커서), 입력창을 누르면 INSERT 그대로 그 자리
    t.press("i");
    assert_eq!(t.h.mode.as_deref(), Some("insert"));
    click(&mut t, w, later + Duration::from_secs(2));
    assert_eq!(t.h.mode.as_deref(), Some("insert"), "입력창을 누르면 INSERT 그대로");
    assert_eq!(&t.st.input.text()[t.st.input.cursor()..], "rld");
    let body = cell(&scr, "본문", 0);
    click(&mut t, body, later + Duration::from_secs(3));
    assert_eq!((t.st.focus, t.h.mode.as_deref()), (WinName::TRANSCRIPT, Some("normal")), "INSERT에서 대화 창을 누르면 normal");
}

#[test]
fn modeless_drag_copies_on_release_and_click_picks_the_block() {
    let mut t = T::new(false, None, with_transcript(vec![agent("첫 블록"), agent("alpha beta gamma"), agent("끝 블록")]));
    let scr = t.frame();
    let now = Instant::now();
    let b = cell(&scr, "beta", 0);
    let g = cell(&scr, "gamma", 4);
    mouse(&mut t, K::Down(MouseButton::Left), b, now);
    mouse(&mut t, K::Drag(MouseButton::Left), g, now);
    assert_eq!(body_selection(&t.st).as_deref(), Some("beta gamma"), "끄는 동안 고른 곳이 보인다");
    let e = mouse(&mut t, K::Up(MouseButton::Left), g, now);
    assert_eq!(e, vec![Effect::Copy("beta gamma".into())], "놓을 때 클립보드로");
    assert!(t.st.body.visual().is_none(), "고르기는 남지 않는다");
    assert!(t.notices().iter().any(|n| n == "고른 글을 복사했다 (10자)"), "{:?}", t.notices());
    assert_eq!(t.st.register.text, "beta gamma");
    assert_eq!((t.st.focus, t.st.selected), (WinName::TRANSCRIPT, 1), "누른 블록을 고른다");
    // 누르기만 하면 복사하지 않는다
    let first = cell(&scr, "첫 블록", 0);
    assert!(click(&mut t, first, now + Duration::from_secs(1)).is_empty());
    assert_eq!(t.st.selected, 0);
    // 두 번 누르면 낱말을 골라 복사
    let later = now + Duration::from_secs(2);
    click(&mut t, g, later);
    let e = click(&mut t, g, later + Duration::from_millis(50));
    assert_eq!(e, vec![Effect::Copy("gamma".into())]);
}

#[test]
fn wheel_moves_the_focus_and_scrolls_by_mousescroll() {
    let lines: Vec<String> = (1..=60).map(|i| format!("줄 {i:02}")).collect();
    let items = vec![agent(&lines.join("\n\n"))];
    for nvim in [true, false] {
        let mut t = T::new(nvim, None, with_transcript(items.clone()));
        let scr = t.frame();
        assert_eq!(t.st.focus, WinName::INPUT);
        let (x, y) = cell(&scr, "줄", 0);
        let top = t.st.body_view().top;
        assert!(top > 0, "넘치는 대화 (맨 아래를 보인다)");
        mouse(&mut t, K::ScrollUp, (x, y), Instant::now());
        assert_eq!(t.st.focus, WinName::TRANSCRIPT, "nvim={nvim}: 바퀴는 마우스 밑 창으로 포커스");
        assert_eq!(t.st.body_view().top, top - 3, "nvim={nvim}: 한 칸에 세 줄");
        t.h.mousescroll = 1;
        mouse(&mut t, K::ScrollUp, (x, y), Instant::now());
        assert_eq!(t.st.body_view().top, top - 4, "nvim={nvim}: porchr.opt.mousescroll = 1");
        // 위로 굴려 둔 동안 새 글이 와도 그 자리
        if let Item::Agent { text, .. } = &mut t.st.transcript.items[0] {
            text.push_str("\n\n새 글");
        }
        t.frame();
        assert_eq!(t.st.body_view().top, top - 4, "nvim={nvim}: 위로 굴려 둔 동안은 그 자리");
        // 가로 바퀴는 버린다
        mouse(&mut t, K::ScrollLeft, (x, y), Instant::now());
        assert_eq!(t.st.body_view().top, top - 4);
        // 맨 아래까지 굴리면 다시 따라간다
        t.h.mousescroll = 50;
        mouse(&mut t, K::ScrollDown, (x, y), Instant::now());
        let bottom = t.st.body_view().top;
        if let Item::Agent { text, .. } = &mut t.st.transcript.items[0] {
            text.push_str("\n\n더 새 글");
        }
        t.frame();
        if !nvim {
            assert_eq!(t.st.body_view().top, bottom + 2, "블록 단위: 맨 아래로 오면 다시 새 글을 따라간다");
        }
        // 0이면 바퀴로 넘기지 않는다
        t.h.mousescroll = 0;
        let now_top = t.st.body_view().top;
        mouse(&mut t, K::ScrollUp, (x, y), Instant::now());
        assert_eq!(t.st.body_view().top, now_top);
    }
}

#[test]
fn plugin_windows_get_buttons_clicks_drag_release_and_engine_windows_get_other_buttons() {
    let mut t = T::new(true, Some("mouse"), with_transcript(vec![agent("본문 글")]));
    let scr = t.frame();
    let state = |t: &mut T| -> String { t.frame().lines().filter(|l| l.contains("ev=") || l.contains("tev=") || l.contains("focus=")).collect::<Vec<_>>().join("\n") };
    let now = Instant::now();
    let two = cell(&scr, "item two", 0);
    mouse(&mut t, K::Down(MouseButton::Right), two, now);
    assert!(state(&mut t).contains("ev=right/press/1@1"), "{}", state(&mut t));
    assert_eq!(t.st.focus.name(), "mlist", "어느 단추로 눌러도 그 창으로");
    let three = cell(&scr, "item three", 0);
    let later = now + Duration::from_secs(1);
    click(&mut t, three, later);
    click(&mut t, three, later + Duration::from_millis(10));
    assert!(state(&mut t).contains("ev=left/press/2@2 up=release@2"), "{}", state(&mut t));
    // 끌기는 누른 창에 (창 밖이면 가장 가까운 줄)
    mouse(&mut t, K::Down(MouseButton::Left), three, later + Duration::from_secs(1));
    mouse(&mut t, K::Drag(MouseButton::Left), (three.0, three.1 + 20), later + Duration::from_secs(1));
    assert!(state(&mut t).contains("up=drag@4"), "{}", state(&mut t));
    mouse(&mut t, K::Up(MouseButton::Left), (three.0, three.1 + 20), later + Duration::from_secs(1));
    // 엔진 창의 on_click: 엔진이 쓰지 않는 단추만
    let body = cell(&scr, "본문", 0);
    mouse(&mut t, K::Down(MouseButton::Middle), body, later + Duration::from_secs(2));
    assert!(state(&mut t).contains("tev=middle@"), "{}", state(&mut t));
    assert_eq!(t.st.focus, WinName::TRANSCRIPT);
    click(&mut t, body, later + Duration::from_secs(3));
    assert!(state(&mut t).contains("tev=middle@"), "왼쪽 단추는 엔진이 쓴다: {}", state(&mut t));
}

#[test]
fn press_cancels_pending_keys_and_click_outside_closes_a_picker() {
    let mut t = T::new(true, None, with_transcript(vec![agent("본문 글")]));
    let scr = t.frame();
    t.press("d");
    assert!(t.h.op.is_some(), "연산자를 기다린다");
    click(&mut t, cell(&scr, "본문", 0), Instant::now());
    assert!(t.h.op.is_none() && t.st.showcmd.is_none(), "누르면 누르는 중인 키를 버린다");
    // 떠 있는 고르기 창 밖을 누르면 닫히고 누른 창으로 (그 플러그인이 포커스가 나간 것을 보고 닫는다)
    t.press("<Esc>");
    t.run("theme.pick");
    assert!(super::code_lists_tests::list_window(&t.h).is_some(), "테마 고르기 창");
    let body = cell(&t.frame(), "본문", 0);
    click(&mut t, body, Instant::now() + Duration::from_secs(1));
    t.frame();
    assert!(super::code_lists_tests::list_window(&t.h).is_none(), "고르기 창 밖을 누르면 닫힌다");
    assert_eq!(t.st.focus, WinName::TRANSCRIPT, "누른 창으로");
}

#[test]
fn list_window_click_moves_the_cursor_and_double_click_chooses() {
    let mut t = T::new(true, None, with_transcript(vec![agent("본문 글")]));
    t.h.lua
        .load(r#"porchr.ui.select({ "사과", "배", "포도" }, { prompt = "과일" }, function(item, i) PICKED = tostring(item) .. ":" .. tostring(i) end)"#)
        .exec()
        .unwrap();
    let scr = t.frame();
    let now = Instant::now();
    click(&mut t, cell(&scr, "포도", 0), now);
    assert!(t.h.lua.globals().get::<Option<String>>("PICKED").unwrap().is_none(), "한 번은 커서만");
    assert!(t.frame().contains("❯ 포도"), "누른 줄로 커서\n{}", t.frame());
    let scr = t.frame();
    let b = cell(&scr, "배", 0);
    click(&mut t, b, now + Duration::from_secs(1));
    click(&mut t, b, now + Duration::from_secs(1));
    assert_eq!(t.h.lua.globals().get::<String>("PICKED").unwrap(), "배:2", "두 번 누르면 고르기 (Enter와 같다)");
}
