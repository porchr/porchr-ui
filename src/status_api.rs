//! 플러그인 API 3의 상태 읽기: `porchr.status()`(지금 세션의 상태 묶음)와 `porchr.usage()`(에이전트마다
//! 구독 사용량). 머리줄·진행 줄·작업 줄을 그리는 화면 플러그인(porchr-code statusline)이 읽는다. 값은 에이전트가 알린 것·엔진이 센 것
//! 그대로이고 글로 바꾸는 것(남은 시간, 토큰 수, 색)은 플러그인이 한다. 바뀌면 `on_ui("status")`·`on_ui("usage")` (plugin.rs).
//!
//! 표는 UI API라 Lua식 snake_case다. JSON null은 Lua nil.

use crate::model::{Ask, Item};
use crate::state::UiState;
use porchr_proto::RateLimit;
use serde_json::{json, Value};

/// 한도 창들 (`windows`: 받은 차례. 옛 기록이면 5시간·7일) + 받은 때 `ts`(밀리초). `usage.rs`의 `windows`와 같은 풀이
fn limits(r: &RateLimit, ts: u64) -> Value {
    let windows: Vec<Value> = crate::usage::windows(r)
        .into_iter()
        .map(|(name, w)| json!({"name": name, "utilization": w.utilization, "resets_at": w.resets_at, "status": w.status}))
        .collect();
    // 추가 사용량 (overage: 상태·쓰지 못하는 까닭·쓰는 중인가, 구독 사용량 창이 보인다)
    json!({"ts": ts, "windows": windows, "overage_status": r.overage_status, "overage_disabled_reason": r.overage_disabled_reason, "using_overage": r.using_overage})
}

/// `porchr.status()`: 지금 세션의 상태 묶음
pub fn status(st: &UiState) -> Value {
    let s = &st.transcript.status;
    let me = st.sessions.get(&st.session_id);
    let agent = st.login_agent();
    // 턴 진행: 몇 초째, 받은 글자 수(코어 알림 session.turn_progress), 하는 일(도는 도구가 있으면 tool, 쓰는 중인 답 글이면 writing, 그 밖은 thinking)
    let turn = st.in_turn().then(|| {
        let tool = st.running_tool();
        let doing = match st.transcript.items.last() {
            _ if tool.is_some() => "tool",
            Some(Item::Agent { open: true, .. }) => "writing",
            _ => "thinking",
        };
        json!({"started": s.turn_started, "seconds": st.turn_seconds(), "chars": s.turn_chars, "doing": doing, "tool": tool})
    });
    // 기다리는 요청: 맨 앞의 종류와 수
    let asks = st.transcript.pending.first().map(|a| {
        let kind = match a {
            Ask::Permission(_) if a.is_plan() => "plan",
            Ask::Permission(_) => "permission",
            Ask::Question(_) => "question",
        };
        json!({"kind": kind, "count": st.transcript.pending.len()})
    });
    let tasks: Vec<Value> = s
        .background_tasks
        .iter()
        .map(|t| {
            json!({
                "task_id": t.task_id,
                "parent_task_id": t.parent_task_id,
                "task_type": t.task_type,
                "subagent_type": t.subagent_type,
                "description": t.description,
                "tool_uses": t.progress.as_ref().and_then(|p| p.tool_uses),
                "total_tokens": t.progress.as_ref().and_then(|p| p.total_tokens),
            })
        })
        .collect();
    let mut v = json!({
        // welcome 상태(세션이 없는 탭)면 nil
        "session_id": (!st.welcome()).then_some(st.session_id.as_str()),
        "agent": agent,
        "cwd": st.cwd,
        "state": s.state.map(|x| x.name()),
        "in_turn": st.in_turn(),
        "model": s.model,
        "model_name": s.model_name,
        "context": s.context_ratio(),
        "effort": s.effort.as_ref().and_then(|e| e.level.clone()),
        // 에이전트가 알린 지금 권한 모드, porchr가 넘긴(넘길) 모드
        "permission_mode": s.permission_mode,
        "requested_mode": requested_mode(st, me),
        // 이 세션이 받은 한도 (코어가 모은 값이 없을 때 쓴다: 옛 코어, 올린 직후)
        "rate_limit": s.rate_limit.as_ref().map(|r| limits(r, s.rate_limit_ts.unwrap_or(0))),
        "turn": turn,
        "asks": asks,
        "waiting_others": st.sessions.waiting_others(&st.session_id).len(),
        "mcp_pending": s.mcp_pending(),
    });
    // json! 매크로 한도에 닿지 않게 따로
    v["background_tasks"] = Value::Array(tasks);
    v["connected"] = json!(st.connected);
    // 세션의 agent spec (코어가 정한 것: 넘기는 모델·effort, 턴 끝에 바뀜, 받아들였지만 다름). 정한 것이 없으면 nil
    v["spec"] = spec(st);
    // 코어와 프로토콜 판이 맞지 않는다 (머리줄 표 tag, 알림 글 message)
    v["compat"] = json!(st.compat.as_ref().map(|c| json!({"tag": c.tag, "message": c.message})));
    // 깐 porchr와 도는 코어의 버전 차이
    v["core_gap"] = json!(st.core_gap.as_ref().map(|g| json!({"installed": g.installed, "running": g.running})));
    v
}

