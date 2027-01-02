//! UI 상태 + 코어 연결. state.rs가 낸 일(Effect)을 코어 호출로 바꾼다.

use crate::plugin::PluginHost;
use crate::sessions::Notifier;
use crate::state::{CompatWarning, Effect, NewPick, UiState};
use crate::wins::WinName;
use std::io::Write;
use anyhow::Result;
use porchr_client::mux::{MuxClient, Notes};
use porchr_client::paths::Paths;
use porchr_client::Compat;
use porchr_proto::rpc::{
    method, notify, CreateParams,
    CreateResult, DeleteChildren, DeleteParams, DeleteResult, ElicitationRespondParams, FlowEndParams, FlowHandoffParams, FlowHandoffResult, FlowListResult, FlowRemoved,
    HandoffStatus, Notification, PermissionRespondParams, PromptParams, SessionRef,
    SearchResult, SessionRemoved, SubscribeParams, SubscribeResult,
};
use porchr_proto::{RawEvent, SessionInfo};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::mpsc;

/// `core.hello`에 보내는 이름 (코어는 이 이름의 연결을 porchr-ui로 센다: 마지막 porchr-ui가 닫힐 때 설정 `[core] on_ui_quit`, quit.rs)
pub const CLIENT_NAME: &str = porchr_proto::rpc::UI_CLIENT;

/// 닫을 때 코어에 묻기·코어 끄기를 기다리는 한도 (코어가 멈춰 있어도 닫히게)
const QUIT_ASK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// `core.hello`로 본 것
pub struct Hello {
    /// 프로토콜이 맞지 않거나 확인하지 못했다
    pub compat: Option<CompatWarning>,
    /// 도는 코어와 깐 porchr의 버전이 다르다
    pub gap: Option<porchr_client::VersionGap>,
}

/// 뒤에서 한 코어 호출의 답: 루프를 막지 않게 따로 부르고, 답은 main.rs 루프가 [`App::on_background`]로 받는다.
/// 파일 후보는 CLI가 턴 중에 늦게 답할 수 있고, 권한 모드는 claude를 띄운 뒤에 바꿔서 몇 초 걸릴 수 있다
pub enum Background {
    Files { session_id: String, query: String, result: Result<porchr_proto::rpc::FileSuggestionsResult> },
    PermissionMode { session_id: String, result: Result<porchr_proto::rpc::PermissionModeSetResult> },
    /// 세션 spec 바꾸기 (`session.spec.set`): 화면 플러그인의 콜백, 보낸 칸 (일부만 됐을 때 된 칸을 값과 같이 알린다), 답
    SpecSet { cb: Option<u64>, asked: crate::status_api::SpecAsked, result: Result<porchr_proto::rpc::SpecSetResult> },
    /// 이어받기 (`session.adopt`, adopt_api.rs): 보이는 이름(오류 글), 화면 플러그인의 콜백, 답
    Adopted { label: String, cb: Option<u64>, result: Result<porchr_proto::rpc::AdoptResult> },
    /// 뒤에서 한 `porchr.fetch` (에이전트 세션 목록: 그 CLI 기록을 읽는 데 걸린다): 콜백 번호와 답 (아니면 까닭 글)
    Fetched { id: u64, result: std::result::Result<serde_json::Value, String> },
    /// 세션 지우기 (porchr#25): 묶음 번호와 보낸 지우기마다 (세션 id, 답). 코어는 받으면 바로 답한다
    Deleted { batch: u64, results: Vec<(String, Result<DeleteResult>)> },
    /// 다음 고리에서 할 일 (플러그인 콜백이 쌓은 일)
    Effects(Vec<Effect>),
    /// 뒤에서 읽은 클립보드 그림 (`input.paste_image`): 읽기 시작할 때 보던 세션
    ClipImage { session_id: String, result: std::result::Result<crate::attach::Clip, String> },
    /// 에이전트 프로세스 닫기 (`session.close`, close_agent.rs): 코어는 프로세스가 끝날 때까지 기다렸다가 답한다
    Closed { session_id: String, result: Result<serde_json::Value> },
    /// 휴지통 목록 (`porchr.fetch("trash")`): 콜백 번호와 답
    TrashList { id: u64, result: Result<porchr_proto::rpc::TrashListResult> },
    /// 휴지통에 한 일 (`trash.restore`·`trash.empty`, trash_api.rs)
    TrashDone { job: crate::trash_api::Job, cb: Option<u64>, result: Result<crate::trash_api::Done> },
    /// 닫기 전에 물은 `core.on_ui_quit` (quit.rs). `confirmed`: 확인 창에서 예를 고른 뒤 다시 물었다
    QuitAsked { confirmed: bool, asked: crate::quit::Asked },
    /// 닫기 전에 코어를 끈 결과 (`core.shutdown`, 소켓이 없어질 때까지 기다린 것까지)
    QuitStopped(crate::quit::Shut),
}

/// 코어 오류의 번호 (코어 오류가 아니면 None)
fn rpc_code(e: &anyhow::Error) -> Option<i64> {
    e.downcast_ref::<porchr_client::mux::CallError>().map(|c| c.0.code)
}

/// 코어 오류의 글 그대로 (코어 오류가 아니면 전체 글)
fn rpc_message(e: &anyhow::Error) -> String {
    match e.downcast_ref::<porchr_client::mux::CallError>() {
        Some(c) => c.0.message.clone(),
        None => format!("{e:#}"),
    }
}

/// run_effect 뒤에 루프가 할 일
pub enum Flow {
    Continue,
    Quit,
    /// 코어가 없으면 띄우고 다시 붙는다
    Reconnect,
    /// 입력창 글을 `$EDITOR`로 편집한다 (main.rs가 화면을 넘겨준다)
    Editor,
    /// 파일을 `$EDITOR`로 연다. 0으로 끝나면 `then` (main.rs)
    EditFile { path: String, then: Option<Effect> },
    /// 에이전트 CLI의 로그인: 화면을 넘겨 `porchr login`을 돌린다 (main.rs)
    Login { agent: String },
    /// 플러그인을 다시 찾고 새 Lua 상태로 읽는다 (main.rs `reload_plugins`)
    Reload,
}

/// 플러그인을 다시 찾을 때 쓰는 켤 때의 인자 (처음 실행 창의 조작 고르기, `porchr.reload()`)
#[derive(Debug, Clone, Default)]
pub struct PluginArgs {
    pub no_plugins: bool,
    pub no_keymap: bool,
    pub cli: Vec<std::path::PathBuf>,
    pub screen: Option<std::path::PathBuf>,
    pub config: std::path::PathBuf,
    pub plugins_dirs: Vec<std::path::PathBuf>,
}

impl PluginArgs {
    pub fn request(&self) -> crate::discover::Request<'_> {
        crate::discover::Request {
            no_plugins: self.no_plugins,
            no_keymap: self.no_keymap,
            cli: &self.cli,
            screen: self.screen.as_deref(),
            config: &self.config,
            plugins_dirs: &self.plugins_dirs,
        }
    }
}

pub struct App {
    client: Arc<MuxClient>,
    paths: Paths,
    pub state: UiState,
    /// 새 세션을 만들 때 넘길 권한 모드 (porchr-ui --permission-mode)
    new_session_mode: Option<String>,
    /// Lua 플러그인 (없으면 내장 키맵)
    plugin: Option<PluginHost>,
    /// tmux 패인 표시 `@pane-is-vim` (tmuxpane.rs): nvim식 조작이면 켜 두고, 끝날 때·화면을 넘기는 동안 끈다
    pub pane_mark: crate::tmuxpane::PaneMark,
    /// 가장자리에서 넘길 tmux 패인으로 맞은 판정 (켤 때 본 판정이 없을 때 넘기며 본다: tmuxpane::nav_pane)
    tmux_own_pane: Option<String>,
    /// 새 권한 요청·질문 알림 (`[ui] notify`)
    notifier: Notifier,
    /// 뒤에서 한 코어 호출의 답 ([`Background`])
    bg_tx: mpsc::UnboundedSender<Background>,
    bg_rx: Option<mpsc::UnboundedReceiver<Background>>,
    /// 권한 모드 바꾸기가 코어에서 도는 세션과 그동안 더 누른 수 (Shift+Tab을 빨리 여러 번 눌러도 세션마다 하나씩, 코어가 앞 것의
    /// 결과에서 다음을 고른다. 다른 세션에서 누른 것은 따로 센다)
    mode_busy: std::collections::HashMap<String, u32>,
    /// 지우는 중인 세션 묶음 (porchr#25): 다 지우면 알림 하나
    deletes: crate::deleting::DeleteBatches,
    /// 플러그인을 다시 찾을 때 쓰는 켤 때의 인자 (main.rs가 채운다)
    pub plugin_args: PluginArgs,
    /// 읽은 조작 플러그인을 어디서 골랐나·그 이름 (처음 실행 창의 조작 고르기가 보인다)
    pub keymap_from: crate::discover::KeymapFrom,
    pub keymap_loaded: Option<String>,
    /// 마지막으로 안 처음 실행 창의 조작 답 (main.rs가 켤 때 채운다)
    pub keymap_answer: Option<String>,
    /// 플러그인을 다시 읽었다: main 고리가 새 Lua 상태의 작업 수신기를 받는다
    reloaded: bool,
    /// Cmd+V 붙여넣기 이벤트 (OSC 5522): 모드와 진행 중인 읽기 (main.rs가 켤 때 환경을 보고 채운다)
    pub paste_events: crate::pasteevent::PasteEvents,
    /// 코어에 구독한 세션: 지금 세션과 탭에 보이는 다른 세션 (porchr#52, [`App::sync_visible`]). 켤 때의 세션은 main.rs가 구독했다
    subscribed: std::collections::HashSet<String>,
    /// 목록을 다시 읽을 일을 냈다 (`changes.missed`, [`Effect::ReloadLists`]): 한 번에 몰려 온 알림이 여러 번 읽게 하지 않는다
    lists_stale: bool,
    /// 켤 때 읽은 ui-snapshot (porchr#79, snapshot.rs): 시작 화면의 Restore가 되살린다 (그 뒤 이 porchr-ui가 남긴 것이 아니다).
    /// 읽지 못했으면 그 까닭 (Restore를 누르면 알린다)
    snapshot: Option<crate::snapshot::UiSnapshot>,
    snapshot_note: Option<String>,
    /// 마지막으로 남긴 ui-snapshot (남긴 때는 0으로: 바뀌었을 때만 다시 쓴다)과 남기려고 본 때, 남기지 못했다고 기록했나 (한 번만)
    snapshot_last: Option<crate::snapshot::UiSnapshot>,
    snapshot_at: std::time::Instant,
    snapshot_failed: bool,
}

/// 붙여넣기 이벤트 메시지를 다룬 결과 (main 고리가 쓴다)
#[derive(Default)]
pub struct ClipOut {
    /// 터미널에 쓸 것 (읽기 요청·모드 끄기)
    pub write: String,
    /// 키 기록 줄
    pub log: Vec<String>,
    pub effects: Vec<Effect>,
}

impl App {
    /// `info`가 없으면 welcome 상태 (세션 없이 켰다: `launch_cwd`에 첫 글을 보내면 새 세션, porchr#46)
    pub fn new(
        client: Arc<MuxClient>,
        paths: Paths,
        info: Option<&SessionInfo>,
        launch_cwd: Option<&str>,
        all: Vec<SessionInfo>,
        new_session_mode: Option<String>,
        mut plugin: Option<PluginHost>,
    ) -> Self {
        let mut state = match info {
            Some(info) => {
                let mut st = UiState::new(info.session_id.clone(), info.cwd.clone(), info.permission_mode.clone());
                st.transcript.status.state = Some(info.state);
                st
            }
            None => UiState::new(String::new(), launch_cwd.unwrap_or(".").to_string(), None),
        };
        state.launch_cwd = launch_cwd.map(String::from);
        // 세션 없이 켜면 시작 화면 (porchr#79): 입력창이 없고 포커스는 그 window
        if info.is_none() {
            state.tab = crate::splits::Tab::start();
            state.focus = WinName::START;
        }
        // 띄운 폴더의 ui-snapshot (시작 화면 Restore)
        let (snapshot, snapshot_note) = match launch_cwd.map(|c| crate::snapshot::load(&paths.state, c)) {
            Some(crate::snapshot::Loaded::Found(s)) => (Some(s), None),
            Some(crate::snapshot::Loaded::Unreadable(m)) => (None, Some(m)),
            _ => (None, None),
        };
        state.restore_ready = snapshot.as_ref().is_some_and(|s| s.has_content());
        state.sessions_dir = Some(paths.sessions_dir());
        state.sessions.set_all(all);
        state.clip_read = Some(crate::clipboard::read);
        let (bg_tx, bg_rx) = mpsc::unbounded_channel();
        let notifier = match crate::ui_config::notifier(&paths.config) {
            Ok(n) => n,
            Err(e) => {
                state.warn(t!("app.notify_setting_failed", error = format!("{e:#}")));
                Notifier { in_tmux: std::env::var_os("TMUX").is_some(), ..Default::default() }
            }
        };
        // 화면 플러그인이 `porchr.state().notify`로 읽는다 (턴 끝 알림을 언제 낼지)
        state.notifier = notifier.clone();
        if let Some(p) = plugin.as_mut() {
            // 읽는 동안 쌓인 일(콜백을 기다리는 동작, fetch)은 첫 고리에서
            let effects = p.start(&mut state);
            if !effects.is_empty() {
                let _ = bg_tx.send(Background::Effects(effects));
            }
            // 읽은 플러그인은 기록만 (켤 때마다 뜨던 알림)
            state.log(t!("app.plugins_loaded", names = p.loaded.join(", ")));
        }
        Self {
            client,
            paths,
            state,
            new_session_mode,
            pane_mark: crate::tmuxpane::PaneMark::default(),
            tmux_own_pane: None,
            plugin,
            notifier,
            bg_tx,
            bg_rx: Some(bg_rx),
            mode_busy: Default::default(),
            deletes: Default::default(),
            plugin_args: Default::default(),
            keymap_from: Default::default(),
            keymap_loaded: None,
            keymap_answer: None,
            reloaded: false,
            paste_events: crate::pasteevent::PasteEvents::new(None),
            subscribed: info.map(|i| i.session_id.clone()).into_iter().collect(),
            lists_stale: false,
            snapshot,
            snapshot_note,
            snapshot_last: None,
            snapshot_at: std::time::Instant::now(),
            snapshot_failed: false,
        }
    }

    /// 지금 화면을 띄운 폴더의 ui-snapshot으로 남긴다 (porchr#79): 닫을 때(`closing`)는 늘, 그 밖에는 지난번 남긴 것과 다를 때만. 되살릴
    /// 것(세션·캔버스)이 없으면 남기지 않는다 (지난 것을 지킨다). 띄운 폴더를 모르면 남기지 않는다
    pub fn save_snapshot(&mut self, closing: bool) {
        self.snapshot_at = std::time::Instant::now();
        let Some(folder) = self.state.launch_cwd.clone() else { return };
        let mut snap = crate::snapshot::of(&self.state, &folder, 0);
        if !snap.has_content() || (!closing && self.snapshot_last.as_ref() == Some(&snap)) {
            return;
        }
        self.snapshot_last = Some(snap.clone());
        snap.saved_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        if let Err(e) = crate::snapshot::write(&self.paths.state, &snap, &crate::snapshot::to_text(&snap)) {
            if !std::mem::replace(&mut self.snapshot_failed, true) {
                self.state.log(t!("snapshot.write_failed", error = e.to_string()));
            }
        }
    }

