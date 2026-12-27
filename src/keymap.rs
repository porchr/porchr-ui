//! 키 → 동작 (내장 키맵). 동작마다 이름이 있어서 Lua 플러그인(porchr-nvim)이 키를 다시 묶는다.
//! 플러그인이 없거나 고장 나면 이 키맵으로 돈다. 모드 없는 최소판이다.
//! 플러그인이 `porchr.opt.builtin_keys = false`로 끄면 전역 키(Ctrl+Q 등, Tab)와 대화 창 기본 키는 쓰지 않는다.
//! 입력창 글 편집 키(Enter 보내기, Alt·Shift+Enter, BS, 화살표, Ctrl+W/A/E)는 그래도 남는다 (INSERT 같은 글을 받는 모드에서.
//! normal·visual에서는 화살표 등이 vim 이동이 된다: plugin.rs `normal_fallback`). vim 편집 동작(이동·연산자·편집)은 내장 키맵에 묶지 않는다.
//! 키 제약: F키를 쓰지 않는다. Option+숫자는 AeroSpace가 쓴다. Ctrl+C는 입력 지우기일 뿐 중단이 아니다.
//! 내장 키맵은 사용자 tmux가 prefix 없이 잡는 키(Ctrl+h/j/k/l, Ctrl+\, Ctrl+Shift+h/l/c)와 prefix(Ctrl+B)를 쓰지 않는다.
//! 플러그인은 normal 계열 모드에 Ctrl+h/j/k/l을 묶는다 (사용자 tmux `is_vim`에 porchr-ui).
//! 입력창의 Ctrl+J(줄바꿈)는 사용자 tmux에서는 오지 않지만 Alt+Enter가 있다 (tmux 안의 Shift+Enter는 Enter로 온다: 터미널이 Alt+Enter 바이트로 보낼 때만 줄바꿈).
//! 답 창(권한 요청·질문)의 키는 화면 플러그인의 답 창(porchr-code ask, keys_first 창 키맵)이나 엔진 최소판(ask.rs)이 플러그인 키맵보다 먼저 받는다. 여기 `WinName::PERMISSION`은 답 창이 쓰지 않은 키다.
//! 세션 트리(`WinName::TREE`)는 화면 플러그인의 Lua 창이다 (porchr-code의 tree 플러그인). 내장 키맵은 Ctrl+T와 트리 안
//! ↑↓ ←(접기) →(펴기) PgUp PgDn(반 화면) H(모든 세션 ↔ 띄운 폴더 아래) M Home End Enter Del Esc를 부품 동작 이름(`tree.*`, [`Bind::Component`])으로
//! 묶는다: 누를 때 화면 플러그인이 등록한 동작을 부른다 (여러 개 고르기 등은 그 플러그인의 키로).
//! 세션 찾기 창은 Ctrl+F로 연다. 창 안의 키(↑↓·Ctrl+N/P·Enter·Esc·Ctrl+T)는 창이 먼저 받는다 (search_all.rs).

use crate::complete::Compl;
use crate::edit::{Cmd, Motion, Operator, TextObj};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::borrow::Cow;

