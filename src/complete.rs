//! 입력창 자동완성. blink.cmp(LazyVim)를 따른다.
//! 엔진(무엇을 띄우고 무엇을 넣나)은 porchr-ui, 키는 플러그인이 묶는다.
//!
//! - **슬래시 명령:** 커서 앞 낱말이 `/`로 시작하면 뜬다 (`/`는 글 맨 앞이나 빈칸·줄바꿈 뒤, `/` 뒤에 또 `/`가 있으면 경로라 뜨지 않는다).
//!   목록은 코어가 낸 `available_commands_update`(설명·인자 힌트·별칭·스킬 표시). 이름과 별칭으로 맞춘다 (앞부분 > 가운데 > 띄엄띄엄).
//!   **글 가운데에서는 스킬만** 보인다: claude는 글 맨 앞의 `/명령`만 명령으로 돌리고, 글 가운데 `/스킬`은 모델이 Skill 도구로
//!   쓴다. 글 가운데 내장 명령(`/color` 등)은 모델이 돌릴 수 없다 (실제 claude로 확인 2026-11-04). 스킬 표시가 없는 목록이면 다 보인다.
//!   첫 줄을 미리 고른다. 고르면 `/이름 `까지 넣고 보내지 않는다. 인자 힌트는 입력창에 흐리게 ([`UiState::command_hint`], 맨 앞만)
//! - **낱말:** 커서 앞 낱말(edit.rs 낱말 갈래: 영문·숫자·`_`, 한글, 한자·가나)의 앞부분으로 맞춘다 (대소문자 무시).
//!   출처는 입력창 > 이 세션에서 보낸 글 > 본문, 같은 출처면 최근 것이 먼저. 세 글자 이상인 낱말만 모은다.
//!   **쓰는 대로는 첫 후보 하나의 남은 글자를 커서 뒤에 흐리게** 보이고(`ghost`, `min_length` 글자부터, 커서가 줄 끝일 때) Tab으로 받는다
//!   (`completion.accept_ghost`). 창은 `completion.show`(Ctrl+Space·Ctrl+N)로 열 때만 (`auto_show = true`면 쓰는 대로).
//!   창은 미리 고르지 않는다 (고른 줄이 없으면 Enter는 보내기)
//! - **`@` 경로:** 커서 앞 낱말이 `@`로 시작하면 뜬다 (`@`는 글 맨 앞이나 빈칸·줄바꿈 뒤). 후보는 코어에 묻는다
//!   (`session.file_suggestions`: 코어가 세션 폴더를 기준으로 찾는다. `../`·`/`·`~/`로 시작하면 그 폴더를 한 단계씩).
//!   묻는 것은 쓰기를 잠깐 멈췄을 때 ([`FILE_ASK_DELAY`]), 답이 오기 전에는 앞 답을 친 글로 걸러 보인다. 첫 줄을 미리 고른다.
//!   목록에는 보일 글(`label`: 세션 폴더 기준이거나 물은 모양 그대로 `../x/`·`~/x/`)을, 고르면 넣을 경로(`path`)를 `@경로 `까지 넣고 보내지
//!   않는다 (펼치기는 CLI가 한다). 넣을 경로는 에이전트 셸이 세션 폴더에 있고 턴이 돌지 않을 때만 상대 경로다: Claude Code는 상대 `@경로`를
//!   셸이 마지막으로 `cd`한 폴더 기준으로 푼다. 답을 기다리는 동안의 거르기와 고른 줄 지키기는 보일 글로. 폴더(`/`로 끝)는 `@폴더/`까지 넣고
//!   그 안을 넣은 경로로 다시 묻는다. 빈칸이 든 경로는 `@"경로"` (Claude Code와 같다). 옛 코어가 CLI 후보를 그대로 냈으면(경로가 셸 폴더 기준
//!   상대) 그 폴더(`cwd`)가 세션 폴더와 다를 때 창 제목에 보인다 ([`shown_dir`]). 한계: 쉴 때 넣은 상대 `@경로`는 보내기 전에 다른 길로
//!   열린 턴(다른 세션의 글, 흐름, 사용량 한도 뒤 이어 가기)에서 셸이 `cd`하면 보낼 때 다른 폴더로 풀린다
//! - **다음 질문 추천:** 코어가 낸 `prompt_suggestion`을 입력창이 비었고 턴이 아닐 때 흐리게 보이고 Tab으로 넣는다 (보내지 않는다)
//! - 줄을 옮기면 고른 글을 미리 넣는다 (blink `auto_insert`). 메뉴가 열려 있는 동안 쓰면 다시 거른다
//! - 동작(`completion.*`)이 할 일이 없으면(고른 줄 없이 accept 등) 키 처리기가 그 키를 원래대로 처리한다 (blink `fallback`)

use crate::edit::{char_at, prev};
use crate::keymap::WinName;
use crate::model::Item as TItem;
use crate::state::UiState;
use porchr_proto::AvailableCommand;
use std::borrow::Cow;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// 메뉴에 보이는 줄 수 (blink `max_height`)
pub const MAX_ROWS: usize = 10;
/// 후보를 몇 개까지 두나
const MAX_ITEMS: usize = 200;
/// 낱말로 모으는 가장 짧은 길이 (글자)
const MIN_WORD_CHARS: usize = 3;
/// `@` 뒤를 쓰다 이만큼 멈추면 코어에 파일 후보를 묻는다 (치는 글자마다 묻지 않게)
pub const FILE_ASK_DELAY: Duration = Duration::from_millis(60);
/// 같은 글의 답을 이만큼 쓴다. 지나면 다시 묻는다 (claude가 떴거나 파일이 생겼을 수 있다)
const FILE_ANSWER_FRESH: Duration = Duration::from_secs(3);
/// 고른 줄이 이만큼 머무르면 설명 창을 띄운다 (LazyVim `auto_show_delay_ms`)
pub const DOCS_DELAY: Duration = Duration::from_millis(200);

/// 자동완성 동작 (`completion.*`). 플러그인이 묶는다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Compl {
    Show,
    Hide,
    Next,
    Prev,
    Accept,
    SelectAccept,
    Docs,
    DocsDown,
    DocsUp,
    /// 흐린 글(낱말의 남은 글자, 다음 질문 추천)을 받는다
    AcceptGhost,
}

impl Compl {
    pub const ALL: &'static [Compl] =
        &[Compl::Show, Compl::Hide, Compl::Next, Compl::Prev, Compl::Accept, Compl::SelectAccept, Compl::Docs, Compl::DocsDown, Compl::DocsUp, Compl::AcceptGhost];

    pub fn name(self) -> &'static str {
        match self {
            Compl::Show => "completion.show",
            Compl::Hide => "completion.hide",
            Compl::Next => "completion.next",
            Compl::Prev => "completion.prev",
            Compl::Accept => "completion.accept",
            Compl::SelectAccept => "completion.select_and_accept",
            Compl::Docs => "completion.docs",
            Compl::DocsDown => "completion.docs_down",
            Compl::DocsUp => "completion.docs_up",
            Compl::AcceptGhost => "completion.accept_ghost",
        }
    }

    pub fn label(self) -> Cow<'static, str> {
        match self {
            Compl::Show => t!("complete.show"),
            Compl::Hide => t!("complete.hide"),
            Compl::Next => t!("complete.next"),
            Compl::Prev => t!("complete.prev"),
            Compl::Accept => t!("complete.accept"),
            Compl::SelectAccept => t!("complete.select_and_accept"),
            Compl::Docs => t!("complete.docs"),
            Compl::DocsDown => t!("complete.docs_down"),
            Compl::DocsUp => t!("complete.docs_up"),
            Compl::AcceptGhost => t!("complete.accept_ghost"),
        }
    }
}

