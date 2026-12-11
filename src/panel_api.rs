//! 플러그인 API 3의 패널 쪽 Lua 함수: `porchr.buf`·`porchr.str`. 저장소는 panel.rs.
//! 이 함수들은 저장소를 바로 바꾼다 (그래서 Lua가 바로 읽어도 맞다). UI 상태를 바꾸는 일은 plugin.rs의 `Cmd`로 쌓는다.

use crate::panel::{Anchor, Anim, Border, Chunk, Click, CursorMode, Dim, Float, PLine, Panels, Prompt, Relative, TitlePos, WinCfg};
use crate::plugin::Cmd;
use crate::wins::WinName;
use mlua::{Function, Lua, Table, Value as LuaValue};
use ratatui::style::{Modifier, Style};
use std::cell::RefCell;
use std::rc::Rc;

fn rt(msg: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(msg.into())
}

/// `{ fg, bg, sp, bold, italic, underline, undercurl, strikethrough, reverse, dim }` → 꾸밈 (물결 밑줄은 밑줄로). 모르는 칸은 보지 않고 넘긴다 (뒤 판에서 더할 수 있게)
pub fn style_from(t: &Table) -> mlua::Result<Style> {
    let mut st = Style::new();
    for (key, set) in [("fg", true), ("bg", false)] {
        if let Some(c) = t.get::<Option<String>>(key)? {
            let col = crate::theme::color(&c).map_err(|e| rt(t!("panel.bad_color", key = key, error = e)))?;
            st = if set { st.fg(col) } else { st.bg(col) };
        }
    }
    if let Some(c) = t.get::<Option<String>>("sp")? {
        st = st.underline_color(crate::theme::color(&c).map_err(|e| rt(t!("panel.bad_color", key = "sp", error = e)))?);
    }
    for (key, m) in [
        ("bold", Modifier::BOLD),
        ("italic", Modifier::ITALIC),
        ("underline", Modifier::UNDERLINED),
        ("undercurl", Modifier::UNDERLINED),
        ("strikethrough", Modifier::CROSSED_OUT),
        ("reverse", Modifier::REVERSED),
        ("dim", Modifier::DIM),
    ] {
        match t.get::<Option<bool>>(key)? {
            Some(true) => st = st.add_modifier(m),
            Some(false) => st = st.remove_modifier(m),
            None => {}
        }
    }
    Ok(st)
}

/// 꾸밈 → 꾸밈 표 (`style_from`의 거꾸로): 색은 `porchr.hl`·조각이 받는 글 ("#rrggbb", "0"~"255", 색 이름, "none")
pub fn style_table(lua: &Lua, st: Style) -> mlua::Result<Table> {
    use ratatui::style::Color;
    let name = |c: Color| match c {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Indexed(n) => n.to_string(),
        Color::Reset => "none".into(),
        c => format!("{c:?}").to_lowercase(),
    };
    let t = lua.create_table()?;
    if let Some(c) = st.fg {
        t.set("fg", name(c))?;
    }
    if let Some(c) = st.bg {
        t.set("bg", name(c))?;
    }
    for (key, m) in [
        ("bold", Modifier::BOLD),
        ("italic", Modifier::ITALIC),
        ("underline", Modifier::UNDERLINED),
        ("strikethrough", Modifier::CROSSED_OUT),
        ("reverse", Modifier::REVERSED),
        ("dim", Modifier::DIM),
    ] {
        if st.add_modifier.contains(m) {
            t.set(key, true)?;
        }
    }
    Ok(t)
}

/// 조각 하나: `"글"` 또는 `{ "글", "이름표" | 꾸밈 표, click = "동작" | fn, anim = { frames, ms }, link = "https://…" }`
pub fn chunk_from(lua: &Lua, v: LuaValue) -> mlua::Result<Chunk> {
    match v {
        LuaValue::String(s) => Ok(Chunk::plain(s.to_string_lossy())),
        LuaValue::Table(t) => {
            let text: String = t.get::<Option<String>>(1)?.unwrap_or_default();
            let mut c = Chunk::plain(text);
            match t.get::<LuaValue>(2)? {
                LuaValue::Nil => {}
                LuaValue::String(h) => c.hl = Some(h.to_string_lossy()),
                LuaValue::Table(s) => c.style = style_from(&s)?,
                other => return Err(rt(t!("panel.bad_chunk", kind = other.type_name()))),
            }
            c.click = match t.get::<LuaValue>("click")? {
                LuaValue::Nil => None,
                LuaValue::String(a) if !a.to_string_lossy().is_empty() => Some(Click::Action(a.to_string_lossy())),
                LuaValue::Function(f) => Some(Click::Lua(Rc::new(lua.create_registry_value(f)?))),
                other => return Err(rt(t!("panel.bad_value", key = "click", value = other.type_name()))),
            };
            c.anim = match t.get::<Option<Table>>("anim")? {
                None => None,
                Some(a) => {
                    let frames: Vec<String> = a.get::<Option<Table>>("frames")?.map(|f| f.sequence_values::<String>().collect()).transpose()?.unwrap_or_default();
                    let ms = a.get::<Option<u64>>("ms")?.unwrap_or(120).clamp(16, 60_000);
                    if frames.is_empty() {
                        return Err(rt(t!("panel.bad_value", key = "anim.frames", value = "{}")));
                    }
                    Some(Anim { frames, ms })
                }
            };
            c.link = t.get::<Option<String>>("link")?.filter(|u| u.starts_with("https://") || u.starts_with("http://"));
            Ok(c)
        }
        other => Err(rt(t!("panel.bad_chunk", kind = other.type_name()))),
    }
}

/// 조각 목록: `"글"` 또는 `{ 조각, … }` (창 제목·바닥 글·글 받는 줄 머리)
pub fn chunks_from(lua: &Lua, v: LuaValue) -> mlua::Result<Vec<Chunk>> {
    match v {
        LuaValue::Nil => Ok(vec![]),
        LuaValue::String(s) => Ok(vec![Chunk::plain(s.to_string_lossy())]),
        LuaValue::Table(t) => t.sequence_values::<LuaValue>().map(|c| chunk_from(lua, c?)).collect(),
        other => Err(rt(t!("panel.bad_chunk", kind = other.type_name()))),
    }
}

