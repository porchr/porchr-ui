//! 대화 창 링크의 OSC 8 하이퍼링크 (porchr-ui#10).
//!
//! - **무엇을:** Markdown이 줄마다 남긴 링크 칸(`ScreenRow::links`: 링크 글, 보이는 ` (주소)`, 표 안 링크 글, 맨 주소)에
//!   `ESC ] 8 ; id=<번호> ; <주소> ESC \`를 싣는다. 두 줄로 나뉜 링크는 같은 id라 터미널이 한 링크로 밑줄을 긋고 연다.
//!   보이는 글·`gx`·입력창은 그대로다 (표현만 바꾼다)
//! - **어떻게:** ratatui 0.29는 OSC 8을 모르고, 셀 기호에 실으면 `Buffer::diff`가 기호 폭(주소 글자 수)만큼 뒤 칸을
//!   건너뛰어 화면이 깨진다. 그래서 백엔드를 감싼다(`LinkBackend`): view가 그린 프레임의 링크 칸을 `Shared`에 적고,
//!   백엔드는 diff로 나가는 칸 가운데 링크 칸을 OSC 8로 감싼다. 글은 같은데 링크만 바뀐 칸(바뀐 칸만 쓰는 diff에
//!   안 나온다)은 백엔드가 기억한 화면(`shadow`)에서 다시 쓴다
//! - **켜기:** `[ui] hyperlinks = "auto"(기본) | "always" | "never"`. auto는 Claude Code 2.1.327의 갈래를 따른다
//!   (`supported`). 켜도 터미널이 OSC 8을 모르면 무시한다. tmux 안에서는 tmux 3.4 이상이 받아 두고, 바깥 터미널에
//!   `hyperlinks` 기능이 있을 때만 넘긴다 (사용자 tmux.conf 한 줄, docs/guide.ko.md "tmux에서")

use ratatui::backend::{Backend, ClearType, WindowSize};
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Size};
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use unicode_width::UnicodeWidthStr;

/// `[ui] hyperlinks`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto,
    Always,
    Never,
}

impl Mode {
    pub fn parse(v: &str) -> Option<Mode> {
        match v {
            "auto" => Some(Mode::Auto),
            "always" => Some(Mode::Always),
            "never" => Some(Mode::Never),
            _ => None,
        }
    }

    /// 켤지 (auto는 환경 변수로 터미널을 본다)
    pub fn enabled(self) -> bool {
        match self {
            Mode::Always => true,
            Mode::Never => false,
            Mode::Auto => supported(|k| std::env::var(k).ok()),
        }
    }
}

/// 터미널이 OSC 8을 그릴지: Claude Code 2.1.327의 갈래 (실행 파일 코드, supports-hyperlinks에 더한 것).
/// `FORCE_HYPERLINK`(0이면 끔)가 먼저, 그다음 TERM_PROGRAM(ghostty·kitty·iTerm·WezTerm·vscode·alacritty 등),
/// tmux 3.4 이상, VTE 0.50 이상, Windows Terminal, JetBrains, LC_TERMINAL, TERM의 kitty·alacritty
pub fn supported(env: impl Fn(&str) -> Option<String>) -> bool {
    let get = |k: &str| env(k).filter(|v| !v.is_empty());
    if let Some(v) = get("FORCE_HYPERLINK") {
        return !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off");
    }
    let program = get("TERM_PROGRAM").unwrap_or_default();
    let term = get("TERM").unwrap_or_default();
    let in_tmux = get("TMUX").is_some() || program == "tmux";
    const KNOWN: [&str; 8] = ["ghostty", "Hyper", "kitty", "alacritty", "iTerm.app", "iTerm2", "rex", "WarpTerminal"];
    if KNOWN.contains(&program.as_str()) || get("LC_TERMINAL").is_some_and(|t| KNOWN.contains(&t.as_str())) {
        return true;
    }
    if get("WT_SESSION").is_some() && !in_tmux {
        return true;
    }
    if get("TERMINAL_EMULATOR").as_deref() == Some("JetBrains-JediTerm") || term.contains("kitty") || term == "alacritty" {
        return true;
    }
    let (major, minor) = version(&get("TERM_PROGRAM_VERSION").unwrap_or_default());
    if program == "tmux" && (major > 3 || major == 3 && minor >= 4) {
        return true;
    }
    if get("CI").is_some() || get("TEAMCITY_VERSION").is_some() || term == "dumb" {
        return false;
    }
    match program.as_str() {
        "WezTerm" if major >= 20200620 => return true,
        "vscode" if major > 1 || major == 1 && minor >= 72 => return true,
        _ => {}
    }
    if let Some(v) = get("VTE_VERSION") {
        let (a, b) = version(&v);
        return v != "0.50.0" && v != "5000" && (a > 0 || b >= 50);
    }
    false
}

