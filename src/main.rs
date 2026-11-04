//! porchr-ui: porchr 코어에 붙는 UI 클라이언트이자 플러그인 플랫폼 (ADR-0001, ADR-0011).
//! 코어에 붙는 클라이언트일 뿐이라, 꺼도 에이전트는 계속 돈다. 코어와는 공개 프로토콜(`porchr-proto`)만 쓴다 (ADR-0012).
//! 설계: porchr-meta/docs/p1-plan.md, ADR-0007(Lua 플러그인), ADR-0014(이벤트 모양), ADR-0015(화면)

mod app;
mod ask;
mod body;
mod clipboard;
mod describe;
mod discover;
mod edit;
mod input;
mod keylog;
mod keymap;
mod markdown;
mod model;
mod overlay;
mod plugin;
mod sessions;
mod tree;
mod state;
mod ui_config;
mod view;
mod wrap;

use anyhow::{Context, Result};
use app::{short_id, App, Flow};
use clap::Parser;
use plugin::PluginHost;
use porchr_client::mux::MuxClient;
use porchr_client::paths::Paths;
use porchr_proto::rpc::Notification;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, EnableBracketedPaste, Event as TermEvent, KeyEventKind, KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::supports_keyboard_enhancement;
use ratatui::DefaultTerminal;
use state::{CursorShape, Effect};
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Parser)]
#[command(name = "porchr-ui", version, about = "porchr UI: 코어에 붙어 에이전트 세션 하나를 보여 준다")]
struct Args {
    /// 붙을 세션 id (겹치지 않으면 앞 4글자 이상). 없으면 --cwd에 새 세션을 만든다
    session: Option<String>,
    /// 새 세션의 작업 폴더
    #[arg(long, default_value = ".")]
    cwd: PathBuf,
    /// 새 세션의 권한 모드 (ADR-0009). 안 주면 porchr 설정, 그것도 없으면 Claude settings.json
    #[arg(long)]
    permission_mode: Option<String>,
    /// Lua 플러그인 (폴더나 .lua 파일, 여러 번 줄 수 있다). 주면 기본 플러그인(porchr-nvim)은 켜지 않는다.
    /// 설정 파일의 [ui] plugins가 있으면 그 뒤에 읽는다
    #[arg(long, conflicts_with = "no_plugins")]
    plugin: Vec<PathBuf>,
    /// 플러그인을 하나도 읽지 않는다 (내장 키맵만)
    #[arg(long)]
    no_plugins: bool,
    /// 입력창을 켜 둘지 (show/hide). 안 주면 설정의 [ui] input, 그것도 없으면 show
    #[arg(long, value_parser = ["show", "hide"])]
    input: Option<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let paths = Paths::from_env()?;
    let (client, notes) = MuxClient::connect(&paths, true).await?;
    // 세션을 만들거나 붙기 전에 프로토콜 버전부터 본다. 맞지 않아도 알리고 계속 돈다 (ADR-0012)
    let compat = App::hello(&client).await;
    let session = match args.session {
        Some(s) => s,
        None => {
            let cwd = std::fs::canonicalize(&args.cwd).with_context(|| format!("폴더가 없다: {}", args.cwd.display()))?;
            App::create(&client, &cwd.to_string_lossy(), args.permission_mode.clone()).await?
        }
    };
    // 구독이 줄여 쓴 id를 풀어 준다. 지난 이벤트는 알림 채널에 쌓여 있다가 루프에서 그려진다
    let sub = App::subscribe(&client, &session).await?;
    let all = App::session_list(&client).await?;
    let info = all.iter().find(|i| i.session_id == sub.session_id).cloned().ok_or_else(|| anyhow::anyhow!("세션이 없다: {}", sub.session_id))?;
    // 플러그인: 찾지 못하거나 읽지 못하면 내장 키맵으로 돌고 이유를 알린다 (ADR-0007, ADR-0011)
    let found = discover::discover(&discover::Request {
        no_plugins: args.no_plugins,
        cli: &args.plugin,
        config: &paths.config,
        plugins_dir: &paths.plugins_dir(),
    });
    let mut notices = found.notices;
    let plugin = if found.plugins.is_empty() {
        None
    } else {
        match PluginHost::load(&found.plugins) {
            Ok(p) => Some(p),
            Err(e) => {
                notices.push(format!("플러그인을 읽지 못해 기본 키맵으로 돈다: {e:#}"));
                None
            }
        }
    };
    let mut app = App::new(client, paths.clone(), &info, all, args.permission_mode, plugin);
    // 알림은 하나만 보인다. 중요한 것(버전 경고)이 마지막에 남게 한다
    for n in notices {
        app.state.notify(n);
    }
    app.set_compat(compat);
    // 입력창: --input이 먼저, 그다음 설정 [ui] input, 기본은 켜 둔다
    let shown = match args.input.as_deref() {
        Some(v) => ui_config::parse_input(Some(v)).ok().flatten(),
        None => ui_config::input_shown(&paths.config).unwrap_or_else(|e| {
            app.state.notify(format!("입력창 설정을 읽지 못해 켜 둔다: {e:#}"));
            None
        }),
    };
    app.set_input_shown(shown.unwrap_or(true));

