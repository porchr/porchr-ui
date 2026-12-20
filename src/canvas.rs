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

/// `porchr.opt.canvas_open`: 에이전트가 이 porchr-ui가 보는 세션에서 캔버스를 쓰면 (코어 알림 `canvas.written`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpenMode {
    /// 알리기만 (그 캔버스를 여는 키와 같이)
    #[default]
    Notify,
    /// 지금 window를 나눠서 (`canvas_split` 쪽에)
    Split,
    /// 나누지 않고 지금 window의 buffer를 그 캔버스로
    Window,
    /// 새 탭(맨 끝)에. 그 탭으로 가지는 않고 알린다
    Tab,
}

impl OpenMode {
    pub fn parse(s: &str) -> Option<OpenMode> {
        Some(match s {
            "notify" => OpenMode::Notify,
            "split" => OpenMode::Split,
            "window" => OpenMode::Window,
            "tab" => OpenMode::Tab,
            _ => return None,
        })
    }
}

/// `porchr.opt.canvas_split`: 캔버스를 나눠서 띄울 쪽 (`canvas_open = "split"`, `canvas.open_last`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SplitSide {
    #[default]
    Right,
    Left,
    Below,
    Above,
}

impl SplitSide {
    pub fn parse(s: &str) -> Option<SplitSide> {
        Some(match s {
            "right" => SplitSide::Right,
            "left" => SplitSide::Left,
            "below" => SplitSide::Below,
            "above" => SplitSide::Above,
            _ => return None,
        })
    }

    pub fn place(self) -> crate::bufwin::Where {
        use crate::bufwin::Where;
        match self {
            SplitSide::Right => Where::Right,
            SplitSide::Left => Where::Left,
            SplitSide::Below => Where::Below,
            SplitSide::Above => Where::Above,
        }
    }
}

#[derive(Debug, Default)]
pub struct Canvases {
    pub docs: HashMap<PathBuf, Doc>,
    /// 띄우기 옵션 (`porchr.opt.canvas_open`·`canvas_split`, 플러그인 호스트가 놓는다)
    pub open: OpenMode,
    pub split: SplitSide,
    /// 이 porchr-ui가 보는 세션에서 에이전트가 마지막으로 쓴 캔버스 (실제 경로, `canvas.open_last`가 연다)
    pub last: Option<PathBuf>,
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

