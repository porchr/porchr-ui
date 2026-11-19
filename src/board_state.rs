//! 맥락 보드 창과 나머지 UI 상태를 잇는다 (단계 5-2, ADR-0020). 창 자체(줄, 커서, 접기)는 board.rs, 그리기는 view.rs.
//! 여기서 하는 것: 열기·닫기·포커스, 보드 동작(`board.*`) → 코어에 보낼 일(Effect)·확인 창·대화 창 옮기기,
//! 원래 메시지로 가기(Enter)와 미리 보기(`p`), 더하기·고치기 창의 키, 대화 창에서 지금 블록을 보드에 더하기,
//! `/clear` 앞 세션의 보드에서 골라 가져오기(`board.copy_prev`, ADR-0033).

use crate::board::{one_line, BoardEdit, BoardOut, EditSubmit, BLOCK_TEXT_MAX, SELECTION_TEXT_MAX};
use crate::keymap::{Action, WinName};
use crate::overlay::Confirm;
use crate::state::{Effect, UiState};
use porchr_proto::{Board, BoardKind, SectionSource};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// 보드의 칸 (더하기·고치기 창의 Tab이 돈다)
fn kinds(board: &Board) -> Vec<BoardKind> {
    crate::board::sections(board).into_iter().map(|s| s.kind).collect()
}

impl UiState {
    /// 코어가 보낸 보드 (`board.get`, `board.changed`). 커서는 항목을 따라간다
    pub fn set_board(&mut self, board: Board) {
        self.board_pane.settle(&board);
        self.board = Some(board);
        self.board_err = None;
    }

    /// 보드가 떠 있는 창인가: 붙은 트리 + 보드 + 대화 칸(60)이 화면에 안 들어가면 (ADR-0020)
    pub fn board_floating(&self) -> bool {
        // 왼쪽에 붙은 세션 트리(화면 플러그인의 Lua 창, 로드맵 UP-3)가 마지막 그림에서 차지한 폭 (넓혔으면 그 폭, 검토 R4)
        let tree = self.wins.docked_width(WinName::TREE);
        self.board_pane.open && self.screen_width() < tree + self.board_pane.width + crate::board::MAIN_MIN_WIDTH
    }

    /// 보드를 그리나. 떠 있는 창이면 보드에 있을 때만 보인다
    pub fn board_visible(&self) -> bool {
        self.board_pane.open && (!self.board_floating() || self.focus == WinName::BOARD)
    }

    /// 보드에서 대화 쪽(들어오기 전 창)으로 나간다. 보드는 위아래 끝까지 닿아서 왼쪽은 늘 대화 쪽이다
    pub(crate) fn leave_board(&mut self) {
        let back = if matches!(self.board_return, WinName::BOARD | WinName::TREE) { WinName::TRANSCRIPT } else { self.board_return };
        let back = self.usable(back);
        self.set_focus(back);
    }

    /// 보드 창을 열고 그 항목에 커서를 둔다 (세션 찾기의 보드 항목). 보드는 세션에 붙을 때 읽어 두니, 없으면 읽지 못한 것이다:
    /// 알리고 그만둔다 (기다렸다가 나중에 포커스를 빼앗지 않게)
    pub(crate) fn board_show_item(&mut self, id: &str) {
        let Some(board) = self.board.clone() else {
            let why = self.board_err.clone().unwrap_or_else(|| t!("board_state.not_read_yet").into_owned());
            self.error(t!("board_state.show_item_failed", error = why));
            return;
        };
        if board.get(id).is_none() {
            self.notify(t!("board_state.no_item"));
            return;
        }
        self.board_pane.open = true;
        self.board_pane.reveal(&board, id);
        if self.focus != WinName::BOARD {
            self.set_focus(WinName::BOARD);
        }
    }

    /// `board.toggle`: 열면 보드로 간다. 열려 있으면 닫는다 (트리와 같다)
    fn board_toggle(&mut self) {
        if !self.board_pane.open {
            self.board_pane.open = true;
            self.set_focus(WinName::BOARD);
        } else if self.focus == WinName::BOARD {
            self.leave_board();
            self.board_pane.open = false;
        } else if self.board_floating() {
            self.set_focus(WinName::BOARD);
        } else {
            self.board_pane.open = false;
        }
    }

