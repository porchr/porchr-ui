//! 키 → 동작 (내장 키맵). 동작마다 이름이 있어서 Lua 플러그인(porchr-nvim)이 키를 다시 묶는다 (ADR-0007).
//! 플러그인이 없거나 고장 나면 이 키맵으로 돈다 (ADR-0011). 모드 없는 최소판이다 (ADR-0016).
//! 플러그인이 `porchr.opt.builtin_keys = false`로 끄면 전역 키(Ctrl+Q 등, Tab)와 대화 창 기본 키는 쓰지 않는다.
//! 입력창 글 편집 키(Enter 보내기, Alt·Shift+Enter, BS, 화살표, Ctrl+W/A/E)는 그래도 남는다 (INSERT 같은 글을 받는 모드에서.
//! normal·visual에서는 화살표 등이 vim 이동이 된다: plugin.rs `normal_fallback`). vim 편집 동작(이동·연산자·편집)은 내장 키맵에 묶지 않는다.
//! 키 제약: F키를 쓰지 않는다. Option+숫자는 AeroSpace가 쓴다. Ctrl+C는 입력 지우기일 뿐 중단이 아니다 (불만 ④).
//! 내장 키맵은 사용자 tmux가 prefix 없이 잡는 키(Ctrl+h/j/k/l, Ctrl+\, Ctrl+Shift+h/l/c)와 prefix(Ctrl+B)를 쓰지 않는다
//! (ADR-0015). 플러그인은 normal 계열 모드에 Ctrl+h/j/k/l을 묶는다 (ADR-0017, 사용자 tmux `is_vim`에 porchr-ui).
//! 입력창의 Ctrl+J(줄바꿈)는 사용자 tmux에서는 오지 않지만 Alt+Enter·Shift+Enter가 있다.
//! 답 창(권한 요청·질문)의 키는 ask.rs가 플러그인 키맵보다 먼저 받는다. 여기 `WinName::PERMISSION`은 답 창이 쓰지 않은 키다.
//! 세션 트리(`WinName::TREE`, 묶음 C)의 내장 키는 ↑↓ ←(접기) →(펴기) PgUp PgDn(반 화면) H(모든 세션 ↔ 띄운 폴더 아래)
//! Home End Enter Del Esc뿐이다 (여러 개 고르기는 플러그인 키맵으로).
//! 맥락 보드(`WinName::BOARD`, 단계 5-2)도 같다: Ctrl+P 열기/닫기, 보드에서 ↑↓ Home End PgUp PgDn Enter Del Esc (더하기·고치기는 플러그인 키맵으로).
//! 세션 찾기 창(단계 6-2)은 Ctrl+F로 연다. 창 안의 키(↑↓·Ctrl+N/P·Enter·Esc·Ctrl+T)는 창이 먼저 받는다 (search_all.rs).

use crate::complete::Compl;
use crate::edit::{Cmd, Motion, Operator, TextObj};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::borrow::Cow;

/// 포커스는 창 이름이다 (로드맵 UP-2a1, wins.rs). 창 전용 키맵(`win=`)·`mode.define{focus}`도 같은 이름
pub use crate::wins::WinName;

/// 내장 키맵 표의 "어디서": 어디서나, 자동완성 창이 떠 있을 때, 그 창
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Global,
    Completion,
    Win(WinName),
}

