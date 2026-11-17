//! 시험용 임시 폴더. 시험이 지나면 지우고, 실패하면(패닉) 남긴다: 무엇이 있었는지 볼 수 있게.
//! 지우지 않고 두면 프로세스마다 폴더가 쌓여 디스크가 찬다 (한 번 그렇게 멈췄다)

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// `<temp>/porchr-<tag>-<pid>-<n>` (실제 경로로 푼 것). 시험은 여러 스레드에서 같이 돌아서 부를 때마다 다른 폴더다
pub struct TestDir(PathBuf);

impl TestDir {
    pub fn new(tag: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("porchr-{tag}-{}-{n}", std::process::id()));
        // 같은 pid의 옛 실행이 남긴 것
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        // macOS의 임시 폴더(/var/folders/…)는 /private 아래의 링크다
        Self(std::fs::canonicalize(&dir).unwrap_or(dir))
    }
}

impl std::ops::Deref for TestDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removed_after_pass_kept_after_panic() {
        let d = TestDir::new("testdir");
        std::fs::write(d.join("a"), "x").unwrap();
        let p = d.to_path_buf();
        let other = TestDir::new("testdir");
        assert_ne!(p, *other, "부를 때마다 다른 폴더");
        drop(d);
        assert!(!p.exists(), "지나면 지운다");

        // 실패한 시험: 풀리는 동안 놓는다
        let d = TestDir::new("testdir");
        let kept = d.to_path_buf();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _d = d;
            panic!("일부러 낸 실패");
        }));
        assert!(r.is_err());
        assert!(kept.is_dir(), "실패하면 남긴다");
        std::fs::remove_dir_all(&kept).unwrap();
    }
}
