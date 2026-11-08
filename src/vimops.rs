//! vim 편집 명령과 되풀이 (묶음 D, 로드맵 T-2). 입력창 버퍼(input.rs)에 쓰는 명령을 UiState가 부르는 곳.
//!
//! - `.`: 마지막 바꾸기(연산자 + 이동·객체, 편집 명령, `r`)와 그 INSERT에서 친 것을 기억해 다시 한다. 숫자를 주면 그 숫자로
//!   (nvim과 같다). visual에서 한 바꾸기는 되풀이하지 않는다 (그 뒤 `.`는 아무것도 하지 않는다)
//! - `f F t T`로 찾은 글자를 기억한다 (`;` `,`). 세션을 바꿔도 남는다 (vim처럼 하나)
//! - 숫자 붙은 INSERT(`3ia`, `2o`): INSERT에서 나올 때 친 것을 숫자만큼 되풀이한다

use crate::edit::{self, Cmd, Find, Motion, Operator};
use crate::input::InsKey;
use crate::keymap::Focus;
use crate::state::{Effect, OpTarget, UiState};

/// 되풀이할 바꾸기의 종류
#[derive(Debug, Clone, PartialEq)]
pub enum ChangeKind {
    Op(Operator, OpTarget),
    Cmd(Cmd),
    Replace(char),
}

/// 마지막 바꾸기 (`.`)
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub kind: ChangeKind,
    pub count: Option<usize>,
    /// 그 바꾸기가 INSERT로 갔으면 거기서 친 것 (`cw`, `o`, `i` 등)
    pub insert: Option<Vec<InsKey>>,
}

#[derive(Debug, Default)]
pub struct VimState {
    /// 마지막 글자 찾기 (`;` `,`)
    pub last_find: Option<Find>,
    pub last_change: Option<Change>,
    /// INSERT로 간 바꾸기: INSERT에서 나오면 친 것을 붙여 `last_change`로
    pending: Option<Change>,
    /// 숫자 붙은 INSERT: (숫자, 들어간 명령)
    insert_count: Option<(usize, Cmd)>,
    /// `.`로 다시 하는 중 (기록하지 않는다)
    replaying: bool,
}

impl UiState {
    /// 바꾸기를 기억한다 (`.`). INSERT로 가면 INSERT가 끝날 때 마무리한다
    pub(crate) fn record(&mut self, kind: ChangeKind, count: Option<usize>, enters_insert: bool) {
        if self.vim.replaying {
            return;
        }
        let c = Change { kind, count, insert: None };
        if enters_insert {
            self.vim.pending = Some(c);
        } else {
            self.vim.pending = None;
            self.vim.last_change = Some(c);
        }
    }

    /// visual에서 바꿨다: `.`는 되풀이하지 않는다
    pub(crate) fn record_visual(&mut self) {
        if !self.vim.replaying {
            self.vim.last_change = None;
            self.vim.pending = None;
        }
    }

    /// INSERT에 들어간다 (플러그인 모드가 바뀔 때)
    pub fn begin_insert(&mut self) {
        self.input.begin_insert();
    }

    /// INSERT에서 나온다: 숫자 붙은 INSERT면 친 것을 되풀이하고, `.`가 다시 할 바꾸기를 마무리한다
    pub fn end_insert(&mut self) {
        let log = self.input.take_insert_log();
        let count = self.vim.insert_count.take();
        if let (Some((keys, false)), Some((n, cmd))) = (&log, count) {
            for _ in 1..n {
                self.repeat_insert_once(cmd, keys);
            }
        }
        self.input.end_insert();
        if let (Some(mut ch), Some((keys, moved))) = (self.vim.pending.take(), log) {
            if moved {
                // INSERT 중에 커서를 옮겼으면 그 뒤에 친 것만 `i`로 되풀이한다 (nvim과 같다)
                ch = Change { kind: ChangeKind::Cmd(Cmd::Insert), count: None, insert: None };
            }
            ch.insert = Some(keys);
            self.vim.last_change = Some(ch);
        }
    }

