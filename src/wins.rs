//! 창 이름과 창 저장소. 포커스·창 전용 키맵(`win=`)·배치가 모두 창 이름을 쓴다.
//! 엔진 창 둘(`transcript` 대화 글, `input` 입력 글)과, 옮기는 동안의 내장 부품 창(답 창)이 배치 나무(layout.rs) 위에 이름으로 놓인다.
//! 부품 창이 하나씩 플러그인의 Lua 창으로 옮겨 갔다 (트리·보드·머리줄·진행 줄·작업 줄·바닥 줄: 이름만 엔진이 안다).
//!
//! 플러그인의 Lua 창(panel.rs)도 같은 이름 칸을 쓴다: 이름은 [`WinName::intern`]으로 한 번만 남겨(leak) `Copy` 그대로다.
//!
//! 창 저장소는 창마다 마지막으로 그린 자리와 보이는 곳(`WinView`: 글 칸의 폭·높이, 맨 위 줄)을 갖는다.
//! 그려지는 것이 크기와 맨 위 줄을 정하고, 키 처리(반 화면 넘기기·스크롤)가 그것을 읽는다. 세션을 바꿔도 남는다.

use crate::layout::{Placed, Side};
use ratatui::layout::Rect;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// 창 이름. 지금 이름 다섯(`input`·`transcript`·`permission`·`tree`·`board`)은 porchr-nvim·README·사용자 `init.lua`가 기대서 그대로다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WinName(&'static str);

impl WinName {
    pub const INPUT: WinName = WinName("input");
    pub const TRANSCRIPT: WinName = WinName("transcript");
    /// 답 창 (권한 요청·질문·계획 승인·흐름 문·잡아 둔 글). 화면 플러그인의 Lua 창이다 (porchr-code의 ask 플러그인):
    /// 그 이름의 Lua 창이 없거나 맨 앞 요청을 맡아 보이지 않으면 엔진의 최소판 답 고르기가 이 이름으로 뜬다 (머리줄 자리와 같은 길).
    /// 요청이 있는 동안만 포커스를 받는 자리 이름이고 Tab 차례는 늘 2 (입력창 다음)
    pub const PERMISSION: WinName = WinName("permission");
    /// 세션 트리 (왼쪽). 화면 플러그인의 Lua 창이다 (porchr-code의 tree 플러그인): 내장 창이 아니라 이름만 엔진이 안다
    /// (내장 키맵의 트리 키, 키맵 목록의 창 이름, 보드가 붙은 트리 폭을 볼 때)
    pub const TREE: WinName = WinName("tree");
    /// 맥락 보드 (오른쪽). 화면 플러그인의 Lua 창이다 (porchr-code의 board 플러그인): 이름만 엔진이 안다
    /// (내장 키맵의 보드 키, 키맵 목록의 창 이름, 바닥 안내 줄)
    pub const BOARD: WinName = WinName("board");
    /// 진행 줄 (대화 창 맨 아래, 턴이 도는 동안). 화면 플러그인의 Lua 창이다 (porchr-code의 statusline 플러그인):
    /// 이름만 엔진이 안다 (내장 기본 배치의 자리)
    pub const PROGRESS: WinName = WinName("progress");
    /// 백그라운드 작업 줄·도는 sub 줄 (입력창 밑). 화면 플러그인의 Lua 창
    pub const TASKS: WinName = WinName("tasks");
    /// 머리줄 (입력창 아래). 화면 플러그인의 Lua 창. 그 이름의 창이 없으면 엔진이 그 자리에 최소 상태 한 줄을
    /// 그린다 (`view::draw_status`). 찾기 줄(`/`)도 이 자리에 뜬다
    pub const HEADER: WinName = WinName("header");
    /// 바닥 안내 줄. 화면 플러그인의 Lua 창
    pub const FOOTER: WinName = WinName("footer");
    /// 확인 창 (세션 지우기·보드 항목·칸 지우기·흐름 넘기기·이어받기 충돌). 화면 플러그인의 Lua 창이다 (porchr-code의
    /// confirm 플러그인): 확인 창이 떠 있는 동안 그 이름의 창이 지금 확인 창을 맡아 다 보이면 키는 모두 그 창으로, 아니면 엔진의 최소판
    /// 확인 창 (그 창은 그리지 않는다)
    pub const CONFIRM: WinName = WinName("confirm");
    /// 처음 실행 창 (setup_api.rs. porchr-code pickers 플러그인): 창이 떠 있는 동안 그 이름의 창이 지금 창을 맡아 다 보이면
    /// 키는 모두 그 창으로, 아니면 엔진의 최소판 (그 창은 그리지 않는다)
    pub const SETUP: WinName = WinName("setup");

