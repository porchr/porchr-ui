//! 플러그인 API 3의 답 고르기: 기다리는 요청 읽기(`porchr.asks()`·`on_ui("asks")`), 맡기(`porchr.ask.claim`),
//! 답(`porchr.ask.respond`·`porchr.ask.edit_report`)과 엔진이 지키는 것.
//!
//! - 답 창은 이름이 `permission`인 창 하나다 (porchr-nvim·안내서·사용자 `init.lua`가 기대는 이름). 화면 플러그인(porchr-code ask)이 그 이름의
//!   Lua 창을 열고 맨 앞 요청을 맡는다. **맨 앞 요청을 맡아 보이는 창이 없으면**(플러그인이 없다·오류·맡지 않았다·창이 닫힘·숨음·크기 0)
//!   엔진이 최소판 답 고르기(ask.rs의 줄·키, view.rs)를 띄운다: 권한 요청이 안 보인 채 멈추지 않게. 지난 이벤트를 다시 받는 동안은 따지지 않는다
//! - 엔진이 지키는 것: ① 답은 맡은 창에 **지금 보이는** 맨 앞 요청에만 ② 보이기 시작한 뒤 [`crate::ask::SETTLE`] 동안은 받지 않는다
//!   ③ 답 창에 포커스가 있을 때 창이 받지 않은 글자 키 바로 뒤의 Enter로 부른 답은 받지 않는다 (한글 상태 ㅛ+Enter: 플러그인은 그 글자를
//!   보지 못한다) ④ 보이기 시작한 뒤 잠깐 안에 무슨 키든 왔으면 그 뒤 첫 확정을 한 번 받지 않는다 (요청이 뜨는 줄 모르고 치던 `j` Enter)
//!   ⑤ 답은 사용자가 누른 키·마우스를 처리하는 동안에만 (타이머·고리 안의 답은 받지 않는다). 어느 답 창 플러그인이든.
//!   답은 코어 동작으로만 간다 (코어가 원본에 남긴다)
//! - 표는 UI API라 Lua식 snake_case다. 보이는 글(권한 제목·자세히)은 대화 창의 블록 제목과 같은 엔진 글이다

use crate::model::{flow_gate, held_from, permission_text, question_fields, Ask};
use crate::state::UiState;
use porchr_proto::{ElicitationProperty, PermissionOptionKind};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// 답을 받을 수 있나를 가리는 것 (플러그인 호스트와 UI 상태가 같이 본다)
#[derive(Debug)]
pub struct Gate {
    /// 보이기 시작한 뒤 답을 받지 않는 시간 (시험은 0)
    pub settle: Duration,
    /// 플러그인이 맡은 요청 (`porchr.ask.claim`)
    pub claimed: Option<String>,
    /// 지난 그림에서 맡은 창에 보인 맨 앞 요청과 보이기 시작한 때
    pub visible: Option<(String, Instant)>,
    /// 답 창에 포커스가 있을 때 창이 받지 않은 글자 키를 눌렀다
    pub guard: bool,
    /// 지금 처리하는 키가 그 글자 바로 뒤의 Enter다 (이 키로 부른 답은 받지 않는다)
    pub enter_guard: bool,
    /// 사용자가 누른 키·마우스를 처리하는 중 (답은 이때만 받는다)
    pub user: bool,
    /// 보이기 시작한 뒤 잠깐 안에(또는 보이기 전에) 답 창 키가 왔다: 그 뒤 첫 확정을 한 번 받지 않는다. 값은 그때 보이던 요청
    /// (None이면 아무것도 보이지 않을 때 친 키: 다음에 보이는 요청을 지킨다. 다른 요청이 보이기 시작하면 그 요청 것은 푼다)
    pub early: Option<Option<String>>,
    /// 이번 키에서 `early`로 확정을 막았다 (키가 끝나면 `early`를 푼다)
    early_hit: bool,
}

impl Default for Gate {
    fn default() -> Self {
        Gate { settle: crate::ask::SETTLE, claimed: None, visible: None, guard: false, enter_guard: false, user: false, early: None, early_hit: false }
    }
}

impl Gate {
    /// 플러그인을 다시 읽을 때: 옛 Lua 상태가 맡은 것·보인 것만 잊는다 (새 플러그인이 다시 맡는다, 그동안은 엔진 최소판).
    /// 치던 글 막기·이른 키 막기는 남긴다 (다시 읽는 사이에 막기가 풀리지 않게)
    pub fn forget_claims(&mut self) {
        self.claimed = None;
        self.visible = None;
    }