    /// 그 파일을 지금 다시 읽는다 (읽어 둔 글이 있을 때만: 에이전트가 썼다는 알림)
    pub fn reload(&mut self, path: &Path) {
        if let Some(d) = self.docs.get_mut(path) {
            load(path, d);
        }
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

    /// 이 porchr-ui가 그 세션을 보나: 지금 탭의 세션이거나 지금 탭의 window가 보인다 (크게 보기로 가려진 window도)
    pub(crate) fn sees_session(&self, sid: &str) -> bool {
        self.session_id == sid || self.tab.order().iter().any(|id| self.tab.win(*id).is_some_and(|w| w.buf.session() == Some(sid)))
    }

    /// 지금 탭에서 그 캔버스를 보이는 window (크게 보기로 가려진 window도: 탭에 있으면 다시 나누지 않는다)
    fn canvas_shown_at(&self, path: &Path) -> Option<u32> {
        self.tab.order().into_iter().find(|id| self.tab.win(*id).is_some_and(|w| matches!(&w.buf, crate::splits::Buf::Canvas(p) if p == path)))
    }

    /// 에이전트가 캔버스를 썼다 (코어 알림 `canvas.written`, 모든 연결에 온다). 이 porchr-ui가 그 세션을 보면 `canvas_open`대로: 알리기만
    /// (여는 키와 같이)·나눠서·지금 window에·새 탭에. 지금 탭에 이미 보이는 캔버스면 다시 그리기만 (`tab`이면 다른 탭에 보여도, 크게 보기에
    /// 가려진 window면 다시 읽고 `notify`는 알린다). 띄울 때
    /// 포커스는 옮기지 않는다 (에이전트의 일이 사용자가 치던 곳을 바꾸지 않게). 캔버스가 아니게 된 경로(지웠다)면 아무것도 하지 않는다
    pub fn canvas_written(&mut self, c: &porchr_proto::rpc::CanvasWritten) -> Option<crate::state::Effect> {
        use crate::splits::Buf;
        if !self.sees_session(&c.session_id) {
            return None;
        }
        let path = self.canvas_target(Path::new(&c.path)).ok()?;
        self.canvas.last = Some(path.clone());
        let shown_elsewhere = || self.tabs.all(&self.tab).any(|t| t.order().iter().any(|id| t.win(*id).is_some_and(|w| w.buf == Buf::Canvas(path.clone()))));
        let hint = self.hint(crate::keymap::Action::CanvasOpenLast, &t!("canvas.hint_open"));
        if let Some(id) = self.canvas_shown_at(&path) {
            self.canvas.reload(&path);
            // 크게 보기에 가려져 보이지 않으면 알리기는 한다 (다시 나누거나 지금 window를 바꾸지는 않는다)
            if self.canvas.open == OpenMode::Notify && !self.tab.shown().contains(&id) {
                self.notify(t!("canvas.written", name = c.name, hint = hint));
            }
            return None;
        }
        if self.canvas.open == OpenMode::Tab && shown_elsewhere() {
            self.canvas.reload(&path);
            return None;
        }
        match self.canvas.open {
            OpenMode::Notify => {
                self.notify(t!("canvas.written", name = c.name, hint = hint));
                None
            }
            OpenMode::Split => {
                // porchr가 이렇게 띄운 캔버스 window가 남아 porchr가 넣은 캔버스를 보이면 새로 나누지 않고 그 window의 buffer를 바꾼다.
                // 사용자가 연 캔버스 window(고르기 창·`gf` …)와, 사용자가 그 window에 다른 buffer를 연 뒤는 건드리지 않는다
                let auto = self.tab.auto_canvas.as_ref().filter(|(id, p)| self.tab.win(*id).is_some_and(|w| w.buf == Buf::Canvas(p.clone()))).map(|(id, _)| *id);
                if let Some(id) = auto {
                    self.tab.auto_canvas = Some((id, path.clone()));
                    return self.show_buf(id, Buf::Canvas(path));
                }
                let (dir, before) = self.canvas.split.place().split_dir()?;
                let cur = self.cur_win();
                self.tab.auto_canvas = self.tab.split_at(cur, dir, Buf::Canvas(path.clone()), before).map(|id| (id, path));
                None
            }
            OpenMode::Window => {
                let cur = self.cur_win();
                self.show_buf(cur, Buf::Canvas(path))
            }
            OpenMode::Tab => {
                let mut t = self.tab.sibling("");
                let w = t.cur;
                t.show(w, Buf::Canvas(path));
                let n = self.tabs.push(t);
                self.notify(t!("canvas.written_tab", name = c.name, tab = n));
                None
            }
        }
    }

    /// 에이전트가 마지막으로 쓴 캔버스를 연다 (`canvas.open_last`): 지금 탭에 보이면 그 window로, 아니면 지금 window가 대화를 보이면
    /// `canvas_split` 쪽에 나눠서, canvas·welcome이면 그 window에
    pub(crate) fn open_last_canvas(&mut self) -> Option<crate::state::Effect> {
        let Some(path) = self.canvas.last.clone() else {
            self.notify(t!("canvas.no_written"));
            return None;
        };
        if let Some(id) = self.canvas_shown_at(&path) {
            // 크게 보기가 그 window를 가리고 있으면 되돌린다
            if self.tab.zoom.is_some_and(|z| z != id) {
                self.tab.zoom = None;
            }
            if let Some(name) = self.tab.name_of(id) {
                self.set_focus(name);
            }
            return None;
        }
        let on_session = self.tab.win(self.cur_win()).is_some_and(|w| matches!(w.buf, crate::splits::Buf::Session(_)));
        let wh = if on_session { self.canvas.split.place() } else { crate::bufwin::Where::Here };
        self.open_canvas(path, wh)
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

    /// `canvas.written` 시험 틀: 세션 폴더 `dir`의 세션 s1 (목록에 있다), 캔버스 하나, 포커스는 입력창
    fn written_setup(dir: &Path) -> (crate::state::UiState, PathBuf, porchr_proto::rpc::CanvasWritten) {
        let p = canvas_file(dir, "f-1/계획.md", "# 계획\n");
        let mut st = crate::state::UiState::new("s1".into(), dir.display().to_string(), None);
        let mut me = crate::sessions::tests::info("s1", porchr_proto::SessionState::Idle, 1, 1);
        me.cwd = dir.display().to_string();
        st.sessions.set_all(vec![me]);
        st.set_focus(crate::keymap::WinName::INPUT);
        let c = porchr_proto::rpc::CanvasWritten {
            session_id: "s1".into(),
            dir: dir.join(DIR).display().to_string(),
            name: "f-1/계획".into(),
            path: p.display().to_string(),
            tool_call_id: "t1".into(),
        };
        (st, std::fs::canonicalize(&p).unwrap(), c)
    }

    /// `canvas_open = "notify"`(기본): 알리기만 (여는 키와 같이), 보지 않는 세션이면 아무것도, 이미 보이면 다시 그리기만.
    /// `canvas.open_last`는 마지막으로 쓴 캔버스를 대화 옆(`canvas_split`)에
    #[test]
    fn written_canvas_notifies_and_open_last_opens_it() {
        use crate::keymap::{Action, WinName};
        use crate::splits::Buf;
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let dir = crate::testdir::TestDir::new("canvas-written");
        let (mut st, real, c) = written_setup(&dir);
        st.handle(Action::CanvasOpenLast);
        assert!(st.live_notices(1)[0].contains("아직 에이전트가 쓴 캔버스가 없다"), "{:?}", st.live_notices(1));
        let other = porchr_proto::rpc::CanvasWritten { session_id: "다른".into(), ..c.clone() };
        assert!(st.canvas_written(&other).is_none());
        assert!(st.canvas.last.is_none(), "보지 않는 세션의 캔버스는 받지 않는다");
        st.key_names.insert(Action::CanvasOpenLast, "Space fc".into());
        assert!(st.canvas_written(&c).is_none());
        assert_eq!(st.live_notices(1)[0], "에이전트가 캔버스를 썼다: f-1/계획 (Space fc 열기)");
        assert_eq!(st.tab.order(), vec![1], "알리기만 (나누지 않는다)");
        assert_eq!(st.focus, WinName::INPUT);
        // 여는 키: 대화 옆 canvas_split 쪽 (기본 오른쪽)
        st.set_focus(WinName::TRANSCRIPT);
        st.handle(Action::CanvasOpenLast);
        assert_eq!(st.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Canvas(real.clone())));
        assert_eq!(st.focus, crate::splits::canvas_name(2));
        // 이미 보이면 다시 그리기만 (알림 없음), 여는 키는 그 window로
        let n = st.history.len();
        std::fs::write(&real, "# 계획\n\n- 고친 줄\n").unwrap();
        let _ = st.canvas.doc(&real);
        st.canvas.docs.get_mut(&real).unwrap().text.clear();
        assert!(st.canvas_written(&c).is_none());
        assert_eq!(st.history.len(), n, "이미 보이면 알리지 않는다");
        assert!(st.canvas.doc(&real).text.contains("고친 줄"), "바로 다시 읽는다");
        // 대화를 크게 보는 동안(캔버스 window가 가려졌다): 다시 읽고 알린다 (나누지는 않는다)
        st.tab.zoom = Some(1);
        st.canvas_written(&c);
        assert_eq!((st.history.len(), st.tab.order().len()), (n + 1, 2), "가려졌으면 알린다");
        st.tab.zoom = None;
        st.set_focus(WinName::TRANSCRIPT);
        st.handle(Action::CanvasOpenLast);
        assert_eq!((st.focus, st.tab.order()), (crate::splits::canvas_name(2), vec![1, 2]), "보이는 canvas window로");
        // 캔버스가 아니게 된 경로 (지웠다): 아무것도
        std::fs::remove_file(&real).unwrap();
        st.canvas.last = None;
        assert!(st.canvas_written(&c).is_none());
        assert!(st.canvas.last.is_none());
    }

    /// `canvas_open = "split"`(canvas_split 쪽에 나눠서)·`"window"`(지금 window에)·`"tab"`(새 탭, 가지 않는다): 포커스는 그대로,
    /// 다시 써도 한 번만 띄운다
    #[test]
    fn written_canvas_opens_by_the_option_without_moving_the_focus() {
        use crate::keymap::WinName;
        use crate::splits::{Buf, Split};
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let dir = crate::testdir::TestDir::new("canvas-written");
        // split, 왼쪽
        let (mut st, real, c) = written_setup(&dir);
        (st.canvas.open, st.canvas.split) = (OpenMode::Split, SplitSide::Left);
        assert!(st.canvas_written(&c).is_none());
        assert!(matches!(&st.tab.root, Split::Node(crate::layout::Dir::Row, kids) if kids[0].0 == Split::Leaf(2) && kids[1].0 == Split::Leaf(1)), "왼쪽에: {:?}", st.tab.root);
        assert_eq!(st.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Canvas(real.clone())));
        assert_eq!(st.focus, WinName::INPUT, "포커스는 그대로");
        st.canvas_written(&c);
        assert_eq!(st.tab.order().len(), 2, "다시 써도 한 번만");
        // 대화 window를 크게 보는 동안 다시 써도: 탭에 있는 캔버스라 다시 나누지 않고 크게 보기도 그대로
        st.tab.zoom = Some(1);
        st.canvas_written(&c);
        assert_eq!((st.tab.order().len(), st.tab.zoom), (2, Some(1)), "크게 보기로 가려진 캔버스도 탭에 있다");
        // 여는 키는 크게 보기를 풀고 그 window로
        st.handle(crate::keymap::Action::CanvasOpenLast);
        assert_eq!((st.tab.zoom, st.focus), (None, crate::splits::canvas_name(2)));
        // split, 아래
        let (mut st, _, c) = written_setup(&dir);
        (st.canvas.open, st.canvas.split) = (OpenMode::Split, SplitSide::Below);
        st.canvas_written(&c);
        assert!(matches!(&st.tab.root, Split::Node(crate::layout::Dir::Col, kids) if kids[1].0 == Split::Leaf(2)), "{:?}", st.tab.root);
        // window: 지금 window의 buffer가 그 캔버스
        let (mut st, real, c) = written_setup(&dir);
        st.canvas.open = OpenMode::Window;
        st.canvas_written(&c);
        assert_eq!((st.tab.order(), st.tab.win(1).map(|w| w.buf.clone())), (vec![1], Some(Buf::Canvas(real.clone()))));
        assert_eq!(st.focus, WinName::INPUT);
        assert_eq!(st.session_id, "s1", "입력창은 그 세션 그대로");
        // tab: 맨 끝 새 탭, 지금 탭 그대로, 알린다. 다른 탭에 보이면 다시 띄우지 않는다
        let (mut st, real, c) = written_setup(&dir);
        st.canvas.open = OpenMode::Tab;
        st.canvas_written(&c);
        assert_eq!((st.tabs.count(), st.tab_index()), (2, 1), "새 탭에 두고 가지 않는다");
        assert_eq!(st.live_notices(1)[0], "에이전트가 쓴 캔버스를 2번 탭에 열었다: f-1/계획");
        assert!(st.tabs.get(1).is_some_and(|t| t.win(t.cur).is_some_and(|w| w.buf == Buf::Canvas(real.clone()))));
        st.canvas_written(&c);
        assert_eq!(st.tabs.count(), 2, "다른 탭에 보이면 다시 그리기만");
    }

