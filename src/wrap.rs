//! 화면 폭에 맞춰 줄을 나눈다. 한글처럼 넓은 글자는 폭 2로 센다 (ratatui와 같은 unicode-width).

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

pub fn char_width(c: char) -> usize {
    c.width().unwrap_or(0)
}

/// 화면 폭. 글자 모음(NFD 한글, 결합 부호, ZWJ 그림 글자) 하나는 그 모음의 폭이다 (ratatui가 그리는 폭과 같다, 로드맵 T-2b)
pub fn str_width(s: &str) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    s.graphemes(true).map(cluster_width).sum()
}

/// 글자 모음 하나의 폭 (ratatui `Buffer::set_stringn`과 같은 셈)
pub fn cluster_width(g: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(g)
}

/// 공백(단어) 단위로 나누고, 한 단어가 폭보다 길면 글자 단위로 나눈다. 줄바꿈은 그대로 지킨다.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.replace('\t', "    ");
        let mut line = String::new();
        let mut w = 0usize;
        // (line 안에서 마지막 공백의 바이트 위치, 그 공백 앞까지의 폭)
        let mut last_space: Option<(usize, usize)> = None;
        for ch in raw.chars() {
            let cw = char_width(ch);
            let mut wrapped = false;
            while w + cw > width && !line.is_empty() {
                wrapped = true;
                match last_space.take() {
                    Some((idx, before)) if ch != ' ' => {
                        let rest = line[idx + 1..].to_string();
                        line.truncate(idx);
                        out.push(std::mem::replace(&mut line, rest));
                        w -= before + 1;
                    }
                    _ => {
                        out.push(std::mem::take(&mut line));
                        w = 0;
                    }
                }
            }
            // 줄을 넘기며 생긴 줄 머리의 공백은 버린다
            if wrapped && ch == ' ' && line.is_empty() {
                continue;
            }
            if ch == ' ' {
                last_space = Some((line.len(), w));
            }
            line.push(ch);
            w += cw;
        }
        out.push(line);
    }
    out
}

enum Tok {
    Word(String, Style),
    Space(Style),
    Break,
}

fn tokens(segs: &[(String, Style)]) -> Vec<Tok> {
    let mut out = vec![];
    for (text, style) in segs {
        let mut word = String::new();
        for ch in text.chars() {
            match ch {
                ' ' | '\t' | '\n' => {
                    if !word.is_empty() {
                        out.push(Tok::Word(std::mem::take(&mut word), *style));
                    }
                    out.push(if ch == '\n' { Tok::Break } else { Tok::Space(*style) });
                }
                _ => word.push(ch),
            }
        }
        if !word.is_empty() {
            out.push(Tok::Word(word, *style));
        }
    }
    out
}

/// 그린 화면 한 줄과, 본문 버퍼(body.rs, 묶음 D-2)가 쓰는 정보.
/// 본문 버퍼의 글은 줄마다 장식을 빼고(`content`), 감겨 넘어온 줄은 버린 글(`joint`)로 앞 줄에 다시 이은 것이다
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenRow {
    pub line: Line<'static>,
    /// 줄 앞 장식의 폭 (인용·코드 막대, 블록 머리표, 감긴 줄 들여쓰기). 커서가 가지 않고 복사하지 않는다
    pub deco: usize,
    /// 화면 폭 때문에 앞 줄에서 감겨 넘어온 줄이면, 감을 때 버린 글 (공백들. 글자 단위로 나눴으면 ""). None이면 새 줄
    pub joint: Option<String>,
}

impl ScreenRow {
    pub fn new(line: Line<'static>, deco: usize) -> ScreenRow {
        ScreenRow { line, deco, joint: None }
    }

    /// 장식 없는 줄
    pub fn plain(line: Line<'static>) -> ScreenRow {
        ScreenRow::new(line, 0)
    }

    /// 앞 줄에서 감겨 넘어온 줄
    pub fn cont(line: Line<'static>, deco: usize, joint: impl Into<String>) -> ScreenRow {
        ScreenRow { line, deco, joint: Some(joint.into()) }
    }

    /// 장식을 뺀 글
    pub fn content(&self) -> String {
        let mut out = String::new();
        let mut w = 0;
        for sp in &self.line.spans {
            for c in sp.content.chars() {
                if w >= self.deco {
                    out.push(c);
                }
                w += char_width(c);
            }
        }
        out
    }
}

