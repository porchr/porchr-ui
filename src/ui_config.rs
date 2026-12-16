//! porchr-ui 설정: 설정 파일(`~/.config/porchr/config.toml`, `PORCHR_CONFIG`)의 `[ui]` 부분.
//! 다른 부분은 코어가 읽는다. porchr-ui는 이 파일을 읽기만 하고 만들지 않는다 (`~/.config`는 dotfiles가 관리한다).
//!
//! ```toml
//! [ui]
//! # 켤 플러그인. 설치한 플러그인 이름이거나 경로(플러그인 폴더 또는 .lua). 비워 두면 내장 키맵만 쓴다.
//! # 이 키가 없으면 설치된 기본 플러그인(porchr-nvim)을 켠다
//! plugins = ["porchr-nvim"]
//! # 화면 묶음(기본 porchr-code)에서 끌 플러그인 "<묶음>.<폴더>", 또는 묶음 이름으로 묶음 전체 (읽기 전에 알아야 해서 설정 파일에 둔다)
//! disable = ["porchr-code.theme"]
//! # 데스크톱 알림을 내는 방법 (porchr.desktop_notify: 언제·무엇을 알릴지는 화면 플러그인이 정한다):
//! # "bell"(기본, tmux 창 목록에 표시), "osc9", "osc777"(데스크톱 알림), "off"
//! notify = "bell"
//! # 어느 세션의 것을 알리나: "this"(기본, 이 UI가 보는 세션), "all"(모든 세션). 아래 종류마다 같다
//! notify_scope = "this"
//! # 알림 종류마다 켜고 끄기 (같은 notify 방법·notify_scope):
//! # 답 대기(권한 요청·질문·계획 승인·잡아 둔 글) (기본 true)
//! notify_wait = true
//! # 사용자가 보낸 글로 연 턴의 끝 (기본 true)
//! notify_turn_end = true
//! # 다른 porchr 세션이 보낸 글로 연 턴의 끝 (main이 띄운 sub의 턴 등, 기본 false)
//! notify_message_turn_end = false
//! # 흐름 넘기기로 연 턴의 끝 (기본 false)
//! notify_flow_turn_end = false
//! # 에이전트가 스스로 연 턴(백그라운드 작업이 끝났다는 알림을 받았을 때 등)의 끝은 알리지 않는다. 턴이 끝나도 백그라운드 작업이 남았으면
//! # 다 끝났을 때 한 번 알린다
//! # 입력창: "show"(기본) / "hide". 숨겨도 `input.toggle`(porchr-nvim: Space ui)로 띄운다. `porchr ui --input`이 먼저다
//! input = "show"
//! # 테마: 플러그인 폴더·사용자 themes/ 폴더의 테마 이름 (theme.rs). 화면 묶음 porchr-code가 "terminal"(기본, 터미널 색),
//! # "catppuccin-mocha", "catppuccin-latte"를 갖는다. 플러그인의 porchr.opt.theme보다 먼저다. theme.pick(porchr-nvim: Space uC)으로 미리 보며 고를 수 있다
//! theme = "terminal"
//! # 아이콘 세트: "plain"(기본, porchr-ui) / "nerd"(porchr-code가 정의한다. Nerd Font가 깔린 터미널에서, 글꼴은 터미널이 정한다) (icons.rs)
//! icons = "plain"
//! # 투명: true면 테마의 바탕색(Normal의 bg)을 칠하지 않는다 (기본 false). "all"이면 떠 있는 창의 바탕(NormalFloat의 bg)도.
//! # 창의 불투명도는 터미널이 정한다 (Ghostty background-opacity): 칠한 칸은 터미널이 투명하게 두지 않는다 (theme.rs)
//! transparent = false
//! # 대화 창 링크를 OSC 8 하이퍼링크로 (터미널이 연다. Ghostty는 마우스를 받는 동안 Cmd+Shift+클릭, 끄면 Cmd+클릭): "auto"(기본, 터미널을 본다),
//! # "always", "never" (hyperlink.rs). tmux 안에서는 tmux.conf에 `set -as terminal-features ',xterm-ghostty:hyperlinks'` 같은 줄이 있어야
//! # 바깥 터미널까지 간다. porchr-ui가 여는 링크 칸 클릭(`porchr.opt.mouselinks`, linkopen.rs)과 `gx`는 이 값과 상관없다
//! hyperlinks = "auto"
//! # 플러그인 그림(porchr.image, kitty graphics): "auto"(기본, 켤 때 터미널에 묻는다), "always"(묻지 않고 켠다), "never"(그리지 않는다:
//! # 빈 상자) (graphics.rs). tmux 안에서는 tmux.conf에 `set -g allow-passthrough on`이 있어야 바깥 터미널까지 간다
//! images = "auto"
//!
//! # 화면 배경·창 배경 (background.rs): 키는 screen(화면 배경)이나 창 이름(다른 플러그인의 창도), 값은 그림 경로(~/, 절대 경로, 상대 경로는
//! # 이 파일이 있는 폴더 기준), "none"(배경 없음), "screen"(그 창에 화면 배경이 비친다, 창에만). 플러그인이 정한 것보다 먼저다.
//! # 적지 않은 키는 플러그인이 정한다. 입력창은 아무도 정하지 않으면 비치지 않는다
//! [ui.background]
//! screen = "~/Pictures/bg.png"
//! tree = "~/Pictures/tree.png"
//! input = "none"
//! ```