/// 포커스는 창 이름이다 (wins.rs). 창 전용 키맵(`win=`)·`mode.define{focus}`도 같은 이름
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
    /// 입력창의 앞·뒤 보낸 글 (porchr#26, prompt_history.rs)
    HistoryPrev,
    HistoryNext,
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
    /// 전부 펴기 (도구는 명령·입력 전체·결과 전체)
    BlockFull,
    /// 한 단계 접기 (도구: 전부 → 30줄 → 접힘)
    BlockClose,
    /// 본문 접기 (vim `zo` `zC` `zA` `zR` `zM` `zj` `zk` `[z` `]z` `zv`). 블록 하나가 접기 하나다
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
    /// 작업 과정(Work) 숨김을 켜고 끈다 (porchr#62): 숨기면 Work가 줄 없이 빠지고 턴 끝 줄은 남는다
    TranscriptToggleWork,
    /// 커서가 있는 블록의 원문(에이전트 글은 Markdown, 도구는 명령과 결과 전체)을 복사한다 (대화 창에서만)
    BlockYank,
    PermissionAllow,
    PermissionDeny,
    AskFocus,
    /// 답 창에서 나간다 (요청은 기다린다): 답 창에 오기 전 창으로 (곁 창을 지나 들어왔으면 그 앞 창, 답 창 플러그인의 Esc)
    AskLeave,
    /// 포커스가 있는 Lua 창의 엔진 커서 (플러그인 API 3, `cursor = "engine"`). 숫자 접두를 센다
    WinCursorDown,
    WinCursorUp,
    WinCursorFirst,
    WinCursorLast,
    WinCursorHalfDown,
    WinCursorHalfUp,
    SessionDelete,
    /// 세션의 에이전트 프로세스 닫기 (턴 중·백그라운드 작업이 남았으면 확인 창, close_agent.rs). 기록은 남고 다음 글이 다시 띄운다
    SessionCloseAgent,
    /// 지금 세션 id 복사 (이름 바꾸기 창 `session.rename`은 화면 플러그인)
    SessionYank,
    /// 구독 사용량을 코어에 다시 묻는다 (받은 때가 새로 바뀐다, 화면 플러그인의 사용량 창이 열 때 부른다)
    UsageRefresh,
    /// 권한 모드를 다음 것으로 (Claude Code 터미널의 Shift+Tab 차례, `session.permission_mode.set`)
    PermissionModeNext,
    SessionNextWaiting,
    SessionPrev,
    SessionNext,
    SessionOther,
    InputToggle,
    InputOpen,
    WindowLeft,
    WindowDown,
    WindowUp,
    WindowRight,
    // window 나누기·buffer 목록 (porchr#46, splits.rs)
    BufferNext,
    BufferPrev,
    BufferOther,
    BufferMoveNext,
    BufferMovePrev,
    BufferClose,
    BufferCloseOthers,
    BufferCloseLeft,
    BufferCloseRight,
    WindowSplit,
    WindowVsplit,
    WindowClose,
    WindowOnly,
    WindowNext,
    WindowPrev,
    WindowWider,
    WindowNarrower,
    WindowTaller,
    WindowShorter,
    WindowEqual,
    WindowMaximize,
    /// 탭 (porchr#46, tabs.rs): 새 탭(welcome), 다음 탭(숫자 접두는 그 번호의 탭: vim `{count}gt`), 앞 탭(숫자 접두만큼 앞: `{count}gT`),
    /// 처음·마지막 탭, 지금 탭 닫기(마지막 탭이면 welcome), 다른 탭 모두 닫기
    TabNew,
    TabNext,
    TabPrev,
    TabFirst,
    TabLast,
    TabClose,
    TabOnly,
    Cancel,
    NewSession,
    /// 시작 화면을 welcome으로 (porchr#79 시작 화면 `n`): 입력창에 첫 글을 쓰면 띄운 폴더에 새 세션. 시작 화면이 아니면 알리기만
    StartNew,
    /// 직전 ui-snapshot을 되살린다 (porchr#79 시작 화면 `s`, snapshot.rs): 이 porchr-ui를 켤 때 읽은 것, 묻지 않는다. 없으면 알리기만
    SnapshotRestore,
    /// 지금 세션 fork: 같은 폴더에 새 세션, 그 대화는 이 세션의 대화를 이어받는다. 내장 키는 없다
    SessionFork,
    /// 지금 세션의 폴더에 sub 세션: 지금 세션이 main이면 그 아래, sub면 그 main 아래. 내장 키는 없다
    NewSubSession,
    /// 도는 백그라운드 작업을 띄운 도구 블록으로. 누를 때마다 다음 작업으로 돈다. 내장 키는 없다
    TasksJump,
    /// 지금 main의 도는 sub로 (입력창 밑 도는 sub 줄). main에서는 첫 sub, sub에서는 다음 sub, 끝이면 main으로. 내장 키는 없다
    SubsJump,
    /// 흐름을 직접 넘긴다: 입력창의 글(비었으면 에이전트의 마지막 글)이 보고. 확인 창을 거친다. 내장 키는 없다
    FlowHandoff,
    Reconnect,
    Quit,
    /// 찾기 (search.rs): 지금 창(대화 창·입력창)의 글. `/` `?`는 찾기 줄(머리줄 자리)을 연다
    SearchForward,
    SearchBackward,
    SearchNext,
    SearchPrev,
    SearchWordForward,
    SearchWordBackward,
    SearchClear,
    /// `g*` `g#` (낱말 일부도), `gd` `gD` (글에서 처음 나오는 곳)
    SearchPartForward,
    SearchPartBackward,
    SearchDeclaration,
    /// 커서 낱말(visual이면 고른 글)로 세션 찾기 창을 연다 (LazyVim `<leader>sw`): 엔진이 말을 만들어 화면 플러그인의 `search.sessions{text}`를
    /// 부른다 (세션 찾기 창은 화면 플러그인)
    SearchSessionsWord,
    /// 턴 점프 (대화 창): 앞·다음 사용자 질문 블록
    TurnNext,
    TurnPrev,
    /// 링크 글 점프 (대화 창·canvas window): 다음·앞 링크 글 처음 (Markdown 링크는 링크 글, 맨 주소는 그 주소)
    LinkNext,
    LinkPrev,
    /// flash.nvim식 이름표 뛰기 (`s`, flash.rs): 친 글이 맞는 보이는 곳마다 이름표, 이름표를 치면 그리로. 연산자 뒤·visual에서도
    FlashJump,
    /// 마크 (대화 창). 키 처리기가 글자 하나를 더 받는다 (`ma`, `'a`, `` `a ``)
    MarkSet,
    MarkJump,
    MarkJumpLine,
    /// 뛰기 목록·바꾼 곳 목록·마크 사이 (inmarks.rs). 바꾼 곳 목록은 입력창만
    JumpOlder,
    JumpNewer,
    ChangeOlder,
    ChangeNewer,
    MarkNext,
    MarkPrev,
    MarkNextLine,
    MarkPrevLine,
    /// 입력창 글을 `$EDITOR`로 편집한다 (Claude Code의 Ctrl+G)
    EditorOpen,
    /// 에이전트 CLI의 로그인: `$EDITOR`처럼 화면을 넘겨 `porchr login`을 돌린다 (Claude Code는 `claude -p`에서 `/login`을 막는다)
    AgentLogin,
    /// 클립보드 그림을 입력창에 붙인다 (자리 글 `[Image #N]`, attach.rs. Claude Code의 Ctrl+V)
    PasteImage,
    /// 글자·자리 정보와 주소 열기: `ga` `g8` `g Ctrl+g` `gx`. 지금 창(입력창·대화 창)의 커서
    CharInfo,
    ByteInfo,
    PositionInfo,
    OpenUnderCursor,
    /// 글 속 경로를 canvas buffer로 (`gf`: 지금 window가 canvas·welcome이면 그 window에, 대화면 오른쪽에 나눠서), 아래로 나눠서 (`<C-w>f`)
    OpenFile,
    OpenFileSplit,
    /// 글 속 경로를 새 탭에 (`<C-w>gf`)
    OpenFileTab,
    /// 에이전트가 마지막으로 쓴 캔버스를 연다 (`canvas.written` 알림이 이 키를 보인다)
    CanvasOpenLast,
    /// 글자 하나를 더 받는 vim 동작: `f F t T` 글자 찾기, `r` 글자 바꾸기, INSERT `Ctrl+v` 그대로 넣기,
    /// INSERT `Ctrl+r` 레지스터 넣기
    FindForward,
    FindBackward,
    TillForward,
    TillBackward,
    ReplaceChar,
    InsertLiteral,
    InsertRegister,
    /// 처음 실행 창을 다시 연다 (setup.rs): 새 세션의 권한 모드를 다시 고른다
    SetupPermission,
    /// 처음 실행 창의 조작 고르기 쪽을 연다: 조작 플러그인을 다시 고른다 (고르면 바로 다시 읽는다). 내장 키는 없다
    SetupKeymap,
    /// vim 편집 (edit.rs). 입력창에서 먹는다. 대화 창(읽기 전용 버퍼)은 이동·고르기·복사만
    Motion(Motion),
    TextObj(TextObj),
    /// INSERT `Ctrl+o`: normal 명령 하나를 하고 INSERT로 돌아온다 (플러그인 모드가 있을 때)
    NormalOnce,
    /// 연산자 뒤 `v` `V`: 다음 이동을 글자·줄 단위로 (`:h o_v`. 연산자를 기다릴 때만)
    OpForceChar,
    OpForceLine,
    /// 연산자 뒤 `Ctrl+v`: 다음 이동을 블록으로 (`:h o_CTRL-V`)
    OpForceBlock,
    Op(Operator),
    Edit(Cmd),
    /// 입력창 자동완성 (complete.rs)
    Compl(Compl),
}

