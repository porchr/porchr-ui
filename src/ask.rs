//! 엔진의 최소판 답 고르기 (선택 위젯): 권한 요청과 에이전트의 질문에 답한다 (p1-plan 단계 1, F1·F2). 화면 플러그인의 답 창(이름이
//! permission인 Lua 창, 화면 묶음 porchr-code의 ask)이 맨 앞 요청을 맡아 보이지 않을 때만 뜬다 (로드맵 UP-6a, ask_api.rs).
//!
//! - 키: ↑↓·Ctrl+P/N(한글 상태의 Ctrl+ㅔ/ㅜ도) 고르기, 숫자 바로 답, Enter 확정, Esc 나가기(요청은 기다린다),
//!   ←→ 질문 사이, Space 여러 개 고르기에서 체크, PgUp/PgDn 본문(계획 글) 넘기기
//! - **글자 키는 답이 아니다** (y/n·ㅛ/ㅜ를 뺐다, p0-prototype 9장). 한글 입력 상태에서 친 자모는 확정 키를 누를 때에야
//!   오므로, 글자 바로 뒤의 Enter는 한 번 무시한다 (ㅜ+Enter가 "허용"이 되지 않게)
//! - 창이 막 떴을 때 [`SETTLE`] 동안은 확정을 받지 않는다 (입력하다 누른 Enter가 새 요청의 답이 되지 않게). 그동안 무슨 키든 왔으면 그 뒤
//!   첫 확정도 한 번 받지 않는다 (요청이 뜨는 줄 모르고 치던 `j`가 답 줄을 옮기고 다음 Enter가 그 줄을 확정하지 않게, 로드맵 UP-6a)
//! - 이 창의 키는 플러그인 키맵보다 먼저다. 이 창이 쓰지 않는 키(Tab, Ctrl+X, 글자 등)는 플러그인·내장 키맵으로 간다
//!
//! 화면과 상관없는 상태다. 그리기는 view.rs (색 없이)

use crate::input::TextInput;
use crate::model::{question_fields, Ask};
use crate::state::Effect;
use porchr_proto::{ElicitationAction, ElicitationProperty, ElicitationRequest, ElicitationValue, PermissionOptionKind};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// 창이 뜬 뒤 확정을 받지 않는 시간
pub const SETTLE: Duration = Duration::from_millis(300);

/// 답 창의 한 줄
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// 권한 요청의 답 (`options`의 위치)
    Option(usize),
    /// 거절하고 할 말 쓰기 (거절 답의 위치)
    RejectWithMessage(usize),
    /// 질문의 답 (`options`의 위치)
    Choice(usize),
    /// 목록에 없는 답 직접 쓰기
    Other,
    /// 글·수 질문: 답 쓰기
    Write,
    /// 이 질문 건너뛰기
    Skip,
    /// 질문에 답하지 않기 (decline)
    Decline,
}

/// 글을 쓰는 까닭
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextPurpose {
    /// 거절 이유 (거절 답의 위치)
    RejectMessage(usize),
    /// 목록에 없는 답
    Other,
    /// 글·수 질문의 답
    Answer,
}

#[derive(Debug, Clone)]
pub struct TextEntry {
    pub purpose: TextPurpose,
    pub input: TextInput,
}

/// 키 하나를 받은 결과
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// 이 창이 쓰지 않는 키: 플러그인·내장 키맵으로 넘긴다
    NotHandled,
    Handled,
    Effect(Effect),
    /// 창에서 나간다 (요청은 기다린다)
    Leave,
}

#[derive(Debug, Clone)]
pub struct AskState {
    /// 보여 주는 요청. 맨 앞 요청이 바뀌면 새로 만든다
    pub request_id: String,
    /// 지금 질문 (질문 요청일 때)
    pub question: usize,
    pub cursor: usize,
    /// 여러 개 고르기에서 체크한 답 (`options`의 위치)
    pub checked: BTreeSet<usize>,
    /// 지금까지의 답 (속성 이름 → 값)
    pub answers: BTreeMap<String, ElicitationValue>,
    pub text: Option<TextEntry>,
    /// 글자 키를 누른 바로 뒤의 Enter는 무시한다
    pub guard: bool,
    /// 본문(계획 글) 첫 줄
    pub body_scroll: usize,
    pub shown_at: Instant,
    pub settle: Duration,
    /// 창 안에 보여 주는 안내 (무시한 키 등)
    pub warning: Option<String>,
    /// 뜬 뒤 [`SETTLE`] 안에 키가 왔다: 그 뒤 첫 확정을 한 번 받지 않는다
    pub early: bool,
}

