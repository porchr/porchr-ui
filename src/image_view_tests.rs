//! 그림 그리기 시험 (image_api.rs 놓기 → view.rs 칸 → graphics.rs 명령): 시험 플러그인 fixtures/plugins/image(화면 시험 "그림 기본 요소"와
//! 같은 것)를 읽어 그리는 길마다 화면 칸과 터미널에 낼 명령을 본다. 옆 저장소 porchr-nvim(`PORCHR_NVIM_DIR`)을 같이 읽는다 (키맵 모드)
use super::*;
use crate::graphics::{Gfx, Mode};
use ratatui::layout::Rect;
use std::path::PathBuf;

fn nvim() -> PathBuf {
    match std::env::var_os("PORCHR_NVIM_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-nvim")),
    }
    .join("init.lua")
}

fn fixture() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/image/init.lua"))
}

fn setup(mode: Mode, extra: Option<&str>) -> (PluginHost, UiState, Option<crate::testdir::TestDir>) {
    let mut sources = vec![PluginSource::new("porchr-nvim", nvim()), PluginSource::new("image", fixture())];
    let dir = extra.map(|src| {
        let d = crate::testdir::TestDir::new("image-view");
        std::fs::write(d.join("extra.lua"), src).unwrap();
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/image/pic.png"), d.join("pic.png")).unwrap();
        sources.push(PluginSource::new("extra", d.join("extra.lua")));
        d
    });
    let mut h = PluginHost::load(&sources).expect("시험 플러그인을 읽어야 한다");
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.gfx = std::sync::Arc::new(std::sync::Mutex::new(Gfx::new(mode, 4)));
    h.start(&mut st);
    (h, st, dir)
}

/// 고리 한 번 (on_ui → 그리기): 버퍼와 백엔드가 쓸 그림 명령
fn draw(h: &mut PluginHost, st: &mut UiState) -> (ratatui::buffer::Buffer, String) {
    h.fire_ui(st, Rect::new(0, 0, 100, 36));
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 36)).unwrap();
    t.draw(|f| crate::view::draw(f, st)).unwrap();
    let cmds = st.gfx.lock().unwrap().take_pending();
    (t.backend().buffer().clone(), cmds)
}

/// 그림 창 안 첫 칸(화면 4줄 61칸)부터 12x6칸: 자리 글자인 칸 (줄, 칸)
fn placeholders(b: &ratatui::buffer::Buffer) -> Vec<(u16, u16)> {
    let mut out = vec![];
    for y in 0..36 {
        for x in 0..100 {
            if b[(x, y)].symbol().starts_with(crate::graphics::PLACEHOLDER) {
                out.push((y, x));
            }
        }
    }
    out
}

