//! vim 편집 명령과 되풀이. 입력창 버퍼(input.rs)에 쓰는 명령을 UiState가 부르는 곳.
//!
//! - `.`: 마지막 바꾸기(연산자 + 이동·객체, 편집 명령, `r`)와 그 INSERT에서 친 것을 기억해 다시 한다. 숫자를 주면 그 숫자로
//!   (nvim과 같다). visual에서 한 바꾸기는 되풀이하지 않는다 (그 뒤 `.`는 아무것도 하지 않는다)
//! - `f F t T`로 찾은 글자를 기억한다 (`;` `,`). 세션을 바꿔도 남는다 (vim처럼 하나)
//! - 숫자 붙은 INSERT(`3ia`, `2o`): INSERT에서 나올 때 친 것을 숫자만큼 되풀이한다

use crate::edit::{self, Cmd, Find, Motion, Operator};
use crate::input::InsKey;
use crate::keymap::WinName;
use crate::state::{Effect, OpTarget, UiState};

/// 되풀이할 바꾸기의 종류
#[derive(Debug, Clone, PartialEq)]
pub enum ChangeKind {
    Op(Operator, OpTarget),
    Cmd(Cmd),
    Replace(char),
    /// visual에서 한 바꾸기와 고른 넓이
    Visual(VisualAct, Extent),
}

/// visual에서 한 바꾸기
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VisualAct {
    Op(Operator),
    Cmd(Cmd),
    Replace(char),
}

/// 고른 넓이 (`.`가 커서에서 같은 넓이를 고른다): 줄 단위인가, 줄 수, 한 줄이면 화면 칸 수·여러 줄이면 끝 줄의 끝 칸, `$`로 줄 끝까지였나.
/// 블록이면 `cols`는 블록의 칸 수 (nvim redo_VIsual의 rv_vcol)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    pub line: bool,
    pub lines: usize,
    pub cols: usize,
    pub eol: bool,
    pub block: bool,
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
    /// visual 연산 앞에 기억한 고른 넓이와 숫자 (`.`도 그 숫자로: `3I` `2>`)
    visual_ext: Option<Extent>,
    visual_count: Option<usize>,
}

impl VimState {
    /// 지금 INSERT의 입력을 다른 입력으로 바꿨다 (보낸 글 불러오기): 그 INSERT를 연 명령의 숫자(`3i`)와 마무리할 바꾸기(`cw`)는 버린다.
    /// 바뀐 입력에서 새로 연 INSERT에 붙지 않게 (`.`는 그 전 바꾸기를 되풀이한다)
    pub(crate) fn insert_abandoned(&mut self) {
        self.pending = None;
        self.insert_count = None;
    }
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

    /// visual 연산 앞: 고른 넓이를 기억한다 (`.`가 같은 넓이에 되풀이한다)
    pub(crate) fn note_visual(&mut self, count: Option<usize>) {
        if !self.vim.replaying {
            self.vim.visual_ext = self.visual_extent();
            self.vim.visual_count = count;
        }
    }

    /// visual에서 바꿨다: `.`는 커서에서 같은 넓이를 골라 되풀이한다 (nvim `visual-repeat`: 한 줄이면 같은 글자 수,
    /// 여러 줄이면 같은 줄 수와 끝 줄의 같은 열, 줄 단위면 같은 줄 수)
    pub(crate) fn record_visual(&mut self, act: VisualAct, enters_insert: bool) {
        if self.vim.replaying {
            return;
        }
        match self.vim.visual_ext.take() {
            Some(ext) => self.record(ChangeKind::Visual(act, ext), self.vim.visual_count, enters_insert),
            None => {
                self.vim.last_change = None;
                self.vim.pending = None;
            }
        }
    }

