//! 세션 찾기 창 (단계 6-2, ADR-0026 5번): 세션을 넘어 코어 색인(`search.query`)에서 찾는다. 세션 안 찾기(`/`)는 search.rs다.
//!
//! - 위에 입력 줄, 아래 결과 줄 (고르기 창과 같은 모양, 글 편집 키도 고르기 창 것: Ctrl+W 낱말 지우기, Ctrl+C 다 지우기)
//! - 치고 [`DEBOUNCE`]만큼 멈추면 묻는다. 빈 말이면 묻지 않고 비운다
//! - Ctrl+N/P·↑↓ 옮기기, Enter 가기, Esc 닫기, Ctrl+T 이 폴더 아래만 ↔ 모든 세션 (처음은 모든 세션)
//! - 닫아도 말·결과·커서는 남는다: 다시 열면 그대로다 (다시 묻지 않는다. 오류였거나 색인 중이라 덜 찾았으면 다시 묻는다).
//!   세션을 바꿔도 남고, porchr-ui를 끄면 사라진다. 붙여 넣은 글은 입력 줄에 한 줄로
//! - 늦게 온 옛 답은 버린다 (묻을 때마다 차례 번호를 올린다)
//! - 세션 id로 (로드맵 T10): 말이 세션 id의 앞 4글자 이상(또는 전체 id)이면 그 세션 줄을 결과 맨 위에 둔다
//!   (`porchr ui <id 앞자리>`와 같은 규칙). Enter로 그 세션으로. Ctrl+T 범위를 따른다. 맞추는 곳은 코어가 준 세션 목록이라
//!   코어에 묻지 않고 치는 대로 바로 보인다. 기록 찾기(`search.query`)는 그대로 같이 한다 (id를 적은 메시지·보드도 나온다)

use crate::sessions::{Picker, PickerOutcome};
use porchr_proto::rpc::{SearchHit, SearchKind, SearchParams, SearchResult};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};

/// 치고 이만큼 멈추면 묻는다
pub const DEBOUNCE: Duration = Duration::from_millis(150);

/// 어디서 찾나
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    /// 모든 세션
    #[default]
    All,
    /// 지금 세션의 폴더와 그 아래에서 일한 세션만
    Here,
}

/// 코어에 물을 것 (app.rs가 `search.query`로 보낸다)
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub gen: u64,
    pub query: String,
    /// 이 폴더 아래만
    pub cwd: Option<String>,
}

impl Request {
    /// 모든 종류, 결과 수는 코어 기본(200)
    pub fn params(&self) -> SearchParams {
        SearchParams { query: self.query.clone(), cwd: self.cwd.clone(), ..Default::default() }
    }
}

/// 키 하나의 결과
#[derive(Debug, PartialEq)]
pub enum KeyOut {
    Handled,
    /// 이 결과로 간다 (창은 닫혔다)
    Go(Box<SearchHit>),
    /// 세션 id 줄: 그 세션으로 간다 (창은 닫혔다)
    Session(String),
}

/// 세션 id 앞자리로 볼 최소 글자 수 (코어 `resolve`와 같다)
pub const ID_MIN: usize = 4;

/// 지금 보이는 결과가 무엇으로 찾은 것인가
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub query: String,
    pub scope: Scope,
    /// 이 폴더 아래만이면 그 폴더
    pub cwd: Option<String>,
}

#[derive(Debug, Default)]
pub struct SearchAll {
    pub open: bool,
    /// 입력 줄과 커서
    pub picker: Picker,
    pub scope: Scope,
    pub hits: Vec<SearchHit>,
    pub more: bool,
    pub indexing: bool,
    /// 묻지 못했다 (창 안 한 줄)
    pub error: Option<String>,
    /// 보이는 결과가 무엇으로 찾은 것인가 (아직 묻지 않았으면 None)
    pub shown: Option<Shown>,
    /// 마지막으로 물은 것의 차례 번호와 무엇으로 물었나
    gen: u64,
    asked: Option<Shown>,
    /// 이때 묻는다
    due: Option<Instant>,
    /// 맨 위에 보이는 결과 (view가 커서가 보이게 고친다)
    pub top: usize,
}

impl SearchAll {
    /// 창을 연다. `text`가 있으면 그 말로 바로 찾고(`Space sw`), 없으면 지난 것 그대로다.
    /// 아직 묻지 않은 말이 있거나, 이 폴더 아래만인데 지금 폴더가 지난 결과의 폴더와 다르면(세션을 바꿨으면) 바로 묻는다
    pub fn open(&mut self, text: Option<&str>, cwd: &str, now: Instant) {
        self.open = true;
        if let Some(t) = text {
            let one_line: String = t.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
            self.picker.filter.set_text(&one_line);
            self.picker.cursor = 0;
            self.due = Some(now);
            return;
        }
        // 오류였거나 색인 중이라 덜 찾은 결과도 다시 묻는다 (그동안 코어가 다시 붙었거나 색인을 다 만들었을 수 있다)
        let stale = if self.query().trim().is_empty() {
            self.shown.is_some()
        } else {
            self.shown.as_ref() != Some(&self.wanted(cwd)) || self.error.is_some() || self.indexing
        };
        if stale {
            self.due = Some(now);
        }
    }

