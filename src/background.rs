//! 화면 배경과 창 배경: 화면에 한 칸, 창마다 한 칸. 창 배경이 그 창의 자리를 덮고, 나머지(화면 배경이 비치는 창, 테두리, 창 사이 빈 줄)에는
//! 화면 배경 한 장이 이어진다. 엔진에 모드는 없다: 화면 전체는 화면 배경만, 트리만 따로는 화면 배경 + `tree` 창 배경이다.
//! 트리·보드는 엔진이 아니라 화면 플러그인의 창이라 엔진이 이름으로 박지 않는다 (다른 화면 플러그인, 다른 플러그인이 더한 창에도 같은 규칙).
//!
//! - **칸의 값 (`Value`):** 그림 (`fit`, 창 배경이면 `border` = 테두리까지 덮나) / `Screen` (화면 배경이 비친다, 창 칸에서만) / `None` (배경 없음)
//! - **차례:** 설정 파일 `[ui.background]`(`set_config`, 켤 때와 `porchr.reload()` 때 읽는다) > 플러그인(`porchr.image.background`, image_api.rs의
//!   저장소에 둔다) > 기본값. 기본값: 화면 배경은 없고, 창은 화면 배경이 비친다. 다만 입력창과 떠 있는 창은 비치지 않는다 (치는 글·뜬 창의 글이
//!   그림 위에서 읽히게. 그 창 자리는 화면 배경에서 빠진다)
//! - **그리기 (view.rs `stamp_backgrounds`·`stamp_drawn_bg`):** 글 아래 그림과 같은 길 (바로 놓기, tmux 안 닻 상대 놓기)이라 그 길을 그릴 수
//!   있을 때만. 붙은 창은 다 그린 뒤 한 번에, 떠 있는 창(과 떠 있는 창 위에 다시 그린 답 창)은 그 창을 그린 뒤에 한 층 위에 적는다 (뒤에 뜬 창이
//!   덮은 칸은 빠진다). 화면 배경의 조각들은 놓기 하나로 합친다. 상자 한 변 297칸 한도는 자리 글자에만 걸려 배경에는 없다
//! - **z (`z_for`):** 그 자리 바탕 이름표(붙은 창 `Normal`, 떠 있는 창 `NormalFloat`)를 테마가 칠하면 모든 칸에 바탕색이 있어 그 밑에서는
//!   그림이 가려지니 바탕색 위·글 밑, 칠하지 않으면(`[ui] transparent`, 바탕 없는 테마) 바탕색이 있는 칸(고른 줄·찾기 칠하기·사용자 글 바탕) 밑.
//!   둘 다 플러그인이 `z < 0`으로 놓은 다른 그림보다 밑이다

use crate::graphics::{Fit, Picture};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// 화면 배경 칸의 이름 (설정 파일 키, `porchr.image.background`의 첫 인자)
pub const SCREEN: &str = "screen";

/// 테마가 바탕을 칠할 때의 z: 바탕색 위·글 밑 (kitty: -1073741824보다 작으면 바탕색이 있는 칸 밑이다)
pub const Z_OVER_CELL_BG: i32 = -1_073_741_824;
/// 칠하지 않을 때의 z: 바탕색이 있는 칸 밑 (플러그인이 그 밑에 놓은 그림보다도 밑)
pub const Z_UNDER_CELL_BG: i32 = -2_000_000_000;

/// 화면 배경 놓기의 번호 (플러그인 놓기 번호는 1부터 커진다: 겹치지 않는 높은 자리. 터미널 놓기 번호에는 아래 24비트가 들어간다)
pub const SCREEN_KEY: u64 = 0x00FF_FFFF;
/// 창 배경 놓기 번호의 시작 (창 이름마다 하나, `win_key`)
const WIN_KEY_BASE: u64 = 0x00FF_0000;

