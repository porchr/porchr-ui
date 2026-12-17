//! 마우스: 누르기·끌기·떼기·바퀴를 창마다 다룬다 (nvim `mouse=a`와 같은 길, porchr-ui#11).
//!
//! - 누르기(단추 무엇이든)는 마우스 밑 창(맨 위 창부터)으로 포커스를 옮긴다. 플러그인의 Lua 창은 플러그인 호스트가 받는다
//!   (조각의 `click`, 창의 `on_click(ev)`: 단추·누른 수, 그 창에서 누른 왼쪽 단추의 끌기·떼기)
//! - 엔진 창(대화 창·입력창)의 왼쪽 단추: 한 번은 그 글자로 커서 (블록 단위 대화 창은 그 블록), 두 번은 낱말, 세 번은 줄을 고른다.
//!   끌면 누른 글자부터 고른다. 누른 창 안에서만: 창 밖으로 끌면 가장자리에서 멈추고, 위·아래 밖이면 그쪽으로 넘기며 고르기를 늘린다.
//!   마우스를 창 밖에 멈춰 두어도 놓을 때까지 `SCROLL_EVERY`마다 넘긴다 (터미널은 마우스가 움직일 때만 알린다: 엔진의 타이머로,
//!   `deadline`·`autoscroll`). 창에서 멀수록 한 번에 많이 (`scroll_step`). 넘길 것이 없으면 타이머를 멈춘다
//!   조작 플러그인이 그 종류의 visual 모드를 정의했으면(nvim 조작) 그 모드로 남고 `y`로 복사한다. 아니면(모드 없는 조작) 놓을 때
//!   클립보드로 복사하고 알린다 (고른 채 남길 자리가 없다). 엔진이 쓰지 않는 단추(오른쪽·가운데)는 그 창의 `on_click(ev)`에
//! - 바퀴는 마우스 밑 창으로 포커스를 옮기고 `porchr.opt.mousescroll`줄(기본 3) 넘긴다. 가로 바퀴는 버린다. 포커스를 받지 않는 창
//!   (머리줄·알림 창 등) 위에서는 아무것도 하지 않는다
//! - 누르거나 굴리면 누르는 중인 키(which-key 창)를 버리고 고르기(visual)를 끝낸다. 글을 받는 모드(INSERT)에서 입력창이 아닌 창으로 가면
//!   normal 모드로 (그 조작에 normal 모드가 있으면). 떠 있는 고르기·목록 창은 포커스가 나가면 그 플러그인이 닫는다 (Esc와 같다)
//! - 여러 번 누르기: 같은 칸을 같은 단추로 0.5초 안에 (nvim `mousetime`). 넷째는 다시 한 번
//! - 링크 칸(대화 창 링크, 플러그인 창 조각의 `link`: OSC 8을 싣는 칸과 같다)을 끌지 않고 한 번 누르면 두 번 누르기 시간이 지난 뒤
//!   그 주소를 연다 (porchr#37, 어느 클릭을 여나는 linkopen.rs). 같은 칸을 이어 누르면(두 번 누르기) 열지 않고 (같은 링크의 옆 칸도:
//!   손이 흔들린 두 번 누르기), 다른 누르기면 바로 연다. 플러그인 창은 조각에 `click`이 있으면 `click`만. 누른 칸의 커서 놓기·블록
//!   고르기는 그대로 같이 한다

use crate::edit::{Register, TextObj, VisualKind};
use crate::hyperlink::LinkKey;
use crate::plugin::PluginHost;
use crate::state::{Effect, UiState};
use crate::wins::WinName;
use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 여러 번 누르기로 치는 사이 (nvim `mousetime` 기본 500ms)
pub const MULTI_CLICK: Duration = Duration::from_millis(500);

/// 끌어 고르는 중 창 위·아래 밖에 둔 동안 넘기는 사이
pub const SCROLL_EVERY: Duration = Duration::from_millis(80);

/// 창 위·아래 밖 `dist`칸에서 한 번에 넘기는 줄 수 (멀수록 빠르게: 1칸이면 1줄, 4칸부터 4줄)
fn scroll_step(dist: u16) -> usize {
    (dist as usize).clamp(1, 4)
}

