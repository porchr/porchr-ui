//! 그리기. 에이전트 글과 생각은 Markdown으로 그린다 (markdown.rs, 단계 2).
//! 색은 이름표로 칠한다 (`hl(Hl::…)`, theme.rs). 기본 테마 `terminal`은 터미널의 ANSI 색이라 터미널 테마를 따른다 (묶음 E).
//! 아이콘은 icons.rs (`plain`·`nerd`)

use crate::ask::{AskState, Row, TextPurpose};
use crate::describe::{first_line, shorten, ToolView};
use crate::keymap::WinName;
use crate::model::{flow_gate, held_from, permission_text, question_fields, Ask, Item, MessageItem, OutputItem, PermissionItem, QuestionItem, ToolItem};
use crate::state::UiState;
use crate::icons::{self, Icon};
use crate::theme::{hl, Hl};
use crate::body::{BodyBuilder, FLASH};
use crate::input::Mark;
use crate::wrap::{str_width, wrap, wrap_joints, ScreenRow};
use porchr_proto::{
    AgentOutputKind,
    Decision, ElicitationAction, ElicitationProperty, PermissionOptionKind, PlanEntryStatus, SessionMessageKind, SessionState, ToolCallStatus, ToolCallUpdate,
};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block as Panel, Clear, Padding, Paragraph};
use ratatui::Frame;

/// 입력창과 그 아래 머리줄을 합친 높이는 화면 세로의 이만큼(%)까지 (사용자 요청 2026-11-04, ADR-0019)
const INPUT_AREA_MAX_PERCENT: usize = 50;
/// 입력창이 스크롤될 때 커서 위·아래에 늘 남기는 줄 수 (vim `scrolloff`, 사용자 요청 2026-11-04)
const INPUT_SCROLLOFF: usize = 4;
/// 세션 트리를 옆에 붙일 수 있는 가장 좁은 화면 폭. 더 좁으면 트리는 왼쪽에 떠 있는 창으로 뜬다 (ADR-0017)
pub const SIDE_MIN_WIDTH: u16 = 100;
/// 펼친 도구 블록에서 보여 줄 결과·diff 줄 수
const EXPANDED_MAX_LINES: usize = 30;
/// 대화 창이 이만큼 높아야 아래 창(입력창·답 창)과 한 줄 띄운다
const TRANSCRIPT_GAP_MIN_HEIGHT: u16 = 6;
/// 대화 창 위 여백(`porchr.opt.transcript_padding_top`)을 둬도 대화 창에 이만큼은 남긴다. 모자라면 여백을 줄인다
const TRANSCRIPT_PAD_MIN_ROWS: u16 = 3;
/// 진행 줄 위에 빈 줄을 두는 대화 창 높이 (진행 줄 포함, 이 높이 이하면 빈 줄 없이)
const AGENT_LINE_GAP_MIN_HEIGHT: u16 = 4;
/// porchr 맥락 보드 MCP 도구 이름의 앞 (대화 창에서 한 줄로 그린다, ADR-0020)
const BOARD_TOOL_PREFIX: &str = "mcp__porchr__board_";

/// 입력창의 scrolloff: 보이는 줄이 적으면 줄인다 (커서가 가운데보다 안쪽에 묶이지 않게)
pub fn input_scrolloff(rows: usize) -> usize {
    INPUT_SCROLLOFF.min(rows.saturating_sub(1) / 2)
}

/// 화면: [세션 트리 | 대화(+맨 아래 에이전트 줄) / 답 창 / 입력창 / 머리줄 / 바닥 안내 줄 | 맥락 보드].
/// 머리줄은 입력창 아래에 둔다 (ADR-0019). 입력창 + 머리줄은 화면 세로의 50%까지 자란다. 플러그인 상태줄은 없다 (ADR-0017)
pub fn draw(f: &mut Frame, s: &mut UiState) {
    s.link_cells.clear();
    s.click_rows.clear();
    s.anim_due = None;
    // 테마·이름표가 바뀌었으면(테마 고르기, 플러그인 `porchr.hl.set`) 그린 Markdown을 다시 그린다
    if s.theme_gen != crate::theme::generation() {
        s.theme_gen = crate::theme::generation();
        s.md_cache.clear();
    }
    draw_frame(f, s);
    publish_links(f.buffer_mut(), s);
    compose_hangul(f.buffer_mut());
}

/// 대화 창 링크 칸을 백엔드에 넘긴다 (로드맵 U-h, hyperlink.rs). 대화 창을 그린 뒤 떠 있는 창(알림·목록·which-key 등)이
/// 덮은 칸은 뺀다: 그린 때의 칸과 지금 칸이 다르면 덮인 것이다
fn publish_links(buf: &ratatui::buffer::Buffer, s: &mut UiState) {
    let Some(shared) = s.hyperlinks.as_ref() else { return };
    let cells = std::mem::take(&mut s.link_cells);
    let map = cells.into_iter().filter(|((x, y), _, cell)| buf.cell((*x, *y)) == Some(cell)).map(|(p, k, _)| (p, k)).collect();
    if let Ok(mut m) = shared.lock() {
        *m = map;
    }
}

/// 보이는 대화 줄의 링크 칸 (`ScreenRow::links`)을 화면 칸으로 남긴다. `x0`은 줄 글이 시작하는 열(블록 여백 뒤).
/// 링크 id는 블록 번호.링크 번호 (두 줄로 나뉜 링크도 같은 id). 넓은 글자의 뒤 칸은 앞 칸이 덮으니 넣지 않는다
fn record_links(buf: &ratatui::buffer::Buffer, area: Rect, y: u16, x0: u16, item: usize, links: &[crate::wrap::RowLink], out: &mut Vec<((u16, u16), std::sync::Arc<crate::hyperlink::LinkKey>, ratatui::buffer::Cell)>) {
    use unicode_width::UnicodeWidthStr;
    let right = area.x + area.width;
    for l in links {
        let key = std::sync::Arc::new(crate::hyperlink::LinkKey::new(&format!("{item}.{}", l.n), &l.url));
        let (a, b) = ((x0 as usize + l.start).min(right as usize) as u16, (x0 as usize + l.end).min(right as usize) as u16);
        for x in a..b {
            if x > area.x && buf.cell((x - 1, y)).is_some_and(|c| c.symbol().width() > 1) {
                continue;
            }
            if let Some(cell) = buf.cell((x, y)) {
                out.push(((x, y), key.clone(), cell.clone()));
            }
        }
    }
}

/// 그릴 때만: 칸마다 풀어진 한글(첫소리 + 가운뎃소리 (+ 끝소리) 자모, Finder가 만든 NFD 이름 등)을 완성형(NFC)으로 합쳐 보낸다
/// (점검 A 고칠 것 9). tmux 3.5a는 가운뎃소리·끝소리 자모를 한 칸씩 세어 뒤 글자가 밀린다. 폭은 같은 2칸이고,
/// 기록·복사·편집은 원래 글 그대로다 (PHILOSOPHY 1번의 "표현"). 합칠 완성형이 없는 옛한글은 그대로
/// (첫소리·가운뎃소리만 현대 자모라 반만 합쳐지는 것도: 남은 끝소리를 tmux가 여전히 한 칸으로 센다, 검토 R1)
fn compose_hangul(buf: &mut ratatui::buffer::Buffer) {
    use unicode_normalization::UnicodeNormalization;
    use unicode_width::UnicodeWidthStr;
    let loose = |c: char| matches!(c, '\u{1160}'..='\u{11FF}' | '\u{D7B0}'..='\u{D7FF}');
    for cell in buf.content.iter_mut() {
        let sym = cell.symbol();
        if !sym.chars().any(loose) {
            continue;
        }
        let nfc: String = sym.nfc().collect();
        if nfc != sym && nfc.width() == sym.width() && !nfc.chars().any(loose) {
            cell.set_symbol(&nfc);
        }
    }
}

/// 내장 기본 배치 (로드맵 UP-2a1, layout.rs): 지금 화면 그대로. 왼쪽 트리(좁으면 떠 있는 창) | 가운데 칸 | 오른쪽 보드(트리 + 보드 +
/// 대화 60칸이 안 들어가면 떠 있는 창, ADR-0017·0020). 가운데 칸은 위에서 아래로 [대화 칸(위 여백, 대화 창, 진행 줄) / 사이 줄 / 답 창 /
/// 입력창 + 작업 줄 + 머리줄 (화면의 50%까지, ADR-0019) / 바닥 줄]. 아래 것이 먼저 자리를 잡고 대화 창이 남은 칸을 갖는다.
/// 플러그인 배치(`porchr.layout.set`, UP-2a2)가 없을 때 쓴다
pub(crate) fn builtin_layout(s: &UiState, screen: Rect) -> crate::layout::Node {
    use crate::layout::{Node, Size::*};
    use crate::wins::WinName as W;
    let ask = !s.transcript.pending.is_empty() && s.ask.is_some();
    let progress = agent_line(s).is_some();
    // 대화 칸: 진행 줄 위 빈 줄은 대화 칸이 아주 낮으면 없다 (porchr#8). 위 여백은 대화 창 3줄과 진행 줄 자리 1줄을 늘 남기고 준다
    // (진행 줄이 숨어도 센다: 턴이 시작하고 끝날 때 여백이 흔들리지 않게, 검토 R5)
    let mut region = vec![Node::win(W::TRANSCRIPT).min(Cells(TRANSCRIPT_PAD_MIN_ROWS))];
    if progress {
        region.push(Node::gap(1, AGENT_LINE_GAP_MIN_HEIGHT - 1));
    }
    region.push(Node::win(W::PROGRESS).size(Cells(1)));
    let mut col = vec![Node::col(region).min(Cells(3)).pad_top(s.transcript_pad_top)];
    // 대화 창과 아래 창(입력창·답 창) 사이는 한 줄 띄운다 (사용자 요청 2026-11-04). 대화 창이 아주 낮아지면 띄우지 않는다
    if ask || s.input_visible() {
        col.push(Node::gap(1, TRANSCRIPT_GAP_MIN_HEIGHT));
    }
    // 답 창: 내용만큼, 화면의 60%까지 (낮은 화면에서도 8줄까지는, 대화 창 3줄은 남게)
    col.push(Node::win(W::PERMISSION).size(Content).max(Pct(60)).max(Cells(8)));
    col.push(
        Node::col(vec![Node::win(W::INPUT).size(Content).min(Cells(3)), Node::win(W::TASKS).size(Content), Node::win(W::HEADER).size(Cells(1))])
            .size(Content)
            .max(Pct(INPUT_AREA_MAX_PERCENT as u16)),
    );
    col.push(Node::win(W::FOOTER).size(Cells(1)));
    // 붙은 트리는 가운데 칸 40칸을, 붙은 보드는 그 나머지에서 20칸을 남긴다 (`tree_width` 옵션이 아주 클 때. 떠 있으면 제 폭)
    let (tree_float, board_float) = (s.tree_floating(), s.board_floating());
    let tw = tree_width(s, screen.width);
    let tree_w = if tree_float { tw } else { tw.min(screen.width.saturating_sub(40)) };
    let rest = if s.tree.open && !tree_float { screen.width.saturating_sub(tree_w) } else { screen.width };
    let board_w = if board_float { s.board_pane.width } else { s.board_pane.width.min(rest.saturating_sub(20)) };
    Node::row(vec![
        Node::win(W::TREE).size(Cells(tree_w)).min(Cells(16)).float_if(tree_float),
        Node::col(col).min(Cells(40)),
        Node::win(W::BOARD).size(Cells(board_w)).min(Cells(20)).float_if(board_float),
    ])
}

/// 지금 배치: 플러그인 배치 함수가 돌려준 나무(`porchr.layout.set`, 플러그인 API 3), 없거나 오류면 내장 기본 배치
pub(crate) fn active_layout(s: &UiState, screen: Rect) -> crate::layout::Node {
    s.panels.borrow().tree.clone().unwrap_or_else(|| builtin_layout(s, screen))
}

/// 내장 부품 창의 크기·보임을 배치에 알려 준다. 그릴 때는 원하는 크기를 셀 때 만든 것(입력창 줄, 답 창, 작업 줄)을 그대로 그리고,
/// 창 이동의 기하(`nav_layout`)도 같은 것으로 푼다 (상태를 바꾸지 않는다)
pub(crate) struct BuiltinWins<'a> {
    s: &'a UiState,
    progress: bool,
    found: Vec<(usize, usize)>,
    memo: std::collections::HashMap<(crate::wins::WinName, u16), u16>,
    input: Option<(Vec<crate::input::MarkedLine>, (usize, usize))>,
    ask: Option<AskView>,
    tasks: Vec<Line<'static>>,
}

impl<'a> BuiltinWins<'a> {
    pub(crate) fn new(s: &'a UiState) -> Self {
        // 찾은 곳 칠하기 (hlsearch, 치는 동안은 incsearch): 입력창 글은 짧아서 다 찾는다
        let found = s.hl_pattern().as_ref().map(|p| crate::search::find_all(s.input.text(), p)).unwrap_or_default();
        BuiltinWins { s, progress: agent_line(s).is_some(), found, memo: Default::default(), input: None, ask: None, tasks: vec![] }
    }
}

impl crate::layout::Query for BuiltinWins<'_> {
    fn shown(&mut self, w: crate::wins::WinName, mode: crate::layout::Mode) -> bool {
        use crate::wins::WinName as W;
        let s = self.s;
        match w {
            W::TREE => s.tree.open,
            W::BOARD => s.board_pane.open,
            W::PROGRESS => self.progress,
            W::PERMISSION => !s.transcript.pending.is_empty() && s.ask.is_some(),
            // 창 이동의 기하에서는 답 창 때문에 숨은 입력창도 그 자리에 있다
            W::INPUT => if mode == crate::layout::Mode::Nav { s.input_shown } else { s.input_visible() },
            W::FOOTER => s.footer,
            // 플러그인의 Lua 창: 열렸고 숨지 않은 붙은 창 (떠 있는 창 설정이면 배치에 자리를 갖지 않는다)
            w if !w.is_builtin() => s.panels.borrow().win(w).is_some_and(|x| !x.hidden && x.cfg.float.is_none()),
            _ => true,
        }
    }

    fn content(&mut self, w: crate::wins::WinName, dir: crate::layout::Dir, cross: u16) -> u16 {
        use crate::wins::WinName as W;
        if let Some(n) = self.memo.get(&(w, cross)) {
            return *n;
        }
        let n = match w {
            W::INPUT => {
                // 입력창 줄 수: 테두리 2줄 안의 글 줄
                let iw = (cross as usize).saturating_sub(2).max(2);
                let (lines, cur) = self.s.input.layout_hl(iw, &self.found);
                let n = lines.len().max(1) + 2;
                self.input = Some((lines, cur));
                n
            }
            W::PERMISSION => {
                let v = ask_view(self.s, (cross as usize).saturating_sub(4));
                let n = v.as_ref().map(|v| v.body.len() + v.rest.len() + 2).unwrap_or(0);
                self.ask = v;
                n
            }
            W::TASKS => {
                // 백그라운드 작업 줄(로드맵 8b3)과 그 밑 도는 sub 줄(로드맵 P4-2b): 있을 때만
                self.tasks = background_line(self.s, cross as usize).into_iter().chain(subs_line(self.s, cross as usize)).collect();
                self.tasks.len()
            }
            w if !w.is_builtin() => panel_content(&self.s.panels.borrow(), w, dir) as usize,
            _ => 0,
        };
        let n = n.min(u16::MAX as usize) as u16;
        self.memo.insert((w, cross), n);
        n
    }

    fn focused(&self, w: crate::wins::WinName) -> bool {
        self.s.focus == w
    }
}

/// 배치를 풀 때 모든 창에 포커스가 있다고 친다 (`float_if`로 숨은 Lua 창도 떴을 때의 크기를 재려고)
struct AllFocused<'q, 'a>(&'q mut BuiltinWins<'a>);

impl crate::layout::Query for AllFocused<'_, '_> {
    fn shown(&mut self, w: crate::wins::WinName, mode: crate::layout::Mode) -> bool {
        self.0.shown(w, mode)
    }
    fn content(&mut self, w: crate::wins::WinName, dir: crate::layout::Dir, cross: u16) -> u16 {
        self.0.content(w, dir, cross)
    }
    fn focused(&self, _: crate::wins::WinName) -> bool {
        true
    }
}

/// 그리기 전에 배치를 풀어 Lua 창마다 글 칸 크기를 적는다 (`on_ui("win")`이 그리기 전에 최종 크기를 알린다, `porchr.win.get_view`).
/// 떠 있는 창은 그 자리, `float_if`로 숨은 붙은 창은 떴을 때의 크기. 배치에 없는 붙은 창은 0
pub(crate) fn measure_panels(s: &mut UiState, screen: Rect) {
    if s.panels.borrow().wins().is_empty() || screen.area() == 0 {
        return;
    }
    s.wins.screen = screen;
    let root = active_layout(s, screen);
    let placed = {
        let mut q = BuiltinWins::new(s);
        crate::layout::resolve(&root, screen, &mut AllFocused(&mut q), crate::layout::Mode::Draw)
    };
    // relative = "cursor"인 떠 있는 창은 처음 놓을 때의 터미널 커서를 기준으로 정해 둔다 (검토 R3: 그 창이 커서를 가지면 프레임마다 걸어갔다)
    {
        let cur = crate::hyperlink::last_cursor().map(|c| (c.x, c.y));
        let mut p = s.panels.borrow_mut();
        let names: Vec<crate::wins::WinName> = p.wins().iter().filter(|w| w.cursor_anchor.is_none() && w.cfg.float.as_ref().is_some_and(|f| f.relative == crate::panel::Relative::Cursor)).map(|w| w.name).collect();
        // 지난 프레임에 커서가 없었으면 정하지 않고 다음 프레임에 다시 (그동안은 화면 기준, 검토 N5)
        for n in names.into_iter().filter(|_| cur.is_some()) {
            if let Some(w) = p.win_mut(n) {
                w.cursor_anchor = cur;
            }
        }
    }
    let mut rects: Vec<(crate::wins::WinName, Rect)> = placed.iter().filter(|p| !p.name.is_builtin()).map(|p| (p.name, p.rect)).collect();
    rects.extend(lua_floats(s, screen, &placed));
    let mut p = s.panels.borrow_mut();
    let names: Vec<crate::wins::WinName> = p.wins().iter().map(|w| w.name).collect();
    for n in names {
        let Some(w) = p.win_mut(n) else { continue };
        let found = rects.iter().find(|(x, _)| *x == n);
        w.placed = Some(found.is_some());
        let (wd, ht) = match found {
            Some((_, r)) => {
                let (list, _) = panel_inner(&w.cfg, w.prompt.as_ref(), *r);
                (list.width as usize, list.height as usize)
            }
            None => (0, 0),
        };
        w.view.width = wd;
        w.view.height = ht;
        if w.cfg.cursor == crate::panel::CursorMode::Engine {
            crate::panel::follow_cursor(w);
        }
    }
}

/// 창 이동의 기하 (Ctrl+h/j/k/l): 마지막으로 그린 화면 크기로 내장 배치를 푼다. 떠 있는 창은 붙었을 때의 자리, 답 창 때문에 숨은
/// 입력창도 그 자리에 친다 (layout `Mode::Nav`). 키를 누를 때만 푼다
pub(crate) fn nav_layout(s: &UiState) -> Vec<(crate::wins::WinName, Rect)> {
    // 옆 창인지는 자리의 앞뒤·겹침만 본다: 적어도 400×100의 넉넉한 화면에서 푼다 (아주 낮거나 좁은 화면에서 창이 화면 밖으로 밀려
    // 곁 창과 겹치지 않게 되지 않게. 아직 그리지 않았을 때도)
    let screen = Rect::new(0, 0, s.wins.screen.width.max(400), s.wins.screen.height.max(100));
    let root = active_layout(s, screen);
    let mut q = BuiltinWins::new(s);
    crate::layout::resolve(&root, screen, &mut q, crate::layout::Mode::Nav).into_iter().map(|p| (p.name, p.rect)).collect()
}

fn draw_frame(f: &mut Frame, s: &mut UiState) {
    use crate::wins::WinName as W;
    let full = f.area();
    // 화면 크기는 배치 전에 (좁으면 떠 있는 트리·보드: `tree_floating`·`board_floating`이 이 폭을 본다)
    s.wins.screen = full;
    s.wins.note_focus(s.focus);
    // 바탕 (테마의 Normal에 바탕색이 있으면 화면 전체를 칠한다. terminal은 아무것도 안 한다)
    f.render_widget(Panel::new().style(hl(Hl::Normal)), full);
    let root = active_layout(s, full);
    let mut q = BuiltinWins::new(s);
    let placed = crate::layout::resolve(&root, full, &mut q, crate::layout::Mode::Draw);
    let BuiltinWins { input: input_lines, ask, tasks: tasks_lines, .. } = q;
    // 0칸 창은 그리지 않는다 (아주 낮은 화면에서 잘려 나간 창)
    let at = |w: W| placed.iter().find(|p| p.name == w && p.rect.area() > 0);
    let rect = |w: W| at(w).map(|p| p.rect).unwrap_or_default();
    let docked = |w: W| at(w).filter(|p| !p.floating).map(|p| p.rect);
    // 대화 창 자리는 0줄로 잘려도 폭이 있다 (아주 낮은 화면): 입력창 글 폭·대화 창 글 폭은 그 폭으로
    let body = placed.iter().find(|p| p.name == W::TRANSCRIPT).map(|p| p.rect).unwrap_or_default();
    // 입력창 글 폭은 가운데 칸 폭으로 (입력창이 숨어 있어도: 보이면 바로 그 폭으로 움직인다)
    let middle_w = body.width;
    s.input.set_wrap_width((middle_w.saturating_sub(2) as usize).max(2));
    if let Some(r) = docked(W::TREE) {
        draw_tree(f, r, s);
    }
    // 알림 창은 붙은 보드를 가리지 않게 그 왼쪽(대화 칸 오른쪽 위)에 뜬다. 대화 창 위 여백만큼 같이 내린다
    let mut notice_area = full;
    if let Some(r) = docked(W::BOARD) {
        draw_board(f, r, s);
        notice_area.width = full.width.saturating_sub(r.width);
    }
    // 플러그인의 Lua 창 중 붙은 것 (로드맵 UP-2a2)
    for p in placed.iter().filter(|p| !p.floating && !p.name.is_builtin() && p.rect.area() > 0) {
        draw_lua_win(f, p.rect, s, p.name, false);
    }
    let input_rect = docked(W::INPUT);
    let input_view = match (&input_lines, input_rect) {
        (Some((lines, cur)), Some(r)) => {
            let rows = r.height.saturating_sub(2) as usize;
            let top = s.input_scroll(cur.0, rows, lines.len());
            Some((r, top))
        }
        _ => None,
    };
    let header = rect(W::HEADER);
    if header.area() > 0 {
        draw_header(f, header, s);
    }
    if !tasks_lines.is_empty() {
        f.render_widget(Paragraph::new(tasks_lines), rect(W::TASKS));
    }
    let pad = body.y.saturating_sub(full.y);
    notice_area.y += pad;
    notice_area.height = notice_area.height.saturating_sub(pad);
    // 진행 줄: 대화 맨 아래 한 줄 (Claude Code가 진행 상태를 보여 주는 자리)
    if let (Some(r), Some(line)) = (docked(W::PROGRESS), agent_line(s)) {
        f.render_widget(Paragraph::new(line), r);
    }
    if body.area() > 0 {
        draw_transcript(f, body, s);
    } else {
        // 그리지 않아도 글 폭은 남긴다 (찾기·뛰기·본문 버퍼가 이 폭으로 센다, 검토 N1)
        let v = s.wins.view_mut(W::TRANSCRIPT);
        v.width = (body.width.saturating_sub(2) as usize).max(4);
        v.height = 0;
    }
    if let (Some(v), Some(r)) = (ask, docked(W::PERMISSION)) {
        draw_ask(f, r, s, v);
    }
    if let (Some((input, top)), Some((lines, (crow, ccol)))) = (input_view, &input_lines) {
        draw_input(f, input, s, lines, (*crow, *ccol), top);
        // 자동완성 창은 커서 줄 위에 (입력창이 아래에 있어서). 다른 떠 있는 창보다 아래 층
        if s.focus == WinName::INPUT && *crow >= top {
            let cursor = Position::new(input.x + 1 + *ccol as u16, input.y + 1 + (crow - top) as u16);
            draw_completion(f, full, s, cursor, input);
        }
    }
    let footer = docked(W::FOOTER);
    if let Some(r) = footer {
        draw_footer(f, r, s);
    }
    // 찾기 줄은 머리줄 자리에 (vim 명령줄 자리, LazyVim noice bottom_search). 터미널 커서도 여기로 (한글 조합 글자가 여기에 그려진다)
    if s.cmdline.is_some() && header.area() > 0 {
        draw_cmdline(f, header, s);
    }
    // 떠 있는 창: 트리(좁을 때, 왼쪽) → 보드(좁을 때, 오른쪽) → which-key(아래 오른쪽) → 고르기·목록 창(가운데) → 확인 창 → 알림(위 오른쪽)
    for p in placed.iter().filter(|p| p.floating) {
        clear_rect(f, full, p.rect);
        match p.name {
            W::TREE => draw_tree(f, p.rect, s),
            W::BOARD => draw_board(f, p.rect, s),
            w if !w.is_builtin() => draw_lua_win(f, p.rect, s, w, true),
            _ => {}
        }
    }
    // 플러그인의 떠 있는 Lua 창: zindex가 큰 것이 위, 같으면 늦게 연 것이 위 (옮기는 동안의 내장 떠 있는 창은 그보다 위)
    let floats: Vec<(crate::wins::WinName, Rect)> = lua_floats(s, full, &placed);
    let any_float = !floats.is_empty();
    // 마우스가 누를 창 (그린 차례: 붙은 창 → 떠 있는 트리·보드 → 떠 있는 Lua 창. 옮기는 동안의 내장 떠 있는 창이 열려 있으면 마우스를 받지 않는다)
    let mut mouse_wins: Vec<(W, Rect)> = placed.iter().filter(|p| !p.floating && p.rect.area() > 0).map(|p| (p.name, p.rect)).collect();
    mouse_wins.extend(placed.iter().filter(|p| p.floating && p.rect.area() > 0).map(|p| (p.name, p.rect)));
    mouse_wins.extend(floats.iter().copied());
    s.mouse_wins = mouse_wins;
    for (w, r) in floats {
        clear_rect(f, full, r);
        draw_lua_win(f, r, s, w, true);
    }
    // 답 창에 포커스가 있으면 플러그인의 떠 있는 창이 가리지 않게 다시 위에 그린다 (검토 R1, PHILOSOPHY 8)
    if let (true, true, Some(r)) = (any_float, s.focus == W::PERMISSION, docked(W::PERMISSION)) {
        if let Some(v) = ask_view(s, (r.width as usize).saturating_sub(4)) {
            f.render_widget(Clear, r);
            draw_ask(f, r, s, v);
            // 다시 그린 답 창이 맨 위다: 마우스도 그 밑의 플러그인 창을 누르지 않게 (검토 R1)
            s.mouse_wins.push((W::PERMISSION, r));
        }
    }
    let above_footer = Rect { height: full.height.saturating_sub(footer.map(|r| r.height).unwrap_or(0)), ..full };
    s.mouse_block = draw_which_key(f, above_footer, s).into_iter().collect();
    if s.picker.is_some() {
        draw_picker(f, full, s);
    }
    if s.search_all.open {
        draw_search_all(f, full, s);
    }
    draw_folder_pick(f, full, s);
    draw_adopt(f, full, s);
    draw_list(f, full, s);
    draw_confirm(f, full, s);
    draw_board_edit(f, full, s);
    draw_rename(f, full, s);
    // 처음 실행 창은 켤 때 다른 것보다 먼저 뜬다 (키도 먼저 받는다)
    if s.setup.open {
        draw_setup(f, full, s);
    }
    let notices = draw_notices(f, notice_area, s);
    s.mouse_block.extend(notices);
    s.wins.set_layout(full, &placed);
}

/// 이름표 이름 → 꾸밈 (창의 이름표 바꾸기 `winhl`을 먼저 본다). 엔진·테마·플러그인 이름표(`porchr.hl.set`), 모르는 이름은 꾸밈 없이
fn hl_named(name: &str, winhl: &[(String, String)]) -> Style {
    let mapped = winhl.iter().find(|(a, _)| a == name).map(|(_, b)| b.as_str()).unwrap_or(name);
    crate::theme::hl_name(mapped)
}

/// 플러그인이 준 글의 제어 문자는 그리지 않는다 (탭은 빈칸): 모델이 쓴 제목·파일 이름의 escape가 터미널로 나가지 않게 (검토 R11)
fn clean(s: &str) -> String {
    s.chars().filter_map(|c| if c == '\t' { Some(' ') } else if c.is_control() { None } else { Some(c) }).collect()
}

fn chunk_spans(chunks: &[crate::panel::Chunk], winhl: &[(String, String)], base: Style) -> Vec<Span<'static>> {
    chunk_spans_idx(chunks, winhl, base, &mut None).into_iter().map(|(sp, _)| sp).collect()
}

/// 조각 → (글 조각, 조각 번호). 도는 글(`anim`)은 지금 칸을 그리고 다음 칸 때를 `due`에 (가장 이른 것)
fn chunk_spans_idx(chunks: &[crate::panel::Chunk], winhl: &[(String, String)], base: Style, due: &mut Option<std::time::Instant>) -> Vec<(Span<'static>, usize)> {
    chunks
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let text = match &c.anim {
                Some(a) => {
                    let d = crate::icons::tick_deadline(a.ms);
                    *due = Some(due.map_or(d, |x| x.min(d)));
                    a.frame()
                }
                None => &c.text,
            };
            (Span::styled(clean(text), base.patch(c.hl.as_deref().map(|h| hl_named(h, winhl)).unwrap_or_default()).patch(c.style)), i)
        })
        .collect()
}

/// 조각 줄을 폭으로 감는다 (글자 모음 단위, 꾸밈과 조각 번호는 조각마다 그대로)
fn wrap_spans(spans: Vec<(Span<'static>, usize)>, width: usize) -> Vec<Vec<(Span<'static>, usize)>> {
    use unicode_segmentation::UnicodeSegmentation;
    let width = width.max(1);
    let mut rows: Vec<Vec<(Span<'static>, usize)>> = vec![vec![]];
    let mut w = 0;
    for (sp, ci) in spans {
        let mut cur = String::new();
        for g in sp.content.graphemes(true) {
            let gw = crate::wrap::cluster_width(g);
            if w + gw > width && w > 0 {
                if !cur.is_empty() {
                    rows.last_mut().unwrap().push((Span::styled(std::mem::take(&mut cur), sp.style), ci));
                }
                rows.push(vec![]);
                w = 0;
            }
            cur.push_str(g);
            w += gw;
        }
        if !cur.is_empty() {
            rows.last_mut().unwrap().push((Span::styled(cur, sp.style), ci));
        }
    }
    rows
}

/// Lua 창의 글 칸과 글 받는 줄 칸 (테두리·여백 안). 그릴 때와 배치를 풀 때(크기 알리기)가 같은 셈을 쓴다
pub(crate) fn panel_inner(cfg: &crate::panel::WinCfg, prompt: Option<&crate::panel::Prompt>, rect: Rect) -> (Rect, Option<Rect>) {
    let b = cfg.border_cells();
    let inner = Rect {
        x: rect.x + b.saturating_add(cfg.padding[3]).min(rect.width),
        y: rect.y + b.saturating_add(cfg.padding[0]).min(rect.height),
        width: rect.width.saturating_sub(cfg.frame_h()),
        height: rect.height.saturating_sub(cfg.frame_v()),
    };
    let Some(pr) = prompt else { return (inner, None) };
    let rows = pr.rows(inner.height);
    let list_h = inner.height - rows;
    if pr.bottom {
        (Rect { height: list_h, ..inner }, Some(Rect { y: inner.y + list_h, height: rows, ..inner }))
    } else {
        (Rect { y: inner.y + rows, height: list_h, ..inner }, Some(Rect { height: rows, ..inner }))
    }
}

/// Lua 창이 원하는 크기 (배치의 `"content"`): 세로면 줄 수(+ 글 받는 줄), 가로면 가장 넓은 줄. 테두리·여백 포함
pub(crate) fn panel_content(p: &crate::panel::Panels, w: crate::wins::WinName, dir: crate::layout::Dir) -> u16 {
    let Some(x) = p.win(w) else { return 0 };
    let lines = p.lines_of(x);
    let n = match dir {
        crate::layout::Dir::Col => lines.len() + x.prompt.as_ref().map(|pr| if pr.multiline { pr.input.text().split('\n').count() } else { 1 }).unwrap_or(0) + x.cfg.frame_v() as usize,
        crate::layout::Dir::Row => {
            let widest = lines.iter().map(|l| str_width(&l.text())).max().unwrap_or(0);
            let prompt = x.prompt.as_ref().map(|pr| pr.prefix.iter().map(|c| str_width(&c.text)).sum::<usize>() + str_width(pr.input.text()) + 1).unwrap_or(0);
            widest.max(prompt) + x.cfg.frame_h() as usize
        }
    };
    n.min(u16::MAX as usize) as u16
}

/// 떠 있는 Lua 창의 자리: 기준(화면·터미널 커서·이름 붙은 창)과 크기(칸·%·줄 수)와 닻
pub(crate) fn float_rect(x: &crate::panel::PWin, lines: usize, screen: Rect, cursor: Option<Position>, win_rect: &dyn Fn(crate::wins::WinName) -> Option<Rect>) -> Option<Rect> {
    use crate::panel::{Anchor, Dim, Relative};
    let fl = x.cfg.float.as_ref()?;
    if screen.area() == 0 {
        return None;
    }
    let base = match fl.relative {
        Relative::Screen => screen,
        Relative::Cursor => x.cursor_anchor.map(|(cx, cy)| Rect::new(cx, cy, 1, 1)).or(cursor.map(|c| Rect::new(c.x, c.y, 1, 1))).unwrap_or(screen),
        Relative::Win(n) => win_rect(n).unwrap_or(screen),
    };
    let pct = if matches!(fl.relative, Relative::Win(_)) { base } else { screen };
    let size = |d: Dim, whole: u16, content: u16| match d {
        Dim::Cells(n) => n,
        Dim::Pct(p) => (whole as u32 * p as u32 / 100) as u16,
        Dim::Content => content,
    };
    let prompt_rows = x.prompt.as_ref().map(|pr| if pr.multiline { pr.input.text().split('\n').count() } else { 1 }).unwrap_or(0);
    let rows = (lines + prompt_rows).min(fl.max_height.map(usize::from).unwrap_or(usize::MAX)).min(u16::MAX as usize) as u16;
    let w = size(fl.width, pct.width, pct.width / 2).clamp(1, screen.width);
    let h = size(fl.height, pct.height, rows.saturating_add(x.cfg.frame_v())).clamp(1, screen.height);
    let (col, row) = (fl.col as i64, fl.row as i64);
    let (ax, ay) = (base.x as i64 + col, base.y as i64 + row);
    let (x0, y0) = match fl.anchor {
        Anchor::NW => (ax, ay),
        Anchor::NE => (ax - w as i64, ay),
        Anchor::SW => (ax, ay - h as i64),
        Anchor::SE => (ax - w as i64, ay - h as i64),
        Anchor::Center => (base.x as i64 + (base.width as i64 - w as i64) / 2 + col, base.y as i64 + (base.height as i64 - h as i64) / 2 + row),
    };
    let x0 = x0.clamp(screen.x as i64, (screen.x + screen.width - w) as i64) as u16;
    let y0 = y0.clamp(screen.y as i64, (screen.y + screen.height - h) as i64) as u16;
    Some(Rect::new(x0, y0, w, h))
}

/// 그릴 떠 있는 Lua 창과 자리 (아래 것부터)
pub(crate) fn lua_floats(s: &UiState, screen: Rect, placed: &[crate::layout::Placed]) -> Vec<(crate::wins::WinName, Rect)> {
    let p = s.panels.borrow();
    let mut v: Vec<(i32, usize, crate::wins::WinName, Rect)> = vec![];
    for (i, x) in p.wins().iter().enumerate().filter(|(_, x)| !x.hidden) {
        let Some(fl) = x.cfg.float.as_ref() else { continue };
        let win_rect = |n: crate::wins::WinName| placed.iter().find(|q| q.name == n && q.rect.area() > 0).map(|q| q.rect).or_else(|| s.wins.rect(n));
        if let Some(r) = float_rect(x, p.lines_of(x).len(), screen, crate::hyperlink::last_cursor(), &win_rect) {
            v.push((fl.zindex, i, x.name, r));
        }
    }
    v.sort_by_key(|(z, i, _, _)| (*z, *i));
    v.into_iter().map(|(_, _, n, r)| (n, r)).collect()
}

/// 플러그인의 Lua 창 하나 (로드맵 UP-2a2, panel.rs): 틀(테두리·제목·바닥 글·여백·이름표 바꾸기), 글 받는 줄, 줄(감기·커서 줄).
/// 보이는 곳(폭·높이·맨 위 줄)을 저장소에 적는다. 포커스가 있으면 터미널 커서를 글 받는 줄(또는 플러그인이 놓은 자리)에
fn draw_lua_win(f: &mut Frame, rect: Rect, s: &mut UiState, name: crate::wins::WinName, floating: bool) {
    use crate::panel::{Border, CursorMode, TitlePos};
    use ratatui::layout::Alignment;
    use ratatui::widgets::{BorderType, Borders};
    let focused = s.focus == name;
    let panels = s.panels.clone();
    let mut pb = panels.borrow_mut();
    let Some(x) = pb.win(name) else { return };
    let cfg = x.cfg.clone();
    let wh = &cfg.winhl;
    let base = hl_named(if floating { "NormalFloat" } else { "Normal" }, wh);
    let border_style = hl_named(if floating && cfg.float.is_some() { "FloatBorder" } else if focused { "WinBorder" } else { "WinBorderNC" }, wh);
    let mut block = Panel::default().style(base).border_style(border_style).padding(Padding::new(cfg.padding[3], cfg.padding[1], cfg.padding[0], cfg.padding[2]));
    block = match &cfg.border {
        Border::None => block,
        Border::Single => block.borders(Borders::ALL).border_type(BorderType::Plain),
        Border::Rounded => block.borders(Borders::ALL).border_type(BorderType::Rounded),
        Border::Thick => block.borders(Borders::ALL).border_type(BorderType::Thick),
        Border::Custom(c) => block.borders(Borders::ALL).border_set(ratatui::symbols::border::Set {
            top_left: c[0],
            horizontal_top: c[1],
            top_right: c[2],
            vertical_right: c[3],
            bottom_right: c[4],
            horizontal_bottom: c[5],
            bottom_left: c[6],
            vertical_left: c[7],
        }),
    };
    let align = |p: TitlePos| match p {
        TitlePos::Left => Alignment::Left,
        TitlePos::Center => Alignment::Center,
        TitlePos::Right => Alignment::Right,
    };
    if cfg.border != Border::None {
        if !cfg.title.is_empty() {
            block = block.title(Line::from(chunk_spans(&cfg.title, wh, border_style)).alignment(align(cfg.title_pos)));
        }
        if !cfg.footer.is_empty() {
            block = block.title_bottom(Line::from(chunk_spans(&cfg.footer, wh, border_style)).alignment(align(cfg.footer_pos)));
        }
    }
    let (list, prompt_rect) = panel_inner(&cfg, x.prompt.as_ref(), rect);
    let total = pb.lines_of(x).len();
    let width = list.width as usize;
    let height = list.height as usize;
    let cursor_line = (cfg.cursor != CursorMode::None).then_some(x.cursor);
    let prompt_view = x.prompt.as_ref().map(|pr| (chunk_spans(&pr.prefix, wh, Style::new()), pr.input.text().to_string(), pr.input.cursor()));
    let term_cursor = x.term_cursor;
    // 보이는 곳: 엔진 커서면 커서 줄이 보이게(scrolloff), 아니면 플러그인이 정한 맨 위 줄을 줄 수 안으로.
    // 먼저 정해서 보이는 줄만 조각으로 바꾼다 (세션 트리처럼 줄이 많은 창이 프레임마다 모든 줄을 바꾸지 않게, 로드맵 UP-3)
    let x = pb.win_mut(name).expect("위에서 찾은 창");
    x.view.width = width;
    x.view.height = height;
    if cfg.cursor == CursorMode::Engine {
        crate::panel::follow_cursor(x);
    }
    x.view.top = x.view.top.min(if cfg.wrap { total.saturating_sub(1) } else { total.saturating_sub(height) });
    let top = x.view.top;
    let x = pb.win(name).expect("위에서 찾은 창");
    let lines = pb.lines_of(x);
    // 맨 위 줄부터 화면 줄로 (감으면 한 줄이 여럿). 조각마다 번호를 달고 간다 (누른 조각, 링크 칸)
    let mut visible: Vec<(usize, Vec<(Span<'static>, usize)>)> = vec![];
    for (i, l) in lines.iter().enumerate().skip(top) {
        if visible.len() >= height {
            break;
        }
        let spans = chunk_spans_idx(&l.chunks, wh, Style::new(), &mut None);
        let rs = if cfg.wrap { wrap_spans(spans, width) } else { vec![spans] };
        visible.extend(rs.into_iter().map(|r| (i, r)).take(height - visible.len()));
    }
    // 도는 글(anim)은 화면에 보이는 줄의 것만 깨운다 (가장 이른 다음 칸 때)
    let due = visible.iter().filter_map(|(i, _)| lines[*i].chunks.iter().filter_map(|c| c.anim.as_ref()).map(|a| crate::icons::tick_deadline(a.ms)).min()).min();
    // 보이는 줄의 링크가 있는 조각 (줄, 조각 번호) → 주소
    let links: Vec<((usize, usize), String)> = visible
        .iter()
        .map(|(i, _)| *i)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .flat_map(|i| lines[i].chunks.iter().enumerate().filter_map(move |(ci, c)| c.link.clone().map(|u| ((i, ci), u))))
        .collect();
    drop(pb);
    let cl = hl_named("CursorLine", wh);
    // 마우스가 누를 조각의 자리 (화면 줄마다), 링크 칸
    let mut link_spans: Vec<(u16, u16, u16, String, String)> = vec![];
    for (k, (i, spans)) in visible.iter().enumerate() {
        let y = list.y + k as u16;
        let mut x = list.x;
        let mut chunks = vec![];
        for (sp, ci) in spans {
            let w = (str_width(&sp.content) as u16).min((list.x + list.width).saturating_sub(x));
            chunks.push((x, x + w, *ci));
            if let Some((_, url)) = links.iter().find(|(at, _)| *at == (*i, *ci)) {
                link_spans.push((y, x, x + w, format!("lua.{}.{i}.{ci}", name.name()), url.clone()));
            }
            x += w;
        }
        s.click_rows.push(crate::panel::ClickRow { win: name, y, x: list.x, line: *i, chunks });
    }
    if let Some(d) = due {
        s.anim_due = Some(s.anim_due.map_or(d, |x| x.min(d)));
    }
    let shown: Vec<Line> = visible
        .into_iter()
        .map(|(i, spans)| {
            let mut spans: Vec<Span> = spans.into_iter().map(|(sp, _)| sp).collect();
            if cfg.cursorline && cursor_line == Some(i) {
                // 줄 끝까지 칠한다 (Paragraph는 줄 꾸밈을 글자에만 칠한다)
                let used: usize = spans.iter().map(|sp| str_width(&sp.content)).sum();
                if used < width {
                    spans.push(Span::raw(" ".repeat(width - used)));
                }
                Line::from(spans).style(cl)
            } else {
                Line::from(spans)
            }
        })
        .collect();
    f.render_widget(block, rect);
    f.render_widget(Paragraph::new(shown), list);
    // 조각의 링크 (OSC 8, 대화 창 링크와 같은 길: 그 뒤 떠 있는 창이 덮은 칸은 publish_links가 뺀다)
    for (y, a, b, id, url) in link_spans {
        let key = std::sync::Arc::new(crate::hyperlink::LinkKey::new(&id, &url));
        for x in a..b {
            if let Some(cell) = f.buffer_mut().cell((x, y)) {
                s.link_cells.push(((x, y), key.clone(), cell.clone()));
            }
        }
    }
    let mut cursor_at = None;
    if let (Some((mut prefix, text, cur)), Some(pr)) = (prompt_view, prompt_rect) {
        let pw: usize = prefix.iter().map(|sp| str_width(&sp.content)).sum();
        // 한 줄이 넘치면 커서가 보이게 앞을 자른다
        let room = (pr.width as usize).saturating_sub(pw + 1);
        let before = &text[..cur.min(text.len())];
        let (shown_text, cx) = if pr.height <= 1 {
            let line_before = before.rsplit('\n').next().unwrap_or("");
            let mut start = line_before;
            while str_width(start) > room && !start.is_empty() {
                let mut it = start.chars();
                it.next();
                start = it.as_str();
            }
            let off = before.len() - start.len();
            (text[off..].replace('\n', " "), str_width(start))
        } else {
            (text.clone(), str_width(before.rsplit('\n').next().unwrap_or("")))
        };
        let mut plines: Vec<Line> = vec![];
        for (k, l) in shown_text.split('\n').enumerate() {
            let mut spans = if k == 0 { std::mem::take(&mut prefix) } else { vec![Span::raw(" ".repeat(pw))] };
            spans.push(Span::raw(clean(l)));
            plines.push(Line::from(spans));
        }
        f.render_widget(Paragraph::new(plines), pr);
        let crow = before.matches('\n').count().min(pr.height.saturating_sub(1) as usize) as u16;
        cursor_at = Some(Position::new((pr.x as usize + pw + cx).min((pr.x + pr.width).saturating_sub(1) as usize) as u16, pr.y + crow));
    }
    if let Some((r, c)) = term_cursor {
        cursor_at = Some(Position::new(list.x.saturating_add(c).min((list.x + list.width).saturating_sub(1)), list.y.saturating_add(r).min((list.y + list.height).saturating_sub(1))));
    }
    if focused {
        if let Some(c) = cursor_at {
            f.set_cursor_position(c);
        }
    }
}

/// 처음 실행 창 (7-1a, setup.rs, ADR-0024): 셋을 manual → auto → bypass로 한 줄씩, bypass 아래에 Claude Code 경고 원문.
/// 고른 줄은 ❯ (처음에는 없다), 지금 답은 `(지금)`. 설정 파일 값이 있으면 맨 위에 그것이 이긴다고 알린다.
/// 낮은 화면이면 안내 글·빈 줄·"나중에 바꾸기"를 빼고, 그래도 셋과 경고가 다 들어가지 않으면 까닭만 보이고 고르지 못하게 한다
fn draw_setup(f: &mut Frame, area: Rect, s: &mut UiState) {
    use crate::keymap::Action;
    let Some(info) = &s.setup.info else { return };
    let w = area.width.saturating_sub(4).clamp(24, 88).min(area.width);
    let inner_w = w.saturating_sub(4).max(1) as usize;
    let bold = Style::new().add_modifier(Modifier::BOLD);
    // 늘 보일 것: 제목, 읽지 못한 것·설정 파일이 이긴다는 것, 셋과 경고, 키 안내
    let title = styled_lines(&t!("view.setup_question", agent = info.agent), inner_w, bold);
    let intro = styled_lines(&t!("view.setup_intro", agent = info.agent), inner_w, dim());
    let mut notes: Vec<Line> = vec![];
    for e in &info.errors {
        notes.extend(styled_lines(e, inner_w, hl(Hl::Warn)));
    }
    if let Some(v) = &info.config_value {
        notes.extend(styled_lines(&t!("view.setup_config_wins", value = v, agent = info.agent), inner_w, hl(Hl::Warn)));
    }
    let mut rows: Vec<Line> = vec![];
    for (i, c) in info.choices.iter().enumerate() {
        let selected = s.setup.cursor == Some(i);
        let mark = if selected { "❯ " } else { "  " };
        let now = if info.answer.as_deref() == Some(c.choice.as_str()) { t!("view.current_tag") } else { "".into() };
        let head = format!("{mark}{}. ", i + 1);
        let text = format!("{}{now}  {}", c.choice, c.description);
        rows.extend(prefixed(&head, &text, inner_w, ask_style(selected), ask_style(selected)));
        if let Some(wn) = &c.agent_warning {
            let pad = " ".repeat(str_width(&head));
            rows.extend(prefixed(&pad, &wn.title, inner_w, Style::new(), hl(Hl::Warn).add_modifier(Modifier::BOLD)));
            for l in &wn.lines {
                rows.extend(prefixed(&pad, l, inner_w, Style::new(), hl(Hl::Warn)));
            }
            if let Some(u) = &wn.url {
                rows.extend(prefixed(&pad, u, inner_w, Style::new(), dim()));
            }
            rows.extend(prefixed(&pad, &t!("view.setup_copied_from", source = wn.source), inner_w, Style::new(), dim()));
        }
    }
    let key = s.key_name(Action::SetupPermission).map(|k| format!("{k} · ")).unwrap_or_default();
    let later = styled_lines(&t!("view.setup_later", key = key), inner_w, dim());
    let hint = styled_lines(&t!("view.setup_hint"), inner_w, hl(Hl::AskHint));
    let avail = area.height.saturating_sub(2) as usize;
    let blank = || vec![Line::raw("")];
    let full: Vec<Line> = [title.clone(), intro, notes.clone(), blank(), rows.clone(), blank(), later, hint.clone()].concat();
    let compact: Vec<Line> = [title, notes, rows, hint].concat();
    let body = if full.len() <= avail {
        s.setup.too_small = false;
        full
    } else if compact.len() <= avail {
        s.setup.too_small = false;
        compact
    } else {
        s.setup.too_small = true;
        let mut v = styled_lines(&t!("view.setup_too_small", n = compact.len() + 2), inner_w, hl(Hl::Warn));
        v.extend(styled_lines(&t!("view.setup_too_small_hint"), inner_w, hl(Hl::AskHint)));
        v.truncate(avail.max(1));
        v
    };
    let h = (body.len() as u16 + 2).min(area.height);
    let rect = Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h };
    clear_rect(f, area, rect);
    let panel = Panel::bordered().title(t!("view.setup_title").into_owned()).border_style(hl(Hl::AskBorder).add_modifier(Modifier::BOLD)).padding(Padding::horizontal(1));
    f.render_widget(Paragraph::new(body).block(panel), rect);
}

/// 맥락 보드 (board.rs): 칸 제목(▾ 결정 3) 넷과 항목(머리표, 글은 감싼다, 오른쪽에 턴 #n, 아래에 자세히 3줄까지).
/// 끝난 항목은 흐리게, 자세히는 접는다. 커서 줄은 ❯
fn draw_board(f: &mut Frame, area: Rect, s: &mut UiState) {
    use crate::keymap::Action;
    use porchr_proto::BoardKind;
    let focused = s.focus == WinName::BOARD;
    let h = area.height.saturating_sub(2) as usize;
    let w = area.width.saturating_sub(2) as usize;
    let border = if focused { hl(Hl::WinBorder) } else { hl(Hl::WinBorderNC) };
    let Some(board) = s.board.clone() else {
        let msg = s.board_err.clone().unwrap_or_else(|| t!("view.board_loading").into_owned());
        let lines: Vec<Line> = wrap(&msg, w.saturating_sub(2).max(4)).into_iter().map(|l| Line::styled(format!(" {l}"), dim())).collect();
        f.render_widget(Paragraph::new(lines).block(Panel::bordered().title(t!("view.board_title").into_owned()).border_style(border)), area);
        return;
    };
    let rows = s.board_pane.rows(&board);
    let cursor = s.board_pane.cursor_index(&rows);
    // 화면 줄과 그 줄이 든 보드 줄 (usize::MAX는 안내)
    let mut out: Vec<(Line<'static>, usize)> = vec![];
    for (ri, row) in rows.iter().enumerate() {
        let here = ri == cursor;
        let mark = Span::styled(if here { "❯" } else { " " }, if focused { hl(Hl::BoardCursor) } else { dim() });
        let strong = |st: Style| if here && focused { st.add_modifier(Modifier::BOLD) } else { st };
        let Some(item) = row.item else {
            let arrow = if row.collapsed { "▸ " } else { "▾ " };
            // 할 일은 끝난 수/모두, 정할 것은 정해진 것이 있을 때만
            let count = match row.kind {
                BoardKind::Todo => format!(" {}/{}", row.done, row.count),
                BoardKind::Question if row.done > 0 => format!(" {}/{}", row.done, row.count),
                _ => format!(" {}", row.count),
            };
            let style = if row.count > 0 { hl(Hl::BoardSection) } else { dim() };
            let title = row.section.as_ref().map(|s| s.title.clone()).unwrap_or_else(|| row.kind.title(porchr_client::lang::current()).to_string());
            let room = w.saturating_sub(3 + str_width(&count)).max(4);
            out.push((Line::from(vec![mark, Span::styled(arrow, dim()), Span::styled(truncate(&title, room), strong(style)), Span::styled(count, dim())]), ri));
            continue;
        };
        let (icon, icon_hl) = match (item.done, &row.kind) {
            (true, _) => (Icon::BoardDone, Hl::BoardDone),
            (_, BoardKind::Decision) => (Icon::BoardDecision, Hl::BoardDecision),
            (_, BoardKind::Question) => (Icon::BoardQuestion, Hl::BoardQuestion),
            (_, BoardKind::Todo) => (Icon::BoardTodo, Hl::BoardTodo),
            (_, BoardKind::Custom(_)) => (Icon::BoardCustom, Hl::BoardCustom),
            _ => (Icon::BoardNote, Hl::BoardNote),
        };
        let text_style = strong(if item.done { hl(Hl::BoardDone) } else { Style::new() });
        // 원래 메시지의 턴 (#4). 첫 질문 앞이거나 아직 받지 않은 이벤트면 없다
        let turn = item.seq.and_then(|q| s.transcript.item_at_seq(q)).map(|i| s.transcript.turn_of(i)).filter(|n| *n > 0).map(|n| format!("#{n}"));
        let turn_w = turn.as_ref().map(|t| str_width(t) + 1).unwrap_or(0);
        let room = w.saturating_sub(4 + turn_w).max(4);
        for (k, l) in wrap(&item.text, room).into_iter().enumerate() {
            let mut spans = if k == 0 {
                vec![mark.clone(), Span::raw(" "), Span::styled(icons::get(icon), hl(icon_hl)), Span::raw(" ")]
            } else {
                vec![Span::raw("    ")]
            };
            let lw = str_width(&l);
            spans.push(Span::styled(l, text_style));
            if let (0, Some(t)) = (k, &turn) {
                spans.push(Span::raw(" ".repeat(w.saturating_sub(4 + lw + str_width(t)))));
                spans.push(Span::styled(t.clone(), hl(Hl::BoardTurn)));
            }
            out.push((Line::from(spans), ri));
        }
        if let Some(d) = item.detail.as_deref().filter(|_| !item.done) {
            let mut lines: Vec<String> = d.lines().flat_map(|l| wrap(l, w.saturating_sub(4).max(4))).collect();
            if lines.len() > 3 {
                lines.truncate(3);
                if let Some(l) = lines.last_mut() {
                    *l = truncate(&format!("{l}…"), w.saturating_sub(4));
                }
            }
            for l in lines {
                out.push((Line::from(vec![Span::raw("    "), Span::styled(l, hl(Hl::BoardDetail))]), ri));
            }
        }
    }
    if board.items.is_empty() {
        let add = s.key_name(Action::BoardAdd).map(|k| t!("view.board_add_key", key = k).into_owned()).unwrap_or_default();
        out.push((Line::raw(""), usize::MAX));
        for l in wrap(&t!("view.board_empty", add = add), w.saturating_sub(2).max(4)) {
            out.push((Line::styled(format!(" {l}"), dim()), usize::MAX));
        }
    }
    // 커서 줄(감긴 줄과 자세히까지)이 보이게 넘긴다
    let first = out.iter().position(|(_, r)| *r == cursor).unwrap_or(0);
    let last = out.iter().rposition(|(_, r)| *r == cursor).unwrap_or(first);
    let mut top = s.wins.view(crate::wins::WinName::BOARD).top.min(out.len().saturating_sub(h));
    if first < top {
        top = first;
    } else if h > 0 && last >= top + h {
        top = (last + 1 - h).min(first);
    }
    *s.wins.view_mut(crate::wins::WinName::BOARD) = crate::wins::WinView { width: w, height: h, top };
    s.board_pane.lines = out.iter().map(|(_, r)| *r).collect();
    let lines: Vec<Line> = out.into_iter().skip(top).take(h).map(|(l, _)| l).collect();
    let title = t!("view.board_title_count", n = board.items.len()).into_owned();
    f.render_widget(Paragraph::new(lines).block(Panel::bordered().title(title).border_style(border)), area);
}

/// 세션 이름 바꾸기 창 (로드맵 U-a, session_edit.rs): 한 줄 입력, 아래 테두리에 안내. 넘치면 커서가 보이게 앞을 잘라 그린다
/// (넓은 글자 가운데에서 자르지 않고, 뒤는 칸 끝에서 그냥 끊는다: 검토 R3)
fn draw_rename(f: &mut Frame, area: Rect, s: &UiState) {
    let Some(e) = &s.rename else { return };
    let w = area.width.saturating_sub(4).clamp(24, 72).min(area.width);
    let inner_w = (w.saturating_sub(4) as usize).max(2);
    let text = e.input.text();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let ci = chars.iter().position(|(b, _)| *b >= e.input.cursor()).unwrap_or(chars.len());
    let cw = |c: &char| str_width(&c.to_string());
    let mut start = 0;
    while start < ci && chars[start..ci].iter().map(|(_, c)| cw(c)).sum::<usize>() > inner_w.saturating_sub(1) {
        start += 1;
    }
    let mut shown = String::new();
    let mut used = 0;
    for (_, c) in &chars[start..] {
        if used + cw(c) > inner_w {
            break;
        }
        used += cw(c);
        shown.push(*c);
    }
    let cursor_x: usize = chars[start..ci].iter().map(|(_, c)| cw(c)).sum();
    let h = 3;
    let rect = Rect { x: area.x + area.width.saturating_sub(w) / 2, y: area.y + area.height.saturating_sub(h) / 3, width: w, height: h };
    clear_rect(f, area, rect);
    let hint = truncate(&t!("session_edit.rename_hint"), w.saturating_sub(2) as usize);
    let panel = Panel::bordered()
        .title(t!("session_edit.rename_title", id = crate::sessions::short(&e.session_id)).into_owned())
        .title_bottom(Line::styled(hint, hl(Hl::FloatHint)))
        .border_style(hl(Hl::FloatBorder).add_modifier(Modifier::BOLD))
        .padding(Padding::horizontal(1));
    f.render_widget(Paragraph::new(Line::raw(shown)).block(panel), rect);
    let x = rect.x + 2 + cursor_x as u16;
    f.set_cursor_position(Position::new(x.min(rect.x + w.saturating_sub(2)), rect.y + 1));
}

/// 보드 더하기·고치기 창 (가운데 위쪽). 첫 줄이 글, 다음 줄부터 자세히(흐리게). 터미널 커서도 여기 (한글 조합 글자가 여기에 그려진다)
fn draw_board_edit(f: &mut Frame, area: Rect, s: &UiState) {
    let Some(e) = &s.board_edit else { return };
    let w = area.width.saturating_sub(4).clamp(24, 72).min(area.width);
    let inner_w = (w.saturating_sub(4) as usize).max(2);
    let (lines, (crow, ccol)) = e.input.layout(inner_w);
    // 첫 글 줄이 화면 몇 줄인가 (그 아래는 자세히)
    let head_rows = {
        let mut t = crate::input::TextInput::default();
        t.set_text(e.input.text().split('\n').next().unwrap_or(""));
        t.layout(inner_w).0.len().max(1)
    };
    let max_rows = (area.height as usize).saturating_sub(6).clamp(1, 10);
    let rows = lines.len().clamp(1, max_rows);
    let top = (crow + 1).saturating_sub(rows);
    let h = rows as u16 + 2;
    let rect = Rect { x: area.x + area.width.saturating_sub(w) / 2, y: area.y + area.height.saturating_sub(h) / 3, width: w, height: h };
    clear_rect(f, area, rect);
    let title = match &e.target {
        crate::board::EditTarget::Add { .. } => t!("view.board_edit_add", section = e.kind.title(porchr_client::lang::current())).into_owned(),
        crate::board::EditTarget::Edit { id, .. } => t!("view.board_edit_edit", id = id, section = e.kind.title(porchr_client::lang::current())).into_owned(),
        crate::board::EditTarget::SectionAdd => t!("view.board_edit_section_add").into_owned(),
        crate::board::EditTarget::SectionEdit { name, .. } => t!("view.board_edit_section_edit", name = name).into_owned(),
    };
    let hint = match e.target.is_section() {
        true => t!("view.board_edit_hint_section"),
        false => t!("view.board_edit_hint"),
    };
    let hint = truncate(&hint, w.saturating_sub(2) as usize);
    let text: Vec<Line> = lines
        .into_iter()
        .enumerate()
        .skip(top)
        .take(rows)
        .map(|(i, l)| if i < head_rows { Line::raw(l) } else { Line::styled(l, hl(Hl::BoardDetail)) })
        .collect();
    let panel = Panel::bordered()
        .title(title)
        .title_bottom(Line::styled(hint, hl(Hl::FloatHint)))
        .border_style(hl(Hl::FloatBorder).add_modifier(Modifier::BOLD))
        .padding(Padding::horizontal(1));
    f.render_widget(Paragraph::new(text).block(panel), rect);
    let x = rect.x + 2 + (ccol as u16).min(inner_w as u16);
    f.set_cursor_position(Position::new(x.min(rect.x + w.saturating_sub(2)), rect.y + 1 + (crow - top) as u16));
}

/// 확인 창 (가운데)
fn draw_confirm(f: &mut Frame, area: Rect, s: &UiState) {
    let Some(c) = &s.confirm else { return };
    let w = area.width.saturating_sub(4).clamp(20, 64);
    let inner_w = w.saturating_sub(4) as usize;
    // 설명 줄은 접는다 (자르면 영어에서 휴지통 자리가 통째로 안 보였다, 검토 R7)
    let mut lines: Vec<Line> = c.lines.iter().flat_map(|l| wrap(l, inner_w)).map(Line::raw).collect();
    lines.push(Line::raw(""));
    let hint = match (&c.hint, c.alt.is_some()) {
        (Some(h), _) => h.into(),
        (None, true) => t!("view.confirm_hint_subs"),
        (None, false) => t!("view.confirm_hint"),
    };
    lines.push(Line::styled(truncate(&hint, inner_w), hl(Hl::FloatHint)));
    let h = (lines.len() as u16 + 2).min(area.height);
    let rect = Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h };
    clear_rect(f, area, rect);
    let panel = Panel::bordered()
        .title(c.title.clone())
        .border_style(hl(Hl::ConfirmBorder))
        .padding(Padding::horizontal(1));
    f.render_widget(Paragraph::new(lines).block(panel), rect);
}

/// 왼쪽 끝을 잘라 폭에 맞춘다 (긴 폴더 경로는 뒤쪽이 중요하다)
fn truncate_left(s: &str, width: usize) -> String {
    if str_width(s) <= width {
        return s.to_string();
    }
    let mut out: Vec<char> = vec![];
    let mut w = 1; // "…"
    for ch in s.chars().rev() {
        let cw = str_width(&ch.to_string());
        if w + cw > width {
            break;
        }
        w += cw;
        out.push(ch);
    }
    out.reverse();
    format!("…{}", out.into_iter().collect::<String>())
}

/// 트리 폭: 보통은 `tree_width` 옵션, `tree.toggle_width`로 넓히면 보이는 줄 중 가장 긴 것을 자르지 않는 폭
/// (화면 폭의 60%까지, 옵션 폭보다 좁아지지 않는다)
pub fn tree_width(s: &UiState, screen: u16) -> u16 {
    if !s.tree.wide {
        return s.tree.width;
    }
    let need = s.tree.rows(&s.sessions).iter().map(tree_row_width).max().unwrap_or(0) + 2;
    let cap = (screen as usize * 60 / 100).max(s.tree.width as usize);
    need.clamp(s.tree.width as usize, cap) as u16
}

/// 트리 한 줄을 자르지 않고 그릴 폭 (`draw_tree`와 같은 조각, 테두리 빼고)
fn tree_row_width(row: &crate::tree::Row) -> usize {
    let wait = |n: usize| if row.collapsed && n > 0 { 1 + str_width(icons::get(Icon::SessionWaiting)) + n.to_string().len() } else { 0 };
    let count = |n: usize| if row.collapsed || row.session.is_none() { 3 + n.to_string().len() } else { 0 };
    match row.session {
        None => {
            let folder = match icons::get(if row.collapsed { Icon::FolderClosed } else { Icon::FolderOpen }) {
                "" => 0,
                g => str_width(g) + 1,
            };
            2 + 2 + folder + str_width(&home_short(row.cwd)) + count(row.count) + wait(row.waiting)
        }
        Some(i) => {
            let lead = if row.parent.is_some() { 4 } else { 2 };
            let step = i.flow_step.map(|n| 1 + str_width(&crate::flow_state::step_badge(n, i.flow_step_name.as_deref().unwrap_or("")))).unwrap_or(0);
            let rel = row
                .parent
                .and_then(|_| std::path::Path::new(&i.cwd).strip_prefix(row.cwd).ok())
                .map(|p| p.display().to_string())
                .filter(|p| !p.is_empty())
                .map(|p| 3 + str_width(&p))
                .unwrap_or(0);
            let mail = if i.queued_messages > 0 { 1 + str_width(icons::get(Icon::Mail)) + i.queued_messages.to_string().len() } else { 0 };
            2 + lead + 3 + str_width(&crate::sessions::label_with_icon(i)) + step + rel + count(row.count) + wait(row.waiting) + mail
        }
    }
}

/// 세션 트리: 폴더 줄과 세션 줄 (tree.rs). 커서 줄은 ❯, 고른 줄은 ●
fn draw_tree(f: &mut Frame, area: Rect, s: &mut UiState) {
    use crate::keymap::Action;
    let focused = s.focus == WinName::TREE;
    let rows = s.tree.rows(&s.sessions);
    let cursor = s.tree.cursor_index(&rows);
    let h = area.height.saturating_sub(2) as usize;
    let w = area.width.saturating_sub(2) as usize;
    // 커서 줄이 보이게 넘긴다
    let mut top = s.wins.view(crate::wins::WinName::TREE).top.min(rows.len().saturating_sub(h));
    if cursor < top {
        top = cursor;
    } else if h > 0 && cursor >= top + h {
        top = cursor + 1 - h;
    }
    let select = s.tree.select_status(&s.sessions);
    let mut lines: Vec<Line> = vec![];
    if rows.is_empty() {
        lines.push(Line::styled(format!("  {}", t!("view.tree_empty")), dim()));
    }
    for (i, row) in rows.iter().enumerate().skip(top).take(h) {
        let here = i == cursor;
        let picked = s.tree.is_selected(&rows, i);
        let mut spans = vec![
            Span::styled(if here { "❯" } else { " " }, if focused { hl(Hl::TreeCursor) } else { dim() }),
            Span::styled(if picked { icons::get(Icon::Picked) } else { " " }, hl(Hl::TreePicked).add_modifier(Modifier::BOLD)),
        ];
        let strong = |st: Style| if here && focused { st.add_modifier(Modifier::BOLD) } else { st };
        match row.session {
            None => {
                let arrow = if row.collapsed { "▸ " } else { "▾ " };
                // nerd 아이콘이면 화살표 뒤에 폴더 아이콘 (neo-tree와 같다)
                let folder = match icons::get(if row.collapsed { Icon::FolderClosed } else { Icon::FolderOpen }) {
                    "" => String::new(),
                    g => format!("{g} "),
                };
                let count = format!(" ({})", row.count);
                let wait = if row.collapsed && row.waiting > 0 { format!(" {}{}", icons::get(Icon::SessionWaiting), row.waiting) } else { String::new() };
                let room = w.saturating_sub(2 + 2 + str_width(&folder) + str_width(&count) + str_width(&wait)).max(4);
                spans.push(Span::styled(arrow, dim()));
                spans.push(Span::styled(folder, hl(Hl::TreeFolder)));
                spans.push(Span::styled(truncate_left(&home_short(row.cwd), room), strong(hl(Hl::TreeFolder))));
                spans.push(Span::styled(count, dim()));
                spans.push(Span::styled(wait, hl(Hl::StateWaiting).add_modifier(Modifier::BOLD)));
            }
            Some(i) => {
                let (mark, mark_style) = state_mark(i);
                let current = i.session_id == s.session_id;
                let name_style = if picked {
                    hl(Hl::TreePicked)
                } else if current {
                    hl(Hl::TreeCurrent)
                } else {
                    Style::new()
                };
                // main·sub (ADR-0018): sub가 있는 main은 접기 표시(폴더 줄과 같은 자리), sub는 한 칸 더 들여서.
                // sub의 폴더가 main의 폴더와 다르면 그 상대 경로를 흐리게. 접힌 main에는 sub 수와 안쪽까지 합한 답 대기 수
                let lead = match (row.parent, row.is_block(), row.collapsed) {
                    (Some(_), _, _) => "    ",
                    (None, true, true) => "▸ ",
                    (None, true, false) => "▾ ",
                    _ => "  ",
                };
                let count = if row.collapsed { format!(" ({})", row.count) } else { String::new() };
                let wait = if row.collapsed && row.waiting > 0 { format!(" {}{}", icons::get(Icon::SessionWaiting), row.waiting) } else { String::new() };
                // 우편함에 전하기를 기다리는 글 수 (턴이 끝나면 전한다, 로드맵 P4-2b)
                let mail = if i.queued_messages > 0 { format!(" {}{}", icons::get(Icon::Mail), i.queued_messages) } else { String::new() };
                let avail = w.saturating_sub(2 + str_width(lead) + 3 + str_width(&count) + str_width(&mail) + str_width(&wait));
                // 흐름의 단계 (로드맵 P4-3b, ADR-0036 결정 7): 이름 뒤에 `② 분석`. 좁으면 이름 몫(TREE_NAME_MIN칸까지)을 남기고 단계 이름을 줄인다
                let step = i.flow_step.map(|n| format!(" {}", crate::flow_state::step_badge(n, i.flow_step_name.as_deref().unwrap_or("")))).unwrap_or_default();
                let step = truncate(&step, avail.saturating_sub(str_width(&crate::sessions::label_with_icon(i)).min(TREE_NAME_MIN)).max(3));
                let avail = avail.saturating_sub(str_width(&step));
                // 상대 경로는 이름 몫(TREE_NAME_MIN칸)을 남기고 남는 칸에, 넘치면 앞을 자른다 (검토 R5). 6칸도 없으면 뺀다
                let rel_room = avail.saturating_sub(TREE_NAME_MIN);
                let rel = row
                    .parent
                    .and_then(|_| std::path::Path::new(&i.cwd).strip_prefix(row.cwd).ok())
                    .map(|p| p.display().to_string())
                    .filter(|p| !p.is_empty() && rel_room >= 6)
                    .map(|p| format!(" · {}", truncate_left(&p, rel_room - 3)))
                    .unwrap_or_default();
                let tail = format!("{rel}{count}");
                let room = avail.saturating_sub(str_width(&rel)).max(4);
                spans.push(Span::styled(lead, dim()));
                spans.push(Span::styled(format!("{mark:<3}"), mark_style));
                // 이름 앞 출처 아이콘 (⑂ fork, ⤷ 이어받기, porchr#10)
                spans.push(Span::styled(truncate(&crate::sessions::label_with_icon(i), room), strong(name_style)));
                spans.push(Span::styled(step, hl(Hl::Info)));
                spans.push(Span::styled(tail, dim()));
                // 좁으면 뒤가 잘린다: 답 대기 수를 먼저 (검토 R6)
                spans.push(Span::styled(wait, hl(Hl::StateWaiting).add_modifier(Modifier::BOLD)));
                spans.push(Span::styled(mail, hl(Hl::Info)));
            }
        }
        // 커서 줄 바탕 (포커스가 있을 때): 줄 끝까지 칠한다
        if here && focused {
            let used: usize = spans.iter().map(|sp| str_width(&sp.content)).sum();
            if used < w {
                spans.push(Span::raw(" ".repeat(w - used)));
            }
            lines.push(Line::from(spans).style(hl(Hl::TreeCursorLine)));
        } else {
            lines.push(Line::from(spans));
        }
    }
    let (title, border) = match select {
        Some((n, _)) => (t!("view.tree_selecting", n = n).into_owned(), hl(Hl::TreePicked).add_modifier(Modifier::BOLD)),
        None => (tree_title(s, w), if focused { hl(Hl::WinBorder) } else { hl(Hl::WinBorderNC) }),
    };
    let mut panel = Panel::bordered().title(title).border_style(border);
    if select.is_some() {
        // 고르기 중에는 쓸 키를 아래 테두리에 (지금 키맵에서 찾는다)
        let hint: Vec<String> = [(Action::TreeOpen, t!("view.tree_hint_pick")), (Action::TreeDelete, t!("view.tree_hint_delete")), (Action::TreeCancel, t!("view.tree_hint_cancel"))]
            .iter()
            .filter_map(|(a, v)| s.key_name(*a).map(|k| format!("{k} {v}")))
            .collect();
        if !hint.is_empty() {
            panel = panel.title_bottom(Line::styled(truncate(&format!(" {} ", hint.join(" · ")), w), hl(Hl::TreePicked)));
        }
    }
    *s.wins.view_mut(crate::wins::WinName::TREE) = crate::wins::WinView { width: w, height: h, top };
    f.render_widget(Paragraph::new(lines).block(panel), area);
}

/// 트리 sub 줄에서 상대 경로가 넘칠 때 세션 이름에 남기는 칸
const TREE_NAME_MIN: usize = 10;

/// 트리 제목: 진입 경로 아래만 보는데 숨은 세션이 있으면 `~/경로 아래 보이는 수/모든 수` (세션 찾기 창의 범위 제목과 같은 말),
/// 모든 세션 보기면 `모든 세션 n개`. 숨은 것이 없거나 진입 경로를 모르면 전처럼 `세션 n개`
fn tree_title(s: &UiState, w: usize) -> String {
    let (shown, all) = s.tree.counts(&s.sessions);
    if s.tree.main_only_shown(&s.sessions) {
        return t!("view.tree_title_main", shown = shown, all = all).into_owned();
    }
    match &s.tree.root {
        Some(root) if s.tree.under_root() && shown < all => {
            // 경로 말고 나머지 글의 폭을 빼고 남는 칸에 경로 (언어마다 경로 자리가 다르다)
            let rest = t!("view.tree_title_under", path = "", shown = shown, all = all);
            let path = truncate_left(&home_short(root), w.saturating_sub(str_width(&rest)).max(4));
            t!("view.tree_title_under", path = path, shown = shown, all = all).into_owned()
        }
        Some(_) if !s.tree.under_root() => t!("view.tree_title_all", n = all).into_owned(),
        _ => t!("view.tree_title", n = all).into_owned(),
    }
}

/// 에이전트 줄: 턴 진행(생각 중·경과·도는 도구·멈추기 키), 답 대기, 다른 세션 답 대기, 깐 porchr와 도는 코어의 버전 차이,
/// MCP 연결 중(턴 동안만).
/// 입력창이 숨었으면 맨 앞에 모드. 보여 줄 것이 없으면(idle) None. 플러그인이 `porchr.agentline`으로 문구를 바꿀 수 있다
fn agent_line(s: &UiState) -> Option<Line<'static>> {
    use crate::keymap::Action;
    if let Some(over) = &s.agentline {
        return over.as_ref().map(|t| Line::from(vec![Span::raw("  "), Span::styled(t.clone(), hl(Hl::AgentBusy))]));
    }
    use crate::progress::{self as p, Doing};
    // 글은 설정 lang과 상관없이 영어 하나 (Claude Code 진행 줄 모양, progress.rs, ADR-0028 추가). 에이전트가 보낸 도구 제목은 그대로
    let detail = hl(Hl::AgentDetail);
    let mut parts: Vec<Vec<Span<'static>>> = vec![];
    let key = |a: Action, what: &str| s.key_name(a).map(|k| Span::styled(p::key_hint(k, what), detail));
    if let Some(ask) = s.transcript.pending.first() {
        let (plan, question) = (ask.is_plan(), matches!(ask, crate::model::Ask::Question(_)));
        parts.push(vec![Span::styled(format!("{} {}", icons::get(Icon::AgentWaiting), p::waiting(plan, question, s.transcript.pending.len())), hl(Hl::AgentWaiting))]);
        if s.focus != WinName::PERMISSION {
            parts.extend(key(Action::AskFocus, "answer").map(|k| vec![k]));
        }
    } else if s.in_turn() {
        let tool = s.running_tool();
        let doing = match s.transcript.items.last() {
            _ if tool.is_some() => Doing::Tool,
            Some(Item::Agent { open: true, .. }) => Doing::Writing,
            _ => Doing::Thinking,
        };
        let mut head = vec![Span::styled(format!("{} {}…", icons::get(Icon::AgentBusy), doing.word()), hl(Hl::AgentVerb))];
        if let Some(d) = p::detail(s.turn_seconds(), s.transcript.status.turn_chars) {
            head.push(Span::styled(format!(" ({d})"), detail));
        }
        parts.push(head);
        if let Some(t) = tool {
            parts.push(vec![Span::styled(t, detail)]);
        }
        parts.extend(key(Action::Cancel, "stop").map(|k| vec![k]));
    }
    let others = s.sessions.waiting_others(&s.session_id).len();
    if others > 0 {
        parts.push(vec![Span::styled(p::others_waiting(others), hl(Hl::AgentWaiting))]);
        parts.extend(key(Action::SessionNextWaiting, "go").map(|k| vec![k]));
    }
    // 새 porchr를 깔았는데 코어는 옛것이 돈다 (ADR-0029). 코어를 끄는 것은 사용자가 정한다 (도는 턴이 끊긴다)
    if let Some(g) = &s.core_gap {
        parts.push(vec![Span::styled(p::core_gap(&g.installed, &g.running), hl(Hl::AgentWaiting))]);
        parts.push(vec![Span::styled(p::CORE_GAP_HINT, detail)]);
    }
    // MCP 연결 상태는 턴을 시작할 때 온다. 턴이 끝난 뒤의 "연결 중"은 낡은 값이라 보이지 않는다
    let mcp = s.transcript.status.mcp_pending();
    if mcp > 0 && s.in_turn() {
        parts.push(vec![Span::styled(p::mcp_connecting(mcp), detail)]);
    }
    if !s.input_visible() {
        if let Some(m) = &s.mode_label {
            parts.insert(0, vec![Span::styled(m.clone(), hl(Hl::AgentMode))]);
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut spans = vec![Span::raw("  ")];
    for (i, part) in parts.into_iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" · ", detail));
        }
        spans.extend(part);
    }
    Some(Line::from(spans))
}

/// 백그라운드 작업 줄 (로드맵 8b3, Claude Code의 background tasks처럼): `↻ 백그라운드 2 · 종류 설명 (도구 3 · 토큰 41.8k) · … · Space ab 가기`.
/// 종류는 받은 이름 그대로 (서브에이전트면 `subagent_type`, 아니면 `task_type`: 8b2 이름표와 같다), 설명도 받은 글 그대로.
/// 서브에이전트가 띄운 작업은 `↳`. 폭이 모자라면 작업 쪽 끝을 `…`로 줄이고 앞(수)과 키 안내는 남긴다. 도는 작업이 없으면 None
fn background_line(s: &UiState, width: usize) -> Option<Line<'static>> {
    use crate::keymap::Action;
    let tasks = &s.transcript.status.background_tasks;
    if tasks.is_empty() {
        return None;
    }
    let head = format!("  {} {}", icons::get(Icon::Background), t!("view.background_count", n = tasks.len()));
    let sep = " · ";
    // 키 안내는 수 뒤에 작업 하나의 앞 몇 칸이라도 들어갈 때만
    let tail = s
        .key_name(Action::TasksJump)
        .map(|k| format!("{k} {}", t!("view.key_go")))
        .filter(|t| str_width(&head) + 2 * str_width(sep) + 4 + str_width(t) <= width)
        .unwrap_or_default();
    // 작업 쪽 칸: 앞(수)과 키 안내를 빼고, 줄였다는 `…` 한 칸을 남긴다
    let room = width.saturating_sub(str_width(&head) + if tail.is_empty() { 0 } else { str_width(sep) + str_width(&tail) } + 1);
    // 작업마다 (종류, 설명, 진행). 종류·설명은 줄일 수 있고, 진행은 다 들어갈 때만 붙인다 (괄호 안에서 자르지 않는다)
    let ids: std::collections::HashSet<&str> = tasks.iter().map(|t| t.task_id.as_str()).collect();
    let mut spans = vec![Span::styled(head, hl(Hl::AgentBusy))];
    let mut left = room;
    let mut cut = false;
    for t in tasks {
        let child = t.parent_task_id.as_deref().is_some_and(|p| ids.contains(p));
        let kind = format!("{}{}", if child { "↳ " } else { "" }, t.subagent_type.as_deref().unwrap_or(&t.task_type));
        let desc = t.description.clone().filter(|d| !d.is_empty()).map(|d| format!(" {d}")).unwrap_or_default();
        let mut nums = vec![];
        if let Some(p) = &t.progress {
            if let Some(n) = p.tool_uses {
                nums.push(t!("view.background_tools", n = n).into_owned());
            }
            if let Some(n) = p.total_tokens {
                nums.push(t!("view.background_tokens", n = tokens(n)).into_owned());
            }
        }
        let prog = if nums.is_empty() { String::new() } else { format!(" ({})", nums.join(" · ")) };
        // 구분 + 종류 앞 두 칸도 못 들어가면 이 작업부터 뺀다
        if left < str_width(sep) + 2 {
            cut = true;
            break;
        }
        spans.push(Span::styled(sep, dim()));
        left -= str_width(sep);
        if str_width(&kind) > left {
            spans.push(Span::raw(truncate(&kind, left)));
            break;
        }
        left -= str_width(&kind);
        spans.push(Span::raw(kind));
        if str_width(&desc) > left {
            if left > 1 {
                spans.push(Span::styled(truncate(&desc, left), dim()));
            } else {
                cut = true;
            }
            break;
        }
        left -= str_width(&desc);
        spans.push(Span::styled(desc, dim()));
        // 진행 수가 다 들어가지 않으면 거기서 멈춘다: 뒤 작업을 이어 붙이면 진행 수가 말없이 빠지고 `…`가 겹친다 (검토 R2)
        if str_width(&prog) > left {
            cut = true;
            break;
        }
        left -= str_width(&prog);
        spans.push(Span::styled(prog, dim()));
    }
    if cut {
        spans.push(Span::styled("…", dim()));
    }
    if !tail.is_empty() {
        spans.push(Span::styled(sep, dim()));
        spans.push(Span::styled(tail, dim()));
    }
    Some(Line::from(spans))
}

/// 도는 sub 줄 (로드맵 P4-2b): `⇉ 도는 sub 2 · 이름 도는 중 · 이름 답 대기 1 · Space as 가기`. 지금 세션의 main에 딸린 sub 가운데
/// 턴 중이거나 우편함에 전할 글이 있는 것 (sub에서도 그 main의 sub들, 지금 세션은 지금 색). 폭이 모자라면 뒤를 `…`로 줄이고 수와 키 안내는
/// 남긴다. 없으면 None
fn subs_line(s: &UiState, width: usize) -> Option<Line<'static>> {
    use crate::keymap::Action;
    let subs = s.running_subs();
    if subs.is_empty() {
        return None;
    }
    let head = format!("  {} {}", icons::get(Icon::Subs), t!("view.subs_count", n = subs.len()));
    let sep = " · ";
    let tail = s
        .key_name(Action::SubsJump)
        .map(|k| format!("{k} {}", t!("view.key_go")))
        .filter(|t| str_width(&head) + 2 * str_width(sep) + 4 + str_width(t) <= width)
        .unwrap_or_default();
    let mut left = width.saturating_sub(str_width(&head) + if tail.is_empty() { 0 } else { str_width(sep) + str_width(&tail) } + 1);
    let mut spans = vec![Span::styled(head, hl(Hl::AgentBusy))];
    let mut cut = false;
    for i in subs {
        let state = if i.waiting() > 0 {
            t!("view.peer_waiting", n = i.waiting()).into_owned()
        } else if i.state.in_turn() {
            t!("view.peer_running").into_owned()
        } else {
            t!("view.peer_queued", n = i.queued_messages).into_owned()
        };
        let name = crate::sessions::label(i);
        let style = if i.session_id == s.session_id { hl(Hl::TreeCurrent) } else { Style::new() };
        if left < str_width(sep) + 2 {
            cut = true;
            break;
        }
        spans.push(Span::styled(sep, dim()));
        left -= str_width(sep);
        let state = format!(" {state}");
        if str_width(&name) + str_width(&state) > left {
            spans.push(Span::styled(truncate(&name, left), style));
            cut = str_width(&name) <= left;
            break;
        }
        left -= str_width(&name) + str_width(&state);
        spans.push(Span::styled(name, style));
        spans.push(Span::styled(state, if i.waiting() > 0 { hl(Hl::StateWaiting) } else { dim() }));
    }
    if cut {
        spans.push(Span::styled("…", dim()));
    }
    if !tail.is_empty() {
        spans.push(Span::styled(sep, dim()));
        spans.push(Span::styled(tail, dim()));
    }
    Some(Line::from(spans))
}

/// 토큰 수: 1000 미만은 그대로, 넘으면 `41.8k`
fn tokens(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{:.1}k", n as f64 / 1000.0)
    }
}

/// 떠 있는 창 자리를 지우고 `NormalFloat` 바탕으로 칠한다. 양옆 한 칸도 지운다(그 칸은 `Normal`): 밑의 넓은 글자(한글)가
/// 테두리에 반쯤 걸리면 반쪽이 남는다
fn clear_rect(f: &mut Frame, area: Rect, rect: Rect) {
    let left = rect.x.saturating_sub(1).max(area.x);
    let right = (rect.x + rect.width + 1).min(area.x + area.width);
    let wide = Rect { x: left, y: rect.y, width: right - left, height: rect.height };
    f.render_widget(Clear, wide);
    f.render_widget(Panel::new().style(hl(Hl::Normal)), wide);
    f.render_widget(Panel::new().style(hl(Hl::NormalFloat)), rect);
}

/// 알림 창: 오른쪽 위, 머리줄 아래. 새것이 위에, 몇 초 뒤 사라진다 (지난 알림은 `notify.history`).
/// 테두리 색은 수준마다, 주의·오류는 테두리에 제목 (로드맵 8b I7, snacks.notifier 모양). 기록(Debug)은 뜨지 않는다
/// 그린 알림 창들의 자리를 돌려준다 (마우스가 그 밑의 창을 누르지 않게)
fn draw_notices(f: &mut Frame, area: Rect, s: &UiState) -> Vec<Rect> {
    use crate::state::Level;
    let mut drawn = vec![];
    let notices = s.live_notice_items(3);
    if notices.is_empty() || area.height < 6 || area.width < 24 {
        return drawn;
    }
    let max_w = ((area.width as usize * 2) / 3).max(30).min(area.width as usize - 2);
    let mut y = area.y + 1;
    for n in notices {
        let msg = n.msg.as_str();
        let (border, title) = match n.level {
            Level::Warn => (hl(Hl::NotifyWarn), Some(icons::Icon::NotifyWarn)),
            Level::Error => (hl(Hl::NotifyError), Some(icons::Icon::NotifyError)),
            _ => (hl(Hl::Notify), None),
        };
        let title = title.map(|i| {
            let icon = icons::get(i);
            let name = crate::state::level_name(n.level);
            if icon.is_empty() { format!(" {name} ") } else { format!(" {icon} {name} ") }
        });
        let title_w = title.as_deref().map(str_width).unwrap_or(0);
        let inner = (str_width(msg) + 2).max(title_w + 2).min(max_w - 2).max(10);
        let mut lines = wrap(msg, inner - 2);
        if lines.len() > 4 {
            lines.truncate(4);
            if let Some(l) = lines.last_mut() {
                *l = truncate(&format!("{l}…"), inner - 2);
            }
        }
        let h = lines.len() as u16 + 2;
        if y + h > area.y + area.height {
            break;
        }
        let w = inner as u16 + 2;
        let rect = Rect { x: area.x + area.width - w - 1, y, width: w, height: h };
        clear_rect(f, area, rect);
        let mut panel = Panel::bordered().border_style(border).padding(Padding::horizontal(1));
        if let Some(t) = title {
            panel = panel.title(Span::styled(t, border.add_modifier(Modifier::BOLD)));
        }
        let text: Vec<Line> = lines.into_iter().map(|l| Line::styled(l, hl(Hl::NormalFloat))).collect();
        f.render_widget(Paragraph::new(text).block(panel), rect);
        drawn.push(rect);
        y += h;
    }
    drawn
}

/// which-key 창: 아래 오른쪽. 다음에 누를 수 있는 키와 설명, 묶음은 +이름. 높이가 모자라면 여러 칸으로 나눈다. 그린 자리를 돌려준다
fn draw_which_key(f: &mut Frame, area: Rect, s: &UiState) -> Option<Rect> {
    let wk = s.which_key.as_ref()?;
    if area.height < 5 || area.width < 20 {
        return None;
    }
    let key_w = wk.entries.iter().map(|e| str_width(&e.key)).max().unwrap_or(1);
    let cell = |e: &crate::overlay::WhichEntry| -> Vec<Span<'static>> {
        let label = if e.group { format!("+{}", e.label) } else { e.label.clone() };
        let style = if e.group { hl(Hl::WhichKeyGroup) } else { hl(Hl::WhichKeyDesc) };
        vec![
            Span::styled(format!("{}{}", e.key, " ".repeat(key_w - str_width(&e.key))), hl(Hl::WhichKey)),
            Span::styled(" → ", dim()),
            Span::styled(label, style),
        ]
    };
    let cell_w = wk.entries.iter().map(|e| key_w + 3 + str_width(&e.label) + usize::from(e.group)).max().unwrap_or(10).min(40);
    let max_rows = (area.height as usize).saturating_sub(4).max(1);
    let n = wk.entries.len().max(1);
    let max_cols = ((area.width as usize).saturating_sub(4) / (cell_w + 2)).max(1);
    let cols = n.div_ceil(max_rows).clamp(1, max_cols);
    let rows = n.div_ceil(cols);
    let bottom = t!("view.which_key_bottom").into_owned();
    let w = ((cell_w + 2) * cols + 2).max(str_width(&wk.prefix) + 6).max(str_width(&bottom) + 2).min(area.width as usize) as u16;
    let h = (rows.min(max_rows) + 2) as u16;
    let rect = Rect { x: area.x + area.width - w, y: area.y + area.height - h, width: w, height: h };
    clear_rect(f, area, rect);
    let mut lines = vec![];
    for r in 0..rows.min(max_rows) {
        let mut spans = vec![Span::raw(" ")];
        for c in 0..cols {
            let Some(e) = wk.entries.get(c * rows + r) else { break };
            let cs = cell(e);
            let used: usize = cs.iter().map(|sp| str_width(&sp.content)).sum();
            spans.extend(cs);
            spans.push(Span::raw(" ".repeat((cell_w + 2).saturating_sub(used))));
        }
        lines.push(Line::from(spans));
    }
    if wk.entries.is_empty() {
        lines.push(Line::styled(format!(" {}", t!("view.which_key_empty")), dim()));
    }
    let panel = Panel::bordered().title(format!(" {} ", wk.prefix)).title_bottom(bottom).border_style(hl(Hl::FloatBorder));
    f.render_widget(Paragraph::new(lines).block(panel), rect);
    Some(rect)
}

/// 목록 창 (키맵 목록, 지난 알림): 가운데. 칸은 맞춰 그리고 마지막 칸은 줄을 넘겨 감싼다
fn draw_list(f: &mut Frame, area: Rect, s: &mut UiState) {
    let Some(l) = s.list.as_mut() else { return };
    let w = area.width.saturating_sub(4).clamp(20, 110);
    let h = area.height.saturating_sub(4).max(6).min(area.height);
    let rect = Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h };
    clear_rect(f, area, rect);
    let inner_w = w.saturating_sub(4) as usize;
    let rows: Vec<crate::overlay::ListRow> = l.visible().into_iter().cloned().collect();
    // 맨 위 거르기 줄 (세션 정보·구독 사용량 창은 없다, porchr-ui#7)
    let filter_rows = usize::from(l.filterable());
    // 커서 줄의 미리 보기 (흐름 보기의 보고, 로드맵 P4-3b): 목록은 줄 수만큼(남는 높이의 절반까지), 그 아래 가름 줄과 미리 보기
    let all_h = (h as usize).saturating_sub(4 + filter_rows);
    let detail = l.cursor_row().and_then(|r| r.detail.clone());
    let ncols = rows.iter().map(|r| r.cells.len()).max().unwrap_or(1);
    // 마지막 칸 앞의 칸 폭 (화면의 절반까지)
    let mut widths: Vec<usize> = (0..ncols.saturating_sub(1)).map(|c| rows.iter().filter_map(|r| r.cells.get(c)).map(|x| str_width(x)).max().unwrap_or(0)).collect();
    let mut budget = inner_w / 2;
    // 앞 칸은 24칸까지. 세션 정보 창만, 28칸이면 다 들어가는 이름이 있을 때 28칸까지: `fork로 이어받은 Claude 세션`(27칸, porchr#10)이
    // 잘리지 않게. 그 줄이 없으면 값 칸이 옮겨 가지 않는다 (`세션 폴더 (원본 …)`는 어차피 잘린다)
    let fits_wider = |r: &crate::overlay::ListRow| r.cells.first().is_some_and(|c| (25..=28).contains(&str_width(c)));
    let cap = if matches!(l.kind, crate::overlay::ListKind::SessionInfo { .. }) && rows.iter().any(fits_wider) { 28 } else { 24 };
    for wd in widths.iter_mut() {
        *wd = (*wd).min(budget.saturating_sub(2)).min(cap);
        budget = budget.saturating_sub(*wd + 2);
    }
    let lead: usize = 2 + widths.iter().map(|w| w + 2).sum::<usize>();
    let last_w = inner_w.saturating_sub(lead).max(8);
    let cursor = l.picker.cursor.min(rows.len().saturating_sub(1));
    // 줄마다 그린 모양 (여러 줄일 수 있다)
    let render = |i: usize, r: &crate::overlay::ListRow| -> Vec<Line<'static>> {
        let selected = i == cursor;
        let mark = if selected { Span::styled("❯ ", hl(Hl::PickerCursor)) } else { Span::raw("  ") };
        let mut head = vec![mark];
        for (c, wd) in widths.iter().enumerate() {
            let text = truncate(r.cells.get(c).map(String::as_str).unwrap_or(""), *wd);
            let pad = wd.saturating_sub(str_width(&text));
            let style = if c == 0 { dim() } else { hl(Hl::PickerPrompt) };
            head.push(Span::styled(format!("{text}{}  ", " ".repeat(pad)), style));
        }
        let last = r.cells.get(ncols - 1).filter(|_| ncols > 0).cloned().unwrap_or_default();
        let style = if selected { Style::new().add_modifier(Modifier::BOLD) } else { Style::new() };
        wrap(&last, last_w)
            .into_iter()
            .enumerate()
            .map(|(k, t)| {
                let mut spans = if k == 0 { head.clone() } else { vec![Span::raw(" ".repeat(lead))] };
                spans.push(Span::styled(t, style));
                Line::from(spans)
            })
            .collect()
    };
    // 미리 보기가 있으면 목록은 그린 줄 수만큼(남는 높이의 절반까지): 감싼 줄도 센다 (실제 claude로 찾음: 긴 세션 이름이 두 줄이 되어 첫 단계가 밀려났다)
    let list_h = match &detail {
        Some(_) => rows.iter().enumerate().map(|(i, r)| render(i, r).len()).sum::<usize>().clamp(1, (all_h / 2).max(1)),
        None => all_h,
    };
    l.picker.shown.set(list_h);
    // 커서 줄이 보이게 맨 위 줄을 고친다
    l.top = l.top.min(cursor);
    loop {
        let used: usize = rows.iter().enumerate().skip(l.top).take(cursor + 1 - l.top).map(|(i, r)| render(i, r).len()).sum();
        if used <= list_h || l.top >= cursor {
            break;
        }
        l.top += 1;
    }
    let panel = Panel::bordered().title(l.title.clone()).border_style(hl(Hl::FloatBorder).add_modifier(Modifier::BOLD)).padding(Padding::horizontal(1));
    let filter = l.picker.filter.text().to_string();
    let prompt = t!("view.filter_prompt").into_owned();
    let prompt_w = str_width(&prompt) as u16;
    let mut lines = vec![];
    if filter_rows > 0 {
        lines.push(Line::from(vec![Span::styled(prompt, hl(Hl::PickerPrompt)), Span::raw(filter.clone())]));
    }
    if rows.is_empty() {
        lines.push(Line::styled(format!("  {}", l.empty), dim()));
    }
    let mut body = vec![];
    for (i, r) in rows.iter().enumerate().skip(l.top) {
        body.extend(render(i, r));
        if body.len() >= list_h {
            break;
        }
    }
    body.truncate(list_h);
    lines.extend(body);
    while lines.len() < list_h + filter_rows {
        lines.push(Line::raw(""));
    }
    if let Some(d) = detail {
        let room = all_h.saturating_sub(list_h + 1);
        lines.push(Line::styled("─".repeat(inner_w), hl(Hl::FloatBorder)));
        lines.extend(crate::markdown::render(&d, inner_w, Style::new()).into_iter().take(room));
        while lines.len() < all_h + filter_rows {
            lines.push(Line::raw(""));
        }
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(truncate(&format!("{} · {}/{}", l.hint, if rows.is_empty() { 0 } else { cursor + 1 }, rows.len()), inner_w), hl(Hl::FloatHint)));
    f.render_widget(Paragraph::new(lines).block(panel), rect);
    // 터미널 커서: 거르기 칸 (한글 조합 자리). 거르기 줄이 없으면 커서 줄의 ❯ 자리 (안 정하면 아래 창이 정한 자리에 커서가 남는다)
    if filter_rows > 0 {
        f.set_cursor_position(Position::new(rect.x + 2 + prompt_w + str_width(&filter) as u16, rect.y + 1));
    } else if rows.is_empty() {
        // 줄이 없으면 빈 창 글 줄 (검토 N1)
        f.set_cursor_position(Position::new(rect.x + 2, rect.y + 1));
    } else {
        let above: usize = rows.iter().enumerate().skip(l.top).take(cursor.saturating_sub(l.top)).map(|(i, r)| render(i, r).len()).sum();
        f.set_cursor_position(Position::new(rect.x + 2, rect.y + 1 + above.min(list_h.saturating_sub(1)) as u16));
    }
}

/// 세션 찾기 창 (단계 6-2, search_all.rs): 위에 입력 줄, 아래 결과 줄 `시각  세션 이름  종류  …앞뒤 글…`, 찾은 말을 칠한다.
/// 말이 세션 id 앞자리면 그 세션 줄이 맨 위다 (`시각  세션 이름  세션  id  폴더`, 로드맵 T10). 좁으면 시각부터 뺀다
fn draw_search_all(f: &mut Frame, area: Rect, s: &mut UiState) {
    use crate::search_all::{kind_label, local_time, Scope};
    let w = area.width.saturating_sub(4).clamp(20, 120).min(area.width);
    let h = area.height.saturating_sub(4).max(6).min(area.height);
    let rect = Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h };
    clear_rect(f, area, rect);
    let inner_w = w.saturating_sub(4) as usize;
    let sa = &s.search_all;
    let scope = match sa.scope {
        Scope::All => t!("view.scope_all").into_owned(),
        Scope::Here => {
            // 제목(테두리 안 폭 inner_w + 2)에서 경로 말고 나머지 글의 폭을 빼고 남는 칸에 경로
            let rest = t!("view.search_title", scope = t!("view.scope_under", path = ""));
            let room = (inner_w + 2).saturating_sub(str_width(&rest)).max(8);
            t!("view.scope_under", path = truncate_left(&home_short(&s.cwd), room)).into_owned()
        }
    };
    let panel = Panel::bordered()
        .title(t!("view.search_title", scope = scope).into_owned())
        .border_style(hl(Hl::FloatBorder).add_modifier(Modifier::BOLD))
        .padding(Padding::horizontal(1));
    let prompt = t!("view.search_prompt").into_owned();
    let query = sa.query().to_string();
    // 창보다 긴 말은 앞을 잘라 끝(커서 쪽)이 보이게
    let shown_query = truncate_left(&query, inner_w.saturating_sub(str_width(&prompt) + 1));
    let mut lines = vec![Line::from(vec![Span::styled(prompt.clone(), hl(Hl::PickerPrompt)), Span::raw(shown_query.clone())])];
    // 바닥: 더 있다·색인 중, 빈 줄, 안내 줄
    let mut notes = vec![];
    if sa.more {
        notes.push(t!("view.search_more", n = sa.hits.len()).into_owned());
    }
    if sa.indexing {
        notes.push(t!("view.search_indexing").into_owned());
    }
    let list_h = (h as usize).saturating_sub(5 + notes.len()).max(1);
    s.search_all.picker.shown.set(list_h);
    // 줄: 세션 id 줄(시각은 마지막 활동, 앞뒤 글 자리에 id·폴더, 친 앞자리를 칠한다) → 기록 결과
    let typed = sa.query().trim().chars().count();
    let id_rows: Vec<(String, String, porchr_proto::rpc::SearchHit)> = sa
        .id_matches(&s.sessions, &s.cwd)
        .into_iter()
        .map(|i| {
            let row = porchr_proto::rpc::SearchHit {
                ts: i.updated_ts.unwrap_or(i.created_ts),
                snippet: format!("{}  {}", i.session_id, home_short(&i.cwd)),
                matches: vec![porchr_proto::rpc::SearchSpan { start: 0, end: typed }],
                ..crate::search_all::seq_hit(&i.session_id, 0)
            };
            // 이름 앞 출처 아이콘 (porchr#10)
            (crate::sessions::label_with_icon(i), t!("view.search_kind_session").into_owned(), row)
        })
        .collect();
    let n = id_rows.len() + sa.hits.len();
    let cursor = sa.picker.cursor.min(n.saturating_sub(1));
    if let Some(e) = sa.error.as_ref().filter(|_| id_rows.is_empty()) {
        lines.push(Line::styled(truncate(&format!("  {e}"), inner_w), hl(Hl::Warn)));
    } else if n == 0 {
        let msg = match (&sa.shown, query.trim().is_empty()) {
            (_, true) => t!("view.search_type"),
            (None, false) => t!("view.searching"),
            (Some(_), false) => t!("view.search_nothing"),
        };
        lines.push(Line::styled(truncate(&format!("  {msg}"), inner_w), dim()));
    } else {
        let name_of = |hit: &porchr_proto::rpc::SearchHit| {
            s.sessions.get(&hit.session_id).map(crate::sessions::label_with_icon).or_else(|| hit.title.clone()).unwrap_or_else(|| crate::sessions::short(&hit.session_id))
        };
        let rows: Vec<(String, String, &porchr_proto::rpc::SearchHit)> =
            id_rows.iter().map(|(nm, k, h)| (nm.clone(), k.clone(), h)).chain(sa.hits.iter().map(|h| (name_of(h), kind_label(h), h))).collect();
        let names: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
        let kinds: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
        let name_w = names.iter().map(|x| str_width(x)).max().unwrap_or(0).clamp(6, 16);
        let kind_w = kinds.iter().map(|x| str_width(x)).max().unwrap_or(0);
        // 앞뒤 글이 20칸은 되게: 모자라면 시각을 빼고, 그래도 모자라면 세션 이름을 뺀다
        let mut with_time = true;
        let mut with_name = true;
        let lead = |t: bool, nm: bool| 2 + if t { 13 } else { 0 } + if nm { name_w + 2 } else { 0 } + kind_w + 2;
        if inner_w.saturating_sub(lead(true, true)) < 20 {
            with_time = false;
        }
        if inner_w.saturating_sub(lead(false, true)) < 16 {
            with_name = false;
        }
        let room = inner_w.saturating_sub(lead(with_time, with_name)).max(4);
        let top = s.search_all.top.min(cursor).max(cursor.saturating_sub(list_h - 1));
        for (i, hit) in rows.iter().map(|r| r.2).enumerate().skip(top).take(list_h) {
            let selected = i == cursor;
            let mut spans = vec![if selected { Span::styled("❯ ", hl(Hl::PickerCursor)) } else { Span::raw("  ") }];
            if with_time {
                spans.push(Span::styled(format!("{}  ", local_time(hit.ts)), dim()));
            }
            if with_name {
                let nm = truncate(&names[i], name_w);
                spans.push(Span::styled(format!("{nm}{}  ", " ".repeat(name_w.saturating_sub(str_width(&nm)))), hl(Hl::PickerPrompt)));
            }
            spans.push(Span::styled(format!("{}{}  ", kinds[i], " ".repeat(kind_w.saturating_sub(str_width(&kinds[i])))), dim()));
            let base = if selected { Style::new().add_modifier(Modifier::BOLD) } else { Style::new() };
            spans.extend(snippet_spans(hit, room, base));
            lines.push(Line::from(spans));
        }
        s.search_all.top = top;
    }
    let sa = &s.search_all;
    let body_h = 1 + list_h.max(1);
    while lines.len() < body_h {
        lines.push(Line::raw(""));
    }
    for nline in &notes {
        lines.push(Line::styled(truncate(nline, inner_w), dim()));
    }
    lines.push(Line::raw(""));
    let other = match sa.scope {
        Scope::All => t!("view.scope_only_here"),
        Scope::Here => t!("view.scope_all"),
    };
    let count = if n == 0 { "0/0".to_string() } else { format!("{}/{n}", cursor + 1) };
    lines.push(Line::styled(truncate(&t!("view.search_hint", other = other, count = count), inner_w), hl(Hl::FloatHint)));
    f.render_widget(Paragraph::new(lines).block(panel), rect);
    // 입력 줄에 커서 (한글 조합 자리)
    f.set_cursor_position(Position::new(rect.x + 2 + (str_width(&prompt) + str_width(&shown_query)) as u16, rect.y + 1));
}

/// 결과 줄의 앞뒤 글: `room` 칸에 맞추고(넘치면 끝을 `…`로), 찾은 곳(`matches`, 글자 단위)을 칠한다.
/// 처음 찾은 곳이 칸 밖이면 앞도 잘라(`…`) 그 앞 10칸쯤부터 보인다
fn snippet_spans(hit: &porchr_proto::rpc::SearchHit, room: usize, base: Style) -> Vec<Span<'static>> {
    let chars: Vec<char> = hit.snippet.chars().collect();
    let cw = |c: &char| str_width(c.encode_utf8(&mut [0; 4]));
    let painted = |i: usize| hit.matches.iter().any(|m| m.start <= i && i < m.end);
    let mut spans: Vec<Span<'static>> = vec![];
    // 처음 찾은 곳의 끝까지가 칸을 넘으면 앞을 자른다
    let mut from = 0;
    if let Some(m) = hit.matches.iter().min_by_key(|m| m.start) {
        let end_w: usize = chars.iter().take(m.end).map(cw).sum();
        if end_w + 1 > room {
            let before: usize = chars.iter().take(m.start).map(cw).sum();
            let mut skip_w = 0;
            while from < m.start && before - skip_w > 10 {
                skip_w += cw(&chars[from]);
                from += 1;
            }
            spans.push(Span::styled("…", base));
        }
    }
    let lead = if from > 0 { 1 } else { 0 };
    let total: usize = chars[from..].iter().map(cw).sum::<usize>() + lead;
    let limit = if total > room { room.saturating_sub(1) } else { room }.saturating_sub(lead);
    let mut used = 0;
    let mut cur = String::new();
    let mut cur_painted = false;
    for (i, c) in chars.iter().enumerate().skip(from) {
        let cw = cw(c);
        if used + cw > limit {
            break;
        }
        used += cw;
        let p = painted(i);
        if p != cur_painted && !cur.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut cur), if cur_painted { hl(Hl::Search) } else { base }));
        }
        cur_painted = p;
        cur.push(*c);
    }
    if !cur.is_empty() {
        spans.push(Span::styled(cur, if cur_painted { hl(Hl::Search) } else { base }));
    }
    if total > room {
        spans.push(Span::styled("…", base));
    }
    spans
}

/// 세션 한 줄의 상태 표시 (글자, 색)
fn state_mark(i: &porchr_proto::SessionInfo) -> (String, Style) {
    if i.waiting() > 0 {
        return (format!("{}{}", icons::get(Icon::SessionWaiting), i.waiting()), hl(Hl::StateWaiting).add_modifier(Modifier::BOLD));
    }
    match i.state {
        SessionState::Running | SessionState::AwaitingPermission => (icons::get(Icon::SessionRunning).into(), hl(Hl::StateRunning)),
        SessionState::Idle => (icons::get(Icon::SessionIdle).into(), hl(Hl::StateIdle)),
        SessionState::Exited | SessionState::Unknown => (icons::get(Icon::SessionExited).into(), hl(Hl::StateExited)),
    }
}

/// 홈 폴더는 ~로 줄인다 (홈이 `/Users/a`면 `/Users/ab`는 그대로)
pub(crate) fn home_short(path: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let home = home.trim_end_matches('/');
    match path.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => format!("~{rest}"),
        _ => path.to_string(),
    }
}

/// 세션 한 줄: 상태, 이름, 폴더 (폭에 맞춘다)
fn session_line(i: &porchr_proto::SessionInfo, current: bool, selected: bool, width: usize, with_cwd: bool) -> Line<'static> {
    let (mark, mark_style) = state_mark(i);
    let cursor = if selected { "❯ " } else { "  " };
    // 이름 앞 출처 아이콘 (porchr#10)
    let name = crate::sessions::label_with_icon(i);
    let mut spans = vec![Span::styled(cursor, hl(Hl::PickerCursor)), Span::styled(format!("{mark:<3}"), mark_style)];
    let name_style = if current { hl(Hl::TreeCurrent).add_modifier(Modifier::BOLD) } else if selected { Style::new().add_modifier(Modifier::BOLD) } else { Style::new() };
    let used = 2 + 3;
    let tail = if with_cwd { format!("  {} · {}", crate::sessions::short(&i.session_id), home_short(&i.cwd)) } else { String::new() };
    let tag = if current { t!("view.current_tag").into_owned() } else { String::new() };
    let room = width.saturating_sub(used + str_width(&tag)).max(4);
    let name_w = if with_cwd { (room * 3 / 5).max(8).min(room) } else { room };
    spans.push(Span::styled(truncate(&name, name_w), name_style));
    let tag_w = str_width(&tag);
    spans.push(Span::styled(tag, hl(Hl::TreeCurrent)));
    if with_cwd {
        let left = width.saturating_sub(used + tag_w + str_width(&truncate(&name, name_w)));
        spans.push(Span::styled(truncate(&tail, left), dim()));
    }
    Line::from(spans)
}

/// 폴더 골라 새 세션 창 (로드맵 5b T8, folder_pick.rs): 고르기 창과 같은 모양. 위에 입력 줄, 아래 폴더 줄 `~/경로  세션 n개`
fn draw_folder_pick(f: &mut Frame, area: Rect, s: &mut UiState) {
    let Some(fp) = s.folder_pick.as_mut() else { return };
    let w = area.width.saturating_sub(4).clamp(20, 100).min(area.width);
    // 낮은 화면에서도 안내 줄이 테두리 안에 (입력 줄·빈 줄·안내 줄·테두리 = 5줄, 검토 R6)
    let list_h = fp.rows.len().max(1).min((area.height as usize).saturating_sub(5).max(1));
    fp.picker.shown.set(list_h);
    let h = (list_h as u16 + 5).min(area.height);
    let rect = Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h };
    clear_rect(f, area, rect);
    let inner_w = w.saturating_sub(4) as usize;
    let panel = Panel::bordered().title(t!("view.folder_pick_title").into_owned()).border_style(hl(Hl::FloatBorder).add_modifier(Modifier::BOLD)).padding(Padding::horizontal(1));
    let prompt = t!("view.folder_prompt").into_owned();
    let shown = truncate_left(fp.text(), inner_w.saturating_sub(str_width(&prompt) + 1));
    let mut lines = vec![Line::from(vec![Span::styled(prompt.clone(), hl(Hl::PickerPrompt)), Span::raw(shown.clone())])];
    let n = fp.rows.len();
    let cursor = fp.picker.cursor.min(n.saturating_sub(1));
    if n == 0 {
        let msg = if fp.path_mode() {
            t!("view.folder_none_path")
        } else if fp.no_recent() && fp.text().trim().is_empty() {
            t!("view.folder_none_recent")
        } else {
            t!("view.folder_none")
        };
        lines.push(Line::styled(truncate(&format!("  {msg}"), inner_w), dim()));
    }
    let top = fp.top.min(cursor).max(cursor.saturating_sub(list_h.saturating_sub(1)));
    fp.top = top;
    for (i, r) in fp.rows.iter().enumerate().skip(top).take(list_h) {
        let selected = i == cursor;
        let mut note = match r.sessions {
            0 => String::new(),
            k => t!("view.folder_sessions", n = k).into_owned(),
        };
        if r.path == fp.base {
            note = if note.is_empty() { t!("view.folder_current").into_owned() } else { format!("{note} · {}", t!("view.folder_current")) };
        }
        let room = inner_w.saturating_sub(2 + if note.is_empty() { 0 } else { str_width(&note) + 2 }).max(4);
        let path = truncate_left(&fp.tilde(&r.path), room);
        let pad = room.saturating_sub(str_width(&path));
        let style = if selected { Style::new().add_modifier(Modifier::BOLD) } else { Style::new() };
        let mark = if selected { Span::styled("❯ ", hl(Hl::PickerCursor)) } else { Span::raw("  ") };
        let mut spans = vec![mark, Span::styled(path, style)];
        if !note.is_empty() {
            spans.push(Span::styled(format!("{}  {note}", " ".repeat(pad)), dim()));
        }
        lines.push(Line::from(spans));
    }
    while lines.len() < 1 + list_h {
        lines.push(Line::raw(""));
    }
    lines.push(Line::raw(""));
    let count = if n == 0 { "0/0".to_string() } else { format!("{}/{n}", cursor + 1) };
    lines.push(Line::styled(truncate(&t!("view.folder_hint", count = count), inner_w), hl(Hl::FloatHint)));
    f.render_widget(Paragraph::new(lines).block(panel), rect);
    // 입력 줄에 커서 (한글 조합 자리)
    f.set_cursor_position(Position::new(rect.x + 2 + (str_width(&prompt) + str_width(&shown)) as u16, rect.y + 1));
}

/// 에이전트 세션 이어받기 창 (로드맵 U-d2, adopt.rs): 고르기 창과 같은 모양. 위에 입력 줄, 줄마다 `이름  폴더 · 고친 때  표시`
/// (그 대화를 가진 porchr 세션, porchr 밖에서 열림), 아래에 커서 줄 자세히와 Enter가 할 일, 안내 줄 (이어받는 중이면 그것)
fn draw_adopt(f: &mut Frame, area: Rect, s: &mut UiState) {
    let Some(ap) = s.adopt.as_mut() else { return };
    let sessions = &s.sessions;
    const DETAIL: usize = 4;
    let w = area.width.saturating_sub(4).clamp(20, 110).min(area.width);
    // 입력 줄·빈 줄·자세히·빈 줄·안내 줄·테두리
    let fixed = 1 + 1 + DETAIL + 1 + 1 + 2;
    let list_h = ap.rows.len().max(1).min((area.height as usize).saturating_sub(fixed).max(1));
    ap.picker.shown.set(list_h);
    let h = ((list_h + fixed) as u16).min(area.height);
    let rect = Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h };
    clear_rect(f, area, rect);
    let inner_w = w.saturating_sub(4) as usize;
    let cli = crate::usage::agent_label(&ap.agent);
    let panel = Panel::bordered().title(t!("view.adopt_title", cli = cli).into_owned()).border_style(hl(Hl::FloatBorder).add_modifier(Modifier::BOLD)).padding(Padding::horizontal(1));
    let prompt = t!("view.filter_prompt").into_owned();
    let shown = truncate_left(ap.text(), inner_w.saturating_sub(str_width(&prompt) + 1));
    let mut lines = vec![Line::from(vec![Span::styled(prompt.clone(), hl(Hl::PickerPrompt)), Span::raw(shown.clone())])];
    let n = ap.rows.len();
    let cursor = ap.picker.cursor.min(n.saturating_sub(1));
    if n == 0 {
        let msg = match &ap.load {
            crate::adopt::Load::Loading => t!("view.adopt_loading", cli = cli).into_owned(),
            crate::adopt::Load::Failed(e) => t!("view.adopt_list_failed", error = e).into_owned(),
            crate::adopt::Load::Unsupported(why) => why.clone(),
            crate::adopt::Load::Ready(_) if ap.unreadable().is_some() => t!("view.adopt_unreadable", cli = cli, why = ap.unreadable().unwrap_or_default()).into_owned(),
            crate::adopt::Load::Ready(_) if ap.text().trim().is_empty() => t!("view.adopt_none", cli = cli).into_owned(),
            crate::adopt::Load::Ready(_) => t!("view.adopt_no_match").into_owned(),
        };
        lines.extend(wrap(&format!("  {msg}"), inner_w).into_iter().take(list_h).map(|l| Line::styled(l, dim())));
    }
    let top = ap.top.min(cursor).max(cursor.saturating_sub(list_h.saturating_sub(1)));
    ap.top = top;
    let entries = ap.entries();
    let mark_of = |e: &porchr_proto::rpc::AgentSessionEntry| match (&e.porchr_session_id, &e.open) {
        (Some(id), _) => {
            let owner = sessions.get(id).map(crate::sessions::label).unwrap_or_else(|| t!("view.adopt_owner_leaving", id = crate::sessions::short(id)).into_owned());
            (format!("porchr {owner}"), hl(Hl::TreeCurrent))
        }
        (None, Some(o)) => (t!("view.adopt_open_mark", pid = o.pid).into_owned(), hl(Hl::Warn)),
        (None, None) => (String::new(), Style::new()),
    };
    // 표시 칸은 보이는 줄 가운데 가장 넓은 것 (줄마다 이름·폴더 칸이 같은 자리에)
    let widest = ap.rows.iter().skip(top).take(list_h).map(|&i| str_width(&mark_of(&entries[i]).0)).max().unwrap_or(0);
    let mark_w = if widest == 0 { 0 } else { (widest + 2).min(inner_w / 3) };
    for (k, &i) in ap.rows.iter().enumerate().skip(top).take(list_h) {
        let e = &entries[i];
        let selected = k == cursor;
        let (mark_text, mark_style) = mark_of(e);
        let name_w = ((inner_w.saturating_sub(2 + mark_w)) * 11 / 20).max(8);
        let name = truncate(&crate::adopt::entry_label(e), name_w);
        let pad = name_w.saturating_sub(str_width(&name));
        let tail_w = inner_w.saturating_sub(2 + name_w + mark_w + 2);
        let tail = truncate(&format!("{} · {}", ap.folder(&e.cwd), crate::search_all::local_time(e.modified_ts)), tail_w);
        let tail_pad = tail_w.saturating_sub(str_width(&tail));
        let style = if selected { Style::new().add_modifier(Modifier::BOLD) } else { Style::new() };
        let cur = if selected { Span::styled("❯ ", hl(Hl::PickerCursor)) } else { Span::raw("  ") };
        let mut spans = vec![cur, Span::styled(name, style), Span::raw(" ".repeat(pad + 2)), Span::styled(tail, dim())];
        if !mark_text.is_empty() {
            spans.push(Span::raw(" ".repeat(tail_pad + 2)));
            spans.push(Span::styled(truncate(&mark_text, mark_w.saturating_sub(2)), mark_style));
        }
        lines.push(Line::from(spans));
    }
    while lines.len() < 1 + list_h {
        lines.push(Line::raw(""));
    }
    // 커서 줄 자세히 (네 줄): id·브랜치, 폴더·때, 첫 글, Enter가 할 일
    lines.push(Line::raw(""));
    let mut detail: Vec<Line> = vec![];
    match ap.cursor_entry() {
        Some(e) => {
            let branch = e.git_branch.as_deref().map(|b| t!("view.adopt_branch", branch = b).into_owned()).unwrap_or_default();
            detail.push(Line::styled(truncate(&format!("id {}{branch}", e.agent_session_id), inner_w), dim()));
            let created = e.created_ts.map(|c| t!("view.adopt_created", at = crate::search_all::local_time(c)).into_owned()).unwrap_or_default();
            detail.push(Line::styled(truncate(&t!("view.adopt_folder", folder = ap.tilde(&e.cwd), created = created, modified = crate::search_all::local_time(e.modified_ts)), inner_w), dim()));
            let first = e.first_prompt.as_deref().and_then(|p| p.lines().find(|l| !l.trim().is_empty())).unwrap_or("");
            detail.push(Line::styled(truncate(&t!("view.adopt_first", text = first), inner_w), dim()));
            let (todo, st) = match (&e.porchr_session_id, &e.open) {
                (Some(id), _) if sessions.get(id).is_some() => (t!("view.adopt_enter_owner", name = sessions.get(id).map(crate::sessions::label).unwrap_or_default()).into_owned(), hl(Hl::TreeCurrent)),
                (Some(id), _) => (t!("view.adopt_enter_leaving", id = crate::sessions::short(id)).into_owned(), hl(Hl::Warn)),
                (None, Some(o)) => (t!("view.adopt_enter_open", who = crate::adopt::open_text(o, |p| ap.tilde(p))).into_owned(), hl(Hl::Warn)),
                (None, None) => (t!("view.adopt_enter_adopt").into_owned(), Style::new()),
            };
            detail.push(Line::styled(truncate(&todo, inner_w), st));
        }
        None if !ap.text().trim().is_empty() => detail.push(Line::styled(truncate(&t!("view.adopt_enter_typed", text = ap.text().trim()), inner_w), Style::new())),
        None => {}
    }
    detail.resize(DETAIL, Line::raw(""));
    lines.extend(detail);
    lines.push(Line::raw(""));
    let foot = match &ap.busy {
        Some((_, label)) => Line::styled(truncate(&t!("view.adopt_busy", name = label), inner_w), hl(Hl::Info)),
        None => {
            let count = if n == 0 { "0/0".to_string() } else { format!("{}/{n}", cursor + 1) };
            let skipped = match &ap.load {
                crate::adopt::Load::Ready(r) if r.skipped > 0 => t!("view.adopt_skipped", n = r.skipped).into_owned(),
                _ => String::new(),
            };
            Line::styled(truncate(&t!("view.adopt_hint", count = count, skipped = skipped), inner_w), hl(Hl::FloatHint))
        }
    };
    lines.push(foot);
    f.render_widget(Paragraph::new(lines).block(panel), rect);
    // 입력 줄에 커서 (한글 조합 자리)
    f.set_cursor_position(Position::new(rect.x + 2 + (str_width(&prompt) + str_width(&shown)) as u16, rect.y + 1));
}

/// 세션 고르기 창 (가운데 오버레이)
fn draw_picker(f: &mut Frame, area: Rect, s: &UiState) {
    let Some(p) = &s.picker else { return };
    let rows = p.rows(&s.sessions);
    let w = area.width.saturating_sub(4).clamp(20, 100);
    let list_h = (rows.len().max(1) as u16).min(area.height.saturating_sub(8).max(3));
    p.shown.set(list_h as usize);
    let h = (list_h + 5).min(area.height);
    let rect = Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h };
    clear_rect(f, area, rect);
    let panel = Panel::bordered()
        .title(t!("view.picker_title", n = s.sessions.list.len()).into_owned())
        .border_style(hl(Hl::FloatBorder).add_modifier(Modifier::BOLD))
        .padding(Padding::horizontal(1));
    let inner_w = w.saturating_sub(4) as usize;
    let filter = p.filter.text();
    let prompt = t!("view.filter_prompt").into_owned();
    let prompt_w = str_width(&prompt) as u16;
    let mut lines = vec![Line::from(vec![Span::styled(prompt, hl(Hl::PickerPrompt)), Span::raw(filter.to_string())])];
    let cursor = p.cursor.min(rows.len().saturating_sub(1));
    // 고른 줄이 보이게 넘긴다
    let top = cursor.saturating_sub(list_h as usize - 1);
    if rows.is_empty() {
        lines.push(Line::styled(format!("  {}", t!("view.picker_none")), dim()));
    }
    for (k, i) in rows.iter().enumerate().skip(top).take(list_h as usize) {
        lines.push(session_line(i, i.session_id == s.session_id, k == cursor, inner_w, true));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(truncate(&t!("view.picker_hint"), inner_w), hl(Hl::FloatHint)));
    f.render_widget(Paragraph::new(lines).block(panel), rect);
    // 거르기 칸에 커서 (한글 조합 자리)
    f.set_cursor_position(Position::new(rect.x + 2 + prompt_w + str_width(filter) as u16, rect.y + 1));
}

fn dim() -> Style {
    hl(Hl::Dim)
}

fn pct(v: Option<f64>) -> String {
    v.map(|x| format!("{:.0}%", x * 100.0)).unwrap_or_else(|| "?".into())
}

/// 머리줄 조각 하나. 폭이 모자라면 `keep`이 낮은 것부터 뺀다. 짧은 모양(`short`)이 있으면 빼기 전에 그것으로 바꾼다
struct HeaderPart {
    spans: Vec<Span<'static>>,
    keep: u8,
    /// (짧은 모양, 그때의 keep): 한도의 남은 시간 괄호를 먼저 뺀다
    short: Option<(Vec<Span<'static>>, u8)>,
}

impl HeaderPart {
    fn new(keep: u8, spans: Vec<Span<'static>>) -> Self {
        Self { spans, keep, short: None }
    }

    fn width(&self) -> usize {
        self.spans.iter().map(|sp| str_width(&sp.content)).sum()
    }
}

/// 머리줄 왼쪽 (로드맵 U-c, 사용자 Claude Code 상태줄과 같은 차례·색): `[모델] | 폴더 | 브랜치 | ctx | ses | wk | eff`.
/// 값은 에이전트가 알려 준 것만 (모르는 칸은 빠진다)
fn header_left(s: &UiState, now: u64) -> Vec<HeaderPart> {
    let st = &s.transcript.status;
    let text = hl(Hl::HeaderText);
    let mut v = vec![];
    if let Some(m) = st.model_name.as_ref().or(st.model.as_ref()) {
        v.push(HeaderPart::new(8, vec![Span::styled(format!("[{m}]"), hl(Hl::HeaderTitle))]));
    }
    let folder = std::path::Path::new(&s.cwd).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| s.cwd.clone());
    if !folder.is_empty() {
        v.push(HeaderPart::new(3, vec![Span::styled(folder, text)]));
    }
    if let Some(Some(b)) = s.git_branch.get(&s.cwd) {
        v.push(HeaderPart::new(4, vec![Span::styled(b.clone(), text)]));
    }
    if let Some(r) = st.context_ratio() {
        // Claude Code 상태줄처럼 0.5에서 올리고 0~100에서 자른다. 색도 보이는 값으로 (검토 R9)
        let ctx = (r * 100.0 + 0.5).floor().clamp(0.0, 100.0) as u64;
        let style = if ctx >= 80 { hl(Hl::UsageHigh) } else { text };
        v.push(HeaderPart::new(8, vec![Span::styled(t!("view.header_ctx", pct = format!("{ctx}%")).into_owned(), style)]));
    }
    let agent = s.sessions.get(&s.session_id).map(|i| i.agent.as_str()).unwrap_or("claude");
    // 코어가 모은 값, 없으면(옛 코어, 올린 직후) 이 세션이 받은 값. (값, 받은 때 초)
    let limits = match s.usage.agents.get(agent) {
        Some(u) => Some((&u.rate_limit, u.ts / 1000)),
        None => st.rate_limit.as_ref().map(|r| (r, st.rate_limit_ts.unwrap_or(0) / 1000)),
    };
    if let Some((r, received)) = limits {
        for name in [crate::usage::FIVE_HOUR, crate::usage::SEVEN_DAY] {
            let Some(w) = crate::usage::window(r, name) else { continue };
            let Some(u) = w.utilization else { continue };
            // 풀리는 때가 지난 창은 낡은 값이라 뺀다 (Claude Code 상태줄과 같다). 쓴 비율은 100%에서 자른다 (같다).
            // 풀리는 때가 없는 옛 기록(U-c 전)은 받은 때에서 창 길이가 지났으면 뺀다 (검토 R6)
            let left = w.resets_at.map(|t| crate::usage::countdown(t, now).map(|l| (t, l)));
            if matches!(left, Some(None)) || (left.is_none() && crate::usage::stale_legacy(name, received, now)) {
                continue;
            }
            let u = Some(u.min(1.0));
            let label = if name == crate::usage::FIVE_HOUR { t!("view.header_ses", pct = pct(u)) } else { t!("view.header_wk", pct = pct(u)) };
            let mut spans = vec![Span::styled(label.into_owned(), hl(crate::usage::status_hl(w.status.as_deref())))];
            let short = spans.clone();
            if let Some(Some((t, left))) = left {
                spans.push(Span::styled(" ", text));
                spans.push(Span::styled(format!("({left})"), hl(crate::usage::reset_hl(t, now))));
                v.push(HeaderPart { spans, keep: 5, short: Some((short, 7)) });
            } else {
                v.push(HeaderPart::new(7, spans));
            }
        }
    }
    // effort: 에이전트가 알려 준 값만 (로드맵 8b3). 모델을 아직 모르면(새 세션은 첫 init보다 effort 답이 먼저 온다) 기다린다: effort는 모델의 값이다
    if let (Some(_), Some(l)) = (&st.model, st.effort.as_ref().and_then(|e| e.level.as_deref())) {
        v.push(HeaderPart::new(5, vec![Span::styled(t!("view.header_eff").into_owned(), text), Span::styled(l.to_string(), hl(crate::usage::effort_hl(l)))]));
    }
    v
}

/// 머리줄 오른쪽 (porchr 것): 찾은 결과·버전 차이·끊김, 권한 모드 · 세션 id · 상태 · sub · 흐름 단계. 세션 이름(남는 칸, 맨 오른쪽)은
/// `draw_header`가 붙인다
fn header_right(s: &UiState) -> Vec<HeaderPart> {
    let st = &s.transcript.status;
    let mut v = vec![];
    // 찾은 결과 (nvim의 `/글  W [1/12]`). 칠하기를 끄면 사라진다
    let found = search_info(s);
    if !found.is_empty() {
        v.push(HeaderPart::new(9, found));
    }
    if let Some(c) = &s.compat {
        v.push(HeaderPart::new(10, vec![Span::styled(c.tag.clone(), hl(Hl::HeaderAlert))]));
    }
    if !s.connected {
        v.push(HeaderPart::new(10, vec![Span::styled(t!("view.header_disconnected").into_owned(), hl(Hl::HeaderAlert))]));
    }
    // 실제 모드(에이전트가 알려 준 것)가 먼저, 아직 모르면 porchr가 넘긴 값. 둘 다 모르면(CLI 설정을 따른다) 글리프 없이 id부터 (porchr-ui#9)
    if let Some(m) = st.permission_mode.clone().or_else(|| s.requested_mode.clone()) {
        let (text, h) = permission_badge(&m);
        v.push(HeaderPart::new(9, vec![Span::styled(text, hl(h))]));
    }
    // 세션 id 8자: 늘, 흐리게, 권한 바로 오른쪽 (porchr-ui#9). 이름이 없어도 id는 여기 한 번만 (이름 칸에 다시 쓰지 않는다)
    v.push(HeaderPart::new(10, vec![Span::styled(crate::sessions::short(&s.session_id), dim())]));
    let state = st.state.unwrap_or(SessionState::Idle);
    let state_hl = match state {
        SessionState::Idle => Hl::StateIdle,
        SessionState::Running => Hl::StateRunning,
        SessionState::AwaitingPermission => Hl::StateWaiting,
        SessionState::Exited | SessionState::Unknown => Hl::StateExited,
    };
    v.push(HeaderPart::new(10, vec![Span::styled(state.name(), hl(state_hl).add_modifier(Modifier::BOLD))]));
    let info = s.sessions.get(&s.session_id);
    // sub면 그 main (로드맵 P4-1, ADR-0018)
    if let Some(main) = info.and_then(|i| i.parent_session_id.as_deref()) {
        v.push(HeaderPart::new(6, vec![Span::styled(t!("view.header_sub", main = crate::sessions::short(main)).into_owned(), hl(Hl::TreeFolder))]));
    }
    // 흐름의 단계면 그 단계 (로드맵 P4-3b, ADR-0036 결정 7). 단계 이름은 에이전트가 정할 수 있어서 길면 줄인다 (검토 R6)
    if let Some((n, name)) = info.and_then(|i| Some((i.flow_step?, i.flow_step_name.clone().unwrap_or_default()))) {
        v.push(HeaderPart::new(6, vec![Span::styled(truncate(&crate::flow_state::step_badge(n, &name), 24), hl(Hl::Info))]));
    }
    v
}

/// 사람에게 보이는 권한 모드 이름: Claude Code 안쪽 값 `default`(stream-json `init`·settings.json·`set_permission_mode` 답)는
/// `manual`로. Claude Code 2.1.327의 `--permission-mode` 고르기와 터미널 모드 줄(`⏸ manual mode on`)이 쓰는 이름이고
/// porchr 처음 실행 창도 manual이다. 기록·프로토콜 값은 받은 그대로 둔다 (표현만 바꾼다)
pub(crate) fn mode_name(mode: &str) -> &str {
    if mode == "default" { "manual" } else { mode }
}

/// 머리줄의 권한 모드 (porchr-ui#9): Claude Code 터미널 모드 줄의 글리프 + 모드 이름 (`⏵⏵ auto`·`⏸ plan`·`⏵⏵ acceptEdits`·`⏵⏵ bypass`·
/// `⏸ manual`(Claude Code의 `default`), 그 밖은 `⏵ <받은 값>`)과 그 색 이름표. 글리프는 아이콘 세트(plain·nerd)와 상관없이 같다
pub(crate) fn permission_badge(mode: &str) -> (String, Hl) {
    let (glyph, name, h) = match mode {
        "auto" => ("⏵⏵", "auto", Hl::PermissionAuto),
        "plan" => ("⏸", "plan", Hl::PermissionPlan),
        "acceptEdits" => ("⏵⏵", "acceptEdits", Hl::PermissionAcceptEdits),
        "bypassPermissions" => ("⏵⏵", "bypass", Hl::PermissionDanger),
        "default" | "manual" => ("⏸", "manual", Hl::PermissionDefault),
        other => ("⏵", other, Hl::PermissionDefault),
    };
    (format!("{glyph} {name}"), h)
}

/// 머리줄 (로드맵 U-c, porchr-ui#9): 왼쪽은 에이전트 값(사용자 Claude Code 상태줄 모양), 오른쪽은 porchr 것과 세션 이름.
/// 턴 진행·답 대기·다른 세션 답 대기·MCP 연결 중은 에이전트 줄에 있다 (ADR-0017). 세션 id 전체·로그인은 세션 정보 창(`session.info`)에.
/// 이름은 이름 앞 출처 아이콘(⑂ ⤷, porchr#10)과 이름(없으면 비운다: id는 오른쪽 조각에 늘 있다). 좁으면 이름이 먼저 준다:
/// 남는 칸이 있으면 30칸까지, 모자라면 8칸까지 줄고, 그래도 모자라 권한·id·상태(keep 9 이상)까지 빼야 하면 이름을 먼저 뺀다.
/// 그 뒤 다른 조각(권한 등)까지 빠져 3칸 이상 남으면 이름이 그 칸을 쓴다: 세션 id와 상태가 아직 보일 때만 (id는 남는다)
fn draw_header(f: &mut Frame, area: Rect, s: &UiState) {
    let width = area.width as usize;
    let mut left = header_left(s, crate::usage::now_secs());
    let mut right = header_right(s);
    let st_name = s.transcript.status.state.unwrap_or(SessionState::Idle).name();
    let info = s.sessions.get(&s.session_id);
    let icon = info.and_then(crate::sessions::origin_icon);
    let title = info.and_then(|i| i.title.clone()).unwrap_or_default();
    // 아이콘 뒤에는 늘 빈칸 (icons.rs: 글리프가 한 칸보다 넓게 그려져도 다음 글자를 덮지 않게)
    let icon_w = icon.map(|ic| str_width(ic) + 1).unwrap_or(0);
    let name_w = icon_w + str_width(&title);
    const LSEP: usize = 3; // " | "
    const RSEP: usize = 3; // " · "
    let mut name_min = name_w.min(8);
    let total = |l: &[HeaderPart], r: &[HeaderPart], name_min: usize| {
        let lw: usize = l.iter().map(HeaderPart::width).sum::<usize>() + LSEP * l.len().saturating_sub(1);
        let rw: usize = r.iter().map(HeaderPart::width).sum::<usize>() + RSEP * r.len().saturating_sub(1);
        let nw = if name_min > 0 { name_min + if r.is_empty() { 0 } else { RSEP } } else { 0 };
        lw + rw + nw + if l.is_empty() { 0 } else { 2 }
    };
    // 줄이기: 짧은 모양이 있으면 그것으로, 없으면 뺀다
    fn shrink(v: &mut Vec<HeaderPart>, i: usize) {
        match v[i].short.take() {
            Some((spans, keep)) => (v[i].spans, v[i].keep) = (spans, keep),
            None => {
                v.remove(i);
            }
        }
    }
    while total(&left, &right, name_min) > width {
        // 가장 덜 중요한 것 (같으면 오른쪽 조각, 그다음 뒤의 것)
        let lmin = left.iter().enumerate().min_by_key(|(i, p)| (p.keep, std::cmp::Reverse(*i)));
        let rmin = right.iter().enumerate().min_by_key(|(i, p)| (p.keep, std::cmp::Reverse(*i)));
        let least = lmin.map(|(_, p)| p.keep).into_iter().chain(rmin.map(|(_, p)| p.keep)).min();
        // 권한·id·상태를 빼기 전에 이름을 뺀다 (porchr-ui#9: 좁으면 이름이 먼저 줄고 id는 남는다)
        if name_min > 0 && least.is_none_or(|k| k >= 9) {
            name_min = 0;
            continue;
        }
        match (lmin.map(|(i, p)| (i, p.keep)), rmin.map(|(i, p)| (i, p.keep))) {
            (Some((li, lk)), Some((_, rk))) if lk < rk => shrink(&mut left, li),
            (_, Some((ri, _))) => shrink(&mut right, ri),
            (Some((li, _)), None) => shrink(&mut left, li),
            (None, None) => break,
        }
    }
    // 이름 칸: 남는 칸(30칸까지). 줄이기에서 이름을 뺐어도(name_min 0) 그 뒤 다른 조각을 빼서 칸이 남았으면 쓴다 (3칸부터). 다만 세션 id나
    // 상태까지 빠졌으면 쓰지 않는다: 이름이 id보다 오래 남지 않게 (검토 N2)
    let kept = |text: &str| right.iter().any(|p| p.spans.iter().any(|sp| sp.content == text));
    let id_and_state = kept(&crate::sessions::short(&s.session_id)) && kept(st_name);
    let sep = if right.is_empty() { 0 } else { RSEP };
    let room = width.saturating_sub(total(&left, &right, 0) + sep).min(30).max(name_min);
    let room = if room < name_w.min(3) || (name_min == 0 && !id_and_state) { 0 } else { room };
    let sep_l = || Span::styled(" | ", hl(Hl::HeaderText));
    let sep_r = || Span::styled(" · ", dim());
    let mut lspans = vec![];
    for (i, p) in left.into_iter().enumerate() {
        if i > 0 {
            lspans.push(sep_l());
        }
        lspans.extend(p.spans);
    }
    let mut rspans = vec![];
    let has_right = !right.is_empty();
    for (i, p) in right.into_iter().enumerate() {
        if i > 0 {
            rspans.push(sep_r());
        }
        rspans.extend(p.spans);
    }
    if name_w > 0 && room > 0 {
        if has_right {
            rspans.push(sep_r());
        }
        let mut name = String::new();
        // 아이콘 뒤에는 이름이 없어도 빈칸 (name_w가 그 칸을 센다)
        if let Some(ic) = icon.filter(|_| room >= icon_w) {
            name.push_str(ic);
            name.push(' ');
        }
        name.push_str(&truncate(&title, room.saturating_sub(str_width(&name))));
        rspans.push(Span::styled(name, dim()));
    }
    f.render_widget(Paragraph::new(Line::from(lspans)), area);
    let rw: usize = rspans.iter().map(|sp| str_width(&sp.content)).sum();
    let rw = rw.min(width) as u16;
    let rect = Rect { x: area.x + area.width - rw, width: rw, ..area };
    f.render_widget(Paragraph::new(Line::from(rspans)), rect);
}

/// 머리줄 오른쪽의 찾은 결과: ` /글 W [3/12]` (돌았으면 W, nvim과 같다)
fn search_info(s: &UiState) -> Vec<Span<'static>> {
    let (Some(f), Some(l), true) = (s.found, &s.last_search, s.hl_on) else { return vec![] };
    let prompt = if l.backward { '?' } else { '/' };
    let mut v = vec![Span::raw("  "), Span::styled(format!("{prompt}{}", truncate(&l.pattern.display(), 24)), dim()), Span::raw(" ")];
    if f.wrapped {
        v.push(Span::styled("W ", hl(Hl::SearchWrap)));
    }
    v.push(Span::raw(format!("[{}/{}]", f.index, f.total)));
    v
}

/// 찾기 줄 (`/글`, 머리줄 자리). 오른쪽은 치는 동안 찾은 결과
fn draw_cmdline(f: &mut Frame, area: Rect, s: &UiState) {
    let Some(cl) = &s.cmdline else { return };
    let text = cl.input.text();
    let right = match (cl.found, text.is_empty() || !s.search_opts.incsearch) {
        (_, true) => String::new(),
        (Some(x), _) => format!(" {}[{}/{}] ", if x.wrapped { "W " } else { "" }, x.index, x.total),
        (None, _) => t!("view.cmdline_not_found").into_owned(),
    };
    let width = area.width as usize;
    let room = width.saturating_sub(str_width(&right) + 2).max(1);
    // 커서 앞 글이 칸을 넘으면 앞을 잘라 커서가 보이게 한다
    let before = &text[..cl.input.cursor()];
    let mut shown_from = 0;
    while str_width(&text[shown_from..cl.input.cursor()]) >= room && shown_from < before.len() {
        shown_from = crate::edit::next(text, shown_from);
    }
    let shown = truncate(&text[shown_from..], room);
    let right_style = if cl.found.is_none() { hl(Hl::NotFound) } else { dim() };
    let used = 1 + str_width(&shown);
    let pad = width.saturating_sub(used + str_width(&right));
    let line = Line::from(vec![
        Span::styled(cl.prompt().to_string(), hl(Hl::CmdlinePrompt)),
        Span::raw(shown),
        Span::raw(" ".repeat(pad)),
        Span::styled(right, right_style),
    ]);
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(line).style(hl(Hl::Normal)), area);
    let col = 1 + str_width(&text[shown_from..cl.input.cursor()]);
    f.set_cursor_position(Position::new(area.x + (col as u16).min(area.width.saturating_sub(1)), area.y));
}

/// 대화 창. 선택한 블록은 왼쪽에 막대를 그리고, 화면 안에 보이게 스크롤한다
/// 대화 창의 화면 줄과 그 줄의 블록 (None이면 블록 사이 빈 줄)
type TranscriptRow = (ScreenRow, Option<usize>);

/// 대화 기록 → 화면 줄. 본문 버퍼(`s.body`, 묶음 D-2)도 다시 만든다. 블록마다 (처음 줄, 끝 줄) 범위도 낸다
fn transcript_rows(s: &mut UiState, w: usize) -> (Vec<TranscriptRow>, Vec<(usize, usize)>) {
    let mut out: Vec<TranscriptRow> = Vec::new();
    let mut ranges = Vec::new();
    let mut b = BodyBuilder::default();
    // 도구 블록 숨기기 (porchr#9): 이어진 숨긴 블록은 맨 앞 블록의 자리 줄 하나, 둘째부터는 줄이 없다
    let cover = s.tool_cover();
    // 마지막으로 줄을 낸 블록 (블록 사이 빈 줄은 그 블록에 든다)
    let mut owner: Option<usize> = None;
    for (i, item) in s.transcript.items.iter().enumerate() {
        if cover[i] == crate::model::Cover::Covered {
            ranges.push((out.len(), out.len()));
            continue;
        }
        if let Some(prev) = owner {
            // 블록 사이 빈 줄 (앞 블록에 든다). 커서가 다른 줄과 같은 열(여백 2칸 뒤)에 서게 장식 폭은 2
            b.row("", 2, None, prev);
            out.push((ScreenRow::plain(Line::raw("")), None));
        }
        owner = Some(i);
        let start = out.len();
        let session_agent = s.sessions.get(&s.session_id).map(|i| i.agent.as_str());
        let cx = Cx { cwd: &s.cwd, sessions: &s.sessions.list, cancel_key: s.key_names.get(&crate::keymap::Action::Cancel).map(String::as_str), session_agent };
        // 에이전트 글·받은 글은 Markdown. 스트리밍 중에는 글이 길어질 때만 다시 그린다
        let mut md = |text: &str| match s.md_cache.get(&i) {
            Some((len, cw, rs)) if *len == text.len() && *cw == w => rs.clone(),
            _ => {
                let rs = crate::markdown::render_rows(text, w, Style::new());
                s.md_cache.insert(i, (text.len(), w, rs.clone()));
                rs
            }
        };
        let rows = match item {
            _ if matches!(cover[i], crate::model::Cover::Head(_)) => {
                let crate::model::Cover::Head(n) = cover[i] else { unreachable!() };
                vec![hidden_tools_row(n)]
            }
            Item::Agent { text, .. } => md(text),
            Item::Message(m) => {
                let mut v = message_head(m, w, &cx);
                v.extend(md(&m.text));
                v
            }
            _ => item_lines(item, w, &cx),
        };
        for r in rows {
            // 앞 2칸은 블록 여백(고른 블록의 ▌)이다
            b.row(&r.content(), r.deco + 2, r.joint.as_deref(), i);
            out.push((r, Some(i)));
        }
        ranges.push((start, out.len()));
    }
    // 본문 커서가 맨 아래 줄이면 새 글을 따라간다 (고르는 중이 아닐 때. 입력창에 있는 동안에도)
    let follow = s.body.visual().is_none();
    s.body.rebuild(b, follow);
    (out, ranges)
}

/// 본문 버퍼를 지금 대화 기록으로 다시 만든다 (찾기·마크가 접힌 블록을 펴고 바로 커서를 옮길 때, jump.rs). 그린 적이 없으면 하지 않는다
pub fn rebuild_body(s: &mut UiState) {
    let w = s.body_view().width;
    if w > 0 {
        let _ = transcript_rows(s, w);
    }
}

/// 블록 하나의 본문 글 ("전부" 편 모양). 찾기가 다 펴지지 않은 블록 안을 찾을 때 쓴다: 전부 펴면 본문 버퍼에 이 글이 그대로 들어간다
pub fn full_text(item: &Item, width: usize, cx: &Cx) -> String {
    let mut it = item.clone();
    it.open_full();
    let mut b = BodyBuilder::default();
    for r in item_lines(&it, width, cx) {
        b.row(&r.content(), r.deco + 2, r.joint.as_deref(), 0);
    }
    b.into_text()
}

fn draw_transcript(f: &mut Frame, area: Rect, s: &mut UiState) {
    let width = area.width.saturating_sub(2) as usize;
    let focused = s.focus == WinName::TRANSCRIPT;
    let h = area.height as usize;
    let view = s.wins.view_mut(crate::wins::WinName::TRANSCRIPT);
    view.height = h;
    view.width = width.max(4);
    let mut top = view.top;
    let (rows, ranges) = transcript_rows(s, width.max(4));
    if rows.is_empty() {
        let keys = format!("{}{}", s.hint(crate::keymap::Action::FocusNext, &t!("view.hint_focus_next")), s.hint(crate::keymap::Action::KeymapList, &t!("view.hint_all_keys")));
        f.render_widget(Paragraph::new(Line::styled(format!("  {}", t!("view.transcript_empty", keys = keys)), dim())), area);
        return;
    }
    // 글자 커서 (플러그인 normal·visual): 커서가 있는 블록이 고른 블록. 커서 위아래에 scrolloff 줄을 남긴다 (입력창과 같다)
    let cursor = s.body_cursor();
    s.sync_selected();
    let max_scroll = rows.len().saturating_sub(h);
    if cursor {
        top = s.body.scroll_for_cursor(top, h, input_scrolloff(h));
    } else if focused {
        // 블록 단위 (내장 키맵): 고른 블록이 다 보이게, 넘치면 처음부터
        if let Some(&(start, end)) = ranges.get(s.selected) {
            if start < top {
                top = start;
            } else if end > top + h {
                top = end.saturating_sub(h).min(start);
            }
        }
        top = top.min(max_scroll);
    } else if let Some(&(start, _)) = s.peek.and_then(|i| ranges.get(i)) {
        // 보드의 미리 보기: 그 블록이 위쪽에 보이게 (앞 몇 줄을 남긴다). 입력창으로 가도 남는다
        top = start.saturating_sub(input_scrolloff(h)).min(max_scroll);
    } else if s.body_follow {
        // 입력 중에는 맨 아래(새 글)를 보여 준다
        top = max_scroll;
    } else {
        // 대화 창에서 맨 아래가 아닌 곳을 보다 나왔다: 그 자리를 지킨다 (보내면 다시 맨 아래)
        top = top.min(max_scroll);
    }
    s.wins.view_mut(crate::wins::WinName::TRANSCRIPT).top = top;
    if focused || s.peek.is_some() {
        s.body_follow = top >= max_scroll;
    }
    let peek = if focused { None } else { s.peek };
    // 고른 범위(뒤집기)와 방금 복사한 곳(잠깐 노랑)
    // 블록 visual은 화면 줄마다 네모 (로드맵 T-2c)
    let block = focused && s.body.block_rect().is_some();
    let visual = if focused && !block { s.body.visual_range().map(|(a, b, line)| (a, if line { b + 1 } else { b })) } else { None };
    let flash = s.body.flash.filter(|(_, _, t)| t.elapsed() < FLASH).map(|(a, b, _)| (a, b));
    let flash_style = hl(Hl::Yank);
    // 찾은 곳 (보이는 곳만 찾는다). 커서가 처음에 있는 것은 CurSearch
    let found: Vec<(usize, usize)> = match (s.hl_pattern(), s.body.visible_range(top, h)) {
        (Some(p), Some((a, b))) => crate::search::find_in(s.body.text(), a, b, &p),
        _ => vec![],
    };
    let cur_found = if focused && cursor { found.iter().find(|(a, _)| *a == s.body.cursor()).copied() } else { None };
    // 링크 칸 (로드맵 U-h): (화면 줄, 블록, 줄의 링크들). 줄을 그린 뒤 그 칸을 남긴다
    let mut row_links: Vec<(u16, usize, Vec<crate::wrap::RowLink>)> = vec![];
    let want_links = s.hyperlinks.is_some();
    let visible: Vec<Line> = rows
        .into_iter()
        .enumerate()
        .skip(top)
        .take(h)
        .map(|(ri, (row, item))| {
            if want_links && !row.links.is_empty() {
                if let Some(i) = item {
                    row_links.push(((ri - top) as u16, i, row.links.clone()));
                }
            }
            let gutter = match item {
                None => Span::raw(""),
                Some(i) if (focused && i == s.selected) || peek == Some(i) => Span::styled("▌ ", hl(Hl::BlockBar)),
                Some(_) => Span::raw("  "),
            };
            // 줄의 스타일(`Line::styled`, 사용자 글 바탕)은 그 줄에 그대로 둔다. 바탕이 있으면 남은 칸까지 칠한다 (사용자 글, porchr-ui#8)
            let line_style = row.line.style;
            let used = 2 + str_width(&row.line.spans.iter().map(|sp| sp.content.as_ref()).collect::<String>());
            let mut spans = vec![gutter];
            spans.extend(row.line.spans);
            if line_style.bg.is_some() && used < area.width as usize {
                spans.push(Span::raw(" ".repeat(area.width as usize - used)));
            }
            let mut line = Line::from(spans).style(line_style);
            for &(a, b) in &found {
                let style = if Some((a, b)) == cur_found { hl(Hl::CurSearch) } else { hl(Hl::Search) };
                if let Some(cols) = s.body.cols(ri, a, b) {
                    line = paint(line, cols, style);
                }
            }
            let blocked = if block { s.body.block_span(ri) } else { None };
            for (range, style) in [(flash, flash_style), (visual, hl(Hl::Visual)), (blocked, hl(Hl::Visual))] {
                if let Some(cols) = range.and_then(|(a, b)| s.body.cols(ri, a, b)) {
                    line = paint(line, cols, style);
                }
            }
            line
        })
        .collect();
    f.render_widget(Paragraph::new(visible), area);
    // 블록 여백("▌ "·"  ")은 2칸
    for (dy, item, links) in row_links {
        record_links(f.buffer_mut(), area, area.y + dy, area.x + 2, item, &links, &mut s.link_cells);
    }
    if cursor {
        let p = s.body.cursor();
        let r = s.body.row_of(p);
        if r >= top && r < top + h {
            let col = (s.body.col_of(p) as u16).min(area.width.saturating_sub(1));
            f.set_cursor_position(Position::new(area.x + col, area.y + (r - top) as u16));
        }
    }
}

fn tool_view(t: &ToolCallUpdate) -> ToolView<'_> {
    ToolView { name: t.name.as_deref(), kind: t.kind, raw_input: t.raw_input.as_ref(), diffs: &[] }
}

/// 권한 요청의 제목: 도구 제목, 없으면 도구 이름
fn permission_title(t: &ToolCallUpdate, cwd: &str) -> String {
    let title = t.title.clone().or_else(|| t.name.clone()).unwrap_or_else(|| "?".into());
    shorten(&title, cwd)
}

/// 권한 요청에서 무엇을 하려는가. diff는 ToolCallUpdate의 content에 있다
fn permission_detail(t: &ToolCallUpdate) -> String {
    let diffs: Vec<porchr_proto::Diff> = t
        .content
        .iter()
        .flatten()
        .filter_map(|c| match c {
            porchr_proto::ToolCallContent::Diff(d) => Some(d.clone()),
            _ => None,
        })
        .collect();
    ToolView { diffs: &diffs, ..tool_view(t) }.detail()
}

/// 답 창의 내용. 본문(계획 글 등)은 높이가 모자라면 줄여서 넘기며 본다
struct AskView {
    title: String,
    body: Vec<Line<'static>>,
    /// 답 줄, 쓰기 칸, 안내
    rest: Vec<Line<'static>>,
    /// 쓰기 칸의 커서 (rest 안의 줄, 칸)
    cursor: Option<(usize, usize)>,
}

fn ask_style(selected: bool) -> Style {
    if selected {
        hl(Hl::AskSelected)
    } else {
        Style::new()
    }
}

/// 답 줄 하나의 이름과 설명
fn row_text(ask: &Ask, st: &AskState, row: Row) -> (String, Option<String>) {
    let field = st.field(ask).map(|(_, p)| p);
    match (ask, row) {
        // 흐름의 문 "고쳐서 승인"은 무엇을 하는지 (보고 파일을 $EDITOR로)
        (Ask::Permission(p), Row::Option(i)) if flow_gate(p).is_some() && p.options[i].option_id == crate::model::FLOW_GATE_EDIT => {
            (p.options[i].name.clone(), Some(t!("view.flow_gate_edit_desc").into_owned()))
        }
        (Ask::Permission(p), Row::Option(i)) => (p.options[i].name.clone(), None),
        (Ask::Permission(_), Row::RejectWithMessage(_)) => (t!("view.ask_reject_with_message").into_owned(), None),
        (_, Row::Choice(i)) => {
            let o = field.map(|p| &p.options()[i]);
            (o.map(|o| o.title.clone()).unwrap_or_default(), o.and_then(|o| o.description.clone()))
        }
        (_, Row::Other) => (t!("view.ask_other").into_owned(), None),
        (_, Row::Write) => match field {
            Some(ElicitationProperty::Number(n)) => (t!("view.ask_write_number").into_owned(), number_range(n.minimum, n.maximum)),
            _ => (t!("view.ask_write").into_owned(), None),
        },
        (_, Row::Skip) => (t!("view.ask_skip").into_owned(), None),
        (_, Row::Decline) => (t!("view.ask_decline").into_owned(), Some(t!("view.ask_decline_desc").into_owned())),
        _ => ("?".into(), None),
    }
}

fn number_range(min: Option<f64>, max: Option<f64>) -> Option<String> {
    let d = |v: f64| porchr_proto::ElicitationValue::Number(v).display();
    match (min, max) {
        (Some(a), Some(b)) => Some(format!("{}~{}", d(a), d(b))),
        (Some(a), None) => Some(t!("view.range_min", min = d(a)).into_owned()),
        (None, Some(b)) => Some(t!("view.range_max", max = d(b)).into_owned()),
        _ => None,
    }
}

fn ask_view(s: &UiState, width: usize) -> Option<AskView> {
    let ask = s.transcript.pending.first()?;
    let st = s.ask.as_ref()?;
    let focused = s.focus == WinName::PERMISSION;
    let width = width.max(8);
    let more = if s.transcript.pending.len() > 1 { t!("view.ask_more", n = s.transcript.pending.len() - 1).into_owned() } else { String::new() };
    let mut body = vec![];
    let title = match ask {
        Ask::Permission(p) if ask.is_plan() => {
            body.push(Line::styled(t!("view.plan_wants_approval").into_owned(), Style::new().add_modifier(Modifier::BOLD)));
            let plan = permission_text(p).unwrap_or_default();
            body.extend(crate::markdown::render(&plan, width, Style::new()));
            t!("view.plan_title", more = more).into_owned()
        }
        // 흐름 넘기기의 사용자의 문 (ADR-0036 결정 3, 로드맵 P4-3b): 코어가 붙인 제목(앞뒤 단계)과 보고 전부(Markdown), 보고 파일 자리.
        // 길면 계획 글처럼 넘기며 본다. 보고를 고치려면 "고쳐서 승인"($EDITOR로 보고 파일)
        Ask::Permission(p) if flow_gate(p).is_some() => {
            let path = flow_gate(p).map(|g| g.report_path.to_string()).unwrap_or_default();
            body.extend(prefixed("", &permission_title(&p.tool_call, &s.cwd), width, Style::new(), Style::new().add_modifier(Modifier::BOLD)));
            // 승인하면 넘어가는 것은 그때의 보고 파일 글이다: 요청 뒤에 파일을 고쳤으면 그 글을 보인다 (검토 R2, PHILOSOPHY 3)
            let asked = permission_text(p).unwrap_or_default();
            let report = match s.gate_file.as_ref().filter(|(fp, _)| *fp == path) {
                Some((_, now)) if now.trim_end() != asked.trim_end() => {
                    body.extend(styled_lines(&t!("view.flow_gate_changed"), width, hl(Hl::Warn)));
                    now.clone()
                }
                _ => asked,
            };
            body.extend(crate::markdown::render(&report, width, Style::new()));
            body.extend(styled_lines(&t!("view.flow_gate_file", path = home_short(&path)), width, dim()));
            t!("view.flow_gate_title", more = more).into_owned()
        }
        // 잡아 둔 우편함 글 (받는 세션이 우회 모드, 로드맵 P4-2b): 코어가 붙인 제목(보낸 세션)과 글 전부. 길면 계획 글처럼 넘기며 본다
        Ask::Permission(p) if held_from(p).is_some() => {
            body.extend(prefixed("", &permission_title(&p.tool_call, &s.cwd), width, Style::new(), Style::new().add_modifier(Modifier::BOLD)));
            body.extend(styled_lines(&permission_text(p).unwrap_or_default(), width, Style::new()));
            t!("view.held_title", more = more).into_owned()
        }
        Ask::Permission(p) => {
            body.extend(prefixed("", &permission_title(&p.tool_call, &s.cwd), width, Style::new(), Style::new().add_modifier(Modifier::BOLD)));
            let detail = permission_detail(&p.tool_call);
            let mut d = styled_lines(&detail, width, dim());
            if d.len() > 4 {
                let extra = d.len() - 3;
                d.truncate(3);
                d.push(Line::styled(t!("view.permission_more_lines", n = extra).into_owned(), dim()));
            }
            if !detail.is_empty() {
                body.extend(d);
            }
            t!("view.permission_title", more = more).into_owned()
        }
        Ask::Question(q) => {
            let n = q.requested_schema.properties.len();
            if let Some((_, prop)) = st.field(ask) {
                let head = match prop.title() {
                    Some(t) if n > 1 => t!("view.question_n_title", i = st.question + 1, n = n, title = t).into_owned(),
                    Some(t) => t.to_string(),
                    None if n > 1 => t!("view.question_n", i = st.question + 1, n = n).into_owned(),
                    None => t!("view.question").into_owned(),
                };
                body.push(Line::styled(head, hl(Hl::Asking)));
                body.extend(prefixed("", prop.description().unwrap_or(""), width, Style::new(), Style::new().add_modifier(Modifier::BOLD)));
                if let Some(hint) = prop.meta().and_then(|m| m.pointer("/porchr/hint")).and_then(|h| h.as_str()) {
                    body.extend(styled_lines(hint, width, dim()));
                }
                if matches!(prop, ElicitationProperty::Array(_)) {
                    body.push(Line::styled(t!("view.question_multi").into_owned(), dim()));
                }
            }
            t!("view.question_title", more = more).into_owned()
        }
    };
    let mut rest = vec![Line::raw("")];
    let multi = matches!(st.field(ask), Some((_, ElicitationProperty::Array(_))));
    let rows = st.rows(ask);
    for (i, &row) in rows.iter().enumerate() {
        let selected = i == st.cursor && st.text.is_none();
        let mark = if selected && focused { "❯ " } else { "  " };
        let check = match row {
            Row::Choice(j) if multi => if st.checked.contains(&j) { "[x] " } else { "[ ] " },
            _ => "",
        };
        let (label, desc) = row_text(ask, st, row);
        let head = format!("{mark}{}. {check}", i + 1);
        let text = match &desc {
            Some(d) => format!("{label}  {d}"),
            None => label.clone(),
        };
        let lines = prefixed(&head, &text, width, ask_style(selected), ask_style(selected));
        // 설명은 흐리게: 첫 줄의 이름 뒤를 나눠 그리지 않고, 설명만 있는 줄은 통째로 흐리게
        for (k, mut l) in lines.into_iter().enumerate() {
            if k > 0 && desc.is_some() && !selected {
                l = l.style(dim());
            }
            rest.push(l);
        }
    }
    let mut cursor = None;
    if let Some(entry) = &st.text {
        let label = match entry.purpose {
            TextPurpose::RejectMessage(_) => t!("view.text_reject_reason"),
            TextPurpose::Other => t!("view.text_other"),
            TextPurpose::Answer => t!("view.text_answer"),
        };
        rest.push(Line::styled(t!("view.text_hint", label = label).into_owned(), dim()));
        let (lines, (crow, ccol)) = entry.input.layout(width.saturating_sub(2).max(2));
        let start = rest.len();
        for (k, l) in lines.iter().enumerate() {
            let head = if k == 0 { "› " } else { "  " };
            rest.push(Line::from(vec![Span::styled(head, hl(Hl::AskHint)), Span::raw(l.clone())]));
        }
        cursor = Some((start + crow, 2 + ccol));
    }
    if let Some(w) = &st.warning {
        rest.extend(styled_lines(w, width, hl(Hl::Warn)));
    }
    let hint = if !focused {
        t!("view.ask_waits", hint = s.hint(crate::keymap::Action::AskFocus, &t!("view.key_answer_pane"))).into_owned()
    } else if st.text.is_some() {
        t!("view.ask_text_hint").into_owned()
    } else {
        let mut h = vec![t!("view.ask_hint_choose", n = rows.len().min(9))];
        if multi {
            h.push(t!("view.ask_hint_check"));
        } else {
            h.push(t!("view.ask_hint_confirm"));
        }
        if AskState::question_count(ask) > 1 {
            h.push(t!("view.ask_hint_questions"));
        }
        if ask.is_plan() {
            h.push(t!("view.ask_hint_plan"));
        } else if ask.permission().is_some_and(|p| held_from(p).is_some()) {
            h.push(t!("view.ask_hint_held"));
        } else if ask.permission().is_some_and(|p| flow_gate(p).is_some()) {
            h.push(t!("view.ask_hint_flow"));
        }
        h.push(t!("view.ask_hint_leave"));
        h.join(" · ")
    };
    rest.extend(styled_lines(&hint, width, hl(Hl::AskHint)));
    Some(AskView { title, body, rest, cursor })
}

fn draw_ask(f: &mut Frame, area: Rect, s: &mut UiState, v: AskView) {
    let focused = s.focus == WinName::PERMISSION;
    let border = if focused { hl(Hl::AskBorder).add_modifier(Modifier::BOLD) } else { hl(Hl::AskBorder) };
    let panel = Panel::bordered().title(v.title.clone()).border_style(border).padding(Padding::horizontal(1));
    let inner_h = area.height.saturating_sub(2) as usize;
    // 본문은 남는 높이만큼. 넘치면 넘기며 본다 (PgUp/PgDn)
    let body_h = inner_h.saturating_sub(v.rest.len()).min(v.body.len());
    let max_scroll = v.body.len().saturating_sub(body_h);
    let scroll = match s.ask.as_mut() {
        Some(st) => {
            st.body_scroll = st.body_scroll.min(max_scroll);
            st.body_scroll
        }
        None => 0,
    };
    let mut lines: Vec<Line> = v.body.into_iter().skip(scroll).take(body_h).collect();
    if max_scroll > 0 && body_h > 0 {
        let shown_end = scroll + body_h;
        if let Some(last) = lines.last_mut() {
            *last = Line::styled(t!("view.ask_body_more", shown = shown_end, all = shown_end + max_scroll - scroll).into_owned(), dim());
        }
    }
    let rest_start = lines.len();
    lines.extend(v.rest);
    let lines: Vec<Line> = lines.into_iter().take(inner_h).collect();
    f.render_widget(Paragraph::new(lines).block(panel), area);
    if focused {
        if let Some((row, col)) = v.cursor {
            let y = rest_start + row;
            if y < inner_h {
                // 한글 조합 중인 글자는 터미널이 이 자리에 그린다
                f.set_cursor_position(Position::new(area.x + 2 + col as u16, area.y + 1 + y as u16));
            }
        }
    }
}

/// 바닥 줄 안내. 폭이 모자라면 중요한 것부터 넣고, 보여 줄 때는 원래 순서로 둔다
fn fit_hints<S: AsRef<str>>(items: &[(u8, S)], width: usize) -> String {
    let mut by_priority: Vec<usize> = (0..items.len()).collect();
    by_priority.sort_by_key(|&i| items[i].0);
    let mut chosen = vec![false; items.len()];
    let mut used = 0;
    for i in by_priority {
        let w = str_width(items[i].1.as_ref()) + if used == 0 { 0 } else { 3 };
        if used + w <= width {
            chosen[i] = true;
            used += w;
        }
    }
    items.iter().zip(chosen).filter(|(_, c)| *c).map(|((_, s), _)| s.as_ref()).collect::<Vec<_>>().join(" · ")
}

/// 입력창. 제목에 모드와 누르는 중인 키(vim showcmd: `d2`), visual로 고른 글은 뒤집어 칠한다
fn draw_input(f: &mut Frame, area: Rect, s: &UiState, lines: &[crate::input::MarkedLine], (crow, ccol): (usize, usize), top: usize) {
    let focused = s.focus == WinName::INPUT;
    let border = if focused { hl(Hl::WinBorder) } else { hl(Hl::WinBorderNC) };
    let mode = s.mode_label.as_ref().map(|m| format!(" · {m}")).unwrap_or_default();
    let showcmd = s.showcmd.as_ref().filter(|_| focused).map(|k| format!(" · {k}")).unwrap_or_default();
    let title = t!("view.input_title", mode = mode, showcmd = showcmd).into_owned();
    let visible_h = (area.height.saturating_sub(2)) as usize;
    let shown: Vec<Line> = lines
        .iter()
        .skip(top)
        .take(visible_h)
        .map(|l| {
            Line::from(
                l.iter()
                    .map(|(t, m)| {
                        let style = match m {
                            Mark::Visual => hl(Hl::Visual),
                            Mark::CurSearch if focused => hl(Hl::CurSearch),
                            Mark::Search | Mark::CurSearch => hl(Hl::Search),
                            Mark::None => Style::new(),
                        };
                        Span::styled(t.clone(), style)
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    f.render_widget(Paragraph::new(shown).block(Panel::bordered().title(title).border_style(border)), area);
    // 흐린 글 (커서 자리부터): 인자 힌트(`/compact ` 뒤), 낱말의 남은 글자, 다음 질문 추천(빈 입력창). Claude Code와 같다.
    // 다음 질문 추천은 입력창에 있지 않아도 보이고, 첫 줄만 (넘치면 …)
    if let Some((kind, ghost)) = s.input_ghost() {
        let shown = focused || kind == crate::complete::GhostKind::Suggestion;
        let x = area.x + 1 + ccol as u16;
        let right = area.x + area.width.saturating_sub(1);
        if shown && crow >= top && crow - top < visible_h && x < right {
            let w = (right - x) as usize;
            let mut text = ghost.lines().next().unwrap_or("").to_string();
            if ghost.lines().nth(1).is_some() {
                text.push('…');
            }
            let rect = Rect { x, y: area.y + 1 + (crow - top) as u16, width: w as u16, height: 1 };
            f.render_widget(Paragraph::new(Line::styled(truncate(&text, w), hl(Hl::ComplHint))), rect);
        }
    }
    if focused {
        // 한글 조합 중인 글자는 터미널이 이 자리에 그린다
        f.set_cursor_position(Position::new(area.x + 1 + ccol as u16, area.y + 1 + (crow - top) as u16));
    }
}

/// 자동완성 창 (blink.cmp 모양): 바꿀 낱말의 첫 글자와 줄을 맞춰 커서 줄 위에, 자리가 없으면 아래에. 최대 10줄.
/// 슬래시 명령은 `/이름  인자 힌트  설명`, 낱말은 `낱말  출처`. 고른 슬래시 명령의 설명 창은 오른쪽(없으면 왼쪽·위)에
fn draw_completion(f: &mut Frame, area: Rect, s: &UiState, cursor: Position, input: Rect) {
    use crate::complete::{Kind, MAX_ROWS};
    let Some(m) = &s.completion else { return };
    if area.width < 20 || area.height < 6 {
        return;
    }
    let max_inner = (area.width as usize).saturating_sub(4).min(90);
    // 칸 폭: 이름(별칭 포함) · 힌트 · 설명(남는 것)
    let alias = |e: &crate::complete::Entry| e.via_alias.as_ref().map(|a| format!(" ({a})")).unwrap_or_default();
    // 이름 앞 글자: 슬래시 명령 `/`, 파일 `@`. 파일 경로는 길어서 창 폭까지
    let mark = match m.kind {
        Kind::Slash => "/",
        Kind::File => "@",
        Kind::Word => "",
    };
    let label_max = if m.kind == Kind::File { max_inner.saturating_sub(3).max(8) } else { 32 };
    let label_w = m.entries.iter().map(|e| str_width(&e.label) + str_width(&alias(e)) + mark.len()).max().unwrap_or(1).min(label_max);
    let (hint_w, extra_w) = match m.kind {
        Kind::Slash => {
            let hint_w = m.entries.iter().filter_map(|e| e.hint.as_deref()).map(str_width).max().unwrap_or(0).min(22);
            let desc_w = m.entries.iter().map(|e| str_width(e.desc.lines().next().unwrap_or(""))).max().unwrap_or(0);
            let used = 1 + label_w + if hint_w > 0 { 2 + hint_w } else { 0 } + 2 + 1;
            (hint_w, desc_w.min(max_inner.saturating_sub(used)).min(48))
        }
        // 낱말 출처 칸은 가장 긴 출처 이름 폭 (한국어는 모두 4칸, 영어는 History가 7칸: 검토 R2)
        Kind::Word => (0, crate::complete::Source::ALL.iter().map(|s| str_width(&s.label())).max().unwrap_or(4)),
        Kind::File => (0, 0),
    };
    // 파일 후보의 기준 폴더가 세션 폴더와 다르면 제목에 (Claude Code는 에이전트가 cd한 폴더 기준으로 후보를 낸다).
    // 창은 제목이 들어가게 넓히고(창 폭까지), 그래도 넘치면 폴더 앞을 줄인다
    let dir_title = m.dir.as_deref().filter(|_| m.kind == Kind::File).map(|d| {
        let rest = str_width(&t!("view.completion_dir", dir = ""));
        t!("view.completion_dir", dir = truncate_left(d, max_inner.saturating_sub(rest).max(4))).into_owned()
    });
    let title_w = dir_title.as_deref().map(str_width).unwrap_or(0).min(max_inner);
    let inner = (1 + label_w + if hint_w > 0 { 2 + hint_w } else { 0 } + if extra_w > 0 { 2 + extra_w } else { 0 } + 1).min(max_inner).max(8).max(title_w);
    let rows = m.entries.len().min(MAX_ROWS);
    let (w, h) = (inner as u16 + 2, rows as u16 + 2);
    // 이름 첫 글자를 바꿀 낱말 첫 글자에 맞춘다 (테두리 한 칸, 빈칸 한 칸, 슬래시는 `/`부터)
    let keyword_w = str_width(s.input.text().get(m.start..s.input.cursor().max(m.start)).unwrap_or(""));
    let anchor = cursor.x.saturating_sub(keyword_w as u16);
    let x = anchor.saturating_sub(2).max(area.x).min((area.x + area.width).saturating_sub(w));
    // 커서가 입력창 첫 줄이면 입력창 테두리(제목: 모드) 위에 둔다. 아래 줄이면 바로 위 줄들을 덮는다 (blink와 같다)
    let bottom = if cursor.y == input.y + 1 { input.y } else { cursor.y };
    let y = if bottom >= area.y + h { bottom - h } else { (cursor.y + 1).min((area.y + area.height).saturating_sub(h)) };
    let rect = Rect { x, y, width: w, height: h };
    clear_rect(f, area, rect);
    let mut lines = vec![];
    for (i, e) in m.entries.iter().enumerate().skip(m.top).take(rows) {
        let sel = m.selected == Some(i);
        let pick = |st: Style| if sel { hl(Hl::Pmenu).patch(hl(Hl::PmenuSel)).patch(st) } else { hl(Hl::Pmenu).patch(st) };
        let mut spans = vec![Span::styled(" ", pick(Style::new()))];
        let mut used = 1;
        if !mark.is_empty() {
            spans.push(Span::styled(mark, pick(Style::new())));
            used += mark.len();
        }
        // 창보다 긴 경로는 앞을 줄인다 (파일 이름이 보이게)
        let room = label_w.saturating_sub(mark.len());
        // 앞 줄이기는 파일만 (슬래시 명령·낱말은 전처럼 뒤를 자른다: `plugin:skill`의 앞이 가려지지 않게, 검토 R12)
        let (label, skip) = if m.kind == Kind::File && str_width(&e.label) > room && room > 1 {
            let chars: Vec<char> = e.label.chars().collect();
            let mut w = 1;
            let mut from = chars.len();
            while from > 0 && w + str_width(&chars[from - 1].to_string()) <= room {
                from -= 1;
                w += str_width(&chars[from].to_string());
            }
            (format!("…{}", chars[from..].iter().collect::<String>()), Some(from))
        } else {
            (e.label.clone(), None)
        };
        for (j, c) in label.chars().enumerate() {
            let at = match skip {
                Some(_) if j == 0 => usize::MAX,
                Some(from) => j - 1 + from,
                None => j,
            };
            let st = if e.matched.contains(&at) { hl(Hl::PmenuMatch) } else { Style::new() };
            spans.push(Span::styled(c.to_string(), pick(st)));
        }
        used += str_width(&label);
        let a = alias(e);
        if !a.is_empty() {
            spans.push(Span::styled(a.clone(), pick(hl(Hl::PmenuExtra))));
            used += str_width(&a);
        }
        let pad = |used: &mut usize, to: usize, spans: &mut Vec<Span<'static>>| {
            if *used < to {
                spans.push(Span::styled(" ".repeat(to - *used), pick(Style::new())));
                *used = to;
            }
        };
        let extra = match m.kind {
            Kind::Slash => e.desc.lines().next().unwrap_or("").to_string(),
            Kind::Word => e.source.map(|s| s.label().to_string()).unwrap_or_default(),
            Kind::File => String::new(),
        };
        if hint_w > 0 {
            pad(&mut used, 1 + label_w + 2, &mut spans);
            let hint = truncate(e.hint.as_deref().unwrap_or(""), hint_w);
            used += str_width(&hint);
            spans.push(Span::styled(hint, pick(hl(Hl::PmenuExtra))));
        }
        if extra_w > 0 && inner > used + 2 {
            let col = 1 + label_w + if hint_w > 0 { 2 + hint_w } else { 0 } + 2;
            pad(&mut used, col.min(inner), &mut spans);
            let room = inner.saturating_sub(used + 1);
            let t = truncate(&extra, room);
            used += str_width(&t);
            spans.push(Span::styled(t, pick(hl(Hl::PmenuExtra))));
        }
        pad(&mut used, inner, &mut spans);
        lines.push(Line::from(spans));
    }
    let count = match m.selected {
        Some(i) => format!(" {}/{} ", i + 1, m.entries.len()),
        None => format!(" {} ", m.entries.len()),
    };
    let mut panel = Panel::bordered().border_style(hl(Hl::PmenuBorder)).title_bottom(Line::from(count).right_aligned()).style(hl(Hl::Pmenu));
    if let Some(t) = dir_title {
        panel = panel.title(Line::from(t).left_aligned());
    }
    // 글 가운데는 스킬만 보인다 (내장 명령은 글 맨 앞에서만 돈다)
    if m.mid && m.entries.iter().all(|e| e.skill) {
        panel = panel.title_bottom(Line::from(t!("view.completion_skills").into_owned()).left_aligned());
    }
    f.render_widget(Paragraph::new(lines).block(panel), rect);
    if m.docs_visible() {
        if let Some(e) = m.current() {
            draw_completion_docs(f, area, rect, e, m.docs_scroll);
        }
    }
}

/// 슬래시 명령 설명 창: 설명 전체, 인자 힌트, 별칭. 자동완성 창 오른쪽(자리가 없으면 왼쪽, 그다음 위)에 아래를 맞춘다
fn draw_completion_docs(f: &mut Frame, area: Rect, menu: Rect, e: &crate::complete::Entry, scroll: usize) {
    // 떠 있는 창은 양옆 한 칸을 지우니(clear_rect) 자동완성 창과 한 칸 띄운다
    let room_right = (area.x + area.width).saturating_sub(menu.x + menu.width + 1) as usize;
    let room_left = menu.x.saturating_sub(area.x + 1) as usize;
    let w = 50usize.min((area.width as usize).saturating_sub(2));
    let (x, w) = if room_right >= 26 {
        (menu.x + menu.width + 1, w.min(room_right))
    } else if room_left >= 26 {
        let w = w.min(room_left);
        (menu.x - 1 - w as u16, w)
    } else {
        (menu.x, w.min((area.x + area.width - menu.x) as usize))
    };
    let inner = w.saturating_sub(4).max(8);
    let mut text: Vec<Line> = vec![];
    let no_desc = t!("view.completion_no_desc");
    let desc = if e.desc.is_empty() { &*no_desc } else { e.desc.as_str() };
    for l in desc.lines() {
        text.extend(wrap(l, inner).into_iter().map(|t| Line::styled(t, hl(Hl::Pmenu))));
    }
    if let Some(h) = &e.hint {
        text.push(Line::raw(""));
        text.extend(wrap(&t!("view.completion_args", hint = h), inner).into_iter().map(|t| Line::styled(t, hl(Hl::PmenuExtra))));
    }
    if !e.aliases.is_empty() {
        text.extend(wrap(&t!("view.completion_aliases", aliases = e.aliases.join(", ")), inner).into_iter().map(|t| Line::styled(t, hl(Hl::PmenuExtra))));
    }
    let max_h = 14usize.min((area.height as usize).saturating_sub(2));
    let body_h = text.len().min(max_h.saturating_sub(2)).max(1);
    let scroll = scroll.min(text.len().saturating_sub(body_h));
    let h = body_h as u16 + 2;
    let (x, y) = if room_right >= 26 || room_left >= 26 {
        (x, (menu.y + menu.height).saturating_sub(h).max(area.y))
    } else if menu.y >= area.y + h {
        (x, menu.y - h)
    } else {
        return;
    };
    let rect = Rect { x, y, width: w as u16, height: h };
    clear_rect(f, area, rect);
    let more = if text.len() > body_h { format!(" {}/{} ", scroll + body_h, text.len()) } else { String::new() };
    let panel = Panel::bordered()
        .border_style(hl(Hl::PmenuBorder))
        .title(format!(" /{} ", e.label))
        .title_bottom(Line::from(more).right_aligned())
        .padding(Padding::horizontal(1))
        .style(hl(Hl::Pmenu));
    f.render_widget(Paragraph::new(text.into_iter().skip(scroll).take(body_h).collect::<Vec<_>>()).block(panel), rect);
}

/// 바닥 안내 줄 (알림은 알림 창에 뜬다)
fn draw_footer(f: &mut Frame, area: Rect, s: &UiState) {
    let line = match () {
        _ if !s.connected => Line::styled(
            fit_hints(
                &[(0, t!("view.footer_disconnected")), (2, t!("view.footer_retrying")), (1, t!("view.footer_restart_core")), (1, t!("view.footer_quit"))],
                area.width as usize,
            ),
            hl(Hl::ErrorMsg),
        ),
        _ if s.focus == WinName::PERMISSION && s.hints.is_none() => Line::styled(
            fit_hints(
                &[(0, t!("view.footer_answer_pane")), (1, t!("view.footer_leave")), (2, t!("view.footer_elsewhere")), (3, t!("view.footer_stop")), (1, t!("view.footer_quit"))],
                area.width as usize,
            ),
            dim(),
        ),
        _ if s.hints.is_some() => {
            // 플러그인 모드: 이 모드에 묶인 키를 정의한 순서대로 보여 준다
            let hints = s.hints.as_ref().expect("있다");
            let mut items: Vec<(u8, &str)> = hints.iter().enumerate().map(|(i, h)| (i.min(200) as u8, h.as_str())).collect();
            // 플러그인이 설명을 따로 주지 않은 줄과 같은 모양 (`키 동작 이름표`): 이미 있으면 더하지 않는다
            let quit = s.key_name(crate::keymap::Action::Quit).map(|k| format!("{k} {}", crate::keymap::Action::Quit.label()));
            if let Some(q) = &quit {
                if !hints.iter().any(|h| h == q) {
                    items.push((0, q));
                }
            }
            Line::styled(fit_hints(&items, area.width as usize), dim())
        }
        _ => {
            // (중요도, 안내). 숫자가 작을수록 먼저 넣는다
            let items: Vec<(u8, std::borrow::Cow<'static, str>)> = match s.focus {
                WinName::INPUT => vec![
                    (0, t!("view.footer_send")),
                    (4, t!("view.footer_newline")),
                    (2, t!("view.footer_to_transcript")),
                    (5, t!("view.footer_clear")),
                    (3, t!("view.footer_stop")),
                    (6, t!("view.footer_sessions")),
                    (7, t!("view.footer_new_session")),
                    (8, t!("view.footer_tree")),
                    (1, t!("view.footer_quit")),
                ],
                WinName::TRANSCRIPT => vec![
                    (0, t!("view.footer_blocks")),
                    (3, t!("view.footer_first_last")),
                    (2, t!("view.footer_fold")),
                    (1, t!("view.footer_to_input")),
                    (4, t!("view.footer_stop")),
                    (1, t!("view.footer_quit")),
                ],
                WinName::PERMISSION => vec![
                    (0, t!("view.footer_choose")),
                    (0, t!("view.footer_confirm")),
                    (1, t!("view.footer_leave")),
                    (1, t!("view.footer_elsewhere")),
                    (2, t!("view.footer_stop")),
                ],
                WinName::TREE => vec![
                    (0, t!("view.footer_choose")),
                    (0, t!("view.footer_open")),
                    (2, t!("view.footer_delete")),
                    (1, t!("view.footer_to_input")),
                    (3, t!("view.footer_close_tree")),
                    (1, t!("view.footer_quit")),
                ],
                WinName::BOARD => vec![
                    (0, t!("view.footer_choose")),
                    (0, t!("view.footer_to_source")),
                    (2, t!("view.footer_delete")),
                    (1, t!("view.footer_to_input")),
                    (3, t!("view.footer_close_board")),
                    (1, t!("view.footer_quit")),
                ],
                _ => vec![(1, t!("view.footer_quit"))],
            };
            Line::styled(fit_hints(&items, area.width as usize), dim())
        }
    };
    f.render_widget(Paragraph::new(line), area);
}

pub(crate) fn truncate(s: &str, width: usize) -> String {
    let one = s.replace('\n', " ");
    if str_width(&one) <= width {
        return one;
    }
    let mut out = String::new();
    for c in one.chars() {
        if str_width(&out) + crate::wrap::char_width(c) + 1 > width {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

fn styled_lines(text: &str, width: usize, style: Style) -> Vec<Line<'static>> {
    styled_rows(text, width, style).into_iter().map(|r| r.line).collect()
}

/// 장식 없이 폭에 맞춰 나눈 줄 (감긴 줄은 버린 글을 기억한다: 본문 버퍼가 다시 잇는다)
fn styled_rows(text: &str, width: usize, style: Style) -> Vec<ScreenRow> {
    wrap_joints(text, width).into_iter().map(|(l, joint)| ScreenRow { line: Line::styled(l, style), deco: 0, joint, links: vec![] }).collect()
}

/// 첫 줄에 머리표를 붙이고, 다음 줄은 같은 폭만큼 들여 쓴다
fn prefixed(prefix: &str, text: &str, width: usize, prefix_style: Style, style: Style) -> Vec<Line<'static>> {
    prefixed_rows(prefix, text, width, prefix_style, style).into_iter().map(|r| r.line).collect()
}

/// `prefixed`와 같고, 머리표와 들여쓰기는 장식이다 (본문 커서가 가지 않고 복사하지 않는다)
fn prefixed_rows(prefix: &str, text: &str, width: usize, prefix_style: Style, style: Style) -> Vec<ScreenRow> {
    let pw = str_width(prefix);
    wrap_joints(text, width.saturating_sub(pw).max(1))
        .into_iter()
        .enumerate()
        .map(|(i, (l, joint))| {
            let head = if i == 0 { Span::styled(prefix.to_string(), prefix_style) } else { Span::raw(" ".repeat(pw)) };
            ScreenRow { line: Line::from(vec![head, Span::styled(l, style)]), deco: pw, joint, links: vec![] }
        })
        .collect()
}

/// 글의 앞 n줄 (넘치면 "… (m줄 더 · 전부 펴기)": 나머지는 "전부 펴기" 동작으로 본다, 고치기-2)
fn head_lines(text: &str, n: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    if all.len() <= n {
        return text.to_string();
    }
    format!("{}\n{}", all[..n].join("\n"), t!("view.more_lines_open_full", n = all.len() - n))
}

fn tool_icon(t: &ToolItem) -> (Icon, Hl) {
    match t.status {
        ToolCallStatus::Pending | ToolCallStatus::InProgress => (Icon::ToolRunning, Hl::ToolRunning),
        ToolCallStatus::Completed => (Icon::ToolDone, Hl::ToolDone),
        ToolCallStatus::Failed => (Icon::ToolFailed, Hl::ToolFailed),
        // 더 새 코어가 보낸 모르는 상태
        ToolCallStatus::Unknown => (Icon::ToolUnknown, Hl::Dim),
    }
}

/// 도구 블록의 머리 (상태 아이콘, nerd 아이콘이면 도구 종류 아이콘)
fn tool_head(t: &ToolItem) -> String {
    let (icon, _) = tool_icon(t);
    match icons::tool_kind(t.kind) {
        Some(k) => format!("{} {k} ", icons::get(icon)),
        None => format!("{} ", icons::get(icon)),
    }
}

/// 그림 결과 한 줄: `[그림 image/png · 4×3 · 73 B]`
fn image_line(i: &crate::model::ImageInfo) -> String {
    match i.size {
        Some((w, h)) => t!("view.image_sized", mime = i.mime, w = w, h = h, bytes = i.bytes).into_owned(),
        None => t!("view.image", mime = i.mime, bytes = i.bytes).into_owned(),
    }
}

/// 결과의 글·그림이 아닌 조각 (`rawOutput`의 배열 원소). 한 줄씩
fn other_pieces(raw: &serde_json::Value) -> Vec<String> {
    match raw {
        serde_json::Value::Array(items) => items
            .iter()
            .filter(|i| !matches!(i.get("type").and_then(|t| t.as_str()), Some("text" | "image")))
            .map(|i| t!("view.result_piece", kind = i.get("type").and_then(|t| t.as_str()).unwrap_or("?"), json = i).into_owned())
            .collect(),
        other => vec![t!("view.result_other", json = other).into_owned()],
    }
}

/// "전부" 단계에서 더 보일 입력 칸: 명령·diff로 이미 보인 칸을 뺀 나머지 (Bash의 description·timeout·run_in_background 등)
fn extra_input(t: &ToolItem, shown_command: bool) -> Option<String> {
    let obj = t.raw_input.as_ref()?.as_object()?;
    let skip: &[&str] = if shown_command {
        &["command"]
    } else if !t.diffs.is_empty() {
        &["file_path", "old_string", "new_string", "content"]
    } else {
        return None; // 입력 JSON 전체를 이미 보였다
    };
    let rest: Vec<String> = obj
        .iter()
        .filter(|(k, _)| !skip.contains(&k.as_str()))
        .map(|(k, v)| match v.as_str() {
            Some(s) => format!("{k}: {s}"),
            None => format!("{k}: {v}"),
        })
        .collect();
    (!rest.is_empty()).then(|| rest.join(" · "))
}

/// 서브에이전트 안쪽 블록 한 줄 (도구 블록 "30줄" 단계)
fn child_summary(it: &Item, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    match it {
        Item::Tool(c) => {
            let (_, st) = tool_icon(c);
            prefixed_rows(&tool_head(c), &truncate(&shorten(&c.title, cx.cwd), width.saturating_sub(6)), width, hl(st), hl(Hl::ToolTitle))
        }
        Item::Agent { text, .. } => prefixed_rows("", &truncate(first_line(text).unwrap_or(""), width), width, Style::new(), Style::new()),
        Item::Thought { text, .. } => vec![marked("▸ ", t!("view.thought_chars", n = text.chars().count()).into_owned(), hl(Hl::Thinking))],
        other => item_lines(other, width, cx).into_iter().take(1).collect(),
    }
}

/// 앞에 n칸을 더 들여 쓴다
fn indent_rows(rows: Vec<ScreenRow>, n: usize) -> Vec<ScreenRow> {
    rows.into_iter().map(|r| r.indent(n)).collect()
}

/// 서브에이전트 이름 (부모 Agent 도구의 입력 `subagent_type`)
fn subagent_name(t: &ToolItem) -> Option<&str> {
    t.raw_input.as_ref()?.get("subagent_type")?.as_str()
}

fn tool_lines(t: &ToolItem, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    let cwd = cx.cwd;
    let (_, status_hl) = tool_icon(t);
    let head = tool_head(t);
    // porchr 맥락 보드 도구 (`보드 + 결정: …`, 코어가 붙인 제목): 접혀 있으면 결과 줄 없이 한 줄 (실패면 오류 첫 줄). 펴면 다른 도구처럼
    if t.collapsed && t.name.as_deref().is_some_and(|n| n.starts_with(BOARD_TOOL_PREFIX)) {
        let mut v = prefixed_rows(&head, &t.title, width, hl(status_hl), hl(Hl::BoardTool));
        if t.status == ToolCallStatus::Failed {
            if let Some(first) = t.output.as_deref().and_then(first_line) {
                v.extend(prefixed_rows("  → ", &truncate(first, width.saturating_sub(4)), width, hl(Hl::ToolOutput), hl(Hl::ToolFailed)));
            }
        }
        return v;
    }
    let tv = ToolView { name: t.name.as_deref(), kind: t.kind, raw_input: t.raw_input.as_ref(), diffs: &t.diffs };
    let mut v = prefixed_rows(&head, &shorten(&t.title, cwd), width, hl(status_hl), hl(Hl::ToolTitle));
    let out = hl(Hl::ToolOutput);
    if let Some(sum) = tv.diff_summary() {
        v.extend(prefixed_rows("  ", &sum, width, Style::new(), out));
    }
    let out_style = if t.status == ToolCallStatus::Failed { hl(Hl::ToolFailed) } else { out };
    // 서브에이전트 요약: 안쪽 도구 수·글 수
    let sub_head = || {
        let tools = t.children.iter().filter(|c| matches!(c, Item::Tool(_))).count();
        let texts = t.children.iter().filter(|c| matches!(c, Item::Agent { .. })).count();
        let name = subagent_name(t).map(|n| format!(" {n}")).unwrap_or_default();
        t!("view.subagent_summary", name = name, tools = tools, texts = texts).into_owned()
    };
    // 조율 도구 (로드맵 P4-2b): 가리키는 세션마다 한 줄 (이름·지금 상태). 띄우기는 접혀 있으면 결과 첫 줄 대신이다 (결과는 띄웠다는 말뿐).
    // 보내기·기다리기는 결과 첫 줄(전함·대기·잡아 둠, 시간이 다 됐다)도 남긴다 (검토 R2). 실패면 대상 줄 없이 오류 첫 줄 그대로
    let targets = if t.status == ToolCallStatus::Failed { vec![] } else { t.session_targets() };
    v.extend(session_target_rows(&targets, width, cx));
    let spawned = !targets.is_empty() && t.name.as_deref() == Some("mcp__porchr__session_spawn");
    if t.collapsed {
        if spawned {
            // 결과 글은 펴면 보인다
        } else if let Some(first) = t.output.as_deref().and_then(first_line) {
            v.extend(prefixed_rows("  → ", &truncate(first, width.saturating_sub(4)), width, out, out_style));
        } else if let Some(i) = t.images.first() {
            v.extend(prefixed_rows("  → ", &image_line(i), width, out, out));
        }
        if !t.children.is_empty() {
            v.extend(prefixed_rows("  ", &sub_head(), width, Style::new(), dim()));
        }
        return v;
    }
    // 펼친 블록: 명령 전체, diff, 입력, 결과. "전부"면 자르지 않고 숨은 입력 칸까지 (고치기-2)
    let limit = if t.full { usize::MAX } else { EXPANDED_MAX_LINES };
    let command = tv.command();
    if let Some(cmd) = command {
        v.extend(prefixed_rows("  $ ", cmd, width, out, Style::new()));
    } else if !t.diffs.is_empty() {
        for d in &t.diffs {
            v.extend(prefixed_rows("  ", &shorten(&d.path, cwd), width, Style::new(), out));
            let mut diff_lines: Vec<(String, Style)> = vec![];
            for l in d.old_text.as_deref().unwrap_or("").lines() {
                diff_lines.push((format!("- {l}"), hl(Hl::DiffDelete)));
            }
            for l in d.new_text.lines() {
                diff_lines.push((format!("+ {l}"), hl(Hl::DiffAdd)));
            }
            let extra = diff_lines.len().saturating_sub(limit);
            for (l, st) in diff_lines.into_iter().take(limit) {
                v.extend(prefixed_rows("  ", &l, width, Style::new(), st));
            }
            if extra > 0 {
                v.extend(prefixed_rows("  ", &t!("view.more_lines_open_full", n = extra), width, Style::new(), out));
            }
        }
    } else if let Some(input) = &t.raw_input {
        v.extend(prefixed_rows("  ", &serde_json::to_string_pretty(input).unwrap_or_default(), width, Style::new(), out));
    }
    if t.full {
        if let Some(extra) = extra_input(t, command.is_some()) {
            v.extend(prefixed_rows("  ", &extra, width, Style::new(), dim()));
        }
    }
    if let Some(o) = &t.output {
        let text = if t.full { o.clone() } else { head_lines(o, limit) };
        v.extend(prefixed_rows("  ", &text, width, Style::new(), out_style));
    }
    for i in &t.images {
        v.extend(prefixed_rows("  ", &image_line(i), width, Style::new(), out));
    }
    if let Some(raw) = &t.raw_output {
        if t.full {
            v.extend(prefixed_rows("  ", &t!("view.raw_result", json = serde_json::to_string_pretty(raw).unwrap_or_default()), width, Style::new(), dim()));
        } else {
            for piece in other_pieces(raw) {
                v.extend(prefixed_rows("  ", &truncate(&piece, width.saturating_sub(2)), width, Style::new(), dim()));
            }
        }
    }
    if !t.children.is_empty() {
        v.extend(prefixed_rows("  ", &sub_head(), width, Style::new(), dim()));
        let inner = width.saturating_sub(4).max(8);
        for c in &t.children {
            let rows = if t.full {
                let mut c = c.clone();
                c.open_full();
                item_lines(&c, inner, cx)
            } else {
                child_summary(c, inner, cx)
            };
            v.extend(indent_rows(rows, 4));
        }
    }
    v
}

/// 조율 도구 블록의 세션 줄: `  ⇢ sub 1a2b3c4d "이름" · 도는 중 (Enter)`. 하나이고 목록에 있으면 Enter로 간다는 표시, 넷이 넘으면 나머지 수
fn session_target_rows(targets: &[String], width: usize, cx: &Cx) -> Vec<ScreenRow> {
    const MAX: usize = 4;
    let mut v = vec![];
    for id in targets.iter().take(MAX) {
        let mut text = format!("{} · {}", peer_name(id, cx), peer_state(cx.session(id)));
        if targets.len() == 1 && cx.session(id).is_some() {
            text.push_str(" (Enter)");
        }
        v.extend(prefixed_rows("  ⇢ ", &truncate(&text, width.saturating_sub(4)), width, hl(Hl::Info), hl(Hl::Info)));
    }
    if targets.len() > MAX {
        v.extend(prefixed_rows("  ⇢ ", &t!("view.peer_more", n = targets.len() - MAX), width, hl(Hl::Info), dim()));
    }
    v
}

/// 다른 세션의 지금 상태 한마디: 답 대기 n · 도는 중 · 쉼 · 끝남, 우편함에 기다리는 글이 있으면 그 수. 목록에 없으면(지웠다) 그렇다고
pub fn peer_state(info: Option<&porchr_proto::SessionInfo>) -> String {
    let Some(i) = info else { return t!("view.peer_gone").into_owned() };
    let mut s = if i.waiting() > 0 {
        t!("view.peer_waiting", n = i.waiting()).into_owned()
    } else {
        match i.state {
            SessionState::Running => t!("view.peer_running").into_owned(),
            SessionState::AwaitingPermission => t!("view.peer_waiting", n = 1).into_owned(),
            SessionState::Idle => t!("view.peer_idle").into_owned(),
            SessionState::Exited => t!("view.peer_exited").into_owned(),
            SessionState::Unknown => i.state.name().to_string(),
        }
    };
    if i.queued_messages > 0 {
        s.push_str(&format!(" · {}", t!("view.peer_queued", n = i.queued_messages)));
    }
    s
}

/// 에이전트 출력의 이름표 (ADR-0023 `agent_output`). 에이전트가 낸 JSON 줄은 원래 종류(`type/subtype`)를 두 언어 모두 그대로 쓴다
/// (2026-11-10 사용자 결정, ADR-0025 "추가"). porchr가 붙인 이름(JSON 줄이 아닌 표준 에러·표준 출력)만 번역한다
pub fn output_label(o: &OutputItem) -> String {
    match o.kind {
        AgentOutputKind::Stderr => t!("view.output_stderr").into_owned(),
        AgentOutputKind::Unlisted if o.source == "stdout" => t!("view.output_not_json").into_owned(),
        // 훅은 원래 JSON의 훅 이름을 붙인다 (어느 훅인지)
        AgentOutputKind::Hook => match o.raw.get("hook_name").and_then(|h| h.as_str()) {
            Some(h) => format!("{} · {h}", o.source),
            None => o.source.clone(),
        },
        _ => o.source.clone(),
    }
}

/// 에이전트 출력 블록: 접히면 흐린 한 줄 `· 이름표  글 첫 줄`, 펴면 글 전부와 원래 JSON. 받은 글은 따로 ([`peer_lines`])
fn output_lines(o: &OutputItem, width: usize) -> Vec<ScreenRow> {
    if let Some(from) = o.peer_from() {
        return peer_lines(o, from, width);
    }
    let label = output_label(o);
    let st = dim();
    if o.collapsed {
        let first = match o.kind {
            // 무슨 요청인지는 이름표(`control_request/종류`)에 있다. porchr가 한 일만 붙인다
            AgentOutputKind::UnsupportedRequest => Some(t!("view.output_answered_error").into_owned()),
            _ => o.text.as_deref().and_then(first_line).map(String::from),
        };
        let line = match first {
            Some(f) => format!("{label}  {f}"),
            None => label,
        };
        return prefixed_rows("· ", &truncate(&line, width.saturating_sub(2)), width, st, st);
    }
    let mut v = prefixed_rows("▾ ", &label, width, st, st);
    if let Some(t) = &o.text {
        v.extend(prefixed_rows("  ", t, width, Style::new(), st));
    }
    let raw = serde_json::to_string_pretty(&o.raw).unwrap_or_default();
    v.extend(prefixed_rows("  ", &t!("view.raw_json", json = raw), width, Style::new(), st));
    v
}

/// 다른 CLI 세션이 그 CLI 자체의 세션끼리 메시지로 보낸 글 (Claude Code의 `SendMessage`, 로드맵 P4-4): 받은 글 줄처럼
/// `✉ Claude Code 세션 <이름>가 보낸 글` 밑에 글 전부 (Markdown). porchr 세션이 아니라 Enter로 갈 곳이 없다: Enter·za로 펴면
/// 모델이 받은 글 그대로(그 CLI가 붙인 틀 포함)와 원래 JSON
fn peer_lines(o: &OutputItem, from: crate::model::PeerFrom, width: usize) -> Vec<ScreenRow> {
    let style = hl(Hl::Info);
    let (cli, name) = (&from.cli, &from.name);
    let (icon, head) = match (from.subagent, from.handback) {
        (true, true) => (Icon::MailReport, t!("view.peer_handback", cli = cli, name = name)),
        (true, false) => (Icon::Mail, t!("view.peer_task_from", cli = cli, name = name)),
        _ => (Icon::Mail, t!("view.peer_cli_from", cli = cli, name = name)),
    };
    let mut v = prefixed_rows(&format!("{} ", icons::get(icon)), &head, width, style, style.add_modifier(Modifier::BOLD));
    if let Some(t) = &o.text {
        v.extend(crate::markdown::render_rows(t, width, Style::new()));
    }
    if !o.collapsed {
        let st = dim();
        // 모델이 받은 글: 글 하나, 또는 글 조각을 이은 것 (검토 R7)
        let full = match &o.raw["message"]["content"] {
            serde_json::Value::String(t) => Some(t.clone()),
            serde_json::Value::Array(blocks) => {
                let parts: Vec<&str> = blocks.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
                (!parts.is_empty()).then(|| parts.join("\n"))
            }
            _ => None,
        };
        if let Some(full) = full {
            v.extend(prefixed_rows("  ", &t!("view.peer_full", text = full), width, Style::new(), st));
        }
        let raw = serde_json::to_string_pretty(&o.raw).unwrap_or_default();
        v.extend(prefixed_rows("  ", &t!("view.raw_json", json = raw), width, Style::new(), st));
    }
    v
}

fn permission_lines(p: &PermissionItem, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    let cwd = cx.cwd;
    let held = held_from(&p.request).is_some();
    let gate = flow_gate(&p.request).is_some();
    let (icon, head) = match (held, gate) {
        (true, _) => (Icon::Mail, t!("view.held_head", title = permission_title(&p.request.tool_call, cwd))),
        // 흐름의 문: 코어가 붙인 제목 그대로 (`흐름 넘기기: 단계 1 "…" → 단계 2 "…"`, 로드맵 P4-3b). 보고는 도구 블록 입력과 다음 단계 맨 앞에 있다
        (_, true) => (Icon::FlowGate, permission_title(&p.request.tool_call, cwd).into()),
        _ => (Icon::Permission, t!("view.permission_head", title = permission_title(&p.request.tool_call, cwd))),
    };
    let mut v = prefixed_rows(&format!("{} ", icons::get(icon)), &head, width, hl(Hl::Asking), hl(Hl::Asking));
    let who = p.by.clone().unwrap_or_default();
    let why = p.message.clone().map(|m| format!(" {m}")).unwrap_or_default();
    // "이번 세션 동안 허용"처럼 한 번이 아닌 답을 골랐으면 그 이름을 보여 준다
    let chosen = p.option_id.as_ref().and_then(|id| p.request.options.iter().find(|o| &o.option_id == id));
    // 잡아 둔 글·흐름의 문의 답은 코어가 준 이름 그대로 (전한다, 보고를 고쳐서 승인)
    let allow_name = match chosen {
        Some(o) if o.kind == PermissionOptionKind::AllowAlways || held || gate => o.name.clone(),
        _ => t!("view.decision_allowed").into_owned(),
    };
    let (text, style) = match p.decision {
        None => (t!("view.waiting").into_owned(), hl(Hl::Asking).add_modifier(Modifier::BOLD)),
        Some(Decision::Allow) => (format!("→ {allow_name} ({who})"), hl(Hl::Allowed)),
        Some(Decision::Deny) => (t!("view.decision_rejected", who = who, why = why).into_owned(), hl(Hl::Denied)),
        Some(Decision::Cancelled) => (t!("view.decision_closed", who = who, why = why).into_owned(), dim()),
        Some(Decision::Unknown) => (t!("view.decision_ended", who = who, why = why).into_owned(), dim()),
    };
    v.extend(prefixed_rows("  ", &text, width, style, style));
    // 잡아 둔 글은 글 전부를 대화에 남긴다 (무엇을 전했나·버렸나)
    if held {
        if let Some(text) = permission_text(&p.request) {
            v.extend(prefixed_rows("  ", &text, width, Style::new(), Style::new()));
        }
    }
    // 계획 승인이면 계획 글을 대화에 남긴다
    if p.request.tool_call.name.as_deref() == Some("ExitPlanMode") {
        if let Some(plan) = permission_text(&p.request) {
            v.extend(crate::markdown::render_rows(&plan, width.saturating_sub(2), Style::new()).into_iter().map(indented));
        }
    }
    v
}

/// 앞에 2칸을 더 들여 쓴다 (장식)
fn indented(r: ScreenRow) -> ScreenRow {
    r.indent(2)
}

fn question_lines(q: &QuestionItem, width: usize) -> Vec<ScreenRow> {
    let mut v = prefixed_rows(&format!("{} ", icons::get(Icon::Question)), &t!("view.question_head", message = q.request.message), width, hl(Hl::Asking), hl(Hl::Asking));
    let who = q.by.clone().unwrap_or_default();
    let why = q.message.clone().map(|m| format!(" {m}")).unwrap_or_default();
    let line = |text: String, style: Style| ScreenRow::new(Line::from(vec![Span::raw("  "), Span::styled(text, style)]), 2);
    match q.action {
        None => v.push(line(t!("view.waiting").into_owned(), hl(Hl::Asking).add_modifier(Modifier::BOLD))),
        Some(ElicitationAction::Accept) => {
            for (key, prop) in question_fields(&q.request) {
                let label = prop.title().map(String::from).unwrap_or_else(|| key.clone());
                let answer = q.content.as_ref().and_then(|c| c.get(key)).map(|a| a.display()).unwrap_or_else(|| t!("view.question_skipped").into_owned());
                v.extend(prefixed_rows("  ", &format!("{label}: {answer}"), width, Style::new(), hl(Hl::Allowed)));
            }
            v.push(line(t!("view.question_answered", who = who).into_owned(), dim()));
        }
        Some(ElicitationAction::Decline) => v.push(line(t!("view.question_declined", who = who).into_owned(), hl(Hl::Denied))),
        Some(ElicitationAction::Cancel | ElicitationAction::Unknown) => v.push(line(t!("view.decision_closed", who = who, why = why).into_owned(), dim())),
    }
    v
}

/// 사용자 글 (porchr-ui#8, Claude Code 모양): `❯ 글`, 여러 줄이면 머리표 폭만큼 들여 쓰고, 줄마다 줄 끝까지 바탕 (`UserPromptBg`:
/// 줄의 스타일로 두고 대화 창이 남은 칸을 칠한다. 칠한 칸은 본문 글이 아니라 복사되지 않는다). 아이콘 세트와 상관없이 `❯`
fn user_rows(text: &str, width: usize) -> Vec<ScreenRow> {
    let bg = hl(Hl::UserPromptBg);
    prefixed_rows("❯ ", text, width, hl(Hl::UserPromptMark), hl(Hl::UserPrompt))
        .into_iter()
        .map(|mut r| {
            r.line.style = bg;
            r
        })
        .collect()
}

/// 숨긴 도구 블록 n개의 자리 줄 `⋯ 도구 3 숨김` (porchr#9): 흐리게. 숨겼다는 것이 늘 보인다 (PHILOSOPHY 1·2번: 바꾸는 것은 표현뿐)
fn hidden_tools_row(n: usize) -> ScreenRow {
    let text = if n == 1 { t!("view.tools_hidden_one").into_owned() } else { t!("view.tools_hidden", n = n).into_owned() };
    // 줄 전부가 장식이다: 본문 글이 아니라 `/` 찾기·복사에 걸리지 않는다 (찾기는 숨긴 블록의 글로 찾는다)
    let mut r = marked("⋯ ", text, dim());
    r.deco = r.line.width();
    r
}

/// 머리표(장식) + 글 한 줄
fn marked(mark: &str, text: String, style: Style) -> ScreenRow {
    ScreenRow::new(Line::from(vec![Span::styled(mark.to_string(), style), Span::styled(text, style)]), str_width(mark))
}

fn item_lines(item: &Item, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    match item {
        Item::User { text, .. } => user_rows(text, width),
        Item::Agent { text, .. } => crate::markdown::render_rows(text, width, Style::new()),
        Item::Thought { text, collapsed, .. } => {
            let style = hl(Hl::Thinking);
            if *collapsed {
                vec![marked("▸ ", t!("view.thought_chars", n = text.chars().count()).into_owned(), style)]
            } else {
                let mut v = vec![marked("▾ ", t!("view.thought").into_owned(), style)];
                v.extend(crate::markdown::render_rows(text, width, style));
                v
            }
        }
        Item::Tool(t) => tool_lines(t, width, cx),
        Item::Plan { entries } => {
            let done = entries.iter().filter(|e| e.status == PlanEntryStatus::Completed).count();
            let mut v = vec![marked(&format!("{} ", icons::get(Icon::Plan)), t!("view.plan_progress", done = done, n = entries.len()).into_owned(), Style::new().add_modifier(Modifier::BOLD))];
            for e in entries {
                let (mark, mark_style, style) = match e.status {
                    PlanEntryStatus::Completed => ("  ✓ ", hl(Hl::PlanDone), dim()),
                    PlanEntryStatus::InProgress => ("  ▸ ", hl(Hl::PlanActive), Style::new().add_modifier(Modifier::BOLD)),
                    PlanEntryStatus::Pending | PlanEntryStatus::Unknown => ("  ○ ", dim(), Style::new()),
                };
                v.extend(prefixed_rows(mark, &e.content, width, mark_style, style));
            }
            v
        }
        Item::Permission(p) => permission_lines(p, width, cx),
        Item::Question(q) => question_lines(q, width),
        Item::TurnEnd { stop_reason, is_error, errors, collapsed, took_ms, at_ms } => {
            // Claude Code 모양 `✻ Worked for 30s · done 3:10 AM`, 설정 lang과 상관없이 영어 하나 (progress.rs, ADR-0028 추가).
            // 오류 글이 있으면 줄에 수를 붙이고, 펴면 글 전부 (TurnEnded.errors)
            let style = match stop_reason.as_str() {
                "end_turn" if !is_error => hl(Hl::TurnEnd),
                "cancelled" => hl(Hl::TurnCancelled),
                "process_exited" | "core_restarted" => hl(Hl::TurnError),
                _ if *is_error => hl(Hl::TurnError),
                _ => hl(Hl::TurnEnd),
            };
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
            let text = crate::progress::turn_end(stop_reason, *is_error, errors.len(), *took_ms, *at_ms, now);
            // 좁으면 감는다 (자르지 않는다)
            let mut v = styled_rows(&text, width, style);
            if !*collapsed {
                for e in errors {
                    v.extend(prefixed_rows("  ", e, width, dim(), dim()));
                }
            }
            v
        }
        Item::Error { message } => prefixed_rows(&format!("{} ", icons::get(Icon::Error)), message, width, hl(Hl::ErrorMsg), hl(Hl::ErrorMsg)),
        Item::Output(o) => output_lines(o, width),
        Item::Cleared { from, to, trigger } => {
            // `/clear`로 갈린 세션을 잇는 한 줄 (ADR-0033). 까닭이 `clear`가 아니면 받은 그대로
            let what = match trigger.as_deref() {
                Some(t) if t != "clear" => t.to_string(),
                _ => "/clear".to_string(),
            };
            let short = |id: &str| id.chars().take(8).collect::<String>();
            let text = match (to, from) {
                (Some(id), _) => t!("view.cleared_to", what = what, id = short(id)),
                (None, Some(id)) => t!("view.cleared_from", what = what, id = short(id)),
                (None, None) => t!("view.cleared", what = what),
            };
            prefixed_rows("── ", &format!("{text}{} ──", enter_mark(item.cleared_target(), cx)), width, hl(Hl::Info), hl(Hl::Info))
        }
        Item::Message(m) => {
            let mut v = message_head(m, width, cx);
            v.extend(crate::markdown::render_rows(&m.text, width, Style::new()));
            v
        }
        Item::Flow(f) => prefixed_rows("── ", &format!("{}{} ──", flow_link_text(f), enter_mark(Some(f.target()), cx)), width, hl(Hl::Info), hl(Hl::Info)),
        Item::AutoContinue { ev, live } => {
            let (icon, text, style) = auto_continue_text(ev, *live, cx);
            prefixed_rows(&format!("{} ", icons::get(icon)), &text, width, style, style)
        }
        Item::Adopted(a) => prefixed_rows("── ", &format!("{} ──", adopted_text(a, cx)), width, hl(Hl::Info), hl(Hl::Info)),
        Item::Prior(p) => prior_lines(p, width, cx),
        Item::Forked { from, to } => {
            let short = |id: &str| id.chars().take(8).collect::<String>();
            let text = match (to, from) {
                (Some(id), _) => t!("view.forked_to", id = short(id)),
                (None, Some(id)) => t!("view.forked_from", id = short(id)),
                (None, None) => t!("view.forked"),
            };
            prefixed_rows("── ", &format!("{text}{} ──", enter_mark(item.cleared_target(), cx)), width, hl(Hl::Info), hl(Hl::Info))
        }
    }
}

/// 에이전트 이름의 보이는 글 (`claude` → Claude Code). 이 세션의 에이전트 (이어받기·앞 대화는 그 CLI의 것)
fn agent_display(cx: &Cx) -> String {
    crate::usage::agent_label(cx.agent())
}

/// 이어받음 줄 (`agent_session_adopted`, ADR-0038): 그 CLI 세션의 이름(없으면 id 8자)과 id 8자, 폴더. fork면 원래 세션은 그대로라고
fn adopted_text(a: &porchr_proto::AgentSessionAdopted, cx: &Cx) -> String {
    let short: String = a.agent_session_id.chars().take(8).collect();
    // 이름이 없으면 id만 (`세션 bbbb3333 (bbbb3333)`처럼 겹치지 않게, 검토 R7)
    let name = match &a.title {
        Some(t) => format!("{t} ({short})"),
        None => short,
    };
    let cli = agent_display(cx);
    if a.fork {
        t!("view.adopted_fork", cli = cli, name = name).into_owned()
    } else {
        t!("view.adopted", cli = cli, name = name, cwd = home_short(&a.cwd)).into_owned()
    }
}

/// 그 CLI가 내보낸 앞 대화 블록 (`prior_conversation`, ADR-0038 결정 1). 머리 줄에 무엇인지(그 CLI의 내보내기, 마지막 압축 뒤만)와
/// 줄 수, 펴면 글 그대로 (Markdown으로 풀지 않는다: `❯`·`⏺` 줄과 80칸 줄바꿈이 그 CLI의 모양이다). 맨 앞의 빈 줄만 그리지 않는다.
/// 받지 못했으면 그 까닭 한 줄 (펼 것이 없다)
fn prior_lines(p: &crate::model::PriorItem, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    let cli = agent_display(cx);
    let Some(text) = &p.ev.text else {
        let why = p.ev.error.clone().unwrap_or_default();
        return prefixed_rows(&format!("{} ", icons::get(Icon::Error)), &t!("view.prior_failed", cli = cli, error = why), width, hl(Hl::Warn), hl(Hl::Warn));
    };
    let body = text.trim_start_matches('\n').trim_end_matches('\n');
    let n = body.lines().count();
    let head = t!("view.prior_head", cli = cli, n = n).into_owned();
    let style = hl(Hl::Info);
    if p.collapsed {
        return vec![marked("▸ ", head, style)];
    }
    let mut v = vec![marked("▾ ", head, style)];
    v.extend(prefixed_rows("  ", body, width, Style::new(), Style::new()));
    v
}

/// 사용량 한도 자동 이어 가기 줄 (로드맵 P4-4b, Claude Code 터미널의 알림 줄처럼): 기다리는 중이면 이어 갈 시각과 취소 키,
/// 이어 갔으면 몇 번째인지, 그만뒀으면 까닭. porchr가 보낸 글은 그리지 않는다 (기록 `porchr events`에 있다)
pub fn auto_continue_text(ev: &porchr_proto::AutoContinue, live: bool, cx: &Cx) -> (Icon, String, Style) {
    use porchr_proto::{AutoContinueState as S, AutoContinueStop as R};
    let resets_ms = ev.resets_at.saturating_mul(1000);
    let resets = clock(resets_ms);
    let n = ev.attempt.unwrap_or(0);
    match ev.state {
        S::Waiting => {
            let mut text = t!("view.auto_waiting", resets = resets, at = clock(ev.continue_at.unwrap_or(resets_ms)), n = n, max = ev.max_attempts).into_owned();
            if live {
                if let Some(k) = cx.cancel_key {
                    text.push_str(&t!("view.auto_cancel_key", key = k));
                }
            }
            (Icon::AutoWaiting, text, if live { hl(Hl::AgentBusy) } else { dim() })
        }
        S::Continued => (Icon::AutoContinued, t!("view.auto_continued", n = n, max = ev.max_attempts).into_owned(), hl(Hl::Info)),
        S::Stopped | S::Unknown => {
            let why = match ev.reason {
                Some(R::MaxAttempts) => t!("view.auto_why_max", max = ev.max_attempts),
                Some(R::TooFar) => t!("view.auto_why_too_far", resets = resets),
                Some(R::Cancelled) => t!("view.auto_why_cancelled"),
                Some(R::Prompted) => t!("view.auto_why_prompted"),
                Some(R::AgentStarted) => t!("view.auto_why_agent_started"),
                Some(R::Slept) => t!("view.auto_why_slept"),
                Some(R::CoreRestarted) => t!("view.auto_why_core_restarted"),
                Some(R::Failed) => t!("view.auto_why_failed"),
                Some(R::Unknown) | None => t!("view.auto_why_unknown"),
            };
            (Icon::AutoStopped, t!("view.auto_stopped", why = why).into_owned(), dim())
        }
    }
}

/// 유닉스 밀리초 → 이 컴퓨터 시간대의 `HH:MM` (오늘이 아니면 `MM-DD HH:MM`)
fn clock(ms: u64) -> String {
    let at = crate::search_all::local_time(ms);
    let today = crate::search_all::local_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0));
    match (at.split_once(' '), today.split_once(' ')) {
        (Some((d, hm)), Some((td, _))) if d == td => hm.to_string(),
        _ => at,
    }
}

/// 이어짐 줄 끝의 ` (Enter)`: 가리키는 세션이 목록에 있을 때만 (지웠으면 Enter는 알리기만, 로드맵 P4-3b 검토 R7)
fn enter_mark(target: Option<&str>, cx: &Cx) -> &'static str {
    match target.and_then(|id| cx.session(id)) {
        Some(_) => " (Enter)",
        None => "",
    }
}

/// 흐름 이어짐 줄의 글 (ADR-0036 결정 7, 로드맵 P4-3b): 다음 단계 맨 앞이면 앞 단계를, 앞 단계 끝이면 다음 단계를 가리킨다
pub fn flow_link_text(f: &crate::model::FlowLink) -> String {
    let h = &f.handoff;
    let short = |id: &str| id.chars().take(8).collect::<String>();
    match f.at_next {
        true => t!("view.flow_from", index = h.to.index, name = h.to.name, from = h.from.index, from_name = h.from.name, id = short(&h.from.session_id)),
        false => t!("view.flow_to", index = h.to.index, name = h.to.name, id = short(&h.to.session_id)),
    }
    .into_owned()
}

/// 다른 세션 한 줄 (받은 글·끝 보고·조율 도구 블록, 로드맵 P4-2b): `세션 1a2b3c4d "이름"`, sub면 `sub 1a2b3c4d "이름"`.
/// 목록에 없는 세션(지웠다)은 id 앞 8글자만
pub fn peer_name(id: &str, cx: &Cx) -> String {
    let info = cx.session(id);
    // 에이전트가 준 앞부분이면 찾은 세션의 id로
    let short: String = info.map_or(id, |i| i.session_id.as_str()).chars().take(8).collect();
    let sub = info.is_some_and(|i| i.parent_session_id.is_some());
    match info.and_then(|i| i.title.as_deref()) {
        Some(t) if sub => t!("view.peer_sub_named", id = short, title = t).into_owned(),
        Some(t) => t!("view.peer_session_named", id = short, title = t).into_owned(),
        None if sub => t!("view.peer_sub", id = short).into_owned(),
        None => t!("view.peer_session", id = short).into_owned(),
    }
}

/// 받은 글·끝 보고 블록의 머리 한 줄 (글은 그 아래에 그대로): `✉ 세션 … 가 보낸 글 (Enter)`, `↩ sub … 의 끝 보고 (Enter)`.
/// 끝 보고가 보통 끝(`end_turn`)이 아니면 그 까닭을 붙이고 오류 색 (sub의 턴이 멈췄거나 프로세스가 끝났다). 보낸 세션이 목록에 없으면 `(Enter)` 없이
fn message_head(m: &MessageItem, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    let who = peer_name(&m.from, cx);
    let (icon, text, style) = match m.kind {
        SessionMessageKind::Result => {
            let odd = m.is_error || m.stop_reason.as_deref().is_some_and(|r| r != "end_turn");
            let text = match m.stop_reason.as_deref().filter(|_| odd) {
                Some(r) => t!("view.mail_result_reason", who = who, reason = r),
                None => t!("view.mail_result", who = who),
            };
            (Icon::MailReport, text, if odd { hl(Hl::TurnError) } else { hl(Hl::Info) })
        }
        // 흐름의 앞 단계 보고 (로드맵 P4-3b): 어느 단계의 보고인지, 누가 썼고 고쳤는지 (바로 앞 이어짐 줄의 넘기기)
        SessionMessageKind::Handoff => {
            let text = match &m.handoff {
                Some(h) => {
                    let how = match (h.by, h.edited) {
                        (porchr_proto::HandoffBy::User, _) => t!("view.flow_how_user"),
                        (_, true) => t!("view.flow_how_edited"),
                        _ => t!("view.flow_how_agent"),
                    };
                    t!("view.flow_report", index = h.from.index, name = h.from.name, how = how, who = who)
                }
                None => t!("view.flow_report_plain", who = who),
            };
            (Icon::FlowReport, text, hl(Hl::Info))
        }
        SessionMessageKind::Message | SessionMessageKind::Unknown => (Icon::Mail, t!("view.mail_from", who = who), hl(Hl::Info)),
    };
    // Enter로 갈 수 있을 때만 (보낸 세션이 목록에 있다, 검토 R3)
    let text = if cx.session(&m.from).is_some() { format!("{text} (Enter)") } else { text.into_owned() };
    prefixed_rows(&format!("{} ", icons::get(icon)), &text, width, style, style.add_modifier(Modifier::BOLD))
}

/// 블록을 그릴 때 쓰는 바깥 것: 폴더(경로 줄이기)와 세션 목록(다른 세션의 이름·상태, 로드맵 P4-2b)
#[derive(Clone, Copy)]
pub struct Cx<'a> {
    pub cwd: &'a str,
    pub sessions: &'a [porchr_proto::SessionInfo],
    /// 턴 멈추기 키 이름 (기다리는 자동 이어 가기 줄의 취소 안내, 로드맵 P4-4b). 묶이지 않았으면 없다
    pub cancel_key: Option<&'a str>,
    /// 이 세션의 에이전트 (`claude`): 이어받음 줄·앞 대화 블록의 CLI 이름 (로드맵 U-d2)
    pub session_agent: Option<&'a str>,
}

impl<'a> Cx<'a> {
    pub fn of(s: &'a UiState) -> Self {
        let session_agent = s.sessions.get(&s.session_id).map(|i| i.agent.as_str());
        Self { cwd: &s.cwd, sessions: &s.sessions.list, cancel_key: s.key_name(crate::keymap::Action::Cancel), session_agent }
    }

    /// 이 세션의 에이전트 (목록에 없으면 0.1.0의 하나뿐인 에이전트 `claude`)
    pub fn agent(&self) -> &str {
        self.session_agent.unwrap_or("claude")
    }

    /// 세션 목록 없이 (시험)
    #[cfg(test)]
    pub fn bare(cwd: &'a str) -> Self {
        Self { cwd, sessions: &[], cancel_key: None, session_agent: None }
    }

    /// id나 겹치지 않는 앞부분 (에이전트는 `session_send`·`session_wait`에 앞 4글자 이상만 줄 수 있다)
    pub fn session(&self, id: &str) -> Option<&'a porchr_proto::SessionInfo> {
        if let Some(i) = self.sessions.iter().find(|i| i.session_id == id) {
            return Some(i);
        }
        if id.chars().count() < 4 {
            return None;
        }
        let mut found = self.sessions.iter().filter(|i| i.session_id.starts_with(id));
        match (found.next(), found.next()) {
            (Some(i), None) => Some(i),
            _ => None,
        }
    }
}

/// 블록 원문 (`block.yank`, 묶음 D-2): 에이전트 글·생각은 Markdown 그대로, 사용자 글은 보낸 글, 도구는 명령·diff·입력·결과 전체(자르지 않는다),
/// 계획은 항목. 그 밖의 블록(권한 요청, 질문, 턴 끝)은 None: 보이는 글을 쓴다
pub fn item_source(item: &Item, cwd: &str) -> Option<String> {
    match item {
        Item::User { text, .. } | Item::Agent { text, .. } | Item::Thought { text, .. } => Some(text.clone()),
        Item::Tool(t) => {
            let tv = ToolView { name: t.name.as_deref(), kind: t.kind, raw_input: t.raw_input.as_ref(), diffs: &t.diffs };
            let mut out = vec![shorten(&t.title, cwd)];
            if let Some(cmd) = tv.command() {
                out.push(format!("$ {cmd}"));
            } else if !t.diffs.is_empty() {
                for d in &t.diffs {
                    out.push(shorten(&d.path, cwd));
                    out.extend(d.old_text.as_deref().unwrap_or("").lines().map(|l| format!("- {l}")));
                    out.extend(d.new_text.lines().map(|l| format!("+ {l}")));
                }
            } else if let Some(input) = &t.raw_input {
                out.push(serde_json::to_string_pretty(input).unwrap_or_default());
            }
            if let Some(extra) = extra_input(t, tv.command().is_some()) {
                out.push(extra);
            }
            if let Some(o) = &t.output {
                out.push(o.trim_end_matches('\n').to_string());
            }
            out.extend(t.images.iter().map(image_line));
            if let Some(raw) = &t.raw_output {
                out.push(serde_json::to_string_pretty(raw).unwrap_or_default());
            }
            // 서브에이전트 안쪽 블록의 원문도
            for c in &t.children {
                if let Some(src) = item_source(c, cwd) {
                    out.push(src);
                }
            }
            Some(out.join("\n"))
        }
        // 받은 글은 글 그대로 (받은 글 줄과 같이)
        Item::Output(o) if o.kind == AgentOutputKind::PeerMessage => o.text.clone(),
        Item::Output(o) => {
            let mut out = vec![output_label(o)];
            out.extend(o.text.clone());
            out.push(serde_json::to_string_pretty(&o.raw).unwrap_or_default());
            Some(out.join("\n"))
        }
        Item::TurnEnd { errors, .. } if !errors.is_empty() => Some(errors.join("\n")),
        // 이어짐 줄은 그 세션 id (트리 `y`처럼 `claude --resume`·`porchr ui`에 쓴다)
        Item::Cleared { .. } | Item::Flow(_) | Item::Forked { .. } => item.cleared_target().map(String::from),
        // 이어받음 줄은 그 에이전트 세션 id (`claude --resume <id>`), 앞 대화는 그 CLI가 내보낸 글 그대로 (받지 못했으면 그 까닭)
        Item::Adopted(a) => Some(a.agent_session_id.clone()),
        Item::Prior(p) => p.ev.text.clone().or_else(|| p.ev.error.clone()),
        // 받은 글·끝 보고는 글 그대로
        Item::Message(m) => Some(m.text.clone()),
        Item::Plan { entries } => Some(
            entries
                .iter()
                .map(|e| {
                    let mark = match e.status {
                        PlanEntryStatus::Completed => "[x]",
                        PlanEntryStatus::InProgress => "[~]",
                        PlanEntryStatus::Pending | PlanEntryStatus::Unknown => "[ ]",
                    };
                    format!("- {mark} {}", e.content)
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        // 이어 간 줄은 porchr가 보낸 글 그대로 (로드맵 P4-4b), 기다리기·그만둠은 보이는 글
        Item::AutoContinue { ev, .. } => ev.text.clone(),
        Item::Permission(_) | Item::Question(_) | Item::TurnEnd { .. } | Item::Error { .. } => None,
    }
}

/// 줄의 화면 열 `[from, to)`에 스타일을 더한다 (고르기, 복사 칠하기). 줄보다 넓으면 빈칸으로 채운다
fn paint(line: Line<'static>, (from, to): (usize, usize), style: Style) -> Line<'static> {
    // 줄의 스타일(사용자 글 바탕, 턴 끝 줄 색)은 그대로 둔다 (칠한 칸만 바꾼다)
    let line_style = line.style;
    let mut out: Vec<Span<'static>> = vec![];
    let mut col = 0;
    let push = |out: &mut Vec<Span<'static>>, c: char, st: Style| match out.last_mut() {
        Some(last) if last.style == st => last.content.to_mut().push(c),
        _ => out.push(Span::styled(c.to_string(), st)),
    };
    for sp in line.spans {
        for c in sp.content.chars() {
            let st = if col >= from && col < to { sp.style.patch(style) } else { sp.style };
            push(&mut out, c, st);
            col += crate::wrap::char_width(c);
        }
    }
    while col < to {
        if col >= from {
            push(&mut out, ' ', style);
        } else {
            push(&mut out, ' ', Style::new());
        }
        col += 1;
    }
    Line::from(out).style(line_style)
}

/// 시험용: 그린 화면을 글로 (넓은 글자는 한 번만). 그리면서 본문 버퍼도 만든다
#[cfg(test)]
pub fn screen(s: &mut UiState, w: u16, h: u16) -> String {
    use unicode_width::UnicodeWidthStr;
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
    t.draw(|f| draw(f, s)).unwrap();
    let b = t.backend().buffer();
    let mut out = String::new();
    for y in 0..h {
        let mut skip = 0;
        for x in 0..w {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let sym = b.cell((x, y)).map(|c| c.symbol()).unwrap_or(" ");
            out.push_str(sym);
            skip = sym.width().saturating_sub(1);
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;
    use crate::model::tests::{fixture, raw};
    use crate::state::CompatWarning;
    use porchr_proto::{ContentChunk, EventBody, McpServerStatus, Plan, PlanEntry, PlanEntryPriority, SessionStatePatch};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use unicode_width::UnicodeWidthStr;

    /// 녹화의 도구 경로는 /work/sandbox 로 가려 두었다
    const CWD: &str = "/work/sandbox";

    /// stop_at_first_permission: 첫 권한 요청 뒤 awaiting_permission 상태가 된 곳에서 멈춘다
    fn state_with(name: &str, stop_at_first_permission: bool) -> UiState {
        let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        for ev in fixture(name) {
            let stop = stop_at_first_permission
                && matches!(ev.typed().map(|e| e.body), Some(EventBody::SessionState(p)) if p.state == Some(SessionState::AwaitingPermission));
            s.apply_event(&ev);
            if stop {
                break;
            }
        }
        // 녹화의 rate_limit은 풀리는 때가 없는 옛 모양이라 받은 때가 오래면 머리줄에서 빠진다: 방금 받은 것으로 친다
        if s.transcript.status.rate_limit.is_some() {
            s.transcript.status.rate_limit_ts = Some(crate::usage::now_secs() * 1000);
        }
        s
    }

    fn push(s: &mut UiState, body: EventBody) {
        let seq = s.transcript.last_seq + 1;
        s.apply_event(&raw(seq, body));
    }

    /// 시험용 Lua 창: 버퍼 줄과 창 설정
    fn lua_win(s: &UiState, name: &str, lines: &[&str], cfg: crate::panel::WinCfg, prompt: Option<&str>) {
        use crate::panel::{Chunk, PLine, Prompt};
        let mut p = s.panels.borrow_mut();
        let b = p.buf_create();
        p.set_lines(b, 0, -1, lines.iter().map(|t| PLine { chunks: vec![Chunk::plain(*t)], data: None }).collect()).unwrap();
        let prompt = prompt.map(|t| {
            let mut input = crate::input::TextInput::default();
            input.set_text(t);
            Prompt { input, prefix: vec![Chunk::plain("> ")], bottom: false, multiline: false, on_change: None, on_submit: None }
        });
        p.win_open(name, b, cfg, prompt).unwrap();
    }

    /// 떠 있는 Lua 창 (플러그인 API 3, 로드맵 UP-2a2): 둥근 테두리·제목·바닥 글, 위 줄 글 받는 줄, 줄은 창 폭에서 잘린다,
    /// 보이는 곳을 저장소에 적는다, zindex가 큰 것이 위, 포커스면 터미널 커서가 글 받는 줄 끝
    #[test]
    fn lua_float_window_frame_prompt_and_view() {
        use crate::panel::{Anchor, Border, Chunk, Dim, Float, Relative, TitlePos, WinCfg};
        let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        let fl = |w, h, z| Float { relative: Relative::Screen, row: 0, col: 0, width: Dim::Cells(w), height: h, max_height: None, anchor: Anchor::Center, zindex: z };
        let cfg = WinCfg { float: Some(fl(24, Dim::Content, 50)), border: Border::Rounded, title: vec![Chunk::plain(" 고르기 ")], footer: vec![Chunk::plain("3개")], footer_pos: TitlePos::Right, ..Default::default() };
        lua_win(&s, "pick", &["사과 apple", "바나나 banana 아주 긴 줄은 창 폭에서 잘린다", "체리"], cfg, Some("ab"));
        s.set_focus(WinName::intern("pick"));
        let mut t = Terminal::new(TestBackend::new(60, 20)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let out = screen(&mut s, 60, 20);
        let text: Vec<&str> = out.lines().collect();
        let at = |needle: &str| text.iter().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle} 없음:\n{out}"));
        let top = at("╭ 고르기 ");
        assert_eq!(at("> ab"), top + 1, "글 받는 줄은 위 줄");
        assert_eq!(at("사과 apple"), top + 2);
        assert!(text[at("바나나")].contains("바나나 banana 아주 긴") && !text[at("바나나")].contains("잘린다"), "창 폭에서 자른다");
        assert!(text[top + 5].contains("3개╯"), "바닥 글은 오른쪽: {}", text[top + 5]);
        // 내용 높이: 줄 3 + 글 받는 줄 1 + 테두리 2 = 6, 가운데
        assert_eq!(top, (20 - 6) / 2);
        let v = s.panels.borrow().win(WinName::intern("pick")).unwrap().view;
        assert_eq!((v.width, v.height, v.top), (22, 3, 0), "글 칸 = 폭 - 테두리, 높이 - 테두리 - 글 받는 줄");
        let c = t.get_cursor_position().unwrap();
        assert_eq!(c.y as usize, top + 1);
        let row = text[top + 1];
        assert_eq!(c.x as usize, str_width(&row[..row.find("ab").unwrap()]) + 2, "터미널 커서는 친 글 끝");
        // 위에 더 높은 zindex 창: 같은 자리를 덮는다
        let cfg2 = WinCfg { float: Some(fl(10, Dim::Cells(3), 60)), border: Border::Single, ..Default::default() };
        lua_win(&s, "top", &["위"], cfg2, None);
        t.draw(|f| draw(f, &mut s)).unwrap();
        let out = screen(&mut s, 60, 20);
        let mid = out.lines().nth(top + 2).unwrap();
        assert!(mid.contains("│위"), "zindex가 큰 창이 위: {mid}");
    }

    /// 검토 R6·R11: 터무니없는 padding·터미널 커서 자리에도 패닉 없이, 줄의 제어 문자는 그리지 않는다
    #[test]
    fn lua_window_odd_values_and_control_chars() {
        use crate::panel::{Anchor, Border, Dim, Float, Relative, WinCfg};
        let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        let fl = Float { relative: Relative::Screen, row: i32::MAX, col: i32::MIN, width: Dim::Cells(20), height: Dim::Cells(5), max_height: None, anchor: Anchor::SE, zindex: 50 };
        lua_win(&s, "odd", &["가\u{1b}[2J나\t다"], WinCfg { float: Some(fl), border: Border::Single, padding: [u16::MAX, u16::MAX, 0, 0], ..Default::default() }, None);
        let n = WinName::intern("odd");
        s.panels.borrow_mut().win_mut(n).unwrap().term_cursor = Some((u16::MAX, u16::MAX));
        s.set_focus(n);
        let _ = screen(&mut s, 40, 12);
        s.panels.borrow_mut().win_mut(n).unwrap().cfg.padding = [0; 4];
        let out = screen(&mut s, 40, 12);
        assert!(out.contains("가[2J나 다") && !out.contains('\u{1b}'), "ESC는 빼고 탭은 빈칸:\n{out}");
    }

    /// 검토 R3: `relative = "cursor"`는 처음 놓을 때 정해 둔 기준 자리를 쓴다 (지난 프레임의 터미널 커서를 프레임마다 따라가지 않는다)
    #[test]
    fn cursor_relative_float_keeps_its_anchor() {
        use crate::panel::{Anchor, Dim, Float, Relative, WinCfg};
        let s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        let fl = Float { relative: Relative::Cursor, row: 1, col: 0, width: Dim::Cells(10), height: Dim::Cells(3), max_height: None, anchor: Anchor::NW, zindex: 50 };
        lua_win(&s, "menu", &["a"], WinCfg { float: Some(fl), ..Default::default() }, None);
        let n = WinName::intern("menu");
        let screen = Rect::new(0, 0, 80, 24);
        let at = |cur: Position| float_rect(s.panels.borrow().win(n).unwrap(), 1, screen, Some(cur), &|_| None).unwrap();
        assert_eq!(at(Position::new(5, 5)), Rect::new(5, 6, 10, 3), "기준 자리를 아직 정하지 않았으면 지금 커서");
        s.panels.borrow_mut().win_mut(n).unwrap().cursor_anchor = Some((5, 5));
        assert_eq!(at(Position::new(9, 7)), Rect::new(5, 6, 10, 3), "정해 둔 자리 (커서가 창 안으로 옮겨도 걷지 않는다)");
    }

    /// 엔진 커서·커서 줄·감기 (cursor = "engine", wrap): 커서 줄이 보이게 맨 위 줄을 옮긴다 (scrolloff)
    #[test]
    fn lua_window_cursor_follows_and_wraps() {
        use crate::panel::{Anchor, Border, Dim, Float, Relative, WinCfg};
        let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        let lines: Vec<String> = (0..20).map(|i| format!("줄{i}")).collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let fl = Float { relative: Relative::Screen, row: 1, col: 2, width: Dim::Cells(12), height: Dim::Cells(7), max_height: None, anchor: Anchor::NW, zindex: 50 };
        lua_win(&s, "list", &refs, WinCfg { float: Some(fl), border: Border::Single, scrolloff: 1, cursorline: true, ..Default::default() }, None);
        let n = WinName::intern("list");
        s.set_focus(n);
        let _ = screen(&mut s, 40, 12);
        s.handle_n(crate::keymap::Action::WinCursorDown, Some(7));
        let out = screen(&mut s, 40, 12);
        let v = s.panels.borrow().win(n).unwrap().view;
        assert_eq!(s.panels.borrow().win(n).unwrap().cursor, 7);
        assert_eq!(v.top, 4, "커서 7, 높이 5, scrolloff 1 → 커서 아래 한 줄을 남긴다:\n{out}");
        s.handle_n(crate::keymap::Action::WinCursorLast, None);
        let _ = screen(&mut s, 40, 12);
        assert_eq!(s.panels.borrow().win(n).unwrap().view.top, 15);
        s.handle_n(crate::keymap::Action::WinCursorFirst, Some(3));
        assert_eq!(s.panels.borrow().win(n).unwrap().cursor, 2, "숫자 접두면 그 번째 줄");
        // 감기: 폭 10칸에 긴 줄
        {
            let mut p = s.panels.borrow_mut();
            let b = p.win(n).unwrap().buf;
            p.set_lines(b, 0, -1, vec![crate::panel::PLine { chunks: vec![crate::panel::Chunk::plain("가나다라마바사아자차카")], data: None }]).unwrap();
            p.win_mut(n).unwrap().cfg.wrap = true;
        }
        let out = screen(&mut s, 40, 12);
        assert!(out.contains("│가나다라마│") && out.contains("│바사아자차│") && out.contains("│카"), "감는다:\n{out}");
    }

    /// 대화 창 링크 칸이 백엔드에 넘어간다 (로드맵 U-h): 블록 여백 뒤 열, id = 블록.링크, 넓은 글자의 뒤 칸은 빼고
    #[test]
    fn transcript_links_reach_the_backend() {
        let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        s.transcript.items.push(Item::User { text: "질문".into(), message_id: None });
        s.transcript.items.push(Item::Agent { text: "보기 [문서](https://a.b/x) 끝".into(), message_id: None, open: false });
        let shared = crate::hyperlink::Shared::default();
        s.hyperlinks = Some(shared.clone());
        let mut t = Terminal::new(TestBackend::new(60, 14)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let m: std::collections::HashMap<_, _> = shared.lock().unwrap().clone();
        let mut cells: Vec<(u16, u16)> = m.keys().copied().collect();
        cells.sort_by_key(|&(x, y)| (y, x));
        let buf = t.backend().buffer();
        let text: String = cells.iter().map(|&(x, y)| buf[(x, y)].symbol().to_string()).collect();
        assert_eq!(text, "문서 (https://a.b/x)", "{cells:?}");
        assert!(m.values().all(|k| k.id == "1.0" && k.url == "https://a.b/x"));
        let (x, y) = cells[0];
        assert_eq!(buf[(x - 5, y)].symbol(), "보", "블록 여백 2칸 + \"보기 \" 뒤");
        assert_eq!(x, 2 + 5);
        // 끄면 아무것도 남기지 않는다
        s.hyperlinks = None;
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert!(s.link_cells.is_empty());
    }

    /// 대화 창을 그린 뒤 떠 있는 창이 덮은 칸은 링크에서 뺀다
    #[test]
    fn covered_link_cells_are_dropped() {
        let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        let shared = crate::hyperlink::Shared::default();
        s.hyperlinks = Some(shared.clone());
        let key = std::sync::Arc::new(crate::hyperlink::LinkKey::new("1.0", "https://a.b"));
        let mut buf = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 4, 1));
        buf[(0, 0)].set_symbol("a");
        buf[(1, 0)].set_symbol("b");
        s.link_cells = vec![((0, 0), key.clone(), buf[(0, 0)].clone()), ((1, 0), key.clone(), buf[(1, 0)].clone())];
        buf[(1, 0)].set_symbol("┌");
        publish_links(&buf, &mut s);
        let m: std::collections::HashMap<_, _> = shared.lock().unwrap().clone();
        assert_eq!(m.keys().copied().collect::<Vec<_>>(), vec![(0, 0)]);
    }

    /// 머리줄 (줄 번호, 줄): ` · <label>`이 든 마지막 줄 (세션 이름, 또는 이름 칸이 비었을 때 권한 모드 뒤의 세션 id 8자, porchr-ui#9)
    fn header_of<'a>(scr: &'a str, label: &str) -> (usize, &'a str) {
        let mark = format!(" · {label}");
        scr.lines().enumerate().filter(|(_, l)| l.contains(&mark)).last().unwrap_or_else(|| panic!("머리줄({label})이 없다\n{scr}"))
    }

    /// 이어받음 줄·앞 대화 블록 (로드맵 U-d2, ADR-0038): 앞 대화는 처음에 접히고(머리 줄에 CLI 이름·마지막 압축 뒤·줄 수), 펴면 CLI가 내보낸
    /// 글 그대로 (맨 앞 빈 줄만 그리지 않는다), 받지 못했으면 그 까닭 한 줄 (접을 것이 없다). 복사하면 글 그대로
    #[test]
    fn adopted_line_and_prior_conversation_block() {
        use crate::model::{tests::raw, Transcript};
        use porchr_proto::{AgentSessionAdopted, EventBody, PriorConversation};
        let text_of = |rows: Vec<ScreenRow>| rows.iter().map(|r| r.line.spans.iter().map(|s| s.content.as_ref()).collect::<String>()).collect::<Vec<_>>();
        let cx = Cx::bare("/w");
        let mut t = Transcript::default();
        t.apply(&raw(1, EventBody::AgentSessionAdopted(AgentSessionAdopted { agent_session_id: "aaaa1111-2222".into(), cwd: "/w/x".into(), fork: false, title: Some("바깥".into()) })));
        let export = "\n❯ 바깥에서 한 질문\n\n⏺ 답\n".to_string();
        t.apply(&raw(2, EventBody::PriorConversation(PriorConversation { agent_session_id: "aaaa1111-2222".into(), text: Some(export.clone()), default_filename: None, error: None })));
        let adopted = text_of(item_lines(&t.items[0], 80, &cx)).join("");
        assert!(adopted.contains("이어받음: Claude Code 세션 바깥 (aaaa1111) · /w/x"), "{adopted}");
        assert!(t.items[1].collapsed() && t.items[1].foldable(), "앞 대화는 처음에 접혀 있다");
        let shut = text_of(item_lines(&t.items[1], 80, &cx));
        assert_eq!(shut, vec!["▸ Claude Code가 내보낸 앞 대화 · 마지막 압축 뒤 · 3줄".to_string()]);
        assert!(t.items[1].toggle());
        let open = text_of(item_lines(&t.items[1], 80, &cx));
        assert_eq!(open[1..], ["  ❯ 바깥에서 한 질문".to_string(), "  ".to_string(), "  ⏺ 답".to_string()], "글 그대로 (맨 앞 빈 줄은 그리지 않는다): {open:?}");
        assert_eq!(item_source(&t.items[1], "/w").as_deref(), Some(export.as_str()), "복사하면 CLI가 준 글 그대로");
        t.apply(&raw(3, EventBody::AgentSessionAdopted(AgentSessionAdopted { agent_session_id: "bbbb3333".into(), cwd: "/w".into(), fork: true, title: None })));
        let fork_line = text_of(item_lines(&t.items[2], 120, &cx)).join("");
        assert!(fork_line.contains("fork로 이어받음: Claude Code 세션 bbbb3333 · 원래 세션은 그대로"), "이름이 없으면 id만 (겹치지 않게): {fork_line}");
        t.apply(&raw(4, EventBody::PriorConversation(PriorConversation { agent_session_id: "bbbb3333".into(), text: None, default_filename: None, error: Some("답이 없었다".into()) })));
        assert!(!t.items[3].foldable() && !t.items[3].collapsed(), "받지 못했으면 펼 것이 없다");
        assert!(text_of(item_lines(&t.items[3], 120, &cx)).join("").contains("앞 대화를 받지 못했다: 답이 없었다"));
    }

    #[test]
    fn multiturn_screen() {
        let mut s = state_with("multiturn", false);
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("❯ 암호는 '바나나'야."), "{scr}");
        assert!(scr.contains("바나나"), "{scr}");
        assert!(scr.contains("✻ Worked"), "{scr}");
        let (_, header) = header_of(&scr, "9da9b80e");
        assert!(header.contains("9da9b80e · idle") && !header.contains("구독") && !header.starts_with("porchr"), "로그인·porchr 글은 머리줄에 없다\n{scr}");
        assert!(header.contains("ctx 3%"), "usage_update는 머리줄의 ctx %로\n{scr}");
        assert!(header.contains(" | ses 4% | wk 9%"), "rate_limit은 ses/wk로 (옛 기록이라 남은 시간은 없다)\n{scr}");
        assert!(!scr.contains("MCP 연결 중"), "연결 중인 MCP가 없으면 안 보인다\n{scr}");
        assert!(scr.contains("Ctrl+Q 나가기"), "{scr}");
    }

    #[test]
    fn compat_warning_in_header_and_mcp_in_agent_line_only_during_turn() {
        let mut s = state_with("multiturn", false);
        let srv = |n: &str, st: &str| McpServerStatus { name: n.into(), status: st.into() };
        push(&mut s, EventBody::SessionState(SessionStatePatch { mcp_servers: Some(vec![srv("a", "pending"), srv("b", "connected")]), ..Default::default() }));
        s.compat = Some(CompatWarning { tag: "[프로토콜 다름: 코어 2 · UI 1]".into(), message: "올린다".into() });
        let scr = screen(&mut s, 140, 10);
        let (_, header) = header_of(&scr, "9da9b80e");
        assert!(header.contains("[프로토콜 다름: 코어 2 · UI 1]"), "{header}");
        assert!(!scr.contains("Connecting MCP"), "턴이 끝난 뒤의 MCP 연결 중은 낡은 값이라 안 보인다\n{scr}");
        push(&mut s, EventBody::SessionState(SessionStatePatch::state(SessionState::Running)));
        let scr = screen(&mut s, 140, 10);
        assert!(scr.contains("Connecting MCP servers (1)"), "턴 동안은 에이전트 줄에\n{scr}");
        assert!(!scr.lines().next().unwrap().contains("MCP"), "머리줄에는 없다\n{scr}");
    }

    #[test]
    fn nfd_hangul_is_drawn_composed_but_text_stays() {
        // 점검 A 고칠 것 9: Finder가 만든 NFD 한글(보 = ᄇ + ᅩ)은 그릴 때만 완성형으로 (tmux 3.5a가 풀어진 모음을 한 칸씩 센다)
        let nfd = "[\u{1107}\u{1169}\u{1100}\u{1169}\u{1109}\u{1165}_\u{110E}\u{116C}\u{110C}\u{1169}\u{11BC}.txt]";
        let old = "\u{1100}\u{119E}"; // 옛한글 ᄀ + ᆞ: 합칠 완성형이 없다
        let old_final = "\u{1100}\u{1161}\u{11F0}"; // ᄀ + ᅡ + 옛 끝소리 ᇰ: 반만 합치면(가 + ᇰ) tmux가 여전히 민다 (검토 R1)
        let mut s = state_with("multiturn", false);
        s.input.insert_str(&format!("{nfd} {old} {old_final} e\u{0301}"));
        let scr = screen(&mut s, 100, 24);
        let line = scr.lines().find(|l| l.contains(".txt]")).expect(&scr);
        assert!(line.contains(&format!("[보고서_최종.txt] {old} {old_final} e\u{0301}")), "한글만 완성형으로, 옛한글·é는 그대로\n{line:?}");
        assert!(!line.contains('\u{1169}'), "{line:?}");
        assert_eq!(s.input.text(), format!("{nfd} {old} {old_final} e\u{0301}"), "입력창 글은 원래 글 그대로 (그리기만)");
        let at = |l: &str| l.find("txt]").map(|i| l[..i].width());
        let mut plain = state_with("multiturn", false);
        plain.input.insert_str("[보고서_최종.txt]");
        let p = screen(&mut plain, 100, 24);
        assert_eq!(at(line), at(p.lines().find(|l| l.contains(".txt]")).unwrap()), "폭은 NFC로 친 글과 같다");
    }

    #[test]
    fn version_gap_stays_in_agent_line_even_when_idle() {
        let mut s = state_with("multiturn", false);
        s.core_gap = porchr_client::VersionGap::of("0.1.0", "0.1.0");
        assert!(s.core_gap.is_none(), "판이 같으면 차이가 없다");
        assert!(!screen(&mut s, 100, 14).contains("installed"), "판이 같으면 줄이 없다 (검토 U4)");
        s.core_gap = porchr_client::VersionGap::of("0.1.0", "0.1.1");
        let scr = screen(&mut s, 100, 14);
        assert!(scr.contains("  porchr 0.1.1 installed · core 0.1.0 running · porchr stop when no turn is running"), "idle에도 에이전트 줄에 남는다\n{scr}");
        assert!(!header_of(&scr, "9da9b80e").1.contains("0.1.1"), "머리줄에는 없다\n{scr}");
        push(&mut s, EventBody::SessionState(SessionStatePatch::state(SessionState::Running)));
        let scr = screen(&mut s, 140, 14);
        assert!(scr.contains("Thinking…") && scr.contains("porchr 0.1.1 installed"), "턴 동안은 진행 뒤에\n{scr}");
    }

    #[test]
    fn agent_line_shows_turn_progress_and_waits() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        let scr = screen(&mut s, 100, 14);
        assert!(!scr.contains("Thinking…") && !scr.contains('◆'), "idle이면 에이전트 줄이 없다\n{scr}");
        let mut ev = raw(s.transcript.last_seq + 1, EventBody::SessionState(SessionStatePatch::state(SessionState::Running)));
        ev.ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64 - 75_000;
        s.apply_event(&ev);
        let scr = screen(&mut s, 100, 14);
        let line = scr.lines().find(|l| l.contains("Thinking…")).expect(&scr);
        // 설정 lang(시험은 한국어)과 상관없이 영어 하나 (Claude Code 진행 줄 모양, ADR-0028 추가)
        assert!(line.contains("✻ Thinking… (1m 15s) · Ctrl+X to stop"), "{line}");
        let input_top = scr.lines().position(|l| l.starts_with("┌ 입력")).unwrap();
        assert_eq!(scr.lines().position(|l| l.contains("Thinking…")), Some(input_top - 2), "대화 창 맨 아래, 대화 창과 입력창 사이는 한 줄\n{scr}");
        assert!(scr.lines().nth(input_top - 1).unwrap().trim().is_empty(), "띄운 줄은 비어 있다\n{scr}");
        assert!(scr.lines().nth(input_top - 3).unwrap().trim().is_empty(), "본문과 진행 줄 사이도 빈 줄 하나 (Claude Code와 같다)\n{scr}");
        // 응답 길이 ÷ 4가 토큰 (코어 알림 session.turn_progress)
        s.transcript.status.set_turn_chars(4_800);
        let scr = screen(&mut s, 100, 14);
        assert!(scr.contains("✻ Thinking… (1m 15s · ↓ 1.2k tokens) · Ctrl+X to stop"), "{scr}");
        // idle이어도 대화 창과 입력창 사이는 한 줄
        let mut idle = state_with("multiturn", false);
        let scr = screen(&mut idle, 100, 14);
        let input_top = scr.lines().position(|l| l.starts_with("┌ 입력")).unwrap();
        assert!(scr.lines().nth(input_top - 1).unwrap().trim().is_empty(), "idle: 입력창 바로 위는 빈 줄\n{scr}");
        assert!(scr.lines().nth(input_top - 2).unwrap().contains("✻ Worked"), "idle: 그 위가 대화 마지막 줄\n{scr}");
        assert!(s.spinning(), "턴 중에는 도는 아이콘이 있다 (다시 그린다)");
        // 대화 창이 아주 낮으면 띄우지 않는다
        let scr = screen(&mut s, 100, 9);
        let input_top = scr.lines().position(|l| l.starts_with("┌ 입력")).unwrap();
        assert_eq!(scr.lines().position(|l| l.contains("Thinking…")), Some(input_top - 1), "낮은 화면\n{scr}");
        // 다른 세션 답 대기도 에이전트 줄에, 플러그인 키로 안내
        with_sessions(&mut s);
        s.key_names.insert(Action::SessionNextWaiting, "Space aj".into());
        let scr = screen(&mut s, 160, 14);
        assert!(scr.contains("1 other session waiting · Space aj to go"), "{scr}");
        assert!(!scr.lines().next().unwrap().contains("other session"), "머리줄에서는 뺐다\n{scr}");
        // 도는 도구
        let mut s = state_with("permission", true);
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("◆ Waiting for permission (1)"), "답 대기\n{scr}");
        assert!(!scr.contains("Tab to answer"), "답 창에 있으면 답 창 키는 안내하지 않는다\n{scr}");
        s.agentline = Some(Some("플러그인 문구".into()));
        assert!(screen(&mut s, 100, 30).contains("  플러그인 문구"), "플러그인이 문구를 바꾼다");
        s.agentline = Some(None);
        assert!(!screen(&mut s, 100, 30).contains('◆'), "플러그인이 nil을 주면 숨긴다");
    }

    #[test]
    fn input_hides_while_ask_window_is_up_and_mode_moves_to_agent_line() {
        let mut s = state_with("permission", true);
        s.mode_label = Some("NORMAL".into());
        assert_eq!(s.focus, WinName::PERMISSION);
        let scr = screen(&mut s, 100, 30);
        assert!(!scr.contains("┌ 입력"), "답 창이 뜨면 입력창을 숨긴다\n{scr}");
        assert!(scr.contains("  NORMAL · ◆ Waiting for permission (1)"), "숨었을 때 모드는 에이전트 줄 맨 앞\n{scr}");
        s.handle(crate::keymap::Action::FocusInput);
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("┌ 입력 · NORMAL"), "입력창에 가면 보인다\n{scr}");
        // 꺼 둔 입력창
        let mut s = state_with("multiturn", false);
        s.mode_label = Some("NORMAL".into());
        s.handle(crate::keymap::Action::InputToggle);
        let scr = screen(&mut s, 100, 14);
        assert!(!scr.contains("┌ 입력"), "{scr}");
        assert!(scr.lines().nth(11).unwrap().contains("NORMAL"), "idle이어도 모드는 대화 맨 아래 에이전트 줄에 (머리줄·바닥 안내 줄 위. 아래 창이 없으면 띄우지 않는다)\n{scr}");
        assert!(!s.spinning(), "idle이면 돌지 않는다");
    }

    #[test]
    fn permission_bar_and_tool_summary() {
        let mut s = state_with("permission", true);
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("┌ 권한 요청 "), "{scr}");
        assert!(scr.contains("❯ 1. 허용"), "처음 선택은 허용\n{scr}");
        assert!(scr.contains("2. 이번 세션 동안 편집은 묻지 않기"), "무엇을 묻지 않게 되는지\n{scr}");
        assert!(scr.contains("3. 거절") && scr.contains("4. 거절하고 할 말 쓰기…"), "{scr}");
        assert!(scr.contains("↑↓ 고르기 · 1~4 바로 답 · Enter 확정"), "{scr}");
        assert!(scr.contains("Write target.txt"), "작업 폴더 경로는 줄인다\n{scr}");
        assert!(scr.contains("쓸 내용: allowed"), "무엇을 하려는지 보여 준다\n{scr}");
        assert!(scr.contains("새 내용 1줄"), "Write 블록에 diff 요약\n{scr}");
        assert!(scr.contains("awaiting_permission"), "{scr}");
    }

    #[test]
    fn reject_with_message_has_a_text_line_with_cursor() {
        let mut s = state_with("permission", true);
        s.ask.as_mut().unwrap().settle = std::time::Duration::ZERO;
        let k = |c| ratatui::crossterm::event::KeyEvent::new(ratatui::crossterm::event::KeyCode::Char(c), ratatui::crossterm::event::KeyModifiers::NONE);
        s.ask_key(&k('4'));
        for c in "다른 파일로".chars() {
            s.ask_key(&k(c));
        }
        let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("거절 이유 (에이전트에게 보여 준다)"), "{scr}");
        assert!(scr.contains("› 다른 파일로"), "{scr}");
        let row = scr.lines().position(|l| l.contains("› 다른 파일로")).unwrap() as u16;
        let pos = t.get_cursor_position().unwrap();
        assert_eq!(pos.y, row, "커서가 쓰기 칸에 있어야 한다 (한글 조합 자리)");
        assert_eq!(pos.x, 4 + str_width("다른 파일로") as u16, "{pos:?}");
    }

    #[test]
    fn plan_approval_window_shows_the_plan() {
        let mut s = state_with("plan", true);
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("┌ 계획 승인 "), "{scr}");
        assert!(scr.contains("Claude가 계획을 승인받으려 한다"), "{scr}");
        assert!(scr.contains("hello.txt 생성"), "계획 글이 보여야 한다\n{scr}");
        assert!(scr.contains("❯ 1. 승인 (편집은 물어본다)"), "{scr}");
        assert!(scr.contains("2. 승인하고 이번 세션 동안 편집은 묻지 않기"), "{scr}");
        assert!(scr.contains("3. 거절 (계획을 이어 간다)"), "{scr}");
        assert!(scr.contains("PgUp/PgDn 계획"), "{scr}");
        // 낮은 화면에서는 계획을 줄이고 넘기며 본다. 답 줄은 늘 보인다
        let scr = screen(&mut s, 100, 22);
        assert!(scr.contains("PgDn 더 보기"), "{scr}");
        assert!(scr.contains("3. 거절 (계획을 이어 간다)"), "{scr}");
        // 끝난 뒤 대화에는 계획 글이 남는다
        let mut s = state_with("plan", false);
        let scr = screen(&mut s, 100, 80);
        assert!(scr.contains("→ 승인하고 이번 세션 동안 편집은 묻지 않기 (porchr-cli)"), "{scr}");
        assert!(scr.contains("hello.txt 생성"), "{scr}");
        assert!(scr.contains("⏸ manual · "), "승인 뒤 바뀐 권한 모드가 머리줄에 (Claude Code의 default는 manual로)\n{scr}");
    }

    #[test]
    fn question_window_and_answer_block() {
        let mut s = state_with("question", true);
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("┌ Claude의 질문 "), "{scr}");
        assert!(scr.contains("색상") && scr.contains("좋아하는 색은 무엇인가요?"), "{scr}");
        assert!(scr.contains("❯ 1. 빨강  빨간색"), "{scr}");
        assert!(scr.contains("3. 직접 쓰기…") && scr.contains("4. 건너뛰기") && scr.contains("5. 답하지 않기"), "{scr}");
        assert!(scr.contains("? 질문 · 좋아하는 색은 무엇인가요?") && scr.contains("기다리는 중"), "대화에 질문 블록\n{scr}");
        let mut s = state_with("question", false);
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("색상: 빨강") && scr.contains("→ 답함 (porchr-cli)"), "{scr}");
        assert!(!scr.contains("┌ Claude의 질문"), "답하면 답 창이 닫힌다\n{scr}");
    }

    #[test]
    fn markdown_message_from_recording() {
        let mut s = state_with("markdown", false);
        let scr = screen(&mut s, 100, 70);
        for want in [
            "  정리",
            "이 문서는 마크다운 렌더링을 확인하려고",
            "• 첫 번째 항목",
            "  ◦ 안쪽 항목 A",
            "1. 프로젝트를 만듭니다.",
            "╭ rust",
            "│ fn main() {",
            "│     println!(\"안녕하세요, 러스트!\");",
            "이름 │ 역할   │ 상태",
            "─────┼────────┼────────",
            "철수 │ 개발   │ 진행 중",
            "▎ 짧고 분명하게 쓰는 것이 가장 좋습니다.",
        ] {
            assert!(scr.contains(want), "{want:?}가 보여야 한다\n{scr}");
        }
        for gone in ["# 정리", "**", "```", "| ---"] {
            assert!(!scr.contains(gone), "{gone:?}는 보이지 않아야 한다\n{scr}");
        }
        let agent = s.transcript.items.iter().position(|i| matches!(i, Item::Agent { .. })).unwrap();
        let bold = s.md_cache[&agent].2.iter().flat_map(|l| l.line.spans.iter()).find(|sp| sp.content.contains("마크다운 렌더링")).unwrap().style;
        assert!(bold.add_modifier.contains(Modifier::BOLD), "조각 경계에서 잘린 **도 굵게");
    }

    #[test]
    fn markdown_redraws_while_streaming_and_on_resize() {
        let mut s = UiState::new("s".into(), CWD.into(), None);
        let mut saw_open_bold = false;
        for ev in fixture("markdown") {
            s.apply_event(&ev);
            for w in [40u16, 100] {
                let scr = screen(&mut s, w, 30);
                for line in scr.lines() {
                    assert!(UnicodeWidthStr::width(line) <= w as usize, "{w}칸을 넘은 줄: {line}");
                }
                saw_open_bold |= scr.contains("래 코드를 **");
            }
        }
        assert!(saw_open_bold, "닫히기 전의 **는 그대로 보였다가, 닫히면 굵게 다시 그린다");
        let agent = s.transcript.items.iter().position(|i| matches!(i, Item::Agent { .. })).unwrap();
        screen(&mut s, 100, 30);
        let wide = s.md_cache[&agent].2.len();
        screen(&mut s, 40, 30);
        assert!(s.md_cache[&agent].2.len() > wide, "폭이 바뀌면 다시 나눈다");
    }

    fn with_sessions(s: &mut UiState) {
        use crate::sessions::tests::{info, perm};
        let mut me = info(&s.session_id, SessionState::Idle, 1, 5);
        me.title = Some("지금 세션 이름".into());
        let mut other = info("bbbbbbbb-2", SessionState::AwaitingPermission, 2, 9);
        other.title = Some("다른 일".into());
        other.pending_permissions.push(perm("r"));
        s.sessions.set_all(vec![me, other, info("cccccccc-3", SessionState::Running, 3, 7)]);
    }

    /// main·sub (로드맵 P4-1): 트리 줄의 들여쓰기·접기 표시·상대 경로, 머리줄 sub 표시, 지우기 창의 두 갈래
    #[test]
    fn tree_draws_main_sub_and_delete_offers_main_only() {
        use crate::keymap::Action;
        use crate::sessions::tests::{info, perm};
        let mut s = state_with("multiturn", false);
        let main_id = "mmmmmmmm-1".to_string();
        let mut me = info(&s.session_id, SessionState::Idle, 2, 5);
        (me.title, me.cwd, me.parent_session_id) = (Some("지금 sub".into()), "/w/deep/er".into(), Some(main_id.clone()));
        let mut main = info(&main_id, SessionState::Idle, 1, 5);
        main.title = Some("메인".into());
        let mut waiting = info("wwwwwwww-3", SessionState::AwaitingPermission, 3, 5);
        (waiting.title, waiting.parent_session_id) = (Some("기다리는 sub".into()), Some(main_id.clone()));
        waiting.pending_permissions.push(perm("r"));
        s.sessions.set_all(vec![main, me, waiting]);
        s.handle(Action::TreeToggle);
        let scr = screen(&mut s, 120, 20);
        let lines: Vec<&str> = scr.lines().collect();
        assert!(lines[1].starts_with("│  ▾ /w (3)"), "{scr}");
        assert!(lines[2].starts_with("│  ▾ ·  메인"), "sub가 있는 main 줄은 접기 표시\n{scr}");
        assert!(lines[3].starts_with("│      ?1 기다리는 sub"), "sub는 한 칸 더\n{scr}");
        assert!(lines[4].starts_with("│❯     ·  지금 sub · deep/er"), "폴더가 다른 sub는 main 폴더에서의 상대 경로\n{scr}");
        // 긴 상대 경로는 앞을 잘라 이름 몫을 남긴다 (검토 R5): 트리 폭(32) 안, 이름 앞 10칸은 보인다
        let mut deep = info("dddddddd-4", SessionState::Idle, 4, 5);
        (deep.title, deep.cwd, deep.parent_session_id) = (Some("깊은 sub 이름".into()), "/w/some/deeply/nested/folder".into(), Some(main_id.clone()));
        s.sessions.update(deep);
        let scr = screen(&mut s, 120, 20);
        let row = scr.lines().find(|l| l.contains("깊은 sub")).unwrap_or_default().to_string();
        assert!(row.starts_with("│      ·  깊은 sub … · …/folder│"), "이름 10칸, 경로는 앞을 잘라 트리 폭 안 (오른쪽 테두리가 그 자리)\n{row}");
        s.sessions.list.retain(|i| i.session_id != "dddddddd-4");
        let wide = screen(&mut s, 160, 20);
        assert!(wide.contains("idle · mmmmmmmm의 sub · 지금 sub"), "머리줄: 상태 뒤에 부모 main, 맨 오른쪽에 세션 이름\n{wide}");
        assert!(!scr.contains("의 sub · 지금 sub") && scr.contains("idle · 지금 sub"), "좁으면 sub 표시를 먼저 뺀다 (트리에 보인다)\n{scr}");
        s.handle(Action::TreeCollapse);
        let scr = screen(&mut s, 120, 20);
        assert!(scr.lines().nth(2).unwrap().starts_with("│❯ ▸ ·  메인 (2) ?1"), "접힌 main: sub 수와 안쪽까지 합한 답 대기 수\n{scr}");
        // 지우기: sub가 딸린 main이면 y 같이 / m main만
        s.key_names.insert(Action::TreeDelete, "d".into());
        s.handle(Action::TreeDelete);
        let scr = screen(&mut s, 120, 20);
        assert!(scr.contains("· 메인 · sub 2개") && scr.contains("sub 2개도 같이 휴지통으로"), "{scr}");
        assert!(scr.contains("y·Enter 같이 지우기 · m main만 · n·Esc 그만두기"), "{scr}");
        let k = |c| ratatui::crossterm::event::KeyEvent::new(c, ratatui::crossterm::event::KeyModifiers::NONE);
        assert_eq!(s.overlay_key(&k(ratatui::crossterm::event::KeyCode::Char('ㅡ'))), Some(vec![crate::Effect::DeleteSessionsKeepSubs(vec![main_id.clone()])]), "한글 상태 ㅡ도 m");
        s.handle(Action::TreeDelete);
        assert_eq!(s.overlay_key(&k(ratatui::crossterm::event::KeyCode::Char('y'))), Some(vec![crate::Effect::DeleteSessions(vec![main_id.clone()])]));
        // sub가 없거나 sub까지 다 고른 것이면 갈래는 하나 (m은 아무것도 하지 않는다)
        s.handle(Action::TreeExpand);
        s.handle(Action::TreeDown);
        s.handle(Action::TreeDelete);
        let scr = screen(&mut s, 120, 20);
        assert!(scr.contains("y·Enter 지우기 · n·Esc 그만두기") && !scr.contains("m main만"), "{scr}");
        assert_eq!(s.overlay_key(&k(ratatui::crossterm::event::KeyCode::Char('m'))), Some(vec![]), "갈래가 하나면 m은 그대로");
        assert!(s.confirm.is_some());
    }

    #[test]
    fn theme_paints_background_floats_and_search() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        assert!(s.set_theme("catppuccin-mocha"));
        let (base, mantle) = (Color::Rgb(0x1e, 0x1e, 0x2e), Color::Rgb(0x18, 0x18, 0x25));
        let mut t = Terminal::new(TestBackend::new(100, 24)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        // 넓은 글자(한글)의 뒤 칸은 ratatui가 비워 둔다 (터미널은 앞 글자의 바탕으로 두 칸을 칠한다)
        let bgs = |t: &Terminal<TestBackend>| -> Vec<Color> {
            let b = t.backend().buffer();
            let mut v = vec![];
            for y in 0..b.area.height {
                let mut skip = 0;
                for x in 0..b.area.width {
                    let c = b.cell((x, y)).unwrap();
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    skip = UnicodeWidthStr::width(c.symbol()).saturating_sub(1);
                    v.push(c.bg);
                }
            }
            v
        };
        // 사용자 글 줄은 제 바탕 (porchr-ui#8)
        let user_bg = crate::theme::hl(Hl::UserPromptBg).bg;
        assert!(bgs(&t).iter().all(|c| *c == base || Some(*c) == user_bg), "Normal 바탕이 화면 전체에");
        assert!(!s.md_cache.is_empty());
        // 떠 있는 창은 NormalFloat 바탕, 양옆 한 칸과 바깥은 Normal
        s.handle(Action::SessionPick);
        t.draw(|f| draw(f, &mut s)).unwrap();
        let buf = t.backend().buffer();
        let floats = buf.content().iter().filter(|c| c.bg == mantle).count();
        assert!(floats > 100, "고르기 창 바탕: {floats}칸");
        assert_eq!(buf.cell((0, 0)).unwrap().bg, base);
        assert_eq!(buf.cell((1, 12)).unwrap().bg, base, "고르기 창 왼쪽 바깥 칸");
        s.picker = None;
        // 찾은 곳은 테마의 Search 색
        s.input.insert_str("바나나 바나나");
        s.last_search = Some(crate::search::LastSearch { pattern: crate::search::Pattern::typed("바나나", Default::default()), backward: false });
        s.hl_on = true;
        t.draw(|f| draw(f, &mut s)).unwrap();
        let search_bg = crate::theme::current().style(Hl::Search).bg.unwrap();
        assert!(t.backend().buffer().content().iter().any(|c| c.bg == search_bg && c.symbol() == "바"), "찾은 곳 칠하기");
        // terminal로 돌아오면 바탕을 칠하지 않고, 그린 Markdown도 다시 그린다
        assert!(s.set_theme("terminal"));
        assert!(s.md_cache.is_empty(), "테마를 바꾸면 Markdown 캐시를 비운다");
        s.hl_on = false;
        t.draw(|f| draw(f, &mut s)).unwrap();
        // 사용자 글 줄만 Claude Code의 바탕 237 (porchr-ui#8)
        assert!(bgs(&t).iter().all(|c| *c == Color::Reset || *c == Color::Indexed(237)));
        assert!(!s.set_theme("없는 테마") && s.live_notices(3).iter().any(|n| n.contains("없는 테마")));
    }

    /// 머리줄 (로드맵 U-c): 왼쪽은 사용자 Claude Code 상태줄 차례·색, 한도는 코어가 모은 값, 오른쪽 끝은 세션 이름. 좁으면 덜 중요한 것부터 뺀다
    #[test]
    fn header_follows_the_claude_code_status_line() {
        use porchr_proto::rpc::AgentUsage;
        use porchr_proto::{RateLimit, RateWindow};
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        push(&mut s, EventBody::SessionState(SessionStatePatch { model_name: Some("Opus 5.5".into()), effort: Some(porchr_proto::AppliedEffort { level: Some("high".into()) }), ..Default::default() }));
        s.git_branch.insert(CWD.into(), Some("main*".into()));
        let now = crate::usage::now_secs();
        let w = |n: &str, u: f64, t: u64, st: &str| RateWindow { name: n.into(), utilization: Some(u), resets_at: Some(t), status: Some(st.into()) };
        let usage = |five: &str| RateLimit {
            windows: vec![w("five_hour", 0.09, now + 3 * 3600 + 12 * 60 + 30, five), w("seven_day", 0.22, now + 3 * 86_400 + 4 * 3600 + 30, "allowed")],
            ..Default::default()
        };
        s.usage.update(AgentUsage { agent: "claude".into(), rate_limit: usage("allowed"), ts: 1, session_id: "bbbbbbbb-2".into(), source: Default::default() });
        let mut t = Terminal::new(TestBackend::new(160, 10)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let scr = screen(&mut s, 160, 10);
        let (row, header) = header_of(&scr, "지금 세션 이름");
        assert!(header.starts_with("[Opus 5.5] | sandbox | main* | ctx 3% | ses 9% (3h12m) | wk 22% (3d4h) | eff high "), "이 세션의 rate_limit(4%)이 아니라 코어가 모은 값\n{header}");
        assert!(header.trim_end().ends_with("⏸ manual · 9da9b80e · idle · 지금 세션 이름"), "{header}");
        // 색: 남은 시간 셋, effort
        let color_of = |t: &Terminal<TestBackend>, text: &str| {
            let x = header.find(text).map(|b| UnicodeWidthStr::width(&header[..b])).unwrap() as u16;
            t.backend().buffer().cell((x + 1, row as u16)).unwrap().fg
        };
        assert_eq!(color_of(&t, "(3h12m)"), crate::theme::hl(Hl::Warn).fg.unwrap(), "12시간 안은 주의 색");
        assert_eq!(color_of(&t, "(3d4h)"), crate::theme::hl(Hl::Dim).fg.unwrap(), "그 밖은 흐리게");
        assert_eq!(color_of(&t, "high "), crate::theme::hl(Hl::Warn).fg.unwrap(), "effort high");
        assert_eq!(color_of(&t, "sandbox"), Color::Reset, "글은 보통 글 색 (terminal 테마는 터미널 기본 글자색, 검토 R1)");
        // 막힌 창은 경고 색
        s.usage.update(AgentUsage { agent: "claude".into(), rate_limit: usage("rejected"), ts: 2, session_id: "bbbbbbbb-2".into(), source: Default::default() });
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!(color_of(&t, "ses 9%"), crate::theme::hl(Hl::HeaderAlert).fg.unwrap());
        // 좁으면: 폴더 → 브랜치 → effort → 남은 시간 괄호 … 차례로 빠지고, 권한·id·상태·세션 이름(8칸까지)은 남는다 (이 폭에서는)
        let narrow = screen(&mut s, 80, 10);
        let (_, h) = header_of(&narrow, "지금 세션");
        assert!(!h.contains("sandbox") && !h.contains("main*") && !h.contains("eff") && h.contains("[Opus 5.5] | ctx 3% | ses 9%"), "{h}");
        // effort 다음은 뒤 창의 남은 시간 괄호, 그다음 앞 창의 괄호 (창 % 자체는 더 오래 남는다)
        let mut shortened = false;
        for w in 60..=100u16 {
            let scr = screen(&mut s, w, 10);
            let (_, h) = header_of(&scr, "지금");
            if !h.contains("(3d4h)") {
                assert!(!h.contains("eff"), "{w}칸: {h}");
                shortened |= h.contains("ses 9% (3h12m) | wk 22%");
            }
            if !h.contains("(3h12m)") {
                assert!(!h.contains("(3d4h)"), "{w}칸: {h}");
            }
        }
        assert!(shortened, "남은 시간 괄호만 빼고 창 %는 남는 폭이 있다");
        assert!(h.contains("idle · 지금 세션") && str_width(h.trim_end()) <= 80, "{h}");
        let tiny = screen(&mut s, 40, 10);
        let line = tiny.lines().find(|l| l.contains(" · 지금 세션")).unwrap_or_else(|| panic!("{tiny}"));
        assert!(line.contains("idle") && str_width(line.trim_end()) <= 40, "{line}");
        // 풀리는 때가 지난 창은 빠지고, 100%를 넘은 값은 100%로 (Claude Code 상태줄과 같다)
        let mut r = usage("allowed");
        r.windows[0].resets_at = Some(now - 5);
        r.windows[1].utilization = Some(1.07);
        s.usage.update(AgentUsage { agent: "claude".into(), rate_limit: r, ts: 3, session_id: "bbbbbbbb-2".into(), source: Default::default() });
        let h = header_of(&screen(&mut s, 160, 10), "지금 세션 이름").1.to_string();
        assert!(!h.contains("ses ") && h.contains("ctx 3% | wk 100% (3d4h)"), "{h}");
        // 코어가 모은 값이 없으면 이 세션 값. 풀리는 때가 없는 옛 기록은 받은 때에서 창 길이가 지나면 뺀다 (검토 R6)
        s.usage.agents.clear();
        s.transcript.status.rate_limit_ts = Some((now - 6 * 3600) * 1000);
        let h = header_of(&screen(&mut s, 160, 10), "지금 세션 이름").1.to_string();
        assert!(!h.contains("ses ") && h.contains("ctx 3% | wk 9% | eff"), "옛 5시간 값은 6시간 뒤면 빠지고 7일 값은 남는다: {h}");
        // 브랜치를 모르는 폴더(저장소가 아니다)면 칸이 없다
        s.git_branch.insert(CWD.into(), None);
        assert!(header_of(&screen(&mut s, 160, 10), "지금 세션 이름").1.starts_with("[Opus 5.5] | sandbox | ctx 3%"));
    }

    /// `[ui] transparent` (로드맵 U-c): Normal 바탕은 칠하지 않고, 떠 있는 창·찾기 칠하기 바탕은 그대로
    #[test]
    fn transparent_skips_the_normal_background_only() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        assert!(s.set_theme("catppuccin-mocha"));
        crate::theme::set_transparent(true);
        let (base, mantle) = (Color::Rgb(0x1e, 0x1e, 0x2e), Color::Rgb(0x18, 0x18, 0x25));
        let mut t = Terminal::new(TestBackend::new(100, 24)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let painted = |t: &Terminal<TestBackend>, c: Color| t.backend().buffer().content().iter().filter(|x| x.bg == c).count();
        assert_eq!(painted(&t, base), 0, "Normal 바탕(base)을 칠한 칸이 없다");
        assert_eq!(t.backend().buffer().cell((0, 0)).unwrap().bg, Color::Reset);
        assert_eq!(crate::theme::hl(Hl::Normal).fg, crate::theme::current().style(Hl::Normal).fg, "글 색은 그대로");
        s.handle(Action::SessionPick);
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert!(painted(&t, mantle) > 100, "떠 있는 창 바탕은 그대로");
        crate::theme::set_transparent(false);
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert!(painted(&t, base) > 0, "끄면 다시 칠한다");
        assert!(s.set_theme("terminal"));
    }

    /// 이름 앞 출처 아이콘 (porchr#10): 트리·세션 고르기 창. 이어받기 ⤷, fork(세션 fork·fork로 이어받기) ⑂, 앞 세션 쪽(forkedTo)은 없다.
    /// nerd 아이콘이면 nf-md-import·nf-oct-repo_forked
    #[test]
    fn tree_and_picker_show_origin_icons() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        s.sessions.list[0].forked_to = vec!["bbbbbbbb-2".into()];
        s.sessions.list[1].forked_from = Some(s.session_id.clone());
        s.sessions.list[2].title = Some("바깥 이름".into());
        s.sessions.list[2].adopted_from = Some(porchr_proto::AdoptedFrom { agent_session_id: "dddd".into(), fork: false, title: None });
        s.handle(Action::TreeToggle);
        let scr = screen(&mut s, 120, 30);
        assert!(scr.contains("⑂ 다른 일") && scr.contains("⤷ 바깥 이름"), "트리\n{scr}");
        assert!(!scr.contains("⑂ 지금 세션 이름") && !scr.contains("⤷ 지금"), "앞 세션 쪽에는 아이콘이 없다\n{scr}");
        s.handle(Action::TreeToggle);
        s.handle(Action::SessionPick);
        let scr = screen(&mut s, 120, 30);
        assert!(scr.contains("⑂ 다른 일") && scr.contains("⤷ 바깥 이름"), "세션 고르기 창\n{scr}");
        s.sessions.list[2].adopted_from.as_mut().unwrap().fork = true;
        crate::icons::use_test_nerd(true);
        let scr = screen(&mut s, 120, 30);
        crate::icons::use_test_nerd(false);
        assert!(scr.contains("\u{f402} 다른 일") && scr.contains("\u{f402} 바깥 이름"), "nerd: fork로 이어받기도 fork 아이콘\n{scr}");
        s.sessions.list[2].adopted_from.as_mut().unwrap().fork = false;
        crate::icons::use_test_nerd(true);
        let scr = screen(&mut s, 120, 30);
        crate::icons::use_test_nerd(false);
        assert!(scr.contains("\u{f02fa} 바깥 이름"), "nerd: 이어받기\n{scr}");
    }

    #[test]
    fn nerd_icons_replace_glyphs_and_keep_widths() {
        crate::icons::use_test_nerd(true);
        let mut s = state_with("permission", true);
        with_sessions(&mut s);
        s.handle(crate::keymap::Action::TreeToggle);
        let scr = screen(&mut s, 120, 30);
        crate::icons::use_test_nerd(false);
        assert!(scr.contains("\u{f0f3} Waiting for permission (1)"), "에이전트 줄의 답 대기\n{scr}");
        assert!(scr.contains("\u{f023} 권한 요청 · Write"), "권한 요청 블록\n{scr}");
        assert!(scr.contains("\u{f252} \u{f040} Write"), "도구 블록: 상태 + 종류(고치기)\n{scr}");
        assert!(scr.contains("❯ target.txt"), "사용자 글 머리표는 아이콘 세트와 상관없이 ❯ (porchr-ui#8)\n{scr}");
        assert!(scr.contains("▾ \u{e5fe} /w (3)"), "트리 폴더 아이콘\n{scr}");
        assert!(scr.contains("✻  세션 cccccccc-3") && scr.contains("\u{f059}1 다른 일"), "세션 상태: 도는 세션은 에이전트 줄과 같은 도는 아이콘\n{scr}");
        assert!(scr.contains("\u{f444}  지금 세션 이름"), "쉬는 세션은 작은 점 (nf-oct-dot_fill)\n{scr}");
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 120, "넘친 줄: {line}");
        }
        let scr = screen(&mut s, 120, 30);
        assert!(scr.contains("◆ Waiting for permission (1)") && scr.contains("⚑ 권한 요청"), "plain으로 돌아온다\n{scr}");
    }

    #[test]
    fn input_area_grows_to_half_and_scrolls_with_scrolloff() {
        let mut s = state_with("multiturn", false);
        s.footer = false;
        let text: String = (0..40).map(|i| format!("줄{i}")).collect::<Vec<_>>().join("\n");
        s.input.insert_str(&text);
        // 높이 30: 입력창 + 머리줄은 15줄까지 → 입력창 안 12줄 (테두리 2, 머리줄 1)
        let scr = screen(&mut s, 100, 30);
        let lines: Vec<&str> = scr.lines().collect();
        assert!(lines[15].starts_with("┌ 입력"), "입력창 위 테두리는 화면 절반에서\n{scr}");
        assert_eq!(s.input_view().height, 12);
        assert!(lines[28].starts_with("└") && header_of(&scr, "9da9b80e").0 == 29, "{scr}");
        assert!(lines[27].contains("│줄39"), "커서(끝 줄)가 보인다\n{scr}");
        // 위로 가면: 커서가 위 가장자리에서 4줄 안쪽에 닿을 때까지 보이는 곳은 그대로다
        let top0 = s.input_view().top;
        for _ in 0..7 {
            s.input.up();
        }
        screen(&mut s, 100, 30);
        assert_eq!(s.input_view().top, top0, "커서가 보이는 곳 가운데에 있으면 움직이지 않는다");
        s.input.up();
        screen(&mut s, 100, 30);
        assert_eq!(s.input_view().top, top0 - 1, "위에서 4줄 안쪽을 넘으면 한 줄씩 따라 올라간다");
        assert_eq!(31 - s.input_view().top, 4, "커서(줄31) 위에 4줄");
        // 아래로 갈 때도 같다
        for _ in 0..3 {
            s.input.down();
        }
        screen(&mut s, 100, 30);
        assert_eq!(s.input_view().top, top0 - 1, "아래로 갈 때도 가운데에서는 움직이지 않는다");
        // Ctrl+d·Ctrl+u: 반 화면(6줄)씩 보이는 곳과 커서를 같이
        s.input.clear();
        s.input.insert_str(&text);
        for _ in 0..39 {
            s.input.up();
        }
        screen(&mut s, 100, 30);
        assert_eq!(s.input_view().top, 0);
        s.vi_normal = true;
        s.handle(crate::keymap::Action::Edit(crate::edit::Cmd::HalfPageDown));
        screen(&mut s, 100, 30);
        let at = |s: &UiState| (s.input_view().top, crate::edit::line_of(s.input.text(), s.input.cursor()));
        assert_eq!(at(&s), (6, 10), "보이는 곳은 6줄 내려가고, 커서는 위 가장자리 4줄 안쪽으로");
        s.handle(crate::keymap::Action::Edit(crate::edit::Cmd::HalfPageUp));
        screen(&mut s, 100, 30);
        assert_eq!(at(&s), (0, 4), "Ctrl+u는 거꾸로 (vim과 같다)");
        for _ in 0..6 {
            s.handle(crate::keymap::Action::Edit(crate::edit::Cmd::HalfPageDown));
            screen(&mut s, 100, 30);
        }
        assert_eq!(at(&s), (28, 39), "끝에서는 더 내려가지 않고 커서만 끝 줄로");
    }

    /// 본문 글자 커서 (묶음 D-2): 터미널 커서 자리, scrolloff, 고른 범위 뒤집기, 복사한 곳 칠하기, 반 화면, 맨 아래 따라가기
    #[test]
    fn body_cursor_selection_flash_and_scrolloff() {
        use crate::edit::{Cmd, Motion, Operator, VisualKind};
        use crate::keymap::Action;
        let mut s = UiState::new("s".into(), CWD.into(), None);
        s.transcript.items = (0..30).map(|i| Item::User { text: format!("질문 {i:02}"), message_id: None }).collect();
        s.footer = false;
        s.transcript_pad_top = 0; // 이 시험의 줄 자리는 위 여백 없이 센다
        s.vi_normal = true;
        s.cursor_shape = crate::state::CursorShape::Block;
        // 대화 창 16줄 (짝수라야 위로 h줄 간 곳이 블록 줄이다): 입력창 3, 대화 창과 입력창 사이 1, 머리줄 1
        let mut t = Terminal::new(TestBackend::new(40, 21)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        s.set_focus(WinName::TRANSCRIPT);
        t.draw(|f| draw(f, &mut s)).unwrap();
        let h = s.body_view().height;
        let last = s.body.rows.len() - 1;
        // 맨 아래 줄 "▌ › 질문 29": 여백 2칸 + 머리표 2칸 뒤에 커서
        assert_eq!(t.get_cursor_position().unwrap(), Position::new(4, (h - 1) as u16));
        assert_eq!(s.selected, 29);
        // 위로 h줄: 커서 위에 scrolloff 4줄
        s.handle_n(Action::Motion(Motion::Up), Some(h));
        t.draw(|f| draw(f, &mut s)).unwrap();
        let r = s.body.row_of(s.body.cursor());
        assert_eq!((r, r - s.body_view().top), (last - h, 4));
        // v l l: 고른 세 칸이 뒤집힌다 (여백·머리표는 아니다)
        s.visual_start(VisualKind::Char);
        s.handle_n(Action::Motion(Motion::Right), Some(2));
        t.draw(|f| draw(f, &mut s)).unwrap();
        let y = (r - s.body_view().top) as u16;
        let cell = |t: &Terminal<TestBackend>, x: u16| t.backend().buffer().cell((x, y)).unwrap().clone();
        assert!(!cell(&t, 2).modifier.contains(Modifier::REVERSED), "머리표는 고르지 않는다");
        // 넓은 글자는 앞 칸에 스타일이 있다 (질 4, 문 6, 빈칸 8)
        assert!([4, 6, 8].iter().all(|x| cell(&t, *x).modifier.contains(Modifier::REVERSED)));
        assert!(!cell(&t, 9).modifier.contains(Modifier::REVERSED), "'질문 '까지 세 글자");
        // y: 레지스터에, 고르기는 끝나고 복사한 곳이 잠깐 노랗다
        assert_eq!(s.handle(Action::Op(Operator::Yank)), None, "클립보드를 쓰지 않으면 Copy 없음");
        assert_eq!((s.register.text.as_str(), s.visual()), ("질문 ", None));
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!(cell(&t, 4).bg, Color::Yellow);
        s.body.flash = None;
        // 반 화면 아래: 커서도 반 화면
        s.handle(Action::Edit(Cmd::HalfPageDown));
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!(s.body.row_of(s.body.cursor()), last - h + h / 2);
        // 화면 스크롤 (T-2b, screen.rs): Ctrl+y는 맨 위 한 줄, zt는 커서 줄을 위에서 scrolloff 줄로, L은 아래에서 scrolloff, H는 위에서
        let at = |s: &UiState| (s.body_view().top, s.body.row_of(s.body.cursor()));
        s.handle_n(Action::Motion(Motion::Up), Some(h));
        t.draw(|f| draw(f, &mut s)).unwrap();
        let (top, _) = at(&s);
        s.handle(Action::Edit(Cmd::ScrollLineUp));
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!(at(&s).0, top - 1);
        s.handle(Action::Edit(Cmd::ScrollTop));
        t.draw(|f| draw(f, &mut s)).unwrap();
        let (top, r) = at(&s);
        assert_eq!(r - top, 4, "zt: 커서 위에 scrolloff 4줄");
        s.handle(Action::Motion(Motion::WindowBottom));
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!(at(&s), (top, top + h - 1 - 4), "L: 보이는 곳은 그대로, 아래에서 scrolloff 안쪽");
        s.handle(Action::Motion(Motion::WindowTop));
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!(at(&s), (top, top + 4));
        assert_eq!(s.marks.context.map(|m| s.body.row_of(s.body.pos_of((m.item, m.off)))), Some(top + h - 1 - 4), "H L은 뛰기 ('' 로 돌아온다)");
        s.handle(Action::Edit(Cmd::ScrollPageDown));
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!(at(&s).0, (top + h - 2).min(last + 1 - h), "Ctrl+f: 한 쪽 (높이 - 2줄), 끝에서는 빈 줄 없이");
        // 맨 아래에 있으면 새 블록을 따라간다, 아니면 그대로
        s.handle(Action::Motion(Motion::LastLine));
        s.transcript.items.push(Item::User { text: "새 질문".into(), message_id: None });
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert!(s.body.text()[s.body.cursor()..].starts_with("새 질문"), "맨 아래 줄을 따라간다");
        assert_eq!(s.selected, 30);
        s.handle(Action::Motion(Motion::Up));
        s.transcript.items.push(Item::User { text: "또".into(), message_id: None });
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!(s.selected, 29, "맨 아래가 아니면 따라가지 않는다 (블록 사이 빈 줄은 앞 블록)");
        // 폭이 바뀌어도 같은 글자
        let before = s.body.text()[s.body.cursor()..].to_string();
        let mut narrow = Terminal::new(TestBackend::new(12, 20)).unwrap();
        narrow.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!(s.body.text()[s.body.cursor()..], before);
    }

    /// 내장 키맵(모드 없음)에서는 글자 커서를 그리지 않고 전처럼 블록 단위
    #[test]
    fn builtin_transcript_has_no_char_cursor() {
        let mut s = state_with("multiturn", false);
        let mut t = Terminal::new(TestBackend::new(60, 30)).unwrap();
        s.handle(crate::keymap::Action::FocusNext);
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!(s.focus, WinName::TRANSCRIPT);
        assert!(t.get_cursor_position().is_err() || !s.vi_normal, "커서를 두지 않는다");
        s.handle(crate::keymap::Action::BlockPrev);
        assert_eq!(s.selected, s.transcript.items.len() - 2);
    }

    /// 백그라운드 작업 (로드맵 8b3): Claude Code 2.1.319 기록의 모양
    fn bg_task(id: &str, ty: &str, sub: Option<&str>, desc: &str, tool: Option<&str>, progress: Option<(u64, u64)>) -> porchr_proto::BackgroundTask {
        porchr_proto::BackgroundTask {
            task_id: id.into(),
            task_type: ty.into(),
            description: Some(desc.into()),
            subagent_type: sub.map(String::from),
            parent_task_id: None,
            tool_call_id: tool.map(String::from),
            progress: progress.map(|(n, tok)| porchr_proto::TaskProgress { tool_uses: Some(n), total_tokens: Some(tok), ..Default::default() }),
        }
    }

    #[test]
    fn mail_lines_show_the_sender_and_the_whole_text_and_enter_goes_there() {
        use crate::keymap::Action;
        use crate::model::tests::mail;
        use crate::sessions::tests::info;
        use crate::state::Effect;
        use porchr_proto::SessionMessageKind;
        let mut s = state_with("multiturn", false);
        let mut main = info("main-0001-aaaa", SessionState::Idle, 1, 1);
        main.title = Some("일을 나눠".into());
        let mut sub = info("sub-0002-bbbb", SessionState::Idle, 2, 2);
        sub.title = Some("w를 맡아 줘".into());
        sub.parent_session_id = Some("main-0001-aaaa".into());
        s.sessions.set_all(vec![main, sub]);
        push(&mut s, mail("l1", "main-0001-aaaa", SessionMessageKind::Message, "**w**를 맡아 줘\n\n둘째 문단"));
        push(&mut s, mail("l2", "sub-0002-bbbb", SessionMessageKind::Result, "결과 첫 줄"));
        let mut odd = mail("l3", "gone-0003-cccc", SessionMessageKind::Result, "멈춘 sub의 마지막 글");
        if let EventBody::SessionMessage(m) = &mut odd {
            m.stop_reason = Some("cancelled".into());
        }
        push(&mut s, odd);
        push(&mut s, EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text("받았다", Some("m-mail".into()))));
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("✉ 세션 main-000 \"일을 나눠\"가 보낸 글 (Enter)"), "받은 글 머리: 보낸 세션 이름\n{scr}");
        assert!(scr.contains("  w를 맡아 줘") && scr.contains("  둘째 문단"), "글 전부 (Markdown)\n{scr}");
        assert!(scr.contains("↩ sub sub-0002 \"w를 맡아 줘\"의 끝 보고 (Enter)"), "끝 보고는 sub\n{scr}");
        assert!(scr.lines().any(|l| l.trim_end() == "  ↩ 세션 gone-000의 끝 보고 · cancelled"), "목록에 없는 세션은 id만·(Enter) 없이, 보통 끝이 아니면 까닭\n{scr}");
        let at = |s: &UiState, from: &str| s.transcript.items.iter().position(|i| i.linked_session() == Some(from)).unwrap();
        let first = at(&s, "main-0001-aaaa");
        assert!(s.transcript.is_turn_start(first) && !s.transcript.is_turn_start(first + 1), "첫 받은 글만 턴을 연다");
        s.focus = crate::keymap::WinName::TRANSCRIPT;
        s.selected = at(&s, "sub-0002-bbbb");
        assert_eq!(s.handle(Action::BlockToggle), Some(Effect::SwitchSession("sub-0002-bbbb".into())), "Enter로 보낸 세션에");
        s.selected = at(&s, "gone-0003-cccc");
        assert_eq!(s.handle(Action::BlockToggle), None, "지운 세션이면 바꾸지 않고");
        assert!(s.live_notices(1)[0].contains("세션 gone-000는 세션 목록에 없다"), "알린다: {:?}", s.live_notices(1));
        assert_eq!(item_source(&s.transcript.items[first], CWD).as_deref(), Some("**w**를 맡아 줘\n\n둘째 문단"), "블록 원문은 받은 글 그대로");
        assert_eq!(peer_name("sub-0", &Cx::of(&s)), "sub sub-0002 \"w를 맡아 줘\"", "겹치지 않는 앞 4글자 이상이면 그 세션");
        assert_eq!(peer_name("su", &Cx::of(&s)), "세션 su", "4글자보다 짧으면 찾지 않는다");
    }

    /// 로드맵 P4-4: Claude Code 자체의 세션끼리 메시지로 받은 글 (`agent_output` `peer_message`)
    #[test]
    fn peer_message_shows_the_sending_cli_session_and_the_text_and_expands_to_what_the_agent_got() {
        use crate::keymap::Action;
        use porchr_proto::{AgentOutput, AgentOutputKind};
        let mut s = state_with("multiturn", false);
        s.transcript.suggestion = Some("다음 질문".into());
        let full = "Another Claude session sent a message:\n<cross-session-message from=\"uds:/x.sock\" from-name=\"alpha-92\">\n**ping** from alpha\n</cross-session-message>";
        let peer = |name: Option<&str>| {
            let mut p = serde_json::json!({"cli": "Claude Code", "from": "uds:/x.sock"});
            if let Some(n) = name {
                p["name"] = n.into();
            }
            EventBody::AgentOutput(AgentOutput {
                kind: AgentOutputKind::PeerMessage,
                source: "user".into(),
                text: Some("**ping** from alpha\n\n둘째 문단".into()),
                raw: serde_json::json!({"type": "user", "message": {"role": "user", "content": full}, "isReplay": true, "origin": {"kind": "peer"}}),
                meta: Some(serde_json::json!({"porchr": {"peer": p}})),
            })
        };
        push(&mut s, peer(Some("alpha-92")));
        assert_eq!(s.transcript.suggestion, None, "받은 글로 턴이 열린다: 다음 질문 추천을 지운다");
        push(&mut s, EventBody::AgentMessageChunk(porchr_proto::ContentChunk::text("pong", Some("m-peer".into()))));
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("✉ Claude Code 세션 alpha-92가 보낸 글"), "머리: 보낸 CLI와 세션\n{scr}");
        assert!(!scr.contains("alpha-92가 보낸 글 (Enter)"), "porchr 세션이 아니라 갈 곳이 없다\n{scr}");
        assert!(scr.contains("  ping from alpha") && scr.contains("  둘째 문단"), "글 전부 (Markdown)\n{scr}");
        assert!(!scr.contains("cross-session-message"), "접혀 있으면 CLI가 붙인 틀은 보이지 않는다\n{scr}");
        let at = s.transcript.items.iter().position(|i| matches!(i, Item::Output(o) if o.kind == AgentOutputKind::PeerMessage)).unwrap();
        assert!(s.transcript.is_turn_start(at), "받은 글은 턴을 연다 ([[ ]])");
        assert_eq!(item_source(&s.transcript.items[at], CWD).as_deref(), Some("**ping** from alpha\n\n둘째 문단"), "블록 원문은 받은 글 그대로");
        s.focus = crate::keymap::WinName::TRANSCRIPT;
        s.selected = at;
        s.handle(Action::BlockToggle);
        let scr = screen(&mut s, 100, 60);
        assert!(scr.contains("에이전트가 받은 글 그대로 (그 CLI가 붙인 틀 포함):"), "펴면 에이전트가 받은 글 그대로\n{scr}");
        assert!(scr.contains("<cross-session-message from=") && scr.contains("원래 JSON:"), "틀과 원래 JSON\n{scr}");
        push(&mut s, peer(None));
        let scr = screen(&mut s, 100, 80);
        assert!(scr.contains("✉ Claude Code 세션 uds:/x.sock가 보낸 글"), "이름이 없으면 주소\n{scr}");
        let second = s.transcript.items.len() - 1;
        assert!(!s.transcript.is_turn_start(second), "턴 가운데 온 받은 글은 턴을 가르지 않는다 (검토 R4)");
        // 같은 세션 안 백그라운드 서브에이전트가 보낸 글·끝 보고 (검토 R5), 글 조각으로 온 글 (검토 R7)
        let task = |handback: bool| {
            EventBody::AgentOutput(AgentOutput {
                kind: AgentOutputKind::PeerMessage,
                source: "user".into(),
                text: Some("검토 보고".into()),
                raw: serde_json::json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": "틀"}, {"type": "text", "text": "검토 보고"}]}, "isReplay": true}),
                meta: Some(serde_json::json!({"porchr": {"peer": {"cli": "Claude Code", "name": "검토", "from": "agent:a1", "task": "a1", "handback": handback}}})),
            })
        };
        push(&mut s, EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false)));
        push(&mut s, task(false));
        push(&mut s, task(true));
        let scr = screen(&mut s, 100, 120);
        assert!(scr.contains("✉ Claude Code 서브에이전트 검토가 보낸 글"), "서브에이전트가 보낸 글\n{scr}");
        assert!(scr.contains("↩ Claude Code 서브에이전트 검토의 끝 보고"), "서브에이전트 끝 보고\n{scr}");
        let n = s.transcript.items.len();
        assert!(s.transcript.is_turn_start(n - 2) && !s.transcript.is_turn_start(n - 1), "턴 끝 뒤 첫 받은 글만 턴을 연다 (잇단 글은 묶는다)");
        s.selected = n - 1;
        s.handle(Action::BlockToggle);
        let scr = screen(&mut s, 100, 160);
        assert!(scr.lines().any(|l| l.trim_start_matches('▌').trim() == "틀"), "펴면 글 조각을 이은 받은 글\n{scr}");
    }

    #[test]
    fn session_tool_blocks_show_the_target_sessions_and_enter_goes_to_one() {
        use crate::keymap::Action;
        use crate::sessions::tests::info;
        use crate::state::Effect;
        use porchr_proto::{ContentBlock, ToolCall, ToolCallContent, ToolCallStatus, ToolCallUpdate};
        let mut s = state_with("multiturn", false);
        let mut sub = info("709180e8-2cfb-4bfc", SessionState::Running, 2, 2);
        sub.title = Some("w를 맡아 줘".into());
        sub.parent_session_id = Some("main".into());
        sub.queued_messages = 1;
        let mut other = info("ab12cd34-0000", SessionState::Idle, 3, 3);
        other.title = Some("다른 일".into());
        s.sessions.set_all(vec![sub, other]);
        let call = |id: &str, tool: &str, title: &str, input: serde_json::Value| {
            EventBody::ToolCall(ToolCall {
                tool_call_id: id.into(),
                title: title.into(),
                name: Some(format!("mcp__porchr__session_{tool}")),
                kind: None,
                status: None,
                content: vec![],
                locations: vec![],
                raw_input: Some(input),
                raw_output: None,
                meta: None,
            })
        };
        let done = |id: &str, status, text: &str| {
            EventBody::ToolCallUpdate(ToolCallUpdate {
                tool_call_id: id.into(),
                status: Some(status),
                content: Some(vec![ToolCallContent::Content { content: ContentBlock::text(text) }]),
                ..Default::default()
            })
        };
        push(&mut s, call("t1", "spawn", "sub 띄우기: w를 맡아 줘", serde_json::json!({"message": "w를 맡아 줘", "cwd": "w"})));
        let spawn = s.transcript.items.len() - 1;
        assert!(!screen(&mut s, 100, 40).contains("⇢"), "띄우기가 끝나기 전에는 sub를 모른다");
        push(&mut s, done("t1", ToolCallStatus::Completed, "spawned sub session 709180e8-2cfb-4bfc in /w/w (permission mode: default). It started working on your message."));
        push(&mut s, call("t2", "send", "세션 ab12cd34에 보내기: 덧붙임", serde_json::json!({"session_id": "ab12", "message": "덧붙임"})));
        push(&mut s, done("t2", ToolCallStatus::Completed, "delivered to session ab12cd34-0000: it started a turn with your message."));
        push(&mut s, call("t3", "wait", "세션 2개 기다리기", serde_json::json!({"session_ids": ["709180e8", "gone-0000"]})));
        let wait = s.transcript.items.len() - 1;
        push(&mut s, call("t4", "send", "세션 ab12cd34에 보내기: 실패", serde_json::json!({"session_id": "ab12cd34-0000", "message": "x"})));
        push(&mut s, done("t4", ToolCallStatus::Failed, "inbound is refuse"));
        let failed = s.transcript.items.len() - 1;
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("  ⇢ sub 709180e8 \"w를 맡아 줘\" · 도는 중 · 우편함 1 (Enter)"), "띄운 sub 줄: 이름·상태·우편함\n{scr}");
        assert!(!scr.contains("spawned sub session"), "접혀 있으면 결과 글 대신 sub 줄\n{scr}");
        assert!(scr.contains("  ⇢ 세션 ab12cd34 \"다른 일\" · 쉼 (Enter)"), "보내기는 받는 세션 (결과 글의 전체 id)\n{scr}");
        assert!(scr.contains("→ delivered to session ab12cd34-0000"), "보내기는 접혀 있어도 결과 첫 줄(전함·대기·잡아 둠)을 남긴다 (검토 R2)\n{scr}");
        let send = s.transcript.items.iter().rposition(|i| matches!(i, Item::Tool(t) if t.id == "t2")).unwrap();
        let Item::Tool(sent) = &s.transcript.items[send] else { unreachable!() };
        assert_eq!(sent.session_targets(), vec!["ab12cd34-0000".to_string()], "에이전트가 준 앞부분 ab12 대신 결과 글의 전체 id (검토 R4)");
        let rows: Vec<&str> = scr.lines().map(str::trim_end).collect();
        assert!(rows.contains(&"    ⇢ sub 709180e8 \"w를 맡아 줘\" · 도는 중 · 우편함 1") && rows.contains(&"    ⇢ 세션 gone-000 · 세션 목록에 없다"), "기다리기는 세션마다 한 줄, 여럿이면 (Enter) 없이\n{scr}");
        assert!(scr.contains("→ inbound is refuse"), "실패면 오류 첫 줄 그대로\n{scr}");
        s.focus = crate::keymap::WinName::TRANSCRIPT;
        s.selected = spawn;
        assert_eq!(s.handle(Action::BlockToggle), Some(Effect::SwitchSession("709180e8-2cfb-4bfc".into())), "Enter로 띄운 sub에");
        s.selected = wait;
        assert_eq!(s.handle(Action::BlockToggle), None, "여럿이면 Enter는 펴기");
        assert!(!s.transcript.items[wait].collapsed());
        s.selected = failed;
        assert_eq!(s.handle(Action::BlockToggle), None, "실패한 블록은 펴기");
        s.selected = spawn;
        s.handle(Action::BlockOpen);
        assert!(screen(&mut s, 100, 40).contains("spawned sub session 709180e8"), "zo로 펴면 결과 글");
    }

    #[test]
    fn running_subs_line_and_subs_jump_go_round_the_family() {
        use crate::keymap::Action;
        use crate::sessions::tests::{info, perm};
        use crate::state::Effect;
        let mut s = state_with("multiturn", false);
        s.key_names.insert(Action::SubsJump, "Space as".into());
        let me = s.session_id.clone();
        let sub = |id: &str, st, created, title: &str| {
            let mut i = info(id, st, created, created);
            i.parent_session_id = Some(me.clone());
            i.title = Some(title.into());
            i
        };
        let mut waiting = sub("sub-b", SessionState::AwaitingPermission, 3, "둘째 일");
        waiting.pending_permissions.push(perm("r"));
        let mut queued = sub("sub-c", SessionState::Idle, 4, "셋째 일");
        queued.queued_messages = 2;
        let main = info(&me, SessionState::Idle, 1, 1);
        s.sessions.set_all(vec![main.clone(), sub("sub-a", SessionState::Running, 2, "첫 일"), waiting, queued, sub("sub-d", SessionState::Idle, 5, "쉬는 일")]);
        let scr = screen(&mut s, 120, 24);
        let rows: Vec<&str> = scr.lines().collect();
        let h = header_of(&scr, &crate::sessions::label(&main)).0;
        assert_eq!(rows[h - 1].trim_end(), "  ⇉ 도는 sub 3 · 첫 일 도는 중 · 둘째 일 답 대기 1 · 셋째 일 우편함 2 · Space as 가기", "머리줄 바로 위, 쉬는 sub는 빼고\n{scr}");
        let narrow = screen(&mut s, 40, 24);
        let line = narrow.lines().find(|l| l.contains("도는 sub 3")).expect(&narrow).trim_end().to_string();
        assert!(line.ends_with("… · Space as 가기") && str_width(&line) <= 40, "좁으면 뒤를 줄이고 키 안내는 남긴다: {line:?}");
        for w in 20..=120u16 {
            let scr = screen(&mut s, w, 24);
            let l = scr.lines().find(|l| l.contains("도는 sub")).expect(&scr);
            assert!(str_width(l.trim_end()) <= w as usize && !l.contains("……"), "{w}: {l:?}");
        }
        // main에서는 첫 sub, 도는 sub에서는 다음, 끝이면 main
        assert_eq!(s.handle(Action::SubsJump), Some(Effect::SwitchSession("sub-a".into())));
        let mut in_sub = s.for_session(&s.sessions.get("sub-b").unwrap().clone());
        assert!(screen(&mut in_sub, 120, 24).contains("⇉ 도는 sub 3"), "sub에서도 그 main의 도는 sub 줄");
        assert_eq!(in_sub.handle(Action::SubsJump), Some(Effect::SwitchSession("sub-c".into())));
        let mut last = in_sub.for_session(&in_sub.sessions.get("sub-c").unwrap().clone());
        assert_eq!(last.handle(Action::SubsJump), Some(Effect::SwitchSession(me.clone())), "끝이면 main");
        let mut resting = last.for_session(&last.sessions.get("sub-d").unwrap().clone());
        assert_eq!(resting.handle(Action::SubsJump), Some(Effect::SwitchSession("sub-a".into())), "쉬는 sub에서는 첫 도는 sub");
        resting.sessions.set_all(vec![main]);
        assert_eq!(resting.handle(Action::SubsJump), None);
        let scr = screen(&mut resting, 120, 24);
        assert!(!scr.contains("⇉") && scr.contains("이 main의 도는 sub가 없다"), "도는 sub가 없으면 줄이 없고 누르면 알린다\n{scr}");
    }

    /// 흐름의 문 (ADR-0036 결정 3, 로드맵 P4-3b): 답 창에 앞뒤 단계·보고 전부·보고 파일, "고쳐서 승인"은 $EDITOR로 보고 파일을 열고 닫으면 그 답
    pub fn flow_gate_request(report: &str) -> porchr_proto::PermissionRequest {
        use porchr_proto::{ContentBlock, PermissionOption, PermissionOptionKind, PermissionRequest, ToolCallContent, ToolCallUpdate, ToolKind};
        PermissionRequest {
            request_id: "porchr-flow-h1".into(),
            tool_call: ToolCallUpdate {
                tool_call_id: "porchr-flow-h1".into(),
                kind: Some(ToolKind::Other),
                title: Some("흐름 넘기기: 단계 1 \"요청 파악\" → 단계 2 \"분석\"".into()),
                content: Some(vec![ToolCallContent::Content { content: ContentBlock::text(report) }]),
                raw_input: Some(serde_json::json!({"flowId": "f1", "handoffId": "h1", "reportPath": "/tmp/f1/01-요청-파악.md", "nextStep": "분석", "report": report})),
                ..Default::default()
            },
            options: vec![
                PermissionOption { option_id: "approve".into(), name: "승인".into(), kind: PermissionOptionKind::AllowOnce },
                PermissionOption { option_id: "edit".into(), name: "보고를 고쳐서 승인".into(), kind: PermissionOptionKind::AllowOnce },
                PermissionOption { option_id: "reject".into(), name: "거절".into(), kind: PermissionOptionKind::RejectOnce },
            ],
            meta: None,
        }
    }

    #[test]
    fn flow_gate_shows_the_whole_report_and_edit_opens_the_report_file() {
        use crate::state::Effect;
        use porchr_proto::PermissionResolved;
        let mut s = state_with("multiturn", false);
        let report = "# 요청 파악 보고\n\n- 하나\n- 둘\n- 셋\n- 넷\n- 다섯째 줄";
        push(&mut s, EventBody::PermissionRequest(flow_gate_request(report)));
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("┌ 흐름 넘기기"), "답 창 제목\n{scr}");
        assert!(scr.contains("흐름 넘기기: 단계 1 \"요청 파악\" → 단계 2 \"분석\""), "코어가 붙인 제목\n{scr}");
        assert!(scr.contains("다섯째 줄"), "보고 전부 (권한 요청처럼 세 줄로 줄이지 않는다)\n{scr}");
        assert!(scr.contains("보고 파일: /tmp/f1/01-요청-파악.md"), "{scr}");
        assert!(scr.contains("2. 보고를 고쳐서 승인  $EDITOR로 보고 파일을 열고, 닫으면 승인"), "{scr}");
        assert!(scr.contains("3. 거절") && scr.contains("4. 거절하고 할 말 쓰기"), "거절에는 까닭을 쓸 수 있다 (도구 결과로 간다)\n{scr}");
        assert!(scr.contains("PgUp/PgDn 보고"), "{scr}");
        assert!(!scr.contains("reportPath"), "입력 JSON은 보이지 않는다\n{scr}");
        assert!(scr.contains("⇥ 흐름 넘기기: 단계 1"), "대화의 블록 머리는 제목 그대로\n{scr}");
        s.ask.as_mut().unwrap().settle = std::time::Duration::ZERO;
        let k = |c| ratatui::crossterm::event::KeyEvent::new(ratatui::crossterm::event::KeyCode::Char(c), ratatui::crossterm::event::KeyModifiers::NONE);
        let e = s.ask_key(&k('2')).unwrap_or_default();
        let want = Effect::RespondPermission { request_id: "porchr-flow-h1".into(), option_id: "edit".into(), message: None };
        assert_eq!(e, vec![Effect::EditFile { path: "/tmp/f1/01-요청-파악.md".into(), then: Some(Box::new(want)) }], "고쳐서 승인: 보고 파일을 열고 닫으면 답");
        let e = s.ask_key(&k('1')).unwrap_or_default();
        assert!(matches!(&e[..], [Effect::RespondPermission { option_id, .. }] if option_id == "approve"), "{e:?}");
        push(&mut s, EventBody::PermissionResolved(PermissionResolved {
            request_id: "porchr-flow-h1".into(),
            decision: Decision::Allow,
            option_id: Some("edit".into()),
            by: "porchr-ui".into(),
            message: None,
            sent_message: None,
        }));
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("→ 보고를 고쳐서 승인 (porchr-ui)"), "답은 코어가 준 이름 그대로\n{scr}");
    }

    /// 요청 뒤에 보고 파일을 고쳤으면 답 창은 그 글을 보인다: 승인하면 넘어가는 것은 파일이다 (검토 R2)
    #[test]
    fn flow_gate_shows_the_report_file_when_it_was_edited() {
        let dir = std::env::temp_dir().join(format!("porchr-gate-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("01-요청-파악.md");
        std::fs::write(&path, "처음 보고").unwrap();
        let mut req = flow_gate_request("처음 보고");
        req.tool_call.raw_input = Some(serde_json::json!({"reportPath": path.to_string_lossy()}));
        let mut s = state_with("multiturn", false);
        push(&mut s, EventBody::PermissionRequest(req));
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("처음 보고") && !scr.contains("고쳤다: 승인하면"), "같으면 요청 글 그대로\n{scr}");
        std::fs::write(&path, "고친 보고\n").unwrap();
        s.tick();
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("요청 뒤에 보고 파일을 고쳤다: 승인하면 이 글이 넘어간다") && scr.contains("고친 보고"), "{scr}");
        assert!(!scr.contains("처음 보고"), "{scr}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 흐름 이어짐 줄과 앞 단계 보고 줄 (로드맵 P4-3b)
    #[test]
    fn flow_link_lines_and_the_report_head() {
        use crate::model::tests::{handoff, mail};
        use crate::sessions::tests::info;
        use porchr_proto::{HandoffBy, SessionMessageKind};
        let mut s = UiState::new("s".into(), CWD.into(), None);
        let mut prev = info("prev-0001", SessionState::Idle, 1, 1);
        prev.title = Some("흐름 시작".into());
        s.sessions.set_all(vec![prev]);
        push(&mut s, handoff("prev-0001", "s", HandoffBy::Agent, false));
        push(&mut s, mail("l1", "prev-0001", SessionMessageKind::Handoff, "보고 첫 줄"));
        let scr = screen(&mut s, 120, 20);
        assert!(scr.contains("── 흐름: 단계 2 \"분석\" · 앞 단계(1 \"요청 파악\")는 세션 prev-000에 있다 (Enter) ──"), "{scr}");
        assert!(scr.contains("⇤ 단계 1 \"요청 파악\"의 보고 (에이전트가 썼다) · 세션 prev-000 \"흐름 시작\" (Enter)"), "{scr}");
        assert!(scr.contains("  보고 첫 줄"), "보고 그대로\n{scr}");
        assert_eq!(item_source(&s.transcript.items[0], CWD).as_deref(), Some("prev-0001"), "이어짐 줄을 복사하면 세션 id");
        let mut p = UiState::new("s".into(), CWD.into(), None);
        push(&mut p, handoff("s", "next-0002", HandoffBy::User, false));
        let scr = screen(&mut p, 120, 10);
        assert!(scr.contains("── 흐름: 다음 단계(2 \"분석\")는 세션 next-000에서 이어진다 ──"), "가리키는 세션이 목록에 없으면 (Enter)가 없다 (검토 R7)\n{scr}");
        p.sessions.set_all(vec![info("next-0002", SessionState::Idle, 2, 2)]);
        let scr = screen(&mut p, 120, 10);
        assert!(scr.contains("── 흐름: 다음 단계(2 \"분석\")는 세션 next-000에서 이어진다 (Enter) ──"), "{scr}");
    }

    #[test]
    fn held_mail_asks_with_the_sender_and_the_whole_text_and_tree_counts_the_inbox() {
        use crate::keymap::Action;
        use crate::sessions::tests::info;
        use porchr_proto::{ContentBlock, PermissionOption, PermissionOptionKind, PermissionRequest, PermissionResolved, ToolCallContent, ToolCallUpdate};
        let mut s = state_with("multiturn", false);
        let text = "잡아 둘 글\n둘째 줄\n셋째 줄\n넷째 줄\n다섯째 줄";
        let req = PermissionRequest {
            request_id: "porchr-hold-l1".into(),
            tool_call: ToolCallUpdate {
                tool_call_id: "porchr-hold-l1".into(),
                title: Some("세션 main-000 \"일을 나눠\"가 보낸 글 (잡아 둠: 이 세션은 우회 모드다)".into()),
                content: Some(vec![ToolCallContent::Content { content: ContentBlock::text(text) }]),
                raw_input: Some(serde_json::json!({"fromSessionId": "main-0001", "messageId": "l1", "text": text})),
                ..Default::default()
            },
            options: vec![
                PermissionOption { option_id: "deliver".into(), name: "전한다".into(), kind: PermissionOptionKind::AllowOnce },
                PermissionOption { option_id: "drop".into(), name: "버린다".into(), kind: PermissionOptionKind::RejectOnce },
            ],
            meta: None,
        };
        let mut news = info("x", SessionState::Idle, 1, 1);
        s.sessions.set_all(vec![news.clone()]);
        news.pending_permissions.push(req.pending());
        assert_eq!(s.sessions.update(news)[0].what, "잡아 둔 글: 세션 main-000 \"일을 나눠\"가 보낸 글 (잡아 둠: 이 세션은 우회 모드다)", "알림 글");
        push(&mut s, EventBody::PermissionRequest(req));
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains(" 잡아 둔 글 "), "답 창 제목\n{scr}");
        assert!(scr.contains("다섯째 줄"), "답 창에 글 전부 (권한 요청처럼 세 줄로 줄이지 않는다)\n{scr}");
        assert!(scr.contains("1. 전한다") && scr.contains("2. 버린다"), "{scr}");
        assert!(!scr.contains("3. ") && !scr.contains("할 말 쓰기"), "버릴 때 쓴 글은 어디에도 가지 않는다: 답은 코어가 준 둘뿐 (검토 R1)\n{scr}");
        assert!(scr.contains("PgUp/PgDn 글"), "길면 넘기며 본다는 안내 (검토 R7)\n{scr}");
        assert!(!scr.contains("fromSessionId"), "입력 JSON은 보이지 않는다\n{scr}");
        assert!(scr.contains("✉ 잡아 둔 글 · 세션 main-000"), "대화의 블록 머리\n{scr}");
        push(&mut s, EventBody::PermissionResolved(PermissionResolved {
            request_id: "porchr-hold-l1".into(),
            decision: Decision::Allow,
            option_id: Some("deliver".into()),
            by: "porchr-ui".into(),
            message: None,
            sent_message: None,
        }));
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("→ 전한다 (porchr-ui)"), "답은 코어가 준 이름 그대로\n{scr}");
        assert!(scr.contains("  다섯째 줄"), "대화에 무엇을 전했는지 글 전부\n{scr}");
        // 트리: 우편함에 기다리는 글 수
        let mut me = info(&s.session_id, SessionState::Running, 1, 1);
        me.queued_messages = 2;
        s.sessions.set_all(vec![me]);
        s.handle(Action::TreeToggle);
        let scr = screen(&mut s, 120, 20);
        assert!(scr.lines().any(|l| l.contains(&format!("세션 {}", s.session_id)) && l.contains("✉2")), "트리 세션 줄에 우편함 수\n{scr}");
    }

    fn bg_list(v: Vec<porchr_proto::BackgroundTask>) -> EventBody {
        EventBody::SessionState(SessionStatePatch { background_tasks: Some(v), ..Default::default() })
    }

    #[test]
    fn background_tasks_line_sits_under_the_input_and_effort_by_the_model() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        s.key_names.insert(Action::TasksJump, "Space ab".into());
        let before = screen(&mut s, 120, 24);
        assert!(!before.contains("백그라운드"), "도는 작업이 없으면 줄이 없다: {before}");
        push(&mut s, bg_list(vec![
            bg_task("a1", "local_agent", Some("general-purpose"), "Review the diff", Some("toolu_a"), Some((3, 41787))),
            bg_task("b1", "local_bash", None, "Build the core", Some("toolu_b"), None),
        ]));
        push(&mut s, EventBody::SessionState(SessionStatePatch { effort: Some(porchr_proto::AppliedEffort { level: Some("xhigh".into()) }), ..Default::default() }));
        let scr = screen(&mut s, 120, 24);
        let rows: Vec<&str> = scr.lines().collect();
        let h = header_of(&scr, "9da9b80e").0;
        assert_eq!(
            rows[h - 1].trim_end(),
            "  ↻ 백그라운드 2 · general-purpose Review the diff (도구 3 · 토큰 41.8k) · local_bash Build the core · Space ab 가기",
            "머리줄 바로 위:\n{scr}"
        );
        assert!(rows[h - 2].starts_with('└'), "그 위는 입력창 테두리: {scr}");
        assert!(rows[h].contains(" | eff xhigh"), "머리줄 왼쪽 끝 (사용자 Claude Code 상태줄과 같은 자리): {}", rows[h]);
        // 좁으면 작업 쪽을 줄이고 수와 키 안내는 남긴다
        let mut line = |w: u16| {
            let scr = screen(&mut s, w, 24);
            scr.lines().find(|l| l.contains("백그라운드 2")).expect(&scr).trim_end().to_string()
        };
        // 진행 수는 다 들어갈 때만 (괄호 안에서 자르지 않는다), 뺀 것이 있으면 …
        assert_eq!(line(100), "  ↻ 백그라운드 2 · general-purpose Review the diff (도구 3 · 토큰 41.8k) · local_b… · Space ab 가기");
        assert_eq!(line(90), "  ↻ 백그라운드 2 · general-purpose Review the diff (도구 3 · 토큰 41.8k)… · Space ab 가기", "다음 작업이 통째로 빠지면 …");
        assert_eq!(line(60), "  ↻ 백그라운드 2 · general-purpose Review … · Space ab 가기");
        assert_eq!(line(40), "  ↻ 백그라운드 2 · gen… · Space ab 가기");
        assert_eq!(line(30), "  ↻ 백그라운드 2 · general-p…", "아주 좁으면 키 안내를 뺀다");
        // 진행 수가 들어가지 않으면 거기서 멈춘다 (뒤 작업을 이어 붙여 `……`가 되지 않게, 검토 R2)
        for w in 30..=130u16 {
            let l = line(w);
            assert!(!l.contains("……") && str_width(&l) <= w as usize, "{w}: {l:?}");
        }
        assert_eq!(line(88), "  ↻ 백그라운드 2 · general-purpose Review the diff… · Space ab 가기");
        // 서브에이전트가 띄운 작업은 ↳, 프로세스가 끝나면 줄이 없다
        let mut child = bg_task("c1", "local_bash", None, "Run tests", None, None);
        child.parent_task_id = Some("a1".into());
        push(&mut s, bg_list(vec![bg_task("a1", "local_agent", Some("Explore"), "Look", None, None), child]));
        assert!(screen(&mut s, 120, 24).contains("Explore Look · ↳ local_bash Run tests"));
        push(&mut s, EventBody::SessionState(SessionStatePatch::state(SessionState::Exited)));
        assert!(!screen(&mut s, 120, 24).contains("백그라운드"));
        // effort를 보내지 않으면(level 없음) 머리줄에 없다
        push(&mut s, EventBody::SessionState(SessionStatePatch { effort: Some(porchr_proto::AppliedEffort { level: None }), ..Default::default() }));
        assert!(!screen(&mut s, 120, 24).contains("eff "));
        // 새 세션: 첫 init(모델)보다 effort 답이 먼저 온다. 모델을 알 때까지 기다린다
        let mut n = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        push(&mut n, EventBody::SessionState(SessionStatePatch { effort: Some(porchr_proto::AppliedEffort { level: Some("high".into()) }), ..Default::default() }));
        assert!(!screen(&mut n, 120, 10).contains("eff "));
        push(&mut n, EventBody::SessionState(SessionStatePatch { model: Some("claude-opus-5-5".into()), ..Default::default() }));
        assert!(screen(&mut n, 120, 10).contains("[claude-opus-5-5] | sandbox | eff high"), "{}", screen(&mut n, 120, 10));
        // 표시 이름이 오면 그것 (로드맵 U-c). 모델이 바뀌면 옛 이름을 버린다
        push(&mut n, EventBody::SessionState(SessionStatePatch { model_name: Some("Opus 5.5".into()), ..Default::default() }));
        assert!(screen(&mut n, 120, 10).contains("[Opus 5.5] | sandbox"));
        push(&mut n, EventBody::SessionState(SessionStatePatch { model: Some("claude-haiku-5-5".into()), ..Default::default() }));
        assert!(screen(&mut n, 120, 10).contains("[claude-haiku-5-5] | sandbox"));
    }

    #[test]
    fn tasks_jump_goes_to_the_block_that_started_each_task() {
        use crate::keymap::Action;
        use porchr_proto::{ToolCall, ToolKind};
        let mut s = state_with("multiturn", false);
        s.handle(Action::TasksJump);
        assert!(s.live_notices(1)[0].contains("도는 백그라운드 작업이 없다"), "{:?}", s.live_notices(1));
        let tool = |id: &str, title: &str| {
            EventBody::ToolCall(ToolCall {
                tool_call_id: id.into(),
                title: title.into(),
                name: Some("Bash".into()),
                kind: Some(ToolKind::Execute),
                status: None,
                content: vec![],
                locations: vec![],
                raw_input: None,
                raw_output: None,
                meta: None,
            })
        };
        push(&mut s, tool("toolu_b", "cargo build"));
        let b = s.transcript.items.len() - 1;
        push(&mut s, tool("toolu_a", "Review the diff"));
        let a = s.transcript.items.len() - 1;
        push(&mut s, bg_list(vec![
            bg_task("b1", "local_bash", None, "Build", Some("toolu_b"), None),
            bg_task("x1", "local_bash", None, "모르는 블록", Some("toolu_없음"), None),
            bg_task("a1", "local_agent", Some("general-purpose"), "Review", Some("toolu_a"), None),
        ]));
        s.handle(Action::TasksJump);
        assert_eq!((s.focus, s.selected), (WinName::TRANSCRIPT, b), "첫 작업의 블록");
        s.handle(Action::TasksJump);
        assert_eq!(s.selected, a, "블록을 못 찾는 작업은 건너뛴다");
        s.handle(Action::TasksJump);
        assert_eq!(s.selected, b, "끝이면 처음으로 돈다");
        push(&mut s, bg_list(vec![bg_task("x1", "local_bash", None, "모르는 블록", None, None)]));
        s.handle(Action::TasksJump);
        assert!(s.live_notices(1)[0].contains("띄운 블록을 찾지 못했다"), "{:?}", s.live_notices(1));
    }

    #[test]
    fn header_shows_title() {
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        let scr = screen(&mut s, 160, 10);
        let (_, header) = header_of(&scr, "지금 세션 이름");
        assert!(header.trim_end().ends_with("9da9b80e · idle · 지금 세션 이름"), "이름은 맨 오른쪽, 세션 id 8자는 권한 바로 오른쪽 (porchr-ui#9)\n{header}");
        assert_eq!(header.matches("9da9b80e").count(), 1, "{header}");
    }

    /// 머리줄 오른쪽 (porchr-ui#9): 글 "권한" 없이 글리프 + 모드 이름(색은 모드마다), 세션 id 8자는 늘 흐리게, 이름이 없으면 이름 칸을 비운다
    /// (id를 두 번 쓰지 않는다), 좁으면 이름이 먼저 줄고 빠지며 id는 남는다, 모드를 모르면 id부터. 이름 앞 출처 아이콘 (porchr#10)
    #[test]
    fn header_shows_mode_glyph_session_id_and_name() {
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        let header = |s: &mut UiState, w: u16| -> (String, Terminal<TestBackend>, usize) {
            let mut t = Terminal::new(TestBackend::new(w, 10)).unwrap();
            t.draw(|f| draw(f, s)).unwrap();
            let scr = screen(s, w, 10);
            let (row, h) = scr.lines().enumerate().filter(|(_, l)| l.contains("9da9b80e · ")).last().map(|(r, l)| (r, l.to_string())).unwrap_or_else(|| panic!("{scr}"));
            (h, t, row)
        };
        for (mode, shown, h) in [
            ("auto", "⏵⏵ auto", Hl::PermissionAuto),
            ("plan", "⏸ plan", Hl::PermissionPlan),
            ("acceptEdits", "⏵⏵ acceptEdits", Hl::PermissionAcceptEdits),
            ("bypassPermissions", "⏵⏵ bypass", Hl::PermissionDanger),
            ("default", "⏸ manual", Hl::PermissionDefault),
            ("manual", "⏸ manual", Hl::PermissionDefault),
            ("dontAsk", "⏵ dontAsk", Hl::PermissionDefault),
        ] {
            s.transcript.status.permission_mode = Some(mode.into());
            let (line, t, row) = header(&mut s, 160);
            assert!(line.trim_end().ends_with(&format!("{shown} · 9da9b80e · idle · 지금 세션 이름")), "{mode}: {line}");
            assert!(!line.contains("권한"), "{line}");
            let x = UnicodeWidthStr::width(&line[..line.find(shown).unwrap()]) as u16;
            assert_eq!(t.backend().buffer().cell((x, row as u16)).unwrap().fg, crate::theme::hl(h).fg.unwrap_or(Color::Reset), "{mode} 색");
            let id_x = UnicodeWidthStr::width(&line[..line.find("9da9b80e").unwrap()]) as u16;
            assert_eq!(t.backend().buffer().cell((id_x, row as u16)).unwrap().fg, crate::theme::hl(Hl::Dim).fg.unwrap(), "세션 id는 흐리게");
        }
        // terminal 테마의 Claude Code 색 (2.1.327 모드 줄)
        let terminal = crate::theme::test_terminal();
        for (h, c) in [(Hl::PermissionAuto, 220), (Hl::PermissionPlan, 73), (Hl::PermissionAcceptEdits, 147), (Hl::PermissionDefault, 246)] {
            assert_eq!(terminal.style(h).fg, Some(Color::Indexed(c)), "{h:?}");
        }
        // 이름이 없으면 이름 칸이 빈다: id는 한 번, 끝에 가름점이 없다
        s.transcript.status.permission_mode = Some("auto".into());
        s.sessions.list[0].title = None;
        let (line, _, _) = header(&mut s, 160);
        assert!(line.trim_end().ends_with("⏵⏵ auto · 9da9b80e · idle"), "{line}");
        assert_eq!(line.matches("9da9b80e").count(), 1, "{line}");
        // 좁으면 이름이 먼저 준다: 30칸까지 → 8칸까지 → 권한·id·상태를 빼기 전에 이름을 뺀다
        s.sessions.list[0].title = Some("아주 긴 세션 이름 하나 둘 셋 넷 다섯 여섯".into());
        let (wide, _, _) = header(&mut s, 160);
        assert!(wide.contains("· 아주 긴 세션") && !wide.contains("여섯"), "30칸까지: {wide}");
        let (narrow, _, _) = header(&mut s, 40);
        let name_part = narrow.trim_end().rsplit(" · ").next().unwrap();
        assert!(narrow.contains("⏵⏵ auto · 9da9b80e · idle · 아주") && name_part.ends_with('…') && UnicodeWidthStr::width(name_part) <= 12, "남는 칸만큼 (40 - 권한·id·상태 28): {narrow}");
        let (tight, _, _) = header(&mut s, 28);
        assert!(tight.trim_end().ends_with("⏵⏵ auto · 9da9b80e · idle") && !tight.contains("아주"), "이름부터 빠지고 id는 남는다: {tight}");
        // 이름을 뺀 뒤 다른 조각까지 빼서 칸이 남으면 이름이 그 칸을 쓴다 (검토 R8a): 이름이 없으면 빈칸은 가름점 + 3칸보다 적다
        s.transcript.status.model = Some("claude-opus-5-5".into());
        for w in 24..=90u16 {
            let mut t = Terminal::new(TestBackend::new(w, 10)).unwrap();
            t.draw(|f| draw(f, &mut s)).unwrap();
            let scr = screen(&mut s, w, 10);
            let Some(line) = scr.lines().rfind(|l| l.contains(" · idle")) else { continue };
            if !line.contains("아주") {
                // 왼쪽·오른쪽 사이 2칸 + 가름점 3칸 + 이름 3칸이 남으면 빈칸이 8칸 넘게 이어진다
                let run = line.trim_end().split(|c| c != ' ').map(str::len).max().unwrap_or(0);
                assert!(run < 2 + 3 + 3, "{w}칸: 남는 칸이 있는데 이름이 없다: [{line}]");
            }
        }
        s.transcript.status.model = None;
        // 연결이 끊겨 조각이 많아도 이름은 세션 id·상태보다 오래 남지 않는다 (검토 N2)
        s.connected = false;
        for w in 18..=120u16 {
            let scr = screen(&mut s, w, 10);
            let Some(line) = scr.lines().rfind(|l| l.contains("[코어와 연결 끊김]")) else { continue };
            if line.contains("아주") {
                assert!(line.contains("9da9b80e") && line.contains("idle"), "{w}칸: 이름이 id·상태보다 오래 남았다: [{line}]");
            }
        }
        s.connected = true;
        // 모드를 모르면(아직 띄우지 않았고 CLI 설정을 따른다) 글리프 없이 id부터
        s.transcript.status.permission_mode = None;
        s.requested_mode = None;
        let (line, _, _) = header(&mut s, 160);
        assert!(!line.contains('⏵') && !line.contains('⏸') && line.contains("9da9b80e · idle"), "{line}");
        // 이름 앞 출처 아이콘 (porchr#10): 이어받기 ⤷, fork(세션 fork·fork로 이어받기) ⑂, 이름이 없으면 아이콘만
        s.sessions.list[0].title = Some("바깥 이름".into());
        s.sessions.list[0].adopted_from = Some(porchr_proto::AdoptedFrom { agent_session_id: "dddd".into(), fork: false, title: None });
        assert!(header(&mut s, 160).0.trim_end().ends_with("9da9b80e · idle · ⤷ 바깥 이름"));
        s.sessions.list[0].adopted_from.as_mut().unwrap().fork = true;
        assert!(header(&mut s, 160).0.trim_end().ends_with("· idle · ⑂ 바깥 이름"));
        s.sessions.list[0].adopted_from = None;
        s.sessions.list[0].forked_from = Some("bbbbbbbb-2".into());
        s.sessions.list[0].title = None;
        assert!(header(&mut s, 160).0.trim_end().ends_with("9da9b80e · idle · ⑂"), "이름이 없으면 아이콘만");
    }

    #[test]
    fn session_search_window_rows_scope_and_states() {
        use crate::keymap::Action;
        use crate::search_all::DEBOUNCE;
        use porchr_proto::rpc::{SearchHit, SearchKind, SearchResult, SearchSpan};
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let k = |c| KeyEvent::new(c, KeyModifiers::NONE);
        let now = std::time::Instant::now();
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        s.handle(Action::SearchSessions);
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("┌ 세션 찾기 · 모든 세션 "), "제목에 범위: {scr}");
        assert!(scr.contains("│ 찾기 › "), "위에 입력 줄: {scr}");
        assert!(scr.contains("찾을 말을 친다"), "아직 묻지 않았으면 안내: {scr}");
        for c in "보드".chars() {
            s.search_all.key(&k(KeyCode::Char(c)), now, &[]);
        }
        let ts = 1_793_000_000_000;
        let hit = |session: &str, seq, kind, snippet: &str, start, end| SearchHit {
            session_id: session.into(),
            seq,
            kind,
            ts,
            cwd: "/w".into(),
            title: Some("코어가 아는 이름".into()),
            parent_tool_call_id: None,
            board_item_id: None,
            snippet: snippet.into(),
            matches: vec![SearchSpan { start, end }],
        };
        let mut sub = hit("bbbbbbbb-2", Some(9), SearchKind::Tool, "Bash for f in 보드", 14, 16);
        sub.parent_tool_call_id = Some("toolu_1".into());
        let mut board = hit("zzzzzzzz-9", None, SearchKind::Board, "보드 칸을 늘린다", 0, 2);
        board.board_item_id = Some("b1".into());
        board.title = None;
        let long = format!("…{}보드{}…", "가".repeat(30), "나".repeat(60));
        let hits = vec![
            hit(&s.session_id, Some(3), SearchKind::User, "보드를 오른쪽 창에", 0, 2),
            sub,
            board,
            hit("cccccccc-3", Some(5), SearchKind::Ask, &long, 31, 33),
        ];
        let r = s.search_all.fire(now + DEBOUNCE, "/w").unwrap();
        s.search_all.receive(r.gen, Ok(SearchResult { hits, more: true, indexing: true }));
        let scr = screen(&mut s, 100, 24);
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 100, "넘친 줄: {line}");
        }
        let when = crate::search_all::local_time(ts);
        let row = |needle: &str| scr.lines().find(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle} 줄이 없다: {scr}")).to_string();
        let first = row("보드를 오른쪽 창에");
        assert!(first.contains(&format!("❯ {when}  지금 세션 이름")), "커서·시각·세션 이름(세션 목록의 이름): {first}");
        assert!(first.contains("질문"), "종류: {first}");
        let sub = row("Bash for f in");
        assert!(sub.contains("다른 일") && sub.contains("↳도구"), "서브에이전트 안쪽은 ↳: {sub}");
        let board = row("보드 칸을 늘린다");
        assert!(board.contains("zzzzzzzz") && board.contains("보드"), "목록에 없는 세션은 id 앞 8글자: {board}");
        let ask = row("질문 창");
        let text = ask.trim_end().trim_end_matches('│').trim_end();
        assert!(ask.contains("가가") && ask.contains("보드") && text.ends_with('…'), "넘치면 앞뒤 글을 자르고, 찾은 말은 보이게 앞도 자른다: {ask}");
        assert!(scr.contains("더 있다"), "더 있다: {scr}");
        assert!(scr.contains("색인을 따라잡는 중"), "색인 중: {scr}");
        assert!(scr.contains("Enter 가기") && scr.contains("Ctrl+T") && scr.contains("1/4"), "안내 줄: {scr}");
        // 찾은 말을 칠한다 (글자 단위: 질문 창 줄의 31~33번째 글자)
        let mut t = Terminal::new(TestBackend::new(100, 24)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let b = t.backend().buffer();
        let search_bg = crate::theme::hl(crate::theme::Hl::Search).bg;
        let painted = |needle: &str| -> String {
            let y = scr.lines().position(|l| l.contains(needle)).unwrap() as u16;
            (0..100).filter_map(|x| b.cell((x, y))).filter(|c| Some(c.bg) == search_bg && !c.symbol().trim().is_empty()).map(|c| c.symbol().to_string()).collect()
        };
        assert_eq!(painted("보드를 오른쪽"), "보드", "첫 줄");
        assert_eq!(painted("Bash for f in"), "보드", "서브에이전트 줄");
        assert_eq!(painted("질문 창"), "보드", "잘린 줄도 그 자리");
        // 이 폴더 아래만, 찾은 것 없음, 오류
        s.search_all.key(&KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL), now, &[]);
        let r = s.search_all.fire(now + DEBOUNCE * 2, CWD).unwrap();
        s.search_all.receive(r.gen, Ok(SearchResult { hits: vec![], more: false, indexing: false }));
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains(&format!("┌ 세션 찾기 · {CWD} 아래 ")), "{scr}");
        assert!(scr.contains("찾은 것 없음"), "{scr}");
        assert!(!scr.contains("더 있다") && !scr.contains("색인을"), "{scr}");
        s.search_all.key(&k(KeyCode::Char('!')), now, &[]);
        let r = s.search_all.fire(now + DEBOUNCE * 3, CWD).unwrap();
        s.search_all.receive(r.gen, Err("찾지 못했다: 코어가 없다".into()));
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("찾지 못했다: 코어가 없다"), "오류는 창 안 한 줄: {scr}");
        // 좁은 화면
        let scr = screen(&mut s, 40, 16);
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 40, "넘친 줄: {line}");
        }
        // 창보다 긴 말: 입력 줄은 끝(커서 쪽)이 보이고, 터미널 커서는 창 안에 (검토 R6)
        let long = format!("{}끝말", "가".repeat(80));
        s.search_all.paste(&long, now);
        let mut t = Terminal::new(TestBackend::new(60, 16)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let scr = screen(&mut s, 60, 16);
        let input = scr.lines().find(|l| l.contains("찾기 › ")).unwrap();
        assert!(input.contains("…") && input.contains("끝말"), "말의 끝이 보인다: {input}");
        let pos = t.get_cursor_position().unwrap();
        assert!(pos.x < 60 - 2, "커서가 창 안 (테두리 앞): {pos:?}");
        s.search_all.key(&k(KeyCode::Esc), now, &[]);
        assert!(!screen(&mut s, 100, 24).contains("세션 찾기"), "닫으면 안 보인다");
    }

    #[test]
    fn session_search_window_puts_the_session_of_an_id_prefix_on_top() {
        use crate::keymap::Action;
        use crate::search_all::DEBOUNCE;
        use porchr_proto::rpc::SearchResult;
        let now = std::time::Instant::now();
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        s.handle(Action::SearchSessions);
        s.search_all.paste("bbb", now);
        assert!(!screen(&mut s, 100, 24).contains("bbbbbbbb-2"), "세 글자는 세션 줄이 없다");
        s.search_all.paste("b", now);
        let scr = screen(&mut s, 100, 24);
        let row = scr.lines().find(|l| l.contains("bbbbbbbb-2")).unwrap_or_else(|| panic!("치는 대로 바로 세션 줄 (코어에 묻기 전): {scr}")).to_string();
        let when = crate::search_all::local_time(9);
        assert!(row.contains(&format!("❯ {when}  다른 일")) && row.contains("세션") && row.contains("/w"), "맨 위·커서, 시각(마지막 활동)·이름·종류 세션·폴더: {row}");
        assert!(!scr.contains("찾는 중"), "세션 줄이 있으면 빈 창 안내를 띄우지 않는다: {scr}");
        let r = s.search_all.fire(now + DEBOUNCE, "/w").unwrap();
        s.search_all.receive(r.gen, Ok(SearchResult { hits: vec![search_hit(Some(3), "bbbb를 적은 글", "bbbb")], more: false, indexing: false }));
        let scr = screen(&mut s, 100, 24);
        let first = scr.lines().position(|l| l.contains("bbbbbbbb-2")).unwrap();
        let hit = scr.lines().position(|l| l.contains("bbbb를 적은 글")).expect("기록 결과도 아래에");
        assert!(first < hit, "세션 줄이 기록 결과보다 위: {scr}");
        assert!(scr.contains("1/2"), "수는 세션 줄까지: {scr}");
        // 이름 앞 출처 아이콘 (porchr#10): 세션 줄과 기록 결과의 세션 이름
        s.sessions.list[1].forked_from = Some(s.session_id.clone());
        s.sessions.list[0].adopted_from = Some(porchr_proto::AdoptedFrom { agent_session_id: "dddd".into(), fork: false, title: None });
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("⑂ 다른 일") && scr.contains("⤷ 지금 세션"), "세션 줄과 기록 결과의 세션 이름: {scr}");
        // 찾은 앞자리를 칠한다
        let mut t = Terminal::new(TestBackend::new(100, 24)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let b = t.backend().buffer();
        let search_bg = crate::theme::hl(crate::theme::Hl::Search).bg;
        let painted: String = (0..100).filter_map(|x| b.cell((x, first as u16))).filter(|c| Some(c.bg) == search_bg).map(|c| c.symbol().to_string()).collect();
        assert_eq!(painted, "bbbb");
        // Enter: 그 세션으로
        let fx = s.overlay_key(&ratatui::crossterm::event::KeyEvent::from(ratatui::crossterm::event::KeyCode::Enter)).unwrap();
        assert_eq!(fx, vec![crate::state::Effect::SwitchSession("bbbbbbbb-2".into())]);
        assert!(!s.search_all.open);
    }

    #[test]
    fn folder_window_rows_counts_and_hints() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        let here = std::fs::canonicalize(std::env::temp_dir()).unwrap().to_string_lossy().into_owned();
        let mut me = crate::sessions::tests::info(&s.session_id, SessionState::Idle, 1, 5);
        me.cwd = here.clone();
        s.sessions.set_all(vec![me.clone(), porchr_proto::SessionInfo { session_id: "x".into(), ..me }]);
        s.cwd = here.clone();
        s.handle(Action::NewSessionFolder);
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("┌ 새 세션 · 폴더 고르기 "), "{scr}");
        assert!(scr.contains("│ 폴더 › "), "위에 입력 줄: {scr}");
        let row = scr.lines().find(|l| l.contains(&here)).unwrap_or_else(|| panic!("세션을 연 폴더: {scr}")).to_string();
        assert!(row.contains("❯ ") && row.contains("세션 2개") && row.contains("지금 세션"), "커서·세션 수·지금 세션 폴더: {row}");
        assert!(scr.contains("Enter 이 폴더에 새 세션") && scr.contains("Tab 채우기") && scr.contains("/ ~ . 경로") && scr.contains("1/1"), "안내 줄: {scr}");
        s.folder_paste("/porchr-no-such-folder-5b/");
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("맞는 폴더가 없다") && scr.contains("만들지 않는다"), "{scr}");
        for line in screen(&mut s, 40, 12).lines() {
            assert!(UnicodeWidthStr::width(line) <= 40, "넘친 줄: {line}");
        }
        // 80칸에서도 안내 줄 끝의 수가 보이고, 낮은 화면에서도 안내 줄이 테두리 안에 (검토 R6)
        s.folder_pick = None;
        s.handle(Action::NewSessionFolder);
        assert!(screen(&mut s, 80, 24).contains("1/1"), "{}", screen(&mut s, 80, 24));
        let low = screen(&mut s, 80, 7);
        assert!(low.contains("1/1") && low.contains("폴더 › "), "{low}");
    }

    /// 세션 찾기 결과 하나 (그 메시지의 seq, 앞뒤 글, 칠한 곳)
    fn search_hit(seq: Option<u64>, snippet: &str, word: &str) -> porchr_proto::rpc::SearchHit {
        let start = snippet.find(word).map(|b| snippet[..b].chars().count()).unwrap_or(0);
        porchr_proto::rpc::SearchHit {
            session_id: "9da9b80e-0000".into(),
            seq,
            kind: porchr_proto::rpc::SearchKind::User,
            ts: 0,
            cwd: CWD.into(),
            title: None,
            parent_tool_call_id: None,
            board_item_id: None,
            snippet: snippet.into(),
            matches: vec![porchr_proto::rpc::SearchSpan { start, end: start + word.chars().count() }],
        }
    }

    /// 플러그인(porchr-nvim)의 NORMAL처럼 글자 커서로, 한 번 그려 둔다 (본문 버퍼가 생긴다)
    fn normal_drawn(name: &str) -> UiState {
        let mut s = state_with(name, false);
        s.vi_normal = true;
        let _ = screen(&mut s, 100, 40);
        s
    }

    #[test]
    fn goto_hit_puts_the_cursor_on_the_word_and_makes_it_the_search() {
        use crate::jump::HitOutcome;
        let mut s = normal_drawn("multiturn");
        let second = s.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::User { .. })).nth(1).map(|(i, _)| i).unwrap();
        let hit = search_hit(Some(s.transcript.seqs[second]), "암호가 뭐였지? 단어 하나로만 답해.", "뭐였지");
        assert_eq!(s.goto_hit(&hit), HitOutcome::Done);
        assert_eq!(s.focus, WinName::TRANSCRIPT, "대화 창으로");
        assert_eq!(s.body.item_of(s.body.cursor()), second, "그 메시지 블록");
        assert!(s.body.text()[s.body.cursor()..].starts_with("뭐였지"), "찾은 말 위: {:?}", &s.body.text()[s.body.cursor()..]);
        let l = s.last_search.clone().expect("찾은 말이 / 찾는 글이 된다");
        assert_eq!((l.pattern.text.as_str(), l.backward, l.pattern.ignore_case), ("뭐였지", false, true), "대소문자는 가리지 않는다 (코어 검색과 같게)");
        assert!(s.hl_on, "칠하기 켬");
        assert_eq!(s.found.map(|f| (f.index, f.total)), Some((1, 1)), "머리줄 [1/1]");
        assert!(s.marks.context.is_some(), "뛰기 전 자리는 마크 '");
        assert_eq!(s.search_history.last().map(String::as_str), Some("뭐였지"), "/ 지난 찾기에도");
    }

    #[test]
    fn goto_hit_opens_folded_blocks_and_subagent_parents() {
        use crate::jump::HitOutcome;
        // 접힌 도구 블록 안의 말 (Write 도구의 쓸 내용)
        let mut s = normal_drawn("permission");
        let write = s.transcript.items.iter().position(|i| matches!(i, Item::Tool(t) if t.title.starts_with("Write"))).unwrap();
        assert!(!s.transcript.items[write].fully_open());
        let hit = search_hit(Some(s.transcript.seqs[write]), "Write /work/sandbox/target.txt", "target");
        assert_eq!(s.goto_hit(&hit), HitOutcome::Done);
        assert_eq!(s.body.item_of(s.body.cursor()), write);
        assert!(s.body.text()[s.body.cursor()..].starts_with("target"), "{:?}", &s.body.text()[s.body.cursor()..]);
        assert!(s.transcript.items[write].fully_open(), "펴서 둔다 (편 채로 남는다)");
        // 서브에이전트 안쪽 도구 제목: 부모 Agent 블록을 전부 편다
        let mut s = normal_drawn("subagent");
        let parent = s.transcript.items.iter().position(|i| matches!(i, Item::Tool(t) if !t.children.is_empty())).unwrap();
        let Item::Tool(p) = &s.transcript.items[parent] else { unreachable!() };
        let parent_id = p.id.clone();
        assert_eq!(s.transcript.item_of_tool(&parent_id), Some(parent));
        let child_id = p.children.iter().find_map(|c| if let Item::Tool(t) = c { Some(t.id.clone()) } else { None }).unwrap();
        assert_eq!(s.transcript.item_of_tool(&child_id), Some(parent), "안쪽 도구는 부모 블록");
        assert_eq!(s.transcript.item_of_tool("없는 id"), None);
        // 코어가 준 앞뒤 글 그대로 (찾은 말 20글자 앞부터). 부모의 지시 글에도 같은 명령이 있다 (따옴표는 JSON 모양 \")
        let mut hit = search_hit(Some(9), "… for f in *.txt; do printf '%s: ' \"$f\"; head -n 1 \"$f\"; done", "printf");
        hit.parent_tool_call_id = Some(parent_id);
        assert_eq!(s.goto_hit(&hit), HitOutcome::Done);
        assert_eq!(s.body.item_of(s.body.cursor()), parent, "부모 블록 (seq로 찾은 블록이 아니라)");
        assert!(s.transcript.items[parent].fully_open(), "부모를 전부 편다");
        assert!(s.body.text()[s.body.cursor()..].starts_with("printf"), "{:?}", &s.body.text()[s.body.cursor()..]);
        let t = s.body.text();
        let line = &t[t[..s.body.cursor()].rfind('\n').map_or(0, |i| i + 1)..][..t[s.body.cursor()..].find('\n').map_or(t.len(), |i| s.body.cursor() + i) - t[..s.body.cursor()].rfind('\n').map_or(0, |i| i + 1)];
        assert!(line.starts_with("Bash for f in"), "같은 말이 여럿이면 앞뒤 글이 맞는 곳 (부모의 지시 글이 아니라 안쪽 도구 줄. ✓는 장식이라 글에 없다): {line:?}");
    }

    #[test]
    fn goto_hit_waits_for_the_seq_and_reports_what_it_cannot_reach() {
        use crate::jump::HitOutcome;
        let mut s = normal_drawn("multiturn");
        let last = s.transcript.last_seq;
        assert_eq!(s.goto_hit(&search_hit(Some(last + 5), "바나나", "바나나")), HitOutcome::NotYet, "아직 오지 않은 seq");
        let mut board = search_hit(None, "코끼리 먹이 사기", "먹이");
        board.kind = porchr_proto::rpc::SearchKind::Board;
        board.board_item_id = Some("b1".into());
        assert_eq!(s.goto_hit(&board), HitOutcome::Board("b1".into()), "원래 메시지가 없는 보드 항목");
        board.seq = Some(s.transcript.seqs[0]);
        assert_eq!(s.goto_hit(&board), HitOutcome::Done, "원래 메시지가 있으면 그 메시지로");
        assert!(matches!(s.goto_hit(&search_hit(None, "x", "x")), HitOutcome::Missing(_)), "seq도 보드 항목도 없다");
        // 블록 안에 그 말이 보이지 않으면 블록 처음 (다른 블록으로 넘어가지 않는다)
        let first_agent = s.transcript.items.iter().position(|i| matches!(i, Item::Agent { .. })).unwrap();
        assert_eq!(s.goto_hit(&search_hit(Some(s.transcript.seqs[first_agent]), "없는말", "없는말")), HitOutcome::Done);
        assert_eq!(s.body.item_of(s.body.cursor()), first_agent);
        // 블록에 안 보이는 말(줄여 그린 경로, 줄을 넘은 묶은 말 등)은 / 찾는 글로 두지 않는다 (n이 엉뚱한 곳으로 가지 않게, 검토 R4)
        assert!(s.last_search.is_none(), "찾는 글은 그대로: {:?}", s.last_search.as_ref().map(|l| l.pattern.text.clone()));
        assert!(s.live_notices(1)[0].contains("없는말"), "블록 처음으로 간 까닭을 알린다: {:?}", s.live_notices(1));
        assert_eq!(s.found, None, "찾은 곳이 없으면 [n/m]은 없다");
        // 내장 키맵(블록 단위)이면 블록만 고른다
        let mut s = state_with("multiturn", false);
        let _ = screen(&mut s, 100, 40);
        let second = s.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::User { .. })).nth(1).map(|(i, _)| i).unwrap();
        assert_eq!(s.goto_hit(&search_hit(Some(s.transcript.seqs[second]), "뭐였지", "뭐였지")), HitOutcome::Done);
        assert_eq!((s.focus, s.selected), (WinName::TRANSCRIPT, second));
    }

    #[test]
    fn enter_in_the_search_window_goes_here_or_switches_and_waits_for_the_seq() {
        use crate::search_all::DEBOUNCE;
        use crate::state::Effect;
        use porchr_proto::rpc::SearchResult;
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        let down = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
        let now = std::time::Instant::now();
        let answer = |s: &mut UiState, hits| {
            s.handle(crate::keymap::Action::SearchSessions);
            s.search_all.key(&KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE), now, &[]);
            let r = s.search_all.fire(now + DEBOUNCE, CWD).unwrap();
            s.search_all.receive(r.gen, Ok(SearchResult { hits, more: false, indexing: false }));
        };
        // 이 세션: 바로 간다
        let mut s = normal_drawn("multiturn");
        let second = s.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::User { .. })).nth(1).map(|(i, _)| i).unwrap();
        let mut other = search_hit(Some(3), "다른 세션의 말", "말");
        other.session_id = "bbbbbbbb-2".into();
        let here = search_hit(Some(s.transcript.seqs[second]), "암호가 뭐였지?", "뭐였지");
        answer(&mut s, vec![other.clone(), here]);
        s.overlay_key(&down);
        assert_eq!(s.overlay_key(&enter), Some(vec![]), "이 세션이면 효과 없이 바로");
        assert!(!s.search_all.open);
        assert!(s.body.text()[s.body.cursor()..].starts_with("뭐였지"));
        assert_eq!(s.pending_hit, None);
        // 다른 세션: 바꾸고, 고른 곳은 그 세션으로 가져간다
        s.handle(crate::keymap::Action::SearchSessions);
        s.overlay_key(&KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(s.overlay_key(&enter), Some(vec![Effect::SwitchSession("bbbbbbbb-2".into())]));
        let mut t = s.for_session(&crate::sessions::tests::info("bbbbbbbb-2", SessionState::Idle, 2, 2));
        assert_eq!(t.pending_hit.as_ref().map(|h| h.session_id.as_str()), Some("bbbbbbbb-2"), "그 세션으로 가져간다");
        assert!(t.body_view().width > 0, "본문 폭도 가져간다");
        t.vi_normal = true;
        // 구독: 마지막 seq 14. 그만큼 받기 전에는 가지 않는다 (그 메시지의 뒷조각이 아직일 수 있다)
        t.check_pending_hit(14);
        let events = fixture("multiturn");
        let mut evs = events.iter();
        for ev in evs.by_ref() {
            t.apply_event(ev);
            if ev.seq == 3 {
                break;
            }
        }
        t.try_pending_hit();
        assert!(t.pending_hit.is_some(), "그 seq는 왔지만 구독한 때의 마지막 seq까지 기다린다");
        for ev in evs {
            t.apply_event(ev);
        }
        t.try_pending_hit();
        assert_eq!(t.pending_hit, None, "다 받으면 간다");
        assert_eq!(t.focus, WinName::TRANSCRIPT);
        // 그 seq가 그 세션에 없으면 알리고 그만둔다
        let mut u = UiState::new("cccccccc-3".into(), CWD.into(), None);
        let mut far = search_hit(Some(99), "x", "x");
        far.session_id = "cccccccc-3".into();
        u.pending_hit = Some(far);
        u.check_pending_hit(14);
        assert_eq!(u.pending_hit, None);
        assert!(u.live_notices(1)[0].contains("이 세션에 없다"), "{:?}", u.live_notices(1));
        // 다른 세션으로 바꾸면(고른 세션이 아니면) 버린다
        let mut v = normal_drawn("multiturn");
        v.pending_hit = Some(other);
        let w = v.for_session(&crate::sessions::tests::info("dddddddd-4", SessionState::Idle, 2, 2));
        assert_eq!(w.pending_hit, None);
    }

    #[test]
    fn enter_on_a_board_item_without_a_message_opens_the_board_on_it() {
        use crate::board::tests::item;
        use porchr_proto::{Board, BoardKind};
        let mut s = normal_drawn("multiturn");
        let mut hit = search_hit(None, "코끼리 먹이 사기", "먹이");
        hit.kind = porchr_proto::rpc::SearchKind::Board;
        hit.board_item_id = Some("b2".into());
        // 보드를 읽지 못한 세션: 기다리지 않고 알리고 그만둔다 (나중에 보드가 생겨 포커스를 빼앗지 않게, 검토 R3)
        s.board_err = Some("board.md를 읽지 못했다".into());
        s.pending_hit = Some(hit.clone());
        s.try_pending_hit();
        assert_eq!(s.pending_hit, None, "기다리지 않는다");
        assert!(s.live_notices(1)[0].contains("보드를 읽지 못해") && s.live_notices(1)[0].contains("board.md를 읽지 못했다"), "{:?}", s.live_notices(1));
        assert_ne!(s.focus, WinName::BOARD);
        s.board_err = None;
        s.pending_hit = Some(hit.clone());
        s.set_board(Board { items: vec![item("b1", BoardKind::Decision, "결정", false, None), item("b2", BoardKind::Todo, "코끼리 먹이 사기", false, None)], ..Default::default() });
        s.try_pending_hit();
        assert_eq!(s.pending_hit, None);
        assert_eq!(s.focus, WinName::BOARD, "보드 창으로");
        assert!(s.board_pane.open);
        let scr = screen(&mut s, 140, 24);
        assert!(scr.contains("❯ ○ 코끼리 먹이 사기"), "그 항목에 커서: {scr}");
        // 그 뒤에 지운 항목
        hit.board_item_id = Some("b9".into());
        s.pending_hit = Some(hit);
        s.try_pending_hit();
        assert_eq!(s.pending_hit, None);
        assert!(s.live_notices(1)[0].contains("보드에 그 항목이 없다"), "{:?}", s.live_notices(1));
    }

    #[test]
    fn search_sessions_word_opens_with_the_word_or_the_selection() {
        use crate::keymap::Action;
        let mut s = normal_drawn("multiturn");
        let second = s.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::User { .. })).nth(1).map(|(i, _)| i).unwrap();
        s.goto_hit(&search_hit(Some(s.transcript.seqs[second]), "뭐였지", "뭐였지"));
        s.handle(Action::SearchSessionsWord);
        assert!(s.search_all.open);
        assert_eq!(s.search_all.query(), "뭐였지", "커서 낱말 (? 앞까지)");
        assert!(s.search_all.deadline().is_some(), "바로 찾는다");
        s.search_all.close();
        // visual로 고른 글: 빈칸이 있으면 "…"로 묶는다
        s.visual_start(crate::edit::VisualKind::Char);
        for _ in 0..6 {
            s.handle(Action::Motion(crate::edit::Motion::Right));
        }
        assert!(s.body.visual_range().is_some());
        s.handle(Action::SearchSessionsWord);
        assert_eq!(s.search_all.query(), "\"뭐였지? 단어\"");
        s.search_all.close();
        // 입력창 (normal)
        let mut s = normal_drawn("multiturn");
        s.focus = WinName::INPUT;
        s.input.set_text("porchr 검색 화면");
        s.input.set_cursor("porchr ".len());
        s.handle(Action::SearchSessionsWord);
        assert_eq!(s.search_all.query(), "검색");
        // 낱말이 없으면 지난 말 그대로
        s.search_all.close();
        s.input.set_text("   ");
        s.input.set_cursor(1);
        s.handle(Action::SearchSessionsWord);
        assert_eq!(s.search_all.query(), "검색", "지난 말");
    }

    #[test]
    fn seq_hit_opens_at_the_block_start_without_touching_the_search() {
        let mut s = normal_drawn("multiturn");
        let second = s.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::User { .. })).nth(1).map(|(i, _)| i).unwrap();
        let hit = crate::search_all::seq_hit("9da9b80e-0000", s.transcript.seqs[second]);
        assert_eq!((hit.seq, hit.matches.len()), (Some(s.transcript.seqs[second]), 0));
        // 처음 뜰 때: 아직 그리지 않았으면 기다린다
        let mut fresh = state_with("multiturn", false);
        fresh.vi_normal = true;
        fresh.pending_hit = Some(hit.clone());
        fresh.try_pending_hit();
        assert!(fresh.pending_hit.is_some(), "그린 적이 없으면 기다린다");
        s.pending_hit = Some(hit);
        s.check_pending_hit(s.transcript.last_seq);
        s.try_pending_hit();
        assert_eq!(s.pending_hit, None);
        assert_eq!((s.focus, s.body.item_of(s.body.cursor())), (WinName::TRANSCRIPT, second), "그 메시지 블록");
        assert_eq!(s.body.item_start(second), Some(s.body.cursor()), "블록 처음");
        assert!(s.last_search.is_none(), "찾는 글은 바꾸지 않는다");
    }

    /// 차분 시험: 세션 찾기의 Enter(찾은 것의 seq → 블록 → 그 안에서 처음 나오는 곳)와 세션 안 `/`(앞 블록 끝에서 앞으로 찾기)가
    /// 같은 곳에 커서를 둔다. 녹음의 모든 블록에서 낱말을 뽑아 본다 (정답 기준에 LLM이 끼지 않는다)
    #[test]
    fn goto_hit_lands_where_slash_search_from_the_block_start_lands() {
        use crate::search::{LastSearch, Opts, Pattern};
        let mut checked = 0;
        for name in ["multiturn", "permission", "markdown", "plan", "question", "interrupt", "subagent"] {
            let s0 = normal_drawn(name);
            for i in 1..s0.transcript.items.len() {
                let text = full_text(&s0.transcript.items[i], s0.body_view().width, &Cx::bare(CWD));
                let mut words: Vec<String> = text.split_whitespace().filter(|w| w.chars().count() >= 2 && w.chars().all(char::is_alphanumeric)).map(String::from).collect();
                words.dedup();
                for word in words.into_iter().take(3) {
                    // 세션 찾기 쪽
                    let mut a = normal_drawn(name);
                    let hit = search_hit(Some(a.transcript.seqs[i]), &word, &word);
                    assert_eq!(a.goto_hit(&hit), crate::jump::HitOutcome::Done, "{name} 블록 {i} {word}");
                    // 세션 안 / 쪽: 앞 블록을 다 펴고(접힌 곳도 찾으니까) 그 끝으로 가서 앞으로 찾는다
                    let mut b = normal_drawn(name);
                    b.focus = WinName::TRANSCRIPT;
                    b.transcript.items[i - 1].open_full();
                    rebuild_body(&mut b);
                    let (_, prev_end) = b.body.item_range(i - 1).unwrap();
                    let mut at = prev_end.saturating_sub(1);
                    while !b.body.text().is_char_boundary(at) {
                        at -= 1;
                    }
                    b.body.jump_to(at);
                    let p = Pattern::word(&word, false, Opts { ignorecase: true, ..b.search_opts });
                    b.last_search = Some(LastSearch { pattern: p, backward: false });
                    b.search_repeat(true, None);
                    assert_eq!(a.body.anchor_of(a.body.cursor()), b.body.anchor_of(b.body.cursor()), "{name} 블록 {i} {word}");
                    assert_eq!(a.found, b.found, "{name} 블록 {i} {word}: [n/m]도 같다");
                    assert_eq!(a.transcript.items[i].fold(), b.transcript.items[i].fold(), "{name} 블록 {i} {word}: 편 단계도 같다");
                    checked += 1;
                }
            }
        }
        assert!(checked >= 40, "본 낱말 {checked}개");
    }

    #[test]
    fn picker_overlay_and_side_pane() {
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        s.handle(crate::keymap::Action::SessionPick);
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("세션 고르기 (3개)"), "{scr}");
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 100, "넘친 줄: {line}");
        }
        let rows: Vec<&str> = scr.lines().filter(|l| l.contains("?1") || (l.contains("✻") && !l.contains("Worked")) || l.contains("(지금)")).collect();
        assert!(rows[0].contains("❯ ?1") && rows[0].contains("다른 일"), "답 대기가 맨 위, 처음 선택: {rows:?}");
        assert!(rows.iter().any(|r| r.contains("지금 세션 이름 (지금)")), "{rows:?}");
        let k = |c| ratatui::crossterm::event::KeyEvent::new(c, ratatui::crossterm::event::KeyModifiers::NONE);
        assert_eq!(s.picker_key(&k(ratatui::crossterm::event::KeyCode::Enter)), Some(vec![crate::state::Effect::SwitchSession("bbbbbbbb-2".into())]));
        assert!(s.picker.is_none(), "고르면 닫힌다");
    }

    /// 검토 R4: 트리에 보이지 않는 세션(범위 밖)이 돌아도 도는 아이콘 때문에 다시 그리지 않는다
    #[test]
    fn tree_spinner_follows_the_scope() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        s.tree.root = Some("/elsewhere".into());
        s.handle(Action::TreeToggle);
        assert!(!s.spinning(), "도는 cccccccc-3은 범위 밖이라 트리에 없다");
        s.handle(Action::TreeScope);
        assert!(s.spinning(), "모든 세션이면 보인다");
    }

    #[test]
    fn session_tree_title_shows_the_scope() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        let mut far = crate::sessions::tests::info("dddddddd-4", SessionState::Idle, 4, 4);
        far.cwd = "/x".into();
        s.sessions.update(far);
        s.tree.root = Some("/w".into());
        s.handle(Action::TreeToggle);
        let scr = screen(&mut s, 120, 20);
        assert!(scr.lines().next().unwrap().starts_with("┌ /w 아래 3/4 "), "진입 경로 아래만 (세션 찾기 창과 같은 말)\n{scr}");
        assert!(!scr.contains("/x"), "{scr}");
        s.handle(Action::TreeScope);
        let scr = screen(&mut s, 120, 20);
        assert!(scr.lines().next().unwrap().starts_with("┌ 모든 세션 4개 "), "{scr}");
        assert!(scr.contains("▾ /x (1)"), "{scr}");
        // 숨은 것이 없으면 전처럼
        s.handle(Action::TreeScope);
        s.tree.root = Some("/".into());
        let scr = screen(&mut s, 120, 20);
        assert!(scr.lines().next().unwrap().starts_with("┌ 세션 4개 "), "{scr}");
        // 긴 경로는 앞을 자른다
        let long = "/w/아주/긴/경로/이름이/여기에/있다/정말로";
        s.tree.root = Some(long.into());
        s.sessions.list.iter_mut().filter(|i| i.cwd == "/w").for_each(|i| i.cwd = long.into());
        let scr = screen(&mut s, 120, 20);
        let first = scr.lines().next().unwrap();
        assert!(first.starts_with("┌ …") && first.contains("정말로 아래 3/4 "), "{scr}");
        assert!(UnicodeWidthStr::width(first) <= 120);
    }

    /// 이름 바꾸기 창·세션 정보 창 (로드맵 U-a)
    #[test]
    fn rename_and_session_info_windows() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        s.handle(Action::SessionRename);
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("세션 이름 바꾸기 9da9b80e") && scr.contains("지금 세션 이름"), "{scr}");
        assert!(scr.contains("Enter 바꾸기 · 비우고 Enter면 자동 이름으로 · Esc 그만두기"), "{scr}");
        s.rename = None;
        s.sessions_dir = Some("/st/sessions".into());
        s.handle(Action::SessionInfo);
        let scr = screen(&mut s, 120, 30);
        assert!(scr.contains("세션 정보 · 지금 세션 이름"), "{scr}");
        assert!(scr.contains("porchr 세션 id") && scr.contains(&s.session_id), "{scr}");
        assert!(scr.contains("/st/sessions/"), "{scr}");
        assert!(scr.contains("y id 복사 · r 이름 바꾸기 · j k · q 닫기"), "{scr}");
        // 거르기 줄이 없는 창의 터미널 커서는 커서 줄의 ❯ 자리 (아래 창이 정한 자리에 남지 않는다, porchr-ui#7 검토 R2)
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let k = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        s.focus = WinName::INPUT;
        s.overlay_key(&k('j'));
        s.overlay_key(&k('ㅓ'));
        let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let p = t.get_cursor_position().unwrap();
        let scr = screen(&mut s, 120, 30);
        let row: Vec<&str> = scr.lines().collect();
        assert!(row[p.y as usize].contains("❯ claude 세션 id"), "커서 y가 ❯ 줄: {p:?}\n{scr}");
        assert_eq!(row[p.y as usize].chars().take(p.x as usize + 1).last(), Some('❯'), "커서 x가 ❯: {p:?}");
        // y·r는 두벌식 자모도 (j k g q와 같다, 검토 R4): ㄱ로 이름 바꾸기 창
        s.overlay_key(&k('ㄱ'));
        assert!(s.list.is_none() && s.rename.is_some(), "ㄱ = r");
        // 영어 출처 줄 이름은 앞 칸(28칸)에 다 들어간다 (검토 R3)
        // 줄이 없는 창(받은 값이 없는 구독 사용량)도 커서는 그 창 안 (검토 N1)
        s.rename = None;
        (s.transcript.status.rate_limit, s.usage) = (None, Default::default());
        s.open_usage();
        let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let p = t.get_cursor_position().unwrap();
        let scr = screen(&mut s, 120, 30);
        assert!(scr.lines().nth(p.y as usize).is_some_and(|l| l.contains("구독 사용량") || l.contains("받은 사용량")), "빈 창 글 줄: {p:?}\n{scr}");
        s.list = None;
        let wide = t!("session_edit.adopted_fork_from", locale = "en", agent = "Claude").into_owned();
        assert!(wide.starts_with("Fork-adopted"), "{wide}");
        assert!(UnicodeWidthStr::width(wide.as_str()) <= 28, "{wide}");
    }

    /// 이름 창이 넘칠 때: 커서는 보인 글자 바로 뒤, 넓은 글자를 반만 그리거나 커서 글자를 …로 가리지 않는다 (검토 R3)
    #[test]
    fn rename_window_cursor_with_wide_text() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        let long = "가나다라마바사아자차카타파하거너더러머버";
        let mut list = s.sessions.list.clone();
        list.iter_mut().find(|i| i.session_id == s.session_id).unwrap().title = Some(long.into());
        s.sessions.set_all(list);
        s.handle(Action::SessionRename);
        let pos = |s: &mut UiState| {
            let mut t = Terminal::new(TestBackend::new(40, 12)).unwrap();
            t.draw(|f| draw(f, s)).unwrap();
            let p = t.get_cursor_position().unwrap();
            let b = t.backend().buffer().clone();
            let left = b.cell((p.x - 1, p.y)).map(|c| c.symbol().to_string()).unwrap_or_default();
            let left2 = b.cell((p.x - 2, p.y)).map(|c| c.symbol().to_string()).unwrap_or_default();
            let here = b.cell((p.x, p.y)).map(|c| c.symbol().to_string()).unwrap_or_default();
            (left, left2, here)
        };
        let (l1, l2, _) = pos(&mut s);
        assert!(l2 == "버" || l1 == "버", "끝이면 커서 바로 왼쪽이 마지막 글자: {l2:?} {l1:?}");
        for _ in 0..3 {
            s.rename.as_mut().unwrap().input.left();
        }
        let (_, _, here) = pos(&mut s);
        assert_eq!(here, "러", "커서 글자가 보인다 (…로 가리지 않는다)");
    }

    /// 트리 `e`(U7): 넓게 하면 가장 긴 이름을 자르지 않는다 (화면 폭의 60%까지), 다시 누르면 옵션 폭
    #[test]
    fn tree_toggle_width_shows_long_names_up_to_sixty_percent() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        let long = "아주 긴 세션 이름이라 트리 폭 서른두 칸에는 다 들어가지 않는다";
        let mut list = s.sessions.list.clone();
        list.iter_mut().find(|i| i.session_id == s.session_id).unwrap().title = Some(long.into());
        s.sessions.set_all(list);
        s.handle(Action::TreeToggle);
        let scr = screen(&mut s, 160, 20);
        assert!(!scr.contains(long), "보통 폭에서는 잘린다\n{scr}");
        assert_eq!(tree_width(&s, 160), s.tree.width);
        s.handle(Action::TreeToggleWidth);
        let w = tree_width(&s, 160);
        assert!(w > s.tree.width && w <= 96, "{w}");
        let scr = screen(&mut s, 160, 20);
        assert!(scr.contains(long), "넓게 하면 다 보인다\n{scr}");
        assert_eq!(tree_width(&s, 100), 60, "화면 폭의 60%까지");
        s.handle(Action::TreeToggleWidth);
        assert_eq!(tree_width(&s, 160), s.tree.width, "다시 누르면 옵션 폭");
        s.focus = WinName::INPUT;
        s.handle(Action::TreeToggleWidth);
        assert!(!s.tree.wide, "트리 밖에서는 안 먹는다");
    }

    /// 트리 커서 줄은 포커스가 있을 때 줄 끝까지 바탕을 칠한다 (`TreeCursorLine`), 지금 세션 이름은 폴더와 다른 이름표 (U6)
    #[test]
    fn tree_cursor_line_is_painted_to_the_end_only_when_focused() {
        use crate::keymap::Action;
        assert_eq!(hl(Hl::TreeCursorLine), Style::new(), "terminal 테마는 칠하지 않는다");
        let cat = crate::theme::Catalog::for_tests();
        crate::theme::set_current(cat.get("catppuccin-mocha").unwrap().theme.clone());
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        s.handle(Action::TreeToggle);
        let line_style = hl(Hl::TreeCursorLine);
        assert!(line_style.bg.is_some(), "catppuccin은 옅은 바탕");
        let paint = |s: &mut UiState| {
            let mut t = Terminal::new(TestBackend::new(120, 20)).unwrap();
            t.draw(|f| draw(f, s)).unwrap();
            let b = t.backend().buffer().clone();
            // 커서 줄(지금 세션, 4째 줄)의 트리 오른쪽 끝 바로 앞 칸과 그 위 줄의 같은 칸
            let right = (1..120).find(|&x| b.cell((x, 4)).is_some_and(|c| c.symbol() == "│")).unwrap();
            (b.cell((right - 1, 4)).unwrap().style(), b.cell((right - 1, 3)).unwrap().style())
        };
        let (cur, other) = paint(&mut s);
        assert!(line_style.add_modifier.is_empty() || cur.add_modifier.contains(line_style.add_modifier), "{cur:?}");
        assert_eq!(cur.bg, line_style.bg.or(cur.bg));
        assert_ne!(cur, other, "다른 줄은 칠하지 않는다");
        s.focus = WinName::INPUT;
        let (cur, other) = paint(&mut s);
        assert_eq!(cur, other, "포커스가 없으면 칠하지 않는다");
        assert_ne!(hl(Hl::TreeCurrent).fg, hl(Hl::TreeFolder).fg, "지금 세션과 폴더는 다른 색");
        assert_ne!(hl(Hl::TreeCurrent).fg, hl(Hl::TreeCursor).fg, "지금 세션과 커서는 다른 색");
        crate::theme::set_current(crate::theme::test_terminal());
    }

    #[test]
    fn session_tree_docked_floating_select_and_confirm() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        // 넓으면 왼쪽에 붙는다: 화면 맨 위부터 맨 아래까지, 머리줄은 오른쪽 칸 안
        s.handle(Action::TreeToggle);
        assert_eq!(s.focus, WinName::TREE);
        assert!(s.spinning(), "트리에 도는 세션이 보이면 도는 아이콘 때문에 다시 그린다 (idle 세션이어도)");
        let scr = screen(&mut s, 120, 20);
        let lines: Vec<&str> = scr.lines().collect();
        assert!(lines[0].starts_with("┌ 세션 3개"), "트리는 왼쪽, 화면 맨 위부터\n{scr}");
        assert!(lines[19].starts_with("└"), "화면 맨 아래까지\n{scr}");
        assert!(header_of(&scr, "지금 세션").0 == 18 && lines[18].starts_with("│"), "머리줄은 오른쪽 칸 안, 입력창 아래 (바닥 안내 줄 위). 이름은 남는 칸만큼\n{scr}");
        assert!(lines[17].contains("└"), "머리줄 바로 위는 입력창 아래 테두리\n{scr}");
        assert!(lines[1].starts_with("│  ▾ /w (3)"), "폴더 줄\n{scr}");
        assert!(lines[2].starts_with("│    ✻  세션 cccccccc-3"), "폴더 안은 최근에 만든 것이 위 (도는 세션은 도는 아이콘)\n{scr}");
        assert!(lines[3].starts_with("│    ?1 다른 일"), "답 대기 표시\n{scr}");
        assert!(lines[4].starts_with("│❯   ·  지금 세션 이름"), "커서는 지금 세션\n{scr}");
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 120, "넘친 줄: {line}");
        }
        // 여러 개 고르기: 제목과 아래 테두리의 키
        s.key_names.insert(Action::TreeOpen, "Enter".into());
        s.key_names.insert(Action::TreeDelete, "d".into());
        s.handle(Action::TreeSelect);
        s.handle(Action::TreeUp);
        let scr = screen(&mut s, 120, 20);
        let lines: Vec<&str> = scr.lines().collect();
        assert!(lines[0].starts_with("┌ 고르기 2개"), "{scr}");
        assert!(lines[3].starts_with("│❯●  ?1 다른 일") && lines[4].starts_with("│ ●  ·  지금 세션 이름"), "{scr}");
        assert!(lines[19].starts_with("└ Enter 고르기/풀기 · d 지우기"), "{scr}");
        // 지우기 확인 창
        assert_eq!(s.handle(Action::TreeDelete), None);
        let scr = screen(&mut s, 120, 20);
        assert!(scr.contains("세션 2개 지우기") && scr.contains("· 다른 일") && scr.contains("· 지금 세션 이름 (지금 세션)"), "{scr}");
        assert!(scr.contains("y·Enter 지우기 · n·Esc 그만두기"), "{scr}");
        let k = |c| ratatui::crossterm::event::KeyEvent::new(c, ratatui::crossterm::event::KeyModifiers::NONE);
        assert_eq!(s.overlay_key(&k(ratatui::crossterm::event::KeyCode::Esc)), Some(vec![]));
        assert!(s.confirm.is_none() && s.tree.select.is_some(), "그만두면 고른 것은 그대로");
        s.handle(Action::TreeCancel);
        // 좁으면 떠 있는 창: 트리에 있을 때만 보이고, 나가면 닫힌다
        s.handle(Action::TreeToggle);
        assert!(!s.tree.open);
        screen(&mut s, 80, 20);
        s.handle(Action::TreeToggle);
        let scr = screen(&mut s, 80, 20);
        assert!(scr.lines().next().unwrap().starts_with("┌ 세션 3개"), "{scr}");
        assert!(scr.lines().nth(1).unwrap().contains("│  ▾ /w (3)"), "{scr}");
        assert_eq!(s.handle(Action::WindowRight), None);
        assert!(!s.tree.open && s.focus != WinName::TREE, "떠 있는 트리는 나가면 닫힌다");
        assert!(!screen(&mut s, 80, 20).contains("세션 3개"));
    }

    #[test]
    fn tool_blocks_after_turn() {
        let mut s = state_with("permission", false);
        let scr = screen(&mut s, 100, 60);
        assert!(scr.contains("✓ Read target.txt"), "{scr}");
        assert!(scr.contains("→ 1\tbefore") || scr.contains("→ 1"), "결과 첫 줄\n{scr}");
        assert!(scr.contains("✗ Write target.txt"), "거절된 도구는 실패로\n{scr}");
        assert!(scr.contains("→ 허용 (porchr-cli)") || scr.contains("→ 이번 세션 동안"), "{scr}");
        assert!(scr.contains("→ 거절 (porchr-cli) 그건 안 돼"), "{scr}");
        // 펼치면 diff가 보인다
        let write = s.transcript.items.iter().position(|i| matches!(i, Item::Tool(t) if t.name.as_deref() == Some("Write"))).unwrap();
        s.transcript.items[write].toggle();
        s.handle(crate::keymap::Action::FocusNext);
        s.selected = write;
        let scr = screen(&mut s, 100, 60);
        assert!(scr.contains("+ allowed"), "{scr}");
    }

    #[test]
    fn plan_and_thought_blocks() {
        let mut s = UiState::new("s".into(), CWD.into(), None);
        let entry = |c: &str, st| PlanEntry { content: c.into(), priority: PlanEntryPriority::Medium, status: st };
        push(&mut s, EventBody::AgentThoughtChunk(ContentChunk::text("음", None)));
        push(&mut s, EventBody::Plan(Plan { entries: vec![entry("읽기", PlanEntryStatus::Completed), entry("고치기", PlanEntryStatus::InProgress), entry("시험", PlanEntryStatus::Pending)] }));
        let scr = screen(&mut s, 60, 16);
        assert!(scr.contains("▸ 생각 (1자)"), "{scr}");
        assert!(scr.contains("☰ 계획 (3개 중 1개 끝)"), "{scr}");
        assert!(scr.contains("✓ 읽기") && scr.contains("▸ 고치기") && scr.contains("○ 시험"), "{scr}");
    }

    #[test]
    fn footer_keeps_important_hints_when_narrow() {
        let mut s = state_with("multiturn", false);
        for w in [60u16, 80, 120] {
            let scr = screen(&mut s, w, 20);
            let footer = scr.lines().last().unwrap();
            assert!(footer.contains("Enter 보내기") && footer.contains("Ctrl+Q 나가기"), "{w}칸: {footer}");
        }
    }

    #[test]
    fn notices_float_top_right_and_footer_keeps_hints() {
        let mut s = state_with("multiturn", false);
        s.transcript_pad_top = 0; // 알림 창 자리는 위 여백 없이 센다 (여백이 있을 때는 transcript_padding_top_moves_only_transcript)
        s.notify("첫 알림");
        s.notify("둘째 알림은 조금 길다");
        let scr = screen(&mut s, 100, 20);
        let lines: Vec<&str> = scr.lines().collect();
        let second = lines.iter().position(|l| l.contains("둘째 알림은 조금 길다")).expect(&scr);
        let first = lines.iter().position(|l| l.contains("첫 알림")).expect(&scr);
        assert!(second < first, "새 알림이 위에\n{scr}");
        assert_eq!(second, 2, "머리줄 아래 테두리 다음 줄\n{scr}");
        assert!(lines[second].trim_end().ends_with('│'), "오른쪽 끝에 붙는다\n{scr}");
        assert!(lines.last().unwrap().contains("Enter 보내기"), "알림이 떠도 바닥 줄은 안내를 보여 준다\n{scr}");
        s.history.iter_mut().for_each(|n| n.at -= crate::state::ERROR_TTL * 2);
        let scr = screen(&mut s, 100, 20);
        assert!(!scr.contains("첫 알림"), "시간이 지나면 사라진다\n{scr}");
        s.footer = false;
        let scr = screen(&mut s, 100, 20);
        assert!(!scr.contains("Enter 보내기"), "바닥 줄을 끄면 안 보인다\n{scr}");
        assert!(scr.lines().nth(18).unwrap().starts_with('└'), "그 줄만큼 입력창이 내려온다\n{scr}");
        assert_eq!(header_of(&scr, "9da9b80e").0, 19, "머리줄은 입력창 아래, 맨 아래 줄 (ADR-0019)\n{scr}");
    }

    /// 확인 창의 긴 설명 줄은 접는다 (검토 R7: 자르면 영어 글의 끝, 휴지통 자리가 안 보였다)
    #[test]
    fn confirm_lines_wrap() {
        let mut s = state_with("multiturn", false);
        let long = "Moves the session to the trash; delete it from there to remove it for good (trash/ in the state folder)";
        s.confirm = Some(crate::overlay::Confirm { title: " 지우기 ".into(), lines: vec![long.into()], yes: vec![], alt: None, hint: None, alt_keys: None });
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("(trash/ in the state folder)"), "{scr}");
        assert!(!scr.contains('…'), "자르지 않는다\n{scr}");
    }

    /// 알림 수준 (로드맵 8b I7): 주의·오류는 테두리 제목과 색, 기록은 뜨지 않는다, 오류는 더 오래 보인다
    #[test]
    fn notice_levels_titles_and_lifetimes() {
        let mut s = state_with("multiturn", false);
        s.log("기록만 하는 글");
        s.warn("설정 값이 틀렸다");
        s.error("보내지 못했다");
        let scr = screen(&mut s, 100, 20);
        assert!(!scr.contains("기록만 하는 글"), "기록은 알림 창에 없다\n{scr}");
        let lines: Vec<&str> = scr.lines().collect();
        let err = lines.iter().position(|l| l.contains("보내지 못했다")).expect(&scr);
        let warn = lines.iter().position(|l| l.contains("설정 값이 틀렸다")).expect(&scr);
        assert!(lines[err - 1].contains("┌ 오류 "), "오류 제목\n{scr}");
        assert!(lines[warn - 1].contains("┌ 주의 "), "주의 제목\n{scr}");
        let mut t = Terminal::new(TestBackend::new(100, 20)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let buf = t.backend().buffer();
        // 테두리 왼쪽 위 칸의 색 (알림 창은 오른쪽 끝에 붙으니 그 줄의 마지막 ┌)
        let corner = |y: usize| {
            let x = (0..100u16).rev().find(|&x| buf.cell((x, y as u16)).unwrap().symbol() == "┌").unwrap();
            buf.cell((x, y as u16)).unwrap().fg
        };
        assert_eq!(corner(err - 1), Color::Red, "오류 테두리는 Error 색");
        assert_eq!(corner(warn - 1), Color::Yellow, "주의 테두리는 Warn 색");
        s.history.iter_mut().for_each(|n| n.at -= crate::state::NOTICE_TTL + std::time::Duration::from_secs(1));
        let scr = screen(&mut s, 100, 20);
        assert!(scr.contains("보내지 못했다") && !scr.contains("설정 값이 틀렸다"), "오류는 더 오래 남는다\n{scr}");
        assert_eq!(s.history.len(), 3, "셋 다 지난 알림에 있다");
    }

    #[test]
    fn which_key_and_list_windows() {
        use crate::overlay::{ListRow, ListView, WhichEntry, WhichKey};
        let mut s = state_with("multiturn", false);
        let e = |k: &str, l: &str, g| WhichEntry { key: k.into(), label: l.into(), group: g };
        s.which_key = Some(WhichKey { prefix: "Space".into(), entries: vec![e(",", "세션 고르기", false), e("a", "에이전트", true), e("q", "나가기", true)] });
        let scr = screen(&mut s, 100, 20);
        assert!(scr.contains("┌ Space "), "{scr}");
        assert!(scr.contains(", → 세션 고르기") && scr.contains("a → +에이전트") && scr.contains("q → +나가기"), "{scr}");
        // 낮은 화면에서는 여러 칸으로
        let many: Vec<WhichEntry> = (b'a'..=b'p').map(|c| e(&(c as char).to_string(), "동작", false)).collect();
        s.which_key = Some(WhichKey { prefix: "Space".into(), entries: many });
        let scr = screen(&mut s, 100, 12);
        let row = scr.lines().find(|l| l.contains("a → 동작")).expect(&scr);
        assert!(row.matches("→ 동작").count() >= 2, "한 줄에 여러 칸\n{scr}");
        s.which_key = None;
        let rows = vec![ListRow::new(["NORMAL", "Space qq", "나가기"]), ListRow::new(["", "", &"아주 긴 알림 ".repeat(20)])];
        s.list = Some(ListView::new(" 키맵 (2개) ", rows, "없음"));
        let scr = screen(&mut s, 80, 20);
        assert!(scr.contains("키맵 (2개)") && scr.contains("❯ NORMAL  Space qq  나가기"), "{scr}");
        assert!(scr.matches("아주 긴 알림").count() > 10, "마지막 칸은 감싼다\n{scr}");
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 80, "넘친 줄: {line}");
        }
    }

    /// 로드맵 P4-4b: 자동 이어 가기 줄. 취소 키는 아직 기다리는 줄에만
    #[test]
    fn auto_continue_lines() {
        use crate::model::tests::auto;
        use porchr_proto::{AutoContinueState as S, AutoContinueStop as R};
        let ev = |e: EventBody| match e {
            EventBody::AutoContinue(a) => a,
            _ => unreachable!(),
        };
        let cx = Cx { cwd: "/", sessions: &[], cancel_key: Some("Ctrl+X"), session_agent: None };
        let (_, live, _) = auto_continue_text(&ev(auto(S::Waiting, Some(1), None)), true, &cx);
        assert!(live.contains("(1/3)") && live.ends_with(" · Ctrl+X 취소"), "{live}");
        let (_, done, _) = auto_continue_text(&ev(auto(S::Waiting, Some(1), None)), false, &cx);
        assert!(!done.contains("Ctrl+X"), "끝난 기다리기 줄에는 취소 안내가 없다: {done}");
        let (_, c, _) = auto_continue_text(&ev(auto(S::Continued, Some(2), None)), false, &cx);
        assert_eq!(c, "사용량 한도가 풀렸다 · 자동으로 이어 간다 (2/3)");
        assert!(!c.contains("Your claude.ai"), "porchr가 보낸 글은 그리지 않는다");
        let (_, m, _) = auto_continue_text(&ev(auto(S::Stopped, None, Some(R::MaxAttempts))), false, &cx);
        assert_eq!(m, "자동으로 이어 가지 않는다: 잇달아 3번 이어 갔다 (글을 보내면 다시 센다)");
        let (_, r, _) = auto_continue_text(&ev(auto(S::Stopped, None, Some(R::CoreRestarted))), false, &cx);
        assert_eq!(r, "자동으로 이어 가지 않는다: 코어가 다시 떴다");
        // 취소 안내는 그 UI의 실제 턴 멈추기 키 (플러그인 없이는 내장 Ctrl+X, 검토 R7)
        let s = UiState::new("s".into(), "/".into(), None);
        let (_, k, _) = auto_continue_text(&ev(auto(S::Waiting, Some(1), None)), true, &Cx::of(&s));
        assert!(k.ends_with(" · Ctrl+X 취소"), "{k}");
        // 말이 안 되는 시각에도 멈추지 않는다 (검토 R6)
        let mut far = ev(auto(S::Waiting, Some(1), None));
        far.resets_at = u64::MAX;
        far.continue_at = None;
        let _ = auto_continue_text(&far, true, &cx);
        // 블록 원문(Y)은 이어 간 줄이면 보낸 글
        let it = Item::AutoContinue { ev: ev(auto(S::Continued, Some(1), None)), live: false };
        assert!(item_source(&it, "/").is_some_and(|t| t.starts_with("Your claude.ai")));
    }

    #[test]
    fn cancelled_turn_and_narrow_wrap() {
        let mut s = state_with("interrupt", false);
        let scr = screen(&mut s, 40, 20);
        assert!(scr.contains("✻ Interrupted after") && scr.contains("errors 1"), "턴 오류 글이 있으면 수를 붙인다 (영어 하나, 좁으면 감는다)\n{scr}");
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 40, "넘친 줄: {line}");
        }
    }

    #[test]
    fn completion_menu_docs_and_hint() {
        use porchr_proto::{AvailableCommand, AvailableCommandInput};
        let mut s = UiState::new("s".into(), CWD.into(), None);
        let long = "Free up context by summarizing the conversation so far. ".repeat(3);
        s.transcript.commands = vec![
            AvailableCommand { name: "compact".into(), description: long, input: Some(AvailableCommandInput { hint: "<지시>".into() }), meta: None },
            AvailableCommand::named("context").with_aliases(vec!["ctx".into()]),
        ];
        for c in "/co".chars() {
            s.input.insert_char(c);
        }
        s.completion_refresh();
        // 설명 창은 고른 줄에 잠깐 머문 뒤에
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("/compact") && scr.contains("<지시>") && scr.contains("/context") && scr.contains("1/2"), "{scr}");
        assert!(!scr.contains(" /compact ─"), "설명 창은 아직\n{scr}");
        s.completion.as_mut().unwrap().selected_at -= crate::complete::DOCS_DELAY;
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("/compact ─") && scr.contains("인자: <지시>"), "설명 창\n{scr}");
        // 메뉴는 커서 줄 위에, 이름 첫 글자는 입력창의 / 와 같은 열
        let lines: Vec<&str> = scr.lines().collect();
        let input_row = lines.iter().position(|l| l.contains("│/co")).expect("입력창");
        let menu_row = lines.iter().position(|l| l.contains("/compact") && l.contains("<지시>")).unwrap();
        assert!(menu_row < input_row, "{scr}");
        let col = |l: &str, pat: &str| UnicodeWidthStr::width(&l[..l.find(pat).unwrap()]);
        // 화면 왼쪽 끝이라 한 칸 어긋난다 (창이 화면 밖으로 나가지 않게)
        assert!(col(lines[menu_row], "/compact").abs_diff(col(lines[input_row], "/co")) <= 1, "{scr}");
        // 넣은 뒤 인자 힌트가 입력창에 흐리게
        s.completion_action(crate::complete::Compl::Accept);
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("│/compact <지시>"), "{scr}");
        for line in screen(&mut s, 30, 12).lines() {
            assert!(UnicodeWidthStr::width(line) <= 30, "넘친 줄: {line}");
        }
        // 좁은 화면에서도 넘치지 않는다
        s.input.clear();
        for c in "/c".chars() {
            s.input.insert_char(c);
        }
        s.completion_refresh();
        s.completion.as_mut().unwrap().selected_at -= crate::complete::DOCS_DELAY;
        for (w, h) in [(30, 12), (50, 16), (24, 8)] {
            for line in screen(&mut s, w, h).lines() {
                assert!(UnicodeWidthStr::width(line) <= w as usize, "{w}x{h} 넘친 줄: {line}");
            }
        }
    }

    /// `@` 후보의 기준 폴더가 세션 폴더와 다르면 창 제목에: 창을 제목만큼 넓히고, 화면이 좁으면 폴더 앞을 줄인다
    #[test]
    fn file_menu_title_shows_a_folder_other_than_the_session() {
        let mut s = UiState::new("s".into(), CWD.into(), None);
        let answer = |cwd: &str| crate::complete::FileAnswer { session_id: "s".into(), query: "ma".into(), paths: vec!["main.rs".into()], cwd: Some(cwd.into()) };
        for c in "@ma".chars() {
            s.input.insert_char(c);
        }
        s.file_answer = Some(answer(CWD));
        s.completion_refresh();
        let scr = screen(&mut s, 80, 20);
        assert!(scr.contains("@main.rs") && !scr.contains("@ ·"), "세션 폴더면 제목이 없다\n{scr}");
        s.file_answer = Some(answer(&format!("{CWD}/porchr-meta/docs/deeper")));
        s.completion = None;
        s.completion_action(crate::complete::Compl::Show);
        let scr = screen(&mut s, 80, 20);
        assert!(scr.contains("┌ @ · ./porchr-meta/docs/deeper ┐"), "창을 제목만큼 넓힌다\n{scr}");
        let scr = screen(&mut s, 24, 12);
        assert!(scr.contains("┌ @ · …a/docs/deeper ┐"), "좁으면 폴더 앞을 줄인다\n{scr}");
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 24, "넘친 줄: {line}");
        }
    }

    #[test]
    fn ghost_word_and_prompt_suggestion() {
        let mut s = UiState::new("s".into(), CWD.into(), None);
        s.transcript.items.push(Item::Agent { text: "porchr-ui 세션".into(), message_id: None, open: false });
        s.transcript.last_seq = 1;
        // 다음 질문 추천: 빈 입력창에 흐리게 (여러 줄이면 첫 줄 …)
        s.transcript.suggestion = Some("시험도 돌려 줘\n그리고 커밋".into());
        let scr = screen(&mut s, 60, 16);
        assert!(scr.contains("│시험도 돌려 줘…"), "{scr}");
        // 낱말: 커서 뒤에 남은 글자
        for c in "por".chars() {
            s.input.insert_char(c);
        }
        s.completion_refresh();
        let scr = screen(&mut s, 60, 16);
        assert!(scr.contains("│porchr ") && !scr.contains("시험도"), "{scr}");
        let row = scr.lines().position(|l| l.contains("│porchr")).unwrap() as u16;
        let mut t = Terminal::new(TestBackend::new(60, 16)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let cell = t.backend().buffer().cell((4, row)).unwrap().clone();
        assert_eq!(cell.symbol(), "c");
        assert_eq!(cell.fg, crate::theme::hl(Hl::ComplHint).fg.unwrap_or(Color::Reset), "남은 글자는 흐리게");
    }

    #[test]
    fn tool_block_full_stage_and_close_one() {
        use crate::keymap::Action;
        let mut s = UiState::new("s".into(), CWD.into(), None);
        let mut t = crate::model::ToolItem::new("t1".into(), "seq 50".into());
        t.name = Some("Bash".into());
        t.kind = Some(porchr_proto::ToolKind::Execute);
        t.status = ToolCallStatus::Completed;
        t.raw_input = Some(serde_json::json!({"command": "seq 50", "description": "목록", "timeout": 600000}));
        t.output = Some((1..=50).map(|i| format!("줄 {i}\n")).collect());
        s.transcript.items.push(Item::Tool(t));
        s.transcript.seqs.push(1);
        s.transcript.last_seq = 1;
        s.focus = WinName::TRANSCRIPT;
        s.selected = 0;
        // Enter·za: 접힘 → 앞 30줄 (숨은 입력 칸은 아직)
        s.handle(Action::BlockToggle);
        let scr = screen(&mut s, 80, 80);
        assert!(scr.contains("줄 30") && !scr.contains("줄 31") && scr.contains("… (20줄 더 · 전부 펴기)") && !scr.contains("description"), "{scr}");
        // zO: 전부 (결과 전부, Bash의 command 밖 입력 칸)
        s.handle(Action::BlockFull);
        let scr = screen(&mut s, 80, 80);
        assert!(scr.contains("줄 50") && scr.contains("description: 목록 · timeout: 600000") && !scr.contains("줄 더"), "{scr}");
        assert!(s.transcript.items[0].fully_open());
        // zc: 전부 → 30줄 → 접힘
        s.handle(Action::BlockClose);
        assert!(screen(&mut s, 80, 80).contains("… (20줄 더 · 전부 펴기)"));
        s.handle(Action::BlockClose);
        assert!(s.transcript.items[0].collapsed());
        // Enter는 30줄 단계와 접힘만 오간다 (전부에서 Enter면 접힌다)
        s.handle(Action::BlockFull);
        s.handle(Action::BlockToggle);
        assert!(s.transcript.items[0].collapsed());
        // 찾기는 "전부" 모양으로 찾는다
        assert!(full_text(&s.transcript.items[0], 78, &Cx::bare(CWD)).contains("줄 50"));
        // 원문 복사도 숨은 입력 칸까지
        assert!(item_source(&s.transcript.items[0], CWD).unwrap().contains("description: 목록"));
    }

    /// 도구 블록 숨기기 (porchr#9): 이어진 끝난 도구는 자리 줄 하나, 도는·실패한 도구와 다른 블록은 그대로, 끄면 그대로 돌아온다
    fn tools_state() -> UiState {
        let mut s = UiState::new("s".into(), CWD.into(), None);
        let tool = |id: &str, title: &str, st: ToolCallStatus| {
            let mut t = crate::model::ToolItem::new(id.into(), title.into());
            t.status = st;
            Item::Tool(t)
        };
        s.transcript.items = vec![
            Item::User { text: "질문".into(), message_id: None },
            tool("a", "읽기 하나", ToolCallStatus::Completed),
            tool("b", "읽기 둘", ToolCallStatus::Completed),
            tool("c", "도는 명령", ToolCallStatus::InProgress),
            tool("d", "실패한 명령", ToolCallStatus::Failed),
            Item::Agent { text: "답 글".into(), message_id: None, open: false },
            tool("e", "마지막 읽기", ToolCallStatus::Completed),
        ];
        let n = s.transcript.items.len() as u64;
        s.transcript.seqs = (1..=n).collect();
        s.transcript.last_seq = n;
        s
    }

    #[test]
    fn hidden_tools_leave_one_row_per_run() {
        use crate::keymap::Action;
        let mut s = tools_state();
        let scr = screen(&mut s, 80, 30);
        assert!(scr.contains("읽기 하나") && scr.contains("마지막 읽기") && !scr.contains("숨김"), "{scr}");
        s.handle(Action::TranscriptToggleTools);
        assert!(s.hide_tools);
        let scr = screen(&mut s, 80, 30);
        assert!(scr.contains("⋯ 도구 2 숨김") && scr.contains("⋯ 도구 1 숨김"), "이어진 끝난 도구는 자리 줄 하나\n{scr}");
        assert!(!scr.contains("읽기 하나") && !scr.contains("읽기 둘") && !scr.contains("마지막 읽기"), "{scr}");
        assert!(scr.contains("도는 명령") && scr.contains("실패한 명령") && scr.contains("질문") && scr.contains("답 글"), "도는·실패한 도구, 다른 블록은 보인다\n{scr}");
        // 블록 사이 빈 줄은 하나씩 그대로 (자리 줄 뒤에도)
        let rows: Vec<&str> = scr.lines().map(str::trim_end).collect();
        let at = rows.iter().position(|l| l.contains("⋯ 도구 2 숨김")).unwrap();
        // (오른쪽에 숨겼다는 알림 창이 떠 있다)
        assert!(!rows[at + 1].contains("명령") && rows[at + 2].contains("도는 명령"), "{scr}");
        s.handle(Action::TranscriptToggleTools);
        let scr = screen(&mut s, 80, 30);
        assert!(!s.hide_tools && scr.contains("읽기 하나") && scr.contains("읽기 둘") && !scr.contains("숨김"), "끄면 그대로\n{scr}");
    }

    #[test]
    fn hidden_tools_count_as_one_block_and_open_from_the_row() {
        use crate::keymap::Action;
        let mut s = tools_state();
        s.hide_tools = true;
        let _ = screen(&mut s, 80, 30);
        s.focus = WinName::TRANSCRIPT;
        s.selected = 0;
        s.handle(Action::BlockNext);
        assert_eq!(s.selected, 1, "자리 줄이 한 블록");
        s.handle(Action::BlockNext);
        assert_eq!(s.selected, 3, "둘째 숨긴 블록은 건너뛴다");
        s.handle(Action::BlockPrev);
        assert_eq!(s.selected, 1);
        s.handle(Action::BlockLast);
        assert_eq!(s.selected, 6, "맨 끝 블록도 자리 줄");
        // 자리 줄에서 Enter: 그 블록들만 보인다 (숨기기는 켠 채)
        s.selected = 1;
        s.handle(Action::BlockToggle);
        let scr = screen(&mut s, 80, 30);
        assert!(s.hide_tools && scr.contains("읽기 하나") && scr.contains("읽기 둘") && scr.contains("⋯ 도구 1 숨김") && !scr.contains("도구 2 숨김"), "{scr}");
        // 숨기기를 다시 켜면 편 블록도 다시 숨는다
        s.handle(Action::TranscriptToggleTools);
        s.handle(Action::TranscriptToggleTools);
        assert!(screen(&mut s, 80, 30).contains("⋯ 도구 2 숨김"));
    }

    /// 합치기 전 검토 R1·R4·R5·R6·R7: 글자 커서의 `{ }`와 숫자, 켜고 끌 때 커서 자리, 자리 줄 복사, 자리 줄은 본문 글이 아니다,
    /// 도는 백그라운드 작업의 블록은 숨기지 않는다
    #[test]
    fn hidden_tools_with_the_text_cursor() {
        use crate::keymap::Action;
        let mut s = tools_state();
        s.hide_tools = true;
        s.vi_normal = true;
        let _ = screen(&mut s, 80, 30);
        s.set_focus(WinName::TRANSCRIPT);
        // 도는 명령(3)에서 { 는 자리 줄(1)로, 한 번 더면 사용자 글(0)로 (덮인 블록 2에서 멈추지 않는다)
        s.body.goto_item(3);
        s.handle(Action::BlockPrev);
        assert_eq!((s.selected, s.body.item_of(s.body.cursor())), (1, 1));
        s.handle(Action::BlockPrev);
        assert_eq!(s.selected, 0);
        // 3}: 보이는 블록 셋째 (자리 줄 1 → 도는 명령 3 → 실패한 명령 4)
        s.handle_n(Action::BlockNext, Some(3));
        assert_eq!(s.selected, 4);
        assert!(!s.body.text().contains("숨김"), "자리 줄은 장식: 찾기·복사에 걸리지 않는다 {:?}", s.body.text());
        // 숨기기를 끄고 켜도 보이는 블록 안 커서 자리는 그대로
        s.body.goto_item(5);
        s.body.motion(crate::edit::Motion::Right, None);
        let here = |s: &UiState| (s.body.item_of(s.body.cursor()), s.body.text()[s.body.cursor()..].lines().next().unwrap_or("").to_string());
        let before = here(&s);
        assert_eq!(before, (5, " 글".to_string()));
        s.handle(Action::TranscriptToggleTools);
        assert_eq!(here(&s), before, "끄면 그 자리");
        s.handle(Action::TranscriptToggleTools);
        assert_eq!(here(&s), before, "켜도 그 자리");
        // 자리 줄에서 블록 원문 복사는 숨긴 블록 둘 다
        s.selected = 1;
        s.handle(Action::BlockYank);
        assert!(s.register.text.contains("읽기 하나") && s.register.text.contains("읽기 둘"), "{:?}", s.register.text);
        // 도는 백그라운드 작업을 띄운 도구는 끝났어도 보인다
        s.transcript.status.background_tasks = vec![bg_task("t1", "local_bash", None, "서버", Some("b"), None)];
        let scr = screen(&mut s, 80, 30);
        assert!(scr.contains("읽기 둘") && scr.contains("⋯ 도구 1 숨김") && !scr.contains("읽기 하나"), "{scr}");
        // 보드의 원래 메시지 등으로 숨긴 블록에 가면 그 블록만 보인다
        s.transcript.status.background_tasks.clear();
        s.reveal_block(6);
        assert!(screen(&mut s, 80, 30).contains("마지막 읽기"));
    }

    #[test]
    fn painting_keeps_the_line_style() {
        // 합치기 전 검토 R3: 찾기·visual·복사 칠하기가 닿은 줄도 사용자 글 바탕·턴 끝 줄 색을 지킨다
        let bg = Style::new().bg(Color::Indexed(237));
        let l = paint(Line::from("ab").style(bg), (0, 1), Style::new().bg(Color::Yellow));
        assert_eq!(l.style, bg);
        assert_eq!(l.spans[0].style.bg, Some(Color::Yellow));
    }

    #[test]
    fn search_opens_a_hidden_tool_block() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut s = tools_state();
        s.hide_tools = true;
        s.vi_normal = true;
        let _ = screen(&mut s, 80, 30);
        s.set_focus(WinName::TRANSCRIPT);
        s.body.goto_item(0);
        s.search_open(false, None);
        for c in "읽기 둘".chars() {
            s.cmdline_key(&KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        s.cmdline_key(&KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let scr = screen(&mut s, 80, 30);
        assert!(s.hide_tools && scr.contains("읽기 둘"), "찾은 곳이 숨긴 블록 안이면 그 블록을 편다\n{scr}");
        assert!(scr.contains("⋯ 도구 1 숨김") && !scr.contains("읽기 하나"), "그 블록만 (앞 블록은 자리 줄)\n{scr}");
        assert_eq!(s.body.item_of(s.body.cursor()), 2, "커서는 그 블록");
    }

    /// 사용자 글은 `❯ 글`이 줄 끝까지 바탕 (porchr-ui#8, terminal 테마는 Claude Code 값), 칠한 칸은 본문 글이 아니다.
    /// 턴 끝 줄은 흐린 회색 (줄의 스타일을 대화 창이 그대로 그린다)
    #[test]
    fn user_prompt_fills_the_row_and_turn_end_is_dim() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut s = UiState::new("s".into(), CWD.into(), None);
        s.transcript.items = vec![
            Item::User { text: "첫 줄\n둘째 줄".into(), message_id: None },
            Item::TurnEnd { stop_reason: "end_turn".into(), is_error: false, errors: vec![], collapsed: true, took_ms: Some(3_000), at_ms: Some(1_763_400_000_000) },
        ];
        s.transcript.seqs = vec![1, 2];
        s.transcript.last_seq = 2;
        let mut t = Terminal::new(TestBackend::new(60, 16)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let buf = t.backend().buffer().clone();
        let scr = screen(&mut s, 60, 16);
        let row_of = |want: &str| scr.lines().position(|l| l.contains(want)).unwrap_or_else(|| panic!("{want}\n{scr}")) as u16;
        for (y, text) in [(row_of("❯ 첫 줄"), "❯ 첫 줄"), (row_of("  둘째 줄"), "둘째 줄")] {
            assert_eq!(buf.cell((59, y)).unwrap().bg, Color::Indexed(237), "{text}: 줄 끝까지 바탕");
            let x = (0..60u16).find(|&x| buf.cell((x, y)).unwrap().symbol() == "❯" || buf.cell((x, y)).unwrap().symbol() == "둘").unwrap();
            let fg = buf.cell((x, y)).unwrap().fg;
            assert_eq!(fg, if text.starts_with('❯') { Color::Indexed(246) } else { Color::Indexed(231) }, "{text}");
        }
        let end = row_of("Worked for 3s");
        let x = (0..60u16).find(|&x| buf.cell((x, end)).unwrap().symbol() == "W").unwrap();
        assert_eq!(buf.cell((x, end)).unwrap().fg, Color::Indexed(246), "턴 끝 줄은 흐린 회색");
        assert!(s.body.text().starts_with("첫 줄\n둘째 줄\n"), "본문 글(복사)에는 머리표·칠한 칸이 없다: {:?}", s.body.text());
    }

    #[test]
    fn subagent_inside_parent_image_and_agent_output() {
        use crate::keymap::Action;
        let mut s = state_with("subagent", false);
        let scr = screen(&mut s, 120, 40);
        assert!(scr.contains("↳ 서브에이전트 Explore · 도구 2 · 글 0"), "접힌 부모에 요약 한 줄\n{scr}");
        assert!(!scr.contains("head -n 1"), "안쪽 도구는 부모를 펴야 보인다\n{scr}");
        assert!(scr.contains("→ [그림 image/png · 4×3 · 73 B]"), "그림 결과는 종류·크기 한 줄\n{scr}");
        assert!(scr.contains("· system/task_notification  This agent's report"), "작업 알림은 흐린 한 줄, 이름표는 원래 종류 그대로\n{scr}");
        assert!(!scr.contains("porchr가 claude에 더한 것"), "agent_launch는 화면에 두지 않는다\n{scr}");
        let agent = s.transcript.items.iter().position(|i| matches!(i, Item::Tool(t) if t.name.as_deref() == Some("Agent"))).unwrap();
        s.focus = WinName::TRANSCRIPT;
        s.selected = agent;
        // 30줄: 안쪽 것마다 한 줄
        s.handle(Action::BlockToggle);
        let scr = screen(&mut s, 120, 60);
        assert!(scr.contains("head -n 1") && !scr.contains("alpha.txt: alpha line one"), "{scr}");
        // 전부: 안쪽 결과까지
        s.handle(Action::BlockFull);
        let scr = screen(&mut s, 120, 80);
        assert!(scr.contains("alpha.txt: alpha line one"), "{scr}");
        // 원문 복사는 안쪽 것까지
        assert!(item_source(&s.transcript.items[agent], CWD).unwrap().contains("alpha.txt: alpha line one"));
        // 에이전트 출력을 펴면 글 전부와 원래 JSON
        let note = s.transcript.items.iter().position(|i| matches!(i, Item::Output(_))).unwrap();
        s.selected = note;
        s.handle(Action::BlockToggle);
        let scr = screen(&mut s, 120, 80);
        assert!(scr.contains("▾ system/task_notification") && scr.contains("원래 JSON:") && scr.contains("\"subtype\": \"task_notification\""), "{scr}");
    }

    #[test]
    fn agent_output_labels_and_turn_errors() {
        use crate::model::OutputItem;
        use porchr_proto::AgentOutputKind as K;
        let out = |kind, source: &str, text: Option<&str>| {
            Item::Output(OutputItem { kind, source: source.into(), text: text.map(String::from), raw: serde_json::json!({"hook_name": "SessionStart:startup"}), meta: None, collapsed: true })
        };
        let mut s = UiState::new("s".into(), CWD.into(), None);
        s.transcript.items = vec![
            out(K::Hook, "system/hook_response", Some("오늘의 할 일: 시험\n둘째 줄")),
            out(K::Interrupted, "user/text", Some("[Request interrupted by user]")),
            out(K::Stderr, "stderr", Some("Warning: 무엇")),
            out(K::Unlisted, "system/compact_boundary", None),
            out(K::Unlisted, "system/api_retry", None),
            out(K::UnsupportedRequest, "control_request/hook_callback", Some("hook_callback")),
            Item::TurnEnd { stop_reason: "cancelled".into(), is_error: false, errors: vec!["[ede_diagnostic] 무엇".into()], collapsed: true, took_ms: None, at_ms: None },
        ];
        s.transcript.seqs = (1..=7).collect();
        s.transcript.last_seq = 7;
        let scr = screen(&mut s, 100, 30);
        for want in [
            // 에이전트가 낸 줄의 이름표는 원래 종류(type/subtype) 그대로, porchr가 붙인 말만 번역 (2026-11-10 사용자 결정)
            "· system/hook_response · SessionStart:startup  오늘의 할 일: 시험",
            "· user/text  [Request interrupted by user]",
            "· 표준 에러  Warning: 무엇",
            "· system/compact_boundary",
            "· system/api_retry",
            "· control_request/hook_callback  porchr가 오류로 답했다",
            "✻ Interrupted · errors 1",
        ] {
            assert!(scr.contains(want), "{want}\n{scr}");
        }
        assert!(!scr.contains("둘째 줄") && !scr.contains("ede_diagnostic"), "접혀 있으면 한 줄\n{scr}");
        s.transcript.items[6].toggle();
        assert!(screen(&mut s, 100, 30).contains("[ede_diagnostic] 무엇"), "턴 끝 줄을 펴면 오류 글");
        for (w, h) in [(30, 12), (24, 8)] {
            for line in screen(&mut s, w, h).lines() {
                assert!(UnicodeWidthStr::width(line) <= w as usize, "{w}x{h} 넘친 줄: {line}");
            }
        }
    }

    #[test]
    fn normal_mode_accepts_prompt_suggestion_only() {
        use crate::complete::Compl;
        let mut s = UiState::new("s".into(), CWD.into(), None);
        s.transcript.suggestion = Some("시험도 돌려 줘".into());
        s.vi_normal = true;
        assert!(s.completion_applies(Compl::AcceptGhost), "NORMAL에서도 다음 질문 추천을 받는다");
        s.completion_action(Compl::AcceptGhost);
        assert_eq!(s.input.text(), "시험도 돌려 줘");
        assert_eq!(s.input.cursor(), "시험도 돌려 ".len(), "커서는 마지막 글자 (NORMAL)");
        assert!(!s.completion_applies(Compl::AcceptGhost), "입력창이 비어 있지 않으면 추천은 없다");
        // 대화 창에 포커스가 있으면 받지 않는다
        let mut s = UiState::new("s".into(), CWD.into(), None);
        s.transcript.suggestion = Some("x".into());
        s.vi_normal = true;
        s.focus = WinName::TRANSCRIPT;
        assert!(!s.completion_applies(Compl::AcceptGhost));
    }

    /// 창 이동은 화면 위 자리로 (로드맵 UP-2a1, layout.rs): 아주 낮은 화면에서 답 창이 0줄이어도 건너뛰지 않는다 (기하는 자르지 않는다).
    /// 처음 그리는 좁은 화면에서도 트리는 떠 있는 창이다 (화면 폭을 배치 전에 안다: 붙은 트리 32칸이 30칸 화면 밖을 그리지 않게)
    #[test]
    fn window_moves_by_geometry_on_low_and_narrow_screens() {
        use crate::keymap::Action;
        for (w, h) in [(100u16, 8u16), (80, 7), (30, 6), (100, 36)] {
            let mut s = state_with("permission", true);
            s.focus = WinName::INPUT;
            screen(&mut s, w, h);
            assert_eq!(s.handle(Action::WindowUp), None, "{w}x{h}");
            assert_eq!(s.focus, WinName::PERMISSION, "입력창 위는 답 창 ({w}x{h})");
            assert_eq!(s.handle(Action::WindowUp), None);
            assert_eq!(s.focus, WinName::TRANSCRIPT, "그 위는 대화 창");
            assert!(matches!(s.handle(Action::WindowUp), Some(crate::state::Effect::TmuxPane('U'))), "가장자리면 tmux");
        }
        // 트리·보드가 열린 낮은 화면: 입력창 왼쪽은 트리, 오른쪽은 보드
        for (w, h) in [(100u16, 8u16), (220, 8), (220, 50)] {
            let mut s = state_with("permission", true);
            s.open_tree();
            s.set_board(porchr_proto::Board::default());
            s.board_pane.open = true;
            s.focus = WinName::INPUT;
            screen(&mut s, w, h);
            assert_eq!(s.handle(Action::WindowLeft), None, "{w}x{h}");
            assert_eq!(s.focus, WinName::TREE, "{w}x{h}");
            assert_eq!(s.handle(Action::WindowRight), None);
            assert_eq!(s.focus, WinName::INPUT, "트리에서 오른쪽은 들어오기 전 창 ({w}x{h})");
            assert_eq!(s.handle(Action::WindowRight), None);
            assert_eq!(s.focus, WinName::BOARD, "{w}x{h}");
        }
        let mut s = state_with("multiturn", false);
        s.handle(Action::TreeToggle);
        let scr = screen(&mut s, 30, 6);
        assert!(s.tree_floating() && s.tree_visible(), "{scr}");
    }

    /// 아주 낮고 좁은 화면에서도 버퍼 밖을 그리지 않는다 (로드맵 UP-2a1 검토 R1: 고정 크기·입력창 3줄이 화면보다 크면 자리를 화면 안으로 자른다)
    #[test]
    fn tiny_screens_do_not_draw_outside() {
        for name in ["multiturn", "permission"] {
            for footer in [false, true] {
                for focus in [WinName::INPUT, WinName::TRANSCRIPT, WinName::PERMISSION] {
                    for (w, h) in [(1u16, 1u16), (20, 2), (80, 3), (80, 4), (120, 5), (131, 6), (80, 7), (101, 8), (30, 1)] {
                        let mut s = state_with(name, name == "permission");
                        s.footer = footer;
                        s.focus = if s.usable(focus) == focus { focus } else { WinName::INPUT };
                        s.input.insert_str(&"줄\n".repeat(40));
                        screen(&mut s, w, h);
                        screen(&mut s, w, h);
                        // 대화 칸이 0줄로 잘려도 글 폭은 가운데 칸 폭 (검토 N1)
                        assert_eq!(s.body_view().width, (w as usize).saturating_sub(2).max(4), "{name} {w}x{h}");
                    }
                }
            }
        }
    }

    /// 붙은 트리는 가운데 칸 40칸을 남긴다 (검토 R2: `porchr.opt.tree_width`가 61~80이고 화면이 100~119칸일 때)
    #[test]
    fn wide_tree_option_leaves_forty_columns() {
        let mut s = state_with("multiturn", false);
        s.tree.width = 80;
        s.open_tree();
        let scr = screen(&mut s, 100, 30);
        let first = scr.lines().next().unwrap();
        assert_eq!(first.find('┐').map(|i| str_width(&first[..i]) + 1), Some(60), "트리는 60칸\n{scr}");
        assert_eq!(s.body_view().width, 40 - 2, "가운데 칸 40 (블록 여백 2)");
        let _ = screen(&mut s, 119, 30);
        assert_eq!(s.body_view().width, 40 - 2);
    }

    #[test]
    fn selected_block_is_visible_when_scrolled() {
        let mut s = state_with("permission", false);
        s.handle(crate::keymap::Action::FocusNext);
        s.handle(crate::keymap::Action::BlockFirst);
        let scr = screen(&mut s, 80, 12);
        assert!(scr.contains("▌ ❯ target.txt"), "첫 블록이 보여야 한다\n{scr}");
    }

    #[test]
    fn transcript_padding_top_moves_only_transcript() {
        // porchr-ui#1 `porchr.opt.transcript_padding_top`: 대화 창만 위에서 내린다. 트리·보드는 그대로 위 끝까지
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let (w, h) = (160u16, 24u16);
        let mut s = state_with("multiturn", false);
        s.tree.open = true;
        s.set_board(porchr_proto::Board::default());
        s.board_pane.open = true;
        // 화면 줄의 [from, to) 칸 (넓은 글자는 두 칸)
        let cols = |l: &str, from: usize, to: usize| {
            let mut x = 0;
            let mut out = String::new();
            for c in l.chars() {
                let cw = UnicodeWidthStr::width(c.to_string().as_str());
                if x >= from && x + cw <= to {
                    out.push(c);
                }
                x += cw;
            }
            out
        };
        let (tw, bw) = (s.tree.width as usize, s.board_pane.width as usize);
        let mid = |l: &str| cols(l, tw, w as usize - bw);
        s.warn("알림 자리 시험");
        assert_eq!(s.transcript_pad_top, 1, "기본 1 (2026-11-14)");
        s.transcript_pad_top = 0;
        let base = screen(&mut s, w, h);
        let base_h = s.body_view().height;
        let base: Vec<&str> = base.lines().collect();
        let notice_row = |ls: &[&str]| ls.iter().position(|l| l.contains("알림 자리 시험"));
        assert!(!mid(base[0]).trim().is_empty(), "여백 0: 대화 창 첫 줄이 화면 맨 위\n{}", base.join("\n"));
        s.transcript_pad_top = 1;
        let scr = screen(&mut s, w, h);
        let lines: Vec<&str> = scr.lines().collect();
        assert!(mid(lines[0]).trim().is_empty(), "여백 1: 가운데 칸 맨 위 줄은 빈 줄\n{scr}");
        assert_eq!(mid(lines[1]), mid(base[0]), "대화 창 첫 줄이 한 줄 내려온다\n{scr}");
        assert_eq!(s.body_view().height, base_h - 1, "스크롤 계산(본문 높이)도 여백 뺀 높이");
        assert_eq!(cols(lines[0], 0, tw), cols(base[0], 0, tw), "트리는 위 끝까지 그대로\n{scr}");
        assert!(cols(lines[0], w as usize - bw, w as usize).starts_with("┌ 맥락 보드"), "보드도 위 끝까지\n{scr}");
        assert_eq!(lines[h as usize - 5..], base[h as usize - 5..], "입력창·머리줄·안내 줄은 그대로\n{scr}");
        assert_eq!(notice_row(&lines), notice_row(&base).map(|r| r + 1), "알림 창도 대화 창과 같이 내려온다\n{scr}");
        // 범위 끝 3, 낮은 화면: 대화 창에 3줄은 남기고 여백을 줄인다
        s.transcript_pad_top = 3;
        screen(&mut s, w, h);
        assert_eq!(s.body_view().height, base_h - 3);
        s.transcript_pad_top = 0;
        screen(&mut s, w, 10);
        let low_h = s.body_view().height;
        assert!((4..6).contains(&low_h), "낮은 화면의 여백 0 본문 높이 {low_h}");
        s.transcript_pad_top = 3;
        screen(&mut s, w, 10);
        // 대화 창 3줄과 에이전트 줄 자리 1줄을 늘 남긴다: 턴이 시작해 에이전트 줄이 생겨도 여백이 흔들리지 않는다 (검토 R5)
        assert_eq!(s.body_view().height, 4, "여백은 대화 창 3줄 + 에이전트 줄 자리를 남길 만큼만");
        s.transcript_pad_top = 0;
        screen(&mut s, w, 6);
        let tiny_h = s.body_view().height;
        s.transcript_pad_top = 3;
        screen(&mut s, w, 6);
        assert_eq!(s.body_view().height, tiny_h, "대화 창이 3줄도 안 되면 여백 없음");
    }

    #[test]
    fn context_board_docked_floating_rows_and_edit_box() {
        // 화면 시험은 한국어로 (ADR-0028 결정 5). 기본 칸 이름은 글 언어(lang)를 따른다
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        use crate::board::tests::item;
        use crate::keymap::Action;
        use porchr_proto::{Board, BoardKind, ToolCall, ToolCallStatus};
        let mut s = state_with("multiturn", false);
        // 둘째 턴의 사용자 블록에 결정 하나, 자세히 있는 할 일 하나, 끝난 할 일, 손으로 더한 메모
        let second = s.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::User { .. })).nth(1).map(|(i, _)| i).unwrap();
        let mut todo = item("b2", BoardKind::Todo, "MCP 서버 붙이기", false, None);
        todo.detail = Some("stdio로 코어 소켓에".into());
        s.set_board(Board {
            items: vec![
                item("b1", BoardKind::Decision, "권한 모드는 settings.json을 따른다", false, Some(s.transcript.seqs[second])),
                todo,
                item("b3", BoardKind::Todo, "문서 읽기", true, Some(s.transcript.seqs[0])),
                item("b4", BoardKind::Note, "손으로 더한 메모", false, None),
            ],
            ..Default::default()
        });
        s.handle(Action::BoardToggle);
        let scr = screen(&mut s, 140, 24);
        let lines: Vec<&str> = scr.lines().collect();
        // 화면 104칸 뒤 (보드 자리). 넓은 글자는 두 칸
        let right = |l: &str| {
            let mut w = 0;
            l.chars().skip_while(|c| {
                let skip = w < 140 - 36;
                w += UnicodeWidthStr::width(c.to_string().as_str());
                skip
            }).collect::<String>()
        };
        assert!(right(lines[0]).starts_with("┌ 맥락 보드 4 "), "보드는 오른쪽, 화면 맨 위부터\n{scr}");
        assert!(right(lines[23]).starts_with("└"), "화면 맨 아래까지\n{scr}");
        assert!(right(lines[1]).starts_with("│❯▾ 결정 1"), "커서는 맨 위 칸 제목\n{scr}");
        assert!(right(lines[2]).starts_with("│  ◆ 권한 모드는 settings.json을") && right(lines[2]).contains("#2"), "결정 머리표, 오른쪽에 턴\n{scr}");
        assert!(right(lines[3]).starts_with("│    따른다"), "긴 글은 감싼다\n{scr}");
        assert!(right(lines[4]).starts_with("│ ▾ 정할 것 0"), "빈 칸도 보인다\n{scr}");
        assert!(right(lines[5]).starts_with("│ ▾ 할 일 1/2"), "할 일은 끝난 수/모두\n{scr}");
        assert!(right(lines[6]).starts_with("│  ○ MCP 서버 붙이기") && right(lines[7]).starts_with("│    stdio로 코어 소켓에"), "자세히는 아래에\n{scr}");
        assert!(right(lines[8]).starts_with("│  ✓ 문서 읽기") && right(lines[8]).contains("#1"), "끝난 것은 칸 맨 아래\n{scr}");
        assert!(right(lines[10]).starts_with("│  · 손으로 더한 메모") && !right(lines[10]).contains('#'), "손으로 더한 것은 턴이 없다\n{scr}");
        assert!(header_of(&scr, "9da9b80e").0 == 22 && !lines[22].starts_with('│'), "머리줄은 가운데 칸 안\n{scr}");
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 140, "넘친 줄: {line}");
        }
        // p: 대화 창을 그 블록으로 (막대), 보드에 남는다
        s.handle(Action::BoardDown);
        s.handle(Action::BoardPreview);
        let scr = screen(&mut s, 140, 24);
        assert!(scr.contains("▌ ❯ 암호가 뭐였지?"), "미리 보기 블록에 막대\n{scr}");
        assert_eq!(s.focus, WinName::BOARD);
        // a: 더하기 창 (가운데 위쪽, 커서 칸)
        s.handle(Action::BoardAdd);
        s.board_edit.as_mut().unwrap().input.set_text("새 결정\n자세히 줄");
        let scr = screen(&mut s, 140, 24);
        assert!(scr.contains("┌ 보드 + 결정 ") && scr.contains("│ 새 결정") && scr.contains("│ 자세히 줄"), "{scr}");
        assert!(scr.contains("Enter 저장 · Tab 칸"), "{scr}");
        s.board_edit = None;
        // 트리 + 보드 + 60칸이 안 들어가면 오른쪽에 떠 있는 창. 보드에 있을 때만 보이고 나가면 닫힌다
        s.tree.open = true;
        let scr = screen(&mut s, 120, 24);
        assert!(s.board_floating(), "32 + 36 + 60 > 120");
        assert!(scr.lines().next().unwrap().contains("┌ 맥락 보드 4"), "{scr}");
        s.handle(Action::WindowLeft);
        assert!(!s.board_pane.open);
        assert!(!screen(&mut s, 120, 24).contains("맥락 보드"));
        // 보드를 읽지 못했으면 까닭을 보인다
        s.tree.open = false;
        s.board = None;
        s.board_err = Some("맥락 보드를 읽지 못했다".into());
        s.handle(Action::BoardToggle);
        assert!(screen(&mut s, 140, 24).contains("맥락 보드를 읽지 못했다"));
        // 대화의 보드 도구 호출은 결과 줄 없이 한 줄 (펴면 다른 도구처럼)
        let mut s = state_with("multiturn", false);
        let tc = ToolCall {
            tool_call_id: "toolu_b".into(),
            title: "보드 + 결정: 시험은 pytest로".into(),
            name: Some("mcp__porchr__board_add".into()),
            kind: None,
            status: Some(ToolCallStatus::Completed),
            content: vec![porchr_proto::ToolCallContent::Content { content: porchr_proto::ContentBlock::text("더했다: b1 (decision)") }],
            locations: vec![],
            raw_input: None,
            raw_output: None,
            meta: None,
        };
        push(&mut s, EventBody::ToolCall(tc));
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("✓ 보드 + 결정: 시험은 pytest로"), "{scr}");
        assert!(!scr.contains("더했다: b1"), "결과 줄이 없다\n{scr}");
    }

    #[test]
    fn board_jump_or_preview_keeps_the_view_while_typing() {
        use crate::board::tests::item;
        use crate::keymap::Action;
        use porchr_proto::{Board, BoardKind};
        let mut s = state_with("multiturn", false);
        s.set_board(Board { items: vec![item("b1", BoardKind::Decision, "암호는 바나나", false, Some(s.transcript.seqs[0]))], ..Default::default() });
        // 낮은 화면: 대화가 넘쳐서 맨 아래(둘째 턴)만 보인다
        let first = "❯ 암호는 '바나나'야";
        assert!(!screen(&mut s, 140, 12).contains(first));
        // p로 미리 보고 입력창으로 가서 써도 그 블록이 그대로 보인다 (막대도)
        s.handle(Action::BoardToggle);
        s.handle(Action::BoardDown);
        s.handle(Action::BoardPreview);
        assert!(screen(&mut s, 140, 12).contains(&format!("▌ {first}")));
        s.handle(Action::WindowLeft);
        assert_eq!(s.focus, WinName::INPUT);
        s.input.insert_str("보드를 보며 쓰는 중");
        let scr = screen(&mut s, 140, 12);
        assert!(scr.contains(&format!("▌ {first}")) && scr.contains("보드를 보며 쓰는 중"), "입력창으로 가도 미리 본 블록에 남는다\n{scr}");
        // 대화 창에 들어가면 그 블록으로 (미리 보기는 끝)
        s.set_focus(WinName::TRANSCRIPT);
        assert_eq!((s.selected, s.peek), (0, None));
        // Enter로 원래 메시지에 간 뒤 입력창으로 가도 그 자리를 지킨다
        s.set_focus(WinName::BOARD);
        s.handle(Action::BoardOpen);
        screen(&mut s, 140, 12);
        s.set_focus(WinName::INPUT);
        let scr = screen(&mut s, 140, 12);
        assert!(scr.contains(first) && !s.body_follow, "Enter 뒤 입력창으로 가도 화면이 맨 아래로 가지 않는다\n{scr}");
        // 보내면 다시 맨 아래 (새 답을 따라간다)
        assert!(matches!(s.handle(Action::Submit), Some(crate::state::Effect::Prompt(_))));
        let scr = screen(&mut s, 140, 12);
        assert!(!scr.contains(first) && s.body_follow, "보내면 맨 아래로\n{scr}");
    }

    #[test]
    fn setup_window_lists_three_without_a_choice_and_shows_the_agent_warning() {
        use porchr_proto::{AgentSetup, AgentWarning, PermissionChoice};
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut s = state_with("multiturn", false);
        let c = |choice: &str, d: &str| PermissionChoice { choice: choice.into(), mode: choice.into(), description: d.into(), agent_warning: None };
        let mut info = AgentSetup {
            agent: "claude".into(),
            choices: vec![
                c("manual", "묻는다"),
                c("auto", "따져 본다"),
                PermissionChoice {
                    agent_warning: Some(AgentWarning {
                        source: "Claude Code 2.1.319 bypass 경고 창".into(),
                        title: "WARNING: Claude Code running in Bypass Permissions mode".into(),
                        lines: vec!["This mode should only be used in a sandboxed container/VM.".into()],
                        url: Some("https://code.claude.com/docs/en/security".into()),
                    }),
                    ..c("bypass", "묻지 않는다")
                },
            ],
            answer: None,
            config_value: None,
            effective: None,
            needs_choice: true,
            errors: vec![],
        };
        s.setup.show(info.clone(), true);
        let scr = screen(&mut s, 100, 34);
        assert!(scr.contains("┌ 처음 실행 · 권한 모드 "), "{scr}");
        assert!(scr.contains("claude를 어떤 권한 모드로 띄울까"), "{scr}");
        let at = |t: &str| scr.lines().position(|l| l.contains(t)).unwrap_or_else(|| panic!("{t} 없음\n{scr}"));
        assert!(at("1. manual  묻는다") < at("2. auto  따져 본다") && at("2. auto") < at("3. bypass  묻지 않는다"), "manual → auto → bypass\n{scr}");
        assert!(at("3. bypass") < at("WARNING: Claude Code") && at("WARNING") < at("sandboxed container/VM"), "bypass 아래에 경고 원문\n{scr}");
        assert!(scr.contains("Claude Code 2.1.319 bypass 경고 창에서 그대로 옮겼다"), "{scr}");
        // (뒤 대화 창의 사용자 글 머리표 ❯는 빼고 본다)
        let choices: Vec<&str> = scr.lines().filter(|l| l.contains(". manual") || l.contains(". auto") || l.contains(". bypass")).collect();
        assert!(choices.len() == 3 && !choices.iter().any(|l| l.contains('❯')), "처음에는 고른 줄이 없다\n{scr}");
        assert!(scr.contains("나중에 바꾸기: porchr setup"), "키가 없으면 CLI만 (내장 키맵)\n{scr}");
        assert!(scr.contains("Esc 다음에 다시"), "{scr}");
        s.setup.key(&KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
        let scr = screen(&mut s, 100, 34);
        assert!(scr.contains("❯ 2. auto"), "{scr}");
        info.answer = Some("auto".into());
        info.config_value = Some("plan".into());
        s.setup.show(info, false);
        let scr = screen(&mut s, 100, 34);
        assert!(scr.contains("2. auto (지금)"), "지금 답\n{scr}");
        assert!(scr.contains("설정 파일 값(plan)이 이긴다"), "설정 파일이 이기면 맨 위에\n{scr}");
        let scr = screen(&mut s, 60, 12);
        assert!(scr.contains("Esc 다음에 다시"), "낮은 화면에서도 바닥 안내는 남는다\n{scr}");
        // 검토 R4: 다 보이지 않으면 고르지 못하게. 덜 중요한 줄(안내 글·빈 줄·나중에 바꾸기)부터 뺀다
        let need_full = {
            let scr = screen(&mut s, 100, 40);
            assert!(!s.setup.too_small && scr.contains("porchr가 띄우는 claude"), "{scr}");
            scr.lines().filter(|l| l.contains('│')).count()
        };
        let scr = screen(&mut s, 100, need_full as u16 - 1);
        assert!(!s.setup.too_small, "조금 낮으면 안내 글을 빼고 다 보인다\n{scr}");
        assert!(!scr.contains("porchr가 띄우는 claude") && scr.contains("3. bypass") && scr.contains("sandboxed container/VM") && scr.contains("Esc 다음에 다시"), "{scr}");
        let scr = screen(&mut s, 100, 8);
        assert!(s.setup.too_small, "셋과 경고가 다 들어가지 않으면\n{scr}");
        assert!(scr.contains("창이 작아서") && scr.contains("Esc 다음에 다시"), "까닭과 Esc 안내\n{scr}");
        s.setup.key(&KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE));
        assert_eq!(s.setup.key(&KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), crate::setup::KeyOut::Handled, "잘린 bypass를 고르지 못한다");
        s.setup.info.as_mut().unwrap().errors = vec!["답 파일을 읽지 못했다".into()];
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("답 파일을 읽지 못했다"), "읽지 못한 것을 보인다\n{scr}");
    }
}
