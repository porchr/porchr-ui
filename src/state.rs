//! 화면과 상관없는 UI 상태. 키를 받으면 상태를 바꾸고, 코어에 보낼 일(Effect)이 있으면 돌려준다.
//! 코어 호출은 app.rs가 한다. 그래서 이 파일은 코어 없이 시험할 수 있다.

use crate::ask::{AskState, Outcome, SETTLE};
use crate::body::Body;
use crate::edit::{Cmd, Motion, Operator, Register, TextObj, VisualKind};
use crate::input::TextInput;
use crate::keymap::{default_key, Action, WinName, KeyResult};
use crate::model::{Ask, Item, Transcript};
use crate::overlay::{Confirm, ConfirmOutcome, ListKind, ListRow, ListView, WhichKey};
use crate::sessions::{Picker, PickerOutcome, Sessions};
use crate::tree::{Tree, TreeOut};
use porchr_proto::{ElicitationAction, ElicitationValue, PermissionOptionKind, RawEvent};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

/// 알림 창에 떠 있는 시간
pub const NOTICE_TTL: Duration = Duration::from_secs(5);
/// 오류 알림은 더 오래 보인다 (읽기 전에 사라지지 않게)
pub const ERROR_TTL: Duration = Duration::from_secs(8);

/// 알림 수준 (로드맵 8b I7, nvim `vim.log.levels`·snacks.notifier와 같은 갈래). `Debug`는 알림 창에 뜨지 않고
/// 지난 알림(`notify.history`)에만 남는다: 화면에서 이미 보이는 일(세션을 바꿨다, 플러그인을 읽었다)을 적어 둔다
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    /// 플러그인 `porchr.notify(msg, level)`의 이름
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "debug" => Some(Self::Debug),
            "info" => Some(Self::Info),
            "warn" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }

    /// 알림 창에 보이는 시간 (Debug는 뜨지 않는다)
    pub fn ttl(self) -> Duration {
        match self {
            Self::Error => ERROR_TTL,
            _ => NOTICE_TTL,
        }
    }
}

/// 수준 이름 (지난 알림 목록, 알림 창 제목)
pub fn level_name(l: Level) -> std::borrow::Cow<'static, str> {
    match l {
        Level::Debug => t!("notify.level_debug"),
        Level::Info => t!("notify.level_info"),
        Level::Warn => t!("notify.level_warn"),
        Level::Error => t!("notify.level_error"),
    }
}

/// 지난 알림 하나
#[derive(Debug, Clone)]
pub struct Notice {
    pub level: Level,
    pub msg: String,
    pub at: Instant,
}
/// 지난 알림을 몇 개까지 기억하나
const HISTORY_MAX: usize = 200;

/// 커서 모양 (플러그인 모드가 정한다: insert는 막대, normal은 블록)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorShape {
    #[default]
    Default,
    Bar,
    Block,
    Underline,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// 플러그인 콜백을 부른다 (`porchr.action(name, args, fn)`: 그 동작의 일이 다 돈 뒤, `porchr.fetch`: 코어의 답). 로드맵 UP-2b
    PluginCallback { id: u64, ok: bool, value: Option<serde_json::Value> },
    /// 플러그인이 코어에 묻는 읽기 (`porchr.fetch`, 이름은 엔진이 정한다). 답은 `PluginCallback`으로
    Fetch { name: String, args: serde_json::Value, id: u64 },
    Prompt(String),
    /// 구독 사용량을 코어에서 다시 읽는다 (`usage.get`, 로드맵 U-c)
    LoadUsage,
    /// 주소·경로를 여는 프로그램으로 연다 (`gx`, macOS `open`, 그 밖은 `xdg-open`)
    Open(String),
    /// 권한 요청에 답한다 (고른 답, 거절이면 에이전트에게 보여 줄 말)
    RespondPermission { request_id: String, option_id: String, message: Option<String> },
    /// 에이전트의 질문에 답한다
    RespondQuestion { request_id: String, action: ElicitationAction, content: BTreeMap<String, ElicitationValue> },
    Cancel,
    /// 새 세션을 만들고 그리로 간다. 폴더가 없으면 지금 세션의 폴더
    NewSession(Option<String>),
    /// 이 main 아래에 sub 세션을 만들고 그리로 간다 (로드맵 P4-1, ADR-0018). 권한 모드는 코어가 부모 것으로 정한다
    NewSubSession { parent: String, cwd: String },
    /// 다른 세션으로 바꾼다 (고르기 창, 답 대기 세션으로 이동)
    SwitchSession(String),
    /// 세션들을 지운다 (`session.delete`). 지금 세션이 들어 있으면 다른 세션으로 간다. main이면 그 sub도 같이
    DeleteSessions(Vec<String>),
    /// 세션들을 지우되 main의 sub는 남겨 main으로 올린다 (`children: orphan`, 로드맵 P4-1)
    DeleteSessionsKeepSubs(Vec<String>),
    /// 트리 차례 (로드맵 U-a): 세션 둘·폴더 둘의 자리를 맞바꾼다 (`session.reorder`·`folder.reorder`)
    ReorderSession { session_id: String, with: String },
    ReorderFolder { cwd: String, with: String },
    /// 세션 이름을 바꾼다 (`session.rename`, 로드맵 U-a). None이면 자동 이름으로
    RenameSession { session_id: String, title: Option<String> },
    /// 지금 보던 세션이 (다른 곳에서) 지워졌다: 바로 전 세션 → 가장 최근 세션 → 새 세션으로 간다
    LeaveRemoved,
    /// 코어가 없으면 띄우고 다시 붙는다
    Reconnect,
    /// porchr-ui 가장자리에서 더 가면 tmux 패인으로 (`tmux select-pane -L/-D/-U/-R`, ADR-0017)
    TmuxPane(char),
    /// 시스템 클립보드에 넣는다 (y d c x, `porchr.opt.clipboard = "unnamedplus"`일 때. app.rs가 pbcopy나 OSC 52로)
    Copy(String),
    /// 입력창 글을 `$EDITOR`로 편집한다 (묶음 D-3). main.rs가 화면을 넘겨주고, 끝나면 `set_input_from_editor`
    OpenEditor,
    /// 파일을 `$EDITOR`로 연다 (흐름의 보고 파일, 로드맵 P4-3b). 에디터가 0으로 끝나면 `then`을 한다 (흐름의 문: 고쳐서 승인)
    EditFile { path: String, then: Option<Box<Effect>> },
    /// 맥락 보드 (단계 5-2): 코어 `board.add` (UI에서 블록을 더하면 그 블록의 첫 이벤트 seq)
    BoardAdd { kind: porchr_proto::BoardKind, text: String, detail: Option<String>, seq: Option<u64> },
    /// `board.update`: 준 것만 바꾼다 (detail의 빈 글은 자세히 지우기)
    BoardUpdate { id: String, kind: Option<porchr_proto::BoardKind>, text: Option<String>, detail: Option<String>, done: Option<bool> },
    /// `board.remove` (확인 창에서 예)
    BoardRemove(String),
    /// 이 세션의 칸 (ADR-0021): `board.section_add`, `board.section_update`(준 것만, desc의 빈 글은 설명 지우기), `board.section_remove`
    BoardSectionAdd { name: String, desc: Option<String> },
    BoardSectionUpdate { name: String, new_name: Option<String>, desc: Option<String> },
    BoardSectionRemove(String),
    /// 세션 찾기 창이 코어에 묻는다 (`search.query`). 답은 `search_all.receive`로
    SearchQuery(crate::search_all::Request),
    /// 처음 실행 창을 연다: 코어 `setup.get`을 읽고 `setup.show` (7-1a, ADR-0024)
    SetupOpen,
    /// 처음 실행 창의 답을 남긴다 (`setup.set`): (에이전트, manual|auto|bypass)
    SetupSet(String, String),
    /// 보던 세션에서 `/clear`로 새 세션이 열렸다: 그리로 옮겨 간다. 쓰던 글도 같이 (ADR-0033)
    FollowCleared(String),
    /// 보던 세션(흐름의 단계)이 다음 단계로 넘어갔다: 다음 단계 세션으로 옮겨 간다. 쓰던 글은 앞 단계 세션에 남는다 (ADR-0036 결정 7, 로드맵 P4-3b)
    FollowFlow(Box<porchr_proto::FlowHandoff>),
    /// 흐름을 직접 넘긴다 (`flow.handoff`, 로드맵 P4-3b). 입력창의 글이 보고였으면 넘긴 뒤 입력창을 비운다
    FlowHandoff { report: String, from_input: bool },
    /// `@경로` 파일 후보를 코어에 묻는다 (`session.file_suggestions`, 로드맵 U-b). 답은 뒤에서 와서 `file_suggestions_received`로
    FileSuggestions(String),
    /// 권한 모드를 다음 것으로 (`session.permission_mode.set`, Shift+Tab, 로드맵 U-b). 답은 뒤에서 온다
    PermissionModeNext,
    /// 이어받기 창의 목록을 코어에 묻는다 (`agent_session.list`, 뒤에서. 답은 `adopt_loaded`): 에이전트 이름
    LoadAgentSessions(String),
    /// 에이전트 세션을 이어받는다 (`session.adopt`, 뒤에서: 앞 대화를 받을 때까지 30초까지 걸린다). `key`는 id나 이름, `label`은 보이는 이름,
    /// `fork`면 원래 세션은 그대로 두고 fork해서, `cwd`는 기록을 읽지 못했을 때 그 세션의 시작 폴더로 줄 폴더
    Adopt { agent: String, key: String, label: String, fork: bool, cwd: Option<String> },
    /// 세션을 fork하고 새 세션으로 간다 (`session.fork`, 로드맵 U-d2, ADR-0038 결정 5). `then_prompt`: 그 글을 새 세션에 보낸다
    /// (이어 가기가 막혀 충돌 창에서 fork를 골랐다: 보내려던 글. 앞 세션의 입력창은 비운다)
    ForkSession { session_id: String, then_prompt: Option<String> },
    /// 앞 세션(`/clear` 앞)의 보드를 읽어 가져오기 창을 연다 (`board.get`)
    BoardCopyOpen(String),
    /// 그 세션 보드의 항목들을 이 세션 보드에 복사한다 (`board.copy`)
    BoardCopy { from: String, ids: Vec<String> },
    Quit,
}

/// 연산자가 다룰 곳 (연산자 뒤에 누른 키)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpTarget {
    Motion(Motion),
    TextObj(TextObj),
    /// 연산자를 두 번 (`dd` `cc` `yy`): 지금 줄부터 count줄
    Lines,
    /// 연산자 뒤 `v`(false)·`V`(true) + 이동 (`dvj`, 로드맵 T-2b)
    Forced(Motion, bool),
    /// 연산자 뒤 `Ctrl+v` + 이동: 지금 자리와 간 자리를 모서리로 한 블록 (`d<C-v>2j`, 로드맵 T-2c)
    Block(Motion),
}

/// 코어와 프로토콜 버전이 맞지 않을 때 (ADR-0012). 알리고 계속 돈다
#[derive(Debug, Clone, PartialEq)]
pub struct CompatWarning {
    /// 머리줄에 늘 보이는 짧은 표시
    pub tag: String,
    /// 붙을 때 알림으로 보여 주는 긴 말 (무엇을 올려야 하나)
    pub message: String,
}

pub struct UiState {
    pub session_id: String,
    pub cwd: String,
    /// porchr가 넘긴 권한 모드 (없으면 settings.json). 실제 모드는 transcript.status에 온다
    pub requested_mode: Option<String>,
    pub transcript: Transcript,
    pub input: TextInput,
    pub focus: WinName,
    /// 대화 창에서 고른 블록. 플러그인의 글자 커서 모드(normal·visual)에서는 본문 커서가 있는 블록이다
    pub selected: usize,
    /// 본문(대화 창) 읽기 전용 버퍼 (묶음 D-2, body.rs). 그릴 때마다 view가 다시 만든다
    pub body: Body,
    pub notice: Option<(String, Instant)>,
    pub connected: bool,
    pub compat: Option<CompatWarning>,
    /// 에이전트마다 가장 최근 구독 사용량 (로드맵 U-c, `usage.get`·`usage.changed`). 세션과 상관없다
    pub usage: crate::usage::Usage,
    /// 폴더 → git 브랜치 (로드맵 U-c 머리줄, git.rs). 읽었는데 저장소가 아니면 None. app.rs가 뒤에서 읽어 채운다
    pub git_branch: std::collections::HashMap<String, Option<String>>,
    /// 도는 코어와 깐 porchr의 버전이 다르다 (ADR-0029: 업그레이드는 도는 코어를 건드리지 않는다). 에이전트 줄에 늘 보인다
    pub core_gap: Option<porchr_client::VersionGap>,
    /// 답 창으로 옮기기 전의 영역. 답하고 나면 여기로 돌아간다
    prev_focus: WinName,
    /// 답 창 (맨 앞의 권한 요청·질문). 없으면 기다리는 것이 없다
    pub ask: Option<AskState>,
    /// 맨 앞 요청이 흐름의 문이면 그 보고 파일의 지금 글 (경로, 글). 승인하기 전에 고치면 그 글이 넘어가서 답 창이 보여 준다 (로드맵 P4-3b 검토 R2).
    /// 문이 뜰 때, 0.5초마다(tick), `$EDITOR`에서 돌아올 때 다시 읽는다
    pub gate_file: Option<(String, String)>,
    /// 답 창이 뜬 뒤 확정을 받지 않는 시간 (시험은 0)
    pub ask_settle: Duration,
    /// 모든 세션 (고르기 창, 곁 창, 다른 세션의 답 대기)
    pub sessions: Sessions,
    /// 세션 고르기 창 (열려 있으면 모든 키를 먼저 받는다)
    pub picker: Option<Picker>,
    /// 세션 트리 (왼쪽, tree.rs). 화면이 좁으면 떠 있는 창으로 뜬다
    pub tree: Tree,
    /// 트리에서 오른쪽(Ctrl+l)으로 나갈 때 돌아갈 창 (트리에 들어오기 전 창)
    tree_return: WinName,
    /// 맥락 보드 (단계 5-2, board.rs·board_state.rs): 코어가 보낸 보드 (아직 못 읽었으면 None), 읽지 못한 까닭
    pub board: Option<porchr_proto::Board>,
    pub board_err: Option<String>,
    /// 보드 창 (오른쪽, 좁으면 떠 있는 창). 세션을 바꿔도 열림·폭·접은 칸은 그대로 간다
    pub board_pane: crate::board::BoardPane,
    /// 보드에서 왼쪽(Ctrl+h)으로 나갈 때 돌아갈 창
    pub(crate) board_return: WinName,
    /// 보드 더하기·고치기 창 (열려 있으면 모든 키를 먼저 받는다)
    pub board_edit: Option<crate::board::BoardEdit>,
    /// 세션 이름 바꾸기 창 (로드맵 U-a, session_edit.rs)
    pub rename: Option<crate::session_edit::RenameEdit>,
    /// 코어의 세션 폴더들이 있는 곳 (세션 정보 창이 보인다). app이 정한다
    pub sessions_dir: Option<std::path::PathBuf>,
    /// 보드의 미리 보기(`board.preview`): 대화 창이 보여 줄 블록 (막대). 보드를 나가도(입력창으로 가도) 남는다.
    /// 대화 창에 들어가면(커서가 그 블록으로) 또는 보내면 지운다
    pub peek: Option<usize>,
    /// 대화 창에 있지 않을 때 맨 아래를 따라가나. 대화 창(또는 미리 보기)이 맨 아래가 아닌 곳을 보고 있었으면 false:
    /// 입력창으로 가도 그 자리를 지킨다 (nvim 창처럼, 사용자 요청 2026-11-05). 보내면 다시 따라간다
    pub body_follow: bool,
    /// 확인 창 (열려 있으면 모든 키를 먼저 받는다)
    pub confirm: Option<Confirm>,
    /// 창 저장소: 창마다 마지막으로 푼 자리와 보이는 곳 (로드맵 UP-2a1, wins.rs). 세션을 바꿔도 남는다
    pub wins: crate::wins::Wins,
    /// Lua 패널의 버퍼·창 저장소 (플러그인 API 3, panel.rs). 플러그인 호스트가 가진 것을 가리킨다 (`PluginHost::start`), 플러그인이 없으면 빈 것
    pub panels: std::rc::Rc<std::cell::RefCell<crate::panel::Panels>>,
    /// 대화 창 링크의 OSC 8 (로드맵 U-h): 켰으면 view가 그린 프레임의 링크 칸을 여기 적고 백엔드가 읽는다 (hyperlink.rs)
    pub hyperlinks: Option<crate::hyperlink::Shared>,
    /// 마지막 그림의 Lua 창 화면 줄 (마우스 누르기로 줄·조각을 찾는다, 로드맵 UP-2b)
    pub click_rows: Vec<crate::panel::ClickRow>,
    /// 마지막 그림의 창 자리 (그린 차례: 뒤가 위. 마우스가 누른 창을 찾는다)
    pub mouse_wins: Vec<(WinName, ratatui::layout::Rect)>,
    /// 마지막 그림에서 창 위에 뜬 것(which-key·알림): 마우스가 그 밑의 창을 누르지 않는다
    pub mouse_block: Vec<ratatui::layout::Rect>,
    /// 화면에 보이는 도는 글(`anim`)의 다음 칸 때 (그때 깨어나 다시 그린다)
    pub anim_due: Option<Instant>,
    /// 대화 창을 그릴 때 남긴 링크 칸과 그때의 칸 (그 뒤 떠 있는 창이 덮은 칸은 빼고 적는다, view.rs)
    pub link_cells: Vec<((u16, u16), std::sync::Arc<crate::hyperlink::LinkKey>, ratatui::buffer::Cell)>,
    /// 그린 Markdown (블록 위치 → 글 길이, 폭, 줄). 글이 길어지거나 폭이 바뀌면 다시 그린다 (view.rs)
    pub md_cache: std::collections::HashMap<usize, (usize, usize, Vec<crate::wrap::ScreenRow>)>,
    /// `md_cache`를 그린 때의 테마·이름표 판 (`theme::generation`, 바뀌면 비운다)
    pub theme_gen: u64,
    /// 플러그인이 채운다: 모드 이름, 커서 모양, 바닥 줄 안내
    pub mode_label: Option<String>,
    pub cursor_shape: CursorShape,
    pub hints: Option<Vec<String>>,
    /// 플러그인의 에이전트 줄 (`porchr.agentline`): None이면 porchr-ui 기본 모양, Some(None)이면 숨김
    pub agentline: Option<Option<String>>,
    /// 입력창을 켜 두었나 (`[ui] input`, `--input`, `input.toggle`). 답 창이 뜨면 켜 두었어도 숨는다 (`input_visible`)
    pub input_shown: bool,
    /// 바닥 안내 줄을 그리나 (플러그인이 `porchr.opt.hintline = false`로 끈다. 내장 키맵일 때는 늘 그린다)
    pub footer: bool,
    /// 대화 창 맨 위 빈 줄 수 (플러그인 `porchr.opt.transcript_padding_top`, 0~3, 기본 1). 트리·보드는 그대로 위 끝까지
    pub transcript_pad_top: u16,
    /// 끝난 도구 블록을 숨기나 (`transcript.toggle_tools`, porchr#9). 그 porchr-ui 전체: 세션을 바꿔도 그대로다.
    /// 플러그인 `porchr.opt.hide_tools = true`면 켠 채로 시작한다
    pub hide_tools: bool,
    /// 지난 알림 (오래된 것부터). 알림 창은 이 중 Debug가 아니고 보이는 시간(`Level::ttl`) 안의 것을 보여 준다
    pub history: Vec<Notice>,
    /// 목록 창 (키맵 목록, 지난 알림). 열려 있으면 모든 키를 먼저 받는다
    pub list: Option<ListView>,
    /// which-key 창 (플러그인이 채운다)
    pub which_key: Option<WhichKey>,
    /// 안내 문구에 보여 줄 동작의 키 ("Ctrl+X", "Space ac"). 내장 키맵이면 내장 키, 플러그인이면 플러그인이 묶은 키
    pub key_names: HashMap<Action, String>,
    /// leader 키의 이름 ("Space", ","): 키맵 목록 제목에 (키 이름은 `<leader>ap`로 쓴다). 플러그인이 정한다
    pub leader_name: Option<String>,
    /// 키맵 목록 창의 줄 (모드, 키, 설명)
    pub keymap_rows: Vec<ListRow>,
    /// 바로 전에 보던 세션 (`session.other`)
    pub prev_session: Option<String>,
    /// `tasks.jump`가 다음에 갈 백그라운드 작업 (목록 안 차례, 로드맵 8b3)
    pub tasks_jump: usize,
    /// 이름 없는 레지스터 (y d c x가 넣고 p가 꺼낸다)
    pub register: Register,
    /// vim 되풀이·글자 찾기·숫자 붙은 INSERT (로드맵 T-2, vimops.rs)
    pub vim: crate::vimops::VimState,
    /// y d c x를 시스템 클립보드에도 넣고, p는 시스템 클립보드에서 꺼낸다 (`porchr.opt.clipboard = "unnamedplus"`, LazyVim과 같다)
    pub clipboard: bool,
    /// 시스템 클립보드 읽기 (app.rs가 채운다. 시험에는 없다)
    pub clip_read: Option<fn() -> Option<String>>,
    /// 지금 모드가 글을 받지 않는다 (normal·visual): 입력창 커서를 줄 끝 너머에 두지 않는다
    pub vi_normal: bool,
    /// 편집 동작이 INSERT로 가자고 했다 (a, o, cc 등). 플러그인 호스트가 보고 모드를 바꾼다
    pub enter_insert: bool,
    /// 누르는 중인 키 (vim showcmd: 연산자, 숫자 접두). 입력창 제목에 보인다
    pub showcmd: Option<String>,
    /// 입력창 글의 화면 줄 수 (view가 적는다. 보이는 줄 수·맨 위 줄은 창의 보이는 곳 `wins.view(input)`)
    /// `Ctrl+d` `Ctrl+u`가 옮기는 줄 수 (숫자를 주면 그 뒤에도 남는다, vim `scroll`). None이면 반 화면
    pub scroll_amount: Option<usize>,
    /// `R`: 편집 동작 뒤 INSERT 대신 바꿔 쓰기 모드로 (enter_insert와 같이 켠다)
    pub enter_replace: bool,
    /// 입력창 글의 화면 줄 수 (view가 적는다)
    pub input_total: usize,
    /// 찾기 (묶음 D-3, search.rs·jump.rs): 옵션 (`porchr.opt.ignorecase` 등)
    pub search_opts: crate::search::Opts,
    /// 마지막으로 찾은 것 (`n` `N`). 세션을 바꿔도 남는다 (vim처럼 하나)
    pub last_search: Option<crate::search::LastSearch>,
    /// 찾은 곳을 칠하나 (찾으면 켜지고 `search.clear`로 끈다)
    pub hl_on: bool,
    /// 마지막 찾기 결과 (머리줄 오른쪽 `[3/12]`)
    pub found: Option<crate::search::Found>,
    /// 찾기 줄 (머리줄 자리). 열려 있으면 모든 키를 먼저 받는다
    pub cmdline: Option<crate::search::Cmdline>,
    /// 지난 찾기 (찾기 줄의 ↑↓)
    pub search_history: Vec<String>,
    /// 대화 창 마크 (a~z, 뛰기 전 자리)
    pub marks: crate::jump::Marks,
    /// 입력창 마크·뛰기 목록·바꾼 곳 목록 (로드맵 T-2b, inmarks.rs)
    pub input_marks: crate::inmarks::InputMarks,
    /// 다른 세션의 마크 (세션을 바꿨다가 돌아오면 되살린다)
    pub other_marks: HashMap<String, crate::jump::Marks>,
    /// 다른 세션에서 쓰던 글 (입력창 글·커서·실행 취소와 입력창 마크). 세션을 바꿨다가 돌아오면 되살린다.
    /// porchr-ui를 닫을 때까지만 (점검 A 2026-11-09: 세션을 바꾸면 쓰던 글이 사라졌다)
    pub other_inputs: HashMap<String, (TextInput, crate::inmarks::InputMarks)>,
    /// 쓸 수 있는 테마 (묶음 E, theme.rs). 지금 테마는 `theme::current()`
    pub themes: std::sync::Arc<crate::theme::Catalog>,
    /// 자동완성 메뉴 (단계 4 F5, complete.rs). 열려 있으면 `win = "completion"` 키맵을 먼저 찾는다
    pub completion: Option<crate::complete::Menu>,
    /// 자동완성 옵션 (`porchr.opt.completion`)
    pub completion_opts: crate::complete::Opts,
    /// 자동완성이 마지막으로 본 입력 (글, 커서). 다르면 사용자가 고친 것이다
    pub compl_seen: (String, usize),
    /// 본문·보낸 글의 낱말 (세션 글이 바뀔 때만 다시 만든다)
    pub compl_index: Option<crate::complete::WordIndex>,
    /// 흐린 낱말 (첫 후보의 남은 글자, Tab으로 받는다)
    pub compl_ghost: Option<crate::complete::WordGhost>,
    /// `@경로`: 코어에 물을 파일 후보와 마지막 답 (complete.rs, 로드맵 U-b)
    pub file_ask: Option<crate::complete::FileAsk>,
    pub file_answer: Option<crate::complete::FileAnswer>,
    /// 파일 후보의 기준 폴더를 제목에 보일 모양을 (기준 폴더, 세션 폴더)마다 한 번만 푼다: 글자를 칠 때마다 다시 거르므로
    pub file_dir_memo: Option<((String, String), Option<String>)>,
    pub file_answer_at: Option<std::time::Instant>,
    /// 물었고 답을 기다리는 글 (그 글의 답만 받는다), 이 코어가 후보를 주지 않는다
    pub file_wanted: Option<String>,
    pub file_unsupported: bool,
    /// 세션 찾기 창 (단계 6-2, search_all.rs). 열려 있으면 모든 키를 먼저 받는다. 닫아도 말·결과는 남는다
    pub search_all: crate::search_all::SearchAll,
    /// 처음 실행 창 (7-1a, setup.rs). 열려 있으면 모든 키를 먼저 받는다 (세션을 바꿔도 남는다)
    pub setup: crate::setup::SetupWin,
    /// 폴더 골라 새 세션 창 (로드맵 5b T8, folder_pick.rs). 열려 있으면 모든 키를 먼저 받는다
    pub folder_pick: Option<crate::folder_pick::FolderPick>,
    /// 에이전트 세션 이어받기 창 (로드맵 U-d2, adopt.rs). 열려 있으면 모든 키를 먼저 받는다 (충돌 창이 그 위에 뜬다)
    pub adopt: Option<crate::adopt::AdoptPick>,
    /// 세션 찾기 창에서 고른 곳 (그 세션의 그 seq가 오면 간다). 다른 세션이면 그 세션으로 바꾼 뒤에 (`--seq`도)
    pub pending_hit: Option<porchr_proto::rpc::SearchHit>,
    /// 고른 곳으로 가기 전에 이 seq까지 받는다 (구독한 때의 마지막 seq: 그 메시지의 뒷조각까지 온 뒤에 찾는다)
    pub pending_wait: u64,
    /// 구독한 때의 마지막 seq. 여기까지는 지난 이벤트를 다시 받는 중이다 (`porchr.on_ui`는 그동안 부르지 않는다, 로드맵 T-3b)
    pub replay_seq: u64,
}