/// 플러그인에 넘기는 마우스 이벤트 (`ev.button`·`ev.kind`·`ev.clicks`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseEv {
    /// `"left"` | `"right"` | `"middle"`
    pub button: &'static str,
    /// `"press"` | `"drag"` | `"release"`
    pub kind: &'static str,
    /// 여러 번 누르기의 몇째 (1~3). 끌기·떼기는 그 누르기의 수
    pub clicks: u8,
    /// 바퀴(`kind = "wheel"`, `button = "up" | "down"`)가 넘기는 줄 수 (`porchr.opt.mousescroll`)
    pub lines: usize,
}

impl MouseEv {
    #[cfg(test)]
    pub const LEFT_PRESS: MouseEv = MouseEv { button: "left", kind: "press", clicks: 1, lines: 0 };
}

/// 누르기·끌기 상태
#[derive(Debug, Default, Clone)]
pub struct Mouse {
    /// 마지막 누르기: 때, 칸, 단추, 누른 수
    last: Option<(Instant, (u16, u16), MouseButton, u8)>,
    /// 왼쪽 단추를 누른 채다
    drag: Option<Drag>,
    /// 대화 창 그림 줄을 한 번 눌러 그림 갤러리를 연 칸: 그 칸의 이어진 둘째·셋째 누르기(두 번 누르기)는 버린다 (그 누르기가 갤러리
    /// 밖에 떨어지면 포커스가 나가 바로 닫히고 낱말을 고르지 않게)
    opened: Option<(u16, u16)>,
    /// 링크 칸을 한 번 누르고 뗐다: 열 링크와 열 때 (누른 때 + 두 번 누르기 시간)
    link: Option<(Arc<LinkKey>, Instant)>,
}

impl Mouse {
    /// 세션을 바꿀 때 새 세션 화면으로 넘길 것 (state.rs `for_session`): 기다리던 링크는 그대로 연다
    pub fn carry(&mut self) -> Mouse {
        Mouse { link: self.link.take(), ..Mouse::default() }
    }

    /// 다음에 깨어날 때 (App::deadline): 끌어 고르는 중 창 위·아래 밖에 멈춘 동안 다음에 넘길 때(`autoscroll`), 누른 링크를 열 때(`open_link`)
    pub fn deadline(&self) -> Option<Instant> {
        [self.drag.as_ref().and_then(|d| d.scroll_due), self.link.as_ref().map(|l| l.1)].into_iter().flatten().min()
    }
}

/// 한 번 누른 링크를 열 때가 됐으면 연다 (App::on_deadline)
pub fn open_link(st: &mut UiState, now: Instant) -> Option<Effect> {
    if st.mouse.link.as_ref().is_none_or(|l| now < l.1) {
        return None;
    }
    st.mouse.link.take().map(|l| Effect::Open(l.0.url.clone()))
}

#[derive(Debug, Clone)]
struct Drag {
    win: WinName,
    /// 마지막으로 끈 칸 (누른 칸부터) (같은 칸이면 다시 하지 않는다)
    last: (u16, u16),
    ev: MouseEv,
    /// 플러그인의 Lua 창인가 (아니면 엔진 창)
    lua: bool,
    /// 엔진 창: 고르기 시작 자리 (누른 글자, 두 번이면 그 낱말 처음. [`pin`]: 대화 창은 블록과 블록 안 위치)
    anchor: Option<(usize, usize)>,
    /// 두 번 누른 낱말 `[s, e)` (끌면 낱말을 넘어 늘린다, [`pin`])
    word: Option<((usize, usize), (usize, usize))>,
    /// 고르는 중인가와, 고르기를 조작 플러그인의 visual 모드가 맡았나 (아니면 놓을 때 복사)
    selecting: Option<bool>,
    /// 마지막 칸이 엔진 창 위·아래 밖이면 다음에 넘길 때 (놓거나 창 안으로 오면 None)
    scroll_due: Option<Instant>,
    /// 누른 칸에서 끌어 옮겼다 (끌지 않은 한 번 누르기만 대화 창 그림 줄·링크를 연다)
    moved: bool,
    /// 누른 칸이 링크 칸이면 그 링크 (마지막 프레임의 칸, 플러그인 창은 조각에 `click`이 없을 때만)
    link: Option<Arc<LinkKey>>,
    /// 누를 때 실린 Shift·Alt·Ctrl (링크 칸의 어느 클릭을 여나, linkopen.rs)
    mods: KeyModifiers,
}

