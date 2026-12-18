//! buffer 목록·window 나누기 동작 (porchr#46). 탭 모델(splits.rs)을 바꾸고 포커스·세션 붙기를 맞춘다.
//!
//! - 동작이 세션을 바꾸면(목록의 다음 buffer가 다른 세션, 지금 세션을 목록에서 뺌) `Effect::AttachSession`: 탭은 이미 바뀌었고 app.rs가 그
//!   세션에 붙은 뒤 포커스를 그 window로 둔다
//! - window의 이름은 보이는 buffer로 정해진다 (`transcript`·`canvas.<번호>`): 포커스가 있던 window가 다른 종류의 buffer를 보이면 포커스도 새
//!   이름으로 옮긴다

use crate::keymap::{Action, WinName};
use crate::layout::Dir;
use crate::splits::{Buf, Outcome, Refuse};
use crate::state::{Effect, UiState};
use std::path::PathBuf;

/// `canvas.open`의 경로: `~/`, 절대 경로, 지금 세션 폴더에서 상대 경로. 캔버스인지는 여는 곳이 본다 ([`UiState::canvas_target`])
pub fn resolve_path(p: &str, cwd: &str) -> PathBuf {
    let p = p.trim();
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    let path = PathBuf::from(p);
    if path.is_absolute() {
        path
    } else {
        PathBuf::from(cwd).join(path)
    }
}

/// `porchr.tabs()`: 탭 차례대로 번호·지금 세션·buffer 목록·지금 buffer·window 나눔
pub fn tabs_json(st: &UiState) -> serde_json::Value {
    let tabs: Vec<serde_json::Value> = st.tabs.all(&st.tab).enumerate().map(|(i, t)| tab_json(st, t, i + 1, i == st.tabs.at)).collect();
    serde_json::Value::Array(tabs)
}

/// 탭 하나. 지금 탭의 지금 window는 포커스를 따르고 (`cur_win`), 다른 탭은 마지막으로 있던 window
fn tab_json(st: &UiState, t: &crate::splits::Tab, index: usize, current: bool) -> serde_json::Value {
    use serde_json::json;
    let buf_json = |b: &Buf| match b {
        Buf::Session(id) => json!({ "kind": "session", "id": id, "name": st.sessions.get(id).map(crate::sessions::label).unwrap_or_else(|| crate::sessions::short(id)) }),
        Buf::Canvas(p) => json!({ "kind": "canvas", "path": p.to_string_lossy(), "name": crate::canvas::label(p) }),
        Buf::Welcome => json!({ "kind": "welcome" }),
        Buf::Start => json!({ "kind": "start" }),
    };
    let index_of = |b: &Buf| t.list.iter().position(|x| x == b).map(|i| i + 1);
    let cur = if current { st.cur_win() } else { t.cur };
    let shown = t.shown();
    let windows: Vec<serde_json::Value> = t
        .order()
        .into_iter()
        .filter_map(|id| {
            let w = t.win(id)?;
            Some(json!({ "name": t.name_of(id)?.name(), "kind": w.buf.kind(), "buffer": index_of(&w.buf), "session": w.buf.session(), "shown": shown.contains(&id), "current": id == cur }))
        })
        .collect();
    fn layout(t: &crate::splits::Tab, s: &crate::splits::Split) -> serde_json::Value {
        match s {
            crate::splits::Split::Leaf(id) => json!({ "win": t.name_of(*id).map(|n| n.name()) }),
            crate::splits::Split::Node(d, kids) => {
                let dir = if *d == Dir::Row { "row" } else { "col" };
                json!({ "dir": dir, "children": kids.iter().map(|(k, _)| layout(t, k)).collect::<Vec<_>>() })
            }
        }
    }
    json!({
        "index": index,
        "id": t.id,
        "current": current,
        "session_id": (!t.session.is_empty()).then_some(t.session.as_str()),
        "session_shown": t.session_shown(),
        "welcome_shown": shown.iter().any(|id| t.win(*id).is_some_and(|w| w.buf == Buf::Welcome)),
        "buffers": t.list.iter().map(buf_json).collect::<Vec<_>>(),
        "buffer": t.win(cur).and_then(|w| index_of(&w.buf)),
        "window": t.name_of(cur).map(|n| n.name()),
        "windows": windows,
        "layout": layout(t, &t.root),
        "zoom": t.zoom.and_then(|id| t.name_of(id)).map(|n| n.name()),
    })
}

/// canvas를 어디에 여나 (`canvas.open`의 `where`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    /// 지금 window가 canvas면 그 window에, 대화를 보이면 오른쪽에 나눠서 (대화를 말없이 가리지 않게)
    Auto,
    /// 지금 window에
    Here,
    /// 오른쪽에 나눠서
    Right,
    /// 아래에 나눠서
    Below,
    /// 왼쪽에 나눠서
    Left,
    /// 위에 나눠서
    Above,
    /// 새 탭에 (맨 끝)
    Tab,
}

impl Where {
    pub fn parse(s: &str) -> Option<Where> {
        Some(match s {
            "auto" => Where::Auto,
            "here" => Where::Here,
            "right" => Where::Right,
            "below" => Where::Below,
            "left" => Where::Left,
            "above" => Where::Above,
            "tab" => Where::Tab,
            _ => return None,
        })
    }

    /// 나눠서 여는 자리면 (나누는 방향, 새 window를 앞에 두나)
    pub fn split_dir(self) -> Option<(Dir, bool)> {
        Some(match self {
            Where::Right => (Dir::Row, false),
            Where::Left => (Dir::Row, true),
            Where::Below => (Dir::Col, false),
            Where::Above => (Dir::Col, true),
            _ => return None,
        })
    }
}

impl UiState {
    /// 지금 window: 포커스가 대화 창·canvas window면 그 window, 아니면 탭의 지금 window (트리·입력창에서 부를 때)
    pub fn cur_win(&self) -> u32 {
        self.tab.id_of(self.focus).filter(|id| self.tab.shown().contains(id)).unwrap_or(self.tab.cur)
    }

