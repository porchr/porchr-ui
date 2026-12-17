//! flash.nvim식 글자 찾기 칠하기와 `s` 이름표 뛰기 (LazyVim 기본 설정과 같게, 입력창과 대화 창·canvas window).
//! 동작은 flash.nvim을 얹은 nvim과 맞댄다 (`tests/vim/flash.txt`, `tests/vim/flash.lua`, `src/vim_parity.rs`).
//!
//! **글자 찾기 (`f` `F` `t` `T` `;` `,`):** 이동은 edit.rs `find_char`(줄을 넘어 찾는다, smartcase). 여기서는 그 뒤의 모양을 맡는다.
//! - 찾는 동안(글자를 기다릴 때부터) 커서에서 찾는 쪽의 보이는 글을 흐리게, 보이는 곳의 찾는 글자를 모두 이름표 색으로 칠한다
//!   (`t` `T`는 설 곳을 맞는 곳 색으로, 찾는 글자를 이름표 색으로)
//! - 칠한 것이 남아 있는 동안 같은 글자 키를 다시 누르면 글자를 묻지 않고 다음·앞으로: 소문자(`f` `t`)는 처음 찾은 쪽, 대문자(`F` `T`)는
//!   그 반대 (flash `char_actions`). `;` `,`도 그대로. 다른 찾기 키(`f` 뒤의 `t`)는 새로 찾는다
//! - 다른 까닭으로 커서·글·모드·창이 바뀌거나 normal·visual에서 `Esc`를 누르면 칠한 것을 끈다. `y` 연산자 뒤의 찾기는 바로 끈다.
//!   글자를 기다리다 글자가 아닌 키(Ctrl+C 등)로 그만두어도 끈다
//! - 앞서 찾은 글자가 없으면 `;` `,`도 글자를 묻는다: `f`로 기억하고 `;`는 앞으로, `,`는 뒤로 (연산자 뒤에서도)
//!
//! **이름표 뛰기 (`s`):** 친 글(smartcase)이 맞는 보이는 곳마다 그 뒤 글자 자리에 이름표를 붙이고, 이름표를 치면 그 맞는 곳 처음으로 간다.
//! - 이름표는 `asdfghjklqwertyuiopzxcvbnm`과 그 대문자, 커서에서 가까운 차례로 (줄 × 화면 폭 + 바이트 열의 차, 같으면 앞 것).
//!   보이는 맞는 곳 바로 뒤에 오는 글자는 이름표로 쓰지 않는다: 그 글자를 치면 찾는 글을 늘린다. 글을 늘려도 소문자 이름표는 그 자리에 남는다
//! - `Enter`는 커서 다음(끝이면 처음부터)의 맞는 곳으로, `BS`는 친 글 한 글자를 지운다, `Esc`·맞는 곳이 없는 글자는 그만둔다
//! - 연산자 뒤면 커서에서 그 맞는 곳 첫 글자까지(그 글자도), visual이면 고른 범위를 늘린다. 숫자는 쓰지 않는다. `Esc`로 그만두면 visual도
//!   끝난다 (flash는 그만둘 때 Esc를 다시 넣는다). 키를 기다리는 동안 포커스가 다른 창으로 가면(답 창) 그만두고 그 키는 그 창으로
//! - flash.nvim과 다른 곳: flash는 창 바로 아래 줄 첫 칸의 맞는 곳에도 (보이지 않는) 이름표를 붙인다. porchr는 보이는 곳만.
//!   다른 window로는 뛰지 않는다 (flash는 모든 창). `.`는 연산자를 같은 자리까지 되풀이한다 (flash는 이름표를 다시 묻는다).
//!   이름표에서 뺄 글자(맞는 곳 바로 뒤 글자)는 보이는 맞는 곳에서만 본다 (flash는 글 전체: 보이지 않는 곳에만 `as`가 있으면 flash는 `s`를
//!   이름표로 쓰지 않고 porchr는 쓴다. 긴 대화 창에서 키마다 글 전체를 훑지 않게).
//!   한글 자판 상태에서는 대문자 이름표를 칠 수 없다 (터미널이 Shift를 빼고 자모만 보낸다)
//! - 글자 찾기는 flash처럼 `;` `,`·반대 키로 쪽을 뒤집어도 처음 키의 모양(`t`는 찾은 글자 앞, `T`는 뒤에 선다, 연산자 범위는 `f` `t`면 끝 글자를
//!   넣고 `F` `T`면 뺀다)을 지키고, 반대쪽으로 간 뒤 그 앞 맞는 곳이 처음 찾은 쪽에 있으면 그 뒤로는 끝에서 돌아 찾는다 (보이는 곳 전체를
//!   흐리게, 보이는 맞는 곳을 모두 칠한다)

use crate::edit::{self, Find};
use crate::keymap::WinName;
use crate::search::{self, Pattern};
use std::collections::HashMap;

/// 이름표 글자 (flash.nvim 기본 `labels`). 대문자도 쓴다
pub const LABELS: &str = "asdfghjklqwertyuiopzxcvbnm";

/// 칠하는 까닭 (flash 이름표 `FlashBackdrop` `FlashMatch` `FlashCurrent` `FlashLabel`). 겹치면 뒤 것이 이긴다
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Paint {
    Backdrop,
    Match,
    Current,
    Label,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    /// `f` `F` `t` `T`: (앞으로인가, 그 앞까지인가), 찾는 글자 (글자를 기다리는 동안 None)
    Char { forward: bool, till: bool, find: Option<Find> },
    /// `s`: 친 글
    Jump { pattern: String },
}

