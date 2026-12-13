//! 뛰기 목록과 입력창 마크. nvim과 맞댄다 (`tests/vim/cases.txt`).
//!
//! - 뛰기 목록(`Ctrl+o` `Ctrl+i`): nvim처럼 뛸 때 지금 자리를 끝에 넣고, `Ctrl+o`를 처음 누르면 지금 자리도 넣는다.
//!   같은 줄의 앞 자리는 지운다 (nvim `cleanup_jumplist`). 입력창과 본문이 따로 둔다 (본문은 jump.rs)
//! - 입력창 마크: a~z, `''`(뛰기 전 자리), 바꾼 곳 목록(`g;` `g,`), 특별 마크 `'[ ']`(바꾸거나 복사한 곳의 처음·끝),
//!   `'< '>`(지난 고르기), `'^`(INSERT에서 나온 자리, `gi`), `'.`(마지막으로 바꾼 곳)
//! - 위치는 바이트다. 입력창 글이 바뀌면(NORMAL에서 키 하나마다, INSERT는 나올 때 한 번) 앞뒤 글을 맞대어 옮긴다.
//!   nvim `mark_adjust`처럼 줄만 맞추고 줄 안의 바이트 열은 지킨다: 바뀐 곳 앞은 그대로, 바뀐 곳이 끝나는 줄은 열을 지키고,
//!   그 뒤 줄은 늘고 준 만큼, 바뀐 곳 안은 같은 줄 차례(없으면 끝 줄)에 열을 지킨다 (지운 줄의 마크는 nvim은 지우고 여기서는 남긴다)
//! - 보내서 입력창이 비면(새 글) 모두 비운다

use crate::edit;
use std::collections::BTreeMap;

/// 뛰기 목록 크기 (nvim JUMPLISTSIZE), 바꾼 곳 목록 크기 (nvim JUMPLISTSIZE와 같다)
const LIST_MAX: usize = 100;

/// 뛰기 목록 (nvim `w_jumplist`, `w_jumplistidx`)
#[derive(Debug, Clone, PartialEq)]
pub struct JumpList<T> {
    pub list: Vec<T>,
    pub idx: usize,
}

impl<T> Default for JumpList<T> {
    fn default() -> Self {
        JumpList { list: vec![], idx: 0 }
    }
}

impl<T: Copy> JumpList<T> {
    /// 뛰기 전 자리를 넣는다 (nvim `setpcmark`)
    pub fn push(&mut self, here: T) {
        self.list.push(here);
        if self.list.len() > LIST_MAX {
            self.list.remove(0);
        }
        self.idx = self.list.len();
    }

    /// 같은 줄의 앞 자리를 지운다 (nvim `cleanup_jumplist`, `jumpoptions`에 stack이 없을 때)
    fn cleanup(&mut self, line: &impl Fn(&T) -> usize) {
        let lines: Vec<usize> = self.list.iter().map(line).collect();
        let (mut kept, mut idx) = (vec![], self.idx);
        for (from, item) in self.list.iter().enumerate() {
            if self.idx == from {
                idx = kept.len();
            }
            if !lines[from + 1..].contains(&lines[from]) {
                kept.push(*item);
            }
        }
        if self.idx >= self.list.len() {
            idx = kept.len();
        }
        self.list = kept;
        self.idx = idx;
    }

    /// `Ctrl+o`(count < 0)·`Ctrl+i`(count > 0): 갈 자리. 갈 수 없으면 None (nvim `movemark`)
    pub fn step(&mut self, count: isize, here: T, line: impl Fn(&T) -> usize) -> Option<T> {
        self.cleanup(&line);
        let len = self.list.len() as isize;
        if len == 0 || self.idx as isize + count < 0 || self.idx as isize + count >= len {
            return None;
        }
        if self.idx == self.list.len() {
            self.push(here);
            self.idx -= 1;
        }
        self.idx = (self.idx as isize + count) as usize;
        self.list.get(self.idx).copied()
    }

