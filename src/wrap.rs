//! 화면 폭에 맞춰 줄을 나눈다. 한글처럼 넓은 글자는 폭 2로 센다 (ratatui와 같은 unicode-width).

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

#[cfg(test)]
mod tests {
    use super::*;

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