use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Deserialize)]
struct File {
    #[serde(default)]
    ui: UiSection,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct UiSection {
    plugins: Option<Vec<String>>,
    disable: Option<Vec<String>>,
    notify: Option<String>,
    notify_scope: Option<String>,
    notify_wait: Option<bool>,
    notify_turn_end: Option<bool>,
    notify_message_turn_end: Option<bool>,
    notify_flow_turn_end: Option<bool>,
    input: Option<String>,
    theme: Option<String>,
    icons: Option<String>,
    transparent: Option<Flag>,
    hyperlinks: Option<Flag>,
    images: Option<Flag>,
    /// `[ui.background]`: 값은 키마다 본다 (틀린 키 하나가 `[ui]` 전체를 버리지 않게)
    background: Option<std::collections::BTreeMap<String, toml::Value>>,
}

/// 글 값이거나 bool (`hyperlinks = false`처럼 쓰기 쉬워서 받는다)
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Flag {
    Bool(bool),
    Text(String),
}

fn read(config: &Path) -> Result<UiSection> {
    let text = match std::fs::read_to_string(config) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(UiSection::default()),
        Err(e) => return Err(e).with_context(|| t!("ui_config.open_failed", path = config.display())),
    };
    let file: File = toml::from_str(&text).with_context(|| t!("ui_config.parse_failed", path = config.display()))?;
    Ok(file.ui)
}

/// `[ui] notify`, `[ui] notify_scope`, 종류마다 켜고 끄기(`notify_wait`·`notify_turn_end`·`notify_message_turn_end`·`notify_flow_turn_end`).
/// 모르는 값은 오류로 알린다 (부르는 쪽은 기본값으로 돈다)
pub fn notifier(config: &Path) -> Result<crate::sessions::Notifier> {
    use crate::sessions::{Notifier, NotifyMode, NotifyScope};
    let ui = read(config)?;
    let mode = match ui.notify.as_deref() {
        None | Some("bell") => NotifyMode::Bell,
        Some("osc9") => NotifyMode::Osc9,
        Some("osc777") => NotifyMode::Osc777,
        Some("off") => NotifyMode::Off,
        Some(other) => anyhow::bail!(t!("ui_config.bad_notify", value = other)),
    };
    let scope = match ui.notify_scope.as_deref() {
        None | Some("this") => NotifyScope::This,
        Some("all") => NotifyScope::All,
        Some(other) => anyhow::bail!(t!("ui_config.bad_notify_scope", value = other)),
    };
    Ok(Notifier {
        mode,
        scope,
        wait: ui.notify_wait.unwrap_or(true),
        turn_end: ui.notify_turn_end.unwrap_or(true),
        message_turn_end: ui.notify_message_turn_end.unwrap_or(false),
        flow_turn_end: ui.notify_flow_turn_end.unwrap_or(false),
        in_tmux: std::env::var_os("TMUX").is_some(),
    })
}

/// `[ui] input`: 입력창을 켜 두나 (없으면 None)
pub fn input_shown(config: &Path) -> Result<Option<bool>> {
    parse_input(read(config)?.input.as_deref())
}

