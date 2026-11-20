//! 떠 있는 창의 내용 (그리기는 view.rs):
//! - which-key 창: 여러 키 묶음의 앞 키(leader 등)를 누르고 `timeoutlen`이 지나면 다음에 누를 수 있는 키 (plugin.rs가 채운다,
//!   그리기는 화면 플러그인: pickers_api.rs)
//! - 확인 창: 되돌리기 어려운 일(세션 지우기) 앞에서 묻는다. `y`·Enter 예, `n`·Esc·`q` 아니오. 그리기는 화면 플러그인(이름이 confirm인
//!   Lua 창, confirm_api.rs)이 맡고, 맡아 보이는 창이 없으면 엔진의 최소판 (view.rs)
//!
//! 목록 창(키맵 목록·지난 알림·테마 고르기·보드 가져오기·흐름 보기·세션 정보·구독 사용량)은 엔진에 없다 (로드맵 UP-6b2): 화면 플러그인이
//! `porchr.ui.select` 위에 그리고, 무엇이 있나는 lists_api.rs가 읽어 준다

use crate::state::Effect;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// 확인 창
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Confirm {
    /// 띄울 때 엔진이 붙이는 번호 (`porchr.confirm.get().id`, 로드맵 UP-6a2): 맡기·답이 지금 확인 창 것인지 가린다. 0이면 아직 띄우지 않았다
    pub id: u64,
    /// 어떤 확인 창인가: "delete" | "board_item" | "board_section" | "flow_handoff" | "adopt_open" | "prompt_open"
    pub kind: &'static str,
    pub title: String,
    pub lines: Vec<String>,
    /// 예를 고르면 할 일
    pub yes: Vec<Effect>,
    /// 둘째 갈래 (`m`·`ㅡ`): sub가 딸린 main을 지울 때 "main만" (로드맵 P4-1). 있으면 안내 줄도 셋
    pub alt: Option<Vec<Effect>>,
    /// 둘째 갈래의 키 (없으면 `m`·`M`·`ㅡ`). 충돌 창의 fork는 `f`·`F`·`ㄹ` (로드맵 U-d2)
    pub alt_keys: Option<&'static [char]>,
    /// 아래 안내 줄 (없으면 지우기 확인의 `y·Enter 지우기 · n·Esc 그만두기`)
    pub hint: Option<String>,
    /// 이 창을 연 플러그인 동작의 콜백 (`porchr.action("session.delete", {ids}, fn)`): 답한 뒤 부른다
    /// (ok = 예·둘째 갈래를 골랐다, 값 = "all" | "main_only", 로드맵 UP-3 트리가 고르기를 끝낸다)
    pub cb: Option<u64>,
    /// 예·둘째 갈래의 할 일이 콜백을 싣는다 (이어받기 충돌 창: 다시 한 이어받기의 답이 콜백으로, 로드맵 UP-6c2). 그러면 예·둘째 갈래에서는
    /// 콜백을 부르지 않고, 아니오·닫힘에서만 "하지 않았다"로
    pub cb_in_effects: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConfirmOutcome {
    Yes,
    /// 둘째 갈래 (`alt`가 있을 때만)
    Alt,
    No,
    /// 다른 키: 창은 그대로 (모든 키를 먼저 받는다)
    Wait,
}

/// 둘째 갈래 키: 지우기의 main만 (기본), 충돌 창의 fork (한글 상태 자모도)
pub const ALT_MAIN_ONLY: &[char] = &['m', 'M', 'ㅡ'];
pub const ALT_FORK: &[char] = &['f', 'F', 'ㄹ'];

impl Confirm {
    /// 한글 상태의 ㅛ·ㅜ·ㅡ도 y·n·m으로 받는다
    pub fn key(&self, key: &KeyEvent) -> ConfirmOutcome {
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return ConfirmOutcome::Wait;
        }
        match key.code {
            KeyCode::Enter | KeyCode::Char('y' | 'Y' | 'ㅛ') => ConfirmOutcome::Yes,
            KeyCode::Char(c) if self.alt.is_some() && self.alt_keys.unwrap_or(ALT_MAIN_ONLY).contains(&c) => ConfirmOutcome::Alt,
            KeyCode::Esc | KeyCode::Char('n' | 'N' | 'ㅜ' | 'q' | 'ㅂ') => ConfirmOutcome::No,
            _ => ConfirmOutcome::Wait,
        }
    }
}

/// which-key 창의 한 줄
#[derive(Debug, Clone, PartialEq)]
pub struct WhichEntry {
    /// 다음에 누를 키 ("q", "Ctrl+d")
    pub key: String,
    /// 설명, 묶음이면 묶음 이름
    pub label: String,
    /// 더 눌러야 하는 묶음인가 (`+나가기`처럼 보인다)
    pub group: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WhichKey {
    /// 지금까지 누른 키 ("Space", "Space a")
    pub prefix: String,
    pub entries: Vec<WhichEntry>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};

    /// 둘째 갈래 키는 고를 수 있다 (충돌 창의 f fork, 로드맵 U-d2). 기본은 m (지우기의 main만)
    #[test]
    fn confirm_alt_keys() {
        let k = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        let mut c = Confirm { alt: Some(vec![]), ..Default::default() };
        assert_eq!((c.key(&k('m')), c.key(&k('ㅡ')), c.key(&k('f'))), (ConfirmOutcome::Alt, ConfirmOutcome::Alt, ConfirmOutcome::Wait));
        c.alt_keys = Some(ALT_FORK);
        assert_eq!((c.key(&k('f')), c.key(&k('ㄹ')), c.key(&k('m'))), (ConfirmOutcome::Alt, ConfirmOutcome::Alt, ConfirmOutcome::Wait));
        assert_eq!(c.key(&k('y')), ConfirmOutcome::Yes);
        c.alt = None;
        assert_eq!(c.key(&k('f')), ConfirmOutcome::Wait, "둘째 갈래가 없으면 그 키도 없다");
    }
}
