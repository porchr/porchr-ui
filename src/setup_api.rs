//! 플러그인 API 3의 처음 실행 창 (로드맵 UP-6c2, ADR-0024·0039): 엔진이 연 처음 실행 창(새 세션의 권한 모드 고르기) 읽기
//! (`porchr.setup.get()`·`on_ui("setup")`), 맡기(`porchr.setup.claim`), 답(`porchr.setup.answer`)·닫기(`porchr.setup.close`)와 엔진이 지키는 것.
//!
//! - 창은 엔진이 연다: 켤 때 코어 `setup.get`이 "창이 필요하다"(설정 파일 값도 답도 없다)고 하면 저절로, 동작 `setup.permission`으로 다시.
//!   답은 코어가 state 폴더에 둔다 (`setup.set`, `porchr setup`과 같은 답). 화면 플러그인(porchr-code pickers)은 그리기와 키만 맡는다.
//!   창은 이름이 `setup`인 Lua 창 하나다
//! - **지금 처음 실행 창을 맡아 다 보이는 setup 창이 없으면**(플러그인이 없다·오류·맡지 않았다·옛 창을 맡았다·숨음·크기 0·글이 다 들어가지
//!   않는다) 엔진이 최소판(같은 글·키, 색 없이)을 띄우고 그 창은 그리지 않는다. 화면 플러그인이 없어도 권한 모드를 고를 수 있다
//! - 엔진이 지키는 것: ① 창이 떠 있는 동안 키는 모두 처음 실행 창으로 간다 (맡아 보이면 그 창의 키맵, 묶지 않은 키는 삼킨다. 아니면 최소판)
//!   ② 답(`answer`)은 지난 그림에 다 보인 그 창에만 (최소판도: 화면이 낮아 셋과 경고가 다 보이지 않으면 Esc만) ③ 답은 사용자가 누른 키를
//!   처리하는 동안에만 ④ 맡기는 그것을 부른 함수가 오류 없이 끝나야 된다 ⑤ 치던 글이 답이 되지 않게: 창이 받지 않은 키(글자 등)·보이기 전에
//!   온 키 뒤의 첫 답은 받지 않는다 (↑↓·Ctrl+N/P처럼 글자가 아닌 고르기 키를 누르면 풀린다. 숫자는 고르기만 하고 풀지 않는다: "… 3⏎"를 치던
//!   중이면 3이 bypass를 고른 뒤 Enter가 답이 되지 않게) ⑥ 사용자 키로도 켤 때도 아닌 때(플러그인·타이머가 연 창) 연 창은 보인 뒤 0.3초 안의 답과
//!   그 안에 친 키 뒤 첫 답도 받지 않는다 (답 창·확인 창과 같다). 닫기(Esc)는 늘 된다: 아무것도 기억하지 않는다
//! - 창이 떠 있는 동안 마우스는 받지 않는다
//! - 표는 UI API라 Lua식 snake_case다. 보이는 글(코어가 준 Claude Code 경고 원문·설명)은 그대로

use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// 키 하나의 갈래 (가드가 본다)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum KeyKind {
    /// 창이 받지 않은 키 (치던 글자 등)
    Unbound,
    /// 창이 받은 글자 키 (숫자로 고르기 등)와 Enter: 가드를 바꾸지 않는다
    BoundChar,
    /// 창이 받은 글자가 아닌 키 (↑↓·Ctrl+N/P): 고르기다, 가드를 푼다
    BoundOther,
}

/// 처음 실행 창을 맡았나·보였나와 치던 글 막기 (플러그인 호스트와 UI 상태가 같이 본다)
#[derive(Debug)]
pub struct Gate {
    /// 마지막으로 붙인 창 번호
    last: u64,
    /// 플러그인이 맡은 창 (`porchr.setup.claim`)
    pub claimed: Option<u64>,
    /// 지난 그림에서 맡은 창(이름이 setup인 Lua 창)에 다 보인 창
    pub visible: Option<u64>,
    /// 지난 그림에서 엔진 최소판에 셋과 경고가 다 보인 창
    pub minimal: Option<u64>,
    /// 지금 창과 보인 뒤 잠깐 답을 받지 않나 (사용자 키로도 켤 때도 아닌 때 열었다)
    opened: Option<(u64, bool)>,
    /// 지금 창이 (맡은 창이나 최소판에) 다 보이기 시작한 때와 어디에 보였나 (true = 엔진 최소판)
    shown: Option<(u64, Instant, bool)>,
    /// 다음 답 하나를 받지 않는다 (창이 받지 않은 키·보이기 전·잠깐 안에 온 키 뒤, 보이는 곳이 바뀐 뒤)
    pub guard: bool,
    /// 그 막기가 보이는 곳이 바뀌어서다 (까닭 글)
    switched: bool,
    /// 마지막으로 다 보인 창과 어디에 보였나 (true = 엔진 최소판). 다 보인 창이 없는 그림에도 지우지 않는다: 숨었다가 다른 곳에 다시 보여도 바뀜을 안다
    last_place: Option<(u64, bool)>,
    /// 보이기 시작한 뒤 답을 받지 않는 시간 (답 창과 같다, 시험은 0)
    pub settle: Duration,
}

