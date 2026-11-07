//! 플러그인 찾기 (ADR-0011, p1-plan 2장).
//!
//! - 설치 위치: `Paths::plugins_dir()/<이름>/` (기본 `~/.local/share/porchr/plugins`, `PORCHR_DATA_DIR`로 바꾼다).
//!   설치 스크립트가 여기에 깐다 (ADR-0008: 실행 중 파일은 `~/.config` 밖)
//! - 매니페스트 `porchr-plugin.toml`: `name`, `version`, `api`(플러그인 API 버전), `entry`(시작 파일, 기본 `init.lua`)
//! - 고르는 순서:
//!   1. `--no-plugins`: 하나도 읽지 않는다 (내장 키맵만)
//!   2. 설정 파일에 `[ui] plugins = [...]`가 있으면 그 목록. 항목은 설치한 플러그인 이름이거나 경로(플러그인 폴더 또는 .lua 파일)
//!   3. 키가 없으면(설정 파일이 없을 때도) 설치된 기본 플러그인 `porchr-nvim`. 단 `--plugin`을 주면 기본 플러그인은 켜지 않는다
//!      (같은 플러그인을 두 번 읽거나, 고른 플러그인과 섞이지 않게)
//!   4. `--plugin <경로>`를 그 뒤에 더한다 (P0와 같다)
//!   5. 설정 파일 옆의 `init.lua`(기본 `~/.config/porchr/init.lua`)가 있으면 맨 뒤에 늘 읽는다 (ADR-0027). 1번이면 읽지 않는다.
//!      porchr는 이 파일을 만들지 않는다. 고장 나면 main.rs가 알리고 이 파일만 빼고 다시 읽는다
//! - 매니페스트가 없거나 `api`가 맞지 않는 플러그인은 알리고 그것만 건너뛴다. Lua를 읽다 난 오류는 plugin.rs가 다룬다
//! - porchr-ui는 아무 데도 쓰지 않는다. 설정이 없어도 기본 플러그인이 켜지는 까닭이다

use crate::ui_config;
use serde::Deserialize;
use std::path::{Component, Path, PathBuf};

/// 이 porchr-ui가 아는 플러그인 API 버전. API는 P3까지 바뀔 수 있다 (ADR-0007)
pub const PLUGIN_API: u32 = 2;
pub const MANIFEST: &str = "porchr-plugin.toml";
/// 설치하면 켜진 채로 깔리는 기본 플러그인 (ADR-0011)
pub const DEFAULT_PLUGIN: &str = "porchr-nvim";

/// 모르는 필드는 무시한다 (나중에 더할 수 있게)
#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub api: u32,
    #[serde(default = "default_entry")]
    pub entry: String,
}

fn default_entry() -> String {
    "init.lua".into()
}

/// 읽을 플러그인 하나
#[derive(Debug, Clone, PartialEq)]
pub struct PluginSource {
    /// 알림에 보여 줄 이름 (예: "porchr-nvim 0.1.0")
    pub label: String,
    /// 시작 Lua 파일
    pub entry: PathBuf,
}

/// 사용자 Lua 파일 이름 (설정 파일 옆, ADR-0027)
pub const USER_INIT: &str = "init.lua";

#[derive(Debug, Default)]
pub struct Found {
    pub plugins: Vec<PluginSource>,
    /// 사용자 Lua 파일 (`plugins`에는 넣지 않는다: 고장 나면 이것만 빼고 다시 읽는다)
    pub user_init: Option<PluginSource>,
    /// 사용자에게 알릴 것 (건너뛴 플러그인, 설정 오류)
    pub notices: Vec<String>,
}

pub struct Request<'a> {
    pub no_plugins: bool,
    /// `--plugin`으로 준 경로
    pub cli: &'a [PathBuf],
    pub config: &'a Path,
    pub plugins_dir: &'a Path,
}