/// 그릴 것: 칠할 범위 `[s, e)`와 이름표 (자리, 글자). 이름표 자리가 줄 끝이면 줄 끝 뒤에 그린다
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Painted {
    pub marks: Vec<(usize, usize, Paint)>,
    pub labels: Vec<(usize, char)>,
    /// 흐리게가 아닌 범위의 가장 긴 길이 ([`Painted::at`]이 얼마나 앞까지 볼지)
    longest: usize,
}

impl Painted {
    /// 글자 위치 i를 칠하는 까닭 (가장 센 것). 처음 자리 차례로 놓여 있어 i 앞의 짧은 범위만 거꾸로 본다 (입력창 그리기가 글자마다 부른다)
    pub fn at(&self, i: usize) -> Option<Paint> {
        // 흐리게는 넓은 범위 하나라 따로, 나머지(맞는 곳·이름표)는 짧다
        let mut best = self.marks.iter().filter(|m| m.2 == Paint::Backdrop && m.0 <= i && i < m.1).map(|m| m.2).max();
        let k = self.marks.partition_point(|m| m.0 <= i);
        for m in self.marks[..k].iter().rev() {
            if m.2 == Paint::Backdrop {
                continue;
            }
            if i - m.0 > self.longest {
                break;
            }
            if i < m.1 {
                best = best.max(Some(m.2));
            }
        }
        best
    }

    pub fn label_at(&self, i: usize) -> Option<char> {
        let k = self.labels.partition_point(|l| l.0 < i);
        self.labels.get(k).filter(|l| l.0 == i).map(|l| l.1)
    }

    /// 찾기 좋게 놓는다: 칠할 범위와 이름표를 처음 자리 차례로, 흐리게가 아닌 범위의 가장 긴 길이
    fn sorted(mut self) -> Self {
        self.marks.sort_by_key(|m| m.0);
        self.labels.sort();
        self.longest = self.marks.iter().filter(|m| m.2 != Paint::Backdrop).map(|m| m.1 - m.0).max().unwrap_or(0);
        self
    }
}

#[derive(Debug, Clone)]
pub struct Flash {
    /// 찾는 창 (입력창 또는 대화 창·canvas window)
    pub win: WinName,
    pub mode: Mode,
    /// 만든 때의 커서: 흐리게 칠하는 곳과 다음 맞는 곳(`FlashCurrent`)을 여기서 센다 (flash `state.pos`)
    pub start: usize,
    /// 마지막으로 본 (커서, 글 판, 입력 모드인가): 찾기 밖의 키가 이것을 바꾸면 끈다
    pub seen: (usize, u64, bool),
    /// `s`: 보이는 맞는 곳 `[s, e)`와 이름표 (이름표가 남지 않은 맞는 곳은 None)
    pub matches: Vec<(usize, usize, Option<char>)>,
    /// `s`: 다음 맞는 곳 (Enter가 가는 곳)
    pub target: Option<(usize, usize)>,
    /// `s`: 맞는 곳 처음 → 앞서 붙인 소문자 이름표 (글을 늘려도 그 자리에 남게, flash `reuse = "lowercase"`)
    used: HashMap<usize, char>,
    /// 글자 찾기가 반대쪽으로 간 뒤 돌아 찾기를 켰다 (flash char `M.prev`: 그 뒤 찾기는 끝에서 돌고, 보이는 곳 전체를 흐리게·보이는 맞는 곳을 모두 칠한다)
    pub wrap: bool,
    /// 글자 찾기: 다음 맞는 곳은 만든 때의 커서에서 이 숫자째 (flash는 찾기 키마다 그 키의 숫자 `count1`로 다음 맞는 곳을 다시 정한다.
    /// 커서가 움직이면 다시 그릴 때 하나째로 돌아가니, 숫자를 준 `;` `,`·찾기 키가 못 갔을 때만 남는다)
    count: usize,
}

/// `s`에서 친 키 하나의 결과
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// 더 친다 (이름표를 고쳤다)
    More,
    /// 그 자리로 간다
    Jump(usize),
    /// 그만둔다
    Exit,
}

/// 찾기에 쓰는 글과 보이는 곳
pub struct View<'a> {
    pub text: &'a str,
    pub cursor: usize,
    /// 보이는 글 `[from, to)`
    pub from: usize,
    pub to: usize,
    /// 이름표 차례의 줄 폭 (flash `vim.go.columns`)
    pub columns: usize,
}

impl Flash {
    pub fn char_wait(win: WinName, forward: bool, till: bool, start: usize) -> Self {
        Self::new(win, Mode::Char { forward, till, find: None }, start)
    }

    pub fn jump(win: WinName, start: usize) -> Self {
        Self::new(win, Mode::Jump { pattern: String::new() }, start)
    }

    fn new(win: WinName, mode: Mode, start: usize) -> Self {
        Self { win, mode, start, seen: (start, 0, false), matches: vec![], target: None, used: HashMap::new(), wrap: false, count: 1 }
    }

    pub fn is_jump(&self) -> bool {
        matches!(self.mode, Mode::Jump { .. })
    }

    /// 글자 찾기를 칠하고 있고 찾는 글자가 있으면 그 찾기
    pub fn char_find(&self) -> Option<Find> {
        match self.mode {
            Mode::Char { find, .. } => find,
            Mode::Jump { .. } => None,
        }
    }

