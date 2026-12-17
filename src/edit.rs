//! vim식 편집 엔진의 순수 함수. 글(&str)과 바이트 위치만 다룬다.
//! 입력창(input.rs `TextInput`)이 쓰고, 본문 읽기 전용 버퍼도 같은 함수를 쓴다.
//! 동작은 nvim과 맞댄다 (`tests/vim/cases.txt`, `src/vim_parity.rs`).
//!
//! - 위치는 늘 글자 경계의 바이트 위치다. 줄 끝 위치는 그 줄의 '\n' 자리(마지막 줄이면 글 길이)다
//! - 빈 줄의 위치는 그 줄의 '\n' 자리(마지막 빈 줄이면 글 길이)다
//! - 단어(word)는 nvim처럼 글자 갈래로 나눈다 (nvim `utf_class`): 공백 / 기호 / 영문·숫자·`_` / 한글 음절 / 히라가나 /
//!   가타카나 / 한자 / 그림 글자. 그래서 `porchr를`은 두 단어다. WORD(`W B E`)는 공백이 아닌 글자 덩어리다
//! - 세로 이동(`j k gg G`)은 화면 열(한글은 2칸)을 지킨다. nvim 기본값(`nostartofline`)처럼 `gg`·`G`·`dd`도 열을 지킨다
//! - 화면 줄 이동(`gj gk g0 g^ g$ gm`)은 감는 폭(`width`)으로 센다. 0이면 글 줄로 본다

use crate::wrap::cluster_width;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// 글자 찾기 (`f F t T`, `;` `,`로 되풀이). flash.nvim(LazyVim)처럼 줄을 넘어 글 끝·처음까지 찾는다 (돌지 않는다)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Find {
    pub ch: char,
    pub forward: bool,
    /// `t` `T`: 그 글자 바로 앞(뒤)까지
    pub till: bool,
    /// 되풀이한 `t` `T`(`;` `,`, 다시 누른 `t`): 커서가 이미 그 글자 바로 옆이면 그것은 건너뛴다 (nvim `cpo`에 `;`가 없을 때와 같다)
    pub skip: bool,
    /// 대소문자를 가리지 않는다 (ignorecase. smartcase면 대문자를 친 때는 가린다: 찾기를 만들 때 정한다)
    pub fold: bool,
    /// 처음 친 찾기 키의 쪽 (`f` `t`: 앞, `F` `T`: 뒤). `;` `,`·반대 키로 찾는 쪽(`forward`)을 뒤집어도 설 곳(`t`는 찾은 글자 앞, `T`는 뒤)과
    /// 연산자 범위의 끝 글자 넣기(`f` `t`는 넣고 `F` `T`는 뺀다)는 이것을 따른다 (flash.nvim: `,`도 처음 키의 모양으로 찾는다)
    pub motion_forward: bool,
    /// 끝에서 돌아 찾는다 (flash: 반대쪽으로 한 번 간 뒤의 찾기. [`crate::flash`])
    pub wrap: bool,
}

impl Find {
    /// 글자 c가 찾는 글자인가
    pub fn hits(&self, c: char) -> bool {
        c == self.ch || (self.fold && crate::search::fold(c) == crate::search::fold(self.ch))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    /// LazyVim `j` `k`: 숫자가 없으면 화면 줄(`gj` `gk`), 숫자를 주면 글 줄. 연산자 뒤는 늘 글 줄 (UiState가 [`Motion::display`]로 바꾼다)
    DisplayDown,
    DisplayUp,
    WordNext,
    WordPrev,
    WordEnd,
    BigWordNext,
    BigWordPrev,
    BigWordEnd,
    /// `ge` `gE`: 앞 단어의 끝
    WordEndPrev,
    BigWordEndPrev,
    /// 단어 끝 다음 칸 (셸·macOS의 Option+→, 내장 입력 키 Alt+→·Alt+f). nvim에는 없다
    WordEndAfter,
    LineStart,
    FirstChar,
    LineEnd,
    FirstLine,
    LastLine,
    /// `{` `}`: 앞·다음 빈 줄 (문단 경계)
    ParagraphPrev,
    ParagraphNext,
    /// `(` `)`: 앞·다음 문장 처음
    SentencePrev,
    SentenceNext,
    /// `%`: 짝 괄호 (숫자면 그 퍼센트 줄)
    MatchPair,
    /// `+` `-` `_`: 아래·위 줄의 첫 글자, `_`는 숫자-1줄 아래
    NextLineFirst,
    PrevLineFirst,
    LineFirstDown,
    /// `g_`: 줄의 마지막 공백 아닌 글자
    LastNonBlank,
    /// `|`: 숫자째 화면 열
    Column,
    /// `go`: 숫자째 바이트
    Byte,
    /// `gj` `gk` `g0` `g^` `g$` `gm`: 화면 줄 단위, `gM`: 글 줄의 가운데
    ScreenDown,
    ScreenUp,
    ScreenLineStart,
    ScreenFirstChar,
    ScreenLineEnd,
    ScreenMiddle,
    LineMiddle,
    /// `Ctrl+Home` `Ctrl+End`: 글 처음·끝
    BufferStart,
    BufferEnd,
    /// normal `BS`: 왼쪽, 줄 처음이면 앞 줄 끝으로 (nvim `whichwrap=b,s`)
    LeftWrap,
    /// `f F t T`로 찾은 글자 (글자는 키 처리기가 받는다)
    Find(Find),
    /// `;` `,`: 마지막 글자 찾기를 같은·반대 방향으로 (UiState가 `Find`로 바꾼다)
    RepeatFind,
    RepeatFindBack,
    /// `H` `M` `L`: 보이는 곳의 위·가운데·아래 줄 (UiState가 보이는 곳을 보고 `GotoLine`으로 바꾼다).
    /// nvim 기본값(`nostartofline`)처럼 열을 지킨다
    WindowTop,
    WindowMiddle,
    WindowBottom,
    /// 그 글 줄(0부터), 줄 단위, 열을 지킨다 (`H` `M` `L`이 바뀐 것)
    GotoLine(usize),
    /// 마크로 가기: `` `a ``는 그 자리(바이트, 글자 단위), `'a`는 그 줄(0부터)의 첫 글자 (줄 단위)
    Pos(usize),
    LineFirst(usize),
    /// 연산자 뒤 찾기 (`d/글<CR>` `dn` `dN`): 마지막으로 찾은 것을 같은·반대 쪽으로 (UiState가 `Pos`로 바꾼다)
    SearchNext,
    SearchPrev,
    /// `[(` `[{`: 앞의 짝 없는 여는 괄호, `])` `]}`: 뒤의 짝 없는 닫는 괄호
    UnmatchedOpen(char),
    UnmatchedClose(char),
}

/// 연산자와 쓸 때 범위를 어떻게 잡나 (`:h exclusive`, `:h linewise`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 끝 글자를 넣지 않는다 (`w b h l 0 ^`)
    Exclusive,
    /// 끝 글자까지 (`e E $`)
    Inclusive,
    /// 줄 통째 (`j k gg G`)
    Linewise,
}

impl Motion {
    /// 키에 묶는 이동 (`Find`는 글자를 받는 동작이 만든다)
    pub const ALL: &'static [Motion] = &[
        Motion::Left,
        Motion::Right,
        Motion::Up,
        Motion::Down,
        Motion::DisplayDown,
        Motion::DisplayUp,
        Motion::WordNext,
        Motion::WordPrev,
        Motion::WordEnd,
        Motion::BigWordNext,
        Motion::BigWordPrev,
        Motion::BigWordEnd,
        Motion::WordEndPrev,
        Motion::BigWordEndPrev,
        Motion::WordEndAfter,
        Motion::LineStart,
        Motion::FirstChar,
        Motion::LineEnd,
        Motion::FirstLine,
        Motion::LastLine,
        Motion::ParagraphPrev,
        Motion::ParagraphNext,
        Motion::SentencePrev,
        Motion::SentenceNext,
        Motion::MatchPair,
        Motion::NextLineFirst,
        Motion::PrevLineFirst,
        Motion::LineFirstDown,
        Motion::LastNonBlank,
        Motion::Column,
        Motion::Byte,
        Motion::ScreenDown,
        Motion::ScreenUp,
        Motion::ScreenLineStart,
        Motion::ScreenFirstChar,
        Motion::ScreenLineEnd,
        Motion::ScreenMiddle,
        Motion::LineMiddle,
        Motion::BufferStart,
        Motion::BufferEnd,
        Motion::LeftWrap,
        Motion::RepeatFind,
        Motion::RepeatFindBack,
        Motion::WindowTop,
        Motion::WindowMiddle,
        Motion::WindowBottom,
        Motion::UnmatchedOpen('('),
        Motion::UnmatchedOpen('{'),
        Motion::UnmatchedClose(')'),
        Motion::UnmatchedClose('}'),
    ];

    pub fn kind(self) -> Kind {
        match self {
            Motion::Up
            | Motion::Down
            | Motion::DisplayDown
            | Motion::DisplayUp
            | Motion::FirstLine
            | Motion::LastLine
            | Motion::NextLineFirst
            | Motion::PrevLineFirst
            | Motion::LineFirstDown
            | Motion::WindowTop
            | Motion::WindowMiddle
            | Motion::WindowBottom
            | Motion::GotoLine(_)
            | Motion::LineFirst(_) => Kind::Linewise,
            Motion::WordEnd | Motion::BigWordEnd | Motion::WordEndPrev | Motion::BigWordEndPrev | Motion::LineEnd | Motion::MatchPair | Motion::LastNonBlank | Motion::ScreenLineEnd | Motion::BufferEnd => Kind::Inclusive,
            Motion::Find(f) if f.motion_forward => Kind::Inclusive,
            _ => Kind::Exclusive,
        }
    }

    /// 뛰기인가 (뛰기 전 자리를 `''`과 뛰기 목록에, vim jump-motions). `H` `M` `L`은 바뀌기 전에 본다
    pub fn is_jump(self) -> bool {
        matches!(
            self,
            Motion::FirstLine
                | Motion::LastLine
                | Motion::ParagraphPrev
                | Motion::ParagraphNext
                | Motion::SentencePrev
                | Motion::SentenceNext
                | Motion::MatchPair
                | Motion::WindowTop
                | Motion::WindowMiddle
                | Motion::WindowBottom
        )
    }

    /// 세로 이동인가 (원하는 열을 지킨다)
    pub fn vertical(self) -> bool {
        matches!(self, Motion::Up | Motion::Down | Motion::DisplayDown | Motion::DisplayUp | Motion::FirstLine | Motion::LastLine | Motion::GotoLine(_))
    }

    /// normal·visual에서 움직일 때: `DisplayDown` `DisplayUp`은 숫자가 없으면 화면 줄, 있으면 글 줄 (LazyVim의 `j` `k`)
    pub fn display(self, count: Option<usize>) -> Motion {
        match (self, count) {
            (Motion::DisplayDown, None) => Motion::ScreenDown,
            (Motion::DisplayUp, None) => Motion::ScreenUp,
            (Motion::DisplayDown, Some(_)) => Motion::Down,
            (Motion::DisplayUp, Some(_)) => Motion::Up,
            (m, _) => m,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Motion::Left => "motion.left",
            Motion::Right => "motion.right",
            Motion::Up => "motion.up",
            Motion::Down => "motion.down",
            Motion::DisplayDown => "motion.display_down",
            Motion::DisplayUp => "motion.display_up",
            Motion::WordNext => "motion.word_next",
            Motion::WordPrev => "motion.word_prev",
            Motion::WordEnd => "motion.word_end",
            Motion::BigWordNext => "motion.WORD_next",
            Motion::BigWordPrev => "motion.WORD_prev",
            Motion::BigWordEnd => "motion.WORD_end",
            Motion::WordEndPrev => "motion.word_end_prev",
            Motion::BigWordEndPrev => "motion.WORD_end_prev",
            Motion::WordEndAfter => "motion.word_end_after",
            Motion::LineStart => "motion.line_start",
            Motion::FirstChar => "motion.first_char",
            Motion::LineEnd => "motion.line_end",
            Motion::FirstLine => "motion.first_line",
            Motion::LastLine => "motion.last_line",
            Motion::ParagraphPrev => "motion.paragraph_prev",
            Motion::ParagraphNext => "motion.paragraph_next",
            Motion::SentencePrev => "motion.sentence_prev",
            Motion::SentenceNext => "motion.sentence_next",
            Motion::MatchPair => "motion.match_pair",
            Motion::NextLineFirst => "motion.next_line_first",
            Motion::PrevLineFirst => "motion.prev_line_first",
            Motion::LineFirstDown => "motion.line_first_down",
            Motion::LastNonBlank => "motion.last_nonblank",
            Motion::Column => "motion.column",
            Motion::Byte => "motion.byte",
            Motion::ScreenDown => "motion.screen_down",
            Motion::ScreenUp => "motion.screen_up",
            Motion::ScreenLineStart => "motion.screen_line_start",
            Motion::ScreenFirstChar => "motion.screen_first_char",
            Motion::ScreenLineEnd => "motion.screen_line_end",
            Motion::ScreenMiddle => "motion.screen_middle",
            Motion::LineMiddle => "motion.line_middle",
            Motion::BufferStart => "motion.buffer_start",
            Motion::BufferEnd => "motion.buffer_end",
            Motion::LeftWrap => "motion.left_wrap",
            Motion::Find(_) => "motion.find",
            Motion::RepeatFind => "motion.repeat_find",
            Motion::RepeatFindBack => "motion.repeat_find_back",
            Motion::WindowTop => "motion.window_top",
            Motion::WindowMiddle => "motion.window_middle",
            Motion::WindowBottom => "motion.window_bottom",
            Motion::GotoLine(_) => "motion.goto_line",
            Motion::Pos(_) => "motion.pos",
            Motion::LineFirst(_) => "motion.line_first",
            Motion::SearchNext => "motion.search_next",
            Motion::SearchPrev => "motion.search_prev",
            Motion::UnmatchedOpen('{') => "motion.unmatched_brace_prev",
            Motion::UnmatchedOpen(_) => "motion.unmatched_paren_prev",
            Motion::UnmatchedClose('}') => "motion.unmatched_brace_next",
            Motion::UnmatchedClose(_) => "motion.unmatched_paren_next",
        }
    }

    pub fn label(self) -> std::borrow::Cow<'static, str> {
        match self {
            Motion::Left => t!("edit.motion_left"),
            Motion::Right => t!("edit.motion_right"),
            Motion::Up => t!("edit.motion_up"),
            Motion::Down => t!("edit.motion_down"),
            Motion::DisplayDown => t!("edit.motion_display_down"),
            Motion::DisplayUp => t!("edit.motion_display_up"),
            Motion::WordNext => t!("edit.motion_word_next"),
            Motion::WordPrev => t!("edit.motion_word_prev"),
            Motion::WordEnd => t!("edit.motion_word_end"),
            Motion::BigWordNext => t!("edit.motion_big_word_next"),
            Motion::BigWordPrev => t!("edit.motion_big_word_prev"),
            Motion::BigWordEnd => t!("edit.motion_big_word_end"),
            Motion::WordEndPrev => t!("edit.motion_word_end_prev"),
            Motion::BigWordEndPrev => t!("edit.motion_big_word_end_prev"),
            Motion::WordEndAfter => t!("edit.motion_word_end_after"),
            Motion::LineStart => t!("edit.motion_line_start"),
            Motion::FirstChar => t!("edit.motion_first_char"),
            Motion::LineEnd => t!("edit.motion_line_end"),
            Motion::FirstLine => t!("edit.motion_first_line"),
            Motion::LastLine => t!("edit.motion_last_line"),
            Motion::ParagraphPrev => t!("edit.motion_paragraph_prev"),
            Motion::ParagraphNext => t!("edit.motion_paragraph_next"),
            Motion::SentencePrev => t!("edit.motion_sentence_prev"),
            Motion::SentenceNext => t!("edit.motion_sentence_next"),
            Motion::MatchPair => t!("edit.motion_match_pair"),
            Motion::NextLineFirst => t!("edit.motion_next_line_first"),
            Motion::PrevLineFirst => t!("edit.motion_prev_line_first"),
            Motion::LineFirstDown => t!("edit.motion_line_first_down"),
            Motion::LastNonBlank => t!("edit.motion_last_nonblank"),
            Motion::Column => t!("edit.motion_column"),
            Motion::Byte => t!("edit.motion_byte"),
            Motion::ScreenDown => t!("edit.motion_screen_down"),
            Motion::ScreenUp => t!("edit.motion_screen_up"),
            Motion::ScreenLineStart => t!("edit.motion_screen_line_start"),
            Motion::ScreenFirstChar => t!("edit.motion_screen_first_char"),
            Motion::ScreenLineEnd => t!("edit.motion_screen_line_end"),
            Motion::ScreenMiddle => t!("edit.motion_screen_middle"),
            Motion::LineMiddle => t!("edit.motion_line_middle"),
            Motion::BufferStart => t!("edit.motion_buffer_start"),
            Motion::BufferEnd => t!("edit.motion_buffer_end"),
            Motion::LeftWrap => t!("edit.motion_left_wrap"),
            Motion::Find(_) => t!("edit.motion_find"),
            Motion::RepeatFind => t!("edit.motion_repeat_find"),
            Motion::RepeatFindBack => t!("edit.motion_repeat_find_back"),
            Motion::WindowTop => t!("edit.motion_window_top"),
            Motion::WindowMiddle => t!("edit.motion_window_middle"),
            Motion::WindowBottom => t!("edit.motion_window_bottom"),
            Motion::GotoLine(_) => t!("edit.motion_goto_line"),
            Motion::Pos(_) => t!("edit.motion_pos"),
            Motion::LineFirst(_) => t!("edit.motion_line_first"),
            Motion::SearchNext => t!("edit.motion_search_next"),
            Motion::SearchPrev => t!("edit.motion_search_prev"),
            Motion::UnmatchedOpen('{') => t!("edit.motion_unmatched_brace_prev"),
            Motion::UnmatchedOpen(_) => t!("edit.motion_unmatched_paren_prev"),
            Motion::UnmatchedClose('}') => t!("edit.motion_unmatched_brace_next"),
            Motion::UnmatchedClose(_) => t!("edit.motion_unmatched_paren_next"),
        }
    }
}