/// porchr가 넘긴(넘길) 권한 모드: 세션 목록의 지금 값 (정한 모드, 아직 정하지 않았으면 처음 띄울 때 넘길 모드), 목록에 없으면 이 세션을
/// 열 때 받은 값. 세션 목록이 바뀌면(처음 띄우며 정했다, 설정 파일·처음 실행 답을 고쳤다) 따라 바뀐다
pub(crate) fn requested_mode(st: &UiState, me: Option<&porchr_proto::SessionInfo>) -> Option<String> {
    match me {
        Some(i) => i.permission_mode.clone().or_else(|| i.launch_permission_mode.as_ref().map(|m| m.mode.clone())),
        None => st.requested_mode.clone(),
    }
}

/// `porchr.status().spec`: 지금 세션의 agent spec (`SessionInfo.spec`). 모델 표시 이름은 그 CLI가 알린 모델 목록에서 (`model_name`)
pub fn spec(st: &UiState) -> Value {
    let Some(sp) = st.sessions.get(&st.session_id).and_then(|i| i.spec.as_ref()).filter(|s| !s.is_empty()) else {
        return Value::Null;
    };
    let origin = |o: Option<porchr_proto::ValueOrigin>| o.map(|o| o.name());
    json!({
        "model": sp.model,
        "model_name": sp.model.as_ref().and_then(|m| model_name(st, m)),
        "model_origin": origin(sp.model_origin),
        "effort": sp.effort,
        "effort_origin": origin(sp.effort_origin),
        "pending": sp.pending,
        "model_differs": sp.model_differs,
        "effort_differs": sp.effort_differs,
    })
}

/// `session.spec.set` 동작의 콜백 값: `{ spec, delivery, reported, permission_mode, failed }` (Lua식 snake_case, 없는 칸은 nil). `failed`는
/// 요청한 칸 가운데 일부만 됐을 때 못 한 칸 `{ {field, error}, … }` (모두 됐으면 nil)
pub fn spec_set_json(r: &porchr_proto::rpc::SpecSetResult) -> Value {
    let sp = &r.spec;
    let origin = |o: Option<porchr_proto::ValueOrigin>| o.map(|o| o.name());
    json!({
        "spec": {
            "model": sp.model,
            "model_origin": origin(sp.model_origin),
            "effort": sp.effort,
            "effort_origin": origin(sp.effort_origin),
            "pending": sp.pending,
            "model_differs": sp.model_differs,
            "effort_differs": sp.effort_differs,
        },
        "delivery": r.delivery.and_then(|d| serde_json::to_value(d).ok()),
        "reported": r.reported.as_ref().map(|v| json!({"model": v.model, "effort": v.effort, "permission_mode": v.permission_mode})),
        "permission_mode": r.permission_mode.as_ref().map(|p| p.mode.clone()),
        "failed": (!r.failed.is_empty()).then(|| r.failed.iter().map(|f| json!({"field": f.field, "error": f.error})).collect::<Vec<_>>()),
    })
}

