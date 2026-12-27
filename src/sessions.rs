//! 여러 세션: 세션 목록, 고르기 창, 다른 세션의 답 대기, 알림.
//!
//! - 목록은 붙을 때 `session.list`로 받고, 코어가 모든 연결에 보내는 `sessions.changed`로 고친다
//! - 새 권한 요청·질문이 생기면 알린다 (벨·OSC 9·OSC 777, 설정 `[ui] notify`). 처음 붙을 때 이미 기다리던 것은 알리지 않는다. 목록을 통째로
//!   다시 받으면(다시 붙을 때, 코어가 이 연결의 목록 알림을 버렸을 때 `changes.missed`) 그사이 새로 생긴 것은 알린다 ([`Sessions::reload`])
//! - 턴 끝 알림은 화면 플러그인이 언제·어떤 글로 낼지 정한다 (화면 묶음 porchr-code의 notify, `porchr.desktop_notify`). 엔진은
//!   세션이 턴을 마친 것(턴 중(도는 중·답 대기)이던 세션이 쉼·끝남: 보내기 실패처럼 턴 없이 쉼으로 돌아온 것도)을 알림마다 그때의 턴
//!   (연 것·끝 까닭)·백그라운드 작업 수와 함께 [`Sessions::ended`]에 적어 `on_ui("sessions")`로 넘기고, 내보내기(`[ui] notify` 방법·tmux
//!   감싸기, [`Notifier::sequence_for`])만 한다
//! - 고르기 창: 답을 기다리는 세션 → 턴이 도는 세션 → 최근 순. 글을 치면 이름·폴더·id로 거른다

use porchr_proto::SessionInfo;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default)]
pub struct Sessions {
    /// 고칠 수 있게 꺼내면 새 판이다 (대화 창의 세션 줄이 이름·상태를 쓴다: 그린 줄을 다시 쓸지 본다)
    pub list: crate::tracked::Tracked<Vec<SessionInfo>>,
    /// 흐름들 (`flow.list`·`flows.changed`·`flows.removed`). 세션을 바꿔도 남는다
    pub flows: Vec<porchr_proto::FlowInfo>,
    /// 세션 트리의 폴더 차례 (`folder.order`·`folders.changed`): 여기 있는 폴더가 이 차례로 위에, 없는 폴더는 그 뒤 이름순
    pub folder_order: Vec<String>,
    /// 이미 본 기다리는 요청 id (새로 생긴 것만 알린다)
    known: HashSet<String>,
    /// 마지막으로 본 상태가 턴 중이던 세션 (모르는 상태는 이것을 바꾸지 않는다: 더 새 코어의 턴 중 상태를 거쳐도 끝을 놓치지 않게)
    turning: HashSet<String>,
    /// 턴을 마친 세션 (턴 중 → 쉼·끝남, 알림이 온 차례대로): 화면 플러그인에 `on_ui("sessions", { ended })`로 넘기고 비운다.
    /// 그릴 때 본 목록끼리 맞대면 끝나자마자 다음 턴이 이어진 것(쌓인 글)을 놓친다
    pub ended: Vec<Ended>,
    /// 사용자가 이 화면에서 에이전트 프로세스를 닫은 세션 (`session.close_agent`): 그 프로세스가 끝나 끝남이 되면 턴 끝에 표시한다
    /// ([`Ended::closed`]: 스스로 닫은 것을 턴이 도중에 끝났다고 알리지 않게)
    closing: HashSet<String>,
    /// 세션마다 받은 목록 값의 가장 큰 `last_seq`, 턴 끝으로 넘긴 값의 `last_seq`: 목록을 다시 받을 때(`reload`) 그 답보다 먼저 와 쌓여 있던 옛 알림이
    /// 뒤에 들어와도 같은 턴 끝을 두 번 넘기거나 이미 답한 요청을 새 답 대기로 넘기지 않는다. 코어가 늦게 보낸 옛 값이라도 아직 넘기지 않은 턴
    /// 끝(쉼)이면 넘긴다 (다음 턴을 먼저 받았어도). `last_seq`가 0(이벤트가 없다)이면 가리지 않는다
    seen_seq: HashMap<String, u64>,
    ended_seq: HashMap<String, u64>,
    /// 새로 생긴 답 대기 (알림이 온 차례대로): 화면 플러그인에 `on_ui("sessions", { waits })`로 넘기고 비운다
    pub waits: Vec<NewWait>,
}

