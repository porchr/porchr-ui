//! 입력창: 여러 줄, 커서, 한글(넓은 글자).
//! 한글 조합 중인 글자는 터미널(입력기)이 커서 자리에 그린다. 그래서 커서 위치를 화면 칸 단위로 정확히 낸다.
//! vim식 편집(이동·연산자·붙이기·실행 취소·visual, 묶음 D)은 edit.rs의 순수 함수를 이 버퍼에 쓴다.
//! 실행 취소 단위: normal의 편집 명령 하나, INSERT 하나(들어가서 나올 때까지). 보내면 기록을 비운다

use crate::edit::{self, Motion, Operator, Register, TextObj, VisualKind};
use crate::wrap::str_width;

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

/// INSERT 하나에서 친 것 (`.` 되풀이가 다시 친다, 로드맵 T-2). 커서를 옮기면 그 뒤에 친 것만 남는다 (nvim과 같다)
#[derive(Debug, Clone, PartialEq)]
pub enum InsKey {
    Char(char),
    Str(String),
    Newline,
    Backspace,
    Delete,
    WordBack,
    LineBack,
    Indent,
    Dedent,
    CharAbove,
    /// 자동완성: 커서 앞 back글자·뒤 fwd글자를 지우고 with를 넣는다
    Replace { back: usize, fwd: usize, with: String },
}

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
    /// 화면 줄 폭 (그릴 때 view.rs가 정한다). 화면 줄 이동(`gj` `g$` 등)이 쓴다. 0이면 모른다 (글 줄로 본다)
    wrap_width: usize,
    /// nvim `autoindent`·`smarttab` (`porchr.opt.autoindent`): 새 줄이 윗줄 들여쓰기를 따르고, 줄 앞 공백에서 BS는 shiftwidth만큼
    autoindent: bool,
    /// `porchr.opt.shiftwidth` (`>>` `<<` INSERT `Ctrl+t` `Ctrl+d`). 0이면 2
    shiftwidth: usize,
    /// 자동 들여쓰기만 들어 있고 아직 친 것이 없는 줄의 처음 (그대로 나가면 들여쓰기를 지운다, nvim과 같다)
    ai_line: Option<usize>,
    /// INSERT를 시작한 자리 (`Ctrl+w` `Ctrl+u`가 한 번 멈춘다)
    ins_start: Option<usize>,
    /// INSERT에서 친 것 (`.` 되풀이), 그사이 커서를 옮겼나
    rec: Option<Vec<InsKey>>,
    moved: bool,
    /// 지난 visual 고르기 (`gv`): 시작 자리, 커서, 종류
    last_visual: Option<(usize, usize, VisualKind)>,
    /// 보내서 비울 때마다 하나씩 (입력창 마크가 새 글로 안다, inmarks.rs)
    generation: u64,
    /// 마크에 넘길 것 (UiState가 키 하나 뒤에 꺼낸다): 복사한 곳 `[s, e)`, INSERT에서 나온 자리, 끝낸 고르기
    yank_range: Option<(usize, usize)>,
    pasted: Option<(usize, usize)>,
    insert_exit: Option<usize>,
    visual_end: Option<(usize, usize, bool)>,
    /// 바꿔 쓰기 모드 (`R`): 친 글자마다 덮은 글자 (줄 끝 뒤에 더한 것이면 None). BS가 되살린다
    replacing: Option<Vec<Option<String>>>,
    /// 다음 `end_insert`는 커서를 왼쪽으로 옮기지 않는다 (INSERT `Ctrl+o`)
    keep_cursor: bool,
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
        *self = TextInput { wrap_width: self.wrap_width, autoindent: self.autoindent, shiftwidth: self.shiftwidth, generation: self.generation + 1, ..TextInput::default() };
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// 마크에 넘길 것 (inmarks.rs): 복사하거나 붙인 곳(붙였나), INSERT에서 나온 자리, 끝낸 고르기 (시작·끝·줄 단위인가)
    #[allow(clippy::type_complexity)]
    pub fn take_mark_events(&mut self) -> (Option<(usize, usize, bool)>, Option<usize>, Option<(usize, usize, bool)>) {
        let range = match (self.pasted.take(), self.yank_range.take()) {
            (Some((s, e)), _) => Some((s, e, true)),
            (None, Some((s, e))) => Some((s, e, false)),
            _ => None,
        };
        (range, self.insert_exit.take(), self.visual_end.take())
    }

    /// 들여쓰기 옵션 (플러그인 `porchr.opt.autoindent`, `porchr.opt.shiftwidth`)
    pub fn set_indent_opts(&mut self, autoindent: bool, shiftwidth: usize) {
        self.autoindent = autoindent;
        self.shiftwidth = shiftwidth;
    }

    fn sw(&self) -> usize {
        if self.shiftwidth == 0 {
            2
        } else {
            self.shiftwidth
        }
    }

    fn log(&mut self, k: InsKey) {
        if let Some(r) = &mut self.rec {
            r.push(k);
        }
    }

    /// INSERT에서 커서를 옮겼다: 그 전에 친 것은 되풀이하지 않는다. 자동 들여쓰기 줄도 끝난다
    fn log_move(&mut self) {
        // 바꿔 쓰기: 커서를 옮기면 그 앞에 덮은 글자는 BS로 되살리지 않는다 (nvim과 같다, 검토 R4)
        if let Some(st) = &mut self.replacing {
            st.clear();
        }
        if let Some(r) = &mut self.rec {
            r.clear();
            self.moved = true;
            self.ins_start = Some(self.cursor);
            // 실행 취소도 여기서 나눈다 (nvim: INSERT의 화살표는 새 바꾸기를 시작한다)
            let changed = match &self.insert_snap {
                Some(s) => s.text != self.text,
                None => true,
            };
            if changed {
                if let Some(s) = self.insert_snap.take() {
                    self.undo.push(s);
                    self.redo.clear();
                }
                self.insert_snap = Some(self.snap());
            }
        }
    }

    /// INSERT를 시작한 자리가 지운 글 안이나 글자 가운데로 가지 않게 (커서 앞으로 당기고 글자 경계로 맞춘다)
    fn fix_ins_start(&mut self) {
        if let Some(st) = self.ins_start {
            let mut st = st.min(self.cursor).min(self.text.len());
            while !self.text.is_char_boundary(st) {
                st -= 1;
            }
            self.ins_start = Some(st);
        }
    }

    /// 지난 INSERT에서 친 것과 그사이 커서를 옮겼나 (나온 뒤에 UiState가 꺼낸다)
    pub fn take_insert_log(&mut self) -> Option<(Vec<InsKey>, bool)> {
        self.rec.take().map(|r| (r, std::mem::take(&mut self.moved)))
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

    /// 화면 줄 처음들과 커서가 있는 화면 줄 (화면 스크롤, screen.rs)
    pub fn screen_rows(&self) -> (Vec<usize>, usize) {
        let rows = edit::all_screen_rows(&self.text, self.wrap_width);
        let r = rows.partition_point(|s| *s <= self.cursor).saturating_sub(1);
        (rows, r)
    }

    /// 화면 줄 r로 (스크롤이 커서를 밀 때, `H` `M` `L`). `first`면 그 줄 첫 글자, 아니면 세로 이동처럼 열을 지킨다
    pub fn goto_screen_row(&mut self, r: usize, first: bool, normal: bool) {
        let (rows, cur) = self.screen_rows();
        let r = r.min(rows.len() - 1);
        let ls = edit::line_start(&self.text, rows[r]);
        if first {
            self.cursor = edit::first_nonblank(&self.text, ls);
            self.want_col = None;
        } else if r != cur {
            let want = self.col_want();
            self.cursor = if ls == edit::line_start(&self.text, self.cursor) { rows[r] } else { edit::pos_at_col(&self.text, ls, want) };
            self.want_col = Some(want);
        }
        if normal && self.visual.is_some() {
            // visual은 줄 끝 너머 한 칸에 설 수 있다 (nvim one_more, 로드맵 T-2c)
            self.cursor = edit::snap(&self.text, self.cursor);
        } else if normal {
            self.clamp_normal();
        } else {
            self.log_move();
        }
    }

    /// visual 커서로 맞춘다: 글 안, 글자 경계 (줄 끝 너머 한 칸은 된다. 모드를 visual끼리 바꿀 때)
    pub fn clamp_visual(&mut self) {
        self.cursor = edit::snap(&self.text, self.cursor.min(self.text.len()));
    }

    /// 화면 줄 폭 (그릴 때마다, 화면 줄 이동이 쓴다)
    pub fn set_wrap_width(&mut self, w: usize) {
        self.wrap_width = w;
    }

    /// 세로 이동이 지킬 화면 열 (INSERT `Ctrl+o`가 돌아올 자리를 정한다)
    pub fn want(&self) -> usize {
        self.col_want()
    }

    /// 커서를 옮기고 세로 이동이 지킬 열을 정한다
    pub fn set_cursor_want(&mut self, p: usize, want: usize) {
        self.cursor = p.min(self.text.len());
        self.want_col = Some(want);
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

    /// 글을 친 것처럼 넣는다 (바꿔 쓰기면 덮는다: `Ctrl+r`)
    pub fn type_str(&mut self, s: &str) {
        if self.replacing.is_none() {
            return self.insert_str(s);
        }
        for c in s.replace("\r\n", "\n").chars() {
            if c == '\n' {
                self.newline();
            } else {
                self.insert_char(c);
            }
        }
    }

    /// 다음 INSERT 끝에서 커서를 왼쪽으로 옮기지 않는다 (INSERT `Ctrl+o`)
    pub fn keep_cursor_on_end(&mut self) {
        self.keep_cursor = true;
    }

    /// 바꿔 쓰기 모드 켜기·끄기 (플러그인 모드의 `replace`, INSERT에서 나오면 끈다)
    pub fn set_replace(&mut self, on: bool) {
        self.replacing = on.then(Vec::new);
    }

    pub fn insert_char(&mut self, c: char) {
        // 바꿔 쓰기: 커서 글자를 덮는다 (줄 끝이면 더한다)
        if let Some(stack) = &mut self.replacing {
            let le = edit::line_end(&self.text, self.cursor);
            if c != '\n' && self.cursor < le {
                let n = edit::next(&self.text, self.cursor);
                stack.push(Some(self.text[self.cursor..n].to_string()));
                self.text.replace_range(self.cursor..n, "");
            } else {
                stack.push(None);
            }
        }
        self.text.insert(self.cursor, c);
        self.cursor += c.len_utf8();
        self.ai_line = None;
        self.log(InsKey::Char(c));
    }

    pub fn insert_str(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
        self.ai_line = None;
        self.log(InsKey::Str(s));
    }

    /// 줄바꿈 (INSERT의 Alt·Shift+Enter, Ctrl+j). `autoindent`면 윗줄 들여쓰기를 따르고, 들여쓰기만 있던 줄은 비운다
    pub fn newline(&mut self) {
        let ls = edit::line_start(&self.text, self.cursor);
        let indent = if self.autoindent { edit::indent_of(&self.text, ls).0 } else { 0 };
        self.drop_ai_line();
        // autoindent: 줄을 나누면 뒤로 가는 글 앞의 공백을 지운다 (nvim `open_line`)
        if self.autoindent {
            let rest = &self.text[self.cursor..edit::line_end(&self.text, self.cursor)];
            let n = rest.len() - rest.trim_start_matches([' ', '\t']).len();
            self.text.replace_range(self.cursor..self.cursor + n, "");
        }
        let s = format!("\n{}", edit::indent_str(indent));
        if let Some(stack) = &mut self.replacing {
            stack.push(None);
        }
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
        self.ai_line = (indent > 0).then(|| edit::line_start(&self.text, self.cursor));
        self.ins_start = Some(self.cursor);
        self.log(InsKey::Newline);
    }

    /// 자동 들여쓰기만 들어 있는 지금 줄의 들여쓰기를 지운다 (그 줄에 친 것이 없을 때)
    fn drop_ai_line(&mut self) {
        let ls = edit::line_start(&self.text, self.cursor);
        if self.ai_line.take() == Some(ls) {
            let le = edit::line_end(&self.text, ls);
            if self.text[ls..le].chars().all(edit::is_space) && self.cursor == le {
                self.text.replace_range(ls..le, "");
                self.cursor = ls;
                self.fix_ins_start();
            }
        }
    }

    /// 앞·다음 글자 모음 자리 (BS·Del·←→, 로드맵 T-2b)
    fn prev_boundary(&self) -> Option<usize> {
        (self.cursor > 0).then(|| edit::prev(&self.text, self.cursor))
    }

    fn next_boundary(&self) -> Option<usize> {
        (self.cursor < self.text.len()).then(|| edit::next(&self.text, self.cursor))
    }

    pub fn backspace(&mut self) {
        self.log(InsKey::Backspace);
        self.ai_line = None;
        if self.replacing.is_some() {
            self.replace_bs();
            self.fix_ins_start();
            return;
        }
        // smarttab: 줄 앞 공백에서는 shiftwidth 자리까지 (nvim 기본값)
        let ls = edit::line_start(&self.text, self.cursor);
        if self.autoindent && self.cursor > ls && self.text[ls..self.cursor].chars().all(edit::is_space) {
            let w = edit::indent_of(&self.text[..self.cursor], ls).0;
            let sw = self.sw();
            let target = (w - 1) / sw * sw;
            self.text.replace_range(ls..self.cursor, &edit::indent_str(target));
            self.cursor = ls + target;
            self.fix_ins_start();
            return;
        }
        if let Some(p) = self.prev_boundary() {
            self.text.replace_range(p..self.cursor, "");
            self.cursor = p;
        }
        self.fix_ins_start();
    }

    pub fn delete(&mut self) {
        self.log(InsKey::Delete);
        if let Some(n) = self.next_boundary() {
            self.text.replace_range(self.cursor..n, "");
        }
    }

    pub fn left(&mut self) {
        if let Some(p) = self.prev_boundary() {
            self.cursor = p;
        }
        self.log_move();
    }

    pub fn right(&mut self) {
        if let Some(n) = self.next_boundary() {
            self.cursor = n;
        }
        self.log_move();
    }

    fn line_start(&self) -> usize {
        self.text[..self.cursor].rfind('\n').map(|i| i + 1).unwrap_or(0)
    }

    fn line_end(&self) -> usize {
        self.text[self.cursor..].find('\n').map(|i| self.cursor + i).unwrap_or(self.text.len())
    }

    pub fn home(&mut self) {
        self.cursor = self.line_start();
        self.log_move();
    }

    pub fn end(&mut self) {
        self.cursor = self.line_end();
        self.log_move();
    }

    /// 윗줄의 같은 글자 수 자리로 간다 (짧으면 줄 끝). 첫 줄이면 false
    pub fn up(&mut self) -> bool {
        let start = self.line_start();
        if start == 0 {
            return false;
        }
        use unicode_segmentation::UnicodeSegmentation;
        let col = self.text[start..self.cursor].graphemes(true).count();
        let prev_end = start - 1;
        let prev_start = self.text[..prev_end].rfind('\n').map(|i| i + 1).unwrap_or(0);
        self.cursor = nth_char(&self.text, prev_start, prev_end, col);
        self.log_move();
        true
    }

    /// 아랫줄로. 마지막 줄이면 false
    pub fn down(&mut self) -> bool {
        let end = self.line_end();
        if end == self.text.len() {
            return false;
        }
        use unicode_segmentation::UnicodeSegmentation;
        let col = self.text[self.line_start()..self.cursor].graphemes(true).count();
        let next_start = end + 1;
        let next_end = self.text[next_start..].find('\n').map(|i| next_start + i).unwrap_or(self.text.len());
        self.cursor = nth_char(&self.text, next_start, next_end, col);
        self.log_move();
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
        self.ins_start = Some(self.cursor);
        self.rec = Some(vec![]);
        self.moved = false;
    }

    /// INSERT에서 나온다: 커서는 한 칸 왼쪽으로 (vim의 Esc)
    pub fn end_insert(&mut self) {
        // 자동 들여쓰기만 있고 친 것이 없는 줄은 들여쓰기를 지운다 (nvim과 같다)
        self.drop_ai_line();
        self.ins_start = None;
        self.replacing = None;
        self.insert_exit = Some(self.cursor);
        if let Some(s) = self.insert_snap.take() {
            if s.text != self.text {
                self.undo.push(s);
                self.redo.clear();
            }
        }
        if !std::mem::take(&mut self.keep_cursor) && self.cursor > edit::line_start(&self.text, self.cursor) {
            self.cursor = edit::prev(&self.text, self.cursor);
        }
        self.clamp_normal();
    }

    /// 이동 (`normal`이면 줄 끝을 넘지 않게 맞춘다)
    pub fn motion(&mut self, m: Motion, count: Option<usize>, normal: bool) {
        let want = self.col_want();
        if !normal {
            self.log_move();
        }
        if !normal && m == Motion::BufferStart {
            self.cursor = 0;
            self.want_col = None;
            return;
        }
        if let Some(q) = edit::motion(&self.text, self.cursor, m, count, want, self.wrap_width) {
            self.cursor = q;
            self.want_col = match m {
                Motion::LineEnd => Some(usize::MAX),
                m if m.vertical() => Some(want),
                _ => None,
            };
        }
        if normal && self.visual.is_some() && one_more(m) {
            // visual: 줄 끝 너머 한 칸(줄바꿈 자리)에 설 수 있다 (nvim coladvance의 one_more, `l`의 PAST_LINE). `$`는 거기로 간다
            let le = edit::line_end(&self.text, self.cursor);
            let past = m == Motion::Column && edit::pos_at_col(&self.text, edit::line_start(&self.text, self.cursor), count.unwrap_or(1).max(1) - 1) >= le;
            if m == Motion::LineEnd || past {
                self.cursor = le;
            }
            self.cursor = edit::snap(&self.text, self.cursor);
        } else if normal {
            self.clamp_normal();
        }
    }

    /// 연산자 + 이동. 지우거나 복사한 글을 돌려준다 (레지스터와 클립보드로). 바꾸기면 `true`(INSERT로 간다)
    /// 연산자 + `v` `V` + 이동 (`dvj` `dVw`, `:h o_v`)
    pub fn op_motion_forced(&mut self, op: Operator, m: Motion, count: Option<usize>, linewise: bool) -> (Option<Register>, bool) {
        match edit::op_range_forced(&self.text, self.cursor, m, count, op, self.col_want(), self.wrap_width, linewise) {
            Some((s, e, l)) => self.operate(op, s, e, l),
            None => (None, false),
        }
    }

    pub fn op_motion(&mut self, op: Operator, m: Motion, count: Option<usize>) -> (Option<Register>, bool) {
        match edit::op_range(&self.text, self.cursor, m, count, op, self.col_want(), self.wrap_width) {
            Some((s, e, linewise)) => self.operate(op, s, e, linewise),
            None => (None, false),
        }
    }

    /// 연산자 + 범위 `[s, e)` 글자 단위 (`dgn`: 찾은 곳)
    pub fn op_span(&mut self, op: Operator, s: usize, e: usize) -> (Option<Register>, bool) {
        self.operate(op, s, e, false)
    }

    /// 고르기를 `[s, e]`로 (`gn`): 시작 자리 s, 커서 e (글자 단위)
    pub fn select_span(&mut self, s: usize, e: usize) {
        self.select_span_kind(s, e, VisualKind::Char);
    }

    pub fn select_span_kind(&mut self, s: usize, e: usize, kind: VisualKind) {
        self.visual = Some((s, kind));
        self.cursor = e;
        self.want_col = None;
    }

    /// 연산자 + 텍스트 객체 (`diw`)
    pub fn op_textobj(&mut self, op: Operator, obj: TextObj, count: Option<usize>) -> (Option<Register>, bool) {
        match edit::textobj(&self.text, self.cursor, obj, count.unwrap_or(1)) {
            // 빈 괄호 안 (`ci(` on `f()`): 바꾸기면 그 자리에서 INSERT
            Some((s, e, false)) if s == e && op == Operator::Change => {
                self.cursor = s;
                self.save();
                self.insert_saved = true;
                (None, true)
            }
            // 빈 안(`di(` on `f()`, 줄 사이가 빈 `{` `}`): 아무것도 하지 않고 커서만 그 안으로 (nvim과 같다)
            Some((s, e, false)) if s == e => {
                self.cursor = edit::clamp_normal(&self.text, s);
                (None, false)
            }
            Some((s, e, linewise)) => self.operate(op, s, e, linewise),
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

    /// visual로 고른 범위에 연산자. 고르기는 끝난다. 들여쓰기(`>` `<`)는 숫자만큼, 대소문자는 커서가 고른 곳 처음으로
    pub fn op_visual(&mut self, op: Operator, count: Option<usize>) -> (Option<Register>, bool) {
        let Some((s, e, linewise)) = self.visual_range() else { return (None, false) };
        // 커서가 갈 곳: 고른 곳 처음 (줄 단위면 첫 줄 처음)
        let start = if linewise { s } else { self.visual.map(|(a, _)| a.min(self.cursor)).unwrap_or(s) };
        self.end_visual();
        if matches!(op, Operator::ShiftRight | Operator::ShiftLeft) {
            let (a, b) = (edit::line_of(&self.text, s), edit::line_of(&self.text, if linewise { e } else { e.saturating_sub(1).max(s) }));
            let col = self.vcol(start);
            self.shift_lines(a, b, op == Operator::ShiftRight, count.unwrap_or(1).max(1));
            self.cursor = self.pos_at_vcol(edit::nth_line_start(&self.text, a), col);
            self.clamp_normal();
            return (None, false);
        }
        if op.maps_case() {
            let r = self.operate(op, s, e, linewise);
            self.cursor = start.min(self.text.len());
            self.clamp_normal();
            return r;
        }
        self.operate(op, s, e, linewise)
    }

    /// visual의 줄 단위 연산 (`D` `X` `Y` `C` `S` `R`): 고른 줄 전부
    pub fn op_visual_lines(&mut self, op: Operator) -> (Option<Register>, bool) {
        let Some((s, e, _)) = self.visual_range() else { return (None, false) };
        let (a, b) = (edit::line_of(&self.text, s), edit::line_of(&self.text, e.saturating_sub(1).max(s)));
        let (a, b) = if self.visual().is_some_and(|k| k == VisualKind::Line) { (a, edit::line_of(&self.text, e)) } else { (a, b) };
        let (s, e, _) = edit::lines_range(&self.text, a, b);
        self.end_visual();
        if op == Operator::Yank {
            self.cursor = s;
        }
        self.operate(op, s, e, true)
    }

    /// 범위 `[s, e)`에 연산자. 줄 단위면 s는 첫 줄 처음, e는 끝 줄의 줄 끝
    fn operate(&mut self, op: Operator, s: usize, e: usize, linewise: bool) -> (Option<Register>, bool) {
        if op == Operator::Yank {
            self.yank_range = Some((s, e));
        }
        let col = self.col_want();
        // gu gU g~ g?: 그 자리에서 바꾸고 커서는 범위 처음으로
        if op.maps_case() {
            let new = edit::map_case(&self.text[s..e], op);
            if new != self.text[s..e] {
                self.cursor = s;
                self.save();
                self.text.replace_range(s..e, &new);
            }
            self.cursor = s;
            self.want_col = None;
            self.clamp_normal();
            return (None, false);
        }
        // > <: 범위가 걸친 줄을 한 번. 커서는 첫 줄, 화면 열은 그대로
        if matches!(op, Operator::ShiftRight | Operator::ShiftLeft) {
            let a = edit::line_of(&self.text, s);
            let b = edit::line_of(&self.text, if linewise { e } else { e.saturating_sub(1).max(s) });
            let vc = self.vcol(self.cursor);
            self.shift_lines(a, b, op == Operator::ShiftRight, 1);
            self.cursor = self.pos_at_vcol(edit::nth_line_start(&self.text, a), vc);
            self.want_col = None;
            self.clamp_normal();
            return (None, false);
        }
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
                    // autoindent: 첫 줄의 들여쓰기는 남긴다 (`cc` `S`, nvim과 같다)
                    let keep = if self.autoindent { self.text[s..edit::indent_of(&self.text, s).1].to_string() } else { String::new() };
                    self.text.replace_range(s..e, &keep);
                    self.cursor = s + keep.len();
                    self.ai_line = (!keep.is_empty()).then_some(s);
                }
                _ => {}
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
            _ => {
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
        self.paste_range(reg, after, count);
    }

    /// 붙인 범위를 마크 `'[` `']`에 (앞뒤 글 맞대기로는 `ab cd`에 `ab `를 붙인 자리를 가를 수 없다)
    fn paste_range(&mut self, reg: &Register, after: bool, count: usize) -> Option<(usize, usize)> {
        let r = self.paste_range_inner(reg, after, count);
        if r.is_some() {
            self.pasted = r;
        }
        r
    }

    /// `gp` `gP`: 붙이고 커서는 붙인 것 바로 뒤로 (줄 단위면 붙인 줄 다음 줄 처음)
    pub fn paste_move(&mut self, reg: &Register, after: bool, count: usize) {
        let Some((_, end)) = self.paste_range(reg, after, count) else { return };
        self.cursor = if reg.linewise {
            if end < self.text.len() {
                end + 1
            } else {
                edit::line_start(&self.text, end)
            }
        } else {
            end
        };
        self.want_col = None;
        self.clamp_normal();
    }

    /// 붙이고, 붙인 글의 범위 `[처음, 끝)`을 돌려준다 (줄 단위면 끝은 마지막 붙인 줄의 줄 끝)
    fn paste_range_inner(&mut self, reg: &Register, after: bool, count: usize) -> Option<(usize, usize)> {
        if reg.text.is_empty() {
            return None;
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
            self.want_col = None;
            self.clamp_normal();
            return Some((ls, ls + block.len()));
        }
        let s = reg.text.repeat(n);
        let at = if after && self.cursor < edit::line_end(&self.text, self.cursor) { edit::next(&self.text, self.cursor) } else { self.cursor };
        self.text.insert_str(at, &s);
        // 한 줄이면 붙인 글의 끝 글자, 여러 줄이면 처음 (vim과 같다)
        self.cursor = if s.contains('\n') { at } else { edit::prev(&self.text, at + s.len()) };
        self.want_col = None;
        self.clamp_normal();
        Some((at, at + s.len()))
    }

    /// `o` `O`: 아래·위에 빈 줄을 열고 그리로 (INSERT로 간다)
    pub fn open_line(&mut self, below: bool) {
        self.save();
        self.insert_saved = true;
        self.open_line_nosave(below);
    }

    fn open_line_nosave(&mut self, below: bool) {
        let ls = edit::line_start(&self.text, self.cursor);
        let ind = if self.autoindent { edit::indent_str(edit::indent_of(&self.text, ls).0) } else { String::new() };
        if below {
            let le = edit::line_end(&self.text, self.cursor);
            self.text.insert_str(le, &format!("\n{ind}"));
            self.cursor = le + 1 + ind.len();
        } else {
            self.text.insert_str(ls, &format!("{ind}\n"));
            self.cursor = ls + ind.len();
        }
        self.ai_line = (!ind.is_empty()).then(|| edit::line_start(&self.text, self.cursor));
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
        if self.rec.is_some() {
            let c = self.cursor.clamp(start, end);
            let k = InsKey::Replace { back: self.text[start..c].chars().count(), fwd: self.text[c..end].chars().count(), with: with.to_string() };
            self.log(k);
        }
        self.text.replace_range(start..end, with);
        self.cursor = start + with.len();
        self.want_col = None;
        self.fix_ins_start();
    }

    /// `U`: 줄 `[ls, le)`을 그 글로 바꾼다 (실행 취소 한 번, 커서는 줄 처음)
    pub fn set_line(&mut self, ls: usize, le: usize, with: &str) {
        self.save();
        self.text.replace_range(ls..le, with);
        self.cursor = ls;
        self.want_col = None;
        self.clamp_normal();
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
        self.end_visual();
    }

    /// 고르기를 끝내고 `gv`가 다시 고를 수 있게 기억한다
    fn end_visual(&mut self) {
        if let Some((a, k)) = self.visual.take() {
            self.last_visual = Some((a, self.cursor, k));
            self.visual_end = Some((a, self.cursor, k == VisualKind::Line));
        }
    }

    /// `gv`: 지난 고르기를 다시 (글이 줄었으면 끝으로 맞춘다). 그 종류
    pub fn reselect(&mut self) -> Option<VisualKind> {
        let (a, c, k) = self.last_visual?;
        // visual에서 gv: 지금 고르기와 지난 고르기를 바꾼다
        if let Some((va, vk)) = self.visual {
            self.last_visual = Some((va, self.cursor, vk));
        }
        // 줄 끝 너머 한 칸은 그대로 (visual은 거기 설 수 있다, nvim과 같다)
        let fit = |p: usize| edit::snap(&self.text, p.min(self.text.len()));
        self.visual = Some((fit(a), k));
        self.cursor = fit(c);
        self.want_col = None;
        Some(k)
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
    /// 고른 곳이 한 글자면 그 객체를 고르고, 넓으면 단어 객체는 뒤로 늘린다 (nvim과 같다). `ip` `ap`는 줄 단위가 된다
    pub fn visual_textobj(&mut self, obj: TextObj, count: Option<usize>) {
        let Some((a, _)) = self.visual else { return };
        let n = count.unwrap_or(1);
        if a != self.cursor && matches!(obj, TextObj::Word { .. }) && self.cursor >= a {
            let from = edit::next(&self.text, self.cursor);
            if let Some((_, e, _)) = edit::textobj(&self.text, from, obj, n) {
                self.cursor = edit::prev(&self.text, e);
            }
            self.want_col = None;
            return;
        }
        if let Some((s, e, linewise)) = edit::textobj(&self.text, self.cursor, obj, n) {
            if linewise {
                self.visual = Some((s, VisualKind::Line));
                self.cursor = edit::line_start(&self.text, e);
            } else if e > s {
                self.visual = Some((s, VisualKind::Char));
                self.cursor = edit::prev(&self.text, e);
            }
            self.want_col = None;
        }
    }

    /// visual로 고른 범위 `[s, e)`와 줄 단위인가 (줄 단위면 e는 끝 줄의 줄 끝)
    pub fn visual_range(&self) -> Option<(usize, usize, bool)> {
        let (a, kind) = self.visual?;
        let (s, e) = (a.min(self.cursor), a.max(self.cursor));
        // visual `$` 뒤(원하는 열이 줄 끝)면 커서 줄의 줄바꿈까지 고른다 (nvim과 같다)
        let to_eol = self.want_col == Some(usize::MAX) && self.cursor >= a;
        Some(match kind {
            VisualKind::Char if to_eol => {
                let le = edit::line_end(&self.text, e);
                (s, if le < self.text.len() { le + 1 } else { le }, false)
            }
            VisualKind::Char => (s, edit::next(&self.text, e).min(self.text.len()), false),
            VisualKind::Line => edit::lines_range(&self.text, edit::line_of(&self.text, s), edit::line_of(&self.text, e)),
        })
    }

    // ---- vim 동작 (로드맵 T-2) ----

    /// p의 화면 열 (탭은 tabstop 8칸, 들여쓰기·`>>` 커서가 쓴다)
    fn vcol(&self, p: usize) -> usize {
        let ls = edit::line_start(&self.text, p);
        let mut w = 0;
        for c in self.text[ls..p].chars() {
            w += if c == '\t' { edit::TABSTOP - w % edit::TABSTOP } else { crate::wrap::char_width(c) };
        }
        w
    }

    /// 줄 ls에서 화면 열 vc의 글자 (줄이 짧으면 줄 끝)
    fn pos_at_vcol(&self, ls: usize, vc: usize) -> usize {
        let le = edit::line_end(&self.text, ls);
        let mut w = 0;
        for (i, c) in self.text[ls..le].char_indices() {
            let cw = if c == '\t' { edit::TABSTOP - w % edit::TABSTOP } else { crate::wrap::char_width(c) };
            if w + cw > vc {
                return ls + i;
            }
            w += cw;
        }
        le
    }

    /// a째 줄부터 b째 줄까지 shiftwidth × times만큼 들이거나 내어 쓴다 (`>>` `<<`, nvim `shiftround` 끔). 빈 줄은 들이지 않는다
    pub fn shift_lines(&mut self, a: usize, b: usize, right: bool, times: usize) {
        let sw = self.sw() * times.max(1);
        let mut new = self.text.clone();
        for l in (a..=b).rev() {
            let ls = edit::nth_line_start(&new, l);
            let le = edit::line_end(&new, ls);
            if le == ls {
                continue;
            }
            let (w, ie) = edit::indent_of(&new, ls);
            let nw = if right { w + sw } else { w.saturating_sub(sw) };
            if nw != w {
                new.replace_range(ls..ie, &edit::indent_str(nw));
            }
        }
        if new != self.text {
            self.save();
            self.text = new;
        }
    }

    /// `r`: 커서부터 n글자를 c로 (줄에 그만큼 없으면 false). `r<CR>`는 n글자를 줄바꿈 하나로
    pub fn replace_chars(&mut self, c: char, n: usize) -> bool {
        let n = n.max(1);
        let p = self.cursor;
        let le = edit::line_end(&self.text, p);
        let mut e = p;
        for _ in 0..n {
            if e >= le {
                return false;
            }
            e = edit::next(&self.text, e);
        }
        self.save();
        if c == '\n' {
            // autoindent면 새 줄도 들여 쓰고, 커서는 들여쓰기 끝의 한 칸 앞 (nvim과 같다)
            let ind = if self.autoindent { edit::indent_str(edit::indent_of(&self.text, edit::line_start(&self.text, p)).0) } else { String::new() };
            self.text.replace_range(p..e, &format!("\n{ind}"));
            self.cursor = p + 1 + ind.len().saturating_sub(1);
        } else {
            let s: String = std::iter::repeat_n(c, n).collect();
            self.text.replace_range(p..e, &s);
            self.cursor = p + (n - 1) * c.len_utf8();
        }
        self.want_col = None;
        true
    }

    /// `~`: 커서부터 n글자의 대소문자를 바꾸고 그 뒤로 (줄 끝을 넘지 않는다). 빈 줄이면 false
    pub fn toggle_case_chars(&mut self, n: usize) -> bool {
        let p = self.cursor;
        let le = edit::line_end(&self.text, p);
        if p >= le {
            return false;
        }
        let mut e = p;
        for _ in 0..n.max(1) {
            if e >= le {
                break;
            }
            e = edit::next(&self.text, e);
        }
        let new = edit::map_case(&self.text[p..e], Operator::ToggleCase);
        if new != self.text[p..e] {
            self.save();
            self.text.replace_range(p..e, &new);
        }
        self.cursor = p + new.len();
        self.want_col = None;
        self.clamp_normal();
        true
    }

    /// `J` `gJ`: 지금 줄부터 n줄(2 이상)을 잇는다. 끝 줄이면 false
    pub fn join(&mut self, n: usize, spaces: bool) -> bool {
        let l = edit::line_of(&self.text, self.cursor);
        self.join_from(l, n, spaces)
    }

    fn join_from(&mut self, l: usize, n: usize, spaces: bool) -> bool {
        let Some((t, c)) = edit::join_lines(&self.text, l, n, spaces) else { return false };
        self.save();
        self.text = t;
        self.cursor = c.min(self.text.len());
        self.want_col = None;
        self.clamp_normal();
        true
    }

    /// `Ctrl+a` `Ctrl+x`: 커서나 그 뒤의 첫 숫자에 delta (같은 줄). 커서는 숫자의 끝 글자로. 숫자가 없으면 false
    pub fn add_number(&mut self, delta: i128) -> bool {
        let ls = edit::line_start(&self.text, self.cursor);
        let Some((t, _, last)) = edit::add_number(&self.text, ls, self.cursor, None, delta) else { return false };
        self.save();
        self.text = t;
        self.cursor = last;
        self.want_col = None;
        true
    }

    /// visual `Ctrl+a` `Ctrl+x` (`seq`면 `g Ctrl+a`: 줄마다 delta, 2×delta, …): 고른 곳의 줄마다 첫 숫자. 커서는 고른 곳 처음
    pub fn visual_add(&mut self, delta: i128, seq: bool) -> bool {
        let Some((s, e, linewise)) = self.visual_range() else { return false };
        let (a, b) = (edit::line_of(&self.text, s), edit::line_of(&self.text, if linewise { e } else { e.saturating_sub(1).max(s) }));
        self.end_visual();
        let mut t = self.text.clone();
        let mut k = 0i128;
        for l in a..=b {
            let ls = edit::nth_line_start(&t, l);
            let le = edit::line_end(&t, ls);
            let from = if l == a && !linewise { s.max(ls) } else { ls };
            // 고른 곳의 끝 (글자 단위 끝 줄은 고른 끝까지). 앞 줄을 고치면 위치가 바뀌니 끝 줄은 원래 글로 센다
            let limit = if l == b && !linewise { ls + (e - edit::nth_line_start(&self.text, l)) } else { le };
            let d = if seq { delta * (k + 1) } else { delta };
            if let Some((nt, _, _)) = edit::add_number(&t, ls, from.min(le), Some(limit.min(le)), d) {
                t = nt;
                k += 1;
            }
        }
        if k == 0 {
            return false;
        }
        self.save();
        self.text = t;
        self.cursor = edit::clamp_normal(&self.text, s);
        self.want_col = None;
        true
    }

    /// visual `r`: 고른 글자(줄바꿈 빼고)를 모두 c로. 커서는 고른 곳 처음
    pub fn visual_replace(&mut self, c: char) -> bool {
        let Some((s, e, _)) = self.visual_range() else { return false };
        self.end_visual();
        // 글자 모음마다 하나 (검토 R5: NFD 한글·ZWJ 그림 글자를 코드 포인트마다 바꿨다)
        use unicode_segmentation::UnicodeSegmentation;
        let new: String = self.text[s..e].graphemes(true).map(|g| if g == "\n" { '\n' } else { c }).collect();
        self.save();
        self.text.replace_range(s..e, &new);
        self.cursor = edit::clamp_normal(&self.text, s);
        self.want_col = None;
        true
    }

    /// visual `J` `gJ`: 고른 줄을 잇는다 (한 줄만 골랐으면 다음 줄과)
    pub fn visual_join(&mut self, spaces: bool) -> bool {
        let Some((s, e, linewise)) = self.visual_range() else { return false };
        let a = edit::line_of(&self.text, s);
        let b = edit::line_of(&self.text, if linewise { e } else { e.saturating_sub(1).max(s) });
        self.end_visual();
        self.join_from(a, (b - a + 1).max(2), spaces)
    }

    /// visual `p` `P`: 고른 곳을 레지스터로 바꾼다. 지운 글을 돌려준다 (`p`면 레지스터로 간다)
    pub fn visual_paste(&mut self, reg: &Register) -> Option<Register> {
        let (s, e, linewise) = self.visual_range()?;
        self.end_visual();
        let old = Register { text: if linewise { format!("{}\n", &self.text[s..e]) } else { self.text[s..e].to_string() }, linewise };
        self.save();
        let body = reg.text.strip_suffix('\n').filter(|_| reg.linewise).unwrap_or(&reg.text).to_string();
        match (linewise, reg.linewise) {
            (false, true) => {
                self.text.replace_range(s..e, &format!("\n{body}\n"));
                self.cursor = s + 1;
            }
            (true, _) => {
                self.text.replace_range(s..e, &body);
                self.cursor = edit::first_nonblank(&self.text, s);
            }
            (false, false) => {
                self.text.replace_range(s..e, &body);
                self.cursor = if body.is_empty() || body.contains('\n') { s } else { edit::prev(&self.text, s + body.len()) };
            }
        }
        self.want_col = None;
        self.clamp_normal();
        Some(old)
    }

    /// `s`: 커서부터 n글자(줄 끝까지)를 지운다 (INSERT로 가기 전). 지운 글
    pub fn substitute(&mut self, n: usize) -> Option<Register> {
        let p = self.cursor;
        let le = edit::line_end(&self.text, p);
        let mut e = p;
        for _ in 0..n.max(1) {
            if e >= le {
                break;
            }
            e = edit::next(&self.text, e);
        }
        self.save();
        self.insert_saved = true;
        if e == p {
            return None;
        }
        let reg = Register { text: self.text[p..e].to_string(), linewise: false };
        self.text.replace_range(p..e, "");
        Some(reg)
    }

    /// `gI`: 줄 처음(0열)으로
    pub fn col1_pos(&mut self) {
        self.cursor = edit::line_start(&self.text, self.cursor);
    }

    // ---- INSERT 키 (nvim) ----

    /// INSERT `Ctrl+w`: 앞 공백과 단어 하나 (nvim 단어 갈래). 줄 처음이면 앞 줄과 잇는다. 입력을 시작한 곳에서 한 번 멈춘다
    /// 바꿔 쓰기의 BS 한 번: 덮은 글자를 되살린다. 이번에 친 것보다 앞이면 지우지 않고 왼쪽으로만 (nvim과 같다)
    fn replace_bs(&mut self) {
        let Some(stack) = &mut self.replacing else { return };
        if self.cursor == 0 {
            return;
        }
        let p = edit::prev(&self.text, self.cursor);
        match stack.pop() {
            Some(orig) => {
                self.text.replace_range(p..self.cursor, orig.as_deref().unwrap_or(""));
                self.cursor = p;
            }
            None => self.cursor = p,
        }
    }

    /// INSERT `Ctrl+w` `Ctrl+u`가 `[q, 커서)`를 지운다. 바꿔 쓰기면 BS처럼 덮은 글자를 되살리며 q까지 (검토 R4: 덮은 글을 잃었다)
    fn remove_back(&mut self, q: usize) {
        if self.replacing.is_some() {
            while self.cursor > q {
                self.replace_bs();
            }
        } else {
            self.text.replace_range(q..self.cursor, "");
            self.cursor = q;
        }
        self.fix_ins_start();
    }

    pub fn delete_word_nvim(&mut self) {
        self.log(InsKey::WordBack);
        self.ai_line = None;
        let p = self.cursor;
        let ls = edit::line_start(&self.text, p);
        if p == ls {
            if p > 0 {
                self.text.remove(p - 1);
                self.cursor = p - 1;
                self.fix_ins_start();
            }
            return;
        }
        let mut q = p;
        while q > ls && edit::is_space(edit::char_at(&self.text, edit::prev(&self.text, q)).unwrap_or('x')) {
            q = edit::prev(&self.text, q);
        }
        if q > ls {
            let k = edit::word_class(edit::char_at(&self.text, edit::prev(&self.text, q)).unwrap_or(' '));
            while q > ls && edit::word_class(edit::char_at(&self.text, edit::prev(&self.text, q)).unwrap_or(' ')) == k {
                q = edit::prev(&self.text, q);
            }
        }
        if let Some(st) = self.ins_start.filter(|st| *st > q && *st < p && self.text.is_char_boundary(*st)) {
            q = st;
        }
        self.remove_back(q);
    }

    /// INSERT `Ctrl+u`: 이번에 친 글 → 들여쓰기 뒤 → 줄 처음 차례로 지운다 (nvim과 같다)
    pub fn delete_line_back(&mut self) {
        self.log(InsKey::LineBack);
        self.ai_line = None;
        let p = self.cursor;
        let ls = edit::line_start(&self.text, p);
        if p == ls {
            if p > 0 {
                self.text.remove(p - 1);
                self.cursor = p - 1;
                self.fix_ins_start();
            }
            return;
        }
        let fnb = edit::first_nonblank(&self.text, ls);
        let q = match self.ins_start.filter(|st| *st > ls && *st < p && self.text.is_char_boundary(*st)) {
            Some(st) => st,
            None if p > fnb => fnb,
            None => ls,
        };
        self.remove_back(q);
    }

    /// INSERT `Ctrl+t` `Ctrl+d`: 이 줄 들여쓰기를 shiftwidth 배수로 하나 더·덜. 커서는 글을 따라간다
    pub fn indent_line(&mut self, right: bool) {
        self.log(if right { InsKey::Indent } else { InsKey::Dedent });
        let ls = edit::line_start(&self.text, self.cursor);
        let (w, ie) = edit::indent_of(&self.text, ls);
        let sw = self.sw();
        let nw = if right {
            (w / sw + 1) * sw
        } else if w == 0 {
            return;
        } else {
            (w - 1) / sw * sw
        };
        let ind = edit::indent_str(nw);
        let old = ie - ls;
        self.text.replace_range(ls..ie, &ind);
        let shift = |p: usize| if p >= ie { p - old + ind.len() } else { ls + ind.len().min(p.saturating_sub(ls)) };
        self.cursor = shift(self.cursor);
        self.ins_start = self.ins_start.map(|st| if st >= ls { shift(st) } else { st });
        self.fix_ins_start();
    }

    /// INSERT `Ctrl+y`: 윗줄 같은 화면 열의 글자를 넣는다
    pub fn char_above(&mut self) {
        let ls = edit::line_start(&self.text, self.cursor);
        if ls == 0 {
            return;
        }
        let pl = edit::line_start(&self.text, ls - 1);
        let col = str_width(&self.text[ls..self.cursor]);
        let q = edit::pos_at_col(&self.text, pl, col);
        if q < ls - 1 {
            if let Some(c) = edit::char_at(&self.text, q) {
                self.text.insert(self.cursor, c);
                self.cursor += c.len_utf8();
                self.ai_line = None;
            }
        }
        self.log(InsKey::CharAbove);
    }

    /// INSERT에서 친 것을 다시 친다 (`.` 되풀이, 숫자 붙은 INSERT)
    pub fn replay(&mut self, keys: &[InsKey]) {
        for k in keys {
            match k {
                InsKey::Char(c) => self.insert_char(*c),
                InsKey::Str(s) => self.insert_str(s),
                InsKey::Newline => self.newline(),
                InsKey::Backspace => self.backspace(),
                InsKey::Delete => self.delete(),
                InsKey::WordBack => self.delete_word_nvim(),
                InsKey::LineBack => self.delete_line_back(),
                InsKey::Indent => self.indent_line(true),
                InsKey::Dedent => self.indent_line(false),
                InsKey::CharAbove => self.char_above(),
                InsKey::Replace { back, fwd, with } => {
                    let mut s = self.cursor;
                    for _ in 0..*back {
                        s = edit::prev(&self.text, s);
                    }
                    let mut e = self.cursor;
                    for _ in 0..*fwd {
                        e = edit::next(&self.text, e);
                    }
                    self.text.replace_range(s..e, with);
                    self.cursor = s + with.len();
                    self.log(k.clone());
                }
            }
        }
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
        let push = |lines: &mut Vec<MarkedLine>, g: &str, mark: Mark| {
            let line = lines.last_mut().expect("줄이 있다");
            match line.last_mut() {
                Some((s, m)) if *m == mark => s.push_str(g),
                _ => line.push((g.to_string(), mark)),
            }
        };
        let mut col = 0usize;
        let mut cur = (0, 0);
        use unicode_segmentation::UnicodeSegmentation;
        for (i, g) in self.text.grapheme_indices(true) {
            if g == "\n" {
                if i == self.cursor {
                    cur = (lines.len() - 1, col);
                }
                if marked(i) == Mark::Visual && col < width {
                    push(&mut lines, " ", Mark::Visual);
                }
                lines.push(vec![]);
                col = 0;
                continue;
            }
            let cw = crate::wrap::cluster_width(g);
            if col + cw > width {
                lines.push(vec![]);
                col = 0;
            }
            if i == self.cursor {
                cur = (lines.len() - 1, col);
            }
            push(&mut lines, g, marked(i));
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

/// visual에서 줄 끝 너머 한 칸에 설 수 있는 이동 (nvim: 세로 이동·`|`는 coladvance의 one_more, `l`은 PAST_LINE, `$`, 글 끝의 `w`)
fn one_more(m: Motion) -> bool {
    matches!(
        m,
        Motion::Right
            | Motion::Up
            | Motion::Down
            | Motion::ScreenUp
            | Motion::ScreenDown
            | Motion::FirstLine
            | Motion::LastLine
            | Motion::GotoLine(_)
            | Motion::Column
            | Motion::LineEnd
            | Motion::WordNext
            | Motion::BigWordNext
    )
}

fn nth_char(text: &str, start: usize, end: usize, n: usize) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    text[start..end].grapheme_indices(true).nth(n).map(|(i, _)| start + i).unwrap_or(end)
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