    /// 그릴 것 (보이는 곳만)
    pub fn paint(&self, v: &View) -> Painted {
        match &self.mode {
            Mode::Char { forward, till, find } => self.paint_char(v, *forward, *till, *find),
            Mode::Jump { pattern } => self.paint_jump(v, pattern.is_empty()),
        }
        .sorted()
    }

    fn paint_char(&self, v: &View, forward: bool, till: bool, find: Option<Find>) -> Painted {
        let t = v.text;
        let start = self.start.min(t.len());
        let mut out = Painted::default();
        // 흐리게: 찾는 쪽 (앞으로면 커서 글자 다음부터, 뒤로면 커서 앞까지). 돌아 찾으면 보이는 곳 전체
        let (bs, be) = if self.wrap {
            (v.from, v.to)
        } else if forward {
            (edit::next(t, start).max(v.from), v.to)
        } else {
            (v.from, start.min(v.to))
        };
        if bs < be {
            out.marks.push((bs, be, Paint::Backdrop));
        }
        let Some(f) = find else { return out };
        // 맞는 곳: (설 곳, 찾은 글자 자리). 보이는 곳과 만든 때의 커서 사이만 훑는다 (다음 맞는 곳이 보이는지만 알면 된다. t T의 설 곳은
        // 찾은 글자 한 글자 옆이라 한 글자 넓게)
        let lo = edit::prev(t, v.from.min(start));
        let hi = edit::next(t, v.to.max(edit::next(t, start)).min(t.len())).min(t.len());
        let hits = char_hits(t, f, till, forward, lo, hi);
        let visible = |p: usize| p >= v.from && p < v.to;
        // 다음 맞는 곳: 만든 때의 커서에서 찾는 쪽으로 처음 것 (돌아 찾으면 끝에서 돌아, 보이지 않으면 반대쪽, 그것도 아니면 없다).
        // 돌아 찾으면(반대쪽으로 간 뒤에만) 훑은 곳 밖을 돌아 올 수 있다: 훑은 곳에 없을 때만 밖을 가까운 쪽부터 보고 처음 것에서 멈춘다
        // (밖이면 보이지 않으니 있나 없나만 알면 된다)
        let outside = |from: usize, to: usize, rev: bool| if self.wrap { first_hit(t, f, till, forward, from, to, rev) } else { None };
        let wrap_to = |p: Option<&(usize, usize)>| if self.wrap { p.map(|h| h.0) } else { None };
        // 숫자째([`Flash::count`])는 돌지 않을 때만 (돌아 찾으면 맞는 곳이 있는 한 늘 간다)
        let n = if self.wrap { 1 } else { self.count.max(1) };
        let after = hits.iter().map(|h| h.0).filter(|p| *p > start).nth(n - 1).or_else(|| outside(hi, t.len(), false)).or_else(|| outside(0, lo, false)).or_else(|| wrap_to(hits.first()));
        let before = hits.iter().map(|h| h.0).rev().filter(|p| *p < start).nth(n - 1).or_else(|| outside(0, lo, true)).or_else(|| outside(hi, t.len(), true)).or_else(|| wrap_to(hits.last()));
        let (first, second) = if forward { (after, before) } else { (before, after) };
        let target = first.filter(|p| visible(*p)).or(second.filter(|p| visible(*p)));
        // 칠하는 맞는 곳: 보이는 곳에서 만든 때의 커서부터 찾는 쪽만 (flash char는 돌지 않아 그 자리까지만 찾는다).
        // f F는 다음 맞는 곳도 이름표 색, t T는 맞는 곳 색 (flash: `current`가 f면 이름표 이름표)
        let ahead = |p: usize| self.wrap || if forward { p >= start } else { p <= start };
        for &(land, at) in hits.iter().filter(|h| visible(h.0) && ahead(h.0)) {
            let base = if Some(land) == target && !till { Paint::Label } else { Paint::Match };
            out.marks.push((land, edit::next(t, land), base));
            // 찾은 글자: 이름표 색 (커서 자리면 칠하지 않는다)
            if at != v.cursor {
                out.marks.push((at, edit::next(t, at), Paint::Label));
            }
        }
        out
    }

    fn paint_jump(&self, v: &View, empty: bool) -> Painted {
        let mut out = Painted::default();
        if v.from < v.to {
            out.marks.push((v.from, v.to, Paint::Backdrop));
        }
        if empty {
            return out;
        }
        let t = v.text;
        for &(s, e, label) in &self.matches {
            let p = if self.target == Some((s, e)) { Paint::Current } else { Paint::Match };
            out.marks.push((s, e, p));
            // 이름표는 맞는 곳 바로 뒤 글자 자리 (커서 자리면 보이지 않는다, 쳐서 갈 수는 있다)
            if let Some(c) = label.filter(|_| e != v.cursor) {
                out.labels.push((e.min(t.len()), c));
            }
        }
        out
    }

