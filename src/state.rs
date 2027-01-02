//! 화면과 상관없는 UI 상태. 키를 받으면 상태를 바꾸고, 코어에 보낼 일(Effect)이 있으면 돌려준다.
//! 코어 호출은 app.rs가 한다. 그래서 이 파일은 코어 없이 시험할 수 있다.

use crate::ask::{AskState, Outcome, SETTLE};
use crate::body::Body;
use crate::edit::{Cmd, Motion, Operator, Register, TextObj, VisualKind};
use crate::input::TextInput;
use crate::keymap::{default_key, Action, Bind, KeyResult, WinName};
use crate::model::{Ask, Cover, Item, Transcript};
use crate::overlay::{Confirm, ConfirmOutcome, WhichKey};
use crate::sessions::Sessions;
use porchr_proto::{ElicitationAction, ElicitationValue, PermissionOptionKind, RawEvent};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// 알림 창에 떠 있는 시간
pub const NOTICE_TTL: Duration = Duration::from_secs(5);
/// 오류 알림은 더 오래 보인다 (읽기 전에 사라지지 않게)
pub const ERROR_TTL: Duration = Duration::from_secs(8);

/// 알림 수준 (nvim `vim.log.levels`·snacks.notifier와 같은 갈래). `Debug`는 알림 창에 뜨지 않고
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
    /// 번호 (1부터, 세션을 바꿔도 이어 센다: 지난 알림이 따라간다). 알림 창 플러그인이 맡는다 (`porchr.notify.claim`)
    pub id: u64,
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

/// 새 세션에 고른 것 (`session.new`의 인자). 고르지 않은 칸은 없다: 코어가 설정대로 정한다
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewPick {
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// 데스크톱 알림·벨 (`porchr.desktop_notify(title, body)`): 방법은 `[ui] notify`, tmux 안이면 감싸서
    DesktopNotify { title: String, body: String },
    /// 플러그인 콜백을 부른다 (`porchr.action(name, args, fn)`: 그 동작의 일이 다 돈 뒤, `porchr.fetch`: 코어의 답)
    PluginCallback { id: u64, ok: bool, value: Option<serde_json::Value> },
    /// 플러그인이 코어에 묻는 읽기 (`porchr.fetch`, 이름은 엔진이 정한다). 답은 `PluginCallback`으로
    Fetch { name: String, args: serde_json::Value, id: u64 },
    Prompt(String),
    /// 입력창의 앞 보낸 글을 불러오려고 코어에 목록을 묻는다 (`prompt_history.list`, porchr#26). 답은 그 세션일 때만 쓴다
    LoadPromptHistory { session_id: String },
    /// 구독 사용량을 코어에서 다시 읽는다 (`usage.get`)
    LoadUsage,
    /// 에이전트의 화면 청에 답한다 (`ui.respond`, agentui.rs)
    RespondUi(porchr_proto::UiRespondParams),
    /// 코어가 이 연결의 목록 알림을 버렸다 (`changes.missed`): 세션 목록·흐름·폴더 차례·처음 실행 답·사용량·에이전트 상태·Pinned를 다시 읽는다
    ReloadLists,
    /// 주소·경로를 여는 프로그램으로 연다 (`gx`, macOS `open`, 그 밖은 `xdg-open`)
    Open(String),
    /// 권한 요청에 답한다 (고른 답, 거절이면 에이전트에게 보여 줄 말)
    RespondPermission { request_id: String, option_id: String, message: Option<String> },
    /// 에이전트의 질문에 답한다
    RespondQuestion { request_id: String, action: ElicitationAction, content: BTreeMap<String, ElicitationValue> },
    Cancel,
    /// 새 세션을 만들고 그리로 간다. 폴더가 없으면 지금 세션의 폴더
    NewSession(Option<String>),
    /// 고른 에이전트·모델·effort·권한 모드로 새 세션 (`session.new`의 인자)
    NewPickedSession { pick: NewPick, cwd: Option<String> },
    /// 이 porchr-ui를 켤 때 읽은 ui-snapshot을 되살린다 (porchr#79, snapshot.rs): 탭·window 나눔·buffer 목록·트리 열림·지금 탭과 window. 묻지 않는다
    RestoreSnapshot,
    /// 이 main 아래에 sub 세션을 만들고 그리로 간다. 권한 모드는 코어가 부모 것으로 정한다
    NewSubSession { parent: String, cwd: String },
    /// 다른 세션으로 바꾼다 (고르기 창, 답 대기 세션으로 이동). 세션을 보이는 window가 그 세션으로, 없으면 지금 window가 (porchr#46)
    SwitchSession(String),
    /// buffer·window 동작이 탭을 바꿨고 지금 세션이 바뀌었다: 그 세션에 붙기만 하고 (탭은 그대로) 포커스를 그 window로 (porchr#46)
    AttachSession { id: String, focus: Option<WinName> },
    /// 세션들을 지운다 (`session.delete`). 지금 세션이 들어 있으면 다른 세션으로 간다. main이면 그 sub도 같이
    DeleteSessions(Vec<String>),
    /// 세션들을 지우되 main의 sub는 남겨 main으로 올린다 (`children: orphan`)
    DeleteSessionsKeepSubs(Vec<String>),
    /// 세션의 에이전트 프로세스만 닫는다 (`session.close`): 기록은 남고 다음 글이 다시 띄운다 (close_agent.rs)
    CloseAgent(String),
    /// 휴지통에 하는 일 (`trash.restore`·`trash.empty`, 뒤에서, trash_api.rs). `cb`: 답을 받을 플러그인 콜백
    Trash { job: crate::trash_api::Job, cb: Option<u64> },
    /// 트리 차례: 세션 둘·폴더 둘의 자리를 맞바꾼다 (`session.reorder`·`folder.reorder`)
    ReorderSession { session_id: String, with: String },
    ReorderFolder { cwd: String, with: String },
    /// 세션 이름을 바꾼다 (`session.rename`). None이면 자동 이름으로
    RenameSession { session_id: String, title: Option<String> },
    /// 지금 보던 세션이 (다른 곳에서) 지워졌다: 바로 전 세션 → 가장 최근 세션 → 새 세션으로 간다
    LeaveRemoved,
    /// 코어가 없으면 띄우고 다시 붙는다
    Reconnect,
    /// 플러그인을 다시 찾고 새 Lua 상태로 다시 읽는다 (`porchr.reload()`, 처음 실행 창의 조작 고르기)
    ReloadPlugins,
    /// porchr-ui 가장자리에서 더 가면 tmux 패인으로 (`tmux select-pane -L/-D/-U/-R`)
    TmuxPane(char),
    /// 시스템 클립보드에 넣는다 (y d c x, `porchr.opt.clipboard = "unnamedplus"`일 때. app.rs가 pbcopy나 OSC 52로)
    Copy(String),
    /// 입력창 글을 `$EDITOR`로 편집한다. main.rs가 화면을 넘겨주고, 끝나면 `set_input_from_editor`
    OpenEditor,
    /// 세션의 agent spec을 바꾼다 (`session.spec.set`, 동작 `session.spec.set`): 코어가 에이전트에 보내고 답할 때까지 뒤에서 기다린다.
    /// `cb`: 플러그인 콜백 (코어의 답 `{spec, delivery, reported, permission_mode}`, 거절이면 ok = false와 코어 글)
    SpecSet { session_id: String, model: Option<String>, effort: Option<String>, permission_mode: Option<String>, cb: Option<u64> },
    /// 에이전트 CLI의 로그인 (`agent.login`): main.rs가 화면을 넘겨 `porchr login --agent <에이전트>`를 돌리고 Enter를 기다렸다가 되찾는다
    AgentLogin { agent: String },
    /// 클립보드 그림을 뒤에서 읽는다 (`input.paste_image`, attach.rs). 다 읽으면 그 세션의 입력창에 붙인다 (`UiState::attach_clip`)
    ReadClipboardImage,
    /// 파일을 `$EDITOR`로 연다 (흐름의 보고 파일). 에디터가 0으로 끝나면 `then`을 한다 (흐름의 문: 고쳐서 승인)
    EditFile { path: String, then: Option<Box<Effect>> },
    /// 처음 실행 창을 연다: 코어 `setup.get`을 읽고 `setup.show`. 사용자가 누른 키·마우스로 부른 동작인가
    /// (아니면 보인 뒤 잠깐 답을 받지 않는다: setup_api.rs)
    SetupOpen(bool),
    /// 처음 실행 창의 답을 남긴다 (`setup.set`): (에이전트, manual|auto|bypass)
    SetupSet(String, String),
    /// 처음 실행 창의 조작 고르기 쪽을 연다 (동작 `setup.keymap`): 사용자 키·마우스로 불렀나
    SetupKeymapOpen(bool),
    /// 조작 고르기의 답을 남기고(`setup.keymap.set`) 지금 읽은 것과 다르면 플러그인을 다시 읽는다. `chain`: 그 뒤 권한 모드 쪽 (켤 때의 처음 실행)
    SetupKeymapSet { name: String, chain: bool },
    /// 켤 때의 처음 실행에서 조작 고르기 쪽을 Esc로 닫았다: 권한 모드 쪽을 연다
    SetupChain,
    /// 보던 세션(`from`)에서 `/clear`로 새 세션(`to`)이 열렸다: 그리로 옮겨 간다. 쓰던 글도 같이. `from`이 지금 세션이 아니면(다른 window가
    /// 보이던 세션, porchr#52) 그 세션을 보이던 window만 따라간다
    FollowCleared { from: String, to: String },
    /// 보던 세션(흐름의 단계)이 다음 단계로 넘어갔다: 다음 단계 세션으로 옮겨 간다. 쓰던 글은 앞 단계 세션에 남는다. 앞 단계가 지금 세션이
    /// 아니면 `FollowCleared`와 같다
    FollowFlow(Box<porchr_proto::FlowHandoff>),
    /// 흐름을 직접 넘긴다 (`flow.handoff`). 입력창의 글이 보고였으면 넘긴 뒤 입력창을 비운다
    FlowHandoff { report: String, from_input: bool },
    /// 흐름을 끝낸다 (`flow.end`, 엔진 동작 `flow.end`). `reopen`이면 다시 연다
    FlowEnd { flow_id: String, reopen: bool },
    /// `@경로` 파일 후보를 코어에 묻는다 (`session.file_suggestions`). 답은 뒤에서 와서 `file_suggestions_received`로
    FileSuggestions(String),
    /// 권한 모드를 다음 것으로 (`session.permission_mode.set`, Shift+Tab). 답은 뒤에서 온다
    PermissionModeNext,
    /// 에이전트 세션을 이어받는다 (`session.adopt`, 뒤에서: 앞 대화를 받을 때까지 30초까지 걸린다, adopt_api.rs: 화면 플러그인의
    /// `session.adopt_id`와 충돌 창의 다시·fork). `key`는 id나 이름, `label`은 보이는 이름, `cb`는 답을 받을 플러그인 콜백,
    /// `fork`면 원래 세션은 그대로 두고 fork해서, `cwd`는 기록을 읽지 못했을 때 그 세션의 시작 폴더로 줄 폴더
    Adopt { agent: String, key: String, label: String, fork: bool, cwd: Option<String>, cb: Option<u64> },
    /// 세션을 fork하고 새 세션으로 간다 (`session.fork`). `then_prompt`: 그 글을 새 세션에 보낸다
    /// (이어 가기가 막혀 충돌 창에서 fork를 골랐다: 보내려던 글. 앞 세션의 입력창은 비운다)
    ForkSession { session_id: String, then_prompt: Option<String> },
    /// porchr-ui를 닫는다: 코어에 묻고(`core.on_ui_quit`) 설정 `[core] on_ui_quit`대로 (quit.rs). `stop`이고 도는 턴이 있으면 확인 창
    Quit,
    /// 코어에 다시 묻고 여전히 `stop`이면 코어도 끄고(`core.shutdown`) 닫는다 (quit.rs: `stop` 확인 창의 예)
    QuitStop,
    /// 물을 것·끌 것을 다 했다: 닫는다 (app.rs가 뒤에서 한 닫기의 끝)
    QuitNow,
}

/// 연산자가 다룰 곳 (연산자 뒤에 누른 키)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpTarget {
    Motion(Motion),
    TextObj(TextObj),
    /// 연산자를 두 번 (`dd` `cc` `yy`): 지금 줄부터 count줄
    Lines,
    /// 연산자 뒤 `v`(false)·`V`(true) + 이동 (`dvj`)
    Forced(Motion, bool),
    /// 연산자 뒤 `Ctrl+v` + 이동: 지금 자리와 간 자리를 모서리로 한 블록 (`d<C-v>2j`)
    Block(Motion),
}

