//! Markdown → 화면 줄 (p1-plan 단계 2, F3). 파서는 pulldown-cmark(CommonMark + 표·취소선·할 일 목록), 그리기는 여기서 한다.
//!
//! - 스트리밍 중에는 메시지 전체를 다시 그린다 (닫히지 않은 `**`는 닫힐 때까지 글자 그대로, 닫히지 않은 코드 블록은 끝까지 코드).
//!   같은 글·폭이면 view.rs가 캐시를 쓴다
//! - 색은 터미널 테마의 ANSI 색만 쓴다. 제목은 굵게(H1은 밑줄도), 인라인 코드는 노랑, 코드 블록은 왼쪽 막대, 인용은 막대 + 흐리게
//! - 줄바꿈 하나(soft break)도 줄을 바꾼다. 에이전트는 숫자 목록 같은 것을 줄마다 쓰는데, CommonMark대로 이으면 한 줄로 붙는다
//! - 표가 폭보다 넓으면 행마다 "머리: 값"으로 세로로 푼다
//! - 구문 강조는 하지 않는다 (0.1.0 뒤)

use crate::wrap::{char_width, str_width, wrap_spans};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

pub fn render(text: &str, width: usize, base: Style) -> Vec<Line<'static>> {
    let mut r = Renderer::new(width.max(4), base);
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for ev in Parser::new_ext(text, opts) {
        r.event(ev);
    }
    r.finish()
}

fn dim() -> Style {
    Style::new().fg(Color::DarkGray)
}

struct ListState {
    /// 번호 목록이면 다음 번호
    next: Option<u64>,
    /// 지금 항목의 표시 ("• ", "3. ")
    marker: String,
}

struct TableState {
    aligns: Vec<Alignment>,
    head: Vec<String>,
    rows: Vec<Vec<String>>,
    row: Vec<String>,
    cell: String,
    in_head: bool,
}

struct Renderer {
    width: usize,
    base: Style,
    out: Vec<Line<'static>>,
    /// 지금 블록에 흘러 들어온 글
    inline: Vec<(String, Style)>,
    styles: Vec<Style>,
    lists: Vec<ListState>,
    quote: usize,
    /// 다음에 내보내는 줄이 목록 항목의 첫 줄인가 (표시를 붙인다)
    item_first: bool,
    need_blank: bool,
    /// 코드 블록 (언어, 글)
    code: Option<(String, String)>,
    table: Option<TableState>,
    /// 링크 (글이 시작한 inline 위치, 주소)
    links: Vec<(usize, String)>,
}

impl Renderer {
    fn new(width: usize, base: Style) -> Self {
        Self {
            width,
            base,
            out: vec![],
            inline: vec![],
            styles: vec![],
            lists: vec![],
            quote: 0,
            item_first: false,
            need_blank: false,
            code: None,
            table: None,
            links: vec![],
        }
    }

    fn style(&self) -> Style {
        self.styles.last().copied().unwrap_or(self.base)
    }

    fn push_style(&mut self, f: impl FnOnce(Style) -> Style) {
        let s = f(self.style());
        self.styles.push(s);
    }

    fn text(&mut self, t: &str, style: Style) {
        if let Some(tb) = self.table.as_mut() {
            tb.cell.push_str(&t.replace('\n', " "));
            return;
        }
        self.inline.push((t.to_string(), style));
    }

    /// 블록 앞의 빈 줄
    fn begin_block(&mut self) {
        if self.need_blank && !self.out.is_empty() {
            let (_, cont) = self.prefixes(false);
            self.out.push(Line::from(cont));
        }
        self.need_blank = false;
    }

