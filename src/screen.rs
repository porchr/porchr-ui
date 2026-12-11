//! 화면 스크롤: `Ctrl+e` `Ctrl+y` `Ctrl+f` `Ctrl+b` `Ctrl+d` `Ctrl+u`,
//! `zt` `zz` `zb` `z+` `z^`, `H` `M` `L` (`H` `M` `L` `Ctrl+f` 등은 nvim 기본값 `nostartofline`처럼 열을 지킨다). 입력창(input.rs의 화면 줄)과 본문(body.rs의 화면 줄)이 같이 쓴다.
//! 줄은 모두 화면 줄이고 0부터 센다. 동작은 nvim과 맞댄다 (`tests/vim/screen.txt`).
//!
//! - 커서는 보이는 곳 안, scrolloff 안쪽에 있어야 한다. 다만 맨 위가 글 처음이면 위쪽, 글 끝이 보이면 아래쪽은 끝까지 간다
//! - nvim은 글 끝 아래에 빈 줄(`~`)을 보이며 더 내릴 수 있다. porchr는 지금처럼 끝에서 빈 줄 없이 채운다 (맨 위 줄 ≤ 줄 수 − 높이).
//!   커서는 nvim이 빈 줄까지 내렸을 때 가는 자리로 간다 (그래서 커서는 nvim과 같고 맨 위 줄만 다를 수 있다)

/// 보이는 곳
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    /// 맨 위 화면 줄
    pub top: usize,
    /// 보이는 줄 수
    pub height: usize,
    /// 모든 화면 줄 수
    pub total: usize,
    pub scrolloff: usize,
}

/// 보이는 곳을 옮기는 명령
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    /// `Ctrl+e` `Ctrl+y`: count줄
    Lines { down: bool },
    /// `Ctrl+f` `Ctrl+b` (`PageDown` `PageUp` `Shift+↓↑`): count쪽 (한 쪽 = 높이 − 2줄)
    Pages { down: bool },
    /// `Ctrl+d` `Ctrl+u`: 보이는 곳과 커서를 같이 `amount`줄
    Half { down: bool, amount: usize },
    /// `zt` `zz` `zb` (`z<CR>` `z.` `z-`): 커서 줄(count면 그 줄)을 위·가운데·아래로
    Top,
    Middle,
    Bottom,
    /// `z+`: 보이는 곳 바로 아래 줄을 맨 위로 (count면 `zt`처럼), `z^`: 바로 위 줄을 맨 아래로
    BelowWindow,
    AboveWindow,
}

/// `H` `M` `L`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Top,
    Middle,
    Bottom,
}

impl Viewport {
    fn h(&self) -> usize {
        self.height.max(1)
    }

    fn last(&self) -> usize {
        self.total.saturating_sub(1)
    }

    /// 빈 줄 없이 둘 수 있는 맨 위 줄의 끝
    pub fn max_top(&self) -> usize {
        self.total.saturating_sub(self.h())
    }

    /// 맨 위가 top일 때 커서가 있을 수 있는 줄 `[lo, hi]` (scrolloff. top은 빈 줄을 보일 만큼 내려가 있어도 된다)
    pub fn bounds(&self, top: usize) -> (usize, usize) {
        let so = self.scrolloff;
        let lo = if top == 0 { 0 } else { (top + so).min(self.last()) };
        let bottom = top + self.h() - 1;
        let hi = if bottom >= self.last() { self.last() } else { bottom.saturating_sub(so).max(lo) };
        (lo.min(hi), hi)
    }

    /// 보이는 곳 맨 아래 줄 (글이 짧으면 끝 줄)
    fn bottom(&self) -> usize {
        (self.top + self.h() - 1).min(self.last())
    }
}

