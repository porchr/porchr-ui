//! 대화 창 꾸미기 고리 (로드맵 UP-5b, 플러그인 API 3, ADR-0039): `porchr.transcript.decorate(kind, fn)`.
//!
//! 대화 글(에이전트 글·Markdown·도구 결과)은 엔진이 그리고, 그 둘레의 꾸밈 넷은 플러그인이 바꾼다: 블록 머리표(`block_marker`),
//! 접힌 줄 글(`fold_summary`), 도구 요약 줄(`tool_summary`), 턴 끝 줄(`turn_end`). 원문 보기(`Y`)는 엔진에 남는다 (PHILOSOPHY 1·2).
//!
//! - 엔진은 블록의 사실과 엔진 기본 모양(`default`)을 담은 표(ctx)를 만든다. ctx는 화면 폭과 상관없다 (감기·자르기는 엔진)
//! - **같은 ctx면 같은 결과로 본다**: 처음 그 ctx를 그릴 때만 Lua를 부르고 결과를 담아 둔다 (프레임마다 부르지 않는다: 블록이
//!   바뀌어 ctx가 달라질 때만 다시). 고리를 놓거나 빼면 담아 둔 것을 비운다
//! - 함수가 nil이면 엔진 기본 모양. 오류면 알리고 그 고리를 빼서 엔진 기본으로 돈다 (같은 오류를 그릴 때마다 알리지 않게)
//! - 꾸미기 함수는 글만 돌려준다 (그리는 중에 부른다: 창·버퍼를 바꾸거나 동작을 부르지 않는다)
//! - 같은 종류를 둘이 놓으면 뒤가 이긴다 (ADR-0022). 읽다가 고장 난 플러그인이 놓은 것은 되돌린다

use crate::panel::Chunk;
use mlua::{Function, Lua, LuaSerdeExt, RegistryKey, SerializeOptions, Value as LuaValue};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// 꾸미기 종류
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// 블록 머리 줄 맨 앞 장식 (사용자 글 `❯ `, 도구 상태 `✓ `, 생각 `▸ ` …): 조각 한 줄
    BlockMarker,
    /// 접힌 블록 줄의 글 (생각 `생각 (120자)`, 에이전트 출력 `이름표  첫 줄`, 앞 대화, 숨긴 도구 자리 줄): 조각 한 줄
    FoldSummary,
    /// 접힌 도구 블록의 머리 아래 줄들 (결과 첫 줄 `→ …`, 그림, 서브에이전트 요약, diff 요약): 줄 목록
    ToolSummary,
    /// 턴 끝 줄: 조각 한 줄 (넘치면 엔진이 감는다)
    TurnEnd,
}

pub const KINDS: [(&str, Kind); 4] = [("block_marker", Kind::BlockMarker), ("fold_summary", Kind::FoldSummary), ("tool_summary", Kind::ToolSummary), ("turn_end", Kind::TurnEnd)];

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
    /// 줄 목록 (도구 요약 줄)
    Lines(Vec<Vec<Chunk>>),
}

struct Hook {
    /// 놓은 플러그인 (읽는 차례 번호). 읽은 뒤 init 밖에서 놓았으면 None
    owner: Option<usize>,
    func: Rc<RegistryKey>,
}

/// 담아 두는 결과 수의 상한 (넘으면 비우고 다시 담는다: 턴 끝 줄은 턴마다 ctx가 달라 쌓인다)
const CACHE_MAX: usize = 8192;

/// 꾸미기 고리 저장소. 플러그인 호스트와 `UiState`가 같은 것을 가리킨다 (Lua가 놓고 엔진이 그릴 때 읽는다)
#[derive(Default)]
pub struct Decor {
    lua: RefCell<Option<Lua>>,
    /// 종류마다 놓은 고리 (뒤가 이긴다)
    hooks: RefCell<[Vec<Hook>; 4]>,
    cache: RefCell<HashMap<(Kind, String), Out>>,
    /// 알릴 오류 (그린 뒤 엔진이 가져가 알린다)
    errors: RefCell<Vec<String>>,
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
    /// 플러그인 호스트가 읽기 전에 Lua를 준다
    pub fn attach(&self, lua: &Lua) {
        *self.lua.borrow_mut() = Some(lua.clone());
    }