/// "3.5a" → (3, 5), "6800"(VTE) → (0, 68). 숫자가 아니면 0 (Claude Code와 같은 셈)
fn version(v: &str) -> (u64, u64) {
    let lead = |s: &str| s.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<u64>().unwrap_or(0);
    if (3..=4).contains(&v.len()) && v.chars().all(|c| c.is_ascii_digit()) {
        return (0, v.parse::<u64>().unwrap_or(0) / 100);
    }
    let mut it = v.splitn(2, '.');
    (lead(it.next().unwrap_or("")), lead(it.next().unwrap_or("")))
}

/// 링크 하나: OSC 8의 id와 주소
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkKey {
    pub id: String,
    pub url: String,
}

impl LinkKey {
    pub fn new(id: &str, url: &str) -> LinkKey {
        LinkKey { id: id.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_')).collect(), url: url.to_string() }
    }

    /// 여는 글: `ESC ] 8 ; id=… ; 주소 ESC \`. 주소는 OSC 안에 넣을 수 있는 ASCII(0x21~0x7E)만 두고 나머지 바이트는 %XX로
    pub fn open(&self) -> String {
        let mut url = String::with_capacity(self.url.len());
        for b in self.url.bytes() {
            if (0x21..=0x7e).contains(&b) {
                url.push(b as char);
            } else {
                url.push_str(&format!("%{b:02X}"));
            }
        }
        format!("\x1b]8;id={};{url}\x1b\\", self.id)
    }
}

/// 닫는 글
pub const CLOSE: &str = "\x1b]8;;\x1b\\";

/// view가 그린 프레임의 링크 칸 (칸 → 링크). 백엔드가 다음에 쓸 때 본다
pub type Shared = Arc<Mutex<HashMap<(u16, u16), Arc<LinkKey>>>>;

/// ratatui 백엔드를 감싸 링크 칸에 OSC 8을 싣는다 (모듈 설명)
pub struct LinkBackend<B: Backend + Write> {
    inner: B,
    enabled: bool,
    frame: Shared,
    /// 터미널에 지금 링크로 있는 칸
    shown: HashMap<(u16, u16), Arc<LinkKey>>,
    /// 지금 터미널에 쓴 칸 (글은 같은데 링크만 바뀐 칸을 다시 쓸 때)
    shadow: HashMap<(u16, u16), Cell>,
}

impl<B: Backend + Write> LinkBackend<B> {
    pub fn new(inner: B, enabled: bool, frame: Shared) -> Self {
        Self { inner, enabled, frame, shown: HashMap::new(), shadow: HashMap::new() }
    }

