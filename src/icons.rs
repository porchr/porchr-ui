//! 아이콘 세트: 엔진은 `plain`(기본, 어느 글꼴에나 있는 글리프. 옛 판과 같다)만 갖고, 다른 세트는 플러그인이
//! 이름을 붙여 정의한다 (`porchr.icons.set(name, { 아이콘 이름 = 글리프, … })`, 같은 이름으로 또 부르면 더한다). `nerd`(Nerd Font 글리프)는
//! 화면 묶음 porchr-code의 theme 플러그인이 정의한다. 쓰는 세트: `[ui] icons` > 플러그인 `porchr.opt.icons` > `plain` (없는 세트면 알리고 plain).
//! 프로그램은 nerd font가 깔렸는지 알 수 없어서 사용자가 켠다. 글꼴 자체는 터미널 몫이다 (Ghostty `font-family`).
//!
//! 세트에 없는 아이콘은 plain 글리프. 글리프는 한 칸이거나 빈 글이어야 한다 (Private Use Area는 한 칸으로 센다, unicode-width).
//! 아이콘 뒤에는 늘 빈칸을 둔다 (글꼴에 따라 글리프가 한 칸보다 조금 넓게 그려져도 다음 글자를 덮지 않게).
//! 도구 종류 아이콘(`ToolKindRead` …, 없는 종류는 `ToolKindOther`)은 세트가 정했을 때만 상태 아이콘 뒤에 붙는다 (plain에는 없다).
//! 커서 ❯, 블록 막대 ▌, 구분선, 표·코드 틀, 생각 블록 ▸ ▾, 계획 항목은 세트와 상관없다.
//! 부품 플러그인의 아이콘은 그 플러그인 것이다: 세트가 부품 아이콘 이름도 받아(트리의 `FolderOpen`·`FolderClosed`·`Picked` 등) 플러그인이
//! `porchr.icons.get(이름, 기본값)`으로 읽는다. 옮기는 동안의 내장 부품(알림)은 여기 이름을 쓴다
//!
//! **도는 아이콘** (에이전트 줄의 턴 진행, 트리·buffer 줄·고르기 창의 도는 세션): 모든 세트가 점자 스피너
//! `⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏`(한 방향으로 돈다, 80ms마다)이다 (세트가 바꾸지 않는다). 점자는 흔한 고정폭 글꼴에 있고
//! Ghostty 같은 터미널은 글꼴 없이 직접 그려 칸 가운데에 있다 (전의 `· ✢ ✳ ✶ ✻ ✽`는 흔한 글꼴에 없어 칸마다 대체 글꼴이 달라
//! 쏠려 보였다). 지금 칸은 시각으로 정하고(`spinner`), 화면 플러그인은 조각의 `anim`(같은 시작·80ms)으로 돌리고, 엔진은 그 칸 때에 깨어나 다시 그린다 (`tick`: 엔진이 그리는
//! 도는 아이콘은 없다. `porchr.icons.get("SessionRunning")`은 지금 칸)

use porchr_proto::ToolKind;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// 도는 아이콘의 칸 (점자 스피너). 한 방향으로 돈다
const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
/// 한 칸의 시간 (점자 스피너에 흔한 값)
const SPINNER_STEP: Duration = Duration::from_millis(80);
/// 시험은 한 칸(⠼)에 멈춰 둔다 (그린 화면이 시각에 따라 바뀌지 않게)
#[cfg(test)]
const FROZEN_DEFAULT: Option<usize> = Some(4);
#[cfg(not(test))]
const FROZEN_DEFAULT: Option<usize> = None;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// 세션 상태 (트리, 고르기 창): 쉼, 답 대기(뒤에 수), 끝남. 도는 세션의 도는 아이콘은 `spinner`
    SessionIdle,
    SessionWaiting,
    SessionExited,
    /// 도구 상태
    ToolRunning,
    ToolDone,
    ToolFailed,
    ToolUnknown,
    /// 블록 머리표
    Plan,
    Permission,
    Question,
    Error,
    /// 받은 글·sub의 끝 보고 블록 머리 (세션 우편함)
    Mail,
    MailReport,
    /// 흐름: 사용자의 문(권한 요청 블록 머리), 앞 단계 보고 블록 머리
    FlowGate,
    FlowReport,
    /// 이름 앞 세션 출처 (트리·머리줄·세션 고르기, porchr#10): fork한 세션(porchr 세션 fork, fork로 이어받기), 이어받은 세션
    Forked,
    Adopted,
    /// 사용량 한도 자동 이어 가기 줄: 기다리는 중, 이어 갔다, 그만둠
    AutoWaiting,
    AutoContinued,
    AutoStopped,
    /// 알림 창 제목 (주의·오류. plain에는 없다)
    NotifyWarn,
    NotifyError,
}

