//! 화면 폭에 맞춰 줄을 나눈다. 한글처럼 넓은 글자는 폭 2로 센다 (ratatui와 같은 unicode-width).

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::sync::Arc;
use unicode_width::UnicodeWidthChar;

pub fn char_width(c: char) -> usize {
    c.width().unwrap_or(0)
}

/// 화면 폭. 글자 모음(NFD 한글, 결합 부호, ZWJ 그림 글자) 하나는 그 모음의 폭이다 (ratatui가 그리는 폭과 같다)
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

/// 스타일이 붙은 글 조각 (`wrap_spans`가 받는다). `link`는 이 조각이 든 링크의 번호 (markdown.rs),
/// `glue`면 앞 조각에 붙은 조각이다: 둘 사이에 공백이 없으면 한 낱말로 친다 (링크 때문에 나눈 곳에서 줄을 감지 않게.
/// 스타일이 바뀌는 곳은 예전처럼 감을 수 있다)
#[derive(Debug, Clone, PartialEq)]
pub struct Seg {
    pub text: String,
    pub style: Style,
    pub link: Option<u32>,
    pub glue: bool,
}

impl Seg {
    pub fn new(text: impl Into<String>, style: Style) -> Seg {
        Seg { text: text.into(), style, link: None, glue: false }
    }

    pub fn linked(text: impl Into<String>, style: Style, link: Option<u32>) -> Seg {
        Seg { text: text.into(), style, link, glue: false }
    }
}

/// 화면 줄 안의 링크 하나: 줄 앞 장식부터 센 화면 열 `[start, end)`, 그 글(메시지) 안의 링크 번호, 주소.
/// 대화 창이 이 칸에 OSC 8 하이퍼링크를 싣는다 (hyperlink.rs). 두 줄로 나뉜 링크는 줄마다 하나씩이고 번호가 같다
#[derive(Debug, Clone, PartialEq)]
pub struct RowLink {
    pub start: usize,
    pub end: usize,
    pub n: u32,
    pub url: Arc<str>,
}

/// 낱말 조각 (글, 스타일, 링크 번호)
type Piece = (String, Style, Option<u32>);

enum Tok {
    Word(Vec<Piece>),
    Space(Style, Option<u32>),
    Break,
}

fn tokens(segs: &[Seg]) -> Vec<Tok> {
    let mut out = vec![];
    let mut word: Vec<Piece> = vec![];
    let flush = |word: &mut Vec<Piece>, out: &mut Vec<Tok>| {
        if !word.is_empty() {
            out.push(Tok::Word(std::mem::take(word)));
        }
    };
    for seg in segs {
        if !seg.glue {
            flush(&mut word, &mut out);
        }
        for ch in seg.text.chars() {
            match ch {
                ' ' | '\t' | '\n' => {
                    flush(&mut word, &mut out);
                    out.push(if ch == '\n' { Tok::Break } else { Tok::Space(seg.style, seg.link) });
                }
                _ => match word.last_mut() {
                    Some((t, st, l)) if *st == seg.style && *l == seg.link => t.push(ch),
                    _ => word.push((ch.to_string(), seg.style, seg.link)),
                },
            }
        }
    }
    flush(&mut word, &mut out);
    // 공백은 앞뒤 낱말이 같은 링크일 때만 그 링크에 든다 (링크 글 "문서 보기"의 가운데. 링크 끝의 공백은 들지 않는다)
    let edge = |t: &Tok, first: bool| match t {
        Tok::Word(p) => if first { p.first() } else { p.last() }.map(|(_, _, l)| *l),
        _ => None,
    };
    for i in 0..out.len() {
        let Tok::Space(_, Some(n)) = out[i] else { continue };
        let before = out[..i].iter().rev().find(|t| !matches!(t, Tok::Space(..))).and_then(|t| edge(t, false));
        let after = out[i + 1..].iter().find(|t| !matches!(t, Tok::Space(..))).and_then(|t| edge(t, true));
        if before != Some(Some(n)) || after != Some(Some(n)) {
            if let Tok::Space(_, l) = &mut out[i] {
                *l = None;
            }
        }
    }
    out
}