/// 옵션 (`porchr.opt.completion`)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opts {
    /// 쓰는 대로 첫 낱말 후보를 흐리게 보인다 (Tab으로 받는다)
    pub ghost: bool,
    /// 낱말 메뉴를 쓰는 대로 띄운다 (false면 `completion.show`로만. 슬래시 명령은 늘 뜬다)
    pub auto_show: bool,
    /// 흐린 글·낱말 메뉴를 띄우는 앞부분 길이 (글자)
    pub min_length: usize,
    /// 설명 창 (슬래시 명령)
    pub docs: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self { ghost: true, auto_show: false, min_length: 2, docs: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Slash,
    Word,
    /// `@경로`
    File,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Slash => "slash",
            Kind::Word => "word",
            Kind::File => "file",
        }
    }
}

/// 낱말의 출처 (앞이 먼저)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    Input,
    History,
    Body,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Input, Source::History, Source::Body];

    /// 플러그인 API 이름 (`porchr.completion()`의 `source`)
    pub fn name(self) -> &'static str {
        match self {
            Source::Input => "input",
            Source::History => "history",
            Source::Body => "body",
        }
    }

    pub fn label(self) -> Cow<'static, str> {
        match self {
            Source::Input => t!("complete.source_input"),
            Source::History => t!("complete.source_history"),
            Source::Body => t!("complete.source_body"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// 낱말, 또는 슬래시 명령 이름 (`/` 없이)
    pub label: String,
    /// 친 글과 맞은 글자 자리 (label 안의 글자 번호, 칠하기)
    pub matched: Vec<usize>,
    pub source: Option<Source>,
    /// 슬래시 명령: 인자 힌트, 설명, 별칭, 별칭으로 맞았으면 그 별칭
    pub hint: Option<String>,
    pub desc: String,
    pub aliases: Vec<String>,
    pub via_alias: Option<String>,
    /// 스킬인가 (글 가운데 `/이름`도 모델이 쓴다)
    pub skill: bool,
    /// porchr가 맡는 슬래시 명령인가 (`porchr.slash.register`: 에이전트에 보내지 않는다, 메뉴에 `(porchr)`)
    pub porchr: bool,
    /// 파일 후보: 넣을 경로가 보이는 글(`label`)과 다르면 그 경로 (코어가 셸 폴더·턴에 맞춘 절대 경로 등)
    pub insert: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Menu {
    pub kind: Kind,
    pub entries: Vec<Entry>,
    pub selected: Option<usize>,
    /// 보이는 첫 줄
    pub top: usize,
    /// 바꿀 글의 시작 (바이트). 슬래시는 0 (`/` 포함)
    pub start: usize,
    /// `completion.show`로 열었다 (낱말 길이 제한을 보지 않는다)
    pub manual: bool,
    /// 글 가운데의 슬래시 명령 (스킬만 보인다)
    pub mid: bool,
    pub docs: bool,
    pub docs_scroll: usize,
    pub selected_at: Instant,
    /// 고른 줄에 잠시 머물렀다 (설명 창을 보일 때가 됐다). 고리 처음에 한 번 정한다 ([`Menu::settle_docs`]): 한 고리 안에서 화면 플러그인에 알린
    /// 것과 그리는 것이 같게 (부를 때마다 시각을 보면 그 사이에 바뀌어 메뉴를 맡지 않은 것으로 쳤다)
    pub docs_due: bool,
    /// 파일 후보의 기준 폴더가 세션 폴더와 다를 때 제목에 보일 모양 ([`shown_dir`]). 거르는 데 쓴 답의 것이다
    pub dir: Option<String>,
}

impl Menu {
    pub fn current(&self) -> Option<&Entry> {
        self.selected.and_then(|i| self.entries.get(i))
    }

    /// 설명 창이 보이나 (슬래시 명령을 골랐고, 고른 줄에 잠시 머물렀다)
    pub fn docs_visible(&self) -> bool {
        self.docs_wanted() && self.docs_due
    }

    fn docs_wanted(&self) -> bool {
        self.docs && self.kind == Kind::Slash && self.current().is_some()
    }

    /// 설명 창을 띄울 때 (app.rs가 그때 깨어나 고리를 돈다: 고리 처음의 [`Menu::settle_docs`]가 보이게 한다. 플러그인이 없어도
    /// `App::fire_ui`가 정한다: 정하지 않은 채 지난 시각을 돌려주면 고리가 쉬지 않는다)
    pub fn docs_deadline(&self) -> Option<Instant> {
        (self.docs_wanted() && !self.docs_due).then(|| self.selected_at + DOCS_DELAY)
    }

    /// 고리 처음에: 고른 줄에 잠시 머물렀으면 설명 창을 보일 때다 (그 고리 동안은 바뀌지 않는다)
    pub fn settle_docs(&mut self, now: Instant) {
        if !self.docs_due && now.saturating_duration_since(self.selected_at) >= DOCS_DELAY {
            self.docs_due = true;
        }
    }

    fn select(&mut self, i: Option<usize>) {
        self.selected = i;
        self.docs_scroll = 0;
        self.selected_at = Instant::now();
        self.docs_due = false;
        if let Some(i) = i {
            if i < self.top {
                self.top = i;
            } else if i >= self.top + MAX_ROWS {
                self.top = i + 1 - MAX_ROWS;
            }
        }
    }
}

/// 흐린 낱말: 바꿀 낱말의 시작(바이트), 넣을 낱말, 커서 뒤에 보일 남은 글자
#[derive(Debug, Clone, PartialEq)]
pub struct WordGhost {
    pub start: usize,
    pub word: String,
    pub rest: String,
}

/// 입력창에 흐리게 보일 것 (view.rs)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GhostKind {
    /// 슬래시 명령의 인자 힌트
    Hint,
    /// 낱말의 남은 글자
    Word,
    /// 다음 질문 추천 (입력창이 비었을 때)
    Suggestion,
}

/// 커서 자리의 자동완성 맥락
#[derive(Debug, Clone, PartialEq)]
pub enum Context {
    /// `/` 뒤에 친 글: `/`의 자리(바이트), 친 글, 글 가운데인가
    Slash { start: usize, query: String, mid: bool },
    /// `@` 뒤에 친 글: `@`의 자리(바이트), 친 글 (`@"…`로 시작했으면 따옴표는 뺀 글)
    At { start: usize, query: String },
    /// 커서 앞 낱말 (시작 바이트, 글). 낱말이 없으면 빈 글
    Word(usize, String),
}

/// 코어에 물을 파일 후보 (`session.file_suggestions`): 이 때가 지나면 묻는다
#[derive(Debug, Clone, PartialEq)]
pub struct FileAsk {
    pub query: String,
    pub at: Instant,
}

/// 코어가 준 파일 후보 (마지막 답 하나)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileAnswer {
    pub session_id: String,
    pub query: String,
    pub items: Vec<FileItem>,
    /// 에이전트 CLI가 상대 `@경로`를 푸는 폴더 (코어가 실은 절대 경로, 없을 수 있다)
    pub cwd: Option<String>,
    /// 옛 코어가 CLI 후보를 그대로 냈다 (`source = agent`): 경로는 `cwd` 기준 상대라 그 폴더를 창 제목에 보인다
    pub agent: bool,
}

/// 파일 후보 하나: 넣을 경로와 목록에 보일 글 (`path`와 같으면 없다. 옛 코어도 없다)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileItem {
    pub path: String,
    pub label: Option<String>,
}

impl FileItem {
    /// 목록에 보일 글 (거르기·고른 줄 지키기도 이것으로)
    pub fn shown(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.path)
    }
}

impl FileAnswer {
    /// 보일 글 없이 경로만인 답 (시험)
    #[cfg(test)]
    pub fn paths(session_id: &str, query: &str, paths: &[&str], cwd: Option<&str>) -> Self {
        let items = paths.iter().map(|p| FileItem { path: p.to_string(), label: None }).collect();
        Self { session_id: session_id.into(), query: query.into(), items, cwd: cwd.map(String::from), agent: false }
    }
}