/// 세트가 바꿀 수 있는 아이콘의 이름 (`porchr.icons.set`의 키). 도는 아이콘(SessionRunning)은 없다. 진행 줄·작업 줄의 아이콘
/// (`AgentWaiting`·`Background`·`Subs`)은 화면 플러그인 porchr-code statusline의 것이다
const NAMES: &[(&str, Icon)] = &[
    ("SessionIdle", Icon::SessionIdle),
    ("SessionWaiting", Icon::SessionWaiting),
    ("SessionExited", Icon::SessionExited),
    ("ToolRunning", Icon::ToolRunning),
    ("ToolDone", Icon::ToolDone),
    ("ToolFailed", Icon::ToolFailed),
    ("ToolUnknown", Icon::ToolUnknown),
    ("Plan", Icon::Plan),
    ("Permission", Icon::Permission),
    ("Question", Icon::Question),
    ("Error", Icon::Error),
    ("Mail", Icon::Mail),
    ("MailReport", Icon::MailReport),
    ("FlowGate", Icon::FlowGate),
    ("FlowReport", Icon::FlowReport),
    ("Forked", Icon::Forked),
    ("Adopted", Icon::Adopted),
    ("AutoWaiting", Icon::AutoWaiting),
    ("AutoContinued", Icon::AutoContinued),
    ("AutoStopped", Icon::AutoStopped),
    ("NotifyWarn", Icon::NotifyWarn),
    ("NotifyError", Icon::NotifyError),
];

/// 도구 종류 아이콘의 이름 (`ToolKind<이름>`)
const KINDS: &[(&str, ToolKind)] = &[
    ("ToolKindRead", ToolKind::Read),
    ("ToolKindEdit", ToolKind::Edit),
    ("ToolKindDelete", ToolKind::Delete),
    ("ToolKindMove", ToolKind::Move),
    ("ToolKindSearch", ToolKind::Search),
    ("ToolKindExecute", ToolKind::Execute),
    ("ToolKindThink", ToolKind::Think),
    ("ToolKindFetch", ToolKind::Fetch),
    ("ToolKindSwitchMode", ToolKind::SwitchMode),
];
/// 다른 종류·모르는 종류
const KIND_OTHER: &str = "ToolKindOther";

/// 엔진이 아는 이름인가 (아이콘 이름이나 도구 종류 이름)
pub fn known_name(n: &str) -> bool {
    NAMES.iter().any(|(k, _)| *k == n) || KINDS.iter().any(|(k, _)| *k == n) || n == KIND_OTHER
}

/// 세트가 받는 이름인가: 엔진 이름이거나 부품 플러그인의 아이콘 이름 (이름표와 같은 꼴 `[A-Z][A-Za-z0-9]*`).
/// 부품 아이콘(트리의 `FolderOpen` 등)은 그 플러그인이 `porchr.icons.get(이름, 기본값)`으로 읽는다
pub fn set_name_ok(n: &str) -> bool {
    known_name(n) || (n.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && n.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// 이름으로 지금 세트의 글리프 (`porchr.icons.get`): 세트에 있으면 그것, 엔진 아이콘이면 plain 글리프, 아니면 None.
/// 도는 아이콘(SessionRunning)은 지금 칸
pub fn get_named(n: &str) -> Option<&'static str> {
    if n == "SessionRunning" {
        return Some(spinner());
    }
    active_glyph(n).or_else(|| NAMES.iter().find(|(k, _)| *k == n).map(|(_, i)| i.plain()))
}

impl Icon {
    fn plain(self) -> &'static str {
        match self {
            Icon::SessionIdle => "·",
            Icon::SessionWaiting => "?",
            Icon::SessionExited => "○",
            Icon::ToolRunning => "…",
            Icon::ToolDone => "✓",
            Icon::ToolFailed => "✗",
            Icon::ToolUnknown => "?",
            Icon::Plan => "☰",
            Icon::Permission => "⚑",
            Icon::Question => "?",
            Icon::Error => "!",
            Icon::Mail => "✉",
            Icon::MailReport => "↩",
            Icon::FlowGate => "⇥",
            Icon::FlowReport => "⇤",
            Icon::Forked => "⑂",
            Icon::Adopted => "⤷",
            Icon::AutoWaiting => "⏸",
            Icon::AutoContinued => "▶",
            Icon::AutoStopped => "■",
            Icon::NotifyWarn | Icon::NotifyError => "",
        }
    }
}