/// 코어와 프로토콜 버전이 맞지 않을 때. 알리고 계속 돈다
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
    /// 본문(대화 창) 읽기 전용 버퍼 (body.rs). 그릴 때마다 view가 다시 만든다
    pub body: Body,
    pub notice: Option<(String, Instant)>,
    pub connected: bool,
    pub compat: Option<CompatWarning>,
    /// 에이전트마다 가장 최근 구독 사용량 (`usage.get`·`usage.changed`). 세션과 상관없다
    pub usage: crate::usage::Usage,
    /// 에이전트 CLI의 상태 (`agents.get`·`agents.changed`, `porchr.agents()`)
    pub agents: crate::agents::Agents,
    /// 설정 파일 `[[pinned]]`의 이름 붙인 spec, 적은 차례 (`pinned.get`·`pinned.changed`, `porchr.pinned()`). 옛 코어면 빈 목록
    pub pinned: Vec<porchr_proto::rpc::PinnedSpec>,
    /// 마지막으로 읽은 휴지통 (`porchr.fetch("trash")`, 영구히 지우는 확인 창의 이름·수·크기). 바꾼 뒤에는 비운다 (다시 읽을 때까지 모른다)
    pub trash: Option<porchr_proto::rpc::TrashListResult>,
    /// 도는 코어와 깐 porchr의 버전이 다르다 (업그레이드는 도는 코어를 건드리지 않는다). 진행 줄에 늘 보인다 (`porchr.status().core_gap`)
    pub core_gap: Option<porchr_client::VersionGap>,
    /// 답 창으로 옮기기 전의 영역. 답하고 나면 여기로 돌아간다
    pub(crate) prev_focus: WinName,
    /// 답 창 (맨 앞의 권한 요청·질문). 없으면 기다리는 것이 없다
    pub ask: Option<AskState>,
    /// 맨 앞 요청이 흐름의 문이면 그 보고 파일의 지금 글 (경로, 글). 승인하기 전에 고치면 그 글이 넘어가서 답 창이 보여 준다.
    /// 문이 뜰 때, 0.5초마다(tick), `$EDITOR`에서 돌아올 때 다시 읽는다
    pub gate_file: Option<(String, String)>,
    /// 답 창이 뜬 뒤 확정을 받지 않는 시간 (시험은 0)
    pub ask_settle: Duration,
    /// 플러그인 답 창의 맡기·답을 받을 수 있나 (ask_api.rs). 플러그인 호스트와 같은 것을 가리킨다
    pub ask_gate: std::rc::Rc<std::cell::RefCell<crate::ask_api::Gate>>,
    /// 지난 그림에서 엔진의 최소판 답 고르기를 그렸다 (새로 뜨면 그때부터 확정을 받지 않는 시간을 잰다)
    pub ask_minimal_shown: bool,
    /// 모든 세션 (고르기 창, 곁 창, 다른 세션의 답 대기)
    pub sessions: Sessions,
    /// porchr-ui를 띄운 폴더 (`--cwd`, 실제 경로). 세션 트리 플러그인의 처음 보기 범위 (`porchr.state().launch_cwd`)
    pub launch_cwd: Option<String>,
    /// 엔진이 부를 화면 플러그인의 부품 동작 (이름, 인자, 없으면 알리지 않는다): `window.only`가 세션 트리를 닫는 `tree.close` 등.
    /// 플러그인 호스트가 다음 고리(`fire_ui`)에서 부른다
    pub component_calls: Vec<(String, serde_json::Value, bool)>,
    /// porchr가 맡는 슬래시 명령의 표 (`porchr.slash.register`, 화면 묶음이 알린다): 입력창에서 보낸 글이 이 명령이면 에이전트에 보내지 않는다
    pub slash_commands: Vec<crate::slash::SlashCommand>,
    /// 엔진이 부를 동작 (이름, 인자): 보낸 슬래시 명령이 맡긴 것. 플러그인 호스트가 그 키 안에서 `porchr.action`과 같은 차례로 부른다
    pub action_calls: Vec<(String, Option<serde_json::Value>)>,
    /// 코어의 세션 폴더들이 있는 곳 (세션 정보 창이 보인다). app이 정한다
    pub sessions_dir: Option<std::path::PathBuf>,
    /// 알림 설정 (`[ui] notify`·`notify_scope`·`notify_turn_end`): `porchr.state().notify`로 화면 플러그인이 읽는다
    pub notifier: crate::sessions::Notifier,
    /// 미리 보기(플러그인 `porchr.transcript.peek`): 대화 창이 보여 줄 블록 (막대). 입력창으로 가도 남는다.
    /// 대화 창에 들어가면(커서가 그 블록으로) 또는 보내면 지운다
    pub peek: Option<usize>,
    /// 대화 창에 있지 않을 때 맨 아래를 따라가나. 대화 창(또는 미리 보기)이 맨 아래가 아닌 곳을 보고 있었으면 false:
    /// 입력창으로 가도 그 자리를 지킨다 (nvim 창처럼). 보내면 다시 따라간다
    pub body_follow: bool,
    /// 확인 창 (열려 있으면 모든 키를 먼저 받는다)
    pub confirm: Option<Confirm>,
    /// 확인 창의 맡기·보였나 (confirm_api.rs): 플러그인 호스트와 같은 것을 가리킨다
    pub confirm_gate: std::rc::Rc<std::cell::RefCell<crate::confirm_api::Gate>>,
    /// 바뀌거나 닫힌(세션을 바꿨다) 확인 창의 콜백: 플러그인 호스트가 "하지 않았다"로 부른다
    pub confirm_dropped: Vec<u64>,
    /// 닫은 뒤 터미널에 남길 것 (quit.rs: 닫기 전에 물은 코어의 답, 코어를 껐나)
    pub(crate) quit_note: crate::quit::QuitNote,
    /// 닫으려고 코어에 묻거나 코어를 끄는 중이다 (quit.rs, app.rs가 뒤에서): 그사이 다시 닫기·다시 붙기는 하지 않는다
    pub(crate) quit_pending: bool,
    /// 알림의 맡기·보냈나 (notify_api.rs): 플러그인 호스트와 같은 것을 가리킨다
    pub notify_gate: std::rc::Rc<std::cell::RefCell<crate::notify_api::Gate>>,
    /// 자동완성 창·찾기 줄의 맡기 (pickers_api.rs): 플러그인 호스트와 같은 것을 가리킨다
    pub pick_gate: std::rc::Rc<std::cell::RefCell<crate::pickers_api::Gate>>,
    /// 자동완성 메뉴를 놓을 자리 (그리기 전 배치로 센다, view.rs `measure_panels`): 입력창 안 커서 칸·첫 줄인가·입력창 자리
    pub compl_anchor: Option<crate::pickers_api::Anchor>,
    /// 찾기 줄을 맡은 Lua 창 (그리는 동안만: 그 창의 터미널 커서를 쓴다)과 그 창이 놓은 터미널 커서
    pub cursor_win: Option<crate::wins::WinName>,
    pub cursor_win_at: Option<ratatui::layout::Position>,
    /// 창 저장소: 창마다 마지막으로 푼 자리와 보이는 곳 (wins.rs). 세션을 바꿔도 남는다
    pub wins: crate::wins::Wins,
    /// Lua 패널의 버퍼·창 저장소 (플러그인 API 3, panel.rs). 플러그인 호스트가 가진 것을 가리킨다 (`PluginHost::start`), 플러그인이 없으면 빈 것
    pub panels: std::rc::Rc<std::cell::RefCell<crate::panel::Panels>>,
    /// 대화 창 꾸미기 고리 (`porchr.transcript.decorate`, decor.rs). 플러그인 호스트가 가진 것을 가리킨다, 플러그인이 없으면 빈 것
    pub decor: std::rc::Rc<crate::decor::Decor>,
    /// 대화 창 링크의 OSC 8: 켰으면 view가 그린 프레임의 링크 칸을 여기 적고 백엔드가 읽는다 (hyperlink.rs)
    pub hyperlinks: Option<crate::hyperlink::Shared>,
    /// 플러그인이 놓은 그림 (`porchr.image`, image_api.rs). 플러그인 호스트가 가진 것을 가리킨다, 플러그인이 없으면 빈 것
    pub images: std::rc::Rc<std::cell::RefCell<crate::image_api::Images>>,
    /// 터미널 쪽 그림 상태 (graphics.rs): view가 프레임마다 바라는 그림을 넘기고 백엔드가 명령을 쓴다
    pub gfx: crate::graphics::Shared,
    /// 이 프레임에 창마다 그림을 놓은 칸 (view.rs `stamp_images`): 다 그린 뒤 덮이지 않은 칸만 보인다
    pub image_stamps: Vec<crate::view::ImageStamp>,
    /// 이 프레임에 지금 그리는 층 (붙은 창은 0, 떠 있는 Lua 창을 그릴 때마다 하나씩 는다): 위층이 다시 표식을 단 칸은 아래층 그림에서 빠진다
    pub stamp_layer: u32,
    /// 이 프레임에 붙은 창 그림에서 화면 배경에 뺀 자리 (view.rs `stamp_backgrounds`, 뒤에 그린 창 옆 칸도 이것을 뺀다)
    pub bg_holes: Vec<ratatui::layout::Rect>,
    /// 대화 창 그림 상자(`float`)를 놓은 대화 글 줄 (view.rs `transcript_rows`, boxflow.rs). 그릴 때 스크롤에 맞춰 칸 자리로
    pub flow_boxes: Vec<crate::boxflow::Placed>,
    /// 마지막 그림의 Lua 창 화면 줄 (마우스 누르기로 줄·조각을 찾는다)
    pub click_rows: Vec<crate::panel::ClickRow>,
    /// 마지막 그림의 창 자리 (그린 차례: 뒤가 위. 마우스가 누른 창을 찾는다)
    pub mouse_wins: Vec<(WinName, ratatui::layout::Rect)>,
    /// 엔진 창(대화 창·입력창)의 글 칸 자리 (마지막으로 그린 것: 마우스 칸 → 글 위치, mouse.rs)
    pub text_rects: Vec<(WinName, ratatui::layout::Rect)>,
    /// 마지막으로 푼 배치의 buffer 자리 (window 나눔이 차지한 곳, 나눔 줄과 window마다 비워 둔 칸까지): 키로 window 크기를 바꿀 때 쓴다
    pub buf_slot: ratatui::layout::Rect,
    /// 마우스 누르기·끌기 (여러 번 누르기, 끌어 고르기)
    pub mouse: crate::mouse::Mouse,
    /// 블록 단위 대화 창(모드 없는 조작)을 바퀴·끌기로 줄 단위로 넘겼다: 고른 블록이 다 보이게 맞추지 않는다 (키를 누르면 다시 맞춘다)
    pub wheel_free: bool,
    /// 마우스가 엔진 창의 커서를 놓았다: 키를 누를 때까지 scrolloff로 화면을 밀지 않는다 (가장자리 줄을 누르면 화면이 밀려 두 번 누르기의
    /// 둘째가 다른 줄에 닿지 않게, 끌어 넘길 때 한 줄씩)
    pub mouse_hold: bool,
    /// 블록 단위 대화 창에서 마우스로 누른 블록이다: 새 글을 따라갈 때 밀어내지 않는다 (바퀴·키가 풀린다)
    pub block_pinned: bool,
    /// 엔진 창(입력창·대화 창·답 창)의 자리 크기 (테두리 포함, 숨었으면 0): 그리기 전에 배치를 풀 때 적는다 (`on_ui("win")`)
    pub engine_sizes: Vec<(WinName, (u16, u16))>,
    /// 화면에 보이는 도는 글(`anim`)의 다음 칸 때 (그때 깨어나 다시 그린다)
    pub anim_due: Option<Instant>,
    /// 대화 창을 그릴 때 남긴 링크 칸과 그때의 칸 (그 뒤 떠 있는 창이 덮은 칸은 빼고 적는다, view.rs)
    pub link_cells: Vec<((u16, u16), std::sync::Arc<crate::hyperlink::LinkKey>, ratatui::buffer::Cell)>,
    /// 마지막 프레임에 보인 링크 칸 (떠 있는 창이 덮은 칸은 뺀 것, `[ui] hyperlinks`와 상관없이): 링크 칸 클릭을 연다 (mouse.rs, linkopen.rs)
    pub link_map: std::collections::HashMap<(u16, u16), std::sync::Arc<crate::hyperlink::LinkKey>>,
    /// 링크 칸의 어느 클릭을 여나 (켤 때 바깥 터미널로 정한다, linkopen.rs)
    pub link_term: crate::linkopen::Term,
    /// 그린 Markdown (블록 위치 → 글 길이, 폭, 줄). 글이 길어지거나 폭이 바뀌면 다시 그린다 (view.rs)
    pub md_cache: std::collections::HashMap<usize, (usize, usize, Vec<crate::wrap::ScreenRow>)>,
    /// 대화 창이 만든 줄 (view.rs `transcript_rows`: 줄을 만드는 데 쓰는 것이 그대로면 다시 쓴다). `md_cache`처럼 window마다
    pub rows_cache: crate::view::RowsCache,
    /// `md_cache`를 그린 때의 테마·이름표 판 (`theme::generation`, 바뀌면 비운다)
    pub theme_gen: u64,
    /// 플러그인이 채운다: 모드 이름, 커서 모양
    pub mode_label: Option<String>,
    pub cursor_shape: CursorShape,
    /// 입력창을 켜 두었나 (`[ui] input`, `--input`, `input.toggle`). 답 창이 뜨면 켜 두었어도 숨는다 (`input_visible`)
    pub input_shown: bool,
    /// 대화 창 맨 위 빈 줄 수 (플러그인 `porchr.opt.transcript_padding_top`, 0~3, 기본 1). 트리는 그대로 위 끝까지
    pub transcript_pad_top: u16,
    /// 작업 과정(Work)을 숨기나 (`transcript.toggle_work`, porchr#62). 그 porchr-ui 전체: 세션을 바꿔도 그대로다.
    /// 플러그인 `porchr.opt.hide_work = true`면 켠 채로 시작한다
    pub hide_work: bool,
    /// 플러그인 `porchr.opt.scrollbar` (기본 true): 스크롤하는 동안 스크롤바를 겹친다 (scrollbar.rs)
    pub scrollbar: bool,
    /// `porchr.opt.buffer_follow = "append"`: `/clear`·흐름 넘기기로 이어진 새 세션이 옛 세션을 목록에 남기고 끝에 든다 (기본 "replace": 그 자리를
    /// 새 세션이 갖는다, porchr#46)
    pub buffer_follow_append: bool,
    /// `porchr.opt.buffer_subs = true`: 에이전트가 sub를 띄우면 부모 세션이 목록에 있는 탭에 넣는다 (기본 false: 볼 때 든다)
    pub buffer_subs: bool,
    /// 지난 알림 (오래된 것부터). 알림 창은 이 중 Debug가 아니고 보이는 시간(`Level::ttl`) 안의 것을 보여 준다
    pub history: Vec<Notice>,
    /// which-key 창 (플러그인이 채운다)
    pub which_key: Option<WhichKey>,
    /// 안내 문구에 보여 줄 동작의 키 ("Ctrl+X", "Space ac"). 내장 키맵이면 내장 키, 플러그인이면 플러그인이 묶은 키
    pub key_names: HashMap<Action, String>,
    /// 엔진에 없는 동작(화면 플러그인이 등록하는 `keymap.list` 등)에 플러그인이 묶은 키: 엔진 안내 글이 쓴다
    pub screen_key_names: HashMap<String, String>,
    /// 시작 화면 window(`start`)에 묶인 키: (동작 이름, 키, 설명) 묶은 차례. 조작 플러그인의 것 다음에 내장 키맵의 것 (켜 두었으면). 시작 화면
    /// 메뉴가 이 키를 보인다 (porchr#79, view.rs `start_items`). Lua 함수에 묶은 키는 동작 이름이 빈 글
    pub start_keys: Vec<(String, String, String)>,
    /// 되살릴 ui-snapshot이 있다 (이 porchr-ui를 켤 때 읽었다, snapshot.rs): 시작 화면 메뉴의 Restore를 흐리게 그리지 않는다
    pub restore_ready: bool,
    /// `$EDITOR`로 파일을 고친 수: 흐름의 보고 파일을 고쳤을 수 있다. 흐름 지문에 넣어 `on_ui("flows")`로 흐름 보기 창이 보고를 다시 읽는다
    pub report_edits: u64,
    /// 바로 전에 보던 세션 (`session.other`)
    pub prev_session: Option<String>,
    /// `tasks.jump`가 다음에 갈 백그라운드 작업 (목록 안 차례)
    pub tasks_jump: usize,
    /// 이름 없는 레지스터 (y d c x가 넣고 p가 꺼낸다)
    pub register: Register,
    /// vim 되풀이·글자 찾기·숫자 붙은 INSERT (vimops.rs)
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
    /// 찾기 (search.rs·jump.rs): 옵션 (`porchr.opt.ignorecase` 등)
    pub search_opts: crate::search::Opts,
    /// flash.nvim식 글자 찾기 칠하기·`s` 이름표 뛰기 (flash.rs)
    pub flash: Option<crate::flash::Flash>,
    /// 이 키가 flash 찾기를 했다 (키가 끝나면 `flash_settle`이 본다)
    pub flash_touched: bool,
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
    /// 입력창 마크·뛰기 목록·바꾼 곳 목록 (inmarks.rs)
    pub input_marks: crate::inmarks::InputMarks,
    /// 다른 세션의 마크 (세션을 바꿨다가 돌아오면 되살린다)
    pub other_marks: HashMap<String, crate::jump::Marks>,
    /// 다른 세션에서 쓰던 글 (입력창 글·커서·실행 취소와 입력창 마크). 세션을 바꿨다가 돌아오면 되살린다.
    /// porchr-ui를 닫을 때까지만 (전에는 세션을 바꾸면 쓰던 글이 사라졌다)
    pub other_inputs: HashMap<String, (TextInput, crate::inmarks::InputMarks)>,
    /// 입력창의 앞·뒤 보낸 글을 불러오는 중 (porchr#26, prompt_history.rs). 다른 세션의 것은 `other_browse`에 두었다가 돌아오면 되살린다
    pub browse: Option<crate::prompt_history::Browse>,
    pub other_browse: HashMap<String, crate::prompt_history::Browse>,
    /// 멈추기에 `allowRewind`를 실었다: 그 턴을 되감으면 글을 이 입력창에 받는다 (porchr#27, rewind.rs)
    pub rewind_wanted: bool,
    /// 쓸 수 있는 테마 (theme.rs). 지금 테마는 `theme::current()`
    pub themes: std::sync::Arc<crate::theme::Catalog>,
    /// 자동완성 메뉴 (complete.rs). 열려 있으면 `win = "completion"` 키맵을 먼저 찾는다
    pub completion: Option<crate::complete::Menu>,
    /// 자동완성 옵션 (`porchr.opt.completion`)
    pub completion_opts: crate::complete::Opts,
    /// 자동완성이 마지막으로 본 입력 (글, 커서). 다르면 사용자가 고친 것이다
    pub compl_seen: (String, usize),
    /// 본문·보낸 글의 낱말 (세션 글이 바뀔 때만 다시 만든다)
    pub compl_index: Option<crate::complete::WordIndex>,
    /// 흐린 낱말 (첫 후보의 남은 글자, Tab으로 받는다)
    pub compl_ghost: Option<crate::complete::WordGhost>,
    /// `@경로`: 코어에 물을 파일 후보와 마지막 답 (complete.rs)
    pub file_ask: Option<crate::complete::FileAsk>,
    pub file_answer: Option<crate::complete::FileAnswer>,
    /// 파일 후보의 기준 폴더를 제목에 보일 모양을 (기준 폴더, 세션 폴더)마다 한 번만 푼다: 글자를 칠 때마다 다시 거르므로
    pub file_dir_memo: Option<((String, String), Option<String>)>,
    pub file_answer_at: Option<std::time::Instant>,
    /// 물었고 답을 기다리는 글 (그 글의 답만 받는다), 이 코어가 후보를 주지 않는다
    pub file_wanted: Option<String>,
    pub file_unsupported: bool,
    /// 처음 실행 창 (setup.rs). 열려 있으면 모든 키를 먼저 받는다 (세션을 바꿔도 남는다)
    pub setup: crate::setup::SetupWin,
    /// 처음 실행 창을 맡았나·보였나와 치던 글 막기 (setup_api.rs). 플러그인 호스트도 같은 것을 가리킨다
    pub setup_gate: std::rc::Rc<std::cell::RefCell<crate::setup_api::Gate>>,
    /// 세션 찾기 창에서 고른 곳 (그 세션의 그 seq가 오면 간다). 다른 세션이면 그 세션으로 바꾼 뒤에 (`--seq`도)
    pub pending_hit: Option<porchr_proto::rpc::SearchHit>,
    /// 고른 곳으로 가기 전에 이 seq까지 받는다 (구독한 때의 마지막 seq: 그 메시지의 뒷조각까지 온 뒤에 찾는다)
    pub pending_wait: u64,
    /// 구독한 때의 마지막 seq. 여기까지는 지난 이벤트를 다시 받는 중이다 (`porchr.on_ui`는 그동안 부르지 않는다)
    pub replay_seq: u64,
    /// 이 세션의 앞 상태를 버리고(구독을 끊고) 새로 받는 상태면 그 앞 상태가 받은 마지막 seq: 앞 구독의 늦은 이벤트는 이보다 뒤다
    /// (`stale_event`, porchr-ui#27). 이번 구독의 이벤트를 하나 받으면 비운다
    pub(crate) stale_floor: Option<u64>,
    /// 앞 상태를 버린 세션의 새 상태를 들었고 아직 구독하지 않았다 (그리기·포커스가 app.rs `sync_visible`보다 먼저 들었다): 그동안 오는 이 세션의
    /// 이벤트는 모두 끊은 구독의 늦은 것이라 받지 않는다 (porchr-ui#40). 구독하면 뗀다 (`note_subscribed`)
    pub(crate) before_sub: bool,
    /// 구독을 끊으며 버린 세션 상태가 받은 마지막 seq (세션마다). 그 세션을 새 상태로 다시 받을 때 `stale_floor`가 된다
    pub(crate) dropped_seqs: HashMap<String, u64>,
    /// 지금 탭의 window 나눔·buffer 목록 (splits.rs, porchr#46). 세션을 바꿔도 남는다
    pub tab: crate::splits::Tab,
    /// 탭 차례와 다른 탭들 (지금 탭 자리는 비어 있다: `tab`). 세션을 바꿔도 남는다
    pub tabs: crate::splits::TabRing,
    /// 탭을 바꾸며 이 세션에 붙으라고 했다 (`Effect::AttachSession`, tabs.rs): 그 세션에 붙지 못하면 app.rs가 이 탭에서 그 세션을 뺀다
    /// (앞 탭의 세션을 이 탭에 넣지 않는다). 세션 id로 묶어, 버려진 붙기의 것이 다른 동작의 붙기에 쓰이지 않게
    pub entering_tab: Option<String>,
    /// canvas buffer의 글과 window마다 본문 버퍼 (canvas.rs). 세션을 바꿔도 남는다
    pub canvas: crate::canvas::Canvases,
    /// `body`를 가진 window: 대화 창(`transcript`)이나 포커스가 있는 canvas window. 그리는 동안은 그리는 window (`use_body`)
    pub body_win: WinName,
    /// canvas window가 `body`를 가진 동안 대화 창의 본문 버퍼
    parked: Option<Body>,
    /// 지금 상태(`body`·`selected`·`body_follow` …)가 그 보기인 session window: 탭의 lead (이름 `transcript`, sessionwin.rs)
    pub(crate) lead_win: u32,
    /// window마다·세션마다 떠날 때의 자리 (porchr-ui#31, sessionwin.rs `Spot`). 맨 아래를 따라가다 떠났으면 없다. porchr-ui를 끄면 사라진다
    pub(crate) spots: HashMap<(u32, String), crate::sessionwin::Spot>,
    /// 돌아온 세션에서 갈 자리 (지난 이벤트를 다 받은 뒤 대화 창을 그릴 때 간다)
    pub(crate) restore: Option<crate::sessionwin::Spot>,
    /// lead가 아닌 session window(`transcript.<번호>`)의 보기 (window 번호마다, sessionwin.rs). 보기마다 그 세션이 적혀 있어 window가 다른
    /// 세션을 보이게 되면 그 window의 보기만 새로 시작한다 (porchr#52)
    pub(crate) session_views: HashMap<u32, crate::sessionwin::SessionView>,
    /// 탭에 보이는 다른 세션(지금 세션이 아닌 window가 보이는 세션)의 상태 (held.rs, porchr#52): 그 세션의 이벤트를 받아 두었다가 포커스가 그
    /// window로 가면 바꿔 끼운다. 구독은 app.rs `sync_visible`
    pub(crate) held: HashMap<String, Box<UiState>>,
}

impl UiState {
    pub fn new(session_id: String, cwd: String, requested_mode: Option<String>) -> Self {
        let tab = crate::splits::Tab::new(&session_id);
        let lead_win = tab.lead().unwrap_or(0);
        Self {
            launch_cwd: None,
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
            agents: Default::default(),
            pinned: vec![],
            trash: None,
            core_gap: None,
            prev_focus: WinName::INPUT,
            ask: None,
            gate_file: None,
            ask_settle: SETTLE,
            ask_gate: Default::default(),
            ask_minimal_shown: false,
            md_cache: Default::default(),
            rows_cache: Default::default(),
            click_rows: vec![],
            mouse_wins: vec![],
            text_rects: vec![],
            buf_slot: Default::default(),
            mouse: Default::default(),
            wheel_free: false,
            mouse_hold: false,
            block_pinned: false,
            engine_sizes: vec![],
            anim_due: None,
            theme_gen: crate::theme::generation(),
            sessions: Sessions::default(),
            component_calls: vec![],
            slash_commands: vec![],
            action_calls: vec![],
            sessions_dir: None,
            notifier: Default::default(),
            peek: None,
            body_follow: true,
            confirm: None,
            confirm_gate: Default::default(),
            confirm_dropped: vec![],
            quit_note: Default::default(),
            quit_pending: false,
            notify_gate: Default::default(),
            pick_gate: Default::default(),
            compl_anchor: None,
            cursor_win: None,
            cursor_win_at: None,
            wins: Default::default(),
            panels: Default::default(),
            decor: Default::default(),
            hyperlinks: None,
            images: Default::default(),
            gfx: Default::default(),
            image_stamps: vec![],
            stamp_layer: 0,
            bg_holes: vec![],
            flow_boxes: vec![],
            link_cells: vec![],
            link_map: Default::default(),
            link_term: crate::linkopen::Term::Modified,
            mode_label: None,
            cursor_shape: CursorShape::Default,
            input_shown: true,
            transcript_pad_top: crate::plugin::DEFAULT_TRANSCRIPT_PAD_TOP,
            hide_work: false,
            scrollbar: true,
            buffer_follow_append: false,
            buffer_subs: false,
            history: vec![],
            which_key: None,
            key_names: crate::keymap::builtin_key_names().into_iter().collect(),
            screen_key_names: HashMap::new(),
            // 플러그인이 없으면 화면 플러그인 동작(고르기 창·트리)이 없다: 엔진 동작 키만 (s n q)
            start_keys: crate::keymap::builtin_start_keys().into_iter().filter(|(n, _, _)| !crate::keymap::screen_action(n)).collect(),
            restore_ready: false,
            report_edits: 0,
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
            flash: None,
            flash_touched: false,
            last_search: None,
            hl_on: false,
            found: None,
            cmdline: None,
            search_history: vec![],
            marks: Default::default(),
            input_marks: Default::default(),
            other_marks: HashMap::new(),
            other_inputs: HashMap::new(),
            browse: None,
            other_browse: HashMap::new(),
            rewind_wanted: false,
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
            setup: Default::default(),
            setup_gate: Default::default(),
            pending_hit: None,
            pending_wait: 0,
            replay_seq: 0,
            stale_floor: None,
            before_sub: false,
            dropped_seqs: HashMap::new(),
            tab,
            tabs: Default::default(),
            entering_tab: None,
            canvas: Default::default(),
            body_win: WinName::TRANSCRIPT,
            parked: None,
            lead_win,
            spots: HashMap::new(),
            restore: None,
            session_views: HashMap::new(),
            held: HashMap::new(),
        }
    }

