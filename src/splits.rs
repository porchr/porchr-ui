//! 탭 안의 window 나눔과 buffer 목록 (porchr#46). 배치 플러그인이 돌려준 나무의 `transcript` 자리를 엔진이 이 나눔으로 푼다.
//!
//! - **buffer:** 목록에 드는 볼 것. session buffer(porchr 세션 하나)와 canvas buffer(Markdown 파일 하나, 읽기 전용)를 똑같이 다룬다.
//!   목록은 탭마다 따로다 (nvim과 달리 porchr는 buffer에서 글을 고치지 않는다)
//! - **window:** buffer 하나를 보이는 가장 작은 단위. 종류가 없다 (종류는 buffer가 갖는다). window마다 buffer가 따로다 (nvim처럼, porchr#52):
//!   나누면 새 window는 나눈 window의 buffer를 보이고, buffer 동작은 그 window만 바꾼다. 한 탭에 다른 세션을 보이는 window를 나란히 둘 수
//!   있고 같은 세션을 여러 window에 보일 수도 있다 (porchr#51). session buffer를 보이는 window(session window) 가운데 마지막으로 포커스가
//!   있던 것(**lead**)의 이름이 `transcript`이고 나머지는 `transcript.<번호>`, canvas를 보이는 window는 `canvas.<번호>`. 엔진은 lead의 보기
//!   (스크롤·글자 커서·고른 블록)를 지금 상태로 쓰고 다른 session window의 것은 따로 둔다 (sessionwin.rs `SessionView`)
//! - **탭의 지금 세션:** lead가 보이는 세션 (입력창이 보내는 곳). 포커스가 다른 세션의 window로 가면 그 세션이 된다. lead가 없으면(대화를
//!   보이는 window가 없다) 그 탭에서 마지막으로 보인 session buffer (목록에 있는 동안): 화면에 보이지 않아도 입력창은 그리로 간다.
//!   지금 세션이 없으면 **welcome 상태**다 (빈 글 ""): 세션 없이 켰을 때, 목록의 마지막 세션을 뺐을 때, 마지막 window를 닫았을 때
//! - **welcome buffer:** 목록에 들지 않는 특별 buffer (짧은 사용 안내, 화면 플러그인이 그린다). 보일 것이 없는 마지막 window가 보인다.
//!   대화 자리라서 session window처럼 이름을 받는다 (`transcript`): welcome window는 탭에 지금 세션이 없을 때만 있고, 세션을 열면 그 window가
//!   세션을 보인다
//! - **시작 화면 buffer:** 목록에 들지 않는 특별 buffer (porchr#79). porchr-ui를 세션 없이 켰을 때 첫 탭의 window 하나가 보인다 (제목과 한
//!   글자 키 메뉴, 화면 플러그인이 그린다). 대화 자리가 아니라서 이름은 `start`이고 그 window가 지금 window인 동안 입력창이 없다. 그 탭에 세션을
//!   열면 welcome window처럼 그 window가 세션을 보이고 (시작 화면은 닫힌다), 나누면 새 window는 welcome이다 (시작 화면은 탭에 하나)
//!
//! - **탭:** window 나눔과 그 배치, buffer 목록, 지금 세션을 탭마다 따로 갖는다 (`TabRing`: 지금 탭 밖의 탭들). window 번호는 탭들이 같이
//!   센다 (canvas window 이름 `canvas.<번호>`와 그 본문 버퍼가 탭 사이에 겹치지 않게)
//!
//! 이 파일은 상태만 바꾸고 무엇을 해야 하는지(세션 붙기, 포커스)를 돌려준다. 그것을 하는 것은 state.rs·app.rs다.

use crate::layout::Dir;
use crate::wins::WinName;
use ratatui::layout::Rect;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

/// 다음 window·탭 번호 (한 porchr-ui의 탭들이 같이 센다)
#[derive(Debug)]
struct Ids {
    win: Cell<u32>,
    tab: Cell<u32>,
}

impl Ids {
    fn take(c: &Cell<u32>) -> u32 {
        let n = c.get();
        c.set(n + 1);
        n
    }
}

/// 목록에 드는 buffer
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Buf {
    Session(String),
    Canvas(PathBuf),
    /// 목록에 들지 않는다: 보일 것이 없는 window (탭에 지금 세션이 없을 때)
    Welcome,
    /// 목록에 들지 않는다: 시작 화면 (세션 없이 켰을 때 첫 탭, porchr#79)
    Start,
}

impl Buf {
    pub fn kind(&self) -> &'static str {
        match self {
            Buf::Session(_) => "session",
            Buf::Canvas(_) => "canvas",
            Buf::Welcome => "welcome",
            Buf::Start => "start",
        }
    }

    pub fn session(&self) -> Option<&str> {
        match self {
            Buf::Session(s) => Some(s),
            _ => None,
        }
    }

    /// 대화 자리 buffer (session·welcome): 그 window는 session window (이름이 `transcript`·`transcript.<번호>`)
    pub fn convo(&self) -> bool {
        matches!(self, Buf::Session(_) | Buf::Welcome)
    }

    /// 목록에 들지 않는 buffer (welcome·시작 화면): 돌아갈 buffer도 아니다
    pub fn unlisted(&self) -> bool {
        matches!(self, Buf::Welcome | Buf::Start)
    }
}

#[derive(Debug, Clone)]
pub struct Window {
    pub id: u32,
    pub buf: Buf,
    /// 이 window가 앞서 보인 buffer (뒤가 최근). 목록에서 빼면 바로 전 것으로 돌아간다, `buffer.other`. 목록에서 뺀 buffer도 남는다
    /// (nvim `:bdelete` 뒤의 `#`처럼): 지운 세션·없어진 파일만 빠진다 (`wipe`)
    pub hist: Vec<Buf>,
    /// 바로 전 buffer가 지운 세션·없어진 파일이었다 (`wipe`): 그 앞 기록으로 넘어가지 않고 `buffer.other`는 알리기만 (nvim `:bwipeout`
    /// 뒤의 `#`처럼). 이 window가 다른 buffer를 보이면 풀린다
    pub alt_wiped: bool,
}

/// window 나눔 나무. `Node`의 수는 크기 비율 (고르게 하면 그 갈래의 window 수, 크기를 바꾸면 칸 수)
#[derive(Debug, Clone, PartialEq)]
pub enum Split {
    Leaf(u32),
    Node(Dir, Vec<(Split, u32)>),
}

/// 나눈 window 사이 줄 (세로 나누기는 `─`, 가로 나누기는 `│`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sep {
    pub rect: Rect,
    /// `│` (가로로 늘어선 window 사이)
    pub vertical: bool,
}

/// 무엇을 해야 하나 (buffer·window를 바꾼 뒤)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// 탭의 지금 세션이 바뀌었다: 그 세션에 붙는다. 빈 글이면 세션을 떠나 welcome 상태로
    pub attach: Option<String>,
    /// 이 window로 포커스를 옮긴다
    pub focus: Option<u32>,
}

/// 하지 못한 까닭 (알린다)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refuse {
    /// 탭의 마지막 window는 `close`로 닫지 않는다: 부른 쪽이 탭을 welcome으로 (`reset`)
    LastWindow,
    /// 목록에 그 buffer가 없다
    NotListed,
}

#[derive(Debug, Clone)]
pub struct Tab {
    /// 탭 번호 (한 porchr-ui 안에서 다시 쓰지 않는다: 차례가 바뀌어도 같다, `porchr.tabs()`의 `id`)
    pub id: u32,
    pub root: Split,
    pub wins: Vec<Window>,
    /// buffer 목록 (연 차례, `[B` `]B`로 바꾼다)
    pub list: Vec<Buf>,
    /// 지금 window (마지막으로 포커스가 있던 window)
    pub cur: u32,
    /// 탭의 지금 세션 (없으면 빈 글: welcome 상태)
    pub session: String,
    /// 보인 차례의 세션 (뒤가 최근): 지금 세션을 목록에서 빼면 그 앞 것이 지금 세션
    seen: Vec<String>,
    /// 목록에서 뺀 buffer와 뺄 때의 목록 자리: `buffer.other`가 다시 넣을 때 그 자리로 (nvim `:ls` 차례처럼, `relist`)
    gone: Vec<(Buf, usize)>,
    /// 크게 보기 (`window.maximize`): 이 window만 가운데 자리 전체에 보인다
    pub zoom: Option<u32>,
    /// 이 탭을 떠날 때 포커스가 있던 창 (돌아오면 그 창이 아직 있으면 거기로)
    pub focus: Option<WinName>,
    /// porchr가 에이전트가 쓴 캔버스를 띄우려고 나눈 window와 거기 넣은 캔버스 (`porchr.opt.canvas_open = "split"`): 그 window가 남아
    /// 그 캔버스를 보이면 다음 캔버스도 이 window에 (캔버스마다 또 나누지 않는다). 사용자가 그 window에 다른 것을 열었으면 다시 쓰지 않는다
    pub auto_canvas: Option<(u32, PathBuf)>,
    /// ui-snapshot에서 되살린 탭이고 남길 때 세션 트리가 열려 있었다 (porchr#79): 이 탭에 처음 들어오면 엔진이 화면 플러그인의 `tree.show`를
    /// 부르고 끈다
    pub reopen_tree: bool,
    /// 마지막으로 포커스가 있던 session window (이름이 `transcript`, [`Tab::lead`]: 대화 자리 window가 아니게 되면 나무 차례로 첫 것)
    lead: u32,
    ids: Rc<Ids>,
}

impl Tab {
    /// 세션 하나를 보이는 첫 탭 (탭 번호 1, window 번호 1부터). 빈 글이면 welcome window 하나 (빈 목록)
    pub fn new(session: &str) -> Tab {
        Tab::make(session, 1, 1, Rc::new(Ids { win: Cell::new(2), tab: Cell::new(2) }))
    }

    /// 시작 화면을 보이는 첫 탭 (porchr-ui를 세션 없이 켰다, porchr#79): window 하나, 빈 목록, 지금 세션 없음
    pub fn start() -> Tab {
        let mut t = Tab::new("");
        t.wins[0].buf = Buf::Start;
        t
    }

    /// 같은 porchr-ui의 새 탭 (번호를 이어 센다): 세션 하나를 보이거나, 빈 글이면 welcome
    pub fn sibling(&self, session: &str) -> Tab {
        let id = Ids::take(&self.ids.tab);
        let win = Ids::take(&self.ids.win);
        Tab::make(session, id, win, self.ids.clone())
    }

    fn make(session: &str, id: u32, win: u32, ids: Rc<Ids>) -> Tab {
        let (buf, list, seen) = if session.is_empty() {
            (Buf::Welcome, vec![], vec![])
        } else {
            (Buf::Session(session.to_string()), vec![Buf::Session(session.to_string())], vec![session.to_string()])
        };
        Tab { id, root: Split::Leaf(win), wins: vec![Window { id: win, buf, hist: vec![], alt_wiped: false }], list, cur: win, session: session.to_string(), seen, gone: vec![], zoom: None, focus: None, auto_canvas: None, reopen_tree: false, lead: win, ids }
    }

    /// ui-snapshot에서 되살린 탭 (porchr#79, snapshot.rs): 같은 porchr-ui의 번호를 이어 센다. `root`·`cur`·`zoom`의 window 번호는 `wins`의
    /// 것(남길 때의 번호)이고 새 번호로 바꾼다. 보일 수 없는 window(buffer가 None: 지운 세션·없어진 캔버스)는 나무에서 뺀다. window가 하나도
    /// 남지 않으면 목록의 첫 buffer를 보이는 window 하나, 목록도 비었으면 None. 지금 세션은 lead(지금 window가 대화 자리면 그것, 아니면 나무
    /// 차례로 첫 대화 자리 window)의 세션, 없으면 목록의 마지막 세션
    pub fn rebuilt(&self, root: &Split, wins: &[(u32, Option<Buf>)], list: Vec<Buf>, cur: u32, zoom: Option<u32>) -> Option<Tab> {
        fn prune(s: &Split, keep: &dyn Fn(u32) -> bool) -> Option<Split> {
            match s {
                Split::Leaf(id) => keep(*id).then_some(Split::Leaf(*id)),
                Split::Node(d, kids) => {
                    let mut left: Vec<(Split, u32)> = kids.iter().filter_map(|(k, w)| prune(k, keep).map(|k| (k, (*w).max(1)))).collect();
                    match left.len() {
                        0 => None,
                        1 => left.pop().map(|(k, _)| k),
                        _ => Some(Split::Node(*d, left)),
                    }
                }
            }
        }
        fn renum(s: &mut Split, map: &[(u32, u32)]) {
            match s {
                Split::Leaf(id) => {
                    if let Some((_, n)) = map.iter().find(|(o, _)| o == id) {
                        *id = *n;
                    }
                }
                Split::Node(_, kids) => kids.iter_mut().for_each(|(k, _)| renum(k, map)),
            }
        }
        let buf_of = |id: u32| wins.iter().find(|(w, _)| *w == id).and_then(|(_, b)| b.clone());
        // 나무에 한 번만 (고친 파일에 같은 번호가 둘이면 뒤의 것은 뺀다)
        let seen_ids = std::cell::RefCell::new(Vec::<u32>::new());
        let keep = |id: u32| {
            let mut seen = seen_ids.borrow_mut();
            let first = !seen.contains(&id);
            seen.push(id);
            first && buf_of(id).is_some()
        };
        let mut root = match prune(root, &keep) {
            Some(r) => r,
            None => {
                let first = list.first()?.clone();
                let id = Ids::take(&self.ids.win);
                let mut t = Tab { id: Ids::take(&self.ids.tab), root: Split::Leaf(id), wins: vec![Window { id, buf: first, hist: vec![], alt_wiped: false }], list: vec![], cur: id, session: String::new(), seen: vec![], gone: vec![], zoom: None, focus: None, auto_canvas: None, reopen_tree: false, lead: id, ids: self.ids.clone() };
                t.restore_list(list);
                return Some(t);
            }
        };
        let mut order = vec![];
        fn walk(s: &Split, out: &mut Vec<u32>) {
            match s {
                Split::Leaf(id) => out.push(*id),
                Split::Node(_, kids) => kids.iter().for_each(|(k, _)| walk(k, out)),
            }
        }
        walk(&root, &mut order);
        let mut map: Vec<(u32, u32)> = vec![];
        let mut new_wins = vec![];
        for old in order {
            let id = Ids::take(&self.ids.win);
            map.push((old, id));
            new_wins.push(Window { id, buf: buf_of(old)?, hist: vec![], alt_wiped: false });
        }
        renum(&mut root, &map);
        flatten(&mut root);
        let mapped = |o: u32| map.iter().find(|(x, _)| *x == o).map(|(_, n)| *n);
        let first = new_wins.first()?.id;
        let cur = mapped(cur).unwrap_or(first);
        let mut t = Tab { id: Ids::take(&self.ids.tab), root, wins: new_wins, list: vec![], cur, session: String::new(), seen: vec![], gone: vec![], zoom: zoom.and_then(mapped), focus: None, auto_canvas: None, reopen_tree: false, lead: cur, ids: self.ids.clone() };
        t.restore_list(list);
        Some(t)
    }