    /// 포커스가 window(대화 창·canvas)에 있나
    fn win_focused(&self) -> bool {
        self.tab.id_of(self.focus).is_some()
    }

    /// 마지막 탭을 welcome으로 (그 탭의 마지막 window를 닫았다·`tab.close`): buffer 목록도 비운다 (새 탭과 같다). `in_win`은 포커스가
    /// window에 있었나 (그러면 welcome window로)
    pub(crate) fn tab_reset(&mut self, in_win: bool) -> Option<Effect> {
        let had = !self.tab.welcome();
        self.tab.reset();
        let o = Outcome { attach: had.then(String::new), focus: Some(self.tab.cur) };
        self.settle(in_win.then_some(self.tab.cur), o)
    }

    /// 탭을 바꾼 뒤: 포커스를 맞추고 세션이 바뀌었으면 붙는다. `was`는 바꾸기 전 포커스가 있던 window (window에 있었을 때)
    pub(crate) fn settle(&mut self, was: Option<u32>, o: Outcome) -> Option<Effect> {
        // `body`를 가진 canvas window가 없어졌거나 세션을 보이게 되었다: 그 본문 버퍼는 버리고 대화 창 것을 되찾는다
        if self.body_win != WinName::TRANSCRIPT && !self.is_canvas_win(self.body_win) {
            self.use_body(WinName::TRANSCRIPT);
        }
        // 없어진 window의 본문 버퍼, 세션을 보이게 된 window의 옛 canvas 본문 버퍼
        // 다른 탭의 canvas window 것은 남긴다 (돌아오면 그 커서·스크롤 그대로)
        let alive: Vec<u32> = self.tabs.all(&self.tab).flat_map(|t| t.canvas_wins()).collect();
        let gone: Vec<u32> = self.canvas.bodies.keys().chain(self.canvas.built.keys()).copied().filter(|id| !alive.contains(id)).collect();
        for id in gone {
            self.canvas.forget_win(id);
        }
        let target = o.focus.or(was.filter(|id| self.tab.win(*id).is_some())).filter(|id| self.tab.shown().contains(id));
        let want = target.and_then(|id| self.tab.name_of(id)).unwrap_or_else(|| self.main_win());
        if let Some(id) = o.attach {
            return Some(Effect::AttachSession { id, focus: was.map(|_| want) });
        }
        // window에 있었으면 그 window(이름이 바뀌었을 수 있다)나 자리를 받은 window로. 포커스가 있던 window가 없어졌어도
        let stale = crate::splits::canvas_id(self.focus).is_some() && !self.is_canvas_win(self.focus);
        if was.is_some() || stale {
            self.set_focus(want);
        }
        None
    }

    /// window `id`가 buffer `b`를 보인다 (0.1.0 제한대로: 세션이면 그 세션을 보이는 window가 바뀌고 포커스가 그리 간다)
    pub(crate) fn show_buf(&mut self, id: u32, b: Buf) -> Option<Effect> {
        let was = self.win_focused().then(|| self.cur_win());
        let o = self.tab.show(id, b);
        self.settle(was, o)
    }

    /// 대화를 보이는 window가 없거나 크게 보기로 숨었으면 보이게 한다 (대화 창으로 뛰는 동작: 세션 찾기 결과·백그라운드 작업·플러그인의 `transcript.jump`).
    /// 없으면 지금 window가 대화를 보인다. 세션이 없으면(welcome) 하지 않는다
    pub(crate) fn show_conversation(&mut self) {
        if self.tab.session_shown() || self.session_id.is_empty() {
            return;
        }
        if self.tab.session_win().is_some() {
            self.tab.zoom = None;
            return;
        }
        let cur = self.cur_win();
        let id = self.session_id.clone();
        let _ = self.show_buf(cur, Buf::Session(id));
    }

    /// 경로를 canvas buffer로 연다 (`canvas.open`, 고르기 창의 Enter, `gf`). 캔버스가 아니면 읽지 않고 알리기만 ([`UiState::canvas_target`])
    pub(crate) fn open_canvas(&mut self, path: PathBuf, wh: Where) -> Option<Effect> {
        let path = match self.canvas_target(&path) {
            Ok(p) => p,
            Err(m) => {
                self.notify(m);
                return None;
            }
        };
        if wh == Where::Tab {
            return self.tab_new(crate::tabs::NewTab::Canvas(path));
        }
        let cur = self.cur_win();
        let on_session = self.tab.win(cur).is_some_and(|w| matches!(w.buf, Buf::Session(_)));
        let wh = match wh {
            Where::Auto if on_session => Where::Right,
            Where::Auto => Where::Here,
            w => w,
        };
        match wh.split_dir() {
            Some((dir, before)) => {
                let new = self.tab.split_at(cur, dir, Buf::Canvas(path), before)?;
                // 새 window로 (nvim `:vsplit 파일`처럼)
                let name = self.tab.name_of(new).unwrap_or(WinName::TRANSCRIPT);
                self.set_focus(name);
                None
            }
            None => self.show_buf(cur, Buf::Canvas(path)),
        }
    }

    /// 목록의 `index`째(1부터) buffer를 지금 window에 (`buffer.select`: buffer 줄·buffer 고르기 창)
    pub(crate) fn select_buffer(&mut self, index: usize) -> Option<Effect> {
        let Some(b) = index.checked_sub(1).and_then(|i| self.tab.list.get(i)).cloned() else {
            self.notify(t!("canvas.no_buffer", index = index));
            return None;
        };
        self.show_buf(self.cur_win(), b)
    }

