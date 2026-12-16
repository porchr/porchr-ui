//! 찾기: vim `/` `?` `n` `N` `*` `#`.
//!
//! - 찾는 글은 글자 그대로다 (정규식이 아니다). 줄바꿈은 찾지 않는다
//! - 대소문자: `ignorecase`면 가리지 않고, `smartcase`도 켜면 찾는 글에 대문자가 있을 때만 가린다 (LazyVim 기본).
//!   `*` `#`은 `smartcase`를 보지 않는다 (vim과 같다)
//! - `*` `#`은 커서 낱말을 낱말 통째로 찾는다 (vim `\<낱말\>`). 낱말의 경계는 edit.rs의 글자 갈래가 바뀌는 곳이다
//!   (`porchr를`에서 `porchr`는 낱말 하나)
//! - 찾기 줄(머리줄 자리, vim 명령줄)은 [`Cmdline`]이다. 글 편집은 입력창 엔진(`TextInput`)을 그대로 쓴다

use crate::edit;
use crate::input::TextInput;

/// 찾기 옵션 (`porchr.opt.ignorecase` 등). 기본값은 nvim과 같다
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opts {
    pub ignorecase: bool,
    pub smartcase: bool,
    /// 찾은 곳을 모두 칠해 둔다 (normal Esc = `search.clear`로 끈다)
    pub hlsearch: bool,
    /// 찾는 글을 치는 동안 커서가 찾은 곳으로 따라간다
    pub incsearch: bool,
    /// 끝까지 찾으면 처음으로 돈다
    pub wrapscan: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self { ignorecase: false, smartcase: false, hlsearch: true, incsearch: true, wrapscan: true }
    }
}

/// 찾는 글
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub text: String,
    /// 낱말 통째로 (`*` `#`)
    pub whole_word: bool,
    pub ignore_case: bool,
    /// 대소문자를 가리지 않을 때 비교할 글자들 (미리 접어 둔다)
    folded: Vec<char>,
}

impl Pattern {
    /// `/`로 친 글: ignorecase·smartcase를 따른다
    pub fn typed(text: &str, o: Opts) -> Self {
        let ignore = o.ignorecase && !(o.smartcase && text.chars().any(char::is_uppercase));
        Self::new(text, false, ignore)
    }

    /// `*` `#`의 낱말: smartcase는 보지 않는다
    pub fn word(text: &str, whole_word: bool, o: Opts) -> Self {
        Self::new(text, whole_word, o.ignorecase)
    }

    fn new(text: &str, whole_word: bool, ignore_case: bool) -> Self {
        let folded = if ignore_case { text.chars().map(fold).collect() } else { vec![] };
        Self { text: text.to_string(), whole_word, ignore_case, folded }
    }

    /// 보여 줄 모양: 낱말 통째로면 vim처럼 `\<낱말\>`
    pub fn display(&self) -> String {
        if self.whole_word {
            format!("\\<{}\\>", self.text)
        } else {
            self.text.clone()
        }
    }

    /// `s`에서 시작하는 찾은 곳의 끝
    fn match_at(&self, t: &str, s: usize) -> Option<usize> {
        if !self.ignore_case {
            return t[s..].starts_with(self.text.as_str()).then(|| s + self.text.len());
        }
        let mut it = t[s..].char_indices();
        for pc in &self.folded {
            let (_, c) = it.next()?;
            if fold(c) != *pc {
                return None;
            }
        }
        Some(it.next().map(|(i, _)| s + i).unwrap_or(t.len()))
    }

    /// 낱말 통째로일 때: 앞뒤가 낱말 경계인가
    fn word_ok(&self, t: &str, s: usize, e: usize) -> bool {
        if !self.whole_word || s >= e {
            return true;
        }
        let first = edit::char_at(t, s).map(edit::word_class);
        let last = edit::char_at(t, edit::prev(t, e)).map(edit::word_class);
        let before = (s > 0).then(|| edit::char_at(t, edit::prev(t, s)).map(edit::word_class)).flatten();
        let after = edit::char_at(t, e).map(edit::word_class);
        before != first && after != last
    }
}