    /// 보드 동작. 보드 안 동작은 보드에 있을 때만 먹는다 (다른 창에서 불러도 커서가 몰래 움직이지 않게)
    pub(crate) fn board_action(&mut self, a: Action, count: Option<usize>) -> Option<Effect> {
        let n = count.unwrap_or(1).max(1);
        match a {
            Action::BoardToggle => {
                self.board_toggle();
                return None;
            }
            Action::BoardAddBlock => {
                self.board_add_block();
                return None;
            }
            // 앞 세션은 `/clear`로 이 세션을 연 세션 하나 (ADR-0033), fork한 앞 세션 (ADR-0038 결정 5, 로드맵 U-d2),
            // 아니면 흐름의 앞 단계 세션 (ADR-0036 결정 7, 로드맵 P4-3b)
            Action::BoardCopyPrev => {
                let me = self.sessions.get(&self.session_id);
                let before = me.and_then(|i| i.cleared_from.clone()).or_else(|| me.and_then(|i| i.forked_from.clone()));
                match before.or_else(|| self.prev_step_session()) {
                    Some(from) => return Some(Effect::BoardCopyOpen(from)),
                    None => self.notify(t!("board_state.no_prev_session")),
                }
                return None;
            }
            _ if self.focus != WinName::BOARD => return None,
            _ => {}
        }
        let Some(board) = self.board.clone() else {
            match self.board_err.clone() {
                Some(e) => self.error(e),
                None => self.notify(t!("board_state.not_loaded")),
            }
            return None;
        };
        let pane = &mut self.board_pane;
        match a {
            Action::BoardDown => pane.step(&board, n as isize),
            Action::BoardUp => pane.step(&board, -(n as isize)),
            Action::BoardFirst | Action::BoardLast if count.is_some() => pane.goto(&board, n - 1),
            Action::BoardFirst => pane.first(&board),
            Action::BoardLast => pane.last(&board),
            Action::BoardPrevSection | Action::BoardNextSection => {
                for _ in 0..n {
                    pane.section_step(&board, a == Action::BoardNextSection);
                }
            }
            Action::BoardFold => pane.fold(&board),
            Action::BoardHalfDown | Action::BoardHalfUp => pane.half_page(&board, self.wins.view_mut(WinName::BOARD), a == Action::BoardHalfDown),
            Action::BoardOpen => match pane.open_row(&board) {
                BoardOut::Jump(seq, Some(sid)) if sid != self.session_id => return self.board_jump_other(&sid, seq),
                BoardOut::Jump(seq, _) => self.board_jump(seq),
                BoardOut::Notify(m) => self.notify(m),
                BoardOut::None => {}
            },
            Action::BoardPreview => match pane.cursor_item(&board).map(|i| (i.seq, i.seq_session.clone())) {
                Some((Some(_), Some(sid))) if sid != self.session_id => {
                    let hint = self.hint(Action::BoardOpen, &t!("board_state.hint_go"));
                    self.notify(t!("board_state.source_in_other_session", session = self.session_name(&sid), hint = hint));
                }
                Some((Some(seq), _)) => match self.transcript.item_at_seq(seq) {
                    Some(i) => {
                        self.reveal_block(i);
                        self.peek = Some(i);
                    }
                    None => self.notify(t!("board_state.source_not_found")),
                },
                Some((None, _)) => self.notify(t!("board_state.no_source")),
                None => self.warn(t!("board_state.preview_on_item")),
            },
            Action::BoardAdd => {
                let kind = pane.cursor_kind(&board);
                self.board_edit = Some(BoardEdit::add(kind, kinds(&board), "", None));
            }
            Action::BoardSectionAdd => self.board_edit = Some(BoardEdit::section_add()),
            Action::BoardEdit => match (pane.cursor_item(&board), pane.cursor_section(&board)) {
                (Some(i), _) => self.board_edit = Some(BoardEdit::edit(i, kinds(&board))),
                (None, Some(sec)) => match sec.source {
                    SectionSource::Builtin => self.warn(t!("board_state.builtin_no_rename")),
                    SectionSource::Config => self.warn(t!("board_state.config_section_edit", title = sec.title)),
                    _ => self.board_edit = Some(BoardEdit::section_edit(&sec)),
                },
                (None, None) => {}
            },
            Action::BoardDone => match pane.cursor_item(&board) {
                // 사용자 칸은 끝 표시를 늘 쓸 수 있다 (ADR-0021)
                Some(i) if i.kind.has_checkbox() || i.kind.is_custom() => {
                    return Some(Effect::BoardUpdate { id: i.id.clone(), kind: None, text: None, detail: None, done: Some(!i.done), cb: None });
                }
                Some(_) => self.warn(t!("board_state.done_not_here")),
                None => self.warn(t!("board_state.done_on_item")),
            },
            Action::BoardDelete => match (pane.cursor_item(&board).map(|i| i.id.clone()), pane.cursor_section(&board)) {
                (Some(id), _) => self.confirm_board_remove(&id),
                (None, Some(sec)) => self.confirm_section_remove(sec.kind.name()),
                (None, None) => {}
            },
            Action::BoardInfo => {
                let msg = match (pane.cursor_item(&board), pane.cursor_section(&board)) {
                    (Some(i), _) => {
                        let at = i.seq.map(|q| match &i.seq_session {
                            // 앞 세션에서 복사한 항목: 원래 메시지는 그 세션에 (ADR-0033)
                            Some(sid) if *sid != self.session_id => t!("board_state.info_source_session", seq = q, session = self.session_name(sid)),
                            _ => match self.transcript.item_at_seq(q).map(|b| self.transcript.turn_of(b)).filter(|n| *n > 0) {
                                Some(t) => t!("board_state.info_source_turn", seq = q, turn = t),
                                None => t!("board_state.info_source", seq = q),
                            },
                        });
                        format!("{} · {}{}", i.id, i.kind.title(porchr_client::lang::current()), at.map(|a| format!(" · {a}")).unwrap_or_else(|| t!("board_state.info_by_hand").into_owned()))
                    }
                    (None, Some(sec)) => {
                        let from = match sec.source {
                            SectionSource::Builtin => t!("board_state.from_builtin"),
                            SectionSource::Config => t!("board_state.from_config"),
                            _ => t!("board_state.from_session"),
                        };
                        match &sec.desc {
                            Some(d) => format!("{}: {from} · {d}", sec.title),
                            None => format!("{}: {from}", sec.title),
                        }
                    }
                    (None, None) => return None,
                };
                self.notify(msg);
            }
            _ => {}
        }
        None
    }

    /// 보드 항목 지우기 확인 창 (`board.delete`, 플러그인 `board.item.remove{id}`): 예면 코어 `board.remove`. 보드에 없으면 알리기만
    pub(crate) fn confirm_board_remove(&mut self, id: &str) {
        let Some(i) = self.board.as_ref().and_then(|b| b.get(id)).cloned() else {
            self.notify(t!("board_state.no_item"));
            return;
        };
        self.confirm = Some(Confirm {
            title: t!("board_state.delete_item_title").into_owned(),
            lines: vec![format!("· {}: {}", i.kind.title(porchr_client::lang::current()), i.text), String::new(), t!("board_state.delete_item_note").into_owned()],
            yes: vec![Effect::BoardRemove(i.id.clone())],
            alt: None,
            hint: None,
            alt_keys: None,
            cb: None,
        });
    }