/// 엔진에는 없고 기본 화면 플러그인(porchr-code)이 등록하는 동작의 이름 (옮긴 부품: 트리 `tree.*`·
/// 목록 창·고르기 창). 조작 플러그인·사용자 init.lua·내장 키맵이 이 이름으로 묶는다: 누를 때 등록한 플러그인이 없으면 모르는 동작이 아니라
/// 기본 화면 플러그인의 동작이라고 알린다 (목록 창 일곱, 세션 고르기·이름 바꾸기·세션 찾기, 폴더 고르기·이어받기)
const SCREEN_ACTIONS: &[&str] = &[
    "keymap.list",
    "keymap.window",
    "notify.history",
    "theme.pick",
    "flow.view",
    "session.info",
    "usage.view",
    "session.pick",
    "session.rename",
    "search.sessions",
    "session.new_folder",
    "session.new_agent",
    "session.adopt",
    // 보낸 글 찾기 창 (porchr#26)
    "search.history",
    // 세션의 모델·effort·권한 모드 창 (입력창 `/model`·`/effort`도 이 창을 연다)
    "session.spec",
    // 질문 그림 갤러리 (porchr#35): 대화 창 질문 밑 그림 줄을 누르거나 그 줄에서 Enter면 엔진이 인자와 함께 부른다
    "image.view",
    // canvas 고르기 창 (porchr#46): 대화를 보이는 window를 나눌 때 엔진이 `{ where }`와 함께 부른다. 이 탭의 buffer 고르기 창
    "canvas.pick",
    "buffer.pick",
    // 최근 세션 고르기 창 (porchr#79 시작 화면 `r`): 최근 활동 순, 맨 위가 직전 세션
    "session.recent",
    // 휴지통 창: 지운 세션 되살리기·영구히 지우기 (읽기·동작은 trash_api.rs)
    "trash.view",
];

