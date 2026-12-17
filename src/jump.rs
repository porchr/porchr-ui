//! 찾기·턴 점프·마크. 찾기는 지금 창(대화 창·입력창)의 글에서,
//! 턴 점프와 마크는 대화 창(본문 버퍼, body.rs)에서만 한다.
//!
//! - 대화 창에서는 **접힌 블록(생각·도구)도 편 모양으로 찾는다.** 찾은 곳이 접힌 블록이면 편다 (vim `foldopen`의 search).
//!   펼친 도구 결과의 `… (N줄 더)` 뒤는 화면에 없어서 못 찾는다
//! - 치는 동안(incsearch) 커서가 찾은 곳으로 따라가고, 그 때문에 편 블록은 다른 곳으로 가거나 그만두면 다시 접는다
//! - 뛰기(vim jump): `/ ? n N * #`, `gg` `G`, `{ } ( ) %`, 블록·턴 점프(`block.next` `block.prev` `turn.next` `turn.prev`), 마크로 가기. 뛰기 전 자리는 마크 `'`(`''`로 돌아간다)
//! - 마크는 (블록, 블록 안 위치)로 기억해서 글이 흘러 들어오거나 접고 펴도 같은 글자에 있다. 세션마다 따로,
//!   porchr-ui를 끄면 사라진다

use crate::edit::{self, Motion};
use crate::keymap::{Action, WinName};
use crate::model::Item;
use crate::overlay::{WhichEntry, WhichKey};
use crate::search::{self, Cmdline, Found, LastSearch, Origin, Pattern};
use crate::state::{Effect, UiState};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::BTreeMap;

/// 대화 창의 마크 하나
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyMark {
    pub item: usize,
    pub off: usize,
    /// 둘 때 그 블록이 펴져 있었다 (접힌 뒤에 가면 다시 편다)
    pub open: bool,
}

/// 한 세션의 마크: a~z와 뛰기 전 자리(`'`)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Marks {
    pub letters: BTreeMap<char, BodyMark>,
    pub context: Option<BodyMark>,
    /// 뛰기 목록 (`Ctrl+o` `Ctrl+i`)
    pub jumps: crate::inmarks::JumpList<BodyMark>,
}

/// 세션 찾기 결과로 가기
#[derive(Debug, PartialEq)]
pub enum HitOutcome {
    /// 그 블록으로 갔다
    Done,
    /// 그 seq의 이벤트가 아직 오지 않았다
    NotYet,
    /// 갈 곳을 찾지 못했다 (알릴 말)
    Missing(String),
}

/// 찾지 못한 까닭
enum Miss {
    /// 찾은 곳이 하나도 없다
    None,
    /// `wrapscan`이 꺼져 있어 끝(처음)에서 멈췄다
    Edge,
}

impl UiState {
    /// 세션 찾기 결과로 간다 (이 세션 안에서). 그 메시지 블록에서 찾은 말이 처음 나오는 곳에 커서를 두고
    /// (펴야 보이면 펴서 둔다, 서브에이전트 안쪽이면 부모 블록), 찾은 말을 `/` 찾는 글로 둔다. 뛰기 전 자리는 마크 `'`
    pub(crate) fn goto_hit(&mut self, hit: &porchr_proto::rpc::SearchHit) -> HitOutcome {
        let Some(seq) = hit.seq else {
            return HitOutcome::Missing(t!("jump.no_message").into());
        };
        if seq > self.transcript.last_seq {
            return HitOutcome::NotYet;
        }
        // 서브에이전트 안쪽 이벤트는 블록을 만들지 않고 부모 도구 블록 안에 든다 (부모를 못 찾았으면 제자리에 있다)
        let item = hit.parent_tool_call_id.as_deref().and_then(|id| self.transcript.item_of_tool(id)).or_else(|| self.transcript.item_at_seq(seq));
        let Some(item) = item else {
            return HitOutcome::Missing(t!("jump.message_not_found").into());
        };
        // 대소문자는 가리지 않는다 (코어 검색과 같게)
        let pattern = crate::search_all::hit_word(hit).map(|w| Pattern::word(&w, false, search::Opts { ignorecase: true, ..self.search_opts }));
        self.peek = None;
        self.show_conversation();
        self.set_focus(WinName::TRANSCRIPT);
        self.reveal_block(item);
        crate::view::rebuild_body(self);
        self.found = None;
        // 그 블록을 "전부" 편 글에서 (`/`와 같은 글) 그 말이 나오는 곳. 여럿이면 결과의 앞뒤 글이 가장 잘 맞는 곳
        // (같으면 앞의 것). 블록 안에 없으면 블록 처음
        let at = pattern.as_ref().and_then(|p| {
            let text = self.item_find_text(item);
            let occ = search::find_all(&text, p);
            crate::search_all::best_occurrence(&text, &occ, hit).map(|k| (item, occ[k].0, occ[k].1))
        });
        if self.body_cursor() && !self.body.is_empty() {
            self.body_jump(|s| match at {
                Some((i, off, _)) => {
                    s.goto_in_item(i, off, true);
                }
                None => {
                    s.selected = item;
                    s.body.goto_item(item);
                    s.sync_selected();
                }
            });
            if let (Some(p), Some((i, off, _))) = (&pattern, at) {
                let ms = self.transcript_matches(p);
                if let Some(k) = ms.iter().position(|m| (m.0, m.1) == (i, off)) {
                    self.found = Some(Found { index: k + 1, total: ms.len(), wrapped: false });
                }
            }
        } else {
            // 내장 키맵(블록 단위)
            self.selected = item;
        }
        match (pattern, at) {
            (Some(p), Some(_)) => {
                search::remember(&mut self.search_history, &p.text);
                self.last_search = Some(LastSearch { pattern: p, backward: false });
                self.hl_on = self.search_opts.hlsearch;
            }
            // 화면 글에 없는 말 (줄여 그린 경로, 줄을 넘은 묶은 말 등): `/` 찾는 글로 두면 n이 엉뚱한 곳으로 간다
            (Some(p), None) => self.notify(t!("jump.word_not_shown", word = p.text)),
            (None, _) => {}
        }
        HitOutcome::Done
    }