/// 한 칸의 값
#[derive(Debug, Clone)]
pub enum Value {
    /// 그림. `border`: 창 배경이면 테두리까지 덮나 (false면 틀 안 글 칸만, 테두리에는 화면 배경이 비친다)
    Image { pic: Arc<Picture>, fit: Fit, border: bool },
    /// 화면 배경이 비친다 (창 칸에서만)
    Screen,
    /// 배경 없음 (화면 배경도 비치지 않는다)
    None,
}

impl Value {
    /// 글 값 `"screen"`·`"none"` (그림 경로·번호가 아닌 것)
    pub fn word(s: &str) -> Option<Value> {
        match s {
            "screen" => Some(Value::Screen),
            "none" => Some(Value::None),
            _ => None,
        }
    }

    pub fn pic(&self) -> Option<&Arc<Picture>> {
        match self {
            Value::Image { pic, .. } => Some(pic),
            _ => None,
        }
    }
}

/// 플러그인이 정한 칸 하나 (`owner`: 정한 플러그인, 읽다가 오류가 나면 그 플러그인 것을 지운다)
#[derive(Debug, Clone)]
pub struct Slot {
    pub value: Value,
    pub owner: Option<usize>,
}

/// 플러그인이 정한 칸들: 키는 `"screen"`이나 창 이름 (아직 열리지 않은 창이어도 된다)
pub type Slots = BTreeMap<String, Slot>;

thread_local! {
    /// 설정 파일 `[ui.background]` (그림은 읽어 둔다). 테마처럼 그리는 스레드의 것 (시험은 스레드마다 따로)
    static CONFIG: std::cell::RefCell<Option<Arc<BTreeMap<String, Value>>>> = const { std::cell::RefCell::new(None) };
}

pub fn set_config(map: BTreeMap<String, Value>) {
    CONFIG.with(|c| *c.borrow_mut() = (!map.is_empty()).then(|| Arc::new(map)));
}

pub fn config() -> Option<Arc<BTreeMap<String, Value>>> {
    CONFIG.with(|c| c.borrow().clone())
}

/// 이 프레임의 배경 (설정 파일 > 플러그인 > 기본값)
pub struct Pick<'a> {
    config: Option<Arc<BTreeMap<String, Value>>>,
    plugin: &'a Slots,
}

