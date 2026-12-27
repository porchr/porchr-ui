//! 이벤트 → 블록 목록과 세션 상태 (UI의 model). 화면 크기와 상관없는 순수한 상태다.
//!
//! 이벤트 모양은 ACP v1 `session/update` + porchr 확장이다. 알림은 [`RawEvent`]로 받고 `typed()`로 푼다.
//! 모르는 종류(더 새 코어가 보낸 것)는 seq만 기억하고 무시한다.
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
//! | `turn_ended`, `error` | 턴 끝 줄 (오류 글이 있으면 펴서 본다), 오류 블록 |
//! | `agent_output` | 에이전트 출력 블록 (흐린 한 줄, 펴면 글 전부와 원래 JSON) |
//! | `agent_launch`, 권한·질문 답의 `sentMessage` | 블록 없이 기록에만 (porchr와 에이전트 사이에 오간 것은 화면에 두지 않는다) |
//! | `_meta.porchr.parentToolCallId`가 있는 것 | 서브에이전트 안쪽: 부모 도구 블록 안에 (부모를 못 찾으면 제자리) |
//! | `session_state`, `usage_update`, `rate_limit` | 블록 없이 머리줄·에이전트 줄 |
//! | `available_commands_update` | 블록 없이 목록만 (자동완성, complete.rs) |
//! | `prompt_suggestion` | 블록 없이 다음 질문 추천만 (입력창에 흐리게, 다음 턴이 시작되면 지운다) |
//! | `session_cleared` | `/clear`로 갈린 앞뒤 세션을 잇는 한 줄 (Enter로 그 세션에) |
//! | `flow_handoff` | 흐름의 앞뒤 단계를 잇는 한 줄 (Enter로 그 단계 세션에) |
//! | `session_message` | 다른 porchr 세션이 보낸 글·sub의 끝 보고 (보낸 세션 한 줄 + 글 전부, Enter로 보낸 세션에). 그 글로 연 턴의 처음이다 |
//! | `auto_continue` | 사용량 한도 자동 이어 가기의 알림 한 줄 (기다리기·이어 갔다·그만둠). porchr가 보낸 글은 그리지 않는다. 이어 갔다면 그 턴의 처음이다 |
//! | `agent_session_adopted` | porchr 밖의 에이전트 세션을 이어받았다는 한 줄 (fork였는지). porchr 세션이 아니라 Enter로 갈 곳이 없다 |
//! | `prior_conversation` | 그 CLI가 내보낸 앞 대화 블록 (처음에 접힘, 펴면 글 그대로. 받지 못했으면 그 까닭) |
//! | `session_forked` | porchr 세션 fork로 이어진 앞뒤 세션을 잇는 한 줄 (Enter로 그 세션에, `/clear` 이어짐 줄과 같다) |

use porchr_proto::{
    AgentOutputKind, AppliedEffort, AvailableCommand, BackgroundTask, ContentBlock, ContentChunk, Decision, Diff, ElicitationAction, ElicitationProperty, ElicitationRequest,
    ElicitationValue, EventBody, McpServerStatus, PendingPermission, PlanEntry, RateLimit, RawEvent, SessionMessageKind, SessionState, SessionStatePatch, ToolCallContent,
    ToolCallStatus, ToolKind, UsageUpdate, WorkRole,
};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    User {
        text: String,
        message_id: Option<String>,
        /// 질문에 붙인 그림 (기록에서 글 조각 뒤에 오는 `resource_link` 조각, 차례대로)
        images: Vec<UserImage>,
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
        /// 에이전트가 턴 끝에 낸 오류 글 (`TurnEnded.errors`). 있으면 펴서 본다
        errors: Vec<String>,
        collapsed: bool,
        /// 턴 시작부터 턴 끝까지 (코어 이벤트 시각, 밀리초: 지난 세션도 같게 보인다). 시작을 모르면 None
        took_ms: Option<u64>,
        /// 턴 끝 시각 (`turn_ended` 이벤트 시각, 유닉스 밀리초)
        at_ms: Option<u64>,
    },
    Error {
        message: String,
    },
    /// 에이전트 CLI가 낸 것 가운데 메시지 모양이 아닌 것 (`agent_output`)
    Output(OutputItem),
    /// `/clear`로 갈린 세션을 잇는 줄 (`session_cleared`): 앞 세션 끝에는 `to`, 새 세션 맨 앞에는 `from`
    Cleared {
        from: Option<String>,
        to: Option<String>,
        /// 에이전트가 알린 까닭 그대로 (`clear`)
        trigger: Option<String>,
    },
    /// 다른 porchr 세션이 보낸 글이 닿았다 (`session_message`): 받은 글이나 sub의 끝 보고. 글은 줄이지 않는다
    Message(MessageItem),
    /// 흐름의 앞뒤 단계를 잇는 줄 (`flow_handoff`): 앞 단계 세션 끝에는 다음 단계를, 다음 단계 맨 앞에는 앞 단계를 가리킨다
    Flow(FlowLink),
    /// 사용량 한도 자동 이어 가기 (`auto_continue`). `live`: 아직 기다리는 중인 `waiting` (뒤에 이어 갔다·그만둠이 오면 false)
    AutoContinue { ev: porchr_proto::AutoContinue, live: bool },
    /// porchr 밖의 에이전트 세션을 이어받았다 (`agent_session_adopted`)
    Adopted(porchr_proto::AgentSessionAdopted),
    /// 그 CLI가 내보낸 앞 대화 (`prior_conversation`): 글은 고치지 않고 그대로
    Prior(PriorItem),
    /// porchr 세션 fork로 이어진 세션을 잇는 줄 (`session_forked`): 앞 세션 끝에는 `to`, 새 세션 맨 앞에는 `from`
    Forked { from: Option<String>, to: Option<String> },
    /// agent spec을 바꾼 줄 (`agent_spec`): 바꾼 것(`requested`)에 에이전트에 보낸 결과(`applied`·`rejected`)가 오면 붙인다
    /// (권한 요청 블록에 답이 붙듯이). 바꾼 것 없이 온 결과는 결과만 (`req`가 결과). 도구 블록처럼 접힌 한 줄이고, 그 모델 바꾸기로
    /// 에이전트 CLI가 남긴 기록 줄(Claude Code `/model` 로컬 명령의 출력)을 안에 둔다 (펴면 보인다)
    Spec(SpecItem),
}

/// agent spec 줄 하나 (`agent_spec`)
#[derive(Debug, Clone, PartialEq)]
pub struct SpecItem {
    pub req: porchr_proto::AgentSpecChanged,
    pub outcome: Option<porchr_proto::AgentSpecChanged>,
    /// 턴 끝에 보내려던 것이 `/clear`로 갈린 새 세션으로 넘어갔다 (그 세션이 그 턴 끝에 보낸다: 결과는 그 세션에)
    pub moved_to: Option<String>,
    /// 이 모델 바꾸기로 에이전트 CLI가 남긴 기록 줄 (받은 그대로, [`model_record`]). 대화 창에 따로 한 블록이 되지 않고 이 블록 안에 보인다
    pub records: Vec<OutputItem>,
    /// 기록 줄 이벤트의 seq (찾기·`porchr.transcript.jump`가 그 seq로 이 블록을 찾는다)
    pub record_seqs: Vec<u64>,
    /// 처음에 접혀 있다 (대화 창이 spec 바꾸기로 길어지지 않게)
    pub collapsed: bool,
}

impl SpecItem {
    pub fn new(req: porchr_proto::AgentSpecChanged) -> Self {
        Self { req, outcome: None, moved_to: None, records: vec![], record_seqs: vec![], collapsed: true }
    }
}

/// 에이전트 CLI가 모델 바꾸기로 남긴 기록 줄이면 그 모델 값: Claude Code는 첫 턴이 지난 뒤 `set_model`을 받으면 `/model` 로컬 명령을
/// 기록하고 그 출력을 되돌림 줄로 낸다 (`local_command_run: {command: "model", args: <보낸 값>}`). 글은 고치지 않는다
pub fn model_record(o: &porchr_proto::AgentOutput) -> Option<&str> {
    let run = o.raw.get("local_command_run")?;
    if o.kind != AgentOutputKind::CliText || run.get("command")?.as_str()? != "model" {
        return None;
    }
    run.get("args")?.as_str().map(str::trim)
}

/// 그 CLI가 내보낸 앞 대화 블록 하나 (`prior_conversation` 그대로와 접힘)
#[derive(Debug, Clone, PartialEq)]
pub struct PriorItem {
    pub ev: porchr_proto::PriorConversation,
    /// 처음에 접혀 있다 (Claude Code 내보내기는 길 수 있다: 이어받은 세션의 새 대화가 아래로 밀리지 않게)
    pub collapsed: bool,
}

/// 흐름 이어짐 줄 하나 (`flow_handoff` 그대로와 어느 쪽인지)
#[derive(Debug, Clone, PartialEq)]
pub struct FlowLink {
    pub handoff: porchr_proto::FlowHandoff,
    /// 이 줄이 든 세션이 다음 단계다 (맨 앞 줄: 앞 단계를 가리킨다). 아니면 앞 단계 세션 끝 줄 (다음 단계를 가리킨다)
    pub at_next: bool,
}

impl FlowLink {
    /// Enter로 갈 세션
    pub fn target(&self) -> &str {
        if self.at_next {
            &self.handoff.from.session_id
        } else {
            &self.handoff.to.session_id
        }
    }
}

/// 세션 우편함에서 닿은 글 하나 (`session_message` 그대로)
#[derive(Debug, Clone, PartialEq)]
pub struct MessageItem {
    pub message_id: String,
    /// 보낸 세션
    pub from: String,
    pub kind: SessionMessageKind,
    /// 보낸 글 그대로 (끝 보고면 sub의 마지막 글 그대로)
    pub text: String,
    /// 끝 보고만: 그 sub 턴의 끝 까닭과 오류
    pub stop_reason: Option<String>,
    pub is_error: bool,
    /// 흐름의 앞 단계 보고(`handoff`)면 바로 앞 이어짐 줄의 넘기기 (어느 단계의 보고인지, 누가 넘겼고 고쳤는지)
    pub handoff: Option<porchr_proto::FlowHandoff>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputItem {
    pub kind: AgentOutputKind,
    /// 원래 종류 (`system/compact_boundary`, `stderr` …)
    pub source: String,
    pub text: Option<String>,
    pub raw: Value,
    /// porchr 확장 (`_meta`): 받은 글이면 보낸 세션 `porchr.peer`
    pub meta: Option<Value>,
    pub collapsed: bool,
}

impl OutputItem {
    /// 받은 글(`peer_message`)을 보낸 곳: 이름은 보낸 쪽이 댄 것, 없으면 주소
    pub fn peer_from(&self) -> Option<PeerFrom> {
        if self.kind != AgentOutputKind::PeerMessage {
            return None;
        }
        let p = self.meta.as_ref().map(|m| &m["porchr"]["peer"]);
        let field = |k: &str| p.and_then(|p| p[k].as_str()).filter(|s| !s.is_empty()).map(String::from);
        let cli = field("cli").unwrap_or_else(|| "?".into());
        // 같은 세션 안 백그라운드 서브에이전트가 보낸 글·끝 보고
        Some(match field("task") {
            Some(task) => PeerFrom { cli, name: field("name").unwrap_or(task), subagent: true, handback: p.is_some_and(|p| p["handback"] == true) },
            None => PeerFrom { cli, name: field("name").or_else(|| field("from")).unwrap_or_else(|| "?".into()), subagent: false, handback: false },
        })
    }
}

/// 받은 글을 보낸 곳 ([`OutputItem::peer_from`])
#[derive(Debug, Clone, PartialEq)]
pub struct PeerFrom {
    /// 그 CLI 이름 (예 "Claude Code")
    pub cli: String,
    pub name: String,
    /// 다른 세션이 아니라 같은 세션 안 백그라운드 서브에이전트
    pub subagent: bool,
    /// 그 서브에이전트의 끝 보고
    pub handback: bool,
}

/// 질문에 붙인 그림 하나 (사용자 글 조각 `resource_link`: 코어가 세션 폴더에 둔 파일을 가리킨다)
#[derive(Debug, Clone, PartialEq)]
pub struct UserImage {
    /// 글 안 자리 글 이름 (`Image #1`)
    pub name: String,
    pub uri: String,
    /// `uri`가 `file://`면 그 경로
    pub path: Option<std::path::PathBuf>,
    pub mime: Option<String>,
    /// 가로×세로 (받을 때 파일 머리에서 한 번 읽는다)
    pub size: Option<(u32, u32)>,
    /// 받을 때 파일이 없었다 (지웠다·옮겼다)
    pub missing: bool,
}

impl UserImage {
    pub fn from_link(l: &porchr_proto::ResourceLink) -> Self {
        let path = crate::attach::uri_path(&l.uri);
        let missing = path.as_ref().is_none_or(|p| !p.is_file());
        let image = l.mime_type.as_deref().is_some_and(|m| m.starts_with("image/"));
        let size = if image && !missing { path.as_deref().and_then(crate::attach::file_dims) } else { None };
        UserImage { name: l.name.clone(), uri: l.uri.clone(), path, mime: l.mime_type.clone(), size, missing }
    }
}

/// 도구 결과의 그림 (그림 자체는 그리지 않는다. 종류·크기 한 줄)
#[derive(Debug, Clone, PartialEq)]
pub struct ImageInfo {
    pub mime: String,
    pub bytes: usize,
    /// 가로×세로 (png·gif·jpeg 머리에서 읽는다)
    pub size: Option<(u32, u32)>,
}

/// 블록의 접힘 단계 (찾기가 폈다가 되돌릴 때)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fold {
    pub collapsed: bool,
    pub full: bool,
}

