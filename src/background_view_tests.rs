//! 화면 배경·창 배경 그리기 시험 (background.rs → view.rs `stamp_backgrounds`·`stamp_drawn_bg` → graphics.rs 놓기): 시험 플러그인이 배치
//! [왼쪽 창 side(테두리, 20칸) | 대화 창 / 빈 줄 하나 / 입력창(3줄)]을 짜고 배경을 정한다. 바로 놓기(kitty)에서 터미널에 낼 놓기 명령을 풀어
//! 놓기 번호마다 덮는 화면 칸을 맞댄다
use super::*;
use crate::graphics::{Gfx, Mode};
use ratatui::layout::Rect;
use std::collections::{BTreeMap, BTreeSet};

const W: u16 = 100;
const H: u16 = 36;

const LAYOUT: &str = r#"
    BG = assert(porchr.image.load("pic.png"))
    SIDE = porchr.buf.create()
    porchr.buf.set_lines(SIDE, { "옆 창 글" })
    porchr.win.open(SIDE, { name = "side", border = "single", focusable = false })
    porchr.layout.set(function()
      return { dir = "row", { win = "side", size = 20 }, { dir = "col", { win = "transcript", grow = 1 }, { gap = 1 }, { win = "input", size = 3 } } }
    end)
"#;

fn setup(mode: Mode, src: &str) -> (PluginHost, UiState, crate::testdir::TestDir) {
    setup_with(mode, src, UiState::new("s".into(), "/".into(), None))
}

fn setup_with(mode: Mode, src: &str, mut st: UiState) -> (PluginHost, UiState, crate::testdir::TestDir) {
    let d = crate::testdir::TestDir::new("bg-view");
    std::fs::write(d.join("extra.lua"), format!("{LAYOUT}\n{src}")).unwrap();
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/image/pic.png"), d.join("pic.png")).unwrap();
    let mut h = PluginHost::load(&[PluginSource::new("extra", d.join("extra.lua"))]).expect("시험 플러그인을 읽어야 한다");
    st.gfx = std::sync::Arc::new(std::sync::Mutex::new(Gfx::new(mode, 4)));
    h.start(&mut st);
    (h, st, d)
}

fn draw_at(h: &mut PluginHost, st: &mut UiState, w: u16, hh: u16) -> (ratatui::buffer::Buffer, String) {
    h.fire_ui(st, Rect::new(0, 0, w, hh));
    // 그린 화면 칸 (터미널로 보내는 것은 표식 단 칸을 건너뛰어 테스트 터미널 칸에는 글이 없을 수 있다)
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, hh)).unwrap();
    let buf = t.draw(|f| crate::view::draw(f, st)).unwrap().buffer.clone();
    let cmds = st.gfx.lock().unwrap().take_pending();
    (buf, cmds)
}

fn draw(h: &mut PluginHost, st: &mut UiState) -> (ratatui::buffer::Buffer, String) {
    draw_at(h, st, W, H)
}

/// 놓기 하나 (바로 놓기): 화면 자리·크기, z
#[derive(Debug, Clone, Copy)]
struct Placed {
    x: u16,
    y: u16,
    c: u16,
    r: u16,
    z: i32,
}

/// 낸 명령에서 바로 놓기를 푼다: 놓기 번호의 위 24비트(놓기 열쇠) → 놓기들 (`\x1b[줄;칸H\x1b_Ga=p,…,p=…,c=…,r=…,…,z=…`)
fn places(cmds: &str) -> BTreeMap<u32, Vec<Placed>> {
    let mut out: BTreeMap<u32, Vec<Placed>> = BTreeMap::new();
    for part in cmds.split("\x1b[").skip(1) {
        let Some((pos, rest)) = part.split_once('H') else { continue };
        let Some(ctrl) = rest.strip_prefix("\x1b_Ga=p,") else { continue };
        let Some((y, x)) = pos.split_once(';') else { continue };
        let ctrl = ctrl.split(['\x1b', ';']).next().unwrap();
        let f: BTreeMap<&str, i64> = ctrl.split(',').filter_map(|kv| kv.split_once('=')).filter_map(|(k, v)| v.parse().ok().map(|v| (k, v))).collect();
        let p = Placed { x: x.parse::<u16>().unwrap() - 1, y: y.parse::<u16>().unwrap() - 1, c: f["c"] as u16, r: f["r"] as u16, z: f["z"] as i32 };
        out.entry((f["p"] as u32) >> 8).or_default().push(p);
    }
    out
}