    /// 되살린 탭의 목록·보인 차례·지금 세션 ([`Tab::rebuilt`]): 목록 차례로 보였다고 치고, window가 보이는 buffer도 목록에 넣는다. 지금 세션은
    /// lead의 세션 (없으면 목록의 마지막 세션)
    fn restore_list(&mut self, list: Vec<Buf>) {
        for b in &list {
            self.list_add(b);
        }
        let shown: Vec<Buf> = self.order().into_iter().filter_map(|id| self.win(id).map(|w| w.buf.clone())).collect();
        for b in &shown {
            self.list_add(b);
        }
        self.seen = self.list.iter().filter_map(|b| b.session().map(String::from)).collect();
        if let Some(l) = self.lead() {
            self.lead = l;
        }
        match self.lead().and_then(|l| self.win(l)).and_then(|w| w.buf.session().map(String::from)) {
            Some(s) => self.see(&s),
            None => {
                if let Some(s) = self.seen.last().cloned() {
                    self.session = s;
                }
            }
        }
    }

    /// 탭을 welcome으로 (마지막 window를 닫았다: 새 탭과 같다). window 번호는 이어 센다
    pub fn reset(&mut self) {
        let id = Ids::take(&self.ids.win);
        self.root = Split::Leaf(id);
        self.wins = vec![Window { id, buf: Buf::Welcome, hist: vec![], alt_wiped: false }];
        self.list.clear();
        self.cur = id;
        self.lead = id;
        self.session.clear();
        self.seen.clear();
        self.gone.clear();
        self.zoom = None;
        self.auto_canvas = None;
    }

    /// 지금 세션이 없다 (welcome 상태)
    pub fn welcome(&self) -> bool {
        self.session.is_empty()
    }

    pub fn win(&self, id: u32) -> Option<&Window> {
        self.wins.iter().find(|w| w.id == id)
    }

    fn win_mut(&mut self, id: u32) -> Option<&mut Window> {
        self.wins.iter_mut().find(|w| w.id == id)
    }

    /// window의 이름: session·welcome buffer를 보이면 lead는 `transcript`, 다른 것은 `transcript.<번호>`, canvas면 `canvas.<번호>`, 시작 화면이면
    /// `start` (탭에 하나)
    pub fn name_of(&self, id: u32) -> Option<WinName> {
        self.win(id).map(|w| match w.buf {
            Buf::Session(_) | Buf::Welcome if self.lead() == Some(id) => WinName::TRANSCRIPT,
            Buf::Session(_) | Buf::Welcome => session_name(id),
            Buf::Canvas(_) => canvas_name(id),
            Buf::Start => WinName::START,
        })
    }

    /// 이름 → window
    pub fn id_of(&self, name: WinName) -> Option<u32> {
        if name == WinName::TRANSCRIPT {
            return self.lead();
        }
        if name == WinName::START {
            return self.start_win();
        }
        if let Some(id) = session_id(name) {
            return self.win(id).filter(|w| w.buf.convo() && self.lead() != Some(id)).map(|w| w.id);
        }
        let id = canvas_id(name)?;
        self.win(id).filter(|w| matches!(w.buf, Buf::Canvas(_))).map(|w| w.id)
    }

    /// lead (이름이 `transcript`인 session window): 마지막으로 포커스가 있던 대화 자리 window, 그것이 없어졌으면 나무 차례로 첫 대화 자리
    /// window. 대화 자리 window가 없으면 None
    pub fn lead(&self) -> Option<u32> {
        if self.win(self.lead).is_some_and(|w| w.buf.convo()) {
            return Some(self.lead);
        }
        self.order().into_iter().find(|id| self.win(*id).is_some_and(|w| w.buf.convo()))
    }

    /// 대화 자리 window 모두 (session·welcome을 보이는 것, 나무 차례)
    pub fn convo_wins(&self) -> Vec<u32> {
        self.order().into_iter().filter(|id| self.win(*id).is_some_and(|w| w.buf.convo())).collect()
    }

    /// session buffer를 보이는 window (lead)
    pub fn session_win(&self) -> Option<u32> {
        self.lead().filter(|id| self.win(*id).is_some_and(|w| matches!(w.buf, Buf::Session(_))))
    }

    /// welcome을 보이는 window (lead)
    pub fn welcome_win(&self) -> Option<u32> {
        self.lead().filter(|id| self.win(*id).is_some_and(|w| w.buf == Buf::Welcome))
    }

    /// 시작 화면을 보이는 window (porchr#79)
    pub fn start_win(&self) -> Option<u32> {
        self.wins.iter().find(|w| w.buf == Buf::Start).map(|w| w.id)
    }

    /// 지금 window가 시작 화면이다 (입력창이 없다)
    pub fn start_cur(&self) -> bool {
        self.win(self.cur).is_some_and(|w| w.buf == Buf::Start)
    }

    /// 시작 화면을 welcome으로 (시작 화면에서 연 `$EDITOR`에 쓴 글을 입력창에 보일 때). 시작 화면이 없으면 false
    pub fn start_to_welcome(&mut self) -> bool {
        let Some(id) = self.start_win() else { return false };
        if let Some(w) = self.win_mut(id) {
            w.buf = Buf::Welcome;
        }
        self.lead = id;
        self.cur = id;
        true
    }

    /// 지금 세션이 화면에 보이나 (그 세션을 보이는 window가 있다: 크게 보기로 숨지 않은)
    pub fn session_shown(&self) -> bool {
        let cur = Buf::Session(self.session.clone());
        !self.session.is_empty() && self.shown().iter().any(|id| self.win(*id).is_some_and(|w| w.buf == cur))
    }

    /// window가 보이는 세션들 (나무 차례, 겹치지 않게). 보이는 세션마다 엔진이 상태와 구독을 든다 (porchr#52)
    pub fn sessions_shown(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for id in self.order() {
            if let Some(Buf::Session(s)) = self.win(id).map(|w| &w.buf) {
                if !out.contains(s) {
                    out.push(s.clone());
                }
            }
        }
        out
    }

    /// window `id`가 보이는 세션 (welcome이면 빈 글, canvas·시작 화면이면 None)
    pub fn session_of(&self, id: u32) -> Option<&str> {
        match &self.win(id)?.buf {
            Buf::Session(s) => Some(s),
            Buf::Welcome => Some(""),
            Buf::Canvas(_) | Buf::Start => None,
        }
    }

    /// 지금 세션을 lead가 보이는 세션으로 (lead가 닫혀 자리를 받은 window, 크게 보기만 남긴 window …): 탭의 지금 세션은 입력창이 보내는 곳이라
    /// lead와 어긋나지 않게
    fn follow_lead(&mut self) {
        if let Some(Buf::Session(s)) = self.lead().and_then(|l| self.win(l)).map(|w| w.buf.clone()) {
            if s != self.session {
                self.see(&s);
            }
        }
    }

    /// 나무 차례의 window (위·왼쪽부터)
    pub fn order(&self) -> Vec<u32> {
        fn walk(s: &Split, out: &mut Vec<u32>) {
            match s {
                Split::Leaf(id) => out.push(*id),
                Split::Node(_, kids) => kids.iter().for_each(|(k, _)| walk(k, out)),
            }
        }
        let mut v = vec![];
        walk(&self.root, &mut v);
        v
    }

    /// 보이는 window (크게 보기면 그 하나)
    pub fn shown(&self) -> Vec<u32> {
        match self.zoom {
            Some(z) => vec![z],
            None => self.order(),
        }
    }

    /// 이 탭에서 보인 세션 가운데 목록에 있는 것 (최근 것부터)
    pub fn recent_sessions(&self) -> impl Iterator<Item = &str> {
        self.seen.iter().rev().filter(|s| self.list.contains(&Buf::Session((*s).clone()))).map(String::as_str)
    }

    /// 지금 window가 포커스를 받았다 (session window면 그것이 lead: 이름이 `transcript`, 탭의 지금 세션이 그 window의 세션, porchr#52)
    pub fn note_cur(&mut self, id: u32) {
        let Some(w) = self.win(id) else { return };
        let buf = w.buf.clone();
        if buf.convo() {
            self.lead = id;
        }
        if let Buf::Session(s) = buf {
            if s != self.session {
                self.see(&s);
            }
        }
        self.cur = id;
    }

    fn see(&mut self, s: &str) {
        self.seen.retain(|x| x != s);
        self.seen.push(s.to_string());
        self.session = s.to_string();
    }

    fn list_add(&mut self, b: &Buf) {
        if !b.unlisted() && !self.list.contains(b) {
            self.list.push(b.clone());
            self.gone.retain(|(x, _)| x != b);
        }
    }

    /// 목록에서 뺀 buffer를 뺄 때의 자리에 다시 넣는다 (`buffer.other`). 그 사이 목록이 줄었으면 끝을 넘지 않게, 뺀 적이 없으면 끝에
    pub fn relist(&mut self, b: &Buf) {
        if b.unlisted() || self.list.contains(b) {
            return;
        }
        let at = self.gone.iter().find(|(x, _)| x == b).map(|(_, i)| *i).unwrap_or(self.list.len());
        self.list.insert(at.min(self.list.len()), b.clone());
        self.gone.retain(|(x, _)| x != b);
    }

    /// 지운 세션·없어진 파일: 목록 밖의 기록(window마다 바로 전 buffer, 뺀 자리)에서도 지운다 (nvim `:bwipeout`)
    pub fn wipe(&mut self, b: &Buf) {
        for w in &mut self.wins {
            if w.hist.iter().rev().find(|x| **x != w.buf) == Some(b) {
                w.alt_wiped = true;
            }
            w.hist.retain(|x| x != b);
        }
        self.gone.retain(|(x, _)| x != b);
    }

    /// 목록 끝에 넣기만 한다 (보이지 않는다: 에이전트가 띄운 sub, `porchr.opt.buffer_subs`)
    pub fn list_push(&mut self, b: Buf) {
        self.list_add(&b);
    }

    /// window `id`가 `b`를 보인다 (목록에 없으면 끝에 넣는다). 그 window만 바뀐다 (nvim `:b`, porchr#52). session buffer면 그 window가 lead,
    /// 그 세션이 탭의 지금 세션이 된다 (입력창이 보내는 곳). welcome window는 탭에 지금 세션이 없을 때만 있어서 세션을 열면 그 window들도
    /// 그 세션을 보인다
    pub fn show(&mut self, id: u32, b: Buf) -> Outcome {
        self.list_add(&b);
        let mut out = Outcome::default();
        let before = self.session.clone();
        let mut targets = vec![id];
        if let Buf::Session(s) = &b {
            self.see(s);
            // welcome·시작 화면 window도 그 세션을 보인다 (세션을 열면 시작 화면은 닫힌다, porchr#79)
            targets.extend(self.wins.iter().filter(|w| w.buf.unlisted() && w.id != id).map(|w| w.id));
            if self.win(id).is_some() {
                self.lead = id;
            }
        }
        // 크게 보던 window가 아닌 window가 바뀌면 크게 보기를 그만둔다 (바뀐 것이 보이게)
        if self.zoom.is_some_and(|z| !targets.contains(&z)) {
            self.zoom = None;
        }
        for t in targets {
            if let Some(w) = self.win_mut(t) {
                if w.buf != b {
                    let old = std::mem::replace(&mut w.buf, b.clone());
                    w.alt_wiped = false;
                    // welcome·시작 화면은 돌아갈 buffer가 아니다
                    if !old.unlisted() {
                        w.hist.retain(|x| *x != old);
                        w.hist.push(old);
                    }
                }
            }
        }
        // lead가 canvas를 보이게 되었으면 다른 session window가 lead: 지금 세션은 그 window의 세션
        self.follow_lead();
        if self.session != before {
            out.attach = Some(self.session.clone());
        }
        out
    }

