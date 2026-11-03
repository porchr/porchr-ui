//! 떠 있는 창의 내용 (그리기는 view.rs):
//! - 목록 창: 키맵 목록(`keymap.list`), 지난 알림(`notify.history`). 고르기 창과 같은 모양이고 글로 거른다
//! - which-key 창: 여러 키 묶음의 앞 키(leader 등)를 누르고 `timeoutlen`이 지나면 다음에 누를 수 있는 키를 보여 준다 (plugin.rs가 채운다)
//! - 확인 창: 되돌리기 어려운 일(세션 지우기) 앞에서 묻는다. `y`·Enter 예, `n`·Esc·`q` 아니오 (`ui-overhaul.md` 12장 4번)

use crate::sessions::{Picker, PickerOutcome};
use crate::state::Effect;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// 확인 창
#[derive(Debug, Clone, PartialEq)]
pub struct Confirm {
    pub title: String,
    pub lines: Vec<String>,
    /// 예를 고르면 할 일
    pub yes: Vec<Effect>,
}

#[derive(Debug, PartialEq)]
pub enum ConfirmOutcome {
    Yes,
    No,
    /// 다른 키: 창은 그대로 (모든 키를 먼저 받는다)
    Wait,
}

impl Confirm {
    /// 한글 상태의 ㅛ·ㅜ도 y·n으로 받는다
    pub fn key(key: &KeyEvent) -> ConfirmOutcome {
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return ConfirmOutcome::Wait;
        }
        match key.code {
            KeyCode::Enter | KeyCode::Char('y' | 'Y' | 'ㅛ') => ConfirmOutcome::Yes,
            KeyCode::Esc | KeyCode::Char('n' | 'N' | 'ㅜ' | 'q' | 'ㅂ') => ConfirmOutcome::No,
            _ => ConfirmOutcome::Wait,
        }
    }
}

/// 목록 창의 한 줄. 마지막 칸은 폭이 모자라면 다음 줄로 감싼다
#[derive(Debug, Clone, PartialEq)]
pub struct ListRow {
    pub cells: Vec<String>,
}

impl ListRow {
    pub fn new(cells: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self { cells: cells.into_iter().map(Into::into).collect() }
    }
}

#[derive(Debug)]
pub struct ListView {
    pub title: String,
    pub rows: Vec<ListRow>,
    /// 거르기 글과 커서 (고르기 창과 같은 키)
    pub picker: Picker,
    /// 맨 위에 보이는 줄 (view가 커서가 보이게 고친다)
    pub top: usize,
    /// 줄이 없을 때 보이는 말
    pub empty: String,
}

impl ListView {
    pub fn new(title: impl Into<String>, rows: Vec<ListRow>, empty: impl Into<String>) -> Self {
        Self { title: title.into(), rows, picker: Picker::default(), top: 0, empty: empty.into() }
    }

    /// 걸러진 줄: 칸 중 하나에 거르는 글이 들어 있다 (대소문자 무시)
    pub fn visible(&self) -> Vec<&ListRow> {
        let f = self.picker.filter.text().trim().to_lowercase();
        self.rows.iter().filter(|r| f.is_empty() || r.cells.join(" ").to_lowercase().contains(&f)).collect()
    }

    /// 키 하나. 닫아야 하면 true (Esc, Enter)
    pub fn key(&mut self, key: &KeyEvent) -> bool {
        let n = self.visible().len();
        let before = self.picker.filter.text().to_string();
        let out = self.picker.key(key, n);
        if self.picker.filter.text() != before {
            self.top = 0;
        }
        matches!(out, PickerOutcome::Close | PickerOutcome::Select(_))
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

    #[test]
    fn list_filters_and_closes() {
        let mut l = ListView::new("키맵", vec![ListRow::new(["NORMAL", "Space qq", "나가기"]), ListRow::new(["NORMAL", "j", "아래 블록"])], "없음");
        let k = |c| KeyEvent::new(c, KeyModifiers::NONE);
        assert_eq!(l.visible().len(), 2);
        for c in "나가".chars() {
            assert!(!l.key(&k(KeyCode::Char(c))));
        }
        assert_eq!(l.visible().len(), 1);
        assert_eq!(l.visible()[0].cells[1], "Space qq");
        assert!(l.key(&k(KeyCode::Esc)), "Esc로 닫는다");
        assert!(l.key(&k(KeyCode::Enter)), "Enter도 닫는다");
    }
}
