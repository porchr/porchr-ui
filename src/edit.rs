//! vim식 편집 엔진의 순수 함수 (ADR-0016, `ui-overhaul.md` 5장 R7). 글(&str)과 바이트 위치만 다룬다.
//! 입력창(input.rs `TextInput`)이 쓰고, 묶음 D-2의 본문 읽기 전용 버퍼도 같은 함수를 쓴다.
//!
//! - 위치는 늘 글자 경계의 바이트 위치다. 줄 끝 위치는 그 줄의 '\n' 자리(마지막 줄이면 글 길이)다
//! - 빈 줄의 위치는 그 줄의 '\n' 자리(마지막 빈 줄이면 글 길이)다
//! - 단어(word)는 nvim처럼 글자 갈래로 나눈다: 공백 / 기호 / 영문·숫자·`_` / 한글 / 한자·가나. 그래서 `porchr를`은 두 단어다.
//!   WORD(`W B E`)는 공백이 아닌 글자 덩어리다
//! - 세로 이동(`j k gg G`)은 화면 열(한글은 2칸)을 지킨다. nvim 기본값(`nostartofline`)처럼 `gg`·`G`·`dd`도 열을 지킨다

use crate::wrap::char_width;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordNext,
    WordPrev,
    WordEnd,
    BigWordNext,
    BigWordPrev,
    BigWordEnd,
    LineStart,
    FirstChar,
    LineEnd,
    FirstLine,
    LastLine,
    /// `{` `}`: 앞·다음 빈 줄 (문단 경계)
    ParagraphPrev,
    ParagraphNext,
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
    pub const ALL: &'static [Motion] = &[
        Motion::Left,
        Motion::Right,
        Motion::Up,
        Motion::Down,
        Motion::WordNext,
        Motion::WordPrev,
        Motion::WordEnd,
        Motion::BigWordNext,
        Motion::BigWordPrev,
        Motion::BigWordEnd,
        Motion::LineStart,
        Motion::FirstChar,
        Motion::LineEnd,
        Motion::FirstLine,
        Motion::LastLine,
        Motion::ParagraphPrev,
        Motion::ParagraphNext,
    ];

    pub fn kind(self) -> Kind {
        match self {
            Motion::Up | Motion::Down | Motion::FirstLine | Motion::LastLine => Kind::Linewise,
            Motion::WordEnd | Motion::BigWordEnd | Motion::LineEnd => Kind::Inclusive,
            _ => Kind::Exclusive,
        }
    }

    /// 세로 이동인가 (원하는 열을 지킨다)
    pub fn vertical(self) -> bool {
        self.kind() == Kind::Linewise
    }

    pub fn name(self) -> &'static str {
        match self {
            Motion::Left => "motion.left",
            Motion::Right => "motion.right",
            Motion::Up => "motion.up",
            Motion::Down => "motion.down",
            Motion::WordNext => "motion.word_next",
            Motion::WordPrev => "motion.word_prev",
            Motion::WordEnd => "motion.word_end",
            Motion::BigWordNext => "motion.WORD_next",
            Motion::BigWordPrev => "motion.WORD_prev",
            Motion::BigWordEnd => "motion.WORD_end",
            Motion::LineStart => "motion.line_start",
            Motion::FirstChar => "motion.first_char",
            Motion::LineEnd => "motion.line_end",
            Motion::FirstLine => "motion.first_line",
            Motion::LastLine => "motion.last_line",
            Motion::ParagraphPrev => "motion.paragraph_prev",
            Motion::ParagraphNext => "motion.paragraph_next",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Motion::Left => "왼쪽",
            Motion::Right => "오른쪽",
            Motion::Up => "윗줄",
            Motion::Down => "아랫줄",
            Motion::WordNext => "다음 단어",
            Motion::WordPrev => "앞 단어",
            Motion::WordEnd => "단어 끝",
            Motion::BigWordNext => "다음 WORD",
            Motion::BigWordPrev => "앞 WORD",
            Motion::BigWordEnd => "WORD 끝",
            Motion::LineStart => "줄 처음",
            Motion::FirstChar => "줄 첫 글자",
            Motion::LineEnd => "줄 끝",
            Motion::FirstLine => "첫 줄 (숫자면 그 줄)",
            Motion::LastLine => "끝 줄 (숫자면 그 줄)",
            Motion::ParagraphPrev => "앞 빈 줄 (문단)",
            Motion::ParagraphNext => "다음 빈 줄 (문단)",
        }
    }
}