/// 스크롤 한 번: (새 맨 위 줄, 새 커서 줄). `row`는 지금 커서 줄, `count`는 숫자 접두
pub fn scroll(v: Viewport, row: usize, s: Scroll, count: Option<usize>) -> (usize, usize) {
    let n = count.unwrap_or(1).max(1);
    let (h, last, so) = (v.h(), v.last(), v.scrolloff);
    // nvim이 정하는 맨 위 줄 (빈 줄까지 내려갈 수 있다: 끝 줄이 맨 위)
    let (top, row) = match s {
        Scroll::Lines { down: true } => ((v.top + n).min(last), row),
        Scroll::Lines { down: false } => (v.top.saturating_sub(n), row),
        Scroll::Pages { down: true } => ((v.top + n * h.saturating_sub(2).max(1)).min(last), row),
        Scroll::Pages { down: false } => (v.top.saturating_sub(n * h.saturating_sub(2).max(1)), row),
        Scroll::Half { down, amount } => {
            let amount = amount.max(1);
            if down {
                // 더 내릴 수 없으면 커서만 내려간다 (nvim과 같다)
                let top = (v.top + amount).min(v.max_top().max(v.top));
                (top, (row + amount).min(last))
            } else {
                (v.top.saturating_sub(amount), row.saturating_sub(amount))
            }
        }
        Scroll::Top => {
            let r = count.map(|c| c.saturating_sub(1).min(last)).unwrap_or(row);
            (r.saturating_sub(so), r)
        }
        Scroll::Middle => {
            let r = count.map(|c| c.saturating_sub(1).min(last)).unwrap_or(row);
            (r.saturating_sub((h - 1) / 2), r)
        }
        Scroll::Bottom => {
            let r = count.map(|c| c.saturating_sub(1).min(last)).unwrap_or(row);
            ((r + so + 1).saturating_sub(h), r)
        }
        Scroll::BelowWindow => {
            let r = count.map(|c| c.saturating_sub(1)).unwrap_or(v.top + h).min(last);
            (r.saturating_sub(so), r)
        }
        Scroll::AboveWindow => {
            let r = count.map(|c| c.saturating_sub(1).min(last)).unwrap_or(v.top.saturating_sub(1));
            ((r + so + 1).saturating_sub(h), r)
        }
    };
    let (lo, hi) = v.bounds(top);
    let row = row.clamp(lo, hi);
    (top.min(v.max_top()), row)
}

/// `H` `M` `L`이 가는 줄. 연산자 뒤(`dH`)는 scrolloff를 보지 않는다 (nvim과 같다)
pub fn place(v: Viewport, p: Place, count: Option<usize>, op: bool) -> usize {
    let k = count.unwrap_or(1).max(1) - 1;
    let bottom = v.bottom();
    let r = match p {
        Place::Top => (v.top + k).min(bottom),
        Place::Bottom => bottom.saturating_sub(k).max(v.top),
        Place::Middle => v.top + (bottom - v.top + 2) / 2 - 1,
    };
    if op {
        return r;
    }
    let (lo, hi) = v.bounds(v.top);
    r.clamp(lo, hi)
}

// ---- 입력창·본문에 쓰기 ----

use crate::edit::{self, Cmd, Motion};
use crate::keymap::WinName;
use crate::state::UiState;

impl UiState {
    /// 입력창의 보이는 곳 (높이·맨 위 줄은 그릴 때 view가 적은 것, 줄 수는 지금 글)
    fn input_viewport(&self, total: usize) -> Viewport {
        let v = self.input_view();
        let rows = v.height.max(1);
        Viewport { top: v.top, height: rows, total: total.max(1), scrolloff: crate::view::input_scrolloff(rows) }
    }

    fn body_viewport(&self) -> Viewport {
        let v = self.body_view();
        let h = v.height.max(1);
        Viewport { top: v.top, height: h, total: self.body.rows.len(), scrolloff: crate::view::input_scrolloff(h) }
    }