    /// 그 요청에 지금 답해도 되나. 안 되면 까닭 (답 창에 보일 글)
    pub fn check(&mut self, request_id: &str) -> Result<(), String> {
        if !self.user {
            return Err(t!("ask.not_user").into_owned());
        }
        if self.enter_guard {
            return Err(t!("ask.letter_not_answer").into_owned());
        }
        match &self.visible {
            Some((id, at)) if id == request_id => {
                if at.elapsed() < self.settle {
                    return Err(t!("ask.just_shown").into_owned());
                }
            }
            _ => return Err(t!("ask.not_shown").into_owned()),
        }
        if self.early.is_some() {
            self.early_hit = true;
            return Err(t!("ask.just_shown").into_owned());
        }
        Ok(())
    }

    /// 사용자가 누른 키·마우스를 처리하는 중인가 (엔진 동작 `permission.allow`·`deny`도 본다)
    pub fn by_user(&self) -> bool {
        self.user
    }

    /// 사용자가 누른 마우스를 처리하는 동안 (키는 [`Self::key_begin`])
    pub fn user_input(&mut self, on: bool) {
        self.user = on;
        if !on && std::mem::take(&mut self.early_hit) {
            self.early = None;
        }
    }

    /// 그림마다: 맡은 창에 보인 맨 앞 요청 (안 보이면 None). 새로 보이기 시작하면 그때부터 잰다
    pub fn note_visible(&mut self, id: Option<&str>) {
        match (id, &self.visible) {
            (Some(now), Some((was, _))) if now == was => {}
            (Some(now), _) => {
                // 다른 요청을 보며 친 키의 막기는 이 요청에 가져오지 않는다
                if matches!(&self.early, Some(Some(old)) if old != now) {
                    self.early = None;
                }
                self.visible = Some((now.to_string(), Instant::now()))
            }
            (None, _) => self.visible = None,
        }
    }

    /// 답 창 키 하나를 처리하기 전: Enter(꾸밈 키 없이)면 앞의 글자 키를 본다. 보이기 시작한 뒤 잠깐 안(이나 보이기 전)의 키면 `early`
    pub fn key_begin(&mut self, enter: bool) {
        self.user = true;
        self.enter_guard = enter && self.guard;
        if self.visible.as_ref().is_none_or(|(_, at)| at.elapsed() < self.settle) {
            self.early = Some(self.visible.as_ref().map(|(id, _)| id.clone()));
        }
    }

    /// 답 창 키 하나를 처리한 뒤: 창이 받지 않은 글자 키였나
    pub fn key_end(&mut self, unbound_letter: bool) {
        self.enter_guard = false;
        self.guard = unbound_letter;
        self.user_input(false);
    }
}

/// 맨 앞 요청이 어떤 것인가: "permission" | "plan" | "flow_gate" | "held" | "question"
pub fn kind(a: &Ask) -> &'static str {
    match a {
        Ask::Permission(_) if a.is_plan() => "plan",
        Ask::Permission(p) if flow_gate(p).is_some() => "flow_gate",
        Ask::Permission(p) if held_from(p).is_some() => "held",
        Ask::Permission(_) => "permission",
        Ask::Question(_) => "question",
    }
}

fn option_kind(k: PermissionOptionKind) -> &'static str {
    match k {
        PermissionOptionKind::AllowOnce => "allow_once",
        PermissionOptionKind::AllowAlways => "allow_always",
        PermissionOptionKind::RejectOnce => "reject_once",
        PermissionOptionKind::RejectAlways => "reject_always",
        _ => "other",
    }
}

/// `porchr.asks()`: 기다리는 요청 전부 (맨 앞이 먼저)
pub fn asks(st: &UiState) -> Value {
    let list: Vec<Value> = st.transcript.pending.iter().map(|a| one(st, a)).collect();
    Value::Array(list)
}

