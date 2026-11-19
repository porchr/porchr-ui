//! 플러그인 API 3의 패널 쪽 Lua 함수 (로드맵 UP-2a2, ADR-0039): `porchr.buf`·`porchr.str`. 저장소는 panel.rs.
//! 이 함수들은 저장소를 바로 바꾼다 (그래서 Lua가 바로 읽어도 맞다). UI 상태를 바꾸는 일은 plugin.rs의 `Cmd`로 쌓는다.

use crate::panel::{Chunk, PLine, Panels};
use mlua::{Lua, Table, Value as LuaValue};
use ratatui::style::{Modifier, Style};
use std::cell::RefCell;
use std::rc::Rc;

fn rt(msg: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(msg.into())
}

/// `{ fg, bg, bold, italic, underline, strikethrough, reverse, dim }` → 꾸밈. 모르는 칸은 보지 않고 넘긴다 (뒤 판에서 더할 수 있게)
pub fn style_from(t: &Table) -> mlua::Result<Style> {
    let mut st = Style::new();
    for (key, set) in [("fg", true), ("bg", false)] {
        if let Some(c) = t.get::<Option<String>>(key)? {
            let col = crate::theme::color(&c).map_err(|e| rt(t!("panel.bad_color", key = key, error = e)))?;
            st = if set { st.fg(col) } else { st.bg(col) };
        }
    }
    for (key, m) in [
        ("bold", Modifier::BOLD),
        ("italic", Modifier::ITALIC),
        ("underline", Modifier::UNDERLINED),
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

/// 조각 하나: `"글"` 또는 `{ "글", "이름표" | 꾸밈 표 }`
pub fn chunk_from(v: LuaValue) -> mlua::Result<Chunk> {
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
            Ok(c)
        }
        other => Err(rt(t!("panel.bad_chunk", kind = other.type_name()))),
    }
}

/// 줄 하나: `"글"` 또는 `{ 조각, …, data = 값 }`
fn line_from(lua: &Lua, v: LuaValue) -> mlua::Result<PLine> {
    match v {
        LuaValue::String(s) => Ok(PLine { chunks: vec![Chunk::plain(s.to_string_lossy())], data: None }),
        LuaValue::Table(t) => {
            let chunks = t.clone().sequence_values::<LuaValue>().map(|c| chunk_from(c?)).collect::<mlua::Result<_>>()?;
            let data = match t.get::<LuaValue>("data")? {
                LuaValue::Nil => None,
                d => Some(lua.create_registry_value(d)?),
            };
            Ok(PLine { chunks, data })
        }
        other => Err(rt(t!("panel.bad_line", kind = other.type_name()))),
    }
}

pub fn install(lua: &Lua, porchr: &Table, panels: &Rc<RefCell<Panels>>) -> mlua::Result<()> {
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

    // 글자 도우미: 엔진의 폭(한글 두 칸, 글자 모음은 한 덩어리)·감싸기 그대로
    let s = lua.create_table()?;
    s.set("width", lua.create_function(|_, t: String| Ok(crate::wrap::str_width(&t)))?)?;
    s.set("truncate", lua.create_function(|_, (t, w, tail): (String, usize, Option<String>)| Ok(crate::panel::truncate(&t, w, tail.as_deref().unwrap_or("…"))))?)?;
    s.set("pad", lua.create_function(|_, (t, w): (String, usize)| Ok(crate::panel::pad(&t, w)))?)?;
    s.set("wrap", lua.create_function(|_, (t, w): (String, usize)| Ok(crate::wrap::wrap(&t, w)))?)?;
    porchr.set("str", s)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lua_with() -> (Lua, Rc<RefCell<Panels>>) {
        let lua = Lua::new();
        let panels = Rc::new(RefCell::new(Panels::default()));
        let porchr = lua.create_table().unwrap();
        install(&lua, &porchr, &panels).unwrap();
        lua.globals().set("porchr", porchr).unwrap();
        (lua, panels)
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
