//! porchr-ui: porchr 코어에 붙는 UI 클라이언트이자 플러그인 플랫폼.
//! 코어에 붙는 클라이언트일 뿐이라 에이전트는 코어가 맡는다: 닫은 뒤 코어가 할 일은 코어 설정 `[core] on_ui_quit` (quit.rs).
//! 코어와는 공개 프로토콜(`porchr-proto`)만 쓴다.

// 글 두 언어: locales/*.yml (키 하나에 en·ko), 고르는 것은 porchr_client::lang (설정 파일 맨 위 `lang` > 영어)
rust_i18n::i18n!("locales", fallback = "en");

#[macro_use]
extern crate rust_i18n;

mod agents;
mod app;
mod background;
mod ask;
mod ask_api;
mod block;
mod body;
mod agentui;
mod bufwin;
mod canvas;
mod boxflow;
mod attach;
mod clipboard;
mod close_agent;
mod complete;
mod confirm_api;
mod decor;
mod deleting;
mod describe;
mod discover;
mod edit;
mod editor;
mod flash;
mod flow_state;
mod fs_api;
mod adopt_api;
mod graphics;
mod gfxprep;
mod held;
mod hyperlink;
mod image_api;
mod icons;
mod inmarks;
mod jobs;
mod input;
mod jump;
mod linkopen;
mod keylog;
mod keymap;
mod layout;
mod lists_api;
mod look_api;
mod markdown;
mod model;
mod mouse;
mod notify_api;
mod overlay;
mod pace;
mod pasteevent;
mod panel;
mod panel_api;
mod pickers_api;
mod plugin;
mod prompt_history;
mod quit;
mod rewind;
mod search;
mod screen;
mod scrollbar;
mod search_all;
mod search_api;
mod setup;
mod setup_api;
mod sessions;
mod sessionwin;
mod slash;
mod sound;
mod snapshot;
mod splits;
mod tabs;
mod theme;
mod termkeys;
#[cfg(test)]
mod testdir;
#[cfg(test)]
mod long_session;
mod transcript_api;
mod trash_api;
mod tracked;
mod tmuxpane;
mod state;
mod status_api;
mod ui_config;
mod undotree;
mod usage;
mod view;
mod vimops;
#[cfg(test)]
mod vim_parity;
mod wins;
mod wrap;

use anyhow::Result;
use app::{short_id, App, Flow};
use clap::Parser;
use plugin::PluginHost;
use porchr_client::mux::{MuxClient, Notes};
use porchr_client::paths::Paths;
use porchr_proto::rpc::Notification;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event as TermEvent, KeyEvent, KeyEventKind};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::supports_keyboard_enhancement;
use hyperlink::UiTerminal;
use state::{CursorShape, Effect};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Parser)]
#[command(name = "porchr-ui", version, about = t!("main.about").into_owned())]
struct Args {
    // 도움말 글은 locales/main.yml (`--help`도 설정 `lang`을 따른다: Args::parse 앞에서 언어를 고른다)
    // 붙을 세션 id (겹치지 않으면 앞 4글자 이상). 없으면 세션 없이 시작 화면으로 켠다 (n이면 --cwd에 새 세션)
    #[arg(help = t!("main.arg_session").into_owned())]
    session: Option<String>,
    #[arg(long, default_value = ".", help = t!("main.arg_cwd").into_owned())]
    cwd: PathBuf,
    // 새 세션의 권한 모드
    #[arg(long, help = t!("main.arg_permission_mode").into_owned())]
    permission_mode: Option<String>,
    #[arg(long, conflicts_with = "no_plugins", help = t!("main.arg_plugin").into_owned())]
    plugin: Vec<PathBuf>,
    #[arg(long, help = t!("main.arg_no_plugins").into_owned())]
    no_plugins: bool,
    #[arg(long, conflicts_with = "no_plugins", help = t!("main.arg_no_keymap").into_owned())]
    no_keymap: bool,
    #[arg(long, value_name = "DIR", conflicts_with = "no_plugins", help = t!("main.arg_screen").into_owned())]
    screen: Option<PathBuf>,
    #[arg(long, value_parser = ["show", "hide"], help = t!("main.arg_input").into_owned())]
    input: Option<String>,
    #[arg(long = "session", value_name = "SESSION", conflicts_with = "session", help = t!("main.arg_session_flag").into_owned())]
    session_flag: Option<String>,
    #[arg(long, help = t!("main.arg_seq").into_owned())]
    seq: Option<u64>,
}

impl Args {
    /// 붙을 세션 (앞 인자나 `--session`). `--seq`는 세션이 있어야 한다
    fn target(&self) -> Result<Option<String>> {
        let session = self.session.clone().or_else(|| self.session_flag.clone());
        if self.seq.is_some() && session.is_none() {
            anyhow::bail!("{}", t!("main.seq_needs_session"));
        }
        Ok(session)
    }
}

/// 플러그인과 사용자 init.lua(맨 뒤)를 읽는다. 고장 난 것은 하나씩 알리고 그것만 빼고 돈다 (플러그인 API 3).
/// 고른 플러그인(화면 묶음 밖)을 하나도 읽지 못하면 "기본 키맵으로 돈다"고 알린다. 아무것도 읽지 못하면 플러그인 없이
/// 읽지 못한 것의 차례 번호(`plugins` 안)를 같이 돌려준다
fn load_plugins(plugins: &[discover::PluginSource], user_init: Option<&discover::PluginSource>, notices: &mut Vec<String>) -> (Option<PluginHost>, Vec<usize>) {
    let mut all = plugins.to_vec();
    all.extend(user_init.cloned());
    if all.is_empty() {
        return (None, vec![]);
    }
    let user_at = user_init.map(|_| all.len() - 1);
    let (host, fails) = match PluginHost::load_each(&all) {
        Ok(v) => v,
        Err(e) => {
            notices.push(t!("main.plugins_failed", error = format!("{e:#}")).into_owned());
            return (None, (0..plugins.len()).collect());
        }
    };
    // 화면 묶음은 조작(키)이 아니라서 "기본 키맵으로" 알림은 고른 플러그인으로만 가린다
    let chosen: Vec<usize> = (0..plugins.len()).filter(|i| plugins[*i].bundle.is_none()).collect();
    let none_left = !chosen.is_empty() && chosen.iter().all(|i| fails.iter().any(|f| f.index == *i));
    for f in &fails {
        let n = if Some(f.index) == user_at {
            t!("main.user_init_failed", error = f.error)
        } else if none_left && chosen.contains(&f.index) {
            t!("main.plugins_failed", error = f.error)
        } else {
            t!("main.plugin_failed_one", error = f.error)
        };
        notices.push(n.into_owned());
    }
    let failed = fails.iter().map(|f| f.index).filter(|i| *i < plugins.len()).collect();
    ((fails.len() < all.len()).then_some(host), failed)
}

