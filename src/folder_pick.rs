//! 폴더 골라 새 세션 창 (로드맵 5b T8, `porchr-meta/docs/roadmap-review.md` 6-3 T8): 동작 `session.new_folder`.
//! `session.new`(Ctrl+N, `Space fn`)는 지금 세션의 폴더에, 트리 `a`는 커서 폴더에 바로 만든다. 이 창은 다른 폴더를 고른다.
//!
//! - 처음: 세션을 연 적이 있는 폴더가 최근 순 (연 때 있는 폴더만). 치면 거른다 (고르기 창과 같은 키: ↑↓·Ctrl+N/P, Ctrl+W, Ctrl+C)
//! - `/` `~` `.`로 시작하면 경로다: 그 폴더(있으면 맨 위)와 이름이 친 것으로 시작하는 아래 폴더. 숨은 폴더는 `.`을 쳤을 때만.
//!   상대 경로(`.` `..`)는 지금 세션의 폴더에서 본다
//! - Tab: 경로를 채운다 (셸처럼 겹치는 앞부분까지, 하나뿐이면 그 폴더 + `/`). 더 채울 것이 없으면 커서 줄의 폴더 + `/` (그 아래를 본다)
//! - Enter: 커서 줄의 폴더에 새 세션. 없는 폴더는 만들지 않고 알린다 (PHILOSOPHY 9번: 사용자 파일을 만들지 않는다). 창은 남는다
//! - 폴더를 읽는 것은 글이 바뀔 때뿐이다 (그릴 때는 읽지 않는다)

use crate::sessions::{Picker, PickerOutcome, Sessions};
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 경로 줄을 몇 개까지 (아래 폴더가 많을 때)
pub const MAX_ROWS: usize = 200;

/// 보이는 줄 하나
#[derive(Debug, Clone, PartialEq)]
pub struct FolderRow {
    /// 절대 경로
    pub path: String,
    /// 이 폴더에 있는 세션 수
    pub sessions: usize,
}

/// 키 하나의 결과
#[derive(Debug, PartialEq)]
pub enum Out {
    Handled,
    Close,
    /// 이 폴더에 새 세션 (창은 닫혔다). 실제 경로로 푼 것이다
    New(String),
    /// 알리고 창은 남는다
    Notify(String),
}

#[derive(Debug)]
pub struct FolderPick {
    pub picker: Picker,
    /// 세션을 연 폴더 (최근 순, 연 때 있던 폴더만)
    recent: Vec<String>,
    /// 폴더마다 세션 수
    counts: HashMap<String, usize>,
    /// 상대 경로의 기준 (지금 세션의 폴더)
    pub base: String,
    home: Option<String>,
    /// 지금 보이는 줄 (글이 바뀔 때 다시 만든다)
    pub rows: Vec<FolderRow>,
    /// 줄을 만든 글 (다르면 다시 만든다)
    built_for: String,
    /// 맨 위에 보이는 줄 (view가 커서가 보이게 고친다)
    pub top: usize,
}

impl FolderPick {
    /// 창을 연다. `base`는 지금 세션의 폴더, `home`은 `~`가 가리킬 곳
    pub fn new(sessions: &Sessions, base: &str, home: Option<String>) -> Self {
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut last: HashMap<&str, u64> = HashMap::new();
        for i in &sessions.list {
            *counts.entry(i.cwd.clone()).or_default() += 1;
            let t = last.entry(i.cwd.as_str()).or_default();
            *t = (*t).max(i.updated_ts.unwrap_or(i.created_ts));
        }
        let mut recent: Vec<(&str, u64)> = last.into_iter().filter(|(cwd, _)| Path::new(cwd).is_dir()).collect();
        recent.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let recent = recent.into_iter().map(|(cwd, _)| cwd.to_string()).collect();
        let mut f = Self { picker: Picker::default(), recent, counts, base: base.to_string(), home, rows: vec![], built_for: String::new(), top: 0 };
        f.refresh();
        f
    }

    pub fn text(&self) -> &str {
        self.picker.filter.text()
    }

