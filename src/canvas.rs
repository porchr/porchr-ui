//! canvas buffer (porchr#46·#47): 캔버스 파일 하나를 읽기 전용으로 그린다. 대화 창과 같은 길로 그린다 (Markdown 줄, 본문 버퍼의
//! 글자 커서·찾기·복사·링크). 파일이 바뀌면 다시 읽는다 (고리의 0.5초 tick마다, 0.4초가 지났으면 고친 때·크기를 본다). porchr는 이 파일을 고치지 않는다.
//!
//! 캔버스는 porchr가 아는 세션의 main 폴더 `.porchr/canvas/` 아래 `.md`다 (어느 프로젝트의 것이든). 그 밖의 파일은 canvas buffer로 읽지
//! 않는다: 여는 길(`canvas.open`·`gf`·`<C-w>f`·`<C-w>gf`·고르기 창)이 모두 [`UiState::canvas_target`]을 거친다.
//!
//! 글은 경로마다 한 벌, 본문 버퍼(커서·고르기)는 window마다 한 벌이다. 포커스가 있는 canvas window의 본문 버퍼는 `UiState::body`에
//! 있다 (`UiState::use_body`): 대화 창의 이동·찾기·복사 코드를 그대로 쓴다.

use crate::body::Body;
use crate::wrap::ScreenRow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// 읽는 파일 크기 한도 (넘으면 앞만 읽고 알린다)
const MAX_BYTES: u64 = 4 << 20;
/// 파일이 바뀌었는지 보는 사이
const CHECK_EVERY: Duration = Duration::from_millis(400);

/// 파일 하나의 글
#[derive(Debug, Default)]
pub struct Doc {
    pub text: String,
    /// 마지막으로 읽은 때의 (고친 때, 크기). 바뀌면 다시 읽는다
    stamp: Option<(SystemTime, u64)>,
    /// 읽지 못한 까닭 (없어졌다, 권한 …)
    pub err: Option<String>,
    /// 너무 커서 앞만 읽었다
    pub cut: bool,
    /// 그린 Markdown (폭, 줄)
    rows: Option<(usize, std::rc::Rc<Vec<ScreenRow>>)>,
    /// 글을 다시 읽은 수 (본문 버퍼를 다시 만든다)
    pub gen: u64,
}

#[derive(Debug, Default)]
pub struct Canvases {
    pub docs: HashMap<PathBuf, Doc>,
    /// window마다 본문 버퍼. 지금 `UiState::body`에 든 window의 것은 여기 없다
    pub bodies: HashMap<u32, Body>,
    /// window마다 본문 버퍼를 만든 때의 (경로, 폭, 글 판)
    pub built: HashMap<u32, (PathBuf, usize, u64)>,
    checked: Option<Instant>,
}

impl Canvases {
    /// 그 파일의 글 (처음이면 읽는다)
    pub fn doc(&mut self, path: &Path) -> &Doc {
        self.docs.entry(path.to_path_buf()).or_insert_with(|| {
            let mut d = Doc::default();
            load(path, &mut d);
            d
        })
    }

    /// 그 파일을 그린 줄 (폭이 같고 글이 그대로면 담아 둔 것)
    pub fn rows(&mut self, path: &Path, width: usize) -> std::rc::Rc<Vec<ScreenRow>> {
        self.doc(path);
        let d = self.docs.get_mut(path).expect("doc");
        if let Some((w, rows)) = &d.rows {
            if *w == width {
                return rows.clone();
            }
        }
        let rows = std::rc::Rc::new(render(d, width));
        d.rows = Some((width, rows.clone()));
        rows
    }

    /// 보이는 canvas 파일이 바뀌었으면 다시 읽는다 (0.5초마다, 보이지 않는 글은 버린다). 바뀐 것이 있으면 true
    pub fn refresh(&mut self, shown: &[PathBuf], now: Instant) -> bool {
        self.docs.retain(|p, _| shown.contains(p));
        if self.checked.is_some_and(|t| now.duration_since(t) < CHECK_EVERY) {
            return false;
        }
        self.checked = Some(now);
        let mut changed = false;
        for (p, d) in self.docs.iter_mut() {
            if stamp(p) != d.stamp || (d.err.is_some() && p.exists()) {
                load(p, d);
                changed = true;
            }
        }
        changed
    }

