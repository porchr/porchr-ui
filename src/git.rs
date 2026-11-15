//! 머리줄의 브랜치 (로드맵 U-c): 세션 폴더의 git 브랜치와 고친 것이 있는지(`*`)를 읽기만 한다 (사용자 Claude Code 상태줄과 같은 방법).
//! 에이전트 CLI는 브랜치를 알리지 않는다 (Claude Code `vcs_state_changed`에는 브랜치가 없다). 잠금을 잡지 않게
//! `--no-optional-locks`. 느릴 수 있어서 뒤에서 부른다 (app.rs)
//!
//! - porchr-ui를 띄운 환경의 `GIT_DIR` 같은 저장소 변수는 물려주지 않는다: 있으면 모든 폴더가 그 저장소로 읽힌다 (검토 R4)
//! - 명령 하나가 [`TIMEOUT`]을 넘으면 끈다 (네트워크 파일 시스템·fsmonitor 훅에서 멈춰도 다음 읽기가 막히지 않게, 검토 R3)

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// 명령 하나를 기다리는 시간
pub const TIMEOUT: Duration = Duration::from_secs(3);

/// 물려주지 않는 저장소 변수 (git이 `-C` 폴더 대신 이것을 따른다)
pub const REPO_ENV: &[&str] = &["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_NAMESPACE", "GIT_PREFIX"];

fn git(cwd: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(cwd).arg("--no-optional-locks").args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    for v in REPO_ENV {
        cmd.env_remove(v);
    }
    let mut child = cmd.spawn().ok()?;
    // 글은 따로 읽는다 (많이 내면 파이프가 차서 끝나지 않는다)
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        buf
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if started.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let buf = reader.join().unwrap_or_default();
    status.filter(|s| s.success()).map(|_| String::from_utf8_lossy(&buf).trim_end().to_string())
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
        // 시험이 사용자의 git 설정(서명, 훅)과 환경의 저장소 변수에 기대지 않게
        let run = |args: &[&str]| {
            let mut c = Command::new("git");
            c.arg("-C").arg(&dir).args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", "-c", "user.name=t", "-c", "user.email=t@t"]).args(args);
            for v in REPO_ENV {
                c.env_remove(v);
            }
            assert!(c.output().unwrap().status.success(), "{args:?}");
        };
        // 임시 폴더가 다른 저장소 안이면 "저장소가 아니다"는 볼 수 없다
        if git(dir.parent().unwrap(), &["rev-parse", "--is-inside-work-tree"]).is_none() {
            assert_eq!(branch(&dir), None, "저장소가 아니다");
        }
        run(&["init", "-q", "-b", "work"]);
        run(&["commit", "-q", "--allow-empty", "-m", "a"]);
        assert_eq!(branch(&dir).as_deref(), Some("work"));
        std::fs::write(dir.join("f"), "x").unwrap();
        assert_eq!(branch(&dir).as_deref(), Some("work*"), "고친 것(추적하지 않는 파일도)이 있으면 *");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