/// `@` 후보의 기준 폴더를 창 제목에 보일 모양. 세션 폴더와 같으면 None: 실제 경로로 풀어 비교한다 (`/tmp`와 `/private/tmp`는
/// 같다. 풀지 못하면 글자 그대로). 세션 폴더 아래면 `./상대경로`, 밖이면 홈을 `~`로 줄인 절대 경로
pub fn shown_dir(cwd: &str, session: &str) -> Option<String> {
    use std::path::PathBuf;
    if cwd.is_empty() {
        return None;
    }
    let real = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
    let (c, s) = (real(cwd), real(session));
    if c == s {
        return None;
    }
    match c.strip_prefix(&s) {
        Ok(rel) if s.is_absolute() => Some(format!("./{}", rel.display())),
        _ => {
            let t = cwd.trim_end_matches('/');
            Some(crate::view::home_short(if t.is_empty() { "/" } else { t }))
        }
    }
}

pub fn context(text: &str, cursor: usize) -> Context {
    let before = &text[..cursor];
    // 닫히지 않은 `@"` (같은 줄): 그 뒤의 빈칸은 경로 안이다
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    if let Some(p) = before[line_start..].rfind("@\"") {
        let at = line_start + p;
        let q = &before[at + 2..];
        if (at == 0 || before[..at].ends_with(char::is_whitespace)) && !q.contains('"') {
            return Context::At { start: at, query: q.to_string() };
        }
    }
    // 커서 앞 낱말 (빈칸·줄바꿈 뒤부터)
    let tok_start = before.char_indices().rev().find(|(_, c)| c.is_whitespace()).map(|(i, c)| i + c.len_utf8()).unwrap_or(0);
    if let Some(q) = before[tok_start..].strip_prefix('/') {
        if !q.contains('/') {
            return Context::Slash { start: tok_start, query: q.to_string(), mid: tok_start > 0 };
        }
    }
    if let Some(q) = before[tok_start..].strip_prefix('@') {
        let q = q.strip_prefix('"').unwrap_or(q);
        if !q.contains('"') {
            return Context::At { start: tok_start, query: q.to_string() };
        }
    }
    Context::Word(keyword_start(text, cursor), before[keyword_start(text, cursor)..].to_string())
}

/// 자동완성의 낱말 갈래: 0 공백, 1 기호, 2 영문·숫자·`_`, 3 한글, 4 한자·가나.
/// vim 이동(edit.rs `word_class`, nvim `utf_class`)은 한자·히라가나·가타카나를 나누지만 낱말 완성은 한 낱말로 본다
fn word_class(c: char) -> u32 {
    let hangul = matches!(c, '\u{AC00}'..='\u{D7A3}' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{A960}'..='\u{A97F}' | '\u{D7B0}'..='\u{D7FF}');
    let cjk = matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}');
    if c.is_whitespace() {
        0
    } else if hangul {
        3
    } else if cjk {
        4
    } else if c.is_alphanumeric() || c == '_' {
        2
    } else {
        1
    }
}

fn is_word(c: char) -> bool {
    word_class(c) >= 2
}

/// 커서 앞 낱말의 시작: 커서 바로 앞 글자와 같은 갈래가 이어지는 곳까지
fn keyword_start(text: &str, cursor: usize) -> usize {
    if cursor == 0 {
        return 0;
    }
    let Some(c) = char_at(text, prev(text, cursor)) else { return cursor };
    if !is_word(c) {
        return cursor;
    }
    let class = word_class(c);
    let mut p = cursor;
    while p > 0 {
        let q = prev(text, p);
        match char_at(text, q) {
            Some(d) if word_class(d) == class => p = q,
            _ => break,
        }
    }
    p
}

/// 글의 낱말들 (같은 갈래가 이어진 것, 세 글자 이상, 숫자만인 것은 뺀다). 바이트 위치와 같이
fn words(text: &str) -> Vec<(usize, &str)> {
    fn push<'a>(out: &mut Vec<(usize, &'a str)>, text: &'a str, s: usize, e: usize) {
        let w = &text[s..e];
        if w.chars().count() >= MIN_WORD_CHARS && !w.chars().all(|c| c.is_ascii_digit()) {
            out.push((s, w));
        }
    }
    let mut out = vec![];
    let mut run: Option<(usize, u32)> = None;
    for (i, c) in text.char_indices() {
        let class = if is_word(c) { word_class(c) } else { 0 };
        if run.map(|r| r.1) == Some(class) {
            continue;
        }
        if let Some((s, _)) = run.take() {
            push(&mut out, text, s, i);
        }
        if class != 0 {
            run = Some((i, class));
        }
    }
    if let Some((s, _)) = run {
        push(&mut out, text, s, text.len());
    }
    out
}

/// 본문·보낸 글의 낱말 (세션 글이 바뀔 때만 다시 만든다)
#[derive(Debug, Default, Clone)]
pub struct WordIndex {
    /// 만든 때의 transcript `last_seq`
    seq: u64,
    /// 낱말 → (출처, 최근 자리: 클수록 최근)
    words: HashMap<String, (Source, usize)>,
}

impl WordIndex {
    fn build(items: &[TItem], seq: u64) -> Self {
        let mut words: HashMap<String, (Source, usize)> = HashMap::new();
        let mut n = 0usize;
        let mut add = |text: &str, src: Source, words: &mut HashMap<String, (Source, usize)>| {
            for (_, w) in self::words(text) {
                n += 1;
                let e = words.entry(w.to_string()).or_insert((src, n));
                e.0 = e.0.min(src);
                e.1 = n;
            }
        };
        for it in items {
            match it {
                TItem::User { text, .. } => add(text, Source::History, &mut words),
                TItem::Agent { text, .. } | TItem::Thought { text, .. } => add(text, Source::Body, &mut words),
                TItem::Tool(t) => {
                    add(&t.title, Source::Body, &mut words);
                    if let Some(o) = &t.output {
                        add(o, Source::Body, &mut words);
                    }
                }
                TItem::Plan { entries } => {
                    for e in entries {
                        add(&e.content, Source::Body, &mut words);
                    }
                }
                TItem::Error { message } => add(message, Source::Body, &mut words),
                _ => {}
            }
        }
        Self { seq, words }
    }
}

/// 낱말 후보: 앞부분이 맞는 것 (대소문자 무시), 친 글보다 긴 것. 입력창 > 보낸 글 > 본문, 같은 출처면 최근 것
fn word_entries(index: &WordIndex, input: &str, skip: (usize, usize), prefix: &str) -> Vec<Entry> {
    let lower = prefix.to_lowercase();
    let plen = prefix.chars().count();
    let mut found: HashMap<&str, (Source, usize)> = HashMap::new();
    for (i, (pos, w)) in words(input).into_iter().enumerate() {
        // 지금 치는 낱말은 뺀다
        if pos == skip.0 {
            continue;
        }
        found.insert(w, (Source::Input, i));
    }
    for (w, (src, n)) in &index.words {
        found.entry(w.as_str()).or_insert((*src, *n));
    }
    let mut v: Vec<(&str, Source, usize)> = found
        .into_iter()
        .filter(|(w, _)| w.chars().count() > plen && w.to_lowercase().starts_with(&lower))
        .map(|(w, (s, n))| (w, s, n))
        .collect();
    v.sort_by(|a, b| a.1.cmp(&b.1).then(b.2.cmp(&a.2)).then(a.0.cmp(b.0)));
    v.truncate(MAX_ITEMS);
    v.into_iter()
        .map(|(w, s, _)| Entry {
            label: w.to_string(),
            matched: (0..plen).collect(),
            source: Some(s),
            hint: None,
            desc: String::new(),
            aliases: vec![],
            via_alias: None,
            skill: false,
            porchr: false,
            insert: None,
        })
        .collect()
}