/// 작업 과정(Work) 하나의 보기 (찾기가 폈다가 되돌릴 때): 그 Work의 열쇠([`Transcript::block_key`])와 접힘·숨김 동안 폈나
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkMark {
    pub key: u64,
    pub folded: bool,
    pub revealed: bool,
}

/// 찾기·마크가 보이려고 편 블록과 펴기 전 모양 (그만두면 되돌린다)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opened {
    pub item: usize,
    pub fold: Fold,
    /// 그 블록이 든 Work의 펴기 전 보기 (Work 밖이면 None)
    pub work: Option<WorkMark>,
}

/// Work가 처음에 접혀 있나 (처음 모양 하나: 바꾸려면 이것만 바꾼다). 펼침은 Work가 없던 때의 대화 창 모양 그대로다
pub const WORK_FOLDED: bool = false;

/// 대화 창 블록 하나가 Work 경계에서 하는 일. 규칙은 porchr-proto(`work_spans`)에 있고 여기는 블록 종류를 그 규칙의 이벤트 역할에 맞출
/// 뿐이다 (서브에이전트 안쪽은 도구 블록 안에 들어 맨 위 블록이 아니다). 에이전트 출력·자동 이어 가기 줄은 종류·`_meta`·상태로 이벤트와
/// 같게 정한다. 턴을 여는 글(사용자 글, 다른 세션이 보낸 글)은 Opener, 묻는 것·오류·porchr 줄은 턴을 열지 않는 Outside
pub fn work_role(it: &Item) -> WorkRole {
    match it {
        Item::User { .. } | Item::Message(_) => WorkRole::Opener,
        Item::Agent { .. } => WorkRole::Text,
        Item::Thought { .. } | Item::Tool(_) | Item::Plan { .. } => WorkRole::Work,
        Item::Output(o) => WorkRole::of_output(o.kind, o.meta.as_ref()),
        Item::AutoContinue { ev, .. } => WorkRole::of_auto_continue(ev.state),
        Item::TurnEnd { .. } => WorkRole::TurnEnd,
        Item::Permission(_)
        | Item::Question(_)
        | Item::Error { .. }
        | Item::Cleared { .. }
        | Item::Flow(_)
        | Item::Adopted(_)
        | Item::Prior(_)
        | Item::Forked { .. }
        | Item::Spec(_) => WorkRole::Outside,
    }
}

/// Work마다의 보기 (세션마다, 블록 접힘처럼 `Transcript`에). 열쇠는 그 Work 첫 블록의 열쇠([`Transcript::block_key`]): Work의 첫 블록은
/// Work가 생긴 뒤 바뀌지 않는다 (도는 턴에서 Work는 뒤로만 자란다)
#[derive(Debug, Clone, Default)]
pub struct WorkView {
    /// 처음 모양([`WORK_FOLDED`])과 다르게 둔 Work
    flipped: std::collections::HashSet<u64>,
    /// 숨김(`transcript.toggle_work`) 동안 보이게 편 Work: 찾기·뛰기가 그 안 블록에 갔다. 숨김을 켜고 끌 때 지운다
    revealed: std::collections::HashSet<u64>,
    /// 숨김 동안 보이며 펴진, 접혀 있던 Work: 숨김을 켜고 끌 때 다시 접는다 (그 사이 사용자가 접거나 펴면 뺀다: 사용자가 정한 것)
    unfolded: std::collections::HashSet<u64>,
}

impl WorkView {
    pub fn folded(&self, key: u64) -> bool {
        WORK_FOLDED != self.flipped.contains(&key)
    }

    pub fn revealed(&self, key: u64) -> bool {
        self.revealed.contains(&key)
    }

    pub fn mark(&self, key: u64) -> WorkMark {
        WorkMark { key, folded: self.folded(key), revealed: self.revealed(key) }
    }

    /// 접거나 편다 (사용자가 정한 것: 숨김 동안 보이며 펴진 것이어도 그대로 둔다). 바뀌었으면 true
    pub fn set_folded(&mut self, key: u64, folded: bool) -> bool {
        self.unfolded.remove(&key);
        self.flip(key, folded)
    }

    fn flip(&mut self, key: u64, folded: bool) -> bool {
        if self.folded(key) == folded {
            return false;
        }
        if folded == WORK_FOLDED {
            self.flipped.remove(&key);
        } else {
            self.flipped.insert(key);
        }
        true
    }

    /// 숨김 동안 보이게 (그만두면 `false`로 되돌린다). 바뀌었으면 true
    pub fn set_revealed(&mut self, key: u64, on: bool) -> bool {
        if on {
            self.revealed.insert(key)
        } else {
            self.revealed.remove(&key)
        }
    }

    pub fn set_mark(&mut self, m: WorkMark) -> bool {
        self.set_folded(m.key, m.folded) | self.set_revealed(m.key, m.revealed)
    }

    /// 숨김 동안 그 Work를 펼쳐 보인다 (찾기·뛰기가 그 안 블록에 갔다): 접혀 있었으면 숨김을 켜고 끌 때 다시 접는다. 바뀌었으면 true
    pub fn reveal(&mut self, key: u64) -> bool {
        let mut changed = self.revealed.insert(key);
        if self.folded(key) {
            self.flip(key, false);
            self.unfolded.insert(key);
            changed = true;
        }
        changed
    }

    /// 숨김 동안 편 것이 있나
    pub fn has_revealed(&self) -> bool {
        !self.revealed.is_empty() || !self.unfolded.is_empty()
    }

    /// 숨김을 켜고 끌 때: 숨김 동안 편 Work는 다시 숨고, 그때 펴진 접혀 있던 Work는 다시 접는다
    pub fn clear_revealed(&mut self) {
        self.revealed.clear();
        for k in std::mem::take(&mut self.unfolded) {
            self.flip(k, true);
        }
    }
}

/// Work 보기에서 블록 하나가 어떻게 보이나 ([`work_cover`])
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cover {
    /// 그대로 보인다 (Work 밖이거나 편 Work)
    Shown,
    /// 접힌 Work(블록 n개)의 첫 블록: 흐린 한 줄 `⋯ Work · …`로 보인다
    Head(usize),
    /// 접힌 Work의 둘째부터: 줄이 없다 (접힌 줄이 첫 블록에 있다)
    Covered,
    /// 숨긴 Work의 블록: 줄이 없다 (자리 줄도 없다)
    Hidden,
}

impl Cover {
    /// 대화 창에 줄이 있나 (블록 이동이 서는 블록)
    pub fn has_rows(self) -> bool {
        matches!(self, Cover::Shown | Cover::Head(_))
    }
}

/// 블록마다 [`Cover`]. `spans`는 Work 범위([`porchr_proto::work_spans`]), `key`는 블록의 열쇠, `hide`는 숨김
pub fn work_cover(len: usize, spans: &[std::ops::Range<usize>], key: impl Fn(usize) -> u64, view: &WorkView, hide: bool) -> Vec<Cover> {
    let mut out = vec![Cover::Shown; len];
    for r in spans {
        let k = key(r.start);
        if hide && !view.revealed(k) {
            out[r.clone()].fill(Cover::Hidden);
        } else if view.folded(k) {
            out[r.start] = Cover::Head(r.len());
            out[r.start + 1..r.end].fill(Cover::Covered);
        }
    }
    out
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
    /// 펼쳤을 때 "전부" 단계인가 (명령·입력 전체·결과 전체). false면 결과 앞 30줄
    pub full: bool,
    /// 원래 결과 (`rawOutput`: 글·그림이 아닌 조각이 있을 때 코어가 넣는다)
    pub raw_output: Option<Value>,
    pub images: Vec<ImageInfo>,
    /// 서브에이전트 안쪽 블록 (이 도구 호출이 부모다)
    pub children: Vec<Item>,
}

impl ToolItem {
    pub fn new(id: String, title: String) -> Self {
        Self {
            id,
            title,
            name: None,
            kind: None,
            status: ToolCallStatus::Pending,
            raw_input: None,
            diffs: vec![],
            output: None,
            collapsed: true,
            full: false,
            raw_output: None,
            images: vec![],
            children: vec![],
        }
    }
}

/// porchr 세션 조율 도구 이름의 앞: `mcp__porchr__session_spawn` …
pub const SESSION_TOOL_PREFIX: &str = "mcp__porchr__session_";

impl ToolItem {
    /// 조율 도구 블록이 가리키는 세션들: `session_spawn`은 띄운 sub(결과 글 `spawned sub session <id>`, porchr의 MCP 서버가
    /// 쓰는 영어 한 모양), `session_send`는 `session_id`, `session_wait`는 `session_ids`. 앞 4글자 이상의 앞부분일 수 있다.
    /// 조율 도구가 아니거나 아직 모르면 빈 목록
    pub fn session_targets(&self) -> Vec<String> {
        let Some(tool) = self.name.as_deref().and_then(|n| n.strip_prefix(SESSION_TOOL_PREFIX)) else { return vec![] };
        let input = |k: &str| self.raw_input.as_ref().and_then(|v| v.get(k));
        match tool {
            "spawn" if self.status == ToolCallStatus::Completed => self
                .output
                .as_deref()
                .and_then(|o| o.split("spawned sub session ").nth(1))
                .and_then(|rest| rest.split_whitespace().next())
                .map(|id| vec![id.to_string()])
                .unwrap_or_default(),
            // 끝났으면 결과 글의 전체 id (`delivered to session <id>: …`·`queued for session <id>: …`): 에이전트가 준 앞부분은 나중에 겹칠 수 있다
            "send" => self
                .output
                .as_deref()
                .filter(|_| self.status == ToolCallStatus::Completed)
                .and_then(|o| o.split(" session ").nth(1))
                .and_then(|rest| rest.split_whitespace().next())
                .map(|id| id.trim_end_matches([':', '.']).to_string())
                .or_else(|| input("session_id").and_then(Value::as_str).map(String::from))
                .map(|id| vec![id])
                .unwrap_or_default(),
            "wait" => input("session_ids").and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect(),
            _ => vec![],
        }
    }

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
        let images: Vec<ImageInfo> = content
            .iter()
            .filter_map(|c| match c {
                ToolCallContent::Content { content: ContentBlock::Image(i) } => Some(image_info(&i.mime_type, &i.data)),
                _ => None,
            })
            .collect();
        if !images.is_empty() {
            self.images = images;
        }
    }
}

/// base64 그림의 바이트 수와 가로×세로
pub fn image_info(mime: &str, data: &str) -> ImageInfo {
    let bytes = base64_decode(data);
    let size = match bytes.as_slice() {
        [0x89, b'P', b'N', b'G', ..] if bytes.len() >= 24 => {
            Some((u32::from_be_bytes(bytes[16..20].try_into().unwrap()), u32::from_be_bytes(bytes[20..24].try_into().unwrap())))
        }
        [b'G', b'I', b'F', ..] if bytes.len() >= 10 => Some((u16::from_le_bytes([bytes[6], bytes[7]]) as u32, u16::from_le_bytes([bytes[8], bytes[9]]) as u32)),
        [0xFF, 0xD8, ..] => jpeg_size(&bytes),
        _ => None,
    };
    ImageInfo { mime: mime.to_string(), bytes: bytes.len(), size }
}

/// JPEG: SOF 표지(C0~CF, C4·C8·CC 빼고)의 세로·가로
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let m = b[i + 1];
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            let h = u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32;
            let w = u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32;
            return Some((w, h));
        }
        i += 2 + len;
    }
    None
}

