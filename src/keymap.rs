//! 키 → 동작 (내장 키맵). 동작마다 이름이 있어서 Lua 플러그인(porchr-nvim)이 키를 다시 묶는다 (ADR-0007).
//! 플러그인이 없거나 고장 나면 이 키맵으로 돈다 (ADR-0011). 모드 없는 최소판이다 (ADR-0016).
//! 플러그인이 `porchr.opt.builtin_keys = false`로 끄면 전역 키(Ctrl+Q 등, Tab)와 대화 창 기본 키는 쓰지 않는다.
//! 입력창 글 편집 키(Enter 보내기, Alt·Shift+Enter, BS, 화살표, Ctrl+W/A/E)는 그래도 남는다 (INSERT 같은 글을 받는 모드에서.
//! normal·visual에서는 화살표 등이 vim 이동이 된다: plugin.rs `normal_fallback`). vim 편집 동작(이동·연산자·편집)은 내장 키맵에 묶지 않는다.
//! 키 제약: F키를 쓰지 않는다. Option+숫자는 AeroSpace가 쓴다. Ctrl+C는 입력 지우기일 뿐 중단이 아니다 (불만 ④).
//! 내장 키맵은 사용자 tmux가 prefix 없이 잡는 키(Ctrl+h/j/k/l, Ctrl+\, Ctrl+Shift+h/l/c)와 prefix(Ctrl+B)를 쓰지 않는다
//! (ADR-0015). 플러그인은 normal 계열 모드에 Ctrl+h/j/k/l을 묶는다 (ADR-0017, 사용자 tmux `is_vim`에 porchr-ui).
//! 입력창의 Ctrl+J(줄바꿈)는 사용자 tmux에서는 오지 않지만 Alt+Enter·Shift+Enter가 있다.
//! 답 창(권한 요청·질문)의 키는 ask.rs가 플러그인 키맵보다 먼저 받는다. 여기 `Focus::Permission`은 답 창이 쓰지 않은 키다.
//! 세션 트리(`Focus::Tree`, 묶음 C)의 내장 키는 ↑↓ ←(접기) →(펴기) PgUp PgDn(반 화면) H(모든 세션 ↔ 띄운 폴더 아래)
//! Home End Enter Del Esc뿐이다 (여러 개 고르기는 플러그인 키맵으로).
//! 맥락 보드(`Focus::Board`, 단계 5-2)도 같다: Ctrl+P 열기/닫기, 보드에서 ↑↓ Home End Enter Del Esc (더하기·고치기는 플러그인 키맵으로).
//! 세션 찾기 창(단계 6-2)은 Ctrl+F로 연다. 창 안의 키(↑↓·Ctrl+N/P·Enter·Esc·Ctrl+T)는 창이 먼저 받는다 (search_all.rs).

use crate::complete::Compl;
use crate::edit::{Cmd, Motion, Operator, TextObj};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Input,
    Transcript,
    Permission,
    /// 세션 트리 (왼쪽, 묶음 C)
    Tree,
    /// 맥락 보드 (오른쪽, 단계 5-2)
    Board,
}