    /// window가 없어졌다 (닫았거나 session buffer로 바뀌었다)
    pub fn forget_win(&mut self, id: u32) {
        self.bodies.remove(&id);
        self.built.remove(&id);
    }
}

/// 캔버스 폴더의 자리: main 폴더 아래 (코어와 같다)
pub const DIR: &str = ".porchr/canvas";

/// 캔버스로 열지 않는 까닭
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refuse {
    /// 파일이 없다 (없어졌다, 폴더다)
    NotFile,
    /// 캔버스 폴더 밖이거나 `.md`가 아니다
    NotCanvas,
}

fn is_md(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "md")
}

/// `path`가 캔버스면 그 실제 경로: 캔버스 폴더(`dirs`, 실제 경로) 아래 `.md`. 경로와 그 실제 경로를 다 본다 (symlink로 들어간 폴더는
/// 캔버스, 캔버스 안에서 밖을 가리키는 링크는 아니다: 코어가 `canvas.written`을 알리는 것과 같은 규칙). `.md`가 아니면 파일을 보지도 않는다
pub fn resolve(path: &Path, dirs: &[PathBuf]) -> Result<PathBuf, Refuse> {
    if !is_md(path) {
        return Err(Refuse::NotCanvas);
    }
    let real = std::fs::canonicalize(path).map_err(|_| Refuse::NotFile)?;
    if !is_md(&real) {
        return Err(Refuse::NotCanvas);
    }
    if !dirs.iter().any(|d| real.strip_prefix(d).is_ok_and(|rel| rel.components().all(|c| matches!(c, std::path::Component::Normal(_))))) {
        return Err(Refuse::NotCanvas);
    }
    if !real.is_file() {
        return Err(Refuse::NotFile);
    }
    Ok(real)
}

impl crate::state::UiState {
    /// porchr가 아는 세션들의 캔버스 폴더 (실제 경로, 있는 것만). 세션마다 main 폴더의 `.porchr/canvas`: main 폴더는 sub면 부모 세션의 폴더,
    /// 부모가 목록에 없으면 자기 폴더다 (코어와 같은 규칙). 세션 목록을 아직 받지 않았으면 지금 세션의 폴더
    pub fn canvas_dirs(&self) -> Vec<PathBuf> {
        let mut mains: Vec<&str> = self
            .sessions
            .list
            .iter()
            .map(|i| i.parent_session_id.as_deref().and_then(|p| self.sessions.get(p)).map_or(i.cwd.as_str(), |m| m.cwd.as_str()))
            .collect();
        if !self.session_id.is_empty() && self.sessions.get(&self.session_id).is_none() && !self.cwd.is_empty() {
            mains.push(self.cwd.as_str());
        }
        mains.sort_unstable();
        mains.dedup();
        let mut dirs: Vec<PathBuf> = mains.into_iter().filter_map(|m| std::fs::canonicalize(Path::new(m).join(DIR)).ok()).collect();
        dirs.sort();
        dirs.dedup();
        dirs
    }

    /// 캔버스로 열 수 있나: 그 실제 경로, 아니면 알릴 글 (파일을 읽지 않는다)
    pub fn canvas_target(&self, path: &Path) -> Result<PathBuf, String> {
        let shown = || crate::view::home_short(&path.to_string_lossy());
        resolve(path, &self.canvas_dirs()).map_err(|r| match r {
            Refuse::NotFile => t!("canvas.not_file", path = shown()).into_owned(),
            Refuse::NotCanvas => t!("canvas.not_canvas", path = shown()).into_owned(),
        })
    }
}

fn stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn load(p: &Path, d: &mut Doc) {
    use std::io::Read;
    d.stamp = stamp(p);
    d.rows = None;
    d.gen += 1;
    d.cut = false;
    match std::fs::File::open(p) {
        Ok(f) => {
            let mut bytes = vec![];
            match f.take(MAX_BYTES + 1).read_to_end(&mut bytes) {
                Ok(_) => {
                    if bytes.len() as u64 > MAX_BYTES {
                        bytes.truncate(MAX_BYTES as usize);
                        d.cut = true;
                    }
                    d.text = String::from_utf8_lossy(&bytes).into_owned();
                    d.err = None;
                }
                Err(e) => {
                    d.text.clear();
                    d.err = Some(e.to_string());
                }
            }
        }
        Err(e) => {
            d.text.clear();
            d.err = Some(e.to_string());
        }
    }
}

