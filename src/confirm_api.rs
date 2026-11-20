//! 플러그인 API 3의 확인 창 (로드맵 UP-6a2, ADR-0039): 엔진 동작이 연 확인 창 읽기(`porchr.confirm.get()`·`on_ui("confirm")`),
//! 맡기(`porchr.confirm.claim`), 답(`porchr.confirm.answer`)과 엔진이 지키는 것.
//!
//! - 확인 창은 엔진 동작이 연다 (세션 지우기 `session.delete`, 보드 항목·칸 지우기, 흐름 넘기기, 이어받기·보내기 충돌): 예·둘째 갈래를
//!   고르면 할 일은 엔진이 갖고 있고, 화면 플러그인(porchr-code confirm)은 그리기와 키만 맡는다. 창은 이름이 `confirm`인 Lua 창 하나다
//! - **지금 확인 창을 맡아 다 보이는 confirm 창이 없으면**(플러그인이 없다·오류·맡지 않았다·옛 확인 창을 맡았다·숨음·크기 0·글이 다 들어가지
//!   않는다) 엔진이 최소판 확인 창(같은 글·키, 색 없이)을 띄우고 그 창은 그리지 않는다: 옛 글이 지금 확인 창처럼 보이지 않게
//! - 엔진이 지키는 것: ① 확인 창이 떠 있는 동안 키는 모두 확인 창으로 간다 (맡아 보이면 그 창의 키맵, 묶지 않은 키는 삼킨다. 아니면 최소판:
//!   옛 엔진 확인 창과 같다) ② 예·둘째 갈래는 지난 그림에 다 보인 그 확인 창에만 (최소판도: 그리기 전·화면이 낮아 다 보이지 않으면 받지 않는다)
//!   ③ 답은 사용자가 누른 키·마우스를 처리하는 동안에만 ④ 맡기는 그것을 부른 함수가 오류 없이 끝나야 된다 ⑤ 사용자 키로 열지 않은 확인 창
//!   (이어받기·보내기 충돌, 타이머가 부른 지우기)은 답 창처럼 보이기 시작한 뒤 0.3초 안의 예와, 그 안에(또는 보이기 전에) 친 키 뒤 첫 예를
//!   받지 않는다 (치던 글자가 그대로 답이 되지 않게). 아니오는 늘 된다
//! - 표는 UI API라 Lua식 snake_case다. 보이는 글(제목·설명 줄·안내 줄)은 엔진 글이다

use crate::overlay::ConfirmOutcome;
use crate::state::UiState;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// 확인 창을 맡았나·보였나 (플러그인 호스트와 UI 상태가 같이 본다)
#[derive(Debug)]
pub struct Gate {
    /// 마지막으로 붙인 확인 창 번호
    last: u64,
    /// 플러그인이 맡은 확인 창 (`porchr.confirm.claim`)
    pub claimed: Option<u64>,
    /// 지난 그림에서 맡은 창(이름이 confirm인 Lua 창)에 다 보인 확인 창
    pub visible: Option<u64>,
    /// 지난 그림에서 엔진 최소판이 다 보인 확인 창
    pub minimal: Option<u64>,
    /// 지금 확인 창과 그것을 사용자가 누른 키·마우스로 열었나
    opened: Option<(u64, bool)>,
    /// 지금 확인 창이 (맡은 창이나 최소판에) 다 보이기 시작한 때
    shown: Option<(u64, Instant)>,
    /// 사용자 키로 열지 않은 확인 창이 보이기 전·보인 뒤 잠깐 안에 키가 왔다: 그 뒤 첫 예를 한 번 받지 않는다
    early: Option<u64>,
    /// 보이기 시작한 뒤 예를 받지 않는 시간 (답 창과 같다, 시험은 0)
    pub settle: Duration,
}

impl Default for Gate {
    fn default() -> Self {
        Gate { last: 0, claimed: None, visible: None, minimal: None, opened: None, shown: None, early: None, settle: crate::ask::SETTLE }
    }
}