impl Place {
    /// 키맵 목록에 보일 이름 (창이면 `WinName::label`)
    pub fn label(self) -> Cow<'static, str> {
        match self {
            Place::Global => t!("keymap.place_global"),
            Place::Completion => t!("keymap.place_completion"),
            Place::Win(f) => f.label(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Submit,
    Newline,
    ClearInput,
    Backspace,
    DeleteWordBack,
    Delete,
    Left,
    Right,
    Home,
    End,
    Up,
    Down,
    FocusNext,
    FocusPrev,
    FocusInput,
    BlockNext,
    BlockPrev,
    BlockFirst,
    BlockLast,
    BlockPageUp,
    BlockPageDown,
    BlockToggle,
    /// 전부 펴기 (도구는 명령·입력 전체·결과 전체, 고치기-2)
    BlockFull,
    /// 한 단계 접기 (도구: 전부 → 30줄 → 접힘)
    BlockClose,
    /// 본문 접기 (로드맵 T-2b, vim `zo` `zC` `zA` `zR` `zM` `zj` `zk` `[z` `]z` `zv`). 블록 하나가 접기 하나다
    BlockOpen,
    BlockCloseAll,
    BlockToggleAll,
    BlockOpenEvery,
    BlockCloseEvery,
    BlockNextFold,
    BlockPrevFold,
    BlockFoldStart,
    BlockFoldEnd,
    BlockReveal,
    /// 끝난 도구 블록 숨기기를 켜고 끈다 (porchr#9): 이어진 숨긴 블록은 자리 줄 하나로 남는다
    TranscriptToggleTools,
    /// 커서가 있는 블록의 원문(에이전트 글은 Markdown, 도구는 명령과 결과 전체)을 복사한다 (묶음 D-2, 대화 창에서만)
    BlockYank,
    PermissionAllow,
    PermissionDeny,
    AskFocus,
    SessionPick,
    TreeToggle,
    TreeDown,
    TreeUp,
    TreeFirst,
    TreeLast,
    TreeOpen,
    TreeNew,
    /// 커서 줄의 main 아래에 sub 세션 (sub 줄이면 그 main, 로드맵 P4-1). 내장 키는 없다
    TreeNewSub,
    TreeDelete,
    TreeSelect,
    TreeCancel,
    TreePrevFolder,
    TreeNextFolder,
    TreeCollapse,
    TreeExpand,
    TreeFold,
    TreeHalfDown,
    TreeHalfUp,
    /// 포커스가 있는 Lua 창의 엔진 커서 (플러그인 API 3, `cursor = "engine"`, 로드맵 UP-2a2). 숫자 접두를 센다
    WinCursorDown,
    WinCursorUp,
    WinCursorFirst,
    WinCursorLast,
    WinCursorHalfDown,
    WinCursorHalfUp,
    TreeScope,
    /// 지금 main만 보기 ↔ 그 전 범위 (로드맵 P4-1, ADR-0018)
    TreeScopeMain,
    /// 커서 줄의 세션 id(폴더 줄이면 폴더 경로)를 복사한다 (로드맵 T9)
    TreeYank,
    /// 트리 넓게 ↔ 되돌리기 (neo-tree `e` toggle_auto_expand_width): 보이는 줄 중 가장 긴 것에 맞춘다 (화면 폭의 60%까지)
    TreeToggleWidth,
    /// 맥락 보드 (단계 5-2, board.rs): 열기/닫기(열면 보드로), 대화 창의 지금 블록(visual이면 고른 글)을 보드에
    BoardToggle,
    BoardAddBlock,
    /// 보드 안 동작 (보드에 있을 때만 먹는다)
    BoardDown,
    BoardUp,
    BoardFirst,
    BoardLast,
    BoardPrevSection,
    BoardNextSection,
    BoardOpen,
    BoardPreview,
    BoardAdd,
    BoardEdit,
    BoardDone,
    BoardDelete,
    BoardFold,
    BoardHalfDown,
    BoardHalfUp,
    /// 이 세션에 칸 더하기 (ADR-0021), 커서 줄의 칸·항목 정보
    BoardSectionAdd,
    BoardInfo,
    /// `/clear` 앞 세션의 보드에서 항목을 골라 복사한다 (ADR-0033)
    BoardCopyPrev,
    SessionDelete,
    /// 지금 세션 이름 바꾸기 창 (로드맵 U-a, `session.rename`), 지금 세션 정보 창, 지금 세션 id 복사
    SessionRename,
    SessionInfo,
    SessionYank,
    /// 구독 사용량 창 (로드맵 U-c, 코어가 모든 세션에서 모은 값)
    UsageView,
    /// 권한 모드를 다음 것으로 (Claude Code 터미널의 Shift+Tab 차례, 로드맵 U-b, `session.permission_mode.set`)
    PermissionModeNext,
    /// 트리 커서 줄 세션의 이름 바꾸기 (neo-tree `r`)
    TreeRename,
    /// 트리 커서 줄 세션을 fork (로드맵 U-d2, ADR-0038 결정 5): 같은 폴더에 새 세션, 그 대화는 커서 세션의 대화를 이어받는다
    TreeFork,
    /// 트리 커서 줄을 같은 묶음의 아래·위 줄과 맞바꾼다 (로드맵 U-a, 차례는 코어가 가진다)
    TreeMoveDown,
    TreeMoveUp,
    SessionNextWaiting,
    SessionPrev,
    SessionNext,
    SessionOther,
    KeymapList,
    KeymapWindow,
    NotifyHistory,
    InputToggle,
    InputOpen,
    WindowLeft,
    WindowDown,
    WindowUp,
    WindowRight,
    Cancel,
    NewSession,
    /// 폴더를 골라 새 세션 (로드맵 5b T8, folder_pick.rs): 세션을 연 폴더(최근 순)나 경로를 친다. 내장 키는 없다
    NewSessionFolder,
    /// 에이전트 세션 이어받기 창 (로드맵 U-d2, ADR-0038, adopt.rs): 그 CLI 기록의 세션을 고르거나 id·이름을 친다. 내장 키는 없다
    SessionAdopt,
    /// 지금 세션 fork (로드맵 U-d2, ADR-0038 결정 5): 같은 폴더에 새 세션, 그 대화는 이 세션의 대화를 이어받는다. 내장 키는 없다
    SessionFork,
    /// 지금 세션의 폴더에 sub 세션: 지금 세션이 main이면 그 아래, sub면 그 main 아래 (로드맵 P4-1, ADR-0018). 내장 키는 없다
    NewSubSession,
    /// 도는 백그라운드 작업을 띄운 도구 블록으로 (로드맵 8b3). 누를 때마다 다음 작업으로 돈다. 내장 키는 없다
    TasksJump,
    /// 지금 main의 도는 sub로 (로드맵 P4-2b, 입력창 밑 도는 sub 줄). main에서는 첫 sub, sub에서는 다음 sub, 끝이면 main으로. 내장 키는 없다
    SubsJump,
    /// 흐름 보기 창 (로드맵 P4-3b, ADR-0036 결정 7): 지금 세션이 든 흐름의 단계 줄·상태·보고 미리 보기. 내장 키는 없다
    FlowView,
    /// 흐름을 직접 넘긴다 (로드맵 P4-3b, ADR-0036 결정 2): 입력창의 글(비었으면 에이전트의 마지막 글)이 보고. 확인 창을 거친다. 내장 키는 없다
    FlowHandoff,
    Reconnect,
    Quit,
    /// 찾기 (묶음 D-3, search.rs): 지금 창(대화 창·입력창)의 글. `/` `?`는 찾기 줄(머리줄 자리)을 연다
    SearchForward,
    SearchBackward,
    SearchNext,
    SearchPrev,
    SearchWordForward,
    SearchWordBackward,
    SearchClear,
    /// `g*` `g#` (낱말 일부도), `gd` `gD` (글에서 처음 나오는 곳), 로드맵 T-2b
    SearchPartForward,
    SearchPartBackward,
    SearchDeclaration,
    /// 세션 찾기 창 (단계 6-2, search_all.rs): 세션을 넘어 코어 색인에서 찾는다 (ADR-0026)
    SearchSessions,
    /// 커서 낱말(visual이면 고른 글)로 세션 찾기 창을 연다 (LazyVim `<leader>sw`)
    SearchSessionsWord,
    /// 턴 점프 (묶음 D-3, 대화 창): 앞·다음 사용자 질문 블록
    TurnNext,
    TurnPrev,
    /// 마크 (묶음 D-3, 대화 창). 키 처리기가 글자 하나를 더 받는다 (`ma`, `'a`, `` `a ``)
    MarkSet,
    MarkJump,
    MarkJumpLine,
    /// 뛰기 목록·바꾼 곳 목록·마크 사이 (로드맵 T-2b, inmarks.rs). 바꾼 곳 목록은 입력창만
    JumpOlder,
    JumpNewer,
    ChangeOlder,
    ChangeNewer,
    MarkNext,
    MarkPrev,
    MarkNextLine,
    MarkPrevLine,
    /// 입력창 글을 `$EDITOR`로 편집한다 (묶음 D-3, Claude Code의 Ctrl+G)
    EditorOpen,
    /// 글자·자리 정보와 주소 열기 (로드맵 T-2b): `ga` `g8` `g Ctrl+g` `gx`. 지금 창(입력창·대화 창)의 커서
    CharInfo,
    ByteInfo,
    PositionInfo,
    OpenUnderCursor,
    /// 글자 하나를 더 받는 vim 동작 (로드맵 T-2): `f F t T` 글자 찾기, `r` 글자 바꾸기, INSERT `Ctrl+v` 그대로 넣기,
    /// INSERT `Ctrl+r` 레지스터 넣기
    FindForward,
    FindBackward,
    TillForward,
    TillBackward,
    ReplaceChar,
    InsertLiteral,
    InsertRegister,
    /// 테마를 미리 보며 고른다 (묶음 E, LazyVim Colorscheme with Preview)
    ThemePick,
    /// 처음 실행 창을 다시 연다 (7-1a, setup.rs, ADR-0024): 새 세션의 권한 모드를 다시 고른다
    SetupPermission,
    /// vim 편집 (묶음 D, edit.rs). 입력창에서 먹는다. 대화 창(읽기 전용 버퍼, 묶음 D-2)은 이동·고르기·복사만
    Motion(Motion),
    TextObj(TextObj),
    /// INSERT `Ctrl+o`: normal 명령 하나를 하고 INSERT로 돌아온다 (로드맵 T-2b, 플러그인 모드가 있을 때)
    NormalOnce,
    /// 연산자 뒤 `v` `V`: 다음 이동을 글자·줄 단위로 (로드맵 T-2b, `:h o_v`. 연산자를 기다릴 때만)
    OpForceChar,
    OpForceLine,
    /// 연산자 뒤 `Ctrl+v`: 다음 이동을 블록으로 (로드맵 T-2c, `:h o_CTRL-V`)
    OpForceBlock,
    Op(Operator),
    Edit(Cmd),
    /// 입력창 자동완성 (단계 4 F5, complete.rs)
    Compl(Compl),
}

/// 옮기는 동안 엔진에 남은 부품의 동작 가운데 창을 여는 것 (트리·보드 밖). 플러그인이 같은 이름을 등록하면 엔진 것은 숨는다 (2-10)
const COMPONENT_WINDOWS: &[&str] = &[
    "session.pick",
    "session.info",
    "session.rename",
    "session.new_folder",
    "session.adopt",
    "search.sessions",
    "search.sessions_word",
    "usage.view",
    "keymap.list",
    "keymap.window",
    "notify.history",
    "flow.view",
    "theme.pick",
    "setup.permission",
];

impl Action {
    /// "부품 동작" (2-10): 옮기는 동안 엔진에 남은 트리·보드·고르기·목록 창의 동작. 플러그인이 같은 이름으로 `porchr.action.register`하면
    /// 엔진 것은 숨는다. 다른 엔진 동작은 덮지 못한다. 부품을 다 옮기면 빈다
    pub fn is_component(self) -> bool {
        let n = self.name();
        n.starts_with("tree.") || n.starts_with("board.") || COMPONENT_WINDOWS.contains(&n)
    }

    /// 모든 동작 (편집 동작 포함)
    pub fn all() -> impl Iterator<Item = Action> {
        Self::ALL
            .iter()
            .copied()
            .chain(Motion::ALL.iter().map(|m| Action::Motion(*m)))
            .chain(TextObj::ALL.iter().map(|o| Action::TextObj(*o)))
            .chain(Operator::ALL.iter().map(|o| Action::Op(*o)))
            .chain(Cmd::ALL.iter().map(|c| Action::Edit(*c)))
            .chain(Compl::ALL.iter().map(|c| Action::Compl(*c)))
    }

    /// 글자 하나를 더 받는 동작인가 (마크: `ma` `'a`). 키 처리기(plugin.rs)가 다음 키를 기다린다
    pub fn takes_char(self) -> bool {
        matches!(
            self,
            Action::MarkSet
                | Action::MarkJump
                | Action::MarkJumpLine
                | Action::FindForward
                | Action::FindBackward
                | Action::TillForward
                | Action::TillBackward
                | Action::ReplaceChar
                | Action::InsertLiteral
                | Action::InsertRegister
        )
    }

    /// 글자 찾기 (`f F t T`): (앞으로인가, 그 앞까지인가). 연산자 뒤에서도 받는다
    pub fn find_kind(self) -> Option<(bool, bool)> {
        match self {
            Action::FindForward => Some((true, false)),
            Action::FindBackward => Some((false, false)),
            Action::TillForward => Some((true, true)),
            Action::TillBackward => Some((false, true)),
            _ => None,
        }
    }

    /// 입력창 vim 편집 동작인가
    pub fn is_edit(self) -> bool {
        matches!(self, Action::Motion(_) | Action::TextObj(_) | Action::Op(_) | Action::Edit(_))
    }

    pub const ALL: &'static [Action] = &[
        Action::Submit,
        Action::Newline,
        Action::ClearInput,
        Action::Backspace,
        Action::DeleteWordBack,
        Action::Delete,
        Action::Left,
        Action::Right,
        Action::Home,
        Action::End,
        Action::Up,
        Action::Down,
        Action::FocusNext,
        Action::FocusPrev,
        Action::FocusInput,
        Action::BlockNext,
        Action::BlockPrev,
        Action::BlockFirst,
        Action::BlockLast,
        Action::BlockPageUp,
        Action::BlockPageDown,
        Action::BlockToggle,
        Action::BlockFull,
        Action::BlockClose,
        Action::BlockOpen,
        Action::BlockCloseAll,
        Action::BlockToggleAll,
        Action::BlockOpenEvery,
        Action::BlockCloseEvery,
        Action::BlockNextFold,
        Action::BlockPrevFold,
        Action::BlockFoldStart,
        Action::BlockFoldEnd,
        Action::BlockReveal,
        Action::TranscriptToggleTools,
        Action::BlockYank,
        Action::PermissionAllow,
        Action::PermissionDeny,
        Action::AskFocus,
        Action::SessionPick,
        Action::TreeToggle,
        Action::TreeDown,
        Action::TreeUp,
        Action::TreeFirst,
        Action::TreeLast,
        Action::TreeOpen,
        Action::TreeNew,
        Action::TreeNewSub,
        Action::TreeDelete,
        Action::TreeSelect,
        Action::TreeCancel,
        Action::TreePrevFolder,
        Action::TreeNextFolder,
        Action::TreeCollapse,
        Action::TreeExpand,
        Action::TreeFold,
        Action::TreeHalfDown,
        Action::TreeHalfUp,
        Action::WinCursorDown,
        Action::WinCursorUp,
        Action::WinCursorFirst,
        Action::WinCursorLast,
        Action::WinCursorHalfDown,
        Action::WinCursorHalfUp,
        Action::TreeScope,
        Action::TreeScopeMain,
        Action::TreeYank,
        Action::TreeToggleWidth,
        Action::BoardToggle,
        Action::BoardAddBlock,
        Action::BoardDown,
        Action::BoardUp,
        Action::BoardFirst,
        Action::BoardLast,
        Action::BoardPrevSection,
        Action::BoardNextSection,
        Action::BoardOpen,
        Action::BoardPreview,
        Action::BoardAdd,
        Action::BoardEdit,
        Action::BoardDone,
        Action::BoardDelete,
        Action::BoardFold,
        Action::BoardHalfDown,
        Action::BoardHalfUp,
        Action::BoardSectionAdd,
        Action::BoardInfo,
        Action::BoardCopyPrev,
        Action::SessionDelete,
        Action::SessionRename,
        Action::SessionInfo,
        Action::SessionYank,
        Action::UsageView,
        Action::PermissionModeNext,
        Action::TreeRename,
        Action::TreeFork,
        Action::TreeMoveDown,
        Action::TreeMoveUp,
        Action::SessionNextWaiting,
        Action::SessionPrev,
        Action::SessionNext,
        Action::SessionOther,
        Action::KeymapList,
        Action::KeymapWindow,
        Action::NotifyHistory,
        Action::InputToggle,
        Action::InputOpen,
        Action::WindowLeft,
        Action::WindowDown,
        Action::WindowUp,
        Action::WindowRight,
        Action::Cancel,
        Action::NewSession,
        Action::NewSessionFolder,
        Action::NewSubSession,
        Action::SessionAdopt,
        Action::SessionFork,
        Action::TasksJump,
        Action::SubsJump,
        Action::FlowView,
        Action::FlowHandoff,
        Action::Reconnect,
        Action::Quit,
        Action::SearchForward,
        Action::SearchBackward,
        Action::SearchNext,
        Action::SearchPrev,
        Action::SearchWordForward,
        Action::SearchWordBackward,
        Action::SearchClear,
        Action::NormalOnce,
        Action::OpForceChar,
        Action::OpForceLine,
        Action::OpForceBlock,
        Action::SearchPartForward,
        Action::SearchPartBackward,
        Action::SearchDeclaration,
        Action::SearchSessions,
        Action::SearchSessionsWord,
        Action::TurnNext,
        Action::TurnPrev,
        Action::MarkSet,
        Action::MarkJump,
        Action::MarkJumpLine,
        Action::JumpOlder,
        Action::JumpNewer,
        Action::ChangeOlder,
        Action::ChangeNewer,
        Action::MarkNext,
        Action::MarkPrev,
        Action::MarkNextLine,
        Action::MarkPrevLine,
        Action::EditorOpen,
        Action::CharInfo,
        Action::ByteInfo,
        Action::PositionInfo,
        Action::OpenUnderCursor,
        Action::FindForward,
        Action::FindBackward,
        Action::TillForward,
        Action::TillBackward,
        Action::ReplaceChar,
        Action::InsertLiteral,
        Action::InsertRegister,
        Action::ThemePick,
        Action::SetupPermission,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Action::Submit => "prompt.submit",
            Action::Newline => "input.newline",
            Action::ClearInput => "input.clear",
            Action::Backspace => "input.backspace",
            Action::DeleteWordBack => "input.delete_word",
            Action::Delete => "input.delete",
            Action::Left => "input.left",
            Action::Right => "input.right",
            Action::Home => "input.home",
            Action::End => "input.end",
            Action::Up => "input.up",
            Action::Down => "input.down",
            Action::FocusNext => "focus.next",
            Action::FocusPrev => "focus.prev",
            Action::FocusInput => "focus.input",
            Action::BlockNext => "block.next",
            Action::BlockPrev => "block.prev",
            Action::BlockFirst => "block.first",
            Action::BlockLast => "block.last",
            Action::BlockPageUp => "block.page_up",
            Action::BlockPageDown => "block.page_down",
            Action::BlockToggle => "block.toggle",
            Action::BlockFull => "block.full",
            Action::BlockClose => "block.close",
            Action::BlockOpen => "block.open",
            Action::BlockCloseAll => "block.close_all",
            Action::BlockToggleAll => "block.toggle_all",
            Action::BlockOpenEvery => "block.open_every",
            Action::BlockCloseEvery => "block.close_every",
            Action::BlockNextFold => "block.next_fold",
            Action::BlockPrevFold => "block.prev_fold",
            Action::BlockFoldStart => "block.fold_start",
            Action::BlockFoldEnd => "block.fold_end",
            Action::BlockReveal => "block.reveal",
            Action::TranscriptToggleTools => "transcript.toggle_tools",
            Action::BlockYank => "block.yank",
            Action::PermissionAllow => "permission.allow",
            Action::PermissionDeny => "permission.deny",
            Action::AskFocus => "ask.focus",
            Action::SessionPick => "session.pick",
            Action::TreeToggle => "tree.toggle",
            Action::TreeDown => "tree.down",
            Action::TreeUp => "tree.up",
            Action::TreeFirst => "tree.first",
            Action::TreeLast => "tree.last",
            Action::TreeOpen => "tree.open",
            Action::TreeNew => "tree.new",
            Action::TreeNewSub => "tree.new_sub",
            Action::TreeDelete => "tree.delete",
            Action::TreeSelect => "tree.select",
            Action::TreeCancel => "tree.cancel",
            Action::TreePrevFolder => "tree.prev_folder",
            Action::TreeNextFolder => "tree.next_folder",
            Action::TreeCollapse => "tree.collapse",
            Action::TreeExpand => "tree.expand",
            Action::TreeFold => "tree.fold",
            Action::TreeHalfDown => "tree.half_down",
            Action::TreeHalfUp => "tree.half_up",
            Action::WinCursorDown => "win.cursor_down",
            Action::WinCursorUp => "win.cursor_up",
            Action::WinCursorFirst => "win.cursor_first",
            Action::WinCursorLast => "win.cursor_last",
            Action::WinCursorHalfDown => "win.cursor_half_down",
            Action::WinCursorHalfUp => "win.cursor_half_up",
            Action::TreeScope => "tree.scope",
            Action::TreeScopeMain => "tree.scope_main",
            Action::TreeYank => "tree.yank",
            Action::TreeToggleWidth => "tree.toggle_width",
            Action::BoardToggle => "board.toggle",
            Action::BoardAddBlock => "board.add_block",
            Action::BoardDown => "board.down",
            Action::BoardUp => "board.up",
            Action::BoardFirst => "board.first",
            Action::BoardLast => "board.last",
            Action::BoardPrevSection => "board.prev_section",
            Action::BoardNextSection => "board.next_section",
            Action::BoardOpen => "board.open",
            Action::BoardPreview => "board.preview",
            Action::BoardAdd => "board.add",
            Action::BoardEdit => "board.edit",
            Action::BoardDone => "board.done",
            Action::BoardDelete => "board.delete",
            Action::BoardFold => "board.fold",
            Action::BoardHalfDown => "board.half_down",
            Action::BoardHalfUp => "board.half_up",
            Action::BoardSectionAdd => "board.section_add",
            Action::BoardInfo => "board.info",
            Action::BoardCopyPrev => "board.copy_prev",
            Action::SessionDelete => "session.delete",
            Action::SessionRename => "session.rename",
            Action::SessionInfo => "session.info",
            Action::UsageView => "usage.view",
            Action::PermissionModeNext => "permission_mode.next",
            Action::SessionYank => "session.yank",
            Action::TreeRename => "tree.rename",
            Action::TreeFork => "tree.fork",
            Action::TreeMoveDown => "tree.move_down",
            Action::TreeMoveUp => "tree.move_up",
            Action::SessionNextWaiting => "session.next_waiting",
            Action::SessionPrev => "session.prev",
            Action::SessionNext => "session.next",
            Action::SessionOther => "session.other",
            Action::KeymapList => "keymap.list",
            Action::KeymapWindow => "keymap.window",
            Action::NotifyHistory => "notify.history",
            Action::InputToggle => "input.toggle",
            Action::InputOpen => "input.open",
            Action::WindowLeft => "window.left",
            Action::WindowDown => "window.down",
            Action::WindowUp => "window.up",
            Action::WindowRight => "window.right",
            Action::Cancel => "agent.cancel",
            Action::NewSession => "session.new",
            Action::NewSessionFolder => "session.new_folder",
            Action::NewSubSession => "session.new_sub",
            Action::SessionAdopt => "session.adopt",
            Action::SessionFork => "session.fork",
            Action::TasksJump => "tasks.jump",
            Action::SubsJump => "subs.jump",
            Action::FlowView => "flow.view",
            Action::FlowHandoff => "flow.handoff",
            Action::Reconnect => "core.reconnect",
            Action::Quit => "quit",
            Action::SearchForward => "search.forward",
            Action::SearchBackward => "search.backward",
            Action::SearchNext => "search.next",
            Action::SearchPrev => "search.prev",
            Action::SearchWordForward => "search.word_forward",
            Action::SearchWordBackward => "search.word_backward",
            Action::SearchClear => "search.clear",
            Action::NormalOnce => "edit.normal_once",
            Action::OpForceChar => "op.force_char",
            Action::OpForceLine => "op.force_line",
            Action::OpForceBlock => "op.force_block",
            Action::SearchPartForward => "search.part_forward",
            Action::SearchPartBackward => "search.part_backward",
            Action::SearchDeclaration => "search.declaration",
            Action::SearchSessions => "search.sessions",
            Action::SearchSessionsWord => "search.sessions_word",
            Action::TurnNext => "turn.next",
            Action::TurnPrev => "turn.prev",
            Action::MarkSet => "mark.set",
            Action::MarkJump => "mark.jump",
            Action::MarkJumpLine => "mark.jump_line",
            Action::JumpOlder => "jump.older",
            Action::JumpNewer => "jump.newer",
            Action::ChangeOlder => "change.older",
            Action::ChangeNewer => "change.newer",
            Action::MarkNext => "mark.next",
            Action::MarkPrev => "mark.prev",
            Action::MarkNextLine => "mark.next_line",
            Action::MarkPrevLine => "mark.prev_line",
            Action::EditorOpen => "editor.open",
            Action::CharInfo => "info.char",
            Action::ByteInfo => "info.bytes",
            Action::PositionInfo => "info.position",
            Action::OpenUnderCursor => "open.cursor",
            Action::FindForward => "motion.find_forward",
            Action::FindBackward => "motion.find_backward",
            Action::TillForward => "motion.till_forward",
            Action::TillBackward => "motion.till_backward",
            Action::ReplaceChar => "edit.replace_char",
            Action::InsertLiteral => "edit.insert_literal",
            Action::InsertRegister => "edit.insert_register",
            Action::ThemePick => "theme.pick",
            Action::SetupPermission => "setup.permission",
            Action::Motion(m) => m.name(),
            Action::TextObj(o) => o.name(),
            Action::Op(o) => o.name(),
            Action::Edit(c) => c.name(),
            Action::Compl(c) => c.name(),
        }
    }

