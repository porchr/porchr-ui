//! 키 → 동작 (내장 키맵). 동작마다 이름이 있어서 Lua 플러그인(porchr-nvim)이 키를 다시 묶는다 (ADR-0007).
//! 플러그인이 없거나 고장 나면 이 키맵으로 돈다 (ADR-0011).
//! 키 제약: F키를 쓰지 않는다. Option+숫자는 AeroSpace가 쓴다. Ctrl+C는 입력 지우기일 뿐 중단이 아니다 (불만 ④).
//! 사용자 tmux가 prefix 없이 잡는 키(Ctrl+h/j/k/l, Ctrl+\, Ctrl+Shift+h/l/c)와 prefix(Ctrl+B)는 쓰지 않는다 (ADR-0015).
//! 입력창의 Ctrl+J(줄바꿈)는 사용자 tmux에서는 오지 않지만 Alt+Enter·Shift+Enter가 있다.
//! 답 창(권한 요청·질문)의 키는 ask.rs가 플러그인 키맵보다 먼저 받는다. 여기 `Focus::Permission`은 답 창이 쓰지 않은 키다.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Input,
    Transcript,
    Permission,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Submit,
    Newline,
    ClearInput,
    Backspace,
    DeleteWordBack,
    Delete,
    Left,
    Right,
    Home,
    End,
    Up,
    Down,
    FocusNext,
    FocusPrev,
    FocusInput,
    BlockNext,
    BlockPrev,
    BlockFirst,
    BlockLast,
    BlockPageUp,
    BlockPageDown,
    BlockToggle,
    PermissionAllow,
    PermissionDeny,
    AskFocus,
    SessionPick,
    SideToggle,
    SessionNextWaiting,
    Cancel,
    NewSession,
    Reconnect,
    Quit,
}

impl Action {
    pub const ALL: [Action; 32] = [
        Action::Submit,
        Action::Newline,
        Action::ClearInput,
        Action::Backspace,
        Action::DeleteWordBack,
        Action::Delete,
        Action::Left,
        Action::Right,
        Action::Home,
        Action::End,
        Action::Up,
        Action::Down,
        Action::FocusNext,
        Action::FocusPrev,
        Action::FocusInput,
        Action::BlockNext,
        Action::BlockPrev,
        Action::BlockFirst,
        Action::BlockLast,
        Action::BlockPageUp,
        Action::BlockPageDown,
        Action::BlockToggle,
        Action::PermissionAllow,
        Action::PermissionDeny,
        Action::AskFocus,
        Action::SessionPick,
        Action::SideToggle,
        Action::SessionNextWaiting,
        Action::Cancel,
        Action::NewSession,
        Action::Reconnect,
        Action::Quit,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Action::Submit => "prompt.submit",
            Action::Newline => "input.newline",
            Action::ClearInput => "input.clear",
            Action::Backspace => "input.backspace",
            Action::DeleteWordBack => "input.delete_word",
            Action::Delete => "input.delete",
            Action::Left => "input.left",
            Action::Right => "input.right",
            Action::Home => "input.home",
            Action::End => "input.end",
            Action::Up => "input.up",
            Action::Down => "input.down",
            Action::FocusNext => "focus.next",
            Action::FocusPrev => "focus.prev",
            Action::FocusInput => "focus.input",
            Action::BlockNext => "block.next",
            Action::BlockPrev => "block.prev",
            Action::BlockFirst => "block.first",
            Action::BlockLast => "block.last",
            Action::BlockPageUp => "block.page_up",
            Action::BlockPageDown => "block.page_down",
            Action::BlockToggle => "block.toggle",
            Action::PermissionAllow => "permission.allow",
            Action::PermissionDeny => "permission.deny",
            Action::AskFocus => "ask.focus",
            Action::SessionPick => "session.pick",
            Action::SideToggle => "side.toggle",
            Action::SessionNextWaiting => "session.next_waiting",
            Action::Cancel => "agent.cancel",
            Action::NewSession => "session.new",
            Action::Reconnect => "core.reconnect",
            Action::Quit => "quit",
        }
    }

    pub fn from_name(name: &str) -> Option<Action> {
        Self::ALL.iter().copied().find(|a| a.name() == name)
    }

    /// 바닥 줄 안내에 쓰는 짧은 이름
    pub fn label(self) -> &'static str {
        match self {
            Action::Submit => "보내기",
            Action::Newline => "줄바꿈",
            Action::ClearInput => "입력 지우기",
            Action::Backspace => "지우기",
            Action::DeleteWordBack => "단어 지우기",
            Action::Delete => "뒤 글자 지우기",
            Action::Left => "왼쪽",
            Action::Right => "오른쪽",
            Action::Home => "줄 처음",
            Action::End => "줄 끝",
            Action::Up => "윗줄",
            Action::Down => "아랫줄",
            Action::FocusNext => "다음 영역",
            Action::FocusPrev => "이전 영역",
            Action::FocusInput => "입력창",
            Action::BlockNext => "아래 블록",
            Action::BlockPrev => "위 블록",
            Action::BlockFirst => "처음",
            Action::BlockLast => "끝",
            Action::BlockPageUp => "위로 5",
            Action::BlockPageDown => "아래로 5",
            Action::BlockToggle => "펼치기/접기",
            Action::PermissionAllow => "허용",
            Action::PermissionDeny => "거절",
            Action::AskFocus => "답 창으로",
            Action::SessionPick => "세션 고르기",
            Action::SideToggle => "곁 창",
            Action::SessionNextWaiting => "답 대기 세션으로",
            Action::Cancel => "턴 멈추기",
            Action::NewSession => "새 세션",
            Action::Reconnect => "다시 붙기",
            Action::Quit => "나가기",
        }
    }
}

