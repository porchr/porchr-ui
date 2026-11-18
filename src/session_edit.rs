//! 세션 이름 바꾸기 창과 세션 정보 창 (로드맵 U-a: 트리 `r`·`session.rename`·`session.info`).
//!
//! 이름은 코어가 가진다 (`session.rename`, 사용자가 정한 이름은 자동 이름보다 늘 이긴다). 이 창은 한 줄을 받아 보낼 뿐이고,
//! 바뀐 이름은 `sessions.changed`로 트리·머리줄에 돌아온다.

use crate::input::TextInput;
use crate::overlay::{ListKind, ListRow, ListView};
use porchr_proto::{SessionInfo, TitleSource};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rust_i18n::t;
use std::path::Path;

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

/// 이름의 출처 (정보 창, 알림)
pub fn source_label(s: Option<TitleSource>) -> String {
    match s {
        Some(TitleSource::User) => t!("session_edit.source_user"),
        Some(TitleSource::Agent) => t!("session_edit.source_agent"),
        Some(TitleSource::Prompt) | None => t!("session_edit.source_prompt"),
        Some(TitleSource::Unknown) => t!("session_edit.source_unknown"),
    }
    .into_owned()
}

/// 지금 세션에 대해 화면이 아는 것 (머리줄과 같은 값: 에이전트가 알려 준 것)
#[derive(Debug, Default)]
pub struct Live<'a> {
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub permission_mode: Option<&'a str>,
    pub login: Option<&'a str>,
}

/// 출처 줄의 값 `<id> (<이름>)` (이름이 없으면 id만, porchr#10)
fn with_name(id: &str, name: Option<&str>) -> String {
    match name.filter(|n| !n.is_empty()) {
        Some(n) => format!("{id} ({n})"),
        None => id.to_string(),
    }
}