    /// 닫는다 (말·결과·커서는 남는다). 아직 묻지 않은 말은 묻지 않는다
    pub fn close(&mut self) {
        self.open = false;
        self.due = None;
    }

    pub fn query(&self) -> &str {
        self.picker.filter.text()
    }

    /// 지금 말·범위로 물으면 무엇으로 찾은 결과가 되나
    fn wanted(&self, cwd: &str) -> Shown {
        Shown { query: self.query().to_string(), scope: self.scope, cwd: (self.scope == Scope::Here).then(|| cwd.to_string()) }
    }

    /// 말이 세션 id 앞자리면 그 세션들 (로드맵 T10): 빈칸 없는 한 말, 4글자 이상, 대소문자 무시. 겹치면 모두.
    /// 이 폴더 아래만이면 `cwd`와 그 아래 폴더의 세션만 (경로 조각 단위, 코어 `search.query`와 같다). 최근에 움직인 것이 위
    pub fn id_matches<'a>(&self, sessions: &'a crate::sessions::Sessions, cwd: &str) -> Vec<&'a porchr_proto::SessionInfo> {
        let q = self.query().trim().to_lowercase();
        if q.chars().count() < ID_MIN || q.contains(char::is_whitespace) {
            return vec![];
        }
        let mut v: Vec<&porchr_proto::SessionInfo> = sessions
            .list
            .iter()
            .filter(|i| i.session_id.to_lowercase().starts_with(&q))
            .filter(|i| self.scope == Scope::All || std::path::Path::new(&i.cwd).starts_with(cwd))
            .collect();
        v.sort_by_key(|i| std::cmp::Reverse(i.updated_ts.unwrap_or(i.created_ts)));
        v
    }

    /// 열려 있을 때 키 하나 (모든 키를 먼저 받는다). `ids`는 결과 맨 위에 보이는 세션 id 줄 ([`Self::id_matches`])
    pub fn key(&mut self, key: &KeyEvent, now: Instant, ids: &[String]) -> KeyOut {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && matches!(key.code, KeyCode::Char('t' | 'ㅅ')) {
            self.scope = match self.scope {
                Scope::All => Scope::Here,
                Scope::Here => Scope::All,
            };
            self.picker.cursor = 0;
            self.due = Some(now);
            return KeyOut::Handled;
        }
        let before = self.query().to_string();
        match self.picker.key(key, ids.len() + self.hits.len()) {
            PickerOutcome::Close => self.close(),
            PickerOutcome::Select(i) if i < ids.len() => {
                self.close();
                return KeyOut::Session(ids[i].clone());
            }
            PickerOutcome::Select(i) => {
                let hit = self.hits[i - ids.len()].clone();
                self.close();
                return KeyOut::Go(Box::new(hit));
            }
            PickerOutcome::Handled => {
                if self.query() != before {
                    self.due = Some(now + DEBOUNCE);
                }
            }
        }
        KeyOut::Handled
    }

    /// 열려 있으면 붙여 넣은 글을 입력 줄에 (한 줄로) 넣고 true
    pub fn paste(&mut self, text: &str, now: Instant) -> bool {
        if !self.open {
            return false;
        }
        let one_line: String = text.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
        self.picker.filter.insert_str(&one_line);
        self.picker.cursor = 0;
        self.due = Some(now + DEBOUNCE);
        true
    }

    /// 다음에 깨어나야 할 때 (물을 때)
    pub fn deadline(&self) -> Option<Instant> {
        self.due
    }

    /// 물을 때가 되었으면 물을 것. 빈 말이면 묻지 않고 결과를 비운다. `cwd`는 지금 세션의 폴더
    pub fn fire(&mut self, now: Instant, cwd: &str) -> Option<Request> {
        if self.due.is_none_or(|d| d > now) {
            return None;
        }
        self.due = None;
        // 앞서 물은 것의 답은 이제 받지 않는다
        self.gen += 1;
        if self.query().trim().is_empty() {
            self.hits.clear();
            self.more = false;
            self.indexing = false;
            self.error = None;
            self.shown = None;
            self.asked = None;
            self.picker.cursor = 0;
            self.top = 0;
            return None;
        }
        let want = self.wanted(cwd);
        let r = Request { gen: self.gen, query: want.query.clone(), cwd: want.cwd.clone() };
        self.asked = Some(want);
        Some(r)
    }

    /// 코어의 답. 마지막으로 물은 것의 답만 받는다
    pub fn receive(&mut self, gen: u64, result: Result<SearchResult, String>) {
        if gen != self.gen || self.asked.is_none() {
            return;
        }
        match result {
            Ok(r) => {
                self.hits = r.hits;
                self.more = r.more;
                self.indexing = r.indexing;
                self.error = None;
            }
            Err(e) => {
                self.hits.clear();
                self.more = false;
                self.indexing = false;
                self.error = Some(e);
            }
        }
        self.shown = self.asked.clone();
        self.picker.cursor = 0;
        self.top = 0;
    }
}

