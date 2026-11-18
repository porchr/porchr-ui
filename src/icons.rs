//! 아이콘 세트 (묶음 E, `ui-overhaul.md` 16장): `plain`(기본, 어느 글꼴에나 있는 글리프. 묶음 E 전과 같다)과 `nerd`(Nerd Font 글리프).
//! 프로그램은 nerd font가 깔렸는지 알 수 없어서 사용자가 켠다: `[ui] icons = "nerd"` > 플러그인 `porchr.opt.icons` > `plain`.
//! 글꼴 자체는 터미널 몫이다 (Ghostty `font-family`).
//!
//! nerd 글리프는 모두 Private Use Area라 한 칸으로 센다 (unicode-width). 아이콘 뒤에는 늘 빈칸을 둔다
//! (글꼴에 따라 글리프가 한 칸보다 조금 넓게 그려져도 다음 글자를 덮지 않게).
//! 커서 ❯, 블록 막대 ▌, 구분선, 표·코드 틀, 생각 블록 ▸ ▾, 계획 항목은 두 세트가 같다.
//!
//! **도는 아이콘** (에이전트 줄의 턴 진행, 트리·고르기 창의 도는 세션): 두 세트 모두 Claude Code와 같은 글리프 애니메이션
//! `· ✢ ✳ ✶ ✻ ✽`(갔다가 돌아온다, 120ms마다)이다 (사용자 요청 2026-11-04). 지금 칸은 시각으로 정하고(`spinner`),
//! 도는 것이 보이는 동안 porchr-ui가 다음 칸 때에 깨어나 다시 그린다 (`spinner_deadline`, `UiState::spinning`)

use porchr_proto::ToolKind;
use std::cell::Cell;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// 도는 아이콘의 칸 (Claude Code의 macOS 글리프). 갔다가 돌아온다
const SPINNER: &[&str] = &["·", "✢", "✳", "✶", "✻", "✽", "✽", "✻", "✶", "✳", "✢", "·"];
/// 한 칸의 시간 (Claude Code와 같다)
const SPINNER_STEP: Duration = Duration::from_millis(120);
/// 시험은 한 칸(✻)에 멈춰 둔다 (그린 화면이 시각에 따라 바뀌지 않게)
#[cfg(test)]
const FROZEN_DEFAULT: Option<usize> = Some(4);
#[cfg(not(test))]
const FROZEN_DEFAULT: Option<usize> = None;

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
    /// 트리 여러 개 고르기에서 고른 줄 (SessionRunning은 도는 아이콘)
    Picked,
    /// 도구 상태
    ToolRunning,
    ToolDone,
    ToolFailed,
    ToolUnknown,
    /// 블록 머리표
    Plan,
    Permission,
    Question,
    Error,
    /// 에이전트 줄: 턴 진행, 답 대기
    AgentBusy,
    AgentWaiting,
    /// 백그라운드 작업 줄 (로드맵 8b3). 도는 아이콘이 아니다: 턴이 없을 때도 보여서 다시 그릴 때가 없다
    Background,
    /// 받은 글·sub의 끝 보고 블록 머리 (세션 우편함, 로드맵 P4-2b)
    Mail,
    MailReport,
    /// 흐름: 사용자의 문(권한 요청 블록 머리), 앞 단계 보고 블록 머리 (로드맵 P4-3b)
    FlowGate,
    FlowReport,
    /// 입력창 밑 도는 sub 줄 (로드맵 P4-2b)
    Subs,
    /// 이름 앞 세션 출처 (트리·머리줄·세션 고르기, porchr#10): fork한 세션(porchr 세션 fork, fork로 이어받기), 이어받은 세션
    Forked,
    Adopted,
    /// 사용량 한도 자동 이어 가기 줄 (로드맵 P4-4b): 기다리는 중, 이어 갔다, 그만둠
    AutoWaiting,
    AutoContinued,
    AutoStopped,
    /// 맥락 보드 항목 (단계 5-2): 결정, 정할 것, 할 일, 끝난 것(할 일·정할 것), 메모
    BoardDecision,
    BoardQuestion,
    BoardTodo,
    BoardDone,
    BoardNote,
    /// 사용자 칸의 항목 (ADR-0021)
    BoardCustom,
    /// 알림 창 제목 (주의·오류. plain에는 없다)
    NotifyWarn,
    NotifyError,
}