/// 줄 하나: `"글"` 또는 `{ 조각, …, data = 값, line_hl = "이름표" }`
fn line_from(lua: &Lua, v: LuaValue) -> mlua::Result<PLine> {
    match v {
        LuaValue::String(s) => Ok(PLine { chunks: vec![Chunk::plain(s.to_string_lossy())], data: None, line_hl: None }),
        LuaValue::Table(t) => {
            let chunks = t.clone().sequence_values::<LuaValue>().map(|c| chunk_from(lua, c?)).collect::<mlua::Result<_>>()?;
            let data = match t.get::<LuaValue>("data")? {
                LuaValue::Nil => None,
                d => Some(lua.create_registry_value(d)?),
            };
            // 빈 글은 없는 것으로 (`line_hl = cond and "X" or ""`처럼 써도 되게)
            let line_hl = match t.get::<LuaValue>("line_hl")? {
                LuaValue::Nil => None,
                LuaValue::String(h) => Some(h.to_string_lossy()).filter(|h| !h.is_empty()),
                other => return Err(rt(t!("panel.bad_value", key = "line_hl", value = other.type_name()))),
            };
            Ok(PLine { chunks, data, line_hl })
        }
        other => Err(rt(t!("panel.bad_line", kind = other.type_name()))),
    }
}

/// 창 가리키기: 번호(`porchr.win.open`이 돌려준 것) 또는 이름
pub(crate) fn win_ref(p: &Panels, v: &LuaValue) -> mlua::Result<WinName> {
    let found = match v {
        LuaValue::Integer(id) => p.win_by_id(*id as u32).map(|w| w.name),
        LuaValue::Number(id) => p.win_by_id(*id as u32).map(|w| w.name),
        LuaValue::String(s) => WinName::lookup(&s.to_string_lossy()).filter(|n| p.win(*n).is_some()),
        _ => None,
    };
    found.ok_or_else(|| rt(t!("panel.no_win", win = format!("{v:?}"))))
}

/// 엔진 창 이름(`"input"`·`"transcript"`)이면 그 창 (틀만 바꾼다). 번호·다른 이름은 None
fn engine_win(v: &LuaValue) -> Option<WinName> {
    match v {
        LuaValue::String(s) => WinName::lookup(&s.to_string_lossy()).filter(|n| *n == WinName::INPUT || *n == WinName::TRANSCRIPT),
        _ => None,
    }
}

/// 엔진 창의 틀 설정 칸 (그 밖의 칸은 오류: 엔진 창의 글·커서·포커스는 엔진이 갖는다). `on_click`은 엔진이 쓰지 않는 마우스 단추
const FRAME_KEYS: &[&str] = &["border", "title", "title_pos", "footer", "footer_pos", "padding", "winhl", "on_click"];

/// 엔진 창의 틀을 바꾼다 (`set_config("input"|"transcript", opts)`): 준 칸만, 틀 칸이 아닌 것은 오류
fn apply_frame(lua: &Lua, n: WinName, f: &mut crate::panel::EngineFrame, t: &Table) -> mlua::Result<()> {
    for k in t.clone().pairs::<LuaValue, LuaValue>() {
        let (k, _) = k?;
        let name = match &k {
            LuaValue::String(s) => s.to_string_lossy(),
            other => other.type_name().to_string(),
        };
        if !FRAME_KEYS.contains(&name.as_str()) {
            return Err(rt(t!("panel.engine_win_key", win = n.name(), key = name)));
        }
    }
    match t.get::<LuaValue>("on_click")? {
        LuaValue::Nil => {}
        LuaValue::Boolean(false) => f.on_click = None,
        LuaValue::Function(func) => f.on_click = Some(Rc::new(lua.create_registry_value(func)?)),
        other => return Err(rt(t!("panel.bad_value", key = "on_click", value = other.type_name()))),
    }
    apply_cfg(lua, &mut f.cfg, t)?;
    if t.contains_key("title")? {
        f.title = true;
    }
    Ok(())
}

/// 칸 수 | `"60%"` | `"content"`(높이만)
fn dim(v: LuaValue, key: &str, content_ok: bool) -> mlua::Result<Dim> {
    match v {
        LuaValue::Integer(n) if n >= 0 => Ok(Dim::Cells(n.min(u16::MAX as i64) as u16)),
        LuaValue::Number(n) if n >= 0.0 => Ok(Dim::Cells(n.min(u16::MAX as f64) as u16)),
        LuaValue::String(s) => {
            let s = s.to_string_lossy();
            if content_ok && s == "content" {
                return Ok(Dim::Content);
            }
            match s.strip_suffix('%').and_then(|p| p.trim().parse::<u16>().ok()) {
                Some(p) if p <= 100 => Ok(Dim::Pct(p)),
                _ => Err(rt(t!("panel.bad_size", key = key, value = s))),
            }
        }
        other => Err(rt(t!("panel.bad_size", key = key, value = other.type_name()))),
    }
}

fn float_from(t: &Table) -> mlua::Result<Float> {
    let relative = match t.get::<Option<String>>("relative")?.as_deref() {
        None | Some("screen") => Relative::Screen,
        Some("cursor") => Relative::Cursor,
        Some("win") => Relative::Win(WinName::intern(&t.get::<Option<String>>("win")?.unwrap_or_else(|| "transcript".into()))),
        Some(o) => return Err(rt(t!("panel.bad_value", key = "relative", value = o))),
    };
    let anchor = match t.get::<Option<String>>("anchor")?.as_deref() {
        None | Some("NW") => Anchor::NW,
        Some("NE") => Anchor::NE,
        Some("SW") => Anchor::SW,
        Some("SE") => Anchor::SE,
        Some("center") => Anchor::Center,
        Some("upper") => Anchor::Upper,
        Some(o) => return Err(rt(t!("panel.bad_value", key = "anchor", value = o))),
    };
    let width = match t.get::<LuaValue>("width")? {
        LuaValue::Nil => Dim::Pct(50),
        v => dim(v, "width", false)?,
    };
    let height = match t.get::<LuaValue>("height")? {
        LuaValue::Nil => Dim::Content,
        v => dim(v, "height", true)?,
    };
    Ok(Float {
        relative,
        row: t.get::<Option<i32>>("row")?.unwrap_or(0),
        col: t.get::<Option<i32>>("col")?.unwrap_or(0),
        width,
        height,
        max_height: t.get::<Option<u16>>("max_height")?,
        anchor,
        zindex: t.get::<Option<i32>>("zindex")?.unwrap_or(50),
    })
}