    /// 지금 고르기의 넓이. 글자 수가 아니라 화면 칸으로 센다 (nvim과 같다, 한글과 영문이 섞이면 지우는 양이 달랐다)
    fn visual_extent(&self) -> Option<Extent> {
        if let Some(b) = self.input.block() {
            return Some(Extent { line: false, lines: b.l1 - b.l0 + 1, cols: b.end - b.start + 1, eol: b.max, block: true });
        }
        let (a, kind) = self.input.visual_anchor()?;
        let t = self.input.text();
        let c = self.input.cursor();
        let (s, last) = (a.min(c), a.max(c));
        let lines = edit::line_of(t, last) - edit::line_of(t, s) + 1;
        if kind == edit::VisualKind::Line {
            return Some(Extent { line: true, lines, cols: 0, eol: false, block: false });
        }
        // 고른 끝 글자의 오른쪽 칸 (넓은 글자는 둘째 칸)
        let end = edit::col_of(t, last) + crate::wrap::str_width(&t[last..edit::next(t, last).max(last)]).max(1) - 1;
        let eol = self.input.want() == usize::MAX && c >= a;
        let cols = if lines == 1 { end + 1 - edit::col_of(t, s) } else { end };
        Some(Extent { line: false, lines, cols, eol, block: false })
    }