fn base64_decode(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for v in s.bytes().filter_map(val) {
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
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
    /// 거절하며 쓴 말이 에이전트에 가지 않았다 (`sentMessage`가 없다: 거절에 글을 실을 길이 없는 에이전트)
    pub unsent: bool,
    /// 거절하며 쓴 말은 이 턴이 끝난 뒤 다음 글로 간다 (`sentAfterTurn`): 여기에는 그 말을 보이지 않는다 (보낸 글로 보인다)
    pub sent_later: bool,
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

/// 받는 세션이 우회 모드라 코어가 잡아 둔 우편함 글의 요청이면 보낸 세션. 요청 id가 `porchr-hold-<글 id>`이고
/// 입력에 `fromSessionId`·`text`가 있다 (코어가 만든 요청 모양). 답은 코어가 준 둘 (전한다·버린다)
pub fn held_from(p: &PendingPermission) -> Option<&str> {
    p.request_id.strip_prefix("porchr-hold-")?;
    p.tool_call.raw_input.as_ref()?.get("fromSessionId")?.as_str()
}

/// 흐름 넘기기의 사용자의 문: 요청 id가 `porchr-flow-<넘기기 id>`이고 입력에 `reportPath`가 있다
/// (코어가 만든 요청 모양). 답은 코어가 준 셋 (승인·고쳐서 승인·거절). 보고 글은 요청 내용(`permission_text`)이다
pub struct FlowGate<'a> {
    /// 보고 파일 (절대 경로). "고쳐서 승인"은 이 파일을 `$EDITOR`로 연다
    pub report_path: &'a str,
}

pub fn flow_gate(p: &PendingPermission) -> Option<FlowGate<'_>> {
    p.request_id.strip_prefix("porchr-flow-")?;
    Some(FlowGate { report_path: p.tool_call.raw_input.as_ref()?.get("reportPath")?.as_str()? })
}