    /// lead를 지금 것으로 굳힌다 (마지막으로 포커스가 있던 대화 자리 window가 없어져 나무 차례로 정해진 lead): 그 앞에 다른 세션의 window를
    /// 끼워 넣어도 입력창이 보내는 세션이 바뀌지 않게 (에이전트의 청, porchr#53)
    pub fn pin_lead(&mut self) {
        if let Some(id) = self.lead() {
            self.lead = id;
        }
    }

    /// window `id`가 `b`를 보인다 ([`Tab::show`]와 달리 lead·탭의 지금 세션·지금 window는 그대로: 에이전트의 청, porchr#53). lead에는 부르지
    /// 않는다. 크게 보던 window가 따로 있으면 크게 보기를 그만둔다 (바뀐 것이 보이게)
    pub fn put(&mut self, id: u32, b: Buf) {
        self.list_add(&b);
        if self.zoom.is_some_and(|z| z != id) {
            self.zoom = None;
        }
        let Some(w) = self.win_mut(id).filter(|w| w.buf != b) else { return };
        let old = std::mem::replace(&mut w.buf, b);
        w.alt_wiped = false;
        if !old.unlisted() {
            w.hist.retain(|x| *x != old);
            w.hist.push(old);
        }
    }

    /// 다른 곳에서 세션을 바꿨다 (세션 고르기 창·트리·답 대기 세션으로 가기 …): lead(마지막으로 포커스가 있던 session window·welcome
    /// window)가 그 세션으로, 없으면 지금 window가 (porchr#52: 다른 window는 그대로). 지금 window가 시작 화면이면 거기에: 시작 화면은 lead가
    /// 아니라서, 나눈 뒤 돌아와 열면 지금 window와 입력창의 세션이 어긋난다
    pub fn show_session(&mut self, s: &str) -> Outcome {
        let at = if self.start_cur() { self.cur } else { self.lead().unwrap_or(self.cur) };
        self.show(at, Buf::Session(s.to_string()))
    }

    /// `/clear`·흐름 넘기기로 세션이 새 세션으로 이어졌다 (`porchr.opt.buffer_follow = "replace"`), 지운 세션 대신 간 세션: 목록의 그 자리와 그 세션을
    /// 보이던 window가 모두 새 세션으로. 옛 세션이 지금 세션이었으면 새 세션이 지금 세션 (다른 window가 보이던 세션이 이어졌으면 지금 세션은
    /// 그대로, porchr#52)
    pub fn replace_session(&mut self, old: &str, new: &str) {
        let current = self.session == old;
        let (o, n) = (Buf::Session(old.to_string()), Buf::Session(new.to_string()));
        if self.list.contains(&n) {
            self.list.retain(|b| *b != o);
        } else if let Some(i) = self.list.iter().position(|b| *b == o) {
            self.list[i] = n.clone();
        } else {
            self.list.push(n.clone());
        }
        for w in &mut self.wins {
            if w.buf == o {
                w.buf = n.clone();
            }
            // 바로 전 기록의 옛 세션도 그 자리를 이은 새 세션으로 (지운 세션 대신 간 세션이어도: 그 앞 기록으로 조용히 넘어가지 않게)
            if w.hist.contains(&n) {
                w.hist.retain(|x| *x != o);
            } else {
                w.hist.iter_mut().filter(|x| **x == o).for_each(|x| *x = n.clone());
            }
        }
        self.gone.retain(|(x, _)| *x != o);
        self.seen_replace(old, new, false);
        if current {
            self.see(new);
        }
    }

    /// 보인 차례에서 `old`의 자리를 `new`가 잇는다 (`keep`이면 `old`도 남기고 그 바로 뒤에)
    fn seen_replace(&mut self, old: &str, new: &str, keep: bool) {
        if old == new || !self.seen.iter().any(|x| x == old) {
            return;
        }
        self.seen.retain(|x| x != new);
        let Some(i) = self.seen.iter().position(|x| x == old) else { return };
        if keep {
            self.seen.insert(i + 1, new.to_string());
        } else {
            self.seen[i] = new.to_string();
        }
    }

    /// 이어진 새 세션 (`porchr.opt.buffer_follow = "append"`): 옛 세션은 목록에 남기고 새 세션을 끝에. 옛 세션을 보이던 window가 모두 새 세션으로
    /// (옛 세션은 그 window의 바로 전 buffer). 지금 세션은 `replace_session`과 같다
    pub fn append_session(&mut self, old: &str, new: &str) {
        let current = self.session == old;
        let (o, n) = (Buf::Session(old.to_string()), Buf::Session(new.to_string()));
        self.list_add(&n);
        for w in &mut self.wins {
            if w.buf == o {
                w.buf = n.clone();
                w.hist.retain(|x| *x != o && *x != n);
                w.hist.push(o.clone());
                w.alt_wiped = false;
            }
        }
        if current {
            self.see(new);
        } else {
            self.seen_replace(old, new, true);
        }
    }

    /// 목록 안에서 window `id`의 buffer 다음(`d` = 1)·앞(-1) buffer
    pub fn step(&self, id: u32, d: isize) -> Option<Buf> {
        let n = self.list.len();
        let cur = &self.win(id)?.buf;
        // welcome·시작 화면 window: 목록의 처음(다음)·끝(앞)
        if cur.unlisted() && n > 0 {
            return Some(self.list[if d > 0 { (d as usize - 1).min(n - 1) } else { n.saturating_sub((-d) as usize).min(n - 1) }].clone());
        }
        if n < 2 {
            return None;
        }
        let i = self.list.iter().position(|b| b == cur).unwrap_or(0) as isize;
        Some(self.list[(i + d).rem_euclid(n as isize) as usize].clone())
    }

    /// 이 window의 바로 전 buffer (목록에서 뺀 것도: 부른 쪽이 `relist`로 다시 넣는다)
    pub fn other(&self, id: u32) -> Option<Buf> {
        let w = self.win(id).filter(|w| !w.alt_wiped)?;
        w.hist.iter().rev().find(|b| **b != w.buf).cloned()
    }

    /// window `id`의 buffer를 목록에서 앞(-1)·뒤(1)로 옮긴다
    pub fn move_buf(&mut self, id: u32, d: isize) -> bool {
        let Some(cur) = self.win(id).map(|w| w.buf.clone()) else { return false };
        let Some(i) = self.list.iter().position(|b| *b == cur) else { return false };
        let j = i as isize + d;
        if j < 0 || j >= self.list.len() as isize {
            return false;
        }
        self.list.swap(i, j as usize);
        true
    }

    /// 목록에서 뺀다 (세션은 지우지 않는다). 그 buffer를 보이던 window는 그 window의 바로 전 buffer로, 그것도 없으면 보이지 않던 지금 세션,
    /// 그것도 안 되면 그 window를 닫는다 (마지막 window면 welcome). 지금 세션을 빼면 보인 차례로 그 앞 세션, 목록에 세션이 없으면 welcome 상태
    /// (`attach`가 빈 글). 뺀 buffer는 그 window의 바로 전 buffer로 남고(`buffer.other`가 다시 연다) 뺀 자리를 적어 둔다
    pub fn remove(&mut self, b: &Buf) -> Result<Outcome, Refuse> {
        let Some(at) = self.list.iter().position(|x| x == b) else {
            return Err(Refuse::NotListed);
        };
        self.list.remove(at);
        self.gone.retain(|(x, _)| x != b);
        self.gone.push((b.clone(), at));
        let mut out = Outcome::default();
        let before = self.session.clone();
        if let Buf::Session(s) = b {
            self.seen.retain(|x| x != s);
            if *s == self.session {
                // 지금 세션: 보인 차례로 그 앞 세션 (목록에 있는), 없으면 목록의 첫 세션, 그것도 없으면 세션 없이. lead가 바로 전 buffer로 다른
                // 세션을 보이게 되면 그 세션 (아래 `follow_lead`)
                let next = self.seen.iter().rev().find(|x| self.list.contains(&Buf::Session((*x).clone()))).cloned().or_else(|| self.list.iter().find_map(|x| x.session().map(String::from)));
                match next {
                    Some(n) => self.see(&n),
                    None => self.session.clear(),
                }
            }
        }
        // lead부터 채운다: lead가 보이게 된 세션이 지금 세션이고, 다른 window는 그 세션으로 채운다. 다 채우기 전에는 lead를 다시 고르지
        // 않는다 (lead를 닫으면 자리를 받은 window가 아직 뺀 buffer를 보일 수 있다: 뺀 세션이 다시 지금 세션이 되지 않게)
        let lead = self.lead();
        let mut showing: Vec<u32> = self.wins.iter().filter(|w| w.buf == *b).map(|w| w.id).collect();
        showing.sort_by_key(|id| Some(*id) != lead);
        for id in showing {
            self.refill(id, &mut out);
            if Some(id) == lead {
                if let Some(Buf::Session(s)) = self.win(id).map(|w| w.buf.clone()) {
                    self.see(&s);
                }
            }
            // 뺀 buffer는 그 window의 바로 전 buffer (nvim `:bdelete` 뒤의 `#`)
            if let Some(w) = self.win_mut(id) {
                w.hist.retain(|x| x != b && *x != w.buf);
                w.hist.push(b.clone());
                w.alt_wiped = false;
            }
        }
        self.follow_lead();
        if self.session != before {
            out.attach = Some(self.session.clone());
        }
        Ok(out)
    }

    /// 보일 것을 잃은 window를 채운다 (`remove`): 그 window의 바로 전 buffer (목록에 있는 것: 세션이면 그 세션, nvim `:bdelete`처럼 window마다,
    /// porchr#52) → 지금 세션 (다른 window에 보여도: porchr#51, LazyVim `<leader>bd`처럼 window를 남긴다) → 그 window 닫기 → (마지막 window면)
    /// welcome
    fn refill(&mut self, id: u32, out: &mut Outcome) {
        let hist = self.win(id).map(|w| w.hist.clone()).unwrap_or_default();
        let current = (!self.session.is_empty()).then(|| Buf::Session(self.session.clone()));
        let pick = hist.iter().rev().find(|x| self.list.contains(x)).cloned();
        match pick.or(current) {
            Some(c) => {
                if let Some(w) = self.win_mut(id) {
                    w.buf = c;
                }
            }
            None if self.wins.len() > 1 => {
                let _ = self.close_win(id);
                if out.focus == Some(id) {
                    out.focus = None;
                }
            }
            None => {
                // 마지막 window: welcome (세션은 다른 곳에 보이지 않으니 위에서 골랐다: 지금 세션이 없다)
                if let Some(w) = self.win_mut(id) {
                    w.buf = Buf::Welcome;
                }
            }
        }
    }

    /// 지운 세션 (코어에서 없어졌다): 목록·window에서 뺀다. 지금 세션이었으면 `attach`에 갈 세션 (빈 글이면 welcome)
    pub fn drop_session(&mut self, s: &str) -> Outcome {
        let b = Buf::Session(s.to_string());
        if !self.list.contains(&b) {
            if !self.wins.iter().any(|w| w.buf == b) {
                self.wipe(&b);
                return Outcome::default();
            }
            // 목록에서 빠졌는데 보이는 세션 (부른 쪽이 먼저 뺐다): 다시 넣고 뺀다
            self.list.push(b.clone());
        }
        let out = self.remove(&b).unwrap_or_default();
        self.wipe(&b);
        out
    }

    /// window `id`를 `dir`로 나눠 새 window(오른쪽·아래)에 `b`를 보인다. 새 window 번호. 새 window는 원래 window의 바로 전 기록을 이어받고,
    /// 다른 buffer를 보이면 원래 window의 buffer가 그 바로 전 buffer다 (nvim `:split`·`:vsplit 파일`의 `#`). 대화 자리 window를 그 buffer로
    /// 나누면 새 window도 그 세션(welcome)을 보인다 (porchr#51). 그 뒤로는 window마다 따로다 (porchr#52).
    /// 크기는 nvim `equalalways`처럼: 원래 window를 반으로 나누되, 같은 묶음의 형제 window(묶음이 아닌 것) 가운데 반보다 큰 것이 있으면
    /// `dir` 쪽 크기를 고르게 한다 ([`equal_along`], 새 window의 묶음만)
    pub fn split(&mut self, id: u32, dir: Dir, b: Buf) -> Option<u32> {
        self.split_at(id, dir, b, false)
    }