/// 텍스트 객체 (연산자 뒤나 visual에서만). `inner`는 `i`, 아니면 `a`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextObj {
    /// `iw` `aw` (`big`이면 `iW` `aW`)
    Word { inner: bool, big: bool },
    /// `i"` `a'` `` i` ``: 같은 줄의 따옴표 짝
    Quote { q: char, inner: bool },
    /// `i(` `a[` `i{` `a<` (`b` `B`도): 짝 괄호
    Block { open: char, inner: bool },
    /// `ip` `ap`
    Paragraph { inner: bool },
    /// `is` `as`
    Sentence { inner: bool },
    /// `it` `at`: XML·HTML 태그 짝
    Tag { inner: bool },
    /// `gn` `gN`: 마지막으로 찾은 것의 다음·앞 찾은 곳 (찾는 글은 UiState가 안다)
    Match { forward: bool },
}

impl TextObj {
    pub const ALL: &'static [TextObj] = &[
        TextObj::Word { inner: true, big: false },
        TextObj::Word { inner: false, big: false },
        TextObj::Word { inner: true, big: true },
        TextObj::Word { inner: false, big: true },
        TextObj::Quote { q: '"', inner: true },
        TextObj::Quote { q: '"', inner: false },
        TextObj::Quote { q: '\'', inner: true },
        TextObj::Quote { q: '\'', inner: false },
        TextObj::Quote { q: '`', inner: true },
        TextObj::Quote { q: '`', inner: false },
        TextObj::Block { open: '(', inner: true },
        TextObj::Block { open: '(', inner: false },
        TextObj::Block { open: '[', inner: true },
        TextObj::Block { open: '[', inner: false },
        TextObj::Block { open: '{', inner: true },
        TextObj::Block { open: '{', inner: false },
        TextObj::Block { open: '<', inner: true },
        TextObj::Block { open: '<', inner: false },
        TextObj::Paragraph { inner: true },
        TextObj::Paragraph { inner: false },
        TextObj::Sentence { inner: true },
        TextObj::Sentence { inner: false },
        TextObj::Tag { inner: true },
        TextObj::Tag { inner: false },
        TextObj::Match { forward: true },
        TextObj::Match { forward: false },
    ];

    pub fn name(self) -> &'static str {
        use TextObj as T;
        match self {
            T::Word { inner: true, big: false } => "textobj.inner_word",
            T::Word { inner: false, big: false } => "textobj.a_word",
            T::Word { inner: true, big: true } => "textobj.inner_WORD",
            T::Word { inner: false, big: true } => "textobj.a_WORD",
            T::Quote { q: '\'', inner: true } => "textobj.inner_squote",
            T::Quote { q: '\'', inner: false } => "textobj.a_squote",
            T::Quote { q: '`', inner: true } => "textobj.inner_backtick",
            T::Quote { q: '`', inner: false } => "textobj.a_backtick",
            T::Quote { inner: true, .. } => "textobj.inner_dquote",
            T::Quote { inner: false, .. } => "textobj.a_dquote",
            T::Block { open: '[', inner: true } => "textobj.inner_bracket",
            T::Block { open: '[', inner: false } => "textobj.a_bracket",
            T::Block { open: '{', inner: true } => "textobj.inner_brace",
            T::Block { open: '{', inner: false } => "textobj.a_brace",
            T::Block { open: '<', inner: true } => "textobj.inner_angle",
            T::Block { open: '<', inner: false } => "textobj.a_angle",
            T::Block { inner: true, .. } => "textobj.inner_paren",
            T::Block { inner: false, .. } => "textobj.a_paren",
            T::Paragraph { inner: true } => "textobj.inner_paragraph",
            T::Paragraph { inner: false } => "textobj.a_paragraph",
            T::Sentence { inner: true } => "textobj.inner_sentence",
            T::Sentence { inner: false } => "textobj.a_sentence",
            T::Tag { inner: true } => "textobj.inner_tag",
            T::Tag { inner: false } => "textobj.a_tag",
            T::Match { forward: true } => "textobj.next_match",
            T::Match { forward: false } => "textobj.prev_match",
        }
    }

    pub fn label(self) -> std::borrow::Cow<'static, str> {
        use TextObj as T;
        match self {
            T::Word { inner: true, big: false } => t!("edit.textobj_inner_word"),
            T::Word { inner: false, big: false } => t!("edit.textobj_a_word"),
            T::Word { inner: true, big: true } => t!("edit.textobj_inner_big_word"),
            T::Word { inner: false, big: true } => t!("edit.textobj_a_big_word"),
            T::Quote { inner: true, .. } => t!("edit.textobj_inner_quote"),
            T::Quote { inner: false, .. } => t!("edit.textobj_a_quote"),
            T::Block { inner: true, .. } => t!("edit.textobj_inner_block"),
            T::Block { inner: false, .. } => t!("edit.textobj_a_block"),
            T::Paragraph { inner: true } => t!("edit.textobj_inner_paragraph"),
            T::Paragraph { inner: false } => t!("edit.textobj_a_paragraph"),
            T::Sentence { inner: true } => t!("edit.textobj_inner_sentence"),
            T::Sentence { inner: false } => t!("edit.textobj_a_sentence"),
            T::Tag { inner: true } => t!("edit.textobj_inner_tag"),
            T::Tag { inner: false } => t!("edit.textobj_a_tag"),
            T::Match { forward: true } => t!("edit.textobj_next_match"),
            T::Match { forward: false } => t!("edit.textobj_prev_match"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Operator {
    Delete,
    Change,
    Yank,
    /// `gu` `gU` `g~` `g?`
    Lower,
    Upper,
    ToggleCase,
    Rot13,
    /// `>` `<`: 줄 들여쓰기 (shiftwidth)
    ShiftRight,
    ShiftLeft,
}

impl Operator {
    pub const ALL: &'static [Operator] = &[
        Operator::Delete,
        Operator::Change,
        Operator::Yank,
        Operator::Lower,
        Operator::Upper,
        Operator::ToggleCase,
        Operator::Rot13,
        Operator::ShiftRight,
        Operator::ShiftLeft,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Operator::Delete => "op.delete",
            Operator::Change => "op.change",
            Operator::Yank => "op.yank",
            Operator::Lower => "op.lower",
            Operator::Upper => "op.upper",
            Operator::ToggleCase => "op.toggle_case",
            Operator::Rot13 => "op.rot13",
            Operator::ShiftRight => "op.shift_right",
            Operator::ShiftLeft => "op.shift_left",
        }
    }

    pub fn label(self) -> std::borrow::Cow<'static, str> {
        match self {
            Operator::Delete => t!("edit.op_delete"),
            Operator::Change => t!("edit.op_change"),
            Operator::Yank => t!("edit.op_yank"),
            Operator::Lower => t!("edit.op_lower"),
            Operator::Upper => t!("edit.op_upper"),
            Operator::ToggleCase => t!("edit.op_toggle_case"),
            Operator::Rot13 => t!("edit.op_rot13"),
            Operator::ShiftRight => t!("edit.op_shift_right"),
            Operator::ShiftLeft => t!("edit.op_shift_left"),
        }
    }

    /// 글을 바꾸는 연산자인가 (복사가 아닌 것)
    pub fn changes(self) -> bool {
        self != Operator::Yank
    }

    /// 글자 하나씩 바꾸는 연산자 (gu gU g~ g?)
    pub fn maps_case(self) -> bool {
        matches!(self, Operator::Lower | Operator::Upper | Operator::ToggleCase | Operator::Rot13)
    }
}

/// 연산자가 아닌 편집 명령 (모두 입력창에 있을 때만 먹는다)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cmd {
    /// `i`: 여기서 INSERT
    Insert,
    /// `a`: 커서 뒤에서 INSERT
    Append,
    /// `A`: 줄 끝에서 INSERT
    AppendEnd,
    /// `I`: 줄 첫 글자에서 INSERT
    InsertStart,
    /// `gI`: 줄 처음(0열)에서 INSERT
    InsertCol1,
    /// `o` `O`: 아래·위에 줄을 열고 INSERT
    OpenBelow,
    OpenAbove,
    /// `x` `X` `D` `C`
    DeleteChar,
    DeleteCharBack,
    DeleteToEnd,
    ChangeToEnd,
    /// `s` `S`
    Substitute,
    SubstituteLine,
    /// `Y` (nvim 기본: `y$`)
    YankToEnd,
    /// `p` `P` (visual이면 고른 것을 바꾼다)
    PasteAfter,
    PasteBefore,
    /// `gp` `gP`: 붙이고 커서는 붙인 것 뒤로
    PasteAfterMove,
    PasteBeforeMove,
    /// `]p` `[p`: 줄 단위면 지금 줄 들여쓰기에 맞춰 붙인다
    PasteAfterIndent,
    PasteBeforeIndent,
    /// `J` `gJ`: 줄 잇기 (gJ는 공백을 넣지 않는다)
    Join,
    JoinNoSpace,
    /// `~`: 글자 대소문자 바꾸고 오른쪽으로
    ToggleCaseChar,
    /// `Ctrl+a` `Ctrl+x`: 숫자 더하기·빼기. `g Ctrl+a` `g Ctrl+x`: visual에서 줄마다 늘려 가며
    Increment,
    Decrement,
    IncrementSeq,
    DecrementSeq,
    /// `.`: 마지막 바꾸기를 되풀이
    Repeat,
    /// `u` `Ctrl+r`
    Undo,
    Redo,
    /// `g-` `g+`: 바꾼 차례로 앞·뒤 글 상태 (실행 취소 나무의 갈래를 건너 간다)
    UndoOlder,
    UndoNewer,
    /// visual에서 `o` `O`: 고른 범위의 다른 끝으로
    VisualSwap,
    /// visual에서 `O`: 블록이면 같은 줄의 다른 모서리로, 아니면 `o`와 같다
    VisualSwapCorner,
    /// `zp` `zP`: 블록 레지스터를 줄마다 뒤 공백 없이 붙인다. 다른 레지스터는 `p` `P`와 같다
    PasteAfterInner,
    PasteBeforeInner,
    /// visual `zy`: 블록이면 줄마다 뒤 공백을 빼고 복사한다. 아니면 `y`와 같다
    YankTrim,
    /// `gv`: 지난 고르기를 다시
    VisualReselect,
    /// `Ctrl+d` `Ctrl+u`: 반 화면 아래·위 (보이는 곳과 커서를 같이)
    HalfPageDown,
    HalfPageUp,
    /// INSERT `Ctrl+w` `Ctrl+u`: 앞 단어·줄 지우기 (nvim: 입력을 시작한 곳에서 한 번 멈춘다)
    DeleteWordBack,
    DeleteLineBack,
    /// INSERT `Ctrl+t` `Ctrl+d`: 이 줄 들여쓰기·내어쓰기 (shiftwidth로 맞춘다)
    Indent,
    Dedent,
    /// INSERT `Ctrl+y`: 윗줄의 같은 열 글자
    CharAbove,
    /// `gi`: INSERT에서 마지막으로 나온 자리(마크 `'^`)에서 입력
    InsertLast,
    /// `R`: 바꿔 쓰기 모드로 (숫자면 나올 때 친 것을 되풀이해 덮는다)
    ReplaceMode,
    /// `U`: 마지막으로 바꾼 줄의 바꾸기를 모두 되돌린다 (`U`도 바꾸기라 다시 `U`면 되돌린 것을 되돌린다)
    UndoLine,
    /// 화면 스크롤 (screen.rs): `Ctrl+e` `Ctrl+y` 한 줄, `Ctrl+f` `Ctrl+b` 한 쪽
    ScrollLineDown,
    ScrollLineUp,
    ScrollPageDown,
    ScrollPageUp,
    /// `zt` `z<CR>`, `zz` `z.`, `zb` `z-`: 커서 줄을 위·가운데·아래로 (`_first`는 첫 글자로)
    ScrollTop,
    ScrollTopFirst,
    ScrollMiddle,
    ScrollMiddleFirst,
    ScrollBottom,
    ScrollBottomFirst,
    /// `z+` `z^`: 보이는 곳 바로 아래 줄을 맨 위로, 바로 위 줄을 맨 아래로
    ScrollBelowWindow,
    ScrollAboveWindow,
    /// 줄 옮기기 (LazyVim `<A-j>` `<A-k>`, `:move`): 커서 줄(visual이면 고른 줄들)을 숫자만큼 아래·위로. NORMAL·VISUAL·INSERT
    MoveLineDown,
    MoveLineUp,
}