#[tokio::main]
async fn main() -> Result<()> {
    // 언어를 고른 뒤에 실행 인자를 읽는다 (--help도 그 언어). 상태 폴더를 몰라도 --help·--version은 된다
    let paths = Paths::from_env();
    // 글 언어: 설정 파일 맨 위 `lang` > 영어. porchr-ui 글과 코어 crate가 만드는 글(코어 연결·프로토콜 알림)이 같이 따른다.
    // 켤 때 한 번만 읽는다 (바꾸면 porchr-ui를 다시 띄운다)
    let lang_warning = paths.as_ref().ok().and_then(|p| porchr_client::lang::apply(&p.config));
    let args = Args::parse();
    let paths = paths?;
    let (client, notes) = connect_noting(&paths).await?;
    // 세션을 만들거나 붙기 전에 프로토콜 버전부터 본다. 맞지 않아도 알리고 계속 돈다
    let compat = App::hello(&client).await;
    // 세션을 주지 않으면 만들지 않고 시작 화면 (porchr#79). 구독이 줄여 쓴 id를 풀어 준다. 지난 이벤트는 알림 채널에 쌓여 있다가 루프에서 그려진다
    let target = args.target()?;
    // 띄운 폴더 (--cwd, 실제 경로): 시작 화면 n과 welcome에서 보낸 첫 글의 새 세션 자리, 세션 트리의 처음 보기 범위. 없는 폴더는 세션 없이 켤 때만 오류
    // (세션을 주면 전처럼 그 세션으로 켠다)
    let launch_cwd = match std::fs::canonicalize(&args.cwd) {
        Ok(p) => Some(p.to_string_lossy().into_owned()),
        Err(e) if target.is_none() => return Err(anyhow::Error::new(e).context(t!("main.no_folder", path = args.cwd.display()).into_owned())),
        Err(_) => None,
    };
    let sub = match target {
        Some(s) => Some(App::subscribe(&client, &s).await?),
        None => None,
    };
    let all = App::session_list(&client).await?;
    let info = match &sub {
        Some(sub) => Some(all.iter().find(|i| i.session_id == sub.session_id).cloned().ok_or_else(|| anyhow::anyhow!("{}", t!("main.no_session", id = sub.session_id)))?),
        None => None,
    };
    // 플러그인: 찾지 못하거나 읽지 못하면 내장 키맵으로 돌고 이유를 알린다
    // 화면 묶음 폴더: --screen > PORCHR_SCREEN_DIR > 설치한 porchr-code
    let screen = args.screen.clone().or_else(|| std::env::var_os("PORCHR_SCREEN_DIR").filter(|v| !v.is_empty()).map(PathBuf::from));
    // 처음 실행 창에서 고른 조작 플러그인 (코어가 state 폴더에 둔 답): 적은 것(--plugin·[ui] plugins)에 조작 플러그인이 없으면 그것.
    // 옛 코어·읽지 못하면 없는 것으로 (기본 porchr-nvim)
    let keymap_answer = App::setup_keymap_answer(&client).await;
    let found = discover::discover_with(
        &discover::Request {
            no_plugins: args.no_plugins,
            no_keymap: args.no_keymap,
            cli: &args.plugin,
            screen: screen.as_deref(),
            config: &paths.config,
            plugins_dirs: &discover::plugin_dirs(paths.plugins_dir(), std::env::current_exe().ok()),
        },
        keymap_answer.as_deref(),
    );
    let mut notices = found.notices.clone();
    notices.extend(lang_warning);
    // 플러그인 그림 (porchr.image): [ui] images, 기본 auto (켤 때 터미널에 묻는다, graphics.rs). 플러그인을 읽기 전에 정한다
    // (읽는 동안 porchr.image.support()가 본다)
    let images = match ui_config::images(&paths.config) {
        Ok(m) => m.unwrap_or(graphics::Setting::Auto),
        Err(e) => {
            notices.push(t!("main.images_setting_failed", error = format!("{e:#}")).into_owned());
            graphics::Setting::Auto
        }
    };
    let detected = graphics::detect(images, |k| std::env::var(k).ok());
    let gfx_support = detected.support;
    graphics::set_support(gfx_support);
    let gfx_mode = gfx_support.mode;
    // tmux 안: 붙은 클라이언트 (auto면 그리지 못하는 터미널만 붙어 있을 때 플러그인이 읽기 전에 support()를 none으로: Gfx를 만들 때 적는다)
    let start_clients = if gfx_mode == graphics::Mode::Tmux { graphics::tmux_clients() } else { None };
    if images == graphics::Setting::Auto && start_clients.as_ref().is_some_and(|c| c.draws.is_none() && !c.key.is_empty()) {
        graphics::set_support(graphics::Support::new(graphics::Mode::None, false));
    }
    note_cell_size();
    let (plugin, failed) = load_plugins(&found.plugins, found.user_init.as_ref(), &mut notices);
    answer_failed_notice(&found, &failed, &mut notices);
    // 테마·아이콘: 설정 파일 [ui]가 먼저, 그다음 플러그인 porchr.opt. 테마 파일은 읽은 플러그인의 themes/만
    let loaded: Vec<discover::PluginSource> = found.plugins.iter().enumerate().filter(|(i, _)| !failed.contains(i)).map(|(_, p)| p.clone()).collect();
    let look = choose_look(&paths, if plugin.is_some() { &loaded } else { &[] }, plugin.as_ref(), &mut notices);
    let keymap_loaded = loaded_keymap(&loaded, plugin.is_some());
    let mut app = App::new(client, paths.clone(), info.as_ref(), launch_cwd.as_deref(), all, args.permission_mode, plugin);
    // 다시 읽을 때 같은 인자로 찾는다 (처음 실행 창의 조작 고르기, porchr.reload())
    app.plugin_args = app::PluginArgs {
        no_plugins: args.no_plugins,
        no_keymap: args.no_keymap,
        cli: args.plugin.clone(),
        screen: screen.clone(),
        config: paths.config.clone(),
        plugins_dirs: discover::plugin_dirs(paths.plugins_dir(), std::env::current_exe().ok()),
    };
    app.keymap_from = found.keymap_from;
    app.keymap_loaded = keymap_loaded;
    app.keymap_answer = keymap_answer;
    app.state.replay_seq = sub.as_ref().map_or(0, |s| s.last_seq);
    // --seq: 그 메시지 블록에서 연다 (세션 찾기의 Enter와 같은 길, 이벤트가 그 seq까지 오면 간다). --seq는 세션이 있어야 한다
    if let (Some(seq), Some(sub)) = (args.seq, sub.as_ref()) {
        app.state.pending_hit = Some(search_all::seq_hit(&sub.session_id, seq));
        app.state.check_pending_hit(sub.last_seq);
    }
    apply_look(&mut app.state, look, &mut notices);
    // 켤 때 모은 알림은 모두 설정·플러그인 문제라 주의로. 중요한 것(버전 경고)이 마지막에 남게 한다
    for n in notices {
        app.state.warn(n);
    }
    app.set_compat(compat);
    // 입력창: --input이 먼저, 그다음 설정 [ui] input, 그다음 플러그인이 읽힐 때 정한 것(`porchr.win.hide("input")`), 기본은 켜 둔다
    let shown = match args.input.as_deref() {
        Some(v) => ui_config::parse_input(Some(v)).ok().flatten(),
        None => ui_config::input_shown(&paths.config).unwrap_or_else(|e| {
            app.state.warn(t!("main.input_setting_failed", error = format!("{e:#}")));
            None
        }),
    };
    if let Some(shown) = shown {
        app.set_input_shown(shown);
    }
    app.load_flows().await;
    app.load_folder_order().await;
    app.load_usage().await;
    // 에이전트 CLI 상태 (찾음·로그인): 문제가 있으면 주의 알림을 한 번
    app.load_agents().await;
    // 설정 파일 [[pinned]] (모델 창 맨 위 Pinned 영역)
    app.load_pinned().await;
    // 처음 실행 창: 답도 설정 파일 값도 없으면 띄운다
    app.load_setup(true, false).await;
    // 다른 에이전트의 세션으로 켰으면 그 에이전트의 것도 (위에서 창이 떴으면 글을 보내기 전에)
    app.ask_undecided().await;

    // 대화 창 링크의 OSC 8: [ui] hyperlinks, 기본 auto (터미널을 본다, hyperlink.rs)
    let links = match ui_config::hyperlinks(&paths.config) {
        Ok(m) => m.unwrap_or(hyperlink::Mode::Auto),
        Err(e) => {
            app.state.warn(t!("main.hyperlinks_setting_failed", error = format!("{e:#}")));
            hyperlink::Mode::Auto
        }
    }
    .enabled();
    let shared = hyperlink::Shared::default();
    if links {
        app.state.hyperlinks = Some(shared.clone());
    }
    // 링크 칸 클릭을 여는 클릭 (바깥 터미널로, linkopen.rs)
    app.state.link_term = linkopen::detect(|k| std::env::var(k).ok(), cfg!(target_os = "macos"));
    let (prep_tx, prep_rx) = mpsc::unbounded_channel::<()>();
    // 뒤에서 푼 그림(porchr.image.load, image_api.rs)이 다 됐으면 루프를 깨워 다시 그린다 (못 풀었으면 알린다)
    let loaded_tx = prep_tx.clone();
    image_api::set_wake(std::sync::Arc::new(move || {
        let _ = loaded_tx.send(());
    }));
    // 깨우기를 두기 전(플러그인을 읽을 때, 설정 [ui.background])에 풀다 틀린 그림도 알린다 (그 뒤의 것은 깨워서 알린다)
    for msg in image_api::take_failures() {
        app.state.warn(msg);
    }
    let mut gfx = graphics::Gfx::new(gfx_mode, graphics::seed());
    gfx.under_text = gfx_support.under_text;
    gfx.keep = detected.keep;
    if gfx_mode == graphics::Mode::Tmux {
        gfx.can_send = Some(graphics::tmux_pane_sendable);
        gfx.discard_probe = Some(graphics::tmux_discarded);
        // auto: 붙은 클라이언트가 그릴 수 있는지 본다 (always는 묻지 않고 그린다)
        gfx.watch_clients = images == graphics::Setting::Auto;
        gfx.publish = true;
        if let Some(h) = graphics::pane_high(std::env::var("TMUX_PANE").ok().as_deref()) {
            gfx.set_high(h);
        }
        gfx.set_clients(start_clients);
        // 글 위 그림을 상자 크기로 고치는 일은 뒤에서: 끝나면 루프를 깨워 다시 그린다
        gfx.prep = Some(gfxprep::Prep::new(std::sync::Arc::new(move || {
            let _ = prep_tx.send(());
        })));
    }
    app.state.gfx = std::sync::Arc::new(std::sync::Mutex::new(gfx));
    let mut terminal = hyperlink::init(links, shared, app.state.gfx.clone())?;
    let mut out = std::io::stdout();
    let _ = execute!(out, EnableBracketedPaste);
    // Cmd+V 붙여넣기 이벤트 (pasteevent.rs): tmux 밖이면 늘, tmux 안이면 focus-events가 켜져 있을 때 포커스 동안만
    let paste = pasteevent::PasteEvents::detect();
    // tmux 안 그림: 포커스 알림을 켜 둔다. 다른 터미널에서 다시 붙으면(같은 크기면 크기 바뀜이 없다) tmux가 포커스 들어옴을 보내고,
    // 그때 그림 자료를 다시 보낸다 (graphics.rs). tmux 안 붙여넣기 이벤트도 포커스 알림으로 모드를 켜고 끈다
    let focus = gfx_mode == graphics::Mode::Tmux || paste.wants_focus();
    if focus {
        let _ = execute!(out, event::EnableFocusChange);
    }
    // Shift+Enter, 한글 상태의 Ctrl+N을 가르려면 키보드 확장이 필요하다: kitty 프로토콜. 안 되면(tmux 안) 요청하지 않고
    // 옛 방식 키 그대로 받는다 (termkeys.rs). 그때 줄바꿈은 Alt+Enter·Ctrl+J
    let keys = termkeys::KeyMode::pick(matches!(supports_keyboard_enhancement(), Ok(true)));
    let _ = execute!(out, keys.enable());
    // 마우스 (porchr.opt.mouse, 기본 켬): 누르기·끌기와 SGR 좌표만 (움직임은 받지 않는다: 움직일 때마다 다시 그리지 않게)
    let mouse = app.mouse_wanted();
    mouse_mode(mouse);
    // tmux 패인 표시 `@pane-is-vim` (tmuxpane.rs): nvim식 조작이면 Ctrl+h/j/k/l을 이 패인에 넘기라고 사용자 tmux 설정에 알린다
    let want_mark = app.plugin_tmux_pane_is_vim();
    app.pane_mark = tmuxpane::PaneMark::claim(want_mark, tmuxpane::PaneMark::env_pane(), &tmuxpane::RealTmux);
    // 패닉하면 ratatui 훅(raw 모드·대체 화면)보다 먼저 마우스와 키보드 확장을 끈다. 마우스를 끄지 않으면 같은 창의 셸에
    // 마우스 글이 찍힌다
    let ratatui_hook = std::panic::take_hook();
    let paste_off = paste.panic_off();
    std::panic::set_hook(Box::new(move |info| {
        // 그림을 풀다 난 panic (image_api.rs `run`이 잡아 그 그림만 못 푼 것으로 한다): 터미널을 되돌리지 않는다 (앱은 계속 돈다.
        // 되돌리면 대체 화면 밖·cooked 모드에서 그리게 된다)
        if image_api::decoding() {
            image_api::note_panic(info);
            return;
        }
        let _ = execute!(std::io::stdout(), keys.disable());
        if focus {
            let _ = execute!(std::io::stdout(), event::DisableFocusChange);
        }
        mouse_mode(false);
        term_write(&paste_off);
        // 켤 때 둔 것이든 플러그인을 다시 읽어 둔 것이든 지금 1인 표시를
        tmuxpane::release_now();
        ratatui_hook(info);
    }));
    app.paste_events = paste;
    let on = app.paste_events.start();
    term_write(&on);
    let (mut keylog, keylog_err) = keylog::KeyLog::from_env();
    if let Some(e) = keylog_err {
        app.state.warn(e);
    }
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    keylog.line(&format!(
        "start enhanced={} keys={} TERM={} TERM_PROGRAM={} TMUX={} paste-events={}",
        keys == termkeys::KeyMode::Kitty,
        keys.name(),
        env("TERM"),
        env("TERM_PROGRAM"),
        !env("TMUX").is_empty(),
        if app.paste_events.is_on() { "on" } else if app.paste_events.usable { "focus" } else { "off" }
    ));
    let (quit_tx, quit_rx) = mpsc::unbounded_channel();
    watch_signals(app.paste_events.off_handle(), quit_tx);
    // 켤 때 터미널에 묻는 동안 친 키: 버리지 않고 먼저 낸다
    let typed = termkeys::typed_keys(&detected.typed);
    let result = run(&mut terminal, &mut app, notes, &mut keylog, keys, quit_rx, typed, prep_rx).await;
    // 닫을 때의 화면을 띄운 폴더의 ui-snapshot으로 (porchr#79: 다음 시작 화면의 Restore)
    if result.is_ok() {
        app.save_snapshot(true);
    }
    app.pane_mark.release(&tmuxpane::RealTmux);
    leave_images(&app.state.gfx);
    let off = app.paste_events.suspend();
    term_write(&off);
    let _ = execute!(out, keys.disable());
    mouse_mode(false);
    let _ = execute!(out, SetCursorStyle::DefaultUserShape);
    let _ = execute!(out, DisableBracketedPaste);
    if focus {
        let _ = execute!(out, event::DisableFocusChange);
    }
    ratatui::restore();
    if result.is_ok() {
        // 닫은 뒤 줄 (quit.rs): 코어를 껐으면 꺼지길 기다리는 것은 닫기 전에 했다 (화면을 넘긴 뒤 기다리면 키 읽기 스레드가 셸에 친 글을 먹는다)
        let id = (!app.state.welcome()).then(|| short_id(&app.state.session_id));
        for line in quit::closing_lines(&app.state.quit_note, id.as_deref()) {
            println!("{line}");
        }
    }
    result
}

