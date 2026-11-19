//! Lua 패널의 버퍼·창 저장소 (로드맵 UP-2a2, 플러그인 API 3, ADR-0039). 플러그인의 Lua가 바로 바꾸고(`porchr.buf`·`porchr.win`,
//! panel_api.rs) 엔진이 그릴 때 읽는다. UI 상태(`UiState`)를 바꾸는 일만 "쌓고 꺼내기"(ADR-0007)로 하고, 저장소는 Lua 호출 안에서
//! 바로 바뀌어서 `line_count` 등을 바로 읽어도 맞다. 저장소는 플러그인 호스트가 갖고 `UiState`는 같은 것을 가리키기만 해서 세션을
//! 바꿔도 남는다.
//!
//! 줄 번호는 모두 0부터다 (`porchr.buf.set_lines`의 `start`·`stop`은 nvim과 같고, 창 커서 줄도 같은 번호를 쓴다:
//! `porchr.buf.get_data(b, porchr.win.get_cursor(w))`).

use mlua::RegistryKey;
use ratatui::style::Style;
use std::collections::BTreeMap;

/// 줄 조각: 글과 이름표(`"TreeFolder"`) 또는 꾸밈 (`{ fg = "#89b4fa", bold = true }`). 이름표는 그릴 때 테마로 푼다
/// (모르는 이름은 꾸밈 없이. 플러그인이 정하는 이름표 `porchr.hl.set`은 UP-2b)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chunk {
    pub text: String,
    pub hl: Option<String>,
    pub style: Style,
}

impl Chunk {
    pub fn plain(text: impl Into<String>) -> Chunk {
        Chunk { text: text.into(), ..Default::default() }
    }
}

/// 버퍼의 줄 하나: 조각들과 플러그인이 붙인 값(`data`: 아무 Lua 값, 엔진은 들고만 있다)
#[derive(Default)]
pub struct PLine {
    pub chunks: Vec<Chunk>,
    pub data: Option<RegistryKey>,
}

impl PLine {
    pub fn text(&self) -> String {
        self.chunks.iter().map(|c| c.text.as_str()).collect()
    }
}

pub struct Buf {
    pub lines: Vec<PLine>,
}

#[derive(Default)]
pub struct Panels {
    bufs: BTreeMap<u32, Buf>,
    next_buf: u32,
    /// 지금 읽는 플러그인 (차례 번호)
    pub loading: Option<usize>,
}

impl Panels {
    pub fn buf_create(&mut self) -> u32 {
        self.next_buf += 1;
        self.bufs.insert(self.next_buf, Buf { lines: vec![] });
        self.next_buf
    }

    pub fn buf(&self, id: u32) -> Option<&Buf> {
        self.bufs.get(&id)
    }

    pub fn buf_delete(&mut self, id: u32) -> bool {
        self.bufs.remove(&id).is_some()
    }

    /// 줄 바꾸기 (nvim `nvim_buf_set_lines`): `[start, stop)`을 `lines`로. 음수는 끝에서 (-1 = 마지막 줄 뒤). 범위를 벗어나면 오류
    pub fn set_lines(&mut self, id: u32, start: i64, stop: i64, lines: Vec<PLine>) -> Result<(), String> {
        let b = self.bufs.get_mut(&id).ok_or_else(|| no_buf(id))?;
        let (s, e) = span(b.lines.len(), start, stop)?;
        b.lines.splice(s..e, lines);
        Ok(())
    }

    /// `[start, stop)`의 줄 글
    pub fn get_lines(&self, id: u32, start: i64, stop: i64) -> Result<Vec<String>, String> {
        let b = self.bufs.get(&id).ok_or_else(|| no_buf(id))?;
        let (s, e) = span(b.lines.len(), start, stop)?;
        Ok(b.lines[s..e].iter().map(PLine::text).collect())
    }
}

fn no_buf(id: u32) -> String {
    t!("panel.no_buf", id = id).into_owned()
}

/// nvim 범위 → 줄 위치 (끝은 뺀다)
fn span(len: usize, start: i64, stop: i64) -> Result<(usize, usize), String> {
    let at = |i: i64| if i < 0 { len as i64 + 1 + i } else { i };
    let (s, e) = (at(start), at(stop));
    if s < 0 || e < s || e > len as i64 {
        return Err(t!("panel.bad_range", start = start, stop = stop, len = len).into_owned());
    }
    Ok((s as usize, e as usize))
}

/// `porchr.str.truncate`: 폭에 맞춰 뒤를 자르고 `tail`(기본 "…")을 붙인다 (한글은 두 칸, 글자 모음은 한 덩어리)
pub fn truncate(s: &str, width: usize, tail: &str) -> String {
    use crate::wrap::{cluster_width, str_width};
    use unicode_segmentation::UnicodeSegmentation;
    if str_width(s) <= width {
        return s.to_string();
    }
    let tw = str_width(tail);
    if tw > width {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 0;
    for g in s.graphemes(true) {
        let gw = cluster_width(g);
        if w + gw + tw > width {
            break;
        }
        w += gw;
        out.push_str(g);
    }
    out.push_str(tail);
    out
}

/// `porchr.str.pad`: 폭까지 뒤에 빈칸을 붙인다 (더 넓으면 그대로)
pub fn pad(s: &str, width: usize) -> String {
    let w = crate::wrap::str_width(s);
    format!("{s}{}", " ".repeat(width.saturating_sub(w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<PLine> {
        v.iter().map(|t| PLine { chunks: vec![Chunk::plain(*t)], data: None }).collect()
    }

    #[test]
    fn set_lines_follows_nvim_ranges() {
        let mut p = Panels::default();
        let b = p.buf_create();
        p.set_lines(b, 0, -1, lines(&["a", "b", "c"])).unwrap();
        assert_eq!(p.get_lines(b, 0, -1).unwrap(), ["a", "b", "c"]);
        // 가운데 하나 바꾸기, 끝에 더하기 (-1 = 마지막 줄 뒤), 앞에 끼우기
        p.set_lines(b, 1, 2, lines(&["B", "B2"])).unwrap();
        p.set_lines(b, -1, -1, lines(&["z"])).unwrap();
        p.set_lines(b, 0, 0, lines(&["0"])).unwrap();
        assert_eq!(p.get_lines(b, 0, -1).unwrap(), ["0", "a", "B", "B2", "c", "z"]);
        assert_eq!(p.get_lines(b, -3, -1).unwrap(), ["c", "z"]);
        assert!(p.set_lines(b, 3, 2, vec![]).is_err(), "거꾸로 된 범위");
        assert!(p.set_lines(b, 0, 99, vec![]).is_err(), "끝 너머");
        assert!(p.set_lines(99, 0, -1, vec![]).is_err(), "없는 버퍼");
        p.set_lines(b, 0, -1, vec![]).unwrap();
        assert_eq!(p.buf(b).unwrap().lines.len(), 0);
        assert!(p.buf_delete(b) && p.buf(b).is_none());
    }

    #[test]
    fn truncate_and_pad_count_wide_chars() {
        assert_eq!(truncate("긴 줄은 자른다", 8, "…"), "긴 줄은…");
        assert_eq!(truncate("abc", 3, "…"), "abc");
        assert_eq!(truncate("abcdef", 4, ".."), "ab..");
        assert_eq!(truncate("한글", 3, "…"), "한…");
        assert_eq!(truncate("abc", 0, "…"), "");
        assert_eq!(pad("한a", 5), "한a  ");
        assert_eq!(pad("abcdef", 3), "abcdef");
    }
}
