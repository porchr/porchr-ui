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

/// 아직 푸는 중인 그림(GIF·JPEG·WebP는 뒤에서 푼다)은 그리지 못하는 터미널처럼: 그림 자료·놓기를 보내지 않는다 (글 위 그림은 빈 상자).
/// 다 풀면 보낸다
#[test]
fn pictures_still_decoding_are_not_sent_until_ready() {
    for mode in [Mode::Kitty, Mode::Tmux] {
        let (mut h, mut st, _d) = setup(mode, None);
        draw(&mut h, &mut st);
        let pic = std::sync::Arc::new(crate::graphics::Picture::pending(900_000_001, "/x.gif".into(), 16, 8, 2));
        let uid = st.images.borrow_mut().add(pic.clone());
        h.lua.load(format!("porchr.image.place({uid}, {{ win = 'transcript', row = 0, col = 0, width = 8, height = 4 }})")).exec().unwrap();
        h.lua.load(format!("porchr.image.place({uid}, {{ win = 'transcript', row = 5, col = 0, width = 8, height = 4, z = -1 }})")).exec().unwrap();
        let (_, cmds) = draw(&mut h, &mut st);
        assert_eq!(cmds, "", "{mode:?}: 푸는 동안은 아무것도 보내지 않는다 (글 위·글 아래)");
        let png = crate::image_api::encode_png(&image::RgbaImage::from_pixel(16, 8, image::Rgba([1, 2, 3, 255]))).unwrap();
        pic.fill(Ok(vec![crate::graphics::Frame { png: png.clone(), delay_ms: 50 }, crate::graphics::Frame { png, delay_ms: 50 }]));
        let (_, cmds) = draw(&mut h, &mut st);
        assert!(cmds.contains("a=t,f=100,") && cmds.contains("a=f,f=100,"), "{mode:?}: 다 풀면 두 프레임을 보낸다: {cmds:?}");
    }
}

/// 못 푼 그림은 놓기가 없는 것처럼: 대화 창 상자 자리를 차지하지 않는다 (푸는 동안은 차지한다: 다 풀어도 글이 다시 감기지 않게)
#[test]
fn failed_pictures_take_no_box_room() {
    let (mut h, mut st, _d) = setup(Mode::Kitty, None);
    crate::view::tests::push(&mut st, porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text("상자 옆 글", Some("m1".into()))));
    let pic = std::sync::Arc::new(crate::graphics::Picture::pending(900_000_002, "/y.jpg".into(), 16, 8, 1));
    let uid = st.images.borrow_mut().add(pic.clone());
    let id: u64 = h.lua.load(format!("return porchr.image.place({uid}, {{ win = 'transcript', float = 'right', width = 10 }})")).eval().unwrap();
    draw(&mut h, &mut st);
    assert!(st.flow_boxes.iter().any(|b| b.key == id), "푸는 동안은 상자 자리를 잡는다");
    pic.fill(Err("깨짐".into()));
    let (_, cmds) = draw(&mut h, &mut st);
    assert!(!st.flow_boxes.iter().any(|b| b.key == id), "못 푼 그림은 상자 자리가 없다");
    assert!(!cmds.contains("a=t"), "{cmds:?}");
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

/// 명령들에서 그 그림 번호로 보낸 첫 프레임 PNG의 가로×세로 (passthrough를 풀고 조각을 이어 base64를 푼다)
fn sent_png_size(cmds: &str, id: u32) -> Option<(u32, u32)> {
    let plain = cmds.replace("\x1bPtmux;", "").replace("\x1b\x1b", "\x1b");
    let mut data = String::new();
    let mut on = false;
    for apc in plain.split("\x1b_G").skip(1) {
        let body = apc.split("\x1b\\").next().unwrap_or("");
        let (ctrl, payload) = body.split_once(';').unwrap_or((body, ""));
        if ctrl.starts_with(&format!("a=t,f=100,i={id},")) {
            on = true;
        } else if !ctrl.starts_with("q=2,m=") {
            on = false;
        }
        if on {
            data.push_str(payload);
            if ctrl.ends_with("m=0") {
                break;
            }
        }
    }
    const T: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = vec![];
    for c in data.as_bytes().chunks(4) {
        let v: Vec<u32> = c.iter().filter(|&&b| b != b'=').map(|&b| T.find(b as char).unwrap() as u32).collect();
        let n = v.iter().enumerate().fold(0u32, |n, (i, x)| n | x << (18 - 6 * i));
        bytes.extend((0..v.len().saturating_sub(1)).map(|i| (n >> (16 - 8 * i)) as u8));
    }
    (bytes.len() >= 24).then(|| (u32::from_be_bytes(bytes[16..20].try_into().unwrap()), u32::from_be_bytes(bytes[20..24].try_into().unwrap())))
}

