//! 세션 트리 (P1 단계 4 묶음 C, ADR-0017, `ui-overhaul.md` 5장 R8·12장). 왼쪽, 화면 위 끝부터 아래 끝까지.
//! 경로 > main > sub (ADR-0018, 로드맵 P4-1). main의 폴더(cwd)마다 묶는다. 폴더는 경로 이름순, 폴더 안은 최근에 만든 main이 위
//! (활동 순이면 고르는 중에 줄이 움직인다). sub는 그 main 바로 아래에 한 칸 더 들여서, 최근에 만든 것이 위. sub의 폴더는 main의
//! 폴더이거나 그 아래라서(ADR-0018 규칙 2) main의 폴더 묶음에 그린다. sub가 있는 main 줄은 폴더 줄처럼 접는 블록이다.
//!
//! **경계 (ADR-0016 1단계):** 받는 것은 세션 목록(`&Sessions`)과 지금 세션 id뿐이고, 내놓는 것은 동작의 결과([`TreeOut`])와
//! 그릴 줄([`Row`])이다. 다른 UI 상태는 건드리지 않는다. P3에 패널 API가 생기면 이 파일을 Lua 플러그인(따로 저장소)으로 옮긴다.
//! 키는 플러그인이 창 전용 키맵(`win = "tree"`)으로 묶는다. 동작 이름은 `tree.*` (keymap.rs).
//!
//! 여러 개 고르기 (`tree.select`, 12장 3번): `V`로 범위를 시작하고 커서를 옮겨 늘린다. Enter(`tree.open`)는 범위(없으면 커서 줄)를
//! 고르거나 풀고 범위를 닫는다. `d`(`tree.delete`)는 고른 것 + 지금 범위를 지운다. Esc(`tree.cancel`)로 그만둔다.

use crate::wins::WinView;
use crate::sessions::Sessions;
use porchr_proto::SessionInfo;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// 트리 폭 기본값 (`porchr.opt.tree_width`)
pub const DEFAULT_WIDTH: u16 = 32;

/// 줄을 가리키는 열쇠. 커서는 자리(번호)가 아니라 이것을 따라간다: 목록이 바뀌어도 커서가 튀지 않는다
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Folder(String),
    Session(String),
}

/// 트리 줄 옮기기의 상대 (`Tree::move_target`)
#[derive(Debug, Clone, PartialEq)]
pub enum MoveTarget {
    Session { session_id: String, with: String },
    Folder { cwd: String, with: String },
}

/// 그릴 줄 하나
#[derive(Debug, Clone)]
pub struct Row<'a> {
    pub key: Key,
    /// 폴더 줄은 그 폴더, 세션 줄은 그 세션이 묶인 폴더 (sub면 main의 폴더)
    pub cwd: &'a str,
    /// 세션 줄이면 그 세션
    pub session: Option<&'a SessionInfo>,
    /// 폴더 줄: 세션 수(sub까지). main 줄: sub 수 (0이면 접는 블록이 아니다)
    pub count: usize,
    /// 폴더 줄·sub가 있는 main 줄: 접었나
    pub collapsed: bool,
    /// 답을 기다리는 수. 폴더 줄·main 줄은 안쪽까지 합 (접었을 때 보인다)
    pub waiting: usize,
    /// sub 줄이면 그 main
    pub parent: Option<&'a str>,
}

impl Row<'_> {
    /// 접는 블록 줄인가 (폴더 줄, sub가 있는 main 줄)
    pub fn is_block(&self) -> bool {
        self.session.is_none() || (self.parent.is_none() && self.count > 0)
    }
}

/// main 하나와 그 sub들 (sub는 최근에 만든 것이 위)
struct Family<'a> {
    main: &'a SessionInfo,
    subs: Vec<&'a SessionInfo>,
}

/// 동작의 결과. 상태(state.rs)가 받아서 코어에 보낼 일이나 확인 창으로 바꾼다
#[derive(Debug, Clone, PartialEq)]
pub enum TreeOut {
    None,
    /// 그 세션으로 간다 (지금 세션이면 대화 쪽으로 가기만)
    Open(String),
    /// 이 폴더에 새 세션
    New(String),
    /// 이 main 아래에 sub 세션 (main id, 폴더): ADR-0018
    NewSub(String, String),
    /// 이 세션들을 지운다 (확인 창을 먼저 띄운다)
    Delete(Vec<String>),
    /// 알린다 (수준: 없다는 정보, 여기서 할 수 없다는 주의)
    Notify(crate::state::Level, String),
}

#[derive(Debug, Default, Clone)]
pub struct Select {
    /// 범위의 시작 줄. None이면 범위가 없다 (고른 것만 있다)
    anchor: Option<Key>,
    marked: BTreeSet<String>,
}

#[derive(Debug, Clone)]
pub struct Tree {
    pub open: bool,
    pub width: u16,
    cursor: Option<Key>,
    /// 커서 줄의 자리. 커서의 줄이 없어지면(지움) 이 자리 가까이로 간다
    cursor_at: usize,
    collapsed: HashSet<String>,
    /// 접은 main (세션 id)
    collapsed_mains: HashSet<String>,
    /// 여러 개 고르기 중이면 Some
    pub select: Option<Select>,
    /// 진입 경로: porchr-ui를 띄운 폴더 (`--cwd`, 기본은 지금 폴더). 없으면 늘 모든 세션
    pub root: Option<String>,
    /// 모든 세션을 보나 (`tree.scope`, 기본은 진입 경로 아래만). 그 porchr-ui를 닫을 때까지 기억한다
    pub all: bool,
    /// 지금 main만 보나 (`tree.scope_main`): 지금 세션의 main과 그 sub. 지금 세션이 목록에 없으면 보통 범위로
    pub main_only: bool,
    /// 지금 보는 세션 (범위 밖이어도 늘 보인다)
    pub current: Option<String>,
    /// 넓게 보나 (`tree.toggle_width`): 보이는 줄 중 가장 긴 것에 맞춘다 (view `tree_width`). 그 porchr-ui를 닫을 때까지
    pub wide: bool,
}

impl Default for Tree {
    fn default() -> Self {
        Self {
            open: false,
            width: DEFAULT_WIDTH,
            cursor: None,
            cursor_at: 0,
            collapsed: HashSet::new(),
            collapsed_mains: HashSet::new(),
            select: None,
            root: None,
            all: false,
            main_only: false,
            current: None,
            wide: false,
        }
    }
}

impl Tree {
    /// 지금 보는 세션과 함께 (기본값 + `current`)
    pub fn new(current: String) -> Self {
        Self { current: Some(current), ..Self::default() }
    }