fn s_value(v: &str) -> ElicitationValue {
    ElicitationValue::String(v.to_string())
}

impl AskState {
    pub fn new(ask: &Ask, settle: Duration) -> Self {
        let mut st = Self {
            request_id: ask.request_id().to_string(),
            question: 0,
            cursor: 0,
            checked: BTreeSet::new(),
            answers: BTreeMap::new(),
            text: None,
            guard: false,
            body_scroll: 0,
            shown_at: Instant::now(),
            settle,
            warning: None,
            early: false,
        };
        st.enter_question(ask);
        st
    }

    /// 지금 질문의 (속성 이름, 칸)
    pub fn field<'a>(&self, ask: &'a Ask) -> Option<(&'a String, &'a ElicitationProperty)> {
        match ask {
            Ask::Question(q) => question_fields(q).get(self.question).copied(),
            Ask::Permission(_) => None,
        }
    }

    pub fn question_count(ask: &Ask) -> usize {
        match ask {
            Ask::Question(q) => q.requested_schema.properties.len(),
            Ask::Permission(_) => 0,
        }
    }

    /// 지금 보여 줄 줄들
    pub fn rows(&self, ask: &Ask) -> Vec<Row> {
        match ask {
            Ask::Permission(p) => {
                let mut v = vec![];
                for (i, o) in p.options.iter().enumerate() {
                    v.push(Row::Option(i));
                    // 잡아 둔 우편함 글을 버릴 때 쓴 글은 어느 에이전트에게도 가지 않는다: 답은 코어가 준 둘뿐 (로드맵 P4-2b 검토 R1)
                    if matches!(o.kind, PermissionOptionKind::RejectOnce) && crate::model::held_from(p).is_none() {
                        v.push(Row::RejectWithMessage(i));
                    }
                }
                v
            }
            Ask::Question(q) => {
                let required = self.field(ask).is_some_and(|(k, _)| q.requested_schema.required.contains(k));
                let mut v = vec![];
                match self.field(ask) {
                    Some((_, prop @ (ElicitationProperty::String(_) | ElicitationProperty::Array(_)))) if !prop.options().is_empty() => {
                        v.extend((0..prop.options().len()).map(Row::Choice));
                        if prop.allows_other() {
                            v.push(Row::Other);
                        }
                    }
                    Some((_, ElicitationProperty::String(_) | ElicitationProperty::Number(_))) => v.push(Row::Write),
                    _ => {}
                }
                if !required {
                    v.push(Row::Skip);
                }
                v.push(Row::Decline);
                v
            }
        }
    }

    fn is_multi(&self, ask: &Ask) -> bool {
        matches!(self.field(ask), Some((_, ElicitationProperty::Array(_))))
    }

    /// 질문에 들어간다: 고른 줄을 전의 답에 맞추고, 글·수 질문이면 바로 쓰기
    fn enter_question(&mut self, ask: &Ask) {
        self.cursor = 0;
        self.checked.clear();
        self.text = None;
        let Some((key, prop)) = self.field(ask) else { return };
        let prev = self.answers.get(key).cloned();
        match (prop, &prev) {
            (ElicitationProperty::String(_), Some(ElicitationValue::String(v))) if !prop.options().is_empty() => {
                if let Some(i) = prop.options().iter().position(|o| &o.value == v) {
                    self.cursor = i;
                }
            }
            (ElicitationProperty::Array(_), Some(ElicitationValue::StringArray(vs))) => {
                self.checked = prop.options().iter().enumerate().filter(|(_, o)| vs.contains(&o.value)).map(|(i, _)| i).collect();
            }
            _ => {}
        }
        if prop.options().is_empty() && matches!(prop, ElicitationProperty::String(_) | ElicitationProperty::Number(_)) {
            let mut input = TextInput::default();
            if let Some(v) = &prev {
                input.insert_str(&v.display());
            } else if let ElicitationProperty::Number(n) = prop {
                if let Some(d) = n.default {
                    input.insert_str(&ElicitationValue::Number(d).display());
                }
            }
            self.text = Some(TextEntry { purpose: TextPurpose::Answer, input });
        }
    }

    pub fn move_cursor(&mut self, ask: &Ask, delta: isize) {
        let n = self.rows(ask).len();
        if n > 0 {
            self.cursor = (self.cursor as isize + delta).clamp(0, n as isize - 1) as usize;
        }
        self.guard = false;
        self.warning = None;
    }

    fn settled(&self) -> bool {
        self.shown_at.elapsed() >= self.settle
    }

    /// 확정 키(Enter, 숫자)를 받아도 되나. 안 되면 까닭을 창에 보여 준다
    fn may_confirm(&mut self) -> bool {
        if !self.settled() || std::mem::take(&mut self.early) {
            self.warning = Some(t!("ask.just_shown").into_owned());
            return false;
        }
        true
    }

    pub fn key(&mut self, ask: &Ask, key: &KeyEvent) -> Outcome {
        if !self.settled() {
            self.early = true;
        }
        if self.text.is_some() {
            return self.text_key(ask, key);
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let rows = self.rows(ask);
        match key.code {
            KeyCode::Up => self.move_cursor(ask, -1),
            KeyCode::Down => self.move_cursor(ask, 1),
            // 한글 입력 상태의 Ctrl+ㅔ·ㅜ는 앞에서 Ctrl+p·n으로 바꿔 온다 (termkeys.rs)
            KeyCode::Char('p') if ctrl => self.move_cursor(ask, -1),
            KeyCode::Char('n') if ctrl => self.move_cursor(ask, 1),
            KeyCode::Home => self.move_cursor(ask, isize::MIN / 2),
            KeyCode::End => self.move_cursor(ask, isize::MAX / 2),
            KeyCode::PageUp => self.body_scroll = self.body_scroll.saturating_sub(5),
            KeyCode::PageDown => self.body_scroll += 5,
            KeyCode::Left if Self::question_count(ask) > 1 => return self.go_question(ask, -1),
            KeyCode::Right if Self::question_count(ask) > 1 => return self.go_question(ask, 1),
            KeyCode::Esc => {
                self.warning = None;
                return Outcome::Leave;
            }
            KeyCode::Enter if !ctrl && !alt => {
                if self.guard {
                    self.guard = false;
                    self.warning = Some(t!("ask.letter_not_answer").into_owned());
                    return Outcome::Handled;
                }
                if !self.may_confirm() {
                    return Outcome::Handled;
                }
                return match rows.get(self.cursor) {
                    Some(&row) => self.confirm(ask, row),
                    None => Outcome::Handled,
                };
            }
            KeyCode::Char(' ') if !ctrl && !alt && self.is_multi(ask) => {
                if let Some(Row::Choice(i)) = rows.get(self.cursor) {
                    self.toggle(*i);
                }
            }
            KeyCode::Char(c @ '1'..='9') if !ctrl && !alt => {
                let n = c as usize - '1' as usize;
                let Some(&row) = rows.get(n) else {
                    self.warning = Some(t!("ask.no_such_answer", n = n + 1).into_owned());
                    return Outcome::Handled;
                };
                self.cursor = n;
                self.guard = false;
                if self.is_multi(ask) {
                    if let Row::Choice(i) = row {
                        self.toggle(i);
                        return Outcome::Handled;
                    }
                }
                if !self.may_confirm() {
                    return Outcome::Handled;
                }
                return self.confirm(ask, row);
            }
            // 글자 키: 답이 아니다. 다음 Enter를 한 번 무시하고, 플러그인 키맵에는 넘긴다 (j/k 이동 등)
            KeyCode::Char(_) if !ctrl && !alt => {
                self.guard = true;
                return Outcome::NotHandled;
            }
            _ => return Outcome::NotHandled,
        }
        Outcome::Handled
    }

    fn toggle(&mut self, i: usize) {
        if !self.checked.remove(&i) {
            self.checked.insert(i);
        }
        self.warning = None;
    }

    fn go_question(&mut self, ask: &Ask, delta: isize) -> Outcome {
        let n = Self::question_count(ask) as isize;
        let next = (self.question as isize + delta).clamp(0, n - 1) as usize;
        if next != self.question {
            self.question = next;
            self.enter_question(ask);
        }
        self.warning = None;
        Outcome::Handled
    }

    fn confirm(&mut self, ask: &Ask, row: Row) -> Outcome {
        self.warning = None;
        match (ask, row) {
            (Ask::Permission(p), Row::Option(i)) => {
                let respond = Effect::RespondPermission { request_id: p.request_id.clone(), option_id: p.options[i].option_id.clone(), message: None };
                // 흐름의 문 "보고를 고쳐서 승인" (로드맵 P4-3b): 보고 파일을 `$EDITOR`로 열고, 에디터가 0으로 끝나면 그 답을 보낸다.
                // 코어는 승인할 때 보고 파일을 다시 읽는다 (ADR-0036 "추가")
                match crate::model::flow_gate(p) {
                    Some(g) if p.options[i].option_id == crate::model::FLOW_GATE_EDIT => {
                        Outcome::Effect(Effect::EditFile { path: g.report_path.to_string(), then: Some(Box::new(respond)) })
                    }
                    _ => Outcome::Effect(respond),
                }
            }
            (Ask::Permission(_), Row::RejectWithMessage(i)) => {
                self.text = Some(TextEntry { purpose: TextPurpose::RejectMessage(i), input: TextInput::default() });
                Outcome::Handled
            }
            (Ask::Question(q), Row::Choice(i)) => {
                let Some((key, prop)) = self.field(ask) else { return Outcome::Handled };
                let key = key.clone();
                let value = if self.is_multi(ask) {
                    let picked: Vec<String> = if self.checked.is_empty() {
                        vec![prop.options()[i].value.clone()]
                    } else {
                        self.checked.iter().map(|&j| prop.options()[j].value.clone()).collect()
                    };
                    ElicitationValue::StringArray(picked)
                } else {
                    s_value(&prop.options()[i].value)
                };
                self.answers.insert(key, value);
                self.next_or_send(q)
            }
            (Ask::Question(_), Row::Other) => {
                self.text = Some(TextEntry { purpose: TextPurpose::Other, input: TextInput::default() });
                Outcome::Handled
            }
            (Ask::Question(_), Row::Write) => {
                self.enter_question(ask);
                Outcome::Handled
            }
            (Ask::Question(q), Row::Skip) => {
                if let Some((key, _)) = self.field(ask) {
                    self.answers.remove(key);
                }
                self.next_or_send(q)
            }
            (Ask::Question(q), Row::Decline) => Outcome::Effect(Effect::RespondQuestion {
                request_id: q.request_id.clone(),
                action: ElicitationAction::Decline,
                content: BTreeMap::new(),
            }),
            _ => Outcome::Handled,
        }
    }

    /// 다음 질문으로, 마지막이었으면 답을 보낸다
    fn next_or_send(&mut self, q: &ElicitationRequest) -> Outcome {
        let n = q.requested_schema.properties.len();
        if self.question + 1 < n {
            self.question += 1;
            self.enter_question(&Ask::Question(q.clone()));
            return Outcome::Handled;
        }
        Outcome::Effect(Effect::RespondQuestion { request_id: q.request_id.clone(), action: ElicitationAction::Accept, content: self.answers.clone() })
    }

    fn text_key(&mut self, ask: &Ask, key: &KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let Some(entry) = self.text.as_mut() else { return Outcome::NotHandled };
        match key.code {
            KeyCode::Esc => {
                // 글·수 질문은 쓰기가 기본이라, Esc면 줄 고르기(건너뛰기·답하지 않기)로 간다
                self.text = None;
                self.warning = None;
                return Outcome::Handled;
            }
            KeyCode::Enter if !alt => return self.submit_text(ask),
            KeyCode::Backspace if alt => entry.input.delete_word_back(),
            KeyCode::Char('w') if ctrl => entry.input.delete_word_back(),
            KeyCode::Backspace => entry.input.backspace(),
            KeyCode::Delete => entry.input.delete(),
            KeyCode::Left => entry.input.left(),
            KeyCode::Right => entry.input.right(),
            KeyCode::Home => entry.input.home(),
            KeyCode::Char('a') if ctrl => entry.input.home(),
            KeyCode::End => entry.input.end(),
            KeyCode::Char('e') if ctrl => entry.input.end(),
            KeyCode::Char('c') if ctrl => entry.input.clear(),
            KeyCode::Char(c) if !ctrl && !alt => entry.input.insert_char(c),
            // Tab, Ctrl+X 등은 다른 키맵으로
            _ => return Outcome::NotHandled,
        }
        self.warning = None;
        Outcome::Handled
    }

    pub fn paste(&mut self, text: &str) -> bool {
        match self.text.as_mut() {
            Some(e) => {
                e.input.insert_str(&text.replace('\n', " "));
                true
            }
            None => false,
        }
    }

    fn submit_text(&mut self, ask: &Ask) -> Outcome {
        let Some(entry) = self.text.clone() else { return Outcome::Handled };
        let text = entry.input.text().trim().to_string();
        match (ask, entry.purpose) {
            (Ask::Permission(p), TextPurpose::RejectMessage(i)) => {
                self.text = None;
                Outcome::Effect(Effect::RespondPermission {
                    request_id: p.request_id.clone(),
                    option_id: p.options[i].option_id.clone(),
                    message: (!text.is_empty()).then_some(text),
                })
            }
            (Ask::Question(q), purpose) => {
                let Some((key, prop)) = self.field(ask) else { return Outcome::Handled };
                let key = key.clone();
                if text.is_empty() {
                    self.warning = Some(t!("ask.empty_answer").into_owned());
                    return Outcome::Handled;
                }
                let value = match (prop, purpose) {
                    (ElicitationProperty::Number(n), _) => match text.parse::<f64>() {
                        Ok(v) if n.minimum.is_none_or(|m| v >= m) && n.maximum.is_none_or(|m| v <= m) => ElicitationValue::Number(v),
                        Ok(_) => {
                            self.warning = Some(range_text(n.minimum, n.maximum));
                            return Outcome::Handled;
                        }
                        Err(_) => {
                            self.warning = Some(t!("ask.need_number").into_owned());
                            return Outcome::Handled;
                        }
                    },
                    (ElicitationProperty::Array(_), _) => {
                        let mut picked: Vec<String> = self.checked.iter().map(|&j| prop.options()[j].value.clone()).collect();
                        picked.push(text);
                        ElicitationValue::StringArray(picked)
                    }
                    _ => s_value(&text),
                };
                self.answers.insert(key, value);
                self.text = None;
                self.next_or_send(q)
            }
            _ => Outcome::Handled,
        }
    }
}