    fn map(&mut self, f: impl Fn(usize) -> usize)
    where
        T: Into<usize> + From<usize>,
    {
        for p in &mut self.list {
            *p = T::from(f((*p).into()));
        }
    }
}

/// 입력창 마크
#[derive(Debug, Default)]
pub struct InputMarks {
    /// 마지막으로 맞춘 글과 입력창 세대 (보내서 비우면 바뀐다)
    seen: String,
    generation: u64,
    pub letters: BTreeMap<char, usize>,
    /// `''`: 뛰기 전 자리 (nvim `pcmark`)
    pub context: Option<usize>,
    pub jumps: JumpList<usize>,
    /// 바꾼 곳 목록 (`g;` `g,`)과 지금 자리 (nvim `w_changelistidx`: 바꾸면 끝 다음)
    changes: Vec<usize>,
    change_idx: usize,
    /// `'.` `'[` `']` `'^` `'<` `'>`
    pub last_change: Option<usize>,
    pub change_start: Option<usize>,
    pub change_end: Option<usize>,
    pub insert_exit: Option<usize>,
    pub visual: Option<(usize, usize, bool)>,
    /// `U`: 마지막으로 바꾼 줄(0부터)과 그 줄을 처음 바꾸기 전 글, `U` 뒤 커서 열(처음 바꾼 곳). 여러 줄에 걸친 바꾸기면 없다
    pub uline: Option<(usize, String, usize)>,
    /// 막 복사한 곳(글 범위나 블록)과 그때·그때의 글 (대화 창처럼 잠깐 칠한다: [`UiState::input_flash`])
    flash: Option<(crate::input::Flash, std::time::Instant, String)>,
}

/// 앞뒤 글이 다른 곳: (처음, 옛 글의 끝, 새 글의 끝)
fn diff(old: &str, new: &str) -> Option<(usize, usize, usize)> {
    if old == new {
        return None;
    }
    let mut a = old.bytes().zip(new.bytes()).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(a) || !new.is_char_boundary(a) {
        a -= 1;
    }
    let max = old.len().min(new.len()) - a;
    let mut b = old.bytes().rev().zip(new.bytes().rev()).take(max).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(old.len() - b) || !new.is_char_boundary(new.len() - b) {
        b -= 1;
    }
    Some((a, old.len() - b, new.len() - b))
}

impl InputMarks {
    /// 처음부터 (시험이 글을 넣은 뒤: nvim이 파일을 읽은 것과 같게)
    pub fn reset(&mut self, text: &str, generation: u64) {
        *self = InputMarks { seen: text.to_string(), generation, ..InputMarks::default() };
    }