    /// 칸들을 링크마다 묶어 쓴다: 링크 칸은 여는 글과 닫는 글 사이에
    fn emit(&mut self, cells: &[(u16, u16, &Cell)], links: &HashMap<(u16, u16), Arc<LinkKey>>) -> io::Result<()> {
        let mut i = 0;
        while i < cells.len() {
            let key = links.get(&(cells[i].0, cells[i].1));
            let mut j = i + 1;
            while j < cells.len() && links.get(&(cells[j].0, cells[j].1)) == key {
                j += 1;
            }
            if let Some(k) = key {
                self.inner.write_all(k.open().as_bytes())?;
            }
            self.inner.draw(cells[i..j].iter().copied())?;
            if key.is_some() {
                self.inner.write_all(CLOSE.as_bytes())?;
            }
            i = j;
        }
        Ok(())
    }
}

impl<B: Backend + Write> Backend for LinkBackend<B> {
    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        if !self.enabled {
            return self.inner.draw(content);
        }
        let next = self.frame.lock().map(|m| m.clone()).unwrap_or_default();
        let cells: Vec<(u16, u16, &Cell)> = content.collect();
        let mut touched = HashSet::with_capacity(cells.len());
        for &(x, y, c) in &cells {
            self.shadow.insert((x, y), c.clone());
            touched.insert((x, y));
        }
        self.emit(&cells, &next)?;
        // 글은 같아 diff에 안 나왔는데 링크가 바뀐 칸 (넓은 글자의 뒤 칸은 앞 칸이 덮으니 건너뛴다)
        let mut fix: Vec<(u16, u16)> = next
            .keys()
            .chain(self.shown.keys())
            .filter(|p| !touched.contains(p) && next.get(p) != self.shown.get(p))
            .filter(|&&(x, y)| x == 0 || self.shadow.get(&(x - 1, y)).is_none_or(|c| c.symbol().width() < 2))
            .copied()
            .collect();
        fix.sort_by_key(|&(x, y)| (y, x));
        fix.dedup();
        let blank = Cell::default();
        let fix_cells: Vec<(u16, u16, Cell)> = fix.into_iter().map(|(x, y)| (x, y, self.shadow.get(&(x, y)).unwrap_or(&blank).clone())).collect();
        let refs: Vec<(u16, u16, &Cell)> = fix_cells.iter().map(|(x, y, c)| (*x, *y, c)).collect();
        self.emit(&refs, &next)?;
        self.shown = next;
        Ok(())
    }

    fn append_lines(&mut self, n: u16) -> io::Result<()> {
        self.inner.append_lines(n)
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        set_last_cursor(None);
        self.inner.hide_cursor()
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        self.inner.show_cursor()
    }

    fn get_cursor_position(&mut self) -> io::Result<Position> {
        self.inner.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
        let position = position.into();
        set_last_cursor(Some(position));
        self.inner.set_cursor_position(position)
    }

    /// 화면을 지우면 터미널의 링크도 지워진다
    fn clear(&mut self) -> io::Result<()> {
        self.shown.clear();
        self.shadow.clear();
        self.inner.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
        // ratatui의 전체 화면은 All만 쓴다. 다른 것도 기억을 비운다 (다음 프레임이 바뀐 칸만 다시 쓴다: 남은 링크는 그대로 둔다)
        self.shown.clear();
        self.shadow.clear();
        self.inner.clear_region(clear_type)
    }

    fn size(&self) -> io::Result<Size> {
        self.inner.size()
    }

    fn window_size(&mut self) -> io::Result<WindowSize> {
        self.inner.window_size()
    }

    fn flush(&mut self) -> io::Result<()> {
        Backend::flush(&mut self.inner)
    }
}

impl<B: Backend + Write> Write for LinkBackend<B> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Write::flush(&mut self.inner)
    }
}

/// porchr-ui의 터미널: 링크 백엔드 바깥에 그림 백엔드 (그림 명령은 프레임의 칸을 다 쓴 뒤에, graphics.rs)
pub type UiTerminal = ratatui::Terminal<crate::graphics::GfxBackend<LinkBackend<ratatui::backend::CrosstermBackend<io::Stdout>>>>;

/// 마지막 프레임의 터미널 커서 (숨겼으면 None). 떠 있는 Lua 창의 `relative = "cursor"`가 기준으로 쓴다 (플러그인 API 3, view.rs)
static LAST_CURSOR: std::sync::Mutex<Option<Position>> = std::sync::Mutex::new(None);

fn set_last_cursor(p: Option<Position>) {
    *LAST_CURSOR.lock().unwrap_or_else(|e| e.into_inner()) = p;
}

pub fn last_cursor() -> Option<Position> {
    *LAST_CURSOR.lock().unwrap_or_else(|e| e.into_inner())
}