impl Cmd {
    pub const ALL: &'static [Cmd] = &[
        Cmd::Insert,
        Cmd::Append,
        Cmd::AppendEnd,
        Cmd::InsertStart,
        Cmd::InsertCol1,
        Cmd::OpenBelow,
        Cmd::OpenAbove,
        Cmd::DeleteChar,
        Cmd::DeleteCharBack,
        Cmd::DeleteToEnd,
        Cmd::ChangeToEnd,
        Cmd::Substitute,
        Cmd::SubstituteLine,
        Cmd::YankToEnd,
        Cmd::PasteAfter,
        Cmd::PasteBefore,
        Cmd::PasteAfterMove,
        Cmd::PasteBeforeMove,
        Cmd::PasteAfterIndent,
        Cmd::PasteBeforeIndent,
        Cmd::Join,
        Cmd::JoinNoSpace,
        Cmd::ToggleCaseChar,
        Cmd::Increment,
        Cmd::Decrement,
        Cmd::IncrementSeq,
        Cmd::DecrementSeq,
        Cmd::Repeat,
        Cmd::Undo,
        Cmd::Redo,
        Cmd::UndoOlder,
        Cmd::UndoNewer,
        Cmd::VisualSwap,
        Cmd::VisualSwapCorner,
        Cmd::PasteAfterInner,
        Cmd::PasteBeforeInner,
        Cmd::YankTrim,
        Cmd::VisualReselect,
        Cmd::HalfPageDown,
        Cmd::HalfPageUp,
        Cmd::DeleteWordBack,
        Cmd::DeleteLineBack,
        Cmd::Indent,
        Cmd::Dedent,
        Cmd::CharAbove,
        Cmd::InsertLast,
        Cmd::UndoLine,
        Cmd::ReplaceMode,
        Cmd::ScrollLineDown,
        Cmd::ScrollLineUp,
        Cmd::ScrollPageDown,
        Cmd::ScrollPageUp,
        Cmd::ScrollTop,
        Cmd::ScrollTopFirst,
        Cmd::ScrollMiddle,
        Cmd::ScrollMiddleFirst,
        Cmd::ScrollBottom,
        Cmd::ScrollBottomFirst,
        Cmd::ScrollBelowWindow,
        Cmd::ScrollAboveWindow,
        Cmd::MoveLineDown,
        Cmd::MoveLineUp,
    ];

    /// 화면 스크롤 명령 (입력창·본문, screen.rs)
    pub fn is_scroll(self) -> bool {
        matches!(
            self,
            Cmd::HalfPageDown
                | Cmd::HalfPageUp
                | Cmd::ScrollLineDown
                | Cmd::ScrollLineUp
                | Cmd::ScrollPageDown
                | Cmd::ScrollPageUp
                | Cmd::ScrollTop
                | Cmd::ScrollTopFirst
                | Cmd::ScrollMiddle
                | Cmd::ScrollMiddleFirst
                | Cmd::ScrollBottom
                | Cmd::ScrollBottomFirst
                | Cmd::ScrollBelowWindow
                | Cmd::ScrollAboveWindow
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Cmd::Insert => "edit.insert",
            Cmd::Append => "edit.append",
            Cmd::AppendEnd => "edit.append_end",
            Cmd::InsertStart => "edit.insert_start",
            Cmd::InsertCol1 => "edit.insert_col1",
            Cmd::OpenBelow => "edit.open_below",
            Cmd::OpenAbove => "edit.open_above",
            Cmd::DeleteChar => "edit.delete_char",
            Cmd::DeleteCharBack => "edit.delete_char_back",
            Cmd::DeleteToEnd => "edit.delete_to_end",
            Cmd::ChangeToEnd => "edit.change_to_end",
            Cmd::Substitute => "edit.substitute",
            Cmd::SubstituteLine => "edit.substitute_line",
            Cmd::YankToEnd => "edit.yank_to_end",
            Cmd::PasteAfter => "edit.paste_after",
            Cmd::PasteBefore => "edit.paste_before",
            Cmd::PasteAfterMove => "edit.paste_after_move",
            Cmd::PasteBeforeMove => "edit.paste_before_move",
            Cmd::PasteAfterIndent => "edit.paste_after_indent",
            Cmd::PasteBeforeIndent => "edit.paste_before_indent",
            Cmd::Join => "edit.join",
            Cmd::JoinNoSpace => "edit.join_nospace",
            Cmd::ToggleCaseChar => "edit.toggle_case_char",
            Cmd::Increment => "edit.increment",
            Cmd::Decrement => "edit.decrement",
            Cmd::IncrementSeq => "edit.increment_seq",
            Cmd::DecrementSeq => "edit.decrement_seq",
            Cmd::Repeat => "edit.repeat",
            Cmd::Undo => "edit.undo",
            Cmd::Redo => "edit.redo",
            Cmd::UndoOlder => "edit.undo_older",
            Cmd::UndoNewer => "edit.undo_newer",
            Cmd::VisualSwap => "visual.swap",
            Cmd::VisualSwapCorner => "visual.swap_corner",
            Cmd::PasteAfterInner => "edit.paste_after_inner",
            Cmd::PasteBeforeInner => "edit.paste_before_inner",
            Cmd::YankTrim => "edit.yank_trim",
            Cmd::VisualReselect => "visual.reselect",
            Cmd::HalfPageDown => "scroll.half_down",
            Cmd::HalfPageUp => "scroll.half_up",
            Cmd::DeleteWordBack => "edit.delete_word_back",
            Cmd::DeleteLineBack => "edit.delete_line_back",
            Cmd::Indent => "edit.indent",
            Cmd::Dedent => "edit.dedent",
            Cmd::CharAbove => "edit.char_above",
            Cmd::InsertLast => "edit.insert_last",
            Cmd::UndoLine => "edit.undo_line",
            Cmd::ReplaceMode => "edit.replace_mode",
            Cmd::ScrollLineDown => "scroll.line_down",
            Cmd::ScrollLineUp => "scroll.line_up",
            Cmd::ScrollPageDown => "scroll.page_down",
            Cmd::ScrollPageUp => "scroll.page_up",
            Cmd::ScrollTop => "scroll.cursor_top",
            Cmd::ScrollTopFirst => "scroll.cursor_top_first",
            Cmd::ScrollMiddle => "scroll.cursor_middle",
            Cmd::ScrollMiddleFirst => "scroll.cursor_middle_first",
            Cmd::ScrollBottom => "scroll.cursor_bottom",
            Cmd::ScrollBottomFirst => "scroll.cursor_bottom_first",
            Cmd::ScrollBelowWindow => "scroll.below_window",
            Cmd::ScrollAboveWindow => "scroll.above_window",
            Cmd::MoveLineDown => "edit.move_line_down",
            Cmd::MoveLineUp => "edit.move_line_up",
        }
    }

    pub fn label(self) -> std::borrow::Cow<'static, str> {
        match self {
            Cmd::Insert => t!("edit.cmd_insert"),
            Cmd::Append => t!("edit.cmd_append"),
            Cmd::AppendEnd => t!("edit.cmd_append_end"),
            Cmd::InsertStart => t!("edit.cmd_insert_start"),
            Cmd::InsertCol1 => t!("edit.cmd_insert_col1"),
            Cmd::OpenBelow => t!("edit.cmd_open_below"),
            Cmd::OpenAbove => t!("edit.cmd_open_above"),
            Cmd::DeleteChar => t!("edit.cmd_delete_char"),
            Cmd::DeleteCharBack => t!("edit.cmd_delete_char_back"),
            Cmd::DeleteToEnd => t!("edit.cmd_delete_to_end"),
            Cmd::ChangeToEnd => t!("edit.cmd_change_to_end"),
            Cmd::Substitute => t!("edit.cmd_substitute"),
            Cmd::SubstituteLine => t!("edit.cmd_substitute_line"),
            Cmd::YankToEnd => t!("edit.cmd_yank_to_end"),
            Cmd::PasteAfter => t!("edit.cmd_paste_after"),
            Cmd::PasteBefore => t!("edit.cmd_paste_before"),
            Cmd::PasteAfterMove => t!("edit.cmd_paste_after_move"),
            Cmd::PasteBeforeMove => t!("edit.cmd_paste_before_move"),
            Cmd::PasteAfterIndent => t!("edit.cmd_paste_after_indent"),
            Cmd::PasteBeforeIndent => t!("edit.cmd_paste_before_indent"),
            Cmd::Join => t!("edit.cmd_join"),
            Cmd::JoinNoSpace => t!("edit.cmd_join_nospace"),
            Cmd::ToggleCaseChar => t!("edit.cmd_toggle_case_char"),
            Cmd::Increment => t!("edit.cmd_increment"),
            Cmd::Decrement => t!("edit.cmd_decrement"),
            Cmd::IncrementSeq => t!("edit.cmd_increment_seq"),
            Cmd::DecrementSeq => t!("edit.cmd_decrement_seq"),
            Cmd::Repeat => t!("edit.cmd_repeat"),
            Cmd::Undo => t!("edit.cmd_undo"),
            Cmd::Redo => t!("edit.cmd_redo"),
            Cmd::UndoOlder => t!("edit.cmd_undo_older"),
            Cmd::UndoNewer => t!("edit.cmd_undo_newer"),
            Cmd::VisualSwap => t!("edit.cmd_visual_swap"),
            Cmd::VisualSwapCorner => t!("edit.cmd_visual_swap_corner"),
            Cmd::PasteAfterInner => t!("edit.cmd_paste_after_inner"),
            Cmd::PasteBeforeInner => t!("edit.cmd_paste_before_inner"),
            Cmd::YankTrim => t!("edit.cmd_yank_trim"),
            Cmd::VisualReselect => t!("edit.cmd_visual_reselect"),
            Cmd::HalfPageDown => t!("edit.cmd_half_page_down"),
            Cmd::HalfPageUp => t!("edit.cmd_half_page_up"),
            Cmd::DeleteWordBack => t!("edit.cmd_delete_word_back"),
            Cmd::DeleteLineBack => t!("edit.cmd_delete_line_back"),
            Cmd::Indent => t!("edit.cmd_indent"),
            Cmd::Dedent => t!("edit.cmd_dedent"),
            Cmd::CharAbove => t!("edit.cmd_char_above"),
            Cmd::InsertLast => t!("edit.cmd_insert_last"),
            Cmd::UndoLine => t!("edit.cmd_undo_line"),
            Cmd::ReplaceMode => t!("edit.cmd_replace_mode"),
            Cmd::ScrollLineDown => t!("edit.cmd_scroll_line_down"),
            Cmd::ScrollLineUp => t!("edit.cmd_scroll_line_up"),
            Cmd::ScrollPageDown => t!("edit.cmd_scroll_page_down"),
            Cmd::ScrollPageUp => t!("edit.cmd_scroll_page_up"),
            Cmd::ScrollTop => t!("edit.cmd_scroll_top"),
            Cmd::ScrollTopFirst => t!("edit.cmd_scroll_top_first"),
            Cmd::ScrollMiddle => t!("edit.cmd_scroll_middle"),
            Cmd::ScrollMiddleFirst => t!("edit.cmd_scroll_middle_first"),
            Cmd::ScrollBottom => t!("edit.cmd_scroll_bottom"),
            Cmd::ScrollBottomFirst => t!("edit.cmd_scroll_bottom_first"),
            Cmd::ScrollBelowWindow => t!("edit.cmd_scroll_below_window"),
            Cmd::ScrollAboveWindow => t!("edit.cmd_scroll_above_window"),
            Cmd::MoveLineDown => t!("edit.cmd_move_line_down"),
            Cmd::MoveLineUp => t!("edit.cmd_move_line_up"),
        }
    }
}

/// visual 고르기의 종류 (`v`, `V`, `Ctrl+v`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualKind {
    Char,
    Line,
    /// 블록 (block.rs)
    Block,
}

/// 레지스터 (vim의 이름 없는 레지스터). 줄 단위면 글이 '\n'으로 끝난다 (nvim이 클립보드에 넣는 모양과 같다).
/// 블록이면 줄들을 '\n'으로 잇고 폭을 같이 둔다 (nvim `getregtype()`의 Ctrl+v 뒤 숫자)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Register {
    pub text: String,
    pub linewise: bool,
    pub block: Option<usize>,
}

impl Register {
    /// 시스템 클립보드에서 읽은 글: '\n'으로 끝나면 줄 단위 (nvim 클립보드 제공자와 같다)
    pub fn from_clipboard(text: String) -> Register {
        let linewise = text.ends_with('\n');
        Register { text, linewise, block: None }
    }

    pub fn chars(text: String) -> Register {
        Register { text, linewise: false, block: None }
    }

    pub fn lines(text: String) -> Register {
        Register { text, linewise: true, block: None }
    }
}

// ---- 글자·줄 ----

pub fn char_at(t: &str, p: usize) -> Option<char> {
    t.get(p..)?.chars().next()
}

/// 다음 글자 자리. 글자는 글자 모음(NFD 한글 `보` = 자모 둘, `é` = e + 결합 부호, ZWJ 그림 글자)이다 (nvim과 같다)
pub fn next(t: &str, p: usize) -> usize {
    t.get(p..).and_then(|s| s.graphemes(true).next()).map(|g| p + g.len()).unwrap_or(p)
}

pub fn prev(t: &str, p: usize) -> usize {
    t[..p].grapheme_indices(true).next_back().map(|(i, _)| i).unwrap_or(0)
}

/// p가 든 글자 모음의 처음 (커서가 모음 가운데에 서지 않게)
pub fn snap(t: &str, p: usize) -> usize {
    let mut p = p.min(t.len());
    while !t.is_char_boundary(p) {
        p -= 1;
    }
    let mut c = GraphemeCursor::new(p, t.len(), true);
    match c.is_boundary(t, 0) {
        Ok(false) => c.prev_boundary(t, 0).ok().flatten().unwrap_or(0),
        _ => p,
    }
}

/// 글자 모음들: (줄 안 위치, 폭)
fn clusters(s: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    s.grapheme_indices(true).map(|(i, g)| (i, cluster_width(g)))
}

pub fn line_start(t: &str, p: usize) -> usize {
    t[..p].rfind('\n').map(|i| i + 1).unwrap_or(0)
}

pub fn line_end(t: &str, p: usize) -> usize {
    t[p..].find('\n').map(|i| p + i).unwrap_or(t.len())
}

/// 몇째 줄인가 (0부터)
pub fn line_of(t: &str, p: usize) -> usize {
    t.as_bytes()[..p].iter().filter(|b| **b == b'\n').count()
}

pub fn line_count(t: &str) -> usize {
    t.as_bytes().iter().filter(|b| **b == b'\n').count() + 1
}