/// 기본 화면 플러그인이 등록하는 동작 이름인가 ([`SCREEN_ACTIONS`], `tree.*`)
pub fn screen_action(name: &str) -> bool {
    name.starts_with("tree.") || SCREEN_ACTIONS.contains(&name)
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
        Action::HistoryPrev,
        Action::HistoryNext,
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
        Action::TranscriptToggleWork,
        Action::BlockYank,
        Action::PermissionAllow,
        Action::PermissionDeny,
        Action::AskFocus,
        Action::AskLeave,
        Action::WinCursorDown,
        Action::WinCursorUp,
        Action::WinCursorFirst,
        Action::WinCursorLast,
        Action::WinCursorHalfDown,
        Action::WinCursorHalfUp,
        Action::SessionDelete,
        Action::SessionCloseAgent,
        Action::SessionYank,
        Action::UsageRefresh,
        Action::PermissionModeNext,
        Action::SessionNextWaiting,
        Action::SessionPrev,
        Action::SessionNext,
        Action::SessionOther,
        Action::InputToggle,
        Action::InputOpen,
        Action::WindowLeft,
        Action::WindowDown,
        Action::WindowUp,
        Action::WindowRight,
        Action::BufferNext,
        Action::BufferPrev,
        Action::BufferOther,
        Action::BufferMoveNext,
        Action::BufferMovePrev,
        Action::BufferClose,
        Action::BufferCloseOthers,
        Action::BufferCloseLeft,
        Action::BufferCloseRight,
        Action::WindowSplit,
        Action::WindowVsplit,
        Action::WindowClose,
        Action::WindowOnly,
        Action::WindowNext,
        Action::WindowPrev,
        Action::WindowWider,
        Action::WindowNarrower,
        Action::WindowTaller,
        Action::WindowShorter,
        Action::WindowEqual,
        Action::WindowMaximize,
        Action::TabNew,
        Action::TabNext,
        Action::TabPrev,
        Action::TabFirst,
        Action::TabLast,
        Action::TabClose,
        Action::TabOnly,
        Action::Cancel,
        Action::NewSession,
        Action::StartNew,
        Action::SnapshotRestore,
        Action::NewSubSession,
        Action::SessionFork,
        Action::TasksJump,
        Action::SubsJump,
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
        Action::SearchSessionsWord,
        Action::TurnNext,
        Action::TurnPrev,
        Action::LinkNext,
        Action::LinkPrev,
        Action::FlashJump,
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
        Action::AgentLogin,
        Action::PasteImage,
        Action::CharInfo,
        Action::ByteInfo,
        Action::PositionInfo,
        Action::OpenUnderCursor,
        Action::OpenFile,
        Action::OpenFileSplit,
        Action::OpenFileTab,
        Action::CanvasOpenLast,
        Action::FindForward,
        Action::FindBackward,
        Action::TillForward,
        Action::TillBackward,
        Action::ReplaceChar,
        Action::InsertLiteral,
        Action::InsertRegister,
        Action::SetupPermission,
        Action::SetupKeymap,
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
            Action::HistoryPrev => "input.history_prev",
            Action::HistoryNext => "input.history_next",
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
            Action::TranscriptToggleWork => "transcript.toggle_work",
            Action::BlockYank => "block.yank",
            Action::PermissionAllow => "permission.allow",
            Action::PermissionDeny => "permission.deny",
            Action::AskFocus => "ask.focus",
            Action::AskLeave => "ask.leave",
            Action::WinCursorDown => "win.cursor_down",
            Action::WinCursorUp => "win.cursor_up",
            Action::WinCursorFirst => "win.cursor_first",
            Action::WinCursorLast => "win.cursor_last",
            Action::WinCursorHalfDown => "win.cursor_half_down",
            Action::WinCursorHalfUp => "win.cursor_half_up",
            Action::SessionDelete => "session.delete",
            Action::SessionCloseAgent => "session.close_agent",
            Action::UsageRefresh => "usage.refresh",
            Action::PermissionModeNext => "permission_mode.next",
            Action::SessionYank => "session.yank",
            Action::SessionNextWaiting => "session.next_waiting",
            Action::SessionPrev => "session.prev",
            Action::SessionNext => "session.next",
            Action::SessionOther => "session.other",
            Action::InputToggle => "input.toggle",
            Action::InputOpen => "input.open",
            Action::WindowLeft => "window.left",
            Action::WindowDown => "window.down",
            Action::WindowUp => "window.up",
            Action::WindowRight => "window.right",
            Action::BufferNext => "buffer.next",
            Action::BufferPrev => "buffer.prev",
            Action::BufferOther => "buffer.other",
            Action::BufferMoveNext => "buffer.move_next",
            Action::BufferMovePrev => "buffer.move_prev",
            Action::BufferClose => "buffer.close",
            Action::BufferCloseOthers => "buffer.close_others",
            Action::BufferCloseLeft => "buffer.close_left",
            Action::BufferCloseRight => "buffer.close_right",
            Action::WindowSplit => "window.split",
            Action::WindowVsplit => "window.vsplit",
            Action::WindowClose => "window.close",
            Action::WindowOnly => "window.only",
            Action::WindowNext => "window.next",
            Action::WindowPrev => "window.prev",
            Action::WindowWider => "window.wider",
            Action::WindowNarrower => "window.narrower",
            Action::WindowTaller => "window.taller",
            Action::WindowShorter => "window.shorter",
            Action::WindowEqual => "window.equal",
            Action::WindowMaximize => "window.maximize",
            Action::TabNew => "tab.new",
            Action::TabNext => "tab.next",
            Action::TabPrev => "tab.prev",
            Action::TabFirst => "tab.first",
            Action::TabLast => "tab.last",
            Action::TabClose => "tab.close",
            Action::TabOnly => "tab.only",
            Action::Cancel => "agent.cancel",
            Action::NewSession => "session.new",
            Action::StartNew => "start.new",
            Action::SnapshotRestore => "snapshot.restore",
            Action::NewSubSession => "session.new_sub",
            Action::SessionFork => "session.fork",
            Action::TasksJump => "tasks.jump",
            Action::SubsJump => "subs.jump",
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
            Action::SearchSessionsWord => "search.sessions_word",
            Action::TurnNext => "turn.next",
            Action::LinkNext => "link.next",
            Action::LinkPrev => "link.prev",
            Action::FlashJump => "flash.jump",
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
            Action::AgentLogin => "agent.login",
            Action::PasteImage => "input.paste_image",
            Action::CharInfo => "info.char",
            Action::ByteInfo => "info.bytes",
            Action::PositionInfo => "info.position",
            Action::OpenUnderCursor => "open.cursor",
            Action::OpenFile => "open.file",
            Action::OpenFileSplit => "open.file_split",
            Action::OpenFileTab => "open.file_tab",
            Action::CanvasOpenLast => "canvas.open_last",
            Action::FindForward => "motion.find_forward",
            Action::FindBackward => "motion.find_backward",
            Action::TillForward => "motion.till_forward",
            Action::TillBackward => "motion.till_backward",
            Action::ReplaceChar => "edit.replace_char",
            Action::InsertLiteral => "edit.insert_literal",
            Action::InsertRegister => "edit.insert_register",
            Action::SetupPermission => "setup.permission",
            Action::SetupKeymap => "setup.keymap",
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
            Action::HistoryPrev => t!("keymap.history_prev"),
            Action::HistoryNext => t!("keymap.history_next"),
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
            Action::TranscriptToggleWork => t!("keymap.transcript_toggle_work"),
            Action::BlockYank => t!("keymap.block_yank"),
            Action::PermissionAllow => t!("keymap.permission_allow"),
            Action::PermissionDeny => t!("keymap.permission_deny"),
            Action::AskFocus => t!("keymap.ask_focus"),
            Action::AskLeave => t!("keymap.ask_leave"),
            Action::WinCursorDown => t!("keymap.win_cursor_down"),
            Action::WinCursorUp => t!("keymap.win_cursor_up"),
            Action::WinCursorFirst => t!("keymap.win_cursor_first"),
            Action::WinCursorLast => t!("keymap.win_cursor_last"),
            Action::WinCursorHalfDown => t!("keymap.tree_half_down"),
            Action::WinCursorHalfUp => t!("keymap.tree_half_up"),
            Action::SessionDelete => t!("keymap.session_delete"),
            Action::SessionCloseAgent => t!("keymap.session_close_agent"),
            Action::UsageRefresh => t!("keymap.usage_refresh"),
            Action::PermissionModeNext => t!("keymap.permission_mode_next"),
            Action::SessionYank => t!("keymap.session_yank"),
            Action::SessionNextWaiting => t!("keymap.session_next_waiting"),
            Action::SessionPrev => t!("keymap.session_prev"),
            Action::SessionNext => t!("keymap.session_next"),
            Action::SessionOther => t!("keymap.session_other"),
            Action::InputToggle => t!("keymap.input_toggle"),
            Action::InputOpen => t!("keymap.input_open"),
            Action::WindowLeft => t!("keymap.window_left"),
            Action::WindowDown => t!("keymap.window_down"),
            Action::WindowUp => t!("keymap.window_up"),
            Action::WindowRight => t!("keymap.window_right"),
            Action::BufferNext => t!("keymap.buffer_next"),
            Action::BufferPrev => t!("keymap.buffer_prev"),
            Action::BufferOther => t!("keymap.buffer_other"),
            Action::BufferMoveNext => t!("keymap.buffer_move_next"),
            Action::BufferMovePrev => t!("keymap.buffer_move_prev"),
            Action::BufferClose => t!("keymap.buffer_close"),
            Action::BufferCloseOthers => t!("keymap.buffer_close_others"),
            Action::BufferCloseLeft => t!("keymap.buffer_close_left"),
            Action::BufferCloseRight => t!("keymap.buffer_close_right"),
            Action::WindowSplit => t!("keymap.window_split"),
            Action::WindowVsplit => t!("keymap.window_vsplit"),
            Action::WindowClose => t!("keymap.window_close"),
            Action::WindowOnly => t!("keymap.window_only"),
            Action::WindowNext => t!("keymap.window_next"),
            Action::WindowPrev => t!("keymap.window_prev"),
            Action::WindowWider => t!("keymap.window_wider"),
            Action::WindowNarrower => t!("keymap.window_narrower"),
            Action::WindowTaller => t!("keymap.window_taller"),
            Action::WindowShorter => t!("keymap.window_shorter"),
            Action::WindowEqual => t!("keymap.window_equal"),
            Action::WindowMaximize => t!("keymap.window_maximize"),
            Action::TabNew => t!("keymap.tab_new"),
            Action::TabNext => t!("keymap.tab_next"),
            Action::TabPrev => t!("keymap.tab_prev"),
            Action::TabFirst => t!("keymap.tab_first"),
            Action::TabLast => t!("keymap.tab_last"),
            Action::TabClose => t!("keymap.tab_close"),
            Action::TabOnly => t!("keymap.tab_only"),
            Action::Cancel => t!("keymap.cancel"),
            Action::NewSession => t!("keymap.new_session"),
            Action::StartNew => t!("keymap.start_new"),
            Action::SnapshotRestore => t!("keymap.snapshot_restore"),
            Action::NewSubSession => t!("keymap.new_sub_session"),
            Action::SessionFork => t!("keymap.session_fork"),
            Action::TasksJump => t!("keymap.tasks_jump"),
            Action::SubsJump => t!("keymap.subs_jump"),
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
            Action::SearchSessionsWord => t!("keymap.search_sessions_word"),
            Action::TurnNext => t!("keymap.turn_next"),
            Action::LinkNext => t!("keymap.link_next"),
            Action::LinkPrev => t!("keymap.link_prev"),
            Action::FlashJump => t!("keymap.flash_jump"),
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
            Action::AgentLogin => t!("keymap.agent_login"),
            Action::PasteImage => t!("keymap.paste_image"),
            Action::CharInfo => t!("keymap.char_info"),
            Action::ByteInfo => t!("keymap.byte_info"),
            Action::PositionInfo => t!("keymap.position_info"),
            Action::OpenUnderCursor => t!("keymap.open_under_cursor"),
            Action::OpenFile => t!("keymap.open_file"),
            Action::OpenFileSplit => t!("keymap.open_file_split"),
            Action::OpenFileTab => t!("keymap.open_file_tab"),
            Action::CanvasOpenLast => t!("keymap.canvas_open_last"),
            Action::FindForward => t!("keymap.find_forward"),
            Action::FindBackward => t!("keymap.find_backward"),
            Action::TillForward => t!("keymap.till_forward"),
            Action::TillBackward => t!("keymap.till_backward"),
            Action::ReplaceChar => t!("keymap.replace_char"),
            Action::InsertLiteral => t!("keymap.insert_literal"),
            Action::InsertRegister => t!("keymap.insert_register"),
            Action::SetupPermission => t!("keymap.setup_permission"),
            Action::SetupKeymap => t!("keymap.setup_keymap"),
            Action::Motion(m) => m.label(),
            Action::TextObj(o) => o.label(),
            Action::Op(o) => o.label(),
            Action::Edit(c) => c.label(),
            Action::Compl(c) => c.label(),
        }
    }
}