    /// 숫자 붙은 INSERT의 되풀이 한 번 (`o` `O`는 줄을 새로 연다)
    fn repeat_insert_once(&mut self, cmd: Cmd, keys: &[InsKey]) {
        // `o` `O`: 친 것 끝에서 줄을 바꾸고 다시 친다 (`2O`도 아래로, 들여쓰기만 있던 줄은 비운다: nvim과 같다)
        if matches!(cmd, Cmd::OpenBelow | Cmd::OpenAbove) {
            self.input.newline();
        }
        self.input.replay(keys);
    }

    /// `;` `,`를 마지막 글자 찾기로 바꾼다. 찾은 적이 없으면 None
    pub fn resolve_motion(&self, m: Motion) -> Option<Motion> {
        match m {
            Motion::RepeatFind | Motion::RepeatFindBack => {
                let f = self.vim.last_find?;
                let forward = if m == Motion::RepeatFind { f.forward } else { !f.forward };
                Some(Motion::Find(Find { forward, skip: true, ..f }))
            }
            m => Some(m),
        }
    }

    /// `f F t T` 뒤에 받은 글자: 기억하고 그 이동을 돌려준다
    pub fn find_motion(&mut self, ch: char, forward: bool, till: bool) -> Motion {
        let f = Find { ch, forward, till, skip: false };
        self.vim.last_find = Some(f);
        Motion::Find(f)
    }

    /// `r` 뒤에 받은 글자 (visual이면 고른 글자 모두)
    pub fn replace_char(&mut self, c: char, count: Option<usize>) {
        if self.focus != Focus::Input {
            return;
        }
        if self.input.visual().is_some() {
            self.input.visual_replace(c);
            self.record_visual();
            return;
        }
        if self.input.replace_chars(c, count.unwrap_or(1)) {
            self.record(ChangeKind::Replace(c), count, false);
        }
    }

    /// INSERT `Ctrl+v` 뒤에 받은 글자를 그대로 넣는다
    pub fn insert_literal(&mut self, c: char) {
        if self.focus == Focus::Input {
            self.input.insert_char(c);
        }
    }

    /// INSERT `Ctrl+r` 뒤에 받은 레지스터 이름: `"`는 이름 없는 레지스터, `+` `*`는 시스템 클립보드 (없으면 레지스터)
    pub fn insert_register(&mut self, c: char) {
        if self.focus != Focus::Input {
            return;
        }
        let text = match c {
            '"' => self.register.text.clone(),
            '+' | '*' => self.clip_read.and_then(|read| read()).unwrap_or_else(|| self.register.text.clone()),
            _ => return,
        };
        if !text.is_empty() {
            self.input.insert_str(&text);
        }
    }

    /// `.`: 마지막 바꾸기를 다시 한다 (숫자를 주면 그 숫자로)
    fn repeat_last(&mut self, count: Option<usize>) -> Option<Effect> {
        let ch = self.vim.last_change.clone()?;
        let count = count.or(ch.count);
        self.vim.replaying = true;
        self.enter_insert = false;
        let effect = match ch.kind {
            ChangeKind::Op(op, target) => self.operate(op, target, count),
            ChangeKind::Cmd(c) => self.edit_cmd(c, count),
            ChangeKind::Replace(c) => {
                self.replace_char(c, count);
                None
            }
        };
        if std::mem::take(&mut self.enter_insert) {
            self.vim.insert_count = None;
            self.input.begin_insert();
            if std::mem::take(&mut self.enter_replace) {
                self.input.set_replace(true);
            }
            let keys = ch.insert.clone().unwrap_or_default();
            self.input.replay(&keys);
            // 숫자 붙은 INSERT (`3ia` 뒤 `.`)는 숫자만큼
            if let ChangeKind::Cmd(c) = ch.kind {
                if is_insert_cmd(c) {
                    for _ in 1..count.unwrap_or(1).max(1) {
                        self.repeat_insert_once(c, &keys);
                    }
                }
            }
            let _ = self.input.take_insert_log();
            self.input.end_insert();
        }
        self.vim.replaying = false;
        if let Some(lc) = &mut self.vim.last_change {
            lc.count = count;
        }
        effect
    }