    /// `porchr.transcript.decorate(kind, fn)`. fn이 None이면 그 종류의 고리를 모두 뺀다 (엔진 기본으로)
    pub fn set(&self, kind: Kind, func: Option<RegistryKey>, owner: Option<usize>) {
        let mut hooks = self.hooks.borrow_mut();
        match func {
            Some(f) => hooks[kind.index()].push(Hook { owner, func: Rc::new(f) }),
            None => hooks[kind.index()].clear(),
        }
        drop(hooks);
        self.cache.borrow_mut().clear();
    }

    /// 읽다가 고장 난 플러그인이 놓은 고리를 되돌린다
    pub fn drop_owner(&self, owner: usize) {
        let mut hooks = self.hooks.borrow_mut();
        for v in hooks.iter_mut() {
            v.retain(|h| h.owner != Some(owner));
        }
        drop(hooks);
        self.cache.borrow_mut().clear();
    }

    /// 그 종류의 고리가 있나 (없으면 ctx도 만들지 않는다)
    pub fn has(&self, kind: Kind) -> bool {
        self.lua.borrow().is_some() && !self.hooks.borrow()[kind.index()].is_empty()
    }

    /// ctx로 고리를 부른 결과 (같은 ctx면 담아 둔 것). 고리가 없으면 `Out::Default`
    pub fn get(&self, kind: Kind, ctx: &serde_json::Value) -> Out {
        if !self.has(kind) {
            return Out::Default;
        }
        let key = (kind, ctx.to_string());
        if let Some(o) = self.cache.borrow().get(&key) {
            return o.clone();
        }
        // 오류 난 고리는 빠졌다: 그 앞에 놓은 고리(없으면 엔진 기본)로 다시 (오류 결과를 담아 두면 앞 고리가 다시 이기지 못한다)
        let Some(out) = self.call(kind, ctx) else { return self.get(kind, ctx) };
        let mut cache = self.cache.borrow_mut();
        if cache.len() >= CACHE_MAX {
            cache.clear();
        }
        cache.insert(key, out.clone());
        out
    }

    /// 맨 뒤 고리를 부른다. 오류면 그 고리를 빼고 None
    fn call(&self, kind: Kind, ctx: &serde_json::Value) -> Option<Out> {
        let Some(lua) = self.lua.borrow().clone() else { return Some(Out::Default) };
        let Some(func) = self.hooks.borrow()[kind.index()].last().map(|h| h.func.clone()) else { return Some(Out::Default) };
        self.calls.set(self.calls.get() + 1);
        let res = (|| -> mlua::Result<Out> {
            let f: Function = lua.registry_value(&func)?;
            // JSON null은 Lua nil로 (`if ctx.first then`이 맞게: 플러그인 호스트의 다른 표와 같다)
            let ctx = lua.to_value_with(ctx, SerializeOptions::new().serialize_none_to_null(false).serialize_unit_to_null(false))?;
            let v = f.call::<LuaValue>(ctx)?;
            parse(&lua, kind, v)
        })();
        match res {
            Ok(o) => Some(o),
            Err(e) => {
                // 그 고리를 빼고 엔진 기본으로 (그린 뒤 알린다). 앞에 놓은 고리가 있으면 그것이 다시 이긴다
                self.hooks.borrow_mut()[kind.index()].retain(|h| !Rc::ptr_eq(&h.func, &func));
                self.cache.borrow_mut().retain(|(k, _), _| *k != kind);
                self.errors.borrow_mut().push(t!("plugin.error_decorate", kind = kind.name(), error = e.to_string().lines().next().unwrap_or_default()).into_owned());
                None
            }
        }
    }

    /// 그리는 동안 난 오류 (알린 뒤 비운다)
    pub fn take_errors(&self) -> Vec<String> {
        std::mem::take(&mut *self.errors.borrow_mut())
    }
}

/// 함수가 돌려준 값: nil → 엔진 기본, 조각 한 줄(`"글"`·`{ 조각, … }`), 도구 요약 줄은 줄 목록(`{ 줄, … }`, 줄은 `"글"`·`{ 조각, … }`)
fn parse(lua: &Lua, kind: Kind, v: LuaValue) -> mlua::Result<Out> {
    if v.is_nil() {
        return Ok(Out::Default);
    }
    match kind {
        Kind::ToolSummary => match v {
            LuaValue::Table(t) => {
                let mut lines = vec![];
                for line in t.sequence_values::<LuaValue>() {
                    lines.push(crate::panel_api::chunks_from(lua, line?)?);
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