    /// 이 세션의 칸 지우기 확인 창 (`board.delete`, 플러그인 `board.section.remove{name}`): 항목은 메모로. 기본 칸·설정 파일 칸은 알리기만
    pub(crate) fn confirm_section_remove(&mut self, name: &str) {
        let Some(board) = self.board.clone() else {
            self.notify(t!("board_state.not_loaded"));
            return;
        };
        let Some(sec) = crate::board::sections(&board).into_iter().find(|s| s.kind.name() == name) else {
            self.notify(t!("board_state.no_item"));
            return;
        };
        match sec.source {
            SectionSource::Builtin => self.warn(t!("board_state.builtin_no_delete")),
            SectionSource::Config => self.warn(t!("board_state.config_section_delete", title = sec.title)),
            _ => {
                let n = board.of_kind(&sec.kind).count();
                let what = if n > 0 { t!("board_state.delete_section_moves", n = n) } else { t!("board_state.delete_section_empty") };
                self.confirm = Some(Confirm {
                    title: t!("board_state.delete_section_title").into_owned(),
                    lines: vec![t!("board_state.delete_section_line", title = sec.title).into_owned(), String::new(), what.into_owned()],
                    yes: vec![Effect::BoardSectionRemove(sec.kind.name().to_string())],
                    alt: None,
                    hint: None,
                    alt_keys: None,
                    cb: None,
                });
            }
        }
    }

    /// 세션 이름 (목록에 있으면 제목, 없으면 id 앞 8글자)
    /// 흐름에서 이 세션 단계의 바로 앞 단계 세션 (로드맵 P4-3b)
    fn prev_step_session(&self) -> Option<String> {
        let flow = self.sessions.flow_of(&self.session_id)?;
        let me = crate::flow_state::step_of(flow, &self.session_id)?;
        flow.steps.iter().find(|s| s.index + 1 == me.index).map(|s| s.session_id.clone())
    }

    /// 가져오기 창 제목의 "어떤 앞 세션인가": `/clear` 앞, fork 앞, 앞 단계 1 "요청 파악"
    fn copy_source_why(&self, from: &str) -> String {
        let me = self.sessions.get(&self.session_id);
        if me.and_then(|i| i.cleared_from.as_deref()) != Some(from) && me.and_then(|i| i.forked_from.as_deref()) == Some(from) {
            return t!("board_state.why_fork").into_owned();
        }
        let step = self.sessions.flow_of(from).and_then(|f| crate::flow_state::step_of(f, from));
        match step {
            Some(s) if me.and_then(|i| i.cleared_from.as_deref()) != Some(from) => {
                t!("board_state.why_step", index = s.index, name = s.name).into_owned()
            }
            _ => t!("board_state.why_clear").into_owned(),
        }
    }

    pub(crate) fn session_name(&self, id: &str) -> String {
        self.sessions.get(id).map(crate::sessions::label).unwrap_or_else(|| crate::app::short_id(id))
    }

    /// 원래 메시지가 다른 세션에 있다 (앞 세션에서 복사한 항목, ADR-0033): 그 세션으로 바꾸고 그 메시지로 간다 (세션 찾기의 Enter와 같은 길)
    fn board_jump_other(&mut self, sid: &str, seq: u64) -> Option<Effect> {
        if self.sessions.get(sid).is_none() {
            self.notify(t!("board_state.source_session_gone", id = crate::app::short_id(sid)));
            return None;
        }
        self.search_all_go(crate::search_all::seq_hit(sid, seq)).into_iter().next()
    }

    /// 앞 세션 보드에서 가져오기 창 (`board.copy_prev`, ADR-0033): 그 보드의 항목을 칸 차례대로. Tab 고르기, Enter 가져오기
    pub fn open_board_copy(&mut self, from: &str, board: &Board) {
        let mut rows = vec![];
        for sec in crate::board::sections(board) {
            for it in board.of_kind(&sec.kind) {
                let text = if it.done { format!("{} ✓", it.text) } else { it.text.clone() };
                rows.push(crate::overlay::ListRow::keyed(it.id.clone(), [crate::overlay::MARK_OFF.to_string(), sec.title.clone(), text]));
            }
        }
        if rows.is_empty() {
            self.notify(t!("board_state.prev_board_empty", session = self.session_name(from), why = self.copy_source_why(from)));
            return;
        }
        let mut l = crate::overlay::ListView::new(t!("board_state.copy_title", session = self.session_name(from), why = self.copy_source_why(from)), rows, t!("board_state.copy_empty"));
        l.kind = crate::overlay::ListKind::BoardCopy { from: from.to_string() };
        l.hint = t!("board_state.copy_hint").into_owned();
        self.list = Some(l);
    }

    /// 원래 메시지로: 대화 창으로 가서 그 블록 처음에 커서를 둔다 (뛰기 전 자리는 마크 `'`에)
    fn board_jump(&mut self, seq: u64) {
        let Some(i) = self.transcript.item_at_seq(seq) else {
            self.notify(t!("board_state.source_not_found"));
            return;
        };
        // 전에 미리 보던 블록이 아니라 지금 커서 자리에서 뛴다 (뛰기 전 자리가 맞게)
        self.peek = None;
        self.set_focus(WinName::TRANSCRIPT);
        self.reveal_block(i);
        self.body_jump(|s| {
            s.selected = i;
            if s.body_cursor() {
                s.body.goto_item(i);
            }
        });
    }

