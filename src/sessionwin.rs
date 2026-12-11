//! session window마다의 보기 (porchr#51·#52).
//!
//! - window마다 buffer가 따로다: 한 탭의 session window는 서로 다른 세션을 보일 수도 있고(porchr#52) 같은 세션을 여럿이 보일 수도 있다
//!   (porchr#51). 세션의 대화 글(블록·접기·그림)은 세션마다 하나이고(다른 세션의 것은 held.rs), window마다 따로인 것은 **보기**다:
//!   스크롤(창 저장소의 맨 위 줄), 본문 버퍼(글자 커서·고르기), 고른 블록, 맨 아래 따라가기, 그림 상자 자리. 보기에는 그 세션이 적혀 있어
//!   window가 다른 세션을 보이게 되면 그 window의 보기만 새로 시작한다
//! - 그린 Markdown(`md_cache`)도 window마다다: 폭이 다른 두 window가 같은 캐시를 쓰면 그릴 때마다 모든 블록을 다시 그린다
//! - session window 가운데 **lead**(마지막으로 포커스가 있던 것, splits.rs `Tab::lead`)의 이름이 `transcript`다. 엔진 곳곳이 대화 창을
//!   `transcript` 하나로 다루므로 lead의 보기는 `UiState`의 칸들(`body`·`selected`·`body_follow` …)이 지금 상태로 갖고, 다른 session window
//!   (`transcript.<번호>`)의 보기는 여기 window 번호마다 둔다 (`UiState::session_views`)
//! - 포커스가 다른 session window로 가면 lead가 바뀌고 보기를 맞바꾼다 (`sync_lead`). 그 window가 다른 세션을 보이면 지금 세션도 바꿔
//!   끼운다 (held.rs `swap_current`). 그리기·바퀴는 그 window의 보기를 잠깐 지금 상태로 바꿔 끼워 대화 창 길 그대로 한다
//!   (`with_session_view`, 다른 세션이면 그 세션의 몫도: held.rs `with_session`)
//! - 지금 window(lead)에 다른 세션을 붙이면(`UiState::for_session`) lead의 보기만 새로 시작한다

use crate::body::Body;
use crate::keymap::WinName;
use std::collections::HashMap;
use crate::splits::session_name;
use crate::state::UiState;
use crate::wins::Win;

/// session window 하나의 보기 (lead가 아닌 window의 것)
#[derive(Debug, Clone)]
pub struct SessionView {
    /// 이 보기가 보이는 세션 (window가 다른 세션을 보이게 되면 버린다)
    session: String,
    body: Body,
    selected: usize,
    follow: bool,
    wheel_free: bool,
    block_pinned: bool,
    flow_boxes: Vec<crate::boxflow::Placed>,
    md_cache: std::collections::HashMap<usize, (usize, usize, Vec<crate::wrap::ScreenRow>)>,
}

impl SessionView {
    /// 새 세션의 대화 창과 같다: 맨 아래를 따라간다
    fn new(session: &str) -> Self {
        SessionView { session: session.to_string(), body: Body::default(), selected: 0, follow: true, wheel_free: false, block_pinned: false, flow_boxes: vec![], md_cache: Default::default() }
    }

    pub fn session(&self) -> &str {
        &self.session
    }
}

impl UiState {
    /// lead의 보기를 꺼낸다 (지금 상태 칸은 빈 것으로). 본문 버퍼는 canvas window가 `body`를 가진 동안에도 대화 창 것
    fn take_live(&mut self) -> (SessionView, Win) {
        let was = self.use_body(WinName::TRANSCRIPT);
        let v = SessionView {
            session: self.session_id.clone(),
            body: std::mem::take(&mut self.body),
            selected: self.selected,
            follow: self.body_follow,
            wheel_free: self.wheel_free,
            block_pinned: self.block_pinned,
            flow_boxes: std::mem::take(&mut self.flow_boxes),
            md_cache: std::mem::take(&mut self.md_cache),
        };
        self.use_body(was);
        (v, self.wins.take(WinName::TRANSCRIPT).unwrap_or_default())
    }

