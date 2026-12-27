//! 대화 창·canvas window의 얇은 스크롤바 (porchr-ui#38): 스크롤할 때 window 맨 오른쪽 글 칸에 글 위로 겹쳐 그리고, 잠시 뒤 사라진다.
//!
//! - 칸을 따로 두지 않는다 (글 폭은 그대로다). 막대가 덮는 칸만 바꾸고 그 칸의 바탕은 남긴다. window가 둘 이상일 때 비워 두는 맨 오른쪽 칸
//!   (지금 window 표시 자리)은 글 칸이 아니라 겹치지 않는다
//! - **스크롤인가는 그린 결과로 본다** ([`Trail`]): 같은 글을 같은 폭으로 그렸는데 맨 위 줄이 옮겨 갔으면 스크롤이다 (키·바퀴·끌기·찾기로 뛰기 …,
//!   길마다 따로 알리지 않아도 된다). 맨 아래에서 새 글을 따라 내려간 것, 다른 세션으로 바꾼 것(돌아온 세션의 보던 자리로 가는 것도), window 크기가
//!   바뀐 것(나누기, 다시 감기)은 아니다
//! - 끄기: `porchr.opt.scrollbar = false` (기본 true)

use crate::state::UiState;
use crate::theme::{hl, Hl};
use crate::wins::WinName;
use ratatui::layout::{Position, Rect};
use ratatui::Frame;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthStr;

/// 마지막으로 스크롤한 뒤 보이는 시간
pub const SHOW: Duration = Duration::from_millis(1000);

/// 막대 (칸의 오른쪽 반: 글과 붙어 보이지 않게 얇다)
const BAR: &str = "▐";

/// window 하나를 마지막으로 그린 모습
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seen {
    /// 무슨 글인가 (세션·canvas 파일)
    what: u64,
    size: (u16, u16),
    top: usize,
    /// 맨 아래를 보고 있었나
    end: bool,
}

/// window 하나의 스크롤 자취 (`WinView`가 갖는다: 보기를 맞바꾸면 같이 간다)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Trail {
    seen: Option<Seen>,
    /// 마지막으로 스크롤한 때
    moved: Option<Instant>,
}

impl Trail {
    fn note(&mut self, now_seen: Seen, now: Instant) {
        let Some(was) = self.seen.replace(now_seen) else { return };
        if was.what != now_seen.what || was.size != now_seen.size {
            self.moved = None;
        } else if was.top != now_seen.top && !(was.end && now_seen.end) {
            self.moved = Some(now);
        }
    }

    /// 엔진이 보는 곳을 옮겼다 (돌아온 세션의 보던 자리로): 다음에 그릴 때 스크롤로 세지 않는다
    pub fn jumped(&mut self) {
        *self = Self::default();
    }

    /// 언제까지 보이나 (지났으면 None)
    fn until(&self, now: Instant) -> Option<Instant> {
        self.moved.map(|m| m + SHOW).filter(|u| *u > now)
    }
}

/// 높이 `h`칸에서 막대의 (첫 줄, 길이): `n`줄 가운데 `top`부터 `h`줄이 보인다 (`n > h`). 막대가 맨 위·맨 아래에 닿는 것은 정말 끝일 때만
/// (남은 줄이 몇 줄뿐이어도 한 칸은 띄운다: 끝인지 막대로 알 수 있게)
fn thumb(h: usize, n: usize, top: usize) -> (usize, usize) {
    let max = n - h;
    let len = (h * h).div_ceil(n).clamp(1, h.saturating_sub(1).max(1));
    let room = h - len;
    let at = if top == 0 {
        0
    } else if top >= max {
        room
    } else {
        ((top * room + max / 2) / max).clamp(1.min(room), room.saturating_sub(1).max(1.min(room)))
    };
    (at, len)
}