impl UiState {
    pub fn new(session_id: String, cwd: String, requested_mode: Option<String>) -> Self {
        Self {
            tree: Tree::new(session_id.clone()),
            session_id,
            cwd,
            requested_mode,
            transcript: Transcript::default(),
            input: TextInput::default(),
            focus: WinName::INPUT,
            selected: 0,
            body: Body::default(),
            notice: None,
            connected: true,
            compat: None,
            usage: Default::default(),
            git_branch: Default::default(),
            core_gap: None,
            prev_focus: WinName::INPUT,
            ask: None,
            gate_file: None,
            ask_settle: SETTLE,
            md_cache: Default::default(),
            click_rows: vec![],
            mouse_wins: vec![],
            mouse_block: vec![],
            anim_due: None,
            theme_gen: crate::theme::generation(),
            sessions: Sessions::default(),
            picker: None,
            tree_return: WinName::INPUT,
            board: None,
            board_err: None,
            board_pane: Default::default(),
            board_return: WinName::INPUT,
            board_edit: None,
            rename: None,
            sessions_dir: None,
            peek: None,
            body_follow: true,
            confirm: None,
            wins: Default::default(),
            panels: Default::default(),
            hyperlinks: None,
            link_cells: vec![],
            mode_label: None,
            cursor_shape: CursorShape::Default,
            hints: None,
            agentline: None,
            input_shown: true,
            footer: true,
            transcript_pad_top: crate::plugin::DEFAULT_TRANSCRIPT_PAD_TOP,
            hide_tools: false,
            history: vec![],
            list: None,
            which_key: None,
            key_names: crate::keymap::builtin_key_names().into_iter().collect(),
            leader_name: None,
            keymap_rows: crate::keymap::BUILTIN.iter().map(|(place, key, a)| ListRow::new([place.label(), (*key).into(), a.label()])).collect(),
            prev_session: None,
            tasks_jump: 0,
            register: Register::default(),
            vim: Default::default(),
            clipboard: false,
            clip_read: None,
            vi_normal: false,
            enter_insert: false,
            showcmd: None,
            scroll_amount: None,
            enter_replace: false,
            input_total: 1,
            search_opts: crate::search::Opts::default(),
            last_search: None,
            hl_on: false,
            found: None,
            cmdline: None,
            search_history: vec![],
            marks: Default::default(),
            input_marks: Default::default(),
            other_marks: HashMap::new(),
            other_inputs: HashMap::new(),
            themes: std::sync::Arc::new(crate::theme::Catalog::initial()),
            completion: None,
            completion_opts: Default::default(),
            compl_seen: Default::default(),
            compl_index: None,
            compl_ghost: None,
            file_ask: None,
            file_answer: None,
            file_dir_memo: None,
            file_answer_at: None,
            file_wanted: None,
            file_unsupported: false,
            search_all: Default::default(),
            setup: Default::default(),
            folder_pick: None,
            adopt: None,
            pending_hit: None,
            pending_wait: 0,
            replay_seq: 0,
        }
    }

    /// 터미널 커서 모양: 찾기 줄에 치는 동안은 막대 (nvim 명령줄과 같다)
    pub fn shown_cursor(&self) -> CursorShape {
        if self.cmdline.is_some() || self.board_edit.is_some() || self.rename.is_some() {
            CursorShape::Bar
        } else {
            self.cursor_shape
        }
    }

    /// `$EDITOR`로 고친 글을 입력창에 (실행 취소 한 번, 보내지 않는다). 입력창이 숨어 있으면 열고 입력창으로 간다
    pub fn set_input_from_editor(&mut self, text: String) {
        self.input_shown = true;
        self.visual_stop();
        if self.focus != WinName::INPUT {
            self.set_focus(WinName::INPUT);
        }
        self.input.replace_all(text, self.vi_normal);
    }

    /// 대화 창의 보이는 곳 (글 칸 폭·높이, 맨 위 줄, 창 저장소). 그린 적이 없으면 0
    pub fn body_view(&self) -> crate::wins::WinView {
        self.wins.view(WinName::TRANSCRIPT)
    }

    /// 입력창의 보이는 곳 (테두리 안 줄 수, 맨 위 줄)
    pub fn input_view(&self) -> crate::wins::WinView {
        self.wins.view(WinName::INPUT)
    }

    /// 마지막으로 그린 화면 폭. 아직 그리지 않았으면 아주 넓게 친다 (곁 창이 붙는다)
    pub fn screen_width(&self) -> u16 {
        if self.wins.screen.width == 0 { u16::MAX } else { self.wins.screen.width }
    }

    /// 입력창 맨 위 화면 줄을 정한다 (vim `scrolloff`): 커서 위·아래에 늘 몇 줄을 남기고, 끝에서는 빈 줄 없이 채운다.
    /// 커서가 그 안에 있으면 움직이지 않는다 (위로 갈 때와 아래로 갈 때가 같다)
    pub fn input_scroll(&mut self, crow: usize, rows: usize, total: usize) -> usize {
        let rows = rows.max(1);
        let so = crate::view::input_scrolloff(rows);
        let mut top = self.wins.view(WinName::INPUT).top;
        if crow < top + so {
            top = crow.saturating_sub(so);
        }
        if crow + so >= top + rows {
            top = crow + so + 1 - rows;
        }
        top = top.min(total.saturating_sub(rows));
        let v = self.wins.view_mut(WinName::INPUT);
        v.top = top;
        v.height = rows;
        self.input_total = total;
        top
    }

    /// 터미널 붙여넣기: 입력창에 (normal이면 커서 뒤에, 실행 취소 한 번)
    pub fn paste(&mut self, text: &str) {
        if self.vi_normal {
            self.input.paste_text_normal(text);
        } else {
            self.input.insert_str(text);
        }
    }

    /// 연산자 + 이동·텍스트 객체·줄 (플러그인 호스트가 연산자 대기 뒤에 부른다). 입력창에 있을 때만
    pub fn operate(&mut self, op: Operator, target: OpTarget, count: Option<usize>) -> Option<Effect> {
        // `.`는 H M L·찾기를 그때의 보이는 곳·찾은 곳으로 다시 푼다 (푼 자리를 기억하지 않는다)
        let orig = target;
        // `;` `,`는 마지막 글자 찾기로 (찾은 적이 없으면 아무것도 하지 않는다)
        let target = match target {
            OpTarget::Motion(m) => OpTarget::Motion(self.resolve_window(self.resolve_motion(m)?, count, true)),
            OpTarget::Forced(m, l) => OpTarget::Forced(self.resolve_window(self.resolve_motion(m)?, count, true), l),
            OpTarget::Block(m) => OpTarget::Block(self.resolve_window(self.resolve_motion(m)?, count, true)),
            t => t,
        };
        // dgn cgn: 찾은 곳 (`.`는 다음 찾은 곳에 되풀이한다: 기록하는 것은 텍스트 객체 그대로)
        if let OpTarget::TextObj(TextObj::Match { forward }) = target {
            if self.focus != WinName::INPUT {
                return None;
            }
            let (s, e) = self.match_range(forward, false)?;
            let (reg, insert) = self.input.op_span(op, s, e);
            self.enter_insert = insert;
            if op.changes() {
                self.record(crate::vimops::ChangeKind::Op(op, target), count, insert);
            }
            return self.yanked(reg);
        }
        // 본문은 읽기 전용: 복사(y)만
        if self.focus == WinName::TRANSCRIPT && op == Operator::Yank {
            let reg = match target {
                OpTarget::Motion(m) => self.body.yank_motion(m, count),
                OpTarget::TextObj(o) => self.body.yank_textobj(o, count),
                OpTarget::Lines => self.body.yank_lines(count),
                OpTarget::Forced(m, _) | OpTarget::Block(m) => self.body.yank_motion(m, count),
            };
            self.sync_selected();
            return self.yanked(reg);
        }
        if self.focus != WinName::INPUT {
            return None;
        }
        let (reg, insert) = match target {
            OpTarget::Motion(m) => self.input.op_motion(op, m, count),
            OpTarget::TextObj(o) => self.input.op_textobj(op, o, count),
            OpTarget::Lines => self.input.op_lines(op, count),
            OpTarget::Forced(m, l) => self.input.op_motion_forced(op, m, count, l),
            OpTarget::Block(m) => self.input.op_motion_block(op, m, count),
        };
        self.enter_insert = insert;
        // `.`가 다시 할 바꾸기 (지우기·바꾸기는 범위가 있었을 때만)
        if op.changes() && (reg.is_some() || insert || !matches!(op, Operator::Delete | Operator::Change)) {
            let rec = match orig {
                OpTarget::Motion(Motion::SearchNext | Motion::SearchPrev | Motion::WindowTop | Motion::WindowMiddle | Motion::WindowBottom)
                | OpTarget::Forced(Motion::SearchNext | Motion::SearchPrev | Motion::WindowTop | Motion::WindowMiddle | Motion::WindowBottom, _)
                | OpTarget::Block(Motion::SearchNext | Motion::SearchPrev | Motion::WindowTop | Motion::WindowMiddle | Motion::WindowBottom) => orig,
                _ => target,
            };
            self.record(crate::vimops::ChangeKind::Op(op, rec), count, insert);
        }
        self.yanked(reg)
    }

    /// 지금 창의 visual 고르기 (입력창이나 대화 창)
    pub fn visual(&self) -> Option<VisualKind> {
        match self.focus {
            WinName::TRANSCRIPT => self.body.visual(),
            _ => self.input.visual(),
        }
    }

    /// visual 고르기를 지금 창에서 시작한다 (이미 고르는 중이면 종류만 바꾼다: v ↔ V)
    pub fn visual_start(&mut self, kind: VisualKind) {
        match self.focus {
            WinName::TRANSCRIPT => self.body.visual_start(kind),
            _ => self.input.visual_start(kind),
        }
    }

    pub fn visual_stop(&mut self) {
        self.input.visual_stop();
        self.body.visual_stop();
    }

    /// 본문 글자 커서를 쓰는가: 대화 창에 있고 플러그인의 글을 받지 않는 모드(normal·visual)일 때.
    /// 내장 키맵(모드 없음)은 전처럼 블록 단위로만 움직인다 (ADR-0016)
    pub fn body_cursor(&self) -> bool {
        self.focus == WinName::TRANSCRIPT && self.vi_normal
    }

    /// 고른 블록을 본문 커서가 있는 블록으로 맞춘다
    pub fn sync_selected(&mut self) {
        if self.body_cursor() && !self.body.is_empty() {
            self.selected = self.body.item_of(self.body.cursor());
        }
    }

    /// 본문(대화 창) 읽기 전용 버퍼의 편집 동작: 이동·고르기·복사·반 화면만. 나머지(i a o p x d c u 등)는 아무것도 안 한다
    fn body_edit(&mut self, a: Action, count: Option<usize>) -> Option<Effect> {
        let mut effect = None;
        match a {
            // gg G는 뛰기 (뛰기 전 자리를 마크 '로)
            Action::Motion(m @ (Motion::FirstLine | Motion::LastLine)) => self.body_jump(|s| s.body.motion(m, count)),
            // H M L: 보이는 곳의 줄로 (뛰기)
            Action::Motion(m @ (Motion::WindowTop | Motion::WindowMiddle | Motion::WindowBottom)) => {
                let m = self.resolve_window(m, count, false);
                self.body_jump(|s| s.body.motion(m, count))
            }
            Action::Motion(m) => {
                if let Some(m) = self.resolve_motion(m) {
                    self.body.motion(m, count);
                }
            }
            Action::TextObj(o) if self.body.visual().is_some() => self.body.visual_textobj(o, count),
            Action::Op(Operator::Yank) if self.body.visual().is_some() => {
                let reg = self.body.yank_visual();
                effect = self.yanked(reg);
            }
            Action::Edit(Cmd::VisualSwap) => self.body.visual_swap(),
            Action::Edit(Cmd::VisualSwapCorner) => self.body.visual_swap_corner(),
            // zy: 블록이면 줄마다 뒤 공백 없이 (로드맵 T-2c)
            Action::Edit(Cmd::YankTrim) if self.body.visual().is_some() => {
                let reg = self.body.yank_visual_trim(true);
                effect = self.yanked(reg);
            }
            Action::Edit(c) if c.is_scroll() => {
                self.scroll_body(c, count);
            }
            _ => {}
        }
        self.sync_selected();
        effect
    }