/// tmux 안 contain: 상자 픽셀(칸 크기를 모르면 10x20)보다 큰 그림은 비율을 지켜 상자 안으로 줄여 보낸다 (passthrough를 줄인다: 상자를 칸에
/// 맞춰 반올림한 크기로 늘이지 않는다). 작은 그림은 그대로
#[test]
fn tmux_contain_sends_big_pictures_at_box_size() {
    let d = crate::testdir::TestDir::new("image-view-shrink");
    for (name, w, h) in [("big.png", 400, 200), ("wide.png", 900, 300), ("thin.png", 4, 400)] {
        image::RgbaImage::from_pixel(w, h, image::Rgba([255, 0, 0, 255])).save(d.join(name)).unwrap();
    }
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/image/pic.png"), d.join("pic.png")).unwrap();
    std::fs::write(
        d.join("shrink.lua"),
        r#"
        for i, f in ipairs({ "big.png", "pic.png", "wide.png", "thin.png" }) do
          local name = "w" .. i
          porchr.win.open(porchr.buf.create(), { name = name, float = { relative = "screen", row = i * 6 - 4, col = 2, width = 20, height = 5, zindex = 30 }, focusable = false })
          porchr.image.place(assert(porchr.image.load(f)), { win = name, fit = "contain" })
        end
    "#,
    )
    .unwrap();
    let mut h = PluginHost::load(&[PluginSource::new("shrink", d.join("shrink.lua"))]).expect("읽기");
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.gfx = std::sync::Arc::new(std::sync::Mutex::new(Gfx::new(Mode::Tmux, 4)));
    h.start(&mut st);
    let (_, cmds) = draw(&mut h, &mut st);
    let ids: Vec<u32> = cmds.match_indices("a=p,U=1,i=").map(|(i, _)| cmds[i + 10..].split(',').next().unwrap().parse().unwrap()).collect();
    assert_eq!(ids.len(), 4, "{cmds:?}");
    assert_eq!(sent_png_size(&cmds, ids[0]), Some((200, 100)), "400x200 그림을 20x5칸(200x100) 상자 크기로");
    assert_eq!(sent_png_size(&cmds, ids[1]), Some((16, 8)), "상자보다 작은 그림은 그대로");
    assert_eq!(sent_png_size(&cmds, ids[2]), Some((180, 60)), "900x300은 20x3칸(200x60) 상자 안으로 비율대로 (200x60으로 늘이지 않는다)");
    assert_eq!(sent_png_size(&cmds, ids[3]), Some((1, 100)), "4x400은 1x5칸(10x100) 상자 안으로 비율대로 (가는 쪽을 늘이지 않는다)");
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

/// 글 아래 그림(z < 0)을 놓는 시험 플러그인: 글 두 줄인 떠 있는 창 bg(화면 20줄 2칸부터 30x6칸) 밑을 채운다
const UNDER_SRC: &str = r#"
    local img = assert(porchr.image.load("pic.png"))
    local b = porchr.buf.create()
    porchr.buf.set_lines(b, { "배경 위 글", "둘째 줄" })
    porchr.win.open(b, { name = "bg", float = { relative = "screen", row = 20, col = 2, width = 30, height = 6, zindex = 30 }, focusable = false })
    porchr.image.place(img, { win = "bg", z = -1, fit = "fill" })
"#;

/// 화면의 자리 글자 중 시험 플러그인 그림 창(4~9줄, 61~72칸) 밖의 것: 닻 (x, y)
fn anchors(b: &ratatui::buffer::Buffer) -> Vec<(u16, u16)> {
    placeholders(b).into_iter().filter(|&(y, x)| !((4..10).contains(&y) && (61..73).contains(&x))).map(|(y, x)| (x, y)).collect()
}

/// 글 아래 그림(z < 0), tmux 밖: 창 글을 그대로 두고 그 밑에 바로 놓는다 (닻은 없다)
#[test]
fn under_text_kitty_places_directly() {
    let (mut h, mut st, _d) = setup(Mode::Kitty, Some(UNDER_SRC));
    let (b, cmds) = draw(&mut h, &mut st);
    let row: String = (2..12).map(|x| b[(x, 20)].symbol().to_string()).collect();
    assert!(row.replace(" ", "").starts_with("배경위글"), "{row:?}");
    assert!(cmds.contains("\x1b[21;3H\x1b_Ga=p,") && cmds.contains("c=30,r=6,x=0,y=0,w=16,h=8,z=-1,C=1,q=2"), "{cmds:?}");
    assert!(placeholders(&b).is_empty(), "닻은 tmux 안에서만");
}

/// 글 아래 그림, tmux 안: 창 글은 그대로, 오른쪽 아래부터 고른 빈 칸 하나에 닻 자리 글자(줄·칸 0, 글자색 = 닻 번호의 아래 바이트),
/// 그림은 passthrough로 닻을 올리고 자료를 보내고 닻에서 떨어진 칸 수로 상대 놓기 (자리 글자 놓기 없이). 다시 그려도 그대로
#[test]
fn under_text_in_tmux_is_placed_relative_to_anchor() {
    let (mut h, mut st, _d) = setup(Mode::Tmux, Some(UNDER_SRC));
    let (b, cmds) = draw(&mut h, &mut st);
    let row: String = (2..12).map(|x| b[(x, 20)].symbol().to_string()).collect();
    assert!(row.replace(" ", "").starts_with("배경위글"), "글은 그대로: {row:?}");
    assert_eq!(placeholders(&b).len(), 72 + 1, "글 위 그림(시험 플러그인) 72칸과 닻 하나");
    let a = anchors(&b);
    assert_eq!(a.len(), 1, "{a:?}");
    let (ax, ay) = a[0];
    // 그리는 차례: 낮은 창 bg(글 아래 그림)가 먼저 번호를 받고, 그다음 그림 창, 닻은 다 그린 뒤
    let (bg, aid) = (5 << 24 | 1, 5 << 24 | 3);
    assert_eq!(b[(ax, ay)].symbol(), crate::graphics::placeholder(0, 0, 5));
    assert_eq!(b[(ax, ay)].fg, ratatui::style::Color::Indexed(3));
    assert_eq!(ay, 35, "맨 아랫줄부터");
    assert!((ax + 1..100).all(|x| b[(x, 35)].symbol() != " "), "그 줄의 오른쪽 끝 빈 칸: {ax}");
    assert!(cmds.contains(&crate::graphics::wrap_tmux(&crate::graphics::anchor_cmd(aid))), "{cmds:?}");
    assert!(!cmds.contains(&format!("U=1,i={bg},")), "글 아래 그림은 자리 글자 놓기가 없다");
    // 놓기 번호: 플러그인 놓기 번호(시험 플러그인 그림 1, 이 배경 2) << 8 | 직사각형 차례
    let place = format!("a=p,i={bg},p=513,P={aid},Q=1,H={},V={},c=30,r=6,x=0,y=0,w=16,h=8,z=-1,C=1,q=2", 2 - ax as i32, 20 - ay as i32);
    assert!(cmds.contains(&place), "{place} in {cmds:?}");
    let (b2, cmds) = draw(&mut h, &mut st);
    assert_eq!(cmds, "", "다시 그려도 그대로");
    assert_eq!(anchors(&b2), a, "닻 칸도 그대로");
}

/// 닻 칸 고르기: 앞 칸들 중 차례대로 그대로 빈 칸, 없으면 오른쪽 아래부터 (글·꾸밈 있는 빈칸·넓은 글자의 뒤 반은 건너뛴다)
#[test]
fn anchor_cell_prefers_kept_cells_then_bottom_right() {
    use ratatui::style::{Modifier, Style};
    let mut b = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 6, 3));
    b.set_string(0, 2, "ab", Style::default());
    b.set_string(3, 2, "가", Style::default());
    b.set_string(5, 2, "c", Style::default());
    b.set_string(2, 2, " ", Style::default().add_modifier(Modifier::REVERSED));
    let find = |prev: &[Option<(u16, u16)>]| crate::view::anchor_cell(&b, prev);
    assert_eq!(find(&[]), Some((5, 1)), "맨 아랫줄은 글(0·1·3·5)·반전 빈칸(2)·넓은 글자의 뒤 반(4)뿐: 그 윗줄 오른쪽 끝");
    assert_eq!(find(&[Some((0, 2)), Some((2, 0))]), Some((2, 0)), "앞 칸이 글이면 다음 앞 칸");
    assert_eq!(find(&[Some((1, 1)), Some((2, 0))]), Some((1, 1)), "앞 칸 차례대로");
    assert_eq!(find(&[None, Some((4, 2))]), Some((5, 1)), "넓은 글자의 뒤 반은 앞 칸이어도 쓰지 않는다");
}