/// 대소문자를 가리지 않는 비교용 글자
pub fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(x), None) => x,
        _ => c,
    }
}

/// 글 전체에서 찾은 곳들 `[s, e)` (겹치지 않게, 앞에서부터)
pub fn find_all(t: &str, p: &Pattern) -> Vec<(usize, usize)> {
    find_in(t, 0, t.len(), p)
}

/// `[from, to)` 안에서 시작하는 찾은 곳들 (그리기는 보이는 곳만 찾는다). 끝은 to를 넘을 수 있다
pub fn find_in(t: &str, from: usize, to: usize, p: &Pattern) -> Vec<(usize, usize)> {
    clusters_only(t, find_in_raw(t, from, to, p))
}

/// `[from, to)`에서 시작하는 첫 찾은 곳. 앞에서부터 조금씩(4KB부터 두 배씩) 찾아 찾으면 멈춘다 (긴 글에서 있나 없나만 볼 때)
pub fn find_first(t: &str, from: usize, to: usize, p: &Pattern) -> Option<(usize, usize)> {
    let to = to.min(t.len());
    let (mut a, mut n) = (from, 4096);
    while a < to {
        let b = edit::snap(t, (a + n).min(to));
        let b = if b <= a { to } else { b };
        if let Some(m) = find_in(t, a, b, p).first() {
            return Some(*m);
        }
        a = b;
        n *= 2;
    }
    None
}

/// 찾은 곳을 글자 모음에 맞춘다 (nvim과 같다): 끝 뒤가 결합 부호면 찾은 것이 아니다 (`e`는 `é`의
/// 앞 반쪽을 찾지 않는다), 그 밖에 모음 가운데에서 끝나면 모음 끝까지 (`👍`는 `👍🏽`를 통째로)
fn clusters_only(t: &str, found: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    found
        .into_iter()
        .filter_map(|(s, e)| {
            if edit::snap(t, e) == e {
                return Some((edit::snap(t, s), e));
            }
            if t[e..].chars().next().is_some_and(unicode_normalization::char::is_combining_mark) {
                return None;
            }
            Some((edit::snap(t, s), edit::next(t, edit::snap(t, e))))
        })
        .collect()
}

fn find_in_raw(t: &str, from: usize, to: usize, p: &Pattern) -> Vec<(usize, usize)> {
    let mut out = vec![];
    if p.text.is_empty() || from >= t.len() {
        return out;
    }
    let to = to.min(t.len());
    let mut skip = from;
    if !p.ignore_case {
        // 빠른 길: 글자 그대로
        let mut at = from;
        while let Some(i) = t[at..].find(p.text.as_str()) {
            let s = at + i;
            if s >= to {
                break;
            }
            let e = s + p.text.len();
            if p.word_ok(t, s, e) {
                out.push((s, e));
                at = e;
            } else {
                at = edit::next(t, s);
            }
        }
        return out;
    }
    for (i, _) in t[from..to].char_indices() {
        let s = from + i;
        if s < skip {
            continue;
        }
        if let Some(e) = p.match_at(t, s) {
            if e > s && p.word_ok(t, s, e) {
                out.push((s, e));
                skip = e;
            }
        }
    }
    out
}

/// 커서 낱말 (`*` `#`): 커서 아래나 그 줄에서 커서 뒤의 첫 낱말(영문·숫자·`_`·한글·한자). 없으면 공백 아닌 글자 덩어리.
/// (처음, 끝, 낱말인가)
pub fn word_under(t: &str, p: usize) -> Option<(usize, usize, bool)> {
    let le = edit::line_end(t, p);
    let ls = edit::line_start(t, p);
    let find = |keyword: bool| -> Option<(usize, usize)> {
        let ok = |c: char| if keyword { edit::word_class(c) >= 2 } else { !c.is_whitespace() };
        // 커서가 낱말 가운데면 그 낱말 처음부터
        let mut s = p;
        let c = edit::char_at(t, p).filter(|_| p < le)?;
        if ok(c) {
            let class = edit::word_class(c);
            while s > ls {
                let q = edit::prev(t, s);
                match edit::char_at(t, q) {
                    Some(b) if ok(b) && (!keyword || edit::word_class(b) == class) => s = q,
                    _ => break,
                }
            }
        } else {
            let (i, _) = t[p..le].char_indices().find(|(_, c)| ok(*c))?;
            s = p + i;
        }
        let class = edit::char_at(t, s).map(edit::word_class)?;
        let mut e = s;
        while e < le {
            match edit::char_at(t, e) {
                Some(c) if ok(c) && (!keyword || edit::word_class(c) == class) => e = edit::next(t, e),
                _ => break,
            }
        }
        Some((s, e))
    };
    find(true).map(|(s, e)| (s, e, true)).or_else(|| find(false).map(|(s, e)| (s, e, false)))
}