/// 턴을 마친 세션 하나 (`on_ui("sessions")`의 ended 한 줄): 끝난 때의 값이다. 플러그인이 알림을 받을 때의 세션 목록은 이미 다음 턴일 수 있다
/// (끝나자마자 쌓인 글로 다음 턴이 열린다)
#[derive(Debug, Clone, PartialEq)]
pub struct Ended {
    pub session_id: String,
    /// 쉼 또는 끝남
    pub state: porchr_proto::SessionState,
    /// 끝난 턴: 연 것(사용자 글·다른 세션의 글·흐름 넘기기·에이전트 스스로)과 끝 까닭·오류. 옛 코어는 없다
    pub turn: Option<porchr_proto::TurnInfo>,
    /// 턴이 끝난 때 도는 백그라운드 작업 수
    pub background_task_count: u32,
    /// 사용자가 이 화면에서 에이전트 프로세스를 닫아 끝났다
    pub closed: bool,
}

impl Ended {
    fn of(i: &SessionInfo, closed: bool) -> Self {
        Self { session_id: i.session_id.clone(), state: i.state, turn: i.turn.clone(), background_task_count: i.background_task_count, closed }
    }
}

/// 알릴 일: 새로 생긴 답 대기 (권한 요청·질문·계획 승인·잡아 둔 글). 화면 플러그인이 `on_ui("sessions", { waits })`로 받아
/// 언제·어떤 글로 알릴지 정한다 (화면 묶음 porchr-code의 notify)
#[derive(Debug, Clone, PartialEq)]
pub struct NewWait {
    pub session_id: String,
    pub request_id: String,
    /// "permission" | "plan" | "held" | "question"
    pub kind: &'static str,
    /// 사실 글: 권한 요청은 도구 제목(없으면 도구 이름), 질문은 질문 글
    pub text: String,
}

fn pending_ids(i: &SessionInfo) -> impl Iterator<Item = &String> {
    i.pending_permissions.iter().map(|p| &p.request_id).chain(i.pending_elicitations.iter().map(|e| &e.request_id))
}

pub fn label(i: &SessionInfo) -> String {
    i.title.clone().unwrap_or_else(|| short(&i.session_id))
}

pub fn short(id: &str) -> String {
    id.chars().take(8).collect()
}



impl Sessions {
    /// 처음 받은 목록 (붙을 때). 지금 기다리는 것은 알리지 않는다 (사용자가 화면을 열며 본다). 그 밖은 [`Self::reload`]와 같다
    pub fn set_all(&mut self, list: Vec<SessionInfo>) {
        for i in &list {
            self.known.extend(pending_ids(i).cloned());
        }
        self.reload(list);
    }

    /// 목록을 통째로 다시 받았다 (다시 붙을 때, 코어가 이 연결의 목록 알림을 버렸을 때 `changes.missed`). 그사이 새로 생긴 답 대기(이미 안
    /// 요청 id는 빼고)를 알린다. 앞에 턴 중이던 세션이 지금 턴 밖(쉼·끝남)이고 그 턴의 끝 까닭이 있으면 그사이 턴을 마친 세션으로 적는다 (턴이
    /// 없으면 코어가 다시 떴다: 그 턴이 어떻게 끝났는지 모른다). 쉬던 세션이 그사이 턴을 열고 마치기까지 했으면 모른다 (턴 하나를 가리킬 값이
    /// 목록에 없다)
    pub fn reload(&mut self, list: Vec<SessionInfo>) {
        use porchr_proto::SessionState;
        for i in &list {
            let news = self.new_waits(i);
            self.waits.extend(news);
            let out = matches!(i.state, SessionState::Idle | SessionState::Exited);
            let closed = i.state == SessionState::Exited && self.closing.remove(&i.session_id);
            if out && self.turning.contains(&i.session_id) && i.turn.as_ref().is_some_and(|t| t.stop_reason.is_some()) {
                self.end_turn(i, closed);
            }
            self.saw(i);
        }
        // 모르는 상태는 턴 중을 바꾸지 않는다 (update와 같다)
        let unknown: HashSet<String> = list.iter().filter(|i| i.state == SessionState::Unknown && self.turning.contains(&i.session_id)).map(|i| i.session_id.clone()).collect();
        self.turning = list.iter().filter(|i| i.state.in_turn()).map(|i| i.session_id.clone()).chain(unknown).collect();
        *self.list = list;
    }

