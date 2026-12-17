//! 입력창: 여러 줄, 커서, 한글(넓은 글자).
//! 한글 조합 중인 글자는 터미널(입력기)이 커서 자리에 그린다. 그래서 커서 위치를 화면 칸 단위로 정확히 낸다.
//! vim식 편집(이동·연산자·붙이기·실행 취소·visual)은 edit.rs의 순수 함수를 이 버퍼에 쓴다.
//! 실행 취소 단위: normal의 편집 명령 하나, INSERT 하나(들어가서 나올 때까지). 보내면 기록을 비운다

use crate::block::{self, Block};
use crate::edit::{self, Motion, Operator, Register, TextObj, VisualKind};
use crate::undotree::{Step, UndoTree};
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
    /// 막 복사한 곳 (잠깐)
    Yank,
    /// flash.nvim식 찾기 (flash.rs): 흐리게, 맞는 곳, 다음 맞는 곳, 이름표 (이름표 자리는 글자 대신 이름표 글자가 들어 있다)
    FlashBackdrop,
    FlashMatch,
    FlashCurrent,
    FlashLabel,
}

/// 화면 한 줄: (글, 칠하는 까닭) 조각들
pub type MarkedLine = Vec<(String, Mark)>;

/// 막 복사한 곳의 모양 (잠깐 칠한다): 글 범위 `[s, e)`, 블록 visual로 복사했으면 그 블록 (nvim highlight-on-yank처럼 블록 모양으로)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flash {
    Range(usize, usize),
    Block(Block),
}

/// INSERT 하나에서 친 것 (`.` 되풀이가 다시 친다). 커서를 옮기면 그 뒤에 친 것만 남는다 (nvim과 같다)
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
    /// 그때 붙어 있던 그림 (실행 취소 나무에 글과 같이 적는다)
    images: crate::undotree::Images,
}

/// 지난 고르기 (`gv`): 시작 자리, 커서 (줄, 줄 안 바이트), 종류, `$`로 줄 끝까지였나
type LastVisual = ((usize, usize), (usize, usize), VisualKind, bool);

/// 블록 `I` `A` `c`가 INSERT에서 나올 때 쓸 것 (nvim op_insert·op_change의 지역 변수)
#[derive(Debug, Clone)]
struct BlockIns {
    b: Block,
    kind: BlockInsKind,
    /// 첫 줄에서 블록 글의 처음·길이와, 친 글을 뺀 줄 길이 (nvim pre_textlen)
    textcol: usize,
    textlen: usize,
    pre_textlen: isize,
    /// 다 넣은 뒤 커서 (첫 줄 안 바이트, nvim oap->start.col)
    start_col: usize,
    /// `c`: 지운 뒤 첫 줄의 들여쓰기 (자동 들여쓰기가 바꾸면 맞춘다)
    pre_indent: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum BlockInsKind {
    Insert,
    Append,
    Change,
}

#[derive(Debug, Default, Clone)]
pub struct TextInput {
    text: String,
    /// 바이트 위치 (항상 글자 경계)
    cursor: usize,
    /// 세로 이동(j k gg G)이 지킬 화면 열. None이면 지금 커서의 열 (`$` 뒤에는 usize::MAX)
    want_col: Option<usize>,
    /// `want_col`이 화면 줄 이동(숫자 없는 `j` `k`·`gj` `gk`)이 남긴 그린 칸 단위인가. 아니면 글 줄 단위(`col_of`: 탭은 tabstop까지).
    /// 다른 단위의 이동이 받으면 지금 줄에서 그 단위로 바꿔 센다 (`edit::screen_to_col`·`edit::col_to_screen`)
    want_screen: bool,
    /// 실행 취소 나무 (`u` `Ctrl+r` `g-` `g+`)
    undo: UndoTree,
    /// 시작한 바꾸기의 커서 (줄, 줄 안 바이트). 바뀐 글은 다음 `sync_undo`가 새 상태로 남긴다
    undo_pending: Option<(usize, usize)>,
    /// 연산자 하나 동안: 다음 `save`가 시작 커서로 남길 자리 (nvim의 연산자 시작 자리가 커서와 다를 때. 커서는 옮기지 않는다)
    undo_at: Option<usize>,
    /// 지금 고르기는 `.`가 되풀이하려고 커서에서 고른 넓이다 (nvim redo_VIsual: visual 모드가 아니라 줄 단위여도 연산자 시작 자리가
    /// 줄 처음으로 가지 않고 커서 그대로)
    visual_redo: bool,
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
    /// 지난 visual 고르기 (`gv`): 시작 자리, 커서 (줄, 줄 안 바이트: nvim b_visual처럼 줄·열로 둔다), 종류, `$`로 줄 끝까지였나
    last_visual: Option<LastVisual>,
    /// `.` 되풀이가 정한 블록 (nvim redo_VIsual: 커서에서 같은 줄 수·열 수. 고르기가 끝나면 지운다)
    forced_block: Option<Block>,
    /// 블록 `I` `A` `c`: INSERT에서 나올 때 첫 줄에 친 글을 아래 줄들에 넣는다
    block_ins: Option<BlockIns>,
    /// 보내서 비울 때마다 하나씩 (입력창 마크가 새 글로 안다, inmarks.rs)
    generation: u64,
    /// 마크에 넘길 것 (UiState가 키 하나 뒤에 꺼낸다): 복사한 곳 `[s, e)`, INSERT에서 나온 자리, 끝낸 고르기
    yank_range: Option<(usize, usize)>,
    /// 블록으로 복사했으면 그 블록 (`yank_range`는 마크 `'[ ']`용 글 범위라 블록 밖 글자도 든다)
    yank_block: Option<Block>,
    pasted: Option<(usize, usize)>,
    insert_exit: Option<usize>,
    visual_end: Option<(usize, usize, bool)>,
    /// 바꿔 쓰기 모드 (`R`): 친 글자마다 덮은 글자 (줄 끝 뒤에 더한 것이면 None). BS가 되살린다
    replacing: Option<Vec<Option<String>>>,
    /// 다음 `end_insert`는 커서를 왼쪽으로 옮기지 않는다 (INSERT `Ctrl+o`)
    keep_cursor: bool,
    /// 붙인 그림 (attach.rs, 자리 글 `[Image #N]`). 자리 글을 지워도 남는다 (되돌리면 다시 보낸다): 보낼 때 글에 남은 것만 간다.
    /// 실행 취소 나무의 상태마다 같이 적어, 글을 통째로 바꾼 것(`input.set`·되감기, [`TextInput::replace_all`])을 되돌리면 그 앞 그림이 돌아온다.
    /// 비우면(보낸 뒤) 같이 비운다
    images: Vec<std::sync::Arc<crate::attach::InputImage>>,
}

impl TextInput {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// 붙인 그림의 다음 번호 (1부터, 이 입력에서 다시 쓰지 않는다)
    pub fn next_image(&self) -> u32 {
        self.images.iter().map(|i| i.n).max().unwrap_or(0) + 1
    }

    /// 그림을 붙인다 (자리 글은 부르는 쪽이 넣는다: 모드마다 넣는 길이 다르다). 같은 번호의 그림이 있으면 바꾼다 (되감은 글의 그림을
    /// 되돌릴 때: 자리 글을 지워 글이 빈 입력창에도 앞에 붙인 그림이 남아 있을 수 있다)
    pub fn add_image(&mut self, img: crate::attach::InputImage) {
        self.images.retain(|i| i.n != img.n);
        self.images.push(std::sync::Arc::new(img));
    }

    /// 붙인 그림을 통째로 바꾼다. 실행 취소 기록은 다음에 적을 때 든다: 놓기 전의 새 입력(보낸 글 불러오기)에 쓴다. 입력창의 글과 같이 바꾸려면
    /// [`TextInput::replace_all`]
    pub fn set_images(&mut self, images: Vec<crate::attach::InputImage>) {
        self.images = images.into_iter().map(std::sync::Arc::new).collect();
    }