/// 흐름의 문에서 보고를 고쳐서 승인하는 답 (코어가 준 id)
pub const FLOW_GATE_EDIT: &str = "edit";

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
    /// 이어짐 줄이면 그 줄이 가리키는 세션 (Enter로 간다): `/clear` 이어짐 줄, 흐름 이어짐 줄
    pub fn cleared_target(&self) -> Option<&str> {
        match self {
            Item::Cleared { to: Some(id), .. } | Item::Cleared { to: None, from: Some(id), .. } => Some(id),
            Item::Forked { to: Some(id), .. } | Item::Forked { to: None, from: Some(id) } => Some(id),
            Item::Flow(f) => Some(f.target()),
            _ => None,
        }
    }

    /// Enter로 갈 세션이 정해진 줄: `/clear`·흐름 이어짐 줄, 받은 글·끝 보고·앞 단계 보고 줄(보낸 세션). 도구 블록은 세션 목록이 있어야 알아서 따로 (state.rs)
    pub fn linked_session(&self) -> Option<&str> {
        match self {
            Item::Message(m) => Some(&m.from),
            other => other.cleared_target(),
        }
    }

    /// 접힌 블록인가 (생각·도구·에이전트 출력은 처음에 접혀 있다, 턴 끝 줄은 오류 글이 있을 때만)
    pub fn collapsed(&self) -> bool {
        match self {
            Item::Thought { collapsed, .. } | Item::Tool(ToolItem { collapsed, .. }) | Item::Output(OutputItem { collapsed, .. }) => *collapsed,
            Item::Spec(SpecItem { collapsed, .. }) => *collapsed,
            Item::Prior(PriorItem { collapsed, ev }) => *collapsed && ev.text.is_some(),
            Item::TurnEnd { collapsed, errors, .. } => *collapsed && !errors.is_empty(),
            _ => false,
        }
    }

    fn collapsed_mut(&mut self) -> Option<&mut bool> {
        match self {
            Item::Thought { collapsed, .. } | Item::Tool(ToolItem { collapsed, .. }) | Item::Output(OutputItem { collapsed, .. }) => Some(collapsed),
            Item::Spec(SpecItem { collapsed, .. }) => Some(collapsed),
            Item::Prior(PriorItem { collapsed, ev }) if ev.text.is_some() => Some(collapsed),
            Item::TurnEnd { collapsed, errors, .. } if !errors.is_empty() => Some(collapsed),
            _ => None,
        }
    }

    /// 접고 펼 수 있는 블록이면 바꾸고 true (Enter·za: 접힘 ↔ 펼침. 도구는 펼치면 앞 30줄 단계)
    pub fn toggle(&mut self) -> bool {
        if let Item::Tool(t) = self {
            t.full = false;
        }
        match self.collapsed_mut() {
            Some(c) => {
                *c = !*c;
                true
            }
            None => false,
        }
    }

    /// 가리는 것 없이 다 펴져 있나 (도구는 "전부" 단계)
    pub fn fully_open(&self) -> bool {
        match self {
            Item::Tool(t) => !t.collapsed && t.full,
            other => !other.collapsed(),
        }
    }

    /// 접을 수 있는 블록인가 (생각·도구·에이전트 출력·spec 바꾸기, 오류 글이 있는 턴 끝)
    pub fn foldable(&self) -> bool {
        match self {
            Item::Thought { .. } | Item::Tool(_) | Item::Output(_) | Item::Spec(_) => true,
            Item::Prior(p) => p.ev.text.is_some(),
            Item::TurnEnd { errors, .. } => !errors.is_empty(),
            _ => false,
        }
    }

    /// 한 단계 펴기 (zo): 접힘 → 펼침(도구는 앞 30줄) → 전부(도구). 바뀌었으면 true
    pub fn open_one(&mut self) -> bool {
        match self {
            Item::Tool(t) if !t.collapsed && !t.full => {
                t.full = true;
                true
            }
            other => match other.collapsed_mut() {
                Some(c) if *c => {
                    *c = false;
                    true
                }
                _ => false,
            },
        }
    }

    /// 다 접기 (zC). 바뀌었으면 true
    pub fn close_all(&mut self) -> bool {
        let before = self.fold();
        if let Item::Tool(t) = self {
            t.full = false;
        }
        if let Some(c) = self.collapsed_mut() {
            *c = true;
        }
        self.fold() != before
    }

    /// 전부 펴기 (zO). 바뀌었으면 true
    pub fn open_full(&mut self) -> bool {
        if self.fully_open() {
            return false;
        }
        if let Item::Tool(t) = self {
            t.full = true;
        }
        if let Some(c) = self.collapsed_mut() {
            *c = false;
        }
        true
    }

    /// 한 단계 접기 (zc): 도구는 전부 → 30줄 → 접힘. 바뀌었으면 true
    pub fn close_one(&mut self) -> bool {
        match self {
            Item::Tool(t) if !t.collapsed && t.full => {
                t.full = false;
                true
            }
            other => match other.collapsed_mut() {
                Some(c) if !*c => {
                    *c = true;
                    true
                }
                _ => false,
            },
        }
    }

    pub fn fold(&self) -> Fold {
        Fold { collapsed: self.collapsed(), full: matches!(self, Item::Tool(t) if t.full) }
    }

    pub fn set_fold(&mut self, f: Fold) {
        if let Item::Tool(t) = self {
            t.full = f.full;
        }
        if let Some(c) = self.collapsed_mut() {
            *c = f.collapsed;
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub state: Option<SessionState>,
    pub model: Option<String>,
    /// 모델 표시 이름 (머리줄 `[Opus 5.5]`). CLI가 주지 않았으면 None (그때는 `model`)
    pub model_name: Option<String>,
    pub login: Option<String>,
    pub permission_mode: Option<String>,
    pub tools: Option<u32>,
    pub mcp_servers: Option<Vec<McpServerStatus>>,
    pub agent_version: Option<String>,
    /// 구독 사용률 5시간·7일 (`rate_limit`)과 그 이벤트 시각 (밀리초: 옛 모양은 창이 풀리는 때가 없어서 낡았는지 이것으로 본다)
    pub rate_limit: Option<RateLimit>,
    pub rate_limit_ts: Option<u64>,
    /// 문맥 창 사용량 (`usage_update`)
    pub context: Option<UsageUpdate>,
    /// 지금 턴이 시작된 때 (코어 이벤트 시각, 유닉스 밀리초). 턴이 아니면 None. 다시 붙어도 이벤트 시각이라 맞다
    pub turn_started: Option<u64>,
    /// 지금 도는 백그라운드 작업 (입력창 밑 한 줄). 프로세스가 끝나면(exited) 비운다
    pub background_tasks: Vec<BackgroundTask>,
    /// 다음 메시지가 쓸 effort (머리줄의 모델 옆). 에이전트가 알려 준 값만
    pub effort: Option<AppliedEffort>,
    /// 이번 턴의 응답 길이 (코어 알림 `session.turn_progress`, porchr#8 진행 줄의 `↓ 1.2k tokens`). 턴 동안 온 값만, 턴이 바뀌면 지운다
    pub turn_chars: Option<u64>,
}

impl Status {
    /// 코어 알림 `session.turn_progress`의 값: 턴 동안 온 값만 쓴다 (알림은 이벤트와 차례가 섞일 수 있어 턴이 끝난 뒤에 온 값은 낡았다)
    pub fn set_turn_chars(&mut self, n: u64) {
        if self.state.is_some_and(|s| s.in_turn()) {
            self.turn_chars = Some(n);
        }
    }

    /// 아직 연결 중인 MCP 서버 수. 첫 턴에는 연결 전일 수 있다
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
    /// 블록들. 고칠 수 있게 꺼내면 새 판이다 (대화 창이 그린 줄을 다시 쓸지 본다, view.rs `transcript_rows`)
    pub items: crate::tracked::TrackedVec<Item>,
    pub status: Status,
    /// 답을 기다리는 권한 요청과 질문 (온 순서)
    pub pending: Vec<Ask>,
    /// 쓸 수 있는 슬래시 명령 (자동완성에 쓴다)
    pub commands: Vec<AvailableCommand>,
    /// 에이전트 CLI가 고를 수 있다고 알린 모델 (`available_models`, spec 창 `porchr.models()`)
    pub models: Vec<porchr_proto::AgentModel>,
    /// 다음 질문 추천 (`prompt_suggestion`). 사용자 글이 오거나 턴이 시작되면 지운다
    pub suggestion: Option<String>,
    pub last_seq: u64,
    /// 블록마다 그 블록을 만든 이벤트의 seq (`items`와 같은 길이, 오름차순). 찾기 결과·`porchr.transcript.jump`의 seq → 블록
    pub seqs: Vec<u64>,
    /// 마지막 `turn_rewound`가 뺀 블록의 옛 번호 (UiState가 블록 번호를 든 것을 맞추고 비운다, rewind.rs)
    pub rewound: Vec<usize>,
    /// 마지막 `turn_rewound`가 뺀 사용자 글에 붙어 있던 그림 (글과 같이 입력창에 되돌린다, rewind.rs가 비운다)
    pub rewound_images: Vec<UserImage>,
    /// 지금 이벤트가 새 블록이 되지 않고 이 블록 안에 붙었다 (spec 블록의 기록 줄: 그 seq를 블록에 남긴다)
    absorbed: Option<usize>,
    /// 작업 과정(Work)마다의 접힘과 숨김 동안 편 것 (판: 대화 창이 덮개를 다시 셀지 본다)
    pub work: crate::tracked::Tracked<WorkView>,
    /// 부모 도구를 못 찾아 맨 위 블록이 된 서브에이전트 안쪽 블록 (그 블록을 만든 이벤트의 seq): 블록에는 `_meta`가 남지 않아 따로 둔다.
    /// 그 이벤트의 역할처럼 Work다 ([`Transcript::block_role`])
    inner: std::collections::HashSet<u64>,
    /// Work 범위와 블록마다 덮개를 담아 둔 것 ([`Transcript::work_layout`]). 대화 글에 두어 다른 세션을 보이는 window를 그릴 때 서로 지우지 않는다
    work_cache: std::cell::RefCell<Option<WorkCache>>,
}

/// Work 범위와 블록마다 덮개 (열쇠: 블록 판·블록 수·seq 수·마지막 seq·Work 보기의 판·숨김)
#[derive(Debug)]
struct WorkCache {
    key: (u64, usize, usize, u64, u64, bool),
    spans: std::rc::Rc<Vec<std::ops::Range<usize>>>,
    cover: std::rc::Rc<Vec<Cover>>,
}

impl Transcript {
    /// 이벤트 하나를 반영한다. 이미 본 seq면 false (다시 붙을 때 겹쳐 올 수 있다).
    /// 모르는 종류는 seq만 기억하고 무시한다
    pub fn apply(&mut self, ev: &RawEvent) -> bool {
        if ev.seq <= self.last_seq {
            return false;
        }
        self.last_seq = ev.seq;
        // 서브에이전트 안쪽 이벤트: 부모 도구 블록을 못 찾으면 맨 위 블록이 된다 (사용자 조각은 부모가 있어도 맨 위 블록이다: 코어는 내지
        // 않지만 proto 규칙은 Work로 본다)
        let mut inner = false;
        if let Some(t) = ev.typed() {
            inner = match &t.body {
                EventBody::UserMessageChunk(c) => c.parent_tool_call_id().is_some(),
                body => parent_of(body).is_some(),
            };
            if let EventBody::SessionState(SessionStatePatch { state: Some(s), .. }) = &t.body {
                let was = self.status.state.is_some_and(|x| x.in_turn());
                if !s.in_turn() {
                    self.status.turn_started = None;
                    self.status.turn_chars = None;
                } else if !was || self.status.turn_started.is_none() {
                    // 처음부터 다시 받을 때는 지금 상태(running)가 미리 들어 있어도 첫 시작 이벤트에서 잰다
                    self.status.turn_started = Some(ev.ts);
                    self.status.turn_chars = None;
                }
            }
            match &t.body {
                // 흐름 이어짐 줄은 이 이벤트가 든 세션이 어느 쪽인지로 그린다 (내용이 같은 이벤트가 앞뒤 세션에 하나씩)
                EventBody::FlowHandoff(h) => {
                    self.close(true, true);
                    let at_next = h.to.session_id == ev.session_id && h.from.session_id != ev.session_id;
                    self.items.push(Item::Flow(FlowLink { handoff: h.clone(), at_next }));
                }
                EventBody::RateLimit(r) => {
                    self.status.rate_limit = Some(r.clone());
                    self.status.rate_limit_ts = Some(ev.ts);
                }
                // 멈춘 턴을 에이전트의 대화에서 되감았다 (porchr#27): 에이전트가 모르는 글을 화면에만 남기지 않게 그 턴을 뺀다
                EventBody::TurnRewound(r) => self.rewound = self.rewind(r.prompt_seq),
                body => {
                    self.apply_body(body);
                    // 턴 끝 줄의 걸린 시간·시각은 이벤트 시각으로 (턴 시작은 아직 지우지 않았다: 쉼 상태는 턴 끝 뒤에 온다)
                    if matches!(body, EventBody::TurnEnded(_)) {
                        let started = self.status.turn_started;
                        if let Some(Item::TurnEnd { took_ms, at_ms, .. }) = self.items.last_mut() {
                            *at_ms = Some(ev.ts);
                            *took_ms = started.map(|s| ev.ts.saturating_sub(s));
                        }
                    }
                }
            }
        }
        // 이 이벤트가 만든 블록 (블록은 뒤에 붙기만 한다)
        if inner && self.seqs.len() < self.items.len() {
            self.inner.insert(ev.seq);
        }
        while self.seqs.len() < self.items.len() {
            self.seqs.push(ev.seq);
        }
        // 블록 안에 붙은 이벤트: 그 seq로 그 블록을 찾게 (item_at_seq)
        if let Some(Item::Spec(x)) = self.absorbed.take().and_then(|i| self.items.get_mut(i)) {
            x.record_seqs.push(ev.seq);
        }
        true
    }

    /// 되감은 턴을 뺀다: `prompt_seq`의 이벤트가 만든 사용자 글 블록과 그 뒤의 그 턴 대화(생각, 빈 글, 멈춤 줄, 턴 끝). 코어는 되감기 답을
    /// 받을 때까지 다음 턴을 열지 않아서 그 뒤의 이런 블록은 모두 그 턴 것이다. 그 사이의 에이전트 CLI 다른 출력(표준 에러, 훅 출력 등: claude를
    /// 막 띄운 첫 질문이면 띄울 때의 출력이 사용자 글 뒤에 온다)과 porchr 줄은 남긴다. 그 seq가 만든 블록이 사용자 글이 아니면(기록이
    /// 어긋났다) 아무것도 빼지 않는다. 뺀 블록의 자리(옛 번호, 오름차순)를 돌려준다
    pub fn rewind(&mut self, prompt_seq: u64) -> Vec<usize> {
        let at = self.seqs.partition_point(|s| *s < prompt_seq);
        if self.seqs.get(at) != Some(&prompt_seq) || !matches!(self.items.get(at), Some(Item::User { .. })) {
            return vec![];
        }
        if let Some(Item::User { images, .. }) = self.items.get(at) {
            self.rewound_images = images.clone();
        }
        let gone: Vec<usize> = (at..self.items.len()).filter(|&i| i == at || Self::rewound_part(&self.items[i])).collect();
        let mut k = 0;
        let mut i = 0;
        self.items.retain(|_| {
            let keep = gone.get(k) != Some(&i);
            if !keep {
                k += 1;
            }
            i += 1;
            keep
        });
        let mut k = 0;
        let mut i = 0;
        self.seqs.retain(|_| {
            let keep = gone.get(k) != Some(&i);
            if !keep {
                k += 1;
            }
            i += 1;
            keep
        });
        self.suggestion = None;
        gone
    }

    /// 되감은 턴의 대화 블록인가 (사용자 글 뒤): 생각, 빈 글(에이전트가 글을 내기 전에 멈췄다), CLI가 넣은 멈춤 줄, 턴 끝
    fn rewound_part(it: &Item) -> bool {
        match it {
            Item::Thought { .. } | Item::TurnEnd { .. } => true,
            Item::Agent { text, .. } => text.trim().is_empty(),
            Item::Output(o) => o.kind == AgentOutputKind::Interrupted,
            _ => false,
        }
    }

    /// 블록 i의 열쇠: 그 블록을 만든 이벤트의 seq (되감기로 블록 번호가 바뀌어도 그대로). seq 없이 만든 블록(시험)은 번호
    pub fn block_key(&self, i: usize) -> u64 {
        self.seqs.get(i).copied().unwrap_or(i as u64)
    }

    /// 블록 i의 Work 역할: 블록 종류로 ([`work_role`]). 부모 도구를 못 찾아 맨 위 블록이 된 서브에이전트 안쪽 것은 그 이벤트의 역할처럼 Work
    pub fn block_role(&self, i: usize) -> WorkRole {
        if self.inner.contains(&self.block_key(i)) {
            WorkRole::Work
        } else {
            work_role(&self.items[i])
        }
    }

    /// 블록 목록의 Work 범위들 (porchr-proto 규칙, 차례대로)
    pub fn work_spans(&self) -> Vec<std::ops::Range<usize>> {
        let roles: Vec<WorkRole> = (0..self.items.len()).map(|i| self.block_role(i)).collect();
        porchr_proto::work_spans(&roles)
    }

    /// Work 범위와 블록마다 덮개 (`hide`: 숨김). 블록 판·seq·Work 보기·숨김이 같으면 담아 둔 것 (그리기·키마다 여러 번 센다)
    #[allow(clippy::type_complexity)]
    pub fn work_layout(&self, hide: bool) -> (std::rc::Rc<Vec<std::ops::Range<usize>>>, std::rc::Rc<Vec<Cover>>) {
        let key = (self.items.generation(), self.items.len(), self.seqs.len(), self.last_seq, self.work.generation(), hide);
        if let Some(c) = self.work_cache.borrow().as_ref().filter(|c| c.key == key) {
            return (c.spans.clone(), c.cover.clone());
        }
        let spans = self.work_spans();
        let cover = work_cover(self.items.len(), &spans, |i| self.block_key(i), &self.work, hide);
        let (spans, cover) = (std::rc::Rc::new(spans), std::rc::Rc::new(cover));
        *self.work_cache.borrow_mut() = Some(WorkCache { key, spans: spans.clone(), cover: cover.clone() });
        (spans, cover)
    }

    /// 이 seq의 이벤트가 든 블록: 그 seq 이하에서 시작한 마지막 블록. 아직 받지 않은 seq거나 첫 블록보다 앞이면 None
    pub fn item_at_seq(&self, seq: u64) -> Option<usize> {
        if seq > self.last_seq {
            return None;
        }
        // spec 블록 안에 붙은 기록 줄 (따로 블록이 되지 않았다)
        if let Some(i) = self.items.iter().rposition(|it| matches!(it, Item::Spec(x) if x.record_seqs.contains(&seq))) {
            return Some(i);
        }
        self.seqs.partition_point(|s| *s <= seq).checked_sub(1)
    }

    /// 이 도구 호출이 든 맨 위 블록 (서브에이전트 안쪽이면 그 부모 블록)
    pub fn item_of_tool(&self, id: &str) -> Option<usize> {
        fn holds(it: &Item, id: &str) -> bool {
            matches!(it, Item::Tool(t) if t.id == id || t.children.iter().any(|c| holds(c, id)))
        }
        self.items.iter().rposition(|it| holds(it, id))
    }

    /// 블록 i가 턴을 여는가: 사용자 질문, 또는 받은 글로 연 턴의 첫 받은 글 (쌓인 글은 한 턴에 묶여 잇달아 온다),
    /// 또는 다른 CLI 세션이 보낸 글 (CLI 자체의 세션끼리 메시지)
    pub fn is_turn_start(&self, i: usize) -> bool {
        match self.items.get(i) {
            Some(Item::User { .. }) => true,
            Some(Item::Message(_)) => !self.continues_mail(i),
            Some(Item::Output(o)) if o.kind == AgentOutputKind::PeerMessage => !self.peer_mid_turn(i),
            // 한도가 풀려 porchr가 이어 간 턴: 사용자 글 대신 이 줄로 연다
            Some(Item::AutoContinue { ev, .. }) => ev.state == porchr_proto::AutoContinueState::Continued,
            _ => false,
        }
    }

    /// 블록 i(받은 글) 앞에 같은 턴의 받은 글이 있나: 코어는 한 턴의 받은 글을 하나씩 내서 그 사이에 에이전트 출력·오류 줄이 낄 수 있다.
    /// 그런 줄은 건너뛰고, 다른 블록(사용자 글·에이전트 글·도구·턴 끝 …)을 만나면 새 턴이다
    fn continues_mail(&self, i: usize) -> bool {
        for it in self.items[..i].iter().rev() {
            match it {
                Item::Message(_) => return true,
                Item::Output(_) | Item::Error { .. } => continue,
                _ => return false,
            }
        }
        false
    }

    /// 블록 i(다른 CLI 세션이 보낸 글)가 턴 가운데인가: Claude Code는 턴 중에 받은 글을 그 턴 가운데에 내고, 쌓인 글은 잇달아 낸다.
    /// 에이전트 출력·오류 줄은 건너뛰고, 앞이 받은 글이나 턴 안의 블록이면 가운데, 턴 끝·이어짐 줄·맨 앞이면 턴 처음
    fn peer_mid_turn(&self, i: usize) -> bool {
        for it in self.items[..i].iter().rev() {
            match it {
                Item::Output(o) if o.kind == AgentOutputKind::PeerMessage => return true,
                // 이어 간 줄은 턴을 연 줄 (사용자 글처럼 턴 가운데), 기다리기·그만둠 줄은 출력 줄처럼 건너뛴다
                Item::AutoContinue { ev, .. } if ev.state == porchr_proto::AutoContinueState::Continued => return true,
                Item::Output(_) | Item::Error { .. } | Item::AutoContinue { .. } => continue,
                Item::TurnEnd { .. } | Item::Cleared { .. } | Item::Flow(_) => return false,
                _ => return true,
            }
        }
        false
    }

    /// 블록의 종류 이름 (플러그인 읽기 API: `porchr.transcript.current_block().kind`)
    pub fn kind_name(item: &Item) -> &'static str {
        match item {
            Item::User { .. } => "user",
            Item::Agent { .. } => "agent",
            Item::Thought { .. } => "thought",
            Item::Tool(_) => "tool",
            Item::Plan { .. } => "plan",
            Item::Permission(_) => "permission",
            Item::Question(_) => "question",
            Item::TurnEnd { .. } => "turn_end",
            Item::Error { .. } => "error",
            Item::Output(_) => "output",
            Item::Cleared { .. } => "cleared",
            Item::Message(_) => "message",
            Item::Flow(_) => "flow",
            Item::AutoContinue { .. } => "auto_continue",
            Item::Adopted(_) => "adopted",
            Item::Prior(_) => "prior",
            Item::Forked { .. } => "forked",
            Item::Spec(_) => "spec",
        }
    }

    /// 턴을 여는 블록들 (오름차순)
    pub fn turn_starts(&self) -> Vec<usize> {
        (0..self.items.len()).filter(|&i| self.is_turn_start(i)).collect()
    }

    /// 블록 i가 몇 번째 턴인가 (1부터, 그 블록까지 턴을 연 블록 수). 첫 턴 앞이면 0. 플러그인은 `porchr.transcript.turn_of(seq)`(턴을 여는
    /// 블록의 seq로 센다)를 쓴다: 이것은 시험이 맞대는 데만
    #[cfg(test)]
    pub fn turn_of(&self, i: usize) -> usize {
        (0..self.items.len().min(i + 1)).filter(|&j| self.is_turn_start(j)).count()
    }

    /// 지금 턴에서 도는 도구 (마지막 것)
    pub fn running_tool(&self) -> Option<&ToolItem> {
        self.current_turn_rev().find_map(|i| match &self.items[i] {
            Item::Tool(t) if matches!(t.status, ToolCallStatus::Pending | ToolCallStatus::InProgress) => Some(t),
            _ => None,
        })
    }

    pub fn apply_body(&mut self, body: &EventBody) {
        // 서브에이전트 안쪽: 부모 도구 블록 안에 (부모를 못 찾으면 제자리)
        if let Some(parent) = parent_of(body) {
            if let Some(t) = tool_in_items(&mut self.items, &parent) {
                push_child(&mut t.children, body);
                return;
            }
        }
        match body {
            // porchr가 에이전트에 더한 것: 기록에만 둔다. 흘러 들어오던 글을 끊지 않는다
            EventBody::AgentLaunch(_) => {}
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
                    // 다른 모델의 표시 이름이 남지 않게 (이름은 같은 상태 이벤트나 뒤에 따로 온다)
                    if p.model_name.is_none() {
                        s.model_name = None;
                    }
                }
                if p.model_name.is_some() {
                    s.model_name = p.model_name.clone();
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
                if let Some(b) = &p.background_tasks {
                    s.background_tasks = b.clone();
                }
                // 프로세스가 끝나면 백그라운드 작업도 없다 (코어가 다시 뜬 때는 빈 목록이 오지 않는다)
                if p.state == Some(SessionState::Exited) {
                    s.background_tasks.clear();
                }
                if p.effort.is_some() {
                    s.effort = p.effort.clone();
                }
            }
            EventBody::RateLimit(r) => self.status.rate_limit = Some(r.clone()),
            EventBody::UsageUpdate(u) => self.status.context = Some(u.clone()),
            EventBody::AvailableCommandsUpdate(c) => self.commands = c.available_commands.clone(),
            EventBody::AvailableModels(m) => self.models = m.models.clone(),
            EventBody::PromptSuggestion(p) => self.suggestion = Some(p.suggestion.clone()),
            other => {
                self.close(true, true);
                self.apply_content(other);
            }
        }
    }

    /// 지금 턴(턴을 연 마지막 블록 뒤)의 블록 위치들, 뒤에서부터
    fn current_turn_rev(&self) -> impl Iterator<Item = usize> + '_ {
        let start = (0..self.items.len()).rev().find(|&i| self.is_turn_start(i)).map(|i| i + 1).unwrap_or(0);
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

    /// 도구 블록 (서브에이전트 안쪽까지)
    fn tool_mut(&mut self, id: &str) -> Option<&mut ToolItem> {
        tool_in_items(&mut self.items, id)
    }

    fn apply_content(&mut self, body: &EventBody) {
        match body {
            EventBody::UserMessageChunk(c) => {
                self.suggestion = None;
                // 질문에 붙인 그림: 코어는 그 질문의 글 조각 바로 뒤에 남긴다 (같은 블록)
                if let ContentBlock::ResourceLink(l) = &c.content {
                    let img = UserImage::from_link(l);
                    match self.items.last_mut() {
                        Some(Item::User { images, .. }) => images.push(img),
                        _ => self.items.push(Item::User { text: String::new(), message_id: c.message_id.clone(), images: vec![img] }),
                    }
                    return;
                }
                let Some(text) = c.as_text() else { return };
                match self.items.last_mut() {
                    Some(Item::User { text: t, message_id, .. }) if message_id.is_some() && *message_id == c.message_id => t.push_str(text),
                    _ => self.items.push(Item::User { text: text.to_string(), message_id: c.message_id.clone(), images: vec![] }),
                }
            }
            EventBody::ToolCall(tc) => {
                let item = tool_item(tc);
                // 같은 id가 다시 오면 (ACP: 다시 보내기) 새 블록 대신 바꾼다
                match self.tool_mut(&tc.tool_call_id) {
                    Some(t) => replace_tool(t, item),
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
                if u.raw_output.is_some() {
                    t.raw_output = u.raw_output.clone();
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
                    unsent: false,
                    sent_later: false,
                }));
                self.pending.push(Ask::Permission(request));
            }
            EventBody::ElicitationRequest(q) => {
                self.items.push(Item::Question(QuestionItem { request: q.clone(), action: None, content: None, by: None, message: None }));
                self.pending.push(Ask::Question(q.clone()));
            }
            EventBody::ElicitationResolved(r) => {
                // 그 블록만 고칠 수 있게 꺼낸다 (그 블록만 새 판: 대화 창이 그 블록만 다시 그린다)
                let at = self.items.iter().rposition(|i| matches!(i, Item::Question(q) if q.request.request_id == r.request_id));
                if let Some(Item::Question(q)) = at.and_then(|at| self.items.get_mut(at)) {
                    q.action = Some(r.action);
                    q.content = r.content.clone();
                    q.by = Some(r.by.clone());
                    q.message = r.message.clone();
                }
                self.pending.retain(|p| p.request_id() != r.request_id);
            }
            EventBody::PermissionResolved(r) => {
                let at = self.items.iter().rposition(|i| matches!(i, Item::Permission(p) if p.request.request_id == r.request_id));
                if let Some(Item::Permission(p)) = at.and_then(|at| self.items.get_mut(at)) {
                    p.decision = Some(r.decision);
                    p.option_id = r.option_id.clone();
                    p.by = Some(r.by.clone());
                    p.message = r.message.clone();
                    p.sent_later = r.sent_after_turn;
                    p.unsent = r.decision == porchr_proto::Decision::Deny && r.message.is_some() && r.sent_message.is_none() && !r.sent_after_turn;
                }
                self.pending.retain(|p| p.request_id() != r.request_id);
            }
            EventBody::TurnEnded(t) => self.items.push(Item::TurnEnd {
                stop_reason: t.stop_reason.clone(),
                is_error: t.is_error,
                errors: t.errors.clone().unwrap_or_default(),
                collapsed: true,
                took_ms: None,
                at_ms: None,
            }),
            EventBody::Error(e) => self.items.push(Item::Error { message: e.message.clone() }),
            EventBody::AgentOutput(o) => {
                // 다른 CLI 세션이 보낸 글로 턴이 열린다: 받은 글(`session_message`)처럼 다음 질문 추천을 지운다
                if o.kind == AgentOutputKind::PeerMessage {
                    self.suggestion = None;
                }
                // 모델 바꾸기의 기록 줄은 그 값을 바꾼, 아직 기록 줄이 없는 가장 최근 spec 블록 안에 (없으면 따로 한 블록). 붙일 블록은
                // 떠 있는 에이전트에 보낸 것(바로·턴 끝)이고 거절되지 않은 것만: 다음에 띄울 때 넘긴 값은 실행 인자라 기록 줄이 없다
                let spec = model_record(o).and_then(|value| {
                    use porchr_proto::{SpecDelivery, SpecPhase};
                    self.items.iter().rposition(|i| {
                        matches!(i, Item::Spec(x) if x.req.phase == SpecPhase::Requested
                            && matches!(x.req.delivery, Some(SpecDelivery::Now | SpecDelivery::TurnEnd))
                            && !x.outcome.as_ref().is_some_and(|c| c.phase != SpecPhase::Applied)
                            && x.moved_to.is_none()
                            && x.req.spec.model.as_deref() == Some(value)
                            && x.records.is_empty())
                    })
                });
                match spec {
                    Some(at) => {
                        if let (Item::Spec(x), Item::Output(out)) = (&mut self.items[at], output_item(o)) {
                            x.records.push(out);
                            self.absorbed = Some(at);
                        }
                    }
                    None => self.items.push(output_item(o)),
                }
            }
            // 사용량 한도 자동 이어 가기: 코어의 기다리기는 세션마다 하나라서, 새 줄이 오면 앞 기다리기 줄은 끝난 것
            // (새 기다리기도: 에이전트가 스스로 연 턴이 또 한도로 끝나면 코어는 앞 기다리기를 새것으로 바꾼다)
            EventBody::AutoContinue(a) => {
                self.items.update_where(
                    |_, it| matches!(it, Item::AutoContinue { live: true, .. }),
                    |it| {
                        if let Item::AutoContinue { live, .. } = it {
                            *live = false;
                        }
                    },
                );
                if a.state == porchr_proto::AutoContinueState::Continued {
                    self.suggestion = None;
                }
                self.items.push(Item::AutoContinue { ev: a.clone(), live: a.state == porchr_proto::AutoContinueState::Waiting })
            }
            EventBody::SessionCleared(c) => {
                // 앞 세션: 턴 끝에 보내려던 spec은 프로세스를 따라 새 세션으로 간다. 열린 턴 끝 줄을 닫는다
                if let Some(to) = &c.cleared_to {
                    let open = |x: &SpecItem| {
                        x.req.phase == porchr_proto::SpecPhase::Requested && x.outcome.is_none() && x.moved_to.is_none() && x.req.delivery == Some(porchr_proto::SpecDelivery::TurnEnd)
                    };
                    self.items.update_where(
                        |_, i| matches!(i, Item::Spec(x) if open(x)),
                        |i| {
                            if let Item::Spec(x) = i {
                                x.moved_to = Some(to.clone());
                            }
                        },
                    );
                }
                self.items.push(Item::Cleared { from: c.cleared_from.clone(), to: c.cleared_to.clone(), trigger: c.trigger.clone() })
            }
            EventBody::AgentSessionAdopted(a) => self.items.push(Item::Adopted(a.clone())),
            EventBody::PriorConversation(p) => self.items.push(Item::Prior(PriorItem { ev: p.clone(), collapsed: true })),
            EventBody::SessionForked(f) => self.items.push(Item::Forked { from: f.forked_from.clone(), to: f.forked_to.clone() }),
            // spec: 결과는 그 칸을 바꾼, 아직 결과가 없는 가장 최근 줄에 붙인다 (턴 끝에 보낸 것은 그 사이 다른 블록이 있다).
            // - 모델·effort 결과: 그 줄이 턴 끝에 보낸 것이면 결과 없는 다른 턴 끝 줄(모델·effort)에도 붙인다 (한 턴에 여러 번 바꾸면
            //   코어가 합쳐 한 번 보내고 결과도 한 번이다)
            // - 권한 모드 결과: 권한만 바꾼 줄에 (턴 중에도 바로 간다: 모델·effort가 턴 끝을 기다리는 줄은 닫지 않는다)
            // - 코어가 턴 끝에 보낼 것을 다음에 띄울 때로 돌린 것(에이전트가 끝남, `requested`·`next_launch`·by core): 열린 턴 끝 줄을 닫는다
            // 붙일 줄이 없으면 따로 한 줄
            EventBody::AgentSpec(c) => {
                use porchr_proto::{SpecDelivery, SpecPhase};
                let open = |x: &SpecItem| x.req.phase == SpecPhase::Requested && x.outcome.is_none() && x.moved_to.is_none();
                let me = |v: &porchr_proto::SpecValues| v.model.is_some() || v.effort.is_some();
                let turn_end = |x: &SpecItem| x.req.delivery == Some(SpecDelivery::TurnEnd) && me(&x.req.spec);
                let relaunch = c.phase == SpecPhase::Requested && c.delivery == Some(SpecDelivery::NextLaunch) && c.by.as_deref() == Some("core");
                let mut attached = false;
                if relaunch {
                    let n = self.items.update_where(
                        |_, i| matches!(i, Item::Spec(x) if open(x) && turn_end(x)),
                        |i| {
                            if let Item::Spec(x) = i {
                                x.outcome = Some(c.clone());
                            }
                        },
                    );
                    attached = n > 0;
                } else if c.phase != SpecPhase::Requested {
                    let fields = me(&c.spec) || c.failed.iter().any(|f| f == "model" || f == "effort");
                    let fits = |x: &SpecItem| open(x) && if fields { me(&x.req.spec) } else { x.req.spec.permission_mode.is_some() && !me(&x.req.spec) };
                    if let Some(at) = self.items.iter().rposition(|i| matches!(i, Item::Spec(x) if fits(x))) {
                        let spread = fields && matches!(&self.items[at], Item::Spec(x) if turn_end(x));
                        self.items.update_where(
                            |k, i| matches!(i, Item::Spec(x) if k == at || (spread && open(x) && turn_end(x))),
                            |i| {
                                if let Item::Spec(x) = i {
                                    x.outcome = Some(c.clone());
                                }
                            },
                        );
                        attached = true;
                    }
                }
                if !attached {
                    self.items.push(Item::Spec(SpecItem::new(c.clone())));
                }
            }
            // 받은 글로 턴이 열린다: 사용자 글처럼 다음 질문 추천을 지운다
            EventBody::SessionMessage(m) => {
                self.suggestion = None;
                // 앞 단계 보고는 다음 단계 맨 앞 이어짐 줄 바로 뒤에 온다 (코어가 같이 넣는다)
                let handoff = (m.kind == SessionMessageKind::Handoff)
                    .then(|| {
                        self.items.iter().rev().find_map(|i| match i {
                            Item::Flow(f) if f.at_next && f.handoff.from.session_id == m.from_session_id => Some(f.handoff.clone()),
                            _ => None,
                        })
                    })
                    .flatten();
                self.items.push(Item::Message(MessageItem {
                    message_id: m.message_id.clone(),
                    from: m.from_session_id.clone(),
                    kind: m.kind,
                    text: m.text.clone(),
                    stop_reason: m.stop_reason.clone(),
                    is_error: m.is_error,
                    handoff,
                }))
            }
            _ => {}
        }
    }

    /// 흘러 들어오던 생각·글 블록을 닫는다
    fn close(&mut self, agent: bool, thought: bool) {
        // 닫을 것이 있을 때만 고칠 수 있게 꺼낸다 (꺼내면 그 블록이 새 판: 대화 창이 다시 그린다)
        let open = match self.items.last() {
            Some(Item::Agent { open, .. }) => *open && agent,
            Some(Item::Thought { open, .. }) => *open && thought,
            _ => false,
        };
        if !open {
            return;
        }
        if let Some(Item::Agent { open, .. } | Item::Thought { open, .. }) = self.items.last_mut() {
            *open = false;
        }
    }
}

