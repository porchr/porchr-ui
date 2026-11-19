//! 여러 세션 (p1-plan 단계 3, F4, ADR-0015): 세션 목록, 고르기 창, 다른 세션의 답 대기, 알림.
//!
//! - 목록은 붙을 때 `session.list`로 받고, 코어가 모든 연결에 보내는 `sessions.changed`로 고친다
//! - 새 권한 요청·질문이 생기면 알린다 (벨·OSC 9·OSC 777, 설정 `[ui] notify`). 붙을 때 이미 기다리던 것은 알리지 않는다
//! - 턴이 끝나도 알린다 (로드맵 8b I8, `[ui] notify_turn_end = false`로 끈다). 이 UI가 보는 세션은 턴 끝 이벤트(`turn_ended`)로
//!   ([`turn_end_alert`]: 멈춘 턴은 알리지 않고, 오류·프로세스 끝남은 글을 가른다). 다른 세션(`notify_scope = "all"`)은 이벤트를 받지 않아
//!   상태 변화로: 턴 중(도는 중·답 대기)이던 세션이 쉼·끝남이 되면 (보내기 실패처럼 턴 없이 쉼으로 돌아온 것도 끝으로 센다, 검토 R3)
//! - 고르기 창: 답을 기다리는 세션 → 턴이 도는 세션 → 최근 순. 글을 치면 이름·폴더·id로 거른다

use crate::input::TextInput;
use porchr_proto::SessionInfo;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::HashSet;

#[derive(Debug, Default)]
pub struct Sessions {
    pub list: Vec<SessionInfo>,
    /// 흐름들 (`flow.list`·`flows.changed`·`flows.removed`, ADR-0036, 로드맵 P4-3b). 세션을 바꿔도 남는다
    pub flows: Vec<porchr_proto::FlowInfo>,
    /// 세션 트리의 폴더 차례 (`folder.order`·`folders.changed`, 로드맵 U-a): 여기 있는 폴더가 이 차례로 위에, 없는 폴더는 그 뒤 이름순
    pub folder_order: Vec<String>,
    /// 이미 본 기다리는 요청 id (새로 생긴 것만 알린다)
    known: HashSet<String>,
    /// 마지막으로 본 상태가 턴 중이던 세션 (모르는 상태는 이것을 바꾸지 않는다: 더 새 코어의 턴 중 상태를 거쳐도 끝을 놓치지 않게, 검토 R4)
    turning: HashSet<String>,
    /// 턴을 마친 세션 (턴 중 → 쉼·끝남, 알림이 온 차례대로): 화면 플러그인에 `on_ui("sessions", { ended })`로 넘기고 비운다 (로드맵 UP-5c).
    /// 그릴 때 본 목록끼리 맞대면 끝나자마자 다음 턴이 이어진 것(쌓인 글)을 놓친다
    pub ended: Vec<(String, porchr_proto::SessionState)>,
}

/// 알릴 일: 새로 생긴 답 대기나 끝난 턴
#[derive(Debug, Clone, PartialEq)]
pub struct NewWait {
    pub session_id: String,
    /// 세션 이름 (없으면 id 앞 8글자)
    pub label: String,
    /// 무엇인가 ("권한 요청: Bash ls", "질문: …", "턴이 끝났다")
    pub what: String,
    pub kind: AlertKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    /// 권한 요청·질문·계획 승인을 기다린다
    Wait,
    /// 턴이 끝났다 (로드맵 8b I8)
    TurnEnd,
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

/// 이름 앞 출처 아이콘 (트리·머리줄·세션 고르기, porchr#10): fork한 세션(porchr 세션 fork, fork로 이어받기)은 ⑂, 이어받은 세션은 ⤷.
/// 앞 세션 쪽(`forkedTo`)과 `/clear`로 갈린 세션은 없다
pub fn origin_icon(i: &SessionInfo) -> Option<&'static str> {
    use crate::icons::{get, Icon};
    match &i.adopted_from {
        Some(a) if a.fork => Some(get(Icon::Forked)),
        Some(_) => Some(get(Icon::Adopted)),
        None => i.forked_from.as_ref().map(|_| get(Icon::Forked)),
    }
}