/// 출처 줄에 쓰는 에이전트 이름: 첫 글자만 대문자 (`claude` → `Claude`, porchr#10의 "이어받은 Claude 세션")
fn agent_title(agent: &str) -> String {
    let mut c = agent.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// 세션 정보 창 (`session.info`): 줄마다 [이름, 값], key는 Enter로 복사할 맨 값 (값이 없는 줄은 None: 자리 표시 글은 복사하지 않는다).
/// `title_of`는 다른 porchr 세션의 이름 (출처 줄에 붙인다. 지워진 세션·이름이 없는 세션은 None)
pub fn info_list(i: &SessionInfo, main: Option<&SessionInfo>, title_of: &dyn Fn(&str) -> Option<String>, live: &Live, sessions_dir: Option<&Path>) -> ListView {
    let none = || t!("session_edit.none").into_owned();
    // (이름, 보이는 값, 복사할 값)
    let mut rows: Vec<(String, String, Option<String>)> = vec![];
    let name = match &i.title {
        Some(n) => (t!("session_edit.name_value", name = n, source = source_label(i.title_source)).into_owned(), Some(n.clone())),
        None => (t!("session_edit.name_none").into_owned(), None),
    };
    rows.push((t!("session_edit.name").into(), name.0, name.1));
    rows.push((t!("session_edit.porchr_id").into(), i.session_id.clone(), Some(i.session_id.clone())));
    let agent_id = match &i.agent_session_id {
        Some(a) => (a.clone(), Some(a.clone())),
        // fork한 세션은 첫 질문 때 앞 대화를 이어받은 새 대화로 뜬다: 그 id는 이 세션 id (ADR-0038 결정 5)
        None if i.forked_from.is_some() => (t!("session_edit.agent_id_fork", id = i.session_id).into_owned(), None),
        // 이어받은 세션(fork로 이어받은 것도)은 코어가 첫 턴 끝에 알린다 (검토 R6)
        None if i.started => (t!("session_edit.agent_id_unknown").into_owned(), None),
        None => (t!("session_edit.agent_id_not_started").into_owned(), None),
    };
    rows.push((t!("session_edit.agent_id", agent = i.agent).into(), agent_id.0, agent_id.1));
    rows.push((t!("session_edit.folder").into(), i.cwd.clone(), Some(i.cwd.clone())));
    let kind = match (&i.parent_session_id, main) {
        (Some(p), Some(m)) => (t!("session_edit.kind_sub", main = crate::sessions::short(p), name = crate::sessions::label(m)).into_owned(), Some(p.clone())),
        (Some(p), None) => (t!("session_edit.kind_sub", main = crate::sessions::short(p), name = "").trim_end().to_string(), Some(p.clone())),
        (None, _) => (t!("session_edit.kind_main").into_owned(), None),
    };
    rows.push((t!("session_edit.kind").into(), kind.0, kind.1));
    // 출처 (porchr#10): 이어받은(fork로 이어받은) 에이전트 세션, fork한 앞 세션, fork해 간 세션(연 차례). Enter는 id를 복사한다
    if let Some(a) = &i.adopted_from {
        let label = if a.fork { t!("session_edit.adopted_fork_from", agent = agent_title(&i.agent)) } else { t!("session_edit.adopted_from", agent = agent_title(&i.agent)) };
        rows.push((label.into_owned(), with_name(&a.agent_session_id, a.title.as_deref()), Some(a.agent_session_id.clone())));
    }
    if let Some(from) = &i.forked_from {
        rows.push((t!("session_edit.forked_from").into(), with_name(from, title_of(from).as_deref()), Some(from.clone())));
    }
    for to in &i.forked_to {
        rows.push((t!("session_edit.forked_to").into(), with_name(to, title_of(to).as_deref()), Some(to.clone())));
    }
    if let Some(n) = i.flow_step {
        let badge = crate::flow_state::step_badge(n, i.flow_step_name.as_deref().unwrap_or(""));
        let flow = i.flow_id.as_deref().map(crate::sessions::short).unwrap_or_default();
        rows.push((t!("session_edit.flow").into(), t!("session_edit.flow_value", step = badge, flow = flow).into_owned(), i.flow_id.clone()));
    }
    let created = crate::search_all::local_time(i.created_ts);
    rows.push((t!("session_edit.created").into(), created.clone(), Some(created)));
    let state = crate::view::peer_state(Some(i));
    rows.push((t!("session_edit.state").into(), state.clone(), Some(state)));
    let model = match (live.model, live.effort) {
        (Some(m), Some(e)) => (format!("{m} · {e}"), Some(m.to_string())),
        (Some(m), None) => (m.to_string(), Some(m.to_string())),
        _ => (none(), None),
    };
    rows.push((t!("session_edit.model").into(), model.0, model.1));
    // Claude Code 안쪽 값 default는 manual로 (`view::mode_name`: 보이는 값도 복사하는 값도, `--permission-mode manual`)
    let mode = live.permission_mode.or(i.permission_mode.as_deref()).map(|m| crate::view::mode_name(m).to_string());
    let mode = match mode {
        Some(m) => (m.clone(), Some(m)),
        None => (t!("session_edit.mode_cli").into_owned(), None),
    };
    rows.push((t!("session_edit.permission_mode").into(), mode.0, mode.1));
    let login = match live.login {
        Some("subscription") => (t!("session_edit.login_subscription").into_owned(), Some("subscription".to_string())),
        Some(l) => (l.to_string(), Some(l.to_string())),
        None => (none(), None),
    };
    rows.push((t!("session_edit.login").into(), login.0, login.1));
    if let Some(dir) = sessions_dir {
        let d = dir.join(&i.session_id).display().to_string();
        rows.push((t!("session_edit.dir").into(), d.clone(), Some(d)));
    }
    let rows: Vec<ListRow> = rows
        .into_iter()
        .map(|(k, v, copy)| {
            let mut r = ListRow::new([k, v]);
            r.key = copy;
            r
        })
        .collect();
    let mut l = ListView::new(t!("session_edit.info_title", name = crate::sessions::label(i)), rows, "");
    l.kind = ListKind::SessionInfo { session_id: i.session_id.clone() };
    l.hint = t!("session_edit.info_hint").into_owned();
    l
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

    #[test]
    fn info_rows_have_ids_folder_and_copy_values() {
        let mut i = info("aaaa1111-2222", SessionState::Idle, 1, 1);
        (i.title, i.title_source, i.agent_session_id) = (Some("이름".into()), Some(TitleSource::User), Some("cccc3333".into()));
        let mut m = info("mmmm0000", SessionState::Idle, 1, 1);
        m.title = Some("메인".into());
        i.parent_session_id = Some(m.session_id.clone());
        let live = Live { model: Some("claude-opus-5-5"), effort: Some("high"), permission_mode: Some("auto"), login: Some("subscription") };
        let l = info_list(&i, Some(&m), &|_| None, &live, Some(Path::new("/st/sessions")));
        let row = |k: &str| l.rows.iter().find(|r| r.cells[0].contains(k)).map(|r| r.cells[1].clone()).unwrap_or_else(|| panic!("{k}: {:?}", l.rows));
        assert_eq!(row("이름"), "이름 (사용자가 정함)");
        assert_eq!(row("porchr 세션 id"), "aaaa1111-2222");
        assert_eq!(row("claude 세션 id"), "cccc3333");
        assert_eq!(row("종류"), "sub (main mmmm0000 메인)");
        assert_eq!(row("모델"), "claude-opus-5-5 · high");
        assert_eq!(row("세션 폴더"), "/st/sessions/aaaa1111-2222");
        let copy = |k: &str| l.rows.iter().find(|r| r.cells[0].contains(k)).and_then(|r| r.key.clone());
        assert_eq!(copy("이름").as_deref(), Some("이름"), "Enter는 맨 값을 복사한다 (출처 글 없이)");
        assert_eq!(copy("porchr 세션 id").as_deref(), Some("aaaa1111-2222"));
        let fresh = info("bbbb", SessionState::Idle, 1, 1);
        let l2 = info_list(&SessionInfo { started: false, ..fresh }, None, &|_| None, &Live::default(), None);
        let none_row = l2.rows.iter().find(|r| r.cells[0].contains("claude 세션 id")).unwrap();
        assert_eq!(none_row.key, None, "값이 없는 줄은 복사하지 않는다");
        assert!(matches!(l.kind, ListKind::SessionInfo { .. }));
        assert!(!l.rows.iter().any(|r| r.cells[0].contains("fork") || r.cells[0].contains("이어받은")), "출처가 없으면 출처 줄도 없다");
        // Claude Code 안쪽 값 default는 사람에게 manual로 (보이는 값·복사 값 모두: `--permission-mode manual`)
        let live = Live { permission_mode: Some("default"), ..live };
        let l3 = info_list(&i, Some(&m), &|_| None, &live, None);
        let mode = l3.rows.iter().find(|r| r.cells[0].contains("권한 모드")).unwrap();
        assert_eq!((mode.cells[1].as_str(), mode.key.as_deref()), ("manual", Some("manual")));
    }

    /// 출처 줄 (porchr#10): 이어받은·fork로 이어받은 Claude 세션, fork한 앞 세션, fork해 간 세션(여럿이면 줄마다), 값은 `<id> (<이름>)`, Enter는 id
    #[test]
    fn info_rows_show_where_the_session_came_from() {
        let names = |id: &str| match id {
            "aaaa0000" => Some("앞 세션".to_string()),
            "cccc0001" => Some("간 세션".to_string()),
            _ => None,
        };
        let rows_of = |i: &SessionInfo| info_list(i, None, &names, &Live::default(), None).rows;
        let row = |rows: &[ListRow], k: &str| rows.iter().filter(|r| r.cells[0] == k).map(|r| (r.cells[1].clone(), r.key.clone())).collect::<Vec<_>>();
        let mut a = info("bbbb1111", SessionState::Idle, 1, 1);
        a.adopted_from = Some(porchr_proto::AdoptedFrom { agent_session_id: "dddd2222".into(), fork: false, title: Some("바깥 이름".into()) });
        assert_eq!(row(&rows_of(&a), "이어받은 Claude 세션"), vec![("dddd2222 (바깥 이름)".to_string(), Some("dddd2222".to_string()))]);
        a.adopted_from = Some(porchr_proto::AdoptedFrom { agent_session_id: "dddd2222".into(), fork: true, title: None });
        let r = rows_of(&a);
        assert_eq!(row(&r, "fork로 이어받은 Claude 세션"), vec![("dddd2222".to_string(), Some("dddd2222".to_string()))], "이름이 없으면 id만");
        assert!(row(&r, "이어받은 Claude 세션").is_empty());
        let mut b = info("bbbb3333", SessionState::Idle, 1, 1);
        b.forked_from = Some("aaaa0000".into());
        b.forked_to = vec!["cccc0001".into(), "cccc0002".into()];
        let r = rows_of(&b);
        assert_eq!(row(&r, "fork한 앞 세션"), vec![("aaaa0000 (앞 세션)".to_string(), Some("aaaa0000".to_string()))]);
        assert_eq!(
            row(&r, "fork해 간 세션"),
            vec![("cccc0001 (간 세션)".to_string(), Some("cccc0001".to_string())), ("cccc0002".to_string(), Some("cccc0002".to_string()))],
            "연 차례로 줄마다, 지워진 세션은 id만"
        );
        let order: Vec<&str> = r.iter().map(|r| r.cells[0].as_str()).collect();
        let at = |k: &str| order.iter().position(|o| *o == k).unwrap();
        assert!(at("종류") < at("fork한 앞 세션") && at("fork한 앞 세션") < at("fork해 간 세션") && at("fork해 간 세션") < at("만든 때"), "종류 바로 뒤: {order:?}");
    }
}