/// 서브에이전트 안쪽에서 나온 이벤트면 부모 도구 호출 id (`_meta.porchr.parentToolCallId`)
fn parent_of(body: &EventBody) -> Option<String> {
    match body {
        EventBody::AgentMessageChunk(c) | EventBody::AgentThoughtChunk(c) => c.parent_tool_call_id().map(String::from),
        EventBody::ToolCall(t) => t.parent_tool_call_id().map(String::from),
        EventBody::AgentOutput(o) => porchr_proto::parent_of(o.meta.as_ref()).map(String::from),
        _ => None,
    }
}

/// 블록 목록에서 도구 블록을 찾는다 (뒤에서부터, 서브에이전트 안쪽까지)
/// 대화 블록에서 도구 블록 (서브에이전트 안쪽까지). 그 도구가 든 맨 위 블록 하나만 고칠 수 있게 꺼낸다 (그 블록만 새 판)
fn tool_in_items<'a>(items: &'a mut crate::tracked::TrackedVec<Item>, id: &str) -> Option<&'a mut ToolItem> {
    fn has(t: &ToolItem, id: &str) -> bool {
        t.id == id || t.children.iter().any(|c| matches!(c, Item::Tool(c) if has(c, id)))
    }
    let i = items.iter().rposition(|i| matches!(i, Item::Tool(t) if has(t, id)))?;
    tool_in(std::slice::from_mut(items.get_mut(i)?), id)
}