    let mut terminal = ratatui::init();
    let mut out = std::io::stdout();
    let _ = execute!(out, EnableBracketedPaste);
    // Shift+Enter를 구별하려면 키보드 확장(kitty 프로토콜)이 필요하다. 안 되는 터미널이면 Alt+Enter를 쓴다
    let enhanced = matches!(supports_keyboard_enhancement(), Ok(true));
    if enhanced {
        let _ = execute!(out, PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES));
    }
    let (mut keylog, keylog_err) = keylog::KeyLog::from_env();
    if let Some(e) = keylog_err {
        app.state.notify(e);
    }
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    keylog.line(&format!(
        "start enhanced={enhanced} TERM={} TERM_PROGRAM={} TMUX={}",
        env("TERM"),
        env("TERM_PROGRAM"),
        !env("TMUX").is_empty()
    ));
    let result = run(&mut terminal, &mut app, notes, &mut keylog).await;
    if enhanced {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    let _ = execute!(out, SetCursorStyle::DefaultUserShape);
    let _ = execute!(out, DisableBracketedPaste);
    ratatui::restore();
    if result.is_ok() {
        let id = short_id(&app.state.session_id);
        println!("porchr-ui를 닫았다. 세션 {id}의 에이전트는 코어에서 계속 돈다 (다시 보기: porchr ui {id})");
    }
    result
}

async fn run(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    first: mpsc::Receiver<Notification>,
    keylog: &mut keylog::KeyLog,
) -> Result<()> {
    let (key_tx, mut key_rx) = mpsc::channel::<TermEvent>(64);
    std::thread::spawn(move || {
        while let Ok(ev) = event::read() {
            if key_tx.blocking_send(ev).is_err() {
                break;
            }
        }
    });
    // 연결이 끊기면 None. 다시 붙으면 새 채널로 바꾼다
    let mut notes: Option<mpsc::Receiver<Notification>> = Some(first);
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    let mut retry = tokio::time::interval(Duration::from_secs(1));
    retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut cursor = CursorShape::Default;
    loop {
        app.prepare_draw();
        terminal.draw(|f| view::draw(f, &mut app.state))?;
        if app.state.cursor_shape != cursor {
            cursor = app.state.cursor_shape;
            let style = match cursor {
                CursorShape::Default => SetCursorStyle::DefaultUserShape,
                CursorShape::Bar => SetCursorStyle::SteadyBar,
                CursorShape::Block => SetCursorStyle::SteadyBlock,
            };
            let _ = execute!(std::io::stdout(), style);
        }
        let deadline = app.deadline();
        tokio::select! {
            // which-key 창을 띄울 때
            _ = sleep_until(deadline) => app.on_deadline(),
            Some(ev) = key_rx.recv() => {
                keylog.event(&ev, &app.state.focus);
                match ev {
                    TermEvent::Key(k) if k.kind != KeyEventKind::Release => {
                        let effects = app.handle_key(&k);
                        if apply(app, effects, &mut notes).await {
                            return Ok(());
                        }
                    }
                    TermEvent::Paste(text) => {
                        if !app.state.ask_paste(&text) && app.state.focus == keymap::Focus::Input {
                            app.state.paste(&text);
                        }
                    }
                    _ => {} // 크기 바뀜 등: 다시 그린다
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
                    if apply(app, effects, &mut notes).await {
                        return Ok(());
                    }
                }
                None => {
                    notes = None;
                    app.state.connected = false;
                    let hint = app.state.hint(keymap::Action::Reconnect, "코어를 띄우고 붙기");
                    app.state.notify(format!("코어와 연결이 끊겼다. 1초마다 다시 붙어 본다{hint}"));
                }
            },
            _ = retry.tick(), if !app.state.connected => {
                if let Ok(rx) = app.reconnect(false).await {
                    notes = Some(rx);
                }
            }
            _ = tick.tick() => app.state.tick(),
        }
    }
}

/// 일들을 차례로 한다. 나가야 하면 true
async fn apply(app: &mut App, effects: Vec<Effect>, notes: &mut Option<mpsc::Receiver<Notification>>) -> bool {
    for e in effects {
        match app.run_effect(e).await {
            Flow::Continue => {}
            Flow::Quit => return true,
            Flow::Reconnect => match app.reconnect(true).await {
                Ok(rx) => *notes = Some(rx),
                Err(e) => app.state.notify(format!("다시 붙지 못했다: {e:#}")),
            },
        }
    }
    false
}

/// 때가 있으면 그때까지, 없으면 영영 기다린다
async fn sleep_until(t: Option<std::time::Instant>) {
    match t {
        Some(t) => tokio::time::sleep_until(tokio::time::Instant::from_std(t)).await,
        None => std::future::pending().await,
    }
}

/// 채널이 있으면 다음 알림(닫히면 None), 없으면 영영 기다린다
async fn recv_or_wait(rx: &mut Option<mpsc::Receiver<Notification>>) -> Option<Notification> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}