/// 글 → 화면 줄. 읽지 못했으면 그 까닭 한 줄, 빈 파일이면 흐린 안내 한 줄
fn render(d: &Doc, width: usize) -> Vec<ScreenRow> {
    use ratatui::style::Style;
    use ratatui::text::{Line, Span};
    let dim = crate::theme::hl(crate::theme::Hl::Dim);
    if let Some(e) = &d.err {
        return vec![ScreenRow::plain(Line::from(Span::styled(t!("canvas.read_failed", error = e).into_owned(), crate::theme::hl(crate::theme::Hl::Error))))];
    }
    if d.text.trim().is_empty() {
        return vec![ScreenRow::plain(Line::from(Span::styled(t!("canvas.empty").into_owned(), dim)))];
    }
    let mut rows = crate::markdown::render_rows(&d.text, width, Style::new());
    if d.cut {
        rows.push(ScreenRow::plain(Line::from(Span::styled(t!("canvas.cut", mib = MAX_BYTES >> 20).into_owned(), dim))));
    }
    rows
}

/// 목록·buffer 줄에 보일 이름: 파일 이름
pub fn label(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 시험용 캔버스: 세션 폴더 `dir`의 캔버스 폴더 아래 `name` (폴더를 만든다)
    pub fn canvas_file(dir: &Path, name: &str, text: &str) -> PathBuf {
        let p = dir.join(DIR).join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }

    /// 캔버스는 캔버스 폴더 아래 `.md`만 (실제 경로로): `.md`가 아니다·폴더 밖·`..`로 나간다·밖을 가리키는 링크·폴더는 아니다,
    /// symlink로 들어간 캔버스 폴더는 캔버스다
    #[test]
    fn resolve_takes_only_md_files_under_a_canvas_folder() {
        let dir = crate::testdir::TestDir::new("canvas-resolve");
        let plan = canvas_file(&dir, "f-1/계획.md", "# 계획\n");
        let dirs = vec![std::fs::canonicalize(dir.join(DIR)).unwrap()];
        assert_eq!(resolve(&plan, &dirs), Ok(std::fs::canonicalize(&plan).unwrap()));
        let txt = canvas_file(&dir, "notes.txt", "x");
        assert_eq!(resolve(&txt, &dirs), Err(Refuse::NotCanvas), ".md가 아니다");
        std::fs::write(dir.join("README.md"), "# 밖\n").unwrap();
        assert_eq!(resolve(&dir.join("README.md"), &dirs), Err(Refuse::NotCanvas), "캔버스 폴더 밖");
        assert_eq!(resolve(&dir.join(DIR).join("f-1/../../../README.md"), &dirs), Err(Refuse::NotCanvas), "..로 나간다");
        std::os::unix::fs::symlink(dir.join("README.md"), dir.join(DIR).join("link.md")).unwrap();
        assert_eq!(resolve(&dir.join(DIR).join("link.md"), &dirs), Err(Refuse::NotCanvas), "캔버스 안에서 밖을 가리키는 링크");
        std::fs::create_dir_all(dir.join(DIR).join("dir.md")).unwrap();
        assert_eq!(resolve(&dir.join(DIR).join("dir.md"), &dirs), Err(Refuse::NotFile), "폴더");
        assert_eq!(resolve(&dir.join(DIR).join("없는.md"), &dirs), Err(Refuse::NotFile));
        assert_eq!(resolve(&plan, &[]), Err(Refuse::NotCanvas), "아는 캔버스 폴더가 없다");
        // 프로젝트 폴더로 가는 길이 symlink여도 (`~/dev` → 외장 SSD처럼) 캔버스
        let alias = crate::testdir::TestDir::new("canvas-alias");
        std::os::unix::fs::symlink(&*dir, alias.join("p")).unwrap();
        assert!(resolve(&alias.join("p").join(DIR).join("f-1/계획.md"), &dirs).is_ok());
    }

    /// 캔버스 폴더: 세션마다 main 폴더의 `.porchr/canvas` (sub는 부모 세션의 폴더, 부모가 목록에 없으면 자기 폴더), 다른 프로젝트 세션의 것도.
    /// 세션 목록을 아직 받지 않았으면 지금 세션의 폴더
    #[test]
    fn canvas_dirs_follow_the_main_folder_of_every_known_session() {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let (a, b, c) = (crate::testdir::TestDir::new("canvas-a"), crate::testdir::TestDir::new("canvas-b"), crate::testdir::TestDir::new("canvas-c"));
        for d in [&a, &b, &c] {
            std::fs::create_dir_all(d.join(DIR)).unwrap();
        }
        std::fs::create_dir_all(a.join("sub")).unwrap();
        std::fs::create_dir_all(a.join("sub").join(DIR)).unwrap();
        let cwd = |d: &Path| d.display().to_string();
        let mut st = crate::state::UiState::new("m".into(), cwd(&a), None);
        assert_eq!(st.canvas_dirs(), vec![a.join(DIR)], "목록을 받기 전: 지금 세션의 폴더");
        let mut m = info("m", Idle, 1, 1);
        m.cwd = cwd(&a);
        let mut sub = info("sub", Idle, 1, 1);
        sub.cwd = cwd(&a.join("sub"));
        sub.parent_session_id = Some("m".into());
        let mut orphan = info("orphan", Idle, 1, 1);
        orphan.cwd = cwd(&b);
        orphan.parent_session_id = Some("gone".into());
        let mut other = info("other", Idle, 1, 1);
        other.cwd = cwd(&c);
        st.sessions.set_all(vec![m, sub, orphan, other]);
        let mut want = vec![a.join(DIR), b.join(DIR), c.join(DIR)];
        want.sort();
        assert_eq!(st.canvas_dirs(), want, "하위 폴더 sub는 main 폴더의 것 (자기 폴더의 .porchr/canvas가 아니다), 부모가 없으면 자기 폴더");
        std::fs::write(a.join("sub").join(DIR).join("x.md"), "x").unwrap();
        assert!(st.canvas_target(&a.join("sub").join(DIR).join("x.md")).is_err(), "하위 폴더 sub의 폴더 안 .porchr/canvas는 캔버스가 아니다");
    }

    #[test]
    fn reads_once_then_again_when_the_file_changes() {
        let dir = crate::testdir::TestDir::new("canvas");
        let p = dir.join("plan.md");
        std::fs::write(&p, "# 계획\n\n- 하나\n").unwrap();
        let mut c = Canvases::default();
        assert!(c.doc(&p).text.contains("하나"));
        let g = c.doc(&p).gen;
        let rows = c.rows(&p, 40);
        assert!(rows.iter().any(|r| r.content().contains("계획")), "Markdown 머리 줄");
        assert!(!rows.iter().any(|r| r.content().contains('#')), "# 없이");
        let t0 = Instant::now();
        assert!(!c.refresh(std::slice::from_ref(&p), t0), "바뀌지 않았다");
        std::fs::write(&p, "# 계획\n\n- 하나\n- 둘째 줄이 더 길다\n").unwrap();
        assert!(!c.refresh(std::slice::from_ref(&p), t0 + Duration::from_millis(100)), "사이가 짧으면 보지 않는다");
        assert!(c.refresh(std::slice::from_ref(&p), t0 + Duration::from_secs(1)), "크기가 바뀌었다");
        assert!(c.doc(&p).gen > g);
        assert!(c.rows(&p, 40).iter().any(|r| r.content().contains("둘째")));
        std::fs::remove_file(&p).unwrap();
        assert!(c.refresh(std::slice::from_ref(&p), t0 + Duration::from_secs(2)));
        assert!(c.doc(&p).err.is_some(), "없어지면 까닭");
        assert_eq!(c.rows(&p, 40).len(), 1);
        // 보이지 않는 글은 버린다
        c.refresh(&[], t0 + Duration::from_secs(3));
        assert!(c.docs.is_empty());
    }
}