fn tool_in<'a>(items: &'a mut [Item], id: &str) -> Option<&'a mut ToolItem> {
    for i in items.iter_mut().rev() {
        if let Item::Tool(t) = i {
            if t.id == id {
                return Some(t);
            }
            if let Some(found) = tool_in(&mut t.children, id) {
                return Some(found);
            }
        }
    }
    None
}

fn tool_item(tc: &porchr_proto::ToolCall) -> ToolItem {
    let mut item = ToolItem::new(tc.tool_call_id.clone(), tc.title.clone());
    item.name = tc.name.clone();
    item.kind = tc.kind;
    item.status = tc.status.unwrap_or(ToolCallStatus::Pending);
    item.raw_input = tc.raw_input.clone();
    item.raw_output = tc.raw_output.clone();
    item.set_content(&tc.content);
    item
}

/// 다시 온 도구 호출로 바꾼다. 접힘 단계와 안쪽 블록은 그대로
fn replace_tool(t: &mut ToolItem, mut item: ToolItem) {
    item.collapsed = t.collapsed;
    item.full = t.full;
    item.children = std::mem::take(&mut t.children);
    *t = item;
}

fn output_item(o: &porchr_proto::AgentOutput) -> Item {
    Item::Output(OutputItem { kind: o.kind, source: o.source.clone(), text: o.text.clone(), raw: o.raw.clone(), meta: o.meta.clone(), collapsed: true })
}

