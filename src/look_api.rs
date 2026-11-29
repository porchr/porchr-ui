//! 플러그인 API 3의 모양 쪽 Lua 함수: 이름표 `porchr.hl`, 테마 `porchr.theme`, 아이콘 세트 `porchr.icons`. 이름표는 theme.rs가 갖는다
//! (스레드마다 하나, 그릴 때 테마와 같이 푼다). 읽는 동안 정한 이름표는 그 플러그인이 고장 나면 되돌린다 (plugin.rs `load_each`).

use crate::panel::Panels;
use crate::panel_api::style_from;
use crate::plugin::Cmd;
use crate::theme::HlDef;
use mlua::{Lua, Table, Value as LuaValue};
use std::cell::RefCell;
use std::rc::Rc;
use ratatui::style::{Color, Modifier, Style};

fn rt(msg: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(msg.into())
}

/// `porchr.hl.set`의 정의 표 → (정의, default). 꾸밈 칸은 조각의 꾸밈 표와 같다 (`style_from`) + `link`·`default`
fn hl_def_from(t: &Table) -> mlua::Result<(HlDef, bool)> {
    let style = style_from(t)?;
    let link = t.get::<Option<String>>("link")?;
    let default = t.get::<Option<bool>>("default")?.unwrap_or(false);
    Ok((HlDef { link, style }, default))
}

/// 색 → 테마 파일·꾸밈 표에 다시 쓸 수 있는 글 (`#rrggbb`, 0~255, ANSI 이름, `none`)
fn color_str(c: Color) -> String {
    match c {
        Color::Reset => "none".into(),
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Indexed(n) => n.to_string(),
        other => other.to_string().to_lowercase(),
    }
}

/// 푼 스타일 → 표 (`porchr.hl.get`)
fn style_table(lua: &Lua, st: Style, link: Option<String>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    for (k, c) in [("fg", st.fg), ("bg", st.bg), ("sp", st.underline_color)] {
        if let Some(c) = c {
            t.set(k, color_str(c))?;
        }
    }
    for (k, m) in [
        ("bold", Modifier::BOLD),
        ("italic", Modifier::ITALIC),
        ("underline", Modifier::UNDERLINED),
        ("strikethrough", Modifier::CROSSED_OUT),
        ("reverse", Modifier::REVERSED),
        ("dim", Modifier::DIM),
    ] {
        if st.add_modifier.contains(m) {
            t.set(k, true)?;
        }
    }
    if let Some(l) = link {
        t.set("link", l)?;
    }
    Ok(t)
}

