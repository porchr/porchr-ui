//! 플러그인 찾기 (ADR-0011, ADR-0039, p1-plan 2장).
//!
//! - 설치 위치 (앞이 먼저, [`plugin_dirs`]): `Paths::plugins_dir()/<이름>/` (기본 `~/.local/share/porchr/plugins`,
//!   `PORCHR_DATA_DIR`로 바꾼다. 설치 스크립트가 여기에 깐다. ADR-0008: 실행 중 파일은 `~/.config` 밖), 그다음 실행 파일 옆
//!   `<bin>/../share/porchr/plugins/<이름>/` (Homebrew가 porchr-ui와 같이 깐 곳, ADR-0029). 이름이 같으면 읽을 수 있는 앞 폴더의 것
//!   (앞 것이 옛 API면 알리고 다음 폴더의 것)
//! - 매니페스트 `porchr-plugin.toml`: `name`, `version`, `api`(플러그인 API 버전), `entry`(시작 파일, 기본 `init.lua`),
//!   `kind`("keymap" 조작 플러그인 | "screen" | "theme", 없으면 그 밖의 플러그인), `style`(keymap만: 조작 모양 이름 "nvim" 등, `porchr.style()`)
//! - **조작 플러그인은 하나만 읽는다** (조작 방식 = 읽은 조작 플러그인, ADR-0039): 둘 이상이면 뒤의 것을 읽고 앞의 것은 알리고 건너뛴다.
//!   `--no-keymap`이면 조작 플러그인 없이 내장 키맵 (화면 묶음·그 밖의 플러그인·사용자 init.lua는 읽는다)
//! - **화면 묶음** (기본 `porchr-code`, 맨 위에 `porchr-bundle.toml`: `name`, `version`, `api`, `plugins`(읽는 플러그인 폴더, 이 차례),
//!   `keymaps`(묶음에 든 조작 플러그인 폴더, 고를 때만)): 조작 플러그인과 따로 찾는다. `--screen <폴더>`(`PORCHR_SCREEN_DIR`) > 설치 위치의
//!   `porchr-code`. `--plugin`·`[ui] plugins`는 화면 묶음을 끄지 않는다. 묶음 안 플러그인 이름은 `<묶음>.<폴더>`(`porchr-code.theme`).
//!   설정 파일 `[ui] disable = ["porchr-code.theme"]`은 하나를, `["porchr-code"]`는 묶음을 끈다
//! - 고르는 순서:
//!   1. `--no-plugins`: 하나도 읽지 않는다 (화면 묶음도, 사용자 init.lua도: 엔진의 최소판과 내장 키맵만)
//!   2. 설정 파일에 `[ui] plugins = [...]`가 있으면 그 목록. 항목은 설치한 플러그인 이름이거나 경로(플러그인 폴더 또는 .lua 파일)
//!   3. 키가 없으면(설정 파일이 없을 때도) 설치된 기본 플러그인 `porchr-nvim`. 단 `--plugin`을 주면 기본 플러그인은 켜지 않는다
//!      (같은 플러그인을 두 번 읽거나, 고른 플러그인과 섞이지 않게)
//!   4. `--plugin <경로>`를 그 뒤에 더한다 (P0와 같다)
//!   5. 읽는 차례 (ADR-0022 층): 조작 플러그인 → 화면 묶음(`plugins` 차례) → 그 밖에 고른 플러그인 → 설정 파일 옆의 `init.lua`
//!      (기본 `~/.config/porchr/init.lua`, ADR-0027. 늘 맨 뒤, 1번이면 읽지 않는다. porchr는 이 파일을 만들지 않는다)
//! - **조작 플러그인을 고르는 차례** (로드맵 UP-7, ADR-0039): `--plugin`·`[ui] plugins`를 적었으면 그것 (조작 플러그인이 없으면 내장 키맵: 지금까지처럼,
//!   `[ui] plugins = []`도) > 처음 실행 창에서 고른 것(코어가 state 폴더에 둔 답, [`discover_with`]: 기본 자리만 바꾼다) > 기본 `porchr-nvim`. `[ui] plugins`·답의 이름은 설치한 플러그인 이름이거나 화면 묶음 안의 조작 플러그인
//!   `<묶음>.<폴더>`(`porchr-code.keymap`: 묶음의 `keymaps`). 답한 플러그인을 찾지 못하면 알리고 기본으로. 깔린 조작 플러그인 목록(처음 실행 창이
//!   고른다)은 [`keymap_choices`]: 설치 폴더의 조작 플러그인과 화면 묶음의 `keymaps`, 이름 차례. 매니페스트 `description`(글 하나나 언어마다
//!   `{ en = "…", ko = "…" }`)이 그 창의 설명
//! - 매니페스트가 없거나 `api`가 맞지 않는 플러그인은 알리고 그것만 건너뛴다. Lua를 읽다 난 오류는 plugin.rs가 다룬다
//! - porchr-ui는 아무 데도 쓰지 않는다. 설정이 없어도 기본 플러그인이 켜지는 까닭이다

use crate::ui_config;
use serde::Deserialize;
use std::path::{Component, Path, PathBuf};

/// 이 porchr-ui가 아는 플러그인 API 버전. API는 P3까지 바뀔 수 있다 (ADR-0007)
pub const PLUGIN_API: u32 = 3;
pub const MANIFEST: &str = "porchr-plugin.toml";
/// 화면 묶음 매니페스트 (묶음 폴더 맨 위)
pub const BUNDLE_MANIFEST: &str = "porchr-bundle.toml";
/// 설치하면 켜진 채로 깔리는 기본 플러그인 (ADR-0011)
pub const DEFAULT_PLUGIN: &str = "porchr-nvim";
/// 기본 화면 묶음 (ADR-0039)
pub const DEFAULT_BUNDLE: &str = "porchr-code";

/// 모르는 필드는 무시한다 (나중에 더할 수 있게)
#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub api: u32,
    #[serde(default = "default_entry")]
    pub entry: String,
    /// "keymap" | "screen" | "theme" (없으면 그 밖의 플러그인)
    #[serde(default)]
    pub kind: Option<String>,
    /// keymap만: 조작 모양 이름 (`porchr.style()`)
    #[serde(default)]
    pub style: Option<String>,
    /// 한 줄 설명 (처음 실행 창의 조작 고르기에 보인다): 글 하나, 또는 언어마다 `{ en = "…", ko = "…" }`
    #[serde(default)]
    pub description: Option<Description>,
}

/// 매니페스트 설명: 글 하나나 언어마다
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Description {
    One(String),
    Langs(std::collections::BTreeMap<String, String>),
}

impl Description {
    /// 그 언어의 글 (없으면 영어, 그것도 없으면 아무 글)
    pub fn text(&self, lang: &str) -> String {
        match self {
            Description::One(s) => s.clone(),
            Description::Langs(m) => m.get(lang).or_else(|| m.get("en")).or_else(|| m.values().next()).cloned().unwrap_or_default(),
        }
    }
}

