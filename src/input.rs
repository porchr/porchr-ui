//! 입력창: 여러 줄, 커서, 한글(넓은 글자).
//! 한글 조합 중인 글자는 터미널(입력기)이 커서 자리에 그린다. 그래서 커서 위치를 화면 칸 단위로 정확히 낸다.
//! vim식 편집(이동·연산자·붙이기·실행 취소·visual, 묶음 D)은 edit.rs의 순수 함수를 이 버퍼에 쓴다.
//! 실행 취소 단위: normal의 편집 명령 하나, INSERT 하나(들어가서 나올 때까지). 보내면 기록을 비운다

use crate::edit::{self, Motion, Operator, Register, TextObj, VisualKind};
use crate::wrap::char_width;

/// 화면 칸을 칠하는 까닭. 겹치면 뒤의 것이 이긴다 (visual > 지금 찾은 곳 > 찾은 곳)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
pub enum Mark {
    #[default]
    None,
    /// 찾은 곳 (hlsearch)
    Search,
    /// 커서가 있는 찾은 곳 (nvim `CurSearch`)
    CurSearch,
    /// visual로 고른 곳
    Visual,
}

/// 화면 한 줄: (글, 칠하는 까닭) 조각들
pub type MarkedLine = Vec<(String, Mark)>;

/// 실행 취소 기록을 몇 개까지 두나
const UNDO_MAX: usize = 200;

#[derive(Debug, Clone, PartialEq)]
struct Snap {
    text: String,
    cursor: usize,
}

#[derive(Debug, Default, Clone)]
pub struct TextInput {
    text: String,
    /// 바이트 위치 (항상 글자 경계)
    cursor: usize,
    /// 세로 이동(j k gg G)이 지킬 화면 열. None이면 지금 커서의 열 (`$` 뒤에는 usize::MAX)
    want_col: Option<usize>,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    /// INSERT에 들어갈 때의 모습 (나올 때 글이 바뀌었으면 실행 취소 기록에 넣는다)
    insert_snap: Option<Snap>,
    /// 고치고 INSERT로 가는 명령(cc, o, C)이 이미 기록을 남겼다: INSERT에 들어갈 때 또 남기지 않는다
    insert_saved: bool,
    /// visual 고르기: 시작 자리와 종류
    visual: Option<(usize, VisualKind)>,
}