    /// [`Tab::split`]에서 새 window를 앞(왼쪽·위)에 둘 수도 있다 (`before`: 캔버스 띄우기 `canvas_split = "left"`·`"above"`)
    pub fn split_at(&mut self, id: u32, dir: Dir, b: Buf, before: bool) -> Option<u32> {
        let origin = self.win(id)?.clone();
        // 시작 화면은 탭에 하나: 시작 화면 window를 그대로 나누면 새 window는 welcome (porchr#79)
        let b = if b == Buf::Start { Buf::Welcome } else { b };
        self.zoom = None;
        let new = Ids::take(&self.ids.win);
        let (mut hist, mut alt_wiped) = (origin.hist, origin.alt_wiped);
        if origin.buf != b && !origin.buf.unlisted() {
            hist.retain(|x| *x != origin.buf);
            hist.push(origin.buf);
            alt_wiped = false;
        }
        self.wins.push(Window { id: new, buf: Buf::Canvas(PathBuf::new()), hist, alt_wiped });
        fn pair(id: u32, new: u32, before: bool) -> Vec<(Split, u32)> {
            if before {
                vec![(Split::Leaf(new), 1), (Split::Leaf(id), 1)]
            } else {
                vec![(Split::Leaf(id), 1), (Split::Leaf(new), 1)]
            }
        }
        /// 나눴으면 `Some(고르게 하나)`: 형제 window 가운데 원래 window의 반보다 큰 것이 있다 (nvim `win_split_ins`의 `do_equal`)
        fn ins(s: &mut Split, id: u32, new: u32, dir: Dir, before: bool) -> Option<bool> {
            match s {
                Split::Leaf(x) if *x == id => {
                    *s = Split::Node(dir, pair(id, new, before));
                    Some(false)
                }
                Split::Leaf(_) => None,
                Split::Node(d, kids) => {
                    if let Some(i) = kids.iter().position(|(k, _)| *k == Split::Leaf(id)) {
                        let leaf_sibs = kids.iter().enumerate().filter(|(j, (k, _))| *j != i && matches!(k, Split::Leaf(_)));
                        if *d == dir {
                            // 같은 쪽으로 나누면 그 자리를 반으로 (비율을 두 배로 해 한 칸 비율도 반으로 나뉘게)
                            let w = kids[i].1.max(1);
                            let equal = leaf_sibs.clone().any(|(_, (_, sw))| sw.saturating_mul(2) > w);
                            for (_, sw) in kids.iter_mut() {
                                *sw = (*sw).max(1).saturating_mul(2);
                            }
                            kids[i].1 = w;
                            kids.insert(if before { i } else { i + 1 }, (Split::Leaf(new), w));
                            reduce(kids);
                            return Some(equal);
                        }
                        // 다른 쪽으로 나누면 형제 window는 그 쪽 길이가 원래 window와 같다: 하나라도 있으면 고르게
                        let equal = leaf_sibs.count() > 0;
                        let (_, w) = kids.remove(i);
                        kids.insert(i, (Split::Node(dir, pair(id, new, before)), w));
                        return Some(equal);
                    }
                    kids.iter_mut().find_map(|(k, _)| ins(k, id, new, dir, before))
                }
            }
        }
        if ins(&mut self.root, id, new, dir, before) == Some(true) {
            equal_along(&mut self.root, dir, Some(new));
        }
        // 새 window는 빈 것에서 b로 (앞 buffer가 없다)
        if let Some(w) = self.win_mut(new) {
            w.buf = b.clone();
        }
        self.list_add(&b);
        Some(new)
    }

    /// window를 닫는다. 남은 window 가운데 그 자리를 받은 것 (포커스를 줄 곳). 지금 세션은 lead가 보이는 세션으로
    pub fn close(&mut self, id: u32) -> Result<u32, Refuse> {
        let heir = self.close_win(id)?;
        self.follow_lead();
        Ok(heir)
    }

    /// window를 닫기만 한다 (지금 세션은 부른 쪽이: `remove`가 다 채운 뒤에)
    fn close_win(&mut self, id: u32) -> Result<u32, Refuse> {
        if self.win(id).is_none() {
            return Err(Refuse::NotListed);
        }
        if self.wins.len() <= 1 {
            return Err(Refuse::LastWindow);
        }
        // 그 자리를 받는 window: 같은 묶음의 앞 형제 (첫째면 뒤 형제)의 가장 가까운 window.
        // 크기는 nvim `equalalways`처럼 닫힌 window가 있던 묶음의 쪽으로 고르게 한다: 닫은 뒤의 지금 window가 그 묶음에 바로 들었으면 그
        // 묶음만, 아니면 (묶음이 window 하나로 줄어 사라졌거나 다른 곳의 window를 닫았으면) 모든 window를 (nvim `win_close`)
        struct Gone {
            heir: Option<u32>,
            dir: Dir,
            only_group: bool,
        }
        fn rm(s: &mut Split, id: u32, cur: u32, up: Option<Dir>) -> Option<Gone> {
            let Split::Node(d, kids) = s else { return None };
            let d = *d;
            if let Some(i) = kids.iter().position(|(k, _)| *k == Split::Leaf(id)) {
                kids.remove(i);
                let j = i.saturating_sub(1).min(kids.len().saturating_sub(1));
                let heir = kids.get(j).map(|(k, _)| if i == 0 { first_leaf(k) } else { last_leaf(k) });
                let next = if cur == id { heir } else { Some(cur) };
                let direct = |kids: &[(Split, u32)]| next.is_some_and(|n| kids.iter().any(|(k, _)| *k == Split::Leaf(n)));
                let mut only_group = direct(kids);
                if kids.len() == 1 {
                    let (only, _) = kids.remove(0);
                    // 남은 것이 묶음이면 그것이 이 자리를 잇는다 (위 묶음과 같은 쪽이면 위에 펼쳐져 이 묶음은 없어진다)
                    only_group = matches!(&only, Split::Node(od, gk) if Some(*od) != up && direct(gk));
                    *s = only;
                }
                return Some(Gone { heir, dir: d, only_group });
            }
            kids.iter_mut().find_map(|(k, _)| rm(k, id, cur, Some(d)))
        }
        let gone = rm(&mut self.root, id, self.cur, None);
        flatten(&mut self.root);
        let heir = gone.as_ref().and_then(|g| g.heir);
        if let Some(g) = &gone {
            let next = if self.cur == id { heir } else { Some(self.cur) };
            equal_along(&mut self.root, g.dir, if g.only_group { next } else { None });
        }
        self.wins.retain(|w| w.id != id);
        if self.zoom == Some(id) {
            self.zoom = None;
        }
        let heir = heir.or_else(|| self.wins.first().map(|w| w.id)).unwrap_or(0);
        let heir_convo = self.win(heir).is_some_and(|w| w.buf.convo());
        if self.cur == id {
            self.cur = heir;
        }
        // lead를 닫았으면 그 자리를 받은 session window가 lead (포커스가 입력창에 있어도 지금 window와 맞게)
        if self.lead == id && heir_convo {
            self.lead = heir;
        }
        Ok(heir)
    }

    /// 지금 window만 남긴다
    pub fn only(&mut self, id: u32) {
        if self.win(id).is_none() {
            return;
        }
        self.wins.retain(|w| w.id == id);
        self.root = Split::Leaf(id);
        self.zoom = None;
        self.cur = id;
        self.follow_lead();
    }

    /// 이 탭의 canvas window 번호 (그 본문 버퍼를 남긴다)
    pub fn canvas_wins(&self) -> impl Iterator<Item = u32> + '_ {
        self.wins.iter().filter(|w| matches!(w.buf, Buf::Canvas(_))).map(|w| w.id)
    }

    /// 이 탭의 canvas 파일 (바뀌었는지 본다)
    pub fn canvas_paths(&self) -> impl Iterator<Item = &PathBuf> + '_ {
        self.wins.iter().filter_map(|w| match &w.buf {
            Buf::Canvas(p) => Some(p),
            _ => None,
        })
    }

    /// 크게 보기 ↔ 되돌리기
    pub fn toggle_zoom(&mut self, id: u32) {
        self.zoom = if self.zoom.is_some() || self.wins.len() < 2 { None } else { Some(id) };
    }

    /// 모든 window를 같은 크기로 (`<C-w>=`): nvim처럼 window마다 같은 칸이라, 안에서 또 나뉜 묶음은 그 수만큼 받는다
    pub fn equalize(&mut self) {
        fn eq(s: &mut Split) {
            if let Split::Node(d, kids) = s {
                for (k, w) in kids.iter_mut() {
                    *w = count_along(k, *d);
                    eq(k);
                }
            }
        }
        eq(&mut self.root);
    }

    /// window `id`를 `dir` 쪽으로 `delta`칸 늘이거나 줄인다 (`<C-w>` `>` `<` `+` `-`). 그 쪽으로 나눈 가장 가까운 묶음에서 옆 window가
    /// 그만큼 내준다. `area`는 지난 배치의 가운데 자리 (칸 수로 비율을 다시 적는다)
    pub fn resize(&mut self, id: u32, dir: Dir, delta: i32, area: Rect) {
        self.zoom = None;
        fn go(s: &mut Split, id: u32, dir: Dir, delta: i32, area: Rect) -> bool {
            let Split::Node(d, kids) = s else { return false };
            let rects = split_rects(*d, kids, area);
            // 안쪽 묶음이 먼저 (가장 가까운 묶음)
            for (i, (k, _)) in kids.iter_mut().enumerate() {
                if contains(k, id) && go(k, id, dir, delta, rects[i]) {
                    return true;
                }
            }
            if *d != dir || kids.len() < 2 {
                return false;
            }
            let Some(i) = kids.iter().position(|(k, _)| contains(k, id)) else { return false };
            let sizes: Vec<i32> = rects.iter().map(|r| if dir == Dir::Row { r.width as i32 } else { r.height as i32 }).collect();
            let j = if i + 1 < kids.len() { i + 1 } else { i - 1 };
            // 둘 다 한 칸 넘게 남게 (자리가 모자라 0칸인 window가 있으면 바꾸지 않는다)
            // (0칸인 window도 늘릴 수는 있다)
            let (lo, hi) = ((1 - sizes[i]).min(0), sizes[j] - 1);
            if hi < 0 {
                return true;
            }
            let d = delta.max(lo).min(hi);
            for (n, (_, w)) in kids.iter_mut().enumerate() {
                *w = (sizes[n] + if n == i { d } else if n == j { -d } else { 0 }).max(1) as u32;
            }
            true
        }
        go(&mut self.root, id, dir, delta, area);
    }

    /// 가운데 자리 `area`를 window마다 나눈다 (window 번호, 자리)와 사이 줄
    pub fn rects(&self, area: Rect) -> (Vec<(u32, Rect)>, Vec<Sep>) {
        let mut out = vec![];
        let mut seps = vec![];
        if let Some(z) = self.zoom {
            out.push((z, area));
            return (out, seps);
        }
        fn walk(s: &Split, area: Rect, out: &mut Vec<(u32, Rect)>, seps: &mut Vec<Sep>) {
            match s {
                Split::Leaf(id) => out.push((*id, area)),
                Split::Node(d, kids) => {
                    let rs = split_rects(*d, kids, area);
                    for (i, ((k, _), r)) in kids.iter().zip(&rs).enumerate() {
                        walk(k, *r, out, seps);
                        if i + 1 < kids.len() {
                            let sep = match d {
                                Dir::Row => Rect { x: r.x + r.width, y: area.y, width: 1.min(area.width), height: area.height },
                                Dir::Col => Rect { x: area.x, y: r.y + r.height, width: area.width, height: 1.min(area.height) },
                            };
                            seps.push(Sep { rect: sep, vertical: *d == Dir::Row });
                        }
                    }
                }
            }
        }
        walk(&self.root, area, &mut out, &mut seps);
        (out, seps)
    }
}

/// 탭 차례 (porchr#46). 지금 탭은 밖(`UiState::tab`)에 두고 그 자리는 비워 둔다 (엔진 곳곳이 지금 탭을 바로 쓴다)
#[derive(Debug, Clone)]
pub struct TabRing {
    slots: Vec<Option<Tab>>,
    /// 지금 탭의 자리 (0부터)
    pub at: usize,
}

impl Default for TabRing {
    fn default() -> Self {
        TabRing { slots: vec![None], at: 0 }
    }
}

impl TabRing {
    /// 탭 수 (지금 탭까지)
    pub fn count(&self) -> usize {
        self.slots.len()
    }

