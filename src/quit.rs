//! porchr-ui를 닫을 때 코어가 할 일 (porchr#58, 코어 설정 `[core] on_ui_quit`).
//!
//! - 닫기 전에 코어에 묻는다 (`core.on_ui_quit`, app.rs): 이 porchr-ui가 닫히면 코어가 무엇을 하나. porchr-ui가 띄운 코어에서 마지막
//!   porchr-ui일 때만 `drain`·`stop`·`keep`이고, 다른 porchr-ui가 붙어 있거나 사용자가 띄운 코어면 `none`. 옛 코어(그런 메서드가 없다)·
//!   오류·끊김이면 묻지 않은 것처럼 그냥 닫는다
//! - `stop`: porchr-ui가 코어도 끈다 (`core.shutdown`). 도는 턴이 있을 때만 확인 창(kind `quit`)으로 묻고, 아니오면 닫지 않는다
//! - `drain`: 하던 일을 마치면 코어가 스스로 꺼진다 (코어가 마지막 porchr-ui 연결이 닫힌 것을 보고 한다). `keep`: 코어를 남긴다
//! - 닫은 뒤 터미널에 남기는 줄 ([`closing_lines`]): 코어가 아직 돌면 그 까닭·남은 턴 수·지금 끄는 명령 `porchr stop`
//! - SIGHUP·SIGTERM으로 닫힐 때는 묻지 않는다: 코어는 연결이 끊긴 것을 보고 `drain`처럼 한다

use crate::overlay::Confirm;
use crate::state::{Effect, UiState};
use porchr_proto::rpc::{OnUiQuitResult, UiQuitAction};

/// 확인 창에 이름을 보이는 턴 중 세션 수 (넘으면 "외 N개")
const NAMES_MAX: usize = 5;

/// 닫기 전에 코어의 답으로 정한 다음 일
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuitStep {
    /// 바로 닫는다
    Close,
    /// 코어를 끈 뒤 닫는다 (`core.shutdown`)
    Shutdown,
    /// 확인 창을 띄웠다: 닫지 않고 그대로 돈다 (예면 [`Effect::QuitStop`])
    Asked,
}

/// 닫은 뒤 터미널에 남길 것 ([`closing_lines`])
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum QuitNote {
    /// 코어에 묻지 않았다(끊겼다, 옛 코어, 신호로 닫혔다)·코어와 상관없다(`none`): 전처럼 세션 줄만
    #[default]
    Plain,
    /// 코어를 남긴다 (`keep`). `turns`: 도는 턴 수
    Keep { turns: u32 },
    /// 하던 일을 마치면 코어가 꺼진다 (`drain`, 기다릴 일이 있다). `running`: 답을 기다리지 않는 도는 턴 수, `waiting`: 답을 기다리는 턴 수
    /// (기다리지 않는다: 코어가 꺼질 때 멈춘다)
    Drain { running: u32, waiting: u32 },
    /// 기다릴 일이 없어 코어가 바로 꺼진다 (`drain`). `waiting`: 같이 멈추는 답을 기다리는 턴 수
    DrainNow { waiting: u32 },
    /// 코어도 껐다 (`stop`). `slow`: 기다려도 코어가 아직 꺼지지 않았다 (main.rs가 소켓으로 본다)
    Stopped { slow: bool },
    /// 코어를 끄지 못했다 (`core.shutdown` 오류)
    StopFailed(String),
}

impl UiState {
    /// 닫기 전에 물은 코어의 답(`core.on_ui_quit`, 묻지 못했으면 None)으로 정한다: 닫은 뒤 남길 것을 적고 다음 일을 돌려준다.
    /// `stop`이고 도는 턴이 있으면 확인 창을 띄운다
    pub(crate) fn quit_asked(&mut self, r: Option<&OnUiQuitResult>) -> QuitStep {
        let Some(r) = r else {
            self.quit_note = QuitNote::Plain;
            return QuitStep::Close;
        };
        let running = r.turns.saturating_sub(r.waiting);
        match r.action {
            UiQuitAction::Stop if r.turns > 0 => {
                self.open_confirm(self.quit_confirm(r));
                QuitStep::Asked
            }
            UiQuitAction::Stop => QuitStep::Shutdown,
            UiQuitAction::Drain if r.busy => {
                self.quit_note = QuitNote::Drain { running, waiting: r.waiting };
                QuitStep::Close
            }
            UiQuitAction::Drain => {
                self.quit_note = QuitNote::DrainNow { waiting: r.waiting };
                QuitStep::Close
            }
            UiQuitAction::Keep => {
                self.quit_note = QuitNote::Keep { turns: r.turns };
                QuitStep::Close
            }
            UiQuitAction::Unaffected | UiQuitAction::Unknown => {
                self.quit_note = QuitNote::Plain;
                QuitStep::Close
            }
        }
    }

