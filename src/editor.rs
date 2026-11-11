//! `$EDITOR` 탈출구 (묶음 D-3, `ui-overhaul.md` 5장 R7·15장): 입력창 글을 바깥 에디터로 편집한다 (Claude Code의 Ctrl+G).
//! 화면을 에디터에게 넘겨주고(main.rs), 끝나면 고친 글로 입력창을 바꾼다. 보내지는 않는다.
//!
//! - 에디터: `$VISUAL` → `$EDITOR` → `nvim`(있으면) → `vi`. 값에 인자가 있어도 된다 (`code -w`): `sh -c`로 띄운다
//! - 임시 파일은 `.md`라서 nvim이 Markdown으로 연다. 끝나면 지운다
//! - 에디터가 0으로 끝나면 바꾸고, 아니면(`:cq`) 그대로 둔다

use std::path::{Path, PathBuf};

/// 띄울 에디터 명령 (셸이 읽는 글)
pub fn command() -> String {
    for k in ["VISUAL", "EDITOR"] {
        if let Some(v) = std::env::var(k).ok().filter(|v| !v.trim().is_empty()) {
            return v;
        }
    }
    if in_path("nvim") {
        "nvim".into()
    } else {
        "vi".into()
    }
}

fn in_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

/// 임시 파일 자리: 시스템 임시 폴더 (ADR-0008: 실행 중 파일은 `~/.config` 밖)
pub fn temp_path(session_id: &str) -> PathBuf {
    let short: String = session_id.chars().take(8).collect();
    std::env::temp_dir().join(format!("porchr-prompt-{short}-{}.md", std::process::id()))
}

/// `sh -c '<에디터> "$1"' porchr-editor <파일>`
pub fn shell_command(editor: &str, path: &Path) -> tokio::process::Command {
    let mut c = tokio::process::Command::new("sh");
    c.arg("-c").arg(format!("{editor} \"$1\"")).arg("porchr-editor").arg(path);
    c
}

/// 에디터가 남긴 글: 끝 줄바꿈 하나는 뺀다 (에디터는 파일 끝에 줄바꿈을 붙인다)
pub fn finish(text: String) -> String {
    let t = text.replace("\r\n", "\n");
    t.strip_suffix('\n').map(str::to_string).unwrap_or(t)
}

/// 에디터가 0이 아닌 값으로 끝났을 때의 알림
pub fn failed(editor: &str, code: Option<i32>) -> String {
    match code {
        Some(127) => t!("editor.not_found", editor = editor).into(),
        Some(c) => t!("editor.exit_code", code = c, editor = editor).into(),
        None => t!("editor.signal", editor = editor).into(),
    }
}

/// 파일을 그대로 열었던 에디터가 0이 아닌 값으로 끝났을 때 (흐름의 보고 파일, 로드맵 P4-3b)
pub fn failed_file(editor: &str, code: Option<i32>) -> String {
    match code {
        Some(127) => t!("editor.not_found", editor = editor).into(),
        Some(c) => t!("editor.file_exit_code", code = c, editor = editor).into(),
        None => t!("editor.file_signal", editor = editor).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_newline_is_dropped_once() {
        assert_eq!(finish("a\nb\n".into()), "a\nb");
        assert_eq!(finish("a\n\n".into()), "a\n");
        assert_eq!(finish("a".into()), "a");
        assert_eq!(finish("a\r\n".into()), "a");
    }

    #[test]
    fn temp_file_is_markdown() {
        let p = temp_path("12345678-abcd");
        assert!(p.to_string_lossy().contains("porchr-prompt-12345678-"));
        assert_eq!(p.extension().and_then(|e| e.to_str()), Some("md"));
    }
}
