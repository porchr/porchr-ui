//! 아이콘 세트 (묶음 E, `ui-overhaul.md` 16장): `plain`(기본, 어느 글꼴에나 있는 글리프. 묶음 E 전과 같다)과 `nerd`(Nerd Font 글리프).
//! 프로그램은 nerd font가 깔렸는지 알 수 없어서 사용자가 켠다: `[ui] icons = "nerd"` > 플러그인 `porchr.opt.icons` > `plain`.
//! 글꼴 자체는 터미널 몫이다 (Ghostty `font-family`).
//!
//! nerd 글리프는 모두 Private Use Area라 한 칸으로 센다 (unicode-width). 아이콘 뒤에는 늘 빈칸을 둔다
//! (글꼴에 따라 글리프가 한 칸보다 조금 넓게 그려져도 다음 글자를 덮지 않게).
//! 커서 ❯, 블록 막대 ▌, 구분선, 표·코드 틀, 생각 블록 ▸ ▾, 계획 항목은 두 세트가 같다.

use porchr_proto::ToolKind;
use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// 세션 상태 (트리, 고르기 창): 쉼, 돎, 답 대기(뒤에 수), 끝남
    SessionIdle,
    SessionRunning,
    SessionWaiting,
    SessionExited,
    /// 트리 폴더 (접힘 ▸ / 펼침 ▾ 뒤에 붙는다. plain에는 없다)
    FolderClosed,
    FolderOpen,
    /// 트리 여러 개 고르기에서 고른 줄
    Picked,
    /// 도구 상태
    ToolRunning,
    ToolDone,
    ToolFailed,
    ToolUnknown,
    /// 블록 머리표
    User,
    Plan,
    Permission,
    Question,
    Error,
    /// 에이전트 줄: 턴 진행, 답 대기
    AgentBusy,
    AgentWaiting,
}

impl Icon {
    fn plain(self) -> &'static str {
        match self {
            Icon::SessionIdle => "·",
            Icon::SessionRunning => "▶",
            Icon::SessionWaiting => "?",
            Icon::SessionExited => "○",
            Icon::FolderClosed | Icon::FolderOpen => "",
            Icon::Picked => "●",
            Icon::ToolRunning => "…",
            Icon::ToolDone => "✓",
            Icon::ToolFailed => "✗",
            Icon::ToolUnknown => "?",
            Icon::User => "›",
            Icon::Plan => "☰",
            Icon::Permission => "⚑",
            Icon::Question => "?",
            Icon::Error => "!",
            Icon::AgentBusy => "✻",
            Icon::AgentWaiting => "◆",
        }
    }

    /// Nerd Fonts v3 (이름은 nf-…). 2026-11-04 CaskaydiaCove Nerd Font에 다 있는 것을 확인했다
    fn nerd(self) -> &'static str {
        match self {
            Icon::SessionIdle => "\u{f111}",    // nf-fa-circle
            Icon::SessionRunning => "\u{f04b}", // nf-fa-play
            Icon::SessionWaiting => "\u{f059}", // nf-fa-question_circle
            Icon::SessionExited => "\u{f10c}",  // nf-fa-circle_o
            Icon::FolderClosed => "\u{e5ff}",   // nf-custom-folder (neo-tree 기본)
            Icon::FolderOpen => "\u{e5fe}",     // nf-custom-folder_open
            Icon::Picked => "\u{f00c}",         // nf-fa-check
            Icon::ToolRunning => "\u{f252}",    // nf-fa-hourglass_half
            Icon::ToolDone => "\u{f00c}",       // nf-fa-check
            Icon::ToolFailed => "\u{f00d}",     // nf-fa-times
            Icon::ToolUnknown => "\u{f128}",    // nf-fa-question
            Icon::User => "\u{f007}",           // nf-fa-user
            Icon::Plan => "\u{f0ae}",           // nf-fa-tasks
            Icon::Permission => "\u{f023}",     // nf-fa-lock
            Icon::Question => "\u{f059}",       // nf-fa-question_circle
            Icon::Error => "\u{f071}",          // nf-fa-exclamation_triangle
            Icon::AgentBusy => "\u{f110}",      // nf-fa-spinner
            Icon::AgentWaiting => "\u{f0f3}",   // nf-fa-bell
        }
    }
}