    /// 도는 백그라운드 작업을 띄운 도구 블록으로 (`tasks.jump`). 누를 때마다 목록의 다음 작업으로 돌고,
    /// 블록을 찾지 못한 작업(아직 오지 않았거나 띄운 도구 호출을 모른다)은 건너뛴다. 서브에이전트 안쪽이면 부모 블록. 뛰기 전 자리는 마크 `'`
    pub(crate) fn tasks_jump(&mut self) {
        let tasks = &self.transcript.status.background_tasks;
        if tasks.is_empty() {
            self.notify(t!("jump.no_background_task"));
            return;
        }
        let n = tasks.len();
        let found = (0..n).map(|k| (self.tasks_jump + k) % n).find_map(|k| {
            let id = tasks[k].tool_call_id.as_deref()?;
            self.transcript.item_of_tool(id).map(|i| (k, i))
        });
        let Some((k, item)) = found else {
            self.notify(t!("jump.background_block_not_found"));
            return;
        };
        self.tasks_jump = k + 1;
        self.peek = None;
        self.show_conversation();
        self.set_focus(WinName::TRANSCRIPT);
        self.reveal_block(item);
        self.body_jump(|s| {
            s.selected = item;
            if s.body_cursor() {
                s.body.goto_item(item);
            }
        });
    }

    /// 찾기를 할 수 있는 창이면 지금 자리 (대화 창은 글자 커서 모드일 때만)
    fn search_origin(&self) -> Option<Origin> {
        match self.focus {
            // 대화 창과 canvas window (본문 버퍼, porchr#46)
            f if f == self.body_win && self.body_cursor() && !self.body.is_empty() => {
                Some(Origin::Transcript { anchor: self.body.anchor_of(self.body.cursor()), scroll: self.body_view().top })
            }
            WinName::INPUT => Some(Origin::Input { cursor: self.input.cursor(), top: self.input_view().top }),
            _ => None,
        }
    }

    fn restore_origin(&mut self, o: Origin) {
        match o {
            Origin::Transcript { anchor, scroll } => {
                let p = self.body.pos_of(anchor);
                self.body.jump_to(p);
                self.wins.view_mut(self.body_win).top = scroll;
                self.sync_selected();
            }
            Origin::Input { cursor, top } => {
                self.input.set_cursor(cursor);
                self.wins.view_mut(WinName::INPUT).top = top;
            }
        }
    }

