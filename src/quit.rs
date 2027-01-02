//! porchr-ui를 닫을 때 코어가 할 일 (porchr#58, 코어 설정 `[core] on_ui_quit`).
//!
//! - 닫기 전에 코어에 묻는다 (`core.on_ui_quit`, app.rs가 뒤에서: 그동안 화면은 "코어에 묻는 중"으로 돈다): 이 porchr-ui가 닫히면 코어가
//!   무엇을 하나. porchr-ui가 띄운 코어에서 마지막 porchr-ui일 때만 `drain`·`stop`·`keep`이고, 다른 porchr-ui가 붙어 있거나 사용자가 띄운
//!   코어면 `none`. 옛 코어(그런 메서드가 없다)·오류·끊김이면 묻지 않은 것처럼 그냥 닫는다. 3초 안에 답하지 않으면 닫고 그렇게 알린다
//! - `stop`: porchr-ui가 코어도 끈다 (`core.shutdown`, 소켓이 없어질 때까지 5초까지 기다린 뒤 닫는다). 도는 턴이나 백그라운드 작업이
//!   있을 때만 확인 창(kind `quit`)으로 묻고, 아니오면 닫지 않는다. 예면 다시 묻고 여전히 `stop`일 때만 끈다 (창을 띄워 둔 사이 다른
//!   porchr-ui가 붙었거나 다른 코어에 다시 붙었을 수 있다). 끊기거나 다시 붙으면 그 확인 창은 닫는다
//! - `drain`: 하던 일을 마치면 코어가 스스로 꺼진다 (코어가 마지막 porchr-ui 연결이 닫힌 것을 보고 한다). `keep`: 코어를 남긴다
//! - 닫은 뒤 터미널에 남기는 줄 ([`closing_lines`]): 코어가 아직 돌면 그 까닭·남은 턴과 백그라운드 작업 수·지금 끄는 명령 `porchr stop`
//! - SIGHUP·SIGTERM으로 닫힐 때는 묻지 않는다: 코어는 연결이 끊긴 것을 보고 설정대로 한다 (`stop`이면 `drain`처럼)

use crate::overlay::Confirm;
use crate::state::{Effect, UiState};
use porchr_proto::rpc::{OnUiQuitResult, UiQuitAction};

/// 확인 창에 이름을 보이는 세션 수 (넘으면 "외 N개")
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

/// `core.on_ui_quit`을 물은 결과 (app.rs가 뒤에서 묻는다)
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Asked {
    Answer(OnUiQuitResult),
    /// 오류 (옛 코어의 METHOD_NOT_FOUND, 끊김 …): 그 글
    Failed(String),
    /// 3초 안에 답이 없다
    TimedOut,
}

/// `core.shutdown`을 보낸 결과
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shut {
    /// 받았다. `gone`: 5초 안에 소켓이 없어졌다 (코어가 꺼졌다)
    Done { gone: bool },
    Failed(String),
    /// 보냈지만 3초 안에 답이 없다
    TimedOut,
}

/// 닫은 뒤 터미널에 남길 것 ([`closing_lines`])
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum QuitNote {
    /// 코어에 묻지 않았다(끊겼다, 옛 코어, 신호로 닫혔다)·코어와 상관없다(`none`): 전처럼 세션 줄만
    #[default]
    Plain,
    /// 코어를 남긴다 (`keep`). `turns`: 도는 턴 수, `background`: 백그라운드 작업 수
    Keep { turns: u32, background: u32 },
    /// 하던 일을 마치면 코어가 꺼진다 (`drain`, 기다릴 일이 있다). `running`: 답을 기다리지 않는 도는 턴 수, `waiting`: 답을 기다리는 턴 수
    /// (기다리지 않는다: 코어가 꺼질 때 멈춘다), `background`: 백그라운드 작업 수 (기다린다)
    Drain { running: u32, waiting: u32, background: u32 },
    /// 기다릴 일이 없어 코어가 바로 꺼진다 (`drain`). `waiting`: 같이 멈추는 답을 기다리는 턴 수
    DrainNow { waiting: u32 },
    /// 코어도 껐다 (`stop`). `slow`: 5초 기다려도 코어가 아직 꺼지지 않았다
    Stopped { slow: bool },
    /// 코어를 끄지 않았다: 끄기 오류, 확인 창의 예 뒤에 다시 묻지 못했다
    StopFailed(String),
    /// 코어가 3초 안에 `core.on_ui_quit`에 답하지 않아 묻지 않고 닫았다
    AskTimeout,
    /// 끄기를 보냈지만 3초 안에 답이 없다
    StopUnanswered,
}