/// 텍스트 객체 (연산자 뒤나 visual에서만)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextObj {
    InnerWord,
    AWord,
}

impl TextObj {
    pub const ALL: &'static [TextObj] = &[TextObj::InnerWord, TextObj::AWord];

    pub fn name(self) -> &'static str {
        match self {
            TextObj::InnerWord => "textobj.inner_word",
            TextObj::AWord => "textobj.a_word",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TextObj::InnerWord => "단어 (안)",
            TextObj::AWord => "단어와 공백",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Operator {
    Delete,
    Change,
    Yank,
}

impl Operator {
    pub const ALL: &'static [Operator] = &[Operator::Delete, Operator::Change, Operator::Yank];

    pub fn name(self) -> &'static str {
        match self {
            Operator::Delete => "op.delete",
            Operator::Change => "op.change",
            Operator::Yank => "op.yank",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Operator::Delete => "지우기 (+ 이동)",
            Operator::Change => "바꾸기 (+ 이동)",
            Operator::Yank => "복사 (+ 이동)",
        }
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
    /// `o` `O`: 아래·위에 줄을 열고 INSERT
    OpenBelow,
    OpenAbove,
    /// `x` `X` `D` `C`
    DeleteChar,
    DeleteCharBack,
    DeleteToEnd,
    ChangeToEnd,
    /// `p` `P`
    PasteAfter,
    PasteBefore,
    /// `u` `Ctrl+r`
    Undo,
    Redo,
    /// visual에서 `o`: 고른 범위의 다른 끝으로
    VisualSwap,
    /// `Ctrl+d` `Ctrl+u`: 반 화면 아래·위 (보이는 곳과 커서를 같이)
    HalfPageDown,
    HalfPageUp,
}

impl Cmd {
    pub const ALL: &'static [Cmd] = &[
        Cmd::Insert,
        Cmd::Append,
        Cmd::AppendEnd,
        Cmd::InsertStart,
        Cmd::OpenBelow,
        Cmd::OpenAbove,
        Cmd::DeleteChar,
        Cmd::DeleteCharBack,
        Cmd::DeleteToEnd,
        Cmd::ChangeToEnd,
        Cmd::PasteAfter,
        Cmd::PasteBefore,
        Cmd::Undo,
        Cmd::Redo,
        Cmd::VisualSwap,
        Cmd::HalfPageDown,
        Cmd::HalfPageUp,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Cmd::Insert => "edit.insert",
            Cmd::Append => "edit.append",
            Cmd::AppendEnd => "edit.append_end",
            Cmd::InsertStart => "edit.insert_start",
            Cmd::OpenBelow => "edit.open_below",
            Cmd::OpenAbove => "edit.open_above",
            Cmd::DeleteChar => "edit.delete_char",
            Cmd::DeleteCharBack => "edit.delete_char_back",
            Cmd::DeleteToEnd => "edit.delete_to_end",
            Cmd::ChangeToEnd => "edit.change_to_end",
            Cmd::PasteAfter => "edit.paste_after",
            Cmd::PasteBefore => "edit.paste_before",
            Cmd::Undo => "edit.undo",
            Cmd::Redo => "edit.redo",
            Cmd::VisualSwap => "visual.swap",
            Cmd::HalfPageDown => "scroll.half_down",
            Cmd::HalfPageUp => "scroll.half_up",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Cmd::Insert => "여기서 입력",
            Cmd::Append => "뒤에서 입력",
            Cmd::AppendEnd => "줄 끝에서 입력",
            Cmd::InsertStart => "줄 첫 글자에서 입력",
            Cmd::OpenBelow => "아래에 줄 열기",
            Cmd::OpenAbove => "위에 줄 열기",
            Cmd::DeleteChar => "글자 지우기",
            Cmd::DeleteCharBack => "앞 글자 지우기",
            Cmd::DeleteToEnd => "줄 끝까지 지우기",
            Cmd::ChangeToEnd => "줄 끝까지 바꾸기",
            Cmd::PasteAfter => "뒤에 붙이기",
            Cmd::PasteBefore => "앞에 붙이기",
            Cmd::Undo => "실행 취소",
            Cmd::Redo => "다시 하기",
            Cmd::VisualSwap => "고른 범위의 다른 끝으로",
            Cmd::HalfPageDown => "반 화면 아래",
            Cmd::HalfPageUp => "반 화면 위",
        }
    }
}