    /// 경로를 치는 중인가 (`/` `~` `.`로 시작)
    pub fn path_mode(&self) -> bool {
        is_path(self.text())
    }

    /// 세션을 연 폴더가 하나도 없나
    pub fn no_recent(&self) -> bool {
        self.recent.is_empty()
    }

    /// 커서 줄
    pub fn cursor_row(&self) -> Option<&FolderRow> {
        self.rows.get(self.picker.cursor.min(self.rows.len().checked_sub(1)?))
    }

    /// 키 하나 (열려 있으면 모든 키를 먼저 받는다)
    pub fn key(&mut self, key: &KeyEvent) -> Out {
        if key.code == KeyCode::Tab && key.modifiers.is_empty() {
            self.complete();
            return Out::Handled;
        }
        if key.code == KeyCode::Enter && self.rows.is_empty() {
            return Out::Notify(self.nothing_here());
        }
        match self.picker.key(key, self.rows.len()) {
            PickerOutcome::Close => Out::Close,
            PickerOutcome::Select(i) => {
                let want = self.rows[i].path.clone();
                match std::fs::canonicalize(&want) {
                    Ok(p) if p.is_dir() => Out::New(p.to_string_lossy().into_owned()),
                    _ => Out::Notify(format!("폴더가 없다: {} (porchr는 폴더를 만들지 않는다)", self.tilde(&want))),
                }
            }
            PickerOutcome::Handled => {
                if self.text() != self.built_for {
                    self.refresh();
                }
                Out::Handled
            }
        }
    }

    /// 붙여 넣은 글 (한 줄로. 끝 줄바꿈은 뺀다: 터미널에서 복사한 경로)
    pub fn paste(&mut self, text: &str) {
        let one_line: String = text.trim_end_matches(['\n', '\r']).chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
        self.picker.filter.insert_str(&one_line);
        self.picker.cursor = 0;
        self.refresh();
    }

    /// `~`로 줄인 경로 (보이는 모양, Tab이 채우는 모양). 경로 조각 단위로 본다
    pub fn tilde(&self, path: &str) -> String {
        match self.home.as_deref().filter(|h| !h.is_empty()) {
            Some(h) if path == h => "~".into(),
            Some(h) => match path.strip_prefix(h).filter(|rest| rest.starts_with('/')) {
                Some(rest) => format!("~{rest}"),
                None => path.to_string(),
            },
            None => path.to_string(),
        }
    }

    /// Enter를 눌렀는데 줄이 없을 때의 알림
    fn nothing_here(&self) -> String {
        if self.path_mode() {
            format!("폴더가 없다: {} (porchr는 폴더를 만들지 않는다)", self.text())
        } else {
            "맞는 폴더가 없다 (경로는 / ~ . 로 시작해 친다)".into()
        }
    }

    /// 친 글로 줄을 다시 만든다
    fn refresh(&mut self) {
        self.top = 0;
        self.built_for = self.text().to_string();
        if !self.path_mode() {
            let f = self.text().trim().to_lowercase();
            self.rows = self
                .recent
                .iter()
                .filter(|p| f.is_empty() || format!("{} {}", self.tilde(p), p).to_lowercase().contains(&f))
                .map(|p| FolderRow { path: p.clone(), sessions: self.counts.get(p).copied().unwrap_or(0) })
                .collect();
            return;
        }
        let row = |p: &Path| {
            let path = p.to_string_lossy().into_owned();
            FolderRow { sessions: self.counts.get(&path).copied().unwrap_or(0), path }
        };
        let Some(look) = self.look() else {
            self.rows = vec![];
            return;
        };
        let mut rows = vec![];
        if look.prefix.is_empty() {
            rows.push(row(&look.dir));
        }
        rows.extend(look.names.iter().map(|n| row(&look.dir.join(n))));
        self.rows = rows;
    }