    /// 플러그인 API에서 쓰는 이름 (`porchr.state().focus`, 창 전용 키맵의 `win`)
    pub fn name(self) -> &'static str {
        self.0
    }

    /// 아무 창 이름 → 창 (플러그인의 Lua 창, 창 전용 키맵의 `win`). 내장 창 이름이면 그 창이고, 처음 보는 이름은 한 번만 남겨 둔다
    /// (창 이름은 플러그인이 정하는 몇 개뿐이다). 찾기만 할 때는 [`WinName::lookup`]
    pub fn intern(name: &str) -> WinName {
        if let Some(b) = BUILTIN.iter().find(|b| b.name.0 == name) {
            return b.name;
        }
        let mut set = NAMES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = set.get(name) {
            return WinName(n);
        }
        let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
        set.insert(leaked);
        WinName(leaked)
    }

    /// 이미 있는 창 이름이면 그 창 (찾기만 하고 남기지 않는다: 아무 글로 찾아도 새지 않게)
    pub fn lookup(name: &str) -> Option<WinName> {
        if let Some(b) = BUILTIN.iter().find(|b| b.name.0 == name) {
            return Some(b.name);
        }
        let set = NAMES.get()?.lock().unwrap_or_else(|e| e.into_inner());
        set.get(name).map(|n| WinName(n))
    }

    /// 엔진·내장 부품 창인가 (아니면 플러그인의 Lua 창 이름). canvas buffer를 보이는 window(`canvas.<번호>`, splits.rs)와 lead가 아닌
    /// session window(`transcript.<번호>`)도 엔진 창이다
    pub fn is_builtin(self) -> bool {
        BUILTIN.iter().any(|b| b.name == self) || crate::splits::is_canvas_name(self.0) || crate::splits::is_session_name(self.0)
    }

    /// 키맵 목록에 보일 이름
    pub fn label(self) -> Cow<'static, str> {
        match self {
            WinName::INPUT => t!("keymap.win_input"),
            WinName::TRANSCRIPT => t!("keymap.win_transcript"),
            WinName::PERMISSION => t!("keymap.win_permission"),
            WinName::TREE => t!("keymap.win_tree"),
            WinName::BOARD => t!("keymap.win_board"),
            w if w.0 == "canvas" || crate::splits::is_canvas_name(w.0) => t!("keymap.win_canvas"),
            w if crate::splits::is_session_name(w.0) => t!("keymap.win_transcript"),
            w => Cow::Borrowed(w.0),
        }
    }

    /// Tab 차례 (작은 것 먼저, None이면 Tab이 들르지 않는다). 지금 차례: 입력 → 답 → 대화 → 트리 → 보드.
    /// 답 창은 Lua 창이어도 엔진이 정한 차례 (2)
    pub fn tab(self) -> Option<u16> {
        if self == WinName::PERMISSION {
            return Some(PERMISSION_TAB);
        }
        // canvas window·lead가 아닌 session window는 대화 창과 같은 차례 (나눔 차례로, state.rs `focus_order`)
        if crate::splits::is_canvas_name(self.0) || crate::splits::is_session_name(self.0) {
            return Some(3);
        }
        BUILTIN.iter().find(|b| b.name == self).and_then(|b| b.tab)
    }

    /// 포커스를 받나
    pub fn focusable(self) -> bool {
        self.tab().is_some()
    }
}