/// 이름 하나와 친 글 맞추기: (등급, 맞은 글자 자리). 0 앞부분, 1 가운데, 2 띄엄띄엄
pub(crate) fn score(name: &str, q: &str) -> Option<(u8, Vec<usize>)> {
    let lname: Vec<char> = name.to_lowercase().chars().collect();
    let lq: Vec<char> = q.to_lowercase().chars().collect();
    if lq.is_empty() {
        return Some((0, vec![]));
    }
    if lname.starts_with(&lq) {
        return Some((0, (0..lq.len()).collect()));
    }
    if let Some(p) = lname.windows(lq.len()).position(|w| w == lq.as_slice()) {
        return Some((1, (p..p + lq.len()).collect()));
    }
    let mut at = vec![];
    let mut i = 0;
    for (j, c) in lname.iter().enumerate() {
        if i < lq.len() && *c == lq[i] {
            at.push(j);
            i += 1;
        }
    }
    (i == lq.len()).then_some((2, at))
}

/// 슬래시 명령 후보: porchr가 맡는 명령(맨 앞에서만, 같은 이름의 에이전트 명령은 가린다)과 에이전트 명령. 친 글과 맞는 등급(앞부분·가운데·
/// 띄엄띄엄, 다른 이름으로도) 차례, 같으면 이름 차례
fn slash_entries(commands: &[AvailableCommand], porchr: &[crate::slash::SlashCommand], q: &str, mid: bool) -> Vec<Entry> {
    // 글 가운데는 스킬만 (스킬 표시가 하나도 없는 목록이면, 예: 옛 코어, 다 보인다). porchr 명령은 보낸 글 맨 앞에서만 맡는다
    let skills_only = mid && commands.iter().any(AvailableCommand::is_skill);
    let porchr: &[crate::slash::SlashCommand] = if mid { &[] } else { porchr };
    let ours = porchr.iter().filter_map(|c| {
        let by_name = score(&c.name, q).map(|(t, m)| (t, m, None));
        let by_alias = c.aliases.iter().filter_map(|a| score(a, q).map(|(t, _)| (t, vec![], Some(a.clone())))).min_by_key(|x| x.0);
        let (tier, matched, via_alias) = match (by_name, by_alias) {
            (Some(n), Some(a)) if a.0 < n.0 => a,
            (Some(n), _) => n,
            (None, Some(a)) => a,
            (None, None) => return None,
        };
        Some((
            tier,
            Entry {
                label: c.name.clone(),
                matched,
                source: None,
                hint: c.hint.clone(),
                desc: c.desc.clone(),
                aliases: c.aliases.clone(),
                via_alias,
                skill: false,
                porchr: true,
                insert: None,
            },
        ))
    });
    let mut v: Vec<(u8, Entry)> = commands
        .iter()
        .filter(|c| !skills_only || c.is_skill())
        // porchr가 맡는 이름(다른 이름도)의 에이전트 명령은 보내지 않으니 보이지 않는다
        .filter(|c| !porchr.iter().any(|p| p.named(&c.name)))
        .filter_map(|c| {
            let aliases: Vec<String> = c.aliases().into_iter().map(String::from).collect();
            let by_name = score(&c.name, q).map(|(t, m)| (t, m, None));
            let by_alias = aliases.iter().filter_map(|a| score(a, q).map(|(t, _)| (t, vec![], Some(a.clone())))).min_by_key(|x| x.0);
            let (tier, matched, via_alias) = match (by_name, by_alias) {
                (Some(n), Some(a)) if a.0 < n.0 => a,
                (Some(n), _) => n,
                (None, Some(a)) => a,
                (None, None) => return None,
            };
            Some((
                tier,
                Entry {
                    label: c.name.clone(),
                    matched,
                    source: None,
                    hint: c.hint().map(String::from),
                    desc: c.description.clone(),
                    aliases,
                    via_alias,
                    skill: c.is_skill(),
                    porchr: false,
                    insert: None,
                },
            ))
        })
        .chain(ours)
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.label.cmp(&b.1.label)));
    v.truncate(MAX_ITEMS);
    v.into_iter().map(|(_, e)| e).collect()
}

/// 파일 후보 줄: 코어가 준 차례 그대로, 친 글과 맞은 글자를 칠한다. 친 글이 답의 것과 다르면(답을 기다리는 중) 친 글로 거른다.
/// 보이기·거르기는 보일 글(`label`, 물은 모양 그대로: `../x/`·`~/x/`), 넣기는 경로(`path`, 셸 폴더·턴에 따라 절대 경로일 수 있다)
fn file_entries(answer: &FileAnswer, q: &str) -> Vec<Entry> {
    use unicode_normalization::UnicodeNormalization;
    let exact = answer.query == q;
    // macOS 파일 이름은 한글이 분해형(NFD)일 수 있다: 맞출 때는 두 쪽 다 완성형으로 (칠할 자리는 이름이 완성형일 때만)
    let nq: String = q.nfc().collect();
    let mut v: Vec<(u8, usize, Entry)> = answer
        .items
        .iter()
        .enumerate()
        // 들어온 폴더 자신은 뺀다 (`@docs/`를 물으면 `docs/`가 맨 위에 온다: Enter가 아무것도 하지 않았다)
        .filter(|(_, f)| !(q.ends_with('/') && (f.shown() == q || f.path == q)))
        .filter_map(|(i, f)| {
            let p = &f.shown().to_string();
            let np: String = p.nfc().collect();
            let scored = score(&np, &nq).map(|(t, m)| (t, if np == *p { m } else { vec![] }));
            let (tier, matched) = match scored {
                Some(m) => m,
                // CLI는 퍼지로 맞춘다: 그 답이면 맞지 않아 보여도 그대로 둔다
                None if exact => (3, vec![]),
                None => return None,
            };
            let insert = (f.path != *p).then(|| f.path.clone());
            let e = Entry { label: p.clone(), matched, source: None, hint: None, desc: String::new(), aliases: vec![], via_alias: None, skill: false, porchr: false, insert };
            Some((if exact { 0 } else { tier }, i, e))
        })
        .collect();
    v.sort_by_key(|(t, i, _)| (*t, *i));
    v.truncate(MAX_ITEMS);
    v.into_iter().map(|(_, _, e)| e).collect()
}

/// 넣을 글: `@경로`, 빈칸이 들면 `@"경로"` (Claude Code 터미널과 같다)
fn at_text(path: &str) -> String {
    if path.contains(char::is_whitespace) {
        format!("@\"{path}\"")
    } else {
        format!("@{path}")
    }
}

impl UiState {
    /// 자동완성을 쓸 수 있는 때: 입력창에서 글을 받는 모드이고, 떠 있는 창이 없다
    fn completion_allowed(&self) -> bool {
        !self.vi_normal && self.input_free()
    }

    /// 입력창에 포커스가 있고 다른 창(찾기 줄, 고르기 창, 목록, 확인 창)이나 visual이 없다
    fn input_free(&self) -> bool {
        self.focus == WinName::INPUT
            && self.input_visible()
            && self.input.visual().is_none()
            && self.cmdline.is_none()
            && self.confirm.is_none()
    }

    /// 입력창 NORMAL에서 다음 질문 추천을 받을 수 있나 (받은 뒤 NORMAL Enter가 바로 보낸다).
    /// 낱말 흐린 글은 INSERT에서 쓰는 중에만 있다
    fn normal_suggestion_allowed(&self) -> bool {
        self.vi_normal && self.input_free() && self.suggestion_ghost().is_some()
    }

