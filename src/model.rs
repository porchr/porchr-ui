//! 이벤트 → 블록 목록과 세션 상태 (UI의 model). 화면 크기와 상관없는 순수한 상태다.
//!
//! 이벤트 모양은 ADR-0014 (ACP v1 `session/update` + porchr 확장). 알림은 [`RawEvent`]로 받고 `typed()`로 푼다.
//! 모르는 종류(더 새 코어가 보낸 것)는 seq만 기억하고 무시한다 (ADR-0012).
//!
//! | 이벤트 | 화면 |
//! |---|---|
//! | `user_message_chunk` | 사용자 블록 |
//! | `agent_message_chunk` | 에이전트 글 블록. 같은 `messageId`의 조각은 한 블록에 모은다 |
//! | `agent_thought_chunk` | 접힌 생각 블록 (`messageId`로 모으는 것은 같다) |
//! | `tool_call` / `tool_call_update` | 도구 블록 (제목, 상태, diff 요약, 결과 첫 줄) |
//! | `plan` | 계획 블록 (할 일마다 상태 표시) |
//! | `permission_request` / `permission_resolved` | 권한 블록 + 기다리는 요청 목록 (답 창) |
//! | `elicitation_request` / `elicitation_resolved` | 질문 블록 + 기다리는 요청 목록 (답 창) |
//! | `turn_ended`, `error` | 턴 끝 줄, 오류 블록 |
//! | `session_state`, `usage_update`, `rate_limit` | 블록 없이 머리줄·에이전트 줄 |
//! | `available_commands_update` | 블록 없이 목록만 (자동완성, complete.rs) |
//! | `prompt_suggestion` | 블록 없이 다음 질문 추천만 (입력창에 흐리게, 다음 턴이 시작되면 지운다) |

