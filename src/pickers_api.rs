//! 플러그인 API 3의 which-key 창·자동완성 창·찾기 줄: 엔진이 갖는 상태 읽기와 맡기.
//!
//! - **which-key 창:** 앞 키(leader 등)를 누르고 `timeoutlen`이 지나면 엔진이 다음에 누를 수 있는 키를 정한다 (plugin.rs). 화면 플러그인은
//!   `porchr.keys.pending()`·`on_ui("keys", { showcmd, pending })`로 읽어 그린다. 그리는 플러그인이 없으면 창이 없다 (키는 그대로 돈다)
//! - **자동완성 메뉴·설명 창:** 무엇을 띄우고 무엇을 넣나와 키는 엔진이다 (complete.rs). 화면 플러그인은 `porchr.completion()`·
//!   `on_ui("completion")`으로 읽어 그리고 `porchr.completion.claim(rev, win)`으로 맡는다. 메뉴 자리(입력창 안 터미널 커서 칸, 바꿀 낱말의
//!   폭, 입력창 자리)는 엔진이 그 프레임의 배치로 센다 ([`Anchor`]: 그리기 전, 지난 프레임의 커서가 아니라)
//! - **찾기 줄 (`/` `?`):** 키와 찾기는 엔진이다 (search.rs). 화면 플러그인(porchr-code는 머리줄 자리 주인 statusline)이 `porchr.cmdline()`·
//!   `on_ui("cmdline")`으로 그리고 `porchr.cmdline.claim(rev, win)`으로 맡는다. 맡은 창이 `porchr.win.set_term_cursor`로 놓은 터미널 커서를
//!   찾기 줄이 떠 있는 동안 쓴다 (포커스가 없는 창이어도: 한글 조합 글자가 거기에 그려진다)
//! - **맡기:** `rev`는 보이는 것이 바뀔 때마다 늘어난다. 지금 `rev`를 맡은 창이 보이지 않으면(그리는 플러그인이 없다·오류·숨음·자리 없음)
//!   엔진 최소판이 그린다 (같은 글, 색 없이, 설명 창 없이). 지금 것을 맡지 않은 자동완성 창은 그리지 않는다 (옛 메뉴가 최소판 위에 남지
//!   않게). 맡기는 그것을 부른 Lua 함수가 오류 없이 끝나야 된다 (plugin.rs `drop_claims_since`)
//! - 표는 UI API라 Lua식 snake_case다. 줄·칸 번호는 화면 칸(0부터), 고른 줄·맨 위 줄·맞은 글자 자리는 1부터 (Lua 표 번호), 찾기 줄 커서는
//!   바이트 (`text:sub(1, cursor)`가 커서 앞 글)

use crate::state::UiState;
use crate::wins::WinName;
use ratatui::layout::Rect;
use serde_json::{json, Value};

/// 자동완성 메뉴를 놓을 자리 (그리기 전 배치로 센 것, view.rs `measure_panels`): 입력창에 포커스가 있고 커서 줄이 보일 때만
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anchor {
    /// 입력창 안 터미널 커서 칸 (화면 칸)
    pub cursor: (u16, u16),
    /// 커서가 입력창 첫 글 줄인가 (그러면 메뉴는 입력창 틀 위에, 아니면 커서 줄 바로 위)
    pub first_row: bool,
    /// 입력창 자리 (틀 포함)
    pub input: Rect,
}

/// 보이는 것 하나의 맡기 (자동완성 창, 찾기 줄)
#[derive(Debug, Default)]
pub struct Watch {
    /// 보이는 것이 바뀔 때마다 하나씩 는다 (Lua가 읽는 `rev`)
    pub rev: u64,
    fp: Option<u64>,
    /// 맡은 rev와 창
    claimed: Option<(u64, WinName)>,
}

impl Watch {
    /// 지금 보이는 것의 지문: 바뀌었으면 rev를 올린다
    pub fn note(&mut self, fp: u64) {
        if self.fp != Some(fp) {
            self.fp = Some(fp);
            self.rev += 1;
        }
    }

    /// `claim(rev, win)`: 지금 rev일 때만
    pub fn claim(&mut self, rev: u64, win: WinName) {
        if rev == self.rev {
            self.claimed = Some((rev, win));
        }
    }

    /// 지금 보이는 것(지문 `fp`)을 맡은 창. 맡은 뒤 바뀌었으면 None
    pub fn owner(&self, fp: u64) -> Option<WinName> {
        if self.fp != Some(fp) {
            return None;
        }
        self.claimed.filter(|(r, _)| *r == self.rev).map(|(_, w)| w)
    }

    /// 마지막으로 맡은 창 (지금 것이 아니어도)
    pub fn last_claimer(&self) -> Option<WinName> {
        self.claimed.map(|(_, w)| w)
    }
}

/// which-key·자동완성·찾기 줄의 맡기 (플러그인 호스트와 UI 상태가 같이 본다)
#[derive(Debug, Default)]
pub struct Gate {
    pub completion: Watch,
    pub cmdline: Watch,
}

/// `porchr.keys.pending()`: 띄울 which-key 창 (엔진이 `timeoutlen`이 지나 정한 것, 없으면 nil). `desc`는 묶음이면 묶음 이름 (`+`는 그리는 쪽이)
pub fn pending(st: &UiState) -> Value {
    match &st.which_key {
        None => Value::Null,
        Some(w) => json!({
            "prefix": w.prefix,
            "items": w.entries.iter().map(|e| json!({ "key": e.key, "desc": e.label, "group": e.group })).collect::<Vec<_>>(),
        }),
    }
}