impl<'a> Pick<'a> {
    pub fn new(plugin: &'a Slots) -> Pick<'a> {
        Pick { config: config(), plugin }
    }

    /// 아무 배경도 정하지 않았다 (그릴 것이 없다)
    pub fn is_empty(&self) -> bool {
        self.config.is_none() && self.plugin.is_empty()
    }

    fn get(&self, key: &str) -> Option<&Value> {
        self.config.as_deref().and_then(|c| c.get(key)).or_else(|| self.plugin.get(key).map(|s| &s.value))
    }

    /// 화면 배경 그림
    pub fn screen(&self) -> Option<(Arc<Picture>, Fit)> {
        match self.get(SCREEN)? {
            Value::Image { pic, fit, .. } => Some((pic.clone(), *fit)),
            _ => None,
        }
    }

    /// 창 하나의 값 (정한 것이 없으면 기본값: 입력창·떠 있는 창은 `None`, 다른 창은 `Screen`)
    pub fn window(&self, name: &str, floating: bool) -> Value {
        match self.get(name) {
            Some(v) => v.clone(),
            None if floating || name == crate::wins::WinName::INPUT.name() => Value::None,
            None => Value::Screen,
        }
    }

    /// 설정 파일 그림의 번호 (플러그인이 쥔 그림과 같이 터미널에 남긴다)
    pub fn config_uids(&self) -> Vec<u64> {
        self.config.as_deref().map(|c| c.values().filter_map(|v| v.pic().map(|p| p.uid)).collect()).unwrap_or_default()
    }
}

/// 배경의 z: 그 자리 바탕 이름표를 테마가 칠하나로 (모듈 설명)
pub fn z_for(h: crate::theme::Hl) -> i32 {
    let painted = crate::theme::hl(h).bg.is_some_and(|c| c != ratatui::style::Color::Reset);
    if painted {
        Z_OVER_CELL_BG
    } else {
        Z_UNDER_CELL_BG
    }
}

/// 붙은 창 자리의 z (`Normal`)
pub fn z() -> i32 {
    z_for(crate::theme::Hl::Normal)
}

/// 창 배경 놓기 번호: 창 이름마다 하나, 프로세스 안에서 그대로 (프레임마다 같은 번호라 터미널 놓기를 다시 내지 않는다)
pub fn win_key(name: &str) -> u64 {
    static KEYS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut keys = KEYS.lock().unwrap_or_else(|e| e.into_inner());
    let i = match keys.iter().position(|k| k == name) {
        Some(i) => i,
        None => {
            keys.push(name.to_string());
            keys.len() - 1
        }
    };
    WIN_KEY_BASE + (i as u64 % 0xFFFF)
}

/// 떠 있는 창 자리에 비치는 화면 배경 조각의 놓기 번호: 그 자리는 `NormalFloat` 바탕이라 z가 화면 배경 놓기와 다를 수 있어 창마다 따로
pub fn float_screen_key(name: &str) -> u64 {
    win_key(&format!("\u{1}{name}"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn pic(uid: u64) -> Arc<Picture> {
        Arc::new(Picture { uid, path: format!("/p/{uid}.png"), width: 16, height: 8, frames: vec![] })
    }

    fn slot(value: Value) -> Slot {
        Slot { value, owner: None }
    }

    /// 설정 파일 > 플러그인 > 기본값. 기본값은 입력창·떠 있는 창만 비치지 않는다
    #[test]
    fn config_wins_over_plugin_then_defaults() {
        set_config(BTreeMap::new());
        let mut plugin = Slots::new();
        let p = Pick::new(&plugin);
        assert!(p.is_empty());
        assert!(p.screen().is_none());
        assert!(matches!(p.window("tree", false), Value::Screen));
        assert!(matches!(p.window("input", false), Value::None), "입력창은 기본으로 비치지 않는다");
        assert!(matches!(p.window("notify", true), Value::None), "떠 있는 창도");
        plugin.insert(SCREEN.into(), slot(Value::Image { pic: pic(1), fit: Fit::Cover, border: true }));
        plugin.insert("tree".into(), slot(Value::Image { pic: pic(2), fit: Fit::Cover, border: true }));
        plugin.insert("input".into(), slot(Value::Screen));
        let p = Pick::new(&plugin);
        assert_eq!(p.screen().map(|(p, _)| p.uid), Some(1));
        assert_eq!(p.window("tree", false).pic().map(|p| p.uid), Some(2));
        assert!(matches!(p.window("input", false), Value::Screen));
        // 설정 파일이 이긴다 (적지 않은 키는 플러그인 것)
        let mut cfg = BTreeMap::new();
        cfg.insert(SCREEN.to_string(), Value::None);
        cfg.insert("input".to_string(), Value::None);
        cfg.insert("board".to_string(), Value::Image { pic: pic(3), fit: Fit::Cover, border: true });
        set_config(cfg);
        let p = Pick::new(&plugin);
        assert!(p.screen().is_none(), "설정 screen = none");
        assert!(matches!(p.window("input", false), Value::None));
        assert_eq!(p.window("tree", false).pic().map(|p| p.uid), Some(2), "설정에 없는 키는 플러그인 것");
        assert_eq!(p.window("board", false).pic().map(|p| p.uid), Some(3));
        assert_eq!(p.config_uids(), vec![3]);
        set_config(BTreeMap::new());
        assert!(config().is_none(), "빈 설정은 없는 것과 같다");
    }

    #[test]
    fn window_keys_are_stable_and_apart_from_screen() {
        let a = win_key("tree-key-test");
        assert_eq!(win_key("tree-key-test"), a);
        assert_ne!(win_key("board-key-test"), a);
        assert!((WIN_KEY_BASE..SCREEN_KEY).contains(&a));
    }
}