/// 코어에 붙는다 (없으면 띄운다). 화면을 그리기 전이라, 1초 넘게 걸리면(앞 코어가 하던 일을 마치고 꺼지는 중이면 새 코어는 그 끝을
/// 60초까지 기다렸다 뜬다) 터미널에 한 줄 알린다: 말없이 멈춘 것처럼 보이지 않게
async fn connect_noting(paths: &Paths) -> Result<(Arc<MuxClient>, Notes)> {
    let connect = MuxClient::connect(paths, true);
    tokio::pin!(connect);
    tokio::select! {
        r = &mut connect => return r,
        _ = tokio::time::sleep(Duration::from_secs(1)) => {}
    }
    eprintln!("{}", t!("main.starting_core"));
    connect.await
}

/// 오래 걸릴 수 있는 일(코어를 띄워 다시 붙기) 앞에서 지금 화면을 한 번 그린다: 막 띄운 알림이 보이게 (멈춘 것처럼 보이지 않게).
/// 화면 플러그인이 낸 일은 다음 고리에서 한다
fn draw_now(terminal: &mut UiTerminal, app: &mut App) {
    app.prepare_draw();
    let size = terminal.size().unwrap_or_default();
    let effects = app.fire_ui(ratatui::layout::Rect::new(0, 0, size.width, size.height));
    app.defer(effects);
    let _ = terminal.draw(|f| view::draw(f, &mut app.state));
}

/// 칸 하나의 픽셀 크기를 적는다 (터미널이 알려 주면: 그림을 상자에 맞출 때, graphics.rs)
fn note_cell_size() {
    if let Ok(ws) = ratatui::crossterm::terminal::window_size() {
        graphics::set_cell(graphics::cell_size(&ratatui::backend::WindowSize {
            columns_rows: ratatui::layout::Size::new(ws.columns, ws.rows),
            pixels: ratatui::layout::Size::new(ws.width, ws.height),
        }));
    }
}

