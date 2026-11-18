//! 맥락 보드 창 (P1 단계 5-2, ADR-0020, `context-board.md` 3장 Q4·8장). 오른쪽, 화면 위 끝부터 아래 끝까지 (폭 36칸).
//! 칸(기본 넷 결정·정할 것·할 일·메모 + 사용자 칸, ADR-0021)을 늘 보이고, 칸 안은 파일 순서에서 끝난 항목만 칸 맨 아래로 내린다.
//!
//! **경계 (ADR-0016 1단계, tree.rs와 같다):** 받는 것은 보드(`&Board`)뿐이고, 내놓는 것은 동작의 결과([`BoardOut`])와
//! 그릴 줄([`Row`])이다. 다른 UI 상태는 건드리지 않는다. 코어 호출·대화 창 옮기기는 board_state.rs가 한다.
//! P3에 패널 API가 생기면 이 파일을 Lua 플러그인으로 옮긴다. 키는 플러그인이 창 전용 키맵(`win = "board"`)으로 묶는다.
//! 동작 이름은 `board.*` (keymap.rs).
//!
//! 더하기·고치기 창([`BoardEdit`]): 첫 줄이 글, 다음 줄부터가 자세히. Tab·Shift+Tab으로 칸을 바꾼다.

use crate::wins::WinView;
use crate::input::TextInput;
use porchr_proto::{Board, BoardItem, BoardKind, BoardSection, SectionSource};
use std::collections::HashSet;

/// 보드 폭 기본값 (`porchr.opt.board_width`)
pub const DEFAULT_WIDTH: u16 = 36;
/// 대화 칸이 이만큼은 남아야 보드를 붙인다. 모자라면 오른쪽에 떠 있는 창 (ADR-0020)
pub const MAIN_MIN_WIDTH: u16 = 60;
/// 대화 창에서 블록을 더할 때 미리 채우는 글의 길이 (글자)
pub const BLOCK_TEXT_MAX: usize = 200;
/// visual로 고른 글을 더할 때 미리 채우는 글의 길이 (글자)
pub const SELECTION_TEXT_MAX: usize = 1000;

/// 줄을 가리키는 열쇠. 커서는 자리(번호)가 아니라 이것을 따라간다: 보드가 바뀌어도(Claude가 더해도) 커서가 튀지 않는다
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Section(BoardKind),
    Item(String),
}

/// 그릴 줄 하나 (칸 제목이나 항목)
#[derive(Debug, Clone)]
pub struct Row<'a> {
    pub key: Key,
    pub kind: BoardKind,
    pub item: Option<&'a BoardItem>,
    /// 칸 제목 줄이면 그 칸 (제목, 설명, 출처)
    pub section: Option<BoardSection>,
    /// 칸 제목 줄: 항목 수, 끝난 수, 접혔나
    pub count: usize,
    pub done: usize,
    pub collapsed: bool,
}

/// 동작의 결과. board_state.rs가 받아서 대화 창 옮기기·확인 창·코어 호출로 바꾼다
#[derive(Debug, Clone, PartialEq)]
pub enum BoardOut {
    None,
    /// 원래 메시지(이벤트 seq)로 간다. 둘째 값: 그 메시지가 있는 다른 세션 (앞 세션에서 복사한 항목, ADR-0033)
    Jump(u64, Option<String>),
    Notify(String),
}

/// 보드의 칸들 (기본 넷 → 설정 칸 → 세션 칸, ADR-0021). 옛 코어면 기본 넷. 칸이 없는 항목이 있으면 그 칸을 뒤에 더한다
pub fn sections(board: &Board) -> Vec<BoardSection> {
    let mut secs = board.sections();
    for it in &board.items {
        if !secs.iter().any(|s| s.kind == it.kind) {
            secs.push(BoardSection { title: it.kind.title(porchr_client::lang::current()).to_string(), kind: it.kind.clone(), desc: None, source: SectionSource::Session });
        }
    }
    secs
}