    /// 줄 앞에 붙는 것: 인용 막대, 목록 들여쓰기·표시. (첫 줄, 다음 줄)
    fn prefixes(&mut self, take_marker: bool) -> (Vec<Span<'static>>, Vec<Span<'static>>) {
        let mut first: Vec<Span<'static>> = vec![];
        let mut cont: Vec<Span<'static>> = vec![];
        for _ in 0..self.quote {
            first.push(Span::styled("▎ ", dim()));
            cont.push(Span::styled("▎ ", dim()));
        }
        let n = self.lists.len();
        for (i, l) in self.lists.iter().enumerate() {
            let pad = " ".repeat(str_width(&l.marker));
            if i + 1 == n && take_marker && self.item_first {
                first.push(Span::styled(l.marker.clone(), self.base.fg(Color::DarkGray)));
            } else {
                first.push(Span::raw(pad.clone()));
            }
            cont.push(Span::raw(pad));
        }
        if take_marker {
            self.item_first = false;
        }
        (first, cont)
    }

    fn flush(&mut self) {
        if self.inline.iter().all(|(t, _)| t.trim().is_empty()) {
            self.inline.clear();
            return;
        }
        self.begin_block();
        let segs = std::mem::take(&mut self.inline);
        let (first, cont) = self.prefixes(true);
        self.out.extend(wrap_spans(&segs, self.width, first, cont));
    }

    fn event(&mut self, ev: Event) {
        if let Some((_, body)) = self.code.as_mut() {
            match ev {
                Event::Text(t) => {
                    body.push_str(&t);
                    return;
                }
                Event::End(TagEnd::CodeBlock) => {}
                _ => return,
            }
        }
        match ev {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(t) => self.text(&t, self.style()),
            Event::Code(t) => self.text(&t, self.style().fg(Color::Yellow)),
            Event::InlineMath(t) | Event::DisplayMath(t) => self.text(&t, self.style().fg(Color::Yellow)),
            Event::Html(t) | Event::InlineHtml(t) => self.text(&t, dim()),
            Event::SoftBreak | Event::HardBreak => self.text("\n", self.style()),
            Event::Rule => {
                self.flush();
                self.begin_block();
                let (_, cont) = self.prefixes(false);
                let used: usize = cont.iter().map(|s| str_width(&s.content)).sum();
                let mut spans = cont;
                spans.push(Span::styled("─".repeat(self.width.saturating_sub(used).max(1)), dim()));
                self.out.push(Line::from(spans));
                self.need_blank = true;
            }
            Event::TaskListMarker(done) => self.text(if done { "[x] " } else { "[ ] " }, self.style()),
            Event::FootnoteReference(t) => self.text(&format!("[^{t}]"), dim()),
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph => {}
            Tag::Heading { level, .. } => {
                self.flush();
                self.push_style(|s| match level {
                    HeadingLevel::H1 => s.add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                    HeadingLevel::H2 => s.add_modifier(Modifier::BOLD),
                    _ => s.add_modifier(Modifier::BOLD | Modifier::ITALIC),
                });
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.begin_block();
                self.quote += 1;
                self.push_style(|s| s.fg(Color::DarkGray));
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
            }
            Tag::HtmlBlock => self.flush(),
            Tag::List(start) => {
                self.flush();
                if self.lists.is_empty() {
                    self.begin_block();
                }
                self.lists.push(ListState { next: start, marker: String::new() });
            }
            Tag::Item => {
                self.flush();
                let depth = self.lists.len();
                if let Some(l) = self.lists.last_mut() {
                    l.marker = match l.next {
                        Some(n) => {
                            l.next = Some(n + 1);
                            format!("{n}. ")
                        }
                        None => match depth {
                            1 => "• ".into(),
                            2 => "◦ ".into(),
                            _ => "▪ ".into(),
                        },
                    };
                }
                self.item_first = true;
            }
            Tag::Table(aligns) => {
                self.flush();
                self.table = Some(TableState { aligns, head: vec![], rows: vec![], row: vec![], cell: String::new(), in_head: false });
            }
            Tag::TableHead => {
                if let Some(t) = self.table.as_mut() {
                    t.in_head = true;
                    t.row.clear();
                }
            }
            Tag::TableRow => {
                if let Some(t) = self.table.as_mut() {
                    t.row.clear();
                }
            }
            Tag::TableCell => {
                if let Some(t) = self.table.as_mut() {
                    t.cell.clear();
                }
            }
            Tag::Emphasis => self.push_style(|s| s.add_modifier(Modifier::ITALIC)),
            Tag::Strong => self.push_style(|s| s.add_modifier(Modifier::BOLD)),
            Tag::Strikethrough => self.push_style(|s| s.add_modifier(Modifier::CROSSED_OUT)),
            Tag::Link { dest_url, .. } => {
                self.links.push((self.inline.len(), dest_url.to_string()));
                self.push_style(|s| s.add_modifier(Modifier::UNDERLINED));
            }
            Tag::Image { .. } => self.text("[이미지: ", dim()),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => {
                self.flush();
                self.need_blank = true;
            }
            TagEnd::Heading(_) => {
                self.flush();
                self.styles.pop();
                self.need_blank = true;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote = self.quote.saturating_sub(1);
                self.styles.pop();
                self.need_blank = true;
            }
            TagEnd::CodeBlock => {
                if let Some((lang, body)) = self.code.take() {
                    self.code_block(&lang, &body);
                }
                self.need_blank = true;
            }
            TagEnd::HtmlBlock => {
                self.flush();
                self.need_blank = true;
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
                if self.lists.is_empty() {
                    self.need_blank = true;
                }
            }
            TagEnd::Item => self.flush(),
            TagEnd::Table => {
                if let Some(t) = self.table.take() {
                    self.table_block(t);
                }
                self.need_blank = true;
            }
            TagEnd::TableHead => {
                if let Some(t) = self.table.as_mut() {
                    t.head = std::mem::take(&mut t.row);
                    t.in_head = false;
                }
            }
            TagEnd::TableRow => {
                if let Some(t) = self.table.as_mut() {
                    if !t.in_head {
                        let row = std::mem::take(&mut t.row);
                        t.rows.push(row);
                    }
                }
            }
            TagEnd::TableCell => {
                if let Some(t) = self.table.as_mut() {
                    let cell = std::mem::take(&mut t.cell).trim().to_string();
                    t.row.push(cell);
                }
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                self.styles.pop();
            }
            TagEnd::Link => {
                self.styles.pop();
                if let Some((start, url)) = self.links.pop() {
                    let shown: String = self.inline.get(start..).unwrap_or_default().iter().map(|(t, _)| t.as_str()).collect();
                    if !url.is_empty() && !url.starts_with('#') && shown.trim() != url && self.table.is_none() {
                        self.text(&format!(" ({url})"), dim());
                    }
                }
            }
            TagEnd::Image => self.text("]", dim()),
            _ => {}
        }
    }