    /// `s`: 친 글이 바뀌었다. 보이는 맞는 곳·다음 맞는 곳·이름표를 다시 정한다. 긴 글(대화 창)에서도 키마다 보이는 곳 둘레만 찾는다
    pub fn relabel(&mut self, v: &View, opts: search::Opts) {
        let Mode::Jump { pattern } = &self.mode else { return };
        self.matches.clear();
        self.target = None;
        if pattern.is_empty() {
            return;
        }
        let pat = Pattern::typed(pattern, opts);
        let t = v.text;
        let shown = search::find_in(t, v.from, v.to.min(t.len()), &pat);
        self.target = jump_target(t, &shown, self.start, v, &pat);
        // 이름표로 쓸 글자: 소문자·대문자 차례에서 보이는 맞는 곳 바로 뒤 글자를 뺀다 (대소문자 둘 다. flash labeler `skip`은 글 전체를 보지만
        // 이름표는 보이는 맞는 곳에만 붙으니 보이는 곳만 본다)
        let mut after: Vec<char> = vec![];
        for &(_, e) in &shown {
            if let Some(c) = edit::char_at(t, e) {
                // 대소문자를 가리는 글(smartcase)이면 flash는 소문자 이름표 묶음으로 찾아 소문자 글자만 걸린다
                if !pat.ignore_case && !c.is_lowercase() {
                    continue;
                }
                let c = search::fold(c);
                if !after.contains(&c) {
                    after.push(c);
                }
            }
        }
        let mut free: Vec<char> = LABELS.chars().chain(LABELS.chars().map(|c| c.to_ascii_uppercase())).filter(|c| !after.contains(&search::fold(*c))).collect();
        // 커서에서 가까운 차례 (줄 × 폭 + 줄 안 바이트 열의 차, 같으면 앞 것). 줄 번호는 보이는 곳 처음에서 이어 센다 (비교마다 글 처음부터 세지 않게)
        let nl = |a: usize, b: usize| t.as_bytes()[a..b].iter().filter(|c| **c == b'\n').count();
        let top = v.from.min(t.len());
        let base = edit::line_of(t, top);
        let (mut line, mut at) = (base, top);
        let mut keys: Vec<i64> = Vec::with_capacity(shown.len());
        for m in &shown {
            line += nl(at, m.0);
            at = m.0;
            keys.push(((line + 1) * v.columns + (m.0 - edit::line_start(t, m.0))) as i64);
        }
        let cur = v.cursor.min(t.len());
        let cur_line = if cur >= top { base + nl(top, cur) } else { edit::line_of(t, cur) };
        let from = ((cur_line + 1) * v.columns + (cur - edit::line_start(t, cur))) as i64;
        let mut order: Vec<usize> = (0..shown.len()).collect();
        order.sort_by_key(|&i| (keys[i] - from).abs());
        let mut labels: HashMap<usize, char> = HashMap::new();
        // 앞서 붙인 이름표를 먼저 그 자리에
        for &i in &order {
            let s = shown[i].0;
            if let Some(&c) = self.used.get(&s) {
                if let Some(k) = free.iter().position(|x| *x == c) {
                    free.remove(k);
                    labels.insert(s, c);
                }
            }
        }
        for &i in &order {
            let s = shown[i].0;
            if labels.contains_key(&s) {
                continue;
            }
            if free.is_empty() {
                break;
            }
            labels.insert(s, free.remove(0));
        }
        for (&p, &c) in &labels {
            if c.is_lowercase() {
                self.used.insert(p, c);
            }
        }
        self.matches = shown.into_iter().map(|(s, e)| (s, e, labels.get(&s).copied())).collect();
    }

    /// `s`에서 친 키 (글자, Enter, BS, Esc)
    pub fn jump_key(&mut self, key: JumpKey, v: &View, opts: search::Opts) -> Step {
        let Mode::Jump { pattern } = &mut self.mode else { return Step::Exit };
        match key {
            JumpKey::Esc => Step::Exit,
            JumpKey::Enter => self.target.map(|m| Step::Jump(m.0)).unwrap_or(Step::Exit),
            JumpKey::Backspace => {
                pattern.pop();
                self.relabel(v, opts);
                Step::More
            }
            JumpKey::Char(c, alt) => {
                // 이름표면 그 자리로 (친 글이 있을 때만)
                if !pattern.is_empty() {
                    for k in [Some(c), alt].into_iter().flatten() {
                        if let Some(&(s, _, _)) = self.matches.iter().find(|m| m.2 == Some(k)) {
                            return Step::Jump(s);
                        }
                    }
                }
                pattern.push(c);
                self.relabel(v, opts);
                if self.matches.is_empty() {
                    Step::Exit
                } else {
                    Step::More
                }
            }
        }
    }
}

/// `s`에서 친 키
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JumpKey {
    /// 친 글자와 (한글 자판이면) 같은 자리 영문 글자
    Char(char, Option<char>),
    Enter,
    Backspace,
    Esc,
}