    /// 키 하나(나 붙여넣기)를 처리한 뒤 (app.rs): 글이 바뀌었으면 메뉴를 다시 만든다. 커서만 옮겼으면 닫는다.
    /// 자동완성 동작이 넣은 글은 `compl_seen`을 미리 맞춰 두어서 여기서 다시 만들지 않는다
    pub fn completion_refresh(&mut self) {
        let now = (self.input.text().to_string(), self.input.cursor());
        if !self.completion_allowed() {
            self.completion = None;
            self.compl_ghost = None;
            self.compl_seen = now;
            self.file_forget();
            return;
        }
        if self.compl_seen == now {
            return;
        }
        let text_changed = self.compl_seen.0 != now.0;
        self.compl_seen = now;
        self.compl_ghost = None;
        if !text_changed {
            // 커서만 옮겼다: 닫고, 묻던 것도 거둔다 (늦게 온 답이 다시 열지 않게)
            self.completion = None;
            self.file_forget();
            return;
        }
        // 열려 있던 메뉴는 쓰는 동안 낱말 길이를 보지 않고 다시 거른다 (blink와 같다)
        let open = self.completion.is_some();
        let manual = self.completion.as_ref().is_some_and(|m| m.manual);
        self.completion = self.build_menu(open, manual);
        self.file_ask_for_context();
        if self.completion.is_none() && self.completion_opts.ghost {
            self.compl_ghost = self.word_ghost();
        }
    }

    /// 커서가 `@경로` 위면 그 글의 후보를 물을 때를 잡는다 (이미 그 글의 답이 있으면 묻지 않는다). 아니면 묻기를 거둔다
    fn file_ask_for_context(&mut self) {
        let text = self.input.text().to_string();
        let Context::At { query, .. } = context(&text, self.input.cursor()) else {
            self.file_forget();
            return;
        };
        // 이 코어가 후보를 주지 않는다 (옛 코어): 이 세션에서는 더 묻지 않는다
        if self.file_unsupported {
            return;
        }
        // 같은 글의 답이 막 왔으면 다시 묻지 않는다. 몇 초 지난 답은 다시 묻는다 (claude가 뜨거나 파일이 생겼을 수 있다)
        let fresh = self.file_answer.as_ref().is_some_and(|a| a.query == query && a.session_id == self.session_id)
            && self.file_answer_at.is_some_and(|t| t.elapsed() < FILE_ANSWER_FRESH);
        if fresh || self.file_ask.as_ref().is_some_and(|a| a.query == query) || self.file_wanted.as_deref() == Some(query.as_str()) {
            return;
        }
        self.file_ask = Some(FileAsk { query, at: Instant::now() + FILE_ASK_DELAY });
    }

    /// 묻기와 기다리던 답을 거둔다: 메뉴를 닫았거나, 커서만 옮겼거나, 붙여 넣었거나, 파일을 골랐거나, 글을 받지 않는 모드다.
    /// 늦게 온 답은 메뉴를 열지 않는다 (받은 답은 거르기에 쓰려고 둔다)
    pub fn file_forget(&mut self) {
        self.file_ask = None;
        self.file_wanted = None;
    }

    /// 물을 때가 된 파일 후보 (app.rs가 깨어나 묻는다). 꺼내 간다
    pub fn take_file_ask(&mut self, now: Instant) -> Option<String> {
        if self.file_ask.as_ref().is_some_and(|a| a.at <= now) {
            let q = self.file_ask.take().map(|a| a.query)?;
            // 이 글의 답을 기다린다: 앞에 물은 글의 답이 늦게 와도 받지 않는다
            self.file_wanted = Some(q.clone());
            return Some(q);
        }
        None
    }

    /// 코어가 답하지 못했다. 같은 글을 바로 다시 묻지 않게 기다리기만 거둔다 (받은 답은 그대로 둔다). 메서드를 모르는 옛 코어면
    /// 이 세션에서는 더 묻지 않는다
    pub fn file_suggestions_failed(&mut self, session_id: &str, query: &str, unsupported: bool) {
        if session_id != self.session_id {
            return;
        }
        if self.file_wanted.as_deref() == Some(query) {
            self.file_wanted = None;
        }
        self.file_unsupported |= unsupported;
    }

    /// 파일 후보를 물을 때 (app.rs가 그때 깨어난다)
    pub fn file_ask_deadline(&self) -> Option<Instant> {
        self.file_ask.as_ref().map(|a| a.at)
    }

    /// 코어가 파일 후보를 답했다. 지금 세션이고 커서가 아직 `@경로` 위면 메뉴를 다시 만든다 (닫혀 있었으면 연다)
    pub fn file_suggestions_received(&mut self, answer: FileAnswer) {
        // 다른 세션의 답, 기다리지 않는 글의 답(앞에 물은 글, 닫은 뒤)은 버린다
        if answer.session_id != self.session_id || self.file_wanted.as_deref() != Some(answer.query.as_str()) {
            return;
        }
        self.file_wanted = None;
        self.file_answer = Some(answer);
        self.file_answer_at = Some(Instant::now());
        // 처음 실행 창이 열려 있으면 메뉴를 만들지 않는다 (그 창이 모든 키를 먼저 받는다. 화면 플러그인의 고르기 창은 completion_allowed가 본다)
        if !self.completion_allowed() || self.setup.open {
            return;
        }
        let text = self.input.text().to_string();
        if !matches!(context(&text, self.input.cursor()), Context::At { .. }) {
            return;
        }
        // 옮겨 고른 줄을 입력창에 미리 넣은 채인가 (넣을 경로가 보일 글과 다를 수 있다: 절대 경로). 그러면 미리 넣은 글이 아니라 물은 글로 거른다
        let old = self.completion.take().filter(|m| m.kind == Kind::File);
        let preview = old.as_ref().and_then(|m| m.current().map(|e| (m.start, at_text(e.insert.as_deref().unwrap_or(&e.label)))));
        let previewing = preview.is_some_and(|(s, w)| text.get(s..self.input.cursor()) == Some(w.as_str()));
        // 사용자가 옮겨 고른 줄을 지킨다 (같은 보일 글이 새 답에도 있으면, 없으면 첫 줄). 미리 고른 첫 줄이면 새 답의 첫 줄
        let kept = old.as_ref().filter(|m| previewing || m.selected.is_some_and(|i| i > 0)).and_then(|m| m.current()).map(|e| e.label.clone());
        self.completion = match old {
            Some(mut m) if previewing => {
                let a = self.file_answer.as_ref().expect("방금 넣었다");
                m.entries = file_entries(a, &a.query.clone());
                (!m.entries.is_empty()).then_some(m)
            }
            _ => self.build_menu(true, false),
        };
        if let (Some(m), Some(k)) = (self.completion.as_mut(), kept) {
            let i = m.entries.iter().position(|e| e.label == k).unwrap_or(0);
            m.select(Some(i));
        }
        if self.completion.is_some() {
            self.compl_ghost = None;
        }
    }

    /// 본문·보낸 글 색인 (세션 글이 바뀌었으면 다시 만든다)
    fn word_index(&mut self) -> &WordIndex {
        if self.compl_index.as_ref().is_none_or(|w| w.seq != self.transcript.last_seq) {
            self.compl_index = Some(WordIndex::build(&self.transcript.items, self.transcript.last_seq));
        }
        self.compl_index.as_ref().expect("방금 만들었다")
    }

    /// 흐린 낱말: 커서가 줄 끝이고, 앞 낱말이 `min_length` 글자 넘으면 첫 후보
    fn word_ghost(&mut self) -> Option<WordGhost> {
        let text = self.input.text().to_string();
        let cursor = self.input.cursor();
        if !text[cursor..].split('\n').next().unwrap_or("").is_empty() {
            return None;
        }
        let Context::Word(start, prefix) = context(&text, cursor) else { return None };
        let n = prefix.chars().count();
        if n < self.completion_opts.min_length.max(1) {
            return None;
        }
        let word = word_entries(self.word_index(), &text, (start, cursor), &prefix).into_iter().next()?.label;
        let rest: String = word.chars().skip(n).collect();
        Some(WordGhost { start, word, rest })
    }