    pub fn from_name(name: &str) -> Option<Action> {
        Self::all().find(|a| a.name() == name)
    }

    /// 안내(which-key 창, 키맵 목록, 바닥 줄)에 쓰는 짧은 이름. 플러그인이 desc를 주면 그것을 쓴다
    pub fn label(self) -> Cow<'static, str> {
        match self {
            Action::Submit => t!("keymap.submit"),
            Action::Newline => t!("keymap.newline"),
            Action::ClearInput => t!("keymap.clear_input"),
            Action::Backspace => t!("keymap.backspace"),
            Action::DeleteWordBack => t!("keymap.delete_word_back"),
            Action::Delete => t!("keymap.delete"),
            Action::Left => t!("keymap.left"),
            Action::Right => t!("keymap.right"),
            Action::Home => t!("keymap.home"),
            Action::End => t!("keymap.end"),
            Action::Up => t!("keymap.up"),
            Action::Down => t!("keymap.down"),
            Action::FocusNext => t!("keymap.focus_next"),
            Action::FocusPrev => t!("keymap.focus_prev"),
            Action::FocusInput => t!("keymap.focus_input"),
            Action::BlockNext => t!("keymap.block_next"),
            Action::BlockPrev => t!("keymap.block_prev"),
            Action::BlockFirst => t!("keymap.block_first"),
            Action::BlockLast => t!("keymap.block_last"),
            Action::BlockPageUp => t!("keymap.block_page_up"),
            Action::BlockPageDown => t!("keymap.block_page_down"),
            Action::BlockToggle => t!("keymap.block_toggle"),
            Action::BlockFull => t!("keymap.block_full"),
            Action::BlockClose => t!("keymap.block_close"),
            Action::BlockOpen => t!("keymap.block_open"),
            Action::BlockCloseAll => t!("keymap.block_close_all"),
            Action::BlockToggleAll => t!("keymap.block_toggle_all"),
            Action::BlockOpenEvery => t!("keymap.block_open_every"),
            Action::BlockCloseEvery => t!("keymap.block_close_every"),
            Action::BlockNextFold => t!("keymap.block_next_fold"),
            Action::BlockPrevFold => t!("keymap.block_prev_fold"),
            Action::BlockFoldStart => t!("keymap.block_fold_start"),
            Action::BlockFoldEnd => t!("keymap.block_fold_end"),
            Action::BlockReveal => t!("keymap.block_reveal"),
            Action::TranscriptToggleTools => t!("keymap.transcript_toggle_tools"),
            Action::BlockYank => t!("keymap.block_yank"),
            Action::PermissionAllow => t!("keymap.permission_allow"),
            Action::PermissionDeny => t!("keymap.permission_deny"),
            Action::AskFocus => t!("keymap.ask_focus"),
            Action::SessionPick => t!("keymap.session_pick"),
            Action::TreeToggle => t!("keymap.tree_toggle"),
            Action::TreeDown => t!("keymap.tree_down"),
            Action::TreeUp => t!("keymap.tree_up"),
            Action::TreeFirst => t!("keymap.tree_first"),
            Action::TreeLast => t!("keymap.tree_last"),
            Action::TreeOpen => t!("keymap.tree_open"),
            Action::TreeNew => t!("keymap.tree_new"),
            Action::TreeNewSub => t!("keymap.tree_new_sub"),
            Action::TreeDelete => t!("keymap.tree_delete"),
            Action::TreeSelect => t!("keymap.tree_select"),
            Action::TreeCancel => t!("keymap.tree_cancel"),
            Action::TreePrevFolder => t!("keymap.tree_prev_folder"),
            Action::TreeNextFolder => t!("keymap.tree_next_folder"),
            Action::TreeCollapse => t!("keymap.tree_collapse"),
            Action::TreeExpand => t!("keymap.tree_expand"),
            Action::TreeFold => t!("keymap.tree_fold"),
            Action::TreeHalfDown => t!("keymap.tree_half_down"),
            Action::TreeHalfUp => t!("keymap.tree_half_up"),
            Action::WinCursorDown => t!("keymap.win_cursor_down"),
            Action::WinCursorUp => t!("keymap.win_cursor_up"),
            Action::WinCursorFirst => t!("keymap.win_cursor_first"),
            Action::WinCursorLast => t!("keymap.win_cursor_last"),
            Action::WinCursorHalfDown => t!("keymap.tree_half_down"),
            Action::WinCursorHalfUp => t!("keymap.tree_half_up"),
            Action::TreeScope => t!("keymap.tree_scope"),
            Action::TreeScopeMain => t!("keymap.tree_scope_main"),
            Action::TreeYank => t!("keymap.tree_yank"),
            Action::TreeToggleWidth => t!("keymap.tree_toggle_width"),
            Action::BoardToggle => t!("keymap.board_toggle"),
            Action::BoardAddBlock => t!("keymap.board_add_block"),
            Action::BoardDown => t!("keymap.board_down"),
            Action::BoardUp => t!("keymap.board_up"),
            Action::BoardFirst => t!("keymap.board_first"),
            Action::BoardLast => t!("keymap.board_last"),
            Action::BoardPrevSection => t!("keymap.board_prev_section"),
            Action::BoardNextSection => t!("keymap.board_next_section"),
            Action::BoardOpen => t!("keymap.board_open"),
            Action::BoardPreview => t!("keymap.board_preview"),
            Action::BoardAdd => t!("keymap.board_add"),
            Action::BoardEdit => t!("keymap.board_edit"),
            Action::BoardDone => t!("keymap.board_done"),
            Action::BoardDelete => t!("keymap.board_delete"),
            Action::BoardFold => t!("keymap.board_fold"),
            Action::BoardHalfDown => t!("keymap.board_half_down"),
            Action::BoardHalfUp => t!("keymap.board_half_up"),
            Action::BoardSectionAdd => t!("keymap.board_section_add"),
            Action::BoardInfo => t!("keymap.board_info"),
            Action::BoardCopyPrev => t!("keymap.board_copy_prev"),
            Action::SessionDelete => t!("keymap.session_delete"),
            Action::SessionRename => t!("keymap.session_rename"),
            Action::SessionInfo => t!("keymap.session_info"),
            Action::UsageView => t!("keymap.usage_view"),
            Action::PermissionModeNext => t!("keymap.permission_mode_next"),
            Action::SessionYank => t!("keymap.session_yank"),
            Action::TreeRename => t!("keymap.tree_rename"),
            Action::TreeFork => t!("keymap.tree_fork"),
            Action::TreeMoveDown => t!("keymap.tree_move_down"),
            Action::TreeMoveUp => t!("keymap.tree_move_up"),
            Action::SessionNextWaiting => t!("keymap.session_next_waiting"),
            Action::SessionPrev => t!("keymap.session_prev"),
            Action::SessionNext => t!("keymap.session_next"),
            Action::SessionOther => t!("keymap.session_other"),
            Action::KeymapList => t!("keymap.keymap_list"),
            Action::KeymapWindow => t!("keymap.keymap_window"),
            Action::NotifyHistory => t!("keymap.notify_history"),
            Action::InputToggle => t!("keymap.input_toggle"),
            Action::InputOpen => t!("keymap.input_open"),
            Action::WindowLeft => t!("keymap.window_left"),
            Action::WindowDown => t!("keymap.window_down"),
            Action::WindowUp => t!("keymap.window_up"),
            Action::WindowRight => t!("keymap.window_right"),
            Action::Cancel => t!("keymap.cancel"),
            Action::NewSession => t!("keymap.new_session"),
            Action::NewSessionFolder => t!("keymap.new_session_folder"),
            Action::NewSubSession => t!("keymap.new_sub_session"),
            Action::SessionAdopt => t!("keymap.session_adopt"),
            Action::SessionFork => t!("keymap.session_fork"),
            Action::TasksJump => t!("keymap.tasks_jump"),
            Action::SubsJump => t!("keymap.subs_jump"),
            Action::FlowView => t!("keymap.flow_view"),
            Action::FlowHandoff => t!("keymap.flow_handoff"),
            Action::Reconnect => t!("keymap.reconnect"),
            Action::Quit => t!("keymap.quit"),
            Action::SearchForward => t!("keymap.search_forward"),
            Action::SearchBackward => t!("keymap.search_backward"),
            Action::SearchNext => t!("keymap.search_next"),
            Action::SearchPrev => t!("keymap.search_prev"),
            Action::SearchWordForward => t!("keymap.search_word_forward"),
            Action::SearchWordBackward => t!("keymap.search_word_backward"),
            Action::SearchClear => t!("keymap.search_clear"),
            Action::NormalOnce => t!("keymap.normal_once"),
            Action::OpForceChar => t!("keymap.op_force_char"),
            Action::OpForceLine => t!("keymap.op_force_line"),
            Action::OpForceBlock => t!("keymap.op_force_block"),
            Action::SearchPartForward => t!("keymap.search_part_forward"),
            Action::SearchPartBackward => t!("keymap.search_part_backward"),
            Action::SearchDeclaration => t!("keymap.search_declaration"),
            Action::SearchSessions => t!("keymap.search_sessions"),
            Action::SearchSessionsWord => t!("keymap.search_sessions_word"),
            Action::TurnNext => t!("keymap.turn_next"),
            Action::TurnPrev => t!("keymap.turn_prev"),
            Action::MarkSet => t!("keymap.mark_set"),
            Action::MarkJump => t!("keymap.mark_jump"),
            Action::MarkJumpLine => t!("keymap.mark_jump_line"),
            Action::JumpOlder => t!("keymap.jump_older"),
            Action::JumpNewer => t!("keymap.jump_newer"),
            Action::ChangeOlder => t!("keymap.change_older"),
            Action::ChangeNewer => t!("keymap.change_newer"),
            Action::MarkNext => t!("keymap.mark_next"),
            Action::MarkPrev => t!("keymap.mark_prev"),
            Action::MarkNextLine => t!("keymap.mark_next_line"),
            Action::MarkPrevLine => t!("keymap.mark_prev_line"),
            Action::EditorOpen => t!("keymap.editor_open"),
            Action::CharInfo => t!("keymap.char_info"),
            Action::ByteInfo => t!("keymap.byte_info"),
            Action::PositionInfo => t!("keymap.position_info"),
            Action::OpenUnderCursor => t!("keymap.open_under_cursor"),
            Action::FindForward => t!("keymap.find_forward"),
            Action::FindBackward => t!("keymap.find_backward"),
            Action::TillForward => t!("keymap.till_forward"),
            Action::TillBackward => t!("keymap.till_backward"),
            Action::ReplaceChar => t!("keymap.replace_char"),
            Action::InsertLiteral => t!("keymap.insert_literal"),
            Action::InsertRegister => t!("keymap.insert_register"),
            Action::ThemePick => t!("keymap.theme_pick"),
            Action::SetupPermission => t!("keymap.setup_permission"),
            Action::Motion(m) => m.label(),
            Action::TextObj(o) => o.label(),
            Action::Op(o) => o.label(),
            Action::Edit(c) => c.label(),
            Action::Compl(c) => c.label(),
        }
    }
}