impl Default for Gate {
    fn default() -> Self {
        Gate { last: 0, claimed: None, visible: None, minimal: None, opened: None, shown: None, guard: false, switched: false, last_place: None, settle: crate::ask::SETTLE }
    }
}

impl Gate {
    /// 플러그인을 다시 읽을 때 (로드맵 UP-7): 옛 Lua 상태가 맡은 것·보인 것만 잊는다. 번호·여는 법·보인 때·막기·마지막으로 보인 곳은 남긴다
    /// (떠 있는 처음 실행 창의 0.3초·치던 글 막기가 풀리지 않게, 새 창이 옛 번호를 받지 않게. 보인 곳이 바뀌면 다시 막는다)
    pub fn forget_claims(&mut self) {
        self.claimed = None;
        self.visible = None;
        self.minimal = None;
    }

    /// 새 창 번호 (세션을 바꿔도 이어 센다). `settle`: 보인 뒤 잠깐 답을 받지 않는다 (사용자 키로도 켤 때도 아닌 때 열었다)
    pub fn open(&mut self, settle: bool) -> u64 {
        self.last += 1;
        self.opened = Some((self.last, settle));
        self.guard = false;
        self.switched = false;
        self.last
    }

    /// 그림마다: 다 보인 창과 어디에 보였나 (맡은 창이나 최소판). 새로 보이기 시작하면 그때부터 잰다. **같은 창이 맡은 창 ↔ 최소판으로 바뀌어
    /// 보이면** 다시 재고 그 뒤 첫 답을 막는다 (둘은 고른 줄을 따로 갖는다: 고른 줄이 눈앞에서 바뀐 바로 뒤의 Enter가 답이 되지 않게).
    /// 최소판으로 바뀌었으면 true (부르는 쪽이 최소판의 고른 줄을 비운다)
    pub fn note_shown(&mut self, id: Option<u64>, minimal: bool) -> bool {
        let Some(now) = id else {
            // 다 보인 창이 없는 그림: 보인 때는 지우고(다시 보이면 새로 잰다) 마지막으로 보인 곳은 남긴다
            self.shown = None;
            return false;
        };
        let switched = matches!(self.last_place, Some((was, m)) if was == now && m != minimal);
        self.last_place = Some((now, minimal));
        if switched {
            self.shown = Some((now, Instant::now(), minimal));
            self.guard = true;
            self.switched = true;
            return minimal;
        }
        if !matches!(self.shown, Some((was, _, _)) if was == now) {
            self.shown = Some((now, Instant::now(), minimal));
        }
        false
    }

    /// 그 창이 아직 다 보이지 않았거나 보인 뒤 잠깐 안인가: 그동안 온 키(Esc 밖)는 창에 넘기지 않는다 (보지 못한 고르기가 고른 줄을 옮기지 않게)
    pub fn settling(&self, id: u64) -> bool {
        !self.shown_now(id) || !self.settled(id)
    }

    fn shown_now(&self, id: u64) -> bool {
        self.visible == Some(id) || self.minimal == Some(id)
    }

    fn settled(&self, id: u64) -> bool {
        match self.opened {
            Some((o, true)) if o == id => self.shown.is_some_and(|(s, at, _)| s == id && at.elapsed() >= self.settle),
            _ => true,
        }
    }

    /// 창이 떠 있는 동안 키 하나를 처리한 뒤 (답 키는 [`Self::may_answer`]가 따로 본다)
    pub fn key(&mut self, id: u64, kind: KeyKind) {
        if !self.shown_now(id) || !self.settled(id) {
            self.guard = true;
            self.switched = false;
            return;
        }
        match kind {
            KeyKind::Unbound => {
                self.guard = true;
                self.switched = false;
            }
            KeyKind::BoundChar => {}
            KeyKind::BoundOther => {
                self.guard = false;
                self.switched = false;
            }
        }
    }