    /// 다음 질문 추천을 보일 때: 입력창이 비었고, 턴이 아니고, 답 창이 없다
    pub fn suggestion_ghost(&self) -> Option<&str> {
        let s = self.transcript.suggestion.as_deref()?;
        (self.input.is_empty() && !self.in_turn() && self.transcript.pending.is_empty() && self.completion.is_none()).then_some(s)
    }

    /// 입력창에 흐리게 보일 것: 인자 힌트 > 낱말 > 다음 질문 추천
    pub fn input_ghost(&self) -> Option<(GhostKind, &str)> {
        if let Some(h) = self.command_hint() {
            return Some((GhostKind::Hint, h));
        }
        if let Some(g) = self.compl_ghost.as_ref().filter(|_| self.completion.is_none()) {
            return Some((GhostKind::Word, g.rest.as_str()));
        }
        self.suggestion_ghost().map(|s| (GhostKind::Suggestion, s))
    }

    /// 메뉴를 닫고 지금 입력을 본 것으로 둔다 (붙여넣기 뒤)
    pub fn completion_quiet(&mut self) {
        self.completion = None;
        // 붙여 넣은 글로는 파일 후보 창도 띄우지 않는다
        self.file_forget();
        self.compl_seen = (self.input.text().to_string(), self.input.cursor());
    }

    /// 파일 후보의 기준 폴더를 제목에 보일 모양 ([`shown_dir`]). 실제 경로 풀기는 (기준 폴더, 세션 폴더)가 바뀔 때만
    fn answer_dir(&mut self, cwd: String) -> Option<String> {
        let key = (cwd, self.cwd.clone());
        if let Some((k, v)) = &self.file_dir_memo {
            if *k == key {
                return v.clone();
            }
        }
        let v = shown_dir(&key.0, &key.1);
        self.file_dir_memo = Some((key, v.clone()));
        v
    }

    /// 지금 맥락으로 메뉴를 만든다. `open`이면 낱말 길이·auto_show를 보지 않는다 (손으로 열었거나 이미 열려 있다)
    fn build_menu(&mut self, open: bool, manual: bool) -> Option<Menu> {
        let text = self.input.text().to_string();
        let cursor = self.input.cursor();
        let mut dir = None;
        let (kind, start, mid, entries) = match context(&text, cursor) {
            Context::Slash { start, query, mid } => (Kind::Slash, start, mid, slash_entries(&self.transcript.commands, &self.slash_commands, &query, mid)),
            Context::At { start, query } => {
                // 답을 기다리는 동안 앞 답으로 거르면 폴더도 앞 답의 것
                let answer = self.file_answer.as_ref().filter(|a| a.session_id == self.session_id);
                let entries = answer.map(|a| file_entries(a, &query)).unwrap_or_default();
                // 후보 폴더는 옛 코어의 CLI 후보일 때만 (경로가 그 폴더 기준 상대다). 이 코어의 후보는 보일 글이 늘 세션 폴더 기준이고,
                // 셸이 다른 폴더면 넣을 경로가 절대 경로라 폴더를 보일 까닭이 없다
                let cwd = answer.filter(|a| a.agent).and_then(|a| a.cwd.clone());
                dir = cwd.and_then(|c| self.answer_dir(c));
                (Kind::File, start, false, entries)
            }
            Context::Word(start, prefix) => {
                let n = prefix.chars().count();
                if !open && (!self.completion_opts.auto_show || n < self.completion_opts.min_length.max(1)) {
                    return None;
                }
                if !manual && n == 0 {
                    return None;
                }
                let skip = (start, cursor);
                let index = self.word_index();
                (Kind::Word, start, false, word_entries(index, &text, skip, &prefix))
            }
        };
        if entries.is_empty() {
            return None;
        }
        let mut m = Menu {
            kind,
            entries,
            selected: None,
            top: 0,
            start,
            manual,
            mid,
            docs: self.completion_opts.docs,
            docs_scroll: 0,
            selected_at: Instant::now(),
            docs_due: false,
            dir,
        };
        // 슬래시 명령·파일만 첫 줄을 미리 고른다 (낱말은 Enter가 보내기로 가게)
        if kind != Kind::Word {
            m.select(Some(0));
        }
        Some(m)
    }

    /// 그 동작이 지금 할 일이 있나. 없으면 키 처리기가 그 키를 원래대로 처리한다 (blink `fallback`)
    pub fn completion_applies(&self, c: Compl) -> bool {
        match (&self.completion, c) {
            (None, Compl::Show) => self.completion_allowed(),
            (None, Compl::AcceptGhost) => {
                (self.completion_allowed() && (self.compl_ghost.is_some() || self.suggestion_ghost().is_some())) || self.normal_suggestion_allowed()
            }
            (None, _) => false,
            (Some(_), Compl::Show) => false,
            (Some(m), Compl::Accept) => m.selected.is_some(),
            (Some(m), Compl::DocsDown | Compl::DocsUp) => m.docs_visible(),
            (Some(m), Compl::Docs) => m.kind == Kind::Slash,
            (Some(_), Compl::AcceptGhost) => false,
            (Some(_), _) => true,
        }
    }

    pub fn completion_action(&mut self, c: Compl) {
        match c {
            Compl::Show => {
                if self.completion.is_none() && self.completion_allowed() {
                    self.completion = self.build_menu(true, true);
                    self.compl_seen = (self.input.text().to_string(), self.input.cursor());
                    if self.completion.is_some() {
                        self.compl_ghost = None;
                    }
                }
            }
            // NORMAL: 다음 질문 추천만 넣고 커서를 마지막 글자에 둔다 (vim NORMAL처럼)
            Compl::AcceptGhost if self.vi_normal => {
                if let Some(t) = self.suggestion_ghost().map(String::from).filter(|_| self.input_free()) {
                    self.replace_keyword(0, 0, &t);
                    self.input.clamp_normal();
                    self.compl_seen = (self.input.text().to_string(), self.input.cursor());
                }
            }
            Compl::AcceptGhost => {
                if let Some(g) = self.compl_ghost.take() {
                    let end = self.input.cursor().max(g.start);
                    self.replace_keyword(g.start, end, &g.word);
                } else if let Some(s) = self.suggestion_ghost().map(String::from) {
                    self.replace_keyword(0, 0, &s);
                }
            }
            Compl::Hide => {
                self.completion = None;
                self.file_forget();
            }
            Compl::Next | Compl::Prev => {
                let Some(m) = self.completion.as_mut() else { return };
                let n = m.entries.len();
                let i = match (m.selected, c) {
                    (None, Compl::Next) => 0,
                    (None, _) => n - 1,
                    (Some(i), Compl::Next) => (i + 1) % n,
                    (Some(i), _) => (i + n - 1) % n,
                };
                m.select(Some(i));
                self.preview();
            }
            Compl::Accept | Compl::SelectAccept => {
                let Some(m) = self.completion.as_ref() else { return };
                let i = match (m.selected, c) {
                    (Some(i), _) => i,
                    (None, Compl::SelectAccept) => 0,
                    (None, _) => return,
                };
                self.accept(i);
            }
            Compl::Docs => {
                if let Some(m) = self.completion.as_mut() {
                    m.docs = !m.docs;
                    m.selected_at = Instant::now() - DOCS_DELAY;
                    m.docs_due = true;
                }
            }
            Compl::DocsDown => {
                if let Some(m) = self.completion.as_mut() {
                    m.docs_scroll += 4;
                }
            }
            Compl::DocsUp => {
                if let Some(m) = self.completion.as_mut() {
                    m.docs_scroll = m.docs_scroll.saturating_sub(4);
                }
            }
        }
    }