/// 마우스 이벤트 하나 (App::handle_mouse가 처음 실행 창·확인 창·찾기 줄이 없을 때 부른다)
pub fn handle(st: &mut UiState, plugin: Option<&mut PluginHost>, ev: &MouseEvent, now: Instant) -> Vec<Effect> {
    let (x, y) = (ev.column, ev.row);
    match ev.kind {
        MouseEventKind::Down(b) => press(st, plugin, b, x, y, ev.modifiers, now),
        MouseEventKind::Drag(MouseButton::Left) => drag(st, plugin, x, y, now),
        MouseEventKind::Up(MouseButton::Left) => release(st, plugin, x, y, now),
        MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => wheel(st, plugin, ev.kind == MouseEventKind::ScrollDown, x, y),
        // 가로 바퀴, 움직이기, 다른 단추의 끌기·떼기는 버린다
        _ => vec![],
    }
}

/// 마우스 밑 창 (맨 위 창부터)
fn win_at(st: &UiState, x: u16, y: u16) -> Option<WinName> {
    let at = ratatui::layout::Position::new(x, y);
    st.mouse_wins.iter().rev().find(|(_, r)| r.contains(at)).map(|(n, _)| *n)
}

/// 플러그인의 Lua 창인가 (엔진의 최소판 답 고르기는 엔진이 받는다: 그 밑에 맡지 않은 플러그인 답 창이 있어도)
fn is_lua(st: &UiState, win: WinName) -> bool {
    !win.is_builtin() && !(win == WinName::PERMISSION && st.ask_minimal_keys())
}

/// 그 창이 포커스를 받나
fn focusable(st: &UiState, win: WinName, lua: bool) -> bool {
    if lua {
        st.panels.borrow().focus_ok(win)
    } else {
        win.focusable() && st.usable(win) == win
    }
}

fn button_name(b: MouseButton) -> &'static str {
    match b {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
        MouseButton::Middle => "middle",
    }
}

/// 엔진 창의 글 칸 (마지막으로 그린 자리)
fn text_rect(st: &UiState, win: WinName) -> Option<Rect> {
    st.text_rects.iter().find(|(n, _)| *n == win).map(|(_, r)| *r)
}

/// 칸을 글 칸 안으로 (끌어 창 밖으로 나가면 가장자리)
fn clamp_in(r: Rect, x: u16, y: u16) -> (u16, u16) {
    (x.clamp(r.x, r.x + r.width.saturating_sub(1)), y.clamp(r.y, r.y + r.height.saturating_sub(1)))
}

/// 엔진 창의 글 칸 안 칸 → 그 창 글의 화면 줄(맨 위부터, 0부터)과 글 칸 안 열
fn screen_cell(st: &UiState, win: WinName, x: u16, y: u16) -> Option<(usize, u16)> {
    let r = text_rect(st, win)?;
    let (x, y) = clamp_in(r, x, y);
    Some((st.wins.view(win).top + (y - r.y) as usize, x - r.x))
}

/// 엔진 창의 그 칸에 있는 글자 자리 (창 밖이면 가장자리 칸). 빈 대화 창이면 None
fn text_pos(st: &UiState, win: WinName, x: u16, y: u16) -> Option<usize> {
    let (row, col) = screen_cell(st, win, x, y)?;
    match win {
        w if st.is_body_win(w) && st.body.is_empty() => None,
        w if st.is_body_win(w) => Some(st.body.pos_in_row(row.min(st.body.rows.len() - 1), col as usize)),
        WinName::INPUT => Some(st.input.pos_at_screen(row, col as usize, text_rect(st, win)?.width as usize)),
        _ => None,
    }
}

fn press(st: &mut UiState, plugin: Option<&mut PluginHost>, b: MouseButton, x: u16, y: u16, mods: KeyModifiers, now: Instant) -> Vec<Effect> {
    let clicks = match st.mouse.last {
        Some((t, at, lb, n)) if lb == b && at == (x, y) && now.saturating_duration_since(t) <= MULTI_CLICK => n % 3 + 1,
        _ => 1,
    };
    st.mouse.last = Some((now, (x, y), b, clicks));
    st.mouse.drag = None;
    // 한 번 누른 링크를 기다리는 중: 같은 칸을 이어 누르면(두 번 누르기) 열지 않고, 다른 누르기면 한 번 누르기였으니 지금 연다.
    // 같은 링크의 다른 칸을 왼쪽 단추로 이어 눌렀으면 손이 흔들린 두 번 누르기로 본다: 열지 않고, 이 누르기로도 기다리지 않는다
    let pending = st.mouse.link.take();
    let again = b == MouseButton::Left && pending.as_ref().is_some_and(|(k, due)| now < *due && st.link_map.get(&(x, y)) == Some(k));
    let mut effects: Vec<Effect> = pending.filter(|_| clicks < 2 && !again).map(|l| Effect::Open(l.0.url.clone())).into_iter().collect();
    effects.extend(press_at(st, plugin, b, x, y, mods, clicks));
    if again {
        if let Some(d) = st.mouse.drag.as_mut() {
            d.link = None;
        }
    }
    effects
}