/// 출처 아이콘을 붙인 이름 (트리·세션 고르기): `⑂ 이름`
pub fn label_with_icon(i: &SessionInfo) -> String {
    match origin_icon(i) {
        Some(ic) => format!("{ic} {}", label(i)),
        None => label(i),
    }
}

impl Sessions {
    /// 목록을 통째로 바꾼다. 지금 기다리는 것은 알리지 않는다
    pub fn set_all(&mut self, list: Vec<SessionInfo>) {
        for i in &list {
            self.known.extend(pending_ids(i).cloned());
        }
        self.turning = list.iter().filter(|i| i.state.in_turn()).map(|i| i.session_id.clone()).collect();
        self.list = list;
    }

    /// 세션 하나가 바뀌었다. 새로 생긴 답 대기와 끝난 턴을 돌려준다
    pub fn update(&mut self, info: SessionInfo) -> Vec<NewWait> {
        use porchr_proto::SessionState;
        let mut news = vec![];
        let alert = |what: String, kind| NewWait { session_id: info.session_id.clone(), label: label(&info), what, kind };
        for p in &info.pending_permissions {
            if self.known.insert(p.request_id.clone()) {
                let title = p.tool_call.title.clone().or_else(|| p.tool_call.name.clone()).unwrap_or_default();
                let what = if p.tool_call.name.as_deref() == Some("ExitPlanMode") {
                    t!("sessions.plan_approval")
                } else if crate::model::held_from(p).is_some() {
                    t!("sessions.held", title = title)
                } else {
                    t!("sessions.permission", title = title)
                };
                news.push(alert(what.into_owned(), AlertKind::Wait));
            }
        }
        for e in &info.pending_elicitations {
            if self.known.insert(e.request_id.clone()) {
                news.push(alert(t!("sessions.question", message = e.message).into_owned(), AlertKind::Wait));
            }
        }
        // 턴 끝 (다른 세션용, 맨 위 주석): 턴 중이던 세션이 쉼·끝남이 됐다 (처음 보는 세션, 모르는 상태는 알리지 않는다)
        if matches!(info.state, SessionState::Idle | SessionState::Exited) && self.turning.contains(&info.session_id) {
            self.ended.push((info.session_id.clone(), info.state));
        }
        match info.state {
            s if s.in_turn() => {
                self.turning.insert(info.session_id.clone());
            }
            SessionState::Idle if self.turning.remove(&info.session_id) => news.push(alert(t!("sessions.turn_ended").into_owned(), AlertKind::TurnEnd)),
            SessionState::Exited if self.turning.remove(&info.session_id) => news.push(alert(t!("sessions.agent_exited").into_owned(), AlertKind::TurnEnd)),
            _ => {}
        }
        match self.list.iter_mut().find(|i| i.session_id == info.session_id) {
            Some(old) => *old = info,
            None => self.list.push(info),
        }
        news
    }