/// `wrap`과 같고, 줄마다 감겨 넘어온 줄이면 버린 글을 같이 낸다 (`ScreenRow::joint`). 탭은 공백 넷이 된다
pub fn wrap_joints(text: &str, width: usize) -> Vec<(String, Option<String>)> {
    let mut out = vec![];
    for raw in text.split('\n') {
        let raw = raw.replace('\t', "    ");
        let pieces = wrap(&raw, width);
        let last = pieces.len() - 1;
        let mut at = 0;
        for (k, piece) in pieces.into_iter().enumerate() {
            // 조각은 raw 안에 차례로 있고, 사이에 빠진 것은 공백뿐이다. 마지막 조각은 raw 끝에 붙어 있다
            let pos = if k == last { raw.len() - piece.len() } else { at + raw[at..].find(piece.as_str()).unwrap_or(0) };
            let joint = (k > 0).then(|| raw[at..pos.max(at)].to_string());
            at = pos.max(at) + piece.len();
            out.push((piece, joint));
        }
    }
    out
}

/// 스타일이 섞인 글을 폭에 맞춰 나눈다. 첫 줄 앞에는 `first`, 다음 줄 앞에는 `cont`를 붙인다 (목록 표시, 인용 막대).
/// 공백(단어) 단위로 나누고, 한 단어가 폭보다 길면 글자 단위로 나눈다. `\n`은 줄을 바꾼다.
/// 장식 폭은 첫 줄이 `first_deco`(목록 표시는 글로 친다, 사용자 결정 2026-11-04), 다음 줄은 `cont` 폭이다
pub fn wrap_spans(segs: &[(String, Style)], width: usize, first: Vec<Span<'static>>, first_deco: usize, cont: Vec<Span<'static>>) -> Vec<ScreenRow> {
    let span_w = |v: &[Span]| v.iter().map(|s| str_width(&s.content)).sum::<usize>();
    let cont_w = span_w(&cont);
    let mut w = Wrapper {
        width,
        avail: width.saturating_sub(span_w(&first)).max(1),
        prefix: first,
        deco: first_deco,
        cont,
        cont_w,
        rows: vec![],
        cur: vec![],
        cur_w: 0,
        joint: None,
    };
    for tok in tokens(segs) {
        match tok {
            Tok::Break => w.push_line(false),
            Tok::Space(st) => {
                if w.cur_w == 0 {
                    // 줄 머리의 공백은 버린다 (감겨 넘어온 줄이면 이을 때 되살린다)
                    if let Some(j) = w.joint.as_mut() {
                        j.push(' ');
                    }
                    continue;
                }
                if w.cur_w + 1 > w.avail {
                    w.push_line(true);
                    if let Some(j) = w.joint.as_mut() {
                        j.push(' ');
                    }
                } else {
                    w.add(" ", st);
                }
            }
            Tok::Word(word, st) => {
                let ww = str_width(&word);
                if w.cur_w + ww <= w.avail {
                    w.add(&word, st);
                } else if ww <= w.avail {
                    w.push_line(true);
                    w.add(&word, st);
                } else {
                    let mut buf = [0u8; 4];
                    for ch in word.chars() {
                        if w.cur_w + char_width(ch) > w.avail && w.cur_w > 0 {
                            w.push_line(true);
                        }
                        w.add(ch.encode_utf8(&mut buf), st);
                    }
                }
            }
        }
    }
    if w.cur_w > 0 || !w.cur.is_empty() || w.rows.is_empty() {
        w.push_line(false);
    }
    w.rows
}

struct Wrapper {
    width: usize,
    avail: usize,
    prefix: Vec<Span<'static>>,
    deco: usize,
    cont: Vec<Span<'static>>,
    cont_w: usize,
    rows: Vec<ScreenRow>,
    cur: Vec<(String, Style)>,
    cur_w: usize,
    /// 지금 줄이 감겨 넘어온 줄이면 감을 때 버린 글
    joint: Option<String>,
}

impl Wrapper {
    /// 지금 줄을 내보낸다. `soft`면 폭 때문에 감은 것 (다음 줄의 joint에 버린 공백을 적는다)
    fn push_line(&mut self, soft: bool) {
        let mut dropped = 0;
        while let Some((t, _)) = self.cur.last_mut() {
            let trimmed = t.trim_end_matches(' ').len();
            dropped += t.len() - trimmed;
            if trimmed == 0 {
                self.cur.pop();
                continue;
            }
            t.truncate(trimmed);
            break;
        }
        let mut spans = std::mem::replace(&mut self.prefix, self.cont.clone());
        spans.extend(self.cur.drain(..).map(|(t, st)| Span::styled(t, st)));
        let deco = std::mem::replace(&mut self.deco, self.cont_w);
        self.rows.push(ScreenRow { line: Line::from(spans), deco, joint: self.joint.take() });
        self.joint = soft.then(|| " ".repeat(dropped));
        self.avail = self.width.saturating_sub(self.cont_w).max(1);
        self.cur_w = 0;
    }