    /// 입력창 글이 바뀌었으면 위치들을 옮기고 바꾼 곳을 적는다
    pub fn sync(&mut self, text: &str, generation: u64) {
        if generation != self.generation {
            self.reset(text, generation);
            return;
        }
        let Some((s, old_e, new_e)) = diff(&self.seen, text) else { return };
        let old = self.seen.as_str();
        // U: 한 줄 안의 바꾸기면 그 줄 (같은 줄이면 처음 바꾸기 전 글을 지킨다)
        let one_line = !old[s..old_e].contains('\n') && !text[s..new_e].contains('\n');
        self.uline = if one_line {
            let l = edit::line_of(text, s);
            match self.uline.take() {
                Some((ul, orig, col)) if ul == l => Some((ul, orig, col)),
                _ => {
                    let ols = edit::line_start(old, s);
                    Some((l, old[ols..edit::line_end(old, s)].to_string(), s - ols))
                }
            }
        } else {
            None
        };
        // nvim mark_adjust처럼 줄만 맞추고 줄 안의 바이트 열은 지킨다 (같은 줄 앞에 넣으면 마크가 따라 옮겨졌다).
        // 바뀐 곳 앞은 그대로, 바뀐 곳이 끝나는 줄은 열을 지키고, 그 뒤 줄은 늘고 준 만큼, 바뀐 곳 안은 같은 줄 차례(없으면 끝 줄)에 열을 지킨다
        let end_line = edit::line_of(old, old_e);
        let adj = |p: usize| {
            let p = p.min(old.len());
            if p < s {
                return p;
            }
            let col = p - edit::line_start(old, p);
            // 다른 줄 글에 같은 바이트 열을 쓰면 글자 가운데일 수 있다: 글자 처음으로 (한글을 친 뒤 `0x`가 패닉했다)
            let at = |nls: usize| fit(text, (nls + col).min(edit::line_end(text, nls)));
            if p >= old_e {
                if edit::line_of(old, p) == end_line {
                    return at(edit::line_start(text, new_e));
                }
                return p - old_e + new_e;
            }
            let off = edit::line_of(old, p) - edit::line_of(old, s);
            at(edit::nth_line_start(text, (edit::line_of(text, s) + off).min(edit::line_of(text, new_e))))
        };
        for p in self.letters.values_mut() {
            *p = adj(*p);
        }
        for o in [&mut self.context, &mut self.last_change, &mut self.change_start, &mut self.change_end, &mut self.insert_exit] {
            *o = o.map(adj);
        }
        self.visual = self.visual.map(|(a, b, l)| (adj(a), adj(b), l));
        self.jumps.map(adj);
        for p in &mut self.changes {
            *p = adj(*p);
        }
        // 바꾼 곳: nvim은 같은 줄이고 79칸 안이면 끝 것을 고친다 (`xxxxx`를 친 것이 하나)
        let at = s.min(text.len());
        let line = |p: usize| edit::line_of(text, p.min(text.len()));
        match self.changes.last_mut() {
            Some(last) if line(*last) == line(at) && edit::col_of(text, *last).abs_diff(edit::col_of(text, at)) <= 79 => *last = at,
            _ => {
                self.changes.push(at);
                if self.changes.len() > LIST_MAX {
                    self.changes.remove(0);
                }
            }
        }
        self.change_idx = self.changes.len();
        self.last_change = Some(at);
        self.change_start = Some(at);
        self.change_end = Some(if new_e > s { edit::prev(text, new_e) } else { at });
        self.seen = text.to_string();
    }

    /// 복사하거나 붙인 곳 `[s, e)` (`'[` `']`). 붙였으면 바꾼 곳(`'.`, 바꾼 곳 목록 끝)도 그 처음으로
    pub fn ranged(&mut self, s: usize, e: usize, text: &str, changed: bool) {
        let (s, e) = (fit(text, s), fit(text, e));
        self.change_start = Some(s);
        self.change_end = Some(if e > s { edit::prev(text, e) } else { s });
        if changed {
            self.last_change = Some(s);
            if let Some(l) = self.changes.last_mut() {
                *l = s;
            }
        }
    }

    /// `g;`(count < 0)·`g,`(count > 0): 바꾼 곳 목록에서 갈 자리 (nvim `get_changelist`). 없으면 그 까닭
    pub fn change_step(&mut self, count: isize) -> Result<usize, std::borrow::Cow<'static, str>> {
        let len = self.changes.len() as isize;
        if len == 0 {
            return Err(t!("inmarks.changelist_empty"));
        }
        let n = self.change_idx as isize;
        let n = if n + count < 0 {
            if n == 0 {
                return Err(t!("inmarks.changelist_start"));
            }
            0
        } else if n + count >= len {
            if n == len - 1 {
                return Err(t!("inmarks.changelist_end"));
            }
            len - 1
        } else {
            n + count
        };
        self.change_idx = n as usize;
        Ok(self.changes[self.change_idx])
    }

    /// 특별 마크와 a~z, `''`의 자리 (`'` 뒤에 받은 글자)
    pub fn get(&self, c: char) -> Option<usize> {
        match c {
            'a'..='z' => self.letters.get(&c).copied(),
            '\'' | '`' => self.context,
            '[' => self.change_start,
            ']' => self.change_end,
            '.' => self.last_change,
            '^' => self.insert_exit,
            '<' => self.visual.map(|(a, b, _)| a.min(b)),
            '>' => self.visual.map(|(a, b, _)| a.max(b)),
            _ => None,
        }
    }
}