/// tmux 안: 창 안 12x6칸이 자리 글자 (칸마다 줄·칸 결합 문자, 글자색 = 그림 번호의 아래 바이트), 그림 자료는 passthrough로 한 번,
/// 자리 글자 놓기(U=1). 위에 뜬 창이 덮은 칸은 자리 글자가 없다 (그 옆 한 칸까지: 떠 있는 창은 양옆 한 칸도 지운다)
#[test]
fn tmux_draws_placeholders_and_covered_cells_drop() {
    let (mut h, mut st, _d) = setup(Mode::Tmux, None);
    let (b, cmds) = draw(&mut h, &mut st);
    let cells = placeholders(&b);
    assert_eq!(cells.len(), 72, "12x6칸");
    assert_eq!((cells[0], cells[71]), ((4, 61), (9, 72)));
    let first = &b[(61, 4)];
    let id = 5 << 24 | 1;
    assert_eq!(first.symbol(), crate::graphics::placeholder(0, 0, 5));
    assert_eq!(b[(72, 9)].symbol(), crate::graphics::placeholder(5, 11, 5));
    assert_eq!(first.fg, ratatui::style::Color::Indexed(1));
    assert!(cmds.starts_with(&format!("{}\x1bPtmux;\x1b\x1b_Ga=t,f=100,", crate::graphics::wrap_tmux(crate::graphics::END_LOAD))), "{cmds:?}");
    assert!(cmds.contains(&format!("a=p,U=1,i={id},p=1,c=12,r=6,C=1,q=2")), "{cmds:?}");
    // 다시 그려도 다시 보내지 않는다
    let (_, cmds) = draw(&mut h, &mut st);
    assert_eq!(cmds, "");
    h.lua.load(r#"porchr.win.open(porchr.buf.create(), { name = "cover2", float = { relative = "screen", row = 4, col = 61, width = 6, height = 6, zindex = 45 }, focusable = false })"#).exec().unwrap();
    let (b, cmds) = draw(&mut h, &mut st);
    let cells = placeholders(&b);
    assert_eq!(cells.len(), 30);
    assert!(cells.iter().all(|&(_, x)| x >= 68), "{cells:?}");
    assert_eq!(cmds, "", "가려도 같은 그림 (자리 글자가 줄 뿐)");
    // 그림 창을 닫으면 그리지 않고 자료를 지운다
    h.lua.load(r#"porchr.win.close("pic")"#).exec().unwrap();
    let (b, cmds) = draw(&mut h, &mut st);
    assert!(placeholders(&b).is_empty());
    assert_eq!(cmds, crate::graphics::wrap_tmux(&crate::graphics::delete_image_cmd(id)));
}

/// tmux 밖(kitty): 그림 칸은 빈 칸으로 쓰고 그 자리에 바로 놓는다 (커서를 지키며). 덮이면 보이는 곳만 다시 놓는다 (그림의 오른쪽 부분)
#[test]
fn kitty_places_directly_and_crops_covered_cells() {
    let (mut h, mut st, _d) = setup(Mode::Kitty, None);
    let (b, cmds) = draw(&mut h, &mut st);
    assert!(placeholders(&b).is_empty(), "표식은 빈 칸으로 바꾼다");
    assert_eq!(b[(61, 4)].symbol(), " ");
    let id = 5 << 24 | 1;
    assert!(cmds.starts_with(&format!("{}\x1b_Ga=t,f=100,i={id},q=2,m=0;", crate::graphics::END_LOAD)), "{cmds:?}");
    assert!(cmds.contains(&format!("\x1b7\x1b[5;62H\x1b_Ga=p,i={id},p=257,c=12,r=6,x=0,y=0,w=16,h=8,z=0,C=1,q=2\x1b\\\x1b8")), "{cmds:?}");
    h.lua.load(r#"porchr.win.open(porchr.buf.create(), { name = "cover2", float = { relative = "screen", row = 4, col = 61, width = 6, height = 6, zindex = 45 }, focusable = false })"#).exec().unwrap();
    let (_, cmds) = draw(&mut h, &mut st);
    // 보이는 것은 그림 7~11칸 (5칸) = 그림 픽셀 16*7/12 = 9부터
    assert!(cmds.contains(&format!("\x1b[5;69H\x1b_Ga=p,i={id},p=257,c=5,r=6,x=9,y=0,w=7,h=8,z=0,C=1,q=2")), "{cmds:?}");
    assert!(!cmds.contains("a=t"), "다시 보내지 않는다");
}

/// 못 그리는 터미널: 그림 자리는 빈 상자, 명령은 없다
#[test]
fn none_leaves_blank_box() {
    let (mut h, mut st, _d) = setup(Mode::None, None);
    let (b, cmds) = draw(&mut h, &mut st);
    assert!(placeholders(&b).is_empty());
    assert_eq!(cmds, "");
    for x in 61..73 {
        assert_eq!(b[(x, 4)].symbol(), " ");
    }
}

/// 글 아래 그림(z < 0): kitty는 창 글을 그대로 두고 그 밑에 놓는다, tmux 안에서는 그리지 않는다 (글도 그대로)
#[test]
fn under_text_only_outside_tmux() {
    let src = r#"
        local img = assert(porchr.image.load("pic.png"))
        local b = porchr.buf.create()
        porchr.buf.set_lines(b, { "배경 위 글", "둘째 줄" })
        porchr.win.open(b, { name = "bg", float = { relative = "screen", row = 20, col = 2, width = 30, height = 6, zindex = 30 }, focusable = false })
        porchr.image.place(img, { win = "bg", z = -1, fit = "fill" })
    "#;
    let (mut h, mut st, _d) = setup(Mode::Kitty, Some(src));
    let (b, cmds) = draw(&mut h, &mut st);
    let row: String = (2..12).map(|x| b[(x, 20)].symbol().to_string()).collect();
    assert!(row.replace(" ", "").starts_with("배경위글"), "{row:?}");
    assert!(cmds.contains("\x1b[21;3H\x1b_Ga=p,") && cmds.contains("c=30,r=6,x=0,y=0,w=16,h=8,z=-1,C=1,q=2"), "{cmds:?}");
    let (mut h, mut st, _d) = setup(Mode::Tmux, Some(src));
    let (b, cmds) = draw(&mut h, &mut st);
    let row: String = (2..12).map(|x| b[(x, 20)].symbol().to_string()).collect();
    assert!(row.replace(" ", "").starts_with("배경위글"), "{row:?}");
    assert_eq!(placeholders(&b).len(), 72, "글 위 그림(시험 플러그인)만");
    assert!(!cmds.contains("c=30"), "{cmds:?}");
}

/// 덮임은 칸 내용이 같은지만으로 가리지 않는다: 글 아래 그림 위에 빈 떠 있는 창(같은 빈 칸을 그린다)이 뜨면 그 칸은 덮였다.
/// 같은 자리에 겹친 글 위 그림 둘은 나중 것이 앞 것을 가린다
#[test]
fn covered_cells_are_found_even_when_identical() {
    let src = r#"
        local img = assert(porchr.image.load("pic.png"))
        local b = porchr.buf.create()
        porchr.win.open(b, { name = "bg", float = { relative = "screen", row = 20, col = 2, width = 30, height = 6, zindex = 30 }, focusable = false })
        porchr.image.place(img, { win = "bg", z = -1, fit = "fill" })
        porchr.win.open(porchr.buf.create(), { name = "over", float = { relative = "screen", row = 20, col = 2, width = 30, height = 6, zindex = 35 }, focusable = false })
        A = porchr.image.place(img, { win = "pic", row = 0, col = 0, width = 12, height = 6, fit = "fill" })
    "#;
    let (mut h, mut st, _d) = setup(Mode::Kitty, Some(src));
    let (_, cmds) = draw(&mut h, &mut st);
    assert!(!cmds.contains("z=-1"), "빈 창에 다 덮인 배경은 놓지 않는다: {cmds:?}");
    // 시험 플러그인 그림(pic 창 안 12x6)과 같은 자리에 둔 둘째 그림 A: 나중에 놓은 A가 위다 (앞 것은 놓지 않는다)
    let places = cmds.matches("a=p,").count();
    assert_eq!(places, 1, "겹친 두 그림 중 위의 것만: {cmds:?}");
    // 다음 프레임에도 그대로 (표식을 뗐다: 칸이 내보내진다)
    let (b, cmds) = draw(&mut h, &mut st);
    assert_eq!(cmds, "");
    assert!(!b[(2, 20)].skip, "표식은 다 그린 뒤 뗀다");
}

/// 상자 왼쪽 바로 앞 칸이 넓은 글자면 빈 칸으로 (그 뒤 반이 그림 첫 칸이다)
#[test]
fn wide_char_before_box_is_cleared() {
    let src = r#"
        local img = assert(porchr.image.load("pic.png"))
        local b = porchr.buf.create()
        porchr.buf.set_lines(b, { "가나다라마바사" })
        porchr.win.open(b, { name = "kr", float = { relative = "screen", row = 20, col = 2, width = 30, height = 4, zindex = 30 }, focusable = false })
        porchr.image.place(img, { win = "kr", row = 0, col = 1, width = 4, height = 2, fit = "fill" })
    "#;
    let (mut h, mut st, _d) = setup(Mode::Tmux, Some(src));
    let (b, _) = draw(&mut h, &mut st);
    assert_eq!(b[(2, 20)].symbol(), " ", "가의 뒤 반이 그림 첫 칸: 가를 지운다");
    assert!(b[(3, 20)].symbol().starts_with(crate::graphics::PLACEHOLDER));
    assert_eq!(b[(3, 20)].underline_color, ratatui::style::Color::Reset);
    // 끝 칸(6)이 넓은 글자 '다'의 앞 반이었다: 뒤 칸 7도 빈 칸
    assert!(b[(6, 20)].symbol().starts_with(crate::graphics::PLACEHOLDER));
    assert_eq!(b[(7, 20)].symbol(), " ");
}

/// 같은 창에서 글 아래 그림 위에 글 위 그림 (배경 위 아이콘): 아이콘도 놓고 표식은 터미널로 나가지 않는다, 배경은 아이콘 자리를 비켜 나뉜다
#[test]
fn above_on_top_of_under_in_one_window() {
    let src = r#"
        local img = assert(porchr.image.load("pic.png"))
        local b = porchr.buf.create()
        porchr.win.open(b, { name = "bg", float = { relative = "screen", row = 20, col = 2, width = 30, height = 6, zindex = 30 }, focusable = false })
        porchr.image.place(img, { win = "bg", z = -1, fit = "fill" })
        porchr.image.place(img, { win = "bg", row = 1, col = 4, width = 6, height = 3, fit = "fill" })
    "#;
    let (mut h, mut st, _d) = setup(Mode::Kitty, Some(src));
    let (b, cmds) = draw(&mut h, &mut st);
    assert!(cmds.contains("c=6,r=3,x=0,y=0,w=16,h=8,z=0"), "아이콘을 놓는다: {cmds:?}");
    assert!(cmds.contains("z=-1"), "배경도: {cmds:?}");
    let left: usize = (20..26).flat_map(|y| (2..32).map(move |x| (x, y))).filter(|&(x, y)| b[(x, y)].symbol().starts_with(crate::graphics::PLACEHOLDER)).count();
    assert_eq!(left, 0, "표식은 빈 칸으로 바뀐다");
    assert_eq!(b[(6, 21)].symbol(), " ");
}