/// 화면 묶음 매니페스트 (모르는 필드는 무시한다)
#[derive(Debug, Deserialize)]
struct BundleManifest {
    name: String,
    version: String,
    api: u32,
    #[serde(default)]
    plugins: Vec<String>,
    #[serde(default)]
    keymaps: Vec<String>,
}

fn default_entry() -> String {
    "init.lua".into()
}

/// 읽을 플러그인 하나
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PluginSource {
    /// 알림에 보여 줄 이름 (예: "porchr-nvim 0.1.0", 묶음 안 플러그인은 "porchr-code.theme 0.1.0")
    pub label: String,
    /// 시작 Lua 파일
    pub entry: PathBuf,
    /// 조작 플러그인이면 그 조작 모양 이름 (매니페스트 `kind = "keymap"`의 `style`, 없으면 빈 글)
    pub keymap: Option<String>,
    /// 화면 묶음에서 왔으면 그 묶음 이름
    pub bundle: Option<String>,
    /// 매니페스트의 이름 (화면 묶음 안의 것은 `<묶음>.<폴더>`): 처음 실행 창의 조작 답과 맞댄다. 매니페스트 없는 .lua 파일은 없다
    pub name: Option<String>,
}

impl PluginSource {
    pub fn new(label: impl Into<String>, entry: PathBuf) -> Self {
        Self { label: label.into(), entry, ..Default::default() }
    }
}

/// 사용자 Lua 파일 이름 (설정 파일 옆, ADR-0027)
pub const USER_INIT: &str = "init.lua";

/// 읽는 조작 플러그인을 어디서 골랐나 (처음 실행 창이 "적은 것이 이긴다"를 알린다)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeymapFrom {
    /// 조작 플러그인이 없다 (`--no-keymap`, 설치하지 않았다)
    #[default]
    None,
    /// `--plugin`을 줬다 (그 안의 조작 플러그인, 없으면 내장 키맵. 처음 실행 답은 쓰지 않는다)
    Cli,
    /// 설정 파일 `[ui] plugins`를 적었다 (그 안의 조작 플러그인, 없으면 내장 키맵. 처음 실행 답은 쓰지 않는다)
    Config,
    /// 처음 실행 창의 답
    Answer,
    /// 기본 `porchr-nvim` (적은 것도 답도 없다)
    Default,
}

#[derive(Debug, Default)]
pub struct Found {
    pub plugins: Vec<PluginSource>,
    /// 읽는 조작 플러그인을 어디서 골랐나
    pub keymap_from: KeymapFrom,
    /// 사용자 Lua 파일 (`plugins`에는 넣지 않는다: 고장 나면 이것만 빼고 다시 읽는다)
    pub user_init: Option<PluginSource>,
    /// 사용자에게 알릴 것 (건너뛴 플러그인, 설정 오류)
    pub notices: Vec<String>,
}

pub struct Request<'a> {
    pub no_plugins: bool,
    /// `--no-keymap`: 조작 플러그인 없이 내장 키맵
    pub no_keymap: bool,
    /// `--plugin`으로 준 경로
    pub cli: &'a [PathBuf],
    /// `--screen <폴더>`·`PORCHR_SCREEN_DIR`: 설치한 화면 묶음 대신 이 폴더
    pub screen: Option<&'a Path>,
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
            Ok(mut p) => {
                // 설치한 이름으로 찾았다: 처음 실행 창의 조작 답·고를 것과 같은 이름 (매니페스트 이름이 폴더 이름과 달라도)
                p.name = Some(name.to_string());
                let notes = skipped.into_iter().map(|e| t!("discover.skipped_instead", reason = e, dir = dir.display()).into_owned()).collect();
                return Some((Ok(p), notes));
            }
            Err(e) => skipped.push(e),
        }
    }
    let first = skipped.into_iter().next()?;
    Some((Err(first), vec![]))
}

/// 처음 실행 답 없이 (시험이 쓴다)
#[cfg(test)]
pub fn discover(req: &Request) -> Found {
    discover_with(req, None)
}

