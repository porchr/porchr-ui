//! Lua 플러그인 호스트 (porchr-ui는 그리는 엔진, 화면은 플러그인). porchr-ui 안에 Lua 5.4를 내장한다.
//! 플러그인은 `porchr` 전역 표의 API만 쓰고 코어에 직접 붙지 않는다. 어떤 플러그인을 읽을지는 discover.rs가 정한다.
//!
//! 플러그인 API 3의 설명은 `docs/plugin-api.ko.md`(한국어)·`docs/plugin-api.md`(영어)에 있다. API를 바꾸면 두 문서도 같이 고친다
//! (`UI_KINDS`·`FETCH_NAMES`·`ARG_ACTIONS`, keymap.rs `Action::name`·`SCREEN_ACTIONS`, 읽기 표의 칸).
//! API의 일부는 다른 파일이 만든다: panel_api.rs(`buf`·`win`·`layout`·`str`·`markdown`·`fuzzy`), look_api.rs(`hl`·`theme`·`icons`),
//! jobs.rs(`timer`·`system`), decor.rs(`transcript.decorate`), ask_api.rs·confirm_api.rs·setup_api.rs·notify_api.rs·pickers_api.rs(맡기),
//! status_api.rs·lists_api.rs·search_api.rs·adopt_api.rs·fs_api.rs(읽기).
//!
//! 이 파일을 고칠 때 알아 둘 것:
//! - Lua 함수는 UI 상태를 바로 바꾸지 않는다: 할 일을 `Cmd`로 쌓고, Lua를 부른 뒤 `drain`이 꺼내 `Effect`로 바꾼다. 버퍼·창 저장소(panel.rs)만
//!   Lua가 바로 바꾼다
//! - 읽기 API(`porchr.state()` 등)는 Lua를 부르기 전에 `push_state`가 `porchr._state` 같은 숨은 칸에 둔 사본이다. 큰 표(세션 목록·요청·
//!   명령·흐름·테마)는 지문이 바뀔 때만 다시 만든다
//! - 읽다가 오류가 난 플러그인은 `load_each`가 그 플러그인(`owner`)이 등록한 것만 되돌린다. 플러그인이 등록하는 것을 새로 더하면 되돌리기에도 넣는다
//! - 맡기(`claim`)는 그것을 부른 함수가 오류 없이 끝나야 남는다 (`drop_claims_since`). 답 창·확인 창·처음 실행 창의 답은 사용자 키를 처리하는
//!   동안에만 받는다 (`ask_api::Gate::user`, `in_key`)
//! - `on_ui`는 `fire_ui`가 그리기 직전에 부른다 (배치 함수 → 창 크기 → on_ui, 바뀐 것이 있으면 네 번까지). 그리는 중에 Lua를 부르는 것은
//!   꾸미기 고리(decor.rs)뿐이다
//! - 키 차례: 확인 창·처음 실행 창은 `confirm_key`·`setup_key`, 그 밖에는 `on_key_inner`(modal·글 받는 줄·`keys_first` 창) → `on_key_regular`
//!   (보통 키맵 → 내장 키맵)
//! - `porchr.reload()`는 `Cmd::Reload` → `Effect::ReloadPlugins`로 main.rs가 새 호스트를 만든다. 지키는 창의 막기는 새 호스트가 넘겨받는다
//! - 플러그인이 없거나 하나도 읽지 못하면 내장 키맵(keymap.rs)으로 돈다

use crate::discover::PluginSource;
use crate::edit::{Cmd as EditCmd, Motion, Operator, VisualKind};
use crate::keymap::{default_key, Action, Bind, KeyResult, WinName};
use crate::overlay::{WhichEntry, WhichKey};
use crate::state::{CursorShape, Effect, OpTarget, UiState};
use anyhow::{anyhow, Result};
use mlua::{Function, Lua, LuaSerdeExt, RegistryKey, SerializeOptions, Table, Value as LuaValue};
use porchr_proto::RawEvent;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// `porchr.opt.mousescroll` 기본값: 바퀴 한 칸에 세 줄 (nvim `mousescroll=ver:3`)
pub const MOUSESCROLL: usize = 3;
/// `porchr.opt.timeoutlen` 기본값 (LazyVim은 300ms)
const TIMEOUTLEN_MS: u64 = 300;
/// 대화 창 위 여백의 기본값 (`porchr.opt.transcript_padding_top`, 플러그인 없이 띄워도 같다: `State` 기본값)
pub const DEFAULT_TRANSCRIPT_PAD_TOP: u16 = 1;

#[derive(Debug, Clone)]
pub struct ModeDef {
    pub name: String,
    pub label: String,
    /// 묶이지 않은 글자를 입력창에 넣는가
    pub input: bool,
    pub focus: Option<WinName>,
    pub cursor: CursorShape,
    /// visual 모드 (`visual = "char" | "line"`): 들어가면 입력창에서 고르기를 시작하고, 나가면 끝낸다
    pub visual: Option<VisualKind>,
    /// 바꿔 쓰기 모드 (`replace = true`, nvim Replace): 친 글자가 커서 글자를 덮고, BS는 덮은 글자를 되살린다
    pub replace: bool,
}

/// 글자 하나를 기다리는 동작 (`m` 다음 `a`, vim의 `m{a-z}` `'{a-z}`, `f` `t` `r`, INSERT `Ctrl+v` `Ctrl+r`)
#[derive(Debug, Clone)]
struct CharWait {
    action: Action,
    /// 누른 키 (showcmd)
    keys: String,
    /// 숫자 접두 (`3fx`, `3r-`)
    count: Option<usize>,
    /// 연산자 뒤의 글자 찾기 (`dfx`)
    op: Option<PendingOp>,
    /// 앞서 찾은 글자 없이 누른 `,`: 받은 글자로 `f`를 기억하고 뒤로 간다 (flash는 `;` `,`도 글자를 묻는다)
    reverse: bool,
}

/// 연산자 뒤 이동을 기다리는 중 (nvim operator-pending)
#[derive(Debug, Clone)]
struct PendingOp {
    op: Operator,
    count: Option<usize>,
    /// 연산자 뒤 `v`(false)·`V`(true): 다음 이동을 글자·줄 단위로
    force: Option<bool>,
    /// 연산자 뒤 `Ctrl+v`: 다음 이동을 블록으로
    block: bool,
    /// 누른 키 (showcmd)
    keys: String,
}

/// 연산자 대기 중에 먼저 찾는 키맵의 모드 이름 (nvim의 omap). 텍스트 객체(`iw`)를 여기에 묶는다
pub const OPERATOR_MODE: &str = "operator";

/// 숫자 접두 둘을 곱한다 (`2d3w` = 6)
fn mul(a: Option<usize>, b: Option<usize>) -> Option<usize> {
    match (a, b) {
        (None, None) => None,
        (a, b) => Some((a.unwrap_or(1) * b.unwrap_or(1)).min(9999)),
    }
}

/// 키가 부르는 것. 동작 이름은 누를 때 푼다 (먼저 읽는 조작 플러그인이 나중에 읽는 화면 플러그인의 동작·창에 키를 묶어도 된다)
enum Binding {
    Action(String),
    Mode(String),
    Lua(RegistryKey),
}

impl Binding {
    /// 동작 이름이면 지금 푼 동작 (모르는 이름이면 None)
    fn action(&self) -> Option<Action> {
        match self {
            Binding::Action(n) => Action::from_name(n),
            _ => None,
        }
    }
}

struct Mapping {
    mode: String,
    keys: Vec<String>,
    binding: Binding,
    desc: Option<String>,
    /// 창 전용 키맵이면 그 창 (`{ win = "tree" }`). 그 창에 있을 때 보통 키맵보다 먼저 찾는다
    win: Option<WinName>,
    /// which-key 창과 창 도움말(`keymap.window`)에 보이지 않는다 (`{ hidden = true }`, which-key와 같은 이름). 키맵 목록에는 보인다
    hidden: bool,
    /// 자동완성 메뉴가 열려 있을 때만 먹는 키 (`{ win = "completion" }`, blink.cmp keymap). 키 하나짜리만 된다
    menu: bool,
    /// 읽는 동안 묶은 플러그인 (그 플러그인이 고장 나면 같이 되돌린다)
    owner: Option<usize>,
    /// 조건 (`{ when = function() … end }`): 누를 때 불러 참이 아니면 이 묶음은 없는 것처럼 (다음 묶음·내장 키맵으로 간다).
    /// 묶은 것이 동작 이름이라 안내 글·`porchr.keymap.lookup`에는 그 키가 그 동작의 키로 보인다 (normal 조작의 턴 중 Esc = `agent.cancel`)
    when: Option<Rc<RegistryKey>>,
}

#[derive(Default)]
struct Registry {
    /// `porchr.transcript.turn_of(seq)`가 쓰는 턴을 여는 블록의 seq와 마지막 seq (push_state가 블록이 바뀌었을 때만 적는다: Lua 표를
    /// 부를 때마다 풀지 않게)
    turns: (Vec<u64>, u64),
    modes: Vec<ModeDef>,
    maps: Vec<Mapping>,
    /// which-key 묶음 이름 (앞 키들, 이름)
    groups: Vec<(Vec<String>, String)>,
    /// `porchr.on(kind, fn, opts?)`: 종류, 함수, 다른 window가 보이는 세션의 이벤트도 받나 (`{ shown = true }`, porchr#52)
    handlers: Vec<(String, RegistryKey, bool)>,
    /// `porchr.on_ui(kind, fn)`: UI 쪽 바뀜 (`mode`, `focus`)
    ui_handlers: Vec<(String, RegistryKey)>,
    /// 키맵이 바뀌었다 (안내 문구와 키맵 목록을 다시 만든다)
    changed: bool,
    /// 키맵·동작이 바뀐 수 (바뀔 때마다 는다: `porchr.keymap.hints()`를 다시 만들 때)
    generation: u64,
    /// 키맵 목록 줄 (어디서, 키, 설명)과 leader 키 이름: `porchr.keymap.list()` (sync_keys가 키맵이 바뀔 때 적는다)
    keymap_list: Vec<[String; 3]>,
    leader_name: Option<String>,
    /// 지금 읽는 플러그인 (차례 번호)
    loading: Option<usize>,
    /// 플러그인이 등록한 동작 (`porchr.action.register`): 키맵·`porchr.action`·버튼이 엔진 동작보다 먼저 찾는다
    actions: Vec<LuaAction>,
    /// 콜백 (`porchr.action(name, args, fn)`의 fn, `porchr.fetch`의 fn): 번호 → 함수
    callbacks: HashMap<u64, RegistryKey>,
    next_cb: u64,
    /// 읽는 플러그인이 덮어 지운 키 묶음·동작 (그 플러그인이 고장 나면 되살린다)
    replaced_maps: Vec<Mapping>,
    replaced_actions: Vec<LuaAction>,
    /// porchr가 맡는 슬래시 명령 (`porchr.slash.register`, 이름마다 하나: 늦게 알린 것이 이긴다)과 알린 플러그인
    slash: Vec<(crate::slash::SlashCommand, Option<usize>)>,
    /// 읽는 플러그인이 덮어 지운 슬래시 명령 (그 플러그인이 고장 나면 되살린다)
    replaced_slash: Vec<(crate::slash::SlashCommand, Option<usize>)>,
}

/// 플러그인이 등록한 동작 하나
struct LuaAction {
    name: String,
    func: Rc<RegistryKey>,
    desc: Option<String>,
    /// 숫자 접두를 받는가 (`count = false`면 `ctx.count`는 늘 nil)
    count: bool,
    owner: Option<usize>,
}

/// 인자를 받는 엔진 동작과 꼭 있어야 하는 인자 (`porchr.action(name, { … })`). 옮기는 단계마다 늘린다.
/// 트리가 쓰는 것: sub 만들기·지우기(엔진의 확인 창을 띄운다)·fork·이름 바꾸기 창·차례 옮기기
const ARG_ACTIONS: &[(&str, &[&str])] = &[
    ("session.switch", &["id"]),
    ("session.new", &[]),
    ("agent.login", &[]),
    ("session.new_sub", &["parent"]),
    ("session.delete", &["ids"]),
    // 에이전트 프로세스 닫기 (트리의 커서 세션, close_agent.rs): 턴 중·백그라운드 작업이 남았으면 엔진의 확인 창
    ("session.close_agent", &["id"]),
    // 휴지통 (trash_api.rs): 되살리기, 영구히 지우기 (`entry` 하나나 `all = true`, 늘 엔진의 확인 창)
    ("trash.restore", &["entry"]),
    ("trash.empty", &[]),
    ("session.fork", &["id"]),
    ("session.order.move", &["id", "with"]),
    ("folder.order.move", &["cwd", "with"]),
    // 흐름 보기: 그 단계의 보고 파일을 $EDITOR로 (index는 단계 번호, 1부터), 흐름 끝내기 (reopen = true면 다시 연다)
    ("flow.edit_report", &["flow_id", "index"]),
    ("flow.end", &["flow_id"]),
    // 세션 찾기·이름 바꾸기 창 (search_api.rs): 찾은 결과로 가기, 세션 이름 (title이 없으면 자동 이름으로)
    ("search.go", &["hit"]),
    ("session.title.set", &["id"]),
    // 에이전트 세션 이어받기 창 (adopt_api.rs): 이어받기 (콜백은 코어의 답), 충돌 창 (엔진 확인 창, 콜백은 다시 한 이어받기의 답)
    ("session.adopt_id", &["key"]),
    ("session.adopt_conflict", &["key", "agent_session_id"]),
    // 보낸 글 찾기 창 (porchr#26, prompt_history.rs): 고른 글을 입력창에 (보내지 않는다)
    ("input.set", &["text"]),
    // 세션 spec 창: 모델·effort·권한 모드를 바꾼다 (코어 `session.spec.set`, 콜백은 코어의 답). 칸은 모두 있어도 되고 없어도 된다
    ("session.spec.set", &[]),
    // window 나누기·buffer 목록 (porchr#46): Markdown 파일을 canvas buffer로 연다 (`where`: auto·here·right·below), 이 탭 목록의
    // `index`째 buffer를 지금 window에 (buffer 줄·buffer 고르기 창), `index`째 buffer를 목록에서 빼기 (buffer 줄의 ×, 없으면 지금 window의
    // buffer: 인자 없는 `buffer.close`와 같다)
    ("canvas.open", &["path"]),
    ("buffer.select", &["index"]),
    ("buffer.close", &[]),
    // 탭 (porchr#46): 새 탭에 그 세션을 (`session`이 없으면 welcome: 인자 없는 `tab.new`와 같다), `index`째(1부터) 탭으로
    ("tab.new", &[]),
    ("tab.select", &["index"]),
];

/// 화면 플러그인이 등록하는 동작 이름인가 (keymap.rs `screen_action`에서 인자를 받는 엔진 동작은 뺀다)
fn screen_plugin_action(name: &str) -> bool {
    crate::keymap::screen_action(name) && arg_action(name).is_none()
}

/// 인자를 받는 엔진 동작인가
fn arg_action(name: &str) -> Option<&'static [&'static str]> {
    ARG_ACTIONS.iter().find(|(n, _)| *n == name).map(|(_, a)| *a)
}

/// 인자 검사: 꼭 있어야 하는 칸이 없거나 모양이 틀리면 그 칸 이름 (`ids`는 글의 목록, 나머지는 글). 있어도 되는 칸도 모양을 본다:
/// `index`는 0 이상의 수, `fork`·`reopen`은 참·거짓, 그 밖은 글 (nil은 없는 것과 같다)
fn missing_arg(name: &str, args: &serde_json::Value) -> Option<String> {
    use serde_json::Value as V;
    let need = arg_action(name)?.iter().copied().find(|k| match (*k, args.get(k)) {
        ("ids", Some(V::Array(v))) => !v.iter().all(|x| x.is_string()),
        ("ids", _) => true,
        ("index", Some(v)) => v.as_u64().is_none(),
        // 세션 찾기 결과 표 (fetch("search")가 준 모양: 부를 때 칸마다 본다, search_api.rs)
        ("hit", Some(v)) => !v.is_object() || crate::search_api::hit_from_json(v).is_err(),
        (_, Some(v)) => !v.is_string(),
        (_, None) => true,
    });
    if let Some(k) = need {
        return Some(k.to_string());
    }
    args.as_object()?.iter().find(|(k, v)| match (k.as_str(), v) {
        (_, V::Null) => false,
        ("ids", V::Array(_)) => false,
        ("hit", V::Object(_)) => false,
        ("index", v) => v.as_u64().is_none(),
        ("where", V::String(w)) => crate::bufwin::Where::parse(w).is_none(),
        ("fork" | "reopen" | "all", v) => !v.is_boolean(),
        // 이어받기 충돌 창의 열고 있는 프로세스 (fetch("agent_sessions")·session.adopt_id 답의 open 표 그대로, adopt_api.rs)
        ("open", v) => !v.is_object(),
        // 보낸 글의 그림 (fetch("prompt_history") item의 images 그대로): 모양은 input.set이 보고 틀린 곳을 알린다 (prompt_history.rs)
        ("images", _) => false,
        (_, v) => !v.is_string(),
    }).map(|(k, _)| k.clone())
}
/// `porchr.fetch`의 이름 (엔진이 정한다. 옮기는 단계마다 늘린다)
pub const FETCH_NAMES: &[&str] = &["sessions", "search", "agent_sessions", "prompt_history", "agent_check", "trash"];

/// 읽다가 오류가 난 플러그인 (그것만 되돌렸다)
pub struct LoadFail {
    /// 읽을 차례 번호
    pub index: usize,
    /// "이름: 오류 첫 줄" (자리는 플러그인 폴더/파일:줄)
    pub error: String,
}

/// Lua 함수가 부른 일. Lua를 부른 뒤에 Rust가 꺼내서 한다 (Lua 안에서 UI 상태를 직접 건드리지 않게)
pub(crate) enum Cmd {
    /// 엔진 동작 (인자가 있으면 인자를 받는 엔진 동작). 끝나면 콜백 번호로 알린다
    Call { name: String, args: Option<serde_json::Value>, cb: Option<u64> },
    /// 코어에 묻는 읽기 (`porchr.fetch`)
    Fetch { name: String, args: serde_json::Value, cb: u64 },
    Mode(String),
    Notify(crate::state::Level, String),
    /// 이 창으로 포커스 (`porchr.win.focus`, `enter = true`)
    Focus(WinName),
    /// 이 창이 닫히거나 숨었다: 포커스가 있었으면 그 앞에 있던 창으로 (포커스 쌓기)
    WinGone(WinName),
    /// 테마를 바꾼다 (`porchr.theme.set`, 이 porchr-ui가 꺼질 때까지)
    Theme(String),
    /// 대화 창을 그 메시지 블록으로 (`porchr.transcript.jump`) / 미리 보기 (`peek`)
    /// 그 메시지 블록으로 (둘째 값: 그 메시지가 있는 다른 세션)
    Goto(u64, Option<String>),
    Peek(u64),
    /// 레지스터에 (`porchr.register.set`, 클립보드 옵션이면 시스템 클립보드도)
    Register(String),
    /// 입력창을 켜고 끈다 (`porchr.win.hide("input", …)`: 입력창 켜고 끄기 `input.toggle`과 같은 것)
    InputShown(bool),
    /// 데스크톱 알림·벨 (`porchr.desktop_notify`)
    DesktopNotify(String, String),
    /// 플러그인을 다시 읽는다 (`porchr.reload()`): 이 Lua 상태는 그 뒤 버려진다
    Reload,
    /// 답 창의 답 (`porchr.ask.respond`·`edit_report`): 요청 id, 답
    Ask(String, crate::ask_api::Answer),
    /// 답 창이 요청을 맡는다 (`porchr.ask.claim`): 부른 on_ui 함수가 오류로 끝나면 버린다
    Claim(String),
    /// 확인 창 플러그인이 지금 확인 창을 맡는다 (`porchr.confirm.claim`): 부른 on_ui 함수가 오류로 끝나면 버린다
    ConfirmClaim(u64),
    /// 확인 창의 답 (`porchr.confirm.answer`): 확인 창 번호, 고른 것
    ConfirmAnswer(u64, crate::overlay::ConfirmOutcome),
    /// 처음 실행 창을 맡는다 (`porchr.setup.claim`)
    SetupClaim(u64),
    /// 처음 실행 창의 답 (받을 수 있나는 부를 때 이미 봤다)
    SetupAnswer(u64, String),
    /// 처음 실행 창을 닫는다 (Esc: 아무것도 기억하지 않는다)
    SetupClose(u64),
    /// 알림 창 플러그인이 그 알림을 맡는다 (`porchr.notify.claim`): 부른 on_ui 함수가 오류로 끝나면 버린다
    NotifyClaim(u64),
    /// 자동완성 창·찾기 줄을 그 창이 맡는다 (`porchr.completion.claim`·`porchr.cmdline.claim`): 무엇, rev, 창.
    /// 부른 on_ui 함수가 오류로 끝나면 버린다
    PickClaim(Pick, u64, WinName),
}

/// 맡는 것 (pickers_api.rs)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Completion,
    Cmdline,
}

enum Run {
    Action(Action),
    /// 플러그인이 등록한 동작 (함수, 숫자 접두를 받는가)
    LuaAction(Rc<RegistryKey>, bool),
    Mode(String),
    Lua(Option<Function>),
    /// 누를 때 없는 동작 이름
    Unknown(String),
}

pub struct PluginHost {
    lua: Lua,
    reg: Rc<RefCell<Registry>>,
    cmds: Rc<RefCell<Vec<Cmd>>>,
    /// Lua 패널의 버퍼·창 저장소 (플러그인 API 3, panel.rs). `UiState::panels`도 같은 것을 가리킨다
    panels: Rc<RefCell<crate::panel::Panels>>,
    /// 대화 창 꾸미기 고리 (`porchr.transcript.decorate`, decor.rs). `UiState::decor`도 같은 것을 가리킨다
    decor: Rc<crate::decor::Decor>,
    /// 답 고르기의 맡기·받을 수 있나 (ask_api.rs). `UiState::ask_gate`도 같은 것을 가리킨다
    ask_gate: Rc<RefCell<crate::ask_api::Gate>>,
    /// `on_ui("asks")`를 마지막으로 부른 요청 목록 지문
    ui_asks: Option<u64>,
    /// `porchr.asks()`에 마지막으로 넣은 지문
    pushed_asks: RefCell<Option<u64>>,
    /// 확인 창의 맡기·보였나 (confirm_api.rs). `UiState::confirm_gate`도 같은 것을 가리킨다
    confirm_gate: Rc<RefCell<crate::confirm_api::Gate>>,
    /// `on_ui("confirm")`을 마지막으로 부른 확인 창 번호 (없으면 0)
    ui_confirm: Option<u64>,
    /// `porchr.confirm.get()`에 마지막으로 넣은 확인 창 번호
    pushed_confirm: RefCell<Option<u64>>,
    /// 처음 실행 창의 맡기·보였나·치던 글 막기 (setup_api.rs). `UiState::setup_gate`도 같은 것을 가리킨다
    setup_gate: Rc<RefCell<crate::setup_api::Gate>>,
    /// `on_ui("setup")`을 마지막으로 부른 처음 실행 창 지문 (창 번호, 고친 차례)
    ui_setup: Option<(u64, u64)>,
    /// `porchr.setup.get()`에 마지막으로 넣은 지문
    pushed_setup: RefCell<Option<(u64, u64)>>,
    /// 알림의 맡기·보냈나 (notify_api.rs). `UiState::notify_gate`도 같은 것을 가리킨다
    notify_gate: Rc<RefCell<crate::notify_api::Gate>>,
    /// 자동완성 창·찾기 줄의 맡기 (pickers_api.rs). `UiState::pick_gate`도 같은 것을 가리킨다
    pick_gate: Rc<RefCell<crate::pickers_api::Gate>>,
    /// `on_ui("completion")`·`on_ui("cmdline")`에 마지막으로 알린 지문
    ui_completion: Option<u64>,
    ui_cmdline: Option<u64>,
    /// `porchr.keys.pending()`·`porchr.completion()`·`porchr.cmdline()`에 마지막으로 넣은 (지문, rev) (바뀌었을 때만 다시 만든다: 후보가 200개까지)
    pushed_pickers: RefCell<[Option<(u64, u64)>; 3]>,
    /// `porchr.notify.history()`에 마지막으로 넣은 지문
    pushed_notify: RefCell<Option<(u64, usize)>>,
    /// 타이머·비동기 작업 (jobs.rs)
    jobs: Rc<RefCell<crate::jobs::Async>>,
    /// 플러그인이 읽고 놓은 그림 (`porchr.image`, image_api.rs). `UiState::images`도 같은 것을 가리킨다
    images: Rc<RefCell<crate::image_api::Images>>,
    /// 플러그인이 읽은 소리와 나는 소리 (`porchr.sound`, sound.rs). 호스트와 같이 버리면 나는 소리를 끈다 (다시 읽기·끝낼 때)
    #[cfg_attr(not(test), allow(dead_code))]
    sounds: Rc<RefCell<crate::sound::Sounds>>,
    /// 끝난 작업을 받는 쪽 (main.rs 고리가 한 번 가져간다)
    job_rx: Option<tokio::sync::mpsc::UnboundedReceiver<crate::jobs::JobDone>>,
    mode: Option<String>,
    leader: String,
    hangul_keys: bool,
    builtin_keys: bool,
    timeoutlen: Duration,
    pending_keys: Vec<String>,
    /// 첫 앞 키를 누른 때 (which-key 창을 띄울 때를 잰다)
    pending_since: Option<Instant>,
    /// modal·글 받는 줄 창에서 창 키맵 묶음의 앞 키로 기다리는 키 (묶음이 끊기면 앞 키들을 글 받는 줄에 넣는다)
    panel_keys: Vec<KeyEvent>,
    /// 키 하나를 처리하는 중 (사용자가 누른 키의 함수가 쌓은 일인가)
    in_key: bool,
    /// 창 키맵의 Lua 함수가 false를 돌려줬다 (그 키를 받지 않았다: 다음 차례로)
    declined: bool,
    /// 받지 않은 함수가 그래도 낸 일 (보통 차례의 일 앞에 붙인다)
    declined_effects: Vec<Effect>,
    /// 이번 키를 포커스 창의 키맵·글 받는 줄이 받았다 (답 창의 "묶이지 않은 글자 키"를 가린다, ask_api.rs)
    win_consumed: bool,
    /// 숫자 접두 (vim count: `3j`). 입력을 받지 않는 모드에서 센다
    count: Option<usize>,
    /// 지금 부르는 Lua 함수에 넘길 숫자 접두 (`porchr.state().count`)
    call_count: Option<usize>,
    /// 연산자 뒤 이동을 기다리는 중 (`d` 다음)
    op: Option<PendingOp>,
    /// 글자 하나를 기다리는 중 (`m` 다음)
    char_wait: Option<CharWait>,
    /// `s`(flash.jump)를 연산자 뒤에서 시작했다: 뛰면 그 자리까지 이 연산자를 한다
    flash_op: Option<PendingOp>,
    /// 찾기 옵션 (`porchr.opt.ignorecase` 등)
    search_opts: crate::search::Opts,
    completion_opts: crate::complete::Opts,
    /// `porchr.commands()`에 마지막으로 넣은 목록
    pushed_commands: RefCell<Option<Vec<porchr_proto::AvailableCommand>>>,
    /// 마지막으로 Lua에 넘긴 모델 목록 (`porchr.models()`)
    pushed_models: RefCell<Option<Vec<porchr_proto::AgentModel>>>,
    /// 마지막으로 넘긴 에이전트 상태 (모델 목록이 들어 있어 바뀌었을 때만 다시 만든다)
    pushed_agents: RefCell<Option<crate::agents::Shown>>,
    /// `porchr.theme.list()`에 마지막으로 넣은 테마 목록
    pushed_themes: RefCell<Option<std::sync::Arc<crate::theme::Catalog>>>,
    /// 지금 실행하는 묶음의 키 (연산자 대기의 showcmd)
    binding_keys: String,
    /// visual 모드에 들어오기 전 모드 (visual에서 연산자를 쓰고 돌아갈 곳)
    visual_return: Option<String>,
    /// INSERT `Ctrl+o` 중 (돌아갈 모드, 줄 끝에서 눌렀나, 그 줄, Ctrl+o 키 뒤인가)
    normal_once: Option<(String, bool, usize, bool)>,
    /// `porchr.opt.clipboard = "unnamedplus"`: y d c x를 시스템 클립보드에도
    clipboard: bool,
    /// `porchr.opt.autoindent` (nvim autoindent·smarttab), `porchr.opt.shiftwidth`
    autoindent: bool,
    /// `porchr.opt.normal_after_submit`: INSERT에서 보낸 뒤 normal로
    normal_after_submit: bool,
    shiftwidth: usize,
    /// `porchr.opt.transcript_padding_top` (대화 창 위 여백)
    transcript_pad_top: u16,
    /// `porchr.opt.hide_work` (처음 띄울 때 작업 과정을 숨긴다, porchr#62)
    hide_work: bool,
    /// `porchr.opt.scrollbar` (기본 true): 스크롤하는 동안 대화 창·canvas window에 스크롤바를 겹친다 (scrollbar.rs)
    scrollbar: bool,
    /// `porchr.opt.buffer_follow = "append"`: `/clear`·흐름으로 이어진 새 세션이 옛 세션을 목록에 남긴다 (기본 "replace", porchr#46)
    buffer_follow_append: bool,
    /// `porchr.opt.buffer_subs` (기본 false): 에이전트가 띄운 sub를 부모 세션이 목록에 있는 탭에 넣는다 (porchr#46)
    buffer_subs: bool,
    /// `porchr.opt.canvas_open`·`canvas_split`: 에이전트가 쓴 캔버스를 띄우는 방법·쪽 (porchr#47)
    canvas_open: crate::canvas::OpenMode,
    canvas_split: crate::canvas::SplitSide,
    /// `porchr.opt.mouse` (기본 true): 마우스를 받는다 (터미널의 글 고르기는 Shift+끌기)
    pub mouse: bool,
    /// `porchr.opt.mousescroll` (기본 3): 마우스 바퀴 한 칸에 넘기는 줄 수 (0이면 바퀴로 넘기지 않는다)
    pub mousescroll: usize,
    /// `porchr.opt.mouselinks` (기본 true): 링크 칸 클릭을 porchr-ui가 연다 (porchr#37, linkopen.rs)
    pub mouselinks: bool,
    /// `porchr.opt.tmux_pane_is_vim` (기본 false, nvim식 조작 플러그인이 켠다): tmux 안이면 패인에 `@pane-is-vim`을 둔다 (tmuxpane.rs)
    pub tmux_pane_is_vim: bool,
    started: bool,
    /// `porchr.on_ui`에 마지막으로 알린 (모드, 모드 이름표, 포커스, 탭 번호). None이면 아직 한 번도 알리지 않았다
    ui_last: Option<(Option<String>, Option<String>, WinName, u32)>,
    /// `on_ui("keys")`에 마지막으로 알린 누르는 중인 키 (showcmd)와 which-key 창의 지문. None이면 아직 알리지 않았다
    ui_keys: Option<u64>,
    /// `on_ui`의 resize·session·win·cursor에 마지막으로 알린 것 (화면 크기, 보는 세션, Lua 창마다 글 칸 크기·커서 줄)
    ui_screen: Option<(u16, u16)>,
    ui_session: Option<String>,
    ui_wins: HashMap<WinName, (usize, usize)>,
    ui_cursors: HashMap<WinName, usize>,
    /// `on_ui("scroll")`에 마지막으로 알린 Lua 창마다 맨 위 줄
    ui_tops: HashMap<WinName, usize>,
    /// `on_ui("win")`에 마지막으로 알린 엔진 창의 자리 크기
    ui_engine: HashMap<WinName, (u16, u16)>,
    /// `on_ui("sessions")`에 마지막으로 알린 세션 목록의 지문
    ui_sessions: Option<u64>,
    /// `on_ui("status")`·`on_ui("usage")`·`on_ui("search")`에 마지막으로 알린 상태 묶음·사용량·찾은 결과의 지문
    ui_status: Option<u64>,
    ui_usage: Option<u64>,
    /// `on_ui("agents")`에 마지막으로 알린 에이전트 상태
    ui_agents: Option<crate::agents::Shown>,
    /// `on_ui("pinned")`에 마지막으로 알린 Pinned 목록 지문
    ui_pinned: Option<u64>,
    /// `on_ui("flows")`에 마지막으로 알린 흐름 목록 지문, `porchr.flows()`에 넣은 지문
    ui_flows: Option<u64>,
    pushed_flows: RefCell<Option<u64>>,
    /// 탭·window 나눔·buffer 목록 (`on_ui("tabs")`, `porchr.tabs()`, porchr#46)
    ui_tabs: Option<u64>,
    pushed_tabs: RefCell<Option<u64>>,
    /// 포커스를 받은 적 있는 떠 있는 modal 창 이름 (목록 창·글 받는 창): 닫힌 뒤 거기서 돌아오는 포커스도 `on_ui("focus")`의 `modal`로
    modal_seen: RefCell<std::collections::HashSet<WinName>>,
    ui_search: Option<u64>,
    /// 턴을 여는 블록의 seq(`Registry::turns`)를 적은 때의 (블록 수, 마지막 seq)
    pushed_turns: RefCell<Option<(usize, u64)>>,
    /// `porchr.sessions()`에 마지막으로 넣은 세션 목록의 지문 (바뀌었을 때만 다시 만든다: 세션이 많으면 Lua를 부를 때마다 들었다)
    pushed_sessions: RefCell<Option<u64>>,
    /// `porchr.keymap.hints()`를 만든 때의 (모드, 포커스, 키맵 수, 모드 수, 키맵 판)
    pushed_hints: RefCell<Option<(Option<String>, WinName, usize, usize, u64)>>,
    /// 읽은 플러그인 이름 (알림용)
    pub loaded: Vec<String>,
    /// `porchr.opt.theme`, `porchr.opt.icons` (main.rs가 설정 파일 다음으로 본다)
    pub theme: Option<String>,
    pub icons: Option<String>,
}

/// `porchr.on_ui`가 받는 종류
const UI_KINDS: &[&str] = &[
    "mode", "focus", "keys", "win", "cursor", "scroll", "resize", "session", "sessions", "status", "usage", "agents", "pinned", "search", "asks", "confirm", "setup", "notify", "completion", "cmdline", "flows", "tabs",
];

/// 세션 하나의 표 (`porchr.sessions()`와 `porchr.fetch("sessions")`가 같은 모양, Lua식 snake_case)
pub fn session_json(i: &porchr_proto::SessionInfo, st: &UiState) -> serde_json::Value {
    json!({
        "session_id": i.session_id,
        "title": i.title,
        "cwd": i.cwd,
        "agent": i.agent,
        "state": i.state.name(),
        "waiting": i.waiting(),
        "created_ts": i.created_ts,
        "updated_ts": i.updated_ts,
        "current": i.session_id == st.session_id,
        "parent_session_id": i.parent_session_id,
        // 플러그인 API 3: 코어 SessionInfo의 나머지
        "order": i.order,
        "folder_order": st.sessions.folder_order.iter().position(|f| *f == i.cwd),
        "flow_step": i.flow_id.as_ref().map(|f| json!({"flow_id": f, "index": i.flow_step, "name": i.flow_step_name})),
        "queued_messages": i.queued_messages,
        "title_source": i.title_source,
        "agent_session_id": i.agent_session_id,
        "adopted_from": i.adopted_from.as_ref().map(|a| json!({"agent_session_id": a.agent_session_id, "fork": a.fork, "title": a.title})),
        "forked_from": i.forked_from,
        "forked_to": i.forked_to,
        "cleared_from": i.cleared_from,
        "cleared_to": i.cleared_to,
        "permission_mode": i.permission_mode,
        "spawned_by": i.spawned_by,
        "started": i.started,
        // 지우는 중 (코어가 뒤에서 지운다, 다 지우면 목록에서 빠진다. porchr#25). 옛 코어는 보내지 않는다(false)
        "deleting": i.deleting,
        // 지금 턴(턴 중이면)이나 이 코어에서 마지막으로 열린 턴: 연 것(user·session·flow·agent·unknown)·글을 보낸 세션·끝 까닭·오류.
        // 코어가 다시 뜬 뒤 턴이 없었거나 옛 코어면 nil
        "turn": i.turn.as_ref().map(|t| json!({
            "opener": t.opener.name(),
            "from_session_id": t.from_session_id,
            "stop_reason": t.stop_reason,
            "is_error": t.is_error,
        })),
        // 지금 도는 백그라운드 작업 수 (쉬어도 남을 수 있다), 이 porchr 세션에서 대화가 압축된 횟수. 옛 코어는 0
        "background_task_count": i.background_task_count,
        "compactions": i.compactions,
        // porchr에서 돈 턴의 토큰 합 (porchr#28): 모델마다 토큰·정가 어림 비용. 아직 센 턴이 없거나 옛 코어면 nil
        "tokens": i.tokens.as_ref().map(|t| json!({
            "turns": t.turns,
            "main_loop_only": t.main_loop_only,
            "models": t.models.iter().map(|m| json!({
                "model": m.model,
                "input_tokens": m.input_tokens,
                "output_tokens": m.output_tokens,
                "cache_read_tokens": m.cache_read_tokens,
                "cache_write_tokens": m.cache_write_tokens,
                "cost_usd": m.cost_usd,
            })).collect::<Vec<_>>(),
        })),
    })
}

/// 세션 목록의 지문 (`porchr.sessions()`에 보이는 칸, 고리마다 세서 JSON을 만들지 않는다)
fn sessions_fingerprint(st: &UiState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    st.session_id.hash(&mut h);
    st.sessions.folder_order.hash(&mut h);
    for i in &st.sessions.list {
        (&i.session_id, &i.title, &i.cwd, &i.agent, i.state.name(), i.waiting(), i.created_ts, i.updated_ts, &i.parent_session_id).hash(&mut h);
        (i.order, &i.flow_id, i.flow_step, &i.flow_step_name, i.queued_messages, &i.agent_session_id, &i.forked_from, &i.forked_to, &i.cleared_from, &i.cleared_to).hash(&mut h);
        (&i.permission_mode, &i.spawned_by, i.started, i.adopted_from.as_ref().map(|a| (&a.agent_session_id, a.fork, &a.title)), i.deleting).hash(&mut h);
        (i.turn.as_ref().map(|t| (t.opener.name(), &t.from_session_id, &t.stop_reason, t.is_error)), i.background_task_count, i.compactions).hash(&mut h);
        if let Some(t) = &i.tokens {
            (t.turns, t.main_loop_only).hash(&mut h);
            for m in &t.models {
                (&m.model, m.input_tokens, m.output_tokens, m.cache_read_tokens, m.cache_write_tokens, m.cost_usd.map(f64::to_bits)).hash(&mut h);
            }
        }
        // 이름 출처는 데이터 없는 enum: 갈래만 센다 (세션마다 글을 만들지 않게)
        i.title_source.as_ref().map(std::mem::discriminant).hash(&mut h);
    }
    h.finish()
}

/// 값의 지문 (바뀌었나만 본다): JSON의 해시
fn fingerprint<T: serde::Serialize>(v: &T) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_vec(v).unwrap_or_default().hash(&mut h);
    h.finish()
}

fn rt(msg: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(msg.into())
}

fn lua_err(e: mlua::Error) -> anyhow::Error {
    anyhow!("{e}")
}

impl PluginHost {
    /// 시험: 플러그인이 낸 소리 (파일, 소리 크기). 시험 빌드의 소리는 명령 없이 적기만 한다
    #[cfg(test)]
    pub fn sounds_played(&self) -> Vec<(std::path::PathBuf, f64)> {
        self.sounds.borrow().log.clone()
    }

    /// 플러그인들을 읽는다. 하나라도 오류면 Err (시험용: main.rs는 하나씩 버리는 [`PluginHost::load_each`])
    #[cfg(test)]
    pub fn load(sources: &[PluginSource]) -> Result<Self> {
        let (h, fails) = Self::load_each(sources)?;
        match fails.into_iter().next() {
            Some(f) => Err(anyhow!("{}", f.error)),
            None => Ok(h),
        }
    }

    /// 플러그인들을 한 Lua 상태에 차례로 읽는다. 하나가 오류면 그것이 등록한 것(키맵·모드·묶음 이름·이벤트 함수·에이전트 줄·
    /// `porchr.opt`·창·버퍼·배치 함수·쌓인 일)만 되돌리고 다음 것을 읽는다 (남의 플러그인 하나가 다른 플러그인까지 내리지 않는다).
    /// Lua를 띄우지 못할 때만 Err
    pub fn load_each(sources: &[PluginSource]) -> Result<(Self, Vec<LoadFail>)> {
        let lua = Lua::new();
        // 키맵 목록 줄은 키맵을 맞추기 전(키를 묶은 플러그인이 없다)에는 내장 키맵 줄 (플러그인이 없을 때의 엔진 키맵 목록과 같다)
        let reg = Rc::new(RefCell::new(Registry {
            keymap_list: crate::keymap::BUILTIN.iter().map(|(place, key, a)| [place.label().into_owned(), key.to_string(), a.label().into_owned()]).collect(),
            ..Registry::default()
        }));
        let cmds = Rc::new(RefCell::new(Vec::new()));
        let panels = Rc::new(RefCell::new(crate::panel::Panels::default()));
        let (jobs, job_rx) = crate::jobs::Async::new();
        let jobs = Rc::new(RefCell::new(jobs));
        install_api(&lua, &reg, &cmds, &panels).map_err(lua_err)?;
        // 답 고르기: 맡기·답을 받을 수 있나는 UI 상태와 같은 것을 본다
        let ask_gate: Rc<RefCell<crate::ask_api::Gate>> = Default::default();
        crate::ask_api::install(&lua, &lua.globals().get::<Table>("porchr").map_err(lua_err)?, &cmds, &ask_gate).map_err(lua_err)?;
        let confirm_gate: Rc<RefCell<crate::confirm_api::Gate>> = Default::default();
        crate::confirm_api::install(&lua, &lua.globals().get::<Table>("porchr").map_err(lua_err)?, &cmds, &confirm_gate, &ask_gate).map_err(lua_err)?;
        // 처음 실행 창 읽기·맡기·답
        let setup_gate: Rc<RefCell<crate::setup_api::Gate>> = Default::default();
        crate::setup_api::install(&lua, &lua.globals().get::<Table>("porchr").map_err(lua_err)?, &cmds, &setup_gate, &ask_gate).map_err(lua_err)?;
        // which-key·자동완성 창·찾기 줄 읽기와 맡기
        crate::pickers_api::install(&lua, &lua.globals().get::<Table>("porchr").map_err(lua_err)?, &cmds, &panels).map_err(lua_err)?;
        let decor = Rc::new(crate::decor::Decor::default());
        {
            // 꾸미기 함수 안에서 쌓인 동작·알림은 버린다 (decor.rs). 버린 동작·fetch의 콜백도 지운다
            let (a, b, r) = (cmds.clone(), cmds.clone(), reg.clone());
            let truncate = move |n: usize| {
                let dropped: Vec<Cmd> = b.borrow_mut().drain(n..).collect();
                let mut r = r.borrow_mut();
                for c in dropped {
                    match c {
                        Cmd::Call { cb: Some(id), .. } | Cmd::Fetch { cb: id, .. } => {
                            r.callbacks.remove(&id);
                        }
                        _ => {}
                    }
                }
            };
            decor.attach(&lua, crate::decor::Fence { len: Box::new(move || a.borrow().len()), truncate: Box::new(truncate) });
        }
        install_decorate(&lua, &reg, &decor).map_err(lua_err)?;
        crate::jobs::install(&lua, &lua.globals().get::<Table>("porchr").map_err(lua_err)?, &jobs).map_err(lua_err)?;
        let images: Rc<RefCell<crate::image_api::Images>> = Default::default();
        crate::image_api::install(&lua, &lua.globals().get::<Table>("porchr").map_err(lua_err)?, &images, &panels).map_err(lua_err)?;
        let sounds: Rc<RefCell<crate::sound::Sounds>> = Default::default();
        crate::sound::install(&lua, &lua.globals().get::<Table>("porchr").map_err(lua_err)?, &sounds).map_err(lua_err)?;
        // porchr.opt를 통째로 베끼는 함수와, 베낀 것을 그 표 자리에 다시 채우는 함수 (되돌릴 때: 앞 플러그인이 `local o = porchr.opt`로
        // 잡아 둔 표가 그대로 맞게)
        let copy: Function = lua
            .load("local function c(t, d) if type(t) ~= 'table' or d > 8 then return t end local r = {} for k, v in pairs(t) do r[k] = c(v, d + 1) end return r end return function(t) return c(t, 0) end")
            .eval()
            .map_err(lua_err)?;
        let refill: Function = lua
            .load("return function(dst, src) for k in pairs(dst) do dst[k] = nil end for k, v in pairs(src) do dst[k] = v end end")
            .eval()
            .map_err(lua_err)?;
        let mut fails = vec![];
        let mut loaded = vec![];
        // porchr.style(): 읽는 조작 플러그인의 조작 모양 (화면 플러그인이 읽을 때 자기 기본 키를 고른다). 그 플러그인이 고장 나면 nil
        {
            let porchr: Table = lua.globals().get("porchr").map_err(lua_err)?;
            let style = sources.iter().find_map(|s| s.keymap.clone()).filter(|s| !s.is_empty());
            porchr.set("_style", style).map_err(lua_err)?;
        }
        for (i, s) in sources.iter().enumerate() {
            let porchr: Table = lua.globals().get("porchr").map_err(lua_err)?;
            // 플러그인 폴더의 lua/ 모듈 (`require("porchr_code.x")`): 폴더 플러그인이면 package.path 앞에 둔다 (읽은 뒤에도 남는다)
            if let Some(dir) = s.entry.parent().filter(|d| d.join(crate::discover::MANIFEST).is_file()) {
                let package: Table = lua.globals().get("package").map_err(lua_err)?;
                let old: String = package.get("path").unwrap_or_default();
                let lua_dir = dir.join("lua");
                package.set("path", format!("{0}/?.lua;{0}/?/init.lua;{old}", lua_dir.display())).map_err(lua_err)?;
            }
            let opt_ref: LuaValue = porchr.get("opt").map_err(lua_err)?;
            let opt_saved: LuaValue = copy.call(opt_ref.clone()).map_err(lua_err)?;
            let (modes, groups, handlers, ui_handlers) = {
                let mut r = reg.borrow_mut();
                r.loading = Some(i);
                r.replaced_maps.clear();
                r.replaced_actions.clear();
                r.replaced_slash.clear();
                (r.modes.clone(), r.groups.clone(), r.handlers.len(), r.ui_handlers.len())
            };
            let ncmds = cmds.borrow().len();
            panels.borrow_mut().begin_plugin(i);
            crate::theme::plugin_begin(Some(i));
            crate::icons::plugin_begin(Some(i));
            jobs.borrow_mut().loading = Some(i);
            let p = &s.entry;
            // 그림의 상대 경로는 이 플러그인 폴더에서 (`porchr.image.load`)
            images.borrow_mut().loading = Some((i, p.parent().map(|d| d.to_path_buf()).unwrap_or_default()));
            sounds.borrow_mut().loading = Some((i, p.parent().map(|d| d.to_path_buf()).unwrap_or_default()));
            // Lua 오류 글의 자리는 "플러그인 폴더/파일:줄" (긴 경로는 Lua가 잘라 무엇인지 알 수 없었다). 알림은 오류의 첫 줄만 (stack traceback 없이)
            let short = match (p.parent().and_then(|d| d.file_name()), p.file_name()) {
                (Some(d), Some(f)) => format!("@{}/{}", d.to_string_lossy(), f.to_string_lossy()),
                _ => format!("@{}", p.display()),
            };
            let res = std::fs::read_to_string(p)
                .map_err(|e| format!("{}: {e}", t!("plugin.read_failed", path = p.display())))
                .and_then(|src| lua.load(&src).set_name(short).exec().map_err(|e| format!("{}: {}", s.label, e.to_string().lines().next().unwrap_or_default())));
            match res {
                Ok(()) => loaded.push(s.label.clone()),
                Err(error) => {
                    // 이 플러그인이 등록한 것만 되돌린다
                    let mut r = reg.borrow_mut();
                    r.maps.retain(|m| m.owner != Some(i));
                    let back = std::mem::take(&mut r.replaced_maps);
                    r.maps.extend(back);
                    r.actions.retain(|a| a.owner != Some(i));
                    let back = std::mem::take(&mut r.replaced_actions);
                    r.actions.extend(back);
                    r.slash.retain(|(_, owner)| *owner != Some(i));
                    let back = std::mem::take(&mut r.replaced_slash);
                    r.slash.extend(back);
                    r.modes = modes;
                    r.groups = groups;
                    r.handlers.truncate(handlers);
                    r.ui_handlers.truncate(ui_handlers);
                    r.changed = true;
                    r.generation += 1;
                    drop(r);
                    cmds.borrow_mut().truncate(ncmds);
                    match (&opt_ref, &opt_saved) {
                        (LuaValue::Table(_), LuaValue::Table(_)) => {
                            refill.call::<()>((opt_ref.clone(), opt_saved)).map_err(lua_err)?;
                            porchr.set("opt", opt_ref).map_err(lua_err)?;
                        }
                        _ => porchr.set("opt", opt_saved).map_err(lua_err)?,
                    }
                    panels.borrow_mut().drop_owner(i);
                    decor.drop_owner(i);
                    crate::theme::plugin_drop(i);
                    crate::icons::plugin_drop(i);
                    jobs.borrow_mut().drop_owner(i);
                    images.borrow_mut().drop_owner(i);
                    sounds.borrow_mut().drop_owner(i);
                    if s.keymap.is_some() {
                        porchr.set("_style", LuaValue::Nil).map_err(lua_err)?;
                    }
                    fails.push(LoadFail { index: i, error });
                }
            }
            let mut r = reg.borrow_mut();
            r.loading = None;
            r.replaced_maps.clear();
            r.replaced_actions.clear();
            r.replaced_slash.clear();
        }
        panels.borrow_mut().loading = None;
        crate::theme::plugin_begin(None);
        crate::icons::plugin_begin(None);
        jobs.borrow_mut().loading = None;
        images.borrow_mut().loading = None;
        sounds.borrow_mut().loading = None;
        let porchr: Table = lua.globals().get("porchr").map_err(lua_err)?;
        let opt: Table = porchr.get("opt").map_err(lua_err)?;
        let leader_raw: String = opt.get("leader").unwrap_or_else(|_| " ".into());
        let leader = parse_keys(&leader_raw).ok().and_then(|v| v.into_iter().next()).unwrap_or_else(|| "<Space>".into());
        let hangul_keys: bool = opt.get("hangul_keys").unwrap_or(false);
        let builtin_keys: bool = opt.get("builtin_keys").unwrap_or(true);
        let timeoutlen = Duration::from_millis(opt.get::<Option<u64>>("timeoutlen").ok().flatten().unwrap_or(TIMEOUTLEN_MS));
        let transcript_pad_top = opt.get::<Option<u16>>("transcript_padding_top").ok().flatten().unwrap_or(DEFAULT_TRANSCRIPT_PAD_TOP).clamp(0, 3);
        let hide_work: bool = opt.get::<Option<bool>>("hide_work").ok().flatten().unwrap_or(false);
        let scrollbar: bool = opt.get::<Option<bool>>("scrollbar").ok().flatten().unwrap_or(true);
        let buffer_follow_append = opt.get::<Option<String>>("buffer_follow").ok().flatten().is_some_and(|v| v == "append");
        let buffer_subs: bool = opt.get::<Option<bool>>("buffer_subs").ok().flatten().unwrap_or(false);
        let canvas_open = opt.get::<Option<String>>("canvas_open").ok().flatten().and_then(|v| crate::canvas::OpenMode::parse(&v)).unwrap_or_default();
        let canvas_split = opt.get::<Option<String>>("canvas_split").ok().flatten().and_then(|v| crate::canvas::SplitSide::parse(&v)).unwrap_or_default();
        let mouse: bool = opt.get::<Option<bool>>("mouse").ok().flatten().unwrap_or(true);
        let mousescroll = opt.get::<Option<usize>>("mousescroll").ok().flatten().unwrap_or(MOUSESCROLL).min(100);
        let mouselinks: bool = opt.get::<Option<bool>>("mouselinks").ok().flatten().unwrap_or(true);
        let tmux_pane_is_vim: bool = opt.get::<Option<bool>>("tmux_pane_is_vim").ok().flatten().unwrap_or(false);
        let clipboard = opt.get::<Option<String>>("clipboard").ok().flatten().is_some_and(|c| c.split(',').any(|x| x.trim() == "unnamedplus"));
        let autoindent: bool = opt.get::<Option<bool>>("autoindent").ok().flatten().unwrap_or(false);
        let normal_after_submit: bool = opt.get::<Option<bool>>("normal_after_submit").ok().flatten().unwrap_or(false);
        let shiftwidth = opt.get::<Option<usize>>("shiftwidth").ok().flatten().unwrap_or(2).clamp(1, 16);
        let theme = opt.get::<Option<String>>("theme").ok().flatten().filter(|t| !t.is_empty());
        let icons = opt.get::<Option<String>>("icons").ok().flatten().filter(|t| !t.is_empty());
        let d = crate::search::Opts::default();
        let flag = |k: &str, def: bool| opt.get::<Option<bool>>(k).ok().flatten().unwrap_or(def);
        let search_opts = crate::search::Opts {
            ignorecase: flag("ignorecase", d.ignorecase),
            smartcase: flag("smartcase", d.smartcase),
            hlsearch: flag("hlsearch", d.hlsearch),
            incsearch: flag("incsearch", d.incsearch),
            wrapscan: flag("wrapscan", d.wrapscan),
        };
        let completion_opts = {
            let d = crate::complete::Opts::default();
            match opt.get::<Option<Table>>("completion").ok().flatten() {
                Some(t) => crate::complete::Opts {
                    ghost: t.get::<Option<bool>>("ghost").ok().flatten().unwrap_or(d.ghost),
                    auto_show: t.get::<Option<bool>>("auto_show").ok().flatten().unwrap_or(d.auto_show),
                    min_length: t.get::<Option<usize>>("min_length").ok().flatten().unwrap_or(d.min_length).clamp(1, 10),
                    docs: t.get::<Option<bool>>("docs").ok().flatten().unwrap_or(d.docs),
                },
                None => d,
            }
        };
        // 읽는 동안 mode.set을 불렀으면 그것이 첫 모드, 아니면 처음 정의한 모드. 창 포커스(`enter = true`·`win.focus`)는 `start`에서
        // 한다. 콜백을 기다리는 동작과 `porchr.fetch`도 `start`에서 (부품 플러그인이 읽을 때 목록을 묻는다).
        // 다른 동작·알림은 전처럼 버린다 (읽는 동안에는 화면이 없다)
        let mut start = None;
        cmds.borrow_mut().retain(|c| match c {
            Cmd::Mode(m) => {
                start = Some(m.clone());
                false
            }
            Cmd::Focus(_) | Cmd::WinGone(_) | Cmd::Fetch { .. } | Cmd::Call { cb: Some(_), .. } | Cmd::InputShown(_) => true,
            _ => false,
        });
        let start = start.or_else(|| reg.borrow().modes.first().map(|m| m.name.clone()));
        Ok((Self {
            lua,
            reg,
            cmds,
            panels,
            decor,
            ask_gate,
            ui_asks: None,
            pushed_asks: RefCell::new(None),
            confirm_gate,
            ui_confirm: None,
            pushed_confirm: RefCell::new(None),
            setup_gate,
            ui_setup: None,
            pushed_setup: RefCell::new(None),
            notify_gate: Default::default(),
            pushed_notify: RefCell::new(None),
            pick_gate: Default::default(),
            ui_completion: None,
            ui_cmdline: None,
            pushed_pickers: RefCell::new([None; 3]),
            jobs,
            images,
            sounds,
            job_rx: Some(job_rx),
            mode: start,
            leader,
            hangul_keys,
            builtin_keys,
            timeoutlen,
            pending_keys: vec![],
            panel_keys: vec![],
            in_key: false,
            declined: false,
            declined_effects: vec![],
            win_consumed: false,
            pending_since: None,
            count: None,
            call_count: None,
            op: None,
            char_wait: None,
            flash_op: None,
            search_opts,
            completion_opts,
            pushed_commands: RefCell::new(None),
            pushed_models: RefCell::new(None),
            pushed_agents: RefCell::new(None),
            pushed_themes: RefCell::new(None),
            binding_keys: String::new(),
            visual_return: None,
            normal_once: None,
            clipboard,
            autoindent,
            normal_after_submit,
            shiftwidth,
            transcript_pad_top,
            hide_work,
            scrollbar,
            buffer_follow_append,
            buffer_subs,
            canvas_open,
            canvas_split,
            mouse,
            mousescroll,
            mouselinks,
            tmux_pane_is_vim,
            started: false,
            ui_last: None,
            ui_keys: None,
            ui_screen: None,
            ui_session: None,
            ui_wins: HashMap::new(),
            ui_cursors: HashMap::new(),
            ui_tops: HashMap::new(),
            ui_engine: HashMap::new(),
            ui_sessions: None,
            ui_status: None,
            ui_usage: None,
            ui_agents: None,
            ui_pinned: None,
            ui_flows: None,
            pushed_flows: RefCell::new(None),
            ui_tabs: None,
            pushed_tabs: RefCell::new(None),
            modal_seen: RefCell::new(std::collections::HashSet::new()),
            ui_search: None,
            pushed_turns: RefCell::new(None),
            pushed_sessions: RefCell::new(None),
            pushed_hints: RefCell::new(None),
            loaded,
            theme,
            icons,
        }, fails))
    }

    /// 첫 모드로 들어간다. 안내 문구의 키와 키맵 목록도 채운다. 읽는 동안 쌓인 일(창 포커스, 콜백을 기다리는 동작, fetch)을 하고
    /// 그 일을 돌려준다 (부르는 쪽이 다음 고리에서 한다)
    pub fn start(&mut self, st: &mut UiState) -> Vec<Effect> {
        let restarted = self.started;
        st.panels = self.panels.clone();
        st.decor = self.decor.clone();
        st.images = self.images.clone();
        st.ask_gate = self.ask_gate.clone();
        st.confirm_gate = self.confirm_gate.clone();
        st.setup_gate = self.setup_gate.clone();
        st.notify_gate = self.notify_gate.clone();
        st.pick_gate = self.pick_gate.clone();
        st.clipboard = self.clipboard;
        st.input.set_indent_opts(self.autoindent, self.shiftwidth);
        st.search_opts = self.search_opts;
        st.completion_opts = self.completion_opts;
        st.transcript_pad_top = self.transcript_pad_top;
        st.scrollbar = self.scrollbar;
        st.buffer_follow_append = self.buffer_follow_append;
        st.buffer_subs = self.buffer_subs;
        st.canvas.open = self.canvas_open;
        st.canvas.split = self.canvas_split;
        if !self.started {
            // 세션을 바꿀 때마다 다시 하지 않는다
            self.started = true;
            st.hide_work = self.hide_work;
        }
        self.sync_slash(st);
        // 키를 묶은 플러그인이 없으면(조작 플러그인 없이 화면 묶음만, `--no-keymap`) 안내 키·키맵 목록은 엔진의 내장 키맵 그대로
        if self.has_keys() {
            self.sync_keys(st);
        }
        if let Some(m) = self.mode.clone() {
            self.set_mode(&m, st);
        }
        // 세션을 바꿨는데 글을 받는 모드였으면: 모드는 그대로라 set_mode가 INSERT를 열지 않는다. 들어온 입력창에서 연다
        if let Some(m) = restarted.then(|| self.current_mode()).flatten().filter(|m| m.input) {
            st.begin_insert();
            st.input.set_replace(m.replace);
        }
        // 읽는 동안 부른 `porchr.reload()`는 하지 않는다 (읽을 때마다 다시 읽어 끝없이 돈다): 기록에만 남긴다
        let dropped = {
            let mut c = self.cmds.borrow_mut();
            let n = c.len();
            c.retain(|x| !matches!(x, Cmd::Reload));
            n - c.len()
        };
        if dropped > 0 {
            st.log(t!("plugin.reload_while_loading"));
        }
        // 읽는 동안 연 창의 포커스 (`enter = true`), 콜백을 기다리는 동작과 fetch
        self.drain(st)
    }

    /// 다시 읽은 호스트가 옛 호스트의 콜백 번호를 이어 센다: 옛 Lua 상태가 걸어 둔 동작·fetch의 답이 뒤에서 와도 새 콜백에 닿지 않게
    /// 켠 뒤 처음 한 번만 하는 것(`hide_work`를 엔진에 두기)도 다시 하지 않는다: 사용자가 바꾼 작업 과정 숨김이 다시 읽어도 그대로
    pub fn continue_ids_from(&mut self, old: &PluginHost) {
        let n = old.reg.borrow().next_cb;
        let mut r = self.reg.borrow_mut();
        r.next_cb = r.next_cb.max(n);
        self.started = old.started;
    }

    /// 다시 읽은 호스트가 엔진의 답 창·확인 창·처음 실행 창 막기를 넘겨받는다: 옛 호스트의 것(맡은 것은 `forget_claims`로 잊었다)을
    /// 이 호스트의 것에 옮긴다. 새 Lua 함수들은 이 호스트의 것을 가리키므로 값을 옮긴다 (`start`가 UI 상태도 이것을 가리키게 한다)
    pub fn carry_gates(&mut self, st: &UiState) {
        fn carry<T: Default>(to: &Rc<RefCell<T>>, from: &Rc<RefCell<T>>) {
            if !Rc::ptr_eq(to, from) {
                let v = std::mem::take(&mut *from.borrow_mut());
                *to.borrow_mut() = v;
            }
        }
        carry(&self.ask_gate, &st.ask_gate);
        carry(&self.confirm_gate, &st.confirm_gate);
        carry(&self.setup_gate, &st.setup_gate);
    }

    /// 키를 묶은 플러그인이 있나 (모드나 키맵). 없으면 키는 엔진의 내장 키맵이 그대로 받는다 (플러그인이 없을 때와 같다)
    pub fn has_keys(&self) -> bool {
        let r = self.reg.borrow();
        // 창 전용 키맵만 있으면 (화면 플러그인이 제 창 안 키만 묶었다: 떠 있는 창의 Esc·Tab) 키를 묶은 플러그인이 아니다
        !r.modes.is_empty() || r.maps.iter().any(|m| m.win.is_none())
    }

    /// 안내 문구의 키(`key_names`)와 키맵 목록 줄을 지금 키맵으로 맞춘다
    /// porchr가 맡는 슬래시 명령의 표를 상태로 (입력창 보내기·슬래시 메뉴가 쓴다)
    fn sync_slash(&self, st: &mut UiState) {
        let r = self.reg.borrow();
        if st.slash_commands.len() != r.slash.len() || st.slash_commands.iter().zip(&r.slash).any(|(a, (b, _))| a != b) {
            st.slash_commands = r.slash.iter().map(|(c, _)| c.clone()).collect();
        }
    }

    fn sync_keys(&self, st: &mut UiState) {
        self.sync_slash(st);
        self.reg.borrow_mut().changed = false;
        let r = self.reg.borrow();
        let mode_label = |name: &str| match name {
            OPERATOR_MODE => t!("plugin.operator_mode").into_owned(),
            _ => r.modes.iter().find(|m| m.name == name).map(|m| m.label.clone()).unwrap_or_else(|| name.to_string()),
        };
        let mut names: HashMap<Action, String> = HashMap::new();
        // 엔진에 없는 동작(화면 플러그인이 등록하는 keymap.list 등)에 묶은 키: 엔진 안내 글이 쓴다
        let mut screen_names: HashMap<String, String> = HashMap::new();
        // 같은 키·같은 설명·같은 창이면 모드를 한 줄로 합친다 (NORMAL·VISUAL·V-LINE  w  다음 단어).
        // 숨긴 키(다 아는 기본 vim 이동)는 뒤로 보낸다
        struct Row {
            modes: Vec<String>,
            win: Option<WinName>,
            menu: bool,
            keys: String,
            desc: String,
            hidden: bool,
        }
        let mut merged: Vec<Row> = vec![];
        // 시작 화면 window에 묶인 키 (porchr#79, 시작 화면 메뉴): 동작마다 처음 것, 숨긴 키는 빼고
        let mut start_keys: Vec<(String, String, String)> = vec![];
        // 한글 자모 키(한글 상태용으로 따로 묶은 것)는 보이지 않는다: 같은 동작의 영문 키가 보인다
        for m in r.maps.iter().filter(|m| !has_jamo(&m.keys)) {
            if m.win == Some(WinName::START) && !m.hidden {
                let name = match &m.binding {
                    Binding::Action(n) => n.clone(),
                    _ => String::new(),
                };
                // 화면 플러그인 동작은 그것을 등록한 플러그인이 있을 때만 메뉴에 (없으면 그 키는 알리기만 한다)
                let usable = !crate::keymap::screen_action(&name) || r.actions.iter().any(|a| a.name == name);
                if usable && (name.is_empty() || !start_keys.iter().any(|(n, _, _)| *n == name)) {
                    start_keys.push((name, display_keys(&m.keys), self.describe(&r, m)));
                }
            }
            let keys = display_keys(&m.keys);
            // 시작 화면 window의 한 글자 키는 안내 글의 키가 아니다 (그 창에서만 먹는다: 시작 화면 메뉴가 따로 보인다)
            match (&m.binding, m.binding.action()) {
                _ if m.win == Some(WinName::START) => {}
                (_, Some(a)) => {
                    names.entry(a).or_insert_with(|| keys.clone());
                }
                // 화면 플러그인 동작은 그것을 등록한 플러그인이 있을 때만 (없으면 그 키는 알리기만 한다: 안내 글이 권하지 않게)
                (Binding::Action(n), None) if !crate::keymap::screen_action(n) || r.actions.iter().any(|a| a.name == *n) => {
                    screen_names.entry(n.clone()).or_insert_with(|| keys.clone());
                }
                _ => {}
            }
            let desc = self.describe(&r, m);
            match merged.iter_mut().find(|row| row.win == m.win && row.menu == m.menu && row.keys == keys && row.desc == desc) {
                Some(row) => row.modes.push(mode_label(&m.mode)),
                None => merged.push(Row { modes: vec![mode_label(&m.mode)], win: m.win, menu: m.menu, keys, desc, hidden: m.hidden }),
            }
        }
        merged.sort_by_key(|row| row.hidden);
        let mut rows: Vec<[String; 3]> = merged
            .into_iter()
            .map(|row| {
                // 이름표가 빈 모드(모드가 하나인 normal 조작)는 "어디서"에 모드 이름 없이
                let modes: Vec<&str> = row.modes.iter().map(String::as_str).filter(|m| !m.is_empty()).collect();
                let place = match (row.win, modes.is_empty()) {
                    (Some(w), false) => format!("{} · {}", modes.join("·"), w.label()),
                    (Some(w), true) => w.label().into_owned(),
                    (None, false) if row.menu => t!("plugin.place_completion", modes = modes.join("·")).into_owned(),
                    (None, true) if row.menu => crate::keymap::Place::Completion.label().into_owned(),
                    (None, false) => modes.join("·"),
                    (None, true) => crate::keymap::Place::Global.label().into_owned(),
                };
                [place, row.keys, row.desc]
            })
            .collect();
        if self.builtin_keys {
            // 묶지 않은 동작은 내장 키가 그대로 먹는다
            for (a, k) in crate::keymap::builtin_key_names() {
                names.entry(a).or_insert(k);
            }
            // 내장 키맵이 화면 플러그인 동작에 묶은 키 (Ctrl+O 세션 고르기·Ctrl+F 세션 찾기 …): 그 동작을 등록한 플러그인이 있을 때만
            // (없으면 그 키는 알리기만 한다: 안내 글이 그 키를 권하지 않게)
            for (n, k) in crate::keymap::builtin_screen_key_names() {
                if r.actions.iter().any(|a| a.name == n) {
                    screen_names.entry(n.to_string()).or_insert(k);
                }
            }
            rows.extend(crate::keymap::BUILTIN.iter().map(|(place, key, a)| [t!("plugin.place_builtin", place = place.label()).into_owned(), key.to_string(), a.label().to_string()]));
            for k in crate::keymap::builtin_start_keys() {
                let usable = !crate::keymap::screen_action(&k.0) || r.actions.iter().any(|a| a.name == k.0);
                if usable && !start_keys.iter().any(|(n, _, _)| *n == k.0) {
                    start_keys.push(k);
                }
            }
        }
        st.start_keys = start_keys;
        st.key_names = names;
        st.screen_key_names = screen_names;
        drop(r);
        // 키맵 목록 (porchr.keymap.list(): 화면 플러그인의 키맵 목록 창)
        let mut w = self.reg.borrow_mut();
        w.keymap_list = rows;
        w.leader_name = Some(key_name(&self.leader));
    }

    /// 묶음 하나의 설명: desc, 없으면 동작 이름표
    fn describe(&self, r: &Registry, m: &Mapping) -> String {
        describe(r, m)
    }

    /// which-key 창을 띄울 때 (기다리는 앞 키가 있고 창이 아직 없을 때)
    pub fn deadline(&self, st: &UiState) -> Option<Instant> {
        let timers = self.jobs.borrow().deadline();
        let which = if st.which_key.is_some() { None } else { self.pending_since.map(|t| t + self.timeoutlen) };
        [timers, which].into_iter().flatten().min()
    }

    /// 끝난 작업을 받는 쪽 (main.rs 고리, 한 번)
    pub fn take_jobs(&mut self) -> Option<tokio::sync::mpsc::UnboundedReceiver<crate::jobs::JobDone>> {
        self.job_rx.take()
    }

    /// 때가 된 타이머의 함수를 부른다. 오류가 난 타이머는 알리고 멈춘다 (되풀이 타이머가 오류를 쏟지 않게)
    pub fn fire_timers(&mut self, st: &mut UiState) -> Vec<Effect> {
        let due = self.jobs.borrow_mut().take_due(Instant::now());
        if due.is_empty() {
            return vec![];
        }
        self.push_state(st);
        for (id, k) in due {
            let Ok(f) = self.lua.registry_value::<Function>(&k) else { continue };
            let mark = self.cmds.borrow().len();
            if let Err(e) = f.call::<()>(()) {
                self.jobs.borrow_mut().stop_timer(id);
                st.error(t!("plugin.error_timer", error = e));
                self.drop_claims_since(mark);
            }
        }
        self.drain(st)
    }

    /// 오류로 끝난 Lua 함수가 쌓은 맡기(답 창·확인 창·알림)는 버린다: 그 창은 지금 요청·확인 창·알림을 그리지 못했을 수 있다 (엔진 최소판이
    /// 뜬다). `mark`는 그 함수를 부르기 전의 쌓인 일 수
    fn drop_claims_since(&self, mark: usize) {
        let mut c = self.cmds.borrow_mut();
        let from = mark.min(c.len());
        let tail: Vec<Cmd> = c.drain(from..).filter(|x| !matches!(x, Cmd::Claim(_) | Cmd::ConfirmClaim(_) | Cmd::SetupClaim(_) | Cmd::NotifyClaim(_) | Cmd::PickClaim(..))).collect();
        c.extend(tail);
    }

    /// 작업이 끝났다: 그 콜백을 부른다 (`fn(res)`)
    pub fn job_done(&mut self, done: crate::jobs::JobDone, st: &mut UiState) -> Vec<Effect> {
        let Some(Some(k)) = self.jobs.borrow_mut().finish(done.id) else { return vec![] };
        let Ok(f) = self.lua.registry_value::<Function>(&k) else { return vec![] };
        self.push_state(st);
        let res = crate::jobs::result_table(&self.lua, &done);
        let mark = self.cmds.borrow().len();
        if let Err(e) = res.and_then(|r| f.call::<()>(r)) {
            st.error(t!("plugin.error_job", error = e));
            self.drop_claims_since(mark);
        }
        self.drain(st)
    }

    /// 시간이 됐으면 which-key 창을 띄운다. 마크 글자를 기다리면(`'` `` ` ``) 마크 목록 (LazyVim which-key의 marks).
    /// 띄울 것이 없어도(다음 키가 모두 숨긴 것) 한 번만 본다
    pub fn on_deadline(&mut self, st: &mut UiState) {
        if self.deadline(st).is_some_and(|d| Instant::now() >= d) {
            st.which_key = match &self.char_wait {
                // 마크로 가기(`'` `` ` ``)만 마크 목록을 띄운다 (`m`, `f` `t` `r`, INSERT `Ctrl+v` `Ctrl+r`은 아니다)
                Some(w) if matches!(w.action, Action::MarkJump | Action::MarkJumpLine) => st.marks_which_key(&w.keys),
                Some(_) => None,
                None => self.which_key(st.focus),
            };
            self.pending_since = None;
        }
    }

    /// 누른 키 중 leader 키를 `<leader>`로 (which-key 제목·showcmd)
    fn as_leader(&self, keys: &[String]) -> Vec<String> {
        keys.iter().map(|k| if *k == self.leader { "<leader>".to_string() } else { k.clone() }).collect()
    }

    /// 지금 누른 앞 키 다음에 누를 수 있는 키들 (키 순서)
    fn which_key(&self, win: WinName) -> Option<WhichKey> {
        let mode = self.mode.as_ref()?;
        let buf = &self.pending_keys;
        if buf.is_empty() {
            return None;
        }
        let r = self.reg.borrow();
        let same = |a: &[String], b: &[String]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y || (x == "<leader>" && *y == self.leader) || (y == "<leader>" && *x == self.leader));
        let mut entries: Vec<(String, WhichEntry)> = vec![];
        // 창 전용 묶음이 이 앞 키를 쓰면 그것만 보인다 (lookup과 같다). modal·글 받는 줄 창은 그 창 키맵을 모드와 상관없이 (lookup_win과 같다)
        let panel = self.panels.borrow().win(win).is_some_and(|w| w.cfg.modal || w.prompt.is_some());
        let scope = if panel { Some(win) } else { self.scope_for(&r, mode, win, buf) };
        for m in r.maps.iter().filter(|m| !m.menu && (panel || &m.mode == mode) && m.win == scope && !m.hidden && m.keys.len() > buf.len() && same(&m.keys[..buf.len()], buf)) {
            let next = &m.keys[buf.len()];
            let token = if next == "<leader>" { self.leader.clone() } else { next.clone() };
            if entries.iter().any(|(t, _)| *t == token) {
                continue;
            }
            let key = display_keys(std::slice::from_ref(next));
            let prefix: Vec<String> = m.keys[..=buf.len()].to_vec();
            let entry = if m.keys.len() == buf.len() + 1 {
                WhichEntry { key, label: self.describe(&r, m), group: false }
            } else {
                let name = r.groups.iter().rev().find(|(k, _)| same(k, &prefix)).map(|(_, n)| n.clone()).unwrap_or_else(|| t!("plugin.more_keys").into_owned());
                WhichEntry { key, label: name, group: true }
            };
            entries.push((token, entry));
        }
        // 소문자 → 대문자 → 기호·특수 키 순 (같은 글자는 소문자 먼저)
        entries.sort_by_key(|(t, _)| (t.starts_with('<'), t.to_lowercase(), t.chars().next().is_some_and(char::is_uppercase)));
        if entries.is_empty() {
            // 다음 키가 모두 숨긴 것이면 창을 띄우지 않는다
            return None;
        }
        Some(WhichKey { prefix: display_keys(&self.as_leader(buf)), entries: entries.into_iter().map(|(_, e)| e).collect() })
    }

    /// 기다리던 앞 키와 숫자 접두를 버린다 (기다리는 연산자는 남는다)
    fn clear_pending(&mut self, st: &mut UiState) {
        self.count = None;
        self.char_wait = None;
        self.pending_keys.clear();
        self.pending_since = None;
        st.which_key = None;
        self.update_showcmd(st);
    }

    /// 누르는 중인 키를 입력창 제목에 (vim showcmd): 연산자, 숫자 접두, 앞 키
    fn update_showcmd(&self, st: &mut UiState) {
        let mut s = self.op.as_ref().map(|o| o.keys.clone()).unwrap_or_default();
        if let Some(c) = self.count {
            s.push_str(&c.to_string());
        }
        if let Some(w) = &self.char_wait {
            s.push_str(&w.keys);
        }
        // leader 묶음은 which-key 창이 보여 준다
        if self.pending_keys.first().is_some_and(|k| *k != self.leader) {
            s.push_str(&display_keys(&self.as_leader(&self.pending_keys)).replace(' ', ""));
        }
        st.showcmd = (!s.is_empty()).then_some(s);
    }

    fn current_mode(&self) -> Option<ModeDef> {
        let name = self.mode.as_ref()?;
        self.reg.borrow().modes.iter().find(|m| &m.name == name).cloned()
    }

    fn set_mode(&mut self, name: &str, st: &mut UiState) {
        let Some(m) = self.reg.borrow().modes.iter().find(|m| m.name == name).cloned() else {
            st.error(t!("plugin.error_unknown_mode", name = name));
            return;
        };
        let old = self.current_mode();
        self.mode = Some(m.name.clone());
        self.op = None;
        self.clear_pending(st);
        // 이름표가 빈 모드(모드가 하나인 normal 조작)는 모드 이름이 없는 것으로: 입력창 제목에 모드를 보이지 않는다
        st.mode_label = Some(m.label.clone()).filter(|l| !l.is_empty());
        st.cursor_shape = m.cursor;
        if let Some(f) = m.focus {
            // 내장 창은 전처럼 (답 창은 요청이 있을 때만), Lua 창은 열렸고 포커스를 받을 때만
            let ok = if f.is_builtin() { f != WinName::PERMISSION || st.usable(f) == f } else { st.usable(f) == f };
            if st.focus != WinName::PERMISSION && ok {
                st.set_focus(f);
            }
        }
        // 입력창 vim 편집: INSERT 하나가 실행 취소 한 번, normal은 커서를 줄 끝 너머에 두지 않는다, visual 고르기
        st.vi_normal = !m.input;
        match (old.as_ref().is_some_and(|o| o.input), m.input) {
            (false, true) => st.begin_insert(),
            (true, false) => st.end_insert(),
            _ => {}
        }
        if m.input {
            st.input.set_replace(m.replace);
        }
        match m.visual {
            Some(kind) => {
                if old.as_ref().and_then(|o| o.visual).is_none() {
                    self.visual_return = old.map(|o| o.name);
                }
                st.visual_start(kind);
            }
            None => st.visual_stop(),
        }
        if m.visual.is_some() {
            // visual끼리 바꿀 때는 줄 끝 너머 한 칸에 남는다 (nvim과 같다)
            st.input.clamp_visual();
        } else if !m.input {
            st.input.clamp_normal();
        }
    }

    /// 보낸 글을 코어가 받은 뒤 (app.rs): `porchr.opt.normal_after_submit`이면 글을 받는 모드에서 normal로 (Esc와 같다).
    /// 입력창은 이미 비었다
    pub fn after_submit(&mut self, st: &mut UiState) {
        if !self.normal_after_submit || !self.current_mode().is_some_and(|m| m.input) {
            return;
        }
        let normal = self.reg.borrow().modes.iter().find(|m| !m.input && m.visual.is_none()).map(|m| m.name.clone());
        if let Some(n) = normal {
            self.set_mode(&n, st);
        }
    }

    /// 세션을 바꾸기 직전 (app.rs `attach`): 글을 받는 모드면 나가는 입력창의 INSERT를 마무리한다 (실행 취소 한 번·`.`·숫자 붙은 INSERT,
    /// 커서는 그대로). 들어오는 입력창은 `start`가 다시 연다 (INSERT `Ctrl+o` 뒤 세션 키, 지운 세션에서 옮길 때)
    pub fn before_switch(&mut self, st: &mut UiState) {
        if self.current_mode().is_some_and(|m| m.input) {
            st.input.keep_cursor_on_end();
            st.end_insert();
        }
    }

    /// 글을 받는 첫 모드로 (INSERT)
    fn enter_insert(&mut self, st: &mut UiState) {
        let insert = self.reg.borrow().modes.iter().find(|m| m.input).map(|m| m.name.clone());
        if let Some(m) = insert {
            self.set_mode(&m, st);
        }
    }

    /// 편집 동작 뒤: INSERT로 가자고 했으면 INSERT로, visual에서 연산자를 썼으면 visual 앞 모드로
    fn after_edit(&mut self, st: &mut UiState, was_visual_op: bool) {
        if std::mem::take(&mut st.enter_insert) {
            // R: 바꿔 쓰기 모드(`replace = true`인 첫 모드)로, 없으면 INSERT
            let replace = std::mem::take(&mut st.enter_replace).then(|| self.reg.borrow().modes.iter().find(|m| m.replace).map(|m| m.name.clone())).flatten();
            match replace {
                Some(r) => self.set_mode(&r, st),
                None => self.enter_insert(st),
            }
        } else if was_visual_op {
            let back = self.visual_return.clone().or_else(|| self.reg.borrow().modes.iter().find(|m| !m.input && m.visual.is_none()).map(|m| m.name.clone()));
            if let Some(b) = back {
                self.set_mode(&b, st);
            }
        }
    }

    /// 이 키들을 어느 키맵에서 찾나: 지금 창 전용 묶음 중에 맞는 것(딱 맞거나 앞부분)이 있으면 그 창, 없으면 보통 키맵(None).
    /// 그래서 창 전용 묶음은 같은 키로 시작하는 보통 묶음을 가린다 (nvim buffer-local + nowait, neo-tree와 같다)
    fn scope_for(&self, r: &Registry, mode: &str, win: WinName, buf: &[String]) -> Option<WinName> {
        // canvas window(`canvas.<번호>`)의 창 전용 키맵은 `win = "canvas"` 하나
        let win = crate::splits::keymap_win(win);
        // `keys_first` 창의 키맵은 키 차례 4에서 이미 봤다 (받지 않은 키가 여기 온다: 그 창의 묶음이 보통 키맵·leader를 가리지 않게)
        if self.panels.borrow().win(win).is_some_and(|w| w.cfg.keys_first) {
            return None;
        }
        let hit = r.maps.iter().any(|mp| mp.mode == mode && mp.win == Some(win) && mp.keys.len() >= buf.len() && self.starts_with(&mp.keys, buf));
        hit.then_some(win)
    }

    fn starts_with(&self, keys: &[String], buf: &[String]) -> bool {
        buf.iter().zip(keys).all(|(b, k)| k == b || (k == "<leader>" && *b == self.leader))
    }

    /// 버퍼의 키들과 맞는 묶음: (딱 맞는 것의 위치, 더 긴 것의 앞부분인가)
    fn lookup(&self, mode: &str, win: WinName, buf: &[String]) -> (Option<usize>, bool) {
        let r = self.reg.borrow();
        let scope = self.scope_for(&r, mode, win, buf);
        let mut exact = None;
        let mut prefix = false;
        for (i, mp) in r.maps.iter().enumerate() {
            if mp.menu || mp.mode != mode || mp.win != scope || mp.keys.len() < buf.len() {
                continue;
            }
            let same = buf.iter().zip(&mp.keys).all(|(b, k)| k == b || (k == "<leader>" && *b == self.leader));
            if !same {
                continue;
            }
            if mp.keys.len() == buf.len() {
                exact = Some(i);
            } else {
                prefix = true;
            }
        }
        (exact, prefix)
    }

    /// 지금 찾을 키맵: 연산자를 기다리면 연산자 뒤 키맵(`operator`)이 먼저, 없으면 지금 모드
    fn lookup_now(&self, mode: &str, win: WinName, buf: &[String]) -> (Option<usize>, bool) {
        if self.op.is_some() {
            let hit = self.lookup(OPERATOR_MODE, win, buf);
            if hit != (None, false) {
                return hit;
            }
        }
        self.lookup(mode, win, buf)
    }

    /// 떠 있는 창(찾기 줄 등)이 키를 받은 뒤: 연산자 뒤 찾기(`c/글<CR>`)가 INSERT로 가자고 했으면 INSERT로, 입력창 마크 맞추기
    pub fn after_overlay(&mut self, st: &mut UiState) {
        if st.enter_insert {
            self.after_edit(st, false);
        }
        if !self.current_mode().is_some_and(|m| m.input) {
            st.sync_input_marks();
        }
    }

    /// 엔진이 부를 부품 동작(`UiState::component_calls`)을 지금 부른다: 화면 플러그인이 등록한 것을 인자와 함께, 없으면 알린다 (조용한 것은 빼고).
    /// 사용자 키·마우스가 부른 엔진 동작이 쌓은 것은 그 키 안에서 부른다 (`in_key`: 연 창이 답 창의 포커스도 가져간다. `search.sessions_word` →
    /// `search.sessions{text}`가 다음 고리에서 열리면 포커스를 못 받아 그 뒤 키가 답 창으로 갔다). 나머지는 다음 고리(`fire_ui`)에서
    fn run_component_calls(&mut self, st: &mut UiState) -> Vec<Effect> {
        let mut effects = vec![];
        for (name, args, quiet) in std::mem::take(&mut st.component_calls) {
            let found = self.reg.borrow().actions.iter().rev().find(|a| a.name == name).map(|a| a.func.clone());
            match found {
                Some(k) => {
                    let args = self.to_lua(&args).unwrap_or(LuaValue::Nil);
                    let (res, more) = self.call_lua_action(&k, None, args, st);
                    if let Err(e) = res {
                        st.error(t!("plugin.error", error = e));
                    }
                    effects.extend(more);
                }
                None if !quiet => st.component_call_missing(&name, &args),
                None => {}
            }
        }
        // 보낸 슬래시 명령이 맡긴 동작: `porchr.action`과 같은 차례 (플러그인이 등록한 동작 → 인자를 받는 엔진 동작 → 엔진 동작). 그 키 안에서
        // 부르니 연 창이 포커스를 받는다
        for (name, args) in std::mem::take(&mut st.action_calls) {
            effects.extend(self.run_slash_action(&name, args, st));
        }
        effects
    }

    /// 슬래시 명령의 동작 하나를 부른다 ([`Self::run_component_calls`]). 없는 동작·맞지 않는 인자는 알린다 (Lua 오류가 아니다)
    fn run_slash_action(&mut self, name: &str, args: Option<serde_json::Value>, st: &mut UiState) -> Vec<Effect> {
        let lua = self.reg.borrow().actions.iter().rev().find(|a| a.name == name).map(|a| a.func.clone());
        if let Some(k) = lua {
            let args = args.as_ref().and_then(|a| self.to_lua(a).ok()).unwrap_or(LuaValue::Nil);
            let (res, effects) = self.call_lua_action(&k, None, args, st);
            if let Err(e) = res {
                st.error(t!("plugin.error", error = e));
            }
            return effects;
        }
        if args.is_none() {
            return self.run_named(name, st, None);
        }
        if screen_plugin_action(name) {
            st.component_missing(name);
            return vec![];
        }
        match self.call_engine(name, args, st, &mut None) {
            Ok(effects) => effects,
            Err(e) => {
                st.error(e);
                vec![]
            }
        }
    }

    pub fn on_key(&mut self, key: &KeyEvent, st: &mut UiState) -> Vec<Effect> {
        let was = std::mem::replace(&mut self.in_key, true);
        // 플러그인의 답 창(맡아 보이는 Lua 창 permission)에 포커스가 있으면: 창이 받지 않은 글자 키 바로 뒤의 Enter로 부른 답은 받지 않는다
        // (한글 상태 ㅛ+Enter, ask_api.rs. 플러그인은 그 글자를 보지 못한다). 최소판이면 ask.rs가 같은 것을 한다
        let answering = !was && st.focus == WinName::PERMISSION && !st.ask_minimal_keys() && self.panels.borrow().win(WinName::PERMISSION).is_some();
        let plain = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        if answering {
            self.ask_gate.borrow_mut().key_begin(key.code == KeyCode::Enter && plain);
        }
        self.win_consumed = false;
        if !was {
            st.flash_touched = false;
        }
        let mut effects = self.on_key_inner(key, st);
        effects.extend(self.run_component_calls(st));
        // flash 글자 찾기 칠하기: 찾기 밖의 키가 커서·글·모드를 바꿨거나 Esc면 끈다 (flash.rs)
        if !was {
            st.flash_settle(key.code == KeyCode::Esc && key.modifiers.is_empty());
        }
        if answering {
            let letter = matches!(key.code, KeyCode::Char(_)) && plain && !self.win_consumed;
            self.ask_gate.borrow_mut().key_end(letter);
        }
        self.in_key = was;
        // 모드가 없으면(조작 플러그인 없이) 키는 내장 키맵이 받았다: 플러그인이 없을 때와 같게 뒤처리도 하지 않는다
        if self.mode.is_none() {
            return effects;
        }
        // 입력창 마크를 글에 맞춘다 (inmarks.rs): INSERT는 나올 때 한 번 (그 INSERT가 바꾼 곳 하나).
        // INSERT Ctrl+o의 명령 뒤에 INSERT로 돌아가기 전에 맞춘다 (복사한 곳이 INSERT 동안 남았다)
        if !self.current_mode().is_some_and(|m| m.input) {
            st.sync_input_marks();
        }
        self.normal_once_done(st);
        self.update_showcmd(st);
        effects
    }

    /// 화면 플러그인의 확인 창이 지금 확인 창을 맡아 다 보이는 동안의 키 (confirm_api.rs): 포커스와 상관없이 모두 그 창
    /// (이름이 confirm인 Lua 창)의 키맵으로, 묶지 않은 키는 삼킨다 (옛 엔진 확인 창처럼 확인 창이 모든 키를 먼저 받는다)
    pub fn confirm_key(&mut self, key: &KeyEvent, st: &mut UiState) -> Vec<Effect> {
        let was = std::mem::replace(&mut self.in_key, true);
        // 사용자가 누른 키다 (App이 켜 두지만 여기서도: 확인 창의 답은 그때만 받는다)
        let user = std::mem::replace(&mut self.ask_gate.borrow_mut().user, true);
        self.win_consumed = false;
        let effects = self.panel_key(key, st, WinName::CONFIRM, true, false).unwrap_or_default();
        // 창이 묶지 않은 키(치던 글): 사용자 키로 열지 않은 확인 창이면 잠깐을 다시 잰다 (confirm_api.rs `typing`)
        if !self.win_consumed {
            if let Some(id) = st.confirm.as_ref().map(|c| c.id) {
                st.confirm_gate.borrow_mut().typing(id);
            }
        }
        self.ask_gate.borrow_mut().user = user;
        self.in_key = was;
        effects
    }

    /// 화면 플러그인의 처음 실행 창이 지금 창을 맡아 다 보이는 동안의 키 (setup_api.rs): 포커스와 상관없이 모두 그 창
    /// (이름이 setup인 Lua 창)의 키맵으로, 묶지 않은 키는 삼킨다. 치던 글이 답이 되지 않게 가드에 키의 갈래를 알린다
    pub fn setup_key(&mut self, key: &KeyEvent, st: &mut UiState) -> Vec<Effect> {
        use crate::setup_api::KeyKind;
        let was = std::mem::replace(&mut self.in_key, true);
        let user = std::mem::replace(&mut self.ask_gate.borrow_mut().user, true);
        self.win_consumed = false;
        let id = st.setup.id;
        let effects = self.panel_key(key, st, WinName::SETUP, true, false).unwrap_or_default();
        let plain_char = matches!(key.code, KeyCode::Char(_)) && !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        // Enter는 답 키다: 고르지 않은 Enter(창이 아무것도 하지 않았다)가 치던 글의 막기를 풀지 않게 글자처럼 둔다 ("abc⏎3⏎"의 둘째 Enter)
        let kind = match (self.win_consumed, plain_char || key.code == KeyCode::Enter) {
            (false, _) => KeyKind::Unbound,
            (true, true) => KeyKind::BoundChar,
            (true, false) => KeyKind::BoundOther,
        };
        // 답한 키(창이 닫혔다)는 가드에 넣지 않는다
        if st.setup.open && st.setup.id == id {
            st.setup_gate.borrow_mut().key(id, kind);
        }
        self.ask_gate.borrow_mut().user = user;
        self.in_key = was;
        effects
    }

    fn on_key_inner(&mut self, key: &KeyEvent, st: &mut UiState) -> Vec<Effect> {
        // 키 차례 4: 포커스 창이 modal이거나 글 받는 줄이 있으면 (Lua 고르기 창) 입력 모드처럼 숫자 접두·leader·연산자·
        // 자모 바꾸기를 건너뛰고 그 창의 키맵 → 글 받는 줄 → modal이면 삼킨다. 아니면 아래 보통 차례로 (보통 키맵 → 내장 키맵)
        // `keys_first` 창(답 창)도 그 창의 키맵을 먼저 보고, 묶지 않은 키는 삼키지 않고 아래 보통 차례로
        let f = st.focus;
        let panel = self.panels.borrow().win(f).map(|w| (w.cfg.modal, w.prompt.is_some(), w.cfg.keys_first)).filter(|(m, p, k)| *m || *p || *k).map(|(m, p, _)| (m, p));
        // `keys_first` 창(modal·글 받는 줄 없이)에서 보통 차례가 시작한 묶음(leader 등)을 이어 누르는 중이면 그 차례로 잇는다 (`Space e`)
        let regular_pending = !self.pending_keys.is_empty() && self.panel_keys.len() != self.pending_keys.len();
        let panel = panel.filter(|(m, p)| *m || *p || !regular_pending);
        if let Some((modal, prompt)) = panel {
            if let Some(effects) = self.panel_key(key, st, f, modal, prompt) {
                return effects;
            }
            let before = std::mem::take(&mut self.declined_effects);
            if !before.is_empty() {
                let mut effects = before;
                effects.extend(self.on_key_regular(key, st));
                return effects;
            }
        }
        self.on_key_regular(key, st)
    }

    /// 키 차례 5~7: 보통 키맵(한 글자 더 받기·자동완성·자모·숫자·앞 키·연산자·포커스 창 키맵·모드 키맵) → 내장 키맵
    fn on_key_regular(&mut self, key: &KeyEvent, st: &mut UiState) -> Vec<Effect> {
        // 키를 묶은 플러그인이 없으면(`--no-keymap`) 내장 키맵. 그 동작도 화면 플러그인이 등록한 것을 먼저 찾는다 (`act`와 같다)
        let Some(mode) = self.current_mode() else {
            return match st.builtin_key(key) {
                Some(Bind::Act(a)) => self.registered(a.name(), st, None).unwrap_or_else(|| st.handle(a).into_iter().collect()),
                Some(Bind::Component(n)) => self.component(n, st, None),
                None => vec![],
            };
        };
        let raw = key_token(key);
        let mut tok = raw.clone();
        // 한글 자모를 같은 자리 영문 키로: 글을 받지 않는 모드, 그리고 글을 받는 모드라도 입력창 밖(대화 창·트리: 친 글자가 들어갈 곳이 없다)이나
        // 여러 키 묶음의 다음 키를 기다릴 때(Ctrl+X 다음 ㄴ = s: 묶음에 없으면 그 키는 혼자 다시 처리되어 한글 그대로 들어간다).
        // 모드가 하나인 조작(normal)에서도 한글 상태로 트리의 q 등이 먹게
        if self.hangul_keys && (!mode.input || st.focus != WinName::INPUT || !self.pending_keys.is_empty()) {
            tok = hangul_to_qwerty(&tok);
        }
        // 글자 하나를 기다리는 중 (`m` 다음): 글자면 그 동작, Esc나 다른 키는 그만두기
        if let Some(w) = self.char_wait.take() {
            self.pending_since = None;
            st.which_key = None;
            return self.char_arrived(w, &tok, &raw, key, st);
        }
        // `s`(flash.jump): 친 키는 모두 찾는 글·이름표로 (flash.rs). 그사이 포커스가 다른 창으로 갔으면(답 창이 떴다) 그만두고 이 키는 그대로
        if st.flash_jumping() {
            if st.flash.as_ref().is_some_and(|f| f.win == st.focus) {
                return self.flash_jump_key(&tok, &raw, key, st);
            }
            st.flash_hide();
            self.flash_op = None;
        }
        // 자동완성 메뉴가 열려 있으면 `win = "completion"` 키를 먼저 찾는다. 그 동작이 지금 할 일이 없으면
        // (고른 줄 없이 Enter 등) 키를 원래대로 처리한다 (blink.cmp `fallback`)
        if mode.input && st.completion.is_some() && self.pending_keys.is_empty() && self.op.is_none() {
            let hit = self.reg.borrow().maps.iter().position(|m| m.menu && m.mode == mode.name && m.keys.len() == 1 && m.keys[0] == tok);
            if let Some(i) = hit.filter(|i| !self.compl_falls(*i, st) && self.when_ok(*i, st)) {
                return self.run_binding(i, st, None);
            }
        }
        // 숫자 접두 (vim count): 입력을 받지 않는 모드에서, 앞 키를 기다리지 않을 때. 0은 세기 시작한 뒤에만 숫자다.
        // 플러그인이 그 숫자를 이 창·모드에 묶었으면 묶은 쪽이 먼저다
        if !mode.input && self.pending_keys.is_empty() {
            let mut chars = tok.chars();
            let digit = match (chars.next(), chars.next()) {
                (Some(c), None) => c.to_digit(10),
                _ => None,
            };
            // 0은 세기 시작한 뒤에는 늘 숫자다 (`10j`. 처음 0은 줄 처음으로 묶을 수 있다)
            if let Some(d) = digit.filter(|d| *d > 0 || self.count.is_some()) {
                if (d == 0 && self.count.is_some()) || self.lookup_now(&mode.name, st.focus, std::slice::from_ref(&tok)) == (None, false) {
                    self.count = Some((self.count.unwrap_or(0) * 10 + d as usize).min(9999));
                    return vec![];
                }
            }
            // 숫자를 세는 중의 Del은 끝 자리를 지운다 (vim `count`의 <Del>)
            if tok == "<Del>" && self.count.is_some() {
                self.count = self.count.map(|c| c / 10).filter(|c| *c > 0);
                return vec![];
            }
            // Esc는 센 숫자와 기다리는 연산자를 버린다 (둘 다 없을 때만 Esc가 묶음으로 간다)
            if tok == "<Esc>" && (self.count.take().is_some() | self.op.take().is_some()) {
                return vec![];
            }
        }
        if !self.pending_keys.is_empty() {
            // 앞 키를 기다리는 중: Esc는 그만두기, BS는 한 키 뒤로 (which-key와 같다)
            match tok.as_str() {
                "<Esc>" => {
                    self.op = None;
                    self.clear_pending(st);
                    return vec![];
                }
                "<BS>" => {
                    self.pending_keys.pop();
                    if self.pending_keys.is_empty() {
                        self.clear_pending(st);
                    } else if st.which_key.is_some() {
                        st.which_key = self.which_key(st.focus);
                    }
                    return vec![];
                }
                _ => {}
            }
        }
        self.pending_keys.push(tok);
        let buf = self.pending_keys.clone();
        let (mut exact, prefix) = self.lookup_now(&mode.name, st.focus, &buf);
        // 할 일이 없는 자동완성 동작, 조건(`when`)이 참이 아닌 묶음은 묶이지 않은 것처럼 (메뉴가 닫혔을 때 Ctrl+N, 쉬는 턴의 Esc 등)
        if exact.is_some_and(|i| self.compl_falls(i, st) || !self.when_ok(i, st)) {
            exact = None;
        }
        if prefix {
            // 더 눌러야 한다 (gg의 첫 g, Space 다음 등). which-key 창이 떠 있으면 바로 고친다
            self.pending_since.get_or_insert_with(Instant::now);
            if st.which_key.is_some() {
                st.which_key = self.which_key(st.focus);
            }
            return vec![];
        }
        let count = self.count.take();
        self.clear_pending(st);
        if let Some(i) = exact {
            return self.run_binding(i, st, count);
        }
        if buf.len() > 1 {
            // 앞부분이 딱 맞는 묶음이 있었으면 그것을 한다. 그리고 마지막 키는 혼자 다시 처리한다
            // (실수로 누른 g 다음의 j가 사라지지 않게. vim은 버리지만 여기서는 덜 헷갈리는 쪽을 골랐다)
            let (head, _) = self.lookup_now(&mode.name, st.focus, &buf[..buf.len() - 1]);
            let head = head.filter(|i| self.when_ok(*i, st));
            let mut effects = match head {
                Some(i) => self.run_binding(i, st, count),
                None => vec![],
            };
            effects.extend(self.on_key(key, st));
            return effects;
        }
        // 연산자 대기 중에 묶이지 않은 키를 누르면 그만둔다 (vim과 같다)
        if self.op.take().is_some() {
            return vec![];
        }
        // 대화 창 normal·visual: 묶이지 않은 화살표·Home·End·BS도 이동이다 (입력창과 같다, 내장 전역 키를 끈 플러그인일 때)
        if !mode.input && st.focus == st.body_win && !self.builtin_keys {
            return match default_key(WinName::INPUT, key, false) {
                KeyResult::Action(a) => match normal_fallback(a) {
                    Some(m @ Action::Motion(_)) => self.act(m, st, count),
                    _ => vec![],
                },
                _ => vec![],
            };
        }
        // 묶이지 않은 키는 기본 키맵으로. 입력을 받지 않는 모드에서는 글자를 넣지 않는다
        match default_key(st.focus, key, self.builtin_keys) {
            KeyResult::Action(a) if !mode.input && st.focus == WinName::INPUT => match normal_fallback(a) {
                // visual에서 Enter는 보내지 않는다 (고른 채로 실수로 보내지 않게)
                Some(Action::Submit) if st.input.visual().is_some() => vec![],
                Some(a) => self.act(a, st, count),
                None => vec![],
            },
            KeyResult::Action(a) => self.act(a, st, None),
            KeyResult::Component(n) => self.component(n, st, count),
            KeyResult::Char(c) if mode.input => {
                st.input.insert_char(c);
                vec![]
            }
            _ => vec![],
        }
    }

    /// modal·글 받는 줄 창의 키 (키 차례 4). None이면 보통 차례로 넘긴다 (modal이 아닌 창의 묶이지 않은 키)
    fn panel_key(&mut self, key: &KeyEvent, st: &mut UiState, win: WinName, modal: bool, prompt: bool) -> Option<Vec<Effect>> {
        let mut tok = key_token(key);
        // 글을 받지 않는 `keys_first` 창(답 창)은 입력 안 받는 모드의 보통 차례처럼 한글 자모를 같은 자리 영문 키로 (nvim 조작의 j k가 한글 상태에서도)
        if !modal && !prompt && self.hangul_keys && !self.current_mode().is_some_and(|m| m.input) {
            tok = hangul_to_qwerty(&tok);
        }
        // 이 창 밖에서 기다리던 것(앞 키·연산자·숫자·글자 하나)은 버린다: 창을 닫고 돌아와 친 키가 그것과 이어지지 않게
        if self.panel_keys.len() != self.pending_keys.len() || self.op.is_some() || self.char_wait.is_some() || self.count.is_some() {
            self.op = None;
            self.panel_keys.clear();
            self.clear_pending(st);
        }
        // 앞 키를 기다리는 중의 Esc·BS는 그만두기·한 키 뒤로 (which-key와 같다)
        if !self.pending_keys.is_empty() && matches!(tok.as_str(), "<Esc>" | "<BS>") {
            if tok == "<BS>" && self.pending_keys.len() > 1 {
                self.pending_keys.pop();
                self.panel_keys.pop();
                if st.which_key.is_some() {
                    st.which_key = self.which_key(win);
                }
            } else {
                self.panel_keys.clear();
                self.clear_pending(st);
            }
            return Some(vec![]);
        }
        self.pending_keys.push(tok);
        self.panel_keys.push(*key);
        let buf = self.pending_keys.clone();
        let (exact, more) = self.lookup_win(win, &buf);
        if more {
            self.pending_since.get_or_insert_with(Instant::now);
            return Some(vec![]);
        }
        self.clear_pending(st);
        let typed = std::mem::take(&mut self.panel_keys);
        if let Some(i) = exact {
            // 창 키맵의 Lua 함수가 false를 돌려주면 그 키를 묶지 않은 것처럼 다음 차례로 (글 받는 줄 → modal이면 삼키기 → 보통 차례)
            self.declined = false;
            let effects = self.run_binding(i, st, None);
            if !std::mem::take(&mut self.declined) {
                self.win_consumed = true;
                return Some(effects);
            }
            if prompt {
                if let Some(more) = self.prompt_key(key, st, win) {
                    self.win_consumed = true;
                    return Some(effects.into_iter().chain(more).collect());
                }
            }
            if modal {
                return Some(effects);
            }
            // 보통 차례로 (함수가 낸 일은 그 뒤에 이어 붙인다)
            self.declined_effects = effects;
            return None;
        }
        if buf.len() > 1 {
            // 묶음이 끊겼다: 앞 키들은 글 받는 줄에 (vim에서 맞지 않은 앞 키가 글이 되는 것처럼), 이 키는 혼자 다시
            let mut effects = vec![];
            for k in &typed[..typed.len() - 1] {
                if prompt {
                    effects.extend(self.prompt_key(k, st, win).unwrap_or_default());
                }
            }
            effects.extend(self.on_key_inner(key, st));
            return Some(effects);
        }
        if prompt {
            if let Some(effects) = self.prompt_key(key, st, win) {
                self.win_consumed = true;
                return Some(effects);
            }
        }
        // modal이 삼키지 않는 엔진 키 하나: 창이 묶지 않은 Esc는 창은 두고 포커스만 그 앞 창으로 (Esc를 묶지 않은 창에 갇히지 않게)
        if modal && key.code == KeyCode::Esc && key.modifiers.is_empty() {
            st.window_gone(win);
            return Some(vec![]);
        }
        modal.then(Vec::new)
    }

    /// 이 창 전용 키맵에서 찾는다 (modal·글 받는 줄 창: 모드를 보지 않고, 지금 모드에 묶은 것이 먼저). 여러 키 묶음은 이 창 안에서만
    fn lookup_win(&self, win: WinName, buf: &[String]) -> (Option<usize>, bool) {
        let mode = self.mode.clone().unwrap_or_default();
        let r = self.reg.borrow();
        for this_mode in [true, false] {
            let mut hit = (None, false);
            for (i, mp) in r.maps.iter().enumerate() {
                if mp.menu || mp.win != Some(win) || (this_mode && mp.mode != mode) || mp.keys.len() < buf.len() || !self.starts_with(&mp.keys, buf) {
                    continue;
                }
                if mp.keys.len() == buf.len() {
                    hit.0.get_or_insert(i);
                } else {
                    hit.1 = true;
                }
            }
            if hit != (None, false) {
                return hit;
            }
        }
        (None, false)
    }

    /// 글 받는 줄의 키 (엔진이 받는다): 글자(한글 그대로, 자모를 영문으로 바꾸지 않는다), BS·Del, Ctrl+W·Ctrl+U, ←→·Home·End·
    /// Ctrl+A·Ctrl+E, 여러 줄이면 Alt·Shift+Enter·Ctrl+J 줄바꿈과 ↑↓(글 줄 사이), Enter는 `on_submit`. Ctrl+H는 받지 않는다 (창 이동).
    /// 한 줄이면 ↑↓도, Ctrl+N/P·Tab·Esc는 늘 받지 않는다 (창 키맵)
    fn prompt_key(&mut self, key: &KeyEvent, st: &mut UiState, win: WinName) -> Option<Vec<Effect>> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let submit = {
            let mut p = self.panels.borrow_mut();
            let pr = p.win_mut(win)?.prompt.as_mut()?;
            let before = pr.input.text().to_string();
            let multi = pr.multiline;
            let input = &mut pr.input;
            match key.code {
                KeyCode::Enter if (alt || shift) && multi => input.insert_char('\n'),
                KeyCode::Char('j') if ctrl && multi => input.insert_char('\n'),
                KeyCode::Up if multi && !ctrl && !alt => {
                    input.up();
                }
                KeyCode::Down if multi && !ctrl && !alt => {
                    input.down();
                }
                KeyCode::Enter if !ctrl && !alt && !shift => {}
                KeyCode::Backspace if alt => input.delete_word_back(),
                KeyCode::Char('w') if ctrl => input.delete_word_back(),
                KeyCode::Char('u') if ctrl => input.delete_to_start(),
                KeyCode::Char('a') if ctrl => input.home(),
                KeyCode::Char('e') if ctrl => input.end(),
                KeyCode::Backspace => input.backspace(),
                KeyCode::Delete => input.delete(),
                KeyCode::Left if !ctrl && !alt => input.left(),
                KeyCode::Right if !ctrl && !alt => input.right(),
                KeyCode::Home => input.home(),
                KeyCode::End => input.end(),
                KeyCode::Char(c) if !ctrl && !alt => input.insert_char(c),
                _ => return None,
            }
            if key.code == KeyCode::Enter && !ctrl && !alt && !shift {
                Some(before)
            } else if pr.input.text() != before {
                None
            } else {
                return Some(vec![]);
            }
        };
        Some(match submit {
            Some(text) => self.prompt_call(st, win, true, text),
            None => {
                let text = self.panels.borrow().win(win).and_then(|w| w.prompt.as_ref()).map(|p| p.input.text().to_string()).unwrap_or_default();
                self.prompt_call(st, win, false, text)
            }
        })
    }

    /// 글 받는 줄에 붙여 넣기 (포커스 창에 글 받는 줄이 있으면). 여러 줄이 아니면 줄바꿈은 빈칸으로
    pub fn prompt_paste(&mut self, st: &mut UiState, text: &str) -> Option<Vec<Effect>> {
        let win = st.focus;
        // 붙여 넣은 글을 그 창이 다듬는다 (`on_paste`): 오류면 알리고 그대로
        let shape = {
            let p = self.panels.borrow();
            let pr = p.win(win)?.prompt.as_ref()?;
            pr.on_paste.as_ref().and_then(|k| self.lua.registry_value::<Function>(k).ok())
        };
        let mut text = std::borrow::Cow::Borrowed(text);
        if let Some(f) = shape {
            self.push_state(st);
            match f.call::<Option<String>>(text.to_string()) {
                Ok(Some(t)) => text = std::borrow::Cow::Owned(t),
                Ok(None) => {}
                Err(e) => st.error(t!("plugin.error_prompt", win = win.name(), error = e)),
            }
        }
        let now = {
            let mut p = self.panels.borrow_mut();
            let pr = p.win_mut(win)?.prompt.as_mut()?;
            let t = if pr.multiline { text.replace("\r\n", "\n").replace('\r', "\n") } else { text.replace(['\r', '\n'], " ") };
            pr.input.insert_str(&t);
            pr.input.text().to_string()
        };
        Some(self.prompt_call(st, win, false, now))
    }

    /// 글 받는 줄의 `on_change`(바뀐 글)·`on_submit`(Enter)을 부른다
    fn prompt_call(&mut self, st: &mut UiState, win: WinName, submit: bool, text: String) -> Vec<Effect> {
        let f = {
            let p = self.panels.borrow();
            let pr = p.win(win).and_then(|w| w.prompt.as_ref());
            let key = pr.and_then(|pr| if submit { pr.on_submit.as_ref() } else { pr.on_change.as_ref() });
            key.and_then(|k| self.lua.registry_value::<Function>(k).ok())
        };
        let Some(f) = f else { return vec![] };
        self.push_state(st);
        let mark = self.cmds.borrow().len();
        if let Err(e) = f.call::<()>(text) {
            st.error(t!("plugin.error_prompt", win = win.name(), error = e));
            self.drop_claims_since(mark);
        }
        self.drain(st)
    }

    /// INSERT `Ctrl+o`: normal로 가서 명령 하나를 기다린다. 커서는 그 자리 (Esc처럼 왼쪽으로 가지 않는다. 줄 끝이면 끝 글자)
    fn normal_once(&mut self, st: &mut UiState) {
        let Some(cur) = self.current_mode().filter(|m| m.input) else { return };
        let normal = self.reg.borrow().modes.iter().find(|m| !m.input && m.visual.is_none()).map(|m| m.name.clone());
        let Some(normal) = normal.filter(|_| st.focus == WinName::INPUT) else { return };
        let t = st.input.text();
        let p = st.input.cursor();
        let at_eol = p == crate::edit::line_end(t, p) && p > crate::edit::line_start(t, p);
        let (line, want) = (crate::edit::line_of(t, p), crate::edit::col_of(t, p));
        // INSERT에서 나오며 자동 들여쓰기만 있던 줄은 지운다: 커서는 그 뒤 자리 (미리 잡은 자리가 다음 줄 글자 가운데였다)
        st.input.keep_cursor_on_end();
        self.set_mode(&normal, st);
        let p = crate::edit::clamp_normal(st.input.text(), st.input.cursor());
        st.input.set_cursor_want(p, want);
        st.mode_label = Some(format!("({})", cur.label));
        self.normal_once = Some((cur.name, at_eol, line, false));
    }

    /// INSERT `Ctrl+o` 뒤 명령 하나가 끝났으면 (기다리는 키·연산자·숫자가 없고 normal이면) 돌아간다.
    /// 줄 끝에서 눌렀고 같은 줄이거나, 지킬 열이 커서보다 뒤이고 커서가 끝 글자면 줄 끝으로 (nvim `ins_at_eol`)
    fn normal_once_done(&mut self, st: &mut UiState) {
        let Some((ret, at_eol, line, armed)) = self.normal_once.clone() else { return };
        if !armed {
            self.normal_once = Some((ret, at_eol, line, true));
            return;
        }
        let Some(mode) = self.current_mode() else { return };
        if mode.input {
            // 그 명령이 INSERT로 갔다 (Ctrl+o a 등)
            self.normal_once = None;
            return;
        }
        let idle = self.op.is_none() && self.count.is_none() && self.char_wait.is_none() && self.pending_keys.is_empty() && st.cmdline.is_none();
        if mode.visual.is_some() || !idle {
            if mode.visual.is_none() {
                st.mode_label = Some(format!("({})", self.reg.borrow().modes.iter().find(|m| m.name == ret).map(|m| m.label.clone()).unwrap_or_default()));
            }
            return;
        }
        self.normal_once = None;
        let t = st.input.text();
        let p = st.input.cursor();
        let le = crate::edit::line_end(t, p);
        let on_last = p < le && crate::edit::next(t, p) == le;
        let eol = ((at_eol && crate::edit::line_of(t, p) == line) || st.input.want() > crate::edit::col_of(t, p)) && on_last;
        self.set_mode(&ret, st);
        if eol {
            st.input.set_cursor(le);
        }
    }

    /// 이 묶음이 지금 할 일이 없는 자동완성 동작인가 (그러면 키를 원래대로 처리한다)
    fn compl_falls(&self, i: usize, st: &UiState) -> bool {
        matches!(self.reg.borrow().maps[i].binding.action(), Some(Action::Compl(c)) if !st.completion_applies(c))
    }

    /// 이 묶음의 조건(`when`)이 참인가 (조건이 없으면 참). 조건 함수는 지금 `porchr.state()`를 보고 참·거짓만 돌려준다: 안에서 쌓은 동작·알림은
    /// 버린다. 오류면 알리고 거짓 (그 키는 묶이지 않은 것처럼)
    fn when_ok(&self, i: usize, st: &mut UiState) -> bool {
        let Some(k) = self.reg.borrow().maps.get(i).and_then(|m| m.when.clone()) else { return true };
        let Ok(f) = self.lua.registry_value::<Function>(&k) else { return false };
        self.push_state(st);
        let mark = self.cmds.borrow().len();
        let res = f.call::<LuaValue>(());
        self.cmds.borrow_mut().truncate(mark);
        match res {
            Ok(v) => !matches!(v, LuaValue::Nil | LuaValue::Boolean(false)),
            Err(e) => {
                st.error(t!("plugin.error_when", error = e));
                false
            }
        }
    }

    fn run_binding(&mut self, i: usize, st: &mut UiState, count: Option<usize>) -> Vec<Effect> {
        // Lua를 부르기 전에 빌린 것을 놓는다 (Lua 안에서 keymap.set을 부를 수 있다)
        let (run, keys) = {
            let r = self.reg.borrow();
            let run = match &r.maps[i].binding {
                // 플러그인이 등록한 동작이 엔진 동작보다 먼저 (부품 동작을 덮는다)
                Binding::Action(n) => match r.actions.iter().rev().find(|a| &a.name == n) {
                    Some(a) => Run::LuaAction(a.func.clone(), a.count),
                    None => Action::from_name(n).map(Run::Action).unwrap_or_else(|| Run::Unknown(n.clone())),
                },
                Binding::Mode(m) => Run::Mode(m.clone()),
                Binding::Lua(k) => Run::Lua(self.lua.registry_value::<Function>(k).ok()),
            };
            (run, display_keys(&r.maps[i].keys).replace(' ', ""))
        };
        // 연산자 뒤: 이동·텍스트 객체·같은 연산자(dd)만 받는다. 다른 것은 연산자를 그만둔다
        if let Some(p) = self.op.take() {
            // 연산자 뒤의 `s`: 이름표로 뛴 자리까지 (flash.rs)
            if let Run::Action(Action::FlashJump) = run {
                if st.flash_jump_begin() {
                    self.flash_op = Some(p);
                }
                return vec![];
            }
            // 연산자 뒤 `f` `t`: flash 칠이 남은 같은 찾기면 글자를 묻지 않고 다음·앞까지 (`fb` 뒤 `df`)
            if let Run::Action(a) = run {
                if let Some(f) = a.find_kind().and_then(|(fwd, till)| st.flash_char_again(fwd, till)) {
                    return self.op_find(p, f, count, st);
                }
                if let Some((fwd, till)) = a.find_kind() {
                    st.flash_char_begin(fwd, till);
                }
            }
            if let Run::Action(Action::Motion(m @ (Motion::RepeatFind | Motion::RepeatFindBack))) = run {
                // 앞서 찾은 글자가 없으면 `f`처럼 글자를 묻는다 (`d;b`)
                if st.vim.last_find.is_none() {
                    st.flash_char_begin(true, false);
                    self.char_wait = Some(CharWait { action: Action::FindForward, keys: format!("{}{keys}", p.keys), count, op: Some(p), reverse: m == Motion::RepeatFindBack });
                    self.pending_since = Some(Instant::now());
                    return vec![];
                }
                st.flash_char_repeat();
                if let Some(Motion::Find(f)) = st.resolve_motion(m) {
                    st.flash_reversed_by(f, mul(p.count, count));
                }
            }
            // `y;` `y,`는 칠을 바로 끈다 (flash `autohide`: y 연산자 뒤 찾기)
            let yank_find = p.op == Operator::Yank && matches!(run, Run::Action(Action::Motion(Motion::RepeatFind | Motion::RepeatFindBack)));
            // 연산자 뒤의 `f` `t`·마크로 가기: 글자를 기다린다 (`dfx`, `d'a`)
            if let Run::Action(a) = run {
                if a.find_kind().is_some() || matches!(a, Action::MarkJump | Action::MarkJumpLine) {
                    self.char_wait = Some(CharWait { action: a, keys: format!("{}{keys}", p.keys), count, op: Some(p), reverse: false });
                    self.pending_since = Some(Instant::now());
                    return vec![];
                }
            }
            // g?? (rot13 줄): `?`는 찾기 키라 같은 연산자 두 번으로 친다
            if let Run::Action(Action::SearchBackward) = run {
                if p.op == Operator::Rot13 {
                    let effects: Vec<Effect> = st.operate(p.op, OpTarget::Lines, mul(p.count, count)).into_iter().collect();
                    self.after_edit(st, false);
                    return effects;
                }
            }
            // 연산자 뒤 `/` `?`: 찾기 줄을 열고 Enter에 찾은 곳까지 (`d/글<CR>`)
            if let Run::Action(a @ (Action::SearchForward | Action::SearchBackward)) = run {
                st.search_open_op(a == Action::SearchBackward, p.op, mul(p.count, count));
                return vec![];
            }
            if let Run::Action(a @ (Action::OpForceChar | Action::OpForceLine)) = run {
                self.op = Some(PendingOp { force: Some(a == Action::OpForceLine), block: false, keys: format!("{}{keys}", p.keys), ..p });
                return vec![];
            }
            if let Run::Action(Action::OpForceBlock) = run {
                self.op = Some(PendingOp { force: None, block: true, keys: format!("{}{keys}", p.keys), ..p });
                return vec![];
            }
            let target = match run {
                Run::Action(Action::Motion(m)) if p.block => Some(OpTarget::Block(m)),
                Run::Action(Action::Motion(m)) if p.force.is_some() => Some(OpTarget::Forced(m, p.force == Some(true))),
                Run::Action(Action::Motion(m)) => Some(OpTarget::Motion(m)),
                Run::Action(Action::SearchNext) => Some(OpTarget::Motion(Motion::SearchNext)),
                Run::Action(Action::SearchPrev) => Some(OpTarget::Motion(Motion::SearchPrev)),
                Run::Action(Action::TextObj(o)) => Some(OpTarget::TextObj(o)),
                Run::Action(Action::Op(o)) if o == p.op => Some(OpTarget::Lines),
                _ => None,
            };
            let Some(target) = target else { return vec![] };
            let effects: Vec<Effect> = st.operate(p.op, target, mul(p.count, count)).into_iter().collect();
            if yank_find {
                st.flash_hide();
            }
            self.after_edit(st, false);
            return effects;
        }
        self.binding_keys = keys;
        let effects = match run {
            Run::Action(a) => self.act(a, st, count),
            Run::Mode(m) => {
                self.set_mode(&m, st);
                vec![]
            }
            Run::Lua(Some(f)) => {
                self.call_count = count;
                self.push_state(st);
                self.call_count = None;
                let mark = self.cmds.borrow().len();
                match f.call::<LuaValue>(()) {
                    // 창 키맵의 함수가 false: 이 키를 받지 않았다 (panel_key가 다음 차례로 넘긴다)
                    Ok(LuaValue::Boolean(false)) => self.declined = true,
                    Ok(_) => {}
                    Err(e) => {
                        st.error(t!("plugin.error", error = e));
                        self.drop_claims_since(mark);
                    }
                }
                self.drain(st)
            }
            Run::Lua(None) => vec![],
            Run::LuaAction(k, takes_count) => {
                let (res, effects) = self.call_lua_action(&k, if takes_count { count } else { None }, LuaValue::Nil, st);
                if let Err(e) = res {
                    st.error(t!("plugin.error", error = e));
                }
                effects
            }
            // 화면 플러그인이 등록하는 동작 이름 (트리·목록 창): 그 플러그인이 없으면 모르는 동작이 아니라 그렇다고 알린다
            Run::Unknown(n) if screen_plugin_action(&n) => {
                st.component_missing(&n);
                vec![]
            }
            Run::Unknown(n) => {
                st.error(t!("plugin.unknown_action_pressed", name = n, keys = self.binding_keys));
                vec![]
            }
        };
        self.binding_keys.clear();
        effects
    }

    /// 동작 하나. `input.open`은 입력창을 열고 글을 받는 첫 모드(`input = true`)로 바꾼다.
    /// `keymap.window`는 지금 창 전용 키맵을 도움말 창으로 띄운다 (숨긴 것은 빼고)
    fn act(&mut self, a: Action, st: &mut UiState, count: Option<usize>) -> Vec<Effect> {
        // 플러그인이 같은 이름으로 등록한 동작이 먼저 (부품 동작을 덮는다). 묶이지 않은 키의 내장 키맵도 여기로 와서
        // 화면 플러그인의 트리를 부른다 (내장 키맵도 동작 이름을 누를 때 푼다: 옮긴 부품의 키가 그대로 간다)
        if let Some(effects) = self.registered(a.name(), st, count) {
            self.binding_keys.clear();
            return effects;
        }
        let keys = std::mem::take(&mut self.binding_keys);
        if a == Action::NormalOnce {
            self.normal_once(st);
            return vec![];
        }
        // 글자 하나를 더 받는 동작 (마크): 다음 키를 기다린다. 마크로 가기는 기다리면 마크 목록. 마크는 대화 창만 되지만
        // 입력창에서도 글자를 먹는다 (vim처럼 `ma`의 a가 INSERT로 가지 않게)
        if a.takes_char() {
            if st.focus == WinName::INPUT || st.focus == st.body_win {
                // flash: 칠이 남은 같은 찾기면 글자를 묻지 않고 다음·앞으로, 아니면 기다리는 동안 흐리게 (flash.rs)
                if let Some((fwd, till)) = a.find_kind() {
                    if let Some(f) = st.flash_char_again(fwd, till) {
                        st.flash_reversed_by(f, count);
                        st.flash_count(f, count);
                        return self.act(Action::Motion(Motion::Find(f)), st, count);
                    }
                    st.flash_char_begin(fwd, till);
                }
                let keys = if keys.is_empty() { a.name().to_string() } else { keys };
                self.char_wait = Some(CharWait { action: a, keys, count, op: None, reverse: false });
                self.pending_since = Some(Instant::now());
            }
            return vec![];
        }
        // `s`: 이름표 뛰기를 시작한다 (입력창·대화 창·canvas window. 숫자는 쓰지 않는다)
        if a == Action::FlashJump {
            // 앞서 연산자 뒤에서 시작했다 그만둔 `s`의 연산자는 버린다
            self.flash_op = None;
            if st.focus == WinName::INPUT || st.focus == st.body_win {
                st.flash_jump_begin();
            }
            return vec![];
        }
        if let Action::Motion(m @ (Motion::RepeatFind | Motion::RepeatFindBack)) = a {
            // 앞서 찾은 글자가 없으면 `f`처럼 글자를 묻는다 (flash: `,`면 받은 글자로 뒤로)
            if st.vim.last_find.is_none() && (st.focus == WinName::INPUT || st.focus == st.body_win) {
                st.flash_char_begin(true, false);
                let keys = if keys.is_empty() { a.name().to_string() } else { keys };
                self.char_wait = Some(CharWait { action: Action::FindForward, keys, count, op: None, reverse: m == Motion::RepeatFindBack });
                self.pending_since = Some(Instant::now());
                return vec![];
            }
            st.flash_char_repeat();
            if let Some(Motion::Find(f)) = st.resolve_motion(m) {
                st.flash_reversed_by(f, count);
                // 갈 이동은 돌아 찾기를 켠 뒤의 것
                st.flash_count(crate::edit::Find { wrap: st.flash_wrap(), ..f }, count);
            }
        }
        // 연산자를 쓸 수 있는 곳: 입력창, 대화 창의 복사(y. 본문은 읽기 전용)
        let op_here = |op: Operator| st.focus == WinName::INPUT || (st.focus == st.body_win && op == Operator::Yank);
        if let Action::Op(op) = a {
            // 연산자: visual이면 고른 범위에 바로(아래 handle_n), 아니면 이동을 기다린다
            if st.visual().is_none() {
                if op_here(op) {
                    let keys = if keys.is_empty() { op.name().trim_start_matches("op.")[..1].to_string() } else { keys };
                    self.op = Some(PendingOp { op, count, keys, force: None, block: false });
                }
                return vec![];
            }
        }
        // 대화 창 visual의 d·c는 아무것도 하지 않고 고르기도 그대로 둔다
        let visual_op = matches!(a, Action::Op(op) if op_here(op)) && st.visual().is_some();
        let effects: Vec<Effect> = st.handle_n(a, count).into_iter().collect();
        if a == Action::InputOpen {
            self.enter_insert(st);
        }
        if a.is_edit() {
            self.after_edit(st, visual_op || (st.visual().is_none() && self.current_mode().is_some_and(|m| m.visual.is_some())));
        }
        self.sync_visual_mode(st);
        effects
    }

    /// 고르기 종류가 모드와 다르면 모드를 맞춘다 (`vip`는 줄 단위가 된다, `gv`는 고르기를 다시 시작한다)
    fn sync_visual_mode(&mut self, st: &mut UiState) {
        let Some(cur) = self.current_mode() else { return };
        let want = st.visual();
        if cur.visual == want || cur.input {
            return;
        }
        let target = match want {
            Some(k) => self.reg.borrow().modes.iter().find(|m| m.visual == Some(k)).map(|m| m.name.clone()),
            None => None,
        };
        if let Some(t) = target {
            self.set_mode(&t, st);
        }
    }

    /// 연산자 + 글자 찾기 (`dfx`, flash 칠이 남았을 때의 `df`). `y`면 칠을 바로 끈다 (flash `autohide`)
    fn op_find(&mut self, p: PendingOp, f: crate::edit::Find, count: Option<usize>, st: &mut UiState) -> Vec<Effect> {
        st.flash_reversed_by(f, mul(p.count, count));
        let m = Motion::Find(f);
        // 연산자 뒤 Ctrl+v도 (`d<C-v>fd`)
        let target = if p.block { OpTarget::Block(m) } else { OpTarget::Motion(m) };
        let effects: Vec<Effect> = st.operate(p.op, target, mul(p.count, count)).into_iter().collect();
        if p.op == Operator::Yank {
            st.flash_hide();
        }
        self.after_edit(st, false);
        effects
    }

    /// `s`(flash.jump)가 받은 키: 글자는 찾는 글·이름표, Enter는 다음 맞는 곳, BS는 한 글자 지우기, 그 밖은 그만두기.
    /// 뛰면 연산자 뒤면 그 자리 글자까지 연산자를(flash: 연산자 뒤는 그 글자도), 아니면 커서를 그리로 (뛰기 목록에)
    fn flash_jump_key(&mut self, tok: &str, raw: &str, key: &KeyEvent, st: &mut UiState) -> Vec<Effect> {
        use crate::flash::{JumpKey, Step};
        let one = |s: &str| {
            let mut it = s.chars();
            match (it.next(), it.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            }
        };
        let plain = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let k = match key.code {
            KeyCode::Enter if plain => JumpKey::Enter,
            KeyCode::Backspace if plain => JumpKey::Backspace,
            KeyCode::Char(' ') if plain => JumpKey::Char(' ', None),
            KeyCode::Char(_) if plain => match one(raw) {
                Some(c) => JumpKey::Char(c, one(tok).filter(|t| *t != c)),
                None => JumpKey::Esc,
            },
            _ => JumpKey::Esc,
        };
        match st.flash_jump_key(k) {
            Step::More => vec![],
            Step::Exit => {
                self.flash_op = None;
                // Esc로 그만두면 visual도 끝난다 (flash는 그만둘 때 Esc를 다시 넣는다): 그 Esc를 지금 모드의 키로 한 번 더
                if key.code == KeyCode::Esc && st.visual().is_some() {
                    return self.on_key_regular(key, st);
                }
                vec![]
            }
            Step::Jump(pos) => {
                if let Some(p) = self.flash_op.take() {
                    let effects: Vec<Effect> = st.operate(p.op, OpTarget::Forced(Motion::Pos(pos), false), p.count).into_iter().collect();
                    self.after_edit(st, false);
                    return effects;
                }
                st.flash_goto(pos);
                vec![]
            }
        }
    }

    /// 기다리던 글자가 왔다. `tok`은 한글 자판을 영문 자리로 바꾼 키(마크), `raw`는 받은 그대로(찾기·바꾸기·넣기)
    fn char_arrived(&mut self, w: CharWait, tok: &str, raw: &str, key: &KeyEvent, st: &mut UiState) -> Vec<Effect> {
        let one = |s: &str| {
            let mut it = s.chars();
            match (it.next(), it.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            }
        };
        // 글자로 받는 키: 글자, Enter(줄바꿈), Tab, Space
        let ch = match key.code {
            KeyCode::Enter if key.modifiers.is_empty() => Some('\n'),
            KeyCode::Tab if key.modifiers.is_empty() => Some('\t'),
            KeyCode::Char(' ') if key.modifiers.is_empty() => Some(' '),
            _ => one(raw),
        };
        let Some(c) = ch else {
            // Ctrl+C로 그만둔 찾기는 흐리게 칠한 것도 끈다 (Esc는 키가 끝날 때 끈다). 화살표·BS 등은 flash처럼 칠이 남는다
            if w.action.find_kind().is_some() && key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                st.flash_hide();
            }
            return vec![];
        };
        // 연산자 뒤 마크로 가기 (`d'a` `` y`a ``): 그 자리까지
        if let (Some(p), Action::MarkJump | Action::MarkJumpLine) = (&w.op, w.action) {
            let c = one(tok).unwrap_or(c);
            let Some(m) = st.mark_motion(w.action, c) else { return vec![] };
            let effects: Vec<Effect> = st.operate(p.op, OpTarget::Motion(m), mul(p.count, w.count)).into_iter().collect();
            self.after_edit(st, false);
            return effects;
        }
        if let Some((forward, till)) = w.action.find_kind() {
            let mut m = st.find_motion(c, forward, till);
            if let Motion::Find(f) = m {
                st.flash_char_found(f);
                if w.reverse {
                    let back = crate::edit::Find { forward: !f.forward, skip: true, ..f };
                    if w.op.is_none() {
                        st.flash_reversed_by(back, w.count);
                    }
                    m = Motion::Find(back);
                }
            }
            if let (Some(p), Motion::Find(f)) = (w.op, m) {
                return self.op_find(p, f, w.count, st);
            }
            return self.act(Action::Motion(m), st, w.count);
        }
        match w.action {
            Action::ReplaceChar => {
                let visual = st.input.visual().is_some();
                st.replace_char(c, w.count);
                self.after_edit(st, visual);
                vec![]
            }
            Action::InsertLiteral => {
                st.insert_literal(c);
                vec![]
            }
            Action::InsertRegister => {
                st.insert_register(c);
                vec![]
            }
            a => {
                if let Some(c) = one(tok) {
                    st.mark_char(a, c);
                }
                vec![]
            }
        }
    }

    /// Lua가 쌓아 둔 일을 한다
    fn drain(&mut self, st: &mut UiState) -> Vec<Effect> {
        if self.reg.borrow().changed {
            self.sync_keys(st);
        }
        let cmds: Vec<Cmd> = self.cmds.borrow_mut().drain(..).collect();
        let mut effects = vec![];
        // 답을 기다리는 답 창의 포커스는 이벤트·타이머·작업 콜백이 부른 일로는 빼앗지 않는다 (사용자가 누른 키·마우스는 된다)
        let answering = !self.in_key && st.focus == WinName::PERMISSION && st.usable(WinName::PERMISSION) == WinName::PERMISSION;
        for c in cmds {
            match c {
                Cmd::Call { name, args, mut cb } => {
                    // 화면 플러그인 동작 (부를 때 등록한 것이 없었다): 그새 등록됐으면 그것을, 아니면 알리기만 (키·버튼과 같은 글), 콜백은 ok = false
                    // (다른 플러그인의 동작을 부른 플러그인이 Lua 오류로 멈추지 않게)
                    if screen_plugin_action(&name) && Action::from_name(&name).is_none() {
                        let found = self.reg.borrow().actions.iter().rev().find(|a| a.name == name).map(|a| a.func.clone());
                        match found {
                            Some(k) => {
                                let a = args.as_ref().and_then(|v| self.to_lua(v).ok()).unwrap_or(LuaValue::Nil);
                                let (res, more) = self.call_lua_action(&k, None, a, st);
                                effects.extend(more);
                                match (res, cb) {
                                    (Ok(v), Some(id)) => effects.push(Effect::PluginCallback { id, ok: true, value: Some(v) }),
                                    (Err(e), Some(id)) => effects.push(Effect::PluginCallback { id, ok: false, value: Some(json!(e.to_string())) }),
                                    (Err(e), None) => st.error(t!("plugin.error", error = e)),
                                    (Ok(_), None) => {}
                                }
                            }
                            None => {
                                st.component_missing(&name);
                                effects.extend(cb.map(|id| Effect::PluginCallback { id, ok: false, value: Some(json!(t!("state.component_missing", name = name).into_owned())) }));
                            }
                        }
                        continue;
                    }
                    // 이 동작이 확인 창을 띄웠나 (떠 있던 다른 확인 창에 콜백을 붙이지 않게: 번호를 맞댄다)
                    let before = st.confirm.as_ref().map(|c| c.id);
                    match self.call_engine(&name, args.clone(), st, &mut cb) {
                        Ok(e) => {
                            effects.extend(e);
                            // 지우기 확인 창을 띄웠으면 콜백은 답한 뒤 (ok = 지우기로 했다, 세션 지우기의 값 = "all" | "main_only").
                            // 코어에 가는 동작은 콜백을 일에 실어 코어의 답과 함께 부른다 (`call_engine`이 가져갔다)
                            // 확인 창을 띄우지 못했으면 한 일이 없다: ok = false
                            let confirms = name == "session.delete" && args.is_some();
                            let opened = st.confirm.as_mut().filter(|c| confirms && Some(c.id) != before);
                            match opened {
                                Some(c) if cb.is_some() => c.cb = cb,
                                Some(_) => {}
                                None if confirms => effects.extend(cb.map(|id| Effect::PluginCallback { id, ok: false, value: None })),
                                None => effects.extend(cb.map(|id| Effect::PluginCallback { id, ok: true, value: None })),
                            }
                        }
                        Err(m) => match cb {
                            Some(id) => effects.push(Effect::PluginCallback { id, ok: false, value: Some(json!(m)) }),
                            None => st.error(m),
                        },
                    }
                }
                Cmd::Fetch { name, args, cb } => effects.push(Effect::Fetch { name, args, id: cb }),
                Cmd::Mode(m) => self.set_mode(&m, st),
                Cmd::Notify(level, m) => st.notify_at(level, m),
                Cmd::Focus(w) => {
                    // 답을 기다리는 답 창의 포커스는 이벤트·창 열기로는 빼앗지 않는다 (플러그인 창이 답 창 앞에서 키를 받지 않게).
                    // 사용자가 누른 키의 함수가 옮기는 것은 된다. 내장 창이 지금 없으면 대화 창으로 (`porchr.win.focus("input")`)
                    let answering = st.focus == WinName::PERMISSION && st.usable(WinName::PERMISSION) == WinName::PERMISSION;
                    let w = if w.is_builtin() || w == WinName::PERMISSION { st.usable(w) } else { w };
                    let w = if w.is_builtin() && !w.focusable() { st.focus } else { w };
                    if st.usable(w) == w && (!answering || self.in_key) {
                        st.set_focus(w);
                        // modal·글 받는 줄 창으로 들어가면 그 밖에서 기다리던 것은 버린다 (키 없이 닫혀도 남지 않게)
                        if self.panels.borrow().win(w).is_some_and(|x| x.cfg.modal || x.prompt.is_some()) {
                            self.op = None;
                            self.panel_keys.clear();
                            self.clear_pending(st);
                        }
                    }
                }
                Cmd::WinGone(w) => st.window_gone(w),
                Cmd::Theme(name) => {
                    st.set_theme(&name);
                }
                Cmd::Goto(seq, Some(sid)) if sid != st.session_id => effects.extend(st.transcript_goto_other(&sid, seq)),
                Cmd::Goto(seq, _) => st.transcript_goto(seq),
                Cmd::Peek(seq) => st.transcript_peek(seq),
                Cmd::Register(text) => effects.extend(st.yanked(Some(crate::edit::Register::chars(text)))),
                Cmd::DesktopNotify(title, body) => effects.push(Effect::DesktopNotify { title, body }),
                Cmd::Reload => effects.push(Effect::ReloadPlugins),
                // 답: 맨 앞 요청이고 그 답이 있을 때만 코어에 (받을 수 있나는 부를 때 이미 봤다)
                Cmd::Ask(id, answer) => match crate::ask_api::effect(st, &id, answer) {
                    Ok(e) => effects.push(e),
                    Err(m) => st.warn(m),
                },
                Cmd::Claim(id) => st.ask_gate.borrow_mut().claimed = Some(id),
                Cmd::ConfirmClaim(id) => st.confirm_gate.borrow_mut().claimed = Some(id),
                Cmd::SetupClaim(id) => st.setup_gate.borrow_mut().claimed = Some(id),
                // 처음 실행 창의 답: 지금 창이고 그 창이 보인 답일 때만 (받을 수 있나는 부를 때 이미 봤다)
                Cmd::SetupAnswer(id, choice) => effects.extend(st.setup_answered(id, &choice)),
                Cmd::SetupClose(id) => {
                    if st.setup.open && st.setup.id == id {
                        st.setup.close();
                        // 켤 때의 조작 고르기 쪽이면 권한 모드 쪽을 잇는다
                        effects.extend(st.setup_chain());
                    }
                }
                Cmd::NotifyClaim(id) => {
                    st.notify_gate.borrow_mut().claimed.insert(id);
                }
                Cmd::PickClaim(Pick::Completion, rev, w) => st.pick_gate.borrow_mut().completion.claim(rev, w),
                Cmd::PickClaim(Pick::Cmdline, rev, w) => st.pick_gate.borrow_mut().cmdline.claim(rev, w),
                // 확인 창의 답: 지금 확인 창일 때만 (받을 수 있나는 부를 때 이미 봤다)
                Cmd::ConfirmAnswer(id, o) => match st.confirm.as_ref().map(|c| c.id) {
                    Some(now) if now == id => effects.extend(st.confirm_answer(o)),
                    _ => st.warn(t!("confirm.closed")),
                },
                Cmd::InputShown(shown) => {
                    st.input_shown = shown;
                    // 숨기면 포커스는 그 앞에 있던 창으로 (보일 때는 포커스를 옮기지 않는다: Lua 창 숨김 풀기와 같다)
                    if !shown && st.focus == WinName::INPUT {
                        st.window_gone(WinName::INPUT);
                    }
                }
            }
        }
        if answering && st.focus != WinName::PERMISSION && st.usable(WinName::PERMISSION) == WinName::PERMISSION {
            st.set_focus(WinName::PERMISSION);
        }
        // 바뀌거나 닫힌 확인 창을 연 동작의 콜백: 하지 않았다
        effects.extend(std::mem::take(&mut st.confirm_dropped).into_iter().map(|id| Effect::PluginCallback { id, ok: false, value: None }));
        effects
    }

    /// 턴을 여는 블록의 seq와 마지막 seq (`porchr.transcript.turn_of`): 블록이 바뀌었을 때만 다시 센다
    fn refresh_turns(&self, st: &UiState) {
        let key = (st.transcript.items.len(), st.transcript.last_seq);
        if *self.pushed_turns.borrow() != Some(key) {
            let starts: Vec<u64> = st.transcript.turn_starts().into_iter().filter_map(|i| st.transcript.seqs.get(i).copied()).collect();
            self.reg.borrow_mut().turns = (starts, st.transcript.last_seq);
            *self.pushed_turns.borrow_mut() = Some(key);
        }
    }

    /// `porchr.state()`(와 에이전트 줄 함수의 인자)가 돌려줄 표를 넣어 둔다. JSON null은 Lua nil이 된다.
    /// 이 표는 UI API라 Lua식 snake_case다 (코어 이벤트는 통신 모양 그대로 camelCase)
    /// which-key 창·자동완성 메뉴·찾기 줄의 사본. 자동완성·찾기 줄은 지문이 바뀌면 rev를 올린다
    fn push_pickers(&self, st: &UiState, p: &Table) {
        let mut pushed = self.pushed_pickers.borrow_mut();
        let mut put = |i: usize, field: &str, v: serde_json::Value, fp: u64, rev: u64| {
            if pushed[i] != Some((fp, rev)) {
                if let Ok(t) = self.to_lua(&v) {
                    let _ = p.set(field, t);
                    pushed[i] = Some((fp, rev));
                }
            }
        };
        let w = crate::pickers_api::pending(st);
        let fp = crate::pickers_api::fingerprint(&w);
        put(0, "_pending", w, fp, 0);
        let mut g = self.pick_gate.borrow_mut();
        let c = crate::pickers_api::completion(st);
        let fp = crate::pickers_api::fingerprint(&c);
        g.completion.note(fp);
        put(1, "_completion", crate::pickers_api::with_rev(c, g.completion.rev), fp, g.completion.rev);
        let c = crate::pickers_api::cmdline(st);
        let fp = crate::pickers_api::fingerprint(&c);
        g.cmdline.note(fp);
        put(2, "_cmdline", crate::pickers_api::with_rev(c, g.cmdline.rev), fp, g.cmdline.rev);
    }

    fn push_state(&self, st: &UiState) {
        let s = &st.transcript.status;
        let mut snap = json!({
            "mode": self.mode,
            "mode_label": st.mode_label,
            // 누르는 중인 키 (vim showcmd: `d2`, 없으면 nil)
            "showcmd": st.showcmd,
            // 이 seq까지의 이벤트는 세션을 열 때 다시 받는 지난 이벤트다 (`porchr.on`이 받은 이벤트의 seq와 맞댄다)
            "replay_seq": st.replay_seq,
            "focus": st.focus.name(),
            // welcome 상태(세션이 없는 탭)면 nil
            "session_id": (!st.welcome()).then_some(st.session_id.as_str()),
            "session_state": s.state.map(|x| x.name()),
            "in_turn": st.in_turn(),
            "model": s.model,
            "login": s.login,
            "permission_mode": s.permission_mode.clone().or_else(|| crate::status_api::requested_mode(st, st.sessions.get(&st.session_id))),
            "agent_version": s.agent_version,
            "rate_limit": s.rate_limit.as_ref().map(|u| json!({"five_hour": u.five_hour, "seven_day": u.seven_day})),
            "context": s.context_ratio(),
            "mcp_pending": s.mcp_pending(),
            "pending": st.transcript.pending.len(),
            // 답을 기다리는 다른 세션 수, 세션 이름, 곁 창
            "waiting_others": st.sessions.waiting_others(&st.session_id).len(),
            "session_title": st.sessions.get(&st.session_id).and_then(|i| i.title.clone()),
            // 맨 앞에 기다리는 것: "permission", "plan"(계획 승인), "question". 없으면 nil
            "ask_kind": st.transcript.pending.first().map(|a| match a {
                crate::model::Ask::Permission(_) if a.is_plan() => "plan",
                crate::model::Ask::Permission(_) => "permission",
                crate::model::Ask::Question(_) => "question",
            }),
            "input": st.input.text(),
            // 입력창을 켜 두었나, 지금 보이나 (답 창이 뜨면 숨는다)
            "input_shown": st.input_shown,
            "input_visible": st.input_visible(),
            // 턴이 몇 초째인가, 지금 도는 도구의 제목 (턴이 아니면 nil)
            "turn_seconds": st.turn_seconds(),
            "running_tool": st.running_tool(),
            "connected": st.connected,
            // 지금 테마 이름, 아이콘 세트
            "theme": Some(crate::theme::current().name.clone()).filter(|n| !n.is_empty()),
            "icons": crate::icons::name(),
            // 숫자 접두 (vim의 v:count). Lua 함수를 부를 때만 있고, 없으면 nil
            "count": self.call_count,
            // 입력창 visual 고르기: "char" | "line" (아니면 nil), 기다리는 연산자: "op.delete" 등 (아니면 nil)
            "visual": st.visual().map(|k| match k {
                VisualKind::Char => "char",
                VisualKind::Line => "line",
                VisualKind::Block => "block",
            }),
            "operator": self.op.as_ref().map(|o| o.op.name()),
            // 마지막으로 찾은 것 (칠하기를 끄면 nil): 보이는 글(`*`이면 \<낱말\>), 뒤로 찾았나, 몇 번째·모두 몇 개 (마지막 찾기 결과)
            "search": st.last_search.as_ref().filter(|_| st.hl_on).map(|l| json!({
                "pattern": l.pattern.display(),
                "backward": l.backward,
                "index": st.found.map(|f| f.index),
                "total": st.found.map(|f| f.total),
                // 끝에서 돌아 찾았나 (nvim `W`)
                "wrapped": st.found.map(|f| f.wrapped),
            })),
            "cmdline": st.cmdline.is_some(),
            // 자동완성 메뉴: {kind = "slash"|"word"|"file", selected(1부터, 고른 줄이 없으면 nil), total, item}. 닫혀 있으면 nil
            "completion": st.completion_state(),
            // 입력창의 흐린 글: {kind = "hint"|"word"|"suggestion", text}, 없으면 nil
            "ghost": st.ghost_state(),
            "compat": st.compat.as_ref().map(|c| c.message.clone()),
            // 깐 porchr와 도는 코어의 버전이 다르면 {installed, running}, 같으면 nil
            "core_gap": st.core_gap.as_ref().map(|g| serde_json::json!({ "installed": g.installed, "running": g.running })),
        });
        // 다음 메시지가 쓸 effort (모르거나 보내지 않으면 nil), 도는 백그라운드 작업. 위 json!이 매크로 한도에 닿아 따로 넣는다
        snap["effort"] = json!(s.effort.as_ref().and_then(|e| e.level.clone()));
        // 띄운 폴더 (`--cwd`, 트리의 처음 범위, 플러그인 API 3), 레지스터를 시스템 클립보드에도 넣나 (`porchr.opt.clipboard`에 unnamedplus)
        snap["launch_cwd"] = json!(st.launch_cwd);
        // 지금 탭 (차례 번호, 1부터)과 그 탭 번호 (닫거나 옮겨도 바뀌지 않는다: 탭마다 상태를 둘 때), 지금 window 이름 (포커스가
        // 입력창·트리에 있어도: 마지막으로 있던 대화 창·canvas window, porchr#46)
        snap["tab"] = json!(st.tab_index());
        snap["tab_id"] = json!(st.tab.id);
        snap["window"] = json!(st.tab.name_of(st.cur_win()).map(|n| n.name()));
        // 지금 세션의 폴더 (세션 목록이 아직 그 세션을 받지 않았어도: 폴더 고르기·이어받기 창의 "지금 폴더")
        snap["cwd"] = json!(st.cwd);
        // 입력창 커서의 글 줄(0부터)·글 줄 수, 앞·뒤 보낸 글을 불러오는 중이면 `{ index, count }` (porchr#26: normal 조작의 첫 줄 ↑·마지막 줄 ↓)
        let (line, lines) = st.input_line();
        snap["input_line"] = json!(line);
        snap["input_lines"] = json!(lines);
        snap["history"] = st.history_json();
        // 마지막으로 그린 화면 크기 (화면 기준 떠 있는 창의 자리를 셀 때)
        snap["screen"] = json!({ "width": st.wins.screen.width, "height": st.wins.screen.height });
        // 엔진의 최소판 답 고르기가 답 창 키를 받는 중 (답 창 플러그인 창 위에 떴다): 그동안 플러그인 창 키는 그 최소판에 넘긴다
        snap["ask_minimal"] = json!(st.ask_minimal_keys());
        snap["clipboard"] = json!(st.clipboard);
        // 코어의 세션 폴더 자리 (세션 정보 창의 "세션 폴더" 줄, 모르면 nil), 코어가 usage.get을 모른다 (옛 코어: 구독 사용량 창은 이 세션 값만)
        snap["sessions_dir"] = json!(st.sessions_dir.as_ref().map(|d| d.display().to_string()));
        snap["usage_unsupported"] = json!(st.usage.unsupported);
        // 알림 설정 (`[ui] notify`·`notify_scope`와 종류마다 켜고 끄기): 답 대기·턴 끝 알림을 내는 화면 플러그인이 따른다
        let n = &st.notifier;
        snap["notify"] = json!({
            "method": n.method_name(),
            "scope": n.scope_name(),
            "wait": n.wait,
            "turn_end": n.turn_end,
            "message_turn_end": n.message_turn_end,
            "flow_turn_end": n.flow_turn_end,
        });
        snap["background_tasks"] = s
            .background_tasks
            .iter()
            .map(|t| {
                json!({
                    "task_id": t.task_id,
                    "task_type": t.task_type,
                    "subagent_type": t.subagent_type,
                    "description": t.description,
                    "tool_uses": t.progress.as_ref().and_then(|p| p.tool_uses),
                    "total_tokens": t.progress.as_ref().and_then(|p| p.total_tokens),
                })
            })
            .collect();
        // porchr.sessions(): 세션 목록 (읽기만, 만든 순서). 플러그인 API 3에서도 같은 이름
        if let Ok(p) = self.lua.globals().get::<Table>("porchr") {
            if let Ok(v) = self.to_lua(&snap) {
                let _ = p.set("_state", v);
            }
            // porchr.status()·porchr.usage(): 지금 세션의 상태 묶음, 에이전트마다 구독 사용량 (status_api.rs)
            if let Ok(v) = self.to_lua(&crate::status_api::status(st)) {
                let _ = p.set("_status", v);
            }
            if let Ok(v) = self.to_lua(&crate::status_api::usage(st)) {
                let _ = p.set("_usage", v);
            }
            // porchr.agents(): 에이전트 CLI 상태 (agents.rs). 바뀌었을 때만
            if !self.pushed_agents.borrow().as_ref().is_some_and(|s| st.agents.is_shown(s)) {
                if let Ok(v) = self.to_lua(&crate::agents::agents_json(&st.agents)) {
                    let _ = p.set("_agents", v);
                    *self.pushed_agents.borrow_mut() = Some(st.agents.shown());
                }
            }
            // porchr.pinned(): 설정 파일 [[pinned]] (status_api.rs)
            if let Ok(v) = self.to_lua(&crate::status_api::pinned(st)) {
                let _ = p.set("_pinned", v);
            }
            // porchr.asks(): 기다리는 요청 (ask_api.rs). 요청 목록·흐름 문의 보고 파일 글이 바뀌었을 때만 다시 만든다
            let fp = crate::ask_api::fingerprint(st);
            if *self.pushed_asks.borrow() != Some(fp) {
                if let Ok(v) = self.to_lua(&crate::ask_api::asks(st)) {
                    let _ = p.set("_asks", v);
                    *self.pushed_asks.borrow_mut() = Some(fp);
                }
            }
            self.ask_gate.borrow_mut().settle = st.ask_settle;
            self.confirm_gate.borrow_mut().settle = st.ask_settle;
            self.setup_gate.borrow_mut().settle = st.ask_settle;
            // porchr.setup.get(): 지금 처음 실행 창 (setup_api.rs). 창이 바뀌었을 때만 다시 만든다
            let fp = crate::setup_api::fingerprint(&st.setup);
            if *self.pushed_setup.borrow() != Some(fp) {
                if let Ok(v) = self.to_lua(&crate::setup_api::get(&st.setup)) {
                    let _ = p.set("_setup", v);
                    *self.pushed_setup.borrow_mut() = Some(fp);
                }
            }
            // porchr.notify.history(): 지난 알림 (notify_api.rs). 지난 알림이 바뀌었을 때만 다시 만든다 (나이는 부를 때)
            let fp = crate::notify_api::fingerprint(st);
            if *self.pushed_notify.borrow() != Some(fp) {
                if let Ok(v) = self.to_lua(&crate::notify_api::history(st)) {
                    let _ = p.set("_notify", v);
                    *self.pushed_notify.borrow_mut() = Some(fp);
                }
            }
            // porchr.confirm.get(): 지금 확인 창 (confirm_api.rs). 확인 창이 바뀌었을 때만 다시 만든다
            let fp = crate::confirm_api::fingerprint(st);
            if *self.pushed_confirm.borrow() != Some(fp) {
                if let Ok(v) = self.to_lua(&crate::confirm_api::get(st)) {
                    let _ = p.set("_confirm", v);
                    *self.pushed_confirm.borrow_mut() = Some(fp);
                }
            }
            // porchr.keys.pending()·porchr.completion()·porchr.cmdline() (pickers_api.rs): which-key 창, 자동완성 메뉴, 찾기 줄.
            // 자동완성 메뉴·찾기 줄은 보이는 것이 바뀌면 rev를 올린다 (맡기가 지금 것인가를 가린다)
            self.push_pickers(st, &p);
            // porchr.keymap.hints(): 지금 모드에서 지금 창에 묶인 키 안내 (바닥 안내 줄). 키를 묶은 플러그인이 없으면 nil (내장 키맵).
            // (모드, 포커스, 키맵)이 바뀌었을 때만 다시 만든다 (키·이벤트·타이머마다 Lua를 부를 때 쓰지 않는 글을 만들지 않게)
            let key = { let r = self.reg.borrow(); (self.mode.clone(), st.focus, r.maps.len(), r.modes.len(), r.generation) };
            if self.pushed_hints.borrow().as_ref() != Some(&key) {
                let hints = self.has_keys().then(|| self.hints(st.focus));
                if let Ok(v) = self.to_lua(&json!(hints)) {
                    let _ = p.set("_hints", v);
                    *self.pushed_hints.borrow_mut() = Some(key);
                }
            }
            // porchr.theme.list(): 쓸 수 있는 테마 (고르기 창 차례). 목록이 바뀌었을 때만 다시 만든다
            if !self.pushed_themes.borrow().as_ref().is_some_and(|t| std::sync::Arc::ptr_eq(t, &st.themes)) {
                let themes: Vec<serde_json::Value> = st
                    .themes
                    .entries
                    .iter()
                    .map(|e| json!({"name": e.theme.name, "background": e.theme.background, "desc": e.theme.desc(), "source": e.source.label()}))
                    .collect();
                if let Ok(v) = self.to_lua(&serde_json::Value::Array(themes)) {
                    let _ = p.set("_themes", v);
                    *self.pushed_themes.borrow_mut() = Some(st.themes.clone());
                }
            }
            // 세션 목록은 바뀌었을 때만 다시 만든다 (세션 500개면 키 하나마다 표 만 개가 들었다)
            let fp = sessions_fingerprint(st);
            if *self.pushed_sessions.borrow() != Some(fp) {
                let mut list: Vec<&porchr_proto::SessionInfo> = st.sessions.list.iter().collect();
                list.sort_by_key(|i| i.created_ts);
                let sessions: Vec<serde_json::Value> = list.into_iter().map(|i| session_json(i, st)).collect();
                if let Ok(v) = self.to_lua(&serde_json::Value::Array(sessions)) {
                    let _ = p.set("_sessions", v);
                    *self.pushed_sessions.borrow_mut() = Some(fp);
                }
            }
            // porchr.transcript.turn_of(seq)가 쓰는 턴을 여는 블록의 seq (블록이 바뀌었을 때만 다시)
            self.refresh_turns(st);
            // porchr.transcript.current_block(): 지금 블록 {seq, text, kind}, 없으면 nil
            let cur = st.current_block().map(|(seq, text, i)| json!({"seq": seq, "text": text, "kind": crate::model::Transcript::kind_name(&st.transcript.items[i])}));
            if let Ok(v) = self.to_lua(&cur.unwrap_or(serde_json::Value::Null)) {
                let _ = p.set("_current_block", v);
            }
            // porchr.flows(): 엔진이 아는 흐름 (lists_api.rs). 바뀌었을 때만 다시 만든다
            let fp = crate::lists_api::flows_fingerprint(st);
            if *self.pushed_flows.borrow() != Some(fp) {
                if let Ok(v) = self.to_lua(&crate::lists_api::flows(st)) {
                    let _ = p.set("_flows", v);
                    *self.pushed_flows.borrow_mut() = Some(fp);
                }
            }
            // porchr.tabs(): 탭·window 나눔·buffer 목록 (bufwin.rs). 바뀌었을 때만 다시 만든다
            let tabs = crate::bufwin::tabs_json(st);
            let fp = crate::status_api::fingerprint(&tabs);
            if *self.pushed_tabs.borrow() != Some(fp) {
                if let Ok(v) = self.to_lua(&tabs) {
                    let _ = p.set("_tabs", v);
                    *self.pushed_tabs.borrow_mut() = Some(fp);
                }
            }
            // porchr.commands(): 슬래시 명령 목록. 바뀌었을 때만 Lua 표를 다시 만든다 (88개쯤이고 설명이 길다)
            if self.pushed_commands.borrow().as_ref() != Some(&st.transcript.commands) {
                let cmds: Vec<serde_json::Value> = st
                    .transcript
                    .commands
                    .iter()
                    .map(|c| json!({"name": c.name, "description": c.description, "hint": c.hint(), "aliases": c.aliases(), "skill": c.is_skill()}))
                    .collect();
                if let Ok(v) = self.to_lua(&serde_json::Value::Array(cmds)) {
                    let _ = p.set("_commands", v);
                    *self.pushed_commands.borrow_mut() = Some(st.transcript.commands.clone());
                }
            }
            // porchr.models(): 에이전트 CLI가 알린 모델 (spec 창). 바뀌었을 때만
            if self.pushed_models.borrow().as_ref() != Some(&st.transcript.models) {
                if let Ok(v) = self.to_lua(&crate::status_api::models(st)) {
                    let _ = p.set("_models", v);
                    *self.pushed_models.borrow_mut() = Some(st.transcript.models.clone());
                }
            }
        }
    }

    fn to_lua(&self, v: &serde_json::Value) -> mlua::Result<LuaValue> {
        self.lua.to_value_with(v, SerializeOptions::new().serialize_none_to_null(false).serialize_unit_to_null(false))
    }

    /// 지금 세션의 코어 이벤트를 `porchr.on`으로 등록한 함수들에 넘긴다. 받은 모양 그대로 넘긴다 (모르는 종류도)
    pub fn on_event(&mut self, ev: &RawEvent, st: &mut UiState) -> Vec<Effect> {
        self.call_handlers(ev, st, false)
    }

    /// 다른 window가 보이는 세션의 코어 이벤트 (porchr#52): `{ shown = true }`로 등록한 함수들에만 넘긴다
    pub fn on_held_event(&mut self, ev: &RawEvent, st: &mut UiState) -> Vec<Effect> {
        self.call_handlers(ev, st, true)
    }

    fn call_handlers(&mut self, ev: &RawEvent, st: &mut UiState, held: bool) -> Vec<Effect> {
        let kind = ev.kind.as_str();
        let funcs: Vec<Function> = {
            let r = self.reg.borrow();
            r.handlers
                .iter()
                .filter(|(k, _, shown)| (k == kind || k == "*") && (*shown || !held))
                .filter_map(|(_, key, _)| self.lua.registry_value::<Function>(key).ok())
                .collect()
        };
        if funcs.is_empty() {
            return vec![];
        }
        self.push_state(st);
        let Ok(arg) = serde_json::to_value(ev).map_err(|_| ()).and_then(|v| self.to_lua(&v).map_err(|_| ())) else { return vec![] };
        for f in funcs {
            let mark = self.cmds.borrow().len();
            if let Err(e) = f.call::<()>(arg.clone()) {
                st.error(t!("plugin.error_event", kind = kind, error = e));
                self.drop_claims_since(mark);
            }
        }
        self.drain(st)
    }

    /// `porchr.on_ui`: 마지막으로 알린 뒤 모드나 포커스가 바뀌었으면 그 함수들을 부른다. 화면을 그리기 직전에 부른다
    /// (main.rs 루프 한 곳: 그사이 여러 번 바뀌어도 끝 모양 한 번. `$EDITOR`가 떠 있는 동안은 루프가 돌지 않아 부르지 않는다). 처음 부를 때는 지금 모양을 `from = nil`로 알린다.
    /// 구독한 때의 지난 이벤트를 다시 받는 동안(`replay_seq`까지)은 mode·focus를 알리지 않는다: 지난 권한 요청마다 답 창이 열렸다 닫히지 않게
    /// (세션 목록·보는 세션·창 크기·커서는 알린다)
    pub fn fire_ui(&mut self, st: &mut UiState, screen: ratatui::layout::Rect) -> Vec<Effect> {
        let mut effects = vec![];
        // 자동완성 설명 창을 보일 때가 됐나는 고리 처음에 한 번 (화면 플러그인에 알린 것과 그리는 것이 같게)
        if let Some(m) = st.completion.as_mut() {
            m.settle_docs(std::time::Instant::now());
        }
        // 엔진이 부를 부품 동작 (window.only → tree.close 등): 화면 플러그인이 등록한 것을 인자와 함께. 없으면 알린다 (조용한 것은 빼고)
        effects.extend(self.run_component_calls(st));
        // 고리 한 번: 배치 함수 → 배치를 풀어 Lua 창의 크기를 적는다 → on_ui → 그리기. 핸들러가 바꾼 것(모드·포커스·창 열기·
        // 줄 채우기)도 다시 풀어 알린다. 서로 바꾸며 끝없이 돌지 않게 네 번까지
        for _ in 0..4 {
            effects.extend(self.prepare_layout(st, screen));
            crate::view::measure_panels(st, screen);
            // 화면에 자리가 없는 Lua 창(배치에 없다, 숨었다)은 포커스를 갖지 않는다: 그 앞에 있던 창으로
            let f = st.focus;
            if !f.is_builtin() && st.usable(f) != f {
                st.window_gone(f);
            }
            match self.fire_ui_once(st, screen) {
                Some(e) => effects.extend(e),
                None => break,
            }
        }
        effects
    }

    /// 바뀐 것이 없으면 None
    fn fire_ui_once(&mut self, st: &mut UiState, screen: ratatui::layout::Rect) -> Option<Vec<Effect>> {
        // 턴을 마친 세션 (on_ui sessions의 ended): 받는 함수가 없어도 비운다 (쌓이지 않게)
        let ended = std::mem::take(&mut st.sessions.ended);
        // 새로 생긴 답 대기 (on_ui sessions의 waits): 이것도 받는 함수가 없어도 비운다
        let waits = std::mem::take(&mut st.sessions.waits);
        if self.reg.borrow().ui_handlers.is_empty() {
            return None;
        }
        // 지난 이벤트를 다시 받는 동안은 mode·focus를 알리지 않는다 (지난 권한 요청마다 답 창이 열렸다 닫히지 않게: 끝난 뒤 끝 모양으로 한 번).
        // 세션 목록·보는 세션·창 크기·커서는 알린다 (세션 트리 같은 패널이 그동안 지운 세션을 그린 채 멈추지 않게)
        let replaying = st.transcript.last_seq < st.replay_seq;
        // 모드 이름표만 바뀌어도 (INSERT Ctrl+o의 `(INSERT)`) 모드를 알린다: 입력창 제목·진행 줄이 이름표를 보인다
        // 지금 탭 번호도 (포커스 이동이 탭을 바꾸며 옮긴 것인지: 다른 세션의 탭이면 지난 이벤트를 다 받은 뒤에 알린다)
        let now = (self.mode.clone(), st.mode_label.clone(), st.focus, st.tab.id);
        let last = if replaying { self.ui_last.clone() } else { self.ui_last.replace(now.clone()) };
        let mut events = vec![];
        // 화면 크기 (처음 한 번과 바뀔 때)
        let size = (screen.width, screen.height);
        if self.ui_screen.replace(size) != Some(size) {
            events.push(("resize", json!({ "kind": "resize", "width": size.0, "height": size.1 })));
        }
        // 탭·window 나눔·buffer 목록: 보는 세션보다 먼저 (탭을 바꾸면 화면 플러그인이 그 탭의 상태로 바꾼 뒤 session·focus를 받는다)
        if self.reg.borrow().ui_handlers.iter().any(|(k, _)| k == "tabs") {
            let fp = crate::status_api::fingerprint(&crate::bufwin::tabs_json(st));
            if self.ui_tabs.replace(fp) != Some(fp) {
                events.push(("tabs", json!({ "kind": "tabs" })));
            }
        }
        // 보는 세션
        if self.ui_session.as_deref() != Some(st.session_id.as_str()) {
            let from = self.ui_session.replace(st.session_id.clone()).filter(|f| !f.is_empty());
            events.push(("session", json!({ "kind": "session", "from": from, "to": (!st.welcome()).then_some(st.session_id.as_str()) })));
        }
        // Lua 창의 글 칸 크기 (처음 열림·바뀜)와 커서 줄 (처음·옮김). 닫힌 창은 잊는다
        let (wins, cursors, scrolls) = {
            let p = self.panels.borrow();
            let open: Vec<(WinName, (usize, usize), Option<usize>, usize)> = p
                .wins()
                .iter()
                .filter(|w| !w.hidden)
                .map(|w| (w.name, (w.view.width, w.view.height), (w.cfg.cursor != crate::panel::CursorMode::None).then_some(w.cursor), w.view.top))
                .collect();
            self.ui_wins.retain(|n, _| open.iter().any(|(o, _, _, _)| o == n));
            self.ui_cursors.retain(|n, _| open.iter().any(|(o, _, c, _)| o == n && c.is_some()));
            self.ui_tops.retain(|n, _| open.iter().any(|(o, _, _, _)| o == n));
            let mut wins = vec![];
            let mut cursors = vec![];
            let mut scrolls = vec![];
            for (n, sz, cur, top) in open {
                if self.ui_wins.insert(n, sz) != Some(sz) {
                    wins.push(json!({ "kind": "win", "name": n.name(), "width": sz.0, "height": sz.1 }));
                }
                if let Some(c) = cur {
                    if self.ui_cursors.insert(n, c) != Some(c) {
                        cursors.push(json!({ "kind": "cursor", "win": n.name(), "row": c }));
                    }
                }
                // 맨 위 줄이 바뀌었다 (nvim WinScrolled: 휠·reveal·커서 따라가기, 처음 열 때는 알리지 않는다). 커서를 스스로 갖는 창(트리)이
                // 휠로 넘긴 뒤 커서를 보이는 곳 안으로 옮긴다
                if self.ui_tops.insert(n, top).is_some_and(|old| old != top) {
                    scrolls.push(json!({ "kind": "scroll", "win": n.name(), "top": top }));
                }
            }
            (wins, cursors, scrolls)
        };
        events.extend(wins.into_iter().map(|e| ("win", e)));
        // 엔진 창(입력창·대화 창·답 창)의 자리 크기: 처음과 바뀔 때 (입력창을 끄면 0, 진행 줄이 모드를 보인다)
        for (n, sz) in st.engine_sizes.clone() {
            if self.ui_engine.insert(n, sz) != Some(sz) {
                events.push(("win", json!({ "kind": "win", "name": n.name(), "width": sz.0, "height": sz.1, "engine": true })));
            }
        }
        if let Some(to) = now.0.as_ref().filter(|_| !replaying && last.as_ref().map(|l| (&l.0, &l.1)) != Some((&now.0, &now.1))) {
            let input = self.current_mode().is_some_and(|m| m.input);
            let from = last.as_ref().and_then(|l| l.0.clone());
            // INSERT Ctrl+o: 명령 하나만 normal이고 INSERT로 돌아온다 (입력기를 바꾸지 않을 때 거른다)
            let once = self.normal_once.is_some();
            events.push(("mode", json!({ "kind": "mode", "from": from, "to": to, "input": input, "label": st.mode_label, "once": once })));
        }
        if !replaying && last.as_ref().map(|l| l.2) != Some(now.2) {
            let from = last.as_ref().map(|l| l.2);
            // 떠 있는 modal 창(목록 창·글 받는 창)으로 갔다(to_modal)·거기서 왔다(from_modal): 그 창을 연 창은 나간 것이 아니다 (포커스
            // 모양 그대로, 떠 있는 트리는 닫지 않는다). 돌아올 때 그 창은 이미 닫혔을 수 있다: 포커스를 받은 적 있는 modal 창으로 본다
            let (to_modal, from_modal) = {
                let p = self.panels.borrow();
                let is_modal = |n: WinName| p.win(n).is_some_and(|x| x.cfg.modal && x.cfg.float.is_some());
                if is_modal(now.2) {
                    self.modal_seen.borrow_mut().insert(now.2);
                }
                (is_modal(now.2), from.is_some_and(|f| is_modal(f) || self.modal_seen.borrow().contains(&f)))
            };
            // 탭을 바꾸며 옮겼다 (from은 앞 탭의 창: 그 탭에 속한 Lua 창이면 지금은 치워 두었다)
            let tab_changed = last.as_ref().is_some_and(|l| l.3 != now.3);
            events.push(("focus", json!({ "kind": "focus", "from": from.map(|f| f.name()), "to": now.2.name(), "to_modal": to_modal, "from_modal": from_modal, "tab_changed": tab_changed })));
        }
        // 누르는 중인 키 (vim showcmd: 연산자·숫자 접두·앞 키): 처음 한 번과 바뀔 때. 입력창 제목에 보이는 화면 플러그인이 받는다
        // which-key 창: 엔진이 timeoutlen이 지나 정한 다음 키 목록도 같은 이벤트로 (바뀔 때)
        if self.reg.borrow().ui_handlers.iter().any(|(k, _)| k == "keys") {
            let pending = crate::pickers_api::pending(st);
            let fp = fingerprint(&(&st.showcmd, &pending));
            if self.ui_keys.replace(fp) != Some(fp) {
                events.push(("keys", json!({ "kind": "keys", "showcmd": st.showcmd, "pending": pending })));
            }
        }
        events.extend(cursors.into_iter().map(|e| ("cursor", e)));
        events.extend(scrolls.into_iter().map(|e| ("scroll", e)));
        // 세션 목록이 바뀌었으면 (그 이벤트를 받는 함수가 있을 때만 지문을 센다)
        let wants = |k: &str| self.reg.borrow().ui_handlers.iter().any(|(x, _)| x == k);
        if wants("sessions") {
            let fp = sessions_fingerprint(st);
            // 목록이 바뀌었거나 턴을 마친 세션이 있으면 (끝나자마자 다음 턴이 이어져 목록이 그대로여도)
            if self.ui_sessions.replace(fp) != Some(fp) || !ended.is_empty() || !waits.is_empty() {
                // 턴을 마친 세션: 끝난 때의 상태·턴(연 것·끝 까닭·오류)·백그라운드 작업 수, 사용자가 이 화면에서 프로세스를 닫았나 (알림을 받을
                // 때의 porchr.sessions()는 이미 다음 턴일 수 있다)
                let ended: Vec<serde_json::Value> = ended
                    .iter()
                    .map(|e| {
                        let t = e.turn.as_ref();
                        json!({
                            "session_id": e.session_id,
                            "state": e.state.name(),
                            "opener": t.map(|t| t.opener.name()),
                            "from_session_id": t.and_then(|t| t.from_session_id.clone()),
                            "stop_reason": t.and_then(|t| t.stop_reason.clone()),
                            "is_error": t.is_some_and(|t| t.is_error),
                            "background_task_count": e.background_task_count,
                            "closed": e.closed,
                        })
                    })
                    .collect();
                // 새로 생긴 답 대기: 세션, 요청 id, 종류(permission·plan·held·question), 사실 글(도구 제목·질문 글). 붙을 때 이미 기다리던 것은 없다
                let waits: Vec<serde_json::Value> =
                    waits.iter().map(|w| json!({ "session_id": w.session_id, "request_id": w.request_id, "kind": w.kind, "text": w.text })).collect();
                events.push(("sessions", json!({ "kind": "sessions", "ended": ended, "waits": waits })));
            }
        }
        // 상태 묶음·사용량·찾은 결과 (머리줄·진행 줄). 턴 중에는 경과 초가 바뀔 때마다 상태가 바뀐다
        if wants("status") {
            let fp = crate::status_api::fingerprint(&crate::status_api::status(st));
            if self.ui_status.replace(fp) != Some(fp) {
                events.push(("status", json!({ "kind": "status" })));
            }
        }
        if wants("usage") {
            // 코어가 usage.get을 모르게 된 것(옛 코어로 다시 붙었다)도: 사용량 창의 빈 창 글이 바뀐다
            let fp = crate::status_api::fingerprint(&json!([crate::status_api::usage(st), st.usage.unsupported]));
            if self.ui_usage.replace(fp) != Some(fp) {
                events.push(("usage", json!({ "kind": "usage" })));
            }
        }
        // 에이전트 CLI 상태 (모델 창의 로그인·CLI 없음 안내)
        if wants("agents") {
            if !self.ui_agents.as_ref().is_some_and(|s| st.agents.is_shown(s)) {
                self.ui_agents = Some(st.agents.shown());
                events.push(("agents", json!({ "kind": "agents" })));
            }
        }
        // 설정 파일 [[pinned]] (모델 창 맨 위 Pinned 영역)
        if wants("pinned") {
            let fp = crate::status_api::fingerprint(&crate::status_api::pinned(st));
            if self.ui_pinned.replace(fp) != Some(fp) {
                events.push(("pinned", json!({ "kind": "pinned" })));
            }
        }
        // 흐름 목록 (흐름 보기 창): 단계·넘기기 상태·보고 파일 자리가 바뀌면
        if wants("flows") {
            let fp = crate::lists_api::flows_fingerprint(st);
            if self.ui_flows.replace(fp) != Some(fp) {
                events.push(("flows", json!({ "kind": "flows" })));
            }
        }
        // 탭·window 나눔·buffer 목록 (buffer 줄): 바뀌면
        if wants("search") {
            let found = st.last_search.as_ref().filter(|_| st.hl_on).map(|l| (l.pattern.display(), l.backward, st.found.map(|f| (f.index, f.total, f.wrapped))));
            let fp = fingerprint(&found);
            if self.ui_search.replace(fp) != Some(fp) {
                events.push(("search", json!({ "kind": "search" })));
            }
        }
        // 기다리는 요청 (답 창): 요청 목록·보는 세션·흐름 문의 보고 파일 글이 바뀌면. 지난 이벤트를 다시 받는 동안은 알리지 않는다
        // (지난 요청마다 답 창이 열렸다 닫히지 않게: 끝난 뒤 남은 요청으로 한 번)
        if wants("asks") && !replaying {
            let fp = crate::ask_api::fingerprint(st);
            if self.ui_asks.replace(fp) != Some(fp) {
                events.push(("asks", json!({ "kind": "asks" })));
            }
        }
        // 자동완성 메뉴·찾기 줄: 열리고 닫히고 바뀌면 (설명 창이 뜰 때도, 메뉴 자리가 바뀔 때도)
        if wants("completion") {
            let fp = crate::pickers_api::fingerprint(&crate::pickers_api::completion(st));
            if self.ui_completion.replace(fp) != Some(fp) {
                events.push(("completion", json!({ "kind": "completion" })));
            }
        }
        if wants("cmdline") {
            let fp = crate::pickers_api::fingerprint(&crate::pickers_api::cmdline(st));
            if self.ui_cmdline.replace(fp) != Some(fp) {
                events.push(("cmdline", json!({ "kind": "cmdline" })));
            }
        }
        // 처음 실행 창: 열리거나 닫히거나 바뀌면 (다른 곳에서 답했다: 보이는 지금 답)
        if wants("setup") {
            let fp = crate::setup_api::fingerprint(&st.setup);
            if self.ui_setup.replace(fp) != Some(fp) {
                events.push(("setup", json!({ "kind": "setup" })));
            }
        }
        // 확인 창: 열리거나 닫히거나 다른 확인 창으로 바뀌면
        if wants("confirm") {
            let fp = crate::confirm_api::fingerprint(st);
            if self.ui_confirm.replace(fp) != Some(fp) {
                events.push(("confirm", json!({ "kind": "confirm" })));
            }
        }
        // 새 알림 (notify_api.rs): 보낸 것 뒤에 생긴 알림이 있으면 맨 나중에. 새 알림 목록은 부를 때 만든다 (앞 함수들의
        // 오류 알림도 들게). 받는 함수가 없으면 보낼 것도 없다
        let last_notice = st.history.last().map(|n| n.id).unwrap_or(0);
        if !wants("notify") {
            self.notify_gate.borrow_mut().delivered = last_notice;
        } else if last_notice > self.notify_gate.borrow().delivered {
            events.push(("notify", json!({ "kind": "notify" })));
        }
        if events.is_empty() {
            return None;
        }
        self.push_state(st);
        for (kind, ev) in events {
            let ev = if kind == "notify" {
                let last = st.history.last().map(|n| n.id).unwrap_or(0);
                let from = std::mem::replace(&mut self.notify_gate.borrow_mut().delivered, last);
                json!({ "kind": "notify", "new": crate::notify_api::new_since(st, from) })
            } else {
                ev
            };
            let funcs: Vec<(usize, Function)> = {
                let r = self.reg.borrow();
                r.ui_handlers.iter().enumerate().filter(|(_, (k, _))| k == kind).filter_map(|(i, (_, key))| self.lua.registry_value::<Function>(key).ok().map(|f| (i, f))).collect()
            };
            let Ok(arg) = self.to_lua(&ev) else { continue };
            // 오류로 끝난 알림 함수 (뺀다)
            let mut broken: Vec<usize> = vec![];
            for (i, f) in funcs {
                let mark = self.cmds.borrow().len();
                if let Err(e) = f.call::<()>(arg.clone()) {
                    if kind == "notify" {
                        // 알림을 받는 함수가 오류면 한 번 알리고 뺀다 (알림 창 플러그인이 고장 났다: 그 뒤 알림은 엔진이 보인다). 그 오류 알림도
                        // 다시 보내지 않는다 (오류가 오류를 낳으며 돌지 않게, 새 알림마다 오류 알림이 그 알림을 가리지 않게)
                        st.error(t!("plugin.error_on_ui_dropped", kind = kind, error = e));
                        self.notify_gate.borrow_mut().delivered = st.history.last().map(|n| n.id).unwrap_or(0);
                        broken.push(i);
                    } else {
                        st.error(t!("plugin.error_on_ui", kind = kind, error = e));
                    }
                    // 오류로 끝난 함수가 한 맡기는 버린다 (그 창은 새 요청을 그리지 못했을 수 있다: 엔진 최소판이 뜬다)
                    self.drop_claims_since(mark);
                }
            }
            if !broken.is_empty() {
                let mut r = self.reg.borrow_mut();
                for i in broken.into_iter().rev() {
                    if i < r.ui_handlers.len() {
                        r.ui_handlers.remove(i);
                    }
                }
            }
        }
        Some(self.drain(st))
    }

    /// 배치 함수(`porchr.layout.set`)를 부를 때면 부르고 돌려준 나무를 저장소에 둔다: 화면 크기가 바뀌었거나, 창이 열리고 닫히고
    /// 숨었거나, `porchr.layout.refresh()`를 불렀을 때. 오류면 알리고 내장 기본 배치로 (다음에 다시 부를 때까지)
    fn prepare_layout(&mut self, st: &mut UiState, screen: ratatui::layout::Rect) -> Vec<Effect> {
        let f = {
            let mut p = self.panels.borrow_mut();
            let size = (screen.width, screen.height);
            if p.layout_fn.is_none() || (!p.layout_dirty && p.tree_screen == Some(size)) {
                return vec![];
            }
            p.layout_dirty = false;
            p.tree_screen = Some(size);
            p.layout_fn.as_ref().and_then(|k| self.lua.registry_value::<Function>(k).ok())
        };
        let Some(f) = f else { return vec![] };
        self.push_state(st);
        let arg = self.lua.create_table().and_then(|t| {
            t.set("width", screen.width)?;
            t.set("height", screen.height)?;
            Ok(t)
        });
        let tree = arg.and_then(|a| f.call::<LuaValue>(a)).and_then(|v| crate::panel_api::node_from(v, 0));
        match tree {
            Ok(n) => self.panels.borrow_mut().tree = Some(n),
            Err(e) => {
                self.panels.borrow_mut().tree = None;
                st.error(t!("plugin.error_layout", error = e));
            }
        }
        self.drain(st)
    }

    /// 마우스로 Lua 창을 눌렀다 (왼쪽 단추 한 번: 단위 시험). [`PluginHost::mouse_lua`]
    #[cfg(test)]
    pub fn mouse_click(&mut self, st: &mut UiState, win: WinName, x: u16, y: u16) -> Vec<Effect> {
        self.mouse_lua(st, win, x, y, crate::mouse::MouseEv::LEFT_PRESS)
    }

    /// Lua 창의 그 칸에 놓인 조각(마지막 그림)에 `click`이 있나 (링크 칸 클릭은 `click`이 먼저다, mouse.rs)
    pub fn chunk_click_at(&self, st: &UiState, win: WinName, x: u16, y: u16) -> bool {
        let Some(r) = st.click_rows.iter().find(|r| r.win == win && r.y == y) else { return false };
        let Some(ci) = r.chunks.iter().find(|(a, b, _)| x >= *a && x < *b).map(|c| c.2) else { return false };
        let p = self.panels.borrow();
        p.win(win).and_then(|w| p.lines_of(w).get(r.line)).and_then(|l| l.chunks.get(ci)).is_some_and(|c| c.click.is_some())
    }

    /// 엔진 창을 눌러 쌓인 부품 동작(대화 창 그림 줄 → `image.view`)을 지금 사용자 입력으로 부른다: 연 창이 포커스를 받는다
    pub fn mouse_component_calls(&mut self, st: &mut UiState) -> Vec<Effect> {
        self.as_user(st, |h, st| h.run_component_calls(st))
    }

    /// 사용자의 마우스로 플러그인을 부른다: 그동안은 키를 누른 것과 같다 (답 창 플러그인의 답을 받는다, ask_api.rs)
    fn as_user<R>(&mut self, st: &mut UiState, f: impl FnOnce(&mut Self, &mut UiState) -> R) -> R {
        let was = std::mem::replace(&mut self.in_key, true);
        self.ask_gate.borrow_mut().user_input(true);
        let r = f(self, st);
        self.ask_gate.borrow_mut().user_input(false);
        self.in_key = was;
        r
    }

    /// 마우스 이벤트가 Lua 창에: 왼쪽 단추 누르기면 포커스를 받는 창으로 (사용자가 누른 것이라 답 창에서도 옮긴다). 왼쪽 단추로 누른
    /// 조각에 `click`이 있으면 그 동작·함수, 없으면 창의 `on_click(ev)`, 그것도 없고 엔진 커서 창이면 누른 줄로 커서.
    /// ev = `{win, row(버퍼 줄, 0부터), col(글 칸 안 칸), button, kind, clicks, lines(바퀴), data}`. 끌기·떼기는 누른 창에 온다 (창 밖이면 가장 가까운 줄)
    pub fn mouse_lua(&mut self, st: &mut UiState, win: WinName, x: u16, y: u16, ev: crate::mouse::MouseEv) -> Vec<Effect> {
        self.as_user(st, |h, st| {
            let mut effects = h.mouse_lua_inner(st, win, x, y, ev);
            effects.extend(h.run_component_calls(st));
            effects
        })
    }

    fn mouse_lua_inner(&mut self, st: &mut UiState, win: WinName, x: u16, y: u16, mev: crate::mouse::MouseEv) -> Vec<Effect> {
        let press = mev.kind == "press";
        // 왼쪽 단추로 누를 때만 포커스 (오른쪽·가운데·바퀴는 넘기기만: 바퀴의 포커스는 mouse.rs가 먼저 옮긴다)
        if press && mev.button == "left" && self.panels.borrow().focus_ok(win) {
            self.cmds.borrow_mut().push(Cmd::Focus(win));
        }
        let mut effects = self.drain(st);
        let rows = st.click_rows.iter().filter(|r| r.win == win);
        let row = match press {
            true => rows.into_iter().find(|r| r.y == y).cloned(),
            false => rows.into_iter().min_by_key(|r| r.y.abs_diff(y)).cloned(),
        };
        let Some(r) = row else { return effects };
        let left_press = press && mev.button == "left";
        let ci = r.chunks.iter().find(|(a, b, _)| left_press && x >= *a && x < *b).map(|c| c.2);
        let (click, data, on_click, engine_cursor) = {
            let p = self.panels.borrow();
            let w = p.win(win);
            let line = w.and_then(|w| p.lines_of(w).get(r.line));
            let click = ci.and_then(|ci| line.and_then(|l| l.chunks.get(ci)).and_then(|c| c.click.clone()));
            let data = line.and_then(|l| l.data.as_ref()).and_then(|k| self.lua.registry_value::<LuaValue>(k).ok()).unwrap_or(LuaValue::Nil);
            (click, data, w.and_then(|w| w.on_click.clone()), w.is_some_and(|w| w.cfg.cursor == crate::panel::CursorMode::Engine))
        };
        let ev = self.lua.create_table().and_then(|t| {
            t.set("win", win.name())?;
            t.set("row", r.line)?;
            t.set("col", x.saturating_sub(r.x))?;
            t.set("button", mev.button)?;
            t.set("kind", mev.kind)?;
            t.set("clicks", mev.clicks)?;
            if mev.kind == "wheel" {
                t.set("lines", mev.lines)?;
            }
            t.set("data", data)?;
            Ok(t)
        });
        let func = match &click {
            Some(crate::panel::Click::Lua(k)) => self.lua.registry_value::<Function>(k).ok(),
            Some(crate::panel::Click::Action(_)) => None,
            None => on_click.and_then(|k| self.lua.registry_value::<Function>(&k).ok()),
        };
        if let Some(crate::panel::Click::Action(name)) = &click {
            effects.extend(self.run_named(name, st, None));
        } else if let (Some(f), Ok(ev)) = (func, ev) {
            self.push_state(st);
            let mark = self.cmds.borrow().len();
            if let Err(e) = f.call::<()>(ev) {
                st.error(t!("plugin.error", error = e));
                self.drop_claims_since(mark);
            }
            effects.extend(self.drain(st));
        } else if left_press && engine_cursor {
            // on_click이 없는 엔진 커서 창 (목록 창): 누른 줄로 커서
            self.panels.borrow_mut().set_cursor(win, r.line);
        }
        effects
    }

    /// 마우스 이벤트가 엔진 창(대화 창·입력창)에: 엔진이 쓰지 않는 단추(오른쪽·가운데)는 그 창의 `on_click(ev)`에
    /// (`porchr.win.set_config("transcript", { on_click = fn })`). ev = `{win, row(그 창 글의 화면 줄, 0부터), col(글 칸 안 칸), button, kind, clicks}`
    pub fn engine_click(&mut self, st: &mut UiState, win: WinName, row: usize, col: u16, mev: crate::mouse::MouseEv) -> Vec<Effect> {
        let Some(k) = self.panels.borrow().engine_frame(win).on_click.clone() else { return vec![] };
        self.as_user(st, |h, st| {
            let Ok(f) = h.lua.registry_value::<Function>(&k) else { return vec![] };
            let ev = h.lua.create_table().and_then(|t| {
                t.set("win", win.name())?;
                t.set("row", row)?;
                t.set("col", col)?;
                t.set("button", mev.button)?;
                t.set("kind", mev.kind)?;
                t.set("clicks", mev.clicks)?;
                Ok(t)
            });
            let Ok(ev) = ev else { return vec![] };
            h.push_state(st);
            let mark = h.cmds.borrow().len();
            if let Err(e) = f.call::<()>(ev) {
                st.error(t!("plugin.error", error = e));
                h.drop_claims_since(mark);
            }
            let mut effects = h.drain(st);
            effects.extend(h.run_component_calls(st));
            effects
        })
    }

    /// 마우스 바퀴가 옮긴 포커스 (그 Lua 창이 포커스를 받으면)
    pub fn mouse_focus(&mut self, st: &mut UiState, win: WinName) -> Vec<Effect> {
        self.as_user(st, |h, st| {
            if h.panels.borrow().focus_ok(win) {
                h.cmds.borrow_mut().push(Cmd::Focus(win));
            }
            h.drain(st)
        })
    }

    /// 이 종류의 visual 모드 이름 (조작 플러그인이 정의했으면: 끌어 고르면 그 모드로 남는다)
    pub fn visual_mode(&self, kind: VisualKind) -> Option<String> {
        self.reg.borrow().modes.iter().find(|m| m.visual == Some(kind)).map(|m| m.name.clone())
    }

    /// 마우스로 고르기를 시작한다: 그 종류의 visual 모드로 (이미 그 모드면 그대로). 그런 모드가 없으면 false
    pub fn mouse_visual(&mut self, st: &mut UiState, kind: VisualKind) -> bool {
        let Some(name) = self.visual_mode(kind) else { return false };
        if self.mode.as_deref() != Some(name.as_str()) {
            self.set_mode(&name, st);
        }
        true
    }

    /// 글도 고르기도 받지 않는 첫 모드 (normal)
    fn normal_mode(&self) -> Option<String> {
        self.reg.borrow().modes.iter().find(|m| !m.input && m.visual.is_none()).map(|m| m.name.clone())
    }

    /// 마우스로 누르면 고르기는 끝난다 (nvim과 같다): visual 모드면 그 앞 모드(없으면 normal)로
    pub fn leave_visual(&mut self, st: &mut UiState) {
        if !self.current_mode().is_some_and(|m| m.visual.is_some()) {
            return;
        }
        let known = |n: &String| self.reg.borrow().modes.iter().any(|m| &m.name == n && m.visual.is_none());
        let back = self.visual_return.clone().filter(known).or_else(|| self.normal_mode());
        match back {
            Some(b) => self.set_mode(&b, st),
            None => st.visual_stop(),
        }
    }

    /// 글을 받는 모드(INSERT)에서 입력창이 아닌 창을 마우스로 눌렀다: normal 모드가 있으면 그리로 (Esc와 같다. 모드가 하나뿐인 normal
    /// 조작은 그대로)
    pub fn leave_input(&mut self, st: &mut UiState) {
        if self.current_mode().is_some_and(|m| m.input) {
            if let Some(n) = self.normal_mode() {
                self.set_mode(&n, st);
            }
        }
    }

    /// 누르는 중인 키를 버린다 (마우스를 누르면: which-key 창도 닫힌다)
    pub fn cancel_keys(&mut self, st: &mut UiState) {
        if self.op.is_some() || self.count.is_some() || self.char_wait.is_some() || !self.pending_keys.is_empty() {
            self.op = None;
            self.clear_pending(st);
        }
    }

    /// 내장 키맵이 묶은 부품 동작: 화면 플러그인이 등록한 것을 부르고, 없으면 알린다
    fn component(&mut self, name: &str, st: &mut UiState, count: Option<usize>) -> Vec<Effect> {
        self.registered(name, st, count).unwrap_or_else(|| {
            st.component_missing(name);
            vec![]
        })
    }

    /// 플러그인이 이 이름으로 등록한 동작이 있으면 부른다 (없으면 None: 엔진 동작으로)
    fn registered(&mut self, name: &str, st: &mut UiState, count: Option<usize>) -> Option<Vec<Effect>> {
        let (k, takes_count) = self.reg.borrow().actions.iter().rev().find(|a| a.name == name).map(|a| (a.func.clone(), a.count))?;
        let (res, effects) = self.call_lua_action(&k, if takes_count { count } else { None }, LuaValue::Nil, st);
        if let Err(e) = res {
            st.error(t!("plugin.error", error = e));
        }
        Some(effects)
    }

    /// 동작 이름을 부른다 (버튼): 플러그인이 등록한 동작, 그다음 엔진 동작. 없는 이름이면 알린다
    pub(crate) fn run_named(&mut self, name: &str, st: &mut UiState, count: Option<usize>) -> Vec<Effect> {
        let lua = self.reg.borrow().actions.iter().rev().find(|a| a.name == name).map(|a| (a.func.clone(), a.count));
        if let Some((k, takes_count)) = lua {
            let (res, effects) = self.call_lua_action(&k, if takes_count { count } else { None }, LuaValue::Nil, st);
            if let Err(e) = res {
                st.error(t!("plugin.error", error = e));
            }
            return effects;
        }
        match Action::from_name(name) {
            Some(a) => self.act(a, st, count),
            None if screen_plugin_action(name) => {
                st.component_missing(name);
                vec![]
            }
            None => {
                st.error(t!("plugin.unknown_action_clicked", name = name));
                vec![]
            }
        }
    }

    /// 플러그인이 등록한 동작을 부른다: `fn(ctx)`, ctx = `{ count, args }`. (돌려준 값 | 오류 글, 쌓인 일)
    fn call_lua_action(&mut self, k: &RegistryKey, count: Option<usize>, args: LuaValue, st: &mut UiState) -> (Result<serde_json::Value, String>, Vec<Effect>) {
        let Ok(f) = self.lua.registry_value::<Function>(k) else { return (Ok(serde_json::Value::Null), vec![]) };
        self.call_count = count;
        self.push_state(st);
        self.call_count = None;
        let ctx = self.lua.create_table().and_then(|t| {
            t.set("count", count)?;
            t.set("args", args)?;
            Ok(t)
        });
        let mark = self.cmds.borrow().len();
        let res = ctx.and_then(|c| f.call::<LuaValue>(c)).map_err(|e| e.to_string()).map(|v| self.lua.from_value::<serde_json::Value>(v).unwrap_or(serde_json::Value::Null));
        if res.is_err() {
            self.drop_claims_since(mark);
        }
        (res, self.drain(st))
    }

    /// 엔진 동작을 부른다 (`porchr.action`): 인자가 없으면 이름의 엔진 동작, 있으면 인자를 받는 엔진 동작 (`ARG_ACTIONS`).
    /// 코어의 답을 콜백에 줄 동작(세션 spec 등)은 `cb`를 가져가 일에 싣는다
    fn call_engine(&mut self, name: &str, args: Option<serde_json::Value>, st: &mut UiState, cb: &mut Option<u64>) -> Result<Vec<Effect>, String> {
        if let Some(a) = &args {
            // 화면 플러그인이 등록하는 동작에 인자를 주었다 (트리의 session.rename{id} 등): 등록한 플러그인이 없다고
            if screen_plugin_action(name) && Action::from_name(name).is_none() {
                return Err(t!("state.component_missing", name = name).into_owned());
            }
            if arg_action(name).is_none() {
                return Err(t!("plugin.action_no_args", name = name).into_owned());
            }
            if let Some(k) = missing_arg(name, a) {
                return Err(t!("plugin.action_arg_missing", name = name, arg = k).into_owned());
            }
        }
        let s = |k: &str| args.as_ref().and_then(|a| a.get(k)).and_then(|v| v.as_str()).map(String::from).unwrap_or_default();
        match (name, &args) {
            ("session.switch", Some(_)) => {
                let id = s("id");
                if id == st.session_id {
                    // 지금 세션이 보이지 않으면(canvas만 보이거나 크게 보기) 보이게 (porchr#46)
                    st.show_conversation();
                    return Ok(vec![]);
                }
                Ok(vec![Effect::SwitchSession(id)])
            }
            // canvas buffer 열기: 경로는 `~/`·절대 경로·지금 세션 폴더에서 상대 경로. 캔버스가 아니면 읽지 않고 오류 (기본 화면 묶음이 아닌
            // 플러그인도 같은 규칙: porchr#47)
            ("canvas.open", Some(a)) => {
                let wh = a.get("where").and_then(|v| v.as_str()).and_then(crate::bufwin::Where::parse).unwrap_or(crate::bufwin::Where::Auto);
                let path = st.canvas_target(&crate::bufwin::resolve_path(&s("path"), &st.cwd))?;
                Ok(st.open_canvas(path, wh).into_iter().collect())
            }
            ("buffer.select", Some(a)) => {
                let index = a.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                Ok(st.select_buffer(index).into_iter().collect())
            }
            ("buffer.close", Some(a)) => match a.get("index").and_then(|v| v.as_u64()) {
                Some(index) => Ok(st.close_buffer_at(index as usize).into_iter().collect()),
                None => Ok(st.handle(Action::BufferClose).into_iter().collect()),
            },
            // 새 탭: 그 세션을 (세션 트리 t·세션 고르기 창 Ctrl+T), 없으면 welcome
            ("tab.new", Some(_)) => {
                let id = s("session");
                if id.is_empty() {
                    return Ok(st.tab_new(crate::tabs::NewTab::Welcome).into_iter().collect());
                }
                let Some(info) = st.sessions.get(&id) else {
                    return Err(t!("plugin.action_unknown_session", name = name, id = id).into_owned());
                };
                // 지우는 중인 세션으로는 가지 않는다 (session.switch와 같다)
                if info.deleting {
                    let label = crate::sessions::label(info);
                    st.notify(t!("app.switch_deleting", name = label));
                    return Ok(vec![]);
                }
                Ok(st.tab_new(crate::tabs::NewTab::Session(id)).into_iter().collect())
            }
            ("tab.select", Some(a)) => {
                let index = a.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                Ok(st.tab_select(index).into_iter().collect())
            }
            ("session.new", Some(a)) => {
                let text = |k: &str| a.get(k).and_then(|v| v.as_str()).map(String::from);
                let pick = crate::state::NewPick { agent: text("agent"), model: text("model"), effort: text("effort"), permission_mode: text("permission_mode") };
                Ok(vec![match pick == Default::default() {
                    true => Effect::NewSession(text("cwd")),
                    false => Effect::NewPickedSession { pick, cwd: text("cwd") },
                }])
            }
            ("agent.login", Some(a)) => {
                let agent = a.get("agent").and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| st.login_agent());
                Ok(vec![Effect::AgentLogin { agent }])
            }
            // sub는 그 세션의 main 아래에 (sub를 주면 그 main: 한 단계), 폴더는 주지 않으면 main의 폴더
            ("session.new_sub", Some(a)) => {
                let parent = st.main_of(&s("parent"));
                let cwd = a.get("cwd").and_then(|v| v.as_str()).map(String::from).or_else(|| st.sessions.get(&parent).map(|i| i.cwd.clone()));
                match cwd {
                    Some(cwd) => Ok(vec![Effect::NewSubSession { parent, cwd }]),
                    None => Err(t!("plugin.action_unknown_session", name = name, id = parent).into_owned()),
                }
            }
            // 지우기는 엔진의 확인 창을 띄운다 (sub가 딸린 main이면 같이 / main만 갈래)
            ("session.delete", Some(a)) => {
                let ids: Vec<String> = a["ids"].as_array().map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                st.confirm_delete(ids);
                Ok(vec![])
            }
            ("session.fork", Some(_)) => Ok(vec![Effect::ForkSession { session_id: s("id"), then_prompt: None }]),
            ("session.close_agent", Some(_)) => Ok(st.close_agent(&s("id")).into_iter().collect()),
            ("trash.restore" | "trash.empty", Some(a)) => {
                let effects = st.trash_action(name, a, *cb)?;
                // 콜백은 그 일이나 확인 창이 갖는다 (인자가 틀렸으면 위에서 오류로 끝나 여기서 부른다)
                cb.take();
                Ok(effects)
            }
            ("session.order.move", Some(_)) => Ok(vec![Effect::ReorderSession { session_id: s("id"), with: s("with") }]),
            // 세션 찾기에서 고른 결과로 (fetch("search")가 준 hit 그대로)
            ("search.go", Some(a)) => {
                let hit = crate::search_api::hit_from_json(&a["hit"])?;
                Ok(st.search_all_go(hit))
            }
            // 세션 이름 (이름 바꾸기 창): title이 없으면 자동 이름으로 되돌린다
            ("session.title.set", Some(a)) => {
                let title = match a.get("title") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(t)) => Some(t.clone()),
                    Some(_) => return Err(t!("plugin.action_arg_missing", name = name, arg = "title").into_owned()),
                };
                Ok(vec![Effect::RenameSession { session_id: s("id"), title }])
            }
            ("folder.order.move", Some(_)) => Ok(vec![Effect::ReorderFolder { cwd: s("cwd"), with: s("with") }]),
            // 입력창 글을 바꾼다 (보낸 글 찾기 창에서 고른 글, porchr#26). 보내지 않는다, 실행 취소 한 번으로 그 앞 글
            ("input.set", Some(a)) => {
                let images = crate::prompt_history::images_arg(a.get("images"))?;
                st.input_set(&s("text"), images.as_deref());
                Ok(vec![])
            }
            // 세션 spec (모델·effort·권한 모드): 코어가 에이전트에 보내고 답할 때까지 뒤에서 기다린다. 콜백은 코어의 답과 함께
            ("session.spec.set", Some(a)) => {
                let opt = |k: &str| -> Result<Option<String>, String> {
                    match a.get(k) {
                        None | Some(serde_json::Value::Null) => Ok(None),
                        Some(serde_json::Value::String(v)) => Ok(Some(v.clone())),
                        Some(_) => Err(t!("plugin.action_arg_missing", name = name, arg = k).into_owned()),
                    }
                };
                let session_id = opt("id")?.unwrap_or_else(|| st.session_id.clone());
                Ok(vec![Effect::SpecSet { session_id, model: opt("model")?, effort: opt("effort")?, permission_mode: opt("permission_mode")?, cb: cb.take() }])
            }
            // 에이전트 세션 이어받기 (adopt_api.rs): 콜백은 코어의 답과 함께 (화면을 옮기는 일은 플러그인이)
            ("session.adopt_id", Some(a)) => Ok(vec![crate::adopt_api::Asked::from_args(name, a, st)?.effect(cb.take())]),
            ("session.adopt_conflict", Some(a)) => st.adopt_conflict_action(a, cb.take()),
            // 흐름 단계의 보고 파일을 $EDITOR로 (승인 전에 고치면 그 글이 넘어간다). 보고 파일이 없으면 알리기만
            ("flow.edit_report", Some(a)) => {
                let index = a.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                match crate::lists_api::report_path(st, &s("flow_id"), index) {
                    Some(path) => Ok(vec![Effect::EditFile { path, then: None }]),
                    None => {
                        st.notify(t!("flow_state.no_report_to_edit"));
                        Ok(vec![])
                    }
                }
            }
            // 흐름을 끝낸다 (`reopen`이면 다시 연다): 코어 `flow.end`, 바뀐 흐름은 `flows.changed`로 온다
            ("flow.end", Some(a)) => {
                let reopen = match a.get("reopen") {
                    None | Some(serde_json::Value::Null) => false,
                    Some(serde_json::Value::Bool(b)) => *b,
                    Some(_) => return Err(t!("plugin.action_arg_missing", name = name, arg = "reopen").into_owned()),
                };
                Ok(vec![Effect::FlowEnd { flow_id: s("flow_id"), reopen }])
            }
            (_, Some(_)) => Err(t!("plugin.action_no_args", name = name).into_owned()),
            // 화면 플러그인이 등록하는 동작 이름이면 그렇다고 (모르는 동작이 아니라: 키·버튼으로 누를 때와 같은 글)
            (_, None) => Action::from_name(name).map(|a| self.act(a, st, None)).ok_or_else(|| {
                if let Some(k) = arg_action(name).and_then(|_| missing_arg(name, &serde_json::Value::Null)) {
                    t!("plugin.action_arg_missing", name = name, arg = k).into_owned()
                } else if screen_plugin_action(name) {
                    t!("state.component_missing", name = name).into_owned()
                } else {
                    t!("plugin.unknown_action", name = name).into_owned()
                }
            }),
        }
    }

    /// 콜백을 부른다 (`PluginCallback`, app.rs): `fn(ok, 값)`. 한 번 부르면 지운다
    pub fn callback(&mut self, id: u64, ok: bool, value: Option<serde_json::Value>, st: &mut UiState) -> Vec<Effect> {
        let Some(k) = self.reg.borrow_mut().callbacks.remove(&id) else { return vec![] };
        let Ok(f) = self.lua.registry_value::<Function>(&k) else { return vec![] };
        self.push_state(st);
        let v = value.as_ref().and_then(|v| self.to_lua(v).ok()).unwrap_or(LuaValue::Nil);
        let mark = self.cmds.borrow().len();
        if let Err(e) = f.call::<()>((ok, v)) {
            st.error(t!("plugin.error", error = e));
            self.drop_claims_since(mark);
        }
        self.drain(st)
    }

    /// 마우스 바퀴로 Lua 창을 `n`줄 넘긴다. 엔진 커서는 보이는 곳 안으로 따라온다 (nvim처럼)
    pub fn mouse_scroll(&mut self, win: WinName, down: bool, n: usize) {
        let mut p = self.panels.borrow_mut();
        let total = p.line_count(win);
        let Some(w) = p.win_mut(win) else { return };
        let h = w.view.height.max(1);
        let last = total.saturating_sub(h);
        w.view.top = if down { (w.view.top + n).min(last) } else { w.view.top.saturating_sub(n) };
        if w.cfg.cursor == crate::panel::CursorMode::Engine && total > 0 {
            w.cursor = w.cursor.clamp(w.view.top, (w.view.top + h - 1).min(total - 1));
        }
    }

    /// 지금 모드에 묶인 키를 정의한 순서대로: "j 아래 블록" 같은 안내 (지금 창 전용 묶음이 먼저)
    pub fn hints(&self, win: WinName) -> Vec<String> {
        let Some(mode) = &self.mode else { return vec![] };
        let r = self.reg.borrow();
        let line = |m: &Mapping| format!("{} {}", display_keys(&m.keys), self.describe(&r, m));
        let local = r.maps.iter().filter(|m| &m.mode == mode && m.win == Some(win) && !has_jamo(&m.keys)).map(line);
        local.chain(r.maps.iter().filter(|m| &m.mode == mode && m.win.is_none() && !has_jamo(&m.keys)).map(line)).collect()
    }
}

/// `porchr.transcript.decorate(kind, fn)` (decor.rs): 대화 창 꾸미기 고리를 놓는다 (`fn`이 nil이면 그 종류를 모두 뺀다)
fn install_decorate(lua: &Lua, reg: &Rc<RefCell<Registry>>, decor: &Rc<crate::decor::Decor>) -> mlua::Result<()> {
    let transcript: Table = lua.globals().get::<Table>("porchr")?.get("transcript")?;
    let reg = reg.clone();
    let decor = decor.clone();
    transcript.set(
        "decorate",
        lua.create_function(move |lua, (kind, f): (String, Option<Function>)| {
            let k = crate::decor::Kind::parse(&kind).ok_or_else(|| mlua::Error::runtime(t!("plugin.decorate_kind", kind = kind)))?;
            let key = f.map(|f| lua.create_registry_value(f)).transpose()?;
            decor.set(k, key, reg.borrow().loading).map_err(mlua::Error::runtime)
        })?,
    )
}

fn install_api(lua: &Lua, reg: &Rc<RefCell<Registry>>, cmds: &Rc<RefCell<Vec<Cmd>>>, panels: &Rc<RefCell<crate::panel::Panels>>) -> mlua::Result<()> {
    let porchr = lua.create_table()?;
    let opt = lua.create_table()?;
    opt.set("leader", " ")?;
    opt.set("hangul_keys", false)?;
    opt.set("builtin_keys", true)?;
    opt.set("timeoutlen", TIMEOUTLEN_MS)?;
    opt.set("transcript_padding_top", DEFAULT_TRANSCRIPT_PAD_TOP)?;
    opt.set("hide_work", false)?;
    opt.set("scrollbar", true)?;
    opt.set("buffer_follow", "replace")?;
    opt.set("buffer_subs", false)?;
    opt.set("canvas_open", "notify")?;
    opt.set("canvas_split", "right")?;
    opt.set("mouse", true)?;
    opt.set("mousescroll", MOUSESCROLL)?;
    opt.set("mouselinks", true)?;
    opt.set("tmux_pane_is_vim", false)?;
    opt.set("clipboard", "")?;
    opt.set("autoindent", false)?;
    opt.set("normal_after_submit", false)?;
    opt.set("shiftwidth", 2)?;
    opt.set("icons", "plain")?;
    let d = crate::search::Opts::default();
    opt.set("ignorecase", d.ignorecase)?;
    opt.set("smartcase", d.smartcase)?;
    opt.set("hlsearch", d.hlsearch)?;
    opt.set("incsearch", d.incsearch)?;
    opt.set("wrapscan", d.wrapscan)?;
    let c = crate::complete::Opts::default();
    let completion = lua.create_table()?;
    completion.set("ghost", c.ghost)?;
    completion.set("auto_show", c.auto_show)?;
    completion.set("min_length", c.min_length)?;
    completion.set("docs", c.docs)?;
    opt.set("completion", completion)?;
    porchr.set("opt", opt)?;

    let mode = lua.create_table()?;
    {
        let reg = reg.clone();
        mode.set(
            "define",
            lua.create_function(move |_, (name, opts): (String, Option<Table>)| {
                let get_s = |k: &str| -> mlua::Result<Option<String>> { opts.as_ref().map(|o| o.get::<Option<String>>(k)).transpose().map(Option::flatten) };
                let label = get_s("label")?.unwrap_or_else(|| name.to_uppercase());
                let input = opts.as_ref().map(|o| o.get::<Option<bool>>("input")).transpose()?.flatten().unwrap_or(false);
                // 아무 창 이름 (플러그인의 Lua 창도). 그 모드로 갈 때 그 창이 있으면 그리로
                let focus = match get_s("focus")?.as_deref() {
                    None => None,
                    Some("") => return Err(rt(t!("plugin.bad_focus", value = ""))),
                    Some(w) => Some(WinName::intern(w)),
                };
                let cursor = match get_s("cursor")?.as_deref() {
                    None => CursorShape::Default,
                    Some("bar") => CursorShape::Bar,
                    Some("block") => CursorShape::Block,
                    Some("underline") => CursorShape::Underline,
                    Some(other) => return Err(rt(t!("plugin.bad_cursor", value = other))),
                };
                let replace = opts.as_ref().map(|o| o.get::<Option<bool>>("replace")).transpose()?.flatten().unwrap_or(false);
                if replace && !input {
                    return Err(rt(t!("plugin.replace_needs_input")));
                }
                let visual = match get_s("visual")?.as_deref() {
                    None => None,
                    Some("char") => Some(VisualKind::Char),
                    Some("line") => Some(VisualKind::Line),
                    Some("block") => Some(VisualKind::Block),
                    Some(other) => return Err(rt(t!("plugin.bad_visual", value = other))),
                };
                if visual.is_some() && input {
                    return Err(rt(t!("plugin.visual_no_input")));
                }
                if name == OPERATOR_MODE {
                    return Err(rt(t!("plugin.operator_mode_reserved", name = OPERATOR_MODE)));
                }
                let mut r = reg.borrow_mut();
                r.modes.retain(|m| m.name != name);
                r.modes.push(ModeDef { name, label, input, focus, cursor, visual, replace });
                // 이름표가 바뀌었을 수 있다 (키 안내·키맵 목록의 모드 이름)
                r.changed = true;
                r.generation += 1;
                Ok(())
            })?,
        )?;
    }
    {
        let reg = reg.clone();
        let cmds = cmds.clone();
        mode.set(
            "set",
            lua.create_function(move |_, name: String| {
                if !reg.borrow().modes.iter().any(|m| m.name == name) {
                    return Err(rt(t!("plugin.unknown_mode", name = name)));
                }
                cmds.borrow_mut().push(Cmd::Mode(name));
                Ok(())
            })?,
        )?;
    }
    porchr.set("mode", mode)?;

    let keymap = lua.create_table()?;
    {
        let reg = reg.clone();
        keymap.set(
            "set",
            lua.create_function(move |lua, (modes, keys, target, opts): (LuaValue, String, LuaValue, LuaValue)| {
                // 첫 인자: 모드 이름, 또는 모드 이름들의 표 ({ "normal", "visual" }, nvim과 같다)
                let modes: Vec<String> = match modes {
                    LuaValue::String(s) => vec![s.to_string_lossy()],
                    LuaValue::Table(t) => t.sequence_values::<String>().collect::<mlua::Result<_>>()?,
                    _ => return Err(rt(t!("plugin.bad_modes_arg"))),
                };
                // 네 번째 인자: 설명 글, 또는 표 { desc = "…", win = "tree", hidden = true } (nvim vim.keymap.set의 opts와 같은 모양)
                let mut hidden = false;
                let mut menu = false;
                let mut when: Option<Rc<RegistryKey>> = None;
                let (desc, win) = match opts {
                    LuaValue::Nil => (None, None),
                    LuaValue::String(s) => (Some(s.to_string_lossy()), None),
                    LuaValue::Table(t) => {
                        let desc: Option<String> = t.get("desc")?;
                        hidden = t.get::<Option<bool>>("hidden")?.unwrap_or(false);
                        when = match t.get::<LuaValue>("when")? {
                            LuaValue::Nil => None,
                            LuaValue::Function(f) => Some(Rc::new(lua.create_registry_value(f)?)),
                            _ => return Err(rt(t!("plugin.bad_when"))),
                        };
                        let win = match t.get::<Option<String>>("win")? {
                            None => None,
                            Some(w) if w == "completion" => {
                                menu = true;
                                None
                            }
                            // 아무 창 이름 (플러그인의 Lua 창도, 플러그인 API 3): 그 창에 포커스가 있을 때만 맞는다
                            Some(w) if !w.is_empty() => Some(WinName::intern(&w)),
                            Some(w) => return Err(rt(t!("plugin.bad_win", value = w))),
                        };
                        (desc, win)
                    }
                    _ => return Err(rt(t!("plugin.bad_opts_arg"))),
                };
                let keys = parse_keys(&keys).map_err(rt)?;
                if keys.is_empty() {
                    return Err(rt(t!("plugin.empty_keys")));
                }
                if menu && keys.len() > 1 {
                    return Err(rt(t!("plugin.completion_one_key")));
                }
                for mode in modes {
                    let binding = match &target {
                        LuaValue::String(s) => {
                            let s = s.to_string_lossy();
                            match s.strip_prefix("mode.") {
                                Some(m) => Binding::Mode(m.to_string()),
                                // 동작 이름은 누를 때 푼다
                                None if !s.is_empty() => Binding::Action(s),
                                None => return Err(rt(t!("plugin.unknown_action", name = s))),
                            }
                        }
                        LuaValue::Function(f) => Binding::Lua(lua.create_registry_value(f.clone())?),
                        _ => return Err(rt(t!("plugin.bad_target_arg"))),
                    };
                    let mut r = reg.borrow_mut();
                    let same = |m: &Mapping| m.mode == mode && m.keys == keys && m.win == win && m.menu == menu;
                    // 읽는 동안 앞 플러그인의 묶음을 덮으면 남겨 둔다 (이 플러그인이 고장 나면 되살린다)
                    if let Some(i) = r.loading {
                        let (gone, keep): (Vec<Mapping>, Vec<Mapping>) = std::mem::take(&mut r.maps).into_iter().partition(same);
                        r.maps = keep;
                        r.replaced_maps.extend(gone.into_iter().filter(|m| m.owner != Some(i)));
                    } else {
                        r.maps.retain(|m| !same(m));
                    }
                    let owner = r.loading;
                    r.maps.push(Mapping { mode, keys: keys.clone(), binding, desc: desc.clone(), win, hidden, menu, owner, when: when.clone() });
                    r.changed = true;
                    r.generation += 1;
                }
                Ok(())
            })?,
        )?;
    }
    {
        let reg = reg.clone();
        keymap.set(
            "group",
            lua.create_function(move |_, (prefix, name): (String, String)| {
                let keys = parse_keys(&prefix).map_err(rt)?;
                if keys.is_empty() {
                    return Err(rt(t!("plugin.empty_keys")));
                }
                let mut r = reg.borrow_mut();
                r.groups.retain(|(k, _)| *k != keys);
                r.groups.push((keys, name));
                Ok(())
            })?,
        )?;
    }
    {
        // lookup(동작 이름): 그 동작에 묶인 키의 보이는 이름 ("Enter", "Space aa"). 플러그인 키맵에서 처음 묶은 것, 없으면 내장 키맵
        // (`porchr.opt.builtin_keys`가 켜져 있을 때), 없으면 nil. 안내 글("Enter 고르기 · d 지우기")에 쓴다
        let reg = reg.clone();
        keymap.set(
            "lookup",
            lua.create_function(move |lua, name: String| {
                let r = reg.borrow();
                // 시작 화면 window의 한 글자 키는 빼고 (그 창에서만 먹는다)
                if let Some(m) = r.maps.iter().find(|m| m.win != Some(WinName::START) && matches!(&m.binding, Binding::Action(n) if *n == name)) {
                    return Ok(Some(display_keys(&m.keys)));
                }
                let builtin = lua.globals().get::<Table>("porchr")?.get::<Table>("opt")?.get::<Option<bool>>("builtin_keys")?.unwrap_or(true);
                if !builtin {
                    return Ok(None);
                }
                // 엔진 동작은 안내 글의 키 이름과 같게: 내장 키맵의 전역 키 (답 창은 Tab으로 돌아서 간다).
                // 전역 키가 없는 동작(창 안 키만 있는 것)은 내장 키맵에서 처음 묶은 키
                if let Some(k) = Action::from_name(&name).and_then(|a| crate::keymap::builtin_key_names().into_iter().find(|(x, _)| *x == a).map(|(_, k)| k)) {
                    return Ok(Some(k));
                }
                Ok(crate::keymap::BUILTIN.iter().find(|(p, _, a)| *p != crate::keymap::Place::Win(WinName::START) && a.name() == name).map(|(_, k, _)| k.to_string()))
            })?,
        )?;
    }
    // 키 표기를 엔진이 묶을 때와 같게 고르게 (`"<enter>"` → `"<CR>"`, `"<c-d>"` → `"<C-d>"`): 두 표기가 같은 키인지 맞댈 때
    keymap.set(
        "normalize",
        lua.create_function(|_, keys: String| parse_keys(&keys).map(|v| v.concat()).map_err(rt))?,
    )?;
    // 키맵 목록 (lists_api.rs): list() → { leader, items = { {place, keys, desc} } } (키맵 목록 창),
    // list({ win = 이름 }) → { label, items = { {keys, desc} } }: 지금 모드에서 그 창에만 묶인 키, 숨긴 것 빼고 정의한 차례 (창 도움말)
    {
        let reg = reg.clone();
        keymap.set(
            "list",
            lua.create_function(move |lua, opts: Option<Table>| {
                let win: Option<String> = match &opts {
                    Some(t) => t.get("win")?,
                    None => None,
                };
                let r = reg.borrow();
                let out = lua.create_table()?;
                let items = lua.create_table()?;
                match win {
                    None => {
                        for row in &r.keymap_list {
                            let t = lua.create_table()?;
                            t.set("place", row[0].as_str())?;
                            t.set("keys", row[1].as_str())?;
                            t.set("desc", row[2].as_str())?;
                            items.push(t)?;
                        }
                        out.set("leader", r.leader_name.clone())?;
                    }
                    Some(name) => {
                        // 지금 모드: 키를 누를 때 부른 Lua 함수 안이면 지금 것 (porchr.state()와 같다), 모드가 없으면 빈 이름
                        let mode = lua.globals().get::<Table>("porchr")?.get::<Option<Table>>("_state")?.and_then(|s| s.get::<Option<String>>("mode").ok().flatten()).unwrap_or_default();
                        let w = WinName::lookup(&name);
                        for m in r.maps.iter().filter(|m| m.mode == mode && w.is_some() && m.win == w && !m.hidden && !has_jamo(&m.keys)) {
                            let t = lua.create_table()?;
                            t.set("keys", display_keys(&m.keys))?;
                            t.set("desc", describe(&r, m))?;
                            items.push(t)?;
                        }
                        out.set("label", w.map(|w| w.label().into_owned()).unwrap_or(name))?;
                    }
                }
                out.set("items", items)?;
                Ok(out)
            })?,
        )?;
    }
    // 바닥 안내 줄의 글: 지금 모드에서 지금 창에 묶인 키(창 전용 키가 먼저, "키 설명"), 키를 묶은 플러그인이 없으면 nil
    keymap.set("hints", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_hints"))?)?;
    porchr.set("keymap", keymap)?;

    {
        let reg = reg.clone();
        porchr.set(
            "on",
            lua.create_function(move |lua, (kind, f, opts): (String, Function, Option<Table>)| {
                let shown = opts.map(|o| o.get::<Option<bool>>("shown")).transpose()?.flatten().unwrap_or(false);
                reg.borrow_mut().handlers.push((kind, lua.create_registry_value(f)?, shown));
                Ok(())
            })?,
        )?;
    }
    {
        let reg = reg.clone();
        porchr.set(
            "on_ui",
            lua.create_function(move |lua, (kind, f): (String, Function)| {
                if !UI_KINDS.contains(&kind.as_str()) {
                    return Err(rt(t!("plugin.on_ui_unknown", kind = kind, kinds = UI_KINDS.join(", "))));
                }
                reg.borrow_mut().ui_handlers.push((kind, lua.create_registry_value(f)?));
                Ok(())
            })?,
        )?;
    }
    // 동작: porchr.action(name, args?, fn(ok, 값)?)로 부르고, porchr.action.register(name, fn(ctx), { desc, count })로 등록한다.
    // 플러그인이 등록한 동작이 먼저(뒤에 등록한 것이 이긴다), 그다음 엔진 동작. 엔진 동작은 "부품 동작"만 덮는다
    let action = lua.create_table()?;
    {
        let reg = reg.clone();
        action.set(
            "register",
            lua.create_function(move |lua, (name, f, opts): (String, Function, Option<Table>)| {
                if name.is_empty() || name.starts_with("mode.") {
                    return Err(rt(t!("plugin.unknown_action", name = name)));
                }
                // 인자를 받는 엔진 동작(`ARG_ACTIONS`)도 엔진 것이다: 덮으면 다른 플러그인의 `porchr.action`이 코어로 가지 않는다
                if Action::from_name(&name).is_some() || arg_action(&name).is_some() {
                    return Err(rt(t!("plugin.action_engine_taken", name = name)));
                }
                let desc = opts.as_ref().map(|o| o.get::<Option<String>>("desc")).transpose()?.flatten();
                let count = opts.as_ref().map(|o| o.get::<Option<bool>>("count")).transpose()?.flatten().unwrap_or(true);
                let func = Rc::new(lua.create_registry_value(f)?);
                let mut r = reg.borrow_mut();
                let owner = r.loading;
                let (gone, keep): (Vec<LuaAction>, Vec<LuaAction>) = std::mem::take(&mut r.actions).into_iter().partition(|a| a.name == name);
                r.actions = keep;
                if let Some(i) = owner {
                    r.replaced_actions.extend(gone.into_iter().filter(|a| a.owner != Some(i)));
                }
                r.actions.push(LuaAction { name, func, desc, count, owner });
                r.changed = true;
                r.generation += 1;
                Ok(())
            })?,
        )?;
    }
    // porchr가 맡는 슬래시 명령: porchr.slash.register(name, { action, args?, arg?, desc?, hint?, aliases? })로 알리고 porchr.slash.list()로 읽는다
    // (입력창에서 보낸 글이 그 명령이면 에이전트에 보내지 않고 그 동작을 부른다, slash.rs)
    let slash = lua.create_table()?;
    {
        let reg = reg.clone();
        slash.set(
            "register",
            lua.create_function(move |lua, (name, opts): (String, Table)| {
                let bad = |n: &str| n.is_empty() || n.contains(|c: char| c.is_whitespace() || c == '/');
                let name = name.strip_prefix('/').unwrap_or(&name).to_string();
                if bad(&name) {
                    return Err(rt(t!("plugin.slash_bad_name", name = name)));
                }
                let action: Option<String> = opts.get("action")?;
                let Some(action) = action.filter(|a| !a.is_empty()) else {
                    return Err(rt(t!("plugin.slash_no_action", name = name)));
                };
                let args = match opts.get::<LuaValue>("args")? {
                    LuaValue::Nil => serde_json::Map::new(),
                    v => match lua.from_value::<serde_json::Value>(v)? {
                        serde_json::Value::Object(m) => m,
                        serde_json::Value::Array(a) if a.is_empty() => serde_json::Map::new(),
                        _ => return Err(rt(t!("plugin.slash_bad_args", name = name))),
                    },
                };
                let aliases: Vec<String> = opts.get::<Option<Vec<String>>>("aliases")?.unwrap_or_default().into_iter().map(|a| a.strip_prefix('/').unwrap_or(&a).to_string()).collect();
                if let Some(a) = aliases.iter().find(|a| bad(a)) {
                    return Err(rt(t!("plugin.slash_bad_name", name = a)));
                }
                let cmd = crate::slash::SlashCommand {
                    name,
                    aliases,
                    action,
                    args,
                    arg: opts.get::<Option<String>>("arg")?.filter(|a| !a.is_empty()),
                    desc: opts.get::<Option<String>>("desc")?.unwrap_or_default(),
                    hint: opts.get::<Option<String>>("hint")?.filter(|h| !h.is_empty()),
                };
                let mut r = reg.borrow_mut();
                let owner = r.loading;
                let (gone, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut r.slash).into_iter().partition(|(c, _)| c.name == cmd.name);
                r.slash = keep;
                if let Some(i) = owner {
                    r.replaced_slash.extend(gone.into_iter().filter(|(_, o)| *o != Some(i)));
                }
                r.slash.push((cmd, owner));
                r.changed = true;
                r.generation += 1;
                Ok(())
            })?,
        )?;
    }
    {
        let reg = reg.clone();
        slash.set(
            "list",
            lua.create_function(move |lua, ()| {
                let list: Vec<serde_json::Value> = reg
                    .borrow()
                    .slash
                    .iter()
                    .map(|(c, _)| json!({"name": c.name, "aliases": c.aliases, "action": c.action, "args": c.args, "arg": c.arg, "desc": c.desc, "hint": c.hint}))
                    .collect();
                lua.to_value(&list)
            })?,
        )?;
    }
    porchr.set("slash", slash)?;
    let call = {
        let (reg, cmds) = (reg.clone(), cmds.clone());
        lua.create_function(move |lua, (_, name, args, cb): (LuaValue, String, LuaValue, Option<Function>)| {
            let lua_action = reg.borrow().actions.iter().rev().find(|a| a.name == name).map(|a| a.func.clone());
            if let Some(k) = lua_action {
                // 등록한 동작: 바로 부른다 (ctx.count는 nil)
                let f: Function = lua.registry_value(&k)?;
                let ctx = lua.create_table()?;
                ctx.set("args", args)?;
                let res = f.call::<LuaValue>(ctx);
                return match (res, cb) {
                    (Ok(v), Some(cb)) => cb.call::<()>((true, v)),
                    (Err(e), Some(cb)) => cb.call::<()>((false, e.to_string())),
                    (Ok(_), None) => Ok(()),
                    (Err(e), None) => Err(e),
                };
            }
            let args = match args {
                LuaValue::Nil => None,
                v => Some(lua.from_value::<serde_json::Value>(v)?),
            };
            // 등록한 플러그인이 없는 화면 플러그인 동작(다른 플러그인 것: 트리의 session.rename{id} 등)은 Lua 오류가 아니다: 키·버튼과 같게
            // 알리기만 하고 콜백은 ok = false (일을 쌓아 drain이 한다)
            let screen_missing = screen_plugin_action(&name) && Action::from_name(&name).is_none();
            match &args {
                _ if screen_missing => {}
                Some(_) if arg_action(&name).is_none() => return Err(rt(t!("plugin.action_no_args", name = name))),
                Some(a) => {
                    if let Some(k) = missing_arg(&name, a) {
                        return Err(rt(t!("plugin.action_arg_missing", name = name, arg = k)));
                    }
                }
                // 화면 플러그인이 등록하는 동작 이름이면 그렇다고 (키·버튼으로 누를 때와 같은 글)
                // 인자를 받는 엔진 동작을 인자 없이: 빠진 인자를
                None if Action::from_name(&name).is_none() && missing_arg(&name, &serde_json::Value::Null).is_some() => {
                    let k = missing_arg(&name, &serde_json::Value::Null).unwrap_or_default();
                    return Err(rt(t!("plugin.action_arg_missing", name = name, arg = k)));
                }
                None if Action::from_name(&name).is_none() => return Err(rt(t!("plugin.unknown_action", name = name))),
                None => {}
            }
            let cb = match cb {
                Some(f) => {
                    let mut r = reg.borrow_mut();
                    r.next_cb += 1;
                    let id = r.next_cb;
                    r.callbacks.insert(id, lua.create_registry_value(f)?);
                    Some(id)
                }
                None => None,
            };
            cmds.borrow_mut().push(Cmd::Call { name, args, cb });
            Ok(())
        })?
    };
    let mt = lua.create_table()?;
    mt.set("__call", call)?;
    action.set_metatable(Some(mt));
    porchr.set("action", action)?;
    {
        // 코어에 묻는 읽기: porchr.fetch(name, args?, fn(ok, 값)). 이름은 엔진이 정한다 (FETCH_NAMES)
        let (reg, cmds) = (reg.clone(), cmds.clone());
        porchr.set(
            "fetch",
            lua.create_function(move |lua, (name, args, cb): (String, LuaValue, Function)| {
                if !FETCH_NAMES.contains(&name.as_str()) {
                    return Err(rt(t!("plugin.unknown_fetch", name = name, names = FETCH_NAMES.join(", "))));
                }
                let args = match args {
                    LuaValue::Nil => serde_json::Value::Null,
                    v => lua.from_value::<serde_json::Value>(v)?,
                };
                let mut r = reg.borrow_mut();
                r.next_cb += 1;
                let id = r.next_cb;
                r.callbacks.insert(id, lua.create_registry_value(cb)?);
                cmds.borrow_mut().push(Cmd::Fetch { name, args, cb: id });
                Ok(())
            })?,
        )?;
    }
    // porchr.notify(msg, level)·porchr.notify.history()·porchr.notify.claim(id) (notify_api.rs)
    crate::notify_api::install(lua, &porchr, cmds)?;
    // porchr.fs.realpath·is_dir·dir: 폴더 읽기 (읽기만, fs_api.rs: 폴더 골라 새 세션 창)
    crate::fs_api::install(lua, &porchr)?;
    {
        let cmds = cmds.clone();
        // 데스크톱 알림·벨: 언제·어떤 글로 낼지는 플러그인이, 방법(`[ui] notify`)과 tmux 감싸기는 엔진이
        porchr.set(
            "desktop_notify",
            lua.create_function(move |_, (title, body): (String, Option<String>)| {
                cmds.borrow_mut().push(Cmd::DesktopNotify(title, body.unwrap_or_default()));
                Ok(())
            })?,
        )?;
    }
    {
        let cmds = cmds.clone();
        // 플러그인을 다시 읽는다: 부른 함수가 끝난 뒤 엔진이 켤 때와 같이 찾고 새 Lua 상태로 읽는다 (이 Lua 상태는 버린다:
        // 창·키맵·동작·타이머가 모두 새로). 처음 실행 창에서 조작 플러그인을 고르면 엔진이 같은 길로 다시 읽는다
        porchr.set(
            "reload",
            lua.create_function(move |_, ()| {
                cmds.borrow_mut().push(Cmd::Reload);
                Ok(())
            })?,
        )?;
    }
    porchr.set("lang", lua.create_function(|_, ()| Ok(porchr_client::lang::current().code()))?)?;
    // 읽은 조작 플러그인의 조작 모양 이름 ("nvim" | "normal" | nil: 조작 플러그인 없이 내장 키맵)
    porchr.set("style", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_style"))?)?;
    porchr.set("state", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_state"))?)?;
    porchr.set("sessions", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_sessions"))?)?;
    porchr.set("commands", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_commands"))?)?;
    porchr.set("models", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_models"))?)?;
    // 흐름 (lists_api.rs): flows() → 엔진이 아는 흐름, flow.report(flow_id, index) → 그 단계 보고 파일의 지금 글 | nil, 까닭
    porchr.set("flows", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_flows"))?)?;
    porchr.set("tabs", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_tabs"))?)?;
    {
        let flow = lua.create_table()?;
        flow.set(
            "report",
            lua.create_function(|lua, (flow_id, index): (String, u32)| {
                // 보고 파일 자리는 porchr.flows()의 그 단계 report_path (흐름·단계·보고 파일이 없으면 nil)
                let mut path: Option<String> = None;
                if let Some(flows) = lua.globals().get::<Table>("porchr")?.get::<Option<Table>>("_flows")? {
                    for f in flows.sequence_values::<Table>() {
                        let f = f?;
                        if f.get::<String>("flow_id")? != flow_id {
                            continue;
                        }
                        for s in f.get::<Table>("steps")?.sequence_values::<Table>() {
                            let s = s?;
                            if s.get::<u32>("index")? == index {
                                path = s.get("report_path")?;
                            }
                        }
                    }
                }
                match path {
                    None => Ok((None, None)),
                    Some(p) => match std::fs::read_to_string(&p) {
                        Ok(t) => Ok((Some(t), None)),
                        Err(e) => Ok((None, Some(e.to_string()))),
                    },
                }
            })?,
        )?;
        porchr.set("flow", flow)?;
    }
    // 고르기·글 받기: vim.ui처럼 플러그인이 채우는 자리. 화면 묶음 pickers가 select·input을 놓고, 뒤에 읽은 플러그인이 덮을 수 있다.
    // 엔진은 빈 표만 둔다 (없으면 nil: 부르는 쪽이 알린다)
    porchr.set("ui", lua.create_table()?)?;
    // 지금 세션의 상태 묶음, 에이전트마다 구독 사용량 (status_api.rs)
    porchr.set("status", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_status"))?)?;
    porchr.set("usage", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_usage"))?)?;
    // 에이전트 CLI 상태: 이름 → { agent, command, found, version, login } (agents.rs)
    porchr.set("agents", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_agents"))?)?;
    // 설정 파일 [[pinned]]: { {name, agent, model, effort, permission_mode}, … } 적은 차례 (status_api.rs)
    porchr.set("pinned", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_pinned"))?)?;
    // 대화 글 읽기: turn_of(seq) → 몇 번째 턴(1부터, 첫 턴 앞이거나 아직 받지 않은 seq면 0), current_block() → {seq, text, kind} | nil,
    // jump(seq, session?)·peek(seq): 그 블록으로(다른 세션이면 그 세션의 그 메시지로) / 미리 보기 (goto는 Lua 예약어라 jump)
    let transcript = lua.create_table()?;
    {
        let reg = reg.clone();
        transcript.set(
            "turn_of",
            lua.create_function(move |_, seq: u64| {
                let r = reg.borrow();
                let (starts, last) = &r.turns;
                if seq > *last {
                    return Ok(0);
                }
                Ok(starts.partition_point(|s| *s <= seq))
            })?,
        )?;
    }
    transcript.set("current_block", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_current_block"))?)?;
    {
        let cmds = cmds.clone();
        transcript.set("jump", lua.create_function(move |_, (seq, session): (u64, Option<String>)| {
            cmds.borrow_mut().push(Cmd::Goto(seq, session));
            Ok(())
        })?)?;
    }
    {
        let cmds = cmds.clone();
        transcript.set("peek", lua.create_function(move |_, seq: u64| {
            cmds.borrow_mut().push(Cmd::Peek(seq));
            Ok(())
        })?)?;
    }
    porchr.set("transcript", transcript)?;
    // 레지스터: set(text) (클립보드 옵션이면 시스템 클립보드도, 트리 y)
    let register = lua.create_table()?;
    {
        let cmds = cmds.clone();
        register.set("set", lua.create_function(move |_, text: String| {
            cmds.borrow_mut().push(Cmd::Register(text));
            Ok(())
        })?)?;
    }
    porchr.set("register", register)?;
    crate::panel_api::install(lua, &porchr, panels, cmds)?;
    crate::look_api::install(lua, &porchr, panels, cmds)?;
    lua.globals().set("porchr", porchr)?;
    Ok(())
}

/// 입력창 normal·visual에서 묶이지 않은 기본 키: 화살표·Home·End는 이동, Del은 `x`, BS는 `h` (vim과 같다).
/// 글을 고치는 다른 기본 키(줄바꿈, 단어 지우기 등)는 먹지 않는다
fn normal_fallback(a: Action) -> Option<Action> {
    Some(match a {
        Action::Left | Action::Backspace => Action::Motion(Motion::Left),
        Action::Right => Action::Motion(Motion::Right),
        // ↑ ↓도 `k` `j`처럼 숫자가 없으면 화면 줄 (LazyVim)
        Action::Up => Action::Motion(Motion::DisplayUp),
        Action::Down => Action::Motion(Motion::DisplayDown),
        Action::Home => Action::Motion(Motion::LineStart),
        Action::End => Action::Motion(Motion::LineEnd),
        // Alt+→: 단어 끝 뒤는 줄 끝 너머일 수 있어 normal에서는 끝 글자로 돌아와 걸린다. normal·visual·대화 창에서는 `e`
        Action::Motion(Motion::WordEndAfter) => Action::Motion(Motion::WordEnd),
        Action::Delete => Action::Edit(EditCmd::DeleteChar),
        Action::Newline | Action::DeleteWordBack | Action::ClearInput => return None,
        a => a,
    })
}

/// 키 하나를 vim 표기로: "j", "G", "<Space>", "<CR>", "<Esc>", "<C-d>", "<A-CR>", "<S-Tab>"
pub fn key_token(k: &KeyEvent) -> String {
    let c = k.modifiers.contains(KeyModifiers::CONTROL);
    let a = k.modifiers.contains(KeyModifiers::ALT);
    let s = k.modifiers.contains(KeyModifiers::SHIFT);
    let name = match k.code {
        KeyCode::Char(' ') => "Space".to_string(),
        KeyCode::Char(ch) if !c && !a => return ch.to_string(),
        KeyCode::Char(ch) => ch.to_lowercase().to_string(),
        KeyCode::Enter => "CR".into(),
        KeyCode::Esc => "Esc".into(),
        KeyCode::Tab => "Tab".into(),
        KeyCode::BackTab => return compose(c, a, true, "Tab"),
        KeyCode::Backspace => "BS".into(),
        KeyCode::Up => "Up".into(),
        KeyCode::Down => "Down".into(),
        KeyCode::Left => "Left".into(),
        KeyCode::Right => "Right".into(),
        KeyCode::Home => "Home".into(),
        KeyCode::End => "End".into(),
        KeyCode::PageUp => "PageUp".into(),
        KeyCode::PageDown => "PageDown".into(),
        KeyCode::Delete => "Del".into(),
        KeyCode::Insert => "Insert".into(),
        _ => "?".into(),
    };
    compose(c, a, s && name.chars().count() > 1, &name)
}

fn compose(c: bool, a: bool, s: bool, name: &str) -> String {
    let mut m = String::new();
    if c {
        m.push_str("C-");
    }
    if a {
        m.push_str("A-");
    }
    if s {
        m.push_str("S-");
    }
    format!("<{m}{name}>")
}

/// "gg" → ["g","g"], "<leader>c" → ["<leader>","c"], "<c-d>" → ["<C-d>"], " " → ["<Space>"]
pub fn parse_keys(s: &str) -> Result<Vec<String>, String> {
    let mut out = vec![];
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '<' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == '>') {
                let inner: String = chars[i + 1..i + 1 + end].iter().collect();
                if !inner.is_empty() {
                    out.push(normalize_named(&inner)?);
                    i += end + 2;
                    continue;
                }
            }
        }
        out.push(if ch == ' ' { "<Space>".into() } else { ch.to_string() });
        i += 1;
    }
    Ok(out)
}

fn normalize_named(inner: &str) -> Result<String, String> {
    if inner.eq_ignore_ascii_case("leader") {
        return Ok("<leader>".into());
    }
    // `<` 글자 (nvim 키 표기 `<lt>`)
    if inner.eq_ignore_ascii_case("lt") {
        return Ok("<".into());
    }
    let parts: Vec<&str> = inner.split('-').collect();
    let (mods, key) = parts.split_at(parts.len() - 1);
    let (mut c, mut a, mut s) = (false, false, false);
    for m in mods {
        match m.to_ascii_lowercase().as_str() {
            "c" => c = true,
            "a" | "m" => a = true,
            "s" => s = true,
            other => return Err(t!("plugin.unknown_modifier", name = other, key = inner).into_owned()),
        }
    }
    let key = key[0];
    let name = match key.to_ascii_lowercase().as_str() {
        "cr" | "enter" | "return" => "CR".to_string(),
        "esc" => "Esc".into(),
        "space" => "Space".into(),
        "tab" => "Tab".into(),
        "bs" | "backspace" => "BS".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        "del" | "delete" => "Del".into(),
        "insert" | "ins" => "Insert".into(),
        _ if key.chars().count() == 1 => {
            let ch = key.chars().next().expect("한 글자");
            if !c && !a {
                return Ok(if s { ch.to_uppercase().to_string() } else { ch.to_string() });
            }
            return Ok(compose(c, a, false, &ch.to_lowercase().to_string()));
        }
        _ => return Err(t!("plugin.unknown_key", key = inner).into_owned()),
    };
    Ok(compose(c, a, s, &name))
}

/// 묶음 하나의 설명: desc, 없으면 동작 이름표 (등록한 동작의 desc, 엔진 동작의 이름표, 모드 이름표)
fn describe(r: &Registry, m: &Mapping) -> String {
    m.desc.clone().unwrap_or_else(|| match &m.binding {
        Binding::Action(n) => match r.actions.iter().rev().find(|a| &a.name == n) {
            Some(a) => a.desc.clone().unwrap_or_else(|| n.clone()),
            None => Action::from_name(n).map(|a| a.label().to_string()).unwrap_or_else(|| n.clone()),
        },
        Binding::Mode(name) => r.modes.iter().find(|x| &x.name == name).map(|x| x.label.clone()).unwrap_or_else(|| name.clone()),
        Binding::Lua(_) => t!("plugin.lua_function").into_owned(),
    })
}

/// 키에 한글 자모(ㄱ·ㅑ …)가 들었나: 떠 있는 창 키는 엔진의 한글 키 바꾸기(`hangul_keys`)를 거치지 않아 플러그인이 한글 상태용 자모 키를
/// 영문 키와 따로 묶는다. 키맵 목록·창 도움말·바닥 안내에는 영문 키만 보인다 (자모 키는 그대로 먹는다)
fn has_jamo(keys: &[String]) -> bool {
    keys.iter().flat_map(|k| k.chars()).any(|c| matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3131}'..='\u{318E}' | '\u{A960}'..='\u{A97F}' | '\u{D7B0}'..='\u{D7FF}'))
}

/// 안내에 보여 줄 키 표기: "<leader>c" → "<leader>c" (LazyVim 문서처럼, leader가 무엇인지는 키맵 목록 제목에), "<C-d>" → "Ctrl+d",
/// "<CR>" → "Enter", "<Space>"(진짜 Space 키) → "Space"
fn display_keys(keys: &[String]) -> String {
    // `<` 글자 하나(`<lt>`로 묶은 것)는 이름 붙은 키가 아니다
    let named = |k: &str| k.len() > 2 && k.starts_with('<') && k.ends_with('>');
    let mut out = String::new();
    for (i, k) in keys.iter().enumerate() {
        let d = key_name(k);
        let after_leader = i > 0 && keys[i - 1] == "<leader>";
        if i > 0 && !after_leader && (d.chars().count() > 1 || out.chars().last().is_some_and(|_| named(&keys[i - 1]))) {
            out.push(' ');
        }
        out.push_str(&d);
    }
    out
}

/// 키 하나의 이름 (`display_keys`). leader 자체를 보일 때(키맵 목록 제목)도 쓴다
fn key_name(k: &str) -> String {
    let named = |k: &str| k.len() > 2 && k.starts_with('<') && k.ends_with('>');
    match k {
        "<leader>" => "<leader>".into(),
        "<Space>" => "Space".into(),
        "<CR>" => "Enter".into(),
        "<Esc>" => "Esc".into(),
        _ if named(k) && k.starts_with("<C-") => format!("Ctrl+{}", &k[3..k.len() - 1]),
        _ if named(k) && k.starts_with("<A-") => format!("Alt+{}", &k[3..k.len() - 1]),
        _ if named(k) => k[1..k.len() - 1].to_string(),
        _ => k.to_string(),
    }
}

/// 두벌식 자판에서 한글 자모 → 같은 자리의 영문 키 (입력을 받지 않는 모드에서만 쓴다).
/// 한계: Shift가 사라지는 자리가 있다 (G와 g가 둘 다 ㅎ). 조합 중이라 늦게 오는 글자는 여기서 못 푼다.
/// Ctrl과 같이 온 자모는 모드와 상관없이 앞에서 이미 바꿨다 (`termkeys::normalize`)
fn hangul_to_qwerty(tok: &str) -> String {
    let mut it = tok.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => crate::termkeys::qwerty_of(c).map(|q| q.to_string()).unwrap_or_else(|| tok.to_string()),
        _ => tok.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 시험 화면 크기 (배치 함수가 받는다)
    const TEST_SCREEN: ratatui::layout::Rect = ratatui::layout::Rect { x: 0, y: 0, width: 100, height: 30 };
    use crate::model::tests::fixture;
    use std::path::PathBuf;

    /// 기본 플러그인은 옆 저장소(묶음 폴더의 porchr-nvim)에 있다. 다른 곳이면 PORCHR_NVIM_DIR로 알려 준다
    pub(crate) fn nvim_dir() -> PathBuf {
        match std::env::var_os("PORCHR_NVIM_DIR") {
            Some(d) => PathBuf::from(d),
            None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-nvim")),
        }
    }
    fn nvim() -> PluginHost {
        let entry = nvim_dir().join("init.lua");
        assert!(entry.is_file(), "porchr-nvim이 없다: {} (PORCHR_NVIM_DIR로 위치를 알려 준다)", entry.display());
        PluginHost::load(&[PluginSource::new("porchr-nvim", entry)]).expect("porchr-nvim을 읽어야 한다")
    }
    /// 옆 저장소 porchr-code(화면 묶음) 폴더 (`PORCHR_CODE_DIR`로 다른 곳)
    pub(crate) fn code_dir() -> PathBuf {
        match std::env::var_os("PORCHR_CODE_DIR") {
            Some(d) => PathBuf::from(d),
            None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-code")),
        }
    }
    /// 찾기(discover.rs)대로 읽을 플러그인: 조작 플러그인 porchr-nvim(`nvim`이 true면) → 화면 묶음 porchr-code
    pub(crate) fn screen_sources(nvim: bool) -> Vec<PluginSource> {
        let cli = if nvim { vec![nvim_dir()] } else { vec![] };
        let code = code_dir();
        let missing = code.join("없는-설정.toml");
        let found = crate::discover::discover(&crate::discover::Request { no_plugins: false, no_keymap: !nvim, cli: &cli, screen: Some(&code), config: &missing, plugins_dirs: &[] });
        assert!(found.notices.is_empty(), "{:?}", found.notices);
        found.plugins
    }
    /// 시험 플러그인과 그 파일의 폴더 (시험이 지나면 지운다, 실패하면 남긴다). PluginHost처럼 쓴다
    pub(crate) struct Loaded {
        pub(crate) host: PluginHost,
        _dir: crate::testdir::TestDir,
    }
    impl std::ops::Deref for Loaded {
        type Target = PluginHost;
        fn deref(&self) -> &PluginHost {
            &self.host
        }
    }
    impl std::ops::DerefMut for Loaded {
        fn deref_mut(&mut self) -> &mut PluginHost {
            &mut self.host
        }
    }
    pub(crate) fn plugin_src(src: &str) -> Result<Loaded> {
        let dir = crate::testdir::TestDir::new("plugin-test");
        let p = dir.join("p.lua");
        std::fs::write(&p, src).unwrap();
        PluginHost::load(&[PluginSource::new("시험", p)]).map(|host| Loaded { host, _dir: dir })
    }
    /// 플러그인을 다시 읽으면(`porchr.reload()`: 옛 Lua 상태를 버린다) 옛 상태가 낸 소리를 끈다
    #[test]
    fn reload_stops_sounds_of_the_old_plugins() {
        let dir = crate::testdir::TestDir::new("plugin-sound-reload");
        let pidfile = dir.join("pid");
        let fake = dir.join("fake-afplay");
        std::fs::write(&fake, format!("#!/bin/sh\necho $$ > '{}'\nexec sleep 30\n", pidfile.display())).unwrap();
        std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(dir.join("beep.wav"), b"RIFF").unwrap();
        let mut h = plugin_src("").unwrap();
        *h.sounds.borrow_mut() = crate::sound::Sounds::with_player(Some(crate::sound::Player { name: "afplay", program: fake }));
        let wav = dir.join("beep.wav").to_string_lossy().into_owned();
        h.lua.load(format!("assert(porchr.sound.play('{wav}'))")).exec().unwrap();
        let mut pid = None;
        for _ in 0..100 {
            pid = std::fs::read_to_string(&pidfile).ok().and_then(|s| s.trim().parse::<i32>().ok());
            if pid.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let pid = pid.expect("소리 명령이 떴다");
        // SAFETY: 신호 0은 있는지만 본다
        let alive = || unsafe { libc::kill(pid, 0) } == 0;
        assert!(alive());
        // 다시 읽기 (app.rs `replace_plugin`: 옛 호스트를 버린다)
        drop(h);
        let mut gone = false;
        for _ in 0..100 {
            if !alive() {
                gone = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(gone, "옛 Lua 상태가 낸 소리는 꺼진다");
    }

    fn press(h: &mut PluginHost, st: &mut UiState, keys: &str) -> Vec<Effect> {
        let mut effects = vec![];
        for tok in parse_keys(keys).unwrap() {
            let ev = match tok.as_str() {
                "<Esc>" => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                "<CR>" => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                "<Space>" | "<leader>" => KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
                "<Tab>" => KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE),
                "<S-Tab>" => KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
                "<BS>" => KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
                "<Up>" => KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
                "<Down>" => KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
                "<C-Space>" => KeyEvent::new(KeyCode::Char(' '), KeyModifiers::CONTROL),
                t if t.starts_with("<C-") => KeyEvent::new(KeyCode::Char(t.chars().nth(3).unwrap()), KeyModifiers::CONTROL),
                t if t.starts_with("<A-") => KeyEvent::new(KeyCode::Char(t.chars().nth(3).unwrap()), KeyModifiers::ALT),
                t => KeyEvent::new(KeyCode::Char(t.chars().next().unwrap()), KeyModifiers::NONE),
            };
            // app.rs와 같은 순서: 떠 있는 창(고르기·목록), 답 창, 그다음 플러그인. 키 뒤에 자동완성을 다시 거른다
            if let Some(e) = st.overlay_key(&ev) {
                effects.extend(e);
            } else {
                match st.ask_key(&ev) {
                    Some(e) => effects.extend(e),
                    None => effects.extend(h.on_key(&ev, st)),
                }
            }
            st.completion_refresh();
        }
        effects
    }
    fn state() -> UiState {
        let mut st = UiState::new("s".into(), "/".into(), None);
        for ev in fixture("permission") {
            st.apply_event(&ev);
        }
        st
    }

    #[test]
    fn key_notation() {
        assert_eq!(parse_keys("gg").unwrap(), vec!["g", "g"]);
        assert_eq!(parse_keys("<leader>c").unwrap(), vec!["<leader>", "c"]);
        assert_eq!(parse_keys("<c-d><ESC><cr> ").unwrap(), vec!["<C-d>", "<Esc>", "<CR>", "<Space>"]);
        assert_eq!(parse_keys("<S-g>").unwrap(), vec!["G"]);
        assert!(parse_keys("<X-y>").is_err());
        let k = |c, m| key_token(&KeyEvent::new(c, m));
        assert_eq!(k(KeyCode::Char('G'), KeyModifiers::SHIFT), "G");
        assert_eq!(k(KeyCode::Char('d'), KeyModifiers::CONTROL), "<C-d>");
        assert_eq!(k(KeyCode::Enter, KeyModifiers::ALT), "<A-CR>");
        assert_eq!(k(KeyCode::Char(' '), KeyModifiers::NONE), "<Space>");
        assert_eq!(display_keys(&parse_keys("<leader>c").unwrap()), "<leader>c");
        assert_eq!(display_keys(&parse_keys("<leader>ap").unwrap()), "<leader>ap");
        assert_eq!(display_keys(&parse_keys("gg").unwrap()), "gg");
        assert_eq!(display_keys(&parse_keys("<C-d>").unwrap()), "Ctrl+d");
        assert_eq!(display_keys(&parse_keys("<Space>x").unwrap()), "Space x", "진짜 Space 키는 그대로");
        assert_eq!(key_name("<Space>"), "Space");
        assert_eq!(key_name(","), ",");
    }

    #[test]
    fn nvim_modes_and_navigation() {
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        assert_eq!(st.mode_label.as_deref(), Some("NORMAL"));
        assert_eq!(st.focus, WinName::INPUT, "NORMAL은 창을 옮기지 않는다: 입력창에서 시작한다");
        assert_eq!(st.cursor_shape, CursorShape::Block);
        press(&mut h, &mut st, "<C-k>");
        assert_eq!(st.focus, WinName::TRANSCRIPT, "Ctrl+k 위 창(대화)");
        let last = st.transcript.items.len() - 1;
        assert_eq!(st.selected, last);
        // 그리기 전(본문 버퍼가 없을 때)에도 [[ ]]는 블록을 옮긴다. 글자 커서 이동({ } 문단 포함)은 nvim_transcript_body
        press(&mut h, &mut st, "[[");
        assert_eq!(st.selected, last - 1);
        press(&mut h, &mut st, "xqw");
        assert!(st.input.is_empty(), "normal에서는 글자를 넣지 않는다");
        st.selected = 3;
        press(&mut h, &mut st, "g]]");
        assert_eq!(st.selected, 4, "맞는 묶음이 없으면 마지막 키(])를 혼자 다시 처리한다");
        press(&mut h, &mut st, "z[[");
        assert_eq!(st.selected, 3, "za의 앞부분 z 다음의 [도 사라지지 않는다");
        press(&mut h, &mut st, "op");
        assert_eq!(st.mode_label.as_deref(), Some("NORMAL"), "본문에서 o·p는 아무것도 하지 않는다 (i a I A는 입력창으로: nvim_i_a_in_the_transcript_and_a_canvas_go_to_the_input)");
        press(&mut h, &mut st, "<C-j>");
        assert_eq!(st.focus, WinName::INPUT, "Ctrl+j 아래 창(입력창)");
        press(&mut h, &mut st, "jk<CR>");
        assert_eq!(st.selected, 3, "입력창에서 블록 동작은 대화를 건드리지 않는다");
        press(&mut h, &mut st, "i");
        assert_eq!((st.mode_label.as_deref(), st.focus, st.cursor_shape), (Some("INSERT"), WinName::INPUT, CursorShape::Bar));
        press(&mut h, &mut st, "hello ㅓ!");
        h.on_key(&KeyEvent::new(KeyCode::Char('h'), KeyModifiers::CONTROL), &mut st);
        assert_eq!(st.input.text(), "hello ㅓ", "insert에서는 한글 자모도 글자 그대로, Ctrl+h는 지우기");
        assert!(press(&mut h, &mut st, "<C-k>").is_empty() && st.focus == WinName::INPUT, "INSERT에서 Ctrl+k는 창 이동이 아니다");
        let e = press(&mut h, &mut st, "<CR>");
        assert_eq!(e, vec![Effect::Prompt("hello ㅓ".into())]);
        press(&mut h, &mut st, "<Esc>");
        assert_eq!((st.mode_label.as_deref(), st.focus), (Some("NORMAL"), WinName::INPUT), "Esc 뒤에도 입력창에 남는다");
        press(&mut h, &mut st, "i");
        assert!(press(&mut h, &mut st, "<C-c>").is_empty());
        assert_eq!((st.mode_label.as_deref(), st.focus), (Some("NORMAL"), WinName::INPUT), "INSERT의 Ctrl+C도 NORMAL로");
        assert_eq!(st.input.text(), "hello ㅓ", "쓰던 글은 그대로");
        assert_eq!(press(&mut h, &mut st, "<CR>"), vec![Effect::Prompt("hello ㅓ".into())], "입력창 normal에서 Enter는 보내기");
    }

    /// 입력창 글과 커서 (`|`)
    fn shown(st: &UiState) -> String {
        let (t, c) = (st.input.text(), st.input.cursor());
        format!("{}|{}", &t[..c], &t[c..])
    }

    #[test]
    fn nvim_vim_editing_in_input() {
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        press(&mut h, &mut st, "ifoo bar baz<Esc>");
        assert_eq!(shown(&st), "foo bar ba|z", "INSERT에서 나오면 커서는 한 칸 왼쪽");
        press(&mut h, &mut st, "0w");
        assert_eq!(shown(&st), "foo |bar baz");
        assert_eq!(press(&mut h, &mut st, "dw"), vec![Effect::Copy("bar ".into())], "y d c x는 클립보드에도 (unnamedplus)");
        assert_eq!(shown(&st), "foo |baz");
        press(&mut h, &mut st, "u");
        assert_eq!(st.input.text(), "foo bar baz");
        press(&mut h, &mut st, "<C-r>");
        assert_eq!(st.input.text(), "foo baz");
        press(&mut h, &mut st, "u");
        // 연산자 대기: showcmd, 숫자 접두를 곱한다, Esc는 그만두기
        press(&mut h, &mut st, "0d");
        assert_eq!(st.showcmd.as_deref(), Some("d"));
        press(&mut h, &mut st, "2");
        assert_eq!(st.showcmd.as_deref(), Some("d2"));
        press(&mut h, &mut st, "<Esc>");
        assert_eq!((st.showcmd.as_deref(), st.input.text()), (None, "foo bar baz"), "Esc는 연산자를 그만둔다");
        press(&mut h, &mut st, "d2w");
        assert_eq!(shown(&st), "|baz");
        press(&mut h, &mut st, "u0");
        press(&mut h, &mut st, "2dw");
        assert_eq!(st.input.text(), "baz", "2dw = d2w");
        press(&mut h, &mut st, "u");
        // 바꾸기: ciw는 INSERT로, 실행 취소는 한 번에
        press(&mut h, &mut st, "0wciwqux<Esc>");
        assert_eq!((st.input.text(), st.mode_label.as_deref()), ("foo qux baz", Some("NORMAL")));
        press(&mut h, &mut st, "u");
        assert_eq!(st.input.text(), "foo bar baz", "ciw + 입력이 실행 취소 한 번");
        press(&mut h, &mut st, "cwX<Esc>");
        assert_eq!(st.input.text(), "foo X baz", "cw는 ce처럼 뒤 공백을 남긴다");
        press(&mut h, &mut st, "u");
        // 줄 단위: yy p, dd, 숫자 접두
        press(&mut h, &mut st, "yyp");
        assert_eq!(shown(&st), "foo bar baz\n|foo bar baz");
        press(&mut h, &mut st, "dd");
        assert_eq!(shown(&st), "|foo bar baz");
        press(&mut h, &mut st, "yy3p");
        assert_eq!(crate::edit::line_count(st.input.text()), 4);
        press(&mut h, &mut st, "gg2dd");
        assert_eq!(crate::edit::line_count(st.input.text()), 2);
        press(&mut h, &mut st, "Gdgg");
        assert_eq!(st.input.text(), "", "dgg는 끝 줄부터 첫 줄까지");
        // x X D C, 숫자 10은 0까지 센다
        press(&mut h, &mut st, "iabcdefghijklmn<Esc>0");
        press(&mut h, &mut st, "10l");
        assert_eq!(shown(&st), "abcdefghij|klmn");
        press(&mut h, &mut st, "2xX");
        assert_eq!(shown(&st), "abcdefghi|mn");
        press(&mut h, &mut st, "D");
        assert_eq!(shown(&st), "abcdefgh|i");
        press(&mut h, &mut st, "0lCZ<Esc>");
        assert_eq!(st.input.text(), "aZ");
        // a A I o O
        press(&mut h, &mut st, "0a1<Esc>");
        assert_eq!(st.input.text(), "a1Z");
        press(&mut h, &mut st, "I[<Esc>A]<Esc>");
        assert_eq!(st.input.text(), "[a1Z]");
        press(&mut h, &mut st, "onext<Esc>Oprev<Esc>");
        assert_eq!(st.input.text(), "[a1Z]\nprev\nnext");
        press(&mut h, &mut st, "u");
        assert_eq!(st.input.text(), "[a1Z]\nnext", "O + 입력이 실행 취소 한 번");
        // visual: 고른 범위에 연산자, 끝나면 NORMAL. Enter는 보내지 않는다
        press(&mut h, &mut st, "gg0vll");
        assert_eq!((st.mode_label.as_deref(), st.input.visual_range()), (Some("VISUAL"), Some((0, 3, false))));
        assert!(press(&mut h, &mut st, "<CR>").is_empty(), "visual에서 Enter는 보내지 않는다");
        assert_eq!(press(&mut h, &mut st, "y"), vec![Effect::Copy("[a1".into())]);
        assert_eq!((st.mode_label.as_deref(), st.input.visual()), (Some("NORMAL"), None));
        press(&mut h, &mut st, "Vjd");
        assert_eq!(st.input.text(), "", "V로 두 줄을 골라 지운다");
        press(&mut h, &mut st, "P");
        assert_eq!(st.input.text(), "[a1Z]\nnext\n", "줄 단위 붙이기 (빈 버퍼에 P)");
        press(&mut h, &mut st, "ggvlc");
        assert_eq!(st.mode_label.as_deref(), Some("INSERT"), "visual c는 INSERT로");
        press(&mut h, &mut st, "<Esc>u");
        assert_eq!(st.input.text(), "[a1Z]\nnext\n");
        press(&mut h, &mut st, "wviwd");
        assert_eq!(st.input.text(), "[]\nnext\n", "viw는 단어를 고른다");
        // 한글 상태: ㅇㅇ = dd, ㅕ = u
        press(&mut h, &mut st, "ggㅇㅇ");
        assert_eq!(st.input.text(), "next\n");
        press(&mut h, &mut st, "ㅕ");
        assert_eq!(st.input.text(), "[]\nnext\n");
        // 대화 창에서는 편집 키가 입력창을 건드리지 않는다 (본문은 읽기 전용. i a I A는 입력창으로 간다)
        press(&mut h, &mut st, "<C-k>ddxpuo");
        assert_eq!((st.focus, st.input.text(), st.mode_label.as_deref()), (WinName::TRANSCRIPT, "[]\nnext\n", Some("NORMAL")));
        // 보내면 실행 취소 기록도 비운다
        press(&mut h, &mut st, "<C-j>");
        st.input.clear();
        press(&mut h, &mut st, "u");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("되돌릴 것이 없다")));
    }

    /// 대화 창의 읽기 전용 버퍼: 글자 커서, 화면 줄 j k, 블록 { }, 복사 y·V·v, 블록 원문 Y, 읽기 전용
    #[test]
    fn nvim_transcript_body() {
        use crate::model::Item;
        let mut h = nvim();
        let mut st = UiState::new("s".into(), "/".into(), None);
        let md = "첫 문단은 화면 폭보다 길어서 다음 화면 줄로 감긴다. 그래도 복사하면 한 줄로 들어간다 lorem ipsum dolor\n\n- 하나\n- 둘\n\n```sh\nls -la\n```";
        st.transcript.items = crate::tracked::TrackedVec::from(vec![
            Item::User { text: "질문".into(), message_id: None, images: vec![] },
            Item::Agent { text: md.into(), message_id: None, open: false },
            Item::TurnEnd { stop_reason: "end_turn".into(), is_error: false, errors: vec![], collapsed: true, took_ms: None, at_ms: None },
        ]);
        h.start(&mut st);
        crate::view::screen(&mut st, 60, 30);
        let at = |st: &UiState| st.body.text()[st.body.cursor()..].to_string();
        let row = |st: &UiState| st.body.row_of(st.body.cursor());
        let row_starting = |st: &UiState, s: &str| st.body.rows.iter().position(|r| st.body.text()[r.start..].starts_with(s)).unwrap();
        press(&mut h, &mut st, "<C-k>");
        assert!(at(&st).starts_with("턴 끝 (end_turn)"), "들어가면 맨 아래 줄 (화면 묶음 없이: 엔진의 최소 턴 끝 줄): {}", at(&st));
        assert_eq!(st.selected, 2);
        press(&mut h, &mut st, "[[");
        assert!(at(&st).starts_with("첫 문단") && st.selected == 1, "[[는 앞 블록 처음");
        let scr = crate::view::screen(&mut st, 60, 30);
        assert!(scr.contains("▌ 첫 문단"), "커서가 있는 블록에 ▌\n{scr}");
        // yy: 화면에서 감긴 문단도 한 줄로 (시스템 클립보드에도)
        let first = "첫 문단은 화면 폭보다 길어서 다음 화면 줄로 감긴다. 그래도 복사하면 한 줄로 들어간다 lorem ipsum dolor";
        assert_eq!(press(&mut h, &mut st, "yy"), vec![Effect::Copy(format!("{first}\n"))]);
        assert!(st.body.flash.is_some(), "복사한 곳을 잠깐 칠한다");
        // j는 화면 줄: 같은 문단의 감긴 둘째 화면 줄
        let r0 = row(&st);
        press(&mut h, &mut st, "j");
        assert_eq!((row(&st), st.selected), (r0 + 1, 1));
        assert!(first.contains(at(&st).split('\n').next().unwrap()), "감긴 문단 안");
        // 목록 표시는 글로 남는다, 코드 막대는 장식이라 빠진다
        let list = row_starting(&st, "• 하나");
        press(&mut h, &mut st, &format!("gg{list}j"));
        assert_eq!(press(&mut h, &mut st, "Vjy"), vec![Effect::Copy("• 하나\n• 둘\n".into())]);
        assert_eq!(st.mode_label.as_deref(), Some("NORMAL"), "visual y 뒤 NORMAL");
        let code = row_starting(&st, "ls -la");
        press(&mut h, &mut st, &format!("gg{code}j"));
        assert_eq!(press(&mut h, &mut st, "yy"), vec![Effect::Copy("ls -la\n".into())]);
        assert_eq!(press(&mut h, &mut st, "wye"), vec![Effect::Copy("-la".into())], "w e: 단어 이동과 y + 이동 (-는 따로 한 단어, vim과 같다)");
        assert_eq!(press(&mut h, &mut st, "0viwy"), vec![Effect::Copy("ls".into())]);
        // 읽기 전용: visual의 d는 아무것도 하지 않고 고르기도 남는다. o p x u도 (i a I A는 입력창으로 간다: 아래 시험)
        press(&mut h, &mut st, "vd");
        assert_eq!(st.mode_label.as_deref(), Some("VISUAL"));
        press(&mut h, &mut st, "<Esc>opxu");
        assert_eq!((st.mode_label.as_deref(), st.focus), (Some("NORMAL"), WinName::TRANSCRIPT));
        assert!(st.input.is_empty() && st.notice.is_none(), "본문에서 u는 '되돌릴 것이 없다'도 띄우지 않는다");
        // Y: 블록 원문 (Markdown 그대로)
        let e = press(&mut h, &mut st, "Y");
        assert_eq!(e, vec![Effect::Copy(format!("{md}\n"))]);
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("블록 원문")));
        // ]] 다음 블록, 숫자 접두 2[[
        press(&mut h, &mut st, "]]");
        assert_eq!(st.selected, 2);
        press(&mut h, &mut st, "2[[");
        assert_eq!(st.selected, 0);
        // visual에서 ]]는 고른 범위를 블록 단위로 늘린다
        press(&mut h, &mut st, "v]]");
        assert!(st.body.visual_range().is_some_and(|(a, b, _)| a == 0 && st.body.text()[a..b].contains("질문\n\n첫")));
        press(&mut h, &mut st, "<Esc>");
        // { }는 vim 문단: 블록 사이 빈 줄과 블록 안 빈 줄(에이전트 글의 문단 사이)에 선다. 뛰기라 ''로 돌아온다
        let empty_line = |st: &UiState| st.body.text()[st.body.cursor()..].starts_with('\n');
        press(&mut h, &mut st, "gg}");
        assert!(empty_line(&st) && at(&st).starts_with("\n첫 문단") && st.selected == 0, "}}: 블록 사이 빈 줄 (앞 블록에 든다): {:?}", at(&st));
        press(&mut h, &mut st, "}");
        assert!(empty_line(&st) && at(&st).starts_with("\n• 하나") && st.selected == 1, "}}: 블록 안 빈 줄 (문단 사이): {:?}", at(&st));
        let mid = st.body.cursor();
        press(&mut h, &mut st, "{");
        assert!(at(&st).starts_with("\n첫 문단"), "{{: 앞 빈 줄 (블록 사이): {:?}", at(&st));
        press(&mut h, &mut st, "''");
        assert_eq!(st.body.cursor(), mid, "''는 {{ 앞 자리 (문단 이동도 뛰기)");
        press(&mut h, &mut st, "2{");
        assert_eq!(st.body.cursor(), 0, "숫자 접두, 더 없으면 글 처음");
        // 연산자 뒤에서도 이동이다 (전에는 }}가 블록 동작이라 y}}가 아무것도 하지 않았다)
        press(&mut h, &mut st, "]]");
        assert_eq!(press(&mut h, &mut st, "y}"), vec![Effect::Copy(format!("{first}\n"))], "y}}: 문단 끝까지 (줄 처음에서 빈 줄 앞까지는 줄 단위)");
        // 글이 바뀌어도(스트리밍) 커서는 같은 글자에
        press(&mut h, &mut st, "w");
        let before = at(&st);
        if let Item::Agent { text, .. } = &mut st.transcript.items[1] {
            text.push_str("\n\n더 온 글");
        }
        crate::view::screen(&mut st, 60, 30);
        let head = |t: &str| t.chars().take(12).collect::<String>();
        assert_eq!(head(&at(&st)), head(&before), "글이 늘어도 같은 글자에 남는다");
        assert!(before.starts_with("문단은"), "{before}");
    }

    /// zO 전부 펴기, zc 한 단계 접기, za는 접힘 ↔ 30줄. 찾기는 전부 펴고, 그만두면 펴기 전 단계로
    #[test]
    fn nvim_full_fold_keys() {
        use crate::model::{Item, ToolItem};
        let mut h = nvim();
        let mut st = UiState::new("s".into(), "/".into(), None);
        let mut t = ToolItem::new("t1".into(), "Bash".into());
        t.name = Some("Bash".into());
        t.status = porchr_proto::ToolCallStatus::Completed;
        t.raw_input = Some(json!({"command": "seq 40", "description": "숫자"}));
        t.output = Some((1..=40).map(|i| format!("n{i}\n")).collect());
        st.transcript.items = crate::tracked::TrackedVec::from(vec![Item::User { text: "질문".into(), message_id: None, images: vec![] }, Item::Tool(t)]);
        h.start(&mut st);
        crate::view::screen(&mut st, 60, 80);
        press(&mut h, &mut st, "<C-k>G");
        assert_eq!(st.selected, 1);
        let fold = |st: &UiState| (st.transcript.items[1].collapsed(), st.transcript.items[1].fully_open());
        press(&mut h, &mut st, "zO");
        assert_eq!(fold(&st), (false, true), "zO: 전부");
        press(&mut h, &mut st, "zc");
        assert_eq!(fold(&st), (false, false), "zc: 30줄");
        press(&mut h, &mut st, "zc");
        assert_eq!(fold(&st), (true, false), "zc: 접힘");
        press(&mut h, &mut st, "za");
        assert_eq!(fold(&st), (false, false), "za: 30줄");
        // 31줄 뒤는 30줄 단계에 없다 → 찾으면 전부 펴고, 그만두면 30줄로 되돌린다
        crate::view::screen(&mut st, 60, 80);
        press(&mut h, &mut st, "gg/n40");
        assert_eq!(fold(&st), (false, true), "찾는 동안 전부 편다");
        press(&mut h, &mut st, "<Esc>");
        assert_eq!(fold(&st), (false, false), "그만두면 펴기 전 단계(30줄)로");
    }

    /// 글자·자리 정보와 주소 열기: ga g8 g Ctrl+g gx
    #[test]
    fn nvim_char_info_and_open() {
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        press(&mut h, &mut st, "ia가 https://example.com/a?b=1, 끝<Esc>0l");
        let notice = |st: &UiState| st.notice.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
        press(&mut h, &mut st, "ga");
        assert_eq!(notice(&st), "<가> 44032, 16진 ac00, 8진 126000");
        press(&mut h, &mut st, "g8");
        assert_eq!(notice(&st), "ea b0 80");
        press(&mut h, &mut st, "g<C-g>");
        assert!(notice(&st).starts_with("열 2 / "), "{}", notice(&st));
        let eff = press(&mut h, &mut st, "Wgx");
        assert_eq!(eff, vec![Effect::Open("https://example.com/a?b=1".into())], "끝의 쉼표는 뺀다");
        assert_eq!(press(&mut h, &mut st, "0gx"), vec![], "주소가 아니고 없는 경로");
        assert!(notice(&st).contains("주소나 있는 경로가 없다"));
        // Markdown 링크 `[글](주소)`: 글·괄호 위에서도 그 주소 (porchr#38). 낱말로 자르면 `글](https://…` 를 열려 했다
        press(&mut h, &mut st, "cc보기 [링크 글](https://example.com/doc) 끝<Esc>0");
        for (motion, what) in [("w", "["), ("wl", "링크"), ("ww", "글"), ("f]", "]"), ("f(", "("), ("fe", "주소")] {
            let eff = press(&mut h, &mut st, &format!("0{motion}gx"));
            assert_eq!(eff, vec![Effect::Open("https://example.com/doc".into())], "{what} 위");
        }
        assert_eq!(press(&mut h, &mut st, "$gx"), vec![], "링크 밖 (끝)");
    }

    /// 본문 접기: zo 한 단계씩, zC 다 접기(작업 과정도), zA, zR zM 모든 블록, zj zk [z ]z, zv
    #[test]
    fn nvim_fold_keys() {
        use crate::model::{Item, ToolItem};
        let mut h = nvim();
        let mut st = UiState::new("s".into(), "/".into(), None);
        let tool = |id: &str| {
            let mut t = ToolItem::new(id.into(), "Bash".into());
            t.name = Some("Bash".into());
            t.status = porchr_proto::ToolCallStatus::Completed;
            t.raw_input = Some(json!({"command": "seq 3", "description": "숫자"}));
            t.output = Some("1\n2\n3\n".into());
            Item::Tool(t)
        };
        let user = |s: &str| Item::User { text: s.into(), message_id: None, images: vec![] };
        st.transcript.items = crate::tracked::TrackedVec::from(vec![user("질문"), tool("t1"), user("둘째"), tool("t2"), user("셋째")]);
        h.start(&mut st);
        crate::view::screen(&mut st, 60, 80);
        press(&mut h, &mut st, "<C-k>gg");
        let fold = |st: &UiState, i: usize| (st.transcript.items[i].collapsed(), st.transcript.items[i].fully_open());
        press(&mut h, &mut st, "zj");
        assert_eq!(st.selected, 1, "zj: 다음 접는 블록");
        press(&mut h, &mut st, "zo");
        assert_eq!(fold(&st, 1), (false, false), "zo: 접힘 → 30줄");
        press(&mut h, &mut st, "zo");
        assert_eq!(fold(&st, 1), (false, true), "zo: 30줄 → 전부");
        press(&mut h, &mut st, "zC");
        assert_eq!(fold(&st, 1), (true, false), "zC: 다 접기");
        assert!(matches!(st.work_cover()[1], crate::model::Cover::Head(1)), "zC: 그 블록이 든 작업 과정도 접는다");
        press(&mut h, &mut st, "zA");
        assert!(st.work_cover()[1] == crate::model::Cover::Shown && fold(&st, 1) == (true, false), "접힌 작업 과정 줄의 zA는 그 작업 과정을 편다");
        press(&mut h, &mut st, "zA");
        assert_eq!(fold(&st, 1), (false, true), "zA: 접혔으면 전부");
        press(&mut h, &mut st, "zA");
        assert_eq!(fold(&st, 1), (true, false), "zA: 펴져 있으면 다 접기");
        press(&mut h, &mut st, "zv");
        assert_eq!(fold(&st, 1), (false, false), "zv: 커서 블록이 접혔으면 편다");
        crate::view::screen(&mut st, 60, 80);
        press(&mut h, &mut st, "]z");
        let line = |st: &UiState| {
            let t = st.body.text();
            let p = st.body.cursor();
            t[crate::edit::line_start(t, p)..crate::edit::line_end(t, p)].to_string()
        };
        assert!(line(&st).contains('3'), "]z: 펼친 블록의 끝 줄 ({})", line(&st));
        press(&mut h, &mut st, "[z");
        assert_eq!(st.body.cursor(), st.body.item_start(1).unwrap(), "[z: 그 블록 처음");
        press(&mut h, &mut st, "zR");
        assert_eq!((fold(&st, 1), fold(&st, 3)), ((false, true), (false, true)), "zR: 모든 블록 전부");
        press(&mut h, &mut st, "zM");
        assert_eq!((fold(&st, 1), fold(&st, 3)), ((true, false), (true, false)), "zM: 모든 블록 접기");
        crate::view::screen(&mut st, 60, 80);
        press(&mut h, &mut st, "G");
        assert_eq!(st.selected, 4);
        press(&mut h, &mut st, "zk");
        assert_eq!(st.selected, 3, "zk: 앞 접는 블록 (끝)");
        press(&mut h, &mut st, "2zk");
        assert_eq!(st.selected, 1, "숫자만큼, 더 없으면 멈춘다");
        // [z는 보통 키라 [[ [t [b를 가리지 않는다
        press(&mut h, &mut st, "G[t");
        assert_eq!(st.selected, 4, "[t: 셋째 질문 (턴 처음)");
        press(&mut h, &mut st, "[[");
        assert_eq!(st.selected, 3, "[[: 앞 블록");
        // 블록 글이 한글로 끝나면 ]z zk가 글자 가운데를 가리켜 죽었다
        st.transcript.items = crate::tracked::TrackedVec::from(vec![user("질문"), Item::Thought { text: "생각 중".into(), message_id: None, open: false, collapsed: true }, user("둘째")]);
        // (seq 없이 넣은 블록의 열쇠는 번호라 앞 블록들에서 zM으로 접은 작업 과정이 남지 않게)
        st.transcript.work = Default::default();
        crate::view::screen(&mut st, 60, 80);
        press(&mut h, &mut st, "gg");
        crate::view::screen(&mut st, 60, 80);
        press(&mut h, &mut st, "zjzo");
        crate::view::screen(&mut st, 60, 80);
        press(&mut h, &mut st, "]z");
        assert!(line(&st).contains("생각 중"), "]z: 생각 블록 끝 줄 ({})", line(&st));
        press(&mut h, &mut st, "Gzk");
        assert_eq!(st.selected, 1, "zk: 앞 접는 블록 (생각)");
    }

    /// 찾기·턴 점프·마크·$EDITOR: / ? n N * #, 접힌 블록 펴기, 찾기 줄, ]t [t, m ' ` '', Ctrl+G
    #[test]
    fn nvim_search_turns_and_marks() {
        use crate::model::{Item, ToolItem};
        let mut h = nvim();
        let mut st = UiState::new("s".into(), "/".into(), None);
        let agent = |t: &str| Item::Agent { text: t.into(), message_id: None, open: false };
        let user = |t: &str| Item::User { text: t.into(), message_id: None, images: vec![] };
        let end = || Item::TurnEnd { stop_reason: "end_turn".into(), is_error: false, errors: vec![], collapsed: true, took_ms: None, at_ms: None };
        st.transcript.items = crate::tracked::TrackedVec::from(vec![
            user("첫 질문 alpha"),
            agent("답 하나 Alpha beta"),
            Item::Tool(ToolItem {
                id: "t1".into(),
                title: "Bash".into(),
                name: Some("Bash".into()),
                kind: None,
                status: porchr_proto::ToolCallStatus::Completed,
                raw_input: Some(json!({"command": "grep needle"})),
                diffs: vec![],
                output: Some("found needle here".into()),
                collapsed: true,
                full: false,
                raw_output: None,
                images: vec![],
                children: vec![],
            }),
            end(),
            user("둘째 질문"),
            agent("alpha again"),
            end(),
        ]);
        h.start(&mut st);
        crate::view::screen(&mut st, 60, 30);
        let at = |st: &UiState| st.body.text()[st.body.cursor()..].to_string();
        let item = |st: &UiState| st.body.item_of(st.body.cursor());
        press(&mut h, &mut st, "<C-k>");
        let bottom = st.body.cursor();
        assert_eq!(item(&st), 6, "들어가면 맨 아래 줄");
        // 치는 동안 따라간다 (smartcase: 소문자만이라 Alpha도). Esc는 원래 자리로
        press(&mut h, &mut st, "/alp");
        assert!(st.cmdline.is_some());
        assert_eq!((item(&st), at(&st).starts_with("alpha")), (0, true), "끝에서 처음으로 돌아 첫 alpha");
        let scr = crate::view::screen(&mut st, 60, 30);
        assert!(scr.contains("/alp") && scr.contains("W [1/3]"), "찾기 줄은 머리줄 자리, 오른쪽에 결과\n{scr}");
        assert_eq!(st.shown_cursor(), CursorShape::Bar);
        press(&mut h, &mut st, "<Esc>");
        assert_eq!((st.cmdline.is_none(), st.body.cursor(), st.hl_on), (true, bottom, false), "Esc는 원래 자리로, 칠하기도 그대로");
        // Enter로 찾고 n N, 머리줄 오른쪽에 결과
        press(&mut h, &mut st, "/alpha<CR>");
        assert_eq!((item(&st), st.found.map(|f| (f.index, f.total, f.wrapped))), (0, Some((1, 3, true))));
        // 머리줄 오른쪽의 찾은 결과는 화면 플러그인 (code_statusline_tests.rs)
        press(&mut h, &mut st, "n");
        assert!(item(&st) == 1 && at(&st).starts_with("Alpha"), "대소문자를 가리지 않는다");
        press(&mut h, &mut st, "n");
        assert_eq!(item(&st), 5);
        press(&mut h, &mut st, "N");
        assert_eq!(item(&st), 1);
        press(&mut h, &mut st, "2n");
        assert_eq!((item(&st), st.found.map(|f| f.wrapped)), (0, Some(true)), "숫자 접두, 끝에서 돌았다");
        // 접힌 도구 블록 안도 찾고, 찾으면 편다
        assert!(st.transcript.items[2].collapsed());
        press(&mut h, &mut st, "/needle<CR>");
        assert!(!st.transcript.items[2].collapsed(), "찾은 곳이 접힌 블록이면 편다");
        assert!(at(&st).starts_with("needle\n"), "펼친 명령 줄의 needle: {}", at(&st));
        let scr = crate::view::screen(&mut st, 60, 30);
        assert!(scr.contains("$ grep needle") && scr.contains("found needle here"), "{scr}");
        // 칠하기: 커서가 있는 찾은 곳은 CurSearch, 나머지는 Search
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 30)).unwrap();
        t.draw(|f| crate::view::draw(f, &mut st)).unwrap();
        let buf = t.backend().buffer().clone();
        let bgs: Vec<ratatui::style::Color> = buf.content().iter().filter(|c| c.symbol() == "n" && c.bg != ratatui::style::Color::Reset).map(|c| c.bg).collect();
        assert!(bgs.contains(&ratatui::style::Color::LightRed) && bgs.contains(&ratatui::style::Color::Yellow), "{bgs:?}");
        // 치는 동안 편 블록은 그만두면 다시 접는다
        st.transcript.items[2].toggle();
        crate::view::screen(&mut st, 60, 30);
        press(&mut h, &mut st, "gg/here");
        assert!(!st.transcript.items[2].collapsed());
        press(&mut h, &mut st, "<Esc>");
        assert!(st.transcript.items[2].collapsed(), "그만두면 다시 접는다");
        // normal Esc는 칠하기 끄기 (LazyVim :noh), n은 다시 켠다
        assert!(st.hl_on);
        press(&mut h, &mut st, "<Esc>");
        assert!(!st.hl_on && st.found.is_none());
        assert!(!crate::view::screen(&mut st, 60, 30).contains("[1/"), "칠하기를 끄면 결과도 사라진다");
        // * #: 커서 낱말 통째로 (첫 질문의 alpha에서)
        press(&mut h, &mut st, "gg$*");
        assert!(item(&st) == 1 && at(&st).starts_with("Alpha"), "*: {}", at(&st));
        assert_eq!(st.last_search.as_ref().map(|l| l.pattern.display()), Some("\\<alpha\\>".into()));
        press(&mut h, &mut st, "#");
        assert_eq!(item(&st), 0);
        // 못 찾으면 알린다
        press(&mut h, &mut st, "/없는글<CR>");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("못 찾았다: 없는글")), "찾기 줄은 한글을 그대로 받는다");
        // 지난 찾기: ↑
        press(&mut h, &mut st, "/");
        st.cmdline_key(&KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(st.cmdline.as_ref().map(|c| c.input.text().to_string()), Some("없는글".into()));
        st.cmdline_key(&KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(st.cmdline.as_ref().map(|c| c.input.text().to_string()), Some("Alpha".into()), "#의 낱말도 지난 찾기에");
        press(&mut h, &mut st, "<Esc>");
        // 턴 점프: [t 는 턴 가운데면 그 턴 처음, 더 없으면 맨 위. ]t 더 없으면 맨 아래
        press(&mut h, &mut st, "G[t");
        assert!(item(&st) == 4 && at(&st).starts_with("둘째 질문"));
        press(&mut h, &mut st, "[t");
        assert_eq!((item(&st), st.body.cursor()), (0, 0));
        press(&mut h, &mut st, "]t");
        assert_eq!(item(&st), 4);
        press(&mut h, &mut st, "]t");
        assert_eq!(st.body.row_of(st.body.cursor()) + 1, st.body.rows.len(), "더 없으면 맨 아래 줄");
        press(&mut h, &mut st, "2[t");
        assert_eq!(item(&st), 0, "숫자 접두");
        // 마크: ma 두고 'a 가기, '' 뛰기 전 자리
        press(&mut h, &mut st, "wma");
        let a = st.body.cursor();
        press(&mut h, &mut st, "G");
        let g = st.body.cursor();
        press(&mut h, &mut st, "`a");
        assert_eq!(st.body.cursor(), a, "`a는 그 글자로");
        press(&mut h, &mut st, "``");
        assert_eq!(st.body.cursor(), g, "``는 뛰기 전 자리 그 글자 (G 뒤)");
        press(&mut h, &mut st, "''");
        assert_eq!(st.body.cursor(), 0, "''는 뛰기 전 자리의 줄 첫 글자 (`a 자리의 줄)");
        press(&mut h, &mut st, "G'a");
        assert_eq!(st.body.cursor(), 0, "'a는 그 줄 첫 글자로");
        assert_eq!(st.showcmd, None);
        press(&mut h, &mut st, "'");
        assert_eq!(st.showcmd.as_deref(), Some("'"), "글자를 기다리는 동안 showcmd");
        let wk = st.marks_which_key("'").unwrap();
        assert_eq!(wk.entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), vec!["'", "a"], "which-key 마크 목록");
        assert!(wk.entries[1].label.contains("첫 질문"), "{:?}", wk.entries);
        press(&mut h, &mut st, "z");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("마크 z가 없다")));
        // which-key: 마크로 가기만 마크 목록, 글자 찾기(f)는 아니다
        h.timeoutlen = Duration::ZERO;
        press(&mut h, &mut st, "f");
        h.on_deadline(&mut st);
        assert!(st.which_key.is_none(), "f 뒤에 마크 목록을 띄우지 않는다");
        press(&mut h, &mut st, "<Esc>'");
        h.on_deadline(&mut st);
        assert!(st.which_key.is_some(), "' 뒤에는 마크 목록");
        press(&mut h, &mut st, "<Esc>");
        h.timeoutlen = Duration::from_millis(TIMEOUTLEN_MS);
        // 한글 상태: ㅡㅁ = ma, 글이 흘러 들어와도 마크는 같은 글자
        press(&mut h, &mut st, "]tㅡㅁ");
        assert!(at(&st).starts_with("둘째 질문"));
        if let Item::Agent { text, .. } = &mut st.transcript.items[1] {
            text.push_str("\n\n더 흘러 들어온 글");
        }
        st.transcript.items.push(user("새 질문"));
        crate::view::screen(&mut st, 60, 30);
        press(&mut h, &mut st, "gg`a");
        assert!(at(&st).starts_with("둘째 질문"), "앞 블록이 길어지고 블록이 늘어도 같은 글자: {}", at(&st));
        // 입력창: / 찾기, n, 칠하기
        press(&mut h, &mut st, "<C-j>ifoo bar foo<Esc>0");
        press(&mut h, &mut st, "/foo<CR>");
        assert_eq!(st.input.cursor(), 8, "입력창 글을 찾는다");
        press(&mut h, &mut st, "n");
        assert_eq!(st.input.cursor(), 0);
        // 대화 창 뛰기 목록: Ctrl+o는 뛰기 전 자리로, Ctrl+i는 다시 앞으로
        press(&mut h, &mut st, "<C-k>gg");
        let top = st.body.cursor();
        press(&mut h, &mut st, "G");
        let bottom = st.body.cursor();
        press(&mut h, &mut st, "<C-o>");
        assert_eq!(st.body.cursor(), top, "Ctrl+o: G 전 자리");
        press(&mut h, &mut st, "<C-i>");
        assert_eq!(st.body.cursor(), bottom, "Ctrl+i: 다시 G 자리");
        press(&mut h, &mut st, "<C-j>");
        // 입력창에도 마크 (inmarks.rs): ma의 a는 INSERT가 아니다
        press(&mut h, &mut st, "ma");
        assert_eq!((st.input.text(), st.mode_label.as_deref()), ("foo bar foo", Some("NORMAL")), "입력창에서 ma의 a는 INSERT가 아니다");
        assert_eq!(st.input_marks.letters.get(&'a'), Some(&0));
        // Ctrl+G: $EDITOR. 돌아오면 글을 바꾼다 (실행 취소 한 번)
        assert_eq!(press(&mut h, &mut st, "<C-g>"), vec![Effect::OpenEditor]);
        st.set_input_from_editor("고친 글".into());
        assert_eq!((st.input.text(), st.focus), ("고친 글", WinName::INPUT));
        press(&mut h, &mut st, "u");
        assert_eq!(st.input.text(), "foo bar foo");
        press(&mut h, &mut st, "<C-k><C-g>");
        st.set_input_from_editor("대화 창에서".into());
        assert_eq!((st.input.text(), st.focus), ("대화 창에서", WinName::INPUT), "대화 창에서 열어도 입력창으로 간다");
    }

    /// Space a l: 에이전트 CLI 로그인 (main.rs가 화면을 넘겨 `porchr login --agent <에이전트>`). 에이전트는 지금 세션의 것,
    /// 세션 목록에 아직 없으면 claude
    #[test]
    fn nvim_leader_al_logs_in_the_session_agent() {
        let mut h = nvim();
        let mut st = state();
        assert_eq!(press(&mut h, &mut st, "<leader>al"), vec![Effect::AgentLogin { agent: "claude".into() }]);
        let mut me = crate::sessions::tests::info("s", porchr_proto::SessionState::Idle, 1, 1);
        me.agent = "other".into();
        st.sessions.set_all(vec![me]);
        assert_eq!(press(&mut h, &mut st, "<leader>al"), vec![Effect::AgentLogin { agent: "other".into() }]);
    }

    /// `<leader>fc`: 에이전트가 마지막으로 쓴 캔버스 (`canvas.open_last`), 알림의 키 이름도 그 키
    #[test]
    fn nvim_leader_fc_opens_the_written_canvas() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        press(&mut h, &mut st, "<leader>fc");
        assert!(st.live_notices(1)[0].contains("아직 에이전트가 쓴 캔버스가 없다"), "{:?}", st.live_notices(1));
        assert!(st.key_name(Action::CanvasOpenLast).is_some_and(|k| k.ends_with("fc")), "{:?}", st.key_name(Action::CanvasOpenLast));
    }

    #[test]
    fn nvim_hangul_keys_in_normal_mode() {
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        crate::view::screen(&mut st, 80, 30);
        press(&mut h, &mut st, "<C-k>ㅎㅎ"); // gg
        let row = |st: &UiState| st.body.row_of(st.body.cursor());
        assert_eq!(row(&st), 0);
        press(&mut h, &mut st, "ㅓ"); // j 자리
        assert_eq!(row(&st), 1);
        press(&mut h, &mut st, "ㅏ"); // k 자리
        assert_eq!(row(&st), 0);
        press(&mut h, &mut st, "<C-j>ㅑ"); // i 자리
        assert_eq!(st.mode_label.as_deref(), Some("INSERT"));
    }

    /// `porchr.on_ui`: 모드·포커스가 바뀌면 한 번씩, 지난 이벤트를 다시 받는 동안은 부르지 않는다
    fn ui_log(h: &PluginHost) -> Vec<String> {
        let v: Vec<String> = h.lua.load("local t = _G.ui_log _G.ui_log = {} return t").eval().unwrap();
        v
    }
    fn hook_ui(h: &PluginHost) {
        h.lua
            .load(
                r#"_G.ui_log = {}
                porchr.on_ui("mode", function(ev)
                  table.insert(ui_log, "mode " .. tostring(ev.from) .. ">" .. ev.to .. " " .. tostring(ev.input) .. " " .. tostring(ev.label) .. (ev.once and " once" or ""))
                end)
                porchr.on_ui("focus", function(ev) table.insert(ui_log, "focus " .. tostring(ev.from) .. ">" .. ev.to) end)"#,
            )
            .exec()
            .unwrap();
    }

    #[test]
    fn on_ui_mode_changes_once_each() {
        let mut h = nvim();
        hook_ui(&h);
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["mode nil>normal false NORMAL", "focus nil>input"], "처음 한 번은 지금 모양");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert!(ui_log(&h).is_empty(), "바뀐 것이 없으면 부르지 않는다");
        press(&mut h, &mut st, "i");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["mode normal>insert true INSERT"]);
        press(&mut h, &mut st, "abc<Esc>");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["mode insert>normal false NORMAL"], "Esc로 나오면 input = false");
        press(&mut h, &mut st, "v");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["mode normal>visual false VISUAL"]);
        // INSERT Ctrl+o (명령 하나만 normal): once = true라 porchr-nvim 안내서의 예는 입력기를 바꾸지 않는다
        press(&mut h, &mut st, "<Esc>i");
        h.fire_ui(&mut st, TEST_SCREEN);
        ui_log(&h);
        press(&mut h, &mut st, "<C-o>");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["mode insert>normal false (INSERT) once"]);
        press(&mut h, &mut st, "0");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["mode normal>insert true INSERT"], "명령 하나 뒤 INSERT로 돌아온다");
        // 세션을 바꿔도(start를 다시 불러도) 같은 모드면 부르지 않는다
        press(&mut h, &mut st, "<Esc>");
        h.fire_ui(&mut st, TEST_SCREEN);
        ui_log(&h);
        h.start(&mut st);
        h.fire_ui(&mut st, TEST_SCREEN);
        assert!(ui_log(&h).is_empty());
    }

    #[test]
    fn on_ui_focus_skips_replayed_requests() {
        // 녹화: 턴 둘, 권한 요청 둘 (seq 10 요청 → 12 답, seq 36 요청 → 38 답)
        let evs = fixture("permission");
        let first_turn: Vec<RawEvent> = evs.iter().filter(|e| e.seq <= 13).cloned().collect();
        let fresh = || {
            let mut h = nvim();
            hook_ui(&h);
            let mut st = UiState::new("s".into(), "/".into(), None);
            h.start(&mut st);
            h.fire_ui(&mut st, TEST_SCREEN);
            ui_log(&h);
            (h, st)
        };
        let feed = |h: &mut PluginHost, st: &mut UiState, evs: &[RawEvent]| {
            for ev in evs {
                st.apply_event(ev);
                h.fire_ui(st, TEST_SCREEN);
            }
        };
        // ① 지난 요청 (다시 받는 동안 열렸다 닫혔다): 한 번도 부르지 않는다
        let (mut h, mut st) = fresh();
        st.replay_seq = evs.last().unwrap().seq;
        feed(&mut h, &mut st, &evs);
        assert!(ui_log(&h).is_empty(), "지난 권한 요청으로는 부르지 않는다");
        // ② 다시 받기가 답을 기다리는 데서 끝나면 (답 대기 세션을 열 때): 다 받은 뒤 한 번
        let (mut h, mut st) = fresh();
        let upto: Vec<RawEvent> = evs.iter().filter(|e| e.seq <= 11).cloned().collect();
        st.replay_seq = 11;
        feed(&mut h, &mut st, &upto[..upto.len() - 1]);
        assert!(ui_log(&h).is_empty(), "다시 받는 동안은 부르지 않는다");
        feed(&mut h, &mut st, &upto[upto.len() - 1..]);
        assert_eq!(st.focus, WinName::PERMISSION);
        assert_eq!(ui_log(&h), vec!["focus input>permission"], "다 받은 뒤 한 번");
        // ③ 지금 온 요청: 답 창으로 갈 때와 나올 때
        let (mut h, mut st) = fresh();
        feed(&mut h, &mut st, &first_turn[..10]);
        assert_eq!(ui_log(&h), vec!["focus input>permission"]);
        feed(&mut h, &mut st, &first_turn[10..]);
        assert_eq!(ui_log(&h), vec!["focus permission>input"]);
        // 요청이 기다리는 동안 답 창을 나갔다가(Esc) 다시 들어가는(Space aa) 것도 포커스 바뀜이다
        let (mut h, mut st) = fresh();
        st.ask_settle = std::time::Duration::ZERO;
        feed(&mut h, &mut st, &first_turn[..10]);
        ui_log(&h);
        crate::view::screen(&mut st, 100, 30);
        press(&mut h, &mut st, "<Esc>");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["focus permission>input"]);
        press(&mut h, &mut st, " aa");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(st.focus, WinName::PERMISSION);
        assert_eq!(ui_log(&h), vec!["focus input>permission"]);
    }

    #[test]
    fn on_ui_reports_changes_made_by_its_own_handlers() {
        // 핸들러가 모드를 바꾸면 같은 fire_ui 안에서 그것도 알린다
        let mut h = nvim();
        hook_ui(&h);
        h.lua.load(r#"porchr.on_ui("focus", function(ev) if ev.to == "permission" then porchr.mode.set("insert") end end)"#).exec().unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        h.fire_ui(&mut st, TEST_SCREEN);
        ui_log(&h);
        for ev in fixture("permission").iter().filter(|e| e.seq <= 10) {
            st.apply_event(ev);
        }
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["focus input>permission", "mode normal>insert true INSERT"]);
    }

    /// 누르는 중인 키: on_ui("keys")는 처음 한 번과 showcmd가 바뀔 때, porchr.state().showcmd. 모드 이름표만 바뀌어도
    /// (INSERT Ctrl+o 뒤 명령 하나 동안의 `(INSERT)`) 모드를 알린다
    #[test]
    fn on_ui_keys_reports_showcmd() {
        let mut h = nvim();
        h.lua
            .load(r#"_G.ui_log = {}
                porchr.on_ui("keys", function(ev) table.insert(ui_log, "keys " .. tostring(ev.showcmd) .. " " .. tostring(porchr.state().showcmd)) end)"#)
            .exec()
            .unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["keys nil nil"], "처음 한 번");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert!(ui_log(&h).is_empty(), "바뀐 것이 없으면 부르지 않는다");
        press(&mut h, &mut st, "d");
        h.fire_ui(&mut st, TEST_SCREEN);
        press(&mut h, &mut st, "2");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["keys d d", "keys d2 d2"]);
        press(&mut h, &mut st, "<Esc>");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["keys nil nil"], "Esc로 그만두면 비운다");
    }

    #[test]
    fn on_ui_mode_reports_label_only_changes() {
        let mut h = nvim();
        hook_ui(&h);
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        h.fire_ui(&mut st, TEST_SCREEN);
        ui_log(&h);
        // 이름표만 바뀌었다 (모드 이름은 그대로)
        st.mode_label = Some("(INSERT)".into());
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(ui_log(&h), vec!["mode normal>normal false (INSERT)"]);
        h.fire_ui(&mut st, TEST_SCREEN);
        assert!(ui_log(&h).is_empty());
    }

    /// 데스크톱 알림·벨: `porchr.desktop_notify`는 엔진 일(방법·tmux 감싸기는 app.rs), `porchr.state()`의 알림 설정(종류마다 켜고 끄기)·
    /// 지난 이벤트 경계, `on_ui("sessions")`의 턴을 마친 세션 (끝나자마자 다음 턴이 이어져 목록이 그대로여도): 끝난 때의 턴(연 것·끝 까닭·
    /// 오류)·백그라운드 작업 수. 백그라운드 작업 수만 바뀌어도 `on_ui("sessions")`
    #[test]
    fn desktop_notify_and_ended_sessions() {
        use crate::sessions::tests::info;
        use porchr_proto::{SessionInfo, SessionState, TurnInfo, TurnOpener};
        let mut h = plugin_src(
            r#"_G.log = {}
            _G.fired = 0
            porchr.on_ui("sessions", function(ev)
              fired = fired + 1
              for _, e in ipairs(ev.ended) do
                table.insert(log, table.concat({ e.session_id, e.state, tostring(e.opener), tostring(e.from_session_id), tostring(e.stop_reason),
                  tostring(e.is_error), tostring(e.background_task_count), tostring(e.closed) }, " "))
              end
            end)
            function _G.notify_now()
              local s = porchr.state()
              local n = s.notify
              porchr.desktop_notify("porchr · 시험", table.concat({ n.method, n.scope, tostring(n.wait), tostring(n.turn_end), tostring(n.message_turn_end),
                tostring(n.flow_turn_end), s.replay_seq }, " "))
            end"#,
        )
        .unwrap();
        let mut st = UiState::new("me".into(), "/".into(), None);
        st.notifier.scope = crate::sessions::NotifyScope::All;
        st.replay_seq = 7;
        st.sessions.set_all(vec![info("me", SessionState::Idle, 1, 1), info("o", SessionState::Running, 2, 2)]);
        h.start(&mut st);
        h.fire_ui(&mut st, TEST_SCREEN);
        h.push_state(&st);
        h.lua.load("notify_now()").exec().unwrap();
        let effects = h.drain(&mut st);
        assert!(
            effects.iter().any(|e| matches!(e, Effect::DesktopNotify { title, body } if title == "porchr · 시험" && body == "bell all true true false false 7")),
            "{effects:?}"
        );
        let log = |h: &PluginHost| -> Vec<String> { h.lua.load("local t = _G.log _G.log = {} return t").eval().unwrap() };
        log(&h);
        let turn = TurnInfo { opener: TurnOpener::Session, from_session_id: Some("me".into()), stop_reason: Some("end_turn".into()), is_error: false };
        st.sessions.update(SessionInfo { turn: Some(turn.clone()), background_task_count: 1, ..info("o", SessionState::Idle, 2, 3) });
        st.sessions.update(info("o", SessionState::Running, 2, 4));
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(log(&h), vec!["o idle session me end_turn false 1 false"], "목록이 그대로여도 턴을 마친 세션을 넘긴다, 끝난 때의 값으로");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert!(log(&h).is_empty(), "한 번만");
        assert!(st.sessions.ended.is_empty());
        st.sessions.update(info("o", SessionState::Exited, 2, 5));
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(log(&h), vec!["o exited nil nil nil false 0 false"], "옛 코어(턴 없음)");
        // 쉬는 세션의 백그라운드 작업 수만 바뀌어도 알린다 (미룬 턴 끝 알림을 낼 때를 본다)
        let fired = |h: &PluginHost| -> i64 { h.lua.load("return fired").eval().unwrap() };
        let before = fired(&h);
        st.sessions.update(SessionInfo { background_task_count: 2, ..info("me", SessionState::Idle, 1, 1) });
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(fired(&h), before + 1);
        st.sessions.update(info("me", SessionState::Idle, 1, 1));
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(fired(&h), before + 2);
    }

    /// 엔진 창의 틀: 시험 플러그인 frames가 입력창·대화 창의 테두리·제목·바닥 글·여백을 정하고 엔진은 그 안에
    /// 글을 채운다 (터미널 커서·흐린 글도 틀 안). 엔진 창은 틀 칸만 받는다, 입력창 숨기기는 입력창 켜고 끄기, 대화 창은 숨기지 않는다
    #[test]
    fn engine_window_frames() {
        use ratatui::backend::Backend;
        let frames = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/frames/init.lua"));
        let mut h = PluginHost::load(&[PluginSource::new("frames", frames)]).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        for ev in fixture("multiturn") {
            st.apply_event(&ev);
        }
        h.start(&mut st);
        st.input.set_text("abc");
        let (w, ht) = (60u16, 20u16);
        h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, w, ht));
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, ht)).unwrap();
        t.draw(|f| crate::view::draw(f, &mut st)).unwrap();
        let out = crate::view::screen(&mut st, w, ht);
        let rows: Vec<&str> = out.lines().collect();
        let input_top = rows.iter().position(|l| l.starts_with("╭ 글 쓰는 곳 ─")).unwrap_or_else(|| panic!("둥근 테두리·제목:\n{out}"));
        assert!(rows[input_top + 1].starts_with("│ abc"), "왼쪽 여백 1칸 뒤에 글:\n{out}");
        assert!(rows[input_top + 2].starts_with("╰ 틀 아래 ─"), "바닥 글:\n{out}");
        let top = rows.iter().position(|l| l.starts_with("┌ 대화 틀 ─")).unwrap_or_else(|| panic!("대화 창 틀:\n{out}"));
        let bottom = rows.iter().position(|l| l.starts_with("└─")).unwrap_or_else(|| panic!("대화 창 아래 테두리:\n{out}"));
        assert!(top < bottom && bottom < input_top, "{out}");
        assert!(rows[top + 1..bottom].iter().all(|l| l.starts_with('│') && l.trim_end().ends_with('│')), "대화 글은 틀 안:\n{out}");
        assert!(rows[top + 1..bottom].iter().any(|l| l.trim_matches(|c: char| c == '│' || c == ' ').len() > 0), "대화 글이 있다:\n{out}");
        assert!(!out.contains("입력"), "플러그인이 정한 제목이 엔진 제목 대신:\n{out}");
        let cur = t.backend_mut().get_cursor_position().unwrap();
        assert_eq!((cur.x, cur.y), (5, input_top as u16 + 1), "터미널 커서도 틀 안 (테두리 1 + 여백 1 + abc)");
        assert_eq!(st.wins.view(WinName::TRANSCRIPT).width, (w as usize) - 2 - 2, "대화 글 폭은 대화 창 틀 안 (테두리 둘 + 엔진의 양옆 한 칸)");
        // 엔진 창은 틀 칸만 받는다
        for bad in [r#"porchr.win.set_config("input", { float = { row = 1 } })"#, r#"porchr.win.set_config("transcript", { cursorline = true })"#, r#"porchr.win.set_config("input", { prompt = {} })"#] {
            let e = h.lua.load(bad).exec().err().map(|e| e.to_string()).unwrap_or_default();
            assert!(e.contains("틀(border"), "{bad}: {e}");
        }
        let e = h.lua.load(r#"porchr.win.hide("transcript", true)"#).exec().err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e.contains("숨기지 않는다"), "{e}");
        // 입력창 숨기기 = 입력창 켜고 끄기: 포커스는 그 앞 창으로
        st.set_focus(WinName::INPUT);
        h.lua.load(r#"porchr.win.hide("input", true)"#).exec().unwrap();
        h.drain(&mut st);
        assert!(!st.input_shown && st.focus != WinName::INPUT, "{:?}", st.focus);
        h.lua.load(r#"porchr.win.hide("input", false)"#).exec().unwrap();
        h.drain(&mut st);
        assert!(st.input_shown && st.focus != WinName::INPUT, "다시 보여도 포커스는 옮기지 않는다");
        // 틀을 다시 정하면 준 칸만 바뀐다 (제목은 그대로)
        h.lua.load(r#"porchr.win.set_config("input", { border = "single", padding = 0 })"#).exec().unwrap();
        let out = crate::view::screen(&mut st, w, ht);
        assert!(out.lines().any(|l| l.starts_with("┌ 글 쓰는 곳 ─")) && out.lines().any(|l| l.starts_with("│abc")), "{out}");
    }

    /// 읽힐 때 부른 `porchr.win.hide("input", true)`는 켤 때부터 (main.rs가 기본값으로 덮지 않는다). 여백이 창보다 커도
    /// 터미널 커서는 입력창 안
    #[test]
    fn engine_input_hidden_at_load_and_cursor_inside() {
        use ratatui::backend::Backend;
        let mut h = plugin_src(r#"porchr.win.hide("input", true)"#).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        assert!(!st.input_shown, "읽힐 때 숨긴 입력창");
        let mut h = plugin_src(r#"porchr.win.set_config("input", { padding = 30 })"#).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        st.input.set_text("abc");
        for (w, ht) in [(30u16, 10u16), (60, 20)] {
            h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, w, ht));
            let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, ht)).unwrap();
            t.draw(|f| crate::view::draw(f, &mut st)).unwrap();
            let c = t.backend_mut().get_cursor_position().unwrap();
            let out = crate::view::screen(&mut st, w, ht);
            let rows: Vec<&str> = out.lines().collect();
            let top = rows.iter().position(|l| l.starts_with("┌ 입력")).unwrap_or_else(|| panic!("{out}"));
            let bottom = rows.iter().rposition(|l| l.starts_with('└')).unwrap();
            assert!(c.x < w && (top as u16..=bottom as u16).contains(&c.y), "{w}x{ht} 커서 {c:?}:\n{out}");
        }
    }

    /// 엔진 창 틀 되돌리기 (플러그인마다 따로 버리기): 읽다가 고장 난 플러그인이 바꾼 틀은 그 앞 것으로, 앞 플러그인이 정한 것은 남는다
    #[test]
    fn a_broken_plugin_engine_frames_are_rolled_back() {
        let dir = crate::testdir::TestDir::new("plugin-engine-frame");
        let a = dir.join("a.lua");
        let b = dir.join("b.lua");
        std::fs::write(&a, r#"porchr.win.set_config("input", { title = " 앞 " })"#).unwrap();
        std::fs::write(&b, "porchr.win.set_config(\"input\", { title = \" 뒤 \", border = \"thick\" })\nporchr.win.set_config(\"transcript\", { border = \"single\" })\nerror(\"일부러\")").unwrap();
        let (h, fails) = PluginHost::load_each(&[PluginSource::new("a", a), PluginSource::new("b", b)]).unwrap();
        assert_eq!(fails.len(), 1);
        let p = h.panels.borrow();
        let inp = p.engine_frame(WinName::INPUT);
        assert_eq!((inp.cfg.title.first().map(|c| c.text.as_str()), &inp.cfg.border), (Some(" 앞 "), &crate::panel::Border::Single), "앞 플러그인의 것");
        assert_eq!(p.engine_frame(WinName::TRANSCRIPT).cfg.border, crate::panel::Border::None, "아무도 정하지 않았으면 엔진 기본");
    }

    #[test]
    fn on_ui_rejects_unknown_kind() {
        let err = plugin_src("porchr.on_ui('insert_leave', function() end)").err().expect("모르는 종류는 오류");
        assert!(format!("{err:#}").contains("mode, focus"), "{err:#}");
    }

    #[test]
    fn nvim_window_moves_and_tmux_edges() {
        let mut h = nvim();
        let mut st = UiState::new("s".into(), "/".into(), None);
        st.ask_settle = std::time::Duration::ZERO;
        h.start(&mut st);
        assert_eq!(press(&mut h, &mut st, "<C-j>"), vec![Effect::TmuxPane('D')], "입력창 아래는 tmux 패인");
        assert_eq!(press(&mut h, &mut st, "<C-h>"), vec![Effect::TmuxPane('L')], "왼쪽은 tmux 패인");
        assert_eq!(press(&mut h, &mut st, "<C-l>"), vec![Effect::TmuxPane('R')]);
        assert!(press(&mut h, &mut st, "<C-k>").is_empty());
        assert_eq!(press(&mut h, &mut st, "<C-k>"), vec![Effect::TmuxPane('U')], "대화 창 위는 tmux 패인");
        for ev in fixture("permission") {
            let stop = ev.kind == "permission_request";
            st.apply_event(&ev);
            if stop {
                break;
            }
        }
        assert_eq!(st.focus, WinName::PERMISSION, "입력이 비어 있으면 답 창으로");
        assert!(!st.input_visible(), "답 창이 뜨면 입력창을 숨긴다");
        // 그린다: 엔진 최소판 답 고르기는 그린 뒤에 키를 받는다
        crate::view::screen(&mut st, 100, 30);
        press(&mut h, &mut st, "<C-k>");
        assert_eq!(st.focus, WinName::TRANSCRIPT);
        press(&mut h, &mut st, "<C-j>");
        assert_eq!(st.focus, WinName::PERMISSION, "대화 아래는 답 창");
        press(&mut h, &mut st, "<C-j>");
        assert_eq!(st.focus, WinName::INPUT, "답 창 아래는 (숨었어도 켜 둔) 입력창");
        assert!(st.input_visible(), "입력창에 있는 동안은 보인다");
        press(&mut h, &mut st, "<C-k>");
        assert_eq!(st.focus, WinName::PERMISSION);
        assert!(!st.input_visible(), "입력창을 떠나면 다시 숨는다");
        press(&mut h, &mut st, "<Esc>");
        assert_eq!(st.focus, WinName::INPUT, "Esc는 답 창에 오기 전 창으로");
    }

    #[test]
    fn nvim_input_toggle_and_open() {
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        press(&mut h, &mut st, "<leader>ui");
        assert!(!st.input_shown && st.focus == WinName::TRANSCRIPT, "<leader>ui로 끄면 대화 창으로");
        assert_eq!(press(&mut h, &mut st, "<C-j>"), vec![Effect::TmuxPane('D')], "입력창이 꺼져 있으면 대화 아래는 tmux");
        press(&mut h, &mut st, "<leader>ui");
        assert!(st.input_shown && st.focus == WinName::INPUT, "다시 켜면 입력창으로");
        assert_eq!(st.mode_label.as_deref(), Some("NORMAL"));
        press(&mut h, &mut st, "<leader>ui");
        h.act(Action::InputOpen, &mut st, None);
        assert_eq!((st.input_shown, st.focus, st.mode_label.as_deref()), (true, WinName::INPUT, Some("INSERT")), "input.open은 열고 INSERT로");
    }

    #[test]
    fn nvim_leader_permission_and_defaults() {
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        assert_eq!(press(&mut h, &mut st, "<leader>ac"), vec![Effect::Cancel]);
        assert!(press(&mut h, &mut st, "y").is_empty(), "y는 묶지 않았다");
        assert!(press(&mut h, &mut st, "<C-x>").is_empty(), "builtin_keys = false: 내장 전역 키(Ctrl+X)는 꺼진다");
        press(&mut h, &mut st, "<Tab>");
        assert_eq!(st.focus, WinName::INPUT, "Tab(내장 영역 바꾸기)도 꺼진다");
        assert_eq!(st.key_name(Action::Cancel), Some("<leader>ac"), "안내 문구는 플러그인이 묶은 키를 쓴다");
        assert_eq!(st.key_name(Action::FocusNext), None, "묶지 않은 동작은 안내하지 않는다");
        // INSERT의 입력창 글 편집 키는 남는다
        press(&mut h, &mut st, "i");
        press(&mut h, &mut st, "ab");
        h.on_key(&KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE), &mut st);
        assert_eq!(st.input.text(), "a", "BS는 남는다");
        assert_eq!(press(&mut h, &mut st, "<CR>"), vec![Effect::Prompt("a".into())], "Enter 보내기도 남는다");
        press(&mut h, &mut st, "<Esc>");

        let mut st = UiState::new("s".into(), "/".into(), None);
        st.ask_settle = std::time::Duration::ZERO;
        h.start(&mut st);
        for ev in fixture("permission") {
            let stop = ev.kind == "permission_request";
            st.apply_event(&ev);
            if stop {
                break;
            }
        }
        assert_eq!(st.focus, WinName::PERMISSION, "NORMAL에서 입력이 비어 있으면 답 창으로");
        crate::view::screen(&mut st, 100, 30);
        assert!(press(&mut h, &mut st, "y").is_empty(), "y는 답이 아니다");
        assert!(press(&mut h, &mut st, "<CR>").is_empty(), "글자 바로 뒤 Enter는 무시 (플러그인의 <CR> 묶음보다 답 창이 먼저)");
        // 화면 묶음 없이 porchr-nvim만이면 엔진 최소판 답 고르기: j도 답 줄 이동 (porchr-nvim의 답 창 j k. 화면 묶음 ask 플러그인이 있으면 그것이 다시 묶는다)
        press(&mut h, &mut st, "j");
        assert_eq!(st.ask.as_ref().unwrap().cursor, 1, "답 창에서 j는 답 줄 이동");
        assert!(matches!(press(&mut h, &mut st, "<CR>").as_slice(), [Effect::RespondPermission { option_id, .. }] if option_id == "allow_session"));
        assert!(matches!(press(&mut h, &mut st, "1").as_slice(), [Effect::RespondPermission { option_id, .. }] if option_id == "allow"));
        press(&mut h, &mut st, "<Esc>");
        assert_eq!(st.focus, WinName::INPUT, "Esc는 답 창에 오기 전 창(입력창)으로");
        press(&mut h, &mut st, "<leader>aa");
        assert_eq!(st.focus, WinName::PERMISSION, "<leader>aa로 답 창에");
    }

    #[test]
    fn nvim_session_keys_and_hints() {
        use crate::sessions::tests::{info, perm};
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        let mut other = info("other", porchr_proto::SessionState::AwaitingPermission, 2, 2);
        other.pending_permissions.push(perm("r"));
        st.sessions.set_all(vec![info("s", porchr_proto::SessionState::Idle, 1, 1), other]);
        assert_eq!(press(&mut h, &mut st, "<leader>aj"), vec![Effect::SwitchSession("other".into())]);
        // 세션 고르기 창은 화면 묶음 pickers (code_sessions_tests.rs): 여기는 porchr-nvim만이라 알리기만. <leader>,는 이 탭 buffer 고르기
        press(&mut h, &mut st, "<leader><Space>");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("session.pick")), "<leader><Space> 세션 고르기: {:?}", st.notice);
        press(&mut h, &mut st, "<leader>,");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("buffer.pick")), "<leader>, buffer 고르기: {:?}", st.notice);
        let hints = h.hints(st.focus);
        assert!(hints.iter().any(|x| x == "<leader>Space 세션 고르기"), "{hints:?}");
        assert!(hints.iter().any(|x| x == "<leader>ac 턴 멈추기"), "{hints:?}");
        // 이벤트는 통신 모양(camelCase) 그대로 플러그인에 간다
        let end = fixture("interrupt").into_iter().find(|e| e.kind == "turn_ended" && e.payload["stopReason"] == "cancelled").unwrap();
        h.on_event(&end, &mut st);
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("멈췄다")), "{:?}", st.notice);
    }

    /// porchr-ui#32: 세션을 다시 띄워 지난 이벤트를 처음부터 다시 받는 동안(`replay_seq`까지)은 멈춘 턴 알림을 내지 않는다. 코어가 다시 뜨면
    /// 세션이 모두 끝남(exited)이 되고, 그런 세션을 buffer·탭 전환으로 다시 띄울 때마다(구독을 끊었다 다시 처음부터 받는다) 지난 멈춘 턴의
    /// "턴을 멈췄다"가 다시 떴다. 다시 받은 뒤에 멈춘 턴은 알린다
    #[test]
    fn nvim_turn_stopped_notice_skips_replayed_events() {
        let mut h = nvim();
        let evs = fixture("interrupt");
        assert!(evs.iter().any(|e| e.kind == "turn_ended" && e.payload["stopReason"] == "cancelled"), "멈춘 턴이 있는 녹화");
        // 다시 띄운 세션: 구독한 때의 마지막 seq까지가 지난 이벤트 (app.rs가 구독 답으로 정한다)
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        st.replay_seq = evs.last().unwrap().seq;
        for ev in &evs {
            assert!(st.apply_live(ev));
            h.on_event(ev, &mut st);
        }
        assert!(st.notice.is_none(), "지난 멈춘 턴은 알리지 않는다: {:?}", st.notice);
        let mut again = evs.iter().find(|e| e.kind == "turn_ended" && e.payload["stopReason"] == "cancelled").unwrap().clone();
        again.seq = st.replay_seq + 1;
        h.on_event(&again, &mut st);
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("멈췄다")), "다시 받은 뒤에 멈춘 턴은 알린다: {:?}", st.notice);
    }

    #[test]
    fn unknown_event_kinds_reach_plugins() {
        let mut h = plugin_src("porchr.on('future_update', function(ev) porchr.notify('새 종류 ' .. ev.payload.title) end)").unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        let ev = RawEvent { seq: 1, session_id: "s".into(), ts: 0, kind: "future_update".into(), payload: json!({"title": "결정"}) };
        st.apply_event(&ev);
        h.on_event(&ev, &mut st);
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m == "새 종류 결정"), "{:?}", st.notice);
    }

    /// 다른 window가 보이는 세션의 이벤트 (porchr#52)는 `{ shown = true }`로 등록한 함수에만, 지금 세션 것은 모두에
    #[test]
    fn held_session_events_reach_only_shown_handlers() {
        let src = "got = {}\nporchr.on('agent_message_chunk', function(ev) got[#got + 1] = 'cur ' .. ev.sessionId end)\nporchr.on('*', function(ev) got[#got + 1] = 'shown ' .. ev.sessionId end, { shown = true })";
        let mut h = plugin_src(src).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        let raw = |id: &str| RawEvent { seq: 1, session_id: id.into(), ts: 0, kind: "agent_message_chunk".into(), payload: json!({}) };
        h.on_event(&raw("s"), &mut st);
        h.on_held_event(&raw("b"), &mut st);
        let got: Vec<String> = h.lua.globals().get::<Vec<String>>("got").unwrap();
        assert_eq!(got, vec!["cur s", "shown s", "shown b"]);
    }

    /// `keys_first` 창: porchr-nvim normal에서도 창 키맵이 숫자 접두보다 먼저, 묶지 않은 키는 삼키지 않고 보통 차례로
    /// (leader 묶음이 그대로 된다). 창 키맵의 함수가 false를 돌려주면 그 키를 묶지 않은 것처럼 (글 받는 줄 → 보통 차례).
    /// 버퍼 줄 사이의 글 받는 줄(`row = n`)·감기(`wrap`), 글 없이 바꾼 글 받는 줄은 쓰던 글을 둔다, `content_height`가 배치의 "content"
    #[test]
    fn keys_first_windows_decline_and_middle_prompt() {
        let src = r#"
          got = { n = {} }
          local b = porchr.buf.create()
          porchr.buf.set_lines(b, { "위 하나", "위 둘", "아래" })
          porchr.keymap.set("normal", "3", function() got.three = (got.three or 0) + 1 end, { win = "ans" })
          porchr.keymap.set("normal", "<Space>", function() if not got.multi then return false end got.space = true end, { win = "ans" })
          porchr.keymap.set("normal", "x", function() return false end, { win = "ans" })
          porchr.win.open(b, { name = "ans", float = { width = 40, height = 8 }, enter = true, keys_first = true, content_height = 9 })
          function texting()
            porchr.win.set_config("ans", { prompt = { prefix = "› ", row = 2, wrap = true, on_submit = function(t) got.sent = t end } })
          end
        "#;
        let mut h = nvim_with_user(src);
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        let ans = WinName::intern("ans");
        assert_eq!(st.focus, ans);
        press(&mut h, &mut st, "3");
        let g = |h: &PluginHost, k: &str| h.lua.load(format!("return got.{k}")).eval::<LuaValue>().unwrap();
        assert_eq!(g(&h, "three").as_integer(), Some(1), "창 키맵이 숫자 접두보다 먼저");
        assert!(st.showcmd.is_none(), "숫자 접두가 아니다");
        press(&mut h, &mut st, "<Space>");
        assert!(g(&h, "space").is_nil(), "false를 돌려준 함수는 받지 않았다");
        assert!(st.which_key.is_some() || h.pending_since.is_some(), "Space는 보통 차례의 leader로 간다");
        press(&mut h, &mut st, "<Esc>");
        h.lua.load("got.multi = true").exec().unwrap();
        press(&mut h, &mut st, "<Space>");
        assert_eq!(g(&h, "space").as_boolean(), Some(true), "받으면 leader가 아니다");
        assert!(h.pending_keys.is_empty() && st.which_key.is_none());
        // 배치의 "content": 플러그인이 알린 줄 수 (버퍼는 3줄)
        assert_eq!(crate::view::panel_content(&st.panels.borrow(), ans, crate::layout::Dir::Col, 40), 9);
        // 버퍼 둘째 줄 아래 글 받는 줄, 감기
        // 창 키맵이 글 받는 줄보다 먼저: 받지 않으면(false) 글로 간다
        h.lua.load("got.multi = false; texting()").exec().unwrap();
        press(&mut h, &mut st, "x");
        assert_eq!(st.panels.borrow().win(ans).unwrap().prompt.as_ref().unwrap().input.text(), "x", "받지 않은 키는 글 받는 줄로");
        let long = "아주 긴 글이 창 폭을 넘어 다음 줄로 감긴다 abc";
        for c in long.chars() {
            let k = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
            h.on_key(&k, &mut st);
        }
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 16)).unwrap();
        for _ in 0..2 {
            h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, 60, 16));
            term.draw(|f| crate::view::draw(f, &mut st)).unwrap();
        }
        let rows: Vec<String> = (0..16u16)
            .map(|y| {
                let mut line = String::new();
                let mut skip = 0;
                for x in 0..60u16 {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    let sym = term.backend().buffer()[(x, y)].symbol().to_string();
                    skip = unicode_width::UnicodeWidthStr::width(sym.as_str()).saturating_sub(1);
                    line.push_str(&sym);
                }
                line
            })
            .collect();
        let at = |t: &str| rows.iter().position(|r| r.contains(t)).unwrap_or_else(|| panic!("{t}:\n{}", rows.join("\n")));
        assert!(at("위 하나") < at("위 둘") && at("위 둘") < at("› x아주") && at("› x아주") < at("아래"), "버퍼 둘째 줄 아래에 글 받는 줄:\n{}", rows.join("\n"));
        assert!(at("아래") > at("› x아주") + 1, "감긴 줄만큼 아래 줄이 내려간다:\n{}", rows.join("\n"));
        // 글을 주지 않고 글 받는 줄을 다시 정하면 쓰던 글은 그대로
        h.lua.load("porchr.win.set_config('ans', { prompt = { prefix = '» ', row = 1, wrap = true } })").exec().unwrap();
        assert_eq!(st.panels.borrow().win(ans).unwrap().prompt.as_ref().unwrap().input.text(), format!("x{long}"));
        press(&mut h, &mut st, "<CR>");
        assert!(g(&h, "sent").is_nil(), "on_submit 없는 새 글 받는 줄");
    }

    /// `porchr.markdown.lines`: 엔진 Markdown으로 그린 줄, 조각의 꾸밈 표는 `porchr.buf`가 받는 모양 그대로 돌아간다
    #[test]
    fn markdown_lines_round_trip_styles() {
        use ratatui::style::{Modifier, Style};
        let h = plugin_src(
            r##"
            md = porchr.markdown.lines("# 제목\n\n- 하나 `code`\n- **굵게**", 30)
            local b = porchr.buf.create()
            porchr.buf.set_lines(b, md)
          "##,
        )
        .unwrap();
        let rows: Vec<String> = h.lua.load("local out = {} for _, l in ipairs(md) do local t = '' for _, c in ipairs(l) do t = t .. c[1] end out[#out + 1] = t end return out").eval().unwrap();
        let want: Vec<String> = crate::markdown::render("# 제목\n\n- 하나 `code`\n- **굵게**", 30, Style::new()).iter().map(|l| l.spans.iter().map(|s| s.content.to_string()).collect()).collect();
        assert_eq!(rows, want, "글은 엔진 Markdown 그대로");
        // 꾸밈: 색 이름·번호·#rrggbb가 style_from으로 그대로 돌아간다
        for st in [Style::new().fg(ratatui::style::Color::LightRed).add_modifier(Modifier::BOLD), Style::new().fg(ratatui::style::Color::Indexed(246)).bg(ratatui::style::Color::Rgb(1, 2, 255)), Style::new().add_modifier(Modifier::DIM | Modifier::ITALIC)] {
            let t = crate::panel_api::style_table(&h.lua, st).unwrap();
            assert_eq!(crate::panel_api::style_from(&t).unwrap(), st);
        }
    }

    /// 새로 생긴 답 대기는 `on_ui("sessions", { waits })`: 요청 id·종류·사실 글, 붙을 때 이미 기다리던 것은 없다
    #[test]
    fn sessions_ui_event_carries_new_waits() {
        use crate::sessions::tests::{info, perm};
        let h = plugin_src(
            r#"
            got = {}
            porchr.on_ui("sessions", function(ev) for _, w in ipairs(ev.waits or {}) do got[#got + 1] = w.session_id .. "/" .. w.request_id .. "/" .. w.kind .. "/" .. w.text end end)
          "#,
        );
        let mut h = h.unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        let mut a = info("a", porchr_proto::SessionState::AwaitingPermission, 1, 1);
        a.pending_permissions.push(perm("old"));
        st.sessions.set_all(vec![a.clone()]);
        h.start(&mut st);
        h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, 80, 24));
        a.pending_permissions.push(perm("new"));
        st.sessions.update(a);
        h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, 80, 24));
        let got: Vec<String> = h.lua.load("return got").eval().unwrap();
        assert_eq!(got.len(), 1, "붙을 때 기다리던 것은 없다: {got:?}");
        assert!(got[0].starts_with("a/new/permission/"), "{got:?}");
        assert!(st.sessions.waits.is_empty(), "넘긴 뒤 비운다");
    }

    /// 글 받는 줄·modal 창의 키 (키 차례 4): porchr-nvim normal에서도 숫자·Space·한글은 글 받는 줄로 (숫자 접두·leader·
    /// 자모 바꾸기가 아니다), 창 키맵이 먼저 (모드와 상관없이, 여러 키 묶음은 창 안에서), Enter는 on_submit, modal은 남은 키를 삼키고
    /// 아니면 보통 키맵으로. 붙여 넣기도 글 받는 줄로. 읽는 동안 연 창(enter = true)이 처음 포커스
    #[test]
    fn prompt_window_keys_come_before_count_leader_and_hangul() {
        let src = r#"
          got = {}
          local b = porchr.buf.create()
          porchr.buf.set_lines(b, { "a", "b", "c" })
          porchr.keymap.set("normal", "<C-n>", "win.cursor_down", { win = "pick" })
          porchr.keymap.set("insert", "gx", function() got.gx = true end, { win = "pick" })
          porchr.keymap.set("normal", "<Esc>", function() porchr.win.close("pick") end, { win = "pick" })
          porchr.keymap.set("normal", "<C-y>", function() got.global = true end)
          function open(modal)
            porchr.win.open(b, { name = "pick", float = { width = 30, height = 6 }, enter = true, modal = modal,
              prompt = { on_change = function(t) got.change = t end, on_submit = function(t) got.submit = t; got.row = porchr.win.get_cursor("pick") end } })
          end
          open(true)
        "#;
        let mut h = nvim_with_user(src);
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        let pick = WinName::intern("pick");
        assert_eq!(st.focus, pick, "읽는 동안 연 창(enter)이 포커스");
        let text = |st: &UiState| st.panels.borrow().win(WinName::intern("pick")).and_then(|w| w.prompt.as_ref()).map(|p| p.input.text().to_string()).unwrap_or_default();
        press(&mut h, &mut st, "3");
        press(&mut h, &mut st, "<Space>");
        press(&mut h, &mut st, "ㅂ");
        assert_eq!(text(&st), "3 ㅂ", "숫자·Space·한글은 글 받는 줄로");
        assert!(st.which_key.is_none() && st.showcmd.is_none(), "leader·숫자 접두가 아니다");
        let g = |h: &PluginHost, k: &str| h.lua.load(format!("return got.{k}")).eval::<LuaValue>().unwrap();
        assert_eq!(g(&h, "change").as_string().map(|s| s.to_string_lossy()), Some("3 ㅂ".into()), "on_change");
        press(&mut h, &mut st, "<C-n>");
        assert_eq!(st.panels.borrow().win(pick).unwrap().cursor, 1, "창 키맵 (normal 모드에 묶은 것)");
        press(&mut h, &mut st, "gx");
        assert!(g(&h, "gx").as_boolean() == Some(true) && text(&st) == "3 ㅂ", "창 안 여러 키 묶음은 다른 모드에 묶었어도");
        press(&mut h, &mut st, "ga");
        assert_eq!(text(&st), "3 ㅂga", "끊긴 묶음의 앞 키는 글 받는 줄에");
        press(&mut h, &mut st, "<BS><BS><Tab><C-y>");
        assert!(g(&h, "global").is_nil() && st.focus == pick, "modal은 남은 키를 삼킨다");
        assert!(h.prompt_paste(&mut st, "붙인\n글").is_some());
        assert_eq!(text(&st), "3 ㅂ붙인 글", "붙여 넣기 (한 줄이면 줄바꿈은 빈칸)");
        press(&mut h, &mut st, "<CR>");
        assert_eq!(g(&h, "submit").as_string().map(|s| s.to_string_lossy()), Some("3 ㅂ붙인 글".into()));
        assert_eq!(g(&h, "row").as_integer(), Some(1));
        press(&mut h, &mut st, "<Esc>");
        assert!(st.panels.borrow().win(pick).is_none() && st.focus == WinName::INPUT, "창 키 Esc로 닫으면 앞 창으로");
        // modal이 아니면 묶이지 않은 키는 보통 키맵으로
        h.lua.load("open(false)").exec().unwrap();
        let _ = h.drain(&mut st);
        assert_eq!(st.focus, pick);
        press(&mut h, &mut st, "<C-y>");
        assert_eq!(g(&h, "global").as_boolean(), Some(true), "보통 키맵");
    }

    /// 키맵의 동작·창 이름은 누를 때 푼다: 먼저 읽는 플러그인이 나중 플러그인의 창에 키를 묶어도 되고,
    /// 누를 때 없는 동작이면 알린다 (키 이름과 같이). 모드의 focus도 아무 창 이름 (그 창이 없으면 옮기지 않는다)
    #[test]
    fn keymap_names_resolve_when_pressed() {
        let dir = crate::testdir::TestDir::new("plugin-late");
        let first = dir.join("first.lua");
        let second = dir.join("second.lua");
        std::fs::write(&first, r#"
            porchr.mode.define("normal", { label = "N" })
            porchr.mode.define("side", { label = "S", focus = "later" })
            porchr.keymap.set("normal", "J", "win.cursor_down", { win = "later" })
            porchr.keymap.set("normal", "Q", "no.such.action", "없는 동작")
            porchr.keymap.set("normal", "S", "mode.side")
            porchr.keymap.set("side", "N", "mode.normal")
        "#).unwrap();
        std::fs::write(&second, r#"
            local b = porchr.buf.create()
            porchr.buf.set_lines(b, { "a", "b", "c" })
            porchr.win.open(b, { name = "later" })
        "#).unwrap();
        let mut h = PluginHost::load(&[PluginSource::new("first", first), PluginSource::new("second", second)]).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        let later = WinName::intern("later");
        press(&mut h, &mut st, "S");
        assert_eq!(st.focus, later, "모드의 focus = 나중 플러그인의 Lua 창");
        press(&mut h, &mut st, "N");
        press(&mut h, &mut st, "J");
        assert_eq!(st.panels.borrow().win(later).unwrap().cursor, 1, "앞 플러그인이 묶은 창 키");
        press(&mut h, &mut st, "Q");
        let n = st.notice.as_ref().map(|n| n.0.clone()).unwrap_or_default();
        assert!(n.contains("no.such.action") && n.contains("Q"), "누를 때 없는 동작은 알린다: {n}");
        st.panels.borrow_mut().win_close(later);
        st.set_focus(WinName::INPUT);
        press(&mut h, &mut st, "S");
        assert_eq!(st.focus, WinName::INPUT, "그 창이 없으면 옮기지 않는다");
    }

    /// 시험 플러그인 fixtures/plugins/panel (화면 시험 "Lua 패널"과 같은 것)
    fn panel_fixture() -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/panel/init.lua"))
    }

    /// 창의 화면 자리: `get_view`의 `rect`(틀까지)·`inner`(틀 안)는 Lua 창과 엔진 창(대화 창·입력창) 모두, 그리기 전에 푼 것.
    /// `state().screen`은 화면 크기. zindex 200 이상인 떠 있는 Lua 창은 다른 떠 있는 창(고르기 창) 위에 그린다
    #[test]
    fn window_rects_screen_and_top_layer() {
        let mut h = plugin_src(
            r#"
            local b = porchr.buf.create()
            porchr.buf.set_lines(b, { "맨 위 층 창" })
            porchr.win.open(b, { name = "top", float = { relative = "screen", anchor = "center", width = 20, height = 3, zindex = 200 }, border = "single", padding = { 0, 1 }, focusable = false })
            local pb = porchr.buf.create()
            porchr.buf.set_lines(pb, { "폴더 고르기 같은 고르기 창" })
            OPEN_PICK = function() porchr.win.open(pb, { name = "pick", float = { relative = "screen", anchor = "center", width = 60, height = 12, zindex = 100 }, border = "single", enter = true, modal = true }) end
            porchr.on_ui("resize", function()
              local v, t, i, s = porchr.win.get_view("top"), porchr.win.get_view("transcript"), porchr.win.get_view("input"), porchr.state().screen
              _G.seen = string.format("top %d,%d %dx%d in %d,%d %dx%d | tr %d,%d %dx%d | in %d,%d %dx%d in %d,%d | %dx%d",
                v.rect.row, v.rect.col, v.rect.width, v.rect.height, v.inner.row, v.inner.col, v.inner.width, v.inner.height,
                t.rect.row, t.rect.col, t.rect.width, t.rect.height, i.rect.row, i.rect.col, i.rect.width, i.rect.height, i.inner.row, i.inner.col,
                s.width, s.height)
            end)
            "#,
        )
        .unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        h.fire_ui(&mut st, TEST_SCREEN);
        let seen: String = h.lua.globals().get("seen").unwrap();
        // 내장 기본 배치 (100×30): 대화 창 위 여백 1, 대화 창과 입력창 사이 한 줄, 입력창 3줄(한 줄 테두리)·최소 상태 한 줄
        assert_eq!(seen, "top 13,40 20x3 in 14,42 16x1 | tr 1,0 100x24 | in 26,0 100x3 in 27,1 | 100x30", "그리기 전에 푼 자리");
        // 고르기 창(zindex 100)이 열려도 맨 위 층 창은 그 위에
        h.lua.load("OPEN_PICK()").exec().unwrap();
        h.fire_ui(&mut st, TEST_SCREEN);
        let out = crate::view::screen(&mut st, 100, 30);
        assert!(out.contains("맨 위 층 창") && out.contains("폴더 고르기 같은 고르기 창"), "{out}");
        // zindex를 낮추면 고르기 창 밑 (전처럼)
        h.lua.load(r#"porchr.win.set_config("top", { float = { relative = "screen", anchor = "center", width = 20, height = 3, zindex = 50 } })"#).exec().unwrap();
        h.fire_ui(&mut st, TEST_SCREEN);
        let out = crate::view::screen(&mut st, 100, 30);
        assert!(!out.contains("맨 위 층 창"), "{out}");
    }

    /// 고리 순서: 그리기 전에 배치를 풀어 on_ui("win")이 최종 크기를 알리고, 핸들러가 그 크기로 채운 줄이 첫 그림에
    /// 나온다. resize·session·focus는 처음 한 번, cursor는 엔진 커서가 옮을 때, 핸들러가 바꾼 것도 같은 프레임 안에
    #[test]
    fn on_ui_win_cursor_resize_session_before_drawing() {
        let nvim = nvim_dir().join("init.lua");
        let mut h = PluginHost::load(&[PluginSource::new("porchr-nvim", nvim), PluginSource::new("panel", panel_fixture())]).unwrap();
        let mut st = UiState::new("c26a1e32-3dfe".into(), "/".into(), None);
        h.start(&mut st);
        let full = ratatui::layout::Rect::new(0, 0, 100, 36);
        h.fire_ui(&mut st, full);
        let out = crate::view::screen(&mut st, 100, 36);
        for want in ["┌ 패널 ", "size=22x34", "resize=100x36", "session=c26a1e32", "focus=input", "긴 줄은 창 폭에 맞춰 …"] {
            assert!(out.contains(want), "첫 그림에 {want}:\n{out}");
        }
        press(&mut h, &mut st, "<C-h>");
        h.fire_ui(&mut st, full);
        assert_eq!(st.focus, WinName::intern("panel"), "Ctrl+h로 Lua 창");
        press(&mut h, &mut st, "3");
        press(&mut h, &mut st, "j");
        h.fire_ui(&mut st, full);
        let out = crate::view::screen(&mut st, 100, 36);
        assert!(out.contains("focus=panel") && out.contains("❯ 참외 melon 2"), "숫자 접두 + 창 키 j → on_ui(cursor):\n{out}");
        // 화면이 좁아지면 resize, panel은 떠 있는 창 (포커스가 있으니 보인다), 글 칸 크기는 그대로 알린다
        let narrow = ratatui::layout::Rect::new(0, 0, 80, 36);
        h.fire_ui(&mut st, narrow);
        let out = crate::view::screen(&mut st, 80, 36);
        assert!(out.contains("resize=80x36") && out.contains("사과 apple"), "{out}");
        press(&mut h, &mut st, "<C-l>");
        h.fire_ui(&mut st, narrow);
        assert!(!crate::view::screen(&mut st, 80, 36).contains("사과 apple"), "떠 있는 panel을 나가면 안 보인다");
    }

    /// 고장 난 플러그인 하나: fixtures/plugins/broken이 등록하던 것(키·덮은 키·옵션·창·이벤트·쌓인 일)만
    /// 되돌리고 앞(porchr-nvim)·뒤(panel) 플러그인은 그대로. 사용자 init.lua 차례의 오류도 그것만
    #[test]
    fn a_broken_plugin_is_rolled_back_alone() {
        let broken = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/broken/init.lua"));
        let srcs = [
            PluginSource::new("porchr-nvim", nvim_dir().join("init.lua")),
            PluginSource::new("broken 0.0.0", broken),
            PluginSource::new("panel", panel_fixture()),
        ];
        let (mut h, fails) = PluginHost::load_each(&srcs).unwrap();
        assert_eq!(fails.len(), 1);
        assert_eq!(fails[0].index, 1);
        assert!(fails[0].error.starts_with("broken 0.0.0: ") && fails[0].error.contains("broken/init.lua:7: 일부러 낸 오류"), "이름, 폴더/파일:줄, 오류: {}", fails[0].error);
        assert!(!fails[0].error.contains("traceback"), "첫 줄만");
        assert_eq!(h.loaded, ["porchr-nvim", "panel"], "읽은 것만");
        let hintline: bool = h.lua.globals().get::<Table>("porchr").unwrap().get::<Table>("opt").unwrap().get("hintline").unwrap();
        assert!(!hintline, "고장 난 플러그인이 켠 옵션은 되돌린다 (porchr-nvim의 false)");
        {
            let r = h.reg.borrow();
            assert!(!r.maps.iter().any(|m| m.keys == ["Q"]), "고장 난 플러그인의 키는 없다");
            let j: Vec<_> = r.maps.iter().filter(|m| m.mode == "normal" && m.keys == ["j"] && m.win.is_none()).collect();
            assert_eq!(j.len(), 1);
            assert_eq!(j[0].owner, Some(0), "덮은 porchr-nvim의 j를 되살린다");
        }
        assert!(h.panels.borrow().win(WinName::intern("broken")).is_none(), "고장 난 플러그인의 창은 없다");
        assert!(h.panels.borrow().win(WinName::intern("panel")).is_some(), "뒤 플러그인의 창은 있다");
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        h.fire_ui(&mut st, TEST_SCREEN);
        press(&mut h, &mut st, "<C-h>");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert!(!st.history.iter().any(|n| n.msg.contains("고장 난 플러그인")), "고장 난 플러그인의 이벤트 함수는 없다");
        // 사용자 init.lua 차례만 고장: 그것만
        let dir = crate::testdir::TestDir::new("plugin-user-broken");
        let user = dir.join("init.lua");
        std::fs::write(&user, "porchr.opt.leader = ','\nporchr.keymap.set('normal', 'Z', 'quit')\nerror('사용자 오류')\n").unwrap();
        let (h, fails) = PluginHost::load_each(&[srcs[0].clone(), PluginSource::new("init.lua", user)]).unwrap();
        assert_eq!(fails.len(), 1);
        assert_eq!(h.leader, "<Space>", "porchr.opt를 되돌린다");
        // 앞 플러그인이 잡아 둔 porchr.opt 표가 그대로 맞다 (표를 바꿔 끼우지 않고 그 자리에 다시 채운다)
        let dir2 = crate::testdir::TestDir::new("plugin-opt-ref");
        let (a, b) = (dir2.join("a.lua"), dir2.join("b.lua"));
        std::fs::write(&a, "keep = porchr.opt
porchr.opt.tree_width = 40
").unwrap();
        std::fs::write(&b, "porchr.opt = { tree_width = 50 }
error('x')
").unwrap();
        let (h, fails) = PluginHost::load_each(&[PluginSource::new("a", a), PluginSource::new("b", b)]).unwrap();
        assert_eq!(fails.len(), 1);
        assert!(h.lua.load("return keep == porchr.opt and porchr.opt.tree_width == 40").eval::<bool>().unwrap(), "앞 플러그인의 표 그대로");
        assert!(!h.reg.borrow().maps.iter().any(|m| m.keys == ["Z"]));
    }

    /// 권한 요청이 와도 고르기 창(modal·글 받는 줄)의 포커스를 가져가지 않는다 (거르려고 치던 숫자가 답이 되지 않게),
    /// 답 창에 있는 동안 플러그인이 연 창(enter)은 포커스를 빼앗지 않는다. 화면에 자리가 없는 창은 포커스를 갖지 않고, modal 창이 묶지
    /// 않은 Ctrl+Q는 나가기. 글 받는 줄의 Ctrl+H는 지우기가 아니다. 창 키 묶음을 기다리다 BS로 지운 키는 글 받는 줄에 들어가지 않는다.
    /// 창 밖에서 기다리던 연산자는 버린다
    #[test]
    fn prompt_windows_keep_focus_and_keys() {
        let src = r#"
          b = porchr.buf.create()
          porchr.buf.set_lines(b, { "a", "b" })
          porchr.keymap.set("normal", "gxy", function() end, { win = "pick" })
          porchr.keymap.set("normal", "<Esc>", function() porchr.win.close("pick") end, { win = "pick" })
          function open() porchr.win.open(b, { name = "pick", float = { width = 30, height = 6 }, enter = true, modal = true, prompt = {} }) end
        "#;
        let mut h = nvim_with_user(src);
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        let pick = WinName::intern("pick");
        let text = |st: &UiState| st.panels.borrow().win(WinName::intern("pick")).and_then(|w| w.prompt.as_ref()).map(|p| p.input.text().to_string()).unwrap_or_default();
        h.lua.load("open()").exec().unwrap();
        let _ = h.drain(&mut st);
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(st.focus, pick);
        press(&mut h, &mut st, "x");
        st.ask_settle = std::time::Duration::ZERO;
        for ev in fixture("permission").into_iter().filter(|e| e.seq <= 10) {
            st.apply_event(&ev);
        }
        assert!(!st.transcript.pending.is_empty(), "권한 요청이 있다");
        assert_eq!(st.focus, pick, "고르기 창에 있으면 답 창으로 옮기지 않는다");
        let effects = press(&mut h, &mut st, "1");
        assert!(!effects.iter().any(|e| matches!(e, Effect::RespondPermission { .. })), "숫자가 답이 되지 않는다");
        assert_eq!(text(&st), "x1");
        // 답 창에 있으면 플러그인이 연 창은 포커스를 빼앗지 않는다
        press(&mut h, &mut st, "<Esc>");
        st.set_focus(WinName::PERMISSION);
        h.lua.load("open()").exec().unwrap();
        let _ = h.drain(&mut st);
        assert_eq!(st.focus, WinName::PERMISSION, "답 창의 포커스를 빼앗지 않는다");
        h.lua.load("porchr.win.close('pick')").exec().unwrap();
        let _ = h.drain(&mut st);
        // g x BS a → "ga" (지운 x는 들어가지 않는다)
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        h.lua.load("open()").exec().unwrap();
        let _ = h.drain(&mut st);
        h.fire_ui(&mut st, TEST_SCREEN);
        press(&mut h, &mut st, "gx<BS>a");
        assert_eq!(text(&st), "ga", "지운 x는 들어가지 않는다");
        // Ctrl+H는 글 받는 줄의 지우기가 아니다
        press(&mut h, &mut st, "<C-h>");
        assert_eq!(text(&st), "ga", "Ctrl+H는 지우기가 아니다");
        press(&mut h, &mut st, "<Esc>");
        // Esc를 묶지 않은 modal 창에서 Esc는 창은 두고 포커스만 앞 창으로
        h.lua.load("porchr.win.open(b, { name = 'trap', float = { width = 20, height = 4 }, enter = true, modal = true })").exec().unwrap();
        let _ = h.drain(&mut st);
        assert_eq!(st.focus, WinName::intern("trap"));
        let effects = press(&mut h, &mut st, "<C-q><Esc>");
        assert!(!effects.iter().any(|e| matches!(e, Effect::Quit)), "Ctrl+Q는 나가기가 아니다 (modal이 삼킨다)");
        assert_eq!(st.focus, WinName::INPUT, "묶지 않은 Esc는 포커스만 앞 창으로");
        assert!(st.panels.borrow().win(WinName::intern("trap")).is_some(), "창은 그대로");
        h.lua.load("porchr.win.close('trap')").exec().unwrap();
        let _ = h.drain(&mut st);
        // 입력창 NORMAL에서 d를 친 뒤 창이 열리고 닫히면 그 d는 버린다
        st.set_focus(WinName::INPUT);
        st.input.set_text("한 줄\n두 줄\n세 줄");
        st.input.set_cursor(0);
        press(&mut h, &mut st, "d");
        h.lua.load("open()").exec().unwrap();
        let _ = h.drain(&mut st);
        press(&mut h, &mut st, "a<Esc>");
        assert_eq!(st.focus, WinName::INPUT);
        press(&mut h, &mut st, "j");
        assert_eq!(st.input.text(), "한 줄\n두 줄\n세 줄", "기다리던 연산자를 버린다");
        // 플러그인이 연 창(이벤트)을 키를 치기 전에 닫아도(다른 이벤트) 그 d는 버린다
        press(&mut h, &mut st, "d");
        h.lua.load("open()").exec().unwrap();
        let _ = h.drain(&mut st);
        h.lua.load("porchr.win.close('pick')").exec().unwrap();
        let _ = h.drain(&mut st);
        press(&mut h, &mut st, "j");
        assert_eq!(st.input.text(), "한 줄\n두 줄\n세 줄", "키 없이 닫혀도 그 d는 버린다");
        // 배치에 없는 붙은 창(enter, modal)은 그리기 전에 포커스를 잃는다
        h.lua.load("porchr.win.open(porchr.buf.create(), { name = 'ghost', enter = true, modal = true })").exec().unwrap();
        let _ = h.drain(&mut st);
        assert_eq!(st.focus, WinName::intern("ghost"));
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(st.focus, WinName::INPUT, "화면에 없는 창은 포커스를 갖지 않는다");
        assert_eq!(st.usable(WinName::intern("ghost")), WinName::TRANSCRIPT);
        // 배치 함수가 그 창을 넣고 refresh하면 그리기 전에도 포커스를 받는다
        h.lua.load("porchr.layout.set(function() return { dir = 'row', { win = 'ghost', size = 10 }, { dir = 'col', { win = 'transcript' }, { win = 'input', size = 'content' } } } end)").exec().unwrap();
        h.lua.load("porchr.win.focus('ghost')").exec().unwrap();
        let _ = h.drain(&mut st);
        assert_eq!(st.focus, WinName::intern("ghost"), "배치를 바꾸면 자리는 모름이라 포커스를 받는다");
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(st.focus, WinName::intern("ghost"), "배치에 있으니 그대로");
        h.lua.load("porchr.win.hide('ghost') porchr.win.hide('ghost', false) porchr.win.focus('ghost')").exec().unwrap();
        let _ = h.drain(&mut st);
        assert_eq!(st.focus, WinName::intern("ghost"), "숨겼다 다시 보이면 같은 처리 안에서도");
    }

    /// 답 창에 있어도 사용자가 누른 키의 함수는 Lua 창으로 옮길 수 있다 (이벤트·창 열기는 막는다)
    #[test]
    fn user_key_can_leave_the_answer_pane() {
        let mut h = nvim_with_user(r#"
          local b = porchr.buf.create()
          porchr.win.open(b, { name = "side", float = { width = 20, height = 4 } })
          porchr.keymap.set("normal", "<leader>z", function() porchr.win.focus("side") end, { win = "permission" })
        "#);
        let mut st = UiState::new("s".into(), "/".into(), None);
        st.ask_settle = std::time::Duration::ZERO;
        h.start(&mut st);
        for ev in fixture("permission").into_iter().filter(|e| e.seq <= 10) {
            st.apply_event(&ev);
        }
        h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(st.focus, WinName::PERMISSION);
        h.lua.load("porchr.win.focus('side')").exec().unwrap();
        let _ = h.drain(&mut st);
        assert_eq!(st.focus, WinName::PERMISSION, "키 밖(이벤트·타이머)에서는 막는다");
        press(&mut h, &mut st, "<leader>z");
        assert_eq!(st.focus, WinName::intern("side"), "사용자가 누른 키");
    }

    /// porchr-nvim이 묶은 동작 이름은 모두 엔진 동작이거나 화면 묶음이 등록한 동작이다 (이름은 누를 때 풀어서 읽을 때 오류가 나지 않는다. 오타·이름 바뀜을 여기서 잡는다)
    #[test]
    fn nvim_binds_only_known_action_names() {
        // 화면 묶음(porchr-code)이 등록하는 부품 동작도 아는 이름 (트리 tree.*)
        let h = PluginHost::load(&screen_sources(true)).expect("porchr-nvim과 porchr-code를 읽어야 한다");
        let r = h.reg.borrow();
        let unknown: Vec<String> = r.maps.iter().filter_map(|m| match &m.binding {
            Binding::Action(n) if Action::from_name(n).is_none() && !r.actions.iter().any(|a| &a.name == n) => Some(format!("{} {}", m.mode, n)),
            _ => None,
        }).collect();
        assert!(unknown.is_empty(), "모르는 동작 이름: {unknown:?}");
        assert!(r.maps.len() > 500, "porchr-nvim 키맵을 읽었다");
    }

    /// 엔진의 내장 기본 배치를 그대로 옮긴 배치 함수 (세션 트리는 화면 플러그인 몫이라 엔진의 내장 기본 배치에 없다)
    const BUILTIN_LIKE_LAYOUT: &str = r#"
        porchr.layout.set(function(screen)
          local o = porchr.opt
          return { dir = "row",
            { dir = "col", min = 40,
              { dir = "col", min = 3, pad_top = o.transcript_padding_top,
                { win = "transcript", min = 3 },
                { gap = 1, when_min = 3, when_shown = "progress" },
                { win = "progress", size = 1 },
              },
              { gap = 1, when_min = 6, when_shown = { "permission", "input" } },
              { win = "permission", size = "content", max = { "60%", 8 } },
              { dir = "col", size = "content", max = "50%",
                { win = "input", size = "content", min = 3 },
                { win = "tasks", size = "content" },
                { win = "header", size = 1 },
              },
              { win = "footer", size = 1 },
            },
          }
        end)
    "#;

    /// 배치 함수 (플러그인 API 3, `porchr.layout.set`): 내장 기본 배치를 그대로 옮긴 나무는 같은 화면을 그린다 (답 창·
    /// 좁은 화면·낮은 화면), 왼쪽에 Lua 창을 더하면 그 자리에 붙는다
    #[test]
    fn layout_function_matches_builtin_and_places_lua_windows() {
        let mut h = plugin_src(BUILTIN_LIKE_LAYOUT).unwrap();
        for (w, ht) in [(100u16, 30u16), (140, 30), (80, 24), (100, 9)] {
            let mut st = state();
            let mut plain = state();
            let want = crate::view::screen(&mut plain, w, ht);
            h.start(&mut st);
            h.panels.borrow_mut().layout_dirty = true;
            h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, w, ht));
            assert!(st.panels.borrow().tree.is_some(), "배치 함수가 나무를 돌려준다");
            assert_eq!(crate::view::screen(&mut st, w, ht), want, "{w}x{ht}");
        }
        // 왼쪽에 Lua 창
        let src = format!("{BUILTIN_LIKE_LAYOUT}\nlocal b = porchr.buf.create()\nporchr.buf.set_lines(b, {{ 'Lua 줄' }})\nporchr.win.open(b, {{ name = 'side', border = 'single', title = ' 곁 ' }})\n")
            .replace("return { dir = \"row\",", "return { dir = \"row\", { win = \"side\", size = 20 },");
        let mut h = plugin_src(&src).unwrap();
        let mut st = state();
        h.start(&mut st);
        h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, 100, 30));
        let out = crate::view::screen(&mut st, 100, 30);
        assert!(out.lines().next().unwrap().starts_with("┌ 곁 ─"), "왼쪽 위 끝:\n{out}");
        assert!(out.lines().nth(1).unwrap().starts_with("│Lua 줄"), "{out}");
        let v = st.panels.borrow().win(WinName::intern("side")).unwrap().view;
        assert_eq!((v.width, v.height), (18, 28));
        // 창을 숨기면 배치 함수를 다시 부르고 그 칸은 0 (대화 칸이 넓어진다)
        h.lua.load("porchr.win.hide('side')").exec().unwrap();
        h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, 100, 30));
        assert!(!crate::view::screen(&mut st, 100, 30).contains("Lua 줄"));
    }

    /// 배치 함수가 오류면 알리고 내장 기본 배치로 (다음에 다시 부를 때까지)
    #[test]
    fn layout_function_errors_fall_back_to_builtin() {
        for src in ["porchr.layout.set(function() error('일부러') end)", "porchr.layout.set(function() return { dir = 'diag' } end)", "porchr.layout.set(function() return 3 end)"] {
            let mut h = plugin_src(src).unwrap();
            let mut st = state();
            h.start(&mut st);
            h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, 100, 30));
            assert!(st.panels.borrow().tree.is_none(), "{src}");
            assert!(st.notice.as_ref().is_some_and(|n| n.0.contains("배치")), "알린다: {src}");
            let mut plain = state();
            // 상태 줄 끝의 알림(알림 창 플러그인이 없으면 엔진이 보인다) 앞은 내장 기본 배치와 같다
            let (got, want) = (crate::view::screen(&mut st, 100, 30), crate::view::screen(&mut plain, 100, 30));
            let (got, want) = (got.lines().last().unwrap(), want.lines().last().unwrap().trim_end());
            assert!(got.starts_with(&format!("{want} · 오류: 플러그인 오류 (배치 함수")), "{got:?}");
        }
    }

    #[test]
    fn a_host_without_keys_behaves_like_no_plugins() {
        // 조작 플러그인 없이 화면 묶음만 (`--no-keymap`): 키는 엔진의 내장 키맵이 그대로 받고, 안내·키맵 목록도 그대로
        let mut h = plugin_src("porchr.hl.set('ScreenOnly', { fg = 'red' })").unwrap();
        assert!(!h.has_keys());
        let (mut st, mut plain) = (state(), state());
        h.start(&mut st);
        assert_eq!(st.key_names, plain.key_names);
        // 키맵 목록(porchr.keymap.list())은 플러그인이 없을 때의 내장 키맵 줄 그대로, leader 없음
        let builtin: Vec<[String; 3]> = crate::keymap::BUILTIN.iter().map(|(place, key, a)| [place.label().into_owned(), key.to_string(), a.label().into_owned()]).collect();
        assert_eq!(h.reg.borrow().keymap_list, builtin);
        assert_eq!(h.reg.borrow().leader_name, None);
        st.focus = WinName::INPUT;
        plain.focus = WinName::INPUT;
        press(&mut h, &mut st, "ab<BS>c");
        for k in [KeyCode::Char('a'), KeyCode::Char('b'), KeyCode::Backspace, KeyCode::Char('c')] {
            let _ = plain.handle_key(&KeyEvent::new(k, KeyModifiers::NONE));
        }
        assert_eq!(st.input.text(), plain.input.text());
        assert_eq!(st.input.text(), "ac");
        crate::theme::reset_plugin_hls();
    }

    #[test]
    fn style_names_the_keymap_plugin_and_lua_modules_load() {
        // porchr.style(): 읽는 조작 플러그인의 모양 (화면 플러그인이 읽을 때 안다), 그 플러그인이 고장 나면 nil. 폴더 플러그인의 lua/ 모듈
        let dir = crate::testdir::TestDir::new("plugin-style");
        let km = dir.join("km");
        std::fs::create_dir_all(&km).unwrap();
        std::fs::write(km.join(crate::discover::MANIFEST), "name = \"km\"\nversion = \"0\"\napi = 3\nkind = \"keymap\"\nstyle = \"nvim\"\n").unwrap();
        std::fs::write(km.join("init.lua"), "porchr.mode.define('n', {})").unwrap();
        let sc = dir.join("sc");
        std::fs::create_dir_all(sc.join("lua/sc_mod")).unwrap();
        std::fs::write(sc.join(crate::discover::MANIFEST), "name = \"sc\"\nversion = \"0\"\napi = 3\nkind = \"screen\"\n").unwrap();
        std::fs::write(sc.join("lua/sc_mod/init.lua"), "return { answer = 42 }").unwrap();
        std::fs::write(sc.join("init.lua"), "SEEN_STYLE = porchr.style(); SEEN_MOD = require('sc_mod').answer").unwrap();
        let src = |d: &std::path::Path, keymap: Option<&str>| PluginSource { label: "x".into(), entry: d.join("init.lua"), keymap: keymap.map(String::from), ..Default::default() };
        let h = PluginHost::load(&[src(&km, Some("nvim")), src(&sc, None)]).unwrap();
        assert_eq!(h.lua.globals().get::<String>("SEEN_STYLE").unwrap(), "nvim");
        assert_eq!(h.lua.globals().get::<i64>("SEEN_MOD").unwrap(), 42);
        assert_eq!(h.lua.load("return porchr.style()").eval::<String>().unwrap(), "nvim");
        // 조작 플러그인이 고장 나면 nil
        std::fs::write(km.join("init.lua"), "error('x')").unwrap();
        let (h, fails) = PluginHost::load_each(&[src(&km, Some("nvim")), src(&sc, None)]).unwrap();
        assert_eq!(fails.len(), 1);
        assert!(h.lua.globals().get::<Option<String>>("SEEN_STYLE").unwrap().is_none());
        // 조작 플러그인이 없으면 nil
        let h = PluginHost::load(&[src(&sc, None)]).unwrap();
        assert!(h.lua.load("return porchr.style()").eval::<Option<String>>().unwrap().is_none());
    }

    #[test]
    fn theme_list_and_set_from_lua() {
        // 읽는 동안 porchr.theme.set은 기본 테마(porchr.opt.theme)를 놓고, 다 읽은 뒤에는 이 porchr-ui의 테마를 바꾼다
        let mut h = plugin_src(r#"
            porchr.theme.set("catppuccin-latte")
            LOADING_LIST = #porchr.theme.list()
            porchr.mode.define("n", {})
            porchr.keymap.set("n", "t", function()
                local l = porchr.theme.list()
                NAMES = l[1].name .. "," .. l[2].name .. "," .. l[3].name
                SOURCE = l[1].source
                porchr.theme.set("catppuccin-mocha")
                BAD = pcall(porchr.theme.set, "없는 테마")
            end)
        "#).unwrap();
        assert_eq!(h.theme.as_deref(), Some("catppuccin-latte"));
        assert_eq!(h.lua.globals().get::<i64>("LOADING_LIST").unwrap(), 0, "읽는 동안은 빈 목록");
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        press(&mut h, &mut st, "t");
        assert_eq!(h.lua.globals().get::<String>("NAMES").unwrap(), "terminal,catppuccin-latte,catppuccin-mocha");
        assert_eq!(h.lua.globals().get::<String>("SOURCE").unwrap(), "플러그인 porchr-code.theme");
        assert!(!h.lua.globals().get::<bool>("BAD").unwrap(), "없는 테마는 Lua 오류");
        assert_eq!(crate::theme::current().name, "catppuccin-mocha");
        crate::theme::set_current(crate::theme::test_terminal());
    }

    /// `porchr.opt.tmux_pane_is_vim`: 기본 끔, 조작 플러그인이 켠다 (tmux 패인 `@pane-is-vim`, porchr-ui#35)
    #[test]
    fn tmux_pane_is_vim_option() {
        assert!(!plugin_src("").unwrap().tmux_pane_is_vim);
        assert!(plugin_src("porchr.opt.tmux_pane_is_vim = true").unwrap().tmux_pane_is_vim);
    }

    /// `porchr.opt.scrollbar`: 기본 켬, false면 끈다
    #[test]
    fn scrollbar_option() {
        for (src, want) in [("", true), ("porchr.opt.scrollbar = false", false), ("porchr.opt.scrollbar = 3", true)] {
            let mut st = UiState::new("s".into(), "/".into(), None);
            plugin_src(src).unwrap().host.start(&mut st);
            assert_eq!(st.scrollbar, want, "{src}");
        }
    }

    /// `porchr.opt.mouselinks`: 기본 켬, false면 링크 칸 클릭을 열지 않는다 (porchr#37)
    #[test]
    fn mouselinks_option() {
        assert!(plugin_src("").unwrap().mouselinks);
        assert!(!plugin_src("porchr.opt.mouselinks = false").unwrap().mouselinks);
    }

    #[test]
    fn mouse_buttons_on_click_wheel_anim_and_links() {
        // 조각의 click(Lua 함수·엔진 동작 이름), 창의 on_click(ev), 휠, anim(지금 칸), link(OSC 8 칸)
        let mut h = plugin_src(r#"
            local b = porchr.buf.create()
            local rows = { { { "[fn]", click = function(ev) FN_ROW = ev.row end }, " ", { "[input]", click = "input.toggle" } },
                           { { "line one", data = 7 }, data = { id = "x" } },
                           { { "spin", anim = { frames = { "A", "B" }, ms = 100 } }, " ", { "site", link = "https://example.com" }, " ", { "bad", link = "file:///etc" } } }
            for i = 1, 20 do rows[#rows + 1] = "row " .. i end
            porchr.buf.set_lines(b, rows)
            porchr.win.open(b, { name = "clicky", float = { relative = "screen", row = 2, col = 2, width = 30, height = 6 }, border = "single",
              on_click = function(ev) ON_CLICK = ev.win .. ":" .. ev.row .. ":" .. ev.col .. ":" .. tostring(ev.data and ev.data.id) end })
        "#).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        t.draw(|f| crate::view::draw(f, &mut st)).unwrap();
        let win = WinName::lookup("clicky").unwrap();
        let find = |st: &UiState, text: &str| -> (u16, u16) {
            let buf = t.backend().buffer();
            for y in 0..30u16 {
                let line: String = (0..100u16).map(|x| buf.cell((x, y)).unwrap().symbol().to_string()).collect();
                if let Some(i) = line.find(text) {
                    return (line[..i].chars().count() as u16, y);
                }
            }
            panic!("{text} 없음: {:?}", st.click_rows);
        };
        let (x, y) = find(&st, "[fn]");
        assert!(st.mouse_wins.iter().any(|(n, r)| *n == win && r.contains(ratatui::layout::Position::new(x, y))), "마우스가 누를 창 자리");
        h.mouse_click(&mut st, win, x + 1, y);
        assert_eq!(h.lua.globals().get::<i64>("FN_ROW").unwrap(), 0, "Lua 함수 버튼 (ev.row는 0부터)");
        assert!(h.lua.globals().get::<Option<String>>("ON_CLICK").unwrap().is_none(), "버튼이면 창 on_click은 부르지 않는다");
        let (x, y) = find(&st, "[input]");
        assert!(st.input_shown);
        h.mouse_click(&mut st, win, x, y);
        assert!(!st.input_shown, "엔진 동작 이름 버튼 (input.toggle)");
        let (x, y) = find(&st, "line one");
        h.mouse_click(&mut st, win, x + 2, y);
        assert_eq!(h.lua.globals().get::<String>("ON_CLICK").unwrap(), "clicky:1:2:x", "조각에 click이 없으면 창 on_click, data는 줄 data");
        // anim: 시험은 첫 칸에 멈춰 있다, 다음 칸 때를 안다. link: http(s)만 OSC 8 칸
        assert!(find(&st, "A site").1 > 0 && st.anim_due.is_some());
        let (sx, sy) = find(&st, "site");
        assert!(st.link_map.get(&(sx, sy)).is_some_and(|k| k.url == "https://example.com"), "링크 칸");
        assert!(!st.link_map.values().any(|k| k.url.starts_with("file:")), "http(s)가 아닌 링크는 싣지 않는다");
        // 휠: 세 줄씩, 끝에서 멈춘다
        h.mouse_scroll(win, true, 3);
        assert_eq!(h.panels.borrow().win(win).unwrap().view.top, 3);
        for _ in 0..20 {
            h.mouse_scroll(win, true, 3);
        }
        let (top, cur) = { let p = h.panels.borrow(); let w = p.win(win).unwrap(); (w.view.top, w.cursor) };
        assert_eq!(top, 23 - 4, "줄 23개, 글 칸 4줄");
        assert!(cur >= top, "엔진 커서는 보이는 곳 안으로 따라온다");
        h.mouse_scroll(win, false, 3);
        assert_eq!(h.panels.borrow().win(win).unwrap().view.top, 16);
        // 도는 글이 화면 밖으로 넘어가면 그것 때문에는 깨어나지 않는다
        t.draw(|f| crate::view::draw(f, &mut st)).unwrap();
        assert!(st.anim_due.is_none(), "보이지 않는 anim은 깨우지 않는다");
    }

    #[test]
    fn timers_fire_repeat_stop_and_stop_on_error() {
        let mut h = plugin_src(r#"
            ONCE, REP, BAD = 0, 0, 0
            porchr.timer.start(1, function() ONCE = ONCE + 1 end)
            local t = porchr.timer.start(1, function() REP = REP + 1 end, { rep = true })
            porchr.timer.start(1, function() BAD = BAD + 1; error("x") end, { rep = true })
            STOP = function() return porchr.timer.stop(t) end
        "#).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        assert!(h.deadline(&st).is_some(), "타이머 때에 깨어난다");
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            h.fire_timers(&mut st);
        }
        let g = |n: &str| h.lua.globals().get::<i64>(n).unwrap();
        assert_eq!(g("ONCE"), 1, "한 번");
        assert_eq!(g("REP"), 3, "되풀이");
        assert_eq!(g("BAD"), 1, "오류가 난 타이머는 멈춘다");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("타이머")), "{:?}", st.notice);
        assert!(h.lua.load("return STOP()").eval::<bool>().unwrap());
        assert!(h.deadline(&st).is_none(), "멈추면 깨어날 때가 없다");
        // 읽다가 고장 난 플러그인의 타이머는 지운다
        let dir = crate::testdir::TestDir::new("plugin-timer-broken");
        let bad = dir.join("bad.lua");
        std::fs::write(&bad, "porchr.timer.start(1, function() end, { rep = true }); porchr.hl.set('BrokenHl', { fg = 'red' }); error('x')").unwrap();
        let (h2, fails) = PluginHost::load_each(&[PluginSource::new("bad", bad)]).unwrap();
        assert_eq!(fails.len(), 1);
        assert!(h2.deadline(&st).is_none(), "고장 난 플러그인의 타이머는 남지 않는다");
        assert_eq!(crate::theme::hl_name("BrokenHl"), ratatui::style::Style::new(), "이름표도");
    }

    #[test]
    fn system_runs_in_the_background_with_timeout_stdin_and_kill() {
        let mut h = plugin_src(r#"
            porchr.system({ "sh", "-c", "printf 'out:'; cat; printf ':%s:%s' \"$X\" \"${HOME-unset}\"; printf err >&2; exit 3" }, { stdin = "들어간 글", env = { X = "1", HOME = false } }, function(r) A = r end)
            porchr.system({ "sleep", "5" }, { timeout = 100 }, function(r) B = r end)
            local j = porchr.system({ "sleep", "5" }, {}, function(r) C = r end)
            j:kill()
            OK, ERR = pcall(porchr.system, { "/없는/프로그램" }, {}, function() end)
        "#).unwrap();
        assert!(!h.lua.globals().get::<bool>("OK").unwrap(), "띄우지 못하면 바로 Lua 오류");
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        let mut rx = h.take_jobs().unwrap();
        let started = std::time::Instant::now();
        for _ in 0..3 {
            let done = rx.blocking_recv().unwrap();
            h.job_done(done, &mut st);
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(3), "시간 넘김·kill은 기다리지 않는다");
        let a: Table = h.lua.globals().get("A").unwrap();
        assert_eq!((a.get::<String>("stdout").unwrap(), a.get::<String>("stderr").unwrap(), a.get::<i64>("code").unwrap()), ("out:들어간 글:1:unset".into(), "err".into(), 3), "env: 값은 넣고 false는 물려주지 않는다");
        assert!(!a.get::<bool>("timed_out").unwrap() && !a.get::<bool>("truncated").unwrap());
        let b: Table = h.lua.globals().get("B").unwrap();
        assert!(b.get::<bool>("timed_out").unwrap(), "시간 넘김");
        assert!(b.get::<Option<i64>>("code").unwrap().is_none() && b.get::<Option<i64>>("signal").unwrap().is_some(), "꺼서 끝났다");
        let c: Table = h.lua.globals().get("C").unwrap();
        assert!(!c.get::<bool>("timed_out").unwrap() && c.get::<Option<i64>>("signal").unwrap().is_some(), "job:kill()");
        // 큰 stdin을 다 쓰기 전에 자식의 출력이 차도 멈추지 않는다. 시간 넘김은 손자까지 끄고 기다리지 않는다
        let mut h = plugin_src(r#"
            porchr.system({ "cat" }, { stdin = string.rep("x", 1048576 + 10), timeout = 3000 }, function(r) BIG = r end)
            porchr.system({ "sh", "-c", "sleep 3; true" }, { timeout = 200 }, function(r) GRAND = r end)
        "#).unwrap();
        let mut rx = h.take_jobs().unwrap();
        let started = std::time::Instant::now();
        for _ in 0..2 {
            let done = rx.blocking_recv().unwrap();
            h.job_done(done, &mut st);
        }
        assert!(started.elapsed() < std::time::Duration::from_millis(2500), "손자가 쥔 파이프를 기다리지 않는다: {:?}", started.elapsed());
        let big: Table = h.lua.globals().get("BIG").unwrap();
        assert!(!big.get::<bool>("timed_out").unwrap() && big.get::<bool>("truncated").unwrap(), "1MB 넘는 출력은 자르고 끝까지 돈다");
        assert_eq!(big.get::<String>("stdout").unwrap().len(), 1 << 20);
        let grand: Table = h.lua.globals().get("GRAND").unwrap();
        assert!(grand.get::<bool>("timed_out").unwrap());
        // 정상으로 끝난 작업이 남긴 프로세스(파이프를 쥐지 않은 것)는 끄지 않는다
        let mut h = plugin_src(r#"porchr.system({ "sh", "-c", "sleep 30 >/dev/null 2>&1 & echo $!" }, {}, function(r) LEFT = r end)"#).unwrap();
        let done = h.take_jobs().unwrap().blocking_recv().unwrap();
        h.job_done(done, &mut st);
        let left: Table = h.lua.globals().get("LEFT").unwrap();
        assert_eq!(left.get::<i64>("code").unwrap(), 0);
        let pid: i32 = left.get::<String>("stdout").unwrap().trim().parse().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        // SAFETY: 신호 0은 살아 있나만 본다
        assert_eq!(unsafe { libc::kill(pid, 0) }, 0, "남긴 sleep은 살아 있다");
        unsafe {
            libc::kill(pid, libc::SIGKILL);
        }
    }

    /// 내장 키맵의 키도 누를 때 플러그인이 등록한 동작을 먼저 찾는다 (화면 플러그인의 트리). 키를 묶은 플러그인이 없는
    /// 호스트(`--no-keymap`)와, 모드를 가진 플러그인에서 묶지 않은 키(내장 키맵으로 떨어진다) 둘 다
    #[test]
    fn builtin_keys_call_registered_component_actions() {
        for src in ["", "porchr.mode.define('n', {})"] {
            let mut h = plugin_src(&format!("{src}\nporchr.action.register('tree.toggle', function(ctx) TREE = (TREE or 0) + 1 end)")).unwrap();
            let mut st = UiState::new("s".into(), "/".into(), None);
            h.start(&mut st);
            press(&mut h, &mut st, "<C-t>");
            assert_eq!(h.lua.globals().get::<i64>("TREE").unwrap(), 1, "Ctrl+T는 등록한 tree.toggle ({src:?})");
            // 등록하지 않은 화면 플러그인 동작은 알리기만 (Ctrl+O 세션 고르기: 화면 플러그인의 것)
            press(&mut h, &mut st, "<C-o>");
            assert!(st.notice.as_ref().is_some_and(|(n, _)| n.contains("session.pick")), "세션 고르기는 알리기만 ({src:?}): {:?}", st.notice);
        }
    }

    /// 에이전트 프로세스 닫기 동작 (`session.close_agent`, close_agent.rs): 인자 없으면 지금 세션, `{ id }`면 그 세션. 쉬면 바로 닫을 일,
    /// 턴 중이면 엔진의 확인 창, id가 글이 아니면 오류
    #[test]
    fn close_agent_action() {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState;
        let mut h = plugin_src(r#"
            porchr.mode.define("n", {})
            porchr.keymap.set("n", "a", "session.close_agent")
            porchr.keymap.set("n", "b", function() porchr.action("session.close_agent", { id = "busy" }) end)
            porchr.keymap.set("n", "c", function() BAD = pcall(porchr.action, "session.close_agent", { id = 3 }) end)
        "#).unwrap();
        let mut st = UiState::new("s".into(), "/w".into(), None);
        st.sessions.set_all(vec![info("s", SessionState::Idle, 1, 1), info("busy", SessionState::Running, 2, 2)]);
        h.start(&mut st);
        assert_eq!(press(&mut h, &mut st, "a"), vec![Effect::CloseAgent("s".into())]);
        assert!(press(&mut h, &mut st, "b").is_empty());
        assert_eq!(st.confirm.as_ref().map(|c| c.kind), Some("close_agent"));
        assert_eq!(st.confirm.as_ref().unwrap().yes, vec![Effect::CloseAgent("busy".into())]);
        press(&mut h, &mut st, "c");
        assert!(!h.lua.globals().get::<bool>("BAD").unwrap(), "id는 글");
    }

    /// 트리가 쓰는 인자 동작: sub 만들기(sub를 주면 그 main, 폴더는 main의 폴더)·fork·차례 옮기기·지우기(엔진의 확인 창)·
    /// 이름 바꾸기 창, 인자 검사, `porchr.keymap.lookup`(플러그인 키맵 → 내장 키맵 → nil)
    #[test]
    fn tree_arg_actions_and_keymap_lookup() {
        let mut h = plugin_src(r#"
            porchr.mode.define("n", {})
            porchr.keymap.set("n", "<CR>", "tree.open", { win = "tree" })
            porchr.keymap.set("n", "x", function()
                porchr.action("session.new_sub", { parent = "sub1" })
                porchr.action("session.fork", { id = "m1" })
                porchr.action("session.order.move", { id = "m1", with = "m2" })
                porchr.action("folder.order.move", { cwd = "/a", with = "/b" })
                BAD1 = pcall(porchr.action, "session.delete", { ids = "m1" })
                BAD2 = pcall(porchr.action, "session.order.move", { id = "m1" })
                BAD3 = pcall(porchr.action, "session.fork", { id = 3 })
                LOOK = porchr.keymap.lookup("tree.open") .. "|" .. porchr.keymap.lookup("tree.toggle") .. "|" .. tostring(porchr.keymap.lookup("없는.동작"))
            end)
            porchr.keymap.set("n", "d", function() porchr.action("session.delete", { ids = { "m1", "sub1" } }) end)
            porchr.keymap.set("n", "r", function() porchr.action("session.rename", { id = "m2" }) end)
        "#).unwrap();
        let mut st = UiState::new("m1".into(), "/w".into(), None);
        let at = |id: &str, cwd: &str, parent: Option<&str>| porchr_proto::SessionInfo {
            cwd: cwd.into(),
            parent_session_id: parent.map(String::from),
            ..crate::sessions::tests::info(id, porchr_proto::SessionState::Idle, 1, 1)
        };
        st.sessions.set_all(vec![at("m1", "/w", None), at("sub1", "/w/deep", Some("m1")), at("m2", "/w", None)]);
        h.start(&mut st);
        let effects = press(&mut h, &mut st, "x");
        for want in [
            Effect::NewSubSession { parent: "m1".into(), cwd: "/w".into() },
            Effect::ForkSession { session_id: "m1".into(), then_prompt: None },
            Effect::ReorderSession { session_id: "m1".into(), with: "m2".into() },
            Effect::ReorderFolder { cwd: "/a".into(), with: "/b".into() },
        ] {
            assert!(effects.contains(&want), "{want:?} in {effects:?}");
        }
        for n in ["BAD1", "BAD2", "BAD3"] {
            assert!(matches!(h.lua.globals().get::<LuaValue>(n).unwrap(), LuaValue::Boolean(false)), "{n}: 인자 모양이 틀리면 Lua 오류");
        }
        assert_eq!(h.lua.globals().get::<String>("LOOK").unwrap(), "Enter|Ctrl+T|nil");
        press(&mut h, &mut st, "d");
        let c = st.confirm.take().expect("지우기는 엔진의 확인 창");
        assert!(c.title.contains('2'), "{}", c.title);
        // 이름 바꾸기 창은 화면 플러그인: 등록한 플러그인이 없으면 인자를 주어도 그렇다고
        press(&mut h, &mut st, "r");
        assert!(st.history.iter().any(|n| n.msg.contains("session.rename")), "이름 바꾸기는 화면 플러그인: {:?}", st.history.iter().map(|n| &n.msg).collect::<Vec<_>>());
    }

    /// 탭 동작의 인자 (porchr#46): tab.new{session}은 그 세션을 새 탭에 (모르는 세션은 오류 알림, 지우는 중이면 알리기만), tab.select{index}
    #[test]
    fn tab_actions_with_args() {
        use crate::sessions::tests::info;
        let mut h = plugin_src(r#"
            porchr.mode.define("n", {})
            porchr.keymap.set("n", "x", function()
                porchr.action("tab.new", { session = "없는" })
                porchr.action("tab.new", { session = "지우는" })
                porchr.action("tab.new", { session = "다른" })
            end)
            porchr.keymap.set("n", "y", function()
                porchr.action("tab.select", { index = 1 })
                TAB = porchr.state().tab
            end)
        "#).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        let gone = porchr_proto::SessionInfo { deleting: true, ..info("지우는", porchr_proto::SessionState::Idle, 1, 1) };
        st.sessions.set_all(vec![info("s", porchr_proto::SessionState::Idle, 1, 1), info("다른", porchr_proto::SessionState::Idle, 2, 2), gone]);
        h.start(&mut st);
        let effects = press(&mut h, &mut st, "x");
        assert!(st.history.iter().any(|n| n.msg.contains("없는")), "모르는 세션은 오류 알림: {:?}", st.history.iter().map(|n| &n.msg).collect::<Vec<_>>());
        assert!(st.history.iter().any(|n| n.msg.contains("지우는")), "지우는 중인 세션은 알리기만: {:?}", st.history.iter().map(|n| &n.msg).collect::<Vec<_>>());
        assert_eq!(effects, vec![Effect::AttachSession { id: "다른".into(), focus: Some(WinName::INPUT) }], "그 세션을 새 탭에");
        assert_eq!((st.tabs.count(), st.tab_index(), st.tab.session.as_str()), (2, 2, "다른"));
        // app.rs가 붙는다
        let mut st = st.for_session(&info("다른", porchr_proto::SessionState::Idle, 2, 2));
        let effects = press(&mut h, &mut st, "y");
        assert_eq!(effects, vec![Effect::AttachSession { id: "s".into(), focus: Some(WinName::INPUT) }], "첫 탭으로");
        assert_eq!(st.tab_index(), 1);
    }

    /// buffer.close{index}: 이 탭 목록의 index째를 목록에서 뺀다 (buffer 줄의 ×, 세션은 지우지 않는다). index가 없으면 지금 window의 buffer
    /// (인자 없는 buffer.close와 같다), 없는 번호는 알리기만
    #[test]
    fn buffer_close_takes_an_index() {
        use crate::sessions::tests::info;
        use crate::splits::Buf;
        let mut h = plugin_src(r#"
            porchr.mode.define("n", {})
            porchr.keymap.set("n", "x", function() porchr.action("buffer.close", { index = 2 }) end)
            porchr.keymap.set("n", "y", function() porchr.action("buffer.close", { index = 9 }) end)
            porchr.keymap.set("n", "z", function() porchr.action("buffer.close", {}) end)
        "#).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        st.sessions.set_all(vec![info("s", porchr_proto::SessionState::Idle, 1, 1), info("b", porchr_proto::SessionState::Idle, 2, 2), info("c", porchr_proto::SessionState::Idle, 3, 3)]);
        st.tab.list_push(Buf::Session("b".into()));
        st.tab.list_push(Buf::Session("c".into()));
        h.start(&mut st);
        assert!(press(&mut h, &mut st, "x").is_empty());
        assert_eq!(st.tab.list, vec![Buf::Session("s".into()), Buf::Session("c".into())], "둘째를 뺐다");
        assert!(st.sessions.get("b").is_some(), "세션은 그대로");
        press(&mut h, &mut st, "y");
        assert_eq!(st.tab.list.len(), 2, "없는 번호는 그대로");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains('9')), "{:?}", st.notice);
        // 인자 없이: 지금 window의 buffer(s)를 빼고 그 window는 목록의 다른 세션으로
        let effects = press(&mut h, &mut st, "z");
        assert_eq!(st.tab.list, vec![Buf::Session("c".into())]);
        assert!(matches!(effects.as_slice(), [Effect::AttachSession { id, .. }] if id == "c"), "{effects:?}");
    }

    #[test]
    fn registered_actions_args_callbacks_and_fetch() {
        let mut h = plugin_src(r#"
            porchr.mode.define("n", {})
            porchr.action.register("my.count", function(ctx) LAST = ctx.count or 0; return "돌려준 값" end, { desc = "내 동작" })
            porchr.action.register("my.once", function(ctx) ONCE = ctx.count end, { count = false })
            porchr.action.register("tree.toggle", function() TREE = (TREE or 0) + 1 end)
            ENGINE_OK = pcall(porchr.action.register, "quit", function() end)
            ENGINE_ARG_OK = pcall(porchr.action.register, "canvas.open", function() end)
            porchr.keymap.set("n", "c", "my.count")
            porchr.keymap.set("n", "o", "my.once")
            porchr.keymap.set("n", "t", "tree.toggle")
            porchr.keymap.set("n", "x", function()
                porchr.action("my.count", { a = 1 }, function(ok, v) DIRECT = tostring(ok) .. ":" .. v end)
                porchr.action("session.switch", { id = "다른" }, function(ok) SWITCHED = ok end)
                NOARGS = pcall(porchr.action, "tree.down", { x = 1 })
                UNKNOWN = pcall(porchr.action, "없는.동작")
                MISSING = pcall(porchr.action, "session.switch", { nope = 1 })
                porchr.fetch("sessions", nil, function(ok, list) FETCHED = tostring(ok) .. ":" .. #list end)
                BADFETCH = pcall(porchr.fetch, "모름", nil, function() end)
            end)
        "#).unwrap();
        let g = |h: &PluginHost, n: &str| h.lua.globals().get::<LuaValue>(n).unwrap();
        assert!(matches!(g(&h, "ENGINE_OK"), LuaValue::Boolean(false)), "엔진 동작(부품 동작이 아닌 것)은 덮지 못한다");
        assert!(matches!(g(&h, "ENGINE_ARG_OK"), LuaValue::Boolean(false)), "인자를 받는 엔진 동작도 덮지 못한다 (다른 플러그인의 porchr.action이 코어로 가지 않게)");
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        press(&mut h, &mut st, "3c");
        assert_eq!(h.lua.globals().get::<i64>("LAST").unwrap(), 3, "키맵의 동작 이름은 등록한 Lua 동작이 먼저, ctx.count");
        press(&mut h, &mut st, "3o");
        assert!(matches!(g(&h, "ONCE"), LuaValue::Nil), "count = false면 숫자 접두를 넘기지 않는다");
        press(&mut h, &mut st, "t");
        assert_eq!(h.lua.globals().get::<i64>("TREE").unwrap(), 1, "부품 동작(tree.toggle)은 플러그인이 등록한 것");
        assert!(h.reg.borrow().keymap_list.iter().any(|r| r.iter().any(|c| c == "내 동작")), "키맵 목록에 등록한 동작의 desc");
        let effects = press(&mut h, &mut st, "x");
        assert_eq!(h.lua.globals().get::<String>("DIRECT").unwrap(), "true:돌려준 값", "등록한 동작은 바로 부르고 콜백에 돌려준 값");
        for n in ["UNKNOWN", "MISSING", "BADFETCH"] {
            assert!(matches!(g(&h, n), LuaValue::Boolean(false)), "{n}: Lua 오류");
        }
        // 등록한 플러그인이 없는 화면 플러그인 동작은 Lua 오류가 아니라 알리기만 (키·버튼과 같다)
        assert!(matches!(g(&h, "NOARGS"), LuaValue::Boolean(true)), "화면 플러그인 동작은 오류가 아니다");
        assert!(st.history.iter().any(|n| n.msg.contains("tree.down을(를) 등록한")), "알린다");
        let cb = effects.iter().find_map(|e| match e { Effect::PluginCallback { id, ok: true, value: None } => Some(*id), _ => None }).expect("콜백 일");
        assert!(effects.contains(&Effect::SwitchSession("다른".into())), "인자를 받는 엔진 동작: {effects:?}");
        let pos = |want: &dyn Fn(&Effect) -> bool| effects.iter().position(want).unwrap();
        assert!(pos(&|e| matches!(e, Effect::SwitchSession(_))) < pos(&|e| matches!(e, Effect::PluginCallback { .. })), "콜백은 그 동작의 일 뒤에");
        h.callback(cb, true, None, &mut st);
        assert!(matches!(g(&h, "SWITCHED"), LuaValue::Boolean(true)));
        let fetch = effects.iter().find_map(|e| match e { Effect::Fetch { name, id, .. } if name == "sessions" => Some(*id), _ => None }).expect("fetch 일");
        h.callback(fetch, true, Some(serde_json::json!([{"sessionId": "a"}, {"sessionId": "b"}])), &mut st);
        assert_eq!(h.lua.globals().get::<String>("FETCHED").unwrap(), "true:2", "fetch 답은 콜백으로");
        assert!(h.callback(fetch, true, None, &mut st).is_empty(), "콜백은 한 번만");
    }

    #[test]
    fn a_broken_plugin_rolls_back_its_actions() {
        let dir = crate::testdir::TestDir::new("plugin-actions-broken");
        let (a, b) = (dir.join("a.lua"), dir.join("b.lua"));
        std::fs::write(&a, "porchr.action.register('shared', function() WHO = 'a' end)").unwrap();
        std::fs::write(&b, "porchr.action.register('shared', function() WHO = 'b' end); porchr.action.register('only_b', function() end); error('x')").unwrap();
        let (h, fails) = PluginHost::load_each(&[PluginSource::new("a", a), PluginSource::new("b", b)]).unwrap();
        assert_eq!(fails.len(), 1);
        h.lua.load("porchr.action('shared')").exec().unwrap();
        assert_eq!(h.lua.globals().get::<String>("WHO").unwrap(), "a", "고장 난 플러그인이 덮은 앞 플러그인의 동작을 되살린다");
        assert!(h.lua.load("porchr.action('only_b')").exec().is_err(), "고장 난 플러그인의 동작은 남지 않는다");
    }

    /// 고장 난 플러그인이 알린 슬래시 명령은 빼고, 그 플러그인이 덮은 앞 플러그인의 것은 되살린다
    #[test]
    fn a_broken_plugin_rolls_back_its_slash_commands() {
        let dir = crate::testdir::TestDir::new("plugin-slash-broken");
        let (a, b) = (dir.join("a.lua"), dir.join("b.lua"));
        std::fs::write(&a, "porchr.slash.register('model', { action = 'a.spec' })").unwrap();
        std::fs::write(&b, "porchr.slash.register('model', { action = 'b.spec' }); porchr.slash.register('only_b', { action = 'x' }); error('x')").unwrap();
        let (h, fails) = PluginHost::load_each(&[PluginSource::new("a", a), PluginSource::new("b", b)]).unwrap();
        assert_eq!(fails.len(), 1);
        let got: Vec<(String, String)> = h.reg.borrow().slash.iter().map(|(c, _)| (c.name.clone(), c.action.clone())).collect();
        assert_eq!(got, vec![("model".to_string(), "a.spec".to_string())]);
    }

    #[test]
    fn clock_fixture_loads() {
        // 화면 시험 "버튼"·"타이머"의 시험 플러그인이 API 3 함수로 읽힌다
        let p = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/clock/init.lua"));
        let mut h = PluginHost::load(&[PluginSource::new("clock", p)]).expect("clock");
        assert!(h.panels.borrow().win(WinName::lookup("clock").unwrap()).is_some());
        assert!(h.deadline(&UiState::new("s".into(), "/".into(), None)).is_some(), "타이머");
        let done = h.take_jobs().unwrap().blocking_recv().unwrap();
        assert_eq!(done.stdout, "hello");
        crate::theme::reset_plugin_hls();
    }

    #[test]
    fn read_apis_for_the_status_lines() {
        // 머리줄·진행 줄·바닥 줄이 쓰는 읽기: status()·usage()·keymap.hints()·lookup의 엔진 동작 키,
        // on_ui("status"/"usage"/"search")는 바뀔 때만
        let mut h = plugin_src(r##"
            ST, US, SE = 0, 0, 0
            porchr.on_ui("status", function() ST = ST + 1 end)
            porchr.on_ui("usage", function() US = US + 1 end)
            porchr.on_ui("search", function() SE = SE + 1 end)
            function READ()
                local s = porchr.status()
                local u = porchr.usage().claude
                STATE = tostring(s.state) .. "|" .. tostring(s.in_turn) .. "|" .. tostring(s.asks and s.asks.kind) .. "|" .. tostring(s.turn and s.turn.doing)
                USAGE = u and (u.ts .. "|" .. u.windows[1].name .. "=" .. u.windows[1].utilization) or "nil"
                HINTS = tostring(porchr.keymap.hints())
                STOP = tostring(porchr.keymap.lookup("agent.cancel")) .. "|" .. tostring(porchr.keymap.lookup("ask.focus")) .. "|" .. tostring(porchr.keymap.lookup("prompt.submit"))
            end
        "##).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        let g = |h: &PluginHost, n: &str| h.lua.globals().get::<i64>(n).unwrap();
        let gs = |h: &PluginHost, n: &str| h.lua.globals().get::<String>(n).unwrap();
        assert_eq!((g(&h, "ST"), g(&h, "US"), g(&h, "SE")), (1, 1, 1), "처음 한 번");
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!((g(&h, "ST"), g(&h, "US"), g(&h, "SE")), (1, 1, 1), "바뀌지 않으면 부르지 않는다");
        let rl = porchr_proto::RateLimit { five_hour: Some(0.4), ..Default::default() };
        st.usage.update(porchr_proto::rpc::AgentUsage { agent: "claude".into(), rate_limit: rl, ts: 9_000, session_id: "s".into(), source: Default::default() });
        // 권한 요청까지 (seq 11: 답하기 전)
        for ev in fixture("permission").into_iter().take_while(|e| e.seq <= 11) {
            st.apply_event(&ev);
        }
        // 턴의 경과 초도 상태다: 도는 사이 초가 넘어가면 한 번 더 알린다. 앞날에 시작한 것으로 두어 0초에 멈춘다
        st.transcript.status.turn_started = Some(u64::MAX);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!((g(&h, "ST"), g(&h, "US"), g(&h, "SE")), (2, 2, 1), "상태·사용량이 바뀌면");
        h.lua.globals().get::<Function>("READ").unwrap().call::<()>(()).unwrap();
        assert_eq!(gs(&h, "STATE"), "awaiting_permission|true|permission|tool");
        assert_eq!(gs(&h, "USAGE"), "9000|five_hour=0.4");
        assert_eq!(gs(&h, "HINTS"), "nil", "키를 묶은 플러그인이 없으면 nil (내장 키맵 안내)");
        assert_eq!(gs(&h, "STOP"), "Ctrl+X|Tab|Enter", "엔진 동작은 안내 글의 키 이름 (답 창은 Tab), 전역 키가 없으면 창 안 내장 키");
    }

    #[test]
    fn agents_status_and_check() {
        // 에이전트 CLI 상태: porchr.agents()는 이름 → 상태 (모르면 nil 칸), on_ui("agents")는 바뀔 때만,
        // porchr.fetch("agent_check")는 코어에 묻는 일 (인자를 주지 않으면 지금 세션의 에이전트는 엔진이 채운다)
        let mut h = plugin_src(r##"
            AG = 0
            porchr.on_ui("agents", function() AG = AG + 1 end)
            function READ()
                local a = porchr.agents().claude
                AGENT = a and (tostring(a.command) .. "|" .. tostring(a.found) .. "|" .. tostring(a.version) .. "|" .. tostring(a.login)) or "nil"
            end
            porchr.mode.define("n", {})
            porchr.keymap.set("n", "x", function() porchr.fetch("agent_check", nil, function(ok, v) CHECKED = ok end) end)
            porchr.keymap.set("n", "l", function() porchr.action("agent.login", { agent = "grok" }) end)
            porchr.keymap.set("n", "m", function() porchr.action("agent.login", {}) end)
            porchr.keymap.set("n", "s", function() porchr.action("session.new", { agent = "grok", model = "grok-4.7", effort = "high", permission_mode = "auto", cwd = "/x" }) end)
            porchr.keymap.set("n", "e", function() porchr.action("session.new", { model = "opus" }) end)
        "##).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        let g = |h: &PluginHost, n: &str| h.lua.globals().get::<i64>(n).unwrap();
        let gs = |h: &PluginHost, n: &str| h.lua.globals().get::<String>(n).unwrap();
        h.lua.globals().get::<Function>("READ").unwrap().call::<()>(()).unwrap();
        assert_eq!(gs(&h, "AGENT"), "nil", "받기 전에는 없다");
        let s = |found, login: Option<bool>| porchr_proto::rpc::AgentStatus { agent: "claude".into(), command: "claude".into(), found, version: None, login, login_checked: login.is_some(), display_name: None, permission_modes: vec![], models: vec![] };
        let warn = st.agents.set_all(vec![s(None, Some(false))], None, "claude");
        assert_eq!(warn.len(), 1, "지난번 로그인 안 됨도 붙을 때 알린다");
        h.push_state(&mut st);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(g(&h, "AG"), 2, "바뀌면");
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(g(&h, "AG"), 2, "바뀌지 않으면 부르지 않는다");
        h.lua.globals().get::<Function>("READ").unwrap().call::<()>(()).unwrap();
        assert_eq!(gs(&h, "AGENT"), "claude|nil|nil|false");
        assert!(st.agents.update(porchr_proto::rpc::AgentStatus { version: Some("2.1.335".into()), ..s(Some(true), Some(true)) }, "claude").is_none());
        h.push_state(&mut st);
        h.lua.globals().get::<Function>("READ").unwrap().call::<()>(()).unwrap();
        assert_eq!(gs(&h, "AGENT"), "claude|true|2.1.335|true");
        let e = press(&mut h, &mut st, "x");
        assert!(matches!(e.as_slice(), [Effect::Fetch { name, args, .. }] if name == "agent_check" && args.is_null()), "{e:?}");
        // 에이전트를 댄 로그인, 고른 것을 다 넘기는 새 세션 (에이전트를 대지 않으면 기본 에이전트)
        assert_eq!(press(&mut h, &mut st, "l"), vec![Effect::AgentLogin { agent: "grok".into() }]);
        assert_eq!(press(&mut h, &mut st, "m"), vec![Effect::AgentLogin { agent: "claude".into() }]);
        let pick = crate::state::NewPick { agent: Some("grok".into()), model: Some("grok-4.7".into()), effort: Some("high".into()), permission_mode: Some("auto".into()) };
        assert_eq!(press(&mut h, &mut st, "s"), vec![Effect::NewPickedSession { pick, cwd: Some("/x".into()) }]);
        let pick = crate::state::NewPick { model: Some("opus".into()), ..Default::default() };
        assert_eq!(press(&mut h, &mut st, "e"), vec![Effect::NewPickedSession { pick, cwd: None }]);
    }

    #[test]
    fn pinned_list_and_on_ui() {
        // 설정 파일 [[pinned]]: porchr.pinned()는 적은 차례 그대로 (없는 칸은 nil, 코어가 모르는 에이전트도), on_ui("pinned")는 바뀔 때만
        let mut h = plugin_src(r##"
            PN = 0
            porchr.on_ui("pinned", function() PN = PN + 1 end)
            function READ()
                local t = {}
                for _, p in ipairs(porchr.pinned()) do
                    t[#t + 1] = p.name .. "|" .. p.agent .. "|" .. tostring(p.model) .. "|" .. tostring(p.effort) .. "|" .. tostring(p.permission_mode)
                end
                LIST = table.concat(t, ";")
            end
        "##).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        let g = |h: &PluginHost, n: &str| h.lua.globals().get::<i64>(n).unwrap();
        let gs = |h: &PluginHost, n: &str| h.lua.globals().get::<String>(n).unwrap();
        h.lua.globals().get::<Function>("READ").unwrap().call::<()>(()).unwrap();
        assert_eq!(gs(&h, "LIST"), "", "받기 전에는 빈 목록");
        assert_eq!(g(&h, "PN"), 1, "처음 한 번");
        let pin = |name: &str, agent: &str, model: Option<&str>, effort: Option<&str>, mode: Option<&str>| porchr_proto::rpc::PinnedSpec {
            name: name.into(),
            agent: agent.into(),
            model: model.map(Into::into),
            effort: effort.map(Into::into),
            permission_mode: mode.map(Into::into),
        };
        st.pinned = vec![pin("코딩용", "claude", Some("opus"), Some("xhigh"), Some("auto")), pin("남의도구", "codex", Some("gpt-9"), None, None)];
        h.push_state(&mut st);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(g(&h, "PN"), 2, "바뀌면");
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(g(&h, "PN"), 2, "바뀌지 않으면 부르지 않는다");
        h.lua.globals().get::<Function>("READ").unwrap().call::<()>(()).unwrap();
        assert_eq!(gs(&h, "LIST"), "코딩용|claude|opus|xhigh|auto;남의도구|codex|gpt-9|nil|nil");
        st.pinned.clear();
        h.push_state(&mut st);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(g(&h, "PN"), 3, "비어도 알린다");
        h.lua.globals().get::<Function>("READ").unwrap().call::<()>(()).unwrap();
        assert_eq!(gs(&h, "LIST"), "");
    }

    #[test]
    fn read_apis_for_the_tree() {
        // 트리가 쓰는 읽기: sessions() 칸, state().launch_cwd, transcript.*, register.set, on_ui("sessions")
        let mut h = plugin_src(r##"
            SESS = 0
            porchr.on_ui("sessions", function() SESS = SESS + 1 end)
            porchr.mode.define("n", {})
            porchr.keymap.set("n", "r", function()
                local me
                for _, s in ipairs(porchr.sessions()) do if s.session_id == "s" then me = s end end
                ROW = me.order .. "|" .. me.queued_messages .. "|" .. me.flow_step.name .. "#" .. me.flow_step.index .. "|" .. tostring(me.adopted_from.fork) .. "|" .. me.agent_session_id
                CWD = porchr.state().launch_cwd
                TURN1 = porchr.transcript.turn_of(1)
                TURN_LAST = porchr.transcript.turn_of(LAST_SEQ)
                local b = porchr.transcript.current_block()
                BLOCK = b and (b.kind .. ":" .. b.text)
                porchr.register.set("넣은 글")
                porchr.transcript.jump(1)
            end)
        "##).unwrap();
        let mut st = state();
        st.launch_cwd = Some("/w".into());
        let mut me = crate::sessions::tests::info("s", porchr_proto::SessionState::Idle, 1, 1);
        me.order = Some(7);
        me.queued_messages = 2;
        me.flow_id = Some("f".into());
        me.flow_step = Some(3);
        me.flow_step_name = Some("분석".into());
        me.agent_session_id = Some("claude-id".into());
        me.adopted_from = Some(porchr_proto::AdoptedFrom { agent_session_id: "x".into(), fork: true, title: None });
        st.sessions.set_all(vec![me]);
        h.start(&mut st);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        let g = |h: &PluginHost, n: &str| h.lua.globals().get::<i64>(n).unwrap();
        assert_eq!(g(&h, "SESS"), 1, "처음 한 번");
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(g(&h, "SESS"), 1, "바뀌지 않으면 부르지 않는다");
        st.sessions.list[0].title = Some("새 이름".into());
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(g(&h, "SESS"), 2, "세션 목록이 바뀌면");
        st.selected = st.transcript.items.len() - 1;
        h.lua.globals().set("LAST_SEQ", st.transcript.last_seq).unwrap();
        let effects = press(&mut h, &mut st, "r");
        assert_eq!(h.lua.globals().get::<String>("ROW").unwrap(), "7|2|분석#3|true|claude-id");
        assert_eq!(h.lua.globals().get::<String>("CWD").unwrap(), "/w");
        let turns = st.transcript.turn_starts().len() as i64;
        assert!(turns >= 1);
        assert_eq!((g(&h, "TURN1"), g(&h, "TURN_LAST")), (if st.transcript.seqs.first() == Some(&1) && st.transcript.is_turn_start(0) { 1 } else { 0 }, turns));
        assert!(h.lua.globals().get::<String>("BLOCK").unwrap().contains(':'), "지금 블록 종류:글");
        assert_eq!(st.register.text, "넣은 글", "레지스터");
        assert!(effects.is_empty(), "클립보드 옵션이 없으면 시스템 클립보드는 그대로");
    }

    /// porchr#28: sessions()의 tokens (모델마다 토큰·정가 어림 비용, 본 고리만 센 턴), 합이 바뀌면 on_ui("sessions")
    #[test]
    fn sessions_carry_tokens() {
        let mut h = plugin_src(r##"
            SESS = 0
            porchr.on_ui("sessions", function()
                SESS = SESS + 1
                local t = porchr.sessions()[1].tokens
                if not t then ROW = "nil" return end
                local m = t.models[1]
                ROW = t.turns .. "|" .. tostring(t.main_loop_only) .. "|" .. #t.models .. "|" .. m.model .. "|" .. m.input_tokens .. "|" .. m.output_tokens
                    .. "|" .. m.cache_read_tokens .. "|" .. m.cache_write_tokens .. "|" .. tostring(m.cost_usd)
            end)
        "##).unwrap();
        let mut st = state();
        st.sessions.set_all(vec![crate::sessions::tests::info("s", porchr_proto::SessionState::Idle, 1, 1)]);
        h.start(&mut st);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        let g = |h: &PluginHost, n: &str| h.lua.globals().get::<String>(n).unwrap();
        assert_eq!(g(&h, "ROW"), "nil", "아직 센 턴이 없으면 nil");
        let m = porchr_proto::ModelTokens { model: "claude-opus-5-5".into(), input_tokens: 4, output_tokens: 41, cache_read_tokens: 28623, cache_write_tokens: 21763, cost_usd: Some(0.5) };
        st.sessions.list[0].tokens = Some(porchr_proto::SessionTokens { turns: 2, models: vec![m.clone()], main_loop_only: false });
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(g(&h, "ROW"), "2|false|1|claude-opus-5-5|4|41|28623|21763|0.5");
        let before = h.lua.globals().get::<i64>("SESS").unwrap();
        st.sessions.list[0].tokens = Some(porchr_proto::SessionTokens { turns: 3, models: vec![porchr_proto::ModelTokens { cost_usd: None, ..m }], main_loop_only: true });
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        assert_eq!(h.lua.globals().get::<i64>("SESS").unwrap(), before + 1, "합이 바뀌면 다시 부른다");
        assert_eq!(g(&h, "ROW"), "3|true|1|claude-opus-5-5|4|41|28623|21763|nil", "비용을 모르면 nil");
    }

    /// 글 받는 줄 `on_paste`: 붙여 넣은 글을 넣기 전에 그 창이 다듬는다 (nil이면 그대로, 한 줄이면 그 뒤에도 줄바꿈은 빈칸).
    /// `porchr.state().cwd`는 지금 세션의 폴더
    #[test]
    fn prompt_on_paste_shapes_pasted_text_and_state_has_the_session_folder() {
        let mut h = plugin_src(r##"
            local b = porchr.buf.create()
            porchr.win.open(b, { name = "pick", float = { relative = "screen", row = 0, col = 0, width = 30, height = 3 }, enter = true, modal = true,
              prompt = { on_paste = function(t) if t == "그대로" then return nil end return (t:gsub("[\r\n]+$", "")) end } })
            CWD = function() return porchr.state().cwd end
        "##)
        .unwrap();
        let mut st = state();
        h.start(&mut st);
        h.fire_ui(&mut st, ratatui::layout::Rect::new(0, 0, 80, 24));
        assert_eq!(st.focus, WinName::intern("pick"));
        let text = |h: &PluginHost| h.lua.load(r#"return porchr.win.get_prompt("pick")"#).eval::<String>().unwrap();
        h.prompt_paste(&mut st, "/a/b\n");
        assert_eq!(text(&h), "/a/b", "끝 줄바꿈은 그 창이 뗐다");
        h.prompt_paste(&mut st, "\nc\n");
        assert_eq!(text(&h), "/a/b c", "가운데 줄바꿈은 엔진이 빈칸으로");
        h.prompt_paste(&mut st, "그대로");
        assert_eq!(text(&h), "/a/b c그대로", "nil이면 그대로");
        h.push_state(&mut st);
        assert_eq!(h.lua.load("return CWD()").eval::<String>().unwrap(), st.cwd);
    }

    /// 이어받기 동작 (adopt_api.rs): 인자 모양을 보고, 이어받기는 콜백을 일에 싣고(코어의 답과 함께), 충돌 창은 엔진 확인 창
    /// (예·fork의 이어받기가 콜백을 싣는다). 에이전트 세션 목록은 뒤에서 묻는 fetch
    #[test]
    fn adopt_actions_check_args_and_carry_the_callback() {
        let mut h = plugin_src(r##"
            porchr.mode.define("n", {})
            porchr.keymap.set("n", "a", function()
                porchr.action("session.adopt_id", { key = "a1", label = "바깥", fork = true }, function(ok, r) GOT = tostring(ok) .. ":" .. r.status end)
            end)
            porchr.keymap.set("n", "c", function()
                porchr.action("session.adopt_conflict", { key = "a1", agent_session_id = "aaaa1111-x", open = { pid = 7, kind = "interactive" } }, function(ok) NO = ok end)
            end)
            porchr.keymap.set("n", "f", function() porchr.fetch("agent_sessions", nil, function() end) end)
            BAD_FORK = pcall(porchr.action, "session.adopt_id", { key = "a1", fork = "yes" })
            BAD_KEY = pcall(porchr.action, "session.adopt_id", { label = "x" })
            BAD_OPEN = pcall(porchr.action, "session.adopt_conflict", { key = "a1", agent_session_id = "x", open = "pid 7" })
        "##)
        .unwrap();
        let mut st = state();
        h.start(&mut st);
        let g = |h: &PluginHost, n: &str| h.lua.globals().get::<LuaValue>(n).unwrap();
        assert!(matches!((g(&h, "BAD_FORK"), g(&h, "BAD_KEY"), g(&h, "BAD_OPEN")), (LuaValue::Boolean(false), LuaValue::Boolean(false), LuaValue::Boolean(false))), "모양이 틀리거나 없는 인자는 Lua 오류");
        let effects = press(&mut h, &mut st, "a");
        let cb = match effects.as_slice() {
            [Effect::Adopt { agent, key, label, fork: true, cwd: None, cb: Some(id) }] if agent == "claude" && key == "a1" && label == "바깥" => *id,
            other => panic!("{other:?}"),
        };
        let _ = h.callback(cb, true, Some(json!({ "status": "forked", "session_id": "n1", "agent_session_id": "aaaa1111-x" })), &mut st);
        assert_eq!(h.lua.globals().get::<String>("GOT").unwrap(), "true:forked", "코어의 답과 함께");
        assert!(press(&mut h, &mut st, "c").is_empty());
        let c = st.confirm.as_ref().expect("충돌 창");
        assert!(c.lines[0].contains("pid 7 · interactive") && c.cb_in_effects, "{:?}", c.lines);
        assert!(matches!(c.alt.as_deref(), Some([Effect::Adopt { fork: true, cb: Some(_), .. }])), "{:?}", c.alt);
        st.confirm = None;
        let effects = press(&mut h, &mut st, "f");
        assert!(matches!(effects.as_slice(), [Effect::Fetch { name, .. }] if name == "agent_sessions"), "{effects:?}");
    }

    /// 세션 spec: `porchr.models()`·`status().spec`(모델 표시 이름), 동작 `session.spec.set`(인자 검사, 콜백은 코어의 답과 함께), 입력창
    /// `/model`·`/effort`(화면 묶음이 `porchr.slash.register`로 알린 것)는 에이전트에 보내지 않고 화면 플러그인의 `session.spec`을 연다
    /// (턴 중에도, 인자는 그 값, 쓴 명령은 지운다). `/models`·글 가운데의 `/model`은 그대로 질문이다
    #[test]
    fn spec_reads_action_and_slash_commands_open_the_window() {
        let mut h = plugin_src(r##"
            porchr.mode.define("n", {})
            porchr.action.register("session.spec", function(ctx)
              OPENED = (OPENED or 0) + 1
              ARG = (ctx.args and (ctx.args.model or ctx.args.effort)) or "-"
            end)
            porchr.slash.register("model", { action = "session.spec", arg = "model" })
            porchr.slash.register("/effort", { action = "session.spec", arg = "effort" })
            local function send(t) porchr.action("input.set", { text = t }); porchr.action("prompt.submit") end
            porchr.keymap.set("n", "m", function() send("/model  claude-opus-4-8 ") end)
            porchr.keymap.set("n", "e", function() send("/effort") end)
            porchr.keymap.set("n", "x", function() send("/models") end)
            porchr.keymap.set("n", "s", function()
              porchr.action("session.spec.set", { model = "opus", effort = "max" }, function(ok, r) GOT = tostring(ok) .. ":" .. r.delivery .. ":" .. tostring(r.spec.pending) end)
            end)
            porchr.keymap.set("n", "r", function()
              local m = porchr.models()
              local sp = porchr.status().spec
              READ = #m .. ":" .. m[1].value .. ":" .. table.concat(m[1].effort_levels, ",") .. ":" .. tostring(m[2].supports_effort) .. "|" ..
                sp.model .. ":" .. tostring(sp.model_name) .. ":" .. sp.model_origin .. ":" .. tostring(sp.effort_differs)
            end)
            BAD = pcall(porchr.action, "session.spec.set", { model = 3 })
        "##)
        .unwrap();
        let mut st = state();
        st.transcript.status.state = Some(porchr_proto::SessionState::Running);
        st.sessions.update(crate::sessions::tests::info("s", porchr_proto::SessionState::AwaitingPermission, 1, 1));
        st.sessions.list[0].spec = Some(porchr_proto::AgentSpec {
            model: Some("opus".into()),
            model_origin: Some(porchr_proto::ValueOrigin::Session),
            effort_differs: true,
            ..Default::default()
        });
        let ev = porchr_proto::Event {
            seq: 900,
            session_id: "s".into(),
            ts: 1,
            body: porchr_proto::EventBody::AvailableModels(porchr_proto::AvailableModels {
                models: vec![
                    porchr_proto::AgentModel {
                        value: "opus".into(),
                        display_name: Some("Opus 5.5".into()),
                        description: None,
                        resolved_model: Some("claude-opus-5-5".into()),
                        supports_effort: Some(true),
                        effort_levels: vec!["low".into(), "high".into()],
                    },
                    porchr_proto::AgentModel { value: "x".into(), display_name: None, description: None, resolved_model: None, supports_effort: Some(false), effort_levels: vec![] },
                ],
                login: None,
            }),
        };
        st.apply_event(&serde_json::from_value(serde_json::to_value(&ev).unwrap()).unwrap());
        h.start(&mut st);
        assert!(matches!(h.lua.globals().get::<LuaValue>("BAD").unwrap(), LuaValue::Boolean(false)), "글이 아닌 칸은 Lua 오류");
        h.push_state(&mut st);
        press(&mut h, &mut st, "r");
        assert_eq!(h.lua.globals().get::<String>("READ").unwrap(), "2:opus:low,high:false|opus:Opus 5.5:session:true");
        let e = press(&mut h, &mut st, "m");
        assert!(!e.iter().any(|x| matches!(x, Effect::Prompt(_))), "보내지 않는다: {e:?}");
        assert_eq!((h.lua.globals().get::<i64>("OPENED").unwrap(), h.lua.globals().get::<String>("ARG").unwrap()), (1, "claude-opus-4-8".to_string()), "턴 중에도 연다, 값은 뒤 글");
        assert!(st.input.is_empty(), "쓴 명령은 지운다");
        press(&mut h, &mut st, "e");
        assert_eq!((h.lua.globals().get::<i64>("OPENED").unwrap(), h.lua.globals().get::<String>("ARG").unwrap()), (2, "-".to_string()), "값이 없으면 빈 표");
        press(&mut h, &mut st, "x");
        assert_eq!(h.lua.globals().get::<i64>("OPENED").unwrap(), 2, "/models는 창이 아니다");
        assert_eq!(st.input.text(), "/models", "턴 중이라 보내지 못하고 남는다");
        let e = press(&mut h, &mut st, "s");
        let cb = match e.as_slice() {
            [Effect::SpecSet { session_id, model: Some(m), effort: Some(f), permission_mode: None, cb: Some(id) }] if session_id == "s" && m == "opus" && f == "max" => *id,
            other => panic!("{other:?}"),
        };
        let _ = h.callback(cb, true, Some(json!({ "spec": { "model": "opus", "pending": true }, "delivery": "turn_end" })), &mut st);
        assert_eq!(h.lua.globals().get::<String>("GOT").unwrap(), "true:turn_end:true", "코어의 답과 함께");
    }

    /// porchr가 맡는 슬래시 명령 (`porchr.slash.register`): 보낸 글이 그 명령이면 에이전트에 보내지 않고 그 동작을 부른다 (턴이 도는 중에도,
    /// 쓴 명령은 지운다). 플러그인 동작(인자 그대로), 엔진 동작, 인자를 받는 엔진 동작(늘 주는 인자), 다른 이름. 받을 칸이 없는데 뒤에 글이 있으면
    /// 에이전트에 간다. 없는 동작은 알린다. 같은 이름은 늦게 알린 것이 이긴다. `porchr.slash.list()`, 메뉴 줄의 `porchr`, 이름 검사
    #[test]
    fn slash_commands_run_their_action_instead_of_being_sent() {
        let mut h = plugin_src(r##"
            porchr.mode.define("n", {})
            porchr.action.register("keymap.list", function(ctx) HELP = (HELP or 0) + 1 end)
            porchr.action.register("session.adopt", function(ctx) ADOPT = (ctx.args and ctx.args.text) or "-" end)
            porchr.slash.register("help", { action = "nothing", desc = "앞 것" })
            porchr.slash.register("help", { action = "keymap.list", desc = "키맵" })
            porchr.slash.register("resume", { action = "session.adopt", arg = "text", aliases = { "/continue" }, hint = "[id]" })
            porchr.slash.register("login", { action = "agent.login" })
            porchr.slash.register("plan", { action = "session.spec.set", args = { permission_mode = "plan" } })
            porchr.slash.register("nope", { action = "no.such.action" })
            local function send(t) porchr.action("input.set", { text = t }); porchr.action("prompt.submit") end
            for k, t in pairs({ h = "/help", r = "/continue 1a2b", l = "/login", p = "/plan", P = "/plan 계획해줘", n = "/nope", m = "/resume" }) do
              porchr.keymap.set("n", k, function() send(t) end)
            end
            local l = porchr.slash.list()
            LIST = #l .. ":" .. l[1].name .. ":" .. l[1].desc .. ":" .. l[2].aliases[1] .. ":" .. l[2].arg .. ":" .. l[4].args.permission_mode
            BADNAME = pcall(porchr.slash.register, "a b", { action = "x" }) or pcall(porchr.slash.register, "ab", { action = "x", aliases = { "c d" } })
            NOACTION = pcall(porchr.slash.register, "x", {})
        "##)
        .unwrap();
        let mut st = state();
        st.transcript.status.state = Some(porchr_proto::SessionState::Running);
        h.start(&mut st);
        let g = |h: &PluginHost, n: &str| h.lua.globals().get::<LuaValue>(n).unwrap();
        assert_eq!(h.lua.globals().get::<String>("LIST").unwrap(), "5:help:키맵:continue:text:plan", "같은 이름은 늦게 알린 것, `/`는 뗀다");
        assert!(matches!((g(&h, "BADNAME"), g(&h, "NOACTION")), (LuaValue::Boolean(false), LuaValue::Boolean(false))), "이름·동작 검사는 Lua 오류");
        let e = press(&mut h, &mut st, "h");
        assert!(!e.iter().any(|x| matches!(x, Effect::Prompt(_))), "보내지 않는다 (턴 중에도): {e:?}");
        assert_eq!((h.lua.globals().get::<i64>("HELP").unwrap(), st.input.is_empty()), (1, true), "플러그인 동작, 쓴 명령은 지운다");
        press(&mut h, &mut st, "r");
        assert_eq!(h.lua.globals().get::<String>("ADOPT").unwrap(), "1a2b", "다른 이름, 뒤 글은 그 칸으로");
        press(&mut h, &mut st, "m");
        assert_eq!(h.lua.globals().get::<String>("ADOPT").unwrap(), "-", "받을 칸이 있으면 글이 없어도 (빈 표)");
        assert_eq!(press(&mut h, &mut st, "l"), vec![Effect::AgentLogin { agent: "claude".into() }], "엔진 동작");
        let e = press(&mut h, &mut st, "p");
        assert!(matches!(e.as_slice(), [Effect::SpecSet { permission_mode: Some(m), model: None, effort: None, .. }] if m == "plan"), "인자를 받는 엔진 동작: {e:?}");
        press(&mut h, &mut st, "P");
        assert_eq!(st.input.text(), "/plan 계획해줘", "받을 칸이 없는데 뒤에 글이 있으면 에이전트에 (턴 중이라 남는다)");
        st.input.clear();
        press(&mut h, &mut st, "n");
        assert!(st.history.iter().any(|n| n.msg.contains("no.such.action")), "없는 동작은 알린다: {:?}", st.history.iter().map(|n| &n.msg).collect::<Vec<_>>());
        // 슬래시 메뉴: porchr 명령은 porchr 표시
        st.focus = WinName::INPUT;
        st.vi_normal = false;
        for c in "/he".chars() {
            st.input.insert_char(c);
        }
        st.completion_refresh();
        let menu = crate::pickers_api::completion(&st);
        let help = menu["items"].as_array().unwrap().iter().find(|i| i["label"] == "help").expect("porchr 명령도 메뉴에");
        assert_eq!((help["porchr"].as_bool(), help["desc"].as_str()), (Some(true), Some("키맵")));
        // 플러그인을 다시 읽기 전: 표를 지운다 (호스트가 없으면 다 에이전트에 간다)
        st.forget_plugins();
        assert!(st.slash_commands.is_empty() && st.action_calls.is_empty());
    }

    /// 아직 받지 않은 seq의 턴은 0, 다른 세션의 메시지로 뛰기 (`porchr.transcript.jump(seq, session)`)
    #[test]
    fn transcript_turn_of_future_and_jump_to_another_session() {
        let mut h = plugin_src(r##"
            porchr.mode.define("n", {})
            porchr.keymap.set("n", "s", function() FUTURE = porchr.transcript.turn_of(999999) end)
            porchr.keymap.set("n", "o", function() porchr.transcript.jump(12, "old-0001") end)
        "##)
        .unwrap();
        let mut st = state();
        h.start(&mut st);
        press(&mut h, &mut st, "s");
        assert_eq!(h.lua.globals().get::<i64>("FUTURE").unwrap(), 0, "아직 받지 않은 seq의 턴은 0");
        // 다른 세션의 메시지로: 목록에 없으면 알리기만, 있으면 그 세션으로
        assert!(press(&mut h, &mut st, "o").is_empty());
        st.sessions.set_all(vec![crate::sessions::tests::info("old-0001", porchr_proto::SessionState::Exited, 0, 0)]);
        assert_eq!(press(&mut h, &mut st, "o"), vec![Effect::SwitchSession("old-0001".into())]);
        assert_eq!(st.pending_hit.as_ref().map(|x| x.seq), Some(Some(12)));
    }

    #[test]
    fn answer_pane_and_load_time_calls() {
        // 읽는 동안 부른 콜백 동작·fetch는 start에서 한다 (콜백 없는 동작은 전처럼 버린다)
        let mut h = plugin_src(r#"
            porchr.fetch("sessions", nil, function(ok) FETCHED = ok end)
            porchr.action("session.new", { cwd = "/x" }, function(ok) MADE = ok end)
            porchr.action("input.toggle")
            local b = porchr.buf.create()
            porchr.buf.set_lines(b, { { { "덮는 창", click = "permission.allow" } } })
            porchr.win.open(b, { name = "cover", float = { relative = "screen", row = 0, col = 0, width = "100%", height = "100%" }, focusable = false })
            porchr.mode.define("n", {})
            JUMP = function(seq) porchr.transcript.jump(seq) end
            porchr.timer.start(1, function() porchr.transcript.jump(1) end)
        "#).unwrap();
        // 권한 요청을 기다리는 데까지만 (fixture "permission"의 첫 답 대기)
        let mut st = UiState::new("s".into(), "/".into(), None);
        for ev in fixture("permission") {
            let stop = matches!(ev.typed().map(|e| e.body), Some(porchr_proto::EventBody::SessionState(p)) if p.state == Some(porchr_proto::SessionState::AwaitingPermission));
            st.apply_event(&ev);
            if stop {
                break;
            }
        }
        st.ask_settle = Duration::ZERO;
        let effects = h.start(&mut st);
        assert!(effects.iter().any(|e| matches!(e, Effect::Fetch { name, .. } if name == "sessions")), "{effects:?}");
        assert!(effects.contains(&Effect::NewSession(Some("/x".into()))), "{effects:?}");
        assert!(effects.iter().any(|e| matches!(e, Effect::PluginCallback { ok: true, .. })), "{effects:?}");
        assert!(st.input_shown, "콜백 없는 동작은 읽는 동안에는 버린다");
        // 답 창에 포커스가 있으면 떠 있는 Lua 창 위에 다시 그린 답 창이 마우스 목록의 맨 위
        assert!(!st.transcript.pending.is_empty(), "답을 기다리는 권한 요청이 있다");
        st.set_focus(WinName::PERMISSION);
        let _ = h.fire_ui(&mut st, TEST_SCREEN);
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        t.draw(|f| crate::view::draw(f, &mut st)).unwrap();
        assert_eq!(st.mouse_wins.last().map(|(n, _)| *n), Some(WinName::PERMISSION), "{:?}", st.mouse_wins);
        // 타이머가 부른 jump는 답 창의 포커스를 가져가지 않는다
        std::thread::sleep(Duration::from_millis(5));
        h.fire_timers(&mut st);
        assert_eq!(st.focus, WinName::PERMISSION, "이벤트·타이머로는 답 창 포커스를 빼앗지 않는다");
    }

    #[test]
    fn plugin_errors_do_not_crash() {
        assert!(plugin_src("porchr.keymap.set('n', 'j', 'no.such.action')").is_ok(), "동작 이름은 누를 때 푼다");
        assert!(plugin_src("this is not lua").is_err());
        assert!(plugin_src("porchr.statusline(function() return '' end)").is_err(), "API 1의 statusline은 없다");
        assert!(plugin_src("porchr.agentline(function() return '' end)").is_err(), "프레임마다 부르던 agentline은 없앴다");
        let mut h = plugin_src("porchr.mode.define('n', {}) porchr.keymap.set('n', 'x', function() error('일부러') end)").unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        press(&mut h, &mut st, "x");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("플러그인 오류") && m.contains("일부러")));
    }

    /// 시간이 지난 것으로 치고 which-key 창을 띄운다
    fn which_key_now(h: &mut PluginHost, st: &mut UiState) -> WhichKey {
        h.pending_since = Some(Instant::now() - Duration::from_secs(1));
        h.on_deadline(st);
        st.which_key.clone().expect("which-key 창")
    }

    /// 키: <A-j> <A-k> 줄 옮기기(NORMAL·visual·INSERT), <leader>br bc by (트리 r e <A-j>는 code_tree_tests.rs)
    /// 입력창에서 복사하면 대화 창처럼 복사한 곳을 잠깐 칠한다 (`Yank`). 붙인 곳은 칠하지 않고, 글이 바뀌거나 시간이 지나면 없다
    #[test]
    fn nvim_input_yank_flashes() {
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        st.input.set_text("하나 둘\n셋");
        st.input.set_cursor(0);
        // 칠한 칸: 입력창 글 칸 가운데 `Yank` 꾸밈인 칸의 글
        let ys = crate::theme::hl_name("Yank");
        assert!(ys != ratatui::style::Style::new(), "Yank에 꾸밈이 있다");
        let flashed = |st: &mut UiState| {
            let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 20)).unwrap();
            t.draw(|f| crate::view::draw(f, st)).unwrap();
            let r = st.text_rects.iter().find(|(n, _)| *n == WinName::INPUT).map(|(_, r)| *r).expect("입력창 글 칸");
            let b = t.backend().buffer();
            let mut out = String::new();
            for y in r.y..r.y + r.height {
                for x in r.x..r.x + r.width {
                    let c = &b[(x, y)];
                    let yank = ys.fg.is_none_or(|v| c.fg == v) && ys.bg.is_none_or(|v| c.bg == v) && c.modifier.contains(ys.add_modifier);
                    if yank && !c.symbol().trim().is_empty() {
                        out.push_str(c.symbol());
                    }
                }
            }
            out
        };
        press(&mut h, &mut st, "yiw");
        assert_eq!(st.register.text, "하나");
        assert_eq!(st.input_flash(), Some(crate::input::Flash::Range(0, "하나".len())));
        assert_eq!(flashed(&mut st), "하나", "복사한 곳을 칠한다");
        press(&mut h, &mut st, "jyy");
        assert_eq!(flashed(&mut st), "셋", "줄 복사도");
        press(&mut h, &mut st, "p");
        assert_eq!(st.input.text(), "하나 둘\n셋\n셋");
        assert_eq!((st.input_flash(), flashed(&mut st).as_str()), (None, ""), "붙인 곳은 칠하지 않고 앞 복사 칠하기도 끝난다");
        press(&mut h, &mut st, "yy");
        assert!(st.input_flash().is_some());
        std::thread::sleep(crate::body::FLASH);
        assert_eq!(st.input_flash(), None, "잠깐 뒤 끝난다");
        st.clear_expired_input_flash();
        assert!(st.input_flash_deadline().is_none());
        // 블록 visual 복사는 블록 모양으로 (글 범위로 칠하면 블록 밖 d·e도 칠했다)
        st.input.set_text("abcd\nefgh");
        st.input.set_cursor(1);
        press(&mut h, &mut st, "<C-v>jly");
        assert_eq!(st.register.text, "bc\nfg");
        assert_eq!(flashed(&mut st), "bcfg", "블록 안만");
        // 칠하는 동안 v로 고르면 고른 곳이 먼저 (블록 칠하기가 고른 칸을 덮지 않는다)
        press(&mut h, &mut st, "vl");
        assert_eq!(flashed(&mut st), "fg", "고른 b·c는 Visual, 블록의 나머지 f·g만 칠한다");
        press(&mut h, &mut st, "<Esc>");
        // 블록 복사 뒤 마크를 맞추기 전에 글자 복사가 또 있으면 나중 것의 모양 (Lua 키 함수 하나가 둘 다 한다)
        st.input.set_cursor(0);
        press(&mut h, &mut st, "<C-v>jl");
        let _ = st.input.block_op(crate::edit::Operator::Yank, None, false);
        let _ = st.input.op_span(crate::edit::Operator::Yank, 0, 1);
        st.sync_input_marks();
        assert_eq!(st.input_flash(), Some(crate::input::Flash::Range(0, 1)), "나중 글자 복사의 범위");
    }

    #[test]
    fn nvim_line_move_and_session_keys() {
        use crate::sessions::tests::info;
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        st.input.set_text("하나\n둘\n셋");
        st.input.set_cursor(0);
        press(&mut h, &mut st, "<A-j>");
        assert_eq!(st.input.text(), "둘\n하나\n셋", "NORMAL <A-j>");
        press(&mut h, &mut st, "V<A-k>");
        assert_eq!(st.input.text(), "하나\n둘\n셋", "visual <A-k>, 고른 채로");
        assert!(st.input.visual().is_some());
        press(&mut h, &mut st, "<Esc>i<A-j><A-j>");
        assert_eq!(st.input.text(), "둘\n셋\n하나", "INSERT에서도, 숫자 없이 두 번");
        press(&mut h, &mut st, "<Esc>");
        let me = st.session_id.clone();
        st.sessions.set_all(vec![info(&me, porchr_proto::SessionState::Idle, 2, 2), info("other", porchr_proto::SessionState::Idle, 1, 1)]);
        // 이름 바꾸기 창은 화면 묶음 pickers (code_sessions_tests.rs): 여기는 porchr-nvim만이라 알리기만. <leader>br은 오른쪽 buffer 빼기
        press(&mut h, &mut st, "<leader>bR");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("session.rename")), "<leader>bR 이름 바꾸기: {:?}", st.notice);
        // 세션 정보·구독 사용량 창은 화면 묶음 pickers 플러그인 (여기는 porchr-nvim만: 등록한 플러그인이 없다고 알린다, code_lists_tests.rs)
        press(&mut h, &mut st, "<leader>bc");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("session.info")), "<leader>bc 세션 정보: {:?}", st.notice);
        assert!(press(&mut h, &mut st, "<leader>au").is_empty());
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("usage.view")), "<leader>au 구독 사용량: {:?}", st.notice);
        st.clipboard = true;
        assert_eq!(press(&mut h, &mut st, "<leader>by"), vec![Effect::Copy(me.clone())], "<leader>by id 복사");
    }

    #[test]
    fn which_key_waits_then_shows_next_keys() {
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        let hintline: bool = h.lua.globals().get::<Table>("porchr").unwrap().get::<Table>("opt").unwrap().get("hintline").unwrap();
        assert!(!hintline, "porchr-nvim은 바닥 안내 줄을 끈다 (statusline 플러그인의 옵션)");
        assert!(h.deadline(&st).is_none(), "기다리는 앞 키가 없으면 깨울 때도 없다");
        press(&mut h, &mut st, "<leader>");
        assert!(h.deadline(&st).expect("<leader>다음을 기다린다") > Instant::now(), "timeoutlen(300ms) 뒤에 깨운다");
        h.on_deadline(&mut st);
        assert!(st.which_key.is_none(), "시간이 되기 전에는 띄우지 않는다");
        let wk = which_key_now(&mut h, &mut st);
        assert_eq!(wk.prefix, "<leader>");
        let find = |k: &str| wk.entries.iter().find(|e| e.key == k).map(|e| (e.label.clone(), e.group));
        assert_eq!(find("q"), Some(("나가기".into(), true)));
        assert_eq!(find("a"), Some(("에이전트".into(), true)));
        assert_eq!(find("e"), None, "세션 트리 키는 화면 묶음 porchr-code의 tree 플러그인이 묶는다 (code_tree_tests.rs)");
        assert_eq!(find(","), Some(("buffer 고르기 (이 탭)".into(), false)));
        assert_eq!(find("Space"), Some(("세션 고르기".into(), false)));
        assert!(h.deadline(&st).is_none(), "창이 뜬 뒤에는 시간 제한 없이 기다린다");
        press(&mut h, &mut st, "a");
        let wk = st.which_key.clone().expect("묶음으로 들어가면 바로 고친다");
        assert_eq!(wk.prefix, "<leader>a");
        assert!(wk.entries.iter().any(|e| e.key == "c" && e.label == "턴 멈추기"), "{wk:?}");
        press(&mut h, &mut st, "<BS>");
        assert_eq!(st.which_key.as_ref().map(|w| w.prefix.as_str()), Some("<leader>"), "BS는 한 키 뒤로");
        press(&mut h, &mut st, "<Esc>");
        assert!(st.which_key.is_none() && h.pending_keys.is_empty(), "Esc는 그만두기");
        assert!(press(&mut h, &mut st, "q").is_empty(), "그만둔 뒤 q는 묶이지 않은 키");
        assert_eq!(press(&mut h, &mut st, "<leader>qq"), vec![Effect::Quit]);
        assert!(st.which_key.is_none(), "묶음을 다 누르면 창을 닫는다");
        assert_eq!(press(&mut h, &mut st, "<leader>ㅂㅂ"), vec![Effect::Quit], "한글 상태의 Space ㅂㅂ = Space qq");
        st.focus = WinName::TRANSCRIPT;
        press(&mut h, &mut st, "z");
        assert!(which_key_now(&mut h, &mut st).entries.iter().any(|e| e.key == "a" && e.label == "펼치기/접기 · 그림 줄은 갤러리"), "leader가 아닌 앞 키(z)도");
        press(&mut h, &mut st, "<Esc>");
        press(&mut h, &mut st, "g");
        h.pending_since = Some(Instant::now() - Duration::from_secs(1));
        h.on_deadline(&mut st);
        assert!(st.which_key.is_none(), "다음 키가 모두 숨긴 기본 이동(gg)이면 창을 띄우지 않는다");
        press(&mut h, &mut st, "<Esc>");
    }

    /// 플러그인이 부른 `canvas.open`도 캔버스만 (기본 화면 묶음이 아닌 플러그인도): 캔버스 폴더 밖이면 열지 않고 콜백에 오류 글,
    /// 캔버스면 연다 (상대 경로는 지금 세션 폴더에서)
    #[test]
    fn plugin_canvas_open_refuses_files_outside_canvas_folders() {
        let dir = crate::testdir::TestDir::new("canvas-open");
        let inside = crate::canvas::tests::canvas_file(&dir, "a.md", "# 가\n");
        std::fs::write(dir.join("README.md"), "# 밖\n").unwrap();
        let mut h = plugin_src("").unwrap();
        let mut st = state();
        st.cwd = dir.display().to_string();
        h.start(&mut st);
        st.set_focus(WinName::TRANSCRIPT);
        let open = |h: &mut Loaded, st: &mut UiState, path: &str| {
            h.lua.load(format!(r#"porchr.action("canvas.open", {{ path = "{path}" }}, function() end)"#)).exec().unwrap();
            h.drain(st)
        };
        let e = open(&mut h, &mut st, &dir.join("README.md").display().to_string());
        assert!(matches!(e.as_slice(), [Effect::PluginCallback { ok: false, value: Some(v), .. }] if v.as_str().is_some_and(|m| m.contains("캔버스가 아니라"))), "{e:?}");
        assert!(!st.tab.list.iter().any(|b| matches!(b, crate::splits::Buf::Canvas(_))), "buffer로 읽지 않는다");
        let e = open(&mut h, &mut st, ".porchr/canvas/a.md");
        assert!(matches!(e.as_slice(), [Effect::PluginCallback { ok: true, .. }]), "{e:?}");
        assert!(st.tab.list.contains(&crate::splits::Buf::Canvas(std::fs::canonicalize(&inside).unwrap())));
    }

    /// canvas window (porchr#46)에서 porchr-nvim 키: 줄 복사 yy, visual v·y, 글자 찾기 f (다음 글자를 기다린다), H L은 buffer (visual에서는 보이는 곳)
    #[test]
    fn nvim_keys_select_copy_and_find_in_a_canvas() {
        let dir = crate::testdir::TestDir::new("canvas-nvim");
        let p = crate::canvas::tests::canvas_file(&dir, "a.md", "첫 줄 글\n\n둘째 줄 글\n");
        let mut h = nvim();
        let mut st = state();
        st.cwd = dir.display().to_string();
        h.start(&mut st);
        st.set_focus(WinName::TRANSCRIPT);
        st.open_canvas(p, crate::bufwin::Where::Right);
        crate::view::screen(&mut st, 80, 20);
        assert_eq!(st.focus, crate::splits::canvas_name(2));
        press(&mut h, &mut st, "gg");
        press(&mut h, &mut st, "yy");
        assert_eq!(st.register.text, "첫 줄 글\n", "yy는 canvas 줄");
        press(&mut h, &mut st, "f글");
        assert_eq!(&st.body.text()[st.body.cursor()..], "글\n\n둘째 줄 글", "f는 다음 글자를 기다려 그 글자로");
        press(&mut h, &mut st, "0vey");
        assert_eq!(st.register.text, "첫 줄", "v로 고르고 y (한 글자 낱말 위의 e는 다음 낱말 끝: vim과 같다)");
        assert!(st.visual().is_none(), "복사하면 고르기는 끝난다");
    }

    /// 대화 창·canvas window의 normal i a I A (porchr-nvim#1): 입력창으로 가서 INSERT. i a는 입력창의 지난 커서 자리에서 (i 앞, a 뒤),
    /// I는 글 맨 앞, A는 글 맨 끝. 숫자 접두는 버린다. 연산자 뒤 글 대상(yiw)·visual의 i a·Enter는 그대로
    #[test]
    fn nvim_i_a_in_the_transcript_and_a_canvas_go_to_the_input() {
        use crate::model::Item;
        let dir = crate::testdir::TestDir::new("canvas-insert");
        let canvas = crate::canvas::tests::canvas_file(&dir, "a.md", "캔버스 글\n");
        let mut h = nvim();
        let mut st = state();
        st.cwd = dir.display().to_string();
        st.transcript.items = crate::tracked::TrackedVec::from(vec![
            Item::User { text: "질문".into(), message_id: None, images: vec![] },
            Item::Agent { text: "답 글 하나".into(), message_id: None, open: false },
        ]);
        h.start(&mut st);
        st.input.set_text("abc\n  def");
        st.input.set_cursor(1);
        crate::view::screen(&mut st, 60, 20);
        let to_transcript = |h: &mut PluginHost, st: &mut UiState| {
            st.set_focus(WinName::TRANSCRIPT);
            crate::view::screen(st, 60, 20);
            assert_eq!(st.mode_label.as_deref(), Some("NORMAL"));
        };
        let inserting = |st: &UiState| (st.focus, st.mode_label.clone(), st.input.cursor());
        to_transcript(&mut h, &mut st);
        press(&mut h, &mut st, "i");
        assert_eq!(inserting(&st), (WinName::INPUT, Some("INSERT".into()), 1), "i: 지난 커서 글자 앞");
        press(&mut h, &mut st, "X<Esc>");
        assert_eq!((st.input.text(), st.input.cursor()), ("aXbc\n  def", 1), "Esc로 나오면 커서는 친 글자 위");
        to_transcript(&mut h, &mut st);
        press(&mut h, &mut st, "a");
        assert_eq!(inserting(&st), (WinName::INPUT, Some("INSERT".into()), 2), "a: 지난 커서 글자 뒤 (쓰던 자리)");
        press(&mut h, &mut st, "Y<Esc>");
        assert_eq!(st.input.text(), "aXYbc\n  def");
        to_transcript(&mut h, &mut st);
        press(&mut h, &mut st, "I");
        assert_eq!(inserting(&st), (WinName::INPUT, Some("INSERT".into()), 0), "I: 글 맨 앞");
        press(&mut h, &mut st, "<Esc>");
        to_transcript(&mut h, &mut st);
        press(&mut h, &mut st, "A");
        assert_eq!(inserting(&st), (WinName::INPUT, Some("INSERT".into()), "aXYbc\n  def".len()), "A: 글 맨 끝 (빈칸으로 시작하는 줄이어도)");
        press(&mut h, &mut st, "E<Esc>");
        // 숫자 접두는 버린다 (INSERT를 되풀이하지 않는다)
        to_transcript(&mut h, &mut st);
        press(&mut h, &mut st, "3i");
        assert_eq!(st.focus, WinName::INPUT);
        press(&mut h, &mut st, "Z<Esc>");
        assert_eq!(st.input.text().matches('Z').count(), 1, "{}", st.input.text());
        // 연산자 뒤 글 대상·visual의 i a·Enter는 그대로 (대화 창에 남는다)
        to_transcript(&mut h, &mut st);
        press(&mut h, &mut st, "gg");
        assert_eq!(press(&mut h, &mut st, "yiw"), vec![Effect::Copy("질문".into())]);
        assert_eq!(st.focus, WinName::TRANSCRIPT, "yiw");
        press(&mut h, &mut st, "viw");
        assert_eq!((st.focus, st.mode_label.as_deref()), (WinName::TRANSCRIPT, Some("VISUAL")), "viw");
        press(&mut h, &mut st, "<Esc>");
        press(&mut h, &mut st, "<CR>");
        assert_eq!(st.focus, WinName::TRANSCRIPT, "Enter는 블록 펼치기");
        // canvas window도 같다
        st.open_canvas(canvas, crate::bufwin::Where::Right);
        crate::view::screen(&mut st, 60, 20);
        assert_eq!(st.focus, crate::splits::canvas_name(2));
        press(&mut h, &mut st, "A");
        assert_eq!((st.focus, st.mode_label.as_deref(), st.input.cursor()), (WinName::INPUT, Some("INSERT"), st.input.text().len()), "canvas window의 A");
    }

    /// buffer 키 (porchr#46, LazyVim): ]b [b H L은 이 탭 buffer 목록의 다음·앞 (세션 목록이 아니다), <leader>bb는 이 window의 바로 전
    /// buffer, <leader>bd는 목록에서 빼기 (마지막 세션은 남는다), <leader>bD는 세션 지우기
    #[test]
    fn nvim_session_buffer_keys() {
        use crate::sessions::tests::info;
        use crate::splits::Buf;
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        let me = st.session_id.clone();
        st.sessions.set_all(vec![info(&me, porchr_proto::SessionState::Idle, 1, 1), info("other", porchr_proto::SessionState::Idle, 2, 2)]);
        assert!(press(&mut h, &mut st, "]b").is_empty(), "목록에 buffer가 하나면 알리기만");
        st.tab.show(1, Buf::Session("other".into()));
        st.tab.show(1, Buf::Session(me.clone()));
        st.focus = WinName::TRANSCRIPT;
        assert_eq!(press(&mut h, &mut st, "]b"), vec![Effect::AttachSession { id: "other".into(), focus: Some(WinName::TRANSCRIPT) }], "목록의 다음");
        st.tab.show(1, Buf::Session(me.clone()));
        assert_eq!(press(&mut h, &mut st, "H"), vec![Effect::AttachSession { id: "other".into(), focus: Some(WinName::TRANSCRIPT) }], "H는 앞 buffer (돈다)");
        st.tab.show(1, Buf::Session(me.clone()));
        assert_eq!(press(&mut h, &mut st, "<leader>bb"), vec![Effect::AttachSession { id: "other".into(), focus: Some(WinName::TRANSCRIPT) }], "이 window의 바로 전");
        assert_eq!(press(&mut h, &mut st, "<leader>fn"), vec![Effect::NewSession(None)]);
        // 세션 지우기는 <leader>bD (엔진 확인 창)
        press(&mut h, &mut st, "<leader>bD");
        assert!(st.confirm.is_some(), "<leader>bD 세션 지우기 확인 창");
    }

    /// 키맵 목록 줄 (porchr.keymap.list(): 창은 화면 묶음 pickers, code_lists_tests.rs). 여기는 porchr-nvim만: <leader>sk·<leader>n은
    /// 등록한 플러그인이 없다고 알린다 (모르는 동작이라고 하지 않는다)
    #[test]
    fn keymap_list_rows_and_list_keys_without_the_screen_plugin() {
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        {
            let r = h.reg.borrow();
            assert_eq!(r.leader_name.as_deref(), Some("Space"), "키맵 목록 제목의 leader");
            assert!(r.keymap_list.iter().any(|x| x == &["NORMAL".to_string(), "<leader>qq".into(), "나가기".into()]), "{:?}", r.keymap_list);
            assert!(r.keymap_list.iter().any(|x| x == &["INSERT·REPLACE".to_string(), "Esc".into(), "NORMAL".into()]), "모드마다 (같은 키는 모드를 합쳐 한 줄)");
            assert!(!r.keymap_list.iter().any(|x| x[0].starts_with("내장")), "builtin_keys = false면 내장 키는 목록에 없다");
        }
        // 엔진 안내 글은 플러그인이 묶은 키로, 그 동작을 등록한 화면 플러그인이 있을 때만 (여기는 없다: 누르면 알리기만 하는 키를 권하지 않는다.
        // 화면 묶음이 있으면 code_sessions_tests.rs)
        assert_eq!(st.hint_named("keymap.list", "모든 키"), "", "등록한 화면 플러그인이 없으면 안내하지 않는다");
        press(&mut h, &mut st, "<leader>sk");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("keymap.list") && m.contains("등록한 플러그인이 없다")), "{:?}", st.notice);
        assert!(st.history.last().is_some_and(|n| n.level == crate::state::Level::Info), "오류가 아니라 정보");
        press(&mut h, &mut st, "<leader>n");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("notify.history")), "{:?}", st.notice);
    }

    /// `porchr.notify(msg, level)`와 `porchr.lang()`
    #[test]
    fn notify_levels_and_lang() {
        use crate::state::Level;
        let mut h = plugin_src(
            "porchr.mode.define('n', {}) \
             porchr.keymap.set('n', 'a', function() porchr.notify('주의 글', 'warn') porchr.notify('기록 글', 'debug') porchr.notify('언어 ' .. porchr.lang()) end) \
             porchr.keymap.set('n', 'b', function() porchr.notify('x', 'loud') end)",
        )
        .unwrap();
        let mut st = state();
        h.start(&mut st);
        press(&mut h, &mut st, "a");
        let got: Vec<(Level, &str)> = st.history.iter().map(|n| (n.level, n.msg.as_str())).collect();
        assert_eq!(got[got.len() - 3..], [(Level::Warn, "주의 글"), (Level::Debug, "기록 글"), (Level::Info, "언어 ko")], "시험은 한국어로 못 박혀 있다");
        assert_eq!(st.live_notices(3), ["언어 ko", "주의 글"], "기록(debug)은 알림 창에 뜨지 않는다");
        press(&mut h, &mut st, "b");
        assert!(st.live_notices(1)[0].contains("모르는 수준 loud"), "{:?}", st.live_notices(1));
    }

    #[test]
    fn default_options_keep_builtin_keys() {
        let mut h = plugin_src("porchr.mode.define('n', {}) porchr.keymap.set('n', '<leader>x', 'quit', '끝') porchr.opt.timeoutlen = 50").unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        assert_eq!(h.timeoutlen, Duration::from_millis(50));
        assert_eq!(st.key_name(Action::Quit), Some("<leader>x"), "플러그인이 묶은 키가 먼저");
        assert_eq!(st.key_name(Action::Cancel), Some("Ctrl+X"), "묶지 않은 동작은 내장 키");
        assert_eq!(press(&mut h, &mut st, "<C-x>"), vec![Effect::Cancel], "builtin_keys 기본(true)이면 내장 전역 키가 남는다");
        assert!(h.reg.borrow().keymap_list.iter().any(|r| r[0] == "내장 · 어디서나"), "키맵 목록에 내장 키도");
        press(&mut h, &mut st, "<leader>");
        assert_eq!(which_key_now(&mut h, &mut st).entries, vec![WhichEntry { key: "x".into(), label: "끝".into(), group: false }]);
    }

    /// `<leader>fN` 폴더 골라 새 세션·`<leader>fa` 이어받기 창은 화면 묶음 pickers의 창 (code_folder_adopt_tests.rs).
    /// 여기는 porchr-nvim만: 등록한 플러그인이 없다고 알린다 (모르는 동작이 아니다). `<leader>bf` 지금 세션 fork, 트리 밖의 `c`는 바꾸기 연산자 그대로
    #[test]
    fn nvim_adopt_window_and_fork_keys() {
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        assert!(press(&mut h, &mut st, "<leader>fN").is_empty());
        assert!(st.history.iter().any(|n| n.msg.contains("session.new_folder을(를) 등록한")), "{:?}", st.history.last());
        assert!(press(&mut h, &mut st, "<leader>fa").is_empty());
        assert!(st.history.iter().any(|n| n.msg.contains("session.adopt을(를) 등록한")), "{:?}", st.history.last());
        assert_eq!(st.mode_label.as_deref(), Some("NORMAL"));
        let me = st.session_id.clone();
        assert_eq!(press(&mut h, &mut st, "<leader>bf"), vec![Effect::ForkSession { session_id: me.clone(), then_prompt: None }], "<leader>bf: 지금 세션 fork");
        st.sessions.set_all(vec![crate::sessions::tests::info(&me, porchr_proto::SessionState::Idle, 1, 1)]);
        assert_eq!(press(&mut h, &mut st, "<leader>bx"), vec![Effect::CloseAgent(me.clone())], "<leader>bx: 지금 세션의 에이전트 프로세스 닫기");
        press(&mut h, &mut st, "i");
        press(&mut h, &mut st, "ab cd<Esc>0");
        press(&mut h, &mut st, "cwxy<Esc>");
        assert_eq!(st.input.text(), "xy cd", "트리 밖의 c는 바꾸기 연산자 그대로");
    }

    #[test]
    fn nvim_theme_pick_and_look_options() {
        let mut h = nvim();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        assert_eq!((h.theme.as_deref(), h.icons.as_deref()), (None, Some("plain")), "porchr-nvim은 정하지 않는다 (기본값 그대로: 테마는 화면 묶음의 theme 플러그인이 놓는다)");
        // 테마 고르기 창은 화면 묶음 pickers (code_lists_tests.rs): 여기는 키 이름만
        assert!(h.reg.borrow().keymap_list.iter().any(|r| r.iter().any(|c| c == "<leader>uC")), "키맵 목록에 <leader>uC");
        // 플러그인이 정하는 기본값, state 표
        let mut h = plugin_src("porchr.opt.theme = 'catppuccin-mocha' porchr.opt.icons = 'nerd' porchr.mode.define('n', {}) \
            porchr.keymap.set('n', 'x', function() local s = porchr.state() porchr.notify(s.theme .. ' ' .. s.icons) end)")
        .unwrap();
        assert_eq!((h.theme.as_deref(), h.icons.as_deref()), (Some("catppuccin-mocha"), Some("nerd")));
        h.start(&mut st);
        press(&mut h, &mut st, "x");
        assert_eq!(st.notice.as_ref().map(|(m, _)| m.as_str()), Some("terminal plain"), "state 표의 theme·icons는 지금 것");
    }

    fn compl_state() -> UiState {
        use porchr_proto::{AvailableCommand, AvailableCommandInput};
        let mut st = UiState::new("s".into(), "/".into(), None);
        let cmd = |n: &str, h: Option<&str>, a: &[&str]| {
            AvailableCommand { name: n.into(), description: format!("{n} 설명"), input: h.map(|h| AvailableCommandInput { hint: h.into() }), meta: None }
                .with_aliases(a.iter().map(|x| x.to_string()).collect())
        };
        st.transcript.commands =
            vec![cmd("compact", Some("<지시>"), &[]), cmd("context", None, &[]), cmd("clear", None, &["reset", "new"]), cmd("tdd", None, &[]).with_skill(true)];
        st.transcript.items.push(crate::model::Item::User { text: "porchr 설정을 바꾼다".into(), message_id: None, images: vec![] });
        st.transcript.items.push(crate::model::Item::Agent { text: "porchr-ui 세션을 지운다. porcupine 세션을 지운다".into(), message_id: None, open: false });
        st.transcript.last_seq = 2;
        st
    }

    fn labels(st: &UiState) -> Vec<String> {
        st.completion.as_ref().map(|m| m.entries.iter().map(|e| e.label.clone()).collect()).unwrap_or_default()
    }

    /// porchr-nvim 뒤에 사용자 init.lua를 읽는다 (main.rs와 같은 순서)
    fn nvim_with_user(src: &str) -> Loaded {
        let dir = crate::testdir::TestDir::new("plugin-user");
        let user = dir.join("init.lua");
        std::fs::write(&user, src).unwrap();
        let nvim = PluginSource::new("porchr-nvim", nvim_dir().join("init.lua"));
        let host = PluginHost::load(&[nvim, PluginSource::new("init.lua", user)]).expect("읽어야 한다");
        Loaded { host, _dir: dir }
    }

    #[test]
    fn nvim_normal_after_submit_and_user_can_turn_it_off() {
        // INSERT Enter로 보내면 NORMAL로, 설정으로 끈다
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        press(&mut h, &mut st, "i질문");
        assert_eq!(press(&mut h, &mut st, "<CR>"), vec![Effect::Prompt("질문".into())]);
        assert_eq!(st.mode_label.as_deref(), Some("INSERT"), "코어가 받기 전에는 그대로");
        // app.rs: 코어가 받으면 입력창을 비우고 after_submit
        st.input.clear();
        h.after_submit(&mut st);
        assert_eq!(st.mode_label.as_deref(), Some("NORMAL"));
        assert!(st.vi_normal);
        // NORMAL에서 보냈으면 그대로 NORMAL
        h.after_submit(&mut st);
        assert_eq!(st.mode_label.as_deref(), Some("NORMAL"));
        // 사용자 init.lua로 끈다
        let mut h = nvim_with_user("porchr.opt.normal_after_submit = false\n");
        let mut st = state();
        h.start(&mut st);
        press(&mut h, &mut st, "i질문<CR>");
        st.input.clear();
        h.after_submit(&mut st);
        assert_eq!(st.mode_label.as_deref(), Some("INSERT"));
        // 플러그인 기본은 꺼짐 (porchr-nvim이 켠다)
        let mut h = plugin_src(r#"porchr.mode.define("normal", { label = "N" }) porchr.mode.define("insert", { label = "I", input = true, focus = "input" }) porchr.mode.set("insert")"#).unwrap();
        let mut st = state();
        h.start(&mut st);
        h.after_submit(&mut st);
        assert_eq!(st.mode_label.as_deref(), Some("I"));
    }

    #[test]
    fn nvim_insert_option_arrows_jump_words() {
        // INSERT Option+← →(Ghostty가 Alt+b·Alt+f로 보낸다)·Option+b f로 단어 뛰기
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        press(&mut h, &mut st, "ifoo bar baz");
        let alt = |c| KeyEvent::new(c, KeyModifiers::ALT);
        h.on_key(&alt(KeyCode::Char('b')), &mut st);
        assert_eq!(st.input.cursor(), 8, "baz 처음");
        h.on_key(&alt(KeyCode::Left), &mut st);
        assert_eq!(st.input.cursor(), 4, "bar 처음");
        h.on_key(&alt(KeyCode::Char('f')), &mut st);
        assert_eq!(st.input.cursor(), 7, "bar 끝 뒤");
        h.on_key(&alt(KeyCode::Right), &mut st);
        assert_eq!(st.input.cursor(), 11, "baz 끝 뒤 (글 끝)");
        assert_eq!(st.input.text(), "foo bar baz", "글자는 들어가지 않는다");
        assert_eq!(st.mode_label.as_deref(), Some("INSERT"));
    }

    #[test]
    fn nvim_session_switch_restores_draft() {
        // 세션을 바꾸면 쓰던 글이 사라졌다. 돌아오면 되살아나고 NORMAL 그대로
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut h = nvim();
        let mut st = state();
        st.sessions.set_all(vec![info("s", Idle, 1, 1), info("t", Idle, 2, 2)]);
        let (si, ti) = (st.sessions.get("s").unwrap().clone(), st.sessions.get("t").unwrap().clone());
        h.start(&mut st);
        press(&mut h, &mut st, "i쓰던 글<Esc>yiw");
        let mut t = st.for_session(&ti);
        h.start(&mut t);
        assert!(t.input.is_empty());
        assert_eq!(t.register.text, "글", "레지스터는 세션을 바꿔도 하나");
        press(&mut h, &mut t, "p");
        assert_eq!(t.input.text(), "글");
        let mut back = t.for_session(&si);
        h.start(&mut back);
        assert_eq!(back.input.text(), "쓰던 글");
        assert_eq!(back.mode_label.as_deref(), Some("NORMAL"));
        press(&mut h, &mut back, "u");
        assert_eq!(back.input.text(), "", "실행 취소 기록도 그 세션 것");
    }

    /// app.rs `attach`와 같은 순서로 세션을 바꾼다
    fn switch(h: &mut PluginHost, st: &mut UiState, to: &porchr_proto::SessionInfo) -> UiState {
        h.before_switch(st);
        let mut next = st.for_session(to);
        h.start(&mut next);
        next
    }

    #[test]
    fn nvim_switch_in_insert_keeps_undo_per_session() {
        // INSERT에서(Ctrl+o 뒤 세션 키 등) 세션을 바꾸면 되살린 글의 INSERT가 열리지 않아 u가 그 앞 것까지 지웠다
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut h = nvim();
        let mut st = state();
        let (si, ti) = (info("s", Idle, 1, 1), info("t", Idle, 2, 2));
        h.start(&mut st);
        press(&mut h, &mut st, "iabc<Esc>");
        let mut t = switch(&mut h, &mut st, &ti);
        press(&mut h, &mut t, "iq");
        let mut s = switch(&mut h, &mut t, &si);
        assert_eq!(s.mode_label.as_deref(), Some("INSERT"));
        press(&mut h, &mut s, "xyz<Esc>");
        assert_eq!(s.input.text(), "abxyzc", "INSERT는 되살린 커서 자리에서 이어진다");
        press(&mut h, &mut s, "u");
        assert_eq!(s.input.text(), "abc", "u는 이번 INSERT만 되돌린다");
        let mut t = switch(&mut h, &mut s, &ti);
        assert_eq!(t.input.text(), "q");
        press(&mut h, &mut t, "u");
        assert_eq!(t.input.text(), "", "나갈 때 INSERT를 마무리해서 q가 실행 취소 한 번");
    }

    #[test]
    fn nvim_alt_right_in_normal_crosses_lines_like_e() {
        // NORMAL·visual·대화 창에서 단어 끝 뒤는 줄 끝 너머라 끝 글자로 돌아와 그 자리에 걸렸다 → `e`
        let mut h = nvim();
        let mut st = state();
        h.start(&mut st);
        press(&mut h, &mut st, "ifoo<Esc>obar<Esc>gg0");
        assert_eq!(st.input.text(), "foo\nbar");
        let alt_f = KeyEvent::new(KeyCode::Char('f'), KeyModifiers::ALT);
        h.on_key(&alt_f, &mut st);
        assert_eq!(st.input.cursor(), 2);
        h.on_key(&alt_f, &mut st);
        assert_eq!(st.input.cursor(), 6, "다음 줄 단어 끝으로");
        h.on_key(&KeyEvent::new(KeyCode::Left, KeyModifiers::ALT), &mut st);
        assert_eq!(st.input.cursor(), 4);
    }

    #[test]
    fn nvim_restored_draft_does_not_reopen_completion_on_cursor_move() {
        // 되살린 글을 자동완성이 "바뀐 글"로 봐서 커서만 옮겨도 슬래시 메뉴가 떴다
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        press(&mut h, &mut st, "i/co");
        assert!(st.completion.is_some());
        let (sid, cmds) = (st.session_id.clone(), st.transcript.commands.clone());
        let mut t = switch(&mut h, &mut st, &info("t", Idle, 2, 2));
        let mut back = switch(&mut h, &mut t, &info(&sid, Idle, 1, 1));
        // 다시 받는 기록이 명령 목록을 채운 뒤 (app.rs attach의 구독)
        back.transcript.commands = cmds;
        assert_eq!(back.input.text(), "/co");
        h.on_key(&KeyEvent::new(KeyCode::Left, KeyModifiers::NONE), &mut back);
        back.completion_refresh();
        assert!(back.completion.is_none(), "커서만 옮기면 메뉴를 열지 않는다");
    }

    #[test]
    fn nvim_slash_completion_enter_inserts_then_sends() {
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        press(&mut h, &mut st, "i/co");
        assert_eq!(labels(&st), vec!["compact", "context"]);
        assert_eq!(st.completion.as_ref().unwrap().selected, Some(0), "슬래시 명령은 첫 줄을 미리 고른다");
        assert_eq!(st.completion_state().unwrap()["kind"], "slash");
        // Enter: 넣기만 하고 보내지 않는다. 인자 힌트가 보인다
        assert!(press(&mut h, &mut st, "<CR>").is_empty());
        assert_eq!(st.input.text(), "/compact ");
        assert!(st.completion.is_none());
        assert_eq!(st.command_hint(), Some("<지시>"));
        assert_eq!(press(&mut h, &mut st, "<CR>"), vec![Effect::Prompt("/compact".into())]);
    }

    #[test]
    fn nvim_slash_cycle_preview_hide_and_alias() {
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        press(&mut h, &mut st, "i/c");
        assert_eq!(labels(&st), vec!["clear", "compact", "context"]);
        // Ctrl+N·↓는 다음 줄, 고른 글을 미리 넣는다 (auto_insert). 미리 넣은 글로 다시 거르지 않는다
        press(&mut h, &mut st, "<C-n>");
        assert_eq!(st.input.text(), "/compact");
        assert_eq!(labels(&st).len(), 3);
        press(&mut h, &mut st, "<Down><Down>");
        assert_eq!(st.input.text(), "/clear", "끝에서 돈다");
        press(&mut h, &mut st, "<Up>");
        assert_eq!(st.input.text(), "/context");
        // Ctrl+E: 닫고 넣은 글은 둔다
        press(&mut h, &mut st, "<C-e>");
        assert!(st.completion.is_none());
        assert_eq!(st.input.text(), "/context");
        // 다시 치면 다시 거른다. 별칭으로도 찾는다
        press(&mut h, &mut st, "<BS><BS><BS><BS><BS><BS><BS>res");
        assert_eq!(st.input.text(), "/res");
        assert_eq!(labels(&st), vec!["clear"]);
        press(&mut h, &mut st, "<C-y>");
        assert_eq!(st.input.text(), "/clear ");
        assert_eq!(st.command_hint(), None, "힌트 없는 명령");
        // 빈칸 뒤(인자 자리)는 슬래시 메뉴가 아니다
        press(&mut h, &mut st, "x");
        assert!(st.completion.is_none());
    }

    #[test]
    fn nvim_slash_mid_text_shows_skills_and_again_after_sending() {
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        // 글 가운데의 /는 스킬만 (claude는 맨 앞의 /만 명령으로 돌리고, 글 가운데 /스킬은 모델이 쓴다. 실제 claude로 확인)
        press(&mut h, &mut st, "ixx /co");
        assert!(st.completion.is_none(), "co로 시작하는 스킬이 없다 (compact·context는 맨 앞에서만)");
        press(&mut h, &mut st, "<BS><BS>t");
        assert_eq!(labels(&st), vec!["tdd"]);
        assert!(st.completion.as_ref().unwrap().mid);
        assert!(press(&mut h, &mut st, "<CR>").is_empty(), "Enter는 넣기만");
        assert_eq!(st.input.text(), "xx /tdd ");
        assert_eq!(st.command_hint(), None, "인자 힌트는 맨 앞만");
        press(&mut h, &mut st, "로 해 줘");
        assert_eq!(press(&mut h, &mut st, "<CR>"), vec![Effect::Prompt("xx /tdd 로 해 줘".into())]);
        // 보내면 코어가 받은 뒤 입력창을 비운다 (app.rs). 그다음 맨 앞 /는 다시 명령
        st.input.clear();
        press(&mut h, &mut st, "/co");
        assert_eq!(labels(&st), vec!["compact", "context"]);
    }

    fn ghost(st: &UiState) -> Option<String> {
        st.input_ghost().map(|(_, g)| g.to_string())
    }

    #[test]
    fn nvim_word_ghost_tab_accepts_and_enter_sends_as_typed() {
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        press(&mut h, &mut st, "ip");
        assert_eq!(ghost(&st), None, "한 글자는 띄우지 않는다 (min_length 2)");
        press(&mut h, &mut st, "o");
        // 낱말 창은 쓰는 대로 뜨지 않고, 첫 후보(보낸 글이 본문보다 먼저)의 남은 글자를 흐리게
        assert!(st.completion.is_none());
        assert_eq!(ghost(&st).as_deref(), Some("rchr"));
        assert_eq!(st.ghost_state().unwrap()["kind"], "word");
        // Enter는 친 그대로 보낸다
        assert_eq!(press(&mut h, &mut st, "<CR>"), vec![Effect::Prompt("po".into())]);
        st.input.clear();
        press(&mut h, &mut st, "porc");
        assert_eq!(ghost(&st).as_deref(), Some("hr"));
        // Tab으로 받는다. 받은 뒤에는 다시 띄우지 않는다
        assert!(press(&mut h, &mut st, "<Tab>").is_empty());
        assert_eq!(st.input.text(), "porchr");
        assert_eq!(ghost(&st), None);
        // 커서가 줄 끝이 아니면 띄우지 않는다
        st.input.set_text("porc 뒤");
        st.input.set_cursor(4);
        st.completion_refresh();
        press(&mut h, &mut st, "u");
        assert_eq!(ghost(&st), None);
        // 흐린 글이 없으면 Tab은 아무것도 하지 않는다
        assert!(press(&mut h, &mut st, "<Tab>").is_empty());
        assert_eq!(st.input.text(), "porcu 뒤");
    }

    /// `@` 후보의 보일 글과 넣을 경로 (porchr#61): 목록은 물은 모양 그대로(`label`, `../x/`·`~/x/`), 넣기는 `path`(셸 폴더·턴에 맞춘 절대 경로일 수
    /// 있다). 답을 기다리는 동안의 거르기와 고른 줄 지키기는 보일 글로. 폴더를 고르면 넣은 절대 경로로 그 안을 다시 묻는다
    #[test]
    fn nvim_at_path_shows_labels_and_inserts_paths() {
        use crate::complete::{FileAnswer, FileItem};
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        let later = || std::time::Instant::now() + std::time::Duration::from_secs(1);
        let item = |path: &str, label: Option<&str>| FileItem { path: path.into(), label: label.map(String::from) };
        let answer = |q: &str, items: Vec<FileItem>| FileAnswer { session_id: "s".into(), query: q.into(), items, cwd: Some("/w/sub".into()), agent: false };
        press(&mut h, &mut st, "i@../o");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("../o"));
        st.file_suggestions_received(answer("../o", vec![item("/w/other/", Some("../other/")), item("/w/old.md", Some("../old.md")), item("/w/one.txt", Some("../one.txt"))]));
        assert_eq!(labels(&st), ["../other/", "../old.md", "../one.txt"], "보일 글");
        assert_eq!(st.completion.as_ref().unwrap().dir, None, "이 코어의 후보는 제목에 폴더가 없다");
        // 줄을 옮기면 넣을 경로를 미리 넣는다 (창은 그대로, 다시 묻지 않는다)
        press(&mut h, &mut st, "<C-n>");
        assert_eq!(st.input.text(), "@/w/old.md", "옮기면 넣을 경로를 미리 넣는다");
        assert_eq!(labels(&st), ["../other/", "../old.md", "../one.txt"], "미리 넣어도 창은 그대로");
        assert!(st.take_file_ask(later()).is_none(), "미리 넣은 글로는 묻지 않는다");
        // 더 치면 앞 답을 보일 글로 거르고, 고른 줄은 새 답에서도 같은 보일 글을 지킨다
        press(&mut h, &mut st, "<Esc>");
        st.input.clear();
        press(&mut h, &mut st, "a@../ol");
        assert_eq!(labels(&st), ["../old.md"], "답을 기다리며 보일 글로 거른다");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("../ol"));
        st.file_suggestions_received(answer("../ol", vec![item("/w/old.md", Some("../old.md")), item("/w/older/", Some("../older/"))]));
        press(&mut h, &mut st, "<C-n>");
        assert_eq!(st.completion.as_ref().unwrap().current().map(|e| e.label.as_str()), Some("../older/"));
        st.file_wanted = Some("../ol".into());
        st.file_suggestions_received(answer("../ol", vec![item("/w/older/", Some("../older/")), item("/w/old.md", Some("../old.md"))]));
        assert_eq!(st.completion.as_ref().unwrap().current().map(|e| e.label.as_str()), Some("../older/"), "고른 보일 글을 지킨다");
        // 새 답에 고른 보일 글이 없으면 첫 줄 (옛 번호가 다른 줄을 가리키지 않게)
        st.file_wanted = Some("../ol".into());
        st.file_suggestions_received(answer("../ol", vec![item("/w/old.md", Some("../old.md")), item("/w/olive.txt", Some("../olive.txt"))]));
        let m = st.completion.as_ref().unwrap();
        assert_eq!((m.selected, m.current().map(|e| e.label.as_str())), (Some(0), Some("../old.md")), "없으면 첫 줄");
        // 폴더를 고르면 넣은 절대 경로로 다시 묻고, 그 답(보일 글 없음: 경로 그대로)에서 들어온 폴더 자신은 뺀다
        st.input.clear();
        st.completion = None;
        press(&mut h, &mut st, "@../ot");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("../ot"));
        st.file_suggestions_received(answer("../ot", vec![item("/w/other/", Some("../other/"))]));
        press(&mut h, &mut st, "<CR>");
        assert_eq!(st.input.text(), "@/w/other/", "넣기는 경로");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("/w/other/"), "넣은 경로로 그 안을 묻는다");
        st.file_suggestions_received(answer("/w/other/", vec![item("/w/other/", None), item("/w/other/a b.md", None)]));
        assert_eq!(labels(&st), ["/w/other/a b.md"], "들어온 폴더 자신은 뺀다");
        press(&mut h, &mut st, "<CR>");
        assert_eq!(st.input.text(), "@\"/w/other/a b.md\" ", "빈칸이 든 경로는 전처럼 따옴표");
        // 세션 폴더 안 (셸이 거기 있고 턴이 아니다): 보일 글이 없고 경로가 상대
        st.input.clear();
        press(&mut h, &mut st, "@ma");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("ma"));
        st.file_suggestions_received(answer("ma", vec![item("main.rs", None)]));
        press(&mut h, &mut st, "<CR>");
        assert_eq!(st.input.text(), "@main.rs ");
    }

    /// `@경로`: 쓰기를 멈추면 코어에 묻고, 답이 오면 첫 줄을 고른 창, Enter는 `@경로 `까지 (보내지 않는다).
    /// 폴더는 `@폴더/`까지 넣고 그 안을 다시 묻는다, 빈칸이 든 경로는 따옴표, 답을 기다리는 동안은 앞 답을 친 글로 거른다
    #[test]
    fn nvim_at_path_asks_core_and_inserts_path() {
        use crate::complete::{FileAnswer, Kind};
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        let later = std::time::Instant::now() + std::time::Duration::from_secs(1);
        let answer = |q: &str, paths: &[&str]| FileAnswer::paths("s", q, paths, None);
        press(&mut h, &mut st, "i읽어 @src/ma");
        assert!(st.completion.is_none(), "답이 오기 전에는 창이 없다");
        assert!(st.take_file_ask(std::time::Instant::now()).is_none(), "바로 묻지 않는다 (쓰기를 멈출 때)");
        assert!(st.file_ask_deadline().is_some());
        assert_eq!(st.take_file_ask(later).as_deref(), Some("src/ma"));
        assert!(st.take_file_ask(later).is_none(), "한 번만");
        st.file_suggestions_received(answer("src/ma", &["src/main.rs", "src/markdown.rs", "docs/manual.md"]));
        let m = st.completion.as_ref().expect("답이 오면 창");
        assert_eq!((m.kind, m.selected), (Kind::File, Some(0)));
        assert_eq!(m.entries.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), ["src/main.rs", "src/markdown.rs", "docs/manual.md"], "CLI 차례 그대로");
        // 더 치면 앞 답을 거른다 (새 답은 다시 묻는다)
        press(&mut h, &mut st, "r");
        assert_eq!(st.completion.as_ref().unwrap().entries.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), ["src/markdown.rs", "src/main.rs"], "이어진 것이 띄엄띄엄보다 먼저");
        assert_eq!(st.take_file_ask(later).as_deref(), Some("src/mar"));
        // 다른 세션의 답은 버린다
        st.file_suggestions_received(FileAnswer { session_id: "다른".into(), ..answer("src/mar", &["x"]) });
        assert_eq!(st.completion.as_ref().unwrap().entries[0].label, "src/markdown.rs");
        assert!(press(&mut h, &mut st, "<CR>").is_empty(), "Enter는 넣기만 (보내지 않는다)");
        assert_eq!(st.input.text(), "읽어 @src/markdown.rs ");
        assert!(st.completion.is_none());
        // 폴더: `@폴더/`까지 넣고 그 안을 다시 묻는다
        press(&mut h, &mut st, "@do");
        assert_eq!(st.take_file_ask(later).as_deref(), Some("do"));
        st.file_suggestions_received(answer("do", &["docs/", "docs/manual.md"]));
        press(&mut h, &mut st, "<CR>");
        assert_eq!(st.input.text(), "읽어 @src/markdown.rs @docs/");
        assert_eq!(st.take_file_ask(later).as_deref(), Some("docs/"), "그 안을 묻는다");
        st.file_suggestions_received(answer("docs/", &["docs/my notes.md"]));
        assert!(press(&mut h, &mut st, "<CR>").is_empty());
        assert_eq!(st.input.text(), "읽어 @src/markdown.rs @\"docs/my notes.md\" ", "빈칸이 든 경로는 따옴표");
        // 낱말 머리가 아닌 @는 경로가 아니다 (메일 주소 등)
        st.input.clear();
        press(&mut h, &mut st, "a@b");
        assert!(st.take_file_ask(later).is_none());
        // NORMAL에서는 창을 띄우지 않는다
        st.input.clear();
        press(&mut h, &mut st, "@x");
        assert_eq!(st.take_file_ask(later).as_deref(), Some("x"));
        press(&mut h, &mut st, "<Esc>");
        st.file_suggestions_received(answer("x", &["x.rs"]));
        assert!(st.completion.is_none(), "NORMAL이면 답이 와도 창이 없다");
    }

    /// `@` 후보의 기준 폴더 (Claude Code는 에이전트가 cd한 폴더 기준으로 후보를 낸다): 세션 폴더와 다를 때만 창에 싣고,
    /// 답을 기다리며 앞 답으로 거르는 동안은 앞 답의 폴더 그대로
    #[test]
    fn nvim_at_path_menu_carries_the_folder_of_its_answer() {
        use crate::complete::FileAnswer;
        let mut h = nvim();
        let mut st = compl_state();
        st.cwd = "/없는/묶음".into();
        h.start(&mut st);
        let later = || std::time::Instant::now() + std::time::Duration::from_secs(1);
        // 옛 코어의 CLI 후보 (경로가 셸 폴더 기준 상대): 그 폴더를 제목에
        let answer = |q: &str, cwd: Option<&str>| FileAnswer { agent: true, ..FileAnswer::paths("s", q, &["main.rs", "manual.md"], cwd) };
        let dir = |st: &UiState| st.completion.as_ref().expect("창").dir.clone();
        press(&mut h, &mut st, "i@m");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("m"));
        st.file_suggestions_received(answer("m", Some("/없는/묶음")));
        assert_eq!(dir(&st), None, "세션 폴더면 제목 그대로");
        press(&mut h, &mut st, "a");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("ma"));
        st.file_suggestions_received(answer("ma", Some("/없는/묶음/porchr-docs")));
        assert_eq!(dir(&st).as_deref(), Some("./porchr-docs"), "에이전트가 cd한 폴더");
        press(&mut h, &mut st, "i");
        assert_eq!(labels(&st), ["main.rs"], "답을 기다리며 앞 답을 거른다");
        assert_eq!(dir(&st).as_deref(), Some("./porchr-docs"), "앞 답의 폴더 그대로");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("mai"));
        st.file_suggestions_received(answer("mai", None));
        assert_eq!(dir(&st), None, "폴더를 싣지 않은 답 (옛 코어)");
        // 이 코어의 후보(`folder`)는 보일 글이 늘 세션 폴더 기준이라 셸이 다른 폴더여도 제목에 폴더가 없다 (넣을 경로가 절대 경로다)
        press(&mut h, &mut st, "n");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("main"));
        st.file_suggestions_received(FileAnswer { agent: false, ..answer("main", Some("/없는/묶음/porchr-docs")) });
        assert_eq!(dir(&st), None, "이 코어의 후보");
    }

    /// 들어온 폴더 자신은 빼기, 빈칸이 든 따옴표 경로, 닫은 뒤 늦은 답, 앞 글의 늦은 답,
    /// 줄 끝의 커서, 붙여 넣은 글, 실패한 답
    #[test]
    fn nvim_at_path_late_answers_quotes_and_folders() {
        use crate::complete::FileAnswer;
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        let later = || std::time::Instant::now() + std::time::Duration::from_secs(1);
        let answer = |q: &str, paths: &[&str]| FileAnswer::paths("s", q, paths, None);
        let labels = |st: &UiState| st.completion.as_ref().map(|m| m.entries.iter().map(|e| e.label.clone()).collect::<Vec<_>>()).unwrap_or_default();
        // 들어온 폴더 자신은 뺀다
        press(&mut h, &mut st, "i@do");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("do"));
        st.file_suggestions_received(answer("do", &["docs/"]));
        press(&mut h, &mut st, "<CR>");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("docs/"));
        st.file_suggestions_received(answer("docs/", &["docs/", "docs/a.md"]));
        assert_eq!(labels(&st), ["docs/a.md"], "docs/ 자신은 빼고 그 안");
        press(&mut h, &mut st, "<CR>");
        assert_eq!(st.input.text(), "@docs/a.md ");
        // 빈칸이 든 따옴표 경로는 빈칸 뒤로도 경로다
        st.input.clear();
        press(&mut h, &mut st, "@\"my d");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("my d"), "닫히지 않은 @\" 뒤는 경로");
        st.file_suggestions_received(answer("my d", &["my dir/"]));
        press(&mut h, &mut st, "<CR>");
        assert_eq!(st.input.text(), "@\"my dir/");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("my dir/"), "따옴표 폴더 안을 묻는다");
        st.file_suggestions_received(answer("my dir/", &["my dir/x.md"]));
        press(&mut h, &mut st, "<CR>");
        assert_eq!(st.input.text(), "@\"my dir/x.md\" ");
        // 닫은 뒤 온 답은 메뉴를 열지 않는다
        st.input.clear();
        press(&mut h, &mut st, "@sr");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("sr"));
        st.file_suggestions_received(answer("sr", &["src/"]));
        press(&mut h, &mut st, "c");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("src"));
        assert!(st.completion.is_some(), "앞 답으로 거른 메뉴");
        press(&mut h, &mut st, "<C-e>");
        assert!(st.completion.is_none());
        st.file_suggestions_received(answer("src", &["src/"]));
        assert!(st.completion.is_none(), "닫은 뒤의 답");
        // 앞에 물은 글의 답이 늦게 와도 지금 글의 답을 덮지 않는다
        st.input.clear();
        press(&mut h, &mut st, "@foo");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("foo"));
        press(&mut h, &mut st, " @bar");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("bar"));
        st.file_suggestions_received(answer("bar", &["bar.rs"]));
        st.file_suggestions_received(answer("foo", &["foo.rs"]));
        assert_eq!(labels(&st), ["bar.rs"], "앞 글의 늦은 답은 버린다");
        // 줄 끝에서 고르면 빈칸을 넣고 커서는 그 줄에
        st.input.set_text("@sr\n둘째");
        st.input.set_cursor(3);
        st.completion_refresh();
        press(&mut h, &mut st, "c");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("src"));
        st.file_suggestions_received(answer("src", &["src.rs"]));
        press(&mut h, &mut st, "<CR>");
        assert_eq!((st.input.text(), st.input.cursor()), ("@src.rs \n둘째", 8), "줄바꿈은 빈칸이 아니다");
        // 붙여 넣은 글로는 묻지 않는다
        st.input.clear();
        press(&mut h, &mut st, "@sr");
        st.paste("c/ma");
        st.completion_quiet();
        assert!(st.take_file_ask(later()).is_none(), "붙여넣기 뒤에는 묻지 않는다");
        // 실패해도 받은 답은 남고, 옛 코어(메서드 없음)면 이 세션에서는 더 묻지 않는다
        st.input.clear();
        press(&mut h, &mut st, "@ba");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("ba"));
        st.file_suggestions_received(answer("ba", &["bar.rs", "baz.rs"]));
        press(&mut h, &mut st, "r");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("bar"));
        st.file_suggestions_failed("s", "bar", false);
        assert_eq!(labels(&st), ["bar.rs", "baz.rs"], "실패해도 앞 답으로 거른다 (이어진 것이 먼저)");
        press(&mut h, &mut st, "x");
        assert_eq!(st.take_file_ask(later()).as_deref(), Some("barx"), "다른 글은 다시 묻는다");
        st.file_suggestions_failed("s", "barx", true);
        press(&mut h, &mut st, "y");
        assert!(st.take_file_ask(later()).is_none(), "옛 코어면 더 묻지 않는다");
    }

    /// Shift+Tab: 입력창 NORMAL·INSERT에서 다음 권한 모드 (코어 `session.permission_mode.set`)
    #[test]
    fn nvim_shift_tab_in_input_is_next_permission_mode() {
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        assert_eq!(press(&mut h, &mut st, "<S-Tab>"), vec![Effect::PermissionModeNext], "NORMAL");
        press(&mut h, &mut st, "i글");
        assert_eq!(press(&mut h, &mut st, "<S-Tab>"), vec![Effect::PermissionModeNext], "INSERT");
        assert_eq!(st.input.text(), "글", "글은 그대로");
    }

    #[test]
    fn nvim_word_menu_by_hand_select_accept_and_esc() {
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        st.input.set_text("설정 porc");
        st.completion_refresh();
        press(&mut h, &mut st, "A");
        assert_eq!(ghost(&st), None, "커서만 옮겨서는 띄우지 않는다");
        press(&mut h, &mut st, "h");
        assert_eq!(ghost(&st).as_deref(), Some("r"));
        // Ctrl+N은 앞·뒤 보낸 글이라 낱말 창을 열지 않는다 (불러오는 중이 아니면 아무것도: porchr#26)
        assert!(press(&mut h, &mut st, "<C-n>").is_empty());
        assert!(st.completion.is_none() && st.input.text() == "설정 porch");
        // Ctrl+Space는 낱말 창을 연다 (흐린 글은 숨는다), 창 안의 Ctrl+N은 다음 줄
        press(&mut h, &mut st, "<C-Space>");
        assert_eq!(labels(&st), vec!["porchr"], "친 글보다 긴 것만");
        assert_eq!(ghost(&st), None);
        press(&mut h, &mut st, "<C-n>");
        assert_eq!(st.input.text(), "설정 porchr");
        assert!(press(&mut h, &mut st, "<CR>").is_empty(), "고른 줄이 있으면 Enter는 넣기");
        assert!(st.completion.is_none());
        // 한글 낱말: 입력창 낱말도 후보 (지금 치는 낱말은 뺀다). 세 글자 이상만 모은다
        press(&mut h, &mut st, " 세션");
        assert_eq!(ghost(&st).as_deref(), Some("을"));
        // Esc는 NORMAL로, 흐린 글도 없다
        press(&mut h, &mut st, "<Esc>");
        assert_eq!(ghost(&st), None);
        assert_eq!(st.mode_label.as_deref(), Some("NORMAL"));
    }

    #[test]
    fn nvim_prompt_suggestion_ghost_in_empty_input() {
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        let ev = |seq, kind: &str, payload| RawEvent { seq, session_id: "s".into(), ts: 0, kind: kind.into(), payload };
        st.apply_event(&ev(3, "prompt_suggestion", json!({"suggestion": "시험도 돌려 줘"})));
        // NORMAL이어도 빈 입력창에 보인다. 받는 것은 INSERT의 Tab
        assert_eq!(st.input_ghost(), Some((crate::complete::GhostKind::Suggestion, "시험도 돌려 줘")));
        press(&mut h, &mut st, "i<Tab>");
        assert_eq!(st.input.text(), "시험도 돌려 줘", "Tab으로 넣는다 (보내지 않는다)");
        assert_eq!(ghost(&st), None, "글이 있으면 숨는다");
        // 지우면 다시 보이고, 치면 숨는다. 턴이 시작되면 지운다
        st.input.clear();
        st.completion_refresh();
        assert!(ghost(&st).is_some());
        press(&mut h, &mut st, "x");
        assert_eq!(st.input.text(), "x");
        st.input.clear();
        st.apply_event(&ev(4, "user_message_chunk", json!({"content": {"type": "text", "text": "다음"}})));
        assert_eq!(st.transcript.suggestion, None);
        st.apply_event(&ev(5, "prompt_suggestion", json!({"suggestion": "또"})));
        st.apply_event(&ev(6, "session_state", json!({"state": "running"})));
        assert_eq!(st.transcript.suggestion, None, "턴이 시작되면 낡은 추천");
    }

    #[test]
    fn nvim_completion_opens_by_hand_and_options() {
        let mut h = nvim();
        let mut st = compl_state();
        h.start(&mut st);
        press(&mut h, &mut st, "ip");
        assert!(st.completion.is_none());
        // Ctrl+Space는 닫힌 메뉴를 연다 (한 글자여도). Ctrl+N은 열지 않는다: 입력창에서는 뒤 보낸 글 (porchr#26)
        press(&mut h, &mut st, "<C-n>");
        assert!(st.completion.is_none());
        press(&mut h, &mut st, "<C-Space>");
        assert_eq!(labels(&st), vec!["porchr", "porcupine"]);
        assert_eq!(st.completion.as_ref().unwrap().selected, None);
        press(&mut h, &mut st, "<C-e><C-Space>");
        assert!(st.completion.is_some());
        // 열린 메뉴에서 Ctrl+Space는 닫기 (열기·닫기를 오간다)
        press(&mut h, &mut st, "<C-Space>");
        assert!(st.completion.is_none());
        press(&mut h, &mut st, "<C-Space>");
        assert!(st.completion.is_some());
        // auto_show = true면 낱말 창이 쓰는 대로 뜬다. ghost = false면 흐린 글이 없다. 슬래시 명령은 늘 창
        let mut h2 = plugin_src("porchr.mode.define('i', { input = true }); porchr.opt.completion.auto_show = true; porchr.opt.completion.ghost = false").unwrap();
        let mut st2 = compl_state();
        h2.start(&mut st2);
        press(&mut h2, &mut st2, "po");
        assert_eq!(labels(&st2), vec!["porchr", "porcupine"]);
        st2.input.clear();
        press(&mut h2, &mut st2, "x por");
        assert!(st2.input_ghost().is_none());
        st2.input.clear();
        press(&mut h2, &mut st2, "/co");
        assert_eq!(labels(&st2), vec!["compact", "context"]);
    }

    #[test]
    fn completion_api_commands_state_and_menu_keymap_rows() {
        let src = "porchr.mode.define('i', { input = true })
                   porchr.keymap.set('i', '<C-j>', 'completion.next', { win = 'completion', desc = '다음' })
                   porchr.keymap.set('i', '<C-k>', function()
                     local s = porchr.state()
                     porchr.notify(#porchr.commands() .. ' ' .. porchr.commands()[1].name .. ' ' .. (porchr.commands()[1].hint or '-')
                       .. ' ' .. (s.completion and s.completion.kind or 'nil') .. ' ' .. tostring(s.completion and s.completion.selected))
                   end, { win = 'completion' })";
        let mut h = plugin_src(src).unwrap();
        let mut st = compl_state();
        h.start(&mut st);
        press(&mut h, &mut st, "/co<C-j><C-k>");
        assert_eq!(st.input.text(), "/context");
        assert_eq!(st.notice.as_ref().map(|n| n.0.as_str()), Some("4 compact <지시> slash 2"));
        assert!(h.reg.borrow().keymap_list.iter().any(|r| r[0] == "I · 자동완성" && r[1] == "Ctrl+j"), "{:?}", h.reg.borrow().keymap_list);
        // 메뉴가 닫혀 있으면 win = "completion" 키는 먹지 않는다
        st.input.clear();
        press(&mut h, &mut st, "<C-k>");
        assert_eq!(st.notice.as_ref().map(|n| n.0.as_str()), Some("4 compact <지시> slash 2"));
        assert!(plugin_src("porchr.keymap.set('i', 'ab', 'completion.next', { win = 'completion' })").is_err(), "키 하나만");
    }

    #[test]
    fn builtin_keys_drive_completion_without_plugin() {
        let mut st = compl_state();
        let key = |c| KeyEvent::new(c, KeyModifiers::NONE);
        for c in "/co".chars() {
            st.handle_key(&key(KeyCode::Char(c)));
            st.completion_refresh();
        }
        assert_eq!(labels(&st), vec!["compact", "context"]);
        st.handle_key(&key(KeyCode::Down));
        st.completion_refresh();
        assert_eq!(st.input.text(), "/context");
        assert_eq!(st.handle_key(&key(KeyCode::Enter)), None);
        st.completion_refresh();
        assert_eq!(st.input.text(), "/context ");
        assert_eq!(st.handle_key(&key(KeyCode::Enter)), Some(Effect::Prompt("/context".into())));
        // 흐린 글이 있으면 Tab은 받기, 없으면 다음 영역
        st.input.clear();
        for c in "por".chars() {
            st.handle_key(&key(KeyCode::Char(c)));
            st.completion_refresh();
        }
        st.handle_key(&key(KeyCode::Tab));
        assert_eq!(st.input.text(), "porchr");
        st.completion_refresh();
        st.handle_key(&key(KeyCode::Tab));
        assert_eq!(st.focus, WinName::TRANSCRIPT);
        st.set_focus(WinName::INPUT);
        // Esc는 닫기
        st.input.clear();
        for c in "/c".chars() {
            st.handle_key(&key(KeyCode::Char(c)));
            st.completion_refresh();
        }
        st.handle_key(&key(KeyCode::Esc));
        st.completion_refresh();
        assert!(st.completion.is_none());
    }

    #[test]
    fn lua_functions_get_the_count() {
        let mut h = plugin_src("porchr.mode.define('n', {}) porchr.keymap.set('n', 'x', function() porchr.notify('n=' .. tostring(porchr.state().count)) end)").unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        press(&mut h, &mut st, "x");
        assert_eq!(st.notice.as_ref().map(|(m, _)| m.as_str()), Some("n=nil"));
        press(&mut h, &mut st, "12x");
        assert_eq!(st.notice.as_ref().map(|(m, _)| m.as_str()), Some("n=12"));
        let mut h = plugin_src("porchr.mode.define('n', {}) porchr.keymap.set('n', '1', 'quit')").unwrap();
        h.start(&mut st);
        assert_eq!(press(&mut h, &mut st, "1"), vec![Effect::Quit], "숫자를 묶었으면 숫자 접두보다 묶은 쪽이 먼저");
    }

    #[test]
    fn transcript_padding_top_option() {
        // porchr-ui#1: 대화 창 위 여백. 기본 1, 0~3으로 자르고, 숫자가 아니면 기본 (tree_width 등 다른 숫자 옵션과 같다)
        let pad = |v: &str| {
            let mut h = plugin_src(&format!("{v} porchr.mode.define('n', {{}})")).unwrap();
            let mut st = state();
            h.start(&mut st);
            st.transcript_pad_top
        };
        assert_eq!(pad(""), 1, "기본 1");
        assert_eq!(pad("porchr.opt.transcript_padding_top = 0"), 0, "0이면 여백 없음");
        assert_eq!(pad("porchr.opt.transcript_padding_top = 3"), 3);
        assert_eq!(pad("porchr.opt.transcript_padding_top = 99"), 3, "범위 밖은 끝 값으로");
        assert_eq!(pad("porchr.opt.transcript_padding_top = -1"), 1, "음수는 숫자 옵션처럼 기본으로");
        assert_eq!(pad("porchr.opt.transcript_padding_top = true"), 1, "숫자가 아니면 기본");
        assert_eq!(UiState::new("s".into(), "/w".into(), None).transcript_pad_top, 1, "플러그인 없이 띄워도 같은 기본값");
    }

    #[test]
    fn hide_work_option_applies_once_at_first_start() {
        // porchr#62: 처음 띄울 때만 정하고, 그 뒤로는 transcript.toggle_work가 바꾼 값이 세션을 바꿔도 간다
        let mut h = plugin_src("porchr.opt.hide_work = true porchr.mode.define('n', {})").unwrap();
        let mut st = state();
        h.start(&mut st);
        assert!(st.hide_work, "true면 숨긴 채로 시작");
        st.handle(crate::keymap::Action::TranscriptToggleWork);
        assert!(!st.hide_work);
        h.start(&mut st);
        assert!(!st.hide_work, "세션을 바꿔 다시 시작해도 옵션이 덮지 않는다");
        let mut h = plugin_src("porchr.mode.define('n', {})").unwrap();
        let mut st = state();
        h.start(&mut st);
        assert!(!st.hide_work, "기본은 꺼짐");
    }

    /// 캔버스 띄우기 옵션 (porchr#47): 기본은 notify·right, 읽은 값, 모르는 값은 기본, 세션을 바꿔도 (canvas 상태는 가져간다)
    #[test]
    fn canvas_open_options() {
        use crate::canvas::{OpenMode, SplitSide};
        let mut h = plugin_src("").unwrap();
        let mut st = state();
        h.start(&mut st);
        assert_eq!((st.canvas.open, st.canvas.split), (OpenMode::Notify, SplitSide::Right));
        assert_eq!(h.lua.load("return porchr.opt.canvas_open .. ' ' .. porchr.opt.canvas_split").eval::<String>().unwrap(), "notify right");
        for (src, want) in [
            ("porchr.opt.canvas_open = 'tab' porchr.opt.canvas_split = 'above'", (OpenMode::Tab, SplitSide::Above)),
            ("porchr.opt.canvas_open = 'window' porchr.opt.canvas_split = 'left'", (OpenMode::Window, SplitSide::Left)),
            ("porchr.opt.canvas_open = 'split' porchr.opt.canvas_split = 'below'", (OpenMode::Split, SplitSide::Below)),
            ("porchr.opt.canvas_open = 'popup' porchr.opt.canvas_split = 'middle'", (OpenMode::Notify, SplitSide::Right)),
        ] {
            let mut h = plugin_src(src).unwrap();
            let mut st = state();
            h.start(&mut st);
            assert_eq!((st.canvas.open, st.canvas.split), want, "{src}");
            let mut next = st.for_welcome();
            h.start(&mut next);
            assert_eq!((next.canvas.open, next.canvas.split), want, "다시 시작해도 ({src})");
        }
    }

    /// buffer 목록 옵션 (porchr#46): 기본은 replace·sub 넣지 않기, 세션을 바꿔 다시 시작해도 옵션대로. welcome 상태의 state()·status()는 세션
    /// id가 nil, welcome 꾸미기 고리
    #[test]
    fn buffer_options_and_welcome_reads() {
        let mut h = plugin_src("porchr.mode.define('n', {})").unwrap();
        let mut st = state();
        h.start(&mut st);
        assert!(!st.buffer_follow_append && !st.buffer_subs);
        assert_eq!(h.lua.load("return porchr.opt.buffer_follow").eval::<String>().unwrap(), "replace");
        let mut h = plugin_src("porchr.opt.buffer_follow = 'append' porchr.opt.buffer_subs = true porchr.mode.define('n', {})").unwrap();
        let mut st = state();
        h.start(&mut st);
        assert!(st.buffer_follow_append && st.buffer_subs);
        h.start(&mut st);
        assert!(st.buffer_follow_append && st.buffer_subs, "다시 시작해도");
        // welcome 상태: 세션 id는 nil, 대화 자리에 welcome 고리의 줄
        let mut h = plugin_src(
            r#"porchr.mode.define('n', {})
            porchr.transcript.decorate("welcome", function(ctx) return { { { "환영 글", "Info" } }, "폴더 " .. ctx.launch_cwd } end)"#,
        )
        .unwrap();
        let mut w = UiState::new(String::new(), "/w".into(), None);
        w.launch_cwd = Some("/w/proj".into());
        h.start(&mut w);
        h.fire_ui(&mut w, TEST_SCREEN);
        h.push_state(&w);
        let got: Vec<String> = h
            .lua
            .load("return { tostring(porchr.state().session_id), tostring(porchr.status().session_id), tostring(porchr.tabs()[1].session_id), porchr.tabs()[1].windows[1].kind }")
            .eval()
            .unwrap();
        assert_eq!(got, vec!["nil", "nil", "nil", "welcome"]);
        let out = crate::view::screen(&mut w, 80, 20);
        assert!(out.contains("환영 글") && out.contains("폴더 /w/proj"), "{out}");
    }

    /// 시작 화면 (porchr#79): 메뉴는 시작 화면 window(`win = "start"`)에 묶인 키 (조작 플러그인이 끄면 내장 키 없이), 엔진 기본 줄과 꾸미기
    /// 고리 `start`(ctx에 제목·항목)·`start_title`(제목만)
    #[test]
    fn start_screen_menu_follows_start_keys_and_hooks() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let start_state = || {
            let mut w = UiState::new(String::new(), "/w".into(), None);
            w.launch_cwd = Some("/w/proj".into());
            w.tab = crate::splits::Tab::start();
            w.focus = WinName::START;
            w
        };
        // 조작 플러그인이 내장 키를 끄고 시작 화면 키를 묶었다: 그 키가 메뉴 (묶지 않은 동작은 빠진다)
        let mut h = plugin_src(
            r#"porchr.opt.builtin_keys = false
            porchr.mode.define('n', {})
            porchr.action.register("session.pick", function() end)
            porchr.keymap.set("n", "F", "session.pick", { win = "start", desc = "찾기" })
            porchr.keymap.set("n", "r", "session.recent", { win = "start" })
            porchr.keymap.set("n", "s", "snapshot.restore", { win = "start" })
            porchr.keymap.set("n", "Q", "quit", { win = "start" })
            porchr.keymap.set("n", "z", function() end, { win = "start", desc = "내 동작" })"#,
        )
        .unwrap();
        let mut w = start_state();
        h.start(&mut w);
        h.fire_ui(&mut w, TEST_SCREEN);
        assert_eq!(w.start_keys.iter().map(|(n, k, _)| format!("{n}={k}")).collect::<Vec<_>>(), vec!["session.pick=F", "snapshot.restore=s", "quit=Q", "=z"]);
        let out = crate::view::screen(&mut w, 80, 24);
        assert!(out.contains("porchr"), "{out}");
        for want in ["세션 찾기    F", "Restore      s", "나가기       Q", "내 동작      z"] {
            assert!(out.contains(want), "{want}: {out}");
        }
        assert!(!out.contains("새 세션"), "묶지 않은 동작은 빠진다: {out}");
        assert!(!out.contains("최근 세션"), "등록한 플러그인이 없는 화면 플러그인 동작은 빠진다: {out}");
        assert!(!out.contains("┌"), "입력창이 없다: {out}");
        // 키: 시작 화면 window에 묶은 것
        assert_eq!(press(&mut h, &mut w, "Q"), vec![Effect::Quit]);
        // 꾸미기 고리: start_title은 제목만, start는 모든 줄 (ctx.title·items)
        let mut h = plugin_src(
            r#"porchr.mode.define('n', {})
            porchr.action.register("session.pick", function() end)
            assert(porchr.keymap.lookup("canvas.pick") == nil, "시작 화면 키는 lookup이 돌려주지 않는다")
            porchr.transcript.decorate("start_title", function(ctx) return { { { "야옹 " .. ctx.default[1][1][1], "Info" } } } end)
            porchr.transcript.decorate("start", function(ctx)
              local out = { ctx.title[1] }
              for _, i in ipairs(ctx.items) do out[#out + 1] = i.key .. " → " .. i.label .. (i.available and "" or " (없음)") end
              out[#out + 1] = "폴더 " .. ctx.launch_cwd .. (ctx.restore and " 있음" or " 없음")
              return out
            end)"#,
        )
        .unwrap();
        let mut w = start_state();
        h.start(&mut w);
        h.fire_ui(&mut w, TEST_SCREEN);
        let out = crate::view::screen(&mut w, 80, 24);
        for want in ["야옹 porchr", "f → 세션 찾기", "s → Restore (없음)", "q → 나가기", "폴더 /w/proj 없음"] {
            assert!(out.contains(want), "{want}: {out}");
        }
        assert!(!out.contains("c → "), "등록한 플러그인이 없는 화면 플러그인 동작(canvas.pick)은 메뉴에 없다: {out}");
        w.restore_ready = true;
        let out = crate::view::screen(&mut w, 80, 24);
        assert!(out.contains("s → Restore") && !out.contains("(없음)") && out.contains("폴더 /w/proj 있음"), "되살릴 것이 있으면: {out}");
    }

    /// 다시 읽기 (main.rs `reload_plugins`): `porchr.reload()`는 다시 읽기 일, 새 호스트로 바꾸면 옛 Lua 창·모드·안내 키가 남지 않고
    /// 콜백 번호는 이어 센다
    #[test]
    fn reload_forgets_the_old_lua_state_and_continues_callback_ids() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut old = plugin_src(
            r#"
            porchr.mode.define("normal", { label = "NORMAL" })
            porchr.mode.set("normal")
            porchr.keymap.set("normal", "R", function() porchr.reload() end)
            porchr.keymap.set("normal", "Q", "quit")
            local b = porchr.buf.create()
            porchr.win.open(b, { name = "old_side", split = "left", width = 10 })
            porchr.action("usage.refresh", nil, function() end)
            "#,
        )
        .unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        old.start(&mut st);
        assert_eq!(st.mode_label.as_deref(), Some("NORMAL"));
        assert!(st.panels.borrow().win(WinName::intern("old_side")).is_some());
        assert_eq!(press(&mut old, &mut st, "R"), vec![Effect::ReloadPlugins], "porchr.reload()는 다시 읽기 일");
        let mut new = plugin_src(r#"porchr.mode.define("chat", { label = "", input = true }) porchr.mode.set("chat")"#).unwrap();
        new.continue_ids_from(&old);
        assert!(new.reg.borrow().next_cb >= old.reg.borrow().next_cb && old.reg.borrow().next_cb > 0, "옛 콜백 번호 뒤부터");
        drop(old);
        st.forget_plugins();
        new.start(&mut st);
        assert!(st.panels.borrow().win(WinName::intern("old_side")).is_none(), "옛 Lua 창은 없다");
        assert_eq!(st.mode_label, None, "새 조작의 모드 (이름표 없음)");
        assert_ne!(st.key_names.get(&Action::Quit).map(String::as_str), Some("Q"), "옛 키맵의 안내 키는 없다 (새 호스트의 내장 키 Ctrl+Q)");
        assert!(!st.vi_normal, "글을 받는 모드");
    }

    /// 다시 읽어도 떠 있는 엔진 창의 막기는 그대로: 플러그인·타이머가 연 처음 실행 창의 보인 뒤 잠깐, 창 번호는 이어 센다,
    /// 사용자가 켠 작업 과정 숨김도 그대로. 조작 고르기 뒤에 이어 여는 권한 모드 쪽도 보인 뒤 잠깐 막는다
    #[test]
    fn reload_keeps_the_guards_of_open_engine_windows() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let src = r#"porchr.mode.define("normal", { label = "N" }) porchr.mode.set("normal")"#;
        let mut old = plugin_src(src).unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        old.start(&mut st);
        st.hide_work = true;
        st.setup_gate.borrow_mut().settle = Duration::from_secs(60);
        st.setup_show(crate::setup::tests::info(None), false, false);
        let id = st.setup.id;
        crate::view::screen(&mut st, 100, 40);
        assert!(st.setup_gate.borrow_mut().may_answer(id, true).is_err(), "다시 읽기 전: 보인 뒤 잠깐");
        let mut new = plugin_src(src).unwrap();
        new.continue_ids_from(&old);
        drop(old);
        st.forget_plugins();
        new.carry_gates(&st);
        new.start(&mut st);
        crate::view::screen(&mut st, 100, 40);
        assert!(st.setup_gate.borrow_mut().may_answer(id, true).is_err(), "다시 읽은 뒤에도 보인 뒤 잠깐은 막는다");
        assert!(st.setup_gate.borrow_mut().open(false) > id, "창 번호는 이어 센다");
        assert!(st.hide_work, "사용자가 켠 작업 과정 숨김은 그대로");
        // 조작 고르기 뒤에 이어 여는 권한 모드 쪽: 켤 때의 처음 실행이어도 보인 뒤 잠깐
        st.setup.close();
        st.setup_show_chained(crate::setup::tests::info(None));
        crate::view::screen(&mut st, 100, 40);
        let chained = st.setup.id;
        assert!(st.setup_gate.borrow_mut().may_answer(chained, true).unwrap_err().contains("방금"), "이어 연 쪽은 보인 뒤 잠깐 막는다");
    }

    /// 키맵 조건 `when`: 참이 아니면 묶이지 않은 것처럼 (빈 입력창의 ?, 턴 중의 Esc), 안내 글의 키 이름은 그 동작의 키,
    /// 이름표가 빈 모드는 모드 이름이 없다, 글을 받는 모드라도 입력창 밖에서는 한글 자모를 영문 자리로
    #[test]
    fn keymap_when_empty_mode_label_and_hangul_outside_the_input() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut h = plugin_src(
            r#"
            porchr.opt.hangul_keys = true
            porchr.opt.builtin_keys = false
            porchr.mode.define("chat", { label = "", input = true, cursor = "bar" })
            porchr.mode.set("chat")
            porchr.keymap.set("chat", "?", function() HELP = (HELP or 0) + 1 end, { win = "input", when = function() return porchr.state().input == "" end })
            porchr.keymap.set("chat", "<Esc>", "agent.cancel", { desc = "멈추기", win = "input", when = function() porchr.notify("버린다") return porchr.state().in_turn end })
            porchr.keymap.set("chat", "j", function() DOWN = (DOWN or 0) + 1 end, { win = "transcript" })
            porchr.keymap.set("chat", "<C-o>", function() error("조건 오류") end, { when = function() error("깨진 조건") end })
            porchr.keymap.set("chat", "<C-l>", "input.clear", "지우기")
            "#,
        )
        .unwrap();
        let mut st = UiState::new("s".into(), "/".into(), None);
        h.start(&mut st);
        assert_eq!(st.mode_label, None, "이름표가 빈 모드는 모드 이름이 없다 (입력창 제목에 보이지 않는다)");
        press(&mut h, &mut st, "?");
        assert_eq!((h.lua.globals().get::<i64>("HELP").unwrap(), st.input.text()), (1, ""), "빈 입력창의 ?는 묶은 것");
        press(&mut h, &mut st, "a?");
        assert_eq!((h.lua.globals().get::<i64>("HELP").unwrap(), st.input.text()), (1, "a?"), "조건이 거짓이면 글자 그대로");
        let before = st.notice.clone();
        assert!(press(&mut h, &mut st, "<Esc>").is_empty(), "쉬는 턴의 Esc는 멈추기를 보내지 않는다");
        assert_eq!(st.notice, before, "조건 함수 안의 알림은 버린다");
        st.transcript.status.state = Some(porchr_proto::SessionState::Running);
        assert_eq!(press(&mut h, &mut st, "<Esc>"), vec![Effect::Cancel], "턴 중의 Esc는 멈추기");
        assert_eq!(st.key_names.get(&Action::Cancel).map(String::as_str), Some("Esc"), "안내 글(진행 줄)의 멈추기 키는 조건 있는 Esc");
        press(&mut h, &mut st, "<C-o>");
        assert!(st.notice.as_ref().is_some_and(|(m, _)| m.contains("깨진 조건")), "조건이 오류면 알리고 묶지 않은 것처럼: {:?}", st.notice);
        let rows = h.reg.borrow().keymap_list.clone();
        assert!(rows.iter().any(|r| r == &["입력창".to_string(), "Esc".into(), "멈추기".into()]), "이름표가 빈 모드의 창 키는 창 이름만: {rows:?}");
        assert!(rows.iter().any(|r| r == &["어디서나".to_string(), "Ctrl+l".into(), "지우기".into()]), "보통 키는 어디서나: {rows:?}");
        st.set_focus(WinName::TRANSCRIPT);
        press(&mut h, &mut st, "ㅓ");
        assert_eq!(h.lua.globals().get::<i64>("DOWN").unwrap(), 1, "글을 받는 모드라도 입력창 밖에서는 ㅓ = j");
        st.set_focus(WinName::INPUT);
        press(&mut h, &mut st, "<C-l>ㅓ");
        assert_eq!(st.input.text(), "ㅓ", "입력창에서는 자모 그대로 글");
        let bad = plugin_src(r#"porchr.mode.define("chat", { input = true }) porchr.keymap.set("chat", "x", "input.clear", { when = 1 })"#);
        assert!(bad.err().is_some_and(|e| format!("{e:#}").contains("when은 함수")), "when은 함수만");
    }
}

/// 화면 묶음 porchr-code의 세션 트리 플러그인 시험: 호스트 안쪽(Lua·창 저장소)을 보려고 이 모듈의 자식으로 둔다
#[cfg(test)]
#[path = "code_tree_tests.rs"]
mod code_tree_tests;

#[cfg(test)]
#[path = "code_statusline_tests.rs"]
mod code_statusline_tests;

#[cfg(test)]
#[path = "code_transcript_tests.rs"]
mod code_transcript_tests;

#[cfg(test)]
#[path = "code_notify_tests.rs"]
mod code_notify_tests;

/// 대화 창 꾸미기 고리 시험 (decor.rs)
#[cfg(test)]
#[path = "decor_tests.rs"]
mod decor_tests;

/// 답 고르기의 맡기·엔진이 지키는 것·최소판 시험 (ask_api.rs)
#[cfg(test)]
#[path = "ask_claim_tests.rs"]
mod ask_claim_tests;

/// 화면 묶음 porchr-code의 답 고르기 플러그인 시험
#[cfg(test)]
#[path = "code_ask_tests.rs"]
mod code_ask_tests;

/// 화면 묶음 porchr-code의 확인 창 플러그인 시험
#[cfg(test)]
#[path = "code_confirm_tests.rs"]
mod code_confirm_tests;

/// 확인 창의 맡기·엔진이 지키는 것·최소판 시험 (confirm_api.rs)
#[cfg(test)]
#[path = "confirm_claim_tests.rs"]
mod confirm_claim_tests;
#[cfg(test)]
#[path = "setup_claim_tests.rs"]
mod setup_claim_tests;
#[cfg(test)]
#[path = "code_folder_adopt_tests.rs"]
mod code_folder_adopt_tests;

/// 알림의 맡기·보내기 시험 (notify_api.rs)
#[cfg(test)]
#[path = "notify_claim_tests.rs"]
mod notify_claim_tests;

/// which-key 창·자동완성 창·찾기 줄의 읽기·맡기 시험 (pickers_api.rs)
#[cfg(test)]
#[path = "pick_claim_tests.rs"]
mod pick_claim_tests;

/// 화면 묶음 porchr-code의 which-key 창·자동완성 창·찾기 줄 시험
#[cfg(test)]
#[path = "code_pickers_tests.rs"]
mod code_pickers_tests;

/// 목록 창이 읽는 것·부르는 동작 시험 (lists_api.rs)
#[cfg(test)]
#[path = "lists_api_tests.rs"]
mod lists_api_tests;

/// 화면 묶음 porchr-code의 목록 창 시험
#[cfg(test)]
#[path = "code_lists_tests.rs"]
mod code_lists_tests;

/// 마우스 시험 (mouse.rs): 화면 묶음 porchr-code (+ porchr-nvim)의 화면 칸으로 누르기·끌기·바퀴
#[cfg(test)]
#[path = "code_mouse_tests.rs"]
mod code_mouse_tests;

/// 세션 찾기·이름 바꾸기 창이 읽는 것·부르는 동작 시험 (search_api.rs)
#[cfg(test)]
#[path = "search_api_tests.rs"]
mod search_api_tests;

/// 화면 묶음 porchr-code의 세션 고르기·이름 바꾸기·세션 찾기 창 시험
#[cfg(test)]
#[path = "code_sessions_tests.rs"]
mod code_sessions_tests;

/// 화면 묶음 porchr-code의 normal 조작 플러그인·처음 실행 창의 조작 고르기 시험
#[cfg(test)]
#[path = "code_keymap_tests.rs"]
mod code_keymap_tests;

/// 화면 묶음 porchr-code의 모델·effort·권한 모드 창(세션 spec)과 머리줄 spec 시험
#[cfg(test)]
#[path = "code_spec_tests.rs"]
mod code_spec_tests;

/// 화면 묶음 porchr-code의 보낸 글 찾기 창과 normal 조작의 보낸 글 키 시험 (porchr#26)
#[cfg(test)]
#[path = "code_history_tests.rs"]
mod code_history_tests;

/// 화면 묶음 porchr-code의 휴지통 창 시험 (trash_api.rs)
#[cfg(test)]
#[path = "code_trash_tests.rs"]
mod code_trash_tests;

/// 그림 그리기 시험: 놓기 → 화면 칸 → 터미널 명령 (image_api.rs·view.rs·graphics.rs)
#[cfg(test)]
#[path = "image_view_tests.rs"]
mod image_view_tests;

/// 화면 배경·창 배경 그리기 시험 (background.rs·view.rs·graphics.rs)
#[cfg(test)]
#[path = "background_view_tests.rs"]
mod background_view_tests;
