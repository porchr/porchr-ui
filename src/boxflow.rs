//! 대화 창 안 그림 상자를 대화 글이 비켜 흐르기 (플러그인 API 3 `porchr.image.place`의 `float`).
//!
//! 대화 글은 블록마다 창 폭으로 먼저 감긴다 (view.rs `transcript_rows`). 상자가 있으면 그 줄들을 다시 놓는다:
//! - 상자는 대화 글 안 자리에 붙는다 (`At`): 대화 처음, 끝(상자 아래 끝이 마지막 줄), 블록 하나의 첫 줄. 그래서 대화 글과 같이 스크롤한다
//! - 상자 옆 화면 줄은 상자 폭 + 한 칸(`GAP`)만큼 좁다. 그 줄에 걸친 논리 줄(감겨 넘어온 줄을 이은 줄)을 줄마다 다른 폭으로 다시 감는다:
//!   상자 옆은 좁게, 상자 아래는 다시 넓게. 상자에 걸치지 않은 줄은 그대로 둔다 (상자가 없을 때와 같은 화면)
//! - 다시 감아도 글자는 하나도 버리지 않는다: 나눈 곳의 공백은 다음 줄의 `joint`로 남아 본문 버퍼(복사·찾기·커서)가 같은 글을 본다
//! - 왼쪽 상자 옆 줄은 상자 폭 + 한 칸을 장식으로 앞에 둔다 (커서가 상자 위에 서지 않는다)
//! - `clear` 상자(블록에 붙은 상자)는 그 블록이 상자 아래 끝까지 차지한다: 다음 블록은 상자 밑 한 줄(`CLEAR_GAP`) 뒤에서 시작하고 (사이는
//!   빈 줄), 대화 끝 블록이면 대화가 상자 아래 끝까지 늘어난다 (끝을 따라가는 창에서 상자가 잘리지 않게). 더한 빈 줄은 앞 블록에 들고
//!   앞 줄에서 감겨 넘어온 빈 줄이라 본문 버퍼의 글은 그대로다
//! - 상자 옆에서 다시 감지 않는 줄: 칸을 맞춘 표의 행(`ScreenRow::table`, 감으면 표 모양이 깨진다)과 앞 장식(깊은 인용 막대, 줄 전체가
//!   장식인 숨긴 도구 자리 줄)이 상자 옆 글 폭에서 `MIN_TEXT`를 남기지 못하는 줄(감아도 글자가 좁힌 폭 밖, 상자 밑에 놓인다).
//!   처음·블록 상자 옆이면 그 줄을 상자 밑으로 내리고(사이는 빈 줄), 대화 끝 상자 옆이면 상자를 그 줄 밑으로 내린다 (대화가 상자
//!   아래 끝까지 늘어난다)
//! - 한쪽에 상자가 겹치면 뒤 상자를 앞 상자 아래로 민다. 양쪽 상자 사이 글이 `MIN_TEXT`보다 좁아지면 뒤 상자를 민다. 대화 끝 상자는 밀 수 없다:
//!   한쪽에 하나, 양쪽 끝 상자 사이가 좁으면 뒤 것, 같은 쪽 끝 상자에 닿는 상자는 놓지 않는다
//!
//! 화면 칸 자리(스크롤)는 그리는 쪽(view.rs `draw_transcript`)이 정한다: 여기서는 대화 글 줄 번호로만 센다

use crate::wrap::{cluster_width, RowLink, ScreenRow};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

/// 상자와 글 사이 칸
pub const GAP: usize = 1;
/// 상자 옆 글 폭이 이보다 좁아지면 그 상자는 놓지 않는다 (양쪽 상자가 겹치면 뒤 상자를 민다)
pub const MIN_TEXT: usize = 10;
/// `clear` 상자 아래 끝과 다음 블록 사이 빈 줄
pub const CLEAR_GAP: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn parse(s: &str) -> Option<Side> {
        match s {
            "left" => Some(Side::Left),
            "right" => Some(Side::Right),
            _ => None,
        }
    }
}

/// 상자가 붙는 자리 (대화 글 안)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// 대화 첫 줄부터
    Start,
    /// 상자 아래 끝이 대화 마지막 줄 (대화가 상자보다 짧으면 첫 줄부터)
    End,
    /// 이 (먼저 감은) 줄이 든 논리 줄부터: 블록의 첫 줄
    Row(usize),
}

/// 놓을 상자 하나 (칸 수)
#[derive(Debug, Clone, PartialEq)]
pub struct Want {
    pub key: u64,
    pub side: Side,
    pub cols: usize,
    pub rows: usize,
    pub at: At,
    /// 붙은 블록이 상자 아래 끝까지 차지한다 (다음 블록은 상자 밑에서). 블록에 붙은 상자(`Start`·`Row`)만, 대화 끝 상자는 뜻이 없다
    pub clear: bool,
}

/// 놓은 상자: 대화 글 줄 `top`부터 `rows`줄
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub key: u64,
    pub side: Side,
    pub top: usize,
    pub rows: usize,
    pub cols: usize,
}

/// 다시 놓은 대화 글
#[derive(Debug, Default)]
pub struct Flowed {
    /// 줄과 그 줄을 그리는 블록 (`transcript_rows`의 줄과 같은 모양)
    pub rows: Vec<(ScreenRow, Option<usize>)>,
    /// 줄마다 본문 버퍼의 블록
    pub owners: Vec<usize>,
    /// 먼저 감은 줄 번호 → 다시 놓은 줄 번호 (논리 줄의 첫 줄과 끝(`len`)에서 맞다: 블록 경계는 늘 논리 줄 처음이다)
    pub map: Vec<usize>,
    pub placed: Vec<Placed>,
    /// `clear` 상자 밑과 상자 밑으로 내린 줄 앞에 더한 빈 줄의 번호 (차례로). 본문 버퍼에서 커서가 서지 않는 줄이다 (글은 앞 줄 끝과 같은 자리)
    pub pads: Vec<usize>,
    /// 대화 끝 상자 옆에 다시 감지 않는 줄이 있었다: 그 줄들이 끝나는 줄 (대화 끝 상자를 여기부터 놓는다)
    end_floor: Option<usize>,
    /// `end_floor`의 먼저 감은 줄 번호 (다시 놓으면 위 줄이 다르게 감겨 줄 번호가 바뀐다: `map`으로 다시 읽는다)
    end_floor_src: Option<usize>,
}

/// 한쪽 상자가 차지하는 줄 (`b1`이 None이면 끝까지: 대화 끝 상자)
#[derive(Debug, Clone)]
struct Band {
    key: u64,
    side: Side,
    cols: usize,
    rows: usize,
    b0: usize,
    b1: Option<usize>,
    /// `clear` 상자가 붙은 블록 (이 블록 뒤 블록은 상자 밑에서 시작한다)
    clear_item: Option<usize>,
    /// 블록에 붙은 상자(`At::Row`)면 그 블록
    item: Option<usize>,
}

impl Band {
    fn covers(&self, r: usize) -> bool {
        r >= self.b0 && self.b1.is_none_or(|b| r < b)
    }
    fn overlaps(&self, a: usize, b: Option<usize>) -> bool {
        let end_ok = self.b1.is_none_or(|e| e > a);
        let start_ok = b.is_none_or(|e| e > self.b0);
        end_ok && start_ok
    }
}

/// 줄 묶음: 먼저 감은 줄 `[first, first + n)`이 감겨 이어진 한 줄
#[derive(Debug, Clone, Copy)]
struct Logical {
    first: usize,
    n: usize,
}