/// 내장 키맵 표: (어디서, 키, 묶은 것). 키맵 목록과 안내 문구가 쓴다. `default_key`와 맞춰 둔다
pub const BUILTIN: &[(Place, &str, Bind)] = &[
    (Place::Global, "Ctrl+Q", Bind::Act(Action::Quit)),
    (Place::Global, "Ctrl+X", Bind::Act(Action::Cancel)),
    (Place::Global, "Ctrl+N", Bind::Act(Action::NewSession)),
    (Place::Global, "Ctrl+R", Bind::Act(Action::Reconnect)),
    (Place::Global, "Ctrl+O", Bind::Component("session.pick")),
    (Place::Global, "Ctrl+T", Bind::Component("tree.toggle")),
    (Place::Global, "Ctrl+F", Bind::Component("search.sessions")),
    (Place::Global, "Ctrl+G", Bind::Act(Action::SessionNextWaiting)),
    (Place::Global, "Ctrl+C", Bind::Act(Action::ClearInput)),
    (Place::Global, "Tab", Bind::Act(Action::FocusNext)),
    (Place::Global, "Shift+Tab", Bind::Act(Action::FocusPrev)),
    (Place::Win(WinName::INPUT), "Enter", Bind::Act(Action::Submit)),
    (Place::Win(WinName::INPUT), "Alt+Enter", Bind::Act(Action::Newline)),
    (Place::Win(WinName::INPUT), "Shift+Enter", Bind::Act(Action::Newline)),
    (Place::Win(WinName::INPUT), "Ctrl+J", Bind::Act(Action::Newline)),
    (Place::Win(WinName::INPUT), "BS", Bind::Act(Action::Backspace)),
    (Place::Win(WinName::INPUT), "Ctrl+H", Bind::Act(Action::Backspace)),
    (Place::Win(WinName::INPUT), "Alt+BS", Bind::Act(Action::DeleteWordBack)),
    (Place::Win(WinName::INPUT), "Ctrl+W", Bind::Act(Action::DeleteWordBack)),
    (Place::Win(WinName::INPUT), "Del", Bind::Act(Action::Delete)),
    (Place::Win(WinName::INPUT), "←", Bind::Act(Action::Left)),
    (Place::Win(WinName::INPUT), "→", Bind::Act(Action::Right)),
    (Place::Win(WinName::INPUT), "Alt+← / Alt+B", Bind::Act(Action::Motion(Motion::WordPrev))),
    (Place::Win(WinName::INPUT), "Alt+→ / Alt+F", Bind::Act(Action::Motion(Motion::WordEndAfter))),
    (Place::Win(WinName::INPUT), "Home", Bind::Act(Action::Home)),
    (Place::Win(WinName::INPUT), "Ctrl+A", Bind::Act(Action::Home)),
    (Place::Win(WinName::INPUT), "End", Bind::Act(Action::End)),
    (Place::Win(WinName::INPUT), "Ctrl+E", Bind::Act(Action::End)),
    (Place::Win(WinName::INPUT), "↑", Bind::Act(Action::Up)),
    (Place::Win(WinName::INPUT), "↓", Bind::Act(Action::Down)),
    (Place::Completion, "↑", Bind::Act(Action::Compl(Compl::Prev))),
    (Place::Completion, "↓", Bind::Act(Action::Compl(Compl::Next))),
    (Place::Completion, "Enter", Bind::Act(Action::Compl(Compl::Accept))),
    (Place::Completion, "Esc", Bind::Act(Action::Compl(Compl::Hide))),
    (Place::Completion, "Tab", Bind::Act(Action::Compl(Compl::AcceptGhost))),
    (Place::Win(WinName::TRANSCRIPT), "↑", Bind::Act(Action::BlockPrev)),
    (Place::Win(WinName::TRANSCRIPT), "↓", Bind::Act(Action::BlockNext)),
    (Place::Win(WinName::TRANSCRIPT), "Home", Bind::Act(Action::BlockFirst)),
    (Place::Win(WinName::TRANSCRIPT), "End", Bind::Act(Action::BlockLast)),
    (Place::Win(WinName::TRANSCRIPT), "PgUp", Bind::Act(Action::BlockPageUp)),
    (Place::Win(WinName::TRANSCRIPT), "PgDn", Bind::Act(Action::BlockPageDown)),
    (Place::Win(WinName::TRANSCRIPT), "Enter", Bind::Act(Action::BlockToggle)),
    (Place::Win(WinName::TRANSCRIPT), "Space", Bind::Act(Action::BlockToggle)),
    (Place::Win(WinName::TRANSCRIPT), "→", Bind::Act(Action::BlockFull)),
    (Place::Win(WinName::TRANSCRIPT), "←", Bind::Act(Action::BlockClose)),
    (Place::Win(WinName::TRANSCRIPT), "Esc", Bind::Act(Action::FocusInput)),
    (Place::Win(WinName::TREE), "↑", Bind::Component("tree.up")),
    (Place::Win(WinName::TREE), "↓", Bind::Component("tree.down")),
    (Place::Win(WinName::TREE), "Home", Bind::Component("tree.first")),
    (Place::Win(WinName::TREE), "End", Bind::Component("tree.last")),
    (Place::Win(WinName::TREE), "←", Bind::Component("tree.collapse")),
    (Place::Win(WinName::TREE), "→", Bind::Component("tree.expand")),
    (Place::Win(WinName::TREE), "PgDn", Bind::Component("tree.half_down")),
    (Place::Win(WinName::TREE), "PgUp", Bind::Component("tree.half_up")),
    (Place::Win(WinName::TREE), "H", Bind::Component("tree.scope")),
    (Place::Win(WinName::TREE), "M", Bind::Component("tree.scope_main")),
    (Place::Win(WinName::TREE), "Enter", Bind::Component("tree.open")),
    (Place::Win(WinName::TREE), "Del", Bind::Component("tree.delete")),
    (Place::Win(WinName::TREE), "Esc", Bind::Act(Action::FocusInput)),
    // 시작 화면 (porchr#79): 입력창이 없어 한 글자 키. 조작 플러그인도 같은 키를 묶는다 (view.rs 시작 화면 메뉴가 이 창의 키를 보인다)
    (Place::Win(WinName::START), "f", Bind::Component("session.pick")),
    (Place::Win(WinName::START), "c", Bind::Component("canvas.pick")),
    (Place::Win(WinName::START), "s", Bind::Act(Action::SnapshotRestore)),
    (Place::Win(WinName::START), "r", Bind::Component("session.recent")),
    (Place::Win(WinName::START), "n", Bind::Act(Action::StartNew)),
    (Place::Win(WinName::START), "/", Bind::Component("search.sessions")),
    (Place::Win(WinName::START), "e", Bind::Component("tree.toggle")),
    (Place::Win(WinName::START), "q", Bind::Act(Action::Quit)),
];