/// tmux 안 그림: 포커스가 들어왔다·크기가 바뀌었다·2초마다 → 붙은 클라이언트가 바뀌었으면 그림 자료를 다시 보내고, 그릴 수 없는
/// 클라이언트가 붙었으면 쉰다 (graphics.rs `note_clients`). 그린 그림이 있거나 쉬는 중일 때만 (tmux 프로세스를 띄운다: 패인 경계를 끄는
/// 동안 크기 바뀜마다 띄우지 않게)
fn note_tmux_clients(app: &App) {
    let watching = app.state.gfx.lock().is_ok_and(|g| g.watching());
    if watching {
        let clients = graphics::tmux_clients();
        if let Ok(mut g) = app.state.gfx.lock() {
            g.note_clients(clients);
        }
    } else if let Ok(mut g) = app.state.gfx.lock() {
        g.mark_clients_stale();
    }
}

/// tmux 안 그림: 그린 그림이 없어 붙은 클라이언트를 읽지 않은 사이에 그릴 그림이 생겼다 → 그리기 전에 한 번 읽는다 (그동안 못 그리는
/// 터미널이 붙었으면 쉰다)
fn refresh_tmux_clients(app: &App) {
    if !app.state.gfx.lock().is_ok_and(|g| g.clients_stale()) {
        return;
    }
    let pictures = {
        let im = app.state.images.borrow();
        im.has_placements() || !im.backgrounds.is_empty()
    };
    if pictures {
        let clients = graphics::tmux_clients();
        if let Ok(mut g) = app.state.gfx.lock() {
            g.note_clients(clients);
        }
    }
}

/// 포커스 알림을 켜 두나: tmux 안 그림, tmux 안 붙여넣기 이벤트
fn focus_reporting(app: &App) -> bool {
    app.state.gfx.lock().is_ok_and(|g| g.mode == graphics::Mode::Tmux) || app.paste_events.wants_focus()
}

/// 터미널에 바로 쓴다 (그리기 사이에만: 붙여넣기 이벤트 모드·읽기 요청)
fn term_write(s: &str) {
    use std::io::Write;
    if s.is_empty() {
        return;
    }
    let mut out = std::io::stdout();
    let _ = out.write_all(s.as_bytes());
    let _ = out.flush();
}

/// 터미널을 떠날 때($EDITOR·끝낼 때) 보낸 그림을 모두 지운다
fn leave_images(gfx: &graphics::Shared) {
    use std::io::Write;
    let cmds = gfx.lock().map(|mut g| g.forget_all()).unwrap_or_default();
    if !cmds.is_empty() {
        let mut out = std::io::stdout();
        let _ = out.write_all(cmds.as_bytes());
        let _ = out.flush();
    }
}

/// 처음 실행 창에서 고른 조작 플러그인을 읽지 못했으면(Lua 오류) 다시 고르는 길을 알린다: 내장 키맵에는 `setup.keymap` 키가 없다
fn answer_failed_notice(found: &discover::Found, failed: &[usize], notices: &mut Vec<String>) {
    if found.keymap_from != discover::KeymapFrom::Answer {
        return;
    }
    if let Some((i, p)) = found.plugins.iter().enumerate().find(|(_, p)| p.keymap.is_some()) {
        if failed.contains(&i) {
            notices.push(t!("main.keymap_answer_failed", name = p.name.clone().unwrap_or_default()).into_owned());
        }
    }
}

/// 읽은 조작 플러그인의 이름 (처음 실행 창의 조작 고르기가 "지금"으로 보인다). 플러그인을 하나도 읽지 못했으면 없다
fn loaded_keymap(loaded: &[discover::PluginSource], any: bool) -> Option<String> {
    any.then(|| loaded.iter().find(|p| p.keymap.is_some()).and_then(|p| p.name.clone())).flatten()
}

/// 고른 테마·아이콘을 쓴다 (켤 때, 다시 읽을 때). 테마가 없으면 엔진의 색 없는 기본
fn apply_look(state: &mut state::UiState, look: (theme::Catalog, Option<String>, String), notices: &mut Vec<String>) {
    let (catalog, theme_name, icon_set) = look;
    // 아이콘 세트: 플러그인이 정의한 것이나 plain. 없는 이름이면 알리고 plain
    if !icons::set_active(&icon_set) {
        notices.push(t!("main.icons_missing", name = icon_set).into_owned());
    }
    state.themes = std::sync::Arc::new(catalog);
    // 없는 이름은 켤 때의 글 하나로 알린다 (set_theme도 알려서 두 번 뜨던 것)
    match theme_name {
        Some(n) if state.themes.get(&n).is_some() => {
            state.set_theme(&n);
        }
        Some(n) => {
            notices.push(t!("main.theme_missing", name = n).into_owned());
            theme::reset_current();
            state.md_cache_clear();
        }
        None => {
            theme::reset_current();
            state.md_cache_clear();
        }
    }
}

/// 플러그인을 다시 찾고 새 Lua 상태로 읽는다 (처음 실행 창의 조작 고르기, `porchr.reload()`). 켤 때와 같은 인자로 찾고(처음 실행
/// 창의 조작 답은 코어에서 다시 읽는다), 옛 Lua 상태(창·키맵·동작·타이머·작업)와 엔진 전역의 플러그인 이름표·아이콘 세트는 버린다.
/// 테마는 켤 때처럼 다시 고른다 (`[ui] theme` > 플러그인 기본). 쓰던 글·세션·대화는 그대로
async fn reload_plugins(app: &mut App) {
    let answer = app.keymap_answer().await;
    let args = app.plugin_args.clone();
    let found = discover::discover_with(&args.request(), answer.as_deref());
    let mut notices = found.notices.clone();
    theme::reset_plugin_hls();
    icons::reset_plugin_sets();
    let (plugin, failed) = load_plugins(&found.plugins, found.user_init.as_ref(), &mut notices);
    answer_failed_notice(&found, &failed, &mut notices);
    let loaded: Vec<discover::PluginSource> = found.plugins.iter().enumerate().filter(|(i, _)| !failed.contains(i)).map(|(_, p)| p.clone()).collect();
    let look = choose_look(app.paths(), if plugin.is_some() { &loaded } else { &[] }, plugin.as_ref(), &mut notices);
    let keymap = loaded_keymap(&loaded, plugin.is_some());
    app.replace_plugin(plugin, found.keymap_from, keymap);
    apply_look(&mut app.state, look, &mut notices);
    mouse_mode(app.mouse_wanted());
    for n in notices {
        app.state.warn(n);
    }
}

/// 터미널 마우스 보고를 켜고 끈다: 누르기(1000)·끌기(1002)·SGR 좌표(1006). 끌 때는 늘 보낸다 (켜지 않았어도 해가 없다)
fn mouse_mode(on: bool) {
    use std::io::Write;
    let mut out = std::io::stdout();
    let _ = out.write_all(if on { b"\x1b[?1000h\x1b[?1002h\x1b[?1006h" } else { b"\x1b[?1006l\x1b[?1002l\x1b[?1000l" });
    let _ = out.flush();
}

/// 쓸 수 있는 테마들과 처음 테마 이름(없으면 테마 없이), 아이콘 세트 이름. 알릴 것은 `notices`에 넣는다.
/// 테마는 `[ui] theme` > 플러그인 `porchr.opt.theme`(porchr-code theme 플러그인이 terminal로 놓는다) > 없음
fn choose_look(
    paths: &Paths,
    plugins: &[discover::PluginSource],
    plugin: Option<&PluginHost>,
    notices: &mut Vec<String>,
) -> (theme::Catalog, Option<String>, String) {
    let (mut catalog, warns) = theme::Catalog::load(&theme::plugin_theme_dirs(plugins), &theme::user_dir(&paths.config));
    notices.extend(warns);
    // 플러그인이 놓은 기본 테마가 고르기 창의 첫 줄
    if let Some(t) = plugin.and_then(|p| p.theme.as_deref()) {
        catalog.put_first(t);
    }
    let theme = match ui_config::theme(&paths.config) {
        Ok(t) => t,
        Err(e) => {
            notices.push(t!("main.theme_setting_failed", error = format!("{e:#}")).into_owned());
            None
        }
    };
    let theme = theme.or_else(|| plugin.and_then(|p| p.theme.clone()));
    // 아이콘 세트: [ui] icons > 플러그인 porchr.opt.icons > plain
    let icon_set = match ui_config::icons(&paths.config) {
        Ok(Some(v)) => v,
        Ok(None) => plugin.and_then(|p| p.icons.clone()).unwrap_or_else(|| icons::PLAIN.into()),
        Err(e) => {
            notices.push(t!("main.icons_setting_failed", error = format!("{e:#}")).into_owned());
            icons::PLAIN.into()
        }
    };
    match ui_config::transparent(&paths.config) {
        Ok(t) => theme::set_transparent(t),
        Err(e) => notices.push(t!("main.transparent_setting_failed", error = format!("{e:#}")).into_owned()),
    }
    // 화면 배경·창 배경 [ui.background] (background.rs): 플러그인이 정한 것보다 먼저다. 그림은 여기서 읽어 둔다. 틀린 값·못 읽은 그림은
    // 알리고 그 키만 뺀다 (그 자리는 플러그인이 정한 것)
    let mut bgs = std::collections::BTreeMap::new();
    match ui_config::background(&paths.config) {
        Ok((list, bad)) => {
            notices.extend(bad);
            for (key, v) in list {
                let value = match v {
                    ui_config::BgSetting::None => background::Value::None,
                    ui_config::BgSetting::Screen => background::Value::Screen,
                    ui_config::BgSetting::Path(p) => match image_api::open(&p) {
                        Ok(pic) => background::Value::Image { pic, fit: graphics::Fit::Cover, border: true },
                        Err(e) => {
                            notices.push(t!("main.background_image_failed", key = key, error = e).into_owned());
                            continue;
                        }
                    },
                };
                bgs.insert(key, value);
            }
        }
        Err(e) => notices.push(t!("main.background_setting_failed", error = format!("{e:#}")).into_owned()),
    }
    background::set_config(bgs);
    (catalog, theme, icon_set)
}