    pub fn get(&self, id: &str) -> Option<&SessionInfo> {
        self.list.iter().find(|i| i.session_id == id)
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

    /// 고르기 창의 순서: 답을 기다리는 세션 → 턴이 도는 세션 → 최근 활동 순
    pub fn ordered(&self) -> Vec<&SessionInfo> {
        let mut v: Vec<&SessionInfo> = self.list.iter().collect();
        v.sort_by_key(|i| {
            let rank = if i.waiting() > 0 {
                0
            } else if i.state.in_turn() {
                1
            } else {
                2
            };
            (rank, std::cmp::Reverse(i.updated_ts.unwrap_or(i.created_ts)))
        });
        v
    }

    /// 지금 세션 말고 답을 기다리는 세션 (먼저 만든 순)
    pub fn waiting_others(&self, current: &str) -> Vec<&SessionInfo> {
        let mut v: Vec<&SessionInfo> = self.list.iter().filter(|i| i.session_id != current && i.waiting() > 0).collect();
        v.sort_by_key(|i| i.created_ts);
        v
    }
}

/// 이 UI가 보는 세션의 턴 끝 이벤트 → 알릴 일 (로드맵 8b I8, 검토 R3). 멈춘 턴(`cancelled`: 사용자가 멈췄거나 다른 곳에서 지웠다)은
/// 알리지 않는다. 에이전트 글은 넣지 않는다 (잘라 넣으면 PHILOSOPHY 1번)
pub fn turn_end_alert(info: &SessionInfo, t: &porchr_proto::TurnEnded) -> Option<NewWait> {
    let what = match t.stop_reason.as_str() {
        "cancelled" => return None,
        "process_exited" => t!("sessions.agent_exited"),
        _ if t.is_error => t!("sessions.turn_failed"),
        _ => t!("sessions.turn_ended"),
    };
    Some(NewWait { session_id: info.session_id.clone(), label: label(info), what: what.into_owned(), kind: AlertKind::TurnEnd })
}

/// 고르기 창 (오버레이)
#[derive(Debug, Default)]
pub struct Picker {
    pub filter: TextInput,
    pub cursor: usize,
    /// 마지막으로 그린 목록 높이 (줄 수). Ctrl+d·Ctrl+u가 그 절반씩 뛴다. 그리기 전이면 0
    pub shown: std::cell::Cell<usize>,
}

#[derive(Debug, PartialEq)]
pub enum PickerOutcome {
    Close,
    /// 걸러진 줄의 위치
    Select(usize),
    Handled,
}

impl Picker {
    /// 걸러진 줄: 이름·폴더·id에 거르는 글이 들어 있다 (대소문자 무시)
    pub fn rows<'a>(&self, sessions: &'a Sessions) -> Vec<&'a SessionInfo> {
        let f = self.filter.text().trim().to_lowercase();
        sessions
            .ordered()
            .into_iter()
            .filter(|i| f.is_empty() || format!("{} {} {}", label(i), i.cwd, i.session_id).to_lowercase().contains(&f))
            .collect()
    }

    /// 반 화면: 그린 높이의 절반 (그리기 전이면 10줄의 절반)
    fn half(&self) -> usize {
        match self.shown.get() {
            0 => 5,
            h => (h / 2).max(1),
        }
    }

    pub fn key(&mut self, key: &KeyEvent, rows: usize) -> PickerOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let moved = |d: isize, cursor: &mut usize| {
            if rows > 0 {
                *cursor = (*cursor as isize + d).clamp(0, rows as isize - 1) as usize;
            }
        };
        match key.code {
            KeyCode::Esc => return PickerOutcome::Close,
            KeyCode::Char('o') if ctrl => return PickerOutcome::Close,
            KeyCode::Enter => return if rows > 0 { PickerOutcome::Select(self.cursor.min(rows - 1)) } else { PickerOutcome::Handled },
            KeyCode::Up => moved(-1, &mut self.cursor),
            KeyCode::Down => moved(1, &mut self.cursor),
            KeyCode::Char('p') if ctrl => moved(-1, &mut self.cursor),
            KeyCode::Char('n') if ctrl => moved(1, &mut self.cursor),
            // 반 화면 (LazyVim snacks picker의 list_scroll_down·up)
            KeyCode::Char('d') if ctrl => moved(self.half() as isize, &mut self.cursor),
            KeyCode::Char('u') if ctrl => moved(-(self.half() as isize), &mut self.cursor),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => moved(isize::MAX / 2, &mut self.cursor),
            KeyCode::Backspace => {
                self.filter.backspace();
                self.cursor = 0;
            }
            KeyCode::Char('w') if ctrl => {
                self.filter.delete_word_back();
                self.cursor = 0;
            }
            KeyCode::Char('c') if ctrl => {
                self.filter.clear();
                self.cursor = 0;
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                self.filter.insert_char(c);
                self.cursor = 0;
            }
            _ => {}
        }
        PickerOutcome::Handled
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

