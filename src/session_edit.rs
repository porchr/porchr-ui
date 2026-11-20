//! 세션 이름 바꾸기 창 (로드맵 U-a: 트리 `r`·`session.rename`).
//!
//! 이름은 코어가 가진다 (`session.rename`, 사용자가 정한 이름은 자동 이름보다 늘 이긴다). 이 창은 한 줄을 받아 보낼 뿐이고,
//! 바뀐 이름은 `sessions.changed`로 트리·머리줄에 돌아온다. 세션 정보 창(`session.info`)은 화면 플러그인 (로드맵 UP-6b2)

use crate::input::TextInput;
use porchr_proto::{SessionInfo, TitleSource};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// 이름 바꾸기 창: 한 줄 입력
#[derive(Debug)]
pub struct RenameEdit {
    pub session_id: String,
    pub input: TextInput,
    /// 창을 열 때 보이던 이름 (그대로 Enter면 아무것도 안 한다)
    before: String,
    /// 그 이름이 사용자가 정한 것인가 (아니면 비우고 Enter도 아무것도 안 한다: 이미 자동 이름)
    user: bool,
}

/// 이름 바꾸기 창에서 키 하나의 결과
#[derive(Debug, PartialEq)]
pub enum RenameOut {
    Handled,
    Close,
    /// 이 이름으로 바꾼다 (None이면 자동 이름으로 되돌린다)
    Submit(Option<String>),
}

impl RenameEdit {
    pub fn new(info: &SessionInfo) -> Self {
        let before = info.title.clone().unwrap_or_default();
        let mut input = TextInput::default();
        input.set_text(&before);
        Self { session_id: info.session_id.clone(), input, before, user: info.title_source == Some(TitleSource::User) }
    }

    pub fn key(&mut self, key: &KeyEvent) -> RenameOut {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let input = &mut self.input;
        match key.code {
            KeyCode::Esc => return RenameOut::Close,
            KeyCode::Char('c') if ctrl => return RenameOut::Close,
            KeyCode::Enter => return self.submit(),
            KeyCode::Backspace if alt => input.delete_word_back(),
            KeyCode::Char('w') if ctrl => input.delete_word_back(),
            KeyCode::Char('u') if ctrl => input.delete_to_start(),
            KeyCode::Backspace => input.backspace(),
            KeyCode::Char('h') if ctrl => input.backspace(),
            KeyCode::Delete => input.delete(),
            KeyCode::Left => input.left(),
            KeyCode::Right => input.right(),
            KeyCode::Home => input.home(),
            KeyCode::Char('a') if ctrl => input.home(),
            KeyCode::End => input.end(),
            KeyCode::Char('e') if ctrl => input.end(),
            KeyCode::Char(c) if !ctrl && !alt => input.insert_char(c),
            _ => {}
        }
        RenameOut::Handled
    }

    /// 붙여 넣기: 줄바꿈은 공백으로 (이름은 한 줄)
    pub fn paste(&mut self, text: &str) {
        self.input.insert_str(&text.replace(['\r', '\n'], " "));
    }

    fn submit(&self) -> RenameOut {
        let t = self.input.text().trim();
        if t.is_empty() {
            return if self.user { RenameOut::Submit(None) } else { RenameOut::Close };
        }
        if t == self.before.trim() {
            return RenameOut::Close;
        }
        RenameOut::Submit(Some(t.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::tests::info;
    use porchr_proto::SessionState;

    fn k(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn rename_submits_only_a_change_and_empty_reverts_a_user_name() {
        let mut i = info("aaaa1111", SessionState::Idle, 1, 1);
        i.title = Some("첫 질문".into());
        i.title_source = Some(TitleSource::Prompt);
        let mut e = RenameEdit::new(&i);
        assert_eq!(e.input.text(), "첫 질문", "지금 이름으로 연다");
        assert_eq!(e.key(&k(KeyCode::Enter)), RenameOut::Close, "그대로면 아무것도 안 한다");
        e.input.set_text("  ");
        assert_eq!(e.key(&k(KeyCode::Enter)), RenameOut::Close, "자동 이름을 비우면 이미 자동 이름");
        e.input.set_text("");
        for c in "새 이름".chars() {
            e.key(&k(KeyCode::Char(c)));
        }
        e.paste("\n붙임");
        assert_eq!(e.key(&k(KeyCode::Enter)), RenameOut::Submit(Some("새 이름 붙임".into())), "줄바꿈은 공백");
        i.title_source = Some(TitleSource::User);
        let mut e = RenameEdit::new(&i);
        e.input.set_text("");
        assert_eq!(e.key(&k(KeyCode::Enter)), RenameOut::Submit(None), "사용자 이름을 비우면 자동 이름으로");
        assert_eq!(e.key(&k(KeyCode::Esc)), RenameOut::Close);
    }
}