/// 내장 키맵 표: (어디서, 키, 동작). 키맵 목록과 안내 문구가 쓴다. `default_key`와 맞춰 둔다
pub const BUILTIN: &[(Place, &str, Action)] = &[
    (Place::Global, "Ctrl+Q", Action::Quit),
    (Place::Global, "Ctrl+X", Action::Cancel),
    (Place::Global, "Ctrl+N", Action::NewSession),
    (Place::Global, "Ctrl+R", Action::Reconnect),
    (Place::Global, "Ctrl+O", Action::SessionPick),
    (Place::Global, "Ctrl+T", Action::TreeToggle),
    (Place::Global, "Ctrl+P", Action::BoardToggle),
    (Place::Global, "Ctrl+F", Action::SearchSessions),
    (Place::Global, "Ctrl+G", Action::SessionNextWaiting),
    (Place::Global, "Ctrl+C", Action::ClearInput),
    (Place::Global, "Tab", Action::FocusNext),
    (Place::Global, "Shift+Tab", Action::FocusPrev),
    (Place::Win(WinName::INPUT), "Enter", Action::Submit),
    (Place::Win(WinName::INPUT), "Alt+Enter", Action::Newline),
    (Place::Win(WinName::INPUT), "Shift+Enter", Action::Newline),
    (Place::Win(WinName::INPUT), "Ctrl+J", Action::Newline),
    (Place::Win(WinName::INPUT), "BS", Action::Backspace),
    (Place::Win(WinName::INPUT), "Ctrl+H", Action::Backspace),
    (Place::Win(WinName::INPUT), "Alt+BS", Action::DeleteWordBack),
    (Place::Win(WinName::INPUT), "Ctrl+W", Action::DeleteWordBack),
    (Place::Win(WinName::INPUT), "Del", Action::Delete),
    (Place::Win(WinName::INPUT), "←", Action::Left),
    (Place::Win(WinName::INPUT), "→", Action::Right),
    (Place::Win(WinName::INPUT), "Alt+← / Alt+B", Action::Motion(Motion::WordPrev)),
    (Place::Win(WinName::INPUT), "Alt+→ / Alt+F", Action::Motion(Motion::WordEndAfter)),
    (Place::Win(WinName::INPUT), "Home", Action::Home),
    (Place::Win(WinName::INPUT), "Ctrl+A", Action::Home),
    (Place::Win(WinName::INPUT), "End", Action::End),
    (Place::Win(WinName::INPUT), "Ctrl+E", Action::End),
    (Place::Win(WinName::INPUT), "↑", Action::Up),
    (Place::Win(WinName::INPUT), "↓", Action::Down),
    (Place::Completion, "↑", Action::Compl(Compl::Prev)),
    (Place::Completion, "↓", Action::Compl(Compl::Next)),
    (Place::Completion, "Enter", Action::Compl(Compl::Accept)),
    (Place::Completion, "Esc", Action::Compl(Compl::Hide)),
    (Place::Completion, "Tab", Action::Compl(Compl::AcceptGhost)),
    (Place::Win(WinName::TRANSCRIPT), "↑", Action::BlockPrev),
    (Place::Win(WinName::TRANSCRIPT), "↓", Action::BlockNext),
    (Place::Win(WinName::TRANSCRIPT), "Home", Action::BlockFirst),
    (Place::Win(WinName::TRANSCRIPT), "End", Action::BlockLast),
    (Place::Win(WinName::TRANSCRIPT), "PgUp", Action::BlockPageUp),
    (Place::Win(WinName::TRANSCRIPT), "PgDn", Action::BlockPageDown),
    (Place::Win(WinName::TRANSCRIPT), "Enter", Action::BlockToggle),
    (Place::Win(WinName::TRANSCRIPT), "Space", Action::BlockToggle),
    (Place::Win(WinName::TRANSCRIPT), "→", Action::BlockFull),
    (Place::Win(WinName::TRANSCRIPT), "←", Action::BlockClose),
    (Place::Win(WinName::TRANSCRIPT), "Esc", Action::FocusInput),
    (Place::Win(WinName::TREE), "↑", Action::TreeUp),
    (Place::Win(WinName::TREE), "↓", Action::TreeDown),
    (Place::Win(WinName::TREE), "Home", Action::TreeFirst),
    (Place::Win(WinName::TREE), "End", Action::TreeLast),
    (Place::Win(WinName::TREE), "←", Action::TreeCollapse),
    (Place::Win(WinName::TREE), "→", Action::TreeExpand),
    (Place::Win(WinName::TREE), "PgDn", Action::TreeHalfDown),
    (Place::Win(WinName::TREE), "PgUp", Action::TreeHalfUp),
    (Place::Win(WinName::TREE), "H", Action::TreeScope),
    (Place::Win(WinName::TREE), "M", Action::TreeScopeMain),
    (Place::Win(WinName::TREE), "Enter", Action::TreeOpen),
    (Place::Win(WinName::TREE), "Del", Action::TreeDelete),
    (Place::Win(WinName::TREE), "Esc", Action::FocusInput),
    (Place::Win(WinName::BOARD), "↑", Action::BoardUp),
    (Place::Win(WinName::BOARD), "↓", Action::BoardDown),
    (Place::Win(WinName::BOARD), "Home", Action::BoardFirst),
    (Place::Win(WinName::BOARD), "End", Action::BoardLast),
    (Place::Win(WinName::BOARD), "PgDn", Action::BoardHalfDown),
    (Place::Win(WinName::BOARD), "PgUp", Action::BoardHalfUp),
    (Place::Win(WinName::BOARD), "Enter", Action::BoardOpen),
    (Place::Win(WinName::BOARD), "Del", Action::BoardDelete),
    (Place::Win(WinName::BOARD), "Esc", Action::FocusInput),
];