/// `porchr.completion()`: 열린 자동완성 메뉴 (닫혀 있으면 nil). `rev`는 붙이지 않는다 ([`with_rev`])
pub fn completion(st: &UiState) -> Value {
    use crate::complete::{Kind, MAX_ROWS};
    let Some(m) = &st.completion else { return Value::Null };
    let items: Vec<Value> = m
        .entries
        .iter()
        .map(|e| {
            json!({
                "label": e.label,
                // 친 글과 맞은 글자 자리 (label 안의 글자 번호, 1부터)
                "matched": e.matched.iter().map(|i| i + 1).collect::<Vec<_>>(),
                "source": e.source.map(|s| s.name()),
                "source_label": e.source.map(|s| s.label()),
                "hint": e.hint,
                "desc": e.desc,
                "aliases": e.aliases,
                "via_alias": e.via_alias,
                "skill": e.skill,
                "porchr": e.porchr,
            })
        })
        .collect();
    // 바꿀 낱말(`/`·`@` 포함) 중 커서 앞 글의 폭: 메뉴 이름 첫 글자를 그 낱말 첫 글자에 맞춘다
    let keyword_width = crate::wrap::str_width(st.input.text().get(m.start..st.input.cursor().max(m.start)).unwrap_or(""));
    json!({
        "kind": m.kind.name(),
        "items": items,
        "selected": m.selected.map(|i| i + 1),
        // 보이는 첫 줄 (1부터). 고른 줄이 보이게 하는 것은 그리는 쪽이 (보이는 줄 수는 화면 높이로 정한다)
        "top": m.top + 1,
        "max_rows": MAX_ROWS,
        // 글 가운데의 슬래시 명령 (스킬만 보인다)
        "mid": m.mid,
        // 파일 후보의 기준 폴더가 세션 폴더와 다를 때 보일 모양 (`./sub`·`~/x`)
        "dir": m.dir.as_deref().filter(|_| m.kind == Kind::File),
        // 설명 창 (슬래시 명령을 골랐고 고른 줄에 잠시 머물렀다): 넘긴 줄 수
        "docs": m.docs_visible().then(|| json!({ "scroll": m.docs_scroll })),
        "keyword_width": keyword_width,
        "anchor": st.compl_anchor.map(|a| json!({
            "row": a.cursor.1,
            "col": a.cursor.0,
            "first_row": a.first_row,
            "input": { "row": a.input.y, "col": a.input.x, "width": a.input.width, "height": a.input.height },
        })),
    })
}

/// `porchr.cmdline()`: 열린 찾기 줄 (닫혀 있으면 nil)
pub fn cmdline(st: &UiState) -> Value {
    match &st.cmdline {
        None => Value::Null,
        Some(cl) => json!({
            "prompt": cl.prompt().to_string(),
            "text": cl.input.text(),
            // 커서 (바이트, 0부터)
            "cursor": cl.input.cursor(),
            // 치는 동안 찾은 결과 (없으면 nil: 글이 있고 incsearch면 "없음")
            "found": cl.found.map(|f| json!({ "index": f.index, "total": f.total, "wrapped": f.wrapped })),
            "incsearch": st.search_opts.incsearch,
        }),
    }
}

/// 지문 (보이는 것이 바뀌었나)
pub fn fingerprint(v: &Value) -> u64 {
    crate::status_api::fingerprint(v)
}

/// 읽은 표에 지금 rev를 붙인다 (닫혀 있으면 nil 그대로)
pub fn with_rev(mut v: Value, rev: u64) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.insert("rev".into(), json!(rev));
    }
    v
}

/// Lua 쪽 (`porchr.keys.pending`, `porchr.completion`·`.claim`, `porchr.cmdline`·`.claim`). 읽기는 plugin.rs `push_state`가 둔 사본
pub fn install(
    lua: &mlua::Lua,
    porchr: &mlua::Table,
    cmds: &std::rc::Rc<std::cell::RefCell<Vec<crate::plugin::Cmd>>>,
    panels: &std::rc::Rc<std::cell::RefCell<crate::panel::Panels>>,
) -> mlua::Result<()> {
    use mlua::{Table, Value as LuaValue};
    let keys = lua.create_table()?;
    keys.set("pending", lua.create_function(|lua, ()| lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_pending"))?)?;
    porchr.set("keys", keys)?;
    for (name, which, field) in [("completion", crate::plugin::Pick::Completion, "_completion"), ("cmdline", crate::plugin::Pick::Cmdline, "_cmdline")] {
        let t = lua.create_table()?;
        let mt = lua.create_table()?;
        mt.set("__call", lua.create_function(move |lua, _: LuaValue| lua.globals().get::<Table>("porchr")?.get::<LuaValue>(field))?)?;
        t.set_metatable(Some(mt));
        let (c, p) = (cmds.clone(), panels.clone());
        // 지금 rev를 이 창이 맡는다 (창 번호나 이름). 맡은 창이 보이면 엔진은 최소판을 그리지 않는다
        t.set(
            "claim",
            lua.create_function(move |_, (rev, win): (u64, LuaValue)| {
                let w = crate::panel_api::win_ref(&p.borrow(), &win)?;
                c.borrow_mut().push(crate::plugin::Cmd::PickClaim(which, rev, w));
                Ok(())
            })?,
        )?;
        porchr.set(name, t)?;
    }
    Ok(())
}