    fn add(&mut self, text: &str, style: Style) {
        match self.cur.last_mut() {
            Some((t, st)) if *st == style => t.push_str(text),
            _ => self.cur.push((text.to_string(), style)),
        }
        self.cur_w += str_width(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(rows: &[ScreenRow]) -> Vec<String> {
        rows.iter().map(|r| r.line.spans.iter().map(|s| s.content.as_ref()).collect()).collect()
    }

    #[test]
    fn styled_wrap_keeps_styles_prefixes_and_korean_width() {
        let b = Style::new().add_modifier(ratatui::style::Modifier::BOLD);
        let segs = vec![("가나다 ".to_string(), Style::new()), ("굵은 글".to_string(), b), (" 끝".to_string(), Style::new())];
        let lines = wrap_spans(&segs, 12, vec![Span::raw("• ")], 0, vec![Span::raw("  ")]);
        assert_eq!(plain(&lines), vec!["• 가나다", "  굵은 글 끝"]);
        assert!(lines[1].line.spans.iter().any(|s| s.content == "굵은 글" && s.style == b));
        for l in &lines {
            assert!(l.line.width() <= 12);
        }
        let long = vec![("a".repeat(25), Style::new())];
        assert_eq!(plain(&wrap_spans(&long, 10, vec![], 0, vec![])), vec!["a".repeat(10), "a".repeat(10), "a".repeat(5)]);
        let br = vec![("한 줄\n둘째 줄".to_string(), Style::new())];
        assert_eq!(plain(&wrap_spans(&br, 40, vec![], 0, vec![])), vec!["한 줄", "둘째 줄"]);
    }

    /// 감긴 줄은 버린 글(joint)로 다시 이으면 원래 글이 된다 (본문 버퍼, 묶음 D-2)
    #[test]
    fn joints_restore_the_text() {
        let join = |rows: &[(String, Option<String>)]| {
            let mut out = String::new();
            for (i, (l, j)) in rows.iter().enumerate() {
                match j {
                    Some(j) => out.push_str(j),
                    None if i > 0 => out.push('\n'),
                    None => {}
                }
                out.push_str(l);
            }
            out
        };
        for (text, w) in [("hello world foo", 11), ("aaa   bbb", 5), ("abcdefghij", 4), ("가 나다라마바사 아자", 7), ("a\n\nb c d", 3), ("ab ", 2)] {
            let rows = wrap_joints(text, w);
            assert_eq!(rows.iter().map(|(l, _)| l.clone()).collect::<Vec<_>>(), wrap(text, w), "줄은 wrap과 같다");
            assert_eq!(join(&rows), text, "{text:?} 폭 {w}: {rows:?}");
        }
        // 스타일이 섞인 글: 감을 때 버린 공백, 글자 단위로 나눈 곳은 "", 줄바꿈은 None
        let segs = vec![("하나 둘 셋".to_string(), Style::new()), ("넷\n다섯".to_string(), Style::new())];
        let rows = wrap_spans(&segs, 7, vec![Span::raw("• ")], 0, vec![Span::raw("  ")]);
        let got: Vec<(String, usize, Option<String>)> = rows.iter().map(|r| (r.content(), r.deco, r.joint.clone())).collect();
        assert_eq!(
            got,
            vec![("• 하나".into(), 0, None), ("둘 셋".into(), 2, Some(" ".into())), ("넷".into(), 2, Some(String::new())), ("다섯".into(), 2, None)],
            "공백 없이 붙은 조각(셋넷) 사이에서 감으면 버린 글이 없다"
        );
        let long = wrap_spans(&[("a".repeat(12), Style::new())], 5, vec![], 0, vec![]);
        assert_eq!(long.iter().map(|r| r.joint.clone()).collect::<Vec<_>>(), vec![None, Some(String::new()), Some(String::new())]);
    }

    #[test]
    fn words_then_chars() {
        assert_eq!(wrap("hello world foo", 11), vec!["hello world", "foo"]);
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
        assert_eq!(wrap("a\n\nb", 10), vec!["a", "", "b"]);
    }

    #[test]
    fn korean_is_two_columns() {
        assert_eq!(str_width("가나다"), 6);
        assert_eq!(wrap("가나다라마", 4), vec!["가나", "다라", "마"]);
        assert_eq!(wrap("안녕하세요 반갑습니다", 12), vec!["안녕하세요", "반갑습니다"]);
        for l in wrap("가 나다라마바사 아자차카타파하", 7) {
            assert!(str_width(&l) <= 7, "{l}");
        }
    }
}