/// [`discover`]에 처음 실행 창의 조작 답(`answer`: 플러그인 이름)을 더한다: 기본 porchr-nvim을 켤 자리(`[ui] plugins`도 `--plugin`도 없다)에서
/// 그것을 읽는다 (찾지 못하면 알리고 기본). `--plugin`·`[ui] plugins`를 적었으면 지금까지처럼 그 목록만 읽는다
pub fn discover_with(req: &Request, answer: Option<&str>) -> Found {
    let mut found = Found::default();
    if req.no_plugins {
        return found;
    }
    let located = locate_bundle(req);
    // 끈 묶음·묶음 안 플러그인은 조작 플러그인으로도 읽지 않는다 (설정 파일이 고장 났으면 아래 화면 묶음에서 알린다)
    let off = ui_config::disabled(req.config).unwrap_or_default();
    let mut config_bad = false;
    let configured = match ui_config::plugin_entries(req.config) {
        Ok(v) => v,
        Err(e) => {
            config_bad = true;
            found.notices.push(t!("discover.config_error", error = format!("{e:#}")).into_owned());
            None
        }
    };
    let base = req.config.parent().unwrap_or(Path::new("."));
    let listed = configured.is_some();
    match configured {
        Some(entries) => {
            for e in entries {
                if looks_like_path(&e) {
                    found.push(from_path(&ui_config::expand(&e, base)));
                    continue;
                }
                // 화면 묶음 안의 조작 플러그인 (`porchr-code.keymap`)
                if let Some(r) = bundle_keymap(&located, &e, &off) {
                    found.push(r);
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
        None => {}
    }
    let from_config = found.plugins.iter().any(|p| p.keymap.is_some());
    let before_cli = found.plugins.len();
    for p in req.cli {
        let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        found.push(from_path(&p));
    }
    // 둘 다 적었으면 뒤의 것(--plugin)이 이긴다 (one_keymap). 적었으면 그 안에 조작 플러그인이 없어도 처음 실행 답은 쓰지 않는다
    let from_cli = found.plugins[before_cli..].iter().any(|p| p.keymap.is_some());
    found.keymap_from = match () {
        _ if req.no_keymap => KeymapFrom::None,
        _ if from_cli || (!req.cli.is_empty() && !from_config) => KeymapFrom::Cli,
        _ if listed => KeymapFrom::Config,
        _ if !req.cli.is_empty() => KeymapFrom::Cli,
        _ => KeymapFrom::None,
    };
    if !listed && req.cli.is_empty() && !req.no_keymap {
        // 기본 자리: 처음 실행 창의 답 > 기본 porchr-nvim
        let mut answered = false;
        if let Some(a) = answer {
            match resolve_keymap(req, &located, a, &off) {
                Some(Ok(p)) if p.keymap.is_some() => {
                    found.push(Ok(p));
                    found.keymap_from = KeymapFrom::Answer;
                    answered = true;
                }
                Some(Ok(_)) => found.notices.push(t!("discover.answer_not_keymap", name = a).into_owned()),
                Some(Err(e)) => found.notices.push(t!("discover.answer_unreadable", name = a, error = e).into_owned()),
                None => found.notices.push(t!("discover.answer_missing", name = a).into_owned()),
            }
        }
        if !answered {
            // 설치되지 않았으면 조용히 내장 키맵 (cargo install로 코어만 깐 경우 등)
            if let Some((r, notes)) = installed(req.plugins_dirs, DEFAULT_PLUGIN) {
                found.notices.extend(notes);
                if r.is_ok() {
                    found.keymap_from = KeymapFrom::Default;
                }
                found.push(r);
            }
        }
    }
    found.one_keymap(req.no_keymap);
    // 화면 묶음: 조작 플러그인 바로 뒤에 (ADR-0022 층: 조작 → 화면 → 그 밖에 고른 것 → 사용자 init.lua)
    // 설정 파일이 고장 났으면 위에서 한 번 알렸다 (검토 R12)
    let disabled = ui_config::disabled(req.config).unwrap_or_else(|e| {
        if !config_bad {
            found.notices.push(t!("discover.config_error", error = format!("{e:#}")).into_owned());
        }
        vec![]
    });
    let screen = bundle(located, &disabled, &mut found.notices);
    let mut i = usize::from(found.plugins.first().is_some_and(|p| p.keymap.is_some()));
    for r in screen {
        match r {
            Ok(p) if found.plugins.iter().any(|x| same_file(&x.entry, &p.entry)) => {}
            Ok(p) => {
                found.plugins.insert(i, p);
                i += 1;
            }
            Err(e) => found.notices.push(e),
        }
    }
    let user = base.join(USER_INIT);
    if user.is_file() && !found.plugins.iter().any(|x| same_file(&x.entry, &user)) {
        found.user_init = Some(PluginSource::new(t!("discover.user_init_label"), user));
    }
    found
}

/// 화면 묶음 자리와 매니페스트: `--screen` > 설치 위치의 `porchr-code`. 없으면 None (설치하지 않았다)
fn locate_bundle(req: &Request) -> Option<Result<(PathBuf, BundleManifest), String>> {
    match req.screen {
        Some(dir) => {
            let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
            Some(read_bundle(&dir).map(|m| (dir, m)))
        }
        None => {
            let mut first_err = None;
            let mut hit = None;
            for dir in req.plugins_dirs.iter().map(|d| d.join(DEFAULT_BUNDLE)).filter(|p| p.join(BUNDLE_MANIFEST).is_file()) {
                match read_bundle(&dir) {
                    Ok(m) => {
                        hit = Some(Ok((dir, m)));
                        break;
                    }
                    Err(e) => {
                        first_err.get_or_insert(e);
                    }
                }
            }
            hit.or(first_err.map(Err))
        }
    }
}

/// 화면 묶음 안의 조작 플러그인 이름(`<묶음>.<폴더>`, 묶음의 `keymaps`에 있는 폴더)이면 그 플러그인. `[ui] disable`로 끈 것(묶음이나 그
/// 플러그인)이면 그 까닭
fn bundle_keymap(located: &Option<Result<(PathBuf, BundleManifest), String>>, name: &str, off: &[String]) -> Option<Result<PluginSource, String>> {
    let Some(Ok((dir, m))) = located else { return None };
    let folder = name.strip_prefix(&m.name)?.strip_prefix('.')?;
    if !m.keymaps.iter().any(|k| k == folder) || !safe_folder(folder) {
        return None;
    }
    if off.iter().any(|d| *d == m.name || d == name) {
        return Some(Err(t!("discover.keymap_disabled", name = name).into_owned()));
    }
    Some(from_dir(&dir.join(folder), Some(name)).map(|mut s| {
        s.name = Some(name.to_string());
        s.label = format!("{name} {}", s.label.rsplit(' ').next().unwrap_or_default());
        s.bundle = Some(m.name.clone());
        s
    }))
}

/// 조작 답의 이름으로 플러그인: 화면 묶음 안의 것이나 설치한 것. 어디에도 없으면 None
fn resolve_keymap(req: &Request, located: &Option<Result<(PathBuf, BundleManifest), String>>, name: &str, off: &[String]) -> Option<Result<PluginSource, String>> {
    if let Some(r) = bundle_keymap(located, name, off) {
        return Some(r);
    }
    installed(req.plugins_dirs, name).map(|(r, _)| r)
}

/// 묶음 안 폴더 이름으로 쓸 수 있나 (한 단계, `..`·절대 경로 아님)
fn safe_folder(f: &str) -> bool {
    let p = Path::new(f);
    !f.is_empty() && !p.is_absolute() && p.components().count() == 1 && p.components().all(|c| matches!(c, Component::Normal(_)))
}

/// 깔린 조작 플러그인 하나 (처음 실행 창의 조작 고르기, 로드맵 UP-7)
#[derive(Debug, Clone, PartialEq)]
pub struct KeymapChoice {
    /// 답으로 남길 이름 (`porchr-nvim`, `porchr-code.keymap`)
    pub name: String,
    /// 조작 모양 이름 (`nvim`, `normal`)
    pub style: String,
    /// 매니페스트 설명 (그 언어로, 없으면 빈 글)
    pub description: String,
}

/// 깔린 조작 플러그인들: 설치 폴더(앞 폴더가 먼저, 이름이 같으면 읽을 수 있는 앞의 것)의 `kind = "keymap"` 플러그인과 화면 묶음의 `keymaps`
/// (`[ui] disable`로 끈 묶음·폴더는 뺀다). 이름 차례 (추천 차례가 아니다). `lang`: 설명 언어
pub fn keymap_choices(req: &Request, lang: &str) -> Vec<KeymapChoice> {
    if req.no_plugins {
        return vec![];
    }
    let mut out: Vec<KeymapChoice> = vec![];
    let mut seen: Vec<String> = vec![];
    for dir in req.plugins_dirs {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        let mut names: Vec<String> = rd.flatten().filter(|e| e.path().join(MANIFEST).is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for n in names {
            if seen.contains(&n) {
                continue;
            }
            let Ok(m) = read_manifest(&dir.join(&n)) else { continue };
            seen.push(n.clone());
            if m.kind.as_deref() == Some("keymap") && from_dir(&dir.join(&n), Some(&n)).is_ok() {
                out.push(KeymapChoice { name: n, style: m.style.clone().unwrap_or_default(), description: m.description.as_ref().map(|d| d.text(lang)).unwrap_or_default() });
            }
        }
    }
    let disabled = ui_config::disabled(req.config).unwrap_or_default();
    if let Some(Ok((dir, b))) = locate_bundle(req) {
        if !disabled.contains(&b.name) {
            for k in &b.keymaps {
                let name = format!("{}.{k}", b.name);
                if disabled.contains(&name) || !safe_folder(k) {
                    continue;
                }
                let Ok(m) = read_manifest(&dir.join(k)) else { continue };
                if m.kind.as_deref() == Some("keymap") && from_dir(&dir.join(k), Some(&name)).is_ok() && !out.iter().any(|c| c.name == name) {
                    out.push(KeymapChoice { name, style: m.style.clone().unwrap_or_default(), description: m.description.as_ref().map(|d| d.text(lang)).unwrap_or_default() });
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// 화면 묶음을 찾아 그 안의 플러그인들 (읽는 차례). 없으면 빈 것 (설치하지 않았으면 조용히, `--screen`이 틀렸으면 알린다)
fn bundle(located: Option<Result<(PathBuf, BundleManifest), String>>, disabled: &[String], notices: &mut Vec<String>) -> Vec<Result<PluginSource, String>> {
    let (dir, m) = match located {
        None => return vec![],
        Some(Err(e)) => {
            notices.push(e);
            return vec![];
        }
        Some(Ok(x)) => x,
    };
    // 끌 것으로 적었는데 이 묶음에 없는 이름은 알린다 (오타, 검토 R12)
    for d in disabled {
        let known = *d == m.name || m.plugins.iter().chain(&m.keymaps).any(|f| *d == format!("{}.{f}", m.name));
        if !known && d.split('.').next() == Some(m.name.as_str()) {
            notices.push(t!("discover.disable_unknown", name = d, bundle = m.name).into_owned());
        }
    }
    if disabled.contains(&m.name) {
        return vec![];
    }
    m.plugins
        .iter()
        .filter(|f| !disabled.contains(&format!("{}.{f}", m.name)))
        .map(|f| {
            let p = Path::new(f);
            if f.is_empty() || p.is_absolute() || p.components().count() != 1 || p.components().any(|c| !matches!(c, Component::Normal(_))) {
                return Err(t!("discover.bundle_folder_bad", name = m.name, folder = f).into_owned());
            }
            let qualified = format!("{}.{f}", m.name);
            // 조작 플러그인은 묶음의 plugins가 아니라 keymaps에 (조작 플러그인은 하나만 읽는다, 검토 R11)
            from_dir(&dir.join(f), Some(&qualified)).and_then(|mut s| {
                if s.keymap.is_some() {
                    return Err(t!("discover.bundle_keymap_in_plugins", name = qualified).into_owned());
                }
                let version = s.label.rsplit(' ').next().unwrap_or_default().to_string();
                s.label = format!("{qualified} {version}");
                s.bundle = Some(m.name.clone());
                s.name = Some(qualified.clone());
                Ok(s)
            })
        })
        .collect()
}

fn read_bundle(dir: &Path) -> Result<BundleManifest, String> {
    let path = dir.join(BUNDLE_MANIFEST);
    if !path.is_file() {
        return Err(t!("discover.bundle_missing", dir = dir.display()).into_owned());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| t!("discover.bundle_bad", path = path.display(), error = e).into_owned())?;
    let m: BundleManifest = toml::from_str(&text).map_err(|e| t!("discover.bundle_bad", path = path.display(), error = e).into_owned())?;
    if m.api != PLUGIN_API {
        return Err(t!("discover.bundle_api", name = m.name, version = m.version, api = m.api, current = PLUGIN_API).into_owned());
    }
    Ok(m)
}

impl Found {
    /// 조작 플러그인은 하나만: 둘 이상이면 뒤의 것, 앞의 것은 알리고 뺀다. `no_keymap`이면 모두 뺀다
    fn one_keymap(&mut self, no_keymap: bool) {
        let at: Vec<usize> = self.plugins.iter().enumerate().filter(|(_, p)| p.keymap.is_some()).map(|(i, _)| i).collect();
        let keep = if no_keymap { None } else { at.last().copied() };
        let kept = keep.map(|i| self.plugins[i].label.clone()).unwrap_or_default();
        for &i in at.iter().rev().filter(|i| Some(**i) != keep) {
            let gone = self.plugins.remove(i);
            if !no_keymap {
                self.notices.push(t!("discover.keymap_one", skipped = gone.label, kept = kept).into_owned());
            }
        }
        // 조작 플러그인을 맨 앞에 (읽는 차례의 맨 아래 층: 화면·그 밖의 플러그인이 그 위에 키를 더하고 바꾼다, ADR-0022)
        if let Some(i) = self.plugins.iter().position(|p| p.keymap.is_some()) {
            let k = self.plugins.remove(i);
            self.plugins.insert(0, k);
        }
    }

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
            return Ok(PluginSource { label: format!("{} {}", m.name, m.version), entry: path.to_path_buf(), keymap: keymap_of(&m), bundle: None, name: Some(m.name.clone()) });
        }
    }
    Ok(PluginSource::new(short_label(path), path.to_path_buf()))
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
    Ok(PluginSource { label: format!("{} {}", m.name, m.version), entry, keymap: keymap_of(&m), bundle: None, name: Some(m.name.clone()) })
}

/// 조작 플러그인이면 그 조작 모양 이름 (없으면 빈 글)
fn keymap_of(m: &Manifest) -> Option<String> {
    (m.kind.as_deref() == Some("keymap")).then(|| m.style.clone().unwrap_or_default())
}

fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join(MANIFEST);
    let text = std::fs::read_to_string(&path).map_err(|e| t!("discover.manifest_read_failed", path = path.display(), error = e).into_owned())?;
    let m: Manifest = toml::from_str(&text).map_err(|e| t!("discover.manifest_bad", path = path.display(), error = e).into_owned())?;
    if m.api != PLUGIN_API {
        return Err(t!("discover.api_mismatch", name = m.name, version = m.version, api = m.api, current = PLUGIN_API).into_owned());
    }
    if let Some(k) = m.kind.as_deref().filter(|k| !matches!(*k, "keymap" | "screen" | "theme")) {
        return Err(t!("discover.bad_kind", name = m.name, kind = k).into_owned());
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

    /// 시험 폴더 (`plugins`가 들어 있다). 시험이 지나면 지운다 (실패하면 남긴다)
    fn tmp(tag: &str) -> crate::testdir::TestDir {
        let d = crate::testdir::TestDir::new(&format!("discover-{tag}"));
        std::fs::create_dir_all(d.join("plugins")).unwrap();
        d
    }

    fn install(root: &Path, name: &str, api: u32) -> PathBuf {
        let dir = root.join("plugins").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(MANIFEST), format!("name = \"{name}\"\nversion = \"0.1.0\"\napi = {api}\nentry = \"init.lua\"\nhomepage = \"x\"\n")).unwrap();
        std::fs::write(dir.join("init.lua"), "-- 시험").unwrap();
        dir
    }

    fn run(root: &Path, no_plugins: bool, cli: &[PathBuf]) -> Found {
        discover(&Request { no_plugins, no_keymap: false, cli, screen: None, config: &root.join("config.toml"), plugins_dirs: &[root.join("plugins")] })
    }

    fn labels(f: &Found) -> Vec<&str> {
        f.plugins.iter().map(|p| p.label.as_str()).collect()
    }

    #[test]
    fn default_plugin_when_no_config() {
        let t = tmp("default");
        assert!(run(&t, false, &[]).plugins.is_empty(), "설치되지 않았으면 내장 키맵, 알림도 없다");
        assert!(run(&t, false, &[]).notices.is_empty());
        install(&t, "porchr-nvim", PLUGIN_API);
        let f = run(&t, false, &[]);
        assert_eq!(labels(&f), vec!["porchr-nvim 0.1.0"]);
        assert_eq!(f.plugins[0].entry, t.join("plugins/porchr-nvim/init.lua"));
        assert!(run(&t, true, &[]).plugins.is_empty(), "--no-plugins는 기본 플러그인도 끈다");
        // 설정 파일이 있어도 [ui] plugins 키가 없으면 기본 플러그인
        std::fs::write(t.join("config.toml"), "[claude]\n").unwrap();
        assert_eq!(labels(&run(&t, false, &[])), vec!["porchr-nvim 0.1.0"]);
    }

    #[test]
    fn plugins_next_to_the_binary_after_the_data_dir() {
        // Homebrew: <prefix>/bin/porchr-ui, <prefix>/share/porchr/plugins/porchr-nvim (ADR-0029)
        let t = tmp("brew");
        let brew = t.join("Cellar/porchr/0.1.0");
        std::fs::create_dir_all(brew.join("bin")).unwrap();
        std::fs::write(brew.join("bin/porchr-ui"), "").unwrap();
        std::fs::create_dir_all(t.join("bin")).unwrap();
        std::os::unix::fs::symlink(brew.join("bin/porchr-ui"), t.join("bin/porchr-ui")).unwrap();
        let data = t.join("data/plugins");
        let dirs = plugin_dirs(data.clone(), Some(t.join("bin/porchr-ui")));
        assert_eq!(dirs.len(), 3, "{dirs:?}");
        assert_eq!(dirs[0], data, "데이터 폴더가 먼저");
        assert_eq!(dirs[1], std::fs::canonicalize(&brew).unwrap().join("share/porchr/plugins"), "링크를 푼 실행 파일 옆");
        assert_eq!(dirs[2], t.join("share/porchr/plugins"), "부른 경로 옆 (brew가 share를 prefix에 링크한다)");
        // ~/.local/bin/porchr-ui 옆은 데이터 폴더와 같은 곳이라 한 번만
        std::fs::create_dir_all(t.join("home/.local/share/porchr/plugins")).unwrap();
        std::fs::create_dir_all(t.join("home/.local/bin")).unwrap();
        let local = t.join("home/.local/share/porchr/plugins");
        assert_eq!(plugin_dirs(local.clone(), Some(t.join("home/.local/bin/porchr-ui"))), vec![local]);

        let found = |dirs: &[PathBuf]| discover(&Request { no_plugins: false, no_keymap: false, cli: &[], screen: None, config: &t.join("config.toml"), plugins_dirs: dirs });
        let in_brew = brew.join("share/porchr/plugins/porchr-nvim");
        std::fs::create_dir_all(&in_brew).unwrap();
        std::fs::write(in_brew.join(MANIFEST), format!("name = \"porchr-nvim\"\nversion = \"0.1.0\"\napi = {PLUGIN_API}\n")).unwrap();
        std::fs::write(in_brew.join("init.lua"), "").unwrap();
        let f = found(&dirs);
        assert_eq!(f.plugins.len(), 1, "{f:?}");
        assert!(f.plugins[0].entry.ends_with("Cellar/porchr/0.1.0/share/porchr/plugins/porchr-nvim/init.lua"), "{f:?}");
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = [\"porchr-nvim\"]\n").unwrap();
        assert_eq!(found(&dirs).plugins.len(), 1, "이름으로 고른 것도 실행 파일 옆에서 찾는다");
        std::fs::remove_file(t.join("config.toml")).unwrap();
        // 데이터 폴더에도 있으면 그것 (사용자가 깐 것이 먼저)
        std::fs::create_dir_all(data.parent().unwrap()).unwrap();
        let mine = install(&t.join("data"), "porchr-nvim", PLUGIN_API);
        assert_eq!(found(&dirs).plugins[0].entry, mine.join("init.lua"));
        // 앞 폴더의 것을 읽을 수 없으면(옛 API, brew로 옮기고 남은 복사본) 알리고 다음 폴더의 것 (검토 U1)
        install(&t.join("data"), "porchr-nvim", PLUGIN_API - 1);
        let f = found(&dirs);
        assert_eq!(f.plugins.len(), 1, "{f:?}");
        assert!(f.plugins[0].entry.ends_with("Cellar/porchr/0.1.0/share/porchr/plugins/porchr-nvim/init.lua"), "{f:?}");
        assert_eq!(f.notices.len(), 1, "{f:?}");
        assert!(f.notices[0].contains(&format!("API {}", PLUGIN_API - 1)) && f.notices[0].contains("Cellar/porchr/0.1.0/share"), "건너뛴 까닭과 대신 읽은 곳: {f:?}");
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = [\"porchr-nvim\"]\n").unwrap();
        assert!(found(&dirs).plugins[0].entry.ends_with("share/porchr/plugins/porchr-nvim/init.lua"), "이름으로 고른 것도");
        std::fs::remove_file(t.join("config.toml")).unwrap();
        // 어디서도 읽을 수 없으면 앞 폴더의 까닭 하나만
        std::fs::remove_dir_all(&in_brew).unwrap();
        let f = found(&dirs);
        assert!(f.plugins.is_empty() && f.notices.len() == 1, "{f:?}");
        assert!(f.notices[0].contains(&format!("API {}", PLUGIN_API - 1)), "{f:?}");
    }

    #[test]
    fn config_list_names_and_paths() {
        let t = tmp("config");
        install(&t, "porchr-nvim", PLUGIN_API);
        let other = install(&t, "other", PLUGIN_API);
        let lua = t.join("mine.lua");
        std::fs::write(&lua, "-- 내 것").unwrap();
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = []\n").unwrap();
        assert!(run(&t, false, &[]).plugins.is_empty(), "빈 목록이면 기본 플러그인도 켜지 않는다");
        std::fs::write(t.join("config.toml"), format!("[ui]\nplugins = [\"other\", \"./mine.lua\", \"{}\", \"없음\"]\n", other.display())).unwrap();
        let f = run(&t, false, &[]);
        assert_eq!(labels(&f), vec!["other 0.1.0", &short_label(&lua)], "같은 플러그인은 한 번만");
        assert_eq!(f.notices.len(), 1, "{:?}", f.notices);
        assert!(f.notices[0].contains("없음"), "{:?}", f.notices);
    }

    #[test]
    fn api_mismatch_is_skipped_with_notice() {
        let t = tmp("api");
        install(&t, "porchr-nvim", PLUGIN_API + 1);
        let f = run(&t, false, &[]);
        assert!(f.plugins.is_empty());
        assert!(f.notices[0].contains(&format!("API {}", PLUGIN_API + 1)) && f.notices[0].contains(&format!("API {PLUGIN_API}")), "{:?}", f.notices);
        // --plugin으로 시작 파일을 직접 줘도 옆의 매니페스트를 본다
        let f = run(&t, false, &[t.join("plugins/porchr-nvim/init.lua")]);
        assert!(f.plugins.is_empty(), "{:?}", f.plugins);
        assert!(f.notices[0].contains(&format!("API {}", PLUGIN_API + 1)));
    }

    #[test]
    fn cli_plugin_replaces_default_and_adds_to_config() {
        let t = tmp("cli");
        install(&t, "porchr-nvim", PLUGIN_API);
        let lua = t.join("x.lua");
        std::fs::write(&lua, "-- x").unwrap();
        let f = run(&t, false, std::slice::from_ref(&lua));
        assert_eq!(f.plugins.len(), 1, "--plugin을 주면 기본 플러그인은 켜지 않는다");
        assert!(f.plugins[0].entry.ends_with("x.lua"));
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = [\"porchr-nvim\"]\n").unwrap();
        let f = run(&t, false, &[lua.clone(), t.join("plugins/porchr-nvim/init.lua")]);
        assert_eq!(labels(&f), vec!["porchr-nvim 0.1.0", &short_label(&std::fs::canonicalize(&lua).unwrap())], "설정 목록 뒤에 더하고 겹치면 한 번");
        std::fs::remove_file(t.join("config.toml")).unwrap();
        let f = run(&t, false, &[t.join("없는.lua")]);
        assert!(f.plugins.is_empty() && f.notices[0].contains("없어서"), "{f:?}");
    }

    #[test]
    fn broken_manifest_and_entry() {
        let t = tmp("broken");
        let dir = t.join("plugins/porchr-nvim");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(run(&t, false, &[]).notices[0].contains("매니페스트"), "매니페스트가 없다");
        std::fs::write(dir.join(MANIFEST), "name = \"porchr-nvim\"\n").unwrap();
        assert!(run(&t, false, &[]).notices[0].contains("잘못"), "필수 필드가 없다");
        std::fs::write(dir.join(MANIFEST), format!("name = \"porchr-nvim\"\nversion = \"1\"\napi = {PLUGIN_API}\nentry = \"../x.lua\"\n")).unwrap();
        assert!(run(&t, false, &[]).notices[0].contains("상대 경로"));
        std::fs::write(dir.join(MANIFEST), format!("name = \"porchr-nvim\"\nversion = \"1\"\napi = {PLUGIN_API}\n")).unwrap();
        assert!(run(&t, false, &[]).notices[0].contains("시작 파일"), "entry 기본값 init.lua가 없다");
        std::fs::write(t.join("config.toml"), "[ui]\nplugin = []\n").unwrap();
        std::fs::write(dir.join("init.lua"), "").unwrap();
        let f = run(&t, false, &[]);
        assert!(f.notices[0].contains("설정 파일 오류"), "{:?}", f.notices);
        assert_eq!(labels(&f), vec!["porchr-nvim 1"], "설정이 고장 나면 기본값으로");
    }

    fn install_kind(root: &Path, name: &str, kind: &str, style: &str) -> PathBuf {
        let dir = install(root, name, PLUGIN_API);
        let mut m = std::fs::read_to_string(dir.join(MANIFEST)).unwrap();
        m.push_str(&format!("kind = \"{kind}\"\n"));
        if !style.is_empty() {
            m.push_str(&format!("style = \"{style}\"\n"));
        }
        std::fs::write(dir.join(MANIFEST), m).unwrap();
        dir
    }

    /// 화면 묶음 하나 (`plugins` 차례로 플러그인 폴더)
    fn install_bundle(root: &Path, name: &str, plugins: &[&str], api: u32) -> PathBuf {
        let dir = root.join("plugins").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let list = plugins.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(", ");
        std::fs::write(dir.join(BUNDLE_MANIFEST), format!("name = \"{name}\"\nversion = \"0.1.0\"\napi = {api}\nplugins = [{list}]\nkeymaps = []\n")).unwrap();
        for p in plugins {
            let pd = dir.join(p);
            std::fs::create_dir_all(&pd).unwrap();
            std::fs::write(pd.join(MANIFEST), format!("name = \"{p}\"\nversion = \"0.2.0\"\napi = {PLUGIN_API}\nkind = \"screen\"\n")).unwrap();
            std::fs::write(pd.join("init.lua"), "").unwrap();
        }
        dir
    }

    fn run_with(root: &Path, no_keymap: bool, cli: &[PathBuf], screen: Option<&Path>) -> Found {
        discover(&Request { no_plugins: false, no_keymap, cli, screen, config: &root.join("config.toml"), plugins_dirs: &[root.join("plugins")] })
    }

    #[test]
    fn screen_bundle_after_the_keymap_plugin_and_before_others() {
        let t = tmp("bundle");
        install_kind(&t, "porchr-nvim", "keymap", "nvim");
        install_bundle(&t, DEFAULT_BUNDLE, &["theme", "layout"], PLUGIN_API);
        let other = install(&t, "other", PLUGIN_API);
        std::fs::write(t.join("config.toml"), format!("[ui]\nplugins = [\"{}\", \"porchr-nvim\"]\n", other.display())).unwrap();
        let f = run_with(&t, false, &[], None);
        assert_eq!(labels(&f), vec!["porchr-nvim 0.1.0", "porchr-code.theme 0.2.0", "porchr-code.layout 0.2.0", "other 0.1.0"], "{f:?}");
        assert_eq!(f.plugins[0].keymap.as_deref(), Some("nvim"));
        assert_eq!(f.plugins[1].bundle.as_deref(), Some(DEFAULT_BUNDLE));
        assert!(f.plugins[3].bundle.is_none() && f.plugins[3].keymap.is_none());
        // --no-keymap: 조작 플러그인만 빠진다 (알림 없이)
        let f = run_with(&t, true, &[], None);
        assert_eq!(labels(&f), vec!["porchr-code.theme 0.2.0", "porchr-code.layout 0.2.0", "other 0.1.0"], "{f:?}");
        assert!(f.notices.is_empty(), "{f:?}");
        // --no-plugins는 화면 묶음도 없다
        assert!(run(&t, true, &[]).plugins.is_empty());
        // [ui] disable: 하나 / 묶음 전체
        std::fs::write(t.join("config.toml"), "[ui]\ndisable = [\"porchr-code.theme\"]\n").unwrap();
        assert_eq!(labels(&run_with(&t, false, &[], None)), vec!["porchr-nvim 0.1.0", "porchr-code.layout 0.2.0"]);
        std::fs::write(t.join("config.toml"), "[ui]\ndisable = [\"porchr-code\"]\n").unwrap();
        assert_eq!(labels(&run_with(&t, false, &[], None)), vec!["porchr-nvim 0.1.0"]);
        // 검토 R12: 묶음에 없는 이름(오타)은 알린다, 고장 난 설정 파일은 한 번만 알린다
        std::fs::write(t.join("config.toml"), "[ui]\ndisable = [\"porchr-code.thme\", \"other.x\"]\n").unwrap();
        let f = run_with(&t, false, &[], None);
        assert_eq!(f.notices.len(), 1, "{f:?}");
        assert!(f.notices[0].contains("porchr-code.thme"), "{f:?}");
        std::fs::write(t.join("config.toml"), "[ui]\nnope = 1\n").unwrap();
        assert_eq!(run_with(&t, false, &[], None).notices.len(), 1, "설정 파일 오류는 한 번");
        // --plugin은 화면 묶음을 끄지 않는다 (기본 조작 플러그인만 켜지 않는다)
        std::fs::remove_file(t.join("config.toml")).unwrap();
        let f = run_with(&t, false, std::slice::from_ref(&other), None);
        assert_eq!(labels(&f), vec!["porchr-code.theme 0.2.0", "porchr-code.layout 0.2.0", "other 0.1.0"], "{f:?}");
    }

    #[test]
    fn screen_flag_replaces_the_installed_bundle() {
        let t = tmp("screen");
        install_bundle(&t, DEFAULT_BUNDLE, &["theme"], PLUGIN_API);
        let dev = install_bundle(&t.join("dev"), "mine", &["look"], PLUGIN_API);
        std::fs::create_dir_all(t.join("dev")).ok();
        let f = run_with(&t, false, &[], Some(&dev));
        assert_eq!(labels(&f), vec!["mine.look 0.2.0"], "{f:?}");
        // 묶음이 없는 폴더면 알리고 묶음 없이
        let f = run_with(&t, false, &[], Some(&t.join("없는")));
        assert!(f.plugins.is_empty() && f.notices[0].contains("porchr-bundle.toml"), "{f:?}");
        // 판이 다른 묶음은 알리고 건너뛴다
        install_bundle(&t.join("old"), "old", &["x"], PLUGIN_API - 1);
        let f = run_with(&t, false, &[], Some(&t.join("old/plugins/old")));
        assert!(f.plugins.is_empty() && f.notices[0].contains(&format!("API {}", PLUGIN_API - 1)), "{f:?}");
        // 검토 R11: 묶음의 plugins에 조작 플러그인이 있으면 건너뛴다 (조작 플러그인은 하나만)
        let km = install_bundle(&t.join("km"), "kmb", &["look", "keys"], PLUGIN_API);
        let mf = km.join("keys").join(MANIFEST);
        std::fs::write(&mf, format!("{}kind = \"keymap\"\n", std::fs::read_to_string(&mf).unwrap().replace("kind = \"screen\"\n", ""))).unwrap();
        let f = run_with(&t, false, &[], Some(&km));
        assert_eq!(labels(&f), vec!["kmb.look 0.2.0"], "{f:?}");
        assert!(f.notices.iter().any(|n| n.contains("keymaps")), "{f:?}");
        // 묶음 밖을 가리키는 폴더 이름은 읽지 않는다
        let bad = install_bundle(&t.join("bad"), "bad", &["ok"], PLUGIN_API);
        std::fs::write(bad.join(BUNDLE_MANIFEST), format!("name = \"bad\"\nversion = \"1\"\napi = {PLUGIN_API}\nplugins = [\"../ok\", \"ok\"]\n")).unwrap();
        let f = run_with(&t, false, &[], Some(&bad));
        assert_eq!(labels(&f), vec!["bad.ok 0.2.0"], "{f:?}");
        assert!(f.notices[0].contains("../ok"), "{f:?}");
    }

    #[test]
    fn only_one_keymap_plugin_the_last_one() {
        let t = tmp("keymap");
        let a = install_kind(&t, "porchr-nvim", "keymap", "nvim");
        let b = install_kind(&t, "mine", "keymap", "normal");
        let f = run_with(&t, false, &[a.clone(), b.clone()], None);
        assert_eq!(labels(&f), vec!["mine 0.1.0"], "{f:?}");
        assert_eq!(f.plugins[0].keymap.as_deref(), Some("normal"));
        assert_eq!(f.notices.len(), 1);
        assert!(f.notices[0].contains("porchr-nvim 0.1.0") && f.notices[0].contains("mine 0.1.0"), "{f:?}");
        // 모르는 kind는 매니페스트가 잘못된 것 (건너뛴다)
        let c = install_kind(&t, "typo", "keymaps", "");
        let f = run_with(&t, false, &[c], None);
        assert!(f.plugins.is_empty() && f.notices[0].contains("keymaps"), "{f:?}");
    }

    #[test]
    fn user_init_lua_next_to_the_config_is_read_last_unless_no_plugins() {
        let t = tmp("user-init");
        install(&t, "porchr-nvim", PLUGIN_API);
        assert!(run(&t, false, &[]).user_init.is_none(), "없으면 없다 (porchr는 만들지 않는다)");
        let user = t.join(USER_INIT);
        std::fs::write(&user, "-- 내 키").unwrap();
        let f = run(&t, false, &[]);
        assert_eq!(f.user_init.as_ref().map(|u| u.entry.clone()), Some(user.clone()), "기본 플러그인과 같이");
        assert_eq!(f.plugins.len(), 1);
        assert!(run(&t, true, &[]).user_init.is_none(), "--no-plugins면 읽지 않는다");
        let other = install(&t, "other", PLUGIN_API);
        assert!(run(&t, false, &[other]).user_init.is_some(), "--plugin만 줘도 읽는다");
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = []\n").unwrap();
        assert!(run(&t, false, &[]).user_init.is_some(), "플러그인을 껐어도 사용자 파일은 읽는다 (내장 키맵 위에)");
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = [\"./init.lua\"]\n").unwrap();
        let f = run(&t, false, &[]);
        assert!(f.user_init.is_none() && f.plugins.len() == 1, "목록에 이미 있으면 두 번 읽지 않는다: {f:?}");
    }

    /// 화면 묶음 하나에 조작 플러그인 폴더도 (`keymaps`)
    fn install_bundle_keymaps(root: &Path, name: &str, plugins: &[&str], keymaps: &[&str]) -> PathBuf {
        let dir = install_bundle(root, name, plugins, PLUGIN_API);
        let list = keymaps.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(", ");
        let m = std::fs::read_to_string(dir.join(BUNDLE_MANIFEST)).unwrap().replace("keymaps = []", &format!("keymaps = [{list}]"));
        std::fs::write(dir.join(BUNDLE_MANIFEST), m).unwrap();
        for k in keymaps {
            let kd = dir.join(k);
            std::fs::create_dir_all(&kd).unwrap();
            std::fs::write(kd.join(MANIFEST), format!("name = \"{k}\"\nversion = \"0.3.0\"\napi = {PLUGIN_API}\nkind = \"keymap\"\nstyle = \"normal\"\n")).unwrap();
            std::fs::write(kd.join("init.lua"), "").unwrap();
        }
        dir
    }

    fn answered(root: &Path, cli: &[PathBuf], answer: Option<&str>) -> Found {
        discover_with(&Request { no_plugins: false, no_keymap: false, cli, screen: None, config: &root.join("config.toml"), plugins_dirs: &[root.join("plugins")] }, answer)
    }

    /// 조작 플러그인 차례 (로드맵 UP-7): 적은 것(--plugin·[ui] plugins: 그 안에 조작 플러그인이 없어도) > 처음 실행 답(기본 자리) > 기본 porchr-nvim.
    /// 답·[ui] plugins에 화면 묶음 안 이름(`porchr-code.keymap`), [ui] disable로 끈 것은 읽지 않는다
    #[test]
    fn keymap_answer_comes_after_written_ones_and_before_the_default() {
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let t = tmp("answer");
        let nvim = install_kind(&t, "porchr-nvim", "keymap", "nvim");
        install_bundle_keymaps(&t, DEFAULT_BUNDLE, &["theme"], &["keymap"]);
        let f = answered(&t, &[], None);
        assert_eq!((labels(&f), f.keymap_from), (vec!["porchr-nvim 0.1.0", "porchr-code.theme 0.2.0"], KeymapFrom::Default), "답이 없으면 기본");
        let f = answered(&t, &[], Some("porchr-code.keymap"));
        assert_eq!((labels(&f), f.keymap_from), (vec!["porchr-code.keymap 0.3.0", "porchr-code.theme 0.2.0"], KeymapFrom::Answer), "답이 기본보다 먼저: {f:?}");
        assert_eq!((f.plugins[0].keymap.as_deref(), f.plugins[0].name.as_deref(), f.plugins[0].bundle.as_deref()), (Some("normal"), Some("porchr-code.keymap"), Some(DEFAULT_BUNDLE)));
        assert!(f.notices.is_empty(), "{f:?}");
        assert_eq!(answered(&t, &[], Some("porchr-nvim")).keymap_from, KeymapFrom::Answer, "설치한 이름도 답");
        let f = answered(&t, &[], Some("없는-것"));
        assert_eq!((labels(&f)[0], f.keymap_from), ("porchr-nvim 0.1.0", KeymapFrom::Default), "찾지 못한 답은 알리고 기본: {f:?}");
        assert!(f.notices.iter().any(|n| n.contains("없는-것") && n.contains("깔려 있지 않다")), "{f:?}");
        // --plugin의 조작 플러그인이 이긴다
        let f = answered(&t, &[nvim.clone()], Some("porchr-code.keymap"));
        assert_eq!((labels(&f)[0], f.keymap_from), ("porchr-nvim 0.1.0", KeymapFrom::Cli), "{f:?}");
        // 조작 플러그인이 아닌 --plugin만이어도 적은 것이 이긴다: 답도 기본도 켜지 않는다 (지금까지처럼 내장 키맵)
        let other = install(&t, "other", PLUGIN_API);
        let f = answered(&t, &[other.clone()], Some("porchr-code.keymap"));
        assert_eq!((labels(&f), f.keymap_from), (vec!["porchr-code.theme 0.2.0", "other 0.1.0"], KeymapFrom::Cli), "{f:?}");
        // [ui] plugins에 적은 조작 플러그인 (화면 묶음 안 이름도)이 이긴다
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = [\"porchr-code.keymap\"]\n").unwrap();
        let f = answered(&t, &[], Some("porchr-nvim"));
        assert_eq!((labels(&f)[0], f.keymap_from), ("porchr-code.keymap 0.3.0", KeymapFrom::Config), "{f:?}");
        assert!(f.notices.is_empty(), "{f:?}");
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = [\"other\"]\n").unwrap();
        let f = answered(&t, &[], Some("porchr-nvim"));
        assert_eq!((labels(&f), f.keymap_from), (vec!["porchr-code.theme 0.2.0", "other 0.1.0"], KeymapFrom::Config), "적은 목록에 조작 플러그인이 없어도 답은 쓰지 않는다: {f:?}");
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = []\n").unwrap();
        let f = answered(&t, &[], Some("porchr-nvim"));
        assert_eq!((labels(&f), f.keymap_from), (vec!["porchr-code.theme 0.2.0"], KeymapFrom::Config), "[ui] plugins = []는 내장 키맵 (답도 없이): {f:?}");
        // [ui] disable로 끈 묶음 조작 플러그인은 답이어도 읽지 않는다 (알리고 기본)
        std::fs::write(t.join("config.toml"), "[ui]\ndisable = [\"porchr-code.keymap\"]\n").unwrap();
        let f = answered(&t, &[], Some("porchr-code.keymap"));
        assert_eq!((labels(&f)[0], f.keymap_from), ("porchr-nvim 0.1.0", KeymapFrom::Default), "{f:?}");
        assert!(f.notices.iter().any(|n| n.contains("[ui] disable")), "{f:?}");
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = [\"porchr-code.keymap\"]\ndisable = [\"porchr-code\"]\n").unwrap();
        let f = answered(&t, &[], None);
        assert!(f.plugins.is_empty() && f.notices.iter().any(|n| n.contains("[ui] disable")), "묶음을 끄면 [ui] plugins의 묶음 조작 플러그인도: {f:?}");
        std::fs::write(t.join("config.toml"), "[ui]\nplugins = [\"porchr-code.nope\"]\n").unwrap();
        assert!(answered(&t, &[], None).notices.iter().any(|n| n.contains("porchr-code.nope")), "묶음의 keymaps에 없는 이름은 설치한 이름으로 찾다 알린다");
        let f = discover_with(&Request { no_plugins: false, no_keymap: true, cli: &[], screen: None, config: &t.join("없음.toml"), plugins_dirs: &[t.join("plugins")] }, Some("porchr-nvim"));
        assert_eq!((labels(&f), f.keymap_from), (vec!["porchr-code.theme 0.2.0"], KeymapFrom::None), "--no-keymap이면 답도 읽지 않는다");
    }


    /// 깔린 조작 플러그인 목록 (처음 실행 창의 조작 고르기, 로드맵 UP-7): 설치 폴더의 조작 플러그인 + 화면 묶음 keymaps, 이름 차례, 설명은 그 언어로
    #[test]
    fn keymap_choices_list_installed_and_bundle_keymaps_by_name() {
        let t = tmp("choices");
        let nvim = install_kind(&t, "porchr-nvim", "keymap", "nvim");
        let m = std::fs::read_to_string(nvim.join(MANIFEST)).unwrap() + "[description]\nen = \"Like nvim\"\nko = \"nvim처럼\"\n";
        std::fs::write(nvim.join(MANIFEST), m).unwrap();
        install(&t, "not-keymap", PLUGIN_API);
        let code = install_bundle_keymaps(&t, DEFAULT_BUNDLE, &["theme"], &["keymap"]);
        let km = code.join("keymap").join(MANIFEST);
        std::fs::write(&km, std::fs::read_to_string(&km).unwrap() + "description = \"Like Claude Code\"\n").unwrap();
        let req = Request { no_plugins: false, no_keymap: false, cli: &[], screen: None, config: &t.join("config.toml"), plugins_dirs: &[t.join("plugins")] };
        let c = keymap_choices(&req, "ko");
        let got: Vec<(&str, &str, &str)> = c.iter().map(|k| (k.name.as_str(), k.style.as_str(), k.description.as_str())).collect();
        assert_eq!(got, vec![("porchr-code.keymap", "normal", "Like Claude Code"), ("porchr-nvim", "nvim", "nvim처럼")], "이름 차례, 조작 플러그인만");
        assert_eq!(keymap_choices(&req, "fr")[1].description, "Like nvim", "모르는 언어는 영어");
        std::fs::write(t.join("config.toml"), "[ui]\ndisable = [\"porchr-code.keymap\"]\n").unwrap();
        assert_eq!(keymap_choices(&req, "ko").len(), 1, "[ui] disable로 끈 묶음 조작 플러그인은 뺀다");
        let off = Request { no_plugins: true, ..req };
        assert!(keymap_choices(&off, "ko").is_empty(), "--no-plugins면 없다");
    }

}
