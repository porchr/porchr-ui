//! 링크 칸 클릭을 porchr-ui가 직접 연다 (porchr#37).
//!
//! - **왜:** porchr-ui가 마우스를 받는 동안 터미널은 Shift를 같이 눌러야 마우스 밑 링크를 본다 (Ghostty 1.4.0은 앱이 마우스 보고를 켠
//!   동안 Shift 없이는 링크를 찾지 않고, 바꾸는 설정이 없다). 그래서 대화 창·플러그인 창이 그린 링크 칸(OSC 8을 싣는 칸과 같다,
//!   hyperlink.rs)의 클릭은 porchr-ui가 받아 `gx`와 같은 길(macOS `open`, 그 밖 `xdg-open`)로 연다. 바깥 터미널을 거치지 않으니 tmux
//!   `hyperlinks` 줄이 없어도, OSC 8을 모르는 터미널이어도 열린다. Claude Code의 전체 화면도 이렇게 한다
//! - **언제 (mouse.rs):** 링크 칸에서 왼쪽 단추를 누르고 끌지 않고 떼었고, 두 번 누르기 시간(`MULTI_CLICK`) 안에 같은 칸의 다음 누르기가
//!   오지 않으면 연다 (두 번·세 번 누르기의 낱말·줄 고르기와 가른다). 누른 칸의 커서 놓기·블록 고르기는 그대로 같이 한다
//! - **어느 클릭을 (`Term`):** 마우스 보고(SGR)에는 Shift·Alt·Ctrl만 실리고 Cmd는 없다. macOS의 Ghostty·Warp는 Cmd+클릭이 그냥 클릭으로
//!   오니 그냥 클릭도 연다 (Ghostty의 Cmd+Shift+클릭은 터미널이 열고 앱에 보내지 않아 두 번 열리지 않는다). 그 밖의 터미널은 Ctrl·Alt가
//!   실린 클릭만 연다. 마우스를 받는 앱 위에서도 스스로 링크를 여는 터미널(VS Code 터미널)에서는 열지 않는다 (두 번 열린다).
//!   tmux 안이면 클릭할 때마다(뗄 때) tmux 클라이언트의 터미널 이름(`client_termname`·`client_termtype`)으로 바깥 터미널을 본다
//! - **끄기:** `porchr.opt.mouselinks = false` (기본 true). `[ui] hyperlinks`(OSC 8 내보내기)와는 따로다

use ratatui::crossterm::event::KeyModifiers;

/// 링크 칸의 어느 클릭을 여나 (바깥 터미널로 정한다)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Term {
    /// 그냥 클릭도 연다 (macOS의 Ghostty·Warp: Cmd+클릭이 수식 없이 온다)
    Plain,
    /// Ctrl·Alt가 실린 클릭만 연다
    Modified,
    /// 열지 않는다 (터미널이 마우스를 받는 앱 위에서도 스스로 링크를 연다)
    Off,
    /// tmux 안: 클릭할 때마다 tmux 클라이언트의 터미널로 정한다 ([`tmux_outer`])
    Tmux,
}

/// 켤 때 환경 변수로 정한다. `macos`: porchr-ui가 macOS에서 도나 (Cmd+클릭이 링크 키인 곳)
pub fn detect(env: impl Fn(&str) -> Option<String>, macos: bool) -> Term {
    let get = |k: &str| env(k).filter(|v| !v.is_empty());
    let program = get("TERM_PROGRAM").unwrap_or_default();
    if get("TMUX").is_some() || program == "tmux" {
        return Term::Tmux;
    }
    by_names(&[&program, &get("TERM").unwrap_or_default()], macos)
}

/// 터미널 이름들(TERM_PROGRAM·TERM, tmux 클라이언트의 `client_termname`·`client_termtype`)로
fn by_names(names: &[&str], macos: bool) -> Term {
    let names: Vec<String> = names.iter().map(|n| n.to_ascii_lowercase()).collect();
    let has = |part: &str| names.iter().any(|n| n.contains(part));
    // VS Code(와 그 갈래)의 터미널은 xterm.js: TERM_PROGRAM=vscode, XTVERSION 답 "xterm.js(…)"
    if has("vscode") || has("xterm.js") {
        return Term::Off;
    }
    if macos && (has("ghostty") || has("warp")) {
        return Term::Plain;
    }
    Term::Modified
}