/// visual 고르기의 종류 (`v`, `V`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualKind {
    Char,
    Line,
}

/// 레지스터 (vim의 이름 없는 레지스터). 줄 단위면 글이 '\n'으로 끝난다 (nvim이 클립보드에 넣는 모양과 같다)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Register {
    pub text: String,
    pub linewise: bool,
}

impl Register {
    /// 시스템 클립보드에서 읽은 글: '\n'으로 끝나면 줄 단위 (nvim 클립보드 제공자와 같다)
    pub fn from_clipboard(text: String) -> Register {
        let linewise = text.ends_with('\n');
        Register { text, linewise }
    }
}

// ---- 글자·줄 ----

pub fn char_at(t: &str, p: usize) -> Option<char> {
    t.get(p..)?.chars().next()
}

pub fn next(t: &str, p: usize) -> usize {
    char_at(t, p).map(|c| p + c.len_utf8()).unwrap_or(p)
}

pub fn prev(t: &str, p: usize) -> usize {
    t[..p].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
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

/// 줄의 첫 공백 아닌 글자 (모두 공백이면 줄 끝)
pub fn first_nonblank(t: &str, ls: usize) -> usize {
    let le = line_end(t, ls);
    t[ls..le].char_indices().find(|(_, c)| !blank(*c)).map(|(i, _)| ls + i).unwrap_or(le)
}

/// 줄 처음부터 p까지의 화면 칸 수
pub fn col_of(t: &str, p: usize) -> usize {
    t[line_start(t, p)..p].chars().map(char_width).sum()
}

/// 줄 처음 ls에서 화면 열 col을 덮는 글자의 위치 (줄이 짧으면 줄 끝)
pub fn pos_at_col(t: &str, ls: usize, col: usize) -> usize {
    let le = line_end(t, ls);
    let mut w = 0;
    for (i, c) in t[ls..le].char_indices() {
        let cw = char_width(c);
        if w + cw > col {
            return ls + i;
        }
        w += cw;
    }
    le
}

/// normal 모드의 커서: 빈 줄이 아니면 줄 끝('\n' 자리)에 있을 수 없다 (마지막 글자 위로)
pub fn clamp_normal(t: &str, p: usize) -> usize {
    let p = p.min(t.len());
    let (ls, le) = (line_start(t, p), line_end(t, p));
    if p >= le && le > ls {
        prev(t, le)
    } else {
        p
    }
}

// ---- 단어 ----

fn is_hangul(c: char) -> bool {
    matches!(c, '\u{AC00}'..='\u{D7A3}' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{A960}'..='\u{A97F}' | '\u{D7B0}'..='\u{D7FF}')
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}')
}

/// 글자 갈래: 0 공백, 1 기호, 2 영문·숫자·`_`, 3 한글, 4 한자·가나. WORD면 공백(0)과 나머지(1)뿐
fn class(c: char, big: bool) -> u8 {
    if blank(c) {
        0
    } else if big {
        1
    } else if is_hangul(c) {
        3
    } else if is_cjk(c) {
        4
    } else if c.is_alphanumeric() || c == '_' {
        2
    } else {
        1
    }
}

/// 낱말 갈래 (찾기 `*` `#`의 낱말 경계, search.rs): 0 공백, 1 기호, 2 영문·숫자·`_`, 3 한글, 4 한자·가나
pub fn word_class(c: char) -> u8 {
    class(c, false)
}

fn class_at(t: &str, p: usize, big: bool) -> u8 {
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

// ---- 이동 ----

/// 이동한 자리. 움직일 수 없으면 None (줄 처음에서 `h`, 끝 줄에서 `j`).
/// `want`는 세로 이동이 지킬 화면 열. `count`가 None이면 1 (`gg`·`G`는 처음·끝 줄)
pub fn motion(t: &str, p: usize, m: Motion, count: Option<usize>, want: usize) -> Option<usize> {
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
    let q = match m {
        Motion::Left => {
            let ls = line_start(t, p);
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
        Motion::WordNext => repeat(&|q| word_next(t, q, false)),
        Motion::BigWordNext => repeat(&|q| word_next(t, q, true)),
        Motion::WordPrev => repeat(&|q| word_prev(t, q, false)),
        Motion::BigWordPrev => repeat(&|q| word_prev(t, q, true)),
        Motion::WordEnd => repeat(&|q| word_end(t, q, false, false)),
        Motion::BigWordEnd => repeat(&|q| word_end(t, q, true, false)),
        Motion::LineStart => line_start(t, p),
        Motion::FirstChar => first_nonblank(t, line_start(t, p)),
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
        Motion::ParagraphNext => repeat(&|q| paragraph_next(t, q)),
        Motion::ParagraphPrev => repeat(&|q| paragraph_prev(t, q)),
        Motion::FirstLine => to_line(count.map(|c| c.max(1) - 1).unwrap_or(0).min(last)),
        Motion::LastLine => to_line(count.map(|c| c.max(1) - 1).unwrap_or(last).min(last)),
    };
    if q == p && !matches!(m, Motion::FirstLine | Motion::LastLine | Motion::LineStart | Motion::FirstChar | Motion::LineEnd) {
        return None;
    }
    Some(q)
}

/// 연산자가 다룰 범위 `[start, end)`와 줄 단위인가. 이동이 실패하면 None, 범위가 비면 start == end.
/// 줄 단위면 start는 첫 줄의 처음, end는 끝 줄의 줄 끝('\n' 자리)이다
pub fn op_range(t: &str, p: usize, m: Motion, count: Option<usize>, op: Operator, want: usize) -> Option<(usize, usize, bool)> {
    let big = matches!(m, Motion::BigWordNext | Motion::BigWordPrev | Motion::BigWordEnd);
    // `cw`는 단어 위에서 `ce`처럼 (뒤 공백을 넣지 않는다, `:h cw`)
    if op == Operator::Change && matches!(m, Motion::WordNext | Motion::BigWordNext) && class_at(t, p, big) != 0 {
        let mut q = word_end(t, p, big, true);
        for _ in 1..count.unwrap_or(1).max(1) {
            q = word_end(t, q, big, false);
        }
        return Some((p, inclusive_end(t, q), false));
    }
    let q = motion(t, p, m, count, want)?;
    let (s, e) = (p.min(q), p.max(q));
    match m.kind() {
        Kind::Linewise => Some(lines_range(t, line_of(t, s), line_of(t, e))),
        Kind::Inclusive => Some((s, inclusive_end(t, e), false)),
        Kind::Exclusive => {
            let mut e = e;
            // `dw`: 넘어간 마지막 단어가 줄 끝이면 다음 줄로 넘어가지 않는다 (`:h dw` 특례)
            if matches!(m, Motion::WordNext | Motion::BigWordNext) && line_of(t, q) > line_of(t, p) {
                let ls = line_start(t, q);
                if t[ls..q].chars().all(blank) {
                    e = (ls - 1).max(p);
                }
            }
            // 끝이 줄 처음이면 앞 줄 끝까지만 (`:h exclusive`). 시작이 줄 첫 글자 앞이면 줄 단위가 된다
            if e > s && e == line_start(t, e) && line_of(t, s) < line_of(t, e) {
                if s <= first_nonblank(t, line_start(t, s)) {
                    return Some(lines_range(t, line_of(t, s), line_of(t, e) - 1));
                }
                e -= 1;
            }
            Some((s, e, false))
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

/// a째 줄부터 b째 줄까지 (줄 단위 범위)
pub fn lines_range(t: &str, a: usize, b: usize) -> (usize, usize, bool) {
    let s = nth_line_start(t, a);
    let e = line_end(t, nth_line_start(t, b));
    (s, e, true)
}

/// 텍스트 객체 범위 `[start, end)`. 줄 끝이나 빈 줄이면 None
pub fn textobj(t: &str, p: usize, obj: TextObj, count: usize) -> Option<(usize, usize)> {
    let c = char_at(t, p)?;
    if c == '\n' {
        return None;
    }
    let (ls, le) = (line_start(t, p), line_end(t, p));
    // p가 든 같은 갈래 글자 덩어리 (줄을 넘지 않는다)
    let run = |q: usize| {
        let k = class_at(t, q, false);
        let mut s = q;
        while s > ls && class_at(t, prev(t, s), false) == k {
            s = prev(t, s);
        }
        let mut e = q;
        while e < le && class_at(t, e, false) == k {
            e = next(t, e);
        }
        (s, e)
    };
    let (s, mut e) = run(p);
    let n = count.max(1);
    match obj {
        TextObj::InnerWord => {
            for _ in 1..n {
                if e >= le {
                    break;
                }
                e = run(e).1;
            }
            Some((s, e))
        }
        TextObj::AWord => {
            let mut s = s;
            for i in 0..n {
                let on_blank = class_at(t, if i == 0 { p } else { e }, false) == 0;
                if i > 0 && e >= le {
                    break;
                }
                if i > 0 {
                    e = run(e).1;
                }
                if on_blank {
                    // 공백 위: 공백 + 다음 단어
                    if e < le {
                        e = run(e).1;
                    }
                } else if e < le && class_at(t, e, false) == 0 {
                    // 단어 + 뒤 공백
                    e = run(e).1;
                } else if i == 0 && s > ls && class_at(t, prev(t, s), false) == 0 {
                    // 뒤 공백이 없으면 앞 공백
                    s = run(prev(t, s)).0;
                }
            }
            Some((s, e))
        }
    }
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
        let q = motion(&t, p, m, count, col_of(&t, p)).map(|q| clamp_normal(&t, q)).unwrap_or(p);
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
        let next = |p| motion(t, p, Motion::ParagraphNext, None, 0).unwrap();
        let prev = |p| motion(t, p, Motion::ParagraphPrev, None, 0).unwrap();
        assert_eq!(at_(next(0)), "a\nb\n|\n\nc\n  \nd", "}} 다음 빈 줄");
        assert_eq!(at_(next(4)), "a\nb\n\n\nc\n  \nd|", "빈 줄들을 지나 다음 문단, 공백만 있는 줄은 빈 줄이 아니다 → 글 끝");
        assert_eq!(at_(prev(t.len())), "a\nb\n\n|\nc\n  \nd");
        assert_eq!(at_(prev(2)), "|a\nb\n\n\nc\n  \nd", "앞 빈 줄이 없으면 글 처음");
        assert_eq!(motion(t, 0, Motion::ParagraphNext, Some(2), 0).map(at_), Some("a\nb\n\n\nc\n  \nd|".into()));
        let (t2, p) = at("|a\nb\n\nc");
        assert_eq!(op_range(&t2, p, Motion::ParagraphNext, None, Operator::Delete, 0).map(|(s, e, l)| (t2[s..e].to_string(), l)), Some(("a\nb".into(), true)), "줄 처음에서 d}}는 줄 단위");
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
            op_range(&t, p, m, None, op, col_of(&t, p)).map(|(a, b, l)| (t[a..b].to_string(), l))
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
        let o = |s: &str, obj| {
            let (t, p) = at(s);
            textobj(&t, p, obj, 1).map(|(a, b)| t[a..b].to_string())
        };
        assert_eq!(o("foo b|ar baz", TextObj::InnerWord).as_deref(), Some("bar"));
        assert_eq!(o("foo b|ar baz", TextObj::AWord).as_deref(), Some("bar "));
        assert_eq!(o("foo b|ar", TextObj::AWord).as_deref(), Some(" bar"), "뒤 공백이 없으면 앞 공백");
        assert_eq!(o("foo|  bar", TextObj::AWord).as_deref(), Some("  bar"), "공백 위에서는 공백 + 단어");
        assert_eq!(o("porchr|를 쓴다", TextObj::InnerWord).as_deref(), Some("를"));
        assert_eq!(o("a\n|\nb", TextObj::InnerWord), None);
    }
}