/// 그린 화면 한 줄과, 본문 버퍼(body.rs)가 쓰는 정보.
/// 본문 버퍼의 글은 줄마다 장식을 빼고(`content`), 감겨 넘어온 줄은 버린 글(`joint`)로 앞 줄에 다시 이은 것이다
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenRow {
    pub line: Line<'static>,
    /// 줄 앞 장식의 폭 (인용·코드 막대, 블록 머리표, 감긴 줄 들여쓰기). 커서가 가지 않고 복사하지 않는다
    pub deco: usize,
    /// 화면 폭 때문에 앞 줄에서 감겨 넘어온 줄이면, 감을 때 버린 글 (공백들. 글자 단위로 나눴으면 ""). None이면 새 줄
    pub joint: Option<String>,
    /// 이 줄의 링크 칸 (Markdown 링크와 맨 주소). 다른 줄은 비어 있다
    pub links: Vec<RowLink>,
    /// 질문 밑 그림 줄이면 그 질문의 몇째 그림인가 (0부터, porchr#35: 누르거나 그 줄에서 Enter면 화면 플러그인의 `image.view`)
    pub image: Option<usize>,
    /// 칸을 맞춘 표의 행·구분 줄: 그림 상자 옆에서 다시 감지 않는다 (감으면 표 모양이 깨진다, boxflow.rs)
    pub table: bool,
}

impl ScreenRow {
    pub fn new(line: Line<'static>, deco: usize) -> ScreenRow {
        ScreenRow { line, deco, joint: None, links: vec![], image: None, table: false }
    }

    /// 장식 없는 줄
    pub fn plain(line: Line<'static>) -> ScreenRow {
        ScreenRow::new(line, 0)
    }

    /// 앞 줄에서 감겨 넘어온 줄
    pub fn cont(line: Line<'static>, deco: usize, joint: impl Into<String>) -> ScreenRow {
        ScreenRow { line, deco, joint: Some(joint.into()), links: vec![], image: None, table: false }
    }

    /// 줄 앞에 `n`칸 장식을 더한 줄 (들여쓰기). 링크 칸도 같이 민다
    pub fn indent(self, n: usize) -> ScreenRow {
        let mut spans = vec![Span::raw(" ".repeat(n))];
        spans.extend(self.line.spans);
        let links = self.links.into_iter().map(|l| RowLink { start: l.start + n, end: l.end + n, ..l }).collect();
        ScreenRow { line: Line::from(spans), deco: self.deco + n, joint: self.joint, links, image: self.image, table: self.table }
    }