/// `s`의 다음 맞는 곳 (Enter가 가는 곳, `FlashCurrent`): 만든 때의 커서 뒤 첫 맞는 곳 (없으면 돌아서 맨 처음 것), 보이지 않으면 커서 앞
/// 마지막 맞는 곳 (없으면 돌아서 맨 끝 것), 그것도 보이지 않으면 없다 (flash `update_target`). 보이는 곳 밖은 있나 없나만 본다
fn jump_target(t: &str, shown: &[(usize, usize)], start: usize, v: &View, pat: &Pattern) -> Option<(usize, usize)> {
    #[derive(PartialEq)]
    enum Hit {
        Seen((usize, usize)),
        Hidden,
        Nothing,
    }
    let (from, to, len) = (v.from.min(t.len()), v.to.min(t.len()), t.len());
    let any = |a: usize, b: usize| a < b && search::find_first(t, a, b, pat).is_some();
    let seen = |m: Option<&(usize, usize)>| m.map_or(Hit::Nothing, |m| Hit::Seen(*m));
    let after = start + 1;
    let next = if start < from && any(after, from) {
        Hit::Hidden
    } else if let Some(m) = shown.iter().find(|m| m.0 > start) {
        Hit::Seen(*m)
    } else if any(to.max(after), len) {
        Hit::Hidden
    } else if any(0, from.min(after)) {
        // 커서 뒤에 없으면 돌아서 맨 처음 것: 보이는 곳 앞에 있다
        Hit::Hidden
    } else {
        seen(shown.first())
    };
    if let Hit::Seen(m) = next {
        return Some(m);
    }
    let prev = if start > to && any(to, start) {
        Hit::Hidden
    } else if let Some(m) = shown.iter().rev().find(|m| m.0 < start) {
        Hit::Seen(*m)
    } else if any(0, from.min(start)) {
        Hit::Hidden
    } else if any(to.max(start), len) {
        // 커서 앞에 없으면 돌아서 맨 끝 것: 보이는 곳 뒤에 있다
        Hit::Hidden
    } else {
        seen(shown.last())
    };
    match prev {
        Hit::Seen(m) => Some(m),
        _ => None,
    }
}

/// 글자 찾기의 맞는 곳들 `[from, to)`: (설 곳, 찾은 글자 자리). `f` `F`는 둘이 같고, `t`는 찾은 글자 앞, `T`는 뒤 (줄바꿈이면 설 곳이 아니다)
fn char_hits(t: &str, f: Find, till: bool, forward: bool, from: usize, to: usize) -> Vec<(usize, usize)> {
    scanned(to - from);
    let mut out: Vec<(usize, usize)> = t[from..to].char_indices().filter_map(|(i, c)| land(t, f, till, forward, from + i, c).map(|l| (l, from + i))).collect();
    out.sort();
    out
}

/// 글자 c(자리 at)가 찾는 글자면 설 곳: `t`는 앞으로면 그 앞 글자, 뒤로면 그 뒤 글자 (줄바꿈이면 설 곳이 아니다)
fn land(t: &str, f: Find, till: bool, forward: bool, at: usize, c: char) -> Option<usize> {
    if !f.hits(c) {
        return None;
    }
    if !till {
        return Some(at);
    }
    let land = if forward {
        (at > 0).then(|| edit::prev(t, at))?
    } else {
        Some(edit::next(t, at)).filter(|l| *l < t.len())?
    };
    (edit::char_at(t, land) != Some('\n')).then_some(land)
}

/// [`char_hits`]의 처음 것 하나만 (`rev`면 끝에서부터): 맞는 곳이 있나만 볼 때 글을 다 훑지 않는다
fn first_hit(t: &str, f: Find, till: bool, forward: bool, from: usize, to: usize, rev: bool) -> Option<usize> {
    let s = &t[from..to];
    let mut look = |(i, c): (usize, char)| {
        scanned(c.len_utf8());
        land(t, f, till, forward, from + i, c)
    };
    if rev {
        s.char_indices().rev().find_map(&mut look)
    } else {
        s.char_indices().find_map(&mut look)
    }
}

