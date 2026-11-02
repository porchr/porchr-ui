//! 화면과 상관없는 UI 상태. 키를 받으면 상태를 바꾸고, 코어에 보낼 일(Effect)이 있으면 돌려준다.
//! 코어 호출은 app.rs가 한다. 그래서 이 파일은 코어 없이 시험할 수 있다.

use crate::input::TextInput;
use crate::keymap::{default_key, Action, Focus, KeyResult};
use crate::model::Transcript;
use porchr_proto::{Decision, RawEvent};
use ratatui::crossterm::event::KeyEvent;
use std::time::{Duration, Instant};

const NOTICE_TTL: Duration = Duration::from_secs(5);

/// 커서 모양 (플러그인 모드가 정한다: insert는 막대, normal은 블록)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorShape {
    #[default]
    Default,
    Bar,
    Block,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Prompt(String),
    /// 권한 요청에 답한다. 단계 0은 y/n이라 allow/deny만 보낸다 (고를 수 있는 답은 요청에 들어 있다)
    Respond { request_id: String, decision: Decision },
    Cancel,
    NewSession,
    /// 코어가 없으면 띄우고 다시 붙는다
    Reconnect,
    Quit,
}

/// 코어와 프로토콜 버전이 맞지 않을 때 (ADR-0012). 알리고 계속 돈다
#[derive(Debug, Clone, PartialEq)]
pub struct CompatWarning {
    /// 머리줄에 늘 보이는 짧은 표시
    pub tag: String,
    /// 붙을 때 알림으로 보여 주는 긴 말 (무엇을 올려야 하나)
    pub message: String,
}

pub struct UiState {
    pub session_id: String,
    pub cwd: String,
    /// porchr가 넘긴 권한 모드 (없으면 settings.json). 실제 모드는 transcript.status에 온다
    pub requested_mode: Option<String>,
    pub transcript: Transcript,
    pub input: TextInput,
    pub focus: Focus,
    pub selected: usize,
    /// 대화 창 맨 위 줄 (view가 정한다)
    pub scroll: usize,
    pub notice: Option<(String, Instant)>,
    pub connected: bool,
    pub compat: Option<CompatWarning>,
    /// 권한 창으로 옮기기 전의 영역. 답하고 나면 여기로 돌아간다
    prev_focus: Focus,
    /// 플러그인이 채운다: 모드 이름, 커서 모양, 상태줄, 바닥 줄 안내
    pub mode_label: Option<String>,
    pub cursor_shape: CursorShape,
    pub plugin_status: Option<String>,
    pub hints: Option<Vec<String>>,
}

impl UiState {
    pub fn new(session_id: String, cwd: String, requested_mode: Option<String>) -> Self {
        Self {
            session_id,
            cwd,
            requested_mode,
            transcript: Transcript::default(),
            input: TextInput::default(),
            focus: Focus::Input,
            selected: 0,
            scroll: 0,
            notice: None,
            connected: true,
            compat: None,
            prev_focus: Focus::Input,
            mode_label: None,
            cursor_shape: CursorShape::Default,
            plugin_status: None,
            hints: None,
        }
    }

    /// 이벤트 하나를 반영한다. 새 이벤트면 true (이미 본 seq면 false)
    pub fn apply_event(&mut self, ev: &RawEvent) -> bool {
        let had_pending = !self.transcript.pending.is_empty();
        if !self.transcript.apply(ev) {
            return false;
        }
        let has_pending = !self.transcript.pending.is_empty();
        // 권한 요청이 새로 오면, 입력창이 비어 있을 때만 그쪽으로 옮긴다. 쓰던 글자가 답(y/n)으로 새지 않게
        if !had_pending && has_pending && self.input.is_empty() && self.focus != Focus::Permission {
            self.prev_focus = self.focus;
            self.focus = Focus::Permission;
        }
        if !has_pending && self.focus == Focus::Permission {
            self.focus = self.prev_focus;
        }
        true
    }