/// 플러그인이 정의한 세트 하나: 정의한 플러그인마다 한 층 (뒤 층이 이긴다. 고장 난 플러그인의 층만 지운다)
#[derive(Default)]
struct Set {
    layers: Vec<(Option<usize>, HashMap<String, &'static str>)>,
}

impl Set {
    fn glyph(&self, name: &str) -> Option<&'static str> {
        self.layers.iter().rev().find_map(|(_, m)| m.get(name).copied())
    }
}

thread_local! {
    /// 아이콘 묶음이 바뀐 횟수 (대화 창이 그린 줄을 다시 쓸지 본다, view.rs `transcript_rows`)
    static GEN: Cell<u64> = const { Cell::new(0) };
    /// 쓰는 세트 이름 ("plain"이면 엔진 글리프)
    static ACTIVE: RefCell<String> = RefCell::new(PLAIN.to_string());
    /// 플러그인이 정의한 세트들
    static SETS: RefCell<HashMap<String, Set>> = RefCell::new(HashMap::new());
    /// 지금 읽는 플러그인 (차례 번호)
    static LOADING: Cell<Option<usize>> = const { Cell::new(None) };
    /// 도는 아이콘을 한 칸에 멈춰 둔다 (시험)
    static FROZEN: Cell<Option<usize>> = const { Cell::new(FROZEN_DEFAULT) };
}

/// 시험: 도는 아이콘·도는 글을 멈추거나(`Some`) 시계대로 돌린다(`None`). 이 스레드만
#[cfg(test)]
pub fn set_frozen(v: Option<usize>) {
    FROZEN.with(|f| f.set(v));
}

/// 엔진의 세트 이름
pub const PLAIN: &str = "plain";

/// 도는 아이콘이 시작한 때 (모든 도는 아이콘이 같은 칸을 보인다)
fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// 도는 아이콘의 지금 칸
pub fn spinner() -> &'static str {
    let i = FROZEN.with(|f| f.get()).unwrap_or_else(|| (start().elapsed().as_millis() / SPINNER_STEP.as_millis()) as usize);
    SPINNER[i % SPINNER.len()]
}

/// 도는 글(플러그인 조각의 `anim`)의 지금 칸 번호: `ms`마다 하나씩 (도는 아이콘과 같은 시작. 시험은 0에 멈춰 둔다)
pub fn tick(ms: u64) -> usize {
    if FROZEN.with(|f| f.get()).is_some() {
        return 0;
    }
    (start().elapsed().as_millis() / ms.max(1) as u128) as usize
}

/// 도는 글의 다음 칸 때
pub fn tick_deadline(ms: u64) -> Instant {
    let step = ms.max(1) as u128;
    let next = (start().elapsed().as_millis() / step + 1) * step;
    start() + Duration::from_millis(next as u64)
}

#[cfg(test)]
pub fn freeze_spinner(at: Option<usize>) {
    FROZEN.with(|f| f.set(at));
}

/// 플러그인이 세트를 정의한다 (`porchr.icons.set`): 같은 이름의 세트에 더한다. 모르는 이름·두 칸 넘는 글리프는 오류
pub fn define(set: &str, glyphs: Vec<(String, String)>) -> Result<(), String> {
    if set.is_empty() {
        return Err(t!("icons.bad_set", name = set).into_owned());
    }
    let mut m = HashMap::new();
    for (k, v) in glyphs {
        if !set_name_ok(&k) {
            return Err(t!("icons.unknown", name = k).into_owned());
        }
        if v.chars().any(char::is_control) || crate::wrap::str_width(&v) > 1 {
            return Err(t!("icons.too_wide", name = k, glyph = v).into_owned());
        }
        m.insert(k, crate::panel::static_str(&v));
    }
    let owner = LOADING.get();
    changed();
    SETS.with(|s| {
        let mut s = s.borrow_mut();
        let layers = &mut s.entry(set.to_string()).or_default().layers;
        // 마지막 층이 같은 플러그인의 것이면 거기에 더한다 (되풀이해 불러도 층이 늘지 않게)
        match layers.last_mut() {
            Some((o, last)) if *o == owner => last.extend(m),
            _ => layers.push((owner, m)),
        }
    });
    Ok(())
}

/// 플러그인 하나를 읽기 시작한다 / 다 읽었다 (plugin.rs `load_each`)
pub fn plugin_begin(i: Option<usize>) {
    LOADING.set(i);
}