#[derive(Debug, Clone)]
pub struct BoardPane {
    pub open: bool,
    pub width: u16,
    cursor: Option<Key>,
    /// 커서 줄의 자리. 커서의 줄이 없어지면(지움) 이 자리 가까이로 간다
    cursor_at: usize,
    collapsed: HashSet<BoardKind>,
    /// 마지막으로 그린 화면 줄마다 그 줄이 든 보드 줄 (`usize::MAX`는 안내 줄, view가 적는다. 반 화면 이동이 쓴다).
    /// 보이는 줄 수·맨 위 줄은 보드 창의 보이는 곳 (창 저장소 `wins.view(board)`)
    pub lines: Vec<usize>,
}

impl Default for BoardPane {
    fn default() -> Self {
        Self { open: false, width: DEFAULT_WIDTH, cursor: None, cursor_at: 0, collapsed: HashSet::new(), lines: vec![] }
    }
}

impl BoardPane {
    /// 줄들: 칸(늘 보인다) → 그 안의 항목 (안 끝난 것 먼저, 그다음 끝난 것. 각각 파일 순서). 접은 칸은 제목 줄만
    pub fn rows<'a>(&self, board: &'a Board) -> Vec<Row<'a>> {
        let mut rows = vec![];
        for sec in sections(board) {
            let kind = sec.kind.clone();
            let items: Vec<&BoardItem> = board.items.iter().filter(|i| i.kind == kind).collect();
            let collapsed = self.collapsed.contains(&kind);
            rows.push(Row {
                key: Key::Section(kind.clone()),
                kind: kind.clone(),
                item: None,
                section: Some(sec),
                count: items.len(),
                done: items.iter().filter(|i| i.done).count(),
                collapsed,
            });
            if !collapsed {
                for i in items.iter().filter(|i| !i.done).chain(items.iter().filter(|i| i.done)) {
                    rows.push(Row { key: Key::Item(i.id.clone()), kind: kind.clone(), item: Some(i), section: None, count: 0, done: 0, collapsed: false });
                }
            }
        }
        rows
    }

    /// 커서 줄의 자리
    pub fn cursor_index(&self, rows: &[Row]) -> usize {
        if rows.is_empty() {
            return 0;
        }
        self.cursor.as_ref().and_then(|k| rows.iter().position(|r| &r.key == k)).unwrap_or(self.cursor_at.min(rows.len() - 1))
    }

    fn move_to(&mut self, rows: &[Row], i: usize) {
        if let Some(r) = rows.get(i) {
            self.cursor = Some(r.key.clone());
            self.cursor_at = i;
        }
    }

    /// 보드가 바뀐 뒤: 커서 줄이 없어졌으면 그 자리에 올라온 줄을 커서로 삼는다 (다음에 또 바뀌어도 그 줄을 따라가게)
    pub fn settle(&mut self, board: &Board) {
        let rows = self.rows(board);
        let at = self.cursor_index(&rows);
        self.move_to(&rows, at);
    }

    /// 커서를 이 항목에 둔다 (더한 항목). 접힌 칸이면 편다
    pub fn reveal(&mut self, board: &Board, id: &str) {
        if let Some(i) = board.get(id) {
            self.collapsed.remove(&i.kind);
        }
        self.cursor = Some(Key::Item(id.to_string()));
        let rows = self.rows(board);
        if let Some(at) = rows.iter().position(|r| r.key == Key::Item(id.to_string())) {
            self.cursor_at = at;
        }
    }

    /// 커서를 이 칸 제목에 둔다 (더한 칸)
    pub fn reveal_section(&mut self, kind: BoardKind) {
        self.cursor = Some(Key::Section(kind));
    }

    /// 커서를 `d`만큼 옮긴다 (끝에서 멈춘다)
    pub fn step(&mut self, board: &Board, d: isize) {
        let rows = self.rows(board);
        if rows.is_empty() {
            return;
        }
        let at = (self.cursor_index(&rows) as isize + d).clamp(0, rows.len() as isize - 1) as usize;
        self.move_to(&rows, at);
    }

    pub fn first(&mut self, board: &Board) {
        let rows = self.rows(board);
        self.move_to(&rows, 0);
    }

    pub fn last(&mut self, board: &Board) {
        let rows = self.rows(board);
        self.move_to(&rows, rows.len().saturating_sub(1));
    }

    /// `n`번째 줄로 (0부터, 넘치면 끝 줄). vim의 `{count}G`
    pub fn goto(&mut self, board: &Board, n: usize) {
        let rows = self.rows(board);
        self.move_to(&rows, n.min(rows.len().saturating_sub(1)));
    }

    /// Ctrl+d·Ctrl+u: 반 화면 아래·위 (vim과 같다: 보이는 곳과 커서를 같이 반 화면씩). 항목은 여러 화면 줄일 수 있어서
    /// 화면 줄로 세고, 커서는 그 줄이 든 항목으로 간다. 아직 그린 적이 없으면 반 화면 = 5줄
    pub fn half_page(&mut self, board: &Board, view: &mut WinView, down: bool) {
        let rows = self.rows(board);
        if rows.is_empty() {
            return;
        }
        let cur = self.cursor_index(&rows);
        let half = (view.height / 2).max(1);
        let valid: Vec<(usize, usize)> = self.lines.iter().copied().enumerate().filter(|(_, r)| *r < rows.len()).collect();
        if valid.is_empty() {
            self.step(board, if down { 5 } else { -5 });
            return;
        }
        let first = valid.iter().find(|(_, r)| *r == cur).map(|(l, _)| *l).unwrap_or(0);
        let want = if down { first + half } else { first.saturating_sub(half) };
        // 그 화면 줄에 있는(없으면 가장 가까운) 보드 줄
        let mut to = valid.iter().rev().find(|(l, _)| *l <= want).map(|(_, r)| *r).unwrap_or(0);
        if down && to <= cur {
            to = (cur + 1).min(rows.len() - 1);
        } else if !down && to >= cur {
            to = cur.saturating_sub(1);
        }
        self.move_to(&rows, to);
        let max_top = self.lines.len().saturating_sub(view.height.max(1));
        view.top = if down { (view.top + half).min(max_top) } else { view.top.saturating_sub(half) };
    }

    /// `}`: 다음 칸 제목으로 (없으면 끝 줄). `{`: 항목이면 그 칸 제목으로, 제목이면 앞 칸 제목으로 (트리의 폴더 이동과 같다)
    pub fn section_step(&mut self, board: &Board, forward: bool) {
        let rows = self.rows(board);
        if rows.is_empty() {
            return;
        }
        let at = self.cursor_index(&rows);
        let is_section = |r: &Row| matches!(r.key, Key::Section(_));
        let to = if forward {
            rows.iter().enumerate().skip(at + 1).find(|(_, r)| is_section(r)).map(|(i, _)| i).unwrap_or(rows.len() - 1)
        } else {
            rows[..at].iter().rposition(is_section).unwrap_or(0)
        };
        self.move_to(&rows, to);
    }

    /// 커서 줄의 항목 (칸 제목이면 None)
    pub fn cursor_item<'a>(&self, board: &'a Board) -> Option<&'a BoardItem> {
        let rows = self.rows(board);
        rows.get(self.cursor_index(&rows)).and_then(|r| r.item)
    }

    /// 커서 줄이 칸 제목이면 그 칸
    pub fn cursor_section(&self, board: &Board) -> Option<BoardSection> {
        let rows = self.rows(board);
        rows.get(self.cursor_index(&rows)).and_then(|r| r.section.clone())
    }

    /// 커서가 있는 칸 (더하기가 쓸 칸)
    pub fn cursor_kind(&self, board: &Board) -> BoardKind {
        let rows = self.rows(board);
        rows.get(self.cursor_index(&rows)).map(|r| r.kind.clone()).unwrap_or(BoardKind::Note)
    }

    /// Enter: 항목이면 원래 메시지로, 칸 제목이면 접거나 편다
    pub fn open_row(&mut self, board: &Board) -> BoardOut {
        let rows = self.rows(board);
        let Some(row) = rows.get(self.cursor_index(&rows)) else { return BoardOut::None };
        match row.item {
            Some(i) => match i.seq {
                Some(seq) => BoardOut::Jump(seq, i.seq_session.clone()),
                None => BoardOut::Notify(t!("board.no_source").into_owned()),
            },
            None => {
                let kind = row.kind.clone();
                self.toggle_section(kind);
                BoardOut::None
            }
        }
    }

    /// `za`: 커서가 있는 칸을 접거나 편다. 접힌 칸 안에 있던 커서는 그 칸 제목으로
    pub fn fold(&mut self, board: &Board) {
        let kind = self.cursor_kind(board);
        self.toggle_section(kind);
    }

    fn toggle_section(&mut self, kind: BoardKind) {
        if !self.collapsed.remove(&kind) {
            self.collapsed.insert(kind.clone());
            if matches!(self.cursor, Some(Key::Item(_))) {
                self.cursor = Some(Key::Section(kind));
            }
        }
    }
}