    /// 대화 창의 지금 블록(visual이면 고른 글)을 보드에 더하는 창을 연다. 칸은 메모부터 (Tab으로 바꾼다).
    /// 원래 메시지는 그 블록의 첫 이벤트
    fn board_add_block(&mut self) {
        if self.focus != WinName::TRANSCRIPT || self.transcript.items.is_empty() {
            self.warn(t!("board_state.add_block_where"));
            return;
        }
        let Some((seq, text, _)) = self.current_block() else { return };
        let kinds = self.board.as_ref().map(kinds).unwrap_or_else(|| BoardKind::ALL.to_vec());
        self.board_edit = Some(BoardEdit::add(BoardKind::Note, kinds, &text, seq));
    }

    /// 지금 블록 (보드 더하기가 쓰는 것, 플러그인 `porchr.transcript.current_block()`): (seq, 한 줄 글, 블록 번호).
    /// 대화 창에서 고른 범위가 있으면 그 글, 아니면 고른 블록의 첫 줄. 블록이 없으면 None
    pub fn current_block(&self) -> Option<(Option<u64>, String, usize)> {
        if self.transcript.items.is_empty() {
            return None;
        }
        // 고른 범위는 [a, b) (줄 단위면 끝 줄의 줄 끝까지)
        let picked = self
            .body
            .visual_range()
            .filter(|_| self.focus == WinName::TRANSCRIPT && self.body_cursor())
            .and_then(|(a, _, _)| Some((one_line(&self.body.visual_text()?, SELECTION_TEXT_MAX), self.body.item_of(a))));
        let (text, item) = match picked {
            Some(p) => p,
            None => {
                let i = self.selected.min(self.transcript.items.len() - 1);
                // 숨긴 도구 블록의 자리 줄(porchr#9)이면 보인 글(자리 줄) 대신 그 블록의 원문
                let shown = self.body.item_range(i).map(|(s, e)| self.body.text()[s..e].to_string()).filter(|_| !self.is_hidden(i));
                let src = shown.or_else(|| crate::view::item_source(&self.transcript.items[i], &self.cwd)).unwrap_or_default();
                let first = src.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
                (one_line(first, BLOCK_TEXT_MAX), i)
            }
        };
        Some((self.transcript.seqs.get(item).copied(), text, item))
    }

    /// 플러그인 `porchr.transcript.jump(seq)`: 그 메시지 블록으로 (보드 창 Enter와 같다)
    pub fn transcript_goto(&mut self, seq: u64) {
        self.board_jump(seq);
    }

    /// 플러그인 `porchr.transcript.jump(seq, session)`: 다른 세션의 그 메시지로 (앞 세션에서 가져온 보드 항목, 세션 찾기의 Enter와 같은 길).
    /// 그 세션이 목록에 없으면(지웠다) 알리기만
    pub fn transcript_goto_other(&mut self, session: &str, seq: u64) -> Vec<Effect> {
        self.board_jump_other(session, seq).into_iter().collect()
    }

    /// 플러그인 `porchr.transcript.peek(seq)`: 그 블록을 보이고 미리 보기 (보드 창 `p`와 같다)
    pub fn transcript_peek(&mut self, seq: u64) {
        match self.transcript.item_at_seq(seq) {
            Some(i) => {
                self.reveal_block(i);
                self.peek = Some(i);
            }
            None => self.notify(t!("board_state.source_not_found")),
        }
    }

    /// 더하기·고치기 창이 열려 있으면 먼저 받는 키 (모든 키)
    pub fn board_edit_key(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        let e = self.board_edit.as_mut()?;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let input = &mut e.input;
        match key.code {
            KeyCode::Esc => self.board_edit = None,
            KeyCode::Char('c') if ctrl => self.board_edit = None,
            KeyCode::Enter if alt || shift => input.insert_char('\n'),
            KeyCode::Char('j') if ctrl => input.insert_char('\n'),
            KeyCode::Enter => {
                return Some(match e.submit() {
                    Ok(s) => {
                        self.board_edit = None;
                        match s {
                            EditSubmit::Add { kind, text, detail, seq } => vec![Effect::BoardAdd { kind, text, detail, seq, cb: None }],
                            EditSubmit::Update { id, kind, text, detail } => vec![Effect::BoardUpdate { id, kind, text, detail, done: None, cb: None }],
                            EditSubmit::SectionAdd { name, desc } => vec![Effect::BoardSectionAdd { name, desc, cb: None }],
                            EditSubmit::SectionUpdate { name, new_name, desc } => vec![Effect::BoardSectionUpdate { name, new_name, desc, cb: None }],
                            EditSubmit::Nothing => vec![],
                        }
                    }
                    Err(m) => {
                        self.warn(m);
                        vec![]
                    }
                });
            }
            KeyCode::Tab => e.cycle(true),
            KeyCode::BackTab => e.cycle(false),
            KeyCode::Backspace if alt => input.delete_word_back(),
            KeyCode::Char('w') if ctrl => input.delete_word_back(),
            KeyCode::Char('u') if ctrl => input.delete_to_start(),
            KeyCode::Backspace => input.backspace(),
            KeyCode::Char('h') if ctrl => input.backspace(),
            KeyCode::Delete => input.delete(),
            KeyCode::Left => input.left(),
            KeyCode::Right => input.right(),
            KeyCode::Up => {
                input.up();
            }
            KeyCode::Down => {
                input.down();
            }
            KeyCode::Home => input.home(),
            KeyCode::Char('a') if ctrl => input.home(),
            KeyCode::End => input.end(),
            KeyCode::Char('e') if ctrl => input.end(),
            KeyCode::Char(c) if !ctrl && !alt => input.insert_char(c),
            _ => {}
        }
        Some(vec![])
    }