// ---- 입력창·본문에 쓰기 ----

use crate::edit::Motion;
use crate::jump::BodyMark;
use crate::keymap::{Action, WinName};
use crate::state::UiState;

/// 글 안의 글자 경계로
pub fn fit(t: &str, p: usize) -> usize {
    let mut p = p.min(t.len());
    while !t.is_char_boundary(p) {
        p -= 1;
    }
    p
}

impl UiState {
    /// 키 하나 뒤(INSERT가 아닐 때, plugin.rs): 입력창 글이 바뀌었으면 마크를 옮기고, 복사·INSERT 끝·고르기 끝을 적는다
    pub fn sync_input_marks(&mut self) {
        let g = self.input.generation();
        let (yank, exit, vis) = self.input.take_mark_events();
        let yank_block = self.input.take_yank_block();
        // 끝낸 고르기는 바꾸기 전 글의 자리다: 맞추기 전에 넣어 같이 옮긴다. 복사·붙인 곳, INSERT에서 나온 자리는 지금 글의 자리
        if vis.is_some() && g == self.input_marks.generation {
            self.input_marks.visual = vis;
        }
        self.input_marks.sync(self.input.text(), g);
        if let Some((s, e, pasted)) = yank {
            self.input_marks.ranged(s, e, self.input.text(), pasted);
            // 복사한 곳은 대화 창처럼 잠깐 칠한다 (붙인 곳은 칠하지 않는다: nvim highlight-on-yank처럼)
            if !pasted && s < e {
                let shape = yank_block.map_or(crate::input::Flash::Range(s, e), crate::input::Flash::Block);
                self.input_marks.flash = Some((shape, std::time::Instant::now(), self.input.text().to_string()));
            }
        }
        if exit.is_some() {
            self.input_marks.insert_exit = exit;
        }
    }

    /// 입력창에서 막 복사한 곳 (잠깐 칠한다). 그 뒤 글이 바뀌었거나 칠하는 시간이 지났으면 없다
    pub fn input_flash(&self) -> Option<crate::input::Flash> {
        let (shape, at, text) = self.input_marks.flash.as_ref()?;
        (at.elapsed() < crate::body::FLASH && text == self.input.text()).then_some(*shape)
    }

    /// 입력창 복사 칠하기가 끝나는 때 (그때 다시 그린다)
    pub fn input_flash_deadline(&self) -> Option<std::time::Instant> {
        self.input_marks.flash.as_ref().map(|(_, at, _)| *at + crate::body::FLASH)
    }

    /// 끝난 입력창 복사 칠하기를 지운다
    pub fn clear_expired_input_flash(&mut self) {
        if self.input_marks.flash.as_ref().is_some_and(|(_, at, _)| at.elapsed() >= crate::body::FLASH) {
            self.input_marks.flash = None;
        }
    }

    /// 입력창에서 뛰었다: 뛰기 전 자리를 `''`과 뛰기 목록에 (nvim `setpcmark`)
    pub(crate) fn input_jumped(&mut self, before: usize) {
        self.input_marks.context = Some(before);
        self.input_marks.jumps.push(before);
    }