/// "show" → true, "hide" → false (설정과 `--input`이 같이 쓴다)
pub fn parse_input(v: Option<&str>) -> Result<Option<bool>> {
    match v {
        None => Ok(None),
        Some("show") => Ok(Some(true)),
        Some("hide") => Ok(Some(false)),
        Some(other) => anyhow::bail!(t!("ui_config.bad_input", value = other)),
    }
}

/// `[ui] theme` (없으면 None)
pub fn theme(config: &Path) -> Result<Option<String>> {
    Ok(read(config)?.theme)
}

/// `[ui] icons`: 아이콘 세트 이름 (없으면 None. 세트가 있는지는 플러그인을 읽은 뒤에 본다)
pub fn icons(config: &Path) -> Result<Option<String>> {
    Ok(read(config)?.icons.filter(|v| !v.is_empty()))
}

/// `[ui] transparent`: false(없을 때도)·true·"all". 모르는 값은 오류로 알린다 (부르는 쪽은 다 칠한다)
pub fn transparent(config: &Path) -> Result<crate::theme::Transparent> {
    use crate::theme::Transparent;
    match read(config)?.transparent {
        None | Some(Flag::Bool(false)) => Ok(Transparent::Off),
        Some(Flag::Bool(true)) => Ok(Transparent::Normal),
        Some(Flag::Text(v)) if v == "all" => Ok(Transparent::All),
        Some(Flag::Text(v)) => anyhow::bail!(t!("ui_config.bad_transparent", value = v)),
    }
}

/// `[ui] images` (없으면 None). `true`·`false`는 always·never. 모르는 값은 오류로 알린다 (부르는 쪽은 auto로 돈다)
pub fn images(config: &Path) -> Result<Option<crate::graphics::Setting>> {
    use crate::graphics::Setting;
    match read(config)?.images {
        None => Ok(None),
        Some(Flag::Bool(on)) => Ok(Some(if on { Setting::Always } else { Setting::Never })),
        Some(Flag::Text(v)) => Setting::parse(&v).map(Some).ok_or_else(|| anyhow::anyhow!(t!("ui_config.bad_images", value = v))),
    }
}

/// `[ui] hyperlinks` (없으면 None). `true`·`false`는 always·never. 모르는 값은 오류로 알린다 (부르는 쪽은 auto로 돈다)
pub fn hyperlinks(config: &Path) -> Result<Option<crate::hyperlink::Mode>> {
    use crate::hyperlink::Mode;
    match read(config)?.hyperlinks {
        None => Ok(None),
        Some(Flag::Bool(on)) => Ok(Some(if on { Mode::Always } else { Mode::Never })),
        Some(Flag::Text(v)) => Mode::parse(&v).map(Some).ok_or_else(|| anyhow::anyhow!(t!("ui_config.bad_hyperlinks", value = v))),
    }
}

/// `[ui.background]`의 값 하나 (그림은 경로만: 읽기는 main.rs)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BgSetting {
    Path(PathBuf),
    Screen,
    None,
}

/// `[ui.background]`의 키마다 값, 알릴 글
pub type BgSettings = (Vec<(String, BgSetting)>, Vec<String>);

/// `[ui.background]`: 키(`screen`, 창 이름)마다 값과, 뺀 키의 알릴 글 (모르는 값은 그 키만 빼고 다른 키는 쓴다). 없으면 빈 것
pub fn background(config: &Path) -> Result<BgSettings> {
    let table = read(config)?.background.unwrap_or_default();
    let base = config.parent().unwrap_or(Path::new("."));
    let (mut out, mut bad) = (vec![], vec![]);
    for (k, v) in table {
        let screen = k == crate::background::SCREEN;
        match &v {
            toml::Value::String(s) if s == "none" => out.push((k, BgSetting::None)),
            toml::Value::String(s) if s == "screen" && screen => bad.push(t!("ui_config.bad_background_screen", value = v.to_string()).into_owned()),
            toml::Value::String(s) if s == "screen" => out.push((k, BgSetting::Screen)),
            toml::Value::String(s) if !s.is_empty() => out.push((k, BgSetting::Path(expand(s, base)))),
            _ => bad.push(t!("ui_config.bad_background", key = k, value = v.to_string()).into_owned()),
        }
    }
    Ok((out, bad))
}

/// `[ui] plugins`. 설정 파일이 없거나 키가 없으면 None (기본 플러그인을 켠다)
pub fn plugin_entries(config: &Path) -> Result<Option<Vec<String>>> {
    Ok(read(config)?.plugins)
}