/// 처음 본 창 이름 (한 번만 남긴다, [`WinName::intern`])
static NAMES: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<&'static str>>> = std::sync::OnceLock::new();

/// 내장 창: 이름과 Tab 차례 (포커스를 받는 창만 차례가 있다)
pub struct Builtin {
    pub name: WinName,
    pub tab: Option<u16>,
}

pub const BUILTIN: &[Builtin] = &[Builtin { name: WinName::INPUT, tab: Some(1) }, Builtin { name: WinName::TRANSCRIPT, tab: Some(3) }];

/// 답 창(`permission`)의 Tab 차례: 입력창 다음 (에이전트 줄의 "Tab 답 창으로")
pub const PERMISSION_TAB: u16 = 2;

/// 창의 보이는 곳: 글 칸의 폭·높이 (테두리·여백 안), 맨 위에 보이는 줄
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WinView {
    pub width: usize,
    pub height: usize,
    pub top: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Win {
    /// 그린 자리 (보이지 않으면 0칸)
    pub rect: Rect,
    pub floating: bool,
    /// 이번 화면에 그렸나
    pub shown: bool,
    pub view: WinView,
}

#[derive(Debug, Clone, Default)]
pub struct Wins {
    map: BTreeMap<WinName, Win>,
    /// 마지막으로 그린 화면 크기
    pub screen: Rect,
    /// 포커스가 있었던 창 (뒤가 최근). 창 이동이 후보 여럿 중 최근 창을 고른다
    hist: Vec<WinName>,
}

impl Wins {
    pub fn view(&self, n: WinName) -> WinView {
        self.map.get(&n).map(|w| w.view).unwrap_or_default()
    }

    pub fn view_mut(&mut self, n: WinName) -> &mut WinView {
        &mut self.map.entry(n).or_default().view
    }

    /// 그릴 배치를 푼 결과를 적는다. 보이는 곳(`view`)은 남긴다
    pub fn set_layout(&mut self, screen: Rect, draw: &[Placed]) {
        self.screen = screen;
        for w in self.map.values_mut() {
            w.rect = Rect::default();
            w.shown = false;
            w.floating = false;
        }
        for p in draw {
            let w = self.map.entry(p.name).or_default();
            w.rect = p.rect;
            w.floating = p.floating;
            w.shown = true;
        }
    }

    /// 창 하나의 자리·보이는 곳을 꺼낸다 (session window의 보기를 맞바꿀 때, sessionwin.rs)
    pub fn take(&mut self, n: WinName) -> Option<Win> {
        self.map.remove(&n)
    }

    pub fn put(&mut self, n: WinName, w: Win) {
        self.map.insert(n, w);
    }

    /// 포커스 기록의 이름을 고친다 (lead session window가 바뀌어 이름 `transcript`가 다른 window로 갈 때)
    pub fn rename_hist(&mut self, f: impl Fn(&mut WinName)) {
        self.hist.iter_mut().for_each(f);
    }

    /// 포커스가 있었던 창을 최근 것부터 (닫힌 창의 포커스를 돌려줄 곳)
    pub fn recent_first(&self) -> impl Iterator<Item = WinName> + '_ {
        self.hist.iter().rev().copied()
    }

    /// 마지막으로 그린 자리 (그리지 않았거나 숨었으면 None)
    pub fn rect(&self, n: WinName) -> Option<Rect> {
        self.map.get(&n).filter(|w| w.shown && w.rect.area() > 0).map(|w| w.rect)
    }

    /// 지금 포커스 (그릴 때·창을 옮기기 전에 적는다)
    pub fn note_focus(&mut self, n: WinName) {
        if self.hist.last() != Some(&n) {
            self.hist.retain(|h| *h != n);
            self.hist.push(n);
        }
    }

    /// 최근에 있던 차례 (클수록 최근, 없으면 None)
    pub fn recent(&self, n: WinName) -> Option<usize> {
        self.hist.iter().position(|h| *h == n)
    }

    /// `from`에서 `side` 쪽 옆 창: `nav`(창 이동의 기하, `view::nav_layout`)에서 포커스를 받는 열린 창(`open`) 중에서.
    /// `tab`은 창의 Tab 차례 (Lua 창은 플러그인이 정한다)
    pub fn neighbor(&self, nav: &[(WinName, Rect)], from: WinName, side: Side, open: &dyn Fn(WinName) -> bool, tab: &dyn Fn(WinName) -> Option<u16>) -> Option<WinName> {
        let wins: Vec<(WinName, Rect)> = nav.iter().filter(|(n, _)| *n == from || open(*n)).copied().collect();
        // 최근에 있던 창이 먼저, 한 번도 없던 창끼리는 Tab 차례가 앞인 창 (처음 포커스는 입력창: 전에 돌아갈 창의 기본값이 입력창이었다)
        let prefer = |n: WinName| match self.recent(n) {
            Some(r) => 1_000_000 + r as i64,
            None => -(tab(n).unwrap_or(u16::MAX) as i64),
        };
        crate::layout::neighbor(&wins, from, side, &prefer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Side;

    #[test]
    fn neighbor_prefers_recent_then_tab_order() {
        let r = |x, y, w, h| Rect::new(x, y, w, h);
        let nav = vec![
            (WinName::TREE, r(0, 0, 32, 40)),
            (WinName::TRANSCRIPT, r(32, 0, 100, 30)),
            (WinName::INPUT, r(32, 31, 100, 5)),
            (WinName::HEADER, r(32, 36, 100, 1)),
        ];
        let all = |n: WinName| n.focusable();
        let tab = |n: WinName| n.tab();
        let mut w = Wins::default();
        // 한 번도 있던 적이 없으면 Tab 차례가 앞인 창 (입력창), 머리줄은 포커스를 받지 않는다
        assert_eq!(w.neighbor(&nav, WinName::TREE, Side::Right, &all, &tab), Some(WinName::INPUT));
        w.note_focus(WinName::INPUT);
        w.note_focus(WinName::TRANSCRIPT);
        w.note_focus(WinName::TREE);
        assert_eq!(w.neighbor(&nav, WinName::TREE, Side::Right, &all, &tab), Some(WinName::TRANSCRIPT), "최근에 있던 창");
        assert_eq!(w.neighbor(&nav, WinName::TREE, Side::Right, &|n| all(n) && n != WinName::TRANSCRIPT, &tab), Some(WinName::INPUT), "닫힌 창은 빼고");
        assert_eq!(w.neighbor(&nav, WinName::INPUT, Side::Down, &all, &tab), None, "머리줄 쪽은 가장자리");
    }

    #[test]
    fn intern_keeps_builtin_names_and_one_copy_per_name() {
        assert_eq!(WinName::intern("board"), WinName::BOARD);
        assert!(!WinName::BOARD.is_builtin(), "보드는 화면 플러그인의 Lua 창");
        // 세션 트리는 화면 플러그인의 Lua 창: 이름은 엔진이 알지만 내장 창이 아니다
        assert_eq!(WinName::intern("tree"), WinName::TREE);
        assert!(!WinName::TREE.is_builtin());
        let a = WinName::intern("panel");
        let b = WinName::intern(&String::from("panel"));
        assert_eq!(a, b);
        assert!(std::ptr::eq(a.name(), b.name()), "같은 이름은 한 번만 남긴다");
        assert!(!a.is_builtin() && !a.focusable() && a.tab().is_none());
        assert_eq!(a.name(), "panel");
        assert_eq!(WinName::lookup("panel"), Some(a));
        assert_eq!(WinName::lookup("never-opened-window"), None, "찾기만 하면 남기지 않는다");
        assert_eq!(WinName::lookup("never-opened-window"), None);
    }
}
