//! 세션의 에이전트 프로세스 닫기 (`session.close_agent`, 코어 `session.close`: CLI `porchr close`와 같다).
//!
//! - 프로세스만 끝낸다: 대화 기록은 남고 그 세션에 다음 글을 보내면 코어가 다시 띄운다
//! - 턴이 도는 중(도는 중·답 대기)이거나 백그라운드 작업(백그라운드 명령·하위 에이전트)이 남았으면 확인 창으로 묻는다: 닫으면 그것도 같이 끝난다.
//!   이 판이 모르는 상태(더 새 코어의 턴 중 상태일 수 있다)도 묻는다.
//!   쉬고 있으면 바로 닫는다. 끝남(프로세스가 없다)이면 알리기만 한다. 지우는 중인 세션도 알리기만 한다
//! - 닫는 것을 세션 목록에 적어 둔다 ([`crate::sessions::Sessions::note_closing`]): 도는 턴이 그 때문에 끝나면 턴 끝에 표시해, 알림 플러그인이
//!   사용자가 스스로 닫은 것을 "턴 도중에 끝났다"로 알리지 않게

use crate::overlay::Confirm;
use crate::state::{Effect, UiState};
use porchr_proto::SessionState;

impl UiState {
    /// 세션 `id`(빈 글이면 지금 세션)의 에이전트 프로세스를 닫는다: 바로 닫을 일, 또는 확인 창을 띄우거나 알리기만 하고 None
    pub(crate) fn close_agent(&mut self, id: &str) -> Option<Effect> {
        let id = if id.is_empty() { self.session_id.clone() } else { id.to_string() };
        let Some(info) = self.sessions.get(&id) else {
            self.notify(t!("close_agent.unknown", id = crate::sessions::short(&id)));
            return None;
        };
        let name = crate::sessions::label(info);
        if info.deleting {
            self.notify(t!("app.switch_deleting", name = name));
            return None;
        }
        if info.state == SessionState::Exited {
            self.notify(t!("close_agent.no_process", name = name));
            return None;
        }
        let busy = info.state.in_turn();
        // 이 판이 모르는 상태 (더 새 코어의 턴 중 상태일 수 있다)도 묻는다
        let unknown = info.state == SessionState::Unknown;
        let tasks = info.background_task_count;
        if !busy && !unknown && tasks == 0 {
            return Some(Effect::CloseAgent(id));
        }
        let mut lines = vec![format!("· {name}")];
        if busy {
            lines.push(t!("close_agent.in_turn").into_owned());
        }
        if unknown {
            lines.push(t!("close_agent.unknown_state").into_owned());
        }
        if tasks > 0 {
            lines.push(t!("close_agent.background", n = tasks).into_owned());
        }
        lines.push(String::new());
        lines.push(t!("close_agent.note").into_owned());
        self.open_confirm(Confirm {
            kind: "close_agent",
            title: t!("close_agent.title").into_owned(),
            lines,
            yes: vec![Effect::CloseAgent(id)],
            hint: Some(t!("close_agent.hint").into_owned()),
            ..Default::default()
        });
        None
    }

    /// 닫기를 보낸다 (app.rs가 코어에 `session.close`를 보내기 전에): 닫는 것을 세션 목록에 적는다. 이미 끝남이면 적지 않는다 (확인 창이
    /// 떠 있는 동안 스스로 끝났다: 끝남 알림이 다시 오지 않아 표시가 남으면 뒤의 진짜 "턴 도중에 끝남"을 가린다)
    pub(crate) fn closing_agent(&mut self, id: &str) {
        if !self.exited(id) {
            self.sessions.note_closing(id, true);
        }
    }

    /// 코어가 닫기에 답했다 (app.rs `Background::Closed`): 알린다. 닫지 못했거나 목록이 이미 끝남이면 닫는 표시를 뗀다 (끝남 알림이 답보다
    /// 먼저 왔으면 그 턴 끝이 표시를 이미 썼다, 보낸 뒤 스스로 끝났으면 쓸 끝남 알림이 없다)
    pub(crate) fn agent_closed(&mut self, id: &str, result: Result<(), String>) {
        let name = self.sessions.get(id).map(crate::sessions::label).unwrap_or_else(|| crate::sessions::short(id));
        if result.is_err() || self.exited(id) {
            self.sessions.note_closing(id, false);
        }
        match result {
            Ok(()) => self.notify(t!("close_agent.closed", name = name)),
            Err(e) => self.error(t!("close_agent.failed", name = name, error = e)),
        }
    }

    fn exited(&self, id: &str) -> bool {
        self.sessions.get(id).is_some_and(|i| i.state == SessionState::Exited)
    }
}

#[cfg(test)]
mod tests {
    use crate::keymap::Action;
    use crate::overlay::ConfirmOutcome;
    use crate::sessions::tests::info;
    use crate::state::{Effect, UiState};
    use porchr_proto::{SessionInfo, SessionState};

    fn st(list: Vec<SessionInfo>) -> UiState {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut s = UiState::new("s".into(), "/".into(), None);
        s.sessions.set_all(list);
        s
    }

