//! porchr-ui 설정: 설정 파일(`~/.config/porchr/config.toml`, `PORCHR_CONFIG`)의 `[ui]` 부분.
//! 다른 부분은 코어가 읽는다. porchr-ui는 이 파일을 읽기만 하고 만들지 않는다 (ADR-0008: `~/.config`는 dotfiles가 관리한다).
//!
//! ```toml
//! [ui]
//! # 켤 플러그인. 설치한 플러그인 이름이거나 경로(플러그인 폴더 또는 .lua). 비워 두면 내장 키맵만 쓴다.
//! # 이 키가 없으면 설치된 기본 플러그인(porchr-nvim)을 켠다
//! plugins = ["porchr-nvim"]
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
}

/// `[ui] plugins`. 설정 파일이 없거나 키가 없으면 None (기본 플러그인을 켠다)
pub fn plugin_entries(config: &Path) -> Result<Option<Vec<String>>> {
    let text = match std::fs::read_to_string(config) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("{} 를 열 수 없다", config.display())),
    };
    let file: File = toml::from_str(&text).with_context(|| format!("{} 를 읽을 수 없다", config.display()))?;
    Ok(file.ui.plugins)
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
        assert_eq!(expand("nvim/init.lua", &dir), dir.join("nvim/init.lua"));
        assert_eq!(expand("/abs/x.lua", &dir), PathBuf::from("/abs/x.lua"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
