//! 대화 창 꾸미기 고리 (플러그인 API 3): `porchr.transcript.decorate(kind, fn)`.
//!
//! 대화 글(에이전트 글·Markdown·도구 결과)은 엔진이 그리고, 그 둘레의 꾸밈 넷은 플러그인이 바꾼다: 블록 머리표(`block_marker`),
//! 접힌 줄 글(`fold_summary`), 도구 요약 줄(`tool_summary`), 턴 끝 줄(`turn_end`), 그리고 대화 자리의 welcome 글(`welcome`, 세션이 없는 탭)과
//! 시작 화면(`start` 메뉴까지 모든 줄, `start_title` 제목 줄: porchr-ui를 세션 없이 켰을 때, porchr#79. 테마 플러그인이 제목만 바꿀 수 있게 둘로).
//! 원문 보기(`Y`)는 엔진에 남는다 (바꾸는 것은 표현뿐, 원문은 늘 볼 수 있다).
//!
//! - 엔진은 블록의 사실과 엔진 기본 모양(`default`)을 담은 표(ctx)를 만든다. ctx는 화면 폭과 상관없다 (감기·자르기는 엔진)
//! - **같은 ctx면 같은 결과로 본다**: 처음 그 ctx를 그릴 때만 Lua를 부르고 결과를 담아 둔다 (프레임마다 부르지 않는다: 블록이
//!   바뀌어 ctx가 달라질 때만 다시). 64 프레임 동안 쓰지 않은 것은 버린다 (블록이 아무리 많아도 한 프레임에 쓰는 것은 남는다).
//!   고리를 놓거나 빼면 담아 둔 것을 비운다 (그래서 같은 함수를 다시 놓으면 다시 부른다)
//! - 함수가 nil이면 엔진 기본 모양. 오류면 알리고 그 고리를 빼서 앞에 놓은 고리(없으면 엔진 기본)로 돈다
//! - 꾸미기 함수는 글만 돌려준다 (그리는 중에 부른다): 그 안에서 `porchr.transcript.decorate`는 오류, 쌓은 동작·알림은 버린다(한 번 알린다)
//! - 같은 종류를 둘이 놓으면 뒤가 이긴다. 같은 플러그인이 다시 놓으면 바꾼다. 읽다가 고장 난 플러그인이 놓거나 뺀 것은 되돌린다

use crate::panel::Chunk;
use mlua::{Function, Lua, LuaSerdeExt, RegistryKey, SerializeOptions, Value as LuaValue, WeakLua};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// 꾸미기 종류
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// 블록 머리 줄 맨 앞 장식 (사용자 글 `❯ `, 도구 상태 `✓ `, 생각 `▸ ` …): 조각 한 줄
    BlockMarker,
    /// 접힌 블록 줄의 글 (생각 `생각 (120자)`, 에이전트 출력 `이름표  첫 줄`, 앞 대화, 접힌 작업 과정 줄): 조각 한 줄
    FoldSummary,
    /// 접힌 도구 블록의 머리 아래 줄들 (결과 첫 줄 `→ …`, 그림, 서브에이전트 요약, diff 요약): 줄 목록
    ToolSummary,
    /// 턴 끝 줄: 조각 한 줄 (넘치면 엔진이 감는다)
    TurnEnd,
    /// welcome window의 글 (세션이 없는 탭의 짧은 사용 안내, porchr#46): 줄 목록. 엔진이 가운데에 놓는다
    Welcome,
    /// 시작 화면의 모든 줄 (제목과 메뉴, porchr#79): 줄 목록. 엔진이 가운데에 놓는다. ctx에 제목 줄(`title`: `start_title` 고리의 것)과 메뉴 항목
    Start,
    /// 시작 화면의 제목 줄 (기본 `porchr` 한 줄): 줄 목록. 테마 플러그인이 제목만 바꾼다 (`start` 고리가 ctx.title로 받는다)
    StartTitle,
}

pub const KINDS: [(&str, Kind); 7] = [
    ("block_marker", Kind::BlockMarker),
    ("fold_summary", Kind::FoldSummary),
    ("tool_summary", Kind::ToolSummary),
    ("turn_end", Kind::TurnEnd),
    ("welcome", Kind::Welcome),
    ("start", Kind::Start),
    ("start_title", Kind::StartTitle),
];

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        KINDS.iter().find(|(n, _)| *n == s).map(|(_, k)| *k)
    }

    pub fn name(self) -> &'static str {
        KINDS.iter().find(|(_, k)| *k == self).map(|(n, _)| *n).unwrap_or("?")
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// 고리가 돌려준 것
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// nil·고리 없음·오류: 엔진 기본 모양
    Default,
    /// 조각 한 줄 (머리표·접힌 줄·턴 끝 줄)
    Line(Vec<Chunk>),
    /// 줄 목록 (도구 요약 줄): (조각들, 한 줄로 자르나: 줄 표의 `cut = true`)
    Lines(Vec<(Vec<Chunk>, bool)>),
}