/// 다음·앞 칸 (더하기·고치기 창의 Tab·Shift+Tab): 보드의 칸을 돈다 (사용자 칸까지)
pub fn cycle_kind(kinds: &[BoardKind], k: &BoardKind, forward: bool) -> BoardKind {
    if kinds.is_empty() {
        return k.clone();
    }
    let n = kinds.len();
    let i = kinds.iter().position(|x| x == k).unwrap_or(n - 1);
    kinds[if forward { (i + 1) % n } else { (i + n - 1) % n }].clone()
}

/// 미리 채울 글: 줄바꿈과 겹친 빈칸을 빈칸 하나로, 앞뒤 빈칸을 빼고, `max`글자까지 (넘치면 …)
pub fn one_line(s: &str, max: usize) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= max {
        return joined;
    }
    let mut out: String = joined.chars().take(max).collect();
    out.push('…');
    out
}

/// 더하기·고치기 창이 무엇을 하나
#[derive(Debug, Clone, PartialEq)]
pub enum EditTarget {
    /// 새 항목. 대화 창에서 더하면 그 블록의 첫 이벤트 seq
    Add { seq: Option<u64> },
    /// 이 항목을 고친다 (처음 글·자세히·칸: 바뀐 것만 보낸다)
    Edit { id: String, text: String, detail: Option<String>, kind: BoardKind },
    /// 이 세션에 칸을 더한다 (첫 줄 이름, 다음 줄 설명, ADR-0021)
    SectionAdd,
    /// 이 세션의 칸 이름·설명을 고친다
    SectionEdit { name: String, desc: Option<String> },
}