    /// 더하기·고치기 창에 쓰는 중이면 붙여 넣는다
    pub fn board_edit_paste(&mut self, text: &str) -> bool {
        let Some(e) = self.board_edit.as_mut() else { return false };
        e.input.insert_str(text);
        true
    }
}

/// 가져오기 창: 커서 줄을 고르거나 풀고 다음 줄로 (Tab)
pub(crate) fn toggle_copy_mark(l: &mut crate::overlay::ListView) {
    use crate::overlay::{MARK_OFF, MARK_ON};
    let Some(key) = l.cursor_row().and_then(|r| r.key.clone()) else { return };
    if let Some(r) = l.rows.iter_mut().find(|r| r.key.as_deref() == Some(key.as_str())) {
        let on = r.cells.first().is_some_and(|c| c == MARK_ON);
        if let Some(c) = r.cells.first_mut() {
            *c = if on { MARK_OFF } else { MARK_ON }.to_string();
        }
    }
    let n = l.visible().len();
    if l.picker.cursor + 1 < n {
        l.picker.cursor += 1;
    }
}

/// 가져오기 창에서 가져올 항목 id: 고른 줄(보드 차례), 고른 것이 없으면 커서 줄
pub(crate) fn copy_picked(l: &crate::overlay::ListView) -> Vec<String> {
    let marked: Vec<String> = l.rows.iter().filter(|r| r.cells.first().is_some_and(|c| c == crate::overlay::MARK_ON)).filter_map(|r| r.key.clone()).collect();
    if !marked.is_empty() {
        return marked;
    }
    l.cursor_row().and_then(|r| r.key.clone()).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use crate::board::tests::item;
    use crate::keymap::{Action, WinName};
    use crate::model::tests::{fixture, raw};
    use crate::state::{Effect, UiState};
    use porchr_proto::{Board, BoardKind, ContentChunk, EventBody};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    fn state() -> UiState {
        let mut s = UiState::new("s".into(), "/w".into(), None);
        for ev in fixture("multiturn") {
            s.apply_event(&ev);
        }
        s
    }

    #[test]
    fn toggle_moves_focus_and_window_keys_go_around() {
        let mut s = state();
        s.wins.screen.width = 140;
        s.handle(Action::BoardToggle);
        assert!(s.board_pane.open && s.focus == WinName::BOARD, "열면 보드로");
        assert_eq!(s.handle(Action::WindowRight), Some(Effect::TmuxPane('R')), "보드 오른쪽은 tmux 패인");
        assert_eq!(s.handle(Action::WindowUp), Some(Effect::TmuxPane('U')));
        assert_eq!(s.handle(Action::WindowLeft), None);
        assert_eq!(s.focus, WinName::INPUT, "Ctrl+h는 보드에 오기 전 창으로");
        assert_eq!(s.handle(Action::WindowRight), None);
        assert_eq!(s.focus, WinName::BOARD, "Ctrl+l로 보드에");
        s.handle(Action::BoardToggle);
        assert!(!s.board_pane.open && s.focus == WinName::INPUT, "보드에서 닫으면 오기 전 창으로");
        // 좁으면 떠 있는 창: 나가면 닫힌다
        s.wins.screen.width = 90;
        s.handle(Action::BoardToggle);
        assert!(s.board_floating() && s.board_visible());
        s.handle(Action::WindowLeft);
        assert!(!s.board_pane.open && !s.board_visible(), "떠 있는 보드는 나가면 닫힌다");
        // 세션 트리(화면 플러그인의 Lua 창)가 마지막 그림에서 붙어 있었으면 그 폭 + 보드 + 60칸이 들어가야 붙는다
        let screen = ratatui::layout::Rect::new(0, 0, 120, 30);
        s.board_pane.open = true;
        s.wins.set_layout(screen, &[crate::layout::Placed { name: WinName::TREE, rect: ratatui::layout::Rect::new(0, 0, 32, 30), floating: false }]);
        assert!(s.board_floating(), "32 + 36 + 60 > 120");
        s.wins.set_layout(screen, &[crate::layout::Placed { name: WinName::TREE, rect: ratatui::layout::Rect::new(0, 0, 32, 30), floating: true }]);
        assert!(!s.board_floating(), "떠 있는 트리는 세지 않는다");
        s.wins.set_layout(screen, &[]);
        assert!(!s.board_floating(), "트리가 없으면 36 + 60 ≤ 120");
    }

    /// `/clear` (ADR-0033): 대화의 이어짐 줄은 Enter로 그 세션에. 앞 세션 끝(`clearedTo`)과 새 세션 맨 앞(`clearedFrom`)
    #[test]
    fn clear_link_line_goes_to_the_other_session() {
        use porchr_proto::SessionCleared;
        let mut s = state();
        let next = s.transcript.last_seq + 1;
        s.apply_event(&raw(next, EventBody::SessionCleared(SessionCleared { cleared_to: Some("new-0001".into()), trigger: Some("clear".into()), ..Default::default() })));
        let last = s.transcript.items.len() - 1;
        assert_eq!(s.transcript.items[last].cleared_target(), Some("new-0001"));
        s.set_focus(WinName::TRANSCRIPT);
        s.selected = last;
        assert_eq!(s.handle(Action::BlockToggle), None, "가리키는 세션이 목록에 없으면(지웠다) 알리기만 (로드맵 P4-3b 검토 R7)");
        s.sessions.set_all(vec![crate::sessions::tests::info("new-0001", porchr_proto::SessionState::Idle, 1, 1)]);
        assert_eq!(s.handle(Action::BlockToggle), Some(Effect::SwitchSession("new-0001".into())), "이어짐 줄의 Enter는 그 세션으로");
        assert_eq!(crate::view::item_source(&s.transcript.items[last], "/w").as_deref(), Some("new-0001"), "복사하면 세션 id");
        let mut t = crate::model::Transcript::default();
        t.apply(&raw(1, EventBody::SessionCleared(SessionCleared { cleared_from: Some("old-0001".into()), ..Default::default() })));
        assert_eq!(t.items[0].cleared_target(), Some("old-0001"), "새 세션 맨 앞 줄은 앞 세션으로");
        assert!(!t.items[0].foldable(), "접는 블록이 아니다");
    }

    /// fork (ADR-0038 결정 5, 로드맵 U-d2): 이어짐 줄은 `/clear` 줄처럼 Enter로 그 세션에, fork한 세션의 보드 P는 앞 세션에서 가져온다
    #[test]
    fn fork_link_line_and_board_copy_from_the_forked_session() {
        use porchr_proto::{SessionForked, SessionState::Idle};
        let mut s = state();
        s.wins.screen.width = 140;
        let mut t = crate::model::Transcript::default();
        t.apply(&raw(1, EventBody::SessionForked(SessionForked { forked_from: Some("aaaa0001".into()), ..Default::default() })));
        t.apply(&raw(2, EventBody::SessionForked(SessionForked { forked_to: Some("bbbb0002".into()), ..Default::default() })));
        assert_eq!((t.items[0].cleared_target(), t.items[1].cleared_target()), (Some("aaaa0001"), Some("bbbb0002")), "새 세션 맨 앞은 앞 세션, 앞 세션 끝은 새 세션");
        assert_eq!(crate::view::item_source(&t.items[0], "/w").as_deref(), Some("aaaa0001"), "복사하면 세션 id");
        assert!(!t.items[0].foldable());
        let mut me = crate::sessions::tests::info("s", Idle, 1, 1);
        me.forked_from = Some("aaaa0001".into());
        s.sessions.set_all(vec![me, crate::sessions::tests::info("aaaa0001", Idle, 1, 1)]);
        assert_eq!(s.handle(Action::BoardCopyPrev), Some(Effect::BoardCopyOpen("aaaa0001".into())), "fork한 앞 세션 보드");
        s.open_board_copy("aaaa0001", &Board { items: vec![item("b1", BoardKind::Decision, "정한 것", false, Some(3))], ..Default::default() });
        assert!(s.list.as_ref().is_some_and(|l| l.title.contains("(fork 앞)에서 가져오기")), "{:?}", s.list.as_ref().map(|l| &l.title));
    }

    /// 흐름의 다음 단계면 앞 단계 세션 보드에서 가져온다 (로드맵 P4-3b, ADR-0036 결정 7). `/clear`로 연 세션이면 그쪽이 먼저
    #[test]
    fn copying_from_the_previous_flow_step() {
        use porchr_proto::SessionState::Idle;
        let mut s = state();
        s.wins.screen.width = 140;
        let f = crate::flow_state::tests::flow(vec![("step-1", "요청 파악", Some(porchr_proto::HandoffState::Done)), ("s", "분석", None)]);
        s.sessions.set_all(vec![crate::sessions::tests::info("s", Idle, 2, 2), crate::sessions::tests::info("step-1", Idle, 1, 1)]);
        s.sessions.set_flows(vec![f]);
        assert_eq!(s.handle(Action::BoardCopyPrev), Some(Effect::BoardCopyOpen("step-1".into())), "앞 단계 세션 보드");
        s.open_board_copy("step-1", &Board { items: vec![item("b1", BoardKind::Decision, "정한 것", false, Some(3))], ..Default::default() });
        assert!(s.list.as_ref().is_some_and(|l| l.title.contains("(앞 단계 1 \"요청 파악\")에서 가져오기")), "{:?}", s.list.as_ref().map(|l| &l.title));
        s.list = None;
        let mut me = crate::sessions::tests::info("s", Idle, 2, 2);
        me.cleared_from = Some("old-0001".into());
        s.sessions.update(me);
        assert_eq!(s.handle(Action::BoardCopyPrev), Some(Effect::BoardCopyOpen("old-0001".into())), "/clear로 연 세션이면 /clear 앞 세션이 먼저");
    }

    /// `/clear` 앞 세션 보드에서 골라 가져오기, 다른 세션을 가리키는 항목 (ADR-0033)
    #[test]
    fn copying_from_the_session_before_clear() {
        use crate::overlay::{ListKind, MARK_ON};
        let mut s = state();
        s.wins.screen.width = 140;

        // 앞 세션이 없으면 알리기만
        assert_eq!(s.handle(Action::BoardCopyPrev), None);
        // `/clear`로 연 세션이면 앞 세션 보드를 읽으러 간다
        let mut me = crate::sessions::tests::info("s", porchr_proto::SessionState::Idle, 1, 1);
        me.cleared_from = Some("old-0001".into());
        s.sessions.set_all(vec![me, crate::sessions::tests::info("old-0001", porchr_proto::SessionState::Exited, 0, 0)]);
        assert_eq!(s.handle(Action::BoardCopyPrev), Some(Effect::BoardCopyOpen("old-0001".into())));
        let prev = Board {
            items: vec![item("b1", BoardKind::Decision, "trigram으로", false, Some(12)), item("b2", BoardKind::Todo, "시험", true, None), item("b3", BoardKind::Note, "메모", false, None)],
            ..Default::default()
        };
        s.open_board_copy("old-0001", &prev);
        let l = s.list.as_ref().expect("가져오기 창");
        assert!(matches!(&l.kind, ListKind::BoardCopy { from } if from == "old-0001"));
        assert_eq!(l.rows.iter().map(|r| r.key.clone().unwrap()).collect::<Vec<_>>(), ["b1", "b2", "b3"], "칸 차례");
        assert!(l.rows[1].cells[2].ends_with(" ✓"), "끝난 항목");
        let tab = key(KeyCode::Tab);
        s.overlay_key(&tab);
        s.overlay_key(&key(KeyCode::Down));
        s.overlay_key(&tab);
        assert_eq!(s.list.as_ref().unwrap().rows.iter().filter(|r| r.cells[0] == MARK_ON).count(), 2, "Tab은 고르고 다음 줄로");
        assert_eq!(s.overlay_key(&key(KeyCode::Enter)), Some(vec![Effect::BoardCopy { from: "old-0001".into(), ids: vec!["b1".into(), "b3".into()] }]));
        assert!(s.list.is_none(), "가져오면 닫는다");
        // 고른 것이 없으면 커서 줄 하나, Esc는 닫기만
        s.open_board_copy("old-0001", &prev);
        s.overlay_key(&key(KeyCode::Down));
        assert_eq!(s.overlay_key(&key(KeyCode::Enter)), Some(vec![Effect::BoardCopy { from: "old-0001".into(), ids: vec!["b2".into()] }]));
        s.open_board_copy("old-0001", &prev);
        assert_eq!(s.overlay_key(&key(KeyCode::Esc)), Some(vec![]));
        assert!(s.list.is_none());
        s.open_board_copy("old-0001", &Board::default());
        assert!(s.list.is_none(), "빈 보드면 창을 열지 않는다");

        // 앞 세션을 가리키는 항목: Enter는 그 세션의 그 메시지로 (세션 찾기의 Enter와 같은 길)
        let mut copied = item("b5", BoardKind::Decision, "trigram으로", false, Some(12));
        copied.seq_session = Some("old-0001".into());
        let mut gone = item("b6", BoardKind::Decision, "지운 세션", false, Some(3));
        gone.seq_session = Some("gone-0001".into());
        s.set_board(Board { items: vec![copied, gone], ..Default::default() });
        s.handle(Action::BoardToggle);
        assert_eq!(s.focus, WinName::BOARD);
        s.handle(Action::BoardFirst);
        s.handle(Action::BoardDown);
        assert_eq!(s.handle(Action::BoardPreview), None, "미리 보기는 알리기만 (다른 세션)");
        assert_eq!(s.handle(Action::BoardOpen), Some(Effect::SwitchSession("old-0001".into())));
        assert_eq!(s.pending_hit.as_ref().map(|h| (h.session_id.as_str(), h.seq)), Some(("old-0001", Some(12))), "가서 그 seq로");
        s.pending_hit = None;
        s.handle(Action::BoardDown);
        assert_eq!(s.handle(Action::BoardOpen), None, "지운 세션이면 알리기만");
    }

    #[test]
    fn enter_jumps_to_the_original_block_and_preview_stays() {
        let mut s = state();
        s.wins.screen.width = 140;
        // 둘째 사용자 질문 블록의 seq
        let users: Vec<usize> = s.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, crate::model::Item::User { .. })).map(|(i, _)| i).collect();
        let second = users[1];
        let seq = s.transcript.seqs[second];
        s.set_board(Board { items: vec![item("b1", BoardKind::Decision, "암호는 바나나", false, Some(seq)), item("b2", BoardKind::Todo, "손으로", false, None)], ..Default::default() });
        s.handle(Action::BoardToggle);
        s.handle(Action::BoardDown);
        s.handle(Action::BoardPreview);
        assert_eq!((s.peek, s.focus), (Some(second), WinName::BOARD), "p는 대화 창만 옮기고 보드에 남는다");
        s.handle(Action::BoardOpen);
        assert_eq!((s.focus, s.selected, s.peek), (WinName::TRANSCRIPT, second, None), "Enter는 대화 창의 그 블록으로");
        assert_eq!(s.transcript.turn_of(second), 2);
        // 붙어 있는 보드를 다른 창에서 토글하면 닫는다 (트리와 같다)
        s.handle(Action::BoardToggle);
        assert!(!s.board_pane.open && s.focus == WinName::TRANSCRIPT);
    }

    #[test]
    fn board_keys_make_effects_and_edit_box_takes_keys() {
        let mut s = state();
        s.wins.screen.width = 140;
        s.set_board(Board { items: vec![item("b1", BoardKind::Todo, "할 것", false, Some(3)), item("b2", BoardKind::Note, "메모", false, None)], ..Default::default() });
        s.handle(Action::BoardDown);
        assert_eq!(s.board_pane.cursor_index(&s.board_pane.rows(s.board.as_ref().unwrap())), 0, "보드 밖에서는 보드 동작을 먹지 않는다");
        s.handle(Action::BoardToggle);
        // 할 일 칸: 결정(0) 정할 것(1) 할 일(2) b1(3)
        s.handle_n(Action::BoardDown, Some(3));
        assert_eq!(s.handle(Action::BoardDone), Some(Effect::BoardUpdate { id: "b1".into(), kind: None, text: None, detail: None, done: Some(true), cb: None }));
        assert_eq!(s.handle(Action::BoardDelete), None);
        assert!(s.confirm.as_ref().is_some_and(|c| c.yes == vec![Effect::BoardRemove("b1".into())]), "지우기는 확인 창");
        s.confirm = None;
        s.handle(Action::BoardNextSection);
        s.handle(Action::BoardDown);
        assert_eq!(s.handle(Action::BoardDone), None, "메모는 끝 표시가 없다");
        // a: 커서 칸(메모)에 더하기 창. 글자·Tab(칸 바꾸기)·Alt+Enter(자세히)·Enter
        s.handle(Action::BoardAdd);
        for c in "새 일".chars() {
            assert_eq!(s.board_edit_key(&key(KeyCode::Char(c))), Some(vec![]));
        }
        s.board_edit_key(&key(KeyCode::Tab));
        s.board_edit_key(&KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT));
        s.board_edit_paste("자세히");
        assert_eq!(
            s.board_edit_key(&key(KeyCode::Enter)),
            Some(vec![Effect::BoardAdd { kind: BoardKind::Decision, text: "새 일".into(), detail: Some("자세히".into()), seq: None, cb: None }])
        );
        assert!(s.board_edit.is_none());
        // r: 고치기 창은 지금 글로 시작한다. Esc는 그만두기
        s.handle(Action::BoardEdit);
        assert_eq!(s.board_edit.as_ref().unwrap().input.text(), "메모");
        s.board_edit_key(&key(KeyCode::Esc));
        assert!(s.board_edit.is_none());
        assert!(s.board_edit_key(&key(KeyCode::Char('x'))).is_none(), "창이 닫혀 있으면 키를 먹지 않는다");
    }

    #[test]
    fn add_block_prefills_from_the_current_block_with_its_seq() {
        let mut s = state();
        let n = s.transcript.items.len();
        s.handle(Action::BoardAddBlock);
        assert!(s.board_edit.is_none(), "대화 창에서만");
        s.set_focus(WinName::TRANSCRIPT);
        // 그리지 않았으면 본문 버퍼가 없어서 블록 원문의 첫 줄
        let seq = s.transcript.last_seq + 1;
        s.apply_event(&raw(seq, EventBody::UserMessageChunk(ContentChunk::text("첫 줄 질문\n둘째 줄", None))));
        s.selected = n;
        s.handle(Action::BoardAddBlock);
        let e = s.board_edit.as_ref().expect("더하기 창");
        assert_eq!(e.input.text(), "첫 줄 질문");
        assert_eq!(e.kind, BoardKind::Note, "칸은 메모부터");
        assert_eq!(e.target, crate::board::EditTarget::Add { seq: Some(seq) }, "원래 메시지는 그 블록의 첫 이벤트");
    }

    #[test]
    fn user_section_keys() {
        use porchr_proto::{BoardSection, SectionSource};
        let mut s = state();
        s.wins.screen.width = 140;
        let req = BoardKind::Custom("요구사항".into());
        let risk = BoardKind::Custom("위험".into());
        let mut sections: Vec<BoardSection> = BoardKind::ALL.into_iter().map(|k| BoardSection::builtin(k, porchr_proto::Lang::Ko)).collect();
        sections.push(BoardSection { kind: req.clone(), title: "요구사항".into(), desc: Some("요구한 것".into()), source: SectionSource::Config });
        sections.push(BoardSection { kind: risk.clone(), title: "위험".into(), desc: None, source: SectionSource::Session });
        s.set_board(Board { items: vec![item("b1", risk.clone(), "소켓 길이", false, None)], sections });
        s.handle(Action::BoardToggle);
        // A: 칸 더하기 창
        s.handle(Action::BoardSectionAdd);
        assert!(s.board_edit.as_ref().is_some_and(|e| e.target == crate::board::EditTarget::SectionAdd));
        for c in "일정".chars() {
            s.board_edit_key(&key(KeyCode::Char(c)));
        }
        assert_eq!(s.board_edit_key(&key(KeyCode::Enter)), Some(vec![Effect::BoardSectionAdd { name: "일정".into(), desc: None, cb: None }]));
        // 기본 칸 제목: r·d는 알리기만
        s.handle(Action::BoardFirst);
        assert_eq!((s.handle(Action::BoardEdit), s.board_edit.is_none()), (None, true));
        s.handle(Action::BoardDelete);
        assert!(s.confirm.is_none() && s.notice.as_ref().is_some_and(|(n, _)| n.contains("기본 칸")));
        // 설정 칸 제목: 설정 파일에서 고친다. K는 출처와 설명
        s.handle_n(Action::BoardDown, Some(4));
        s.handle(Action::BoardEdit);
        assert!(s.board_edit.is_none() && s.notice.as_ref().is_some_and(|(n, _)| n.contains("설정 파일")));
        s.handle(Action::BoardInfo);
        assert!(s.notice.as_ref().is_some_and(|(n, _)| n == "요구사항: 설정 파일의 칸 (모든 세션) · 요구한 것"), "{:?}", s.notice);
        // 세션 칸 제목: r 고치기 창, d 확인 창(항목은 메모로)
        s.handle(Action::BoardNextSection);
        s.handle(Action::BoardEdit);
        assert!(s.board_edit.as_ref().is_some_and(|e| matches!(&e.target, crate::board::EditTarget::SectionEdit { name, .. } if name == "위험")));
        s.board_edit = None;
        s.handle(Action::BoardDelete);
        let c = s.confirm.take().expect("칸 지우기 확인 창");
        assert!(c.lines.iter().any(|l| l == "항목 1개는 메모로 옮긴다"), "{:?}", c.lines);
        assert_eq!(c.yes, vec![Effect::BoardSectionRemove("위험".into())]);
        // 사용자 칸의 항목은 끝 표시를 쓸 수 있다
        s.handle(Action::BoardDown);
        assert_eq!(s.handle(Action::BoardDone), Some(Effect::BoardUpdate { id: "b1".into(), kind: None, text: None, detail: None, done: Some(true), cb: None }));
    }
}