/// n째 줄의 처음 (없으면 글 길이)
pub fn nth_line_start(t: &str, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    t.match_indices('\n').nth(n - 1).map(|(i, _)| i + 1).unwrap_or(t.len())
}

fn blank(c: char) -> bool {
    c.is_whitespace()
}

/// 줄 안의 공백 (스페이스·탭)
pub fn is_space(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// 줄의 첫 공백 아닌 글자 (모두 공백이면 줄 끝)
pub fn first_nonblank(t: &str, ls: usize) -> usize {
    let le = line_end(t, ls);
    t[ls..le].char_indices().find(|(_, c)| !blank(*c)).map(|(i, _)| ls + i).unwrap_or(le)
}

/// 줄 처음부터 p까지의 화면 칸 수
/// 화면 열 vcol에서 시작하는 글자의 폭: 탭은 다음 tabstop까지, 그 밖은 글자 모음의 폭 (nvim win_charsize)
pub fn width_at(vcol: usize, g: &str) -> usize {
    if g == "\t" {
        TABSTOP - vcol % TABSTOP
    } else {
        cluster_width(g)
    }
}

/// 줄 안 화면 열. 탭은 다음 tabstop까지 (nvim virtcol: `j` `k`가 탭 줄에서 nvim과 같은 글자로 간다)
pub fn col_of(t: &str, p: usize) -> usize {
    t[line_start(t, p)..p].graphemes(true).fold(0, |w, g| w + width_at(w, g))
}

/// 줄 처음 ls에서 화면 열 col을 덮는 글자의 위치 (줄이 짧으면 줄 끝)
pub fn pos_at_col(t: &str, ls: usize, col: usize) -> usize {
    let le = line_end(t, ls);
    let mut w = 0;
    for (i, g) in t[ls..le].grapheme_indices(true) {
        let cw = width_at(w, g);
        if w + cw > col {
            return ls + i;
        }
        w += cw;
    }
    le
}

/// normal 모드의 커서: 빈 줄이 아니면 줄 끝('\n' 자리)에 있을 수 없다 (마지막 글자 위로). 글자 가운데면 그 글자의 처음으로
/// (nvim check_cursor. 실행 취소가 다른 글의 바이트 열을 이 글에 쓸 때 그렇다)
pub fn clamp_normal(t: &str, p: usize) -> usize {
    let p = snap(t, p);
    let (ls, le) = (line_start(t, p), line_end(t, p));
    if p >= le && le > ls {
        prev(t, le)
    } else {
        p
    }
}

// ---- 들여쓰기 ----

/// 탭 폭 (nvim 기본 tabstop)
pub const TABSTOP: usize = 8;

/// 들여쓰기 칸 수와 들여쓰기 끝 (줄 처음 ls의 공백·탭)
pub fn indent_of(t: &str, ls: usize) -> (usize, usize) {
    let mut w = 0;
    let mut end = ls;
    for (i, c) in t[ls..line_end(t, ls)].char_indices() {
        match c {
            ' ' => w += 1,
            '\t' => w += TABSTOP - w % TABSTOP,
            _ => return (w, ls + i),
        }
        end = ls + i + 1;
    }
    (w, end)
}

/// 들여쓰기 글 (expandtab: 공백만)
pub fn indent_str(w: usize) -> String {
    " ".repeat(w)
}

// ---- 단어 ----

/// nvim `utf_class`의 갈래 표 (mbyte.c). (처음, 끝, 갈래). 0 공백, 1 기호, 2 낱말 글자, 그 밖은 문자 갈래
/// Taken, with one range split, from Neovim 0.11 `src/nvim/mbyte.c` `utf_class` (Vim license). See THIRD-PARTY-NOTICES.md.
const CLASSES: &[(u32, u32, u32)] = &[
    (0x037e, 0x037e, 1),
    (0x0387, 0x0387, 1),
    (0x055a, 0x055f, 1),
    (0x0589, 0x0589, 1),
    (0x05be, 0x05be, 1),
    (0x05c0, 0x05c0, 1),
    (0x05c3, 0x05c3, 1),
    (0x05f3, 0x05f4, 1),
    (0x060c, 0x060c, 1),
    (0x061b, 0x061b, 1),
    (0x061f, 0x061f, 1),
    (0x066a, 0x066d, 1),
    (0x06d4, 0x06d4, 1),
    (0x0700, 0x070d, 1),
    (0x0964, 0x0965, 1),
    (0x0970, 0x0970, 1),
    (0x0df4, 0x0df4, 1),
    (0x0e4f, 0x0e4f, 1),
    (0x0e5a, 0x0e5b, 1),
    (0x0f04, 0x0f12, 1),
    (0x0f3a, 0x0f3d, 1),
    (0x0f85, 0x0f85, 1),
    (0x104a, 0x104f, 1),
    (0x10fb, 0x10fb, 1),
    (0x1361, 0x1368, 1),
    (0x166d, 0x166e, 1),
    (0x1680, 0x1680, 0),
    (0x169b, 0x169c, 1),
    (0x16eb, 0x16ed, 1),
    (0x1735, 0x1736, 1),
    (0x17d4, 0x17dc, 1),
    (0x1800, 0x180a, 1),
    (0x2000, 0x200b, 0),
    (0x200c, 0x2027, 1),
    (0x2028, 0x2029, 0),
    (0x202a, 0x202e, 1),
    (0x202f, 0x202f, 0),
    (0x2030, 0x205e, 1),
    (0x205f, 0x205f, 0),
    (0x2060, 0x206f, 1),
    (0x2070, 0x207f, 0x2070),
    (0x2080, 0x2094, 0x2080),
    (0x20a0, 0x27ff, 1),
    (0x2800, 0x28ff, 0x2800),
    (0x2900, 0x2998, 1),
    (0x29d8, 0x29db, 1),
    (0x29fc, 0x29fd, 1),
    (0x2e00, 0x2e7f, 1),
    (0x3000, 0x3000, 0),
    (0x3001, 0x3020, 1),
    (0x3030, 0x3030, 1),
    (0x303d, 0x303d, 1),
    (0x3040, 0x309f, 0x3040),
    (0x30a0, 0x30ff, 0x30a0),
    (0x3300, 0x9fff, 0x4e00),
    (0xac00, 0xd7a3, 0xac00),
    (0xf900, 0xfaff, 0x4e00),
    (0xfd3e, 0xfd3f, 1),
    (0xfe30, 0xfe6b, 1),
    (0xff00, 0xff0f, 1),
    (0xff1a, 0xff20, 1),
    (0xff3b, 0xff40, 1),
    (0xff5b, 0xff65, 1),
    (0x1d000, 0x1d24f, 1),
    (0x1d400, 0x1d7ff, 1),
    (0x1f000, 0x1f2ff, 1),
    (0x1f300, 0x1f9ff, 1),
    (0x20000, 0x2a6df, 0x4e00),
    (0x2a700, 0x2b73f, 0x4e00),
    (0x2b740, 0x2b81f, 0x4e00),
    (0x2f800, 0x2fa1f, 0x4e00),
];

/// 그림 글자 (nvim은 갈래 3)
fn is_emoji(c: u32) -> bool {
    matches!(c, 0x1f300..=0x1f5ff | 0x1f600..=0x1f64f | 0x1f680..=0x1f6ff | 0x1f900..=0x1f9ff | 0x1fa70..=0x1faff | 0x2600..=0x26ff | 0x2700..=0x27bf)
}

/// 글자 갈래 (nvim `utf_class`): 0 공백, 1 기호, 2 낱말 글자(영문·숫자·`_`·라틴 글자), 3 그림 글자, 그 밖은 문자 갈래
/// (한글 음절 0xac00, 히라가나 0x3040, 가타카나 0x30a0, 한자 0x4e00 등). WORD면 공백(0)과 나머지(1)뿐
fn class(c: char, big: bool) -> u32 {
    if blank(c) || c == '\0' || c == '\u{a0}' {
        return 0;
    }
    if big {
        return 1;
    }
    let u = c as u32;
    if u < 0x100 {
        // iskeyword 기본값 @,48-57,_,192-255
        return if c.is_ascii_alphanumeric() || c == '_' || (0xc0..=0xff).contains(&u) && u != 0xd7 && u != 0xf7 { 2 } else { 1 };
    }
    if is_emoji(u) {
        return 3;
    }
    CLASSES.iter().find(|(a, b, _)| (*a..=*b).contains(&u)).map(|(_, _, k)| *k).unwrap_or(2)
}

/// 낱말 갈래 (찾기 `*` `#`의 낱말 경계 search.rs, 자동완성 complete.rs): 0 공백, 1 기호, 2 이상은 낱말 글자의 갈래
pub fn word_class(c: char) -> u32 {
    class(c, false)
}

fn class_at(t: &str, p: usize, big: bool) -> u32 {
    char_at(t, p).map(|c| class(c, big)).unwrap_or(0)
}

/// 빈 줄의 자리인가 (p가 '\n'이고 그 줄에 다른 글자가 없다)
fn empty_line_at(t: &str, p: usize) -> bool {
    char_at(t, p) == Some('\n') && line_start(t, p) == p
}

/// 빈 줄인가 (공백만 있는 줄은 빈 줄이 아니다: vim 문단과 같다)
fn line_empty(t: &str, l: usize) -> bool {
    let ls = nth_line_start(t, l);
    line_end(t, ls) == ls
}

/// 공백만 있는 줄인가 (텍스트 객체 `ip`의 빈 줄)
fn line_white(t: &str, l: usize) -> bool {
    let ls = nth_line_start(t, l);
    t[ls..line_end(t, ls)].chars().all(is_space)
}

/// `}`: 다음 빈 줄의 처음 (지금 빈 줄 위면 그 빈 줄들을 지나서). 없으면 글 끝
fn paragraph_next(t: &str, p: usize) -> usize {
    let last = line_count(t) - 1;
    let mut l = line_of(t, p);
    while l <= last && line_empty(t, l) {
        l += 1;
    }
    while l <= last && !line_empty(t, l) {
        l += 1;
    }
    if l > last {
        t.len()
    } else {
        nth_line_start(t, l)
    }
}

/// `{`: 앞 빈 줄의 처음. 없으면 글 처음
fn paragraph_prev(t: &str, p: usize) -> usize {
    let mut l = line_of(t, p) as isize;
    while l >= 0 && line_empty(t, l as usize) {
        l -= 1;
    }
    while l >= 0 && !line_empty(t, l as usize) {
        l -= 1;
    }
    if l < 0 {
        0
    } else {
        nth_line_start(t, l as usize)
    }
}

/// `w`: 다음 단어의 처음. 빈 줄에서도 멈춘다. 다음 단어가 없으면 글 끝
fn word_next(t: &str, p: usize, big: bool) -> usize {
    let end = t.len();
    if p >= end {
        return end;
    }
    let mut i = p;
    let c0 = class_at(t, i, big);
    if c0 != 0 {
        while i < end && class_at(t, i, big) == c0 {
            i = next(t, i);
        }
    }
    while i < end {
        match char_at(t, i) {
            Some('\n') => {
                i = next(t, i);
                if i < end && char_at(t, i) == Some('\n') {
                    return i;
                }
            }
            Some(c) if blank(c) => i = next(t, i),
            _ => break,
        }
    }
    i
}

/// `b`: 앞 단어의 처음 (지금 단어 가운데면 그 단어의 처음). 빈 줄에서도 멈춘다
fn word_prev(t: &str, p: usize, big: bool) -> usize {
    if p == 0 {
        return 0;
    }
    let mut i = prev(t, p);
    loop {
        let c = char_at(t, i).unwrap_or(' ');
        if !blank(c) {
            break;
        }
        if empty_line_at(t, i) {
            return i;
        }
        if i == 0 {
            return 0;
        }
        i = prev(t, i);
    }
    let c0 = class_at(t, i, big);
    while i > 0 {
        let q = prev(t, i);
        if class_at(t, q, big) != c0 {
            break;
        }
        i = q;
    }
    i
}

/// `e`: 단어의 끝 글자. `stop`이면 이미 단어 끝에 있을 때 움직이지 않는다 (`cw`). 다음 단어가 없으면 그대로
fn word_end(t: &str, p: usize, big: bool, stop: bool) -> usize {
    let end = t.len();
    if p >= end {
        return p;
    }
    let mut i = p;
    if !(stop && class_at(t, p, big) != 0) {
        i = next(t, i);
        while i < end && class_at(t, i, big) == 0 {
            i = next(t, i);
        }
        if i >= end {
            return p;
        }
    }
    let c0 = class_at(t, i, big);
    loop {
        let n = next(t, i);
        if n >= end || class_at(t, n, big) != c0 {
            return i;
        }
        i = n;
    }
}

/// 단어 끝 다음 칸 (셸·macOS Option+→): 단어 안(끝 글자 위 포함)이면 그 단어, 공백이면 다음 단어의 끝 글자 다음.
/// 단어 갈래는 nvim과 같다 (`한글abc`는 두 단어). 다음 단어가 없으면 글 끝
fn word_end_after(t: &str, p: usize) -> usize {
    let e = word_end(t, p, false, true);
    if class_at(t, e, false) == 0 {
        t.len()
    } else {
        next(t, e)
    }
}

/// `ge`: 앞 단어의 끝 글자 (nvim `bckend_word`). 빈 줄에서도 멈춘다. 글 처음이면 None
fn word_end_prev(t: &str, p: usize, big: bool) -> Option<usize> {
    if p == 0 {
        return None;
    }
    let s = class_at(t, p, big);
    let mut i = prev(t, p);
    if s != 0 {
        while class_at(t, i, big) == s {
            if i == 0 {
                return Some(0);
            }
            i = prev(t, i);
        }
    }
    while class_at(t, i, big) == 0 {
        if empty_line_at(t, i) || i == 0 {
            break;
        }
        i = prev(t, i);
    }
    Some(i)
}

// ---- 글자 찾기·괄호·문장 ----

/// `f F t T`: count째 글자 (flash.nvim char 모드: 줄을 넘어 찾는다, 끝에서 돌지 않는다. 하나라도 모자라면 None).
/// `t`는 찾은 글자 바로 앞, `T`는 바로 뒤에 선다: 그 자리가 줄바꿈이면 (찾은 글자가 줄 처음·끝) 설 곳이 아니라 건너뛴다 (flash의 `.\ze글자`).
/// 처음 친 `t` `T`는 커서 자리도 설 곳으로 친다 (바로 옆이 그 글자면 움직이지 않는다), 되풀이(`skip`)면 그 다음 것
pub fn find_char(t: &str, p: usize, f: Find, count: usize) -> Option<usize> {
    let mut q = p;
    for i in 0..count {
        // 처음 한 번만 커서 자리를 설 곳으로 친다 (`t` `T`를 처음 칠 때. f F는 늘 커서 다음부터)
        let here = f.till && !f.skip && i == 0;
        let found = if f.forward { find_next(t, q, f, here) } else { find_prev(t, q, f, here) };
        q = match found {
            Some(x) => x,
            // 돌아 찾기: 반대쪽 끝에서 (커서 자리 것도 될 수 있다: vim searchpos의 wrapscan)
            None if f.wrap => {
                let all = t.char_indices().filter(|(_, c)| f.hits(*c)).filter_map(|(i, _)| land_of(t, i, f));
                if f.forward { all.min()? } else { all.max()? }
            }
            None => return None,
        };
    }
    Some(q)
}

/// q 앞의 마지막 설 곳 (찾는 쪽과 상관없이 뒤로, 돌지 않는다): flash가 반대쪽으로 간 뒤 돌아 찾기를 켤지 볼 때
pub fn find_back(t: &str, q: usize, f: Find) -> Option<usize> {
    find_prev(t, q, f, false)
}

/// 찾은 글자 자리 occ의 설 곳: `f` `F`는 그 글자, `t`는 앞 글자, `T`는 뒤 글자 (처음 키의 모양). 설 곳이 줄바꿈·글 끝이면 없다 (flash의
/// `.\ze글자`·`글자\zs.`)
fn land_of(t: &str, occ: usize, f: Find) -> Option<usize> {
    if !f.till {
        return Some(occ);
    }
    let l = if f.motion_forward {
        if occ == 0 {
            return None;
        }
        prev(t, occ)
    } else {
        next(t, occ)
    };
    (l < t.len() && char_at(t, l) != Some('\n')).then_some(l)
}

/// 설 곳이 q 뒤(here면 q도)인 첫 것. 설 곳은 찾은 글자에서 한 글자 안이라 q 앞 글자부터 본다
fn find_next(t: &str, q: usize, f: Find, here: bool) -> Option<usize> {
    let from = if q > 0 { prev(t, q) } else { 0 };
    t[from..].char_indices().filter(|(_, c)| f.hits(*c)).find_map(|(i, _)| land_of(t, from + i, f).filter(|l| *l > q || (here && *l == q)))
}

/// 설 곳이 q 앞(here면 q도)인 마지막 것. q 뒤 글자까지 본다
fn find_prev(t: &str, q: usize, f: Find, here: bool) -> Option<usize> {
    let end = next(t, next(t, q).min(t.len())).min(t.len());
    t[..end].char_indices().rev().filter(|(_, c)| f.hits(*c)).find_map(|(i, _)| land_of(t, i, f).filter(|l| *l < q || (here && *l == q)))
}

fn pair_of(c: char) -> Option<(char, char, bool)> {
    match c {
        '(' => Some(('(', ')', true)),
        ')' => Some(('(', ')', false)),
        '[' => Some(('[', ']', true)),
        ']' => Some(('[', ']', false)),
        '{' => Some(('{', '}', true)),
        '}' => Some(('{', '}', false)),
        _ => None,
    }
}

/// 괄호 p의 짝 (겹친 괄호를 센다)
fn match_at(t: &str, p: usize) -> Option<usize> {
    let (open, close, fwd) = pair_of(char_at(t, p)?)?;
    let mut depth = 0usize;
    if fwd {
        for (i, c) in t[p..].char_indices() {
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(p + i);
                }
            }
        }
    } else {
        for (i, c) in t[..=p].char_indices().rev() {
            if c == close {
                depth += 1;
            } else if c == open {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
    }
    None
}

/// `%`: 커서나 그 뒤(같은 줄)의 첫 괄호의 짝
fn match_pair(t: &str, p: usize) -> Option<usize> {
    let le = line_end(t, p);
    let (i, _) = t[p..le].char_indices().find(|(_, c)| pair_of(*c).is_some())?;
    match_at(t, p + i)
}

/// 문장이 시작하는 곳들 (`:h sentence`): 글 처음, 빈 줄, 빈 줄 뒤 첫 글자, `.` `!` `?`(뒤에 `)` `]` `"` `'`가 붙어도 된다)
/// 다음 공백·줄 끝 뒤의 첫 글자
fn sentence_starts(t: &str) -> Vec<usize> {
    let mut out = vec![];
    let mut want = true;
    let mut ended = false;
    let chars: Vec<(usize, char)> = t.char_indices().collect();
    let mut k = 0;
    while k < chars.len() {
        let (i, c) = chars[k];
        if empty_line_at(t, i) {
            out.push(i);
            want = true;
            ended = false;
            k += 1;
            continue;
        }
        if blank(c) {
            if ended {
                want = true;
                ended = false;
            }
            k += 1;
            continue;
        }
        if want {
            out.push(i);
            want = false;
        }
        ended = false;
        if matches!(c, '.' | '!' | '?') {
            let mut j = k + 1;
            while j < chars.len() && matches!(chars[j].1, ')' | ']' | '"' | '\'') {
                j += 1;
            }
            if j >= chars.len() || blank(chars[j].1) {
                ended = true;
                k = j;
                continue;
            }
        }
        k += 1;
    }
    out
}

fn sentence_next(t: &str, p: usize) -> usize {
    sentence_starts(t).into_iter().find(|s| *s > p).unwrap_or(t.len())
}

fn sentence_prev(t: &str, p: usize) -> usize {
    sentence_starts(t).into_iter().rev().find(|s| *s < p).unwrap_or(0)
}

// ---- 화면 줄 ----

/// 글 줄 ls의 화면 줄 처음들 (폭 width로 글자 단위로 감는다. input.rs `layout_hl`과 같다)
fn screen_rows(t: &str, ls: usize, width: usize) -> Vec<usize> {
    let mut rows = vec![ls];
    let mut row = 0;
    for (b, r, _, _) in drawn_cells(t, ls, width) {
        if r > row {
            rows.push(b);
            row = r;
        }
    }
    rows
}

/// 입력창이 글을 화면 줄로 감는 규칙 (그리기 `TextInput::layout_paint`·화면 줄 이동·스크롤이 같이 쓴다): 화면 열 col에서 폭 cw인 글자가
/// 줄에 들어가지 않으면 다음 화면 줄 처음으로 (넓은 글자는 그 앞 빈칸을 남긴다). 탭도 글자 폭(한 칸)이다
pub fn wraps_before(col: usize, cw: usize, width: usize) -> bool {
    width > 0 && col > 0 && col + cw > width
}

/// 글 줄 처음 ls부터 그린 대로 글자마다 (바이트, 화면 줄, 줄 안 화면 열, 폭)
fn drawn_cells(t: &str, ls: usize, width: usize) -> Vec<(usize, usize, usize, usize)> {
    let (mut row, mut col) = (0, 0);
    clusters(&t[ls..line_end(t, ls)])
        .map(|(i, cw)| {
            if wraps_before(col, cw, width) {
                row += 1;
                col = 0;
            }
            col += cw;
            (ls + i, row, col - cw, cw)
        })
        .collect()
}

/// 글 전체의 화면 줄 처음들 (폭 width, 0이면 글 줄)
pub fn all_screen_rows(t: &str, width: usize) -> Vec<usize> {
    let mut rows = vec![];
    let mut ls = 0;
    loop {
        if width == 0 {
            rows.push(ls);
        } else {
            rows.extend(screen_rows(t, ls, width));
        }
        let le = line_end(t, ls);
        if le >= t.len() {
            return rows;
        }
        ls = le + 1;
    }
}

/// p가 든 화면 줄 `[s, e)`과 그 글 줄의 화면 줄들, 몇째인가
fn screen_row(t: &str, p: usize, width: usize) -> (usize, usize, Vec<usize>, usize) {
    let ls = line_start(t, p);
    let rows = screen_rows(t, ls, width);
    let r = rows.partition_point(|s| *s <= p).saturating_sub(1);
    let e = rows.get(r + 1).copied().unwrap_or(line_end(t, ls));
    (rows[r], e, rows, r)
}

/// 화면 줄 `[s, e)`에서 화면 열 col (줄 처음부터)을 덮는 글자 (짧으면 끝 글자)
fn pos_in_row(t: &str, s: usize, e: usize, col: usize) -> usize {
    let mut w = 0;
    let mut last = s;
    for (i, cw) in clusters(&t[s..e]) {
        last = s + i;
        if w + cw > col {
            return last;
        }
        w += cw;
    }
    if e > s {
        last
    } else {
        s
    }
}

/// 글 줄 처음 ls부터 글자마다 (바이트, 화면 열 처음, 폭)과 줄 전체 칸 수, 화면 줄 수: 그린 화면 줄([`drawn_cells`])을 줄마다 폭 width를
/// 다 쓴 것으로 이어 센다 (화면 줄 끝에 들어가지 않아 다음 줄로 간 넓은 글자 앞 빈칸도 센다, nvim virtcol처럼). 탭은 그린 대로 한 칸
/// (입력창은 탭을 tabstop으로 그리지 않는다: 숫자를 준 `j` `k`의 글 줄 이동은 nvim처럼 tabstop으로 센다, `col_of`)
fn vcells(t: &str, ls: usize, width: usize) -> (Vec<(usize, usize, usize)>, usize, usize) {
    let cells = drawn_cells(t, ls, width);
    let (rows, end) = cells.last().map_or((1, 0), |&(_, r, c, w)| (r + 1, r * width + c + w));
    (cells.into_iter().map(|(b, r, c, w)| (b, r * width + c, w)).collect(), end, rows)
}

/// 글 줄 처음부터 센 p의 화면 열 ([`vcells`]: 그린 화면 줄을 이어 센다)
pub fn screen_vcol(t: &str, p: usize, width: usize) -> usize {
    let (cells, total, _) = vcells(t, line_start(t, p), width);
    cells.iter().find(|c| c.0 == p).map_or(total, |c| c.1)
}

/// 화면 줄 이동이 지킨 열 w(그린 칸, [`screen_vcol`]처럼 센다)를 글 줄 이동의 열([`col_of`]: 탭은 tabstop까지)로: p가 든 글 줄에서 그 칸의
/// 글자 자리로 센다. 줄 끝 너머는 너머만큼 (짧은 줄을 지나도 긴 줄의 열로 돌아오게)
pub fn screen_to_col(t: &str, p: usize, w: usize, width: usize) -> usize {
    let ls = line_start(t, p);
    let (cells, total, _) = vcells(t, ls, width);
    if w >= total {
        return col_of(t, line_end(t, ls)) + (w - total);
    }
    let (q, v, cw) = cells[cells.partition_point(|c| c.1 <= w).saturating_sub(1)];
    col_of(t, q) + (w - v).min(cw.saturating_sub(1))
}

/// [`screen_to_col`]의 반대: 글 줄 이동이 지킨 열 w를 p가 든 글 줄의 그린 칸으로
pub fn col_to_screen(t: &str, p: usize, w: usize, width: usize) -> usize {
    let ls = line_start(t, p);
    let (cells, total, _) = vcells(t, ls, width);
    let end = col_of(t, line_end(t, ls));
    if w >= end {
        return total + (w - end);
    }
    let q = pos_at_col(t, ls, w);
    cells.iter().find(|c| c.0 == q).map_or(total, |&(_, v, cw)| v + (w - col_of(t, q)).min(cw.saturating_sub(1)))
}

/// p가 든 글 줄의 화면 줄 수 (폭 width, 입력창이 그린 대로)
pub fn line_rows(t: &str, p: usize, width: usize) -> usize {
    if width == 0 {
        return 1;
    }
    vcells(t, line_start(t, p), width).2
}

/// 글 줄 처음 ls에서 화면 열 vc([`screen_vcol`]과 같이 센다)를 덮는 글자 (nvim coladvance). 줄 끝 너머면 줄 끝,
/// 감긴 줄 끝의 빈칸(넓은 글자가 다음 줄로 갔다)이면 그 앞 글자
fn pos_at_vcol(t: &str, ls: usize, vc: usize, width: usize) -> usize {
    let (cells, total, _) = vcells(t, ls, width);
    if vc >= total {
        return line_end(t, ls);
    }
    let k = cells.partition_point(|c| c.1 <= vc);
    cells.get(k.saturating_sub(1)).map(|c| c.0).unwrap_or(ls)
}

/// `gj` `gk` (nvim nv_screengo): 지킬 열 `want`(글 줄 처음부터 센 화면 열, 감긴 줄을 이어 센다. `usize::MAX`면 줄 끝 `$`)에서
/// 화면 줄 폭만큼 더하고 빼며 간다. 글 줄을 넘으면 다음 줄은 그 줄 안의 열로, 앞 줄은 그 마지막 화면 줄로.
/// (간 자리, 새 지킬 열). 한 화면 줄도 못 가면 None
pub fn screen_go(t: &str, p: usize, down: bool, n: usize, want: usize, width: usize) -> Option<(usize, usize)> {
    if width == 0 {
        let q = motion(t, p, if down { Motion::Down } else { Motion::Up }, Some(n), want, 0)?;
        return Some((q, want));
    }
    // 마지막 화면 줄 끝까지의 칸 (nvim의 n)
    let span = |ls: usize| line_rows(t, ls, width) * width;
    let mut ls = line_start(t, p);
    let atend = want == usize::MAX;
    let mut cw = if atend {
        // 줄 끝에 붙어 간다: 화면 줄의 마지막 열
        let vc = screen_vcol(t, p, width);
        let mut c = width - 1;
        if vc > c {
            c += ((vc - c - 1) / width + 1) * width;
        }
        c
    } else {
        let lim = span(ls);
        let mut c = want;
        while c >= lim {
            c -= width;
        }
        c
    };
    let mut moved = false;
    for _ in 0..n {
        if down {
            if cw + width < span(ls) {
                cw += width;
            } else {
                let le = line_end(t, ls);
                if le >= t.len() {
                    break;
                }
                ls = le + 1;
                cw %= width;
            }
        } else if cw >= width {
            cw -= width;
        } else {
            if ls == 0 {
                break;
            }
            ls = line_start(t, ls - 1);
            cw += span(ls) - width;
        }
        moved = true;
    }
    moved.then(|| (pos_at_vcol(t, ls, cw, width), if atend { usize::MAX } else { cw }))
}

// ---- 이동 ----

/// 이동한 자리. 움직일 수 없으면 None (줄 처음에서 `h`, 끝 줄에서 `j`).
/// `want`는 세로 이동이 지킬 화면 열, `width`는 화면 줄 폭(0이면 글 줄). `count`가 None이면 1 (`gg`·`G`는 처음·끝 줄)
pub fn motion(t: &str, p: usize, m: Motion, count: Option<usize>, want: usize, width: usize) -> Option<usize> {
    let n = count.unwrap_or(1).max(1);
    let last = line_count(t) - 1;
    let line = line_of(t, p);
    let to_line = |l: usize| pos_at_col(t, nth_line_start(t, l), want);
    let repeat = |f: &dyn Fn(usize) -> usize| {
        let mut q = p;
        for _ in 0..n {
            q = f(q);
        }
        q
    };
    let ls = line_start(t, p);
    let q = match m {
        Motion::Left => {
            if p <= ls {
                return None;
            }
            let mut q = p;
            for _ in 0..n {
                if q <= ls {
                    break;
                }
                q = prev(t, q);
            }
            q
        }
        Motion::Right => {
            let le = line_end(t, p);
            if p >= le {
                return None;
            }
            let mut q = p;
            for _ in 0..n {
                if q >= le {
                    break;
                }
                q = next(t, q);
            }
            q
        }
        Motion::LeftWrap => {
            let mut q = p;
            for _ in 0..n {
                if q == 0 {
                    break;
                }
                let qs = line_start(t, q);
                q = if q > qs {
                    prev(t, q)
                } else {
                    // 앞 줄의 끝 글자 (빈 줄이면 그 자리)
                    let pl = line_start(t, q - 1);
                    if q - 1 > pl {
                        prev(t, q - 1)
                    } else {
                        pl
                    }
                };
            }
            q
        }
        Motion::Up => {
            if line == 0 {
                return None;
            }
            to_line(line.saturating_sub(n))
        }
        Motion::Down => {
            if line >= last {
                return None;
            }
            to_line((line + n).min(last))
        }
        // 연산자 범위 등 글 줄로 볼 때 (normal·visual의 이동은 UiState가 `display`로 먼저 바꾼다)
        Motion::DisplayDown | Motion::DisplayUp => {
            return motion(t, p, if m == Motion::DisplayDown { Motion::Down } else { Motion::Up }, count, want, width);
        }
        Motion::NextLineFirst | Motion::LineFirstDown => {
            let k = if m == Motion::NextLineFirst { n } else { n - 1 };
            if line + k > last {
                return None;
            }
            first_nonblank(t, nth_line_start(t, line + k))
        }
        Motion::PrevLineFirst => {
            if line < n {
                return None;
            }
            first_nonblank(t, nth_line_start(t, line - n))
        }
        Motion::WordNext => repeat(&|q| word_next(t, q, false)),
        Motion::BigWordNext => repeat(&|q| word_next(t, q, true)),
        Motion::WordPrev => repeat(&|q| word_prev(t, q, false)),
        Motion::BigWordPrev => repeat(&|q| word_prev(t, q, true)),
        Motion::WordEnd => repeat(&|q| word_end(t, q, false, false)),
        Motion::BigWordEnd => repeat(&|q| word_end(t, q, true, false)),
        Motion::WordEndAfter => repeat(&|q| word_end_after(t, q)),
        Motion::WordEndPrev | Motion::BigWordEndPrev => {
            let big = m == Motion::BigWordEndPrev;
            let mut q = p;
            for _ in 0..n {
                q = word_end_prev(t, q, big)?;
            }
            q
        }
        Motion::LineStart => ls,
        Motion::FirstChar => first_nonblank(t, ls),
        Motion::LineEnd => {
            // 숫자면 그만큼 아래 줄의 끝. 끝 글자(빈 줄이면 줄 처음)에 선다
            let ls = nth_line_start(t, (line + n - 1).min(last));
            let le = line_end(t, ls);
            if le > ls {
                prev(t, le)
            } else {
                ls
            }
        }
        Motion::LastNonBlank => {
            if line + n - 1 > last {
                return None;
            }
            let ls = nth_line_start(t, line + n - 1);
            let le = line_end(t, ls);
            t[ls..le].char_indices().rev().find(|(_, c)| !is_space(*c)).map(|(i, _)| ls + i).unwrap_or(ls)
        }
        Motion::Column => {
            let le = line_end(t, ls);
            let q = pos_at_col(t, ls, n - 1);
            if q >= le && le > ls {
                prev(t, le)
            } else {
                q
            }
        }
        Motion::Byte => {
            let mut q = (n - 1).min(t.len());
            while !t.is_char_boundary(q) {
                q -= 1;
            }
            q
        }
        Motion::ParagraphNext => repeat(&|q| paragraph_next(t, q)),
        Motion::ParagraphPrev => repeat(&|q| paragraph_prev(t, q)),
        Motion::SentenceNext => repeat(&|q| sentence_next(t, q)),
        Motion::SentencePrev => repeat(&|q| sentence_prev(t, q)),
        Motion::MatchPair => match count {
            // N%: 그 퍼센트 줄 (nvim: (N * 줄 수 + 99) / 100)
            Some(c) => {
                if c > 100 {
                    return None;
                }
                let l = (c * (last + 1)).div_ceil(100).max(1) - 1;
                to_line(l.min(last))
            }
            None => match_pair(t, p)?,
        },
        Motion::FirstLine => to_line(count.map(|c| c.max(1) - 1).unwrap_or(0).min(last)),
        Motion::LastLine => to_line(count.map(|c| c.max(1) - 1).unwrap_or(last).min(last)),
        // normal `Ctrl+Home`은 `gg`처럼 열을 지킨다 (INSERT는 input.rs가 글 처음으로)
        Motion::BufferStart => to_line(0),
        Motion::BufferEnd => t.len(),
        Motion::Find(f) => find_char(t, p, f, n)?,
        Motion::RepeatFind | Motion::RepeatFindBack | Motion::WindowTop | Motion::WindowMiddle | Motion::WindowBottom | Motion::SearchNext | Motion::SearchPrev => return None,
        Motion::GotoLine(l) => to_line(l.min(last)),
        Motion::Pos(q) => {
            let mut q = q.min(t.len());
            while !t.is_char_boundary(q) {
                q -= 1;
            }
            q
        }
        Motion::LineFirst(l) => first_nonblank(t, nth_line_start(t, l.min(last))),
        Motion::UnmatchedOpen(open) => {
            let close = if open == '{' { '}' } else { ')' };
            let mut q = p;
            for _ in 0..n {
                q = unmatched_open(t, q, open, close)?;
            }
            q
        }
        Motion::UnmatchedClose(close) => {
            let open = if close == '}' { '{' } else { '(' };
            let mut q = p;
            for _ in 0..n {
                q = unmatched_close(t, next(t, q), open, close)?;
            }
            q
        }
        Motion::ScreenDown | Motion::ScreenUp if width == 0 => {
            return motion(t, p, if m == Motion::ScreenDown { Motion::Down } else { Motion::Up }, count, want, 0);
        }
        Motion::ScreenDown | Motion::ScreenUp => screen_go(t, p, m == Motion::ScreenDown, n, want, width)?.0,
        Motion::ScreenLineStart | Motion::ScreenFirstChar | Motion::ScreenLineEnd | Motion::ScreenMiddle => {
            let (s, e) = if width == 0 {
                (ls, line_end(t, p))
            } else {
                let (s, e, _, _) = screen_row(t, p, width);
                (s, e)
            };
            match m {
                Motion::ScreenLineStart => s,
                Motion::ScreenFirstChar => t[s..e].char_indices().find(|(_, c)| !is_space(*c)).map(|(i, _)| s + i).unwrap_or(s),
                Motion::ScreenLineEnd => {
                    if e > s {
                        prev(t, e)
                    } else {
                        s
                    }
                }
                _ => pos_in_row(t, s, e, width / 2),
            }
        }
        Motion::LineMiddle => {
            let le = line_end(t, p);
            let w = crate::wrap::str_width(&t[ls..le]);
            pos_in_row(t, ls, le, w / 2)
        }
    };
    let still_ok = matches!(
        m,
        Motion::FirstLine
            | Motion::LastLine
            | Motion::LineStart
            | Motion::FirstChar
            | Motion::LineEnd
            | Motion::LastNonBlank
            | Motion::Column
            | Motion::Byte
            | Motion::NextLineFirst
            | Motion::PrevLineFirst
            | Motion::LineFirstDown
            | Motion::ScreenLineStart
            | Motion::ScreenFirstChar
            | Motion::ScreenLineEnd
            | Motion::ScreenMiddle
            | Motion::LineMiddle
            | Motion::BufferStart
            | Motion::BufferEnd
    ) || (m == Motion::MatchPair && count.is_some())
        || matches!(m, Motion::Find(_) | Motion::GotoLine(_) | Motion::Pos(_) | Motion::LineFirst(_));
    if q == p && !still_ok {
        return None;
    }
    Some(q)
}

/// 이동이 줄 단위로 범위를 잡는가 (`N%`는 숫자가 있을 때만)
fn kind_of(m: Motion, count: Option<usize>) -> Kind {
    // `N%`는 글자 단위(끝 안 넣기)로 친다: nvim의 `d50%`는 간 줄을 지우지 않는다 (줄 처음끼리면 끝 줄 앞까지 줄 단위)
    if m == Motion::MatchPair && count.is_some() {
        Kind::Exclusive
    } else {
        m.kind()
    }
}

/// 연산자가 다룰 범위 `[start, end)`와 줄 단위인가. 이동이 실패하면 None, 범위가 비면 start == end.
/// 줄 단위면 start는 첫 줄의 처음, end는 끝 줄의 줄 끝('\n' 자리)이다
pub fn op_range(t: &str, p: usize, m: Motion, count: Option<usize>, op: Operator, want: usize, width: usize) -> Option<(usize, usize, bool)> {
    op_range_kind(t, p, m, count, op, want, width).map(|(s, e, k)| (s, e, k == Kind::Linewise))
}

/// `op_range`와 같고, 특례를 거친 뒤의 단위도 낸다 (`cw` `dw`의 줄 끝·끝이 줄 처음인 끝 안 넣기는 끝 글자를 넣는 셈이다, `:h exclusive`).
/// 끝 넣기면 범위 `[s, e)`의 끝 글자가 이동의 끝이다
fn op_range_kind(t: &str, p: usize, m: Motion, count: Option<usize>, op: Operator, want: usize, width: usize) -> Option<(usize, usize, Kind)> {
    let big = matches!(m, Motion::BigWordNext | Motion::BigWordPrev | Motion::BigWordEnd);
    // `cw`는 단어 위에서 `ce`처럼 (뒤 공백을 넣지 않는다, `:h cw`)
    if op == Operator::Change && matches!(m, Motion::WordNext | Motion::BigWordNext) && class_at(t, p, big) != 0 {
        let mut q = word_end(t, p, big, true);
        for _ in 1..count.unwrap_or(1).max(1) {
            q = word_end(t, q, big, false);
        }
        return Some((p, inclusive_end(t, q), Kind::Inclusive));
    }
    let q = motion(t, p, m, count, want, width)?;
    let (s, e) = (p.min(q), p.max(q));
    match kind_of(m, count) {
        Kind::Linewise => {
            let (s, e, _) = lines_range(t, line_of(t, s), line_of(t, e));
            Some((s, e, Kind::Linewise))
        }
        Kind::Inclusive => Some((s, inclusive_end(t, e), Kind::Inclusive)),
        Kind::Exclusive => {
            let mut e = e;
            let mut kind = Kind::Exclusive;
            // `dw`: 넘어간 마지막 단어가 줄 끝이면 다음 줄로 넘어가지 않는다 (`:h dw` 특례: 그 단어 끝까지 넣는다)
            if matches!(m, Motion::WordNext | Motion::BigWordNext) && line_of(t, q) > line_of(t, p) {
                let ls = line_start(t, q);
                if t[ls..q].chars().all(blank) {
                    e = (ls - 1).max(p);
                    kind = Kind::Inclusive;
                }
            }
            // 끝이 줄 처음이면 앞 줄 끝까지만 (`:h exclusive`). 시작이 줄 첫 글자 앞이면 줄 단위가 된다
            if e > s && e == line_start(t, e) && line_of(t, s) < line_of(t, e) {
                if s <= first_nonblank(t, line_start(t, s)) {
                    let (s, e, _) = lines_range(t, line_of(t, s), line_of(t, e) - 1);
                    return Some((s, e, Kind::Linewise));
                }
                e -= 1;
                kind = Kind::Inclusive;
            }
            Some((s, e, kind))
        }
    }
}

/// 끝 글자까지 넣는 범위의 끝 (줄 끝 '\n'은 넣지 않는다)
fn inclusive_end(t: &str, e: usize) -> usize {
    match char_at(t, e) {
        None | Some('\n') => e,
        Some(_) => next(t, e),
    }
}

/// 줄들의 들여쓰기를 첫 줄이 `to`칸이 되게 옮긴다 (`]p`. 줄 사이 차이는 지킨다, 빈 줄은 그대로)
pub fn reindent(text: &str, to: usize) -> String {
    let base = text.lines().find(|l| !l.trim().is_empty()).map(|l| indent_of(l, 0).0).unwrap_or(0);
    let mut out = String::with_capacity(text.len());
    for l in text.split_inclusive('\n') {
        let body = l.trim_end_matches('\n');
        if body.trim().is_empty() {
            out.push_str(l);
            continue;
        }
        let (w, bytes) = indent_of(body, 0);
        out.push_str(&indent_str((w + to).saturating_sub(base)));
        out.push_str(&l[bytes..]);
    }
    out
}

/// 연산자 뒤 `v` `V` (`:h o_v`): `linewise`면 줄 단위로. 아니면 줄 단위 이동은 글자 단위(끝은 넣지 않는다)로,
/// 글자 단위는 끝 글자를 넣고 빼기를 뒤집는다. `cw` `dw` 특례를 거친 뒤에 바꾼다 (`dVw`가 다음 줄까지 지웠다)
#[allow(clippy::too_many_arguments)]
pub fn op_range_forced(t: &str, p: usize, m: Motion, count: Option<usize>, op: Operator, want: usize, width: usize, linewise: bool) -> Option<(usize, usize, bool)> {
    let (s, e, k) = op_range_kind(t, p, m, count, op, want, width)?;
    let last = if e > s { prev(t, e) } else { s };
    if linewise {
        return Some(if k == Kind::Linewise { (s, e, true) } else { lines_range(t, line_of(t, s), line_of(t, last)) });
    }
    match k {
        Kind::Linewise => {
            let q = motion(t, p, m, count, want, width)?;
            Some((p.min(q), p.max(q), false))
        }
        Kind::Inclusive => Some((s, last, false)),
        Kind::Exclusive => Some((s, inclusive_end(t, e), false)),
    }
}


/// a째 줄부터 b째 줄까지 (줄 단위 범위)
pub fn lines_range(t: &str, a: usize, b: usize) -> (usize, usize, bool) {
    let s = nth_line_start(t, a);
    let e = line_end(t, nth_line_start(t, b));
    (s, e, true)
}

// ---- 텍스트 객체 ----

/// 텍스트 객체 범위 `[start, end)`와 줄 단위인가 (`ip` `ap`, 여러 줄 괄호 안). 못 찾으면 None
pub fn textobj(t: &str, p: usize, obj: TextObj, count: usize) -> Option<(usize, usize, bool)> {
    let n = count.max(1);
    match obj {
        TextObj::Word { inner, big } => word_obj(t, p, inner, big, n).map(|(s, e)| (s, e, false)),
        TextObj::Quote { q, inner } => quote_obj(t, p, q, inner).map(|(s, e)| (s, e, false)),
        TextObj::Block { open, inner } => block_obj(t, p, open, inner, n),
        TextObj::Paragraph { inner } => paragraph_obj(t, p, inner, n),
        TextObj::Sentence { inner } => sentence_obj(t, p, inner).map(|(s, e)| (s, e, false)),
        TextObj::Tag { inner } => tag_obj(t, p, inner, n).map(|(s, e)| (s, e, false)),
        TextObj::Match { .. } => None,
    }
}

/// `iw` `aw` `iW` `aW`
fn word_obj(t: &str, p: usize, inner: bool, big: bool, n: usize) -> Option<(usize, usize)> {
    let c = char_at(t, p)?;
    if c == '\n' {
        return None;
    }
    let (ls, le) = (line_start(t, p), line_end(t, p));
    // p가 든 같은 갈래 글자 덩어리 (줄을 넘지 않는다)
    let run = |q: usize| {
        let k = class_at(t, q, big);
        let mut s = q;
        while s > ls && class_at(t, prev(t, s), big) == k {
            s = prev(t, s);
        }
        let mut e = q;
        while e < le && class_at(t, e, big) == k {
            e = next(t, e);
        }
        (s, e)
    };
    let (s, mut e) = run(p);
    if inner {
        for _ in 1..n {
            if e >= le {
                break;
            }
            e = run(e).1;
        }
        return Some((s, e));
    }
    let mut s = s;
    for i in 0..n {
        let on_blank = class_at(t, if i == 0 { p } else { e }, big) == 0;
        if i > 0 && e >= le {
            break;
        }
        if i > 0 {
            e = run(e).1;
        }
        if on_blank {
            // 공백 위: 공백 + 다음 단어. 뒤에 단어가 없으면 못 고른다 (nvim과 같다)
            if e < le {
                e = run(e).1;
            } else if i == 0 {
                return None;
            }
        } else if e < le && class_at(t, e, big) == 0 {
            // 단어 + 뒤 공백
            e = run(e).1;
        } else if i == 0 && s > ls && class_at(t, prev(t, s), big) == 0 {
            // 뒤 공백이 없으면 앞 공백
            s = run(prev(t, s)).0;
        }
    }
    Some((s, e))
}

/// `i"` `a"`: 같은 줄의 따옴표 짝 (nvim `current_quote`). 커서 앞 따옴표 수가 홀수면 그 안, 아니면 뒤의 첫 짝.
/// `\`로 막은 따옴표는 세지 않는다. `a"`는 뒤 공백(없으면 앞 공백)까지
fn quote_obj(t: &str, p: usize, q: char, inner: bool) -> Option<(usize, usize)> {
    let (ls, le) = (line_start(t, p), line_end(t, p));
    let mut quotes = vec![];
    let mut esc = false;
    for (i, c) in t[ls..le].char_indices() {
        if esc {
            esc = false;
            continue;
        }
        if c == '\\' {
            esc = true;
        } else if c == q {
            quotes.push(ls + i);
        }
    }
    let (a, b) = if let Some(k) = quotes.iter().position(|x| *x == p) {
        // 따옴표 위: 앞 따옴표 수로 여는 것인지 닫는 것인지
        if k % 2 == 0 {
            (p, *quotes.get(k + 1)?)
        } else {
            (quotes[k - 1], p)
        }
    } else {
        let before = quotes.iter().filter(|x| **x < p).count();
        if before % 2 == 1 {
            (quotes[before - 1], *quotes.get(before)?)
        } else {
            (*quotes.get(before)?, *quotes.get(before + 1)?)
        }
    };
    if inner {
        return Some((a + q.len_utf8(), b));
    }
    let mut s = a;
    let mut e = b + q.len_utf8();
    let trail = t[e..le].chars().take_while(|c| is_space(*c)).map(char::len_utf8).sum::<usize>();
    if trail > 0 {
        e += trail;
    } else {
        s -= t[ls..s].chars().rev().take_while(|c| is_space(*c)).map(char::len_utf8).sum::<usize>();
    }
    Some((s, e))
}

fn block_pair(open: char) -> (char, char) {
    match open {
        '[' => ('[', ']'),
        '{' => ('{', '}'),
        '<' => ('<', '>'),
        _ => ('(', ')'),
    }
}

/// q 앞에서 짝이 없는 여는 괄호 (겹친 짝은 건너뛴다)
fn unmatched_open(t: &str, q: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in t[..q].char_indices().rev() {
        if c == close {
            depth += 1;
        } else if c == open {
            if depth == 0 {
                return Some(i);
            }
            depth -= 1;
        }
    }
    None
}

/// q부터 뒤로 처음 나오는 짝 없는 닫는 괄호
fn unmatched_close(t: &str, q: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in t[q.min(t.len())..].char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            if depth == 0 {
                return Some(q + i);
            }
            depth -= 1;
        }
    }
    None
}