impl Focus {
    /// 플러그인 API에서 쓰는 이름 (`porchr.state().focus`, 창 전용 키맵의 `win`)
    pub fn name(self) -> &'static str {
        match self {
            Focus::Input => "input",
            Focus::Transcript => "transcript",
            Focus::Permission => "permission",
            Focus::Tree => "tree",
            Focus::Board => "board",
        }
    }

    pub fn from_name(name: &str) -> Option<Focus> {
        [Focus::Input, Focus::Transcript, Focus::Permission, Focus::Tree, Focus::Board].into_iter().find(|f| f.name() == name)
    }

    /// 키맵 목록에 보일 이름
    pub fn label(self) -> &'static str {
        match self {
            Focus::Input => "입력창",
            Focus::Transcript => "대화 창",
            Focus::Permission => "답 창",
            Focus::Tree => "트리",
            Focus::Board => "맥락 보드",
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
    TreeScope,
    /// 커서 줄의 세션 id(폴더 줄이면 폴더 경로)를 복사한다 (로드맵 T9)
    TreeYank,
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
    SessionDelete,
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

impl Action {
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
        Action::TreeScope,
        Action::TreeYank,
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
        Action::SessionDelete,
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
            Action::TreeScope => "tree.scope",
            Action::TreeYank => "tree.yank",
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
            Action::SessionDelete => "session.delete",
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
    pub fn label(self) -> &'static str {
        match self {
            Action::Submit => "보내기",
            Action::Newline => "줄바꿈",
            Action::ClearInput => "입력 지우기",
            Action::Backspace => "지우기",
            Action::DeleteWordBack => "단어 지우기",
            Action::Delete => "뒤 글자 지우기",
            Action::Left => "왼쪽",
            Action::Right => "오른쪽",
            Action::Home => "줄 처음",
            Action::End => "줄 끝",
            Action::Up => "윗줄",
            Action::Down => "아랫줄",
            Action::FocusNext => "다음 영역",
            Action::FocusPrev => "이전 영역",
            Action::FocusInput => "입력창",
            Action::BlockNext => "아래 블록",
            Action::BlockPrev => "위 블록",
            Action::BlockFirst => "처음",
            Action::BlockLast => "끝",
            Action::BlockPageUp => "위로 5",
            Action::BlockPageDown => "아래로 5",
            Action::BlockToggle => "펼치기/접기",
            Action::BlockFull => "전부 펴기",
            Action::BlockClose => "한 단계 접기",
            Action::BlockOpen => "한 단계 펴기",
            Action::BlockCloseAll => "다 접기",
            Action::BlockToggleAll => "전부 펴기 ↔ 다 접기",
            Action::BlockOpenEvery => "모든 블록 전부 펴기",
            Action::BlockCloseEvery => "모든 블록 접기",
            Action::BlockNextFold => "다음 접는 블록 처음",
            Action::BlockPrevFold => "앞 접는 블록 끝",
            Action::BlockFoldStart => "이 블록 처음",
            Action::BlockFoldEnd => "이 블록 끝",
            Action::BlockReveal => "커서 블록이 접혔으면 펴기",
            Action::BlockYank => "블록 원문 복사",
            Action::PermissionAllow => "허용",
            Action::PermissionDeny => "거절",
            Action::AskFocus => "답 창으로",
            Action::SessionPick => "세션 고르기",
            Action::TreeToggle => "세션 트리",
            Action::TreeDown => "아래",
            Action::TreeUp => "위",
            Action::TreeFirst => "맨 위",
            Action::TreeLast => "맨 아래",
            Action::TreeOpen => "열기 · 폴더 접기/펴기",
            Action::TreeNew => "새 세션 (이 폴더)",
            Action::TreeDelete => "지우기",
            Action::TreeSelect => "여러 개 고르기",
            Action::TreeCancel => "고르기 그만",
            Action::TreePrevFolder => "앞 폴더",
            Action::TreeNextFolder => "다음 폴더",
            Action::TreeCollapse => "폴더 접기 (세션 줄이면 그 폴더로)",
            Action::TreeExpand => "폴더 펴기 (펼쳤으면 첫 세션으로)",
            Action::TreeFold => "폴더 접기/펴기",
            Action::TreeHalfDown => "반 화면 아래",
            Action::TreeHalfUp => "반 화면 위",
            Action::TreeScope => "모든 세션 ↔ 띄운 폴더 아래",
            Action::TreeYank => "세션 id 복사 (폴더 줄이면 경로)",
            Action::BoardToggle => "맥락 보드",
            Action::BoardAddBlock => "지금 블록을 보드에",
            Action::BoardDown => "아래",
            Action::BoardUp => "위",
            Action::BoardFirst => "맨 위",
            Action::BoardLast => "맨 아래",
            Action::BoardPrevSection => "앞 칸",
            Action::BoardNextSection => "다음 칸",
            Action::BoardOpen => "원래 메시지로 · 칸 접기/펴기",
            Action::BoardPreview => "미리 보기 (대화 창만 옮긴다)",
            Action::BoardAdd => "더하기 (이 칸에)",
            Action::BoardEdit => "고치기",
            Action::BoardDone => "끝 표시",
            Action::BoardDelete => "지우기",
            Action::BoardFold => "칸 접기/펴기",
            Action::BoardHalfDown => "반 화면 아래",
            Action::BoardHalfUp => "반 화면 위",
            Action::BoardSectionAdd => "칸 더하기 (이 세션)",
            Action::BoardInfo => "칸·항목 정보",
            Action::SessionDelete => "세션 지우기",
            Action::SessionNextWaiting => "답 대기 세션으로",
            Action::SessionPrev => "이전 세션",
            Action::SessionNext => "다음 세션",
            Action::SessionOther => "바로 전 세션",
            Action::KeymapList => "키맵 목록",
            Action::KeymapWindow => "이 창의 키",
            Action::NotifyHistory => "지난 알림",
            Action::InputToggle => "입력창 켜기/끄기",
            Action::InputOpen => "입력창 열고 쓰기",
            Action::WindowLeft => "왼쪽 창",
            Action::WindowDown => "아래 창",
            Action::WindowUp => "위 창",
            Action::WindowRight => "오른쪽 창",
            Action::Cancel => "턴 멈추기",
            Action::NewSession => "새 세션",
            Action::NewSessionFolder => "새 세션 (폴더 고르기)",
            Action::Reconnect => "다시 붙기",
            Action::Quit => "나가기",
            Action::SearchForward => "찾기",
            Action::SearchBackward => "뒤로 찾기",
            Action::SearchNext => "다음 찾은 곳",
            Action::SearchPrev => "앞 찾은 곳",
            Action::SearchWordForward => "커서 낱말 찾기",
            Action::SearchWordBackward => "커서 낱말 뒤로 찾기",
            Action::SearchClear => "찾은 곳 칠하기 끄기",
            Action::NormalOnce => "normal 명령 하나 하고 돌아오기 (INSERT Ctrl+o)",
            Action::OpForceChar => "글자 단위로 (연산자 뒤 v)",
            Action::OpForceLine => "줄 단위로 (연산자 뒤 V)",
            Action::OpForceBlock => "블록으로 (연산자 뒤 Ctrl+v)",
            Action::SearchPartForward => "커서 낱말 찾기 (낱말 일부도)",
            Action::SearchPartBackward => "커서 낱말 뒤로 찾기 (낱말 일부도)",
            Action::SearchDeclaration => "커서 낱말이 처음 나오는 곳",
            Action::SearchSessions => "세션 찾기",
            Action::SearchSessionsWord => "커서 낱말·고른 글로 세션 찾기",
            Action::TurnNext => "다음 턴",
            Action::TurnPrev => "앞 턴",
            Action::MarkSet => "마크 두기",
            Action::MarkJump => "마크로 (그 글자)",
            Action::MarkJumpLine => "마크로 (그 줄)",
            Action::JumpOlder => "뛰기 목록 앞 자리 (Ctrl+o)",
            Action::JumpNewer => "뛰기 목록 다음 자리 (Ctrl+i)",
            Action::ChangeOlder => "앞에 바꾼 곳 (g;)",
            Action::ChangeNewer => "뒤에 바꾼 곳 (g,)",
            Action::MarkNext => "다음 마크",
            Action::MarkPrev => "앞 마크",
            Action::MarkNextLine => "다음 마크 줄",
            Action::MarkPrevLine => "앞 마크 줄",
            Action::EditorOpen => "에디터로 편집",
            Action::CharInfo => "커서 글자의 번호 (ga)",
            Action::ByteInfo => "커서 글자의 바이트 (g8)",
            Action::PositionInfo => "커서 자리 (g Ctrl+g)",
            Action::OpenUnderCursor => "커서의 주소·경로 열기 (gx)",
            Action::FindForward => "글자 찾기 (+ 글자)",
            Action::FindBackward => "뒤로 글자 찾기 (+ 글자)",
            Action::TillForward => "글자 앞까지 (+ 글자)",
            Action::TillBackward => "뒤로 글자 뒤까지 (+ 글자)",
            Action::ReplaceChar => "글자 바꾸기 (+ 글자)",
            Action::InsertLiteral => "다음 키를 그대로 넣기",
            Action::InsertRegister => "레지스터 넣기 (+ \" 또는 +)",
            Action::ThemePick => "테마 고르기",
            Action::SetupPermission => "권한 모드 다시 고르기",
            Action::Motion(m) => m.label(),
            Action::TextObj(o) => o.label(),
            Action::Op(o) => o.label(),
            Action::Edit(c) => c.label(),
            Action::Compl(c) => c.label(),
        }
    }
}