    /// 스크롤 명령 → (스크롤, 커서를 첫 글자로). `Ctrl+d` `Ctrl+u`의 숫자는 그 뒤에도 남는다 (vim `scroll` 옵션)
    fn scroll_of(&mut self, c: Cmd, count: Option<usize>, height: usize) -> Option<(Scroll, bool)> {
        Some(match c {
            Cmd::ScrollLineDown => (Scroll::Lines { down: true }, false),
            Cmd::ScrollLineUp => (Scroll::Lines { down: false }, false),
            Cmd::ScrollPageDown => (Scroll::Pages { down: true }, false),
            Cmd::ScrollPageUp => (Scroll::Pages { down: false }, false),
            Cmd::ScrollTop => (Scroll::Top, false),
            Cmd::ScrollTopFirst => (Scroll::Top, true),
            Cmd::ScrollMiddle => (Scroll::Middle, false),
            Cmd::ScrollMiddleFirst => (Scroll::Middle, true),
            Cmd::ScrollBottom => (Scroll::Bottom, false),
            Cmd::ScrollBottomFirst => (Scroll::Bottom, true),
            Cmd::ScrollBelowWindow => (Scroll::BelowWindow, true),
            Cmd::ScrollAboveWindow => (Scroll::AboveWindow, true),
            Cmd::HalfPageDown | Cmd::HalfPageUp => {
                if let Some(n) = count {
                    self.scroll_amount = Some(n);
                }
                let amount = self.scroll_amount.unwrap_or(height.max(1) / 2).max(1);
                (Scroll::Half { down: c == Cmd::HalfPageDown, amount }, false)
            }
            _ => return None,
        })
    }

    /// 입력창 스크롤 (스크롤 명령이 아니면 false)
    pub(crate) fn scroll_input(&mut self, c: Cmd, count: Option<usize>) -> bool {
        let Some((s, first)) = self.scroll_of(c, count, self.input_view().height) else { return false };
        let count = if matches!(s, Scroll::Half { .. }) { None } else { count };
        let (rows, r) = self.input.screen_rows();
        let (top, row) = scroll(self.input_viewport(rows.len()), r, s, count);
        self.wins.view_mut(WinName::INPUT).top = top;
        self.input.goto_screen_row(row, first, self.vi_normal);
        true
    }

    /// 본문 스크롤 (스크롤 명령이 아니면 false)
    pub(crate) fn scroll_body(&mut self, c: Cmd, count: Option<usize>) -> bool {
        let Some((s, first)) = self.scroll_of(c, count, self.body_view().height) else { return false };
        let count = if matches!(s, Scroll::Half { .. }) { None } else { count };
        let v = self.body_viewport();
        let mut top = v.top;
        self.body.scroll(s, count, v.height, v.scrolloff, &mut top, first);
        // 본문 버퍼를 가진 window (대화 창이나 포커스가 있는 canvas window)
        self.wins.view_mut(self.body_win).top = top;
        true
    }

    /// `H` `M` `L`을 지금 창의 보이는 곳으로 `GotoLine`에 (연산자 뒤면 scrolloff를 보지 않는다). 다른 이동은 그대로
    pub(crate) fn resolve_window(&self, m: Motion, count: Option<usize>, op: bool) -> Motion {
        let m = self.resolve_search(m, count);
        let p = match m {
            Motion::WindowTop => Place::Top,
            Motion::WindowMiddle => Place::Middle,
            Motion::WindowBottom => Place::Bottom,
            m => return m,
        };
        let (text, start) = if self.focus == self.body_win {
            let v = self.body_viewport();
            let r = place(v, p, count, op);
            (self.body.text(), self.body.rows.get(r).map(|r| r.start).unwrap_or(0))
        } else {
            let (rows, _) = self.input.screen_rows();
            let r = place(self.input_viewport(rows.len()), p, count, op);
            (self.input.text(), rows[r.min(rows.len() - 1)])
        };
        Motion::GotoLine(edit::line_of(text, start))
    }
}

impl UiState {
    /// 지금 창의 글과 커서 (입력창, 대화 창의 글자 커서)
    fn text_here(&self) -> Option<(&str, usize)> {
        match self.focus {
            WinName::INPUT => Some((self.input.text(), self.input.cursor())),
            f if f == self.body_win && self.body_cursor() && !self.body.is_empty() => Some((self.body.text(), self.body.cursor())),
            _ => None,
        }
    }