/// `session.spec.set`에 보낸 칸 (`Effect::SpecSet`의 값): 일부만 됐을 때 된 칸을 값과 같이 알린다
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpecAsked {
    pub session_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: Option<String>,
}

/// 요청한 칸 가운데 일부만 됐을 때(`failed`가 비지 않았다)의 알림 글 하나: 된 칸은 값과 같이, 안 된 칸은 보낸 값과 까닭과 같이. 칸 이름은 대화 창
/// spec 블록과 같다 (모델 값은 보는 세션이면 그 CLI의 표시 이름). 모두 됐으면 None
pub fn spec_partial_notice(st: &UiState, asked: &SpecAsked, failed: &[porchr_proto::rpc::SpecFailure]) -> Option<String> {
    if failed.is_empty() {
        return None;
    }
    let label = |field: &str| match field {
        "model" => t!("view.spec_model").into_owned(),
        "effort" => t!("view.spec_effort").into_owned(),
        "permission_mode" => t!("view.spec_permission").into_owned(),
        other => other.to_string(),
    };
    let shown = |field: &str, v: &str| match field {
        "model" if asked.session_id == st.session_id => model_name(st, v).unwrap_or_else(|| v.to_string()),
        _ => v.to_string(),
    };
    let fields = [("model", &asked.model), ("effort", &asked.effort), ("permission_mode", &asked.permission_mode)];
    let done: Vec<String> = fields
        .iter()
        .filter(|(f, _)| !failed.iter().any(|x| x.field == *f))
        .filter_map(|(f, v)| v.as_ref().map(|v| format!("{} {}", label(f), shown(f, v))))
        .collect();
    let bad: Vec<String> = failed
        .iter()
        .map(|x| {
            let v = fields.iter().find(|(f, _)| *f == x.field).and_then(|(_, v)| v.as_ref());
            match v {
                Some(v) => format!("{} {} ({})", label(&x.field), shown(&x.field, v), x.error),
                None => format!("{} ({})", label(&x.field), x.error),
            }
        })
        .collect();
    if done.is_empty() {
        return Some(t!("app.spec_failed", error = bad.join("; ")).into_owned());
    }
    Some(t!("app.spec_partial", done = done.join(", "), failed = bad.join("; ")).into_owned())
}

/// 모델 값의 표시 이름 (그 CLI가 알린 목록에 그 값이 있을 때)
fn model_name(st: &UiState, value: &str) -> Option<String> {
    st.transcript.models.iter().find(|m| m.value == value).and_then(|m| m.display_name.clone())
}

/// `porchr.models()`: 지금 세션의 에이전트 CLI가 고를 수 있다고 알린 모델, 그 CLI의 차례 (`available_models`)
pub fn models(st: &UiState) -> Value {
    models_json(&st.transcript.models)
}

/// 모델 목록 하나 (`porchr.models()`, `porchr.agents()`의 `models`)
pub fn models_json(models: &[porchr_proto::AgentModel]) -> Value {
    Value::Array(
        models
            .iter()
            .map(|m| {
                json!({
                    "value": m.value,
                    "display_name": m.display_name,
                    "description": m.description,
                    "resolved_model": m.resolved_model,
                    "supports_effort": m.supports_effort,
                    "effort_levels": m.effort_levels,
                })
            })
            .collect(),
    )
}