/// 내장 키맵 표: (어디서, 키, 동작). 키맵 목록과 안내 문구가 쓴다. `default_key`와 맞춰 둔다
pub const BUILTIN: &[(&str, &str, Action)] = &[
    ("어디서나", "Ctrl+Q", Action::Quit),
    ("어디서나", "Ctrl+X", Action::Cancel),
    ("어디서나", "Ctrl+N", Action::NewSession),
    ("어디서나", "Ctrl+R", Action::Reconnect),
    ("어디서나", "Ctrl+O", Action::SessionPick),
    ("어디서나", "Ctrl+T", Action::TreeToggle),
    ("어디서나", "Ctrl+P", Action::BoardToggle),
    ("어디서나", "Ctrl+F", Action::SearchSessions),
    ("어디서나", "Ctrl+G", Action::SessionNextWaiting),
    ("어디서나", "Ctrl+C", Action::ClearInput),
    ("어디서나", "Tab", Action::FocusNext),
    ("어디서나", "Shift+Tab", Action::FocusPrev),
    ("입력창", "Enter", Action::Submit),
    ("입력창", "Alt+Enter", Action::Newline),
    ("입력창", "Shift+Enter", Action::Newline),
    ("입력창", "Ctrl+J", Action::Newline),
    ("입력창", "BS", Action::Backspace),
    ("입력창", "Ctrl+H", Action::Backspace),
    ("입력창", "Alt+BS", Action::DeleteWordBack),
    ("입력창", "Ctrl+W", Action::DeleteWordBack),
    ("입력창", "Del", Action::Delete),
    ("입력창", "←", Action::Left),
    ("입력창", "→", Action::Right),
    ("입력창", "Alt+← / Alt+B", Action::Motion(Motion::WordPrev)),
    ("입력창", "Alt+→ / Alt+F", Action::Motion(Motion::WordEndAfter)),
    ("입력창", "Home", Action::Home),
    ("입력창", "Ctrl+A", Action::Home),
    ("입력창", "End", Action::End),
    ("입력창", "Ctrl+E", Action::End),
    ("입력창", "↑", Action::Up),
    ("입력창", "↓", Action::Down),
    ("자동완성", "↑", Action::Compl(Compl::Prev)),
    ("자동완성", "↓", Action::Compl(Compl::Next)),
    ("자동완성", "Enter", Action::Compl(Compl::Accept)),
    ("자동완성", "Esc", Action::Compl(Compl::Hide)),
    ("자동완성", "Tab", Action::Compl(Compl::AcceptGhost)),
    ("대화 창", "↑", Action::BlockPrev),
    ("대화 창", "↓", Action::BlockNext),
    ("대화 창", "Home", Action::BlockFirst),
    ("대화 창", "End", Action::BlockLast),
    ("대화 창", "PgUp", Action::BlockPageUp),
    ("대화 창", "PgDn", Action::BlockPageDown),
    ("대화 창", "Enter", Action::BlockToggle),
    ("대화 창", "Space", Action::BlockToggle),
    ("대화 창", "→", Action::BlockFull),
    ("대화 창", "←", Action::BlockClose),
    ("대화 창", "Esc", Action::FocusInput),
    ("트리", "↑", Action::TreeUp),
    ("트리", "↓", Action::TreeDown),
    ("트리", "Home", Action::TreeFirst),
    ("트리", "End", Action::TreeLast),
    ("트리", "←", Action::TreeCollapse),
    ("트리", "→", Action::TreeExpand),
    ("트리", "PgDn", Action::TreeHalfDown),
    ("트리", "PgUp", Action::TreeHalfUp),
    ("트리", "H", Action::TreeScope),
    ("트리", "Enter", Action::TreeOpen),
    ("트리", "Del", Action::TreeDelete),
    ("트리", "Esc", Action::FocusInput),
    ("맥락 보드", "↑", Action::BoardUp),
    ("맥락 보드", "↓", Action::BoardDown),
    ("맥락 보드", "Home", Action::BoardFirst),
    ("맥락 보드", "End", Action::BoardLast),
    ("맥락 보드", "PgDn", Action::BoardHalfDown),
    ("맥락 보드", "PgUp", Action::BoardHalfUp),
    ("맥락 보드", "Enter", Action::BoardOpen),
    ("맥락 보드", "Del", Action::BoardDelete),
    ("맥락 보드", "Esc", Action::FocusInput),
];