fn logicals(rows: &[(ScreenRow, Option<usize>)], owners: &[usize]) -> Vec<Logical> {
    let mut out: Vec<Logical> = vec![];
    for (i, (r, item)) in rows.iter().enumerate() {
        let joins = r.joint.is_some() && i > 0 && rows[i - 1].1 == *item && owners.get(i - 1) == owners.get(i);
        match out.last_mut() {
            Some(l) if joins => l.n += 1,
            _ => out.push(Logical { first: i, n: 1 }),
        }
    }
    out
}

/// 대화 글을 상자를 비켜 다시 놓는다. `width`는 글 폭 (블록 여백 2칸을 뺀 대화 창 폭)
pub fn flow(rows: Vec<(ScreenRow, Option<usize>)>, owners: Vec<usize>, width: usize, wants: &[Want]) -> Flowed {
    let n_in = rows.len();
    let wants: Vec<&Want> = wants.iter().filter(|w| w.cols > 0 && w.rows > 0 && w.cols + GAP + MIN_TEXT <= width).collect();
    if wants.is_empty() || rows.is_empty() {
        let mut map: Vec<usize> = (0..n_in).collect();
        map.push(n_in);
        return Flowed { rows, owners, map, placed: vec![], pads: vec![], end_floor: None, end_floor_src: None };
    }
    let lines = logicals(&rows, &owners);
    // 대화 끝 상자는 한쪽에 하나, 양쪽 끝 상자 사이 글이 MIN_TEXT보다 좁아지면 뒤 것은 놓지 않는다 (끝 상자는 밀 곳이 없다)
    let mut ends: Vec<&Want> = vec![];
    for w in wants.iter().filter(|w| w.at == At::End) {
        if !ends.iter().any(|e| e.side == w.side || width < e.cols + w.cols + 2 * GAP + MIN_TEXT) {
            ends.push(w);
        }
    }
    // 대화 끝 상자의 첫 줄 b0: 상자 옆(b0부터 끝까지)을 좁히면 줄 수 n(b0)가 늘고, b0가 클수록 n은 줄어든다. 상자는 끝에 붙어
    // 위 끝이 n(b0) - 높이다. 그 위 끝이 b0 이상인(상자가 좁힌 줄 안에 있는: 글이 상자에 가리지 않는) 가장 큰 b0를 찾는다 (상자 위에
    // 상자 없이 좁은 줄이 가장 적다). 넓게 감은 줄 수 - 높이는 늘 맞고, 그 b0로 센 n - 높이보다 클 수는 없어서 그 사이를 반씩 찾는다.
    // 줄 수만 센다 (dry). 양쪽 끝 상자면 한쪽씩 두 번
    let mut end_b0: Vec<usize> = ends.iter().map(|w| n_in.saturating_sub(w.rows)).collect();
    for _ in 0..ends.len().min(2) {
        for i in 0..ends.len() {
            let h = ends[i].rows;
            let count = |b0: usize, end_b0: &mut Vec<usize>| {
                end_b0[i] = b0;
                pass(&rows, &owners, &lines, width, &wants, &ends, end_b0, true).map[n_in]
            };
            let lo0 = n_in.saturating_sub(h);
            let (mut lo, mut hi) = (lo0, count(lo0, &mut end_b0).saturating_sub(h).max(lo0));
            while lo < hi {
                let mid = lo + (hi - lo).div_ceil(2);
                if count(mid, &mut end_b0) >= mid + h {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            end_b0[i] = lo;
        }
    }
    let out = pass(&rows, &owners, &lines, width, &wants, &ends, &end_b0, false);
    // 대화 끝 상자 옆에 다시 감지 않는 줄(표·넓은 장식)이 있었다: 상자를 그 줄 밑으로 내리고 한 번 더 놓는다. 그 위 줄은 상자 옆이 아니게 되어
    // 넓게 감기니 그 줄은 위로 올라갈 뿐이다 (내린 상자 옆에 다시 오지 않는다). 올라간 만큼 상자도 올린다: 그 줄이 끝나는 줄을 새 놓기에서
    // 다시 읽어 한 번 더 (상자가 그 줄 밑이라 위 줄은 그대로다)
    match out.end_floor {
        Some(mut floor) if end_b0.iter().any(|b| *b < floor) => {
            let orig = end_b0.clone();
            let src = out.end_floor_src;
            let mut out;
            loop {
                for (b, o) in end_b0.iter_mut().zip(&orig) {
                    *b = (*o).max(floor);
                }
                out = pass(&rows, &owners, &lines, width, &wants, &ends, &end_b0, false);
                match src.map(|s| out.map[s]) {
                    Some(now) if now < floor => floor = now,
                    _ => break,
                }
            }
            // 대화가 내린 상자 아래 끝까지 (끝 블록에 든다)
            let end = ends.iter().zip(&end_b0).map(|(w, b)| b + w.rows).max().unwrap_or(0);
            let mut n = out.rows.len();
            let owner = out.owners.last().copied().unwrap_or(0);
            pad(&mut out, &mut n, end, owner, false);
            out.map[rows.len()] = n;
            for p in out.placed.iter_mut().filter(|p| ends.iter().any(|w| w.key == p.key)) {
                p.top = end_b0[ends.iter().position(|w| w.key == p.key).unwrap_or(0)];
            }
            out
        }
        _ => out,
    }
}

/// 상자 옆에서 다시 감지 않는 줄인가: 칸을 맞춘 표의 행, 또는 앞 장식이 상자 옆 글 폭에서 `MIN_TEXT`를 남기지 못하는 줄
fn keeps_shape(first: &ScreenRow, bands: &[Band], at: usize, n: usize, width: usize) -> bool {
    first.table || (at..at + n.max(1)).any(|r| first.deco + MIN_TEXT > room_at(bands, r, width).0)
}

/// 한 번 놓기 (대화 끝 상자의 첫 줄 `end_b0`를 정해 두고). `dry`면 줄을 내지 않고 줄 수만 센다 (`map`의 끝 칸)
#[allow(clippy::too_many_arguments)]
fn pass(rows: &[(ScreenRow, Option<usize>)], owners: &[usize], lines: &[Logical], width: usize, wants: &[&Want], ends: &[&Want], end_b0: &[usize], dry: bool) -> Flowed {
    let mut bands: Vec<Band> = vec![];
    // 처음·블록 상자: 붙는 줄 차례로 (같으면 놓은 차례)
    let mut pending: Vec<(usize, &Want)> = wants
        .iter()
        .filter_map(|w| match w.at {
            At::Start => Some((0, *w)),
            At::Row(r) => Some((r, *w)),
            At::End => None,
        })
        .collect();
    pending.sort_by_key(|(r, _)| *r);
    let mut pending = std::collections::VecDeque::from(pending);
    // 대화 끝 상자는 먼저 자리를 잡는다 (다른 상자가 그 쪽 끝 줄들과 겹치면 그 상자를 위로 당기지 않고 놓지 않는다)
    for (w, b0) in ends.iter().zip(end_b0) {
        bands.push(Band { key: w.key, side: w.side, cols: w.cols, rows: w.rows, b0: *b0, b1: None, clear_item: None, item: None });
    }
    let mut out = Flowed { map: vec![0; rows.len() + 1], ..Default::default() };
    // 낸 줄 수 (dry면 줄은 내지 않는다)
    let mut n = 0;
    for l in lines {
        // 다른 블록에 붙은 clear 상자가 아직 이 줄 아래로 이어지면 이 블록은 그 상자 밑에서 (사이에 빈 줄)
        if let Some(item) = rows[l.first].1 {
            let below = bands.iter().filter(|b| b.clear_item.is_some_and(|c| c != item)).filter_map(|b| b.b1).map(|e| e + CLEAR_GAP).max();
            let owner = out.owners.last().copied().unwrap_or(owners[l.first]);
            pad(&mut out, &mut n, below.unwrap_or(0), owner, dry);
        }
        let at = n;
        while pending.front().is_some_and(|(r, _)| *r <= l.first) {
            let (r, w) = pending.pop_front().expect("front");
            if let Some(mut b) = settle(&bands, w, at, width) {
                b.clear_item = if w.clear { rows.get(r).and_then(|x| x.1) } else { None };
                b.item = matches!(w.at, At::Row(_)).then(|| rows.get(r).and_then(|x| x.1)).flatten();
                bands.push(b);
            }
        }
        // 다시 감지 않는 줄이 처음·블록 상자 옆이면 상자 밑으로 (사이는 빈 줄). 대화 끝 상자 옆이면 그대로 두고 상자를 내린다 (`end_floor`)
        let mut at = at;
        // 블록 첫 줄을 그 블록에 붙은 상자 밑으로 내렸다: 더한 빈 줄부터 그 블록이다 (블록 범위가 상자 위 끝부터, 고른 블록 막대가 상자 옆을 덮는다)
        let mut block_top = None;
        let first_of_block = rows[l.first].1.is_some() && (l.first == 0 || rows[l.first - 1].1 != rows[l.first].1);
        for _ in 0..=bands.len() {
            let beside: Vec<&Band> = bands.iter().filter(|b| b.overlaps(at, Some(at + l.n))).collect();
            if beside.is_empty() || !keeps_shape(&rows[l.first].0, &bands, at, l.n, width) {
                break;
            }
            let own = first_of_block && beside.iter().any(|b| b.item.is_some() && b.item == rows[l.first].1);
            match beside.iter().map(|b| b.b1).collect::<Option<Vec<usize>>>() {
                Some(ends) => {
                    let below = ends.into_iter().max().unwrap_or(at);
                    let (owner, item) = if own {
                        block_top = block_top.or(Some(n));
                        (owners[l.first], rows[l.first].1)
                    } else {
                        (out.owners.last().copied().unwrap_or(owners[l.first]), out.rows.last().and_then(|r| r.1).filter(|i| Some(*i) == rows[l.first].1))
                    };
                    pad_in(&mut out, &mut n, below, owner, item, dry);
                    at = n;
                }
                None => {
                    if out.end_floor.is_none_or(|f| at + l.n >= f) {
                        out.end_floor = Some(at + l.n);
                        out.end_floor_src = Some(l.first + l.n);
                    }
                    break;
                }
            }
        }
        for k in 0..l.n {
            out.map[l.first + k] = at;
        }
        if let Some(top) = block_top {
            out.map[l.first] = top;
        }
        let touched = bands.iter().any(|b| b.overlaps(at, Some(at + l.n))) && !keeps_shape(&rows[l.first].0, &bands, at, l.n, width);
        if !touched {
            n += l.n;
            if !dry {
                for k in 0..l.n {
                    let (r, item) = &rows[l.first + k];
                    out.rows.push((r.clone(), *item));
                    out.owners.push(owners[l.first + k]);
                }
            }
            continue;
        }
        let (item, owner) = (rows[l.first].1, owners[l.first]);
        let room = |r: usize| room_at(&bands, r, width);
        let pieces = rewrap(&rows[l.first..l.first + l.n], at, &room);
        n += pieces.len();
        if !dry {
            for row in pieces {
                out.rows.push((row, item));
                out.owners.push(owner);
            }
        }
    }
    // 대화 끝 블록의 clear 상자: 대화가 상자 아래 끝까지 (끝 블록에 든다)
    if let Some(end) = bands.iter().filter(|b| b.clear_item.is_some()).filter_map(|b| b.b1).max() {
        let owner = out.owners.last().copied().or(owners.last().copied()).unwrap_or(0);
        pad(&mut out, &mut n, end, owner, dry);
    }
    out.map[rows.len()] = n;
    // 밀려서 대화 끝보다 뒤로 간 상자도 놓는다: 대화 아래 빈 줄에 그리고 창 아래에서 잘린다 (짧은 대화에서 한 블록의 둘째 상자가 보이게.
    // 스크롤 범위는 늘리지 않는다)
    for b in &bands {
        let top = match b.b1 {
            None => b.b0.max(n.saturating_sub(b.rows)),
            Some(_) => b.b0,
        };
        out.placed.push(Placed { key: b.key, side: b.side, top, rows: b.rows, cols: b.cols });
    }
    out
}

/// 줄 수가 `to`가 되도록 빈 줄을 더한다 (블록 사이 빈 줄처럼 블록 없이, 본문 버퍼는 `owner` 블록에). 빈 줄은 앞 줄에서 감겨 넘어온
/// 빈 줄이라 본문 버퍼의 글은 그대로다 (복사·찾기가 같은 글을 본다)
fn pad(out: &mut Flowed, n: &mut usize, to: usize, owner: usize, dry: bool) {
    pad_in(out, n, to, owner, None, dry)
}

/// [`pad`]: 블록 안이면 그 블록의 줄로 (`item`: 고른 블록 막대가 끊기지 않게)
fn pad_in(out: &mut Flowed, n: &mut usize, to: usize, owner: usize, item: Option<usize>, dry: bool) {
    while *n < to {
        if !dry {
            out.pads.push(out.rows.len());
            out.rows.push((ScreenRow::cont(Line::raw(""), 0, ""), item));
            out.owners.push(owner);
        }
        *n += 1;
    }
}

/// 새 상자의 줄 자리: 같은 쪽 상자와 겹치면 그 아래로, 양쪽 사이 글이 너무 좁으면 다른 쪽 상자 아래로. 끝까지 차지한 상자(대화 끝)와 부딪치면 놓지 않는다
fn settle(bands: &[Band], w: &Want, at: usize, width: usize) -> Option<Band> {
    let mut b0 = at;
    for _ in 0..=bands.len() {
        let b1 = Some(b0 + w.rows);
        let block = bands.iter().find(|b| b.overlaps(b0, b1) && (b.side == w.side || width < b.cols + w.cols + 2 * GAP + MIN_TEXT));
        match block {
            None => return Some(Band { key: w.key, side: w.side, cols: w.cols, rows: w.rows, b0, b1, clear_item: None, item: None }),
            Some(b) => b0 = b.b1?,
        }
    }
    None
}

/// 화면 줄 `r`의 글 폭과 앞 장식(왼쪽 상자) 폭
fn room_at(bands: &[Band], r: usize, width: usize) -> (usize, usize) {
    let side = |s: Side| bands.iter().filter(|b| b.side == s && b.covers(r)).map(|b| b.cols + GAP).max().unwrap_or(0);
    let (l, rt) = (side(Side::Left), side(Side::Right));
    (width.saturating_sub(l + rt).max(1), l)
}

/// 글자 모음 하나 (글, 폭, 스타일, 링크 번호)
#[derive(Debug, Clone)]
struct G {
    text: String,
    w: usize,
    style: Style,
    link: Option<u32>,
}

impl G {
    fn space(&self) -> bool {
        self.text == " "
    }
}

/// 줄의 앞 `deco`칸 조각과 나머지 글자 모음 (링크 번호는 링크 칸에서)
fn split_row(r: &ScreenRow) -> (Vec<Span<'static>>, Vec<G>) {
    let mut deco = vec![];
    let mut gs = vec![];
    let mut col = 0;
    for sp in &r.line.spans {
        for g in sp.content.graphemes(true) {
            let w = cluster_width(g);
            if col < r.deco {
                match deco.last_mut() {
                    Some(Span { content, style, .. }) if *style == sp.style => content.to_mut().push_str(g),
                    _ => deco.push(Span::styled(g.to_string(), sp.style)),
                }
            } else {
                let link = r.links.iter().find(|l| col >= l.start && col < l.end).map(|l| l.n);
                gs.push(G { text: g.to_string(), w, style: sp.style, link });
            }
            col += w;
        }
    }
    (deco, gs)
}

/// 세로 막대 (인용·코드 블록 막대): 이어지는 줄에도 둔다. 가로줄(`──` 머리 줄)은 두지 않는다
fn vertical_bar(c: char) -> bool {
    matches!(c, '│' | '┃' | '║' | '▏' | '▎' | '▍' | '▌' | '▋' | '▐' | '┆' | '┇' | '┊' | '┋' | '|')
}

/// 줄 글 첫머리의 목록 표시 폭 (`• `·`◦ `·`▪ `(깊이마다), `3. `: Markdown은 목록 표시를 장식이 아니라 글로 친다). 이어지는 줄은 그만큼
/// 들인다. 목록이 아닌 줄이 그렇게 시작해도 들인다 (모양만, 글은 같다)
fn marker_width(gs: &[G]) -> usize {
    let t: String = gs.iter().take(12).map(|g| g.text.as_str()).collect();
    if ["• ", "◦ ", "▪ "].iter().any(|m| t.starts_with(m)) {
        return 2;
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && t[digits..].starts_with(". ") {
        return digits + 2;
    }
    0
}

/// 이어지는 줄의 앞 장식이 없을 때(한 줄짜리를 처음 나눌 때) 첫 줄 장식에서 만든다: 세로 막대는 두고 나머지는 같은 폭 공백
fn cont_of(first: &[Span<'static>]) -> Vec<Span<'static>> {
    first
        .iter()
        .map(|sp| {
            let t: String = sp
                .content
                .graphemes(true)
                .map(|g| {
                    let bar = g.chars().next().is_some_and(vertical_bar);
                    if bar {
                        g.to_string()
                    } else {
                        " ".repeat(cluster_width(g))
                    }
                })
                .collect();
            Span::styled(t, sp.style)
        })
        .collect()
}

fn spans_w(v: &[Span]) -> usize {
    v.iter().map(|s| crate::wrap::str_width(&s.content)).sum()
}

/// 논리 줄 하나(먼저 감은 줄들)를 줄마다 `room(화면 줄) = (글 폭, 앞 장식 폭)`으로 다시 감는다. `at`은 첫 줄의 화면 줄 번호
fn rewrap(src: &[(ScreenRow, Option<usize>)], at: usize, room: &dyn Fn(usize) -> (usize, usize)) -> Vec<ScreenRow> {
    let first = &src[0].0;
    let line_style = first.line.style;
    let urls: Vec<(u32, Arc<str>)> = src.iter().flat_map(|(r, _)| r.links.iter().map(|l| (l.n, l.url.clone()))).collect();
    let (head, mut gs) = split_row(first);
    let mut cont: Option<Vec<Span<'static>>> = None;
    for (r, _) in &src[1..] {
        let (d, g) = split_row(r);
        cont.get_or_insert(d);
        // 감을 때 버린 글(공백)을 되살린다. 스타일은 앞뒤 글자가 같으면 그것 (인라인 코드 바탕이 가운데서 끊기지 않게)
        if let Some(j) = &r.joint {
            let style = match (gs.last(), g.first()) {
                (Some(a), Some(b)) if a.style == b.style => a.style,
                _ => Style::default(),
            };
            for t in j.graphemes(true) {
                gs.push(G { text: t.to_string(), w: cluster_width(t), style, link: None });
            }
        }
        gs.extend(g);
    }
    let cont = cont.unwrap_or_else(|| {
        let mut c = cont_of(&head);
        let m = marker_width(&gs);
        if m > 0 {
            c.push(Span::raw(" ".repeat(m)));
        }
        c
    });
    let (head_w, cont_w) = (spans_w(&head), spans_w(&cont));
    let mut out = vec![];
    let mut i = 0;
    let mut joint: Option<String> = first.joint.clone();
    loop {
        let r = at + out.len();
        let (limit, lead) = room(r);
        let (prefix, pw) = if out.is_empty() { (head.clone(), head_w) } else { (cont.clone(), cont_w) };
        let avail = limit.saturating_sub(pw).max(1);
        let start = i;
        let mut used = 0;
        while i < gs.len() && used + gs[i].w <= avail {
            used += gs[i].w;
            i += 1;
        }
        // 한 글자도 들지 않으면(폭보다 넓은 글자) 하나는 넣는다
        if i == start && i < gs.len() {
            i += 1;
        }
        let (end, next, dropped) = if i >= gs.len() {
            (gs.len(), gs.len(), String::new())
        } else if gs[i].space() {
            // 넘친 곳이 공백: 거기서 나누고 공백들은 다음 줄의 joint로
            let mut j = i;
            while j < gs.len() && gs[j].space() {
                j += 1;
            }
            (i, j, gs[i..j].iter().map(|g| g.text.as_str()).collect())
        } else {
            // 낱말 가운데: 앞의 마지막 공백(그 앞에 글이 있는)에서 나눈다, 없으면 글자 단위
            let mut sb = None;
            let mut k = i;
            while k > start {
                if gs[k - 1].space() {
                    let mut s0 = k - 1;
                    while s0 > start && gs[s0 - 1].space() {
                        s0 -= 1;
                    }
                    if gs[start..s0].iter().any(|g| !g.space()) {
                        sb = Some((s0, k));
                    }
                    break;
                }
                k -= 1;
            }
            match sb {
                Some((s0, s1)) => (s0, s1, gs[s0..s1].iter().map(|g| g.text.as_str()).collect()),
                None => (i, i, String::new()),
            }
        };
        let mut spans = prefix;
        let mut links: Vec<RowLink> = vec![];
        let mut col = pw;
        for g in &gs[start..end] {
            match spans.last_mut() {
                Some(Span { content, style, .. }) if *style == g.style && col > pw => content.to_mut().push_str(&g.text),
                _ => spans.push(Span::styled(g.text.clone(), g.style)),
            }
            if let Some(n) = g.link {
                match links.last_mut() {
                    Some(l) if l.n == n && l.end == col => l.end += g.w,
                    _ => {
                        if let Some((_, url)) = urls.iter().find(|(m, _)| *m == n) {
                            links.push(RowLink { start: col, end: col + g.w, n, url: url.clone() });
                        }
                    }
                }
            }
            col += g.w;
        }
        let mut row = ScreenRow { line: Line::from(spans).style(line_style), deco: pw, joint: joint.take(), links, image: first.image, table: false };
        if lead > 0 {
            // indent는 줄 스타일(사용자 글 바탕)을 새로 만든 줄에 옮기지 않는다
            row = row.indent(lead);
            row.line.style = line_style;
        }
        out.push(row);
        if next >= gs.len() && end >= gs.len() {
            break;
        }
        i = next;
        joint = Some(dropped);
        if i >= gs.len() {
            // 줄 끝 공백에서 나눴다: 남은 글이 없으면 빈 줄을 더하지 않는다 (버린 공백은 앞 줄 끝에 둔다)
            if let Some(last) = out.last_mut() {
                if let Some(j) = joint.take() {
                    last.line.spans.push(Span::raw(j));
                }
            }
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrap::wrap_spans;
    use crate::wrap::Seg;

    /// 본문 버퍼가 보는 글: 장식을 빼고 감긴 줄은 joint로 잇는다 (body.rs `BodyBuilder`와 같은 규칙)
    fn body_text(rows: &[(ScreenRow, Option<usize>)]) -> String {
        let mut s = String::new();
        for (i, (r, _)) in rows.iter().enumerate() {
            match &r.joint {
                Some(j) if i > 0 => {
                    s.push_str(j);
                }
                _ if i > 0 => s.push('\n'),
                _ => {}
            }
            s.push_str(&r.content());
        }
        s
    }

    fn text_rows(text: &str, width: usize, item: usize) -> Vec<(ScreenRow, Option<usize>)> {
        wrap_spans(&[Seg::new(text, Style::default())], &[], width, vec![Span::raw("❯ ")], 2, vec![Span::raw("  ")]).into_iter().map(|r| (r, Some(item))).collect()
    }

    fn widths(rows: &[(ScreenRow, Option<usize>)]) -> Vec<usize> {
        rows.iter().map(|(r, _)| crate::wrap::str_width(&r.line.spans.iter().map(|s| s.content.as_ref()).collect::<String>().trim_end())).collect()
    }

    fn words(n: usize) -> String {
        (1..=n).map(|i| format!("w{i:03}")).collect::<Vec<_>>().join(" ")
    }

    /// 상자가 없으면 그대로
    #[test]
    fn no_boxes_keeps_rows() {
        let rows = text_rows(&words(40), 50, 0);
        let n = rows.len();
        let f = flow(rows.clone(), vec![0; n], 50, &[]);
        assert_eq!(f.rows, rows);
        assert_eq!(f.map, (0..=n).collect::<Vec<_>>());
        assert!(f.placed.is_empty());
    }

    /// 처음 상자: 옆 4줄은 좁게, 아래는 다시 넓게, 글은 같다 (본문 버퍼 글도)
    #[test]
    fn start_box_narrows_rows_beside_it() {
        let rows = text_rows(&words(40), 50, 0);
        let before = body_text(&rows);
        let n = rows.len();
        let f = flow(rows, vec![0; n], 50, &[Want { key: 7, side: Side::Right, cols: 10, rows: 4, at: At::Start, clear: false }]);
        assert_eq!(f.placed, vec![Placed { key: 7, side: Side::Right, top: 0, rows: 4, cols: 10 }]);
        let w = widths(&f.rows);
        assert!(w[..4].iter().all(|x| *x <= 50 - 11), "상자 옆은 39칸 안: {w:?}");
        assert!(w[4..w.len() - 1].iter().all(|x| *x > 39), "상자 아래는 넓게: {w:?}");
        assert_eq!(body_text(&f.rows), before, "글자는 하나도 버리지 않는다");
        assert!(f.rows[1..].iter().all(|(r, _)| r.joint.is_some()), "한 논리 줄 그대로");
    }

    /// 왼쪽 상자: 옆 줄 앞에 상자 폭 + 한 칸 장식, 커서 자리(장식)도 그만큼
    #[test]
    fn left_box_indents_rows() {
        let rows = text_rows(&words(30), 50, 0);
        let n = rows.len();
        let f = flow(rows, vec![0; n], 50, &[Want { key: 1, side: Side::Left, cols: 8, rows: 3, at: At::Start, clear: false }]);
        for (r, _) in &f.rows[..3] {
            let s: String = r.line.spans.iter().map(|s| s.content.as_ref()).collect();
            assert!(s.starts_with(&" ".repeat(9)), "{s:?}");
            assert!(r.deco >= 9);
        }
        let s: String = f.rows[3].0.line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(!s.starts_with(' ') || s.starts_with("  w"), "상자 아래는 원래 자리: {s:?}");
    }

    /// 끝 상자: 상자 아래 끝이 마지막 줄, 상자 옆 줄은 좁다, 앞 블록은 그대로
    #[test]
    fn end_box_sits_at_the_bottom() {
        let mut rows = text_rows(&words(60), 50, 0);
        let head = rows.len();
        rows.push((ScreenRow::plain(Line::raw("")), None));
        rows.extend(text_rows(&words(30), 50, 1));
        let mut owners = vec![0; head + 1];
        owners.resize(rows.len(), 1);
        let first_block: Vec<_> = rows[..head].to_vec();
        let f = flow(rows, owners, 50, &[Want { key: 2, side: Side::Right, cols: 12, rows: 3, at: At::End, clear: false }]);
        let n = f.rows.len();
        assert_eq!(f.placed, vec![Placed { key: 2, side: Side::Right, top: n - 3, rows: 3, cols: 12 }]);
        let w = widths(&f.rows);
        assert!(w[n - 3..].iter().all(|x| *x <= 50 - 13), "{w:?}");
        assert_eq!(&f.rows[..head], &first_block[..], "상자에 걸치지 않은 블록은 그대로");
        assert_eq!(f.map[head + 1], head + 1, "둘째 블록 첫 줄");
        assert_eq!(f.map[f.map.len() - 1], n);
    }

    /// 대화가 상자보다 짧으면 끝 상자는 첫 줄부터 (상자가 대화 아래로 나간다)
    #[test]
    fn end_box_with_short_conversation() {
        let rows = text_rows("ok", 50, 0);
        let f = flow(rows, vec![0], 50, &[Want { key: 3, side: Side::Left, cols: 6, rows: 5, at: At::End, clear: false }]);
        assert_eq!(f.placed, vec![Placed { key: 3, side: Side::Left, top: 0, rows: 5, cols: 6 }]);
        assert_eq!(f.rows.len(), 1);
    }

    /// 같은 쪽 상자 둘: 뒤 상자는 앞 상자 아래로. 양쪽이면 나란히
    #[test]
    fn boxes_on_one_side_stack() {
        let rows = text_rows(&words(80), 60, 0);
        let n = rows.len();
        let a = Want { key: 1, side: Side::Right, cols: 8, rows: 3, at: At::Start, clear: false };
        let b = Want { key: 2, side: Side::Right, cols: 8, rows: 2, at: At::Start, clear: false };
        let c = Want { key: 3, side: Side::Left, cols: 8, rows: 2, at: At::Start, clear: false };
        let f = flow(rows, vec![0; n], 60, &[a, b, c]);
        let top = |k| f.placed.iter().find(|p| p.key == k).map(|p| p.top);
        assert_eq!((top(1), top(2), top(3)), (Some(0), Some(3), Some(0)));
        // 줄 폭에는 왼쪽 상자 장식 9칸이 든다: 글은 60 - 9 - 9칸 안
        let w = widths(&f.rows);
        assert!(w[..2].iter().all(|x| *x <= 60 - 9), "양쪽 상자 옆: {w:?}");
        let s0: String = f.rows[0].0.line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(s0.starts_with(&" ".repeat(9)), "{s0:?}");
    }

    /// 짧은 대화에서 같은 블록의 상자 둘: 뒤 상자가 대화 끝 아래로 밀려도 놓는다 (대화 아래 빈 줄에 그린다, 줄은 늘지 않는다)
    #[test]
    fn box_pushed_below_a_short_conversation_is_kept() {
        let rows = text_rows("짧은 대화", 60, 0);
        let a = Want { key: 1, side: Side::Right, cols: 8, rows: 3, at: At::Row(0), clear: false };
        let b = Want { key: 2, side: Side::Right, cols: 8, rows: 3, at: At::Row(0), clear: false };
        let f = flow(rows, vec![0], 60, &[a, b]);
        let top = |k| f.placed.iter().find(|p| p.key == k).map(|p| p.top);
        assert_eq!((top(1), top(2)), (Some(0), Some(3)), "둘째 상자는 첫 상자 아래 (대화 끝 뒤)");
        assert_eq!(f.rows.len(), 1, "대화 줄은 늘지 않는다");
    }

    type Rows = Vec<(ScreenRow, Option<usize>)>;

    /// 짧은 블록 + 블록 사이 빈 줄 + 긴 블록 (`transcript_rows` 모양: 사이 빈 줄은 앞 블록에 든다). 줄, 줄마다 블록, 둘째 블록 첫 줄
    /// 글 한 문단 뒤 표 (한 블록)
    fn para_and_table(width: usize) -> (Rows, Vec<usize>) {
        let md = format!("{}\n\n| 이름 | 값 |\n|---|---|\n| 하나 | 1 |\n| 둘 | 2 |\n| 셋 | 3 |", words(6));
        let rows: Rows = crate::markdown::render_rows(&md, width, Style::default()).into_iter().map(|r| (r, Some(0))).collect();
        let owners = vec![0; rows.len()];
        (rows, owners)
    }

    fn table_rows(f: &Flowed) -> Vec<(usize, String)> {
        f.rows.iter().enumerate().filter(|(_, (r, _))| r.table).map(|(i, _)| (i, row_text(f, i))).collect()
    }

    /// 표는 상자 옆에서 다시 감지 않는다: 처음 상자 옆이면 상자 밑으로 (사이는 빈 줄, 본문 버퍼 글은 그대로). 대화 끝 상자 옆이면 상자를 표
    /// 밑으로 내리고 대화가 상자 아래 끝까지 늘어난다
    #[test]
    fn table_rows_are_not_rewrapped_beside_a_box() {
        let (rows, owners) = para_and_table(40);
        let plain = flow(rows.clone(), owners.clone(), 40, &[]);
        let before = table_rows(&plain);
        assert_eq!(before.len(), 5, "머리·구분·행 셋: {before:?}");
        let start = Want { key: 1, side: Side::Right, cols: 19, rows: 6, at: At::Start, clear: false };
        let f = flow(rows.clone(), owners.clone(), 40, &[start]);
        let after = table_rows(&f);
        assert_eq!(after.iter().map(|(_, t)| t).collect::<Vec<_>>(), before.iter().map(|(_, t)| t).collect::<Vec<_>>(), "표 줄은 그대로");
        assert!(after[0].0 >= 6, "표는 상자(0~5줄) 밑에서: {after:?}");
        assert!(f.pads.iter().all(|p| *p < 6) && !f.pads.is_empty(), "상자 옆 빈 줄: {:?}", f.pads);
        assert!(f.pads.iter().all(|p| f.rows[*p].1 == Some(0)), "블록 안 빈 줄은 그 블록 줄");
        assert_eq!(body_text(&f.rows), body_text(&plain.rows), "본문 버퍼 글은 그대로");
        // 대화 끝 상자: 표 밑에
        let end = Want { key: 2, side: Side::Right, cols: 19, rows: 4, at: At::End, clear: false };
        let f = flow(rows, owners, 40, &[end]);
        let after = table_rows(&f);
        assert_eq!(after.iter().map(|(_, t)| t).collect::<Vec<_>>(), before.iter().map(|(_, t)| t).collect::<Vec<_>>());
        let last_table = after.last().unwrap().0;
        assert_eq!(f.placed[0].top, last_table + 1, "상자는 표 바로 밑");
        assert_eq!(f.rows.len(), f.placed[0].top + 4, "대화가 상자 아래 끝까지 늘어난다");
        assert_eq!(body_text(&f.rows), body_text(&plain.rows));
    }

    /// 대화 끝 상자를 표 밑으로 내리면 처음 놓기에서 상자 옆이던 위 문단이 넓게 다시 감겨 줄이 준다: 상자는 줄어든 표 끝 바로 밑에 (porchr-ui#40:
    /// 처음 놓기의 표 끝 줄 번호로 내려 표와 상자 사이에 빈 줄이 남았다)
    #[test]
    fn end_box_moved_below_a_table_sits_right_under_it() {
        let md = format!("{}\n\n| 이름 | 값 |\n|---|---|\n| 하나 | 1 |\n| 둘 | 2 |\n| 셋 | 3 |", words(30));
        let rows: Rows = crate::markdown::render_rows(&md, 40, Style::default()).into_iter().map(|r| (r, Some(0))).collect();
        let owners = vec![0; rows.len()];
        let plain = flow(rows.clone(), owners.clone(), 40, &[]);
        let end = Want { key: 2, side: Side::Right, cols: 19, rows: 12, at: At::End, clear: false };
        let f = flow(rows, owners, 40, &[end]);
        let last_table = table_rows(&f).last().unwrap().0;
        assert_eq!(f.placed[0].top, last_table + 1, "상자는 표 바로 밑: {:?}", f.rows.iter().map(|(r, _)| r.content()).collect::<Vec<_>>());
        assert_eq!(f.rows.len(), f.placed[0].top + 12, "대화가 상자 아래 끝까지");
        assert_eq!(body_text(&f.rows), body_text(&plain.rows));
    }

    /// 블록에 붙은 상자인데 그 블록 첫 줄이 표: 표를 상자 밑으로 내리며 더한 빈 줄은 그 블록의 줄이고 블록 범위는 상자 위 끝부터 (porchr-ui#40:
    /// 더한 빈 줄이 앞 블록에 들어 그 블록을 고르면 막대가 상자 옆을 덮지 않았다)
    #[test]
    fn block_box_beside_a_leading_table_keeps_its_rows_in_the_block() {
        let mut rows = text_rows("짧은 질문", 40, 0);
        rows.push((ScreenRow::plain(Line::raw("")), None));
        let second = rows.len();
        let md = "| 이름 | 값 |\n|---|---|\n| 하나 | 1 |\n| 둘 | 2 |\n\n뒤 글";
        rows.extend(crate::markdown::render_rows(md, 40, Style::default()).into_iter().map(|r| (r, Some(1))));
        let owners: Vec<usize> = (0..rows.len()).map(|i| usize::from(i >= second)).collect();
        let plain = flow(rows.clone(), owners.clone(), 40, &[]);
        let f = flow(rows, owners, 40, &[Want { key: 1, side: Side::Right, cols: 19, rows: 4, at: At::Row(second), clear: false }]);
        let top = f.placed[0].top;
        let first_table = table_rows(&f)[0].0;
        assert!(first_table >= top + 4, "표는 상자 밑: 상자 {top}, 표 {first_table}");
        assert_eq!(f.map[second], top, "블록 범위는 상자 위 끝부터");
        assert!((top..first_table).all(|i| f.rows[i].1 == Some(1) && f.owners[i] == 1), "상자 옆 빈 줄은 그 블록 줄: {:?} {:?}", f.rows.iter().map(|r| r.1).collect::<Vec<_>>(), f.owners);
        assert_eq!(body_text(&f.rows), body_text(&plain.rows));
    }

    /// 앞 장식이 상자 옆 글 폭을 거의 다 차지하는 줄(깊은 인용)은 상자 밑으로: 감아도 글자가 좁힌 폭 밖, 상자 밑에 놓였다
    #[test]
    fn rows_whose_decoration_fills_the_room_go_below_the_box() {
        // 인용 11겹: 장식 22칸, 글 폭 40, 오른쪽 상자 19칸 (옆 글 폭 20)
        let md = format!("{}\n\n{}{}", words(4), "> ".repeat(11), words(3));
        let rows: Rows = crate::markdown::render_rows(&md, 40, Style::default()).into_iter().map(|r| (r, Some(0))).collect();
        let owners = vec![0; rows.len()];
        let deep = rows.iter().position(|(r, _)| r.deco >= 22).expect("깊은 인용 줄");
        let plain = flow(rows.clone(), owners.clone(), 40, &[]);
        let f = flow(rows, owners, 40, &[Want { key: 1, side: Side::Right, cols: 19, rows: 5, at: At::Start, clear: false }]);
        let at = f.rows.iter().position(|(r, _)| r.deco >= 22).unwrap();
        assert!(at >= 5 && deep < 5, "상자(0~4줄) 밑으로: {deep} → {at}");
        assert_eq!(row_text(&f, at), row_text(&plain, deep), "다시 감지 않았다");
        assert!(widths(&f.rows[..5]).iter().all(|w| *w <= 20), "상자 옆 줄은 상자 앞까지만");
        assert_eq!(body_text(&f.rows), body_text(&plain.rows));
    }

    fn two_blocks(first: &str, second: &str) -> (Rows, Vec<usize>, usize) {
        let mut rows = text_rows(first, 60, 0);
        let n0 = rows.len();
        rows.push((ScreenRow::plain(Line::raw("")), None));
        rows.extend(text_rows(second, 60, 1));
        let owners = (0..rows.len()).map(|i| usize::from(i > n0)).collect();
        (rows, owners, n0 + 1)
    }

    fn row_text(f: &Flowed, i: usize) -> String {
        f.rows[i].0.line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    /// clear 상자: 다음 블록은 상자 밑 한 줄 뒤에서. 더한 빈 줄은 앞 블록에 들고, 글은 하나도 바뀌지 않는다
    #[test]
    fn clear_box_pushes_the_next_block_below_it() {
        let (rows, owners, second) = two_blocks("짧은 질문", &words(40));
        let before = body_text(&rows);
        let w = Want { key: 1, side: Side::Right, cols: 8, rows: 4, at: At::Row(0), clear: true };
        let f = flow(rows.clone(), owners.clone(), 60, std::slice::from_ref(&w));
        assert_eq!(f.placed.iter().map(|p| p.top).collect::<Vec<_>>(), vec![0]);
        // 상자 줄 0~3, 빈 줄 4, 다음 블록은 5부터
        assert_eq!(f.map[second], 4 + CLEAR_GAP, "다음 블록 첫 줄");
        assert!(row_text(&f, f.map[second]).starts_with("❯ w001"), "{:?}", row_text(&f, f.map[second]));
        assert!((1..f.map[second]).all(|i| row_text(&f, i).trim().is_empty() && f.rows[i].1.is_none()), "사이는 빈 줄");
        assert!((1..f.map[second]).all(|i| f.owners[i] == 0), "더한 빈 줄은 앞 블록에: {:?}", f.owners);
        assert_eq!(f.pads, (2..f.map[second]).collect::<Vec<_>>(), "블록 사이 빈 줄(1) 뒤에 더한 줄");
        assert_eq!(body_text(&f.rows), before, "본문 버퍼의 글은 그대로 (더한 줄은 감겨 넘어온 빈 줄)");
        // clear가 아니면 전처럼 다음 블록이 상자 옆에 감긴다
        let f = flow(rows, owners, 60, &[Want { clear: false, ..w }]);
        assert_eq!(f.map[second], second, "clear가 아니면 줄을 더하지 않는다");
    }

    /// 블록이 상자보다 길면 줄을 더하지 않는다. 한 블록의 상자 둘은 둘 다 지난 뒤에서
    #[test]
    fn clear_boxes_stack_and_long_blocks_are_untouched() {
        let (rows, owners, _) = two_blocks(&words(60), &words(10));
        let w = Want { key: 1, side: Side::Right, cols: 8, rows: 2, at: At::Row(0), clear: true };
        let f = flow(rows.clone(), owners.clone(), 60, std::slice::from_ref(&w));
        let plain = flow(rows.clone(), owners.clone(), 60, &[Want { clear: false, ..w.clone() }]);
        assert_eq!(f.rows, plain.rows, "블록이 상자보다 길면 같다");
        let (rows, owners, second2) = two_blocks("짧은 질문", &words(10));
        let a = Want { key: 1, side: Side::Right, cols: 8, rows: 3, at: At::Row(0), clear: true };
        let b = Want { key: 2, side: Side::Right, cols: 8, rows: 3, at: At::Row(0), clear: true };
        let f = flow(rows, owners, 60, &[a, b]);
        let top = |k| f.placed.iter().find(|p| p.key == k).map(|p| p.top);
        assert_eq!((top(1), top(2)), (Some(0), Some(3)));
        assert_eq!(f.map[second2], 6 + CLEAR_GAP, "둘째 상자 밑 한 줄 뒤");
    }

    /// 대화 끝 블록의 clear 상자: 대화가 상자 아래 끝까지 늘어난다 (끝 블록에 든다)
    #[test]
    fn clear_box_on_the_last_block_extends_the_conversation() {
        let rows = text_rows("짧은 대화", 60, 0);
        let w = Want { key: 1, side: Side::Right, cols: 8, rows: 4, at: At::Row(0), clear: true };
        let f = flow(rows.clone(), vec![0], 60, std::slice::from_ref(&w));
        assert_eq!(f.rows.len(), 4, "상자 높이까지");
        assert_eq!(f.map[1], 4, "블록 끝도 상자 아래 끝");
        assert_eq!(f.owners, vec![0; 4]);
        assert_eq!(f.pads, vec![1, 2, 3]);
        assert_eq!(body_text(&f.rows), body_text(&rows));
        assert_eq!(flow(rows, vec![0], 60, &[Want { clear: false, ..w }]).rows.len(), 1);
    }

    /// 상자가 너무 넓으면 놓지 않는다
    #[test]
    fn too_wide_box_is_not_placed() {
        let rows = text_rows(&words(10), 30, 0);
        let n = rows.len();
        let f = flow(rows.clone(), vec![0; n], 30, &[Want { key: 1, side: Side::Right, cols: 25, rows: 2, at: At::Start, clear: false }]);
        assert!(f.placed.is_empty());
        assert_eq!(f.rows, rows);
    }

    /// 앞 공백(코드 들여쓰기)·링크·스타일은 남는다
    #[test]
    fn rewrap_keeps_indent_links_and_styles() {
        let url: Arc<str> = Arc::from("https://example.com");
        let bold = Style::new().add_modifier(ratatui::style::Modifier::BOLD);
        // 코드 블록 줄처럼 앞 공백이 든 줄 (wrap_spans는 줄 머리 공백을 버리니 손으로 만든다)
        let mut row = ScreenRow::new(Line::from(vec![Span::raw("│ "), Span::raw("    let "), Span::styled("example link", bold), Span::raw(" and more words after it")]), 2);
        row.links = vec![RowLink { start: 10, end: 22, n: 0, url: url.clone() }];
        let rows = vec![(row, Some(0))];
        let before = body_text(&rows);
        let f = flow(rows, vec![0], 60, &[Want { key: 1, side: Side::Right, cols: 30, rows: 3, at: At::Start, clear: false }]);
        assert_eq!(body_text(&f.rows), before);
        assert!(f.rows.len() >= 2);
        let s0: String = f.rows[0].0.line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(s0.starts_with("│     let"), "앞 공백 그대로: {s0:?}");
        let s1: String = f.rows[1].0.line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(s1.starts_with("│ "), "이어지는 줄은 막대: {s1:?}");
        let links: Vec<&RowLink> = f.rows.iter().flat_map(|(r, _)| r.links.iter()).collect();
        assert!(!links.is_empty() && links.iter().all(|l| l.n == 0 && &*l.url == "https://example.com"));
        let bolded: String = f.rows.iter().flat_map(|(r, _)| r.line.spans.iter()).filter(|s| s.style == bold).map(|s| s.content.as_ref()).collect();
        assert_eq!(bolded.replace(' ', ""), "examplelink");
    }

    /// 상자 옆에서 다시 감은 질문 밑 그림 줄도 몇째 그림인지 남는다 (porchr#35: 그 줄을 누르거나 Enter면 그 그림)
    #[test]
    fn rewrap_keeps_the_image_line_tag() {
        let mut rows = text_rows(&words(6), 60, 0);
        for k in 0..2 {
            let mut r = ScreenRow::new(Line::from(vec![Span::raw("  "), Span::raw(format!("[Image #{}] 16×8 png", k + 1))]), 60);
            r.image = Some(k);
            rows.push((r, Some(0)));
        }
        let n = rows.len();
        let f = flow(rows, vec![0; n], 60, &[Want { key: 1, side: Side::Right, cols: 20, rows: n + 2, at: At::Start, clear: false }]);
        assert_eq!(f.placed.len(), 1, "상자가 그 줄들 옆에 놓였다");
        let tags: Vec<Option<usize>> = f.rows.iter().map(|(r, _)| r.image).filter(Option::is_some).collect();
        assert_eq!(tags, vec![Some(0), Some(1)]);
    }

    /// 양쪽 끝 상자 사이 글이 MIN_TEXT보다 좁아지면 뒤 끝 상자는 놓지 않는다
    #[test]
    fn two_end_boxes_keep_room_for_text() {
        let rows = text_rows(&words(20), 50, 0);
        let n = rows.len();
        let l = Want { key: 1, side: Side::Left, cols: 25, rows: 3, at: At::End, clear: false };
        let r = Want { key: 2, side: Side::Right, cols: 25, rows: 3, at: At::End, clear: false };
        let f = flow(rows, vec![0; n], 50, &[l, r]);
        assert_eq!(f.placed.iter().map(|p| p.key).collect::<Vec<_>>(), vec![1]);
        assert!(f.rows.len() < 10, "글이 한 글자씩 감기지 않는다: {}", f.rows.len());
    }

    /// 끝 상자: 상자 위에 상자 없이 좁은 줄은 (거의) 없고, 상자 옆 줄은 늘 좁다. 여러 폭·글 길이·높이로
    #[test]
    fn end_box_leaves_no_narrow_rows_above_it() {
        let mut slack_rows = 0;
        for width in [30, 41, 60] {
            for n_words in [5, 19, 40, 77] {
                for h in [2, 3, 6] {
                    let rows = text_rows(&words(n_words), width, 0);
                    let n = rows.len();
                    let cols = 15;
                    let f = flow(rows, vec![0; n], width, &[Want { key: 1, side: Side::Right, cols, rows: h, at: At::End, clear: false }]);
                    let p = &f.placed[0];
                    let w = widths(&f.rows);
                    let limit = width - cols - GAP;
                    assert!(w[p.top.min(w.len())..].iter().all(|x| *x <= limit), "상자 옆은 좁다: {width} {n_words} {h} {w:?} {p:?}");
                    // 상자 위 줄 가운데 다음 줄이 이어지는(감긴) 줄이 좁으면 상자 없이 좁은 줄이다
                    // 상자 위 끝부터 끝까지 글을 좁게 감으니, 그 줄 수가 상자 높이와 맞지 않으면 상자 위에 좁은 줄이 몇 줄 남는다
                    // (상자를 대화 아래로 내보내면 맨 아래를 따라가는 동안 상자가 잘린다). 남는 줄 수는 넓은 폭과 좁은 폭의 비에 달렸다:
                    // 여기처럼 상자가 창 폭의 절반보다 좁으면 상자 높이까지 (넓은 상자는 더 남을 수 있다)
                    let k = (0..p.top).filter(|&r| r + 1 < f.rows.len() && f.rows[r + 1].0.joint.is_some() && w[r] <= limit).count();
                    assert!(k <= h, "상자 없이 좁은 줄 {k}: {width} {n_words} {h} {w:?} {p:?}");
                    slack_rows += k;
                }
            }
        }
        assert!(slack_rows <= 15, "36 경우에 상자 없이 좁은 줄: {slack_rows}");
    }

    /// 한 줄짜리를 나눌 때 이어지는 줄: 목록 표시만큼 들이고, 가로줄 머리(`── `)는 되풀이하지 않는다, 세로 막대는 되풀이한다
    #[test]
    fn continuation_prefix_of_single_rows() {
        let list = ScreenRow::new(Line::from(vec![Span::raw("• "), Span::raw("alpha beta gamma delta epsilon zeta eta theta")]), 0);
        let inner = ScreenRow::new(Line::from(vec![Span::raw("  "), Span::raw("◦ "), Span::raw("alpha beta gamma delta epsilon zeta eta theta")]), 2);
        let head = ScreenRow::new(Line::from(vec![Span::raw("── "), Span::raw("cleared here and some more words to wrap")]), 3);
        let quote = ScreenRow::new(Line::from(vec![Span::raw("▎ "), Span::raw("quoted words that wrap beside the box")]), 2);
        for (row, want) in [(list, "  "), (inner, "    "), (head, "   "), (quote, "▎ ")] {
            let f = flow(vec![(row, Some(0))], vec![0], 40, &[Want { key: 1, side: Side::Right, cols: 20, rows: 3, at: At::Start, clear: false }]);
            assert!(f.rows.len() >= 2);
            let s1: String = f.rows[1].0.line.spans.iter().map(|s| s.content.as_ref()).collect();
            assert!(s1.starts_with(want) && !s1[want.len()..].starts_with(' '), "{want:?}: {s1:?}");
            assert!(!s1.contains('─'), "{s1:?}");
        }
    }

    /// 넓은 글자(한글)는 반 칸에 걸치지 않는다
    #[test]
    fn wide_chars_do_not_split() {
        let rows = text_rows(&"가나다라마바사아자차카타파하".repeat(4), 40, 0);
        let n = rows.len();
        let before = body_text(&rows);
        let f = flow(rows, vec![0; n], 40, &[Want { key: 1, side: Side::Right, cols: 13, rows: 4, at: At::Start, clear: false }]);
        let w = widths(&f.rows);
        assert!(w[..4].iter().all(|x| *x <= 40 - 14), "{w:?}");
        assert_eq!(body_text(&f.rows), before);
    }
}