    /// 지금 탭 밖의 탭들
    pub fn others_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.slots.iter_mut().flatten()
    }

    /// 탭 차례대로 (지금 탭 자리는 `cur`)
    pub fn all<'a>(&'a self, cur: &'a Tab) -> impl Iterator<Item = &'a Tab> {
        self.slots.iter().map(move |s| s.as_ref().unwrap_or(cur))
    }

    /// `j`째(0부터) 탭: 지금 탭이면 None (그것은 `cur`)
    pub fn get(&self, j: usize) -> Option<&Tab> {
        self.slots.get(j).and_then(Option::as_ref)
    }

    pub fn get_mut(&mut self, j: usize) -> Option<&mut Tab> {
        self.slots.get_mut(j).and_then(Option::as_mut)
    }

    /// `j`째(0부터) 탭으로: 지금 탭을 제자리에 두고 그 탭을 꺼낸다. 없는 자리면 false (지금 탭이면 true, 바뀌지 않는다)
    pub fn go(&mut self, cur: &mut Tab, j: usize) -> bool {
        if j == self.at {
            return true;
        }
        let Some(t) = self.slots.get_mut(j).and_then(Option::take) else { return false };
        self.slots[self.at] = Some(std::mem::replace(cur, t));
        self.at = j;
        true
    }

    /// 되살린 탭들로 (porchr#79 ui-snapshot): `at`째(0부터)가 지금 탭 (밖에 둔다). (탭 차례, 지금 탭)
    pub fn from_tabs(mut tabs: Vec<Tab>, at: usize) -> Option<(TabRing, Tab)> {
        if at >= tabs.len() {
            return None;
        }
        let cur = tabs.remove(at);
        let mut slots: Vec<Option<Tab>> = tabs.into_iter().map(Some).collect();
        slots.insert(at, None);
        Some((TabRing { slots, at }, cur))
    }

    /// 지금 탭 밖의 탭들 (차례대로, 지금 탭 자리는 빼고)
    pub fn others(&self) -> impl Iterator<Item = &Tab> {
        self.slots.iter().flatten()
    }

    /// 새 탭을 맨 끝에 넣는다 (가지 않는다: 에이전트가 쓴 캔버스를 띄울 때 `canvas_open = "tab"`). 그 탭의 번호 (1부터)
    pub fn push(&mut self, t: Tab) -> usize {
        self.slots.push(Some(t));
        self.slots.len()
    }

    /// 새 탭을 맨 끝에 넣고 그리로 간다
    pub fn open(&mut self, cur: &mut Tab, t: Tab) {
        self.slots.push(Some(t));
        self.go(cur, self.slots.len() - 1);
    }

    /// 지금 탭을 닫고 오른쪽 탭으로 (마지막 탭이면 왼쪽: vim과 같다). 닫은 탭, 탭이 하나면 None
    pub fn close(&mut self, cur: &mut Tab) -> Option<Tab> {
        if self.slots.len() < 2 {
            return None;
        }
        let j = if self.at + 1 < self.slots.len() { self.at + 1 } else { self.at - 1 };
        let next = self.slots[j].take()?;
        let closed = std::mem::replace(cur, next);
        self.slots.remove(self.at);
        if j < self.at {
            self.at = j;
        }
        Some(closed)
    }

    /// 지금 탭만 남긴다. 닫은 탭들
    pub fn only(&mut self) -> Vec<Tab> {
        let gone = std::mem::take(&mut self.slots).into_iter().flatten().collect();
        self.slots = vec![None];
        self.at = 0;
        gone
    }
}

fn contains(s: &Split, id: u32) -> bool {
    match s {
        Split::Leaf(x) => *x == id,
        Split::Node(_, kids) => kids.iter().any(|(k, _)| contains(k, id)),
    }
}

/// `s` 안에서 `dir` 쪽으로 늘어선 window 수: 같은 쪽 묶음은 더하고 다른 쪽 묶음은 가장 많은 갈래 (nvim이 크기를 고르게 할 때 세는 것)
fn count_along(s: &Split, dir: Dir) -> u32 {
    match s {
        Split::Leaf(_) => 1,
        Split::Node(d, kids) if *d == dir => kids.iter().map(|(k, _)| count_along(k, dir)).sum::<u32>().max(1),
        Split::Node(_, kids) => kids.iter().map(|(k, _)| count_along(k, dir)).max().unwrap_or(1),
    }
}

/// `dir` 쪽 크기를 고르게 한다 (nvim `win_equal`): 그 쪽 묶음마다 window 하나가 같은 칸을 받게 비율을 다시 적고, 다른 쪽 비율은 그대로.
/// `keep`(nvim `current`)이 있으면 맨 위가 다른 쪽 묶음일 때 그 window가 없는 갈래는 건드리지 않는다 (나누거나 닫은 곳만)
fn equal_along(s: &mut Split, dir: Dir, keep: Option<u32>) {
    let Split::Node(d, kids) = s else { return };
    let same = *d == dir;
    for (k, w) in kids.iter_mut() {
        if same {
            *w = count_along(k, dir);
        } else if keep.is_some_and(|c| !contains(k, c)) {
            continue;
        }
        equal_along(k, dir, None);
    }
}

/// 같은 쪽 묶음 안의 같은 쪽 묶음을 위로 펼친다 (nvim처럼 나무가 늘 번갈아 나뉘게). 보이는 크기는 그대로
fn flatten(s: &mut Split) {
    let Split::Node(d, kids) = s else { return };
    for (k, _) in kids.iter_mut() {
        flatten(k);
    }
    let d = *d;
    let inner = |k: &Split| match k {
        Split::Node(kd, ik) if *kd == d => Some(ik.iter().map(|(_, w)| (*w).max(1)).sum::<u32>()),
        _ => None,
    };
    if !kids.iter().any(|(k, _)| inner(k).is_some()) {
        return;
    }
    // 안 묶음의 비율 합들의 최소공배수를 바깥 비율에 곱해 칸 비율을 그대로
    let m = kids.iter().filter_map(|(k, _)| inner(k)).fold(1u32, |a, b| (a / gcd(a, b)).saturating_mul(b));
    let mut out = vec![];
    for (k, w) in std::mem::take(kids) {
        let w = w.max(1);
        match (inner(&k), k) {
            (Some(sum), Split::Node(_, ik)) => {
                for (k2, w2) in ik {
                    out.push((k2, w.saturating_mul(w2.max(1)).saturating_mul(m / sum)));
                }
            }
            (_, k) => out.push((k, w.saturating_mul(m))),
        }
    }
    *kids = out;
    reduce(kids);
}