pub enum KeyResult {
    Action(Action),
    /// 입력창에 들어갈 글자
    Char(char),
    None,
}

pub fn default_key(focus: Focus, key: &KeyEvent) -> KeyResult {
    use KeyCode as K;
    use KeyResult::Action as A;
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    // 어디서나
    match key.code {
        K::Char('q') if ctrl => return A(Action::Quit),
        K::Char('x') if ctrl => return A(Action::Cancel),
        K::Char('n') if ctrl => return A(Action::NewSession),
        K::Char('r') if ctrl => return A(Action::Reconnect),
        K::Char('o') if ctrl => return A(Action::SessionPick),
        K::Char('t') if ctrl => return A(Action::SideToggle),
        K::Char('g') if ctrl => return A(Action::SessionNextWaiting),
        K::Char('c') if ctrl => return A(Action::ClearInput),
        K::Tab => return A(Action::FocusNext),
        K::BackTab => return A(Action::FocusPrev),
        _ => {}
    }
    match focus {
        Focus::Input => match key.code {
            K::Enter if alt || shift => A(Action::Newline),
            K::Char('j') if ctrl => A(Action::Newline),
            K::Enter => A(Action::Submit),
            K::Backspace if alt => A(Action::DeleteWordBack),
            K::Char('w') if ctrl => A(Action::DeleteWordBack),
            K::Backspace => A(Action::Backspace),
            K::Delete => A(Action::Delete),
            K::Left => A(Action::Left),
            K::Right => A(Action::Right),
            K::Home => A(Action::Home),
            K::Char('a') if ctrl => A(Action::Home),
            K::End => A(Action::End),
            K::Char('e') if ctrl => A(Action::End),
            K::Up => A(Action::Up),
            K::Down => A(Action::Down),
            K::Char(c) if !ctrl && !alt => KeyResult::Char(c),
            _ => KeyResult::None,
        },
        Focus::Transcript => match key.code {
            K::Up => A(Action::BlockPrev),
            K::Down => A(Action::BlockNext),
            K::Home => A(Action::BlockFirst),
            K::End => A(Action::BlockLast),
            K::PageUp => A(Action::BlockPageUp),
            K::PageDown => A(Action::BlockPageDown),
            K::Enter | K::Char(' ') => A(Action::BlockToggle),
            K::Esc => A(Action::FocusInput),
            _ => KeyResult::None,
        },
        // 답 창이 쓰지 않은 키. 글자는 무시한다 (실수로 답하지 않게, y/n·ㅛ/ㅜ도 답이 아니다)
        Focus::Permission => KeyResult::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_roundtrip() {
        for a in Action::ALL {
            assert_eq!(Action::from_name(a.name()), Some(a));
        }
    }
}