    /// 코드 블록: 언어 이름 한 줄, 코드는 왼쪽 막대. 넘치는 줄은 글자 단위로 나눈다
    fn code_block(&mut self, lang: &str, body: &str) {
        self.begin_block();
        let (_, cont) = self.prefixes(false);
        let used: usize = cont.iter().map(|s| str_width(&s.content)).sum();
        let avail = self.width.saturating_sub(used + 2).max(1);
        if !lang.is_empty() {
            let mut spans = cont.clone();
            spans.push(Span::styled(format!("╭ {lang}"), dim()));
            self.out.push(Line::from(spans));
        }
        let body = body.strip_suffix('\n').unwrap_or(body);
        for raw in body.split('\n') {
            let raw = raw.replace('\t', "    ");
            let mut piece = String::new();
            let mut w = 0;
            let mut pieces = vec![];
            for ch in raw.chars() {
                let cw = char_width(ch);
                if w + cw > avail && w > 0 {
                    pieces.push(std::mem::take(&mut piece));
                    w = 0;
                }
                piece.push(ch);
                w += cw;
            }
            pieces.push(piece);
            for p in pieces {
                let mut spans = cont.clone();
                spans.push(Span::styled("│ ", dim()));
                spans.push(Span::styled(p, self.base));
                self.out.push(Line::from(spans));
            }
        }
    }

