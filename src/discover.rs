//! 플러그인 찾기 (ADR-0011, p1-plan 2장).
//!
//! - 설치 위치 (앞이 먼저, [`plugin_dirs`]): `Paths::plugins_dir()/<이름>/` (기본 `~/.local/share/porchr/plugins`,
//!   `PORCHR_DATA_DIR`로 바꾼다. 설치 스크립트가 여기에 깐다. ADR-0008: 실행 중 파일은 `~/.config` 밖), 그다음 실행 파일 옆
//!   `<bin>/../share/porchr/plugins/<이름>/` (Homebrew가 porchr-ui와 같이 깐 곳, ADR-0029). 이름이 같으면 읽을 수 있는 앞 폴더의 것
//!   (앞 것이 옛 API면 알리고 다음 폴더의 것)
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
    /// 설치한 플러그인을 찾는 폴더 (앞이 먼저, [`plugin_dirs`])
    pub plugins_dirs: &'a [PathBuf],
}

/// 플러그인을 찾는 폴더: 데이터 폴더(`data`, 설치 스크립트), 그다음 실행 파일(`exe`) 옆 `../share/porchr/plugins` (Homebrew).
/// 실행 파일은 부른 경로(`/opt/homebrew/bin/porchr-ui`)와 링크를 푼 경로(`…/Cellar/porchr/<버전>/bin/porchr-ui`)를 다 본다.
/// 같은 폴더는 한 번만
pub fn plugin_dirs(data: PathBuf, exe: Option<PathBuf>) -> Vec<PathBuf> {
    let mut dirs = vec![data];
    let exes = exe.into_iter().flat_map(|e| [std::fs::canonicalize(&e).ok(), Some(e)]).flatten();
    for e in exes {
        let Some(prefix) = e.parent().and_then(Path::parent) else { continue };
        let d = prefix.join("share/porchr/plugins");
        if !dirs.iter().any(|x| same_file(x, &d)) {
            dirs.push(d);
        }
    }
    dirs
}

/// 이름으로 설치한 플러그인: 그 이름이 있는 폴더를 앞에서부터 보고 읽을 수 있는 첫 것.
/// 앞의 것을 읽을 수 없으면(옛 API, 망가진 매니페스트. brew로 옮기고 남은 복사본 등) 그 까닭과 대신 읽은 곳을 알린다.
/// 어디서도 읽을 수 없으면 앞의 까닭 하나. 어디에도 없으면 None
fn installed(dirs: &[PathBuf], name: &str) -> Option<(Result<PluginSource, String>, Vec<String>)> {
    let mut skipped: Vec<String> = vec![];
    for dir in dirs.iter().map(|d| d.join(name)).filter(|p| p.is_dir()) {
        match from_dir(&dir, Some(name)) {
            Ok(p) => {
                let notes = skipped.into_iter().map(|e| t!("discover.skipped_instead", reason = e, dir = dir.display()).into_owned()).collect();
                return Some((Ok(p), notes));
            }
            Err(e) => skipped.push(e),
        }
    }
    let first = skipped.into_iter().next()?;
    Some((Err(first), vec![]))
}