    /// `stop`인데 도는 턴이 있다: 코어도 같이 꺼져 하던 일이 멈춘다고 묻는 창. 턴 중인 세션 이름은 세션 목록에서
    fn quit_confirm(&self, r: &OnUiQuitResult) -> Confirm {
        let turns = if r.waiting > 0 { t!("quit.turns_waiting", n = r.turns, waiting = r.waiting) } else { t!("quit.turns", n = r.turns) };
        let mut lines = vec![t!("quit.stop_note", turns = turns).into_owned()];
        let busy: Vec<String> = self.sessions.list.iter().filter(|i| i.state.in_turn()).map(crate::sessions::label).collect();
        for name in busy.iter().take(NAMES_MAX) {
            lines.push(format!("· {name}"));
        }
        if busy.len() > NAMES_MAX {
            lines.push(t!("quit.more", n = busy.len() - NAMES_MAX).into_owned());
        }
        lines.push(String::new());
        lines.push(t!("quit.stop_after").into_owned());
        Confirm {
            kind: "quit",
            title: t!("quit.title").into_owned(),
            lines,
            yes: vec![Effect::QuitStop],
            hint: Some(t!("quit.hint").into_owned()),
            ..Default::default()
        }
    }
}

/// 닫은 뒤 터미널에 남길 줄. `session`: 보던 세션 (welcome이면 None: 세션 줄이 없다)
pub(crate) fn closing_lines(note: &QuitNote, session: Option<&str>) -> Vec<String> {
    let mut out = vec![];
    // 세션 줄: 코어가 남으면 전처럼 "에이전트는 코어에서 계속 돈다", 코어가 꺼지면 다시 보는 명령만
    if let Some(id) = session {
        let line = match note {
            QuitNote::Plain | QuitNote::Keep { .. } | QuitNote::StopFailed(_) => t!("main.closed", id = id),
            QuitNote::Drain { .. } | QuitNote::DrainNow { .. } => t!("quit.closed_reopen", id = id),
            QuitNote::Stopped { .. } => t!("quit.stopped_session", id = id),
        };
        out.push(line.into_owned());
    }
    match note {
        QuitNote::Plain => {}
        QuitNote::Keep { turns } => out.push(t!("quit.keep", turns = running_part(*turns)).into_owned()),
        QuitNote::Drain { running, waiting } => {
            out.push(t!("quit.drain", turns = running_part(*running)).into_owned());
            if *waiting > 0 {
                out.push(t!("quit.drain_waiting", n = waiting).into_owned());
            }
        }
        QuitNote::DrainNow { waiting } => {
            if *waiting > 0 {
                out.push(t!("quit.drain_now_waiting", n = waiting).into_owned());
            }
        }
        QuitNote::Stopped { slow } => {
            if session.is_none() {
                out.push(t!("quit.stopped").into_owned());
            }
            if *slow {
                out.push(t!("quit.stop_slow").into_owned());
            }
        }
        QuitNote::StopFailed(e) => out.push(t!("quit.stop_failed", error = e).into_owned()),
    }
    out
}