    /// 켤 때 읽은 ui-snapshot을 되살린다 (porchr#79 시작 화면 Restore, `snapshot.restore`): 탭들을 바꾸고 지금 탭의 세션에 붙는다. 지운 세션·
    /// 캔버스로 열 수 없게 된 파일은 건너뛴다. 묻지 않는다. 없거나 읽지 못했으면 알리기만
    async fn restore_snapshot(&mut self) {
        let Some(snap) = self.snapshot.clone().filter(|s| s.has_content()) else {
            let msg = self.snapshot_note.clone().unwrap_or_else(|| t!("snapshot.none").into_owned());
            self.state.notify(msg);
            return;
        };
        if !self.state.connected {
            self.state.warn(t!("snapshot.disconnected"));
            return;
        }
        let st = &self.state;
        let alive = |b: &crate::splits::Buf| match b {
            crate::splits::Buf::Session(id) => st.sessions.get(id).is_some_and(|i| !i.deleting),
            crate::splits::Buf::Canvas(p) => st.canvas_target(p).is_ok(),
            _ => true,
        };
        let Some((tabs, at)) = crate::snapshot::rebuild(&snap, &self.state.tab, &alive) else {
            self.state.notify(t!("snapshot.all_gone"));
            return;
        };
        let count = tabs.len();
        let mut list = vec![];
        let mut cur_focus = crate::snapshot::Focus::Input;
        for (i, r) in tabs.into_iter().enumerate() {
            let mut t = r.tab;
            t.reopen_tree = r.tree;
            let window = t.name_of(t.cur);
            if i == at {
                cur_focus = r.focus;
            } else {
                t.focus = match r.focus {
                    crate::snapshot::Focus::Input => Some(WinName::INPUT),
                    _ => window,
                };
            }
            list.push(t);
        }
        let Some((ring, cur)) = crate::splits::TabRing::from_tabs(list, at) else { return };
        // 앞 탭들(시작 화면 탭)의 붙은 Lua 창·canvas 본문 버퍼를 버린다
        let old = std::mem::replace(&mut self.state.tab, cur);
        let old_ring = std::mem::replace(&mut self.state.tabs, ring);
        {
            let mut panels = self.state.panels.borrow_mut();
            panels.switch_tab(old.id, self.state.tab.id);
            panels.drop_tab(old.id);
            for t in old_ring.others() {
                panels.drop_tab(t.id);
            }
        }
        for t in std::iter::once(&old).chain(old_ring.others()) {
            for id in t.canvas_wins() {
                self.state.canvas.forget_win(id);
            }
        }
        self.state.restore_ready = false;
        self.snapshot = None;
        let focus = match cur_focus {
            crate::snapshot::Focus::Input => WinName::INPUT,
            _ => self.state.tab.name_of(self.state.tab.cur).unwrap_or(WinName::INPUT),
        };
        self.state.log(t!("snapshot.restored", tabs = count));
        let session = self.state.tab.session.clone();
        let r = self.attach_as(&session, Attach::Keep(Some(focus))).await;
        if let Err(e) = r {
            self.state.error(t!("app.switch_failed", error = format!("{e:#}")));
            self.enter_without(&session, Some(focus)).await;
        }
        self.state.take_reopen_tree();
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    /// 처음 실행 창에서 고른 조작 플러그인 (코어에서 다시 읽는다. 코어에 닿지 않으면 마지막으로 안 답: 끊긴 동안 다시 읽어도 기본으로 돌아가지 않게)
    pub async fn keymap_answer(&mut self) -> Option<String> {
        if let Ok(a) = Self::read_keymap_answer(&self.client).await {
            self.keymap_answer = a;
        }
        self.keymap_answer.clone()
    }

    /// 다시 읽은 플러그인 호스트로 바꾼다 (main.rs `reload_plugins`): 옛 Lua 상태를 버리고(콜백 번호는 이어 센다: 뒤에서 오는 옛 답이 새 콜백에
    /// 닿지 않게) 엔진 상태에서 플러그인이 채운 것을 지운 뒤 새 호스트로 시작한다
    pub fn replace_plugin(&mut self, mut new: Option<PluginHost>, from: crate::discover::KeymapFrom, keymap: Option<String>) {
        if let (Some(n), Some(old)) = (new.as_mut(), self.plugin.as_ref()) {
            n.continue_ids_from(old);
        }
        self.plugin = None;
        self.state.forget_plugins();
        if let Some(n) = new.as_mut() {
            n.carry_gates(&self.state);
        }
        self.plugin = new;
        // 다시 읽은 조작이 nvim식이 아니게 됐으면 표시를 거두고, 새로 nvim식이면 둔다
        let want = self.plugin.as_ref().is_some_and(|p| p.tmux_pane_is_vim);
        if want != self.pane_mark.owned().is_some() {
            self.pane_mark.release(&crate::tmuxpane::RealTmux);
            self.pane_mark = crate::tmuxpane::PaneMark::claim(want, crate::tmuxpane::PaneMark::env_pane(), &crate::tmuxpane::RealTmux);
        }
        self.keymap_from = from;
        self.keymap_loaded = keymap;
        self.reloaded = true;
        if let Some(p) = self.plugin.as_mut() {
            let effects = p.start(&mut self.state);
            if !effects.is_empty() {
                let _ = self.bg_tx.send(Background::Effects(effects));
            }
            self.state.notify(t!("app.plugins_reloaded", names = p.loaded.join(", ")));
        } else {
            self.state.notify(t!("app.plugins_reloaded_none"));
        }
    }

    /// 읽은 조작이 nvim식인가 (`porchr.opt.tmux_pane_is_vim`): tmux 패인 표시를 둔다 (tmuxpane.rs)
    pub fn plugin_tmux_pane_is_vim(&self) -> bool {
        self.plugin.as_ref().is_some_and(|p| p.tmux_pane_is_vim)
    }

    /// 플러그인을 다시 읽었나 (한 번만 참)
    pub fn take_reloaded(&mut self) -> bool {
        std::mem::take(&mut self.reloaded)
    }

    /// 일들을 다음 고리에서 한다 (지금 일을 하는 중이라: main.rs `draw_now`가 그린 화면 플러그인의 일)
    pub fn defer(&self, effects: Vec<Effect>) {
        if !effects.is_empty() {
            let _ = self.bg_tx.send(Background::Effects(effects));
        }
    }

    /// 뒤에서 한 코어 호출의 답을 받는 쪽 (main.rs 루프가 한 번 가져간다)
    pub fn take_background(&mut self) -> mpsc::UnboundedReceiver<Background> {
        self.bg_rx.take().expect("한 번만 가져간다")
    }

    /// 코어 호출을 뒤에서 한다. 답은 `done`으로 묶어 [`App::on_background`]로
    fn background<F>(&self, call: F)
    where
        F: std::future::Future<Output = Background> + Send + 'static,
    {
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let _ = tx.send(call.await);
        });
    }

    fn ask_files(&self, query: String) {
        // welcome 상태: 물을 세션이 없다 (파일 후보는 세션이 생긴 뒤)
        if self.state.welcome() {
            return;
        }
        let client = self.client.clone();
        let session_id = self.state.session_id.clone();
        self.background(async move {
            let params = porchr_proto::rpc::FileSuggestionsParams { session_id: session_id.clone(), query: query.clone() };
            let result = client.call_as(method::SESSION_FILE_SUGGESTIONS, params).await;
            Background::Files { session_id, query, result }
        });
    }

    fn next_permission_mode(&mut self) {
        let session_id = self.state.session_id.clone();
        self.next_permission_mode_in(session_id);
    }

    fn next_permission_mode_in(&mut self, session_id: String) {
        if let Some(more) = self.mode_busy.get_mut(&session_id) {
            *more += 1;
            return;
        }
        self.mode_busy.insert(session_id.clone(), 0);
        let client = self.client.clone();
        self.background(async move {
            let params = porchr_proto::rpc::PermissionModeSetParams { session_id: session_id.clone(), mode: None };
            let result = client.call_as(method::SESSION_PERMISSION_MODE_SET, params).await;
            Background::PermissionMode { session_id, result }
        });
    }

    /// 0.5초마다 (main.rs): 알림 창 지우기 등. 머리줄의 git 브랜치는 화면 플러그인이 읽는다 (porchr-code statusline)
    pub fn tick(&mut self) {
        self.state.tick();
        // 갑자기 끝날 때를 대비해 바뀐 화면을 남긴다 (porchr#79)
        if self.snapshot_at.elapsed() >= crate::snapshot::EVERY {
            self.save_snapshot(false);
        }
    }

    /// 구독 사용량을 읽는다 (붙을 때, 다시 붙을 때, 사용량 창을 열 때). 그 뒤로는 `usage.changed`로 고친다.
    /// 옛 코어는 `usage.get`을 모른다: 그때는 지금 세션의 값만 쓴다
    pub async fn load_usage(&mut self) {
        match self.client.call_as::<_, porchr_proto::rpc::UsageResult>(method::USAGE_GET, json!({})).await {
            Ok(r) => self.state.usage.set_all(r.agents),
            Err(e) => {
                // 옛 코어: 앞 코어(더 새 것)에서 받은 값을 버리고 이 세션의 값으로 (굳지 않게), 기록은 한 번만
                if e.downcast_ref::<porchr_client::mux::CallError>().is_some_and(|c| c.0.code == porchr_proto::rpc::code::METHOD_NOT_FOUND) {
                    self.state.usage.agents.clear();
                    if std::mem::replace(&mut self.state.usage.unsupported, true) {
                        return;
                    }
                }
                self.state.log(t!("app.usage_failed", error = format!("{e:#}")));
            }
        }
    }

    /// 에이전트 CLI의 상태를 읽는다 (붙을 때, 다시 붙을 때). 그 뒤로는 `agents.changed`로 고친다. 찾지 못함·로그인 안 됨이면 주의 알림을 한
    /// 번 띄운다. 옛 코어는 `agents.get`을 모른다: 그때는 모두 모름 (모델 창은 지금처럼 목록)
    pub async fn load_agents(&mut self) {
        match self.client.call_as::<_, porchr_proto::rpc::AgentsResult>(method::AGENTS_GET, json!({})).await {
            Ok(r) => {
                let current = self.state.login_agent();
                for (s, p) in self.state.agents.set_all(r.agents, r.default_agent, &current) {
                    self.warn_agent(&s, p);
                }
            }
            Err(e) if rpc_code(&e) == Some(porchr_proto::rpc::code::METHOD_NOT_FOUND) => self.state.agents.set_unsupported(),
            Err(e) => self.state.log(t!("app.agents_failed", error = format!("{e:#}"))),
        }
    }

    /// 설정 파일 `[[pinned]]`의 이름 붙인 spec을 읽는다 (붙을 때, 다시 붙을 때). 그 뒤로는 `pinned.changed`로 고친다. 옛 코어는
    /// `pinned.get`을 모른다: 조용히 빈 목록 (모델 창에 Pinned 영역이 없다)
    pub async fn load_pinned(&mut self) {
        match self.client.call_as::<_, porchr_proto::rpc::PinnedResult>(method::PINNED_GET, json!({})).await {
            Ok(r) => self.state.pinned = r.pinned,
            Err(e) if rpc_code(&e) == Some(porchr_proto::rpc::code::METHOD_NOT_FOUND) => self.state.pinned.clear(),
            Err(e) => self.state.log(t!("app.pinned_failed", error = format!("{e:#}"))),
        }
    }

    /// 에이전트 CLI에 사용자가 할 일이 있다 (오른쪽 위 주의 알림). 모델 창이 같은 안내를 창 전체로 보인다
    fn warn_agent(&mut self, s: &porchr_proto::rpc::AgentStatus, p: crate::agents::Problem) {
        let name = self.state.agents.label(&s.agent);
        match p {
            crate::agents::Problem::Missing => self.state.warn(t!("app.agent_missing", name = name, command = s.command)),
            crate::agents::Problem::LoggedOut => {
                let hint = self.state.hint(crate::keymap::Action::AgentLogin, &t!("app.hint_login"));
                // `porchr login`만 치면 Claude Code의 로그인이다
                let command = if s.agent == "claude" { "porchr login".to_string() } else { format!("porchr login --agent {}", s.agent) };
                self.state.warn(t!("app.agent_logged_out", name = name, command = command, hint = hint));
            }
        }
    }

    /// 뒤에서 한 코어 호출의 답. 돌려준 일은 루프가 한다 (이어받은 세션으로 가기)
    pub fn on_background(&mut self, done: Background) -> Vec<Effect> {
        match done {
            Background::Effects(e) => return e,
            Background::ClipImage { session_id, result } => self.state.attach_clip(&session_id, result),
            Background::Closed { session_id, result } => self.state.agent_closed(&session_id, result.map(|_| ()).map_err(|e| rpc_message(&e))),
            Background::QuitAsked { confirmed, asked } => {
                self.state.quit_pending = false;
                match self.state.quit_answered(confirmed, asked) {
                    crate::quit::QuitStep::Close => return vec![Effect::QuitNow],
                    crate::quit::QuitStep::Shutdown => self.shutdown_core(),
                    crate::quit::QuitStep::Asked => {}
                }
            }
            Background::QuitStopped(shut) => {
                self.state.quit_pending = false;
                self.state.quit_shut(shut);
                return vec![Effect::QuitNow];
            }
            // 세션 spec (`session.spec.set`): 답을 콜백으로. 코어가 거절했으면(에이전트의 거절 글 그대로, 받을 수 없는 값, 옛 코어) 엔진이
            // 오류로 알리고 ok = false (콜백이 없어도 알린다). 일부만 됐으면(`failed`) 된 칸과 안 된 칸을 주의 알림 하나로 알리고 ok = true
            // (머리줄은 코어가 준 실제 값)
            Background::SpecSet { cb, asked, result } => {
                let (ok, value) = match result {
                    Ok(r) => {
                        if let Some(m) = crate::status_api::spec_partial_notice(&self.state, &asked, &r.failed) {
                            self.state.warn(m);
                        }
                        (true, crate::status_api::spec_set_json(&r))
                    }
                    Err(e) => {
                        let m = match rpc_code(&e) {
                            Some(porchr_proto::rpc::code::METHOD_NOT_FOUND) => t!("app.spec_unsupported").into_owned(),
                            _ => t!("app.spec_failed", error = rpc_message(&e)).into_owned(),
                        };
                        self.state.error(m.clone());
                        (false, json!(m))
                    }
                };
                return cb.map(|id| Effect::PluginCallback { id, ok, value: Some(value) }).into_iter().collect();
            }
            // 화면 플러그인이 건 이어받기 (`session.adopt_id`·충돌 창, adopt_api.rs): 답을 콜백으로. 화면을 옮기는 일은 플러그인이 한다.
            // 코어가 거절했거나 알 수 없는 답이면 엔진이 오류로 알리고 ok = false (콜백이 없어도 알린다)
            Background::Adopted { label, cb, result } => {
                let answer = match result {
                    Ok(r) => crate::adopt_api::answer_json(&r),
                    Err(e) => Err(crate::adopt_api::failed_text(rpc_code(&e), &rpc_message(&e), &label)),
                };
                let (ok, value) = match answer {
                    Ok(v) => (true, v),
                    Err(m) => {
                        self.state.error(m.clone());
                        (false, json!(m))
                    }
                };
                return cb.map(|id| Effect::PluginCallback { id, ok, value: Some(value) }).into_iter().collect();
            }
            Background::TrashList { id, result } => {
                let (ok, value) = match result {
                    Ok(r) => {
                        let v = crate::trash_api::list_json(&r);
                        self.state.trash = Some(r);
                        (true, v)
                    }
                    Err(e) => (false, json!(crate::trash_api::failed_text(rpc_code(&e), &rpc_message(&e)))),
                };
                return vec![Effect::PluginCallback { id, ok, value: Some(value) }];
            }
            Background::TrashDone { job, cb, result } => {
                let result = result.map_err(|e| crate::trash_api::failed_text(rpc_code(&e), &rpc_message(&e)));
                let Some((ok, value)) = self.state.trash_done(&job, cb, result) else { return vec![] };
                return cb.map(|id| Effect::PluginCallback { id, ok, value: Some(value) }).into_iter().collect();
            }
            Background::Deleted { batch, results } => {
                let mut answers = vec![];
                for (id, result) in results {
                    match result {
                        Ok(r) => {
                            // 올린 sub는 목록 알림(sessions.changed)으로도 오지만 트리가 바로 맞게 여기서도
                            for p in &r.promoted_subs {
                                if let Some(mut i) = self.state.sessions.get(p).cloned() {
                                    i.parent_session_id = None;
                                    self.state.sessions.update(i);
                                }
                            }
                            let subs = r.deleted_subs.into_iter().map(|d| (d.session_id, d.trash_path));
                            answers.push(crate::deleting::Answer::Accepted { sessions: std::iter::once((r.session_id, r.trash_path)).chain(subs).collect() });
                        }
                        // 답을 받지 못했다 (코어와 끊겼다): 코어가 받았을 수 있으니 표시는 그대로 두고, 다시 붙을 때 목록으로 가른다
                        Err(e) if rpc_code(&e).is_none() => answers.push(crate::deleting::Answer::Unknown { session_id: id }),
                        Err(e) => {
                            // 받지 않았다: 먼저 붙인 지우는 중 표시를 푼다 (이미 지우는 중이던 것은 그대로)
                            if rpc_code(&e) != Some(porchr_proto::rpc::code::SESSION_DELETING) {
                                self.state.sessions.set_deleting(&id, false);
                            }
                            let label = self.state.sessions.get(&id).map(crate::sessions::label).unwrap_or_else(|| short_id(&id));
                            // 옛 코어는 session.delete를 모른다 ("모르는 메서드")
                            answers.push(crate::deleting::Answer::Refused { label, message: rpc_message(&e) });
                        }
                    }
                }
                let sessions = &self.state.sessions;
                let missed = t!("app.delete_missed");
                if let Some(o) = self.deletes.answered(batch, answers, |id| sessions.get(id).map(|i| (i.deleting, crate::sessions::label(i))), &missed) {
                    self.delete_outcome(o);
                }
            }
            Background::Fetched { id, result } => {
                let (ok, value) = match result {
                    Ok(v) => (true, v),
                    Err(m) => (false, json!(m)),
                };
                return vec![Effect::PluginCallback { id, ok, value: Some(value) }];
            }
            Background::Files { session_id, query, result } => match result {
                Ok(r) => {
                    let items = r.suggestions.into_iter().map(|s| crate::complete::FileItem { path: s.path, label: s.label }).collect();
                    let agent = r.source == porchr_proto::rpc::FileSuggestionSource::Agent;
                    self.state.file_suggestions_received(crate::complete::FileAnswer { session_id, query, items, cwd: r.cwd, agent });
                }
                // 기록만 (알림 창에 뜨지 않는다: 치는 동안 덮지 않게). 옛 코어는 메서드를 모른다: 그 세션에서는 더 묻지 않는다
                Err(e) => {
                    let unsupported = e.downcast_ref::<porchr_client::mux::CallError>().is_some_and(|c| c.0.code == porchr_proto::rpc::code::METHOD_NOT_FOUND);
                    let msg = if unsupported { t!("app.files_unsupported").into_owned() } else { t!("app.files_failed", error = format!("{e:#}")).into_owned() };
                    self.state.log(msg);
                    self.state.file_suggestions_failed(&session_id, &query, unsupported);
                }
            },
            Background::PermissionMode { session_id, result } => {
                let more = self.mode_busy.remove(&session_id).unwrap_or(0);
                // 다른 세션으로 옮긴 뒤 온 답이면 알림에 그 세션 이름을 붙인다
                let here = session_id == self.state.session_id;
                let name: String = self.state.sessions.get(&session_id).map(crate::sessions::label).unwrap_or_else(|| session_id.chars().take(8).collect());
                let ok = match result {
                    Ok(r) => {
                        if !r.skipped.is_empty() {
                            let skipped: Vec<String> = r.skipped.iter().map(|s| format!("{} ({})", crate::view::mode_name(&s.mode), s.error)).collect();
                            self.state.log(t!("app.mode_skipped", modes = skipped.join(", ")));
                        }
                        if here {
                            // 머리줄이 바로 맞게 (session_state도 뒤따라 온다)
                            self.state.transcript.status.permission_mode = Some(r.mode.clone());
                            self.state.notify(t!("app.mode_changed", mode = crate::view::mode_name(&r.mode)));
                        } else {
                            self.state.notify(t!("app.mode_changed_in", mode = crate::view::mode_name(&r.mode), session = name));
                        }
                        true
                    }
                    Err(e) => {
                        let code = e.downcast_ref::<porchr_client::mux::CallError>().map(|c| c.0.code);
                        if code == Some(porchr_proto::rpc::code::METHOD_NOT_FOUND) {
                            self.state.error(t!("app.mode_unsupported"));
                        } else {
                            self.state.error(t!("app.mode_change_failed", error = format!("{e:#}")));
                        }
                        false
                    }
                };
                // 도는 동안 더 누른 만큼 이어 간다 (실패하면 그만)
                if ok && more > 0 {
                    self.next_permission_mode_in(session_id.clone());
                    if let Some(m) = self.mode_busy.get_mut(&session_id) {
                        *m = more - 1;
                    }
                }
            }
        }
        vec![]
    }

    /// 세션을 fork하고 새 세션으로 간다 (`session.fork`). 새 세션은 프로세스 없이 생기고 첫 질문 때 앞 대화를 이어받아 뜬다.
    /// `then_prompt`면 그 글을 새 세션에 보낸다 (이어 가기가 막혀 충돌 창에서 fork를 골랐다: 앞 세션 입력창의 그 글은 비운다)
    async fn fork_session(&mut self, session_id: String, then_prompt: Option<String>) {
        let r = self.client.call_as::<_, porchr_proto::rpc::ForkResult>(method::SESSION_FORK, SessionRef { session_id: session_id.clone() }).await;
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                self.state.error(crate::adopt_api::fork_error_text(rpc_code(&e), &rpc_message(&e), &session_id));
                return;
            }
        };
        // 막혔던 글과 같이 보낼 그림 (앞 세션 입력창이 쥔 것: 옮기면 그 입력창은 맡겨 둔다)
        let images = then_prompt.as_ref().map(|t| self.state.input.images_for(t)).unwrap_or_default();
        if let Err(e) = self.attach(&r.session_id).await {
            // 옮기지 못했으면 막혔던 글은 앞 세션 입력창에 그대로
            self.state.error(t!("app.fork_switch_failed", id = short_id(&r.session_id), error = format!("{e:#}")));
            return;
        }
        // 막혔던 글은 새 세션에 보낸다: 앞 세션 입력창(세션을 바꿀 때 맡겨 둔 글)은 비운다. 그냥 fork면 쓰던 글은 앞 세션에 남는다
        if then_prompt.is_some() {
            if let Some((input, _)) = self.state.other_inputs.get_mut(&session_id) {
                input.clear();
            }
        }
        let hint = self.state.hint(crate::keymap::Action::SessionOther, &t!("app.hint_back"));
        self.state.notify(t!("app.forked", new = short_id(&r.session_id), old = short_id(&r.forked_from), hint = hint));
        if let Some(text) = then_prompt {
            let params = PromptParams { session_id: r.session_id.clone(), text: text.clone(), images: images.iter().map(|i| i.to_prompt()).collect() };
            match self.client.call(method::SESSION_PROMPT, params).await {
                Ok(_) => {}
                // 보내지 못했으면 그 글(과 그림)은 새 세션 입력창에
                Err(e) => {
                    self.state.input.set_text(&text);
                    for i in images {
                        self.state.input.add_image((*i).clone());
                    }
                    self.state.error(t!("app.send_failed", error = format!("{e:#}")));
                }
            }
        }
    }

    /// 키 하나. 답 창이 포커스를 가졌으면 답 창이 먼저 (플러그인 키맵보다 먼저).
    /// 그다음 플러그인이 있으면 플러그인 키맵, 없으면 내장 키맵
    pub fn handle_key(&mut self, key: &ratatui::crossterm::event::KeyEvent) -> Vec<Effect> {
        // 한글 입력 상태의 Ctrl+ㅜ는 Ctrl+n이다 (termkeys.rs). 모든 키 처리 앞에서 바꾼다
        let key = &crate::termkeys::normalize(key);
        // 키를 누르면 블록 단위 대화 창은 다시 고른 블록이 다 보이게 (바퀴·마우스로 줄 단위로 넘긴 것은 거기까지)
        self.state.wheel_free = false;
        self.state.mouse_hold = false;
        self.state.block_pinned = false;
        // 본문 버퍼를 포커스 window(대화 창·canvas)에 맞춘다 (porchr#46)
        self.state.sync_body();
        // 사용자가 누른 키: 답(답 창 플러그인·엔진 동작 permission.allow 등)을 받을 수 있는 때 (ask_api.rs)
        self.state.ask_gate.borrow_mut().user_input(true);
        // 엔진이 지키는 창(처음 실행 창·확인 창)·찾기 줄이 떠 있으면 그것이 모든 키를 먼저 받는다
        let effects = self.handle_key_inner(key);
        self.state.ask_gate.borrow_mut().user_input(false);
        // 글이 바뀌었으면 자동완성 메뉴를 다시 만든다 (complete.rs)
        self.state.completion_refresh();
        effects
    }

    /// 모드·포커스가 바뀌었으면 플러그인의 `porchr.on_ui`에 알린다. main.rs 루프가 그리기 직전에 부른다.
    /// 플러그인 배치 함수도 여기서 (화면 크기 `screen`, 플러그인 API 3)
    pub fn fire_ui(&mut self, screen: ratatui::layout::Rect) -> Vec<Effect> {
        // 자동완성 설명 창을 보일 때가 됐나: 플러그인이 없어도 고리마다 (그때가 지난 채 남으면 깨어날 때가 지난 시각이라 고리가 쉬지 않았다).
        // 플러그인 호스트도 처음에 다시 본다 (같은 결과)
        if let Some(m) = self.state.completion.as_mut() {
            m.settle_docs(std::time::Instant::now());
        }
        match self.plugin.as_mut() {
            Some(p) => p.fire_ui(&mut self.state, screen),
            None => {
                // 턴을 마친 세션은 화면 플러그인에 넘길 것 (on_ui sessions): 받을 플러그인이 없으면 버린다 (쌓이지 않게)
                self.state.sessions.ended.clear();
                self.state.sessions.waits.clear();
                // 플러그인이 하나도 없으면(--no-plugins) 부를 부품 동작은 알리기만 한다 (쌓이지 않게)
                for (name, args, quiet) in std::mem::take(&mut self.state.component_calls) {
                    if !quiet {
                        self.state.component_call_missing(&name, &args);
                    }
                }
                vec![]
            }
        }
    }

    /// 플러그인 작업(`porchr.system`)이 끝난 것을 받는 쪽 (main.rs 고리가 한 번 가져간다. 플러그인이 없으면 None)
    pub fn take_jobs(&mut self) -> Option<tokio::sync::mpsc::UnboundedReceiver<crate::jobs::JobDone>> {
        self.plugin.as_mut()?.take_jobs()
    }

    /// 플러그인 작업이 끝났다
    pub fn on_job(&mut self, done: crate::jobs::JobDone) -> Vec<Effect> {
        match self.plugin.as_mut() {
            Some(p) => p.job_done(done, &mut self.state),
            None => vec![],
        }
    }

    /// 마우스를 받나 (`porchr.opt.mouse`, 기본 true. 플러그인이 없어도 켠다)
    pub fn mouse_wanted(&self) -> bool {
        self.plugin.as_ref().is_none_or(|p| p.mouse)
    }

    /// 마우스 (mouse.rs): 누르기는 누른 창으로 포커스·커서·버튼·`on_click`, 끌기는 누른 창 안에서 고르기, 바퀴는 마우스 밑 창으로 포커스를 옮기고
    /// 넘긴다. 처음 실행 창·확인 창·찾기 줄이 떠 있으면 받지 않는다 (`UiState::overlay_open`)
    pub fn handle_mouse(&mut self, ev: &ratatui::crossterm::event::MouseEvent) -> Vec<Effect> {
        // 사용자가 누른 마우스도 답을 받을 수 있는 때
        self.state.ask_gate.borrow_mut().user_input(true);
        let effects = self.handle_mouse_inner(ev);
        self.state.ask_gate.borrow_mut().user_input(false);
        effects
    }

    fn handle_mouse_inner(&mut self, ev: &ratatui::crossterm::event::MouseEvent) -> Vec<Effect> {
        if !self.mouse_wanted() || self.state.overlay_open() {
            return vec![];
        }
        self.state.sync_body();
        crate::mouse::handle(&mut self.state, self.plugin.as_mut(), ev, std::time::Instant::now())
    }

    /// 붙여 넣은 글을 포커스 창의 글 받는 줄로 (플러그인의 Lua 창, 플러그인 API 3). 글 받는 줄이 없으면 None
    pub fn prompt_paste(&mut self, text: &str) -> Option<Vec<Effect>> {
        self.plugin.as_mut()?.prompt_paste(&mut self.state, text)
    }

    /// 터미널 붙여넣기 글 (bracketed paste, Cmd+V 붙여넣기 이벤트의 글). 처음 실행 창이 열려 있으면 버린다 (뒤의 입력창으로 가지 않게).
    /// 엔진이 지키는 창·찾기 줄 → 엔진의 최소판 답 고르기 → 포커스 창의 글 받는 줄(플러그인 Lua 창) → 입력창 (키 차례와 같다).
    /// `files`는 붙여넣기 이벤트로 읽은 복사한 파일들: 입력창이면 모두 그림 파일일 때 그 그림들을 붙인다
    pub fn paste(&mut self, text: &str, files: Option<&[std::path::PathBuf]>) -> Vec<Effect> {
        if self.state.setup.open || self.state.cmdline_paste(text) || self.state.ask_paste(text) {
            return vec![];
        }
        if let Some(effects) = self.prompt_paste(text) {
            return effects;
        }
        if self.state.focus == crate::keymap::WinName::INPUT {
            match files {
                Some(f) => self.state.paste_files(f, text),
                None => self.state.paste(text),
            }
            // 붙여 넣은 글로는 자동완성 메뉴를 띄우지 않는다
            self.state.completion_quiet();
        }
        vec![]
    }

    /// 키 읽는 스레드가 받은 붙여넣기 이벤트·읽기 답 (pasteevent.rs)
    pub fn on_clip(&mut self, msg: crate::pasteevent::Msg) -> ClipOut {
        use crate::pasteevent::{choose, read_request, Choice, Msg, Pending, Want, Why};
        let mut out = ClipOut { log: vec![msg.log_line()], ..Default::default() };
        let now = std::time::Instant::now();
        match msg {
            Msg::PasteEvent { pw, primary, mimes } => {
                self.state.mouse_hold = false;
                match choose(&mimes, self.state.image_target()) {
                    Choice::Read(want, list) => {
                        let id = self.paste_events.next_id();
                        out.log.push(format!("clip-read id={id} mimes={}", list.join(",")));
                        out.write = self.paste_events.wrap(&read_request(&id, &pw, primary, &list));
                        self.paste_events.pending.push(Pending {
                            id,
                            want,
                            session_id: self.state.session_id.clone(),
                            primary,
                            started: now,
                            activity: now,
                            noticed: None,
                        });
                    }
                    Choice::NoImageTarget => self.state.warn(t!("attach.no_input")),
                    Choice::TiffOnly => {
                        let hint = self.state.hint(crate::keymap::Action::PasteImage, &t!("keymap.paste_image"));
                        self.state.warn(t!("paste_event.tiff_only", hint = hint));
                    }
                    Choice::Nothing => self.state.log(t!("paste_event.nothing", mimes = mimes.join(" "))),
                }
            }
            Msg::Progress { id, bytes } => {
                if let Some(p) = self.paste_events.pending.iter_mut().find(|p| p.id == id) {
                    p.activity = now;
                    // 1초가 넘으면 알리고, 그 뒤로는 5초마다
                    let due = match p.noticed {
                        None => now.duration_since(p.started) >= std::time::Duration::from_secs(1),
                        Some(t) => now.duration_since(t) >= std::time::Duration::from_secs(5),
                    };
                    if due {
                        p.noticed = Some(now);
                        self.state.notify(t!("paste_event.receiving", size = crate::pasteevent::human_size(bytes)));
                    }
                }
            }
            Msg::Data { id, items } => {
                let Some(i) = self.paste_events.pending.iter().position(|p| p.id == id) else { return out };
                let p = self.paste_events.pending.remove(i);
                let get = |m: &str| items.iter().find(|(k, _)| k == m).map(|(_, v)| v.as_slice());
                if p.session_id != self.state.session_id {
                    self.state.log(t!("paste_event.other_session"));
                    return out;
                }
                match p.want {
                    Want::Text => {
                        let text = crate::pasteevent::paste_text(get("text/plain").unwrap_or_default());
                        out.effects = self.paste(&text, None);
                    }
                    Want::Files => {
                        let text = crate::pasteevent::paste_text(get("text/plain").unwrap_or_default());
                        let files = get("text/uri-list").and_then(crate::pasteevent::uri_list_files).unwrap_or_default();
                        out.effects = self.paste(&text, Some(&files));
                    }
                    Want::Image(mime) => match get(mime) {
                        Some(b) if !b.is_empty() => self.state.paste_image_bytes(b.to_vec()),
                        _ => self.state.warn(t!("attach.clip_empty")),
                    },
                }
            }
            Msg::Failed { id, why } => {
                let Some(i) = self.paste_events.pending.iter().position(|p| p.id == id) else { return out };
                let p = self.paste_events.pending.remove(i);
                match why {
                    // 터미널이 클립보드 읽기를 막는다 (Ghostty `clipboard-read = deny`): 글도 읽지 못하니 이 실행 동안 모드를 끈다
                    Why::Status(s) if s == "EPERM" => {
                        out.write = self.paste_events.give_up();
                        self.state.warn(t!("paste_event.denied"));
                    }
                    // Ghostty 1.4.0(macOS)은 선택 영역 붙여넣기를 이벤트에 loc=primary로 알리고 그 읽기에는 ENOSYS로 답한다
                    Why::Status(s) if s == "ENOSYS" && p.primary => self.state.warn(t!("paste_event.selection")),
                    Why::Status(s) => self.state.warn(t!("paste_event.failed", status = s)),
                    Why::TooLarge => {
                        let max = porchr_proto::rpc::PROMPT_IMAGE_MAX_BYTES / (1024 * 1024);
                        match p.want {
                            Want::Image(_) => self.state.warn(t!("attach.too_large", max = max)),
                            _ => self.state.warn(t!("paste_event.too_large", max = max)),
                        }
                    }
                    Why::Bad => self.state.warn(t!("paste_event.bad")),
                    Why::Stalled => self.state.warn(t!("paste_event.stalled")),
                }
            }
        }
        out
    }

    /// 0.5초마다: 모드 다시 켜기, 답이 오지 않는 읽기 버리기. 터미널에 쓸 것을 돌려준다
    pub fn clip_tick(&mut self, now: std::time::Instant) -> String {
        let before = self.paste_events.pending.len();
        self.paste_events.pending.retain(|p| now.duration_since(p.activity) < crate::pasteevent::READ_TIMEOUT);
        if self.paste_events.pending.len() < before {
            self.state.warn(t!("paste_event.timeout", secs = crate::pasteevent::READ_TIMEOUT.as_secs()));
        }
        self.paste_events.tick(now)
    }

    fn handle_key_inner(&mut self, key: &ratatui::crossterm::event::KeyEvent) -> Vec<Effect> {
        if let Some(effects) = self.state.overlay_key(key) {
            if let Some(p) = self.plugin.as_mut() {
                p.after_overlay(&mut self.state);
            }
            return effects;
        }
        // 화면 플러그인의 처음 실행 창이 맡아 보이면 키는 모두 그 창으로 (켤 때 다른 것보다 먼저 뜬다)
        if self.state.setup_by_plugin() {
            if let Some(p) = self.plugin.as_mut() {
                return p.setup_key(key, &mut self.state);
            }
        }
        // 화면 플러그인의 확인 창이 맡아 보이면 키는 모두 그 창으로 (옛 엔진 확인 창처럼 확인 창이 먼저)
        if self.state.confirm_by_plugin() {
            if let Some(p) = self.plugin.as_mut() {
                return p.confirm_key(key, &mut self.state);
            }
        }
        if let Some(effects) = self.state.ask_key(key) {
            return effects;
        }
        match self.plugin.as_mut() {
            Some(p) => p.on_key(key, &mut self.state),
            None => self.state.handle_key(key).into_iter().collect(),
        }
    }

    /// 다음에 깨어나야 할 때 (which-key 창, 본문에서 복사한 곳 칠하기가 끝날 때, 화면 플러그인 창의 도는 글(anim)의 다음 칸)
    pub fn deadline(&self) -> Option<std::time::Instant> {
        let plugin = self.plugin.as_ref().and_then(|p| p.deadline(&self.state));
        // 턴 중에는 경과 초가 바뀔 때 (진행 줄을 그리는 플러그인이 on_ui("status")로 받는다)
        let second = self.plugin.as_ref().and_then(|_| crate::status_api::next_second(&self.state));
        let plugin = [plugin, second].into_iter().flatten().min();
        let docs = self.state.completion.as_ref().and_then(|m| m.docs_deadline());
        let drag = self.state.mouse.deadline();
        [plugin, self.state.body.flash_deadline(), self.state.input_flash_deadline(), docs, self.state.file_ask_deadline(), self.state.anim_due, drag].into_iter().flatten().min()
    }

    /// 깨어났을 때 할 일 (플러그인 타이머, @ 경로 후보를 물을 때)
    pub fn on_deadline(&mut self) -> Vec<Effect> {
        self.state.body.clear_expired_flash();
        self.state.clear_expired_input_flash();
        let mut effects: Vec<Effect> = vec![];
        if let Some(p) = self.plugin.as_mut() {
            p.on_deadline(&mut self.state);
            // 플러그인 타이머 (porchr.timer)
            effects.extend(p.fire_timers(&mut self.state));
        }
        let now = std::time::Instant::now();
        // 끌어 고르는 중 창 밖에 멈춘 마우스: 그쪽으로 넘기며 고르기를 늘린다
        crate::mouse::autoscroll(&mut self.state, self.plugin.as_mut(), now);
        // 한 번 누른 링크 칸: 두 번 누르기 시간이 지났으면 연다
        effects.extend(crate::mouse::open_link(&mut self.state, now));
        effects.extend(self.state.take_file_ask(now).map(Effect::FileSuggestions));
        effects
    }

    /// 그리기 전에: 세션 찾기에서 고른 곳으로 간다
    pub fn prepare_draw(&mut self) {
        self.state.sync_body();
        // 세션 찾기에서 고른 곳의 이벤트가 왔으면 간다
        self.state.try_pending_hit();
    }

    /// `core.hello`로 프로토콜 버전을 맞춰 본다. 맞지 않으면 경고를 돌려주고, UI는 그대로 돈다.
    /// 깐 porchr(`porchr --version`)와 도는 코어의 버전도 견준다
    pub async fn hello(client: &MuxClient) -> Hello {
        match client.hello(CLIENT_NAME, env!("CARGO_PKG_VERSION")).await {
            Ok(h) => {
                let installed = porchr_client::installed_porchr_version().await;
                let gap = installed.and_then(|v| porchr_client::VersionGap::of(&h.core_version, &v));
                let compat = Compat::of(&h);
                let Some(message) = compat.message() else { return Hello { compat: None, gap } };
                let tag = match compat {
                    Compat::CoreNewer { core, client } | Compat::CoreOlder { core, client } => {
                        t!("app.compat_tag", core = core, client = client).into_owned()
                    }
                    Compat::Ok => unreachable!("맞으면 message가 None이다"),
                };
                Hello { compat: Some(CompatWarning { tag, message: t!("app.compat_message", message = message, version = h.core_version).into_owned() }), gap }
            }
            Err(e) => Hello {
                compat: Some(CompatWarning {
                    tag: t!("app.compat_unknown_tag").into_owned(),
                    message: t!("app.compat_unknown", error = format!("{e:#}")).into_owned(),
                }),
                gap: None,
            },
        }
    }

    /// 입력창을 켜 두나 (`--input`, `[ui] input`). 숨기면 대화 창에서 시작한다
    pub fn set_input_shown(&mut self, shown: bool) {
        // 플러그인이 읽힐 때 숨겨 포커스가 대화 창으로 갔는데 `--input show`·`[ui] input = "show"`가 이기면 입력창으로 되돌린다
        let was_hidden = !self.state.input_shown;
        self.state.input_shown = shown;
        if !shown && self.state.focus == crate::keymap::WinName::INPUT {
            self.state.set_focus(crate::keymap::WinName::TRANSCRIPT);
        } else if shown && was_hidden && self.state.focus == crate::keymap::WinName::TRANSCRIPT {
            self.state.set_focus(crate::keymap::WinName::INPUT);
        }
    }

    /// 버전 확인 결과를 상태에 넣고, 맞지 않거나 다르면 알린다 (프로토콜 경고가 마지막에 남게)
    pub fn set_compat(&mut self, hello: Hello) {
        if let Some(g) = &hello.gap {
            self.state.warn(g.message());
        }
        if let Some(c) = &hello.compat {
            self.state.warn(c.message.clone());
        }
        self.state.compat = hello.compat;
        self.state.core_gap = hello.gap;
    }

    /// 세션 이벤트를 처음부터 받는다 (UI를 다시 켜면 그동안의 내용이 다 보인다)
    pub async fn subscribe(client: &MuxClient, session: &str) -> Result<SubscribeResult> {
        client.call_as(method::EVENTS_SUBSCRIBE, SubscribeParams { session_id: session.into(), after_seq: Some(0) }).await
    }

    pub async fn session_list(client: &MuxClient) -> Result<Vec<SessionInfo>> {
        client.call_as(method::SESSION_LIST, json!({})).await
    }

    pub async fn session_info(client: &MuxClient, session_id: &str) -> Result<SessionInfo> {
        let list = Self::session_list(client).await?;
        list.into_iter().find(|i| i.session_id == session_id).ok_or_else(|| anyhow::anyhow!(t!("app.no_session", id = session_id)))
    }

    /// `parent`가 있으면 그 main의 sub로. sub의 권한 모드는 코어가 부모 것으로 정한다 (모드를 주면 부모와 같아야 한다)
    pub async fn create_in(client: &MuxClient, params: CreateParams) -> Result<String> {
        let r: CreateResult = client.call_as(method::SESSION_CREATE, params).await?;
        Ok(r.session_id)
    }

    /// 다시 붙어서 마지막으로 받은 seq 다음부터 이어받는다.
    /// autostart가 false면 코어가 다시 뜰 때까지 기다리기만 한다 (사용자가 일부러 끈 코어를 UI가 되살리지 않게)
    pub async fn reconnect(&mut self, autostart: bool) -> Result<Notes> {
        let (client, rx) = MuxClient::connect(&self.paths, autostart).await?;
        // 다시 뜬 코어는 다른 버전일 수 있다
        let compat = Self::hello(&client).await;
        let after = self.state.transcript.last_seq;
        // welcome 상태면 받을 세션이 없다
        self.subscribed.clear();
        // 끊긴 동안 바뀐 세션 목록. 지금 세션이 그사이 지워졌으면 구독하지 않고 붙은 뒤 떠난다 (구독이 늘 실패해 다시 붙지 못하지 않게)
        let list = Self::session_list(&client).await.ok();
        let gone = !self.state.welcome() && list.as_ref().is_some_and(|l| !l.iter().any(|i| i.session_id == self.state.session_id));
        // 받은 것이 없는 세션(끊긴 동안 포커스로 바꿔 끼웠거나 그린 세션, porchr#52)은 처음부터 받는 것이라 지난 이벤트로 친다: 지난
        // `/clear`·흐름 넘기기를 따라가거나 지난 턴 끝을 알리지 않게
        if !self.state.welcome() && !gone {
            let sub: SubscribeResult = client
                .call_as(method::EVENTS_SUBSCRIBE, SubscribeParams { session_id: self.state.session_id.clone(), after_seq: Some(after) })
                .await?;
            self.state.note_subscribed((after == 0).then_some(sub.last_seq));
            self.subscribed.insert(self.state.session_id.clone());
        }
        // 다른 window가 보이는 세션도 마지막으로 받은 것 다음부터 (porchr#52). 받지 못하면 그 상태를 버려 `sync_visible`이 처음부터 다시 받는다
        let held: Vec<(String, u64)> = self.state.held.iter().map(|(id, h)| (id.clone(), h.transcript.last_seq)).collect();
        for (id, after) in held {
            let r = client.call_as::<_, SubscribeResult>(method::EVENTS_SUBSCRIBE, SubscribeParams { session_id: id.clone(), after_seq: Some(after) }).await;
            match r {
                Ok(sub) => {
                    if let Some(h) = self.state.held.get_mut(&id) {
                        h.note_subscribed((after == 0).then_some(sub.last_seq));
                    }
                    self.subscribed.insert(id);
                }
                Err(_) => {
                    self.state.held.remove(&id);
                }
            }
        }
        // 끊긴 동안 바뀐 세션 목록을 들인다 ([`Self::apply_list`]: 새로 생긴 답 대기는 알린다, 다 지워진 세션)
        let leave = list.is_some_and(|l| self.apply_list(l));
        self.client = client;
        self.state.connected = true;
        // 끊기기 전 코어의 답으로 띄운 닫기 확인 창은 닫는다 (다른 코어일 수 있다: 다시 닫으면 다시 묻는다)
        self.state.drop_quit_confirm();
        self.state.notify(t!("app.reconnected"));
        self.set_compat(compat);
        // 끊긴 동안 바뀐 흐름
        self.load_flows().await;
        self.load_folder_order().await;
        self.load_usage().await;
        self.load_agents().await;
        self.load_pinned().await;
        if leave {
            self.leave_removed_notice().await;
        }
        Ok(rx)
    }

    /// 흐름 목록을 읽는다 (붙을 때, 다시 붙을 때). 그 뒤로는 `flows.changed`·`flows.removed`로 고친다. 옛 코어는 `flow.list`를 모른다
    pub async fn load_flows(&mut self) {
        match self.client.call_as::<_, FlowListResult>(method::FLOW_LIST, json!({})).await {
            Ok(r) => {
                self.state.sessions.set_flows(r.flows);
            }
            Err(e) => self.state.log(t!("app.flow_list_failed", error = format!("{e:#}"))),
        }
    }

    /// 처음 실행 창에서 고른 조작 플러그인 (코어 `setup.get`의 `keymap`). 옛 코어·읽지 못하면 None (플러그인 찾기는 기본으로)
    pub async fn setup_keymap_answer(client: &MuxClient) -> Option<String> {
        Self::read_keymap_answer(client).await.ok().flatten()
    }

    async fn read_keymap_answer(client: &MuxClient) -> Result<Option<String>> {
        let r = client.call_as::<_, porchr_proto::SetupResult>(method::SETUP_GET, json!({})).await?;
        Ok(r.keymap.filter(|k| porchr_proto::valid_keymap_name(k)))
    }

    /// 처음 실행 창. `auto`: 켤 때 부른다. 답도 설정 파일 값도 없는 에이전트가 있을 때만 띄운다.
    /// 아니면(동작 `setup.permission`) 첫 에이전트로 늘 연다. `by_user`: 사용자가 누른 키·마우스로 부른 동작 (setup_api.rs)
    /// 켤 때(`auto`)가 처음 실행이면(권한 모드를 정할 에이전트가 있다) 조작 고르기 쪽이 먼저다 (조작 답이 없고, 적은 조작
    /// 플러그인이 없고, 고를 것이 둘 이상일 때)
    pub async fn load_setup(&mut self, auto: bool, by_user: bool) {
        match self.client.call_as::<_, porchr_proto::SetupResult>(method::SETUP_GET, json!({})).await {
            Ok(r) => {
                if auto && r.keymap.is_none() && self.asks_at_start(&r).is_some() {
                    if let Some(page) = self.keymap_page(None, true).filter(|p| p.choices.len() >= 2 && p.forced.is_none()) {
                        self.state.setup_show_keymap(page, auto, by_user);
                        return;
                    }
                }
                self.show_permission_page(r, auto, by_user);
            }
            Err(e) => self.state.error(t!("app.setup_open_failed", error = format!("{e:#}"))),
        }
    }

    /// 켤 때 권한 모드를 물을 에이전트: 답도 설정 파일 값도 없는 기본 에이전트. 다른 에이전트의 것은 그 에이전트의 세션을 처음 열 때 묻는다
    fn asks_at_start<'a>(&self, r: &'a porchr_proto::SetupResult) -> Option<&'a porchr_proto::AgentSetup> {
        r.agent(self.state.agents.default_agent()).filter(|a| a.needs_choice)
    }

    /// 세션을 열었다 (다른 곳에서 만든 것도, 켤 때 준 것도): 기본 에이전트가 아닌 에이전트이고, 지금 띄우면 권한 모드 없이 그 CLI 자기 설정대로
    /// 뜰 세션이면 묻는다. 기본 에이전트의 것은 켤 때 묻는다
    pub async fn ask_undecided(&mut self) {
        let Some(i) = self.state.sessions.get(&self.state.session_id) else { return };
        let undecided = !i.started && i.permission_mode.is_none() && i.launch_permission_mode.is_none();
        let agent = i.agent.clone();
        if undecided && agent != self.state.agents.default_agent() && !self.state.agents.asked_mode.contains(&agent) {
            self.ask_new_agent(&agent).await;
        }
    }

    /// 그 에이전트의 권한 모드를 아직 고르지 않았으면 묻는다 (첫 글을 보낼 때 정해진다). 이미 창이 떠 있으면 그대로
    async fn ask_new_agent(&mut self, agent: &str) {
        if self.state.setup.open {
            return;
        }
        self.state.agents.asked_mode.insert(agent.to_string());
        match self.client.call_as::<_, porchr_proto::SetupResult>(method::SETUP_GET, json!({})).await {
            Ok(r) => {
                if let Some(a) = r.agent(agent).filter(|a| a.needs_choice) {
                    self.state.setup_show(a.clone(), true, true);
                }
            }
            Err(e) => self.state.error(t!("app.setup_open_failed", error = format!("{e:#}"))),
        }
    }

    fn show_permission_page(&mut self, r: porchr_proto::SetupResult, auto: bool, by_user: bool) {
        let pick = if auto {
            self.asks_at_start(&r).cloned()
        } else {
            let current = self.state.login_agent();
            r.agent(&current).or(r.agents.first()).cloned()
        };
        if let Some(a) = pick {
            self.state.setup_show(a, auto, by_user);
        }
    }

    /// 처음 실행 창의 권한 모드 쪽 (조작 고르기 쪽 뒤, 켤 때의 처음 실행): 권한 모드를 정할 에이전트가 있을 때만. 보인 뒤 0.3초 막는다
    /// (`UiState::setup_show_chained`)
    async fn load_setup_permission(&mut self) {
        match self.client.call_as::<_, porchr_proto::SetupResult>(method::SETUP_GET, json!({})).await {
            Ok(r) => {
                if let Some(a) = self.asks_at_start(&r).cloned() {
                    self.state.setup_show_chained(a);
                }
            }
            Err(e) => self.state.error(t!("app.setup_open_failed", error = format!("{e:#}"))),
        }
    }

    /// 조작 고르기 쪽: 깔린 조작 플러그인과 지금 답·읽은 것·적은 것이 이기나. `--no-plugins`·`--no-keymap`이면 없다
    fn keymap_page(&self, answer: Option<String>, then_permission: bool) -> Option<crate::setup::KeymapPage> {
        use crate::discover::KeymapFrom;
        if self.plugin_args.no_plugins || self.plugin_args.no_keymap {
            return None;
        }
        let choices = crate::discover::keymap_choices(&self.plugin_args.request(), porchr_client::lang::current().code());
        let forced = matches!(self.keymap_from, KeymapFrom::Cli | KeymapFrom::Config).then_some(self.keymap_from);
        Some(crate::setup::KeymapPage { choices, answer: answer.or_else(|| self.keymap_answer.clone()), loaded: self.keymap_loaded.clone(), forced, then_permission })
    }

    /// 동작 `setup.keymap`: 조작 고르기 쪽을 연다 (권한 모드 쪽으로 잇지 않는다)
    async fn open_keymap_page(&mut self, by_user: bool) {
        let answer = self.keymap_answer().await;
        match self.keymap_page(answer, false) {
            Some(p) if !p.choices.is_empty() => self.state.setup_show_keymap(p, false, by_user),
            Some(_) => self.state.warn(t!("app.keymap_none_installed")),
            None => self.state.warn(t!("app.keymap_choice_off")),
        }
    }

    /// 에이전트의 화면 청에 답한다. 뒤에서 보낸다 (고리를 막지 않는다): 받지 못하면 코어는 시간 제한까지만 기다린다
    pub fn respond_ui(&self, p: porchr_proto::UiRespondParams) {
        let client = self.client.clone();
        tokio::spawn(async move {
            let _ = client.call(method::UI_RESPOND, p).await;
        });
    }

    /// 코어 알림. 플러그인의 이벤트 함수가 동작을 부르면 그 일을 돌려준다.
    /// 이벤트는 RawEvent로 받는다: 모르는 종류(더 새 코어)도 seq는 기억하고 플러그인에는 넘긴다
    pub fn on_notification(&mut self, n: Notification) -> Vec<Effect> {
        // 에이전트가 캔버스를 썼다: 모든 연결에 온다 (그 세션을 보는 탭이면 `porchr.opt.canvas_open`대로). 그 도구 블록 이벤트보다 먼저
        // 닿을 수 있다 (알림과 세션 이벤트는 다른 길): 블록이 화면에 있다고 기대하지 않는다
        if n.method == notify::CANVAS_WRITTEN {
            if let Ok(c) = serde_json::from_value::<porchr_proto::rpc::CanvasWritten>(n.params) {
                return self.state.canvas_written(&c).into_iter().collect();
            }
            return vec![];
        }
        // 에이전트가 화면에 청했다 (porchr-ui 연결에만 온다): 따르지 않을 때도 답한다 (코어가 모든 porchr-ui의 답을 기다린다)
        if n.method == notify::UI_REQUESTED {
            let request_id = n.params.get("requestId").and_then(serde_json::Value::as_str).map(String::from);
            let answer = match serde_json::from_value::<porchr_proto::UiRequested>(n.params) {
                Ok(r) => self.state.ui_requested(&r),
                // 모양을 모르는 청 (더 새 코어)
                Err(_) => porchr_proto::UiAnswer::new(porchr_proto::UiAnswerStatus::Unsupported),
            };
            return request_id.map(|request_id| Effect::RespondUi(porchr_proto::UiRespondParams { request_id, answer })).into_iter().collect();
        }
        if n.method == notify::SETUP_CHANGED {
            // 다른 곳(다른 UI, porchr setup)에서 답했다. 켤 때 뜬 창이면 닫는다
            if let Ok(r) = serde_json::from_value::<porchr_proto::SetupResult>(n.params) {
                self.setup_changed(r);
            }
            return vec![];
        }
        // 코어가 이 연결의 목록 알림을 버렸다: 목록을 통째로 다시 읽는다 (한 번에 여럿 와도 한 번)
        if n.method == notify::CHANGES_MISSED {
            if std::mem::replace(&mut self.lists_stale, true) {
                return vec![];
            }
            return vec![Effect::ReloadLists];
        }
        // 흐름: 모든 연결에 온다 (흐름 보기 창은 화면 플러그인이 on_ui("flows")로 다시 그린다)
        if n.method == notify::FLOWS_CHANGED {
            if let Ok(f) = serde_json::from_value::<porchr_proto::FlowInfo>(n.params) {
                self.state.sessions.update_flow(f);
            }
            return vec![];
        }
        // 에이전트 CLI 상태: 모든 연결에 온다 (코어가 뜰 때 한 확인이 끝났다, 세션의 CLI가 로그인 안 됨을 알렸다, 띄우지 못했다)
        if n.method == notify::AGENTS_CHANGED {
            if let Ok(s) = serde_json::from_value::<porchr_proto::rpc::AgentStatus>(n.params) {
                let current = self.state.login_agent();
                if let Some((s, p)) = self.state.agents.update(s, &current) {
                    self.warn_agent(&s, p);
                }
            }
            return vec![];
        }
        // 설정 파일 [[pinned]]가 바뀌었다: 모든 연결에 온다 (설정 파일을 읽지 못하게 되면 빈 목록)
        if n.method == notify::PINNED_CHANGED {
            if let Ok(r) = serde_json::from_value::<porchr_proto::rpc::PinnedResult>(n.params) {
                self.state.pinned = r.pinned;
            }
            return vec![];
        }
        // 구독 사용량: 모든 연결에 온다 (어느 세션이 알렸든)
        if n.method == notify::USAGE_CHANGED {
            if let Ok(u) = serde_json::from_value::<porchr_proto::rpc::AgentUsage>(n.params) {
                self.state.usage.update(u);
            }
            return vec![];
        }
        // 도는 턴의 응답 길이 (porchr#8, 진행 줄의 토큰 수): 구독한 세션 것만 온다. 기록에 남지 않는 알림이다
        if n.method == notify::TURN_PROGRESS {
            if let Ok(p) = serde_json::from_value::<porchr_proto::rpc::TurnProgress>(n.params) {
                if p.session_id == self.state.session_id {
                    self.state.transcript.status.set_turn_chars(p.turn_chars);
                } else if let Some(h) = self.state.held.get_mut(&p.session_id) {
                    // 다른 window가 보이는 세션 (porchr#52)
                    h.transcript.status.set_turn_chars(p.turn_chars);
                }
            }
            return vec![];
        }
        if n.method == notify::FOLDERS_CHANGED {
            if let Ok(o) = serde_json::from_value::<porchr_proto::rpc::FolderOrder>(n.params) {
                self.state.sessions.folder_order = o.folders;
            }
            return vec![];
        }
        if n.method == notify::FLOWS_REMOVED {
            if let Ok(r) = serde_json::from_value::<FlowRemoved>(n.params) {
                self.state.sessions.remove_flow(&r.flow_id);
            }
            return vec![];
        }
        if n.method == notify::SESSIONS_REMOVED {
            let Ok(r) = serde_json::from_value::<SessionRemoved>(n.params) else { return vec![] };
            self.state.remove_session(&r.session_id);
            if let Some(o) = self.deletes.removed(&r.session_id, r.trash_path.as_deref()) {
                self.delete_outcome(o);
            }
            if r.session_id == self.state.session_id {
                // 다른 곳(다른 UI, porchr rm)에서 지웠다. 이 UI가 지웠으면 지우기를 시작할 때 이미 다른 세션으로 옮겼다
                return vec![Effect::LeaveRemoved];
            }
            return vec![];
        }
        if n.method == notify::SESSIONS_DELETE_FAILED {
            let Ok(f) = serde_json::from_value::<porchr_proto::rpc::SessionDeleteFailed>(n.params) else { return vec![] };
            // 코어는 지우는 중 표시를 먼저 풀었다 (sessions.changed). 이 UI가 지우던 것이면 묶음 알림에, 아니면 따로
            let label = self.state.sessions.get(&f.session_id).map(crate::sessions::label).unwrap_or_else(|| short_id(&f.session_id));
            match self.deletes.failed(&f.session_id, &label, &f.message) {
                Ok(Some(o)) => self.delete_outcome(o),
                Ok(None) => {}
                Err(()) => self.state.error(t!("app.delete_failed", errors = format!("{label}: {}", f.message))),
            }
            return vec![];
        }
        if n.method == notify::SESSIONS_CHANGED {
            if let Ok(info) = serde_json::from_value::<SessionInfo>(n.params) {
                let new = self.state.sessions.get(&info.session_id).is_none().then(|| (info.session_id.clone(), info.parent_session_id.clone()));
                // 새로 생긴 답 대기(권한 요청·질문)는 sessions.waits에, 턴을 마친 세션은 sessions.ended에 적혀 화면 플러그인이 받는다
                // (언제·어떤 글로 알릴지는 플러그인: 화면 묶음 porchr-code의 notify)
                self.state.sessions.update(info);
                // 처음 보는 세션을 목록에 넣었으면 (지운 세션의 늦은 옛 값은 넣지 않는다)
                if let Some((id, parent)) = new.filter(|(id, _)| self.state.sessions.get(id).is_some()) {
                    self.add_new_sub(&id, parent.as_deref());
                }
            }
            return vec![];
        }
        if n.method != notify::EVENT {
            return vec![];
        }
        let Ok(ev) = serde_json::from_value::<RawEvent>(n.params) else { return vec![] };
        if ev.session_id != self.state.session_id {
            // 다른 window가 보이는 세션 (porchr#52): 그 세션의 상태에 넣는다 (포커스가 없는 window도 실시간). `porchr.on`은 `{ shown = true }`로
            // 등록한 함수에만 (그 밖의 함수는 전처럼 지금 세션 것만)
            if !self.state.apply_held(&ev) {
                return vec![];
            }
            let replay = self.state.held.get(&ev.session_id).map_or(u64::MAX, |h| h.replay_seq);
            let mut effects = match self.plugin.as_mut() {
                Some(p) => p.on_held_event(&ev, &mut self.state),
                None => vec![],
            };
            effects.extend(follow_effects(&ev, replay));
            return effects;
        }
        if !self.state.apply_live(&ev) {
            return vec![];
        }
        // 보던 세션에서 `/clear`로 새 세션이 열렸다: 그리로 옮겨 간다. 지난 이벤트를 다시 받는 동안은 옮기지 않는다
        // (그 세션을 나중에 열면 끝의 이어짐 줄에서 Enter로 간다)
        let follow = follow_effects(&ev, self.state.replay_seq);
        // 턴 끝 데스크톱 알림은 화면 플러그인이 낸다 (porchr-code notify가 이 이벤트를 받아 porchr.desktop_notify)
        let mut effects = match self.plugin.as_mut() {
            Some(p) => p.on_event(&ev, &mut self.state),
            None => vec![],
        };
        effects.extend(follow);
        effects
    }

    /// 코어에 보낼 일을 한다
    pub async fn run_effect(&mut self, e: Effect) -> Flow {
        match e {
            Effect::Quit => return self.start_quit(false),
            Effect::QuitStop => return self.start_quit(true),
            Effect::QuitNow => return Flow::Quit,
            Effect::Reconnect => return Flow::Reconnect,
            Effect::ReloadPlugins => return Flow::Reload,
            Effect::OpenEditor => return Flow::Editor,
            Effect::AgentLogin { agent } => return Flow::Login { agent },
            Effect::EditFile { path, then } => return Flow::EditFile { path, then: then.map(|b| *b) },
            Effect::TmuxPane(dir) => {
                let pane = crate::tmuxpane::nav_pane(&self.pane_mark, &mut self.tmux_own_pane, crate::tmuxpane::PaneMark::env_pane(), &crate::tmuxpane::RealTmux);
                if let Some(pane) = pane {
                    tmux_select_pane(&pane, dir);
                }
                return Flow::Continue;
            }
            Effect::DesktopNotify { title, body } => {
                // 지난 알림에도 기록 수준으로 한 줄 (알림 창에는 띄우지 않는다): 데스크톱 알림을 놓쳤어도, 내보내지 않는 설정(`[ui] notify =
                // "off"`)이어도 porchr 안에서 다시 본다
                self.state.log(format!("{title}: {body}"));
                if let Some(seq) = self.notifier.sequence_for(&title, &body) {
                    let mut out = std::io::stdout();
                    let _ = out.write_all(seq.as_bytes());
                    let _ = out.flush();
                }
                return Flow::Continue;
            }
            Effect::Copy(text) => {
                crate::clipboard::copy(&text);
                return Flow::Continue;
            }
            // 클립보드 그림 (`input.paste_image`): 명령(osascript 등)이 도는 동안 화면을 막지 않게 뒤에서 읽는다
            Effect::ReadClipboardImage => {
                let session_id = self.state.session_id.clone();
                let tx = self.bg_tx.clone();
                tokio::task::spawn_blocking(move || {
                    let _ = tx.send(Background::ClipImage { session_id, result: crate::attach::read_clipboard() });
                });
                return Flow::Continue;
            }
            Effect::Open(target) => {
                let prog = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
                let r = std::process::Command::new(prog).arg(&target).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
                match r {
                    // 브라우저·앱이 열리는 것이 보이니 기록만
                    Ok(_) => self.state.log(t!("app.opened", target = target)),
                    Err(e) => self.state.error(t!("app.open_failed", program = prog, error = e)),
                }
                return Flow::Continue;
            }
            // 플러그인 콜백: 그 함수가 쌓은 일은 다음 고리에서 한다 (일을 하는 중이라)
            Effect::PluginCallback { id, ok, value } => {
                if let Some(p) = self.plugin.as_mut() {
                    let more = p.callback(id, ok, value, &mut self.state);
                    if !more.is_empty() {
                        let _ = self.bg_tx.send(Background::Effects(more));
                    }
                }
                return Flow::Continue;
            }
            // 플러그인이 코어에 묻는 읽기 (porchr.fetch): 답이나 오류를 콜백으로
            // 에이전트 세션 목록은 뒤에서 (그 CLI 기록을 읽는 데 걸린다: 루프를 막지 않게, adopt_api.rs)
            Effect::Fetch { name, args, id } if name == "agent_sessions" && self.state.connected => {
                match crate::adopt_api::list_params(&args, &self.state) {
                    Ok(params) => {
                        let client = self.client.clone();
                        self.background(async move {
                            let result = match client.call_as::<_, porchr_proto::rpc::AgentSessionListResult>(method::AGENT_SESSION_LIST, params).await {
                                Ok(r) => Ok(crate::adopt_api::list_json(&r)),
                                // 옛 코어: 목록 없이 그 까닭만 (친 id로도 이어받을 수 없다: 창이 Enter에 그 글만 알린다)
                                Err(e) if rpc_code(&e) == Some(porchr_proto::rpc::code::METHOD_NOT_FOUND) => Ok(json!({ "sessions": [], "unsupported": t!("app.adopt_unsupported") })),
                                // 그 에이전트의 대화는 이어받지 못한다: 코어의 글 그대로
                                Err(e) if rpc_code(&e) == Some(porchr_proto::rpc::code::AGENT_UNSUPPORTED) => Ok(json!({ "sessions": [], "unsupported": rpc_message(&e) })),
                                Err(e) => Err(t!("app.agent_sessions_failed", error = rpc_message(&e)).into_owned()),
                            };
                            Background::Fetched { id, result }
                        });
                    }
                    Err(m) => {
                        if let Some(p) = self.plugin.as_mut() {
                            let more = p.callback(id, false, Some(json!(m)), &mut self.state);
                            if !more.is_empty() {
                                let _ = self.bg_tx.send(Background::Effects(more));
                            }
                        }
                    }
                }
                return Flow::Continue;
            }
            // 휴지통 목록도 뒤에서 (코어가 지운 세션마다 폴더 크기를 잰다)
            Effect::Fetch { name, id, .. } if name == "trash" && self.state.connected => {
                let client = self.client.clone();
                self.background(async move { Background::TrashList { id, result: crate::trash_api::list(&client).await } });
                return Flow::Continue;
            }
            // 에이전트 로그인 다시 보기 (모델 창을 열었는데 로그인 안 됨): 뒤에서 (코어가 그 CLI에 묻는다). 바뀐 상태는 `agents.changed`로도 온다
            Effect::Fetch { name, args, id } if name == "agent_check" && self.state.connected => {
                let agent = args.get("agent").and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| self.state.login_agent());
                let client = self.client.clone();
                self.background(async move {
                    let result = match client.call_as::<_, porchr_proto::rpc::AgentStatus>(method::AGENTS_CHECK, porchr_proto::rpc::AgentCheckParams { agent }).await {
                        Ok(s) => Ok(crate::agents::status_json(&s)),
                        Err(e) if rpc_code(&e) == Some(porchr_proto::rpc::code::METHOD_NOT_FOUND) => Err(t!("app.agent_check_unsupported").into_owned()),
                        Err(e) => Err(t!("app.agent_check_failed", error = rpc_message(&e)).into_owned()),
                    };
                    Background::Fetched { id, result }
                });
                return Flow::Continue;
            }
            Effect::Fetch { name, args, id } => {
                let answer = if !self.state.connected {
                    Err(t!("app.fetch_disconnected").into_owned())
                } else {
                    match name.as_str() {
                        // porchr.sessions()와 같은 모양
                        "sessions" => Self::session_list(&self.client).await.map_err(|e| format!("{e:#}")).map(|l| serde_json::Value::Array(l.iter().map(|i| crate::plugin::session_json(i, &self.state)).collect())),
                        // 보낸 글 찾기 창 (porchr#26, prompt_history.rs): 기준 세션은 지금 세션 (welcome 상태면 없다)
                        "prompt_history" if self.state.welcome() => Err(t!("canvas.no_session").into_owned()),
                        "prompt_history" => match crate::prompt_history::params(&args, &self.state.session_id) {
                            Ok(p) => match self.client.call_as::<_, porchr_proto::rpc::PromptHistoryResult>(method::PROMPT_HISTORY_LIST, p).await {
                                Ok(r) => Ok(crate::prompt_history::result_json(&r)),
                                Err(e) if rpc_code(&e) == Some(porchr_proto::rpc::code::METHOD_NOT_FOUND) => Err(t!("app.prompt_history_unsupported").into_owned()),
                                Err(e) => Err(t!("app.prompt_history_failed", error = rpc_message(&e)).into_owned()),
                            },
                            Err(e) => Err(e),
                        },
                        // 세션 찾기 (search_api.rs): 코어 색인. 묻지 못하면 창에 그대로 보일 까닭 글
                        "search" => match crate::search_api::params(&args) {
                            Ok(p) => self
                                .client
                                .call_as::<_, SearchResult>(method::SEARCH_QUERY, p)
                                .await
                                .map_err(|e| t!("app.search_failed", error = format!("{e:#}")).into_owned())
                                .map(|r| crate::search_api::result_json(&r)),
                            Err(e) => Err(e),
                        },
                        other => Err(other.to_string()),
                    }
                };
                let (ok, value) = match answer {
                    Ok(v) => (true, v),
                    Err(m) => (false, json!(m)),
                };
                if let Some(p) = self.plugin.as_mut() {
                    let more = p.callback(id, ok, Some(value), &mut self.state);
                    if !more.is_empty() {
                        let _ = self.bg_tx.send(Background::Effects(more));
                    }
                }
                return Flow::Continue;
            }
            // 세션을 떠나 welcome으로 (목록의 마지막 세션을 뺐다·마지막 window를 닫았다): 탭은 이미 바뀌었고 코어는 구독 끊기만이라 끊겨 있어도 한다
            Effect::AttachSession { id, focus } if id.is_empty() => {
                if let Err(e) = self.leave_to_welcome(Attach::Keep(focus)).await {
                    self.state.error(t!("app.switch_failed", error = format!("{e:#}")));
                }
                return Flow::Continue;
            }
            // 되살리기는 남긴 것이 없는지·읽지 못했는지부터 알린다 (끊겼는지는 그 안에서)
            Effect::RestoreSnapshot => {
                self.restore_snapshot().await;
                return Flow::Continue;
            }
            _ if !self.state.connected => {
                let hint = self.state.hint(crate::keymap::Action::Reconnect, &t!("app.hint_reconnect"));
                let m = t!("app.disconnected", hint = hint).into_owned();
                self.state.warn(m.clone());
                // 콜백을 기다리는 창이 다시 붙은 뒤에도 "하는 중"에 머물지 않게 하지 않았다고 답한다
                let cb = match &e {
                    Effect::Trash { cb, .. } | Effect::SpecSet { cb, .. } | Effect::Adopt { cb, .. } => *cb,
                    _ => None,
                };
                self.plugin_answer(cb, false, json!(m));
                return Flow::Continue;
            }
            _ => {}
        }
        // welcome 상태 (세션이 없다): 첫 글은 띄운 폴더에 새 세션을 만들어 보낸다. 세션에 하는 다른 일은 알리기만
        if self.state.welcome() {
            match e {
                Effect::Prompt(text) => {
                    if let Err(err) = self.start_from_welcome().await {
                        self.state.error(t!("app.new_session_failed", error = format!("{err:#}")));
                        return Flow::Continue;
                    }
                    return Box::pin(self.run_effect(Effect::Prompt(text))).await;
                }
                ref e if needs_session(e) => {
                    let m = t!("canvas.no_session").into_owned();
                    self.state.notify(m.clone());
                    // 콜백을 기다리는 창(모델 창)이 "보내는 중"에 머물지 않게 하지 않았다고 답한다
                    let cb = match e {
                        Effect::SpecSet { cb, .. } => *cb,
                        _ => None,
                    };
                    self.plugin_answer(cb, false, json!(m));
                    return Flow::Continue;
                }
                _ => {}
            }
        }
        let sid = self.state.session_id.clone();
        match e {
            Effect::Prompt(text) => {
                // 권한 모드를 아직 묻지 못한 세션이면 (붙을 때 다른 창이 떠 있었다, 포커스로 옮겨 왔다, 방금 welcome에서 만들었다) 보내기 전에
                // 묻는다. 글은 입력창에 남는다: 답하고 다시 보낸다
                self.ask_undecided().await;
                if self.state.setup.open {
                    return Flow::Continue;
                }
                // 입력창이 쥔 그림 가운데 글에 자리 글이 남은 것 (attach.rs). 보내지 못하면 입력창에 그대로 남는다
                let images = self.state.input.images_for(&text).iter().map(|i| i.to_prompt()).collect();
                match self.client.call(method::SESSION_PROMPT, PromptParams { session_id: sid, text: text.clone(), images }).await {
                    Ok(_) => {
                        self.state.input.clear();
                        // 보낸 글은 코어 기록에 들었다: 불러오기를 끝낸다 (다음 앞 글은 목록을 다시 묻는다)
                        self.state.history_end();
                        // `porchr.opt.normal_after_submit`: INSERT에서 보냈으면 normal로 (보내지 못했으면 그대로)
                        if let Some(p) = self.plugin.as_mut() {
                            p.after_submit(&mut self.state);
                        }
                    }
                    // 그 대화가 porchr 밖에서 열려 있어 이어 가지 않았다: 충돌 창. 글은 입력창에 남는다
                    Err(e) if rpc_code(&e) == Some(porchr_proto::rpc::code::AGENT_SESSION_OPEN) => self.state.prompt_conflict(text, rpc_message(&e)),
                    // 기록이 지워졌다·다른 세션이 가졌다: 코어 글(까닭과 할 수 있는 것) 그대로 (세션에도 같은 글의 오류 블록이 남는다)
                    Err(e) => self.state.error(t!("app.send_failed", error = format!("{e:#}"))),
                }
            }
            // 입력창의 앞 보낸 글 (porchr#26): 묻고 기다린다 (코어는 색인에서 바로 답한다). 늦게 오면 세션이 같을 때만 쓴다
            Effect::LoadPromptHistory { session_id } => {
                let p = porchr_proto::rpc::PromptHistoryParams {
                    session_id: session_id.clone(),
                    scope: porchr_proto::rpc::PromptHistoryScope::Folder,
                    query: None,
                    limit: Some(crate::prompt_history::LIMIT),
                };
                match self.client.call_as::<_, porchr_proto::rpc::PromptHistoryResult>(method::PROMPT_HISTORY_LIST, p).await {
                    Ok(r) => self.state.history_loaded(&session_id, r.items.into_iter().map(|i| crate::prompt_history::Sent { text: i.text, images: i.images }).collect()),
                    Err(e) if rpc_code(&e) == Some(porchr_proto::rpc::code::METHOD_NOT_FOUND) => self.state.warn(t!("app.prompt_history_unsupported")),
                    Err(e) => self.state.error(t!("app.prompt_history_failed", error = rpc_message(&e))),
                }
            }
            Effect::RespondPermission { request_id, option_id, message } => {
                let params = PermissionRespondParams {
                    session_id: sid,
                    request_id: Some(request_id),
                    option_id: Some(option_id),
                    decision: None,
                    message,
                    by: Some(CLIENT_NAME.into()),
                };
                if let Err(e) = self.client.call(method::SESSION_PERMISSION_RESPOND, params).await {
                    self.state.error(t!("app.respond_failed", error = format!("{e:#}")));
                }
            }
            Effect::RespondQuestion { request_id, action, content } => {
                let params = ElicitationRespondParams {
                    session_id: sid,
                    request_id: Some(request_id),
                    action,
                    content: Some(content),
                    by: Some(CLIENT_NAME.into()),
                };
                if let Err(e) = self.client.call(method::SESSION_ELICITATION_RESPOND, params).await {
                    self.state.error(t!("app.respond_failed", error = format!("{e:#}")));
                }
            }
            Effect::Cancel => {
                // 입력창이 비었으면 멈춘 턴의 글을 되돌려 받아도 된다 (porchr#27, rewind.rs). 답보다 이벤트가 먼저 와도 받게 보내기 전에 둔다
                let allow_rewind = self.state.cancel_allows_rewind();
                match self.client.call(method::SESSION_CANCEL, porchr_proto::rpc::CancelParams { session_id: sid, allow_rewind }).await {
                    Ok(_) => self.state.notify(t!("app.cancel_sent")),
                    Err(e) => {
                        self.state.rewind_wanted = false;
                        self.state.error(t!("app.cancel_failed", error = format!("{e:#}")));
                    }
                }
            }
            // 위에서 했다 (끊겨 있어도 먼저)
            Effect::RestoreSnapshot => {}
            Effect::NewSession(cwd) => {
                if let Err(e) = self.switch_to_new_session(cwd, None, NewPick::default()).await {
                    self.state.error(t!("app.new_session_failed", error = format!("{e:#}")));
                }
            }
            Effect::NewPickedSession { pick, cwd } => {
                // 에이전트를 골랐으니 앞서 닫았어도 다시 묻는다 (세션에 붙을 때, [`Self::ask_undecided`])
                if let Some(agent) = &pick.agent {
                    self.state.agents.asked_mode.remove(agent);
                }
                if let Err(e) = self.switch_to_new_session(cwd, None, pick).await {
                    self.state.error(t!("app.new_session_failed", error = format!("{e:#}")));
                }
            }
            Effect::NewSubSession { parent, cwd } => {
                if let Err(e) = self.switch_to_new_session(Some(cwd), Some(parent), NewPick::default()).await {
                    self.state.error(t!("app.new_sub_failed", error = format!("{e:#}")));
                }
            }
            Effect::DeleteSessions(ids) => self.delete_sessions(ids, DeleteChildren::With).await,
            Effect::DeleteSessionsKeepSubs(ids) => self.delete_sessions(ids, DeleteChildren::Orphan).await,
            Effect::RenameSession { session_id, title } => self.rename_session(session_id, title).await,
            Effect::ReorderSession { session_id, with } => {
                let r = self.client.call_as::<_, porchr_proto::rpc::ReorderResult>(method::SESSION_REORDER, porchr_proto::rpc::ReorderParams { session_id, with }).await;
                match r {
                    // 두 세션의 sessions.changed도 오지만 트리가 바로 맞게
                    Ok(r) => {
                        for (id, order) in [(r.session_id, r.order), (r.with, r.with_order)] {
                            if let Some(mut i) = self.state.sessions.get(&id).cloned() {
                                i.order = Some(order);
                                self.state.sessions.update(i);
                            }
                        }
                    }
                    Err(e) => self.reorder_failed(e),
                }
            }
            Effect::ReorderFolder { cwd, with } => {
                match self.client.call_as::<_, porchr_proto::rpc::FolderOrder>(method::FOLDER_REORDER, porchr_proto::rpc::FolderReorderParams { cwd, with }).await {
                    Ok(o) => self.state.sessions.folder_order = o.folders,
                    Err(e) => self.reorder_failed(e),
                }
            }
            Effect::LoadUsage => self.load_usage().await,
            Effect::LeaveRemoved => self.leave_removed_notice().await,
            Effect::ReloadLists => self.reload_lists().await,
            Effect::RespondUi(p) => self.respond_ui(p),
            Effect::SwitchSession(id) => {
                // 지우는 중인 세션으로는 가지 않는다 (곧 없어진다, porchr#25)
                if let Some(i) = self.state.sessions.get(&id).filter(|i| i.deleting) {
                    self.state.notify(t!("app.switch_deleting", name = crate::sessions::label(i)));
                    return Flow::Continue;
                }
                if let Err(e) = self.switch_session(&id).await {
                    self.state.error(t!("app.switch_failed", error = format!("{e:#}")));
                }
            }
            Effect::AttachSession { id, focus } => {
                let cur = self.state.session_id.clone();
                // 탭을 바꾸며 붙는다 (tabs.rs): 탭은 이미 새 탭이라, 붙지 못하면 앞 탭의 세션을 넣지 않고 이 탭에서 그 세션을 뺀다
                let entering = self.state.entering_tab.take().is_some_and(|s| s == id);
                // 지우는 중인 세션으로는 가지 않는다 (SwitchSession과 같다): 탭은 지금 세션으로 되돌린다
                if let Some(i) = self.state.sessions.get(&id).filter(|i| i.deleting) {
                    self.state.notify(t!("app.switch_deleting", name = crate::sessions::label(i)));
                    if entering {
                        self.enter_without(&id, focus).await;
                    } else if !cur.is_empty() {
                        self.state.tab.show_session(&cur);
                    }
                    return Flow::Continue;
                }
                if let Err(e) = self.attach_as(&id, Attach::Keep(focus)).await {
                    self.state.error(t!("app.switch_failed", error = format!("{e:#}")));
                    if entering {
                        self.enter_without(&id, focus).await;
                    } else if !cur.is_empty() {
                        // 붙지 못했다: 탭은 지금 세션으로 되돌린다
                        self.state.tab.show_session(&cur);
                    }
                }
            }
            // 다른 window가 보이던 세션이 이어졌다 (porchr#52): 그 세션을 보이던 window가 모두 새 세션으로, 지금 세션은 그대로
            Effect::FollowCleared { from, to } if from != self.state.session_id => {
                self.follow_held(&from, &to);
                self.state.notify(t!("app.followed_clear", new = short_id(&to), old = short_id(&from), hint = ""));
            }
            Effect::FollowFlow(h) if h.from.session_id != self.state.session_id => {
                let (from, to) = (h.from.session_id.clone(), h.to.session_id.clone());
                self.follow_held(&from, &to);
                self.state.notify(t!("app.followed_flow", index = h.to.index, name = h.to.name, new = short_id(&to), old = short_id(&from), hint = ""));
            }
            Effect::FollowCleared { to, .. } => {
                let old = self.state.session_id.clone();
                match self.follow_cleared(&to).await {
                    Ok(()) => {
                        let hint = self.state.hint(crate::keymap::Action::SessionOther, &t!("app.hint_back"));
                        self.state.notify(t!("app.followed_clear", new = short_id(&to), old = short_id(&old), hint = hint));
                    }
                    Err(e) => self.state.error(t!("app.follow_clear_failed", new = short_id(&to), error = format!("{e:#}"))),
                }
            }
            Effect::FollowFlow(h) => {
                let old = self.state.session_id.clone();
                let to = h.to.session_id.clone();
                match self.attach_as(&to, Attach::Follow(old.clone())).await {
                    Ok(()) => {
                        let hint = self.state.hint(crate::keymap::Action::SessionOther, &t!("app.hint_back"));
                        self.state.notify(t!("app.followed_flow", index = h.to.index, name = h.to.name, new = short_id(&to), old = short_id(&old), hint = hint));
                    }
                    Err(e) => self.state.error(t!("app.follow_flow_failed", index = h.to.index, name = h.to.name, new = short_id(&to), error = format!("{e:#}"))),
                }
            }
            Effect::FlowHandoff { report, from_input } => {
                let params = FlowHandoffParams { session_id: sid, report, next_step: None, step: None, next_agent: None, next_model: None, next_effort: None, agent: false, launch_id: None };
                match self.client.call_as::<_, FlowHandoffResult>(method::FLOW_HANDOFF, params).await {
                    Ok(r) => {
                        // 입력창의 글이 보고가 됐다 (보고 파일과 다음 단계의 첫 글에 남는다)
                        if from_input {
                            self.state.input.clear();
                        }
                        let from = crate::flow_state::step_badge(r.from.index, &r.from.name);
                        let to = crate::flow_state::step_badge(r.next.index, &r.next.name);
                        let later = if r.status == HandoffStatus::Approved { t!("app.flow_after_turn") } else { "".into() };
                        self.state.notify(t!("app.flow_handed_off", from = from, to = to, later = later));
                    }
                    Err(e) => self.state.error(t!("app.flow_handoff_failed", error = format!("{e:#}"))),
                }
            }
            Effect::FlowEnd { flow_id, reopen } => {
                let params = FlowEndParams { flow_id: Some(flow_id), session_id: None, reopen };
                match self.client.call_as::<_, porchr_proto::FlowInfo>(method::FLOW_END, params).await {
                    Ok(f) => {
                        // 흐름 목록은 코어의 flows.changed가 바꾼다: 그 전에 그린 흐름 보기도 맞게 지금 넣는다
                        if let Some(old) = self.state.sessions.flows.iter_mut().find(|x| x.flow_id == f.flow_id) {
                            *old = f.clone();
                        }
                        match f.ended_ts {
                            Some(_) => self.state.notify(t!("app.flow_ended")),
                            None => self.state.notify(t!("app.flow_reopened")),
                        }
                    }
                    Err(e) => self.state.error(t!("app.flow_end_failed", error = format!("{e:#}"))),
                }
            }
            Effect::SetupOpen(by_user) => self.load_setup(false, by_user).await,
            Effect::SetupKeymapOpen(by_user) => self.open_keymap_page(by_user).await,
            Effect::SetupChain => self.load_setup_permission().await,
            Effect::SetupKeymapSet { name, chain } => {
                use crate::discover::KeymapFrom;
                match self.client.call_as::<_, porchr_proto::SetupResult>(method::SETUP_KEYMAP_SET, porchr_proto::SetupKeymapParams { keymap: name.clone() }).await {
                    Ok(r) => {
                        self.keymap_answer = r.keymap.clone();
                        if matches!(self.keymap_from, KeymapFrom::Cli | KeymapFrom::Config) {
                            // 적은 것이 이기니 지금은 그대로 (답은 그것을 지운 뒤에 쓰인다)
                            self.state.warn(t!("app.keymap_saved_overridden", name = name));
                        } else if self.keymap_loaded.as_deref() != Some(name.as_str()) {
                            // 고른 조작 플러그인으로 다시 읽는다 (main.rs reload_plugins: 이 Lua 상태는 버린다)
                            crate::reload_plugins(self).await;
                            self.state.notify(t!("app.keymap_saved", name = name));
                        } else {
                            self.state.notify(t!("app.keymap_saved_same", name = name));
                        }
                    }
                    Err(e) => self.state.error(t!("app.keymap_save_failed", error = format!("{e:#}"))),
                }
                // 켤 때의 처음 실행: 이어서 권한 모드 (사용자가 누른 Enter로 이어진다)
                if chain {
                    self.load_setup_permission().await;
                }
            }
            Effect::SetupSet(agent, choice) => {
                let p = porchr_proto::SetupSetParams { agent: agent.clone(), choice: choice.clone() };
                match self.client.call_as::<_, porchr_proto::SetupResult>(method::SETUP_SET, p).await {
                    Ok(r) => {
                        if let Some(a) = r.agent(&agent) {
                            self.state.setup.update(a.clone());
                            // 설정 파일 값이 이기면 고른 것이 쓰이지 않으니 주의
                            match &a.config_value {
                                Some(v) => self.state.warn(t!("app.mode_saved_overridden", choice = choice, value = v)),
                                None => self.state.notify(t!("app.mode_saved", choice = choice)),
                            }
                        }
                    }
                    Err(e) => self.state.error(t!("app.mode_save_failed", error = format!("{e:#}"))),
                }
            }
            Effect::FileSuggestions(query) => self.ask_files(query),
            Effect::PermissionModeNext => self.next_permission_mode(),
            // 이어받기 (화면 플러그인의 이어받기 창이 기다리는 동안만 답이 화면을 옮긴다: 번호표는 플러그인이 갖는다)
            Effect::Adopt { agent, key, label, fork, cwd, cb } => {
                let client = self.client.clone();
                let permission_mode = self.new_session_mode.clone();
                self.background(async move {
                    let params = porchr_proto::rpc::AdoptParams { agent: agent.clone(), agent_session: key.clone(), fork, permission_mode, cwd: cwd.clone(), model: None, effort: None };
                    let result = client.call_as(method::SESSION_ADOPT, params).await;
                    Background::Adopted { label, cb, result }
                });
            }
            // 세션 spec: 쉬는 에이전트에 보내면 코어가 그 답까지 기다린다 (화면이 멈추지 않게 뒤에서)
            Effect::SpecSet { session_id, model, effort, permission_mode, cb } => {
                let client = self.client.clone();
                let asked = crate::status_api::SpecAsked { session_id: session_id.clone(), model: model.clone(), effort: effort.clone(), permission_mode: permission_mode.clone() };
                self.background(async move {
                    let params = porchr_proto::rpc::SpecSetParams { session_id, model, effort, permission_mode };
                    let result = client.call_as(method::SESSION_SPEC_SET, params).await;
                    Background::SpecSet { cb, asked, result }
                });
            }
            Effect::ForkSession { session_id, then_prompt } => self.fork_session(session_id, then_prompt).await,
            // 에이전트 프로세스 닫기: 코어가 프로세스가 끝날 때까지(안 끝나면 강제로) 기다린다 (화면이 멈추지 않게 뒤에서). 닫는 것을 세션 목록에
            // 먼저 적는다 (그 때문에 끝난 턴을 알림 플러그인이 가린다)
            Effect::CloseAgent(session_id) => {
                self.state.closing_agent(&session_id);
                let client = self.client.clone();
                self.background(async move {
                    let result = client.call(method::SESSION_CLOSE, SessionRef { session_id: session_id.clone() }).await;
                    Background::Closed { session_id, result }
                });
            }
            Effect::Trash { job, cb } => {
                let client = self.client.clone();
                self.background(async move {
                    let result = crate::trash_api::run(&client, &job).await;
                    Background::TrashDone { job, cb, result }
                });
            }
            Effect::Quit | Effect::QuitStop | Effect::QuitNow | Effect::Reconnect | Effect::ReloadPlugins | Effect::OpenEditor | Effect::AgentLogin { .. } | Effect::EditFile { .. } | Effect::TmuxPane(_) | Effect::Copy(_) | Effect::ReadClipboardImage | Effect::Open(_) | Effect::DesktopNotify { .. } | Effect::PluginCallback { .. } | Effect::Fetch { .. } => unreachable!(),
        }
        Flow::Continue
    }

    /// 닫기 (quit.rs): 코어에 붙어 있으면 이 porchr-ui가 닫힐 때 코어가 할 일을 뒤에서 묻는다 (`core.on_ui_quit`, 화면은 알림을 띄운 채 돈다:
    /// 답은 [`Background::QuitAsked`]). 끊겼으면 묻지 않고 닫는다. `confirmed`: 닫기 확인 창에서 예를 골랐다 (다시 묻고 여전히 `stop`일 때만 끈다).
    /// 이미 묻거나 끄는 중이면 그대로
    fn start_quit(&mut self, confirmed: bool) -> Flow {
        if self.state.quit_pending {
            return Flow::Continue;
        }
        if !self.state.connected {
            self.state.quit_note = if confirmed { crate::quit::QuitNote::StopFailed(t!("quit.disconnected").into_owned()) } else { crate::quit::QuitNote::Plain };
            return Flow::Quit;
        }
        self.state.quit_pending = true;
        self.state.notify(t!("quit.asking"));
        let client = self.client.clone();
        self.background(async move {
            let call = client.call_as::<_, porchr_proto::rpc::OnUiQuitResult>(method::CORE_ON_UI_QUIT, json!({}));
            let asked = match tokio::time::timeout(QUIT_ASK_TIMEOUT, call).await {
                Ok(Ok(r)) => crate::quit::Asked::Answer(r),
                Ok(Err(e)) => crate::quit::Asked::Failed(rpc_message(&e)),
                Err(_) => crate::quit::Asked::TimedOut,
            };
            Background::QuitAsked { confirmed, asked }
        });
        Flow::Continue
    }

    /// 닫기 전에 코어를 끈다 (`core.shutdown`, 뒤에서): 받으면 소켓이 없어질 때까지 5초까지 기다린다 (곧바로 다시 켜면 꺼지는 코어에 붙지
    /// 않게, 그동안 화면은 "코어를 끄는 중"으로 돈다). 답은 [`Background::QuitStopped`]
    fn shutdown_core(&mut self) {
        self.state.quit_pending = true;
        self.state.notify(t!("quit.stopping"));
        let client = self.client.clone();
        let socket = self.paths.socket.clone();
        self.background(async move {
            let call = client.call(method::SHUTDOWN, json!({}));
            let shut = match tokio::time::timeout(QUIT_ASK_TIMEOUT, call).await {
                Ok(Ok(_)) => crate::quit::Shut::Done { gone: crate::quit::core_gone(&socket).await },
                Ok(Err(e)) => crate::quit::Shut::Failed(rpc_message(&e)),
                Err(_) => crate::quit::Shut::TimedOut,
            };
            Background::QuitStopped(shut)
        });
    }

    /// `pick`: 고른 것. 에이전트를 고르지 않았으면 sub는 그 main의 에이전트, 아니면 기본 에이전트. 고르지 않은 모델·effort·권한 모드는 코어가 정한다
    async fn switch_to_new_session(&mut self, cwd: Option<String>, parent: Option<String>, pick: NewPick) -> Result<()> {
        let old = self.state.session_id.clone();
        let cwd = cwd.unwrap_or_else(|| self.state.cwd.clone());
        // sub는 부모의 권한 모드를 따른다: `--permission-mode`로 띄운 porchr-ui의 모드를 넘기지 않는다
        let mode = if parent.is_some() { None } else { pick.permission_mode.or_else(|| self.new_session_mode.clone()) };
        let agent = pick.agent.unwrap_or_else(|| self.state.agents.unpicked().to_string());
        let params = CreateParams { agent, cwd, permission_mode: mode, parent_session_id: parent, model: pick.model, effort: pick.effort };
        let id = Self::create_in(&self.client, params).await?;
        self.attach(&id).await?;
        // 화면이 바뀌니 기록만 (세션을 바꿀 때마다 뜨던 알림이 찾기 창을 덮었다)
        // 시작 화면이나 welcome에서 열었으면 이전 세션이 없다
        match old.is_empty() {
            true => self.state.log(t!("app.new_session_first", id = short_id(&id))),
            false => self.state.log(t!("app.new_session", id = short_id(&id), old = short_id(&old))),
        }
        Ok(())
    }

    /// 플러그인 동작의 콜백을 코어의 답과 함께 부른다 (모델 창 등). 그 함수가 쌓은 일은 다음 고리에서
    fn plugin_answer(&mut self, cb: Option<u64>, ok: bool, value: serde_json::Value) {
        let (Some(id), Some(p)) = (cb, self.plugin.as_mut()) else { return };
        let more = p.callback(id, ok, Some(value), &mut self.state);
        if !more.is_empty() {
            let _ = self.bg_tx.send(Background::Effects(more));
        }
    }

    fn reorder_failed(&mut self, e: anyhow::Error) {
        if e.downcast_ref::<porchr_client::mux::CallError>().is_some_and(|c| c.0.code == porchr_proto::rpc::code::METHOD_NOT_FOUND) {
            self.state.error(t!("app.reorder_unsupported"));
        } else {
            self.state.error(t!("app.reorder_failed", error = format!("{e:#}")));
        }
    }

    /// 폴더 차례를 읽는다 (붙을 때, 다시 붙을 때). 그 뒤로는 `folders.changed`로 고친다. 옛 코어는 `folder.order`를 모른다
    /// (그러면 이름순 그대로)
    pub async fn load_folder_order(&mut self) {
        match self.client.call_as::<_, porchr_proto::rpc::FolderOrder>(method::FOLDER_ORDER, json!({})).await {
            Ok(o) => self.state.sessions.folder_order = o.folders,
            Err(e) => self.state.log(t!("app.folder_order_failed", error = format!("{e:#}"))),
        }
    }

    /// 세션 이름을 바꾼다 (`session.rename`). 바뀐 이름은 `sessions.changed`로도 오지만 트리·머리줄이 바로 맞게 결과로 고친다
    async fn rename_session(&mut self, session_id: String, title: Option<String>) {
        let back_to_auto = title.is_none();
        match self.client.call_as::<_, SessionInfo>(method::SESSION_RENAME, porchr_proto::rpc::RenameParams { session_id, title }).await {
            Ok(info) => {
                let name = crate::sessions::label(&info);
                self.state.sessions.update(info);
                self.state.notify(if back_to_auto { t!("session_edit.renamed_auto", name = name) } else { t!("session_edit.renamed", name = name) });
            }
            Err(e) if e.downcast_ref::<porchr_client::mux::CallError>().is_some_and(|c| c.0.code == porchr_proto::rpc::code::METHOD_NOT_FOUND) => {
                self.state.error(t!("session_edit.rename_unsupported"));
            }
            Err(e) => self.state.error(t!("session_edit.rename_failed", error = format!("{e:#}"))),
        }
    }

    /// 세션들을 지운다 (확인 창에서 예, porchr#25). 지울 세션(같이 지우면 그 sub도)에 지우는 중 표시를 먼저 붙이고, 지금 세션이 들어
    /// 있으면 지금 다른 세션으로 간다. `session.delete`는 뒤에서 보낸다 (코어는 받으면 바로 답하고 뒤에서 지운다: 그동안 화면·키는 그대로).
    /// 다 지우면(`sessions.removed`) 알림 하나. 앞 main과 같이 지울 고른 sub는 따로 보내지 않는다 (목록에 없는 id는 코어에 묻는다)
    async fn delete_sessions(&mut self, ids: Vec<String>, children: DeleteChildren) {
        let (send, marked) = crate::deleting::plan(&ids, children == DeleteChildren::With, &self.state.sessions.list);
        if send.is_empty() {
            self.state.notify(t!("app.already_deleting"));
            return;
        }
        for id in &marked {
            self.state.sessions.set_deleting(id, true);
        }
        let batch = self.deletes.start(send.len(), marked.iter().cloned());
        let client = self.client.clone();
        self.background(async move {
            let mut results = vec![];
            for id in send {
                let r = client.call_as::<_, DeleteResult>(method::SESSION_DELETE, DeleteParams { session_id: id.clone(), children: Some(children) }).await;
                results.push((id, r));
            }
            Background::Deleted { batch, results }
        });
        if marked.iter().any(|id| *id == self.state.session_id) {
            match self.leave_removed().await {
                Ok(Some(to)) => self.state.notify(t!("app.deleted_current_moved", to = to)),
                Ok(None) => {}
                Err(e) => self.state.error(t!("app.deleted_move_failed", error = format!("{e:#}"))),
            }
        }
    }

    /// 지우던 묶음이 끝났다: 알림 한 줄 (지운 것 · 지우지 못한 것). 하나라도 못 지우면 오류
    fn delete_outcome(&mut self, o: crate::deleting::Outcome) {
        let mut parts: Vec<String> = vec![];
        match (o.done, o.trash) {
            (0, _) => {}
            (n, Some(path)) => parts.push(t!("app.deleted_to_trash", n = n, path = path).into_owned()),
            (n, None) => parts.push(t!("app.deleted", n = n).into_owned()),
        }
        if !o.errors.is_empty() {
            parts.push(t!("app.delete_failed", errors = o.errors.join(", ")).into_owned());
        }
        let msg = parts.join(" · ");
        if !o.errors.is_empty() {
            self.state.error(msg);
        } else if !msg.is_empty() {
            self.state.notify(msg);
        }
    }

    /// `porchr.opt.buffer_subs`: 처음 보는 sub (에이전트가 띄웠다)는 부모 세션이 목록에 있는 탭에 넣는다 (보이지는 않는다, porchr#46).
    /// 사용자가 띄운 sub는 그리로 가며 목록에 든다. `parent`가 없으면(main) 아무것도 하지 않는다
    fn add_new_sub(&mut self, id: &str, parent: Option<&str>) {
        let Some(parent) = parent.filter(|_| self.state.buffer_subs) else { return };
        let p = crate::splits::Buf::Session(parent.to_string());
        let sub = crate::splits::Buf::Session(id.to_string());
        let st = &mut self.state;
        for t in std::iter::once(&mut st.tab).chain(st.tabs.others_mut()) {
            if t.list.contains(&p) {
                t.list_push(sub.clone());
            }
        }
    }

    /// 처음 실행 창의 답이 바뀌었다 (`setup.changed`, 목록을 다시 읽을 때의 `setup.get`): 켤 때 뜬 창이면 닫는다
    fn setup_changed(&mut self, r: porchr_proto::SetupResult) {
        for a in r.agents {
            self.state.setup.update(a);
        }
        // 조작 답: 떠 있는 조작 고르기 쪽의 "(지금)"과 다시 읽을 때 쓸 답
        self.state.setup.update_keymap(r.keymap.clone());
        self.keymap_answer = r.keymap;
    }

    /// 다시 받은 세션 목록을 들인다 (다시 붙을 때, 목록을 다시 읽을 때): 그사이 턴을 마친 세션은 턴 끝으로, 새로 생긴 답 대기는 알린다
    /// ([`crate::sessions::Sessions::reload`]), 그사이 에이전트가 띄운 sub는 `buffer_subs`대로 탭에, 지우던 묶음의 끝을 맞추고, 그사이 지워진
    /// 세션은 `sessions.removed`를 받았을 때처럼 모든 탭·남은 상태에서 뺀다. 지금 세션이 지워졌으면 true (부르는 쪽이 다른 세션으로 간다)
    fn apply_list(&mut self, list: Vec<SessionInfo>) -> bool {
        let gone: Vec<String> = self.state.sessions.list.iter().map(|i| i.session_id.clone()).filter(|id| !list.iter().any(|i| &i.session_id == id)).collect();
        let new: Vec<(String, Option<String>)> =
            list.iter().filter(|i| self.state.sessions.get(&i.session_id).is_none()).map(|i| (i.session_id.clone(), i.parent_session_id.clone())).collect();
        self.state.sessions.reload(list);
        for (id, parent) in new {
            self.add_new_sub(&id, parent.as_deref());
        }
        let sessions = &self.state.sessions;
        let missed = t!("app.delete_missed");
        let outcomes = self.deletes.reconcile(|id| sessions.get(id).map(|i| (i.deleting, crate::sessions::label(i))), &missed);
        for o in outcomes {
            self.delete_outcome(o);
        }
        for id in &gone {
            self.state.remove_session(id);
        }
        !self.state.session_id.is_empty() && gone.contains(&self.state.session_id)
    }

    /// 코어가 이 연결의 목록 알림을 버렸다 (`changes.missed`: 이 porchr-ui가 한동안 읽지 못했다). 목록을 통째로 다시 읽는다: 세션 목록
    /// ([`Self::apply_list`], 지금 세션이 지워졌으면 다른 세션이나 welcome으로), 흐름, 폴더 차례, 처음 실행 답, 사용량, 에이전트 상태, Pinned.
    /// 빠진 캔버스 알림은 다시 읽을 곳이 없다. 그 답보다 먼저 와 쌓였던 알림은 이 뒤에 들어온다: 옛 목록 값은 목록을 되돌리지 않고
    /// ([`crate::sessions::Sessions::update`]), 이미 끝을 정한 지우기의 늦은 끝 알림은 따로 알리지 않는다 ([`crate::deleting::DeleteBatches`])
    pub async fn reload_lists(&mut self) {
        self.lists_stale = false;
        self.state.log(t!("app.changes_missed"));
        match Self::session_list(&self.client).await {
            Ok(list) => {
                if self.apply_list(list) {
                    self.leave_removed_notice().await;
                }
            }
            Err(e) => self.state.log(t!("app.session_list_failed", error = format!("{e:#}"))),
        }
        self.load_flows().await;
        self.load_folder_order().await;
        match self.client.call_as::<_, porchr_proto::SetupResult>(method::SETUP_GET, json!({})).await {
            Ok(r) => self.setup_changed(r),
            Err(e) => self.state.log(t!("app.setup_read_failed", error = format!("{e:#}"))),
        }
        self.load_usage().await;
        self.load_agents().await;
        self.load_pinned().await;
    }

    /// 지금 보던 세션이 (다른 곳에서) 지워졌다: 다른 세션이나 welcome으로 가고 알린다
    async fn leave_removed_notice(&mut self) {
        let old = short_id(&self.state.session_id);
        match self.leave_removed().await {
            Ok(Some(to)) => self.state.warn(t!("app.left_removed", old = old, to = to)),
            Ok(None) => self.state.warn(t!("app.left_removed_welcome", old = old)),
            Err(e) => self.state.error(t!("app.left_removed_failed", old = old, error = format!("{e:#}"))),
        }
    }

    /// 지금 세션이 지워졌다: 이 탭 목록에서 가장 최근에 보인 세션, 없으면 welcome (새 세션을 만들지 않는다, porchr#46).
    /// 돌려주는 값: 간 세션 이름 (welcome이면 None)
    async fn leave_removed(&mut self) -> Result<Option<String>> {
        let gone = self.state.session_id.clone();
        let Some(id) = self.state.next_after_removal() else {
            // 목록의 지운·지우는 중인 세션을 빼고 세션을 떠난다: 그 세션을 보이던 window는 바로 전 buffer나 welcome
            self.state.drop_dead_sessions(&gone);
            // 탭이 아직 세션을 쥐었으면 (지우는 중 표시가 늦게 온 세션 …) 그 세션으로: 탭과 붙은 세션이 어긋나지 않게
            let keep = self.state.tab.session.clone();
            self.attach_as(&keep, Attach::Keep(None)).await?;
            self.forget_session(&gone);
            return Ok((!keep.is_empty()).then(|| self.state.sessions.get(&keep).map(crate::sessions::label).unwrap_or_else(|| short_id(&keep))));
        };
        // 탭의 목록에서 지운 세션의 자리를 그 세션으로 (porchr#46)
        self.attach_as(&id, Attach::Replace(gone.clone())).await?;
        self.forget_session(&gone);
        Ok(Some(self.state.sessions.get(&id).map(crate::sessions::label).unwrap_or_else(|| t!("app.new_session_label", id = short_id(&id)).into_owned())))
    }

    /// 지운 세션에서 떠난 뒤: attach가 넣어 둔 쓰던 글·마크는 쓸 일이 없다
    fn forget_session(&mut self, gone: &str) {
        if self.state.prev_session.as_deref() == Some(gone) {
            self.state.prev_session = None;
        }
        self.state.other_inputs.remove(gone);
        self.state.other_browse.remove(gone);
        self.state.other_marks.remove(gone);
    }

    /// welcome 상태에서 보낸 첫 글: porchr-ui를 띄운 폴더에 새 세션을 만들어 붙는다 (welcome window가 그 세션이 된다). 입력창의 글·그림은
    /// 같이 간다 (`/clear` 따라가기와 같다). 보내는 것은 부른 쪽
    async fn start_from_welcome(&mut self) -> Result<()> {
        let cwd = self.state.launch_cwd.clone().unwrap_or_else(|| self.state.cwd.clone());
        let agent = self.state.agents.unpicked().to_string();
        let params = CreateParams { agent, cwd, permission_mode: self.new_session_mode.clone(), parent_session_id: None, model: None, effort: None };
        let id = Self::create_in(&self.client, params).await?;
        let input = std::mem::take(&mut self.state.input);
        let marks = std::mem::take(&mut self.state.input_marks);
        let browse = self.state.browse.take();
        let result = self.attach_as(&id, Attach::Show).await;
        self.state.input = input;
        self.state.input_marks = marks;
        self.state.browse = browse;
        self.state.compl_seen = (self.state.input.text().to_string(), self.state.input.cursor());
        // 쓰던 글이 같이 갔으니 welcome 자리의 글은 비운다
        self.state.other_inputs.remove("");
        if result.is_ok() {
            self.state.log(t!("app.new_session_welcome", id = short_id(&id)));
        }
        result
    }

    /// 다른 window가 보이던 세션 `from`이 새 세션 `to`로 이어졌다 (`/clear`·흐름 넘기기, porchr#52): 이 탭에서 `from`을 보이던 window가 모두
    /// `to`로 (`porchr.opt.buffer_follow`대로). 지금 세션은 그대로, `to`의 구독은 [`App::sync_visible`]이
    fn follow_held(&mut self, from: &str, to: &str) {
        if self.state.buffer_follow_append {
            self.state.tab.append_session(from, to);
        } else {
            self.state.tab.replace_session(from, to);
        }
    }

    /// `/clear`로 열린 새 세션으로 옮겨 간다. 입력창의 쓰던 글은 같이 간다 (보낸 `/clear` 뒤에 이어 쓰던 글이다)
    async fn follow_cleared(&mut self, to: &str) -> Result<()> {
        let input = std::mem::take(&mut self.state.input);
        let marks = std::mem::take(&mut self.state.input_marks);
        // 보낸 글을 불러오는 중이었으면 그것도 같이 간다 (쓰던 글이 같이 가니)
        let browse = self.state.browse.take();
        let old = self.state.session_id.clone();
        let result = self.attach_as(to, Attach::Follow(old)).await;
        if result.is_ok() && self.state.input.text().is_empty() {
            self.state.input = input;
            self.state.input_marks = marks;
            self.state.browse = browse;
            self.state.compl_seen = (self.state.input.text().to_string(), self.state.input.cursor());
        } else if result.is_err() {
            self.state.input = input;
            self.state.input_marks = marks;
            self.state.browse = browse;
        }
        result
    }

    /// 다른 세션으로 바꾼다 (고르기 창, 답 대기 세션으로 이동). 이전 세션의 에이전트는 그대로 돈다
    async fn switch_session(&mut self, id: &str) -> Result<()> {
        let old = self.state.session_id.clone();
        self.attach(id).await?;
        let name = self.state.sessions.get(id).map(crate::sessions::label).unwrap_or_else(|| short_id(id));
        // 화면이 바뀌니 기록만
        self.state.log(t!("app.switched_session", name = name, old = short_id(&old)));
        Ok(())
    }

    /// 지금 세션의 구독을 끊고 `id`를 처음부터 받는다. 세션을 보이는 window가 그 세션으로 (없으면 지금 window가)
    async fn attach(&mut self, id: &str) -> Result<()> {
        self.attach_as(id, Attach::Show).await
    }

    /// 세션에 붙고 탭(window 나눔·buffer 목록, porchr#46)을 `how`대로 바꾼다. `id`가 빈 글이면 세션을 떠나 welcome 상태로 (탭은 이미
    /// 바뀌었다: 목록의 마지막 세션을 뺐다, 마지막 window를 닫았다, 지운 세션 뒤 갈 세션이 없다)
    async fn attach_as(&mut self, id: &str, how: Attach) -> Result<()> {
        let old = self.state.session_id.clone();
        if id.is_empty() {
            return self.leave_to_welcome(how).await;
        }
        // 포커스가 그 세션의 window로 가며 이미 바꿔 끼웠다 (sessionwin.rs `sync_lead`, porchr#52): 다시 붙지 않고 탭·포커스만
        if id == old && self.subscribed.contains(id) {
            match how {
                Attach::Show => {
                    self.state.tab.show_session(id);
                }
                Attach::Keep(Some(f)) => {
                    let f = self.state.usable(f);
                    self.state.set_focus(f);
                }
                Attach::Keep(None) | Attach::Replace(_) | Attach::Follow(_) => {}
            }
            self.sync_visible().await;
            return Ok(());
        }
        // canvas window에 포커스가 있었나: 다른 곳에서 세션을 바꾸면 포커스는 그 세션을 보이는 window로 (0.1.0 제한: 다른 window가 보이던
        // 세션이 바뀌고 포커스가 그리 간다). 대화 창·입력창·트리에서 바꾸면 전처럼 (새 세션 상태의 기본: 입력창)
        let canvas_focus = self.state.is_canvas_win(self.state.focus);
        // 블록 단위 대화 창(글자 커서 없는 조작)은 새 세션 상태의 대화 창에 포커스를 두면 고른 블록이 첫 블록에 머문다 (지난 이벤트가 그 뒤에
        // 온다): 그때는 전처럼 입력창으로
        let char_cursor = self.state.vi_normal;
        let info = Self::session_info(&self.client, id).await?;
        // INSERT였으면 나가는 입력창의 INSERT를 마무리한다 (들어오는 입력창은 start가 다시 연다)
        if let Some(p) = self.plugin.as_mut() {
            p.before_switch(&mut self.state);
        }
        // 다른 window가 보이던 세션이면 든 상태(받아 둔 대화 글)를 그대로 쓴다: 다시 구독하지 않는다 (porchr#52)
        let held = self.state.held.contains_key(id) && self.subscribed.contains(id);
        let mut state = self.state.for_session(&info);
        state.sessions.update(info.clone());
        let old_state = std::mem::replace(&mut self.state, state);
        let focus = match how {
            Attach::Show => {
                self.state.tab.show_session(id);
                // canvas window에 있었으면: 글자 커서면 그 세션을 보이는 window로, 아니면 입력창 (그 canvas window가 대화를 보이게 되어
                // 이름이 없어졌을 수도 있다)
                canvas_focus.then_some(if char_cursor { WinName::TRANSCRIPT } else { WinName::INPUT })
            }
            Attach::Replace(gone) => {
                self.state.tab.replace_session(&gone, id);
                None
            }
            // `porchr.opt.buffer_follow`: "append"면 옛 세션을 목록에 남기고 새 세션을 끝에
            Attach::Follow(gone) => {
                if self.state.buffer_follow_append {
                    self.state.tab.append_session(&gone, id);
                } else {
                    self.state.tab.replace_session(&gone, id);
                }
                None
            }
            Attach::Keep(f) => crate::sessionwin::attach_focus(f, char_cursor),
        };
        // 앞 세션을 이 탭의 다른 window가 아직 보이면 그 상태를 든다: 구독도 그대로 (porchr#52). 보이지 않으면 `sync_visible`이 구독을 끊는다
        if !old.is_empty() && old != id && self.state.tab.sessions_shown().contains(&old) {
            self.state.held.insert(old, old_state.into_held());
        }
        if let Some(f) = focus {
            let f = self.state.usable(f);
            self.state.set_focus(f);
        }
        if let Some(p) = self.plugin.as_mut() {
            let effects = p.start(&mut self.state);
            if !effects.is_empty() {
                let _ = self.bg_tx.send(Background::Effects(effects));
            }
        }
        if held {
            // 받아 둔 이벤트까지: 세션 찾기에서 고른 곳은 구독한 때의 마지막 seq까지 기다린다 (처음 받는 중일 수 있다)
            let last = self.state.transcript.last_seq.max(self.state.replay_seq);
            self.state.check_pending_hit(last);
        } else {
            let sub = self.subscribe_as(id).await?;
            self.state.note_subscribed(Some(sub.last_seq));
            self.state.check_pending_hit(sub.last_seq);
        }
        self.sync_visible().await;
        self.ask_undecided().await;
        Ok(())
    }

    /// 세션을 구독한다 (처음부터 다시 받는다)
    async fn subscribe_as(&mut self, id: &str) -> Result<SubscribeResult> {
        let sub = Self::subscribe(&self.client, id).await?;
        self.subscribed.insert(id.to_string());
        Ok(sub)
    }

    /// 탭에 보이는 세션마다 구독을 둔다 (porchr#52): 지금 세션과, 다른 window가 보이는 세션 (그 상태는 `UiState::held`: 포커스가 없는 window도
    /// 글이 바로 흘러 들어오고 포커스를 옮길 때 다시 받지 않는다). 보이지 않게 된 세션은 그 상태를 버리고 구독을 끊는다. main 고리가 그리기
    /// 전마다, 세션에 붙은 뒤에 부른다 (바뀐 것이 없으면 코어에 묻지 않는다)
    pub async fn sync_visible(&mut self) {
        if !self.state.connected {
            return;
        }
        let current = self.state.session_id.clone();
        self.state.drop_unshown();
        let mut want: Vec<String> = self.state.tab.sessions_shown();
        want.push(current.clone());
        want.retain(|id| !id.is_empty());
        let gone: Vec<String> = self.subscribed.iter().filter(|id| !want.contains(id)).cloned().collect();
        for id in gone {
            self.subscribed.remove(&id);
            let _ = self.client.call(method::EVENTS_UNSUBSCRIBE, SessionRef { session_id: id }).await;
        }
        for id in want {
            // 구독 중인데 그 상태가 구독 전 표시를 달았으면(구독 중에 상태를 새로 들었다: 없어야 하는 일) 다시 구독해 처음부터 받는다 (코어는 같은
            // 세션의 앞 구독을 끊고 바꾼다). 그대로 두면 그 세션의 이벤트를 모두 버린다
            if self.subscribed.contains(&id) && !self.state.awaits_sub(&id) {
                continue;
            }
            // 지금 세션이 아니면 새 상태를 들고 구독한다. 지금 세션(포커스로 바꿔 끼웠는데 아직 들지 않았던 세션)은 지금 상태에
            if id != current && !self.state.held.contains_key(&id) {
                let h = self.state.fresh_held(&id);
                self.state.held.insert(id.clone(), h);
            }
            match self.subscribe_as(&id).await {
                Ok(sub) if id == current => {
                    self.state.note_subscribed(Some(sub.last_seq));
                    self.state.check_pending_hit(sub.last_seq);
                }
                Ok(sub) => {
                    if let Some(h) = self.state.held.get_mut(&id) {
                        h.note_subscribed(Some(sub.last_seq));
                    }
                }
                // 받지 못한 세션은 다시 묻지 않는다 (지워지면 세션 목록에서 빠진다): 보이는 동안 빈 대화. 구독 전 표시도 뗀다 (그대로면
                // 위의 다시 구독이 그리기마다 묻는다)
                Err(e) => {
                    self.subscribed.insert(id.clone());
                    if id == current {
                        self.state.note_subscribed(None);
                    } else if let Some(h) = self.state.held.get_mut(&id) {
                        h.note_subscribed(None);
                    }
                    self.state.log(t!("app.subscribe_failed", id = short_id(&id), error = format!("{e:#}")));
                }
            }
        }
    }

    /// 탭에 들어가며 그 탭의 세션 `id`에 붙지 못했다: 이 탭 목록에서 그 세션을 빼고 남은 세션(없으면 welcome)으로. 그것도 안 되면 이 탭을
    /// welcome으로
    async fn enter_without(&mut self, id: &str, focus: Option<WinName>) {
        self.state.tab.drop_session(id);
        let next = self.state.tab.session.clone();
        let r = if next.is_empty() { self.leave_to_welcome(Attach::Keep(focus)).await } else { self.attach_as(&next, Attach::Keep(focus)).await };
        if r.is_err() {
            self.state.tab.reset();
            let _ = self.leave_to_welcome(Attach::Keep(None)).await;
        }
    }

    /// 세션을 떠나 welcome 상태로: 구독을 끊고 세션과 상관없는 것만 가져간다 (`attach_as`의 빈 id)
    async fn leave_to_welcome(&mut self, how: Attach) -> Result<()> {
        let canvas_focus = self.state.is_canvas_win(self.state.focus);
        if let Some(p) = self.plugin.as_mut() {
            p.before_switch(&mut self.state);
        }
        self.state = self.state.for_welcome();
        let focus = match how {
            Attach::Keep(f) => f,
            _ => None,
        };
        // 포커스: 준 window (이름이 그대로 있으면), canvas window에 있었으면 그대로, 아니면 입력창 (첫 글을 쓸 곳)
        let f = match focus {
            Some(f) => self.state.usable(f),
            None if canvas_focus => self.state.focus,
            None => WinName::INPUT,
        };
        let f = self.state.usable(f);
        self.state.set_focus(f);
        if let Some(p) = self.plugin.as_mut() {
            let effects = p.start(&mut self.state);
            if !effects.is_empty() {
                let _ = self.bg_tx.send(Background::Effects(effects));
            }
        }
        self.state.replay_seq = 0;
        // 앞 세션의 구독은 끊는다 (끊겨 있으면 묻지 않는다: 받을 구독이 없고, 답을 읽지 못하는 연결이면 기다리다 멈춘다. 다시 붙을 때 welcome이면
        // 구독하지 않는다)
        self.sync_visible().await;
        Ok(())
    }
}