    /// 받은 목록 값의 `last_seq`를 적는다 (세션마다 가장 큰 것)
    fn saw(&mut self, i: &SessionInfo) {
        let seen = self.seen_seq.entry(i.session_id.clone()).or_default();
        *seen = (*seen).max(i.last_seq);
    }

    /// 이미 받은 목록 값보다 옛 값인가 (`last_seq`가 0이면 모른다)
    fn older(&self, i: &SessionInfo) -> bool {
        i.last_seq != 0 && self.seen_seq.get(&i.session_id).is_some_and(|&s| i.last_seq < s)
    }

    /// 턴을 마친 세션으로 넘긴다. 이미 넘긴 턴 끝과 같거나 옛 값이면 넘기지 않는다
    fn end_turn(&mut self, i: &SessionInfo, closed: bool) {
        if i.last_seq != 0 && self.ended_seq.get(&i.session_id).is_some_and(|&s| i.last_seq <= s) {
            return;
        }
        if i.last_seq != 0 {
            self.ended_seq.insert(i.session_id.clone(), i.last_seq);
        }
        self.ended.push(Ended::of(i, closed));
    }

    /// 이 값에서 새로 생긴 답 대기 (처음 보는 요청 id: 본 것으로 적는다). 이미 받은 값보다 옛 값(다시 붙을 때 쌓여 있던 알림, 코어가 늦게 보낸
    /// 값)이면 없다: 그 답 대기는 이미 답했거나 받은 것이다
    fn new_waits(&mut self, info: &SessionInfo) -> Vec<NewWait> {
        if self.older(info) {
            return vec![];
        }
        let mut news = vec![];
        let alert = |request_id: &str, kind: &'static str, text: &str| NewWait { session_id: info.session_id.clone(), request_id: request_id.to_string(), kind, text: text.to_string() };
        for p in &info.pending_permissions {
            if self.known.insert(p.request_id.clone()) {
                let title = p.tool_call.title.clone().or_else(|| p.tool_call.name.clone()).unwrap_or_default();
                let kind = if p.tool_call.name.as_deref() == Some("ExitPlanMode") {
                    "plan"
                } else if crate::model::held_from(p).is_some() {
                    "held"
                } else {
                    "permission"
                };
                news.push(alert(&p.request_id, kind, &title));
            }
        }
        for e in &info.pending_elicitations {
            if self.known.insert(e.request_id.clone()) {
                news.push(alert(&e.request_id, "question", &e.message));
            }
        }
        news
    }

    /// 세션 하나가 바뀌었다. 새로 생긴 답 대기와 끝난 턴을 돌려준다
    pub fn update(&mut self, info: SessionInfo) -> Vec<NewWait> {
        use porchr_proto::SessionState;
        // 이미 받은 값보다 옛 값 (다시 붙거나 목록을 다시 읽을 때 그 답보다 먼저 와 쌓여 있던 알림, 코어가 늦게 보낸 값): 턴 끝은 넘기되 목록의
        // 값은 바꾸지 않는다 (`last_seq`가 작으면 더 앞에 뜬 값이다)
        let older = self.older(&info);
        let news = self.new_waits(&info);
        self.waits.extend(news.iter().cloned());
        // 턴 끝 (맨 위 주석): 턴 중이던 세션이 쉼·끝남이 됐다 (처음 보는 세션은 아니다, 모르는 상태는 턴 중을 바꾸지 않는다).
        // 사용자가 닫은 프로세스가 끝났으면 닫는 표시를 뗀다 (턴 중이었으면 그 턴 끝에 적는다)
        let closed = info.state == SessionState::Exited && self.closing.remove(&info.session_id);
        match info.state {
            s if s.in_turn() => {
                self.turning.insert(info.session_id.clone());
            }
            SessionState::Idle | SessionState::Exited if self.turning.remove(&info.session_id) => self.end_turn(&info, closed),
            _ => {}
        }
        self.saw(&info);
        match self.list.iter_mut().find(|i| i.session_id == info.session_id) {
            Some(_) if older => {}
            Some(old) => *old = info,
            // 목록에서 빠진 세션의 옛 값 (지워졌다): 되살리지 않는다
            None if older => {}
            None => self.list.push(info),
        }
        news
    }

    pub fn get(&self, id: &str) -> Option<&SessionInfo> {
        self.list.iter().find(|i| i.session_id == id)
    }

    /// 사용자가 이 화면에서 그 세션의 에이전트 프로세스를 닫는다 (`on` = true, app.rs가 `session.close`를 보내기 전에), 닫지 못했다 (false)
    pub fn note_closing(&mut self, id: &str, on: bool) {
        if on {
            self.closing.insert(id.to_string());
        } else {
            self.closing.remove(id);
        }
    }