pub fn install(lua: &Lua, porchr: &Table, panels: &Rc<RefCell<Panels>>, cmds: &Rc<RefCell<Vec<Cmd>>>) -> mlua::Result<()> {
    // 이름표: set(name, { fg, bg, sp, bold, italic, underline, undercurl, strikethrough, reverse, dim, link, default }), get(name), list()
    let hl = lua.create_table()?;
    hl.set(
        "set",
        lua.create_function(|_, (name, spec, opts): (String, Table, Option<Table>)| {
            let (def, mut default) = hl_def_from(&spec)?;
            if let Some(o) = opts {
                default |= o.get::<Option<bool>>("default")?.unwrap_or(false);
            }
            crate::theme::plugin_set(&name, def, default).map_err(rt)
        })?,
    )?;
    hl.set(
        "get",
        lua.create_function(|lua, name: String| match crate::theme::lookup(&name) {
            Some((def, st)) => Ok(LuaValue::Table(style_table(lua, st, def.link)?)),
            None => Ok(LuaValue::Table(lua.create_table()?)),
        })?,
    )?;
    hl.set("list", lua.create_function(|lua, ()| lua.create_sequence_from(crate::theme::names()))?)?;
    porchr.set("hl", hl)?;

    // 테마: list() → { {name, background, desc, source}, … } (고르기 창 차례. 플러그인을 다 읽은 뒤에 찬다: 읽는 동안은 빈 표),
    // set(name): 이 porchr-ui가 꺼질 때까지 그 테마로. 읽는 동안이면 기본 테마(`porchr.opt.theme`)를 놓는다
    let theme = lua.create_table()?;
    theme.set(
        "list",
        lua.create_function(|lua, ()| match lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_themes")? {
            LuaValue::Nil => Ok(LuaValue::Table(lua.create_table()?)),
            v => Ok(v),
        })?,
    )?;
    {
        let (panels, cmds) = (panels.clone(), cmds.clone());
        theme.set(
            "set",
            lua.create_function(move |lua, name: String| {
                if panels.borrow().loading.is_some() {
                    return lua.globals().get::<Table>("porchr")?.get::<Table>("opt")?.set("theme", name);
                }
                let known = match lua.globals().get::<Table>("porchr")?.get::<LuaValue>("_themes")? {
                    LuaValue::Table(t) => t.sequence_values::<Table>().any(|e| e.ok().and_then(|e| e.get::<String>("name").ok()).as_deref() == Some(name.as_str())),
                    _ => false,
                };
                if !known {
                    return Err(rt(t!("look.no_theme", name = name)));
                }
                cmds.borrow_mut().push(Cmd::Theme(name));
                Ok(())
            })?,
        )?;
    }
    porchr.set("theme", theme)?;

    // 아이콘 세트: set(name, { 아이콘 이름 = 글리프, … }): 세트를 정의한다 (같은 이름이면 더한다). 쓰는 세트는 [ui] icons >
    // porchr.opt.icons > plain (porchr-ui가 플러그인을 다 읽은 뒤 고른다). 이름은 icons.rs (SessionIdle … , ToolKindRead … ToolKindOther)
    let icons = lua.create_table()?;
    icons.set(
        "set",
        lua.create_function(|_, (name, glyphs): (String, Table)| {
            let list = glyphs.pairs::<String, String>().collect::<mlua::Result<Vec<_>>>()?;
            crate::icons::define(&name, list).map_err(rt)
        })?,
    )?;
    // get(name, 기본값?): 지금 세트의 글리프. 세트에 없으면 엔진 아이콘은 plain 글리프, 부품 아이콘은 기본값(없으면 "")
    icons.set("get", lua.create_function(|_, (name, def): (String, Option<String>)| Ok(crate::icons::get_named(&name).map(String::from).or(def).unwrap_or_default()))?)?;
    porchr.set("icons", icons)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lua() -> Lua {
        let lua = Lua::new();
        let p = lua.create_table().unwrap();
        install(&lua, &p, &Default::default(), &Default::default()).unwrap();
        lua.globals().set("porchr", p).unwrap();
        lua
    }

    #[test]
    fn hl_set_get_list_and_default() {
        crate::theme::reset_plugin_hls();
        let lua = lua();
        lua.load(r##"
            porchr.hl.set("PanelTitle", { fg = "#ff0000", bold = true })
            porchr.hl.set("PanelTitle", { fg = "#00ff00", default = true })   -- 이미 정했다: 건드리지 않는다
            porchr.hl.set("PanelDim", { link = "Dim", italic = true }, { default = true })
        "##).exec().unwrap();
        assert_eq!(crate::theme::hl_name("PanelTitle"), Style::new().fg(Color::Rgb(255, 0, 0)).add_modifier(Modifier::BOLD));
        let dim = crate::theme::hl_name("PanelDim");
        assert_eq!(dim, crate::theme::hl(crate::theme::Hl::Dim).add_modifier(Modifier::ITALIC), "link + 더한 꾸밈");
        let got: Table = lua.load(r#"return porchr.hl.get("PanelTitle")"#).eval().unwrap();
        assert_eq!(got.get::<String>("fg").unwrap(), "#ff0000");
        assert!(got.get::<bool>("bold").unwrap());
        let got: Table = lua.load(r#"return porchr.hl.get("PanelDim")"#).eval().unwrap();
        assert_eq!(got.get::<String>("link").unwrap(), "Dim");
        let list: Vec<String> = lua.load("return porchr.hl.list()").eval().unwrap();
        assert!(list.contains(&"PanelTitle".into()) && list.contains(&"Normal".into()) && list.windows(2).all(|w| w[0] <= w[1]), "{list:?}");
        let empty: Table = lua.load(r#"return porchr.hl.get("Nope")"#).eval().unwrap();
        assert_eq!(empty.len().unwrap(), 0);
        // 이름표 이름이 아니면 Lua 오류
        for bad in [r#"porchr.hl.set("lower", {})"#, r#"porchr.hl.set("X-y", {})"#, r#"porchr.hl.set("Ok2", { link = "nope" })"#, r#"porchr.hl.set("Ok3", { fg = "파랑" })"#] {
            assert!(lua.load(bad).exec().is_err(), "{bad}");
        }
        crate::theme::reset_plugin_hls();
    }

    /// porchr-code theme 플러그인의 nerd 세트는 porchr-ui 안에 있던 때의 nerd 표와 같다 (`fixtures/icons-snapshot.tsv`)
    #[test]
    fn code_theme_plugin_defines_the_old_nerd_set() {
        let lua = lua();
        let p: Table = lua.globals().get("porchr").unwrap();
        p.set("opt", lua.create_table().unwrap()).unwrap();
        // 배경 그림 옵션은 처음 화면 크기를 받을 때 놓는다 (on_ui): 이 시험은 아이콘·이름표만 보니 고리는 비워 둔다
        p.set("on_ui", lua.create_function(|_, _: mlua::MultiValue| Ok(())).unwrap()).unwrap();
        let init = crate::theme::code_theme_dir().parent().unwrap().join("init.lua");
        lua.load(std::fs::read_to_string(&init).unwrap()).exec().unwrap();
        let opt: Table = p.get("opt").unwrap();
        assert_eq!(opt.get::<String>("theme").unwrap(), "terminal", "기본 테마를 놓는다");
        let snap = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/icons-snapshot.tsv")).unwrap();
        for l in snap.lines() {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(crate::icons::glyph_in("nerd", f[0]), Some(f[2]), "{}", f[0]);
        }
        assert_eq!(snap.lines().count(), 44);
    }

    #[test]
    fn icons_set_from_lua() {
        let lua = lua();
        lua.load(r#"porchr.icons.set("lua-set", { ToolDone = "d", ToolKindRead = "r" })"#).exec().unwrap();
        assert_eq!(crate::icons::glyph_in("lua-set", "ToolDone"), Some("d"));
        assert!(lua.load(r#"porchr.icons.set("lua-set", { nope = "x" })"#).exec().is_err(), "이름 꼴이 아니다");
        // 부품 아이콘 이름: get(이름, 기본값)
        lua.load(r#"porchr.icons.set("lua-set", { TreeThing = "t" })"#).exec().unwrap();
        assert!(crate::icons::set_active("lua-set"));
        assert_eq!(lua.load(r#"return porchr.icons.get("TreeThing", "x") .. porchr.icons.get("Other", "y") .. porchr.icons.get("ToolDone") .. porchr.icons.get("Plan") .. porchr.icons.get("Nope")"#).eval::<String>().unwrap(), "tyd☰");
        crate::icons::set_active("plain");
        assert!(lua.load(r#"porchr.icons.set("lua-set", { Mail = "두칸" })"#).exec().is_err());
    }

    #[test]
    fn plugin_set_beats_theme_and_theme_beats_plugin_default() {
        crate::theme::reset_plugin_hls();
        let (t, w) = crate::theme::Theme::parse("t", "[hl]\nPanelA = { fg = \"blue\" }\nPanelB = { fg = \"blue\" }\nSearch = { fg = \"blue\" }\n").unwrap();
        assert!(w.is_empty(), "테마 파일은 플러그인 이름표도 적는다: {w:?}");
        crate::theme::set_current(std::sync::Arc::new(t));
        crate::theme::plugin_set("PanelA", HlDef { link: None, style: Style::new().fg(Color::Red) }, true).unwrap();
        crate::theme::plugin_set("PanelB", HlDef { link: None, style: Style::new().fg(Color::Red) }, false).unwrap();
        crate::theme::plugin_set("PanelC", HlDef { link: None, style: Style::new().fg(Color::Red) }, true).unwrap();
        crate::theme::plugin_set("Search", HlDef { link: None, style: Style::new().fg(Color::Green) }, false).unwrap();
        assert_eq!(crate::theme::hl_name("PanelA").fg, Some(Color::Blue), "테마 파일이 플러그인 기본값을 이긴다");
        assert_eq!(crate::theme::hl_name("PanelB").fg, Some(Color::Red), "플러그인이 정한 것이 테마 파일을 이긴다");
        assert_eq!(crate::theme::hl_name("PanelC").fg, Some(Color::Red), "테마가 적지 않은 것은 플러그인 기본값");
        assert_eq!(crate::theme::hl(crate::theme::Hl::Search).fg, Some(Color::Green), "엔진 이름표도 바꾼다 (사용자 init.lua)");
        crate::theme::plugin_set("Dim", HlDef { link: None, style: Style::new().fg(Color::Red) }, true).unwrap();
        assert_ne!(crate::theme::hl(crate::theme::Hl::Dim).fg, Some(Color::Red), "default는 엔진 기본값이 있는 이름표를 덮지 않는다");
        crate::theme::reset_plugin_hls();
        crate::theme::set_current(crate::theme::test_terminal());
    }

    #[test]
    fn a_broken_plugin_rolls_back_its_highlights() {
        crate::theme::reset_plugin_hls();
        let red = HlDef { link: None, style: Style::new().fg(Color::Red) };
        let green = HlDef { link: None, style: Style::new().fg(Color::Green) };
        crate::theme::plugin_begin(Some(0));
        crate::theme::plugin_set("PanelA", red.clone(), false).unwrap();
        crate::theme::plugin_begin(Some(1));
        crate::theme::plugin_set("PanelA", green.clone(), false).unwrap();
        crate::theme::plugin_set("PanelB", green.clone(), true).unwrap();
        assert_eq!(crate::theme::hl_name("PanelA").fg, Some(Color::Green));
        crate::theme::plugin_drop(1);
        crate::theme::plugin_begin(None);
        assert_eq!(crate::theme::hl_name("PanelA").fg, Some(Color::Red), "덮은 앞 플러그인의 것을 되살린다");
        assert_eq!(crate::theme::hl_name("PanelB"), Style::new(), "고장 난 플러그인의 기본값은 지운다");
        crate::theme::reset_plugin_hls();
    }
}