/// " (도는 턴 N개)", 0이면 빈 글
fn running_part(n: u32) -> String {
    if n == 0 {
        String::new()
    } else {
        t!("quit.running", n = n).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::ConfirmOutcome;
    use crate::sessions::tests::info;
    use porchr_proto::{SessionInfo, SessionState};

    fn st(list: Vec<SessionInfo>) -> UiState {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut s = UiState::new("s".into(), "/".into(), None);
        s.sessions.set_all(list);
        s
    }

    fn res(action: UiQuitAction, turns: u32, waiting: u32, busy: bool) -> OnUiQuitResult {
        OnUiQuitResult { action, turns, waiting, busy, started_by_ui: true, ui_clients: 1, draining: false }
    }

    /// 묻지 못했으면(옛 코어·오류·끊김)·코어와 상관없으면 그냥 닫고 전처럼 세션 줄만
    #[test]
    fn plain_when_not_asked_or_unaffected() {
        let mut s = st(vec![info("s", SessionState::Running, 1, 1)]);
        assert_eq!(s.quit_asked(None), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::Plain);
        for a in [UiQuitAction::Unaffected, UiQuitAction::Unknown] {
            assert_eq!(s.quit_asked(Some(&res(a, 2, 0, true))), QuitStep::Close);
            assert_eq!(s.quit_note, QuitNote::Plain);
        }
        assert!(s.confirm.is_none());
        assert_eq!(closing_lines(&QuitNote::Plain, Some("abcd1234")), vec!["porchr-ui를 닫았다. 세션 abcd1234의 에이전트는 코어에서 계속 돈다 (다시 보기: porchr ui abcd1234)"]);
        assert!(closing_lines(&QuitNote::Plain, None).is_empty(), "welcome이면 줄이 없다");
    }

    /// stop: 도는 턴이 없으면 묻지 않고 코어를 끈다, 있으면 묻는다 (예면 끄고 닫기, 아니오면 아무것도)
    #[test]
    fn stop_asks_only_with_turns() {
        let mut s = st(vec![
            info("s", SessionState::Running, 1, 1),
            SessionInfo { title: Some("두번째".into()), ..info("w", SessionState::AwaitingPermission, 2, 2) },
            info("i", SessionState::Idle, 3, 3),
        ]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 0, 0, false))), QuitStep::Shutdown);
        assert!(s.confirm.is_none());
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 2, 1, true))), QuitStep::Asked);
        let c = s.confirm.as_ref().expect("확인 창");
        assert_eq!((c.kind, c.title.as_str(), c.yes.clone()), ("quit", " porchr-ui 닫기: 코어도 끈다 ", vec![Effect::QuitStop]));
        assert_eq!(
            c.lines,
            vec![
                "코어도 같이 꺼져 하던 일이 멈춘다: 도는 턴 2개 (답을 기다리는 턴 1개)",
                "· 세션 s",
                "· 두번째",
                "",
                "대화 기록은 남아 다음에 이어 띄운다. 그래도 닫나?",
            ]
        );
        assert_eq!(c.hint.as_deref(), Some("y·Enter 닫기 · n·Esc 그만두기"));
        assert!(s.confirm_answer(ConfirmOutcome::No).is_empty(), "아니오면 닫지 않는다");
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 1, 0, true))), QuitStep::Asked);
        assert_eq!(s.confirm.as_ref().unwrap().lines[0], "코어도 같이 꺼져 하던 일이 멈춘다: 도는 턴 1개");
        assert_eq!(s.confirm_answer(ConfirmOutcome::Yes), vec![Effect::QuitStop]);
    }

    /// 턴 중인 세션이 많으면 다섯까지 이름, 나머지는 수
    #[test]
    fn stop_confirm_names_at_most_five() {
        let list = (0..7).map(|n| info(&format!("r{n}"), SessionState::Running, n, n)).collect();
        let mut s = st(list);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 7, 0, true))), QuitStep::Asked);
        let lines = &s.confirm.as_ref().unwrap().lines;
        assert_eq!(lines.iter().filter(|l| l.starts_with("· 세션")).count(), 5);
        assert!(lines.contains(&"· 외 2개".to_string()), "{lines:?}");
    }

    /// drain: 기다릴 일이 있으면 코어가 아직 돈다는 줄(답을 기다리는 턴은 멈춘다는 줄), 없으면 코어가 꺼진다(답을 기다리던 턴만 알린다)
    #[test]
    fn drain_lines() {
        let mut s = st(vec![]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Drain, 3, 1, true))), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::Drain { running: 2, waiting: 1 });
        assert_eq!(
            closing_lines(&s.quit_note, Some("abcd1234")),
            vec![
                "porchr-ui를 닫았다 (다시 보기: porchr ui abcd1234)",
                "코어가 아직 돈다 (도는 턴 2개): 하던 일을 마치면 스스로 꺼진다. 지금 끄려면: porchr stop",
                "답을 기다리는 턴 1개는 기다리지 않는다: 코어가 꺼질 때 멈추고, 대화는 남아 다음에 이어 간다",
            ]
        );
        // 기다릴 일이 우편함 글·흐름 다음 단계뿐 (도는 턴이 없다)
        assert_eq!(closing_lines(&QuitNote::Drain { running: 0, waiting: 0 }, None), vec!["코어가 아직 돈다: 하던 일을 마치면 스스로 꺼진다. 지금 끄려면: porchr stop"]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Drain, 1, 1, false))), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::DrainNow { waiting: 1 });
        assert_eq!(closing_lines(&s.quit_note, None), vec!["답을 기다리던 턴 1개는 코어와 같이 멈춘다 (대화는 남아 다음에 이어 간다)"]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Drain, 0, 0, false))), QuitStep::Close);
        assert_eq!(closing_lines(&s.quit_note, Some("abcd1234")), vec!["porchr-ui를 닫았다 (다시 보기: porchr ui abcd1234)"], "코어가 바로 꺼지니 코어 줄은 없다");
    }

    /// keep: 늘 코어가 아직 돈다는 줄 (도는 턴이 있으면 그 수)
    #[test]
    fn keep_lines() {
        let mut s = st(vec![]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Keep, 2, 0, true))), QuitStep::Close);
        assert_eq!(
            closing_lines(&s.quit_note, Some("abcd1234")),
            vec!["porchr-ui를 닫았다. 세션 abcd1234의 에이전트는 코어에서 계속 돈다 (다시 보기: porchr ui abcd1234)", "코어가 아직 돈다 (도는 턴 2개). 지금 끄려면: porchr stop"]
        );
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Keep, 0, 0, false))), QuitStep::Close);
        assert_eq!(closing_lines(&s.quit_note, None), vec!["코어가 아직 돈다. 지금 끄려면: porchr stop"]);
    }

    /// 가짜 코어 (소켓 하나, 연결 하나): 받은 메서드를 적고 `answer`가 준 답(`result` 또는 `error`)을 보낸다
    fn fake_core(dir: &std::path::Path, answer: fn(&str) -> serde_json::Value) -> (crate::app::App, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, Write};
        let socket = dir.join("c.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let got = seen.clone();
        std::thread::spawn(move || {
            let Ok((conn, _)) = listener.accept() else { return };
            let mut out = conn.try_clone().unwrap();
            for line in std::io::BufReader::new(conn).lines().map_while(Result::ok) {
                let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                let m = req["method"].as_str().unwrap_or_default().to_string();
                let mut resp = answer(&m);
                resp["jsonrpc"] = "2.0".into();
                resp["id"] = req["id"].clone();
                got.lock().unwrap().push(m);
                let _ = writeln!(out, "{resp}");
            }
        });
        let paths = porchr_client::paths::Paths { socket, state: dir.join("state"), config: dir.join("없는-설정.toml"), data: dir.join("data") };
        let rt = tokio::runtime::Handle::current();
        let (client, _notes) = tokio::task::block_in_place(|| rt.block_on(porchr_client::mux::MuxClient::connect(&paths, false))).unwrap();
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let app = crate::app::App::new(client, paths, None, Some("/"), vec![info("s", SessionState::Running, 1, 1)], None, None);
        (app, seen)
    }

    fn quit_answer(action: &str, turns: u32) -> serde_json::Value {
        serde_json::json!({ "result": { "action": action, "turns": turns, "waiting": 0, "busy": turns > 0, "startedByUi": true, "uiClients": 1 } })
    }

    /// 닫기(Effect::Quit)가 코어에 묻고 답대로: 옛 코어(메서드가 없다)면 그냥 닫기, stop이고 턴이 없으면 코어를 끄고 닫기, 턴이 있으면 확인 창
    /// (예면 코어를 끄고 닫기, 끄지 못해도 닫는다), keep이면 코어를 끄지 않고 닫기, 끊겼으면 묻지 않는다
    #[tokio::test(flavor = "multi_thread")]
    async fn quit_asks_the_core() {
        use crate::app::Flow;
        let dir = crate::testdir::TestDir::new("quit-old");
        let (mut app, seen) = fake_core(&dir, |_| serde_json::json!({ "error": { "code": -32601, "message": "unknown method" } }));
        assert!(matches!(app.run_effect(Effect::Quit).await, Flow::Quit));
        assert_eq!(app.state.quit_note, QuitNote::Plain, "옛 코어: 전처럼");
        assert_eq!(*seen.lock().unwrap(), vec!["core.on_ui_quit"]);

        let dir = crate::testdir::TestDir::new("quit-stop");
        let (mut app, seen) = fake_core(&dir, |m| if m == "core.shutdown" { serde_json::json!({ "result": {} }) } else { quit_answer("stop", 0) });
        assert!(matches!(app.run_effect(Effect::Quit).await, Flow::Quit));
        assert_eq!(app.state.quit_note, QuitNote::Stopped { slow: false });
        assert_eq!(*seen.lock().unwrap(), vec!["core.on_ui_quit", "core.shutdown"], "턴이 없으면 묻지 않고 끈다");

        let dir = crate::testdir::TestDir::new("quit-ask");
        let (mut app, seen) = fake_core(&dir, |m| if m == "core.shutdown" { serde_json::json!({ "error": { "code": 1, "message": "안 된다" } }) } else { quit_answer("stop", 1) });
        assert!(matches!(app.run_effect(Effect::Quit).await, Flow::Continue), "확인 창을 띄우고 그대로 돈다");
        assert_eq!(app.state.confirm.as_ref().map(|c| c.kind), Some("quit"));
        assert_eq!(*seen.lock().unwrap(), vec!["core.on_ui_quit"]);
        assert_eq!(app.state.confirm_answer(ConfirmOutcome::Yes), vec![Effect::QuitStop]);
        assert!(matches!(app.run_effect(Effect::QuitStop).await, Flow::Quit));
        assert_eq!(app.state.quit_note, QuitNote::StopFailed("안 된다".into()), "끄지 못했어도 닫는다 (끄는 명령을 알린다)");
        assert_eq!(*seen.lock().unwrap(), vec!["core.on_ui_quit", "core.shutdown"]);

        let dir = crate::testdir::TestDir::new("quit-keep");
        let (mut app, seen) = fake_core(&dir, |_| quit_answer("keep", 2));
        assert!(matches!(app.run_effect(Effect::Quit).await, Flow::Quit));
        assert_eq!(app.state.quit_note, QuitNote::Keep { turns: 2 });
        assert_eq!(*seen.lock().unwrap(), vec!["core.on_ui_quit"]);

        let dir = crate::testdir::TestDir::new("quit-off");
        let (mut app, seen) = fake_core(&dir, |_| quit_answer("stop", 0));
        app.state.connected = false;
        assert!(matches!(app.run_effect(Effect::Quit).await, Flow::Quit));
        assert_eq!(app.state.quit_note, QuitNote::Plain);
        assert!(seen.lock().unwrap().is_empty(), "끊겼으면 묻지 않는다");
    }

    /// stop으로 끈 뒤: 세션 줄에 코어도 닫았다고, 늦으면 아직 꺼지는 중, 끄지 못했으면 그 까닭과 끄는 명령
    #[test]
    fn stop_lines() {
        assert_eq!(closing_lines(&QuitNote::Stopped { slow: false }, Some("abcd1234")), vec!["porchr-ui와 코어를 닫았다 (다시 보기: porchr ui abcd1234)"]);
        assert_eq!(closing_lines(&QuitNote::Stopped { slow: false }, None), vec!["porchr-ui와 코어를 닫았다"]);
        assert_eq!(
            closing_lines(&QuitNote::Stopped { slow: true }, None),
            vec!["porchr-ui와 코어를 닫았다", "코어가 아직 꺼지는 중이다 (porchr status로 본다, 남아 있으면 porchr stop)"]
        );
        assert_eq!(
            closing_lines(&QuitNote::StopFailed("끊겼다".into()), None),
            vec!["코어를 끄지 못했다 (끊겼다). 끄려면: porchr stop"]
        );
    }
}
