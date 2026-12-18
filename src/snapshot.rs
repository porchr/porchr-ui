//! ui-snapshot (porchr#79): porchr-ui를 닫을 때(와 몇 초마다) 탭들, 탭마다 window 나눔과 크기·window마다 보이던 buffer(세션·캔버스)·
//! buffer 목록·세션 트리 열림·포커스, 지금 탭을 남기고, 다음에 세션 없이 켠 시작 화면의 Restore(`snapshot.restore`, `s`)가 묻지 않고
//! 되살린다. 화면 글은 `Restore`뿐이고 이 이름은 코드·파일 안에서만 쓴다.
//!
//! - **파일:** 상태 폴더 `ui-snapshots/<띄운 폴더 경로의 FNV-1a 64비트, 16진수>.json`, 띄운 폴더(`--cwd`)마다 마지막 하나. 폴더 경로를 안에도
//!   적는다 (같은 이름의 다른 폴더 것이면 읽지 않는다). 쓰기는 옆 임시 파일에 쓰고 이름을 바꾼다 (읽는 쪽이 반쯤 쓴 파일을 보지 않게)
//! - **판:** `version` (지금 [`VERSION`]). 모르는 판은 읽지 않고 알린다 (더 새 porchr-ui가 남긴 것)
//! - **언제 남기나:** 닫을 때 늘, 갑자기 끝날 때를 대비해 [`EVERY`]마다 바뀌었으면. 되살릴 것(세션·캔버스)이 하나도 없으면 남기지 않는다
//!   (시작 화면만 보고 닫아도 지난 것이 남게). 같은 폴더에서 porchr-ui를 여럿 띄웠으면 마지막에 닫힌 것이 남는다
//! - **무엇을 되살리나:** 켤 때 읽어 둔 것 (그 뒤 이 porchr-ui가 남긴 것이 아니다). 지운 세션·없어진 캔버스는 건너뛴다: 그 window는 나무에서
//!   빼고, 보일 것이 남지 않은 탭은 뺀다. 시작 화면·welcome window는 welcome으로 남긴다

use crate::layout::Dir;
use crate::splits::{Buf, Split, Tab};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 저장 형식의 판
pub const VERSION: u32 = 1;