    /// 답을 받아도 되나 (사용자 키인가는 부르는 쪽이 본다). `minimal`: 엔진 최소판의 Enter (아니면 화면 플러그인의 `porchr.setup.answer`:
    /// 그 플러그인 창이 다 보였을 때만, 최소판이 보인 창에는 받지 않는다). 안 되면 까닭 (막았으면 다음 답은 받는다)
    pub fn may_answer(&mut self, id: u64, minimal: bool) -> Result<(), String> {
        let shown = if minimal { self.minimal == Some(id) } else { self.visible == Some(id) };
        if !shown {
            return Err(t!("setup.not_shown").into_owned());
        }
        if !self.settled(id) {
            self.guard = false;
            self.switched = false;
            return Err(t!("ask.just_shown").into_owned());
        }
        if std::mem::take(&mut self.guard) {
            let why = if std::mem::take(&mut self.switched) { t!("setup.redrawn") } else { t!("setup.typed_before") };
            return Err(why.into_owned());
        }
        Ok(())
    }
}

/// `porchr.setup.get()`: 지금 처음 실행 창 (없으면 nil). `kind`: "permission"(권한 모드 쪽) | "keymap"(조작 고르기 쪽, 로드맵 UP-7).
/// `esc`: Esc가 하는 일 "later" | "skip" | "keep" ([`crate::setup::EscDoes`], 창의 안내 글)
pub fn get(w: &crate::setup::SetupWin) -> Value {
    if let Some(k) = w.keymap.as_ref().filter(|_| w.open) {
        use crate::discover::KeymapFrom;
        let choices: Vec<Value> = k
            .choices
            .iter()
            .map(|c| {
                json!({
                    "choice": c.name,
                    "style": c.style,
                    "description": c.description,
                    "current": k.answer.as_deref() == Some(c.name.as_str()),
                    "loaded": k.loaded.as_deref() == Some(c.name.as_str()),
                })
            })
            .collect();
        let forced = match k.forced {
            Some(KeymapFrom::Cli) => json!("cli"),
            Some(KeymapFrom::Config) => json!("config"),
            _ => Value::Null,
        };
        return json!({ "id": w.id, "kind": "keymap", "auto": w.auto, "esc": w.esc_does().name(), "answer": k.answer, "loaded": k.loaded, "forced": forced, "choices": choices });
    }
    let Some(info) = w.info.as_ref().filter(|_| w.open) else { return Value::Null };
    let choices: Vec<Value> = info
        .choices
        .iter()
        .map(|c| {
            json!({
                "choice": c.choice,
                "mode": c.mode,
                "description": c.description,
                "current": info.answer.as_deref() == Some(c.choice.as_str()),
                "warning": c.agent_warning.as_ref().map(|wn| json!({ "title": wn.title, "lines": wn.lines, "url": wn.url, "source": wn.source })),
            })
        })
        .collect();
    json!({
        "id": w.id,
        "kind": "permission",
        "agent": info.agent,
        "auto": w.auto,
        "esc": w.esc_does().name(),
        "answer": info.answer,
        "config_value": info.config_value,
        "errors": info.errors,
        "choices": choices,
    })
}

/// 창이 바뀌었나를 가리는 지문 (닫혔으면 0): 창 번호와 고친 차례
pub fn fingerprint(w: &crate::setup::SetupWin) -> (u64, u64) {
    if w.open {
        (w.id, w.rev)
    } else {
        (0, 0)
    }
}