    /// 입력창 마크 자리 (없으면 알린다). `'( ') '{ '}`는 그 이동이 가는 곳 (지금 문장·문단의 처음·끝)
    pub(crate) fn input_mark_pos(&mut self, c: char) -> Option<usize> {
        let t = self.input.text();
        let motion = match c {
            '(' => Some(Motion::SentencePrev),
            ')' => Some(Motion::SentenceNext),
            '{' => Some(Motion::ParagraphPrev),
            '}' => Some(Motion::ParagraphNext),
            _ => None,
        };
        let p = match motion {
            Some(m) => edit::motion(t, self.input.cursor(), m, None, 0, 0).or(Some(self.input.cursor())),
            None => match self.input_marks.get(c) {
                // 줄 단위 고르기의 '< '>: 그 줄 처음·끝
                Some(p) if self.input_marks.visual.is_some_and(|v| v.2) && c == '<' => Some(edit::line_start(t, fit(t, p))),
                Some(p) if self.input_marks.visual.is_some_and(|v| v.2) && c == '>' => Some(edit::line_end(t, fit(t, p))),
                Some(p) => Some(fit(t, p)),
                None => None,
            },
        };
        if p.is_none() {
            if matches!(c, 'a'..='z' | '\'' | '`' | '[' | ']' | '<' | '>' | '^' | '.') {
                self.notify(t!("inmarks.no_mark", mark = c));
            } else {
                self.warn(t!("inmarks.unknown_mark", mark = c));
            }
        }
        p
    }

    /// 입력창 마크 두기·가기
    pub(crate) fn input_mark_char(&mut self, a: Action, c: char) {
        let here = self.input.cursor();
        match a {
            Action::MarkSet => match c {
                'a'..='z' => {
                    self.input_marks.letters.insert(c, here);
                }
                '\'' | '`' => self.input_jumped(here),
                _ => self.warn(t!("inmarks.bad_mark_set", mark = c)),
            },
            Action::MarkJump | Action::MarkJumpLine => {
                let Some(p) = self.input_mark_pos(c) else { return };
                let m = if a == Action::MarkJumpLine { Motion::LineFirst(edit::line_of(self.input.text(), p)) } else { Motion::Pos(p) };
                self.input.motion(m, None, self.vi_normal);
                self.input_jumped(here);
            }
            _ => {}
        }
    }

    /// `Ctrl+o`(count < 0)·`Ctrl+i`(count > 0): 뛰기 목록 (입력창·대화 창 따로)
    pub(crate) fn jump_step(&mut self, count: isize) {
        match self.focus {
            WinName::INPUT => {
                let here = self.input.cursor();
                let t = self.input.text().to_string();
                if let Some(p) = self.input_marks.jumps.step(count, here, |p| edit::line_of(&t, fit(&t, *p))) {
                    self.input.motion(Motion::Pos(p), None, self.vi_normal);
                }
            }
            WinName::TRANSCRIPT if self.body_cursor() && !self.body.is_empty() => {
                let here = self.mark_here();
                let body = &self.body;
                let line = |m: &BodyMark| edit::line_of(body.text(), body.pos_of((m.item, m.off)));
                if let Some(m) = self.marks.jumps.step(count, here, line) {
                    self.goto_in_item(m.item, m.off, m.open);
                    self.sync_selected();
                }
            }
            _ => {}
        }
    }

    /// `U`: 마지막으로 바꾼 줄을 처음 바꾸기 전으로 (그 자체가 바꾸기라 `u`로 되돌리고, 다시 `U`면 되돌린 것을 되돌린다)
    pub(crate) fn undo_line(&mut self) {
        self.sync_input_marks();
        let Some((l, orig, col)) = self.input_marks.uline.clone() else {
            self.notify(t!("inmarks.no_line_to_undo"));
            return;
        };
        let t = self.input.text();
        if l >= edit::line_count(t) {
            return;
        }
        let ls = edit::nth_line_start(t, l);
        let le = edit::line_end(t, ls);
        let now = t[ls..le].to_string();
        let here = self.input.cursor().saturating_sub(ls).min(le - ls);
        self.input.set_line(ls, le, &orig);
        // 커서는 그 줄을 처음 바꾼 열 (nvim `b_u_line_colnr`)
        let t = self.input.text();
        let p = fit(t, (ls + col).min(edit::line_end(t, ls)));
        self.input.set_cursor(edit::clamp_normal(t, p));
        // 다음 맞추기는 같은 줄의 바꾸기로 본다: 그 전 글(지금 글)과 U 전 커서 열이 다음 U가 돌아갈 곳
        self.input_marks.uline = Some((l, now, here));
        self.sync_input_marks();
    }