/// welcome 상태(세션이 없다)에서 할 수 없는 일: 지금 세션에 보내는 것
fn needs_session(e: &Effect) -> bool {
    matches!(
        e,
        Effect::LoadPromptHistory { .. }
            | Effect::RespondPermission { .. }
            | Effect::RespondQuestion { .. }
            | Effect::Cancel
            | Effect::FlowHandoff { .. }
            | Effect::PermissionModeNext
    ) || matches!(e, Effect::SpecSet { session_id, .. } | Effect::ForkSession { session_id, .. } | Effect::RenameSession { session_id, .. } if session_id.is_empty())
}

/// 세션에 붙은 뒤 탭(window 나눔·buffer 목록)을 어떻게 바꾸나 (porchr#46)
enum Attach {
    /// 다른 곳에서 그 세션으로 갔다 (고르기 창·트리·답 대기 세션 …): 세션을 보이는 window가 그 세션으로, 없으면 지금 window가.
    /// 목록에 없으면 끝에 넣는다
    Show,
    /// 지운 세션 대신 간 세션: 목록의 그 자리와 그 세션을 보이던 window가 새 세션으로
    Replace(String),
    /// `/clear`·흐름 넘기기로 이어진 새 세션: `porchr.opt.buffer_follow`대로 (기본 "replace"는 `Replace`와 같다, "append"는 옛 세션을 남긴다)
    Follow(String),
    /// buffer·window 동작이 탭을 이미 바꿨다: 포커스만 그 window로
    Keep(Option<WinName>),
}