/// `[ui] disable`: 화면 묶음에서 끌 플러그인 (`porchr-code.theme`) 또는 묶음 (`porchr-code`). 없으면 빈 것
pub fn disabled(config: &Path) -> Result<Vec<String>> {
    Ok(read(config)?.disable.unwrap_or_default())
}

/// 경로를 푼다. `~/`는 HOME으로, 상대 경로는 `base`(설정 파일이 있는 폴더) 기준으로
pub fn expand(p: &str, base: &Path) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    let path = PathBuf::from(p);
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ui_plugins_and_ignores_core_sections() {
        let dir = std::env::temp_dir().join(format!("porchr-uiconf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("config.toml");
        std::fs::write(&f, "[claude]\ndefault_permission_mode = \"auto\"\n\n[ui]\nplugins = [\"porchr-nvim\", \"/abs/x.lua\"]\n").unwrap();
        assert_eq!(plugin_entries(&f).unwrap(), Some(vec!["porchr-nvim".to_string(), "/abs/x.lua".to_string()]));
        std::fs::write(&f, "[ui]\nplugins = []\n").unwrap();
        assert_eq!(plugin_entries(&f).unwrap(), Some(vec![]), "빈 목록은 플러그인을 끈다");
        std::fs::write(&f, "[claude]\n").unwrap();
        assert_eq!(plugin_entries(&f).unwrap(), None, "키가 없으면 기본값");
        std::fs::write(&f, "[ui]\nplugin = []\n").unwrap();
        assert!(plugin_entries(&f).is_err(), "오타는 오류로 알린다");
        assert_eq!(plugin_entries(&dir.join("없음.toml")).unwrap(), None);
        std::fs::write(&f, "[ui]\nnotify = \"osc777\"\nnotify_scope = \"all\"\n").unwrap();
        let n = notifier(&f).unwrap();
        assert_eq!((n.mode, n.scope, n.turn_end), (crate::sessions::NotifyMode::Osc777, crate::sessions::NotifyScope::All, true), "턴 끝은 기본으로 켠다");
        std::fs::write(&f, "[ui]\nnotify_turn_end = false\n").unwrap();
        assert!(!notifier(&f).unwrap().turn_end);
        // 종류마다: 답 대기·사용자가 연 턴은 기본 켬, 다른 세션의 글·흐름 넘기기로 연 턴은 기본 끔
        let d = notifier(&dir.join("없음.toml")).unwrap();
        assert_eq!((d.wait, d.turn_end, d.message_turn_end, d.flow_turn_end), (true, true, false, false));
        std::fs::write(&f, "[ui]\nnotify_wait = false\nnotify_message_turn_end = true\nnotify_flow_turn_end = true\n").unwrap();
        let n = notifier(&f).unwrap();
        assert_eq!((n.wait, n.turn_end, n.message_turn_end, n.flow_turn_end), (false, true, true, true));
        std::fs::write(&f, "[ui]\nnotify_wait = \"no\"\n").unwrap();
        assert!(notifier(&f).is_err(), "bool이 아니면 오류");
        std::fs::write(&f, "[ui]\nnotify = \"loud\"\n").unwrap();
        assert!(notifier(&f).is_err());
        assert_eq!(notifier(&dir.join("없음.toml")).unwrap().mode, crate::sessions::NotifyMode::Bell, "기본은 벨");
        std::fs::write(&f, "[ui]\ninput = \"hide\"\n").unwrap();
        assert_eq!(input_shown(&f).unwrap(), Some(false));
        std::fs::write(&f, "[ui]\ninput = \"off\"\n").unwrap();
        assert!(input_shown(&f).is_err());
        assert_eq!(input_shown(&dir.join("없음.toml")).unwrap(), None);
        std::fs::write(&f, "[ui]\ntheme = \"catppuccin-latte\"\nicons = \"nerd\"\n").unwrap();
        assert_eq!((theme(&f).unwrap().as_deref(), icons(&f).unwrap().as_deref()), (Some("catppuccin-latte"), Some("nerd")));
        // 아이콘 세트 이름은 무엇이든 (플러그인이 정의한 세트: 있는지는 플러그인을 읽은 뒤에 본다)
        std::fs::write(&f, "[ui]\nicons = \"emoji\"\ndisable = [\"porchr-code.theme\"]\n").unwrap();
        assert_eq!(icons(&f).unwrap().as_deref(), Some("emoji"));
        assert_eq!(disabled(&f).unwrap(), vec!["porchr-code.theme".to_string()]);
        assert!(disabled(&dir.join("없음.toml")).unwrap().is_empty());
        assert_eq!((theme(&dir.join("없음.toml")).unwrap(), icons(&dir.join("없음.toml")).unwrap()), (None, None));
        use crate::hyperlink::Mode;
        for (v, want) in [("\"never\"", Some(Mode::Never)), ("\"always\"", Some(Mode::Always)), ("false", Some(Mode::Never)), ("true", Some(Mode::Always))] {
            std::fs::write(&f, format!("[ui]\nhyperlinks = {v}\n")).unwrap();
            assert_eq!(hyperlinks(&f).unwrap(), want, "{v}");
            assert_eq!(theme(&f).unwrap(), None, "bool로 써도 [ui]의 다른 설정을 버리지 않는다");
        }
        use crate::graphics::Setting;
        for (v, want) in [("\"auto\"", Some(Setting::Auto)), ("\"never\"", Some(Setting::Never)), ("\"always\"", Some(Setting::Always)), ("false", Some(Setting::Never)), ("true", Some(Setting::Always))] {
            std::fs::write(&f, format!("[ui]\nimages = {v}\n")).unwrap();
            assert_eq!(images(&f).unwrap(), want, "{v}");
        }
        std::fs::write(&f, "[ui]\nimages = \"kitty\"\n").unwrap();
        assert!(images(&f).is_err(), "모르는 값");
        assert_eq!(images(&dir.join("없음.toml")).unwrap(), None);
        std::fs::write(&f, "[ui]\nhyperlinks = \"on\"\n").unwrap();
        assert!(hyperlinks(&f).is_err());
        assert_eq!(hyperlinks(&dir.join("없음.toml")).unwrap(), None);
        use crate::theme::Transparent;
        for (v, want) in [("false", Transparent::Off), ("true", Transparent::Normal), ("\"all\"", Transparent::All)] {
            std::fs::write(&f, format!("[ui]\ntransparent = {v}\n")).unwrap();
            assert_eq!(transparent(&f).unwrap(), want, "{v}");
        }
        std::fs::write(&f, "[ui]\ntransparent = \"float\"\n").unwrap();
        assert!(transparent(&f).is_err(), "모르는 값은 오류로 알린다");
        assert_eq!(transparent(&dir.join("없음.toml")).unwrap(), Transparent::Off, "없으면 다 칠한다");
        // [ui.background]: 경로(~/, 절대, 상대는 설정 파일 폴더 기준)·none·screen. 틀린 값은 그 키만 빼고 알린다 ([ui]의 다른 설정은 그대로)
        std::fs::write(&f, "[ui]\ntheme = \"x\"\n[ui.background]\nscreen = \"bg.png\"\ntree = \"/abs/t.png\"\ninput = \"screen\"\nside = \"none\"\nnotify = 3\nfooter = \"\"\n").unwrap();
        let (got, bad) = background(&f).unwrap();
        assert_eq!(
            got,
            vec![
                ("input".to_string(), BgSetting::Screen),
                ("screen".to_string(), BgSetting::Path(dir.join("bg.png"))),
                ("side".to_string(), BgSetting::None),
                ("tree".to_string(), BgSetting::Path(PathBuf::from("/abs/t.png"))),
            ]
        );
        assert_eq!(bad.len(), 2, "{bad:?}");
        assert!(bad.iter().any(|b| b.contains("notify") && b.contains('3')), "{bad:?}");
        assert_eq!(theme(&f).unwrap().as_deref(), Some("x"), "틀린 배경 값이 [ui]의 다른 설정을 버리지 않는다");
        std::fs::write(&f, "[ui.background]\nscreen = \"screen\"\n").unwrap();
        let (got, bad) = background(&f).unwrap();
        assert!(got.is_empty() && bad.len() == 1, "화면 배경에 screen은 틀렸다: {bad:?}");
        assert_eq!(background(&dir.join("없음.toml")).unwrap(), (vec![], vec![]));
        assert_eq!(expand("nvim/init.lua", &dir), dir.join("nvim/init.lua"));
        assert_eq!(expand("/abs/x.lua", &dir), PathBuf::from("/abs/x.lua"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