    /// 보기를 lead의 지금 상태로. 고른 블록은 지금 대화 글에 맞춘다 (그 사이 블록이 빠졌어도 넘지 않게, 되감기는 `views_cut`이 맞춘다):
    /// 지금 상태 자리에 그 보기의 세션 몫이 있을 때만 (`clamp`)
    fn put_live(&mut self, v: SessionView, w: Win, clamp: bool) {
        let was = self.use_body(WinName::TRANSCRIPT);
        self.body = v.body;
        self.selected = if clamp { v.selected.min(self.transcript.items.len().saturating_sub(1)) } else { v.selected };
        self.body_follow = v.follow;
        self.wheel_free = v.wheel_free;
        self.block_pinned = v.block_pinned;
        self.flow_boxes = v.flow_boxes;
        self.md_cache = v.md_cache;
        self.use_body(was);
        self.wins.put(WinName::TRANSCRIPT, w);
    }

    /// 탭의 lead가 바뀌었으면 보기를 맞바꾼다: 옛 lead의 보기는 그 window 번호로 두고(아직 대화 자리 window면), 새 lead의 보기를 지금
    /// 상태로. 새 lead에 둔 보기가 없으면 같은 세션이면 옛 lead의 것을 이어받고 (나눈 window처럼 같은 자리에서 시작한다, 옛 lead가 없어졌으면
    /// 그대로 넘긴다), 다른 세션이면 맨 아래부터. 새 lead가 다른 세션을 보이면 지금 세션도 그 세션으로 바꿔 끼운다 (porchr#52).
    /// 포커스를 옮기는 곳·키·마우스·그리기 앞에 부른다
    pub fn sync_lead(&mut self) {
        let Some(lead) = self.tab.lead() else { return };
        let old = self.lead_win;
        if lead == old {
            return;
        }
        let lead_session = self.tab.session_of(lead).unwrap_or_default().to_string();
        let old_alive = self.tabs.all(&self.tab).any(|t| t.win(old).is_some_and(|w| w.buf.convo()));
        let (live, live_win) = self.take_live();
        let saved_win = self.wins.take(session_name(lead));
        let (next, next_win) = match self.session_views.remove(&lead).filter(|v| v.session == lead_session) {
            Some(v) => (v, saved_win.unwrap_or(live_win)),
            None if live.session == lead_session => (live.clone(), live_win),
            None => {
                let mut w = saved_win.unwrap_or(live_win);
                w.view.top = 0;
                (SessionView::new(&lead_session), w)
            }
        };
        if old_alive {
            self.session_views.insert(old, live);
            self.wins.put(session_name(old), live_win);
        }
        // 다른 세션을 보이는 window: 그 세션의 몫을 바꿔 끼운 뒤에 그 window의 보기를 (고른 블록은 그 세션의 글에 맞춘다)
        if !lead_session.is_empty() && lead_session != self.session_id {
            self.swap_current(&lead_session);
        }
        self.put_live(next, next_win, true);
        self.lead_win = lead;
        // 이름이 바뀐 두 window: 지난 그림의 자리 목록·포커스 기록도 (마우스가 지난 그림으로 window를 찾는다)
        let (to_lead, to_old) = (session_name(lead), session_name(old));
        let swap = |n: &mut WinName| {
            if *n == WinName::TRANSCRIPT {
                *n = to_old;
            } else if *n == to_lead {
                *n = WinName::TRANSCRIPT;
            }
        };
        self.text_rects.iter_mut().for_each(|(n, _)| swap(n));
        self.mouse_wins.iter_mut().for_each(|(n, _)| swap(n));
        self.engine_sizes.iter_mut().for_each(|(n, _)| swap(n));
        self.wins.rename_hist(swap);
        self.forget_views();
    }

    /// session window `id`(lead가 아닌 것)의 보기로 `f`를 한다: 그 window의 보기를 잠깐 lead 자리에 바꿔 끼운다 (그리기·바퀴). `f` 안에서
    /// 이름 `transcript`의 창 저장소 자리·보이는 곳은 그 window의 것이다
    /// `f` 안의 지금 상태 세션 몫은 그 window의 세션이어야 한다 (다른 세션을 보이는 window는 held.rs `with_session` 안에서 부른다)
    pub fn with_session_view<R>(&mut self, id: u32, f: impl FnOnce(&mut UiState) -> R) -> R {
        let (live, live_win) = self.take_live();
        let session = self.session_id.clone();
        let v = self.session_views.remove(&id).filter(|v| v.session == session).unwrap_or_else(|| SessionView::new(&session));
        let w = self.wins.take(session_name(id)).unwrap_or(live_win);
        self.put_live(v, w, true);
        let r = f(self);
        let (v, w) = self.take_live();
        self.session_views.insert(id, v);
        self.wins.put(session_name(id), w);
        // lead의 보기는 제 세션의 것이라 지금 상태 자리의 글에 맞추지 않는다
        self.put_live(live, live_win, false);
        r
    }

