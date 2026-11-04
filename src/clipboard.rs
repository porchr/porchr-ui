//! 시스템 클립보드 (묶음 D, `ui-overhaul.md` 5장 R7). LazyVim의 `clipboard=unnamedplus`처럼 y d c x가 넣고 p가 꺼낸다.
//! 플러그인이 `porchr.opt.clipboard = "unnamedplus"`로 켠다 (porchr-nvim은 켠다).
//!
//! - 이 컴퓨터에서 돌면 `pbcopy`·`pbpaste`(macOS)를 쓴다. 터미널·tmux 설정과 상관없이 늘 된다
//! - SSH로 붙었거나 `pbcopy`가 없으면 OSC 52로 터미널(Ghostty)에 넣는다. tmux 안이면 passthrough로 싼다 (OSC 9 알림과 같은 길,
//!   tmux `allow-passthrough`가 켜져 있어야 한다)
//! - OSC 52로는 읽지 않는다 (터미널이 묻거나 막는다). 그때 `p`는 porchr 안 레지스터를 붙인다
//! - 시험(`tests/ui_tmux.sh`)은 `PORCHR_UI_CLIPBOARD=off`로 끈다 (사용자 클립보드를 덮지 않게)

use std::io::Write;
use std::process::{Command, Stdio};

fn disabled() -> bool {
    std::env::var("PORCHR_UI_CLIPBOARD").is_ok_and(|v| v == "off")
}

fn remote() -> bool {
    std::env::var_os("SSH_TTY").is_some() || std::env::var_os("SSH_CONNECTION").is_some()
}

/// 클립보드에 넣는다 (실패해도 조용히 넘어간다)
pub fn copy(text: &str) {
    if disabled() {
        return;
    }
    if !remote() && pbcopy(text) {
        return;
    }
    let seq = osc52(text, std::env::var_os("TMUX").is_some());
    let mut out = std::io::stdout();
    let _ = out.write_all(seq.as_bytes());
    let _ = out.flush();
}

/// 클립보드에서 읽는다 (이 컴퓨터에서 돌 때만)
pub fn read() -> Option<String> {
    if disabled() || remote() {
        return None;
    }
    let out = Command::new("pbpaste").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn pbcopy(text: &str) -> bool {
    let Ok(mut child) = Command::new("pbcopy").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
        return false;
    };
    let wrote = child.stdin.take().is_some_and(|mut i| i.write_all(text.as_bytes()).is_ok());
    child.wait().is_ok_and(|s| s.success()) && wrote
}

/// OSC 52 (클립보드에 넣기). tmux 안이면 passthrough로 싼다
pub fn osc52(text: &str, tmux: bool) -> String {
    let osc = format!("\x1b]52;c;{}\x07", base64(text.as_bytes()));
    if tmux {
        return format!("\x1bPtmux;{}\x1b\\", osc.replace('\x1b', "\x1b\x1b"));
    }
    osc
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_osc52() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64("한".as_bytes()), "7ZWc");
        assert_eq!(osc52("foo", false), "\x1b]52;c;Zm9v\x07");
        assert_eq!(osc52("foo", true), "\x1bPtmux;\x1b\x1b]52;c;Zm9v\x07\x1b\\");
    }
}