/// 터미널에 남은 놓기 (그림 번호, 놓기 번호 → 놓기): 다시 그리면 바뀐 놓기만 다시 내니 명령을 차례로 쌓는다
#[derive(Default)]
struct Term(BTreeMap<(i64, i64), Placed>);

impl Term {
    fn feed(&mut self, cmds: &str) {
        let segs: Vec<&str> = cmds.split("\x1b_G").collect();
        for (k, seg) in segs.iter().enumerate().skip(1) {
            let ctrl = seg.split(['\x1b', ';']).next().unwrap();
            let f: BTreeMap<&str, &str> = ctrl.split(',').filter_map(|kv| kv.split_once('=')).collect();
            let num = |k: &str| f.get(k).and_then(|v| v.parse::<i64>().ok());
            match (f.get("a").copied(), f.get("d").copied()) {
                (Some("p"), _) => {
                    let prev = segs[k - 1];
                    let pos = &prev[prev.rfind("\x1b[").unwrap() + 2..prev.len() - 1];
                    let (y, x) = pos.split_once(';').unwrap();
                    let q = Placed { x: x.parse::<u16>().unwrap() - 1, y: y.parse::<u16>().unwrap() - 1, c: num("c").unwrap() as u16, r: num("r").unwrap() as u16, z: num("z").unwrap() as i32 };
                    self.0.insert((num("i").unwrap(), num("p").unwrap()), q);
                }
                (Some("d"), Some("i")) => {
                    self.0.remove(&(num("i").unwrap(), num("p").unwrap()));
                }
                (Some("d"), Some("I")) => {
                    let i = num("i").unwrap();
                    self.0.retain(|(id, _), _| *id != i);
                }
                _ => {}
            }
        }
    }

    /// 놓기 열쇠(놓기 번호의 위 24비트) → 놓기들
    fn places(&self) -> BTreeMap<u32, Vec<Placed>> {
        let mut out: BTreeMap<u32, Vec<Placed>> = BTreeMap::new();
        for ((_, pid), q) in &self.0 {
            out.entry((*pid as u32) >> 8).or_default().push(*q);
        }
        out
    }
}

/// 놓기들이 덮는 화면 칸
fn cells(ps: &[Placed]) -> BTreeSet<(u16, u16)> {
    ps.iter().flat_map(|p| (p.y..p.y + p.r).flat_map(move |y| (p.x..p.x + p.c).map(move |x| (x, y)))).collect()
}

fn rect_cells(r: Rect) -> BTreeSet<(u16, u16)> {
    (r.y..r.y + r.height).flat_map(|y| (r.x..r.x + r.width).map(move |x| (x, y))).collect()
}

fn all(w: u16, h: u16) -> BTreeSet<(u16, u16)> {
    rect_cells(Rect::new(0, 0, w, h))
}

/// 마지막 그림에서 창의 자리 (붙은 창·떠 있는 창)
fn rect_of(st: &UiState, name: &str) -> Rect {
    st.mouse_wins.iter().find(|(n, _)| n.name() == name).map(|(_, r)| *r).unwrap_or_else(|| panic!("{name} 창이 없다: {:?}", st.mouse_wins))
}

const SCREEN: u32 = (crate::background::SCREEN_KEY as u32) & 0x00FF_FFFF;

fn win(name: &str) -> u32 {
    (crate::background::win_key(name) as u32) & 0x00FF_FFFF
}

fn float_screen(name: &str) -> u32 {
    (crate::background::float_screen_key(name) as u32) & 0x00FF_FFFF
}