thread_local! {
    static NERD: Cell<bool> = const { Cell::new(false) };
}

/// `[ui] icons`, `porchr.opt.icons`의 값: "nerd" → true, "plain" → false
pub fn parse(v: &str) -> Option<bool> {
    match v {
        "nerd" => Some(true),
        "plain" => Some(false),
        _ => None,
    }
}

pub fn set_nerd(on: bool) {
    NERD.with(|n| n.set(on));
}

pub fn nerd() -> bool {
    NERD.with(|n| n.get())
}

pub fn name() -> &'static str {
    if nerd() {
        "nerd"
    } else {
        "plain"
    }
}

/// 지금 세트의 아이콘
pub fn get(i: Icon) -> &'static str {
    if nerd() {
        i.nerd()
    } else {
        i.plain()
    }
}

/// 도구 종류 아이콘 (nerd일 때만. plain이면 None): 도구 블록에서 상태 아이콘 뒤에 붙는다
pub fn tool_kind(kind: Option<ToolKind>) -> Option<&'static str> {
    if !nerd() {
        return None;
    }
    Some(match kind {
        Some(ToolKind::Read) => "\u{f0f6}",      // nf-fa-file_text_o
        Some(ToolKind::Edit) => "\u{f040}",      // nf-fa-pencil
        Some(ToolKind::Delete) => "\u{f1f8}",    // nf-fa-trash
        Some(ToolKind::Move) => "\u{f0ec}",      // nf-fa-exchange
        Some(ToolKind::Search) => "\u{f002}",    // nf-fa-search
        Some(ToolKind::Execute) => "\u{f120}",   // nf-fa-terminal
        Some(ToolKind::Think) => "\u{f0eb}",     // nf-fa-lightbulb_o
        Some(ToolKind::Fetch) => "\u{f0ac}",     // nf-fa-globe
        Some(ToolKind::SwitchMode) => "\u{f013}", // nf-fa-cog
        Some(ToolKind::Other | ToolKind::Unknown) | None => "\u{f0ad}", // nf-fa-wrench
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrap::str_width;

    const ALL: &[Icon] = &[
        Icon::SessionIdle,
        Icon::SessionRunning,
        Icon::SessionWaiting,
        Icon::SessionExited,
        Icon::FolderClosed,
        Icon::FolderOpen,
        Icon::Picked,
        Icon::ToolRunning,
        Icon::ToolDone,
        Icon::ToolFailed,
        Icon::ToolUnknown,
        Icon::User,
        Icon::Plan,
        Icon::Permission,
        Icon::Question,
        Icon::Error,
        Icon::AgentBusy,
        Icon::AgentWaiting,
    ];

    #[test]
    fn every_icon_is_one_cell() {
        assert!(!nerd(), "기본은 plain");
        for i in ALL {
            let p = i.plain();
            assert!(p.is_empty() || str_width(p) == 1, "{i:?} plain {p}");
            assert_eq!(str_width(i.nerd()), 1, "{i:?} nerd");
        }
        assert_eq!(tool_kind(Some(ToolKind::Execute)), None, "plain에는 종류 아이콘이 없다");
        set_nerd(true);
        assert_eq!(get(Icon::ToolDone), "\u{f00c}");
        for k in [ToolKind::Read, ToolKind::Execute, ToolKind::Unknown] {
            assert_eq!(str_width(tool_kind(Some(k)).unwrap()), 1);
        }
        assert_eq!(name(), "nerd");
        set_nerd(false);
        assert_eq!(get(Icon::ToolDone), "✓");
        assert_eq!((parse("nerd"), parse("plain"), parse("emoji")), (Some(true), Some(false), None));
    }
}