    /// 목록의 `index`째(1부터) buffer를 목록에서 뺀다 (`buffer.close { index }`: buffer 줄의 ×). 세션은 지우지 않는다. 그 buffer를 보이던
    /// window는 `buffer.close`처럼 그 window의 바로 전 buffer로
    pub(crate) fn close_buffer_at(&mut self, index: usize) -> Option<Effect> {
        let Some(b) = index.checked_sub(1).and_then(|i| self.tab.list.get(i)).cloned() else {
            self.notify(t!("canvas.no_buffer", index = index));
            return None;
        };
        self.remove_bufs(vec![b])
    }

    /// 목록에서 뺀다 (세션은 지우지 않는다)
    fn remove_bufs(&mut self, bufs: Vec<Buf>) -> Option<Effect> {
        let was = self.win_focused().then(|| self.cur_win());
        let mut out = Outcome::default();
        let mut refused = None;
        for b in bufs {
            match self.tab.remove(&b) {
                Ok(o) => {
                    if o.attach.is_some() {
                        out.attach = o.attach;
                    }
                    if o.focus.is_some() {
                        out.focus = o.focus;
                    }
                }
                Err(r) => refused = Some(r),
            }
        }
        if let Some(r) = refused {
            self.refused(r);
        }
        // 목록에서 빠진 세션이 지금 세션이 아니게 되면 붙는 세션은 마지막 것
        if out.attach.as_deref() == Some(self.session_id.as_str()) {
            out.attach = None;
        }
        self.settle(was, out)
    }

    fn refused(&mut self, r: Refuse) {
        match r {
            // 마지막 window는 `window_close`가 탭을 welcome으로 한다
            Refuse::LastWindow | Refuse::NotListed => {}
        }
    }

    /// 지금 window를 닫는다. 탭의 마지막 window(세션 트리 빼고)면 다른 탭이 있으면 그 탭을 닫고, 마지막 탭이면 탭이 welcome으로 (buffer
    /// 목록도 비운다: 새 탭과 같다. 나가기는 `quit`)
    fn window_close(&mut self, cur: u32) -> Option<Effect> {
        let was = self.win_focused().then_some(cur);
        match self.tab.close(cur) {
            Ok(heir) => {
                let o = Outcome { attach: None, focus: Some(heir) };
                self.settle(was.map(|_| heir), o)
            }
            // 탭의 마지막 window: 다른 탭이 있으면 그 탭을 닫고, 마지막 탭이면 welcome
            Err(Refuse::LastWindow) if self.tabs.count() > 1 => self.tab_close(),
            Err(Refuse::LastWindow) => self.tab_reset(was.is_some()),
            Err(r) => {
                self.refused(r);
                None
            }
        }
    }

    /// 지금 window를 나눈다: 새 window(오른쪽·아래)도 같은 buffer를 보인다 (세션이면 그 세션: porchr#51, 보기는 나눈 window의 자리·커서에서
    /// 시작한다), 포커스는 새 window로 (nvim `splitright`·`splitbelow`처럼)
    fn split_win(&mut self, dir: Dir) -> Option<Effect> {
        let cur = self.cur_win();
        let b = self.tab.win(cur)?.buf.clone();
        let new = self.tab.split(cur, dir, b)?;
        let name = self.tab.name_of(new).unwrap_or(WinName::TRANSCRIPT);
        self.set_focus(name);
        None
    }