    /// 본문 접기 (로드맵 T-2b, vim `zo` `zC` `zA` `zR` `zM` `zj` `zk` `[z` `]z` `zv`): 블록 하나가 접기 하나다.
    /// 도구 블록은 접힘 → 앞 30줄 → 전부 세 단계라 `zo`는 한 단계씩 (`zc`의 거꾸로), `zC`는 접힘까지, `zA`는 전부 ↔ 접힘.
    /// `zR` `zM`은 모든 블록. `zj` `zk`는 다음 접는 블록 처음·앞 접는 블록 끝, `[z` `]z`는 펼친 접는 블록의 처음·끝
    fn fold_action(&mut self, a: Action, count: Option<usize>) {
        let n = count.unwrap_or(1).max(1);
        let cur = self.selected;
        let cover = self.tool_cover();
        let items = &mut self.transcript.items;
        if cur >= items.len() {
            return;
        }
        let changed = match a {
            Action::BlockOpen => (0..n).fold(false, |c, _| items[cur].open_one() | c),
            Action::BlockCloseAll => items[cur].close_all(),
            Action::BlockToggleAll if items[cur].collapsed() => items[cur].open_full(),
            Action::BlockToggleAll => items[cur].close_all(),
            Action::BlockReveal => items[cur].collapsed() && items[cur].open_one(),
            Action::BlockOpenEvery | Action::BlockCloseEvery => {
                let mut c = false;
                for (i, it) in items.iter_mut().enumerate() {
                    let ch = if a == Action::BlockOpenEvery { it.open_full() } else { it.close_all() };
                    c |= ch && i == cur;
                }
                c
            }
            _ => false,
        };
        let open_here = items[cur].foldable() && !items[cur].collapsed();
        let target = match a {
            Action::BlockNextFold | Action::BlockPrevFold => {
                let mut i = cur;
                for _ in 0..n {
                    let fold_at = |j: &usize| items[*j].foldable() && cover[*j] != crate::model::Cover::Covered;
                    let found = if a == Action::BlockNextFold { (i + 1..items.len()).find(fold_at) } else { (0..i).rev().find(fold_at) };
                    match found {
                        Some(j) => i = j,
                        None => break,
                    }
                }
                (i != cur).then_some((i, a == Action::BlockPrevFold))
            }
            // [z ]z: 펼친 접는 블록 안에서만 (vim: 열린 접기 안)
            Action::BlockFoldStart | Action::BlockFoldEnd if open_here => Some((cur, a == Action::BlockFoldEnd)),
            _ => None,
        };
        if changed && self.body_cursor() {
            // 블록 글이 바뀌니 커서는 그 블록 처음으로 (za zO zc와 같다)
            self.body.goto_item(cur);
        }
        if let Some((i, end)) = target {
            if !self.body_cursor() {
                self.select(i as isize);
            } else {
                if end {
                    self.body.goto_item_end(i);
                } else {
                    self.body.goto_item(i);
                }
                self.selected = i;
            }
        }
    }

    /// 블록 원문 복사 (`block.yank`): 에이전트 글은 Markdown, 사용자 글은 보낸 글, 도구는 명령·결과 전체. 그 밖의 블록은 보이는 글
    fn block_yank(&mut self) -> Option<Effect> {
        let item = self.transcript.items.get(self.selected)?;
        // 숨긴 도구 블록의 자리 줄(porchr#9)이면 숨긴 블록들의 원문을 다 이어서
        let text = match self.tool_cover().get(self.selected) {
            Some(crate::model::Cover::Head(k)) => {
                let srcs: Vec<String> = self.transcript.items.iter().skip(self.selected).take(*k).filter_map(|it| crate::view::item_source(it, &self.cwd)).collect();
                Some(srcs.join("\n")).filter(|t| !t.is_empty())
            }
            _ => None,
        };
        let text = text.or_else(|| crate::view::item_source(item, &self.cwd)).or_else(|| self.body.item_range(self.selected).map(|(s, e)| self.body.text()[s..e].to_string()))?;
        let text = text.trim_end_matches('\n').to_string();
        let n = text.lines().count().max(1);
        self.body.flash_item(self.selected);
        self.notify(t!("state.block_yanked", n = n));
        self.yanked(Some(Register::lines(format!("{text}\n"))))
    }

    /// 지우거나 복사한 글을 레지스터에 (클립보드를 쓰면 클립보드에도)
    pub(crate) fn yanked(&mut self, reg: Option<Register>) -> Option<Effect> {
        let reg = reg?;
        let text = reg.text.clone();
        self.register = reg;
        self.clipboard.then_some(Effect::Copy(text))
    }

    /// `p`가 붙일 것: 시스템 클립보드가 마지막으로 넣은 것과 다르면 클립보드 (다른 앱에서 복사한 것), 아니면 레지스터
    pub(crate) fn paste_source(&self) -> Register {
        if self.clipboard {
            if let Some(t) = self.clip_read.and_then(|read| read()) {
                if !t.is_empty() && t != self.register.text {
                    return Register::from_clipboard(t);
                }
            }
        }
        self.register.clone()
    }

    /// 안내 문구에 보여 줄 키 (묶이지 않았으면 None)
    pub fn key_name(&self, a: Action) -> Option<&str> {
        self.key_names.get(&a).map(String::as_str)
    }

    /// 안내 문구 꼬리: " (Ctrl+X 멈추기)". 키가 묶이지 않았으면 빈 글
    pub fn hint(&self, a: Action, label: &str) -> String {
        self.key_name(a).map(|k| format!(" ({k} {label})")).unwrap_or_default()
    }

    /// 이벤트 하나를 반영한다. 새 이벤트면 true (이미 본 seq면 false)
    pub fn apply_event(&mut self, ev: &RawEvent) -> bool {
        let had_pending = !self.transcript.pending.is_empty();
        if !self.transcript.apply(ev) {
            return false;
        }
        let has_pending = !self.transcript.pending.is_empty();
        // 권한 요청·질문이 새로 오면, 입력창이 비어 있을 때만 답 창으로 옮긴다. 쓰던 글이 끊기지 않게.
        // 플러그인의 고르기 창(modal·글 받는 줄)에 있을 때도 옮기지 않는다: 거르려고 치던 숫자가 답이 되지 않게 (검토 R1, 에이전트 줄이 답 대기를 보인다)
        let typing_in_panel = self.panels.borrow().win(self.focus).is_some_and(|w| w.cfg.modal || w.prompt.is_some());
        if !had_pending && has_pending && self.input.is_empty() && self.focus != WinName::PERMISSION && !typing_in_panel {
            self.prev_focus = self.focus;
            self.focus = WinName::PERMISSION;
        }
        if !has_pending && self.focus == WinName::PERMISSION {
            self.focus = self.usable(self.prev_focus);
        }
        self.sync_ask();
        true
    }

    /// 맨 앞 요청이 바뀌었으면 답 창을 새로 만든다
    fn sync_ask(&mut self) {
        let first = self.transcript.pending.first();
        if first.map(Ask::request_id) == self.ask.as_ref().map(|a| a.request_id.as_str()) {
            return;
        }
        self.ask = first.map(|a| AskState::new(a, self.ask_settle));
        self.refresh_gate_file();
    }

    /// 고른 블록이 조율 도구 블록이고 가리키는 세션이 목록에 하나 있으면 그 세션 id (로드맵 P4-2b)
    fn tool_session_target(&self) -> Option<String> {
        let Some(Item::Tool(t)) = self.transcript.items.get(self.selected) else { return None };
        if t.status == porchr_proto::ToolCallStatus::Failed {
            return None;
        }
        match t.session_targets().as_slice() {
            [one] => crate::view::Cx::of(self).session(one).map(|i| i.session_id.clone()),
            _ => None,
        }
    }

    /// 세션을 바꿀 때: 새 세션의 상태로 시작하고, 세션과 상관없는 것(세션 목록, 곁 창, 버전 경고, 연결)은 그대로 가져간다
    pub fn for_session(&mut self, info: &porchr_proto::SessionInfo) -> UiState {
        let mut st = UiState::new(info.session_id.clone(), info.cwd.clone(), info.permission_mode.clone());
        st.transcript.status.state = Some(info.state);
        st.sessions = std::mem::take(&mut self.sessions);
        st.tree = std::mem::take(&mut self.tree);
        st.tree.cancel();
        st.tree.current = Some(info.session_id.clone());
        // 보드 창(열림·폭·접은 칸)은 그대로, 보드 내용은 새 세션 것을 코어에서 읽는다 (app.rs)
        st.board_pane = std::mem::take(&mut self.board_pane);
        // 창 저장소(자리·폭)는 그대로, 대화 창·입력창의 맨 위 줄은 새 세션의 글로 다시 (트리·보드는 세션과 상관없어 그대로)
        st.wins = std::mem::take(&mut self.wins);
        st.panels = self.panels.clone();
        st.wins.view_mut(WinName::TRANSCRIPT).top = 0;
        st.wins.view_mut(WinName::INPUT).top = 0;
        st.compat = self.compat.clone();
        st.usage = std::mem::take(&mut self.usage);
        st.git_branch = std::mem::take(&mut self.git_branch);
        st.core_gap = self.core_gap.clone();
        st.connected = self.connected;
        st.ask_settle = self.ask_settle;
        st.history = std::mem::take(&mut self.history);
        st.notice = self.notice.take();
        st.footer = self.footer;
        st.transcript_pad_top = self.transcript_pad_top;
        st.hide_tools = self.hide_tools;
        st.hyperlinks = self.hyperlinks.clone();
        st.key_names = std::mem::take(&mut self.key_names);
        st.keymap_rows = std::mem::take(&mut self.keymap_rows);
        st.input_shown = self.input_shown;
        if !st.input_shown {
            st.focus = WinName::TRANSCRIPT;
        }
        // 트리에서 ]b·지우기 등으로 바꿨으면 트리에 남는다 (Enter로 열면 tree.open이 먼저 대화 쪽으로 옮겨 둔다).
        // 커서는 그대로 둔다: 지운 뒤에는 지운 자리 가까이에 있어야 이어서 지우기 편하다
        if self.focus == WinName::TREE && st.tree.open {
            st.tree_return = st.focus;
            st.focus = WinName::TREE;
        }
        if self.focus == WinName::BOARD && st.board_pane.open {
            st.board_return = st.focus;
            st.focus = WinName::BOARD;
        }
        // 플러그인의 Lua 창에 있었으면 그 창에 남는다 (저장소는 세션을 바꿔도 같다, 검토 R4)
        if !self.focus.is_builtin() && st.panels.borrow().focus_ok(self.focus) {
            st.focus = self.focus;
        }
        st.prev_session = Some(self.session_id.clone()).filter(|old| *old != info.session_id).or_else(|| self.prev_session.take());
        // 찾기는 vim처럼 하나 (마지막으로 찾은 것, 지난 찾기, 칠하기). 마크는 세션마다
        st.search_opts = self.search_opts;
        st.last_search = self.last_search.take();
        st.search_history = std::mem::take(&mut self.search_history);
        st.hl_on = self.hl_on;
        // 세션 찾기 창의 말·결과도 하나 (세션을 바꿔도 남는다)
        st.search_all = std::mem::take(&mut self.search_all);
        st.setup = std::mem::take(&mut self.setup);
        // 그 세션으로 바꿀 때만 고른 곳을 가져간다. 본문 폭도 가져가서 그리기 전에도 커서를 옮긴다
        st.pending_hit = self.pending_hit.take().filter(|h| h.session_id == info.session_id);
        st.themes = self.themes.clone();
        st.completion_opts = self.completion_opts;
        let mut other = std::mem::take(&mut self.other_marks);
        other.insert(self.session_id.clone(), std::mem::take(&mut self.marks));
        st.marks = other.remove(&info.session_id).unwrap_or_default();
        st.other_marks = other;
        // 쓰던 글도 세션마다 (마크와 같다). 처음 가는 세션은 빈 입력창
        let mut inputs = std::mem::take(&mut self.other_inputs);
        inputs.insert(self.session_id.clone(), (std::mem::take(&mut self.input), std::mem::take(&mut self.input_marks)));
        if let Some((input, marks)) = inputs.remove(&info.session_id) {
            st.input = input;
            st.input_marks = marks;
            // 자동완성이 되살린 글을 "새로 친 글"로 보지 않게 (검토 R5: 커서만 옮겨도 슬래시 메뉴가 떴다)
            st.compl_seen = (st.input.text().to_string(), st.input.cursor());
        }
        st.other_inputs = inputs;
        // 레지스터와 시스템 클립보드는 세션과 상관없다 (nvim 레지스터도 버퍼마다가 아니다). 점검 A 2026-11-09:
        // 세션을 바꾸면 클립보드 읽기를 놓쳐 `p`가 그 세션에서 복사한 것만 붙였다
        st.register = std::mem::take(&mut self.register);
        st.clipboard = self.clipboard;
        st.clip_read = self.clip_read;
        st
    }

    /// 떠 있는 창(확인 창, 목록 창, 고르기 창, 세션 찾기 창)이 열려 있으면 먼저 받는 키 (모든 키)
    /// 옮기는 동안의 내장 떠 있는 창(모든 키를 먼저 받는 창)이 열려 있나: 그동안은 마우스를 받지 않는다
    pub fn overlay_open(&self) -> bool {
        self.setup.open
            || self.cmdline.is_some()
            || self.search_all.open
            || self.board_edit.is_some()
            || self.rename.is_some()
            || self.confirm.is_some()
            || self.list.is_some()
            || self.folder_pick.is_some()
            || self.adopt.is_some()
            || self.picker.is_some()
    }

    /// 마우스 휠: 대화 창·트리·보드 (Lua 창은 플러그인 호스트가). 대화 창은 본문 버퍼면 세 줄, 내장 키맵이면 블록 하나
    pub fn wheel(&mut self, win: WinName, down: bool) {
        match win {
            WinName::TRANSCRIPT if self.vi_normal => {
                let c = if down { crate::edit::Cmd::ScrollLineDown } else { crate::edit::Cmd::ScrollLineUp };
                self.scroll_body(c, Some(3));
            }
            WinName::TRANSCRIPT => {
                let _ = self.handle(if down { Action::BlockNext } else { Action::BlockPrev });
            }
            WinName::TREE => {
                let _ = self.handle_n(if down { Action::TreeDown } else { Action::TreeUp }, Some(3));
            }
            WinName::BOARD => {
                let _ = self.handle_n(if down { Action::BoardDown } else { Action::BoardUp }, Some(3));
            }
            _ => {}
        }
    }

    pub fn overlay_key(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        // 처음 실행 창이 맨 먼저 (켤 때 다른 것보다 먼저 뜬다)
        if self.setup.open {
            return Some(match self.setup.key(key) {
                crate::setup::KeyOut::Handled => vec![],
                crate::setup::KeyOut::Set(agent, choice) => vec![Effect::SetupSet(agent, choice)],
            });
        }
        if let Some(effects) = self.cmdline_key(key) {
            return Some(effects);
        }
        if self.search_all.open {
            let ids: Vec<String> = self.search_all.id_matches(&self.sessions, &self.cwd).iter().map(|i| i.session_id.clone()).collect();
            return Some(match self.search_all.key(key, Instant::now(), &ids) {
                crate::search_all::KeyOut::Handled => vec![],
                crate::search_all::KeyOut::Go(hit) => self.search_all_go(*hit),
                // 세션 id 줄 (로드맵 T10): 그 세션으로. 지금 세션이면 창만 닫는다 (고르기 창과 같다)
                crate::search_all::KeyOut::Session(id) => (id != self.session_id).then_some(Effect::SwitchSession(id)).into_iter().collect(),
            });
        }
        if let Some(effects) = self.board_edit_key(key) {
            return Some(effects);
        }
        if let Some(e) = self.rename.as_mut() {
            return Some(match e.key(key) {
                crate::session_edit::RenameOut::Handled => vec![],
                crate::session_edit::RenameOut::Close => {
                    self.rename = None;
                    vec![]
                }
                crate::session_edit::RenameOut::Submit(title) => {
                    let session_id = self.rename.take().map(|e| e.session_id).unwrap_or_default();
                    vec![Effect::RenameSession { session_id, title }]
                }
            });
        }
        if let Some(c) = &self.confirm {
            return Some(match c.key(key) {
                ConfirmOutcome::Yes => {
                    self.tree.cancel();
                    self.confirm.take().map(|c| c.yes).unwrap_or_default()
                }
                ConfirmOutcome::Alt => {
                    self.tree.cancel();
                    self.confirm.take().and_then(|c| c.alt).unwrap_or_default()
                }
                ConfirmOutcome::No => {
                    self.confirm = None;
                    vec![]
                }
                ConfirmOutcome::Wait => vec![],
            });
        }
        if let Some(l) = self.list.as_mut() {
            // 세션 정보: y 세션 id 복사, r 이름 바꾸기 (거르기 줄이 없는 창이라 두벌식 자모 ㅛ·ㄱ도: j k g q와 같다, porchr-ui#7)
            if let ListKind::SessionInfo { session_id } = &l.kind {
                let id = session_id.clone();
                let code = match key.code {
                    KeyCode::Char(c) => KeyCode::Char(crate::termkeys::qwerty_of(c).unwrap_or(c)),
                    other => other,
                };
                match code {
                    KeyCode::Char('y') if key.modifiers.is_empty() => {
                        self.list = None;
                        return Some(self.yank_session_id(&id).into_iter().collect());
                    }
                    KeyCode::Char('r') if key.modifiers.is_empty() => {
                        self.list = None;
                        self.open_rename(&id);
                        return Some(vec![]);
                    }
                    _ => {}
                }
            }
            // 앞 세션 보드에서 가져오기: Tab으로 커서 줄을 고르거나 풀고 다음 줄로
            if matches!(l.kind, ListKind::BoardCopy { .. }) && key.code == KeyCode::Tab && key.modifiers.is_empty() {
                crate::board_state::toggle_copy_mark(l);
                return Some(vec![]);
            }
            // 흐름 보기: Ctrl+G로 커서 줄 단계의 보고 파일을 $EDITOR로 (입력창의 Ctrl+G와 같은 키)
            if let ListKind::Flow { flow_id } = &l.kind {
                if key.code == KeyCode::Char('g') && key.modifiers == KeyModifiers::CONTROL {
                    let flow_id = flow_id.clone();
                    return Some(self.flow_view_edit(&flow_id).into_iter().collect());
                }
            }
            let out = l.key(key);
            let picked = l.cursor_row().and_then(|r| r.cells.get(1).cloned());
            let kind = l.kind.clone();
            match (out, kind) {
                (PickerOutcome::Handled, ListKind::Plain | ListKind::Usage) => {}
                (_, ListKind::Plain | ListKind::Usage) => self.list = None,
                // 테마 고르기: 커서를 옮기면 바로 입혀 본다 (거르는 글이 바뀌어 커서 줄이 바뀔 때도)
                (PickerOutcome::Handled, ListKind::Theme { .. }) => {
                    if let Some(n) = picked {
                        self.set_theme(&n);
                    }
                }
                (PickerOutcome::Close, ListKind::Theme { before }) => {
                    self.list = None;
                    self.set_theme(&before);
                }
                (PickerOutcome::Select(_), ListKind::Theme { before }) => {
                    self.list = None;
                    if let Some(n) = picked.filter(|n| *n != before) {
                        self.set_theme(&n);
                        self.notify(t!("state.theme_picked", name = n));
                    }
                }
                (PickerOutcome::Handled, ListKind::BoardCopy { .. }) => {}
                (PickerOutcome::Close, ListKind::BoardCopy { .. }) => self.list = None,
                (PickerOutcome::Select(_), ListKind::BoardCopy { from }) => {
                    let ids = self.list.take().map(|l| crate::board_state::copy_picked(&l)).unwrap_or_default();
                    if !ids.is_empty() {
                        return Some(vec![Effect::BoardCopy { from, ids }]);
                    }
                }
                (PickerOutcome::Handled, ListKind::SessionInfo { .. }) => {}
                (PickerOutcome::Close, ListKind::SessionInfo { .. }) => self.list = None,
                // 그 줄의 값 (값이 없는 줄은 복사하지 않는다, 검토 R6). 레지스터에만 들어가면 그렇게 알린다 (검토 R5)
                (PickerOutcome::Select(_), ListKind::SessionInfo { .. }) => {
                    let row = self.list.take().and_then(|l| l.cursor_row().map(|r| (r.cells.first().cloned().unwrap_or_default(), r.key.clone())));
                    match row {
                        Some((what, Some(text))) => {
                            if self.clipboard {
                                self.notify(t!("session_edit.copied", what = what, text = text));
                            } else {
                                self.notify(t!("session_edit.copied_register", what = what, text = text));
                            }
                            return Some(self.yanked(Some(Register::chars(text))).into_iter().collect());
                        }
                        Some((what, None)) => self.notify(t!("session_edit.nothing_to_copy", what = what)),
                        None => {}
                    }
                }
                (PickerOutcome::Handled, ListKind::Flow { .. }) => {}
                (PickerOutcome::Close, ListKind::Flow { .. }) => self.list = None,
                (PickerOutcome::Select(_), ListKind::Flow { .. }) => {
                    let to = self.list.take().and_then(|l| l.cursor_row().and_then(|r| r.key.clone()));
                    return Some(to.and_then(|id| self.flow_view_go(&id)).into_iter().collect());
                }
            }
            return Some(vec![]);
        }
        if let Some(fp) = self.folder_pick.as_mut() {
            return Some(match fp.key(key) {
                crate::folder_pick::Out::Handled => vec![],
                crate::folder_pick::Out::Close => {
                    self.folder_pick = None;
                    vec![]
                }
                crate::folder_pick::Out::New(path) => {
                    self.folder_pick = None;
                    vec![Effect::NewSession(Some(path))]
                }
                crate::folder_pick::Out::Notify(m) => {
                    self.notify(m);
                    vec![]
                }
            });
        }
        if let Some(effects) = self.adopt_key(key) {
            return Some(effects);
        }
        self.picker_key(key)
    }