#[cfg(test)]
thread_local! {
    /// 시험: 칠하며 훑은 바이트 수
    static SCANNED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn scanned(_n: usize) {
    #[cfg(test)]
    SCANNED.with(|s| s.set(s.get() + _n));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(t: &str, cursor: usize) -> View<'_> {
        View { text: t, cursor, from: 0, to: t.len(), columns: 80 }
    }

    fn opts() -> search::Opts {
        search::Opts { ignorecase: true, smartcase: true, ..search::Opts::default() }
    }

    /// 칠한 모양을 nvim 맞대기와 같은 글로: 줄마다 글자 하나에 `.` `b` `m` `c` `l`
    fn shape(t: &str, p: &Painted) -> String {
        let mut out = String::new();
        for (i, c) in t.char_indices() {
            if c == '\n' {
                out.push('/');
                continue;
            }
            out.push(match p.at(i) {
                None => '.',
                Some(Paint::Backdrop) => 'b',
                Some(Paint::Match) => 'm',
                Some(Paint::Current) => 'c',
                Some(Paint::Label) => 'l',
            });
        }
        out
    }

    #[test]
    fn char_mode_paints_like_flash() {
        let t = "abc abc\nabc Abc";
        let f = |ch: char, forward: bool, till: bool| Find { ch, forward, till, skip: false, fold: true, motion_forward: forward, wrap: false };
        // fb: 커서 1, 만든 때 0
        let mut fl = Flash::char_wait(WinName::INPUT, true, false, 0);
        assert_eq!(shape(t, &fl.paint(&view(t, 0))), ".bbbbbb/bbbbbbb", "글자를 기다리는 동안 흐리게만");
        fl.mode = Mode::Char { forward: true, till: false, find: Some(f('b', true, false)) };
        assert_eq!(shape(t, &fl.paint(&view(t, 1))), ".lbbblb/blbbblb");
        assert_eq!(shape(t, &fl.paint(&view(t, 5))), ".lbbbmb/blbbblb", "커서의 맞는 곳은 맞는 곳 색, 다음 맞는 곳은 그대로");
        // tb
        let mut fl = Flash::char_wait(WinName::INPUT, true, true, 0);
        fl.mode = Mode::Char { forward: true, till: true, find: Some(f('b', true, true)) };
        assert_eq!(shape(t, &fl.paint(&view(t, 0))), "mlbbmlb/mlbbmlb");
        // Ta (커서 끝에서)
        let mut fl = Flash::char_wait(WinName::INPUT, false, true, 14);
        fl.mode = Mode::Char { forward: false, till: true, find: Some(f('a', false, true)) };
        assert_eq!(shape(t, &fl.paint(&view(t, 13))), "lmbblmb/lmbblm.");
    }

    #[test]
    fn jump_labels_by_distance_skip_next_chars_and_reuse() {
        let t = "abc abc\nabc Abc";
        let mut fl = Flash::jump(WinName::INPUT, 0);
        let v = view(t, 0);
        assert_eq!(fl.jump_key(JumpKey::Char('b', None), &v, opts()), Step::More);
        let p = fl.paint(&v);
        assert_eq!(shape(t, &p), "bcbbbmb/bmbbbmb");
        assert_eq!(p.labels, vec![(2, 'a'), (6, 's'), (10, 'd'), (14, 'f')], "c는 맞는 곳 뒤 글자라 이름표가 아니다");
        assert_eq!(fl.jump_key(JumpKey::Char('d', None), &v, opts()), Step::Jump(9));
        // 글을 늘려도 이름표가 그 자리에 남는다 ("Abd": b 뒤 d도 빠진다)
        let t = "abc abc\nabc Abd";
        let v = view(t, 0);
        let mut fl = Flash::jump(WinName::INPUT, 0);
        fl.jump_key(JumpKey::Char('b', None), &v, opts());
        assert_eq!(fl.paint(&v).labels, vec![(2, 'a'), (6, 's'), (10, 'f'), (14, 'g')]);
        fl.jump_key(JumpKey::Char('c', None), &v, opts());
        let p = fl.paint(&v);
        assert_eq!(shape(t, &p), "bccbbmm/bmmbbbb");
        assert_eq!(p.labels, vec![(3, 'a'), (7, 's'), (11, 'f')]);
        // 맞는 곳이 없는 글자는 그만두기, smartcase
        assert_eq!(fl.jump_key(JumpKey::Char('z', None), &v, opts()), Step::Exit);
        let mut fl = Flash::jump(WinName::INPUT, 0);
        assert_eq!(fl.jump_key(JumpKey::Char('B', None), &view("abc Abc", 0), opts()), Step::Exit);
        // 커서 자리 이름표는 보이지 않는다 (쳐서 갈 수는 있다)
        let t = "abc xbc";
        let mut fl = Flash::jump(WinName::INPUT, 2);
        let v = view(t, 2);
        fl.jump_key(JumpKey::Char('b', None), &v, opts());
        assert_eq!(fl.paint(&v).labels, vec![(6, 's')]);
        assert_eq!(fl.jump_key(JumpKey::Char('a', None), &v, opts()), Step::Jump(1));
    }
}

// ---- 화면 상태와 잇기 ----

impl crate::state::UiState {
    /// 찾는 창의 글과 커서 (입력창, 지금 대화 창·canvas window)
    fn flash_text(&self, win: WinName) -> Option<(&str, usize)> {
        if win == WinName::INPUT {
            Some((self.input.text(), self.input.cursor()))
        } else if win == self.body_win && !self.body.is_empty() {
            Some((self.body.text(), self.body.cursor()))
        } else {
            None
        }
    }

    /// (커서, 글 판, 입력 모드인가): 찾기 밖의 키가 이것을 바꾸면 칠한 것을 끈다. 입력창 글은 해시로 본다 (판 번호는 글을 통째로 바꿀 때만 는다)
    fn flash_seen(&self, win: WinName) -> Option<(usize, u64, bool)> {
        use std::hash::{Hash, Hasher};
        let (text, cursor) = self.flash_text(win)?;
        let gen = if win == WinName::INPUT {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            text.hash(&mut h);
            h.finish()
        } else {
            self.body.built()
        };
        Some((cursor, gen, !self.vi_normal))
    }