/// tmux 클라이언트의 터미널 이름(`client_termname`, 예 `xterm-ghostty`)과 종류(`client_termtype`, 예 `ghostty 1.4.0`)로
pub fn tmux_outer(termname: &str, termtype: &str, macos: bool) -> Term {
    by_names(&[termname, termtype], macos)
}

/// tmux 안: 지금 이 창을 보는 tmux 클라이언트의 터미널로 정한다 (클릭할 때마다: 다른 터미널에서 다시 붙을 수 있다). 물을 수 없으면 Ctrl·Alt만
pub fn ask_tmux(macos: bool) -> Term {
    let mut cmd = std::process::Command::new("tmux");
    cmd.arg("display-message").arg("-p");
    if let Ok(pane) = std::env::var("TMUX_PANE") {
        cmd.arg("-t").arg(pane);
    }
    cmd.arg("#{client_termname}\t#{client_termtype}");
    let out = cmd.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
    match out {
        Ok(o) if o.status.success() => {
            let s = String::from_utf8_lossy(&o.stdout);
            let mut it = s.trim_end().splitn(2, '\t');
            tmux_outer(it.next().unwrap_or(""), it.next().unwrap_or(""), macos)
        }
        _ => Term::Modified,
    }
}

/// 이 클릭으로 여나 (`Term::Tmux`는 먼저 [`ask_tmux`]로 푼 것을 준다)
pub fn opens(term: Term, mods: KeyModifiers) -> bool {
    match term {
        Term::Plain => true,
        Term::Modified | Term::Tmux => mods.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT),
        Term::Off => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(a, _)| *a == k).map(|(_, v)| v.to_string())
    }

    #[test]
    fn plain_click_only_where_cmd_click_comes_bare() {
        assert_eq!(detect(env(&[("TERM_PROGRAM", "ghostty"), ("TERM", "xterm-ghostty")]), true), Term::Plain);
        assert_eq!(detect(env(&[("TERM_PROGRAM", "WarpTerminal")]), true), Term::Plain);
        // macOS가 아니면 Ghostty도 Ctrl·Alt만 (Cmd+클릭이 링크 키가 아니다)
        assert_eq!(detect(env(&[("TERM_PROGRAM", "ghostty")]), false), Term::Modified);
        assert_eq!(detect(env(&[("TERM_PROGRAM", "iTerm.app")]), true), Term::Modified);
        assert_eq!(detect(env(&[("TERM_PROGRAM", "Apple_Terminal")]), true), Term::Modified);
        assert_eq!(detect(env(&[]), true), Term::Modified);
        // VS Code 터미널은 스스로 연다
        assert_eq!(detect(env(&[("TERM_PROGRAM", "vscode")]), true), Term::Off);
        // tmux 안이면 클릭할 때마다 바깥 터미널을 묻는다
        assert_eq!(detect(env(&[("TERM_PROGRAM", "tmux"), ("TMUX", "/tmp/x,1,0")]), true), Term::Tmux);
        assert_eq!(detect(env(&[("TERM_PROGRAM", "ghostty"), ("TMUX", "/tmp/x,1,0")]), true), Term::Tmux, "TMUX가 있으면 tmux 안");
    }

    #[test]
    fn tmux_client_terminal() {
        assert_eq!(tmux_outer("xterm-ghostty", "ghostty 1.4.0", true), Term::Plain);
        assert_eq!(tmux_outer("xterm-256color", "ghostty 1.4.0", true), Term::Plain, "TERM을 바꿔도 XTVERSION 답으로");
        assert_eq!(tmux_outer("xterm-256color", "xterm.js(5.5.0)", true), Term::Off);
        assert_eq!(tmux_outer("xterm-256color", "", true), Term::Modified);
        assert_eq!(tmux_outer("xterm-ghostty", "", false), Term::Modified);
    }

    #[test]
    fn which_clicks_open() {
        let (none, ctrl, alt, shift) = (KeyModifiers::NONE, KeyModifiers::CONTROL, KeyModifiers::ALT, KeyModifiers::SHIFT);
        assert!(opens(Term::Plain, none) && opens(Term::Plain, ctrl));
        assert!(!opens(Term::Modified, none) && !opens(Term::Modified, shift));
        assert!(opens(Term::Modified, ctrl) && opens(Term::Modified, alt) && opens(Term::Modified, ctrl | shift));
        assert!(!opens(Term::Off, ctrl) && !opens(Term::Off, none));
    }
}