fn press_at(st: &mut UiState, mut plugin: Option<&mut PluginHost>, b: MouseButton, x: u16, y: u16, mods: KeyModifiers, clicks: u8) -> Vec<Effect> {
    let opened = st.mouse.opened.take();
    if clicks >= 2 && opened == Some((x, y)) {
        st.mouse.opened = opened;
        return vec![];
    }
    let target = win_at(st, x, y);
    let ev = MouseEv { button: button_name(b), kind: "press", clicks, lines: 0 };
    // 엔진이 쓰지 않는 단추(오른쪽·가운데)는 플러그인에 넘기기만 한다: 포커스·모드·누르는 중인 키는 그대로
    if b != MouseButton::Left {
        let (Some(win), Some(p)) = (target, plugin) else { return vec![] };
        if is_lua(st, win) {
            return p.mouse_lua(st, win, x, y, ev);
        }
        return match screen_cell(st, win, x, y) {
            Some((row, col)) if win == WinName::TRANSCRIPT || win == WinName::INPUT => p.engine_click(st, win, row, col, ev),
            _ => vec![],
        };
    }
    // 왼쪽 단추는 어디를 누르든 누르는 중인 키(which-key 창)를 버린다
    if let Some(p) = plugin.as_deref_mut() {
        p.cancel_keys(st);
    }
    let lua = target.is_some_and(|w| is_lua(st, w));
    let Some(win) = target.filter(|w| focusable(st, *w, lua) || lua) else {
        // 창이 없는 곳·포커스를 받지 않는 엔진 창(머리줄 등): 떠 있는 목록·고르기 창 밖이면 그 창을 연 창으로 (그 플러그인이 닫는다)
        return leave_modal(st, plugin);
    };
    let mut effects = vec![];
    if let Some(p) = plugin.as_deref_mut() {
        // 누르면 고르기는 끝난다 (nvim과 같다). 다른 창으로 가면 INSERT에서 나온다 (입력창·답 창·떠 있는 목록 창 밖, 대화 창은 늘: 글자 커서가 normal에만 있다)
        p.leave_visual(st);
        if leaves_input(st, win, lua) {
            p.leave_input(st);
        }
    } else {
        st.visual_stop();
    }
    if win != WinName::INPUT {
        st.completion_quiet();
    }
    // 누른 칸이 링크 칸이면 그 주소 (그리기 전에: 누르기가 화면을 바꿀 수 있다). 플러그인 창 조각에 `click`이 있으면 `click`이 먼저다
    let link = st.link_map.get(&(x, y)).cloned().filter(|_| !lua || plugin.as_deref().is_none_or(|p| !p.chunk_click_at(st, win, x, y)));
    if lua {
        if !focusable(st, win, true) {
            effects.extend(leave_modal(st, plugin.as_deref_mut()));
        }
        if let Some(p) = plugin {
            effects.extend(p.mouse_lua(st, win, x, y, ev));
        }
        st.mouse.drag = Some(Drag { win, last: (x, y), ev, lua: true, anchor: None, word: None, selecting: None, scroll_due: None, moved: false, link, mods });
        return effects;
    }
    // 엔진 창 (대화 창·입력창·엔진의 최소판 답 고르기)
    if st.focus != win {
        st.set_focus(win);
    }
    // 다른 session window를 눌렀으면 그 window가 lead가 되어 이름이 `transcript`로 (porchr#51)
    let win = st.alias(win);
    // 대화 창·canvas window(본문 버퍼)·입력창만 글 위치가 있다
    if !st.is_body_win(win) && win != WinName::INPUT {
        return effects;
    }
    let Some(pos) = text_pos(st, win, x, y) else { return effects };
    let mut drag = Drag { win, last: (x, y), ev, lua: false, anchor: Some(pin(st, win, pos)), word: None, selecting: None, scroll_due: None, moved: false, link, mods };
    put_cursor(st, win, pos);
    if clicks >= 2 {
        let kind = if clicks == 2 { VisualKind::Char } else { VisualKind::Line };
        let modal = start_select(st, plugin, win, kind);
        // INSERT에서 visual로 들어가면 커서가 Esc처럼 한 칸 앞으로 간다: 누른 글자에서 다시
        set_visual(st, win, pos, pos, kind);
        if clicks == 2 {
            match win {
                w if st.is_body_win(w) => st.body.visual_textobj(TextObj::Word { inner: true, big: false }, None),
                _ => st.input.visual_textobj(TextObj::Word { inner: true, big: false }, None),
            }
            let range = selected(st, win).map(|(s, e, _)| (pin(st, win, s), pin(st, win, e)));
            drag.anchor = range.map(|r| r.0);
            drag.word = range;
        }
        drag.selecting = Some(modal);
    }
    if win == WinName::INPUT {
        st.completion_quiet();
    }
    st.mouse.drag = Some(drag);
    effects
}