/// 안내 문구에 쓰는 내장 키 이름: "Ctrl+X" (전역 키만, 처음 것)
pub fn builtin_key_names() -> Vec<(Action, String)> {
    let mut v: Vec<(Action, String)> = vec![];
    for (place, key, a) in BUILTIN {
        if *place == "어디서나" && !v.iter().any(|(x, _)| x == a) {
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
pub fn default_key(focus: Focus, key: &KeyEvent, global: bool) -> KeyResult {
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
        Focus::Input => match key.code {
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
        Focus::Transcript if !global => KeyResult::None,
        Focus::Transcript => match key.code {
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
        Focus::Tree if !global => KeyResult::None,
        Focus::Tree => match key.code {
            K::Up => A(Action::TreeUp),
            K::Down => A(Action::TreeDown),
            K::Home => A(Action::TreeFirst),
            K::End => A(Action::TreeLast),
            K::Left => A(Action::TreeCollapse),
            K::Right => A(Action::TreeExpand),
            K::PageDown => A(Action::TreeHalfDown),
            K::PageUp => A(Action::TreeHalfUp),
            K::Char('H') => A(Action::TreeScope),
            K::Enter => A(Action::TreeOpen),
            K::Delete => A(Action::TreeDelete),
            K::Esc => A(Action::FocusInput),
            _ => KeyResult::None,
        },
        Focus::Board if !global => KeyResult::None,
        Focus::Board => match key.code {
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
        // 답 창이 쓰지 않은 키. 글자는 무시한다 (실수로 답하지 않게, y/n·ㅛ/ㅜ도 답이 아니다)
        Focus::Permission => KeyResult::None,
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
        assert!(matches!(default_key(Focus::Input, &k(KeyCode::Char('q'), KeyModifiers::CONTROL), false), KeyResult::None));
        assert!(matches!(default_key(Focus::Input, &k(KeyCode::Tab, KeyModifiers::NONE), false), KeyResult::None));
        assert!(matches!(default_key(Focus::Transcript, &k(KeyCode::Up, KeyModifiers::NONE), false), KeyResult::None));
        assert!(matches!(default_key(Focus::Input, &k(KeyCode::Enter, KeyModifiers::NONE), false), KeyResult::Action(Action::Submit)));
        assert!(matches!(default_key(Focus::Input, &k(KeyCode::Backspace, KeyModifiers::NONE), false), KeyResult::Action(Action::Backspace)));
        assert!(matches!(default_key(Focus::Input, &k(KeyCode::Char('q'), KeyModifiers::CONTROL), true), KeyResult::Action(Action::Quit)));
    }

    #[test]
    fn builtin_alt_word_jumps_like_shell() {
        // 플러그인이 내장 전역 키를 꺼도 남는 입력창 편집 키다 (porchr-nvim INSERT에서도 먹는다)
        let alt = |c| KeyEvent::new(c, KeyModifiers::ALT);
        for global in [true, false] {
            for c in [KeyCode::Left, KeyCode::Char('b')] {
                assert!(matches!(default_key(Focus::Input, &alt(c), global), KeyResult::Action(Action::Motion(Motion::WordPrev))), "{c:?}");
            }
            for c in [KeyCode::Right, KeyCode::Char('f')] {
                assert!(matches!(default_key(Focus::Input, &alt(c), global), KeyResult::Action(Action::Motion(Motion::WordEndAfter))), "{c:?}");
            }
        }
        // Alt 없는 화살표는 그대로 한 글자
        assert!(matches!(default_key(Focus::Input, &KeyEvent::new(KeyCode::Left, KeyModifiers::NONE), false), KeyResult::Action(Action::Left)));
        assert_eq!(Action::from_name("motion.word_end_after"), Some(Action::Motion(Motion::WordEndAfter)));
    }

    #[test]
    fn builtin_tree_arrows_fold_and_pages() {
        let k = |c| KeyEvent::new(c, KeyModifiers::NONE);
        assert!(matches!(default_key(Focus::Tree, &k(KeyCode::Left), true), KeyResult::Action(Action::TreeCollapse)));
        assert!(matches!(default_key(Focus::Tree, &k(KeyCode::Right), true), KeyResult::Action(Action::TreeExpand)));
        assert!(matches!(default_key(Focus::Tree, &k(KeyCode::PageDown), true), KeyResult::Action(Action::TreeHalfDown)));
        let shift_h = KeyEvent::new(KeyCode::Char('H'), KeyModifiers::SHIFT);
        assert!(matches!(default_key(Focus::Tree, &shift_h, true), KeyResult::Action(Action::TreeScope)));
        assert!(matches!(default_key(Focus::Tree, &k(KeyCode::Left), false), KeyResult::None), "플러그인이 내장 키를 끄면 없다");
    }
}
