//! 입력창: 여러 줄, 커서, 한글(넓은 글자).
//! 한글 조합 중인 글자는 터미널(입력기)이 커서 자리에 그린다. 그래서 커서 위치를 화면 칸 단위로 정확히 낸다.

use crate::wrap::char_width;

#[derive(Debug, Default, Clone)]
pub struct TextInput {
    text: String,
    /// 바이트 위치 (항상 글자 경계)
    cursor: usize,
}

impl TextInput {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    pub fn insert_char(&mut self, c: char) {
        self.text.insert(self.cursor, c);
        self.cursor += c.len_utf8();
    }

    pub fn insert_str(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
    }

    fn prev_boundary(&self) -> Option<usize> {
        self.text[..self.cursor].char_indices().last().map(|(i, _)| i)
    }

    fn next_boundary(&self) -> Option<usize> {
        self.text[self.cursor..].chars().next().map(|c| self.cursor + c.len_utf8())
    }

    pub fn backspace(&mut self) {
        if let Some(p) = self.prev_boundary() {
            self.text.replace_range(p..self.cursor, "");
            self.cursor = p;
        }
    }

    pub fn delete(&mut self) {
        if let Some(n) = self.next_boundary() {
            self.text.replace_range(self.cursor..n, "");
        }
    }

    pub fn left(&mut self) {
        if let Some(p) = self.prev_boundary() {
            self.cursor = p;
        }
    }

    pub fn right(&mut self) {
        if let Some(n) = self.next_boundary() {
            self.cursor = n;
        }
    }

    fn line_start(&self) -> usize {
        self.text[..self.cursor].rfind('\n').map(|i| i + 1).unwrap_or(0)
    }

    fn line_end(&self) -> usize {
        self.text[self.cursor..].find('\n').map(|i| self.cursor + i).unwrap_or(self.text.len())
    }

    pub fn home(&mut self) {
        self.cursor = self.line_start();
    }

    pub fn end(&mut self) {
        self.cursor = self.line_end();
    }

    /// 윗줄의 같은 글자 수 자리로 간다 (짧으면 줄 끝). 첫 줄이면 false
    pub fn up(&mut self) -> bool {
        let start = self.line_start();
        if start == 0 {
            return false;
        }
        let col = self.text[start..self.cursor].chars().count();
        let prev_end = start - 1;
        let prev_start = self.text[..prev_end].rfind('\n').map(|i| i + 1).unwrap_or(0);
        self.cursor = nth_char(&self.text, prev_start, prev_end, col);
        true
    }

    /// 아랫줄로. 마지막 줄이면 false
    pub fn down(&mut self) -> bool {
        let end = self.line_end();
        if end == self.text.len() {
            return false;
        }
        let col = self.text[self.line_start()..self.cursor].chars().count();
        let next_start = end + 1;
        let next_end = self.text[next_start..].find('\n').map(|i| next_start + i).unwrap_or(self.text.len());
        self.cursor = nth_char(&self.text, next_start, next_end, col);
        true
    }

    /// 커서 앞의 공백을 건너뛰고 단어 하나를 지운다
    pub fn delete_word_back(&mut self) {
        let before = self.text[..self.cursor].trim_end_matches(' ');
        let start = before.rfind([' ', '\n']).map(|i| i + 1).unwrap_or(0);
        self.text.replace_range(start..self.cursor, "");
        self.cursor = start;
    }

    /// 폭에 맞춰 글자 단위로 줄을 나누고, 커서의 (행, 열)을 낸다. 열은 화면 칸 수다
    pub fn layout(&self, width: usize) -> (Vec<String>, (usize, usize)) {
        let width = width.max(2);
        let mut lines = vec![String::new()];
        let mut col = 0usize;
        let mut cur = (0, 0);
        for (i, ch) in self.text.char_indices() {
            if ch == '\n' {
                if i == self.cursor {
                    cur = (lines.len() - 1, col);
                }
                lines.push(String::new());
                col = 0;
                continue;
            }
            let cw = char_width(ch);
            if col + cw > width {
                lines.push(String::new());
                col = 0;
            }
            if i == self.cursor {
                cur = (lines.len() - 1, col);
            }
            lines.last_mut().expect("줄이 있다").push(ch);
            col += cw;
        }
        if self.cursor == self.text.len() {
            cur = if col >= width {
                lines.push(String::new());
                (lines.len() - 1, 0)
            } else {
                (lines.len() - 1, col)
            };
        }
        (lines, cur)
    }
}

fn nth_char(text: &str, start: usize, end: usize, n: usize) -> usize {
    text[start..end].char_indices().nth(n).map(|(i, _)| start + i).unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) -> TextInput {
        let mut t = TextInput::default();
        for c in s.chars() {
            t.insert_char(c);
        }
        t
    }

    #[test]
    fn korean_cursor_is_in_columns() {
        let mut t = typed("안녕");
        assert_eq!(t.layout(10), (vec!["안녕".to_string()], (0, 4)));
        t.backspace();
        assert_eq!(t.text(), "안");
        t.left();
        t.insert_char('a');
        assert_eq!(t.text(), "a안");
        assert_eq!(t.layout(10).1, (0, 1));
    }

    #[test]
    fn wraps_wide_chars_and_tracks_cursor() {
        let t = typed("가나다");
        assert_eq!(t.layout(4), (vec!["가나".to_string(), "다".to_string()], (1, 2)));
        let t = typed("가나");
        assert_eq!(t.layout(4).1, (1, 0), "줄이 꽉 차면 커서는 다음 줄 처음");
    }

    #[test]
    fn lines_up_down_and_words() {
        let mut t = typed("첫 줄\n둘째");
        assert!(t.up());
        assert_eq!(t.layout(20).1, (0, 3), "같은 글자 수(2) 자리: '첫 ' 다음 = 화면 3칸");
        assert!(!t.up());
        assert!(t.down());
        t.end();
        t.delete_word_back();
        assert_eq!(t.text(), "첫 줄\n");
        let mut t = typed("hello world  ");
        t.delete_word_back();
        assert_eq!(t.text(), "hello ");
    }

    #[test]
    fn paste_normalizes_newlines() {
        let mut t = TextInput::default();
        t.insert_str("a\r\nb\rc");
        assert_eq!(t.text(), "a\nb\nc");
    }
}
