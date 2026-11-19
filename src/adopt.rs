//! 에이전트 세션 이어받기 창 (로드맵 U-d2, ADR-0038): 동작 `session.adopt` (porchr-nvim `<leader>fa`).
//! porchr 밖(터미널)에서 만든 에이전트 세션이나 지운 porchr 세션의 대화를 새 porchr 세션으로 잇는다.
//!
//! - 목록은 코어 `agent_session.list`(그 CLI 기록을 읽기만 한다)를 연 때 한 번 읽는다. 고친 때가 늦은 것부터, **지금 세션의 폴더와 그
//!   아래에서 시작한 것이 먼저** (그 뒤에 다른 폴더). 치면 거른다: 이름·첫 글·폴더·브랜치·id·가진 porchr 세션 이름 (고르기 창과 같은 키)
//! - 줄 끝 표시: 그 대화를 가진 porchr 세션(`porchr <이름>`, 목록에 없으면 지우는 중), porchr 밖에서 열려 있으면 `열림 pid …`.
//!   그 CLI의 고르는 창에는 porchr가 만든 세션이 보이지 않지만 여기에는 있다 (지운 porchr 세션의 대화를 다시 붙이는 길)
//! - Enter: 가진 porchr 세션이 있으면 그 세션으로 (이어받지 않는다), 아니면 이어받는다(`session.adopt`). 맞는 줄이 없으면 친 글을
//!   id·이름으로 이어받는다 (목록은 빠질 수 있다: 늘 되는 길은 id·이름, ADR-0038 결정 2). 열려 있으면 코어가 알리고 충돌 창이 뜬다
//! - 이어받는 동안(앞 대화를 받는 동안, 30초까지) 창 아래에 그렇게 보이고 Enter를 받지 않는다. 창이 그 이어받기를 기다리는 동안만 답이
//!   화면을 옮긴다: Esc로 닫았거나 다른 이어받기를 걸었으면 이어받기는 그대로 끝나고 알리기만 한다 (번호표)
//! - 기록을 읽지 못했으면(`unreadable`) 목록은 비고, 친 id는 지금 세션의 폴더를 그 세션의 시작 폴더로 준다 (`cwd`, 기록에서 찾으면 코어가 쓰지 않는다)

use crate::overlay::{Confirm, ALT_FORK};
use crate::sessions::{Picker, PickerOutcome, Sessions};
use crate::state::{Effect, UiState};
use porchr_proto::rpc::{AdoptResult, AdoptStatus, AgentSessionEntry, AgentSessionListResult, AgentSessionOpen};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

/// 목록을 읽었나
#[derive(Debug, Clone, PartialEq)]
pub enum Load {
    Loading,
    Ready(AgentSessionListResult),
    /// 코어에 묻지 못했다: 까닭 글. 친 id·이름으로는 이어받는다
    Failed(String),
    /// 도는 코어가 이어받기를 모른다 (옛 코어): 까닭 글. 친 id·이름도 되지 않는다 (검토 R5)
    Unsupported(String),
}

/// 건 이어받기 (답과 같이 돌아온다): 번호표와 물은 것
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub ticket: u64,
    pub agent: String,
    pub key: String,
    pub label: String,
    pub fork: bool,
    pub cwd: Option<String>,
}

/// 코어 오류 (번호, 글 그대로)
pub type RpcFail = (Option<i64>, String);

/// 키 하나의 결과
#[derive(Debug, PartialEq)]
pub enum Out {
    Handled,
    Close,
    /// 그 대화를 가진 porchr 세션으로 간다 (창은 닫혔다)
    Go(String),
    /// 이어받는다: 에이전트 세션 id나 이름, 보이는 이름
    Adopt { key: String, label: String },
    /// 알리고 창은 남는다
    Notify(String),
}

#[derive(Debug)]
pub struct AdoptPick {
    pub picker: Picker,
    /// 에이전트 (`claude`)
    pub agent: String,
    /// 지금 세션의 폴더: 이 폴더와 그 아래에서 시작한 세션이 먼저
    pub base: String,
    home: Option<String>,
    pub load: Load,
    /// 보이는 줄: 목록 항목의 위치 (글이 바뀌거나 목록이 오면 다시 만든다)
    pub rows: Vec<usize>,
    built_for: Option<String>,
    /// 맨 위에 보이는 줄 (view가 커서가 보이게 고친다)
    pub top: usize,
    /// 이어받는 중: (번호표, 보이는 이름). 그동안 Enter를 받지 않는다
    pub busy: Option<(u64, String)>,
}