impl TextInput {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// 글을 비운다. 실행 취소 기록도 비운다 (보낸 뒤)
    pub fn clear(&mut self) {
        *self = TextInput::default();
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// 읽기 전용 버퍼(본문, body.rs)가 글을 통째로 바꾼다: 커서와 고르기 시작 자리도 같이 (실행 취소 기록은 쓰지 않는다)
    pub fn reset_view(&mut self, text: String, cursor: usize, visual: Option<(usize, VisualKind)>) {
        self.text = text;
        self.cursor = cursor.min(self.text.len());
        self.visual = visual.map(|(a, k)| (a.min(self.text.len()), k));
    }

    /// 커서를 옮긴다 (글자 경계여야 한다). 세로 이동의 열은 잊는다
    pub fn set_cursor(&mut self, p: usize) {
        self.cursor = p.min(self.text.len());
        self.want_col = None;
    }

    /// visual 고르기의 시작 자리와 종류
    pub fn visual_anchor(&self) -> Option<(usize, VisualKind)> {
        self.visual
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

    // ---- vim식 편집 (묶음 D) ----

    fn snap(&self) -> Snap {
        Snap { text: self.text.clone(), cursor: self.cursor }
    }

    fn restore(&mut self, s: Snap) {
        self.text = s.text;
        self.cursor = s.cursor.min(self.text.len());
        self.want_col = None;
    }

    /// 고치기 전 모습을 실행 취소 기록에 남긴다 (normal의 편집 명령)
    fn save(&mut self) {
        let s = self.snap();
        if self.undo.last() != Some(&s) {
            self.undo.push(s);
            if self.undo.len() > UNDO_MAX {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    /// normal 모드 커서로 맞춘다 (줄 끝 '\n' 자리에 있지 않게)
    pub fn clamp_normal(&mut self) {
        self.cursor = edit::clamp_normal(&self.text, self.cursor);
    }

    fn col_want(&self) -> usize {
        self.want_col.unwrap_or_else(|| edit::col_of(&self.text, self.cursor))
    }

    /// INSERT에 들어간다: 나올 때 글이 바뀌었으면 들어오기 전 모습이 실행 취소 한 번이 된다
    pub fn begin_insert(&mut self) {
        self.insert_snap = if self.insert_saved { None } else { Some(self.snap()) };
        self.insert_saved = false;
        self.want_col = None;
    }

    /// INSERT에서 나온다: 커서는 한 칸 왼쪽으로 (vim의 Esc)
    pub fn end_insert(&mut self) {
        if let Some(s) = self.insert_snap.take() {
            if s.text != self.text {
                self.undo.push(s);
                self.redo.clear();
            }
        }
        if self.cursor > edit::line_start(&self.text, self.cursor) {
            self.cursor = edit::prev(&self.text, self.cursor);
        }
        self.clamp_normal();
    }

    /// 이동 (`normal`이면 줄 끝을 넘지 않게 맞춘다)
    pub fn motion(&mut self, m: Motion, count: Option<usize>, normal: bool) {
        let want = self.col_want();
        if let Some(q) = edit::motion(&self.text, self.cursor, m, count, want) {
            self.cursor = q;
            self.want_col = match m {
                Motion::LineEnd => Some(usize::MAX),
                m if m.vertical() => Some(want),
                _ => None,
            };
        }
        if normal {
            self.clamp_normal();
        }
    }

    /// 연산자 + 이동. 지우거나 복사한 글을 돌려준다 (레지스터와 클립보드로). 바꾸기면 `true`(INSERT로 간다)
    pub fn op_motion(&mut self, op: Operator, m: Motion, count: Option<usize>) -> (Option<Register>, bool) {
        match edit::op_range(&self.text, self.cursor, m, count, op, self.col_want()) {
            Some((s, e, linewise)) => self.operate(op, s, e, linewise),
            None => (None, false),
        }
    }

    /// 연산자 + 텍스트 객체 (`diw`)
    pub fn op_textobj(&mut self, op: Operator, obj: TextObj, count: Option<usize>) -> (Option<Register>, bool) {
        match edit::textobj(&self.text, self.cursor, obj, count.unwrap_or(1)) {
            Some((s, e)) => self.operate(op, s, e, false),
            None => (None, false),
        }
    }

    /// 연산자를 두 번 (`dd` `cc` `yy`): 지금 줄부터 count줄
    pub fn op_lines(&mut self, op: Operator, count: Option<usize>) -> (Option<Register>, bool) {
        let a = edit::line_of(&self.text, self.cursor);
        let b = (a + count.unwrap_or(1).max(1) - 1).min(edit::line_count(&self.text) - 1);
        let (s, e, _) = edit::lines_range(&self.text, a, b);
        self.operate(op, s, e, true)
    }

    /// visual로 고른 범위에 연산자. 고르기는 끝난다
    pub fn op_visual(&mut self, op: Operator) -> (Option<Register>, bool) {
        let Some((s, e, linewise)) = self.visual_range() else { return (None, false) };
        self.visual = None;
        self.operate(op, s, e, linewise)
    }

    /// 범위 `[s, e)`에 연산자. 줄 단위면 s는 첫 줄 처음, e는 끝 줄의 줄 끝
    fn operate(&mut self, op: Operator, s: usize, e: usize, linewise: bool) -> (Option<Register>, bool) {
        let col = self.col_want();
        if linewise {
            let reg = Register { text: format!("{}\n", &self.text[s..e]), linewise: true };
            match op {
                Operator::Yank => {
                    // 위로 잡았으면(yk, ygg) 그 줄로 간다
                    if s < edit::line_start(&self.text, self.cursor) {
                        self.cursor = edit::pos_at_col(&self.text, s, col);
                    }
                }
                Operator::Delete => {
                    self.save();
                    let ls = if e < self.text.len() {
                        self.text.replace_range(s..e + 1, "");
                        s
                    } else if s > 0 {
                        self.text.replace_range(s - 1..e, "");
                        edit::line_start(&self.text, s - 1)
                    } else {
                        self.text.clear();
                        0
                    };
                    self.cursor = edit::pos_at_col(&self.text, ls, col);
                }
                Operator::Change => {
                    self.save();
                    self.insert_saved = true;
                    self.text.replace_range(s..e, "");
                    self.cursor = s;
                }
            }
            if op != Operator::Change {
                self.clamp_normal();
            }
            return (Some(reg), op == Operator::Change);
        }
        if s == e {
            // 빈 범위 (빈 줄의 C 등): 바꾸기면 INSERT로만 간다
            if op == Operator::Change {
                self.save();
                self.insert_saved = true;
                return (None, true);
            }
            return (None, false);
        }
        let reg = Register { text: self.text[s..e].to_string(), linewise: false };
        match op {
            Operator::Yank => self.cursor = s,
            Operator::Delete | Operator::Change => {
                // 실행 취소하면 커서는 바뀐 곳의 처음으로 (vim과 같다)
                self.cursor = s;
                self.save();
                self.insert_saved = op == Operator::Change;
                self.text.replace_range(s..e, "");
                self.cursor = s;
            }
        }
        self.want_col = None;
        if op != Operator::Change {
            self.clamp_normal();
        }
        (Some(reg), op == Operator::Change)
    }

    /// `p`(after) `P`: 레지스터를 count번 붙인다. 줄 단위면 아래·위 줄로
    pub fn paste(&mut self, reg: &Register, after: bool, count: usize) {
        if reg.text.is_empty() {
            return;
        }
        self.save();
        let n = count.max(1);
        if reg.linewise {
            let body = reg.text.strip_suffix('\n').unwrap_or(&reg.text);
            let block = vec![body; n].join("\n");
            let ls = if after {
                let le = edit::line_end(&self.text, self.cursor);
                if le == self.text.len() {
                    self.text.insert_str(le, &format!("\n{block}"));
                } else {
                    self.text.insert_str(le + 1, &format!("{block}\n"));
                }
                le + 1
            } else {
                let ls = edit::line_start(&self.text, self.cursor);
                self.text.insert_str(ls, &format!("{block}\n"));
                ls
            };
            self.cursor = edit::first_nonblank(&self.text, ls);
        } else {
            let s = reg.text.repeat(n);
            let at = if after && self.cursor < edit::line_end(&self.text, self.cursor) { edit::next(&self.text, self.cursor) } else { self.cursor };
            self.text.insert_str(at, &s);
            // 한 줄이면 붙인 글의 끝 글자, 여러 줄이면 처음 (vim과 같다)
            self.cursor = if s.contains('\n') { at } else { edit::prev(&self.text, at + s.len()) };
        }
        self.want_col = None;
        self.clamp_normal();
    }

    /// `o` `O`: 아래·위에 빈 줄을 열고 그리로 (INSERT로 간다)
    pub fn open_line(&mut self, below: bool) {
        self.save();
        self.insert_saved = true;
        if below {
            let le = edit::line_end(&self.text, self.cursor);
            self.text.insert(le, '\n');
            self.cursor = le + 1;
        } else {
            let ls = edit::line_start(&self.text, self.cursor);
            self.text.insert(ls, '\n');
            self.cursor = ls;
        }
    }

    /// `a`: 커서 뒤로 (INSERT로 가기 전)
    pub fn append_pos(&mut self) {
        if self.cursor < edit::line_end(&self.text, self.cursor) {
            self.cursor = edit::next(&self.text, self.cursor);
        }
    }

    /// `A`: 줄 끝으로
    pub fn line_end_pos(&mut self) {
        self.cursor = edit::line_end(&self.text, self.cursor);
    }

    /// `I`: 줄 첫 글자로
    pub fn first_char_pos(&mut self) {
        self.cursor = edit::first_nonblank(&self.text, edit::line_start(&self.text, self.cursor));
    }

    /// 글을 통째로 바꾼다 (`$EDITOR`로 고친 글, 묶음 D-3). 실행 취소 한 번으로 되돌린다 (INSERT 중이면 그 INSERT에 든다).
    /// 커서는 글 끝 (`normal`이면 마지막 글자 위). 같은 글이면 아무것도 하지 않는다
    pub fn replace_all(&mut self, text: String, normal: bool) {
        if text == self.text {
            return;
        }
        if self.insert_snap.is_none() {
            self.save();
        }
        self.text = text;
        self.cursor = self.text.len();
        self.want_col = None;
        self.visual = None;
        if normal {
            self.clamp_normal();
        }
    }

    /// 자동완성: start..end를 글로 바꾸고 커서를 그 뒤로 둔다 (INSERT 중이면 실행 취소 한 번에 든다)
    pub fn replace_range(&mut self, start: usize, end: usize, with: &str) {
        let end = end.min(self.text.len());
        let start = start.min(end);
        self.text.replace_range(start..end, with);
        self.cursor = start + with.len();
        self.want_col = None;
    }

    /// 한 줄 편집기(찾기 줄)의 Ctrl+U: 커서 앞의 글을 지운다
    pub fn delete_to_start(&mut self) {
        self.text.replace_range(..self.cursor, "");
        self.cursor = 0;
    }

    /// 글을 바꾸고 커서를 끝으로 (찾기 줄의 지난 찾기 보기. 실행 취소 기록은 쓰지 않는다)
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_string();
        self.cursor = self.text.len();
    }

    /// normal 모드에서 붙여넣기(터미널 붙여넣기): 커서 뒤에 (실행 취소 한 번)
    pub fn paste_text_normal(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.paste(&Register { text, linewise: false }, true, 1);
    }

    /// `u`. 되돌릴 것이 없으면 false
    pub fn undo(&mut self) -> bool {
        let cur = self.snap();
        while let Some(s) = self.undo.pop() {
            if s.text == cur.text {
                continue;
            }
            self.redo.push(cur);
            self.restore(s);
            self.clamp_normal();
            return true;
        }
        false
    }

    /// `Ctrl+r`
    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        self.undo.push(self.snap());
        self.restore(s);
        self.clamp_normal();
        true
    }

    /// visual 고르기를 시작한다 (이미 고르는 중이면 시작 자리는 그대로, 종류만 바꾼다: v ↔ V)
    pub fn visual_start(&mut self, kind: VisualKind) {
        let a = self.visual.map(|(a, _)| a).unwrap_or(self.cursor);
        self.visual = Some((a, kind));
    }

    pub fn visual_stop(&mut self) {
        self.visual = None;
    }

    pub fn visual(&self) -> Option<VisualKind> {
        self.visual.map(|(_, k)| k)
    }

    /// visual에서 `o`: 고른 범위의 다른 끝으로
    pub fn visual_swap(&mut self) {
        if let Some((a, k)) = self.visual {
            self.visual = Some((self.cursor, k));
            self.cursor = a;
            self.want_col = None;
        }
    }

    /// visual에서 텍스트 객체(`viw`): 그 범위를 고른다
    pub fn visual_textobj(&mut self, obj: TextObj, count: Option<usize>) {
        if let Some((s, e)) = edit::textobj(&self.text, self.cursor, obj, count.unwrap_or(1)) {
            self.visual = Some((s, VisualKind::Char));
            self.cursor = edit::prev(&self.text, e);
            self.want_col = None;
        }
    }

    /// visual로 고른 범위 `[s, e)`와 줄 단위인가 (줄 단위면 e는 끝 줄의 줄 끝)
    pub fn visual_range(&self) -> Option<(usize, usize, bool)> {
        let (a, kind) = self.visual?;
        let (s, e) = (a.min(self.cursor), a.max(self.cursor));
        Some(match kind {
            VisualKind::Char => (s, edit::next(&self.text, e).min(self.text.len()), false),
            VisualKind::Line => edit::lines_range(&self.text, edit::line_of(&self.text, s), edit::line_of(&self.text, e)),
        })
    }

    /// 폭에 맞춰 글자 단위로 줄을 나누고, 커서의 (행, 열)을 낸다. 열은 화면 칸 수다
    pub fn layout(&self, width: usize) -> (Vec<String>, (usize, usize)) {
        let (lines, cur) = self.layout_marked(width);
        (lines.into_iter().map(|l| l.into_iter().map(|(s, _)| s).collect()).collect(), cur)
    }

    /// `layout`과 같고, 줄마다 (글, visual로 고른 것인가) 조각으로 낸다.
    /// 고른 범위에 든 줄바꿈은 줄 끝의 빈칸 하나로 보인다 (vim과 같다)
    pub fn layout_marked(&self, width: usize) -> (Vec<MarkedLine>, (usize, usize)) {
        self.layout_hl(width, &[])
    }

    /// `layout_marked`에 찾은 곳 `[s, e)`들도 칠한다 (hlsearch). 커서가 처음에 있는 찾은 곳은 `CurSearch`
    pub fn layout_hl(&self, width: usize, found: &[(usize, usize)]) -> (Vec<MarkedLine>, (usize, usize)) {
        let width = width.max(2);
        // 줄 단위면 끝 줄의 줄바꿈까지 고른 것으로 친다
        let sel = self.visual_range().map(|(s, e, linewise)| (s, if linewise { e + 1 } else { e }));
        let cursor = self.cursor;
        let marked = |i: usize| -> Mark {
            if sel.is_some_and(|(a, b)| i >= a && i < b) {
                return Mark::Visual;
            }
            let k = found.partition_point(|(_, e)| *e <= i);
            match found.get(k) {
                Some(&(s, _)) if s <= i && s == cursor => Mark::CurSearch,
                Some(&(s, _)) if s <= i => Mark::Search,
                _ => Mark::None,
            }
        };
        let mut lines: Vec<MarkedLine> = vec![vec![]];
        let push = |lines: &mut Vec<MarkedLine>, ch: char, mark: Mark| {
            let line = lines.last_mut().expect("줄이 있다");
            match line.last_mut() {
                Some((s, m)) if *m == mark => s.push(ch),
                _ => line.push((ch.to_string(), mark)),
            }
        };
        let mut col = 0usize;
        let mut cur = (0, 0);
        for (i, ch) in self.text.char_indices() {
            if ch == '\n' {
                if i == self.cursor {
                    cur = (lines.len() - 1, col);
                }
                if marked(i) == Mark::Visual && col < width {
                    push(&mut lines, ' ', Mark::Visual);
                }
                lines.push(vec![]);
                col = 0;
                continue;
            }
            let cw = char_width(ch);
            if col + cw > width {
                lines.push(vec![]);
                col = 0;
            }
            if i == self.cursor {
                cur = (lines.len() - 1, col);
            }
            push(&mut lines, ch, marked(i));
            col += cw;
        }
        if self.cursor == self.text.len() {
            cur = if col >= width {
                lines.push(vec![]);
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
    fn visual_selection_is_marked_in_layout() {
        let mut t = typed("ab\ncd");
        t.cursor = 1;
        t.visual_start(VisualKind::Char);
        t.motion(Motion::Down, None, true);
        let (lines, _) = t.layout_marked(10);
        let marks = |l: &MarkedLine| l.iter().map(|(s, m)| format!("{}{s}", if *m == Mark::Visual { "+" } else { "-" })).collect::<Vec<_>>().join("");
        assert_eq!(marks(&lines[0]), "-a+b ", "고른 줄바꿈은 줄 끝 빈칸으로");
        assert_eq!(marks(&lines[1]), "+cd");
        t.visual_start(VisualKind::Line);
        assert_eq!(t.visual_range(), Some((0, 5, true)));
        t.visual_stop();
        assert!(t.layout_marked(10).0.iter().flatten().all(|(_, m)| *m == Mark::None));
        // 찾은 곳: 커서가 처음에 있으면 CurSearch
        t.cursor = 3;
        let (lines, _) = t.layout_hl(10, &[(0, 1), (3, 5)]);
        assert_eq!(lines[0], vec![("a".to_string(), Mark::Search), ("b".to_string(), Mark::None)]);
        assert_eq!(lines[1], vec![("cd".to_string(), Mark::CurSearch)]);
    }

    #[test]
    fn insert_is_one_undo_and_paste_places_cursor_like_vim() {
        let mut t = TextInput::default();
        t.begin_insert();
        t.insert_str("one two");
        t.end_insert();
        assert_eq!((t.text(), t.cursor), ("one two", 6), "Esc 뒤 커서는 한 칸 왼쪽");
        t.begin_insert();
        t.end_insert();
        assert!(t.undo(), "글을 바꾸지 않은 INSERT는 기록을 남기지 않는다");
        assert_eq!(t.text(), "");
        assert!(!t.undo());
        assert!(t.redo());
        assert_eq!(t.text(), "one two");
        t.cursor = 0;
        t.paste(&Register { text: "x\ny".into(), linewise: false }, true, 1);
        assert_eq!((t.text(), t.cursor), ("ox\nyne two", 1), "여러 줄 글자 붙이기: 커서는 붙인 글의 처음");
        t.paste(&Register { text: "L\n".into(), linewise: true }, true, 2);
        assert_eq!(t.text(), "ox\nL\nL\nyne two", "줄 단위는 아랫줄로, 숫자만큼");
        t.cursor = t.text().len() - 1;
        t.paste(&Register { text: "end\n".into(), linewise: true }, true, 1);
        assert_eq!(t.text(), "ox\nL\nL\nyne two\nend", "끝 줄 아래에도");
    }

    #[test]
    fn replace_all_is_one_undo() {
        let mut t = typed("old");
        t.replace_all("new\ntext".into(), true);
        assert_eq!((t.text(), t.cursor), ("new\ntext", 7), "normal이면 마지막 글자 위");
        assert!(t.undo());
        assert_eq!(t.text(), "old");
        t.replace_all("old".into(), false);
        assert!(!t.undo(), "같은 글이면 기록을 남기지 않는다");
    }

    #[test]
    fn paste_normalizes_newlines() {
        let mut t = TextInput::default();
        t.insert_str("a\r\nb\rc");
        assert_eq!(t.text(), "a\nb\nc");
    }
}