impl UiState {
    /// 물은 결과로 정한다. `confirmed`: 확인 창에서 예를 고른 뒤 다시 물었다 (여전히 `stop`이면 묻지 않고 끈다. 다시 묻지 못하면 끄지 않는다)
    pub(crate) fn quit_answered(&mut self, confirmed: bool, asked: Asked) -> QuitStep {
        match asked {
            Asked::Answer(r) => self.quit_asked(Some(&r), confirmed),
            Asked::Failed(e) if confirmed => {
                self.quit_note = QuitNote::StopFailed(e);
                QuitStep::Close
            }
            Asked::Failed(_) => self.quit_asked(None, false),
            Asked::TimedOut => {
                self.quit_note = QuitNote::AskTimeout;
                QuitStep::Close
            }
        }
    }

    /// 닫기 전에 물은 코어의 답(`core.on_ui_quit`, 묻지 못했으면 None)으로 정한다: 닫은 뒤 남길 것을 적고 다음 일을 돌려준다.
    /// `stop`이고 도는 턴이나 백그라운드 작업이 있으면 확인 창을 띄운다 (`confirmed`면 이미 답했다: 끈다)
    pub(crate) fn quit_asked(&mut self, r: Option<&OnUiQuitResult>, confirmed: bool) -> QuitStep {
        let Some(r) = r else {
            self.quit_note = QuitNote::Plain;
            return QuitStep::Close;
        };
        let running = r.turns.saturating_sub(r.waiting);
        match r.action {
            UiQuitAction::Stop if !confirmed && (r.turns > 0 || r.background > 0) => {
                self.open_confirm(self.quit_confirm(r));
                QuitStep::Asked
            }
            UiQuitAction::Stop => QuitStep::Shutdown,
            UiQuitAction::Drain if r.busy => {
                self.quit_note = QuitNote::Drain { running, waiting: r.waiting, background: r.background };
                QuitStep::Close
            }
            UiQuitAction::Drain => {
                self.quit_note = QuitNote::DrainNow { waiting: r.waiting };
                QuitStep::Close
            }
            UiQuitAction::Keep => {
                self.quit_note = QuitNote::Keep { turns: r.turns, background: r.background };
                QuitStep::Close
            }
            UiQuitAction::Unaffected | UiQuitAction::Unknown => {
                self.quit_note = QuitNote::Plain;
                QuitStep::Close
            }
        }
    }

    /// 코어를 끈 결과 (`core.shutdown`): 닫은 뒤 남길 것을 적는다
    pub(crate) fn quit_shut(&mut self, shut: Shut) {
        self.quit_note = match shut {
            Shut::Done { gone } => QuitNote::Stopped { slow: !gone },
            Shut::Failed(e) => QuitNote::StopFailed(e),
            Shut::TimedOut => QuitNote::StopUnanswered,
        };
    }

    /// 코어와 끊겼거나 다시 붙었다: 띄워 둔 닫기 확인 창(kind `quit`)을 닫는다 (그 창은 끊기기 전 코어의 답이다: 다시 닫으면 다시 묻는다)
    pub(crate) fn drop_quit_confirm(&mut self) {
        if self.confirm.as_ref().is_some_and(|c| c.kind == "quit") {
            self.confirm = None;
        }
    }