/// 바뀌었으면 이만큼마다 남긴다 (갑자기 끝날 때를 대비해)
pub const EVERY: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiSnapshot {
    pub version: u32,
    /// porchr-ui를 띄운 폴더 (`--cwd`의 실제 경로)
    pub folder: String,
    /// 남긴 때 (유닉스 초)
    pub saved_at: u64,
    /// 지금 탭 (0부터)
    pub current: usize,
    pub tabs: Vec<TabSnap>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabSnap {
    /// window 나눔 (window 번호는 `windows`의 것, 크기는 비율)
    pub layout: Node,
    pub windows: Vec<WinSnap>,
    /// buffer 목록 (연 차례)
    pub buffers: Vec<BufSnap>,
    /// 지금 window
    pub current: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<u32>,
    /// 세션 트리가 열려 있었다
    #[serde(default)]
    pub tree: bool,
    /// 포커스가 있던 곳
    #[serde(default)]
    pub focus: Focus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Node {
    Win(u32),
    /// 가로로 늘어선 window들 (`│`로 나뉜다)
    Row(Vec<Part>),
    /// 세로로 늘어선 window들 (`─`로 나뉜다)
    Col(Vec<Part>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub size: u32,
    pub node: Node,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WinSnap {
    pub id: u32,
    pub buffer: BufSnap,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BufSnap {
    Session(String),
    Canvas(String),
    Welcome,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Focus {
    #[default]
    Input,
    /// 그 탭의 지금 window
    Window,
    Tree,
}

/// 읽은 결과
#[derive(Debug, Clone, PartialEq)]
pub enum Loaded {
    /// 남긴 것이 없다 (처음이거나 되살릴 것이 없어 남기지 않았다)
    None,
    Found(UiSnapshot),
    /// 읽지 못했다: 알릴 글
    Unreadable(String),
}

/// 띄운 폴더의 ui-snapshot 파일 자리
pub fn path_for(state_dir: &Path, folder: &str) -> PathBuf {
    state_dir.join("ui-snapshots").join(format!("{:016x}.json", fnv1a(folder.as_bytes())))
}

/// FNV-1a 64비트 (판이 바뀌어도 같은 값: 파일 이름이라)
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// 띄운 폴더의 ui-snapshot을 읽는다
pub fn load(state_dir: &Path, folder: &str) -> Loaded {
    let path = path_for(state_dir, folder);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::None,
        Err(e) => return Loaded::Unreadable(t!("snapshot.read_failed", error = e.to_string()).into_owned()),
    };
    parse(&text, folder)
}

/// 글을 읽는다: 판부터 보고 (모르는 판은 칸을 읽지 않는다), 다른 폴더 것이면 없는 것으로
pub fn parse(text: &str, folder: &str) -> Loaded {
    let v: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return Loaded::Unreadable(t!("snapshot.read_failed", error = e.to_string()).into_owned()),
    };
    match v.get("version").and_then(|x| x.as_u64()) {
        Some(n) if n == VERSION as u64 => {}
        Some(n) => return Loaded::Unreadable(t!("snapshot.unknown_version", version = n, known = VERSION).into_owned()),
        None => return Loaded::Unreadable(t!("snapshot.read_failed", error = "no version").into_owned()),
    }
    match serde_json::from_value::<UiSnapshot>(v) {
        Ok(s) if s.folder == folder => Loaded::Found(s),
        Ok(_) => Loaded::None,
        Err(e) => Loaded::Unreadable(t!("snapshot.read_failed", error = e.to_string()).into_owned()),
    }
}

/// 쓴다 (옆 임시 파일에 쓰고 이름을 바꾼다)
pub fn write(state_dir: &Path, snap: &UiSnapshot, text: &str) -> std::io::Result<()> {
    let path = path_for(state_dir, &snap.folder);
    let dir = path.parent().unwrap_or(state_dir);
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.{}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("snap"), std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// 남길 글 (사람이 읽을 수 있게 들여 쓴다)
pub fn to_text(snap: &UiSnapshot) -> String {
    serde_json::to_string_pretty(snap).unwrap_or_default()
}

impl UiSnapshot {
    /// 되살릴 것(세션·캔버스)이 있나
    pub fn has_content(&self) -> bool {
        self.tabs.iter().any(|t| t.buffers.iter().any(|b| *b != BufSnap::Welcome) || t.windows.iter().any(|w| w.buffer != BufSnap::Welcome))
    }
}

fn buf_snap(b: &Buf) -> BufSnap {
    match b {
        Buf::Session(s) => BufSnap::Session(s.clone()),
        Buf::Canvas(p) => BufSnap::Canvas(p.to_string_lossy().into_owned()),
        Buf::Welcome | Buf::Start => BufSnap::Welcome,
    }
}

fn node_of(s: &Split) -> Node {
    match s {
        Split::Leaf(id) => Node::Win(*id),
        Split::Node(d, kids) => {
            let parts = kids.iter().map(|(k, w)| Part { size: *w, node: node_of(k) }).collect();
            match d {
                Dir::Row => Node::Row(parts),
                Dir::Col => Node::Col(parts),
            }
        }
    }
}

fn split_of(n: &Node) -> Split {
    match n {
        Node::Win(id) => Split::Leaf(*id),
        Node::Row(parts) | Node::Col(parts) => {
            let d = if matches!(n, Node::Row(_)) { Dir::Row } else { Dir::Col };
            Split::Node(d, parts.iter().map(|p| (split_of(&p.node), p.size.max(1))).collect())
        }
    }
}

/// 탭 하나를 남길 모양으로. `tree`: 세션 트리가 열려 있었다, `focus`: 포커스가 있던 곳
pub fn tab_snap(t: &Tab, tree: bool, focus: Focus) -> TabSnap {
    TabSnap {
        layout: node_of(&t.root),
        windows: t.wins.iter().map(|w| WinSnap { id: w.id, buffer: buf_snap(&w.buf) }).collect(),
        buffers: t.list.iter().map(buf_snap).collect(),
        current: t.cur,
        zoom: t.zoom,
        tree,
        focus,
    }
}

/// 지금 화면을 남길 모양으로 (`folder`: 띄운 폴더, `now`: 유닉스 초). 세션 트리가 열려 있나는 연 탭에 속한 Lua 창 `tree`로 본다 (지금 탭은
/// 지금 창들, 다른 탭은 치워 둔 창)
pub fn of(st: &crate::state::UiState, folder: &str, now: u64) -> UiSnapshot {
    use crate::wins::WinName;
    let panels = st.panels.borrow();
    let focus_of = |t: &Tab, f: Option<WinName>| match f {
        Some(WinName::TREE) => Focus::Tree,
        Some(n) if t.id_of(n).is_some() => Focus::Window,
        _ => Focus::Input,
    };
    let tabs = st
        .tabs
        .all(&st.tab)
        .enumerate()
        .map(|(i, t)| {
            if i == st.tabs.at {
                let tree = panels.win(WinName::TREE).is_some_and(|w| w.tab_bound());
                tab_snap(t, tree, focus_of(t, Some(st.focus)))
            } else {
                // 되살린 뒤 아직 들어가지 않은 탭은 남길 때의 열림 그대로 (`reopen_tree`)
                tab_snap(t, t.reopen_tree || panels.stashed_names(t.id).contains(&WinName::TREE), focus_of(t, t.focus))
            }
        })
        .collect();
    UiSnapshot { version: VERSION, folder: folder.to_string(), saved_at: now, current: st.tabs.at, tabs }
}

/// 되살린 탭과 그 탭의 남긴 것 (트리 열림·포커스)
pub struct Restored {
    pub tab: Tab,
    pub tree: bool,
    pub focus: Focus,
}

/// 남긴 탭들을 다시 만든다 (`ids`: 번호를 이어 셀 지금 탭). `alive`는 되살릴 수 있는 buffer인가 (지운 세션·없어진 캔버스는 아니다): 그
/// buffer를 보이던 window는 빼고, 보일 것이 남지 않은 탭은 뺀다. (탭들, 지금 탭 자리). 남는 탭이 없으면 None
pub fn rebuild(snap: &UiSnapshot, ids: &Tab, alive: &dyn Fn(&Buf) -> bool) -> Option<(Vec<Restored>, usize)> {
    let mut out: Vec<Restored> = vec![];
    let mut at = 0;
    for (i, t) in snap.tabs.iter().enumerate() {
        let to_buf = |b: &BufSnap| match b {
            BufSnap::Session(s) => Some(Buf::Session(s.clone())),
            BufSnap::Canvas(p) => Some(Buf::Canvas(PathBuf::from(p))),
            BufSnap::Welcome => Some(Buf::Welcome),
        };
        let usable = |b: Option<Buf>| b.filter(|b| *b == Buf::Welcome || alive(b));
        let wins: Vec<(u32, Option<Buf>)> = t.windows.iter().map(|w| (w.id, usable(to_buf(&w.buffer)))).collect();
        let list: Vec<Buf> = t.buffers.iter().filter_map(|b| usable(to_buf(b))).filter(|b| *b != Buf::Welcome).collect();
        // 세션도 캔버스도 남지 않은 탭은 뺀다 (welcome window만 남는다)
        if list.is_empty() && !wins.iter().any(|(_, b)| b.as_ref().is_some_and(|b| *b != Buf::Welcome)) {
            continue;
        }
        let Some(tab) = ids.rebuilt(&split_of(&t.layout), &wins, list, t.current, t.zoom) else { continue };
        if i <= snap.current {
            at = out.len();
        }
        out.push(Restored { tab, tree: t.tree, focus: t.focus });
    }
    (!out.is_empty()).then_some((out, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: &str) -> Buf {
        Buf::Session(x.into())
    }

    fn snap_of(tabs: Vec<TabSnap>, current: usize) -> UiSnapshot {
        UiSnapshot { version: VERSION, folder: "/w".into(), saved_at: 1, current, tabs }
    }

    #[test]
    fn file_name_is_stable_per_folder() {
        let a = path_for(Path::new("/st"), "/Users/me/proj");
        assert_eq!(a, path_for(Path::new("/st"), "/Users/me/proj"));
        assert_ne!(a, path_for(Path::new("/st"), "/Users/me/proj2"));
        assert!(a.starts_with("/st/ui-snapshots"));
        // FNV-1a 64 (판이 바뀌어도 같은 값)
        assert_eq!(fnv1a(b""), 0xcbf29ce484222325);
        assert_eq!(fnv1a(b"a"), 0xaf63dc4c8601ec8c);
    }

    #[test]
    fn round_trip_with_splits_sizes_and_buffers() {
        let mut t = Tab::new("a");
        let w1 = t.cur;
        let w2 = t.split(w1, Dir::Row, Buf::Canvas("/w/.porchr/canvas/x.md".into())).unwrap();
        let w3 = t.split(w2, Dir::Col, s("b")).unwrap();
        t.note_cur(w3);
        t.list_push(s("c"));
        let snap = snap_of(vec![tab_snap(&t, true, Focus::Window)], 0);
        let text = to_text(&snap);
        assert!(text.contains("\"version\": 1"), "{text}");
        let Loaded::Found(back) = parse(&text, "/w") else { panic!("읽는다: {text}") };
        assert_eq!(back, snap);
        assert_eq!(parse(&text, "/other"), Loaded::None, "다른 폴더 것은 읽지 않는다");
        let (tabs, at) = rebuild(&back, &Tab::new(""), &|_| true).unwrap();
        assert_eq!((tabs.len(), at), (1, 0));
        let r = &tabs[0];
        assert!(r.tree);
        assert_eq!(r.focus, Focus::Window);
        assert_eq!(r.tab.list, t.list, "buffer 목록 그대로");
        let bufs = |t: &Tab| t.order().into_iter().map(|id| t.win(id).unwrap().buf.clone()).collect::<Vec<_>>();
        assert_eq!(bufs(&r.tab), bufs(&t), "window마다 buffer 그대로 (나무 차례)");
        let shape = |s: &Split| format!("{:?}", node_of(s)).chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
        assert_eq!(shape(&r.tab.root), shape(&t.root), "나눔 모양 그대로");
        assert_eq!(r.tab.session, "b", "지금 세션은 지금 window(마지막에 나눈 b)의 세션");
        assert_ne!(r.tab.id, 1, "탭 번호는 이어 센다");
    }

    #[test]
    fn unknown_version_and_broken_text_are_told() {
        assert!(matches!(parse(r#"{"version": 9, "folder": "/w"}"#, "/w"), Loaded::Unreadable(m) if m.contains('9')));
        assert!(matches!(parse("{", "/w"), Loaded::Unreadable(_)));
        assert!(matches!(parse(r#"{"folder": "/w"}"#, "/w"), Loaded::Unreadable(_)));
    }

    #[test]
    fn gone_buffers_are_skipped() {
        // 탭 1: a | 캔버스 x (나눔), 목록 a x. 탭 2: b만
        let mut t1 = Tab::new("a");
        let w = t1.cur;
        t1.split(w, Dir::Row, Buf::Canvas("/w/x.md".into()));
        let t2 = t1.sibling("b");
        let snap = snap_of(vec![tab_snap(&t1, false, Focus::Input), tab_snap(&t2, true, Focus::Input)], 1);
        // b를 지웠다: 탭 2는 빠지고 지금 탭은 남은 앞 탭
        let (tabs, at) = rebuild(&snap, &Tab::new(""), &|b| *b != s("b")).unwrap();
        assert_eq!((tabs.len(), at), (1, 0));
        // 캔버스가 없어졌다: 그 window는 나무에서 빠진다
        let (tabs, _) = rebuild(&snap, &Tab::new(""), &|b| matches!(b, Buf::Session(_))).unwrap();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].tab.wins.len(), 1);
        assert_eq!(tabs[0].tab.root, Split::Leaf(tabs[0].tab.wins[0].id));
        assert_eq!(tabs[0].tab.list, vec![s("a")]);
        // 세션 a가 없어지면 그 window는 빠지고 캔버스만 남는다: 지금 세션 없음 (welcome 상태)
        let (tabs, _) = rebuild(&snap, &Tab::new(""), &|b| matches!(b, Buf::Canvas(_))).unwrap();
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].tab.session, "");
        assert!(matches!(tabs[0].tab.wins[0].buf, Buf::Canvas(_)));
        // 아무것도 없으면 None
        assert!(rebuild(&snap, &Tab::new(""), &|_| false).is_none());
        assert!(!snap_of(vec![tab_snap(&Tab::start(), false, Focus::Input)], 0).has_content(), "시작 화면만이면 남길 것이 없다");
        assert!(snap.has_content());
    }

    #[test]
    fn a_window_whose_buffer_is_gone_shows_the_list_if_nothing_else_is_left() {
        // window는 지운 세션 b만 보였는데 목록에 a가 남았다: a를 보이는 window 하나
        let mut t = Tab::new("a");
        let w = t.cur;
        t.show(w, s("b"));
        let snap = snap_of(vec![tab_snap(&t, false, Focus::Input)], 0);
        let (tabs, _) = rebuild(&snap, &Tab::new(""), &|b| *b != s("b")).unwrap();
        assert_eq!(tabs[0].tab.wins.len(), 1);
        assert_eq!(tabs[0].tab.wins[0].buf, s("a"));
        assert_eq!(tabs[0].tab.session, "a");
    }

    #[test]
    fn duplicate_window_ids_keep_one_leaf() {
        // 고친 파일: 나무에 같은 window 번호가 둘
        let t = Tab::new("a");
        let mut snap = snap_of(vec![tab_snap(&t, false, Focus::Input)], 0);
        let id = t.cur;
        snap.tabs[0].layout = Node::Row(vec![Part { size: 1, node: Node::Win(id) }, Part { size: 1, node: Node::Win(id) }]);
        let (tabs, _) = rebuild(&snap, &Tab::new(""), &|_| true).unwrap();
        let r = &tabs[0].tab;
        assert_eq!((r.wins.len(), r.order().len()), (1, 1), "{:?}", r.root);
    }

    #[test]
    fn write_then_load() {
        let dir = crate::testdir::TestDir::new("snapshot-write");
        let t = Tab::new("a");
        let snap = UiSnapshot { version: VERSION, folder: "/proj".into(), saved_at: 7, current: 0, tabs: vec![tab_snap(&t, false, Focus::Input)] };
        assert_eq!(load(&dir, "/proj"), Loaded::None, "없으면 None");
        write(&dir, &snap, &to_text(&snap)).unwrap();
        assert_eq!(load(&dir, "/proj"), Loaded::Found(snap.clone()));
        let names: Vec<String> = std::fs::read_dir(&dir.join("ui-snapshots")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.len(), 1, "임시 파일이 남지 않는다: {names:?}");
    }
}