/// 비율을 최대공약수로 나눠 작게 (보이는 크기는 그대로)
fn reduce(kids: &mut [(Split, u32)]) {
    let g = kids.iter().fold(0, |a, (_, w)| gcd(a, (*w).max(1)));
    if g > 1 {
        for (_, w) in kids.iter_mut() {
            *w = (*w).max(1) / g;
        }
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn first_leaf(s: &Split) -> u32 {
    match s {
        Split::Leaf(x) => *x,
        Split::Node(_, kids) => kids.first().map(|(k, _)| first_leaf(k)).unwrap_or(0),
    }
}

fn last_leaf(s: &Split) -> u32 {
    match s {
        Split::Leaf(x) => *x,
        Split::Node(_, kids) => kids.last().map(|(k, _)| last_leaf(k)).unwrap_or(0),
    }
}

/// 묶음 하나를 비율대로 나눈다 (사이 줄 한 칸씩 뺀다). nvim처럼 앞에서부터 남은 칸을 남은 비율로 반올림해 나누고 마지막 것이 나머지를
/// (121칸을 셋이면 40·40·39)
fn split_rects(d: Dir, kids: &[(Split, u32)], area: Rect) -> Vec<Rect> {
    let n = kids.len() as u64;
    let total = if d == Dir::Row { area.width } else { area.height } as u64;
    let mut room = total.saturating_sub(n.saturating_sub(1));
    let mut sum: u64 = kids.iter().map(|(_, w)| (*w).max(1) as u64).sum::<u64>().max(1);
    let mut out = vec![];
    let mut at = if d == Dir::Row { area.x } else { area.y } as u64;
    for (i, (_, w)) in kids.iter().enumerate() {
        let w = (*w).max(1) as u64;
        let len = if i + 1 == kids.len() { room } else { ((room * w + sum / 2) / sum.max(1)).min(room) };
        out.push(match d {
            Dir::Row => Rect { x: at as u16, y: area.y, width: len as u16, height: area.height },
            Dir::Col => Rect { x: area.x, y: at as u16, width: area.width, height: len as u16 },
        });
        room -= len;
        sum = sum.saturating_sub(w);
        at += len + 1;
    }
    out
}

/// canvas buffer를 보이는 window의 이름
pub fn canvas_name(id: u32) -> WinName {
    WinName::intern(&format!("canvas.{id}"))
}

/// lead가 아닌 session window의 이름 (porchr#51)
pub fn session_name(id: u32) -> WinName {
    WinName::intern(&format!("transcript.{id}"))
}

/// `transcript.<번호>` → 번호
pub fn session_id(name: WinName) -> Option<u32> {
    name.name().strip_prefix("transcript.").and_then(|n| n.parse().ok())
}

/// lead가 아닌 session window 이름인가 (플러그인이 Lua 창 이름으로 쓰지 못한다)
pub fn is_session_name(name: &str) -> bool {
    name.strip_prefix("transcript.").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// `canvas.<번호>` → 번호
pub fn canvas_id(name: WinName) -> Option<u32> {
    name.name().strip_prefix("canvas.").and_then(|n| n.parse().ok())
}

/// 창 전용 키맵(`win =`)을 찾을 이름: canvas window는 모두 `canvas`, session window는 모두 `transcript`
pub fn keymap_win(w: WinName) -> WinName {
    if canvas_id(w).is_some() {
        WinName::intern("canvas")
    } else if session_id(w).is_some() {
        WinName::TRANSCRIPT
    } else {
        w
    }
}

/// canvas window 이름인가 (플러그인이 Lua 창 이름으로 쓰지 못한다)
pub fn is_canvas_name(name: &str) -> bool {
    name.strip_prefix("canvas.").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(p: &str) -> Buf {
        Buf::Canvas(PathBuf::from(p))
    }
    fn s(x: &str) -> Buf {
        Buf::Session(x.to_string())
    }

    #[test]
    fn session_buffer_in_a_canvas_window() {
        let mut t = Tab::new("a");
        let w2 = t.split(1, Dir::Row, c("/p.md")).unwrap();
        assert_eq!(t.name_of(1), Some(WinName::TRANSCRIPT));
        assert_eq!(t.name_of(w2), Some(canvas_name(w2)));
        assert_eq!(t.list, vec![s("a"), c("/p.md")]);
        // canvas window에서 세션 b로 가면 그 window만 b를 보이고 (buffer 동작은 그 window에, porchr#52) 그 window가 lead, 지금 세션은 b.
        // 세션 a를 보이던 window는 그대로
        let o = t.show(w2, s("b"));
        assert_eq!(o, Outcome { attach: Some("b".into()), focus: None });
        assert_eq!(t.win(1).unwrap().buf, s("a"));
        assert_eq!(t.win(w2).unwrap().buf, s("b"));
        assert_eq!((t.lead(), t.name_of(1), t.name_of(w2)), (Some(w2), Some(session_name(1)), Some(WinName::TRANSCRIPT)));
        assert_eq!(t.session, "b");
        assert_eq!(t.other(w2), Some(c("/p.md")));
        assert_eq!(t.list, vec![s("a"), c("/p.md"), s("b")]);
        // lead가 canvas를 보이면 남은 session window가 lead, 지금 세션은 그 window의 세션
        let o = t.show(w2, c("/p.md"));
        assert_eq!(o, Outcome { attach: Some("a".into()), focus: None });
        assert_eq!((t.lead(), t.session.as_str()), (Some(1), "a"));
        // 세션 window가 canvas를 보이면 세션은 숨지만 지금 세션은 그대로
        let o = t.show(1, c("/p.md"));
        assert_eq!(o, Outcome::default());
        assert_eq!(t.session_win(), None);
        assert_eq!(t.session, "a");
        // 세션을 보이는 window가 없으면 그 window만 세션을
        let o = t.show(w2, s("b"));
        assert_eq!(o, Outcome { attach: Some("b".into()), focus: None });
        assert_eq!(t.win(1).unwrap().buf, c("/p.md"));
        assert_eq!(t.session_win(), Some(w2));
        assert_eq!(t.name_of(w2), Some(WinName::TRANSCRIPT));
        assert_eq!(t.id_of(WinName::TRANSCRIPT), Some(w2));
        assert_eq!(t.id_of(canvas_name(1)), Some(1));
    }

    #[test]
    fn windows_keep_their_own_buffer() {
        // 대화 window를 나누면 새 window도 그 세션 (porchr#51). lead(마지막으로 포커스가 있던 session window)만 이름이 `transcript`
        let mut t = Tab::new("a");
        let w2 = t.split(1, Dir::Row, s("a")).unwrap();
        assert_eq!(t.list, vec![s("a")], "같은 buffer: 목록은 그대로");
        assert_eq!(t.convo_wins(), vec![1, w2]);
        assert_eq!((t.name_of(1), t.name_of(w2)), (Some(WinName::TRANSCRIPT), Some(session_name(w2))));
        assert_eq!(t.id_of(session_name(w2)), Some(w2));
        assert_eq!(t.id_of(session_name(1)), None, "lead는 `transcript`로만");
        t.note_cur(w2);
        assert_eq!((t.lead(), t.name_of(1), t.name_of(w2)), (Some(w2), Some(session_name(1)), Some(WinName::TRANSCRIPT)));
        assert!(t.session_shown());
        // 그 뒤로는 window마다 따로 (porchr#52): 한 window에서 다른 세션으로 가면 그 window만
        let o = t.show(w2, s("b"));
        assert_eq!(o, Outcome { attach: Some("b".into()), focus: None });
        assert_eq!((t.win(1).unwrap().buf.clone(), t.win(w2).unwrap().buf.clone()), (s("a"), s("b")));
        assert_eq!((t.other(1), t.other(w2)), (None, Some(s("a"))), "window마다 바로 전 buffer");
        assert_eq!(t.sessions_shown(), vec!["a".to_string(), "b".to_string()]);
        // 포커스가 다른 세션의 window로 가면 그 세션이 탭의 지금 세션 (입력창이 보내는 곳)
        t.note_cur(1);
        assert_eq!((t.lead(), t.session.as_str()), (Some(1), "a"));
        t.note_cur(w2);
        assert_eq!((t.lead(), t.session.as_str()), (Some(w2), "b"));
        // 세션 고르기·트리는 lead만 (canvas window에 포커스가 있어도 마지막 session window)
        let w3 = t.split(w2, Dir::Col, c("/p.md")).unwrap();
        t.note_cur(w3);
        assert_eq!((t.cur, t.lead()), (w3, Some(w2)));
        let o = t.show_session("c");
        assert_eq!(o.attach.as_deref(), Some("c"));
        assert_eq!((t.win(1).unwrap().buf.clone(), t.win(w2).unwrap().buf.clone(), t.win(w3).unwrap().buf.clone()), (s("a"), s("c"), c("/p.md")));
        // canvas window에서 세션으로 가면 그 window만 그 세션, 그 window가 lead
        let o = t.show(w3, s("a"));
        assert_eq!(o.attach.as_deref(), Some("a"));
        assert_eq!((t.lead(), t.win(w2).unwrap().buf.clone()), (Some(w3), s("c")));
        assert_eq!(t.other(w3), Some(c("/p.md")));
        t.show(w3, c("/p.md"));
        // lead가 canvas를 보이면 다른 session window가 lead (나무 차례의 첫 것), 지금 세션도 그 window의 것
        assert_eq!((t.lead(), t.name_of(1), t.session.as_str()), (Some(1), Some(WinName::TRANSCRIPT), "a"));
        // lead를 닫으면 남은 session window가 lead
        let w5 = t.split(1, Dir::Row, s("a")).unwrap();
        t.note_cur(w5);
        assert_eq!(t.lead(), Some(w5));
        t.close(w5).unwrap();
        assert_eq!(t.lead(), Some(1));
        // lead를 닫으면 그 자리를 받은 session window가 lead (나무 차례의 첫 것이 아니라), 지금 세션은 그 window의 세션
        let w6 = t.split(1, Dir::Row, s("a")).unwrap();
        t.show(w6, s("d"));
        let w7 = t.split(w6, Dir::Row, s("d")).unwrap();
        t.note_cur(w7);
        t.show(w7, s("e"));
        assert_eq!(t.session, "e");
        assert_eq!(t.close(w7), Ok(w6));
        assert_eq!((t.lead(), t.cur, t.session.as_str()), (Some(w6), w6, "d"));
        t.close(w6).unwrap();
        assert_eq!((t.lead(), t.session.as_str()), (Some(1), "a"));
        // 지금 세션을 빼면 window마다 그 window의 바로 전 buffer, 없으면 지금 세션 (window를 남긴다)
        t.show(1, s("b"));
        let w4 = t.split(1, Dir::Col, s("b")).unwrap();
        t.show(w4, s("c"));
        t.show(w4, s("b"));
        t.note_cur(1);
        let o = t.remove(&s("b")).unwrap();
        assert_eq!(o.attach.as_deref(), Some("a"), "lead의 바로 전 buffer가 지금 세션");
        assert_eq!((t.win(1).unwrap().buf.clone(), t.win(w4).unwrap().buf.clone()), (s("a"), s("c")));
        assert_eq!((t.other(1), t.other(w4)), (Some(s("b")), Some(s("b"))), "뺀 세션이 window마다 바로 전 buffer");
        // 지금 세션이 아닌 세션을 빼면 그 window만 채우고 지금 세션은 그대로
        let o = t.remove(&s("c")).unwrap();
        assert_eq!(o.attach, None);
        assert_eq!(t.win(w4).unwrap().buf, s("a"), "바로 전 buffer(b)는 목록에 없어 지금 세션");
        // 크게 보던 window가 바뀌면 크게 보기 그대로
        t.toggle_zoom(w4);
        t.show(w4, s("c"));
        assert_eq!(t.zoom, Some(w4));
        // welcome window를 나누면 새 window도 welcome, 세션을 열면 welcome window 모두 그 세션 (welcome은 지금 세션이 없을 때만)
        let mut u = Tab::new("");
        let v2 = u.split(1, Dir::Row, Buf::Welcome).unwrap();
        assert!(u.win(v2).unwrap().hist.is_empty(), "welcome은 돌아갈 buffer가 아니다");
        assert_eq!(u.name_of(v2), Some(session_name(v2)));
        u.show_session("x");
        assert_eq!((u.win(1).unwrap().buf.clone(), u.win(v2).unwrap().buf.clone()), (s("x"), s("x")));
    }

    #[test]
    fn removing_the_only_session_shown_in_two_windows_goes_to_welcome() {
        // 목록의 세션이 하나뿐인데 두 window가 그 세션을 보인다: 빼면 lead를 닫고 남은 window는 welcome (닫힌 lead의 자리를 받은 window가 아직
        // 뺀 세션을 보여도 그 세션이 다시 지금 세션이 되지 않는다)
        let mut t = Tab::new("a");
        let w2 = t.split(1, Dir::Row, s("a")).unwrap();
        t.note_cur(w2);
        let o = t.remove(&s("a")).unwrap();
        assert_eq!(o.attach.as_deref(), Some(""), "welcome으로");
        assert_eq!((t.session.as_str(), t.wins.len()), ("", 1));
        assert_eq!(t.wins[0].buf, Buf::Welcome);
        // lead의 바로 전 buffer가 canvas여도: lead는 canvas, 다른 window는 뺀 세션 대신 남은 것으로
        let mut t = Tab::new("a");
        let w2 = t.split(1, Dir::Row, c("/p.md")).unwrap();
        t.show(w2, s("a"));
        t.note_cur(w2);
        let o = t.remove(&s("a")).unwrap();
        assert_eq!(o.attach.as_deref(), Some(""));
        assert!(t.wins.iter().all(|w| w.buf != s("a")), "뺀 세션을 보이는 window가 없다: {:?}", t.wins);
    }

    #[test]
    fn follow_of_another_windows_session_keeps_the_current_session() {
        // 다른 window가 보이던 세션이 `/clear`·흐름 넘기기로 이어지면 그 세션을 보이던 window가 모두 새 세션, 지금 세션은 그대로 (porchr#52)
        let mut t = Tab::new("a");
        let w2 = t.split(1, Dir::Row, s("a")).unwrap();
        t.show(w2, s("b"));
        let w3 = t.split(w2, Dir::Col, s("b")).unwrap();
        t.note_cur(1);
        assert_eq!(t.session, "a");
        t.replace_session("b", "b2");
        assert_eq!((t.win(w2).unwrap().buf.clone(), t.win(w3).unwrap().buf.clone()), (s("b2"), s("b2")));
        assert_eq!(t.session, "a");
        assert_eq!(t.list, vec![s("a"), s("b2")]);
        t.append_session("b2", "b3");
        assert_eq!(t.win(w2).unwrap().buf, s("b3"));
        assert_eq!((t.session.as_str(), t.list.clone()), ("a", vec![s("a"), s("b2"), s("b3")]));
        assert_eq!(t.other(w2), Some(s("b2")));
        // 지금 세션이 이어지면 새 세션이 지금 세션
        t.replace_session("a", "a2");
        assert_eq!((t.session.as_str(), t.win(1).unwrap().buf.clone()), ("a2", s("a2")));
        assert_eq!(t.recent_sessions().next(), Some("a2"));
    }

    #[test]
    fn step_other_and_move_in_the_list() {
        let mut t = Tab::new("a");
        t.show(1, c("/x.md"));
        t.show(1, c("/y.md"));
        assert_eq!(t.list, vec![s("a"), c("/x.md"), c("/y.md")]);
        assert_eq!(t.step(1, 1), Some(s("a")));
        assert_eq!(t.step(1, -1), Some(c("/x.md")));
        assert_eq!(t.other(1), Some(c("/x.md")));
        assert!(t.move_buf(1, -1));
        assert_eq!(t.list, vec![s("a"), c("/y.md"), c("/x.md")]);
        assert!(!t.move_buf(1, -5));
        assert!(t.move_buf(1, -1));
        assert!(!t.move_buf(1, -1), "맨 앞");
    }

    #[test]
    fn removing_goes_back_in_the_window() {
        let mut t = Tab::new("a");
        let w2 = t.split(1, Dir::Row, c("/p.md")).unwrap();
        // 나눈 새 window에서 뺀 canvas: 그 window의 바로 전 buffer(나눈 window의 세션)로, 세션이 다른 window에 보여도 window는 남는다
        // (porchr#51, LazyVim `<leader>bd`처럼)
        let o = t.remove(&c("/p.md")).unwrap();
        assert_eq!(o, Outcome::default());
        assert_eq!(t.wins.len(), 2);
        assert_eq!(t.win(w2).unwrap().buf, s("a"));
        assert_eq!(t.name_of(w2), Some(session_name(w2)), "lead가 아닌 session window");
        assert_eq!(t.other(w2), Some(c("/p.md")), "뺀 canvas가 바로 전 buffer");
        t.close(w2).unwrap();
        // 바로 전 buffer도 지금 세션도 없으면 그 window를 닫는다 (welcome 상태의 canvas)
        let mut u = Tab::new("");
        u.show(1, c("/q.md"));
        let w = u.split(1, Dir::Row, c("/r.md")).unwrap();
        assert_eq!(u.win(w).unwrap().hist, vec![c("/q.md")], "나눈 새 window는 원래 window의 buffer를 바로 전 buffer로");
        u.remove(&c("/q.md")).unwrap();
        u.remove(&c("/r.md")).unwrap();
        assert_eq!(u.wins.len(), 1, "채울 것이 없는 window는 닫는다 (마지막 window는 welcome)");
        assert_eq!(u.wins[0].buf, Buf::Welcome);
        // 세션 window가 canvas를 보다 빼면 바로 전 buffer(세션)로
        t.show(1, c("/q.md"));
        t.remove(&c("/q.md")).unwrap();
        assert_eq!(t.win(1).unwrap().buf, s("a"));
        // 지금 세션을 빼면 보인 차례로 앞 세션이 지금 세션
        t.show(1, s("b"));
        t.show(1, s("c"));
        let o = t.remove(&s("c")).unwrap();
        assert_eq!(o.attach.as_deref(), Some("b"));
        assert_eq!(t.session, "b");
        assert_eq!(t.win(1).unwrap().buf, s("b"));
        // 지금 세션이 아닌 세션은 목록에서만
        let o = t.remove(&s("a")).unwrap();
        assert_eq!(o.attach, None);
        assert_eq!(t.list, vec![s("b")]);
        // 마지막 세션을 빼면 welcome 상태: 보일 것이 없는 마지막 window는 welcome
        let o = t.remove(&s("b")).unwrap();
        assert_eq!(o.attach.as_deref(), Some(""));
        assert!(t.welcome() && t.list.is_empty());
        assert_eq!(t.win(1).unwrap().buf, Buf::Welcome);
        assert_eq!(t.name_of(1), Some(WinName::TRANSCRIPT), "welcome window는 대화 자리");
    }

    #[test]
    fn start_screen_is_one_unlisted_window_that_a_session_replaces() {
        // 시작 화면 (porchr#79): 목록에 들지 않는 window 하나, 이름은 start, 대화 자리가 아니다
        let mut t = Tab::start();
        assert!(t.welcome() && t.list.is_empty());
        assert_eq!((t.start_win(), t.start_cur()), (Some(1), true));
        assert_eq!(t.name_of(1), Some(WinName::START));
        assert_eq!(t.id_of(WinName::START), Some(1));
        assert_eq!((t.lead(), t.session_of(1)), (None, None), "시작 화면은 대화 자리가 아니다");
        // 나누면 새 window는 welcome (시작 화면은 탭에 하나)
        let w2 = t.split(1, Dir::Row, Buf::Start).unwrap();
        assert_eq!(t.win(w2).unwrap().buf, Buf::Welcome);
        assert!(t.list.is_empty());
        assert_eq!(t.lead(), Some(w2));
        assert!(t.win(w2).unwrap().hist.is_empty(), "시작 화면은 돌아갈 buffer가 아니다");
        // 세션을 열면 시작 화면 window도 그 세션 (시작 화면은 닫힌다)
        let o = t.show_session("a");
        assert_eq!(o.attach.as_deref(), Some("a"));
        assert_eq!((t.win(1).unwrap().buf.clone(), t.win(w2).unwrap().buf.clone()), (s("a"), s("a")));
        assert_eq!(t.start_win(), None);
        assert!(t.win(1).unwrap().hist.is_empty());
        assert_eq!(t.list, vec![s("a")]);
        // 시작 화면만 있을 때 세션을 열면 그 window가 (lead가 없어 지금 window)
        let mut u = Tab::start();
        u.show_session("b");
        assert_eq!((u.wins[0].buf.clone(), u.session.as_str(), u.start_cur()), (s("b"), "b", false));
        // 나눈 시작 화면(새 window는 welcome)으로 돌아와 세션을 열면 그 window가 지금 window이자 lead: 다음에 여는 세션도 거기에
        let mut y = Tab::start();
        let w2 = y.split(1, Dir::Row, Buf::Welcome).unwrap();
        y.note_cur(w2);
        y.note_cur(1);
        assert_eq!((y.start_cur(), y.lead()), (true, Some(w2)));
        y.show_session("a");
        assert_eq!((y.cur, y.lead(), y.session.as_str()), (1, Some(1), "a"));
        y.show_session("b");
        assert_eq!((y.win(1).unwrap().buf.clone(), y.session.as_str()), (s("b"), "b"));
        // 시작 화면을 welcome으로 ($EDITOR에서 글을 쓰고 닫았을 때)
        let mut v = Tab::start();
        assert!(v.start_to_welcome());
        assert_eq!((v.wins[0].buf.clone(), v.welcome_win()), (Buf::Welcome, Some(1)));
        assert!(!v.start_to_welcome(), "시작 화면이 없으면 false");
        // 캔버스를 시작 화면 window에 열면 그 window만 (돌아갈 buffer에 시작 화면이 없다)
        let mut x = Tab::start();
        x.show(1, c("/p.md"));
        assert_eq!(x.wins[0].buf, c("/p.md"));
        assert!(x.win(1).unwrap().hist.is_empty());
        assert_eq!(x.step(1, 1), None, "목록이 하나뿐");
        let mut y = Tab::start();
        y.list_push(s("a"));
        assert_eq!(y.step(1, 1), Some(s("a")), "시작 화면 window의 다음 buffer는 목록의 처음");
    }

    #[test]
    fn welcome_tab_takes_the_first_session_in_its_window() {
        let mut t = Tab::new("");
        assert!(t.welcome());
        assert_eq!((t.list.len(), t.win(1).unwrap().buf.clone()), (0, Buf::Welcome));
        assert_eq!(t.id_of(WinName::TRANSCRIPT), Some(1));
        assert_eq!(t.session_win(), None);
        // welcome window를 나눠 canvas, canvas window에서 세션을 열면 그 window와 welcome window가 그 세션으로
        let w2 = t.split(1, Dir::Row, c("/p.md")).unwrap();
        assert_eq!(t.list, vec![c("/p.md")]);
        assert_eq!(t.step(1, 1), Some(c("/p.md")), "welcome window의 다음 buffer는 목록의 처음");
        let o = t.show(w2, s("a"));
        assert_eq!(o, Outcome { attach: Some("a".into()), focus: None });
        assert_eq!((t.win(1).unwrap().buf.clone(), t.win(w2).unwrap().buf.clone()), (s("a"), s("a")));
        assert!(t.win(1).unwrap().hist.is_empty(), "welcome은 돌아갈 buffer가 아니다");
        assert_eq!(t.list, vec![c("/p.md"), s("a")]);
        // 마지막 window를 닫으면 부른 쪽이 탭을 welcome으로
        t.only(w2);
        assert_eq!(t.close(w2), Err(Refuse::LastWindow));
        t.reset();
        assert!(t.welcome() && t.list.is_empty() && t.wins.len() == 1);
        assert_eq!(t.wins[0].buf, Buf::Welcome);
        assert!(t.wins[0].id > w2, "window 번호는 이어 센다");
        // welcome 상태에서 canvas만 보일 때 세션을 열면 지금 window가 (welcome window가 없다)
        let mut u = Tab::new("");
        u.show(1, c("/q.md"));
        assert_eq!(u.lead(), None);
        let o = u.show_session("b");
        assert_eq!(o.attach.as_deref(), Some("b"));
        assert_eq!(u.win(1).unwrap().buf, s("b"));
    }

    #[test]
    fn removed_buffer_stays_the_alternate_and_comes_back_in_its_place() {
        // A → B, B를 빼면 A로 가고 바로 전 buffer는 뺀 B (nvim `:bdelete` 뒤의 `#`)
        let mut t = Tab::new("a");
        t.show(1, c("/x.md"));
        t.show(1, c("/y.md"));
        assert_eq!(t.list, vec![s("a"), c("/x.md"), c("/y.md")]);
        t.show(1, c("/x.md"));
        t.remove(&c("/x.md")).unwrap();
        assert_eq!(t.win(1).unwrap().buf, c("/y.md"));
        assert_eq!(t.other(1), Some(c("/x.md")), "목록에서 뺀 buffer도 바로 전 buffer");
        // 다시 넣으면 뺀 자리 (끝이 아니라)
        t.relist(&c("/x.md"));
        assert_eq!(t.list, vec![s("a"), c("/x.md"), c("/y.md")]);
        t.show(1, c("/x.md"));
        assert_eq!(t.other(1), Some(c("/y.md")), "한 번 더 누르면 앞 buffer로");
        // 그 사이 목록이 줄었으면 끝을 넘지 않게
        t.remove(&c("/x.md")).unwrap();
        t.remove(&s("a")).unwrap();
        assert_eq!(t.list, vec![c("/y.md")]);
        t.relist(&c("/x.md"));
        assert_eq!(t.list, vec![c("/y.md"), c("/x.md")]);
        // 다른 길로 다시 든 buffer는 뺀 자리를 잊는다, 뺀 적이 없으면 끝에
        t.relist(&c("/z.md"));
        assert_eq!(t.list.last(), Some(&c("/z.md")));
        // 지금 세션을 빼도 바로 전 buffer로 남는다
        let mut u = Tab::new("a");
        u.show(1, s("b"));
        let o = u.remove(&s("b")).unwrap();
        assert_eq!(o.attach.as_deref(), Some("a"));
        assert_eq!(u.win(1).unwrap().buf, s("a"));
        assert_eq!(u.other(1), Some(s("b")));
        u.relist(&s("b"));
        assert_eq!(u.list, vec![s("a"), s("b")]);
        // 지운 세션은 바로 전 buffer에서도 빠진다 (nvim `:bwipeout`)
        u.remove(&s("b")).unwrap();
        u.drop_session("b");
        assert_eq!(u.other(1), None);
        assert!(u.gone.is_empty());
        // 지운 세션이 바로 전 buffer였으면 그 앞 기록으로 넘어가지 않는다 (알리기만), 다른 buffer를 보이면 풀린다
        let mut w = Tab::new("a");
        w.show(1, s("b"));
        w.show(1, s("c"));
        w.drop_session("b");
        assert_eq!(w.other(1), None);
        w.show(1, s("a"));
        assert_eq!(w.other(1), Some(s("c")));
                // 목록에서 빼는 동안 보이지 않던 buffer는 window 기록 그대로
        let mut v = Tab::new("a");
        v.show(1, c("/p.md"));
        v.show(1, s("a"));
        v.remove(&c("/p.md")).unwrap();
        assert_eq!(v.other(1), Some(c("/p.md")), "보이지 않던 것도 기록에 남는다");
        v.wipe(&c("/p.md"));
        assert_eq!(v.other(1), None);
    }

    #[test]
    fn removing_a_hidden_current_session_shows_nothing_new() {
        let mut t = Tab::new("a");
        t.show(1, s("b"));
        t.show(1, c("/p.md"));
        // 세션 b는 숨었다. b를 빼면 지금 세션은 a (보이지 않은 채)
        let o = t.remove(&s("b")).unwrap();
        assert_eq!(o.attach.as_deref(), Some("a"));
        assert_eq!(t.win(1).unwrap().buf, c("/p.md"));
        // 마지막 window의 canvas를 빼면 보이지 않던 지금 세션을 그 window에
        let o = t.remove(&c("/p.md")).unwrap();
        assert_eq!(o.attach, None);
        assert_eq!(t.win(1).unwrap().buf, s("a"));
    }

    #[test]
    fn close_only_and_heir() {
        let mut t = Tab::new("a");
        let w2 = t.split(1, Dir::Row, c("/p.md")).unwrap();
        let w3 = t.split(w2, Dir::Col, c("/q.md")).unwrap();
        assert_eq!(t.order(), vec![1, w2, w3]);
        assert_eq!(t.close(w3), Ok(w2));
        assert_eq!(t.root, Split::Node(Dir::Row, vec![(Split::Leaf(1), 1), (Split::Leaf(w2), 1)]), "한 window만 남은 묶음은 그 window가 된다");
        assert_eq!(t.close(1), Ok(w2));
        assert_eq!(t.root, Split::Leaf(w2));
        assert_eq!(t.close(w2), Err(Refuse::LastWindow));
        let w4 = t.split(w2, Dir::Row, c("/r.md")).unwrap();
        t.only(w4);
        assert_eq!((t.root.clone(), t.wins.len(), t.cur), (Split::Leaf(w4), 1, w4));
        // 세션을 보이던 window를 닫으면 세션은 숨고 지금 세션은 그대로
        assert_eq!(t.session_win(), None);
        assert_eq!(t.session, "a");
    }

    #[test]
    fn rects_with_separators_resize_and_zoom() {
        let mut t = Tab::new("a");
        let w2 = t.split(1, Dir::Row, c("/p.md")).unwrap();
        let area = Rect::new(10, 2, 81, 20);
        let (r, seps) = t.rects(area);
        assert_eq!(r, vec![(1, Rect::new(10, 2, 40, 20)), (w2, Rect::new(51, 2, 40, 20))]);
        assert_eq!(seps, vec![Sep { rect: Rect::new(50, 2, 1, 20), vertical: true }]);
        t.resize(1, Dir::Row, 5, area);
        let (r, _) = t.rects(area);
        assert_eq!((r[0].1.width, r[1].1.width), (45, 35));
        t.resize(w2, Dir::Row, -100, area);
        let (r, _) = t.rects(area);
        assert_eq!((r[0].1.width, r[1].1.width), (79, 1), "옆 window는 한 칸까지");
        t.equalize();
        let (r, _) = t.rects(area);
        assert_eq!((r[0].1.width, r[1].1.width), (40, 40));
        let w3 = t.split(w2, Dir::Col, c("/q.md")).unwrap();
        let (r, seps) = t.rects(area);
        assert_eq!(r[1], (w2, Rect::new(51, 2, 40, 10)), "nvim처럼 앞 것이 반올림한 칸을");
        assert_eq!(r[2], (w3, Rect::new(51, 13, 40, 9)));
        assert_eq!(seps.len(), 2);
        // 세로 나눔 안의 window를 넓히면 바깥 가로 나눔이 바뀐다
        t.resize(w3, Dir::Row, 4, area);
        let (r, _) = t.rects(area);
        assert_eq!((r[0].1.width, r[2].1.width), (36, 44));
        t.toggle_zoom(w3);
        assert_eq!(t.rects(area).0, vec![(w3, area)]);
        assert_eq!(t.shown(), vec![w3]);
        t.toggle_zoom(w3);
        assert_eq!(t.shown().len(), 3);
        // 다른 window가 바뀌면 크게 보기를 그만둔다
        t.toggle_zoom(w3);
        t.show(1, Buf::Session("b".into()));
        assert_eq!(t.zoom, None);
        assert!(t.session_shown());
        // 자리가 모자라 0칸인 window의 크기를 바꿔도 멈추지 않는다
        let tiny = Rect::new(0, 0, 80, 2);
        let mut u = Tab::new("a");
        let mut last = 1;
        for k in 0..4 {
            last = u.split(last, Dir::Col, c(&format!("/{k}.md"))).unwrap();
        }
        for id in u.order() {
            u.resize(id, Dir::Col, 3, tiny);
            u.resize(id, Dir::Col, -3, tiny);
        }
        // 0칸 window도 늘린다
        let mut z = Tab::new("a");
        let w = z.split(1, Dir::Row, c("/z.md")).unwrap();
        let area = Rect::new(0, 0, 41, 5);
        z.resize(1, Dir::Row, 100, area);
        assert_eq!(z.rects(area).0[1].1.width, 1);
        z.resize(w, Dir::Row, -100, area);
        z.resize(w, Dir::Row, 5, area);
        assert!(z.rects(area).0[1].1.width >= 5, "{:?}", z.rects(area).0);
    }

    /// nvim `equalalways` (nvim 0.12를 121×41 칸에서 띄워 잰 모양과 같다. 칸은 nvim이 지금 window에 주는 반올림 한 칸까지 다를 수 있다)
    #[test]
    fn close_and_split_equalize_like_nvim() {
        let area = Rect::new(0, 0, 121, 40);
        let ws = |t: &Tab| t.rects(area).0.iter().map(|(_, r)| r.width).collect::<Vec<_>>();
        let hs = |t: &Tab| t.rects(area).0.iter().map(|(_, r)| r.height).collect::<Vec<_>>();
        let row = |n: usize| {
            let mut t = Tab::new("a");
            let mut ids = vec![1];
            for k in 1..n {
                ids.push(t.split(ids[k - 1], Dir::Row, c(&format!("/{k}.md"))).unwrap());
            }
            (t, ids)
        };
        // 넷 가운데 하나를 닫으면 남은 셋이 같다 (전에는 옆 window가 닫힌 자리를 다 받았다)
        let (mut t, ids) = row(4);
        assert_eq!(ws(&t), vec![30, 29, 30, 29]);
        t.close(ids[1]).unwrap();
        assert_eq!(ws(&t), vec![40, 40, 39]);
        // 크기를 바꾼 뒤에도 그 묶음은 다시 같게
        let (mut t, ids) = row(4);
        t.resize(1, Dir::Row, 30, area);
        assert_eq!(ws(&t), vec![58, 1, 30, 29]);
        t.note_cur(ids[3]);
        t.close(ids[2]).unwrap();
        assert_eq!(ws(&t), vec![40, 40, 39]);
        // 같은 쪽으로 나눌 때 형제가 반보다 크면 묶음 전체를 같게 ([A(80) | B]에서 B를 나누면 셋이 40)
        let (mut t, ids) = row(2);
        t.resize(1, Dir::Row, 20, area);
        assert_eq!(ws(&t), vec![80, 40]);
        t.split(ids[1], Dir::Row, c("/x.md")).unwrap();
        assert_eq!(ws(&t), vec![40, 40, 39]);
        // 다른 쪽으로 나누면 그 쪽(높이)만: 넓이는 그대로 (Row(A 70, B 10, C 39)에서 B를 위아래로)
        let (mut t, ids) = row(3);
        t.resize(1, Dir::Row, 30, area);
        assert_eq!(ws(&t), vec![70, 10, 39]);
        let b2 = t.split(ids[1], Dir::Col, c("/b2.md")).unwrap();
        assert_eq!(ws(&t), vec![70, 10, 10, 39]);
        assert_eq!(t.rects(area).0.iter().find(|(id, _)| *id == b2).map(|(_, r)| r.height), Some(19));
        assert_eq!(hs(&t), vec![40, 20, 19, 40]);
        // [A | Col(B1, B2, B3)]에서 B2를 닫으면 B1·B3만 같은 높이, A 넓이는 그대로
        let (mut t, ids) = row(2);
        let b2 = t.split(ids[1], Dir::Col, c("/b2.md")).unwrap();
        t.split(b2, Dir::Col, c("/b3.md")).unwrap();
        t.resize(1, Dir::Row, 20, area);
        t.resize(ids[1], Dir::Col, 10, area);
        assert_eq!(ws(&t)[0], 80);
        assert_eq!(hs(&t), vec![40, 23, 3, 12]);
        t.note_cur(ids[1]);
        t.close(b2).unwrap();
        assert_eq!((ws(&t), hs(&t)), (vec![80, 40, 40], vec![40, 20, 19]));
    }

    /// 닫은 window의 묶음에 지금 window가 바로 들었으면 그 묶음만, 아니면 모든 window를 그 쪽으로 같게 (nvim `win_close`)
    #[test]
    fn close_equalizes_the_group_or_everything_like_nvim() {
        let area = Rect::new(0, 0, 121, 40);
        let hs = |t: &Tab| t.rects(area).0.iter().map(|(_, r)| r.height).collect::<Vec<_>>();
        // [Col(A1, A2, A3) | Col(B1, B2)], A1은 크게·B1은 작게
        let make = || {
            let mut t = Tab::new("a");
            let b1 = t.split(1, Dir::Row, c("/b1.md")).unwrap();
            let a2 = t.split(1, Dir::Col, c("/a2.md")).unwrap();
            t.split(a2, Dir::Col, c("/a3.md")).unwrap();
            t.split(b1, Dir::Col, c("/b2.md")).unwrap();
            t.resize(1, Dir::Col, 12, area);
            t.resize(b1, Dir::Col, -14, area);
            (t, a2, b1)
        };
        let (mut t, a2, _) = make();
        assert_eq!(hs(&t), vec![25, 1, 12, 6, 33]);
        t.note_cur(1);
        t.close(a2).unwrap();
        assert_eq!(hs(&t), vec![20, 19, 6, 33], "A 묶음만");
        let (mut t, a2, b1) = make();
        t.note_cur(b1);
        t.close(a2).unwrap();
        assert_eq!(hs(&t), vec![20, 19, 20, 19], "지금 window가 다른 묶음이면 모두");
        // 묶음이 window 하나로 줄면 (그 묶음이 사라져) 모두: Row(Col(A1 크게, A2), Col(B1, B2))에서 B1을 닫으면 A1·A2도 같게
        let mut t = Tab::new("a");
        let b1 = t.split(1, Dir::Row, c("/b1.md")).unwrap();
        t.split(1, Dir::Col, c("/a2.md")).unwrap();
        let b2 = t.split(b1, Dir::Col, c("/b2.md")).unwrap();
        t.resize(1, Dir::Col, 10, area);
        assert_eq!(hs(&t), vec![30, 9, 20, 19]);
        t.note_cur(b1);
        assert_eq!(t.close(b1), Ok(b2));
        assert_eq!(hs(&t), vec![20, 19, 40]);
        // 같은 쪽 묶음은 안에서 나뉜 window 수만큼 (Col(A, B, Row(C, Col(D 작게, E))): A를 닫으면 B 1 : Row 2, D·E도 같게)
        let mut t = Tab::new("a");
        let b = t.split(1, Dir::Col, c("/b.md")).unwrap();
        let cc = t.split(b, Dir::Col, c("/c.md")).unwrap();
        let d = t.split(cc, Dir::Row, c("/d.md")).unwrap();
        t.split(d, Dir::Col, c("/e.md")).unwrap();
        t.resize(d, Dir::Col, -4, area);
        t.note_cur(b);
        t.close(1).unwrap();
        assert_eq!(hs(&t), vec![13, 26, 13, 12]);
    }

    #[test]
    fn split_keeps_a_neighbour_group_and_equalize_counts_windows_like_nvim() {
        let area = Rect::new(0, 0, 121, 40);
        let ws = |t: &Tab| t.rects(area).0.iter().map(|(_, r)| r.width).collect::<Vec<_>>();
        let hs = |t: &Tab| t.rects(area).0.iter().map(|(_, r)| r.height).collect::<Vec<_>>();
        // Row(A, Col(B1, B2))에서 A를 나누면 형제가 묶음이라 고르게 하지 않는다: A만 반으로 (nvim 30·29·60)
        let mut t = Tab::new("a");
        let b1 = t.split(1, Dir::Row, c("/b1.md")).unwrap();
        t.split(b1, Dir::Col, c("/b2.md")).unwrap();
        t.split(1, Dir::Row, c("/a2.md")).unwrap();
        assert_eq!(ws(&t), vec![30, 30, 59, 59]);
        // 한 칸 비율도 반으로 (전에는 1 → 1·1이라 셋이 같아졌다)
        assert!(matches!(&t.root, Split::Node(Dir::Row, kids) if kids.iter().map(|(_, w)| *w).collect::<Vec<_>>() == vec![1, 1, 2]), "{:?}", t.root);
        // Col(X 작게, Row(Y, Z))에서 Y를 위아래로 나누면 맨 위 묶음 높이도 window 수대로 (X 13 : Row 26)
        let mut t = Tab::new("a");
        let y = t.split(1, Dir::Col, c("/y.md")).unwrap();
        t.split(y, Dir::Row, c("/z.md")).unwrap();
        t.resize(1, Dir::Col, -10, area);
        assert_eq!(hs(&t)[0], 10);
        t.split(y, Dir::Col, c("/y2.md")).unwrap();
        assert_eq!(hs(&t), vec![13, 13, 12, 26]);
        // `<C-w>=`도 window 수대로: Col(A, Row(C, Col(D, E)))는 A 13 : Row 26
        let mut t = Tab::new("a");
        let cc = t.split(1, Dir::Col, c("/c.md")).unwrap();
        let d = t.split(cc, Dir::Row, c("/d.md")).unwrap();
        t.split(d, Dir::Col, c("/e.md")).unwrap();
        t.resize(1, Dir::Col, 5, area);
        t.equalize();
        assert_eq!(hs(&t), vec![13, 26, 13, 12]);
        // 묶음이 사라져 같은 쪽 묶음 안에 같은 쪽 묶음이 남으면 펼친다 (크기는 그대로): Row(A, Col(B, Row(C, D)))에서 B를 닫으면 Row(A, C, D)
        let mut t = Tab::new("a");
        let b = t.split(1, Dir::Row, c("/b.md")).unwrap();
        let cc = t.split(b, Dir::Col, c("/c.md")).unwrap();
        let d = t.split(cc, Dir::Row, c("/d.md")).unwrap();
        t.resize(1, Dir::Row, 20, area);
        let before = ws(&t);
        t.note_cur(cc);
        t.close(b).unwrap();
        assert_eq!(t.order(), vec![1, cc, d]);
        assert!(matches!(&t.root, Split::Node(Dir::Row, kids) if kids.len() == 3), "{:?}", t.root);
        assert_eq!(ws(&t), vec![before[0], before[2], before[3]]);
        // 그 뒤 같은 쪽으로 나누면 펼친 넷이 같다 (nvim 30·29·30·29)
        t.split(d, Dir::Row, c("/e.md")).unwrap();
        assert_eq!(ws(&t), vec![30, 29, 30, 29]);
    }

    #[test]
    fn follow_replaces_the_list_slot() {
        let mut t = Tab::new("a");
        t.show(1, c("/p.md"));
        t.show(1, s("a"));
        t.replace_session("a", "a2");
        assert_eq!(t.list, vec![s("a2"), c("/p.md")]);
        assert_eq!(t.win(1).unwrap().buf, s("a2"));
        assert_eq!(t.session, "a2");
        // 지운 세션 (지금 것이 아님)
        t.show(1, s("b"));
        assert_eq!(t.drop_session("a2").attach, None);
        assert_eq!(t.list, vec![c("/p.md"), s("b")]);
        // 마지막 세션을 지우면 welcome 상태 (그 window는 바로 전 buffer: canvas)
        assert_eq!(t.drop_session("b").attach.as_deref(), Some(""));
        assert_eq!(t.list, vec![c("/p.md")]);
        assert_eq!(t.win(1).unwrap().buf, c("/p.md"));
        assert!(t.welcome());
        // 옆 canvas window의 바로 전 기록에 있던 옛 세션도 그 자리를 이은 새 세션으로
        let mut u = Tab::new("x");
        let w = u.split(1, Dir::Row, c("/q.md")).unwrap();
        u.replace_session("x", "x2");
        assert_eq!(u.other(w), Some(s("x2")));
        // 바로 전 buffer가 지워진 채 welcome이 된 window도 다른 buffer를 보이면 풀린다
        let mut v = Tab::new("");
        v.show(1, c("/r.md"));
        v.show(1, s("y"));
        v.show(1, c("/z.md"));
        v.drop_session("y");
        assert_eq!(v.other(1), None);
        v.show(1, s("y2"));
        assert_eq!(v.other(1), Some(c("/z.md")));
    }

    #[test]
    fn follow_appends_and_keeps_the_old_session() {
        let mut t = Tab::new("a");
        t.show(1, c("/p.md"));
        t.show(1, s("a"));
        t.append_session("a", "a2");
        assert_eq!(t.list, vec![s("a"), c("/p.md"), s("a2")]);
        assert_eq!(t.win(1).unwrap().buf, s("a2"));
        assert_eq!(t.other(1), Some(s("a")), "옛 세션은 그 window의 바로 전 buffer");
        assert_eq!(t.session, "a2");
        // 지금 세션을 빼면 보인 차례로 옛 세션
        assert_eq!(t.remove(&s("a2")).unwrap().attach.as_deref(), Some("a"));
    }

    #[test]
    fn tabs_count_window_ids_together_and_close_like_vim() {
        let mut cur = Tab::new("a");
        let w2 = cur.split(1, Dir::Row, c("/p.md")).unwrap();
        let mut ring = TabRing::default();
        // 새 탭은 맨 끝, window·탭 번호는 이어 센다 (canvas window 이름이 겹치지 않게)
        let t2 = cur.sibling("");
        assert!(t2.welcome() && t2.cur > w2 && t2.id == 2);
        ring.open(&mut cur, t2);
        assert_eq!((ring.count(), ring.at, cur.id), (2, 1, 2));
        let w = cur.cur;
        assert!(cur.split(w, Dir::Row, c("/q.md")).unwrap() > w);
        ring.go(&mut cur, 0);
        assert_eq!((ring.at, cur.id), (0, 1));
        let t3 = cur.sibling("b");
        ring.open(&mut cur, t3);
        assert_eq!(ring.all(&cur).map(|t| t.id).collect::<Vec<_>>(), vec![1, 2, 3], "맨 끝 (첫 탭에서 열어도)");
        assert_eq!((ring.at, cur.id), (2, 3));
        // 가운데 탭을 닫으면 오른쪽 탭, 마지막 탭이면 왼쪽
        ring.go(&mut cur, 1);
        assert_eq!(ring.close(&mut cur).map(|t| t.id), Some(2));
        assert_eq!((ring.at, cur.id), (1, 3));
        assert_eq!(ring.close(&mut cur).map(|t| t.id), Some(3));
        assert_eq!((ring.at, cur.id, ring.count()), (0, 1, 1));
        assert!(ring.close(&mut cur).is_none(), "마지막 탭은 닫지 않는다 (부른 쪽이 welcome으로)");
        assert!(!ring.go(&mut cur, 3));
        let t4 = cur.sibling("");
        ring.open(&mut cur, t4);
        assert_eq!(ring.only().len(), 1);
        assert_eq!((ring.count(), ring.at, cur.id), (1, 0, 4));
    }

    #[test]
    fn canvas_names() {
        assert!(is_canvas_name("canvas.12"));
        assert!(!is_canvas_name("canvas."));
        assert!(!is_canvas_name("canvas.x"));
        assert_eq!(canvas_id(canvas_name(7)), Some(7));
    }
}