    /// 이 글과 같이 보낼 그림 (글에 자리 글이 남은 것, 처음 나온 차례)
    pub fn images_for(&self, text: &str) -> Vec<std::sync::Arc<crate::attach::InputImage>> {
        crate::attach::for_text(&self.images, text).into_iter().cloned().collect()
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

    /// 마크 이벤트와 같이 꺼낸다: 막 블록으로 복사했으면 그 블록 (복사한 곳 칠하기)
    pub fn take_yank_block(&mut self) -> Option<Block> {
        self.yank_block.take()
    }

    /// 들여쓰기 옵션 (autoindent, shiftwidth)
    pub fn indent_opts(&self) -> (bool, usize) {
        (self.autoindent, self.shiftwidth)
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
        // 바꿔 쓰기: 커서를 옮기면 그 앞에 덮은 글자는 BS로 되살리지 않는다 (nvim과 같다)
        if let Some(st) = &mut self.replacing {
            st.clear();
        }
        if let Some(r) = &mut self.rec {
            r.clear();
            self.moved = true;
            self.ins_start = Some(self.cursor);
            // 실행 취소도 여기서 나눈다 (nvim: INSERT의 화살표는 새 바꾸기를 시작한다)
            self.break_undo();
        }
    }

    /// INSERT에서 실행 취소를 여기서 끊는다: 지금까지 친 것이 한 번, 다음 바꾸기는 지금 커서에서 시작한다 (nvim INSERT `Ctrl+g u`).
    /// INSERT 밖이면 아무것도 하지 않는다
    pub fn break_undo(&mut self) {
        if self.rec.is_none() {
            return;
        }
        let changed = match &self.insert_snap {
            Some(s) => s.text != self.text || !same_images(&s.images, &self.images),
            None => true,
        };
        if changed {
            match self.insert_snap.take() {
                Some(s) => self.commit_from(s),
                // cc·o·C처럼 INSERT 전에 기록을 시작한 바꾸기는 여기서 끝난다
                None => self.sync_undo(),
            }
            self.insert_snap = Some(self.snap());
        } else {
            self.follow_insert_snap();
        }
    }

    /// INSERT에서 옮겼고 그 뒤로 아직 글을 바꾸지 않았다: 다음 바꾸기는 여기서 시작한다
    /// (nvim은 실행 취소가 끊긴 뒤 처음 글을 바꿀 때의 커서를 남긴다)
    fn follow_insert_snap(&mut self) {
        if let Some(s) = &mut self.insert_snap {
            if s.text == self.text && same_images(&s.images, &self.images) {
                s.cursor = self.cursor;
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
            self.set_want(None);
        } else if r != cur {
            let want = self.col_want();
            self.cursor = if ls == edit::line_start(&self.text, self.cursor) { rows[r] } else { edit::pos_at_col(&self.text, ls, want) };
            self.set_want(Some(want));
        }
        if normal && self.visual.is_some() {
            // visual은 줄 끝 너머 한 칸에 설 수 있다 (nvim one_more)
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

    /// 화면 줄 폭 (0이면 글 줄)
    pub fn wrap_width(&self) -> usize {
        self.wrap_width
    }

    /// 세로 이동이 지킬 화면 열 (INSERT `Ctrl+o`가 돌아올 자리를 정한다)
    pub fn want(&self) -> usize {
        self.col_want()
    }

    /// 커서를 옮기고 세로 이동이 지킬 열을 정한다
    pub fn set_cursor_want(&mut self, p: usize, want: usize) {
        self.cursor = p.min(self.text.len());
        self.set_want(Some(want));
    }

    /// 커서를 옮긴다 (글자 경계여야 한다). 세로 이동의 열은 잊는다
    pub fn set_cursor(&mut self, p: usize) {
        self.cursor = p.min(self.text.len());
        self.set_want(None);
    }

    /// 마우스로 누른 자리로 커서 (mouse.rs). normal이면 줄 끝 너머에 두지 않고, INSERT면 화살표로 옮길 때처럼 실행 취소·되풀이를 나눈다
    pub fn click_to(&mut self, p: usize, normal: bool) {
        self.set_cursor(edit::snap(&self.text, p.min(self.text.len())));
        if normal && self.visual.is_none() {
            self.clamp_normal();
        } else if !normal {
            self.log_move();
        }
    }

    /// 고르기를 이 두 자리로 (마우스로 끌어 고를 때: 시작 자리 `anchor`, 커서 `cursor`)
    pub fn set_visual(&mut self, anchor: usize, cursor: usize, kind: VisualKind) {
        let len = self.text.len();
        self.visual = Some((edit::snap(&self.text, anchor.min(len)), kind));
        self.cursor = edit::snap(&self.text, cursor.min(len));
        self.set_want(None);
    }

    /// 화면 줄 `row`(폭 `width`로 감은 줄, 0부터)의 화면 열 `col`을 덮는 글자 자리 (마우스, mouse.rs). 줄이 짧으면 그 줄 끝
    /// (글 줄 끝이면 줄바꿈 자리, 감긴 줄이면 그 줄 마지막 글자), 글 아래면 글 끝
    pub fn pos_at_screen(&self, row: usize, col: usize, width: usize) -> usize {
        use unicode_segmentation::UnicodeSegmentation;
        let width = width.max(2);
        let (mut line, mut c) = (0usize, 0usize);
        let mut last: Option<usize> = None;
        for (i, g) in self.text.grapheme_indices(true) {
            if g == "\n" {
                if line == row {
                    return i;
                }
                line += 1;
                c = 0;
                last = None;
                continue;
            }
            let cw = crate::wrap::cluster_width(g);
            if edit::wraps_before(c, cw, width) {
                if line == row {
                    return last.unwrap_or(i);
                }
                line += 1;
                c = 0;
            }
            if line == row && col < c + cw.max(1) {
                return i;
            }
            last = Some(i);
            c += cw;
        }
        self.text.len()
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

    /// 앞·다음 글자 모음 자리 (BS·Del·←→)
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

    // ---- vim식 편집 ----

    fn snap(&self) -> Snap {
        Snap { text: self.text.clone(), cursor: self.cursor, images: self.images.clone() }
    }

    /// 바꾸기를 시작한다 (normal의 편집 명령): 앞 바꾸기를 끝내고, 지금 커서가 이 바꾸기의 시작 커서다
    fn save(&mut self) {
        // INSERT 안이면 지금까지 친 것을 먼저 한 번으로 끊는다 (INSERT가 남길 기록이 이 바꾸기를 넘어가지 않게)
        if let Some(s) = self.insert_snap.take() {
            self.commit_from(s);
            self.insert_snap = Some(self.snap());
        }
        self.sync_undo();
        let at = self.undo_at.take().unwrap_or(self.cursor).min(self.text.len());
        self.undo_pending = Some(self.line_col(at));
    }

    /// 연산자를 하되 실행 취소 기록은 `at`에서 시작한 것으로 (줄 단위 지우기: 되돌리면 그리로)
    fn operate_from(&mut self, at: usize, op: Operator, s: usize, e: usize, linewise: bool) -> (Option<Register>, bool) {
        self.undo_at = Some(at);
        let r = self.operate(op, s, e, linewise);
        self.undo_at = None;
        r
    }

    /// 시작한 바꾸기를 끝낸다: 글이 바뀌었으면 실행 취소 나무에 새 상태. 시작하지 않고 바뀐 글은 지금 상태에 든다
    /// (그 앞 바꾸기와 같이 되돌린다)
    fn sync_undo(&mut self) {
        let pending = self.undo_pending.take();
        // 글이 같아도 그림이 다르면 새 상태 (같은 글을 다른 그림으로 통째로 바꿨다)
        if self.text == self.undo.text() && same_images(&self.images, self.undo.images()) {
            return;
        }
        match pending {
            Some(c) => self.undo.push(self.text.clone(), c),
            None => self.undo.absorb(&self.text),
        }
        self.undo.set_images(self.images.clone());
    }

    /// `before`에서 지금 글까지가 실행 취소 한 번이다 (INSERT에서 나올 때, INSERT 화살표로 나눌 때)
    fn commit_from(&mut self, before: Snap) {
        if before.text != self.undo.text() || !same_images(&before.images, self.undo.images()) {
            // before 전에 시작한 바꾸기 (없으면 기록 없이 바뀐 글)
            match self.undo_pending.take() {
                Some(c) => self.undo.push(before.text.clone(), c),
                None => self.undo.absorb(&before.text),
            }
            self.undo.set_images(before.images.clone());
        }
        let ls = edit::line_start(&before.text, before.cursor.min(before.text.len()));
        self.undo_pending = Some((edit::line_of(&before.text, ls), before.cursor.min(before.text.len()) - ls));
        self.sync_undo();
    }

    /// normal 모드 커서로 맞춘다 (줄 끝 '\n' 자리에 있지 않게)
    pub fn clamp_normal(&mut self) {
        self.cursor = edit::clamp_normal(&self.text, self.cursor);
    }

    /// 세로 이동이 지킬 열 (nvim curswant = 커서의 virtcol). normal에서 탭 위면 탭의 끝 열 (nvim getvcol: 커서를 탭 끝에 그린다.
    /// visual에서 시작 자리보다 앞이면 처음 열).
    /// 세로 이동이 지킬 열을 정한다 (글 줄 단위, `usize::MAX`는 `$`)
    fn set_want(&mut self, w: Option<usize>) {
        self.want_col = w;
        self.want_screen = false;
    }

    /// 지킬 열을 글 줄 단위로 (화면 줄 이동이 남긴 그린 칸이면 지금 줄에서 바꿔 센다)
    fn want_text(&self) -> Option<usize> {
        match self.want_col {
            Some(w) if self.want_screen && w != usize::MAX => Some(edit::screen_to_col(&self.text, self.cursor, w, self.wrap_width)),
            w => w,
        }
    }

    fn col_want(&self) -> usize {
        self.want_text().unwrap_or_else(|| {
            let c = edit::col_of(&self.text, self.cursor);
            let before_anchor = self.visual.is_some_and(|(a, _)| self.cursor < a);
            if self.rec.is_none() && !before_anchor && edit::char_at(&self.text, self.cursor) == Some('\t') {
                c + edit::width_at(c, "\t") - 1
            } else {
                c
            }
        })
    }

    /// INSERT에 들어간다: 나올 때 글이 바뀌었으면 들어오기 전 모습이 실행 취소 한 번이 된다
    pub fn begin_insert(&mut self) {
        self.insert_snap = if self.insert_saved { None } else { Some(self.snap()) };
        self.insert_saved = false;
        self.set_want(None);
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
        let exit = self.line_col(self.cursor);
        if !std::mem::take(&mut self.keep_cursor) && self.cursor > edit::line_start(&self.text, self.cursor) {
            self.cursor = edit::prev(&self.text, self.cursor);
        }
        // 블록 `I` `A` `c`: 첫 줄에 친 글을 아래 줄들에 (실행 취소 한 번에 든다). nvim처럼 Esc의 왼쪽 이동 뒤에 하고,
        // 커서·`'^`는 (줄, 열)로 지킨다 (`c` 안에서 줄을 바꾸면 아래 줄에 넣은 글만큼 밀려 글자 가운데에서 패닉했다)
        let cur = self.line_col(self.cursor);
        let block_cursor = self.finish_block_insert();
        self.insert_exit = Some(self.at(exit.0, exit.1));
        self.cursor = block_cursor.map(|p| edit::snap(&self.text, p.min(self.text.len()))).unwrap_or_else(|| self.at(cur.0, cur.1));
        if let Some(s) = self.insert_snap.take() {
            self.commit_from(s);
        }
        self.clamp_normal();
    }

    /// 이동 (`normal`이면 줄 끝을 넘지 않게 맞춘다)
    pub fn motion(&mut self, m: Motion, count: Option<usize>, normal: bool) {
        self.motion_inner(m, count, normal);
        if !normal {
            // log_move는 옮기기 전에 불렀다: 옮긴 자리로
            self.follow_insert_snap();
        }
    }

    fn motion_inner(&mut self, m: Motion, count: Option<usize>, normal: bool) {
        let screen = matches!(m, Motion::ScreenDown | Motion::ScreenUp) && self.wrap_width > 0;
        // 화면 줄 이동의 지킬 열이 비었으면 그린 화면 열 (그린 화면 줄을 이어 센다: 줄 끝에 들어가지 않아 다음 화면 줄로 간 넓은 글자 앞
        // 빈칸도 센다, 탭은 그린 대로 한 칸. 이동은 그려진 줄을 따른다: 한 화면 줄인 탭 줄도)
        let want = match (screen, self.want_col) {
            (true, None) => edit::screen_vcol(&self.text, self.cursor, self.wrap_width),
            // 글 줄 이동(숫자 붙은 `j` `k` 등)이 남긴 열은 지금 줄에서 그린 칸으로 바꿔 센다
            (true, Some(w)) if !self.want_screen && w != usize::MAX => edit::col_to_screen(&self.text, self.cursor, w, self.wrap_width),
            (true, Some(w)) => w,
            _ => self.col_want(),
        };
        // `gj` `gk`는 지킬 열을 화면 줄 폭만큼 옮겨 둔다 (nvim nv_screengo: 다음 `gj`·`j`가 그 열을 쓴다)
        let go = screen.then(|| edit::screen_go(&self.text, self.cursor, m == Motion::ScreenDown, count.unwrap_or(1).max(1), want, self.wrap_width)).flatten();
        let moved = if screen { go.map(|(q, _)| q) } else { edit::motion(&self.text, self.cursor, m, count, want, self.wrap_width) };
        // INSERT의 ← →는 줄 안에서만 (porchr-nvim, nvim 기본 whichwrap=b,s). 못 가면(줄 끝·처음) 아무것도 하지 않는다: 실행 취소도 끊지 않는다
        // (nvim ins_left·ins_right는 못 가면 start_arrow를 부르지 않는다)
        if !normal && moved.is_none() && matches!(m, Motion::Left | Motion::Right) {
            return;
        }
        if !normal {
            self.log_move();
        }
        if !normal && m == Motion::BufferStart {
            self.cursor = 0;
            self.set_want(None);
            return;
        }
        if let Some(q) = moved {
            self.cursor = q;
            self.want_col = match m {
                Motion::LineEnd => Some(usize::MAX),
                m if m.vertical() => Some(want),
                _ if screen => go.map(|(_, w)| w),
                _ => None,
            };
            // 화면 줄 이동이 남긴 열은 그린 칸 단위 (`$`는 단위가 없다)
            self.want_screen = screen && self.want_col.is_some_and(|w| w != usize::MAX);
        }
        let visual = normal && self.visual.is_some();
        // visual에서 못 간 이동 (nvim과 같다): `f` `t` `;` `,` `l`은 줄 끝 너머 한 칸에 그대로,
        // 앞으로 가는 단어 이동은 글 끝(너머 한 칸)으로 가고 지킬 열(`$`)은 잊는다. 그 밖은 전처럼 끝 글자로
        if visual && moved.is_none() {
            match m {
                Motion::Find(_) | Motion::RepeatFind | Motion::RepeatFindBack | Motion::Right => return,
                Motion::WordNext | Motion::BigWordNext | Motion::WordEnd | Motion::BigWordEnd => {
                    self.cursor = self.text.len();
                    self.set_want(None);
                    return;
                }
                _ => {}
            }
        }
        if visual && one_more(m) {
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
            Some((s, e, linewise)) => {
                // 여러 줄 줄 단위 이동 (cj ck cG dk d-): 연산자 시작 자리는 첫 줄의 커서, 커서가 첫 줄이 아니면 이동이 간 자리
                if linewise && edit::line_of(&self.text, s) != edit::line_of(&self.text, e) {
                    let first = edit::line_of(&self.text, self.cursor) == edit::line_of(&self.text, s);
                    let at = if first {
                        self.cursor
                    } else {
                        let want = self.col_want();
                        let p = edit::motion(&self.text, self.cursor, m, count, want, self.wrap_width)
                            .filter(|p| edit::line_of(&self.text, *p) == edit::line_of(&self.text, s))
                            .unwrap_or_else(|| edit::pos_at_col(&self.text, s, want));
                        edit::clamp_normal(&self.text, p)
                    };
                    match op {
                        Operator::Change => self.change_lines_start(s, e, at - edit::line_start(&self.text, at), true),
                        Operator::Delete if !first => return self.operate_from(at, op, s, e, linewise),
                        // yj yk gUj gUk: 커서는 연산자 시작 자리로 (실행 취소도 거기서), >j >k: 실행 취소가 거기로
                        Operator::Yank => return self.operate_at(at, op, s, e),
                        op if op.maps_case() => return self.operate_at(at, op, s, e),
                        Operator::ShiftLeft | Operator::ShiftRight => return self.operate_from(at, op, s, e, linewise),
                        _ => {}
                    }
                }
                self.operate(op, s, e, linewise)
            }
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
        self.set_want(None);
        self.visual_redo = false;
    }

    /// `.`가 되풀이할 고르기 (커서 s에서 e까지): 줄 단위 연산자도 s에서 시작한다 (`visual_redo`)
    pub fn select_span_redo(&mut self, s: usize, e: usize, kind: VisualKind) {
        self.select_span_kind(s, e, kind);
        self.visual_redo = true;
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
            Some((s, e, linewise)) => {
                // 줄 단위 텍스트 객체(`cip` `dap` `ci{`의 줄 사이)는 visual처럼 줄 처음에서 바꾸기를 시작한다 (nvim)
                if linewise && op == Operator::Change {
                    self.change_lines_start(s, e, 0, false);
                } else if linewise && op == Operator::Delete {
                    return self.operate_from(s, op, s, e, linewise);
                } else if linewise {
                    // yip yap: 커서는 고른 곳 처음 (nvim은 텍스트 객체가 정한 시작 자리에서 연산한다)
                    return self.operate_at(s, op, s, e);
                }
                self.operate(op, s, e, linewise)
            }
            None => (None, false),
        }
    }

    /// 연산자를 두 번 (`dd` `cc` `yy`): 지금 줄부터 count줄.
    /// 연산자 시작 자리는 nvim nv_lineop처럼 커서와, count-1줄 아래에서 세로 이동이 지킬 열(`yy` `dd` `>>`)이나 첫 글자(`gUU` 등) 중 앞의 것:
    /// `yy`는 거기로 가고(`g+` 뒤처럼 커서가 지킬 열과 다를 때), 실행 취소는 거기로 돌아온다
    pub fn op_lines(&mut self, op: Operator, count: Option<usize>) -> (Option<Register>, bool) {
        let a = edit::line_of(&self.text, self.cursor);
        let b = (a + count.unwrap_or(1).max(1) - 1).min(edit::line_count(&self.text) - 1);
        let (s, e, _) = edit::lines_range(&self.text, a, b);
        let bs = edit::nth_line_start(&self.text, b);
        let dest = match op {
            Operator::Yank | Operator::Delete | Operator::ShiftLeft | Operator::ShiftRight => edit::pos_at_col(&self.text, bs, self.col_want()),
            _ => edit::first_nonblank(&self.text, bs),
        };
        let at = self.cursor.min(edit::clamp_normal(&self.text, dest));
        match op {
            Operator::Change => {
                self.change_lines_start(s, e, self.cursor - s, true);
                self.operate(op, s, e, true)
            }
            Operator::Delete | Operator::ShiftLeft | Operator::ShiftRight => self.operate_from(at, op, s, e, true),
            _ => self.operate_at(at, op, s, e),
        }
    }

    /// 줄 단위 바꾸기를 시작하는 커서를 nvim처럼 둔다 (실행 취소가 돌아오는 자리. 바꾸기가 커서를 다시 정한다).
    /// 한 줄이면 `nonblank`일 때(`cc` `S`) 첫 글자, 아니면(visual·텍스트 객체) 줄 처음. 여러 줄이면 둘째 줄의 `col` 바이트 열
    /// (연산자 시작 자리의 열): nvim은 연산자를 시작한 커서로 첫 줄 아래 줄들을 먼저 지우고 거기서 실행 취소 기록을 시작한다
    fn change_lines_start(&mut self, s: usize, e: usize, col: usize, nonblank: bool) {
        let a = edit::line_of(&self.text, s);
        self.cursor = if a == edit::line_of(&self.text, e) {
            if nonblank {
                edit::clamp_normal(&self.text, edit::first_nonblank(&self.text, s))
            } else {
                s
            }
        } else {
            let ls = edit::nth_line_start(&self.text, a + 1);
            edit::snap(&self.text, (ls + col).min(edit::line_end(&self.text, ls)))
        };
    }

    /// 줄 단위 visual 연산의 시작 자리 (nvim oap->start): 고르기를 시작한 줄의 처음과 커서 중 앞의 것
    /// (위로 골랐으면 커서 그대로, 아래로 골랐거나 한 줄이면 줄 처음). `.`가 되풀이하는 고르기면 커서에서 고른 자리 그대로
    fn visual_lines_at(&self, anchor: Option<usize>) -> usize {
        let a = anchor.map(|p| p.min(self.text.len()));
        // `.`의 고르기는 커서에서 아래로 (한 줄이면 커서는 줄 처음이다): 커서를 누른 자리 그대로
        if let (true, Some(p)) = (self.visual_redo, a) {
            return p;
        }
        a.map(|p| edit::line_start(&self.text, p)).unwrap_or(self.cursor).min(self.cursor)
    }

    /// 줄 단위 visual 바꾸기·지우기: 시작 자리에서 실행 취소 기록을 시작한다
    fn visual_lines_op(&mut self, at: usize, op: Operator, s: usize, e: usize) -> (Option<Register>, bool) {
        match op {
            Operator::Change => {
                self.change_lines_start(s, e, at - edit::line_start(&self.text, at), false);
                self.operate(op, s, e, true)
            }
            Operator::Delete => self.operate_from(at, op, s, e, true),
            _ => self.operate_at(at, op, s, e),
        }
    }

    /// 줄 단위 범위의 복사·대소문자 바꾸기를 nvim처럼 `at`(연산자 시작 자리, oap->start)에서: 실행 취소가 돌아오는 자리이고 끝난 뒤 커서도
    /// 거기 (줄 처음이 아니다: 위로 가는 이동 `gUk`는 이동이 간 자리, `gUj`는 커서 그대로). 그 밖의 연산자는 `operate`대로
    fn operate_at(&mut self, at: usize, op: Operator, s: usize, e: usize) -> (Option<Register>, bool) {
        let r = self.operate_from(at, op, s, e, true);
        if op == Operator::Yank || op.maps_case() {
            self.cursor = edit::snap(&self.text, at.min(self.text.len()));
            self.clamp_normal();
        }
        r
    }

    /// visual로 고른 범위에 연산자. 고르기는 끝난다. 들여쓰기(`>` `<`)는 숫자만큼, 대소문자는 커서가 고른 곳 처음으로
    pub fn op_visual(&mut self, op: Operator, count: Option<usize>) -> (Option<Register>, bool) {
        if self.block().is_some() {
            return self.block_op(op, count, false);
        }
        let Some((s, e, linewise)) = self.visual_range() else { return (None, false) };
        // 커서가 갈 곳: 고른 곳 처음 (줄 단위면 첫 줄 처음)
        let start = if linewise { s } else { self.visual.map(|(a, _)| a.min(self.cursor)).unwrap_or(s) };
        let at = self.visual_lines_at(self.visual.map(|(a, _)| a));
        // > <: 끝난 뒤 커서는 첫 줄의 세로 이동이 지킬 열 (nvim coladvance(curswant))
        let want = self.col_want();
        self.end_visual();
        if matches!(op, Operator::ShiftRight | Operator::ShiftLeft) {
            let (a, b) = (edit::line_of(&self.text, s), edit::line_of(&self.text, if linewise { e } else { e.saturating_sub(1).max(s) }));
            let col = want;
            // 실행 취소는 연산자 시작 자리로 (줄 단위면 첫 줄 처음이나 위로 고른 커서, 글자 단위면 고른 곳 처음)
            self.undo_at = Some(if linewise { at } else { start });
            self.shift_lines(a, b, op == Operator::ShiftRight, count.unwrap_or(1).max(1));
            self.undo_at = None;
            self.cursor = self.pos_at_vcol(edit::nth_line_start(&self.text, a), col);
            self.clamp_normal();
            return (None, false);
        }
        if op.maps_case() && !linewise {
            let r = self.operate(op, s, e, linewise);
            self.cursor = start.min(self.text.len());
            self.clamp_normal();
            return r;
        }
        if linewise {
            return self.visual_lines_op(at, op, s, e);
        }
        self.operate(op, s, e, linewise)
    }

    /// visual의 줄 단위 연산 (`D` `X` `Y` `C` `S` `R`): 고른 줄 전부
    pub fn op_visual_lines(&mut self, op: Operator) -> (Option<Register>, bool) {
        let Some((s, e, _)) = self.visual_range() else { return (None, false) };
        let (a, b) = (edit::line_of(&self.text, s), edit::line_of(&self.text, e.saturating_sub(1).max(s)));
        let (a, b) = match (self.visual(), self.block()) {
            (_, Some(blk)) => (blk.l0, blk.l1),
            (Some(VisualKind::Line), _) => (a, edit::line_of(&self.text, e)),
            _ => (a, b),
        };
        let (s, e, _) = edit::lines_range(&self.text, a, b);
        let at = self.visual_lines_at(self.visual.map(|(a, _)| a));
        self.end_visual();
        if op == Operator::Yank {
            self.cursor = s;
        }
        self.visual_lines_op(at, op, s, e)
    }

    /// 범위 `[s, e)`에 연산자. 줄 단위면 s는 첫 줄 처음, e는 끝 줄의 줄 끝
    fn operate(&mut self, op: Operator, s: usize, e: usize, linewise: bool) -> (Option<Register>, bool) {
        if op == Operator::Yank {
            self.yank_range = Some((s, e));
            // 글 범위 복사: 앞 블록 복사의 모양을 남기지 않는다 (마크를 맞추기 전에 복사가 둘 있어도)
            self.yank_block = None;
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
            self.set_want(None);
            self.clamp_normal();
            return (None, false);
        }
        // > <: 범위가 걸친 줄을 한 번. 커서는 첫 줄의 세로 이동이 지킬 열 (nvim: coladvance(curswant))
        if matches!(op, Operator::ShiftRight | Operator::ShiftLeft) {
            let a = edit::line_of(&self.text, s);
            let b = edit::line_of(&self.text, if linewise { e } else { e.saturating_sub(1).max(s) });
            let vc = self.want_text().unwrap_or_else(|| self.vcol(self.cursor));
            self.shift_lines(a, b, op == Operator::ShiftRight, 1);
            self.cursor = self.pos_at_vcol(edit::nth_line_start(&self.text, a), vc);
            self.set_want(None);
            self.clamp_normal();
            return (None, false);
        }
        if linewise {
            let reg = Register::lines(format!("{}\n", &self.text[s..e]));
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
        let reg = Register::chars(self.text[s..e].to_string());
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
        self.set_want(None);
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
        if reg.block.is_some() {
            self.pasted = self.paste_block(reg, after, count, false, true);
            return;
        }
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
        self.set_want(None);
        self.clamp_normal();
    }

    /// 붙이고, 붙인 글의 범위 `[처음, 끝)`을 돌려준다 (줄 단위면 끝은 마지막 붙인 줄의 줄 끝)
    fn paste_range_inner(&mut self, reg: &Register, after: bool, count: usize) -> Option<(usize, usize)> {
        if reg.text.is_empty() && reg.block.is_none() {
            return None;
        }
        if reg.block.is_some() {
            return self.paste_block(reg, after, count, false, false);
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
            self.set_want(None);
            self.clamp_normal();
            return Some((ls, ls + block.len()));
        }
        let s = reg.text.repeat(n);
        let at = if after && self.cursor < edit::line_end(&self.text, self.cursor) { edit::next(&self.text, self.cursor) } else { self.cursor };
        self.text.insert_str(at, &s);
        // 한 줄이면 붙인 글의 끝 글자, 여러 줄이면 처음 (vim과 같다)
        self.cursor = if s.contains('\n') { at } else { edit::prev(&self.text, at + s.len()) };
        self.set_want(None);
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

    /// 글을 통째로 바꾼다 (`$EDITOR`로 고친 글). 실행 취소 한 번으로 되돌린다 (INSERT 중이면 그 INSERT에 든다).
    /// 커서는 글 끝 (`normal`이면 마지막 글자 위). 같은 글이면 아무것도 하지 않는다
    /// 글을 통째로 바꾼다 (실행 취소 한 번). `images`를 주면 붙인 그림도 통째로 그것으로 (글이 같아도 그림이 다르면 바꾸기 하나), 없으면 그대로
    pub fn replace_all(&mut self, text: String, images: Option<Vec<crate::attach::InputImage>>, normal: bool) {
        let images: Option<crate::undotree::Images> = images.map(|v| v.into_iter().map(std::sync::Arc::new).collect());
        if text == self.text && images.as_ref().is_none_or(|im| same_images(im, &self.images)) {
            return;
        }
        // INSERT 안이면 그 INSERT의 기록에 든다 (cc·o·C로 들어온 INSERT는 들어올 때 모습이 없고 바꾸기가 이미 시작됐다)
        if !self.in_insert() {
            self.save();
        }
        self.text = text;
        if let Some(im) = images {
            self.images = im;
        }
        self.cursor = self.text.len();
        self.set_want(None);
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
        self.set_want(None);
        self.fix_ins_start();
    }

    /// `U`: 줄 `[ls, le)`을 그 글로 바꾼다 (실행 취소 한 번, 커서는 줄 처음)
    pub fn set_line(&mut self, ls: usize, le: usize, with: &str) {
        self.save();
        self.text.replace_range(ls..le, with);
        self.cursor = ls;
        self.set_want(None);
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

    /// INSERT 안인가 (`begin_insert` 뒤 `end_insert` 전). 모드 없는 조작(normal 조작)은 늘 INSERT 안이다
    pub fn in_insert(&self) -> bool {
        self.ins_start.is_some()
    }

    /// 같은 설정(화면 줄 폭·들여쓰기)의 새 입력에 글을 넣는다: 커서는 글 끝, 실행 취소 기록은 비었다 (보낸 글 불러오기, porchr#26)
    pub fn fresh_with(&self, text: &str) -> TextInput {
        let mut t = self.clone();
        t.clear();
        t.set_text(text);
        t
    }

    /// 바꿔 쓰기 중인가 (`R`)
    pub fn replacing(&self) -> bool {
        self.replacing.is_some()
    }

    /// 다른 때 둔 입력을 지금 모드에 맞춘다 (보낸 글 불러오기에서 쓰던 글·고친 글을 되살릴 때). 둔 때의 INSERT는 커서를 옮기지 않고
    /// 닫는다: 바뀐 글은 실행 취소 한 번, 블록 넣기(`I` `A` `c`의 다른 줄)·바꿔 쓰기·되풀이 기록은 버린다 (그 INSERT는 끝났다).
    /// 지금 INSERT 안이면(`insert`) 여기서 INSERT를 새로 시작하고 바꿔 쓰기(`replace`)도 지금 모드대로. `normal`이면 normal 커서로
    pub fn settle_mode(&mut self, insert: bool, replace: bool, normal: bool) {
        if self.ins_start.is_some() || self.rec.is_some() || self.block_ins.is_some() || self.replacing.is_some() {
            self.drop_ai_line();
            self.ins_start = None;
            self.replacing = None;
            self.rec = None;
            self.block_ins = None;
            self.keep_cursor = false;
            if let Some(s) = self.insert_snap.take() {
                self.commit_from(s);
            }
        }
        if insert {
            self.begin_insert();
            self.set_replace(replace);
        }
        if normal {
            self.clamp_normal();
        }
    }

    /// normal 모드에서 붙여넣기(터미널 붙여넣기): 커서 뒤에 (실행 취소 한 번)
    pub fn paste_text_normal(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.paste(&Register::chars(text), true, 1);
    }

    /// `u`. 되돌릴 것이 없으면 false
    pub fn undo(&mut self) -> bool {
        self.undo_redo(true)
    }

    /// `Ctrl+r`. 다시 할 것이 없으면 false
    pub fn redo(&mut self) -> bool {
        self.undo_redo(false)
    }

    fn undo_redo(&mut self, undo: bool) -> bool {
        self.sync_undo();
        let want = self.col_want();
        loop {
            let step = if undo { self.undo.undo() } else { self.undo.redo() };
            let Some(step) = step else { return false };
            // 기록 없이 바뀐 글이 앞 상태와 같아졌으면 그 칸은 건너뛴다 (바뀌는 것이 없는 실행 취소는 하지 않는다. 그림만 다르면 한다)
            if step.text == self.text && same_images(self.undo.images(), &self.images) {
                continue;
            }
            self.go_undo_step(step, want);
            // 그 상태의 그림 묶음으로 (글을 통째로 바꾼 것을 되돌리면 그 앞 글의 그림이 돌아온다)
            self.images = self.undo.images().clone();
            self.set_want(None);
            return true;
        }
    }

    /// `g-`(step < 0)·`g+`: 바꾼 차례로 앞·뒤 상태로 (실행 취소 나무의 갈래를 건너 간다). 더 갈 곳이 없으면 false.
    /// nvim처럼 세로 이동이 지킬 열은 바꾸지 않는다
    pub fn undo_time(&mut self, step: isize) -> bool {
        self.sync_undo();
        let want = self.col_want();
        let Some(steps) = self.undo.time(step) else { return false };
        for s in steps {
            self.go_undo_step(s, want);
        }
        self.images = self.undo.images().clone();
        self.set_want(Some(want));
        true
    }

    /// 실행 취소 나무의 한 칸으로 글을 바꾸고 커서를 둔다 (nvim u_undoredo). `s.cursor`는 그 바꾸기를 시작한 커서,
    /// `want`는 세로 이동이 지키던 열 (nvim curswant). 줄은 1부터 센 nvim 식을 0부터로 옮겼다:
    /// 시작 커서의 줄이 바뀐 곳(위아래 한 줄까지) 안이면 그 줄, 아니면 처음 바뀐 줄. 시작 커서 바로 아래 줄이면 시작 커서 줄로.
    /// 시작 커서 줄이면 그 열, 아니면 `want` 열 (nvim은 'nostartofline'이 기본이라 beginline이 curswant로 간다)
    fn go_undo_step(&mut self, s: Step, want: usize) {
        let (ul, uc) = s.cursor;
        let (top, newsize) = {
            let from: Vec<&str> = self.text.split('\n').collect();
            let to: Vec<&str> = s.text.split('\n').collect();
            let mut top = 0;
            while top < from.len() && top < to.len() && from[top] == to[top] {
                top += 1;
            }
            let mut bot = 0;
            while bot < from.len() - top && bot < to.len() - top && from[from.len() - 1 - bot] == to[to.len() - 1 - bot] {
                bot += 1;
            }
            (top, to.len() - top - bot)
        };
        self.text = s.text;
        let count = edit::line_count(&self.text);
        let mut line = if ul + 1 >= top && ul <= top + newsize { ul } else { top };
        line = line.min(count - 1);
        if ul + 1 == line {
            line -= 1;
        }
        let ls = edit::nth_line_start(&self.text, line);
        let p = if line == ul { (ls + uc).min(edit::line_end(&self.text, ls)) } else { edit::pos_at_col(&self.text, ls, want) };
        self.cursor = edit::clamp_normal(&self.text, p);
    }

    /// visual 고르기를 시작한다 (이미 고르는 중이면 시작 자리는 그대로, 종류만 바꾼다: v ↔ V)
    pub fn visual_start(&mut self, kind: VisualKind) {
        let a = self.visual.map(|(a, _)| a).unwrap_or(self.cursor);
        self.visual = Some((a, kind));
        self.visual_redo = false;
    }

    pub fn visual_stop(&mut self) {
        self.end_visual();
    }

    /// 고르기를 끝내고 `gv`가 다시 고를 수 있게 기억한다
    fn end_visual(&mut self) {
        self.forced_block = None;
        self.visual_redo = false;
        if let Some((a, k)) = self.visual.take() {
            self.last_visual = Some((self.line_col(a), self.line_col(self.cursor), k, self.want_col == Some(usize::MAX)));
            self.visual_end = Some((a, self.cursor, k == VisualKind::Line));
        }
    }

    /// `gv`: 지난 고르기를 다시 (글이 줄었으면 끝으로 맞춘다). 그 종류
    /// `marks`: 입력창 마크가 줄을 넣고 지운 만큼 옮겨 둔 `'<` `'>` 자리 (시작 자리, 커서. nvim mark_adjust).
    /// 없으면 기억한 (줄, 열)
    pub fn reselect(&mut self, marks: Option<(usize, usize)>) -> Option<VisualKind> {
        let (a, c, k, max) = self.last_visual?;
        // visual에서 gv: 지금 고르기와 지난 고르기를 바꾼다 (마크 `'<` `'>`도 지금 고르기로)
        if let Some((va, vk)) = self.visual {
            self.last_visual = Some((self.line_col(va), self.line_col(self.cursor), vk, self.want_col == Some(usize::MAX)));
            self.visual_end = Some((va, self.cursor, vk == VisualKind::Line));
        }
        // 줄이 줄었으면 끝 줄, 열이 넘으면 줄 끝 (줄 끝 너머 한 칸은 그대로: visual은 거기 설 수 있다, nvim과 같다)
        let fit = |(l, c): (usize, usize)| self.at(l.min(edit::line_count(&self.text) - 1), c);
        let (a, c) = match marks {
            Some((ma, mc)) => (edit::snap(&self.text, ma.min(self.text.len())), edit::snap(&self.text, mc.min(self.text.len()))),
            None => (fit(a), fit(c)),
        };
        self.visual = Some((a, k));
        self.cursor = c;
        self.set_want(max.then_some(usize::MAX));
        Some(k)
    }

    pub fn visual(&self) -> Option<VisualKind> {
        self.visual.map(|(_, k)| k)
    }

    /// 바이트 위치 → (줄, 줄 안 바이트)
    fn line_col(&self, p: usize) -> (usize, usize) {
        (edit::line_of(&self.text, p), p - edit::line_start(&self.text, p))
    }

    /// visual에서 `o`: 고른 범위의 다른 끝으로
    pub fn visual_swap(&mut self) {
        if let Some((a, k)) = self.visual {
            self.visual = Some((self.cursor, k));
            self.cursor = a;
            self.set_want(None);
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
            self.set_want(None);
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
            self.set_want(None);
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
            // 블록은 연산마다 block()으로 따로 다룬다. 여기서는 두 모서리 사이 글자 (마크·넓이)
            VisualKind::Char | VisualKind::Block => (s, edit::next(&self.text, e).min(self.text.len()), false),
            VisualKind::Line => edit::lines_range(&self.text, edit::line_of(&self.text, s), edit::line_of(&self.text, e)),
        })
    }

    // ---- 블록 visual (block.rs) ----

    /// 블록 visual의 블록 (`.` 되풀이가 정한 블록이 있으면 그것). 블록이 아니면 None
    pub fn block(&self) -> Option<Block> {
        match self.visual {
            Some((a, VisualKind::Block)) => Some(self.forced_block.unwrap_or_else(|| block::block_of(&self.text, a, self.cursor, self.want_col == Some(usize::MAX)))),
            _ => None,
        }
    }

    /// `.` 되풀이: 커서에서 lines줄, cols칸 블록을 고른다 (`max`면 줄 끝까지. nvim redo_VIsual)
    pub fn select_block(&mut self, lines: usize, cols: usize, max: bool) {
        let t = &self.text;
        let l0 = edit::line_of(t, self.cursor);
        let l1 = (l0 + lines.max(1) - 1).min(edit::line_count(t) - 1);
        let ls = edit::line_start(t, self.cursor);
        let start = block::vcols(&t[ls..edit::line_end(t, ls)], self.cursor - ls).0;
        let end = if max { (l0..=l1).map(|l| block::line_width(self.line_str(l))).max().unwrap_or(0) } else { start + cols.max(1) - 1 };
        self.visual = Some((self.cursor, VisualKind::Block));
        self.forced_block = Some(Block { l0, l1, start, end, max });
    }

    /// 블록 visual에서 `D` `C`: 줄 끝까지 (nvim은 curswant를 MAXCOL로 둔다)
    pub fn block_to_eol(&mut self) {
        self.set_want(Some(usize::MAX));
        if let Some(b) = self.forced_block {
            let end = (b.l0..=b.l1).map(|l| block::line_width(self.line_str(l))).max().unwrap_or(0);
            self.forced_block = Some(Block { max: true, end, ..b });
        }
    }

    fn line_str(&self, l: usize) -> &str {
        let ls = edit::nth_line_start(&self.text, l);
        &self.text[ls..edit::line_end(&self.text, ls)]
    }

    /// 줄 l의 줄 안 바이트 col (줄보다 길면 줄 끝)
    fn at(&self, l: usize, col: usize) -> usize {
        let ls = edit::nth_line_start(&self.text, l);
        edit::snap(&self.text, (ls + col).min(edit::line_end(&self.text, ls)))
    }

    /// 줄 l에서 화면 열 vc를 덮는 글자 (줄 끝 너머 한 칸까지. nvim이 visual에서 블록 모서리를 잡는 coladvance)
    fn corner(&self, l: usize, vc: usize) -> usize {
        edit::nth_line_start(&self.text, l) + block::coladvance(self.line_str(l), vc, true)
    }

    fn lines_owned(&self) -> Vec<String> {
        self.text.split('\n').map(String::from).collect()
    }

    /// 블록에 연산자 (`d` `c` `y` `~` `u` `U` `g?` `>` `<`, `trim`이면 `zy`). 고르기는 끝난다. 바꾸기면 true (INSERT로)
    pub fn block_op(&mut self, op: Operator, count: Option<usize>, trim: bool) -> (Option<Register>, bool) {
        let Some(b) = self.block() else { return (None, false) };
        let start = self.corner(b.l0, b.start);
        let end = self.corner(b.l1, b.end);
        let start_col = start - edit::nth_line_start(&self.text, b.l0);
        self.end_visual();
        self.set_want(None);
        let lines = self.lines_owned();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        match op {
            Operator::Yank => {
                let reg = block::yank(&refs, &b, trim);
                self.yank_range = Some((start, edit::next(&self.text, end)));
                self.yank_block = Some(b);
                self.cursor = start;
                self.clamp_normal();
                (Some(reg), false)
            }
            Operator::Delete | Operator::Change => {
                // 빈 한 줄의 d는 아무것도 하지 않는다 (nvim op_delete)
                if op == Operator::Delete && b.l0 == b.l1 && refs[b.l0].is_empty() {
                    self.cursor = start;
                    self.clamp_normal();
                    return (None, false);
                }
                let reg = block::yank(&refs, &b, false);
                let mut new = lines.clone();
                let cur = block::delete(&mut new, &b);
                self.cursor = start;
                self.save();
                self.text = new.join("\n");
                self.cursor = edit::clamp_normal(&self.text, self.at(b.l0, cur.unwrap_or(start_col)));
                if op == Operator::Delete {
                    return (Some(reg), false);
                }
                // c: 줄 끝까지 지웠으면 끝 너머로 (nvim op_change의 inc_cursor), 나올 때 친 글을 아래 줄들에
                self.insert_saved = true;
                let ls = edit::nth_line_start(&self.text, b.l0);
                if start_col > self.cursor - ls && !self.line_str(b.l0).is_empty() {
                    self.cursor = edit::next(&self.text, self.cursor);
                }
                let line = self.line_str(b.l0);
                let pre_indent = line.len() - line.trim_start_matches([' ', '\t']).len();
                self.block_ins = Some(BlockIns { b, kind: BlockInsKind::Change, textcol: self.cursor - ls, textlen: 0, pre_textlen: line.len() as isize, start_col, pre_indent });
                (Some(reg), true)
            }
            Operator::ShiftLeft | Operator::ShiftRight => {
                let mut new = lines.clone();
                block::shift(&mut new, &b, op == Operator::ShiftLeft, self.sw() * count.unwrap_or(1).max(1));
                if new != lines {
                    self.cursor = start;
                    self.save();
                    self.text = new.join("\n");
                }
                self.cursor = edit::clamp_normal(&self.text, self.at(b.l0, start_col));
                (None, false)
            }
            op if op.maps_case() => {
                let mut new = lines.clone();
                if block::tilde(&mut new, &b, op) {
                    self.cursor = start;
                    self.save();
                    self.text = new.join("\n");
                }
                self.cursor = edit::clamp_normal(&self.text, self.at(b.l0, start_col));
                (None, false)
            }
            _ => (None, false),
        }
    }

    /// 연산자 + `Ctrl+v` + 이동 (`d<C-v>2j`, nvim `o_CTRL-V`): 지금 자리와 간 자리를 모서리로 한 블록에 연산자 (`$`면 줄 끝까지)
    pub fn op_motion_block(&mut self, op: Operator, m: Motion, count: Option<usize>) -> (Option<Register>, bool) {
        let p = self.cursor;
        let Some(mut q) = edit::motion(&self.text, p, m, count, self.col_want(), self.wrap_width) else { return (None, false) };
        // `w` `W`가 다음 줄로 넘어가면 이 줄 끝 글자까지 (nvim의 `dw` 특례와 adjust_cursor)
        if matches!(m, Motion::WordNext | Motion::BigWordNext) && count.unwrap_or(1) <= 1 && edit::line_of(&self.text, q) > edit::line_of(&self.text, p) {
            q = edit::line_end(&self.text, p);
        }
        self.visual = Some((p, VisualKind::Block));
        self.cursor = edit::clamp_normal(&self.text, q);
        self.set_want((m == Motion::LineEnd).then_some(usize::MAX));
        self.block_op(op, None, false)
    }

    /// 블록 `I` `A` (nvim op_insert): 첫 줄의 블록 앞·뒤에서 INSERT. 나올 때 친 글을 아래 줄들에 넣는다.
    /// `A`는 블록 끝에 닿지 않는 첫 줄을 공백으로 채운다 (`$`면 줄 끝에)
    pub fn block_insert_begin(&mut self, append: bool) -> bool {
        let Some(b) = self.block() else { return false };
        let start = self.corner(b.l0, b.start);
        self.end_visual();
        self.set_want(None);
        let ls = edit::nth_line_start(&self.text, b.l0);
        let line = self.line_str(b.l0).to_string();
        let d = block::prep(&line, &b, if append { block::Op::Append } else { block::Op::Insert }, true);
        let pre_textlen = line.len() as isize - d.textcol as isize - if append { d.textlen as isize } else { 0 };
        let mut textlen = d.textlen;
        let mut c = start - ls;
        if append {
            c = c.max((d.textcol + d.textlen).min(line.len()));
            if d.is_short && !b.max && d.endspaces > 0 {
                self.cursor = ls + c;
                self.save();
                self.insert_saved = true;
                self.text.insert_str(ls + c, &" ".repeat(d.endspaces));
                c += d.endspaces;
                textlen += d.endspaces;
            }
        }
        self.cursor = ls + c;
        let kind = if append { BlockInsKind::Append } else { BlockInsKind::Insert };
        self.block_ins = Some(BlockIns { b, kind, textcol: d.textcol, textlen, pre_textlen, start_col: start - ls, pre_indent: 0 });
        true
    }

    /// INSERT에서 나올 때 블록 `I` `A` `c`: 첫 줄에 친 글을 아래 줄들에 넣는다 (nvim op_insert·op_change의 끝). 커서를 둘 자리
    fn finish_block_insert(&mut self) -> Option<usize> {
        let bi = self.block_ins.take()?;
        let b = bi.b;
        let ls = edit::nth_line_start(&self.text, b.l0);
        let line = self.line_str(b.l0).to_string();
        if bi.kind == BlockInsKind::Change {
            if b.l0 == b.l1 {
                return None;
            }
            // 자동 들여쓰기가 첫 줄 들여쓰기를 바꿨으면 그만큼 (nvim과 같다)
            let (mut pre, mut textcol) = (bi.pre_textlen, bi.textcol as isize);
            if bi.textcol > bi.pre_indent {
                let ni = (line.len() - line.trim_start_matches([' ', '\t']).len()) as isize;
                pre += ni - bi.pre_indent as isize;
                textcol += ni - bi.pre_indent as isize;
            }
            let ins_len = line.len() as isize - pre;
            if ins_len > 0 && textcol >= 0 {
                let s = line.get(textcol as usize..(textcol + ins_len) as usize)?.to_string();
                let mut lines = self.lines_owned();
                block::change_rest(&mut lines, &b, &s);
                self.text = lines.join("\n");
            }
            return None;
        }
        // 첫 줄을 떠났으면 하지 않는다 (nvim과 같다)
        if edit::line_of(&self.text, self.cursor) != b.l0 {
            return None;
        }
        let append = bi.kind == BlockInsKind::Append;
        let mut d2 = block::prep(&line, &b, if append { block::Op::Append } else { block::Op::Insert }, true);
        let (mut textcol, mut textlen, mut pre) = (bi.textcol, bi.textlen, bi.pre_textlen);
        if !b.max || d2.textlen < textlen {
            if append {
                pre += d2.textlen as isize - textlen as isize;
                if d2.endspaces > 0 {
                    d2.textlen = d2.textlen.saturating_sub(1);
                }
            }
            textcol = d2.textcol;
            textlen = d2.textlen;
        }
        let add = (textcol + if append { textlen } else { 0 }).min(line.len());
        let ins_len = line.len() as isize - add as isize - pre;
        if pre < 0 || ins_len <= 0 {
            return None;
        }
        let s = line.get(add..add + ins_len as usize)?.to_string();
        let mut lines = self.lines_owned();
        block::insert_rest(&mut lines, &b, &s, !append);
        self.text = lines.join("\n");
        Some(ls + bi.start_col)
    }

    /// 블록 레지스터를 커서에 붙인다 (nvim do_put의 블록. `inner`는 `zp`, `cursend`는 `gp`). 붙인 범위 `[처음, 끝)`
    pub fn paste_block(&mut self, reg: &Register, after: bool, count: usize, inner: bool, cursend: bool) -> Option<(usize, usize)> {
        let width = reg.block?;
        self.save();
        let cl = edit::line_of(&self.text, self.cursor);
        let col = self.cursor - edit::line_start(&self.text, self.cursor);
        let mut lines = self.lines_owned();
        let y: Vec<&str> = reg.text.split('\n').collect();
        let p = block::put(&mut lines, cl, col, &y, width, after, count, inner, cursend);
        self.text = lines.join("\n");
        let (s, e) = (self.at(p.start.0, p.start.1), self.at(p.end.0, p.end.1));
        self.cursor = self.at(p.cursor.0, p.cursor.1);
        self.set_want(None);
        self.clamp_normal();
        Some((s, edit::next(&self.text, e)))
    }

    /// `zp` `zP`: 블록 레지스터는 줄마다 뒤 공백 없이, 아니면 `p` `P`
    pub fn paste_inner(&mut self, reg: &Register, after: bool, count: usize) {
        if reg.block.is_some() {
            self.pasted = self.paste_block(reg, after, count, true, false);
        } else {
            self.paste(reg, after, count);
        }
    }

    /// 블록 visual `p` `P` (nvim nv_put_opt): 블록을 지우고 붙인다. 블록 레지스터는 블록으로, 한 줄 글자 레지스터는 고른 줄마다
    /// (nvim blockwise-put), 줄 단위는 `p`면 고를 때의 커서 줄 아래·`P`면 첫 줄 위에. 지운 글을 돌려준다
    pub fn block_paste(&mut self, reg: &Register, after: bool, inner: bool, count: usize) -> Option<Register> {
        let b = self.block()?;
        let start = self.corner(b.l0, b.start);
        let start_col = start - edit::nth_line_start(&self.text, b.l0);
        let cursor_line = edit::line_of(&self.text, self.cursor);
        self.end_visual();
        self.set_want(None);
        let lines = self.lines_owned();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let old = block::yank(&refs, &b, false);
        self.cursor = start;
        self.save();
        let mut new = lines.clone();
        let cur = block::delete(&mut new, &b);
        // 지운 뒤 커서는 끝 글자 위로 (check_cursor_col). 그래서 줄 끝까지 지웠으면 뒤에 붙인다
        let first = &new[b.l0];
        let col = edit::clamp_normal(first, cur.unwrap_or(start_col).min(first.len()));
        let forward = col < start_col;
        let n = count.max(1);
        let mut cursor = (b.l0, col);
        if let Some(w) = reg.block {
            let y: Vec<&str> = reg.text.split('\n').collect();
            let p = block::put(&mut new, b.l0, col, &y, w, forward, n, inner, false);
            cursor = p.cursor;
        } else if !reg.linewise && !reg.text.contains('\n') {
            let text = reg.text.repeat(n);
            let mut c0 = col;
            if forward && c0 < new[b.l0].len() {
                c0 = edit::next(&new[b.l0], c0);
            }
            let vcol = block::vcols(&new[b.l0], c0).0;
            for (l, line) in new.iter_mut().enumerate().take(b.l1 + 1).skip(b.l0) {
                let at = if l == b.l0 { Some(c0) } else { block::pos_at_vcol(line, vcol) };
                if let (Some(at), false) = (at, text.is_empty()) {
                    line.insert_str(at, &text);
                    if l == b.l0 {
                        cursor = (l, edit::prev(line, at + text.len()));
                    }
                }
            }
        } else if reg.linewise {
            let body = reg.text.strip_suffix('\n').unwrap_or(&reg.text);
            let below = after || forward;
            let at = if after { cursor_line.min(new.len() - 1) } else { b.l0 };
            let pos = if below { at + 1 } else { at };
            let add: Vec<String> = std::iter::repeat_n(body, n).flat_map(|t| t.split('\n')).map(String::from).collect();
            new.splice(pos..pos, add);
            let t = &new[pos];
            cursor = (pos, t.len() - t.trim_start_matches([' ', '\t']).len());
        } else {
            let text = reg.text.repeat(n);
            let at = if forward && col < new[b.l0].len() { edit::next(&new[b.l0], col) } else { col };
            new[b.l0].insert_str(at, &text);
            cursor = (b.l0, at);
        }
        self.text = new.join("\n");
        self.cursor = self.at(cursor.0, cursor.1);
        self.clamp_normal();
        Some(old)
    }

    /// 블록 `r` (nvim op_replace의 블록): 커서는 블록 왼쪽 위
    fn block_replace(&mut self, c: char) -> bool {
        let Some(b) = self.block() else { return false };
        let start = self.corner(b.l0, b.start);
        let start_col = start - edit::nth_line_start(&self.text, b.l0);
        self.end_visual();
        self.set_want(None);
        let mut new = self.lines_owned();
        block::replace(&mut new, &b, c);
        let joined = new.join("\n");
        if joined != self.text {
            self.cursor = start;
            self.save();
            self.text = joined;
        }
        self.cursor = edit::clamp_normal(&self.text, self.at(b.l0, start_col));
        true
    }

    /// 블록 `Ctrl+a` `Ctrl+x` (`seq`면 `g Ctrl+a`): 줄마다 블록 안의 첫 숫자 (nvim op_addsub의 블록)
    fn block_add(&mut self, delta: i128, seq: bool) -> bool {
        let Some(b) = self.block() else { return false };
        let start = self.corner(b.l0, b.start);
        let start_col = start - edit::nth_line_start(&self.text, b.l0);
        self.end_visual();
        self.set_want(None);
        let mut t = self.text.clone();
        let mut k = 0i128;
        for l in b.l0..=b.l1 {
            let ls = edit::nth_line_start(&t, l);
            let d = block::prep(&t[ls..edit::line_end(&t, ls)], &b, block::Op::Other, false);
            if d.textlen == 0 {
                continue;
            }
            let dd = if seq { delta * (k + 1) } else { delta };
            if let Some((nt, _, _)) = edit::add_number(&t, ls, ls + d.textcol, Some(ls + d.textcol + d.textlen), dd) {
                t = nt;
                k += 1;
            }
        }
        if k > 0 {
            self.cursor = start;
            self.save();
            self.text = t;
        }
        self.cursor = edit::clamp_normal(&self.text, self.at(b.l0, start_col));
        k > 0
    }

    /// visual `O`: 블록이면 같은 줄의 다른 모서리로 (nvim v_swap_corners), 아니면 `o`
    pub fn visual_swap_corner(&mut self) {
        let Some((a, VisualKind::Block)) = self.visual else { return self.visual_swap() };
        let vc = |p: usize| {
            let ls = edit::line_start(&self.text, p);
            block::vcols(&self.text[ls..edit::line_end(&self.text, ls)], p - ls)
        };
        let ((sa, ea), (sc, ec)) = (vc(a), vc(self.cursor));
        let (left, right) = (sa.min(sc), ea.max(ec));
        let (la, lc) = (edit::line_of(&self.text, a), edit::line_of(&self.text, self.cursor));
        let old = self.cursor;
        let (mut anchor, mut cur, mut want) = (self.corner(la, left), self.corner(lc, right), right);
        if cur == old {
            anchor = self.corner(la, right);
            cur = self.corner(lc, left);
            want = left;
        }
        self.visual = Some((anchor, VisualKind::Block));
        self.cursor = cur;
        self.set_want(Some(want));
    }

    /// 고른 글 (블록이면 줄마다 블록 글을 '\n'으로 이은 것. 찾기가 쓴다)
    pub fn visual_text(&self) -> Option<String> {
        if let Some(b) = self.block() {
            let refs: Vec<&str> = self.text.split('\n').collect();
            return Some(block::yank(&refs, &b, false).text);
        }
        let (s, e, _) = self.visual_range()?;
        Some(self.text[s..e.min(self.text.len())].to_string())
    }

    // ---- vim 동작 ----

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
        self.set_want(None);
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
        self.set_want(None);
        self.clamp_normal();
        true
    }

    /// `J` `gJ`: 지금 줄부터 n줄(2 이상)을 잇는다. 끝 줄이면 false
    pub fn join(&mut self, n: usize, spaces: bool) -> bool {
        let l = edit::line_of(&self.text, self.cursor);
        self.join_from(l, n, spaces)
    }

    /// 줄 옮기기 (LazyVim `<A-j>` `<A-k>`, nvim `:move`): 커서 줄(visual이면 고른 줄들)을 n줄 아래·위로. 끝을 넘으면 끝까지.
    /// 커서와 visual 시작 자리는 같은 줄 안 자리로 따라간다 (visual은 고른 채로). 옮길 곳이 없으면 false
    pub fn move_lines(&mut self, down: bool, n: usize) -> bool {
        let cur = self.line_col(self.cursor);
        let anchor = self.visual.map(|(a, k)| (self.line_col(a), k));
        let (a, b) = match anchor {
            Some(((al, _), _)) => (al.min(cur.0), al.max(cur.0)),
            None => (cur.0, cur.0),
        };
        let mut lines: Vec<&str> = self.text.split('\n').collect();
        let last = lines.len() - 1;
        let d = if down { n.min(last - b) } else { n.min(a) };
        if d == 0 {
            return false;
        }
        let block: Vec<&str> = lines.drain(a..=b).collect();
        let at = if down { a + d } else { a - d };
        for (i, l) in block.into_iter().enumerate() {
            lines.insert(at + i, l);
        }
        let text = lines.join("\n");
        // INSERT 중이면 옮기기가 실행 취소 한 칸이 되게 앞뒤를 나눈다 (그 전에 친 것 / 옮기기 / 그 뒤에 칠 것. `.`도 옮긴 뒤에 친 것만)
        let inserting = self.rec.is_some();
        if inserting {
            self.log_move();
        } else {
            self.save();
        }
        self.text = text;
        let shift = |t: &str, (l, c): (usize, usize)| {
            let ls = edit::nth_line_start(t, if down { l + d } else { l - d });
            (ls + c).min(edit::line_end(t, ls))
        };
        self.cursor = shift(&self.text, cur);
        if let Some((pos, k)) = anchor {
            self.visual = Some((shift(&self.text, pos), k));
        }
        if inserting {
            self.log_move();
        }
        true
    }

    fn join_from(&mut self, l: usize, n: usize, spaces: bool) -> bool {
        let Some((t, c)) = edit::join_lines(&self.text, l, n, spaces) else { return false };
        self.save();
        self.text = t;
        self.cursor = c.min(self.text.len());
        self.set_want(None);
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
        self.set_want(None);
        true
    }

    /// visual `Ctrl+a` `Ctrl+x` (`seq`면 `g Ctrl+a`: 줄마다 delta, 2×delta, …): 고른 곳의 줄마다 첫 숫자. 커서는 고른 곳 처음
    pub fn visual_add(&mut self, delta: i128, seq: bool) -> bool {
        if self.block().is_some() {
            return self.block_add(delta, seq);
        }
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
        self.set_want(None);
        true
    }

    /// visual `r`: 고른 글자(줄바꿈 빼고)를 모두 c로. 커서는 고른 곳 처음
    pub fn visual_replace(&mut self, c: char) -> bool {
        if self.block().is_some() {
            return self.block_replace(c);
        }
        let Some((s, e, _)) = self.visual_range() else { return false };
        self.end_visual();
        // 글자 모음마다 하나 (NFD 한글·ZWJ 그림 글자를 코드 포인트마다 바꿨다)
        use unicode_segmentation::UnicodeSegmentation;
        let new: String = self.text[s..e].graphemes(true).map(|g| if g == "\n" { '\n' } else { c }).collect();
        self.save();
        self.text.replace_range(s..e, &new);
        self.cursor = edit::clamp_normal(&self.text, s);
        self.set_want(None);
        true
    }

    /// visual `J` `gJ`: 고른 줄을 잇는다 (한 줄만 골랐으면 다음 줄과)
    pub fn visual_join(&mut self, spaces: bool) -> bool {
        let Some((s, e, linewise)) = self.visual_range() else { return false };
        let a = edit::line_of(&self.text, s);
        let b = edit::line_of(&self.text, if linewise { e } else { e.saturating_sub(1).max(s) });
        let (a, b) = self.block().map(|blk| (blk.l0, blk.l1)).unwrap_or((a, b));
        self.end_visual();
        self.join_from(a, (b - a + 1).max(2), spaces)
    }

    /// visual `p` `P`: 고른 곳을 레지스터로 바꾼다. 지운 글을 돌려준다 (`p`면 레지스터로 간다)
    pub fn visual_paste(&mut self, reg: &Register) -> Option<Register> {
        let (s, e, linewise) = self.visual_range()?;
        self.end_visual();
        let old = Register { text: if linewise { format!("{}\n", &self.text[s..e]) } else { self.text[s..e].to_string() }, linewise, block: None };
        self.save();
        // 글자 visual에 블록 레지스터: 지우고 블록으로 붙인다. 지운 뒤 커서가 고른 곳 처음보다 앞이면(줄 끝까지 지웠다) 뒤에 (nvim nv_put_opt)
        if let (Some(w), false) = (reg.block, linewise) {
            self.text.replace_range(s..e, "");
            let cur = edit::clamp_normal(&self.text, s);
            let (cl, col) = self.line_col(cur);
            let mut lines = self.lines_owned();
            let y: Vec<&str> = reg.text.split('\n').collect();
            let p = block::put(&mut lines, cl, col, &y, w, cur < s, 1, false, false);
            self.text = lines.join("\n");
            self.cursor = self.at(p.cursor.0, p.cursor.1);
            self.set_want(None);
            self.clamp_normal();
            return Some(old);
        }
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
        self.set_want(None);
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
        let reg = Register::chars(self.text[p..e].to_string());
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

    /// INSERT `Ctrl+w` `Ctrl+u`가 `[q, 커서)`를 지운다. 바꿔 쓰기면 BS처럼 덮은 글자를 되살리며 q까지 (덮은 글을 잃었다)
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
        self.layout_flash(width, found, None)
    }

    /// `layout_hl`에 막 복사한 곳도 칠한다 (`Yank`: 고른 곳 다음, 찾은 곳보다 먼저. 블록이면 블록 모양으로)
    pub fn layout_flash(&self, width: usize, found: &[(usize, usize)], flash: Option<Flash>) -> (Vec<MarkedLine>, (usize, usize)) {
        self.layout_paint(width, found, flash, None)
    }

    /// `layout_flash`에 flash.nvim식 찾기의 칠(`paint`, flash.rs)도: 이름표는 그 글자 자리에 덮어 쓰고(줄 끝이면 줄 끝 뒤에), 이름표 색은 고른 곳보다,
    /// 맞는 곳 색은 찾은 곳(hlsearch)보다 먼저, 흐리게는 찾은 곳 다음
    pub fn layout_paint(&self, width: usize, found: &[(usize, usize)], flash: Option<Flash>, paint: Option<&crate::flash::Painted>) -> (Vec<MarkedLine>, (usize, usize)) {
        use crate::flash::Paint;
        let width = width.max(2);
        // 줄 단위면 끝 줄의 줄바꿈까지 고른 것으로 친다
        let blk = self.block();
        let sel = if blk.is_some() { None } else { self.visual_range().map(|(s, e, linewise)| (s, if linewise { e + 1 } else { e })) };
        // 블록: 고른 줄에서 화면 열이 블록에 걸치는 글자 (nvim과 같다. `$`면 줄 끝까지)
        let in_block = |line: usize, vs: usize, ve: usize| blk.is_some_and(|b| line >= b.l0 && line <= b.l1 && ve >= b.start && (b.max || vs <= b.end));
        let flash_blk = match flash {
            Some(Flash::Block(b)) => Some(b),
            _ => None,
        };
        let in_flash = |line: usize, vs: usize, ve: usize| flash_blk.is_some_and(|b| line >= b.l0 && line <= b.l1 && ve >= b.start && (b.max || vs <= b.end));
        let cursor = self.cursor;
        let fp = |i: usize| paint.and_then(|p| p.at(i));
        let marked = |i: usize| -> Mark {
            if fp(i) == Some(Paint::Label) {
                return Mark::FlashLabel;
            }
            if sel.is_some_and(|(a, b)| i >= a && i < b) {
                return Mark::Visual;
            }
            if matches!(flash, Some(Flash::Range(a, b)) if i >= a && i < b) {
                return Mark::Yank;
            }
            match fp(i) {
                Some(Paint::Current) => return Mark::FlashCurrent,
                Some(Paint::Match) => return Mark::FlashMatch,
                _ => {}
            }
            let k = found.partition_point(|(_, e)| *e <= i);
            match found.get(k) {
                Some(&(s, _)) if s <= i && s == cursor => Mark::CurSearch,
                Some(&(s, _)) if s <= i => Mark::Search,
                _ if fp(i) == Some(Paint::Backdrop) => Mark::FlashBackdrop,
                _ => Mark::None,
            }
        };
        let label_at = |i: usize| paint.and_then(|p| p.label_at(i));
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
        // 블록 칠하기용 글 줄과 화면 열 (탭은 tabstop)
        let (mut tline, mut vcol) = (0usize, 0usize);
        use unicode_segmentation::UnicodeSegmentation;
        for (i, g) in self.text.grapheme_indices(true) {
            if g == "\n" {
                if i == self.cursor {
                    cur = (lines.len() - 1, col);
                }
                // 줄 끝 이름표는 줄 끝 뒤에 (nvim 겹쳐 그리기처럼)
                if let Some(c) = label_at(i) {
                    push(&mut lines, &c.to_string(), Mark::FlashLabel);
                    col += 1;
                }
                if marked(i) == Mark::Visual && col < width {
                    push(&mut lines, " ", Mark::Visual);
                }
                lines.push(vec![]);
                col = 0;
                tline += 1;
                vcol = 0;
                continue;
            }
            let vw = block::width_at(vcol, g);
            let blocked = in_block(tline, vcol, vcol + vw.max(1) - 1);
            let flashed = in_flash(tline, vcol, vcol + vw.max(1) - 1);
            vcol += vw;
            let cw = crate::wrap::cluster_width(g);
            // 화면 줄 나누기는 이동·스크롤과 같은 규칙 (edit::wraps_before)
            if edit::wraps_before(col, cw, width) {
                lines.push(vec![]);
                col = 0;
            }
            if i == self.cursor {
                cur = (lines.len() - 1, col);
            }
            // flash 이름표: 그 글자 자리에 이름표 글자 (넓은 글자면 남는 칸은 빈칸)
            if let Some(c) = label_at(i) {
                push(&mut lines, &format!("{c}{}", " ".repeat(cw.saturating_sub(1))), Mark::FlashLabel);
                col += cw;
                continue;
            }
            // 고른 곳(블록·글자·줄 visual)이 복사 칠하기보다 먼저
            let m = marked(i);
            let m = if m == Mark::FlashLabel { m } else if blocked || m == Mark::Visual { Mark::Visual } else if flashed { Mark::Yank } else { m };
            push(&mut lines, g, m);
            col += cw;
        }
        if let Some(c) = label_at(self.text.len()) {
            push(&mut lines, &c.to_string(), Mark::FlashLabel);
            col += 1;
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
            | Motion::DisplayUp
            | Motion::DisplayDown
            | Motion::ScreenUp
            | Motion::ScreenDown
            | Motion::FirstLine
            | Motion::LastLine
            | Motion::GotoLine(_)
            | Motion::Column
            | Motion::LineEnd
            | Motion::WordNext
            | Motion::BigWordNext
            | Motion::WordEnd
            | Motion::BigWordEnd
    )
}

fn nth_char(text: &str, start: usize, end: usize, n: usize) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    text[start..end].grapheme_indices(true).nth(n).map(|(i, _)| start + i).unwrap_or(end)
}

/// 두 그림 묶음이 같은가 (같은 차례로 같은 그림)
fn same_images(a: &crate::undotree::Images, b: &crate::undotree::Images) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| std::sync::Arc::ptr_eq(x, y) || x == y)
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

    /// 숫자 없는 화면 줄 이동(`j` `k` `gj` `gk`)은 그려진 화면 줄을 따른다: 입력창은 탭을 한 칸으로 감고 그리니 탭이 든 줄도(감겼든
    /// 아니든) 그린 대로 한 화면 줄씩, 그 줄에서 같은 화면 열을 덮는 글자로 (짧으면 끝 글자, 넓은 글자가 넘어가 빈 칸이면 그 앞 글자).
    /// 화면 줄을 나누는 곳(`edit::all_screen_rows`: 스크롤·`H` `M` `L`·flash 보이는 곳)도 그린 것과 같다
    #[test]
    fn screen_moves_follow_drawn_rows() {
        use unicode_segmentation::UnicodeSegmentation;
        let a45 = "a".repeat(45);
        let cases: Vec<(String, usize)> = vec![
            (format!("\t{a45}"), 40),
            (format!("\t{a45}\nbcdefghijk"), 40),
            (format!("xyz\n\t{a45}\nbcdefghijk"), 40),
            (format!("ab\tcd{}\tx{}\nend", "가".repeat(9), "a".repeat(30)), 20),
            (format!("\t\t{}가가{}\tq", "b".repeat(17), "c".repeat(18)), 20),
            // 탭이 든 줄을 오간다: 감긴 탭 줄 → 한 줄 탭 줄, 한 줄 탭 줄 → 감긴 탭 줄, tabstop으로는 창 폭을 넘는 한 줄 탭 줄 (그린 칸으로 센다)
            (format!("\t{a45}\n\tbcdefghijk"), 40),
            (format!("\tbcd\n\t{a45}"), 40),
            (format!("{}{}\n{}", "\t".repeat(5), "a".repeat(30), "b".repeat(39)), 40),
        ];
        for (text, w) in cases {
            let mut t = TextInput::default();
            t.set_wrap_width(w);
            t.set_text(&text);
            let starts: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).filter(|i| !text[*i..].starts_with('\n')).collect();
            let drawn = |t: &mut TextInput, p: usize| {
                t.cursor = p;
                t.layout_paint(w, &[], None, None).1
            };
            let at: Vec<(usize, (usize, usize))> = starts.iter().map(|&p| (p, drawn(&mut t, p))).collect();
            let last_row = at.iter().map(|(_, (r, _))| *r).max().unwrap();
            let drawn_starts: Vec<usize> = (0..=last_row).filter_map(|r| at.iter().filter(|(_, (rr, _))| *rr == r).map(|(p, _)| *p).min()).collect();
            assert_eq!(edit::all_screen_rows(&text, w), drawn_starts, "{text:?} 폭 {w}: 화면 줄 나누기");
            // 화면 줄 r에서 화면 열 c를 덮는 글자 (그 줄에서 c 앞으로 가장 가까운 글자)
            let cover = |r: usize, c: usize| at.iter().filter(|(_, (rr, cc))| *rr == r && *cc <= c).map(|(p, _)| *p).max();
            for &(p, (r, c)) in &at {
                for down in [true, false] {
                    t.cursor = p;
                    t.want_col = None;
                    t.motion(if down { Motion::ScreenDown } else { Motion::ScreenUp }, None, true);
                    let target = if down { (r < last_row).then(|| r + 1) } else { r.checked_sub(1) };
                    let want = target.map(|rr| cover(rr, c).expect("그 화면 줄에 글자가 있다")).unwrap_or(p);
                    let got = t.cursor;
                    assert_eq!(
                        (got, drawn(&mut t, got)),
                        (want, drawn(&mut t, want)),
                        "{text:?} 폭 {w}: 바이트 {p} (화면 {r}줄 {c}열)에서 {}",
                        if down { "j" } else { "k" }
                    );
                }
            }
        }
    }

    /// 숫자 없는 `j` `k`(화면 줄, 그린 칸)와 숫자 붙은 `j` `k`(글 줄, 탭은 tabstop까지)를 섞어도 지킬 열이 튀지 않는다: 탭으로 시작하는 줄에서
    /// `b`(그린 열 2)의 열을 지킨다. 탭 없는 줄에서는 섞어도 짧은 줄을 지나 긴 줄의 열로 돌아온다 (nvim curswant)
    #[test]
    fn mixed_screen_and_text_line_moves_keep_the_column() {
        let text = ["\tabcdef", "\txyzuvw", "\tqrstuv", "\tghijkl", "\tmnopqr", "\tstuvwx", "\tefghij"].join("\n");
        let j = |t: &mut TextInput, n: Option<usize>| t.motion(if n.is_some() { Motion::Down } else { Motion::ScreenDown }, n, true);
        for (keys, moves, line) in [
            ("jj", vec![None, None], 2),
            ("1j1j", vec![Some(1), Some(1)], 2),
            ("j1j", vec![None, Some(1)], 2),
            ("1jj", vec![Some(1), None], 2),
            ("5jj", vec![Some(5), None], 6),
            ("j5j", vec![None, Some(5)], 6),
        ] {
            let mut t = TextInput::default();
            t.set_wrap_width(40);
            t.set_text(&text);
            t.cursor = 2;
            for n in moves {
                j(&mut t, n);
            }
            let got = (edit::line_of(&t.text, t.cursor), edit::screen_vcol(&t.text, t.cursor, 40));
            assert_eq!(got, (line, 2), "{keys}: 그린 열 2를 지킨다");
        }
        for moves in [vec![None, Some(1)], vec![Some(1), None]] {
            let mut t = TextInput::default();
            t.set_wrap_width(40);
            t.set_text("abcdefghij\nab\nabcdefghij");
            t.cursor = 8;
            for n in moves.iter().copied() {
                j(&mut t, n);
            }
            assert_eq!(t.line_col(t.cursor), (2, 8), "{moves:?}: 짧은 줄을 지나도 열 8");
        }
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

    /// 줄 옮기기 (`<A-j>` `<A-k>`): 같은 줄 안 자리로 따라가고, visual은 고른 채로, 끝을 넘으면 끝까지, 되돌리기 하나
    #[test]
    fn move_lines_down_up_with_visual_and_edges() {
        let mut t = typed("하나\n둘\n셋\n넷");
        t.cursor = t.at(0, 3); // "하나"의 "나"
        assert!(t.move_lines(true, 1));
        assert_eq!(t.text(), "둘\n하나\n셋\n넷");
        assert_eq!(t.line_col(t.cursor), (1, 3), "커서는 옮긴 줄의 같은 자리");
        assert!(t.move_lines(true, 5), "끝을 넘으면 끝까지");
        assert_eq!(t.text(), "둘\n셋\n넷\n하나");
        assert!(!t.move_lines(true, 1), "맨 아래에서는 못 옮긴다");
        assert!(t.move_lines(false, 2));
        assert_eq!(t.text(), "둘\n하나\n셋\n넷");
        t.undo();
        assert_eq!(t.text(), "둘\n셋\n넷\n하나", "되돌리기는 한 번에 하나");
        // visual: 고른 줄들을 같이, 고른 채로
        let mut t = typed("a\nb\nc\nd");
        t.cursor = t.at(1, 0);
        t.visual_start(VisualKind::Line);
        t.cursor = t.at(2, 0);
        assert!(t.move_lines(true, 1));
        assert_eq!(t.text(), "a\nd\nb\nc");
        assert_eq!(t.visual(), Some(VisualKind::Line), "고른 채로");
        assert_eq!(t.visual_range().map(|(s, e, _)| t.text()[s..e].to_string()), Some("b\nc".into()));
        assert!(t.move_lines(false, 2));
        assert_eq!(t.text(), "b\nc\na\nd");
        assert!(!t.move_lines(false, 1), "맨 위에서는 못 옮긴다");
        // INSERT 중: 옮기기 앞에 친 것과 옮기기가 따로 되돌려진다 (nvim과 같은 차례)
        let mut t = typed("a\nb");
        t.cursor = 0;
        t.begin_insert();
        t.insert_char('X');
        assert!(t.move_lines(true, 1));
        t.end_insert();
        assert_eq!(t.text(), "b\nXa");
        t.undo();
        assert_eq!(t.text(), "Xa\nb", "먼저 옮기기를 되돌린다");
        t.undo();
        assert_eq!(t.text(), "a\nb", "그다음 친 글");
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
    fn block_selection_is_marked_by_screen_columns() {
        let mut t = typed("abcd\nef\n가나다");
        t.cursor = 1;
        t.visual_start(VisualKind::Block);
        t.motion(Motion::Down, None, true);
        t.motion(Motion::Down, None, true);
        assert_eq!(t.block(), Some(Block { l0: 0, l1: 2, start: 0, end: 1, max: false }), "'가'(0~1칸)가 왼쪽 끝을 넓힌다");
        let (lines, _) = t.layout_marked(20);
        let marks = |l: &MarkedLine| l.iter().map(|(s, m)| format!("{}{s}", if *m == Mark::Visual { "+" } else { "-" })).collect::<Vec<_>>().join("");
        assert_eq!((marks(&lines[0]), marks(&lines[1]), marks(&lines[2])), ("+ab-cd".into(), "+ef".into(), "+가-나다".into()));
        assert_eq!(t.visual_text().as_deref(), Some("ab\nef\n가"));
        // `$`: 줄마다 줄 끝까지 (커서 모서리가 줄 끝으로 가서 왼쪽 끝은 시작 자리 'b'의 열)
        t.motion(Motion::LineEnd, None, true);
        let (lines, _) = t.layout_marked(20);
        assert_eq!((marks(&lines[0]), marks(&lines[2])), ("-a+bcd".into(), "+가나다".into()));
        t.visual_stop();
        assert!(t.layout_marked(20).0.iter().flatten().all(|(_, m)| *m == Mark::None));
    }

    /// INSERT의 ← → 이동(porchr-nvim): 줄 안에서만, 못 가면 실행 취소를 끊지 않는다 (nvim ins_left·ins_right). 간 이동은 끊는다
    #[test]
    fn insert_left_right_stay_in_the_line_and_a_failed_move_keeps_the_undo() {
        let mut t = TextInput::default();
        t.set_text("ab\ncd");
        t.cursor = 2;
        t.begin_insert();
        t.insert_char('x');
        t.motion(Motion::Right, None, false);
        t.motion(Motion::Right, None, false);
        assert_eq!(t.cursor, 3, "줄 끝에서 멈춘다");
        t.insert_char('y');
        t.end_insert();
        assert_eq!(t.text(), "abxy\ncd");
        assert!(t.undo());
        assert_eq!(t.text(), "ab\ncd", "못 간 →는 실행 취소를 끊지 않는다");
        t.cursor = 3;
        t.begin_insert();
        t.motion(Motion::Left, None, false);
        t.motion(Motion::Left, None, false);
        assert_eq!(t.cursor, 3, "줄 처음에서 멈춘다");
        t.insert_char('z');
        t.motion(Motion::Right, None, false);
        t.insert_char('w');
        t.end_insert();
        assert_eq!(t.text(), "ab\nzcwd");
        assert!(t.undo());
        assert_eq!(t.text(), "ab\nzcd", "간 →는 실행 취소를 끊는다");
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
        t.paste(&Register::chars("x\ny".into()), true, 1);
        assert_eq!((t.text(), t.cursor), ("ox\nyne two", 1), "여러 줄 글자 붙이기: 커서는 붙인 글의 처음");
        t.paste(&Register::lines("L\n".into()), true, 2);
        assert_eq!(t.text(), "ox\nL\nL\nyne two", "줄 단위는 아랫줄로, 숫자만큼");
        t.cursor = t.text().len() - 1;
        t.paste(&Register::lines("end\n".into()), true, 1);
        assert_eq!(t.text(), "ox\nL\nL\nyne two\nend", "끝 줄 아래에도");
    }

    #[test]
    fn replace_all_is_one_undo() {
        let mut t = typed("old");
        t.replace_all("new\ntext".into(), None, true);
        assert_eq!((t.text(), t.cursor), ("new\ntext", 7), "normal이면 마지막 글자 위");
        assert!(t.undo());
        assert_eq!(t.text(), "old");
        t.replace_all("old".into(), None, false);
        assert!(!t.undo(), "같은 글이면 기록을 남기지 않는다");
    }

    #[test]
    fn undo_tree_keeps_the_undone_branch_for_g_minus_and_g_plus() {
        // nvim `xu~g-`처럼 (src/vim_parity.rs가 키로 진짜 nvim과 맞댄다)
        let mut t = typed("abc");
        t.replace_all("bc".into(), None, true);
        assert!(t.undo());
        t.replace_all("Abc".into(), None, true);
        assert!(!t.redo(), "새로 고친 곳에서는 다시 할 것이 없다");
        assert!(t.undo_time(-1));
        assert_eq!(t.text(), "bc", "g-: 되돌렸던 갈래의 상태");
        assert!(t.undo_time(-1));
        assert_eq!(t.text(), "abc");
        assert!(!t.undo_time(-1), "처음 상태에서 g-");
        assert!(t.undo_time(2));
        assert_eq!(t.text(), "Abc", "2g+");
        assert!(!t.undo_time(1), "가장 나중 상태에서 g+");
        assert!(t.undo());
        assert!(t.redo());
        assert_eq!(t.text(), "Abc", "Ctrl+r은 g+가 지난 갈래로");
    }

    #[test]
    fn undo_and_redo_put_the_cursor_where_the_change_began() {
        let mut t = typed("x");
        t.set_cursor(0);
        t.begin_insert();
        t.insert_str("foo");
        t.end_insert();
        assert_eq!((t.text(), t.cursor), ("foox", 2));
        assert!(t.undo());
        assert_eq!((t.text(), t.cursor), ("x", 0));
        assert!(t.redo());
        assert_eq!((t.text(), t.cursor), ("foox", 0), "다시 하기도 바꾸기를 시작한 커서로 (nvim)");
    }

    #[test]
    fn g_minus_keeps_the_column_vertical_moves_keep_but_u_does_not() {
        // nvim: `u`는 세로 이동이 지킬 열을 커서 열로 새로 잡고, `g-`는 그 전 것을 둔다 (`xu~g-j` → 둘째 줄 1열)
        let mut t = typed("abc\nxyz");
        t.set_cursor(0);
        assert!(t.toggle_case_chars(1));
        assert_eq!(t.cursor, 1);
        assert!(t.undo_time(-1));
        assert_eq!(t.cursor, 0);
        t.motion(Motion::Down, None, true);
        assert_eq!(t.cursor, 5, "g- 뒤 j는 ~ 뒤의 열 1로");
        t.set_cursor(0);
        assert!(t.toggle_case_chars(1));
        assert!(t.undo());
        t.motion(Motion::Down, None, true);
        assert_eq!(t.cursor, 4, "u 뒤 j는 u가 둔 커서의 열 0으로");
    }

    #[test]
    fn a_change_inside_insert_splits_what_was_typed_before_it() {
        // INSERT가 남길 기록(들어올 때 모습)이 그 안의 바꾸기를 넘어 차례가 뒤바뀌지 않게
        let mut t = TextInput::default();
        t.begin_insert();
        t.insert_str("ab");
        t.set_line(0, 2, "AB");
        t.end_insert();
        assert_eq!(t.text(), "AB");
        assert!(t.undo());
        assert_eq!(t.text(), "ab", "바꾸기 전까지 친 것은 따로 한 번");
        assert!(t.undo());
        assert_eq!(t.text(), "");
        assert!(!t.undo());
    }

    #[test]
    fn text_changed_without_a_record_is_undone_with_the_change_before_it() {
        let mut t = typed("one");
        assert!(!t.undo(), "기록 없이 친 처음 글은 되돌리지 않는다");
        t.replace_all("two".into(), None, true);
        t.set_text("two!");
        assert!(t.undo());
        assert_eq!(t.text(), "one");
        assert!(t.redo());
        assert_eq!(t.text(), "two!");
    }

    #[test]
    fn editor_text_in_an_insert_started_by_cc_is_part_of_that_insert() {
        let mut t = typed("abcd");
        t.op_lines(Operator::Change, None);
        t.begin_insert();
        t.insert_str("xy");
        t.replace_all("EDITED".into(), None, false);
        t.end_insert();
        assert!(t.undo());
        assert_eq!(t.text(), "abcd", "cc, 친 글, $EDITOR로 바꾼 글이 실행 취소 한 번");
        assert!(!t.undo());
        let mut t = typed("abcd");
        t.begin_insert();
        t.insert_str("xy");
        t.replace_all("EDITED".into(), None, false);
        t.end_insert();
        assert!(t.undo());
        assert_eq!(t.text(), "abcd", "i로 들어온 INSERT도 같다");
    }

    #[test]
    fn paste_normalizes_newlines() {
        let mut t = TextInput::default();
        t.insert_str("a\r\nb\rc");
        assert_eq!(t.text(), "a\nb\nc");
    }
}