impl EditTarget {
    /// 칸을 다루는 창인가 (Tab으로 칸을 바꾸지 않는다)
    pub fn is_section(&self) -> bool {
        matches!(self, Self::SectionAdd | Self::SectionEdit { .. })
    }
}

/// 더하기·고치기 창 (가운데 떠 있는 창). 열려 있으면 모든 키를 먼저 받는다
#[derive(Debug, Clone)]
pub struct BoardEdit {
    pub target: EditTarget,
    pub kind: BoardKind,
    /// Tab으로 도는 칸들 (창을 열 때의 보드 칸)
    pub kinds: Vec<BoardKind>,
    pub input: TextInput,
}

/// 창에서 Enter를 눌렀을 때 낼 것
#[derive(Debug, Clone, PartialEq)]
pub enum EditSubmit {
    Add { kind: BoardKind, text: String, detail: Option<String>, seq: Option<u64> },
    /// 바뀐 것만 Some. detail의 빈 글은 자세히 지우기
    Update { id: String, kind: Option<BoardKind>, text: Option<String>, detail: Option<String> },
    SectionAdd { name: String, desc: Option<String> },
    /// 바뀐 것만 Some. desc의 빈 글은 설명 지우기
    SectionUpdate { name: String, new_name: Option<String>, desc: Option<String> },
    /// 바뀐 것이 없다 (창만 닫는다)
    Nothing,
}