use porchr_proto::{
    AvailableCommand, ContentBlock, ContentChunk, Decision, Diff, ElicitationAction, ElicitationProperty, ElicitationRequest,
    ElicitationValue, EventBody, McpServerStatus, PendingPermission, PlanEntry, RateLimit, RawEvent, SessionState, SessionStatePatch, ToolCallContent,
    ToolCallStatus, ToolKind, UsageUpdate,
};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    User {
        text: String,
        message_id: Option<String>,
    },
    /// 에이전트 글. `messageId`가 없으면 흘러 들어오는 동안(open)만 이어 붙인다
    Agent {
        text: String,
        message_id: Option<String>,
        open: bool,
    },
    Thought {
        text: String,
        message_id: Option<String>,
        open: bool,
        collapsed: bool,
    },
    Tool(ToolItem),
    /// 에이전트의 할 일 목록. 보낼 때마다 전체가 오고, 그때마다 블록 하나다 (바뀐 과정이 남는다)
    Plan {
        entries: Vec<PlanEntry>,
    },
    Permission(PermissionItem),
    /// 에이전트의 질문 (`elicitation_request`)과 답
    Question(QuestionItem),
    TurnEnd {
        stop_reason: String,
        is_error: bool,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolItem {
    pub id: String,
    pub title: String,
    /// 도구 이름 (예: "Write")
    pub name: Option<String>,
    pub kind: Option<ToolKind>,
    pub status: ToolCallStatus,
    pub raw_input: Option<Value>,
    /// 바꿀 내용. 결과가 와서 `content`가 글로 바뀌어도 남겨 둔다 (ACP는 `content`를 통째로 바꾼다)
    pub diffs: Vec<Diff>,
    /// 결과 글 (content의 글 조각을 이은 것)
    pub output: Option<String>,
    pub collapsed: bool,
}

impl ToolItem {
    /// `content`를 반영한다. diff가 있으면 diff를, 글이 있으면 결과 글을 바꾼다
    fn set_content(&mut self, content: &[ToolCallContent]) {
        let diffs: Vec<Diff> = content
            .iter()
            .filter_map(|c| match c {
                ToolCallContent::Diff(d) => Some(d.clone()),
                _ => None,
            })
            .collect();
        if !diffs.is_empty() {
            self.diffs = diffs;
        }
        let texts: Vec<&str> = content
            .iter()
            .filter_map(|c| match c {
                ToolCallContent::Content { content: ContentBlock::Text(t) } => Some(t.text.as_str()),
                _ => None,
            })
            .collect();
        if !texts.is_empty() {
            self.output = Some(texts.join("\n"));
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PermissionItem {
    /// 요청 그대로 (요청 id, 무엇을 하려는가, 고를 수 있는 답)
    pub request: PendingPermission,
    pub decision: Option<Decision>,
    /// 고른 답 (있을 때)
    pub option_id: Option<String>,
    pub by: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuestionItem {
    pub request: ElicitationRequest,
    pub action: Option<ElicitationAction>,
    pub content: Option<BTreeMap<String, ElicitationValue>>,
    pub by: Option<String>,
    pub message: Option<String>,
}

/// 사용자의 답을 기다리는 것: 권한 요청이나 에이전트의 질문. 답 창은 맨 앞의 것을 보여 준다
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    Permission(PendingPermission),
    Question(ElicitationRequest),
}

impl Ask {
    pub fn request_id(&self) -> &str {
        match self {
            Ask::Permission(p) => &p.request_id,
            Ask::Question(q) => &q.request_id,
        }
    }

    pub fn permission(&self) -> Option<&PendingPermission> {
        match self {
            Ask::Permission(p) => Some(p),
            Ask::Question(_) => None,
        }
    }

    /// 계획 승인 요청인가 (Claude `ExitPlanMode`)
    pub fn is_plan(&self) -> bool {
        self.permission().is_some_and(|p| p.tool_call.name.as_deref() == Some("ExitPlanMode"))
    }
}

/// 질문의 칸들. 속성 이름의 숫자 순서 (q1, q2, …, q10)
pub fn question_fields(q: &ElicitationRequest) -> Vec<(&String, &ElicitationProperty)> {
    let mut v: Vec<(&String, &ElicitationProperty)> = q.requested_schema.properties.iter().collect();
    v.sort_by_key(|(k, _)| (k.len(), (*k).clone()));
    v
}

/// 권한 요청의 글 내용 (계획 승인이면 계획 글)
pub fn permission_text(p: &PendingPermission) -> Option<String> {
    let texts: Vec<&str> = p
        .tool_call
        .content
        .iter()
        .flatten()
        .filter_map(|c| match c {
            ToolCallContent::Content { content: ContentBlock::Text(t) } => Some(t.text.as_str()),
            _ => None,
        })
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

impl Item {
    /// 접힌 블록인가 (생각·도구는 처음에 접혀 있다)
    pub fn collapsed(&self) -> bool {
        matches!(self, Item::Thought { collapsed: true, .. } | Item::Tool(ToolItem { collapsed: true, .. }))
    }

    /// 접고 펼 수 있는 블록이면 바꾸고 true
    pub fn toggle(&mut self) -> bool {
        match self {
            Item::Thought { collapsed, .. } | Item::Tool(ToolItem { collapsed, .. }) => {
                *collapsed = !*collapsed;
                true
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub state: Option<SessionState>,
    pub model: Option<String>,
    pub login: Option<String>,
    pub permission_mode: Option<String>,
    pub tools: Option<u32>,
    pub mcp_servers: Option<Vec<McpServerStatus>>,
    pub agent_version: Option<String>,
    /// 구독 사용률 5시간·7일 (`rate_limit`)
    pub rate_limit: Option<RateLimit>,
    /// 문맥 창 사용량 (`usage_update`)
    pub context: Option<UsageUpdate>,
    /// 지금 턴이 시작된 때 (코어 이벤트 시각, 유닉스 밀리초). 턴이 아니면 None. 다시 붙어도 이벤트 시각이라 맞다
    pub turn_started: Option<u64>,
}

impl Status {
    /// 아직 연결 중인 MCP 서버 수. 첫 턴에는 연결 전일 수 있다 (post-p0-review 8-1)
    pub fn mcp_pending(&self) -> usize {
        self.mcp_servers.iter().flatten().filter(|s| s.status == "pending").count()
    }

    /// 문맥 창을 얼마나 썼나 (0~1)
    pub fn context_ratio(&self) -> Option<f64> {
        self.context.as_ref().filter(|u| u.size > 0).map(|u| u.used as f64 / u.size as f64)
    }
}

#[derive(Debug, Default)]
pub struct Transcript {
    pub items: Vec<Item>,
    pub status: Status,
    /// 답을 기다리는 권한 요청과 질문 (온 순서)
    pub pending: Vec<Ask>,
    /// 쓸 수 있는 슬래시 명령 (자동완성에 쓴다, 단계 4)
    pub commands: Vec<AvailableCommand>,
    /// 다음 질문 추천 (`prompt_suggestion`). 사용자 글이 오거나 턴이 시작되면 지운다
    pub suggestion: Option<String>,
    pub last_seq: u64,
    /// 블록마다 그 블록을 만든 이벤트의 seq (`items`와 같은 길이, 오름차순). 맥락 보드의 원래 메시지(seq) → 블록 (단계 5-2)
    pub seqs: Vec<u64>,
}

impl Transcript {
    /// 이벤트 하나를 반영한다. 이미 본 seq면 false (다시 붙을 때 겹쳐 올 수 있다).
    /// 모르는 종류는 seq만 기억하고 무시한다
    pub fn apply(&mut self, ev: &RawEvent) -> bool {
        if ev.seq <= self.last_seq {
            return false;
        }
        self.last_seq = ev.seq;
        if let Some(t) = ev.typed() {
            if let EventBody::SessionState(SessionStatePatch { state: Some(s), .. }) = &t.body {
                let was = self.status.state.is_some_and(|x| x.in_turn());
                if !s.in_turn() {
                    self.status.turn_started = None;
                } else if !was || self.status.turn_started.is_none() {
                    // 처음부터 다시 받을 때는 지금 상태(running)가 미리 들어 있어도 첫 시작 이벤트에서 잰다
                    self.status.turn_started = Some(ev.ts);
                }
            }
            self.apply_body(&t.body);
        }
        // 이 이벤트가 만든 블록 (블록은 뒤에 붙기만 한다)
        while self.seqs.len() < self.items.len() {
            self.seqs.push(ev.seq);
        }
        true
    }

    /// 이 seq의 이벤트가 든 블록: 그 seq 이하에서 시작한 마지막 블록. 아직 받지 않은 seq거나 첫 블록보다 앞이면 None
    pub fn item_at_seq(&self, seq: u64) -> Option<usize> {
        if seq > self.last_seq {
            return None;
        }
        self.seqs.partition_point(|s| *s <= seq).checked_sub(1)
    }

    /// 블록 i가 몇 번째 턴인가 (1부터, 그 블록까지의 사용자 질문 수). 첫 질문 앞이면 0
    pub fn turn_of(&self, i: usize) -> usize {
        self.items.iter().take(i + 1).filter(|x| matches!(x, Item::User { .. })).count()
    }

    /// 지금 턴에서 도는 도구 (마지막 것)
    pub fn running_tool(&self) -> Option<&ToolItem> {
        self.current_turn_rev().find_map(|i| match &self.items[i] {
            Item::Tool(t) if matches!(t.status, ToolCallStatus::Pending | ToolCallStatus::InProgress) => Some(t),
            _ => None,
        })
    }

    pub fn apply_body(&mut self, body: &EventBody) {
        match body {
            EventBody::AgentMessageChunk(c) => {
                self.close(false, true);
                self.push_agent(c);
            }
            EventBody::AgentThoughtChunk(c) => {
                self.close(true, false);
                self.push_thought(c);
            }
            // 상태 이벤트는 흘러 들어오던 글을 끊지 않는다
            EventBody::SessionState(p) => {
                if p.state.is_some_and(|x| x.in_turn()) {
                    self.suggestion = None;
                }
                let s = &mut self.status;
                if p.state.is_some() {
                    s.state = p.state;
                }
                if p.model.is_some() {
                    s.model = p.model.clone();
                }
                if p.login.is_some() {
                    s.login = p.login.clone();
                }
                if p.permission_mode.is_some() {
                    s.permission_mode = p.permission_mode.clone();
                }
                if p.tools.is_some() {
                    s.tools = p.tools;
                }
                if p.mcp_servers.is_some() {
                    s.mcp_servers = p.mcp_servers.clone();
                }
                if p.agent_version.is_some() {
                    s.agent_version = p.agent_version.clone();
                }
            }
            EventBody::RateLimit(r) => self.status.rate_limit = Some(r.clone()),
            EventBody::UsageUpdate(u) => self.status.context = Some(u.clone()),
            EventBody::AvailableCommandsUpdate(c) => self.commands = c.available_commands.clone(),
            EventBody::PromptSuggestion(p) => self.suggestion = Some(p.suggestion.clone()),
            other => {
                self.close(true, true);
                self.apply_content(other);
            }
        }
    }

    /// 지금 턴(마지막 사용자 블록 뒤)의 블록 위치들, 뒤에서부터
    fn current_turn_rev(&self) -> impl Iterator<Item = usize> + '_ {
        let start = self.items.iter().rposition(|i| matches!(i, Item::User { .. })).map(|i| i + 1).unwrap_or(0);
        (start..self.items.len()).rev()
    }

    fn push_agent(&mut self, c: &ContentChunk) {
        let Some(text) = c.as_text() else { return };
        let id = c.message_id.clone();
        let found = match &id {
            Some(_) => self.current_turn_rev().find(|&i| matches!(&self.items[i], Item::Agent { message_id, .. } if *message_id == id)),
            None => match self.items.last() {
                Some(Item::Agent { message_id: None, open: true, .. }) => Some(self.items.len() - 1),
                _ => None,
            },
        };
        match found.and_then(|i| self.items.get_mut(i)) {
            Some(Item::Agent { text: t, open, .. }) => {
                t.push_str(text);
                *open = true;
            }
            _ => self.items.push(Item::Agent { text: text.to_string(), message_id: id, open: true }),
        }
    }

    fn push_thought(&mut self, c: &ContentChunk) {
        let Some(text) = c.as_text() else { return };
        let id = c.message_id.clone();
        let found = match &id {
            Some(_) => self.current_turn_rev().find(|&i| matches!(&self.items[i], Item::Thought { message_id, .. } if *message_id == id)),
            None => match self.items.last() {
                Some(Item::Thought { message_id: None, open: true, .. }) => Some(self.items.len() - 1),
                _ => None,
            },
        };
        match found.and_then(|i| self.items.get_mut(i)) {
            Some(Item::Thought { text: t, open, .. }) => {
                t.push_str(text);
                *open = true;
            }
            _ => self.items.push(Item::Thought { text: text.to_string(), message_id: id, open: true, collapsed: true }),
        }
    }

    fn tool_mut(&mut self, id: &str) -> Option<&mut ToolItem> {
        self.items.iter_mut().rev().find_map(|i| match i {
            Item::Tool(t) if t.id == id => Some(t),
            _ => None,
        })
    }

    fn apply_content(&mut self, body: &EventBody) {
        match body {
            EventBody::UserMessageChunk(c) => {
                self.suggestion = None;
                let Some(text) = c.as_text() else { return };
                match self.items.last_mut() {
                    Some(Item::User { text: t, message_id }) if message_id.is_some() && *message_id == c.message_id => t.push_str(text),
                    _ => self.items.push(Item::User { text: text.to_string(), message_id: c.message_id.clone() }),
                }
            }
            EventBody::ToolCall(tc) => {
                let mut item = ToolItem {
                    id: tc.tool_call_id.clone(),
                    title: tc.title.clone(),
                    name: tc.name.clone(),
                    kind: tc.kind,
                    status: tc.status.unwrap_or(ToolCallStatus::Pending),
                    raw_input: tc.raw_input.clone(),
                    diffs: vec![],
                    output: None,
                    collapsed: true,
                };
                item.set_content(&tc.content);
                // 같은 id가 다시 오면 (ACP: 다시 보내기) 새 블록 대신 바꾼다
                match self.tool_mut(&tc.tool_call_id) {
                    Some(t) => {
                        item.collapsed = t.collapsed;
                        *t = item;
                    }
                    None => self.items.push(Item::Tool(item)),
                }
            }
            EventBody::ToolCallUpdate(u) => {
                // 모르는 도구 호출의 바뀐 부분은 버린다
                let Some(t) = self.tool_mut(&u.tool_call_id) else { return };
                if let Some(s) = u.status {
                    t.status = s;
                }
                if let Some(title) = &u.title {
                    t.title = title.clone();
                }
                if u.name.is_some() {
                    t.name = u.name.clone();
                }
                if u.kind.is_some() {
                    t.kind = u.kind;
                }
                if u.raw_input.is_some() {
                    t.raw_input = u.raw_input.clone();
                }
                if let Some(content) = &u.content {
                    t.set_content(content);
                }
            }
            EventBody::Plan(p) => self.items.push(Item::Plan { entries: p.entries.clone() }),
            EventBody::PermissionRequest(r) => {
                let request = r.pending();
                self.items.push(Item::Permission(PermissionItem {
                    request: request.clone(),
                    decision: None,
                    option_id: None,
                    by: None,
                    message: None,
                }));
                self.pending.push(Ask::Permission(request));
            }
            EventBody::ElicitationRequest(q) => {
                self.items.push(Item::Question(QuestionItem { request: q.clone(), action: None, content: None, by: None, message: None }));
                self.pending.push(Ask::Question(q.clone()));
            }
            EventBody::ElicitationResolved(r) => {
                let found = self.items.iter_mut().rev().find_map(|i| match i {
                    Item::Question(q) if q.request.request_id == r.request_id => Some(q),
                    _ => None,
                });
                if let Some(q) = found {
                    q.action = Some(r.action);
                    q.content = r.content.clone();
                    q.by = Some(r.by.clone());
                    q.message = r.message.clone();
                }
                self.pending.retain(|p| p.request_id() != r.request_id);
            }
            EventBody::PermissionResolved(r) => {
                let found = self.items.iter_mut().rev().find_map(|i| match i {
                    Item::Permission(p) if p.request.request_id == r.request_id => Some(p),
                    _ => None,
                });
                if let Some(p) = found {
                    p.decision = Some(r.decision);
                    p.option_id = r.option_id.clone();
                    p.by = Some(r.by.clone());
                    p.message = r.message.clone();
                }
                self.pending.retain(|p| p.request_id() != r.request_id);
            }
            EventBody::TurnEnded(t) => self.items.push(Item::TurnEnd { stop_reason: t.stop_reason.clone(), is_error: t.is_error }),
            EventBody::Error(e) => self.items.push(Item::Error { message: e.message.clone() }),
            _ => {}
        }
    }

    /// 흘러 들어오던 생각·글 블록을 닫는다
    fn close(&mut self, agent: bool, thought: bool) {
        if let Some(last) = self.items.last_mut() {
            match last {
                Item::Agent { open, .. } if agent => *open = false,
                Item::Thought { open, .. } if thought => *open = false,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use porchr_proto::{Plan, PlanEntryPriority, PlanEntryStatus, ToolCall, ToolCallUpdate};

    /// fixtures/events/<name>.jsonl (tests/make_event_fixtures.sh가 만든 공통 이벤트 녹화, 통신 모양 그대로)
    pub fn fixture(name: &str) -> Vec<RawEvent> {
        let path = format!("{}/fixtures/events/{name}.jsonl", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{path}: {e}"))
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// 시험용 이벤트 하나 (seq는 부르는 쪽이 준다)
    pub fn raw(seq: u64, body: EventBody) -> RawEvent {
        let v = serde_json::to_value(&body).unwrap();
        RawEvent { seq, session_id: "s".into(), ts: 0, kind: v["kind"].as_str().unwrap().into(), payload: v["payload"].clone() }
    }

    fn replay(name: &str) -> Transcript {
        let mut t = Transcript::default();
        for ev in fixture(name) {
            t.apply(&ev);
        }
        t
    }

    fn feed(t: &mut Transcript, bodies: Vec<EventBody>) {
        for b in bodies {
            let seq = t.last_seq + 1;
            t.apply(&raw(seq, b));
        }
    }

    fn agent(text: &str, id: Option<&str>) -> EventBody {
        EventBody::AgentMessageChunk(ContentChunk::text(text, id.map(String::from)))
    }

    #[test]
    fn multiturn_blocks() {
        let t = replay("multiturn");
        let kinds: Vec<&str> = t
            .items
            .iter()
            .map(|i| match i {
                Item::User { .. } => "user",
                Item::Agent { .. } => "agent",
                Item::TurnEnd { .. } => "end",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, vec!["user", "agent", "end", "user", "agent", "end"]);
        assert!(matches!(&t.items[4], Item::Agent { text, open: false, .. } if text.contains("바나나")));
        assert_eq!(t.status.login.as_deref(), Some("subscription"));
        assert_eq!(t.status.state, Some(SessionState::Idle));
        assert_eq!(t.status.agent_version.as_deref(), Some("2.1.316"));
        assert!(t.commands.iter().any(|c| c.name == "compact"), "슬래시 명령 목록을 기억한다");
        assert!(t.status.rate_limit.as_ref().and_then(|r| r.five_hour).is_some());
        assert!(t.status.context_ratio().is_some_and(|r| r > 0.0 && r < 1.0));
    }

    #[test]
    fn agent_chunks_are_grouped_by_message_id() {
        let mut t = Transcript::default();
        feed(&mut t, vec![
            EventBody::UserMessageChunk(ContentChunk::text("질문", None)),
            agent("가", Some("m1")),
            agent("나", Some("m1")),
            // 상태 이벤트는 끊지 않는다
            EventBody::SessionState(SessionStatePatch::state(SessionState::Running)),
            agent("다", Some("m1")),
            agent("새 메시지", Some("m2")),
        ]);
        let texts: Vec<&str> = t.items.iter().filter_map(|i| if let Item::Agent { text, .. } = i { Some(text.as_str()) } else { None }).collect();
        assert_eq!(texts, vec!["가나다", "새 메시지"], "messageId가 다르면 블록을 나눈다");

        // id가 없으면 P0처럼 이어진 조각만 붙인다
        let mut t = Transcript::default();
        feed(&mut t, vec![agent("a", None), agent("b", None), EventBody::error("x"), agent("c", None)]);
        let texts: Vec<&str> = t.items.iter().filter_map(|i| if let Item::Agent { text, .. } = i { Some(text.as_str()) } else { None }).collect();
        assert_eq!(texts, vec!["ab", "c"]);
    }

    #[test]
    fn thoughts_collapse_and_close_on_text() {
        let mut t = Transcript::default();
        feed(&mut t, vec![
            EventBody::AgentThoughtChunk(ContentChunk::text("생각", Some("m1".into()))),
            EventBody::AgentThoughtChunk(ContentChunk::text("중", Some("m1".into()))),
            agent("답", Some("m1")),
        ]);
        assert!(matches!(&t.items[0], Item::Thought { text, open: false, collapsed: true, .. } if text == "생각중"));
        assert!(matches!(&t.items[1], Item::Agent { text, .. } if text == "답"));
    }

    #[test]
    fn tool_call_update_keeps_diff_and_sets_output() {
        let evs = fixture("permission");
        let mut t = Transcript::default();
        for ev in &evs {
            t.apply(ev);
        }
        let tools: Vec<&ToolItem> = t.items.iter().filter_map(|i| if let Item::Tool(x) = i { Some(x) } else { None }).collect();
        assert_eq!(tools.len(), 3, "Read, Write(허용), Write(거절)");
        assert_eq!(tools[0].name.as_deref(), Some("Read"));
        assert_eq!(tools[0].status, ToolCallStatus::Completed);
        assert!(tools[0].output.as_deref().is_some_and(|o| o.contains("before")));
        assert_eq!(tools[1].diffs.len(), 1, "결과 글이 와도 diff는 남는다");
        assert_eq!(tools[1].diffs[0].new_text, "allowed");
        assert!(tools[1].output.as_deref().is_some_and(|o| o.contains("updated successfully")));
        assert_eq!(tools[2].status, ToolCallStatus::Failed);
        // 모르는 id의 바뀐 부분은 버린다
        let n = t.items.len();
        feed(&mut t, vec![EventBody::ToolCallUpdate(ToolCallUpdate { tool_call_id: "없음".into(), ..Default::default() })]);
        assert_eq!(t.items.len(), n);
        // 같은 id의 tool_call이 다시 오면 바꾼다
        let again = ToolCall {
            tool_call_id: tools_id(&t, 0),
            title: "Read 다시".into(),
            name: None,
            kind: None,
            status: None,
            content: vec![],
            locations: vec![],
            raw_input: None,
            raw_output: None,
            meta: None,
        };
        feed(&mut t, vec![EventBody::ToolCall(again)]);
        assert_eq!(t.items.len(), n);
    }

    fn tools_id(t: &Transcript, n: usize) -> String {
        t.items.iter().filter_map(|i| if let Item::Tool(x) = i { Some(x.id.clone()) } else { None }).nth(n).unwrap()
    }

    #[test]
    fn plan_is_a_block() {
        let mut t = Transcript::default();
        let entry = |c: &str, s| PlanEntry { content: c.into(), priority: PlanEntryPriority::Medium, status: s };
        feed(&mut t, vec![EventBody::Plan(Plan { entries: vec![entry("하나", PlanEntryStatus::Completed), entry("둘", PlanEntryStatus::InProgress)] })]);
        assert!(matches!(&t.items[0], Item::Plan { entries } if entries.len() == 2));
    }

    #[test]
    fn mcp_pending_count() {
        let mut t = Transcript::default();
        let srv = |n: &str, s: &str| McpServerStatus { name: n.into(), status: s.into() };
        let patch = SessionStatePatch { mcp_servers: Some(vec![srv("a", "pending"), srv("b", "connected"), srv("c", "pending")]), ..Default::default() };
        feed(&mut t, vec![EventBody::SessionState(patch)]);
        assert_eq!(t.status.mcp_pending(), 2);
        let patch = SessionStatePatch { mcp_servers: Some(vec![srv("a", "connected")]), ..Default::default() };
        feed(&mut t, vec![EventBody::SessionState(patch)]);
        assert_eq!(t.status.mcp_pending(), 0);
    }

    #[test]
    fn permission_requests_are_pending_until_resolved() {
        let evs = fixture("permission");
        let first_req = evs.iter().position(|e| e.kind == "permission_request").unwrap();
        let mut t = Transcript::default();
        for ev in &evs[..=first_req] {
            t.apply(ev);
        }
        assert_eq!(t.pending.len(), 1);
        let p = t.pending[0].permission().unwrap();
        assert_eq!(p.tool_call.name.as_deref(), Some("Write"));
        assert_eq!(p.options.len(), 3, "답 목록을 갖고 있다");
        for ev in &evs[first_req + 1..] {
            t.apply(ev);
        }
        assert!(t.pending.is_empty());
        let decisions: Vec<(Option<Decision>, Option<String>)> = t
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Permission(p) => Some((p.decision, p.message.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(decisions, vec![(Some(Decision::Allow), None), (Some(Decision::Deny), Some("그건 안 돼".into()))]);
    }

    #[test]
    fn replayed_and_unknown_events() {
        let mut t = Transcript::default();
        let evs = fixture("multiturn");
        for ev in &evs {
            t.apply(ev);
        }
        let n = t.items.len();
        for ev in &evs {
            assert!(!t.apply(ev));
        }
        assert_eq!(t.items.len(), n);
        // 모르는 종류(더 새 코어)는 seq만 기억하고 무시한다
        let future = RawEvent { seq: t.last_seq + 1, session_id: "s".into(), ts: 0, kind: "board_update".into(), payload: serde_json::json!({"x": 1}) };
        assert!(t.apply(&future));
        assert_eq!(t.items.len(), n);
        assert_eq!(t.last_seq, future.seq);
    }

    #[test]
    fn cancelled_turn_end() {
        let t = replay("interrupt");
        let ends: Vec<&str> = t
            .items
            .iter()
            .filter_map(|i| match i {
                Item::TurnEnd { stop_reason, .. } => Some(stop_reason.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(ends, vec!["cancelled", "end_turn"]);
    }
}
