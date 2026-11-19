//! nvim 맞대기 시험 (로드맵 T-2, `roadmap-review.md` 6-3 T4). `tests/vim/cases.txt`의 글·커서·키를 porchr-nvim 키맵으로
//! 입력창에 넣고, 같은 것을 nvim에 넣은 결과(`tests/vim/nvim.jsonl`, `tests/vim_expect.sh`가 만든다)와 맞댄다:
//! 글, 커서(줄·바이트 열), 모드, 이름 없는 레지스터(글과 줄 단위인가, 블록이면 그 폭).
//!
//! - cases.txt 한 줄: `키<Tab>글`. 글의 첫 `|`가 커서, `\n`은 줄바꿈, `\t`는 탭, `\|` `\\`는 그 글자 그대로. `#`로 시작하면 주석
//! - 키가 INSERT에서 끝나면 nvim이 Esc로 끝낸다. 여기서도 끝에 Esc를 누른다
//! - 입력창 폭은 nvim 창 폭(40칸)과 같게 둔다 (화면 줄 이동 `gj` `g$` 등)
//! - cargo test는 nvim 없이 돈다. cases.txt를 고치면 `tests/vim_expect.sh`로 nvim.jsonl을 다시 만들고 같이 커밋한다

use crate::keymap::WinName;
use crate::discover::PluginSource;
use crate::plugin::{parse_keys, PluginHost};
use crate::state::UiState;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::PathBuf;

/// nvim 창 폭 (expect.lua와 같다)
pub const WIDTH: usize = 40;

fn dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vim"))
}

fn nvim_dir() -> PathBuf {
    match std::env::var_os("PORCHR_NVIM_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-nvim")),
    }
}

/// 글의 escape를 풀고 커서(첫 `|`) 자리를 낸다
pub fn unescape(s: &str) -> (String, usize) {
    let mut out = String::new();
    let mut cursor = None;
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => {}
            },
            '|' if cursor.is_none() => cursor = Some(out.len()),
            c => out.push(c),
        }
    }
    (out, cursor.unwrap_or(0))
}

/// 키 하나(키맵 표기) → 터미널 키
pub fn key_event(tok: &str) -> KeyEvent {
    let ev = |c: KeyCode, m: KeyModifiers| KeyEvent::new(c, m);
    let Some(inner) = tok.strip_prefix('<').and_then(|t| t.strip_suffix('>')).filter(|_| tok.len() > 2) else {
        let c = tok.chars().next().expect("빈 키");
        let m = if c.is_uppercase() { KeyModifiers::SHIFT } else { KeyModifiers::NONE };
        return ev(KeyCode::Char(c), m);
    };
    let mut parts: Vec<&str> = inner.split('-').collect();
    let name = parts.pop().unwrap_or_default();
    let name = if name.is_empty() { "-" } else { name };
    let mut m = KeyModifiers::NONE;
    for p in parts {
        match p {
            "C" => m |= KeyModifiers::CONTROL,
            "A" | "M" => m |= KeyModifiers::ALT,
            "S" => m |= KeyModifiers::SHIFT,
            _ => panic!("모르는 수식 키 {tok}"),
        }
    }
    let code = match name {
        "Esc" => KeyCode::Esc,
        "CR" => KeyCode::Enter,
        "Tab" => KeyCode::Tab,
        "BS" => KeyCode::Backspace,
        "Del" => KeyCode::Delete,
        "Insert" => KeyCode::Insert,
        "Space" => KeyCode::Char(' '),
        "Up" => KeyCode::Up,
        "Down" => KeyCode::Down,
        "Left" => KeyCode::Left,
        "Right" => KeyCode::Right,
        "Home" => KeyCode::Home,
        "End" => KeyCode::End,
        "PageUp" => KeyCode::PageUp,
        "PageDown" => KeyCode::PageDown,
        "lt" => KeyCode::Char('<'),
        n if n.chars().count() == 1 => KeyCode::Char(n.chars().next().unwrap()),
        n => panic!("모르는 키 {n}"),
    };
    ev(code, m)
}

/// porchr-nvim을 읽고 입력창 NORMAL에서 시작한다
pub fn host() -> (PluginHost, UiState) {
    let entry = nvim_dir().join("init.lua");
    let mut h = PluginHost::load(&[PluginSource { label: "porchr-nvim".into(), entry }]).expect("porchr-nvim을 읽어야 한다");
    let mut st = UiState::new("s".into(), "/".into(), None);
    h.start(&mut st);
    assert_eq!(st.focus, WinName::INPUT);
    st.input.set_wrap_width(WIDTH);
    (h, st)
}

/// 키를 넣는다 (app.rs와 같은 순서: 떠 있는 창, 답 창, 플러그인)
pub fn press(h: &mut PluginHost, st: &mut UiState, keys: &str) {
    let toks = parse_keys(keys).unwrap_or_else(|e| panic!("키 {keys}: {e}"));
    for tok in toks {
        let ev = key_event(&tok);
        if st.overlay_key(&ev).is_some() {
            h.after_overlay(st);
        } else if st.ask_key(&ev).is_none() {
            h.on_key(&ev, st);
        }
        st.completion_refresh();
    }
}