/// 떠 있는 modal 창(목록·고르기 창)인가
fn modal_float(st: &UiState, win: WinName) -> bool {
    st.panels.borrow().win(win).is_some_and(|w| w.cfg.modal && w.cfg.float.is_some())
}

/// 이 창으로 가면 글을 받는 모드(INSERT)에서 나오나: 대화 창은 늘, 다른 창은 포커스가 옮을 때 (입력창·답 창·떠 있는 목록 창 밖)
fn leaves_input(st: &UiState, win: WinName, lua: bool) -> bool {
    st.is_body_win(win) || (st.focus != win && win != WinName::INPUT && win != WinName::PERMISSION && focusable(st, win, lua) && !modal_float(st, win))
}

/// 떠 있는 modal 창에 포커스가 있는데 그 밖의 포커스를 받지 않는 곳을 눌렀다: 그 창을 연 창으로 포커스를 돌려준다 (그 플러그인이 포커스가
/// 나간 것을 보고 닫는다: Esc와 같다)
fn leave_modal(st: &mut UiState, plugin: Option<&mut PluginHost>) -> Vec<Effect> {
    if !modal_float(st, st.focus) {
        return vec![];
    }
    let Some(back) = st.modal_opener() else { return vec![] };
    if back.is_builtin() {
        st.set_focus(back);
        return vec![];
    }
    plugin.map(|p| p.mouse_focus(st, back)).unwrap_or_default()
}

/// 글 위치를 끄는 동안 지킬 자리로: 대화 창은 (블록, 블록 안 위치)라 끄는 동안 글이 다시 그려져도 같은 글자 (입력창 글은 끄는 동안 바뀌지 않는다)
fn pin(st: &UiState, win: WinName, p: usize) -> (usize, usize) {
    match win {
        w if st.is_body_win(w) => st.body.anchor_of(p),
        _ => (0, p),
    }
}

fn unpin(st: &UiState, win: WinName, a: (usize, usize)) -> usize {
    match win {
        w if st.is_body_win(w) => st.body.pos_of(a),
        _ => a.1.min(st.input.text().len()),
    }
}

fn set_visual(st: &mut UiState, win: WinName, a: usize, c: usize, kind: VisualKind) {
    match win {
        w if st.is_body_win(w) => st.body.set_visual(a, c, kind),
        _ => st.input.set_visual(a, c, kind),
    }
}

/// 누른 글자로 커서 (블록 단위 대화 창은 그 블록을 고른다). 키를 누를 때까지 화면은 그 자리 (`mouse_hold`)
fn put_cursor(st: &mut UiState, win: WinName, pos: usize) {
    st.mouse_hold = true;
    match win {
        // canvas window: 누른 글자로 (블록이 없다)
        w if st.is_canvas_win(w) => st.body.jump_to(pos),
        WinName::TRANSCRIPT => {
            st.body.jump_to(pos);
            st.selected = st.body.item_of(st.body.cursor());
            // 블록 단위: 누른 블록이 다 보이게 화면을 옮기지 않고 (누른 자리가 밀리지 않게), 새 글을 따라가도 그 블록을 밀어내지 않는다
            if !st.body_cursor() {
                st.wheel_free = true;
                st.block_pinned = true;
            }
        }
        _ => {
            let normal = st.vi_normal;
            st.input.click_to(pos, normal);
        }
    }
}