/// `porchr.usage()`: 에이전트 이름 → 코어가 모든 세션에서 모은 가장 최근 값 (`{agent, ts, windows, overage_status, overage_disabled_reason,
/// using_overage, session_id, source}`)
pub fn usage(st: &UiState) -> Value {
    let mut out = serde_json::Map::new();
    for (agent, u) in &st.usage.agents {
        let mut v = limits(&u.rate_limit, u.ts);
        v["agent"] = json!(agent);
        v["session_id"] = json!(u.session_id);
        v["source"] = serde_json::to_value(u.source).unwrap_or(Value::Null);
        out.insert(agent.clone(), v);
    }
    Value::Object(out)
}

/// `porchr.pinned()`: 설정 파일 `[[pinned]]`의 이름 붙인 spec, 적은 차례 그대로 `{ name, agent, model, effort, permission_mode }` (없는 칸은
/// nil). 에이전트가 달라도 한 목록이다 (코어가 모르는 에이전트도): 고를 수 있는지는 플러그인이 지금 세션의 에이전트와 맞대어 본다
pub fn pinned(st: &UiState) -> Value {
    Value::Array(
        st.pinned
            .iter()
            .map(|p| json!({ "name": p.name, "agent": p.agent, "model": p.model, "effort": p.effort, "permission_mode": p.permission_mode }))
            .collect(),
    )
}

/// 바뀌었나를 보는 지문
pub fn fingerprint(v: &Value) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.to_string().hash(&mut h);
    h.finish()
}