    /// 찾기가 보는 블록 i의 글: 다 펴진 블록은 본문 그대로, 아니면 "전부" 편 모양
    fn item_find_text(&self, i: usize) -> std::borrow::Cow<'_, str> {
        let item = &self.transcript.items[i];
        // 접힌·숨긴 작업 과정(porchr#62)의 블록은 본문에 그대로 없다: 그 블록 글로 찾는다
        let hidden = self.is_hidden(i);
        match (!item.fully_open() || hidden, self.body.item_range(i)) {
            (false, Some((s, e))) => std::borrow::Cow::Borrowed(&self.body.text()[s..e]),
            _ => std::borrow::Cow::Owned(crate::view::full_text(item, self.body_view().width.max(4), &crate::view::Cx::of(self))),
        }
    }

    /// 대화 창에서 찾은 곳들: (블록, 블록 안 처음, 끝), 앞에서부터. 다 펴지지 않은 블록은 "전부" 편 모양으로 찾는다
    fn transcript_matches(&self, p: &Pattern) -> Vec<(usize, usize, usize)> {
        // canvas window: 본문 글 그대로 (블록 0)
        if self.body_win != WinName::TRANSCRIPT {
            return search::find_all(self.body.text(), p).into_iter().map(|(s, e)| (0, s, e)).collect();
        }
        let mut out = vec![];
        for i in 0..self.transcript.items.len() {
            let text = self.item_find_text(i);
            out.extend(search::find_all(&text, p).into_iter().map(|(s, e)| (i, s, e)));
        }
        out
    }

    /// 블록 안 위치로 커서를 옮긴다. 다 펴지지 않은 블록이면(`open`) 전부 펴고, 접힌·숨긴 작업 과정 안이면 그 Work를 보이게 하고 본문을 다시
    /// 만든다. 편 블록과 펴기 전 모양을 돌려준다
    pub(crate) fn goto_in_item(&mut self, item: usize, off: usize, open: bool) -> Option<crate::model::Opened> {
        // canvas window: 블록이 하나(0)뿐이고 접기가 없다
        if self.body_win != WinName::TRANSCRIPT {
            let p = self.body.pos_of((item, off));
            self.body.jump_to(p);
            return None;
        }
        let mut opened = None;
        let hidden = self.is_hidden(item);
        let unfold = open && self.transcript.items.get(item).is_some_and(|i| !i.fully_open());
        // 접힌·숨긴 Work 안이면 펴지 않아도(접힌 채 찍은 마크) 그 Work는 보이게 한다
        if hidden || unfold {
            let fold = self.transcript.items[item].fold();
            let work = self.work_of(item).map(|r| self.transcript.work.mark(self.transcript.block_key(r.start)));
            if unfold {
                self.transcript.items[item].open_full();
            }
            self.show_work_at(item);
            crate::view::rebuild_body(self);
            opened = Some(crate::model::Opened { item, fold, work });
        }
        let p = self.body.pos_of((item, off));
        self.body.jump_to(p);
        self.sync_selected();
        opened
    }

    /// 펴 두었던 블록과 Work를 펴기 전 모양으로 되돌린다
    fn refold(&mut self, o: crate::model::Opened) {
        let mut changed = false;
        if self.transcript.items.get(o.item).is_some_and(|it| it.fold() != o.fold) {
            self.transcript.items[o.item].set_fold(o.fold);
            changed = true;
        }
        if let Some(m) = o.work.filter(|m| self.transcript.work.mark(m.key) != *m) {
            self.transcript.work.set_mark(m);
            changed = true;
        }
        if changed {
            crate::view::rebuild_body(self);
        }
    }

    /// count번째 찾은 곳으로 (`from`이 없으면 지금 커서에서). (결과, 편 블록)
    fn search_go(&mut self, p: &Pattern, forward: bool, count: usize, from: Option<Origin>) -> Result<(Found, Option<crate::model::Opened>), Miss> {
        let wrap = self.search_opts.wrapscan;
        let from = from.or_else(|| self.search_origin()).ok_or(Miss::None)?;
        match from {
            Origin::Transcript { anchor, .. } => {
                let ms = self.transcript_matches(p);
                let keys: Vec<(usize, usize)> = ms.iter().map(|m| (m.0, m.1)).collect();
                let (i, wrapped) = step(&keys, anchor, forward, wrap, count)?;
                let opened = self.goto_in_item(ms[i].0, ms[i].1, true);
                Ok((Found { index: i + 1, total: keys.len(), wrapped }, opened))
            }
            Origin::Input { cursor, .. } => {
                let keys: Vec<usize> = search::find_all(self.input.text(), p).into_iter().map(|(s, _)| s).collect();
                let (i, wrapped) = step(&keys, cursor, forward, wrap, count)?;
                self.input.set_cursor(keys[i]);
                if self.vi_normal {
                    self.input.clamp_normal();
                }
                Ok((Found { index: i + 1, total: keys.len(), wrapped }, None))
            }
        }
    }

    /// 찾은 곳으로 뛴다: 뛰기 전 자리를 기억하고(대화 창), 못 찾으면 알린다
    fn search_jump(&mut self, p: &Pattern, forward: bool, count: Option<usize>, from: Option<Origin>) {
        let here = (self.focus == WinName::TRANSCRIPT && self.transcript_cursor() && !self.body.is_empty()).then(|| self.mark_here());
        let input_here = (self.focus == WinName::INPUT).then(|| self.input.cursor());
        match self.search_go(p, forward, count.unwrap_or(1).max(1), from) {
            Ok((f, _)) => {
                self.found = Some(f);
                if let Some(m) = here {
                    self.body_jumped(m);
                }
                if let Some(p) = input_here {
                    self.input_jumped(p);
                }
            }
            Err(miss) => {
                self.found = None;
                let msg = match (miss, forward) {
                    (Miss::None, _) => t!("jump.not_found", pattern = p.display()),
                    (Miss::Edge, true) => t!("jump.hit_bottom", pattern = p.display()),
                    (Miss::Edge, false) => t!("jump.hit_top", pattern = p.display()),
                };
                self.notify(msg);
            }
        }
    }

    /// `/` `?`: 찾기 줄(머리줄 자리)을 연다
    pub(crate) fn search_open(&mut self, backward: bool, count: Option<usize>) {
        if let Some(o) = self.search_origin() {
            self.cmdline = Some(Cmdline::new(backward, o, count));
            self.which_key = None;
        }
    }

    /// `n` `N`: 마지막으로 찾은 것을 같은 쪽(`n`)·반대쪽(`N`)으로
    pub(crate) fn search_repeat(&mut self, same: bool, count: Option<usize>) {
        if self.search_origin().is_none() {
            return;
        }
        let Some(l) = self.last_search.clone() else {
            self.notify(t!("jump.no_previous_search"));
            return;
        };
        self.hl_on = self.search_opts.hlsearch;
        self.search_jump(&l.pattern, same != l.backward, count, None);
    }

    /// `*` `#`: 커서 낱말을 낱말 통째로 찾는다 (낱말 처음에서 앞·뒤로)
    pub(crate) fn search_word(&mut self, backward: bool, count: Option<usize>, whole: bool) {
        let Some(origin) = self.search_origin() else { return };
        let (text, cursor) = match origin {
            Origin::Transcript { .. } => (self.body.text(), self.body.cursor()),
            Origin::Input { .. } => (self.input.text(), self.input.cursor()),
        };
        let Some((s, e, keyword)) = search::word_under(text, cursor) else {
            self.notify(t!("jump.no_word_under_cursor"));
            return;
        };
        let word = text[s..e].to_string();
        let from = match origin {
            Origin::Transcript { scroll, .. } => Origin::Transcript { anchor: self.body.anchor_of(s), scroll },
            Origin::Input { top, .. } => Origin::Input { cursor: s, top },
        };
        let p = Pattern::word(&word, keyword && whole, self.search_opts);
        search::remember(&mut self.search_history, &word);
        self.last_search = Some(LastSearch { pattern: p.clone(), backward });
        self.hl_on = self.search_opts.hlsearch;
        // 낱말 처음에서 찾는다 (#이 지금 낱말이 아니라 앞의 것으로 가게). 뛰기 전 자리는 커서 자리 그대로
        self.search_jump(&p, !backward, count, Some(from));
    }

    /// `search.clear` (LazyVim의 Esc = `:noh`): 찾은 곳 칠하기를 끈다. 다음 찾기나 `n`에서 다시 켜진다
    pub(crate) fn search_clear(&mut self) {
        self.hl_on = false;
        self.found = None;
    }

    /// 지금 칠할 찾는 글: 찾기 줄에 치는 중이면 그 글(incsearch), 아니면 마지막으로 찾은 것 (hlsearch)
    pub fn hl_pattern(&self) -> Option<Pattern> {
        if let Some(cl) = &self.cmdline {
            if self.search_opts.incsearch && !cl.input.is_empty() {
                return Some(Pattern::typed(cl.input.text(), self.search_opts));
            }
        }
        if self.hl_on && self.search_opts.hlsearch {
            return self.last_search.as_ref().map(|l| l.pattern.clone());
        }
        None
    }

    // ---- 찾기 줄 ----

    /// 찾기 줄이 열려 있으면 먼저 받는 키 (모든 키). 글자는 그대로 받는다 (한글 자모를 영문 자리로 바꾸지 않는다)
    pub fn cmdline_key(&mut self, key: &KeyEvent) -> Option<Vec<Effect>> {
        let cl = self.cmdline.as_mut()?;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let before = cl.input.text().to_string();
        match key.code {
            KeyCode::Esc => {
                self.cmdline_cancel();
                return Some(vec![]);
            }
            KeyCode::Char('c') if ctrl => {
                self.cmdline_cancel();
                return Some(vec![]);
            }
            KeyCode::Enter => {
                return Some(self.cmdline_confirm().into_iter().collect());
            }
            // 빈 찾기 줄에서 BS는 그만두기 (vim과 같다)
            KeyCode::Backspace | KeyCode::Char('h') if (key.code == KeyCode::Backspace || ctrl) && cl.input.is_empty() => {
                self.cmdline_cancel();
                return Some(vec![]);
            }
            KeyCode::Backspace if alt => cl.input.delete_word_back(),
            KeyCode::Char('w') if ctrl => cl.input.delete_word_back(),
            KeyCode::Backspace => cl.input.backspace(),
            KeyCode::Char('h') if ctrl => cl.input.backspace(),
            KeyCode::Char('u') if ctrl => cl.input.delete_to_start(),
            KeyCode::Delete => cl.input.delete(),
            KeyCode::Left => cl.input.left(),
            KeyCode::Right => cl.input.right(),
            KeyCode::Home => cl.input.home(),
            KeyCode::Char('b') if ctrl => cl.input.home(),
            KeyCode::End => cl.input.end(),
            KeyCode::Char('e') if ctrl => cl.input.end(),
            KeyCode::Up => self.cmdline_history(true),
            KeyCode::Char('p') if ctrl => self.cmdline_history(true),
            KeyCode::Down => self.cmdline_history(false),
            KeyCode::Char('n') if ctrl => self.cmdline_history(false),
            KeyCode::Char(c) if !ctrl && !alt => cl.input.insert_char(c),
            _ => {}
        }
        if self.cmdline.as_ref().is_some_and(|cl| cl.input.text() != before) {
            self.incsearch();
        }
        Some(vec![])
    }

    /// 찾기 줄에 붙여넣기 (줄바꿈은 빈칸으로)
    pub fn cmdline_paste(&mut self, text: &str) -> bool {
        let Some(cl) = self.cmdline.as_mut() else { return false };
        cl.input.insert_str(&text.replace(['\r', '\n'], " "));
        self.incsearch();
        true
    }

    /// ↑↓: 지난 찾기 (최근 것부터). 맨 아래로 내려오면 치던 글
    fn cmdline_history(&mut self, older: bool) {
        let Some(cl) = self.cmdline.as_mut() else { return };
        let n = self.search_history.len();
        if n == 0 {
            return;
        }
        let next = match (cl.hist.as_ref().map(|(i, _)| *i), older) {
            (None, true) => Some(n - 1),
            (None, false) => return,
            (Some(i), true) => Some(i.saturating_sub(1)),
            (Some(i), false) if i + 1 < n => Some(i + 1),
            (Some(_), false) => None,
        };
        match next {
            Some(i) => {
                let typed = cl.hist.take().map(|(_, t)| t).unwrap_or_else(|| cl.input.text().to_string());
                cl.input.set_text(&self.search_history[i]);
                cl.hist = Some((i, typed));
            }
            None => {
                if let Some((_, typed)) = cl.hist.take() {
                    cl.input.set_text(&typed);
                }
            }
        }
    }

    /// 치는 동안: 원래 자리에서 다시 찾아 커서를 옮긴다 (incsearch)
    fn incsearch(&mut self) {
        let Some(cl) = self.cmdline.as_ref() else { return };
        let (origin, text, backward, count, opened) = (cl.origin, cl.input.text().to_string(), cl.backward, cl.count, cl.opened);
        if !self.search_opts.incsearch {
            return;
        }
        if let Some(i) = opened {
            self.refold(i);
        }
        self.restore_origin(origin);
        let mut found = None;
        let mut new_opened = None;
        if !text.is_empty() {
            let p = Pattern::typed(&text, self.search_opts);
            if let Ok((f, o)) = self.search_go(&p, !backward, count.unwrap_or(1).max(1), Some(origin)) {
                found = Some(f);
                new_opened = o;
            }
        }
        if let Some(cl) = self.cmdline.as_mut() {
            cl.found = found;
            cl.opened = new_opened;
        }
    }

    /// Esc: 원래 자리로 (치는 동안 편 블록은 다시 접는다)
    fn cmdline_cancel(&mut self) {
        let Some(cl) = self.cmdline.take() else { return };
        if let Some(i) = cl.opened {
            self.refold(i);
        }
        self.restore_origin(cl.origin);
    }

    /// Enter: 찾는다. 빈 글이면 마지막으로 찾은 것을 이 쪽으로 (vim `/<CR>`)
    fn cmdline_confirm(&mut self) -> Option<Effect> {
        let cl = self.cmdline.take()?;
        if let Some(i) = cl.opened {
            self.refold(i);
        }
        self.restore_origin(cl.origin);
        let text = cl.input.text();
        let pattern = if text.is_empty() {
            match &self.last_search {
                Some(l) => l.pattern.clone(),
                None => {
                    self.notify(t!("jump.nothing_to_search"));
                    return None;
                }
            }
        } else {
            search::remember(&mut self.search_history, text);
            Pattern::typed(text, self.search_opts)
        };
        self.last_search = Some(LastSearch { pattern: pattern.clone(), backward: cl.backward });
        self.hl_on = self.search_opts.hlsearch;
        // 연산자 뒤 (`d/글<CR>`): 찾은 곳 바로 앞까지 그 연산자 (`.`는 마지막으로 찾은 것으로 되풀이한다)
        if let Some((op, count)) = cl.op {
            return self.operate(op, crate::state::OpTarget::Motion(Motion::SearchNext), count);
        }
        self.search_jump(&pattern, !cl.backward, cl.count, Some(cl.origin));
        None
    }

    /// 연산자 뒤 `/` `?` (`d/글<CR>`): 찾기 줄을 열고 Enter에 그 연산자를 한다 (입력창만)
    pub(crate) fn search_open_op(&mut self, backward: bool, op: crate::edit::Operator, count: Option<usize>) {
        if self.focus != WinName::INPUT && !(self.focus == self.body_win && op == crate::edit::Operator::Yank) {
            return;
        }
        if let Some(o) = self.search_origin() {
            let mut cl = Cmdline::new(backward, o, None);
            cl.op = Some((op, count));
            self.cmdline = Some(cl);
            self.which_key = None;
        }
    }

    /// 지금 창의 글에서 마지막으로 찾은 것이 다 있는 곳 `[s, e)`들, 커서
    fn matches_here(&self) -> Option<(Vec<(usize, usize)>, usize)> {
        let p = &self.last_search.as_ref()?.pattern;
        match self.focus {
            WinName::INPUT => Some((search::find_all(self.input.text(), p), self.input.cursor())),
            f if f == self.body_win && self.body_cursor() => Some((search::find_all(self.body.text(), p), self.body.cursor())),
            _ => None,
        }
    }

    /// `d/글` `dn` `dN`: 마지막으로 찾은 것을 같은(`SearchNext`)·반대(`SearchPrev`) 쪽으로 count번 간 자리 (`Pos`). 다른 이동은 그대로.
    /// 못 찾으면 그대로 둔다 (edit.rs가 움직이지 않는다)
    pub(crate) fn resolve_search(&self, m: Motion, count: Option<usize>) -> Motion {
        if !matches!(m, Motion::SearchNext | Motion::SearchPrev) {
            return m;
        }
        let Some(l) = &self.last_search else { return m };
        let Some((ms, cur)) = self.matches_here() else { return m };
        let forward = (m == Motion::SearchNext) != l.backward;
        let keys: Vec<usize> = ms.iter().map(|x| x.0).collect();
        match step(&keys, cur, forward, self.search_opts.wrapscan, count.unwrap_or(1).max(1)) {
            Ok((i, _)) => Motion::Pos(keys[i]),
            Err(_) => m,
        }
    }

    /// `gn` `gN`: 커서가 있는(없으면 다음·앞) 찾은 곳 `[s, e)` (wrapscan이면 돈다). `beyond`면 커서가 있는 곳은 건너뛴다
    /// (visual에서 `gn`을 또 누르면 다음 찾은 곳 끝까지 늘린다)
    pub(crate) fn match_range(&self, forward: bool, beyond: bool) -> Option<(usize, usize)> {
        let (ms, cur) = self.matches_here()?;
        // visual이면 커서 다음 칸부터 (nvim `current_search`: 고른 곳을 늘린다. 한 글자만 골랐고 커서가 찾은 곳 처음이면 그 곳)
        let t = if self.focus == WinName::INPUT { self.input.text() } else { self.body.text() };
        let hit = match (forward, beyond) {
            (true, false) => ms.iter().find(|(_, e)| *e > cur),
            (true, true) => ms.iter().find(|(_, e)| *e > edit::next(t, cur)),
            (false, false) => ms.iter().rev().find(|(s, _)| *s <= cur),
            (false, true) => ms.iter().rev().find(|(s, _)| *s < cur),
        };
        let hit = hit.or_else(|| if !self.search_opts.wrapscan { None } else if forward { ms.first() } else { ms.last() });
        hit.copied().filter(|(s, e)| e > s)
    }

    /// `gd` `gD`: 커서 낱말이 글에서 처음 나오는 곳으로 (낱말 통째로, 찾는 글이 된다. 뛰기).
    /// nvim의 gd는 지금 함수 처음부터 찾지만 글에는 함수가 없어 gD와 같다. 커서 줄과 그 뒤는 보지 않는다 (nvim과 같다)
    pub(crate) fn search_declaration(&mut self) {
        let Some(origin) = self.search_origin() else { return };
        let (text, cursor) = match origin {
            Origin::Transcript { .. } => (self.body.text(), self.body.cursor()),
            Origin::Input { .. } => (self.input.text(), self.input.cursor()),
        };
        let Some((s, e, keyword)) = search::word_under(text, cursor) else {
            self.notify(t!("jump.no_word_under_cursor"));
            return;
        };
        let word = text[s..e].to_string();
        let p = Pattern::word(&word, keyword, self.search_opts);
        // nvim find_decl: 커서 줄보다 앞 줄에서 처음 나오는 곳 (주석 줄은 건너뛴다. 같은 줄이나 뒤면 못 찾은 것)
        let line = edit::line_of(text, cursor);
        let first = search::find_all(text, &p).into_iter().map(|m| m.0).find(|q| {
            let ls = edit::line_start(text, *q);
            edit::line_of(text, *q) < line && edit::comment_leader(&text[ls..edit::line_end(text, ls)]).is_none()
        });
        search::remember(&mut self.search_history, &word);
        self.last_search = Some(LastSearch { pattern: p, backward: false });
        self.hl_on = self.search_opts.hlsearch;
        let Some(q) = first else { return };
        match origin {
            Origin::Transcript { .. } => self.body_jump(|s| {
                s.body.jump_to(q);
                s.sync_selected();
            }),
            Origin::Input { .. } => {
                let before = self.input.cursor();
                self.input.set_cursor(q);
                if self.vi_normal {
                    self.input.clamp_normal();
                }
                self.input_jumped(before);
            }
        }
    }

    // ---- 턴 점프 ----

    /// `turn.next` `turn.prev` (porchr-nvim `]t` `[t`): 다음·앞 턴 처음 (사용자 질문 블록, 받은 글로 연 턴이면 첫 받은 글). 앞 턴은 턴 가운데면
    /// 먼저 그 턴 처음으로. 더 없으면 맨 아래·맨 위 줄로 (vim `]]`가 파일 끝으로 가는 것과 같다)
    pub(crate) fn turn_step(&mut self, next: bool, n: usize) {
        if self.focus != WinName::TRANSCRIPT {
            return;
        }
        // 턴을 여는 블록: 사용자 질문과 받은 글로 연 턴의 첫 받은 글
        let users: Vec<usize> = self.transcript.turn_starts();
        let n = n.max(1);
        if self.body_cursor() && !self.body.is_empty() {
            let cur = self.body.cursor();
            let ci = self.body.item_of(cur);
            let at_start = self.body.item_start(ci) == Some(cur);
            let target = if next {
                users.iter().copied().filter(|u| *u > ci).nth(n - 1)
            } else {
                users.iter().rev().copied().filter(|u| *u < ci || (*u == ci && !at_start)).nth(n - 1)
            };
            self.body_jump(|s| match target {
                Some(u) => s.body.goto_item(u),
                None => s.body.motion(if next { Motion::LastLine } else { Motion::FirstLine }, None),
            });
            self.sync_selected();
        } else {
            // 내장 키맵(블록 단위)
            let sel = self.selected;
            let target = if next { users.iter().copied().filter(|u| *u > sel).nth(n - 1) } else { users.iter().rev().copied().filter(|u| *u < sel).nth(n - 1) };
            if let Some(u) = target {
                self.selected = u;
            }
        }
    }

    // ---- 마크 ----

    /// 지금 커서 자리의 마크
    pub(crate) fn mark_here(&self) -> BodyMark {
        let (item, off) = self.body.anchor_of(self.body.cursor());
        BodyMark { item, off, open: !self.transcript.items.get(item).is_some_and(Item::collapsed) }
    }

    /// `]l` `[l`: 대화 창·canvas window의 다음·앞 링크 글 처음으로 (숫자만큼, 모자라면 있는 데까지. 뛰기)
    pub(crate) fn link_step(&mut self, next: bool, n: usize) {
        if !self.body_cursor() || self.body.is_empty() {
            return;
        }
        if let Some(p) = self.body.link_step(self.body.cursor(), next, n) {
            self.body_jump(|s| s.body.jump_to(p));
            self.sync_selected();
        }
    }

    /// 뛰기: 뛰기 전 자리를 마크 `'`로 (자리가 바뀌었을 때만)
    pub(crate) fn body_jump(&mut self, f: impl FnOnce(&mut Self)) {
        // 마크·뛰기 목록은 세션의 대화 것: canvas window의 뛰기는 남기지 않는다
        if !self.transcript_cursor() || self.body.is_empty() {
            f(self);
            return;
        }
        let here = self.mark_here();
        f(self);
        if self.body.anchor_of(self.body.cursor()) != (here.item, here.off) {
            self.body_jumped(here);
        }
    }

    /// 대화 창에서 뛰었다: 뛰기 전 자리를 `''`과 뛰기 목록에
    pub(crate) fn body_jumped(&mut self, here: BodyMark) {
        self.marks.context = Some(here);
        self.marks.jumps.push(here);
    }

    /// 글자 하나를 받는 마크 동작 (`ma`, `'a`, `` `a ``, `''`). 입력창과 대화 창의 글자 커서 모드에서.
    /// 입력창은 특별 마크(`'[ '] '< '> '^ '. '( ') '{ '}`)도 된다 (inmarks.rs)
    pub fn mark_char(&mut self, a: Action, c: char) {
        if self.focus == WinName::INPUT {
            return self.input_mark_char(a, c);
        }
        // 마크는 세션의 대화 것 (canvas window에는 없다)
        if !self.transcript_cursor() {
            self.warn(t!("jump.marks_where"));
            return;
        }
        if self.body.is_empty() {
            return;
        }
        let here = self.mark_here();
        match a {
            Action::MarkSet => match c {
                'a'..='z' => {
                    self.marks.letters.insert(c, here);
                }
                '\'' | '`' => self.body_jumped(here),
                _ => self.warn(t!("jump.bad_mark_set", mark = c)),
            },
            Action::MarkJump | Action::MarkJumpLine => {
                let Some(m) = self.body_mark(c) else { return };
                self.goto_in_item(m.item, m.off, m.open);
                if a == Action::MarkJumpLine {
                    let t = self.body.text();
                    let p = edit::first_nonblank(t, edit::line_start(t, self.body.cursor()));
                    self.body.jump_to(p);
                    self.sync_selected();
                }
                self.body_jumped(here);
            }
            _ => {}
        }
    }

    /// 대화 창 마크 (없으면 알린다)
    fn body_mark(&mut self, c: char) -> Option<BodyMark> {
        let target = match c {
            'a'..='z' => self.marks.letters.get(&c).copied(),
            '\'' | '`' => self.marks.context,
            _ => {
                self.warn(t!("jump.bad_mark", mark = c));
                return None;
            }
        };
        if target.is_none() {
            self.notify(t!("jump.no_mark", mark = c));
        }
        target
    }

    /// 마크로 가는 이동 (연산자 뒤 `d'a` `` y`a ``): 입력창은 글 위치, 대화 창은 본문 위치
    pub(crate) fn mark_motion(&mut self, a: Action, c: char) -> Option<Motion> {
        let line = a == Action::MarkJumpLine;
        let (text, p) = if self.focus == WinName::INPUT {
            (self.input.text().to_string(), self.input_mark_pos(c)?)
        } else {
            // 마크는 세션의 대화 것 (canvas window의 글에는 없다)
            if !self.transcript_cursor() {
                return None;
            }
            let m = self.body_mark(c)?;
            (self.body.text().to_string(), self.body.pos_of((m.item, m.off)))
        };
        Some(if line { Motion::LineFirst(edit::line_of(&text, p)) } else { Motion::Pos(p) })
    }

    /// `'`·`` ` ``를 누르고 기다리면 which-key 창에 마크 목록 (LazyVim which-key의 marks)
    pub fn marks_which_key(&self, prefix: &str) -> Option<WhichKey> {
        if !self.transcript_cursor() || self.body.is_empty() {
            return None;
        }
        let t = self.body.text();
        let line = |m: &BodyMark| -> String {
            let p = self.body.pos_of((m.item, m.off));
            let s: String = t[edit::line_start(t, p)..edit::line_end(t, p)].trim().chars().take(40).collect();
            if s.is_empty() {
                t!("jump.empty_line").into()
            } else {
                s
            }
        };
        let mut entries: Vec<WhichEntry> = vec![];
        if let Some(m) = &self.marks.context {
            entries.push(WhichEntry { key: "'".into(), label: t!("jump.before_jump", line = line(m)).into(), group: false });
        }
        for (c, m) in &self.marks.letters {
            entries.push(WhichEntry { key: c.to_string(), label: line(m), group: false });
        }
        (!entries.is_empty()).then(|| WhichKey { prefix: prefix.to_string(), entries })
    }
}

/// count번 찾은 곳을 옮겨 간다. (번호, 한 번이라도 돌았나)
fn step<K: Ord + Copy>(keys: &[K], from: K, forward: bool, wrap: bool, count: usize) -> Result<(usize, bool), Miss> {
    if keys.is_empty() {
        return Err(Miss::None);
    }
    let (mut cur, mut idx, mut wrapped) = (from, 0, false);
    for _ in 0..count {
        let (i, w) = search::pick(keys, cur, forward, wrap).ok_or(Miss::Edge)?;
        wrapped |= w;
        idx = i;
        cur = keys[i];
    }
    Ok((idx, wrapped))
}