    /// 터미널 커서 모양: 찾기 줄에 치는 동안은 막대 (nvim 명령줄과 같다)
    pub fn shown_cursor(&self) -> CursorShape {
        // 글 받는 줄이 있는 플러그인 창(고르기 창의 거르기 칸)에 있을 때도 (옛 내장 글 칸과 같다)
        if self.cmdline.is_some() || self.panels.borrow().win(self.focus).is_some_and(|w| w.prompt.is_some()) {
            CursorShape::Bar
        } else {
            self.cursor_shape
        }
    }

    /// `$EDITOR`로 고친 글을 입력창에 (실행 취소 한 번, 보내지 않는다). 입력창이 숨어 있으면 열고 입력창으로 간다
    pub fn set_input_from_editor(&mut self, text: String) {
        self.input_shown = true;
        self.visual_stop();
        // 시작 화면에서 쓴 글: welcome으로 (입력창이 보이게, porchr#79). 쓰지 않고 닫았으면 시작 화면 그대로
        if self.tab.start_cur() && !text.is_empty() {
            self.tab.start_to_welcome();
        }
        if self.focus != WinName::INPUT {
            self.set_focus(WinName::INPUT);
        }
        self.input.replace_all(text, None, self.vi_normal);
    }

    /// 본문 버퍼(`body`)를 가진 window의 보이는 곳 (글 칸 폭·높이, 맨 위 줄, 창 저장소): 대화 창이나 포커스가 있는 canvas window.
    /// 그린 적이 없으면 0
    pub fn body_view(&self) -> crate::wins::WinView {
        self.wins.view(self.body_win)
    }

    /// 본문 버퍼를 가진 window를 바꾼다 (`body`를 그 window의 것과 바꿔 끼운다). 바꾸기 전 window를 돌려준다.
    /// 포커스가 canvas window에 있는 동안은 그 window의 본문 버퍼가 `body`에 있어 대화 창의 이동·찾기·복사가 그대로 canvas에 먹는다
    pub fn use_body(&mut self, w: WinName) -> WinName {
        let was = self.body_win;
        if w == was {
            return was;
        }
        let cur = std::mem::take(&mut self.body);
        if was == WinName::TRANSCRIPT {
            self.parked = Some(cur);
        } else if let Some(id) = crate::splits::canvas_id(was) {
            self.canvas.bodies.insert(id, cur);
        }
        self.body = if w == WinName::TRANSCRIPT {
            self.parked.take().unwrap_or_default()
        } else {
            crate::splits::canvas_id(w).and_then(|id| self.canvas.bodies.remove(&id)).unwrap_or_default()
        };
        self.body_win = w;
        was
    }

    /// 대화 창의 본문 버퍼 (읽기만: canvas window가 `body`를 가진 동안은 바꿔 둔 것)
    pub(crate) fn transcript_body(&self) -> &Body {
        match (&self.parked, self.body_win == WinName::TRANSCRIPT) {
            (Some(b), false) => b,
            _ => &self.body,
        }
    }

    /// `body`를 가진 canvas window가 보이는 파일의 폴더 (그 window에 포커스가 있을 때)
    pub(crate) fn canvas_dir(&self) -> Option<std::path::PathBuf> {
        let id = crate::splits::canvas_id(self.body_win).filter(|_| self.focus == self.body_win)?;
        match &self.tab.win(id)?.buf {
            crate::splits::Buf::Canvas(p) => p.parent().map(|d| d.to_path_buf()),
            _ => None,
        }
    }

    /// 대화 창의 본문 버퍼로 `f`를 한다 (canvas window에 포커스가 있어도: 이벤트를 받을 때)
    pub fn with_transcript_body<R>(&mut self, f: impl FnOnce(&mut UiState) -> R) -> R {
        let was = self.use_body(WinName::TRANSCRIPT);
        let r = f(self);
        self.use_body(was);
        r
    }

    /// canvas buffer를 보이는 window 이름인가 (지금 탭에 있는)
    pub fn is_canvas_win(&self, w: WinName) -> bool {
        crate::splits::canvas_id(w).is_some() && self.tab.id_of(w).is_some()
    }

    /// 본문 버퍼를 쓰는 window인가 (대화 창, canvas window)
    pub fn is_body_win(&self, w: WinName) -> bool {
        w == WinName::TRANSCRIPT || self.is_canvas_win(w)
    }

    /// 입력창의 보이는 곳 (테두리 안 줄 수, 맨 위 줄)
    pub fn input_view(&self) -> crate::wins::WinView {
        self.wins.view(WinName::INPUT)
    }

    /// 입력창 맨 위 화면 줄을 정한다 (vim `scrolloff`): 커서 위·아래에 늘 몇 줄을 남기고, 끝에서는 빈 줄 없이 채운다.
    /// 커서가 그 안에 있으면 움직이지 않는다 (위로 갈 때와 아래로 갈 때가 같다)
    pub fn input_scroll(&mut self, crow: usize, rows: usize, total: usize) -> usize {
        let rows = rows.max(1);
        let top = self.input_scroll_peek(crow, rows, total);
        let v = self.wins.view_mut(WinName::INPUT);
        v.top = top;
        v.height = rows;
        self.input_total = total;
        top
    }

    /// [`UiState::input_scroll`]이 정할 맨 위 줄 (바꾸지 않고 보기만: 그리기 전에 자동완성 메뉴 자리를 셀 때)
    pub fn input_scroll_peek(&self, crow: usize, rows: usize, total: usize) -> usize {
        let rows = rows.max(1);
        let so = if self.mouse_hold { 0 } else { crate::view::input_scrolloff(rows) };
        let mut top = self.wins.view(WinName::INPUT).top;
        if crow < top + so {
            top = crow.saturating_sub(so);
        }
        if crow + so >= top + rows {
            top = crow + so + 1 - rows;
        }
        top.min(total.saturating_sub(rows))
    }

    /// 터미널 붙여넣기: 입력창에 (normal이면 커서 뒤에, 실행 취소 한 번). 글이 그림 파일 경로뿐이면(파일을 끌어 놓았다) 그 그림들을 붙이고
    /// 경로 대신 자리 글 `[Image #N]`을 넣는다 (attach.rs). 하나라도 읽지 못하면 알리고 글 그대로 붙인다
    pub fn paste(&mut self, text: &str) {
        if let Some(paths) = crate::attach::pasted_paths(text, std::path::Path::new(&self.cwd)) {
            match self.attach_paths(&paths) {
                Ok(()) => return,
                Err(msg) => self.warn(msg),
            }
        }
        self.paste_text(text);
    }

    /// 그림 파일들을 붙인다. 하나라도 읽지 못하면 아무것도 붙이지 않고 까닭을 돌려준다
    fn attach_paths(&mut self, paths: &[std::path::PathBuf]) -> Result<(), String> {
        let read: Result<Vec<Vec<u8>>, String> = paths
            .iter()
            .map(|p| crate::attach::read_file(p).and_then(|b| crate::attach::sniff(&b).map(|_| b).ok_or_else(|| t!("attach.not_image").into_owned())).map_err(|e| (p, e)))
            .collect::<Result<_, _>>()
            .map_err(|(p, e)| t!("attach.pasted_failed", path = p.display(), error = e).into_owned());
        read.and_then(|b| self.attach_images(b))
    }

    /// Cmd+V 붙여넣기 이벤트로 읽은 복사한 파일들(`text/uri-list`, 복사한 차례): 모두 그림 파일이면 파일마다 `[Image #N]`, 아니면 글
    /// (`text/plain`: 셸 이스케이프한 경로, 지금 Cmd+V와 같다)
    pub fn paste_files(&mut self, files: &[std::path::PathBuf], text: &str) {
        if files.is_empty() {
            self.paste(text);
            return;
        }
        if files.iter().all(|p| crate::attach::image_file(p)) {
            match self.attach_paths(files) {
                Ok(()) => return,
                Err(msg) => self.warn(msg),
            }
        }
        // 글의 경로는 같은 파일들이다: `paste`로 다시 보면 같은 알림이 또 뜬다
        self.paste_text(text);
    }

    /// 그림을 받을 곳에 있나: 입력창 (처음 실행 창·찾기 줄이 열려 있지 않다)
    pub fn image_target(&self) -> bool {
        !self.setup.open && self.cmdline.is_none() && self.focus == WinName::INPUT && self.input_shown
    }

    /// Cmd+V 붙여넣기 이벤트로 읽은 그림 (화면 갈무리): 입력창에 있을 때만
    pub fn paste_image_bytes(&mut self, bytes: Vec<u8>) {
        if !self.image_target() {
            self.warn(t!("attach.no_input"));
            return;
        }
        if let Err(m) = self.attach_images(vec![bytes]) {
            self.warn(m);
        }
    }

    fn paste_text(&mut self, text: &str) {
        if self.vi_normal {
            self.input.paste_text_normal(text);
        } else {
            self.input.insert_str(text);
        }
    }

    /// 그림들을 입력창에 붙인다: 번호를 매기고 자리 글을 빈칸으로 이어 커서 자리에 넣는다 (붙여넣기와 같이 실행 취소 한 번).
    /// 하나라도 받을 수 없으면(형식·크기) 아무것도 붙이지 않는다
    pub fn attach_images(&mut self, bytes: Vec<Vec<u8>>) -> Result<(), String> {
        let first = self.input.next_image();
        let imgs = bytes.into_iter().zip(first..).map(|(b, n)| crate::attach::InputImage::new(n, b)).collect::<Result<Vec<_>, _>>()?;
        let labels: Vec<String> = imgs.iter().map(|i| crate::attach::placeholder(i.n)).collect();
        for i in imgs {
            self.input.add_image(i);
        }
        self.paste_text(&labels.join(" "));
        Ok(())
    }

    /// 지금 세션의 에이전트, 세션이 없으면(목록에 아직 없어도) 기본 에이전트. `agent.login`이 로그인할 에이전트이기도 하다
    pub(crate) fn login_agent(&self) -> String {
        self.sessions.get(&self.session_id).map(|i| i.agent.clone()).unwrap_or_else(|| self.agents.default_agent().to_string())
    }

    /// `input.paste_image`: 입력창에 있을 때만 뒤에서 클립보드를 읽는다
    fn paste_image(&mut self) -> Option<Effect> {
        if self.focus != WinName::INPUT || !self.input_shown {
            self.warn(t!("attach.no_input"));
            return None;
        }
        Some(Effect::ReadClipboardImage)
    }