    /// `ga` `g8` `g Ctrl+g`: 커서 글자의 번호·바이트, 커서 자리를 알림으로 (nvim은 아래 줄에 쓴다)
    pub(crate) fn cursor_info(&mut self, a: crate::keymap::Action) {
        use crate::keymap::Action;
        let Some((t, p)) = self.text_here() else { return };
        let g = &t[p..edit::next(t, p)];
        let msg = match a {
            Action::CharInfo if g.is_empty() || g == "\n" => t!("screen.nul").to_string(),
            Action::CharInfo => g.chars().map(|c| t!("screen.char_info", char = c, dec = c as u32, hex = format!("{:02x}", c as u32), oct = format!("{:o}", c as u32)).to_string()).collect::<Vec<_>>().join(" "),
            Action::ByteInfo if g.is_empty() || g == "\n" => t!("screen.nul").to_string(),
            Action::ByteInfo => g.chars().map(|c| c.to_string().bytes().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" + "),
            _ => {
                let (line, lines) = (edit::line_of(t, p) + 1, edit::line_count(t));
                let ls = edit::line_start(t, p);
                let cols = (crate::wrap::str_width(&t[ls..p]) + 1, crate::wrap::str_width(&t[ls..edit::line_end(t, p)]));
                let words = t.split_whitespace().count();
                let word = t[..p].split_whitespace().count() + usize::from(t[p..].starts_with(|c: char| !c.is_whitespace()) && !t[..p].ends_with(|c: char| !c.is_whitespace()));
                t!("screen.position_info", col = cols.0, cols = cols.1, line = line, lines = lines, word = word.max(1).min(words.max(1)), words = words, byte = p + 1, bytes = t.len()).to_string()
            }
        };
        self.notify(msg);
    }

    /// `gx`: 커서 아래의 주소(`http` `https` `file` …)나 있는 경로를 연다 (nvim `vim.ui.open`). 커서가 링크 위면 그 링크의 주소를 연다
    /// (porchr#38, nvim이 Markdown `[글](주소)` 전체를 그 주소로 보는 것과 같다): 대화 창은 그린 링크 칸(링크 글·보이는 ` (주소)`·표 안
    /// 링크 글·두 줄로 나뉜 링크·맨 주소, OSC 8과 같다), 입력창은 커서 둘레의 Markdown 인라인 링크 `[글](주소)`(글·괄호·주소 어디서나)
    /// 커서 아래 링크의 주소, 아니면 커서 둘레 빈칸 사이 낱말 (둘레 괄호·따옴표·끝 문장 부호를 뗀다): `gx`·`gf`
    fn word_or_link_here(&self) -> Option<String> {
        let (t, p) = self.text_here()?;
        let link = match self.focus {
            f if f == self.body_win => self.body.link_at(p).map(str::to_string),
            _ => markdown_link_at(t, p).map(str::to_string),
        };
        Some(match link {
            Some(url) => url,
            None => {
                let (ls, le) = (edit::line_start(t, p), edit::line_end(t, p));
                let line = &t[ls..le];
                let off = p - ls;
                let s = line[..off].rfind(char::is_whitespace).map(|i| i + 1).unwrap_or(0);
                let e = line[off..].find(char::is_whitespace).map(|i| off + i).unwrap_or(line.len());
                trim_word(&line[s..e])
            }
        })
    }

    /// 커서가 든 낱말 뒤, 같은 줄의 낱말들 (`gf`는 nvim처럼 커서 아래나 뒤의 파일 이름: canvas의 Markdown 링크 `글 (경로)`의 글 위에서도)
    fn words_after_cursor(&self) -> Vec<String> {
        let Some((t, p)) = self.text_here() else { return vec![] };
        let le = edit::line_end(t, p);
        let rest = &t[p..le];
        let rest = rest.find(char::is_whitespace).map(|i| &rest[i..]).unwrap_or("");
        rest.split_whitespace().map(trim_word).filter(|w| !w.is_empty()).collect()
    }