impl AdoptPick {
    /// `base`는 실제 경로로 풀어 둔다 (그 CLI 기록의 시작 폴더는 실제 경로: `/tmp`·링크로 연 세션에서도 "지금 폴더와 그 아래"가 맞게, 검토 R10)
    pub fn new(agent: &str, base: &str, home: Option<String>) -> Self {
        let base = std::fs::canonicalize(base).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| base.to_string());
        Self { picker: Picker::default(), agent: agent.to_string(), base, home, load: Load::Loading, rows: vec![], built_for: None, top: 0, busy: None }
    }

    pub fn text(&self) -> &str {
        self.picker.filter.text()
    }

    /// 목록 (읽었으면)
    pub fn entries(&self) -> &[AgentSessionEntry] {
        match &self.load {
            Load::Ready(r) => &r.sessions,
            _ => &[],
        }
    }

    /// 기록을 읽지 못했다 (코어가 알린 까닭)
    pub fn unreadable(&self) -> Option<&str> {
        match &self.load {
            Load::Ready(r) => r.unreadable.as_deref(),
            _ => None,
        }
    }

    /// 목록이 왔다 (코어 `agent_session.list`의 답)
    pub fn loaded(&mut self, load: Load, sessions: &Sessions) {
        self.load = load;
        self.built_for = None;
        self.refresh(sessions);
    }

    /// 지금 세션의 폴더와 그 아래에서 시작했나
    pub fn under_base(&self, cwd: &str) -> bool {
        cwd == self.base || cwd.strip_prefix(self.base.trim_end_matches('/')).is_some_and(|r| r.starts_with('/'))
    }

    /// 거르는 글이 바뀌었으면 줄을 다시 만든다
    pub fn refresh(&mut self, sessions: &Sessions) {
        let f = self.text().trim().to_lowercase();
        if self.built_for.as_deref() == Some(f.as_str()) {
            return;
        }
        let entries = self.entries();
        let hit = |e: &AgentSessionEntry| {
            if f.is_empty() {
                return true;
            }
            let owner = e.porchr_session_id.as_deref().and_then(|id| sessions.get(id)).map(crate::sessions::label).unwrap_or_default();
            let opt = |v: &Option<String>| v.clone().unwrap_or_default();
            let hay = [opt(&e.title), opt(&e.first_prompt), e.cwd.clone(), self.tilde(&e.cwd), opt(&e.git_branch), e.agent_session_id.clone(), owner].join("\n");
            hay.to_lowercase().contains(&f)
        };
        // 고친 때가 늦은 것부터 온다: 그 차례 그대로 지금 폴더와 그 아래 → 다른 폴더
        let (mut here, mut other): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
        for (i, e) in entries.iter().enumerate().filter(|(_, e)| hit(e)) {
            if self.under_base(&e.cwd) {
                here.push(i);
            } else {
                other.push(i);
            }
        }
        here.append(&mut other);
        self.rows = here;
        self.built_for = Some(f);
        self.picker.cursor = self.picker.cursor.min(self.rows.len().saturating_sub(1));
        self.top = 0;
    }

    /// 커서 줄의 항목
    pub fn cursor_entry(&self) -> Option<&AgentSessionEntry> {
        let i = *self.rows.get(self.picker.cursor.min(self.rows.len().checked_sub(1)?))?;
        self.entries().get(i)
    }

    /// 키 하나 (열려 있으면 모든 키를 먼저 받는다)
    pub fn key(&mut self, key: &KeyEvent, sessions: &Sessions) -> Out {
        // 이어받는 중에는 수식키가 붙은 Enter도 받지 않는다 (고르기 창은 그것도 고르기로 받는다, 검토 R3)
        if key.code == KeyCode::Enter && self.busy.is_some() {
            return Out::Handled;
        }
        if let (KeyCode::Enter, Load::Unsupported(why)) = (key.code, &self.load) {
            return Out::Notify(why.clone());
        }
        if key.code == KeyCode::Enter && key.modifiers.is_empty() && self.rows.is_empty() {
            let typed = self.text().trim().to_string();
            if typed.is_empty() {
                return match &self.load {
                    Load::Loading => Out::Handled,
                    _ => Out::Notify(t!("adopt.type_id").into_owned()),
                };
            }
            return Out::Adopt { label: typed.clone(), key: typed };
        }
        match self.picker.key(key, self.rows.len()) {
            PickerOutcome::Close => Out::Close,
            PickerOutcome::Select(_) => {
                let Some(e) = self.cursor_entry().cloned() else { return Out::Handled };
                match e.porchr_session_id.as_deref() {
                    Some(id) if sessions.get(id).is_some() => Out::Go(id.to_string()),
                    // 목록에 없는 세션: 지우는 중이라 그 claude가 아직 이 대화를 쓴다 (ADR-0038 "추가")
                    Some(id) => Out::Notify(t!("adopt.owner_leaving", id = crate::sessions::short(id)).into_owned()),
                    None => Out::Adopt { label: entry_label(&e), key: e.agent_session_id.clone() },
                }
            }
            PickerOutcome::Handled => {
                self.refresh(sessions);
                Out::Handled
            }
        }
    }

    /// 붙여 넣은 글 (한 줄로: 세션 id를 붙여 넣는 일이 많다)
    pub fn paste(&mut self, text: &str, sessions: &Sessions) {
        let one: String = text.split(['\n', '\r']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        self.picker.filter.insert_str(&one);
        self.picker.cursor = 0;
        self.refresh(sessions);
    }

    /// `~/경로` (집 폴더 아래면)
    pub fn tilde(&self, path: &str) -> String {
        tilde_with(self.home.as_deref(), path)
    }

    /// 줄의 폴더: 지금 폴더면 `.`, 그 아래면 `./아래`, 아니면 `~/경로`
    pub fn folder(&self, cwd: &str) -> String {
        if cwd == self.base {
            return ".".into();
        }
        match cwd.strip_prefix(self.base.trim_end_matches('/')).and_then(|r| r.strip_prefix('/')) {
            Some(rest) => format!("./{rest}"),
            None => self.tilde(cwd),
        }
    }
}