struct Hook {
    /// 놓은 플러그인 (읽는 차례 번호). 읽은 뒤(이벤트 함수 안 등)에 놓았으면 None
    owner: Option<usize>,
    func: Rc<RegistryKey>,
}

/// 담아 둔 결과를 몇 프레임 동안 쓰지 않으면 버리나 (그만큼마다 한 번 훑는다)
const KEEP_FRAMES: u64 = 64;

/// 꾸미기 함수가 부르는 동안 쌓인 일(동작·알림)을 버리는 길: 쌓인 일의 수를 읽고, 그 수로 되돌린다 (플러그인 호스트가 준다)
pub struct Fence {
    pub len: Box<dyn Fn() -> usize>,
    pub truncate: Box<dyn Fn(usize)>,
}

/// 꾸미기 고리 저장소. 플러그인 호스트와 `UiState`가 같은 것을 가리킨다 (Lua가 놓고 엔진이 그릴 때 읽는다)
#[derive(Default)]
pub struct Decor {
    /// Lua (약하게 쥔다: Lua 안의 `decorate` 함수가 이것을 쥐어서 서로 쥐면 Lua가 풀리지 않는다)
    lua: RefCell<Option<WeakLua>>,
    /// 종류마다 놓은 고리 (뒤가 이긴다)
    hooks: RefCell<[Vec<Hook>; 7]>,
    /// 읽는 동안 `decorate(kind, nil)`로 뺀 고리: (뺀 플러그인, 종류, 뺀 고리들). 그 플러그인이 고장 나면 되살린다
    removed: RefCell<Vec<(usize, Kind, Vec<Hook>)>>,
    /// (종류, ctx JSON) → (결과, 마지막으로 쓴 프레임)
    cache: RefCell<HashMap<(Kind, String), (Out, u64)>>,
    frame: Cell<u64>,
    /// 꾸미기 함수를 부르는 중
    decorating: Cell<bool>,
    /// 고리가 바뀐 판 (놓기·빼기·고장 난 고리 빼기). 대화 창이 그린 줄을 다시 쓸지 본다 (view.rs `transcript_rows`)
    gen: Cell<u64>,
    fence: RefCell<Option<Fence>>,
    /// 꾸미기 함수 안에서 쌓은 일을 버렸다고 알렸나 (한 번만)
    fence_told: Cell<bool>,
    /// 알릴 것 (그린 뒤 엔진이 가져가 알린다): (주의인가, 글)
    notes: RefCell<Vec<(bool, String)>>,
    /// Lua를 부른 수 (시험: 같은 ctx는 다시 부르지 않는다)
    pub calls: Cell<u64>,
}

impl std::fmt::Debug for Decor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let hooks = self.hooks.borrow();
        f.debug_struct("Decor").field("hooks", &KINDS.map(|(n, k)| (n, hooks[k.index()].len()))).field("cached", &self.cache.borrow().len()).finish()
    }
}

impl Decor {
    /// 플러그인 호스트가 읽기 전에 Lua와 쌓인 일을 버리는 길을 준다
    pub fn attach(&self, lua: &Lua, fence: Fence) {
        *self.lua.borrow_mut() = Some(lua.weak());
        *self.fence.borrow_mut() = Some(fence);
    }

    /// `porchr.transcript.decorate(kind, fn)`. 같은 플러그인(읽은 뒤면 읽은 뒤에 놓은 것끼리)이 다시 놓으면 바꾼다.
    /// fn이 None이면 그 종류의 고리를 모두 뺀다 (엔진 기본으로). 꾸미기 함수 안에서는 오류
    pub fn set(&self, kind: Kind, func: Option<RegistryKey>, owner: Option<usize>) -> Result<(), String> {
        if self.decorating.get() {
            return Err(t!("plugin.decorate_nested").into_owned());
        }
        let mut hooks = self.hooks.borrow_mut();
        let v = &mut hooks[kind.index()];
        match func {
            Some(f) => {
                v.retain(|h| h.owner != owner);
                v.push(Hook { owner, func: Rc::new(f) });
            }
            None => {
                let taken = std::mem::take(v);
                if let Some(o) = owner {
                    self.removed.borrow_mut().push((o, kind, taken));
                }
            }
        }
        drop(hooks);
        self.cache.borrow_mut().clear();
        self.gen.set(crate::tracked::fresh());
        Ok(())
    }