/// 내장 키맵이 묶는 것: 엔진 동작, 또는 화면 플러그인이 등록하는 부품 동작의 이름. 부품 동작은 누를 때 푼다: 플러그인이 그 이름으로
/// 등록한 동작을 부르고, 없으면 기본 화면 플러그인이 맡는 동작이라고 알린다 (트리는 porchr-code의 tree 플러그인)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bind {
    Act(Action),
    Component(&'static str),
}

impl Bind {
    pub fn name(self) -> &'static str {
        match self {
            Bind::Act(a) => a.name(),
            Bind::Component(n) => n,
        }
    }

    /// 키맵 목록에 보일 이름
    pub fn label(self) -> Cow<'static, str> {
        match self {
            Bind::Act(a) => a.label(),
            Bind::Component(n) => component_label(n),
        }
    }
}

/// 내장 키맵이 묶는 부품 동작의 이름표 (그 부품을 그리는 화면 플러그인이 등록한다)
fn component_label(n: &'static str) -> Cow<'static, str> {
    match n {
        "tree.toggle" => t!("keymap.tree_toggle"),
        "tree.up" => t!("keymap.tree_up"),
        "tree.down" => t!("keymap.tree_down"),
        "tree.first" => t!("keymap.tree_first"),
        "tree.last" => t!("keymap.tree_last"),
        "tree.collapse" => t!("keymap.tree_collapse"),
        "tree.expand" => t!("keymap.tree_expand"),
        "tree.half_down" => t!("keymap.tree_half_down"),
        "tree.half_up" => t!("keymap.tree_half_up"),
        "tree.scope" => t!("keymap.tree_scope"),
        "tree.scope_main" => t!("keymap.tree_scope_main"),
        "tree.open" => t!("keymap.tree_open"),
        "tree.delete" => t!("keymap.tree_delete"),
        "session.pick" => t!("keymap.session_pick"),
        "search.sessions" => t!("keymap.search_sessions"),
        "session.recent" => t!("keymap.session_recent"),
        "canvas.pick" => t!("keymap.canvas_pick"),
        n => Cow::Borrowed(n),
    }
}

/// 안내 문구에 쓰는 내장 키 이름 중 화면 플러그인 동작(세션 고르기 Ctrl+O 등): (동작 이름, "Ctrl+O") (전역 키만, 처음 것)
pub fn builtin_screen_key_names() -> Vec<(&'static str, String)> {
    let mut v: Vec<(&'static str, String)> = vec![];
    for (place, key, b) in BUILTIN {
        let Bind::Component(n) = b else { continue };
        if *place == Place::Global && !v.iter().any(|(x, _)| x == n) {
            v.push((*n, key.to_string()));
        }
    }
    v
}

/// 내장 키맵의 시작 화면 키 (porchr#79): (동작 이름, 키, 설명) 표의 차례로. 시작 화면 메뉴가 보인다 (`UiState::start_keys`)
pub fn builtin_start_keys() -> Vec<(String, String, String)> {
    BUILTIN.iter().filter(|(p, _, _)| *p == Place::Win(WinName::START)).map(|(_, k, b)| (b.name().to_string(), k.to_string(), b.label().into_owned())).collect()
}

/// 안내 문구에 쓰는 내장 키 이름: "Ctrl+X" (전역 키만, 처음 것. 엔진 동작만)
pub fn builtin_key_names() -> Vec<(Action, String)> {
    let mut v: Vec<(Action, String)> = vec![];
    for (place, key, b) in BUILTIN {
        let Bind::Act(a) = b else { continue };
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
    /// 화면 플러그인이 등록하는 부품 동작 (이름)
    Component(&'static str),
    /// 입력창에 들어갈 글자
    Char(char),
    None,
}

/// 내장 키맵. `global`이 false면(플러그인이 builtin_keys를 껐을 때) 입력창 글 편집 키만 쓴다
pub fn default_key(focus: WinName, key: &KeyEvent, global: bool) -> KeyResult {
    use KeyCode as K;
    use KeyResult::Action as A;
    use KeyResult::Component as C;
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
            K::Char('o') if ctrl => return C("session.pick"),
            K::Char('t') if ctrl => return C("tree.toggle"),
            K::Char('f') if ctrl => return C("search.sessions"),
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
            // INSERT에서 Ctrl+h는 지우기 (터미널 관례). 창 이동 Ctrl+h는 플러그인이 normal 계열에만 묶는다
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
        WinName::START if !global => KeyResult::None,
        // 시작 화면 (porchr#79): 한 글자 키 (BUILTIN 표와 같다)
        WinName::START if ctrl || alt => KeyResult::None,
        WinName::START => match key.code {
            K::Char('f') => C("session.pick"),
            K::Char('c') => C("canvas.pick"),
            K::Char('s') => A(Action::SnapshotRestore),
            K::Char('r') => C("session.recent"),
            K::Char('n') => A(Action::StartNew),
            K::Char('/') => C("search.sessions"),
            K::Char('e') => C("tree.toggle"),
            K::Char('q') => A(Action::Quit),
            _ => KeyResult::None,
        },
        WinName::TREE if !global => KeyResult::None,
        WinName::TREE => match key.code {
            K::Up => C("tree.up"),
            K::Down => C("tree.down"),
            K::Home => C("tree.first"),
            K::End => C("tree.last"),
            K::Left => C("tree.collapse"),
            K::Right => C("tree.expand"),
            K::PageDown => C("tree.half_down"),
            K::PageUp => C("tree.half_up"),
            K::Char('H') => C("tree.scope"),
            K::Char('M') => C("tree.scope_main"),
            K::Enter => C("tree.open"),
            K::Delete => C("tree.delete"),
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
        // 트리 키는 부품 동작 이름 (누를 때 화면 플러그인이 등록한 동작을 부른다)
        assert!(matches!(default_key(WinName::TREE, &k(KeyCode::Left), true), KeyResult::Component("tree.collapse")));
        assert!(matches!(default_key(WinName::TREE, &k(KeyCode::Right), true), KeyResult::Component("tree.expand")));
        assert!(matches!(default_key(WinName::TREE, &k(KeyCode::PageDown), true), KeyResult::Component("tree.half_down")));
        let shift_h = KeyEvent::new(KeyCode::Char('H'), KeyModifiers::SHIFT);
        assert!(matches!(default_key(WinName::TREE, &shift_h, true), KeyResult::Component("tree.scope")));
        let ctrl_t = KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL);
        assert!(matches!(default_key(WinName::INPUT, &ctrl_t, true), KeyResult::Component("tree.toggle")));
        // 표의 부품 동작 이름표는 내장 키맵의 것 (키맵 목록)
        assert!(BUILTIN.iter().all(|(_, _, b)| !b.label().contains('.')), "부품 동작마다 이름표가 있다");
        assert!(matches!(default_key(WinName::TREE, &k(KeyCode::Left), false), KeyResult::None), "플러그인이 내장 키를 끄면 없다");
    }

    #[test]
    fn builtin_start_keys_match_the_table() {
        // 시작 화면 키 (porchr#79): default_key와 BUILTIN 표가 같다
        let rows: Vec<(&str, Bind)> = BUILTIN.iter().filter(|(p, _, _)| *p == Place::Win(WinName::START)).map(|(_, k, b)| (*k, *b)).collect();
        assert_eq!(rows.iter().map(|(k, _)| *k).collect::<String>(), "fcsrn/eq", "메뉴 차례");
        for (key, b) in rows {
            let c = key.chars().next().unwrap();
            let got = match default_key(WinName::START, &KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), true) {
                KeyResult::Action(a) => Some(Bind::Act(a)),
                KeyResult::Component(n) => Some(Bind::Component(n)),
                _ => None,
            };
            assert_eq!(got, Some(b), "{key}");
        }
        assert!(matches!(default_key(WinName::START, &KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE), false), KeyResult::None));
        assert!(matches!(default_key(WinName::START, &KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE), true), KeyResult::None), "다른 글자는 아무것도");
        assert!(screen_action("session.recent"));
    }
}
