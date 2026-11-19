//! 배치 나무와 풀기 (로드맵 UP-2a1, ADR-0039). 화면은 나무 하나다: 마디는 창(이름), 가로·세로 나누기, 사이 줄.
//! 나무를 화면 크기로 풀어 창마다 자리를 낸다. 지금은 엔진의 내장 기본 배치(`wins::builtin_layout`)만 이것을 쓰고,
//! 플러그인 API 3의 `porchr.layout.set`(UP-2a2)이 같은 나무를 Lua로 내놓는다.
//!
//! 크기 (마디의 나누는 쪽 길이):
//! - `size = None`: 남은 것 (`grow` 비율로 나눈다). 크기를 정한 마디를 다 놓고 남은 칸
//! - `Cells(n)`: n칸. `Pct(p)`: 부모의 p%. 남는 칸이 모자라도 줄이지 않는다
//! - `Content`: 창이 원하는 만큼 (입력창의 글 줄 수 등). 나누기 마디면 안 마디를 다 더한 것
//! - `max`: 여럿이면 그중 큰 것까지 (`{"60%", 8}` = 60%, 낮은 화면에서도 8칸까지는). `Content` 마디만 본다
//! - `min`: 그 아래로는 줄이지 않는다 (원하는 크기가 더 작으면 그 크기). 남은 것 마디의 `min`은 다른 마디가 남겨 둘 칸이다
//!   (그 아래로 줄 수는 있다: 화면이 아주 낮을 때)
//!
//! 정하는 차례: 크기를 정한 마디를 뒤(아래·오른쪽)에서 앞으로, `Content` 마디는 그때 남은 칸(앞쪽 남은 것 마디의 `min`을 빼고)까지.
//! 그다음 사이 줄(`when_min`: 남은 칸이 이보다 많을 때만), 마지막에 남은 것 마디. 그래서 아래 것(입력창·머리줄)이 먼저 자리를 잡고
//! 대화 창이 남은 칸을 갖는다 (지금 화면 그대로).
//!
//! 떠 있는 창 `float_if`: 흐름에서 빠지고 부모의 그 쪽 가장자리(남은 것 마디보다 앞이면 처음, 뒤면 끝)에 뜬다. 포커스가 있을 때만
//! 보인다 (좁은 화면의 트리·보드, ADR-0017·0020). 창 이동의 기하(`Mode::Nav`)에서는 붙었을 때의 자리로 친다.

use crate::wins::WinName;
use ratatui::layout::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    /// 가로로 늘어선다 (왼쪽 → 오른쪽)
    Row,
    /// 세로로 늘어선다 (위 → 아래)
    Col,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Cells(u16),
    Pct(u16),
    Content,
}