    /// 읽다가 고장 난 플러그인이 뺀 고리는 되살리고, 그 플러그인이 놓은 고리는 뺀다 (되살린 것 가운데 그 플러그인 것도: 놓았다가 뺀 것)
    pub fn drop_owner(&self, owner: usize) {
        let mut hooks = self.hooks.borrow_mut();
        let mut removed = self.removed.borrow_mut();
        // 뒤에 뺀 것부터 앞에 다시 끼운다 (뺀 차례를 거꾸로: 처음 모양으로)
        while let Some(pos) = removed.iter().rposition(|(o, _, _)| *o == owner) {
            let (_, kind, back) = removed.remove(pos);
            let v = &mut hooks[kind.index()];
            let rest = std::mem::take(v);
            *v = back;
            v.extend(rest);
        }
        for v in hooks.iter_mut() {
            v.retain(|h| h.owner != Some(owner));
        }
        drop(hooks);
        self.cache.borrow_mut().clear();
        self.gen.set(crate::tracked::fresh());
    }

    /// 그 종류의 고리가 있나 (없으면 ctx도 만들지 않는다)
    /// 고리가 바뀐 판 (0이면 바뀐 적 없다)
    pub fn generation(&self) -> u64 {
        self.gen.get()
    }

    pub fn has(&self, kind: Kind) -> bool {
        self.lua.borrow().is_some() && !self.hooks.borrow()[kind.index()].is_empty()
    }

    /// ctx로 고리를 부른 결과 (같은 ctx면 담아 둔 것). 고리가 없으면 `Out::Default`
    pub fn get(&self, kind: Kind, ctx: &serde_json::Value) -> Out {
        if !self.has(kind) {
            return Out::Default;
        }
        let key = (kind, ctx.to_string());
        let frame = self.frame.get();
        if let Some(e) = self.cache.borrow_mut().get_mut(&key) {
            e.1 = frame;
            return e.0.clone();
        }
        // 오류 난 고리는 빠졌다: 그 앞에 놓은 고리(없으면 엔진 기본)로 다시 (오류 결과를 담아 두면 앞 고리가 다시 이기지 못한다)
        let Some(out) = self.call(kind, ctx) else { return self.get(kind, ctx) };
        self.cache.borrow_mut().insert(key, (out.clone(), frame));
        out
    }

    /// 한 프레임을 다 그렸다: 오래 쓰지 않은 결과를 버린다 (`KEEP_FRAMES`마다 한 번 훑는다)
    pub fn end_frame(&self) {
        let f = self.frame.get() + 1;
        self.frame.set(f);
        if f % KEEP_FRAMES == 0 {
            self.cache.borrow_mut().retain(|_, (_, used)| *used + KEEP_FRAMES >= f);
        }
    }

