//! nvim 맞대기 시험 (로드맵 T-2, `roadmap-review.md` 6-3 T4). `tests/vim/cases.txt`의 글·커서·키를 porchr-nvim 키맵으로
//! 입력창에 넣고, 같은 것을 nvim에 넣은 결과(`tests/vim/nvim.jsonl`, `tests/vim_expect.sh`가 만든다)와 맞댄다:
//! 글, 커서(줄·바이트 열), 모드, 이름 없는 레지스터(글과 줄 단위인가).
//!
//! - cases.txt 한 줄: `키<Tab>글`. 글의 첫 `|`가 커서, `\n`은 줄바꿈, `\t`는 탭, `\|` `\\`는 그 글자 그대로. `#`로 시작하면 주석
//! - 키가 INSERT에서 끝나면 nvim이 Esc로 끝낸다. 여기서도 끝에 Esc를 누른다
//! - 입력창 폭은 nvim 창 폭(40칸)과 같게 둔다 (화면 줄 이동 `gj` `g$` 등)
//! - cargo test는 nvim 없이 돈다. cases.txt를 고치면 `tests/vim_expect.sh`로 nvim.jsonl을 다시 만들고 같이 커밋한다

use crate::keymap::Focus;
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
    assert_eq!(st.focus, Focus::Input);
    st.input.set_wrap_width(WIDTH);
    (h, st)
}

/// 키를 넣는다 (app.rs와 같은 순서: 떠 있는 창, 답 창, 플러그인)
pub fn press(h: &mut PluginHost, st: &mut UiState, keys: &str) {
    let toks = parse_keys(keys).unwrap_or_else(|e| panic!("키 {keys}: {e}"));
    for tok in toks {
        let ev = key_event(&tok);
        if st.overlay_key(&ev).is_none() && st.ask_key(&ev).is_none() {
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

fn run(keys: &str, raw: &str) -> Outcome {
    let (mut h, mut st) = host();
    let (text, cur) = unescape(raw);
    st.input.insert_str(&text);
    // nvim도 줄 끝 너머의 커서는 끝 글자로 맞춘다 (normal 모드)
    st.input.set_cursor(crate::edit::clamp_normal(&text, cur));
    press(&mut h, &mut st, keys);
    if st.mode_label.as_deref() == Some("INSERT") {
        press(&mut h, &mut st, "<Esc>");
    }
    let t = st.input.text().to_string();
    let p = st.input.cursor();
    let line = t[..p].matches('\n').count() + 1;
    let col = p - t[..p].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let mode = match st.mode_label.as_deref() {
        Some("NORMAL") => "n",
        Some("INSERT") => "i",
        Some("VISUAL") => "v",
        Some("V-LINE") => "V",
        other => panic!("모르는 모드 {other:?}"),
    };
    Outcome { text: mark(&t, line, col), mode: mode.into(), reg: st.register.text.clone(), linewise: st.register.linewise }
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
        let want = Outcome {
            text: mark(out, e["line"].as_u64().unwrap() as usize, e["col"].as_u64().unwrap() as usize),
            mode: e["mode"].as_str().unwrap().to_string(),
            reg: e["reg"].as_str().unwrap().to_string(),
            linewise: e["regtype"].as_str() == Some("V"),
        };
        let got = std::panic::catch_unwind(|| run(keys, raw));
        match got {
            Ok(got) if got == want => {}
            Ok(got) => fails.push(format!("{keys:<14} {raw:<24}  nvim {} {} {:?}{}  porchr {} {} {:?}{}", want.text, want.mode, want.reg, if want.linewise { "V" } else { "" }, got.text, got.mode, got.reg, if got.linewise { "V" } else { "" })),
            Err(_) => fails.push(format!("{keys:<14} {raw:<24}  패닉")),
        }
    }
    assert!(fails.is_empty(), "nvim과 다른 것 {}/{}:\n{}", fails.len(), cases.len(), fails.join("\n"));
}