fn border_from(v: LuaValue) -> mlua::Result<Border> {
    match v {
        LuaValue::String(s) => match s.to_string_lossy().as_str() {
            "none" => Ok(Border::None),
            "single" => Ok(Border::Single),
            "rounded" => Ok(Border::Rounded),
            "thick" => Ok(Border::Thick),
            o => Err(rt(t!("panel.bad_value", key = "border", value = o))),
        },
        LuaValue::Table(t) => {
            let v: Vec<String> = t.sequence_values::<String>().collect::<mlua::Result<_>>()?;
            if v.len() != 8 {
                return Err(rt(t!("panel.bad_border")));
            }
            let l = |i: usize| crate::panel::static_str(&v[i]);
            Ok(Border::Custom([l(0), l(1), l(2), l(3), l(4), l(5), l(6), l(7)]))
        }
        other => Err(rt(t!("panel.bad_value", key = "border", value = other.type_name()))),
    }
}

fn pos_from(v: Option<String>, key: &str) -> mlua::Result<Option<TitlePos>> {
    match v.as_deref() {
        None => Ok(None),
        Some("left") => Ok(Some(TitlePos::Left)),
        Some("center") => Ok(Some(TitlePos::Center)),
        Some("right") => Ok(Some(TitlePos::Right)),
        Some(o) => Err(rt(t!("panel.bad_value", key = key, value = o))),
    }
}

fn prompt_from(lua: &Lua, t: &Table) -> mlua::Result<Prompt> {
    let mut input = crate::input::TextInput::default();
    input.set_text(&t.get::<Option<String>>("text")?.unwrap_or_default());
    let func = |k: &str| -> mlua::Result<Option<mlua::RegistryKey>> { t.get::<Option<Function>>(k)?.map(|f| lua.create_registry_value(f)).transpose() };
    let row = t.get::<Option<i64>>("row")?;
    Ok(Prompt {
        input,
        prefix: chunks_from(lua, t.get::<LuaValue>("prefix")?)?,
        bottom: row.is_some_and(|r| r < 0),
        // `row = n`(n ≥ 1): 버퍼 n줄 아래에 (위 n줄과 그 아래 줄 사이)
        line: row.filter(|r| *r > 0).map(|r| r as usize),
        multiline: t.get::<Option<bool>>("multiline")?.unwrap_or(false),
        wrap: t.get::<Option<bool>>("wrap")?.unwrap_or(false),
        body_hl: t.get::<Option<String>>("body_hl")?,
        ellipsis: t.get::<Option<bool>>("ellipsis")?.unwrap_or(false),
        on_change: func("on_change")?,
        on_submit: func("on_submit")?,
        on_paste: func("on_paste")?,
    })
}

/// 창 설정 칸 중 표에 있는 것만 바꾼다 (`open`은 기본값에, `set_config`는 지금 설정에). `prompt`가 있으면 (Some(새 줄 | 없앰))
fn apply_cfg(lua: &Lua, cfg: &mut WinCfg, t: &Table) -> mlua::Result<Option<Option<Prompt>>> {
    match t.get::<LuaValue>("float")? {
        LuaValue::Nil => {}
        LuaValue::Boolean(false) => cfg.float = None,
        LuaValue::Table(f) => cfg.float = Some(float_from(&f)?),
        other => return Err(rt(t!("panel.bad_value", key = "float", value = other.type_name()))),
    }
    match t.get::<LuaValue>("border")? {
        LuaValue::Nil => {}
        v => cfg.border = border_from(v)?,
    }
    if t.contains_key("title")? {
        cfg.title = chunks_from(lua, t.get("title")?)?;
    }
    if t.contains_key("footer")? {
        cfg.footer = chunks_from(lua, t.get("footer")?)?;
    }
    if let Some(p) = pos_from(t.get("title_pos")?, "title_pos")? {
        cfg.title_pos = p;
    }
    if let Some(p) = pos_from(t.get("footer_pos")?, "footer_pos")? {
        cfg.footer_pos = p;
    }
    match t.get::<LuaValue>("padding")? {
        LuaValue::Nil => {}
        LuaValue::Integer(n) => cfg.padding = [n.clamp(0, 99) as u16; 4],
        LuaValue::Table(p) => {
            let v: Vec<u16> = p.sequence_values::<i64>().map(|x| x.map(|x| x.clamp(0, 99) as u16)).collect::<mlua::Result<_>>()?;
            cfg.padding = match v.as_slice() {
                [a] => [*a; 4],
                [v, h] => [*v, *h, *v, *h],
                [a, b, c, d] => [*a, *b, *c, *d],
                _ => return Err(rt(t!("panel.bad_padding"))),
            };
        }
        other => return Err(rt(t!("panel.bad_value", key = "padding", value = other.type_name()))),
    }
    if let Some(w) = t.get::<Option<Table>>("winhl")? {
        cfg.winhl = w.pairs::<String, String>().collect::<mlua::Result<_>>()?;
    }
    match t.get::<Option<String>>("cursor")?.as_deref() {
        None => {}
        Some("engine") => cfg.cursor = CursorMode::Engine,
        Some("plugin") => cfg.cursor = CursorMode::Plugin,
        Some("none") => cfg.cursor = CursorMode::None,
        Some(o) => return Err(rt(t!("panel.bad_value", key = "cursor", value = o))),
    }
    let flag = |k: &str, to: &mut bool| -> mlua::Result<()> {
        if let Some(b) = t.get::<Option<bool>>(k)? {
            *to = b;
        }
        Ok(())
    };
    flag("cursorline", &mut cfg.cursorline)?;
    flag("wrap", &mut cfg.wrap)?;
    flag("focusable", &mut cfg.focusable)?;
    flag("modal", &mut cfg.modal)?;
    flag("keys_first", &mut cfg.keys_first)?;
    flag("tab_local", &mut cfg.tab_local)?;
    match t.get::<LuaValue>("content_height")? {
        LuaValue::Nil => {}
        LuaValue::Boolean(false) => cfg.content_height = None,
        v => cfg.content_height = Some(lua.unpack::<u16>(v)?),
    }
    if let Some(n) = t.get::<Option<u16>>("scrolloff")? {
        cfg.scrolloff = n;
    }
    match t.get::<LuaValue>("tab")? {
        LuaValue::Nil => {}
        LuaValue::Boolean(false) => cfg.tab = None,
        v => cfg.tab = Some(lua.unpack::<u16>(v)?),
    }
    Ok(match t.get::<LuaValue>("prompt")? {
        LuaValue::Nil => None,
        LuaValue::Boolean(false) => Some(None),
        LuaValue::Table(p) => Some(Some(prompt_from(lua, &p)?)),
        other => return Err(rt(t!("panel.bad_value", key = "prompt", value = other.type_name()))),
    })
}