    fn table_block(&mut self, t: TableState) {
        self.begin_block();
        let (_, cont) = self.prefixes(false);
        let used: usize = cont.iter().map(|s| str_width(&s.content)).sum();
        let avail = self.width.saturating_sub(used);
        let ncol = t.rows.iter().map(Vec::len).chain(std::iter::once(t.head.len())).max().unwrap_or(0);
        if ncol == 0 {
            return;
        }
        let cell = |row: &Vec<String>, c: usize| row.get(c).cloned().unwrap_or_default();
        let widths: Vec<usize> = (0..ncol)
            .map(|c| t.rows.iter().chain(std::iter::once(&t.head)).map(|r| str_width(&cell(r, c))).max().unwrap_or(0).max(1))
            .collect();
        let total = widths.iter().sum::<usize>() + 3 * (ncol - 1);
        let bold = self.base.add_modifier(Modifier::BOLD);
        if total <= avail {
            let pad = |s: &str, w: usize, a: Alignment| {
                let gap = w.saturating_sub(str_width(s));
                match a {
                    Alignment::Right => format!("{}{s}", " ".repeat(gap)),
                    Alignment::Center => format!("{}{s}{}", " ".repeat(gap / 2), " ".repeat(gap - gap / 2)),
                    _ => format!("{s}{}", " ".repeat(gap)),
                }
            };
            let row_line = |row: &Vec<String>, style: Style| {
                let mut spans = cont.clone();
                for (c, w) in widths.iter().enumerate() {
                    if c > 0 {
                        spans.push(Span::styled(" │ ", dim()));
                    }
                    let a = t.aligns.get(c).copied().unwrap_or(Alignment::None);
                    spans.push(Span::styled(pad(&cell(row, c), *w, a), style));
                }
                Line::from(spans)
            };
            self.out.push(row_line(&t.head, bold));
            let mut sep = cont.clone();
            sep.push(Span::styled(widths.iter().map(|w| "─".repeat(*w)).collect::<Vec<_>>().join("─┼─"), dim()));
            self.out.push(Line::from(sep));
            for r in &t.rows {
                self.out.push(row_line(r, self.base));
            }
            return;
        }
        // 넓으면 행마다 "머리: 값"
        for (i, r) in t.rows.iter().enumerate() {
            if i > 0 {
                self.out.push(Line::from(cont.clone()));
            }
            for c in 0..ncol {
                let head = cell(&t.head, c);
                let segs = vec![(format!("{head}: "), bold), (cell(r, c), self.base)];
                self.out.extend(wrap_spans(&segs, self.width, cont.clone(), cont.clone()));
            }
        }
    }