impl Gate {
    /// 플러그인을 다시 읽을 때 (로드맵 UP-7): 옛 Lua 상태가 맡은 것·보인 것만 잊는다. 번호·여는 법·보인 때·이른 키 막기는 남긴다 (떠 있는 확인 창의
    /// 0.3초·막기가 다시 읽는 사이에 풀리지 않게, 새 확인 창이 옛 번호를 받지 않게). 그동안은 엔진 최소판, 새 플러그인이 다시 맡는다
    pub fn forget_claims(&mut self) {
        self.claimed = None;
        self.visible = None;
        self.minimal = None;
    }

    /// 새 확인 창 번호 (세션을 바꿔도 이어 센다). `by_user`: 사용자가 누른 키·마우스로 열었나
    pub fn open(&mut self, by_user: bool) -> u64 {
        self.last += 1;
        self.opened = Some((self.last, by_user));
        self.early = None;
        self.last
    }

    /// 그림마다: 다 보인 확인 창 (맡은 창이나 최소판). 새로 보이기 시작하면 그때부터 잰다
    pub fn note_shown(&mut self, id: Option<u64>) {
        match (id, self.shown) {
            (Some(now), Some((was, _))) if now == was => {}
            (Some(now), _) => self.shown = Some((now, Instant::now())),
            (None, _) => self.shown = None,
        }
    }

    fn settled(&self, id: u64) -> bool {
        self.shown.is_some_and(|(s, at)| s == id && at.elapsed() >= self.settle)
    }

    /// 확인 창이 떠 있는 동안 키 하나가 왔다: 사용자 키로 열지 않은 확인 창이 아직 다 보이지 않았거나 보인 뒤 잠깐 안이면 `early`
    pub fn key_seen(&mut self, id: u64) {
        if self.opened == Some((id, false)) && !self.settled(id) {
            self.early = Some(id);
        }
    }

    /// 사용자 키로 열지 않은 확인 창에 답이 아닌 키(묶지 않은 글자 등)가 왔다: 치던 글이 이어진다. 잠깐을 다시 재고 그 뒤 첫 예도 막는다
    /// (계속 치는 동안 글 속의 y·f가 답이 되지 않게)
    pub fn typing(&mut self, id: u64) {
        if self.opened == Some((id, false)) {
            if let Some((s, _)) = self.shown.filter(|(s, _)| *s == id) {
                self.shown = Some((s, Instant::now()));
            }
            self.early = Some(id);
        }
    }

    /// 예·둘째 갈래를 받아도 되나 (보였나는 따로 본다). 사용자 키로 연 확인 창은 늘 된다
    pub fn may_yes(&mut self, id: u64) -> Result<(), String> {
        if self.opened != Some((id, false)) {
            return Ok(());
        }
        if !self.settled(id) {
            return Err(t!("ask.just_shown").into_owned());
        }
        if self.early.take() == Some(id) {
            return Err(t!("ask.just_shown").into_owned());
        }
        Ok(())
    }
}

/// 둘째 갈래의 첫 키 이름 (안내·키 묶기): main만 `m`, fork `f`
fn alt_key(c: &crate::overlay::Confirm) -> Option<&'static str> {
    c.alt.as_ref()?;
    Some(if c.alt_keys == Some(crate::overlay::ALT_FORK) { "f" } else { "m" })
}

/// 안내 줄 (엔진 글): 확인 창이 정한 것, 없으면 지우기 확인의 것
pub fn hint(c: &crate::overlay::Confirm) -> String {
    match (&c.hint, c.alt.is_some()) {
        (Some(h), _) => h.clone(),
        (None, true) => t!("view.confirm_hint_subs").into_owned(),
        (None, false) => t!("view.confirm_hint").into_owned(),
    }
}