/// 턴이 도는 동안 다음 초가 바뀌는 때 (`status().turn.seconds`가 바뀌면 `on_ui("status")`: 진행 줄의 경과)
pub fn next_second(st: &UiState) -> Option<std::time::Instant> {
    let start = st.transcript.status.turn_started.filter(|_| st.in_turn())?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).ok()?;
    let elapsed = now.saturating_sub(start);
    let wait = 1000 - elapsed % 1000;
    Some(std::time::Instant::now() + std::time::Duration::from_millis(wait))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_has_the_turn_asks_and_limits() {
        let mut st = UiState::new("s1".into(), "/w".into(), None);
        let v = status(&st);
        assert_eq!(v["session_id"], "s1");
        assert_eq!(v["agent"], "claude", "세션 목록에 없으면 claude");
        assert!(v["turn"].is_null() && v["asks"].is_null() && v["rate_limit"].is_null());
        assert_eq!(v["connected"], true);
        // 권한 요청까지 (seq 11: 답하기 전)
        for ev in crate::model::tests::fixture("permission").into_iter().take_while(|e| e.seq <= 11) {
            st.apply_event(&ev);
        }
        let v = status(&st);
        assert_eq!(v["asks"]["kind"], "permission");
        assert_eq!(v["asks"]["count"], 1);
        assert_eq!(v["turn"]["doing"], "tool", "권한을 기다리는 도구가 돈다");
        let w = &v["rate_limit"]["windows"];
        assert!(w.is_null() || w.is_array());
    }

    /// porchr가 넘길 권한 모드는 세션 목록을 따른다: 띄우기 전에는 처음 띄울 때 넘길 모드, 정하면 정한 모드
    #[test]
    fn requested_mode_follows_the_session_list() {
        let mut st = UiState::new("s1".into(), "/w".into(), Some("plan".into()));
        assert_eq!(status(&st)["requested_mode"], "plan", "목록에 없으면 열 때 받은 값");
        let mut me = crate::sessions::tests::info("s1", porchr_proto::SessionState::Idle, 1, 1);
        me.permission_mode = None;
        me.launch_permission_mode = Some(porchr_proto::EffectiveMode { mode: "auto".into(), origin: porchr_proto::ValueOrigin::Setup });
        st.sessions.set_all(vec![me.clone()]);
        assert_eq!(status(&st)["requested_mode"], "auto", "띄우기 전: 처음 띄울 때 넘길 모드");
        me.launch_permission_mode = None;
        me.permission_mode = Some("manual".into());
        st.sessions.set_all(vec![me.clone()]);
        assert_eq!(status(&st)["requested_mode"], "manual", "정한 모드");
        me.permission_mode = None;
        st.sessions.set_all(vec![me]);
        assert!(status(&st)["requested_mode"].is_null(), "넘기지 않는다 (CLI 자기 설정)");
    }

    /// spec 요청의 일부만 됐다: 알림 하나에 된 칸(값과, 모델은 표시 이름)과 안 된 칸(보낸 값과 까닭). 콜백 값의 failed. 모두 됐으면 알리지 않는다
    #[test]
    fn partial_spec_change_tells_what_changed_and_what_did_not() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut st = UiState::new("s1".into(), "/w".into(), None);
        st.transcript.models = vec![porchr_proto::AgentModel {
            value: "opus".into(),
            display_name: Some("Opus 5.5".into()),
            description: None,
            resolved_model: Some("claude-opus-5-5".into()),
            supports_effort: Some(true),
            effort_levels: vec!["high".into(), "xhigh".into()],
        }];
        let asked = SpecAsked { session_id: "s1".into(), model: Some("opus".into()), effort: Some("xhigh".into()), permission_mode: Some("bypassPermissions".into()) };
        let refused = porchr_proto::rpc::SpecFailure { field: "permission_mode".into(), error: "Cannot set permission mode to bypassPermissions".into() };
        assert_eq!(spec_partial_notice(&st, &asked, &[]), None, "모두 됐으면 알리지 않는다");
        assert_eq!(
            spec_partial_notice(&st, &asked, std::slice::from_ref(&refused)).as_deref(),
            Some("spec을 일부만 바꿨다 · 바꿈: 모델 Opus 5.5, effort xhigh · 못 바꿈: 권한 bypassPermissions (Cannot set permission mode to bypassPermissions)")
        );
        // 다른 세션에 보낸 것이면 모델 값 그대로 (보는 세션의 모델 목록이 아니다), 못 한 칸이 둘
        let other = SpecAsked { session_id: "s2".into(), ..asked.clone() };
        let effort = porchr_proto::rpc::SpecFailure { field: "effort".into(), error: "no answer".into() };
        assert_eq!(
            spec_partial_notice(&st, &other, &[effort, refused.clone()]).as_deref(),
            Some("spec을 일부만 바꿨다 · 바꿈: 모델 opus · 못 바꿈: effort xhigh (no answer); 권한 bypassPermissions (Cannot set permission mode to bypassPermissions)")
        );
        // 콜백 값: failed는 일부만 됐을 때만
        let mut r = porchr_proto::rpc::SpecSetResult { spec: Default::default(), delivery: None, reported: None, permission_mode: None, failed: vec![] };
        assert!(spec_set_json(&r)["failed"].is_null());
        r.failed = vec![refused];
        assert_eq!(spec_set_json(&r)["failed"], json!([{ "field": "permission_mode", "error": "Cannot set permission mode to bypassPermissions" }]));
    }

    #[test]
    fn usage_is_keyed_by_agent_with_windows() {
        let mut st = UiState::new("s1".into(), "/w".into(), None);
        let rl = RateLimit { five_hour: Some(0.3), seven_day: Some(0.1), ..Default::default() };
        st.usage.update(porchr_proto::rpc::AgentUsage { agent: "claude".into(), rate_limit: rl, ts: 5_000, session_id: "s2".into(), source: Default::default() });
        let v = usage(&st);
        assert_eq!(v["claude"]["ts"], 5_000);
        assert_eq!(v["claude"]["session_id"], "s2");
        assert_eq!(v["claude"]["source"], "event");
        assert_eq!(v["claude"]["windows"][0]["name"], "five_hour");
        assert_eq!(v["claude"]["windows"][0]["utilization"], 0.3);
        assert_eq!(v["claude"]["windows"][1]["name"], "seven_day");
    }
}