    /// 경로 글 → 파일 경로: `~/`는 집, 상대 경로는 세션 폴더에서 (canvas window면 그 파일의 폴더에서: Markdown 안 상대 링크)
    fn resolve_here(&self, word: &str) -> std::path::PathBuf {
        let path = match (word.strip_prefix("~/"), std::env::var("HOME")) {
            (Some(rest), Ok(home)) => format!("{home}/{rest}"),
            _ => word.to_string(),
        };
        let base = self.canvas_dir().unwrap_or_else(|| std::path::PathBuf::from(&self.cwd));
        if std::path::Path::new(&path).is_relative() {
            base.join(&path)
        } else {
            std::path::PathBuf::from(&path)
        }
    }

    /// `gf`의 파일 (porchr#46): 커서 아래 경로 (링크면 그 주소: `file://`도, 웹 주소는 아니다. 끝의 `:줄`·`:줄:칸`과 `#조각`은 뗀다),
    /// 아니면 커서가 있는(글자 커서가 없으면 고른) 도구 블록이 쓴 파일 (Write·Edit의 `file_path`, 바꾼 내용의 경로)
    pub(crate) fn path_under_cursor(&self) -> Option<std::path::PathBuf> {
        // 경로 글 → (경로, 있나). 웹 주소는 아니다
        let path_of = |word: &str| -> Option<(std::path::PathBuf, bool)> {
            let word = word.strip_prefix("file://").unwrap_or(word);
            if word.is_empty() || word.contains("://") || word.starts_with("www.") || word.starts_with("mailto:") {
                return None;
            }
            // `경로#조각`, `경로:12`·`경로:12:3` (컴파일러·grep 모양)
            let mut w = word.split('#').next().unwrap_or(word);
            for _ in 0..2 {
                if let Some((head, tail)) = w.rsplit_once(':') {
                    if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) {
                        w = head;
                    }
                }
            }
            let path = self.resolve_here(w);
            let exists = path.is_file();
            // 파일 이름처럼 보이는 것만 (없는 파일이면 부른 쪽이 그 경로를 알린다)
            (exists || w.contains('/') || w.rsplit_once('.').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())).then_some((path, exists))
        };
        let here = self.word_or_link_here().and_then(|w| path_of(&w));
        if let Some((p, true)) = here {
            return Some(p);
        }
        // 도구 블록(Write·Edit)이 쓴 파일, 그다음 커서 뒤 같은 줄의 있는 파일
        if let Some(p) = self.tool_file_here() {
            return Some(self.resolve_here(&p));
        }
        if let Some((p, _)) = self.words_after_cursor().iter().filter_map(|w| path_of(w)).find(|(_, e)| *e) {
            return Some(p);
        }
        here.map(|(p, _)| p)
    }

    /// 커서가 있는 도구 블록이 쓴 파일 (대화 창에서만)
    fn tool_file_here(&self) -> Option<String> {
        if self.focus != WinName::TRANSCRIPT {
            return None;
        }
        let i = if self.body_cursor() && !self.body.is_empty() { self.body.item_of(self.body.cursor()) } else { self.selected };
        let crate::model::Item::Tool(t) = self.transcript.items.get(i)? else { return None };
        let input = t.raw_input.as_ref();
        let from_input = ["file_path", "path", "notebook_path"].iter().find_map(|k| input.and_then(|v| v.get(*k)).and_then(|v| v.as_str()).map(String::from));
        from_input.or_else(|| t.diffs.first().map(|d| d.path.clone()))
    }

    pub(crate) fn open_under_cursor(&mut self) -> Option<crate::state::Effect> {
        let word = self.word_or_link_here()?;
        let target = if word.contains("://") || word.starts_with("www.") || word.starts_with("mailto:") {
            Some(word.clone())
        } else {
            let path = self.resolve_here(&word);
            path.exists().then(|| path.to_string_lossy().into_owned())
        };
        match target {
            Some(t) if !word.is_empty() => Some(crate::state::Effect::Open(t)),
            _ => {
                self.notify(t!("screen.nothing_to_open"));
                None
            }
        }
    }
}