    /// 바꿀 자리 (start..커서)를 글로 바꾼다. 자동완성이 넣은 글은 다시 거르지 않게 본 것으로 둔다
    fn replace_keyword(&mut self, start: usize, end: usize, with: &str) {
        self.input.replace_range(start, end, with);
        self.compl_seen = (self.input.text().to_string(), self.input.cursor());
    }

    /// 고른 줄을 미리 넣는다 (blink `auto_insert`). 슬래시 명령은 이름까지 (빈칸은 넣을 때)
    fn preview(&mut self) {
        let Some(m) = self.completion.as_ref() else { return };
        let Some(e) = m.current() else { return };
        let with = match m.kind {
            Kind::Slash => format!("/{}", e.label),
            Kind::Word => e.label.clone(),
            Kind::File => at_text(e.insert.as_deref().unwrap_or(&e.label)),
        };
        let start = m.start;
        let end = self.input.cursor().max(start);
        self.replace_keyword(start, end, &with);
    }

    /// 넣고 닫는다. 슬래시 명령은 `/이름 `까지 (뒤에 빈칸이 이미 있으면 더 넣지 않는다). 보내지 않는다
    fn accept(&mut self, i: usize) {
        let Some(m) = self.completion.take() else { return };
        let Some(e) = m.entries.get(i) else { return };
        let text = self.input.text().to_string();
        let cursor = self.input.cursor();
        match m.kind {
            Kind::Slash => {
                // `/`부터 그 낱말 끝까지 바꾼다 (커서가 낱말 가운데 있어도)
                let end = text[cursor..].find(char::is_whitespace).map(|p| cursor + p).unwrap_or(text.len());
                let space = if text[end..].starts_with(char::is_whitespace) { "" } else { " " };
                let with = format!("/{}{space}", e.label);
                self.replace_keyword(m.start, end, &with);
                if !space.is_empty() {
                    return;
                }
                // 빈칸이 이미 있으면 그 뒤로
                let after = self.input.cursor() + text[end..].chars().next().map(char::len_utf8).unwrap_or(0);
                self.input.set_cursor(after);
                self.compl_seen = (self.input.text().to_string(), self.input.cursor());
            }
            Kind::Word => {
                let label = e.label.clone();
                self.replace_keyword(m.start, cursor.max(m.start), &label);
            }
            Kind::File => {
                // `@`부터 그 낱말 끝까지 바꾼다 (`@"…`면 닫는 따옴표까지). 폴더는 `@폴더/`까지 넣고 그 안을 다시 묻는다 (메뉴는 답이 오면 다시 뜬다)
                let quoted = text[m.start..].starts_with("@\"");
                let line_end = text[cursor..].find('\n').map(|p| cursor + p).unwrap_or(text.len());
                let end = if quoted {
                    text[cursor..line_end].find('"').map(|p| cursor + p + 1).unwrap_or(line_end)
                } else {
                    text[cursor..].find(char::is_whitespace).map(|p| cursor + p).unwrap_or(text.len())
                };
                let path = e.insert.as_deref().unwrap_or(&e.label);
                let dir = path.ends_with('/');
                let mut with = at_text(path);
                if dir && with.ends_with('"') {
                    // 따옴표 안에서 더 친다
                    with.pop();
                }
                // 뒤에 빈칸이 이미 있으면 더 넣지 않는다. 줄바꿈은 빈칸이 아니다 (커서가 다음 줄 처음으로 갔다)
                let spaced = text[end..].starts_with([' ', '\t']);
                let space = if dir || spaced { "" } else { " " };
                self.replace_keyword(m.start, end, &format!("{with}{space}"));
                if dir {
                    self.file_ask_for_context();
                } else {
                    self.file_forget();
                    if spaced {
                        let after = self.input.cursor() + 1;
                        self.input.set_cursor(after);
                        self.compl_seen = (self.input.text().to_string(), self.input.cursor());
                    }
                }
            }
        }
    }

    /// 입력창에 흐리게 보일 인자 힌트: `/이름 ` 뒤에 아직 아무것도 치지 않았을 때 (커서는 글 끝)
    pub fn command_hint(&self) -> Option<&str> {
        let text = self.input.text();
        if self.focus != WinName::INPUT || self.input.cursor() != text.len() {
            return None;
        }
        let rest = text.strip_prefix('/')?;
        let (name, args) = rest.split_once(char::is_whitespace)?;
        if name.is_empty() || !args.chars().all(char::is_whitespace) || args.contains('\n') {
            return None;
        }
        self.transcript.commands.iter().find(|c| c.name == name || c.aliases().contains(&name)).and_then(|c| c.hint())
    }

    /// 플러그인 state 표의 `ghost`: `{kind = "hint"|"word"|"suggestion", text}`
    pub fn ghost_state(&self) -> Option<serde_json::Value> {
        self.input_ghost().map(|(k, t)| {
            let kind = match k {
                GhostKind::Hint => "hint",
                GhostKind::Word => "word",
                GhostKind::Suggestion => "suggestion",
            };
            serde_json::json!({"kind": kind, "text": t})
        })
    }