    /// 대화 자리 window가 아니게 된 window의 보기를 버린다 (닫힘, canvas를 보임, 닫은 탭), 다른 세션을 보이게 된 window의 보기도 (porchr#52)
    pub fn forget_views(&mut self) {
        let alive: HashMap<u32, String> = self.tabs.all(&self.tab).flat_map(|t| t.convo_wins().into_iter().map(move |id| (id, t.session_of(id).unwrap_or_default().to_string()))).collect();
        self.session_views.retain(|id, v| alive.get(id) == Some(&v.session));
    }

    /// 그린 Markdown을 모든 session window에서 버린다 (테마·이름표가 바뀌었다)
    pub fn md_cache_clear(&mut self) {
        self.md_cache.clear();
        self.session_views.values_mut().for_each(|v| v.md_cache.clear());
    }

    /// 되감기로 대화 창 블록이 빠졌다 (`gone`: 옛 번호, 오름차순): 이 세션을 보이는 lead가 아닌 session window의 보기도 남은 블록의 새 번호로 (rewind.rs
    /// `blocks_cut`과 같다)
    pub fn views_cut(&mut self, gone: &[usize]) {
        let Some(&first) = gone.first() else { return };
        let moved = |i: usize| match gone.binary_search(&i) {
            Ok(_) => None,
            Err(k) => Some(i - k),
        };
        let n = self.transcript.items.len();
        let session = self.session_id.clone();
        for v in self.session_views.values_mut().filter(|v| v.session == session) {
            v.selected = moved(v.selected).or_else(|| (0..v.selected).rev().find_map(moved)).unwrap_or(0).min(n.saturating_sub(1));
            v.md_cache.retain(|i, _| *i < first);
            v.body.items_cut(gone);
        }
    }

    /// 이름이 `transcript.<번호>`인 window가 지금 lead면 `transcript` (포커스를 옮긴 뒤 지난 이름을 고친다)
    pub fn alias(&self, w: WinName) -> WinName {
        match crate::splits::session_id(w) {
            Some(id) if self.tab.lead() == Some(id) => WinName::TRANSCRIPT,
            _ => w,
        }
    }
}

/// 세션을 바꾼 뒤 포커스를 둘 창 (부른 쪽이 정한 것): 블록 단위 대화 창(글자 커서 없는 조작)이면 session window 대신 입력창. 새 세션 상태의
/// 대화 창에 포커스를 두면 지난 이벤트가 그 뒤에 와서 고른 블록이 첫 블록에 머문다 (lead가 아닌 session window `transcript.<번호>`도)
pub fn attach_focus(f: Option<WinName>, char_cursor: bool) -> Option<WinName> {
    match f {
        Some(w) if !char_cursor && (w == WinName::TRANSCRIPT || crate::splits::session_id(w).is_some()) => Some(WinName::INPUT),
        f => f,
    }
}

#[cfg(test)]
mod tests {
    use crate::edit::Motion;
    use crate::keymap::{Action, WinName};
    use crate::splits::session_name;
    use crate::state::UiState;
    use crate::view::screen;
    use crate::view::tests::push;
    use porchr_proto::{ContentChunk, EventBody};

    /// 대화 창보다 긴 세션: 에이전트 글 "답 01" ~ "답 40" (문단마다 한 줄)
    fn long() -> UiState {
        let mut s = UiState::new("s1".into(), "/".into(), None);
        s.ask_settle = std::time::Duration::ZERO;
        let text: String = (1..=40).map(|i| format!("답 {i:02}\n\n")).collect();
        push(&mut s, EventBody::AgentMessageChunk(ContentChunk::text(&text, Some("m1".into()))));
        s
    }