    pub fn in_turn(&self) -> bool {
        self.transcript.status.state.map(|s| s.in_turn()).unwrap_or(false)
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.notice = Some((msg.into(), Instant::now()));
    }

    /// 시간이 지난 알림을 지운다
    pub fn tick(&mut self) {
        if self.notice.as_ref().is_some_and(|(_, t)| t.elapsed() > NOTICE_TTL) {
            self.notice = None;
        }
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> Option<Effect> {
        match default_key(self.focus, key) {
            KeyResult::Action(a) => self.handle(a),
            KeyResult::Char(c) => {
                self.input.insert_char(c);
                None
            }
            KeyResult::None => None,
        }
    }

    fn focus_order(&self) -> Vec<Focus> {
        let mut v = vec![Focus::Input, Focus::Transcript];
        if !self.transcript.pending.is_empty() {
            v.push(Focus::Permission);
        }
        v
    }

    pub fn set_focus(&mut self, f: Focus) {
        if f == Focus::Transcript && self.focus != Focus::Transcript {
            // 대화 창에 들어오면 마지막 블록부터
            self.selected = self.transcript.items.len().saturating_sub(1);
        }
        self.focus = f;
    }

    fn select(&mut self, i: isize) {
        let n = self.transcript.items.len();
        if n > 0 {
            self.selected = i.clamp(0, n as isize - 1) as usize;
        }
    }

    pub fn handle(&mut self, a: Action) -> Option<Effect> {
        let sel = self.selected as isize;
        match a {
            Action::Submit => {
                let text = self.input.text().trim();
                if text.is_empty() {
                    return None;
                }
                if self.in_turn() {
                    self.notify("턴이 도는 중이다. 끝난 뒤에 보낸다 (Ctrl+X로 멈출 수 있다)");
                    return None;
                }
                // 입력창은 코어가 받았을 때 비운다 (app.rs)
                return Some(Effect::Prompt(text.to_string()));
            }
            Action::Newline => self.input.insert_char('\n'),
            Action::ClearInput => self.input.clear(),
            Action::Backspace => self.input.backspace(),
            Action::DeleteWordBack => self.input.delete_word_back(),
            Action::Delete => self.input.delete(),
            Action::Left => self.input.left(),
            Action::Right => self.input.right(),
            Action::Home => self.input.home(),
            Action::End => self.input.end(),
            Action::Up => {
                self.input.up();
            }
            Action::Down => {
                self.input.down();
            }
            Action::FocusNext | Action::FocusPrev => {
                let order = self.focus_order();
                let i = order.iter().position(|f| *f == self.focus).unwrap_or(0);
                let next = if a == Action::FocusNext { (i + 1) % order.len() } else { (i + order.len() - 1) % order.len() };
                self.set_focus(order[next]);
            }
            Action::FocusInput => self.set_focus(Focus::Input),
            Action::BlockNext => self.select(sel + 1),
            Action::BlockPrev => self.select(sel - 1),
            Action::BlockFirst => self.select(0),
            Action::BlockLast => self.select(isize::MAX),
            Action::BlockPageUp => self.select(sel - 5),
            Action::BlockPageDown => self.select(sel + 5),
            Action::BlockToggle => {
                if let Some(item) = self.transcript.items.get_mut(self.selected) {
                    item.toggle();
                }
            }
            Action::PermissionAllow | Action::PermissionDeny => {
                let p = self.transcript.pending.first()?;
                let decision = if a == Action::PermissionAllow { Decision::Allow } else { Decision::Deny };
                return Some(Effect::Respond { request_id: p.request_id.clone(), decision });
            }
            Action::Cancel => return Some(Effect::Cancel),
            Action::NewSession => return Some(Effect::NewSession),
            Action::Reconnect => return Some(Effect::Reconnect),
            Action::Quit => return Some(Effect::Quit),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::fixture;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }
    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }
    fn typing(s: &mut UiState, text: &str) {
        for c in text.chars() {
            s.handle_key(&key(KeyCode::Char(c)));
        }
    }
    fn up_to_first_permission(s: &mut UiState) {
        for ev in fixture("permission") {
            let stop = ev.kind == "permission_request";
            s.apply_event(&ev);
            if stop {
                break;
            }
        }
    }

    #[test]
    fn enter_submits_and_ctrl_c_only_clears() {
        let mut s = UiState::new("s".into(), "/".into(), None);
        typing(&mut s, "안녕 claude");
        assert_eq!(s.handle_key(&ctrl('c')), None, "Ctrl+C는 코어에 아무것도 보내지 않는다");
        assert!(s.input.is_empty());
        typing(&mut s, "질문");
        assert_eq!(s.handle_key(&key(KeyCode::Enter)), Some(Effect::Prompt("질문".into())));
        assert_eq!(s.handle_key(&ctrl('x')), Some(Effect::Cancel));
    }

    #[test]
    fn permission_takes_focus_only_when_input_is_empty() {
        let mut s = UiState::new("s".into(), "/".into(), None);
        up_to_first_permission(&mut s);
        assert_eq!(s.focus, Focus::Permission);
        typing(&mut s, "abc");
        assert!(s.input.is_empty(), "권한 창에서는 다른 글자를 받지 않는다");
        let e = s.handle_key(&key(KeyCode::Char('ㅛ')));
        assert!(matches!(e, Some(Effect::Respond { decision: Decision::Allow, .. })), "한글 입력 상태의 ㅛ도 허용");

        let mut s = UiState::new("s".into(), "/".into(), None);
        typing(&mut s, "쓰는 중");
        up_to_first_permission(&mut s);
        assert_eq!(s.focus, Focus::Input, "쓰던 글이 있으면 포커스를 뺏지 않는다");
        s.handle_key(&key(KeyCode::Tab));
        s.handle_key(&key(KeyCode::Tab));
        assert_eq!(s.focus, Focus::Permission);
        assert!(matches!(s.handle_key(&key(KeyCode::Char('n'))), Some(Effect::Respond { decision: Decision::Deny, .. })));
        assert!(matches!(s.handle_key(&key(KeyCode::Char('ㅜ'))), Some(Effect::Respond { decision: Decision::Deny, .. })));
    }

    #[test]
    fn focus_returns_after_permission_resolved() {
        let mut s = UiState::new("s".into(), "/".into(), None);
        let evs = fixture("permission");
        let resolved = evs.iter().position(|e| e.kind == "permission_resolved").unwrap();
        for ev in &evs[..resolved] {
            s.apply_event(ev);
        }
        assert_eq!(s.focus, Focus::Permission);
        s.apply_event(&evs[resolved]);
        assert_eq!(s.focus, Focus::Input, "답하고 나면 원래 영역으로");
        assert!(!s.apply_event(&evs[resolved]), "이미 본 이벤트");
    }

    #[test]
    fn submit_is_refused_while_turn_runs() {
        let mut s = UiState::new("s".into(), "/".into(), None);
        up_to_first_permission(&mut s);
        s.handle_key(&key(KeyCode::Esc));
        typing(&mut s, "다음 질문");
        assert_eq!(s.handle_key(&key(KeyCode::Enter)), None);
        assert!(s.notice.is_some());
        assert_eq!(s.input.text(), "다음 질문", "보내지 못한 글은 남는다");
    }

    #[test]
    fn transcript_navigation_and_toggle() {
        let mut s = UiState::new("s".into(), "/".into(), None);
        for ev in fixture("permission") {
            s.apply_event(&ev);
        }
        s.handle_key(&key(KeyCode::Tab));
        assert_eq!(s.focus, Focus::Transcript);
        let last = s.transcript.items.len() - 1;
        assert_eq!(s.selected, last);
        s.handle_key(&key(KeyCode::Home));
        assert_eq!(s.selected, 0);
        let tool = s.transcript.items.iter().position(|i| matches!(i, crate::model::Item::Tool(_))).unwrap();
        s.selected = tool;
        s.handle_key(&key(KeyCode::Enter));
        assert!(matches!(&s.transcript.items[tool], crate::model::Item::Tool(t) if !t.collapsed));
    }
}