impl BoardEdit {
    pub fn add(kind: BoardKind, kinds: Vec<BoardKind>, text: &str, seq: Option<u64>) -> Self {
        let mut input = TextInput::default();
        input.set_text(text);
        Self { target: EditTarget::Add { seq }, kind, kinds, input }
    }

    /// 고치기: 첫 줄에 글, 자세히가 있으면 다음 줄부터
    pub fn edit(item: &BoardItem, kinds: Vec<BoardKind>) -> Self {
        let mut input = TextInput::default();
        let body = match &item.detail {
            Some(d) => format!("{}\n{d}", item.text),
            None => item.text.clone(),
        };
        input.set_text(&body);
        let kind = item.kind.clone();
        Self { target: EditTarget::Edit { id: item.id.clone(), text: item.text.clone(), detail: item.detail.clone(), kind: kind.clone() }, kind, kinds, input }
    }

    /// 칸 더하기: 첫 줄 이름, 다음 줄 설명
    pub fn section_add() -> Self {
        Self { target: EditTarget::SectionAdd, kind: BoardKind::Note, kinds: vec![], input: TextInput::default() }
    }

    /// 칸 고치기 (이 세션의 칸)
    pub fn section_edit(sec: &BoardSection) -> Self {
        let mut input = TextInput::default();
        let body = match &sec.desc {
            Some(d) => format!("{}\n{d}", sec.title),
            None => sec.title.clone(),
        };
        input.set_text(&body);
        Self { target: EditTarget::SectionEdit { name: sec.kind.name().to_string(), desc: sec.desc.clone() }, kind: sec.kind.clone(), kinds: vec![], input }
    }

    /// Tab·Shift+Tab: 칸 바꾸기 (항목 창만)
    pub fn cycle(&mut self, forward: bool) {
        if !self.target.is_section() {
            self.kind = cycle_kind(&self.kinds, &self.kind, forward);
        }
    }