/// 열고 있는 프로세스 한 줄: `pid 123 · interactive · cli · ~/폴더` (그 CLI가 적은 그대로)
pub fn open_text(o: &AgentSessionOpen, tilde: impl Fn(&str) -> String) -> String {
    let mut parts = vec![format!("pid {}", o.pid)];
    parts.extend(o.kind.clone());
    parts.extend(o.entrypoint.clone());
    parts.extend(o.cwd.as_deref().map(tilde));
    parts.join(" · ")
}

/// fork 오류의 알림 글 (`session.fork`): 턴 도중·아직 대화 없음·옛 코어는 까닭을, 그 밖은 코어 글 그대로
pub fn fork_error_text(code: Option<i64>, message: &str, session_id: &str) -> String {
    use porchr_proto::rpc::code;
    let id = crate::sessions::short(session_id);
    match code {
        Some(code::SESSION_BUSY) => t!("app.fork_busy", id = id).into_owned(),
        Some(code::INVALID_PARAMS) => t!("app.fork_no_conversation", id = id).into_owned(),
        Some(code::METHOD_NOT_FOUND) => t!("app.fork_unsupported").into_owned(),
        _ => t!("app.fork_failed", id = id, error = message).into_owned(),
    }
}

impl UiState {
    /// 이어받기의 답 (ADR-0038). 창이 이 이어받기를 기다리고 있었으면: 이어받았으면(fork도) 그 세션으로, 다른 porchr 세션이 가졌으면 그
    /// 세션으로, porchr 밖에서 열려 있으면 충돌 창. 창을 닫았거나 다른 이어받기를 걸었으면(늦은 답) 화면은 그대로 두고 알리기만 한다
    /// (보던 세션을 몰래 바꾸지 않고, 그 사이 연 다른 확인 창을 덮지 않는다, 검토 R1). 실패하면 창은 남는다
    pub fn adopt_answered(&mut self, asked: Asked, answer: Result<AdoptResult, RpcFail>) -> Vec<Effect> {
        let waiting = self.adopt.as_ref().and_then(|a| a.busy.as_ref()).is_some_and(|(t, _)| *t == asked.ticket);
        if waiting {
            if let Some(ap) = self.adopt.as_mut() {
                ap.busy = None;
            }
        }
        let label = asked.label.as_str();
        let name_of = |s: &Self, id: &str| s.sessions.get(id).map(crate::sessions::label).unwrap_or_else(|| crate::sessions::short(id));
        match answer {
            Ok(r) => match (r.status, r.session_id) {
                (AdoptStatus::Adopted | AdoptStatus::Forked, Some(id)) => {
                    let short = crate::sessions::short(&id);
                    let msg = if r.status == AdoptStatus::Forked { t!("app.adopted_fork", name = label, id = short) } else { t!("app.adopted", name = label, id = short) };
                    if waiting {
                        self.adopt = None;
                        self.notify(msg);
                        vec![Effect::SwitchSession(id)]
                    } else {
                        let hint = self.hint(crate::keymap::Action::SessionPick, &t!("app.hint_go"));
                        self.notify(format!("{msg}{hint}"));
                        vec![]
                    }
                }
                (AdoptStatus::Taken, Some(id)) if id == self.session_id => {
                    if waiting {
                        self.adopt = None;
                    }
                    self.notify(t!("adopt.owner_is_here"));
                    vec![]
                }
                (AdoptStatus::Taken, Some(id)) => {
                    let owner = name_of(self, &id);
                    if waiting {
                        self.adopt = None;
                        self.notify(t!("app.adopt_taken", name = label, owner = owner));
                        vec![Effect::SwitchSession(id)]
                    } else {
                        self.notify(t!("app.adopt_taken_later", name = label, owner = owner));
                        vec![]
                    }
                }
                (AdoptStatus::OpenElsewhere, _) if waiting && self.confirm.is_none() => {
                    self.adopt_conflict(&asked.agent, &asked.key, label, asked.cwd.clone(), &r.agent_session_id, r.open.as_ref());
                    vec![]
                }
                (AdoptStatus::OpenElsewhere, _) => {
                    let home = std::env::var("HOME").ok();
                    let who = r.open.as_ref().map(|o| open_text(o, |p| tilde_with(home.as_deref(), p))).unwrap_or_else(|| t!("adopt.open_unknown").into_owned());
                    self.warn(t!("app.adopt_open_later", name = label, who = who));
                    vec![]
                }
                (status, id) => {
                    let status = serde_json::to_value(status).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| "?".into());
                    self.error(t!("app.adopt_unknown", status = status, id = id.as_deref().unwrap_or("-")));
                    vec![]
                }
            },
            Err((code, message)) => {
                let msg = match code {
                    Some(porchr_proto::rpc::code::METHOD_NOT_FOUND) => t!("app.adopt_unsupported").into_owned(),
                    _ => t!("app.adopt_failed", name = label, error = message).into_owned(),
                };
                self.error(msg);
                vec![]
            }
        }
    }

    /// 이어받기 창을 연다. 목록은 코어에 묻는다 (뒤에서, 답은 `adopt_loaded`)
    pub(crate) fn open_adopt(&mut self) -> Option<Effect> {
        let agent = self.sessions.get(&self.session_id).map(|i| i.agent.clone()).unwrap_or_else(|| "claude".into());
        self.adopt = Some(AdoptPick::new(&agent, &self.cwd, std::env::var("HOME").ok()));
        Some(Effect::LoadAgentSessions(agent))
    }

    /// 코어가 준 목록 (창이 닫혔으면 버린다)
    pub fn adopt_loaded(&mut self, load: Load) {
        if let Some(ap) = self.adopt.as_mut() {
            ap.loaded(load, &self.sessions);
        }
    }

    /// 이어받기 창이 열려 있으면 먼저 받는 키 (모든 키)
    pub(crate) fn adopt_key(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        let ap = self.adopt.as_mut()?;
        Some(match ap.key(key, &self.sessions) {
            Out::Handled => vec![],
            Out::Close => {
                self.adopt = None;
                vec![]
            }
            Out::Go(id) => {
                self.adopt = None;
                if id == self.session_id {
                    self.notify(t!("adopt.owner_is_here"));
                    vec![]
                } else {
                    vec![Effect::SwitchSession(id)]
                }
            }
            Out::Adopt { key, label } => {
                // 기록을 읽지 못했으면 친 id는 지금 폴더의 세션으로 (기록에서 찾으면 코어는 이 폴더를 쓰지 않는다, ADR-0038 "추가")
                let cwd = (ap.unreadable().is_some()).then(|| ap.base.clone());
                vec![Effect::Adopt { agent: ap.agent.clone(), key, label, fork: false, cwd }]
            }
            Out::Notify(m) => {
                self.notify(m);
                vec![]
            }
        })
    }

    /// 이어받기 창에 붙여 넣는다
    pub fn adopt_paste(&mut self, text: &str) -> bool {
        match self.adopt.as_mut() {
            Some(ap) => {
                ap.paste(text, &self.sessions);
                true
            }
            None => false,
        }
    }

    /// 충돌 창 (ADR-0038 결정 4): 이어받으려는 에이전트 세션이 porchr 밖에서 열려 있다. y·Enter 그 프로세스를 닫은 뒤 다시,
    /// f fork(원래 세션은 그대로 두고 그 대화를 이어받은 새 대화로), n·Esc 그만 (아무것도 만들지 않았다). porchr는 남의 프로세스를 끄지 않는다
    pub fn adopt_conflict(&mut self, agent: &str, key: &str, label: &str, cwd: Option<String>, agent_session_id: &str, open: Option<&AgentSessionOpen>) {
        let short = crate::sessions::short(agent_session_id);
        let home = std::env::var("HOME").ok();
        let tilde = |p: &str| tilde_with(home.as_deref(), p);
        let who = open.map(|o| open_text(o, tilde)).unwrap_or_else(|| t!("adopt.open_unknown").into_owned());
        let again = |fork| Effect::Adopt { agent: agent.to_string(), key: key.to_string(), label: label.to_string(), fork, cwd: cwd.clone() };
        self.open_confirm(Confirm {
            kind: "adopt_open",
            title: t!("adopt.conflict_title").into_owned(),
            lines: vec![t!("adopt.conflict_line", name = label, id = short, who = who).into_owned(), String::new(), t!("adopt.conflict_why").into_owned()],
            yes: vec![again(false)],
            alt: Some(vec![again(true)]),
            hint: Some(t!("adopt.conflict_hint").into_owned()),
            alt_keys: Some(ALT_FORK),
            ..Default::default()
        });
    }

    /// 이어 가기가 막혔다 (`prompt`가 `AGENT_SESSION_OPEN`, ADR-0038 결정 4): 그 대화가 porchr 밖에서 열려 있다. 코어 글(pid·폴더) 그대로.
    /// y·Enter 그 프로세스를 닫은 뒤 다시 보내기, f 이 세션을 fork해서 그 글을 새 세션에 보내기, n·Esc 그만 (글은 입력창에 남는다)
    pub fn prompt_conflict(&mut self, text: String, message: String) {
        self.open_confirm(Confirm {
            kind: "prompt_open",
            title: t!("adopt.conflict_title").into_owned(),
            lines: vec![message],
            yes: vec![Effect::Prompt(text.clone())],
            alt: Some(vec![Effect::ForkSession { session_id: self.session_id.clone(), then_prompt: Some(text) }]),
            hint: Some(t!("adopt.prompt_conflict_hint").into_owned()),
            alt_keys: Some(ALT_FORK),
            ..Default::default()
        });
    }
}