/// 여는 괄호 a의 짝 닫는 괄호
fn matching_close(t: &str, a: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in t[a..].char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(a + i);
            }
        }
    }
    None
}

/// p를 품은 count째 바깥 괄호 짝 (여는 자리, 닫는 자리). p가 괄호 위면 그 괄호의 짝부터
fn enclosing(t: &str, p: usize, open: char, close: char, n: usize) -> Option<(usize, usize)> {
    let mut a = match char_at(t, p) {
        Some(c) if c == open => p,
        _ => unmatched_open(t, p, open, close)?,
    };
    for _ in 1..n {
        a = unmatched_open(t, a, open, close)?;
    }
    Some((a, matching_close(t, a, open, close)?))
}

/// `i(` `a(` 등 (nvim `current_block`). 커서가 괄호 밖이면 같은 줄 뒤의 첫 괄호. 안이 여러 줄이고
/// 여는 괄호가 줄 끝, 닫는 괄호가 줄의 첫 글자면 안은 그 사이 줄들 (줄 단위)
fn block_obj(t: &str, p: usize, open: char, inner: bool, n: usize) -> Option<(usize, usize, bool)> {
    let (open, close) = block_pair(open);
    let (a, b) = match enclosing(t, p, open, close, n) {
        Some(x) => x,
        None if n == 1 => {
            let le = line_end(t, p);
            let off = t[p..le].find(open)?;
            enclosing(t, p + off, open, close, 1)?
        }
        None => return None,
    };
    if !inner {
        return Some((a, b + close.len_utf8(), false));
    }
    let mut s = a + open.len_utf8();
    let e = b;
    if char_at(t, s) == Some('\n') {
        let bs = line_start(t, b);
        if t[bs..b].chars().all(is_space) && bs > s {
            // 사이에 줄이 있으면 그 줄들 (줄 단위), 없으면 빈 안 (닫는 줄 처음)
            if bs - 1 > s + 1 {
                return Some((s + 1, bs - 1, true));
            }
            return Some((bs, bs, false));
        }
        s += 1;
    }
    Some((s, e.max(s), false))
}