    /// 글을 (한 줄 글, 자세히)로 나눈다. 글이 비면 None
    fn split(&self) -> Option<(String, Option<String>)> {
        let t = self.input.text();
        let (head, rest) = t.split_once('\n').unwrap_or((t, ""));
        let text = head.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return None;
        }
        let lines: Vec<&str> = rest.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        Some((text, (!lines.is_empty()).then(|| lines.join("\n"))))
    }

    /// Enter. 글이 비었으면 Err(알릴 말): 창은 그대로
    pub fn submit(&self) -> Result<EditSubmit, std::borrow::Cow<'static, str>> {
        let Some((text, detail)) = self.split() else {
            return Err(match self.target {
                EditTarget::Add { .. } => t!("board.empty_text_add"),
                EditTarget::Edit { .. } => t!("board.empty_text_edit"),
                EditTarget::SectionAdd | EditTarget::SectionEdit { .. } => t!("board.empty_section_name"),
            });
        };
        Ok(match &self.target {
            EditTarget::Add { seq } => EditSubmit::Add { kind: self.kind.clone(), text, detail, seq: *seq },
            EditTarget::Edit { id, text: old_text, detail: old_detail, kind: old_kind } => {
                let kind = (self.kind != *old_kind).then(|| self.kind.clone());
                let new_text = (text != *old_text).then_some(text);
                let new_detail = (detail != *old_detail).then(|| detail.unwrap_or_default());
                if kind.is_none() && new_text.is_none() && new_detail.is_none() {
                    EditSubmit::Nothing
                } else {
                    EditSubmit::Update { id: id.clone(), kind, text: new_text, detail: new_detail }
                }
            }
            // 설명은 한 줄 (여러 줄이면 이어 붙인다)
            EditTarget::SectionAdd => EditSubmit::SectionAdd { name: text, desc: detail.map(|d| one_line(&d, usize::MAX)) },
            EditTarget::SectionEdit { name, desc: old_desc } => {
                let desc = detail.map(|d| one_line(&d, usize::MAX));
                let new_name = (text != *name).then_some(text);
                let new_desc = (desc != *old_desc).then(|| desc.unwrap_or_default());
                if new_name.is_none() && new_desc.is_none() {
                    EditSubmit::Nothing
                } else {
                    EditSubmit::SectionUpdate { name: name.clone(), new_name, desc: new_desc }
                }
            }
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn item(id: &str, kind: BoardKind, text: &str, done: bool, seq: Option<u64>) -> BoardItem {
        BoardItem { id: id.into(), kind, text: text.into(), detail: None, done, seq, seq_session: None }
    }

    fn board() -> Board {
        Board {
            items: vec![
                item("b1", BoardKind::Decision, "권한은 settings.json", false, Some(10)),
                item("b2", BoardKind::Todo, "문서 읽기", true, Some(12)),
                item("b3", BoardKind::Todo, "MCP 붙이기", false, Some(20)),
                item("b4", BoardKind::Question, "보드를 프로젝트마다?", false, None),
                item("b5", BoardKind::Note, "메모 하나", false, None),
            ],
            ..Default::default()
        }
    }

    fn keys(p: &BoardPane, b: &Board) -> Vec<String> {
        p.rows(b)
            .iter()
            .map(|r| match &r.key {
                Key::Section(k) => format!("[{}]", k.title(porchr_proto::Lang::Ko)),
                Key::Item(id) => id.clone(),
            })
            .collect()
    }

    fn cursor(p: &BoardPane, b: &Board) -> String {
        keys(p, b)[p.cursor_index(&p.rows(b))].clone()
    }

    #[test]
    fn rows_keep_four_sections_and_sink_done_items() {
        let b = board();
        let p = BoardPane::default();
        assert_eq!(keys(&p, &b), vec!["[결정]", "b1", "[정할 것]", "b4", "[할 일]", "b3", "b2", "[메모]", "b5"], "끝난 할 일은 칸 맨 아래 (옛 코어처럼 칸 목록이 없으면 기본 넷)");
        let rows = p.rows(&b);
        assert_eq!((rows[4].count, rows[4].done), (2, 1), "할 일 칸 제목: 2개 중 1개 끝");
        let empty = Board::default();
        assert_eq!(keys(&p, &empty), vec!["[결정]", "[정할 것]", "[할 일]", "[메모]"], "빈 보드도 칸 넷");
    }

    #[test]
    fn cursor_follows_the_item_and_moves() {
        let mut b = board();
        let mut p = BoardPane::default();
        assert_eq!(cursor(&p, &b), "[결정]", "처음은 맨 위");
        p.step(&b, 3);
        assert_eq!(cursor(&p, &b), "b4");
        // Claude가 결정을 더해도 커서는 b4에 남는다
        b.items.insert(1, item("b6", BoardKind::Decision, "새 결정", false, Some(30)));
        p.settle(&b);
        assert_eq!(cursor(&p, &b), "b4");
        // b4가 지워지면 그 자리에 올라온 줄로 (그리고 그 줄을 따라간다)
        b.items.retain(|i| i.id != "b4");
        p.settle(&b);
        assert_eq!(cursor(&p, &b), "[할 일]");
        p.section_step(&b, true);
        assert_eq!(cursor(&p, &b), "[메모]", "}} 다음 칸");
        p.section_step(&b, true);
        assert_eq!(cursor(&p, &b), "b5", "다음 칸이 없으면 끝 줄");
        p.section_step(&b, false);
        assert_eq!(cursor(&p, &b), "[메모]", "{{ 항목이면 그 칸 제목");
        p.section_step(&b, false);
        assert_eq!(cursor(&p, &b), "[할 일]", "{{ 제목이면 앞 칸");
        p.goto(&b, 1);
        assert_eq!(cursor(&p, &b), "b1");
        p.last(&b);
        assert_eq!(cursor(&p, &b), "b5");
        p.step(&b, 9);
        assert_eq!(cursor(&p, &b), "b5", "끝에서 멈춘다");
        p.first(&b);
        assert_eq!(cursor(&p, &b), "[결정]");
    }

    #[test]
    fn half_page_moves_by_screen_lines() {
        let b = Board { items: (1..=20).map(|n| item(&format!("b{n}"), BoardKind::Note, "메모", false, None)).collect(), ..Default::default() };
        let mut p = BoardPane::default();
        let mut v = WinView::default();
        p.half_page(&b, &mut v, true);
        assert_eq!(cursor(&p, &b), "b2", "그린 적이 없으면 다섯 줄 (빈 칸 제목 셋, 메모 제목, b1 다음)");
        // 그린 모양: 한 줄짜리 줄들, 보이는 줄 10
        p.lines = (0..p.rows(&b).len()).collect();
        v.height = 10;
        p.first(&b);
        p.half_page(&b, &mut v, true);
        assert_eq!((cursor(&p, &b), v.top), ("b2".to_string(), 5), "반 화면(5줄) 아래, 보이는 곳도");
        p.half_page(&b, &mut v, false);
        assert_eq!((cursor(&p, &b), v.top), ("[결정]".to_string(), 0));
        p.last(&b);
        p.half_page(&b, &mut v, true);
        assert_eq!(cursor(&p, &b), "b20", "끝에서 멈춘다");
        // 감긴 항목: 한 보드 줄이 여러 화면 줄이어도 커서는 그 항목으로
        p.lines = vec![0, 1, 1, 1, 1, 1, 1, 2, 3, 4];
        p.first(&b);
        p.half_page(&b, &mut v, true);
        assert_eq!(cursor(&p, &b), "[정할 것]", "보드 줄 1이 여섯 화면 줄이면 다섯 줄 아래는 그 줄");
    }

    #[test]
    fn enter_jumps_or_folds_and_reveal_unfolds() {
        let b = board();
        let mut p = BoardPane::default();
        p.step(&b, 1);
        assert_eq!(p.open_row(&b), BoardOut::Jump(10, None), "항목의 Enter는 원래 메시지로");
        p.step(&b, 2);
        assert_eq!(cursor(&p, &b), "b4");
        assert!(matches!(p.open_row(&b), BoardOut::Notify(_)), "손으로 더한 항목은 원래 메시지가 없다");
        assert_eq!(p.cursor_kind(&b), BoardKind::Question);
        // za: 칸을 접으면 커서는 칸 제목으로, Enter로 편다
        p.fold(&b);
        assert_eq!(keys(&p, &b), vec!["[결정]", "b1", "[정할 것]", "[할 일]", "b3", "b2", "[메모]", "b5"]);
        assert_eq!(cursor(&p, &b), "[정할 것]");
        assert_eq!(p.open_row(&b), BoardOut::None);
        assert_eq!(keys(&p, &b).len(), 9, "제목 줄 Enter는 펴기");
        // 접힌 칸의 항목을 보이면(더한 항목) 편다
        p.fold(&b);
        p.reveal(&b, "b4");
        assert_eq!(cursor(&p, &b), "b4");
        assert!(p.cursor_item(&b).is_some_and(|i| i.text == "보드를 프로젝트마다?"));
        // 아직 보드에 없는 항목도 커서로 삼는다 (board.changed가 뒤에 온다)
        p.reveal(&b, "b9");
        let mut later = b.clone();
        later.items.push(item("b9", BoardKind::Note, "곧 온다", false, None));
        assert_eq!(cursor(&p, &later), "b9");
    }

    #[test]
    fn edit_box_splits_text_and_detail_and_sends_only_changes() {
        let mut e = BoardEdit::add(BoardKind::Note, BoardKind::ALL.to_vec(), "  첫 줄\n  자세히 1 \n\n 자세히 2", Some(7));
        assert_eq!(
            e.submit(),
            Ok(EditSubmit::Add { kind: BoardKind::Note, text: "첫 줄".into(), detail: Some("자세히 1\n자세히 2".into()), seq: Some(7) })
        );
        e.cycle(true);
        assert_eq!(e.kind, BoardKind::Decision, "메모 다음은 (돌아서) 결정");
        assert_eq!(cycle_kind(&BoardKind::ALL, &BoardKind::Decision, false), BoardKind::Note);
        e.input.set_text("\n자세히만");
        assert!(e.submit().is_err(), "글이 비면 낼 수 없다");

        let mut it = item("b3", BoardKind::Question, "CI를 붙일지", false, Some(5));
        it.detail = Some("GitHub Actions?".into());
        let mut e = BoardEdit::edit(&it, BoardKind::ALL.to_vec());
        assert_eq!(e.input.text(), "CI를 붙일지\nGitHub Actions?");
        assert_eq!(e.submit(), Ok(EditSubmit::Nothing), "그대로면 보내지 않는다");
        e.kind = BoardKind::Decision;
        e.input.set_text("CI는 GitHub Actions로");
        assert_eq!(
            e.submit(),
            Ok(EditSubmit::Update { id: "b3".into(), kind: Some(BoardKind::Decision), text: Some("CI는 GitHub Actions로".into()), detail: Some(String::new()) }),
            "자세히를 지우면 빈 글을 보낸다"
        );
    }

    #[test]
    fn user_sections_rows_cycle_and_section_box() {
        let req = BoardKind::Custom("요구사항".into());
        let risk = BoardKind::Custom("위험".into());
        let mut secs: Vec<BoardSection> = BoardKind::ALL.into_iter().map(|k| BoardSection::builtin(k, porchr_proto::Lang::Ko)).collect();
        secs.push(BoardSection { kind: req.clone(), title: "요구사항".into(), desc: Some("요구한 것".into()), source: SectionSource::Config });
        secs.push(BoardSection { kind: risk.clone(), title: "위험".into(), desc: None, source: SectionSource::Session });
        let b = Board {
            items: vec![item("b1", req.clone(), "한글 입력", false, None), item("b2", BoardKind::Custom("고아".into()), "칸 없는 항목", false, None)],
            sections: secs,
        };
        let mut p = BoardPane::default();
        assert_eq!(keys(&p, &b), vec!["[결정]", "[정할 것]", "[할 일]", "[메모]", "[요구사항]", "b1", "[위험]", "[고아]", "b2"], "기본 넷 → 설정 칸 → 세션 칸, 칸이 없는 항목도 잃지 않는다");
        p.goto(&b, 6);
        assert_eq!(p.cursor_section(&b).map(|s| s.source), Some(SectionSource::Session));
        assert_eq!(p.cursor_kind(&b), risk, "a는 커서 칸(사용자 칸)에 더한다");
        // Tab은 사용자 칸까지 돈다
        let kinds: Vec<BoardKind> = sections(&b).into_iter().map(|s| s.kind).collect();
        let mut e = BoardEdit::add(BoardKind::Note, kinds, "", None);
        e.cycle(true);
        assert_eq!(e.kind, req);
        // 칸 더하기 창: 첫 줄 이름, 다음 줄 설명 (Tab은 칸을 바꾸지 않는다)
        let mut e = BoardEdit::section_add();
        e.input.set_text("일정\n언제까지 할지\n둘째 줄");
        e.cycle(true);
        assert_eq!(e.submit(), Ok(EditSubmit::SectionAdd { name: "일정".into(), desc: Some("언제까지 할지 둘째 줄".into()) }));
        // 칸 고치기 창: 바뀐 것만
        let sec = sections(&b)[5].clone();
        let mut e = BoardEdit::section_edit(&sec);
        assert_eq!((e.input.text(), e.submit()), ("위험", Ok(EditSubmit::Nothing)));
        e.input.set_text("리스크\n깨질 수 있는 것");
        assert_eq!(e.submit(), Ok(EditSubmit::SectionUpdate { name: "위험".into(), new_name: Some("리스크".into()), desc: Some("깨질 수 있는 것".into()) }));
    }

    #[test]
    fn one_line_joins_and_cuts() {
        assert_eq!(one_line("  a\n b  c ", 10), "a b c");
        assert_eq!(one_line("가나다라마", 3), "가나다…");
    }
}