    /// 찾는 창의 보이는 곳 (마지막으로 그린 대로. 그리기 전이면 글 전체)
    pub fn flash_view(&self, win: WinName) -> Option<View<'_>> {
        let (text, cursor) = self.flash_text(win)?;
        let v = self.wins.view(win);
        let columns = if v.width > 0 { v.width } else { 80 };
        let (from, to) = if v.height == 0 {
            (0, text.len())
        } else if win == WinName::INPUT {
            let rows = edit::all_screen_rows(text, self.input.wrap_width());
            let from = rows.get(v.top).copied().unwrap_or(0);
            let to = rows.get(v.top + v.height).copied().unwrap_or(text.len());
            (from, to)
        } else {
            self.body.visible_range(v.top, v.height).unwrap_or((0, text.len()))
        };
        Some(View { text, cursor, from, to, columns })
    }

    /// 지금 그릴 flash 모양 (그 창이면)
    pub fn flash_paint(&self, win: WinName) -> Option<Painted> {
        let fl = self.flash.as_ref().filter(|f| f.win == win)?;
        Some(fl.paint(&self.flash_view(win)?))
    }

    pub fn flash_hide(&mut self) {
        self.flash = None;
    }

    fn flash_touch(&mut self) {
        self.flash_touched = true;
    }

    /// `f F t T`가 글자를 기다리기 시작했다: 흐리게 칠한다 (다른 찾기의 칠은 끈다)
    pub fn flash_char_begin(&mut self, forward: bool, till: bool) {
        let win = self.focus;
        self.flash = self.flash_text(win).map(|(_, cursor)| Flash::char_wait(win, forward, till, cursor));
        self.flash_touch();
    }

    /// 기다리던 글자가 왔다: 그 글자를 칠한다
    pub fn flash_char_found(&mut self, f: Find) {
        let win = self.focus;
        match self.flash.as_mut().filter(|fl| fl.win == win && !fl.is_jump()) {
            Some(fl) => fl.mode = Mode::Char { forward: f.forward, till: f.till, find: Some(f) },
            None => {
                self.flash = self.flash_text(win).map(|(_, cursor)| Flash { wrap: f.wrap, ..Flash::new(win, Mode::Char { forward: f.forward, till: f.till, find: Some(f) }, cursor) });
            }
        }
        self.flash_touch();
    }

    /// 숫자를 준 찾기 키(`3;` `2,`, 칠이 남은 `3f`): 못 가면 다음 맞는 곳을 그 숫자째로 칠한다 ([`Flash::count`]), 가면 하나째
    pub fn flash_count(&mut self, f: Find, count: Option<usize>) {
        let win = self.focus;
        let n = count.unwrap_or(1).max(1);
        let Some((t, cursor)) = self.flash_text(win) else { return };
        let moved = edit::find_char(t, cursor, f, n).is_some_and(|q| q != cursor);
        if let Some(fl) = self.flash.as_mut().filter(|fl| fl.win == win) {
            fl.count = if moved { 1 } else { n };
        }
    }

    /// 칠한 것이 남은 글자 찾기에서 같은 글자 키(`f`·`F` 또는 `t`·`T`)를 다시 눌렀다: 글자를 묻지 않는 다음(소문자)·앞(대문자) 찾기
    pub fn flash_char_again(&mut self, forward_key: bool, till: bool) -> Option<Find> {
        let win = self.focus;
        let fl = self.flash.as_ref().filter(|fl| fl.win == win)?;
        let f = fl.char_find().filter(|f| f.till == till)?;
        let wrap = fl.wrap;
        self.flash_touch();
        Some(Find { forward: if forward_key { f.forward } else { !f.forward }, skip: true, wrap, ..f })
    }

    /// 칠이 남은 글자 찾기가 돌아 찾나 (`;` `,`가 따른다)
    pub fn flash_wrap(&self) -> bool {
        self.flash.as_ref().is_some_and(|fl| fl.win == self.focus && fl.wrap && fl.char_find().is_some())
    }

    /// 글자 찾기가 반대쪽(`,`, 칠이 남은 동안의 반대 키)으로 `at`에 갔다 (연산자 뒤면 바꾸기 전 글에서): flash char `M.prev`처럼 `at` 앞의 맞는 곳이
    /// 만든 때의 커서와 처음 찾은 쪽에 있으면 그 뒤로 돌아 찾는다
    pub fn flash_reversed(&mut self, at: usize) {
        let win = self.focus;
        let Some((t, _)) = self.flash_text(win) else { return };
        let Some(fl) = self.flash.as_ref().filter(|fl| fl.win == win) else { return };
        let Some(f) = fl.char_find() else { return };
        let turn = edit::find_back(t, at.min(t.len()), f).is_some_and(|b| (b < fl.start) == f.motion_forward);
        if let Some(fl) = self.flash.as_mut() {
            fl.wrap |= turn;
        }
    }

    /// 반대쪽 찾기 `f`(숫자 count)를 하기 전에: 갈 자리로 [`Self::flash_reversed`] (연산자가 글을 바꾸기 전에 본다)
    pub fn flash_reversed_by(&mut self, f: Find, count: Option<usize>) {
        if f.forward == f.motion_forward {
            return;
        }
        let Some((t, cursor)) = self.flash_text(self.focus) else { return };
        let at = edit::find_char(t, cursor, f, count.unwrap_or(1).max(1)).unwrap_or(cursor);
        self.flash_reversed(at);
    }

    /// `;` `,`: 칠한 것이 없으면 마지막 글자 찾기를 지금 커서에서 다시 칠한다
    pub fn flash_char_repeat(&mut self) {
        let win = self.focus;
        if self.flash.as_ref().is_some_and(|fl| fl.win == win && fl.char_find().is_some()) {
            self.flash_touch();
            return;
        }
        if let Some(f) = self.vim.last_find {
            self.flash = self.flash_text(win).map(|(_, cursor)| Flash::new(win, Mode::Char { forward: f.forward, till: f.till, find: Some(f) }, cursor));
            self.flash_touch();
        }
    }

    /// 키 하나가 끝났다: 찾기 밖의 키가 커서·글·모드·창을 바꿨거나 normal·visual의 Esc면 글자 찾기 칠을 끈다 (flash char의
    /// CursorMoved·InsertEnter·BufLeave·Esc). 찾기 키면 지금 모습을 적어 둔다
    pub fn flash_settle(&mut self, esc: bool) {
        let touched = std::mem::take(&mut self.flash_touched);
        let Some(win) = self.flash.as_ref().map(|f| f.win) else { return };
        let seen = self.flash_seen(win);
        if touched {
            if let (Some(fl), Some(s)) = (self.flash.as_mut(), seen) {
                fl.seen = s;
            }
            return;
        }
        // `s`는 키를 모두 받는 동안 그대로 (그만두거나 뛰면 키 처리기가 끈다)
        if self.flash.as_ref().is_some_and(|f| f.is_jump()) {
            return;
        }
        if (esc && self.vi_normal) || self.focus != win || seen != self.flash.as_ref().map(|f| f.seen) {
            self.flash = None;
        }
    }

    /// `s`를 시작한다 (흐리게 칠하고 글자를 기다린다)
    pub fn flash_jump_begin(&mut self) -> bool {
        let win = self.focus;
        let Some((_, cursor)) = self.flash_text(win) else { return false };
        self.flash = Some(Flash::jump(win, cursor));
        self.flash_touch();
        true
    }

    /// `s`가 키를 받고 있나
    pub fn flash_jumping(&self) -> bool {
        self.flash.as_ref().is_some_and(|f| f.is_jump())
    }

    /// `s`에서 친 키. 뛰거나 그만두면 칠을 끈다
    pub fn flash_jump_key(&mut self, k: JumpKey) -> Step {
        let Some(mut fl) = self.flash.take() else { return Step::Exit };
        let opts = self.search_opts;
        let step = match self.flash_view(fl.win) {
            Some(v) => fl.jump_key(k, &v, opts),
            None => Step::Exit,
        };
        if step == Step::More {
            self.flash = Some(fl);
        }
        self.flash_touch();
        step
    }
}

