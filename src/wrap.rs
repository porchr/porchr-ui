//! 화면 폭에 맞춰 줄을 나눈다. 한글처럼 넓은 글자는 폭 2로 센다 (ratatui와 같은 unicode-width).

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

pub fn char_width(c: char) -> usize {
    c.width().unwrap_or(0)
}

pub fn str_width(s: &str) -> usize {
    s.chars().map(char_width).sum()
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

/// 스타일이 섞인 글을 폭에 맞춰 나눈다. 첫 줄 앞에는 `first`, 다음 줄 앞에는 `cont`를 붙인다 (목록 표시, 인용 막대).
/// 공백(단어) 단위로 나누고, 한 단어가 폭보다 길면 글자 단위로 나눈다. `\n`은 줄을 바꾼다
pub fn wrap_spans(segs: &[(String, Style)], width: usize, first: Vec<Span<'static>>, cont: Vec<Span<'static>>) -> Vec<Line<'static>> {
    let span_w = |v: &[Span]| v.iter().map(|s| str_width(&s.content)).sum::<usize>();
    let cont_w = span_w(&cont);
    let mut lines: Vec<Line<'static>> = vec![];
    let mut prefix = first;
    let mut avail = width.saturating_sub(span_w(&prefix)).max(1);
    let mut cur: Vec<(String, Style)> = vec![];
    let mut cur_w = 0usize;
    let push_line = |lines: &mut Vec<Line<'static>>, prefix: &mut Vec<Span<'static>>, avail: &mut usize, cur: &mut Vec<(String, Style)>, cur_w: &mut usize| {
        while let Some((t, _)) = cur.last_mut() {
            let trimmed = t.trim_end_matches(' ').len();
            if trimmed == 0 {
                cur.pop();
                continue;
            }
            t.truncate(trimmed);
            break;
        }
        let mut spans = std::mem::replace(prefix, cont.clone());
        spans.extend(cur.drain(..).map(|(t, st)| Span::styled(t, st)));
        lines.push(Line::from(spans));
        *avail = width.saturating_sub(cont_w).max(1);
        *cur_w = 0;
    };
    let add = |cur: &mut Vec<(String, Style)>, cur_w: &mut usize, text: &str, style: Style| {
        match cur.last_mut() {
            Some((t, st)) if *st == style => t.push_str(text),
            _ => cur.push((text.to_string(), style)),
        }
        *cur_w += str_width(text);
    };
    for tok in tokens(segs) {
        match tok {
            Tok::Break => push_line(&mut lines, &mut prefix, &mut avail, &mut cur, &mut cur_w),
            Tok::Space(st) => {
                if cur_w == 0 {
                    continue;
                }
                if cur_w + 1 > avail {
                    push_line(&mut lines, &mut prefix, &mut avail, &mut cur, &mut cur_w);
                } else {
                    add(&mut cur, &mut cur_w, " ", st);
                }
            }
            Tok::Word(w, st) => {
                let ww = str_width(&w);
                if cur_w + ww <= avail {
                    add(&mut cur, &mut cur_w, &w, st);
                } else if ww <= avail {
                    push_line(&mut lines, &mut prefix, &mut avail, &mut cur, &mut cur_w);
                    add(&mut cur, &mut cur_w, &w, st);
                } else {
                    let mut buf = [0u8; 4];
                    for ch in w.chars() {
                        if cur_w + char_width(ch) > avail && cur_w > 0 {
                            push_line(&mut lines, &mut prefix, &mut avail, &mut cur, &mut cur_w);
                        }
                        add(&mut cur, &mut cur_w, ch.encode_utf8(&mut buf), st);
                    }
                }
            }
        }
    }
    if cur_w > 0 || !cur.is_empty() || lines.is_empty() {
        push_line(&mut lines, &mut prefix, &mut avail, &mut cur, &mut cur_w);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect()).collect()
    }

    #[test]
    fn styled_wrap_keeps_styles_prefixes_and_korean_width() {
        let b = Style::new().add_modifier(ratatui::style::Modifier::BOLD);
        let segs = vec![("가나다 ".to_string(), Style::new()), ("굵은 글".to_string(), b), (" 끝".to_string(), Style::new())];
        let lines = wrap_spans(&segs, 12, vec![Span::raw("• ")], vec![Span::raw("  ")]);
        assert_eq!(plain(&lines), vec!["• 가나다", "  굵은 글 끝"]);
        assert!(lines[1].spans.iter().any(|s| s.content == "굵은 글" && s.style == b));
        for l in &lines {
            assert!(l.width() <= 12);
        }
        let long = vec![("a".repeat(25), Style::new())];
        assert_eq!(plain(&wrap_spans(&long, 10, vec![], vec![])), vec!["a".repeat(10), "a".repeat(10), "a".repeat(5)]);
        let br = vec![("한 줄\n둘째 줄".to_string(), Style::new())];
        assert_eq!(plain(&wrap_spans(&br, 40, vec![], vec![])), vec!["한 줄", "둘째 줄"]);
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