    /// 친 경로를 푼다: 볼 폴더(실제 경로), 친 이름(마지막 조각), 그 이름으로 시작하는 아래 폴더 (이름순, 같은 이름이 맨 위)
    fn look(&self) -> Option<Look> {
        let text = self.text();
        // 끝이 /이거나 ~ . ..뿐이면 그 폴더 자신과 그 아래. 아니면 마지막 / 앞이 폴더, 뒤가 이름
        let whole = text.ends_with('/') || matches!(text, "~" | "." | "..");
        let (dir_text, prefix) = if whole {
            (text, "")
        } else {
            match text.rfind('/') {
                Some(i) => (&text[..=i], &text[i + 1..]),
                None => ("", text),
            }
        };
        let dir = std::fs::canonicalize(self.expand(dir_text)?).ok().filter(|d| d.is_dir())?;
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .take(5000)
                    .filter(|e| e.path().is_dir())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.starts_with(prefix) && (prefix.starts_with('.') || !n.starts_with('.')))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        if let Some(i) = names.iter().position(|n| n == prefix) {
            let exact = names.remove(i);
            names.insert(0, exact);
        }
        names.truncate(MAX_ROWS);
        let dir_part = if whole && !text.ends_with('/') { format!("{text}/") } else { dir_text.to_string() };
        Some(Look { dir, prefix: prefix.to_string(), names, dir_part })
    }

    /// `~` `~/…`는 집 폴더, `/…`는 그대로, 나머지(`.` `..` `./…`, 빈 글)는 지금 세션의 폴더에서. `~사용자`는 풀지 않는다
    fn expand(&self, t: &str) -> Option<PathBuf> {
        if t == "~" || t.starts_with("~/") {
            return Some(PathBuf::from(format!("{}{}", self.home.as_deref()?, &t[1..])));
        }
        if t.starts_with('~') {
            return None;
        }
        if t.starts_with('/') {
            return Some(PathBuf::from(t));
        }
        Some(Path::new(&self.base).join(t))
    }

    /// Tab: 셸처럼 겹치는 앞부분까지 채우고(하나뿐이면 그 폴더 + /), 더 채울 것이 없으면 커서 줄의 폴더 + / (그 아래를 본다)
    fn complete(&mut self) {
        let mut next = None;
        if let Some(look) = self.path_mode().then(|| self.look()).flatten() {
            if let [one] = look.names.as_slice() {
                next = Some(format!("{}{one}/", look.dir_part));
            } else if let Some(common) = common_prefix(&look.names).filter(|c| c.len() > look.prefix.len()) {
                next = Some(format!("{}{common}", look.dir_part));
            }
        }
        let next = next.or_else(|| self.cursor_row().map(|r| format!("{}/", self.tilde(&r.path)).replace("//", "/")));
        if let Some(t) = next.filter(|t| t != self.text()) {
            self.picker.filter.set_text(&t);
            self.picker.cursor = 0;
            self.refresh();
        }
    }
}

/// 친 경로를 푼 것
struct Look {
    dir: PathBuf,
    prefix: String,
    names: Vec<String>,
    /// 친 글에서 폴더 부분 (Tab이 이름을 붙일 자리, 친 모양 그대로: `../`, `~/dev/`)
    dir_part: String,
}

/// 겹치는 앞부분 (글자 단위). 하나도 없으면 None
fn common_prefix(names: &[String]) -> Option<String> {
    let first = names.first()?;
    let mut end = first.len();
    for n in &names[1..] {
        end = first.char_indices().zip(n.chars()).take_while(|((_, a), b)| a == b).map(|((i, a), _)| i + a.len_utf8()).last().unwrap_or(0).min(end);
    }
    Some(first[..end].to_string())
}