    #[test]
    fn block_controls_land_in_the_input_after_a_switch() {
        assert_eq!(super::attach_focus(Some(session_name(3)), false), Some(WinName::INPUT));
        assert_eq!(super::attach_focus(Some(WinName::TRANSCRIPT), false), Some(WinName::INPUT));
        assert_eq!(super::attach_focus(Some(session_name(3)), true), Some(session_name(3)));
        assert_eq!(super::attach_focus(Some(crate::splits::canvas_name(3)), false), Some(crate::splits::canvas_name(3)));
        assert_eq!(super::attach_focus(None, false), None);
    }

    /// 나눈 두 window(왼쪽·오른쪽)의 화면 글
    fn halves(scr: &str) -> (String, String) {
        let (mut l, mut r) = (String::new(), String::new());
        for line in scr.lines() {
            let mut it = line.splitn(2, '│');
            l.push_str(it.next().unwrap_or(""));
            l.push('\n');
            r.push_str(it.next().unwrap_or(""));
            r.push('\n');
        }
        (l, r)
    }

    #[test]
    fn split_session_windows_keep_their_own_scroll_and_cursor() {
        let mut s = long();
        s.vi_normal = true;
        s.set_focus(WinName::TRANSCRIPT);
        let scr = screen(&mut s, 80, 20);
        assert!(scr.contains("답 40") && !scr.contains("답 01"), "{scr}");
        // 나누면 새 window(오른쪽)도 그 세션, 같은 자리에서 시작한다. 포커스는 새 window (lead: `transcript`)
        assert!(s.handle(Action::WindowVsplit).is_none());
        assert!(s.component_calls.is_empty(), "canvas 고르기 창을 띄우지 않는다");
        assert_eq!((s.focus, s.tab.lead()), (WinName::TRANSCRIPT, Some(2)));
        let (l, r) = halves(&screen(&mut s, 80, 20));
        assert!(l.contains("답 40") && r.contains("답 40"), "{l}\n{r}");
        // 포커스 window만 맨 위로 (window마다 스크롤·글자 커서)
        s.handle(Action::Motion(Motion::FirstLine));
        let (l, r) = halves(&screen(&mut s, 80, 20));
        assert!(r.contains("답 01") && !l.contains("답 01"), "오른쪽만 맨 위\n{l}\n{r}");
        assert!(l.contains("답 40"), "왼쪽은 맨 아래 그대로\n{l}");
        let right_cursor = s.body.cursor();
        // 왼쪽 window로: 그 window가 lead, 그 window의 커서 그대로 (맨 아래)
        s.set_focus(session_name(1));
        assert_eq!((s.focus, s.tab.lead()), (WinName::TRANSCRIPT, Some(1)));
        assert_eq!(s.tab.name_of(2), Some(session_name(2)));
        assert!(s.body.cursor() > right_cursor, "왼쪽 window의 커서 (맨 아래)");
        let (l, r) = halves(&screen(&mut s, 80, 20));
        assert!(r.contains("답 01") && l.contains("답 40"), "자리는 window마다 그대로\n{l}\n{r}");
        // 오른쪽으로 돌아오면 그 window의 커서 그대로
        s.handle(Action::WindowNext);
        assert_eq!(s.tab.lead(), Some(2));
        assert_eq!(s.body.cursor(), right_cursor);
        // 새 글: 맨 아래를 보던 window(왼쪽)는 따라가고, 맨 위를 보던 window는 그 자리
        push(&mut s, EventBody::AgentMessageChunk(ContentChunk::text("새로 온 글", Some("m2".into()))));
        let (l, r) = halves(&screen(&mut s, 80, 20));
        assert!(l.contains("새로 온 글"), "맨 아래를 보던 window는 새 글을 따라간다\n{l}");
        assert!(r.contains("답 01") && !r.contains("새로 온 글"), "{r}");
    }

    /// 화면에서 `text`가 든 칸 (왼쪽 window에서만 찾는다: `left`)
    fn cell_of(scr: &str, text: &str, left: bool) -> (u16, u16) {
        use unicode_width::UnicodeWidthStr;
        for (y, line) in scr.lines().enumerate() {
            let (l, r) = line.split_once('│').unwrap_or((line, ""));
            let (part, base) = if left { (l, 0) } else { (r, l.width() + 1) };
            if let Some(i) = part.find(text) {
                return ((base + part[..i].width()) as u16, y as u16);
            }
        }
        panic!("{text} 없음\n{scr}");
    }