/// 키 읽는 스레드가 보내는 것
enum Input {
    Term(TermEvent),
    /// Cmd+V 붙여넣기 이벤트·읽기 답 (키 이벤트에서 다시 맞춘 OSC 5522)
    Clip(pasteevent::Msg),
}

/// 터미널 키를 읽는 스레드. `$EDITOR`가 도는 동안은 멈춘다 (멈추지 않으면 에디터에 갈 키를 가로챈다).
/// crossterm은 OSC를 읽지 못해 터미널의 붙여넣기 이벤트(OSC 5522)를 Alt+]와 글자 키로 낸다: 여기서 묶음으로 다시 맞춘다 (pasteevent.rs)
struct KeyReader {
    paused: Arc<AtomicBool>,
    /// 멈춘 것을 스레드가 확인했다
    idle: Arc<AtomicBool>,
}

impl KeyReader {
    /// `typed`: 켤 때 터미널에 묻는 동안 친 키 (먼저 낸다)
    fn spawn(tx: mpsc::Sender<Input>, typed: Vec<KeyEvent>) -> Self {
        let paused = Arc::new(AtomicBool::new(false));
        let idle = Arc::new(AtomicBool::new(false));
        let (p, i) = (paused.clone(), idle.clone());
        std::thread::spawn(move || {
            for k in typed {
                if tx.blocking_send(Input::Term(TermEvent::Key(k))).is_err() {
                    return;
                }
            }
            let mut asm = pasteevent::Assembler::default();
            let mut rcv = pasteevent::Receiver::default();
            // 낸 것을 UI로: 묶음은 읽어 메시지로. 받는 쪽이 닫혔으면 false
            let send = |fed: Vec<pasteevent::Fed>, rcv: &mut pasteevent::Receiver| -> bool {
                for f in fed {
                    let item = match f {
                        pasteevent::Fed::Event(ev) => Input::Term(ev),
                        pasteevent::Fed::Packet(body) => match rcv.packet(&body, std::time::Instant::now()) {
                            Some(m) => Input::Clip(m),
                            None => continue,
                        },
                        pasteevent::Fed::Broken => {
                            rcv.broken();
                            continue;
                        }
                    };
                    if tx.blocking_send(item).is_err() {
                        return false;
                    }
                }
                true
            };
            loop {
                if p.load(Ordering::SeqCst) {
                    i.store(true, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                let now = std::time::Instant::now();
                let fed = match event::poll(Duration::from_millis(50)) {
                    Ok(true) => match event::read() {
                        Ok(ev) => asm.feed(ev, now, rcv.busy(now)),
                        Err(_) => break,
                    },
                    Ok(false) => {
                        // 멈춘 전송은 닫는다 (읽기면 실패로 알린다)
                        if let Some(m) = rcv.idle(now) {
                            if tx.blocking_send(Input::Clip(m)).is_err() {
                                break;
                            }
                        }
                        asm.idle(now, rcv.busy(now))
                    }
                    Err(_) => break,
                };
                if !send(fed, &mut rcv) {
                    break;
                }
            }
        });
        Self { paused, idle }
    }

    /// 멈추고, 스레드가 읽기를 멈출 때까지 기다린다 (길어야 poll 한 번)
    async fn pause(&self) {
        self.idle.store(false, Ordering::SeqCst);
        self.paused.store(true, Ordering::SeqCst);
        for _ in 0..100 {
            if self.idle.load(Ordering::SeqCst) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn resume(&self) {
        self.idle.store(false, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
    }
}

/// SIGHUP·SIGTERM을 UI 고리 밖(tokio 작업자 스레드)에서 받는다: 고리가 막혀 있어도(플러그인 반복, `$EDITOR`를 기다리는 중) 바깥 터미널에
/// 남는 붙여넣기 이벤트 모드를 끈다. SIGHUP(패인·터미널이 닫힘)이면 켠 터미널에 바로 끄고 곧바로 끝낸다 (화면 되돌리기는 닫힌 tty라
/// 하지 않는다). SIGTERM이면 고리에 끝내기를 보내고 (터미널이 살아 있어 화면을 되돌린다), 3초 안에 끝나지 않으면 끄고 끝낸다
fn watch_signals(off: pasteevent::OffHandle, quit: mpsc::UnboundedSender<()>) {
    use tokio::signal::unix::{signal, SignalKind};
    let (Ok(mut hangup), Ok(mut terminate)) = (signal(SignalKind::hangup()), signal(SignalKind::terminate())) else { return };
    tokio::spawn(async move {
        tokio::select! {
            _ = hangup.recv() => {
                off.off_now();
                tmuxpane::release_now();
                std::process::exit(129);
            }
            _ = terminate.recv() => {
                let _ = quit.send(());
                tokio::time::sleep(Duration::from_secs(3)).await;
                off.off_now();
                tmuxpane::release_now();
                std::process::exit(143);
            }
        }
    });
}

async fn run(
    terminal: &mut UiTerminal,
    app: &mut App,
    first: Notes,
    keylog: &mut keylog::KeyLog,
    keys: termkeys::KeyMode,
    mut quit: mpsc::UnboundedReceiver<()>,
    typed: Vec<KeyEvent>,
    mut prepped: mpsc::UnboundedReceiver<()>,
) -> Result<()> {
    let (key_tx, mut key_rx) = mpsc::channel::<Input>(64);
    let reader = KeyReader::spawn(key_tx, typed);
    // 연결이 끊기면 None. 다시 붙으면 새 채널로 바꾼다
    let mut notes: Option<Notes> = Some(first);
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    let mut ticks: u32 = 0;
    let mut retry = tokio::time::interval(Duration::from_secs(1));
    retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut cursor = CursorShape::Default;
    // 알림만으로 깬 그리기는 한 프레임에 한 번까지 (글을 흘리는 동안)
    let mut pacer = pace::Pacer::default();
    // 뒤에서 한 코어 호출의 답 (파일 후보, 권한 모드 바꾸기)
    let mut background = app.take_background();
    // 플러그인 작업(porchr.system)이 끝난 것
    let mut jobs = app.take_jobs();
    // 일들을 하고 루프가 할 일: 끝내기, 화면 넘기기(키든 마우스·타이머·알림·작업이든 같다), 그대로
    macro_rules! settle {
        ($effects:expr) => {
            match apply(terminal, app, $effects, &mut notes).await {
                After::Quit => return Ok(()),
                After::Away(away) => {
                    hand_over(terminal, app, &mut notes, &reader, keys, away).await?;
                    cursor = CursorShape::Default;
                }
                After::Continue => {}
            }
        };
    }
    loop {
        // 플러그인을 다시 읽었으면 새 Lua 상태의 작업을 받는다
        if app.take_reloaded() {
            jobs = app.take_jobs();
        }
        // 알림으로 깼고 앞 그리기에서 한 프레임이 지나지 않았다: 그리지 않고 다음 깨기를 기다린다 (그 프레임 끝에 깬다)
        if pacer.should_draw() {
            // 탭에 보이는 세션마다 구독 (window마다 다른 세션, porchr#52): 키·알림이 window의 buffer를 바꿨으면 그 세션을 받고 보이지 않게 된 것은 끊는다
            app.sync_visible().await;
            app.prepare_draw();
            // 모드·포커스가 바뀌었으면 플러그인에 알린다 (porchr.on_ui). 키·알림·세션 바꾸기·$EDITOR에서 돌아오기 뒤 모두
            // 이 한 곳이다. $EDITOR가 떠 있는 동안은 루프가 여기 오지 않는다
            let size = terminal.size().unwrap_or_default();
            let effects = app.fire_ui(ratatui::layout::Rect::new(0, 0, size.width, size.height));
            if !effects.is_empty() {
                match apply(terminal, app, effects, &mut notes).await {
                    After::Quit => return Ok(()),
                    After::Away(away) => {
                        hand_over(terminal, app, &mut notes, &reader, keys, away).await?;
                        cursor = CursorShape::Default;
                        continue;
                    }
                    After::Continue => {}
                }
            }
            refresh_tmux_clients(app);
            terminal.draw(|f| view::draw(f, &mut app.state))?;
            if app.state.shown_cursor() != cursor {
                cursor = app.state.shown_cursor();
                let style = match cursor {
                    CursorShape::Default => SetCursorStyle::DefaultUserShape,
                    CursorShape::Bar => SetCursorStyle::SteadyBar,
                    CursorShape::Block => SetCursorStyle::SteadyBlock,
                    CursorShape::Underline => SetCursorStyle::SteadyUnderScore,
                };
                let _ = execute!(std::io::stdout(), style);
            }
            pacer.drawn(std::time::Instant::now());
        }
        let deadline = app.deadline();
        let due = pacer.due();
        pacer.woke();
        tokio::select! {
            // 미룬 그리기
            _ = sleep_until(due), if due.is_some() => {}
            // which-key 창을 띄울 때, 플러그인 타이머, @ 경로 후보를 물을 때 등
            _ = sleep_until(deadline) => {
                let effects = app.on_deadline();
                settle!(effects);
            }
            Some(input) = key_rx.recv() => {
                let ev = match input {
                    Input::Term(ev) => ev,
                    Input::Clip(msg) => {
                        let out = app.on_clip(msg);
                        for l in &out.log {
                            keylog.line(l);
                        }
                        term_write(&out.write);
                        settle!(out.effects);
                        continue;
                    }
                };
                keylog.event(&ev, &app.state.focus);
                match ev {
                    TermEvent::Key(k) if k.kind != KeyEventKind::Release => {
                        let effects = app.handle_key(&k);
                        settle!(effects);
                    }
                    TermEvent::Mouse(m) => {
                        let effects = app.handle_mouse(&m);
                        settle!(effects);
                    }
                    TermEvent::Paste(text) => {
                        app.state.mouse_hold = false;
                        let effects = app.paste(&text, None);
                        settle!(effects);
                    }
                    // 크기가 바뀌면 칸의 픽셀 크기도 (그림 맞추기). tmux 안이면 다른 터미널에서 다시 붙었을 수 있다: 그림 자료를 다시 보낼지
                    // 붙은 클라이언트로 본다 (가상 놓기로 자료를 붙들어 두면 크기 바뀜에는 놓기만 다시 한다)
                    TermEvent::Resize(..) => {
                        note_cell_size();
                        note_tmux_clients(app);
                    }
                    TermEvent::FocusGained => {
                        note_tmux_clients(app);
                        let on = app.paste_events.focus(true, std::time::Instant::now());
                        term_write(&on);
                    }
                    TermEvent::FocusLost => {
                        // tmux 안 그림: 자료를 보내는 중에 창을 바꿨으면 끊겼을 수 있다
                        if let Ok(mut g) = app.state.gfx.lock() {
                            g.note_focus_out();
                        }
                        let off = app.paste_events.focus(false, std::time::Instant::now());
                        term_write(&off);
                    }
                    _ => {} // 다시 그린다
                }
            }
            n = recv_or_wait(&mut notes) => match n {
                Some(n) => {
                    let mut effects = app.on_notification(n);
                    // 흘러 들어오는 글 조각을 한 번에 모아 그린다
                    if let Some(rx) = notes.as_mut() {
                        while let Ok(n) = rx.try_recv() {
                            effects.extend(app.on_notification(n));
                        }
                    }
                    settle!(effects);
                    pacer.note(std::time::Instant::now());
                }
                None => {
                    notes = None;
                    app.state.connected = false;
                    // 끊기기 전 코어의 답으로 띄운 닫기 확인 창은 닫는다 (quit.rs)
                    app.state.drop_quit_confirm();
                    // 닫으려고 코어를 끄는 중이면 끊기는 것이 맞다: 알리지 않는다
                    if !app.state.quit_pending {
                        let hint = app.state.hint(keymap::Action::Reconnect, &t!("main.hint_reconnect"));
                        app.state.error(t!("main.disconnected", hint = hint));
                    }
                }
            },
            // 닫으려고 코어를 끄는 중이면 다시 붙지 않는다 (꺼지는 코어에 붙지 않게)
            _ = retry.tick(), if !app.state.connected && !app.state.quit_pending => {
                if let Ok(rx) = app.reconnect(false).await {
                    notes = Some(rx);
                }
            }
            Some(done) = recv_job(&mut jobs) => {
                let effects = app.on_job(done);
                settle!(effects);
            }
            Some(done) = background.recv() => {
                let effects = app.on_background(done);
                settle!(effects);
            }
            // 뒤에서 고친 그림(gfxprep.rs)·푼 그림(image_api.rs)이 다 됐다: 다시 그려 보낸다. 못 푼 그림은 알린다 (그 그림은 그리지 않는다)
            Some(()) = prepped.recv() => {
                for msg in image_api::take_failures() {
                    app.state.warn(msg);
                }
            }
            // SIGTERM (watch_signals)
            _ = quit.recv() => return Ok(()),
            _ = tick.tick() => {
                // tmux 안 그림: 2초마다 붙은 클라이언트 (보이는 창의 활성 패인이 아니면 다시 붙어도 포커스 알림이 없다)
                // 이름을 모르는 클라이언트가 막 붙었으면 0.5초마다 (tmux가 바깥 터미널 이름을 받기 전)
                ticks = ticks.wrapping_add(1);
                let soon = app.state.gfx.lock().is_ok_and(|mut g| g.recheck_soon());
                if ticks % 4 == 0 || soon {
                    note_tmux_clients(app);
                }
                app.tick();
                let s = app.clip_tick(std::time::Instant::now());
                term_write(&s);
            }
        }
    }
}

/// 일들을 한 뒤에 루프가 할 일
enum After {
    Continue,
    Quit,
    /// 화면과 키를 바깥 프로그램에 넘겨준다 ([`hand_over`])
    Away(Away),
}

/// 화면을 넘겨 무엇을 돌리나
enum Away {
    /// `$EDITOR`로 (입력창 글이나 파일)
    Edit(EditTarget),
    /// 에이전트 CLI의 로그인 (`porchr login --agent <에이전트>`)
    Login { agent: String },
}

/// `$EDITOR`로 무엇을 여나
enum EditTarget {
    /// 입력창 글 (임시 파일에 써서 열고, 끝나면 고친 글로 입력창을 바꾼다)
    Input,
    /// 파일 그대로 (흐름의 보고 파일). 0으로 끝나면 `then`
    File { path: std::path::PathBuf, then: Option<Effect> },
}

/// 일들을 차례로 한다
async fn apply(terminal: &mut UiTerminal, app: &mut App, effects: Vec<Effect>, notes: &mut Option<Notes>) -> After {
    let mut away = None;
    for e in effects {
        match app.run_effect(e).await {
            Flow::Continue => {}
            Flow::Quit => return After::Quit,
            Flow::Editor => away = Some(Away::Edit(EditTarget::Input)),
            Flow::EditFile { path, then } => away = Some(Away::Edit(EditTarget::File { path: path.into(), then })),
            Flow::Login { agent } => away = Some(Away::Login { agent }),
            Flow::Reconnect => {
                // 코어가 없으면 띄운다: 앞 코어가 꺼지는 중이면 그 끝을 60초까지 기다릴 수 있다. 기다리기 전에 알림을 그려 둔다
                app.state.notify(t!("main.reconnecting"));
                draw_now(terminal, app);
                match app.reconnect(true).await {
                    Ok(rx) => *notes = Some(rx),
                    Err(e) => app.state.error(t!("main.reconnect_failed", error = format!("{e:#}"))),
                }
            }
            Flow::Reload => reload_plugins(app).await,
        }
    }
    match away {
        Some(a) => After::Away(a),
        None => After::Continue,
    }
}

async fn hand_over(
    terminal: &mut UiTerminal,
    app: &mut App,
    notes: &mut Option<Notes>,
    reader: &KeyReader,
    keys: termkeys::KeyMode,
    away: Away,
) -> Result<()> {
    match away {
        Away::Edit(target) => external_editor(terminal, app, notes, reader, keys, target).await,
        Away::Login { agent } => agent_login(terminal, app, notes, reader, keys, agent).await,
    }
}

/// 화면과 키 읽기를 바깥 프로그램(`$EDITOR`, 로그인)에 넘겨준다: 키 읽기를 멈추고, 그림을 지우고(바깥 화면에 남지 않게. 돌아오면
/// 화면을 지우고 다시 보낸다), 붙여넣기 이벤트(바깥 프로그램의 Cmd+V가 이벤트로 바뀌지 않게)·키 모드·포커스 알림·마우스를 끄고 대체 화면을
/// 나간다. 그때의 터미널 모드(cooked)와 포커스 알림을 껐나를 돌려준다 ([`take_screen_back`]에 넘긴다)
async fn leave_screen(app: &mut App, reader: &KeyReader, keys: termkeys::KeyMode) -> Handed {
    reader.pause().await;
    // 바깥 프로그램이 도는 동안은 Ctrl+h/j/k/l을 tmux가 맡는다 (그 프로그램이 nvim이면 그것이 표시를 둔다)
    app.pane_mark.release(&tmuxpane::RealTmux);
    leave_images(&app.state.gfx);
    let off = app.paste_events.suspend();
    term_write(&off);
    let mut out = std::io::stdout();
    let _ = execute!(out, keys.disable(), DisableBracketedPaste, SetCursorStyle::DefaultUserShape);
    let focus = focus_reporting(app);
    if focus {
        let _ = execute!(out, event::DisableFocusChange);
    }
    mouse_mode(false);
    ratatui::restore();
    Handed { focus, mode: TermMode::now() }
}

/// 화면을 넘길 때 기억한 것
struct Handed {
    focus: bool,
    mode: TermMode,
}

/// 터미널 모드(termios). 바깥 프로그램이 raw 모드·글 안 보이기 등으로 두고 끝나도(Ctrl+C로 끊긴 프롬프트 등) 넘길 때의 것으로
/// 되돌린다: 그대로 두면 돌아가기 안내의 Enter를 못 읽거나, 그 모드가 porchr-ui가 끝날 때 되돌릴 모드가 된다
struct TermMode(Option<libc::termios>);

impl TermMode {
    fn now() -> Self {
        let mut t = std::mem::MaybeUninit::<libc::termios>::uninit();
        // SAFETY: tcgetattr가 0을 돌려주면 t를 다 채웠다
        let ok = unsafe { libc::tcgetattr(libc::STDIN_FILENO, t.as_mut_ptr()) } == 0;
        Self(ok.then(|| unsafe { t.assume_init() }))
    }

    fn restore(&self) {
        if let Some(t) = &self.0 {
            // SAFETY: tcgetattr로 받은 termios를 그대로 돌려준다
            unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, t) };
        }
    }
}

/// [`leave_screen`]을 되돌린다
fn take_screen_back(terminal: &mut UiTerminal, app: &mut App, reader: &KeyReader, keys: termkeys::KeyMode, handed: &Handed) -> Result<()> {
    let mut out = std::io::stdout();
    // raw 모드는 지금 모드를 기억했다가 끝날 때 되돌리니 넘길 때의 모드로 먼저 돌린다
    handed.mode.restore();
    ratatui::crossterm::terminal::enable_raw_mode()?;
    execute!(out, ratatui::crossterm::terminal::EnterAlternateScreen, EnableBracketedPaste)?;
    let _ = execute!(out, keys.enable());
    if handed.focus {
        let _ = execute!(out, event::EnableFocusChange);
    }
    mouse_mode(app.mouse_wanted());
    let on = app.paste_events.resume();
    term_write(&on);
    terminal.clear()?;
    reader.resume();
    app.pane_mark.reclaim(&tmuxpane::RealTmux);
    Ok(())
}

/// 바깥 프로그램을 기다리는 동안에도 코어 알림은 받아 상태에 넣는다 (그리지는 않는다). 알림이 만든 일은 `later`에 모은다
async fn wait_with_notes<T>(
    fut: impl std::future::Future<Output = T>,
    app: &mut App,
    notes: &mut Option<Notes>,
    later: &mut Vec<Effect>,
) -> T {
    tokio::pin!(fut);
    loop {
        tokio::select! {
            v = &mut fut => return v,
            n = recv_or_wait(notes) => match n {
                Some(n) => {
                    for e in app.on_notification(n) {
                        match e {
                            // 에이전트의 화면 청의 답은 미루지 않는다: 코어가 3초만 기다린다 (화면은 이미 바꿨다)
                            Effect::RespondUi(p) => app.respond_ui(p),
                            e => later.push(e),
                        }
                    }
                }
                None => {
                    *notes = None;
                    app.state.connected = false;
                    app.state.drop_quit_confirm();
                }
            },
        }
    }
}

/// `system(3)`처럼 바깥 프로그램을 기다리는 동안 porchr-ui는 SIGINT·SIGQUIT를 무시한다: 화면을 넘긴 동안 터미널은 cooked 모드라
/// Ctrl+C·Ctrl+\가 같은 프로세스 그룹의 porchr-ui에도 간다 (로그인을 그만두려던 Ctrl+C가 porchr-ui를 끄지 않게). 자식을 띄운 뒤에 걸어야
/// 자식은 기본 처리를 그대로 가진다. 놓으면 앞 처리로 되돌린다
struct IgnoreInterrupts {
    int: libc::sighandler_t,
    quit: libc::sighandler_t,
}

impl IgnoreInterrupts {
    fn now() -> Self {
        unsafe { Self { int: libc::signal(libc::SIGINT, libc::SIG_IGN), quit: libc::signal(libc::SIGQUIT, libc::SIG_IGN) } }
    }
}

impl Drop for IgnoreInterrupts {
    fn drop(&mut self) {
        unsafe {
            libc::signal(libc::SIGINT, self.int);
            libc::signal(libc::SIGQUIT, self.quit);
        }
    }
}

/// 에이전트 CLI의 로그인 (`agent.login`). Claude Code는 `claude -p` 안에서 `/login`을 막으니 화면과 키를 넘겨 `porchr login --agent
/// <에이전트>`를 돌린다 (그 명령이 같은 터미널에서 Claude Code의 `claude auth login`을 띄운다. 로그인은 Claude Code의 것이고 porchr-ui는
/// 띄우기만 한다). 끝나면 그 프로그램이 쓴 글을 읽을 수 있게 Enter를 기다렸다가(vim `:!`처럼) 화면을 되찾고, 0이 아니면 알린다.
/// 그동안 코어 알림은 계속 받는다
async fn agent_login(
    terminal: &mut UiTerminal,
    app: &mut App,
    notes: &mut Option<Notes>,
    reader: &KeyReader,
    keys: termkeys::KeyMode,
    agent: String,
) -> Result<()> {
    use std::io::Write;
    let bin = porchr_client::porchr_bin();
    let handed = leave_screen(app, reader, keys).await;
    let mut later = vec![];
    let status = match tokio::process::Command::new(&bin).arg("login").arg("--agent").arg(&agent).kill_on_drop(true).spawn() {
        Ok(mut child) => {
            let _quiet = IgnoreInterrupts::now();
            let status = wait_with_notes(child.wait(), app, notes, &mut later).await;
            // 넘길 때의 모드로 (Enter를 읽게), 로그인이 도는 동안 눌러 남은 키는 버린다 (안내를 바로 지나치지 않게)
            handed.mode.restore();
            // SAFETY: 표준 입력의 읽지 않은 글을 버리기만 한다
            unsafe { libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH) };
            let mut out = std::io::stdout();
            let _ = write!(out, "\n{}", t!("main.login_back"));
            let _ = out.flush();
            let enter = tokio::task::spawn_blocking(|| std::io::stdin().read_line(&mut String::new()));
            let _ = wait_with_notes(enter, app, notes, &mut later).await;
            Some(status)
        }
        Err(e) => {
            app.state.error(t!("main.login_start_failed", bin = bin.display(), error = e));
            None
        }
    };
    take_screen_back(terminal, app, reader, keys, &handed)?;
    match status {
        Some(Err(e)) => app.state.error(t!("main.login_wait_failed", bin = bin.display(), error = e)),
        Some(Ok(s)) if !s.success() => match s.code() {
            Some(c) => app.state.warn(t!("main.login_exit_code", code = c)),
            None => app.state.warn(t!("main.login_signal")),
        },
        _ => {}
    }
    // 로그인이 도는 동안 생긴 일 (다른 곳에서 지운 세션 등)
    let _ = apply(terminal, app, later, notes).await;
    Ok(())
}

/// 입력창 글을 `$EDITOR`로 편집한다 (editor.rs). 화면을 에디터에 넘겨주고(키 읽기도 멈춘다), 끝나면 되찾는다.
/// 그동안 코어 알림은 계속 받아 상태에 넣는다 (그리지는 않는다. 새 답 대기는 `[ui] notify` 알림으로 알린다).
/// 파일이면(흐름의 보고 파일) 그 파일을 그대로 열고, 0으로 끝나면 딸린 일(흐름의 문에 "고쳐서 승인")을 한다
async fn external_editor(
    terminal: &mut UiTerminal,
    app: &mut App,
    notes: &mut Option<Notes>,
    reader: &KeyReader,
    keys: termkeys::KeyMode,
    target: EditTarget,
) -> Result<()> {
    let editor = editor::command();
    let (path, then) = match target {
        EditTarget::Input => {
            let path = editor::temp_path(&app.state.session_id);
            if let Err(e) = std::fs::write(&path, app.state.input.text()) {
                app.state.error(t!("main.temp_write_failed", path = path.display(), error = e));
                return Ok(());
            }
            (path, None)
        }
        EditTarget::File { path, then } => {
            if !path.is_file() {
                app.state.error(t!("main.edit_file_missing", path = path.display()));
                return Ok(());
            }
            (path, Some(then))
        }
    };
    let handed = leave_screen(app, reader, keys).await;
    let status = match editor::shell_command(&editor, &path).kill_on_drop(true).spawn() {
        Ok(mut child) => {
            let mut later = vec![];
            let status = wait_with_notes(child.wait(), app, notes, &mut later).await;
            Some((status, later))
        }
        Err(e) => {
            app.state.error(t!("main.editor_start_failed", editor = editor, error = e));
            None
        }
    };
    take_screen_back(terminal, app, reader, keys, &handed)?;
    let Some((status, later)) = status else {
        // 에디터를 띄우지 못했다: 입력창 글을 담은 임시 파일은 지운다 (파일 그대로 연 것은 지우지 않는다)
        if then.is_none() {
            let _ = std::fs::remove_file(&path);
        }
        return Ok(());
    };
    // 파일 그대로 연 것: 읽지도 지우지도 않는다. 0으로 끝났을 때만 딸린 일 (`:cq`면 흐름의 문은 그대로 기다린다)
    if let Some(then) = then {
        // 딸린 일(흐름의 문에 답)은 에디터가 떠 있는 동안 받은 알림이 만든 일보다 먼저: 그 일이 세션을 바꾸면 답이 다른 세션으로 간다
        let mut effects = vec![];
        match status {
            Err(e) => app.state.error(t!("main.editor_wait_failed", editor = editor, error = e)),
            Ok(s) if !s.success() => {
                let more = if then.is_some() { t!("main.edit_file_gate_waits") } else { "".into() };
                app.state.warn(t!("main.edit_file_kept", why = editor::failed_file(&editor, s.code()), more = more));
            }
            Ok(_) => effects.extend(then),
        }
        effects.extend(later);
        // 고친 글로 흐름 보기의 미리 보기(화면 플러그인: on_ui("flows"))·문 답 창의 보고를 다시 읽는다
        app.state.report_edits += 1;
        app.state.refresh_gate_file();
        let _ = apply(terminal, app, effects, notes).await;
        return Ok(());
    }
    let text = std::fs::read_to_string(&path);
    let _ = std::fs::remove_file(&path);
    match (status, text) {
        (Err(e), _) => app.state.error(t!("main.editor_wait_failed", editor = editor, error = e)),
        (Ok(s), _) if !s.success() => app.state.warn(editor::failed(&editor, s.code())),
        (Ok(_), Ok(t)) => app.state.set_input_from_editor(editor::finish(t)),
        (Ok(_), Err(e)) => app.state.error(t!("main.edited_read_failed", path = path.display(), error = e)),
    }
    // 에디터가 도는 동안 생긴 일 (다른 곳에서 지운 세션 등)
    let _ = apply(terminal, app, later, notes).await;
    Ok(())
}

/// 때가 있으면 그때까지, 없으면 영영 기다린다
async fn sleep_until(t: Option<std::time::Instant>) {
    match t {
        Some(t) => tokio::time::sleep_until(tokio::time::Instant::from_std(t)).await,
        None => std::future::pending().await,
    }
}

/// 플러그인이 있으면 다음 끝난 작업, 없으면 영영 기다린다
async fn recv_job(rx: &mut Option<tokio::sync::mpsc::UnboundedReceiver<jobs::JobDone>>) -> Option<jobs::JobDone> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

/// 채널이 있으면 다음 알림(닫히면 None), 없으면 영영 기다린다
async fn recv_or_wait(rx: &mut Option<Notes>) -> Option<Notification> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

/// 단위 시험은 모두 한국어 글을 맞댄다. 시험 바이너리가 시작할 때 한 번 못 박는다:
/// 시험마다 부르면 먼저 도는 시험이 영어를 볼 수 있다. 영어 글은 화면 시험(`tests/ui_tmux.sh`)의 영어 장면이 본다
#[cfg(test)]
#[ctor::ctor(unsafe)]
fn pin_korean() {
    porchr_client::lang::pin(porchr_client::lang::Lang::Ko);
}

#[cfg(test)]
mod tests {
    use super::*;

    porchr_client::i18n_check_tests!();

    fn parse(args: &[&str]) -> Result<Args, clap::Error> {
        Args::try_parse_from(std::iter::once("porchr-ui").chain(args.iter().copied()))
    }

    /// 화면을 에디터·로그인에 넘긴 동안에도 에이전트의 화면 청에는 바로 답한다 (코어는 3초만 기다린다). 다른 일은 돌아온 뒤로 미룬다
    #[tokio::test(flavor = "multi_thread")]
    async fn screen_requests_are_answered_while_another_program_has_the_screen() {
        use porchr_proto::rpc::notify;
        let dir = crate::testdir::TestDir::new("ui-respond-in-editor");
        let (mut app, seen) = crate::quit::tests::fake_core(&dir, |_, _| serde_json::json!({ "result": {} }));
        app.state = state::UiState::new("s1".into(), "/".into(), None);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let note = |method: &str, params| Notification { jsonrpc: "2.0".into(), method: method.into(), params };
        tx.send(note(notify::CHANGES_MISSED, serde_json::json!({ "missed": 1 }))).unwrap();
        tx.send(note(notify::UI_REQUESTED, serde_json::json!({ "requestId": "u1", "sessionId": "s1", "kind": "view" }))).unwrap();
        // "에디터"는 답이 간 것을 본 뒤에야 끝난다
        let editor = async {
            while !seen.lock().unwrap().iter().any(|m| m == "ui.respond") {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        };
        let (mut notes, mut later) = (Some(rx), vec![]);
        tokio::time::timeout(std::time::Duration::from_secs(5), wait_with_notes(editor, &mut app, &mut notes, &mut later)).await.expect("에디터가 끝나기 전에 답한다");
        assert_eq!(later, vec![Effect::ReloadLists]);
    }

    #[test]
    fn seq_needs_a_session_given_either_way() {
        let a = parse(&["abcd", "--seq", "12"]).unwrap();
        assert_eq!((a.target().unwrap(), a.seq), (Some("abcd".into()), Some(12)), "앞 인자");
        let a = parse(&["--session", "abcd", "--seq", "12"]).unwrap();
        assert_eq!((a.target().unwrap(), a.seq), (Some("abcd".into()), Some(12)), "--session");
        assert!(parse(&["abcd", "--session", "efgh"]).is_err(), "둘 다 주면 안 된다");
        let a = parse(&["--seq", "12"]).unwrap();
        let e = a.target().unwrap_err().to_string();
        assert!(e.contains("--seq") && e.contains("porchr ui <id> --seq <n>"), "{e}");
        assert!(parse(&["abcd", "--seq", "x"]).is_err(), "seq는 숫자");
        let a = parse(&[]).unwrap();
        assert_eq!(a.target().unwrap(), None, "아무것도 없으면 새 세션");
    }
}