#[derive(Debug, Clone)]
pub struct Notifier {
    pub mode: NotifyMode,
    pub scope: NotifyScope,
    /// 턴이 끝나도 알리나 (`[ui] notify_turn_end`, 기본 true)
    pub turn_end: bool,
    /// tmux 안이면 OSC 알림을 passthrough로 싼다 (`allow-passthrough`가 켜져 있어야 한다)
    pub in_tmux: bool,
}

/// 알림 글에서 제어 문자와 구분자(;)를 뺀다
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).map(|c| if c == ';' { ',' } else { c }).take(200).collect()
}

impl Default for Notifier {
    fn default() -> Self {
        Self { mode: NotifyMode::default(), scope: NotifyScope::default(), turn_end: true, in_tmux: false }
    }
}

impl Notifier {
    pub fn wants(&self, w: &NewWait, current: &str) -> bool {
        self.mode != NotifyMode::Off
            && (self.scope == NotifyScope::All || w.session_id == current)
            && (w.kind != AlertKind::TurnEnd || self.turn_end)
    }

    /// 터미널에 쓸 글 (없으면 알리지 않는다)
    pub fn sequence(&self, w: &NewWait) -> Option<String> {
        self.wrap(&format!("porchr · {}", clean(&w.label)), &clean(&w.what))
    }