pub fn discover(req: &Request) -> Found {
    let mut found = Found::default();
    if req.no_plugins {
        return found;
    }
    let configured = match ui_config::plugin_entries(req.config) {
        Ok(v) => v,
        Err(e) => {
            found.notices.push(t!("discover.config_error", error = format!("{e:#}")).into_owned());
            None
        }
    };
    let base = req.config.parent().unwrap_or(Path::new("."));
    match configured {
        Some(entries) => {
            for e in entries {
                if looks_like_path(&e) {
                    found.push(from_path(&ui_config::expand(&e, base)));
                    continue;
                }
                match installed(req.plugins_dirs, &e) {
                    Some((r, notes)) => {
                        found.notices.extend(notes);
                        found.push(r);
                    }
                    None => {
                        let at = req.plugins_dirs.first().map(|d| d.join(&e)).unwrap_or_else(|| PathBuf::from(&e));
                        found.push(from_dir(&at, Some(&e)));
                    }
                }
            }
        }
        None if req.cli.is_empty() => {
            // 설치되지 않았으면 조용히 내장 키맵 (cargo install로 코어만 깐 경우 등)
            if let Some((r, notes)) = installed(req.plugins_dirs, DEFAULT_PLUGIN) {
                found.notices.extend(notes);
                found.push(r);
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
        found.user_init = Some(PluginSource { label: t!("discover.user_init_label").into_owned(), entry: user });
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
        return Err(t!("discover.missing", path = path.display()).into_owned());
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
        return Err(t!("discover.not_installed", name = shown, dir = dir.display()).into_owned());
    }
    let m = read_manifest(dir)?;
    let entry = Path::new(&m.entry);
    if entry.is_absolute() || entry.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(t!("discover.entry_outside", name = m.name, entry = m.entry).into_owned());
    }
    let entry = dir.join(entry);
    if !entry.is_file() {
        return Err(t!("discover.entry_missing", name = m.name, path = entry.display()).into_owned());
    }
    Ok(PluginSource { label: format!("{} {}", m.name, m.version), entry })
}

fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join(MANIFEST);
    let text = std::fs::read_to_string(&path).map_err(|e| t!("discover.manifest_read_failed", path = path.display(), error = e).into_owned())?;
    let m: Manifest = toml::from_str(&text).map_err(|e| t!("discover.manifest_bad", path = path.display(), error = e).into_owned())?;
    if m.api != PLUGIN_API {
        return Err(t!("discover.api_mismatch", name = m.name, version = m.version, api = m.api, current = PLUGIN_API).into_owned());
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
        discover(&Request { no_plugins, cli, config: &root.join("config.toml"), plugins_dirs: &[root.join("plugins")] })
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
    fn plugins_next_to_the_binary_after_the_data_dir() {
        // Homebrew: <prefix>/bin/porchr-ui, <prefix>/share/porchr/plugins/porchr-nvim (ADR-0029)
        let t = tmp("brew");
        let brew = t.0.join("Cellar/porchr/0.1.0");
        std::fs::create_dir_all(brew.join("bin")).unwrap();
        std::fs::write(brew.join("bin/porchr-ui"), "").unwrap();
        std::fs::create_dir_all(t.0.join("bin")).unwrap();
        std::os::unix::fs::symlink(brew.join("bin/porchr-ui"), t.0.join("bin/porchr-ui")).unwrap();
        let data = t.0.join("data/plugins");
        let dirs = plugin_dirs(data.clone(), Some(t.0.join("bin/porchr-ui")));
        assert_eq!(dirs.len(), 3, "{dirs:?}");
        assert_eq!(dirs[0], data, "데이터 폴더가 먼저");
        assert_eq!(dirs[1], std::fs::canonicalize(&brew).unwrap().join("share/porchr/plugins"), "링크를 푼 실행 파일 옆");
        assert_eq!(dirs[2], t.0.join("share/porchr/plugins"), "부른 경로 옆 (brew가 share를 prefix에 링크한다)");
        // ~/.local/bin/porchr-ui 옆은 데이터 폴더와 같은 곳이라 한 번만
        std::fs::create_dir_all(t.0.join("home/.local/share/porchr/plugins")).unwrap();
        std::fs::create_dir_all(t.0.join("home/.local/bin")).unwrap();
        let local = t.0.join("home/.local/share/porchr/plugins");
        assert_eq!(plugin_dirs(local.clone(), Some(t.0.join("home/.local/bin/porchr-ui"))), vec![local]);

        let found = |dirs: &[PathBuf]| discover(&Request { no_plugins: false, cli: &[], config: &t.0.join("config.toml"), plugins_dirs: dirs });
        let in_brew = brew.join("share/porchr/plugins/porchr-nvim");
        std::fs::create_dir_all(&in_brew).unwrap();
        std::fs::write(in_brew.join(MANIFEST), format!("name = \"porchr-nvim\"\nversion = \"0.1.0\"\napi = {PLUGIN_API}\n")).unwrap();
        std::fs::write(in_brew.join("init.lua"), "").unwrap();
        let f = found(&dirs);
        assert_eq!(f.plugins.len(), 1, "{f:?}");
        assert!(f.plugins[0].entry.ends_with("Cellar/porchr/0.1.0/share/porchr/plugins/porchr-nvim/init.lua"), "{f:?}");
        std::fs::write(t.0.join("config.toml"), "[ui]\nplugins = [\"porchr-nvim\"]\n").unwrap();
        assert_eq!(found(&dirs).plugins.len(), 1, "이름으로 고른 것도 실행 파일 옆에서 찾는다");
        std::fs::remove_file(t.0.join("config.toml")).unwrap();
        // 데이터 폴더에도 있으면 그것 (사용자가 깐 것이 먼저)
        std::fs::create_dir_all(data.parent().unwrap()).unwrap();
        let mine = install(&t.0.join("data"), "porchr-nvim", PLUGIN_API);
        assert_eq!(found(&dirs).plugins[0].entry, mine.join("init.lua"));
        // 앞 폴더의 것을 읽을 수 없으면(옛 API, brew로 옮기고 남은 복사본) 알리고 다음 폴더의 것 (검토 U1)
        install(&t.0.join("data"), "porchr-nvim", PLUGIN_API - 1);
        let f = found(&dirs);
        assert_eq!(f.plugins.len(), 1, "{f:?}");
        assert!(f.plugins[0].entry.ends_with("Cellar/porchr/0.1.0/share/porchr/plugins/porchr-nvim/init.lua"), "{f:?}");
        assert_eq!(f.notices.len(), 1, "{f:?}");
        assert!(f.notices[0].contains(&format!("API {}", PLUGIN_API - 1)) && f.notices[0].contains("Cellar/porchr/0.1.0/share"), "건너뛴 까닭과 대신 읽은 곳: {f:?}");
        std::fs::write(t.0.join("config.toml"), "[ui]\nplugins = [\"porchr-nvim\"]\n").unwrap();
        assert!(found(&dirs).plugins[0].entry.ends_with("share/porchr/plugins/porchr-nvim/init.lua"), "이름으로 고른 것도");
        std::fs::remove_file(t.0.join("config.toml")).unwrap();
        // 어디서도 읽을 수 없으면 앞 폴더의 까닭 하나만
        std::fs::remove_dir_all(&in_brew).unwrap();
        let f = found(&dirs);
        assert!(f.plugins.is_empty() && f.notices.len() == 1, "{f:?}");
        assert!(f.notices[0].contains(&format!("API {}", PLUGIN_API - 1)), "{f:?}");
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