    /// buffer 목록·window 동작 (`buffer.*`·`window.*`, 탭 하나)
    pub(crate) fn buffer_window_action(&mut self, a: Action, count: Option<usize>) -> Option<Effect> {
        let n = count.unwrap_or(1).max(1);
        let cur = self.cur_win();
        match a {
            Action::BufferNext | Action::BufferPrev => {
                let d = if a == Action::BufferNext { n as isize } else { -(n as isize) };
                match self.tab.step(cur, d) {
                    Some(b) => return self.show_buf(cur, b),
                    None => self.notify(t!("canvas.no_other_buffer")),
                }
            }
            // 바로 전 buffer: 목록에서 뺀 것이면 뺀 자리에 다시 넣는다 (nvim `:e #`). 뺀 사이 없어진 파일은 기록에서 지우고 알리기만
            Action::BufferOther => match self.tab.other(cur) {
                Some(Buf::Canvas(p)) if !p.is_file() && !self.tab.list.contains(&Buf::Canvas(p.clone())) => {
                    self.tab.wipe(&Buf::Canvas(p.clone()));
                    self.warn(t!("canvas.not_file", path = p.display()));
                }
                Some(b) => {
                    self.tab.relist(&b);
                    return self.show_buf(cur, b);
                }
                None => self.notify(t!("canvas.no_alternate")),
            },
            Action::BufferMoveNext | Action::BufferMovePrev => {
                let d = if a == Action::BufferMoveNext { 1 } else { -1 };
                for _ in 0..n {
                    if !self.tab.move_buf(cur, d) {
                        break;
                    }
                }
            }
            Action::BufferClose => {
                let b = self.tab.win(cur)?.buf.clone();
                return self.remove_bufs(vec![b]);
            }
            Action::BufferCloseOthers | Action::BufferCloseLeft | Action::BufferCloseRight => {
                let b = self.tab.win(cur)?.buf.clone();
                let i = self.tab.list.iter().position(|x| *x == b)?;
                let gone: Vec<Buf> = self
                    .tab
                    .list
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| match a {
                        Action::BufferCloseLeft => *j < i,
                        Action::BufferCloseRight => *j > i,
                        _ => *j != i,
                    })
                    .map(|(_, x)| x.clone())
                    .collect();
                if gone.is_empty() {
                    self.notify(t!("canvas.nothing_to_remove"));
                    return None;
                }
                return self.remove_bufs(gone);
            }
            Action::WindowSplit => return self.split_win(Dir::Col),
            Action::WindowVsplit => return self.split_win(Dir::Row),
            Action::WindowClose => return self.window_close(cur),
            Action::WindowOnly => {
                let was = self.win_focused().then_some(cur);
                self.tab.only(cur);
                // 세션 트리도 닫는다 (화면 플러그인의 Lua 창: 그 플러그인이 닫는다)
                self.component_calls.push(("tree.close".into(), serde_json::Value::Null, false));
                return self.settle(was.or(Some(cur)), Outcome::default());
            }
            Action::WindowNext | Action::WindowPrev => {
                let order = self.tab.shown();
                if order.is_empty() {
                    return None;
                }
                // window에 있지 않았으면(입력창·트리) 지금 window로
                let next = if !self.win_focused() {
                    cur
                } else {
                    let i = order.iter().position(|x| *x == cur).unwrap_or(0) as isize;
                    let d = if a == Action::WindowNext { n as isize } else { -(n as isize) };
                    order[(i + d).rem_euclid(order.len() as isize) as usize]
                };
                if let Some(name) = self.tab.name_of(next) {
                    self.set_focus(name);
                }
            }
            Action::WindowWider | Action::WindowNarrower | Action::WindowTaller | Action::WindowShorter => {
                let (dir, d) = match a {
                    Action::WindowWider => (Dir::Row, n as i32),
                    Action::WindowNarrower => (Dir::Row, -(n as i32)),
                    Action::WindowTaller => (Dir::Col, n as i32),
                    _ => (Dir::Col, -(n as i32)),
                };
                let area = self.buffer_area();
                self.tab.resize(cur, dir, d, area);
            }
            Action::WindowEqual => {
                self.tab.equalize();
            }
            Action::WindowMaximize => {
                self.tab.toggle_zoom(cur);
                if let Some(name) = self.tab.name_of(cur) {
                    self.set_focus(name);
                }
            }
            _ => {}
        }
        None
    }

    /// 지난 배치의 buffer 자리 (window 나눔이 차지한 곳). 아직 배치를 풀지 않았으면 그린 window 자리를 합친 것 (window가 둘 이상이면
    /// window마다 비워 둔 맨 오른쪽 칸이 빠진다: 배치를 푼 자리를 먼저 쓴다)
    pub fn buffer_area(&self) -> ratatui::layout::Rect {
        if self.buf_slot.area() > 0 {
            return self.buf_slot;
        }
        let rects: Vec<ratatui::layout::Rect> = self.tab.shown().into_iter().filter_map(|id| self.tab.name_of(id)).filter_map(|n| self.wins.rect(n)).collect();
        rects.into_iter().reduce(|a, b| a.union(b)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::Motion;
    use crate::splits::canvas_name;

    /// 세션 폴더 `dir`의 세션 (canvas는 그 `.porchr/canvas/` 아래만 연다)
    fn fresh(dir: &std::path::Path) -> UiState {
        let mut s = UiState::new("s1".into(), dir.display().to_string(), None);
        s.ask_settle = std::time::Duration::ZERO;
        s
    }

    /// 세션 폴더의 캔버스 폴더 (만든다)
    pub(super) fn canvas_dir(dir: &std::path::Path) -> PathBuf {
        let c = dir.join(crate::canvas::DIR);
        std::fs::create_dir_all(&c).unwrap();
        c
    }

    /// 캔버스 하나 (세션 폴더의 캔버스 폴더 아래)
    fn doc(dir: &std::path::Path, name: &str, text: &str) -> PathBuf {
        let p = canvas_dir(dir).join(name);
        std::fs::write(&p, text).unwrap();
        p
    }

    fn cursor_row_text(s: &UiState) -> String {
        let r = &s.body.rows[s.body.row_of(s.body.cursor())];
        s.body.text()[r.start..r.end].to_string()
    }

    #[test]
    fn canvas_opens_right_of_the_conversation_with_its_own_body() {
        let dir = crate::testdir::TestDir::new("bufwin");
        let p = doc(&dir, "plan.md", "# 작업 계획\n\n- 첫째 할 일\n- 둘째 할 일\n");
        let mut s = fresh(&dir);
        s.set_focus(WinName::TRANSCRIPT);
        assert!(s.open_canvas(p.clone(), Where::Auto).is_none());
        let c = canvas_name(2);
        assert_eq!(s.focus, c, "새 window로 포커스");
        assert_eq!(s.tab.list, vec![Buf::Session("s1".into()), Buf::Canvas(p.clone())]);
        let out = crate::view::screen(&mut s, 80, 20);
        let line = out.lines().find(|l| l.contains("작업 계획")).expect(&out);
        assert!(line.find("작업 계획").unwrap() > 40, "오른쪽 window: {line}");
        assert!(line.contains('│'), "window 사이 줄: {line}");
        assert!(!out.contains("# 작업"), "Markdown으로 그린다");
        // 글자 커서는 canvas 본문 버퍼에서 (대화 창 것과 따로)
        s.vi_normal = true;
        s.handle(Action::Motion(Motion::LastLine));
        assert!(cursor_row_text(&s).contains("둘째 할 일"), "{}", cursor_row_text(&s));
        let row = s.body.row_of(s.body.cursor());
        s.set_focus(WinName::TRANSCRIPT);
        assert!(!s.body.text().contains("할 일"), "대화 창으로 오면 대화 창의 본문 버퍼");
        s.set_focus(c);
        assert_eq!(s.body.row_of(s.body.cursor()), row, "돌아오면 그 window의 커서 그대로");
        // 복사도 canvas 글
        s.handle(Action::Op(crate::edit::Operator::Yank));
        // 파일이 바뀌면 다시 그린다
        std::fs::write(&p, "# 작업 계획\n\n- 고친 할 일\n").unwrap();
        s.refresh_canvas(std::time::Instant::now() + std::time::Duration::from_secs(5));
        let out = crate::view::screen(&mut s, 80, 20);
        assert!(out.contains("고친 할 일") && !out.contains("둘째 할 일"), "{out}");
    }

    #[test]
    fn buffers_cycle_in_the_window_and_the_last_buffer_leaves_welcome() {
        let dir = crate::testdir::TestDir::new("bufwin");
        let p = doc(&dir, "a.md", "# 가\n");
        let mut s = fresh(&dir);
        s.set_focus(WinName::TRANSCRIPT);
        // 지금 window에: 대화 window가 canvas를 보인다 (세션은 숨는다, 입력창은 그대로 그 세션)
        assert!(s.open_canvas(p.clone(), Where::Here).is_none());
        assert_eq!(s.focus, canvas_name(1), "이름이 바뀐 window로 포커스가 따라간다");
        assert_eq!(s.tab.session_win(), None);
        assert_eq!(s.usable(WinName::TRANSCRIPT), canvas_name(1), "대화를 보이는 window가 없으면 지금 window");
        let tabs = tabs_json(&s);
        assert_eq!(tabs[0]["session_shown"], false);
        assert_eq!(tabs[0]["buffer"], 2);
        // 다음 buffer (세션): 같은 세션이라 붙지 않고 그 window가 대화를 보인다
        assert!(s.handle(Action::BufferNext).is_none());
        assert_eq!(s.focus, WinName::TRANSCRIPT);
        assert_eq!(s.tab.session_win(), Some(1));
        // canvas를 빼면 그 window는 바로 전 buffer로
        s.handle(Action::BufferPrev);
        assert_eq!(s.focus, canvas_name(1));
        s.handle(Action::BufferClose);
        assert_eq!(s.tab.list, vec![Buf::Session("s1".into())]);
        assert_eq!(s.focus, WinName::TRANSCRIPT);
        // 목록의 마지막 세션을 빼면 welcome 상태 (세션은 지우지 않는다: 붙는 일은 app.rs, 빈 id는 세션을 떠난다)
        let e = s.handle(Action::BufferClose);
        assert!(matches!(&e, Some(Effect::AttachSession { id, .. }) if id.is_empty()), "{e:?}");
        assert!(s.tab.welcome() && s.tab.list.is_empty());
        assert_eq!(s.tab.win(1).map(|w| w.buf.clone()), Some(Buf::Welcome));
        let mut w = s.for_welcome();
        assert!(w.welcome() && w.tab.welcome());
        assert_eq!(w.cwd, dir.display().to_string(), "welcome의 폴더는 띄운 폴더 (없으면 앞 세션 폴더)");
        assert_eq!(tabs_json(&w)[0]["session_id"], serde_json::Value::Null);
        assert_eq!(tabs_json(&w)[0]["welcome_shown"], true);
        // welcome에서 지금 세션에 하는 동작은 알리기만
        assert!(w.handle(Action::SessionFork).is_none());
        assert!(w.notice.as_ref().is_some_and(|(m, _)| m.contains("세션이 없다")), "{:?}", w.notice);
    }

    #[test]
    fn other_buffer_reopens_a_removed_one_in_its_place() {
        // 사용자 보고: A → B 차례로 띄우고 B에서 B를 빼면 A로 가는데, `buffer.other`가 B를 다시 열지 않았다
        let dir = crate::testdir::TestDir::new("bufwin");
        let a = std::fs::canonicalize(doc(&dir, "a.md", "# 가\n")).unwrap();
        let b = std::fs::canonicalize(doc(&dir, "b.md", "# 나\n")).unwrap();
        let mut s = fresh(&dir);
        s.set_focus(WinName::TRANSCRIPT);
        s.open_canvas(a.clone(), Where::Here);
        s.open_canvas(b.clone(), Where::Here);
        let c1 = canvas_name(1);
        assert_eq!(s.tab.list, vec![Buf::Session("s1".into()), Buf::Canvas(a.clone()), Buf::Canvas(b.clone())]);
        s.handle(Action::BufferClose);
        assert_eq!(s.tab.win(1).map(|w| w.buf.clone()), Some(Buf::Canvas(a.clone())));
        assert!(s.handle(Action::BufferOther).is_none());
        assert_eq!(s.tab.win(1).map(|w| w.buf.clone()), Some(Buf::Canvas(b.clone())), "뺀 B를 다시 연다");
        assert_eq!(s.focus, c1, "포커스는 그 window");
        assert_eq!(s.tab.list, vec![Buf::Session("s1".into()), Buf::Canvas(a.clone()), Buf::Canvas(b.clone())], "목록에 다시 든다");
        s.handle(Action::BufferOther);
        assert_eq!(s.tab.win(1).map(|w| w.buf.clone()), Some(Buf::Canvas(a.clone())), "한 번 더 누르면 앞 buffer로");
        // 가운데 것을 빼고 다시 열면 원래 자리 (끝이 아니라)
        s.handle(Action::BufferClose);
        assert_eq!(s.tab.list, vec![Buf::Session("s1".into()), Buf::Canvas(b.clone())]);
        s.handle(Action::BufferOther);
        assert_eq!(s.tab.list, vec![Buf::Session("s1".into()), Buf::Canvas(a.clone()), Buf::Canvas(b.clone())]);
        // 뺀 사이 없어진 파일은 알리기만 (바로 전 buffer에서도 빠진다)
        s.handle(Action::BufferClose);
        std::fs::remove_file(&a).unwrap();
        s.notice = None;
        assert!(s.handle(Action::BufferOther).is_none());
        assert_eq!(s.tab.win(1).map(|w| w.buf.clone()), Some(Buf::Canvas(b.clone())));
        assert!(s.notice.is_some(), "알린다");
        assert!(!s.tab.list.contains(&Buf::Canvas(a.clone())));
        assert_eq!(s.tab.other(1), None, "없어진 파일은 바로 전 buffer에서 빠지고, 그 앞 기록으로 넘어가지 않는다 (알리기만)");
        s.notice = None;
        s.handle(Action::BufferOther);
        assert!(s.notice.is_some() && s.tab.win(1).is_some_and(|w| w.buf == Buf::Canvas(b.clone())), "다시 눌러도 알리기만");
        // 지금 세션을 빼도 그 세션이 바로 전 buffer (다시 열면 붙는다: app.rs)
        s.tab.show(1, Buf::Session("s2".into()));
        s.session_id = "s2".into();
        s.set_focus(WinName::TRANSCRIPT);
        let e = s.handle(Action::BufferClose);
        assert!(matches!(&e, Some(Effect::AttachSession { id, .. }) if id == "s1"), "{e:?}");
        // 붙는 일(app.rs)을 흉내: 지금 세션과 포커스
        s.session_id = "s1".into();
        if let Some(Effect::AttachSession { focus: Some(f), .. }) = e {
            s.set_focus(f);
        }
        let e = s.handle(Action::BufferOther);
        assert!(matches!(&e, Some(Effect::AttachSession { id, focus: Some(WinName::TRANSCRIPT) }) if id == "s2"), "{e:?}");
        assert!(s.tab.list.contains(&Buf::Session("s2".into())));
    }

    /// 나눈 window에서 canvas를 빼고 `buffer.other`로 오가기: window는 남고 그 window 안에서 canvas ↔ 세션 (porchr#51 8·10)
    #[test]
    fn other_buffer_round_trip_in_a_split_window() {
        let dir = crate::testdir::TestDir::new("bufwin");
        let p = std::fs::canonicalize(doc(&dir, "a.md", "가\n")).unwrap();
        let mut s = fresh(&dir);
        s.set_focus(WinName::TRANSCRIPT);
        s.open_canvas(p.clone(), Where::Right);
        assert_eq!(s.focus, canvas_name(2));
        assert!(s.handle(Action::BufferClose).is_none());
        assert_eq!(s.tab.wins.len(), 2, "window는 남는다");
        assert_eq!(s.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Session("s1".into())));
        assert_eq!((s.focus, s.tab.lead()), (WinName::TRANSCRIPT, Some(2)));
        s.handle(Action::BufferOther);
        assert_eq!((s.focus, s.tab.win(2).map(|w| w.buf.clone())), (canvas_name(2), Some(Buf::Canvas(p.clone()))));
        s.handle(Action::BufferOther);
        assert_eq!(s.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Session("s1".into())), "그 window에 (포커스를 옮기지 않고)");
        assert_eq!((s.focus, s.tab.lead(), s.tab.wins.len()), (WinName::TRANSCRIPT, Some(2), 2));
    }

    #[test]
    fn another_session_from_a_canvas_window_shows_only_there() {
        let dir = crate::testdir::TestDir::new("bufwin");
        let p = doc(&dir, "a.md", "가\n");
        let mut s = fresh(&dir);
        s.tab.show(1, Buf::Session("s2".into()));
        s.tab.show(1, Buf::Session("s1".into()));
        assert_eq!(s.tab.list, vec![Buf::Session("s1".into()), Buf::Session("s2".into())]);
        s.set_focus(WinName::TRANSCRIPT);
        s.open_canvas(p.clone(), Where::Right);
        assert_eq!(s.tab.list.len(), 3);
        // canvas window에서 앞 buffer는 s2: 그 window만 s2를 보이고 (window마다 buffer가 따로, porchr#52) 그 window가 lead, 대화 window는 s1
        // 그대로. 포커스는 그 window (붙는 일은 app.rs)
        let e = s.handle(Action::BufferPrev);
        assert!(matches!(&e, Some(Effect::AttachSession { id, focus: Some(WinName::TRANSCRIPT) }) if id == "s2"), "{e:?}");
        assert_eq!(s.tab.win(1).map(|w| w.buf.clone()), Some(Buf::Session("s1".into())));
        assert_eq!(s.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Session("s2".into())));
        assert_eq!(s.tab.lead(), Some(2));
        assert_eq!(s.tab.other(2), Some(Buf::Canvas(std::fs::canonicalize(&p).unwrap())));
    }

    #[test]
    fn split_close_only_and_window_order() {
        let dir = crate::testdir::TestDir::new("bufwin");
        let p = doc(&dir, "a.md", "가\n");
        let mut s = fresh(&dir);
        s.set_focus(WinName::TRANSCRIPT);
        // 대화 window를 나누면 새 window도 그 세션 (porchr#51): 포커스는 새 window, 그 window가 lead (`transcript`)
        s.handle(Action::WindowVsplit);
        assert!(s.component_calls.is_empty(), "canvas 고르기 창을 띄우지 않는다");
        assert_eq!(s.tab.order(), vec![1, 2]);
        assert_eq!(s.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Session("s1".into())));
        assert_eq!((s.focus, s.tab.lead()), (WinName::TRANSCRIPT, Some(2)));
        assert_eq!(s.tab.name_of(1), Some(crate::splits::session_name(1)));
        s.handle(Action::WindowClose);
        assert_eq!((s.tab.order(), s.focus), (vec![1], WinName::TRANSCRIPT), "닫으면 남은 session window가 lead");
        s.open_canvas(p.clone(), Where::Right);
        // canvas window를 나누면 같은 canvas를 아래에
        s.handle(Action::WindowSplit);
        assert_eq!(s.focus, canvas_name(4));
        assert_eq!(s.tab.order(), vec![1, 3, 4]);
        s.handle(Action::WindowNext);
        assert_eq!(s.focus, WinName::TRANSCRIPT, "다음 window는 돌아서 처음");
        s.handle(Action::WindowPrev);
        assert_eq!(s.focus, canvas_name(4));
        // 닫으면 그 자리를 받은 window로
        s.handle(Action::WindowClose);
        assert_eq!(s.focus, canvas_name(3));
        s.handle(Action::WindowOnly);
        assert_eq!(s.tab.order(), vec![3]);
        assert!(s.component_calls.iter().any(|(n, _, _)| n == "tree.close"), "<C-w>o는 세션 트리도 닫는다");
        // 대화는 숨었지만 지금 세션은 그대로, Tab 차례에는 canvas window
        assert_eq!(s.session_id, "s1");
        assert!(s.focus_order().contains(&canvas_name(3)));
        assert!(!s.focus_order().contains(&WinName::TRANSCRIPT));
        // 마지막 window를 닫으면 탭이 welcome으로 (buffer 목록도 비운다), 포커스는 welcome window (`transcript`)
        let e = s.handle(Action::WindowClose);
        assert!(matches!(&e, Some(Effect::AttachSession { id, focus: Some(WinName::TRANSCRIPT) }) if id.is_empty()), "{e:?}");
        assert!(s.tab.welcome() && s.tab.list.is_empty());
        assert_eq!(s.tab.wins.len(), 1);
        assert_eq!(s.tab.wins[0].buf, Buf::Welcome);
    }

    fn long_doc(dir: &std::path::Path) -> PathBuf {
        let text: String = (1..=60).map(|i| format!("줄 {i} 내용\n\n")).collect();
        doc(dir, "long.md", &text)
    }

    /// canvas window에서 넘기기·찾기·복사는 그 window의 글에 (대화 창을 움직이지 않는다)
    #[test]
    fn canvas_scroll_search_and_copy_stay_in_the_canvas() {
        let dir = crate::testdir::TestDir::new("bufwin");
        let p = long_doc(&dir);
        let mut s = fresh(&dir);
        s.set_focus(WinName::TRANSCRIPT);
        s.open_canvas(p.clone(), Where::Right);
        let c = canvas_name(2);
        crate::view::screen(&mut s, 80, 20);
        s.wins.view_mut(WinName::TRANSCRIPT).top = 0;
        // 글자 커서 없는 조작 (normal 조작의 canvas 키): 줄·쪽 넘기기
        s.handle(Action::Edit(crate::edit::Cmd::ScrollLineDown));
        s.handle(Action::Edit(crate::edit::Cmd::ScrollPageDown));
        crate::view::screen(&mut s, 80, 20);
        assert!(s.wins.view(c).top > 1, "canvas가 넘어간다: {}", s.wins.view(c).top);
        assert_eq!(s.wins.view(WinName::TRANSCRIPT).top, 0, "대화 창은 그대로");
        // 찾기 (n): canvas 글에서
        s.vi_normal = true;
        s.handle(Action::Motion(Motion::FirstLine));
        let pat = crate::search::Pattern::word("줄 42", false, s.search_opts);
        s.last_search = Some(crate::search::LastSearch { pattern: pat, backward: false });
        s.handle(Action::SearchNext);
        assert!(cursor_row_text(&s).contains("줄 42"), "{}", cursor_row_text(&s));
        assert_eq!(s.found.map(|f| f.total), Some(1));
        // 마크·뛰기 목록은 세션의 대화 것이라 canvas의 뛰기는 남기지 않는다
        assert!(s.marks.jumps.list.is_empty() && s.marks.context.is_none());
        // 작업 과정 숨김 켜고 끄기는 대화 창 본문 버퍼만 다시 만든다 (canvas 글은 그대로)
        s.handle(Action::TranscriptToggleWork);
        assert!(s.body.text().contains("줄 42"), "canvas 본문 버퍼가 그대로");
    }

    /// 대화로 뛰는 동작·지금 세션 다시 보이기: 대화를 보이는 window가 없으면 지금 window가, 크게 보기면 풀린다
    #[test]
    fn conversation_comes_back_and_zoom_ends() {
        let dir = crate::testdir::TestDir::new("bufwin");
        let p = doc(&dir, "a.md", "가\n");
        let mut s = fresh(&dir);
        s.set_focus(WinName::TRANSCRIPT);
        s.open_canvas(p.clone(), Where::Right);
        s.handle(Action::WindowMaximize);
        assert_eq!(s.tab.shown(), vec![2]);
        assert!(!s.tab.session_shown());
        s.show_conversation();
        assert!(s.tab.session_shown(), "크게 보기를 그만둔다");
        s.set_focus(canvas_name(2));
        s.handle(Action::WindowOnly);
        assert_eq!(s.tab.session_win(), None);
        s.show_conversation();
        assert_eq!(s.tab.session_win(), Some(2), "지금 window가 대화를");
        assert_eq!(s.focus, WinName::TRANSCRIPT, "이름이 바뀐 window로 포커스");
    }

    /// canvas window의 gx: 상대 경로는 그 파일의 폴더에서. 마크(세션의 대화 것)는 canvas에서 쓰지 않는다
    #[test]
    fn canvas_relative_paths_and_no_marks() {
        let dir = crate::testdir::TestDir::new("bufwin");
        std::fs::create_dir_all(canvas_dir(&dir).join("sub")).unwrap();
        std::fs::write(canvas_dir(&dir).join("sub/b.md"), "나\n").unwrap();
        let p = doc(&dir, "a.md", "참고 sub/b.md 를 본다\n");
        let mut s = fresh(&dir);
        s.set_focus(WinName::TRANSCRIPT);
        s.open_canvas(p, Where::Right);
        crate::view::screen(&mut s, 80, 20);
        s.vi_normal = true;
        let at = s.body.text().find("sub/b.md").unwrap();
        s.body.jump_to(at + 2);
        let e = s.open_under_cursor();
        let want = canvas_dir(&dir).join("sub/b.md").to_string_lossy().into_owned();
        assert!(matches!(&e, Some(Effect::Open(t)) if *t == want), "{e:?}");
        assert!(s.mark_motion(Action::MarkJump, 'a').is_none());
        assert!(s.marks_which_key("'").is_none());
    }
}