    /// 연산자가 아닌 편집 명령 (x, p, u, o, a, J, ~, Ctrl+a 등). 입력창에서만
    pub(crate) fn edit_cmd(&mut self, c: Cmd, count: Option<usize>) -> Option<Effect> {
        let n = count.unwrap_or(1).max(1);
        let visual = self.input.visual().is_some();
        if is_insert_cmd(c) {
            match c {
                Cmd::Insert => {}
                Cmd::Append => self.input.append_pos(),
                Cmd::AppendEnd => self.input.line_end_pos(),
                Cmd::InsertStart => self.input.first_char_pos(),
                Cmd::InsertCol1 => self.input.col1_pos(),
                Cmd::ReplaceMode => self.enter_replace = true,
                // gi: 마크 '^ 자리 (줄 끝 너머도 된다). 없으면 여기서. `.`는 i로 되풀이한다 (nvim과 같다)
                Cmd::InsertLast => {
                    if let Some(p) = self.input_marks.insert_exit {
                        self.input.set_cursor(crate::inmarks::fit(self.input.text(), p));
                    }
                }
                _ => self.input.open_line(c == Cmd::OpenBelow),
            }
            self.enter_insert = true;
            if !self.vim.replaying && n > 1 {
                self.vim.insert_count = Some((n, c));
            }
            self.record(ChangeKind::Cmd(if c == Cmd::InsertLast { Cmd::Insert } else { c }), count, true);
            return None;
        }
        match c {
            // visual `x` `Del`: 고른 곳 지우기 (Del은 normal의 x로 묶여 있다)
            Cmd::DeleteChar if visual => {
                let (reg, _) = self.input.op_visual(Operator::Delete, None);
                self.record_visual();
                return self.yanked(reg);
            }
            Cmd::DeleteChar => return self.operate(Operator::Delete, OpTarget::Motion(Motion::Right), count),
            Cmd::DeleteCharBack => return self.operate(Operator::Delete, OpTarget::Motion(Motion::Left), count),
            // visual D X는 고른 줄을 지우고 C S R은 고른 줄을 바꾼다
            Cmd::DeleteToEnd if visual => return self.visual_lines(Operator::Delete),
            Cmd::ChangeToEnd | Cmd::SubstituteLine if visual => return self.visual_lines(Operator::Change),
            Cmd::YankToEnd if visual => return self.visual_lines(Operator::Yank),
            Cmd::DeleteToEnd => return self.operate(Operator::Delete, OpTarget::Motion(Motion::LineEnd), count),
            Cmd::ChangeToEnd => return self.operate(Operator::Change, OpTarget::Motion(Motion::LineEnd), count),
            Cmd::YankToEnd => return self.operate(Operator::Yank, OpTarget::Motion(Motion::LineEnd), count),
            Cmd::SubstituteLine => return self.operate(Operator::Change, OpTarget::Lines, count),
            Cmd::Substitute if visual => {
                let (reg, insert) = self.input.op_visual(Operator::Change, None);
                self.enter_insert = insert;
                self.record_visual();
                return self.yanked(reg);
            }
            Cmd::Substitute => {
                let reg = self.input.substitute(n);
                self.enter_insert = true;
                self.record(ChangeKind::Cmd(c), count, true);
                return self.yanked(reg);
            }
            Cmd::PasteAfter | Cmd::PasteBefore if visual => {
                let reg = self.paste_source();
                let old = self.input.visual_paste(&reg);
                self.record_visual();
                // `p`는 지운 글이 레지스터로 간다, `P`는 레지스터를 그대로 둔다
                if c == Cmd::PasteAfter {
                    return self.yanked(old);
                }
            }
            Cmd::PasteAfter | Cmd::PasteBefore => {
                let reg = self.paste_source();
                self.input.paste(&reg, c == Cmd::PasteAfter, n);
                self.record(ChangeKind::Cmd(c), count, false);
            }
            // ]p [p: 줄 단위 레지스터는 지금 줄 들여쓰기에 맞춰서 (줄 사이 들여쓰기 차이는 지킨다). 글자 단위면 p P
            Cmd::PasteAfterIndent | Cmd::PasteBeforeIndent => {
                let mut reg = self.paste_source();
                if reg.linewise {
                    reg.text = edit::reindent(&reg.text, edit::indent_of(self.input.text(), edit::line_start(self.input.text(), self.input.cursor())).0);
                }
                self.input.paste(&reg, c == Cmd::PasteAfterIndent, n);
                self.record(ChangeKind::Cmd(c), count, false);
            }
            Cmd::PasteAfterMove | Cmd::PasteBeforeMove => {
                let reg = self.paste_source();
                self.input.paste_move(&reg, c == Cmd::PasteAfterMove, n);
                self.record(ChangeKind::Cmd(c), count, false);
            }
            Cmd::Join | Cmd::JoinNoSpace if visual => {
                self.input.visual_join(c == Cmd::Join);
                self.record_visual();
            }
            Cmd::Join | Cmd::JoinNoSpace => {
                if self.input.join(count.unwrap_or(2).max(2), c == Cmd::Join) {
                    self.record(ChangeKind::Cmd(c), count, false);
                }
            }
            Cmd::ToggleCaseChar if visual => {
                self.input.op_visual(Operator::ToggleCase, None);
                self.record_visual();
            }
            Cmd::ToggleCaseChar => {
                if self.input.toggle_case_chars(n) {
                    self.record(ChangeKind::Cmd(c), count, false);
                }
            }
            Cmd::Increment | Cmd::Decrement | Cmd::IncrementSeq | Cmd::DecrementSeq => {
                let d = if matches!(c, Cmd::Increment | Cmd::IncrementSeq) { n as i128 } else { -(n as i128) };
                if visual {
                    self.input.visual_add(d, matches!(c, Cmd::IncrementSeq | Cmd::DecrementSeq));
                    self.record_visual();
                } else if matches!(c, Cmd::Increment | Cmd::Decrement) && self.input.add_number(d) {
                    self.record(ChangeKind::Cmd(c), count, false);
                }
            }
            Cmd::Repeat => return self.repeat_last(count),
            Cmd::Undo | Cmd::Redo => {
                for i in 0..n {
                    let done = if c == Cmd::Undo { self.input.undo() } else { self.input.redo() };
                    if !done {
                        if i == 0 {
                            self.notify(if c == Cmd::Undo { "더 되돌릴 것이 없다" } else { "다시 할 것이 없다" });
                        }
                        break;
                    }
                }
            }
            Cmd::VisualSwap => self.input.visual_swap(),
            Cmd::UndoLine => self.undo_line(),
            Cmd::VisualReselect => {
                self.input.reselect();
            }
            // INSERT 키
            Cmd::DeleteWordBack => self.input.delete_word_nvim(),
            Cmd::DeleteLineBack => self.input.delete_line_back(),
            Cmd::Indent | Cmd::Dedent => self.input.indent_line(c == Cmd::Indent),
            Cmd::CharAbove => self.input.char_above(),
            // 화면 스크롤 (Ctrl+e Ctrl+f Ctrl+d zt H …, screen.rs): 보이는 곳을 옮기고 커서를 scrolloff 안쪽으로
            c if c.is_scroll() => {
                self.scroll_input(c, count);
            }
            _ => {}
        }
        None
    }

    /// visual의 줄 단위 연산 (`D` `X` `Y` `C` `S` `R`)
    fn visual_lines(&mut self, op: Operator) -> Option<Effect> {
        let (reg, insert) = self.input.op_visual_lines(op);
        self.enter_insert = insert;
        if op.changes() {
            self.record_visual();
        }
        self.yanked(reg)
    }
}

/// INSERT로 가는 명령 (숫자면 친 것을 되풀이한다)
fn is_insert_cmd(c: Cmd) -> bool {
    matches!(c, Cmd::Insert | Cmd::Append | Cmd::AppendEnd | Cmd::InsertStart | Cmd::InsertCol1 | Cmd::InsertLast | Cmd::ReplaceMode | Cmd::OpenBelow | Cmd::OpenAbove)
}