/// 낱말 둘레의 괄호·따옴표와 끝 문장 부호를 뗀다 (앞의 `.`은 남긴다: `./a.md`·`../a.md`)
fn trim_word(w: &str) -> String {
    let word = w.trim_start_matches(|c: char| "()<>[]{}\"'`".contains(c)).trim_end_matches(|c: char| "()<>[]{}\"'`,.;:!?".contains(c));
    word.to_string()
}

/// 글 `t`의 p가 든 줄에서 p를 덮는 Markdown 인라인 링크 `[글](주소)`의 주소 (글·괄호·주소 어디서나). 글 안의 짝 맞는 `[]`, 주소 안의 짝 맞는
/// `()`는 그대로 두고, `<주소>`와 뒤의 제목(`[글](주소 "제목")`)은 뗀다. 그림 `![글](주소)`도 같다. `\`로 막은 `\[`는 링크가 아니다
fn markdown_link_at(t: &str, p: usize) -> Option<&str> {
    let (ls, le) = (edit::line_start(t, p), edit::line_end(t, p));
    let line = &t[ls..le];
    let off = p - ls;
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            // `\`로 막은 글자는 건너뛴다
            b'\\' => {
                i += 2;
                continue;
            }
            b'[' => {}
            _ => {
                i += 1;
                continue;
            }
        }
        // 짝 맞는 ] 와 바로 뒤의 (
        let Some(c) = matching(b, i, b'[', b']').filter(|c| b.get(c + 1) == Some(&b'(')) else {
            i += 1;
            continue;
        };
        let Some((url, e)) = destination(line, c + 1) else {
            i += 1;
            continue;
        };
        if (i..=e).contains(&off) {
            return (!url.is_empty()).then_some(url);
        }
        i = c + 1;
    }
    None
}

/// 링크의 `(`(`line[open]`) 뒤 주소와 닫는 `)` 자리. `<주소>`면 `>`까지가 주소 (안의 괄호도 주소 글자), 아니면 짝 맞는 `)` 안의 첫 낱말
fn destination(line: &str, open: usize) -> Option<(&str, usize)> {
    let b = line.as_bytes();
    let rest = &line[open + 1..];
    let k = open + 1 + rest.len() - rest.trim_start().len();
    if b.get(k) == Some(&b'<') {
        let gt = (k + 1..b.len()).find(|&j| b[j] == b'>' && b[j - 1] != b'\\')?;
        let e = close_from(b, gt + 1, b'(', b')', 1)?;
        return Some((&line[k + 1..gt], e));
    }
    let e = matching(b, open, b'(', b')')?;
    Some((line[open + 1..e].split_whitespace().next().unwrap_or(""), e))
}

/// b[open]의 여는 괄호와 짝이 맞는 닫는 괄호 자리 (`\`로 막은 괄호는 세지 않는다)
fn matching(b: &[u8], open: usize, o: u8, c: u8) -> Option<usize> {
    close_from(b, open + 1, o, c, 1)
}