/// `ip` `ap` (nvim `current_par`): 공백만 있는 줄도 빈 줄로 본다
fn paragraph_obj(t: &str, p: usize, inner: bool, n: usize) -> Option<(usize, usize, bool)> {
    let last = line_count(t) - 1;
    let l0 = line_of(t, p);
    let white = |l: usize| line_white(t, l);
    // 같은 종류(빈 줄 / 글 줄) 덩어리의 처음 줄
    let mut a = l0;
    while a > 0 && white(a - 1) == white(l0) {
        a -= 1;
    }
    let run_end = |l: usize| {
        let w = white(l);
        let mut b = l;
        while b < last && white(b + 1) == w {
            b += 1;
        }
        b
    };
    let mut b = l0;
    let start_white = white(l0);
    let mut first = true;
    let mut k = 0;
    while k < n {
        let from = if first { l0 } else { b + 1 };
        if from > last {
            if first {
                return None;
            }
            break;
        }
        b = run_end(from);
        if !inner {
            // a 문단: 글 줄 덩어리 뒤의 빈 줄까지, 빈 줄에서 시작하면 뒤 글 줄까지
            if b < last {
                b = run_end(b + 1);
            } else if first && !start_white {
                // 뒤에 빈 줄이 없으면 앞 빈 줄
                while a > 0 && white(a - 1) {
                    a -= 1;
                }
            }
        }
        first = false;
        k += 1;
    }
    let (s, e, _) = lines_range(t, a, b);
    Some((s, e, true))
}