    /// `g;`(count < 0)·`g,`(count > 0): 입력창의 바꾼 곳 목록
    pub(crate) fn change_step(&mut self, count: isize) {
        if self.focus != WinName::INPUT {
            return;
        }
        match self.input_marks.change_step(count) {
            Ok(p) => self.input.motion(Motion::Pos(p), None, self.vi_normal),
            Err(msg) => self.notify(msg),
        }
    }

    /// `]` `` ` `` `[` `` ` ``(그 자리)·`]'` `['`(그 줄 첫 글자): 커서 뒤·앞의 a~z 마크로 count번 (nvim `getnextmark`)
    pub(crate) fn mark_step(&mut self, a: Action, count: Option<usize>) {
        let forward = matches!(a, Action::MarkNext | Action::MarkNextLine);
        let line = matches!(a, Action::MarkNextLine | Action::MarkPrevLine);
        let (t, cur, marks): (String, usize, Vec<usize>) = match self.focus {
            WinName::INPUT => (self.input.text().to_string(), self.input.cursor(), self.input_marks.letters.values().map(|p| fit(self.input.text(), *p)).collect()),
            WinName::TRANSCRIPT if self.body_cursor() && !self.body.is_empty() => {
                (self.body.text().to_string(), self.body.cursor(), self.marks.letters.values().map(|m| self.body.pos_of((m.item, m.off))).collect())
            }
            _ => return,
        };
        // 줄로 갈 때는 줄로 견준다 (같은 줄의 다른 마크는 건너뛴다)
        let key = |p: usize| if line { (edit::line_of(&t, p), 0) } else { (edit::line_of(&t, p), p) };
        let mut pos = cur;
        for _ in 0..count.unwrap_or(1).max(1) {
            let k = key(pos);
            let next = if forward { marks.iter().copied().filter(|m| key(*m) > k).min_by_key(|m| key(*m)) } else { marks.iter().copied().filter(|m| key(*m) < k).max_by_key(|m| key(*m)) };
            match next {
                Some(m) => pos = m,
                None => break,
            }
        }
        if pos == cur {
            return;
        }
        let m = if line { Motion::LineFirst(edit::line_of(&t, pos)) } else { Motion::Pos(pos) };
        match self.focus {
            WinName::INPUT => self.input.motion(m, None, self.vi_normal),
            _ => {
                self.body.motion(m, None);
                self.sync_selected();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_and_adjust() {
        assert_eq!(diff("abc\ndef", "abc\nxdef"), Some((4, 4, 5)));
        assert_eq!(diff("가나다", "가다"), Some((3, 6, 3)));
        let mut m = InputMarks::default();
        m.reset("abc\ndef\nghi", 0);
        m.letters.insert('a', 9);
        m.sync("def\nghi", 0);
        assert_eq!(m.letters[&'a'], 5, "윗줄을 지우면 당겨진다");
        assert_eq!(m.last_change, Some(0));
    }

    #[test]
    fn jumplist_like_nvim() {
        // G gg Ctrl+o Ctrl+o: 같은 줄 자리는 지워져서 두 번째 Ctrl+o는 못 간다 (nvim과 같다)
        let mut j = JumpList::default();
        j.push(1usize);
        j.push(30);
        let line = |p: &usize| *p / 10;
        assert_eq!(j.step(-1, 1, line), Some(30));
        assert_eq!(j.step(-1, 30, line), None);
        assert_eq!(j.step(1, 30, line), Some(1));
    }
}