/// 다음 찾은 곳: 앞으로면 `from` 뒤의 처음, 뒤로면 `from` 앞의 마지막. `wrap`이면 끝에서 반대쪽 끝으로 돈다.
/// (찾은 곳의 번호, 돌았나)
pub fn pick<K: Ord + Copy>(starts: &[K], from: K, forward: bool, wrap: bool) -> Option<(usize, bool)> {
    if starts.is_empty() {
        return None;
    }
    if forward {
        let i = starts.partition_point(|s| *s <= from);
        if i < starts.len() {
            Some((i, false))
        } else {
            wrap.then_some((0, true))
        }
    } else {
        let i = starts.partition_point(|s| *s < from);
        if i > 0 {
            Some((i - 1, false))
        } else {
            wrap.then_some((starts.len() - 1, true))
        }
    }
}

/// 마지막으로 찾은 것 (`n` `N`이 쓴다. vim처럼 창·세션에 상관없이 하나)
#[derive(Debug, Clone, PartialEq)]
pub struct LastSearch {
    pub pattern: Pattern,
    /// `?`·`#`으로 찾았다 (`n`이 뒤로 간다)
    pub backward: bool,
}

/// 찾은 결과 (머리줄 오른쪽 `[3/12]`, 돌았으면 nvim처럼 `W [1/12]`)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    pub index: usize,
    pub total: usize,
    pub wrapped: bool,
}

/// 찾기 줄을 열 때의 자리 (그만두면 돌아간다)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Origin {
    /// 대화 창: 커서 (블록, 블록 안 위치)와 맨 위 줄
    Transcript { anchor: (usize, usize), scroll: usize },
    /// 입력창: 커서와 맨 위 화면 줄
    Input { cursor: usize, top: usize },
}

/// 찾기 줄 (머리줄 자리, vim 명령줄). 열려 있으면 모든 키를 먼저 받는다
#[derive(Debug, Clone)]
pub struct Cmdline {
    /// `?` (뒤로)
    pub backward: bool,
    pub input: TextInput,
    pub origin: Origin,
    /// 숫자 접두 (`3/글` = 세 번째 찾은 곳)
    pub count: Option<usize>,
    /// 지난 찾기를 보는 중이면 그 번호, 그리고 보기 전에 치던 글
    pub hist: Option<(usize, String)>,
    /// 치는 동안 찾은 곳 때문에 펴 둔 블록 (그만두거나 다른 곳으로 가면 다시 접는다)
    /// 치는 동안 편 블록과 펴기 전 접힘 단계 (그만두면 되돌린다)
    pub opened: Option<(usize, crate::model::Fold)>,
    /// 치는 동안의 결과 (찾기 줄 오른쪽)
    pub found: Option<Found>,
    /// 연산자 뒤에 연 찾기 줄 (`d/글<CR>`): Enter면 찾은 곳까지 그 연산자
    pub op: Option<(crate::edit::Operator, Option<usize>)>,
}

impl Cmdline {
    pub fn new(backward: bool, origin: Origin, count: Option<usize>) -> Self {
        Self { backward, input: TextInput::default(), origin, count, hist: None, opened: None, found: None, op: None }
    }

    pub fn prompt(&self) -> char {
        if self.backward {
            '?'
        } else {
            '/'
        }
    }
}

/// 지난 찾기를 몇 개까지 기억하나 (vim `history` 기본 50보다 넉넉히)
pub const HISTORY_MAX: usize = 100;