    /// 쉬는 세션은 바로 닫는다 (인자 없는 동작은 지금 세션), 끝남·지우는 중·모르는 세션은 알리기만
    #[test]
    fn idle_closes_at_once_and_exited_only_notifies() {
        let mut s = st(vec![info("s", SessionState::Idle, 1, 1), info("x", SessionState::Exited, 2, 2), SessionInfo { deleting: true, ..info("d", SessionState::Idle, 3, 3) }]);
        assert_eq!(s.handle(Action::SessionCloseAgent), Some(Effect::CloseAgent("s".into())));
        assert!(s.confirm.is_none());
        assert_eq!(s.close_agent("x"), None);
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m == "세션 세션 x에 에이전트 프로세스가 없다 (다음 글이 띄운다)"), "{:?}", s.notice);
        assert_eq!(s.close_agent("d"), None);
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("지우는 중")), "{:?}", s.notice);
        assert_eq!(s.close_agent("zzzz9999"), None);
        assert!(s.confirm.is_none());
    }

    /// 턴이 도는 중이거나 백그라운드 작업이 남았으면 묻는다: 예면 닫을 일, 아니오면 아무것도
    #[test]
    fn busy_sessions_ask_first() {
        let mut s = st(vec![
            info("s", SessionState::Running, 1, 1),
            SessionInfo { background_task_count: 2, ..info("b", SessionState::Idle, 2, 2) },
            info("w", SessionState::AwaitingPermission, 3, 3),
        ]);
        assert_eq!(s.close_agent(""), None);
        let c = s.confirm.as_ref().expect("확인 창");
        assert_eq!((c.kind, c.title.as_str()), ("close_agent", " 에이전트 프로세스 닫기 "));
        assert_eq!(c.lines, vec!["· 세션 s", "턴이 도는 중이다", "", "닫으면 도는 턴과 백그라운드 작업도 같이 끝난다. 대화 기록은 남고, 다음 글을 보내면 다시 띄운다"]);
        assert_eq!(s.confirm_answer(ConfirmOutcome::Yes), vec![Effect::CloseAgent("s".into())]);
        assert_eq!(s.close_agent("b"), None);
        assert_eq!(s.confirm.as_ref().unwrap().lines[1], "백그라운드 작업 2개가 남았다");
        assert!(s.confirm_answer(ConfirmOutcome::No).is_empty());
        assert_eq!(s.close_agent("w"), None);
        assert_eq!(s.confirm.as_ref().unwrap().lines[1], "턴이 도는 중이다", "답 대기도 턴 중");
        // 모르는 상태 (더 새 코어의 턴 중 상태일 수 있다)도 묻는다
        s.sessions.update(info("u", SessionState::Unknown, 4, 4));
        s.confirm = None;
        assert_eq!(s.close_agent("u"), None);
        assert_eq!(s.confirm.as_ref().map(|c| c.yes.clone()), Some(vec![Effect::CloseAgent("u".into())]), "모르는 상태");
        assert_eq!(s.confirm.as_ref().unwrap().lines[1], "상태를 모른다 (턴이 도는 중일 수 있다)");
    }

    /// 닫은 턴 끝에만 닫았다는 표시: 끝남 알림이 답보다 먼저 와도 뒤에 와도. 확인 창이 떠 있는 동안 프로세스가 스스로 끝났는데 예를 누르면
    /// 표시가 남지 않는다 (끝남 알림이 다시 오지 않아 표시가 남으면 뒤의 진짜 "턴 도중에 끝남"을 가린다). 닫지 못하면 뗀다
    #[test]
    fn the_closed_mark_goes_only_to_the_turn_it_closed() {
        let closed = |s: &mut UiState| -> Vec<bool> { std::mem::take(&mut s.sessions.ended).into_iter().map(|e| e.closed).collect() };
        let mut s = st(vec![info("s", SessionState::Running, 1, 1)]);
        // 끝남 알림이 먼저
        s.closing_agent("s");
        s.sessions.update(info("s", SessionState::Exited, 1, 2));
        s.agent_closed("s", Ok(()));
        assert_eq!(closed(&mut s), vec![true]);
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("닫았다")), "{:?}", s.notice);
        // 답이 먼저
        s.sessions.update(info("s", SessionState::Running, 1, 3));
        s.closing_agent("s");
        s.agent_closed("s", Ok(()));
        s.sessions.update(info("s", SessionState::Exited, 1, 4));
        assert_eq!(closed(&mut s), vec![true]);
        // 확인 창이 떠 있는 동안 스스로 끝났다
        s.sessions.update(info("s", SessionState::Running, 1, 5));
        assert_eq!(s.close_agent(""), None);
        s.sessions.update(info("s", SessionState::Exited, 1, 6));
        assert_eq!(closed(&mut s), vec![false]);
        assert_eq!(s.confirm_answer(ConfirmOutcome::Yes), vec![Effect::CloseAgent("s".into())]);
        s.closing_agent("s");
        s.agent_closed("s", Ok(()));
        s.sessions.update(info("s", SessionState::Running, 1, 7));
        s.sessions.update(info("s", SessionState::Exited, 1, 8));
        assert_eq!(closed(&mut s), vec![false], "다시 띄운 뒤 진짜로 턴 도중에 끝났다");
        // 닫지 못했다
        s.sessions.update(info("s", SessionState::Running, 1, 9));
        s.closing_agent("s");
        s.agent_closed("s", Err("오류".into()));
        s.sessions.update(info("s", SessionState::Exited, 1, 10));
        assert_eq!(closed(&mut s), vec![false]);
    }
}