/// 고르기를 지금 커서에서 시작한다: 조작 플러그인의 그 종류 visual 모드가 있으면 그 모드로 (true), 없으면 엔진이 고른다 (놓을 때 복사)
fn start_select(st: &mut UiState, plugin: Option<&mut PluginHost>, win: WinName, kind: VisualKind) -> bool {
    let modal = plugin.is_some_and(|p| p.mouse_visual(st, kind));
    if !modal {
        match win {
            w if st.is_body_win(w) => st.body.visual_start(kind),
            _ => st.input.visual_start(kind),
        }
    }
    modal
}

/// 고른 범위 `[s, e)`와 줄 단위인가
fn selected(st: &UiState, win: WinName) -> Option<(usize, usize, bool)> {
    match win {
        w if st.is_body_win(w) => st.body.visual_range(),
        _ => st.input.visual_range(),
    }
}

fn drag(st: &mut UiState, plugin: Option<&mut PluginHost>, x: u16, y: u16, now: Instant) -> Vec<Effect> {
    let Some(mut d) = st.mouse.drag.clone() else { return vec![] };
    if d.last == (x, y) {
        return vec![];
    }
    d.last = (x, y);
    d.moved = true;
    if d.lua {
        st.mouse.drag = Some(d.clone());
        return match plugin {
            Some(p) => p.mouse_lua(st, d.win, x, y, MouseEv { kind: "drag", ..d.ev }),
            None => vec![],
        };
    }
    extend(st, plugin, d, now);
    vec![]
}

/// 끌어 고르는 중 마우스가 창 위·아래 밖에 멈춰 있다: 타이머(`Mouse::deadline`)가 되면 그쪽으로 넘기고 고르기를 늘린다.
/// 마우스를 받지 않는 동안(처음 실행 창·찾기 줄·확인 창이 떠 있다, `porchr.opt.mouse = false`)은 놓기도 오지 않으니 멈춘다
pub fn autoscroll(st: &mut UiState, plugin: Option<&mut PluginHost>, now: Instant) {
    let Some(d) = st.mouse.drag.clone() else { return };
    if d.lua || d.scroll_due.is_none_or(|due| now < due) {
        return;
    }
    if st.overlay_open() || plugin.as_deref().is_some_and(|p| !p.mouse) {
        if let Some(d) = st.mouse.drag.as_mut() {
            d.scroll_due = None;
        }
        return;
    }
    extend(st, plugin, d, now);
}

/// 엔진 창에서 끈 칸 `d.last`까지 고르기를 늘린다. 창 위·아래 밖이면 먼저 그쪽으로 넘긴다: 처음 나갔을 때와 그 뒤 `SCROLL_EVERY`마다
/// (밖에서 움직인 이벤트마다가 아니다: 넘기는 빠르기가 마우스를 움직이는 빠르기에 따르지 않게)
fn extend(st: &mut UiState, plugin: Option<&mut PluginHost>, mut d: Drag, now: Instant) {
    let (x, y) = d.last;
    let Some(r) = text_rect(st, d.win) else {
        // 창이 없어졌다 (세션을 바꾸는 등): 더 넘기지 않는다
        d.scroll_due = None;
        st.mouse.drag = Some(d);
        return;
    };
    let dist = if y < r.y {
        Some((false, r.y - y))
    } else if y >= r.y + r.height {
        Some((true, y - (r.y + r.height) + 1))
    } else {
        None
    };
    match dist {
        Some((down, dist)) if d.scroll_due.is_none_or(|due| now >= due) => {
            // 누른 블록 표시는 그대로 (바퀴와 달리 누른 블록이 고른 블록이다). 넘길 것이 없으면(끝) 타이머를 멈춘다
            let (pinned, top) = (st.block_pinned, st.wins.view(d.win).top);
            st.wheel(d.win, down, scroll_step(dist));
            st.block_pinned = pinned;
            d.scroll_due = (st.wins.view(d.win).top != top).then(|| now + SCROLL_EVERY);
        }
        Some(_) => {}
        None => d.scroll_due = None,
    }
    // 고르기를 늘리지 못해도 (빈 대화 창 등) 타이머 자리는 남긴다
    st.mouse.drag = Some(d.clone());
    let Some(pos) = text_pos(st, d.win, x, y) else { return };
    let Some(anchor) = d.anchor.map(|a| unpin(st, d.win, a)) else { return };
    if d.selecting.is_none() {
        // 한 번 누른 뒤 처음 끌기: 누른 글자에서 고르기를 시작한다
        d.selecting = Some(start_select(st, plugin, d.win, VisualKind::Char));
    }
    let kind = if d.ev.clicks >= 3 { VisualKind::Line } else { VisualKind::Char };
    // 두 번 누른 낱말에서 끌면 그 낱말을 넘어 늘린다 (앞으로 끌면 낱말 처음부터, 뒤로 끌면 낱말 끝부터)
    let word = d.word.map(|(s, e)| (unpin(st, d.win, s), unpin(st, d.win, e)));
    let (a, c) = match word {
        Some((s, e)) if pos < s => (prev_char(st, d.win, e), pos),
        Some((s, e)) if pos < e => (s, prev_char(st, d.win, e)),
        Some((s, _)) => (s, pos),
        None => (anchor, pos),
    };
    set_visual(st, d.win, a, c, kind);
    st.mouse.drag = Some(d);
}