    /// 지우는 중 표시를 붙이거나 뗀다 (porchr#25): UI가 지우기를 보낼 때 먼저 붙여 바로 보이게, 코어가 받지 않으면 뗀다.
    /// 코어의 `sessions.changed`가 오면 그 값으로 바뀐다
    pub fn set_deleting(&mut self, id: &str, on: bool) {
        if let Some(i) = self.list.iter_mut().find(|i| i.session_id == id) {
            i.deleting = on;
        }
    }

    /// 흐름 목록을 통째로 바꾼다 (붙을 때, 다시 붙을 때)
    pub fn set_flows(&mut self, flows: Vec<porchr_proto::FlowInfo>) {
        self.flows = flows;
    }

    /// 흐름 하나가 바뀌었다 (`flows.changed`)
    pub fn update_flow(&mut self, f: porchr_proto::FlowInfo) {
        match self.flows.iter_mut().find(|x| x.flow_id == f.flow_id) {
            Some(old) => *old = f,
            None => self.flows.push(f),
        }
    }

    /// 흐름이 없어졌다 (`flows.removed`: 첫 단계뿐인 흐름에서 거절)
    pub fn remove_flow(&mut self, flow_id: &str) {
        self.flows.retain(|f| f.flow_id != flow_id);
    }

    /// 이 세션이 단계인 흐름 (`/clear` 앞에 그 단계를 쓰던 세션도)
    pub fn flow_of(&self, session: &str) -> Option<&porchr_proto::FlowInfo> {
        self.flows.iter().find(|f| crate::flow_state::step_of(f, session).is_some())
    }


    /// 지금 세션 말고 답을 기다리는 세션 (먼저 만든 순)
    pub fn waiting_others(&self, current: &str) -> Vec<&SessionInfo> {
        let mut v: Vec<&SessionInfo> = self.list.iter().filter(|i| i.session_id != current && i.waiting() > 0).collect();
        v.sort_by_key(|i| i.created_ts);
        v
    }
}

/// 알림 방법 (`[ui] notify`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotifyMode {
    /// 터미널 벨. tmux는 창 목록에 표시한다 (monitor-bell)
    #[default]
    Bell,
    /// 데스크톱 알림 OSC 9 (Ghostty, iTerm2 등)
    Osc9,
    /// 데스크톱 알림 OSC 777 (Ghostty, rxvt 계열)
    Osc777,
    Off,
}

/// 어느 세션의 답 대기를 알리나 (`[ui] notify_scope`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotifyScope {
    /// 이 UI가 보는 세션만 (다른 세션은 그 세션을 보는 UI가 알린다. 머리줄에는 늘 보인다)
    #[default]
    This,
    All,
}

/// 알림 설정: 방법·범위와 종류마다 켜고 끄기. 언제 알릴지는 화면 플러그인이 `porchr.state().notify`로 읽어 따른다
#[derive(Debug, Clone)]
pub struct Notifier {
    pub mode: NotifyMode,
    pub scope: NotifyScope,
    /// 답 대기(권한 요청·질문·계획 승인·잡아 둔 글)를 알리나 (`[ui] notify_wait`, 기본 true)
    pub wait: bool,
    /// 사용자가 보낸 글로 연 턴이 끝나면 알리나 (`[ui] notify_turn_end`, 기본 true)
    pub turn_end: bool,
    /// 다른 porchr 세션이 보낸 글로 연 턴(main이 띄운 sub의 턴 등)이 끝나면 알리나 (`[ui] notify_message_turn_end`, 기본 false)
    pub message_turn_end: bool,
    /// 흐름 넘기기로 연 턴이 끝나면 알리나 (`[ui] notify_flow_turn_end`, 기본 false)
    pub flow_turn_end: bool,
    /// tmux 안이면 OSC 알림을 passthrough로 싼다 (`allow-passthrough`가 켜져 있어야 한다)
    pub in_tmux: bool,
}

/// 알림 글에서 제어 문자와 구분자(;)를 뺀다
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).map(|c| if c == ';' { ',' } else { c }).take(200).collect()
}

impl Default for Notifier {
    fn default() -> Self {
        Self { mode: NotifyMode::default(), scope: NotifyScope::default(), wait: true, turn_end: true, message_turn_end: false, flow_turn_end: false, in_tmux: false }
    }
}