impl Icon {
    fn plain(self) -> &'static str {
        match self {
            Icon::SessionIdle => "·",
            Icon::SessionRunning | Icon::AgentBusy => spinner(),
            Icon::SessionWaiting => "?",
            Icon::SessionExited => "○",
            Icon::FolderClosed | Icon::FolderOpen => "",
            Icon::Picked => "●",
            Icon::ToolRunning => "…",
            Icon::ToolDone => "✓",
            Icon::ToolFailed => "✗",
            Icon::ToolUnknown => "?",
            Icon::Plan => "☰",
            Icon::Permission => "⚑",
            Icon::Question => "?",
            Icon::Error => "!",
            Icon::AgentWaiting => "◆",
            Icon::Background => "↻",
            Icon::Mail => "✉",
            Icon::MailReport => "↩",
            Icon::FlowGate => "⇥",
            Icon::FlowReport => "⇤",
            Icon::Subs => "⇉",
            Icon::Forked => "⑂",
            Icon::Adopted => "⤷",
            Icon::AutoWaiting => "⏸",
            Icon::AutoContinued => "▶",
            Icon::AutoStopped => "■",
            Icon::BoardDecision => "◆",
            Icon::BoardQuestion => "?",
            Icon::BoardTodo => "○",
            Icon::BoardDone => "✓",
            Icon::BoardNote => "·",
            Icon::BoardCustom => "▪",
            Icon::NotifyWarn | Icon::NotifyError => "",
        }
    }

    /// Nerd Fonts v3 (이름은 nf-…). 2026-11-04 CaskaydiaCove Nerd Font에 다 있는 것을 확인했다
    fn nerd(self) -> &'static str {
        match self {
            // 쉼·끝남은 작은 점 (nf-fa-circle의 절반 크기, 사용자 요청 2026-11-04)
            Icon::SessionIdle => "\u{f444}",    // nf-oct-dot_fill
            Icon::SessionRunning | Icon::AgentBusy => spinner(),
            Icon::SessionWaiting => "\u{f059}", // nf-fa-question_circle
            Icon::SessionExited => "\u{f4c3}",  // nf-oct-dot
            Icon::FolderClosed => "\u{e5ff}",   // nf-custom-folder (neo-tree 기본)
            Icon::FolderOpen => "\u{e5fe}",     // nf-custom-folder_open
            Icon::Picked => "\u{f00c}",         // nf-fa-check
            Icon::ToolRunning => "\u{f252}",    // nf-fa-hourglass_half
            Icon::ToolDone => "\u{f00c}",       // nf-fa-check
            Icon::ToolFailed => "\u{f00d}",     // nf-fa-times
            Icon::ToolUnknown => "\u{f128}",    // nf-fa-question
            Icon::Plan => "\u{f0ae}",           // nf-fa-tasks
            Icon::Permission => "\u{f023}",     // nf-fa-lock
            Icon::Question => "\u{f059}",       // nf-fa-question_circle
            Icon::Error => "\u{f071}",          // nf-fa-exclamation_triangle
            Icon::AgentWaiting => "\u{f0f3}",   // nf-fa-bell
            Icon::Background => "\u{f085}",     // nf-fa-cogs
            Icon::Mail => "\u{f0e0}",           // nf-fa-envelope
            Icon::MailReport => "\u{f112}",     // nf-fa-reply
            Icon::FlowGate => "\u{f064}",       // nf-fa-share
            Icon::FlowReport => "\u{f090}",     // nf-fa-sign_in
            Icon::Subs => "\u{f0e8}",           // nf-fa-sitemap
            Icon::Forked => "\u{f402}",         // nf-oct-repo_forked
            Icon::Adopted => "\u{f02fa}",       // nf-md-import (Supplementary PUA, 2026-11-18 CaskaydiaCove Nerd Font에 있다)
            Icon::AutoWaiting => "\u{f252}",    // nf-fa-hourglass_half
            Icon::AutoContinued => "\u{f04b}",  // nf-fa-play
            Icon::AutoStopped => "\u{f04d}",    // nf-fa-stop
            // 맥락 보드 (2026-11-05 CaskaydiaCove Nerd Font cmap에 있는 것을 확인했다)
            Icon::BoardDecision => "\u{f02e}",  // nf-fa-bookmark
            Icon::BoardQuestion => "\u{f059}",  // nf-fa-question_circle
            Icon::BoardTodo => "\u{f096}",      // nf-fa-square_o
            Icon::BoardDone => "\u{f046}",      // nf-fa-check_square_o
            Icon::BoardNote => "\u{f24a}",      // nf-fa-sticky_note_o
            Icon::BoardCustom => "\u{f02b}",    // nf-fa-tag
            Icon::NotifyWarn => "\u{f071}",     // nf-fa-exclamation_triangle
            Icon::NotifyError => "\u{f057}",    // nf-fa-times_circle
        }
    }
}

