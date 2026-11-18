//! 창 이름과 창 저장소 (로드맵 UP-2a1, ADR-0039). 포커스·창 전용 키맵(`win=`)·배치가 모두 창 이름을 쓴다.
//! 엔진 창 둘(`transcript` 대화 글, `input` 입력 글)과, 옮기는 동안의 내장 부품 창(트리·보드·답 창·머리줄·진행 줄·작업 줄·바닥 줄)이
//! 배치 나무(layout.rs) 위에 이름으로 놓인다. UP-3부터 부품 창이 하나씩 플러그인의 Lua 창으로 옮겨 간다.
//!
//! 창 저장소는 창마다 마지막으로 푼 자리(그린 자리, 창 이동 기하의 붙은 자리)와 보이는 곳(`WinView`: 글 칸의 폭·높이, 맨 위 줄)을 갖는다.
//! 그려지는 것이 크기와 맨 위 줄을 정하고, 키 처리(반 화면 넘기기·스크롤)가 그것을 읽는다. 세션을 바꿔도 남는다.

use crate::layout::{Placed, Side};
use ratatui::layout::Rect;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// 창 이름. 지금 이름 다섯(`input`·`transcript`·`permission`·`tree`·`board`)은 porchr-nvim·README·사용자 `init.lua`가 기대서 그대로다 (A3)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WinName(&'static str);

impl WinName {
    pub const INPUT: WinName = WinName("input");
    pub const TRANSCRIPT: WinName = WinName("transcript");
    pub const PERMISSION: WinName = WinName("permission");
    /// 세션 트리 (왼쪽, 묶음 C)
    pub const TREE: WinName = WinName("tree");
    /// 맥락 보드 (오른쪽, 단계 5-2)
    pub const BOARD: WinName = WinName("board");
    /// 진행 줄 (대화 창 맨 아래, 턴이 도는 동안)
    pub const PROGRESS: WinName = WinName("progress");
    /// 백그라운드 작업 줄·도는 sub 줄 (입력창 밑)
    pub const TASKS: WinName = WinName("tasks");
    /// 머리줄 (입력창 아래, ADR-0019)
    pub const HEADER: WinName = WinName("header");
    /// 바닥 안내 줄 (내장 키맵일 때)
    pub const FOOTER: WinName = WinName("footer");

    /// 플러그인 API에서 쓰는 이름 (`porchr.state().focus`, 창 전용 키맵의 `win`)
    pub fn name(self) -> &'static str {
        self.0
    }

    /// 포커스를 받는 창의 이름 → 창 (창 전용 키맵·`mode.define{focus}`가 받는다). 지금은 내장 창만
    pub fn from_name(name: &str) -> Option<WinName> {
        BUILTIN.iter().filter(|b| b.tab.is_some()).map(|b| b.name).find(|w| w.0 == name)
    }

    /// 키맵 목록에 보일 이름
    pub fn label(self) -> Cow<'static, str> {
        match self {
            WinName::INPUT => t!("keymap.win_input"),
            WinName::TRANSCRIPT => t!("keymap.win_transcript"),
            WinName::PERMISSION => t!("keymap.win_permission"),
            WinName::TREE => t!("keymap.win_tree"),
            WinName::BOARD => t!("keymap.win_board"),
            w => Cow::Borrowed(w.0),
        }
    }

    /// Tab 차례 (작은 것 먼저, None이면 Tab이 들르지 않는다). 지금 차례: 입력 → 답 → 대화 → 트리 → 보드
    pub fn tab(self) -> Option<u16> {
        BUILTIN.iter().find(|b| b.name == self).and_then(|b| b.tab)
    }

    /// 포커스를 받나
    pub fn focusable(self) -> bool {
        self.tab().is_some()
    }
}

/// 내장 창: 이름과 Tab 차례 (포커스를 받는 창만 차례가 있다)
pub struct Builtin {
    pub name: WinName,
    pub tab: Option<u16>,
}

pub const BUILTIN: &[Builtin] = &[
    Builtin { name: WinName::INPUT, tab: Some(1) },
    Builtin { name: WinName::PERMISSION, tab: Some(2) },
    Builtin { name: WinName::TRANSCRIPT, tab: Some(3) },
    Builtin { name: WinName::TREE, tab: Some(4) },
    Builtin { name: WinName::BOARD, tab: Some(5) },
    Builtin { name: WinName::PROGRESS, tab: None },
    Builtin { name: WinName::TASKS, tab: None },
    Builtin { name: WinName::HEADER, tab: None },
    Builtin { name: WinName::FOOTER, tab: None },
];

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
    /// 창 이동 기하의 자리: 떠 있는 창도 붙었을 때의 자리, 숨은 입력창도 (layout `Mode::Nav`)
    pub dock: Rect,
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
    pub fn get(&self, n: WinName) -> Option<&Win> {
        self.map.get(&n)
    }

    pub fn view(&self, n: WinName) -> WinView {
        self.map.get(&n).map(|w| w.view).unwrap_or_default()
    }

    pub fn view_mut(&mut self, n: WinName) -> &mut WinView {
        &mut self.map.entry(n).or_default().view
    }

    /// 배치를 푼 결과를 적는다. 보이는 곳(`view`)은 남긴다
    pub fn set_layout(&mut self, screen: Rect, draw: &[Placed], nav: &[Placed]) {
        self.screen = screen;
        for w in self.map.values_mut() {
            w.rect = Rect::default();
            w.dock = Rect::default();
            w.shown = false;
            w.floating = false;
        }
        for p in draw {
            let w = self.map.entry(p.name).or_default();
            w.rect = p.rect;
            w.floating = p.floating;
            w.shown = true;
        }
        for p in nav {
            self.map.entry(p.name).or_default().dock = p.rect;
        }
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

    /// `from`에서 `side` 쪽 옆 창 (포커스를 받고 `open`인 창 중에서, 붙은 자리의 기하로)
    pub fn neighbor(&self, from: WinName, side: Side, open: &dyn Fn(WinName) -> bool) -> Option<WinName> {
        let wins: Vec<(WinName, Rect)> = self.map.iter().filter(|(n, w)| n.focusable() && (**n == from || open(**n)) && w.dock.area() > 0).map(|(n, w)| (*n, w.dock)).collect();
        crate::layout::neighbor(&wins, from, side, &|n| self.recent(n))
    }
}