/// 플러그인이 정의한 세트를 모두 지우고 엔진 글리프로: 플러그인을 다시 읽을 때 (`porchr.reload()`)
fn changed() {
    GEN.with(|g| g.set(g.get() + 1));
}

/// 아이콘 묶음이 바뀐 횟수
pub fn generation() -> u64 {
    GEN.with(Cell::get)
}

pub fn reset_plugin_sets() {
    changed();
    SETS.with(|s| s.borrow_mut().clear());
    ACTIVE.with(|a| *a.borrow_mut() = PLAIN.to_string());
    LOADING.set(None);
}

/// 읽다가 고장 난 플러그인이 정의한 것을 되돌린다
pub fn plugin_drop(i: usize) {
    changed();
    SETS.with(|s| {
        let mut s = s.borrow_mut();
        for set in s.values_mut() {
            set.layers.retain(|(o, _)| *o != Some(i));
        }
        s.retain(|_, set| !set.layers.is_empty());
    });
}

/// 정의된 세트인가 (`plain`은 늘)
pub fn has_set(name: &str) -> bool {
    name == PLAIN || SETS.with(|s| s.borrow().contains_key(name))
}

/// 쓰는 세트를 바꾼다. 없는 세트면 false (그대로)
pub fn set_active(name: &str) -> bool {
    changed();
    if !has_set(name) {
        return false;
    }
    ACTIVE.with(|a| *a.borrow_mut() = name.to_string());
    true
}

/// 쓰는 세트 이름
pub fn name() -> String {
    ACTIVE.with(|a| a.borrow().clone())
}

/// 쓰는 세트에서 이름의 글리프 (plain이면 None)
fn active_glyph(key: &str) -> Option<&'static str> {
    ACTIVE.with(|a| {
        let a = a.borrow();
        if *a == PLAIN {
            return None;
        }
        SETS.with(|s| s.borrow().get(a.as_str()).and_then(|set| set.glyph(key)))
    })
}

/// 아이콘의 이름 (`porchr.icons.set`의 키, 꾸미기 고리 ctx의 `icon`). 도는 아이콘처럼 이름이 없으면 None
pub fn icon_name(i: Icon) -> Option<&'static str> {
    NAMES.iter().find(|(_, x)| *x == i).map(|(k, _)| *k)
}

/// 도구 종류 아이콘의 이름 (`ToolKindRead` …, 모르는 종류는 `ToolKindOther`)
pub fn tool_kind_name(kind: Option<ToolKind>) -> &'static str {
    KINDS.iter().find(|(_, k)| Some(*k) == kind).map(|(n, _)| *n).unwrap_or(KIND_OTHER)
}

/// 지금 세트의 아이콘 (세트에 없으면 plain)
pub fn get(i: Icon) -> &'static str {
    NAMES.iter().find(|(_, x)| *x == i).and_then(|(k, _)| active_glyph(k)).unwrap_or_else(|| i.plain())
}

/// 도구 종류 아이콘 (세트가 정했을 때만. plain이면 None): 도구 블록에서 상태 아이콘 뒤에 붙는다
pub fn tool_kind(kind: Option<ToolKind>) -> Option<&'static str> {
    let key = KINDS.iter().find(|(_, k)| Some(*k) == kind).map(|(n, _)| *n);
    key.and_then(active_glyph).or_else(|| active_glyph(KIND_OTHER))
}

/// 시험: 세트의 글리프 (없으면 None)
#[cfg(test)]
pub fn glyph_in(set: &str, key: &str) -> Option<&'static str> {
    SETS.with(|s| s.borrow().get(set).and_then(|x| x.glyph(key)))
}