    /// `.`: 커서에서 그 넓이를 고른다 (한 줄이면 커서 칸부터 같은 칸 수, 여러 줄이면 끝 줄의 같은 칸까지, `$`였으면 줄 끝까지)
    fn select_extent(&mut self, ext: Extent) {
        if ext.block {
            return self.input.select_block(ext.lines, ext.cols, ext.eol);
        }
        // 세로 이동이 지킬 열 (nvim redo_VIsual): 줄 단위는 `.`를 누를 때의 것 그대로, 글자 단위는 고른 넓이의 끝 열, `$`였으면 줄 끝
        // (되풀이한 > < d의 끝 커서가 그 열)
        let want = self.input.want();
        let t = self.input.text();
        let p = self.input.cursor();
        let last = edit::line_count(t) - 1;
        let l1 = (edit::line_of(t, p) + ext.lines - 1).min(last);
        let ls1 = edit::nth_line_start(t, l1);
        let at = |col: usize| edit::clamp_normal(t, edit::pos_at_col(t, ls1, col));
        // 끝 칸이 줄보다 길면 줄바꿈까지 (`$`처럼, nvim과 같다)
        let end_col = if ext.lines == 1 { (edit::col_of(t, p) + ext.cols).saturating_sub(1) } else { ext.cols };
        let eol = !ext.line && (ext.eol || end_col >= crate::wrap::str_width(&t[ls1..edit::line_end(t, ls1)]));
        let (end, kind) = if ext.line {
            (ls1, edit::VisualKind::Line)
        } else if eol {
            (edit::clamp_normal(t, edit::line_end(t, ls1)), edit::VisualKind::Char)
        } else {
            (at(end_col), edit::VisualKind::Char)
        };
        self.input.select_span_redo(p, end, kind);
        let want = if ext.line {
            want
        } else if eol {
            usize::MAX
        } else {
            end_col
        };
        self.input.set_cursor_want(end, want);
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
                // flash 칠이 남아 있고 반대쪽으로 간 적이 있으면 돌아 찾는다
                Some(Motion::Find(Find { forward, skip: true, wrap: self.flash_wrap(), ..f }))
            }
            m => Some(m),
        }
    }

    /// `f F t T` 뒤에 받은 글자: 기억하고 그 이동을 돌려준다. 대소문자는 찾기 옵션대로 (ignorecase, smartcase면 대문자를 치면 가린다)
    pub fn find_motion(&mut self, ch: char, forward: bool, till: bool) -> Motion {
        let o = self.search_opts;
        let fold = o.ignorecase && !(o.smartcase && ch.is_uppercase());
        let f = Find { ch, forward, till, skip: false, fold, motion_forward: forward, wrap: false };
        self.vim.last_find = Some(f);
        Motion::Find(f)
    }

    /// `r` 뒤에 받은 글자 (visual이면 고른 글자 모두)
    pub fn replace_char(&mut self, c: char, count: Option<usize>) {
        if self.focus != WinName::INPUT {
            return;
        }
        if self.input.visual().is_some() {
            self.note_visual(None);
            self.input.visual_replace(c);
            self.record_visual(VisualAct::Replace(c), false);
            return;
        }
        if self.input.replace_chars(c, count.unwrap_or(1)) {
            self.record(ChangeKind::Replace(c), count, false);
        }
    }

    /// INSERT `Ctrl+v` 뒤에 받은 글자를 그대로 넣는다
    pub fn insert_literal(&mut self, c: char) {
        if self.focus == WinName::INPUT {
            self.input.insert_char(c);
        }
    }

    /// INSERT `Ctrl+r` 뒤에 받은 레지스터 이름: `"`는 이름 없는 레지스터, `+` `*`는 시스템 클립보드 (없으면 레지스터)
    pub fn insert_register(&mut self, c: char) {
        if self.focus != WinName::INPUT {
            return;
        }
        let text = match c {
            '"' => self.register.text.clone(),
            '+' | '*' => self.clip_read.and_then(|read| read()).unwrap_or_else(|| self.register.text.clone()),
            _ => return,
        };
        if !text.is_empty() {
            self.input.type_str(&text);
        }
    }

    /// `.`: 마지막 바꾸기를 다시 한다 (숫자를 주면 그 숫자로)
    fn repeat_last(&mut self, count: Option<usize>) -> Option<Effect> {
        let ch = self.vim.last_change.clone()?;
        let count = count.or(ch.count);
        self.vim.replaying = true;
        self.enter_insert = false;
        let effect = match ch.kind {
            ChangeKind::Op(op, mut target) => {
                // 글자 찾기로 한 연산자를 되풀이하면 그 찾기를 다시 칠한다 (flash는 `.`에도 칠을 보인다). flash char의 `.`는 찾기 상태의
                // 쪽(처음 찾기 키의 쪽)으로 그 돌아 찾기대로 뛴다: `d,`의 `.`도 `,`의 반대쪽, 처음 키 쪽으로
                if let OpTarget::Motion(Motion::Find(f)) = target {
                    let f = Find { forward: f.motion_forward, ..f };
                    target = OpTarget::Motion(Motion::Find(f));
                    // `c`는 INSERT에 들어가며 칠을 끈다 (flash char는 InsertEnter에 끈다)
                    if op != Operator::Change {
                        self.flash_char_found(f);
                    }
                }
                self.operate(op, target, count)
            }
            ChangeKind::Cmd(c) => self.edit_cmd(c, count),
            ChangeKind::Replace(c) => {
                self.replace_char(c, count);
                None
            }
            ChangeKind::Visual(act, ext) => {
                self.select_extent(ext);
                let e = match act {
                    VisualAct::Op(op) => self.handle_n(crate::keymap::Action::Op(op), count),
                    VisualAct::Cmd(c) => self.edit_cmd(c, count),
                    VisualAct::Replace(c) => {
                        self.replace_char(c, None);
                        None
                    }
                };
                self.input.visual_stop();
                e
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
            // 숫자 붙은 INSERT (`3ia` 뒤 `.`, 블록 `3I` 뒤 `.`)는 숫자만큼
            let again = match ch.kind {
                ChangeKind::Cmd(c) if is_insert_cmd(c) => Some(c),
                ChangeKind::Visual(VisualAct::Cmd(Cmd::InsertStart | Cmd::AppendEnd), _) => Some(Cmd::Insert),
                _ => None,
            };
            if let Some(c) = again {
                for _ in 1..count.unwrap_or(1).max(1) {
                    self.repeat_insert_once(c, &keys);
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
        let block = self.input.block().is_some();
        if visual {
            if block && matches!(c, Cmd::DeleteToEnd | Cmd::ChangeToEnd) {
                // 블록 `D` `C`: 줄 끝까지 (nvim은 curswant를 MAXCOL로. `.`도 줄 끝까지)
                self.input.block_to_eol();
            }
            self.note_visual(count);
        }
        // 블록 `I` `A`: 블록 앞·뒤에서 입력하고 나올 때 아래 줄들에
        if block && matches!(c, Cmd::InsertStart | Cmd::AppendEnd) {
            self.input.block_insert_begin(c == Cmd::AppendEnd);
            self.enter_insert = true;
            if !self.vim.replaying && n > 1 {
                self.vim.insert_count = Some((n, Cmd::Insert));
            }
            self.record_visual(VisualAct::Cmd(c), true);
            return None;
        }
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
                self.record_visual(VisualAct::Cmd(c), false);
                return self.yanked(reg);
            }
            Cmd::DeleteChar => return self.operate(Operator::Delete, OpTarget::Motion(Motion::Right), count),
            Cmd::DeleteCharBack => return self.operate(Operator::Delete, OpTarget::Motion(Motion::Left), count),
            // 블록: `D`는 줄 끝까지 지우고 `C`는 줄 끝까지 바꾼다, `Y`는 블록 복사 (nvim v_visop)
            Cmd::DeleteToEnd | Cmd::ChangeToEnd | Cmd::YankToEnd if block => {
                let op = match c {
                    Cmd::DeleteToEnd => Operator::Delete,
                    Cmd::ChangeToEnd => Operator::Change,
                    _ => Operator::Yank,
                };
                let (reg, insert) = self.input.block_op(op, None, false);
                self.enter_insert = insert;
                if op.changes() {
                    self.record_visual(VisualAct::Cmd(c), insert);
                }
                return self.yanked(reg);
            }
            // visual D X는 고른 줄을 지우고 C S R은 고른 줄을 바꾼다
            Cmd::DeleteToEnd if visual => return self.visual_lines(Operator::Delete, c),
            Cmd::ChangeToEnd | Cmd::SubstituteLine if visual => return self.visual_lines(Operator::Change, c),
            Cmd::YankToEnd if visual => return self.visual_lines(Operator::Yank, c),
            Cmd::DeleteToEnd => return self.operate(Operator::Delete, OpTarget::Motion(Motion::LineEnd), count),
            Cmd::ChangeToEnd => return self.operate(Operator::Change, OpTarget::Motion(Motion::LineEnd), count),
            Cmd::YankToEnd => return self.operate(Operator::Yank, OpTarget::Motion(Motion::LineEnd), count),
            Cmd::SubstituteLine => return self.operate(Operator::Change, OpTarget::Lines, count),
            Cmd::Substitute if visual => {
                let (reg, insert) = self.input.op_visual(Operator::Change, None);
                self.enter_insert = insert;
                self.record_visual(VisualAct::Cmd(c), insert);
                return self.yanked(reg);
            }
            Cmd::Substitute => {
                let reg = self.input.substitute(n);
                self.enter_insert = true;
                self.record(ChangeKind::Cmd(c), count, true);
                return self.yanked(reg);
            }
            // 블록 visual `p` `P` `zp` `zP`: 블록을 바꾼다 (숫자만큼)
            Cmd::PasteAfter | Cmd::PasteBefore | Cmd::PasteAfterInner | Cmd::PasteBeforeInner if block => {
                let reg = self.paste_source();
                let after = matches!(c, Cmd::PasteAfter | Cmd::PasteAfterInner);
                let old = self.input.block_paste(&reg, after, matches!(c, Cmd::PasteAfterInner | Cmd::PasteBeforeInner), n);
                self.record_visual(VisualAct::Cmd(c), false);
                if after {
                    return self.yanked(old);
                }
            }
            Cmd::PasteAfterInner | Cmd::PasteBeforeInner if visual => {
                return self.edit_cmd(if c == Cmd::PasteAfterInner { Cmd::PasteAfter } else { Cmd::PasteBefore }, count);
            }
            Cmd::PasteAfterInner | Cmd::PasteBeforeInner => {
                let reg = self.paste_source();
                self.input.paste_inner(&reg, c == Cmd::PasteAfterInner, n);
                self.record(ChangeKind::Cmd(c), count, false);
            }
            // zy: 블록이면 줄마다 뒤 공백 없이 복사, 아니면 y
            Cmd::YankTrim if block => {
                let (reg, _) = self.input.block_op(Operator::Yank, None, true);
                return self.yanked(reg);
            }
            Cmd::YankTrim if visual => {
                let (reg, _) = self.input.op_visual(Operator::Yank, None);
                return self.yanked(reg);
            }
            Cmd::PasteAfter | Cmd::PasteBefore if visual => {
                let reg = self.paste_source();
                let old = self.input.visual_paste(&reg);
                self.record_visual(VisualAct::Cmd(c), false);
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
                self.record_visual(VisualAct::Cmd(c), false);
            }
            Cmd::Join | Cmd::JoinNoSpace => {
                if self.input.join(count.unwrap_or(2).max(2), c == Cmd::Join) {
                    self.record(ChangeKind::Cmd(c), count, false);
                }
            }
            Cmd::ToggleCaseChar if visual => {
                self.input.op_visual(Operator::ToggleCase, None);
                self.record_visual(VisualAct::Cmd(c), false);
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
                    self.record_visual(VisualAct::Cmd(c), false);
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
                            self.notify(if c == Cmd::Undo { t!("vimops.oldest_change") } else { t!("vimops.newest_change") });
                        }
                        break;
                    }
                }
            }
            Cmd::UndoOlder | Cmd::UndoNewer => {
                let step = if c == Cmd::UndoOlder { -(n as isize) } else { n as isize };
                if !self.input.undo_time(step) {
                    self.notify(if c == Cmd::UndoOlder { t!("vimops.oldest_change") } else { t!("vimops.newest_change") });
                }
            }
            Cmd::VisualSwap => self.input.visual_swap(),
            Cmd::VisualSwapCorner => self.input.visual_swap_corner(),
            Cmd::UndoLine => self.undo_line(),
            Cmd::VisualReselect => {
                let marks = self.input_marks.visual.map(|(a, c, _)| (a, c));
                self.input.reselect(marks);
            }
            // INSERT 키
            // nvim 기본 매핑 `<C-G>u<C-W>`·`<C-G>u<C-U>`: 지우기 전에 실행 취소를 끊는다 (`.` 되풀이는 끊지 않는다: 그 길은 여기를 지나지 않는다)
            Cmd::DeleteWordBack => {
                self.input.break_undo();
                self.input.delete_word_nvim();
            }
            Cmd::DeleteLineBack => {
                self.input.break_undo();
                self.input.delete_line_back();
            }
            Cmd::Indent | Cmd::Dedent => self.input.indent_line(c == Cmd::Indent),
            Cmd::CharAbove => self.input.char_above(),
            // 줄 옮기기: visual이면 고른 채로, INSERT면 INSERT 그대로
            Cmd::MoveLineDown | Cmd::MoveLineUp => {
                self.input.move_lines(c == Cmd::MoveLineDown, n);
            }
            // 화면 스크롤 (Ctrl+e Ctrl+f Ctrl+d zt H …, screen.rs): 보이는 곳을 옮기고 커서를 scrolloff 안쪽으로
            c if c.is_scroll() => {
                self.scroll_input(c, count);
            }
            _ => {}
        }
        None
    }

    /// visual의 줄 단위 연산 (`D` `X` `Y` `C` `S` `R`)
    fn visual_lines(&mut self, op: Operator, c: Cmd) -> Option<Effect> {
        let (reg, insert) = self.input.op_visual_lines(op);
        self.enter_insert = insert;
        if op.changes() {
            self.record_visual(VisualAct::Cmd(c), insert);
        }
        self.yanked(reg)
    }
}

/// INSERT로 가는 명령 (숫자면 친 것을 되풀이한다)
fn is_insert_cmd(c: Cmd) -> bool {
    matches!(c, Cmd::Insert | Cmd::Append | Cmd::AppendEnd | Cmd::InsertStart | Cmd::InsertCol1 | Cmd::InsertLast | Cmd::ReplaceMode | Cmd::OpenBelow | Cmd::OpenAbove)
}