/// Lua 쪽 (`porchr.setup.*`). 답할 수 있나는 부를 때 바로 본다 (돌려준 값으로 플러그인이 까닭을 보인다)
pub fn install(
    lua: &mlua::Lua,
    porchr: &mlua::Table,
    cmds: &std::rc::Rc<std::cell::RefCell<Vec<crate::plugin::Cmd>>>,
    gate: &std::rc::Rc<std::cell::RefCell<Gate>>,
    ask_gate: &std::rc::Rc<std::cell::RefCell<crate::ask_api::Gate>>,
) -> mlua::Result<()> {
    use mlua::{Table, Value as LuaValue};
    let setup = lua.create_table()?;
    // 지금 창 (창이 바뀌었을 때만 다시 만든다, plugin.rs push_state)
    setup.set("get", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_setup"))?)?;
    {
        let c = cmds.clone();
        // 지금 창을 이름이 setup인 Lua 창이 맡는다. 그 창이 다 보이는 동안 엔진은 최소판을 띄우지 않고 키를 그 창으로 보낸다.
        // 맡기는 부른 함수가 오류 없이 끝나야 된다 (plugin.rs on_ui)
        setup.set(
            "claim",
            lua.create_function(move |_, id: u64| {
                c.borrow_mut().push(crate::plugin::Cmd::SetupClaim(id));
                Ok(())
            })?,
        )?;
    }
    {
        let (g, a, c) = (gate.clone(), ask_gate.clone(), cmds.clone());
        // 답: 고른 것(manual|auto|bypass …, 창이 보인 choices의 choice). true | false, 까닭
        setup.set(
            "answer",
            lua.create_function(move |_, (id, choice): (u64, String)| {
                if !a.borrow().by_user() {
                    return Ok((false, Some(t!("ask.not_user").into_owned())));
                }
                if let Err(m) = g.borrow_mut().may_answer(id, false) {
                    return Ok((false, Some(m)));
                }
                c.borrow_mut().push(crate::plugin::Cmd::SetupAnswer(id, choice));
                Ok((true, None))
            })?,
        )?;
    }
    {
        let c = cmds.clone();
        // 닫기 (Esc): 아무것도 기억하지 않는다 (그 뒤는 `get().esc`대로: 답도 설정 파일 값도 없으면 다음에 켤 때 다시 묻는다). 늘 된다
        setup.set(
            "close",
            lua.create_function(move |_, id: u64| {
                c.borrow_mut().push(crate::plugin::Cmd::SetupClose(id));
                Ok(())
            })?,
        )?;
    }
    porchr.set("setup", setup)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(g: &mut Gate, id: u64) {
        g.visible = Some(id);
        g.note_shown(Some(id), false);
    }

    /// 보이기 전이면 받지 않는다, 받지 않은 키 뒤 첫 답도 (↑↓ 고르기로 풀린다, 숫자는 풀지 않는다)
    #[test]
    fn guard_blocks_answers_after_typing_until_a_choosing_key() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut g = Gate::default();
        let id = g.open(false);
        assert!(g.may_answer(id, false).unwrap_err().contains("다 보이지 않아"), "보이기 전");
        shown(&mut g, id);
        assert_eq!(g.may_answer(id, false), Ok(()), "켤 때·사용자 키로 연 창은 잠깐을 재지 않는다");
        g.key(id, KeyKind::Unbound);
        g.key(id, KeyKind::BoundChar);
        assert!(g.may_answer(id, false).unwrap_err().contains("치던"), "글자 뒤 숫자 뒤 Enter (… 3⏎)");
        assert_eq!(g.may_answer(id, false), Ok(()), "막은 뒤 다음 답은 받는다");
        g.key(id, KeyKind::Unbound);
        g.key(id, KeyKind::BoundOther);
        assert_eq!(g.may_answer(id, false), Ok(()), "↑↓로 고르면 풀린다");
        g.key(id, KeyKind::BoundChar);
        assert_eq!(g.may_answer(id, false), Ok(()), "숫자만이면 답이다");
    }

    /// 보이기 전에 온 키는 가드를 건다 (치던 글)
    #[test]
    fn keys_before_it_is_shown_arm_the_guard() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut g = Gate::default();
        let id = g.open(false);
        g.key(id, KeyKind::BoundOther);
        shown(&mut g, id);
        assert!(g.may_answer(id, false).is_err());
        assert_eq!(g.may_answer(id, false), Ok(()));
    }

    /// 플러그인·타이머가 연 창: 보인 뒤 잠깐은 답을 받지 않고, 그 안에 친 키 뒤 첫 답도
    #[test]
    fn a_window_not_opened_by_a_key_settles_first() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut g = Gate { settle: Duration::from_millis(40), ..Default::default() };
        let id = g.open(true);
        shown(&mut g, id);
        assert!(g.may_answer(id, false).unwrap_err().contains("방금 뜬"));
        g.key(id, KeyKind::BoundChar);
        std::thread::sleep(Duration::from_millis(60));
        assert!(g.may_answer(id, false).is_err(), "잠깐 안에 친 키 뒤 첫 답");
        assert_eq!(g.may_answer(id, false), Ok(()));
        // 다른 창이면 지난 창의 보임은 그 창 것이 아니다
        let next = g.open(true);
        assert!(g.may_answer(next, false).is_err());
    }

    /// 보이는 곳이 바뀌는 사이에 다 보인 창이 없는 그림이 끼어도 바뀜을 안다. 막기를 푼 뒤의 다른 막기 까닭은 치던 글
    #[test]
    fn a_switch_through_an_unshown_frame_still_blocks_and_reasons_do_not_go_stale() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let mut g = Gate::default();
        let id = g.open(false);
        g.visible = Some(id);
        g.note_shown(Some(id), false);
        g.visible = None;
        g.note_shown(None, false);
        g.minimal = Some(id);
        assert!(g.note_shown(Some(id), true), "최소판으로 바뀌었다 (고른 줄을 비운다)");
        assert!(g.may_answer(id, true).unwrap_err().contains("다시 그려져"));
        // 다시 바뀌고 ↑↓로 푼 뒤 치던 글: 까닭은 치던 글
        g.minimal = None;
        g.visible = Some(id);
        g.note_shown(Some(id), false);
        g.key(id, KeyKind::BoundOther);
        g.key(id, KeyKind::Unbound);
        assert!(g.may_answer(id, false).unwrap_err().contains("치던"));
    }
}
