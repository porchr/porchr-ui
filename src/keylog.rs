//! 키 기록 (진단용): `PORCHR_UI_KEYLOG=<파일>`을 주면 터미널에서 받은 이벤트를 그 파일 끝에 한 줄씩 적는다.
//! 한글 입력 상태의 Ctrl+N이 어떤 키로 오는지처럼, 터미널·IME·tmux를 거쳐 온 키의 모양을 볼 때 쓴다.
//! 친 글자가 그대로 남으니 진단할 때만 켠다

use std::fmt::Debug;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct KeyLog {
    file: Option<File>,
}

impl KeyLog {
    /// 환경 변수가 없으면 아무것도 적지 않는다. 파일을 열지 못하면 까닭을 돌려준다 (UI는 그대로 돈다)
    pub fn from_env() -> (Self, Option<String>) {
        let Some(path) = std::env::var_os("PORCHR_UI_KEYLOG") else {
            return (Self { file: None }, None);
        };
        match OpenOptions::new().create(true).append(true).open(&path) {
            Ok(file) => (Self { file: Some(file) }, None),
            Err(e) => (Self { file: None }, Some(t!("keylog.open_failed", path = path.to_string_lossy(), error = e).into_owned())),
        }
    }

    pub fn on(&self) -> bool {
        self.file.is_some()
    }

    /// 한 줄: 유닉스 시각(ms) + 글
    pub fn line(&mut self, text: &str) {
        if let Some(f) = self.file.as_mut() {
            let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let _ = writeln!(f, "{ms} {text}");
        }
    }

    /// 터미널 이벤트 하나와 그때의 포커스
    pub fn event(&mut self, ev: &impl Debug, focus: &impl Debug) {
        if self.on() {
            self.line(&format!("focus={focus:?} {ev:?}"));
        }
    }
}