/// 지난 찾기에 넣는다 (같은 글은 맨 뒤로 옮긴다)
pub fn remember(hist: &mut Vec<String>, text: &str) {
    if text.is_empty() {
        return;
    }
    hist.retain(|h| h != text);
    hist.push(text.to_string());
    if hist.len() > HISTORY_MAX {
        hist.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(ic: bool, sc: bool) -> Opts {
        Opts { ignorecase: ic, smartcase: sc, ..Opts::default() }
    }

    #[test]
    fn literal_and_smartcase() {
        let t = "Foo foo FOO 한글foo";
        let s = |p: &Pattern| find_all(t, p).into_iter().map(|(a, b)| &t[a..b]).collect::<Vec<_>>();
        assert_eq!(s(&Pattern::typed("foo", o(false, false))), vec!["foo", "foo"], "기본은 대소문자를 가린다");
        assert_eq!(s(&Pattern::typed("foo", o(true, true))), vec!["Foo", "foo", "FOO", "foo"], "소문자만이면 가리지 않는다");
        assert_eq!(s(&Pattern::typed("Foo", o(true, true))), vec!["Foo"], "대문자가 있으면 가린다");
        assert_eq!(s(&Pattern::typed("Foo", o(true, false))), vec!["Foo", "foo", "FOO", "foo"], "smartcase가 없으면 늘 가리지 않는다");
        assert_eq!(s(&Pattern::typed("한글", o(true, true))), vec!["한글"]);
        assert_eq!(s(&Pattern::typed(".", o(false, false))), Vec::<&str>::new(), "정규식이 아니다");
        assert!(find_all(t, &Pattern::typed("", o(true, true))).is_empty());
    }

    #[test]
    fn whole_word_uses_char_classes() {
        let t = "porchr를 porchrs porchr_x porchr.";
        let p = Pattern::word("porchr", true, o(false, false));
        let starts: Vec<usize> = find_all(t, &p).into_iter().map(|(a, _)| a).collect();
        assert_eq!(starts, vec![0, t.rfind("porchr.").unwrap()], "한글·기호 앞은 경계, 영문·_ 앞은 아니다");
        assert_eq!(p.display(), "\\<porchr\\>");
    }

    #[test]
    fn word_under_cursor() {
        let t = "  ls -la 한글을\nnext";
        assert_eq!(word_under(t, 0).map(|(s, e, k)| (&t[s..e], k)), Some(("ls", true)), "커서 뒤 그 줄의 첫 낱말");
        assert_eq!(word_under(t, 3).map(|(s, e, _)| &t[s..e]), Some("ls"), "낱말 가운데면 그 낱말");
        assert_eq!(word_under(t, 5).map(|(s, e, _)| &t[s..e]), Some("la"), "기호 위면 뒤의 낱말");
        let h = t.find("한").unwrap();
        assert_eq!(word_under(t, h + 3).map(|(s, e, _)| &t[s..e]), Some("한글을"));
        let only = "-- --";
        assert_eq!(word_under(only, 0).map(|(s, e, k)| (&only[s..e], k)), Some(("--", false)), "낱말이 없으면 공백 아닌 덩어리");
        assert_eq!(word_under("   ", 0), None);
    }

    #[test]
    fn pick_wraps_and_counts() {
        let s = [2, 5, 9];
        assert_eq!(pick(&s, 2, true, true), Some((1, false)), "커서가 찾은 곳 위면 다음 것");
        assert_eq!(pick(&s, 9, true, true), Some((0, true)), "끝에서 처음으로 돈다");
        assert_eq!(pick(&s, 9, true, false), None);
        assert_eq!(pick(&s, 5, false, true), Some((0, false)));
        assert_eq!(pick(&s, 2, false, true), Some((2, true)));
        let k = [(0, 3), (2, 0)];
        assert_eq!(pick(&k, (0, 9), true, true), Some((1, false)), "(블록, 위치) 순서");
    }

    #[test]
    fn history_dedups() {
        let mut h = vec![];
        remember(&mut h, "a");
        remember(&mut h, "b");
        remember(&mut h, "a");
        remember(&mut h, "");
        assert_eq!(h, vec!["b", "a"]);
    }
}