pub fn discover(req: &Request) -> Found {
    let mut found = Found::default();
    if req.no_plugins {
        return found;
    }
    let configured = match ui_config::plugin_entries(req.config) {
        Ok(v) => v,
        Err(e) => {
            found.notices.push(format!("설정 파일 오류 (기본값으로 돈다): {e:#}"));
            None
        }
    };
    let base = req.config.parent().unwrap_or(Path::new("."));
    match configured {
        Some(entries) => {
            for e in entries {
                let r = if looks_like_path(&e) { from_path(&ui_config::expand(&e, base)) } else { from_dir(&req.plugins_dir.join(&e), Some(&e)) };
                found.push(r);
            }
        }
        None if req.cli.is_empty() => {
            let dir = req.plugins_dir.join(DEFAULT_PLUGIN);
            // 설치되지 않았으면 조용히 내장 키맵 (cargo install로 코어만 깐 경우 등)
            if dir.is_dir() {
                found.push(from_dir(&dir, Some(DEFAULT_PLUGIN)));
            }
        }
        None => {}
    }
    for p in req.cli {
        let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        found.push(from_path(&p));
    }
    let user = base.join(USER_INIT);
    if user.is_file() && !found.plugins.iter().any(|x| same_file(&x.entry, &user)) {
        found.user_init = Some(PluginSource { label: "사용자 init.lua".into(), entry: user });
    }
    found
}

impl Found {
    fn push(&mut self, r: Result<PluginSource, String>) {
        match r {
            // 같은 시작 파일은 한 번만 읽는다
            Ok(p) if self.plugins.iter().any(|x| same_file(&x.entry, &p.entry)) => {}
            Ok(p) => self.plugins.push(p),
            Err(e) => self.notices.push(e),
        }
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// 이름("porchr-nvim")이 아니라 경로인가
fn looks_like_path(e: &str) -> bool {
    e.contains('/') || e.starts_with('~') || e.starts_with('.') || e.ends_with(".lua")
}

/// 경로: 폴더면 매니페스트로, .lua 파일이면 그 파일을 읽는다.
/// 파일 옆에 매니페스트가 있으면 그것도 본다 (`--plugin ../porchr-nvim/init.lua`도 API 버전을 확인한다)
fn from_path(path: &Path) -> Result<PluginSource, String> {
    if path.is_dir() {
        return from_dir(path, None);
    }
    if !path.is_file() {
        return Err(format!("플러그인이 없어서 건너뛴다: {}", path.display()));
    }
    if let Some(dir) = path.parent().filter(|d| d.join(MANIFEST).is_file()) {
        let m = read_manifest(dir)?;
        if same_file(&dir.join(&m.entry), path) {
            return Ok(PluginSource { label: format!("{} {}", m.name, m.version), entry: path.to_path_buf() });
        }
    }
    Ok(PluginSource { label: short_label(path), entry: path.to_path_buf() })
}

/// 플러그인 폴더 (매니페스트가 있어야 한다). `name`은 설정에 적힌 이름 (알림용)
fn from_dir(dir: &Path, name: Option<&str>) -> Result<PluginSource, String> {
    let shown = name.map(String::from).unwrap_or_else(|| dir.display().to_string());
    if !dir.is_dir() {
        return Err(format!("플러그인 {shown}이(가) 설치되어 있지 않아 건너뛴다 ({})", dir.display()));
    }
    let m = read_manifest(dir)?;
    let entry = Path::new(&m.entry);
    if entry.is_absolute() || entry.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("플러그인 {}의 entry는 플러그인 폴더 안의 상대 경로여야 한다: {}", m.name, m.entry));
    }
    let entry = dir.join(entry);
    if !entry.is_file() {
        return Err(format!("플러그인 {}의 시작 파일이 없어서 건너뛴다: {}", m.name, entry.display()));
    }
    Ok(PluginSource { label: format!("{} {}", m.name, m.version), entry })
}

fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join(MANIFEST);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("플러그인 매니페스트를 읽을 수 없어서 건너뛴다 ({}): {e}", path.display()))?;
    let m: Manifest = toml::from_str(&text).map_err(|e| format!("플러그인 매니페스트가 잘못되어 건너뛴다 ({}): {e}", path.display()))?;
    if m.api != PLUGIN_API {
        return Err(format!(
            "플러그인 {} {}은(는) 플러그인 API {}용이라 건너뛴다 (이 porchr-ui는 API {PLUGIN_API}). 플러그인이나 porchr-ui를 맞는 버전으로 올린다",
            m.name, m.version, m.api
        ));
    }
    Ok(m)
}