    /// 맨 뒤 고리를 부른다. 오류면 그 고리를 빼고 None
    fn call(&self, kind: Kind, ctx: &serde_json::Value) -> Option<Out> {
        let Some(lua) = self.lua.borrow().as_ref().and_then(|w| w.try_upgrade()) else { return Some(Out::Default) };
        let Some(func) = self.hooks.borrow()[kind.index()].last().map(|h| h.func.clone()) else { return Some(Out::Default) };
        self.calls.set(self.calls.get() + 1);
        let queued = self.fence.borrow().as_ref().map(|f| (f.len)());
        self.decorating.set(true);
        let res = (|| -> mlua::Result<Out> {
            let f: Function = lua.registry_value(&func)?;
            // JSON null은 Lua nil로 (`if ctx.first then`이 맞게: 플러그인 호스트의 다른 표와 같다)
            let ctx = lua.to_value_with(ctx, SerializeOptions::new().serialize_none_to_null(false).serialize_unit_to_null(false))?;
            // 도구 요약 줄의 엔진 기본 줄 중 한 줄로 자르는 것(결과 첫 줄)은 그 줄 표에 `cut = true` (JSON 배열에는 키를 달 수 없어 `default_cut`으로 받는다)
            if let (Kind::ToolSummary, LuaValue::Table(t)) = (kind, &ctx) {
                if let LuaValue::Table(cuts) = t.get::<LuaValue>("default_cut")? {
                    let def: mlua::Table = t.get("default")?;
                    for i in cuts.sequence_values::<i64>() {
                        def.get::<mlua::Table>(i?)?.set("cut", true)?;
                    }
                    t.set("default_cut", LuaValue::Nil)?;
                }
            }
            let v = f.call::<LuaValue>(ctx)?;
            parse(&lua, kind, v)
        })();
        self.decorating.set(false);
        // 꾸미기 함수 안에서 쌓은 동작·알림은 하지 않는다 (그리는 중에 불렀다: 다음 키 때 엉뚱하게 돈다)
        if let (Some(n), Some(f)) = (queued, self.fence.borrow().as_ref()) {
            if (f.len)() > n {
                (f.truncate)(n);
                if !self.fence_told.replace(true) {
                    self.notes.borrow_mut().push((true, t!("plugin.decorate_side_effect", kind = kind.name()).into_owned()));
                }
            }
        }
        match res {
            Ok(o) => Some(o),
            Err(e) => {
                // 그 고리를 빼고 앞 고리·엔진 기본으로 (그린 뒤 알린다)
                self.hooks.borrow_mut()[kind.index()].retain(|h| !Rc::ptr_eq(&h.func, &func));
                self.cache.borrow_mut().retain(|(k, _), _| *k != kind);
                self.gen.set(crate::tracked::fresh());
                self.notes.borrow_mut().push((false, t!("plugin.error_decorate", kind = kind.name(), error = e.to_string().lines().next().unwrap_or_default()).into_owned()));
                None
            }
        }
    }

    /// 그리는 동안 생긴 알릴 것: (주의인가(아니면 오류), 글). 가져가면 비운다
    pub fn take_notes(&self) -> Vec<(bool, String)> {
        std::mem::take(&mut *self.notes.borrow_mut())
    }

    /// 시험: 담아 둔 결과 수
    #[cfg(test)]
    pub fn cached(&self) -> usize {
        self.cache.borrow().len()
    }
}

/// 함수가 돌려준 값: nil → 엔진 기본, 조각 한 줄(`"글"`·`{ 조각, … }`), 도구 요약 줄은 줄 목록(`{ 줄, … }`, 줄은 `"글"`·`{ 조각, …, cut = true? }`)
fn parse(lua: &Lua, kind: Kind, v: LuaValue) -> mlua::Result<Out> {
    if v.is_nil() {
        return Ok(Out::Default);
    }
    match kind {
        Kind::ToolSummary | Kind::Welcome | Kind::Start | Kind::StartTitle => match v {
            LuaValue::Table(t) => {
                let mut lines = vec![];
                for line in t.sequence_values::<LuaValue>() {
                    let line = line?;
                    let cut = match &line {
                        LuaValue::Table(l) => l.get::<Option<bool>>("cut")?.unwrap_or(false),
                        _ => false,
                    };
                    lines.push((crate::panel_api::chunks_from(lua, line)?, cut));
                }
                Ok(Out::Lines(lines))
            }
            other => Err(mlua::Error::runtime(t!("plugin.decorate_lines", kind = other.type_name()))),
        },
        _ => Ok(Out::Line(crate::panel_api::chunks_from(lua, v)?)),
    }
}

/// 조각들의 글 (줄 하나)
pub fn text_of(chunks: &[Chunk]) -> String {
    chunks.iter().map(|c| c.text.as_str()).collect()
}

/// 엔진 기본 조각 → ctx의 `default` (`{ {글, 이름표}, … }`. 이름표가 없으면 글만)
pub fn chunks_json(parts: &[(&str, Option<&str>)]) -> serde_json::Value {
    serde_json::Value::Array(
        parts
            .iter()
            .map(|(t, h)| match h {
                Some(h) => serde_json::json!([t, h]),
                None => serde_json::json!([t]),
            })
            .collect(),
    )
}

/// 이 컴퓨터 시간대의 날 `YYYY-MM-DD` (턴 끝 줄 ctx의 `day`: 날이 바뀌면 ctx가 달라져 다시 부른다. 오늘이 아닌 턴 끝은 날짜를 붙이는 꾸밈이 맞게)
pub fn day(ms: u64) -> String {
    let secs = (ms / 1000) as libc::time_t;
    // SAFETY: localtime_r은 넘긴 tm에만 쓴다
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        return String::new();
    }
    format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
}

/// 지금 (유닉스 밀리초)
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}