    /// 이 세션이 트리에 보이나 (로드맵 T2): 모든 세션 보기면 다, 아니면 진입 경로와 그 아래 폴더의 세션. 지금 세션은 늘 보인다
    pub fn in_scope(&self, i: &SessionInfo) -> bool {
        self.all
            || self.current.as_deref() == Some(i.session_id.as_str())
            || self.root.as_deref().is_none_or(|root| std::path::Path::new(&i.cwd).starts_with(root))
    }

    /// 진입 경로 아래만 보는 중인가 (진입 경로가 없으면 늘 모든 세션이다)
    pub fn under_root(&self) -> bool {
        !self.all && self.root.is_some()
    }

    /// 지금 main만 보는 중인가 (지금 세션이 목록에 있을 때만)
    pub fn main_only_shown(&self, sessions: &Sessions) -> bool {
        self.main_only && self.current.as_deref().is_some_and(|id| sessions.get(id).is_some())
    }

    /// main과 그 sub로 묶는다. 부모가 목록에 없거나 부모가 sub인 세션은 main으로 (코어가 뜰 때 고치지만 그사이에 올 수 있다)
    fn families(sessions: &Sessions) -> Vec<Family<'_>> {
        let by_id: HashMap<&str, &SessionInfo> = sessions.list.iter().map(|i| (i.session_id.as_str(), i)).collect();
        let main_of = |i: &SessionInfo| -> Option<String> {
            let p = i.parent_session_id.as_deref().filter(|p| *p != i.session_id)?;
            let parent = by_id.get(p)?;
            parent.parent_session_id.as_deref().is_none_or(|g| !by_id.contains_key(g)).then(|| p.to_string())
        };
        let mut subs: HashMap<String, Vec<&SessionInfo>> = HashMap::new();
        let mut mains = vec![];
        for i in &sessions.list {
            match main_of(i) {
                Some(m) => subs.entry(m).or_default().push(i),
                None => mains.push(i),
            }
        }
        // 코어의 순서 값이 큰 것이 위 (처음엔 만든 시각이라 새것이 위, 사용자가 옮기면 맞바꾼 값. 옛 코어는 만든 시각)
        let newest_first = |v: &mut Vec<&SessionInfo>| v.sort_by_key(|i| std::cmp::Reverse((i.order.unwrap_or(i.created_ts), i.session_id.clone())));
        newest_first(&mut mains);
        mains
            .into_iter()
            .map(|main| {
                let mut s = subs.remove(&main.session_id).unwrap_or_default();
                newest_first(&mut s);
                Family { main, subs: s }
            })
            .collect()
    }

    /// 보이는 가족들: 지금 main만 보기면 지금 세션의 가족, 아니면 main이나 sub 하나라도 범위 안인 가족 (통째로 보인다)
    fn shown<'a>(&self, sessions: &'a Sessions) -> Vec<Family<'a>> {
        let fams = Self::families(sessions);
        let has = |f: &Family, id: &str| f.main.session_id == id || f.subs.iter().any(|s| s.session_id == id);
        if self.main_only_shown(sessions) {
            let current = self.current.as_deref().unwrap_or_default();
            return fams.into_iter().filter(|f| has(f, current)).collect();
        }
        fams.into_iter().filter(|f| self.in_scope(f.main) || f.subs.iter().any(|s| self.in_scope(s))).collect()
    }

    /// (보이는 세션 수, 모든 세션 수)
    pub fn counts(&self, sessions: &Sessions) -> (usize, usize) {
        (self.shown(sessions).iter().map(|f| 1 + f.subs.len()).sum(), sessions.list.len())
    }

    /// `H`: 모든 세션 ↔ 진입 경로 아래 (지금 main만 보기는 끈다). 커서 줄이 숨으면 지금 세션으로
    pub fn toggle_scope(&mut self, sessions: &Sessions) {
        self.all = !self.all;
        self.main_only = false;
        self.keep_cursor_shown(sessions);
    }

    /// `M`: 지금 main만 ↔ 그 전 범위. 커서 줄이 숨으면 지금 세션으로
    pub fn toggle_main_only(&mut self, sessions: &Sessions) {
        self.main_only = !self.main_only;
        self.keep_cursor_shown(sessions);
    }

    fn keep_cursor_shown(&mut self, sessions: &Sessions) {
        let rows = self.rows(sessions);
        if self.cursor.as_ref().is_some_and(|k| !rows.iter().any(|r| &r.key == k)) {
            match self.current.clone() {
                Some(id) => self.reveal(sessions, &id),
                None => self.first(sessions),
            }
        }
    }

    /// 줄들: 폴더(코어의 폴더 차례, 없는 폴더는 그 뒤 이름순) → 그 안의 main(코어의 순서 값, 처음엔 최근에 만든 것이 위) →
    /// 그 main의 sub. 접은 폴더는 폴더 줄만, 접은 main은 main 줄만. 범위 밖 가족은 뺀다 (`shown`)
    pub fn rows<'a>(&self, sessions: &'a Sessions) -> Vec<Row<'a>> {
        let mut by_name: BTreeMap<&str, Vec<Family<'a>>> = BTreeMap::new();
        for f in self.shown(sessions) {
            by_name.entry(f.main.cwd.as_str()).or_default().push(f);
        }
        let mut folders: Vec<(&str, Vec<Family<'a>>)> = vec![];
        for cwd in &sessions.folder_order {
            if let Some((k, v)) = by_name.remove_entry(cwd.as_str()) {
                folders.push((k, v));
            }
        }
        folders.extend(by_name);
        let mut rows = vec![];
        for (cwd, fams) in folders {
            let collapsed = self.collapsed.contains(cwd);
            rows.push(Row {
                key: Key::Folder(cwd.to_string()),
                cwd,
                session: None,
                count: fams.iter().map(|f| 1 + f.subs.len()).sum(),
                collapsed,
                waiting: fams.iter().map(|f| f.main.waiting() + f.subs.iter().map(|s| s.waiting()).sum::<usize>()).sum(),
                parent: None,
            });
            if collapsed {
                continue;
            }
            for f in fams {
                let main_collapsed = !f.subs.is_empty() && self.collapsed_mains.contains(&f.main.session_id);
                rows.push(Row {
                    key: Key::Session(f.main.session_id.clone()),
                    cwd,
                    session: Some(f.main),
                    count: f.subs.len(),
                    collapsed: main_collapsed,
                    waiting: f.main.waiting() + f.subs.iter().map(|s| s.waiting()).sum::<usize>(),
                    parent: None,
                });
                if main_collapsed {
                    continue;
                }
                for sub in f.subs {
                    rows.push(Row {
                        key: Key::Session(sub.session_id.clone()),
                        cwd,
                        session: Some(sub),
                        count: 0,
                        collapsed: false,
                        waiting: sub.waiting(),
                        parent: Some(f.main.session_id.as_str()),
                    });
                }
            }
        }
        rows
    }

    /// 커서 줄의 자리
    pub fn cursor_index(&self, rows: &[Row]) -> usize {
        if rows.is_empty() {
            return 0;
        }
        self.cursor.as_ref().and_then(|k| rows.iter().position(|r| &r.key == k)).unwrap_or(self.cursor_at.min(rows.len() - 1))
    }

    fn move_to(&mut self, rows: &[Row], i: usize) {
        if let Some(r) = rows.get(i) {
            self.cursor = Some(r.key.clone());
            self.cursor_at = i;
        }
    }

    /// 커서를 그 세션에 둔다 (트리를 열 때: neo-tree가 지금 파일을 보여 주는 것처럼). 접힌 폴더·main이면 편다
    pub fn reveal(&mut self, sessions: &Sessions, id: &str) {
        if let Some(f) = Self::families(sessions).into_iter().find(|f| f.main.session_id == id || f.subs.iter().any(|s| s.session_id == id)) {
            self.collapsed.remove(&f.main.cwd);
            if f.main.session_id != id {
                self.collapsed_mains.remove(&f.main.session_id);
            }
        }
        let rows = self.rows(sessions);
        if let Some(at) = rows.iter().position(|r| r.key == Key::Session(id.to_string())) {
            self.move_to(&rows, at);
        }
    }

    /// 커서를 `d`만큼 옮긴다 (끝에서 멈춘다)
    pub fn step(&mut self, sessions: &Sessions, d: isize) {
        let rows = self.rows(sessions);
        if rows.is_empty() {
            return;
        }
        let at = (self.cursor_index(&rows) as isize + d).clamp(0, rows.len() as isize - 1) as usize;
        self.move_to(&rows, at);
    }

    pub fn first(&mut self, sessions: &Sessions) {
        let rows = self.rows(sessions);
        self.move_to(&rows, 0);
    }

    pub fn last(&mut self, sessions: &Sessions) {
        let rows = self.rows(sessions);
        self.move_to(&rows, rows.len().saturating_sub(1));
    }

    /// `n`번째 줄로 (0부터, 넘치면 끝 줄). vim의 `{count}G`
    pub fn goto(&mut self, sessions: &Sessions, n: usize) {
        let rows = self.rows(sessions);
        self.move_to(&rows, n.min(rows.len().saturating_sub(1)));
    }

    /// Ctrl+d·Ctrl+u: 반 화면 아래·위. vim과 같이 보이는 곳과 커서를 같이 반 화면씩 옮긴다 (끝에서는 커서만 끝 줄까지).
    /// `view`는 트리 창의 보이는 곳 (창 저장소). 아직 그린 적이 없으면 반 화면 = 5줄 (보드와 같다)
    pub fn half_page(&mut self, sessions: &Sessions, view: &mut WinView, down: bool) {
        let rows = self.rows(sessions);
        if rows.is_empty() {
            return;
        }
        let half = if view.height == 0 { 5 } else { (view.height / 2).max(1) };
        let at = self.cursor_index(&rows);
        let to = if down { (at + half).min(rows.len() - 1) } else { at.saturating_sub(half) };
        self.move_to(&rows, to);
        let max_top = rows.len().saturating_sub(view.height.max(1));
        view.top = if down { (view.top + half).min(max_top) } else { view.top.saturating_sub(half) };
    }

    /// `}`: 다음 폴더 줄로 (없으면 끝 줄). `{`: 세션 줄이면 그 폴더 줄로, 폴더 줄이면 앞 폴더 줄로 (없으면 맨 위).
    /// vim의 문단 이동과 같은 뜻이다 (폴더 하나가 문단 하나)
    pub fn folder_step(&mut self, sessions: &Sessions, forward: bool) {
        let rows = self.rows(sessions);
        if rows.is_empty() {
            return;
        }
        let at = self.cursor_index(&rows);
        let is_folder = |r: &Row| matches!(r.key, Key::Folder(_));
        let to = if forward {
            rows.iter().enumerate().skip(at + 1).find(|(_, r)| is_folder(r)).map(|(i, _)| i).unwrap_or(rows.len() - 1)
        } else {
            rows[..at].iter().rposition(is_folder).unwrap_or(0)
        };
        self.move_to(&rows, to);
    }

    /// 범위 (시작, 끝) 자리. 범위가 없거나 시작 줄이 없어졌으면 None
    fn range(&self, rows: &[Row]) -> Option<(usize, usize)> {
        let anchor = self.select.as_ref()?.anchor.as_ref()?;
        let a = rows.iter().position(|r| &r.key == anchor)?;
        let c = self.cursor_index(rows);
        Some((a.min(c), a.max(c)))
    }

    /// 이 줄이 골라졌나 (고른 것이거나 지금 범위 안의 세션 줄)
    pub fn is_selected(&self, rows: &[Row], i: usize) -> bool {
        let Some(sel) = &self.select else { return false };
        let Some(Key::Session(id)) = rows.get(i).map(|r| &r.key) else { return false };
        sel.marked.contains(id) || self.range(rows).is_some_and(|(a, b)| (a..=b).contains(&i))
    }

    /// 고른 세션들 (줄 순서). 고르기 중이 아니면 비어 있다
    pub fn selected_ids(&self, rows: &[Row]) -> Vec<String> {
        (0..rows.len())
            .filter(|&i| self.is_selected(rows, i))
            .filter_map(|i| match &rows[i].key {
                Key::Session(id) => Some(id.clone()),
                Key::Folder(_) => None,
            })
            .collect()
    }

    /// Enter. 고르기 중이면 범위(없으면 커서 줄)를 고르거나 풀고 범위를 닫는다.
    /// 아니면 세션 줄은 그 세션으로, 폴더 줄은 접거나 편다
    pub fn open_row(&mut self, sessions: &Sessions) -> TreeOut {
        let rows = self.rows(sessions);
        let Some(row) = rows.get(self.cursor_index(&rows)) else { return TreeOut::None };
        if self.select.is_some() {
            let range = self.range(&rows);
            let ids: Vec<String> = match range {
                Some((a, b)) => rows[a..=b].iter().filter_map(|r| r.session.map(|s| s.session_id.clone())).collect(),
                None => row.session.map(|s| vec![s.session_id.clone()]).unwrap_or_default(),
            };
            let folder = matches!(row.key, Key::Folder(_)) && range.is_none();
            let sel = self.select.as_mut().expect("고르기 중");
            sel.anchor = None;
            if folder {
                let cwd = row.cwd.to_string();
                self.toggle_folder(sessions, &cwd);
                return TreeOut::None;
            }
            // 모두 골라져 있으면 풀고, 아니면 모두 고른다
            if ids.iter().all(|id| sel.marked.contains(id)) {
                for id in &ids {
                    sel.marked.remove(id);
                }
            } else {
                sel.marked.extend(ids);
            }
            return TreeOut::None;
        }
        match &row.key {
            // main 줄의 Enter도 그 세션으로 (ADR-0018 4번: 접기는 h·l·za)
            Key::Session(id) => TreeOut::Open(id.clone()),
            Key::Folder(cwd) => {
                let cwd = cwd.clone();
                self.toggle_folder(sessions, &cwd);
                TreeOut::None
            }
        }
    }

    /// `h`: 펼친 블록 줄(폴더, sub가 있는 main)이면 접는다. 이미 접혔거나 블록 안의 줄이면 그 블록 줄로 올라가 접는다
    /// (sub 줄 → 그 main, main 줄 → 그 폴더). 접힌 폴더 줄은 그대로다 (올라갈 블록이 없다). neo-tree·nvim-tree와 같다 (ADR-0018 4번)
    pub fn collapse(&mut self, sessions: &Sessions) {
        let rows = self.rows(sessions);
        let Some(row) = rows.get(self.cursor_index(&rows)) else { return };
        let cwd = row.cwd.to_string();
        match (row.session, row.parent) {
            (Some(_), Some(main)) => {
                let main = main.to_string();
                self.collapsed_mains.insert(main.clone());
                self.put(sessions, Key::Session(main));
            }
            (Some(m), None) if row.is_block() && !row.collapsed => {
                self.collapsed_mains.insert(m.session_id.clone());
            }
            _ => {
                self.collapsed.insert(cwd.clone());
                self.put(sessions, Key::Folder(cwd));
            }
        }
    }

    /// `l`: 접힌 블록 줄(폴더, sub가 있는 main)이면 편다. 펼친 블록 줄이면 첫 자식 줄로. 블록이 아닌 줄은 아무것도 하지 않는다 (열기는 Enter)
    pub fn expand(&mut self, sessions: &Sessions) {
        let rows = self.rows(sessions);
        let at = self.cursor_index(&rows);
        let Some(row) = rows.get(at) else { return };
        if !row.is_block() {
            return;
        }
        if row.collapsed {
            match row.session {
                Some(m) => self.collapsed_mains.remove(&m.session_id),
                None => self.collapsed.remove(row.cwd),
            };
        } else if rows.get(at + 1).is_some_and(|r| r.session.is_some() && r.cwd == row.cwd) {
            self.move_to(&rows, at + 1);
        }
    }

    /// `za`: 커서 줄의 블록을 접거나 편다: 폴더 줄은 폴더, sub가 있는 main 줄은 그 main, sub 줄은 그 main(커서는 main 줄로),
    /// sub가 없는 main 줄은 그 폴더(커서는 폴더 줄로)
    pub fn fold(&mut self, sessions: &Sessions) {
        let rows = self.rows(sessions);
        let Some(row) = rows.get(self.cursor_index(&rows)) else { return };
        let main = match (row.session, row.parent) {
            (Some(_), Some(main)) => Some(main.to_string()),
            (Some(m), None) if row.is_block() => Some(m.session_id.clone()),
            _ => None,
        };
        match main {
            Some(main) => self.toggle_main(sessions, &main),
            None => {
                let cwd = row.cwd.to_string();
                self.toggle_folder(sessions, &cwd);
            }
        }
    }

    fn toggle_main(&mut self, sessions: &Sessions, main: &str) {
        if self.collapsed_mains.remove(main) {
            return;
        }
        let rows = self.rows(sessions);
        let inside = rows.get(self.cursor_index(&rows)).is_some_and(|r| r.parent == Some(main));
        self.collapsed_mains.insert(main.to_string());
        if inside {
            self.put(sessions, Key::Session(main.to_string()));
        }
    }

    /// 커서를 그 줄에 둔다 (없으면 그대로)
    fn put(&mut self, sessions: &Sessions, key: Key) {
        let rows = self.rows(sessions);
        if let Some(at) = rows.iter().position(|r| r.key == key) {
            self.move_to(&rows, at);
        }
    }

    fn toggle_folder(&mut self, sessions: &Sessions, cwd: &str) {
        if self.collapsed.remove(cwd) {
            return;
        }
        // 접힌 폴더 안에 있던 커서는 폴더 줄로. 커서가 따라가던 세션이 없어졌으면(지움, 범위 밖) 보이는 커서 줄로 본다 (검토 R2)
        let rows = self.rows(sessions);
        let inside = rows.get(self.cursor_index(&rows)).is_some_and(|r| r.cwd == cwd);
        self.collapsed.insert(cwd.to_string());
        if inside {
            self.put(sessions, Key::Folder(cwd.to_string()));
        }
    }

    /// `a`: 커서가 있는 폴더에 새 세션 (12장 5번)
    pub fn new_here(&self, sessions: &Sessions) -> TreeOut {
        let rows = self.rows(sessions);
        match rows.get(self.cursor_index(&rows)) {
            Some(r) => TreeOut::New(r.cwd.to_string()),
            None => TreeOut::Notify(crate::state::Level::Info, t!("tree.no_sessions").into_owned()),
        }
    }

    /// `s`: 커서 줄의 main 아래에 sub (sub 줄이면 그 main, ADR-0018). 폴더는 main의 폴더. 폴더 줄에서는 알리기만
    pub fn new_sub_here(&self, sessions: &Sessions) -> TreeOut {
        let rows = self.rows(sessions);
        let Some(r) = rows.get(self.cursor_index(&rows)) else {
            return TreeOut::Notify(crate::state::Level::Info, t!("tree.no_sessions").into_owned());
        };
        match (r.session, r.parent) {
            (Some(_), Some(main)) => TreeOut::NewSub(main.to_string(), r.cwd.to_string()),
            (Some(m), None) => TreeOut::NewSub(m.session_id.clone(), m.cwd.clone()),
            (None, _) => TreeOut::Notify(crate::state::Level::Warn, t!("tree.sub_needs_session_row").into_owned()),
        }
    }

    /// `y`: 커서 줄의 열쇠 (세션 줄이면 그 세션 id, 폴더 줄이면 그 폴더). 보이는 커서 줄로 본다 (로드맵 T9)
    pub fn cursor_key(&self, sessions: &Sessions) -> Option<Key> {
        let rows = self.rows(sessions);
        rows.get(self.cursor_index(&rows)).map(|r| r.key.clone())
    }

    /// `<A-j>` `<A-k>` (로드맵 U-a): 커서 줄과 자리를 맞바꿀, 화면에서 바로 아래·위의 같은 묶음 줄 (폴더끼리, 같은 폴더의 main끼리,
    /// 같은 main의 sub끼리). 차례는 코어가 가진다 (`session.reorder`·`folder.reorder`). 없으면 None (끝이거나 고르기 중)
    pub fn move_target(&self, sessions: &Sessions, down: bool) -> Option<MoveTarget> {
        if self.select.is_some() {
            return None;
        }
        let rows = self.rows(sessions);
        let at = self.cursor_index(&rows);
        let me = rows.get(at)?;
        // 코어의 main은 부모가 없는 세션이다: 부모가 목록에 없어 main으로 그린 세션은 옮기지 않는다 (코어가 거절한다, 검토 R9)
        let core_main = |r: &Row| r.session.is_some_and(|i| i.parent_session_id.is_none());
        if me.parent.is_none() && me.session.is_some() && !core_main(me) {
            return None;
        }
        let same = |r: &Row| match (&me.key, &r.key) {
            (Key::Folder(_), Key::Folder(_)) => true,
            (Key::Session(_), Key::Session(_)) => r.session.is_some() && r.parent == me.parent && (me.parent.is_some() || (r.cwd == me.cwd && core_main(r))),
            _ => false,
        };
        let other = if down { rows[at + 1..].iter().find(|r| same(r)) } else { rows[..at].iter().rev().find(|r| same(r)) }?;
        // 다른 묶음(다른 폴더·다른 main)을 건너가지 않는다
        let between = if down { &rows[at + 1..] } else { &rows[..at] };
        let crosses = |r: &Row| match &me.key {
            Key::Folder(_) => false,
            Key::Session(_) if me.parent.is_some() => r.parent.is_none(),
            Key::Session(_) => matches!(r.key, Key::Folder(_)),
        };
        let gap: Vec<&Row> = if down { between.iter().take_while(|r| r.key != other.key).collect() } else { between.iter().rev().take_while(|r| r.key != other.key).collect() };
        if gap.iter().any(|r| crosses(r)) {
            return None;
        }
        Some(match (&me.key, &other.key) {
            (Key::Folder(a), Key::Folder(b)) => MoveTarget::Folder { cwd: a.clone(), with: b.clone() },
            (Key::Session(a), Key::Session(b)) => MoveTarget::Session { session_id: a.clone(), with: b.clone() },
            _ => return None,
        })
    }

    /// `d`: 고르기 중이면 고른 것 + 범위, 아니면 커서의 세션
    pub fn delete(&self, sessions: &Sessions) -> TreeOut {
        let rows = self.rows(sessions);
        let ids = if self.select.is_some() {
            self.selected_ids(&rows)
        } else {
            rows.get(self.cursor_index(&rows)).and_then(|r| r.session).map(|s| vec![s.session_id.clone()]).unwrap_or_default()
        };
        if ids.is_empty() {
            return match self.select {
                Some(_) => TreeOut::Notify(crate::state::Level::Info, t!("tree.none_selected").into_owned()),
                None => TreeOut::Notify(crate::state::Level::Warn, t!("tree.folder_row_not_deleted").into_owned()),
            };
        }
        TreeOut::Delete(ids)
    }

    /// `V`: 고르기를 시작하거나, 범위를 새로 시작한다. 범위가 있으면 (고르지 않고) 범위만 닫는다
    pub fn select(&mut self) {
        let cursor = self.cursor.clone();
        match self.select.as_mut() {
            None => self.select = Some(Select { anchor: cursor, marked: BTreeSet::new() }),
            Some(s) if s.anchor.is_some() => s.anchor = None,
            Some(s) => s.anchor = cursor,
        }
    }

    /// Esc: 고르기를 그만둔다
    pub fn cancel(&mut self) {
        self.select = None;
    }

    /// 세션이 지워진다: 고른 것에서 빼고, 커서 자리를 맞춘다. **목록에서 빼기 전에** 부른다.
    /// 커서 줄이 지워지면 그 자리에 올라오는 줄(아래 줄, 끝이면 윗줄)로 간다 (vim에서 줄을 지웠을 때처럼)
    pub fn removed(&mut self, sessions: &Sessions, id: &str) {
        let key = Key::Session(id.to_string());
        if let Some(s) = self.select.as_mut() {
            s.marked.remove(id);
            if s.anchor.as_ref() == Some(&key) {
                s.anchor = None;
            }
        }
        let rows = self.rows(sessions);
        let at = self.cursor_index(&rows);
        self.cursor_at = match rows.iter().position(|r| r.key == key) {
            Some(gone) if gone < at => at - 1,
            _ => at,
        };
    }

    /// 고르기 중이면 (고른 수, 범위가 있나)
    pub fn select_status(&self, sessions: &Sessions) -> Option<(usize, bool)> {
        let rows = self.rows(sessions);
        self.select.as_ref().map(|s| (self.selected_ids(&rows).len(), s.anchor.is_some()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::tests::info;
    use porchr_proto::SessionState;

    fn sessions() -> Sessions {
        let mut s = Sessions::default();
        let at = |id: &str, cwd: &str, created: u64| SessionInfo { cwd: cwd.into(), ..info(id, SessionState::Idle, created, created) };
        s.set_all(vec![at("a1", "/w/a", 1), at("b1", "/w/b", 2), at("a2", "/w/a", 3), at("a3", "/w/a", 4), at("b2", "/w/b", 5)]);
        s
    }

    fn keys(t: &Tree, s: &Sessions) -> Vec<String> {
        t.rows(s)
            .iter()
            .map(|r| match &r.key {
                Key::Folder(c) => format!("[{c}]"),
                Key::Session(id) => id.clone(),
            })
            .collect()
    }

    fn cursor(t: &Tree, s: &Sessions) -> String {
        let rows = t.rows(s);
        match &rows[t.cursor_index(&rows)].key {
            Key::Folder(c) => format!("[{c}]"),
            Key::Session(id) => id.clone(),
        }
    }

    /// 차례는 코어가 (로드맵 U-a): 순서 값이 큰 것이 위, 폴더는 코어의 폴더 차례 → 나머지 이름순.
    /// `<A-j>` `<A-k>`의 상대는 화면에서 바로 아래·위의 같은 묶음 줄
    #[test]
    fn order_values_and_folder_order_and_move_targets() {
        let mut s = sessions();
        let mut t = Tree::default();
        // a1을 a3보다 위로 (코어가 순서 값을 맞바꾼 뒤)
        for i in s.list.iter_mut() {
            i.order = Some(match i.session_id.as_str() {
                "a1" => 4,
                "a3" => 1,
                _ => i.created_ts,
            });
        }
        assert_eq!(keys(&t, &s), vec!["[/w/a]", "a1", "a2", "a3", "[/w/b]", "b2", "b1"]);
        s.folder_order = vec!["/w/b".into(), "/w/gone".into()];
        assert_eq!(keys(&t, &s), vec!["[/w/b]", "b2", "b1", "[/w/a]", "a1", "a2", "a3"], "코어의 폴더 차례가 먼저, 없는 폴더는 건너뛴다");
        t.reveal(&s, "a2");
        assert_eq!(t.move_target(&s, true), Some(MoveTarget::Session { session_id: "a2".into(), with: "a3".into() }));
        assert_eq!(t.move_target(&s, false), Some(MoveTarget::Session { session_id: "a2".into(), with: "a1".into() }));
        t.reveal(&s, "a1");
        assert_eq!(t.move_target(&s, false), None, "폴더 안 맨 위는 다른 폴더로 넘어가지 않는다");
        t.reveal(&s, "b1");
        assert_eq!(t.move_target(&s, true), None, "폴더 안 맨 아래");
        t.goto(&s, 0);
        assert_eq!(t.move_target(&s, true), Some(MoveTarget::Folder { cwd: "/w/b".into(), with: "/w/a".into() }), "폴더 줄은 폴더끼리");
        assert_eq!(t.move_target(&s, false), None);
        // sub는 같은 main의 sub끼리만
        let mut s2 = Sessions::default();
        let at = |id: &str, created: u64, parent: Option<&str>| SessionInfo { cwd: "/w".into(), parent_session_id: parent.map(Into::into), ..info(id, SessionState::Idle, created, created) };
        s2.set_all(vec![at("m1", 1, None), at("m2", 2, None), at("s1", 3, Some("m1")), at("s2", 4, Some("m1")), at("t1", 5, Some("m2"))]);
        assert_eq!(keys(&t, &s2), vec!["[/w]", "m2", "t1", "m1", "s2", "s1"]);
        t.reveal(&s2, "s2");
        assert_eq!(t.move_target(&s2, true), Some(MoveTarget::Session { session_id: "s2".into(), with: "s1".into() }));
        assert_eq!(t.move_target(&s2, false), None, "main 줄을 넘지 않는다");
        t.reveal(&s2, "t1");
        assert_eq!(t.move_target(&s2, true), None, "다른 main의 sub로 넘어가지 않는다");
        t.reveal(&s2, "m2");
        assert_eq!(t.move_target(&s2, true), Some(MoveTarget::Session { session_id: "m2".into(), with: "m1".into() }), "main끼리는 sub 줄을 건너뛴다");
    }

    #[test]
    fn rows_group_by_folder_newest_first_and_fold() {
        let s = sessions();
        let mut t = Tree::default();
        assert_eq!(keys(&t, &s), vec!["[/w/a]", "a3", "a2", "a1", "[/w/b]", "b2", "b1"]);
        t.reveal(&s, "a1");
        assert_eq!(cursor(&t, &s), "a1");
        // 접으면 폴더 안 커서는 폴더 줄로
        t.toggle_folder(&s, "/w/a");
        assert_eq!(keys(&t, &s), vec!["[/w/a]", "[/w/b]", "b2", "b1"]);
        assert_eq!(cursor(&t, &s), "[/w/a]");
        assert_eq!(t.rows(&s)[0].count, 3);
        assert_eq!(t.open_row(&s), TreeOut::None, "폴더 줄의 Enter는 펴기");
        assert_eq!(keys(&t, &s).len(), 7);
        t.step(&s, 1);
        assert_eq!(t.open_row(&s), TreeOut::Open("a3".into()));
        assert_eq!(t.new_here(&s), TreeOut::New("/w/a".into()), "커서가 있는 폴더에 새 세션");
        // 다른 폴더를 접어 둬도 reveal은 편다
        t.toggle_folder(&s, "/w/b");
        t.reveal(&s, "b1");
        assert_eq!(cursor(&t, &s), "b1");
    }

    #[test]
    fn cursor_follows_the_session_and_stays_near_when_it_goes() {
        let mut s = sessions();
        let mut t = Tree::default();
        t.reveal(&s, "a2");
        // 새 세션이 위에 생겨도 커서는 a2에 남는다
        let mut new = info("a9", SessionState::Idle, 9, 9);
        new.cwd = "/w/a".into();
        s.update(new);
        assert_eq!(cursor(&t, &s), "a2");
        // a2가 지워지면 그 자리에 올라오는 줄(a1)로. 위의 줄이 지워져도 커서는 a1에 남는다
        t.removed(&s, "a2");
        s.list.retain(|i| i.session_id != "a2");
        assert_eq!(cursor(&t, &s), "a1");
        t.removed(&s, "a3");
        s.list.retain(|i| i.session_id != "a3");
        assert_eq!(cursor(&t, &s), "a1");
        // 맨 끝 줄이 지워지면 윗줄로
        t.last(&s);
        t.removed(&s, "b1");
        s.list.retain(|i| i.session_id != "b1");
        assert_eq!(cursor(&t, &s), "b2");
        t.step(&s, 5);
        assert_eq!(cursor(&t, &s), "b2", "끝에서 멈춘다");
        t.first(&s);
        assert_eq!(cursor(&t, &s), "[/w/a]");
    }

    #[test]
    fn folder_moves_and_goto() {
        let s = sessions();
        let mut t = Tree::default();
        t.reveal(&s, "a2");
        t.folder_step(&s, false);
        assert_eq!(cursor(&t, &s), "[/w/a]", "{{ 세션 줄이면 그 폴더 줄로");
        t.folder_step(&s, true);
        assert_eq!(cursor(&t, &s), "[/w/b]", "}} 다음 폴더 줄로");
        t.folder_step(&s, true);
        assert_eq!(cursor(&t, &s), "b1", "다음 폴더가 없으면 끝 줄로");
        t.folder_step(&s, false);
        assert_eq!(cursor(&t, &s), "[/w/b]");
        t.folder_step(&s, false);
        assert_eq!(cursor(&t, &s), "[/w/a]", "폴더 줄이면 앞 폴더 줄로");
        t.folder_step(&s, false);
        assert_eq!(cursor(&t, &s), "[/w/a]", "맨 위에서 멈춘다");
        t.goto(&s, 2);
        assert_eq!(cursor(&t, &s), "a2");
        t.goto(&s, 99);
        assert_eq!(cursor(&t, &s), "b1", "넘치면 끝 줄");
    }

    #[test]
    fn h_l_za_fold_folders_like_neo_tree() {
        let s = sessions();
        let mut t = Tree::default();
        t.reveal(&s, "a2");
        // h: 세션 줄이면 그 폴더 줄로 올라가 접는다
        t.collapse(&s);
        assert_eq!(cursor(&t, &s), "[/w/a]");
        assert_eq!(keys(&t, &s), vec!["[/w/a]", "[/w/b]", "b2", "b1"]);
        // 접힌 폴더 줄의 h: 올라갈 블록이 없어서 그대로
        t.collapse(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("[/w/a]".into(), 4));
        // l: 접힌 폴더 줄이면 편다 (커서는 그대로), 펼친 폴더 줄이면 첫 세션으로, 세션 줄이면 아무것도 안 한다
        t.expand(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("[/w/a]".into(), 7));
        t.expand(&s);
        assert_eq!(cursor(&t, &s), "a3");
        t.expand(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("a3".into(), 7));
        // 펼친 폴더 줄의 h: 접는다
        t.folder_step(&s, true);
        t.collapse(&s);
        assert_eq!(keys(&t, &s), vec!["[/w/a]", "a3", "a2", "a1", "[/w/b]"]);
        assert_eq!(cursor(&t, &s), "[/w/b]");
        // za: 폴더 줄이면 접기/펴기, 세션 줄이면 그 폴더를 접고 폴더 줄로 (vim에서 접힌 곳 안의 줄과 같다)
        t.fold(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("[/w/b]".into(), 7));
        t.step(&s, 2);
        assert_eq!(cursor(&t, &s), "b1");
        t.fold(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("[/w/b]".into(), 5));
        t.step(&s, -1);
        t.fold(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("[/w/a]".into(), 2), "a1에서 za");
    }

    /// 검토 R2: 커서가 따라가던 세션이 없어진 뒤(지움, 범위 밖으로) 보이는 커서 줄에서 za
    #[test]
    fn za_folds_from_the_shown_cursor_row_when_the_cursor_key_is_gone() {
        let mut s = sessions();
        let mut t = Tree::default();
        t.reveal(&s, "a2");
        t.removed(&s, "a2");
        s.list.retain(|i| i.session_id != "a2");
        assert_eq!(cursor(&t, &s), "a1");
        t.fold(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s)), ("[/w/a]".into(), vec!["[/w/a]".into(), "[/w/b]".into(), "b2".into(), "b1".into()]));
    }

    #[test]
    fn half_page_moves_view_and_cursor_together() {
        let s = sessions();
        let mut t = Tree::default();
        let mut v = WinView { height: 4, ..WinView::default() };
        t.first(&s);
        // 일곱 줄, 보이는 곳 넷: 반 화면은 둘
        t.half_page(&s, &mut v, true);
        assert_eq!((cursor(&t, &s), v.top), ("a2".into(), 2));
        t.half_page(&s, &mut v, true);
        assert_eq!((cursor(&t, &s), v.top), ("[/w/b]".into(), 3), "보이는 곳은 끝에서 멈춘다 (7 - 4)");
        t.half_page(&s, &mut v, true);
        t.half_page(&s, &mut v, true);
        assert_eq!((cursor(&t, &s), v.top), ("b1".into(), 3), "커서는 끝 줄까지");
        t.half_page(&s, &mut v, false);
        assert_eq!((cursor(&t, &s), v.top), ("[/w/b]".into(), 1));
        t.half_page(&s, &mut v, false);
        t.half_page(&s, &mut v, false);
        assert_eq!((cursor(&t, &s), v.top), ("[/w/a]".into(), 0), "맨 위에서 멈춘다");
        // 그린 적이 없으면 다섯 줄씩
        let mut t = Tree::default();
        t.first(&s);
        t.half_page(&s, &mut WinView::default(), true);
        assert_eq!(cursor(&t, &s), "b2");
    }

    #[test]
    fn scope_is_under_the_launch_folder_or_all_and_the_current_session_always_shows() {
        let mut s = Sessions::default();
        let at = |id: &str, cwd: &str, created: u64| SessionInfo { cwd: cwd.into(), ..info(id, SessionState::Idle, created, created) };
        s.set_all(vec![at("r1", "/w/p", 1), at("r2", "/w/p/sub", 2), at("x1", "/w/pq", 3), at("o1", "/other", 4)]);
        let mut t = Tree { root: Some("/w/p".into()), current: Some("r1".into()), ..Tree::default() };
        assert_eq!(keys(&t, &s), vec!["[/w/p]", "r1", "[/w/p/sub]", "r2"], "진입 경로와 그 아래 (앞 글자만 같은 /w/pq는 아니다)");
        assert_eq!(t.counts(&s), (2, 4));
        assert!(t.under_root());
        // 지금 세션은 범위 밖이어도 보인다
        t.current = Some("o1".into());
        assert_eq!(keys(&t, &s), vec!["[/other]", "o1", "[/w/p]", "r1", "[/w/p/sub]", "r2"]);
        // H: 모든 세션
        t.reveal(&s, "o1");
        t.toggle_scope(&s);
        assert_eq!((keys(&t, &s).len(), t.counts(&s), t.under_root()), (8, (4, 4), false));
        assert_eq!(cursor(&t, &s), "o1", "커서는 그대로");
        // 아래로 돌아올 때 커서 줄이 숨으면 지금 세션으로
        t.reveal(&s, "x1");
        t.toggle_scope(&s);
        assert_eq!(cursor(&t, &s), "o1");
        // 진입 경로가 없으면 늘 모든 세션
        let t = Tree::default();
        assert_eq!((keys(&t, &s).len(), t.under_root()), (8, false));
        // 진입 경로가 / 이면 모두 아래다
        let t = Tree { root: Some("/".into()), ..Tree::default() };
        assert_eq!(t.counts(&s), (4, 4));
    }

    /// main·sub (ADR-0018): m1 아래 s1·s2(s2는 아래 폴더), m2는 sub 없음, 다른 폴더의 o1
    fn family() -> Sessions {
        let mut s = Sessions::default();
        let at = |id: &str, cwd: &str, created: u64, parent: Option<&str>| SessionInfo {
            cwd: cwd.into(),
            parent_session_id: parent.map(String::from),
            ..info(id, SessionState::Idle, created, created)
        };
        s.set_all(vec![
            at("m1", "/w/a", 1, None),
            at("s1", "/w/a", 2, Some("m1")),
            at("s2", "/w/a/deep", 3, Some("m1")),
            at("m2", "/w/a", 4, None),
            at("o1", "/w/b", 5, None),
        ]);
        s
    }

    #[test]
    fn subs_sit_under_their_main_in_the_main_folder() {
        let mut s = family();
        let t = Tree::default();
        assert_eq!(keys(&t, &s), vec!["[/w/a]", "m2", "m1", "s2", "s1", "[/w/b]", "o1"], "아래 폴더의 sub(s2)도 main 폴더 묶음에");
        let rows = t.rows(&s);
        assert_eq!((rows[0].count, rows[2].count, rows[2].is_block(), rows[1].is_block()), (4, 2, true, false), "폴더는 sub까지 센다");
        assert_eq!((rows[3].parent, rows[3].cwd), (Some("m1"), "/w/a"));
        // 답 대기는 폴더·main 줄에 안쪽까지 합 (접었을 때 보인다)
        let mut waiting = s.get("s1").unwrap().clone();
        waiting.pending_permissions = vec![crate::sessions::tests::perm("p")];
        s.update(waiting);
        let rows = t.rows(&s);
        assert_eq!((rows[0].waiting, rows[2].waiting, rows[4].waiting), (1, 1, 1));
        // 부모가 목록에 없거나 sub인 세션은 main으로
        let mut lost = info("x1", SessionState::Idle, 9, 9);
        (lost.cwd, lost.parent_session_id) = ("/w/b".into(), Some("gone".into()));
        let mut deep = info("x2", SessionState::Idle, 10, 10);
        (deep.cwd, deep.parent_session_id) = ("/w/b".into(), Some("s1".into()));
        s.update(lost);
        s.update(deep);
        assert_eq!(keys(&t, &s)[5..], ["[/w/b]", "x2", "x1", "o1"]);
    }

    #[test]
    fn h_l_za_fold_mains_with_subs() {
        let s = family();
        let mut t = Tree::default();
        t.reveal(&s, "s1");
        // h: sub 줄이면 그 main 줄로 올라가 접는다
        t.collapse(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s)), ("m1".into(), vec!["[/w/a]".into(), "m2".into(), "m1".into(), "[/w/b]".into(), "o1".into()]));
        assert!(t.rows(&s)[2].collapsed);
        // 접힌 main 줄의 h: 그 폴더로 올라가 접는다
        t.collapse(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("[/w/a]".into(), 3));
        // l: 폴더 펴기 → 첫 main으로, main 줄의 l: 접혔으면 펴기, 펼쳤으면 첫 sub로. sub 없는 main·sub 줄은 그대로
        t.expand(&s);
        t.expand(&s);
        assert_eq!(cursor(&t, &s), "m2");
        t.expand(&s);
        assert_eq!(cursor(&t, &s), "m2", "sub 없는 main 줄의 l은 아무것도 하지 않는다");
        t.step(&s, 1);
        t.expand(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("m1".into(), 7), "접힌 main을 편다");
        t.expand(&s);
        assert_eq!(cursor(&t, &s), "s2", "펼친 main이면 첫 sub로");
        t.expand(&s);
        assert_eq!(cursor(&t, &s), "s2", "sub 줄의 l은 그대로");
        // za: sub 줄이면 그 main을 접고 main 줄로, main 줄이면 접기·펴기, sub 없는 main 줄이면 그 폴더
        t.fold(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("m1".into(), 5));
        t.fold(&s);
        assert_eq!(keys(&t, &s).len(), 7);
        t.step(&s, -1);
        t.fold(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("[/w/a]".into(), 3));
        // 펼친 main 줄의 h는 그 main만 접는다 (커서 그대로)
        t.reveal(&s, "m1");
        t.collapse(&s);
        assert_eq!((cursor(&t, &s), keys(&t, &s).len()), ("m1".into(), 5));
        // reveal은 접힌 main도 편다, main 줄의 Enter는 그 세션으로
        t.reveal(&s, "s2");
        assert_eq!(cursor(&t, &s), "s2");
        t.step(&s, -1);
        assert_eq!(t.open_row(&s), TreeOut::Open("m1".into()));
    }

    #[test]
    fn main_only_shows_the_current_family_and_scope_takes_whole_families() {
        let s = family();
        let mut t = Tree { current: Some("s2".into()), ..Tree::default() };
        t.reveal(&s, "o1");
        t.toggle_main_only(&s);
        assert_eq!(keys(&t, &s), vec!["[/w/a]", "m1", "s2", "s1"], "지금 세션(sub)의 main과 그 sub");
        assert_eq!((t.counts(&s), t.main_only_shown(&s)), ((3, 5), true));
        assert_eq!(cursor(&t, &s), "s2", "커서 줄이 숨으면 지금 세션으로");
        t.toggle_main_only(&s);
        assert_eq!(keys(&t, &s).len(), 7);
        // H는 지금 main만 보기를 끈다
        t.toggle_main_only(&s);
        t.toggle_scope(&s);
        assert!(!t.main_only && t.all);
        // 지금 세션이 목록에 없으면 보통 범위
        let t = Tree { current: Some("nope".into()), main_only: true, ..Tree::default() };
        assert_eq!((keys(&t, &s).len(), t.main_only_shown(&s)), (7, false));
        // 진입 경로 아래만: sub 하나라도 범위 안이면 가족이 통째로 보인다
        let t = Tree { root: Some("/w/a/deep".into()), ..Tree::default() };
        assert_eq!(keys(&t, &s), vec!["[/w/a]", "m1", "s2", "s1"]);
        assert_eq!(t.counts(&s), (3, 5));
    }

    #[test]
    fn delete_targets_cursor_or_selection() {
        let s = sessions();
        let mut t = Tree::default();
        t.first(&s);
        assert!(matches!(t.delete(&s), TreeOut::Notify(crate::state::Level::Warn, _)), "폴더 줄은 지우지 않는다");
        t.step(&s, 1);
        assert_eq!(t.delete(&s), TreeOut::Delete(vec!["a3".into()]));
    }

    #[test]
    fn select_range_then_enter_toggles_and_d_takes_marks_and_range() {
        let s = sessions();
        let mut t = Tree::default();
        t.reveal(&s, "a3");
        // V G d: 아래 끝까지 (폴더 줄은 빼고)
        t.select();
        t.last(&s);
        assert_eq!(t.delete(&s), TreeOut::Delete(vec!["a3".into(), "a2".into(), "a1".into(), "b2".into(), "b1".into()]));
        // V G Enter k k Enter d: 하나만 빼고
        t.cancel();
        t.reveal(&s, "a3");
        t.select();
        t.last(&s);
        assert_eq!(t.open_row(&s), TreeOut::None, "고르기 중 Enter는 세션으로 가지 않는다");
        assert_eq!(t.select_status(&s), Some((5, false)), "범위를 골랐고 범위는 닫혔다");
        t.step(&s, -1);
        t.open_row(&s);
        assert_eq!(t.delete(&s), TreeOut::Delete(vec!["a3".into(), "a2".into(), "a1".into(), "b1".into()]), "b2를 풀었다");
        // 범위에 안 고른 것이 하나라도 있으면 모두 고른다 (폴더 줄은 빼고)
        t.select();
        t.step(&s, -1);
        assert_eq!(cursor(&t, &s), "[/w/b]");
        assert_eq!(t.select_status(&s), Some((5, true)), "범위 안의 b2도 골라져 보인다");
        t.open_row(&s);
        assert_eq!(t.select_status(&s), Some((5, false)));
        // 범위가 모두 골라져 있으면 Enter는 푼다
        t.select();
        t.step(&s, 1);
        t.open_row(&s);
        assert_eq!(t.select_status(&s), Some((4, false)), "b2를 풀었다");
        // V를 두 번 누르면 고르지 않고 범위만 닫는다
        t.select();
        t.first(&s);
        t.select();
        assert_eq!(t.select_status(&s), Some((4, false)));
        // 고른 세션이 지워지면 고른 것에서 빠진다
        t.removed(&s, "a1");
        assert_eq!(t.select_status(&s), Some((3, false)));
        t.cancel();
        assert!(t.select.is_none() && t.select_status(&s).is_none());
    }
}