/// 시험: 옮기기 전 nerd 표(`fixtures/icons-snapshot.tsv`, porchr-code theme 플러그인의 nerd 세트와 같다)로 "nerd" 세트를 정의하고 켜고 끈다
#[cfg(test)]
pub fn use_test_nerd(on: bool) {
    if !has_set("nerd") {
        let snap = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/icons-snapshot.tsv")).unwrap();
        let glyphs = snap.lines().map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f[0].to_string(), f[2].to_string())
        });
        define("nerd", glyphs.collect()).unwrap();
    }
    set_active(if on { "nerd" } else { PLAIN });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrap::str_width;

    const ALL: &[Icon] = &[
        Icon::SessionIdle,
        Icon::SessionWaiting,
        Icon::SessionExited,
        Icon::ToolRunning,
        Icon::ToolDone,
        Icon::ToolFailed,
        Icon::ToolUnknown,
        Icon::Plan,
        Icon::Permission,
        Icon::Question,
        Icon::Error,
        Icon::Mail,
        Icon::MailReport,
        Icon::FlowGate,
        Icon::FlowReport,
        Icon::Forked,
        Icon::Adopted,
    ];

    #[test]
    fn spinner_is_braille_in_every_set() {
        assert_eq!(get_named("SessionRunning"), Some("⠼"), "시험에서는 ⠼에 멈춰 있다");
        use_test_nerd(true);
        assert_eq!(get_named("SessionRunning"), Some("⠼"), "nerd도 같은 애니메이션");
        use_test_nerd(false);
        let frames: Vec<&str> = (0..SPINNER.len()).map(|i| {
            freeze_spinner(Some(i));
            spinner()
        }).collect();
        assert_eq!(frames.join(""), "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏", "한 방향으로 돈다");
        assert_eq!(SPINNER_STEP, Duration::from_millis(80));
        assert!(SPINNER.iter().all(|f| str_width(f) == 1), "한 칸");
        freeze_spinner(None);
        assert!(SPINNER.contains(&spinner()));
        freeze_spinner(FROZEN_DEFAULT);
    }

    #[test]
    fn every_icon_is_one_cell() {
        assert_eq!(name(), PLAIN, "기본은 plain");
        for i in ALL {
            let p = i.plain();
            assert!(p.is_empty() || str_width(p) == 1, "{i:?} plain {p}");
        }
        assert_eq!(tool_kind(Some(ToolKind::Execute)), None, "plain에는 종류 아이콘이 없다");
        use_test_nerd(true);
        assert_eq!(get(Icon::ToolDone), "\u{f00c}");
        for i in ALL {
            assert_eq!(str_width(get(*i)), 1, "{i:?} nerd");
        }
        for k in [ToolKind::Read, ToolKind::Execute, ToolKind::Unknown] {
            assert_eq!(str_width(tool_kind(Some(k)).unwrap()), 1);
        }
        assert_eq!(tool_kind(Some(ToolKind::Unknown)), tool_kind(Some(ToolKind::Other)), "모르는 종류는 ToolKindOther");
        assert_eq!(name(), "nerd");
        use_test_nerd(false);
        assert_eq!(get(Icon::ToolDone), "✓");
    }

    #[test]
    fn plugin_sets_layer_and_roll_back() {
        assert!(!set_active("emoji"), "없는 세트는 켜지 않는다");
        plugin_begin(Some(0));
        define("emoji", vec![("ToolDone".into(), "o".into()), ("Mail".into(), "m".into())]).unwrap();
        plugin_begin(Some(1));
        define("emoji", vec![("ToolDone".into(), "O".into())]).unwrap();
        assert!(set_active("emoji"));
        assert_eq!((get(Icon::ToolDone), get(Icon::Mail), get(Icon::Plan)), ("O", "m", "☰"), "뒤 층이 이기고, 없는 아이콘은 plain");
        plugin_drop(1);
        plugin_begin(None);
        assert_eq!(get(Icon::ToolDone), "o", "고장 난 플러그인의 층만 지운다");
        assert!(define("emoji", vec![("nope".into(), "x".into())]).is_err(), "이름 꼴이 아니다");
        // 부품 플러그인의 아이콘 이름도 받는다: 이름으로 읽고, 세트에 없으면 엔진 아이콘은 plain 글리프, 부품 아이콘은 없다
        define("emoji", vec![("FolderOpen".into(), "f".into())]).unwrap();
        assert_eq!((get_named("FolderOpen"), get_named("Mail"), get_named("Plan"), get_named("PanelThing")), (Some("f"), Some("m"), Some("☰"), None));
        assert!(define("emoji", vec![("Mail".into(), "가".into())]).is_err(), "두 칸 글리프");
        assert!(define("emoji", vec![("Mail".into(), "\u{1b}".into())]).is_err(), "제어 문자");
        assert!(define("", vec![]).is_err());
        // 같은 플러그인이 되풀이해 정의해도 층이 늘지 않는다
        for _ in 0..5 {
            define("emoji", vec![("Plan".into(), "p".into())]).unwrap();
        }
        assert_eq!(SETS.with(|s| s.borrow().get("emoji").unwrap().layers.len()), 2, "앞 플러그인 0의 층 + 읽은 뒤(주인 없음)의 층 하나");
        assert_eq!(get(Icon::Plan), "p");
        set_active(PLAIN);
    }
}