fn tilde_with(home: Option<&str>, path: &str) -> String {
    match home.filter(|h| !h.is_empty()) {
        Some(h) if path == h => "~".into(),
        Some(h) => match path.strip_prefix(h).filter(|rest| rest.starts_with('/')) {
            Some(rest) => format!("~{rest}"),
            None => path.to_string(),
        },
        None => path.to_string(),
    }
}

/// 항목의 보이는 이름: 그 CLI가 보이는 이름 → 첫 글 → id 8자
pub fn entry_label(e: &AgentSessionEntry) -> String {
    e.title.clone().or_else(|| e.first_prompt.as_deref().map(|p| p.lines().next().unwrap_or("").to_string()).filter(|p| !p.is_empty())).unwrap_or_else(|| crate::sessions::short(&e.agent_session_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyModifiers;

    fn entry(id: &str, cwd: &str, title: Option<&str>) -> AgentSessionEntry {
        AgentSessionEntry {
            agent_session_id: id.into(),
            cwd: cwd.into(),
            title: title.map(String::from),
            first_prompt: Some(format!("{id}의 첫 글")),
            git_branch: None,
            created_ts: None,
            modified_ts: 0,
            porchr_session_id: None,
            open: None,
        }
    }

    fn k(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    fn pick(entries: Vec<AgentSessionEntry>) -> AdoptPick {
        let mut p = AdoptPick::new("claude", "/w/here", Some("/home/u".into()));
        p.loaded(Load::Ready(AgentSessionListResult { sessions: entries, ..Default::default() }), &Sessions::default());
        p
    }

    #[test]
    fn this_folder_and_below_come_first_then_others_in_their_order() {
        let p = pick(vec![entry("o1", "/w/other", Some("다른 곳")), entry("h1", "/w/here/sub", None), entry("x", "/w/here-not", None), entry("h2", "/w/here", Some("여기"))]);
        let ids: Vec<&str> = p.rows.iter().map(|i| p.entries()[*i].agent_session_id.as_str()).collect();
        assert_eq!(ids, ["h1", "h2", "o1", "x"], "/w/here-not은 /w/here 아래가 아니다");
        assert_eq!((p.folder("/w/here"), p.folder("/w/here/sub"), p.folder("/home/u/x")), (".".into(), "./sub".into(), "~/x".into()));
    }

    #[test]
    fn enter_adopts_the_row_goes_to_the_owner_or_adopts_what_was_typed() {
        let mut owned = entry("a2", "/w/here", Some("가진 것"));
        owned.porchr_session_id = Some("p-gone".into());
        let mut p = pick(vec![entry("a1", "/w/here", Some("바깥")), owned]);
        let s = Sessions::default();
        assert_eq!(p.key(&k(KeyCode::Enter), &s), Out::Adopt { key: "a1".into(), label: "바깥".into() });
        p.key(&k(KeyCode::Down), &s);
        assert!(matches!(p.key(&k(KeyCode::Enter), &s), Out::Notify(m) if m.contains("p-gone")), "가진 세션이 목록에 없으면 지우는 중");
        for c in "없는-id".chars() {
            p.key(&k(KeyCode::Char(c)), &s);
        }
        assert!(p.rows.is_empty());
        assert_eq!(p.key(&k(KeyCode::Enter), &s), Out::Adopt { key: "없는-id".into(), label: "없는-id".into() }, "맞는 줄이 없으면 친 글로");
        p.busy = Some((1, "x".into()));
        assert_eq!(p.key(&k(KeyCode::Enter), &s), Out::Handled, "이어받는 중에는 Enter를 받지 않는다");
        assert_eq!(p.key(&k(KeyCode::Esc), &s), Out::Close);
    }

    #[test]
    fn filter_matches_id_folder_and_first_prompt() {
        let mut p = pick(vec![entry("aaaa-1111", "/w/here", Some("하나")), entry("bbbb-2222", "/w/other", None)]);
        let s = Sessions::default();
        for c in "2222".chars() {
            p.key(&k(KeyCode::Char(c)), &s);
        }
        assert_eq!(p.cursor_entry().map(|e| e.agent_session_id.as_str()), Some("bbbb-2222"));
        assert_eq!(entry_label(p.cursor_entry().unwrap()), "bbbb-2222의 첫 글", "이름이 없으면 첫 글");
    }

    /// 창을 열면 목록을 묻고, 줄 Enter는 이어받기 (기록을 못 읽었으면 지금 폴더를 같이), 가진 세션 줄은 그 세션으로, 그린 창에 표시
    #[test]
    fn window_keys_effects_and_drawing() {
        use porchr_proto::SessionState::Idle;
        let mut s = UiState::new("s".into(), "/w/here".into(), None);
        s.sessions.set_all(vec![crate::sessions::tests::info("s", Idle, 1, 1), crate::sessions::tests::info("p-own", Idle, 1, 1)]);
        assert_eq!(s.open_adopt(), Some(Effect::LoadAgentSessions("claude".into())));
        let mut owned = entry("a2", "/w/other", Some("가진 것"));
        owned.porchr_session_id = Some("p-own".into());
        let mut open = entry("a3", "/w/here", Some("열린 것"));
        open.open = Some(AgentSessionOpen { pid: 4242, kind: Some("interactive".into()), entrypoint: Some("cli".into()), cwd: Some("/w/here".into()) });
        s.adopt_loaded(Load::Ready(AgentSessionListResult { sessions: vec![entry("a1", "/w/here", Some("바깥")), owned, open], skipped: 2, ..Default::default() }));
        let scr = crate::view::screen(&mut s, 100, 30);
        assert!(scr.contains("에이전트 세션 이어받기 · Claude Code"), "{scr}");
        assert!(scr.contains("열린 것") && scr.contains("열림 pid 4242"), "{scr}");
        assert!(scr.contains("porchr 세션 p-own"), "가진 porchr 세션 이름: {scr}");
        assert_eq!(tail_col(&scr, "바깥"), tail_col(&scr, "열린 것"), "폴더·때 칸은 줄마다 같은 자리: {scr}");
        assert!(scr.contains("건너뛴 기록 2"), "{scr}");
        assert_eq!(s.adopt_key(&k(KeyCode::Enter)), Some(vec![Effect::Adopt { agent: "claude".into(), key: "a1".into(), label: "바깥".into(), fork: false, cwd: None }]));
        s.adopt.as_mut().unwrap().busy = Some((1, "바깥".into()));
        assert!(crate::view::screen(&mut s, 100, 30).contains("이어받는 중: 바깥"));
        let shift_enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT);
        assert_eq!(s.adopt_key(&shift_enter), Some(vec![]), "이어받는 중에는 수식키가 붙은 Enter도 받지 않는다 (검토 R3)");
        s.adopt.as_mut().unwrap().busy = None;
        for _ in 0..2 {
            s.adopt_key(&k(KeyCode::Down));
        }
        assert_eq!(s.adopt_key(&k(KeyCode::Enter)), Some(vec![Effect::SwitchSession("p-own".into())]), "가진 porchr 세션으로 (다른 폴더라 맨 아래)");
        assert!(s.adopt.is_none());
        s.open_adopt();
        s.adopt_loaded(Load::Ready(AgentSessionListResult { unreadable: Some("폴더 없음".into()), ..Default::default() }));
        assert!(crate::view::screen(&mut s, 100, 30).contains("기록을 읽지 못했다 (폴더 없음)"));
        for c in "abcd-1".chars() {
            s.adopt_key(&k(KeyCode::Char(c)));
        }
        assert_eq!(s.adopt_key(&k(KeyCode::Enter)), Some(vec![Effect::Adopt { agent: "claude".into(), key: "abcd-1".into(), label: "abcd-1".into(), fork: false, cwd: Some("/w/here".into()) }]), "기록을 못 읽었으면 지금 폴더");
    }

    /// 그 이름이 든 줄에서 폴더·때 칸(` · 01-01`)이 시작하는 화면 폭
    fn tail_col(scr: &str, name: &str) -> Option<usize> {
        use unicode_width::UnicodeWidthStr;
        let l = scr.lines().find(|l| l.contains(name))?;
        let b = l.find(" · 01-01")?;
        let start = l[..b].trim_end_matches(|c: char| c != ' ').len();
        Some(l[..start].width())
    }

    /// 충돌 창 (ADR-0038 결정 4): 이어받기는 y 다시·f fork, 막힌 질문은 y 다시 보내기·f fork해서 보내기
    #[test]
    fn conflict_windows() {
        use crate::overlay::ConfirmOutcome;
        let mut s = UiState::new("s".into(), "/w".into(), None);
        let o = AgentSessionOpen { pid: 7, kind: Some("interactive".into()), entrypoint: Some("cli".into()), cwd: Some("/w".into()) };
        s.adopt_conflict("claude", "a1", "바깥", None, "aaaa1111-x", Some(&o));
        let c = s.confirm.as_ref().unwrap();
        assert!(c.lines[0].contains("바깥 (aaaa1111)") && c.lines[0].contains("pid 7 · interactive · cli · /w"), "{:?}", c.lines);
        assert_eq!(c.yes, vec![Effect::Adopt { agent: "claude".into(), key: "a1".into(), label: "바깥".into(), fork: false, cwd: None }]);
        assert_eq!(c.alt, Some(vec![Effect::Adopt { agent: "claude".into(), key: "a1".into(), label: "바깥".into(), fork: true, cwd: None }]));
        assert_eq!(c.key(&k(KeyCode::Char('f'))), ConfirmOutcome::Alt);
        s.prompt_conflict("막힌 질문".into(), "이어 가지 않았다: …".into());
        let c = s.confirm.as_ref().unwrap();
        assert_eq!(c.yes, vec![Effect::Prompt("막힌 질문".into())]);
        assert_eq!(c.alt, Some(vec![Effect::ForkSession { session_id: "s".into(), then_prompt: Some("막힌 질문".into()) }]));
    }

    fn asked(ticket: u64) -> Asked {
        Asked { ticket, agent: "claude".into(), key: "a1".into(), label: "바깥".into(), fork: false, cwd: None }
    }

    fn answer(status: AdoptStatus, id: Option<&str>) -> Result<AdoptResult, RpcFail> {
        Ok(AdoptResult { status, session_id: id.map(String::from), agent_session_id: "aaaa1111-x".into(), open: None })
    }

    /// 이어받기의 답 (ADR-0038, 검토 R1·R4·R8·R11): 창이 그 이어받기를 기다리고 있을 때만 화면을 옮기고 충돌 창을 띄운다.
    /// 늦은 답(창을 닫았다·다른 이어받기를 걸었다)은 알리기만 하고 다른 확인 창을 덮지 않는다
    #[test]
    fn adopt_answers_move_the_screen_only_for_the_one_being_waited_for() {
        use porchr_proto::SessionState::Idle;
        let mut s = UiState::new("s".into(), "/w".into(), None);
        s.sessions.set_all(vec![crate::sessions::tests::info("s", Idle, 1, 1), crate::sessions::tests::info("own-0001", Idle, 1, 1)]);
        let wait = |s: &mut UiState, t: u64| {
            s.open_adopt();
            s.adopt.as_mut().unwrap().busy = Some((t, "바깥".into()));
        };
        wait(&mut s, 1);
        assert_eq!(s.adopt_answered(asked(1), answer(AdoptStatus::Adopted, Some("new-0001"))), vec![Effect::SwitchSession("new-0001".into())]);
        assert!(s.adopt.is_none() && s.notice.as_ref().is_some_and(|(m, _)| m.contains("이어받았다: 바깥 → 세션 new-0001")));
        // 닫은 뒤 온 답: 화면은 그대로, 알리기만
        assert_eq!(s.adopt_answered(asked(2), answer(AdoptStatus::Forked, Some("new-0002"))), vec![]);
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("fork해서 이어받았다")), "{:?}", s.notice);
        // 다른 이어받기를 기다리는 창: 앞 답이 그것의 "이어받는 중"을 풀지 않는다 (검토 R1 c)
        wait(&mut s, 4);
        assert_eq!(s.adopt_answered(asked(3), answer(AdoptStatus::Adopted, Some("new-0003"))), vec![]);
        assert_eq!(s.adopt.as_ref().and_then(|a| a.busy.clone()), Some((4, "바깥".into())));
        // 가진 세션이 지금 세션이면 움직이지 않고 그렇게 알린다 (검토 R4)
        assert_eq!(s.adopt_answered(asked(4), answer(AdoptStatus::Taken, Some("s"))), vec![]);
        assert!(s.adopt.is_none() && s.notice.as_ref().is_some_and(|(m, _)| m.contains("지금 세션이 이미")));
        wait(&mut s, 5);
        assert_eq!(s.adopt_answered(asked(5), answer(AdoptStatus::Taken, Some("own-0001"))), vec![Effect::SwitchSession("own-0001".into())]);
        // 열려 있다: 기다리던 것이면 충돌 창, 다른 확인 창이 떠 있으면 덮지 않고 알리기만 (검토 R1 b)
        wait(&mut s, 6);
        assert_eq!(s.adopt_answered(asked(6), answer(AdoptStatus::OpenElsewhere, None)), vec![]);
        assert!(s.confirm.as_ref().is_some_and(|c| c.alt_keys == Some(crate::overlay::ALT_FORK)), "충돌 창");
        s.confirm = Some(Confirm { title: "지우기".into(), yes: vec![Effect::DeleteSessions(vec!["x".into()])], ..Default::default() });
        s.adopt.as_mut().unwrap().busy = Some((7, "바깥".into()));
        s.adopt_answered(asked(7), answer(AdoptStatus::OpenElsewhere, None));
        assert_eq!(s.confirm.as_ref().map(|c| c.yes.clone()), Some(vec![Effect::DeleteSessions(vec!["x".into()])]), "지우기 확인 창은 그대로");
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("porchr 밖에서 열려 있다")), "{:?}", s.notice);
        s.confirm = None;
        // 모르는 답·답에 세션이 없음은 오류 (검토 R8), 옛 코어·코어 오류 글
        s.adopt_answered(asked(7), answer(AdoptStatus::Adopted, None));
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("상태 adopted, 세션 -")), "{:?}", s.notice);
        s.adopt_answered(asked(7), answer(AdoptStatus::Unknown, Some("z")));
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("알 수 없다")));
        s.adopt_answered(asked(7), Err((Some(porchr_proto::rpc::code::METHOD_NOT_FOUND), "Method not found".into())));
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("옛 코어")));
        s.adopt_answered(asked(7), Err((Some(porchr_proto::rpc::code::AGENT_SESSION_TAKEN), "이어받지 않았다: 지우는 중인 …".into())));
        assert!(s.notice.as_ref().is_some_and(|(m, _)| m.contains("바깥을 이어받지 못했다: 이어받지 않았다: 지우는 중인")), "코어 글 그대로: {:?}", s.notice);
    }

    /// fork 오류 글 (검토 R11): 턴 도중·아직 대화 없음·옛 코어는 까닭, 그 밖은 코어 글 그대로
    #[test]
    fn fork_error_texts() {
        use porchr_proto::rpc::code;
        assert!(fork_error_text(Some(code::SESSION_BUSY), "busy", "abcdefgh-1").contains("턴 도중"));
        assert!(fork_error_text(Some(code::INVALID_PARAMS), "x", "abcdefgh-1").contains("아직 대화가 없다"));
        assert!(fork_error_text(Some(code::METHOD_NOT_FOUND), "x", "abcdefgh-1").contains("옛 코어"));
        let missing = fork_error_text(Some(code::AGENT_SESSION_MISSING), "fork하지 않았다: fork할 에이전트 대화 …의 기록이 없다", "abcdefgh-1");
        assert!(missing.contains("abcdefgh") && missing.contains("기록이 없다"), "{missing}");
    }

    /// 옛 코어 (검토 R5): 목록 자리에 그 까닭만, Enter는 이어받으려 하지 않는다
    #[test]
    fn old_core_does_not_offer_typed_ids() {
        let s = Sessions::default();
        let mut p = AdoptPick::new("claude", "/w", None);
        p.loaded(Load::Unsupported("옛 코어".into()), &s);
        for c in "abcd".chars() {
            p.key(&k(KeyCode::Char(c)), &s);
        }
        assert_eq!(p.key(&k(KeyCode::Enter), &s), Out::Notify("옛 코어".into()));
    }

    #[test]
    fn loading_enter_waits_and_empty_text_asks_for_an_id() {
        let mut p = AdoptPick::new("claude", "/w", None);
        let s = Sessions::default();
        assert_eq!(p.key(&k(KeyCode::Enter), &s), Out::Handled);
        p.loaded(Load::Failed("옛 코어".into()), &s);
        assert!(matches!(p.key(&k(KeyCode::Enter), &s), Out::Notify(_)));
    }
}