impl Notifier {
    /// 플러그인이 낸 데스크톱 알림 (`porchr.desktop_notify(title, body)`): 방법(`[ui] notify`)과 tmux 감싸기는 엔진이 정한다.
    /// 벨이면 글은 쓰지 않는다
    pub fn sequence_for(&self, title: &str, body: &str) -> Option<String> {
        self.wrap(&clean(title), &clean(body))
    }

    /// `[ui] notify`의 이름 (`porchr.state().notify.method`)
    pub fn method_name(&self) -> &'static str {
        match self.mode {
            NotifyMode::Bell => "bell",
            NotifyMode::Osc9 => "osc9",
            NotifyMode::Osc777 => "osc777",
            NotifyMode::Off => "off",
        }
    }

    /// `[ui] notify_scope`의 이름
    pub fn scope_name(&self) -> &'static str {
        match self.scope {
            NotifyScope::This => "this",
            NotifyScope::All => "all",
        }
    }

    fn wrap(&self, title: &str, body: &str) -> Option<String> {
        let osc = match self.mode {
            NotifyMode::Off => return None,
            NotifyMode::Bell => return Some("\x07".into()),
            NotifyMode::Osc9 => format!("\x1b]9;{title}: {body}\x07"),
            NotifyMode::Osc777 => format!("\x1b]777;notify;{title};{body}\x07"),
        };
        if self.in_tmux {
            // tmux passthrough: ESC를 두 번 쓰고 DCS로 싼다
            return Some(format!("\x1bPtmux;{}\x1b\\", osc.replace('\x1b', "\x1b\x1b")));
        }
        Some(osc)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use porchr_proto::{PendingElicitation, PendingPermission, SessionState, ToolCallUpdate};

    pub fn info(id: &str, state: SessionState, created: u64, updated: u64) -> SessionInfo {
        SessionInfo {
            session_id: id.into(),
            agent: "claude".into(),
            cwd: "/w".into(),
            state,
            last_seq: 0,
            created_ts: created,
            started: true,
            permission_mode: None,
            pending_permissions: vec![],
            pending_elicitations: vec![],
            title: Some(format!("세션 {id}")),
            title_source: None,
            order: None,
            agent_session_id: None,
            forked_from: None,
            adopted_from: None,
            forked_to: vec![],
            updated_ts: Some(updated),
            cleared_from: None,
            cleared_to: vec![],
            parent_session_id: None,
            spawned_by: None,
            queued_messages: 0,
            flow_id: None,
            flow_step: None,
            flow_step_name: None,
            deleting: false,
            tokens: None,
            spec: None,
            launch_permission_mode: None,
            agent_permission_mode: None,
            turn: None,
            background_task_count: 0,
            compactions: 0,
        }
    }

    pub fn perm(id: &str) -> PendingPermission {
        PendingPermission {
            request_id: id.into(),
            tool_call: ToolCallUpdate { tool_call_id: "t".into(), title: Some("Bash ls".into()), ..Default::default() },
            options: vec![],
        }
    }

    #[test]
    fn new_waits_only_for_requests_that_appear_later() {
        let mut s = Sessions::default();
        let mut a = info("a", SessionState::AwaitingPermission, 1, 1);
        a.pending_permissions.push(perm("old"));
        s.set_all(vec![a.clone(), info("b", SessionState::Idle, 2, 2)]);
        assert!(s.update(a.clone()).is_empty(), "붙을 때 이미 기다리던 것은 알리지 않는다");
        a.pending_permissions.push(perm("new"));
        let news = s.update(a.clone());
        assert_eq!(news.len(), 1);
        assert_eq!((news[0].request_id.as_str(), news[0].kind, news[0].text.as_str()), ("new", "permission", "Bash ls"));
        let mut b = info("b", SessionState::AwaitingPermission, 2, 2);
        b.pending_elicitations.push(PendingElicitation { request_id: "q".into(), tool_call_id: None, message: "색은?".into() });
        assert_eq!(s.update(b).first().map(|n| (n.kind, n.text.as_str())), Some(("question", "색은?")));
        assert!(s.update(info("c", SessionState::Idle, 3, 3)).is_empty());
        assert_eq!(s.list.len(), 3, "새 세션은 목록에 더한다");
    }

    /// 턴을 마친 세션: 화면 플러그인에 넘길 사실. 턴 중 → 쉼·끝남마다 알림이 온 차례대로 (끝나자마자 다음 턴이 이어져도), 끝난 때의 턴(연 것·끝
    /// 까닭)·백그라운드 작업 수와 함께
    #[test]
    fn ended_lists_every_turn_end_in_order() {
        use porchr_proto::{TurnInfo, TurnOpener};
        let ids = |s: &Sessions| s.ended.iter().map(|e| (e.session_id.clone(), e.state)).collect::<Vec<_>>();
        let mut s = Sessions::default();
        s.set_all(vec![info("a", SessionState::Running, 1, 1), info("b", SessionState::Idle, 2, 2)]);
        s.update(info("a", SessionState::AwaitingPermission, 1, 2));
        assert!(s.ended.is_empty(), "답 대기는 아직 턴 중");
        let turn = |opener, stop: &str| Some(TurnInfo { opener, from_session_id: None, stop_reason: Some(stop.into()), is_error: false });
        s.update(SessionInfo { turn: turn(TurnOpener::User, "end_turn"), background_task_count: 2, ..info("a", SessionState::Idle, 1, 3) });
        s.update(info("a", SessionState::Running, 1, 4));
        s.update(SessionInfo { turn: turn(TurnOpener::Agent, "end_turn"), ..info("a", SessionState::Idle, 1, 5) });
        s.update(info("b", SessionState::Exited, 2, 3));
        s.update(info("c", SessionState::Idle, 3, 3));
        assert_eq!(ids(&s), vec![("a".into(), SessionState::Idle), ("a".into(), SessionState::Idle)], "턴이 없던 세션·처음 보는 세션은 아니다");
        assert_eq!((s.ended[0].turn.as_ref().map(|t| t.opener), s.ended[0].background_task_count), (Some(TurnOpener::User), 2), "끝난 때의 값");
        assert_eq!((s.ended[1].turn.as_ref().map(|t| t.opener), s.ended[1].background_task_count), (Some(TurnOpener::Agent), 0));
        s.ended.clear();
        s.update(info("b", SessionState::Running, 2, 4));
        s.update(info("b", SessionState::Unknown, 2, 5));
        s.update(info("b", SessionState::Exited, 2, 6));
        assert_eq!(ids(&s), vec![("b".into(), SessionState::Exited)], "모르는 상태를 거쳐도");
        assert!(!s.ended[0].closed);
        // 사용자가 이 화면에서 닫은 프로세스: 끝남이 된 턴 끝에 표시, 한 번만
        s.ended.clear();
        s.update(info("b", SessionState::Running, 2, 7));
        s.note_closing("b", true);
        s.update(info("b", SessionState::Exited, 2, 8));
        s.update(info("b", SessionState::Running, 2, 9));
        s.update(info("b", SessionState::Exited, 2, 10));
        assert_eq!(s.ended.iter().map(|e| e.closed).collect::<Vec<_>>(), vec![true, false]);
        // 쉬던 세션을 닫으면 턴 끝은 없고 표시만 뗀다
        s.ended.clear();
        s.note_closing("a", true);
        s.update(info("a", SessionState::Exited, 1, 6));
        s.update(info("a", SessionState::Running, 1, 7));
        s.update(info("a", SessionState::Exited, 1, 8));
        assert_eq!(s.ended.iter().map(|e| e.closed).collect::<Vec<_>>(), vec![false]);
    }

    /// 다시 붙을 때(목록을 통째로 받을 때) 그사이 턴을 마친 세션: 앞에 턴 중이던 세션이 지금 턴 밖이고 그 턴의 끝 까닭이 있으면 턴을 마친
    /// 세션으로 넘긴다. 턴이 없으면(코어가 다시 떴다)·끝 까닭이 없으면·아직 턴 중이면·처음 붙을 때는 아니다
    #[test]
    fn ended_turns_survive_a_reconnect() {
        use porchr_proto::{TurnInfo, TurnOpener};
        let done = Some(TurnInfo { opener: TurnOpener::User, from_session_id: None, stop_reason: Some("end_turn".into()), is_error: false });
        let open = Some(TurnInfo { opener: TurnOpener::User, from_session_id: None, stop_reason: None, is_error: false });
        let mut s = Sessions::default();
        s.set_all(vec![SessionInfo { turn: done.clone(), ..info("old", SessionState::Idle, 1, 1) }]);
        assert!(s.ended.is_empty(), "처음 붙을 때 이미 쉬던 것은 아니다");
        s.set_all(vec![
            info("a", SessionState::Running, 1, 1),
            info("b", SessionState::Running, 2, 2),
            info("c", SessionState::Running, 3, 3),
            info("d", SessionState::Running, 4, 4),
            info("e", SessionState::Running, 5, 5),
        ]);
        s.note_closing("e", true);
        s.set_all(vec![
            SessionInfo { turn: done.clone(), background_task_count: 1, ..info("a", SessionState::Idle, 1, 2) },
            info("b", SessionState::Exited, 2, 3),
            SessionInfo { turn: open.clone(), ..info("c", SessionState::Idle, 3, 4) },
            SessionInfo { turn: open, ..info("d", SessionState::Running, 4, 5) },
            SessionInfo { turn: done, ..info("e", SessionState::Exited, 5, 6) },
        ]);
        let got: Vec<(String, SessionState, u32, bool)> = s.ended.iter().map(|e| (e.session_id.clone(), e.state, e.background_task_count, e.closed)).collect();
        assert_eq!(got, vec![("a".into(), SessionState::Idle, 1, false), ("e".into(), SessionState::Exited, 0, true)], "b는 턴이 없다(코어가 다시 떴다), c는 끝 까닭이 없다, d는 아직 턴 중");
        s.ended.clear();
        s.update(SessionInfo { turn: None, ..info("d", SessionState::Idle, 4, 6) });
        assert_eq!(s.ended.len(), 1, "아직 턴 중이던 d는 그대로 턴 중");
    }

    /// 목록을 다시 받을 때(`set_all`·`reload`) 그 답보다 먼저 와 쌓여 있던 옛 목록 알림이 뒤에 들어와도 같은 턴 끝을 두 번 넘기지 않고, 이미 답한 권한 요청을
    /// 새 답 대기로 넘기지 않는다 (세션의 `last_seq`로 가린다). 코어가 늦게 보낸 옛 값(쉼, 그 턴의 끝)은 아직 넘기지 않은 턴 끝이면 넘긴다
    #[test]
    fn older_list_notices_do_not_repeat_turn_ends_or_waits() {
        use porchr_proto::{TurnInfo, TurnOpener};
        use crate::sessions::tests::perm;
        let at = |state, seq: u64, stop: Option<&str>| SessionInfo {
            last_seq: seq,
            turn: Some(TurnInfo { opener: TurnOpener::User, from_session_id: None, stop_reason: stop.map(String::from), is_error: false }),
            ..info("x", state, 1, seq)
        };
        // 턴 중에 끊겼다. 다시 붙는 사이 턴 중 알림(작업 수가 바뀜)과 쉼 알림이 쌓였고, 목록은 쉼
        let mut s = Sessions::default();
        s.set_all(vec![at(SessionState::Running, 10, None)]);
        s.set_all(vec![at(SessionState::Idle, 12, Some("end_turn"))]);
        s.update(at(SessionState::Running, 11, None));
        s.update(at(SessionState::Idle, 12, Some("end_turn")));
        assert_eq!(s.ended.len(), 1, "같은 턴 끝은 한 번: {:?}", s.ended);
        // 끊긴 사이 생겼다 답한 권한 요청: 쌓인 옛 알림으로 새 답 대기가 되지 않는다
        let mut waiting = at(SessionState::AwaitingPermission, 11, None);
        waiting.pending_permissions.push(perm("p1"));
        let mut s = Sessions::default();
        s.set_all(vec![at(SessionState::Idle, 9, Some("end_turn"))]);
        s.set_all(vec![at(SessionState::Idle, 13, Some("end_turn"))]);
        assert!(s.update(waiting).is_empty(), "이미 답한 요청");
        assert!(s.waits.is_empty());
        // 코어가 늦게 보낸 옛 값: 다음 턴(13)을 먼저 받고 앞 턴의 끝(12)이 늦게 오면 그 턴 끝은 넘긴다, 그 뒤 지금 값(13)
        let mut s = Sessions::default();
        s.set_all(vec![at(SessionState::Running, 10, None)]);
        s.update(at(SessionState::Running, 13, None));
        s.update(at(SessionState::Idle, 12, Some("end_turn")));
        s.update(at(SessionState::Running, 13, None));
        assert_eq!(s.ended.iter().map(|e| e.turn.as_ref().and_then(|t| t.stop_reason.clone())).collect::<Vec<_>>(), vec![Some("end_turn".to_string())]);
        // 늦게 온 옛 턴 중 값 뒤에 지금 값(쉼)을 다시 보내도 한 번
        s.update(at(SessionState::Idle, 15, Some("end_turn")));
        s.update(at(SessionState::Running, 14, None));
        s.update(at(SessionState::Idle, 15, Some("end_turn")));
        assert_eq!(s.ended.len(), 2, "{:?}", s.ended);
    }

    /// 목록을 다시 받으면(다시 붙을 때, 목록 알림이 빠졌을 때) 그사이 새로 생긴 답 대기는 알린다: 이미 안 요청은 빼고, 다시 받아도 한 번.
    /// 처음 받은 목록의 답 대기는 알리지 않는다. 다시 읽은 목록보다 먼저 와 쌓여 있던 옛 알림은 목록의 값을 되돌리지 않는다
    #[test]
    fn a_reloaded_list_tells_the_waits_that_appeared_meanwhile() {
        let mut s = Sessions::default();
        let mut a = info("a", SessionState::AwaitingPermission, 1, 1);
        a.pending_permissions.push(perm("old"));
        s.set_all(vec![a.clone(), info("b", SessionState::Idle, 2, 2)]);
        assert!(s.waits.is_empty(), "처음 받은 목록");
        a.pending_permissions.push(perm("new"));
        let mut b = SessionInfo { last_seq: 5, ..info("b", SessionState::AwaitingPermission, 2, 3) };
        b.pending_elicitations.push(PendingElicitation { request_id: "q".into(), tool_call_id: None, message: "색은?".into() });
        s.reload(vec![a.clone(), b.clone()]);
        let got: Vec<(&str, &str, &str)> = s.waits.iter().map(|w| (w.session_id.as_str(), w.request_id.as_str(), w.kind)).collect();
        assert_eq!(got, vec![("a", "new", "permission"), ("b", "q", "question")]);
        s.waits.clear();
        s.reload(vec![a.clone(), b.clone()]);
        assert!(s.waits.is_empty(), "다시 받아도 한 번");
        assert!(s.update(a).is_empty());
        // 목록을 묻는 사이 쌓여 있던 옛 값 (쉼, seq 4): 목록의 값(답 대기, seq 5)을 되돌리지 않는다
        s.update(SessionInfo { last_seq: 4, ..info("b", SessionState::Idle, 2, 2) });
        assert_eq!(s.get("b").map(|i| (i.state, i.last_seq)), Some((SessionState::AwaitingPermission, 5)));
        s.update(SessionInfo { last_seq: 6, ..info("b", SessionState::Idle, 2, 4) });
        assert_eq!(s.get("b").map(|i| i.state), Some(SessionState::Idle), "새 값은 그대로");
    }

    /// 플러그인이 낸 데스크톱 알림: 방법은 `[ui] notify`, 글은 제어 문자·구분자를 뺀다, tmux 안이면 감싼다
    #[test]
    fn plugin_desktop_notify_sequence() {
        let n = |mode, in_tmux| Notifier { mode, in_tmux, ..Default::default() };
        assert_eq!(n(NotifyMode::Bell, false).sequence_for("t", "b").as_deref(), Some("\x07"));
        assert_eq!(n(NotifyMode::Off, false).sequence_for("t", "b"), None);
        assert_eq!(n(NotifyMode::Osc9, false).sequence_for("porchr · 일", "턴;끝\x1b").as_deref(), Some("\x1b]9;porchr · 일: 턴,끝\x07"));
        assert_eq!(n(NotifyMode::Osc777, false).sequence_for("a;b", "c").as_deref(), Some("\x1b]777;notify;a,b;c\x07"));
        assert_eq!(n(NotifyMode::Osc9, true).sequence_for("t", "b").as_deref(), Some("\x1bPtmux;\x1b\x1b]9;t: b\x07\x1b\\"));
        let d = Notifier::default();
        assert_eq!((d.method_name(), d.scope_name(), d.turn_end), ("bell", "this", true));
    }

    #[test]
    fn waiting_others_leave_out_the_current_session() {
        // 세션 고르기 창의 차례(답 대기 → 턴 중 → 최근)는 화면 플러그인 (code_sessions_tests.rs)
        let mut s = Sessions::default();
        let mut w = info("w", SessionState::AwaitingPermission, 1, 1);
        w.pending_permissions.push(perm("r"));
        s.set_all(vec![info("old", SessionState::Idle, 1, 10), info("run", SessionState::Running, 2, 5), w, info("new", SessionState::Idle, 3, 20)]);
        assert_eq!(s.waiting_others("w").len(), 0);
        assert_eq!(s.waiting_others("old").len(), 1);
    }
}