impl crate::state::UiState {
    /// `s`로 고른 자리로 커서를 옮긴다 (visual이면 고른 범위를 늘린다). 뛰기라 뛰기 전 자리를 `''`·Ctrl+o에 남긴다
    pub fn flash_goto(&mut self, p: usize) {
        use crate::edit::Motion;
        if self.focus == WinName::INPUT {
            let before = self.input.cursor();
            self.input.motion(Motion::Pos(p), None, self.vi_normal);
            if self.input.cursor() != before {
                self.input_jumped(before);
            }
        } else if self.focus == self.body_win {
            self.body_jump(|s| s.body.motion(Motion::Pos(p), None));
            self.sync_selected();
        }
    }
}

#[cfg(test)]
mod perf_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// 긴 글(대화 창 4MB)에서도 `s` 한 키와 `f` 칠 그리기는 보이는 곳 둘레만 본다 (전에는 이름표 차례를 가릴 때 비교마다 글 처음부터 줄을 세어
    /// 한 키에 수백 ms, `f` 칠은 그릴 때마다 글 전체를 훑었다)
    #[test]
    fn long_text_stays_near_the_visible_part() {
        let line = "the quick brown fox jumps over the lazy dog, eh?\n";
        let t = line.repeat(4_000_000 / line.len());
        let from = t.len() - 40 * line.len();
        let v = View { text: &t, cursor: t.len() - 20 * line.len(), from, to: t.len(), columns: 100 };
        let opts = search::Opts { ignorecase: true, smartcase: true, ..search::Opts::default() };
        let started = Instant::now();
        let mut fl = Flash::jump(WinName::INPUT, v.cursor);
        assert_eq!(fl.jump_key(JumpKey::Char('e', None), &v, opts), Step::More);
        let p = fl.paint(&v);
        assert!(p.labels.len() > 40, "보이는 맞는 곳에 이름표 ({})", p.labels.len());
        let jump = started.elapsed();
        let started = Instant::now();
        let mut fl = Flash::char_wait(WinName::INPUT, true, false, v.cursor);
        fl.mode = Mode::Char { forward: true, till: false, find: Some(Find { ch: 'q', forward: true, till: false, skip: false, fold: true, motion_forward: true, wrap: false }) };
        for _ in 0..10 {
            assert!(fl.paint(&v).marks.len() > 10);
        }
        let paint = started.elapsed();
        assert!(jump < Duration::from_millis(800) && paint < Duration::from_millis(800), "s 한 키 {jump:?}, f 칠 그리기 10번 {paint:?}");
    }

    /// 돌아 찾는 칠(반대쪽으로 간 뒤)도 보이는 곳과 커서 둘레만 훑는다: 다음 맞는 곳이 밖을 돌아 오면 가까운 쪽 처음 것에서 멈춘다
    #[test]
    fn wrapped_paint_stays_near_the_visible_part() {
        let line = "the quick brown fox jumps over the lazy dog, eh?\n";
        let t = line.repeat(4_000_000 / line.len());
        let from = t.len() - 40 * line.len();
        let f = Find { ch: 'q', forward: true, till: false, skip: false, fold: true, motion_forward: true, wrap: true };
        // 커서가 보이는 곳 가운데, 마지막 q (앞으로 다음 맞는 곳은 글 처음으로 돈다)
        for cursor in [t.len() - 20 * line.len(), t.rfind('q').unwrap()] {
            let v = View { text: &t, cursor, from, to: t.len(), columns: 100 };
            for till in [false, true] {
                let mut fl = Flash::char_wait(WinName::INPUT, true, till, cursor);
                fl.mode = Mode::Char { forward: true, till, find: Some(Find { till, ..f }) };
                fl.wrap = true;
                SCANNED.with(|s| s.set(0));
                let p = fl.paint(&v);
                let n = SCANNED.with(|s| s.get());
                assert!(p.marks.iter().filter(|m| m.2 == Paint::Match || m.2 == Paint::Label).count() > 10);
                assert!(n < 64 * 1024, "커서 {cursor} t {till}: {n}바이트를 훑었다");
            }
        }
    }
}
