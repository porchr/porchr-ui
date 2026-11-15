//! 머리줄의 브랜치 (로드맵 U-c): 세션 폴더의 git 브랜치와 고친 것이 있는지(`*`)를 읽기만 한다 (사용자 Claude Code 상태줄과 같은 방법).
//! 에이전트 CLI는 브랜치를 알리지 않는다 (Claude Code `vcs_state_changed`에는 브랜치가 없다). 잠금을 잡지 않게
//! `--no-optional-locks`. 느릴 수 있어서 뒤에서 부른다 (app.rs)

use std::path::Path;
use std::process::{Command, Stdio};

fn git(cwd: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .arg("--no-optional-locks")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

/// 브랜치 이름(떨어진 HEAD면 짧은 커밋), 고친 것이 있으면 뒤에 `*`. git 저장소가 아니거나 git이 없으면 None
pub fn branch(cwd: &Path) -> Option<String> {
    git(cwd, &["rev-parse", "--is-inside-work-tree"]).filter(|s| s == "true")?;
    let name = git(cwd, &["symbolic-ref", "--short", "HEAD"]).filter(|s| !s.is_empty()).or_else(|| git(cwd, &["rev-parse", "--short", "HEAD"]))?;
    let dirty = git(cwd, &["status", "--porcelain"]).is_some_and(|s| !s.is_empty());
    Some(if dirty { format!("{name}*") } else { name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_dirty_mark_and_not_a_repo() {
        let dir = std::env::temp_dir().join(format!("porchr-ui-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(branch(&dir), None, "저장소가 아니다");
        let run = |args: &[&str]| assert!(Command::new("git").arg("-C").arg(&dir).args(args).output().unwrap().status.success(), "{args:?}");
        run(&["init", "-q", "-b", "work"]);
        run(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "a"]);
        assert_eq!(branch(&dir).as_deref(), Some("work"));
        std::fs::write(dir.join("f"), "x").unwrap();
        assert_eq!(branch(&dir).as_deref(), Some("work*"), "고친 것(추적하지 않는 파일도)이 있으면 *");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