    /// 플러그인 state 표의 `completion`
    pub fn completion_state(&self) -> Option<serde_json::Value> {
        self.completion.as_ref().map(|m| {
            serde_json::json!({
                "kind": m.kind.name(),
                "selected": m.selected.map(|i| i + 1),
                "total": m.entries.len(),
                "item": m.current().map(|e| e.label.clone()),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use porchr_proto::AvailableCommandInput;

    /// 설명 창 때: 고리 처음에 정하기 전에는 보이지 않고 깨어날 때를 준다. 정한 뒤에는 보이고 깨어날 때가 없다
    /// (정하지 않은 채 지난 시각을 계속 돌려주면 고리가 쉬지 않는다: App::fire_ui가 플러그인이 없어도 정한다). 고른 줄을 옮기면 다시
    #[test]
    fn docs_are_settled_once_and_leave_no_past_deadline() {
        let mut s = UiState::new("s".into(), "/".into(), None);
        s.transcript.commands = vec![AvailableCommand::named("compact"), AvailableCommand::named("context")];
        for c in "/co".chars() {
            s.input.insert_char(c);
        }
        s.completion_refresh();
        let m = s.completion.as_mut().unwrap();
        m.selected_at -= DOCS_DELAY;
        assert!(!m.docs_visible() && m.docs_deadline().is_some(), "정하기 전");
        m.settle_docs(Instant::now());
        assert!(m.docs_visible() && m.docs_deadline().is_none(), "정한 뒤: 깨어날 때가 남지 않는다");
        s.completion_action(Compl::Next);
        let m = s.completion.as_mut().unwrap();
        assert!(!m.docs_visible() && m.docs_deadline().is_some_and(|d| d > Instant::now()), "고른 줄을 옮기면 다시 잰다");
    }

    #[test]
    fn context_slash_only_at_start_in_first_word() {
        let slash = |start, q: &str, mid| Context::Slash { start, query: q.into(), mid };
        assert_eq!(context("/co", 3), slash(0, "co", false));
        assert_eq!(context("/", 1), slash(0, "", false));
        assert_eq!(context("/compact 짧게", 9), Context::Word(9, "".into()));
        // 글 가운데: 빈칸·줄바꿈 뒤의 /
        assert_eq!(context(" /co", 4), slash(1, "co", true));
        assert_eq!(context("이건 /tdd", "이건 /tdd".len()), slash("이건 ".len(), "tdd", true));
        assert_eq!(context("a\n/co", 5), slash(2, "co", true));
        // 경로는 아니다
        assert_eq!(context("src/co", 6), Context::Word(4, "co".into()));
        assert_eq!(context("x /Users/co", 11), Context::Word(9, "co".into()));
        assert_eq!(context("세션을 por", "세션을 por".len()), Context::Word("세션을 ".len(), "por".into()));
        assert_eq!(context("abc한글", "abc한글".len()), Context::Word(3, "한글".into()), "갈래가 다르면 다른 낱말");
        assert_eq!(context("porchr-ui", 9), Context::Word(7, "ui".into()));
    }

    #[test]
    fn words_split_by_class_and_skip_short_and_numbers() {
        let w: Vec<&str> = words("porchr-ui 세션을 지운다 2026 ab x_y_z 漢字テスト").into_iter().map(|(_, w)| w).collect();
        assert_eq!(w, vec!["porchr", "세션을", "지운다", "x_y_z", "漢字テスト"]);
    }

    fn cmd(name: &str, hint: Option<&str>, aliases: &[&str]) -> AvailableCommand {
        AvailableCommand {
            name: name.into(),
            description: format!("{name} 설명"),
            input: hint.map(|h| AvailableCommandInput { hint: h.into() }),
            meta: None,
        }
        .with_aliases(aliases.iter().map(|a| a.to_string()).collect())
    }

    /// `@` 후보의 기준 폴더: 세션 폴더와 같으면(같은 폴더의 다른 이름도) 없고, 아래면 `./상대`, 밖이면 `~`로 줄인 절대 경로
    #[test]
    fn shown_dir_only_when_not_the_session_folder() {
        let d = crate::testdir::TestDir::new("shown-dir");
        let session = d.join("묶음");
        std::fs::create_dir_all(session.join("porchr-docs/docs")).unwrap();
        std::fs::create_dir_all(d.join("other")).unwrap();
        std::os::unix::fs::symlink(&session, d.join("링크")).unwrap();
        let path = |p: std::path::PathBuf| p.to_str().unwrap().to_string();
        let s = path(session.clone());
        let link = path(d.join("링크"));
        assert_eq!(shown_dir(&s, &s), None, "같은 폴더");
        assert_eq!(shown_dir(&format!("{s}/"), &s), None);
        assert_eq!(shown_dir("", &s), None, "빈 글은 없는 것");
        assert_eq!(shown_dir(&link, &s), None, "같은 폴더의 다른 이름 (/tmp와 /private/tmp처럼)");
        assert_eq!(shown_dir(&s, &link), None);
        assert_eq!(shown_dir(&format!("{s}/porchr-docs"), &s).as_deref(), Some("./porchr-docs"), "아래면 상대 경로");
        assert_eq!(shown_dir(&format!("{link}/porchr-docs/docs/"), &s).as_deref(), Some("./porchr-docs/docs"), "링크를 거쳐도");
        let other = path(d.join("other"));
        assert_eq!(shown_dir(&other, &s), Some(crate::view::home_short(&other)), "밖이면 절대 경로");
        assert_eq!(shown_dir(&path(d.to_path_buf()), &s), Some(crate::view::home_short(&path(d.to_path_buf()))), "위 폴더도 밖");
        // 풀지 못하면 글자 그대로
        assert_eq!(shown_dir("/없는/곳", "/없는/곳/"), None);
        assert_eq!(shown_dir("/없는/곳/안", "/없는/곳").as_deref(), Some("./안"));
        assert_eq!(shown_dir("/없는/곳2", "/없는/곳").as_deref(), Some("/없는/곳2"), "이름 앞부분만 같은 폴더는 밖");
        assert_eq!(shown_dir("/없는/곳", "").as_deref(), Some("/없는/곳"), "세션 폴더를 모르면 절대 경로");
        // 홈 아래는 ~로, 홈 이름 앞부분만 같은 폴더는 그대로
        if let Some(home) = std::env::var("HOME").ok().map(|h| h.trim_end_matches('/').to_string()).filter(|h| !h.is_empty()) {
            assert_eq!(shown_dir(&format!("{home}/없는-폴더"), "/없는/곳").as_deref(), Some("~/없는-폴더"));
            assert_eq!(shown_dir(&format!("{home}x/y"), "/없는/곳"), Some(format!("{home}x/y")));
        }
    }

    #[test]
    fn slash_prefix_then_substring_then_fuzzy_and_aliases() {
        let cmds = vec![cmd("compact", Some("<지시>"), &[]), cmd("context", None, &[]), cmd("clear", None, &["reset", "new"]), cmd("code-review", None, &[])];
        let names = |q: &str| slash_entries(&cmds, &[], q, false).into_iter().map(|e| e.label).collect::<Vec<_>>();
        assert_eq!(names("co"), vec!["code-review", "compact", "context"]);
        assert_eq!(names("text"), vec!["context"]);
        assert_eq!(names("cpt"), vec!["compact"], "띄엄띄엄");
        assert_eq!(names("res"), vec!["clear"], "별칭으로");
        assert_eq!(slash_entries(&cmds, &[], "res", false)[0].via_alias.as_deref(), Some("reset"));
        assert_eq!(names("").len(), 4);
        assert_eq!(slash_entries(&cmds, &[], "rev", false)[0].matched, vec![5, 6, 7]);
        // 글 가운데: 스킬 표시가 없으면 다, 있으면 스킬만
        assert_eq!(slash_entries(&cmds, &[], "co", true).len(), 3);
        let mut cmds = cmds;
        cmds[3] = cmds[3].clone().with_skill(true);
        let mid = |q: &str| slash_entries(&cmds, &[], q, true).into_iter().map(|e| e.label).collect::<Vec<_>>();
        assert_eq!(mid("co"), vec!["code-review"]);
        assert_eq!(slash_entries(&cmds, &[], "co", false).len(), 3, "맨 앞은 다");
    }

    /// porchr가 맡는 명령(`porchr.slash.register`)도 같은 차례로 섞여 보이고(`porchr` 표시, 다른 이름으로도), 같은 이름·다른 이름의
    /// 에이전트 명령은 가린다. 글 가운데는 보이지 않는다
    #[test]
    fn porchr_slash_commands_join_the_menu_and_hide_the_agent_ones() {
        let cmds = vec![cmd("model", None, &[]), cmd("compact", None, &[]), cmd("continue-x", None, &[]), cmd("quit", None, &[])];
        let ours = |name: &str, aliases: &[&str]| crate::slash::SlashCommand {
            name: name.into(),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
            action: "a".into(),
            args: Default::default(),
            arg: None,
            desc: format!("{name} porchr"),
            hint: Some("[x]".into()),
        };
        let porchr = vec![ours("model", &[]), ours("resume", &["continue"]), ours("exit", &["quit"])];
        let got = |q: &str| slash_entries(&cmds, &porchr, q, false).into_iter().map(|e| (e.label, e.porchr)).collect::<Vec<_>>();
        assert_eq!(got("mo"), vec![("model".to_string(), true)], "같은 이름의 에이전트 명령은 가린다");
        assert_eq!(got("qu"), vec![("exit".to_string(), true)], "다른 이름(quit)과 같은 에이전트 명령도 가린다");
        assert_eq!(got("cont"), vec![("continue-x".to_string(), false), ("resume".to_string(), true)], "다른 이름으로 앞부분: 에이전트 것과 같은 등급이면 이름 차례");
        let e = slash_entries(&cmds, &porchr, "res", false).remove(0);
        assert_eq!((e.desc.as_str(), e.hint.as_deref(), e.aliases.clone()), ("resume porchr", Some("[x]"), vec!["continue".to_string()]));
        assert_eq!(got("").len(), 5, "porchr 셋 + 가리지 않은 에이전트 둘");
        assert!(slash_entries(&cmds, &porchr, "mo", true).iter().all(|e| !e.porchr), "글 가운데는 porchr 명령이 없다");
    }
}