    /// 뒤에서 읽은 클립보드 그림 (`Effect::ReadClipboardImage`): 그 세션을 보고 있으면 입력창에 붙인다 (다른 세션으로 옮겼으면 버린다)
    pub fn attach_clip(&mut self, session_id: &str, read: Result<crate::attach::Clip, String>) {
        if session_id != self.session_id {
            return;
        }
        let bytes = match read {
            Ok(crate::attach::Clip::Bytes(b)) => Ok(vec![b]),
            // 복사한 파일마다 그림 하나 (하나라도 읽지 못하면 아무것도 붙이지 않는다)
            Ok(crate::attach::Clip::Files(ps)) => {
                ps.iter().map(|p| crate::attach::read_file(p).map_err(|e| t!("attach.clip_file", path = p.display(), error = e).into_owned())).collect()
            }
            Err(m) => Err(m),
        };
        if let Err(m) = bytes.and_then(|b| self.attach_images(b)) {
            self.warn(m);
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
        // 본문은 읽기 전용: 복사(y)만 (대화 창·canvas window)
        if self.focus == self.body_win && op == Operator::Yank {
            let reg = match target {
                OpTarget::Motion(m) => self.body.yank_motion(m, count),
                OpTarget::TextObj(o) => self.body.yank_textobj(o, count),
                OpTarget::Lines => self.body.yank_lines(count),
                // 연산자 뒤 v V (`yvj`, `s` 이름표의 끝 글자까지): 입력창과 같은 범위
                OpTarget::Forced(m, linewise) => self.body.yank_forced(m, count, linewise),
                OpTarget::Block(m) => self.body.yank_motion(m, count),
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
        // `.`가 다시 할 바꾸기 (지우기·바꾸기는 범위가 있었을 때만). 글자 찾기로 한 지우기는 못 가도 적는다 (flash char: 연산자 대기의 찾기가
        // 못 가도 `.`가 그 찾기 상태로 다시 뛴다. 칠이 남은 동안 반대 키 `dF`가 못 가며 돌아 찾기를 켜면 `.`는 돌아 찾는다)
        let find_delete = op == Operator::Delete && matches!(target, OpTarget::Motion(Motion::Find(_)));
        if op.changes() && (reg.is_some() || insert || find_delete || !matches!(op, Operator::Delete | Operator::Change)) {
            let rec = match orig {
                OpTarget::Motion(Motion::SearchNext | Motion::SearchPrev | Motion::WindowTop | Motion::WindowMiddle | Motion::WindowBottom)
                | OpTarget::Forced(Motion::SearchNext | Motion::SearchPrev | Motion::WindowTop | Motion::WindowMiddle | Motion::WindowBottom, _)
                | OpTarget::Block(Motion::SearchNext | Motion::SearchPrev | Motion::WindowTop | Motion::WindowMiddle | Motion::WindowBottom) => orig,
                // 글자 찾기는 그 칠의 돌아 찾기를 같이 적는다 (이 찾기가 반대쪽으로 가며 켰어도: flash `.`는 찾기 상태의 돌아 찾기로 뛴다)
                OpTarget::Motion(Motion::Find(f)) => OpTarget::Motion(Motion::Find(crate::edit::Find { wrap: f.wrap || self.flash_wrap(), ..f })),
                _ => target,
            };
            self.record(crate::vimops::ChangeKind::Op(op, rec), count, insert);
        }
        self.yanked(reg)
    }

    /// 지금 창의 visual 고르기 (입력창이나 대화 창)
    pub fn visual(&self) -> Option<VisualKind> {
        match self.focus {
            f if f == self.body_win => self.body.visual(),
            _ => self.input.visual(),
        }
    }

    /// visual 고르기를 지금 창에서 시작한다 (이미 고르는 중이면 종류만 바꾼다: v ↔ V)
    pub fn visual_start(&mut self, kind: VisualKind) {
        match self.focus {
            f if f == self.body_win => self.body.visual_start(kind),
            _ => self.input.visual_start(kind),
        }
    }

    pub fn visual_stop(&mut self) {
        self.input.visual_stop();
        self.body.visual_stop();
    }

    /// 본문 글자 커서를 쓰는가: 대화 창에 있고 플러그인의 글을 받지 않는 모드(normal·visual)일 때.
    /// 내장 키맵(모드 없음)은 전처럼 블록 단위로만 움직인다
    pub fn body_cursor(&self) -> bool {
        self.focus == self.body_win && self.vi_normal
    }

    /// 대화 창의 글자 커서인가 (canvas window가 아니라)
    pub fn transcript_cursor(&self) -> bool {
        self.body_win == WinName::TRANSCRIPT && self.body_cursor()
    }

    /// 고른 블록을 본문 커서가 있는 블록으로 맞춘다
    pub fn sync_selected(&mut self) {
        if self.transcript_cursor() && !self.body.is_empty() {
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
            // { } ( ) %도 뛰기 (입력창·vim과 같다)
            Action::Motion(m) => {
                if let Some(m) = self.resolve_motion(m) {
                    if m.is_jump() {
                        self.body_jump(|s| s.body.motion(m, count));
                    } else {
                        self.body.motion(m, count);
                    }
                }
            }
            Action::TextObj(o) if self.body.visual().is_some() => self.body.visual_textobj(o, count),
            Action::Op(Operator::Yank) if self.body.visual().is_some() => {
                let reg = self.body.yank_visual();
                effect = self.yanked(reg);
            }
            Action::Edit(Cmd::VisualSwap) => self.body.visual_swap(),
            Action::Edit(Cmd::VisualSwapCorner) => self.body.visual_swap_corner(),
            // zy: 블록이면 줄마다 뒤 공백 없이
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

    /// 본문 접기 (vim `zo` `zC` `zA` `zR` `zM` `zj` `zk` `[z` `]z` `zv`): 블록 하나가 접기 하나고, 작업 과정(Work)이 그 바깥 접기다.
    /// 도구 블록은 접힘 → 앞 30줄 → 전부 세 단계라 `zo`는 한 단계씩 (`zc`의 거꾸로), `zC`는 접힘까지(Work도 접는다), `zA`는 전부 ↔ 접힘.
    /// `zR` `zM`은 모든 블록과 모든 Work. `zj` `zk`는 다음 접는 블록(접힌 Work 줄도) 처음·앞 접는 블록 끝, `[z` `]z`는 펼친 접는 블록의 처음·끝
    fn fold_action(&mut self, a: Action, count: Option<usize>) {
        let n = count.unwrap_or(1).max(1);
        let cur = self.selected;
        let cover = self.work_cover();
        // 모든 Work 접기·펴기 (zM zR)
        let every_work = match a {
            Action::BlockOpenEvery => self.fold_every_work(false),
            Action::BlockCloseEvery => self.fold_every_work(true),
            _ => false,
        };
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
        let open_here = items[cur].foldable() && !items[cur].collapsed() && cover.get(cur) == Some(&Cover::Shown);
        let target = match a {
            Action::BlockNextFold | Action::BlockPrevFold => {
                let mut i = cur;
                for _ in 0..n {
                    let fold_at = |j: &usize| matches!(cover[*j], Cover::Head(_)) || (cover[*j] == Cover::Shown && items[*j].foldable());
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
        // zC: 그 블록이 든 Work도 접는다 (커서는 접힌 줄로)
        if a == Action::BlockCloseAll {
            self.close_work_at(cur);
        }
        if every_work {
            self.settle_cover();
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
        // 접힌 작업 과정(Work) 줄이면 그 Work 블록들의 원문을 다 이어서
        let text = match self.work_cover().get(self.selected) {
            Some(Cover::Head(k)) => {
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

    /// 화면 플러그인이 등록하는 동작(엔진에 없는 이름)의 안내 꼬리: " (Space sk 모든 키)". 묶은 키가 없으면 빈 글
    pub fn hint_named(&self, name: &str, label: &str) -> String {
        self.screen_key_names.get(name).map(|k| format!(" ({k} {label})")).unwrap_or_default()
    }

    /// 이벤트 하나를 반영한다. 새 이벤트면 true (이미 본 seq면 false)
    pub fn apply_event(&mut self, ev: &RawEvent) -> bool {
        // canvas window에 포커스가 있어도 대화 글은 대화 창의 본문 버퍼에 (되감기가 본문 버퍼의 블록을 뺀다)
        self.with_transcript_body(|s| s.apply_event_inner(ev))
    }

    fn apply_event_inner(&mut self, ev: &RawEvent) -> bool {
        let had_pending = !self.transcript.pending.is_empty();
        let was_in_turn = self.transcript.status.state.is_some_and(|s| s.in_turn());
        if !self.transcript.apply(ev) {
            return false;
        }
        self.after_rewind_event(ev, was_in_turn);
        let has_pending = !self.transcript.pending.is_empty();
        // 권한 요청·질문이 새로 오면, 입력창이 비어 있을 때만 답 창으로 옮긴다. 쓰던 글이 끊기지 않게.
        // 플러그인의 고르기 창(modal·글 받는 줄)에 있을 때도 옮기지 않는다: 거르려고 치던 숫자가 답이 되지 않게 (에이전트 줄이 답 대기를 보인다)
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

    /// Enter(`block.toggle`)가 보일 질문 그림 (porchr#35): 글자 커서 대화 창이면 커서 줄이 그림 줄일 때 그 그림, 블록 단위 대화 창(모드 없는
    /// 조작)이면 고른 질문 블록의 첫 그림. (블록, 몇째 그림)
    fn shown_image(&self) -> Option<(usize, usize)> {
        if self.transcript_cursor() {
            return self.body.image_of_row(self.body.row_of(self.body.cursor()));
        }
        match self.transcript.items.get(self.selected) {
            Some(Item::User { images, .. }) if !images.is_empty() => Some((self.selected, 0)),
            _ => None,
        }
    }

    /// 대화 창 글 칸의 화면 줄 `row`(맨 위부터)·열 `col`(글 칸 폭 `width`)에 그려진 질문 그림의 질문 블록: 대화 글 줄에 붙은 그림 상자
    /// (`flow_boxes`) 안에 맞춰 그린 그림 칸 (자리는 view.rs `stamp_images`와 같다: 그림보다 큰 상자의 빈 곳은 아니다) 중 그 놓기가 이
    /// 세션의 seq에 붙었고, 그 seq의 블록이 그림이 있는 질문일 때. 상자를 눌러도 그 질문의 갤러리를 연다
    pub fn image_box_at(&self, row: usize, col: u16, width: u16) -> Option<usize> {
        let im = self.images.borrow();
        self.flow_boxes.iter().find_map(|b| {
            let p = im.placements().find(|p| p.id == b.key)?;
            let left = match b.side {
                crate::boxflow::Side::Left => 2,
                crate::boxflow::Side::Right => width.saturating_sub(b.cols as u16),
            };
            let max = crate::graphics::MAX_CELLS;
            let fit = crate::graphics::fit(p.fit, (b.cols as u16).min(max), (b.rows as u16).min(max), crate::graphics::cell(), p.pic.width, p.pic.height);
            let (top, x0) = (b.top + fit.dy as usize, left + fit.dx);
            if !(top..top + fit.rows as usize).contains(&row) || !(x0..x0.saturating_add(fit.cols)).contains(&col) {
                return None;
            }
            let crate::image_api::Anchor::Seq(seq) = p.anchor else { return None };
            if p.session.as_ref().is_some_and(|id| *id != self.session_id) {
                return None;
            }
            let item = self.transcript.item_at_seq(seq)?;
            matches!(self.transcript.items.get(item), Some(Item::User { images, .. }) if !images.is_empty()).then_some(item)
        })
    }

    /// 질문(블록 `item`)의 그림을 `index`째(0부터)부터 보인다 (porchr#35): 화면 플러그인 동작 `image.view{ seq, session, index, images }`.
    /// 엔진은 그림을 크게 그리지 않는다: 등록한 플러그인이 없으면 그 그림 파일 경로를 알린다 ([`Self::component_call_missing`])
    pub fn view_images(&mut self, item: usize, index: usize) {
        let Some(Item::User { images, .. }) = self.transcript.items.get(item) else { return };
        if index >= images.len() {
            return;
        }
        let list: Vec<serde_json::Value> = images
            .iter()
            .map(|i| {
                serde_json::json!({
                    "name": i.name,
                    "uri": i.uri,
                    "path": i.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                    "mime": i.mime,
                    "width": i.size.map(|s| s.0),
                    "height": i.size.map(|s| s.1),
                    "missing": i.missing,
                })
            })
            .collect();
        let seq = self.transcript.seqs.get(item).copied().unwrap_or(0);
        let args = serde_json::json!({ "seq": seq, "session": self.session_id, "index": index + 1, "images": list });
        self.component_calls.push(("image.view".into(), args, false));
    }

    /// 고른 블록이 조율 도구 블록이고 가리키는 세션이 목록에 하나 있으면 그 세션 id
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
        self.switch_state(&info.session_id, &info.cwd, info.permission_mode.clone(), Some(info.state))
    }

    /// 세션을 떠나 welcome 상태로 (탭에 지금 세션이 없다, porchr#46): `for_session`과 같이 세션과 상관없는 것을 가져간다. 폴더는 porchr-ui를 띄운
    /// 폴더 (첫 글을 보내면 거기에 새 세션)
    pub fn for_welcome(&mut self) -> UiState {
        let cwd = self.launch_cwd.clone().unwrap_or_else(|| self.cwd.clone());
        self.switch_state("", &cwd, None, None)
    }

    /// 세션이 없다 (welcome 상태: 세션 없이 켰거나, 목록의 마지막 세션을 뺐거나, 마지막 window를 닫았다)
    pub fn welcome(&self) -> bool {
        self.session_id.is_empty()
    }

    /// 지금 탭이 ui-snapshot에서 되살린 탭이고 남길 때 세션 트리가 열려 있었으면 화면 플러그인의 `tree.show`를 부른다 (porchr#79, 한 번만.
    /// 트리 플러그인이 없으면 조용히)
    pub fn take_reopen_tree(&mut self) {
        if std::mem::take(&mut self.tab.reopen_tree) {
            self.component_calls.push(("tree.show".into(), serde_json::Value::Null, true));
        }
    }

    /// 시작 화면 `n` (porchr#104): 띄운 폴더에 새 세션을 바로 만들어 시작 화면 자리에 연다 (`session.new`와 같다. 만들지 못하면 시작 화면
    /// 그대로). 지금 window가 시작 화면이 아니면 알리기만
    fn start_new(&mut self) -> Option<Effect> {
        if !self.tab.start_cur() {
            self.notify(t!("start.not_start"));
            return None;
        }
        Some(Effect::NewSession(None))
    }

    fn switch_state(&mut self, id: &str, cwd: &str, mode: Option<String>, state: Option<porchr_proto::SessionState>) -> UiState {
        // canvas window의 본문 버퍼를 제자리(`canvas`)에 두고 가져간다
        self.use_body(WinName::TRANSCRIPT);
        let canvas_focus = self.is_canvas_win(self.focus).then_some(self.focus);
        let mut st = UiState::new(id.to_string(), cwd.to_string(), mode);
        // window 나눔·buffer 목록·canvas 글은 세션과 상관없다 (porchr#46). 이 세션을 어느 window가 보일지는 부른 쪽(app.rs `attach`)이 정한다
        st.tab = std::mem::replace(&mut self.tab, crate::splits::Tab::new(""));
        st.tabs = std::mem::take(&mut self.tabs);
        // lead의 보기는 새로 시작한다 (대화 창처럼, 지금 상태). 다른 session window의 보기와 탭에 보이는 다른 세션의 상태는 그대로 (window마다 그
        // 세션의 것: 보기에 적힌 세션이 window의 세션과 다르면 버린다, porchr#52)
        st.lead_win = st.tab.lead().unwrap_or(self.lead_win);
        // buffer마다 마지막 자리 (porchr-ui#31): 떠나는 세션의 자리를 그 window에 남기고, 오는 세션의 자리가 그 window에 있으면 간다
        let mut spots = std::mem::take(&mut self.spots);
        if !self.session_id.is_empty() {
            let at = (self.lead_win, self.session_id.clone());
            match self.spot() {
                Some(sp) => spots.insert(at, sp),
                None => spots.remove(&at),
            };
        }
        st.restore = spots.get(&(st.lead_win, id.to_string())).cloned();
        st.spots = spots;
        // 떠나는 세션의 상태는 버린다 (다른 window가 보이면 app.rs가 든 상태로 되살린다): 다시 받을 때 앞 구독의 늦은 이벤트를 가린다
        st.dropped_seqs = std::mem::take(&mut self.dropped_seqs);
        if !self.session_id.is_empty() {
            st.dropped_seqs.insert(self.session_id.clone(), self.transcript.last_seq);
        }
        st.stale_floor = st.dropped_seqs.get(id).copied();
        st.session_views = std::mem::take(&mut self.session_views);
        st.held = std::mem::take(&mut self.held);
        // 다른 window가 보이던 세션이면 든 상태(받아 둔 대화 글·답 대기·구독 seq)를 그대로 쓴다: app.rs가 다시 구독하지 않는다
        if let Some(mut p) = st.held.remove(id) {
            st.swap_session(&mut p);
            st.cwd = cwd.to_string();
            if p.requested_mode.is_some() {
                st.requested_mode = p.requested_mode.take();
            }
        }
        st.canvas = std::mem::take(&mut self.canvas);
        st.transcript.status.state = state;
        st.sessions = std::mem::take(&mut self.sessions);
        st.launch_cwd = self.launch_cwd.clone();
        // 누르고 기다리던 링크는 세션을 바꿔도 연다 (porchr#37)
        st.mouse = self.mouse.carry();
        // 부를 부품 동작도 가져간다
        st.component_calls = std::mem::take(&mut self.component_calls);
        // 창 저장소(자리·폭)는 그대로, 대화 창·입력창의 맨 위 줄은 새 세션의 글로 다시 (트리는 세션과 상관없어 그대로)
        st.wins = std::mem::take(&mut self.wins);
        st.panels = self.panels.clone();
        st.wins.view_mut(WinName::TRANSCRIPT).top = 0;
        st.wins.view_mut(WinName::INPUT).top = 0;
        st.compat = self.compat.clone();
        // 코어에서 받은 세션 밖 상태 (사용량·에이전트 CLI 상태·설정 파일 [[pinned]]): 다음 알림까지 다시 오지 않는다 (porchr-ui#43)
        st.usage = std::mem::take(&mut self.usage);
        st.agents = std::mem::take(&mut self.agents);
        st.pinned = std::mem::take(&mut self.pinned);
        st.core_gap = self.core_gap.clone();
        st.connected = self.connected;
        st.ask_settle = self.ask_settle;
        st.ask_gate = self.ask_gate.clone();
        st.confirm_gate = self.confirm_gate.clone();
        // 세션을 바꾸면 확인 창은 닫힌다: 그것을 연 동작의 콜백은 "하지 않았다"로
        st.confirm_dropped = std::mem::take(&mut self.confirm_dropped);
        st.confirm_dropped.extend(self.confirm.as_ref().and_then(|c| c.cb));
        st.notify_gate = self.notify_gate.clone();
        st.pick_gate = self.pick_gate.clone();
        st.history = std::mem::take(&mut self.history);
        st.notice = self.notice.take();
        st.transcript_pad_top = self.transcript_pad_top;
        st.hide_work = self.hide_work;
        st.scrollbar = self.scrollbar;
        st.buffer_follow_append = self.buffer_follow_append;
        st.buffer_subs = self.buffer_subs;
        st.hyperlinks = self.hyperlinks.clone();
        st.link_term = self.link_term;
        // 그림 출력 상태: 터미널 백엔드가 켤 때 받은 것을 쥐고 있다. 새 것(mode None)으로 두면 그 뒤로 그림을 그리지 않는다
        st.gfx = self.gfx.clone();
        // 세션 폴더 자리 (`porchr.state().sessions_dir`, 세션 정보 창): 켤 때 한 번 정한다
        st.sessions_dir = self.sessions_dir.clone();
        // 알림 설정 (`porchr.state().notify`): 세션을 바꿔도 설정 파일 값 그대로 (기본값으로 돌아가면 notify_turn_end = false가 풀린다)
        st.notifier = self.notifier.clone();
        st.key_names = std::mem::take(&mut self.key_names);
        st.screen_key_names = std::mem::take(&mut self.screen_key_names);
        st.start_keys = std::mem::take(&mut self.start_keys);
        st.restore_ready = self.restore_ready;
        st.input_shown = self.input_shown;
        if !st.input_shown {
            st.focus = WinName::TRANSCRIPT;
        }
        // 플러그인의 Lua 창에 있었으면 그 창에 남는다 (저장소는 세션을 바꿔도 같다). 세션 트리(화면 플러그인)에서 ]b·지우기
        // 등으로 바꿨으면 그 창에 남는다
        // 답 창은 세션마다다: 앞 세션의 답 창에 있었어도 가져가지 않는다 (새 세션에 요청이 있으면 그 세션의 규칙대로 옮긴다)
        if !self.focus.is_builtin() && self.focus != WinName::PERMISSION && st.panels.borrow().focus_ok(self.focus) {
            st.focus = self.focus;
        }
        st.prev_session = Some(self.session_id.clone()).filter(|old| !old.is_empty() && old != id).or_else(|| self.prev_session.take());
        // 찾기는 vim처럼 하나 (마지막으로 찾은 것, 지난 찾기, 칠하기). 마크는 세션마다
        st.search_opts = self.search_opts;
        st.last_search = self.last_search.take();
        st.search_history = std::mem::take(&mut self.search_history);
        st.hl_on = self.hl_on;
        // 세션 찾기 창의 말·결과도 하나 (세션을 바꿔도 남는다)
        st.setup = std::mem::take(&mut self.setup);
        st.setup_gate = self.setup_gate.clone();
        // 그 세션으로 바꿀 때만 고른 곳을 가져간다. 본문 폭도 가져가서 그리기 전에도 커서를 옮긴다
        st.pending_hit = self.pending_hit.take().filter(|h| h.session_id == id);
        st.themes = self.themes.clone();
        st.completion_opts = self.completion_opts;
        let mut other = std::mem::take(&mut self.other_marks);
        if !self.session_id.is_empty() {
            other.insert(self.session_id.clone(), std::mem::take(&mut self.marks));
        }
        st.marks = other.remove(id).unwrap_or_default();
        st.other_marks = other;
        // 쓰던 글도 세션마다 (마크와 같다). 처음 가는 세션은 빈 입력창. welcome에서 쓰던 글은 빈 id 자리에
        let mut inputs = std::mem::take(&mut self.other_inputs);
        inputs.insert(self.session_id.clone(), (std::mem::take(&mut self.input), std::mem::take(&mut self.input_marks)));
        if let Some((input, marks)) = inputs.remove(id) {
            st.input = input;
            st.input_marks = marks;
            // 자동완성이 되살린 글을 "새로 친 글"로 보지 않게 (전에는 커서만 옮겨도 슬래시 메뉴가 떴다)
            st.compl_seen = (st.input.text().to_string(), st.input.cursor());
        }
        st.other_inputs = inputs;
        let from = self.session_id.clone();
        self.history_switch(&from, id, &mut st);
        // 레지스터와 시스템 클립보드는 세션과 상관없다 (nvim 레지스터도 버퍼마다가 아니다). 전에는
        // 세션을 바꾸면 클립보드 읽기를 놓쳐 `p`가 그 세션에서 복사한 것만 붙였다
        st.register = std::mem::take(&mut self.register);
        st.clipboard = self.clipboard;
        st.clip_read = self.clip_read;
        // canvas window에 있었으면 그 window에 남는다 (부른 쪽이 규칙대로 옮긴다)
        if let Some(f) = canvas_focus.filter(|f| st.is_canvas_win(*f)) {
            st.focus = f;
            st.use_body(f);
        }
        st
    }

    /// 본문 버퍼를 포커스에 맞춘다: canvas window면 그 window의 것, 아니면 대화 창의 것 (포커스를 바로 바꾸는 곳이 있어 키·마우스·그리기
    /// 앞에 한 번)
    pub fn sync_body(&mut self) {
        // lead session window가 바뀌었으면 보기를 맞바꾸고, 닫힌 window의 보기는 버린다 (porchr#51)
        self.sync_lead();
        self.forget_views();
        // 포커스가 있던 window가 없어졌거나(닫힘, 세션을 보이게 됨, 시작 화면 자리에 캔버스를 열었다) 크게 보기로 숨었다: 탭의 지금 window로
        // 시작 화면이 지금 window인데 입력창에 포커스가 있다 (입력창이 없다): 시작 화면으로
        let gone = (crate::splits::canvas_id(self.focus).is_some() || [WinName::TRANSCRIPT, WinName::START].contains(&self.focus) || (self.focus == WinName::INPUT && self.tab.start_cur()))
            && self.usable(self.focus) != self.focus;
        if gone {
            let to = self.main_win();
            self.set_focus(to);
        }
        let w = if self.is_canvas_win(self.focus) { self.focus } else { WinName::TRANSCRIPT };
        self.use_body(w);
        if let Some(id) = self.tab.id_of(self.focus) {
            self.tab.note_cur(id);
        }
    }

    /// 엔진이 모든 키를 먼저 받는 것(엔진이 지키는 처음 실행 창·확인 창, 찾기 줄)이 떠 있나: 그동안은 마우스를 받지 않는다.
    /// 옮기는 동안의 내장 떠 있는 창은 다 빠졌다 (고르기·목록 창은 화면 플러그인의 Lua 창)
    pub fn overlay_open(&self) -> bool {
        self.setup.open || self.cmdline.is_some() || self.confirm.is_some()
    }

    /// 마우스 바퀴·끌기가 엔진 창을 `n`줄 넘긴다 (트리 같은 Lua 창은 플러그인 호스트가). 글자 커서(본문 버퍼·입력창)는 `Ctrl+e`
    /// `Ctrl+y`처럼 보이는 곳 안으로 따라온다. 블록 단위 대화 창(모드 없는 조작)은 보이는 곳만 줄 단위로 옮기고, 고른 블록은 그릴 때 보이는
    /// 블록으로 맞춘다 (`wheel_free`)
    pub fn wheel(&mut self, win: WinName, down: bool, n: usize) {
        if n == 0 {
            return;
        }
        // 대화 창·canvas window는 그 window의 본문 버퍼로 (canvas window에 포커스가 있어도 대화 창 바퀴는 대화 창 것)
        if self.is_body_win(win) {
            let was = self.use_body(win);
            self.wheel_body(win, down, n);
            self.use_body(was);
        } else {
            self.wheel_body(win, down, n);
        }
    }

    fn wheel_body(&mut self, win: WinName, down: bool, n: usize) {
        let c = if down { crate::edit::Cmd::ScrollLineDown } else { crate::edit::Cmd::ScrollLineUp };
        if self.is_canvas_win(win) {
            if self.body_cursor() {
                self.scroll_body(c, Some(n));
            } else {
                let v = self.body_view();
                let max = self.body.rows.len().saturating_sub(v.height.max(1));
                self.wins.view_mut(win).top = if down { (v.top + n).min(max) } else { v.top.saturating_sub(n).min(max) };
            }
            return;
        }
        match win {
            WinName::TRANSCRIPT if self.body_cursor() => {
                let before = self.body_view().top;
                // 넘길 것이 없으면 아무것도 하지 않는다 (Ctrl+e는 끝에서 커서만 내려가지만, 바퀴는 누른 자리를 지킨다)
                let end = self.body.rows.len().saturating_sub(self.body_view().height.max(1));
                if (down && before >= end) || (!down && before == 0) {
                    return;
                }
                self.scroll_body(c, Some(n));
                // 이번 바퀴로 끝에 닿았으면 커서도 맨 아래 줄로: 다시 새 글을 따라간다 (커서가 맨 아래 줄일 때 따라간다. 고르는 중이 아닐 때).
                // 넘칠 것이 없는 짧은 대화·이미 끝이던 때는 커서를 그대로 둔다
                let v = self.body_view();
                let max = self.body.rows.len().saturating_sub(v.height.max(1));
                if down && before < max && v.top >= max && self.body.visual().is_none() {
                    self.body.goto_row(self.body.rows.len().saturating_sub(1), false);
                }
            }
            WinName::TRANSCRIPT => {
                let v = self.body_view();
                let max = self.body.rows.len().saturating_sub(v.height.max(1));
                let top = if down { (v.top + n).min(max) } else { v.top.saturating_sub(n).min(max) };
                self.wins.view_mut(WinName::TRANSCRIPT).top = top;
                // 맨 아래로 왔으면 다시 새 글을 따라간다 (키로 넘길 때와 같다). 바퀴가 고른 블록은 따라가며 바뀌어도 된다
                self.body_follow = top >= max;
                self.wheel_free = true;
                self.block_pinned = false;
            }
            WinName::INPUT => {
                let v = self.input_view();
                let end = self.input.screen_rows().0.len().saturating_sub(v.height.max(1));
                if (down && v.top >= end) || (!down && v.top == 0) {
                    return;
                }
                self.scroll_input(c, Some(n));
            }
            _ => {}
        }
    }

    /// 엔진이 모든 키를 먼저 받는 것: 처음 실행 창(엔진이 지킨다) → 찾기 줄 → 확인 창(엔진이 지킨다). 맡아 보이는 화면 플러그인 창이면 None
    /// (App이 그 창으로 보낸다). 옮기는 동안의 내장 떠 있는 창(키 차례 2)은 다 빠졌다
    pub fn overlay_key(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        // 처음 실행 창이 맨 먼저 (켤 때 다른 것보다 먼저 뜬다). 화면 플러그인의 창이 맡아 다 보이면 키는 그 창으로 (App이 플러그인 호스트에
        // 넘긴다), 아니면 엔진 최소판 (setup_api.rs: 치던 글이 답이 되지 않게 가드가 본다)
        if self.setup.open {
            // 다 보이기 전·보인 뒤 잠깐 안(플러그인·타이머가 연 창, 조작 고르기 뒤에 이어 연 권한 모드 쪽)의 키는 창에 넘기지 않는다 (Esc는 늘 된다):
            // 보지 못한 숫자가 고른 줄(❯)을 옮겨 두면 그 뒤 Enter 둘로 답이 된다. 막기는 건다 (그 뒤 첫 답을 받지 않는다)
            let id = self.setup.id;
            if key.code != KeyCode::Esc && self.setup_gate.borrow().settling(id) {
                self.setup_gate.borrow_mut().key(id, crate::setup_api::KeyKind::Unbound);
                return Some(vec![]);
            }
            if self.setup_by_plugin() {
                return None;
            }
            return Some(self.setup_minimal_key(key));
        }
        if let Some(effects) = self.cmdline_key(key) {
            return Some(effects);
        }
        if let Some(c) = &self.confirm {
            // 사용자 키로 열지 않은 확인 창이 막 보였거나 아직 보이지 않을 때 친 키 (그 뒤 첫 예는 받지 않는다)
            self.confirm_gate.borrow_mut().key_seen(c.id);
            // 화면 플러그인의 확인 창이 맡아 다 보이면 키는 그 창으로 (App이 플러그인 호스트에 넘긴다, 아래 창들은 받지 않는다)
            if self.confirm_by_plugin() {
                return None;
            }
            // 엔진 최소판: 다 보이기 전(그리기 전·화면이 낮다)에는 예·둘째 갈래를 받지 않는다 (무엇을 지우는지 보지 않고 지우지 않게)
            let o = c.key(key);
            // 답이 아닌 키: 사용자 키로 열지 않은 확인 창이면 치던 글이 이어진다 (잠깐을 다시 잰다)
            if o == ConfirmOutcome::Wait || (o == ConfirmOutcome::Alt && c.alt.is_none()) {
                let id = c.id;
                self.confirm_gate.borrow_mut().typing(id);
            }
            if matches!(o, ConfirmOutcome::Yes | ConfirmOutcome::Alt) {
                let id = c.id;
                if self.confirm_gate.borrow().minimal != Some(id) {
                    self.warn(t!("confirm.not_shown"));
                    return Some(vec![]);
                }
                let ok = self.confirm_gate.borrow_mut().may_yes(id);
                if let Err(m) = ok {
                    self.warn(m);
                    return Some(vec![]);
                }
            }
            return Some(self.confirm_answer(o));
        }
        None
    }

    /// 다음으로 답을 기다리는 다른 세션
    fn next_waiting(&self) -> Option<String> {
        self.sessions.waiting_others(&self.session_id).first().map(|i| i.session_id.clone())
    }

    /// 엔진의 최소판 답 고르기가 포커스를 가졌을 때 먼저 받는 키 (플러그인 키맵보다 먼저). 쓰지 않는 키면 None.
    /// 플러그인의 답 창(맡아 보이는 창)이면 None: 그 창의 키맵이 받는다
    pub fn ask_key(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        if self.focus != WinName::PERMISSION {
            return None;
        }
        // 최소판이 맡았는데 그리지 못했다 (낮은 화면, 지난 이벤트를 다시 받는 중): 확정 키는 삼키고 까닭을 알린다 (다른 동작으로 새지 않게)
        if self.ask_minimal() && !self.ask_minimal_shown {
            let confirm = matches!(key.code, KeyCode::Enter | KeyCode::Char('1'..='9')) && !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
            if confirm {
                self.warn(t!("ask.not_shown_minimal"));
                return Some(vec![]);
            }
            return None;
        }
        if !self.ask_minimal_keys() {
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

    /// 맨 앞 요청을 엔진의 최소판 답 고르기가 맡는다: 맨 앞 요청을 맡아 지난 그림에 보인 플러그인 답 창(이름이 permission인 Lua 창)이
    /// 없다 (ask_api.rs). 아직 그리지 않았으면 최소판
    pub fn ask_minimal(&self) -> bool {
        let Some(front) = self.transcript.pending.first() else { return false };
        let g = self.ask_gate.borrow();
        let shown = g.claimed.as_deref() == Some(front.request_id()) && g.visible.as_ref().is_some_and(|(id, _)| id == front.request_id());
        !(shown && self.panels.borrow().win(WinName::PERMISSION).is_some_and(|w| !w.hidden))
    }

    /// 최소판 답 고르기가 키·붙여넣기·마우스를 받나: 최소판이 맨 앞 요청을 맡고, 지난 그림에 최소판을 (글 칸이 있게) 그렸다
    /// (지난 이벤트를 다시 받는 동안·배치에 자리가 없을 때처럼 그리지 않은 최소판이 보이지 않는 요청에 답하지 않게)
    pub fn ask_minimal_keys(&self) -> bool {
        self.ask_minimal() && self.ask_minimal_shown
    }

    /// 맨 앞 요청이 지금 답 창에 보인 지 잠깐([`crate::ask::SETTLE`])이 지났나: 플러그인이 맡아 보인 창이나 엔진 최소판
    fn front_ask_shown(&self) -> Result<(), String> {
        let Some(front) = self.transcript.pending.first() else { return Err(t!("state.no_pending").into_owned()) };
        if !self.ask_gate.borrow().by_user() {
            return Err(t!("ask.not_user").into_owned());
        }
        if self.ask_minimal_keys() {
            return match self.ask.as_ref() {
                Some(a) if a.shown_at.elapsed() >= a.settle => Ok(()),
                _ => Err(t!("ask.just_shown").into_owned()),
            };
        }
        let g = self.ask_gate.borrow();
        match &g.visible {
            Some((id, at)) if id == front.request_id() && !self.ask_minimal() => {
                if at.elapsed() >= g.settle {
                    Ok(())
                } else {
                    Err(t!("ask.just_shown").into_owned())
                }
            }
            _ => Err(t!("ask.not_shown").into_owned()),
        }
    }

    /// 최소판 답 고르기에 글을 쓰는 중이면 붙여 넣는다
    pub fn ask_paste(&mut self, text: &str) -> bool {
        self.focus == WinName::PERMISSION && self.ask_minimal_keys() && self.ask.as_mut().is_some_and(|a| a.paste(text))
    }


    pub fn in_turn(&self) -> bool {
        self.transcript.status.state.map(|s| s.in_turn()).unwrap_or(false)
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
        let id = self.history.last().map_or(1, |n| n.id + 1);
        self.history.push(Notice { id, level, msg: msg.clone(), at: now });
        if self.history.len() > HISTORY_MAX {
            self.history.remove(0);
            let first = self.history.first().map_or(0, |n| n.id);
            self.notify_gate.borrow_mut().prune(first);
        }
        if level > Level::Debug {
            self.notice = Some((msg, now));
        }
    }

    /// 떠 있는 알림 (시험)
    #[cfg(test)]
    pub fn live_notice_items(&self, max: usize) -> Vec<&Notice> {
        self.live_notices_any(max)
    }

    /// 떠 있는 알림 (새것부터, 몇 개까지: 맡은 것도). 답 창 때문에 알림 창을 그리지 못할 때 엔진이 보인다
    pub fn live_notices_any(&self, max: usize) -> Vec<&Notice> {
        self.history.iter().rev().filter(|n| n.level > Level::Debug && n.at.elapsed() <= n.level.ttl()).take(max).collect()
    }

    /// 떠 있을 알림 중 알림 창 플러그인이 맡지 않은 것 (새것부터, 몇 개까지): 엔진이 보인다 (notify_api.rs)
    pub fn unclaimed_notices(&self, max: usize) -> Vec<&Notice> {
        let g = self.notify_gate.borrow();
        self.history.iter().rev().filter(|n| n.level > Level::Debug && n.at.elapsed() <= n.level.ttl() && !g.claimed.contains(&n.id)).take(max).collect()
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
        self.md_cache_clear();
        true
    }

    /// 시간이 지난 알림을 지운다
    pub fn tick(&mut self) {
        if self.notice.as_ref().is_some_and(|(_, t)| t.elapsed() > NOTICE_TTL) {
            self.notice = None;
        }
        self.refresh_gate_file();
        self.refresh_canvas(Instant::now());
    }

    /// 보이는 canvas 파일이 바뀌었으면 다시 읽는다 (그릴 때 본문 버퍼를 다시 만든다, porchr#46)
    pub fn refresh_canvas(&mut self, now: Instant) {
        // 다른 탭의 canvas도 (돌아왔을 때 바뀐 글을 놓치지 않게)
        let shown: Vec<std::path::PathBuf> = self.tabs.all(&self.tab).flat_map(|t| t.canvas_paths().cloned()).collect();
        self.canvas.refresh(&shown, now);
    }

    /// 맨 앞 요청이 흐름의 문이면 보고 파일을 다시 읽는다 (`gate_file`). 읽지 못하면 요청에 담긴 글을 보인다
    pub fn refresh_gate_file(&mut self) {
        let path = self.transcript.pending.first().and_then(Ask::permission).and_then(crate::model::flow_gate).map(|g| g.report_path.to_string());
        self.gate_file = path.and_then(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t)));
    }

    /// 내장 키맵으로 키 하나 (플러그인이 없을 때). 자동완성 메뉴가 열려 있으면 ↑↓·Enter·Esc는 메뉴 것
    /// (Enter는 고른 줄이 있을 때만. 없으면 보내기). 흐린 글이 있으면 Tab은 받기
    pub fn handle_key(&mut self, key: &KeyEvent) -> Option<Effect> {
        match self.builtin_key(key)? {
            Bind::Act(a) => self.handle(a),
            Bind::Component(name) => {
                self.component_missing(name);
                None
            }
        }
    }

    /// 내장 키맵이 묶은 부품 동작을 등록한 화면 플러그인이 없다 (`--no-plugins`, 그 플러그인을 껐다)
    pub fn component_missing(&mut self, name: &str) {
        self.notify(t!("state.component_missing", name = name));
    }

    /// 엔진이 부른 부품 동작(`component_calls`)을 등록한 플러그인이 없다: 보통은 [`Self::component_missing`]. 질문 그림(`image.view`)은
    /// 그 그림 파일 경로를 알린다 (그림을 크게 보일 플러그인이 없어도 파일을 찾아 열 수 있게)
    pub fn component_call_missing(&mut self, name: &str, args: &serde_json::Value) {
        if name != "image.view" {
            return self.component_missing(name);
        }
        let at = args["index"].as_u64().unwrap_or(1).saturating_sub(1) as usize;
        let Some(img) = args["images"].get(at) else { return };
        let label = img["name"].as_str().unwrap_or_default();
        let path = img["path"].as_str().or(img["uri"].as_str()).unwrap_or_default();
        if img["missing"].as_bool() == Some(true) {
            self.notify(t!("state.image_path_missing", name = label, path = path));
        } else {
            self.notify(t!("state.image_path", name = label, path = path));
        }
    }

    /// 내장 키맵의 앞부분: 흐린 글 Tab, 자동완성 메뉴, 입력창 글자는 여기서 하고, 남은 동작(엔진 동작이나 부품 동작 이름)을 돌려준다.
    /// 플러그인 호스트는 그 이름으로 플러그인이 등록한 동작이 있으면 그것을 부른다 (화면 플러그인의 트리, plugin.rs)
    pub fn builtin_key(&mut self, key: &KeyEvent) -> Option<Bind> {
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
            KeyResult::Action(a) => Some(Bind::Act(a)),
            KeyResult::Component(n) => Some(Bind::Component(n)),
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
    /// 답 창에서 Esc로 입력창에 온 뒤 Tab 한 번에 돌아간다 (에이전트 줄의 "Tab 답 창으로")
    pub(crate) fn focus_order(&self) -> Vec<WinName> {
        // 시작 화면은 대화 자리 window들(아래 `bodies`)에 든다
        let mut v: Vec<(u16, WinName)> = crate::wins::BUILTIN.iter().filter(|b| b.name != WinName::START).filter_map(|b| b.tab.map(|t| (t, b.name))).filter(|(_, w)| self.usable(*w) == *w).collect();
        // 답 창은 요청이 있을 때 차례 2 (플러그인의 Lua 창이든 최소판이든)
        if self.usable(WinName::PERMISSION) == WinName::PERMISSION {
            v.push((crate::wins::PERMISSION_TAB, WinName::PERMISSION));
        }
        // 플러그인의 Lua 창은 `tab`을 준 것만 (같은 차례면 내장 창이 먼저)
        v.extend(self.panels.borrow().wins().iter().filter(|w| !w.hidden && w.cfg.focusable && w.name != WinName::PERMISSION).filter_map(|w| w.cfg.tab.map(|t| (t, w.name))));
        v.sort_by_key(|(t, w)| (*t, !w.is_builtin() && *w != WinName::PERMISSION));
        let mut out: Vec<WinName> = v.into_iter().map(|(_, w)| w).collect();
        // 대화 창 자리에 보이는 window 모두 (나눔 차례: 위·왼쪽부터)
        let bodies: Vec<WinName> = self.tab.shown().into_iter().filter_map(|id| self.tab.name_of(id)).collect();
        match out.iter().position(|w| *w == WinName::TRANSCRIPT) {
            Some(i) => {
                out.splice(i..=i, bodies);
            }
            None => {
                let at = out.iter().position(|w| self.win_tab(*w).is_some_and(|t| t > 3)).unwrap_or(out.len());
                out.splice(at..at, bodies);
            }
        }
        out
    }

    /// 포커스를 받는 창인가 (내장 창은 Tab 차례가 있는 창, Lua 창은 열렸고 숨지 않았고 `focusable`)
    pub(crate) fn win_focusable(&self, w: WinName) -> bool {
        if w == WinName::PERMISSION {
            return !self.transcript.pending.is_empty();
        }
        if w.is_builtin() {
            w.focusable()
        } else {
            self.panels.borrow().focus_ok(w)
        }
    }

    /// 창의 Tab 차례 (Lua 창은 플러그인이 정한다)
    pub(crate) fn win_tab(&self, w: WinName) -> Option<u16> {
        if w.is_builtin() || w == WinName::PERMISSION {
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

    /// 돌아가려는 창이 지금 없으면 탭의 지금 window (대개 대화 창: 트리를 닫았거나, 입력창을 껐거나, 답 창이 없어졌을 때,
    /// 대화 창·canvas window가 닫혔거나 크게 보기로 숨었을 때)
    pub(crate) fn usable(&self, f: WinName) -> WinName {
        match f {
            // 시작 화면이 지금 window면 입력창이 없다 (porchr#79): 지금 window (시작 화면)
            WinName::INPUT if !self.input_shown || self.tab.start_cur() => self.main_win(),
            WinName::START if self.tab.start_win().is_some_and(|id| self.tab.shown().contains(&id)) => WinName::START,
            WinName::START => self.main_win(),
            // 답 창은 요청이 있는 동안 늘 쓸 수 있다: 플러그인의 Lua 창이 맡아 보이거나, 아니면 엔진의 최소판
            WinName::PERMISSION if self.transcript.pending.is_empty() => self.main_win(),
            WinName::PERMISSION => WinName::PERMISSION,
            // 대화 창·session window·canvas window: 지금 탭에 보이는 window만
            f if f == WinName::TRANSCRIPT || crate::splits::canvas_id(f).is_some() || crate::splits::session_id(f).is_some() => {
                if self.tab.id_of(f).is_some_and(|id| self.tab.shown().contains(&id)) {
                    f
                } else {
                    self.main_win()
                }
            }
            // 플러그인의 Lua 창: 닫혔거나 숨었거나 포커스를 받지 않으면
            f if !f.is_builtin() && !self.panels.borrow().focus_ok(f) => self.main_win(),
            f => f,
        }
    }

    /// 탭의 지금 window의 이름 (마지막으로 포커스가 있던 대화 창·canvas window. 크게 보기로 숨었으면 보이는 것). 대개 `transcript`
    pub fn main_win(&self) -> WinName {
        let shown = self.tab.shown();
        let id = if shown.contains(&self.tab.cur) { self.tab.cur } else { shown.first().copied().unwrap_or(self.tab.cur) };
        self.tab.name_of(id).unwrap_or(WinName::TRANSCRIPT)
    }

    /// 세션이 지워졌다: 목록에서 뺀다
    pub fn remove_session(&mut self, id: &str) {
        self.sessions.list.retain(|i| i.session_id != id);
        // 탭의 buffer 목록에서도 (지금 세션이면 다른 세션으로 갈 때 app.rs가 그 자리를 바꾼다)
        if id != self.session_id {
            let o = self.tab.drop_session(id);
            if o.attach.is_some() {
                // 지금 세션이 아닌 세션을 빼서 지금 세션이 바뀌는 일은 없다
            }
        }
        // 다른 탭에서도 뺀다 (그 탭의 지금 세션이었으면 그 탭은 다른 세션이나 welcome: 그 탭으로 갈 때 붙는다)
        for t in self.tabs.others_mut() {
            t.drop_session(id);
        }
        if self.prev_session.as_deref() == Some(id) {
            self.prev_session = None;
        }
        self.other_marks.remove(id);
        self.other_inputs.remove(id);
        self.other_browse.remove(id);
        // 다시 받을 일이 없다: 버린 상태의 마지막 seq, window마다의 자리 (porchr-ui#40)
        self.dropped_seqs.remove(id);
        self.spots.retain(|(_, s), _| s != id);
    }

    /// 지금 세션이 지워진 뒤 갈 세션: 이 탭 목록에서 가장 최근에 보인 세션, 그다음 목록의 (보인 적 없는) 세션 차례로 (`buffer_subs`가 넣은 sub:
    /// 탭 모델의 `remove`와 같은 규칙, porchr#46). 지우는 중인 세션은 빼고 (porchr#25). 없으면 None (welcome: 새 세션을 만들지 않는다)
    pub fn next_after_removal(&self) -> Option<String> {
        let alive = |id: &str| id != self.session_id && self.sessions.get(id).is_some_and(|i| !i.deleting);
        self.tab.recent_sessions().find(|p| alive(p)).or_else(|| self.tab.list.iter().filter_map(|b| b.session()).find(|p| alive(p))).map(String::from)
    }

    /// 이 탭 목록에서 살아 있지 않은 세션(지운·지우는 중인 것과 `gone`)을 모두 뺀다: 갈 세션이 없어 welcome으로 갈 때
    pub(crate) fn drop_dead_sessions(&mut self, gone: &str) {
        let dead: Vec<String> = self
            .tab
            .list
            .iter()
            .filter_map(|b| b.session())
            .filter(|id| *id == gone || self.sessions.get(id).is_none_or(|i| i.deleting))
            .map(String::from)
            .collect();
        for id in dead {
            self.tab.drop_session(&id);
        }
        // 목록에 없이 보이던 지운 세션 (보통은 없다)
        self.tab.drop_session(gone);
    }

    /// 지우기 확인 창을 띄운다. sub가 딸린 main이 있으면 갈래가 둘이다: y 같이 지우기 / m main만.
    /// `porchr.action("session.delete", {ids}, fn)`이면 답한 뒤 그 콜백 (plugin.rs가 `confirm.cb`에 단다)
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
        self.open_confirm(Confirm { kind: "delete", title: t!("state.delete_title", n = ids.len()).into_owned(), lines, yes: vec![Effect::DeleteSessions(ids)], alt, ..Default::default() });
    }

    /// 확인 창을 띄운다: 번호를 붙인다 (맡기·답이 지금 확인 창 것인지 가린다). 떠 있던 확인 창은 바뀐다
    pub(crate) fn open_confirm(&mut self, mut c: Confirm) {
        let by_user = self.ask_gate.borrow().by_user();
        c.id = self.confirm_gate.borrow_mut().open(by_user);
        // 떠 있던 확인 창을 바꾸면 그것을 연 동작의 콜백은 "하지 않았다"로 (플러그인 호스트가 부른다)
        if let Some(cb) = self.confirm.as_ref().and_then(|o| o.cb) {
            self.confirm_dropped.push(cb);
        }
        self.confirm = Some(c);
    }

    /// 확인 창의 답 (최소판의 키, 화면 플러그인의 `porchr.confirm.answer`): 예·둘째 갈래면 할 일과 연 동작의 콜백, 아니오면 콜백만
    pub(crate) fn confirm_answer(&mut self, o: ConfirmOutcome) -> Vec<Effect> {
        match o {
            ConfirmOutcome::Yes => {
                let c = self.confirm.take();
                let cb = answered(c.as_ref().filter(|c| !c.cb_in_effects).and_then(|c| c.cb), Some("all"));
                c.map(|c| c.yes).unwrap_or_default().into_iter().chain(cb).collect()
            }
            // 둘째 갈래가 없는 확인 창이면 아무것도 하지 않는다 (창은 그대로)
            ConfirmOutcome::Alt if self.confirm.as_ref().is_some_and(|c| c.alt.is_none()) => vec![],
            ConfirmOutcome::Alt => {
                let c = self.confirm.take();
                let cb = answered(c.as_ref().filter(|c| !c.cb_in_effects).and_then(|c| c.cb), Some("main_only"));
                c.and_then(|c| c.alt).unwrap_or_default().into_iter().chain(cb).collect()
            }
            ConfirmOutcome::No => answered(self.confirm.take().and_then(|c| c.cb), None).into_iter().collect(),
            ConfirmOutcome::Wait => vec![],
        }
    }

    /// 플러그인을 다시 읽기 전에 (main.rs `reload_plugins`): 플러그인이 채운 엔진 상태를 지운다. 창 저장소·꾸미기 고리는
    /// 새 것으로 (새 호스트의 `start`가 제 것으로 바꾼다. 플러그인이 하나도 없어도 옛 Lua 창이 남지 않게), 맡기 상태는 맡은 것만 잊는다. 쓰던 글·세션·대화·입력창 켜기·떠 있는
    /// 엔진 창(처음 실행 창·확인 창: 새 화면 플러그인이 다시 맡는다)은 그대로
    pub fn forget_plugins(&mut self) {
        self.visual_stop();
        self.mode_label = None;
        self.cursor_shape = CursorShape::Default;
        self.vi_normal = false;
        self.which_key = None;
        self.showcmd = None;
        self.key_names.clear();
        self.screen_key_names.clear();
        self.start_keys = crate::keymap::builtin_start_keys().into_iter().filter(|(n, _, _)| !crate::keymap::screen_action(n)).collect();
        self.component_calls.clear();
        // 화면 묶음이 알린 슬래시 명령의 표: 새 호스트의 `start`가 다시 채운다 (호스트가 없으면 다 Claude에 간다)
        self.slash_commands.clear();
        self.action_calls.clear();
        self.panels = Default::default();
        self.decor = Default::default();
        self.images = Default::default();
        // 답 창·확인 창·처음 실행 창의 막기(번호·보인 때·치던 글·이른 키)는 남기고 맡은 것만 잊는다: 새 호스트가 이것을 넘겨받는다
        // (`PluginHost::carry_gates`). 알림·메뉴 맡기는 새로
        self.ask_gate.borrow_mut().forget_claims();
        self.confirm_gate.borrow_mut().forget_claims();
        self.setup_gate.borrow_mut().forget_claims();
        self.notify_gate = Default::default();
        self.pick_gate = Default::default();
        // Lua 창에 포커스가 있었으면 입력창으로 (그 창은 없어졌다)
        if !self.focus.is_builtin() {
            self.set_focus(WinName::INPUT);
        }
    }

    /// 처음 실행 창을 연다 (setup_api.rs): 번호를 붙이고, 켤 때도 사용자 키도 아닌 때 열었으면 보인 뒤 잠깐 답을 받지 않는다
    pub fn setup_show(&mut self, info: porchr_proto::AgentSetup, auto: bool, by_user: bool) {
        let id = self.setup_gate.borrow_mut().open(!auto && !by_user);
        self.setup.show(info, auto, id);
    }

    /// 조작 고르기 쪽 뒤에 이어 여는 권한 모드 쪽: 켤 때의 처음 실행이지만 보인 뒤 0.3초 막는다. 조작을 고른 키 뒤로 다시 읽기·코어
    /// 호출 동안 친 키는 첫 그림 뒤에 읽혀 "보이기 전 키"로 잡히지 않는다 (느려 보여 한 번 더 친 `2⏎`가 보지 못한 권한 모드를 정하지 않게)
    pub fn setup_show_chained(&mut self, info: porchr_proto::AgentSetup) {
        let id = self.setup_gate.borrow_mut().open(true);
        self.setup.show(info, true, id);
    }

    /// 처음 실행 창의 조작 고르기 쪽을 연다: 권한 모드 쪽과 같은 번호·가드
    pub fn setup_show_keymap(&mut self, page: crate::setup::KeymapPage, auto: bool, by_user: bool) {
        let id = self.setup_gate.borrow_mut().open(!auto && !by_user);
        self.setup.show_keymap(page, auto, id);
    }

    /// 닫은 쪽이 권한 모드 쪽으로 이어야 하는 조작 고르기 쪽이었으면 그 일 (한 번만)
    pub(crate) fn setup_chain(&mut self) -> Vec<Effect> {
        if std::mem::take(&mut self.setup.chain_pending) {
            vec![Effect::SetupChain]
        } else {
            vec![]
        }
    }

    /// 화면 플러그인의 처음 실행 창(이름이 setup인 Lua 창)이 지금 창을 맡아 지난 그림에 다 보였나: 그동안 키는 모두 그 창으로
    pub fn setup_by_plugin(&self) -> bool {
        self.setup.open && self.setup_gate.borrow().visible == Some(self.setup.id)
    }

    /// 처음 실행 창의 답 (최소판의 Enter, 화면 플러그인의 `porchr.setup.answer`): 지금 창이고 창이 보인 답일 때만 (받을 수 있나는 가드가 봤다)
    pub(crate) fn setup_answered(&mut self, id: u64, choice: &str) -> Vec<Effect> {
        // 조작 고르기 쪽: 그 쪽이 보인 이름일 때만. 권한 모드 쪽으로 잇는 것은 답을 남기고 다시 읽은 뒤 (app.rs)
        if let Some(k) = self.setup.keymap.as_ref().filter(|_| self.setup.open && self.setup.id == id) {
            if !k.choices.iter().any(|c| c.name == choice) {
                self.warn(t!("setup.closed"));
                return vec![];
            }
            let chain = k.then_permission;
            self.setup.close();
            self.setup.chain_pending = false;
            return vec![Effect::SetupKeymapSet { name: choice.to_string(), chain }];
        }
        let agent = match self.setup.info.as_ref() {
            Some(info) if self.setup.open && self.setup.id == id && info.choices.iter().any(|c| c.choice == choice) => info.agent.clone(),
            _ => {
                self.warn(t!("setup.closed"));
                return vec![];
            }
        };
        self.setup.close();
        vec![Effect::SetupSet(agent, choice.to_string())]
    }

    /// 엔진 최소판 처음 실행 창의 키 (모든 키를 받는다): 고르기는 최소판이, 답은 가드가 받을 때만
    fn setup_minimal_key(&mut self, key: &KeyEvent) -> Vec<Effect> {
        use crate::setup::KeyOut;
        use crate::setup_api::KeyKind;
        let id = self.setup.id;
        let out = self.setup.key(key);
        let gate = self.setup_gate.clone();
        // 키의 갈래 (화면 플러그인 창의 키와 같게: Enter·숫자는 막기를 바꾸지 않고, ↑↓는 풀고, 받지 않은 키는 건다)
        let kind = match out {
            KeyOut::Answer(_, ref choice) => {
                let ok = gate.borrow_mut().may_answer(id, true);
                match ok {
                    Ok(()) => return self.setup_answered(id, choice),
                    Err(m) => self.warn(m),
                }
                KeyKind::BoundChar
            }
            KeyOut::Close => return self.setup_chain(),
            KeyOut::Nothing | KeyOut::Picked => KeyKind::BoundChar,
            KeyOut::Moved => KeyKind::BoundOther,
            KeyOut::Ignored => KeyKind::Unbound,
        };
        // 막은 답 뒤에도 (보인 뒤 잠깐 안이면 다시 건다: 플러그인 창과 같다)
        if self.setup.open && self.setup.id == id {
            gate.borrow_mut().key(id, kind);
        }
        vec![]
    }

    /// 화면 플러그인의 확인 창(이름이 confirm인 Lua 창)이 지금 확인 창을 맡아 지난 그림에 다 보였나: 그동안 키는 모두 그 창으로
    pub fn confirm_by_plugin(&self) -> bool {
        self.confirm.as_ref().is_some_and(|c| self.confirm_gate.borrow().visible == Some(c.id))
    }

    /// 세션 id 전체를 복사한다 (`session.yank`, 화면 플러그인의 세션 정보 창 `y`)
    fn yank_session_id(&mut self, id: &str) -> Option<Effect> {
        let what = t!("state.yank_session_id");
        if self.clipboard {
            self.notify(t!("state.tree_yanked", what = what, text = id));
        } else {
            self.notify(t!("state.tree_yanked_register", what = what, text = id));
        }
        self.yanked(Some(Register::chars(id.to_string())))
    }

    /// `session.new_sub`: 지금 세션이 main이면 그 아래, sub면 그 main 아래에, 지금 세션의 폴더로 (sub의 폴더는 main의 폴더나 그 아래다)
    fn new_sub_session(&mut self) -> Option<Effect> {
        let cwd = self.sessions.get(&self.session_id).map(|i| i.cwd.clone()).unwrap_or_else(|| self.cwd.clone());
        let parent = self.main_of(&self.session_id);
        Some(Effect::NewSubSession { parent, cwd })
    }

    /// 지금 세션의 main에 딸린 도는 sub (입력창 밑 줄과 `subs.jump`): 턴 중이거나 우편함에 전할 글이 있는 sub
    /// (같이 도는 sub 상한이 세는 것과 같다), 만든 차례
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

    /// 입력창을 그리나. 켜 두었어도 답 창(권한 요청·질문·계획 승인)이 뜨면 숨긴다.
    /// 입력창에 있는 동안(INSERT로 쓰는 중)은 둔다: 쓰던 글이 손 밑에서 사라지지 않게. Esc 등으로 나가면 숨는다
    pub fn input_visible(&self) -> bool {
        // 시작 화면이 지금 window인 동안은 입력창이 없다 (porchr#79)
        self.input_shown && !self.tab.start_cur() && (self.transcript.pending.is_empty() || self.focus == WinName::INPUT)
    }

    /// Ctrl+h/j/k/l: 그쪽 옆 창으로 (화면 위 자리로, nvim `wincmd`). 그쪽 가장 가까운 줄에 창이 여럿이면 최근에 있던 창
    /// (트리에서 오른쪽은 들어오기 전 창). 떠 있는 트리는 붙었을 때의 자리로 친다 (좁은 화면에서도 Ctrl+h로 트리에 들어간다).
    /// 가장자리면 tmux 패인으로 넘긴다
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
                // 답 창에서 나가면 돌아갈 창 (Esc). 곁 창(트리)에서 들어오면 그 앞의 것을 그대로 둔다 (곁 창을 나가는 길이었다)
                if self.focus != WinName::TREE {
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

    /// 그 창을 포커스 모양으로 그리나 (테두리 색·대화 창의 고른 블록 표·찾은 글 칠하기). 포커스가 떠 있는 modal Lua 창(목록 창·글 받는 창)에
    /// 있으면 그 창을 연 창(그 앞에 있던, 아직 있는 창)이 포커스 모양 그대로다: 옮기기 전 엔진 목록 창은 포커스를 그 창에 둔 채 떠 있었다.
    /// 터미널 커서·키는 늘 진짜 포커스
    pub fn looks_focused(&self, w: WinName) -> bool {
        if self.focus == w {
            return true;
        }
        let p = self.panels.borrow();
        let modal_float = |n: WinName| p.win(n).is_some_and(|x| x.cfg.modal && x.cfg.float.is_some());
        if !modal_float(self.focus) {
            return false;
        }
        let alive = |n: WinName| n.is_builtin() || p.win(n).is_some();
        self.wins.recent_first().find(|n| *n != self.focus && alive(*n) && !modal_float(*n)) == Some(w)
    }

    /// 포커스가 떠 있는 modal Lua 창(목록 창·글 받는 창)에 있으면 그 창을 연 창 (그 앞에 있던, 아직 있는 창). 마우스로 그 창 밖의 포커스를
    /// 받지 않는 곳을 누르면 이 창으로 돌려준다 (mouse.rs)
    pub fn modal_opener(&self) -> Option<WinName> {
        let p = self.panels.borrow();
        let modal_float = |n: WinName| p.win(n).is_some_and(|x| x.cfg.modal && x.cfg.float.is_some());
        if !modal_float(self.focus) {
            return None;
        }
        let alive = |n: WinName| n.is_builtin() || p.win(n).is_some_and(|x| !x.hidden && x.cfg.focusable);
        self.wins.recent_first().find(|n| *n != self.focus && alive(*n) && !modal_float(*n)).map(|n| self.usable(n))
    }

    pub fn set_focus(&mut self, f: WinName) {
        // 떠나는 창도 적는다 (창 이동이 최근에 있던 창을 고른다: 바꾸기 전 포커스를 그리기 전에 바꿨어도)
        self.wins.note_focus(self.focus);
        // 다른 session window(`transcript.<번호>`)로 가면 그 window가 lead: 이름이 `transcript`가 되고 보기를 맞바꾼다 (porchr#51)
        let mut f = f;
        let before = self.lead_win;
        if let Some(id) = crate::splits::session_id(f).filter(|id| self.tab.win(*id).is_some_and(|w| w.buf.convo())) {
            self.tab.note_cur(id);
            f = WinName::TRANSCRIPT;
        }
        self.sync_lead();
        let other_window = self.lead_win != before;
        // flash 찾기(`s`가 키를 기다리는 중, 글자 찾기 칠)는 그 창을 떠나면 바로 끝난다: 답 창 등에서 돌아와 친 키를 먹거나 칠이 다시 보이지 않게.
        // 다른 session window로 가도 (본문 버퍼가 바뀐다)
        if self.flash.as_ref().is_some_and(|fl| fl.win != f || other_window) {
            self.flash = None;
        }
        // 본문 버퍼는 들어가는 window의 것 (canvas window), 아니면 대화 창의 것
        self.use_body(if self.is_canvas_win(f) { f } else { WinName::TRANSCRIPT });
        if let Some(id) = self.tab.id_of(f) {
            self.tab.note_cur(id);
        }
        if f == WinName::TRANSCRIPT && (self.focus != WinName::TRANSCRIPT || other_window) {
            let view = self.body_view();
            let so = crate::view::input_scrolloff(view.height);
            if let Some(i) = self.peek.take().filter(|i| *i < self.transcript.items.len()) {
                // 미리 보던 블록으로 (`porchr.transcript.peek`: 대화 창이 그 블록을 보이고 있었다)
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
            // 마지막 블록이 숨긴·접힌 작업 과정 안이면 줄 있는 블록으로 (porchr#62)
            self.keep_selected_shown();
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

    /// Work 범위와 블록마다 덮개 (그리기·키마다 여러 번 센다: 대화 글에 담아 둔 것, [`Transcript::work_layout`])
    fn work_layout(&self) -> (Rc<Vec<std::ops::Range<usize>>>, Rc<Vec<Cover>>) {
        self.transcript.work_layout(self.hide_work)
    }

    /// 작업 과정(Work) 보기에서 블록마다 어떻게 보이나 (porchr#62)
    pub fn work_cover(&self) -> Rc<Vec<Cover>> {
        self.work_layout().1
    }

    /// 블록 i가 든 Work의 범위
    pub fn work_of(&self, i: usize) -> Option<std::ops::Range<usize>> {
        let spans = self.work_layout().0;
        let k = spans.partition_point(|r| r.end <= i);
        spans.get(k).filter(|r| r.contains(&i)).cloned()
    }

    /// 도는 턴의 마지막 Work의 첫 블록: 턴이 도는 중이고 그 Work 뒤에 턴 끝 줄도 마지막 글도 아직 없다 (접힌 줄의 "진행 중". 흐르는 답 글은
    /// 그 턴의 마지막 글이라 Work의 일이 아니다)
    pub(crate) fn running_work(&self) -> Option<usize> {
        if !self.transcript.status.state.is_some_and(|s| s.in_turn()) {
            return None;
        }
        let spans = self.work_layout().0;
        let last = spans.last()?;
        let t = &self.transcript;
        let ended = (last.end..t.items.len()).any(|j| matches!(t.items[j], Item::TurnEnd { .. }) || t.block_role(j) == porchr_proto::WorkRole::Text);
        (!ended).then_some(last.start)
    }

    /// 블록 i의 줄이 그대로 보이지 않나 (접힌 Work 줄의 첫 블록이거나, 그 뒤로 덮였거나, 숨긴 Work)
    pub fn is_hidden(&self, i: usize) -> bool {
        self.work_cover().get(i).is_some_and(|c| *c != Cover::Shown)
    }

    /// 블록 i가 든 Work를 보이게 한다: 접혔으면 펴고, 숨김 동안이면 그 Work만 펼쳐 보인다 (숨김을 켜고 끌 때 다시 숨고 접혀 있던 것은
    /// 다시 접는다). 바뀌었으면 true
    pub(crate) fn show_work_at(&mut self, i: usize) -> bool {
        if !self.is_hidden(i) {
            return false;
        }
        let Some(r) = self.work_of(i) else { return false };
        let key = self.transcript.block_key(r.start);
        let w = &self.transcript.work;
        if self.hide_work {
            if w.revealed(key) && !w.folded(key) {
                return false;
            }
            self.transcript.work.reveal(key)
        } else {
            w.folded(key) && self.transcript.work.set_folded(key, false)
        }
    }

    /// 블록 i로 뛰기 전에: 접힌·숨긴 Work 안이면 그 Work를 보이게 한다 (플러그인의 `transcript.jump`·백그라운드 작업 블록·세션 찾기 결과로 갈
    /// 때, 원문을 보러 가는 길이다). 바뀌었으면 본문을 다시 만든다
    pub(crate) fn reveal_block(&mut self, i: usize) {
        if self.show_work_at(i) {
            crate::view::rebuild_body(self);
        }
    }

    /// k번째(0부터) 보이는 블록 (숫자 `G`·`gg`: 접힌 Work 줄은 한 블록, 숨긴 Work는 없다)
    fn nth_shown(&self, k: usize) -> usize {
        let cover = self.work_cover();
        let shown: Vec<usize> = (0..cover.len()).filter(|&j| cover[j].has_rows()).collect();
        shown.get(k).or(shown.last()).copied().unwrap_or(0)
    }

    /// 블록 i에 줄이 없으면 줄이 있는 블록: 접힌 Work의 둘째부터는 그 접힌 줄, 숨긴 Work는 그 앞(없으면 뒤) 보이는 블록
    pub(crate) fn shown_block(&self, i: usize) -> usize {
        let cover = self.work_cover();
        // 블록이 하나도 없는 대화 창 (새 세션에서 블록 이동): 그대로 (빈 목록의 [0]을 읽지 않게)
        if cover.is_empty() {
            return i;
        }
        let i = i.min(cover.len() - 1);
        (0..=i).rev().find(|&j| cover[j].has_rows()).or_else(|| (i + 1..cover.len()).find(|&j| cover[j].has_rows())).unwrap_or(i)
    }

    /// 고른 블록이 줄 없는 블록이면 줄이 있는 블록으로: 접힌 Work면 그 접힌 줄, 숨긴 Work면 앞(없으면 뒤)의 보이는 블록. 도는 턴에서
    /// 지금까지의 마지막 글을 고른 채 도구가 오면 그 글이 자라는 Work에 든다 (porchr#62): 대화 창의 동작을 받을 때·대화 창 줄을 만들 때
    /// (window마다)·다른 window의 보기를 가져올 때 부른다. 이벤트마다 부르지 않는다 (덮개를 다시 세면 세션 받기가 이벤트 수 × 블록 수가 된다)
    pub(crate) fn keep_selected_shown(&mut self) {
        if self.work_cover().get(self.selected).is_some_and(|c| !c.has_rows()) {
            self.selected = self.shown_block(self.selected);
        }
    }

    /// 보이는 블록으로 n번 (`j` `k` 블록 이동): 접힌 Work는 한 블록, 숨긴 Work는 없는 블록으로 센다. 끝이면 거기서 멈춘다
    fn block_step_shown(&self, from: usize, delta: isize) -> isize {
        let cover = self.work_cover();
        let mut at = self.shown_block(from);
        for _ in 0..delta.unsigned_abs() {
            let next = if delta > 0 { (at + 1..cover.len()).find(|&j| cover[j].has_rows()) } else { (0..at).rev().find(|&j| cover[j].has_rows()) };
            match next {
                Some(j) => at = j,
                None => break,
            }
        }
        at as isize
    }

    /// 덮개가 바뀐 뒤: 본문을 다시 만들고, 고른 블록과 글자 커서가 그대로 보이지 않는 블록에 있었으면 그 줄이 있는 블록으로 (접힌 Work면 접힌 줄).
    /// 그대로 보이는 블록 안 커서 자리는 지킨다 (canvas window에 포커스가 있으면 대화 창의 본문 버퍼는 바꿔 둔 것이다: 글자 커서는 그대로)
    fn settle_cover(&mut self) {
        self.selected = self.shown_block(self.selected);
        let cursor_item = (self.transcript_cursor() && !self.body.is_empty()).then(|| self.body.item_of(self.body.cursor()));
        crate::view::rebuild_body(self);
        if let Some(i) = cursor_item.filter(|&i| self.is_hidden(i)) {
            self.body.goto_item(self.shown_block(i));
        }
    }

    /// 작업 과정 숨김을 켜고 끈다 (`transcript.toggle_work`, porchr#62). 숨김 동안 찾기·뛰기로 편 Work도 다시 숨고 그때 펴진 것은 다시 접힌다.
    /// 끄면 Work마다 펼침·접힘이 그대로 돌아온다
    fn toggle_work(&mut self) {
        self.hide_work = !self.hide_work;
        // 숨김은 그 porchr-ui 전체에 걸린다: 다른 window가 보이는 세션(든 상태)의 것도
        if self.transcript.work.has_revealed() {
            self.transcript.work.clear_revealed();
        }
        for p in self.held.values_mut().filter(|p| p.transcript.work.has_revealed()) {
            p.transcript.work.clear_revealed();
        }
        self.settle_cover();
        self.notify(if self.hide_work { t!("state.work_hidden") } else { t!("state.work_shown") });
    }

    /// 본문 버퍼 줄 `row`가 접힌 Work 줄이면 그 Work의 첫 블록 (마우스로 누른 줄)
    pub(crate) fn work_head_at_row(&self, row: usize) -> Option<usize> {
        let item = self.body.rows.get(row).map(|r| r.item)?;
        let head = matches!(self.work_cover().get(item), Some(Cover::Head(_)));
        (head && self.body.item_start(item).is_some_and(|p| self.body.row_of(p) == row)).then_some(item)
    }

    /// 접힌 Work 줄(Work의 첫 블록 `head`)을 편다
    pub(crate) fn open_work(&mut self, head: usize) {
        let key = self.transcript.block_key(head);
        self.transcript.work.set_folded(key, false);
        crate::view::rebuild_body(self);
        if self.transcript_cursor() && !self.body.is_empty() {
            self.body.goto_item(head);
        }
    }

    /// 블록 i가 든 편 Work를 접는다: 고른 블록·커서는 접힌 줄로. 접었으면 true
    fn close_work_at(&mut self, i: usize) -> bool {
        let Some(r) = self.work_of(i) else { return false };
        let key = self.transcript.block_key(r.start);
        if self.transcript.work.folded(key) {
            return false;
        }
        self.transcript.work.set_folded(key, true);
        self.selected = r.start;
        crate::view::rebuild_body(self);
        if self.transcript_cursor() && !self.body.is_empty() {
            self.body.goto_item(r.start);
        }
        true
    }

    /// 모든 Work를 접거나 편다 (zM zR). 바뀐 것이 있으면 true (본문은 부른 쪽이 다시 만든다)
    fn fold_every_work(&mut self, folded: bool) -> bool {
        let spans = self.work_layout().0;
        let keys: Vec<u64> = spans.iter().map(|r| self.transcript.block_key(r.start)).filter(|&k| self.transcript.work.folded(k) != folded).collect();
        if keys.is_empty() {
            return false;
        }
        let w = &mut *self.transcript.work;
        for k in keys {
            w.set_folded(k, folded);
        }
        true
    }

    pub fn handle(&mut self, a: Action) -> Option<Effect> {
        self.handle_n(a, None)
    }

    /// 대화 글의 파일 경로·도구 블록(Write·Edit)의 파일·canvas 안 상대 링크를 canvas buffer로 연다 (`open.file`·`open.file_split`·
    /// `open.file_tab`, porchr#46): `gf`는 `canvas.open`의 `where = "auto"`와 같은 자리, `<C-w>f`는 아래로 나눠서, `<C-w>gf`는 새 탭에.
    /// 캔버스(세션 main 폴더의 `.porchr/canvas/` 아래 `.md`)가 아니면 읽지 않고 알리기만 (porchr#47)
    pub(crate) fn open_file_under_cursor(&mut self, wh: crate::bufwin::Where) -> Option<Effect> {
        let Some(path) = self.path_under_cursor() else {
            self.notify(t!("canvas.no_path"));
            return None;
        };
        if !path.exists() {
            self.notify(t!("canvas.no_file", path = crate::view::home_short(&path.to_string_lossy())));
            return None;
        }
        self.open_canvas(path, wh)
    }

    /// 숫자 접두(vim count)와 함께. 세는 동작만 쓴다: 줄·블록 이동은 그만큼 움직이고, 처음·끝(`gg`·`G`)은 그 번째 줄로 간다.
    /// 다른 동작은 한 번만 한다 (`3 Space fn`이 세션을 셋 만들지 않게)
    pub fn handle_n(&mut self, a: Action, count: Option<usize>) -> Option<Effect> {
        let n = count.unwrap_or(1).max(1) as isize;
        // 고른 블록이 그사이(그리기 전에 온 이벤트로) 자란 작업 과정에 들었으면 줄 있는 블록에서 (porchr#62)
        if self.focus == WinName::TRANSCRIPT {
            self.keep_selected_shown();
        }
        // welcome 상태(세션이 없다): 지금 세션에 하는 동작은 알리기만 (글을 보내면 새 세션을 연다)
        if self.welcome() && needs_session(a) {
            self.notify(t!("canvas.no_session"));
            return None;
        }
        match a {
            Action::Submit => {
                let text = self.input.text().trim();
                if text.is_empty() {
                    return None;
                }
                // porchr가 맡는 슬래시 명령(화면 묶음이 알린 표: `/model` → 세션 spec 창 등)은 에이전트에 보내지 않고 그 동작을 부른다. 턴이
                // 도는 중에도 (바꾼 모델·effort는 코어가 그 턴 끝에 보낸다). 쓴 명령은 입력창에서 지운다 (Claude Code 터미널의 `/model`처럼)
                if let Some((cmd, args)) = crate::slash::find(&self.slash_commands, text) {
                    let action = cmd.action.clone();
                    self.input.clear();
                    self.completion = None;
                    self.compl_ghost = None;
                    self.action_calls.push((action, args));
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
            Action::HistoryPrev => return self.history_prev(),
            Action::HistoryNext => self.history_next(),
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
                // 시작 화면이 지금 window면 입력창이 없다: 그대로 시작 화면 (porchr#79)
                let f = self.usable(WinName::INPUT);
                self.set_focus(f);
            }
            // 대화 창은 읽기 전용 버퍼: 이동·고르기·복사만. 다른 창에서 vim 편집은 먹지 않는다
            a if a.is_edit() && self.focus == self.body_win => return self.body_edit(a, count),
            a if a.is_edit() && self.focus != WinName::INPUT => {}
            Action::Motion(m) => {
                // normal·visual의 `j` `k`: 숫자가 없으면 화면 줄 (LazyVim)
                let m = if self.vi_normal { m.display(count) } else { m };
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
            // 글자 커서 모드: 커서를 블록 처음으로. `block.prev`(porchr-nvim `[[`)는 블록 가운데면 먼저 그 블록 처음으로 (vim `[[`처럼)
            Action::BlockNext | Action::BlockPrev if self.body_cursor() && !self.body.is_empty() => {
                // 접힌 작업 과정은 한 블록, 숨긴 작업 과정은 없는 블록으로 센다 (porchr#62)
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
            // 접힌 작업 과정(Work) 줄 (porchr#62): 펴면 그 Work가 보인다. 접기는 할 것이 없다 (Work 바깥 접기가 없다)
            Action::BlockToggle | Action::BlockFull | Action::BlockOpen | Action::BlockToggleAll | Action::BlockReveal
                if matches!(self.work_cover().get(self.selected), Some(Cover::Head(_))) =>
            {
                self.open_work(self.selected);
            }
            Action::BlockClose | Action::BlockCloseAll if matches!(self.work_cover().get(self.selected), Some(Cover::Head(_))) => {}
            // 질문 밑 그림 줄 (블록 단위면 그림이 붙은 질문 블록): 화면 플러그인이 그 그림부터 보인다 (porchr#35)
            Action::BlockToggle if self.shown_image().is_some() => {
                if let Some((item, k)) = self.shown_image() {
                    self.view_images(item, k);
                }
            }
            // `/clear` 이어짐 줄, 받은 글·끝 보고 줄 (보낸 세션): 그 세션으로
            Action::BlockToggle if self.transcript.items.get(self.selected).and_then(Item::linked_session).is_some() => {
                let id = self.transcript.items[self.selected].linked_session().unwrap_or_default().to_string();
                // 보낸 세션·이어짐 줄이 가리키는 세션을 지웠으면 바꾸기 오류 대신 알린다
                if self.sessions.get(&id).is_none() {
                    self.notify(t!("state.peer_gone", id = crate::sessions::short(&id)));
                    return None;
                }
                return Some(Effect::SwitchSession(id));
            }
            // 조율 도구 블록이 가리키는 세션이 하나면 그 세션으로. 펴기·접기는 zo zc
            Action::BlockToggle if self.tool_session_target().is_some() => {
                return self.tool_session_target().map(Effect::SwitchSession);
            }
            Action::BlockToggle | Action::BlockFull | Action::BlockClose => {
                let changed = self.transcript.items.get_mut(self.selected).map(|item| match a {
                    Action::BlockFull => item.open_full(),
                    Action::BlockClose => item.close_one(),
                    _ => item.toggle(),
                });
                match changed {
                    // 블록 글이 바뀌니 커서는 그 블록 처음으로
                    Some(true) if self.body_cursor() => self.body.goto_item(self.selected),
                    // zc: 그 블록이 이미 접혔거나 접을 수 없으면 그 블록이 든 Work를 접는다 (vim에서 접힌 접기의 zc가 바깥 접기를 접듯이)
                    Some(false) if a == Action::BlockClose => {
                        self.close_work_at(self.selected);
                    }
                    _ => {}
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
            // 답 창을 거치지 않고 바로 답하는 동작 (플러그인용). 맨 앞 요청이 권한 요청이고, 답 창(플러그인 창이나 최소판)에 지금 보인 지
            // 잠깐이 지났을 때만 (보지 못한 요청에 답하지 않게)
            Action::PermissionAllow | Action::PermissionDeny => {
                if let Err(m) = self.front_ask_shown() {
                    self.warn(m);
                    return None;
                }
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
            // 답 창에서 나가기 (답 창 플러그인의 Esc): 엔진 최소판의 Esc와 같은 곳으로
            Action::AskLeave => {
                if self.focus == WinName::PERMISSION {
                    let back = if self.prev_focus == WinName::PERMISSION { WinName::INPUT } else { self.prev_focus };
                    self.set_focus(self.usable(back));
                }
            }
            Action::SearchSessionsWord => self.search_all_word(),
            Action::WinCursorDown | Action::WinCursorUp | Action::WinCursorFirst | Action::WinCursorLast | Action::WinCursorHalfDown | Action::WinCursorHalfUp => self.panel_cursor(a, count),
            Action::SessionDelete => self.confirm_delete(vec![self.session_id.clone()]),
            Action::SessionCloseAgent => return self.close_agent(""),
            Action::UsageRefresh => return Some(Effect::LoadUsage),
            Action::PermissionModeNext => return Some(Effect::PermissionModeNext),
            Action::SessionYank => return self.yank_session_id(&self.session_id.clone()),
            Action::TranscriptToggleWork => self.toggle_work(),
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
            Action::SetupPermission => return Some(Effect::SetupOpen(self.ask_gate.borrow().by_user())),
            Action::SetupKeymap => return Some(Effect::SetupKeymapOpen(self.ask_gate.borrow().by_user())),
            Action::Compl(c) => self.completion_action(c),
            Action::InputToggle => {
                self.input_shown = !self.input_shown;
                if self.input_shown {
                    let f = self.usable(WinName::INPUT);
                    self.set_focus(f);
                } else if self.focus == WinName::INPUT {
                    self.set_focus(WinName::TRANSCRIPT);
                }
            }
            // 글을 받는 모드로 바꾸는 일은 플러그인 호스트가 한다 (plugin.rs)
            Action::InputOpen => {
                self.input_shown = true;
                let f = self.usable(WinName::INPUT);
                self.set_focus(f);
            }
            Action::WindowLeft | Action::WindowDown | Action::WindowUp | Action::WindowRight => return self.window_move(a),
            // buffer 목록·window 나누기 (bufwin.rs, porchr#46)
            Action::BufferNext
            | Action::BufferPrev
            | Action::BufferOther
            | Action::BufferMoveNext
            | Action::BufferMovePrev
            | Action::BufferClose
            | Action::BufferCloseOthers
            | Action::BufferCloseLeft
            | Action::BufferCloseRight
            | Action::WindowSplit
            | Action::WindowVsplit
            | Action::WindowClose
            | Action::WindowOnly
            | Action::WindowNext
            | Action::WindowPrev
            | Action::WindowWider
            | Action::WindowNarrower
            | Action::WindowTaller
            | Action::WindowShorter
            | Action::WindowEqual
            | Action::WindowMaximize => return self.buffer_window_action(a, count),
            Action::TabNew | Action::TabNext | Action::TabPrev | Action::TabFirst | Action::TabLast | Action::TabClose | Action::TabOnly => {
                return self.tab_action(a, count)
            }
            Action::Cancel => return Some(Effect::Cancel),
            Action::NewSession => return Some(Effect::NewSession(None)),
            Action::StartNew => return self.start_new(),
            Action::SnapshotRestore => return Some(Effect::RestoreSnapshot),
            Action::NewSubSession => return self.new_sub_session(),
            Action::SessionFork => return Some(Effect::ForkSession { session_id: self.session_id.clone(), then_prompt: None }),
            Action::TasksJump => self.tasks_jump(),
            Action::SubsJump => return self.subs_jump(),
            Action::FlowHandoff => self.flow_handoff_confirm(),
            Action::Reconnect => return Some(Effect::Reconnect),
            Action::Quit => return Some(Effect::Quit),
            // 찾기·턴 점프·마크 (jump.rs)
            Action::SearchForward | Action::SearchBackward => self.search_open(a == Action::SearchBackward, count),
            Action::SearchNext | Action::SearchPrev => self.search_repeat(a == Action::SearchNext, count),
            Action::SearchWordForward | Action::SearchWordBackward => self.search_word(a == Action::SearchWordBackward, count, true),
            Action::SearchPartForward | Action::SearchPartBackward => self.search_word(a == Action::SearchPartBackward, count, false),
            Action::SearchDeclaration => self.search_declaration(),
            Action::SearchClear => self.search_clear(),
            Action::TurnNext | Action::TurnPrev => self.turn_step(a == Action::TurnNext, n as usize),
            Action::LinkNext | Action::LinkPrev => self.link_step(a == Action::LinkNext, n as usize),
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
            Action::AgentLogin => return Some(Effect::AgentLogin { agent: self.login_agent() }),
            Action::PasteImage => return self.paste_image(),
            Action::CharInfo | Action::ByteInfo | Action::PositionInfo => self.cursor_info(a),
            Action::OpenUnderCursor => return self.open_under_cursor(),
            Action::OpenFile => return self.open_file_under_cursor(crate::bufwin::Where::Auto),
            Action::OpenFileSplit => return self.open_file_under_cursor(crate::bufwin::Where::Below),
            Action::OpenFileTab => return self.open_file_under_cursor(crate::bufwin::Where::Tab),
            Action::CanvasOpenLast => return self.open_last_canvas(),
            // 연산자를 기다릴 때만 뜻이 있다 (plugin.rs). `s`는 키 처리기가 이어지는 키를 받는다 (flash.rs)
            Action::OpForceChar | Action::OpForceLine | Action::OpForceBlock | Action::NormalOnce | Action::FlashJump => {}
            Action::JumpOlder | Action::JumpNewer => self.jump_step(if a == Action::JumpOlder { -n } else { n }),
            Action::ChangeOlder | Action::ChangeNewer => self.change_step(if a == Action::ChangeOlder { -n } else { n }),
            Action::MarkNext | Action::MarkPrev | Action::MarkNextLine | Action::MarkPrevLine => self.mark_step(a, count),
        }
        None
    }
}

/// 확인 창 콜백 (`Confirm::cb`): ok = 예·둘째 갈래를 골랐다, 값 = 고른 갈래
fn answered(cb: Option<u64>, how: Option<&str>) -> Option<Effect> {
    cb.map(|id| Effect::PluginCallback { id, ok: how.is_some(), value: how.map(|h| serde_json::json!(h)) })
}

/// 지금 세션에 하는 동작 (welcome 상태에서는 알리기만)
fn needs_session(a: Action) -> bool {
    matches!(
        a,
        Action::SessionDelete
            | Action::SessionCloseAgent
            | Action::SessionYank
            | Action::SessionFork
            | Action::NewSubSession
            | Action::PermissionModeNext
            | Action::Cancel
            | Action::FlowHandoff
            | Action::TasksJump
            | Action::SubsJump
            | Action::BlockYank
    )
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
    /// 플러그인의 Lua 창 포커스: Tab 차례에 `tab`을 준 창이 들어가고, 닫히거나 숨으면 그 앞에 있던 창으로,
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
        // Lua 창에 있었으면 세션을 바꿔도 그 창에 남는다
        {
            let mut p = s.panels.borrow_mut();
            let b = p.buf_create();
            p.win_open("keep", b, crate::panel::WinCfg::default(), None).unwrap();
        }
        let keep = WinName::intern("keep");
        s.set_focus(keep);
        let next = s.for_session(&info);
        assert_eq!(next.focus, keep, "Lua 창에 남는다");
    }

    /// 세션을 바꾸면 대화 창·입력창의 맨 위 줄은 새 세션 것으로 (창 저장소는 넘기지만 맨 위 줄은 앞 세션 글의 자리다)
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

    fn up_to_first_permission(s: &mut UiState) {
        for ev in fixture("permission") {
            let stop = ev.kind == "permission_request";
            s.apply_event(&ev);
            if stop {
                break;
            }
        }
        // 그린다: 엔진 최소판 답 고르기는 그린 뒤에 키를 받는다 (main 고리도 키 앞에 그린다)
        crate::view::screen(s, 100, 30);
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

    /// 구독 사용량 다시 묻기: 사용량 창은 화면 플러그인 (porchr-code pickers, code_lists_tests.rs)
    #[test]
    fn usage_refresh_asks_the_core_again() {
        let mut s = UiState::new("s".into(), "/w".into(), None);
        assert_eq!(s.handle(Action::UsageRefresh), Some(Effect::LoadUsage), "받은 때를 새로 읽는다");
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

    /// 지금 세션 id 복사 (이름 바꾸기 창은 화면 플러그인 시험 code_sessions_tests.rs, 트리 r·<A-j>는 code_tree_tests.rs,
    /// 세션 정보 창은 code_lists_tests.rs)
    #[test]
    fn rename_info_and_yank() {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut s = fresh();
        s.clipboard = true;
        let mut me = info("s", Idle, 2, 2);
        (me.title, me.title_source) = (Some("첫 질문".into()), Some(porchr_proto::TitleSource::Prompt));
        s.sessions.set_all(vec![me, info("t", Idle, 1, 1)]);
        // id 복사
        assert_eq!(s.handle(Action::SessionYank), Some(Effect::Copy("s".into())));
    }

    /// 전에는 답 창에서 Esc로 입력창에 온 뒤 Tab을 두 번 눌러야 돌아갔다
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
    fn set_theme_redraws_markdown_and_themes_follow_the_session() {
        use crate::theme::current;
        let mut s = fresh();
        // 테마를 바꾸면 그린 Markdown은 다시 그린다 (고르기 창의 미리 보기는 화면 플러그인: code_lists_tests.rs)
        s.md_cache.insert(0, (1, 1, vec![]));
        assert!(s.set_theme("catppuccin-latte"));
        assert_eq!(current().name, "catppuccin-latte");
        assert!(s.md_cache.is_empty());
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
        assert_eq!(st.core_gap, porchr_client::VersionGap::of("0.1.0", "0.1.1"), "세션과 상관없는 것이라 따라간다");
    }

    /// 코어에서 받은 세션 밖 상태(에이전트 CLI 상태·[[pinned]])는 세션을 바꿔도, welcome으로 가도 그대로 (porchr-ui#43: 전에는 빈 채로
    /// 다음 알림까지 남았다)
    #[test]
    fn agents_and_pinned_follow_session_switch() {
        let mut s = fresh();
        let status = porchr_proto::rpc::AgentStatus { agent: "claude".into(), command: "claude".into(), found: Some(true), version: Some("2.1.335".into()), login: Some(false), login_checked: true, display_name: None, permission_modes: vec![], models: vec![] };
        assert_eq!(s.agents.set_all(vec![status.clone()], None, "claude").len(), 1, "로그인 안 됨을 한 번 알린다");
        s.pinned = vec![porchr_proto::rpc::PinnedSpec { name: "코딩용".into(), agent: "claude".into(), model: Some("sonnet".into()), effort: None, permission_mode: None }];
        let mut st = s.for_session(&crate::sessions::tests::info("t", porchr_proto::SessionState::Idle, 2, 2));
        assert_eq!(st.pinned.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["코딩용"]);
        assert_eq!(st.agents.agents.get("claude").and_then(|a| a.login), Some(false));
        assert!(st.agents.update(status, "claude").is_none(), "이미 알린 문제는 세션을 바꿔도 다시 알리지 않는다");
        let w = st.for_welcome();
        assert_eq!((w.pinned.len(), w.agents.agents.len()), (1, 1), "welcome으로 가도 그대로");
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
        // 세션 고르기는 화면 플러그인 몫: 플러그인이 없으면 Ctrl+O는 알리기만
        press(&mut s, ctrl('o'));
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("session.pick")), "{:?}", s.notice);
        // 세션 트리는 화면 플러그인 몫: 플러그인이 없으면 Ctrl+T는 알리기만
        press(&mut s, ctrl('t'));
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("tree.toggle")), "{:?}", s.notice);
        assert_eq!(s.focus, WinName::INPUT);
    }

    #[test]
    fn start_screen_hides_the_input_and_its_keys_work() {
        // 시작 화면 (porchr#79): 입력창이 없고 포커스는 그 window, 한 글자 키
        let mut s = UiState::new(String::new(), "/w".into(), None);
        s.tab = crate::splits::Tab::start();
        s.focus = WinName::START;
        assert!(!s.input_visible(), "시작 화면에는 입력창이 없다");
        assert_eq!(s.usable(WinName::INPUT), WinName::START, "입력창으로 가려 해도 시작 화면");
        assert_eq!(s.usable(WinName::START), WinName::START);
        assert_eq!(s.start_keys.iter().map(|(_, k, _)| k.as_str()).collect::<String>(), "snq", "플러그인이 없으면 메뉴는 엔진 동작 키만 (고르기 창·트리는 화면 플러그인)");
        // 입력창으로 가는 동작·Tab 차례: 시작 화면이 지금 window인 동안은 입력창이 없다 (숨은 입력창에 포커스가 가지 않는다)
        s.handle(Action::FocusInput);
        assert_eq!(s.focus, WinName::START);
        s.handle(Action::InputOpen);
        assert_eq!(s.focus, WinName::START);
        s.set_focus(WinName::INPUT);
        s.sync_body();
        assert_eq!(s.focus, WinName::START, "숨은 입력창에 포커스가 남지 않는다");
        assert_eq!(s.focus_order(), vec![WinName::START], "시작 화면은 Tab 차례에 한 번");
        let w2 = s.tab.split(1, crate::layout::Dir::Row, crate::splits::Buf::Start).unwrap();
        s.tab.note_cur(1);
        assert_eq!(s.focus_order(), vec![WinName::START, WinName::TRANSCRIPT], "시작 화면이 지금 window면 입력창은 없다");
        s.tab.note_cur(w2);
        assert_eq!(s.focus_order(), vec![WinName::INPUT, WinName::START, WinName::TRANSCRIPT], "welcome window가 지금 window면 입력창도");
        let mut s = UiState::new(String::new(), "/w".into(), None);
        s.tab = crate::splits::Tab::start();
        s.focus = WinName::START;
        // 세션을 바꿔도(welcome으로 가도) 되살릴 것이 있다는 표시·시작 화면 키는 그대로
        s.restore_ready = true;
        let keys = s.start_keys.clone();
        let mut s = s.for_welcome();
        assert!(s.restore_ready && s.start_keys == keys);
        // $EDITOR에서 쓰지 않고 닫으면 시작 화면 그대로, 쓴 글이 있으면 welcome으로 가서 보인다
        s.set_input_from_editor(String::new());
        assert!(s.tab.start_cur());
        // app.rs `leave_to_welcome`처럼 입력창으로 가려 하면 시작 화면
        let f = s.usable(WinName::INPUT);
        s.set_focus(f);
        assert_eq!(s.focus, WinName::START);
        assert_eq!(s.handle_key(&key(KeyCode::Char('s'))), Some(Effect::RestoreSnapshot));
        assert_eq!(s.handle_key(&key(KeyCode::Char('q'))), Some(Effect::Quit));
        assert_eq!(s.handle_key(&key(KeyCode::Char('x'))), None);
        assert_eq!(s.focus, WinName::START);
        // n: 새 세션을 바로 (porchr#104). 만들지 못하면 그대로 남게 화면은 세션이 붙을 때 바뀐다
        assert_eq!(s.handle_key(&key(KeyCode::Char('n'))), Some(Effect::NewSession(None)));
        assert_eq!(s.focus, WinName::START);
        assert!(s.tab.start_cur() && s.tab.welcome_win().is_none());
        // $EDITOR에서 글을 쓰고 닫으면 welcome으로: 입력창에 그 글이 보인다
        s.set_input_from_editor("쓴 글".into());
        assert_eq!(s.focus, WinName::INPUT);
        assert!(s.input_visible());
        assert_eq!(s.tab.welcome_win(), Some(1));
        assert_eq!(s.usable(WinName::START), WinName::TRANSCRIPT, "시작 화면이 없으면 지금 window");
        s.focus = WinName::TRANSCRIPT;
        assert_eq!(s.handle(Action::StartNew), None);
        assert!(s.live_notices(1)[0].contains("시작 화면이 아니다"), "{:?}", s.live_notices(1));
        // 시작 화면 자리에 캔버스를 열면(세션은 그대로 없다) 포커스는 그 window로: 없어진 시작 화면 창에 남지 않는다
        let mut c = UiState::new(String::new(), "/w".into(), None);
        c.tab = crate::splits::Tab::start();
        c.focus = WinName::START;
        c.tab.show(1, crate::splits::Buf::Canvas("/w/.porchr/canvas/a.md".into()));
        c.sync_body();
        assert_eq!(c.focus, crate::splits::canvas_name(1));
    }

    #[test]
    fn builtin_key_names_history_and_session_switch() {
        use crate::sessions::tests::info;
        let mut s = fresh();
        assert_eq!(s.key_name(Action::Cancel), Some("Ctrl+X"), "내장 키맵이면 내장 키로 안내");
        assert_eq!(s.hint(Action::Quit, "나가기"), " (Ctrl+Q 나가기)");
        assert_eq!(s.hint_named("keymap.list", "모든 키"), "", "화면 플러그인 동작은 묶은 키가 없으면 안내하지 않는다");
        for i in 0..250 {
            s.notify(format!("알림 {i}"));
        }
        assert_eq!(s.history.len(), 200, "지난 알림은 200개까지");
        assert_eq!(s.live_notices(3), vec!["알림 249", "알림 248", "알림 247"], "알림 창은 새것 세 개");
        // 세션을 바꾸면 바로 전 세션과 알림을 가져간다
        s.sessions_dir = Some("/state/sessions".into());
        s.sessions.set_all(vec![info("s", porchr_proto::SessionState::Idle, 1, 1), info("t", porchr_proto::SessionState::Idle, 2, 2)]);
        let t = s.sessions.get("t").unwrap().clone();
        let next = s.for_session(&t);
        assert_eq!(next.prev_session.as_deref(), Some("s"));
        assert_eq!(next.sessions_dir, s.sessions_dir, "세션 폴더 자리는 켤 때 정한 그대로");
        assert_eq!(next.history.len(), 200);
        assert_eq!(next.key_name(Action::Cancel), Some("Ctrl+X"));
    }

    #[test]
    fn session_switch_keeps_drafts_per_session_and_one_register() {
        // 전에는 세션을 바꾸면 쓰던 글이 사라졌고, `p`가 시스템 클립보드를 읽지 않았다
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
        // 전에는 지운 세션의 쓰던 글이 남았다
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
        // 답 창을 거치지 않는 답은 사용자가 누른 키로 (App이 키마다 켠다)
        s.ask_gate.borrow_mut().user = true;
        assert!(matches!(s.handle(Action::PermissionDeny), Some(Effect::RespondPermission { option_id, .. }) if option_id == "reject"));
        s.ask_gate.borrow_mut().user = false;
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
        use crate::splits::Buf;
        use porchr_proto::SessionState::Idle;
        let mut s = fresh();
        s.sessions.set_all(vec![info("s", Idle, 1, 1), info("old", Idle, 2, 50), info("recent", Idle, 3, 90), info("prev", Idle, 4, 10)]);
        // 이 탭 목록에 없는 세션으로는 가지 않는다 (porchr#46: 갈 세션이 없으면 welcome)
        s.prev_session = Some("prev".into());
        assert_eq!(s.next_after_removal(), None, "탭 목록에 다른 세션이 없으면 welcome");
        // 탭 목록에서 가장 최근에 보인 세션
        s.tab.show(1, Buf::Session("old".into()));
        s.tab.show(1, Buf::Session("recent".into()));
        s.tab.show(1, Buf::Session("s".into()));
        assert_eq!(s.next_after_removal().as_deref(), Some("recent"), "보인 차례로 바로 전");
        // 지우는 중인 세션으로는 가지 않는다 (곧 없어진다, porchr#25)
        s.sessions.set_deleting("recent", true);
        assert_eq!(s.next_after_removal().as_deref(), Some("old"), "지우는 중인 세션은 건너뛴다");
        // 보인 적 없이 목록에 든 세션 (`buffer_subs`가 넣은 sub)도 간다: 탭 모델의 `remove`와 같은 규칙
        s.sessions.update(info("sub", Idle, 5, 5));
        s.tab.list_push(Buf::Session("sub".into()));
        s.sessions.set_deleting("old", true);
        assert_eq!(s.next_after_removal().as_deref(), Some("sub"), "보인 세션 다음 목록 차례");
        s.sessions.set_deleting("old", false);
        s.tab.drop_session("sub");
        // 갈 세션이 없어 welcome으로 갈 때: 지운·지우는 중인 세션은 목록에서 모두 빠진다
        s.remove_session("old");
        assert_eq!(s.next_after_removal(), None);
        s.drop_dead_sessions("s");
        assert!(s.tab.welcome() && s.tab.list.is_empty(), "{:?}", s.tab.list);
        assert_eq!(s.tab.win(1).map(|w| w.buf.clone()), Some(Buf::Welcome));
    }

    /// 세션 찾기 창은 화면 플러그인 (code_sessions_tests.rs): 플러그인이 없으면 내장 Ctrl+F는 알리기만, 글자는 입력창 그대로
    #[test]
    fn builtin_ctrl_f_calls_the_session_search_of_the_screen_plugin() {
        let mut s = fresh();
        press(&mut s, ctrl('f'));
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("search.sessions")), "{:?}", s.notice);
        assert_eq!(s.focus, WinName::INPUT);
    }

    /// sub 만들기: 지금 세션이 main이면 그 아래, sub면 그 main 아래. 폴더는 지금 세션의 폴더 (트리 s는 화면 플러그인 시험)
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
    }

    /// fork: `session.fork`는 지금 세션 (트리 `tree.fork`는 화면 플러그인 시험)
    #[test]
    fn fork_the_current_or_the_cursor_session() {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut s = fresh();
        s.sessions.set_all(vec![info("s", Idle, 1, 1), info("o", Idle, 2, 2)]);
        assert_eq!(s.handle(Action::SessionFork), Some(Effect::ForkSession { session_id: "s".into(), then_prompt: None }));
    }

    #[test]
    fn setup_window_takes_every_key_first_and_its_answer_is_an_effect() {
        let mut s = fresh();
        assert_eq!(s.handle(Action::SetupPermission), Some(Effect::SetupOpen(false)), "동작은 코어에 물어서 연다 (사용자 키 밖에서 불렀다)");
        s.setup_show(crate::setup::tests::info(None), true, false);
        // 최소판이 그려져 셋과 경고가 다 보인 뒤에만 답을 받는다
        crate::view::screen(&mut s, 100, 40);
        typing(&mut s, "ab");
        assert!(s.input.is_empty(), "창이 열려 있으면 글자는 입력창에 가지 않는다");
        assert!(press(&mut s, key(KeyCode::Enter)).is_empty(), "고르지 않은 Enter는 아무것도 하지 않는다");
        press(&mut s, key(KeyCode::Char('3')));
        assert!(press(&mut s, key(KeyCode::Enter)).is_empty(), "치던 글자(ab) 뒤 숫자 뒤의 Enter는 답이 아니다");
        assert!(s.setup.open && s.notice.as_ref().is_some_and(|(m, _)| m.contains("치던")), "{:?}", s.notice);
        assert_eq!(press(&mut s, key(KeyCode::Enter)), vec![Effect::SetupSet("claude".into(), "bypass".into())], "다시 Enter면 답");
        assert!(!s.setup.open);
        assert!(press(&mut s, ctrl('f')).is_empty() && s.notice.as_ref().is_some_and(|(m, _)| m.contains("search.sessions")), "닫힌 뒤에는 원래 키");
    }

    /// 블록이 하나도 없는 대화 창에서 블록 동작은 아무것도 하지 않는다 (패닉하지 않는다): 블록 단위(내장 키맵·normal 조작)와 글자 커서(nvim 조작)
    #[test]
    fn block_actions_on_an_empty_conversation_do_not_panic() {
        let acts = [
            Action::BlockNext, Action::BlockPrev, Action::BlockFirst, Action::BlockLast, Action::BlockPageUp, Action::BlockPageDown,
            Action::BlockToggle, Action::BlockFull, Action::BlockClose, Action::BlockOpen, Action::BlockCloseAll, Action::BlockToggleAll,
            Action::BlockOpenEvery, Action::BlockCloseEvery, Action::BlockNextFold, Action::BlockPrevFold, Action::BlockFoldStart,
            Action::BlockFoldEnd, Action::BlockReveal, Action::BlockYank, Action::TurnNext, Action::TurnPrev, Action::TranscriptToggleWork,
        ];
        for vi in [false, true] {
            let mut s = UiState::new("s".into(), "/".into(), None);
            s.vi_normal = vi;
            s.set_focus(WinName::TRANSCRIPT);
            crate::view::screen(&mut s, 80, 20);
            for a in acts {
                s.handle(a);
                crate::view::screen(&mut s, 80, 20);
            }
        }
    }

    /// 처음 실행 창의 조작 고르기 쪽: 엔진 최소판에서 같은 가드로 고르고, 답은 다시 읽기·권한 모드로 잇는 효과, Esc는 권한 모드로
    #[test]
    fn setup_keymap_page_answers_and_chains_to_the_permission_page() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        use crate::discover::KeymapChoice;
        let page = |then: bool| crate::setup::KeymapPage {
            choices: vec![
                KeymapChoice { name: "porchr-code.keymap".into(), style: "normal".into(), description: "Claude Code처럼".into() },
                KeymapChoice { name: "porchr-nvim".into(), style: "nvim".into(), description: String::new() },
            ],
            answer: None,
            loaded: Some("porchr-nvim".into()),
            forced: None,
            then_permission: then,
        };
        let mut s = fresh();
        assert_eq!(s.handle(Action::SetupKeymap), Some(Effect::SetupKeymapOpen(false)), "동작 setup.keymap은 코어에 물어서 연다");
        s.setup_show_keymap(page(true), true, false);
        let shown = crate::view::screen(&mut s, 100, 40);
        assert!(shown.contains("porchr-ui를 어떤 조작으로 쓸까") && shown.contains("1. porchr-code.keymap  Claude Code처럼") && shown.contains("2. porchr-nvim  (nvim)"), "{shown}");
        assert!(!shown.contains("❯"), "처음엔 고른 줄이 없다");
        // Esc는 이번만 건너뛴다: 권한 모드에 답하면 다음에 켤 때 조작은 묻지 않으니 "다음에 다시"가 아니다. 다시 고르는 길은 나중에 바꾸기 줄에
        assert!(shown.contains("Esc 이번에는 건너뛰기 (porchr-nvim 그대로)") && !shown.contains("다음에 다시"), "{shown}");
        assert!(shown.contains("나중에 바꾸기: porchr setup --keymap <이름> · 설정 파일 [ui] plugins"), "{shown}");
        let small = crate::view::screen(&mut s, 100, 5);
        assert!(small.contains("창이 작아서") && small.contains("Esc 이번에는 건너뛰기"), "작아도 Esc가 하는 일은 같다\n{small}");
        crate::view::screen(&mut s, 100, 40);
        let v = crate::setup_api::get(&s.setup);
        assert_eq!((v["kind"].as_str(), v["choices"][1]["loaded"].as_bool(), v["choices"][0]["current"].as_bool()), (Some("keymap"), Some(true), Some(false)), "{v}");
        assert_eq!(v["esc"].as_str(), Some("skip"), "{v}");
        assert!(press(&mut s, key(KeyCode::Enter)).is_empty(), "고르지 않은 Enter");
        typing(&mut s, "x");
        press(&mut s, key(KeyCode::Char('1')));
        assert!(press(&mut s, key(KeyCode::Enter)).is_empty(), "치던 글자 뒤 숫자 뒤 Enter는 답이 아니다 (권한 모드 쪽과 같은 가드)");
        assert_eq!(press(&mut s, key(KeyCode::Enter)), vec![Effect::SetupKeymapSet { name: "porchr-code.keymap".into(), chain: true }]);
        assert!(!s.setup.open && s.setup_chain().is_empty(), "답한 쪽은 Esc 이음을 남기지 않는다 (잇기는 답을 남긴 뒤)");
        // Esc: 기억하지 않고 권한 모드 쪽으로 (켤 때의 처음 실행만)
        s.setup_show_keymap(page(true), true, false);
        crate::view::screen(&mut s, 100, 40);
        assert_eq!(press(&mut s, key(KeyCode::Esc)), vec![Effect::SetupChain]);
        s.setup_show_keymap(page(false), false, true);
        let shown = crate::view::screen(&mut s, 100, 40);
        assert!(shown.contains("Esc 바꾸지 않고 닫기") && crate::setup_api::get(&s.setup)["esc"] == "keep", "동작으로 연 쪽은 지금 조작 그대로\n{shown}");
        assert!(press(&mut s, key(KeyCode::Esc)).is_empty(), "동작으로 연 쪽은 잇지 않는다");
        // 적은 것이 이기면 알린다, 다른 곳의 답은 (지금)만 고친다
        let mut p = page(false);
        p.forced = Some(crate::discover::KeymapFrom::Config);
        s.setup_show_keymap(p, false, true);
        s.setup.update_keymap(Some("porchr-nvim".into()));
        let shown = crate::view::screen(&mut s, 100, 40);
        assert!(shown.contains("설정 파일 [ui] plugins가 이긴다") && shown.contains("2. porchr-nvim (지금)"), "{shown}");
        s.setup.update(crate::setup::tests::info(Some("auto")));
        assert!(s.setup.open && s.setup.keymap.is_some(), "권한 모드 답이 와도 조작 고르기 쪽은 그대로");
        // 읽은 조작 플러그인이 없으면 건너뛰기 글에 이름을 붙이지 않는다
        let mut p = page(true);
        p.loaded = None;
        s.setup_show_keymap(p, true, false);
        let shown = crate::view::screen(&mut s, 100, 40);
        assert!(shown.contains("Esc 이번에는 건너뛰기") && !shown.contains("건너뛰기 ("), "{shown}");
    }

    /// 이어 연 권한 모드 쪽: 보인 뒤 잠깐 안의 숫자는 고른 줄을 옮기지 않는다 (창에 넘기지 않는다), 그 뒤 첫 답도 막는다. Esc는 된다
    #[test]
    fn keys_while_the_chained_permission_page_settles_do_not_choose() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut s = fresh();
        s.setup_gate.borrow_mut().settle = std::time::Duration::from_millis(40);
        s.setup_show_chained(crate::setup::tests::info(None));
        crate::view::screen(&mut s, 100, 40);
        assert!(press(&mut s, key(KeyCode::Char('2'))).is_empty());
        assert_eq!(s.setup.cursor, None, "보인 뒤 잠깐 안의 2는 고른 줄을 옮기지 않는다");
        std::thread::sleep(std::time::Duration::from_millis(60));
        press(&mut s, key(KeyCode::Char('2')));
        assert_eq!(s.setup.cursor, Some(1), "잠깐 뒤에는 고른다");
        assert!(press(&mut s, key(KeyCode::Enter)).is_empty() && s.setup.open, "잠깐 안에 친 키 뒤 첫 답은 막는다");
        assert_eq!(press(&mut s, key(KeyCode::Enter)), vec![Effect::SetupSet("claude".into(), "auto".into())]);
        s.setup_show_chained(crate::setup::tests::info(None));
        assert!(press(&mut s, key(KeyCode::Esc)).is_empty() && !s.setup.open, "보이기 전에도 Esc는 닫는다");
    }
}