/// 맞대는 결과: 글(커서 `|` 표시), 모드, 레지스터
#[derive(Debug, PartialEq)]
struct Outcome {
    text: String,
    mode: String,
    reg: String,
    linewise: bool,
    /// 블록 레지스터의 폭 (nvim getregtype()의 Ctrl+v 뒤 숫자)
    block: Option<usize>,
}

/// nvim getregtype(): "v", "V", 블록이면 Ctrl+v와 폭
fn regtype(e: &serde_json::Value) -> (bool, Option<usize>) {
    let t = e["regtype"].as_str().unwrap_or("v");
    (t == "V", t.strip_prefix('\u{16}').map(|w| w.parse().expect("블록 폭")))
}

fn kind(o: &Outcome) -> String {
    match (o.linewise, o.block) {
        (true, _) => "V".into(),
        (_, Some(w)) => format!("^V{w}"),
        _ => String::new(),
    }
}

fn mark(text: &str, line: usize, col: usize) -> String {
    let mut ls = 0;
    for _ in 1..line {
        ls = text[ls..].find('\n').map(|i| ls + i + 1).unwrap_or(text.len());
    }
    let p = (ls + col).min(text.len());
    let p = (0..=p).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    format!("{}|{}", &text[..p], &text[p..]).replace('\n', "⏎").replace('\t', "→")
}

/// 화면 갈래(screen.txt)의 창 높이 (vim_expect.sh와 같다)
const ROWS: usize = 10;

/// 화면 갈래의 `*N` 글: 30줄, 셋째 줄마다 두 칸 들여쓰기 (expect.lua `standard`와 같다)
fn standard() -> String {
    (1..=30).map(|n| format!("{}line {n}", if n % 3 == 0 { "  " } else { "" })).collect::<Vec<_>>().join("\n")
}

/// 그리기가 하는 입력창 스크롤 (view.rs `draw`: 커서가 보이게 맨 위 줄을 맞춘다)
fn draw_input(st: &mut UiState, rows: usize) {
    let (lines, (crow, _)) = st.input.layout(WIDTH);
    st.input_scroll(crow, rows, lines.len());
}

fn run(keys: &str, raw: &str) -> Outcome {
    run_in(keys, raw, None).0
}

/// `top`이 있으면 화면 갈래: 입력창 높이 ROWS, 맨 위 줄(1부터)에서 시작하고 키마다 그린다. (결과, 끝난 맨 위 줄)
fn run_in(keys: &str, raw: &str, top: Option<usize>) -> (Outcome, usize) {
    let (mut h, mut st) = host();
    let (text, cur) = match raw.strip_prefix('*') {
        Some(n) => {
            let t = standard();
            let n: usize = n.parse().expect("*N");
            let p = if n <= 1 { 0 } else { t.match_indices('\n').nth(n - 2).map(|(i, _)| i + 1).unwrap_or(0) };
            (t, p)
        }
        None => unescape(raw),
    };
    st.input.insert_str(&text);
    // nvim도 줄 끝 너머의 커서는 끝 글자로 맞춘다 (normal 모드)
    st.input.set_cursor(crate::edit::clamp_normal(&text, cur));
    // nvim은 글을 파일로 읽는다: 바꾼 곳·마크 없이 시작
    st.input_marks.reset(st.input.text(), st.input.generation());
    if let Some(top) = top {
        st.wins.view_mut(crate::wins::WinName::INPUT).top = top - 1;
        draw_input(&mut st, ROWS);
        for tok in parse_keys(keys).unwrap_or_else(|e| panic!("키 {keys}: {e}")) {
            let tok = if tok.starts_with('<') && tok.len() > 1 { tok } else { tok.replace('<', "<lt>") };
            press(&mut h, &mut st, &tok);
            draw_input(&mut st, ROWS);
        }
    } else {
        press(&mut h, &mut st, keys);
    }
    if st.mode_label.as_deref() == Some("INSERT") {
        press(&mut h, &mut st, "<Esc>");
    }
    let t = st.input.text().to_string();
    let p = st.input.cursor();
    let line = t[..p].matches('\n').count() + 1;
    let col = p - t[..p].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let mode = match st.mode_label.as_deref() {
        Some("NORMAL") => "n",
        Some("REPLACE") => "R",
        Some("INSERT") => "i",
        Some("VISUAL") => "v",
        Some("V-LINE") => "V",
        Some("V-BLOCK") => "\u{16}",
        other => panic!("모르는 모드 {other:?}"),
    };
    (Outcome { text: mark(&t, line, col), mode: mode.into(), reg: st.register.text.clone(), linewise: st.register.linewise, block: st.register.block }, st.input_view().top + 1)
}