impl crate::state::UiState {
    /// 찾기 창에서 고른 곳으로: 이 세션이면 바로, 다른 세션이면 그리로 바꾸고 그 seq가 오면 간다
    pub(crate) fn search_all_go(&mut self, hit: SearchHit) -> Vec<crate::state::Effect> {
        let other = hit.session_id != self.session_id;
        let id = hit.session_id.clone();
        self.pending_hit = Some(hit);
        if other {
            return vec![crate::state::Effect::SwitchSession(id)];
        }
        self.try_pending_hit();
        vec![]
    }

    /// `search.sessions_word`: 커서 낱말(visual이면 고른 글)로 세션 찾기 창을 연다. 대화 창(글자 커서)과 입력창에서.
    /// 고른 글에 빈칸이 있으면 `"…"`로 묶어 한 말로 찾는다. 낱말이 없으면 지난 말 그대로 연다
    pub(crate) fn search_all_word(&mut self) {
        use crate::keymap::WinName;
        // 고른 글 (블록이면 줄마다 블록 글, 로드맵 T-2c)
        let (text, cursor, picked) = match self.focus {
            WinName::TRANSCRIPT if self.body_cursor() && !self.body.is_empty() => (self.body.text(), self.body.cursor(), self.body.visual_text()),
            WinName::INPUT => (self.input.text(), self.input.cursor(), self.input.visual_text()),
            _ => ("", 0, None),
        };
        let picked = picked.or_else(|| crate::search::word_under(text, cursor).map(|(a, b, _)| text[a..b].to_string()));
        let word = picked.map(|w| w.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|w| !w.is_empty());
        // 빈칸이 든 고른 글은 한 말로 (`porchr search "오른쪽 창"`과 같다)
        let word = word.map(|w| if w.contains(' ') && !w.contains('"') { format!("\"{w}\"") } else { w });
        let cwd = self.cwd.clone();
        self.search_all.open(word.as_deref(), &cwd, Instant::now());
    }

    /// 세션을 바꾸고 구독했을 때: 그 seq가 이 세션에 없으면 그만둔다 (`last_seq`는 구독한 때의 마지막 seq)
    pub fn check_pending_hit(&mut self, last_seq: u64) {
        self.pending_wait = last_seq;
        if self.pending_hit.as_ref().and_then(|h| h.seq).is_some_and(|s| s > last_seq) {
            self.pending_hit = None;
            self.notify(t!("search_all.not_in_session"));
        }
    }

    /// 고른 곳의 이벤트가 왔으면 간다 (이벤트를 받은 뒤, 그리기 전에 부른다)
    pub fn try_pending_hit(&mut self) {
        let Some(hit) = self.pending_hit.clone() else { return };
        if hit.session_id != self.session_id {
            self.pending_hit = None;
            return;
        }
        // 구독한 때까지의 이벤트를 다 받고, 한 번은 그린 뒤에 (본문 버퍼의 폭을 알아야 글자 커서를 둔다)
        if self.transcript.last_seq < self.pending_wait || self.body_view().width == 0 {
            return;
        }
        match self.goto_hit(&hit) {
            crate::jump::HitOutcome::NotYet => return,
            crate::jump::HitOutcome::Done => {}
            crate::jump::HitOutcome::Board(id) => self.board_show_item(&id),
            crate::jump::HitOutcome::Missing(m) => self.notify(m),
        }
        self.pending_hit = None;
    }
}

/// seq만 있는 갈 곳 (`porchr ui <id> --seq <n>`): 그 메시지 블록 처음으로 간다 (찾는 글은 바꾸지 않는다)
pub fn seq_hit(session_id: &str, seq: u64) -> SearchHit {
    SearchHit {
        session_id: session_id.into(),
        seq: Some(seq),
        kind: SearchKind::Unknown,
        ts: 0,
        cwd: String::new(),
        title: None,
        parent_tool_call_id: None,
        board_item_id: None,
        snippet: String::new(),
        matches: vec![],
    }
}