/// e 바로 앞 글자 자리 (고른 범위 `[s, e)`의 끝 글자)
fn prev_char(st: &UiState, win: WinName, e: usize) -> usize {
    let t = match win {
        w if st.is_body_win(w) => st.body.text(),
        _ => st.input.text(),
    };
    crate::edit::prev(t, crate::edit::snap(t, e.min(t.len())))
}

fn release(st: &mut UiState, plugin: Option<&mut PluginHost>, x: u16, y: u16, now: Instant) -> Vec<Effect> {
    let Some(d) = st.mouse.drag.take() else { return vec![] };
    // 링크 칸을 끌지 않고 한 번 눌렀다 (`porchr.opt.mouselinks`를 껐으면 아니다)
    let link = d.link.clone().filter(|_| !d.moved && d.ev.clicks == 1 && plugin.as_deref().is_none_or(|p| p.mouselinks));
    if d.lua {
        let mut effects = match plugin {
            Some(p) => p.mouse_lua(st, d.win, x, y, MouseEv { kind: "release", ..d.ev }),
            None => vec![],
        };
        if let Some(link) = link {
            effects.extend(wait_link(st, link, d.mods, now));
        }
        return effects;
    }
    // 조작 플러그인의 visual 모드가 맡았으면 그대로 남는다 (y로 복사). 엔진이 고른 것은 놓을 때 복사하고 알린다
    let reg: Option<Register> = match (d.selecting, d.win) {
        (Some(false), w) if st.is_body_win(w) => st.body.yank_visual(),
        (Some(false), _) => {
            let r = st.input.op_visual(crate::edit::Operator::Yank, None).0;
            st.input.visual_stop();
            r
        }
        _ => None,
    };
    // 블록 단위 대화 창: 본문 커서는 맨 아래 줄로 돌려 둔다 (새 글을 따라가게: 블록 단위 조작은 글자 커서를 쓰지 않는다)
    if d.win == WinName::TRANSCRIPT && !st.vi_normal && st.body.visual().is_none() {
        let end = st.body.text().len();
        st.body.jump_to(end);
    }
    // 대화 창 질문 밑 그림 줄을 끌지 않고 한 번 눌렀다: 화면 플러그인이 그 그림부터 보인다 (porchr#35). 누를 때가 아니라 뗄 때 (그 줄에서
    // 시작한 끌어 고르기를 막지 않게). 그 줄은 장식뿐이라 두 번 누르기(낱말 고르기)를 기다리지 않는다: 이어진 누르기는 press가 버린다.
    // 줄의 글자 위만 (글 뒤 빈칸은 아니다). 질문 그림 상자를 눌러도 그 질문의 첫 그림부터
    if d.win == WinName::TRANSCRIPT && !d.moved && d.ev.clicks == 1 && !st.body.is_empty() {
        let inside = text_rect(st, WinName::TRANSCRIPT).filter(|r| r.contains(ratatui::layout::Position { x, y }));
        let at = screen_cell(st, WinName::TRANSCRIPT, x, y).and_then(|(row, col)| {
            st.body.image_at(row, col as usize).or_else(|| inside.and_then(|r| st.image_box_at(row, col, r.width)).map(|item| (item, 0)))
        });
        if let Some((item, k)) = at {
            st.mouse.opened = Some(d.last);
            st.view_images(item, k);
            return match plugin {
                Some(p) => p.mouse_component_calls(st),
                None => vec![],
            };
        }
        // 접힌 작업 과정 줄(porchr#62)을 끌지 않고 한 번 눌렀다: 그 작업 과정을 편다 (Enter와 같다). 그 줄도 장식뿐이라 두 번 누르기를
        // 기다리지 않는다. 그 줄 아래 블록 사이 빈 줄은 아니다
        if let Some(head) = screen_cell(st, WinName::TRANSCRIPT, x, y).and_then(|(row, _)| st.work_head_at_row(row)) {
            st.mouse.opened = Some(d.last);
            st.open_work(head);
            return vec![];
        }
    }
    if let Some(link) = link {
        return wait_link(st, link, d.mods, now);
    }
    let Some(reg) = reg.filter(|r| !r.text.is_empty()) else { return vec![] };
    let text = reg.text.clone();
    let n = text.trim_end_matches('\n').chars().count();
    st.register = reg;
    st.notify(t!("mouse.copied", n = n));
    vec![Effect::Copy(text)]
}