#[cfg(test)]
mod gf_tests {
    use super::*;
    use crate::splits::canvas_name;

    /// gf: canvas 안 Markdown 링크는 그 파일의 폴더에서 (링크 글 위에서도), 그 window에
    #[test]
    fn gf_on_a_canvas_link_opens_it_in_that_window() {
        let dir = crate::testdir::TestDir::new("bufwin");
        let c = super::tests::canvas_dir(&dir);
        std::fs::create_dir_all(c.join("docs")).unwrap();
        std::fs::write(c.join("docs/next.md"), "# 다음 문서\n\n이어지는 글\n").unwrap();
        std::fs::write(c.join("docs/guide.md"), "# 안내 문서\n\n[다음 문서](next.md) 로 간다\n").unwrap();
        let mut s = UiState::new("s1".into(), dir.display().to_string(), None);
        s.set_focus(WinName::TRANSCRIPT);
        s.open_canvas(c.join("docs/guide.md"), Where::Right);
        crate::view::screen(&mut s, 80, 20);
        s.vi_normal = true;
        let at = s.body.text().find("다음 문서").unwrap();
        s.body.jump_to(at);
        let want = std::fs::canonicalize(c.join("docs/next.md")).unwrap();
        assert_eq!(s.path_under_cursor().map(|p| std::fs::canonicalize(p).unwrap()), Some(want.clone()), "{:?}", s.body.text());
        assert!(s.handle(Action::OpenFile).is_none());
        assert_eq!(s.focus, canvas_name(2), "canvas window에서는 그 window에");
        assert_eq!(s.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Canvas(want)));
    }
}