#[test]
fn matches_nvim() {
    let cases = std::fs::read_to_string(dir().join("cases.txt")).expect("cases.txt");
    let expect = std::fs::read_to_string(dir().join("nvim.jsonl")).expect("nvim.jsonl (tests/vim_expect.sh)");
    let cases: Vec<(&str, &str)> = cases
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split_once('\t').unwrap_or_else(|| panic!("키<Tab>글이 아니다: {l}")))
        .collect();
    let expect: Vec<serde_json::Value> = expect.lines().skip(1).map(|l| serde_json::from_str(l).expect("jsonl")).collect();
    assert_eq!(cases.len(), expect.len(), "cases.txt와 nvim.jsonl의 수가 다르다: tests/vim_expect.sh로 다시 만든다");
    let mut fails = vec![];
    for ((keys, raw), e) in cases.iter().zip(&expect) {
        assert_eq!((e["keys"].as_str(), e["text"].as_str()), (Some(*keys), Some(*raw)), "nvim.jsonl이 낡았다: tests/vim_expect.sh");
        let out = e["out"].as_str().unwrap();
        let (linewise, block) = regtype(e);
        let want = Outcome {
            text: mark(out, e["line"].as_u64().unwrap() as usize, e["col"].as_u64().unwrap() as usize),
            mode: e["mode"].as_str().unwrap().to_string(),
            reg: e["reg"].as_str().unwrap().to_string(),
            linewise,
            block,
        };
        let got = std::panic::catch_unwind(|| run(keys, raw));
        match got {
            Ok(got) if got == want => {}
            Ok(got) => fails.push(format!("{keys:<14} {raw:<24}  nvim {} {} {:?}{}  porchr {} {} {:?}{}", want.text, want.mode.replace('\u{16}', "^V"), want.reg, kind(&want), got.text, got.mode.replace('\u{16}', "^V"), got.reg, kind(&got))),
            Err(_) => fails.push(format!("{keys:<14} {raw:<24}  패닉")),
        }
    }
    assert!(fails.is_empty(), "nvim과 다른 것 {}/{}:\n{}", fails.len(), cases.len(), fails.join("\n"));
}

/// 화면 갈래 (screen.txt): 창 높이 10, scrolloff 4. 맨 위 줄도 맞댄다. nvim은 끝에서 빈 줄을 보이며 더 내리지만 porchr는
/// 빈 줄 없이 채운다 (screen.rs): 맨 위 줄은 `줄 수 - 높이 + 1`까지로 맞대어 본다
#[test]
fn matches_nvim_screen() {
    let cases = std::fs::read_to_string(dir().join("screen.txt")).expect("screen.txt");
    let expect = std::fs::read_to_string(dir().join("screen.jsonl")).expect("screen.jsonl (tests/vim_expect.sh)");
    let cases: Vec<Vec<&str>> = cases.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.splitn(3, '\t').collect()).collect();
    let expect: Vec<serde_json::Value> = expect.lines().skip(1).map(|l| serde_json::from_str(l).expect("jsonl")).collect();
    assert_eq!(cases.len(), expect.len(), "screen.txt와 screen.jsonl의 수가 다르다: tests/vim_expect.sh로 다시 만든다");
    let mut fails = vec![];
    for (c, e) in cases.iter().zip(&expect) {
        let (keys, top, raw) = (c[0], c[1].parse::<usize>().expect("맨 위 줄"), c[2]);
        assert_eq!((e["keys"].as_str(), e["text"].as_str()), (Some(keys), Some(raw)), "screen.jsonl이 낡았다: tests/vim_expect.sh");
        let out = e["out"].as_str().unwrap();
        let total = out.lines().count().max(1);
        let (linewise, block) = regtype(e);
        let want = Outcome {
            text: mark(out, e["line"].as_u64().unwrap() as usize, e["col"].as_u64().unwrap() as usize),
            mode: e["mode"].as_str().unwrap().to_string(),
            reg: e["reg"].as_str().unwrap().to_string(),
            linewise,
            block,
        };
        let want_top = (e["top"].as_u64().unwrap() as usize).min(total.saturating_sub(ROWS) + 1);
        let short = |o: &Outcome| o.text.split('|').next().map(|b| b.matches('⏎').count() + 1).unwrap_or(0);
        match std::panic::catch_unwind(|| run_in(keys, raw, Some(top))) {
            Ok((got, t)) if got == want && t == want_top => {}
            Ok((got, t)) => fails.push(format!("{keys:<16} {top:>2} {raw:<10} nvim 줄 {} 맨 위 {want_top} {} {:?}  porchr 줄 {} 맨 위 {t} {} {:?}", short(&want), want.mode, want.reg, short(&got), got.mode, got.reg)),
            Err(_) => fails.push(format!("{keys:<16} {top:>2} {raw:<10} 패닉")),
        }
    }
    assert!(fails.is_empty(), "nvim과 다른 것 {}/{}:\n{}", fails.len(), cases.len(), fails.join("\n"));
}