/// 블록 안에서 그 말이 나오는 곳들(`occ`, 바이트 `[s, e)`) 가운데 결과의 앞뒤 글과 가장 잘 맞는 곳. 같으면 앞의 것.
/// 앞뒤 글은 코어가 찾은 바로 그 자리에서 잘라 준 것이다 (서브에이전트에게 시킨 말이 부모의 지시 글에도 있을 때 등).
/// 빈칸 갈래는 하나로, 대소문자는 접어서 견준다. 코어가 잘라 붙인 앞뒤의 `…`는 뺀다
pub fn best_occurrence(text: &str, occ: &[(usize, usize)], hit: &SearchHit) -> Option<usize> {
    if occ.is_empty() {
        return None;
    }
    let Some(m) = hit.matches.iter().min_by_key(|m| m.start) else { return Some(0) };
    // 빈칸 갈래는 빈칸 하나로, 대소문자는 접는다
    fn norm(it: impl Iterator<Item = char>) -> Vec<char> {
        let mut out: Vec<char> = vec![];
        for c in it {
            let c = if c.is_whitespace() { ' ' } else { crate::search::fold(c) };
            if !(c == ' ' && out.last() == Some(&' ')) {
                out.push(c);
            }
        }
        out
    }
    let chars: Vec<char> = hit.snippet.chars().collect();
    let (s, e) = (m.start.min(chars.len()), m.end.min(chars.len()));
    let before = norm(chars[..s].iter().copied().skip_while(|c| *c == '…'));
    let mut after_src = &chars[e..];
    if after_src.last() == Some(&'…') {
        after_src = &after_src[..after_src.len() - 1];
    }
    let after = norm(after_src.iter().copied());
    // 견줄 만큼만 본다 (빈칸 갈래가 줄어드니 넉넉히)
    let (bn, an) = (before.len() * 3 + 16, after.len() * 3 + 16);
    let score = |&(s, e): &(usize, usize)| {
        let mut b: Vec<char> = text[..s].chars().rev().take(bn).collect();
        b.reverse();
        let b = norm(b.into_iter());
        let a = norm(text[e..].chars().take(an));
        let suffix = before.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
        let prefix = after.iter().zip(a.iter()).take_while(|(x, y)| x == y).count();
        suffix + prefix
    };
    let mut best = (0, score(&occ[0]));
    for (k, o) in occ.iter().enumerate().skip(1) {
        let sc = score(o);
        if sc > best.1 {
            best = (k, sc);
        }
    }
    Some(best.0)
}

/// 결과에서 `/` 찾는 글로 둘 말: 앞뒤 글에서 처음 칠한 곳의 글 (검색어를 다시 풀지 않는다)
pub fn hit_word(h: &SearchHit) -> Option<String> {
    let m = h.matches.iter().min_by_key(|m| m.start)?;
    let w: String = h.snippet.chars().skip(m.start).take(m.end.saturating_sub(m.start)).collect();
    (!w.trim().is_empty()).then_some(w)
}

/// 결과 줄의 종류 이름 (`porchr search`와 같다). 서브에이전트 안쪽이면 앞에 `↳`
pub fn kind_label(h: &SearchHit) -> String {
    let name = match h.kind {
        SearchKind::User => t!("search_all.kind_user"),
        SearchKind::Agent => t!("search_all.kind_agent"),
        SearchKind::Thought => t!("search_all.kind_thought"),
        SearchKind::Tool => t!("search_all.kind_tool"),
        SearchKind::Ask => t!("search_all.kind_ask"),
        SearchKind::Board => t!("search_all.kind_board"),
        SearchKind::Output => t!("search_all.kind_output"),
        SearchKind::Message => t!("search_all.kind_message"),
        SearchKind::Unknown => "?".into(),
    };
    if h.parent_tool_call_id.is_some() {
        format!("↳{name}")
    } else {
        name.to_string()
    }
}