/// `is` `as`: 커서가 든 문장 (끝 공백 빼고 / 끝 공백까지, 끝 공백이 없으면 앞 공백까지)
fn sentence_obj(t: &str, p: usize, inner: bool) -> Option<(usize, usize)> {
    let starts = sentence_starts(t);
    let s = starts.iter().rev().find(|x| **x <= p).copied().unwrap_or(0);
    let nxt = starts.iter().find(|x| **x > p).copied().unwrap_or(t.len());
    // 문장 끝 (공백·줄바꿈 빼고)
    let body = &t[s..nxt];
    let trimmed = s + body.trim_end().len();
    if p >= trimmed && trimmed > s {
        // 문장 사이 공백 위: 그 공백
        let e = line_end(t, p).min(nxt);
        return Some((trimmed, e.max(trimmed)));
    }
    if inner {
        return Some((s, trimmed));
    }
    let le = line_end(t, trimmed);
    let trail = t[trimmed..le.min(nxt)].chars().take_while(|c| is_space(*c)).map(char::len_utf8).sum::<usize>();
    if trail > 0 {
        return Some((s, trimmed + trail));
    }
    let ls = line_start(t, s);
    let lead = t[ls..s].chars().rev().take_while(|c| is_space(*c)).map(char::len_utf8).sum::<usize>();
    Some((s - lead, trimmed))
}

/// 태그 하나: (처음, 끝, 이름, 닫는 태그인가). `<`가 이름 없이 오거나 `>` 전에 다른 `<`가 오면 태그가 아니다
fn tags(t: &str) -> Vec<(usize, usize, String, bool)> {
    let mut out = vec![];
    let mut i = 0;
    while let Some(off) = t[i..].find('<') {
        let s = i + off;
        i = s + 1;
        let rest = &t[s + 1..];
        let close = rest.starts_with('/');
        let body = if close { &rest[1..] } else { rest };
        let name: String = body.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')).collect();
        if name.is_empty() {
            continue;
        }
        let Some(len) = rest.find('>') else { break };
        if rest[..len].contains('<') {
            continue;
        }
        let e = s + 1 + len + 1;
        if !rest[..len].ends_with('/') {
            out.push((s, e, name.to_lowercase(), close));
        }
        i = e;
    }
    out
}

/// `it` `at`: p를 품은 count째 태그 짝
fn tag_obj(t: &str, p: usize, inner: bool, n: usize) -> Option<(usize, usize)> {
    let list = tags(t);
    // 짝 맞추기 (스택)
    let mut stack: Vec<usize> = vec![];
    let mut pairs = vec![];
    for (k, tg) in list.iter().enumerate() {
        if !tg.3 {
            stack.push(k);
        } else if let Some(pos) = stack.iter().rposition(|o| list[*o].2 == tg.2) {
            let o = stack[pos];
            stack.truncate(pos);
            pairs.push((list[o].0, list[o].1, tg.0, tg.1));
        }
    }
    // p를 품은 짝 (여는 태그 처음 ~ 닫는 태그 끝), 안쪽부터
    let mut around: Vec<_> = pairs.iter().filter(|(os, _, _, ce)| *os <= p && p < *ce).collect();
    around.sort_by_key(|(os, _, _, ce)| ce - os);
    let (os, oe, cs, ce) = **around.get(n - 1)?;
    Some(if inner { (oe, cs) } else { (os, ce) })
}

// ---- 바꾸는 함수 (input.rs가 쓴다) ----

/// 대소문자·rot13 (gu gU g~ g?)
pub fn map_case(s: &str, op: Operator) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match op {
            Operator::Lower => out.extend(c.to_lowercase()),
            Operator::Upper => {
                // nvim은 ß를 ẞ로 (한 글자)
                if c == 'ß' {
                    out.push('ẞ');
                } else {
                    out.extend(c.to_uppercase());
                }
            }
            Operator::ToggleCase => {
                if c.is_lowercase() {
                    if c == 'ß' {
                        out.push('ẞ');
                    } else {
                        out.extend(c.to_uppercase());
                    }
                } else if c.is_uppercase() {
                    out.extend(c.to_lowercase());
                } else {
                    out.push(c);
                }
            }
            Operator::Rot13 => out.push(match c {
                'a'..='z' => (((c as u8 - b'a' + 13) % 26) + b'a') as char,
                'A'..='Z' => (((c as u8 - b'A' + 13) % 26) + b'A') as char,
                _ => c,
            }),
            _ => out.push(c),
        }
    }
    out
}

/// 줄 잇기에서 지울 주석 앞머리 (nvim `formatoptions` j, 기본 `comments`의 `//` `#`(뒤 공백) `%` `XCOMM` `>` `-`(뒤 공백)
/// `*`(뒤 공백)). 줄 처음 공백 뒤 앞머리 글자 수
pub(crate) fn comment_leader(line: &str) -> Option<usize> {
    let lead = line.len() - line.trim_start_matches(is_space).len();
    let rest = &line[lead..];
    for (pat, need_blank) in [("//", false), ("XCOMM", false), ("#", true), ("%", false), ("-", true), ("*", true)] {
        if let Some(after) = rest.strip_prefix(pat) {
            if !need_blank || after.is_empty() || after.starts_with(is_space) {
                return Some(lead + pat.len());
            }
        }
    }
    if rest.starts_with('>') {
        // 겹친 인용 (`> > a`)
        let mut k = 0;
        let b = rest.as_bytes();
        while k < b.len() && (b[k] == b'>' || (b[k] == b' ' && b.get(k + 1) == Some(&b'>'))) {
            k += 1;
        }
        return Some(lead + k);
    }
    None
}

/// `J` `gJ`: l째 줄부터 n줄을 잇는다 (n은 2 이상). 이은 글과 커서 (마지막으로 이은 곳). 끝 줄이면 None
pub fn join_lines(t: &str, l: usize, n: usize, spaces: bool) -> Option<(String, usize)> {
    let last = line_count(t) - 1;
    if l >= last {
        return None;
    }
    let end_line = (l + n.max(2) - 1).min(last);
    let lines: Vec<&str> = t.split('\n').collect();
    let mut cur = lines[l].to_string();
    let first_comment = comment_leader(&cur).is_some();
    let mut cursor = 0;
    for next_line in &lines[l + 1..=end_line] {
        if !spaces {
            cursor = cur.len();
            cur.push_str(next_line);
            continue;
        }
        let mut nx = next_line.trim_start_matches(is_space);
        if first_comment {
            if let Some(k) = comment_leader(next_line) {
                nx = next_line[k..].trim_start_matches(is_space);
            }
        }
        cursor = cur.len();
        let add_space = !nx.is_empty() && !cur.is_empty() && !cur.ends_with(is_space) && !nx.starts_with(')');
        if add_space {
            cur.push(' ');
        }
        cur.push_str(nx);
    }
    let mut out: Vec<String> = lines[..l].iter().map(|s| s.to_string()).collect();
    let base: usize = out.iter().map(|s| s.len() + 1).sum();
    out.push(cur);
    out.extend(lines[end_line + 1..].iter().map(|s| s.to_string()));
    Some((out.join("\n"), base + cursor))
}