    /// `canvas_open = "split"`: porchr가 띄운 캔버스 window가 남아 있으면 다른 캔버스도 그 window에 (캔버스마다 또 나누지 않는다,
    /// 포커스는 그대로). 사용자가 연 캔버스 window는 그대로, porchr가 띄운 window를 닫으면 다시 나눈다
    #[test]
    fn split_reuses_the_canvas_window_porchr_opened() {
        use crate::keymap::WinName;
        use crate::splits::Buf;
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let dir = crate::testdir::TestDir::new("canvas-split-reuse");
        let (mut st, real, c) = written_setup(&dir);
        st.canvas.open = OpenMode::Split;
        let written = |name: &str| {
            let p = canvas_file(&dir, &format!("{name}.md"), &format!("# {name}\n"));
            (std::fs::canonicalize(&p).unwrap(), porchr_proto::rpc::CanvasWritten { name: name.into(), path: p.display().to_string(), ..c.clone() })
        };
        st.canvas_written(&c);
        assert_eq!(st.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Canvas(real.clone())));
        let (two, c2) = written("둘");
        st.canvas_written(&c2);
        assert_eq!(st.tab.order(), vec![1, 2], "window는 대화·캔버스 둘");
        assert_eq!(st.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Canvas(two.clone())), "나중 캔버스를 보인다");
        assert_eq!(st.focus, WinName::INPUT, "포커스는 그대로");
        // 사용자가 연 캔버스 window는 그대로
        st.set_focus(WinName::TRANSCRIPT);
        let (three, _) = written("셋");
        st.open_canvas(three.clone(), crate::bufwin::Where::Below);
        let mine = st.tab.order().into_iter().find(|id| st.tab.win(*id).is_some_and(|w| w.buf == Buf::Canvas(three.clone()))).expect("사용자가 연 window");
        let (four, c4) = written("넷");
        st.canvas_written(&c4);
        assert_eq!(st.tab.order().len(), 3);
        assert_eq!(st.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Canvas(four)), "porchr가 띄운 window에");
        assert_eq!(st.tab.win(mine).map(|w| w.buf.clone()), Some(Buf::Canvas(three)), "사용자가 연 window는 그대로");
        // porchr가 띄운 window에 사용자가 다른 캔버스를 열었으면 다시 쓰지 않는다 (이제 사용자의 것)
        let (five, _) = written("다섯");
        let _ = st.show_buf(2, Buf::Canvas(five.clone()));
        st.canvas_written(&c2);
        assert_eq!(st.tab.order().len(), 4, "새로 나눈다");
        assert_eq!(st.tab.win(2).map(|w| w.buf.clone()), Some(Buf::Canvas(five)), "사용자가 연 캔버스 그대로");
        let (auto, _) = st.tab.auto_canvas.clone().expect("새 window");
        // 대화를 보이게 바꿔도 다시 쓰지 않는다
        let id = st.session_id.clone();
        let _ = st.show_buf(auto, Buf::Session(id));
        st.canvas_written(&c4);
        assert_eq!(st.tab.order().len(), 5, "새로 나눈다");
        let (auto, _) = st.tab.auto_canvas.clone().expect("새 window");
        // 닫으면 다시 나눈다
        st.tab.close(auto).unwrap();
        st.canvas_written(&c);
        assert_eq!(st.tab.order().len(), 5, "닫은 뒤에는 다시 나눈다");
        assert_ne!(st.tab.auto_canvas.map(|(id, _)| id), Some(auto));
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