    /// 폴더 고르기 창이 열려 있으면 붙여 넣은 글을 받는다 (한 줄로)
    pub fn folder_paste(&mut self, text: &str) -> bool {
        match self.folder_pick.as_mut() {
            Some(fp) => {
                fp.paste(text);
                true
            }
            None => false,
        }
    }

    /// 고르기 창이 열려 있으면 먼저 받는 키 (모든 키)
    pub fn picker_key(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        let picker = self.picker.as_mut()?;
        let rows = picker.rows(&self.sessions);
        let ids: Vec<String> = rows.iter().map(|i| i.session_id.clone()).collect();
        match picker.key(key, ids.len()) {
            PickerOutcome::Close => self.picker = None,
            PickerOutcome::Select(i) => {
                self.picker = None;
                if ids[i] != self.session_id {
                    return Some(vec![Effect::SwitchSession(ids[i].clone())]);
                }
            }
            PickerOutcome::Handled => {}
        }
        Some(vec![])
    }

    /// 다음으로 답을 기다리는 다른 세션
    fn next_waiting(&self) -> Option<String> {
        self.sessions.waiting_others(&self.session_id).first().map(|i| i.session_id.clone())
    }

    /// 답 창이 포커스를 가졌을 때 먼저 받는 키 (플러그인 키맵보다 먼저). 쓰지 않는 키면 None
    pub fn ask_key(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        if self.focus != WinName::PERMISSION {
            return None;
        }
        let ask = self.transcript.pending.first()?.clone();
        let st = self.ask.as_mut()?;
        match st.key(&ask, key) {
            Outcome::NotHandled => None,
            Outcome::Handled => Some(vec![]),
            Outcome::Effect(e) => Some(vec![e]),
            Outcome::Leave => {
                let back = if self.prev_focus == WinName::PERMISSION { WinName::INPUT } else { self.prev_focus };
                self.focus = self.usable(back);
                Some(vec![])
            }
        }
    }

    /// 답 창에 글을 쓰는 중이면 붙여 넣는다
    pub fn ask_paste(&mut self, text: &str) -> bool {
        self.focus == WinName::PERMISSION && self.ask.as_mut().is_some_and(|a| a.paste(text))
    }


    pub fn in_turn(&self) -> bool {
        self.transcript.status.state.map(|s| s.in_turn()).unwrap_or(false)
    }

    /// 도는 아이콘이 화면에 있나 (있으면 다음 칸 때 다시 그린다, icons.rs): 에이전트 줄의 턴 진행,
    /// 트리·고르기 창의 도는 세션 (답을 기다리는 세션은 `?n`이라 돌지 않는다)
    pub fn spinning(&self) -> bool {
        let agent = self.agentline.is_none() && self.transcript.pending.is_empty() && self.in_turn();
        let busy = |i: &porchr_proto::SessionInfo| i.waiting() == 0 && matches!(i.state, porchr_proto::SessionState::Running | porchr_proto::SessionState::AwaitingPermission);
        // 트리는 보이는 세션 줄만 (범위 밖·접힌 폴더의 세션은 그리지 않는다, 검토 R4). 고르기 창은 모든 세션
        let listed = (self.picker.is_some() && self.sessions.list.iter().any(busy))
            || (self.tree_visible() && self.tree.rows(&self.sessions).iter().filter_map(|r| r.session).any(busy));
        agent || listed
    }

    /// 알림 (정보): 알림 창에 잠깐 뜨고 지난 알림(`notify.history`)에 남는다
    pub fn notify(&mut self, msg: impl Into<String>) {
        self.notify_at(Level::Info, msg);
    }

    /// 알림 (주의): 설정 값이 틀렸다, 하려던 것을 할 수 없다 (그래도 돈다)
    pub fn warn(&mut self, msg: impl Into<String>) {
        self.notify_at(Level::Warn, msg);
    }

    /// 알림 (오류): 실패한 일 (보내지 못했다, 코어와 끊겼다)
    pub fn error(&mut self, msg: impl Into<String>) {
        self.notify_at(Level::Error, msg);
    }

    /// 기록만: 알림 창에 뜨지 않고 지난 알림에만 남는다 (화면에서 이미 보이는 일)
    pub fn log(&mut self, msg: impl Into<String>) {
        self.notify_at(Level::Debug, msg);
    }

    pub fn notify_at(&mut self, level: Level, msg: impl Into<String>) {
        let msg = msg.into();
        let now = Instant::now();
        self.history.push(Notice { level, msg: msg.clone(), at: now });
        if self.history.len() > HISTORY_MAX {
            self.history.remove(0);
        }
        if level > Level::Debug {
            self.notice = Some((msg, now));
        }
    }

    /// 알림 창에 보일 알림 (새것부터, 몇 개까지)
    pub fn live_notice_items(&self, max: usize) -> Vec<&Notice> {
        self.history.iter().rev().filter(|n| n.level > Level::Debug && n.at.elapsed() <= n.level.ttl()).take(max).collect()
    }

    /// [`Self::live_notice_items`]의 글만 (시험)
    #[cfg(test)]
    pub fn live_notices(&self, max: usize) -> Vec<&str> {
        self.live_notice_items(max).into_iter().map(|n| n.msg.as_str()).collect()
    }

    /// 만든 순서로 놓은 세션에서 지금 세션의 앞(-1)·뒤(+1) 세션. 끝에서는 반대쪽 끝으로 돈다
    fn session_step(&self, d: isize) -> Option<String> {
        let mut v: Vec<&porchr_proto::SessionInfo> = self.sessions.list.iter().collect();
        v.sort_by_key(|i| i.created_ts);
        let n = v.len() as isize;
        let i = v.iter().position(|i| i.session_id == self.session_id)? as isize;
        let j = (i + d).rem_euclid(n) as usize;
        Some(v[j].session_id.clone()).filter(|id| *id != self.session_id)
    }

    /// 테마를 바꾼다 (그린 Markdown 캐시도 비운다). 없는 이름이면 알리고 false
    pub fn set_theme(&mut self, name: &str) -> bool {
        let Some(e) = self.themes.get(name) else {
            self.warn(t!("state.theme_missing", name = name));
            return false;
        };
        crate::theme::set_current(e.theme.clone());
        self.md_cache.clear();
        true
    }

    /// 테마 고르기 창 (`theme.pick`): 내장·플러그인·사용자 테마. 커서는 지금 테마에서 시작한다
    fn theme_list(&self) -> ListView {
        let now = crate::theme::current().name.clone();
        let rows: Vec<ListRow> = self
            .themes
            .entries
            .iter()
            .map(|e| {
                // 테마 파일의 설명(`desc`), 없으면 바탕 밝기
                let mut desc = match (e.theme.desc(), e.theme.background.as_deref()) {
                    (Some(d), _) => d,
                    (None, Some("dark")) => t!("state.theme_desc_dark").into_owned(),
                    (None, Some("light")) => t!("state.theme_desc_light").into_owned(),
                    (None, other) => other.unwrap_or("").to_string(),
                };
                if e.theme.name == now {
                    desc = t!("state.theme_desc_current", desc = desc).trim_start_matches(" · ").to_string();
                }
                ListRow::new([e.source.label(), e.theme.name.clone(), desc])
            })
            .collect();
        let mut l = ListView::new(t!("state.theme_list_title", n = rows.len()), rows, t!("state.theme_list_empty"));
        l.picker.cursor = self.themes.entries.iter().position(|e| e.theme.name == now).unwrap_or(0);
        l.hint = t!("state.theme_list_hint").into_owned();
        l.kind = ListKind::Theme { before: now };
        l
    }

    fn history_list(&self) -> ListView {
        let rows = self
            .history
            .iter()
            .rev()
            .map(|n| {
                let s = n.at.elapsed().as_secs();
                let age = if s < 60 {
                    t!("notify.age_secs", n = s)
                } else if s < 3600 {
                    t!("notify.age_mins", n = s / 60)
                } else {
                    t!("notify.age_hours", n = s / 3600)
                };
                ListRow::new([age.into_owned(), level_name(n.level).into_owned(), n.msg.clone()])
            })
            .collect();
        ListView::new(t!("notify.history_title", n = self.history.len()), rows, t!("notify.history_empty"))
    }

    /// 시간이 지난 알림을 지운다
    pub fn tick(&mut self) {
        if self.notice.as_ref().is_some_and(|(_, t)| t.elapsed() > NOTICE_TTL) {
            self.notice = None;
        }
        self.refresh_gate_file();
    }