/// 배치 크기: 칸 수 | `"N%"` | `"content"`(`size`만)
fn lsize(v: LuaValue, key: &str, content_ok: bool) -> mlua::Result<crate::layout::Size> {
    use crate::layout::Size;
    Ok(match dim(v, key, content_ok)? {
        Dim::Cells(n) => Size::Cells(n),
        Dim::Pct(p) => Size::Pct(p),
        Dim::Content => Size::Content,
    })
}

/// 배치 함수가 돌려준 표 → 배치 나무: `{ win = "이름" }` | `{ dir = "row" | "col", 마디, … }` | `{ gap = n, when_min, when_shown }`,
/// 크기 `size`(칸 | "N%" | "content")·`min`·`max`(하나나 여럿: 큰 것까지)·`grow`·`float_if`·`pad_top`
pub fn node_from(v: LuaValue, depth: usize) -> mlua::Result<crate::layout::Node> {
    use crate::layout::Node;
    let LuaValue::Table(t) = v else { return Err(rt(t!("panel.bad_node", what = v.type_name()))) };
    if depth > 32 {
        return Err(rt(t!("panel.layout_too_deep")));
    }
    let mut n = if let Some(w) = t.get::<Option<String>>("win")? {
        Node::win(WinName::intern(&w))
    } else if let Some(g) = t.get::<Option<u16>>("gap")? {
        let shown = match t.get::<LuaValue>("when_shown")? {
            LuaValue::Nil => vec![],
            LuaValue::String(s) => vec![WinName::intern(&s.to_string_lossy())],
            LuaValue::Table(l) => l.sequence_values::<String>().map(|x| x.map(|x| WinName::intern(&x))).collect::<mlua::Result<_>>()?,
            o => return Err(rt(t!("panel.bad_value", key = "when_shown", value = o.type_name()))),
        };
        Node::gap(g, t.get::<Option<u16>>("when_min")?.unwrap_or(0)).when_shown(shown)
    } else {
        let children = t.clone().sequence_values::<LuaValue>().map(|c| node_from(c?, depth + 1)).collect::<mlua::Result<Vec<_>>>()?;
        match t.get::<Option<String>>("dir")?.as_deref() {
            Some("row") => Node::row(children),
            Some("col") => Node::col(children),
            Some(o) => return Err(rt(t!("panel.bad_value", key = "dir", value = o))),
            None => return Err(rt(t!("panel.bad_node", what = "table"))),
        }
    };
    match t.get::<LuaValue>("size")? {
        LuaValue::Nil => {}
        v => n = n.size(lsize(v, "size", true)?),
    }
    match t.get::<LuaValue>("min")? {
        LuaValue::Nil => {}
        v => n = n.min(lsize(v, "min", false)?),
    }
    match t.get::<LuaValue>("max")? {
        LuaValue::Nil => {}
        LuaValue::Table(l) => {
            for v in l.sequence_values::<LuaValue>() {
                n = n.max(lsize(v?, "max", false)?);
            }
        }
        v => n = n.max(lsize(v, "max", false)?),
    }
    if let Some(g) = t.get::<Option<u16>>("grow")? {
        n.grow = g.max(1);
    }
    if t.get::<Option<bool>>("float_if")?.unwrap_or(false) {
        n = n.float_if(true);
    }
    if let Some(p) = t.get::<Option<u16>>("pad_top")? {
        n = n.pad_top(p);
    }
    Ok(n)
}