fn is_path(text: &str) -> bool {
    text.starts_with(['/', '~', '.'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::tests::info;
    use porchr_proto::SessionState::Idle;
    use ratatui::crossterm::event::KeyModifiers;

    fn k(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    /// 시험 폴더: <tmp>/home/{dev/{porchr, porchr-meta, porchr-ui/src, .hidden, notes.txt}, gone 없음}
    fn tree() -> PathBuf {
        let root = std::env::temp_dir().join(format!("porchr-folder-pick-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["home/dev/porchr", "home/dev/porchr-meta", "home/dev/porchr-ui/src", "home/dev/.hidden", "home/other"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("home/dev/notes.txt"), "").unwrap();
        std::fs::canonicalize(root).unwrap()
    }

    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    fn typed(f: &mut FolderPick, text: &str) {
        for c in text.chars() {
            assert_eq!(f.key(&k(KeyCode::Char(c))), Out::Handled);
        }
    }

    fn paths(f: &FolderPick) -> Vec<String> {
        f.rows.iter().map(|r| f.tilde(&r.path)).collect()
    }

    fn pick(root: &Path) -> FolderPick {
        let home = root.join("home");
        let at = |id: &str, cwd: &Path, updated: u64| porchr_proto::SessionInfo { cwd: s(cwd), ..info(id, Idle, 1, updated) };
        let mut list = Sessions::default();
        list.set_all(vec![
            at("a", &home.join("dev/porchr"), 5),
            at("b", &home.join("other"), 9),
            at("c", &home.join("dev/porchr"), 7),
            at("d", &home.join("gone"), 20),
        ]);
        FolderPick::new(&list, &s(&home.join("dev/porchr")), Some(s(&home)))
    }

    #[test]
    fn recent_folders_first_by_last_activity_and_filtered_by_typing() {
        let root = tree();
        let mut f = pick(&root);
        assert!(!f.path_mode());
        assert_eq!(paths(&f), vec!["~/other", "~/dev/porchr"], "최근에 움직인 폴더가 위, 없는 폴더(gone)는 뺀다");
        assert_eq!(f.rows[1].sessions, 2, "폴더마다 세션 수");
        typed(&mut f, "DEV");
        assert_eq!(paths(&f), vec!["~/dev/porchr"], "치면 거른다 (대소문자 무시)");
        typed(&mut f, "없는");
        assert!(f.rows.is_empty());
        match f.key(&k(KeyCode::Enter)) {
            Out::Notify(m) => assert!(m.contains("맞는 폴더가 없다"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(f.key(&k(KeyCode::Esc)), Out::Close);
    }

    #[test]
    fn a_path_lists_that_folder_and_the_folders_under_it() {
        let root = tree();
        let mut f = pick(&root);
        typed(&mut f, "~/dev/");
        assert!(f.path_mode());
        assert_eq!(paths(&f), vec!["~/dev", "~/dev/porchr", "~/dev/porchr-meta", "~/dev/porchr-ui"], "그 폴더가 맨 위, 아래 폴더는 이름순, 파일·숨은 폴더는 뺀다");
        typed(&mut f, "porchr-");
        assert_eq!(paths(&f), vec!["~/dev/porchr-meta", "~/dev/porchr-ui"], "친 이름으로 시작하는 폴더");
        f.picker.filter.set_text("");
        typed(&mut f, "~/dev/porchr");
        assert_eq!(paths(&f), vec!["~/dev/porchr", "~/dev/porchr-meta", "~/dev/porchr-ui"], "그 이름의 폴더가 있으면 맨 위");
        assert_eq!(f.rows[0].sessions, 2);
        f.picker.filter.set_text("");
        typed(&mut f, "~/dev/.");
        assert_eq!(paths(&f), vec!["~/dev/.hidden"], "숨은 폴더는 .을 쳤을 때만");
        // 상대 경로는 지금 세션의 폴더(~/dev/porchr)에서
        f.picker.filter.set_text("");
        typed(&mut f, "../porchr-u");
        assert_eq!(paths(&f), vec!["~/dev/porchr-ui"]);
        f.picker.filter.set_text("");
        typed(&mut f, ".");
        assert_eq!(paths(&f), vec!["~/dev/porchr"], "., ..은 그 폴더");
        f.picker.filter.set_text("");
        typed(&mut f, s(&root.join("home/dev/porchr-ui")).as_str());
        assert_eq!(paths(&f), vec!["~/dev/porchr-ui"], "절대 경로");
        f.picker.filter.set_text("");
        typed(&mut f, "~nobody/x");
        assert!(f.rows.is_empty(), "~사용자 꼴은 풀지 않는다");
    }

    #[test]
    fn tab_completes_like_a_shell_then_descends_into_the_cursor_row() {
        let root = tree();
        let mut f = pick(&root);
        typed(&mut f, "~/dev/porchr-u");
        f.key(&k(KeyCode::Tab));
        assert_eq!(f.text(), "~/dev/porchr-ui/", "하나뿐이면 그 폴더 + /");
        assert_eq!(paths(&f), vec!["~/dev/porchr-ui", "~/dev/porchr-ui/src"], "채우면 줄도 바뀐다");
        f.picker.filter.set_text("");
        typed(&mut f, "~/dev/p");
        f.key(&k(KeyCode::Tab));
        assert_eq!(f.text(), "~/dev/porchr", "겹치는 앞부분까지");
        f.key(&k(KeyCode::Down));
        f.key(&k(KeyCode::Tab));
        assert_eq!(f.text(), "~/dev/porchr-meta/", "더 채울 것이 없으면 커서 줄의 폴더 + /");
        // 처음 목록에서 Tab: 커서 줄의 폴더로 들어간다 (그 아래를 본다)
        f.picker.filter.set_text("");
        f.key(&k(KeyCode::Backspace));
        assert!(!f.path_mode());
        f.key(&k(KeyCode::Down));
        f.key(&k(KeyCode::Tab));
        assert_eq!(f.text(), "~/dev/porchr/");
        // 상대 경로는 친 모양을 지킨다
        f.picker.filter.set_text("");
        typed(&mut f, "../porchr-m");
        f.key(&k(KeyCode::Tab));
        assert_eq!(f.text(), "../porchr-meta/");
        // 아무것도 없으면 그대로
        f.picker.filter.set_text("");
        typed(&mut f, "~/없는");
        f.key(&k(KeyCode::Tab));
        assert_eq!(f.text(), "~/없는");
    }

    #[test]
    fn enter_makes_a_session_in_the_cursor_folder_and_never_creates_a_folder() {
        let root = tree();
        let mut f = pick(&root);
        assert_eq!(f.key(&k(KeyCode::Enter)), Out::New(s(&root.join("home/other"))), "처음 줄 (최근 폴더)");
        let mut f = pick(&root);
        typed(&mut f, "../porchr-ui/./");
        assert_eq!(f.key(&k(KeyCode::Enter)), Out::New(s(&root.join("home/dev/porchr-ui"))), "실제 경로로 푼다");
        let mut f = pick(&root);
        typed(&mut f, "~/dev/새폴더");
        match f.key(&k(KeyCode::Enter)) {
            Out::Notify(m) => assert!(m.contains("폴더가 없다") && m.contains("만들지 않는다") && m.contains("~/dev/새폴더"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert!(!root.join("home/dev/새폴더").exists(), "폴더를 만들지 않는다");
        assert_eq!(f.text(), "~/dev/새폴더", "창은 남는다 (고쳐 친다)");
        // 고른 뒤 그사이 지워진 폴더
        let mut f = pick(&root);
        typed(&mut f, "~/dev/porchr-m");
        std::fs::remove_dir_all(root.join("home/dev/porchr-meta")).unwrap();
        assert!(matches!(f.key(&k(KeyCode::Enter)), Out::Notify(m) if m.contains("폴더가 없다")));
    }

    #[test]
    fn pasting_is_one_line_and_refreshes_rows() {
        let root = tree();
        let mut f = pick(&root);
        f.paste("~/dev/porchr-ui\n");
        assert_eq!(f.text(), "~/dev/porchr-ui", "끝 줄바꿈은 뺀다 (터미널에서 복사한 경로)");
        f.paste("\nx");
        assert_eq!(f.text(), "~/dev/porchr-ui x", "가운데 줄바꿈은 빈칸 (입력 줄은 한 줄)");
        f.picker.filter.set_text("");
        f.paste("~/dev/porchr-ui");
        assert_eq!(paths(&f), vec!["~/dev/porchr-ui"]);
    }
}