    /// 맨 앞 요청이 흐름의 문이면 보고 파일을 다시 읽는다 (`gate_file`). 읽지 못하면 요청에 담긴 글을 보인다
    pub fn refresh_gate_file(&mut self) {
        let path = self.transcript.pending.first().and_then(Ask::permission).and_then(crate::model::flow_gate).map(|g| g.report_path.to_string());
        self.gate_file = path.and_then(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t)));
    }

    /// 내장 키맵으로 키 하나 (플러그인이 없을 때). 자동완성 메뉴가 열려 있으면 ↑↓·Enter·Esc는 메뉴 것
    /// (Enter는 고른 줄이 있을 때만. 없으면 보내기). 흐린 글이 있으면 Tab은 받기
    pub fn handle_key(&mut self, key: &KeyEvent) -> Option<Effect> {
        let a = self.builtin_key(key)?;
        self.handle(a)
    }

    /// 내장 키맵의 앞부분: 흐린 글 Tab, 자동완성 메뉴, 입력창 글자는 여기서 하고, 남은 동작을 돌려준다.
    /// 플러그인 호스트는 그 동작을 플러그인이 같은 이름으로 등록했으면 그것을 부른다 (화면 플러그인의 부품 동작, plugin.rs)
    pub fn builtin_key(&mut self, key: &KeyEvent) -> Option<Action> {
        // 흐린 글이 있으면 Tab은 받기 (없으면 다음 영역)
        if key.code == ratatui::crossterm::event::KeyCode::Tab && self.completion_applies(crate::complete::Compl::AcceptGhost) {
            self.completion_action(crate::complete::Compl::AcceptGhost);
            return None;
        }
        if self.completion.is_some() && key.modifiers.is_empty() {
            use crate::complete::Compl;
            use ratatui::crossterm::event::KeyCode as K;
            let c = match key.code {
                K::Up => Some(Compl::Prev),
                K::Down => Some(Compl::Next),
                K::Enter => Some(Compl::Accept),
                K::Esc => Some(Compl::Hide),
                _ => None,
            };
            if let Some(c) = c.filter(|c| self.completion_applies(*c)) {
                self.completion_action(c);
                return None;
            }
        }
        match default_key(self.focus, key, true) {
            KeyResult::Action(a) => Some(a),
            KeyResult::Char(c) => {
                self.input.insert_char(c);
                None
            }
            KeyResult::None => None,
        }
    }

    /// 답 창 안에서 줄을 옮긴다 (플러그인의 j/k = block.next/prev가 여기로 온다)
    fn ask_move(&mut self, delta: isize) {
        if let (Some(ask), Some(st)) = (self.transcript.pending.first(), self.ask.as_mut()) {
            st.move_cursor(ask, delta);
        }
    }

    /// Tab 차례: 지금 있는 창을 창의 Tab 차례(`WinName::tab`)로. 화면 아래에서 위로 (입력창 → 답 창 → 대화 창), 그다음 곁 창.
    /// 답 창에서 Esc로 입력창에 온 뒤 Tab 한 번에 돌아간다 (에이전트 줄의 "Tab 답 창으로", 로드맵 6-3 T7)
    fn focus_order(&self) -> Vec<WinName> {
        let mut v: Vec<(u16, WinName)> = crate::wins::BUILTIN.iter().filter_map(|b| b.tab.map(|t| (t, b.name))).filter(|(_, w)| self.usable(*w) == *w).collect();
        // 플러그인의 Lua 창은 `tab`을 준 것만 (같은 차례면 내장 창이 먼저)
        v.extend(self.panels.borrow().wins().iter().filter(|w| !w.hidden && w.cfg.focusable).filter_map(|w| w.cfg.tab.map(|t| (t, w.name))));
        v.sort_by_key(|(t, w)| (*t, !w.is_builtin()));
        v.into_iter().map(|(_, w)| w).collect()
    }

    /// 포커스를 받는 창인가 (내장 창은 Tab 차례가 있는 창, Lua 창은 열렸고 숨지 않았고 `focusable`)
    pub(crate) fn win_focusable(&self, w: WinName) -> bool {
        if w.is_builtin() {
            w.focusable()
        } else {
            self.panels.borrow().focus_ok(w)
        }
    }

    /// 창의 Tab 차례 (Lua 창은 플러그인이 정한다)
    pub(crate) fn win_tab(&self, w: WinName) -> Option<u16> {
        if w.is_builtin() {
            w.tab()
        } else {
            self.panels.borrow().tab(w)
        }
    }

    /// Lua 창이 닫히거나 숨었다 (`porchr.win.close`·`hide`): 그 창에 포커스가 있었으면 그 앞에 있던 창으로 (포커스 쌓기)
    pub fn window_gone(&mut self, w: WinName) {
        if self.focus != w {
            return;
        }
        let back = self.wins.recent_first().find(|x| *x != w && self.usable(*x) == *x && self.win_focusable(*x)).unwrap_or_else(|| self.usable(WinName::INPUT));
        self.set_focus(back);
    }

    /// 포커스가 있는 Lua 창의 엔진 커서를 옮긴다 (`win.cursor_*`, `cursor = "engine"`인 창만)
    fn panel_cursor(&mut self, a: Action, count: Option<usize>) {
        let f = self.focus;
        let mut p = self.panels.borrow_mut();
        let Some(w) = p.win(f).filter(|w| w.cfg.cursor == crate::panel::CursorMode::Engine) else { return };
        let (cur, h) = (w.cursor, w.view.height.max(1));
        let last = p.line_count(f).saturating_sub(1);
        let n = count.unwrap_or(1).max(1);
        let to = match a {
            Action::WinCursorDown => cur.saturating_add(n),
            Action::WinCursorUp => cur.saturating_sub(n),
            Action::WinCursorFirst | Action::WinCursorLast if count.is_some() => n - 1,
            Action::WinCursorFirst => 0,
            Action::WinCursorLast => last,
            Action::WinCursorHalfDown | Action::WinCursorHalfUp => {
                // 반 화면: 보이는 곳과 커서를 같이 (vim Ctrl+d·Ctrl+u, 트리와 같다)
                let half = (h / 2).max(1);
                if let Some(w) = p.win_mut(f) {
                    w.view.top = if a == Action::WinCursorHalfDown { (w.view.top + half).min(last.saturating_sub(h - 1)) } else { w.view.top.saturating_sub(half) };
                }
                if a == Action::WinCursorHalfDown { cur.saturating_add(half) } else { cur.saturating_sub(half) }
            }
            _ => cur,
        };
        p.set_cursor(f, to);
    }

    /// 돌아가려는 창이 지금 없으면 대화 창 (트리를 닫았거나, 입력창을 껐거나, 답 창이 없어졌을 때)
    pub(crate) fn usable(&self, f: WinName) -> WinName {
        match f {
            WinName::TREE if !self.tree.open => WinName::TRANSCRIPT,
            WinName::BOARD if !self.board_pane.open => WinName::TRANSCRIPT,
            WinName::INPUT if !self.input_shown => WinName::TRANSCRIPT,
            WinName::PERMISSION if self.transcript.pending.is_empty() => WinName::TRANSCRIPT,
            // 플러그인의 Lua 창: 닫혔거나 숨었거나 포커스를 받지 않으면
            f if !f.is_builtin() && !self.panels.borrow().focus_ok(f) => WinName::TRANSCRIPT,
            f => f,
        }
    }

    /// 트리가 떠 있는 창인가 (화면이 좁을 때, ADR-0017)
    pub fn tree_floating(&self) -> bool {
        self.tree.open && self.screen_width() < crate::view::SIDE_MIN_WIDTH
    }

    /// 트리를 그리나. 떠 있는 창이면 트리에 있을 때만 보인다
    pub fn tree_visible(&self) -> bool {
        self.tree.open && (!self.tree_floating() || self.focus == WinName::TREE)
    }

    /// 트리를 열고 지금 세션에 커서를 둔다 (neo-tree가 지금 파일을 보여 주는 것처럼)
    pub fn open_tree(&mut self) {
        self.tree.open = true;
        self.tree.reveal(&self.sessions, &self.session_id);
    }

    /// 트리에서 대화 쪽(들어오기 전 창)으로 나간다
    fn leave_tree(&mut self) {
        let back = self.usable(if self.tree_return == WinName::TREE { WinName::TRANSCRIPT } else { self.tree_return });
        self.set_focus(back);
    }

    /// 세션이 지워졌다: 목록과 트리에서 뺀다
    pub fn remove_session(&mut self, id: &str) {
        self.tree.removed(&self.sessions, id);
        self.sessions.list.retain(|i| i.session_id != id);
        if self.prev_session.as_deref() == Some(id) {
            self.prev_session = None;
        }
        self.other_marks.remove(id);
        self.other_inputs.remove(id);
    }

    /// 지금 세션이 지워진 뒤 갈 세션: 바로 전 세션 → 가장 최근에 움직인 세션. 없으면 None (새 세션을 만든다)
    pub fn next_after_removal(&self) -> Option<String> {
        let alive = |id: &str| id != self.session_id && self.sessions.get(id).is_some();
        if let Some(p) = self.prev_session.as_deref().filter(|p| alive(p)) {
            return Some(p.to_string());
        }
        self.sessions
            .list
            .iter()
            .filter(|i| alive(&i.session_id))
            .max_by_key(|i| i.updated_ts.unwrap_or(i.created_ts))
            .map(|i| i.session_id.clone())
    }

    /// 지우기 확인 창을 띄운다. sub가 딸린 main이 있으면 갈래가 둘이다 (로드맵 P4-1, ADR-0018 규칙 3): y 같이 지우기 / m main만
    pub(crate) fn confirm_delete(&mut self, ids: Vec<String>) {
        let subs_of = |id: &str| self.sessions.list.iter().filter(|i| i.parent_session_id.as_deref() == Some(id)).count();
        let names: Vec<String> = ids
            .iter()
            .map(|id| match self.sessions.get(id) {
                Some(i) => {
                    let now = if *id == self.session_id { t!("state.delete_current") } else { "".into() };
                    let busy = if i.state.in_turn() { t!("state.delete_in_turn") } else { "".into() };
                    let subs = match subs_of(id) {
                        0 => "".into(),
                        n => t!("state.delete_with_subs", n = n),
                    };
                    format!("{}{now}{busy}{subs}", crate::sessions::label(i))
                }
                None => crate::sessions::short(id),
            })
            .collect();
        let mut lines: Vec<String> = names.iter().take(6).map(|n| format!("· {n}")).collect();
        if names.len() > 6 {
            lines.push(t!("state.delete_more", n = names.len() - 6).into_owned());
        }
        lines.push(String::new());
        lines.push(t!("state.delete_note").into_owned());
        // 고른 것 밖의 sub (고른 sub는 어느 갈래든 지운다)
        let extra = self.sessions.list.iter().filter(|i| i.parent_session_id.as_ref().is_some_and(|p| ids.contains(p)) && !ids.contains(&i.session_id)).count();
        let alt = (extra > 0).then(|| {
            lines.push(t!("state.delete_subs_note", n = extra).into_owned());
            vec![Effect::DeleteSessionsKeepSubs(ids.clone())]
        });
        self.confirm = Some(Confirm { title: t!("state.delete_title", n = ids.len()).into_owned(), lines, yes: vec![Effect::DeleteSessions(ids)], alt, hint: None, alt_keys: None });
    }

    /// 이름 바꾸기 창을 연다 (목록에 없는 세션이면 알린다)
    pub fn open_rename(&mut self, id: &str) {
        match self.sessions.get(id) {
            Some(i) => self.rename = Some(crate::session_edit::RenameEdit::new(i)),
            None => self.notify(t!("state.no_sessions")),
        }
    }

    /// 이름 바꾸기 창에 쓰는 중이면 붙여 넣는다
    pub fn rename_paste(&mut self, text: &str) -> bool {
        let Some(e) = self.rename.as_mut() else { return false };
        e.paste(text);
        true
    }

    /// 지금 세션 정보 창 (`session.info`). 모델·권한 모드·로그인은 머리줄과 같은 값 (에이전트가 알려 준 것)
    fn open_session_info(&mut self) {
        let Some(i) = self.sessions.get(&self.session_id) else {
            self.notify(t!("state.no_sessions"));
            return;
        };
        let st = &self.transcript.status;
        let live = crate::session_edit::Live {
            model: st.model.as_deref(),
            effort: st.effort.as_ref().and_then(|e| e.level.as_deref()),
            permission_mode: st.permission_mode.as_deref().or(self.requested_mode.as_deref()),
            login: st.login.as_deref(),
        };
        let main = i.parent_session_id.as_deref().and_then(|p| self.sessions.get(p));
        let title_of = |id: &str| self.sessions.get(id).and_then(|s| s.title.clone());
        let l = crate::session_edit::info_list(i, main, &title_of, &live, self.sessions_dir.as_deref());
        self.list = Some(l);
    }

    /// 구독 사용량 창 (`usage.view`, 로드맵 U-c)
    pub fn open_usage(&mut self) {
        let agent = self.sessions.get(&self.session_id).map(|i| i.agent.clone()).unwrap_or_else(|| "claude".into());
        let own = self.transcript.status.rate_limit.as_ref().map(|r| (agent.as_str(), r));
        self.list = Some(crate::usage::panel(&self.usage, own, &self.sessions, crate::usage::now_secs()));
    }

    /// 사용량이 바뀌었다: 사용량 창이 떠 있으면 다시 그린다 (커서·거르는 글은 그대로)
    pub fn usage_changed(&mut self) {
        if let Some(mut l) = self.list.take_if(|l| matches!(l.kind, ListKind::Usage)) {
            let (picker, top) = (std::mem::take(&mut l.picker), l.top);
            self.open_usage();
            if let Some(l) = self.list.as_mut() {
                l.picker = picker;
                l.top = top;
            }
        }
    }

    /// 세션 id 전체를 복사한다 (`session.yank`, 정보 창 `y`)
    fn yank_session_id(&mut self, id: &str) -> Option<Effect> {
        let what = t!("state.yank_session_id");
        if self.clipboard {
            self.notify(t!("state.tree_yanked", what = what, text = id));
        } else {
            self.notify(t!("state.tree_yanked_register", what = what, text = id));
        }
        self.yanked(Some(Register::chars(id.to_string())))
    }

    /// 트리 `y` (`tree.yank`, 로드맵 T9): 커서 줄의 세션 id 전체(폴더 줄이면 폴더 경로)를 복사한다.
    /// 본문 `y`와 같은 길이다: 레지스터에 넣고, 클립보드를 쓰면(`porchr.opt.clipboard`) 시스템 클립보드에도. 글자 단위라 입력창에 `p`로 붙는다
    fn tree_yank(&mut self) -> Option<Effect> {
        let (what, text) = match self.tree.cursor_key(&self.sessions) {
            Some(crate::tree::Key::Session(id)) => (t!("state.yank_session_id"), id),
            Some(crate::tree::Key::Folder(path)) => (t!("state.yank_folder_path"), path),
            None => {
                self.notify(t!("state.no_sessions"));
                return None;
            }
        };
        if self.clipboard {
            self.notify(t!("state.tree_yanked", what = what, text = text));
        } else {
            self.notify(t!("state.tree_yanked_register", what = what, text = text));
        }
        self.yanked(Some(Register::chars(text)))
    }

    /// `session.new_sub`: 지금 세션이 main이면 그 아래, sub면 그 main 아래에, 지금 세션의 폴더로 (ADR-0018 규칙 2에 맞는다)
    fn new_sub_session(&mut self) -> Option<Effect> {
        let cwd = self.sessions.get(&self.session_id).map(|i| i.cwd.clone()).unwrap_or_else(|| self.cwd.clone());
        let parent = self.main_of(&self.session_id);
        Some(Effect::NewSubSession { parent, cwd })
    }

    /// 지금 세션의 main에 딸린 도는 sub (로드맵 P4-2b, 입력창 밑 줄과 `subs.jump`): 턴 중이거나 우편함에 전할 글이 있는 sub
    /// (같이 도는 sub 상한이 세는 것과 같다, ADR-0035), 만든 차례
    pub fn running_subs(&self) -> Vec<&porchr_proto::SessionInfo> {
        let main = self.main_of(&self.session_id);
        let mut v: Vec<&porchr_proto::SessionInfo> = self
            .sessions
            .list
            .iter()
            .filter(|i| i.parent_session_id.as_deref() == Some(main.as_str()) && (i.state.in_turn() || i.queued_messages > 0))
            .collect();
        v.sort_by_key(|i| i.created_ts);
        v
    }

    /// `subs.jump`: main이면 첫 도는 sub, 도는 sub면 다음 sub (끝이면 main), 쉬는 sub면 첫 도는 sub
    fn subs_jump(&mut self) -> Option<Effect> {
        let subs: Vec<String> = self.running_subs().iter().map(|i| i.session_id.clone()).collect();
        if subs.is_empty() {
            self.notify(t!("jump.no_running_sub"));
            return None;
        }
        let next = match subs.iter().position(|id| *id == self.session_id) {
            Some(k) if k + 1 < subs.len() => subs[k + 1].clone(),
            Some(_) => self.main_of(&self.session_id),
            None => subs[0].clone(),
        };
        (next != self.session_id).then_some(Effect::SwitchSession(next))
    }

    /// 그 세션의 main (main이면 자기 자신). 부모가 목록에 없으면 자기 자신
    pub fn main_of(&self, id: &str) -> String {
        match self.sessions.get(id).and_then(|i| i.parent_session_id.clone()) {
            Some(p) if self.sessions.get(&p).is_some() => p,
            _ => id.to_string(),
        }
    }

    /// 트리 동작의 결과
    fn tree_out(&mut self, out: TreeOut) -> Option<Effect> {
        match out {
            TreeOut::None => None,
            TreeOut::Open(id) => {
                // 대화 쪽으로 먼저 옮겨 둔다 (neo-tree처럼 연 세션으로 간다. 트리는 열린 채, 떠 있는 창이면 닫힌다)
                self.leave_tree();
                (id != self.session_id).then_some(Effect::SwitchSession(id))
            }
            TreeOut::New(cwd) => Some(Effect::NewSession(Some(cwd))),
            TreeOut::NewSub(parent, cwd) => Some(Effect::NewSubSession { parent, cwd }),
            TreeOut::Delete(ids) => {
                self.confirm_delete(ids);
                None
            }
            TreeOut::Notify(level, m) => {
                self.notify_at(level, m);
                None
            }
        }
    }

    /// 입력창을 그리나. 켜 두었어도 답 창(권한 요청·질문·계획 승인)이 뜨면 숨긴다.
    /// 입력창에 있는 동안(INSERT로 쓰는 중)은 둔다: 쓰던 글이 손 밑에서 사라지지 않게. Esc 등으로 나가면 숨는다 (ADR-0017)
    pub fn input_visible(&self) -> bool {
        self.input_shown && (self.transcript.pending.is_empty() || self.focus == WinName::INPUT)
    }

    /// Ctrl+h/j/k/l: 그쪽 옆 창으로 (화면 위 자리로, nvim `wincmd`, 로드맵 UP-2a1). 그쪽 가장 가까운 줄에 창이 여럿이면 최근에 있던 창
    /// (트리에서 오른쪽은 들어오기 전 창). 떠 있는 트리·보드는 붙었을 때의 자리로 친다 (좁은 화면에서도 Ctrl+h로 트리에 들어간다).
    /// 가장자리면 tmux 패인으로 넘긴다 (ADR-0017)
    fn window_move(&mut self, a: Action) -> Option<Effect> {
        use crate::layout::Side;
        let side = match a {
            Action::WindowLeft => Side::Left,
            Action::WindowDown => Side::Down,
            Action::WindowUp => Side::Up,
            _ => Side::Right,
        };
        self.wins.note_focus(self.focus);
        let nav = crate::view::nav_layout(self);
        // 떠 있는 Lua 창은 배치에 없다: 그 앞에 있던 배치 안 창에서 옮긴다
        let from = if nav.iter().any(|(n, _)| *n == self.focus) { self.focus } else { self.wins.recent_first().find(|n| nav.iter().any(|(x, _)| x == n)).unwrap_or(self.focus) };
        let open = |w: WinName| self.usable(w) == w && self.win_focusable(w);
        let tab = |w: WinName| self.win_tab(w);
        match self.wins.neighbor(&nav, from, side, &open, &tab) {
            Some(WinName::PERMISSION) => {
                // 답 창에서 나가면 돌아갈 창 (Esc). 곁 창(트리·보드)에서 들어오면 그 앞의 것을 그대로 둔다 (곁 창을 나가는 길이었다)
                if !matches!(self.focus, WinName::TREE | WinName::BOARD) {
                    self.prev_focus = self.focus;
                }
                self.set_focus(WinName::PERMISSION);
                None
            }
            Some(w) => {
                self.set_focus(w);
                None
            }
            None => Some(Effect::TmuxPane(match side {
                Side::Left => 'L',
                Side::Down => 'D',
                Side::Up => 'U',
                Side::Right => 'R',
            })),
        }
    }

    /// 턴이 몇 초째 도나 (턴이 아니면 None)
    pub fn turn_seconds(&self) -> Option<u64> {
        let start = self.transcript.status.turn_started.filter(|_| self.in_turn())?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(start);
        Some(now.saturating_sub(start) / 1000)
    }

    /// 지금 도는 도구의 짧은 제목
    pub fn running_tool(&self) -> Option<String> {
        self.transcript.running_tool().map(|t| crate::describe::shorten(&t.title, &self.cwd))
    }

    pub fn set_focus(&mut self, f: WinName) {
        // 떠나는 창도 적는다 (창 이동이 최근에 있던 창을 고른다: 바꾸기 전 포커스를 그리기 전에 바꿨어도)
        self.wins.note_focus(self.focus);
        if f == WinName::TRANSCRIPT && self.focus != WinName::TRANSCRIPT {
            let view = self.body_view();
            let so = crate::view::input_scrolloff(view.height);
            if let Some(i) = self.peek.take().filter(|i| *i < self.transcript.items.len()) {
                // 보드에서 미리 보던 블록으로 (대화 창이 그 블록을 보이고 있었다)
                self.selected = i;
                if self.vi_normal && !self.body.is_empty() {
                    self.body.goto_item(i);
                }
            } else if !self.body_follow && !self.body.is_empty() {
                // 맨 아래가 아닌 곳을 보이고 있었다: 보이는 곳은 그대로, 커서는 보이는 곳 안으로
                if self.vi_normal {
                    self.body.enter_view(view.top, view.height, so);
                    self.selected = self.body.item_of(self.body.cursor());
                } else {
                    self.selected = self.body.rows.get(view.top).map(|r| r.item).unwrap_or(self.transcript.items.len().saturating_sub(1));
                }
            } else {
                // 대화 창에 들어오면 마지막 블록부터. 본문 커서는 기억한 자리가 지금 화면에 보이면 그대로, 아니면 맨 아래 줄
                self.selected = self.transcript.items.len().saturating_sub(1);
                if self.vi_normal && !self.body.is_empty() {
                    self.body.enter(view.height, so);
                    self.selected = self.body.item_of(self.body.cursor());
                }
            }
        }
        if f == WinName::TREE && self.focus != WinName::TREE {
            self.tree_return = self.focus;
            if !self.tree.open {
                self.open_tree();
            }
        }
        if f != WinName::TREE && self.focus == WinName::TREE && self.tree_floating() {
            // 떠 있는 트리는 나가면 닫는다 (neo-tree float와 같다)
            self.tree.open = false;
        }
        if f == WinName::BOARD && self.focus != WinName::BOARD {
            self.board_return = self.focus;
            self.board_pane.open = true;
        }
        if f != WinName::BOARD && self.focus == WinName::BOARD {
            // 떠 있는 보드는 나가면 닫는다. 미리 보기는 남는다 (보드를 보며 입력창에 쓸 때 대화 창이 그 블록에 있게)
            if self.board_floating() {
                self.board_pane.open = false;
            }
        }
        self.focus = f;
        self.wins.note_focus(f);
    }

    fn select(&mut self, i: isize) {
        let n = self.transcript.items.len();
        if n > 0 {
            self.selected = self.shown_block(i.clamp(0, n as isize - 1) as usize);
            if self.body_cursor() {
                self.body.goto_item(self.selected);
            }
        }
    }

    /// 도구 블록 숨기기에서 블록마다 어떻게 보이나 (porchr#9)
    pub fn tool_cover(&self) -> Vec<crate::model::Cover> {
        let running: Vec<&str> = self.transcript.status.background_tasks.iter().filter_map(|t| t.tool_call_id.as_deref()).collect();
        crate::model::tool_cover(&self.transcript.items, self.hide_tools, &running)
    }

    /// 블록 i가 숨어 있나 (자리 줄의 맨 앞 블록이거나 그 뒤로 덮였다)
    pub fn is_hidden(&self, i: usize) -> bool {
        self.tool_cover().get(i).is_some_and(|c| *c != crate::model::Cover::Shown)
    }

    /// 블록 i로 뛰기 전에: 숨긴 도구 블록이면 그 블록만 보이게 한다 (보드의 원래 메시지·백그라운드 작업 블록·세션 찾기 결과로 갈 때,
    /// 원문을 보러 가는 길이다). 바뀌었으면 본문을 다시 만든다
    pub(crate) fn reveal_block(&mut self, i: usize) {
        if !self.is_hidden(i) {
            return;
        }
        if let Some(Item::Tool(t)) = self.transcript.items.get_mut(i) {
            t.revealed = true;
        }
        crate::view::rebuild_body(self);
    }

    /// k번째(0부터) 보이는 블록 (숫자 `G`·`gg`: 자리 줄은 한 블록)
    fn nth_shown(&self, k: usize) -> usize {
        let cover = self.tool_cover();
        let shown: Vec<usize> = (0..cover.len()).filter(|&j| cover[j] != crate::model::Cover::Covered).collect();
        shown.get(k).or(shown.last()).copied().unwrap_or(0)
    }

    /// 블록 i가 숨긴 블록의 둘째부터라 줄이 없으면 그 자리 줄의 블록(이어진 숨긴 블록의 맨 앞)
    fn shown_block(&self, i: usize) -> usize {
        let cover = self.tool_cover();
        (0..=i.min(cover.len().saturating_sub(1))).rev().find(|&j| cover[j] != crate::model::Cover::Covered).unwrap_or(i)
    }

    /// 보이는 블록으로 n번 (`j` `k` 블록 이동): 숨긴 블록은 자리 줄 하나로 센다 (porchr#9). 끝이면 거기서 멈춘다
    fn block_step_shown(&self, from: usize, delta: isize) -> isize {
        let cover = self.tool_cover();
        let mut at = self.shown_block(from);
        for _ in 0..delta.unsigned_abs() {
            let next = if delta > 0 {
                (at + 1..cover.len()).find(|&j| cover[j] != crate::model::Cover::Covered)
            } else {
                (0..at).rev().find(|&j| cover[j] != crate::model::Cover::Covered)
            };
            match next {
                Some(j) => at = j,
                None => break,
            }
        }
        at as isize
    }

    /// 끝난 도구 블록 숨기기를 켜고 끈다 (`transcript.toggle_tools`, porchr#9). 찾기·자리 줄로 편 블록도 다시 숨는다
    fn toggle_tools(&mut self) {
        self.hide_tools = !self.hide_tools;
        for it in &mut self.transcript.items {
            if let Item::Tool(t) = it {
                t.revealed = false;
            }
        }
        self.selected = self.shown_block(self.selected);
        // 글자 커서가 있던 블록이 그대로 보이면 그 자리에 둔다 (본문을 다시 만들 때 블록 안 자리를 지킨다). 숨었으면 자리 줄로
        let cursor_item = (self.body_cursor() && !self.body.is_empty()).then(|| self.body.item_of(self.body.cursor()));
        crate::view::rebuild_body(self);
        if let Some(i) = cursor_item.filter(|&i| self.is_hidden(i)) {
            self.body.goto_item(self.shown_block(i));
        }
        self.notify(if self.hide_tools { t!("state.tools_hidden") } else { t!("state.tools_shown") });
    }

    /// 자리 줄(이어진 숨긴 블록 n개)을 편다: 그 블록들은 숨기기를 끌 때까지 보인다 (porchr#9)
    fn reveal_run(&mut self, head: usize, n: usize) {
        for it in self.transcript.items.iter_mut().skip(head).take(n) {
            if let Item::Tool(t) = it {
                t.revealed = true;
            }
        }
        crate::view::rebuild_body(self);
        if self.body_cursor() && !self.body.is_empty() {
            self.body.goto_item(head);
        }
    }

    pub fn handle(&mut self, a: Action) -> Option<Effect> {
        self.handle_n(a, None)
    }

    /// 숫자 접두(vim count)와 함께. 세는 동작만 쓴다: 줄·블록 이동은 그만큼 움직이고, 처음·끝(`gg`·`G`)은 그 번째 줄로 간다.
    /// 다른 동작은 한 번만 한다 (`3 Space fn`이 세션을 셋 만들지 않게)
    pub fn handle_n(&mut self, a: Action, count: Option<usize>) -> Option<Effect> {
        let n = count.unwrap_or(1).max(1) as isize;
        match a {
            Action::Submit => {
                let text = self.input.text().trim();
                if text.is_empty() {
                    return None;
                }
                if self.in_turn() {
                    self.warn(t!("state.turn_running", hint = self.hint(Action::Cancel, &t!("state.hint_cancel"))));
                    return None;
                }
                // 입력창은 코어가 받았을 때 비운다 (app.rs)
                self.completion = None;
                self.compl_ghost = None;
                // 보내면 대화 창은 다시 맨 아래(새 답)를 따라간다
                self.body_follow = true;
                self.peek = None;
                return Some(Effect::Prompt(text.to_string()));
            }
            Action::Newline => self.input.newline(),
            Action::ClearInput => self.input.clear(),
            Action::Backspace => self.input.backspace(),
            Action::DeleteWordBack => self.input.delete_word_back(),
            Action::Delete => self.input.delete(),
            Action::Left => self.input.left(),
            Action::Right => self.input.right(),
            Action::Home => self.input.home(),
            Action::End => self.input.end(),
            Action::Up => {
                self.input.up();
            }
            Action::Down => {
                self.input.down();
            }
            Action::FocusNext | Action::FocusPrev => {
                let order = self.focus_order();
                let i = order.iter().position(|f| *f == self.focus).unwrap_or(0);
                let next = if a == Action::FocusNext { (i + 1) % order.len() } else { (i + order.len() - 1) % order.len() };
                self.set_focus(order[next]);
            }
            Action::FocusInput => {
                self.input_shown = true;
                self.set_focus(WinName::INPUT);
            }
            // 대화 창은 읽기 전용 버퍼 (묶음 D-2): 이동·고르기·복사만. 다른 창에서 vim 편집은 먹지 않는다
            a if a.is_edit() && self.focus == WinName::TRANSCRIPT => return self.body_edit(a, count),
            a if a.is_edit() && self.focus != WinName::INPUT => {}
            Action::Motion(m) => {
                if let Some(m) = self.resolve_motion(m) {
                    let jump = m.is_jump() && self.vi_normal;
                    let m = self.resolve_window(m, count, false);
                    let before = self.input.cursor();
                    self.input.motion(m, count, self.vi_normal);
                    if jump {
                        self.input_jumped(before);
                    }
                }
            }
            // gn gN: 찾은 곳을 고른다 (visual이면 그 찾은 곳 끝까지 늘린다)
            Action::TextObj(TextObj::Match { forward }) => {
                let visual = self.input.visual().is_some();
                if let Some((s, e)) = self.match_range(forward, visual) {
                    let end = crate::edit::prev(self.input.text(), e);
                    if visual {
                        self.input.set_cursor(if forward { end } else { s });
                    } else if forward {
                        self.input.select_span(s, end);
                    } else {
                        self.input.select_span(end, s);
                    }
                }
            }
            // 텍스트 객체·연산자가 혼자 오면 visual에서만 (연산자 대기는 플러그인 호스트가 한다)
            Action::TextObj(o) => {
                if self.input.visual().is_some() {
                    self.input.visual_textobj(o, count);
                }
            }
            Action::Op(op) => {
                if self.input.visual().is_some() {
                    self.note_visual(count);
                    let (reg, insert) = self.input.op_visual(op, count);
                    self.enter_insert = insert;
                    if op.changes() {
                        self.record_visual(crate::vimops::VisualAct::Op(op), insert);
                    }
                    return self.yanked(reg);
                }
            }
            Action::Edit(c) => return self.edit_cmd(c, count),
            Action::BlockNext if self.focus == WinName::PERMISSION => self.ask_move(n),
            Action::BlockPrev if self.focus == WinName::PERMISSION => self.ask_move(-n),
            // 블록 동작은 대화 창에서만 (입력창에 있을 때 j/k·Enter가 보이지 않는 블록을 건드리지 않게)
            Action::BlockNext
            | Action::BlockPrev
            | Action::BlockFirst
            | Action::BlockLast
            | Action::BlockPageUp
            | Action::BlockPageDown
            | Action::BlockToggle
            | Action::BlockFull
            | Action::BlockClose
            | Action::BlockYank
            | Action::BlockOpen
            | Action::BlockCloseAll
            | Action::BlockToggleAll
            | Action::BlockOpenEvery
            | Action::BlockCloseEvery
            | Action::BlockNextFold
            | Action::BlockPrevFold
            | Action::BlockFoldStart
            | Action::BlockFoldEnd
            | Action::BlockReveal
                if self.focus != WinName::TRANSCRIPT => {}
            // 글자 커서 모드: 커서를 블록 처음으로. `{`는 블록 가운데면 먼저 그 블록 처음으로 (vim 문단 이동처럼)
            Action::BlockNext | Action::BlockPrev if self.body_cursor() && !self.body.is_empty() => {
                // 숨긴 도구 블록(porchr#9)은 자리 줄 하나로 센다. `{`는 블록 가운데면 먼저 그 블록 처음으로 (vim 문단 이동처럼)
                let next = a == Action::BlockNext;
                self.body_jump(|s| {
                    let cur = s.body.item_of(s.body.cursor());
                    let mid = s.body.item_start(cur).is_some_and(|st| s.body.cursor() > st);
                    let steps = if !next && mid { n - 1 } else { n };
                    let t = s.block_step_shown(cur, if next { steps } else { -steps }) as usize;
                    s.body.goto_item(t);
                    s.selected = t;
                });
            }
            Action::BlockNext => self.select(self.block_step_shown(self.selected, n)),
            Action::BlockPrev => self.select(self.block_step_shown(self.selected, -n)),
            Action::BlockFirst | Action::BlockLast if count.is_some() => self.select(self.nth_shown(n as usize - 1) as isize),
            Action::BlockFirst => self.select(0),
            Action::BlockLast => self.select(isize::MAX),
            Action::BlockPageUp => self.select(self.block_step_shown(self.selected, -5)),
            Action::BlockPageDown => self.select(self.block_step_shown(self.selected, 5)),
            // 숨긴 도구 블록의 자리 줄 (porchr#9): 펴면 그 블록들이 보인다
            Action::BlockToggle | Action::BlockFull | Action::BlockOpen | Action::BlockToggleAll | Action::BlockReveal
                if matches!(self.tool_cover().get(self.selected), Some(crate::model::Cover::Head(_))) =>
            {
                if let Some(crate::model::Cover::Head(k)) = self.tool_cover().get(self.selected).copied() {
                    self.reveal_run(self.selected, k);
                }
            }
            // `/clear` 이어짐 줄 (ADR-0033), 받은 글·끝 보고 줄 (보낸 세션, 로드맵 P4-2b): 그 세션으로
            Action::BlockToggle if self.transcript.items.get(self.selected).and_then(Item::linked_session).is_some() => {
                let id = self.transcript.items[self.selected].linked_session().unwrap_or_default().to_string();
                // 보낸 세션·이어짐 줄이 가리키는 세션을 지웠으면 바꾸기 오류 대신 알린다 (검토 R3, 로드맵 P4-3b 검토 R7)
                if self.sessions.get(&id).is_none() {
                    self.notify(t!("state.peer_gone", id = crate::sessions::short(&id)));
                    return None;
                }
                return Some(Effect::SwitchSession(id));
            }
            // 조율 도구 블록이 가리키는 세션이 하나면 그 세션으로 (로드맵 P4-2b). 펴기·접기는 zo zc
            Action::BlockToggle if self.tool_session_target().is_some() => {
                return self.tool_session_target().map(Effect::SwitchSession);
            }
            Action::BlockToggle | Action::BlockFull | Action::BlockClose => {
                if let Some(item) = self.transcript.items.get_mut(self.selected) {
                    let changed = match a {
                        Action::BlockFull => item.open_full(),
                        Action::BlockClose => item.close_one(),
                        _ => item.toggle(),
                    };
                    if changed && self.body_cursor() {
                        // 블록 글이 바뀌니 커서는 그 블록 처음으로
                        self.body.goto_item(self.selected);
                    }
                }
            }
            Action::BlockYank => return self.block_yank(),
            Action::BlockOpen
            | Action::BlockCloseAll
            | Action::BlockToggleAll
            | Action::BlockOpenEvery
            | Action::BlockCloseEvery
            | Action::BlockNextFold
            | Action::BlockPrevFold
            | Action::BlockFoldStart
            | Action::BlockFoldEnd
            | Action::BlockReveal => self.fold_action(a, count),
            // 답 창을 거치지 않고 바로 답하는 동작 (플러그인용). 맨 앞 요청이 권한 요청일 때만
            Action::PermissionAllow | Action::PermissionDeny => {
                let p = self.transcript.pending.first()?.permission()?;
                let want = |k: PermissionOptionKind| if a == Action::PermissionAllow { k == PermissionOptionKind::AllowOnce } else { k == PermissionOptionKind::RejectOnce };
                let fallback = if a == Action::PermissionAllow { "allow" } else { "reject" };
                let option_id = p.options.iter().find(|o| want(o.kind)).map(|o| o.option_id.clone()).unwrap_or_else(|| fallback.into());
                return Some(Effect::RespondPermission { request_id: p.request_id.clone(), option_id, message: None });
            }
            Action::AskFocus => {
                if self.transcript.pending.is_empty() {
                    self.notify(t!("state.no_pending"));
                } else if self.focus != WinName::PERMISSION {
                    // 답 창에서 Esc를 누르면 여기로 돌아온다 (Tab으로 들어오면 처음 자리로)
                    self.prev_focus = self.focus;
                    self.set_focus(WinName::PERMISSION);
                }
            }
            Action::SessionPick => {
                self.picker = Some(Picker::default());
            }
            Action::SearchSessions => self.search_all.open(None, &self.cwd, Instant::now()),
            Action::SearchSessionsWord => self.search_all_word(),
            // 열면 트리로 간다. 열려 있으면 닫는다 (neo-tree 토글). 떠 있는 트리가 숨어 있으면(다른 창에 있으면) 다시 보인다
            Action::TreeToggle => {
                if !self.tree.open {
                    self.open_tree();
                    self.set_focus(WinName::TREE);
                } else if self.focus == WinName::TREE {
                    self.leave_tree();
                    self.tree.open = false;
                } else if self.tree_floating() {
                    self.set_focus(WinName::TREE);
                } else {
                    self.tree.open = false;
                }
            }
            Action::WinCursorDown | Action::WinCursorUp | Action::WinCursorFirst | Action::WinCursorLast | Action::WinCursorHalfDown | Action::WinCursorHalfUp => self.panel_cursor(a, count),
            // 트리 안 동작은 트리에 있을 때만 (다른 창에서 tree.down 등을 불러도 커서가 몰래 움직이지 않게)
            Action::TreeDown
            | Action::TreeUp
            | Action::TreeFirst
            | Action::TreeLast
            | Action::TreeOpen
            | Action::TreeNew
            | Action::TreeNewSub
            | Action::TreeDelete
            | Action::TreeSelect
            | Action::TreeCancel
            | Action::TreePrevFolder
            | Action::TreeNextFolder
            | Action::TreeCollapse
            | Action::TreeExpand
            | Action::TreeFold
            | Action::TreeHalfDown
            | Action::TreeHalfUp
            | Action::TreeScope
            | Action::TreeScopeMain
            | Action::TreeYank
            | Action::TreeToggleWidth
            | Action::TreeRename
            | Action::TreeFork
            | Action::TreeMoveDown
            | Action::TreeMoveUp
                if self.focus != WinName::TREE => {}
            Action::TreeDown => self.tree.step(&self.sessions, n),
            Action::TreeUp => self.tree.step(&self.sessions, -n),
            Action::TreeFirst | Action::TreeLast if count.is_some() => self.tree.goto(&self.sessions, n as usize - 1),
            Action::TreeFirst => self.tree.first(&self.sessions),
            Action::TreeLast => self.tree.last(&self.sessions),
            Action::TreePrevFolder | Action::TreeNextFolder => {
                for _ in 0..n {
                    self.tree.folder_step(&self.sessions, a == Action::TreeNextFolder);
                }
            }
            Action::TreeOpen => {
                let out = self.tree.open_row(&self.sessions);
                return self.tree_out(out);
            }
            Action::TreeNewSub => {
                let out = self.tree.new_sub_here(&self.sessions);
                return self.tree_out(out);
            }
            Action::TreeNew => {
                let out = self.tree.new_here(&self.sessions);
                return self.tree_out(out);
            }
            Action::TreeDelete => {
                let out = self.tree.delete(&self.sessions);
                return self.tree_out(out);
            }
            Action::TreeSelect => self.tree.select(),
            Action::TreeCancel => self.tree.cancel(),
            Action::TreeCollapse => self.tree.collapse(&self.sessions),
            Action::TreeExpand => self.tree.expand(&self.sessions),
            Action::TreeFold => self.tree.fold(&self.sessions),
            Action::TreeHalfDown | Action::TreeHalfUp => self.tree.half_page(&self.sessions, self.wins.view_mut(WinName::TREE), a == Action::TreeHalfDown),
            Action::TreeYank => return self.tree_yank(),
            Action::TreeToggleWidth => self.tree.wide = !self.tree.wide,
            Action::TreeMoveDown | Action::TreeMoveUp => {
                return match self.tree.move_target(&self.sessions, a == Action::TreeMoveDown) {
                    Some(crate::tree::MoveTarget::Session { session_id, with }) => Some(Effect::ReorderSession { session_id, with }),
                    Some(crate::tree::MoveTarget::Folder { cwd, with }) => Some(Effect::ReorderFolder { cwd, with }),
                    None => None,
                };
            }
            Action::TreeRename => match self.tree.cursor_key(&self.sessions) {
                Some(crate::tree::Key::Session(id)) => self.open_rename(&id),
                Some(crate::tree::Key::Folder(_)) => self.notify(t!("session_edit.folder_row")),
                None => self.notify(t!("state.no_sessions")),
            },
            Action::TreeFork => match self.tree.cursor_key(&self.sessions) {
                Some(crate::tree::Key::Session(id)) => return Some(Effect::ForkSession { session_id: id, then_prompt: None }),
                Some(crate::tree::Key::Folder(_)) => self.notify(t!("state.fork_folder_row")),
                None => self.notify(t!("state.no_sessions")),
            },
            Action::TreeScopeMain => self.tree.toggle_main_only(&self.sessions),
            Action::TreeScope => {
                if self.tree.root.is_none() {
                    self.warn(t!("state.tree_scope_unknown"));
                } else {
                    self.tree.toggle_scope(&self.sessions);
                }
            }
            // 맥락 보드 (board_state.rs). 보드 안 동작은 보드에 있을 때만 먹는다
            Action::BoardToggle
            | Action::BoardAddBlock
            | Action::BoardDown
            | Action::BoardUp
            | Action::BoardFirst
            | Action::BoardLast
            | Action::BoardPrevSection
            | Action::BoardNextSection
            | Action::BoardOpen
            | Action::BoardPreview
            | Action::BoardAdd
            | Action::BoardEdit
            | Action::BoardDone
            | Action::BoardDelete
            | Action::BoardFold
            | Action::BoardHalfDown
            | Action::BoardHalfUp
            | Action::BoardSectionAdd
            | Action::BoardInfo
            | Action::BoardCopyPrev => return self.board_action(a, count),
            Action::SessionDelete => self.confirm_delete(vec![self.session_id.clone()]),
            Action::SessionRename => self.open_rename(&self.session_id.clone()),
            Action::SessionInfo => self.open_session_info(),
            Action::UsageView => {
                self.open_usage();
                // 받은 때를 새로 (같은 값이면 알림이 오지 않는다)
                return Some(Effect::LoadUsage);
            }
            Action::PermissionModeNext => return Some(Effect::PermissionModeNext),
            Action::SessionYank => return self.yank_session_id(&self.session_id.clone()),
            Action::TranscriptToggleTools => self.toggle_tools(),
            Action::SessionNextWaiting => match self.next_waiting() {
                Some(id) => return Some(Effect::SwitchSession(id)),
                None => self.notify(t!("state.no_waiting_session")),
            },
            Action::SessionPrev | Action::SessionNext => match self.session_step(if a == Action::SessionPrev { -1 } else { 1 }) {
                Some(id) => return Some(Effect::SwitchSession(id)),
                None => self.notify(t!("state.no_other_session")),
            },
            Action::SessionOther => match self.prev_session.clone().filter(|id| self.sessions.get(id).is_some()) {
                Some(id) => return Some(Effect::SwitchSession(id)),
                None => self.notify(t!("state.no_prev_session")),
            },
            // 내장 키맵: 지금 창의 내장 키 (플러그인이면 plugin.rs가 그 창 전용 키맵으로 바꿔 띄운다)
            Action::KeymapWindow => {
                let place = self.focus.label();
                let rows: Vec<ListRow> = crate::keymap::BUILTIN.iter().filter(|(p, _, _)| *p == crate::keymap::Place::Win(self.focus)).map(|(_, k, a)| ListRow::new([(*k).into(), a.label()])).collect();
                self.list = Some(ListView::new(t!("state.window_keys_title", place = place), rows, t!("state.window_keys_empty")));
            }
            Action::KeymapList => {
                let title = match &self.leader_name {
                    Some(l) => t!("state.keymap_title_leader", n = self.keymap_rows.len(), leader = l),
                    None => t!("state.keymap_title", n = self.keymap_rows.len()),
                };
                self.list = Some(ListView::new(title, self.keymap_rows.clone(), t!("state.keymap_empty")));
            }
            Action::NotifyHistory => self.list = Some(self.history_list()),
            Action::ThemePick => self.list = Some(self.theme_list()),
            Action::SetupPermission => return Some(Effect::SetupOpen),
            Action::Compl(c) => self.completion_action(c),
            Action::InputToggle => {
                self.input_shown = !self.input_shown;
                if self.input_shown {
                    self.set_focus(WinName::INPUT);
                } else if self.focus == WinName::INPUT {
                    self.set_focus(WinName::TRANSCRIPT);
                }
            }
            // 글을 받는 모드로 바꾸는 일은 플러그인 호스트가 한다 (plugin.rs)
            Action::InputOpen => {
                self.input_shown = true;
                self.set_focus(WinName::INPUT);
            }
            Action::WindowLeft | Action::WindowDown | Action::WindowUp | Action::WindowRight => return self.window_move(a),
            Action::Cancel => return Some(Effect::Cancel),
            Action::NewSession => return Some(Effect::NewSession(None)),
            Action::NewSubSession => return self.new_sub_session(),
            Action::SessionFork => return Some(Effect::ForkSession { session_id: self.session_id.clone(), then_prompt: None }),
            Action::SessionAdopt => return self.open_adopt(),
            // 상대 경로는 지금 세션의 폴더에서, ~는 집 폴더 (folder_pick.rs)
            Action::TasksJump => self.tasks_jump(),
            Action::SubsJump => return self.subs_jump(),
            Action::FlowView => self.flow_view_open(),
            Action::FlowHandoff => self.flow_handoff_confirm(),
            Action::NewSessionFolder => self.folder_pick = Some(crate::folder_pick::FolderPick::new(&self.sessions, &self.cwd, std::env::var("HOME").ok())),
            Action::Reconnect => return Some(Effect::Reconnect),
            Action::Quit => return Some(Effect::Quit),
            // 찾기·턴 점프·마크 (묶음 D-3, jump.rs)
            Action::SearchForward | Action::SearchBackward => self.search_open(a == Action::SearchBackward, count),
            Action::SearchNext | Action::SearchPrev => self.search_repeat(a == Action::SearchNext, count),
            Action::SearchWordForward | Action::SearchWordBackward => self.search_word(a == Action::SearchWordBackward, count, true),
            Action::SearchPartForward | Action::SearchPartBackward => self.search_word(a == Action::SearchPartBackward, count, false),
            Action::SearchDeclaration => self.search_declaration(),
            Action::SearchClear => self.search_clear(),
            Action::TurnNext | Action::TurnPrev => self.turn_step(a == Action::TurnNext, n as usize),
            // 글자 하나를 받는 동작: 키 처리기(plugin.rs)가 다음 키와 함께 `mark_char`를 부른다
            // 글자 하나를 더 받는 동작: 키 처리기(plugin.rs)가 다음 키를 받아 mark_char·find_motion·replace_char 등을 부른다
            Action::MarkSet
            | Action::MarkJump
            | Action::MarkJumpLine
            | Action::FindForward
            | Action::FindBackward
            | Action::TillForward
            | Action::TillBackward
            | Action::ReplaceChar
            | Action::InsertLiteral
            | Action::InsertRegister => {}
            Action::EditorOpen => return Some(Effect::OpenEditor),
            Action::CharInfo | Action::ByteInfo | Action::PositionInfo => self.cursor_info(a),
            Action::OpenUnderCursor => return self.open_under_cursor(),
            // 연산자를 기다릴 때만 뜻이 있다 (plugin.rs)
            Action::OpForceChar | Action::OpForceLine | Action::OpForceBlock | Action::NormalOnce => {}
            Action::JumpOlder | Action::JumpNewer => self.jump_step(if a == Action::JumpOlder { -n } else { n }),
            Action::ChangeOlder | Action::ChangeNewer => self.change_step(if a == Action::ChangeOlder { -n } else { n }),
            Action::MarkNext | Action::MarkPrev | Action::MarkNextLine | Action::MarkPrevLine => self.mark_step(a, count),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::fixture;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }
    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }
    fn typing(s: &mut UiState, text: &str) {
        for c in text.chars() {
            press(s, key(KeyCode::Char(c)));
        }
    }
    fn fresh() -> UiState {
        let mut s = UiState::new("s".into(), "/".into(), None);
        s.ask_settle = Duration::ZERO;
        s
    }
    /// 플러그인의 Lua 창 포커스 (로드맵 UP-2a2): Tab 차례에 `tab`을 준 창이 들어가고, 닫히거나 숨으면 그 앞에 있던 창으로,
    /// 닫힌 창·숨은 창·focusable = false인 창은 쓸 수 없다 (대화 창으로). 세션을 바꿔도 저장소는 같다
    #[test]
    fn lua_window_focus_tab_order_and_focus_stack() {
        let mut s = fresh();
        let side = WinName::intern("side");
        let note = WinName::intern("note");
        {
            let mut p = s.panels.borrow_mut();
            let b = p.buf_create();
            p.win_open("side", b, crate::panel::WinCfg { tab: Some(6), ..Default::default() }, None).unwrap();
            p.win_open("note", b, crate::panel::WinCfg { focusable: false, ..Default::default() }, None).unwrap();
        }
        assert_eq!(s.usable(side), side);
        assert_eq!(s.usable(note), WinName::TRANSCRIPT, "포커스를 받지 않는 창");
        assert_eq!(s.focus_order(), vec![WinName::INPUT, WinName::TRANSCRIPT, side]);
        s.set_focus(WinName::TRANSCRIPT);
        s.handle(Action::FocusNext);
        assert_eq!(s.focus, side, "Tab 차례: 대화 창 다음 side");
        s.panels.borrow_mut().win_mut(side).unwrap().hidden = true;
        s.window_gone(side);
        assert_eq!(s.focus, WinName::TRANSCRIPT, "숨으면 그 앞에 있던 창으로");
        assert_eq!(s.usable(side), WinName::TRANSCRIPT);
        s.panels.borrow_mut().win_mut(side).unwrap().hidden = false;
        s.set_focus(WinName::INPUT);
        s.set_focus(side);
        s.panels.borrow_mut().win_close(side);
        s.window_gone(side);
        assert_eq!(s.focus, WinName::INPUT, "닫히면 그 앞에 있던 창으로");
        let info = crate::sessions::tests::info("t", porchr_proto::SessionState::Idle, 1, 1);
        let next = s.for_session(&info);
        assert!(std::rc::Rc::ptr_eq(&next.panels, &s.panels), "세션을 바꿔도 같은 저장소");
        // 검토 R4: Lua 창에 있었으면 세션을 바꿔도 그 창에 남는다
        {
            let mut p = s.panels.borrow_mut();
            let b = p.buf_create();
            p.win_open("keep", b, crate::panel::WinCfg::default(), None).unwrap();
        }
        let keep = WinName::intern("keep");
        s.set_focus(keep);
        let next = s.for_session(&info);
        assert_eq!(next.focus, keep, "R4");
    }

    /// 세션을 바꾸면 대화 창·입력창의 맨 위 줄은 새 세션 것으로 (검토 R4: 창 저장소는 넘기지만 맨 위 줄은 앞 세션 글의 자리다)
    #[test]
    fn session_switch_resets_transcript_and_input_tops() {
        let mut s = fresh();
        s.wins.view_mut(WinName::INPUT).top = 28;
        s.wins.view_mut(WinName::TRANSCRIPT).top = 50;
        s.wins.view_mut(WinName::TREE).top = 3;
        let info = crate::sessions::tests::info("b", porchr_proto::SessionState::Idle, 1, 1);
        let t = s.for_session(&info);
        assert_eq!((t.input_view().top, t.body_view().top, t.wins.view(WinName::TREE).top), (0, 0, 3));
    }

    /// 곁 창(트리)에서 Ctrl+l로 답 창에 들어가도 답 창에서 나갈 때 돌아갈 창은 그 앞의 것 (검토 R5: 옛 동작과 같게)
    #[test]
    fn entering_the_ask_from_the_tree_keeps_where_esc_returns() {
        let mut s = fresh();
        up_to_first_permission(&mut s);
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 30)).unwrap();
        s.set_focus(WinName::INPUT);
        s.set_focus(WinName::PERMISSION);
        s.prev_focus = WinName::INPUT;
        s.set_focus(WinName::TREE);
        t.draw(|f| crate::view::draw(f, &mut s)).unwrap();
        assert_eq!(s.handle(Action::WindowRight), None);
        assert_eq!(s.focus, WinName::PERMISSION, "트리 오른쪽은 들어오기 전 창 (답 창)");
        assert_eq!(s.prev_focus, WinName::INPUT, "Esc는 트리가 아니라 그 앞의 입력창으로");
    }

    fn up_to_first_permission(s: &mut UiState) {
        for ev in fixture("permission") {
            let stop = ev.kind == "permission_request";
            s.apply_event(&ev);
            if stop {
                break;
            }
        }
    }

    #[test]
    fn enter_submits_and_ctrl_c_only_clears() {
        let mut s = UiState::new("s".into(), "/".into(), None);
        typing(&mut s, "안녕 claude");
        assert_eq!(s.handle_key(&ctrl('c')), None, "Ctrl+C는 코어에 아무것도 보내지 않는다");
        assert!(s.input.is_empty());
        typing(&mut s, "질문");
        assert_eq!(s.handle_key(&key(KeyCode::Enter)), Some(Effect::Prompt("질문".into())));
        assert_eq!(s.handle_key(&ctrl('x')), Some(Effect::Cancel));
    }

    /// 구독 사용량 창 (로드맵 U-c): 열면 코어에서 다시 읽고, 떠 있는 동안 받은 값으로 다시 그린다 (커서 그대로), Esc로 닫는다
    #[test]
    fn usage_view_opens_refreshes_and_closes() {
        use porchr_proto::rpc::AgentUsage;
        use porchr_proto::{RateLimit, RateWindow};
        let mut s = UiState::new("s".into(), "/w".into(), None);
        assert_eq!(s.handle(Action::UsageView), Some(Effect::LoadUsage), "받은 때를 새로 읽는다");
        assert!(s.list.as_ref().is_some_and(|l| matches!(l.kind, ListKind::Usage) && l.rows.is_empty()), "받은 것이 없으면 빈 창");
        let u = |pct: f64| AgentUsage {
            agent: "claude".into(),
            rate_limit: RateLimit { windows: vec![RateWindow { name: "five_hour".into(), utilization: Some(pct), resets_at: None, status: None }], ..Default::default() },
            ts: 1,
            session_id: "s".into(),
            source: Default::default(),
        };
        s.usage.update(u(0.1));
        s.usage_changed();
        press(&mut s, key(KeyCode::Down));
        let rows = |s: &UiState| s.list.as_ref().unwrap().rows.iter().map(|r| r.cells.join("|")).collect::<Vec<_>>();
        assert!(rows(&s).iter().any(|r| r == "  5시간|10%"), "{:?}", rows(&s));
        s.usage.update(u(0.2));
        s.usage_changed();
        assert!(rows(&s).iter().any(|r| r == "  5시간|20%") && s.list.as_ref().unwrap().picker.cursor == 1, "다시 그려도 커서 그대로");
        assert!(press(&mut s, key(KeyCode::Enter)).is_empty() && s.list.is_none(), "보기만 하는 창: Enter도 닫는다");
        s.usage_changed();
        assert!(s.list.is_none(), "닫힌 창은 다시 열지 않는다");
        s.handle(Action::UsageView);
        press(&mut s, key(KeyCode::Esc));
        assert!(s.list.is_none());
    }

    /// app.rs와 같은 순서: 떠 있는 창(고르기·목록), 답 창, 내장 키맵
    fn press(s: &mut UiState, k: KeyEvent) -> Vec<Effect> {
        if let Some(e) = s.overlay_key(&k) {
            return e;
        }
        match s.ask_key(&k) {
            Some(e) => e,
            None => s.handle_key(&k).into_iter().collect(),
        }
    }

    /// 로드맵 U-a: 지금 세션 이름 바꾸기·정보 창(y id 복사, r 이름 바꾸기, Enter 값 복사)·id 복사, 트리 r·<A-j>
    #[test]
    fn rename_info_yank_and_tree_move() {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut s = fresh();
        s.clipboard = true;
        let mut me = info("s", Idle, 2, 2);
        (me.title, me.title_source) = (Some("첫 질문".into()), Some(porchr_proto::TitleSource::Prompt));
        s.sessions.set_all(vec![me, info("t", Idle, 1, 1)]);
        // 이름 바꾸기 창: 지금 이름으로 열고, 고친 이름을 Enter로 보낸다
        s.handle(Action::SessionRename);
        assert_eq!(s.rename.as_ref().map(|e| e.input.text().to_string()), Some("첫 질문".into()));
        assert_eq!(s.shown_cursor(), CursorShape::Bar, "쓰는 동안 막대 커서");
        press(&mut s, ctrl('u'));
        typing(&mut s, "새 이름");
        assert!(s.input.is_empty(), "글자는 입력창에 가지 않는다");
        assert_eq!(press(&mut s, key(KeyCode::Enter)), vec![Effect::RenameSession { session_id: "s".into(), title: Some("새 이름".into()) }]);
        assert!(s.rename.is_none());
        // id 복사
        assert_eq!(s.handle(Action::SessionYank), Some(Effect::Copy("s".into())));
        // 정보 창: y는 id 복사, r은 이름 바꾸기 창, Enter는 커서 줄의 값
        s.handle(Action::SessionInfo);
        assert!(s.list.as_ref().is_some_and(|l| matches!(l.kind, ListKind::SessionInfo { .. })));
        assert_eq!(press(&mut s, key(KeyCode::Char('y'))), vec![Effect::Copy("s".into())]);
        assert!(s.list.is_none(), "y는 복사하고 닫는다");
        s.handle(Action::SessionInfo);
        press(&mut s, key(KeyCode::Char('r')));
        assert!(s.list.is_none() && s.rename.as_ref().is_some_and(|e| e.session_id == "s"), "r은 이름 바꾸기 창으로");
        press(&mut s, key(KeyCode::Esc));
        s.handle(Action::SessionInfo);
        press(&mut s, key(KeyCode::Down));
        assert_eq!(press(&mut s, key(KeyCode::Enter)), vec![Effect::Copy("s".into())], "둘째 줄(porchr 세션 id)의 값");
        // 트리: r은 커서 줄 세션, 폴더 줄은 알린다. <A-j>는 같은 폴더의 아래 세션과 맞바꾸기
        s.handle(Action::TreeToggle);
        s.handle(Action::TreeRename);
        assert_eq!(s.rename.as_ref().map(|e| e.session_id.as_str()), Some("s"), "커서는 지금 세션");
        press(&mut s, key(KeyCode::Esc));
        assert_eq!(s.handle(Action::TreeMoveDown), Some(Effect::ReorderSession { session_id: "s".into(), with: "t".into() }));
        assert_eq!(s.handle(Action::TreeMoveUp), None, "맨 위");
        s.handle(Action::TreeFirst);
        s.handle(Action::TreeRename);
        assert!(s.rename.is_none(), "폴더 줄은 이름이 없다");
    }

    /// Ghostty 확인 1~5의 고칠 거리 후보 (로드맵 6-3 T7): 답 창에서 Esc로 입력창에 온 뒤 Tab을 두 번 눌러야 돌아갔다
    #[test]
    fn builtin_tab_goes_from_input_to_the_ask_window_first() {
        let mut s = fresh();
        up_to_first_permission(&mut s);
        assert_eq!(s.focus, WinName::PERMISSION);
        press(&mut s, key(KeyCode::Esc));
        assert_eq!(s.focus, WinName::INPUT, "Esc는 오기 전 창(입력창)으로");
        assert_eq!(s.key_name(Action::AskFocus), Some("Tab"), "에이전트 줄 안내는 'Tab 답 창으로'");
        press(&mut s, key(KeyCode::Tab));
        assert_eq!(s.focus, WinName::PERMISSION, "Tab 한 번에 답 창");
        press(&mut s, key(KeyCode::Tab));
        assert_eq!(s.focus, WinName::TRANSCRIPT, "화면 아래에서 위로: 입력창 → 답 창 → 대화 창");
        press(&mut s, KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        assert_eq!(s.focus, WinName::PERMISSION, "Shift+Tab은 거꾸로");
    }

    #[test]
    fn permission_takes_focus_only_when_input_is_empty() {
        let mut s = fresh();
        up_to_first_permission(&mut s);
        assert_eq!(s.focus, WinName::PERMISSION);
        for c in "abcyㅛ".chars() {
            assert!(press(&mut s, key(KeyCode::Char(c))).is_empty(), "글자는 답이 아니다 (y·ㅛ도)");
        }
        assert!(s.input.is_empty(), "답 창에서는 글자를 입력창에 넣지 않는다");
        assert!(press(&mut s, key(KeyCode::Enter)).is_empty(), "글자 바로 뒤 Enter는 무시");
        let e = press(&mut s, key(KeyCode::Down));
        assert!(e.is_empty());
        let e = press(&mut s, key(KeyCode::Enter));
        assert!(matches!(&e[..], [Effect::RespondPermission { option_id, .. }] if option_id == "allow_session"), "{e:?}");

        let mut s = fresh();
        typing(&mut s, "쓰는 중");
        up_to_first_permission(&mut s);
        assert_eq!(s.focus, WinName::INPUT, "쓰던 글이 있으면 포커스를 뺏지 않는다");
        press(&mut s, key(KeyCode::Tab));
        assert_eq!(s.focus, WinName::PERMISSION, "Tab 한 번에 답 창 (입력창 다음이 답 창)");
        let e = press(&mut s, key(KeyCode::Char('3')));
        assert!(matches!(&e[..], [Effect::RespondPermission { option_id, .. }] if option_id == "reject"), "{e:?}");
        press(&mut s, key(KeyCode::Esc));
        assert_eq!(s.focus, WinName::INPUT, "Esc로 원래 영역에");
        assert_eq!(s.input.text(), "쓰는 중");
    }

    #[test]
    fn theme_pick_previews_keeps_and_reverts() {
        use crate::theme::current;
        let mut s = fresh();
        s.md_cache.insert(0, (1, 1, vec![]));
        s.handle(Action::ThemePick);
        let l = s.list.as_ref().expect("테마 고르기 창");
        assert_eq!(l.rows.iter().map(|r| r.cells[1].as_str()).collect::<Vec<_>>(), ["terminal", "catppuccin-latte", "catppuccin-mocha"]);
        assert_eq!(l.rows[0].cells[2], "터미널 색을 따른다 (ANSI 16색) · 지금 테마");
        assert_eq!((l.rows[1].cells[0].as_str(), l.rows[1].cells[2].as_str()), ("플러그인 porchr-code.theme", "밝은 바탕"));
        assert_eq!(l.picker.cursor, 0, "커서는 지금 테마에서");
        // ↓: 커서 줄의 테마를 바로 입혀 본다 (그린 Markdown은 다시 그린다)
        press(&mut s, key(KeyCode::Down));
        assert_eq!(current().name, "catppuccin-latte");
        assert!(s.md_cache.is_empty());
        press(&mut s, key(KeyCode::Down));
        assert_eq!(current().name, "catppuccin-mocha");
        // Esc: 원래 테마로
        press(&mut s, key(KeyCode::Esc));
        assert!(s.list.is_none());
        assert_eq!(current().name, "terminal");
        // 글자로 거르면 걸러진 첫 줄을 입혀 보고, Enter로 정하면 알린다
        s.handle(Action::ThemePick);
        typing(&mut s, "mocha");
        assert_eq!(current().name, "catppuccin-mocha");
        press(&mut s, key(KeyCode::Enter));
        assert!(s.list.is_none());
        assert_eq!(current().name, "catppuccin-mocha");
        assert!(s.notice.as_ref().is_some_and(|(n, _)| n.contains("[ui] theme = \"catppuccin-mocha\"")), "{:?}", s.notice);
        // 다시 열면 커서는 지금 테마. 그대로 Enter는 알리지 않는다
        s.handle(Action::ThemePick);
        assert_eq!(s.list.as_ref().unwrap().picker.cursor, 2);
        s.notice = None;
        press(&mut s, key(KeyCode::Enter));
        assert!(s.notice.is_none());
        // 세션을 바꿔도 테마 목록은 따라간다
        let st = s.for_session(&crate::sessions::tests::info("t", porchr_proto::SessionState::Idle, 2, 2));
        assert_eq!(st.themes.entries.len(), 3);
        crate::theme::set_current(crate::theme::test_terminal());
    }

    #[test]
    fn version_gap_follows_session_switch() {
        let mut s = fresh();
        s.core_gap = porchr_client::VersionGap::of("0.1.0", "0.1.1");
        let st = s.for_session(&crate::sessions::tests::info("t", porchr_proto::SessionState::Idle, 2, 2));
        assert_eq!(st.core_gap, porchr_client::VersionGap::of("0.1.0", "0.1.1"), "세션과 상관없는 것이라 따라간다 (검토 U4)");
    }

    #[test]
    fn keys_for_sessions() {
        use crate::sessions::tests::{info, perm};
        let mut s = fresh();
        assert_eq!(press(&mut s, ctrl('g')), vec![], "답 대기 세션이 없으면 알리기만");
        assert!(s.notice.is_some());
        let mut other = info("other", porchr_proto::SessionState::AwaitingPermission, 2, 2);
        other.pending_permissions.push(perm("r"));
        s.sessions.set_all(vec![info("s", porchr_proto::SessionState::Idle, 1, 1), other]);
        assert_eq!(press(&mut s, ctrl('g')), vec![Effect::SwitchSession("other".into())], "Ctrl+G 답 대기 세션으로");
        press(&mut s, ctrl('o'));
        assert!(s.picker.is_some(), "Ctrl+O 고르기 창");
        typing(&mut s, "x");
        assert!(s.input.is_empty(), "고르기 창이 열려 있으면 글자는 거르기에 간다");
        press(&mut s, key(KeyCode::Esc));
        assert!(s.picker.is_none());
        press(&mut s, ctrl('t'));
        assert!(s.tree.open && s.focus == WinName::TREE, "Ctrl+T 세션 트리 (열면 트리로)");
    }

    #[test]
    fn builtin_keymap_list_history_and_session_switch() {
        use crate::sessions::tests::info;
        let mut s = fresh();
        assert_eq!(s.key_name(Action::Cancel), Some("Ctrl+X"), "내장 키맵이면 내장 키로 안내");
        assert_eq!(s.hint(Action::Quit, "나가기"), " (Ctrl+Q 나가기)");
        s.handle(Action::KeymapList);
        assert!(s.list.as_ref().unwrap().rows.iter().any(|r| r.cells == ["어디서나", "Ctrl+Q", "나가기"]));
        typing(&mut s, "x");
        assert!(s.input.is_empty(), "목록 창이 열려 있으면 글자는 거르기에 간다");
        press(&mut s, key(KeyCode::Esc));
        assert!(s.list.is_none());
        for i in 0..250 {
            s.notify(format!("알림 {i}"));
        }
        assert_eq!(s.history.len(), 200, "지난 알림은 200개까지");
        assert_eq!(s.live_notices(3), vec!["알림 249", "알림 248", "알림 247"], "알림 창은 새것 세 개");
        // 세션을 바꾸면 바로 전 세션과 알림을 가져간다
        s.sessions.set_all(vec![info("s", porchr_proto::SessionState::Idle, 1, 1), info("t", porchr_proto::SessionState::Idle, 2, 2)]);
        let t = s.sessions.get("t").unwrap().clone();
        let next = s.for_session(&t);
        assert_eq!(next.prev_session.as_deref(), Some("s"));
        assert_eq!(next.history.len(), 200);
        assert_eq!(next.key_name(Action::Cancel), Some("Ctrl+X"));
    }

    #[test]
    fn session_switch_keeps_drafts_per_session_and_one_register() {
        // 점검 A 2026-11-09: 세션을 바꾸면 쓰던 글이 사라졌고, `p`가 시스템 클립보드를 읽지 않았다
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        fn clip() -> Option<String> {
            Some("다른 앱에서 복사한 글".into())
        }
        let mut s = fresh();
        s.clipboard = true;
        s.clip_read = Some(clip);
        s.sessions.set_all(vec![info("s", Idle, 1, 1), info("t", Idle, 2, 2)]);
        let (si, ti) = (s.sessions.get("s").unwrap().clone(), s.sessions.get("t").unwrap().clone());
        typing(&mut s, "s에서 쓰던 글");
        s.register = Register::chars("s에서 복사한 글".into());
        // 처음 가는 세션은 빈 입력창, 레지스터·클립보드는 그대로
        let mut t = s.for_session(&ti);
        assert!(t.input.is_empty());
        assert_eq!(t.register.text, "s에서 복사한 글");
        assert!(t.clipboard && t.clip_read.is_some());
        assert_eq!(t.paste_source().text, "다른 앱에서 복사한 글", "다른 앱에서 복사한 것이 먼저 (세션을 바꿔도)");
        typing(&mut t, "t 글");
        // 돌아오면 그 세션에서 쓰던 글과 커서가 되살아난다
        let mut back = t.for_session(&si);
        assert_eq!(back.input.text(), "s에서 쓰던 글");
        assert_eq!(back.input.cursor(), "s에서 쓰던 글".len());
        assert_eq!(back.register.text, "s에서 복사한 글");
        typing(&mut back, "!");
        let again = back.for_session(&ti);
        assert_eq!(again.input.text(), "t 글");
        assert_eq!(again.other_inputs.get("s").map(|(i, _)| i.text()), Some("s에서 쓰던 글!"));
    }

    #[test]
    fn removed_session_drops_its_draft() {
        // 검토 R4: 지운 세션의 쓰던 글이 남았다
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut s = fresh();
        s.sessions.set_all(vec![info("s", Idle, 1, 1), info("t", Idle, 2, 2)]);
        typing(&mut s, "s 글");
        let mut t = s.for_session(&info("t", Idle, 2, 2));
        assert!(t.other_inputs.contains_key("s"));
        t.remove_session("s");
        assert!(!t.other_inputs.contains_key("s"));
    }

    #[test]
    fn block_moves_become_row_moves_in_the_ask_window() {
        let mut s = fresh();
        up_to_first_permission(&mut s);
        s.handle(Action::BlockNext);
        s.handle(Action::BlockNext);
        assert_eq!(s.ask.as_ref().unwrap().cursor, 2, "j/k(block.next/prev)도 답 창에서는 줄 이동");
        assert!(matches!(s.handle(Action::PermissionDeny), Some(Effect::RespondPermission { option_id, .. }) if option_id == "reject"));
        s.handle(Action::FocusInput);
        s.handle(Action::AskFocus);
        assert_eq!(s.focus, WinName::PERMISSION);
    }

    #[test]
    fn focus_returns_after_permission_resolved() {
        let mut s = fresh();
        let evs = fixture("permission");
        let resolved = evs.iter().position(|e| e.kind == "permission_resolved").unwrap();
        for ev in &evs[..resolved] {
            s.apply_event(ev);
        }
        assert_eq!(s.focus, WinName::PERMISSION);
        s.apply_event(&evs[resolved]);
        assert_eq!(s.focus, WinName::INPUT, "답하고 나면 원래 영역으로");
        assert!(!s.apply_event(&evs[resolved]), "이미 본 이벤트");
    }

    #[test]
    fn submit_is_refused_while_turn_runs() {
        let mut s = fresh();
        up_to_first_permission(&mut s);
        press(&mut s, key(KeyCode::Esc));
        typing(&mut s, "다음 질문");
        assert_eq!(s.handle_key(&key(KeyCode::Enter)), None);
        assert!(s.notice.is_some());
        assert_eq!(s.input.text(), "다음 질문", "보내지 못한 글은 남는다");
    }

    #[test]
    fn transcript_navigation_and_toggle() {
        let mut s = UiState::new("s".into(), "/".into(), None);
        for ev in fixture("permission") {
            s.apply_event(&ev);
        }
        s.handle_key(&key(KeyCode::Tab));
        assert_eq!(s.focus, WinName::TRANSCRIPT);
        let last = s.transcript.items.len() - 1;
        assert_eq!(s.selected, last);
        s.handle_key(&key(KeyCode::Home));
        assert_eq!(s.selected, 0);
        let tool = s.transcript.items.iter().position(|i| matches!(i, crate::model::Item::Tool(_))).unwrap();
        s.selected = tool;
        s.handle_key(&key(KeyCode::Enter));
        assert!(matches!(&s.transcript.items[tool], crate::model::Item::Tool(t) if !t.collapsed));
    }

    #[test]
    fn where_to_go_after_the_current_session_is_removed() {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut s = fresh();
        s.sessions.set_all(vec![info("s", Idle, 1, 1), info("old", Idle, 2, 50), info("recent", Idle, 3, 90), info("prev", Idle, 4, 10)]);
        s.prev_session = Some("prev".into());
        assert_eq!(s.next_after_removal().as_deref(), Some("prev"), "바로 전 세션이 먼저");
        s.remove_session("prev");
        assert_eq!(s.prev_session, None, "지운 세션은 바로 전 세션에서도 뺀다");
        assert_eq!(s.next_after_removal().as_deref(), Some("recent"), "그다음은 가장 최근에 움직인 세션");
        s.remove_session("recent");
        s.remove_session("old");
        assert_eq!(s.next_after_removal(), None, "남은 것이 없으면 새 세션");
    }

    #[test]
    fn builtin_ctrl_f_opens_the_session_search_window_which_takes_every_key() {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut s = fresh();
        s.sessions.set_all(vec![info("s", Idle, 1, 1), info("t", Idle, 2, 2)]);
        press(&mut s, ctrl('f'));
        assert!(s.search_all.open, "내장 Ctrl+F로 세션 찾기 창");
        typing(&mut s, "코끼리");
        assert_eq!(s.search_all.query(), "코끼리", "글자는 찾기 창으로");
        assert!(s.input.is_empty(), "입력창에는 가지 않는다");
        assert!(press(&mut s, ctrl('t')).is_empty(), "Ctrl+T는 트리가 아니라 범위");
        assert!(!s.tree.open);
        assert_eq!(s.search_all.scope, crate::search_all::Scope::Here);
        press(&mut s, key(KeyCode::Esc));
        assert!(!s.search_all.open, "Esc로 닫는다");
        assert_eq!(s.focus, WinName::INPUT, "창을 닫으면 원래 창");
        // 세션을 바꿔도 말·범위는 남는다
        let t = s.for_session(&info("t", Idle, 2, 2));
        assert_eq!(t.search_all.query(), "코끼리");
        assert_eq!(t.search_all.scope, crate::search_all::Scope::Here);
    }

    #[test]
    fn builtin_tree_keys_and_focus_returns() {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut s = fresh();
        s.sessions.set_all(vec![info("s", Idle, 1, 1), info("t", Idle, 2, 2)]);
        press(&mut s, ctrl('t'));
        assert_eq!(s.focus, WinName::TREE);
        // 줄: [/w], t, s (최근에 만든 것이 위). 커서는 지금 세션 s
        press(&mut s, key(KeyCode::Up));
        assert_eq!(press(&mut s, key(KeyCode::Enter)), vec![Effect::SwitchSession("t".into())], "Enter 그 세션으로");
        assert_eq!(s.focus, WinName::INPUT, "트리에 오기 전 창으로");
        press(&mut s, key(KeyCode::BackTab));
        assert_eq!(s.focus, WinName::TREE, "Tab 순서에 트리가 들어 있다 (입력창 → 대화 → 트리)");
        assert!(press(&mut s, key(KeyCode::Delete)).is_empty());
        assert!(s.confirm.is_some(), "Del은 확인 창");
        assert!(press(&mut s, key(KeyCode::Char('ㅜ'))).is_empty() && s.confirm.is_none(), "한글 상태의 ㅜ도 아니오");
        press(&mut s, key(KeyCode::Delete));
        assert_eq!(press(&mut s, key(KeyCode::Char('ㅛ'))), vec![Effect::DeleteSessions(vec!["t".into()])], "ㅛ도 예");
        press(&mut s, key(KeyCode::Esc));
        assert_eq!(s.focus, WinName::INPUT, "트리의 Esc는 입력창");
        // 답 창에서 Esc로 돌아갈 창이 트리인데 그사이 트리를 닫았으면 대화 창으로
        assert_eq!(s.handle(Action::WindowLeft), None, "트리가 열려 있으면 왼쪽은 트리");
        assert_eq!(s.focus, WinName::TREE);
        up_to_first_permission(&mut s);
        assert_eq!(s.focus, WinName::PERMISSION);
        s.tree.open = false;
        press(&mut s, key(KeyCode::Esc));
        assert_eq!(s.focus, WinName::TRANSCRIPT);
        // 트리 동작은 트리에 있을 때만
        s.handle(Action::TreeDelete);
        assert!(s.confirm.is_none());
    }

    /// sub 만들기 (로드맵 P4-1): 지금 세션이 main이면 그 아래, sub면 그 main 아래. 폴더는 지금 세션의 폴더. 트리 s는 커서 줄의 main
    #[test]
    fn new_sub_goes_under_the_current_main() {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut s = fresh();
        let sub = porchr_proto::SessionInfo { cwd: "/w/deep".into(), parent_session_id: Some("m".into()), ..info("s", Idle, 2, 2) };
        s.sessions.set_all(vec![info("m", Idle, 1, 1), sub, info("o", Idle, 3, 3)]);
        assert_eq!(s.handle(Action::NewSubSession), Some(Effect::NewSubSession { parent: "m".into(), cwd: "/w/deep".into() }), "sub면 그 main 아래, 지금 폴더");
        s.session_id = "m".into();
        assert_eq!(s.handle(Action::NewSubSession), Some(Effect::NewSubSession { parent: "m".into(), cwd: "/w".into() }));
        // 트리: 커서 줄의 main (sub 줄이면 그 main), 폴더 줄은 알리기만
        s.open_tree();
        s.set_focus(WinName::TREE);
        // 줄: [/w], o, m, s
        assert_eq!(s.handle(Action::TreeNewSub), Some(Effect::NewSubSession { parent: "m".into(), cwd: "/w".into() }));
        s.handle(Action::TreeDown);
        assert_eq!(s.handle(Action::TreeNewSub), Some(Effect::NewSubSession { parent: "m".into(), cwd: "/w".into() }), "sub 줄이면 그 main");
        s.handle(Action::TreeFirst);
        s.handle(Action::TreeDown);
        assert_eq!(s.handle(Action::TreeNewSub), Some(Effect::NewSubSession { parent: "o".into(), cwd: "/w".into() }), "sub가 없는 main도");
        s.handle(Action::TreeFirst);
        assert_eq!(s.handle(Action::TreeNewSub), None, "폴더 줄");
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("main 줄")), "{:?}", s.notice);
    }

    /// fork (로드맵 U-d2, ADR-0038 결정 5): `session.fork`는 지금 세션, 트리 `tree.fork`(porchr-nvim `c`)는 커서 줄 세션 (폴더 줄은 알리기만, 트리 밖에서는 아무것도)
    #[test]
    fn fork_the_current_or_the_cursor_session() {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut s = fresh();
        s.sessions.set_all(vec![info("s", Idle, 1, 1), info("o", Idle, 2, 2)]);
        assert_eq!(s.handle(Action::SessionFork), Some(Effect::ForkSession { session_id: "s".into(), then_prompt: None }));
        assert_eq!(s.handle(Action::TreeFork), None, "트리 밖에서는 트리 동작을 하지 않는다");
        s.open_tree();
        s.set_focus(WinName::TREE);
        assert_eq!(s.handle(Action::TreeFork), Some(Effect::ForkSession { session_id: "s".into(), then_prompt: None }), "커서 줄 세션 (처음엔 지금 세션)");
        s.handle(Action::TreeFirst);
        assert_eq!(s.handle(Action::TreeFork), None, "폴더 줄");
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("세션 줄")), "{:?}", s.notice);
        assert_eq!(s.handle(Action::SessionAdopt), Some(Effect::LoadAgentSessions("claude".into())), "이어받기 창");
        assert!(s.adopt.is_some());
        assert_eq!(press(&mut s, key(KeyCode::Char('x'))), vec![], "열려 있으면 글자는 창으로");
        assert!(s.input.is_empty());
        press(&mut s, key(KeyCode::Esc));
        assert!(s.adopt.is_none(), "Esc로 닫는다");
    }

    #[test]
    fn folder_window_takes_every_key_first_and_its_answer_is_a_new_session() {
        let mut s = fresh();
        assert!(matches!(crate::keymap::default_key(WinName::INPUT, &ctrl('n'), true), KeyResult::Action(Action::NewSession)), "내장 Ctrl+N은 그대로 (지금 폴더에 바로)");
        assert_eq!(s.handle(Action::NewSessionFolder), None);
        assert!(s.folder_pick.is_some());
        for c in "/".chars() {
            assert_eq!(press(&mut s, key(KeyCode::Char(c))), vec![], "글자는 창으로 (입력창으로 가지 않는다)");
        }
        assert!(s.input.is_empty());
        assert!(s.folder_paste("x"), "열려 있으면 붙여 넣은 글을 받는다");
        press(&mut s, ctrl('c'));
        press(&mut s, key(KeyCode::Char('/')));
        assert_eq!(press(&mut s, key(KeyCode::Enter)), vec![Effect::NewSession(Some("/".into()))]);
        assert!(s.folder_pick.is_none());
        assert!(!s.folder_paste("x"), "닫혀 있으면 받지 않는다 (입력창으로 간다)");
        // 없는 폴더: 알리고 창은 남는다
        s.handle(Action::NewSessionFolder);
        s.folder_paste("/porchr-no-such-folder-5b");
        assert_eq!(press(&mut s, key(KeyCode::Enter)), vec![]);
        assert!(s.folder_pick.is_some());
        assert!(s.history.last().map(|n| &n.msg).is_some_and(|m| m.contains("만들지 않는다")), "{:?}", s.history.last());
        press(&mut s, key(KeyCode::Esc));
        assert!(s.folder_pick.is_none());
    }

    #[test]
    fn setup_window_takes_every_key_first_and_its_answer_is_an_effect() {
        let mut s = fresh();
        assert_eq!(s.handle(Action::SetupPermission), Some(Effect::SetupOpen), "동작은 코어에 물어서 연다");
        s.setup.show(crate::setup::tests::info(None), true);
        typing(&mut s, "ab");
        assert!(s.input.is_empty(), "창이 열려 있으면 글자는 입력창에 가지 않는다");
        assert!(press(&mut s, key(KeyCode::Enter)).is_empty(), "고르지 않은 Enter는 아무것도 하지 않는다");
        press(&mut s, key(KeyCode::Char('3')));
        assert_eq!(press(&mut s, key(KeyCode::Enter)), vec![Effect::SetupSet("claude".into(), "bypass".into())]);
        assert!(!s.setup.open);
        assert!(press(&mut s, ctrl('f')).is_empty() && s.search_all.open, "닫힌 뒤에는 원래 키");
    }
}