fn one(st: &UiState, a: &Ask) -> Value {
    let mut v = json!({ "request_id": a.request_id(), "kind": kind(a) });
    match a {
        Ask::Permission(p) => {
            v["title"] = json!(crate::view::permission_title(&p.tool_call, &st.cwd));
            v["deletes"] = json!(crate::view::permission_deletes(&p.tool_call, &st.cwd));
            v["detail"] = json!(crate::view::permission_detail(&p.tool_call));
            v["text"] = json!(permission_text(p));
            v["options"] = p.options.iter().map(|o| json!({ "option_id": o.option_id, "name": o.name, "kind": option_kind(o.kind) })).collect();
            if let Some(g) = flow_gate(p) {
                // 승인하면 넘어가는 것은 그때의 보고 파일 글이다: 요청 뒤에 파일을 고쳤으면 그 글 (엔진이 tick마다 다시 읽는다)
                let asked = permission_text(p).unwrap_or_default();
                let now = st.gate_file.as_ref().filter(|(fp, _)| fp == g.report_path).map(|(_, t)| t.clone());
                let changed = now.as_ref().is_some_and(|t| t.trim_end() != asked.trim_end());
                v["report_path"] = json!(g.report_path);
                // 보이는 자리 (홈 폴더는 ~)
                v["report_path_short"] = json!(crate::view::home_short(g.report_path));
                v["report"] = json!(if changed { now.unwrap_or_default() } else { asked });
                v["report_changed"] = json!(changed);
                v["edit_option_id"] = json!(crate::model::FLOW_GATE_EDIT);
            }
        }
        Ask::Question(q) => {
            v["message"] = json!(q.message);
            let fields: Vec<Value> = question_fields(q)
                .into_iter()
                .map(|(key, prop)| {
                    let kind = match prop {
                        ElicitationProperty::String(_) if !prop.options().is_empty() => "choice",
                        ElicitationProperty::String(_) => "string",
                        ElicitationProperty::Number(_) => "number",
                        ElicitationProperty::Array(_) => "multi",
                        ElicitationProperty::Unknown => "unknown",
                    };
                    let mut f = json!({
                        "key": key,
                        "kind": kind,
                        "title": prop.title(),
                        "description": prop.description(),
                        "hint": prop.meta().and_then(|m| m.pointer("/porchr/hint")).and_then(|h| h.as_str()),
                        "required": q.requested_schema.required.contains(key),
                        "allow_other": prop.allows_other(),
                        "options": prop.options().iter().map(|o| json!({ "value": o.value, "title": o.title, "description": o.description })).collect::<Vec<_>>(),
                    });
                    if let ElicitationProperty::Number(n) = prop {
                        f["minimum"] = json!(n.minimum);
                        f["maximum"] = json!(n.maximum);
                        f["default"] = json!(n.default);
                    }
                    f
                })
                .collect();
            v["fields"] = Value::Array(fields);
        }
    }
    v
}

/// 요청 목록이 바뀌었나를 가리는 지문 (보는 세션, 요청 id들, 흐름 문의 보고 파일 글)
pub fn fingerprint(st: &UiState) -> u64 {
    let ids: Vec<&str> = st.transcript.pending.iter().map(Ask::request_id).collect();
    crate::status_api::fingerprint(&json!({ "session": st.session_id, "ids": ids, "gate": st.gate_file }))
}

/// 플러그인의 답 (`porchr.ask.respond`의 둘째 인자)
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// 권한 요청·계획 승인·흐름 문·잡아 둔 글: 고른 답, 할 말(거절 이유)
    Permission { option_id: String, message: Option<String> },
    /// 질문: accept(답들)·decline
    Question { action: porchr_proto::ElicitationAction, content: std::collections::BTreeMap<String, porchr_proto::ElicitationValue> },
    /// 흐름 문 "보고를 고쳐서 승인": 보고 파일을 `$EDITOR`로 열고, 0으로 끝나면 그 답
    EditReport,
}

/// 답 → 코어에 갈 일. 맨 앞 요청이 아니거나 모양이 맞지 않으면 까닭
pub fn effect(st: &UiState, request_id: &str, answer: Answer) -> Result<crate::state::Effect, String> {
    use crate::state::Effect;
    let front = st.transcript.pending.first().filter(|a| a.request_id() == request_id).ok_or_else(|| t!("ask.not_shown").into_owned())?;
    match (front, answer) {
        (Ask::Permission(p), Answer::Permission { option_id, message }) => {
            if !p.options.iter().any(|o| o.option_id == option_id) {
                return Err(t!("ask.bad_option", option = option_id).into_owned());
            }
            Ok(Effect::RespondPermission { request_id: p.request_id.clone(), option_id, message: message.filter(|m| !m.trim().is_empty()) })
        }
        (Ask::Permission(p), Answer::EditReport) => {
            let g = flow_gate(p).ok_or_else(|| t!("ask.not_flow_gate").into_owned())?;
            let respond = Effect::RespondPermission { request_id: p.request_id.clone(), option_id: crate::model::FLOW_GATE_EDIT.into(), message: None };
            Ok(Effect::EditFile { path: g.report_path.to_string(), then: Some(Box::new(respond)) })
        }
        (Ask::Question(q), Answer::Question { action, content }) => Ok(Effect::RespondQuestion { request_id: q.request_id.clone(), action, content }),
        _ => Err(t!("ask.wrong_answer_kind").into_owned()),
    }
}