/// 화면 배경만: 모든 창·테두리·창 사이 빈 줄 밑에 놓기 하나로 이어진다. 입력창은 기본으로 비치지 않는다 (테두리까지 빠진다).
/// 테마가 바탕을 칠하지 않으니 바탕색이 있는 칸 밑(z). 다시 그려도 그대로
#[test]
fn screen_background_covers_all_but_the_input() {
    let (mut h, mut st, _d) = setup(Mode::Kitty, r#"porchr.image.background("screen", BG)"#);
    let (b, cmds) = draw(&mut h, &mut st);
    let p = places(&cmds);
    assert_eq!(p.keys().copied().collect::<Vec<_>>(), vec![SCREEN], "화면 배경 놓기 하나 (조각은 합친다): {cmds:?}");
    let input = rect_of(&st, "input");
    let want: BTreeSet<_> = all(W, H).difference(&rect_cells(input)).copied().collect();
    assert_eq!(cells(&p[&SCREEN]), want, "입력창 자리만 빠진다 (입력창 {input:?})");
    assert!(p[&SCREEN].iter().all(|q| q.z == crate::background::Z_UNDER_CELL_BG));
    assert!(cells(&p[&SCREEN]).contains(&(0, 0)), "옆 창 테두리");
    assert!(cells(&p[&SCREEN]).contains(&(30, input.y - 1)), "대화 창과 입력창 사이 빈 줄");
    let row: String = (1..19).map(|x| b[(x, 1)].symbol().to_string()).collect();
    assert!(row.replace(' ', "").starts_with("옆창글"), "글은 그대로: {row:?}");
    assert_eq!(cmds.matches("a=t,f=100,").count(), 1, "그림 자료는 한 번");
    let (_, cmds) = draw(&mut h, &mut st);
    assert_eq!(cmds, "", "다시 그려도 그대로");
}

/// 창 배경은 그 창 자리를 덮는다 (기본: 테두리까지). 그 자리는 화면 배경에서 빠진다. border = false면 틀 안만, 테두리에는 화면 배경이 비친다
#[test]
fn window_background_takes_its_place_out_of_the_screen() {
    let (mut h, mut st, _d) = setup(Mode::Kitty, r#"porchr.image.background("screen", BG); porchr.image.background("side", BG)"#);
    let (_, cmds) = draw(&mut h, &mut st);
    let p = places(&cmds);
    let (side, input) = (rect_of(&st, "side"), rect_of(&st, "input"));
    assert_eq!(cells(&p[&win("side")]), rect_cells(side), "옆 창 배경은 테두리까지");
    let want: BTreeSet<_> = all(W, H).difference(&rect_cells(input)).filter(|c| !rect_cells(side).contains(c)).copied().collect();
    assert_eq!(cells(&p[&SCREEN]), want);
    h.lua.load(r#"porchr.image.background("side", BG, { border = false, fit = "fill" })"#).exec().unwrap();
    let (_, cmds) = draw(&mut h, &mut st);
    let p = places(&cmds);
    let inner = Rect::new(side.x + 1, side.y + 1, side.width - 2, side.height - 2);
    assert_eq!(cells(&p[&win("side")]), rect_cells(inner), "border = false면 틀 안만");
    assert!(cells(&p[&SCREEN]).contains(&(side.x, side.y)) && cells(&p[&SCREEN]).contains(&(side.x + side.width - 1, 5)), "테두리에는 화면 배경");
    assert!(!cells(&p[&SCREEN]).contains(&(inner.x, inner.y)));
}

/// window가 둘 이상이면 window마다 비워 둔 맨 오른쪽 칸(지금 window 표시 자리)도 그 window의 배경이다 (대화 창 배경이 한 칸 모자라 화면
/// 배경 띠가 보이지 않게)
#[test]
fn window_background_covers_the_reserved_right_column() {
    let (mut h, mut st, _d) = setup(Mode::Kitty, r#"porchr.image.background("screen", BG); porchr.image.background("transcript", BG)"#);
    st.set_focus(crate::keymap::WinName::TRANSCRIPT);
    st.handle(crate::keymap::Action::WindowVsplit);
    let (_, cmds) = draw(&mut h, &mut st);
    let p = places(&cmds);
    let t = rect_of(&st, "transcript");
    let edge = (t.x + t.width, t.y);
    assert!(rect_of(&st, "transcript").width > 0 && st.tab.order().len() == 2);
    assert!(cells(&p[&win("transcript")]).contains(&edge), "대화 창 배경이 비워 둔 칸까지: {t:?}");
    assert!(!cells(&p[&SCREEN]).contains(&edge), "그 칸은 화면 배경에서 빠진다");
}

/// 입력창 "screen"이면 화면 배경이 비치고, 창 "none"이면 그 창 자리(테두리까지)에 배경이 없다. nil은 정한 것을 지운다 (기본값으로)
#[test]
fn screen_and_none_values() {
    let (mut h, mut st, _d) = setup(Mode::Kitty, r#"porchr.image.background("screen", BG); porchr.image.background("input", "screen"); porchr.image.background("side", "none")"#);
    let (_, cmds) = draw(&mut h, &mut st);
    let p = places(&cmds);
    let side = rect_of(&st, "side");
    let want: BTreeSet<_> = all(W, H).difference(&rect_cells(side)).copied().collect();
    assert_eq!(cells(&p[&SCREEN]), want, "입력창은 비치고 옆 창은 빠진다");
    h.lua.load(r#"porchr.image.background("side", nil); porchr.image.background("input", nil)"#).exec().unwrap();
    let (_, cmds) = draw(&mut h, &mut st);
    let p = places(&cmds);
    let input = rect_of(&st, "input");
    let want: BTreeSet<_> = all(W, H).difference(&rect_cells(input)).copied().collect();
    assert_eq!(cells(&p[&SCREEN]), want, "기본값으로: 옆 창은 비치고 입력창은 빠진다");
    h.lua.load(r#"porchr.image.background("screen", nil)"#).exec().unwrap();
    let (_, cmds) = draw(&mut h, &mut st);
    assert!(places(&cmds).is_empty() && cmds.contains("a=d,"), "치우면 놓기를 지운다: {cmds:?}");
}

/// 떠 있는 창 자리(양옆 한 칸까지: 떠 있는 창은 그 칸도 지운다)는 화면 배경에서 빠진다. 그 창에 "screen"이면 창 자리에 화면 배경 조각
/// (창 자리는 NormalFloat 바탕이라 따로 놓기), 양옆 한 칸에도 화면 배경. 그림이면 창 배경, border = false면 테두리에 화면 배경 조각
#[test]
fn floating_windows_are_left_out_unless_asked() {
    let float = r#"porchr.win.open(porchr.buf.create(), { name = "pop", float = { relative = "screen", row = 10, col = 40, width = 20, height = 6, zindex = 50 }, border = "single", focusable = false })"#;
    let (mut h, mut st, _d) = setup(Mode::Kitty, &format!(r#"porchr.image.background("screen", BG); {float}"#));
    let mut term = Term::default();
    let mut frame = |h: &mut PluginHost, st: &mut UiState| {
        let (_, cmds) = draw(h, st);
        term.feed(&cmds);
        term.places()
    };
    let p = frame(&mut h, &mut st);
    let (pop, input) = (rect_of(&st, "pop"), rect_of(&st, "input"));
    assert_eq!(pop, Rect::new(40, 10, 20, 6));
    let cleared = Rect::new(39, 10, 22, 6);
    let want: BTreeSet<_> = all(W, H).difference(&rect_cells(input)).filter(|c| !rect_cells(cleared).contains(c)).copied().collect();
    assert_eq!(cells(&p[&SCREEN]), want, "떠 있는 창과 양옆 한 칸이 빠진다");
    h.lua.load(r#"porchr.image.background("pop", "screen")"#).exec().unwrap();
    let p = frame(&mut h, &mut st);
    let in_pop = float_screen("pop");
    assert_eq!(p.keys().copied().collect::<BTreeSet<_>>(), BTreeSet::from([SCREEN, in_pop]), "화면 배경과 창 자리 조각");
    assert_eq!(cells(&p[&in_pop]), rect_cells(pop), "\"screen\"이면 떠 있는 창 자리에도");
    let sides: BTreeSet<_> = rect_cells(cleared).difference(&rect_cells(pop)).copied().collect();
    let want: BTreeSet<_> = all(W, H).difference(&rect_cells(input)).filter(|c| !rect_cells(pop).contains(c)).copied().collect();
    assert_eq!(cells(&p[&SCREEN]), want, "양옆 지운 칸에도 화면 배경 (창 자리는 따로)");
    assert!(sides.is_subset(&cells(&p[&SCREEN])));
    assert!(p[&in_pop].iter().all(|q| q.z == crate::background::Z_UNDER_CELL_BG), "바탕 없는 테마: 화면 배경과 같은 z");
    h.lua.load(r#"porchr.image.background("pop", BG)"#).exec().unwrap();
    let p = frame(&mut h, &mut st);
    assert_eq!(cells(&p[&win("pop")]), rect_cells(pop), "떠 있는 창 배경");
    assert!(cells(&p[&SCREEN]).is_disjoint(&rect_cells(pop)));
    assert!(sides.is_subset(&cells(&p[&SCREEN])), "그림이어도 양옆 한 칸은 화면 배경");
    assert!(!p.contains_key(&in_pop), "창 자리 화면 배경 조각은 지운다");
    h.lua.load(r#"porchr.image.background("pop", BG, { border = false })"#).exec().unwrap();
    let p = frame(&mut h, &mut st);
    let inner = Rect::new(41, 11, 18, 4);
    assert_eq!(cells(&p[&win("pop")]), rect_cells(inner), "border = false면 틀 안만");
    let border: BTreeSet<_> = rect_cells(pop).difference(&rect_cells(inner)).copied().collect();
    assert_eq!(cells(&p[&in_pop]), border, "테두리에는 화면 배경 조각");
}

/// 떠 있는 창 옆 지운 칸의 화면 배경도 붙은 창 그림의 구멍(입력창 기본 none)은 뺀다
#[test]
fn floating_sides_keep_the_docked_holes() {
    let float = r#"porchr.win.open(porchr.buf.create(), { name = "pop", float = { relative = "screen", row = 33, col = 40, width = 20, height = 3, zindex = 50 }, focusable = false })"#;
    let (mut h, mut st, _d) = setup(Mode::Kitty, &format!(r#"porchr.image.background("screen", BG); porchr.image.background("pop", "screen"); {float}"#));
    let (_, cmds) = draw(&mut h, &mut st);
    let p = places(&cmds);
    let input = rect_of(&st, "input");
    assert_eq!(input.y, 33, "떠 있는 창이 입력창 위에");
    let got = cells(&p[&SCREEN]);
    assert!(rect_cells(input).is_disjoint(&got), "입력창 자리의 양옆 칸에도 화면 배경을 깔지 않는다");
    assert_eq!(cells(&p[&float_screen("pop")]), rect_cells(Rect::new(40, 33, 20, 3)), "떠 있는 창 자리는 \"screen\"");
}

/// 떠 있는 창 자리는 NormalFloat 바탕: 그것만 칠하는 테마면 그 자리의 조각만 바탕색 위 (양옆 한 칸과 나머지 화면은 Normal이라 바탕색 밑)
#[test]
fn floating_pieces_follow_the_float_background() {
    let float = r#"porchr.win.open(porchr.buf.create(), { name = "pop", float = { relative = "screen", row = 10, col = 40, width = 20, height = 6, zindex = 50 }, border = "single", focusable = false })"#;
    let (mut h, mut st, _d) = setup(Mode::Kitty, &format!(r#"porchr.image.background("screen", BG); porchr.image.background("pop", "screen"); {float}"#));
    let (t, _) = crate::theme::Theme::parse("x", "[hl]\nNormalFloat = { fg = \"#000000\", bg = \"#222222\" }\n").unwrap();
    crate::theme::set_current(std::sync::Arc::new(t));
    let (_, cmds) = draw(&mut h, &mut st);
    crate::theme::set_current(crate::theme::test_terminal());
    let p = places(&cmds);
    assert!(p[&float_screen("pop")].iter().all(|q| q.z == crate::background::Z_OVER_CELL_BG), "{cmds:?}");
    assert!(p[&SCREEN].iter().all(|q| q.z == crate::background::Z_UNDER_CELL_BG), "{cmds:?}");
}

/// 답 창에 포커스가 있으면 떠 있는 창 위에 다시 그린다: 그 자리 배경도 다시 (지운 칸이 배경에서 빠지지 않게). 엔진 최소판·플러그인 답 창 둘 다
#[test]
fn answer_window_redrawn_over_floats_keeps_its_background() {
    let layout = r#"
      porchr.image.background("screen", BG)
      porchr.win.open(porchr.buf.create(), { name = "pop", float = { relative = "screen", row = 32, col = 40, width = 20, height = 3, zindex = 50 }, focusable = false })
      porchr.layout.set(function()
        return { dir = "row", { win = "side", size = 20 }, { dir = "col", { win = "transcript", grow = 1 }, { win = "permission", size = "content" }, { win = "input", size = 3 } } }
      end)
    "#;
    let claim = r#"
      local b = porchr.buf.create()
      porchr.win.open(b, { name = "permission", border = "single" })
      porchr.on_ui("asks", function()
        local a = (porchr.asks() or {})[1]
        if a then porchr.buf.set_lines(b, { "시험 답 창 " .. a.request_id }); porchr.ask.claim(a.request_id) end
      end)
    "#;
    for (what, src) in [("최소판", layout.to_string()), ("플러그인 답 창", format!("{layout}\n{claim}"))] {
        let st = crate::view::tests::state_with("permission", true);
        assert_eq!(st.focus, crate::wins::WinName::PERMISSION, "답 창에 포커스");
        let (mut h, mut st, _d) = setup_with(Mode::Kitty, &src, st);
        let mut term = Term::default();
        term.feed(&draw(&mut h, &mut st).1);
        let (b, cmds) = draw(&mut h, &mut st);
        term.feed(&cmds);
        let perm = rect_of(&st, "permission");
        assert_eq!(st.mouse_wins.iter().filter(|(n, _)| n.name() == "permission").map(|(_, r)| *r).collect::<Vec<_>>(), vec![perm, perm], "{what}: 붙은 자리에 다시 그렸다");
        assert!(perm.intersects(Rect::new(40, 32, 20, 3)), "{what}: 떠 있는 창이 답 창 위에 ({perm:?})");
        let shown: String = (perm.y..perm.y + perm.height).flat_map(|y| (perm.x..perm.x + perm.width).map(move |x| (x, y))).map(|c| b[c].symbol().to_string()).collect();
        assert!(!shown.trim().is_empty(), "{what}: 답 창을 그렸다");
        let got = term.places().get(&SCREEN).map(|p| cells(p)).unwrap_or_default();
        assert!(rect_cells(perm).is_subset(&got), "{what}: 다시 그린 답 창 자리 모두에 화면 배경 (빠진 칸 {:?})", rect_cells(perm).difference(&got).take(5).collect::<Vec<_>>());
    }
}

/// 엔진의 자동완성 메뉴 자리는 화면 배경에서 빠진다 (입력창이 비치게 해도 메뉴 자리는 빠진다)
#[test]
fn completion_menu_is_left_out() {
    use porchr_proto::AvailableCommand;
    // 입력창은 글 줄만큼 (`size = "content"`: 고정 크기면 입력창 글을 그리지 않는다)
    let src = r#"
      porchr.image.background("screen", BG); porchr.image.background("input", "screen")
      porchr.layout.set(function()
        return { dir = "row", { win = "side", size = 20 }, { dir = "col", { win = "transcript", grow = 1 }, { win = "input", size = "content" } } }
      end)
    "#;
    let (mut h, mut st, _d) = setup(Mode::Kitty, src);
    st.transcript.commands = vec![AvailableCommand::named("compact"), AvailableCommand::named("context")];
    for c in "/co".chars() {
        st.input.insert_char(c);
    }
    st.completion_refresh();
    let (b, cmds) = draw(&mut h, &mut st);
    let y = (0..H).find(|&y| (0..W).map(|x| b[(x, y)].symbol().to_string()).collect::<String>().contains("/compact")).expect("자동완성 메뉴");
    let x = (0..W).find(|&x| b[(x, y)].symbol() == "/" && b[(x + 1, y)].symbol() == "c").unwrap();
    let got = cells(&places(&cmds)[&SCREEN]);
    assert!(!got.contains(&(x, y)) && !got.contains(&(x + 3, y)), "메뉴 글 칸은 빠진다");
    assert!(got.contains(&(W - 1, y)), "같은 줄의 메뉴 밖은 화면 배경");
    let input = rect_of(&st, "input");
    assert!(got.contains(&(input.x + input.width - 1, input.y + 1)), "입력창은 비친다");
}

/// 설정 파일 [ui.background]가 플러그인을 이긴다: screen = "none"이면 플러그인이 놓아도 없고, 설정의 창 그림은 플러그인 것 대신.
/// 설정 파일 그림은 플러그인이 쥐지 않아도 터미널에서 지우지 않는다
#[test]
fn config_wins_over_plugin() {
    let (mut h, mut st, _d) = setup(Mode::Kitty, r#"porchr.image.background("screen", BG); porchr.image.background("side", "none")"#);
    let mut cfg = BTreeMap::new();
    cfg.insert("screen".to_string(), crate::background::Value::None);
    crate::background::set_config(cfg);
    let (_, cmds) = draw(&mut h, &mut st);
    assert!(places(&cmds).is_empty(), "설정 screen = none: {cmds:?}");
    let pic = std::sync::Arc::new(crate::image_api::decode(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/image/pic.png"))).unwrap());
    let mut cfg = BTreeMap::new();
    cfg.insert("side".to_string(), crate::background::Value::Image { pic, fit: crate::graphics::Fit::Cover, border: true });
    crate::background::set_config(cfg);
    let (_, cmds) = draw(&mut h, &mut st);
    let p = places(&cmds);
    let side = rect_of(&st, "side");
    assert_eq!(cells(&p[&win("side")]), rect_cells(side), "설정의 옆 창 그림이 플러그인 none을 이긴다");
    assert!(cells(&p[&SCREEN]).is_disjoint(&rect_cells(side)), "설정에 없는 screen은 플러그인 것");
    assert_eq!(cmds.matches("a=t,f=100,").count(), 2, "그림 둘 (플러그인 것·설정 것)");
    let (_, cmds) = draw(&mut h, &mut st);
    assert!(!cmds.contains("a=d,"), "설정 그림을 지우지 않는다: {cmds:?}");
    crate::background::set_config(BTreeMap::new());
}

/// 테마가 바탕을 칠하면 바탕색 위·글 밑 (모든 칸에 바탕색이 있다)
#[test]
fn painted_theme_puts_backgrounds_over_cell_colors() {
    let (mut h, mut st, _d) = setup(Mode::Kitty, r#"porchr.image.background("screen", BG)"#);
    let (t, _) = crate::theme::Theme::parse("x", "[hl]\nNormal = { fg = \"#000000\", bg = \"#eeeeee\" }\n").unwrap();
    crate::theme::set_current(std::sync::Arc::new(t));
    let (_, cmds) = draw(&mut h, &mut st);
    crate::theme::set_current(crate::theme::test_terminal());
    assert!(places(&cmds)[&SCREEN].iter().all(|q| q.z == crate::background::Z_OVER_CELL_BG), "{cmds:?}");
}

/// 상자 한 변 297칸 한도(자리 글자)는 배경에 없다: 넓은 화면에서도 화면 전체
#[test]
fn wide_screens_are_not_capped() {
    let (mut h, mut st, _d) = setup(Mode::Kitty, r#"porchr.image.background("screen", BG); porchr.image.background("input", "screen")"#);
    let (_, cmds) = draw_at(&mut h, &mut st, 320, 20);
    let p = places(&cmds);
    assert_eq!(cells(&p[&SCREEN]), all(320, 20), "{cmds:?}");
}

/// tmux 안: 화면 배경도 빈 칸 하나의 닻에서 상대 놓기. 바깥 터미널이 상대 놓기를 모르면 그리지 않는다
#[test]
fn tmux_places_relative_to_the_anchor() {
    let (mut h, mut st, _d) = setup(Mode::Tmux, r#"porchr.image.background("screen", BG)"#);
    let (b, cmds) = draw(&mut h, &mut st);
    let anchors = (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).filter(|&(x, y)| b[(x, y)].symbol().starts_with(crate::graphics::PLACEHOLDER)).count();
    assert_eq!(anchors, 1, "닻 하나");
    assert!(cmds.contains(&format!(",p={},P=", SCREEN << 8 | 1)), "닻의 상대 놓기: {cmds:?}");
    let (mut h, mut st, _d) = setup(Mode::Tmux, r#"porchr.image.background("screen", BG)"#);
    st.gfx.lock().unwrap().under_text = false;
    let (_, cmds) = draw(&mut h, &mut st);
    assert!(!cmds.contains("a=p"), "{cmds:?}");
    // 못 그리는 터미널도 칸을 바꾸지 않는다
    let (mut h, mut st, _d) = setup(Mode::None, r#"porchr.image.background("screen", BG)"#);
    let (b, cmds) = draw(&mut h, &mut st);
    assert_eq!(cmds, "");
    assert!(!b[(0, 0)].skip);
}