    fn finish(mut self) -> Vec<Line<'static>> {
        if let Some((lang, body)) = self.code.take() {
            self.code_block(&lang, &body);
        }
        if let Some(t) = self.table.take() {
            self.table_block(t);
        }
        self.flush();
        if self.out.is_empty() {
            self.out.push(Line::raw(""));
        }
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect::<String>().trim_end().to_string()).collect()
    }

    fn md(text: &str, width: usize) -> Vec<Line<'static>> {
        render(text, width, Style::new())
    }

    fn style_of(lines: &[Line], text: &str) -> Option<Style> {
        lines.iter().flat_map(|l| l.spans.iter()).find(|s| s.content.contains(text)).map(|s| s.style)
    }

    #[test]
    fn inline_styles_and_paragraphs() {
        let l = md("**굵게** 그리고 *기울임*, `코드`, ~~지움~~\n\n둘째 문단", 60);
        assert_eq!(plain(&l), vec!["굵게 그리고 기울임, 코드, 지움", "", "둘째 문단"]);
        assert!(style_of(&l, "굵게").unwrap().add_modifier.contains(Modifier::BOLD));
        assert!(style_of(&l, "기울임").unwrap().add_modifier.contains(Modifier::ITALIC));
        assert_eq!(style_of(&l, "코드").unwrap().fg, Some(Color::Yellow));
        assert!(style_of(&l, "지움").unwrap().add_modifier.contains(Modifier::CROSSED_OUT));
        assert!(!plain(&l).concat().contains("**"), "표시 글자는 보이지 않는다");
    }

    #[test]
    fn soft_breaks_keep_lines() {
        assert_eq!(plain(&md("1\n2\n3", 20)), vec!["1", "2", "3"]);
    }

    #[test]
    fn headings_lists_and_quotes() {
        let l = md("# 제목\n\n## 둘째\n\n- 하나\n- 둘\n  - 안쪽\n\n1. 첫째\n2. 둘째 항목은 길어서 다음 줄로 넘어간다\n\n> 인용", 24);
        let p = plain(&l);
        assert_eq!(p[0], "제목");
        assert!(style_of(&l, "제목").unwrap().add_modifier.contains(Modifier::UNDERLINED));
        assert!(p.contains(&"• 하나".to_string()) && p.contains(&"  ◦ 안쪽".to_string()), "{p:?}");
        let i = p.iter().position(|x| x.starts_with("2. ")).unwrap();
        assert!(p[i + 1].starts_with("   "), "번호 목록의 다음 줄은 들여 쓴다: {p:?}");
        assert!(p.contains(&"▎ 인용".to_string()), "{p:?}");
        for line in &l {
            assert!(line.width() <= 24, "{line:?}");
        }
    }

    #[test]
    fn code_blocks_keep_text_and_wrap_by_chars() {
        let l = md("앞\n\n```rust\nfn main() {\n    println!(\"**안 굵게**\");\n}\n```\n뒤", 20);
        let p = plain(&l);
        assert!(p.contains(&"╭ rust".to_string()), "{p:?}");
        assert!(p.contains(&"│ fn main() {".to_string()), "{p:?}");
        assert!(p.iter().any(|x| x.contains("**안")), "코드 안의 Markdown은 그대로: {p:?}");
        assert!(p.iter().filter(|x| x.starts_with("│ ")).count() >= 4, "넘치는 줄은 나눈다: {p:?}");
        assert_eq!(p.last().map(String::as_str), Some("뒤"));
        // 스트리밍 중 닫히지 않은 코드 블록
        let p = plain(&md("```\nlet a = 1;", 20));
        assert_eq!(p, vec!["│ let a = 1;"]);
    }

    #[test]
    fn tables_fit_or_unfold() {
        let t = "| 이름 | 값 |\n|---|--:|\n| 가 | 1 |\n| 나나 | 22 |";
        let p = plain(&md(t, 40));
        assert_eq!(p, vec!["이름 │ 값", "─────┼───", "가   │  1", "나나 │ 22"]);
        let p = plain(&md(t, 8));
        assert_eq!(p[0], "이름: 가");
        assert!(p.contains(&"값: 22".to_string()), "{p:?}");
    }

    #[test]
    fn links_tasks_and_rules() {
        let p = plain(&md("[문서](https://a.b) 와 <https://c.d>\n\n- [x] 끝\n- [ ] 아직\n\n---", 60));
        assert_eq!(p[0], "문서 (https://a.b) 와 https://c.d");
        assert!(p.contains(&"• [x] 끝".to_string()) && p.contains(&"• [ ] 아직".to_string()), "{p:?}");
        assert!(p.last().unwrap().starts_with("───"));
    }

    #[test]
    fn unclosed_emphasis_while_streaming() {
        assert_eq!(plain(&md("**아직 안 닫힘", 40)), vec!["**아직 안 닫힘"]);
        assert_eq!(plain(&md("**닫힘**", 40)), vec!["닫힘"]);
    }
}