/// porchr-ui 가장자리에서 tmux 패인으로 넘어간다 (vim-tmux-navigator와 같다). `pane`은 porchr-ui가 도는 패인 (tmuxpane::own_pane:
/// tmux 밖·물려받은 `TMUX_PANE`이면 부르지 않는다). 사용자 tmux가 이 패인에 Ctrl+h/j/k/l을 넘기려면 그 바인딩이 패인 표시
/// `@pane-is-vim`을 봐야 한다 (tmuxpane.rs, docs/guide.ko.md "tmux에서")
fn tmux_select_pane(pane: &str, dir: char) {
    // 한도를 둔다 (tmux가 답하지 않아도 UI 고리가 멈추지 않게)
    let _ = crate::tmuxpane::tmux_bounded(&["select-pane", "-t", pane, &format!("-{dir}")]);
}

/// 보던 단계가 다음 단계로 넘어갔나: 이 세션이 앞 단계인 실시간 이어짐 이벤트면 다음 단계.
/// 지난 이벤트를 다시 받는 동안(`replay_seq`까지)은 아니다 (`/clear` 따라가기와 같다). 다음 단계 쪽 이벤트(맨 앞 줄)도 아니다
/// 이벤트가 그 세션을 새 세션으로 잇나 (`/clear`, 흐름 넘기기): 따라갈 일. 지난 이벤트를 다시 받는 동안(`replay_seq`까지)은 따라가지 않는다
/// (그 세션을 나중에 열면 끝의 이어짐 줄에서 Enter로 간다)
fn follow_effects(ev: &RawEvent, replay_seq: u64) -> Vec<Effect> {
    let cleared = (ev.seq > replay_seq && ev.kind == "session_cleared")
        .then(|| ev.payload.get("clearedTo").and_then(|v| v.as_str()).map(String::from))
        .flatten()
        .map(|to| Effect::FollowCleared { from: ev.session_id.clone(), to });
    let flow = flow_follow_target(ev, replay_seq).map(|h| Effect::FollowFlow(Box::new(h)));
    cleared.into_iter().chain(flow).collect()
}