/// 서브에이전트 안쪽 블록을 부모 안에 넣는다. 글·생각은 같은 `messageId`끼리 모은다 (안쪽 메시지는 조각 없이 한 번에 온다)
fn push_child(children: &mut Vec<Item>, body: &EventBody) {
    match body {
        EventBody::AgentMessageChunk(c) | EventBody::AgentThoughtChunk(c) => {
            let Some(text) = c.as_text() else { return };
            let thought = matches!(body, EventBody::AgentThoughtChunk(_));
            let found = children.iter_mut().rev().find(|i| match i {
                Item::Agent { message_id, .. } if !thought => c.message_id.is_some() && *message_id == c.message_id,
                Item::Thought { message_id, .. } if thought => c.message_id.is_some() && *message_id == c.message_id,
                _ => false,
            });
            match found {
                Some(Item::Agent { text: t, .. } | Item::Thought { text: t, .. }) => t.push_str(text),
                _ if thought => children.push(Item::Thought { text: text.into(), message_id: c.message_id.clone(), open: false, collapsed: true }),
                _ => children.push(Item::Agent { text: text.into(), message_id: c.message_id.clone(), open: false }),
            }
        }
        EventBody::ToolCall(tc) => {
            let item = tool_item(tc);
            match tool_in(children, &tc.tool_call_id) {
                Some(t) => replace_tool(t, item),
                None => children.push(Item::Tool(item)),
            }
        }
        EventBody::AgentOutput(o) => children.push(output_item(o)),
        _ => {}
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

    #[test]
    fn subagent_events_go_inside_parent_and_images_are_measured() {
        let t = replay("subagent");
        let tops: Vec<&ToolItem> = t.items.iter().filter_map(|i| if let Item::Tool(t) = i { Some(t) } else { None }).collect();
        assert_eq!(tops.iter().map(|t| t.name.as_deref().unwrap()).collect::<Vec<_>>(), ["Agent", "Read"], "안쪽 도구는 위에 없다");
        let inner: Vec<&str> = tops[0].children.iter().filter_map(|c| if let Item::Tool(t) = c { t.name.as_deref() } else { None }).collect();
        assert_eq!(inner, ["Bash", "SubagentHandback"]);
        assert!(tops[0].children.iter().all(|c| matches!(c, Item::Tool(t) if t.status == ToolCallStatus::Completed)), "안쪽 결과도 반영");
        assert_eq!(tops[1].images, vec![ImageInfo { mime: "image/png".into(), bytes: 73, size: Some((4, 3)) }]);
        assert!(t.items.iter().any(|i| matches!(i, Item::Output(o) if o.kind == AgentOutputKind::TaskNotification)));
        // 본 에이전트 글만 위에
        let texts: Vec<&str> = t.items.iter().filter_map(|i| if let Item::Agent { text, .. } = i { Some(text.as_str()) } else { None }).collect();
        assert_eq!(texts.len(), 1);
        assert!(texts[0].starts_with("I opened dot.png"));
        assert_eq!(t.seqs.len(), t.items.len());
    }

    #[test]
    fn image_sizes_from_headers() {
        let b64 = |b: &[u8]| {
            const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut out = String::new();
            for c in b.chunks(3) {
                let n = c.iter().enumerate().fold(0u32, |n, (i, x)| n | (*x as u32) << (16 - 8 * i));
                for i in 0..=c.len() {
                    out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
                }
            }
            out
        };
        let gif = b"GIF89a\x10\x00\x20\x00rest";
        assert_eq!(image_info("image/gif", &b64(gif)).size, Some((16, 32)));
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x30, 0x00, 0x40, 0x03, 0x00, 0x00];
        assert_eq!(image_info("image/jpeg", &b64(&jpeg)).size, Some((64, 48)));
        let i = image_info("image/webp", &b64(b"RIFF....WEBP"));
        assert_eq!((i.size, i.bytes), (None, 12), "모르면 바이트만");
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

        // id가 없으면 전처럼 이어진 조각만 붙인다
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
    fn background_tasks_are_replaced_and_cleared_when_the_process_exits() {
        let task = |id: &str| BackgroundTask {
            task_id: id.into(),
            task_type: "local_bash".into(),
            description: Some("Build".into()),
            subagent_type: None,
            parent_task_id: None,
            tool_call_id: None,
            progress: None,
        };
        let mut t = Transcript::default();
        let list = |v: Vec<BackgroundTask>| EventBody::SessionState(SessionStatePatch { background_tasks: Some(v), ..Default::default() });
        feed(&mut t, vec![list(vec![task("a"), task("b")])]);
        assert_eq!(t.status.background_tasks.len(), 2);
        feed(&mut t, vec![EventBody::SessionState(SessionStatePatch { model: Some("m".into()), ..Default::default() })]);
        assert_eq!(t.status.background_tasks.len(), 2, "목록이 없는 패치는 그대로");
        feed(&mut t, vec![list(vec![task("b")])]);
        assert_eq!(t.status.background_tasks.iter().map(|x| x.task_id.as_str()).collect::<Vec<_>>(), ["b"], "통째로 바꾼다");
        feed(&mut t, vec![EventBody::SessionState(SessionStatePatch::state(SessionState::Exited))]);
        assert!(t.status.background_tasks.is_empty(), "프로세스가 끝나면 비운다");
        let effort = |l: Option<&str>| EventBody::SessionState(SessionStatePatch { effort: Some(AppliedEffort { level: l.map(String::from) }), ..Default::default() });
        feed(&mut t, vec![effort(Some("xhigh"))]);
        assert_eq!(t.status.effort.as_ref().and_then(|e| e.level.as_deref()), Some("xhigh"));
        feed(&mut t, vec![effort(None)]);
        assert_eq!(t.status.effort, Some(AppliedEffort { level: None }), "effort를 보내지 않는다");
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
        let future = RawEvent { seq: t.last_seq + 1, session_id: "s".into(), ts: 0, kind: "future_update".into(), payload: serde_json::json!({"x": 1}) };
        assert!(t.apply(&future));
        assert_eq!(t.items.len(), n);
        assert_eq!(t.last_seq, future.seq);
    }

    /// 턴 끝 줄의 걸린 시간·시각은 이벤트 시각 (porchr#8), 받은 글자 수는 턴 동안 온 값만
    #[test]
    fn turn_end_time_and_turn_chars_follow_event_times() {
        let mut t = Transcript::default();
        let at = |seq: u64, ts: u64, body: EventBody| RawEvent { ts, ..raw(seq, body) };
        t.status.set_turn_chars(40);
        assert_eq!(t.status.turn_chars, None, "턴 밖에 온 값은 낡았다");
        t.apply(&at(2, 1_000, EventBody::SessionState(SessionStatePatch::state(SessionState::Running))));
        t.status.set_turn_chars(4_800);
        assert_eq!(t.status.turn_chars, Some(4_800));
        t.apply(&at(4, 31_000, EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false))));
        assert!(matches!(t.items.last(), Some(Item::TurnEnd { took_ms: Some(30_000), at_ms: Some(31_000), .. })), "{:?}", t.items.last());
        t.apply(&at(5, 31_001, EventBody::SessionState(SessionStatePatch::state(SessionState::Idle))));
        assert_eq!(t.status.turn_chars, None, "턴이 끝나면 지운다");
        t.status.set_turn_chars(5_000);
        assert_eq!(t.status.turn_chars, None, "턴이 끝난 뒤에 온 알림은 버린다");
        t.apply(&at(6, 40_000, EventBody::SessionState(SessionStatePatch::state(SessionState::Running))));
        assert_eq!(t.status.turn_chars, None, "새 턴은 0부터");
        // 턴 시작을 모르면(시작 상태를 받지 않았다) 걸린 시간은 없다
        let mut u = Transcript::default();
        u.apply(&at(1, 9_000, EventBody::TurnEnded(porchr_proto::TurnEnded::new("cancelled", false))));
        assert!(matches!(u.items.last(), Some(Item::TurnEnd { took_ms: None, at_ms: Some(9_000), .. })));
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

    #[test]
    fn output_lines_between_batched_mail_do_not_open_another_turn() {
        let mut t = Transcript::default();
        let out = EventBody::AgentOutput(porchr_proto::AgentOutput {
            kind: AgentOutputKind::Stderr,
            source: "stderr".into(),
            text: Some("경고".into()),
            raw: Value::Null,
            meta: None,
        });
        feed(&mut t, vec![mail("l1", "m", SessionMessageKind::Message, "하나"), out, mail("l2", "m", SessionMessageKind::Message, "둘"), agent("답", Some("a"))]);
        assert_eq!(t.turn_starts(), vec![0], "한 턴의 받은 글 사이에 낀 출력 줄");
        feed(&mut t, vec![EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false)), mail("l3", "m", SessionMessageKind::Message, "셋")]);
        assert_eq!(t.turn_starts(), vec![0, 5], "턴 끝 뒤 받은 글은 새 턴");
    }

    /// 사용량 한도 자동 이어 가기 이벤트
    pub fn auto(state: porchr_proto::AutoContinueState, attempt: Option<u32>, reason: Option<porchr_proto::AutoContinueStop>) -> EventBody {
        EventBody::AutoContinue(porchr_proto::AutoContinue {
            state,
            resets_at: 1_794_397_800,
            limit_type: Some("five_hour".into()),
            continue_at: (state == porchr_proto::AutoContinueState::Waiting).then_some(1_794_397_860_000),
            attempt,
            max_attempts: 3,
            text: (state == porchr_proto::AutoContinueState::Continued).then(|| "Your claude.ai usage limit has reset. …".into()),
            reason,
        })
    }

    /// 앞 블록을 고치는 이벤트(자동 이어 가기, `/clear`, spec 결과)는 고친 블록만 새 판으로 (porchr-ui#40: 모든 블록을 고칠 수 있게 꺼내 모든
    /// 블록이 새 판이 되어 대화 창이 모든 블록의 줄을 다시 만들었다)
    #[test]
    fn events_renew_only_the_blocks_they_change() {
        use porchr_proto::{AgentSpecChanged, AutoContinueState as S, SessionCleared, SpecDelivery, SpecPhase, SpecValues};
        let gens = |t: &Transcript| (0..t.items.len()).map(|i| t.items.generation_of(i).unwrap()).collect::<Vec<_>>();
        let renewed = |before: &[u64], t: &Transcript| -> Vec<usize> { (0..before.len()).filter(|&i| t.items.generation_of(i) != Some(before[i])).collect() };
        // 자동 이어 가기: 앞 기다리기 줄만
        let mut t = Transcript::default();
        feed(&mut t, vec![EventBody::UserMessageChunk(ContentChunk::text("일", None)), agent("답", Some("a")), EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", true)), auto(S::Waiting, Some(1), None)]);
        let before = gens(&t);
        feed(&mut t, vec![auto(S::Continued, Some(1), None)]);
        assert_eq!(renewed(&before, &t), vec![3]);
        // spec: 턴 끝에 보낼 요청 하나 뒤 글 하나
        let req = AgentSpecChanged {
            phase: SpecPhase::Requested,
            spec: SpecValues { model: Some("sonnet".into()), effort: None, permission_mode: None },
            previous: None,
            by: Some("porchr-ui".into()),
            delivery: Some(SpecDelivery::TurnEnd),
            reported: None,
            model_differs: false,
            effort_differs: false,
            failed: vec![],
            error: None,
        };
        let with_req = || {
            let mut t = Transcript::default();
            feed(&mut t, vec![agent("앞 글", Some("a")), EventBody::AgentSpec(req.clone()), EventBody::UserMessageChunk(ContentChunk::text("뒤 글", None))]);
            t
        };
        // 결과: 그 줄만
        let mut t = with_req();
        let before = gens(&t);
        feed(&mut t, vec![EventBody::AgentSpec(AgentSpecChanged { phase: SpecPhase::Applied, by: None, delivery: None, ..req.clone() })]);
        assert_eq!(renewed(&before, &t), vec![1]);
        // 코어가 다음에 띄울 때로 돌림: 열린 턴 끝 줄만
        let mut t = with_req();
        let before = gens(&t);
        feed(&mut t, vec![EventBody::AgentSpec(AgentSpecChanged { delivery: Some(SpecDelivery::NextLaunch), by: Some("core".into()), ..req.clone() })]);
        assert_eq!(renewed(&before, &t), vec![1]);
        // /clear: 열린 턴 끝 줄만
        let mut t = with_req();
        let before = gens(&t);
        feed(&mut t, vec![EventBody::SessionCleared(SessionCleared { cleared_to: Some("new-0001".into()), ..Default::default() })]);
        assert_eq!(renewed(&before, &t), vec![1]);
    }

    /// 기다리기 줄은 이어 갔다·그만둠이 오면 끝난 것(live=false), 이어 간 줄은 그 턴의 처음 (사용자 글은 없다)
    #[test]
    fn auto_continue_lines_and_turn_start() {
        use porchr_proto::{AutoContinueState as S, AutoContinueStop as R};
        let mut t = Transcript::default();
        feed(&mut t, vec![EventBody::UserMessageChunk(ContentChunk::text("일", None)), EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", true)), auto(S::Waiting, Some(1), None)]);
        assert!(matches!(t.items.last(), Some(Item::AutoContinue { live: true, .. })));
        feed(&mut t, vec![auto(S::Continued, Some(1), None), agent("이어서 한다", Some("a"))]);
        assert!(matches!(t.items[2], Item::AutoContinue { live: false, .. }), "이어 간 뒤 기다리기 줄은 끝났다");
        assert_eq!(t.turn_starts(), vec![0, 3], "이어 간 줄이 턴을 연다");
        // 이어 간 줄 바로 뒤에 다른 CLI 세션의 글이 와도 같은 턴
        let peer = EventBody::AgentOutput(porchr_proto::AgentOutput { kind: AgentOutputKind::PeerMessage, source: "user".into(), text: Some("ping".into()), raw: Value::Null, meta: None });
        let mut u = Transcript::default();
        feed(&mut u, vec![EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", true)), auto(S::Waiting, Some(1), None), auto(S::Continued, Some(1), None), peer.clone()]);
        assert_eq!(u.turn_starts(), vec![2], "받은 글은 이어 간 턴 가운데");
        // 기다리기 줄은 출력 줄처럼 건너뛴다: 턴 끝 뒤 기다리기 줄 다음의 받은 글은 새 턴
        let mut w = Transcript::default();
        feed(&mut w, vec![EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", true)), auto(S::Waiting, Some(1), None), peer]);
        assert_eq!(w.turn_starts(), vec![2]);
        feed(&mut t, vec![EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", true)), auto(S::Waiting, Some(2), None), auto(S::Stopped, None, Some(R::Cancelled))]);
        assert!(!t.items.iter().any(|i| matches!(i, Item::AutoContinue { live: true, .. })), "취소한 기다리기는 끝났다");
        // 기다리기를 새 기다리기가 바꾸면(에이전트가 스스로 연 턴이 또 한도로 끝났다) 앞 줄은 끝났다
        feed(&mut t, vec![auto(S::Waiting, Some(2), None), agent("스스로 연 턴", Some("b")), EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", true)), auto(S::Waiting, Some(2), None)]);
        let live: Vec<bool> = t.items.iter().filter_map(|i| if let Item::AutoContinue { live, .. } = i { Some(*live) } else { None }).collect();
        assert_eq!(live.iter().filter(|l| **l).count(), 1, "{live:?}");
        assert_eq!(live.last(), Some(&true));
        // 코어가 다시 뜨면 그만둠(core_restarted)이 온다
        feed(&mut t, vec![auto(S::Stopped, None, Some(R::CoreRestarted))]);
        assert!(!t.items.iter().any(|i| matches!(i, Item::AutoContinue { live: true, .. })));
    }

    /// 시험용 받은 글 이벤트
    /// 흐름 넘기기 이벤트: 단계 1 "요청 파악"(from) → 단계 2 "분석"(to). 시험 이벤트의 세션은 "s"다 (`raw`)
    pub fn handoff(from: &str, to: &str, by: porchr_proto::HandoffBy, edited: bool) -> EventBody {
        use porchr_proto::FlowStepRef;
        EventBody::FlowHandoff(porchr_proto::FlowHandoff {
            flow_id: "f1".into(),
            from: FlowStepRef { index: 1, name: "요청 파악".into(), session_id: from.into() },
            to: FlowStepRef { index: 2, name: "분석".into(), session_id: to.into() },
            by,
            edited,
            report_path: "/tmp/f1/01-요청-파악.md".into(),
        })
    }

    /// 흐름: 다음 단계 맨 앞 줄은 앞 단계를, 앞 단계 끝 줄은 다음 단계를 가리킨다. 앞 단계 보고는 어느 단계의 보고인지 안다
    #[test]
    fn flow_links_point_to_the_other_step_and_the_report_knows_its_step() {
        use porchr_proto::HandoffBy;
        let mut t = Transcript::default();
        feed(&mut t, vec![handoff("prev-1", "s", HandoffBy::Agent, true), mail("l1", "prev-1", SessionMessageKind::Handoff, "# 보고"), agent("받았다", Some("m1"))]);
        assert!(matches!(&t.items[0], Item::Flow(f) if f.at_next && f.target() == "prev-1"), "{:?}", t.items[0]);
        assert_eq!(t.items[0].linked_session(), Some("prev-1"), "Enter로 앞 단계");
        assert!(!t.items[0].foldable(), "접는 블록이 아니다");
        assert!(matches!(&t.items[1], Item::Message(m) if m.handoff.as_ref().is_some_and(|h| h.from.index == 1 && h.edited && h.by == HandoffBy::Agent)), "{:?}", t.items[1]);
        assert!(t.is_turn_start(1) && !t.is_turn_start(0), "보고로 턴이 열린다 (이어짐 줄은 턴이 아니다)");
        let mut p = Transcript::default();
        feed(&mut p, vec![agent("넘겼다", Some("m1")), EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false)), handoff("s", "next-2", HandoffBy::User, false)]);
        assert!(matches!(p.items.last(), Some(Item::Flow(f)) if !f.at_next && f.target() == "next-2"), "앞 단계 끝 줄은 다음 단계로");
        // 이어짐 줄 없이 온 앞 단계 보고 (옛 기록): 단계는 모른다
        let mut q = Transcript::default();
        feed(&mut q, vec![mail("l1", "prev-1", SessionMessageKind::Handoff, "보고")]);
        assert!(matches!(&q.items[0], Item::Message(m) if m.handoff.is_none()));
    }

    /// 대화 창 블록의 작업 과정 역할(`work_role`)이 그 블록을 만든 이벤트의 역할(porchr-proto `work_role`)과 같다 (porchr#62): 블록을 만드는
    /// 종류마다, 그리고 공통 녹화 전부. 블록을 만들지 않는 이벤트(상태, spec 블록에 붙는 기록 줄 …)는 맞댈 블록이 없다
    #[test]
    fn block_work_roles_match_event_roles() {
        use porchr_proto::{AgentOutput, AgentSessionAdopted, AutoContinueState, ErrorEvent, HandoffBy, PriorConversation, SessionCleared, SessionForked, TurnEnded};
        fn check(t: &mut Transcript, ev: &RawEvent, what: &str) -> bool {
            let before = t.items.len();
            t.apply(ev);
            let want = ev.typed().unwrap().body.work_role();
            for i in before..t.items.len() {
                assert_eq!(t.block_role(i), want, "{what}: 블록 {i} {:?}", t.items[i]);
            }
            t.items.len() > before
        }
        let out = |kind: AgentOutputKind, meta: Option<Value>| EventBody::AgentOutput(AgentOutput { kind, source: "s".into(), text: Some("x".into()), raw: Value::Null, meta });
        let tool = serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": "tc1", "title": "Read"}})).unwrap();
        let spec = porchr_proto::AgentSpecChanged {
            phase: porchr_proto::SpecPhase::Requested,
            spec: porchr_proto::SpecValues { model: Some("sonnet".into()), effort: None, permission_mode: None },
            previous: None,
            by: Some("porchr-ui".into()),
            delivery: Some(porchr_proto::SpecDelivery::Now),
            reported: None,
            model_differs: false,
            effort_differs: false,
            failed: vec![],
            error: None,
        };
        let mut bodies = vec![
            EventBody::UserMessageChunk(ContentChunk::text("질문", Some("u1".into()))),
            agent("글", Some("a1")),
            EventBody::AgentThoughtChunk(ContentChunk::text("생각", Some("t1".into()))),
            tool,
            EventBody::Plan(Plan { entries: vec![] }),
            EventBody::TurnEnded(TurnEnded::new("end_turn", false)),
            EventBody::Error(ErrorEvent { message: "오류".into() }),
            mail("l1", "peer", SessionMessageKind::Message, "받은 글"),
            EventBody::SessionCleared(SessionCleared { cleared_to: Some("n".into()), ..Default::default() }),
            handoff("prev", "s", HandoffBy::Agent, false),
            auto(AutoContinueState::Waiting, None, None),
            auto(AutoContinueState::Continued, Some(1), None),
            auto(AutoContinueState::Stopped, None, Some(porchr_proto::AutoContinueStop::CoreRestarted)),
            EventBody::AgentSessionAdopted(AgentSessionAdopted { agent_session_id: "a".into(), cwd: "/w".into(), fork: false, title: None }),
            EventBody::PriorConversation(PriorConversation { agent_session_id: "a".into(), text: Some("앞".into()), default_filename: None, error: None }),
            EventBody::SessionForked(SessionForked { forked_from: Some("f".into()), ..Default::default() }),
            EventBody::AgentSpec(spec),
            // 다른 세션에서 받은 글은 밖, 같은 세션 서브에이전트가 보낸 글은 알림, 부모 도구를 못 찾은 서브에이전트 안쪽 출력은 Work
            out(AgentOutputKind::PeerMessage, Some(serde_json::json!({"porchr": {"peer": {"cli": "Claude Code", "from": "x"}}}))),
            out(AgentOutputKind::PeerMessage, Some(serde_json::json!({"porchr": {"peer": {"cli": "Claude Code", "task": "a1"}}}))),
            out(AgentOutputKind::Hook, Some(serde_json::json!({"porchr": {"parentToolCallId": "gone"}}))),
        ];
        // 부모 도구를 못 찾은 서브에이전트 안쪽 글·생각·사용자 조각·도구 호출도 Work (맨 위 블록이 된다)
        let gone = serde_json::json!({"porchr": {"parentToolCallId": "gone"}});
        let inner = |t: &str, id: &str| {
            let mut c = ContentChunk::text(t, Some(id.into()));
            c.meta = Some(gone.clone());
            c
        };
        bodies.extend([
            EventBody::AgentMessageChunk(inner("안쪽 글", "im")),
            EventBody::AgentThoughtChunk(inner("안쪽 생각", "it")),
            EventBody::UserMessageChunk(inner("안쪽 사용자 조각", "iu")),
            serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": "it1", "title": "Read", "_meta": gone}})).unwrap(),
        ]);
        use AgentOutputKind::*;
        for k in [TaskNotification, Hook, CliText, Interrupted, Stderr, UnsupportedRequest, Unlisted, PeerMessage, Unknown] {
            bodies.push(out(k, None));
        }
        let mut t = Transcript::default();
        for b in bodies {
            let what = format!("{b:?}");
            let ev = raw(t.last_seq + 1, b);
            assert!(check(&mut t, &ev, &what), "블록을 만든다: {what}");
        }
        for name in ["multiturn", "markdown", "subagent", "plan", "permission", "question", "interrupt"] {
            let mut t = Transcript::default();
            for ev in fixture(name) {
                check(&mut t, &ev, name);
            }
        }
    }

    /// 부모 도구를 못 찾아 맨 위 블록이 된 서브에이전트 안쪽 글·생각·사용자 조각도 proto(다른 세션의 대화 읽기)처럼 Work다 (porchr#62):
    /// 블록으로 센 Work 범위와 이벤트 역할로 센 범위가 같다
    #[test]
    fn orphan_subagent_chunks_are_work() {
        let inner = serde_json::json!({"porchr": {"parentToolCallId": "gone"}});
        let chunk = |t: &str, id: &str| {
            let mut c = ContentChunk::text(t, Some(id.into()));
            c.meta = Some(inner.clone());
            c
        };
        let tool = serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": "t1", "title": "Read"}})).unwrap();
        for orphan in [
            EventBody::AgentMessageChunk(chunk("서브에이전트 안쪽 글", "m9")),
            EventBody::AgentThoughtChunk(chunk("서브에이전트 안쪽 생각", "t9")),
            EventBody::UserMessageChunk(chunk("서브에이전트에 준 글", "u9")),
        ] {
            let bodies = vec![
                EventBody::UserMessageChunk(ContentChunk::text("질문", Some("u1".into()))),
                tool.clone(),
                orphan.clone(),
                agent("끝 글", Some("m2")),
                EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false)),
            ];
            let roles: Vec<WorkRole> = bodies.iter().map(|b| b.work_role()).collect();
            let mut t = Transcript::default();
            feed(&mut t, bodies);
            assert_eq!(t.items.len(), 5, "{:?}", t.items);
            assert_eq!(t.work_spans(), porchr_proto::work_spans(&roles), "{orphan:?}");
        }
    }

    /// Work 범위: 도는 턴에서 마지막 글은 Work 밖이다가 도구가 오면 든다, 권한 요청이 Work를 가른다, 턴 끝 줄은 늘 밖 (porchr#62)
    #[test]
    fn work_spans_follow_the_running_turn() {
        let tool = |id: &str| serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": id, "title": "Read"}})).unwrap();
        let mut t = Transcript::default();
        feed(&mut t, vec![EventBody::UserMessageChunk(ContentChunk::text("질문", Some("u1".into()))), tool("t1"), agent("중간 글", Some("a1"))]);
        assert_eq!(t.work_spans(), vec![1..2], "지금까지의 마지막 글은 밖");
        feed(&mut t, vec![tool("t2")]);
        assert_eq!(t.work_spans(), vec![1..4], "뒤에 도구가 오면 그 글도 Work에");
        let perm = fixture("permission").into_iter().find(|e| e.kind == "permission_request").unwrap().typed().unwrap().body;
        feed(&mut t, vec![perm, tool("t3"), agent("끝 글", Some("a2")), EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false))]);
        assert_eq!(t.work_spans(), vec![1..4, 5..6], "권한 요청이 Work를 가른다, 마지막 글·턴 끝은 밖");
        // 열쇠는 Work 첫 블록의 seq (블록 번호가 아니라)
        assert_eq!(t.block_key(1), t.seqs[1]);
    }

    /// 에이전트 CLI의 메시지가 아닌 출력(알림 블록)은 그 턴을 연 글과 마지막 글 사이면 Work 안이다 (porchr#62): 사용자 글 뒤 훅 출력,
    /// 마지막 도구와 마지막 글 사이의 백그라운드 작업 알림. 마지막 글 뒤(멈춤 글 등)와 여는 글 없이 턴을 연 알림은 밖
    #[test]
    fn notices_between_the_opening_and_the_last_text_are_work() {
        let out = |kind: AgentOutputKind| EventBody::AgentOutput(porchr_proto::AgentOutput { kind, source: "s".into(), text: Some("x".into()), raw: Value::Null, meta: None });
        let tool = |id: &str| serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": id, "title": "Read"}})).unwrap();
        let mut t = Transcript::default();
        feed(
            &mut t,
            vec![
                EventBody::UserMessageChunk(ContentChunk::text("질문", Some("u1".into()))),
                out(AgentOutputKind::Hook),
                tool("t1"),
                out(AgentOutputKind::TaskNotification),
                agent("끝 글", Some("m1")),
                out(AgentOutputKind::Interrupted),
                EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false)),
                out(AgentOutputKind::TaskNotification),
                tool("t2"),
                agent("둘째 끝 글", Some("m2")),
            ],
        );
        assert_eq!(t.items.len(), 10);
        assert_eq!(t.work_spans(), vec![1..4, 8..9], "훅 출력·도구 뒤 알림은 안, 마지막 글 뒤와 턴을 연 알림은 밖");
    }

    /// 도구·생각 없이 답만 한 턴도 여는 글과 마지막 글 사이의 알림(훅 출력, 스킬 본문)은 Work다. porchr 줄(spec 바꿈 …)은 턴을 열지
    /// 않는다: 쉬는 동안 남은 그 줄 뒤에 에이전트가 스스로 연 턴의 알림은 밖. 받은 글·자동 이어 가기로 연 턴은 여는 글처럼 (porchr#62)
    #[test]
    fn notices_in_a_turn_without_tools_and_only_openers_open() {
        use porchr_proto::{AutoContinueState, SessionMessageKind, SpecDelivery, SpecPhase, SpecValues};
        let out = |kind: AgentOutputKind| EventBody::AgentOutput(porchr_proto::AgentOutput { kind, source: "s".into(), text: Some("x".into()), raw: Value::Null, meta: None });
        let tool = |id: &str| serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": id, "title": "Read"}})).unwrap();
        let end = || EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false));
        let spec = porchr_proto::AgentSpecChanged {
            phase: SpecPhase::Requested,
            spec: SpecValues { model: Some("sonnet".into()), effort: None, permission_mode: None },
            previous: None,
            by: Some("porchr-ui".into()),
            delivery: Some(SpecDelivery::Now),
            reported: None,
            model_differs: false,
            effort_differs: false,
            failed: vec![],
            error: None,
        };
        let mut t = Transcript::default();
        feed(
            &mut t,
            vec![
                // 0 질문, 1 훅 출력, 2 답, 3 턴 끝: 도구 없는 턴의 훅 출력은 Work
                EventBody::UserMessageChunk(ContentChunk::text("질문", Some("u1".into()))),
                out(AgentOutputKind::Hook),
                agent("답", Some("m1")),
                end(),
                // 4 spec 줄, 5 알림, 6 도구, 7 글, 8 턴 끝: porchr 줄 뒤 에이전트가 스스로 연 턴의 알림은 밖
                EventBody::AgentSpec(spec),
                out(AgentOutputKind::TaskNotification),
                tool("t1"),
                agent("스스로 한 일", Some("m2")),
                end(),
                // 9 받은 글, 10 스킬 본문, 11 답, 12 턴 끝: 받은 글로 연 턴도
                mail("l1", "peer", SessionMessageKind::Message, "받은 글"),
                out(AgentOutputKind::CliText),
                agent("받은 글에 답", Some("m3")),
                end(),
                // 13 자동 이어 가기(이어 갔다), 14 훅 출력, 15 답: 이어 간 줄도 턴을 연다
                auto(AutoContinueState::Continued, Some(1), None),
                out(AgentOutputKind::Hook),
                agent("이어 간 답", Some("m4")),
            ],
        );
        assert_eq!(t.items.len(), 16, "{:?}", t.items);
        assert_eq!(t.work_spans(), vec![1..2, 6..7, 10..11, 14..15]);
    }

    /// Work 보기: 처음 모양 하나에서 접기·펴기, 숨김 동안 편 Work만 보인다, 덮개 (porchr#62)
    #[test]
    fn work_cover_folds_hides_and_reveals() {
        let spans = vec![1..3, 4..5];
        let key = |i: usize| i as u64 * 10;
        let mut v = WorkView::default();
        let c = |v: &WorkView, hide: bool| work_cover(6, &spans, key, v, hide);
        assert_eq!(c(&v, false), vec![Cover::Shown; 6], "처음은 펼침 (Work가 없던 때와 같다)");
        assert!(v.set_folded(10, true) && !v.set_folded(10, true));
        assert_eq!(c(&v, false), vec![Cover::Shown, Cover::Head(2), Cover::Covered, Cover::Shown, Cover::Shown, Cover::Shown]);
        assert_eq!(c(&v, true), vec![Cover::Shown, Cover::Hidden, Cover::Hidden, Cover::Shown, Cover::Hidden, Cover::Shown], "숨김: 줄 없음");
        v.set_revealed(40, true);
        assert_eq!(c(&v, true)[4], Cover::Shown, "숨김 동안 편 Work");
        v.set_revealed(10, true);
        assert_eq!(c(&v, true)[1], Cover::Head(2), "숨김 동안 편 Work도 접힘은 그대로");
        v.clear_revealed();
        assert!(c(&v, true)[1..3].iter().all(|x| *x == Cover::Hidden));
        assert!(v.set_folded(10, false) && v.flipped.is_empty() == !WORK_FOLDED);
    }

    pub fn mail(id: &str, from: &str, kind: SessionMessageKind, text: &str) -> EventBody {
        EventBody::SessionMessage(porchr_proto::SessionMessage {
            message_id: id.into(),
            from_session_id: from.into(),
            kind,
            text: text.into(),
            sent_ts: 0,
            stop_reason: (kind == SessionMessageKind::Result).then(|| "end_turn".into()),
            is_error: false,
        })
    }

    #[test]
    fn mail_opens_a_turn_and_batched_mail_is_one_turn() {
        let mut t = Transcript::default();
        let end = || EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false));
        feed(&mut t, vec![EventBody::UserMessageChunk(ContentChunk::text("질문", None)), agent("답", Some("m1")), end()]);
        t.suggestion = Some("다음".into());
        // 쌓인 글 둘은 한 턴에 묶여 잇달아 온다
        feed(&mut t, vec![mail("l1", "main-1", SessionMessageKind::Message, "첫 글\n둘째 줄"), mail("l2", "sub-1", SessionMessageKind::Result, "보고"), agent("받았다", Some("m2")), end()]);
        assert_eq!(t.suggestion, None, "받은 글로 턴이 열리면 다음 질문 추천은 낡았다");
        assert!(matches!(&t.items[3], Item::Message(m) if m.from == "main-1" && m.text == "첫 글\n둘째 줄" && m.kind == SessionMessageKind::Message));
        assert!(matches!(&t.items[4], Item::Message(m) if m.kind == SessionMessageKind::Result && m.stop_reason.as_deref() == Some("end_turn")));
        assert_eq!(t.turn_starts(), vec![0, 3], "첫 받은 글만 턴을 연다");
        assert_eq!(t.turn_of(5), 2);
        assert_eq!(t.items[3].linked_session(), Some("main-1"), "Enter로 보낸 세션에");
        // 같은 messageId의 글 조각은 지금 턴(받은 글 뒤) 안에서만 모은다
        feed(&mut t, vec![mail("l3", "main-1", SessionMessageKind::Message, "또"), agent("이어", Some("m2"))]);
        assert!(matches!(t.items.last(), Some(Item::Agent { text, .. }) if text == "이어"), "앞 턴의 같은 id 글에 붙이지 않는다");
    }
}