/// 링크 칸을 끌지 않고 한 번 누르고 뗐다: 이 터미널에서 여는 클릭이면 두 번 누르기 시간이 지난 뒤 연다 (지났으면 지금)
fn wait_link(st: &mut UiState, link: Arc<LinkKey>, mods: KeyModifiers, now: Instant) -> Vec<Effect> {
    let term = match st.link_term {
        crate::linkopen::Term::Tmux => crate::linkopen::ask_tmux(cfg!(target_os = "macos")),
        t => t,
    };
    if !crate::linkopen::opens(term, mods) {
        return vec![];
    }
    let due = st.mouse.last.map_or(now, |(t, ..)| t + MULTI_CLICK);
    if now >= due {
        return vec![Effect::Open(link.url.clone())];
    }
    st.mouse.link = Some((link, due));
    vec![]
}

fn wheel(st: &mut UiState, plugin: Option<&mut PluginHost>, down: bool, x: u16, y: u16) -> Vec<Effect> {
    let mut plugin = plugin;
    // 굴려도 누르는 중인 키(which-key 창)는 버린다
    if let Some(p) = plugin.as_deref_mut() {
        p.cancel_keys(st);
    }
    let target = win_at(st, x, y);
    let lua = target.is_some_and(|w| is_lua(st, w));
    // 포커스를 받는 창이 없는 곳: 아무것도 하지 않는다 (떠 있는 창도 닫지 않는다: 글 받는 창에 친 글을 바퀴 실수로 버리지 않게)
    let Some(win) = target.filter(|w| focusable(st, *w, lua)) else { return vec![] };
    let n = plugin.as_deref().map(|p| p.mousescroll).unwrap_or(crate::plugin::MOUSESCROLL);
    let mut effects = vec![];
    if st.focus != win {
        if let Some(p) = plugin.as_deref_mut() {
            p.leave_visual(st);
            if leaves_input(st, win, lua) {
                p.leave_input(st);
            }
        } else {
            st.visual_stop();
        }
        if win != WinName::INPUT {
            st.completion_quiet();
        }
        match (lua, plugin.as_deref_mut()) {
            (true, Some(p)) => effects.extend(p.mouse_focus(st, win)),
            (true, None) => {}
            (false, _) => st.set_focus(win),
        }
    }
    // 다른 session window에서 굴렸으면 그 window가 lead가 되어 이름이 `transcript`로 (porchr#51)
    let win = st.alias(win);
    match (lua, plugin) {
        // Lua 창: 엔진이 보이는 곳을 넘기고, on_click에도 알린다 (보이는 줄만 그리는 목록 창은 그 플러그인이 커서를 옮긴다)
        (true, Some(p)) if n > 0 => {
            p.mouse_scroll(win, down, n);
            effects.extend(p.mouse_lua(st, win, x, y, MouseEv { button: if down { "down" } else { "up" }, kind: "wheel", clicks: 1, lines: n }));
        }
        (true, _) => {}
        (false, _) => st.wheel(win, down, n),
    }
    effects
}