    /// `stop`인데 도는 턴이나 백그라운드 작업이 있다: 코어도 같이 꺼져 하던 일이 멈춘다고 묻는 창. 그 세션 이름은 세션 목록에서
    fn quit_confirm(&self, r: &OnUiQuitResult) -> Confirm {
        let mut work = vec![];
        if r.turns > 0 {
            work.push(if r.waiting > 0 { t!("quit.turns_waiting", n = r.turns, waiting = r.waiting) } else { t!("quit.turns", n = r.turns) }.into_owned());
        }
        if r.background > 0 {
            work.push(t!("quit.background", n = r.background).into_owned());
        }
        let mut lines = vec![t!("quit.stop_note", work = work.join(", ")).into_owned()];
        let busy: Vec<String> =
            self.sessions.list.iter().filter(|i| i.state.in_turn() || i.background_task_count > 0).map(crate::sessions::label).collect();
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

/// 끈 코어의 소켓이 없어질 때까지 5초까지 기다린다 (`porchr stop`과 같다). 없어졌나
pub(crate) async fn core_gone(socket: &std::path::Path) -> bool {
    for _ in 0..100 {
        if !socket.exists() {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    false
}

/// 닫은 뒤 터미널에 남길 줄. `session`: 보던 세션 (welcome이면 None: 세션 줄이 없다)
pub(crate) fn closing_lines(note: &QuitNote, session: Option<&str>) -> Vec<String> {
    let mut out = vec![];
    // 세션 줄: 코어가 남으면 전처럼 "에이전트는 코어에서 계속 돈다", 코어가 꺼지거나 모르면 다시 보는 명령만
    if let Some(id) = session {
        let line = match note {
            QuitNote::Plain | QuitNote::Keep { .. } | QuitNote::StopFailed(_) => t!("main.closed", id = id),
            QuitNote::Drain { .. } | QuitNote::DrainNow { .. } | QuitNote::AskTimeout | QuitNote::StopUnanswered => t!("quit.closed_reopen", id = id),
            QuitNote::Stopped { .. } => t!("quit.stopped_session", id = id),
        };
        out.push(line.into_owned());
    }
    match note {
        QuitNote::Plain => {}
        QuitNote::Keep { turns, background } => out.push(t!("quit.keep", work = work_part(*turns, *background)).into_owned()),
        QuitNote::Drain { running, waiting, background } => {
            out.push(t!("quit.drain", work = work_part(*running, *background)).into_owned());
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
        QuitNote::AskTimeout => out.push(t!("quit.ask_timeout").into_owned()),
        QuitNote::StopUnanswered => out.push(t!("quit.stop_unanswered").into_owned()),
    }
    out
}

/// " (도는 턴 N개, 백그라운드 작업 M개)", 둘 다 0이면 빈 글
fn work_part(turns: u32, background: u32) -> String {
    let mut parts = vec![];
    if turns > 0 {
        parts.push(t!("quit.turns", n = turns).into_owned());
    }
    if background > 0 {
        parts.push(t!("quit.background", n = background).into_owned());
    }
    if parts.is_empty() {
        String::new()
    } else {
        t!("quit.work", work = parts.join(", ")).into_owned()
    }
}

#[cfg(test)]
pub(crate) mod tests {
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

    fn res(action: UiQuitAction, turns: u32, waiting: u32, background: u32, busy: bool) -> OnUiQuitResult {
        OnUiQuitResult { action, turns, waiting, background, busy, started_by_ui: true, ui_clients: 1, draining: false }
    }

    /// 묻지 못했으면(옛 코어·오류·끊김)·코어와 상관없으면 그냥 닫고 전처럼 세션 줄만
    #[test]
    fn plain_when_not_asked_or_unaffected() {
        let mut s = st(vec![info("s", SessionState::Running, 1, 1)]);
        assert_eq!(s.quit_asked(None, false), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::Plain);
        for a in [UiQuitAction::Unaffected, UiQuitAction::Unknown] {
            assert_eq!(s.quit_asked(Some(&res(a, 2, 0, 1, true)), false), QuitStep::Close);
            assert_eq!(s.quit_note, QuitNote::Plain);
        }
        assert_eq!(s.quit_answered(false, Asked::Failed("unknown method".into())), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::Plain, "옛 코어");
        assert!(s.confirm.is_none());
        assert_eq!(closing_lines(&QuitNote::Plain, Some("abcd1234")), vec!["porchr-ui를 닫았다. 세션 abcd1234의 에이전트는 코어에서 계속 돈다 (다시 보기: porchr ui abcd1234)"]);
        assert!(closing_lines(&QuitNote::Plain, None).is_empty(), "welcome이면 줄이 없다");
    }

    /// stop: 도는 턴도 백그라운드 작업도 없으면 묻지 않고 코어를 끈다, 있으면 묻는다 (예면 끄고 닫기, 아니오면 아무것도)
    #[test]
    fn stop_asks_only_with_work() {
        let mut s = st(vec![
            info("s", SessionState::Running, 1, 1),
            SessionInfo { title: Some("두번째".into()), ..info("w", SessionState::AwaitingPermission, 2, 2) },
            info("i", SessionState::Idle, 3, 3),
        ]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 0, 0, 0, false)), false), QuitStep::Shutdown);
        assert!(s.confirm.is_none());
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 2, 1, 0, true)), false), QuitStep::Asked);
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
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 1, 0, 0, true)), false), QuitStep::Asked);
        assert_eq!(s.confirm.as_ref().unwrap().lines[0], "코어도 같이 꺼져 하던 일이 멈춘다: 도는 턴 1개");
        assert_eq!(s.confirm_answer(ConfirmOutcome::Yes), vec![Effect::QuitStop]);
        // 예 뒤에 다시 물었다: 여전히 stop이면 묻지 않고 끈다 (턴이 있어도)
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 1, 0, 0, true)), true), QuitStep::Shutdown);
        assert!(s.confirm.is_none());
    }

    /// stop: 턴이 끝났어도 백그라운드 작업이 남았으면 묻는다 (코어가 꺼지면 같이 끝난다). 작업이 남은 세션 이름도
    #[test]
    fn stop_asks_with_background_tasks() {
        let mut s = st(vec![
            SessionInfo { background_task_count: 2, ..info("b", SessionState::Idle, 1, 1) },
            info("r", SessionState::Running, 2, 2),
            info("i", SessionState::Idle, 3, 3),
        ]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 0, 0, 2, true)), false), QuitStep::Asked);
        assert_eq!(s.confirm.as_ref().unwrap().lines[0], "코어도 같이 꺼져 하던 일이 멈춘다: 백그라운드 작업 2개");
        s.confirm = None;
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 1, 0, 2, true)), false), QuitStep::Asked);
        let lines = &s.confirm.as_ref().unwrap().lines;
        assert_eq!(lines[0], "코어도 같이 꺼져 하던 일이 멈춘다: 도는 턴 1개, 백그라운드 작업 2개");
        assert_eq!(&lines[1..3], &["· 세션 b", "· 세션 r"], "턴 중이거나 작업이 남은 세션");
    }

    /// 많으면 다섯까지 이름, 나머지는 수
    #[test]
    fn stop_confirm_names_at_most_five() {
        let list = (0..7).map(|n| info(&format!("r{n}"), SessionState::Running, n, n)).collect();
        let mut s = st(list);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 7, 0, 0, true)), false), QuitStep::Asked);
        let lines = &s.confirm.as_ref().unwrap().lines;
        assert_eq!(lines.iter().filter(|l| l.starts_with("· 세션")).count(), 5);
        assert!(lines.contains(&"· 외 2개".to_string()), "{lines:?}");
    }

    /// 예 뒤에 다시 물었는데 답이 바뀌었다: 그 답대로 (다른 porchr-ui가 붙어 none이면 끄지 않는다). 다시 묻지 못하면 끄지 않는다,
    /// 늦으면 묻지 않고 닫았다고
    #[test]
    fn confirmed_quit_follows_the_new_answer() {
        let mut s = st(vec![]);
        assert_eq!(s.quit_answered(true, Asked::Answer(res(UiQuitAction::Unaffected, 1, 0, 0, true))), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::Plain);
        assert_eq!(s.quit_answered(true, Asked::Answer(res(UiQuitAction::Keep, 1, 0, 0, true))), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::Keep { turns: 1, background: 0 });
        assert_eq!(s.quit_answered(true, Asked::Failed("끊겼다".into())), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::StopFailed("끊겼다".into()), "다시 묻지 못하면 끄지 않는다");
        assert_eq!(s.quit_answered(false, Asked::TimedOut), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::AskTimeout);
        assert!(s.confirm.is_none());
    }

    /// 끊기거나 다시 붙으면 닫기 확인 창만 닫는다
    #[test]
    fn reconnect_drops_only_the_quit_confirm() {
        let mut s = st(vec![info("s", SessionState::Running, 1, 1)]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Stop, 1, 0, 0, true)), false), QuitStep::Asked);
        s.drop_quit_confirm();
        assert!(s.confirm.is_none());
        s.confirm_delete(vec!["s".into()]);
        s.drop_quit_confirm();
        assert_eq!(s.confirm.as_ref().map(|c| c.kind), Some("delete"), "다른 확인 창은 그대로");
    }

    /// drain: 기다릴 일이 있으면 코어가 아직 돈다는 줄(답을 기다리는 턴은 멈춘다는 줄), 없으면 코어가 꺼진다(답을 기다리던 턴만 알린다)
    #[test]
    fn drain_lines() {
        let mut s = st(vec![]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Drain, 3, 1, 0, true)), false), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::Drain { running: 2, waiting: 1, background: 0 });
        assert_eq!(
            closing_lines(&s.quit_note, Some("abcd1234")),
            vec![
                "porchr-ui를 닫았다 (다시 보기: porchr ui abcd1234)",
                "코어가 아직 돈다 (도는 턴 2개): 하던 일을 마치면 스스로 꺼진다. 지금 끄려면: porchr stop",
                "답을 기다리는 턴 1개는 기다리지 않는다: 코어가 꺼질 때 멈추고, 대화는 남아 다음에 이어 간다",
            ]
        );
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Drain, 0, 0, 3, true)), false), QuitStep::Close);
        assert_eq!(closing_lines(&s.quit_note, None), vec!["코어가 아직 돈다 (백그라운드 작업 3개): 하던 일을 마치면 스스로 꺼진다. 지금 끄려면: porchr stop"]);
        // 기다릴 일이 우편함 글·흐름 다음 단계뿐 (도는 턴·작업이 없다)
        assert_eq!(closing_lines(&QuitNote::Drain { running: 0, waiting: 0, background: 0 }, None), vec!["코어가 아직 돈다: 하던 일을 마치면 스스로 꺼진다. 지금 끄려면: porchr stop"]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Drain, 1, 1, 0, false)), false), QuitStep::Close);
        assert_eq!(s.quit_note, QuitNote::DrainNow { waiting: 1 });
        assert_eq!(closing_lines(&s.quit_note, None), vec!["답을 기다리던 턴 1개는 코어와 같이 멈춘다 (대화는 남아 다음에 이어 간다)"]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Drain, 0, 0, 0, false)), false), QuitStep::Close);
        assert_eq!(closing_lines(&s.quit_note, Some("abcd1234")), vec!["porchr-ui를 닫았다 (다시 보기: porchr ui abcd1234)"], "코어가 바로 꺼지니 코어 줄은 없다");
    }

    /// keep: 늘 코어가 아직 돈다는 줄 (도는 턴·백그라운드 작업이 있으면 그 수)
    #[test]
    fn keep_lines() {
        let mut s = st(vec![]);
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Keep, 2, 0, 1, true)), false), QuitStep::Close);
        assert_eq!(
            closing_lines(&s.quit_note, Some("abcd1234")),
            vec![
                "porchr-ui를 닫았다. 세션 abcd1234의 에이전트는 코어에서 계속 돈다 (다시 보기: porchr ui abcd1234)",
                "코어가 아직 돈다 (도는 턴 2개, 백그라운드 작업 1개). 지금 끄려면: porchr stop"
            ]
        );
        assert_eq!(s.quit_asked(Some(&res(UiQuitAction::Keep, 0, 0, 0, false)), false), QuitStep::Close);
        assert_eq!(closing_lines(&s.quit_note, None), vec!["코어가 아직 돈다. 지금 끄려면: porchr stop"]);
    }

    /// 가짜 코어 (소켓 하나, 연결 하나): 받은 메서드를 적고 `answer(메서드, 그 메서드를 앞에 받은 수)`가 준 답(`result` 또는 `error`, null이면
    /// 답하지 않는다)을 보낸다. `core.shutdown`에 답했으면 소켓을 지운다 (코어가 꺼졌다). `dir`의 이름은 짧게: macOS의 소켓 경로는 103바이트까지이고
    /// 기본 임시 폴더가 이미 57바이트다 (프로세스 번호가 한 자리 길어져 넘은 적이 있다)
    pub(crate) fn fake_core(dir: &std::path::Path, answer: fn(&str, usize) -> serde_json::Value) -> (crate::app::App, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, Write};
        let socket = dir.join("c.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap_or_else(|e| panic!("{}: {e}", socket.display()));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let got = seen.clone();
        let sock = socket.clone();
        std::thread::spawn(move || {
            let Ok((conn, _)) = listener.accept() else { return };
            let mut out = conn.try_clone().unwrap();
            for line in std::io::BufReader::new(conn).lines().map_while(Result::ok) {
                let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                let m = req["method"].as_str().unwrap_or_default().to_string();
                let n = got.lock().unwrap().iter().filter(|x| **x == m).count();
                got.lock().unwrap().push(m.clone());
                let mut resp = answer(&m, n);
                if resp.is_null() {
                    continue;
                }
                let ok = resp.get("result").is_some();
                resp["jsonrpc"] = "2.0".into();
                resp["id"] = req["id"].clone();
                let _ = writeln!(out, "{resp}");
                if m == "core.shutdown" && ok {
                    let _ = std::fs::remove_file(&sock);
                }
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

    /// 일 하나를 하고, 닫기가 뒤에서 묻거나 끄는 동안 그 답을 받아 이어 한다 (main.rs 루프처럼): 닫았나
    async fn drive(app: &mut crate::app::App, bg: &mut tokio::sync::mpsc::UnboundedReceiver<crate::app::Background>, e: Effect) -> bool {
        let mut effects = vec![e];
        loop {
            for e in std::mem::take(&mut effects) {
                if matches!(app.run_effect(e).await, crate::app::Flow::Quit) {
                    return true;
                }
            }
            if !app.state.quit_pending {
                return false;
            }
            let b = tokio::time::timeout(std::time::Duration::from_secs(10), bg.recv()).await.expect("뒤에서 한 일의 답").expect("채널");
            effects = app.on_background(b);
        }
    }

    fn seen_of(seen: &std::sync::Arc<std::sync::Mutex<Vec<String>>>) -> Vec<String> {
        seen.lock().unwrap().clone()
    }

    /// 닫기(Effect::Quit)가 뒤에서 코어에 묻고(그동안 알림) 답대로: 옛 코어(메서드가 없다)면 그냥 닫기, stop이고 턴이 없으면 코어를 끄고
    /// (소켓이 없어질 때까지) 닫기, 턴이 있으면 확인 창 (예면 다시 묻고 여전히 stop이면 끈다, 끄지 못해도 닫는다), 예 뒤에 답이 none이면 끄지
    /// 않는다, keep이면 끄지 않고 닫기, 끊겼으면 묻지 않는다, 묻는 동안 다시 닫으면 한 번만 묻는다
    #[tokio::test(flavor = "multi_thread")]
    async fn quit_asks_the_core() {
        let dir = crate::testdir::TestDir::new("quit-old");
        let (mut app, seen) = fake_core(&dir, |_, _| serde_json::json!({ "error": { "code": -32601, "message": "unknown method" } }));
        let mut bg = app.take_background();
        assert!(matches!(app.run_effect(Effect::Quit).await, crate::app::Flow::Continue), "뒤에서 묻는다");
        assert!(app.state.notice.as_ref().is_some_and(|(m, _)| m.contains("코어가 할 일을 묻는 중")), "{:?}", app.state.notice);
        // 묻는 동안 다시 닫기는 그대로 (묻지 않는다): 앞 물음의 답으로 닫는다
        assert!(drive(&mut app, &mut bg, Effect::Quit).await);
        assert_eq!(app.state.quit_note, QuitNote::Plain, "옛 코어: 전처럼");
        assert_eq!(seen_of(&seen), vec!["core.on_ui_quit"], "한 번만 묻는다");

        let dir = crate::testdir::TestDir::new("quit-stop");
        let (mut app, seen) = fake_core(&dir, |m, _| if m == "core.shutdown" { serde_json::json!({ "result": {} }) } else { quit_answer("stop", 0) });
        let mut bg = app.take_background();
        assert!(drive(&mut app, &mut bg, Effect::Quit).await);
        assert_eq!(app.state.quit_note, QuitNote::Stopped { slow: false });
        assert_eq!(seen_of(&seen), vec!["core.on_ui_quit", "core.shutdown"], "턴이 없으면 묻지 않고 끈다");

        let dir = crate::testdir::TestDir::new("quit-ask");
        let (mut app, seen) = fake_core(&dir, |m, _| if m == "core.shutdown" { serde_json::json!({ "error": { "code": 1, "message": "안 된다" } }) } else { quit_answer("stop", 1) });
        let mut bg = app.take_background();
        assert!(!drive(&mut app, &mut bg, Effect::Quit).await, "확인 창을 띄우고 그대로 돈다");
        assert_eq!(app.state.confirm.as_ref().map(|c| c.kind), Some("quit"));
        assert_eq!(app.state.confirm_answer(ConfirmOutcome::Yes), vec![Effect::QuitStop]);
        assert!(drive(&mut app, &mut bg, Effect::QuitStop).await);
        assert_eq!(app.state.quit_note, QuitNote::StopFailed("안 된다".into()), "끄지 못했어도 닫는다 (끄는 명령을 알린다)");
        assert_eq!(seen_of(&seen), vec!["core.on_ui_quit", "core.on_ui_quit", "core.shutdown"], "예 뒤에 다시 묻는다");

        // 창을 띄워 둔 사이 다른 porchr-ui가 붙었다: 예를 골라도 끄지 않는다
        let dir = crate::testdir::TestDir::new("quit-other");
        let (mut app, seen) = fake_core(&dir, |_, n| if n == 0 { quit_answer("stop", 1) } else { quit_answer("none", 1) });
        let mut bg = app.take_background();
        assert!(!drive(&mut app, &mut bg, Effect::Quit).await);
        assert!(drive(&mut app, &mut bg, Effect::QuitStop).await);
        assert_eq!(app.state.quit_note, QuitNote::Plain);
        assert_eq!(seen_of(&seen), vec!["core.on_ui_quit", "core.on_ui_quit"], "끄지 않는다");

        let dir = crate::testdir::TestDir::new("quit-keep");
        let (mut app, seen) = fake_core(&dir, |_, _| quit_answer("keep", 2));
        let mut bg = app.take_background();
        assert!(drive(&mut app, &mut bg, Effect::Quit).await);
        assert_eq!(app.state.quit_note, QuitNote::Keep { turns: 2, background: 0 });
        assert_eq!(seen_of(&seen), vec!["core.on_ui_quit"]);

        let dir = crate::testdir::TestDir::new("quit-off");
        let (mut app, seen) = fake_core(&dir, |_, _| quit_answer("stop", 0));
        let mut bg = app.take_background();
        app.state.connected = false;
        assert!(drive(&mut app, &mut bg, Effect::Quit).await);
        assert_eq!(app.state.quit_note, QuitNote::Plain);
        assert!(seen_of(&seen).is_empty(), "끊겼으면 묻지 않는다");
    }

    /// 코어가 답하지 않으면 3초 뒤 묻지 않고 닫는다 (그렇게 알린다)
    #[tokio::test(flavor = "multi_thread")]
    async fn quit_does_not_wait_forever() {
        let dir = crate::testdir::TestDir::new("quit-slow");
        let (mut app, _seen) = fake_core(&dir, |_, _| serde_json::Value::Null);
        let mut bg = app.take_background();
        assert!(drive(&mut app, &mut bg, Effect::Quit).await);
        assert_eq!(app.state.quit_note, QuitNote::AskTimeout);
    }

    /// 묻지 못했거나 끄기에 답이 없으면 그렇게 알린다, 코어를 껐으면 세션 줄에 코어도 닫았다고, 늦으면 아직 꺼지는 중, 끄지 못했으면 그 까닭과 끄는 명령
    #[test]
    fn stop_and_timeout_lines() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        assert_eq!(closing_lines(&QuitNote::Stopped { slow: false }, Some("abcd1234")), vec!["porchr-ui와 코어를 닫았다 (다시 보기: porchr ui abcd1234)"]);
        assert_eq!(closing_lines(&QuitNote::Stopped { slow: false }, None), vec!["porchr-ui와 코어를 닫았다"]);
        assert_eq!(
            closing_lines(&QuitNote::Stopped { slow: true }, None),
            vec!["porchr-ui와 코어를 닫았다", "코어가 아직 꺼지는 중이다 (porchr status로 본다, 남아 있으면 porchr stop)"]
        );
        assert_eq!(closing_lines(&QuitNote::StopFailed("끊겼다".into()), None), vec!["코어를 끄지 못했다 (끊겼다). 끄려면: porchr stop"]);
        assert_eq!(
            closing_lines(&QuitNote::AskTimeout, Some("abcd1234")),
            vec![
                "porchr-ui를 닫았다 (다시 보기: porchr ui abcd1234)",
                "코어가 3초 안에 답하지 않아 묻지 않고 닫았다 (코어는 설정 [core] on_ui_quit대로 한다, stop이면 drain처럼). 지금 끄려면: porchr stop"
            ]
        );
        assert_eq!(closing_lines(&QuitNote::StopUnanswered, None), vec!["코어에 끄기를 보냈지만 3초 안에 답이 없다 (porchr status로 본다, 남아 있으면 porchr stop)"]);
    }
}