/// 글 칸 `area`를 다 그린 뒤: 자취를 적고, 스크롤한 지 얼마 안 됐으면 막대를 겹친다 (사라질 때 다시 그리게 깨울 때도 정한다).
/// `what`은 그 window의 글(세션 id·canvas 경로), `rows`는 모든 화면 줄 수, `top`은 맨 위에 보이는 줄
pub fn draw(f: &mut Frame, area: Rect, s: &mut UiState, win: WinName, what: impl Hash, rows: usize, top: usize) {
    let h = area.height as usize;
    let max = rows.saturating_sub(h);
    let mut hash = DefaultHasher::new();
    what.hash(&mut hash);
    let now = Instant::now();
    let trail = &mut s.wins.view_mut(win).trail;
    trail.note(Seen { what: hash.finish(), size: (area.width, area.height), top, end: top >= max }, now);
    let Some(until) = trail.until(now) else { return };
    if !s.scrollbar || max == 0 || h == 0 || area.width < 2 {
        return;
    }
    s.anim_due = Some(s.anim_due.map_or(until, |d| d.min(until)));
    let (at, len) = thumb(h, rows, top);
    let x = area.x + area.width - 1;
    let buf = f.buffer_mut();
    for y in (area.y + at as u16)..(area.y + (at + len) as u16) {
        // 넓은 글자(한글 …)의 뒤 반이 이 칸이면 그 글자를 비운다: 앞 칸의 글자가 두 칸을 다 차지해 막대가 나가지 않는다
        if let Some(c) = buf.cell_mut(Position::new(x - 1, y)).filter(|c| c.symbol().width() > 1) {
            c.set_symbol(" ");
        }
        if let Some(c) = buf.cell_mut(Position::new(x, y)) {
            let bg = c.bg;
            c.reset();
            c.set_symbol(BAR).set_style(hl(Hl::ScrollBar)).set_bg(bg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::Action;
    use crate::model::Item;

    fn seen(what: u64, width: u16, top: usize, end: bool) -> Seen {
        Seen { what, size: (width, 20), top, end }
    }

    /// 스크롤만 센다: 처음 그리기, 새 글 따라가기, 다른 글, 다시 감기는 아니다
    #[test]
    fn only_scrolling_counts() {
        let t0 = Instant::now();
        let mut t = Trail::default();
        t.note(seen(1, 80, 90, true), t0);
        assert_eq!(t.until(t0), None, "처음 그리기");
        t.note(seen(1, 80, 95, true), t0);
        assert_eq!(t.until(t0), None, "맨 아래에서 새 글을 따라갔다");
        t.note(seen(1, 80, 95, false), t0);
        assert_eq!(t.until(t0), None, "그 자리를 지키는 동안 새 글이 늘었다");
        t.note(seen(1, 80, 92, false), t0);
        assert_eq!(t.until(t0), Some(t0 + SHOW), "위로 스크롤");
        let later = t0 + SHOW / 2;
        t.note(seen(1, 80, 92, false), later);
        assert_eq!(t.until(later), Some(t0 + SHOW), "그대로면 늘리지 않는다");
        assert_eq!(t.until(t0 + SHOW), None, "잠시 뒤 사라진다");
        t.note(seen(1, 80, 95, true), later);
        assert_eq!(t.until(later), Some(later + SHOW), "맨 아래로 스크롤");
        t.note(seen(2, 80, 3, false), later);
        assert_eq!(t.until(later), None, "다른 세션");
        t.note(seen(2, 80, 5, false), later);
        t.note(seen(2, 60, 9, false), later);
        assert_eq!(t.until(later), None, "폭이 바뀌어 다시 감았다");
        t.note(Seen { size: (60, 8), ..seen(2, 60, 14, false) }, later);
        assert_eq!(t.until(later), None, "window를 위아래로 나눴다");
        t.jumped();
        t.note(seen(2, 60, 40, false), later);
        assert_eq!(t.until(later), None, "보던 자리로 돌아갔다");
    }

    #[test]
    fn the_thumb_touches_the_ends_only_at_the_ends() {
        assert_eq!(thumb(10, 100, 0), (0, 1));
        assert_eq!(thumb(10, 100, 90), (9, 1));
        assert_eq!(thumb(10, 100, 1), (1, 1), "한 줄이라도 내려갔으면 맨 위가 아니다");
        assert_eq!(thumb(10, 100, 89), (8, 1));
        assert_eq!(thumb(10, 100, 45), (5, 1));
        assert_eq!(thumb(10, 20, 5), (3, 5));
        assert_eq!(thumb(10, 11, 0), (0, 9), "막대가 다 차지하지는 않는다");
        assert_eq!(thumb(10, 11, 1), (1, 9));
        assert_eq!((thumb(1, 9, 0), thumb(1, 9, 4), thumb(1, 9, 8)), ((0, 1), (0, 1), (0, 1)));
        assert_eq!((thumb(2, 9, 0), thumb(2, 9, 4), thumb(2, 9, 7)), ((0, 1), (1, 1), (1, 1)));
        for (h, n) in [(3, 4), (7, 50), (30, 31), (30, 10_000)] {
            for top in 0..=(n - h) {
                let (at, len) = thumb(h, n, top);
                assert!(len >= 1 && at + len <= h, "{h} {n} {top}: {at} {len}");
            }
        }
    }

    fn long() -> UiState {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut s = UiState::new("s".into(), "/".into(), None);
        // 줄마다 맨 오른쪽 칸까지 (한글은 두 칸: 넓은 글자의 뒤 반이 맨 오른쪽 칸)
        let text = (0..80).map(|i| format!("{i:02}{}", "가".repeat(18))).collect::<Vec<_>>().join("\n\n");
        s.transcript.items.push(Item::Agent { text, message_id: None, open: false });
        s.transcript.last_seq = 1;
        s
    }

    fn frame(s: &mut UiState) -> ratatui::buffer::Buffer {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 24)).unwrap();
        t.draw(|f| crate::view::draw(f, s)).unwrap();
        t.backend().buffer().clone()
    }

    /// 맨 오른쪽 칸에 막대가 있는 줄들
    fn bars(b: &ratatui::buffer::Buffer) -> Vec<u16> {
        (0..b.area.height).filter(|y| b.cell((39, *y)).is_some_and(|c| c.symbol() == BAR)).collect()
    }

    /// 위로 스크롤하면 맨 오른쪽 칸에 겹쳐 뜨고, 때가 지나면 글이 돌아온다. 글 폭은 그대로다
    #[test]
    fn it_overlays_while_scrolling_and_goes_away() {
        let mut s = long();
        let before = frame(&mut s);
        assert!(bars(&before).is_empty(), "켜자마자는 없다");
        assert!(s.anim_due.is_none());
        s.handle(Action::FocusNext);
        s.handle(Action::BlockFirst);
        let b = frame(&mut s);
        let shown = bars(&b);
        assert!(!shown.is_empty(), "맨 위로 갔다");
        let y = shown[0];
        assert_eq!(b.cell((38, y)).unwrap().symbol(), " ", "막대가 덮는 넓은 글자는 비운다");
        assert_eq!(b.cell((36, y)).unwrap().symbol(), "가", "그 앞 글은 그대로");
        assert!(s.anim_due.is_some_and(|d| d <= Instant::now() + SHOW), "사라질 때 다시 그린다");
        let trail = &mut s.wins.view_mut(WinName::TRANSCRIPT).trail;
        trail.moved = Some(Instant::now() - SHOW);
        let b = frame(&mut s);
        assert!(bars(&b).is_empty() && s.anim_due.is_none(), "잠시 뒤 사라진다");
        assert_eq!(b.cell((38, y)).unwrap().symbol(), "가", "덮었던 글이 돌아온다");
    }

    /// 새 글을 따라 내려가는 동안(턴이 도는 동안)에는 뜨지 않는다. 끄면 스크롤해도 뜨지 않고 깨우지도 않는다
    #[test]
    fn following_and_turned_off_show_nothing() {
        let mut s = long();
        frame(&mut s);
        for i in 0..5 {
            s.transcript.items.push(Item::Agent { text: format!("새 글 {i}"), message_id: None, open: false });
            s.transcript.last_seq += 1;
            assert!(bars(&frame(&mut s)).is_empty(), "새 글 따라가기");
        }
        s.scrollbar = false;
        s.handle(Action::FocusNext);
        s.handle(Action::BlockFirst);
        assert!(bars(&frame(&mut s)).is_empty() && s.anim_due.is_none(), "porchr.opt.scrollbar = false");
    }

    /// 다 보이는 짧은 대화에는 없다
    #[test]
    fn short_conversations_have_none() {
        let mut s = UiState::new("s".into(), "/".into(), None);
        s.transcript.items.push(Item::Agent { text: "짧다".into(), message_id: None, open: false });
        frame(&mut s);
        s.handle(Action::FocusNext);
        s.handle(Action::BlockFirst);
        assert!(bars(&frame(&mut s)).is_empty());
    }
}