#[cfg(test)]
mod gf_more_tests {
    use super::*;

    /// 세션 폴더 `dir`, 캔버스 `docs/c.md`를 오른쪽 window에
    fn canvas_with(dir: &std::path::Path, text: &str) -> UiState {
        let c = super::tests::canvas_dir(dir);
        std::fs::write(c.join("docs/c.md"), text).unwrap();
        let mut s = UiState::new("s1".into(), dir.display().to_string(), None);
        s.set_focus(WinName::TRANSCRIPT);
        s.open_canvas(c.join("docs/c.md"), Where::Right);
        crate::view::screen(&mut s, 80, 20);
        s.vi_normal = true;
        s
    }

    /// gf: `./`·`../`·`경로:줄`, 캔버스가 아니면(.md가 아니다·캔버스 폴더 밖·밖을 가리키는 링크)·없는 파일·경로가 없으면 읽지 않고 알리기만,
    /// <C-w>f는 아래로
    #[test]
    fn gf_paths_and_notices() {
        let dir = crate::testdir::TestDir::new("bufwin");
        let c = super::tests::canvas_dir(&dir);
        std::fs::create_dir_all(c.join("docs")).unwrap();
        std::fs::write(c.join("top.md"), "# 위\n").unwrap();
        std::fs::write(c.join("docs/a.md"), "# 가\n").unwrap();
        std::fs::write(c.join("docs/x.txt"), "x\n").unwrap();
        std::fs::write(dir.join("README.md"), "# 프로젝트\n").unwrap();
        std::os::unix::fs::symlink(dir.join("README.md"), c.join("docs/link.md")).unwrap();
        let mut s = canvas_with(&dir, "보기 ./a.md 와 ../top.md:12 와 x.txt 와 ../../../README.md 와 link.md 와 없는/n.md 끝\n");
        let at = |s: &mut UiState, w: &str| {
            let i = s.body.text().find(w).unwrap();
            s.body.jump_to(i + 1);
        };
        at(&mut s, "./a.md");
        assert_eq!(s.path_under_cursor().map(|p| p.ends_with("docs/./a.md") || p.ends_with("docs/a.md")), Some(true), "{:?}", s.path_under_cursor());
        at(&mut s, "../top.md");
        assert!(s.path_under_cursor().is_some_and(|p| std::fs::canonicalize(p).unwrap() == std::fs::canonicalize(c.join("top.md")).unwrap()));
        let before = s.tab.list.len();
        for w in ["x.txt", "../../../README.md", "link.md"] {
            at(&mut s, w);
            assert!(s.handle(Action::OpenFile).is_none());
            assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("캔버스가 아니라")), "{w}: {:?}", s.notice);
            s.notice = None;
        }
        assert_eq!(s.tab.list.len(), before, "캔버스가 아니면 buffer로 읽지 않는다");
        at(&mut s, "없는/n.md");
        s.handle(Action::OpenFile);
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("그런 파일이 없다")), "{:?}", s.notice);
        at(&mut s, "끝");
        s.handle(Action::OpenFile);
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("경로가 없다")), "{:?}", s.notice);
        // <C-w>f: 아래로 나눠서 (새 window로 포커스)
        at(&mut s, "./a.md");
        s.handle(Action::OpenFileSplit);
        assert_eq!(s.tab.order(), vec![1, 2, 3]);
        assert!(matches!(&s.tab.root, crate::splits::Split::Node(Dir::Row, kids) if matches!(&kids[1].0, crate::splits::Split::Node(Dir::Col, _))));
        assert_eq!(s.focus, crate::splits::canvas_name(3));
    }

    /// gf: 글자 커서가 없는 대화 창(블록 단위)에서는 고른 도구 블록(Write·Edit)의 파일
    #[test]
    fn gf_on_a_write_tool_block() {
        let dir = crate::testdir::TestDir::new("bufwin");
        let c = super::tests::canvas_dir(&dir);
        std::fs::create_dir_all(c.join("docs")).unwrap();
        std::fs::write(c.join("docs/plan.md"), "# 계획\n").unwrap();
        let mut s = UiState::new("s1".into(), dir.display().to_string(), None);
        let mut t = crate::model::ToolItem::new("t1".into(), "Write".into());
        t.raw_input = Some(serde_json::json!({ "file_path": c.join("docs/plan.md").display().to_string(), "content": "# 계획\n" }));
        s.transcript.items.push(crate::model::Item::Tool(t));
        s.selected = 0;
        s.set_focus(WinName::TRANSCRIPT);
        assert!(s.handle(Action::OpenFile).is_none());
        assert_eq!(s.focus, crate::splits::canvas_name(2), "대화 window에서는 오른쪽에 나눠서");
        assert!(s.tab.list.contains(&Buf::Canvas(std::fs::canonicalize(c.join("docs/plan.md")).unwrap())));
    }
}