/// `ratatui::init`과 같다 (패닉하면 터미널을 되돌리는 훅, raw 모드, 대체 화면) + 링크 백엔드 + 그림 백엔드
pub fn init(enabled: bool, frame: Shared, gfx: crate::graphics::Shared) -> io::Result<UiTerminal> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        ratatui::restore();
        hook(info);
    }));
    ratatui::crossterm::terminal::enable_raw_mode()?;
    ratatui::crossterm::execute!(io::stdout(), ratatui::crossterm::terminal::EnterAlternateScreen)?;
    ratatui::Terminal::new(crate::graphics::GfxBackend::new(LinkBackend::new(ratatui::backend::CrosstermBackend::new(io::stdout()), enabled, frame), gfx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::CrosstermBackend;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(a, _)| *a == k).map(|(_, v)| v.to_string())
    }

    #[test]
    fn auto_follows_claude_code() {
        assert!(supported(env(&[("TERM_PROGRAM", "ghostty")])));
        assert!(supported(env(&[("TERM_PROGRAM", "tmux"), ("TERM_PROGRAM_VERSION", "3.5a"), ("TMUX", "/tmp/x")])));
        assert!(supported(env(&[("TERM_PROGRAM", "tmux"), ("TERM_PROGRAM_VERSION", "3.4")])));
        assert!(!supported(env(&[("TERM_PROGRAM", "tmux"), ("TERM_PROGRAM_VERSION", "3.3a")])));
        assert!(supported(env(&[("TERM_PROGRAM", "tmux"), ("TERM_PROGRAM_VERSION", "3.2"), ("LC_TERMINAL", "iTerm2")])));
        assert!(!supported(env(&[("TERM_PROGRAM", "Apple_Terminal"), ("TERM", "xterm-256color")])));
        assert!(supported(env(&[("TERM", "xterm-kitty")])));
        assert!(supported(env(&[("TERM_PROGRAM", "WezTerm"), ("TERM_PROGRAM_VERSION", "20240203-110809-5046fc22")])));
        assert!(supported(env(&[("VTE_VERSION", "6800")])));
        assert!(!supported(env(&[("VTE_VERSION", "4600")])));
        assert!(!supported(env(&[])));
        // FORCE_HYPERLINK가 먼저
        assert!(!supported(env(&[("TERM_PROGRAM", "ghostty"), ("FORCE_HYPERLINK", "0")])));
        assert!(supported(env(&[("TERM_PROGRAM", "Apple_Terminal"), ("FORCE_HYPERLINK", "1")])));
        assert_eq!(Mode::parse("auto"), Some(Mode::Auto));
        assert_eq!(Mode::parse("on"), None);
    }

    #[test]
    fn open_escapes_the_url() {
        let k = LinkKey::new("3.0;x", "https://ko.wikipedia.org/wiki/한 글\x1b");
        assert_eq!(k.id, "3.0x", "id에는 ; : 를 넣지 않는다");
        assert_eq!(k.open(), "\x1b]8;id=3.0x;https://ko.wikipedia.org/wiki/%ED%95%9C%20%EA%B8%80%1B\x1b\\");
    }

    /// 쓴 바이트를 모으는 곳
    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);

    impl Write for Sink {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Sink {
        fn take(&self) -> String {
            String::from_utf8(std::mem::take(&mut *self.0.lock().unwrap())).unwrap()
        }
    }

    fn cell(sym: &str) -> Cell {
        let mut c = Cell::default();
        c.set_symbol(sym);
        c
    }

    fn row(text: &str, y: u16) -> Vec<(u16, u16, Cell)> {
        text.chars().enumerate().map(|(x, c)| (x as u16, y, cell(&c.to_string()))).collect()
    }

    fn draw(b: &mut LinkBackend<CrosstermBackend<Sink>>, cells: &[(u16, u16, Cell)]) {
        b.draw(cells.iter().map(|(x, y, c)| (*x, *y, c))).unwrap();
    }

    fn set(frame: &Shared, cells: &[((u16, u16), &Arc<LinkKey>)]) {
        let mut m = frame.lock().unwrap();
        m.clear();
        for (p, k) in cells {
            m.insert(*p, (*k).clone());
        }
    }

    #[test]
    fn wraps_link_cells_and_keeps_one_id_across_rows() {
        let sink = Sink::default();
        let frame = Shared::default();
        let mut b = LinkBackend::new(CrosstermBackend::new(sink.clone()), true, frame.clone());
        let k = Arc::new(LinkKey::new("1.0", "https://a.b"));
        // 0줄 "x ab", 1줄 "cd y": ab와 cd가 한 링크 (두 줄로 나뉨)
        set(&frame, &[((2, 0), &k), ((3, 0), &k), ((0, 1), &k), ((1, 1), &k)]);
        let mut cells = row("x ab", 0);
        cells.extend(row("cd y", 1));
        draw(&mut b, &cells);
        let out = sink.take();
        assert_eq!(out.matches("\x1b]8;id=1.0;https://a.b\x1b\\").count(), 1, "이어진 링크 칸은 한 번 연다: {out:?}");
        assert_eq!(out.matches(CLOSE).count(), 1);
        let open = out.find("]8;id=").unwrap();
        let close = out.find(CLOSE).unwrap();
        let inside = &out[open..close];
        assert!(inside.contains("ab") && inside.contains('c') && inside.contains('d') && !inside.contains('x') && !inside.contains('y'), "{out:?}");
        // never면 OSC 8이 없다
        let sink2 = Sink::default();
        let mut off = LinkBackend::new(CrosstermBackend::new(sink2.clone()), false, frame.clone());
        draw(&mut off, &cells);
        assert!(!sink2.take().contains("\x1b]8;"));
    }

    #[test]
    fn rewrites_cells_whose_link_changed_without_new_text() {
        let sink = Sink::default();
        let frame = Shared::default();
        let mut b = LinkBackend::new(CrosstermBackend::new(sink.clone()), true, frame.clone());
        let k = Arc::new(LinkKey::new("1.0", "https://a.b"));
        set(&frame, &[((0, 0), &k), ((1, 0), &k)]);
        draw(&mut b, &row("ab", 0));
        sink.take();
        // 글이 같아 diff가 아무것도 안 보내도, 링크가 빠지면 그 칸을 링크 없이 다시 쓴다
        set(&frame, &[]);
        draw(&mut b, &[]);
        let out = sink.take();
        assert!(out.contains("ab") && !out.contains("\x1b]8;id="), "{out:?}");
        // 다시 링크가 되면 링크로 다시 쓴다 (다른 주소도)
        let k2 = Arc::new(LinkKey::new("1.0", "https://c.d"));
        set(&frame, &[((0, 0), &k2), ((1, 0), &k2)]);
        draw(&mut b, &[]);
        let out = sink.take();
        assert!(out.contains("\x1b]8;id=1.0;https://c.d\x1b\\") && out.contains("ab"), "{out:?}");
        // 그대로면 아무것도 쓰지 않는다
        draw(&mut b, &[]);
        assert_eq!(sink.take(), "");
        // 지우면 기억도 지운다 (다음 diff가 다 다시 쓴다)
        b.clear().unwrap();
        sink.take();
        draw(&mut b, &row("ab", 0));
        assert!(sink.take().contains("https://c.d"));
    }

    #[test]
    fn skips_the_hidden_half_of_wide_chars() {
        let sink = Sink::default();
        let frame = Shared::default();
        let mut b = LinkBackend::new(CrosstermBackend::new(sink.clone()), true, frame.clone());
        // "가"는 두 칸: 뒤 칸(1,0)은 diff에 안 나온다
        draw(&mut b, &[(0, 0, cell("가"))]);
        sink.take();
        let k = Arc::new(LinkKey::new("1.0", "https://a.b"));
        set(&frame, &[((0, 0), &k), ((1, 0), &k)]);
        draw(&mut b, &[]);
        let out = sink.take();
        assert_eq!(out.matches('가').count(), 1);
        assert!(!out.contains(" \x1b]8;;"), "뒤 칸을 공백으로 덮지 않는다: {out:?}");
    }
}
