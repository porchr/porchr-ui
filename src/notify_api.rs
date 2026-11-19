//! 플러그인 API 3의 알림 창 (로드맵 UP-6a2, ADR-0039): 알림 읽기(`porchr.notify.history()`·`on_ui("notify")`), 맡기(`porchr.notify.claim`).
//!
//! - 알림(`porchr.notify(msg, level)`과 엔진의 알림)은 엔진이 갖는다: 지난 알림 200개, 수준, 알림 창에 떠 있는 시간. 알림 창을 그리는 것은
//!   화면 플러그인(porchr-code notify)이다: 새 알림을 `on_ui("notify")`로 받아 맡고(`porchr.notify.claim`) 그 시간 동안 보인다
//! - **떠 있을 알림을 맡은 플러그인이 없으면**(플러그인이 없다·끄거나 고장 났다·알림을 받는 함수가 오류다) 엔진이 그 알림을 창 없이 맨 아래 줄
//!   끝에 보인다 (최소판이면 상태 줄 끝): 알림이 안 보인 채 사라지지 않게. 맡기는 그것을 부른 함수가 오류 없이 끝나야 된다
//! - 알림을 받는 함수가 오류로 끝나면 그 오류 알림은 그 함수에 다시 보내지 않는다 (오류가 오류를 낳으며 돌지 않게: 엔진이 맨 아래 줄에 보인다)
//! - 표는 UI API라 Lua식 snake_case다

use crate::state::{Level, Notice, UiState};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Instant;

/// 알림을 맡았나·보냈나 (플러그인 호스트와 UI 상태가 같이 본다)
#[derive(Debug, Default)]
pub struct Gate {
    /// 플러그인이 맡은 알림 (`porchr.notify.claim`)
    pub claimed: BTreeSet<u64>,
    /// `on_ui("notify")`로 보낸 마지막 알림 번호
    pub delivered: u64,
}

impl Gate {
    /// 지난 알림에서 빠진 것은 잊는다
    pub fn prune(&mut self, first: u64) {
        self.claimed = self.claimed.split_off(&first);
    }
}

/// 알림 시각을 잴 기준 (porchr-ui를 띄운 때쯤)
fn epoch() -> Instant {
    static E: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *E.get_or_init(Instant::now)
}

/// 기준에서 몇 ms 뒤인가
pub fn at_ms(at: Instant) -> u64 {
    at.saturating_duration_since(epoch()).as_millis() as u64
}

/// 지금 (기준에서 ms)
pub fn now_ms() -> u64 {
    at_ms(Instant::now())
}

/// 수준 이름 (`porchr.notify(msg, level)`의 이름)
pub fn level_name(l: Level) -> &'static str {
    match l {
        Level::Debug => "debug",
        Level::Info => "info",
        Level::Warn => "warn",
        Level::Error => "error",
    }
}

/// 알림 하나: 번호·수준·글·알림 창에 떠 있는 시간(기록은 0: 뜨지 않는다)·생긴 때
pub fn entry(n: &Notice) -> Value {
    let ttl = if n.level > Level::Debug { n.level.ttl().as_millis() as u64 } else { 0 };
    json!({ "id": n.id, "level": level_name(n.level), "msg": n.msg, "ttl_ms": ttl, "at_ms": at_ms(n.at) })
}

/// 지난 알림 전부 (오래된 것부터, `at_ms`는 그릴 때 나이로 바꾼다)
pub fn history(st: &UiState) -> Value {
    Value::Array(st.history.iter().map(entry).collect())
}

/// 지난 알림이 바뀌었나를 가리는 지문 (마지막 번호, 개수)
pub fn fingerprint(st: &UiState) -> (u64, usize) {
    (st.history.last().map(|n| n.id).unwrap_or(0), st.history.len())
}

/// 알림 표에 나이(`age_ms`)를 붙인다 (`at_ms`는 뺀다): 부를 때의 나이
fn with_age(lua: &mlua::Lua, src: &mlua::Table, now: u64) -> mlua::Result<mlua::Table> {
    let t = lua.create_table()?;
    for k in ["id", "level", "msg", "ttl_ms"] {
        t.set(k, src.get::<mlua::Value>(k)?)?;
    }
    let at: u64 = src.get("at_ms")?;
    t.set("age_ms", now.saturating_sub(at))?;
    Ok(t)
}

/// Lua 쪽 `porchr.notify`: 부르면 알림(`porchr.notify(msg, level)`, 전과 같다), `porchr.notify.history()`·`porchr.notify.claim(id)`
pub fn install(lua: &mlua::Lua, porchr: &mlua::Table, cmds: &std::rc::Rc<std::cell::RefCell<Vec<crate::plugin::Cmd>>>) -> mlua::Result<()> {
    use mlua::{Table, Value as LuaValue};
    let notify = lua.create_table()?;
    {
        // 지난 알림 전부 (오래된 것부터): { id, level, msg, ttl_ms, age_ms }. 지난 알림이 바뀌었을 때만 다시 만든 표에서 (plugin.rs push_state)
        notify.set(
            "history",
            lua.create_function(|lua, ()| {
                let src: Option<Table> = lua.globals().get::<Table>("porchr")?.get("_notify")?;
                let out = lua.create_table()?;
                let now = now_ms();
                if let Some(src) = src {
                    for v in src.sequence_values::<Table>() {
                        out.push(with_age(lua, &v?, now)?)?;
                    }
                }
                Ok(out)
            })?,
        )?;
    }
    {
        let c = cmds.clone();
        // 이 알림은 이 플러그인이 보인다 (엔진은 맨 아래 줄에 보이지 않는다). 부른 함수가 오류 없이 끝나야 된다 (plugin.rs)
        notify.set(
            "claim",
            lua.create_function(move |_, id: u64| {
                c.borrow_mut().push(crate::plugin::Cmd::NotifyClaim(id));
                Ok(())
            })?,
        )?;
    }
    let meta = lua.create_table()?;
    {
        let c = cmds.clone();
        meta.set(
            "__call",
            lua.create_function(move |_, (_, msg, level): (LuaValue, String, Option<String>)| {
                let level = match level.as_deref() {
                    None => Level::Info,
                    Some(l) => Level::parse(l).ok_or_else(|| mlua::Error::runtime(t!("plugin.notify_bad_level", level = l)))?,
                };
                c.borrow_mut().push(crate::plugin::Cmd::Notify(level, msg));
                Ok(())
            })?,
        )?;
    }
    notify.set_metatable(Some(meta));
    porchr.set("notify", notify)?;
    Ok(())
}

/// `on_ui("notify")`의 새 알림 (보낸 것 뒤로, 오래된 것부터): { id, level, msg, ttl_ms, age_ms }
pub fn new_since(st: &UiState, from: u64) -> Value {
    let now = now_ms();
    Value::Array(
        st.history
            .iter()
            .filter(|n| n.id > from)
            .map(|n| {
                let mut v = entry(n);
                let at = v["at_ms"].as_u64().unwrap_or(0);
                v.as_object_mut().map(|o| o.remove("at_ms"));
                v["age_ms"] = json!(now.saturating_sub(at));
                v
            })
            .collect(),
    )
}