/// b[k]부터 보아 열린 괄호 `depth`개가 모두 닫히는 닫는 괄호 자리 (`\`로 막은 괄호는 세지 않는다)
fn close_from(b: &[u8], mut k: usize, o: u8, c: u8, mut depth: usize) -> Option<usize> {
    while k < b.len() {
        match b[k] {
            b'\\' => k += 1,
            x if x == o => depth += 1,
            x if x == c => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
        k += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vp(top: usize) -> Viewport {
        Viewport { top, height: 10, total: 30, scrolloff: 4 }
    }

    #[test]
    fn lines_pages_and_ends() {
        assert_eq!(scroll(vp(0), 4, Scroll::Lines { down: true }, None), (1, 5));
        assert_eq!(scroll(vp(14), 19, Scroll::Lines { down: false }, None), (13, 18));
        // 끝: nvim은 22째 줄을 맨 위로 (빈 줄), porchr는 21째에 멈추고 커서는 nvim과 같다
        assert_eq!(scroll(vp(20), 24, Scroll::Lines { down: true }, None), (20, 25));
        assert_eq!(scroll(vp(0), 4, Scroll::Pages { down: true }, None), (8, 12));
        assert_eq!(scroll(vp(18), 22, Scroll::Pages { down: true }, None), (20, 29));
        assert_eq!(scroll(vp(10), 14, Scroll::Pages { down: false }, None), (2, 7));
    }

    /// 입력창 `gx`의 Markdown 인라인 링크: 글·괄호·주소 어디서나 그 주소 (porchr#38)
    #[test]
    fn markdown_link_under_the_cursor() {
        fn at<'a>(t: &'a str, needle: &str) -> Option<&'a str> {
            markdown_link_at(t, t.find(needle).unwrap())
        }
        let t = "앞 [링크 글](https://a.b/x) 뒤";
        for n in ["[링크", "링크 글", "글]", "](", "https", "x)"] {
            assert_eq!(at(t, n), Some("https://a.b/x"), "{n}");
        }
        assert_eq!(at(t, "앞"), None);
        assert_eq!(at(t, "뒤"), None);
        // 짝 맞는 괄호, <주소>, 제목, 그림, 한 줄에 둘, 링크가 아닌 []
        assert_eq!(at("[a [b] c](https://a.b/x_(y)) z", "b]"), Some("https://a.b/x_(y)"));
        assert_eq!(at("[a](<https://a.b/x y>)", "a]"), Some("https://a.b/x y"));
        assert_eq!(at("[a](https://a.b \"제목\")", "제목"), Some("https://a.b"));
        assert_eq!(at("![그림](./pic.png)", "그림"), Some("./pic.png"));
        let two = "[하나](https://one.x) 와 [둘](https://two.x)";
        assert_eq!((at(two, "하나"), at(two, "둘")), (Some("https://one.x"), Some("https://two.x")));
        assert_eq!(at(two, "와"), None);
        assert_eq!(at("[a] (https://a.b)", "a]"), None, "] 바로 뒤에 ( 가 있어야 한다");
        assert_eq!(at("[a](", "a"), None, "닫히지 않았다");
        assert_eq!(at("[a]()", "a"), None, "주소가 없다");
        // 다른 줄은 보지 않는다
        assert_eq!(at("[a\nb](https://a.b)", "b]"), None);
        // `\[`는 링크가 아니다 (`\\` 뒤의 `[`는 링크), `<주소>` 안의 괄호는 주소 글자
        assert_eq!(at("\\[a](https://a.b)", "a]"), None, "막은 [");
        assert_eq!(at("\\\\[a](https://a.b)", "a]"), Some("https://a.b"), "막은 \\ 뒤");
        assert_eq!(at("[a](<https://x/a)b>)", "a]"), Some("https://x/a)b"));
        assert_eq!(at("[a](<https://x/a)b>)", "b>"), Some("https://x/a)b"), "링크 끝은 > 뒤의 )");
        assert_eq!(at("[a](<https://x/(b>)", "a]"), Some("https://x/(b"), "<> 안의 짝 없는 (");
    }

    #[test]
    fn z_and_hml() {
        assert_eq!(scroll(vp(2), 7, Scroll::Top, None), (3, 7));
        assert_eq!(scroll(vp(2), 7, Scroll::Middle, Some(20)), (15, 19));
        assert_eq!(scroll(vp(10), 14, Scroll::Bottom, None), (9, 14));
        assert_eq!(scroll(vp(0), 4, Scroll::BelowWindow, None), (6, 10));
        assert_eq!(scroll(vp(10), 14, Scroll::AboveWindow, None), (4, 9));
        assert_eq!(place(vp(10), Place::Top, None, false), 14);
        assert_eq!(place(vp(10), Place::Top, None, true), 10);
        assert_eq!(place(vp(10), Place::Bottom, None, false), 15);
        assert_eq!(place(vp(10), Place::Middle, None, false), 14);
        let short = Viewport { top: 0, height: 10, total: 4, scrolloff: 4 };
        assert_eq!(place(short, Place::Middle, None, false), 1);
        assert_eq!(place(short, Place::Bottom, None, false), 3);
    }
}