    #[test]
    fn mouse_on_another_session_window_moves_there() {
        use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let mut s = long();
        s.vi_normal = true;
        s.set_focus(WinName::TRANSCRIPT);
        screen(&mut s, 80, 20);
        s.handle(Action::WindowVsplit);
        s.handle(Action::Motion(Motion::FirstLine));
        let scr = screen(&mut s, 80, 20);
        // 왼쪽 window(lead가 아니다)의 "답 39"를 누르면 그 window가 lead가 되고 커서가 그 자리
        let (x, y) = cell_of(&scr, "답 39", true);
        let now = std::time::Instant::now();
        let ev = |kind| MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::NONE };
        crate::mouse::handle(&mut s, None, &ev(MouseEventKind::Down(MouseButton::Left)), now);
        crate::mouse::handle(&mut s, None, &ev(MouseEventKind::Up(MouseButton::Left)), now);
        assert_eq!((s.focus, s.tab.lead()), (WinName::TRANSCRIPT, Some(1)));
        let r = &s.body.rows[s.body.row_of(s.body.cursor())];
        assert!(s.body.text()[r.start..r.end].contains("답 39"), "누른 줄에 커서");
        // 오른쪽 window에서 굴리면 그 window가 lead, 그 window의 자리에서 넘긴다
        let scr = screen(&mut s, 80, 20);
        let (x, y) = cell_of(&scr, "답 01", false);
        let wheel = MouseEvent { kind: MouseEventKind::ScrollDown, column: x, row: y, modifiers: KeyModifiers::NONE };
        crate::mouse::handle(&mut s, None, &wheel, now);
        assert_eq!(s.tab.lead(), Some(2));
        assert!(s.wins.view(WinName::TRANSCRIPT).top > 0, "오른쪽 window가 넘어간다");
        let (l, _) = halves(&screen(&mut s, 80, 20));
        assert!(l.contains("답 39"), "왼쪽은 그대로\n{l}");
    }

    /// 지금 window(마지막 포커스)에 닿는 나눔 줄만 입력창 테두리 색 (`WinBorder`), 나머지는 `WinBorderNC`. 포커스가 입력창에 가도 그대로.
    /// 줄이 만나는 칸은 이음새
    #[test]
    fn split_lines_touching_the_current_window_are_lit() {
        use crate::theme::{hl, Hl};
        let mut s = long();
        s.set_focus(WinName::TRANSCRIPT);
        s.handle(Action::WindowVsplit);
        s.handle(Action::WindowSplit);
        // [1 | 2 / 3], 포커스는 3 (오른쪽 아래)
        assert_eq!(s.tab.order(), vec![1, 2, 3]);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        term.draw(|f| crate::view::draw(f, &mut s)).unwrap();
        let (r2, r3) = (s.wins.rect(session_name(2)).unwrap(), s.wins.rect(WinName::TRANSCRIPT).unwrap());
        let buf = term.backend().buffer().clone();
        let fg = |x: u16, y: u16| buf[(x, y)].fg;
        let (lit, dim) = (hl(Hl::WinBorder).fg.unwrap(), hl(Hl::WinBorderNC).fg.unwrap());
        assert_ne!(lit, dim);
        let vx = r3.x - 1;
        assert_eq!(buf[(vx, r3.y)].symbol(), "│");
        assert_eq!(fg(vx, r3.y), lit, "3 옆 세로 줄");
        assert_eq!(fg(vx, r2.y), dim, "2 옆 세로 줄은 흐리게");
        let hy = r3.y - 1;
        assert_eq!(buf[(r3.x, hy)].symbol(), "─");
        assert_eq!(fg(r3.x + 1, hy), lit, "3 위 가로 줄");
        assert_eq!(buf[(vx, hy)].symbol(), "├", "세로 줄과 가로 줄이 만나는 칸");
        assert_eq!(fg(vx, hy), lit, "지금 window 모서리의 이음새도 칠한다");
        // 입력창에 있어도 지금 window(3, 입력창이 보내는 곳)에 닿는 줄은 그대로
        s.set_focus(WinName::INPUT);
        term.draw(|f| crate::view::draw(f, &mut s)).unwrap();
        let buf = term.backend().buffer().clone();
        assert_eq!(buf[(vx, r3.y)].fg, lit);
        assert_eq!(buf[(r3.x + 1, hy)].fg, lit);
        assert_eq!(buf[(vx, r2.y)].fg, dim);
        // 왼쪽(1)으로 갔다가 입력창에 가면 1 옆 줄이
        s.set_focus(session_name(1));
        s.set_focus(WinName::INPUT);
        term.draw(|f| crate::view::draw(f, &mut s)).unwrap();
        let buf = term.backend().buffer().clone();
        assert_eq!((buf[(vx, r2.y)].fg, buf[(vx, r3.y)].fg), (lit, lit), "1 옆 세로 줄은 위아래 모두");
        assert_eq!(buf[(r3.x + 1, hy)].fg, dim);
        // 오른쪽 위(2)면 2 아래 가로 줄과 그 모서리 이음새, 3 옆 세로 줄은 흐리게
        s.set_focus(session_name(2));
        term.draw(|f| crate::view::draw(f, &mut s)).unwrap();
        let buf = term.backend().buffer().clone();
        assert_eq!((buf[(vx, r2.y)].fg, buf[(vx, hy)].fg, buf[(r3.x + 1, hy)].fg, buf[(vx, r3.y + 1)].fg), (lit, lit, lit, dim));
    }

    /// 세로 나눔 줄은 대화 칸 위 여백을 지나 올라가고, 바로 위가 가로 줄(buffer 줄 구분선)이면 `┬`로 잇는다. 네 칸 나눔의 가운데는 `┼`
    #[test]
    fn split_lines_join_up_through_the_padding_and_cross() {
        let mut s = long();
        s.set_focus(WinName::TRANSCRIPT);
        s.handle(Action::WindowVsplit);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        term.draw(|f| crate::view::draw(f, &mut s)).unwrap();
        let r = s.wins.rect(WinName::TRANSCRIPT).unwrap();
        let vx = r.x - 1;
        assert!(s.transcript_pad_top > 0 && r.y > 0, "대화 칸 위 여백이 있다: {r:?}");
        let buf = term.backend().buffer().clone();
        assert_eq!(buf[(vx, r.y - 1)].symbol(), "│", "여백 줄도 세로 줄");
        // 바로 위에 가로 줄이 있으면 잇는다: buffer 줄 구분선(buffer 사이 │ 아래 ┴)을 그려 둔 칸에 나눔 줄을 바로 그린다
        let mut seps = vec![];
        let area = ratatui::layout::Rect::new(0, 0, 20, 8);
        let slot = ratatui::layout::Rect::new(0, 3, 20, 5);
        seps.push(crate::splits::Sep { rect: ratatui::layout::Rect::new(9, 3, 1, 5), vertical: true });
        seps.push(crate::splits::Sep { rect: ratatui::layout::Rect::new(0, 5, 9, 1), vertical: false });
        seps.push(crate::splits::Sep { rect: ratatui::layout::Rect::new(10, 5, 10, 1), vertical: false });
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(area.width, area.height)).unwrap();
        t.draw(|f| {
            for x in 0..20 {
                f.buffer_mut()[(x, 1)].set_symbol(if x == 9 { "┴" } else { "─" });
            }
            crate::view::draw_seps(f, &seps, None, slot, 1, &[]);
        })
        .unwrap();
        let b = t.backend().buffer().clone();
        let col: String = (0..8).map(|y| b[(9u16, y)].symbol().to_string()).collect();
        assert_eq!(col, " ┼│││┼││", "구분선의 ┴ 아래로 이어 ┼, 여백 한 줄, 네 칸 가운데 ┼");
        assert_eq!(b[(9u16, 0)].symbol(), " ");
    }

    /// 지금 window 안쪽 가장자리 그림자: 세로 줄 옆 두 칸(`WinShadow`·`WinShadowFar`), 가로 줄 옆 한 줄(`WinShadowFar`). 바탕만 바꾸고 제 바탕이
    /// 있는 칸은 둔다.
    /// 테마에 그림자 바탕이 없으면 칠하지 않는다
    #[test]
    fn the_current_window_has_an_inner_shadow_along_split_lines() {
        use ratatui::style::Color;
        let mut s = long();
        s.set_focus(WinName::TRANSCRIPT);
        s.handle(Action::WindowVsplit);
        s.handle(Action::WindowSplit);
        // [1 | 2 / 3], 지금 window는 3 (오른쪽 아래): 왼쪽·위에 나눔 줄
        let draw = |s: &mut UiState| {
            let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
            term.draw(|f| crate::view::draw(f, s)).unwrap();
            term.backend().buffer().clone()
        };
        let buf = draw(&mut s);
        let r3 = s.wins.rect(WinName::TRANSCRIPT).unwrap();
        assert_eq!(buf[(r3.x, r3.y + 2)].bg, Color::Reset, "엔진 기본 테마는 칠하지 않는다");
        let (near, far) = (Color::Rgb(1, 2, 3), Color::Rgb(4, 5, 6));
        let (theme, _) = crate::theme::Theme::parse("t", "[hl]\nWinShadow = { bg = \"#010203\" }\nWinShadowFar = { bg = \"#040506\" }\n").unwrap();
        crate::theme::set_current(std::sync::Arc::new(theme));
        s.set_focus(WinName::INPUT);
        let buf = draw(&mut s);
        let (x, y) = (r3.x, r3.y + r3.height / 2);
        assert_eq!((buf[(x, y)].bg, buf[(x + 1, y)].bg, buf[(x + 2, y)].bg), (near, far, Color::Reset), "세로 줄 옆 두 칸");
        let mid = r3.x + r3.width / 2;
        assert_eq!((buf[(mid, r3.y)].bg, buf[(mid, r3.y + 1)].bg), (far, Color::Reset), "가로 줄 옆 한 줄 (옅은 쪽)");
        assert_eq!(buf[(r3.x, r3.y)].bg, near, "모서리는 짙은 쪽");
        assert_eq!(buf[(r3.x + r3.width - 1, y)].bg, Color::Reset, "화면 가장자리 쪽은 칠하지 않는다");
        let r1 = s.wins.rect(session_name(1)).unwrap();
        assert_eq!(buf[(r1.x + r1.width - 1, y)].bg, Color::Reset, "다른 window는 칠하지 않는다");
        // 그림 칸은 칠하지 않는다 (다 그린 뒤 그림 칸을 맞대 보므로)
        let seps = vec![crate::splits::Sep { rect: ratatui::layout::Rect::new(4, 0, 1, 4), vertical: true }];
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(10, 4)).unwrap();
        t.draw(|f| crate::view::shade_window(f, ratatui::layout::Rect::new(5, 0, 5, 4), &seps, &[(5u16, 1u16)].into_iter().collect())).unwrap();
        let b = t.backend().buffer().clone();
        assert_eq!((b[(5u16, 0u16)].bg, b[(5u16, 1u16)].bg, b[(6u16, 1u16)].bg), (near, Color::Reset, far));
        // window가 하나면 그림자도 없다
        s.handle(Action::WindowOnly);
        let buf = draw(&mut s);
        let r = s.wins.rect(WinName::TRANSCRIPT).unwrap();
        assert!((r.y..r.y + r.height).all(|y| buf[(r.x, y)].bg == Color::Reset));
    }

    /// 그린 Markdown은 window마다 (폭이 다른 두 window가 서로의 캐시를 버리지 않게), 되감기는 모든 window의 보기를 맞춘다
    #[test]
    fn markdown_cache_and_rewind_are_per_window() {
        let mut s = long();
        push(&mut s, EventBody::AgentMessageChunk(ContentChunk::text("둘째 블록", Some("m2".into()))));
        push(&mut s, EventBody::AgentMessageChunk(ContentChunk::text("셋째 블록", Some("m3".into()))));
        s.set_focus(WinName::TRANSCRIPT);
        s.handle(Action::WindowVsplit);
        screen(&mut s, 81, 20);
        s.handle(Action::WindowWider);
        screen(&mut s, 81, 20);
        let w_lead = s.md_cache.values().next().map(|(_, w, _)| *w).unwrap();
        let w_other = s.session_views[&1].md_cache.values().next().map(|(_, w, _)| *w).unwrap();
        assert_ne!(w_lead, w_other, "두 window의 폭이 다르다");
        screen(&mut s, 81, 20);
        assert!(s.md_cache.values().all(|(_, w, _)| *w == w_lead), "lead의 캐시는 lead 폭 그대로");
        assert!(s.session_views[&1].md_cache.values().all(|(_, w, _)| *w == w_other));
        // 테마가 바뀌면 모든 window의 캐시를 버린다
        s.md_cache_clear();
        assert!(s.md_cache.is_empty() && s.session_views[&1].md_cache.is_empty());
        // 되감기로 블록이 빠지면 다른 window의 고른 블록도 남은 블록의 새 번호로
        s.session_views.get_mut(&1).unwrap().selected = 2;
        s.transcript.items.remove(1);
        s.views_cut(&[1]);
        assert_eq!(s.session_views[&1].selected, 1);
    }

    /// Ctrl+h/l·Tab 차례로 session window 사이를 오간다 (그 window가 lead)
    #[test]
    fn window_keys_move_between_session_windows() {
        let mut s = long();
        s.set_focus(WinName::TRANSCRIPT);
        s.handle(Action::WindowVsplit);
        screen(&mut s, 80, 20);
        assert_eq!(s.tab.lead(), Some(2));
        s.handle(Action::WindowLeft);
        assert_eq!((s.focus, s.tab.lead()), (WinName::TRANSCRIPT, Some(1)));
        s.handle(Action::WindowRight);
        assert_eq!((s.focus, s.tab.lead()), (WinName::TRANSCRIPT, Some(2)));
        let order = s.focus_order();
        assert!(order.contains(&session_name(1)) && order.contains(&WinName::TRANSCRIPT), "{order:?}");
        s.set_focus(WinName::INPUT);
        s.handle(Action::FocusNext);
        s.handle(Action::FocusNext);
        assert_eq!(s.focus, WinName::TRANSCRIPT);
    }

    #[test]
    fn closing_and_switching_keep_one_view_per_window() {
        let mut s = long();
        s.vi_normal = true;
        s.set_focus(WinName::TRANSCRIPT);
        screen(&mut s, 80, 20);
        s.handle(Action::WindowSplit);
        assert_eq!(s.tab.lead(), Some(2));
        screen(&mut s, 80, 20);
        assert!(s.session_views.contains_key(&1), "lead가 아닌 window의 보기");
        // lead를 닫으면 남은 window가 lead (그 window의 보기를 지금 상태로)
        s.handle(Action::WindowClose);
        assert_eq!((s.tab.lead(), s.focus), (Some(1), WinName::TRANSCRIPT));
        screen(&mut s, 80, 20);
        assert!(s.session_views.is_empty(), "닫은 window의 보기는 버린다");
        let scr = screen(&mut s, 80, 20);
        assert!(scr.contains("답 40"), "{scr}");
        // 지금 window에 다른 세션을 붙이면 그 window의 보기만 새로 시작하고, 다른 window는 앞 세션을 그 보기 그대로 (porchr#52)
        s.handle(Action::WindowVsplit);
        screen(&mut s, 80, 20);
        let info = crate::sessions::tests::info("s2", porchr_proto::SessionState::Idle, 1, 1);
        s.tab.show_session("s2");
        let mut t = s.for_session(&info);
        // app.rs가 하는 일: 앞 세션은 다른 window가 보여 그 상태를 든다
        t.held.insert("s1".into(), Box::new(s));
        assert_eq!(t.session_views.keys().copied().collect::<Vec<_>>(), vec![1], "앞 세션을 보이는 window의 보기는 그대로");
        assert_eq!(t.lead_win, 3, "나눈 새 window (window 번호는 다시 쓰지 않는다)");
        let scr = screen(&mut t, 80, 20);
        let (l, r) = halves(&scr);
        assert!(l.contains("답 40") && !r.contains("답 40"), "왼쪽은 앞 세션, 오른쪽은 새 세션의 대화 (빈 대화)\n{scr}");
        // porchr.tabs(): window 이름과 종류·세션
        let tabs = crate::bufwin::tabs_json(&t);
        let wins = tabs[0]["windows"].as_array().unwrap();
        let names: Vec<&str> = wins.iter().map(|w| w["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["transcript.1", "transcript"]);
        assert!(wins.iter().all(|w| w["kind"] == "session"));
        assert_eq!((wins[0]["session"].as_str(), wins[1]["session"].as_str()), (Some("s1"), Some("s2")));
    }
}