    /// 플러그인이 낸 데스크톱 알림 (`porchr.desktop_notify(title, body)`, 로드맵 UP-5c): 방법(`[ui] notify`)과 tmux 감싸기는 엔진이 정한다.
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
        assert_eq!(news[0].what, "권한 요청: Bash ls");
        assert_eq!(news[0].label, "세션 a");
        let mut b = info("b", SessionState::AwaitingPermission, 2, 2);
        b.pending_elicitations.push(PendingElicitation { request_id: "q".into(), tool_call_id: None, message: "색은?".into() });
        assert_eq!(s.update(b).first().map(|n| n.what.as_str()), Some("질문: 색은?"));
        assert!(s.update(info("c", SessionState::Idle, 3, 3)).is_empty());
        assert_eq!(s.list.len(), 3, "새 세션은 목록에 더한다");
    }

    /// 턴 끝 알림 (로드맵 8b I8): 턴 중 → 쉼·끝남일 때만
    #[test]
    fn turn_end_alerts_on_leaving_a_turn() {
        let mut s = Sessions::default();
        s.set_all(vec![info("a", SessionState::Running, 1, 1), info("b", SessionState::Idle, 2, 2)]);
        let ends = |v: Vec<NewWait>| v.into_iter().filter(|w| w.kind == AlertKind::TurnEnd).map(|w| (w.session_id, w.what)).collect::<Vec<_>>();
        assert_eq!(ends(s.update(info("a", SessionState::AwaitingPermission, 1, 2))), vec![], "답 대기는 아직 턴 중");
        assert_eq!(ends(s.update(info("a", SessionState::Idle, 1, 3))), vec![("a".into(), "턴이 끝났다".into())]);
        assert_eq!(ends(s.update(info("a", SessionState::Idle, 1, 4))), vec![], "쉼 → 쉼은 아니다");
        assert_eq!(ends(s.update(info("b", SessionState::Exited, 2, 3))), vec![], "턴이 없었으면 끝남도 아니다");
        s.update(info("b", SessionState::Running, 2, 4));
        assert_eq!(ends(s.update(info("b", SessionState::Exited, 2, 5))), vec![("b".into(), "에이전트가 턴 도중에 끝났다".into())]);
        assert_eq!(ends(s.update(info("c", SessionState::Idle, 3, 3))), vec![], "처음 보는 세션");
        s.update(info("a", SessionState::Running, 1, 5));
        assert_eq!(ends(s.update(info("a", SessionState::Unknown, 1, 6))), vec![], "모르는 상태는 알리지 않는다");
        assert_eq!(ends(s.update(info("a", SessionState::Idle, 1, 7))), vec![("a".into(), "턴이 끝났다".into())], "모르는 상태를 거쳐도 턴 끝을 놓치지 않는다 (검토 R4)");
        let mut t = Sessions::default();
        t.set_all(vec![info("r", SessionState::Running, 1, 1)]);
        assert_eq!(ends(t.update(info("r", SessionState::Idle, 1, 2))).len(), 1, "붙을 때 이미 돌던 턴도 끝나면 알린다");
    }

    /// 턴을 마친 세션 (로드맵 UP-5c): 화면 플러그인에 넘길 사실. 턴 중 → 쉼·끝남마다 알림이 온 차례대로 (끝나자마자 다음 턴이 이어져도)
    #[test]
    fn ended_lists_every_turn_end_in_order() {
        let mut s = Sessions::default();
        s.set_all(vec![info("a", SessionState::Running, 1, 1), info("b", SessionState::Idle, 2, 2)]);
        s.update(info("a", SessionState::AwaitingPermission, 1, 2));
        assert!(s.ended.is_empty(), "답 대기는 아직 턴 중");
        s.update(info("a", SessionState::Idle, 1, 3));
        s.update(info("a", SessionState::Running, 1, 4));
        s.update(info("a", SessionState::Idle, 1, 5));
        s.update(info("b", SessionState::Exited, 2, 3));
        s.update(info("c", SessionState::Idle, 3, 3));
        assert_eq!(s.ended, vec![("a".into(), SessionState::Idle), ("a".into(), SessionState::Idle)], "턴이 없던 세션·처음 보는 세션은 아니다");
        s.ended.clear();
        s.update(info("b", SessionState::Running, 2, 4));
        s.update(info("b", SessionState::Unknown, 2, 5));
        s.update(info("b", SessionState::Exited, 2, 6));
        assert_eq!(s.ended, vec![("b".into(), SessionState::Exited)], "모르는 상태를 거쳐도");
    }

    /// 플러그인이 낸 데스크톱 알림 (로드맵 UP-5c): 방법은 `[ui] notify`, 글은 제어 문자·구분자를 뺀다, tmux 안이면 감싼다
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

    /// 이 UI가 보는 세션의 턴 끝 이벤트 (검토 R3)
    #[test]
    fn turn_end_event_alerts() {
        use porchr_proto::TurnEnded;
        let i = info("a", SessionState::Idle, 1, 1);
        let what = |t: TurnEnded| turn_end_alert(&i, &t).map(|w| w.what);
        assert_eq!(what(TurnEnded::new("end_turn", false)).as_deref(), Some("턴이 끝났다"));
        assert_eq!(what(TurnEnded::new("cancelled", false)), None, "멈춘 턴은 알리지 않는다");
        assert_eq!(what(TurnEnded::new("process_exited", true)).as_deref(), Some("에이전트가 턴 도중에 끝났다"));
        assert_eq!(what(TurnEnded::new("max_turn_requests", true)).as_deref(), Some("턴이 오류로 끝났다"));
        assert_eq!(turn_end_alert(&i, &TurnEnded::new("end_turn", false)).unwrap().kind, AlertKind::TurnEnd);
    }

    #[test]
    fn order_waiting_running_then_recent() {
        let mut s = Sessions::default();
        let mut w = info("w", SessionState::AwaitingPermission, 1, 1);
        w.pending_permissions.push(perm("r"));
        s.set_all(vec![info("old", SessionState::Idle, 1, 10), info("run", SessionState::Running, 2, 5), w, info("new", SessionState::Idle, 3, 20)]);
        let ids: Vec<&str> = s.ordered().iter().map(|i| i.session_id.as_str()).collect();
        assert_eq!(ids, vec!["w", "run", "new", "old"]);
        assert_eq!(s.waiting_others("w").len(), 0);
        assert_eq!(s.waiting_others("old").len(), 1);
    }

    #[test]
    fn picker_filters_and_moves() {
        let mut s = Sessions::default();
        s.set_all(vec![info("aaaa1111", SessionState::Idle, 1, 1), info("bbbb2222", SessionState::Idle, 2, 2)]);
        let mut p = Picker::default();
        assert_eq!(p.rows(&s).len(), 2);
        let k = |c| KeyEvent::new(c, KeyModifiers::NONE);
        p.key(&k(KeyCode::Down), 2);
        assert_eq!(p.key(&k(KeyCode::Enter), 2), PickerOutcome::Select(1));
        for c in "aaaa".chars() {
            p.key(&k(KeyCode::Char(c)), 2);
        }
        assert_eq!(p.cursor, 0, "거르면 처음으로");
        assert_eq!(p.rows(&s).iter().map(|i| i.session_id.as_str()).collect::<Vec<_>>(), vec!["aaaa1111"]);
        p.key(&KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL), 1);
        for c in "세션 b".chars() {
            p.key(&k(KeyCode::Char(c)), 1);
        }
        assert_eq!(p.rows(&s).iter().map(|i| i.session_id.as_str()).collect::<Vec<_>>(), vec!["bbbb2222"], "한글 이름으로도 거른다");
        assert_eq!(p.key(&k(KeyCode::Esc), 0), PickerOutcome::Close);
    }

    /// Ctrl+d·Ctrl+u: 그린 목록 높이의 절반씩 (거르는 글은 그대로)
    #[test]
    fn picker_half_page_with_ctrl_d_u() {
        let mut p = Picker::default();
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        p.shown.set(10);
        p.key(&ctrl('d'), 30);
        assert_eq!(p.cursor, 5);
        p.key(&ctrl('d'), 30);
        p.key(&ctrl('d'), 30);
        assert_eq!(p.cursor, 15);
        p.key(&ctrl('u'), 30);
        assert_eq!(p.cursor, 10);
        p.key(&ctrl('d'), 12);
        assert_eq!(p.cursor, 11, "끝에서 멈춘다");
        for _ in 0..5 {
            p.key(&ctrl('u'), 12);
        }
        assert_eq!(p.cursor, 0, "처음에서 멈춘다");
        assert_eq!(p.filter.text(), "", "거르는 글에 들어가지 않는다");
    }

    #[test]
    fn notification_sequences() {
        let w = NewWait { session_id: "a".into(), label: "작업;하나".into(), what: "권한 요청: Bash\nls".into(), kind: AlertKind::Wait };
        let mut n = Notifier::default();
        assert_eq!(n.sequence(&w).as_deref(), Some("\x07"));
        n.mode = NotifyMode::Osc9;
        assert_eq!(n.sequence(&w).as_deref(), Some("\x1b]9;porchr · 작업,하나: 권한 요청: Bashls\x07"));
        n.mode = NotifyMode::Osc777;
        n.in_tmux = true;
        assert_eq!(n.sequence(&w).as_deref(), Some("\x1bPtmux;\x1b\x1b]777;notify;porchr · 작업,하나;권한 요청: Bashls\x07\x1b\\"));
        assert!(n.wants(&w, "a") && !n.wants(&w, "b"), "기본은 이 세션만");
        n.scope = NotifyScope::All;
        assert!(n.wants(&w, "b"));
        let end = NewWait { kind: AlertKind::TurnEnd, ..w.clone() };
        assert!(n.wants(&end, "a"), "턴 끝도 기본으로 알린다");
        n.turn_end = false;
        assert!(!n.wants(&end, "a") && n.wants(&w, "a"), "notify_turn_end = false는 턴 끝만 끈다");
        n.mode = NotifyMode::Off;
        assert!(!n.wants(&w, "a"));
    }
}