/// tmux 안 닻 칸에 떠 있는 창의 글이 오면 다른 빈 칸으로 옮기고 상대 놓기를 다시 보낸다 (떠 있는 창의 빈 칸이면 그대로 쓴다: 닻은
/// 투명하다). 그림 일부를 덮으면 보이는 곳만 놓는다.
/// 바깥 터미널이 상대 놓기를 모르면(under_text = false) 닻도 놓기도 없다
#[test]
fn under_text_in_tmux_anchor_moves_and_crops() {
    let (mut h, mut st, _d) = setup(Mode::Tmux, Some(UNDER_SRC));
    let (b, _) = draw(&mut h, &mut st);
    let (ax, ay) = anchors(&b)[0];
    h.lua.load(format!(r#"CB = porchr.buf.create()
        porchr.win.open(CB, {{ name = "corner", float = {{ relative = "screen", row = {}, col = {}, width = 4, height = 2, zindex = 45 }}, focusable = false }})"#, ay - 1, ax - 2)).exec().unwrap();
    let (b, cmds) = draw(&mut h, &mut st);
    assert_eq!(anchors(&b), vec![(ax, ay)], "빈 떠 있는 창이 덮으면 그 빈 칸을 그대로 쓴다");
    assert_eq!(cmds, "");
    h.lua.load(r#"porchr.buf.set_lines(CB, { "글글", "글글" })"#).exec().unwrap();
    let (b, cmds) = draw(&mut h, &mut st);
    let a = anchors(&b);
    assert_eq!(a.len(), 1, "{a:?}");
    let (nx, ny) = a[0];
    assert!(!((ax - 3..=ax + 2).contains(&nx) && (ay - 1..=ay).contains(&ny)), "덮인 칸을 비켜: {:?} → {:?}", (ax, ay), (nx, ny));
    let (bg, aid) = (5 << 24 | 1, 5 << 24 | 3);
    assert!(cmds.contains(&format!("a=p,i={bg},p=513,P={aid},Q=1,H={},V={},c=30,r=6,", 2 - nx as i32, 20 - ny as i32)), "새 닻에서 다시 놓는다: {cmds:?}");
    assert!(!cmds.contains("a=t,") && !cmds.contains("a=T,"), "자료·닻은 다시 보내지 않는다: {cmds:?}");
    // 그림 왼쪽 10칸을 덮는다 (떠 있는 창은 양옆 한 칸도 지운다: 0~12칸): 13칸부터 31칸까지 19칸
    h.lua.load(r#"porchr.win.open(porchr.buf.create(), { name = "left", float = { relative = "screen", row = 18, col = 1, width = 11, height = 10, zindex = 45 }, focusable = false })"#).exec().unwrap();
    let (b, cmds) = draw(&mut h, &mut st);
    let (nx, ny) = anchors(&b)[0];
    assert!(cmds.contains(&format!("a=p,i={bg},p=513,P={aid},Q=1,H={},V={},c=19,r=6,", 13 - nx as i32, 20 - ny as i32)), "보이는 곳만: {cmds:?}");
    // 이 패인이 보낼 수 없다(숨은 패인·copy-mode): 상대 놓기를 보내기 전에는 닻을 쓰지 않는다 (옛 거리로 엉뚱한 자리에 그리지 않게)
    let (mut h, mut st, _d) = setup(Mode::Tmux, Some(UNDER_SRC));
    st.gfx.lock().unwrap().can_send = Some(|| false);
    let (b, cmds) = draw(&mut h, &mut st);
    assert!(anchors(&b).is_empty(), "보내기 전에는 닻이 없다");
    assert_eq!(cmds, "");
    assert!(st.anim_due.is_some(), "1초 뒤 다시 본다");
    // 상대 놓기를 모르는 바깥 터미널: 그리지 않는다
    let (mut h, mut st, _d) = setup(Mode::Tmux, Some(UNDER_SRC));
    st.gfx.lock().unwrap().under_text = false;
    let (b, cmds) = draw(&mut h, &mut st);
    assert!(anchors(&b).is_empty());
    assert!(!cmds.contains("z=-1") && !cmds.contains("a=T,"), "{cmds:?}");
    let row: String = (2..12).map(|x| b[(x, 20)].symbol().to_string()).collect();
    assert!(row.replace(" ", "").starts_with("배경위글"), "{row:?}");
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

/// 대화 창 그림 상자 (시험 플러그인 fixtures/plugins/imagebox, 화면 시험 "그림 상자·소리"와 같은 것): tmux 안 자리 글자 10x4칸이
/// 대화 끝 네 줄 오른쪽 끝에, 그 줄들의 글은 상자 앞 한 칸까지만. 본문 버퍼 글은 상자가 없을 때와 같다 (float = false로 끄고 맞댄다).
/// 대화 창을 위로 넘기면 상자도 같이 올라간다 (대화 글에 붙는다)
#[test]
fn transcript_box_flows_text_and_scrolls_with_it() {
    let fixture = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/imagebox/init.lua"));
    let mut h = PluginHost::load(&[PluginSource::new("porchr-nvim", nvim()), PluginSource::new("imagebox", fixture)]).expect("시험 플러그인을 읽어야 한다");
    let mut st = UiState::new("s".into(), "/".into(), None);
    st.gfx = std::sync::Arc::new(std::sync::Mutex::new(Gfx::new(Mode::Tmux, 4)));
    h.start(&mut st);
    let words: Vec<String> = (1..=1500).map(|i| format!("w{i:04}")).collect();
    crate::view::tests::push(&mut st, porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text(&words.join(" "), Some("m1".into()))));
    let (b, _) = draw(&mut h, &mut st);
    let cells = placeholders(&b);
    assert_eq!(cells.len(), 40, "10x4칸");
    let (ys, xs): (Vec<u16>, Vec<u16>) = cells.iter().copied().unzip();
    let (y0, y1) = (*ys.iter().min().unwrap(), *ys.iter().max().unwrap());
    assert_eq!((xs.iter().min(), xs.iter().max(), y1 - y0), (Some(&90), Some(&99), 3), "{cells:?}");
    // 상자 옆 줄은 상자 앞 한 칸이 비고, 상자 바로 위 줄은 그 칸까지 글이 있을 수 있다
    for y in y0..=y1 {
        assert_eq!(b[(89, y)].symbol(), " ", "{y}줄");
    }
    // 바뀐 것이 없으면 다시 감지 않는다: 본문 버퍼도 그대로 (전에는 상자가 있으면 그릴 때마다 대화 글 줄 전체를 다시 감고 버퍼를 다시 만들었다)
    let built = st.body.built();
    let (again, _) = draw(&mut h, &mut st);
    assert_eq!(st.body.built(), built, "상자도 줄도 그대로면 본문 버퍼를 다시 만들지 않는다");
    assert_eq!(placeholders(&again), cells);
    let with_box = st.body.text().to_string();
    let rows_with_box = st.body_view().height;
    assert!(rows_with_box > 0);
    let top = st.flow_boxes[0].top;
    // 두 줄 위로 넘기면 상자도 두 줄 아래로 (창 밖 두 줄은 그리지 않는다)
    let view_top = st.wins.view(crate::wins::WinName::TRANSCRIPT).top;
    assert!(view_top > 2, "대화가 창보다 길다: {view_top}");
    st.wins.view_mut(crate::wins::WinName::TRANSCRIPT).top = view_top - 2;
    st.body_follow = false;
    let (b2, _) = draw(&mut h, &mut st);
    let ys2: Vec<u16> = placeholders(&b2).iter().map(|c| c.0).collect();
    assert_eq!((ys2.iter().min(), ys2.len()), (Some(&(y0 + 2)), 20), "상자가 글과 같이 두 줄 아래로, 창 밖 두 줄은 잘린다");
    assert_eq!(st.flow_boxes[0].top, top, "상자 줄은 스크롤과 상관없다");
    assert_eq!(st.body.built(), built, "넘기기만 했다");
    // 글이 더 오면 다시 감는다
    crate::view::tests::push(&mut st, porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text(" 더온글", Some("m1".into()))));
    st.body_follow = true;
    let (b3, _) = draw(&mut h, &mut st);
    assert_ne!(st.body.built(), built);
    assert!(st.body.text().ends_with(" 더온글"));
    assert_eq!(placeholders(&b3).len(), 40, "맨 아래를 따라가면 끝 상자가 다 보인다");
    // 대화 창에서 맨 위로 가면 끝 상자는 창 밖, 입력창으로 돌아와 맨 아래를 따라가면 다시 다 보인다
    st.set_focus(crate::wins::WinName::TRANSCRIPT);
    st.body.goto_row(0, true);
    let (b4, _) = draw(&mut h, &mut st);
    assert_eq!(st.wins.view(crate::wins::WinName::TRANSCRIPT).top, 0);
    assert!(placeholders(&b4).is_empty(), "끝 상자는 대화 끝에 붙어 있다");
    st.set_focus(crate::wins::WinName::INPUT);
    st.body_follow = true;
    let (b5, _) = draw(&mut h, &mut st);
    assert_eq!(placeholders(&b5).len(), 40);
    h.lua.load("porchr.image.set(1, { float = false })").exec().unwrap();
    let _ = draw(&mut h, &mut st);
    assert!(st.flow_boxes.is_empty());
    assert_eq!(st.body.text(), format!("{with_box} 더온글"), "본문 버퍼 글은 상자가 없을 때와 같다");
    assert!(h.sounds_played().is_empty());
}

/// 대화 창 그림 상자의 기본 크기와 세션 거르기: 폭을 주지 않으면 대화 창 폭의 25%, 높이를 주지 않으면 그 폭에 그림 비율대로 (칸 픽셀 크기를
/// 모르면 칸 높이를 폭의 두 배로). seq에 붙은 상자에 `session`을 주면 그 세션을 볼 때만
#[test]
fn transcript_box_default_size_and_session() {
    let (mut h, mut st, _d) = setup(
        Mode::Tmux,
        Some(
            r#"
        local IMG = porchr.image.load("pic.png")
        porchr.on("user_message_chunk", function(ev)
          porchr.image.place(IMG, { win = "transcript", float = "left", anchor = ev.seq, session = "other" })
          porchr.image.place(IMG, { win = "transcript", float = "right", anchor = ev.seq, session = "s" })
        end)
    "#,
        ),
    );
    let feed = |h: &mut PluginHost, st: &mut UiState, seq: u64, body: porchr_proto::EventBody| {
        let v = serde_json::to_value(porchr_proto::Event { seq, session_id: "s".into(), ts: seq, body }).unwrap();
        let ev: porchr_proto::RawEvent = serde_json::from_value(v).unwrap();
        st.apply_event(&ev);
        h.on_event(&ev, st);
    };
    feed(&mut h, &mut st, 1, porchr_proto::EventBody::UserMessageChunk(porchr_proto::ContentChunk::text("질문", None)));
    let words: Vec<String> = (1..=300).map(|i| format!("w{i:03}")).collect();
    feed(&mut h, &mut st, 2, porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text(&words.join(" "), Some("m1".into()))));
    let _ = draw(&mut h, &mut st);
    assert_eq!(st.flow_boxes.len(), 1, "다른 세션의 상자는 놓지 않는다: {:?}", st.flow_boxes);
    let bx = st.flow_boxes[0].clone();
    assert_eq!(bx.side, crate::boxflow::Side::Right);
    let area_w = st.wins.view(crate::wins::WinName::TRANSCRIPT).width + 2;
    assert_eq!(bx.cols, area_w / 4, "폭 기본은 대화 창의 25%");
    // pic.png는 16x8 픽셀: 칸 수 × 1 × 8 / (16 × 2), 올림
    assert_eq!(bx.rows, (bx.cols * 8).div_ceil(32), "높이 기본은 그림 비율대로");
    assert_eq!(bx.top, 0, "질문 블록 첫 줄에");
}

/// clear 상자 (질문 그림 상자처럼 블록에 붙은 상자): 다음 블록은 상자 밑 한 줄 뒤에서, 그 사이 더한 줄은 본문 버퍼에서 커서가 서지 않는
/// 줄이라 `k`가 걸리지 않고 블록 사이 빈 줄로 간다. 본문 버퍼 글은 상자가 없을 때와 같다
#[test]
fn clear_box_pads_rows_the_cursor_skips() {
    let (mut h, mut st, _d) = setup(
        Mode::Tmux,
        Some(
            r#"
        local IMG = porchr.image.load("pic.png")
        porchr.on("user_message_chunk", function(ev)
          porchr.image.place(IMG, { win = "transcript", float = "right", anchor = ev.seq, width = 8, height = 6, clear = true })
        end)
    "#,
        ),
    );
    // 코어 이벤트를 상태와 플러그인 둘 다에 (플러그인이 user_message_chunk에서 상자를 놓는다)
    let feed = |h: &mut PluginHost, st: &mut UiState, seq: u64, body: porchr_proto::EventBody| {
        let v = serde_json::to_value(porchr_proto::Event { seq, session_id: "s".into(), ts: seq, body }).unwrap();
        let ev: porchr_proto::RawEvent = serde_json::from_value(v).unwrap();
        st.apply_event(&ev);
        h.on_event(&ev, st);
    };
    feed(&mut h, &mut st, 1, porchr_proto::EventBody::UserMessageChunk(porchr_proto::ContentChunk::text("질문", None)));
    feed(&mut h, &mut st, 2, porchr_proto::EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text("답 글", Some("m1".into()))));
    let (b, _) = draw(&mut h, &mut st);
    // 상자는 대화 글 0줄부터 6줄 (그림은 상자 안에 비율대로: 자리 글자는 오른쪽 끝 8칸 안)
    let bx = &st.flow_boxes[0];
    assert_eq!((bx.top, bx.rows, bx.cols), (0, 6, 8));
    assert!(placeholders(&b).iter().any(|c| c.1 >= 92), "상자 자리 글자");
    let line = |y: u16| (0..100).map(|x| b[(x, y)].symbol()).collect::<String>();
    let q_y = (0..36).find(|y| line(*y).contains("❯")).unwrap();
    let answer_y = (0..36).find(|y| line(*y).contains("답")).unwrap();
    assert_eq!(answer_y, q_y + 7, "답은 상자 밑 한 줄 뒤 (상자 6줄 + 1)");
    let pads: Vec<usize> = st.body.rows.iter().enumerate().filter(|(_, r)| r.pad).map(|(i, _)| i).collect();
    assert_eq!(pads, vec![2, 3, 4, 5, 6], "질문 0, 블록 사이 1, 더한 줄 2~6, 답 7");
    assert_eq!(st.body.text(), "질문\n\n답 글");
    st.set_focus(crate::wins::WinName::TRANSCRIPT);
    let _ = draw(&mut h, &mut st);
    assert_eq!(st.body.row_of(st.body.cursor()), 7);
    st.body.motion(crate::edit::Motion::Up, None);
    assert_eq!(st.body.row_of(st.body.cursor()), 1, "k는 더한 줄을 건너 블록 사이 빈 줄로");
    st.body.motion(crate::edit::Motion::Up, None);
    assert_eq!(st.body.row_of(st.body.cursor()), 0);
}

/// 세션을 바꿔도 그림을 그린다 (app.rs `attach`와 같은 길: before_switch → for_session → start → 고리): 새 세션 상태는
/// 터미널 백엔드가 쥔 그림 출력 상태(gfx)를 그대로 넘겨받는다. 넘겨받지 않으면 mode가 None인 새 상태라 자리 글자가 없다 (porchr-ui#20)
#[test]
fn session_switch_keeps_gfx() {
    let (mut h, mut st, _d) = setup(Mode::Tmux, None);
    let (b, _) = draw(&mut h, &mut st);
    assert_eq!(placeholders(&b).len(), 72);
    let gfx = st.gfx.clone();
    let info = crate::sessions::tests::info("other", porchr_proto::SessionState::Idle, 9, 9);
    h.before_switch(&mut st);
    let mut next = st.for_session(&info);
    h.start(&mut next);
    assert!(std::sync::Arc::ptr_eq(&next.gfx, &gfx), "백엔드가 쥔 그림 출력 상태 그대로");
    let (b, cmds) = draw(&mut h, &mut next);
    assert_eq!(placeholders(&b).len(), 72, "세션을 바꾼 뒤에도 자리 글자");
    assert_eq!(cmds, "", "보낸 그림을 다시 보내지 않는다");
}

/// 접힌·숨긴 작업 과정(porchr#62) 안 블록의 seq에 붙은 상자는 그다음 보이는 줄에 (작업 과정 뒤 블록 사이 빈 줄: 마지막 글 바로 앞)
#[test]
fn box_in_folded_or_hidden_work_goes_to_the_next_row_shown() {
    let (mut h, mut st, _d) = setup(
        Mode::Tmux,
        Some(
            r#"
        local IMG = porchr.image.load("pic.png")
        porchr.on("tool_call", function(ev)
          porchr.image.place(IMG, { win = "transcript", float = "right", anchor = ev.seq, width = 8, height = 2 })
        end)
    "#,
        ),
    );
    let feed = |h: &mut PluginHost, st: &mut UiState, seq: u64, body: porchr_proto::EventBody| {
        let v = serde_json::to_value(porchr_proto::Event { seq, session_id: "s".into(), ts: seq, body }).unwrap();
        let ev: porchr_proto::RawEvent = serde_json::from_value(v).unwrap();
        st.apply_event(&ev);
        h.on_event(&ev, st);
    };
    use porchr_proto::{ContentChunk, EventBody};
    let tool = serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": "t1", "title": "읽기", "status": "completed"}})).unwrap();
    feed(&mut h, &mut st, 1, EventBody::UserMessageChunk(ContentChunk::text("질문", Some("u1".into()))));
    feed(&mut h, &mut st, 2, EventBody::AgentThoughtChunk(ContentChunk::text("생각", Some("t1".into()))));
    feed(&mut h, &mut st, 3, tool);
    feed(&mut h, &mut st, 4, EventBody::AgentMessageChunk(ContentChunk::text("답 글", Some("m1".into()))));
    feed(&mut h, &mut st, 5, EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false)));
    assert_eq!(st.transcript.work_spans(), vec![1..3]);
    let _ = draw(&mut h, &mut st);
    let row_of = |st: &UiState, i: usize| st.body.row_of(st.body.item_start(i).unwrap());
    assert_eq!(st.flow_boxes[0].top, row_of(&st, 2), "펼침: 도구 블록 줄에");
    let k = st.transcript.block_key(1);
    st.transcript.work.set_folded(k, true);
    let _ = draw(&mut h, &mut st);
    assert_eq!(st.flow_boxes[0].top + 1, row_of(&st, 3), "접힘: 접힌 줄 다음 줄 (마지막 글 앞 빈 줄)");
    st.hide_work = true;
    let _ = draw(&mut h, &mut st);
    assert_eq!(row_of(&st, 3), 2, "숨김: 질문 다음 빈 줄 뒤가 마지막 글");
    assert_eq!(st.flow_boxes[0].top + 1, row_of(&st, 3), "숨김: 질문 뒤 빈 줄 (마지막 글 앞)");
}