    /// 줄에서 빈칸이 아닌 글자가 차지한 화면 열 `[from, to)` (장식 포함, 줄 맨 앞부터. 빈칸뿐이면 빈 범위)
    pub fn text_cols(&self) -> (usize, usize) {
        let (mut w, mut from, mut to) = (0, None, 0);
        for c in self.line.spans.iter().flat_map(|sp| sp.content.chars()) {
            let cw = char_width(c);
            if !c.is_whitespace() {
                from.get_or_insert(w);
                to = w + cw;
            }
            w += cw;
        }
        (from.unwrap_or(0), to)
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
/// 장식 폭은 첫 줄이 `first_deco`(목록 표시는 글로 친다), 다음 줄은 `cont` 폭이다
/// `urls`는 조각의 링크 번호가 가리키는 주소다 (줄마다 링크 칸 `ScreenRow::links`를 남긴다)
pub fn wrap_spans(segs: &[Seg], urls: &[Arc<str>], width: usize, first: Vec<Span<'static>>, first_deco: usize, cont: Vec<Span<'static>>) -> Vec<ScreenRow> {
    let span_w = |v: &[Span]| v.iter().map(|s| str_width(&s.content)).sum::<usize>();
    let cont_w = span_w(&cont);
    let first_w = span_w(&first);
    let mut w = Wrapper {
        width,
        avail: width.saturating_sub(first_w).max(1),
        prefix: first,
        prefix_w: first_w,
        deco: first_deco,
        cont,
        cont_w,
        rows: vec![],
        cur: vec![],
        cur_w: 0,
        cur_links: vec![],
        urls,
        joint: None,
    };
    for tok in tokens(segs) {
        match tok {
            Tok::Break => w.push_line(false),
            Tok::Space(st, link) => {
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
                    w.add(" ", st, link);
                }
            }
            Tok::Word(pieces) => {
                let ww: usize = pieces.iter().map(|(t, _, _)| str_width(t)).sum();
                if w.cur_w + ww <= w.avail {
                    for (t, st, l) in &pieces {
                        w.add(t, *st, *l);
                    }
                } else if ww <= w.avail {
                    w.push_line(true);
                    for (t, st, l) in &pieces {
                        w.add(t, *st, *l);
                    }
                } else {
                    let mut buf = [0u8; 4];
                    for (t, st, l) in &pieces {
                        for ch in t.chars() {
                            if w.cur_w + char_width(ch) > w.avail && w.cur_w > 0 {
                                w.push_line(true);
                            }
                            w.add(ch.encode_utf8(&mut buf), *st, *l);
                        }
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

struct Wrapper<'u> {
    width: usize,
    avail: usize,
    prefix: Vec<Span<'static>>,
    /// 지금 줄 앞 장식(`prefix`)의 폭
    prefix_w: usize,
    deco: usize,
    cont: Vec<Span<'static>>,
    cont_w: usize,
    rows: Vec<ScreenRow>,
    cur: Vec<(String, Style)>,
    cur_w: usize,
    /// 지금 줄의 링크 칸 (글 안의 열 `[start, end)`, 번호)
    cur_links: Vec<(usize, usize, u32)>,
    urls: &'u [Arc<str>],
    /// 지금 줄이 감겨 넘어온 줄이면 감을 때 버린 글
    joint: Option<String>,
}

impl Wrapper<'_> {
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
        // 버린 끝 공백에 걸친 링크 칸은 줄인다 (공백은 한 칸)
        let used = self.cur_w.saturating_sub(dropped);
        let pw = self.prefix_w;
        let links = self
            .cur_links
            .drain(..)
            .filter_map(|(a, b, n)| {
                let url = self.urls.get(n as usize).filter(|u| !u.is_empty())?.clone();
                (a < used).then(|| RowLink { start: pw + a, end: pw + b.min(used), n, url })
            })
            .collect();
        let mut spans = std::mem::replace(&mut self.prefix, self.cont.clone());
        spans.extend(self.cur.drain(..).map(|(t, st)| Span::styled(t, st)));
        let deco = std::mem::replace(&mut self.deco, self.cont_w);
        self.rows.push(ScreenRow { line: Line::from(spans), deco, joint: self.joint.take(), links, image: None, table: false });
        self.joint = soft.then(|| " ".repeat(dropped));
        self.avail = self.width.saturating_sub(self.cont_w).max(1);
        self.prefix_w = self.cont_w;
        self.cur_w = 0;
    }

    fn add(&mut self, text: &str, style: Style, link: Option<u32>) {
        match self.cur.last_mut() {
            Some((t, st)) if *st == style => t.push_str(text),
            _ => self.cur.push((text.to_string(), style)),
        }
        let w = str_width(text);
        if let Some(n) = link {
            match self.cur_links.last_mut() {
                Some((_, end, m)) if *m == n && *end == self.cur_w => *end += w,
                _ => self.cur_links.push((self.cur_w, self.cur_w + w, n)),
            }
        }
        self.cur_w += w;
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
        let segs = vec![Seg::new("가나다 ", Style::new()), Seg::new("굵은 글", b), Seg::new(" 끝", Style::new())];
        let lines = wrap_spans(&segs, &[], 12, vec![Span::raw("• ")], 0, vec![Span::raw("  ")]);
        assert_eq!(plain(&lines), vec!["• 가나다", "  굵은 글 끝"]);
        assert!(lines[1].line.spans.iter().any(|s| s.content == "굵은 글" && s.style == b));
        for l in &lines {
            assert!(l.line.width() <= 12);
        }
        let long = vec![Seg::new("a".repeat(25), Style::new())];
        assert_eq!(plain(&wrap_spans(&long, &[], 10, vec![], 0, vec![])), vec!["a".repeat(10), "a".repeat(10), "a".repeat(5)]);
        let br = vec![Seg::new("한 줄\n둘째 줄", Style::new())];
        assert_eq!(plain(&wrap_spans(&br, &[], 40, vec![], 0, vec![])), vec!["한 줄", "둘째 줄"]);
    }

    /// 감긴 줄은 버린 글(joint)로 다시 이으면 원래 글이 된다 (본문 버퍼)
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
        let segs = vec![Seg::new("하나 둘 셋", Style::new()), Seg::new("넷\n다섯", Style::new())];
        let rows = wrap_spans(&segs, &[], 7, vec![Span::raw("• ")], 0, vec![Span::raw("  ")]);
        let got: Vec<(String, usize, Option<String>)> = rows.iter().map(|r| (r.content(), r.deco, r.joint.clone())).collect();
        assert_eq!(
            got,
            vec![("• 하나".into(), 0, None), ("둘 셋".into(), 2, Some(" ".into())), ("넷".into(), 2, Some(String::new())), ("다섯".into(), 2, None)],
            "공백 없이 붙은 조각(셋넷) 사이에서 감으면 버린 글이 없다"
        );
        let long = wrap_spans(&[Seg::new("a".repeat(12), Style::new())], &[], 5, vec![], 0, vec![]);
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