pub fn install(lua: &Lua, porchr: &Table, panels: &Rc<RefCell<Panels>>, cmds: &Rc<RefCell<Vec<Cmd>>>) -> mlua::Result<()> {
    let buf = lua.create_table()?;
    {
        let p = panels.clone();
        buf.set("create", lua.create_function(move |_, ()| Ok(p.borrow_mut().buf_create()))?)?;
    }
    {
        let p = panels.clone();
        buf.set(
            "set_lines",
            lua.create_function(move |lua, (b, lines, opts): (u32, Table, Option<Table>)| {
                let start = opts.as_ref().map(|o| o.get::<Option<i64>>("start")).transpose()?.flatten().unwrap_or(0);
                let stop = opts.as_ref().map(|o| o.get::<Option<i64>>("stop")).transpose()?.flatten().unwrap_or(-1);
                // Lua 값을 다 옮긴 뒤에 저장소를 빌린다 (data의 registry 값을 만드는 동안 빌리지 않게)
                let lines = lines.sequence_values::<LuaValue>().map(|l| line_from(lua, l?)).collect::<mlua::Result<Vec<_>>>()?;
                p.borrow_mut().set_lines(b, start, stop, lines).map_err(rt)
            })?,
        )?;
    }
    {
        let p = panels.clone();
        buf.set(
            "get_lines",
            lua.create_function(move |_, (b, start, stop): (u32, Option<i64>, Option<i64>)| p.borrow().get_lines(b, start.unwrap_or(0), stop.unwrap_or(-1)).map_err(rt))?,
        )?;
    }
    {
        let p = panels.clone();
        buf.set(
            "line_count",
            lua.create_function(move |_, b: u32| {
                let p = p.borrow();
                p.buf(b).map(|x| x.lines.len()).ok_or_else(|| rt(t!("panel.no_buf", id = b)))
            })?,
        )?;
    }
    {
        let p = panels.clone();
        buf.set(
            "get_data",
            lua.create_function(move |lua, (b, row): (u32, usize)| {
                let p = p.borrow();
                let x = p.buf(b).ok_or_else(|| rt(t!("panel.no_buf", id = b)))?;
                match x.lines.get(row).and_then(|l| l.data.as_ref()) {
                    Some(k) => lua.registry_value::<LuaValue>(k),
                    None => Ok(LuaValue::Nil),
                }
            })?,
        )?;
    }
    {
        let p = panels.clone();
        buf.set("delete", lua.create_function(move |_, b: u32| Ok(p.borrow_mut().buf_delete(b)))?)?;
    }
    porchr.set("buf", buf)?;

    let win = lua.create_table()?;
    {
        let (p, c) = (panels.clone(), cmds.clone());
        win.set(
            "open",
            lua.create_function(move |lua, (b, opts): (u32, Table)| {
                let name: String = opts.get::<Option<String>>("name")?.unwrap_or_default();
                let mut cfg = WinCfg::default();
                let prompt = apply_cfg(lua, &mut cfg, &opts)?.flatten();
                let enter = opts.get::<Option<bool>>("enter")?.unwrap_or(false) && cfg.focusable;
                let on_click = opts.get::<Option<Function>>("on_click")?.map(|f| lua.create_registry_value(f)).transpose()?;
                let id = p.borrow_mut().win_open(&name, b, cfg, prompt).map_err(rt)?;
                if let Some(k) = on_click {
                    if let Some(x) = p.borrow_mut().win_mut(WinName::intern(&name)) {
                        x.on_click = Some(Rc::new(k));
                    }
                }
                if enter {
                    c.borrow_mut().push(Cmd::Focus(WinName::intern(&name)));
                }
                Ok(id)
            })?,
        )?;
    }
    {
        let (p, c) = (panels.clone(), cmds.clone());
        win.set(
            "set_config",
            lua.create_function(move |lua, (w, opts): (LuaValue, Table)| {
                // 엔진 창(입력창·대화 창)은 틀만: 글은 엔진이 채운다
                if let Some(n) = engine_win(&w) {
                    let mut f = p.borrow().engine_frame(n);
                    apply_frame(lua, n, &mut f, &opts)?;
                    p.borrow_mut().set_engine_frame(n, f);
                    return Ok(());
                }
                let n = win_ref(&p.borrow(), &w)?;
                let mut cfg = p.borrow().win(n).map(|x| x.cfg.clone()).unwrap_or_default();
                let prompt = apply_cfg(lua, &mut cfg, &opts)?;
                let on_click = match opts.get::<LuaValue>("on_click")? {
                    LuaValue::Nil => None,
                    LuaValue::Boolean(false) => Some(None),
                    LuaValue::Function(f) => Some(Some(Rc::new(lua.create_registry_value(f)?))),
                    other => return Err(rt(t!("panel.bad_value", key = "on_click", value = other.type_name()))),
                };
                let mut pb = p.borrow_mut();
                let x = pb.win_mut(n).ok_or_else(|| rt(t!("panel.no_win", win = n.name())))?;
                let lost_focus = x.cfg.focusable && !cfg.focusable;
                if x.cfg.float != cfg.float {
                    x.cursor_anchor = None;
                }
                x.cfg = cfg;
                x.placed = None;
                // 글을 주지 않은 글 받는 줄은 쓰던 글·커서를 그대로 둔다 (자리·머리만 바꿀 때, 답 창의 글 받는 칸)
                let keep_text = match opts.get::<LuaValue>("prompt")? {
                    LuaValue::Table(t) => !t.contains_key("text")?,
                    _ => false,
                };
                if let Some(mut pr) = prompt {
                    if let (true, Some(new), Some(old)) = (keep_text, pr.as_mut(), x.prompt.as_ref()) {
                        new.input = old.input.clone();
                    }
                    x.prompt = pr;
                }
                if let Some(oc) = on_click {
                    x.on_click = oc;
                }
                pb.layout_dirty = true;
                if lost_focus {
                    c.borrow_mut().push(Cmd::WinGone(n));
                }
                Ok(())
            })?,
        )?;
    }
    {
        let (p, c) = (panels.clone(), cmds.clone());
        win.set(
            "close",
            lua.create_function(move |_, w: LuaValue| {
                let n = win_ref(&p.borrow(), &w)?;
                p.borrow_mut().win_close(n);
                c.borrow_mut().push(Cmd::WinGone(n));
                Ok(())
            })?,
        )?;
    }
    {
        let p = panels.clone();
        win.set("get", lua.create_function(move |_, name: String| Ok(WinName::lookup(&name).and_then(|n| p.borrow().win(n).map(|w| w.id))))?)?;
    }
    {
        let p = panels.clone();
        win.set(
            "set_cursor",
            lua.create_function(move |_, (w, row): (LuaValue, usize)| {
                let n = win_ref(&p.borrow(), &w)?;
                p.borrow_mut().set_cursor(n, row);
                Ok(())
            })?,
        )?;
    }
    {
        let p = panels.clone();
        win.set(
            "get_cursor",
            lua.create_function(move |_, w: LuaValue| {
                let pb = p.borrow();
                let n = win_ref(&pb, &w)?;
                Ok(pb.win(n).map(|x| x.cursor).unwrap_or(0))
            })?,
        )?;
    }
    {
        let p = panels.clone();
        win.set(
            "reveal",
            lua.create_function(move |_, (w, first, last): (LuaValue, usize, Option<usize>)| {
                let n = win_ref(&p.borrow(), &w)?;
                p.borrow_mut().reveal(n, first, last.unwrap_or(first));
                Ok(())
            })?,
        )?;
    }
    {
        let p = panels.clone();
        win.set(
            "get_view",
            lua.create_function(move |lua, w: LuaValue| {
                let pb = p.borrow();
                // 화면 자리 표 {row, col, width, height} (0부터, 화면 칸)
                let rect = |r: ratatui::layout::Rect| -> mlua::Result<Table> {
                    let t = lua.create_table()?;
                    t.set("row", r.y)?;
                    t.set("col", r.x)?;
                    t.set("width", r.width)?;
                    t.set("height", r.height)?;
                    Ok(t)
                };
                // 엔진 창(입력창·대화 창): 마지막으로 푼 자리와 틀 안만 (글 칸의 맨 위 줄은 엔진이 갖는다)
                if let Some(n) = engine_win(&w).filter(|n| pb.win(*n).is_none()) {
                    let (r, i) = pb.engine_rects.get(&n).copied().unwrap_or_default();
                    let t = lua.create_table()?;
                    t.set("width", i.width)?;
                    t.set("height", i.height)?;
                    t.set("floating", false)?;
                    t.set("placed", r.area() > 0)?;
                    t.set("rect", rect(r)?)?;
                    t.set("inner", rect(i)?)?;
                    return Ok(t);
                }
                let n = win_ref(&pb, &w)?;
                let x = pb.win(n);
                let v = x.map(|x| x.view).unwrap_or_default();
                let t = lua.create_table()?;
                t.set("width", v.width)?;
                t.set("height", v.height)?;
                t.set("top", v.top)?;
                // 마지막으로 푼 배치에서 떠 있는 창이었나 (`float`이거나 배치의 `float_if`), 배치에 자리가 있었나 (모르면 nil)
                t.set("floating", x.map(|x| x.floating).unwrap_or(false))?;
                t.set("placed", x.and_then(|x| x.placed))?;
                // 화면 자리(틀까지)와 틀 안: 자리가 없으면 0칸
                t.set("rect", rect(x.map(|x| x.rect).unwrap_or_default())?)?;
                t.set("inner", rect(x.map(|x| x.inner).unwrap_or_default())?)?;
                Ok(t)
            })?,
        )?;
    }
    {
        let (p, c) = (panels.clone(), cmds.clone());
        win.set(
            "focus",
            lua.create_function(move |_, w: LuaValue| {
                // 내장 창 이름도 받는다 ("input" "transcript" "permission" "board"): 그 창이 지금 없으면 대화 창 (트리에서 나갈 때)
                let builtin = match &w {
                    // 답 창(permission)도 엔진이 아는 자리 이름: 요청이 없으면 대화 창
                    LuaValue::String(s) => WinName::lookup(&s.to_string_lossy()).filter(|n| n.is_builtin() || *n == WinName::PERMISSION),
                    _ => None,
                };
                if let Some(n) = builtin.filter(|n| !n.focusable()) {
                    return Err(rt(t!("panel.win_not_focusable", win = n.name())));
                }
                let n = match builtin {
                    Some(n) => n,
                    None => win_ref(&p.borrow(), &w)?,
                };
                // 포커스를 받지 않는 Lua 창 (`focusable = false`: 머리줄·진행 줄 같은 화면 플러그인 창)도 내장 창과 같다
                if p.borrow().win(n).is_some_and(|x| !x.cfg.focusable) {
                    return Err(rt(t!("panel.win_not_focusable", win = n.name())));
                }
                c.borrow_mut().push(Cmd::Focus(n));
                Ok(())
            })?,
        )?;
    }
    {
        let (p, c) = (panels.clone(), cmds.clone());
        win.set(
            "hide",
            lua.create_function(move |_, (w, hide): (LuaValue, Option<bool>)| {
                let hide = hide.unwrap_or(true);
                // 입력창 숨기기는 입력창 켜고 끄기(`input.toggle`)와 같은 것을 바꾼다. 대화 창은 숨기지 않는다 (배치 함수가 놓지 않으면 된다)
                match engine_win(&w) {
                    Some(WinName::INPUT) => {
                        c.borrow_mut().push(Cmd::InputShown(!hide));
                        return Ok(());
                    }
                    Some(n) => return Err(rt(t!("panel.engine_win_hide", win = n.name()))),
                    None => {}
                }
                let n = win_ref(&p.borrow(), &w)?;
                let mut pb = p.borrow_mut();
                if let Some(x) = pb.win_mut(n) {
                    x.hidden = hide;
                    // 다시 보이면 자리는 다음 배치 풀기까지 모름
                    x.placed = None;
                }
                pb.layout_dirty = true;
                drop(pb);
                if hide {
                    c.borrow_mut().push(Cmd::WinGone(n));
                }
                Ok(())
            })?,
        )?;
    }
    {
        let p = panels.clone();
        win.set(
            "set_term_cursor",
            lua.create_function(move |_, (w, row, col): (LuaValue, Option<u16>, Option<u16>)| {
                let n = win_ref(&p.borrow(), &w)?;
                if let Some(x) = p.borrow_mut().win_mut(n) {
                    x.term_cursor = row.map(|r| (r, col.unwrap_or(0)));
                }
                Ok(())
            })?,
        )?;
    }
    {
        let p = panels.clone();
        win.set(
            "get_prompt",
            lua.create_function(move |_, w: LuaValue| {
                let pb = p.borrow();
                let n = win_ref(&pb, &w)?;
                Ok(pb.win(n).and_then(|x| x.prompt.as_ref()).map(|pr| pr.input.text().to_string()))
            })?,
        )?;
    }
    {
        let p = panels.clone();
        win.set(
            "set_prompt",
            lua.create_function(move |_, (w, text): (LuaValue, String)| {
                let n = win_ref(&p.borrow(), &w)?;
                if let Some(pr) = p.borrow_mut().win_mut(n).and_then(|x| x.prompt.as_mut()) {
                    pr.input.set_text(&text);
                }
                Ok(())
            })?,
        )?;
    }
    porchr.set("win", win)?;

    let layout = lua.create_table()?;
    {
        let p = panels.clone();
        layout.set(
            "set",
            lua.create_function(move |lua, f: Function| {
                let k = lua.create_registry_value(f)?;
                p.borrow_mut().set_layout_fn(k);
                Ok(())
            })?,
        )?;
    }
    {
        let p = panels.clone();
        layout.set("refresh", lua.create_function(move |_, ()| {
            let mut pb = p.borrow_mut();
            pb.layout_dirty = true;
            pb.forget_places();
            Ok(())
        })?)?;
    }
    porchr.set("layout", layout)?;

    // 글자 도우미: 엔진의 폭(한글 두 칸, 글자 모음은 한 덩어리)·감싸기 그대로
    let s = lua.create_table()?;
    s.set("width", lua.create_function(|_, t: String| Ok(crate::wrap::str_width(&t)))?)?;
    s.set("truncate", lua.create_function(|_, (t, w, tail): (String, usize, Option<String>)| Ok(crate::panel::truncate(&t, w, tail.as_deref().unwrap_or("…"))))?)?;
    s.set("pad", lua.create_function(|_, (t, w): (String, usize)| Ok(crate::panel::pad(&t, w)))?)?;
    s.set("wrap", lua.create_function(|_, (t, w): (String, usize)| Ok(crate::wrap::wrap(&t, w)))?)?;
    // 유니코드 소문자·앞뒤 빈칸 떼기 (Lua string.lower·%s는 ASCII만: 고르기 창의 대소문자 무시 거르기)
    s.set("lower", lua.create_function(|_, t: String| Ok(t.to_lowercase()))?)?;
    s.set("trim", lua.create_function(|_, t: String| Ok(t.trim().to_string()))?)?;
    // 유니코드 정규화 NFC (Finder가 만든 한글 폴더 이름은 NFD일 때가 많고 입력기는 NFC로 친다: 폴더 고르기가 이름을 맞댈 때)
    s.set(
        "nfc",
        lua.create_function(|_, t: String| {
            use unicode_normalization::UnicodeNormalization;
            Ok(t.nfc().collect::<String>())
        })?,
    )?;
    // 글자 모음(화면의 한 글자: NFD 한글·ZWJ 그림 글자도 하나)으로 나눈 목록 (찾기 줄이 보이는 첫 글자를 모음 단위로 넘긴다)
    s.set(
        "graphemes",
        lua.create_function(|_, t: String| {
            use unicode_segmentation::UnicodeSegmentation;
            Ok(t.graphemes(true).map(str::to_string).collect::<Vec<_>>())
        })?,
    )?;
    porchr.set("str", s)?;

    // Markdown: 엔진의 대화 창 Markdown으로 그린 줄 (답 창의 계획·보고). 줄마다 조각 표 `{ {글, 꾸밈 표}, … }`,
    // 꾸밈은 그릴 때의 테마로 푼 색(`fg`·`bg`: "#rrggbb"·"0"~"255"·색 이름)과 굵게 등이다. `base`(꾸밈 표)는 글 바탕 꾸밈
    let md = lua.create_table()?;
    md.set(
        "lines",
        lua.create_function(|lua, (text, width, base): (String, usize, Option<Table>)| {
            let base = base.as_ref().map(style_from).transpose()?.unwrap_or_default();
            let out = lua.create_table()?;
            for (i, line) in crate::markdown::render(&text, width.max(1), base).into_iter().enumerate() {
                let row = lua.create_table()?;
                for (k, sp) in line.spans.iter().enumerate() {
                    let c = lua.create_table()?;
                    c.set(1, sp.content.to_string())?;
                    c.set(2, style_table(lua, line.style.patch(sp.style))?)?;
                    row.set(k + 1, c)?;
                }
                out.set(i + 1, row)?;
            }
            Ok(out)
        })?,
    )?;
    porchr.set("markdown", md)?;

    // 거르기 도우미: 엔진의 슬래시 명령 거르기 그대로 (앞부분 → 가운데 → 띄엄띄엄, 같은 등급은 원래 차례). 항목은 글이나 표(`key` 칸, 기본 "text")
    let fuzzy = lua.create_table()?;
    fuzzy.set(
        "filter",
        lua.create_function(|lua, (items, query, opts): (Table, String, Option<Table>)| {
            let key = opts.map(|o| o.get::<Option<String>>("key")).transpose()?.flatten().unwrap_or_else(|| "text".into());
            let mut hits: Vec<(u8, usize, LuaValue)> = vec![];
            for (i, v) in items.sequence_values::<LuaValue>().enumerate() {
                let v = v?;
                let text = match &v {
                    LuaValue::String(s) => s.to_string_lossy(),
                    LuaValue::Table(t) => t.get::<Option<String>>(key.as_str())?.unwrap_or_default(),
                    _ => continue,
                };
                if let Some((tier, _)) = crate::complete::score(&text, &query) {
                    hits.push((tier, i, v));
                }
            }
            hits.sort_by_key(|(t, i, _)| (*t, *i));
            lua.create_sequence_from(hits.into_iter().map(|(_, _, v)| v))
        })?,
    )?;
    porchr.set("fuzzy", fuzzy)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lua_with() -> (Lua, Rc<RefCell<Panels>>) {
        let (lua, panels, _) = lua_cmds();
        (lua, panels)
    }

    type Shared = (Lua, Rc<RefCell<Panels>>, Rc<RefCell<Vec<Cmd>>>);

    fn lua_cmds() -> Shared {
        let lua = Lua::new();
        let panels = Rc::new(RefCell::new(Panels::default()));
        let cmds = Rc::new(RefCell::new(vec![]));
        let porchr = lua.create_table().unwrap();
        install(&lua, &porchr, &panels, &cmds).unwrap();
        lua.globals().set("porchr", porchr).unwrap();
        (lua, panels, cmds)
    }

    #[test]
    fn windows_open_configure_and_queue_focus() {
        let (lua, panels, cmds) = lua_cmds();
        lua.load(
            r##"
            b = porchr.buf.create()
            porchr.buf.set_lines(b, { "a", "b", "c" })
            w = porchr.win.open(b, { name = "side", border = "rounded", title = { { " 세션 ", "WinTitle" } }, padding = { 0, 1 },
              winhl = { Normal = "NormalFloat" }, cursorline = true, tab = 6 })
            f = porchr.win.open(b, { name = "pick", float = { relative = "screen", width = "60%", height = "content", anchor = "center", zindex = 60 },
              enter = true, modal = true, prompt = { text = "ab", prefix = "> ", on_submit = function(t) end } })
            same = porchr.win.get("side") == w
            porchr.win.set_cursor("side", 2)
            cur = porchr.win.get_cursor(w)
            v = porchr.win.get_view("side")
            porchr.win.set_config(w, { title = "새 제목", border = { "+", "-", "+", "|", "+", "-", "+", "|" } })
            porchr.win.set_prompt("pick", "xyz")
            pt = porchr.win.get_prompt(f)
            porchr.win.hide("side")
            porchr.win.close(f)
            "##,
        )
        .exec()
        .unwrap();
        let g = lua.globals();
        assert!(g.get::<bool>("same").unwrap());
        assert_eq!(g.get::<usize>("cur").unwrap(), 2);
        assert_eq!(g.get::<Table>("v").unwrap().get::<usize>("width").unwrap(), 0, "그리기 전에는 0");
        assert_eq!(g.get::<String>("pt").unwrap(), "xyz");
        let p = panels.borrow();
        let side = p.win(WinName::intern("side")).unwrap();
        assert!(side.hidden);
        assert_eq!(side.cfg.padding, [0, 1, 0, 1]);
        assert_eq!(side.cfg.tab, Some(6));
        assert_eq!(side.cfg.title, vec![Chunk::plain("새 제목")]);
        assert!(matches!(side.cfg.border, Border::Custom(b) if b[0] == "+" && b[3] == "|"));
        assert_eq!(side.cfg.winhl, vec![("Normal".to_string(), "NormalFloat".to_string())]);
        assert!(p.win(WinName::intern("pick")).is_none(), "닫았다");
        let got: Vec<String> = cmds.borrow().iter().map(|c| match c {
            Cmd::Focus(w) => format!("focus {}", w.name()),
            Cmd::WinGone(w) => format!("gone {}", w.name()),
            _ => "?".into(),
        }).collect();
        assert_eq!(got, ["focus pick", "gone side", "gone pick"]);
    }

    #[test]
    fn bad_window_options_are_lua_errors() {
        let (lua, _) = lua_with();
        lua.load("b = porchr.buf.create()").exec().unwrap();
        for bad in [
            "porchr.win.open(b, {})",
            "porchr.win.open(b, { name = 'input' })",
            "porchr.win.open(b, { name = 'x', border = 'dashed' })",
            "porchr.win.open(b, { name = 'x', float = { width = '200%' } })",
            "porchr.win.open(b, { name = 'x', float = { anchor = 'middle' } })",
            "porchr.win.open(b, { name = 'x', cursor = 'mine' })",
            "porchr.win.open(b, { name = 'x', padding = { 1, 2, 3 } })",
            "porchr.win.focus('nope')",
        ] {
            assert!(lua.load(bad).exec().is_err(), "{bad}");
        }
    }

    #[test]
    fn buffers_change_at_once_and_keep_data() {
        let (lua, panels) = lua_with();
        lua.load(
            r##"
            b = porchr.buf.create()
            porchr.buf.set_lines(b, { "a", { { "▾ ", "TreeFolder" }, { "~/x", { fg = "#89b4fa", bold = true } }, data = { kind = "folder", n = 3 } } })
            n = porchr.buf.line_count(b)
            d = porchr.buf.get_data(b, 1)
            none = porchr.buf.get_data(b, 0)
            porchr.buf.set_lines(b, { "z" }, { start = -1, stop = -1 })
            texts = porchr.buf.get_lines(b)
            "##,
        )
        .exec()
        .unwrap();
        let g = lua.globals();
        assert_eq!(g.get::<usize>("n").unwrap(), 2, "set_lines 뒤 바로 읽어도 맞다");
        let d: Table = g.get("d").unwrap();
        assert_eq!(d.get::<String>("kind").unwrap(), "folder");
        assert_eq!(d.get::<i64>("n").unwrap(), 3);
        assert!(g.get::<LuaValue>("none").unwrap().is_nil());
        assert_eq!(g.get::<Vec<String>>("texts").unwrap(), ["a", "▾ ~/x", "z"]);
        let p = panels.borrow();
        let line = &p.buf(1).unwrap().lines[1];
        assert_eq!(line.chunks[0].hl.as_deref(), Some("TreeFolder"));
        assert_eq!(line.chunks[1].style, Style::new().fg(ratatui::style::Color::Rgb(0x89, 0xb4, 0xfa)).add_modifier(Modifier::BOLD));
    }

    #[test]
    fn bad_lines_and_ranges_are_lua_errors() {
        let (lua, _) = lua_with();
        lua.load("b = porchr.buf.create()").exec().unwrap();
        for bad in ["porchr.buf.set_lines(b, { 3 })", "porchr.buf.set_lines(b, { { { 'x', 3 } } })", "porchr.buf.set_lines(b, {}, { start = 5 })", "porchr.buf.set_lines(99, {})", "porchr.buf.set_lines(b, { { { 'x', { fg = 'nocolor' } } } })"] {
            assert!(lua.load(bad).exec().is_err(), "{bad}");
        }
        assert!(lua.load("porchr.buf.line_count(99)").exec().is_err());
        assert!(lua.load("porchr.buf.set_lines(b, { { 'x', line_hl = 3 } })").exec().is_err(), "line_hl은 이름표 이름");
    }

    /// 줄 꾸밈 line_hl: 이름표 이름, 빈 글은 없는 것과 같다 (`cond and "X" or ""`)
    #[test]
    fn line_hl_is_a_name_and_empty_means_none() {
        let (lua, panels) = lua_with();
        lua.load(r#"b = porchr.buf.create(); porchr.buf.set_lines(b, { { "a", line_hl = "TreeCurrentLine" }, { "b", line_hl = "" }, "c" })"#).exec().unwrap();
        let p = panels.borrow();
        let hls: Vec<Option<&str>> = p.buf(1).unwrap().lines.iter().map(|l| l.line_hl.as_deref()).collect();
        assert_eq!(hls, [Some("TreeCurrentLine"), None, None]);
    }

    #[test]
    fn fuzzy_filter_keeps_engine_order() {
        let (lua, _) = lua_with();
        let r: Vec<String> = lua.load(r#"return porchr.fuzzy.filter({ "사과 apple", "바나나 banana", "체리", "apex" }, "ap")"#).eval().unwrap();
        assert_eq!(r, ["apex", "사과 apple"], "앞부분이 먼저, 그다음 가운데");
        let r: Vec<String> = lua.load(r#"return porchr.fuzzy.filter({ "abc", "xbyc" }, "bc")"#).eval().unwrap();
        assert_eq!(r, ["abc", "xbyc"], "가운데 → 띄엄띄엄");
        let n: usize = lua.load(r#"return #porchr.fuzzy.filter({ { text = "a1", id = 1 }, { text = "b2" }, { name = "a3" } }, "a")"#).eval().unwrap();
        assert_eq!(n, 1, "표는 text 칸");
        let id: i64 = lua.load(r#"return porchr.fuzzy.filter({ { name = "zz", id = 7 } }, "z", { key = "name" })[1].id"#).eval().unwrap();
        assert_eq!(id, 7, "key로 칸을 고르고 표를 그대로 돌려준다");
        let all: usize = lua.load(r#"return #porchr.fuzzy.filter({ "a", "b" }, "")"#).eval().unwrap();
        assert_eq!(all, 2, "빈 글이면 모두");
    }

    #[test]
    fn str_helpers_use_engine_width() {
        let (lua, _) = lua_with();
        let r: (usize, String, String, Vec<String>) = lua.load(r#"return porchr.str.width("한a"), porchr.str.truncate("긴 줄은 자른다", 8), porchr.str.pad("한", 4), porchr.str.wrap("가나 다라 마바", 5)"#).eval().unwrap();
        assert_eq!(r.0, 3);
        assert_eq!(r.1, "긴 줄은…");
        assert_eq!(r.2, "한  ");
        assert_eq!(r.3, ["가나", "다라", "마바"]);
    }
}
