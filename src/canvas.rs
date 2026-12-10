//! canvas buffer (porchr#46): Markdown 파일 하나를 읽기 전용으로 그린다. 대화 창과 같은 길로 그린다 (Markdown 줄, 본문 버퍼의
//! 글자 커서·찾기·복사·링크). 파일이 바뀌면 다시 읽는다 (고리의 0.5초 tick마다, 0.4초가 지났으면 고친 때·크기를 본다). porchr는 이 파일을 고치지 않는다.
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
mod tests {
    use super::*;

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