pub fn flow_follow_target(ev: &RawEvent, replay_seq: u64) -> Option<porchr_proto::FlowHandoff> {
    if ev.seq <= replay_seq || ev.kind != "flow_handoff" {
        return None;
    }
    match ev.typed()?.body {
        porchr_proto::EventBody::FlowHandoff(h) if h.from.session_id == ev.session_id && h.to.session_id != ev.session_id => Some(h),
        _ => None,
    }
}

/// 세션 id 앞 8글자
pub fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{handoff, raw};
    use porchr_proto::HandoffBy;

    /// 따라가기는 실시간이고 이 세션이 앞 단계인 이벤트만
    #[test]
    fn follows_only_live_handoffs_out_of_this_session() {
        // 시험 이벤트의 세션은 "s"
        let out = raw(5, handoff("s", "next-1", HandoffBy::Agent, false));
        assert_eq!(flow_follow_target(&out, 4).map(|h| h.to.session_id), Some("next-1".into()), "실시간 앞 단계 쪽 이벤트");
        assert_eq!(flow_follow_target(&out, 5), None, "지난 이벤트를 다시 받는 동안은 아니다");
        let into = raw(1, handoff("prev-1", "s", HandoffBy::Agent, false));
        assert_eq!(flow_follow_target(&into, 0), None, "다음 단계 맨 앞 줄로는 옮기지 않는다");
        let other = raw(6, crate::model::tests::mail("l1", "x", porchr_proto::SessionMessageKind::Message, "글"));
        assert_eq!(flow_follow_target(&other, 0), None);
    }

    /// 목록을 다시 읽을 때 코어가 주는 목록: g는 그사이 지워졌고, x는 턴을 마쳤고, w는 권한 요청을 기다리고, n은 그사이 에이전트가 띄운 s의 sub
    fn reloaded(m: &str, _: usize) -> serde_json::Value {
        use crate::sessions::tests::{info, perm};
        use porchr_proto::{SessionState, TurnInfo, TurnOpener};
        let list = || {
            let done = Some(TurnInfo { opener: TurnOpener::User, from_session_id: None, stop_reason: Some("end_turn".into()), is_error: false });
            let mut w = info("w", SessionState::AwaitingPermission, 4, 5);
            w.pending_permissions.push(perm("p1"));
            let n = SessionInfo { parent_session_id: Some("s".into()), spawned_by: Some("s".into()), ..info("n", SessionState::Running, 5, 5) };
            vec![info("s", SessionState::Idle, 1, 1), SessionInfo { turn: done, ..info("x", SessionState::Idle, 3, 4) }, w, n]
        };
        let result = match m {
            "session.list" => serde_json::to_value(list()).unwrap(),
            "flow.list" => json!({ "flows": [] }),
            "folder.order" => json!({ "folders": ["/a"] }),
            "setup.get" => json!({ "agents": [], "keymap": "porchr-code.keymap" }),
            "usage.get" | "agents.get" => json!({ "agents": [] }),
            "pinned.get" => json!({ "pinned": [] }),
            _ => return json!({ "error": { "code": -32601, "message": "unknown method" } }),
        };
        json!({ "result": result })
    }

    /// 코어가 이 연결의 목록 알림을 버렸다(`changes.missed`): 한 번에 여럿 와도 한 번, 다시 붙을 때처럼 목록을 통째로 다시 읽는다. 그사이 턴을
    /// 마친 세션은 턴 끝으로, 새로 생긴 답 대기는 알리고, 지워진 세션은 탭 목록에서 빼고, 에이전트가 띄운 sub는 `buffer_subs`대로 탭에.
    /// 지난 알림에는 기록 한 줄
    #[tokio::test(flavor = "multi_thread")]
    async fn missed_changes_reload_the_lists() {
        use crate::sessions::tests::info;
        use crate::splits::Buf;
        use porchr_proto::SessionState;
        let dir = crate::testdir::TestDir::new("ui-changes-missed");
        let (mut app, seen) = crate::quit::tests::fake_core(&dir, reloaded);
        app.state.buffer_subs = true;
        app.state.sessions.set_all(vec![info("s", SessionState::Idle, 1, 1), info("g", SessionState::Idle, 2, 2), info("x", SessionState::Running, 3, 3), info("w", SessionState::Idle, 4, 4)]);
        // 탭 목록에 s와 g (켤 때 세션 없이 뜬 welcome 탭)
        app.state.tab.list_push(Buf::Session("s".into()));
        app.state.tab.list_push(Buf::Session("g".into()));
        let missed = || Notification { jsonrpc: "2.0".into(), method: notify::CHANGES_MISSED.into(), params: json!({ "missed": 3 }) };
        assert_eq!(app.on_notification(missed()), vec![Effect::ReloadLists]);
        assert_eq!(app.on_notification(missed()), vec![], "다시 읽기 전에 또 와도 한 번");
        app.run_effect(Effect::ReloadLists).await;
        let methods = seen.lock().unwrap().clone();
        assert_eq!(methods, ["session.list", "flow.list", "folder.order", "setup.get", "usage.get", "agents.get", "pinned.get"]);
        let ids: Vec<&str> = app.state.sessions.list.iter().map(|i| i.session_id.as_str()).collect();
        assert_eq!(ids, ["s", "x", "w", "n"]);
        let tab: Vec<Option<&str>> = app.state.tab.list.iter().map(|b| b.session()).collect();
        assert!(!tab.contains(&Some("g")) && tab.contains(&Some("n")), "지워진 g는 빼고 띄운 sub n은 넣는다: {tab:?}");
        assert_eq!(app.state.sessions.ended.iter().map(|e| e.session_id.as_str()).collect::<Vec<_>>(), ["x"], "그사이 턴을 마친 세션");
        assert_eq!(app.state.sessions.waits.iter().map(|w| (w.session_id.as_str(), w.request_id.as_str())).collect::<Vec<_>>(), [("w", "p1")], "그사이 생긴 답 대기");
        assert_eq!(app.state.sessions.folder_order, ["/a"]);
        assert_eq!(app.keymap_answer.as_deref(), Some("porchr-code.keymap"));
        assert!(app.state.history.iter().any(|n| n.level == crate::state::Level::Debug && n.msg.contains("다시 읽는다")), "지난 알림에 기록");
        assert_eq!(app.on_notification(missed()), vec![Effect::ReloadLists], "다 읽은 뒤에 또 빠지면 다시");
    }

    /// 지금 세션 g가 그사이 지워진 목록 (s만 남았다)
    fn current_gone(m: &str, n: usize) -> serde_json::Value {
        use crate::sessions::tests::info;
        match m {
            "session.list" => json!({ "result": [info("s", porchr_proto::SessionState::Idle, 1, 1)] }),
            "events.unsubscribe" => json!({ "result": {} }),
            _ => reloaded(m, n),
        }
    }

    /// 다시 읽은 목록에 지금 세션이 없다 (그사이 지워졌다): `sessions.removed`를 받았을 때처럼 다른 탭의 목록에서도 빼고 세션을 떠난다 (이 탭에
    /// 갈 세션이 없으면 welcome). 그 답보다 먼저 와 쌓였던 g의 옛 알림이 뒤에 들어와도 g를 되살리지 않는다
    #[tokio::test(flavor = "multi_thread")]
    async fn a_reload_that_misses_the_current_session_leaves_it() {
        use crate::sessions::tests::info;
        use crate::splits::Buf;
        use porchr_proto::SessionState;
        let dir = crate::testdir::TestDir::new("ui-changes-missed-current");
        let (mut app, _seen) = crate::quit::tests::fake_core(&dir, current_gone);
        app.state = UiState::new("g".into(), "/".into(), None);
        app.state.sessions.set_all(vec![SessionInfo { last_seq: 5, ..info("g", SessionState::Idle, 2, 2) }, info("s", SessionState::Idle, 1, 1)]);
        let other = app.state.tab.clone();
        app.state.tabs.push(other);
        assert!(app.state.tabs.all(&app.state.tab).all(|t| t.list.contains(&Buf::Session("g".into()))), "두 탭에 g");
        let missed = Notification { jsonrpc: "2.0".into(), method: notify::CHANGES_MISSED.into(), params: json!({ "missed": 1 }) };
        assert_eq!(app.on_notification(missed), vec![Effect::ReloadLists]);
        app.run_effect(Effect::ReloadLists).await;
        assert_eq!(app.state.session_id, "", "갈 세션이 없어 welcome");
        assert!(app.state.tabs.all(&app.state.tab).all(|t| !t.list.contains(&Buf::Session("g".into()))), "어느 탭에도 g가 없다");
        assert!(app.state.history.iter().any(|n| n.level == crate::state::Level::Warn), "떠났다는 알림");
        // 늦게 들어온 g의 옛 값 (지우는 중 표시, seq 4)
        let stale = SessionInfo { last_seq: 4, deleting: true, ..info("g", SessionState::Idle, 2, 2) };
        app.on_notification(Notification { jsonrpc: "2.0".into(), method: notify::SESSIONS_CHANGED.into(), params: serde_json::to_value(stale).unwrap() });
        assert!(app.state.sessions.get("g").is_none(), "지운 세션을 되살리지 않는다");
    }

    /// 데스크톱 알림(`porchr.desktop_notify`)은 지난 알림에도 기록 수준으로 `제목: 본문` 한 줄 (알림 창에는 뜨지 않는다). 내보내지 않는 설정이어도
    #[tokio::test(flavor = "multi_thread")]
    async fn desktop_notifications_are_kept_in_the_history() {
        let dir = crate::testdir::TestDir::new("ui-desktop-history");
        let (mut app, _seen) = crate::quit::tests::fake_core(&dir, reloaded);
        app.notifier.mode = crate::sessions::NotifyMode::Off;
        app.state.notice = None;
        app.run_effect(Effect::DesktopNotify { title: "porchr · 세션 s".into(), body: "턴이 끝났다".into() }).await;
        app.run_effect(Effect::DesktopNotify { title: "porchr · 세션 s".into(), body: "턴이 끝났다".into() }).await;
        let last: Vec<(crate::state::Level, &str)> = app.state.history.iter().rev().take(2).map(|n| (n.level, n.msg.as_str())).collect();
        assert_eq!(last, vec![(crate::state::Level::Debug, "porchr · 세션 s: 턴이 끝났다"); 2], "부른 대로 두 줄");
        assert!(app.state.notice.is_none(), "알림 창에는 띄우지 않는다");
    }
}