/// Lua 쪽 (`porchr.asks()`·`porchr.ask.*`). 답할 수 있나는 부를 때 바로 본다 (돌려준 값으로 플러그인이 답 창에 까닭을 보인다)
pub fn install(lua: &mlua::Lua, porchr: &mlua::Table, cmds: &std::rc::Rc<std::cell::RefCell<Vec<crate::plugin::Cmd>>>, gate: &std::rc::Rc<std::cell::RefCell<Gate>>) -> mlua::Result<()> {
    use mlua::{Table, Value as LuaValue};
    // 기다리는 요청 전부 (요청 목록·흐름 문의 보고 파일 글이 바뀌었을 때만 다시 만든다, plugin.rs push_state)
    porchr.set("asks", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_asks"))?)?;
    let ask = lua.create_table()?;
    {
        let c = cmds.clone();
        // 맨 앞 요청을 이름이 permission인 Lua 창이 맡는다. 그 창이 보이는 동안 엔진은 최소판을 띄우지 않는다.
        // 맡기는 부른 함수가 오류 없이 끝나야 된다 (그리다 오류가 난 창의 옛 글로 새 요청에 답하지 않게: plugin.rs on_ui)
        ask.set(
            "claim",
            lua.create_function(move |_, id: String| {
                c.borrow_mut().push(crate::plugin::Cmd::Claim(id));
                Ok(())
            })?,
        )?;
    }
    {
        let g = gate.clone();
        // 지금 답해도 되나: true | false, 까닭 (답 창에 보일 글)
        ask.set(
            "ready",
            lua.create_function(move |_, id: String| match g.borrow_mut().check(&id) {
                Ok(()) => Ok((true, None)),
                Err(m) => Ok((false, Some(m))),
            })?,
        )?;
    }
    let answer = |lua: &mlua::Lua, t: &Table| -> mlua::Result<Answer> {
        use porchr_proto::{ElicitationAction, ElicitationValue};
        if let Some(option_id) = t.get::<Option<String>>("option_id")? {
            return Ok(Answer::Permission { option_id, message: t.get::<Option<String>>("message")? });
        }
        let action = match t.get::<Option<String>>("action")?.as_deref() {
            Some("accept") => ElicitationAction::Accept,
            Some("decline") => ElicitationAction::Decline,
            Some(o) => return Err(mlua::Error::runtime(t!("panel.bad_value", key = "action", value = o))),
            None => return Err(mlua::Error::runtime(t!("ask.wrong_answer_kind"))),
        };
        let mut content = std::collections::BTreeMap::new();
        if let Some(c) = t.get::<Option<Table>>("content")? {
            for kv in c.pairs::<String, LuaValue>() {
                let (k, v) = kv?;
                let v = match v {
                    LuaValue::String(s) => ElicitationValue::String(s.to_string_lossy()),
                    LuaValue::Integer(n) => ElicitationValue::Number(n as f64),
                    LuaValue::Number(n) => ElicitationValue::Number(n),
                    LuaValue::Table(a) => ElicitationValue::StringArray(a.sequence_values::<String>().collect::<mlua::Result<_>>()?),
                    other => return Err(mlua::Error::runtime(t!("panel.bad_value", key = k, value = other.type_name()))),
                };
                content.insert(k, v);
            }
        }
        let _ = lua;
        Ok(Answer::Question { action, content })
    };
    {
        let (g, c) = (gate.clone(), cmds.clone());
        // 답: 권한 요청 `{ option_id, message? }`, 질문 `{ action = "accept"|"decline", content = { 칸 = 값 } }`. true | false, 까닭
        ask.set(
            "respond",
            lua.create_function(move |lua, (id, t): (String, Table)| {
                let a = answer(lua, &t)?;
                if let Err(m) = g.borrow_mut().check(&id) {
                    return Ok((false, Some(m)));
                }
                c.borrow_mut().push(crate::plugin::Cmd::Ask(id, a));
                Ok((true, None))
            })?,
        )?;
    }
    {
        let (g, c) = (gate.clone(), cmds.clone());
        // 흐름 문 "보고를 고쳐서 승인": 보고 파일을 $EDITOR로 열고 0으로 끝나면 그 답. true | false, 까닭
        ask.set(
            "edit_report",
            lua.create_function(move |_, id: String| {
                if let Err(m) = g.borrow_mut().check(&id) {
                    return Ok((false, Some(m)));
                }
                c.borrow_mut().push(crate::plugin::Cmd::Ask(id, Answer::EditReport));
                Ok((true, None))
            })?,
        )?;
    }
    porchr.set("ask", ask)?;
    Ok(())
}
