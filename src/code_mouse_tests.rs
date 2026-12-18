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
fn mouse(t: &mut T, kind: K, at: (u16, u16), now: Instant) -> Vec<Effect> {
    mouse_mods(t, kind, at, KeyModifiers::NONE, now)
}

/// Shift·Alt·Ctrl이 실린 마우스 이벤트
fn mouse_mods(t: &mut T, kind: K, (x, y): (u16, u16), modifiers: KeyModifiers, now: Instant) -> Vec<Effect> {
    let ev = MouseEvent { kind, column: x, row: y, modifiers };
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
    st.transcript.items = crate::tracked::TrackedVec::from(items);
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
    assert_eq!(t.st.focus, WinName::INPUT, "오른쪽 단추는 넘기기만 (포커스 그대로)");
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
    assert_eq!(t.st.focus.name(), "mlist", "왼쪽 단추로 누르면 그 창으로");
    // 바퀴는 넘긴 뒤 on_click에도 (kind = wheel)
    mouse(&mut t, K::ScrollDown, three, later + Duration::from_secs(1));
    assert!(state(&mut t).contains("up=wheel@"), "{}", state(&mut t));
    let body = cell(&scr, "본문", 0);
    mouse(&mut t, K::Down(MouseButton::Middle), body, later + Duration::from_secs(2));
    assert!(state(&mut t).contains("tev=middle@"), "{}", state(&mut t));
    assert_eq!(t.st.focus.name(), "mlist", "가운데 단추는 넘기기만 (포커스 그대로)");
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

#[test]
fn insert_double_click_selects_the_word_and_right_click_changes_nothing() {
    let mut t = T::new(true, None, with_transcript(vec![agent("본문 글")]));
    t.press("ihello world foo.bar");
    assert_eq!(t.h.mode.as_deref(), Some("insert"));
    let scr = t.frame();
    let now = Instant::now();
    // INSERT에서 visual로 들어가도 누른 글자의 낱말 (Esc처럼 한 칸 앞으로 가지 않는다)
    let w = cell(&scr, "world", 0);
    click(&mut t, w, now);
    click(&mut t, w, now);
    let (a, b, _) = t.st.input.visual_range().unwrap();
    assert_eq!(&t.st.input.text()[a..b], "world");
    let bar = cell(&scr, "bar", 0);
    click(&mut t, bar, now + Duration::from_secs(1));
    assert_eq!(t.h.mode.as_deref(), Some("insert"), "visual에서 누르면 그 앞 모드(INSERT)로 (입력창이라 INSERT 그대로)");
    assert_eq!(&t.st.input.text()[t.st.input.cursor()..], "bar");
    click(&mut t, bar, now + Duration::from_secs(2));
    click(&mut t, bar, now + Duration::from_secs(2));
    let (a, b, _) = t.st.input.visual_range().unwrap();
    assert_eq!(&t.st.input.text()[a..b], "bar", "foo.bar의 b를 두 번: bar");
}

#[test]
fn right_and_middle_buttons_keep_focus_mode_and_pending_keys() {
    let mut t = T::new(true, None, with_transcript(vec![agent("본문 글")]));
    t.press("iabc");
    let scr = t.frame();
    let body = cell(&scr, "본문", 0);
    let cur = t.st.input.cursor();
    mouse(&mut t, K::Down(MouseButton::Right), body, Instant::now());
    mouse(&mut t, K::Down(MouseButton::Middle), body, Instant::now());
    assert_eq!((t.st.focus, t.h.mode.as_deref(), t.st.input.cursor()), (WinName::INPUT, Some("insert"), cur), "INSERT 그대로, 커서도");
    t.press("<Esc>v");
    assert_eq!(t.h.mode.as_deref(), Some("visual"));
    mouse(&mut t, K::Down(MouseButton::Right), body, Instant::now());
    assert_eq!(t.h.mode.as_deref(), Some("visual"), "고르기도 그대로");
    t.press("<Esc>d");
    mouse(&mut t, K::Down(MouseButton::Middle), body, Instant::now());
    assert!(t.h.op.is_some(), "누르는 중인 키도 그대로");
}

#[test]
fn block_unit_wheel_skips_blank_rows_and_a_clicked_block_stays_when_text_arrives() {
    let items: Vec<Item> = (1..=30).map(|i| agent(&format!("블록 {i:02}"))).collect();
    let mut t = T::new(false, None, with_transcript(items));
    t.st.set_focus(WinName::TRANSCRIPT);
    t.st.selected = 0;
    let scr = t.frame();
    assert_eq!(t.st.body_view().top, 0, "첫 블록이 보이게");
    let at = cell(&scr, "블록 01", 0);
    // 블록 한 줄 + 사이 빈 줄: 세 줄 내리면 맨 위 줄이 빈 줄이다. 고른 블록은 보이는 첫 블록 (그 빈 줄의 앞 블록이 아니다)
    mouse(&mut t, K::ScrollDown, at, Instant::now());
    let scr = t.frame();
    assert_eq!(t.st.body_view().top, 3);
    assert_eq!(t.st.selected, 2, "보이는 첫 블록\n{scr}");
    assert!(scr.contains("▌ 블록 03"), "{scr}");
    // 맨 아래로 굴리면 따라간다. 거기서 위쪽 블록을 누르면 새 글이 와도 그 블록 그대로 (밀어내지 않는다)
    t.h.mousescroll = 100;
    mouse(&mut t, K::ScrollDown, at, Instant::now());
    let scr = t.frame();
    let top_block = scr.lines().find(|l| l.contains("블록 ")).unwrap().trim().trim_start_matches('▌').trim().to_string();
    let p = cell(&scr, &top_block, 0);
    click(&mut t, p, Instant::now() + Duration::from_secs(1));
    let picked = t.st.selected;
    for i in 31..=40 {
        t.st.transcript.items.push(agent(&format!("블록 {i:02}")));
    }
    let scr = t.frame();
    assert_eq!(t.st.selected, picked, "누른 블록 그대로");
    assert!(scr.contains(&format!("▌ {top_block}")), "누른 블록이 보인다\n{scr}");
}

#[test]
fn drag_past_the_edge_scrolls_and_word_drag_extends() {
    let lines: Vec<String> = (1..=40).map(|i| format!("줄{i:02} 낱말")).collect();
    let mut t = T::new(true, None, with_transcript(vec![agent(&lines.join("\n\n"))]));
    let scr = t.frame();
    let now = Instant::now();
    let r = t.st.text_rects.iter().find(|(n, _)| *n == WinName::TRANSCRIPT).unwrap().1;
    let top = t.st.body_view().top;
    // 글 칸의 글이 있는 첫 줄 (블록 여백 2칸 뒤)
    let y = (r.y..r.y + r.height).find(|y| !scr.lines().nth(*y as usize).unwrap_or("").trim().is_empty()).unwrap();
    let p = (r.x + 2, y);
    mouse(&mut t, K::Down(MouseButton::Left), p, now);
    assert_eq!(t.st.focus, WinName::TRANSCRIPT);
    mouse(&mut t, K::Drag(MouseButton::Left), (p.0, r.y.saturating_sub(1)), now);
    mouse(&mut t, K::Drag(MouseButton::Left), (p.0 + 1, r.y.saturating_sub(1)), now);
    assert!(t.st.body_view().top < top, "창 위로 끌면 위로 넘어간다 ({top} → {})", t.st.body_view().top);
    assert_eq!(t.h.mode.as_deref(), Some("visual"));
    mouse(&mut t, K::Up(MouseButton::Left), (p.0 + 1, r.y.saturating_sub(1)), now);
    t.press("<Esc>");
    // 두 번 누른 낱말에서 앞으로 끌면 낱말 처음부터
    let scr = t.frame();
    let w = cell(&scr, "낱말", 1);
    let later = now + Duration::from_secs(1);
    click(&mut t, w, later);
    mouse(&mut t, K::Down(MouseButton::Left), w, later);
    assert_eq!(body_selection(&t.st).as_deref(), Some("낱말"));
    let below = (w.0, w.1 + 2);
    mouse(&mut t, K::Drag(MouseButton::Left), below, later);
    let sel = body_selection(&t.st).unwrap();
    assert!(sel.starts_with("낱말\n\n줄"), "낱말 처음부터 늘린다: {sel:?}");
    // 끄는 동안 글이 다시 그려져도 (앞 글이 줄었다) 패닉하지 않는다
    if let Item::Agent { text, .. } = &mut t.st.transcript.items[0] {
        *text = text.replacen("줄01 낱말\n\n", "", 1);
    }
    t.frame();
    mouse(&mut t, K::Drag(MouseButton::Left), (w.0, w.1 + 1), later);
    mouse(&mut t, K::Up(MouseButton::Left), (w.0, w.1 + 1), later);
}

/// 끌어 고르는 중 창 밖에 멈춰 두어도 (이벤트가 더 오지 않아도) 타이머로 계속 넘기며 고르기를 늘린다 (porchr#34 1)
#[test]
fn drag_held_past_the_edge_keeps_scrolling_on_the_timer() {
    let lines: Vec<String> = (1..=60).map(|i| format!("줄{i:02} 낱말")).collect();
    for nvim in [true, false] {
        let mut t = T::new(nvim, None, with_transcript(vec![agent(&lines.join("\n\n"))]));
        t.frame();
        let now = Instant::now();
        let r = t.st.text_rects.iter().find(|(n, _)| *n == WinName::TRANSCRIPT).unwrap().1;
        // 처음 줄부터 보이게 바퀴로 올린다 (새 글을 따라가 끝에 있다)
        for _ in 0..60 {
            mouse(&mut t, K::ScrollUp, (r.x + 2, r.y + 1), now);
        }
        assert_eq!(t.st.wins.view(WinName::TRANSCRIPT).top, 0);
        let scr = t.frame();
        let y = (r.y..r.y + r.height).find(|y| !scr.lines().nth(*y as usize).unwrap_or("").trim().is_empty()).unwrap();
        let p = (r.x + 2, y);
        mouse(&mut t, K::Down(MouseButton::Left), p, now);
        mouse(&mut t, K::Drag(MouseButton::Left), (p.0, r.y + 1), now);
        assert_eq!(t.st.mouse.deadline(), None, "창 안에서는 타이머가 없다");
        // 창 바로 아래 칸: 곧바로 한 줄, 그 뒤로는 SCROLL_EVERY마다
        let below = (p.0, r.y + r.height);
        mouse(&mut t, K::Drag(MouseButton::Left), below, now);
        let top1 = t.st.wins.view(WinName::TRANSCRIPT).top;
        assert!(top1 > 0, "창 밑으로 나가면 곧바로 넘긴다 (nvim={nvim})");
        let due = t.st.mouse.deadline().expect("창 밖이면 타이머");
        assert_eq!(due, now + crate::mouse::SCROLL_EVERY);
        // 밖에서 움직인 이벤트는 때가 되기 전에는 넘기지 않는다
        mouse(&mut t, K::Drag(MouseButton::Left), (p.0 + 1, below.1), now);
        assert_eq!(t.st.wins.view(WinName::TRANSCRIPT).top, top1, "때 전의 이벤트는 넘기지 않는다 (nvim={nvim})");
        // 이벤트 없이 타이머만: 한 줄씩 넘기며 고른 글이 늘어난다
        let sel1 = body_selection(&t.st).unwrap_or_default();
        let mut at = due;
        for _ in 0..3 {
            crate::mouse::autoscroll(&mut t.st, Some(&mut t.h), at);
            t.frame();
            at += crate::mouse::SCROLL_EVERY;
        }
        let top2 = t.st.wins.view(WinName::TRANSCRIPT).top;
        assert_eq!(top2, top1 + 3, "타이머마다 한 줄 (nvim={nvim})");
        let sel2 = body_selection(&t.st).unwrap_or_default();
        assert!(sel2.len() > sel1.len() && sel2.starts_with(&sel1[..sel1.len().min(4)]), "고르기가 늘어난다 (nvim={nvim}): {sel1:?} → {sel2:?}");
        // 때가 안 됐으면 아무것도 하지 않는다
        crate::mouse::autoscroll(&mut t.st, Some(&mut t.h), at - Duration::from_millis(1));
        assert_eq!(t.st.wins.view(WinName::TRANSCRIPT).top, top2);
        // 멀리(창 밑 4칸) 두면 한 번에 4줄
        let far = (p.0, r.y + r.height + 3);
        mouse(&mut t, K::Drag(MouseButton::Left), far, at);
        assert_eq!(t.st.wins.view(WinName::TRANSCRIPT).top, top2 + 4, "멀수록 빠르게 (nvim={nvim})");
        // 끝까지 넘기면 타이머가 멈춘다
        for _ in 0..100 {
            let Some(due) = t.st.mouse.deadline() else { break };
            crate::mouse::autoscroll(&mut t.st, Some(&mut t.h), due);
            t.frame();
        }
        assert_eq!(t.st.mouse.deadline(), None, "넘길 것이 없으면 멈춘다 (nvim={nvim})");
        let sel = body_selection(&t.st).unwrap_or_default();
        assert!(sel.contains("줄59 낱말\n\n줄"), "끝 줄까지 고른다 (nvim={nvim}): {:?}", sel.chars().rev().take(20).collect::<String>());
        // 다시 창 안으로 오면 멈추고, 놓으면 끝
        mouse(&mut t, K::Drag(MouseButton::Left), (p.0, r.y + 1), at);
        assert_eq!(t.st.mouse.deadline(), None);
        // 위로 나간 채 처음 실행 창이 뜨면(마우스를 받지 않아 놓기가 오지 않는다) 넘기지 않고 멈춘다
        mouse(&mut t, K::Drag(MouseButton::Left), (p.0, r.y.saturating_sub(1)), at);
        let (due, top) = (t.st.mouse.deadline().expect("창 밖이면 타이머"), t.st.wins.view(WinName::TRANSCRIPT).top);
        t.st.setup.open = true;
        crate::mouse::autoscroll(&mut t.st, Some(&mut t.h), due);
        assert_eq!((t.st.mouse.deadline(), t.st.wins.view(WinName::TRANSCRIPT).top), (None, top), "처음 실행 창이 떠 있는 동안은 멈춘다 (nvim={nvim})");
        t.st.setup.open = false;
        mouse(&mut t, K::Drag(MouseButton::Left), below, at);
        mouse(&mut t, K::Up(MouseButton::Left), below, at);
        assert_eq!(t.st.mouse.deadline(), None, "놓으면 타이머가 없다 (nvim={nvim})");
    }
}

#[test]
fn input_click_maps_wrapped_rows() {
    let mut t = T::new(true, None, with_transcript(vec![agent("본문")]));
    let long = format!("{}끝말", "가".repeat(60));
    t.press(&format!("i{long}<Esc>"));
    let scr = t.frame();
    let r = t.st.text_rects.iter().find(|(n, _)| *n == WinName::INPUT).unwrap().1;
    // 한 줄에 넓은 글자 r.width/2개: 둘째 화면 줄 첫 칸은 그다음 글자
    let per = (r.width / 2) as usize;
    click(&mut t, (r.x, r.y + 1), Instant::now());
    assert_eq!(t.st.input.cursor(), per * "가".len(), "둘째 화면 줄 첫 글자\n{scr}");
    // 첫 줄 끝 너머(감긴 줄)를 누르면 그 줄 끝 글자
    click(&mut t, (r.x + r.width - 1, r.y), Instant::now() + Duration::from_secs(1));
    assert_eq!(t.st.input.cursor(), (per - 1) * "가".len());
}

#[test]
fn picker_wheel_moves_the_cursor_and_a_scrolled_session_picker_keeps_its_rows() {
    let mut t = T::new(true, None, with_transcript(vec![agent("본문 글")]));
    let items: Vec<String> = (1..=40).map(|i| format!("항목{i:02}")).collect();
    let lua_items = items.iter().map(|i| format!("{i:?}")).collect::<Vec<_>>().join(", ");
    t.h.lua.load(format!(r#"porchr.ui.select({{ {lua_items} }}, {{ prompt = "목록" }}, function(item) PICKED = item end)"#)).exec().unwrap();
    let scr = t.frame();
    let at = cell(&scr, "항목01", 0);
    mouse(&mut t, K::ScrollDown, at, Instant::now());
    assert!(t.frame().contains("❯ 항목04"), "바퀴 한 칸에 세 줄 (커서)\n{}", t.frame());
    t.press("<Esc>");
    // 세션이 넘치는 세션 고르기 창: 아래로 넘긴 뒤 위쪽 줄을 두 번 누르면 그 세션 (첫 누르기로 목록이 밀리지 않는다)
    t.st.sessions.set_all((1..=40).map(|i| crate::sessions::tests::info(&format!("{i:02}aaaaaa-x"), porchr_proto::SessionState::Idle, i, i)).collect());
    t.run("session.pick");
    t.press("<C-d><C-d><C-d><C-d><C-d><C-d>");
    let scr = t.frame();
    let line = scr.lines().filter(|l| l.contains("aaaaaa")).nth(1).unwrap().to_string();
    let id = line.split_whitespace().find(|w| w.contains("aaaaaa")).unwrap().to_string();
    let p = cell(&scr, &id, 0);
    let now = Instant::now() + Duration::from_secs(5);
    let effects = { let mut e = click(&mut t, p, now); e.extend(click(&mut t, p, now)); e };
    assert!(effects.iter().any(|e| matches!(e, Effect::SwitchSession(s) if s.starts_with(&id[..2]))), "누른 세션으로: {id} {effects:?}\n{scr}");
}

#[test]
fn wheel_back_to_the_bottom_keeps_following_and_a_short_wheel_keeps_the_clicked_cursor() {
    // 블록 단위: 위로 굴렸다가 맨 아래로 굴리면 새 블록이 한 화면 넘게 와도 따라간다 (바퀴가 고른 블록은 밀려나도 된다)
    let items: Vec<Item> = (1..=40).map(|i| agent(&format!("블록 {i:02}"))).collect();
    let mut t = T::new(false, None, with_transcript(items));
    let scr = t.frame();
    let at = cell(&scr, "블록", 0);
    mouse(&mut t, K::ScrollUp, at, Instant::now());
    t.h.mousescroll = 100;
    mouse(&mut t, K::ScrollDown, at, Instant::now());
    for i in 41..=100 {
        t.st.transcript.items.push(agent(&format!("블록 {i:03}")));
        t.frame();
    }
    let v = t.st.body_view();
    assert_eq!(v.top, t.st.body.rows.len() - v.height, "맨 아래를 따라간다");
    assert!(t.frame().contains("블록 100"));
    // nvim: 화면에 다 드는 짧은 대화에서 누른 뒤 아래로 굴려도 누른 자리 그대로 (끝에 닿은 바퀴가 아니다)
    let mut t = T::new(true, None, with_transcript(vec![agent("alpha beta gamma"), agent("끝 블록")]));
    let scr = t.frame();
    let b = cell(&scr, "beta", 0);
    click(&mut t, b, Instant::now());
    let cur = t.st.body.cursor();
    mouse(&mut t, K::ScrollDown, b, Instant::now());
    assert_eq!(t.st.body.cursor(), cur, "누른 자리 그대로");
}

#[test]
fn wheel_where_nothing_takes_the_focus_only_drops_keys() {
    let mut t = T::new(true, None, with_transcript(vec![agent("본문 글")]));
    t.frame();
    t.press("d");
    // 창이 없는 칸 (화면 밖 줄)
    let below = t.ht + 5;
    mouse(&mut t, K::ScrollDown, (0, below), Instant::now());
    assert!(t.h.op.is_none(), "창이 없는 곳에서 굴려도 누르는 중인 키를 버린다");
    t.run("theme.pick");
    assert!(super::code_lists_tests::list_window(&t.h).is_some());
    let hdr = t.frame().lines().count() as u16 - 1;
    mouse(&mut t, K::ScrollDown, (1, hdr), Instant::now());
    t.frame();
    assert!(super::code_lists_tests::list_window(&t.h).is_some(), "포커스를 받는 것이 없는 곳에서 굴리면 아무것도 하지 않는다 (고르기 창 그대로)");
}

// ---- 링크 칸 클릭 (porchr#37) ----

const LINKS: &str = "보기 [설치 안내](https://example.com/install) 끝\n\n| 이름 | 곳 |\n|---|---|\n| 표 | [표 링크](https://example.com/table) |";

fn opened(url: &str) -> Option<Effect> {
    Some(Effect::Open(url.into()))
}

fn has_open(e: &[Effect]) -> bool {
    e.iter().any(|e| matches!(e, Effect::Open(_)))
}

/// 링크 칸을 끌지 않고 한 번 누르면 두 번 누르기 시간 뒤에 연다 (그사이 같은 칸을 이어 누르면 열지 않는다). 누른 칸의 커서 놓기·블록 고르기는 그대로
#[test]
fn link_click_opens_after_the_double_click_time() {
    use crate::mouse::{open_link, MULTI_CLICK};
    for nvim in [true, false] {
        let mut t = T::new(nvim, None, with_transcript(vec![agent("첫 블록"), agent(LINKS)]));
        t.st.link_term = crate::linkopen::Term::Plain;
        let scr = t.frame();
        let now = Instant::now();
        let at = cell(&scr, "설치 안내", 1);
        assert!(click(&mut t, at, now).is_empty(), "바로 열지 않는다: 두 번 누르기를 기다린다 (nvim={nvim})");
        assert_eq!(t.st.mouse.deadline(), Some(now + MULTI_CLICK), "그때 깨어난다");
        assert_eq!(open_link(&mut t.st, now + Duration::from_millis(499)), None);
        assert_eq!(open_link(&mut t.st, now + MULTI_CLICK), opened("https://example.com/install"));
        assert_eq!((t.st.mouse.deadline(), open_link(&mut t.st, now + Duration::from_secs(9))), (None, None), "한 번만");
        assert_eq!((t.st.focus, t.st.selected), (WinName::TRANSCRIPT, 1), "누른 블록을 고른다 (nvim={nvim})");
        if nvim {
            assert_eq!(&t.st.body.text()[t.st.body.cursor()..t.st.body.cursor() + 3], "치", "누른 글자로 글자 커서");
        }
        // 두 번 누르기: 열지 않고 낱말을 고른다
        let t1 = now + Duration::from_secs(1);
        let mut e = click(&mut t, at, t1);
        e.extend(click(&mut t, at, t1 + Duration::from_millis(100)));
        assert!(!has_open(&e) && t.st.mouse.deadline().is_none(), "두 번 누르면 열지 않는다 (nvim={nvim}): {e:?}");
        assert_eq!(open_link(&mut t.st, t1 + Duration::from_secs(2)), None);
        if nvim {
            assert_eq!(body_selection(&t.st).as_deref(), Some("설치"), "두 번은 낱말");
            t.press("<Esc>");
        } else {
            assert_eq!(e.last(), Some(&Effect::Copy("설치".into())), "모드 없는 조작은 놓을 때 복사");
        }
        // 끌기: 열지 않는다
        let t2 = now + Duration::from_secs(2);
        mouse(&mut t, K::Down(MouseButton::Left), at, t2);
        mouse(&mut t, K::Drag(MouseButton::Left), (at.0 + 3, at.1), t2);
        let e = mouse(&mut t, K::Up(MouseButton::Left), (at.0 + 3, at.1), t2);
        assert!(!has_open(&e) && t.st.mouse.deadline().is_none(), "끌면 열지 않는다 (nvim={nvim})");
        if nvim {
            t.press("<Esc>");
        }
        // 보이는 (주소) 칸, 표 안 링크 글
        let t3 = now + Duration::from_secs(3);
        click(&mut t, cell(&scr, "(https://example.com/install)", 5), t3);
        assert_eq!(open_link(&mut t.st, t3 + MULTI_CLICK), opened("https://example.com/install"), "(주소) 칸");
        let t4 = now + Duration::from_secs(4);
        click(&mut t, cell(&scr, "표 링크", 0), t4);
        assert_eq!(open_link(&mut t.st, t4 + MULTI_CLICK), opened("https://example.com/table"), "표 안 링크 글 (주소는 보이지 않는다)");
        // 링크가 아닌 칸은 열지 않는다
        let t5 = now + Duration::from_secs(5);
        click(&mut t, cell(&scr, "보기 ", 0), t5);
        assert_eq!(t.st.mouse.deadline(), None, "링크 칸이 아니다");
        // 기다리는 동안 다른 칸을 누르면 한 번 누르기였으니 그때 연다
        let t6 = now + Duration::from_secs(6);
        click(&mut t, at, t6);
        let e = mouse(&mut t, K::Down(MouseButton::Left), cell(&scr, "첫 블록", 0), t6 + Duration::from_millis(200));
        assert_eq!(e.first(), Some(&Effect::Open("https://example.com/install".into())), "다른 칸을 누르면 바로 (nvim={nvim})");
        mouse(&mut t, K::Up(MouseButton::Left), cell(&scr, "첫 블록", 0), t6 + Duration::from_millis(200));
        assert_eq!(t.st.mouse.deadline(), None);
        // 두 번 누르기 시간보다 오래 누르고 떼면 바로 연다
        let t7 = now + Duration::from_secs(7);
        mouse(&mut t, K::Down(MouseButton::Left), at, t7);
        let e = mouse(&mut t, K::Up(MouseButton::Left), at, t7 + Duration::from_millis(800));
        assert_eq!(e, vec![Effect::Open("https://example.com/install".into())], "오래 누르면 뗄 때 (nvim={nvim})");
    }
}

/// 넓은 글자의 뒤 칸도 링크 칸이다. 같은 링크의 옆 칸을 이어 누른 두 번 누르기(손이 흔들렸다)는 열지 않는다. 기다리는 동안 다른 링크나
/// 다른 단추로 누르면 앞 링크는 바로 연다. 기다리는 동안 세션을 바꿔도 연다
#[test]
fn link_click_wide_half_and_shaky_double_click() {
    use crate::mouse::{open_link, MULTI_CLICK};
    for nvim in [true, false] {
        let mut t = T::new(nvim, None, with_transcript(vec![agent("첫 블록"), agent(LINKS)]));
        t.st.link_term = crate::linkopen::Term::Plain;
        let scr = t.frame();
        let now = Instant::now();
        let (x, y) = cell(&scr, "설치 안내", 1);
        // "치"의 뒤 칸
        click(&mut t, (x + 1, y), now);
        assert_eq!(open_link(&mut t.st, now + MULTI_CLICK), opened("https://example.com/install"), "넓은 글자의 뒤 칸 (nvim={nvim})");
        // 손이 흔들린 두 번 누르기: 둘째 누르기가 같은 링크의 옆 칸 (앞·뒤 반, 뒤 반·사이 공백, 보이는 주소의 두 글자)
        let url = cell(&scr, "(https://example.com/install)", 3);
        for (k, (a, b)) in [((x, y), (x + 1, y)), ((x + 1, y), (x + 2, y)), (url, (url.0 + 1, url.1))].into_iter().enumerate() {
            let t1 = now + Duration::from_secs(2 + k as u64);
            let mut e = click(&mut t, a, t1);
            e.extend(click(&mut t, b, t1 + Duration::from_millis(150)));
            e.extend(open_link(&mut t.st, t1 + Duration::from_secs(1)));
            assert!(!has_open(&e) && t.st.mouse.deadline().is_none(), "옆 칸을 이어 누르면 열지 않는다 ({k}, nvim={nvim}): {e:?}");
        }
        // 두 번 누르기 시간이 지난 뒤 옆 칸을 누르면 따로 한 번 누르기
        let t5 = now + Duration::from_secs(5);
        click(&mut t, (x, y), t5);
        assert_eq!(open_link(&mut t.st, t5 + MULTI_CLICK), opened("https://example.com/install"));
        click(&mut t, (x + 1, y), t5 + MULTI_CLICK + Duration::from_millis(10));
        assert_eq!(open_link(&mut t.st, t5 + MULTI_CLICK * 3), opened("https://example.com/install"), "시간이 지난 옆 칸은 다시 연다");
        // 기다리는 동안 다른 링크: 앞 링크는 바로, 새 링크는 기다린다
        let t6 = now + Duration::from_secs(6);
        click(&mut t, (x, y), t6);
        let t6b = t6 + Duration::from_millis(200);
        let e = click(&mut t, cell(&scr, "표 링크", 0), t6b);
        assert_eq!(e.first(), Some(&Effect::Open("https://example.com/install".into())), "다른 링크를 누르면 앞 링크는 바로 (nvim={nvim})");
        assert_eq!(open_link(&mut t.st, t6b + MULTI_CLICK), opened("https://example.com/table"), "새 링크는 기다렸다가");
        // 기다리는 동안 같은 링크를 다른 단추로 누르면 이어 누르기가 아니다: 바로 연다
        let t7 = now + Duration::from_secs(7);
        click(&mut t, (x, y), t7);
        let e = mouse(&mut t, K::Down(MouseButton::Right), (x + 1, y), t7 + Duration::from_millis(100));
        assert_eq!(e.first(), Some(&Effect::Open("https://example.com/install".into())), "오른쪽 단추 (nvim={nvim})");
        assert_eq!(t.st.mouse.deadline(), None);
        // 기다리는 동안 세션을 바꿨다
        let t8 = now + Duration::from_secs(8);
        click(&mut t, (x, y), t8);
        let next = crate::sessions::tests::info("s2", porchr_proto::SessionState::Idle, 0, 0);
        t.st = t.st.for_session(&next);
        assert_eq!(t.st.mouse.deadline(), Some(t8 + MULTI_CLICK), "세션을 바꿔도 기다린다 (nvim={nvim})");
        assert_eq!(open_link(&mut t.st, t8 + MULTI_CLICK), opened("https://example.com/install"));
    }
}

/// 어느 클릭을 여나: Ghostty·Warp(macOS) 밖은 Ctrl·Alt가 실린 클릭만, 스스로 여는 터미널은 열지 않는다, `porchr.opt.mouselinks = false`면 끈다
#[test]
fn link_click_modifiers_terminal_and_option() {
    use crate::linkopen::Term;
    use crate::mouse::{open_link, MULTI_CLICK};
    let mut t = T::new(true, None, with_transcript(vec![agent(LINKS)]));
    let scr = t.frame();
    let at = cell(&scr, "설치 안내", 0);
    let base = Instant::now();
    let mut n = 0;
    let mut try_click = |t: &mut T, term: Term, mods: KeyModifiers| {
        t.st.link_term = term;
        n += 1;
        let now = base + Duration::from_secs(n);
        mouse_mods(t, K::Down(MouseButton::Left), at, mods, now);
        mouse_mods(t, K::Up(MouseButton::Left), at, mods, now);
        open_link(&mut t.st, now + MULTI_CLICK)
    };
    let url = opened("https://example.com/install");
    assert_eq!(try_click(&mut t, Term::Modified, KeyModifiers::NONE), None, "그 밖의 터미널: 그냥 클릭은 열지 않는다");
    assert_eq!(try_click(&mut t, Term::Modified, KeyModifiers::SHIFT), None);
    assert_eq!(try_click(&mut t, Term::Modified, KeyModifiers::CONTROL), url, "Ctrl+클릭");
    assert_eq!(try_click(&mut t, Term::Modified, KeyModifiers::ALT), url, "Alt+클릭");
    assert_eq!(try_click(&mut t, Term::Plain, KeyModifiers::NONE), url, "macOS Ghostty·Warp: 그냥 클릭 (Cmd+클릭이 수식 없이 온다)");
    assert_eq!(try_click(&mut t, Term::Off, KeyModifiers::CONTROL), None, "스스로 여는 터미널 (VS Code)");
    t.h.mouselinks = false;
    assert_eq!(try_click(&mut t, Term::Plain, KeyModifiers::CONTROL), None, "porchr.opt.mouselinks = false");
    assert_eq!(t.st.focus, WinName::TRANSCRIPT, "끈 동안도 누르기는 그대로");
}

/// 플러그인 창 조각의 `link`도 같은 길로 연다 (`click`이 있으면 `click`만). 떠 있는 창이 덮은 대화 창 링크 칸은 열지 않는다
#[test]
fn link_click_in_plugin_windows_and_under_floats() {
    use crate::mouse::{open_link, MULTI_CLICK};
    let long = format!("덮인 곳 https://example.com/covered/{}", "a".repeat(60));
    let mut t = T::new(true, Some("linkfloat"), with_transcript(vec![agent(&long)]));
    t.st.link_term = crate::linkopen::Term::Plain;
    let scr = t.frame();
    let base = Instant::now();
    let p = cell(&scr, "[plain]", 1);
    click(&mut t, p, base);
    assert_eq!(open_link(&mut t.st, base + MULTI_CLICK), opened("https://example.com/plugin-plain"), "조각의 link (click이 없다)");
    let b = cell(&scr, "[both]", 1);
    let t1 = base + Duration::from_secs(1);
    click(&mut t, b, t1);
    assert_eq!(t.st.mouse.deadline(), None, "click이 있는 조각은 click만");
    assert!(t.frame().contains("clicked=1"), "조각의 click을 불렀다");
    // 대화 창 링크 줄: 떠 있는 창 밖 칸은 열고, 덮인 칸은 열지 않는다 (그 칸은 떠 있는 창이다)
    let (_, y) = cell(&scr, "덮인 곳", 0);
    let covered = (70, y);
    assert!(!scr.lines().nth(y as usize).unwrap().contains("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"), "줄 가운데가 덮였다\n{scr}");
    let t2 = base + Duration::from_secs(2);
    click(&mut t, covered, t2);
    assert_eq!(open_link(&mut t.st, t2 + MULTI_CLICK), None, "떠 있는 창이 덮은 링크 칸");
    let t3 = base + Duration::from_secs(3);
    click(&mut t, cell(&scr, "https://example.com/covered", 2), t3);
    assert_eq!(open_link(&mut t.st, t3 + MULTI_CLICK), Some(Effect::Open(format!("https://example.com/covered/{}", "a".repeat(60)))), "보이는 칸");
}

/// `gx`: 대화 창 링크 글 위에서도 그 링크 주소를 연다 (porchr#38). 표 안 링크 글, 두 줄로 나뉜 링크의 둘째 줄, 맨 주소도.
/// 링크 글에 다른 호스트 주소가 보이는 링크는 링크 칸이 없어 보이는 주소를 연다
#[test]
fn gx_opens_the_link_under_the_cursor_in_the_transcript() {
    let long = "아주 긴 링크 글이 여기서 줄을 넘어 다음 줄까지 가는 아주 길고 긴 글입니다 정말로 아주 아주 길게 이어지는 글";
    let text = format!("{LINKS}\n\n[{long}](https://example.com/long) 뒤\n\n맨 주소 https://example.com/bare 끝\n\n[https://good.com](https://evil.com) 다른 곳");
    let mut t = T::new(true, None, with_transcript(vec![agent(&text)]));
    let scr = t.frame();
    let mut n = 0;
    let mut gx = |t: &mut T, needle: &str, skip: usize| {
        n += 1;
        click(t, cell(&scr, needle, skip), Instant::now() + Duration::from_secs(n));
        t.press("gx")
    };
    let open = |u: &str| vec![Effect::Open(u.into())];
    assert_eq!(gx(&mut t, "설치 안내", 0), open("https://example.com/install"), "링크 글 위");
    assert_eq!(gx(&mut t, "(https://example.com/install)", 0), open("https://example.com/install"), "보이는 (주소)의 괄호 위");
    assert_eq!(gx(&mut t, "표 링크", 1), open("https://example.com/table"), "표 안 링크 글 (주소는 보이지 않는다)");
    let second = scr.lines().find(|l| l.contains("이어지는 글")).expect("둘째 줄");
    assert!(!second.contains("아주 긴"), "링크가 두 줄로 나뉜다\n{scr}");
    assert_eq!(gx(&mut t, "이어지는 글", 0), open("https://example.com/long"), "두 줄로 나뉜 링크의 둘째 줄");
    assert_eq!(gx(&mut t, "길게", 1), open("https://example.com/long"), "첫 줄 끝");
    assert_eq!(gx(&mut t, "아주 긴", 0), open("https://example.com/long"), "첫 줄");
    assert_eq!(gx(&mut t, "example.com/bare", 0), open("https://example.com/bare"), "맨 주소");
    assert_eq!(gx(&mut t, "https://good.com", 3), open("https://good.com"), "다른 호스트 주소가 보이는 링크 글은 보이는 주소");
    assert_eq!(gx(&mut t, "다른 곳", 0), vec![], "링크 밖은 지금처럼 (낱말이 주소도 경로도 아니다)");
}

/// `]l` `[l`: 대화 창에서 다음·앞 링크 글로 (porchr-ui#34). Markdown 링크는 링크 글 처음(보이는 `(주소)`가 아니라), 맨 주소는 그 주소,
/// 표 안 링크 글도. 파일 경로는 링크가 아니다. 숫자만큼, 링크 가운데서 `[l`은 그 링크 처음, 더 없으면 그대로
#[test]
fn bracket_l_jumps_between_link_texts_in_the_transcript() {
    let text = format!("{LINKS}\n\n경로 src/main.rs 와 ./docs/a.md\n\n맨 주소 https://example.com/bare 끝");
    let mut t = T::new(true, None, with_transcript(vec![agent(&text)]));
    let scr = t.frame();
    // 대화 창 맨 처음에서
    click(&mut t, cell(&scr, "보기", 0), Instant::now());
    let at = |t: &T| t.st.body.text()[t.st.body.cursor()..].chars().take(5).collect::<String>();
    assert_eq!(at(&t), "보기 설치");
    t.press("]l");
    assert_eq!(at(&t), "설치 안내", "Markdown 링크는 링크 글 처음");
    t.press("]l");
    assert_eq!(&at(&t)[.."표 링크".len()], "표 링크", "보이는 (주소)는 같은 링크라 건너뛴다. 표 안 링크 글");
    t.press("]l");
    assert_eq!(at(&t), "https", "파일 경로는 건너뛰고 맨 주소");
    assert!(t.st.body.text()[t.st.body.cursor()..].starts_with("https://example.com/bare"));
    t.press("]l");
    assert!(t.st.body.text()[t.st.body.cursor()..].starts_with("https://example.com/bare"), "더 없으면 그대로");
    t.press("2[l");
    assert_eq!(at(&t), "설치 안내", "숫자만큼 앞으로");
    t.press("w");
    t.press("[l");
    assert_eq!(at(&t), "설치 안내", "링크 가운데서는 그 링크 처음");
    t.press("[l");
    assert_eq!(at(&t), "설치 안내", "더 앞은 없다");
}

/// flash.nvim식 `s`와 `f` (porchr-ui#33): 대화 창·입력창에 이름표가 그 글자 자리에 보이고, 이름표를 치면 그리로 간다. `f`는 칠이 남은 동안
/// 다시 누르면 다음 글자로, 다른 키로 커서가 움직이면 새로 찾는다. Esc는 그만두기 (글은 그대로 보인다)
#[test]
fn flash_jump_labels_show_in_transcript_and_input() {
    let mut t = T::new(true, None, with_transcript(vec![agent("hello wobble world")]));
    let scr = t.frame();
    click(&mut t, cell(&scr, "hello", 0), Instant::now());
    let at = |t: &T| t.st.body.text()[t.st.body.cursor()..].chars().take(5).collect::<String>();
    t.press("sw");
    // w 뒤 글자(o)는 이름표가 아니다: 가까운 차례로 a s가 w 다음 칸에
    let scr = t.frame();
    assert!(scr.contains("hello wabble wsrld"), "대화 창 이름표\n{scr}");
    t.press("s");
    assert_eq!(at(&t), "world", "이름표 s로 갔다");
    assert!(t.frame().contains("hello wobble world"), "뛰면 이름표가 사라진다");
    // f: 다시 누르면 다음, 다른 이동 뒤에는 새로 찾는다
    click(&mut t, cell(&scr, "hello", 0), Instant::now() + Duration::from_secs(1));
    t.press("fo");
    assert_eq!(at(&t), "o wob");
    t.press("f");
    assert_eq!(at(&t), "obble", "칠이 남은 동안 f는 다음 o");
    t.press("F");
    assert_eq!(at(&t), "o wob", "F는 앞 o");
    t.press("l");
    t.press("fd");
    assert_eq!(at(&t), "d", "움직인 뒤의 f는 글자를 묻는다");
    // 입력창: 글을 쓰고 normal에서 s
    t.press("<Esc>");
    t.st.set_focus(WinName::INPUT);
    t.press("i");
    t.press("abc abc<Esc>0sb");
    let scr = t.frame();
    assert!(scr.contains("aba abs"), "입력창 이름표 (b 뒤 c는 빠진다)\n{scr}");
    t.press("<Esc>");
    let scr = t.frame();
    assert!(scr.contains("abc abc") && !scr.contains("aba abs"), "Esc는 그만두기\n{scr}");
    t.press("dsbs");
    assert_eq!(t.st.input.text(), "c", "연산자 뒤 s는 그 글자까지");
}

/// 대화 창 `ys` + 이름표: 입력창과 같이 커서에서 그 글자까지 (그 글자도). 뒤로 가면 커서 글자도 (o_v로 끝 글자를 넣는 연산자 범위)
#[test]
fn transcript_ys_yanks_through_the_label_like_the_input() {
    let mut t = T::new(true, None, with_transcript(vec![agent("hello wobble world")]));
    let scr = t.frame();
    click(&mut t, cell(&scr, "hello", 0), Instant::now());
    t.press("ysw");
    t.press("s");
    assert_eq!(t.st.register.text, "hello wobble w", "앞으로: 이름표 자리 글자까지");
    t.press("$");
    t.press("ysh<CR>");
    assert_eq!(t.st.register.text, "hello wobble world", "뒤로: 커서 글자까지");
}

/// `s`가 키를 기다리는 동안 다른 창이 포커스를 가져가면(답 창이 떴다) `s`는 그만두고, 돌아와 친 키는 그 창의 키로 간다
#[test]
fn flash_jump_gives_up_when_the_focus_moves_away() {
    let mut t = T::new(true, None, with_transcript(vec![agent("hello wobble world")]));
    t.st.set_focus(WinName::INPUT);
    t.press("iabc abc<Esc>0sb");
    assert!(t.st.flash_jumping(), "s가 키를 기다린다");
    t.st.set_focus(WinName::TRANSCRIPT);
    t.press("<C-j>");
    assert!(!t.st.flash_jumping() && t.st.flash.is_none(), "포커스가 옮겨 갔으면 그만둔다");
    assert_eq!(t.st.focus, WinName::INPUT, "그 키는 그 창의 키 (대화 창 Ctrl+j: 입력창으로)");
    assert_eq!(t.st.input.text(), "abc abc", "이름표로 먹지 않았다");
    // 답 창처럼 포커스가 나갔다가 돌아온 뒤에도: 돌아와 친 키는 이름표·찾는 글이 아니고, 흐린 칠도 남지 않는다
    t.press("0sb");
    assert!(t.st.flash_jumping());
    t.st.set_focus(WinName::TRANSCRIPT);
    t.st.set_focus(WinName::INPUT);
    assert!(t.st.flash.is_none(), "포커스가 떠나면 바로 그만둔다");
    t.press("x");
    assert_eq!(t.st.input.text(), "bc abc", "돌아와 친 x는 지우기");
}

/// buffer 줄 항목은 `아이콘 이름 ×` (porchr#54): session buffer는 세션 트리와 같은 상태 아이콘 (도는 세션은 도는 아이콘), canvas buffer는
/// 문서 아이콘. 이름을 누르면 그 buffer를 지금 window에, ×는 목록에서 빼기 (세션은 지우지 않는다: `<leader>bd`와 같다)
#[test]
fn bufferline_items_show_a_state_icon_and_close_on_x() {
    use crate::sessions::tests::info;
    use crate::splits::Buf;
    use porchr_proto::SessionState::{Idle, Running};
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.sessions.set_all(vec![info("s", Idle, 3, 3), info("s2", Running, 2, 2), info("s3", Idle, 1, 1)]);
    st.tab.list_push(Buf::Session("s2".into()));
    st.tab.list_push(Buf::Session("s3".into()));
    let mut t = T::new(true, None, st);
    let scr = t.frame();
    let first = scr.lines().next().unwrap_or_default().to_string();
    // 도는 세션(s2)은 도는 아이콘 (시험은 첫 칸 ⠋에 멈춰 둔다)
    let idle = crate::icons::get_named("SessionIdle").unwrap();
    assert!(first.starts_with(&format!(" {idle} 세션 s × │ ⠋ 세션 s2 × │ {idle} 세션 s3 × ")), "{first:?}");
    let icon = |lua: &str| -> (String, String, bool) {
        t.h.lua
            .load(format!(r#"local c = require("porchr_code.bufferline").icon({lua}) return c[1], c[2] or "", c.anim ~= nil"#))
            .eval()
            .unwrap()
    };
    assert_eq!(icon(r#"{ kind = "session" }, { state = "running" }"#), ("⠋".into(), "StateRunning".into(), true));
    assert_eq!(icon(r#"{ kind = "session" }, { state = "idle", waiting = 2 }"#), (crate::icons::get_named("SessionWaiting").unwrap().into(), "StateWaiting".into(), false));
    assert_eq!(icon(r#"{ kind = "session" }, { state = "idle", deleting = true }"#), ("✗".into(), "TreeDeleting".into(), false));
    assert_eq!(icon(r#"{ kind = "session" }, { state = "exited" }"#).1, "StateExited");
    assert_eq!(icon(r#"{ kind = "session" }, { state = "idle", background_task_count = 1 }"#), ("↻".into(), "StateIdle".into(), false), "쉬지만 백그라운드 작업이 남았다");
    // 항목 사이 │ 바로 아래도 구분선 ▔ (칸 맨 위 줄이라 │의 아래 끝과 만난다)
    let second = scr.lines().nth(1).unwrap_or_default();
    let bar = crate::wrap::str_width(&first[..first.find('│').unwrap()]);
    assert_eq!(second.chars().nth(bar), Some('▔'), "{second:?}");
    assert_eq!(icon(r#"{ kind = "canvas" }"#), ("≡".into(), "".into(), false), "canvas buffer는 문서 아이콘 (plain 세트, 항목 색)");
    // 이름을 누르면 그 buffer
    let now = Instant::now();
    click(&mut t, cell(&scr, "세션 s3", 0), now);
    assert_eq!(t.st.tab.win(t.st.tab.cur).map(|w| w.buf.clone()), Some(Buf::Session("s3".into())));
    // s2의 ×: 목록에서 빼고 지금 window는 그대로 (세션은 남는다)
    let scr = t.frame();
    let x = cell(&scr, "세션 s2 ×", "세션 s2 ".chars().count());
    click(&mut t, x, now + Duration::from_secs(1));
    assert_eq!(t.st.tab.list, vec![Buf::Session("s".into()), Buf::Session("s3".into())]);
    assert_eq!(t.st.tab.win(t.st.tab.cur).map(|w| w.buf.clone()), Some(Buf::Session("s3".into())));
    assert!(t.st.sessions.get("s2").is_some(), "세션은 지우지 않는다");
    // 지금 buffer의 ×: 그 window는 바로 전 buffer로 (`<leader>bd`와 같다)
    let scr = t.frame();
    let x = cell(&scr, "세션 s3 ×", "세션 s3 ".chars().count());
    click(&mut t, x, now + Duration::from_secs(2));
    assert_eq!(t.st.tab.list, vec![Buf::Session("s".into())]);
    assert_eq!(t.st.tab.win(t.st.tab.cur).map(|w| w.buf.clone()), Some(Buf::Session("s".into())));
}

/// buffer 줄 (porchr#78): 긴 이름은 17글자 + …, 아래 구분선은 칸 맨 위 줄 ▔이고 window 세로 나눔 줄이 닿는 칸만 │ (위 끝이 ▔와 만난다).
/// 자른 이름을 눌러도 그 buffer
#[test]
fn bufferline_cuts_long_names_and_joins_split_lines_to_the_top_rule() {
    use crate::sessions::tests::info;
    use crate::splits::Buf;
    use porchr_proto::SessionState::Idle;
    let mut st = UiState::new("s".into(), "/".into(), None);
    let mut long = info("s2", Idle, 2, 2);
    long.title = Some("아주 긴 세션 이름이 열일곱 글자를 넘는다".into());
    st.sessions.set_all(vec![info("s", Idle, 3, 3), long]);
    st.tab.list_push(Buf::Session("s2".into()));
    let mut t = T::new(true, None, st);
    t.st.focus = WinName::TRANSCRIPT;
    t.press("<C-w>v");
    let scr = t.frame();
    let first = scr.lines().next().unwrap_or_default().to_string();
    assert!(first.contains(" 아주 긴 세션 이름이 열일곱 글… ×"), "{first:?}");
    let second: Vec<char> = scr.lines().nth(1).unwrap_or_default().chars().collect();
    // 구분선 줄은 모두 한 칸 글자라 글자 차례가 칸이다. 그 아래 줄은 한글(두 칸)이 있어 칸으로 찾는다
    let vx = second.iter().position(|&c| c == '│').unwrap_or_else(|| panic!("세로 나눔 줄이 구분선에 닿는 칸: {:?}", scr.lines().nth(1)));
    let third = scr.lines().nth(2).unwrap_or_default();
    let at = third.char_indices().find(|&(i, _)| crate::wrap::str_width(&third[..i]) == vx).map(|(_, c)| c);
    assert_eq!(at, Some('│'), "그 아래로 세로 나눔 줄: {third:?}");
    let rule: String = second.iter().enumerate().filter(|&(x, _)| x != vx).map(|(_, &c)| c).collect();
    assert!(rule.trim_end().chars().all(|c| c == '▔'), "나머지는 ▔: {rule:?}");
    let now = Instant::now();
    click(&mut t, cell(&scr, "아주 긴 세션", 0), now);
    assert_eq!(t.st.tab.win(t.st.tab.cur).map(|w| w.buf.clone()), Some(Buf::Session("s2".into())));
}

/// 접힌 작업 과정 줄(porchr#62)을 한 번 누르면 그 작업 과정을 편다 (Enter와 같다). 그 줄 아래 빈 줄을 눌러도 펴지 않는다
#[test]
fn click_on_a_folded_work_line_opens_it() {
    let mut st = UiState::new("s".into(), "/".into(), None);
    let tool = serde_json::from_value::<porchr_proto::EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": "t1", "title": "읽기", "status": "completed"}})).unwrap();
    for (seq, b) in [
        porchr_proto::EventBody::UserMessageChunk(porchr_proto::ContentChunk::text("질문", Some("u1".into()))),
        tool,
        porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text("답 글", Some("m1".into()))),
        porchr_proto::EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false)),
    ]
    .into_iter()
    .enumerate()
    {
        st.apply_event(&crate::model::tests::raw(seq as u64 + 1, b));
    }
    let k = st.transcript.block_key(1);
    st.transcript.work.set_folded(k, true);
    for nvim in [true, false] {
        let mut t = T::new(nvim, None, std::mem::replace(&mut st, UiState::new("s".into(), "/".into(), None)));
        let scr = t.frame();
        let at = cell(&scr, "작업 과정", 0);
        let now = Instant::now();
        click(&mut t, (at.0, at.1 + 1), now);
        assert!(t.st.transcript.work.folded(k), "아래 빈 줄은 아니다");
        click(&mut t, at, now + Duration::from_secs(1));
        assert!(!t.st.transcript.work.folded(k), "nvim {nvim}: 누르면 편다");
        let scr = t.frame();
        assert!(scr.contains("읽기") && !scr.contains("⋯ 작업 과정"), "{scr}");
        t.st.transcript.work.set_folded(k, true);
        st = std::mem::replace(&mut t.st, UiState::new("s".into(), "/".into(), None));
    }
}