/// 경로는 마지막 두 단계만 (예: porchr-nvim/init.lua)
fn short_label(p: &Path) -> String {
    let parts: Vec<String> = p.components().rev().take(2).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp(tag: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("porchr-discover-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("plugins")).unwrap();
        Tmp(d)
    }

    fn install(root: &Path, name: &str, api: u32) -> PathBuf {
        let dir = root.join("plugins").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(MANIFEST), format!("name = \"{name}\"\nversion = \"0.1.0\"\napi = {api}\nentry = \"init.lua\"\nhomepage = \"x\"\n")).unwrap();
        std::fs::write(dir.join("init.lua"), "-- 시험").unwrap();
        dir
    }

    fn run(root: &Path, no_plugins: bool, cli: &[PathBuf]) -> Found {
        discover(&Request { no_plugins, cli, config: &root.join("config.toml"), plugins_dir: &root.join("plugins") })
    }

    fn labels(f: &Found) -> Vec<&str> {
        f.plugins.iter().map(|p| p.label.as_str()).collect()
    }

    #[test]
    fn default_plugin_when_no_config() {
        let t = tmp("default");
        assert!(run(&t.0, false, &[]).plugins.is_empty(), "설치되지 않았으면 내장 키맵, 알림도 없다");
        assert!(run(&t.0, false, &[]).notices.is_empty());
        install(&t.0, "porchr-nvim", PLUGIN_API);
        let f = run(&t.0, false, &[]);
        assert_eq!(labels(&f), vec!["porchr-nvim 0.1.0"]);
        assert_eq!(f.plugins[0].entry, t.0.join("plugins/porchr-nvim/init.lua"));
        assert!(run(&t.0, true, &[]).plugins.is_empty(), "--no-plugins는 기본 플러그인도 끈다");
        // 설정 파일이 있어도 [ui] plugins 키가 없으면 기본 플러그인
        std::fs::write(t.0.join("config.toml"), "[claude]\n").unwrap();
        assert_eq!(labels(&run(&t.0, false, &[])), vec!["porchr-nvim 0.1.0"]);
    }

    #[test]
    fn config_list_names_and_paths() {
        let t = tmp("config");
        install(&t.0, "porchr-nvim", PLUGIN_API);
        let other = install(&t.0, "other", PLUGIN_API);
        let lua = t.0.join("mine.lua");
        std::fs::write(&lua, "-- 내 것").unwrap();
        std::fs::write(t.0.join("config.toml"), "[ui]\nplugins = []\n").unwrap();
        assert!(run(&t.0, false, &[]).plugins.is_empty(), "빈 목록이면 기본 플러그인도 켜지 않는다");
        std::fs::write(t.0.join("config.toml"), format!("[ui]\nplugins = [\"other\", \"./mine.lua\", \"{}\", \"없음\"]\n", other.display())).unwrap();
        let f = run(&t.0, false, &[]);
        assert_eq!(labels(&f), vec!["other 0.1.0", &short_label(&lua)], "같은 플러그인은 한 번만");
        assert_eq!(f.notices.len(), 1, "{:?}", f.notices);
        assert!(f.notices[0].contains("없음"), "{:?}", f.notices);
    }

    #[test]
    fn api_mismatch_is_skipped_with_notice() {
        let t = tmp("api");
        install(&t.0, "porchr-nvim", 3);
        let f = run(&t.0, false, &[]);
        assert!(f.plugins.is_empty());
        assert!(f.notices[0].contains("API 3") && f.notices[0].contains("API 2"), "{:?}", f.notices);
        // --plugin으로 시작 파일을 직접 줘도 옆의 매니페스트를 본다
        let f = run(&t.0, false, &[t.0.join("plugins/porchr-nvim/init.lua")]);
        assert!(f.plugins.is_empty(), "{:?}", f.plugins);
        assert!(f.notices[0].contains("API 3"));
    }

    #[test]
    fn cli_plugin_replaces_default_and_adds_to_config() {
        let t = tmp("cli");
        install(&t.0, "porchr-nvim", PLUGIN_API);
        let lua = t.0.join("x.lua");
        std::fs::write(&lua, "-- x").unwrap();
        let f = run(&t.0, false, std::slice::from_ref(&lua));
        assert_eq!(f.plugins.len(), 1, "--plugin을 주면 기본 플러그인은 켜지 않는다");
        assert!(f.plugins[0].entry.ends_with("x.lua"));
        std::fs::write(t.0.join("config.toml"), "[ui]\nplugins = [\"porchr-nvim\"]\n").unwrap();
        let f = run(&t.0, false, &[lua.clone(), t.0.join("plugins/porchr-nvim/init.lua")]);
        assert_eq!(labels(&f), vec!["porchr-nvim 0.1.0", &short_label(&std::fs::canonicalize(&lua).unwrap())], "설정 목록 뒤에 더하고 겹치면 한 번");
        std::fs::remove_file(t.0.join("config.toml")).unwrap();
        let f = run(&t.0, false, &[t.0.join("없는.lua")]);
        assert!(f.plugins.is_empty() && f.notices[0].contains("없어서"), "{f:?}");
    }

    #[test]
    fn broken_manifest_and_entry() {
        let t = tmp("broken");
        let dir = t.0.join("plugins/porchr-nvim");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(run(&t.0, false, &[]).notices[0].contains("매니페스트"), "매니페스트가 없다");
        std::fs::write(dir.join(MANIFEST), "name = \"porchr-nvim\"\n").unwrap();
        assert!(run(&t.0, false, &[]).notices[0].contains("잘못"), "필수 필드가 없다");
        std::fs::write(dir.join(MANIFEST), "name = \"porchr-nvim\"\nversion = \"1\"\napi = 2\nentry = \"../x.lua\"\n").unwrap();
        assert!(run(&t.0, false, &[]).notices[0].contains("상대 경로"));
        std::fs::write(dir.join(MANIFEST), "name = \"porchr-nvim\"\nversion = \"1\"\napi = 2\n").unwrap();
        assert!(run(&t.0, false, &[]).notices[0].contains("시작 파일"), "entry 기본값 init.lua가 없다");
        std::fs::write(t.0.join("config.toml"), "[ui]\nplugin = []\n").unwrap();
        std::fs::write(dir.join("init.lua"), "").unwrap();
        let f = run(&t.0, false, &[]);
        assert!(f.notices[0].contains("설정 파일 오류"), "{:?}", f.notices);
        assert_eq!(labels(&f), vec!["porchr-nvim 1"], "설정이 고장 나면 기본값으로");
    }

    #[test]
    fn user_init_lua_next_to_the_config_is_read_last_unless_no_plugins() {
        let t = tmp("user-init");
        install(&t.0, "porchr-nvim", PLUGIN_API);
        assert!(run(&t.0, false, &[]).user_init.is_none(), "없으면 없다 (porchr는 만들지 않는다)");
        let user = t.0.join(USER_INIT);
        std::fs::write(&user, "-- 내 키").unwrap();
        let f = run(&t.0, false, &[]);
        assert_eq!(f.user_init.as_ref().map(|u| u.entry.clone()), Some(user.clone()), "기본 플러그인과 같이");
        assert_eq!(f.plugins.len(), 1);
        assert!(run(&t.0, true, &[]).user_init.is_none(), "--no-plugins면 읽지 않는다");
        let other = install(&t.0, "other", PLUGIN_API);
        assert!(run(&t.0, false, &[other]).user_init.is_some(), "--plugin만 줘도 읽는다");
        std::fs::write(t.0.join("config.toml"), "[ui]\nplugins = []\n").unwrap();
        assert!(run(&t.0, false, &[]).user_init.is_some(), "플러그인을 껐어도 사용자 파일은 읽는다 (내장 키맵 위에)");
        std::fs::write(t.0.join("config.toml"), "[ui]\nplugins = [\"./init.lua\"]\n").unwrap();
        let f = run(&t.0, false, &[]);
        assert!(f.user_init.is_none() && f.plugins.len() == 1, "목록에 이미 있으면 두 번 읽지 않는다: {f:?}");
    }
}