/// 숫자 하나: (처음, 끝, 값, 종류). 종류 0 십진, 16 십육진, 2 이진. 십진은 앞의 `-`를 처음에 넣는다
fn numbers(line: &str) -> Vec<(usize, usize, i128, u32)> {
    let b = line.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'0' && i + 2 < b.len() + 1 && matches!(b.get(i + 1), Some(b'x' | b'X')) && b.get(i + 2).is_some_and(|c| c.is_ascii_hexdigit()) {
            let mut j = i + 2;
            while j < b.len() && b[j].is_ascii_hexdigit() {
                j += 1;
            }
            out.push((i, j, i128::from_str_radix(&line[i + 2..j], 16).unwrap_or(0), 16));
            i = j;
            continue;
        }
        if b[i] == b'0' && matches!(b.get(i + 1), Some(b'b' | b'B')) && b.get(i + 2).is_some_and(|c| *c == b'0' || *c == b'1') {
            let mut j = i + 2;
            while j < b.len() && (b[j] == b'0' || b[j] == b'1') {
                j += 1;
            }
            out.push((i, j, i128::from_str_radix(&line[i + 2..j], 2).unwrap_or(0), 2));
            i = j;
            continue;
        }
        if b[i].is_ascii_digit() {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let neg = i > 0 && b[i - 1] == b'-';
            // nvim은 64비트 부호 없는 수로 센다: 그보다 크면 그 끝에서 멈춘다
            let v: i128 = line[i..j].parse::<u128>().map(|x| x.min(u64::MAX as u128) as i128).unwrap_or(u64::MAX as i128);
            out.push((if neg { i - 1 } else { i }, j, if neg { -v } else { v }, 0));
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

/// 숫자 글을 만든다 (자리 수·대소문자를 지킨다)
fn format_number(old: &str, v: i128, radix: u32) -> String {
    match radix {
        16 | 2 => {
            let digits = &old[2..];
            let width = if digits.len() > 1 && digits.starts_with('0') { digits.len() } else { 0 };
            let v = v.rem_euclid(1 << 64) as u64;
            let mut s = if radix == 16 { format!("{v:x}") } else { format!("{v:b}") };
            if radix == 16 && digits.chars().rev().find(|c| c.is_ascii_alphabetic()).is_some_and(|c| c.is_ascii_uppercase()) {
                s = s.to_uppercase();
            }
            if s.len() < width {
                s = format!("{}{s}", "0".repeat(width - s.len()));
            }
            format!("{}{s}", &old[..2])
        }
        _ => {
            let digits = old.trim_start_matches('-');
            let width = if digits.len() > 1 && digits.starts_with('0') { digits.len() } else { 0 };
            let mut s = v.unsigned_abs().to_string();
            if s.len() < width {
                s = format!("{}{s}", "0".repeat(width - s.len()));
            }
            if v < 0 {
                format!("-{s}")
            } else {
                s
            }
        }
    }
}

/// `Ctrl+a` `Ctrl+x`: 줄 ls의 `from` 자리나 그 뒤의 첫 숫자(`from`이 숫자 안이면 그 숫자)에 delta를 더한다.
/// visual이면 `limit`(고른 곳의 끝)이 있고, 고른 곳에 든 부분만 숫자로 본다 (nvim과 같다: `123`의 `2`만 고르면 `133`).
/// `-`는 고른 곳 안에 있을 때만, 십육진·이진은 앞머리(`0x`)가 고른 곳 안일 때만.
/// 바꾼 글, 숫자의 처음, 숫자의 끝 글자 자리
pub fn add_number(t: &str, ls: usize, from: usize, limit: Option<usize>, delta: i128) -> Option<(String, usize, usize)> {
    let le = line_end(t, ls);
    let line = &t[ls..le];
    let off = from - ls;
    let (s, e, v, radix) = match limit {
        None => numbers(line).into_iter().find(|n| n.1 > off)?,
        Some(l) => {
            let l = l.min(le) - ls;
            numbers(line).into_iter().find_map(|(s, e, v, radix)| {
                let neg = radix == 0 && line.as_bytes()[s] == b'-';
                let ds = if neg { s + 1 } else { s };
                if e <= off || ds >= l {
                    return None;
                }
                if radix != 0 {
                    return (s >= off).then_some((s, e, v, radix));
                }
                let (cs, ce) = (ds.max(off), e.min(l));
                let digits: i128 = line[cs..ce].parse().ok()?;
                let neg = neg && s >= off;
                Some((if neg { s } else { cs }, ce, if neg { -digits } else { digits }, 0))
            })?
        }
    };
    let nv = if radix == 0 { v.saturating_add(delta).clamp(-(u64::MAX as i128), u64::MAX as i128) } else { v.saturating_add(delta) };
    let new = format_number(&line[s..e], nv, radix);
    let mut out = String::with_capacity(t.len() + 4);
    out.push_str(&t[..ls + s]);
    out.push_str(&new);
    out.push_str(&t[ls + e..]);
    let start = ls + s;
    Some((out, start, start + new.len() - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 글에서 `|` 자리를 커서로 읽는다
    fn at(s: &str) -> (String, usize) {
        let p = s.find('|').expect("커서 표시 |");
        (s.replacen('|', "", 1), p)
    }

    fn show(t: &str, p: usize) -> String {
        format!("{}|{}", &t[..p], &t[p..])
    }

    fn mv(s: &str, m: Motion, count: Option<usize>) -> String {
        let (t, p) = at(s);
        let q = motion(&t, p, m, count, col_of(&t, p), 0).map(|q| clamp_normal(&t, q)).unwrap_or(p);
        show(&t, q)
    }

    #[test]
    fn words_split_by_class_like_nvim() {
        assert_eq!(mv("|foo bar", Motion::WordNext, None), "foo |bar");
        assert_eq!(mv("|foo.bar", Motion::WordNext, None), "foo|.bar");
        assert_eq!(mv("|porchr를 쓴다", Motion::WordNext, None), "porchr|를 쓴다", "영문과 한글은 다른 단어");
        assert_eq!(mv("|porchr를 쓴다", Motion::BigWordNext, None), "porchr를 |쓴다");
        assert_eq!(mv("|a b c d", Motion::WordNext, Some(3)), "a b c |d");
        assert_eq!(mv("foo |bar", Motion::WordNext, None), "foo ba|r", "마지막 단어에서 w는 끝 글자로");
    }

    /// INSERT 커서 (줄 끝 너머에 설 수 있다)
    fn mv_insert(s: &str, m: Motion, count: Option<usize>) -> String {
        let (t, p) = at(s);
        let q = motion(&t, p, m, count, col_of(&t, p), 0).unwrap_or(p);
        show(&t, q)
    }

    #[test]
    fn word_end_after_like_shell_option_right() {
        // 단어 안·처음·끝 글자 위에서는 그 단어 끝 다음 칸, 공백에서는 다음 단어 끝 다음 칸 (셸·macOS Option+→)
        assert_eq!(mv_insert("|foo bar", Motion::WordEndAfter, None), "foo| bar");
        assert_eq!(mv_insert("f|oo bar", Motion::WordEndAfter, None), "foo| bar");
        assert_eq!(mv_insert("fo|o bar", Motion::WordEndAfter, None), "foo| bar", "끝 글자 위(INSERT 막대 커서는 그 앞)");
        assert_eq!(mv_insert("foo| bar", Motion::WordEndAfter, None), "foo bar|");
        assert_eq!(mv_insert("|foo bar baz", Motion::WordEndAfter, Some(2)), "foo bar| baz");
        // 단어 갈래는 nvim과 같다: 기호·한글·영문이 나뉜다
        assert_eq!(mv_insert("|foo.bar", Motion::WordEndAfter, None), "foo|.bar");
        assert_eq!(mv_insert("|한글abc 쓴다", Motion::WordEndAfter, None), "한글|abc 쓴다");
        assert_eq!(mv_insert("한글|abc 쓴다", Motion::WordEndAfter, None), "한글abc| 쓴다");
        // 줄을 넘는다, 뒤에 단어가 없으면 글 끝
        assert_eq!(mv_insert("foo|\n  bar", Motion::WordEndAfter, None), "foo\n  bar|");
        assert_eq!(mv_insert("foo|   ", Motion::WordEndAfter, None), "foo   |");
        assert_eq!(mv_insert("foo|", Motion::WordEndAfter, None), "foo|");
        assert_eq!(mv_insert("|", Motion::WordEndAfter, None), "|");
        // Option+←는 nvim `b` 그대로 (단어 처음)
        assert_eq!(mv_insert("foo bar|", Motion::WordPrev, None), "foo |bar");
        assert_eq!(mv_insert("foo b|ar", Motion::WordPrev, None), "foo |bar");
    }

    #[test]
    fn word_next_stops_at_empty_lines() {
        assert_eq!(mv("|foo\n\nbar", Motion::WordNext, None), "foo\n|\nbar");
        assert_eq!(mv("foo\n|\nbar", Motion::WordNext, None), "foo\n\n|bar");
        assert_eq!(mv("|foo\n  bar", Motion::WordNext, None), "foo\n  |bar");
    }

    #[test]
    fn word_prev_and_end() {
        assert_eq!(mv("foo ba|r", Motion::WordPrev, None), "foo |bar");
        assert_eq!(mv("foo |bar", Motion::WordPrev, None), "|foo bar");
        assert_eq!(mv("foo.|bar", Motion::WordPrev, None), "foo|.bar");
        assert_eq!(mv("foo\n\n|bar", Motion::WordPrev, None), "foo\n|\nbar");
        assert_eq!(mv("|foo bar", Motion::WordEnd, None), "fo|o bar");
        assert_eq!(mv("fo|o bar", Motion::WordEnd, None), "foo ba|r");
        assert_eq!(mv("|한글 단어", Motion::WordEnd, None), "한|글 단어");
        assert_eq!(mv("한|글 단어", Motion::WordEnd, None), "한글 단|어", "단어 끝에서 e는 다음 단어 끝으로");
        assert_eq!(mv("|한글 단어", Motion::WordEnd, Some(2)), "한글 단|어");
        assert_eq!(mv("a-b |c-d", Motion::BigWordEnd, None), "a-b c-|d");
        assert_eq!(mv("a-b c-|d", Motion::BigWordPrev, None), "a-b |c-d");
    }

    #[test]
    fn horizontal_and_line_motions() {
        assert_eq!(mv("ab|c", Motion::Right, None), "ab|c", "normal에서 l은 끝 글자를 넘지 않는다");
        assert_eq!(mv("a|bc", Motion::Left, Some(5)), "|abc");
        assert_eq!(mv("  fo|o", Motion::FirstChar, None), "  |foo");
        assert_eq!(mv("  fo|o", Motion::LineStart, None), "|  foo");
        assert_eq!(mv("|foo\nbar", Motion::LineEnd, None), "fo|o\nbar");
        assert_eq!(mv("|foo\nbar", Motion::LineEnd, Some(2)), "foo\nba|r");
    }

    #[test]
    fn paragraphs() {
        let t = "a\nb\n\n\nc\n  \nd";
        let at_ = |p: usize| show(t, p);
        let next = |p| motion(t, p, Motion::ParagraphNext, None, 0, 0).unwrap();
        let prev = |p| motion(t, p, Motion::ParagraphPrev, None, 0, 0).unwrap();
        assert_eq!(at_(next(0)), "a\nb\n|\n\nc\n  \nd", "}} 다음 빈 줄");
        assert_eq!(at_(next(4)), "a\nb\n\n\nc\n  \nd|", "빈 줄들을 지나 다음 문단, 공백만 있는 줄은 빈 줄이 아니다 → 글 끝");
        assert_eq!(at_(prev(t.len())), "a\nb\n\n|\nc\n  \nd");
        assert_eq!(at_(prev(2)), "|a\nb\n\n\nc\n  \nd", "앞 빈 줄이 없으면 글 처음");
        assert_eq!(motion(t, 0, Motion::ParagraphNext, Some(2), 0, 0).map(at_), Some("a\nb\n\n\nc\n  \nd|".into()));
        let (t2, p) = at("|a\nb\n\nc");
        assert_eq!(op_range(&t2, p, Motion::ParagraphNext, None, Operator::Delete, 0, 0).map(|(s, e, l)| (t2[s..e].to_string(), l)), Some(("a\nb".into(), true)), "줄 처음에서 d}}는 줄 단위");
    }

    #[test]
    fn vertical_keeps_screen_column() {
        // 한글은 2칸: "가나다"의 '다'는 4칸째. 아랫줄 "abcdef"에서는 4칸째 = 'e'
        assert_eq!(mv("가나|다\nabcdef", Motion::Down, None), "가나다\nabcd|ef");
        assert_eq!(mv("abc|def\n가나다", Motion::Down, None), "abcdef\n가|나다", "3칸째는 '나'(2~3칸)가 덮는다");
        assert_eq!(mv("abcdef\n|x\nabcdef", Motion::Up, None), "|abcdef\nx\nabcdef");
        assert_eq!(mv("a\nb\nc|c", Motion::FirstLine, None), "|a\nb\ncc", "짧은 줄이면 끝 글자");
        assert_eq!(mv("a|a\nb\ncc", Motion::LastLine, None), "aa\nb\nc|c");
        assert_eq!(mv("a|a\nb\ncc", Motion::FirstLine, Some(2)), "aa\n|b\ncc");
        assert_eq!(mv("aa\n|b", Motion::Down, None), "aa\n|b", "끝 줄에서 j는 못 간다");
    }

    #[test]
    fn op_ranges() {
        let r = |s: &str, m, op| {
            let (t, p) = at(s);
            op_range(&t, p, m, None, op, col_of(&t, p), 0).map(|(a, b, l)| (t[a..b].to_string(), l))
        };
        use Operator::*;
        assert_eq!(r("|foo bar", Motion::WordNext, Delete), Some(("foo ".into(), false)));
        assert_eq!(r("|foo bar", Motion::WordNext, Change), Some(("foo".into(), false)), "cw는 ce처럼");
        assert_eq!(r("fo|o bar", Motion::WordNext, Change), Some(("o".into(), false)), "단어 끝의 cw는 그 글자만");
        assert_eq!(r("foo |bar\nbaz", Motion::WordNext, Delete), Some(("bar".into(), false)), "dw는 줄을 넘지 않는다");
        assert_eq!(r("foo bar\n|baz", Motion::WordPrev, Delete), Some(("bar".into(), false)), "db는 앞 줄 끝까지만");
        assert_eq!(r("fo|o bar", Motion::LineEnd, Delete), Some(("o bar".into(), false)));
        assert_eq!(r("a\n|\nb", Motion::LineEnd, Delete), Some(("".into(), false)), "빈 줄의 d$는 줄바꿈을 지우지 않는다");
        assert_eq!(r("a|a\nbb\ncc", Motion::Down, Delete), Some(("aa\nbb".into(), true)));
        assert_eq!(r("aa\nbb\nc|c", Motion::FirstLine, Yank), Some(("aa\nbb\ncc".into(), true)));
        assert_eq!(r("|abc", Motion::Left, Delete), None);
    }

    #[test]
    fn text_objects() {
        const IW: TextObj = TextObj::Word { inner: true, big: false };
        const AW: TextObj = TextObj::Word { inner: false, big: false };
        let o = |s: &str, obj| {
            let (t, p) = at(s);
            textobj(&t, p, obj, 1).map(|(a, b, _)| t[a..b].to_string())
        };
        assert_eq!(o("foo b|ar baz", IW).as_deref(), Some("bar"));
        assert_eq!(o("foo b|ar baz", AW).as_deref(), Some("bar "));
        assert_eq!(o("foo b|ar", AW).as_deref(), Some(" bar"), "뒤 공백이 없으면 앞 공백");
        assert_eq!(o("foo|  bar", AW).as_deref(), Some("  bar"), "공백 위에서는 공백 + 단어");
        assert_eq!(o("porchr|를 쓴다", IW).as_deref(), Some("를"));
        assert_eq!(o("a\n|\nb", IW), None);
    }
}