/// `porchr.confirm.get()`: 지금 확인 창 (없으면 nil)
pub fn get(st: &UiState) -> Value {
    match &st.confirm {
        None => Value::Null,
        Some(c) => {
            let keys: Vec<String> = c.alt.as_ref().map(|_| c.alt_keys.unwrap_or(crate::overlay::ALT_MAIN_ONLY).iter().map(|k| k.to_string()).collect()).unwrap_or_default();
            json!({
                "id": c.id,
                "kind": c.kind,
                "title": c.title,
                "lines": c.lines,
                "hint": hint(c),
                // 둘째 갈래 (sub가 딸린 main만 지우기 m, 이어받기 충돌의 fork f): 있으면 그 키들 (한글 자모도)
                "alt": alt_key(c).map(|k| json!({ "key": k, "keys": keys })),
            })
        }
    }
}

/// 확인 창이 바뀌었나를 가리는 지문 (없으면 0)
pub fn fingerprint(st: &UiState) -> u64 {
    st.confirm.as_ref().map(|c| c.id).unwrap_or(0)
}

/// `porchr.confirm.answer`의 고른 것
fn outcome(s: &str) -> Option<ConfirmOutcome> {
    match s {
        "yes" => Some(ConfirmOutcome::Yes),
        "alt" => Some(ConfirmOutcome::Alt),
        "no" => Some(ConfirmOutcome::No),
        _ => None,
    }
}

/// Lua 쪽 (`porchr.confirm.*`). 답할 수 있나는 부를 때 바로 본다 (돌려준 값으로 플러그인이 까닭을 보인다)
pub fn install(
    lua: &mlua::Lua,
    porchr: &mlua::Table,
    cmds: &std::rc::Rc<std::cell::RefCell<Vec<crate::plugin::Cmd>>>,
    gate: &std::rc::Rc<std::cell::RefCell<Gate>>,
    ask_gate: &std::rc::Rc<std::cell::RefCell<crate::ask_api::Gate>>,
) -> mlua::Result<()> {
    use mlua::{Table, Value as LuaValue};
    let confirm = lua.create_table()?;
    // 지금 확인 창 (확인 창이 바뀌었을 때만 다시 만든다, plugin.rs push_state)
    confirm.set("get", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_confirm"))?)?;
    {
        let c = cmds.clone();
        // 지금 확인 창을 이름이 confirm인 Lua 창이 맡는다. 그 창이 다 보이는 동안 엔진은 최소판을 띄우지 않고 키를 그 창으로 보낸다.
        // 맡기는 부른 함수가 오류 없이 끝나야 된다 (plugin.rs on_ui)
        confirm.set(
            "claim",
            lua.create_function(move |_, id: u64| {
                c.borrow_mut().push(crate::plugin::Cmd::ConfirmClaim(id));
                Ok(())
            })?,
        )?;
    }
    {
        let (g, a, c) = (gate.clone(), ask_gate.clone(), cmds.clone());
        // 답: "yes" | "alt" | "no". true | false, 까닭
        confirm.set(
            "answer",
            lua.create_function(move |_, (id, choice): (u64, String)| {
                let Some(o) = outcome(&choice) else {
                    return Err(mlua::Error::runtime(t!("panel.bad_value", key = "choice", value = choice)));
                };
                if !a.borrow().by_user() {
                    return Ok((false, Some(t!("ask.not_user").into_owned())));
                }
                if o != ConfirmOutcome::No {
                    if g.borrow().visible != Some(id) {
                        return Ok((false, Some(t!("confirm.not_shown").into_owned())));
                    }
                    if let Err(m) = g.borrow_mut().may_yes(id) {
                        return Ok((false, Some(m)));
                    }
                }
                c.borrow_mut().push(crate::plugin::Cmd::ConfirmAnswer(id, o));
                Ok((true, None))
            })?,
        )?;
    }
    porchr.set("confirm", confirm)?;
    Ok(())
}