/// 유닉스 밀리초 → 이 컴퓨터 시간대의 `MM-DD HH:MM` (`porchr search`와 같은 모양)
pub fn local_time(ms: u64) -> String {
    let secs = (ms / 1000) as libc::time_t;
    // SAFETY: localtime_r은 넘긴 tm에만 쓴다
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        return "??-?? ??:??".into();
    }
    format!("{:02}-{:02} {:02}:{:02}", tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use porchr_proto::rpc::SearchSpan;

    fn k(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }
    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }
    fn hit(session: &str, seq: u64, snippet: &str) -> SearchHit {
        SearchHit {
            session_id: session.into(),
            seq: Some(seq),
            kind: SearchKind::User,
            ts: 1_000,
            cwd: "/w".into(),
            title: None,
            parent_tool_call_id: None,
            board_item_id: None,
            snippet: snippet.into(),
            matches: vec![SearchSpan { start: 0, end: 2 }],
        }
    }
    fn result(hits: Vec<SearchHit>) -> Result<SearchResult, String> {
        Ok(SearchResult { hits, more: false, indexing: false })
    }
    impl SearchAll {
        /// 커서가 있는 결과
        fn cursor_hit(&self) -> Option<&SearchHit> {
            self.hits.get(self.picker.cursor.min(self.hits.len().checked_sub(1)?))
        }
    }
    fn typed(s: &mut SearchAll, text: &str, now: Instant) {
        for c in text.chars() {
            assert_eq!(s.key(&k(KeyCode::Char(c)), now, &[]), KeyOut::Handled);
        }
    }

    #[test]
    fn typing_asks_after_a_pause_and_typing_again_waits_again() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        s.open(None, "/w", t0);
        assert!(s.open);
        assert_eq!(s.deadline(), None, "아무것도 치지 않았으면 묻지 않는다");
        typed(&mut s, "코끼", t0);
        assert_eq!(s.deadline(), Some(t0 + DEBOUNCE), "치고 멈추면 묻는다");
        assert!(s.fire(t0 + DEBOUNCE / 2, "/w").is_none(), "아직이다");
        let t1 = t0 + DEBOUNCE / 2;
        typed(&mut s, "리", t1);
        assert_eq!(s.deadline(), Some(t1 + DEBOUNCE), "다시 치면 미룬다");
        let r = s.fire(t1 + DEBOUNCE, "/w").expect("묻는다");
        assert_eq!(r.query, "코끼리");
        assert_eq!(r.cwd, None, "처음은 모든 세션");
        let p = r.params();
        assert_eq!((p.query.as_str(), p.cwd, p.session_id, p.limit), ("코끼리", None, None, None), "모든 세션, 코어 기본 결과 수");
        assert!(p.kinds.is_empty(), "모든 종류");
        assert_eq!(s.deadline(), None, "물었으면 다시 깨지 않는다");
        assert!(s.fire(t1 + DEBOUNCE * 3, "/w").is_none(), "한 번만 묻는다");
    }

    #[test]
    fn answers_fill_the_window_and_late_answers_are_dropped() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        s.open(None, "/w", t0);
        typed(&mut s, "ab", t0);
        let first = s.fire(t0 + DEBOUNCE, "/w").unwrap();
        typed(&mut s, "c", t0 + DEBOUNCE);
        let second = s.fire(t0 + DEBOUNCE * 2, "/w").unwrap();
        assert_ne!(first.gen, second.gen, "물을 때마다 차례 번호가 다르다");
        s.receive(second.gen, result(vec![hit("s1", 3, "abc 새것")]));
        s.receive(first.gen, result(vec![hit("s1", 1, "ab 옛것")]));
        assert_eq!(s.hits.len(), 1);
        assert_eq!(s.hits[0].snippet, "abc 새것", "늦게 온 옛 답은 버린다");
        assert_eq!(s.shown, Some(Shown { query: "abc".into(), scope: Scope::All, cwd: None }));
        s.receive(second.gen, Ok(SearchResult { hits: vec![], more: true, indexing: true }));
        assert!(s.more && s.indexing, "더 있다·색인 중");
        s.receive(second.gen, Err("찾을 말이 없다".into()));
        assert_eq!(s.error.as_deref(), Some("찾을 말이 없다"), "오류는 창 안 한 줄");
        assert!(s.hits.is_empty(), "오류면 결과를 비운다");
        s.receive(second.gen, result(vec![hit("s1", 3, "abc")]));
        assert_eq!(s.error, None, "다시 찾으면 오류는 지운다");
    }

    #[test]
    fn empty_query_clears_without_asking() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        s.open(None, "/w", t0);
        typed(&mut s, "a", t0);
        let r = s.fire(t0 + DEBOUNCE, "/w").unwrap();
        s.receive(r.gen, result(vec![hit("s1", 1, "a")]));
        assert_eq!(s.key(&k(KeyCode::Backspace), t0, &[]), KeyOut::Handled);
        assert!(s.fire(t0 + DEBOUNCE * 2, "/w").is_none(), "빈 말이면 묻지 않는다");
        assert!(s.hits.is_empty(), "결과를 비운다");
        assert_eq!(s.shown, None);
        // 빈칸만 있어도 빈 말이다
        typed(&mut s, "  ", t0);
        assert!(s.fire(t0 + DEBOUNCE * 3, "/w").is_none());
        // 지운 뒤에 온 옛 답은 버린다
        s.receive(r.gen, result(vec![hit("s1", 1, "a")]));
        assert!(s.hits.is_empty(), "빈 말 뒤에 온 옛 답");
    }

    #[test]
    fn moves_closes_and_goes() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        s.open(None, "/w", t0);
        typed(&mut s, "ab", t0);
        let r = s.fire(t0 + DEBOUNCE, "/w").unwrap();
        s.receive(r.gen, result(vec![hit("s1", 3, "첫째"), hit("s2", 5, "둘째"), hit("s3", 7, "셋째")]));
        assert_eq!(s.cursor_hit().map(|h| h.seq), Some(Some(3)), "처음은 맨 위 (최신)");
        s.key(&ctrl('n'), t0, &[]);
        s.key(&k(KeyCode::Down), t0, &[]);
        assert_eq!(s.cursor_hit().map(|h| h.seq), Some(Some(7)), "Ctrl+N·↓");
        s.key(&ctrl('n'), t0, &[]);
        assert_eq!(s.cursor_hit().map(|h| h.seq), Some(Some(7)), "끝에서 멈춘다");
        s.key(&ctrl('p'), t0, &[]);
        s.key(&ctrl('p'), t0, &[]);
        s.key(&k(KeyCode::Up), t0, &[]);
        assert_eq!(s.cursor_hit().map(|h| h.seq), Some(Some(3)), "Ctrl+P·↑");
        s.key(&ctrl('n'), t0, &[]);
        match s.key(&k(KeyCode::Enter), t0, &[]) {
            KeyOut::Go(h) => assert_eq!((h.session_id.as_str(), h.seq), ("s2", Some(5))),
            other => panic!("Enter는 가기: {other:?}"),
        }
        assert!(!s.open, "가면 창이 닫힌다");
        s.open(None, "/w", t0);
        assert_eq!(s.query(), "ab", "다시 열면 말이 그대로");
        assert_eq!(s.hits.len(), 3, "결과도");
        assert_eq!(s.cursor_hit().map(|h| h.seq), Some(Some(5)), "커서도");
        assert_eq!(s.deadline(), None, "다시 열어도 다시 묻지 않는다");
        assert_eq!(s.key(&k(KeyCode::Esc), t0, &[]), KeyOut::Handled);
        assert!(!s.open, "Esc로 닫는다");
        // 결과가 없으면 Enter는 아무것도 하지 않는다
        let mut e = SearchAll::default();
        e.open(None, "/w", t0);
        assert_eq!(e.key(&k(KeyCode::Enter), t0, &[]), KeyOut::Handled);
        assert!(e.open);
    }

    #[test]
    fn closing_before_the_pause_does_not_ask() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        s.open(None, "/w", t0);
        typed(&mut s, "ab", t0);
        s.key(&k(KeyCode::Esc), t0, &[]);
        assert_eq!(s.deadline(), None, "닫으면 깨지 않는다");
        assert!(s.fire(t0 + DEBOUNCE, "/w").is_none());
        s.open(None, "/w", t0);
        assert_eq!(s.deadline(), Some(t0), "다시 열면 아직 묻지 않은 말을 바로 묻는다");
    }

    #[test]
    fn ctrl_t_toggles_the_scope_and_asks_again() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        s.open(None, "/w/a", t0);
        typed(&mut s, "ab", t0);
        let r = s.fire(t0 + DEBOUNCE, "/w/a").unwrap();
        s.receive(r.gen, result(vec![hit("s1", 3, "ab")]));
        let t1 = t0 + DEBOUNCE;
        assert_eq!(s.key(&ctrl('t'), t1, &[]), KeyOut::Handled);
        assert_eq!(s.scope, Scope::Here);
        assert_eq!(s.deadline(), Some(t1), "범위를 바꾸면 바로 다시 묻는다");
        let r = s.fire(t1, "/w/a").unwrap();
        assert_eq!(r.cwd.as_deref(), Some("/w/a"), "이 폴더 아래만");
        s.receive(r.gen, result(vec![]));
        assert_eq!(s.shown, Some(Shown { query: "ab".into(), scope: Scope::Here, cwd: Some("/w/a".into()) }));
        assert_eq!(s.query(), "ab", "말은 그대로");
        // 다른 폴더의 세션으로 바꾼 뒤 다시 열면 그 폴더로 다시 묻는다
        s.close();
        s.open(None, "/w/b", t1);
        assert_eq!(s.deadline(), Some(t1), "폴더가 바뀌었으면 다시 묻는다");
        let r = s.fire(t1, "/w/b").unwrap();
        assert_eq!(r.cwd.as_deref(), Some("/w/b"));
        s.receive(r.gen, result(vec![]));
        s.key(&ctrl('t'), t1, &[]);
        assert_eq!(s.scope, Scope::All);
        let r = s.fire(t1, "/w/b").unwrap();
        assert_eq!(r.cwd, None, "다시 모든 세션");
        // 모든 세션이면 폴더가 바뀌어도 다시 묻지 않는다
        s.receive(r.gen, result(vec![]));
        s.close();
        s.open(None, "/w/c", t1);
        assert_eq!(s.deadline(), None);
    }

    #[test]
    fn opening_with_a_word_asks_right_away() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        s.open(None, "/w", t0);
        typed(&mut s, "옛말", t0);
        s.close();
        s.open(Some("코끼리"), "/w", t0);
        assert_eq!(s.query(), "코끼리", "그 말로 바꾼다");
        assert_eq!(s.deadline(), Some(t0), "바로 묻는다");
        assert_eq!(s.fire(t0, "/w").unwrap().query, "코끼리");
        // 줄바꿈은 빈칸으로 (입력 줄은 한 줄)
        s.open(Some("둘\n줄"), "/w", t0);
        assert_eq!(s.query(), "둘 줄");
    }

    #[test]
    fn best_occurrence_follows_the_snippet_context() {
        let hit = |snippet: &str, start, end| SearchHit { snippet: snippet.into(), matches: vec![SearchSpan { start, end }], ..seq_hit("s", 1) };
        let text = "지시: for f in *.txt; do printf '%s' \\\"$f\\\"\n✓ Bash for f in *.txt; do printf '%s' \"$f\"; done\n$ for f in *.txt; do printf '%s' \"$f\"; done";
        let occ: Vec<(usize, usize)> = text.match_indices("printf").map(|(s, w)| (s, s + w.len())).collect();
        assert_eq!(occ.len(), 3);
        // 코어의 앞뒤 글: "…" + 찾은 말 앞 20글자부터
        let snippet = "… for f in *.txt; do printf '%s' \"$f\"; done";
        let start = snippet.chars().position(|c| c == 'p').unwrap();
        assert_eq!(best_occurrence(text, &occ, &hit(snippet, start, start + 6)), Some(1), "뒤 글까지 맞는 곳 (지시 글의 \\\" 가 아니라)");
        assert_eq!(best_occurrence(text, &occ, &hit("printf", 0, 6)), Some(0), "앞뒤 글이 없으면 앞의 것");
        assert_eq!(best_occurrence(text, &[], &hit("printf", 0, 6)), None);
        // 빈칸 갈래·줄바꿈은 하나로, 대소문자는 접어서
        let text = "가 Word 나\n다  word\n  라";
        let occ = vec![(text.find("Word").unwrap(), text.find("Word").unwrap() + 4), (text.find("word").unwrap(), text.find("word").unwrap() + 4)];
        assert_eq!(best_occurrence(text, &occ, &hit("…나 다 WORD 라", 5, 9)), Some(1));
    }

    #[test]
    fn pasting_goes_into_the_open_window_as_one_line() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        assert!(!s.paste("코끼리", t0), "닫혀 있으면 받지 않는다 (입력창으로 간다)");
        s.open(None, "/w", t0);
        typed(&mut s, "큰 ", t0);
        assert!(s.paste("코끼리\n먹이", t0));
        assert_eq!(s.query(), "큰 코끼리 먹이", "커서 자리에 한 줄로");
        assert_eq!(s.deadline(), Some(t0 + DEBOUNCE), "치는 것과 같이 멈추면 묻는다");
        assert_eq!(s.picker.cursor, 0);
    }

    #[test]
    fn errors_and_partial_results_are_asked_again_on_reopen() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        s.open(None, "/w", t0);
        typed(&mut s, "ab", t0);
        let r = s.fire(t0 + DEBOUNCE, "/w").unwrap();
        s.receive(r.gen, Err("찾지 못했다: 코어가 없다".into()));
        s.close();
        s.open(None, "/w", t0);
        assert_eq!(s.deadline(), Some(t0), "오류였으면 다시 열 때 다시 묻는다 (코어가 다시 붙었을 수 있다)");
        let r = s.fire(t0, "/w").unwrap();
        s.receive(r.gen, Ok(SearchResult { hits: vec![hit("s1", 1, "ab")], more: false, indexing: true }));
        s.close();
        s.open(None, "/w", t0);
        assert_eq!(s.deadline(), Some(t0), "색인 중에 덜 찾은 결과도 다시 묻는다");
        let r = s.fire(t0, "/w").unwrap();
        s.receive(r.gen, result(vec![hit("s1", 1, "ab")]));
        s.close();
        s.open(None, "/w", t0);
        assert_eq!(s.deadline(), None, "다 찾은 결과는 그대로 (다시 묻지 않는다)");
    }

    fn sessions() -> crate::sessions::Sessions {
        use crate::sessions::tests::info;
        use porchr_proto::SessionState::Idle;
        let at = |id: &str, cwd: &str, updated: u64| porchr_proto::SessionInfo { cwd: cwd.into(), ..info(id, Idle, 1, updated) };
        let mut s = crate::sessions::Sessions::default();
        s.set_all(vec![
            at("0a7c684b-b30f-4d1a-b66b-d13162c21834", "/w/a", 5),
            at("0a7c99aa-0000-4000-8000-000000000000", "/w/b", 9),
            at("08db72cb-3b02-4eef-b355-321be7aae5b0", "/w/a/sub", 1),
        ]);
        s
    }
    fn ids(s: &SearchAll, sessions: &crate::sessions::Sessions, cwd: &str) -> Vec<String> {
        s.id_matches(sessions, cwd).iter().map(|i| i.session_id.clone()).collect()
    }

    #[test]
    fn a_session_id_prefix_of_four_or_more_finds_that_session() {
        let t0 = Instant::now();
        let all = sessions();
        let mut s = SearchAll::default();
        s.open(None, "/w/a", t0);
        typed(&mut s, "08d", t0);
        assert!(ids(&s, &all, "/w/a").is_empty(), "세 글자는 아직 아니다 (porchr ui <id 앞자리>와 같은 4글자)");
        typed(&mut s, "b", t0);
        assert_eq!(ids(&s, &all, "/w/a"), vec!["08db72cb-3b02-4eef-b355-321be7aae5b0"], "앞 4글자");
        s.picker.filter.set_text("08DB72CB");
        assert_eq!(ids(&s, &all, "/w/a").len(), 1, "대소문자 무시");
        s.picker.filter.set_text("  08db72cb-3b02-4eef-b355-321be7aae5b0 ");
        assert_eq!(ids(&s, &all, "/w/a").len(), 1, "전체 id, 앞뒤 빈칸은 뺀다");
        s.picker.filter.set_text("0a7c");
        assert_eq!(ids(&s, &all, "/w/a"), vec!["0a7c99aa-0000-4000-8000-000000000000", "0a7c684b-b30f-4d1a-b66b-d13162c21834"], "겹치면 모두, 최근에 움직인 것이 위");
        s.picker.filter.set_text("0a7c 684b");
        assert!(ids(&s, &all, "/w/a").is_empty(), "빈칸이 든 말은 id가 아니다");
        s.picker.filter.set_text("b30f");
        assert!(ids(&s, &all, "/w/a").is_empty(), "가운데 조각은 아니다 (앞자리만)");
        // Ctrl+T 이 폴더 아래만: 경로 조각 단위
        s.picker.filter.set_text("0a7c");
        s.key(&ctrl('t'), t0, &[]);
        assert_eq!(ids(&s, &all, "/w/a"), vec!["0a7c684b-b30f-4d1a-b66b-d13162c21834"], "이 폴더 아래만이면 그 아래 세션만");
        s.picker.filter.set_text("08db");
        assert_eq!(ids(&s, &all, "/w/a").len(), 1, "아래 폴더도");
        assert!(ids(&s, &all, "/w/a/s").is_empty(), "/w/a/sub는 /w/a/s 아래가 아니다");
    }

    #[test]
    fn id_rows_come_first_and_enter_goes_to_that_session() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        s.open(None, "/w", t0);
        typed(&mut s, "0a7c", t0);
        let r = s.fire(t0 + DEBOUNCE, "/w").expect("기록에서도 찾는다 (id를 적은 메시지·보드)");
        s.receive(r.gen, result(vec![hit("s1", 3, "0a7c 적은 글")]));
        let id_rows = vec!["0a7c99aa".to_string(), "0a7c684b".to_string()];
        match s.key(&k(KeyCode::Enter), t0, &id_rows) {
            KeyOut::Session(id) => assert_eq!(id, "0a7c99aa", "맨 위는 세션 줄"),
            other => panic!("Enter는 그 세션으로: {other:?}"),
        }
        assert!(!s.open, "가면 창이 닫힌다");
        s.open(None, "/w", t0);
        s.key(&ctrl('n'), t0, &id_rows);
        assert!(matches!(s.key(&k(KeyCode::Enter), t0, &id_rows), KeyOut::Session(id) if id == "0a7c684b"));
        s.open(None, "/w", t0);
        s.key(&ctrl('n'), t0, &id_rows);
        s.key(&ctrl('n'), t0, &id_rows);
        match s.key(&k(KeyCode::Enter), t0, &id_rows) {
            KeyOut::Go(h) => assert_eq!(h.seq, Some(3), "세션 줄 다음은 기록 결과"),
            other => panic!("{other:?}"),
        }
        // 결과가 없어도 세션 줄이 있으면 Enter로 간다
        let mut e = SearchAll::default();
        e.open(None, "/w", t0);
        typed(&mut e, "0a7c", t0);
        assert!(matches!(e.key(&k(KeyCode::Enter), t0, &id_rows), KeyOut::Session(_)));
    }

    #[test]
    fn editing_keys_are_the_pickers() {
        let t0 = Instant::now();
        let mut s = SearchAll::default();
        s.open(None, "/w", t0);
        typed(&mut s, "ab cd", t0);
        s.key(&ctrl('w'), t0, &[]);
        assert_eq!(s.query(), "ab ", "Ctrl+W 낱말 지우기");
        s.key(&ctrl('c'), t0, &[]);
        assert_eq!(s.query(), "", "Ctrl+C 다 지우기");
        assert!(s.open, "Ctrl+C는 닫지 않는다");
    }
}