thread_local! {
    static NERD: Cell<bool> = const { Cell::new(false) };
    /// 도는 아이콘을 한 칸에 멈춰 둔다 (시험)
    static FROZEN: Cell<Option<usize>> = const { Cell::new(FROZEN_DEFAULT) };
}

/// 도는 아이콘이 시작한 때 (모든 도는 아이콘이 같은 칸을 보인다)
fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// 도는 아이콘의 지금 칸
pub fn spinner() -> &'static str {
    let i = FROZEN.with(|f| f.get()).unwrap_or_else(|| (start().elapsed().as_millis() / SPINNER_STEP.as_millis()) as usize);
    SPINNER[i % SPINNER.len()]
}

/// 도는 아이콘의 다음 칸 때 (그때 다시 그린다)
pub fn spinner_deadline() -> Instant {
    let step = SPINNER_STEP.as_millis();
    let next = (start().elapsed().as_millis() / step + 1) * step;
    start() + Duration::from_millis(next as u64)
}

#[cfg(test)]
pub fn freeze_spinner(at: Option<usize>) {
    FROZEN.with(|f| f.set(at));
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
        Icon::Plan,
        Icon::Permission,
        Icon::Question,
        Icon::Error,
        Icon::AgentBusy,
        Icon::AgentWaiting,
        Icon::Background,
        Icon::Mail,
        Icon::MailReport,
        Icon::FlowGate,
        Icon::FlowReport,
        Icon::Subs,
        Icon::Forked,
        Icon::Adopted,
        Icon::BoardDecision,
        Icon::BoardQuestion,
        Icon::BoardTodo,
        Icon::BoardDone,
        Icon::BoardNote,
        Icon::BoardCustom,
    ];

    #[test]
    fn spinner_turns_like_claude_code() {
        assert_eq!(get(Icon::AgentBusy), "✻", "시험에서는 ✻에 멈춰 있다");
        assert_eq!(get(Icon::SessionRunning), get(Icon::AgentBusy), "트리의 도는 세션도 같은 아이콘");
        set_nerd(true);
        assert_eq!(get(Icon::SessionRunning), "✻", "nerd도 같은 애니메이션");
        set_nerd(false);
        let frames: Vec<&str> = (0..SPINNER.len()).map(|i| {
            freeze_spinner(Some(i));
            spinner()
        }).collect();
        assert_eq!(frames.join(""), "·✢✳✶✻✽✽✻✶✳✢·");
        freeze_spinner(None);
        let d = spinner_deadline();
        assert!(d > Instant::now() && d <= Instant::now() + SPINNER_STEP, "다음 칸은 120ms 안");
        assert!(SPINNER.contains(&spinner()));
        freeze_spinner(FROZEN_DEFAULT);
    }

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