fn range_text(min: Option<f64>, max: Option<f64>) -> String {
    let d = |v: f64| ElicitationValue::Number(v).display();
    match (min, max) {
        (Some(a), Some(b)) => t!("ask.range_between", min = d(a), max = d(b)).into_owned(),
        (Some(a), None) => t!("ask.range_min", min = d(a)).into_owned(),
        (None, Some(b)) => t!("ask.range_max", max = d(b)).into_owned(),
        _ => t!("ask.out_of_range").into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use porchr_proto::{
        ElicitationMode, ElicitationSchema, EnumOption, MultiSelectProperty, NumberProperty, PendingPermission, PermissionOption,
        StringProperty, TitledMultiSelectItems, ToolCallUpdate,
    };
    use serde_json::json;

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }
    fn ch(c: char) -> KeyEvent {
        key(KeyCode::Char(c))
    }
    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    pub fn permission() -> Ask {
        let o = |id: &str, kind| PermissionOption { option_id: id.into(), name: id.into(), kind };
        Ask::Permission(PendingPermission {
            request_id: "r1".into(),
            tool_call: ToolCallUpdate { tool_call_id: "t".into(), ..Default::default() },
            options: vec![o("allow", PermissionOptionKind::AllowOnce), o("allow_session", PermissionOptionKind::AllowAlways), o("reject", PermissionOptionKind::RejectOnce)],
        })
    }

    pub fn questions() -> Ask {
        let opt = |v: &str| EnumOption { value: v.into(), title: v.into(), description: None };
        let other = Some(json!({"porchr": {"allowOther": true}}));
        let mut props = BTreeMap::new();
        props.insert("q1".into(), ElicitationProperty::String(StringProperty { one_of: Some(vec![opt("빨강"), opt("파랑")]), meta: other.clone(), ..Default::default() }));
        props.insert("q2".into(), ElicitationProperty::Array(MultiSelectProperty { items: TitledMultiSelectItems { any_of: vec![opt("a"), opt("b"), opt("c")] }, meta: other, ..Default::default() }));
        props.insert("q3".into(), ElicitationProperty::Number(NumberProperty { minimum: Some(1.0), maximum: Some(5.0), ..Default::default() }));
        Ask::Question(ElicitationRequest {
            request_id: "e1".into(),
            mode: ElicitationMode::Form,
            tool_call_id: None,
            message: "?".into(),
            requested_schema: ElicitationSchema { type_: Default::default(), title: None, description: None, properties: props, required: vec![] },
            meta: None,
        })
    }

    fn st(ask: &Ask) -> AskState {
        AskState::new(ask, Duration::ZERO)
    }

    fn respond(o: Outcome) -> (String, Option<String>) {
        match o {
            Outcome::Effect(Effect::RespondPermission { option_id, message, .. }) => (option_id, message),
            other => panic!("권한 답이 아니다: {other:?}"),
        }
    }

    #[test]
    fn permission_rows_keys_and_reject_with_message() {
        let a = permission();
        let mut s = st(&a);
        assert_eq!(s.rows(&a), vec![Row::Option(0), Row::Option(1), Row::Option(2), Row::RejectWithMessage(2)]);
        assert_eq!(respond(s.key(&a, &key(KeyCode::Enter))).0, "allow", "처음 선택은 허용");
        s.key(&a, &key(KeyCode::Down));
        s.key(&a, &ctrl('n'));
        s.key(&a, &ctrl('p'));
        s.key(&a, &crate::termkeys::fold_hangul_ctrl(&ctrl('ㅜ')));
        assert_eq!(s.cursor, 2, "↓·Ctrl+N/P·Ctrl+ㅜ(Ctrl+n으로 바꿔 온다)");
        assert_eq!(respond(s.key(&a, &key(KeyCode::Enter))).0, "reject");
        assert_eq!(respond(s.key(&a, &ch('2'))).0, "allow_session", "숫자는 바로 답한다");
        assert_eq!(s.key(&a, &ch('9')), Outcome::Handled, "없는 번호");
        assert_eq!(s.key(&a, &ch('4')), Outcome::Handled, "거절하고 할 말 쓰기 → 글 쓰기");
        assert!(s.text.is_some());
        for c in "다르게 해".chars() {
            s.key(&a, &ch(c));
        }
        assert_eq!(respond(s.key(&a, &key(KeyCode::Enter))), ("reject".into(), Some("다르게 해".into())));
        assert_eq!(s.key(&a, &key(KeyCode::Esc)), Outcome::Leave);
    }

    #[test]
    fn letters_are_not_answers_and_guard_the_next_enter() {
        let a = permission();
        let mut s = st(&a);
        // 한글 상태에서 n을 치면 ㅜ가 조합 중으로 잡혀 있다가 Enter와 같이 온다
        assert_eq!(s.key(&a, &ch('ㅜ')), Outcome::NotHandled, "글자는 플러그인에 넘긴다");
        assert_eq!(s.key(&a, &key(KeyCode::Enter)), Outcome::Handled, "글자 바로 뒤 Enter는 무시");
        assert!(s.warning.is_some());
        assert_eq!(respond(s.key(&a, &key(KeyCode::Enter))).0, "allow", "그다음 Enter는 받는다");
        s.key(&a, &ch('y'));
        s.move_cursor(&a, 1);
        assert_eq!(respond(s.key(&a, &key(KeyCode::Enter))).0, "allow_session", "이동하면 풀린다");
    }

    #[test]
    fn settle_time_blocks_confirm() {
        let a = permission();
        let mut s = AskState::new(&a, Duration::from_secs(60));
        assert_eq!(s.key(&a, &key(KeyCode::Enter)), Outcome::Handled);
        assert_eq!(s.key(&a, &ch('1')), Outcome::Handled);
        assert!(s.warning.as_deref().is_some_and(|w| w.contains("방금 뜬")));
        s.key(&a, &key(KeyCode::Down));
        assert_eq!(s.cursor, 1, "이동은 받는다");
    }

    fn answers(o: Outcome) -> (ElicitationAction, BTreeMap<String, ElicitationValue>) {
        match o {
            Outcome::Effect(Effect::RespondQuestion { action, content, .. }) => (action, content),
            other => panic!("질문 답이 아니다: {other:?}"),
        }
    }

    #[test]
    fn questions_step_through_and_send_answers() {
        let a = questions();
        let mut s = st(&a);
        assert_eq!(s.rows(&a), vec![Row::Choice(0), Row::Choice(1), Row::Other, Row::Skip, Row::Decline]);
        assert_eq!(s.key(&a, &ch('2')), Outcome::Handled, "q1: 파랑 → 다음 질문");
        assert_eq!(s.question, 1);
        // q2 여러 개 고르기: 숫자·Space는 체크, Enter로 다음
        s.key(&a, &ch('1'));
        s.key(&a, &key(KeyCode::Down));
        s.key(&a, &key(KeyCode::Down));
        s.key(&a, &ch(' '));
        assert_eq!(s.checked.iter().copied().collect::<Vec<_>>(), vec![0, 2]);
        assert_eq!(s.key(&a, &key(KeyCode::Enter)), Outcome::Handled);
        // q3 수: 바로 쓰기. 범위 밖은 안내
        assert!(s.text.is_some(), "수 질문은 바로 쓴다");
        s.key(&a, &ch('9'));
        assert_eq!(s.key(&a, &key(KeyCode::Enter)), Outcome::Handled);
        assert!(s.warning.as_deref().is_some_and(|w| w.contains("1~5")));
        s.key(&a, &key(KeyCode::Backspace));
        s.key(&a, &ch('3'));
        let (action, c) = answers(s.key(&a, &key(KeyCode::Enter)));
        assert_eq!(action, ElicitationAction::Accept);
        assert_eq!(c["q1"], ElicitationValue::String("파랑".into()));
        assert_eq!(c["q2"], ElicitationValue::StringArray(vec!["a".into(), "c".into()]));
        assert_eq!(c["q3"], ElicitationValue::Number(3.0));
    }

    #[test]
    fn other_skip_back_and_decline() {
        let a = questions();
        let mut s = st(&a);
        s.key(&a, &ch('3'));
        assert!(matches!(s.text, Some(TextEntry { purpose: TextPurpose::Other, .. })), "직접 쓰기");
        for c in "초록".chars() {
            s.key(&a, &ch(c));
        }
        s.key(&a, &key(KeyCode::Enter));
        assert_eq!(s.answers["q1"], ElicitationValue::String("초록".into()));
        // ← 로 돌아가서 바꾸고, → 로 넘어가 건너뛴다
        s.key(&a, &key(KeyCode::Left));
        assert_eq!(s.question, 0);
        s.key(&a, &ch('1'));
        s.key(&a, &key(KeyCode::End));
        s.key(&a, &key(KeyCode::Up));
        assert_eq!(s.rows(&a)[s.cursor], Row::Skip);
        s.key(&a, &key(KeyCode::Enter));
        assert_eq!(s.question, 2);
        s.key(&a, &key(KeyCode::Esc));
        assert!(s.text.is_none(), "Esc면 쓰기를 그만두고 줄 고르기");
        assert_eq!(s.rows(&a), vec![Row::Write, Row::Skip, Row::Decline]);
        let (action, c) = answers(s.key(&a, &ch('3')));
        assert_eq!(action, ElicitationAction::Decline);
        assert!(c.is_empty());
        let mut s = st(&a);
        s.key(&a, &ch('1'));
        s.key(&a, &ch('5'));
        assert_eq!(s.question, 2, "q2: 5번은 건너뛰기");
        s.key(&a, &key(KeyCode::Esc));
        let (_, c) = answers(s.key(&a, &ch('2')));
        assert_eq!(c.keys().collect::<Vec<_>>(), vec!["q1"], "건너뛴 질문은 빠진다");
    }
}