/// 안내 문구에 쓰는 내장 키 이름: "Ctrl+X" (전역 키만, 처음 것)
pub fn builtin_key_names() -> Vec<(Action, String)> {
    let mut v: Vec<(Action, String)> = vec![];
    for (place, key, a) in BUILTIN {
        if *place == Place::Global && !v.iter().any(|(x, _)| x == a) {
            v.push((*a, key.to_string()));
        }
    }
    // 답 창은 Tab으로 돌아서 간다
    v.push((Action::AskFocus, "Tab".into()));
    v
}

pub enum KeyResult {
    Action(Action),
    /// 입력창에 들어갈 글자
    Char(char),
    None,
}

/// 내장 키맵. `global`이 false면(플러그인이 builtin_keys를 껐을 때) 입력창 글 편집 키만 쓴다
pub fn default_key(focus: WinName, key: &KeyEvent, global: bool) -> KeyResult {
    use KeyCode as K;
    use KeyResult::Action as A;
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    // 어디서나
    if global {
        match key.code {
            K::Char('q') if ctrl => return A(Action::Quit),
            K::Char('x') if ctrl => return A(Action::Cancel),
            K::Char('n') if ctrl => return A(Action::NewSession),
            K::Char('r') if ctrl => return A(Action::Reconnect),
            K::Char('o') if ctrl => return A(Action::SessionPick),
            K::Char('t') if ctrl => return A(Action::TreeToggle),
            K::Char('p') if ctrl => return A(Action::BoardToggle),
            K::Char('f') if ctrl => return A(Action::SearchSessions),
            K::Char('g') if ctrl => return A(Action::SessionNextWaiting),
            K::Char('c') if ctrl => return A(Action::ClearInput),
            K::Tab => return A(Action::FocusNext),
            K::BackTab => return A(Action::FocusPrev),
            _ => {}
        }
    }
    match focus {
        WinName::INPUT => match key.code {
            K::Enter if alt || shift => A(Action::Newline),
            K::Char('j') if ctrl => A(Action::Newline),
            K::Enter => A(Action::Submit),
            K::Backspace if alt => A(Action::DeleteWordBack),
            K::Char('w') if ctrl => A(Action::DeleteWordBack),
            K::Backspace => A(Action::Backspace),
            // INSERT에서 Ctrl+h는 지우기 (터미널 관례, ADR-0017). 창 이동 Ctrl+h는 플러그인이 normal 계열에만 묶는다
            K::Char('h') if ctrl => A(Action::Backspace),
            K::Delete => A(Action::Delete),
            // Option+← → (Ghostty 기본 키가 Alt+b·Alt+f로 보낸다)·Option+b f (`macos-option-as-alt`일 때): 셸·macOS처럼 단어 처음·단어 끝 뒤로
            K::Left | K::Char('b') if alt => A(Action::Motion(Motion::WordPrev)),
            K::Right | K::Char('f') if alt => A(Action::Motion(Motion::WordEndAfter)),
            K::Left => A(Action::Left),
            K::Right => A(Action::Right),
            K::Home => A(Action::Home),
            K::Char('a') if ctrl => A(Action::Home),
            K::End => A(Action::End),
            K::Char('e') if ctrl => A(Action::End),
            K::Up => A(Action::Up),
            K::Down => A(Action::Down),
            K::Char(c) if !ctrl && !alt => KeyResult::Char(c),
            _ => KeyResult::None,
        },
        WinName::TRANSCRIPT if !global => KeyResult::None,
        WinName::TRANSCRIPT => match key.code {
            K::Up => A(Action::BlockPrev),
            K::Down => A(Action::BlockNext),
            K::Home => A(Action::BlockFirst),
            K::End => A(Action::BlockLast),
            K::PageUp => A(Action::BlockPageUp),
            K::PageDown => A(Action::BlockPageDown),
            K::Enter | K::Char(' ') => A(Action::BlockToggle),
            K::Right => A(Action::BlockFull),
            K::Left => A(Action::BlockClose),
            K::Esc => A(Action::FocusInput),
            _ => KeyResult::None,
        },
        WinName::TREE if !global => KeyResult::None,
        WinName::TREE => match key.code {
            K::Up => A(Action::TreeUp),
            K::Down => A(Action::TreeDown),
            K::Home => A(Action::TreeFirst),
            K::End => A(Action::TreeLast),
            K::Left => A(Action::TreeCollapse),
            K::Right => A(Action::TreeExpand),
            K::PageDown => A(Action::TreeHalfDown),
            K::PageUp => A(Action::TreeHalfUp),
            K::Char('H') => A(Action::TreeScope),
            K::Char('M') => A(Action::TreeScopeMain),
            K::Enter => A(Action::TreeOpen),
            K::Delete => A(Action::TreeDelete),
            K::Esc => A(Action::FocusInput),
            _ => KeyResult::None,
        },
        WinName::BOARD if !global => KeyResult::None,
        WinName::BOARD => match key.code {
            K::Up => A(Action::BoardUp),
            K::Down => A(Action::BoardDown),
            K::Home => A(Action::BoardFirst),
            K::End => A(Action::BoardLast),
            K::PageDown => A(Action::BoardHalfDown),
            K::PageUp => A(Action::BoardHalfUp),
            K::Enter => A(Action::BoardOpen),
            K::Delete => A(Action::BoardDelete),
            K::Esc => A(Action::FocusInput),
            _ => KeyResult::None,
        },
        // 답 창이 쓰지 않은 키. 글자는 무시한다 (실수로 답하지 않게, y/n·ㅛ/ㅜ도 답이 아니다). 다른 창은 내장 키가 없다
        _ => KeyResult::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_roundtrip() {
        for a in Action::all() {
            assert_eq!(Action::from_name(a.name()), Some(a));
        }
        assert_eq!(Action::from_name("motion.WORD_next"), Some(Action::Motion(Motion::BigWordNext)));
    }

    #[test]
    fn builtin_keys_off_keeps_only_input_editing() {
        let k = |c, m| KeyEvent::new(c, m);
        assert!(matches!(default_key(WinName::INPUT, &k(KeyCode::Char('q'), KeyModifiers::CONTROL), false), KeyResult::None));
        assert!(matches!(default_key(WinName::INPUT, &k(KeyCode::Tab, KeyModifiers::NONE), false), KeyResult::None));
        assert!(matches!(default_key(WinName::TRANSCRIPT, &k(KeyCode::Up, KeyModifiers::NONE), false), KeyResult::None));
        assert!(matches!(default_key(WinName::INPUT, &k(KeyCode::Enter, KeyModifiers::NONE), false), KeyResult::Action(Action::Submit)));
        assert!(matches!(default_key(WinName::INPUT, &k(KeyCode::Backspace, KeyModifiers::NONE), false), KeyResult::Action(Action::Backspace)));
        assert!(matches!(default_key(WinName::INPUT, &k(KeyCode::Char('q'), KeyModifiers::CONTROL), true), KeyResult::Action(Action::Quit)));
    }

    #[test]
    fn builtin_alt_word_jumps_like_shell() {
        // 플러그인이 내장 전역 키를 꺼도 남는 입력창 편집 키다 (porchr-nvim INSERT에서도 먹는다)
        let alt = |c| KeyEvent::new(c, KeyModifiers::ALT);
        for global in [true, false] {
            for c in [KeyCode::Left, KeyCode::Char('b')] {
                assert!(matches!(default_key(WinName::INPUT, &alt(c), global), KeyResult::Action(Action::Motion(Motion::WordPrev))), "{c:?}");
            }
            for c in [KeyCode::Right, KeyCode::Char('f')] {
                assert!(matches!(default_key(WinName::INPUT, &alt(c), global), KeyResult::Action(Action::Motion(Motion::WordEndAfter))), "{c:?}");
            }
        }
        // Alt 없는 화살표는 그대로 한 글자
        assert!(matches!(default_key(WinName::INPUT, &KeyEvent::new(KeyCode::Left, KeyModifiers::NONE), false), KeyResult::Action(Action::Left)));
        assert_eq!(Action::from_name("motion.word_end_after"), Some(Action::Motion(Motion::WordEndAfter)));
    }

    #[test]
    fn builtin_tree_arrows_fold_and_pages() {
        let k = |c| KeyEvent::new(c, KeyModifiers::NONE);
        assert!(matches!(default_key(WinName::TREE, &k(KeyCode::Left), true), KeyResult::Action(Action::TreeCollapse)));
        assert!(matches!(default_key(WinName::TREE, &k(KeyCode::Right), true), KeyResult::Action(Action::TreeExpand)));
        assert!(matches!(default_key(WinName::TREE, &k(KeyCode::PageDown), true), KeyResult::Action(Action::TreeHalfDown)));
        let shift_h = KeyEvent::new(KeyCode::Char('H'), KeyModifiers::SHIFT);
        assert!(matches!(default_key(WinName::TREE, &shift_h, true), KeyResult::Action(Action::TreeScope)));
        assert!(matches!(default_key(WinName::TREE, &k(KeyCode::Left), false), KeyResult::None), "플러그인이 내장 키를 끄면 없다");
    }
}