impl Size {
    /// 칸 수 (`Content`는 None)
    fn cells(self, parent: u16) -> Option<u16> {
        match self {
            Size::Cells(n) => Some(n),
            Size::Pct(p) => Some((parent as u32 * p as u32 / 100) as u16),
            Size::Content => None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Kind {
    Win(WinName),
    Split(Dir, Vec<Node>),
    /// 사이 줄: 남은 칸이 `when_min`보다 많을 때만 `size`칸. `when_shown`이 있으면 그 창 중 하나가 보일 때만
    /// (진행 줄 위 빈 줄, 답 창·입력창 위 빈 줄: 플러그인 배치 `porchr.layout.set`)
    Gap { size: u16, when_min: u16, when_shown: Vec<WinName> },
}

#[derive(Debug, Clone)]
pub struct Node {
    pub kind: Kind,
    /// None이면 남은 것
    pub size: Option<Size>,
    pub grow: u16,
    pub min: Option<Size>,
    pub max: Vec<Size>,
    pub float_if: bool,
    /// 세로 나누기의 위 여백. 안 마디의 `min`(고정 크기는 그 크기) 합만큼은 남기고 준다 (숨은 창도 센다: 창이 뜨고 질 때 여백이 흔들리지 않게)
    pub pad_top: u16,
}

impl Node {
    fn new(kind: Kind) -> Node {
        Node { kind, size: None, grow: 1, min: None, max: vec![], float_if: false, pad_top: 0 }
    }
    pub fn win(name: WinName) -> Node {
        Node::new(Kind::Win(name))
    }
    pub fn row(children: Vec<Node>) -> Node {
        Node::new(Kind::Split(Dir::Row, children))
    }
    pub fn col(children: Vec<Node>) -> Node {
        Node::new(Kind::Split(Dir::Col, children))
    }
    pub fn gap(size: u16, when_min: u16) -> Node {
        Node::new(Kind::Gap { size, when_min, when_shown: vec![] })
    }
    /// 사이 줄을 이 창들 중 하나가 보일 때만
    pub fn when_shown(mut self, wins: Vec<WinName>) -> Node {
        if let Kind::Gap { when_shown, .. } = &mut self.kind {
            *when_shown = wins;
        }
        self
    }
    pub fn size(mut self, s: Size) -> Node {
        self.size = Some(s);
        self
    }
    pub fn min(mut self, s: Size) -> Node {
        self.min = Some(s);
        self
    }
    pub fn max(mut self, s: Size) -> Node {
        self.max.push(s);
        self
    }
    pub fn float_if(mut self, on: bool) -> Node {
        self.float_if = on;
        self
    }
    pub fn pad_top(mut self, n: u16) -> Node {
        self.pad_top = n;
        self
    }
}

/// 풀 때 창에 묻는 것
pub trait Query {
    /// 이 창이 배치에 있나 (없거나 숨은 창은 0칸)
    fn shown(&mut self, w: WinName, mode: Mode) -> bool;
    /// `Content` 크기: 나누는 쪽(`dir`)으로 원하는 칸. `cross`는 다른 쪽 칸 (세로 나누기면 폭)
    fn content(&mut self, w: WinName, dir: Dir, cross: u16) -> u16;
    /// 떠 있는 창은 포커스가 있을 때만 보인다
    fn focused(&self, w: WinName) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// 그릴 자리
    Draw,
    /// 창 이동의 기하: 떠 있는 창도 붙었을 때의 자리, 남은 것 마디도 `min`까지는 (좁아도 창끼리 겹치지 않게.
    /// 아주 낮은 화면에서 0칸이 되지 않게 넉넉한 화면에서 푼다: `view::nav_layout`)
    Nav,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub name: WinName,
    pub rect: Rect,
    pub floating: bool,
}

/// 나무를 `area`로 푼다. 붙은 창은 나무 차례, 떠 있는 창은 그 뒤에 (그리는 차례)
pub fn resolve(root: &Node, area: Rect, q: &mut dyn Query, mode: Mode) -> Vec<Placed> {
    let mut out = vec![];
    let mut floats = vec![];
    place(root, area, q, mode, true, &mut out, &mut floats);
    out.extend(floats);
    out
}

fn main_of(r: Rect, d: Dir) -> u16 {
    if d == Dir::Col { r.height } else { r.width }
}

fn cross_of(r: Rect, d: Dir) -> u16 {
    if d == Dir::Col { r.width } else { r.height }
}

/// 마디가 배치에 있나 (나누기는 늘 있다)
fn present(n: &Node, q: &mut dyn Query, mode: Mode) -> bool {
    match &n.kind {
        Kind::Win(w) => q.shown(*w, mode),
        _ => true,
    }
}

/// `Content` 마디가 원하는 칸 (나누는 쪽 `d`)
fn content_of(n: &Node, d: Dir, cross: u16, q: &mut dyn Query, mode: Mode) -> u16 {
    match &n.kind {
        Kind::Win(w) => q.content(*w, d, cross),
        Kind::Gap { size, .. } => *size,
        Kind::Split(sd, ch) => {
            let mut sum = 0u16;
            let mut most = 0u16;
            for c in ch {
                if !present(c, q, mode) || (c.float_if && mode == Mode::Draw) {
                    continue;
                }
                let v = match c.size {
                    Some(Size::Content) => content_of(c, d, cross, q, mode),
                    Some(s) => s.cells(0).unwrap_or(0),
                    None => c.min.and_then(|m| m.cells(0)).unwrap_or(0),
                };
                sum = sum.saturating_add(v);
                most = most.max(v);
            }
            if *sd == d { sum } else { most }
        }
    }
}

fn floor_of(n: &Node, want: u16, parent: u16) -> u16 {
    n.min.and_then(|m| m.cells(parent)).unwrap_or(0).min(want)
}

/// 나누기 마디 하나를 푼다. `clip`이면 안 마디를 이 마디 자리 안으로 자른다 (고정 크기·min이 남은 칸보다 클 때: 아주 낮은 화면에서
/// 머리줄이 화면 밖에, 진행 줄이 0줄인 대화 칸 밖에 놓이지 않게). 크기를 재 볼 때(`measure`)만 자르지 않는다
fn place(n: &Node, rect: Rect, q: &mut dyn Query, mode: Mode, clip: bool, out: &mut Vec<Placed>, floats: &mut Vec<Placed>) {
    let (d, ch) = match &n.kind {
        Kind::Win(w) => {
            out.push(Placed { name: *w, rect, floating: false });
            return;
        }
        Kind::Gap { .. } => return,
        Kind::Split(d, ch) => (*d, ch),
    };
    let mut rect = rect;
    if n.pad_top > 0 && d == Dir::Col {
        let keep: u16 = ch
            .iter()
            .filter(|c| !matches!(c.kind, Kind::Gap { .. }))
            .map(|c| match c.size {
                Some(s @ (Size::Cells(_) | Size::Pct(_))) => s.cells(rect.height).unwrap_or(0),
                _ => c.min.and_then(|m| m.cells(rect.height)).unwrap_or(0),
            })
            .sum();
        let pad = n.pad_top.min(rect.height.saturating_sub(keep));
        rect.y += pad;
        rect.height -= pad;
    }
    let main = main_of(rect, d);
    let cross = cross_of(rect, d);
    // 마디마다: None = 흐름에 없음, Some(크기)
    let mut sizes: Vec<Option<u16>> = vec![None; ch.len()];
    let in_flow: Vec<bool> = ch.iter().map(|c| present(c, q, mode) && !(c.float_if && mode == Mode::Draw)).collect();
    let grow_min: u16 = ch
        .iter()
        .zip(&in_flow)
        .filter(|(c, f)| **f && c.size.is_none() && !matches!(c.kind, Kind::Gap { .. }))
        .map(|(c, _)| c.min.and_then(|m| m.cells(main)).unwrap_or(0))
        .fold(0u16, u16::saturating_add);
    let mut used: u16 = 0;
    // 1. 크기를 정한 마디 (뒤에서 앞으로)
    for i in (0..ch.len()).rev() {
        let c = &ch[i];
        if !in_flow[i] || matches!(c.kind, Kind::Gap { .. }) {
            continue;
        }
        let s = match c.size {
            None => continue,
            Some(Size::Content) => {
                let want = content_of(c, d, cross, q, mode);
                let cap = c.max.iter().filter_map(|m| m.cells(main)).max().unwrap_or(u16::MAX);
                let avail = main.saturating_sub(used).saturating_sub(grow_min);
                let s = want.min(cap).min(avail).max(floor_of(c, want, main));
                // 크기가 정해진 나누기 마디는 안 마디를 놓아 본 크기 (안에서 min이 이기면 정한 것보다 클 수 있다)
                if let Kind::Split(..) = c.kind {
                    let probe = sub_rect(rect, d, 0, s);
                    let mut o = vec![];
                    let mut fl = vec![];
                    let need = measure(c, probe, q, mode, &mut o, &mut fl);
                    need.max(s)
                } else {
                    s
                }
            }
            Some(s) => {
                let v = s.cells(main).unwrap_or(0);
                v.max(floor_of(c, v, main))
            }
        };
        sizes[i] = Some(s);
        used = used.saturating_add(s);
    }
    // 2. 사이 줄 (뒤에서 앞으로)
    for i in (0..ch.len()).rev() {
        if let Kind::Gap { size, when_min, ref when_shown } = ch[i].kind {
            let rest = main.saturating_sub(used);
            let wanted = when_shown.is_empty() || when_shown.iter().any(|w| q.shown(*w, mode));
            let s = if rest > when_min && wanted { size.min(rest) } else { 0 };
            sizes[i] = Some(s);
            used = used.saturating_add(s);
        }
    }
    // 3. 남은 것
    let grows: Vec<usize> = (0..ch.len()).filter(|&i| in_flow[i] && ch[i].size.is_none() && !matches!(ch[i].kind, Kind::Gap { .. })).collect();
    let rest = main.saturating_sub(used);
    let weight: u32 = grows.iter().map(|&i| ch[i].grow.max(1) as u32).sum();
    let mut given = 0u16;
    for (k, &i) in grows.iter().enumerate() {
        let mut s = if k + 1 == grows.len() { rest - given } else { (rest as u32 * ch[i].grow.max(1) as u32 / weight.max(1)) as u16 };
        given += s;
        if mode == Mode::Nav {
            s = s.max(ch[i].min.and_then(|m| m.cells(main)).unwrap_or(0));
        }
        sizes[i] = Some(s);
    }
    // 4. 놓기
    let mut at = 0u16;
    for (i, c) in ch.iter().enumerate() {
        let Some(s) = sizes[i] else { continue };
        let r = sub_rect(rect, d, at, s);
        at = at.saturating_add(s);
        place(c, if clip { clip_to(r, rect) } else { r }, q, mode, clip, out, floats);
    }
    // 5. 떠 있는 창 (Draw만): 포커스가 있을 때만
    if mode == Mode::Draw {
        let first_grow = grows.first().copied().unwrap_or(usize::MAX);
        for (i, c) in ch.iter().enumerate() {
            if !c.float_if || !present(c, q, mode) {
                continue;
            }
            let Kind::Win(w) = c.kind else { continue };
            if !q.focused(w) {
                continue;
            }
            let want = match c.size {
                Some(Size::Content) | None => content_of(c, d, cross, q, mode),
                Some(s) => s.cells(main).unwrap_or(0),
            };
            let s = want.min(main.saturating_sub(4)).max(c.min.and_then(|m| m.cells(main)).unwrap_or(0)).min(main);
            let off = if i < first_grow { 0 } else { main - s };
            floats.push(Placed { name: w, rect: sub_rect(rect, d, off, s), floating: true });
        }
    }
}

/// 나누기 마디를 `rect`에 놓아 보고 실제로 쓴 칸 (안 마디의 min이 이기면 rect보다 크다)
fn measure(n: &Node, rect: Rect, q: &mut dyn Query, mode: Mode, out: &mut Vec<Placed>, floats: &mut Vec<Placed>) -> u16 {
    let Kind::Split(d, _) = n.kind else { return 0 };
    place(n, rect, q, mode, false, out, floats);
    let start = if d == Dir::Col { rect.y } else { rect.x };
    out.iter().map(|p| if d == Dir::Col { p.rect.y.saturating_add(p.rect.height) } else { p.rect.x.saturating_add(p.rect.width) }).max().map(|e| e.saturating_sub(start)).unwrap_or(0)
}

/// `r`을 `to` 안으로 자른다 (밖이면 0칸, 자리는 `to`의 끝)
fn clip_to(r: Rect, to: Rect) -> Rect {
    let x = r.x.clamp(to.x, to.right());
    let y = r.y.clamp(to.y, to.bottom());
    Rect { x, y, width: r.right().min(to.right()).saturating_sub(x), height: r.bottom().min(to.bottom()).saturating_sub(y) }
}

fn sub_rect(r: Rect, d: Dir, at: u16, len: u16) -> Rect {
    match d {
        Dir::Col => Rect { x: r.x, y: r.y.saturating_add(at), width: r.width, height: len },
        Dir::Row => Rect { x: r.x.saturating_add(at), y: r.y, width: len, height: r.height },
    }
}

/// 창 이동의 쪽 (Ctrl+h/j/k/l)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Down,
    Up,
    Right,
}

/// `from`에서 `side` 쪽 바로 옆 창 (nvim `wincmd`). 그쪽에 겹치는 창 중 가장 가까운 줄의 창들에서, `prefer`가 큰 창(창 저장소:
/// 최근에 있던 창, 없으면 Tab 차례가 앞인 창) → 많이 겹치는 창 차례로 고른다. 없으면 None (가장자리: tmux로 넘긴다)
pub fn neighbor(wins: &[(WinName, Rect)], from: WinName, side: Side, prefer: &dyn Fn(WinName) -> i64) -> Option<WinName> {
    let a = wins.iter().find(|(n, _)| *n == from)?.1;
    let overlap = |lo1: u16, hi1: u16, lo2: u16, hi2: u16| hi1.min(hi2).saturating_sub(lo1.max(lo2));
    let mut best: Vec<(WinName, u16, u16)> = vec![]; // 이름, 거리 기준 칸, 겹침
    for (n, r) in wins {
        if *n == from || r.width == 0 || r.height == 0 {
            continue;
        }
        let (ok, edge, ov) = match side {
            Side::Left => (r.right() <= a.x, u16::MAX - r.right(), overlap(a.y, a.bottom(), r.y, r.bottom())),
            Side::Right => (r.x >= a.right(), r.x, overlap(a.y, a.bottom(), r.y, r.bottom())),
            Side::Up => (r.bottom() <= a.y, u16::MAX - r.bottom(), overlap(a.x, a.right(), r.x, r.right())),
            Side::Down => (r.y >= a.bottom(), r.y, overlap(a.x, a.right(), r.x, r.right())),
        };
        if ok && ov > 0 {
            best.push((*n, edge, ov));
        }
    }
    let nearest = best.iter().map(|b| b.1).min()?;
    best.retain(|b| b.1 == nearest);
    best.sort_by(|x, y| prefer(y.0).cmp(&prefer(x.0)).then(y.2.cmp(&x.2)));
    best.first().map(|b| b.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Q {
        hidden: Vec<WinName>,
        content: HashMap<WinName, u16>,
        focus: WinName,
    }

    impl Query for Q {
        fn shown(&mut self, w: WinName, _: Mode) -> bool {
            !self.hidden.contains(&w)
        }
        fn content(&mut self, w: WinName, _: Dir, _: u16) -> u16 {
            self.content.get(&w).copied().unwrap_or(0)
        }
        fn focused(&self, w: WinName) -> bool {
            self.focus == w
        }
    }

    fn q(content: &[(WinName, u16)]) -> Q {
        Q { hidden: vec![], content: content.iter().copied().collect(), focus: WinName::INPUT }
    }

    fn at(p: &[Placed], w: WinName) -> Option<(u16, u16, u16, u16)> {
        p.iter().find(|x| x.name == w).map(|x| (x.rect.x, x.rect.y, x.rect.width, x.rect.height))
    }

    /// 지금 화면 모양: 대화 칸은 남은 것, 아래가 먼저 자리를 잡는다, 입력창 묶음은 50%까지, 답 창은 60%(낮아도 8)까지
    fn screen_like(pad: u16, gap: bool) -> Node {
        let mut col = vec![Node::col(vec![Node::win(WinName::TRANSCRIPT).min(Size::Cells(3)), Node::win(WinName::PROGRESS).size(Size::Cells(1))]).min(Size::Cells(3)).pad_top(pad)];
        if gap {
            col.push(Node::gap(1, 6));
        }
        col.push(Node::win(WinName::PERMISSION).size(Size::Content).max(Size::Pct(60)).max(Size::Cells(8)));
        col.push(
            Node::col(vec![Node::win(WinName::INPUT).size(Size::Content).min(Size::Cells(3)), Node::win(WinName::TASKS).size(Size::Content), Node::win(WinName::HEADER).size(Size::Cells(1))])
                .size(Size::Content)
                .max(Size::Pct(50)),
        );
        Node::row(vec![Node::win(WinName::TREE).size(Size::Cells(32)).min(Size::Cells(16)), Node::col(col).min(Size::Cells(40)), Node::win(WinName::BOARD).size(Size::Cells(36)).min(Size::Cells(20))])
    }

    #[test]
    fn bottom_first_then_transcript_takes_the_rest() {
        let mut q = q(&[(WinName::INPUT, 5), (WinName::PERMISSION, 10), (WinName::TASKS, 1)]);
        let p = resolve(&screen_like(1, true), Rect::new(0, 0, 200, 40), &mut q, Mode::Draw);
        assert_eq!(at(&p, WinName::TREE), Some((0, 0, 32, 40)));
        assert_eq!(at(&p, WinName::BOARD), Some((164, 0, 36, 40)));
        // 아래부터: 머리줄 1 (39), 작업 1 (38), 입력창 5 (33..38), 답 창 10 (23..33), 사이 1 (22), 대화 칸 0..22: 여백 1, 진행 줄 1
        assert_eq!(at(&p, WinName::HEADER), Some((32, 39, 132, 1)));
        assert_eq!(at(&p, WinName::TASKS), Some((32, 38, 132, 1)));
        assert_eq!(at(&p, WinName::INPUT), Some((32, 33, 132, 5)));
        assert_eq!(at(&p, WinName::PERMISSION), Some((32, 23, 132, 10)));
        assert_eq!(at(&p, WinName::TRANSCRIPT), Some((32, 1, 132, 20)));
        assert_eq!(at(&p, WinName::PROGRESS), Some((32, 21, 132, 1)));
    }

    #[test]
    fn caps_and_floors() {
        // 입력창 글이 길면 묶음(입력창 + 작업 + 머리줄)이 50%까지: 입력창이 줄어든다 (스크롤)
        let mut q = q(&[(WinName::INPUT, 40), (WinName::TASKS, 2)]);
        q.hidden.extend([WinName::PERMISSION, WinName::TREE, WinName::BOARD]);
        let p = resolve(&screen_like(0, true), Rect::new(0, 0, 60, 30), &mut q, Mode::Draw);
        assert_eq!(at(&p, WinName::INPUT).map(|r| r.3), Some(15 - 1 - 2));
        // 낮은 화면에서도 입력창은 3칸 (min이 이긴다), 묶음이 50%를 넘는다
        let p = resolve(&screen_like(0, false), Rect::new(0, 0, 60, 8), &mut q, Mode::Draw);
        assert_eq!(at(&p, WinName::INPUT).map(|r| r.3), Some(3));
        assert_eq!(at(&p, WinName::HEADER).map(|r| r.1), Some(7));
        // 답 창은 60%(30칸이면 18)까지, 대화 칸 3줄을 남기고
        let mut q2 = self::q(&[(WinName::PERMISSION, 50), (WinName::INPUT, 3)]);
        q2.hidden.extend([WinName::TREE, WinName::BOARD]);
        let p = resolve(&screen_like(0, true), Rect::new(0, 0, 60, 30), &mut q2, Mode::Draw);
        assert_eq!(at(&p, WinName::PERMISSION).map(|r| r.3), Some(18));
        // 낮은 화면(12): 60%는 7이지만 8까지, 그래도 대화 칸 3 + 입력창 3 + 머리줄 1을 남긴다 → 5
        let p = resolve(&screen_like(0, true), Rect::new(0, 0, 60, 12), &mut q2, Mode::Draw);
        assert_eq!(at(&p, WinName::PERMISSION).map(|r| r.3), Some(12 - 3 - 1 - 3));
        // 입력창이 없으면(답 창이 떠서 숨음) 13칸: 60%는 7이지만 8까지
        q2.hidden.push(WinName::INPUT);
        let p = resolve(&screen_like(0, true), Rect::new(0, 0, 60, 13), &mut q2, Mode::Draw);
        assert_eq!(at(&p, WinName::PERMISSION).map(|r| r.3), Some(8));
    }

    #[test]
    fn gap_and_pad_give_way_on_low_screens() {
        let mut q = q(&[(WinName::INPUT, 3)]);
        q.hidden.extend([WinName::PERMISSION, WinName::BOARD]);
        // 남은 칸(30 - 3 - 1 = 26) > 6: 사이 1줄
        let p = resolve(&screen_like(0, true), Rect::new(0, 0, 60, 30), &mut q, Mode::Draw);
        assert_eq!(at(&p, WinName::INPUT).map(|r| r.1), Some(26));
        assert_eq!(at(&p, WinName::PROGRESS).map(|r| r.1), Some(24));
        // 남은 칸 6: 사이 없음
        let p = resolve(&screen_like(0, true), Rect::new(0, 0, 60, 10), &mut q, Mode::Draw);
        assert_eq!(at(&p, WinName::PROGRESS).map(|r| r.1), Some(5));
        // 여백 3: 대화 창 3 + 진행 줄 1을 남기고 준다 (진행 줄이 숨어도 같다)
        let p = resolve(&screen_like(3, true), Rect::new(0, 0, 60, 10), &mut q, Mode::Draw);
        assert_eq!(at(&p, WinName::TRANSCRIPT), Some((32, 2, 28, 3)), "트리 32 + 대화 28");
        q.hidden.push(WinName::PROGRESS);
        let p = resolve(&screen_like(3, true), Rect::new(0, 0, 60, 10), &mut q, Mode::Draw);
        assert_eq!(at(&p, WinName::TRANSCRIPT), Some((32, 2, 28, 4)));
    }

    #[test]
    fn hidden_windows_take_no_room_and_floats_show_only_when_focused() {
        let mut q = q(&[(WinName::INPUT, 3)]);
        q.hidden.extend([WinName::BOARD, WinName::PERMISSION]);
        let tree_float = |on: bool| {
            let mut n = screen_like(0, true);
            if let Kind::Split(_, ch) = &mut n.kind {
                ch[0].float_if = on;
            }
            n
        };
        let p = resolve(&tree_float(false), Rect::new(0, 0, 120, 20), &mut q, Mode::Draw);
        assert_eq!(at(&p, WinName::TRANSCRIPT).map(|r| (r.0, r.2)), Some((32, 88)), "보드가 없으면 대화가 넓어진다");
        let p = resolve(&tree_float(true), Rect::new(0, 0, 90, 20), &mut q, Mode::Draw);
        assert_eq!(at(&p, WinName::TREE), None, "떠 있는 트리는 포커스가 없으면 안 보인다");
        assert_eq!(at(&p, WinName::TRANSCRIPT).map(|r| (r.0, r.2)), Some((0, 90)));
        q.focus = WinName::TREE;
        let p = resolve(&tree_float(true), Rect::new(0, 0, 90, 20), &mut q, Mode::Draw);
        assert_eq!(p.last().map(|x| (x.name, x.rect, x.floating)), Some((WinName::TREE, Rect::new(0, 0, 32, 20), true)), "왼쪽 가장자리에 떠서 맨 뒤에 그린다");
        let p = resolve(&tree_float(true), Rect::new(0, 0, 30, 20), &mut q, Mode::Draw);
        assert_eq!(at(&p, WinName::TREE), Some((0, 0, 26, 20)), "좁으면 화면 - 4, 적어도 min");
        // 이동 기하에서는 붙은 자리, 남은 것은 min까지 (화면 안으로는 자른다: view::nav_layout은 넉넉한 화면에서 푼다)
        let p = resolve(&tree_float(true), Rect::new(0, 0, 60, 20), &mut q, Mode::Nav);
        assert_eq!(at(&p, WinName::TREE), Some((0, 0, 32, 20)));
        assert_eq!(at(&p, WinName::TRANSCRIPT).map(|r| (r.0, r.2)), Some((32, 28)));
        let p = resolve(&tree_float(true), Rect::new(0, 0, 400, 20), &mut q, Mode::Nav);
        assert_eq!(at(&p, WinName::TRANSCRIPT).map(|r| (r.0, r.2)), Some((32, 368)));
    }

    /// 아주 큰 내용 크기(65,535줄 넘는 입력)도 넘치지 않는다 (검토 R6)
    #[test]
    fn huge_content_does_not_overflow() {
        let mut q = q(&[(WinName::INPUT, u16::MAX), (WinName::TASKS, u16::MAX), (WinName::PERMISSION, u16::MAX)]);
        for mode in [Mode::Draw, Mode::Nav] {
            let p = resolve(&screen_like(1, true), Rect::new(0, 0, 400, 100), &mut q, mode);
            assert!(p.iter().all(|x| x.rect.bottom() <= 100 && x.rect.right() <= 400), "{p:?}");
            let wins: Vec<(WinName, Rect)> = p.iter().map(|x| (x.name, x.rect)).collect();
            for side in [Side::Left, Side::Right, Side::Up, Side::Down] {
                let _ = neighbor(&wins, WinName::INPUT, side, &|_| 0);
            }
        }
        // 화면보다 큰 고정 크기는 화면 안으로 잘린다 (높이 1: 머리줄도 화면 안)
        let p = resolve(&screen_like(1, true), Rect::new(0, 0, 200, 1), &mut q, Mode::Draw);
        assert!(p.iter().all(|x| x.rect.bottom() <= 1), "{p:?}");
    }

    #[test]
    fn neighbor_by_geometry_then_recent() {
        let r = |x, y, w, h| Rect::new(x, y, w, h);
        let wins = vec![
            (WinName::TREE, r(0, 0, 32, 40)),
            (WinName::TRANSCRIPT, r(32, 0, 100, 20)),
            (WinName::PERMISSION, r(32, 21, 100, 10)),
            (WinName::INPUT, r(32, 31, 100, 5)),
            (WinName::BOARD, r(132, 0, 36, 40)),
        ];
        let none = |_: WinName| 0;
        assert_eq!(neighbor(&wins, WinName::INPUT, Side::Up, &none), Some(WinName::PERMISSION));
        assert_eq!(neighbor(&wins, WinName::TRANSCRIPT, Side::Down, &none), Some(WinName::PERMISSION));
        assert_eq!(neighbor(&wins, WinName::TRANSCRIPT, Side::Up, &none), None, "가장자리");
        assert_eq!(neighbor(&wins, WinName::INPUT, Side::Left, &none), Some(WinName::TREE));
        assert_eq!(neighbor(&wins, WinName::TRANSCRIPT, Side::Right, &none), Some(WinName::BOARD));
        assert_eq!(neighbor(&wins, WinName::TREE, Side::Left, &none), None);
        // 트리에서 오른쪽: 바로 옆 줄 셋 중 최근에 있던 창, 없으면 많이 겹치는 창
        assert_eq!(neighbor(&wins, WinName::TREE, Side::Right, &none), Some(WinName::TRANSCRIPT));
        let recent = |w: WinName| if w == WinName::INPUT { 7 } else { 0 };
        assert_eq!(neighbor(&wins, WinName::TREE, Side::Right, &recent), Some(WinName::INPUT));
        assert_eq!(neighbor(&wins, WinName::BOARD, Side::Left, &recent), Some(WinName::INPUT), "보드에서 왼쪽은 바로 옆 줄 (트리는 멀다)");
    }
}
