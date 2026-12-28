//! 그리기. 에이전트 글과 생각은 Markdown으로 그린다 (markdown.rs).
//! 색은 이름표로 칠한다 (`hl(Hl::…)`, theme.rs). 기본 테마 `terminal`은 터미널의 ANSI 색이라 터미널 테마를 따른다.
//! 아이콘은 icons.rs (`plain`·`nerd`)

use crate::ask::{AskState, Row, TextPurpose};
use crate::describe::{first_line, shorten, ToolView};
use crate::keymap::WinName;
use crate::model::{flow_gate, held_from, permission_text, question_fields, Ask, Item, MessageItem, OutputItem, PermissionItem, QuestionItem, ToolItem};
use crate::state::UiState;
use crate::icons::{self, Icon};
use crate::theme::{hl, Hl};
use crate::body::{BodyBuilder, FLASH};
use std::collections::HashMap;
use std::rc::Rc;
use crate::input::Mark;
use crate::decor::{Kind, Out};
use crate::wrap::{str_width, wrap, wrap_joints, ScreenRow};
use porchr_proto::{
    AgentOutputKind,
    Decision, ElicitationAction, ElicitationProperty, PermissionOptionKind, PlanEntryStatus, SessionMessageKind, SessionState, ToolCallStatus, ToolCallUpdate,
};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block as Panel, Clear, Padding, Paragraph};
use ratatui::Frame;

/// 입력창과 그 아래 머리줄을 합친 높이는 화면 세로의 이만큼(%)까지
const INPUT_AREA_MAX_PERCENT: usize = 50;
/// 입력창이 스크롤될 때 커서 위·아래에 늘 남기는 줄 수 (vim `scrolloff`)
const INPUT_SCROLLOFF: usize = 4;
/// 펼친 도구 블록에서 보여 줄 결과·diff 줄 수
const EXPANDED_MAX_LINES: usize = 30;
/// 대화 창이 이만큼 높아야 아래 창(입력창·답 창)과 한 줄 띄운다
const TRANSCRIPT_GAP_MIN_HEIGHT: u16 = 6;
/// 대화 창 위 여백(`porchr.opt.transcript_padding_top`)을 둬도 대화 창에 이만큼은 남긴다. 모자라면 여백을 줄인다
const TRANSCRIPT_PAD_MIN_ROWS: u16 = 3;
/// 진행 줄 위에 빈 줄을 두는 대화 창 높이 (진행 줄 포함, 이 높이 이하면 빈 줄 없이)
const AGENT_LINE_GAP_MIN_HEIGHT: u16 = 4;

/// 입력창의 scrolloff: 보이는 줄이 적으면 줄인다 (커서가 가운데보다 안쪽에 묶이지 않게)
pub fn input_scrolloff(rows: usize) -> usize {
    INPUT_SCROLLOFF.min(rows.saturating_sub(1) / 2)
}

/// 화면: [세션 트리 | 대화(+맨 아래 에이전트 줄) / 답 창 / 입력창 / 머리줄 / 바닥 안내 줄].
/// 머리줄은 입력창 아래에 둔다. 입력창 + 머리줄은 화면 세로의 50%까지 자란다. 플러그인 상태줄은 없다
pub fn draw(f: &mut Frame, s: &mut UiState) {
    // 그리기 전 고리(on_ui 효과)가 탭 모델만 바꿨어도 lead session window의 보기를 맞춘다 (porchr#51)
    s.sync_lead();
    s.link_cells.clear();
    s.click_rows.clear();
    s.anim_due = None;
    // 테마·이름표가 바뀌었으면(테마 고르기, 플러그인 `porchr.hl.set`) 그린 Markdown을 다시 그린다
    if s.theme_gen != crate::theme::generation() {
        s.theme_gen = crate::theme::generation();
        s.md_cache_clear();
    }
    draw_frame(f, s);
    publish_images(f.buffer_mut(), s);
    publish_links(f.buffer_mut(), s);
    compose_hangul(f.buffer_mut());
    // 꾸미기 고리가 그리는 중에 낸 알릴 것 (오류: 그 고리는 빠졌다, 주의: 꾸미기 함수 안에서 부른 동작을 버렸다). 알리고 바로 다시 그린다
    // (알림 창이 보이게). 오래 쓰지 않은 꾸밈은 버린다
    let notes = s.decor.take_notes();
    if !notes.is_empty() {
        for (warn, msg) in notes {
            if warn {
                s.warn(msg);
            } else {
                s.error(msg);
            }
        }
        s.anim_due = Some(std::time::Instant::now());
    }
    s.decor.end_frame();
}

/// 대화 창·플러그인 창의 링크 칸을 적는다: 클릭으로 열 칸(`UiState::link_map`, linkopen.rs)과, OSC 8을 켰으면 백엔드에도
/// (hyperlink.rs). 그 창을 그린 뒤 떠 있는 창(알림·목록·which-key 등)이 덮은 칸은 뺀다: 그린 때의 칸과 지금 칸이 다르면 덮인 것이다.
/// 넓은 글자의 뒤 칸(그린 때 같은 링크의 넓은 글자 바로 뒤)은 앞 칸을 따른다: 그 칸은 빈 칸이라 떠 있는 창의 빈 칸이 덮어도 달라
/// 보이지 않는다. 뒤 칸은 클릭으로 열 칸에는 두고 OSC 8에서는 뺀다 (앞 칸이 덮는다: ratatui가 그 칸을 내보내지 않는다)
fn publish_links(buf: &ratatui::buffer::Buffer, s: &mut UiState) {
    use unicode_width::UnicodeWidthStr;
    let cells = std::mem::take(&mut s.link_cells);
    // 한 링크의 칸은 x 차례로 적는다 (record_links·플러그인 창 조각): 바로 앞 기록이 같은 링크의 왼쪽 넓은 글자면 그것이 앞 칸
    // (같은 자리에 뒤에 뜬 창의 기록이 있어도 섞이지 않는다)
    let lead = |i: usize| {
        let ((x, y), k, _) = &cells[i];
        i.checked_sub(1).filter(|&j| {
            let ((px, py), pk, pc) = &cells[j];
            py == y && px + 1 == *x && pk == k && pc.symbol().width() > 1
        })
    };
    let kept = |i: usize| buf.cell(cells[i].0) == Some(&cells[i].2);
    let mut map: std::collections::HashMap<(u16, u16), (std::sync::Arc<crate::hyperlink::LinkKey>, bool)> = std::collections::HashMap::new();
    for i in 0..cells.len() {
        let half = lead(i);
        if kept(i) && half.is_none_or(kept) {
            map.insert(cells[i].0, (cells[i].1.clone(), half.is_some()));
        }
    }
    s.link_map = map.iter().map(|(p, (k, _))| (*p, k.clone())).collect();
    let Some(shared) = s.hyperlinks.as_ref() else { return };
    if let Ok(mut m) = shared.lock() {
        *m = map.into_iter().filter(|(_, (_, half))| !half).map(|(p, (k, _))| (p, k)).collect();
    }
}

/// 창 하나에 그림을 놓은 칸 (`stamp_images`). 다 그린 뒤 그 칸이 그때 그대로면(뒤에 그린 떠 있는 창 등이 덮지 않았으면) 그림이 보인다
#[derive(Debug, Clone)]
pub struct ImageStamp {
    key: u64,
    pic: std::sync::Arc<crate::graphics::Picture>,
    z: i32,
    bx: i32,
    by: i32,
    cols: u16,
    rows: u16,
    src: crate::graphics::Src,
    id: u32,
    /// 적은 층 (`UiState::stamp_layer`): 떠 있는 창이 제 그림·배경으로 다시 표식을 단 칸은 그 아래층 그림에서 빠진다 (같은 빈 칸에 같은 표식이면
    /// 칸 맞대기로는 덮인 것을 모른다)
    layer: u32,
    /// 칸과 그때의 칸: 글 위 그림(z ≥ 0)은 엔진이 쓴 자리 글자(바로 놓기는 그림마다 다른 표식), 글 아래 그림은 창이 그린 칸에 `skip`
    /// 표식을 단 것 (뒤에 뜬 창이 같은 빈 칸을 그려도 그 창은 칸을 지우며(`Clear`) 표식을 떼니 덮인 것을 안다. 다 그린 뒤 뗀다)
    cells: Vec<((u16, u16), ratatui::buffer::Cell)>,
}

/// 그림 칸 하나: 자리 글자 (글자색 = 그림 번호의 아래 바이트), 바탕은 창 것 그대로, 글자 꾸밈·밑줄색은 지운다 (밑줄색은 놓기 번호로 읽힌다)
fn placeholder_cell(cell: &mut ratatui::buffer::Cell, row: u16, col: u16, id: u32) {
    cell.set_symbol(&crate::graphics::placeholder(row, col, crate::graphics::high_byte(id)));
    cell.set_fg(Color::Indexed(crate::graphics::low_byte(id)));
    cell.modifier = Modifier::empty();
    cell.underline_color = Color::Reset;
    // 같은 창의 글 아래 그림이 단 표식을 뗀다 (남으면 다 그린 뒤 맞대기에서 덮인 것으로 보여 표식이 터미널로 나간다)
    cell.skip = false;
}

/// 빈 칸 (바탕은 그대로): 못 그리는 터미널의 빈 상자, 바로 놓은 글 위 그림의 밑 칸
fn blank_cell(cell: &mut ratatui::buffer::Cell) {
    cell.set_symbol(" ");
    cell.set_fg(Color::Reset);
    cell.modifier = Modifier::empty();
    cell.underline_color = Color::Reset;
    cell.skip = false;
}

/// 글 위 그림이 덮는 줄의 가장자리: 상자 왼쪽 바로 앞 칸이 넓은 글자면(뒤 반이 상자 첫 칸) 빈 칸으로, 상자 끝 칸이 넓은 글자의 앞 반이면
/// 그 뒤 칸도 빈 칸으로 (ratatui는 넓은 글자의 뒤 칸을 내보내지 않아 그림 첫 칸이 빠지거나 반쪽 글자가 남는다)
fn clear_wide_edges(buf: &mut ratatui::buffer::Buffer, y: u16, x0: u16, x1: u16) {
    use unicode_width::UnicodeWidthStr;
    let wide = |b: &ratatui::buffer::Buffer, x: u16| b.cell((x, y)).is_some_and(|c| c.symbol().width() > 1);
    if x0 > 0 && wide(buf, x0 - 1) {
        if let Some(c) = buf.cell_mut((x0 - 1, y)) {
            blank_cell(c);
        }
    }
    if x1 > x0 && wide(buf, x1 - 1) {
        if let Some(c) = buf.cell_mut((x1, y)) {
            blank_cell(c);
        }
    }
}

/// 이 창(`inner` = 틀 안 글 칸)에 놓은 그림의 칸을 적는다 (image_api.rs 놓기 → graphics.rs 맞추기). 창을 다 그린 뒤에 부른다.
/// 글 위 그림: tmux 안이면 자리 글자를 쓰고, 바로 놓으면 표식(자리 글자)을 썼다가 다 그린 뒤 빈 칸으로 (`publish_images`), 못 그리면 빈 칸.
/// 글 아래 그림: 그릴 수 있을 때 (`Gfx::under_text`: 바로 놓기, tmux 안 닻 상대 놓기) 창이 그린 칸을 적어 둔다
fn stamp_images(f: &mut Frame, s: &mut UiState, win: WinName, inner: Rect) {
    use crate::graphics::{Mode, MAX_CELLS};
    if inner.area() == 0 || !s.images.borrow().has_placements() {
        return;
    }
    let (mode, under) = s.gfx.lock().map(|g| g.drawing()).unwrap_or_default();
    let cell = crate::graphics::cell();
    let images = s.images.clone();
    let im = images.borrow();
    for p in im.placements().filter(|p| p.win == win) {
        let room = |len: Option<crate::image_api::Len>, whole: u16, at: i32| len.map(|l| l.of(whole)).unwrap_or_else(|| (whole as i32 - at).clamp(0, u16::MAX as i32) as u16).min(MAX_CELLS);
        // 상자 자리 (창 글 칸 기준): 그림 상자(float)는 대화 글 줄에 붙어 스크롤을 따른다 (`transcript_rows`가 놓은 줄), 오른쪽은 창 끝, 왼쪽은 블록 여백 2칸 뒤
        let (row, col, w, h) = match p.float {
            Some(side) if win == WinName::TRANSCRIPT => {
                let Some(b) = s.flow_boxes.iter().find(|b| b.key == p.id) else { continue };
                let top = s.wins.view(WinName::TRANSCRIPT).top as i32;
                let col = match side {
                    crate::boxflow::Side::Left => 2,
                    crate::boxflow::Side::Right => inner.width as i32 - b.cols as i32,
                };
                (b.top as i32 - top, col, (b.cols as u16).min(MAX_CELLS), (b.rows as u16).min(MAX_CELLS))
            }
            Some(_) => continue,
            None => (p.row, p.col, room(p.width, inner.width, p.col), room(p.height, inner.height, p.row)),
        };
        let fit = crate::graphics::fit(p.fit, w, h, cell, p.pic.width, p.pic.height);
        if fit.cols == 0 || fit.rows == 0 {
            continue;
        }
        let bx = inner.x as i32 + col + fit.dx as i32;
        let by = inner.y as i32 + row + fit.dy as i32;
        let (x0, x1) = (bx.max(inner.x as i32), (bx + fit.cols as i32).min((inner.x + inner.width) as i32));
        let (y0, y1) = (by.max(inner.y as i32), (by + fit.rows as i32).min((inner.y + inner.height) as i32));
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let above = p.z >= 0;
        // 아직 푸는 중(GIF·JPEG·WebP, image_api.rs): 그리지 못하는 터미널처럼 (글 위 그림은 빈 상자, 글 아래 그림은 없다). 다 풀면 깨워 다시
        // 그린다. 못 푼 그림은 놓기가 없는 것처럼 (빈 상자가 글을 가리지 않게)
        if p.pic.failed() {
            continue;
        }
        let mode = if p.pic.ready_to_draw() { mode } else { Mode::None };
        let id = match (mode, above) {
            (Mode::Tmux, true) => {
                // fill·cover는 상자 비율로 잘라 늘여 보낸다. contain도 상자 픽셀보다 큰 그림은 비율을 지켜 상자 안으로 줄여 보낸다 (늘이지 않는다):
                // passthrough가 짧을수록 tmux가 넘친 출력을 버릴 때 덜 잃는다 (graphics.rs 모듈 설명)
                let (cw, ch) = if cell.0 == 0 || cell.1 == 0 { crate::graphics::DEFAULT_CELL } else { cell };
                let big = p.pic.width > fit.cols as u32 * cw as u32 || p.pic.height > fit.rows as u32 * ch as u32;
                let shape = match p.fit {
                    crate::graphics::Fit::Contain if big => crate::graphics::Shape::Shrink,
                    crate::graphics::Fit::Contain => crate::graphics::Shape::Whole,
                    _ => crate::graphics::Shape::Cut(fit.src),
                };
                s.gfx.lock().map(|mut g| g.tmux_id(p.pic.uid, fit.cols, fit.rows, shape)).unwrap_or(0)
            }
            // tmux 안 글 아래 그림: 그림 전체를 보내고 보이는 직사각형마다 잘라 닻에 놓는다 (`publish_images`가 닻 칸을 고른다)
            (Mode::Tmux, false) if under => s.gfx.lock().map(|mut g| g.tmux_under_id(p.pic.uid)).unwrap_or(0),
            // 바로 놓기: 그림마다 다른 표식 (같은 자리에 겹친 두 그림이 서로 가린 것을 알게)
            (Mode::Kitty, _) => {
                let n = s.image_stamps.len() as u32;
                ((n % 255) + 1) << 24 | ((n / 255) % 255 + 1)
            }
            (Mode::None, true) => {
                for y in y0..y1 {
                    clear_wide_edges(f.buffer_mut(), y as u16, x0 as u16, x1 as u16);
                    for x in x0..x1 {
                        if let Some(c) = f.buffer_mut().cell_mut((x as u16, y as u16)) {
                            blank_cell(c);
                        }
                    }
                }
                continue;
            }
            // 글 아래 그림을 그리지 않는 곳 (못 그리는 터미널, 상대 놓기를 모르는 바깥 터미널의 tmux 안)
            _ => continue,
        };
        let mut cells = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
        for y in y0..y1 {
            if above {
                clear_wide_edges(f.buffer_mut(), y as u16, x0 as u16, x1 as u16);
            }
            for x in x0..x1 {
                let Some(c) = f.buffer_mut().cell_mut((x as u16, y as u16)) else { continue };
                if above {
                    placeholder_cell(c, (y - by) as u16, (x - bx) as u16, id);
                } else {
                    c.skip = true;
                }
                cells.push(((x as u16, y as u16), c.clone()));
            }
        }
        s.image_stamps.push(ImageStamp { key: p.id, pic: p.pic.clone(), z: p.z, bx, by, cols: fit.cols, rows: fit.rows, src: fit.src, id, layer: s.stamp_layer, cells });
    }
}

/// 배경 한 조각 (background.rs): `boxr`(화면 배경은 화면 전체, 창 배경은 그 창)에 맞춘 그림 중 `area` 안이고 `holes`에 들지 않는 칸을 적는다.
/// 글 아래 그림과 같은 길이라(`stamp_images`) 그 길을 그릴 수 있을 때만: 칸에 표식을 달고, 다 그린 뒤 그대로인 칸만 보인다. 같은 번호의 조각은
/// `publish_images`가 놓기 하나로 합친다 (그래서 같은 번호는 같은 `z`로). 자리 글자를 쓰지 않으니 상자 한 변 297칸 한도가 없다
#[allow(clippy::too_many_arguments)]
fn stamp_bg(f: &mut Frame, s: &mut UiState, key: u64, pic: &std::sync::Arc<crate::graphics::Picture>, fit: crate::graphics::Fit, boxr: Rect, area: Rect, holes: &[Rect], z: i32) {
    use crate::graphics::Mode;
    let (mode, under) = s.gfx.lock().map(|g| g.drawing()).unwrap_or_default();
    // 아직 푸는 중이거나 못 푼 그림은 배경 없이 (다 풀면 깨워 다시 그린다)
    if !matches!((mode, under), (Mode::Kitty, _) | (Mode::Tmux, true)) || !pic.ready_to_draw() {
        return;
    }
    let fitted = crate::graphics::fit(fit, boxr.width, boxr.height, crate::graphics::cell(), pic.width, pic.height);
    if fitted.cols == 0 || fitted.rows == 0 {
        return;
    }
    let (bx, by) = (boxr.x + fitted.dx, boxr.y + fitted.dy);
    let shown = Rect { x: bx, y: by, width: fitted.cols, height: fitted.rows }.intersection(area).intersection(f.area());
    let mut cells = Vec::with_capacity(shown.area() as usize);
    for y in shown.y..shown.y + shown.height {
        for x in shown.x..shown.x + shown.width {
            if holes.iter().any(|h| h.contains(Position::new(x, y))) {
                continue;
            }
            let Some(c) = f.buffer_mut().cell_mut((x, y)) else { continue };
            c.skip = true;
            cells.push(((x, y), c.clone()));
        }
    }
    if cells.is_empty() {
        return;
    }
    // tmux 안 닻 번호는 보일 칸이 있을 때만 받는다 (받으면 그 그림을 이 프레임에 쓴 것으로 적는다: 보내지 않을 그림이면 안 보낸 것으로 남는다)
    let id = match mode {
        Mode::Tmux => s.gfx.lock().map(|mut g| g.tmux_under_id(pic.uid)).unwrap_or(0),
        _ => 0,
    };
    s.image_stamps.push(ImageStamp { key, pic: pic.clone(), z, bx: bx as i32, by: by as i32, cols: fitted.cols, rows: fitted.rows, src: fitted.src, id, layer: s.stamp_layer, cells });
}

/// 붙은 창을 다 그린 뒤 화면 배경과 붙은 창의 창 배경 (`docked` = 창, 자리, 틀 안 글 칸). 창 배경이 있는 창(테두리까지 또는 틀 안)과 배경 없음인
/// 창, 엔진이 띄운 것(`overlays`)은 화면 배경에서 뺀다. 테두리·창 사이 빈 줄은 어느 창의 칸도 아니라 화면 배경이다
fn stamp_backgrounds(f: &mut Frame, s: &mut UiState, full: Rect, docked: &[(WinName, Rect, Rect)], overlays: &[Rect]) {
    use crate::background::{Pick, Value};
    let images = s.images.clone();
    s.bg_holes.clear();
    let (screen, wins, holes) = {
        let im = images.borrow();
        let pick = Pick::new(&im.backgrounds);
        if pick.is_empty() {
            return;
        }
        let mut holes: Vec<Rect> = overlays.to_vec();
        let mut wins = vec![];
        for &(name, rect, inner) in docked {
            // lead가 아닌 session window는 대화 창(`transcript`)의 창 배경 (porchr#51)
            let look = if crate::splits::session_id(name).is_some() { WinName::TRANSCRIPT } else { name };
            match pick.window(look.name(), false) {
                Value::Screen => {}
                Value::None => holes.push(rect),
                Value::Image { pic, fit, border } => {
                    let area = if border { rect } else { inner };
                    holes.push(area);
                    wins.push((name, pic, fit, area));
                }
            }
        }
        (pick.screen(), wins, holes)
    };
    let z = crate::background::z();
    for (name, pic, fit, area) in wins {
        stamp_bg(f, s, crate::background::win_key(name.name()), &pic, fit, area, area, overlays, z);
    }
    if let Some((pic, fit)) = screen {
        stamp_bg(f, s, crate::background::SCREEN_KEY, &pic, fit, full, full, &holes, z);
    }
    // 뒤에 그린 창 옆의 지운 칸(`stamp_drawn_bg`)도 이 구멍(입력창·none 창·제 그림이 있는 창·자동완성 메뉴)은 뺀다
    s.bg_holes = holes;
}

/// 붙은 창을 다 그린 뒤에 그린 창 하나의 배경 (그 창을 그린 뒤, 한 층 위에서). `sides`: 그 창을 그리며 양옆 한 칸도 지웠다 (`clear_rect`)
/// - 떠 있는 창: 창 배경 그림이면 그 창(테두리까지 또는 틀 안), `"screen"`이면 그 자리에 화면 배경 조각. 기본(`None`)은 없다. 배경이 있으면
///   테두리를 덮지 않는 틀 안 그림의 테두리와, 지운 양옆 한 칸(`Normal` 바탕)에는 화면 배경이 비친다. 창 자리는
///   `NormalFloat` 바탕이라 그것으로 z를 고르고(`background::z_for`), 그래서 창 자리의 화면 배경 조각은 화면 배경 놓기와 따로 (`float_screen_key`)
/// - 붙은 창을 떠 있는 창 위에 다시 그렸을 때 (`floating = false`, 답 창·확인 창·처음 실행 창): `stamp_backgrounds`가 그 창에 단 것과 같은 자리,
///   지운 양옆 한 칸은 창 밖이라 화면 배경
///
/// 양옆 한 칸의 화면 배경도 붙은 창 그림의 구멍(`bg_holes`: 입력창·none 창 …)은 뺀다
fn stamp_drawn_bg(f: &mut Frame, s: &mut UiState, name: WinName, rect: Rect, inner: Rect, floating: bool, sides: bool) {
    use crate::background::{Pick, Value, SCREEN_KEY};
    let images = s.images.clone();
    let (value, screen) = {
        let im = images.borrow();
        let pick = Pick::new(&im.backgrounds);
        if pick.is_empty() {
            return;
        }
        (pick.window(name.name(), floating), pick.screen())
    };
    let full = f.area();
    let z = crate::background::z();
    let side_holes: Vec<Rect> = std::iter::once(rect).chain(s.bg_holes.iter().copied()).collect();
    let stamp_sides = |f: &mut Frame, s: &mut UiState| {
        if let (true, Some((sp, sf))) = (sides, &screen) {
            let left = rect.x.saturating_sub(1).max(full.x);
            let right = (rect.x + rect.width + 1).min(full.x + full.width);
            let wide = Rect { x: left, y: rect.y, width: right - left, height: rect.height };
            stamp_bg(f, s, SCREEN_KEY, sp, *sf, full, wide, &side_holes, z);
        }
    };
    if !floating {
        stamp_sides(f, s);
        match value {
            Value::Image { pic, fit, border } => {
                let area = if border { rect } else { inner };
                stamp_bg(f, s, crate::background::win_key(name.name()), &pic, fit, area, area, &[], z);
                if let (false, Some((sp, sf))) = (border, &screen) {
                    stamp_bg(f, s, SCREEN_KEY, sp, *sf, full, rect, &[inner], z);
                }
            }
            Value::Screen => {
                if let Some((sp, sf)) = &screen {
                    stamp_bg(f, s, SCREEN_KEY, sp, *sf, full, rect, &[], z);
                }
            }
            Value::None => {}
        }
        return;
    }
    let zf = crate::background::z_for(crate::theme::Hl::NormalFloat);
    let in_float = crate::background::float_screen_key(name.name());
    match &value {
        Value::Image { pic, fit, border } => {
            let area = if *border { rect } else { inner };
            stamp_bg(f, s, crate::background::win_key(name.name()), pic, *fit, area, area, &[], zf);
            if let (false, Some((sp, sf))) = (*border, &screen) {
                stamp_bg(f, s, in_float, sp, *sf, full, rect, &[inner], zf);
            }
        }
        Value::Screen => {
            if let Some((sp, sf)) = &screen {
                stamp_bg(f, s, in_float, sp, *sf, full, rect, &[], zf);
            }
        }
        Value::None => return,
    }
    stamp_sides(f, s);
}

/// 다 그린 뒤: 그림마다 덮이지 않은 칸을 모아 터미널 쪽(graphics.rs)에 넘긴다. 바로 놓은 글 위 그림의 표식은 빈 칸으로 바꾼다
fn publish_images(buf: &mut ratatui::buffer::Buffer, s: &mut UiState) {
    let stamps = std::mem::take(&mut s.image_stamps);
    s.stamp_layer = 0;
    // 칸마다 맨 위층 (그보다 아래층 그림은 그 칸에서 빠진다)
    let mut top: std::collections::HashMap<(u16, u16), u32> = std::collections::HashMap::new();
    for st in stamps.iter().filter(|st| st.layer > 0) {
        for (at, _) in &st.cells {
            let t = top.entry(*at).or_default();
            *t = (*t).max(st.layer);
        }
    }
    let on_top = |st: &ImageStamp, at: &(u16, u16)| top.get(at).is_none_or(|t| *t <= st.layer);
    // 글 아래 그림의 칸: 덮였나(표식이 남았나)를 본 뒤 표식을 뗀다 (떼지 않으면 ratatui가 그 칸을 내보내지 않는다)
    let under: Vec<Vec<bool>> = stamps.iter().map(|st| st.cells.iter().map(|(at, was)| st.z < 0 && buf.cell(*at) == Some(was) && on_top(st, at)).collect()).collect();
    for st in stamps.iter().filter(|st| st.z < 0) {
        for (at, _) in &st.cells {
            if let Some(c) = buf.cell_mut(*at) {
                c.skip = false;
            }
        }
    }
    let Ok(mut g) = s.gfx.lock() else { return };
    // 못 그리는 터미널, tmux 안에서 쉬는 동안 (붙은 클라이언트가 그리지 못한다: 터미널의 자료는 그대로 둔다)
    if g.drawing().0 == crate::graphics::Mode::None {
        return;
    }
    let direct = g.mode == crate::graphics::Mode::Kitty;
    let tmux = g.mode == crate::graphics::Mode::Tmux;
    let mut wants = Vec::with_capacity(stamps.len());
    for (st, under) in stamps.into_iter().zip(under) {
        let mut visible = vec![];
        for ((at, was), seen) in st.cells.iter().zip(under) {
            if seen || (st.z >= 0 && buf.cell(*at) == Some(was) && on_top(&st, at)) {
                visible.push(*at);
                if direct && st.z >= 0 {
                    if let Some(c) = buf.cell_mut(*at) {
                        blank_cell(c);
                    }
                }
            }
        }
        // 같은 번호·같은 상자의 조각은 하나로 (화면 배경의 조각들, 한 프레임에 두 번 그린 창): 터미널 놓기 번호가 겹치지 않게
        if let Some(w) = wants.iter_mut().find(|w: &&mut crate::graphics::Want| {
            w.key == st.key && w.pic.uid == st.pic.uid && (w.z, w.bx, w.by, w.cols, w.rows, w.src, w.id) == (st.z, st.bx, st.by, st.cols, st.rows, st.src, st.id)
        }) {
            w.visible.extend(visible);
            continue;
        }
        wants.push(crate::graphics::Want { key: st.key, pic: st.pic, z: st.z, bx: st.bx, by: st.by, cols: st.cols, rows: st.rows, src: st.src, visible, id: st.id });
    }
    // tmux 안 글 아래 그림이 보이면 빈 칸 하나에 닻 자리 글자를 쓴다 (graphics.rs 모듈 설명). 상대 놓기를 그 칸 기준으로 보냈을
    // 때만 쓴다 (숨은 패인·copy-mode라 못 보냈는데 닻이 옮으면 바깥 터미널이 옛 거리로 그린다: 보낼 때까지 그리지 않는다)
    // 앞 칸은 바깥 터미널이 지금 기준으로 삼는 칸부터 (못 보내는 동안 다른 칸으로 옮겼다가 그 칸이 다시 비면 그 칸으로 돌아가 그대로 그린다)
    let anchor = (tmux && wants.iter().any(|w| w.z < 0 && !w.visible.is_empty())).then(|| anchor_cell(buf, &[g.anchor_placed(), g.anchor_pick()])).flatten();
    let live = {
        let im = s.images.borrow();
        let mut live = im.live();
        live.extend(crate::background::Pick::new(&im.backgrounds).config_uids());
        live
    };
    g.frame(&wants, &live, anchor);
    if let Some(at) = anchor.filter(|at| g.anchor_placed() == Some(*at)) {
        let id = g.anchor_id();
        if let Some(c) = buf.cell_mut(at) {
            placeholder_cell(c, 0, 0, id);
        }
    }
    // tmux 안에서 이 패인이 숨어 있어 그림 자료를 못 보냈다: 1초 뒤에 다시 그려 다시 본다
    if g.has_unsent() {
        let at = std::time::Instant::now() + std::time::Duration::from_secs(1);
        s.anim_due = Some(s.anim_due.map_or(at, |d| d.min(at)));
    }
    // tmux 안에서 그림 명령을 보냈다: 때가 되면 다시 그려 tmux가 버린 양을 본다 (graphics.rs `check_discarded`)
    if let Some(at) = g.discard_due() {
        s.anim_due = Some(s.anim_due.map_or(at, |d| d.min(at)));
    }
}

/// tmux 안 글 아래 그림의 닻 칸: 다 그린 화면에서 글이 없는 빈 칸 (꾸밈 없는 " ": 자리 글자로 바꿔도 바탕만 보인다. 넓은 글자의 뒤 반이
/// 아니다: ratatui가 그 칸을 내보내지 않는다). 앞 칸들(`prev`, 차례대로) 중 그대로 빈 칸이 있으면 그 칸 (닻을 옮기면 그림을 모두 다시
/// 놓는다), 아니면 오른쪽 아래부터 왼쪽으로, 그다음 윗줄 (떠 있는 창은 보통 위·가운데·입력창 곁에 뜬다). 빈 칸이 없으면 이 프레임은
/// 그리지 않는다
pub(crate) fn anchor_cell(buf: &ratatui::buffer::Buffer, prev: &[Option<(u16, u16)>]) -> Option<(u16, u16)> {
    use unicode_width::UnicodeWidthStr;
    let blank = |x: u16, y: u16| {
        let Some(c) = buf.cell((x, y)) else { return false };
        let shown = Modifier::REVERSED | Modifier::UNDERLINED | Modifier::CROSSED_OUT;
        c.symbol() == " " && !c.skip && !c.modifier.intersects(shown) && !(x > 0 && buf.cell((x - 1, y)).is_some_and(|l| l.symbol().width() > 1))
    };
    if let Some(at) = prev.iter().flatten().find(|&&(x, y)| blank(x, y)) {
        return Some(*at);
    }
    let a = buf.area;
    (a.y..a.y + a.height).rev().find_map(|y| (a.x..a.x + a.width).rev().find(|&x| blank(x, y)).map(|x| (x, y)))
}

/// 보이는 대화 줄의 링크 칸 (`ScreenRow::links`)을 화면 칸으로 남긴다. `x0`은 줄 글이 시작하는 열(블록 여백 뒤).
/// 링크 id는 블록 번호.링크 번호 (두 줄로 나뉜 링크도 같은 id). 넓은 글자의 뒤 칸도 넣는다 (그 칸을 눌러도 연다, OSC 8에서는
/// publish_links가 뺀다)
fn record_links(buf: &ratatui::buffer::Buffer, area: Rect, y: u16, x0: u16, item: usize, links: &[crate::wrap::RowLink], out: &mut Vec<((u16, u16), std::sync::Arc<crate::hyperlink::LinkKey>, ratatui::buffer::Cell)>) {
    let right = area.x + area.width;
    for l in links {
        let key = std::sync::Arc::new(crate::hyperlink::LinkKey::new(&format!("{item}.{}", l.n), &l.url));
        let (a, b) = ((x0 as usize + l.start).min(right as usize) as u16, (x0 as usize + l.end).min(right as usize) as u16);
        for x in a..b {
            if let Some(cell) = buf.cell((x, y)) {
                out.push(((x, y), key.clone(), cell.clone()));
            }
        }
    }
}

/// 그릴 때만: 칸마다 풀어진 한글(첫소리 + 가운뎃소리 (+ 끝소리) 자모, Finder가 만든 NFD 이름 등)을 완성형(NFC)으로 합쳐 보낸다.
/// tmux 3.5a는 가운뎃소리·끝소리 자모를 한 칸씩 세어 뒤 글자가 밀린다. 폭은 같은 2칸이고,
/// 기록·복사·편집은 원래 글 그대로다 (표현만 바꾼다). 합칠 완성형이 없는 옛한글은 그대로
/// (첫소리·가운뎃소리만 현대 자모라 반만 합쳐지는 것도: 남은 끝소리를 tmux가 여전히 한 칸으로 센다)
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

/// 내장 기본 배치 (layout.rs): 가운데 칸만 위에서 아래로 [대화 칸(위 여백, 대화 창, 진행 줄) / 사이 줄 / 답 창 /
/// 입력창 + 작업 줄 + 머리줄 (화면의 50%까지) / 바닥 줄]. 아래 것이 먼저 자리를 잡고 대화 창이 남은 칸을 갖는다.
/// 진행 줄·작업 줄·머리줄·바닥 줄은 화면 플러그인의 Lua 창이다 (porchr-code statusline): 그 창이 없으면 0칸이고, 머리줄
/// 자리만 엔진의 최소 상태 한 줄이 맡는다 (`draw_status`). 플러그인 배치(`porchr.layout.set`)가 없을 때 쓴다
pub(crate) fn builtin_layout(s: &UiState, screen: Rect) -> crate::layout::Node {
    use crate::layout::{Node, Size::*};
    use crate::wins::WinName as W;
    let ask = !s.transcript.pending.is_empty() && s.ask.is_some();
    // 대화 칸: 진행 줄 위 빈 줄은 진행 줄이 보일 때만, 대화 칸이 아주 낮으면 없다 (porchr#8). 위 여백은 대화 창 3줄과 진행 줄 자리 1줄을
    // 늘 남기고 준다 (진행 줄이 숨어도 센다: 턴이 시작하고 끝날 때 여백이 흔들리지 않게)
    let region = vec![
        Node::win(W::TRANSCRIPT).min(Cells(TRANSCRIPT_PAD_MIN_ROWS)),
        Node::gap(1, AGENT_LINE_GAP_MIN_HEIGHT - 1).when_shown(vec![W::PROGRESS]),
        Node::win(W::PROGRESS).size(Cells(1)),
    ];
    let mut col = vec![Node::col(region).min(Cells(3)).pad_top(s.transcript_pad_top)];
    // 대화 창과 아래 창(입력창·답 창) 사이는 한 줄 띄운다. 대화 창이 아주 낮아지면 띄우지 않는다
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
    // 세션 트리는 화면 플러그인이 배치 함수로 놓는다: 내장 기본 배치에는 없다
    let _ = screen;
    Node::row(vec![Node::col(col).min(Cells(40))])
}

/// 지금 배치: 플러그인 배치 함수가 돌려준 나무(`porchr.layout.set`, 플러그인 API 3), 없거나 오류면 내장 기본 배치
pub(crate) fn active_layout(s: &UiState, screen: Rect) -> crate::layout::Node {
    s.panels.borrow().tree.clone().unwrap_or_else(|| builtin_layout(s, screen))
}

/// 내장 부품 창의 크기·보임을 배치에 알려 준다. 그릴 때는 원하는 크기를 셀 때 만든 것(입력창 줄, 답 창, 작업 줄)을 그대로 그리고,
/// 창 이동의 기하(`nav_layout`)도 같은 것으로 푼다 (상태를 바꾸지 않는다)
pub(crate) struct BuiltinWins<'a> {
    s: &'a UiState,
    found: Vec<(usize, usize)>,
    memo: std::collections::HashMap<(crate::wins::WinName, u16), u16>,
    input: Option<(Vec<crate::input::MarkedLine>, (usize, usize))>,
    ask: Option<AskView>,
}

impl<'a> BuiltinWins<'a> {
    pub(crate) fn new(s: &'a UiState) -> Self {
        // 찾은 곳 칠하기 (hlsearch, 치는 동안은 incsearch): 입력창 글은 짧아서 다 찾는다
        let found = s.hl_pattern().as_ref().map(|p| crate::search::find_all(s.input.text(), p)).unwrap_or_default();
        BuiltinWins { s, found, memo: Default::default(), input: None, ask: None }
    }

    /// 배치가 원하는 크기를 묻지 않은 입력창·최소판 답 창 (고정 크기 `size = 3`·`"30%"`로 놓였다): 놓인 자리 폭으로 한 번 센다.
    /// 그리기는 센 것(입력창 줄, 최소판 글)을 그대로 쓰므로 세지 않으면 자리만 있고 글이 없다. 고정 크기가 글보다 낮으면 입력창은
    /// 스크롤이 맡는다
    pub(crate) fn fill_placed(&mut self, placed: &[crate::layout::Placed]) {
        use crate::wins::WinName as W;
        for w in [W::INPUT, W::PERMISSION] {
            let Some(r) = placed.iter().find(|p| p.name == w && !p.floating && p.rect.area() > 0).map(|p| p.rect) else { continue };
            let missing = match w {
                W::INPUT => self.input.is_none(),
                _ => self.ask.is_none() && self.s.panels.borrow().win(W::PERMISSION).is_none(),
            };
            if missing {
                crate::layout::Query::content(self, w, crate::layout::Dir::Col, r.width);
            }
        }
    }
}

impl crate::layout::Query for BuiltinWins<'_> {
    fn shown(&mut self, w: crate::wins::WinName, mode: crate::layout::Mode) -> bool {
        use crate::wins::WinName as W;
        let s = self.s;
        match w {
            // 답 창 자리: 화면 플러그인의 Lua 창 (아래 Lua 창 줄), 그 이름의 창이 없으면 엔진의 최소판 답 고르기
            W::PERMISSION if s.panels.borrow().win(W::PERMISSION).is_none() => !s.transcript.pending.is_empty() && s.ask.is_some(),
            // 창 이동의 기하에서는 답 창 때문에 숨은 입력창도 그 자리에 있다
            W::INPUT => if mode == crate::layout::Mode::Nav { s.input_shown } else { s.input_visible() },
            // 머리줄 자리: 화면 플러그인의 Lua 창, 그 이름의 창이 없으면 엔진의 최소 상태 한 줄
            W::HEADER if s.panels.borrow().win(W::HEADER).is_none() => true,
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
                // 입력창 줄 수: 틀(테두리·여백, 엔진 창 설정) 안의 글 줄
                let cfg = self.s.panels.borrow().engine_frame(W::INPUT).cfg;
                let iw = (cross.saturating_sub(cfg.frame_h()) as usize).max(2);
                let paint = self.s.flash_paint(W::INPUT);
                let (lines, cur) = self.s.input.layout_paint(iw, &self.found, self.s.input_flash(), paint.as_ref());
                let n = lines.len().max(1) + cfg.frame_v() as usize;
                self.input = Some((lines, cur));
                n
            }
            W::PERMISSION if self.s.panels.borrow().win(W::PERMISSION).is_none() => {
                let v = ask_view(self.s, (cross as usize).saturating_sub(4));
                let n = v.as_ref().map(|v| v.body.len() + v.rest.len() + 2).unwrap_or(0);
                self.ask = v;
                n
            }
            W::HEADER if self.s.panels.borrow().win(W::HEADER).is_none() => 1,
            w if !w.is_builtin() => panel_content(&self.s.panels.borrow(), w, dir, cross) as usize,
            _ => 0,
        };
        let n = n.min(u16::MAX as usize) as u16;
        self.memo.insert((w, cross), n);
        n
    }

    fn focused(&self, w: crate::wins::WinName) -> bool {
        if self.s.focus == w {
            return true;
        }
        // 떠 있는 Lua 창(고르기 창)에 있으면 그 창을 연 곳(바로 앞 포커스)도 보인다: 떠 있는 트리에서 연 고르기 창
        let over = self.s.panels.borrow().win(self.s.focus).is_some_and(|x| x.cfg.float.is_some());
        over && self.s.wins.recent_first().find(|n| *n != self.s.focus) == Some(w)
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
    if screen.area() == 0 {
        return;
    }
    s.wins.screen = screen;
    let root = active_layout(s, screen);
    let (mut placed, input_lines) = {
        let mut q = BuiltinWins::new(s);
        let placed = crate::layout::resolve(&root, screen, &mut AllFocused(&mut q), crate::layout::Mode::Draw);
        q.fill_placed(&placed);
        (placed, q.input)
    };
    let (slot, _, _) = split_placed(s, &mut placed);
    s.buf_slot = slot;
    // 자동완성 메뉴를 놓을 자리 (pickers_api.rs): 그리기와 같은 셈으로 (입력창 틀 안 커서 칸, 맨 위 줄은 바꾸지 않고 본다).
    // 화면 플러그인이 그리기 전에 이 프레임의 자리를 안다. 입력창에 포커스가 있고 커서 줄이 보일 때만
    s.compl_anchor = None;
    if s.completion.is_some() && s.focus == crate::wins::WinName::INPUT {
        let r = placed.iter().find(|p| p.name == crate::wins::WinName::INPUT && !p.floating && p.rect.area() > 0).map(|p| p.rect);
        if let (Some((lines, (crow, ccol))), Some(r)) = (&input_lines, r) {
            let inner = panel_inner(&engine_cfg(s, crate::wins::WinName::INPUT), None, r, false).0;
            let top = s.input_scroll_peek(*crow, inner.height as usize, lines.len());
            if *crow >= top {
                let cursor = (inner.x + *ccol as u16, inner.y + (crow - top) as u16);
                s.compl_anchor = Some(crate::pickers_api::Anchor { cursor, first_row: cursor.1 == inner.y, input: r });
            }
        }
    }
    // relative = "cursor"인 떠 있는 창은 처음 놓을 때의 터미널 커서를 기준으로 정해 둔다 (전에는 그 창이 커서를 가지면 프레임마다 걸어갔다)
    {
        let cur = crate::hyperlink::last_cursor().map(|c| (c.x, c.y));
        let mut p = s.panels.borrow_mut();
        let names: Vec<crate::wins::WinName> = p.wins().iter().filter(|w| w.cursor_anchor.is_none() && w.cfg.float.as_ref().is_some_and(|f| f.relative == crate::panel::Relative::Cursor)).map(|w| w.name).collect();
        // 지난 프레임에 커서가 없었으면 정하지 않고 다음 프레임에 다시 (그동안은 화면 기준)
        for n in names.into_iter().filter(|_| cur.is_some()) {
            if let Some(w) = p.win_mut(n) {
                w.cursor_anchor = cur;
            }
        }
    }
    // 엔진 창의 자리 크기 (입력창을 끄거나 답 창이 뜨면 0: 진행 줄이 모드를 보인다)
    s.engine_sizes = [crate::wins::WinName::INPUT, crate::wins::WinName::TRANSCRIPT, crate::wins::WinName::PERMISSION]
        .into_iter()
        .map(|n| (n, placed.iter().find(|p| p.name == n).map(|p| (p.rect.width, p.rect.height)).unwrap_or((0, 0))))
        .collect();
    // 엔진 창의 화면 자리와 틀 안 (`porchr.win.get_view("transcript")`: 알림 창은 대화 창 글 칸 오른쪽 위에 뜬다). 대화를 보이는 window가
    // 없으면(canvas만 보인다) 대화 창 자리는 buffer 자리 전체
    {
        let rects: Vec<(crate::wins::WinName, Rect, Rect)> = [crate::wins::WinName::INPUT, crate::wins::WinName::TRANSCRIPT]
            .into_iter()
            .map(|n| {
                let r = placed.iter().find(|p| p.name == n).map(|p| p.rect).unwrap_or(if n == crate::wins::WinName::TRANSCRIPT { slot } else { Rect::default() });
                (n, r, engine_cfg(s, n).inside(r))
            })
            .collect();
        let mut p = s.panels.borrow_mut();
        for (n, r, i) in rects {
            p.engine_rects.insert(n, (r, i));
        }
    }
    if s.panels.borrow().wins().is_empty() {
        return;
    }
    let mut rects: Vec<(crate::wins::WinName, Rect, bool)> = placed.iter().filter(|p| !p.name.is_builtin()).map(|p| (p.name, p.rect, p.floating)).collect();
    rects.extend(lua_floats(s, screen, &placed).into_iter().map(|(n, r)| (n, r, true)));
    let mut p = s.panels.borrow_mut();
    let names: Vec<crate::wins::WinName> = p.wins().iter().map(|w| w.name).collect();
    for n in names {
        let alone = p.win(n).is_some_and(|w| p.lines_of(w).is_empty());
        let Some(w) = p.win_mut(n) else { continue };
        let found = rects.iter().find(|(x, _, _)| *x == n);
        w.placed = Some(found.is_some());
        w.floating = found.is_some_and(|(_, _, f)| *f);
        w.rect = found.map(|(_, r, _)| *r).unwrap_or_default();
        w.inner = w.cfg.inside(w.rect);
        let (wd, ht) = match found {
            Some((_, r, _)) => {
                let (list, _) = panel_inner(&w.cfg, w.prompt.as_ref(), *r, alone);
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
    let mut placed = crate::layout::resolve(&root, screen, &mut q, crate::layout::Mode::Nav);
    split_placed(s, &mut placed);
    placed.into_iter().map(|p| (p.name, p.rect)).collect()
}

/// 배치의 대화 창 자리(`transcript`)를 탭의 window 나눔으로 푼다 (porchr#46): 그 자리가 buffer 자리다. session buffer를 보이는 window는
/// `transcript`, canvas buffer를 보이는 window는 `canvas.<번호>`. window가 하나면 전과 같다. window가 둘 이상 보이면 window마다 맨 오른쪽
/// 한 칸을 비워 둔다 (지금 window 표시 자리, [`draw_focus_mark`]: 표시가 글을 가리지 않게 글 폭이 한 칸 준다. 포커스가 옮겨도 글이 다시
/// 감기지 않게 모든 window에서). (buffer 자리, window 사이 줄, window마다 비워 둔 칸)
pub(crate) fn split_placed(s: &UiState, placed: &mut Vec<crate::layout::Placed>) -> (Rect, Vec<crate::splits::Sep>, Vec<(crate::wins::WinName, Rect)>) {
    let Some(i) = placed.iter().position(|p| p.name == crate::wins::WinName::TRANSCRIPT && !p.floating) else { return (Rect::default(), vec![], vec![]) };
    let slot = placed[i].rect;
    let (rects, seps) = s.tab.rects(slot);
    let mark = rects.len() > 1;
    let mut edges = vec![];
    let wins: Vec<crate::layout::Placed> = rects
        .into_iter()
        .filter_map(|(id, r)| {
            let name = s.tab.name_of(id)?;
            let mut rect = r;
            if mark && r.width > 1 {
                rect.width -= 1;
                edges.push((name, Rect { x: r.x + rect.width, width: 1, ..r }));
            }
            Some(crate::layout::Placed { name, rect, floating: false })
        })
        .collect();
    placed.splice(i..=i, wins);
    (slot, seps, edges)
}

fn draw_frame(f: &mut Frame, s: &mut UiState) {
    use crate::wins::WinName as W;
    let full = f.area();
    // 화면 크기는 배치 전에 (좁으면 떠 있는 트리: `tree_floating`이 이 폭을 본다)
    s.wins.screen = full;
    s.wins.note_focus(s.focus);
    // 바탕 (테마의 Normal에 바탕색이 있으면 화면 전체를 칠한다. terminal은 아무것도 안 한다)
    f.render_widget(Panel::new().style(hl(Hl::Normal)), full);
    let root = active_layout(s, full);
    let mut q = BuiltinWins::new(s);
    let mut placed = crate::layout::resolve(&root, full, &mut q, crate::layout::Mode::Draw);
    q.fill_placed(&placed);
    let BuiltinWins { input: input_lines, ask, .. } = q;
    // buffer 자리를 window마다 나눈다 (porchr#46)
    let (buf_area, seps, edges) = split_placed(s, &mut placed);
    s.buf_slot = buf_area;
    // 0칸 창은 그리지 않는다 (아주 낮은 화면에서 잘려 나간 창)
    let at = |w: W| placed.iter().find(|p| p.name == w && p.rect.area() > 0);
    let rect = |w: W| at(w).map(|p| p.rect).unwrap_or_default();
    let docked = |w: W| at(w).filter(|p| !p.floating).map(|p| p.rect);
    // 대화 창 자리는 0줄로 잘려도 폭이 있다 (아주 낮은 화면): 입력창 글 폭·대화 창 글 폭은 그 폭으로
    let body = placed.iter().find(|p| p.name == W::TRANSCRIPT).map(|p| p.rect).unwrap_or_default();
    // 엔진 창의 틀: 대화 글은 대화 창 틀 안에, 입력창 글 폭은 입력창 틀 안
    let tcfg = engine_cfg(s, W::TRANSCRIPT);
    let body_inner = panel_inner(&tcfg, None, body, false).0;
    let input_frame_h = s.panels.borrow().engine_frame(W::INPUT).cfg.frame_h();
    // 입력창 글 폭(화면 줄 이동이 감는 폭)은 그린 입력창 자리 폭으로 (그리기 `content`와 같은 폭). 입력창이 숨어 있으면 가운데 칸 폭으로
    // (보이면 바로 그 폭으로 움직인다). window를 나눴으면 buffer 자리 폭
    let middle_w = at(W::INPUT).map(|p| p.rect.width).unwrap_or(buf_area.width.max(body.width));
    s.input.set_wrap_width((middle_w.saturating_sub(input_frame_h) as usize).max(2));
    // 지난 이벤트를 다시 받는 동안 맨 앞 요청이 아닌 요청을 맡은 답 창 플러그인 창은 그리지 않는다 (세션을 바꾼 뒤 앞 세션의 요청이 이 세션의
    // 답 창처럼 보이지 않게: 플러그인은 다 받은 뒤 on_ui("asks")로 다시 맡는다)
    let stale_ask = s.transcript.last_seq < s.replay_seq
        && s.panels.borrow().win(W::PERMISSION).is_some()
        && s.ask_gate.borrow().claimed.as_deref() != s.transcript.pending.first().map(|a| a.request_id());
    // 확인 창이 떠 있는 동안 이름이 confirm인 Lua 창은 지금 확인 창을 맡았을 때 확인 창 자리(아래)에서만 그린다 (옛 글이 지금
    // 확인 창처럼 보이지 않게, 맡았으면 옛 엔진 확인 창과 같은 층에)
    let confirm_open = s.confirm.is_some();
    let setup_open = s.setup.open;
    // 떠 있는 Lua 창과 자리 (아래 것부터)
    let all_floats = lua_floats(s, full, &placed);
    // 자동완성 메뉴·찾기 줄 (pickers_api.rs): 지금 것을 맡은 Lua 창이 보이나. 보이지 않으면 엔진이 그린다
    // 보인다 = 숨지 않았고 자리가 있고 글 칸이 있다 (테두리만 남은 창은 아니다). 맨 위 층 창(zindex TOP_Z 이상)은 보이는 답 창과 겹치면 그리지
    // 않으니(아래) 답을 기다리는 요청이 있는 동안은 보인 것으로 치지 않는다 (메뉴가 안 보인 채 Enter가 후보를 넣지 않게)
    let asking = !s.transcript.pending.is_empty();
    let lua_seen = |n: W| {
        let p = s.panels.borrow();
        let Some(w) = p.win(n) else { return false };
        if w.hidden || w.view.height == 0 || (asking && w.cfg.float.as_ref().is_some_and(|f| f.zindex >= TOP_Z)) {
            return false;
        }
        placed.iter().any(|p| p.name == n && p.rect.area() > 0) || all_floats.iter().any(|(m, r)| *m == n && r.area() > 0)
    };
    let (compl_owner, compl_claimer, cmd_owner) = {
        let g = s.pick_gate.borrow();
        let c = s.completion.as_ref().and_then(|_| g.completion.owner(crate::pickers_api::fingerprint(&crate::pickers_api::completion(s))));
        let l = s.cmdline.as_ref().and_then(|_| g.cmdline.owner(crate::pickers_api::fingerprint(&crate::pickers_api::cmdline(s))));
        (c.filter(|n| lua_seen(*n)), g.completion.last_claimer(), l.filter(|n| lua_seen(*n)))
    };
    // 지금 메뉴를 맡지 않은 자동완성 창은 그리지 않는다 (옛 메뉴가 엔진의 메뉴 위에 남지 않게)
    let compl_skip = compl_claimer.filter(|n| compl_owner != Some(*n));
    // 찾기 줄을 맡은 창의 터미널 커서 (포커스가 없는 창이어도 찾기 줄이 떠 있는 동안: 한글 조합 자리)
    s.cursor_win = cmd_owner;
    s.cursor_win_at = None;
    // 확인 창·처음 실행 창을 맡는 Lua 창은 떠 있는 동안 맨 끝에 엔진이 그린다 (맡아 다 보일 때만, 아니면 최소판)
    let skip = |n: W| (stale_ask && n == W::PERMISSION) || (confirm_open && n == W::CONFIRM) || (setup_open && n == W::SETUP) || compl_skip == Some(n);
    // 플러그인의 Lua 창 중 붙은 것
    for p in placed.iter().filter(|p| !p.floating && !p.name.is_builtin() && p.rect.area() > 0 && !skip(p.name)) {
        draw_lua_win(f, p.rect, s, p.name, false);
    }
    let input_rect = docked(W::INPUT);
    let input_view = match (&input_lines, input_rect) {
        (Some((lines, cur)), Some(r)) => {
            let inner = panel_inner(&engine_cfg(s, W::INPUT), None, r, false).0;
            let top = s.input_scroll(cur.0, inner.height as usize, lines.len());
            Some((r, inner, top))
        }
        _ => None,
    };
    // 엔진 창의 글 칸 (마우스 칸 → 글 위치, mouse.rs)
    s.text_rects.clear();
    if body_inner.area() > 0 {
        s.text_rects.push((W::TRANSCRIPT, body_inner));
    }
    if let Some((_, inner, _)) = input_view.filter(|(_, i, _)| i.area() > 0) {
        s.text_rects.push((W::INPUT, inner));
    }
    // 머리줄 자리를 맡은 Lua 창이 없으면 엔진의 최소 상태 한 줄 (화면 플러그인이 없거나 statusline을 껐을 때)
    let header = rect(W::HEADER);
    let engine_status = header.area() > 0 && s.panels.borrow().win(W::HEADER).is_none();
    if engine_status {
        draw_status(f, header, s);
    }
    if body.area() > 0 {
        // 대화 창 틀 (플러그인이 정했을 때만: 엔진 기본은 틀이 없다. `winhl`의 Normal 바탕도)
        if tcfg.border != crate::panel::Border::None || tcfg.padding != [0; 4] || !tcfg.winhl.is_empty() {
            f.render_widget(frame_block(&tcfg, s.looks_focused(W::TRANSCRIPT), false), body);
        }
    }
    let welcome = s.tab.welcome_win().is_some();
    if body_inner.area() > 0 && welcome {
        // 세션이 없는 탭의 welcome window (porchr#46)
        draw_welcome(f, body_inner, s);
    } else if body_inner.area() > 0 {
        let was = s.use_body(W::TRANSCRIPT);
        draw_transcript(f, body_inner, s, true);
        s.use_body(was);
        stamp_images(f, s, W::TRANSCRIPT, body_inner);
    } else if body.width > 0 {
        // 그리지 않아도 글 폭은 남긴다 (찾기·뛰기·본문 버퍼가 이 폭으로 센다). 대화를 보이는 window가 없으면 지난 폭 그대로
        let v = s.wins.view_mut(W::TRANSCRIPT);
        v.width = (body_inner.width.saturating_sub(2) as usize).max(4);
        v.height = 0;
    }
    // 시작 화면 window (porchr#79): 제목과 메뉴. 본문 버퍼가 아니다 (커서·찾기 없음)
    if let Some(r) = placed.iter().find(|p| !p.floating && p.name == W::START && p.rect.area() > 0).map(|p| p.rect) {
        draw_start(f, r, s);
    }
    // lead가 아닌 session window (porchr#51): 같은 세션을 그 window의 보기로
    let others: Vec<(W, Rect)> = placed.iter().filter(|p| !p.floating && crate::splits::session_id(p.name).is_some() && p.rect.area() > 0).map(|p| (p.name, p.rect)).collect();
    for (n, r) in &others {
        draw_session_win(f, s, *n, *r, &tcfg);
    }
    // canvas buffer를 보이는 window (porchr#46)와 window 사이 줄
    let canvases: Vec<(W, Rect)> = placed.iter().filter(|p| !p.floating && crate::splits::canvas_id(p.name).is_some() && p.rect.area() > 0).map(|p| (p.name, p.rect)).collect();
    for (n, r) in &canvases {
        let inner = canvas_inner(*r);
        if inner.area() > 0 {
            s.text_rects.push((*n, inner));
            draw_canvas(f, inner, s, *n);
        }
    }
    // 지금 window(마지막으로 포커스가 있던 window, 입력창이 보내는 곳)에 닿는 나눔 줄은 입력창 테두리 색, window 안 맨 오른쪽 칸 위에
    // 표시. 포커스가 입력창·트리·목록 창에 있어도 그대로 (nvim의 지금 window처럼: 어느 window에 쓰는지 보인다). window가 하나면 나눔 줄도
    // 표시도 없다
    if !seps.is_empty() {
        let cur_name = s.tab.name_of(s.tab.cur);
        let edge = cur_name.and_then(|n| edges.iter().find(|(m, _)| *m == n)).map(|(_, e)| *e);
        // 나눔 줄에 닿는지는 비워 둔 칸까지 넣은 window 자리로 본다
        let cur = cur_name.and_then(|n| placed.iter().find(|p| !p.floating && p.name == n)).map(|p| edge.map_or(p.rect, |e| p.rect.union(e)));
        if let Some(e) = edge {
            draw_focus_mark(f, e);
        }
        draw_seps(f, &seps, cur, buf_area, s.transcript_pad_top, &placed);
    }
    // 최소판을 그 자리에 그렸고 답할 줄이 보였나 (아래에서 키를 받을지 정한다)
    let mut slot_answerable = false;
    if let (Some(v), Some(r)) = (ask, docked(W::PERMISSION)) {
        slot_answerable = draw_ask(f, r, s, v);
    }
    // 붙은 창 그림 뒤에 엔진이 띄운 것 (자동완성 메뉴): 화면 배경·창 배경에서 뺀다
    let mut overlays: Vec<Rect> = vec![];
    if let (Some((input, inner, top)), Some((lines, (crow, ccol)))) = (input_view, &input_lines) {
        draw_input(f, input, s, lines, (*crow, *ccol), top);
        stamp_images(f, s, W::INPUT, inner);
        // 자동완성 창은 커서 줄 위에 (입력창이 아래에 있어서). 다른 떠 있는 창보다 아래 층. 화면 플러그인이 맡아 보이면 그 창이
        if s.focus == WinName::INPUT && *crow >= top && compl_owner.is_none() {
            let cursor = Position::new(inner.x + *ccol as u16, inner.y + (crow - top) as u16);
            overlays.extend(draw_completion(f, full, s, cursor, input, inner.y));
        }
    }
    // 찾기 줄은 머리줄 자리에 (vim 명령줄 자리, LazyVim noice bottom_search). 터미널 커서도 여기로 (한글 조합 글자가 여기에 그려진다)
    // 화면 플러그인(머리줄 자리 주인)이 맡아 보이면 그 창이 그렸다: 터미널 커서만 그 창이 놓은 자리로 다시 (대화 창·입력창이 그 뒤에 놓았을 수 있다)
    if cmd_owner.is_some() {
        if let Some(c) = s.cursor_win_at {
            f.set_cursor_position(c);
        }
    } else if s.cmdline.is_some() && header.area() > 0 {
        draw_cmdline(f, header, s);
    }
    // 화면 배경·창 배경 (background.rs): 붙은 창을 다 그린 뒤 한 번에. 떠 있는 창은 그 창을 그린 뒤 (`draw_lua_win`), 뒤에 그린 것이 덮은 칸은 빠진다
    {
        let docked_wins: Vec<(W, Rect, Rect)> = placed
            .iter()
            .filter(|p| !p.floating && p.rect.area() > 0)
            .map(|p| {
                let inner = match p.name {
                    W::TRANSCRIPT => body_inner,
                    n if crate::splits::session_id(n).is_some() => panel_inner(&tcfg, None, p.rect, false).0,
                    W::INPUT => input_view.map(|(_, i, _)| i).unwrap_or(p.rect),
                    n if crate::splits::canvas_id(n).is_some() => canvas_inner(p.rect),
                    n => s.panels.borrow().win(n).map(|w| panel_inner(&w.cfg, None, p.rect, false).0).unwrap_or(p.rect),
                };
                // window마다 비워 둔 맨 오른쪽 칸도 그 window의 배경 (창 배경 그림이 한 칸 모자라 화면 배경 띠가 보이지 않게)
                match edges.iter().find(|(n, _)| *n == p.name) {
                    // 글 칸은 오른쪽 틀이 없어 비워 둔 칸에 바로 닿을 때만 넓힌다 (틀이 있으면 그 틀 칸까지 덮지 않게)
                    Some((_, e)) => (p.name, p.rect.union(*e), if inner.right() == e.x { inner.union(*e) } else { inner }),
                    None => (p.name, p.rect, inner),
                }
            })
            .collect();
        stamp_backgrounds(f, s, full, &docked_wins, &overlays);
    }
    // 떠 있는 창: 트리(좁을 때, 왼쪽) → 플러그인의 떠 있는 창(자동완성 메뉴·which-key·목록 창, zindex 차례) → 고르기 창(가운데)
    // → 맨 위 층(알림) → 확인 창
    for p in placed.iter().filter(|p| p.floating) {
        clear_rect(f, full, p.rect);
        match p.name {
            w if !w.is_builtin() && !skip(w) => draw_lua_win(f, p.rect, s, w, true),
            _ => {}
        }
    }
    // 플러그인의 떠 있는 Lua 창: zindex가 큰 것이 위, 같으면 늦게 연 것이 위 (엔진 최소판·확인 창·처음 실행 창은 그보다 위).
    // zindex가 TOP_Z 이상인 창은 맨 위 층: 다른 떠 있는 창 위에 맨 나중에 그린다 (알림 창)
    let (floats, top_floats): (Vec<(crate::wins::WinName, Rect)>, Vec<(crate::wins::WinName, Rect)>) = {
        let p = s.panels.borrow();
        all_floats.into_iter().partition(|(n, _)| !p.win(*n).and_then(|w| w.cfg.float.as_ref()).is_some_and(|f| f.zindex >= TOP_Z))
    };
    let any_float = !floats.is_empty();
    // 답 창 (ask_api.rs): 맨 앞 요청을 맡아 보이는 플러그인 창(이름이 permission인 Lua 창)이 있나. 없으면 엔진의 최소판 답 고르기:
    // 그 이름의 Lua 창이 없으면 그 자리에 (위에서 그렸다), 있으면(숨음·크기 0·맡지 않음·옛 요청을 맡음) 그 창 위를 덮어 띄운다 (아래)
    let front = s.transcript.pending.first().map(|a| a.request_id().to_string());
    let lua_ask = s.panels.borrow().win(W::PERMISSION).map(|w| w.hidden);
    // (답 창을 맨 위 층 zindex로 연 플러그인 창도 답 창이다)
    let ask_rect = placed
        .iter()
        .find(|p| p.name == W::PERMISSION && p.rect.area() > 0)
        .map(|p| (p.rect, p.floating))
        .or_else(|| floats.iter().chain(top_floats.iter()).find(|(n, r)| *n == W::PERMISSION && r.area() > 0).map(|(_, r)| (*r, true)));
    // 보인다 = 창에 자리가 있고 글 칸이 있다 (테두리만 남은 낮은 창은 아니다)
    // 창 커서를 쓰는 답 창(`cursor = "plugin"`: 고른 답 줄)이면 그 줄이 보여야 한다 (낮은 창에서 보이지 않는 줄을 확정하지 않게)
    let lua_ask_seen = s.panels.borrow().win(W::PERMISSION).is_some_and(|w| {
        w.view.height > 0 && (w.cfg.cursor == crate::panel::CursorMode::None || (w.cursor >= w.view.top && w.cursor < w.view.top + w.view.height))
    });
    let plugin_shows = front.is_some() && s.ask_gate.borrow().claimed == front && lua_ask == Some(false) && ask_rect.is_some() && lua_ask_seen;
    s.ask_gate.borrow_mut().note_visible(if plugin_shows { front.as_deref() } else { None });
    let replaying = s.transcript.last_seq < s.replay_seq;
    let minimal = front.is_some() && !plugin_shows && s.ask.is_some() && (lua_ask.is_none() || !replaying);
    // 마우스가 누를 창 (그린 차례: 붙은 창 → 떠 있는 트리 → 떠 있는 Lua 창. 처음 실행 창·확인 창·찾기 줄이 떠 있으면 마우스를 받지 않는다)
    let mut mouse_wins: Vec<(W, Rect)> = placed.iter().filter(|p| !p.floating && p.rect.area() > 0 && !skip(p.name)).map(|p| (p.name, p.rect)).collect();
    // window마다 비워 둔 맨 오른쪽 칸도 그 window
    mouse_wins.extend(edges.iter().copied());
    mouse_wins.extend(placed.iter().filter(|p| p.floating && p.rect.area() > 0 && !skip(p.name)).map(|p| (p.name, p.rect)));
    mouse_wins.extend(floats.iter().copied().filter(|(n, _)| !skip(*n)));
    s.mouse_wins = mouse_wins;
    for (w, r) in floats.iter().copied().filter(|(n, _)| !skip(*n)) {
        clear_rect(f, full, r);
        draw_lua_win(f, r, s, w, true);
    }
    // 답 창에 포커스가 있으면 플러그인의 떠 있는 창이 가리지 않게 다시 위에 그린다 (가려진 요청에 답하지 않게). 다시 그린 답 창이 맨 위다:
    // 마우스도 그 밑의 플러그인 창을 누르지 않게
    let mut minimal_rect = None;
    // 최소판의 자리: 그 이름의 Lua 창이 없고 배치에 글 칸이 있는 자리가 있으면 그 자리 (위에서 그렸다), 아니면 띄운다 (배치 함수가 답 창 자리를
    // 놓지 않았거나 너무 낮다)
    let slot = docked(W::PERMISSION).filter(|_| lua_ask.is_none() && slot_answerable);
    if minimal && slot.is_some() {
        minimal_rect = slot;
        if let (true, true, Some(r)) = (any_float, s.focus == W::PERMISSION, minimal_rect) {
            if let Some(v) = ask_view(s, (r.width as usize).saturating_sub(4)) {
                f.render_widget(Clear, r);
                let _ = draw_ask(f, r, s, v);
                // 지운 자리의 배경을 떠 있는 창들보다 한 층 위에 다시
                s.stamp_layer += 1;
                stamp_drawn_bg(f, s, W::PERMISSION, r, r, false, false);
                s.mouse_wins.push((W::PERMISSION, r));
            }
        }
    } else if minimal {
        // 플러그인 창이 맨 앞 요청을 맡아 보이지 않는다: 최소판을 그 창 위(없으면 입력창 위)에 띄운다. 옛 글이 답할 요청처럼 보이지 않게 그 창을 다 덮는다
        let (col_x, col_w) = match ask_rect {
            Some((r, _)) => (r.x, r.width),
            None => (buf_area.x, buf_area.width),
        };
        let bottom = match (ask_rect, docked(W::INPUT)) {
            (Some((r, _)), _) => r.y + r.height,
            (None, Some(i)) => i.y,
            (None, None) => buf_area.y + buf_area.height,
        };
        if let Some(v) = ask_view(s, (col_w as usize).saturating_sub(4)) {
            let want = (v.body.len() + v.rest.len() + 2) as u16;
            let cap = ((full.height as u32 * 60 / 100) as u16).max(8);
            let h = want.min(cap).max(ask_rect.map(|(r, _)| r.height).unwrap_or(0)).min(bottom.saturating_sub(full.y)).max(1);
            let r = Rect { x: col_x, y: bottom.saturating_sub(h), width: col_w, height: h };
            if r.area() > 0 {
                clear_rect(f, full, r);
                let answerable = draw_ask(f, r, s, v);
                s.mouse_wins.push((W::PERMISSION, r));
                // 답할 줄이 보이지 않으면(낮은 화면) 보인 것이 아니다: 키를 받지 않는다
                minimal_rect = Some(r).filter(|_| answerable);
            }
        }
    } else if let (true, true, Some((r, floating))) = (any_float, s.focus == W::PERMISSION && plugin_shows, ask_rect) {
        // 플러그인 답 창도 포커스가 있으면 다른 떠 있는 창 위에 (떠 있는 답 창은 처음 그릴 때처럼 양옆 한 칸도 지운다). 지운 자리의 그림·배경은
        // 떠 있는 창들보다 한 층 위에 다시
        if floating {
            clear_rect(f, full, r);
        } else {
            f.render_widget(Clear, r);
        }
        redraw_lua_win(f, r, s, W::PERMISSION, floating, floating);
        s.mouse_wins.push((W::PERMISSION, r));
    }
    // 최소판이 새로 뜨면 그때부터 확정을 받지 않는 시간을 잰다 (플러그인 창이 고장 나서 뒤늦게 떠도)
    let minimal_shown = minimal && minimal_rect.is_some();
    if minimal_shown && !s.ask_minimal_shown {
        if let Some(a) = s.ask.as_mut() {
            a.shown_at = std::time::Instant::now();
        }
    }
    s.ask_minimal_shown = minimal_shown;
    // 맨 위 층의 Lua 창 (알림 창): 다른 떠 있는 창 위, 확인·처음 실행 창 밑. 보이는 답 창은 가리지 않는다: 겹치는
    // 창은 그동안 그리지 않는다 (답은 맡은 창에 보이는 맨 앞 요청에만 간다. 답 창 위를 덮은 채 답하지 않게)
    let answer_rect = if plugin_shows { ask_rect.map(|(r, _)| r) } else { minimal_rect };
    let mut skipped_top = false;
    for (w, r) in top_floats.iter().copied().filter(|(n, _)| !skip(*n)) {
        if w != W::PERMISSION && answer_rect.is_some_and(|a| a.intersects(r)) {
            skipped_top = true;
            continue;
        }
        clear_rect(f, full, r);
        draw_lua_win(f, r, s, w, true);
        s.mouse_wins.push((w, r));
    }
    // 알림 창 플러그인이 맡지 않은 알림: 엔진 상태 줄이 있으면 그 끝에 (위에서 그렸다), 없으면 맨 아래 줄 끝에 (확인 창 밑).
    // 답 창 때문에 그리지 않은 맨 위 층 창(알림 창)이 있으면 맡은 알림이라도 떠 있는 새것 하나를 맨 아래 줄 끝에 (안 보인 채 사라지지 않게)
    if skipped_top {
        if let Some(n) = s.live_notices_any(1).into_iter().next() {
            let (level, text) = notice_text(n);
            notice_line(f, full, level, text);
        }
    } else if !engine_status {
        draw_notice_line(f, full, s);
    }
    // 확인 창 (confirm_api.rs): 지금 확인 창을 맡은 confirm Lua 창이 다 보이면 그 창, 아니면 엔진 최소판. 다 보인 것을 적어 둔다
    // (예·둘째 갈래는 지난 그림에 다 보인 확인 창에만)
    let (mut confirm_seen, mut confirm_min) = (None, None);
    if let Some(id) = s.confirm.as_ref().map(|c| c.id) {
        let claimed = s.confirm_gate.borrow().claimed == Some(id);
        let hidden = s.panels.borrow().win(W::CONFIRM).map(|w| w.hidden);
        let at = placed
            .iter()
            .find(|p| p.name == W::CONFIRM && p.rect.area() > 0)
            .map(|p| (p.rect, p.floating))
            .or_else(|| floats.iter().chain(top_floats.iter()).find(|(n, r)| *n == W::CONFIRM && r.area() > 0).map(|(_, r)| (*r, true)));
        if let (true, Some(false), Some((r, floating))) = (claimed, hidden, at) {
            // 글이 다 들어갈 때만 그린다 (잘린 확인 창 위에 최소판이 겹쳐 둘이 보이지 않게)
            if lua_win_fits(s, W::CONFIRM, r) {
                clear_rect(f, full, r);
                redraw_lua_win(f, r, s, W::CONFIRM, floating, true);
                confirm_seen = Some(id);
            }
        }
        if confirm_seen.is_none() && draw_confirm(f, full, s) {
            confirm_min = Some(id);
        }
    }
    {
        let mut g = s.confirm_gate.borrow_mut();
        g.visible = confirm_seen;
        g.minimal = confirm_min;
        // 다 보이기 시작한 때 (사용자 키로 열지 않은 확인 창은 그 뒤 잠깐 예를 받지 않는다)
        g.note_shown(confirm_seen.or(confirm_min));
    }
    // 처음 실행 창은 켤 때 다른 것보다 먼저 뜬다 (키도 먼저 받는다, setup_api.rs): 지금 창을 맡은 setup Lua 창이 다 보이면 그 창,
    // 아니면 엔진 최소판. 다 보인 것을 적어 둔다 (답은 지난 그림에 다 보인 창에만)
    let (mut setup_seen, mut setup_min) = (None, None);
    if s.setup.open {
        let id = s.setup.id;
        let claimed = s.setup_gate.borrow().claimed == Some(id);
        let hidden = s.panels.borrow().win(W::SETUP).map(|w| w.hidden);
        let at = placed
            .iter()
            .find(|p| p.name == W::SETUP && p.rect.area() > 0)
            .map(|p| (p.rect, p.floating))
            .or_else(|| floats.iter().chain(top_floats.iter()).find(|(n, r)| *n == W::SETUP && r.area() > 0).map(|(_, r)| (*r, true)));
        if let (true, Some(false), Some((r, floating))) = (claimed, hidden, at) {
            if lua_win_fits(s, W::SETUP, r) {
                clear_rect(f, full, r);
                redraw_lua_win(f, r, s, W::SETUP, floating, true);
                setup_seen = Some(id);
            }
        }
        if setup_seen.is_none() && draw_setup(f, full, s) {
            setup_min = Some(id);
        }
    }
    {
        let mut g = s.setup_gate.borrow_mut();
        g.visible = setup_seen;
        g.minimal = setup_min;
        // 같은 창이 맡은 창 ↔ 최소판으로 바뀌어 보이면 다시 재고 첫 답을 막는다. 최소판으로 바뀌었으면 최소판의 고른 줄을 비운다
        // (플러그인 창에서 고른 것과 다른, 앞에 최소판에서 고른 줄이 남지 않게)
        if g.note_shown(setup_seen.or(setup_min), setup_min.is_some()) {
            s.setup.cursor = None;
        }
    }
    s.wins.set_layout(full, &placed);
}

/// 이 zindex 이상인 떠 있는 Lua 창은 맨 위 층 (알림 창): 다른 떠 있는 창 위, 확인·처음 실행 창
/// 밑에 그린다. 보이는 답 창과 겹치면 그동안 그리지 않는다
pub const TOP_Z: i32 = 200;

/// 이름표 이름 → 꾸밈 (창의 이름표 바꾸기 `winhl`을 먼저 본다). 엔진·테마·플러그인 이름표(`porchr.hl.set`), 모르는 이름은 꾸밈 없이
fn hl_named(name: &str, winhl: &[(String, String)]) -> Style {
    let mapped = winhl.iter().find(|(a, _)| a == name).map(|(_, b)| b.as_str()).unwrap_or(name);
    crate::theme::hl_name(mapped)
}

/// 플러그인이 준 글의 제어 문자는 그리지 않는다 (탭은 빈칸): 모델이 쓴 제목·파일 이름의 escape가 터미널로 나가지 않게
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

/// Lua 창의 글 칸과 글 받는 줄 칸 (테두리·여백 안). 그릴 때와 배치를 풀 때(크기 알리기)가 같은 셈을 쓴다.
/// `alone`: 버퍼에 줄이 없다 (여러 줄 글 받는 줄이 창 높이까지 쓴다)
pub(crate) fn panel_inner(cfg: &crate::panel::WinCfg, prompt: Option<&crate::panel::Prompt>, rect: Rect, alone: bool) -> (Rect, Option<Rect>) {
    let b = cfg.border_cells();
    let inner = Rect {
        x: rect.x + b.saturating_add(cfg.padding[3]).min(rect.width),
        y: rect.y + b.saturating_add(cfg.padding[0]).min(rect.height),
        width: rect.width.saturating_sub(cfg.frame_h()),
        height: rect.height.saturating_sub(cfg.frame_v()),
    };
    let Some(pr) = prompt else { return (inner, None) };
    let rows = pr.rows(inner.height, inner.width, alone);
    let list_h = inner.height - rows;
    // 버퍼 줄 사이의 글 받는 줄 (`row = n`): 줄 칸은 글 받는 줄을 뺀 높이, 글 받는 줄의 자리는 그릴 때 보이는 줄로 정한다 (draw_lua_win)
    if pr.line.is_some() {
        return (Rect { height: list_h, ..inner }, Some(Rect { height: rows, ..inner }));
    }
    if pr.bottom {
        (Rect { height: list_h, ..inner }, Some(Rect { y: inner.y + list_h, height: rows, ..inner }))
    } else {
        (Rect { y: inner.y + rows, height: list_h, ..inner }, Some(Rect { height: rows, ..inner }))
    }
}

/// Lua 창이 원하는 크기 (배치의 `"content"`): 세로면 줄 수(+ 글 받는 줄: 여러 줄이면 `cross` 폭으로 감은 줄 수), 가로면 가장 넓은 줄.
/// 테두리·여백 포함
pub(crate) fn panel_content(p: &crate::panel::Panels, w: crate::wins::WinName, dir: crate::layout::Dir, cross: u16) -> u16 {
    let Some(x) = p.win(w) else { return 0 };
    let lines = p.lines_of(x);
    let n = match dir {
        crate::layout::Dir::Col => {
            let inner_w = cross.saturating_sub(x.cfg.frame_h()) as usize;
            // 플러그인이 알린 글 줄 수가 있으면 그것 (보이는 만큼만 줄을 채우는 창)
            let body = x.cfg.content_height.map(usize::from).unwrap_or(lines.len());
            body + x.prompt.as_ref().map(|pr| pr.want_rows(inner_w)).unwrap_or(0) + x.cfg.frame_v() as usize
        }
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
    let w = size(fl.width, pct.width, pct.width / 2).clamp(1, screen.width);
    // 여러 줄 글 받는 줄은 창 폭으로 감은 줄 수
    let prompt_rows = x.prompt.as_ref().map(|pr| pr.want_rows(w.saturating_sub(x.cfg.frame_h()) as usize)).unwrap_or(0);
    let rows = (lines + prompt_rows).min(fl.max_height.map(usize::from).unwrap_or(usize::MAX)).min(u16::MAX as usize) as u16;
    let h = size(fl.height, pct.height, rows.saturating_add(x.cfg.frame_v())).clamp(1, screen.height);
    let (col, row) = (fl.col as i64, fl.row as i64);
    let (ax, ay) = (base.x as i64 + col, base.y as i64 + row);
    let (x0, y0) = match fl.anchor {
        Anchor::NW => (ax, ay),
        Anchor::NE => (ax - w as i64, ay),
        Anchor::SW => (ax, ay - h as i64),
        Anchor::SE => (ax - w as i64, ay - h as i64),
        Anchor::Center => (base.x as i64 + (base.width as i64 - w as i64) / 2 + col, base.y as i64 + (base.height as i64 - h as i64) / 2 + row),
        // 가운데 위쪽: 엔진의 고르기·확인·이름 창과 같은 자리 (남는 칸의 1/3, 음수면 0)
        Anchor::Upper => (base.x as i64 + (base.width as i64 - w as i64).max(0) / 2 + col, base.y as i64 + (base.height as i64 - h as i64).max(0) / 3 + row),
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

/// 플러그인의 Lua 창 하나 (panel.rs): 틀(테두리·제목·바닥 글·여백·이름표 바꾸기), 글 받는 줄, 줄(감기·커서 줄).
/// 보이는 곳(폭·높이·맨 위 줄)을 저장소에 적는다. 포커스가 있으면 터미널 커서를 글 받는 줄(또는 플러그인이 놓은 자리)에
/// 창의 틀 (테두리·제목·바닥 글·여백·바탕): Lua 창과 엔진 창(입력창·대화 창)이 같은 셈으로 그린다.
/// 제목·바닥 글은 테두리가 있을 때만, 그 조각의 바탕 꾸밈은 테두리 꾸밈이다. 이름표는 창의 `winhl`로 바꾼다
fn frame_block(cfg: &crate::panel::WinCfg, focused: bool, floating: bool) -> Panel<'static> {
    use crate::panel::{Border, TitlePos};
    use ratatui::layout::Alignment;
    use ratatui::widgets::{BorderType, Borders};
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
    block
}

fn draw_lua_win(f: &mut Frame, rect: Rect, s: &mut UiState, name: crate::wins::WinName, floating: bool) {
    use crate::panel::CursorMode;
    // 테두리의 포커스 모양은 목록 창을 연 창도 (looks_focused), 터미널 커서는 진짜 포커스일 때만
    let focused = s.focus == name;
    let looks = s.looks_focused(name);
    let panels = s.panels.clone();
    let mut pb = panels.borrow_mut();
    let Some(x) = pb.win(name) else { return };
    let cfg = x.cfg.clone();
    let wh = &cfg.winhl;
    let block = frame_block(&cfg, looks, floating);
    let total = pb.lines_of(x).len();
    let (list, prompt_rect) = panel_inner(&cfg, x.prompt.as_ref(), rect, total == 0);
    let width = list.width as usize;
    let height = list.height as usize;
    let cursor_line = (cfg.cursor != CursorMode::None).then_some(x.cursor);
    let prompt_view = x.prompt.as_ref().map(|pr| (chunk_spans(&pr.prefix, wh, Style::new()), pr.input.text().to_string(), pr.input.cursor()));
    let prompt_ellipsis = x.prompt.as_ref().is_some_and(|pr| pr.ellipsis);
    // 여러 줄 글 받는 줄: 글 칸 폭으로 감은 화면 줄, 커서 (줄, 칸), 첫 글 줄의 화면 줄 수, 본문 꾸밈
    let multi_view = match (x.prompt.as_ref(), prompt_rect) {
        (Some(pr), Some(r)) if pr.wraps() => {
            let (lines, cur) = pr.layout(r.width as usize);
            Some((lines, cur, pr.head_rows(r.width as usize), pr.body_hl.as_deref().map(|n| hl_named(n, wh)).unwrap_or_default()))
        }
        _ => None,
    };
    let term_cursor = x.term_cursor;
    let prompt_line = x.prompt.as_ref().and_then(|pr| pr.line);
    // 보이는 곳: 엔진 커서면 커서 줄이 보이게(scrolloff), 아니면 플러그인이 정한 맨 위 줄을 줄 수 안으로.
    // 먼저 정해서 보이는 줄만 조각으로 바꾼다 (세션 트리처럼 줄이 많은 창이 프레임마다 모든 줄을 바꾸지 않게)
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
    // 보이는 줄의 줄 꾸밈 (`line_hl`): 줄 끝까지
    let line_hls: std::collections::BTreeMap<usize, Style> =
        visible.iter().filter_map(|(i, _)| lines[*i].line_hl.as_deref().map(|n| (*i, hl_named(n, wh)))).collect();
    drop(pb);
    // 버퍼 줄 사이의 글 받는 줄 (`row = n`): 버퍼 n줄 앞까지 보인 화면 줄 아래에 놓고, 그 뒤 줄은 글 받는 줄만큼 내린다
    let split = prompt_line.map(|n| visible.iter().take_while(|(i, _)| *i < n).count()).unwrap_or(visible.len());
    let gap = match (prompt_line, prompt_rect) {
        (Some(_), Some(r)) => r.height,
        _ => 0,
    };
    let prompt_rect = match (prompt_line, prompt_rect) {
        (Some(_), Some(r)) => Some(Rect { y: list.y + split as u16, ..r }),
        _ => prompt_rect,
    };
    let row_y = |k: usize| list.y + k as u16 + if k >= split { gap } else { 0 };
    let cl = hl_named("CursorLine", wh);
    // 마우스가 누를 조각의 자리 (화면 줄마다), 링크 칸
    let mut link_spans: Vec<(u16, u16, u16, String, String)> = vec![];
    for (k, (i, spans)) in visible.iter().enumerate() {
        let y = row_y(k);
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
            // 줄 꾸밈(line_hl) 위에 커서 줄: 커서 줄 이름표가 바탕을 정하면 커서 줄 바탕이 이긴다
            let style = match (line_hls.get(&i), cfg.cursorline && cursor_line == Some(i)) {
                (Some(l), true) => Some(l.patch(cl)),
                (Some(l), false) => Some(*l),
                (None, true) => Some(cl),
                (None, false) => None,
            };
            if let Some(style) = style {
                // 줄 끝까지 칠한다 (Paragraph는 줄 꾸밈을 글자에만 칠한다)
                let used: usize = spans.iter().map(|sp| str_width(&sp.content)).sum();
                if used < width {
                    spans.push(Span::raw(" ".repeat(width - used)));
                }
                Line::from(spans).style(style)
            } else {
                Line::from(spans)
            }
        })
        .collect();
    f.render_widget(block, rect);
    if gap > 0 {
        // 글 받는 줄 앞뒤 줄을 따로 그린다
        let after = shown.len().saturating_sub(split) as u16;
        let mut shown = shown;
        let tail = shown.split_off(split.min(shown.len()));
        f.render_widget(Paragraph::new(shown), Rect { height: split as u16, ..list });
        f.render_widget(Paragraph::new(tail), Rect { y: list.y + split as u16 + gap, height: after, ..list });
    } else {
        f.render_widget(Paragraph::new(shown), list);
    }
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
    if let (Some((mut prefix, _, _)), Some(pr), Some((lines, (crow, ccol), head, body))) = (prompt_view.clone(), prompt_rect, multi_view) {
        // 여러 줄: 감은 줄 중 커서 줄이 보이게 넘기고, 첫 글 줄 다음 줄들은 본문 꾸밈
        let pw: usize = prefix.iter().map(|sp| str_width(&sp.content)).sum();
        // 감긴 다음 줄의 들여쓰기는 머리 조각 꾸밈 그대로 빈칸으로
        let indent: Vec<Span<'static>> = prefix.iter().map(|sp| Span::styled(" ".repeat(str_width(&sp.content)), sp.style)).collect();
        let top = (crow + 1).saturating_sub(pr.height as usize);
        let mut plines: Vec<Line> = vec![];
        for (k, l) in lines.into_iter().enumerate().skip(top).take(pr.height as usize) {
            let mut spans = if k == 0 { std::mem::take(&mut prefix) } else { indent.clone() };
            spans.push(Span::styled(clean(&l), if k >= head { body } else { Style::new() }));
            plines.push(Line::from(spans));
        }
        f.render_widget(Paragraph::new(plines), pr);
        cursor_at = Some(Position::new((pr.x as usize + pw + ccol).min((pr.x + pr.width).saturating_sub(1) as usize) as u16, pr.y + (crow - top) as u16));
    } else if let (Some((mut prefix, text, cur)), Some(pr)) = (prompt_view, prompt_rect) {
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
            // 앞을 잘랐으면 `…` 한 칸을 앞에 (`ellipsis`): 그만큼 더 자른다
            let cut = prompt_ellipsis && start.len() < line_before.len();
            if cut {
                while str_width(start) + 1 > room && !start.is_empty() {
                    let mut it = start.chars();
                    it.next();
                    start = it.as_str();
                }
            }
            let off = before.len() - start.len();
            let rest = text[off..].replace('\n', " ");
            if cut {
                (format!("…{rest}"), str_width(start) + 1)
            } else {
                (rest, str_width(start))
            }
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
    if let Some(c) = cursor_at {
        // 찾기 줄을 맡은 창은 포커스가 없어도: 찾기 줄이 떠 있는 동안 터미널 커서를 갖는다
        if s.cursor_win == Some(name) {
            s.cursor_win_at = Some(c);
            f.set_cursor_position(c);
        } else if focused {
            f.set_cursor_position(c);
        }
    }
    let inner = panel_inner(&cfg, None, rect, false).0;
    // 떠 있는 창의 그림·배경은 한 층 위 (`ImageStamp::layer`). 붙은 창은 0층 그대로
    if floating {
        s.stamp_layer += 1;
    }
    stamp_images(f, s, name, inner);
    if floating {
        stamp_drawn_bg(f, s, name, rect, inner, true, true);
    }
}

/// 다른 창 위에 다시 그리는 Lua 창 (답 창·확인 창·처음 실행 창). 떠 있는 창이면 `draw_lua_win`이 한 층 위에 배경을 단다. 붙은 창이면 여기서
/// 층을 올리고 그 자리 배경을 다시 단다 (`sides`: 양옆 한 칸도 지웠다)
fn redraw_lua_win(f: &mut Frame, rect: Rect, s: &mut UiState, name: WinName, floating: bool, sides: bool) {
    if !floating {
        s.stamp_layer += 1;
    }
    draw_lua_win(f, rect, s, name, floating);
    if !floating {
        let inner = s.panels.borrow().win(name).map(|w| panel_inner(&w.cfg, None, rect, false).0).unwrap_or(rect);
        stamp_drawn_bg(f, s, name, rect, inner, false, sides);
    }
}

/// 처음 실행 창 (setup.rs): 셋을 manual → auto → bypass로 한 줄씩, bypass 아래에 Claude Code 경고 원문.
/// 고른 줄은 ❯ (처음에는 없다), 지금 답은 `(지금)`. 설정 파일 값이 있으면 맨 위에 그것이 이긴다고 알린다.
/// 낮은 화면이면 안내 글·빈 줄·"나중에 바꾸기"를 빼고, 그래도 셋과 경고가 다 들어가지 않으면 까닭만 보이고 고르지 못하게 한다
/// 엔진 최소판 처음 실행 창 (가운데, 화면 플러그인의 setup 창이 맡아 보이지 않을 때). 같은 글·키, 색 없이 (테두리·제목·고른 줄·
/// 경고 제목은 굵게, 설명·안내는 흐리게: 테마와 상관없다). 셋과 경고가 다 보였나를 돌려준다 (아니면 답을 받지 않는다: Esc만)
fn draw_setup(f: &mut Frame, area: Rect, s: &mut UiState) -> bool {
    use crate::keymap::Action;
    if s.setup.keymap.is_some() {
        return draw_setup_keymap(f, area, s);
    }
    let Some(info) = &s.setup.info else { return false };
    let w = area.width.saturating_sub(4).clamp(24, 88).min(area.width);
    let inner_w = w.saturating_sub(4).max(1) as usize;
    // 늘 보일 것: 제목, 읽지 못한 것·설정 파일이 이긴다는 것, 셋과 경고, 키 안내
    let title = styled_lines(&t!("view.setup_question", agent = as_object(&info.agent)), inner_w, min_bold());
    // `--permission-mode`를 받는 CLI만 그 인자로 넘긴다고
    let intro = if ["claude", "grok"].contains(&info.agent.as_str()) { t!("view.setup_intro", agent = info.agent) } else { t!("view.setup_intro_other", agent = info.agent) };
    let intro = styled_lines(&intro, inner_w, min_dim());
    let mut notes: Vec<Line> = vec![];
    for e in &info.errors {
        notes.extend(styled_lines(e, inner_w, min_bold()));
    }
    if let Some(v) = &info.config_value {
        notes.extend(styled_lines(&t!("view.setup_config_wins", value = v, agent = info.agent), inner_w, min_bold()));
    }
    let mut rows: Vec<Line> = vec![];
    for (i, c) in info.choices.iter().enumerate() {
        let selected = s.setup.cursor == Some(i);
        let mark = if selected { "❯ " } else { "  " };
        let now = if info.answer.as_deref() == Some(c.choice.as_str()) { t!("view.current_tag") } else { "".into() };
        let head = format!("{mark}{}. ", i + 1);
        let text = format!("{}{now}  {}", c.choice, c.description);
        rows.extend(prefixed(&head, &text, inner_w, min_row(selected), min_row(selected)));
        if let Some(wn) = &c.agent_warning {
            let pad = " ".repeat(str_width(&head));
            rows.extend(prefixed(&pad, &wn.title, inner_w, Style::new(), min_bold()));
            for l in &wn.lines {
                rows.extend(prefixed(&pad, l, inner_w, Style::new(), Style::new()));
            }
            if let Some(u) = &wn.url {
                rows.extend(prefixed(&pad, u, inner_w, Style::new(), min_dim()));
            }
            rows.extend(prefixed(&pad, &t!("view.setup_copied_from", source = wn.source), inner_w, Style::new(), min_dim()));
        }
    }
    let key = s.key_name(Action::SetupPermission).map(|k| format!("{k} · ")).unwrap_or_default();
    let later = styled_lines(&t!("view.setup_later", key = key), inner_w, min_dim());
    let esc = setup_esc_text(&s.setup);
    let hint = styled_lines(&t!("view.setup_hint", esc = esc), inner_w, min_dim());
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
        let mut v = styled_lines(&t!("view.setup_too_small", n = compact.len() + 2), inner_w, min_bold());
        v.extend(styled_lines(&esc, inner_w, min_dim()));
        v.truncate(avail.max(1));
        v
    };
    let h = (body.len() as u16 + 2).min(area.height);
    let rect = Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h };
    clear_plain(f, area, rect);
    let panel = Panel::bordered().title(t!("view.setup_title").into_owned()).border_style(min_bold()).padding(Padding::horizontal(1));
    f.render_widget(Paragraph::new(body).block(panel), rect);
    !s.setup.too_small && w <= area.width
}


/// 처음 실행 창의 Esc 안내 (권한 모드·조작 고르기 쪽 같이, 화면 플러그인 pickers와 같은 글): Esc가 실제로 하는 일
fn setup_esc_text(w: &crate::setup::SetupWin) -> String {
    use crate::setup::EscDoes;
    match w.esc_does() {
        EscDoes::Later => t!("view.setup_esc_later").into_owned(),
        EscDoes::Skip => match w.keymap.as_ref().and_then(|k| k.loaded.as_deref()) {
            Some(name) => t!("view.setup_esc_skip_keeps", name = name).into_owned(),
            None => t!("view.setup_esc_skip").into_owned(),
        },
        EscDoes::Keep => t!("view.setup_esc_keep").into_owned(),
    }
}

/// 엔진 최소판 처음 실행 창의 조작 고르기 쪽: 화면 플러그인(porchr-code pickers)의 창과 같은 글·키, 색 없이. 고를 것(이름·설명)이
/// 다 보이지 않으면 까닭만 보이고 Esc만 받는다 (권한 모드 쪽과 같다)
fn draw_setup_keymap(f: &mut Frame, area: Rect, s: &mut UiState) -> bool {
    use crate::discover::KeymapFrom;
    use crate::keymap::Action;
    let Some(k) = &s.setup.keymap else { return false };
    let w = area.width.saturating_sub(4).clamp(24, 88).min(area.width);
    let inner_w = w.saturating_sub(4).max(1) as usize;
    let title = styled_lines(&t!("view.setup_keymap_question"), inner_w, min_bold());
    let intro = styled_lines(&t!("view.setup_keymap_intro"), inner_w, min_dim());
    let mut notes: Vec<Line> = vec![];
    match k.forced {
        Some(KeymapFrom::Cli) => notes.extend(styled_lines(&t!("view.setup_keymap_forced_cli"), inner_w, min_bold())),
        Some(KeymapFrom::Config) => notes.extend(styled_lines(&t!("view.setup_keymap_forced_config"), inner_w, min_bold())),
        _ => {}
    }
    let mut rows: Vec<Line> = vec![];
    for (i, c) in k.choices.iter().enumerate() {
        let selected = s.setup.cursor == Some(i);
        let mark = if selected { "❯ " } else { "  " };
        let now = if k.answer.as_deref() == Some(c.name.as_str()) { t!("view.current_tag") } else { "".into() };
        let head = format!("{mark}{}. ", i + 1);
        let desc = if c.description.is_empty() { format!("({})", c.style) } else { c.description.clone() };
        rows.extend(prefixed(&head, &format!("{}{now}  {desc}", c.name), inner_w, min_row(selected), min_row(selected)));
    }
    let key = s.key_name(Action::SetupKeymap).map(|k| format!("{k} · ")).unwrap_or_default();
    let later = styled_lines(&t!("view.setup_keymap_later", key = key), inner_w, min_dim());
    let esc = setup_esc_text(&s.setup);
    let hint = styled_lines(&t!("view.setup_keymap_hint", n = k.choices.len(), esc = esc), inner_w, min_dim());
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
        let mut v = styled_lines(&t!("view.setup_too_small", n = compact.len() + 2), inner_w, min_bold());
        v.extend(styled_lines(&esc, inner_w, min_dim()));
        v.truncate(avail.max(1));
        v
    };
    let h = (body.len() as u16 + 2).min(area.height);
    let rect = Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h };
    clear_plain(f, area, rect);
    let panel = Panel::bordered().title(t!("view.setup_keymap_title").into_owned()).border_style(min_bold()).padding(Padding::horizontal(1));
    f.render_widget(Paragraph::new(body).block(panel), rect);
    !s.setup.too_small && w <= area.width
}

/// Lua 창을 그 자리에 그리면 글이 다 보이나: 글 칸이 있고 버퍼 줄이 모두 들어간다 (감는 창이면 감은 줄까지, 아니면 줄마다 폭 안).
/// 확인 창은 무엇을 지우는지 다 보일 때만 그리고 답을 받는다
fn lua_win_fits(s: &UiState, n: crate::wins::WinName, rect: Rect) -> bool {
    let p = s.panels.borrow();
    let Some(w) = p.win(n) else { return false };
    let lines = p.lines_of(w);
    let (list, _) = panel_inner(&w.cfg, w.prompt.as_ref(), rect, lines.is_empty());
    let (width, height) = (list.width as usize, list.height as usize);
    // 감는 창은 그릴 때와 같은 감기로 센다 (넓은 글자가 끝 칸에서 넘어가는 것까지)
    let rows: usize = if w.cfg.wrap { lines.iter().map(|l| wrap_spans(chunk_spans_idx(&l.chunks, &w.cfg.winhl, Style::new(), &mut None), width).len().max(1)).sum() } else { lines.len() };
    // 감는 창은 맨 위 줄도 0이어야 한다 (넘겨 둔 감는 창은 앞 줄이 안 보인다. 감지 않는 창은 다 들어가면 그릴 때 0으로 돌아온다)
    height > 0 && rows <= height && (!w.cfg.wrap || w.view.top == 0) && (w.cfg.wrap || lines.iter().all(|l| str_width(&l.text()) <= width))
}

/// 엔진 최소판 확인 창 (가운데, 화면 플러그인의 confirm 창이 맡아 보이지 않을 때). 같은 글·키, 색 없이 (테두리·제목은 굵게,
/// 안내 줄은 흐리게: 테마와 상관없다). 다 그렸나를 돌려준다 (글 줄이 모두 들어갔다: 아니면 예·둘째 갈래를 받지 않는다)
fn draw_confirm(f: &mut Frame, area: Rect, s: &UiState) -> bool {
    let Some(c) = &s.confirm else { return false };
    let w = area.width.saturating_sub(4).clamp(20, 64);
    let inner_w = w.saturating_sub(4) as usize;
    // 설명 줄은 접는다 (자르면 영어에서 휴지통 자리가 통째로 안 보였다)
    let mut lines: Vec<Line> = c.lines.iter().flat_map(|l| wrap(l, inner_w)).map(Line::raw).collect();
    lines.push(Line::raw(""));
    lines.push(Line::styled(truncate(&crate::confirm_api::hint(c), inner_w), min_dim()));
    let want = lines.len() + 2;
    let h = (want as u16).min(area.height);
    let rect = Rect { x: area.x + (area.width.saturating_sub(w)) / 2, y: area.y + (area.height.saturating_sub(h)) / 2, width: w, height: h };
    clear_plain(f, area, rect);
    let panel = Panel::bordered().title(c.title.clone()).border_style(min_bold()).padding(Padding::horizontal(1));
    f.render_widget(Paragraph::new(lines).block(panel), rect);
    want <= area.height as usize && w <= area.width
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

/// 떠 있는 창 자리를 지운다 (양옆 한 칸도: 밑의 넓은 글자가 테두리에 반쯤 걸리지 않게). 칠하지 않는다 (엔진 최소판)
fn clear_plain(f: &mut Frame, area: Rect, rect: Rect) {
    let left = rect.x.saturating_sub(1).max(area.x);
    let right = (rect.x + rect.width + 1).min(area.x + area.width);
    f.render_widget(Clear, Rect { x: left, y: rect.y, width: right.saturating_sub(left), height: rect.height });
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

/// 엔진의 알림 (notify_api.rs): 알림 창 플러그인이 맡지 않은 떠 있는 알림 중 새것 하나의 글 (주의·오류는 수준 이름과)
fn fallback_notice(s: &UiState) -> Option<(crate::state::Level, String)> {
    s.unclaimed_notices(1).into_iter().next().map(notice_text)
}

/// 알림 한 줄의 글 (주의·오류는 수준 이름과)
fn notice_text(n: &crate::state::Notice) -> (crate::state::Level, String) {
    use crate::state::Level;
    let msg = n.msg.replace('\n', " ");
    (n.level, if n.level >= Level::Warn { format!("{}: {msg}", crate::state::level_name(n.level)) } else { msg })
}

/// 엔진의 알림 한 줄 (최소판): 알림 창 플러그인이 없거나 고장 났을 때, 엔진 상태 줄이 없으면 맨 아래 줄 오른쪽 끝에 덮어 쓴다 (색 없이,
/// 주의·오류는 굵게). 엔진 상태 줄이 있으면 그 끝에 붙는다 (draw_status)
fn draw_notice_line(f: &mut Frame, full: Rect, s: &UiState) {
    let Some((level, text)) = fallback_notice(s) else { return };
    notice_line(f, full, level, text);
}

/// 맨 아래 줄 오른쪽 끝에 알림 한 줄 (색 없이, 주의·오류는 굵게)
fn notice_line(f: &mut Frame, full: Rect, level: crate::state::Level, text: String) {
    if full.area() == 0 {
        return;
    }
    let text = format!(" {} ", truncate(&text, (full.width as usize).saturating_sub(2)));
    let w = (str_width(&text) as u16).min(full.width);
    let r = Rect { x: full.x + full.width - w, y: full.y + full.height - 1, width: w, height: 1 };
    let style = if level >= crate::state::Level::Warn { min_bold() } else { Style::new() };
    f.render_widget(Clear, r);
    f.render_widget(Paragraph::new(Line::styled(text, style)), r);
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


fn dim() -> Style {
    hl(Hl::Dim)
}

/// 사람에게 보이는 권한 모드 이름: Claude Code 안쪽 값 `default`(stream-json `init`·settings.json·`set_permission_mode` 답)는
/// `manual`로. Claude Code 2.1.327의 `--permission-mode` 고르기와 터미널 모드 줄(`⏸ manual mode on`)이 쓰는 이름이고
/// porchr 처음 실행 창도 manual이다. 기록·프로토콜 값은 받은 그대로 둔다 (표현만 바꾼다)
pub(crate) fn mode_name(mode: &str) -> &str {
    if mode == "default" { "manual" } else { mode }
}

/// 최소 상태 한 줄: 머리줄 자리를 맡은 화면 플러그인 창이 없을 때 `<세션 id 8자> · <상태> · <권한 모드>`.
/// 색 없이, bypass만 뒤집어 눈에 띄게. 권한 모드는 에이전트가 알린 것이 먼저, 모르면 porchr가 넘긴(띄우기 전이면 처음 띄울 때 넘길) 값,
/// 둘 다 모르면 빠진다. 코어와
/// 끊겼으면 끝에 알리고 다시 붙는 키를 붙인다
fn draw_status(f: &mut Frame, area: Rect, s: &UiState) {
    let st = &s.transcript.status;
    let state = st.state.unwrap_or(SessionState::Idle).name();
    // welcome 상태(세션이 없는 탭)는 세션 id·상태 대신 welcome
    let head = if s.welcome() { "welcome".to_string() } else { format!("{} · {state}", crate::sessions::short(&s.session_id)) };
    let mut spans = vec![Span::raw(head)];
    let requested = crate::status_api::requested_mode(s, s.sessions.get(&s.session_id));
    if let Some(m) = st.permission_mode.as_deref().or(requested.as_deref()) {
        spans.push(Span::raw(" · "));
        let style = if m == "bypassPermissions" { Style::new().add_modifier(Modifier::REVERSED) } else { Style::new() };
        spans.push(Span::styled(mode_name(m).to_string(), style));
    }
    // 답을 기다리는 다른 세션 (최소판에는 다른 세션 알림이 없다: 화면 묶음의 notify가 낸다)
    let others = s.sessions.waiting_others(&s.session_id).len();
    if others > 0 {
        spans.push(Span::raw(format!(" · {}", t!("view.status_others_waiting", n = others))));
    }
    if !s.connected {
        spans.push(Span::raw(format!(" · {}", t!("view.header_disconnected"))));
        // 다시 붙는 키 (바닥 안내 줄이 없는 최소판에서도 보이게)
        if let Some(k) = s.key_name(crate::keymap::Action::Reconnect) {
            spans.push(Span::raw(format!(" · {}", t!("view.status_reconnect", key = k))));
        }
    }
    // 알림 창 플러그인이 맡지 않은 알림 (최소판: 알림 창이 없다). 끊김·다시 붙는 키 뒤에 (좁으면 알림이 먼저 잘린다)
    if let Some((level, text)) = fallback_notice(s) {
        let style = if level >= crate::state::Level::Warn { min_bold() } else { Style::new() };
        spans.push(Span::raw(" · "));
        spans.push(Span::styled(text, style));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// 엔진의 최소판 찾기 줄 (`/글`, 머리줄 자리): 화면 플러그인(porchr-code statusline)이 지금 찾기 줄을 맡아 보이지 않을 때.
/// 글·자리·터미널 커서는 화면 플러그인과 같다 (오른쪽은 치는 동안 찾은 결과). 색 없이: 머리표·[없음]은 굵게, 찾은 결과는 흐리게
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
    let right_style = if cl.found.is_none() { min_bold() } else { min_dim() };
    let used = 1 + str_width(&shown);
    let pad = width.saturating_sub(used + str_width(&right));
    let line = Line::from(vec![
        Span::styled(cl.prompt().to_string(), min_bold()),
        Span::raw(shown),
        Span::raw(" ".repeat(pad)),
        Span::styled(right, right_style),
    ]);
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(line), area);
    let col = 1 + str_width(&text[shown_from..cl.input.cursor()]);
    f.set_cursor_position(Position::new(area.x + (col as u16).min(area.width.saturating_sub(1)), area.y));
}

/// 대화 창. 선택한 블록은 왼쪽에 막대를 그리고, 화면 안에 보이게 스크롤한다
/// 대화 창의 화면 줄과 그 줄의 블록 (None이면 블록 사이 빈 줄)
type TranscriptRow = (ScreenRow, Option<usize>);

/// 대화 기록 → 화면 줄. 본문 버퍼(`s.body`)도 다시 만든다. 블록마다 (처음 줄, 끝 줄) 범위도 낸다
/// 대화 창 그림 상자(`float`)의 크기와 붙는 자리. `w`는 글 폭(블록 여백 2칸을 뺀 대화 창 폭), `ranges`는 블록마다 먼저 감은 줄.
/// 폭 기본은 대화 창의 25%, 높이 기본은 그 폭에 그림 비율대로 (칸 픽셀 크기를 모르면 칸 높이를 폭의 두 배로 친다).
/// seq에 붙은 상자는 그 블록이 있을 때만, `session`을 줬으면 그 세션을 볼 때만
fn float_wants(s: &UiState, w: usize, ranges: &[(usize, usize)]) -> Vec<crate::boxflow::Want> {
    use crate::boxflow::{At, Want};
    use crate::image_api::Anchor;
    let im = s.images.borrow();
    if !im.has_placements() {
        return vec![];
    }
    let (area_w, view_h) = ((w + 2) as u16, s.wins.view(WinName::TRANSCRIPT).height as u16);
    let (cw, ch) = match crate::graphics::cell() {
        (cw, ch) if cw > 0 && ch > 0 => (cw as u32, ch as u32),
        _ => (1, 2),
    };
    let max = crate::graphics::MAX_CELLS;
    im.placements()
        // 못 푼 그림의 상자는 자리를 차지하지 않는다 (푸는 동안은 차지한다: 다 풀어도 글이 다시 감기지 않게)
        .filter(|p| p.win == WinName::TRANSCRIPT && !p.pic.failed())
        .filter_map(|p| {
            let side = p.float?;
            let at = match p.anchor {
                Anchor::End => At::End,
                Anchor::Start => At::Start,
                Anchor::Seq(seq) => {
                    if p.session.as_ref().is_some_and(|id| *id != s.session_id) {
                        return None;
                    }
                    At::Row(ranges.get(s.transcript.item_at_seq(seq)?)?.0)
                }
            };
            let cols = p.width.map(|l| l.of(area_w)).unwrap_or(area_w / 4).clamp(1, max);
            let rows = match p.height {
                Some(l) => l.of(view_h),
                // 그림 비율대로: 칸 수 × 칸 폭 / 그림 폭 × 그림 높이 / 칸 높이 (올림)
                None => ((cols as u64 * cw as u64 * p.pic.height as u64).div_ceil((p.pic.width.max(1) as u64) * ch as u64)).min(max as u64) as u16,
            }
            .clamp(1, max);
            Some(Want { key: p.id, side, cols: cols as usize, rows: rows as usize, at, clear: p.clear })
        })
        .collect()
}

/// 대화 창이 만든 줄 (그림 상자로 다시 감기 전). 줄을 만드는 데 쓰는 것이 바뀌지 않았으면 다시 쓴다 (porchr-ui#29: 그리기 비용이 세션
/// 길이에 비례했다. 가만히 있어도·글자 하나를 쳐도 모든 블록의 줄을 다시 만들었다). 블록 목록이 바뀌어도(글 조각 하나) 판이 그대로인 블록의
/// 줄은 다시 쓴다 (`blocks`). window마다 (`md_cache`와 같이 든다)
#[derive(Debug, Default, Clone)]
pub struct RowsCache {
    key: Option<RowsKey>,
    rows: Rc<Vec<TranscriptRow>>,
    /// 줄마다 본문 버퍼의 블록 (블록 사이 빈 줄은 앞 블록)
    owners: Rc<Vec<usize>>,
    ranges: Rc<Vec<(usize, usize)>>,
    /// 이 줄로 만든 본문 버퍼의 판 (`Body::built`). 그림 상자로 다시 감아 만들었으면 0 (다음에 다시 만든다)
    body: u64,
    /// 블록의 판 → 그 블록의 줄과, 그 블록이 세션 목록을 읽었으면 그때 세션 목록의 판 (`key.block`이 같은 동안만 쓴다. 세션 목록을 읽은 블록은
    /// 세션 목록의 판도 같을 때만)
    blocks: HashMap<u64, (Rc<Vec<ScreenRow>>, Option<u64>)>,
    /// 세션 목록을 읽은 블록이 있다 (조율 도구 블록의 세션 줄 …): 세션 목록이 바뀌면 줄을 다시 모은다 (그 블록만 다시 만든다)
    sessions_used: bool,
    /// 그림 상자로 다시 감은 것: (상자들, 담아 둔 줄의 판) → 다시 감은 줄 (porchr-ui#19: 상자가 있으면 그릴 때마다 줄 전체를 다시 감았다)
    flowed: Option<Flowed>,
    /// 담아 둔 줄의 판 (줄을 다시 만들 때마다 새 판)
    built: u64,
    /// 꾸미기 고리의 도는 글(`anim`)을 그린 블록: 그 블록이 창에 보이면 다음 그리기에 줄을 다시 모은다 (그 블록만 다시 만든다). 창 밖이면
    /// 그대로 둔다 (보이게 되면 다시 만든다)
    anim: Vec<usize>,
}

/// 그림 상자로 다시 감은 줄 (`RowsCache::flowed`)
#[derive(Debug, Clone)]
struct Flowed {
    built: u64,
    wants: Vec<crate::boxflow::Want>,
    rows: Rc<Vec<TranscriptRow>>,
    owners: Rc<Vec<usize>>,
    /// clear 상자 밑에 더한 빈 줄
    pads: Rc<Vec<usize>>,
    ranges: Rc<Vec<(usize, usize)>>,
    placed: Vec<crate::boxflow::Placed>,
    /// 다시 감은 줄로 만든 본문 버퍼의 판 (`Body::built`)
    body: u64,
}

/// 대화 창 줄을 만드는 데 쓰는 것 (블록 글은 판으로). 하나라도 다르면 줄을 다시 모은다
#[derive(Debug, Clone, PartialEq)]
struct RowsKey {
    /// 블록 하나의 줄을 만드는 데 쓰는 블록 밖의 것: 다르면 모든 블록을 다시 만든다
    block: BlockKey,
    /// 블록들의 판 (`TrackedVec`: 블록을 고칠 수 있게 꺼내거나 넣고 빼면 바뀐다)
    items: u64,
    /// 세션 목록의 판: 세션 목록을 읽은 블록이 있을 때만 (없으면 0: 다른 세션의 상태가 바뀌어도 줄을 다시 모으지 않는다)
    sessions: u64,
    /// 받은 마지막 이벤트
    last_seq: u64,
    /// 작업 과정(Work) 접힘·숨김 (담아 둔 것: 같으면 같은 Rc라 바로 맞댄다)
    cover: Rc<Vec<crate::model::Cover>>,
}

/// 블록 하나의 줄을 만드는 데 쓰는 블록 밖의 것 (`Cx`·테마·꾸미기 고리). 블록의 줄은 블록과 이것으로만 정해진다
#[derive(Debug, Clone, PartialEq)]
struct BlockKey {
    session: String,
    width: usize,
    /// 테마·이름표, 아이콘 묶음, 꾸미기 고리 (Rc 자리와 판)
    theme: u64,
    icons: u64,
    decor: (usize, u64),
    cwd: String,
    cancel: Option<String>,
    /// 에이전트 CLI가 알린 모델 (spec 줄의 모델 표시 이름)
    models: Vec<porchr_proto::AgentModel>,
    /// 오늘 날 (턴 끝 줄의 끝난 때: 오늘이면 시각만)
    day: String,
}

fn rows_key(s: &UiState, w: usize, cover: Rc<Vec<crate::model::Cover>>) -> RowsKey {
    RowsKey {
        block: BlockKey {
            session: s.session_id.clone(),
            width: w,
            theme: crate::theme::generation(),
            icons: crate::icons::generation(),
            decor: (Rc::as_ptr(&s.decor) as usize, s.decor.generation()),
            cwd: s.cwd.clone(),
            cancel: s.key_names.get(&crate::keymap::Action::Cancel).cloned(),
            models: s.transcript.models.clone(),
            day: crate::decor::day(crate::decor::now_ms()),
        },
        items: s.transcript.items.generation(),
        sessions: if s.rows_cache.sessions_used { s.sessions.list.generation() } else { 0 },
        last_seq: s.transcript.last_seq,
        cover,
    }
}

/// 대화 창의 줄과 블록마다의 줄 범위 `[시작, 끝)`. 본문 버퍼도 그 줄로 다시 만든다 (줄이 그대로고 버퍼가 그 줄로 만든 것이면 그대로 둔다).
/// `prev_h`는 앞에 그린 창 높이 (폭이 바뀌어 다시 감을 때 그때 보이던 곳을 본다)
fn transcript_rows(s: &mut UiState, w: usize, prev_h: usize) -> (Rc<Vec<TranscriptRow>>, Rc<Vec<(usize, usize)>>) {
    // 고른 블록이 그사이 자란 작업 과정에 들었으면 줄 있는 블록으로 (window마다 이 길로 그린다, porchr#62)
    s.keep_selected_shown();
    let key = rows_key(s, w, s.work_cover());
    let mut keep = None;
    if s.rows_cache.key.as_ref() != Some(&key) || anim_shown(s) {
        // 같은 세션을 다른 폭으로 다시 감는다: 보던 곳을 글로 붙잡아 둔다 (porchr-ui#30)
        if s.rows_cache.key.as_ref().is_some_and(|k| k.block.session == key.block.session && k.block.width != key.block.width) {
            keep = view_anchor(s, prev_h);
        }
        // 블록 밖의 것이 그대로면 판이 같은 블록의 줄은 다시 쓴다
        let blocks = match &s.rows_cache.key {
            Some(k) if k.block == key.block => std::mem::take(&mut s.rows_cache.blocks),
            _ => HashMap::new(),
        };
        s.rows_cache.anim.clear();
        s.rows_cache.sessions_used = false;
        let cover = key.cover.clone();
        let (rows, owners, ranges, blocks) = build_rows(s, w, &cover, blocks);
        let anim = std::mem::take(&mut s.rows_cache.anim);
        let sessions_used = s.rows_cache.sessions_used;
        let mut key = key;
        key.sessions = if sessions_used { s.sessions.list.generation() } else { 0 };
        s.rows_cache = RowsCache {
            key: Some(key),
            rows: Rc::new(rows),
            owners: Rc::new(owners),
            ranges: Rc::new(ranges),
            body: 0,
            blocks,
            flowed: None,
            built: crate::tracked::fresh(),
            anim,
            sessions_used,
        };
    }
    let out = rows_and_body(s, w);
    if let Some(a) = keep {
        restore_view(s, a);
    }
    out
}

/// 도는 글을 그린 블록이 창에 보이나 (앞에 그린 줄 범위와 지금 보이는 곳으로). 창 밖의 도는 글로 그리기마다 줄을 다시 모으고 본문 버퍼를
/// 다시 만들지 않는다
fn anim_shown(s: &UiState) -> bool {
    let c = &s.rows_cache;
    if c.anim.is_empty() {
        return false;
    }
    let ranges = match &c.flowed {
        Some(f) if f.built == c.built => &f.ranges,
        _ => &c.ranges,
    };
    let v = s.wins.view(WinName::TRANSCRIPT);
    let (top, bottom) = (v.top, v.top + v.height.max(1));
    c.anim.iter().any(|i| ranges.get(*i).is_none_or(|&(a, b)| a < bottom && b > top))
}

/// 다시 감기 전에 보이던 곳 (porchr-ui#30)
enum ViewAnchor {
    /// 커서가 창 안에 있었다: 커서 줄이 창 안에서 위에서 몇째 줄이었나 (커서는 본문 버퍼가 글 자리로 지킨다)
    Cursor(usize),
    /// 커서가 창 밖이었다: 맨 위 줄의 글 자리 (블록, 블록 안 위치)
    Top((usize, usize)),
}

/// `height`: 앞에 그린 창 높이 (터미널 크기가 바뀌면 폭과 높이가 같이 바뀐다: 새 높이로 보면 창 밖이던 커서가 창 안으로 친다)
fn view_anchor(s: &UiState, height: usize) -> Option<ViewAnchor> {
    if s.body.is_empty() {
        return None;
    }
    let v = s.wins.view(WinName::TRANSCRIPT);
    let cur = s.body.row_of(s.body.cursor());
    if (v.top..v.top + height.max(1)).contains(&cur) {
        return Some(ViewAnchor::Cursor(cur - v.top));
    }
    let row = s.body.rows.get(v.top)?;
    Some(ViewAnchor::Top(s.body.anchor_of(row.start)))
}

/// 다시 감은 뒤 보이던 곳으로: 커서는 창 안 같은 줄에 (위가 모자라면 맨 위부터), 아니면 같은 글이 맨 위에
fn restore_view(s: &mut UiState, a: ViewAnchor) {
    let top = match a {
        ViewAnchor::Cursor(d) => s.body.row_of(s.body.cursor()).saturating_sub(d),
        ViewAnchor::Top(at) => s.body.row_of(s.body.pos_of(at)),
    };
    s.wins.view_mut(WinName::TRANSCRIPT).top = top;
}

/// 담아 둔 줄로 본문 버퍼를 맞추고 그 줄을 준다 (그림 상자가 있으면 다시 감은 줄)
fn rows_and_body(s: &mut UiState, w: usize) -> (Rc<Vec<TranscriptRow>>, Rc<Vec<(usize, usize)>>) {
    let (rows, owners, ranges) = (s.rows_cache.rows.clone(), s.rows_cache.owners.clone(), s.rows_cache.ranges.clone());
    // 대화 창 안 그림 상자 (`porchr.image.place`의 float): 상자 옆 줄을 좁게 다시 감는다 (boxflow.rs)
    let wants = float_wants(s, w, &ranges);
    if wants.is_empty() {
        s.flow_boxes.clear();
        if s.rows_cache.body != 0 && s.rows_cache.body == s.body.built() && !s.body.pending() {
            return (rows, ranges);
        }
        fill_body(s, &rows, &owners, &[]);
        s.rows_cache.body = s.body.built();
        return (rows, ranges);
    }
    // 담아 둔 줄과 상자가 그대로면 다시 감은 것을 다시 쓴다 (본문 버퍼도 그것으로 만든 것이면 그대로)
    let built = s.rows_cache.built;
    if !s.rows_cache.flowed.as_ref().is_some_and(|fl| fl.built == built && fl.wants == wants) {
        let f = crate::boxflow::flow((*rows).clone(), (*owners).clone(), w, &wants);
        let ranges: Vec<(usize, usize)> = ranges.iter().map(|&(a, b)| (f.map[a], f.map[b])).collect();
        s.rows_cache.flowed =
            Some(Flowed { built, wants, rows: Rc::new(f.rows), owners: Rc::new(f.owners), pads: Rc::new(f.pads), ranges: Rc::new(ranges), placed: f.placed, body: 0 });
    }
    let fl = s.rows_cache.flowed.clone().expect("flowed");
    s.flow_boxes = fl.placed.clone();
    if fl.body == 0 || fl.body != s.body.built() || s.body.pending() {
        fill_body(s, &fl.rows, &fl.owners, &fl.pads);
        if let Some(f) = s.rows_cache.flowed.as_mut() {
            f.body = s.body.built();
        }
    }
    // 상자 없이 담아 둔 줄로 만든 본문 버퍼가 아니다 (상자가 없어지면 다시 만든다)
    s.rows_cache.body = 0;
    (fl.rows, fl.ranges)
}

/// 본문 버퍼를 그린 줄로 다시 만든다 (`pads`: clear 상자 밑에 더한 빈 줄)
fn fill_body(s: &mut UiState, rows: &[TranscriptRow], owners: &[usize], pads: &[usize]) {
    let mut b = BodyBuilder::default();
    for (i, ((r, _), owner)) in rows.iter().zip(owners).enumerate() {
        if pads.binary_search(&i).is_ok() {
            // clear 상자 밑에 더한 빈 줄: 글이 없고 커서가 서지 않는다
            b.pad_row(*owner);
            continue;
        }
        // 앞 2칸은 블록 여백(고른 블록의 ▌)이다
        b.row(&r.content(), r.deco + 2, r.joint.as_deref(), *owner);
        b.mark_links(&r.links, 2);
        if let Some(k) = r.image {
            let (from, to) = r.text_cols();
            b.mark_image(k, (from + 2, to + 2));
        }
    }
    // 본문 커서가 맨 아래 줄이면 새 글을 따라간다 (고르는 중이 아닐 때. 입력창에 있는 동안에도)
    let follow = s.body.visual().is_none();
    s.body.rebuild(b, follow);
}

/// 만든 줄: (줄, 줄마다의 블록, 블록마다의 줄 범위, 블록의 판 → 그 블록의 줄과 읽은 세션 목록의 판)
type BuiltRows = (Vec<TranscriptRow>, Vec<usize>, Vec<(usize, usize)>, HashMap<u64, (Rc<Vec<ScreenRow>>, Option<u64>)>);

/// 블록마다 줄을 만든다. `blocks`(블록의 판 → 줄)에 있는 블록은 그 줄을 다시 쓴다 (블록 밖의 것이 그대로일 때만 준다. 세션 목록을 읽은 블록은
/// 세션 목록의 판도 같을 때만). 세션 목록을 읽은 블록이 있으면 `rows_cache.sessions_used`
fn build_rows(s: &mut UiState, w: usize, cover: &[crate::model::Cover], mut blocks: HashMap<u64, (Rc<Vec<ScreenRow>>, Option<u64>)>) -> BuiltRows {
    let mut kept: HashMap<u64, (Rc<Vec<ScreenRow>>, Option<u64>)> = HashMap::with_capacity(s.transcript.items.len());
    let sessions_gen = s.sessions.list.generation();
    let mut out: Vec<TranscriptRow> = Vec::new();
    // 줄마다 본문 버퍼의 블록 (블록 사이 빈 줄은 앞 블록에 든다)
    let mut owners: Vec<usize> = Vec::new();
    let mut ranges = Vec::new();
    // 작업 과정(Work, porchr#62, `cover`): 접힌 Work는 첫 블록의 한 줄, 둘째부터는 줄이 없다. 숨긴 Work는 줄이 없다 (블록 사이 빈 줄도)
    let running = s.running_work();
    // 마지막으로 줄을 낸 블록 (블록 사이 빈 줄은 그 블록에 든다)
    let mut owner: Option<usize> = None;
    for (i, item) in s.transcript.items.iter().enumerate() {
        if !cover[i].has_rows() {
            ranges.push((out.len(), out.len()));
            continue;
        }
        if let Some(prev) = owner {
            // 블록 사이 빈 줄 (앞 블록에 든다). 커서가 다른 줄과 같은 열(여백 2칸 뒤)에 서게 장식 폭은 2 (아래 본문 버퍼에 넣을 때 여백 2칸을 더한다)
            out.push((ScreenRow::plain(Line::raw("")), None));
            owners.push(prev);
        }
        owner = Some(i);
        let start = out.len();
        let session_agent = s.sessions.get(&s.session_id).map(|i| i.agent.as_str());
        let cx = Cx {
            cwd: &s.cwd,
            sessions: &s.sessions.list,
            cancel_key: s.key_names.get(&crate::keymap::Action::Cancel).map(String::as_str),
            session_agent,
            decor: Some(&s.decor),
            nested: false,
            models: &s.transcript.models,
        };
        // 에이전트 글·받은 글은 Markdown. 스트리밍 중에는 글이 길어질 때만 다시 그린다
        let mut md = |text: &str| match s.md_cache.get(&i) {
            Some((len, cw, rs)) if *len == text.len() && *cw == w => rs.clone(),
            _ => {
                let rs = crate::markdown::render_rows(text, w, Style::new());
                s.md_cache.insert(i, (text.len(), w, rs.clone()));
                rs
            }
        };
        let gen = s.transcript.items.generation_of(i).unwrap_or_default();
        let rows = match item {
            _ if matches!(cover[i], crate::model::Cover::Head(_)) => {
                let crate::model::Cover::Head(n) = cover[i] else { unreachable!() };
                HOOK_ANIM.with(|f| f.set(false));
                SESSIONS_READ.with(|f| f.set(false));
                let row = work_fold_row(&s.transcript.items[i..i + n], running == Some(i), w, &cx);
                // 접힌 줄 글 고리의 도는 글도 (이 줄은 늘 다시 만든다)
                if HOOK_ANIM.with(|f| f.replace(false)) {
                    s.rows_cache.anim.push(i);
                }
                if SESSIONS_READ.with(|f| f.replace(false)) {
                    s.rows_cache.sessions_used = true;
                }
                Rc::new(vec![row])
            }
            _ => {
                HOOK_ANIM.with(|f| f.set(false));
                let (rows, used) = match blocks.remove(&gen) {
                    Some((rows, used)) if used.is_none_or(|g| g == sessions_gen) => (rows, used),
                    _ => {
                        SESSIONS_READ.with(|f| f.set(false));
                        let rows = Rc::new(match item {
                            Item::Agent { text, .. } => md(text),
                            Item::Message(m) => {
                                let mut v = message_head(m, w, &cx);
                                v.extend(md(&m.text));
                                v
                            }
                            _ => item_lines(item, w, &cx),
                        });
                        (rows, SESSIONS_READ.with(|f| f.replace(false)).then_some(sessions_gen))
                    }
                };
                s.rows_cache.sessions_used |= used.is_some();
                // 고리의 도는 글(`anim`)을 그린 블록은 담아 두지 않고 다음 그리기에 다시 만든다 (그때의 칸으로)
                if HOOK_ANIM.with(|f| f.replace(false)) {
                    s.rows_cache.anim.push(i);
                } else {
                    kept.insert(gen, (rows.clone(), used));
                }
                rows
            }
        };
        for r in rows.iter() {
            out.push((r.clone(), Some(i)));
            owners.push(i);
        }
        ranges.push((start, out.len()));
    }
    (out, owners, ranges, kept)
}

/// 본문 버퍼를 지금 대화 기록으로 다시 만든다 (찾기·마크가 접힌 블록을 펴고 바로 커서를 옮길 때, jump.rs). 그린 적이 없으면 하지 않는다
pub fn rebuild_body(s: &mut UiState) {
    // 대화 창의 본문 버퍼를 (canvas window에 포커스가 있으면 그 본문 버퍼가 아니라 바꿔 둔 대화 창 것을)
    s.with_transcript_body(|s| {
        let (w, h) = (s.body_view().width, s.body_view().height);
        if w > 0 {
            let _ = transcript_rows(s, w, h);
        }
    });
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

/// `lead`: lead window (지금 상태의 보기). 돌아온 세션의 자리로 가는 것은 lead에서만 (porchr-ui#31)
fn draw_transcript(f: &mut Frame, area: Rect, s: &mut UiState, lead: bool) {
    let width = area.width.saturating_sub(2) as usize;
    // 포커스 모양 (목록 창을 연 대화 창도: 고른 블록 표·스크롤이 그대로)
    let focused = s.looks_focused(WinName::TRANSCRIPT);
    let h = area.height as usize;
    let view = s.wins.view_mut(crate::wins::WinName::TRANSCRIPT);
    let prev_h = std::mem::replace(&mut view.height, h);
    view.width = width.max(4);
    // 보이는 곳은 줄을 만든 뒤에 읽는다 (폭이 바뀌어 다시 감았으면 보던 글로 옮겨 두었다)
    let (rows, ranges) = transcript_rows(s, width.max(4), prev_h);
    if lead {
        s.take_restore();
    }
    let mut top = s.wins.view(crate::wins::WinName::TRANSCRIPT).top;
    if rows.is_empty() {
        // 대화가 시작되기 전: 흐린 안내 줄 하나. 포커스가 있으면 고른 블록처럼 안내 줄 앞에 ▌ (블록 단위 조작에도 포커스가 보이게),
        // 글자 커서(플러그인 normal·visual)면 빈 버퍼의 nvim처럼 첫 줄 첫 칸(블록 여백 2칸 뒤)에 터미널 커서
        let keys = format!("{}{}", s.hint(crate::keymap::Action::FocusNext, &t!("view.hint_focus_next")), s.hint_named("keymap.list", &t!("view.hint_all_keys")));
        let gutter = if focused { Span::styled("▌ ", hl(Hl::BlockBar)) } else { Span::raw("  ") };
        let hint = Span::styled(t!("view.transcript_empty", keys = keys).into_owned(), dim());
        f.render_widget(Paragraph::new(Line::from(vec![gutter, hint])), area);
        if s.body_cursor() && area.height > 0 {
            f.set_cursor_position(Position::new(area.x + 2.min(area.width.saturating_sub(1)), area.y));
        }
        return;
    }
    // 글자 커서 (플러그인 normal·visual): 커서가 있는 블록이 고른 블록. 커서 위아래에 scrolloff 줄을 남긴다 (입력창과 같다)
    let cursor = s.body_cursor();
    s.sync_selected();
    let max_scroll = rows.len().saturating_sub(h);
    if cursor {
        let so = if s.mouse_hold { 0 } else { input_scrolloff(h) };
        top = s.body.scroll_for_cursor(top, h, so);
    } else if focused && s.wheel_free {
        // 블록 단위를 바퀴·끌기·누르기로 줄 단위로 넘겼다: 보이는 곳은 그대로. 맨 아래였으면 새 글을 따라가되 마우스로 누른 블록
        // (`block_pinned`)은 밀어내지 않는다. 바퀴로 고른 블록이 보이는 곳 밖으로 나갔으면 보이는 블록 가운데 맨 위(위로 나갔으면)·맨 아래(아래로 나갔으면)를 고른다
        // (블록 사이 빈 줄은 어느 블록의 자리도 아니다)
        let seen = |t: usize, (a, b): (usize, usize)| a < b && a < t + h && b > t;
        let sel = ranges.get(s.selected).copied();
        top = top.min(max_scroll);
        if s.body_follow && (!s.block_pinned || sel.is_none_or(|r| seen(max_scroll, r))) {
            top = max_scroll;
        }
        if let Some(r) = sel.filter(|r| !seen(top, *r)) {
            let mut shown = ranges.iter().enumerate().filter(|(_, x)| seen(top, **x)).map(|(i, _)| i);
            let pick = if r.1 <= top { shown.next() } else { shown.last() };
            if let Some(i) = pick {
                s.selected = i;
            }
        }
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
        // 미리 보기(`porchr.transcript.peek`): 그 블록이 위쪽에 보이게 (앞 몇 줄을 남긴다). 입력창으로 가도 남는다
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
    // 블록 visual은 화면 줄마다 네모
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
    // flash.nvim식 찾기 (flash.rs): 이 창에서 찾는 중이면
    let flash_paint = if focused { s.flash_paint(WinName::TRANSCRIPT) } else { None };
    // 링크 칸: (화면 줄, 블록, 줄의 링크들). 줄을 그린 뒤 그 칸을 남긴다 (OSC 8을 꺼도: 클릭으로 연다)
    let mut row_links: Vec<(u16, usize, Vec<crate::wrap::RowLink>)> = vec![];
    let visible: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(top)
        .take(h)
        .map(|(ri, (row, item))| {
            let item = *item;
            if !row.links.is_empty() {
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
            spans.extend(row.line.spans.iter().cloned());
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
            if let Some(p) = &flash_paint {
                line = paint_flash(s, line, ri, p);
            }
            line
        })
        .collect();
    f.render_widget(Paragraph::new(visible), area);
    // 블록 여백("▌ "·"  ")은 2칸
    for (dy, item, links) in row_links {
        record_links(f.buffer_mut(), area, area.y + dy, area.x + 2, item, &links, &mut s.link_cells);
    }
    let session = s.session_id.clone();
    crate::scrollbar::draw(f, area, s, WinName::TRANSCRIPT, session, rows.len(), top);
    if cursor {
        let p = s.body.cursor();
        let r = s.body.row_of(p);
        if r >= top && r < top + h {
            let col = (s.body.col_of(p) as u16).min(area.width.saturating_sub(1));
            f.set_cursor_position(Position::new(area.x + col, area.y + (r - top) as u16));
        }
    }
}

/// canvas window의 글 칸 (틀 없이 window 자리 그대로)
fn canvas_inner(r: Rect) -> Rect {
    r
}

/// canvas 줄 앞 여백 (칸)
const CANVAS_PAD: usize = 1;

/// window 사이 줄 (`│`·`─`)
/// lead가 아닌 session window 하나 (porchr#51): 그 window의 보기(스크롤·글자 커서·고른 블록)로 대화 창 길 그대로 그린다. 포커스는 lead나 다른
/// 창에 있으니 포커스 모양 없이 (고른 블록 표·글자 커서 없이). 틀은 대화 창 것. 다른 세션을 보이는 window는 그 세션의 몫으로 (porchr#52)
fn draw_session_win(f: &mut Frame, s: &mut UiState, name: WinName, rect: Rect, tcfg: &crate::panel::WinCfg) {
    let Some(id) = crate::splits::session_id(name) else { return };
    let Some(session) = s.tab.session_of(id).map(String::from) else { return };
    let welcome = session.is_empty();
    if tcfg.border != crate::panel::Border::None || tcfg.padding != [0; 4] || !tcfg.winhl.is_empty() {
        f.render_widget(frame_block(tcfg, false, false), rect);
    }
    let inner = panel_inner(tcfg, None, rect, false).0;
    if inner.area() == 0 {
        return;
    }
    s.text_rects.push((name, inner));
    if welcome {
        draw_welcome(f, inner, s);
        return;
    }
    s.with_session(&session, |s| {
        s.with_session_view(id, |s| {
            // 그리는 동안 포커스를 그 window 이름으로 (포커스 모양·글자 커서·미리 보기는 lead 것)
            let focus = std::mem::replace(&mut s.focus, name);
            let peek = s.peek.take();
            let was = s.use_body(WinName::TRANSCRIPT);
            draw_transcript(f, inner, s, false);
            s.use_body(was);
            stamp_images(f, s, WinName::TRANSCRIPT, inner);
            s.peek = peek;
            s.focus = focus;
        })
    });
}

/// window 사이 줄 (`WinBorderNC`). `cur`(지금 window의 자리)에 닿는 칸은 `WinBorder`: 세로 줄은 그 window 옆 줄들, 가로 줄은 그 window
/// 위·아래 칸들, 그리고 그 window 모서리의 이음새. 줄이 만나는 칸은 이음새(`├ ┤ ┬ ┴ ┼`, nvim처럼 반 칸 틈 없이). buffer 자리(`slot`) 맨 위에서 시작하는 세로 줄은 그 위 빈
/// 여백(`pad`줄까지, 배치의 `pad_top`)을 지나 올라가고, 바로 위 칸이 가로 줄(buffer 줄 아래 구분선)이면 거기에 잇는다: 칸 가운데 줄 `─`·`┴`는
/// `┬`·`┼`로, 칸 맨 위 줄 `▔`는 `│`로 (세로 줄의 위 끝이 `▔`와 만나 ┬ 모양이 된다)
pub(crate) fn draw_seps(f: &mut Frame, seps: &[crate::splits::Sep], cur: Option<Rect>, slot: Rect, pad: u16, placed: &[crate::layout::Placed]) {
    use std::collections::HashMap;
    let (dim, lit) = (hl(Hl::WinBorderNC), hl(Hl::WinBorder));
    let area = f.area();
    // 줄 칸 → (세로 줄인가, 칠하나)
    let mut cells: HashMap<(u16, u16), (bool, bool)> = HashMap::new();
    for sep in seps {
        let r = sep.rect.intersection(area);
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                // 줄 방향으로 한 칸 더: 그 window 모서리의 이음새도 (tmux 활성 패인 테두리의 모서리처럼)
                let lit = cur.is_some_and(|w| {
                    if sep.vertical {
                        (x + 1 == w.x || x == w.x + w.width) && (w.y.saturating_sub(1)..=w.y + w.height).contains(&y)
                    } else {
                        (y + 1 == w.y || y == w.y + w.height) && (w.x.saturating_sub(1)..=w.x + w.width).contains(&x)
                    }
                });
                cells.insert((x, y), (sep.vertical, lit));
            }
        }
    }
    // 위 여백을 지나 올라가는 세로 줄 (buffer 줄 구분선에 닿으면 거기에 이음새)
    let mut joins: Vec<(u16, u16)> = vec![];
    for sep in seps.iter().filter(|s| s.vertical && s.rect.y == slot.y && s.rect.width > 0) {
        let x = sep.rect.x;
        let lit = cells.get(&(x, sep.rect.y)).is_some_and(|c| c.1);
        let covered = |y: u16| placed.iter().any(|p| !p.floating && p.rect.contains(Position::new(x, y)));
        let mut y = sep.rect.y;
        let mut climbed = 0;
        while climbed < pad && y > area.y {
            let above = f.buffer_mut().cell(Position::new(x, y - 1)).map(|c| c.symbol().to_string());
            if above.as_deref() != Some(" ") || covered(y - 1) {
                break;
            }
            y -= 1;
            climbed += 1;
            cells.insert((x, y), (true, lit));
        }
        if y > area.y {
            joins.push((x, y - 1));
        }
    }
    let vert = |x: u16, y: u16| cells.get(&(x, y)).is_some_and(|c| c.0);
    let horiz = |x: u16, y: u16| cells.get(&(x, y)).is_some_and(|c| !c.0);
    let buf = f.buffer_mut();
    for (&(x, y), &(vertical, on)) in &cells {
        let sym = if vertical {
            let (l, r) = (x > 0 && horiz(x - 1, y), horiz(x + 1, y));
            match (l, r) {
                (true, true) => "┼",
                (false, true) => "├",
                (true, false) => "┤",
                _ => "│",
            }
        } else {
            let (u, d) = (y > 0 && vert(x, y - 1), vert(x, y + 1));
            match (u, d) {
                (true, true) => "┼",
                (true, false) => "┴",
                (false, true) => "┬",
                _ => "─",
            }
        };
        if let Some(c) = buf.cell_mut(Position::new(x, y)) {
            c.set_symbol(sym);
            c.set_style(if on { lit } else { dim });
        }
    }
    // 바로 위의 가로 줄(그 칸의 색 그대로)에 세로 줄을 잇는다
    for (x, y) in joins {
        if let Some(c) = buf.cell_mut(Position::new(x, y)) {
            let sym = match c.symbol() {
                "─" => Some("┬"),
                "┴" => Some("┼"),
                "▔" => Some("│"),
                _ => None,
            };
            if let Some(sym) = sym {
                c.set_symbol(sym);
            }
        }
    }
}

/// 지금 window 표시의 줄 수
pub(crate) const FOCUS_MARK_ROWS: u16 = 3;

/// 지금 window 표시: window 안 맨 오른쪽 칸(window가 둘 이상일 때 비워 둔 칸, [`split_placed`])의 위 3줄을 한 칸 통째로 입력창 테두리
/// 색(`WinBorder`의 글자색)으로 칠한다. 가장 오른쪽 window는 오른쪽에 나눔 줄이 없어 window 안에 그린다. 바탕만 칠하지 않고 `█` 글자로
/// 그린다: 화면 배경 그림은 바탕색 위·글 밑이라 바탕만 칠한 칸은 그림에 가려진다 (나눔 줄처럼 글자는 보인다). 바탕도 같은 색 (글꼴의 `█`에
/// 줄 사이 틈이 있어도). `WinBorder`에 글자색이 없으면 터미널 기본 글자색의 `█`
pub(crate) fn draw_focus_mark(f: &mut Frame, edge: Rect) {
    let fill = match hl(Hl::WinBorder).fg {
        Some(c) if c != Color::Reset => Style::new().fg(c).bg(c),
        _ => Style::new(),
    };
    let r = Rect { height: edge.height.min(FOCUS_MARK_ROWS), ..edge }.intersection(f.area());
    let buf = f.buffer_mut();
    for y in r.y..r.y + r.height {
        for x in r.x..r.x + r.width {
            if let Some(c) = buf.cell_mut(Position::new(x, y)) {
                c.reset();
                c.set_symbol("█");
                c.set_style(fill);
            }
        }
    }
}

/// welcome window의 엔진 기본 줄 (조각: 글, 이름표): 첫 글 안내와 주요 키 (묶인 것만)
fn welcome_default(s: &UiState) -> Vec<Vec<(String, Option<&'static str>)>> {
    use crate::keymap::Action;
    let path = home_short(s.launch_cwd.as_deref().unwrap_or(&s.cwd));
    let mut v = vec![vec![(t!("canvas.welcome_title").into_owned(), Some("Info"))], vec![], vec![(t!("canvas.welcome_send", path = path).into_owned(), Some("Dim"))], vec![]];
    let keys = [
        (s.key_name(Action::NewSession).map(String::from), t!("canvas.welcome_new")),
        (s.screen_key_names.get("session.pick").cloned(), t!("canvas.welcome_pick")),
        (s.screen_key_names.get("canvas.pick").cloned(), t!("canvas.welcome_canvas")),
        (s.key_name(Action::Quit).map(String::from), t!("canvas.welcome_quit")),
    ];
    for (key, what) in keys {
        if let Some(k) = key {
            v.push(vec![(t!("canvas.welcome_keys", key = k, what = what).into_owned(), None)]);
        }
    }
    v
}

/// welcome window (porchr#46): 꾸미기 고리 `welcome`이 돌려준 줄 (화면 플러그인: 조작 플러그인에 맞는 키), 없으면 엔진 기본. 줄 묶음을 가운데에
/// (넘치는 줄은 감는다: 좁은 window의 긴 폴더 경로). 본문 버퍼가 아니다 (커서·찾기 없음)
fn draw_welcome(f: &mut Frame, area: Rect, s: &mut UiState) {
    let default = welcome_default(s);
    let ctx = || {
        serde_json::json!({
            "launch_cwd": s.launch_cwd.as_deref().unwrap_or(&s.cwd),
            "default": default.iter().map(|l| crate::decor::chunks_json(&l.iter().map(|(t, h)| (t.as_str(), *h)).collect::<Vec<_>>())).collect::<Vec<_>>(),
        })
    };
    let chunks: Vec<Vec<crate::panel::Chunk>> = match Cx::of(s).decorate(Kind::Welcome, ctx) {
        Out::Lines(lines) => lines.into_iter().map(|(l, _)| l).collect(),
        _ => default.iter().map(|l| l.iter().map(|(t, h)| crate::panel::Chunk { text: t.clone(), hl: h.map(String::from), ..Default::default() }).collect()).collect(),
    };
    draw_centered(f, area, &chunks);
}

/// 시작 화면 메뉴 (porchr#79): (동작 이름, 이름표) 이 차례로. 키는 시작 화면 window에 묶인 것 (`UiState::start_keys`: 조작 플러그인과 내장 키맵),
/// 묶이지 않은 동작은 빠지고 이 밖의 동작에 묶은 키는 끝에 (이름표는 키 설명)
const START_MENU: [&str; 8] = ["session.pick", "canvas.pick", "snapshot.restore", "session.recent", "start.new", "search.sessions", "tree.toggle", "quit"];

/// 시작 화면 메뉴의 이름표 (짧게: Restore 등)
fn start_label(action: &str) -> std::borrow::Cow<'static, str> {
    match action {
        "session.pick" => t!("start.find_sessions"),
        "canvas.pick" => t!("start.find_canvas"),
        "snapshot.restore" => t!("start.restore"),
        "session.recent" => t!("start.recent"),
        "start.new" => t!("start.new"),
        "search.sessions" => t!("start.search"),
        "tree.toggle" => t!("start.tree"),
        "quit" => t!("start.quit"),
        a => std::borrow::Cow::Owned(a.to_string()),
    }
}

/// 시작 화면 메뉴 항목 하나
pub(crate) struct StartItem {
    pub key: String,
    pub label: String,
    pub action: String,
    /// 지금 할 수 있나 (되살릴 ui-snapshot이 없으면 Restore는 흐리게)
    pub available: bool,
}

/// 시작 화면 메뉴 항목 (화면 플러그인 고리 `start`의 ctx.items, 엔진 기본 줄)
pub(crate) fn start_items(s: &UiState) -> Vec<StartItem> {
    let mut out: Vec<StartItem> = vec![];
    let available = |a: &str| a != "snapshot.restore" || s.restore_ready;
    for action in START_MENU {
        if let Some((_, key, _)) = s.start_keys.iter().find(|(n, _, _)| n == action) {
            out.push(StartItem { key: key.clone(), label: start_label(action).into_owned(), action: action.to_string(), available: available(action) });
        }
    }
    for (n, key, desc) in &s.start_keys {
        if !START_MENU.contains(&n.as_str()) {
            out.push(StartItem { key: key.clone(), label: desc.clone(), action: n.clone(), available: true });
        }
    }
    out
}

/// 시작 화면 제목 줄: 꾸미기 고리 `start_title`(테마 플러그인)이 돌려준 줄, 없으면 `porchr` 한 줄
fn start_title(s: &UiState) -> Vec<Vec<crate::panel::Chunk>> {
    let default = vec![vec![("porchr".to_string(), Some("Info"))]];
    let ctx = || serde_json::json!({ "default": default.iter().map(|l| crate::decor::chunks_json(&l.iter().map(|(t, h)| (t.as_str(), *h)).collect::<Vec<_>>())).collect::<Vec<_>>() });
    match Cx::of(s).decorate(Kind::StartTitle, ctx) {
        Out::Lines(lines) => lines.into_iter().map(|(l, _)| l).collect(),
        _ => default.iter().map(|l| l.iter().map(|(t, h)| crate::panel::Chunk { text: t.clone(), hl: h.map(String::from), ..Default::default() }).collect()).collect(),
    }
}

/// 시작 화면의 엔진 기본 줄: 제목, 빈 줄, 메뉴 (이름표 왼쪽, 키 오른쪽 열), 코어와 끊겼으면 알림 줄
fn start_default(title: &[Vec<crate::panel::Chunk>], items: &[StartItem], connected: bool) -> Vec<Vec<crate::panel::Chunk>> {
    let chunk = |t: String, h: Option<&str>| crate::panel::Chunk { text: t, hl: h.map(String::from), ..Default::default() };
    let w = items.iter().map(|i| str_width(&i.label)).max().unwrap_or(0);
    let kw = items.iter().map(|i| str_width(&i.key)).max().unwrap_or(0);
    // 제목은 메뉴 폭 가운데에
    let mut v: Vec<Vec<crate::panel::Chunk>> = title
        .iter()
        .map(|l| {
            let tw: usize = l.iter().map(|c| str_width(&c.text)).sum();
            let mut line = vec![chunk(" ".repeat((w + 4 + kw).saturating_sub(tw) / 2), None)];
            line.extend(l.iter().cloned());
            line
        })
        .collect();
    v.push(vec![]);
    for i in items {
        let pad = " ".repeat(w.saturating_sub(str_width(&i.label)) + 4);
        let hl = if i.available { None } else { Some("Dim") };
        v.push(vec![chunk(format!("{}{pad}", i.label), hl), chunk(i.key.clone(), Some(if i.available { "Info" } else { "Dim" }))]);
    }
    if !connected {
        v.push(vec![]);
        v.push(vec![chunk(t!("start.disconnected").into_owned(), Some("Warn"))]);
    }
    v
}

/// 시작 화면 window (porchr#79): 꾸미기 고리 `start`가 돌려준 줄 (화면 플러그인: ctx에 제목 줄·메뉴 항목), 없으면 엔진 기본. 줄 묶음을 welcome처럼
/// 가운데에 (넘치는 줄은 감는다)
fn draw_start(f: &mut Frame, area: Rect, s: &mut UiState) {
    let title = start_title(s);
    let items = start_items(s);
    let default = start_default(&title, &items, s.connected);
    let chunks_of = |l: &[crate::panel::Chunk]| crate::decor::chunks_json(&l.iter().map(|c| (c.text.as_str(), c.hl.as_deref())).collect::<Vec<_>>());
    let ctx = || {
        serde_json::json!({
            "title": title.iter().map(|l| chunks_of(l)).collect::<Vec<_>>(),
            "items": items.iter().map(|i| serde_json::json!({ "key": i.key, "label": i.label, "action": i.action, "available": i.available })).collect::<Vec<_>>(),
            "launch_cwd": s.launch_cwd.as_deref().unwrap_or(&s.cwd),
            "connected": s.connected,
            "restore": s.restore_ready,
            "default": default.iter().map(|l| chunks_of(l)).collect::<Vec<_>>(),
        })
    };
    let chunks: Vec<Vec<crate::panel::Chunk>> = match Cx::of(s).decorate(Kind::Start, ctx) {
        Out::Lines(lines) => lines.into_iter().map(|(l, _)| l).collect(),
        _ => default,
    };
    draw_centered(f, area, &chunks);
}

/// 줄 묶음을 가운데에 (welcome·시작 화면): 가로는 가운데, 세로는 위에서 1/3쯤 (nvim 시작 화면처럼). 넘치는 줄은 감는다. 빈칸만 있는 첫 조각은
/// 들여쓰기다 (감기가 줄 머리 빈칸을 버리지 않게: 시작 화면 제목을 메뉴 폭 가운데에)
fn draw_centered(f: &mut Frame, area: Rect, chunks: &[Vec<crate::panel::Chunk>]) {
    let width = (area.width as usize).max(1);
    let lines: Vec<Line> = chunks
        .iter()
        .flat_map(|l| {
            if l.iter().all(|c| c.text.is_empty()) {
                return vec![Line::default()];
            }
            let lead = l.len() > 1 && l[0].text.chars().all(|ch| ch == ' ');
            let indent = if lead { str_width(&l[0].text).min(width.saturating_sub(1)) } else { 0 };
            let rest = if lead { &l[1..] } else { &l[..] };
            let mut rows: Vec<Line> = chunk_rows(rest, width - indent).into_iter().map(|r| r.line).collect();
            if indent > 0 {
                for row in rows.iter_mut() {
                    row.spans.insert(0, Span::raw(" ".repeat(indent)));
                }
            }
            rows
        })
        .collect();
    let w = lines.iter().map(|l| spans_width(&l.spans)).max().unwrap_or(0).min(area.width as usize) as u16;
    let h = (lines.len() as u16).min(area.height);
    let x = area.x + (area.width - w) / 2;
    let y = area.y + (area.height - h) / 3;
    f.render_widget(Paragraph::new(lines), Rect { x, y, width: w, height: h });
}

/// canvas buffer를 보이는 window (porchr#46): 대화 창과 같은 길로 그린다. Markdown 줄 → 본문 버퍼 (글자 커서·찾기·고르기·복사·링크).
/// 본문 버퍼는 window마다다 (그리는 동안 `body`에 바꿔 끼운다). 파일이 바뀌면(`canvas.refresh`) 다시 만든다. 커서 자리는 본문 버퍼가 지킨다
fn draw_canvas(f: &mut Frame, area: Rect, s: &mut UiState, name: WinName) {
    let Some(id) = s.tab.id_of(name) else { return };
    let Some(crate::splits::Buf::Canvas(path)) = s.tab.win(id).map(|w| w.buf.clone()) else { return };
    let was = s.use_body(name);
    let width = (area.width.saturating_sub(2) as usize).max(4);
    let h = area.height as usize;
    {
        let v = s.wins.view_mut(name);
        v.height = h;
        v.width = width;
    }
    let rows = s.canvas.rows(&path, width);
    let gen = s.canvas.docs.get(&path).map(|d| d.gen).unwrap_or(0);
    let key = (path.clone(), width, gen);
    if s.canvas.built.get(&id) != Some(&key) || s.body.rows.is_empty() {
        let mut b = BodyBuilder::default();
        for r in rows.iter() {
            b.row(&r.content(), r.deco + CANVAS_PAD, r.joint.as_deref(), 0);
            b.mark_links(&r.links, CANVAS_PAD);
        }
        s.body.rebuild(b, false);
        s.canvas.built.insert(id, key);
    }
    let focused = s.looks_focused(name);
    let cursor = s.body_cursor();
    let max_scroll = rows.len().saturating_sub(h);
    let mut top = s.wins.view(name).top;
    if cursor {
        let so = if s.mouse_hold { 0 } else { input_scrolloff(h) };
        top = s.body.scroll_for_cursor(top, h, so);
    }
    top = top.min(max_scroll);
    s.wins.view_mut(name).top = top;
    let block = focused && s.body.block_rect().is_some();
    let visual = if focused && !block { s.body.visual_range().map(|(a, b, line)| (a, if line { b + 1 } else { b })) } else { None };
    let flash = s.body.flash.filter(|(_, _, t)| t.elapsed() < FLASH).map(|(a, b, _)| (a, b));
    let found: Vec<(usize, usize)> = match (s.hl_pattern(), s.body.visible_range(top, h)) {
        (Some(p), Some((a, b))) => crate::search::find_in(s.body.text(), a, b, &p),
        _ => vec![],
    };
    let cur_found = if focused && cursor { found.iter().find(|(a, _)| *a == s.body.cursor()).copied() } else { None };
    let flash_paint = if focused { s.flash_paint(name) } else { None };
    let mut row_links: Vec<(u16, Vec<crate::wrap::RowLink>)> = vec![];
    let visible: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(top)
        .take(h)
        .map(|(ri, row)| {
            if !row.links.is_empty() {
                row_links.push(((ri - top) as u16, row.links.clone()));
            }
            let line_style = row.line.style;
            let mut spans = vec![Span::raw(" ".repeat(CANVAS_PAD))];
            spans.extend(row.line.spans.iter().cloned());
            let mut line = Line::from(spans).style(line_style);
            for &(a, b) in &found {
                let style = if Some((a, b)) == cur_found { hl(Hl::CurSearch) } else { hl(Hl::Search) };
                if let Some(cols) = s.body.cols(ri, a, b) {
                    line = paint(line, cols, style);
                }
            }
            let blocked = if block { s.body.block_span(ri) } else { None };
            for (range, style) in [(flash, hl(Hl::Yank)), (visual, hl(Hl::Visual)), (blocked, hl(Hl::Visual))] {
                if let Some(cols) = range.and_then(|(a, b)| s.body.cols(ri, a, b)) {
                    line = paint(line, cols, style);
                }
            }
            if let Some(p) = &flash_paint {
                line = paint_flash(s, line, ri, p);
            }
            line
        })
        .collect();
    f.render_widget(Paragraph::new(visible), area);
    for (dy, links) in row_links {
        record_links(f.buffer_mut(), area, area.y + dy, area.x + CANVAS_PAD as u16, usize::MAX - id as usize, &links, &mut s.link_cells);
    }
    crate::scrollbar::draw(f, area, s, name, &path, rows.len(), top);
    if cursor && focused {
        let p = s.body.cursor();
        let r = s.body.row_of(p);
        if r >= top && r < top + h {
            let col = (s.body.col_of(p) as u16).min(area.width.saturating_sub(1));
            f.set_cursor_position(Position::new(area.x + col, area.y + (r - top) as u16));
        }
    }
    s.use_body(was);
}

fn tool_view(t: &ToolCallUpdate) -> ToolView<'_> {
    ToolView { name: t.name.as_deref(), kind: t.kind, raw_input: t.raw_input.as_ref(), diffs: &[] }
}

/// 권한 요청의 제목: 도구 제목, 없으면 도구 이름
pub(crate) fn permission_title(t: &ToolCallUpdate, cwd: &str) -> String {
    let title = t.title.clone().or_else(|| t.name.clone()).unwrap_or_else(|| "?".into());
    shorten(&title, cwd)
}

/// 권한 요청이 통째로 지우는 파일들. 창이 제목보다 먼저 보인다: 파일이 많으면 제목만으로 화면이 찬다
pub(crate) fn permission_deletes(t: &ToolCallUpdate, cwd: &str) -> Vec<String> {
    porchr_proto::deleted_files(t.meta.as_ref()).into_iter().map(|f| shorten(f, cwd)).collect()
}

/// 권한 요청에서 무엇을 하려는가 ([`permission_deletes`]는 빼고). diff는 ToolCallUpdate의 content에 있다
pub(crate) fn permission_detail(t: &ToolCallUpdate) -> String {
    let deletes = porchr_proto::deleted_files(t.meta.as_ref());
    let diffs: Vec<porchr_proto::Diff> = t
        .content
        .iter()
        .flatten()
        .filter_map(|c| match c {
            porchr_proto::ToolCallContent::Diff(d) if !deletes.contains(&d.path.as_str()) => Some(d.clone()),
            _ => None,
        })
        .collect();
    let view = ToolView { diffs: &diffs, ..tool_view(t) };
    if diffs.is_empty() && !deletes.is_empty() {
        return view.reason().unwrap_or_default();
    }
    view.detail()
}

/// 엔진의 최소판 답 고르기: 화면 플러그인의 답 창(이름이 permission인 Lua 창)이 맨 앞 요청을 맡아
/// 보이지 않을 때 뜬다. 줄·글 받는 칸·키는 옛 답 창 그대로(ask.rs), 색 없이 (굵게·흐리게만: 테마와 상관없다), 계획·보고는 Markdown으로
/// 꾸미지 않은 글 그대로. 본문(계획 글 등)은 높이가 모자라면 줄여서 넘기며 본다
struct AskView {
    title: String,
    body: Vec<Line<'static>>,
    /// 답 줄, 쓰기 칸, 안내
    rest: Vec<Line<'static>>,
    /// 쓰기 칸의 커서 (rest 안의 줄, 칸)
    cursor: Option<(usize, usize)>,
    /// 답할 줄 (rest 안): 고른 답 줄의 첫 줄, 쓰는 중이면 쓰기 칸의 커서 줄. 이 줄이 보여야 답을 받는다 (낮은 창에서 보이지 않는 줄을 확정하지 않게)
    focus_line: Option<usize>,
}

/// 처음 실행 창의 고른 줄 (처음 실행 창은 아직 엔진이 그린다)
/// 최소판의 꾸밈: 고른 줄·질문 머리·주의는 굵게, 안내·설명은 흐리게 (색 없이)
fn min_bold() -> Style {
    Style::new().add_modifier(Modifier::BOLD)
}
fn min_dim() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}
fn min_row(selected: bool) -> Style {
    if selected {
        min_bold()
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
            body.push(Line::styled(t!("view.plan_wants_approval").into_owned(), min_bold()));
            let plan = permission_text(p).unwrap_or_default();
            body.extend(styled_lines(&plan, width, Style::new()));
            t!("view.plan_title", more = more).into_owned()
        }
        // 흐름 넘기기의 사용자의 문: 코어가 붙인 제목(앞뒤 단계)과 보고 전부(Markdown), 보고 파일 자리.
        // 길면 계획 글처럼 넘기며 본다. 보고를 고치려면 "고쳐서 승인"($EDITOR로 보고 파일)
        Ask::Permission(p) if flow_gate(p).is_some() => {
            let path = flow_gate(p).map(|g| g.report_path.to_string()).unwrap_or_default();
            body.extend(prefixed("", &permission_title(&p.tool_call, &s.cwd), width, Style::new(), Style::new().add_modifier(Modifier::BOLD)));
            // 승인하면 넘어가는 것은 그때의 보고 파일 글이다: 요청 뒤에 파일을 고쳤으면 그 글을 보인다 (넘어갈 글을 사용자가 확인할 수 있게)
            let asked = permission_text(p).unwrap_or_default();
            let report = match s.gate_file.as_ref().filter(|(fp, _)| *fp == path) {
                Some((_, now)) if now.trim_end() != asked.trim_end() => {
                    body.extend(styled_lines(&t!("view.flow_gate_changed"), width, min_bold()));
                    now.clone()
                }
                _ => asked,
            };
            body.extend(styled_lines(&report, width, Style::new()));
            body.extend(styled_lines(&t!("view.flow_gate_file", path = home_short(&path)), width, min_dim()));
            t!("view.flow_gate_title", more = more).into_owned()
        }
        // 잡아 둔 우편함 글 (받는 세션이 우회 모드): 코어가 붙인 제목(보낸 세션)과 글 전부. 길면 계획 글처럼 넘기며 본다
        Ask::Permission(p) if held_from(p).is_some() => {
            body.extend(prefixed("", &permission_title(&p.tool_call, &s.cwd), width, Style::new(), Style::new().add_modifier(Modifier::BOLD)));
            body.extend(styled_lines(&permission_text(p).unwrap_or_default(), width, Style::new()));
            t!("view.held_title", more = more).into_owned()
        }
        Ask::Permission(p) => {
            let deletes = permission_deletes(&p.tool_call, &s.cwd);
            if !deletes.is_empty() {
                body.extend(styled_lines(&t!("view.permission_deletes", files = deletes.join(", ")), width, min_bold()));
            }
            body.extend(prefixed("", &permission_title(&p.tool_call, &s.cwd), width, Style::new(), Style::new().add_modifier(Modifier::BOLD)));
            let detail = permission_detail(&p.tool_call);
            let mut d = styled_lines(&detail, width, min_dim());
            if d.len() > 4 {
                let extra = d.len() - 3;
                d.truncate(3);
                d.push(Line::styled(t!("view.permission_more_lines", n = extra).into_owned(), min_dim()));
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
                body.push(Line::styled(head, min_bold()));
                body.extend(prefixed("", prop.description().unwrap_or(""), width, Style::new(), Style::new().add_modifier(Modifier::BOLD)));
                if let Some(hint) = prop.meta().and_then(|m| m.pointer("/porchr/hint")).and_then(|h| h.as_str()) {
                    body.extend(styled_lines(hint, width, min_dim()));
                }
                if matches!(prop, ElicitationProperty::Array(_)) {
                    body.push(Line::styled(t!("view.question_multi").into_owned(), min_dim()));
                }
            }
            let agent = s.sessions.get(&s.session_id).map_or("claude", |i| i.agent.as_str());
            let agent = if agent == "claude" { "Claude".into() } else { crate::usage::agent_label(agent) };
            t!("view.question_title", agent = agent, more = more).into_owned()
        }
    };
    let mut rest = vec![Line::raw("")];
    let multi = matches!(st.field(ask), Some((_, ElicitationProperty::Array(_))));
    let rows = st.rows(ask);
    let mut focus_line = None;
    for (i, &row) in rows.iter().enumerate() {
        let selected = i == st.cursor && st.text.is_none();
        if selected {
            focus_line = Some(rest.len());
        }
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
        let lines = prefixed(&head, &text, width, min_row(selected), min_row(selected));
        // 설명은 흐리게: 첫 줄의 이름 뒤를 나눠 그리지 않고, 설명만 있는 줄은 통째로 흐리게
        for (k, mut l) in lines.into_iter().enumerate() {
            if k > 0 && desc.is_some() && !selected {
                l = l.style(min_dim());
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
        rest.push(Line::styled(t!("view.text_hint", label = label).into_owned(), min_dim()));
        let (lines, (crow, ccol)) = entry.input.layout(width.saturating_sub(2).max(2));
        let start = rest.len();
        for (k, l) in lines.iter().enumerate() {
            let head = if k == 0 { "› " } else { "  " };
            rest.push(Line::from(vec![Span::raw(head), Span::raw(l.clone())]));
        }
        cursor = Some((start + crow, 2 + ccol));
        focus_line = Some(start + crow);
    }
    if let Some(w) = &st.warning {
        rest.extend(styled_lines(w, width, min_bold()));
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
    rest.extend(styled_lines(&hint, width, min_dim()));
    Some(AskView { title, body, rest, cursor, focus_line })
}

/// 최소판을 그린다. 답할 줄(고른 답 줄·쓰기 칸)이 보였으면 true (아니면 키를 받지 않는다)
fn draw_ask(f: &mut Frame, area: Rect, s: &mut UiState, v: AskView) -> bool {
    let focused = s.focus == WinName::PERMISSION;
    let border = if focused { min_bold() } else { Style::new() };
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
            *last = Line::styled(t!("view.ask_body_more", shown = shown_end, all = shown_end + max_scroll - scroll).into_owned(), min_dim());
        }
    }
    let rest_start = lines.len();
    lines.extend(v.rest);
    // 답할 줄(고른 답 줄·쓰기 칸)이 창 밖이면 그 줄이 맨 아래에 보이게 위를 넘긴다 (보이지 않는 줄을 확정하지 않고, 고른 줄을 옮겨도 답할 수 있게)
    let skip = v.focus_line.map(|l| (rest_start + l + 1).saturating_sub(inner_h)).unwrap_or(0);
    let answerable = inner_h > 0 && v.focus_line.is_some();
    let lines: Vec<Line> = lines.into_iter().skip(skip).take(inner_h).collect();
    f.render_widget(Paragraph::new(lines).block(panel), area);
    if focused {
        if let Some((row, col)) = v.cursor {
            let y = (rest_start + row).saturating_sub(skip);
            if y < inner_h {
                // 한글 조합 중인 글자는 터미널이 이 자리에 그린다
                f.set_cursor_position(Position::new(area.x + 2 + col as u16, area.y + 1 + y as u16));
            }
        }
    }
    answerable
}

/// 엔진 창(입력창·대화 창)의 틀: 플러그인이 정한 것(`porchr.win.set_config`), 없으면 엔진 기본.
/// 입력창 제목을 플러그인이 정하지 않았으면 엔진의 최소 제목 ` 입력 ` (모드·누르는 중인 키는 화면 플러그인이 제목에,
/// porchr-code statusline)
pub(crate) fn engine_cfg(s: &UiState, n: WinName) -> crate::panel::WinCfg {
    let f = s.panels.borrow().engine_frame(n);
    let mut cfg = f.cfg;
    if n == WinName::INPUT && !f.title {
        cfg.title = vec![crate::panel::Chunk::plain(t!("view.input_title"))];
    }
    cfg
}

/// 입력창. 틀은 엔진 창 설정(`engine_cfg`), 글은 그 안에. visual로 고른 글은 뒤집어 칠한다
fn draw_input(f: &mut Frame, area: Rect, s: &UiState, lines: &[crate::input::MarkedLine], (crow, ccol): (usize, usize), top: usize) {
    // 포커스 모양 (목록 창을 연 입력창도: 테두리·찾은 글·흐린 글). 터미널 커서는 진짜 포커스일 때만
    let focused = s.looks_focused(WinName::INPUT);
    let has_focus = s.focus == WinName::INPUT;
    let cfg = engine_cfg(s, WinName::INPUT);
    let wh = &cfg.winhl;
    let inner = panel_inner(&cfg, None, area, false).0;
    let visible_h = inner.height as usize;
    let shown: Vec<Line> = lines
        .iter()
        .skip(top)
        .take(visible_h)
        .map(|l| {
            Line::from(
                l.iter()
                    .map(|(t, m)| {
                        let style = match m {
                            Mark::Visual => hl_named("Visual", wh),
                            Mark::Yank => hl_named("Yank", wh),
                            Mark::CurSearch if focused => hl_named("CurSearch", wh),
                            Mark::Search | Mark::CurSearch => hl_named("Search", wh),
                            Mark::FlashBackdrop => hl_named("FlashBackdrop", wh),
                            Mark::FlashMatch => hl_named("FlashMatch", wh),
                            Mark::FlashCurrent => hl_named("FlashCurrent", wh),
                            Mark::FlashLabel => hl_named("FlashLabel", wh),
                            Mark::None => Style::new(),
                        };
                        Span::styled(t.clone(), style)
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    f.render_widget(Paragraph::new(shown).block(frame_block(&cfg, focused, false)), area);
    // 흐린 글 (커서 자리부터): 인자 힌트(`/compact ` 뒤), 낱말의 남은 글자, 다음 질문 추천(빈 입력창). Claude Code와 같다.
    // 다음 질문 추천은 입력창에 있지 않아도 보이고, 첫 줄만 (넘치면 …)
    if let Some((kind, ghost)) = s.input_ghost() {
        let shown = focused || kind == crate::complete::GhostKind::Suggestion;
        let x = inner.x + ccol as u16;
        let right = inner.x + inner.width;
        if shown && crow >= top && crow - top < visible_h && x < right {
            let w = (right - x) as usize;
            let mut text = ghost.lines().next().unwrap_or("").to_string();
            if ghost.lines().nth(1).is_some() {
                text.push('…');
            }
            let rect = Rect { x, y: inner.y + (crow - top) as u16, width: w as u16, height: 1 };
            f.render_widget(Paragraph::new(Line::styled(truncate(&text, w), hl_named("ComplHint", wh))), rect);
        }
    }
    if has_focus {
        // 한글 조합 중인 글자는 터미널이 이 자리에 그린다. 여백이 창보다 커도 입력창 밖으로 나가지 않게
        let x = (inner.x + ccol as u16).min((area.x + area.width).saturating_sub(1));
        let y = (inner.y + crow.saturating_sub(top) as u16).min((area.y + area.height).saturating_sub(1));
        f.set_cursor_position(Position::new(x, y));
    }
}

/// 슬래시 메뉴 줄의 설명 칸: 설명 첫 줄, porchr가 맡는 명령이면 끝에 `(porchr)` (에이전트에 보내지 않는다)
fn slash_desc(e: &crate::complete::Entry) -> String {
    let first = e.desc.lines().next().unwrap_or("");
    match (e.porchr, first.is_empty()) {
        (true, true) => "(porchr)".to_string(),
        (true, false) => format!("{first} (porchr)"),
        (false, _) => first.to_string(),
    }
}

/// 엔진의 최소판 자동완성 창: 화면 플러그인(porchr-code pickers)이 지금 메뉴를 맡아 보이지 않을 때. 글·자리는
/// 화면 플러그인과 같다 (바꿀 낱말의 첫 글자와 줄을 맞춰 커서 줄 위에, 자리가 없으면 아래에. 최대 10줄. 슬래시 명령은 `/이름  인자 힌트  설명`,
/// 낱말은 `낱말  출처`). 색 없이: 고른 줄은 뒤집기, 맞은 글자는 굵게, 인자 힌트·설명·출처는 흐리게. 설명 창은 없다
/// 그린 메뉴가 지운 자리를 돌려준다 (양옆 한 칸까지: 화면 배경에서 뺀다)
fn draw_completion(f: &mut Frame, area: Rect, s: &UiState, cursor: Position, input: Rect, first_row: u16) -> Option<Rect> {
    use crate::complete::{Kind, MAX_ROWS};
    let Some(m) = &s.completion else { return None };
    if area.width < 20 || area.height < 6 {
        return None;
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
            let desc_w = m.entries.iter().map(|e| str_width(&slash_desc(e))).max().unwrap_or(0);
            let used = 1 + label_w + if hint_w > 0 { 2 + hint_w } else { 0 } + 2 + 1;
            (hint_w, desc_w.min(max_inner.saturating_sub(used)).min(48))
        }
        // 낱말 출처 칸은 가장 긴 출처 이름 폭 (한국어는 모두 4칸, 영어는 History가 7칸)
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
    // 낮은 화면이면 화면 높이까지 (테두리 두 줄 빼고): 넘치면 화면 밖에 그리다 멈췄다
    let rows = m.entries.len().min(MAX_ROWS).min((area.height as usize).saturating_sub(2));
    // 다 보이지 않으면 고른 줄이 보이게
    let top = match m.selected {
        Some(sel) if sel >= m.top + rows => sel + 1 - rows,
        _ => m.top,
    };
    let (w, h) = (inner as u16 + 2, rows as u16 + 2);
    // 이름 첫 글자를 바꿀 낱말 첫 글자에 맞춘다 (테두리 한 칸, 빈칸 한 칸, 슬래시는 `/`부터)
    let keyword_w = str_width(s.input.text().get(m.start..s.input.cursor().max(m.start)).unwrap_or(""));
    let anchor = cursor.x.saturating_sub(keyword_w as u16);
    let x = anchor.saturating_sub(2).max(area.x).min((area.x + area.width).saturating_sub(w));
    // 커서가 입력창 첫 글 줄이면 입력창 틀(제목: 모드) 위에 둔다. 아래 줄이면 바로 위 줄들을 덮는다 (blink와 같다)
    let bottom = if cursor.y == first_row { input.y } else { cursor.y };
    let y = if bottom >= area.y + h { bottom - h } else { (cursor.y + 1).min((area.y + area.height).saturating_sub(h)) };
    let rect = Rect { x, y, width: w, height: h };
    clear_plain(f, area, rect);
    let mut lines = vec![];
    for (i, e) in m.entries.iter().enumerate().skip(top).take(rows) {
        let sel = m.selected == Some(i);
        let pick = |st: Style| if sel { Style::new().add_modifier(Modifier::REVERSED).patch(st) } else { st };
        let mut spans = vec![Span::styled(" ", pick(Style::new()))];
        let mut used = 1;
        if !mark.is_empty() {
            spans.push(Span::styled(mark, pick(Style::new())));
            used += mark.len();
        }
        // 창보다 긴 경로는 앞을 줄인다 (파일 이름이 보이게)
        let room = label_w.saturating_sub(mark.len());
        // 앞 줄이기는 파일만 (슬래시 명령·낱말은 전처럼 뒤를 자른다: `plugin:skill`의 앞이 가려지지 않게)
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
            let st = if e.matched.contains(&at) { min_bold() } else { Style::new() };
            spans.push(Span::styled(c.to_string(), pick(st)));
        }
        used += str_width(&label);
        let a = alias(e);
        if !a.is_empty() {
            spans.push(Span::styled(a.clone(), pick(min_dim())));
            used += str_width(&a);
        }
        let pad = |used: &mut usize, to: usize, spans: &mut Vec<Span<'static>>| {
            if *used < to {
                spans.push(Span::styled(" ".repeat(to - *used), pick(Style::new())));
                *used = to;
            }
        };
        let extra = match m.kind {
            Kind::Slash => slash_desc(e),
            Kind::Word => e.source.map(|s| s.label().to_string()).unwrap_or_default(),
            Kind::File => String::new(),
        };
        if hint_w > 0 {
            pad(&mut used, 1 + label_w + 2, &mut spans);
            let hint = truncate(e.hint.as_deref().unwrap_or(""), hint_w);
            used += str_width(&hint);
            spans.push(Span::styled(hint, pick(min_dim())));
        }
        if extra_w > 0 && inner > used + 2 {
            let col = 1 + label_w + if hint_w > 0 { 2 + hint_w } else { 0 } + 2;
            pad(&mut used, col.min(inner), &mut spans);
            let room = inner.saturating_sub(used + 1);
            let t = truncate(&extra, room);
            used += str_width(&t);
            spans.push(Span::styled(t, pick(min_dim())));
        }
        pad(&mut used, inner, &mut spans);
        lines.push(Line::from(spans));
    }
    let count = match m.selected {
        Some(i) => format!(" {}/{} ", i + 1, m.entries.len()),
        None => format!(" {} ", m.entries.len()),
    };
    let mut panel = Panel::bordered().title_bottom(Line::from(count).right_aligned());
    if let Some(t) = dir_title {
        panel = panel.title(Line::from(t).left_aligned());
    }
    // 글 가운데는 스킬만 보인다 (내장 명령은 글 맨 앞에서만 돈다)
    if m.mid && m.entries.iter().all(|e| e.skill) {
        panel = panel.title_bottom(Line::from(t!("view.completion_skills").into_owned()).left_aligned());
    }
    f.render_widget(Paragraph::new(lines).block(panel), rect);
    let left = rect.x.saturating_sub(1).max(area.x);
    let right = (rect.x + rect.width + 1).min(area.x + area.width);
    Some(Rect { x: left, y: rect.y, width: right.saturating_sub(left), height: rect.height })
}

pub(crate) fn truncate(s: &str, width: usize) -> String {
    let one = s.replace('\n', " ");
    if str_width(&one) <= width {
        return one;
    }
    // 폭은 글자 모음마다 더해 간다 (모음을 쪼개지 않는다). 전에는 글자마다 지금까지 쓴 글의 폭을 처음부터 다시 셌다 (폭의 제곱: 접힌 도구
    // 블록의 결과 첫 줄이 길면 그릴 때마다 블록 하나에 0.2ms쯤)
    use unicode_segmentation::UnicodeSegmentation;
    let mut out = String::new();
    let mut w = 0;
    for g in one.graphemes(true) {
        let gw = crate::wrap::cluster_width(g);
        if w + gw + 1 > width {
            break;
        }
        out.push_str(g);
        w += gw;
    }
    out.push('…');
    out
}

fn styled_lines(text: &str, width: usize, style: Style) -> Vec<Line<'static>> {
    styled_rows(text, width, style).into_iter().map(|r| r.line).collect()
}

/// 장식 없이 폭에 맞춰 나눈 줄 (감긴 줄은 버린 글을 기억한다: 본문 버퍼가 다시 잇는다)
fn styled_rows(text: &str, width: usize, style: Style) -> Vec<ScreenRow> {
    wrap_joints(text, width).into_iter().map(|(l, joint)| ScreenRow { line: Line::styled(l, style), deco: 0, joint, links: vec![], image: None, table: false }).collect()
}

/// 첫 줄에 머리표를 붙이고, 다음 줄은 같은 폭만큼 들여 쓴다
fn prefixed(prefix: &str, text: &str, width: usize, prefix_style: Style, style: Style) -> Vec<Line<'static>> {
    prefixed_rows(prefix, text, width, prefix_style, style).into_iter().map(|r| r.line).collect()
}

/// `prefixed`와 같고, 머리표와 들여쓰기는 장식이다 (본문 커서가 가지 않고 복사하지 않는다)
fn prefixed_rows(prefix: &str, text: &str, width: usize, prefix_style: Style, style: Style) -> Vec<ScreenRow> {
    head_rows(vec![Span::styled(prefix.to_string(), prefix_style)], text, width, style)
}

/// 머리 조각(머리표) + 글: 첫 줄에 머리 조각, 다음 줄은 그 폭만큼 들여 쓴다 (머리와 들여쓰기는 장식)
fn head_rows(head: Vec<Span<'static>>, text: &str, width: usize, style: Style) -> Vec<ScreenRow> {
    let pw = spans_width(&head);
    let mut head = Some(head);
    wrap_joints(text, width.saturating_sub(pw).max(1))
        .into_iter()
        .map(|(l, joint)| {
            let mut spans = head.take().unwrap_or_else(|| vec![Span::raw(" ".repeat(pw))]);
            spans.push(Span::styled(l, style));
            ScreenRow { line: Line::from(spans), deco: pw, joint, links: vec![], image: None, table: false }
        })
        .collect()
}

/// 글의 앞 n줄 (넘치면 "… (m줄 더 · 전부 펴기)": 나머지는 "전부 펴기" 동작으로 본다)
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

/// 접힌 도구 블록 요약 줄의 사실 (`tool_summary` ctx)
struct SummaryFacts<'a> {
    first: Option<&'a str>,
    image: Option<&'a crate::model::ImageInfo>,
    /// 서브에이전트 (이름, (안쪽 도구 수, 글 수))
    sub: Option<(Option<&'a str>, (usize, usize))>,
    diff: Option<&'a str>,
}

/// 접힌 도구 블록의 요약 줄 (`tool_summary`): 고리가 돌려준 줄들, 없으면 None (엔진 기본 줄)
fn tool_summary(cx: &Cx, t: &ToolItem, f: SummaryFacts, default: &[Vec<(&str, Option<&str>)>], cut: &[usize], width: usize) -> Option<Vec<ScreenRow>> {
    let ctx = || {
        serde_json::json!({
            "status": tool_status_name(t.status),
            "tool_name": t.name,
            "tool_kind": icons::tool_kind_name(t.kind),
            "title": t.title,
            "first": f.first,
            "image": f.image.map(|i| serde_json::json!({ "mime": i.mime, "bytes": i.bytes, "width": i.size.map(|s| s.0), "height": i.size.map(|s| s.1) })),
            "subagent": f.sub.map(|(name, (tools, texts))| serde_json::json!({ "name": name, "tools": tools, "texts": texts })),
            "diff": f.diff,
            "default": default.iter().map(|l| crate::decor::chunks_json(l)).collect::<Vec<_>>(),
            // 한 줄로 자르는 기본 줄 (1부터): decor.rs가 그 줄 표에 `cut = true`로 넣는다
            "default_cut": cut,
        })
    };
    match cx.decorate(Kind::ToolSummary, ctx) {
        Out::Lines(lines) => Some(lines.iter().flat_map(|(l, cut)| summary_rows(l, *cut, width)).collect()),
        _ => None,
    }
}

/// 도구 블록 머리표 (`block_marker`, block = "tool"): 엔진 기본은 상태 아이콘(nerd면 도구 종류 아이콘도)과 상태 이름표
fn tool_marker(t: &ToolItem, cx: &Cx, width: usize) -> Vec<Span<'static>> {
    let (icon, st) = tool_icon(t);
    let nested = cx.nested;
    let facts = || {
        serde_json::json!({
            "block": "tool",
            "status": tool_status_name(t.status),
            "tool_name": t.name,
            "tool_kind": icons::tool_kind_name(t.kind),
            "open": !t.collapsed,
            "nested": nested,
        })
    };
    marker(cx, width, facts, &tool_head(t), hl(st), Some(st.name()), Some(icon))
}

/// 도구 상태 이름 (꾸미기 고리 ctx의 `status`, ACP `ToolCallStatus` 그대로)
fn tool_status_name(s: ToolCallStatus) -> &'static str {
    match s {
        ToolCallStatus::Pending => "pending",
        ToolCallStatus::InProgress => "in_progress",
        ToolCallStatus::Completed => "completed",
        ToolCallStatus::Failed => "failed",
        ToolCallStatus::Unknown => "unknown",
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
        Item::Tool(c) => head_rows(tool_marker(c, cx, width), &truncate(&shorten(&c.title, cx.cwd), width.saturating_sub(6)), width, hl(Hl::ToolTitle)),
        Item::Agent { text, .. } => prefixed_rows("", &truncate(first_line(text).unwrap_or(""), width), width, Style::new(), Style::new()),
        Item::Thought { text, .. } => {
            let style = hl(Hl::Thinking);
            let n = text.chars().count();
            let nested = cx.nested;
            let head = marker(cx, width, || serde_json::json!({ "block": "thought", "open": false, "nested": nested }), "▸ ", style, Some(Hl::Thinking.name()), None);
            let room = width.saturating_sub(spans_width(&head));
            let text = t!("view.thought_chars", n = n).into_owned();
            let body = fold_text(cx, || serde_json::json!({ "block": "thought", "chars": n, "nested": nested }), &text, Some(Hl::Thinking.name()), room);
            vec![marked_spans(head, body.unwrap_or_else(|| vec![Span::styled(text, style)]))]
        }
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
    let head = tool_marker(t, cx, width);
    let tv = ToolView { name: t.name.as_deref(), kind: t.kind, raw_input: t.raw_input.as_ref(), diffs: &t.diffs };
    let mut v = head_rows(head, &shorten(&t.title, cwd), width, hl(Hl::ToolTitle));
    let out = hl(Hl::ToolOutput);
    let diff = tv.diff_summary();
    let out_style = if t.status == ToolCallStatus::Failed { hl(Hl::ToolFailed) } else { out };
    // 서브에이전트 요약: 안쪽 도구 수·글 수
    let sub_counts = || {
        let tools = t.children.iter().filter(|c| matches!(c, Item::Tool(_))).count();
        let texts = t.children.iter().filter(|c| matches!(c, Item::Agent { .. })).count();
        (tools, texts)
    };
    let sub_head = || {
        let (tools, texts) = sub_counts();
        let name = subagent_name(t).map(|n| format!(" {n}")).unwrap_or_default();
        t!("view.subagent_summary", name = name, tools = tools, texts = texts).into_owned()
    };
    // 조율 도구: 가리키는 세션마다 한 줄 (이름·지금 상태). 띄우기는 접혀 있으면 결과 첫 줄 대신이다 (결과는 띄웠다는 말뿐).
    // 보내기·기다리기는 결과 첫 줄(전함·대기·잡아 둠, 시간이 다 됐다)도 남긴다. 실패면 대상 줄 없이 오류 첫 줄 그대로
    let targets = if t.status == ToolCallStatus::Failed { vec![] } else { t.session_targets() };
    let spawned = !targets.is_empty() && t.name.as_deref() == Some("mcp__porchr__session_spawn");
    // 접힌 도구 블록의 요약 줄 (`tool_summary`): 고리가 있으면 diff 요약·결과 첫 줄(그림)·서브에이전트 요약 대신 그 줄들 (세션 줄은 그대로)
    if t.collapsed {
        let first = (!spawned).then(|| t.output.as_deref().and_then(first_line)).flatten();
        let image = (!spawned && first.is_none()).then(|| t.images.first()).flatten();
        let image_text = image.map(image_line);
        let sub = (!t.children.is_empty()).then(sub_head);
        let mut default: Vec<Vec<(&str, Option<&str>)>> = vec![];
        if let Some(sum) = &diff {
            default.push(vec![("  ", None), (sum.as_str(), Some(Hl::ToolOutput.name()))]);
        }
        // 결과 첫 줄은 한 줄로 자른다 (그림 줄은 감는다: 엔진 기본과 같다)
        let mut cut = vec![];
        if let Some(f) = first {
            let st = if t.status == ToolCallStatus::Failed { Hl::ToolFailed } else { Hl::ToolOutput };
            default.push(vec![("  → ", Some(Hl::ToolOutput.name())), (f, Some(st.name()))]);
            cut.push(default.len());
        } else if let Some(i) = &image_text {
            default.push(vec![("  → ", Some(Hl::ToolOutput.name())), (i.as_str(), Some(Hl::ToolOutput.name()))]);
        }
        if let Some(sh) = &sub {
            default.push(vec![("  ", None), (sh.as_str(), Some(Hl::Dim.name()))]);
        }
        let facts = SummaryFacts { first, image, sub: (!t.children.is_empty()).then(|| (subagent_name(t), sub_counts())), diff: diff.as_deref() };
        if let Some(rows) = tool_summary(cx, t, facts, &default, &cut, width) {
            v.extend(session_target_rows(&targets, width, cx));
            v.extend(rows);
            return v;
        }
    }
    if let Some(sum) = &diff {
        v.extend(prefixed_rows("  ", sum, width, Style::new(), out));
    }
    v.extend(session_target_rows(&targets, width, cx));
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
    // 펼친 블록: 명령 전체, diff, 입력, 결과. "전부"면 자르지 않고 숨은 입력 칸까지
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
        // 서브에이전트 안쪽 블록 (꾸미기 고리 ctx의 nested)
        let ncx = Cx { nested: true, ..*cx };
        for c in &t.children {
            let rows = if t.full {
                let mut c = c.clone();
                c.open_full();
                item_lines(&c, inner, &ncx)
            } else {
                child_summary(c, inner, &ncx)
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

/// 에이전트 출력의 이름표 (`agent_output`). 에이전트가 낸 JSON 줄은 원래 종류(`type/subtype`)를 두 언어 모두 그대로 쓴다
/// (에이전트 출력은 번역하지 않는다). porchr가 붙인 이름(JSON 줄이 아닌 표준 에러·표준 출력)만 번역한다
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
fn output_lines(o: &OutputItem, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    if let Some(from) = o.peer_from() {
        return peer_lines(o, from, width, cx);
    }
    let label = output_label(o);
    let st = dim();
    let open = !o.collapsed;
    let mark = marker(cx, width, || serde_json::json!({ "block": "output", "open": open, "source": o.source }), if open { "▾ " } else { "· " }, st, Some(Hl::Dim.name()), None);
    if o.collapsed {
        let first = match o.kind {
            // 무슨 요청인지는 이름표(`control_request/종류`)에 있다. porchr가 한 일만 붙인다
            AgentOutputKind::UnsupportedRequest => Some(t!("view.output_answered_error").into_owned()),
            _ => o.text.as_deref().and_then(first_line).map(String::from),
        };
        let line = match &first {
            Some(f) => format!("{label}  {f}"),
            None => label.clone(),
        };
        let room = width.saturating_sub(spans_width(&mark));
        let text = fold_text(cx, || serde_json::json!({ "block": "output", "label": label, "first": first, "source": o.source }), &line, Some(Hl::Dim.name()), room);
        return match text {
            // 고리가 엔진 기본 글을 그대로 돌려주면 엔진 기본과 같은 줄로 (탭은 고리 글처럼 편 것과 맞댄다)
            Some(t) if !matches!(t.as_slice(), [one] if one.content == line.replace('\t', "    ") && one.style == st) => vec![marked_spans(mark, t)],
            // 엔진 기본: 고리가 생기기 전과 같은 줄
            _ => head_rows(mark, &truncate(&line, room), width, st),
        };
    }
    let mut v = head_rows(mark, &label, width, st);
    if let Some(t) = &o.text {
        v.extend(prefixed_rows("  ", t, width, Style::new(), st));
    }
    let raw = serde_json::to_string_pretty(&o.raw).unwrap_or_default();
    v.extend(prefixed_rows("  ", &t!("view.raw_json", json = raw), width, Style::new(), st));
    v
}

/// 다른 CLI 세션이 그 CLI 자체의 세션끼리 메시지로 보낸 글 (Claude Code의 `SendMessage`): 받은 글 줄처럼
/// `✉ Claude Code 세션 <이름>가 보낸 글` 밑에 글 전부 (Markdown). porchr 세션이 아니라 Enter로 갈 곳이 없다: Enter·za로 펴면
/// 모델이 받은 글 그대로(그 CLI가 붙인 틀 포함)와 원래 JSON
fn peer_lines(o: &OutputItem, from: crate::model::PeerFrom, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    let style = hl(Hl::Info);
    let (cli, name) = (&from.cli, &from.name);
    let (icon, head, variant) = match (from.subagent, from.handback) {
        (true, true) => (Icon::MailReport, t!("view.peer_handback", cli = cli, name = name), "handback"),
        (true, false) => (Icon::Mail, t!("view.peer_task_from", cli = cli, name = name), "task"),
        _ => (Icon::Mail, t!("view.peer_cli_from", cli = cli, name = name), "message"),
    };
    let open = !o.collapsed;
    let mark = marker(cx, width, || serde_json::json!({ "block": "peer", "variant": variant, "open": open }), &format!("{} ", icons::get(icon)), style, Some(Hl::Info.name()), Some(icon));
    let mut v = head_rows(mark, &head, width, style.add_modifier(Modifier::BOLD));
    if let Some(t) = &o.text {
        v.extend(crate::markdown::render_rows(t, width, Style::new()));
    }
    if !o.collapsed {
        let st = dim();
        // 모델이 받은 글: 글 하나, 또는 글 조각을 이은 것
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
        // 흐름의 문: 코어가 붙인 제목 그대로 (`흐름 넘기기: 단계 1 "…" → 단계 2 "…"`). 보고는 도구 블록 입력과 다음 단계 맨 앞에 있다
        (_, true) => (Icon::FlowGate, permission_title(&p.request.tool_call, cwd).into()),
        _ => (Icon::Permission, t!("view.permission_head", title = permission_title(&p.request.tool_call, cwd))),
    };
    let variant = if held { "held" } else if gate { "gate" } else { "permission" };
    let decided = p.decision.is_some();
    let mark = marker(cx, width, || serde_json::json!({ "block": "permission", "variant": variant, "decided": decided }), &format!("{} ", icons::get(icon)), hl(Hl::Asking), Some(Hl::Asking.name()), Some(icon));
    let mut v = head_rows(mark, &head, width, hl(Hl::Asking));
    let who = p.by.clone().unwrap_or_default();
    let why = p.message.clone().filter(|_| !p.sent_later).map(|m| format!(" {m}")).unwrap_or_default();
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
    if p.sent_later {
        v.extend(prefixed_rows("  ", &t!("view.reason_sent_later", cli = agent_display(cx)), width, dim(), dim()));
    }
    // 코어가 답하는 것(잡아 둔 글, 흐름의 문)과 이 칸이 생기기 전의 Claude 기록은 뺀다
    if p.unsent && !held && !gate && cx.agent() != "claude" {
        v.extend(prefixed_rows("  ", &t!("view.reason_not_sent", cli = agent_display(cx)), width, dim(), dim()));
    }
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

fn question_lines(q: &QuestionItem, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    let decided = q.action.is_some();
    let mark = marker(cx, width, || serde_json::json!({ "block": "question", "decided": decided }), &format!("{} ", icons::get(Icon::Question)), hl(Hl::Asking), Some(Hl::Asking.name()), Some(Icon::Question));
    let mut v = head_rows(mark, &t!("view.question_head", message = q.request.message), width, hl(Hl::Asking));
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
fn user_rows(text: &str, images: &[crate::model::UserImage], width: usize, cx: &Cx) -> Vec<ScreenRow> {
    let bg = hl(Hl::UserPromptBg);
    let head = marker(cx, width, || serde_json::json!({ "block": "user" }), "❯ ", hl(Hl::UserPromptMark), Some(Hl::UserPromptMark.name()), None);
    let mw = spans_width(&head);
    let mut rows = head_rows(head, text, width, hl(Hl::UserPrompt));
    // 붙인 그림마다 한 줄 (그림 자체는 화면 플러그인이 그림 상자로 놓는다). porchr가 만든 줄이라 장식이다: 찾기·복사에 걸리지 않는다.
    // 그 줄을 누르거나 그 줄에서 Enter(`block.toggle`)면 화면 플러그인의 `image.view` (porchr#35, state.rs `view_images`)
    for (k, i) in images.iter().enumerate() {
        let spans = vec![Span::raw(" ".repeat(mw)), Span::styled(user_image_line(i), dim())];
        let mut r = ScreenRow::new(Line::from(truncate_spans(spans, width)), width);
        r.image = Some(k);
        rows.push(r);
    }
    rows.into_iter()
        .map(|mut r| {
            r.line.style = bg;
            r
        })
        .collect()
}

/// 질문에 붙인 그림 한 줄: `[Image #1] 16×16 png` (파일이 없으면 그 말도)
fn user_image_line(i: &crate::model::UserImage) -> String {
    let kind = i.mime.as_deref().map(crate::attach::kind).unwrap_or("?");
    match i.size {
        _ if i.missing => t!("view.user_image_missing", name = i.name, kind = kind).into_owned(),
        Some((w, h)) => t!("view.user_image_sized", name = i.name, w = w, h = h, kind = kind).into_owned(),
        None => t!("view.user_image", name = i.name, kind = kind).into_owned(),
    }
}

/// 엔진의 최소 턴 끝 줄 (꾸미기 고리 `turn_end`가 없을 때, 설정 lang): `턴 끝 (end_turn) · 30초 · 오류 2`. 까닭은 받은 값 그대로,
/// 걸린 시간은 초 (코어가 다시 떠서 닫은 턴은 코어가 꺼져 있던 시간까지 들어 있어 뺀다)
fn turn_end_min(stop_reason: &str, errors: usize, took_ms: Option<u64>) -> String {
    let took = match took_ms.filter(|_| stop_reason != "core_restarted") {
        Some(ms) => t!("view.turn_end_min_took", s = (ms + 500) / 1000).into_owned(),
        None => String::new(),
    };
    let errors = if errors > 0 { t!("view.turn_end_min_errors", n = errors).into_owned() } else { String::new() };
    t!("view.turn_end_min", reason = stop_reason, took = took, errors = errors).into_owned()
}

/// 접힌 작업 과정(Work) 줄 `⋯ 작업 과정 · 도구 3 · 생각 2 · 글 1` (porchr#62, `items`: 그 Work의 블록들): 흐리게. 접었다는 것이 늘 보인다
/// (바꾸는 것은 표현뿐). 0인 종류는 뺀다. `running`: 도는 턴의 마지막 Work
fn work_fold_row(items: &[Item], running: bool, width: usize, cx: &Cx) -> ScreenRow {
    let (mut tools, mut thoughts, mut messages, mut others) = (0usize, 0usize, 0usize, 0usize);
    for it in items {
        match it {
            Item::Tool(_) => tools += 1,
            Item::Thought { .. } => thoughts += 1,
            Item::Agent { .. } => messages += 1,
            _ => others += 1,
        }
    }
    let mut parts = vec![t!("view.work").into_owned()];
    let count = |n: usize, one: std::borrow::Cow<'static, str>, many: std::borrow::Cow<'static, str>| match n {
        0 => None,
        1 => Some(one.into_owned()),
        _ => Some(many.into_owned()),
    };
    parts.extend(count(tools, t!("view.work_tools_one"), t!("view.work_tools", n = tools)));
    parts.extend(count(thoughts, t!("view.work_thoughts_one"), t!("view.work_thoughts", n = thoughts)));
    parts.extend(count(messages, t!("view.work_messages_one"), t!("view.work_messages", n = messages)));
    parts.extend(count(others, t!("view.work_others_one"), t!("view.work_others", n = others)));
    if running {
        parts.push(t!("view.work_running").into_owned());
    }
    let text = parts.join(" · ");
    // 줄 전부가 장식이다: 본문 글이 아니라 `/` 찾기·복사에 걸리지 않는다 (찾기는 Work 블록들의 글로 찾는다).
    // 접힌 줄 글 고리(`fold_summary`, block = "work")는 머리표 `⋯ `까지 줄 전부를 정한다
    let full = format!("⋯ {text}");
    let ctx = || {
        decor_ctx(
            serde_json::json!({ "block": "work", "count": items.len(), "tools": tools, "thoughts": thoughts, "messages": messages, "others": others, "running": running }),
            crate::decor::chunks_json(&[(full.as_str(), Some(Hl::Dim.name()))]),
            Some(Hl::Dim.name()),
            None,
        )
    };
    let mut r = match cx.decorate(Kind::FoldSummary, ctx) {
        // 빈 글이면 엔진 기본 (접었다는 것이 늘 보이게)
        Out::Line(chunks) if !crate::decor::text_of(&chunks).trim().is_empty() => ScreenRow::new(Line::from(truncate_spans(expand_tabs(hook_spans(&chunks)), width)), 0),
        _ => {
            let mut r = marked("⋯ ", text, dim());
            r.line = Line::from(truncate_spans(r.line.spans, width));
            r
        }
    };
    r.deco = r.line.width();
    r
}

/// 머리표(장식) + 글 한 줄
fn marked(mark: &str, text: String, style: Style) -> ScreenRow {
    ScreenRow::new(Line::from(vec![Span::styled(mark.to_string(), style), Span::styled(text, style)]), str_width(mark))
}

/// 머리 조각(장식) + 글 조각, 한 줄
fn marked_spans(head: Vec<Span<'static>>, text: Vec<Span<'static>>) -> ScreenRow {
    let deco = spans_width(&head);
    let mut spans = head;
    spans.extend(text);
    ScreenRow::new(Line::from(spans), deco)
}

// --- 대화 창 꾸미기 고리 (decor.rs): 블록 머리표·접힌 줄 글·도구 요약 줄·턴 끝 줄 ---
// 고리가 없으면 아래 함수들은 엔진 기본 모양을 그대로 낸다 (조각 하나 = 고리가 생기기 전과 같은 줄)

/// ctx 표: 블록의 사실(객체)에 엔진 기본 모양을 더한다 (`default` 조각, 이름표 `hl`, 아이콘 이름 `icon`)
fn decor_ctx(mut facts: serde_json::Value, default: serde_json::Value, hl_name: Option<&str>, icon: Option<Icon>) -> serde_json::Value {
    if let Some(o) = facts.as_object_mut() {
        o.insert("default".into(), default);
        if let Some(h) = hl_name {
            o.insert("hl".into(), h.into());
        }
        if let Some(n) = icon.and_then(icons::icon_name) {
            o.insert("icon".into(), n.into());
        }
    }
    facts
}

/// 블록 머리표 (`block_marker`): 고리가 돌려준 조각, 없으면 엔진 기본 `text`(꾸밈 `style`, ctx에는 이름표 이름 `hl_name`·아이콘 이름)
fn marker(cx: &Cx, width: usize, facts: impl FnOnce() -> serde_json::Value, text: &str, style: Style, hl_name: Option<&str>, icon: Option<Icon>) -> Vec<Span<'static>> {
    // 기본 조각: 이름표가 없는 굵은 머리표(계획)는 꾸밈 표로 (`ctx.default`를 그대로 돌려주면 엔진 기본과 같게)
    let default = || match hl_name {
        None if style.add_modifier.contains(Modifier::BOLD) => serde_json::json!([[text, { "bold": true }]]),
        _ => crate::decor::chunks_json(&[(text, hl_name)]),
    };
    match cx.decorate(Kind::BlockMarker, || decor_ctx(facts(), default(), hl_name, icon)) {
        // 고리가 준 넓은 머리표는 줄인다 (엔진 기본 머리표는 그대로)
        Out::Line(chunks) => cap_head(expand_tabs(hook_spans(&chunks)), width),
        _ => vec![Span::styled(text.to_string(), style)],
    }
}

/// 접힌 줄 글 (`fold_summary`): 고리가 돌려준 조각(`room` 칸에 맞게 자른다). 고리가 없거나 nil이면 None (부르는 쪽이 엔진 기본)
fn fold_text(cx: &Cx, facts: impl FnOnce() -> serde_json::Value, text: &str, hl_name: Option<&str>, room: usize) -> Option<Vec<Span<'static>>> {
    match cx.decorate(Kind::FoldSummary, || decor_ctx(facts(), crate::decor::chunks_json(&[(text, hl_name)]), hl_name, None)) {
        Out::Line(chunks) => Some(truncate_spans(expand_tabs(hook_spans(&chunks)), room)),
        _ => None,
    }
}

/// 조각 줄을 폭에 맞게 자른다 (넘치면 `…`, `truncate`와 같은 셈)
fn truncate_spans(spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    let total: usize = spans.iter().map(|sp| str_width(&sp.content)).sum();
    if total <= width {
        return spans;
    }
    let mut out = vec![];
    let mut used = 0;
    let mut last = Style::new();
    'outer: for sp in spans {
        let mut text = String::new();
        last = sp.style;
        for c in sp.content.chars() {
            if used + crate::wrap::char_width(c) + 1 > width {
                if !text.is_empty() {
                    out.push(Span::styled(text, sp.style));
                }
                break 'outer;
            }
            used += crate::wrap::char_width(c);
            text.push(c);
        }
        out.push(Span::styled(text, sp.style));
    }
    out.push(Span::styled("…", last));
    out
}

/// 조각들의 폭
fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|sp| str_width(&sp.content)).sum()
}

/// 고리가 준 머리표가 줄 폭의 반(적어도 8칸)을 넘으면 줄인다 (본문이 한 글자씩 감기지 않게). 엔진 기본 머리표에는 걸지 않는다
fn cap_head(head: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    let max = (width / 2).max(8);
    if spans_width(&head) > max {
        truncate_spans(head, max)
    } else {
        head
    }
}

/// 고리가 준 조각 → 글 조각. 제어 문자는 빼고(모델이 쓴 글의 escape가 터미널로 나가지 않게) 탭은 남긴다: 엔진의 글 감기(`wrap_joints`)가
/// 탭을 네 칸으로 편다 (엔진 기본 글과 같게). 줄에 그대로 넣는 조각은 `expand_tabs`로
thread_local! {
    /// 꾸미기 고리 조각의 `anim`(시각마다 다른 칸)을 그렸다: 그 블록의 줄은 담아 두지 않는다 (`build_rows`)
    static HOOK_ANIM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// 블록을 그리며 세션 목록을 읽었다 (`Cx::session`·`Cx::agent`): 그 블록의 줄은 세션 목록의 판에 묶는다 (`build_rows`)
    static SESSIONS_READ: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn hook_spans(chunks: &[crate::panel::Chunk]) -> Vec<Span<'static>> {
    chunks
        .iter()
        .map(|c| {
            let text = match &c.anim {
                Some(a) => {
                    HOOK_ANIM.with(|f| f.set(true));
                    a.frame()
                }
                None => &c.text,
            };
            let text: String = text.chars().filter(|ch| *ch == '\t' || !ch.is_control()).collect();
            Span::styled(text, Style::new().patch(c.hl.as_deref().map(|h| hl_named(h, &[])).unwrap_or_default()).patch(c.style))
        })
        .collect()
}

/// 탭을 네 칸으로 (엔진의 글 감기와 같다)
fn expand_tabs(spans: Vec<Span<'static>>) -> Vec<Span<'static>> {
    spans.into_iter().map(|sp| if sp.content.contains('\t') { Span::styled(sp.content.replace('\t', "    "), sp.style) } else { sp }).collect()
}

/// 고리가 돌려준 도구 요약 줄 하나: 조각이 둘 이상이면 첫 조각이 머리(장식: 찾기·복사에 걸리지 않는다, 감긴 줄은 그 폭만큼 들여 쓴다),
/// 하나면 앞 공백만 장식. 넘치면 감고, 줄 표에 `cut = true`면 한 줄로 자른다 (`…`). 엔진 기본 줄(`{"  → ", 이름표}, {글, 이름표}`,
/// 결과 첫 줄은 `cut`)을 그대로 돌려주면 엔진 기본과 같은 줄
fn summary_rows(chunks: &[crate::panel::Chunk], cut: bool, width: usize) -> Vec<ScreenRow> {
    let mut spans = hook_spans(chunks);
    let head = if spans.len() >= 2 {
        vec![spans.remove(0)]
    } else {
        match spans.first_mut() {
            Some(sp) => {
                let t = sp.content.to_string();
                let rest = t.trim_start_matches(' ');
                let lead = t.len() - rest.len();
                let h = vec![Span::styled(t[..lead].to_string(), sp.style)];
                *sp = Span::styled(rest.to_string(), sp.style);
                if lead > 0 {
                    h
                } else {
                    vec![]
                }
            }
            None => vec![],
        }
    };
    let head = cap_head(expand_tabs(head), width);
    let hw = spans_width(&head);
    let room = width.saturating_sub(hw);
    match spans.first().map(|sp| sp.style) {
        Some(st) if spans.iter().all(|sp| sp.style == st) => {
            let text: String = spans.iter().map(|sp| sp.content.as_ref()).collect();
            head_rows(head, &if cut { truncate(&text, room) } else { text }, width, st)
        }
        None => head_rows(head, "", width, Style::new()),
        _ if cut => vec![marked_spans(head, truncate_spans(expand_tabs(spans), room))],
        _ => {
            let segs: Vec<crate::wrap::Seg> = expand_tabs(spans).into_iter().map(|sp| crate::wrap::Seg::new(sp.content.into_owned(), sp.style)).collect();
            crate::wrap::wrap_spans(&segs, &[], width, head, hw, vec![Span::raw(" ".repeat(hw))])
        }
    }
}

/// 고리가 돌려준 조각 한 줄을 폭으로 감는다 (턴 끝 줄): 꾸밈이 하나면 엔진의 글 감기 그대로 (`styled_rows`와 같은 줄)
fn chunk_rows(chunks: &[crate::panel::Chunk], width: usize) -> Vec<ScreenRow> {
    let spans = hook_spans(chunks);
    let text: String = spans.iter().map(|sp| sp.content.as_ref()).collect();
    match spans.first().map(|sp| sp.style) {
        Some(st) if spans.iter().all(|sp| sp.style == st) => styled_rows(&text, width, st),
        None => styled_rows("", width, Style::new()),
        _ => {
            let segs: Vec<crate::wrap::Seg> = expand_tabs(spans).into_iter().map(|sp| crate::wrap::Seg::new(sp.content.into_owned(), sp.style)).collect();
            crate::wrap::wrap_spans(&segs, &[], width, vec![], 0, vec![])
        }
    }
}

fn item_lines(item: &Item, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    match item {
        Item::User { text, images, .. } => user_rows(text, images, width, cx),
        Item::Agent { text, .. } => crate::markdown::render_rows(text, width, Style::new()),
        Item::Thought { text, collapsed, .. } => {
            let style = hl(Hl::Thinking);
            let open = !*collapsed;
            let nested = cx.nested;
            let head = marker(cx, width, || serde_json::json!({ "block": "thought", "open": open, "nested": nested }), if open { "▾ " } else { "▸ " }, style, Some(Hl::Thinking.name()), None);
            if *collapsed {
                let n = text.chars().count();
                let room = width.saturating_sub(spans_width(&head));
                let text = t!("view.thought_chars", n = n).into_owned();
                let body = fold_text(cx, || serde_json::json!({ "block": "thought", "chars": n, "nested": nested }), &text, Some(Hl::Thinking.name()), room);
                vec![marked_spans(head, body.unwrap_or_else(|| vec![Span::styled(text, style)]))]
            } else {
                let mut v = vec![marked_spans(head, vec![Span::styled(t!("view.thought").into_owned(), style)])];
                v.extend(crate::markdown::render_rows(text, width, style));
                v
            }
        }
        Item::Tool(t) => tool_lines(t, width, cx),
        Item::Plan { entries } => {
            let done = entries.iter().filter(|e| e.status == PlanEntryStatus::Completed).count();
            let bold = Style::new().add_modifier(Modifier::BOLD);
            let head = marker(cx, width, || serde_json::json!({ "block": "plan" }), &format!("{} ", icons::get(Icon::Plan)), bold, None, Some(Icon::Plan));
            let mut v = vec![marked_spans(head, vec![Span::styled(t!("view.plan_progress", done = done, n = entries.len()).into_owned(), bold)])];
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
        Item::Question(q) => question_lines(q, width, cx),
        Item::TurnEnd { stop_reason, is_error, errors, collapsed, took_ms, at_ms } => {
            // 턴 끝 줄의 모양은 꾸미기 고리 `turn_end`가 정한다 (기본 화면 플러그인 porchr-code transcript: Claude Code 모양
            // `✻ Worked for 30s · done 3:10 AM`). 고리가 없으면 엔진의 최소 줄 `턴 끝 (end_turn) · 30초` (설정 lang).
            // 오류 글이 있으면 줄에 수를 붙이고, 펴면 글 전부 (TurnEnded.errors, 에이전트 글이라 엔진이 그린다)
            let h = match stop_reason.as_str() {
                "end_turn" if !is_error => Hl::TurnEnd,
                "cancelled" => Hl::TurnCancelled,
                "process_exited" | "core_restarted" => Hl::TurnError,
                _ if *is_error => Hl::TurnError,
                _ => Hl::TurnEnd,
            };
            let style = hl(h);
            let now = crate::decor::now_ms();
            let text = turn_end_min(stop_reason, errors.len(), *took_ms);
            // 턴 끝 줄 고리 (`turn_end`): 사실(까닭·오류 수·걸린 시간·끝난 때)과 오늘 날(날이 바뀌면 다시 부른다)
            let ctx = || {
                let facts = serde_json::json!({ "stop_reason": stop_reason, "is_error": is_error, "errors": errors.len(), "took_ms": took_ms, "at_ms": at_ms, "day": crate::decor::day(now) });
                decor_ctx(facts, crate::decor::chunks_json(&[(text.as_str(), Some(h.name()))]), Some(h.name()), None)
            };
            // 좁으면 감는다 (자르지 않는다)
            let mut v = match cx.decorate(Kind::TurnEnd, ctx) {
                Out::Line(chunks) => chunk_rows(&chunks, width),
                _ => styled_rows(&text, width, style),
            };
            if !*collapsed {
                for e in errors {
                    v.extend(prefixed_rows("  ", e, width, dim(), dim()));
                }
            }
            v
        }
        Item::Error { message } => {
            let mark = marker(cx, width, || serde_json::json!({ "block": "error" }), &format!("{} ", icons::get(Icon::Error)), hl(Hl::ErrorMsg), Some(Hl::ErrorMsg.name()), Some(Icon::Error));
            head_rows(mark, message, width, hl(Hl::ErrorMsg))
        }
        Item::Output(o) => output_lines(o, width, cx),
        Item::Cleared { from, to, trigger } => {
            // `/clear`로 갈린 세션을 잇는 한 줄. 까닭이 `clear`가 아니면 받은 그대로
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
            let (state, h) = match icon {
                Icon::AutoWaiting if *live => ("waiting", Hl::AgentBusy),
                Icon::AutoWaiting => ("waiting", Hl::Dim),
                Icon::AutoContinued => ("continued", Hl::Info),
                _ => ("stopped", Hl::Dim),
            };
            let mark = marker(cx, width, || serde_json::json!({ "block": "auto_continue", "state": state, "live": live }), &format!("{} ", icons::get(icon)), style, Some(h.name()), Some(icon));
            head_rows(mark, &text, width, style)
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
        Item::Spec(sp) => spec_block_lines(sp, width, cx),
    }
}

/// spec 바꾸기 블록: 도구 블록처럼 접힌 한 줄 `▸ spec: 모델 → Sonnet 5.5 (사용자, 턴 끝에 보냄)` (거절·다름이면 주의 색), 펴면 그 글 전부와
/// 그 모델 바꾸기로 에이전트 CLI가 남긴 기록 줄 (받은 그대로: 이름표와 글)
fn spec_block_lines(sp: &crate::model::SpecItem, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    use porchr_proto::SpecPhase;
    let (text, warn) = spec_text(sp, cx);
    let h = if warn { Hl::Warn } else { Hl::Info };
    let style = hl(h);
    let open = !sp.collapsed;
    // 고리에 주는 failed는 거절만 (받아들였지만 다름은 주의 색이지만 실패가 아니다)
    let failed = [Some(&sp.req), sp.outcome.as_ref()].into_iter().flatten().any(|c| matches!(c.phase, SpecPhase::Rejected | SpecPhase::Unknown));
    let mark = marker(cx, width, || serde_json::json!({ "block": "spec", "open": open, "failed": failed }), if open { "▾ " } else { "▸ " }, style, Some(h.name()), None);
    let line = t!("view.spec_block", text = text).into_owned();
    if sp.collapsed {
        let room = width.saturating_sub(spans_width(&mark));
        return head_rows(mark, &truncate(&line, room), width, style);
    }
    let mut v = head_rows(mark, &line, width, style);
    // 기록 줄: 따로 한 블록일 때 펼친 것과 같이 이름표와 글, 원래 JSON (받은 그대로)
    for o in &sp.records {
        let label = output_label(o);
        let body = match &o.text {
            Some(t) => format!("{label}  {t}"),
            None => label,
        };
        v.extend(prefixed_rows("  ", &body, width, Style::new(), dim()));
        let raw = serde_json::to_string_pretty(&o.raw).unwrap_or_default();
        v.extend(prefixed_rows("  ", &t!("view.raw_json", json = raw), width, Style::new(), dim()));
    }
    v
}

/// spec 칸 하나의 보이는 값: 모델은 그 CLI의 표시 이름 (모델 목록에 그 값이 있을 때), 나머지는 값 그대로
fn spec_value(field: &str, v: &str, cx: &Cx) -> String {
    match field {
        "model" => cx.models.iter().find(|m| m.value == v).and_then(|m| m.display_name.clone()).unwrap_or_else(|| v.to_string()),
        _ => v.to_string(),
    }
}

/// spec 칸들: 첫 칸은 `모델 → opus`, 그다음은 `effort high` (`모델 → Opus 5.5 · effort high`)
fn spec_values(v: &porchr_proto::SpecValues, cx: &Cx) -> String {
    let fields = [("model", &v.model), ("effort", &v.effort), ("permission_mode", &v.permission_mode)];
    let mut out: Vec<String> = vec![];
    for (field, value) in fields {
        let Some(value) = value else { continue };
        let label = match field {
            "model" => t!("view.spec_model"),
            "effort" => t!("view.spec_effort"),
            _ => t!("view.spec_permission"),
        };
        let shown = spec_value(field, value, cx);
        out.push(if out.is_empty() { format!("{label} → {shown}") } else { format!("{label} {shown}") });
    }
    out.join(" · ")
}

/// agent spec 줄 (`agent_spec`)과 주의 색인가: 바꾼 값 (누가, 언제 갔나), 결과가 다르거나 거절이면 그 글
fn spec_text(sp: &crate::model::SpecItem, cx: &Cx) -> (String, bool) {
    use porchr_proto::{SpecDelivery, SpecPhase};
    let cli = agent_display(cx);
    let r = &sp.req;
    // 결과만 온 줄 (바꾼 줄을 받지 못했다)
    if r.phase != SpecPhase::Requested {
        return spec_outcome(r, &spec_values(&r.spec, cx), &cli);
    }
    let mut tags = vec![match r.by.as_deref() {
        Some("agent") => cli.clone(),
        Some("core") => "porchr".to_string(),
        _ => t!("view.spec_by_user").into_owned(),
    }];
    match (r.delivery, &sp.outcome) {
        // `/clear`로 갈린 새 세션으로 넘어갔다 (그 세션이 보낸다)
        _ if sp.moved_to.is_some() => {
            let short: String = sp.moved_to.as_deref().unwrap_or_default().chars().take(8).collect();
            tags.push(t!("view.spec_moved", session = short).into_owned())
        }
        // 턴 끝에 보내려던 것을 코어가 다음에 띄울 때로 돌렸다 (에이전트가 끝났다)
        (Some(SpecDelivery::TurnEnd), Some(o)) if o.phase == SpecPhase::Requested => tags.push(t!("view.spec_next_launch").into_owned()),
        (Some(SpecDelivery::TurnEnd), None) => tags.push(t!("view.spec_turn_end_pending").into_owned()),
        (Some(SpecDelivery::TurnEnd), Some(_)) => tags.push(t!("view.spec_turn_end").into_owned()),
        (Some(SpecDelivery::NextLaunch), _) => tags.push(t!("view.spec_next_launch").into_owned()),
        _ => {}
    }
    let head = format!("{} ({})", spec_values(&r.spec, cx), tags.join(", "));
    match &sp.outcome {
        Some(o) => spec_outcome(o, &head, &cli),
        None => (head, false),
    }
}

/// 결과를 붙인 글: 거절이면 CLI 글 그대로, 받아들였지만 다르면 CLI가 알린 값. 보낸 뒤 답이 없던 칸(`rejected`·`next_launch`)은 거절이
/// 아니다: 값은 되돌리지 않고 다음에 띄울 때 넘긴다 (그 뜻은 코어의 글이 다 말한다: "답 없음"과 그 글만)
fn spec_outcome(o: &porchr_proto::AgentSpecChanged, head: &str, cli: &str) -> (String, bool) {
    use porchr_proto::{SpecDelivery, SpecPhase};
    match o.phase {
        SpecPhase::Rejected if o.delivery == Some(SpecDelivery::NextLaunch) => {
            let error = o.error.as_deref().unwrap_or("-").trim().to_string();
            (t!("view.spec_no_answer", head = head, error = error).into_owned(), true)
        }
        SpecPhase::Rejected | SpecPhase::Unknown => {
            let error = o.error.as_deref().unwrap_or("-").trim().to_string();
            (t!("view.spec_rejected", head = head, cli = cli, error = error).into_owned(), true)
        }
        _ if o.model_differs || o.effort_differs => {
            let r = o.reported.clone().unwrap_or_default();
            let shown = porchr_proto::SpecValues {
                model: r.model.filter(|_| o.model_differs),
                effort: r.effort.filter(|_| o.effort_differs),
                permission_mode: None,
            };
            let reported: Vec<String> = [(t!("view.spec_model"), &shown.model), (t!("view.spec_effort"), &shown.effort)]
                .into_iter()
                .filter_map(|(l, v)| v.as_ref().map(|v| format!("{l} {v}")))
                .collect();
            (t!("view.spec_differs", head = head, cli = cli, values = reported.join(" · ")).into_owned(), true)
        }
        _ => (head.to_string(), false),
    }
}

/// 한국어 글이면 이름 뒤에 을·를 (`claude를`, `grok을`, `codex를`): 영어 이름의 끝 글자가 모음이나 x(…스)면 를
fn as_object(name: &str) -> String {
    if porchr_client::lang::current() != porchr_proto::Lang::Ko {
        return name.to_string();
    }
    let vowel = name.chars().last().is_some_and(|c| "aeiouxy".contains(c.to_ascii_lowercase()));
    format!("{name}{}", if vowel { "를" } else { "을" })
}

/// 에이전트 이름의 보이는 글 (`claude` → Claude Code). 이 세션의 에이전트 (이어받기·앞 대화는 그 CLI의 것)
fn agent_display(cx: &Cx) -> String {
    crate::usage::agent_label(cx.agent())
}

/// 이어받음 줄 (`agent_session_adopted`): 그 CLI 세션의 이름(없으면 id 8자)과 id 8자, 폴더. fork면 원래 세션은 그대로라고
fn adopted_text(a: &porchr_proto::AgentSessionAdopted, cx: &Cx) -> String {
    let short: String = a.agent_session_id.chars().take(8).collect();
    // 이름이 없으면 id만 (`세션 bbbb3333 (bbbb3333)`처럼 겹치지 않게)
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

/// 그 CLI가 내보낸 앞 대화 블록 (`prior_conversation`). 머리 줄에 무엇인지(그 CLI의 내보내기, 마지막 압축 뒤만)와
/// 줄 수, 펴면 글 그대로 (Markdown으로 풀지 않는다: `❯`·`⏺` 줄과 80칸 줄바꿈이 그 CLI의 모양이다). 맨 앞의 빈 줄만 그리지 않는다.
/// 받지 못했으면 그 까닭 한 줄 (펼 것이 없다)
fn prior_lines(p: &crate::model::PriorItem, width: usize, cx: &Cx) -> Vec<ScreenRow> {
    let cli = agent_display(cx);
    let Some(text) = &p.ev.text else {
        let why = p.ev.error.clone().unwrap_or_default();
        let mark = marker(cx, width, || serde_json::json!({ "block": "prior", "failed": true, "open": false }), &format!("{} ", icons::get(Icon::Error)), hl(Hl::Warn), Some(Hl::Warn.name()), Some(Icon::Error));
        return head_rows(mark, &t!("view.prior_failed", cli = cli, error = why), width, hl(Hl::Warn));
    };
    let body = text.trim_start_matches('\n').trim_end_matches('\n');
    let n = body.lines().count();
    let head = t!("view.prior_head", cli = cli, n = n).into_owned();
    let style = hl(Hl::Info);
    let open = !p.collapsed;
    let mark = marker(cx, width, || serde_json::json!({ "block": "prior", "failed": false, "open": open }), if open { "▾ " } else { "▸ " }, style, Some(Hl::Info.name()), None);
    if p.collapsed {
        let room = width.saturating_sub(spans_width(&mark));
        let body = fold_text(cx, || serde_json::json!({ "block": "prior", "cli": cli, "lines": n }), &head, Some(Hl::Info.name()), room);
        return vec![marked_spans(mark, body.unwrap_or_else(|| vec![Span::styled(head, style)]))];
    }
    let mut v = vec![marked_spans(mark, vec![Span::styled(head, style)])];
    v.extend(prefixed_rows("  ", body, width, Style::new(), Style::new()));
    v
}

/// 사용량 한도 자동 이어 가기 줄 (Claude Code 터미널의 알림 줄처럼): 기다리는 중이면 이어 갈 시각과 취소 키,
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
                Some(R::HandedOff) => t!("view.auto_why_handed_off"),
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

/// 이어짐 줄 끝의 ` (Enter)`: 가리키는 세션이 목록에 있을 때만 (지웠으면 Enter는 알리기만)
fn enter_mark(target: Option<&str>, cx: &Cx) -> &'static str {
    match target.and_then(|id| cx.session(id)) {
        Some(_) => " (Enter)",
        None => "",
    }
}

/// 흐름 이어짐 줄의 글: 다음 단계 맨 앞이면 앞 단계를, 앞 단계 끝이면 다음 단계를 가리킨다
pub fn flow_link_text(f: &crate::model::FlowLink) -> String {
    let h = &f.handoff;
    let short = |id: &str| id.chars().take(8).collect::<String>();
    match f.at_next {
        true => t!("view.flow_from", index = h.to.index, name = h.to.name, from = h.from.index, from_name = h.from.name, id = short(&h.from.session_id)),
        false => t!("view.flow_to", index = h.to.index, name = h.to.name, id = short(&h.to.session_id)),
    }
    .into_owned()
}

/// 다른 세션 한 줄 (받은 글·끝 보고·조율 도구 블록): `세션 1a2b3c4d "이름"`, sub면 `sub 1a2b3c4d "이름"`.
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
    let variant = match m.kind {
        SessionMessageKind::Result => "result",
        SessionMessageKind::Handoff => "handoff",
        SessionMessageKind::Message | SessionMessageKind::Unknown => "message",
    };
    let (icon, text, style) = match m.kind {
        SessionMessageKind::Result => {
            let odd = m.is_error || m.stop_reason.as_deref().is_some_and(|r| r != "end_turn");
            let text = match m.stop_reason.as_deref().filter(|_| odd) {
                Some(r) => t!("view.mail_result_reason", who = who, reason = r),
                None => t!("view.mail_result", who = who),
            };
            (Icon::MailReport, text, if odd { Hl::TurnError } else { Hl::Info })
        }
        // 흐름의 앞 단계 보고: 어느 단계의 보고인지, 누가 썼고 고쳤는지 (바로 앞 이어짐 줄의 넘기기)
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
            (Icon::FlowReport, text, Hl::Info)
        }
        SessionMessageKind::Message | SessionMessageKind::Unknown => (Icon::Mail, t!("view.mail_from", who = who), Hl::Info),
    };
    // Enter로 갈 수 있을 때만 (보낸 세션이 목록에 있다)
    let text = if cx.session(&m.from).is_some() { format!("{text} (Enter)") } else { text.into_owned() };
    let (style, hl_name) = (hl(style), style.name());
    let mark = marker(cx, width, || serde_json::json!({ "block": "message", "variant": variant }), &format!("{} ", icons::get(icon)), style, Some(hl_name), Some(icon));
    head_rows(mark, &text, width, style.add_modifier(Modifier::BOLD))
}

/// 블록을 그릴 때 쓰는 바깥 것: 폴더(경로 줄이기)와 세션 목록(다른 세션의 이름·상태)
#[derive(Clone, Copy)]
pub struct Cx<'a> {
    pub cwd: &'a str,
    /// 세션 목록: `Cx::session`으로만 읽는다 (읽은 블록을 세션 목록의 판에 묶는다, `SESSIONS_READ`)
    sessions: &'a [porchr_proto::SessionInfo],
    /// 턴 멈추기 키 이름 (기다리는 자동 이어 가기 줄의 취소 안내). 묶이지 않았으면 없다
    pub cancel_key: Option<&'a str>,
    /// 이 세션의 에이전트 (`claude`): 이어받음 줄·앞 대화 블록의 CLI 이름. `Cx::agent`로만 읽는다 (세션 목록의 것)
    session_agent: Option<&'a str>,
    /// 대화 창 꾸미기 고리 (decor.rs). 없으면 엔진 기본 모양
    pub decor: Option<&'a crate::decor::Decor>,
    /// 서브에이전트 블록 안쪽을 그리는 중 (꾸미기 고리 ctx의 `nested`)
    pub nested: bool,
    /// 에이전트 CLI가 알린 모델 (`available_models`): spec 줄의 모델 표시 이름
    pub models: &'a [porchr_proto::AgentModel],
}

impl<'a> Cx<'a> {
    pub fn of(s: &'a UiState) -> Self {
        let session_agent = s.sessions.get(&s.session_id).map(|i| i.agent.as_str());
        Self {
            cwd: &s.cwd,
            sessions: &s.sessions.list,
            cancel_key: s.key_name(crate::keymap::Action::Cancel),
            session_agent,
            decor: Some(&s.decor),
            nested: false,
            models: &s.transcript.models,
        }
    }

    /// 꾸미기 고리를 부른 결과 (그 종류의 고리가 없으면 ctx도 만들지 않고 엔진 기본)
    pub fn decorate(&self, kind: crate::decor::Kind, ctx: impl FnOnce() -> serde_json::Value) -> crate::decor::Out {
        match self.decor {
            Some(d) if d.has(kind) => d.get(kind, &ctx()),
            _ => crate::decor::Out::Default,
        }
    }

    /// 이 세션의 에이전트 (목록에 없으면 0.1.0의 하나뿐인 에이전트 `claude`)
    pub fn agent(&self) -> &str {
        SESSIONS_READ.with(|f| f.set(true));
        self.session_agent.unwrap_or("claude")
    }

    /// 세션 목록 없이 (시험)
    #[cfg(test)]
    pub fn bare(cwd: &'a str) -> Self {
        Self { cwd, sessions: &[], cancel_key: None, session_agent: None, decor: None, nested: false, models: &[] }
    }

    /// id나 겹치지 않는 앞부분 (에이전트는 `session_send`·`session_wait`에 앞 4글자 이상만 줄 수 있다)
    pub fn session(&self, id: &str) -> Option<&'a porchr_proto::SessionInfo> {
        SESSIONS_READ.with(|f| f.set(true));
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

/// 블록 원문 (`block.yank`): 에이전트 글·생각은 Markdown 그대로, 사용자 글은 보낸 글, 도구는 명령·diff·입력·결과 전체(자르지 않는다),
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
        // 이어 간 줄은 porchr가 보낸 글 그대로, 기다리기·그만둠은 보이는 글
        Item::AutoContinue { ev, .. } => ev.text.clone(),
        Item::Permission(_) | Item::Question(_) | Item::TurnEnd { .. } | Item::Error { .. } | Item::Spec(_) => None,
    }
}

/// 줄의 화면 열 `[from, to)`에 스타일을 더한다 (고르기, 복사 칠하기). 줄보다 넓으면 빈칸으로 채운다
/// 본문 화면 줄 ri에 flash.nvim식 찾기의 칠과 이름표 (대화 창·canvas window, flash.rs). 흐리게 → 맞는 곳 → 다음 맞는 곳 → 이름표 차례로
/// 덮어 칠하고, 이름표는 그 글자 칸에 덮어 쓴다 (줄 끝이면 줄 끝 뒤 칸)
fn paint_flash(s: &UiState, line: Line<'static>, ri: usize, p: &crate::flash::Painted) -> Line<'static> {
    use crate::flash::Paint;
    let style = |k: Paint| {
        hl(match k {
            Paint::Backdrop => Hl::FlashBackdrop,
            Paint::Match => Hl::FlashMatch,
            Paint::Current => Hl::FlashCurrent,
            Paint::Label => Hl::FlashLabel,
        })
    };
    let mut line = line;
    let mut marks = p.marks.clone();
    marks.sort_by_key(|m| m.2);
    for (a, b, k) in marks {
        if let Some(cols) = s.body.cols(ri, a, b) {
            line = paint(line, cols, style(k));
        }
    }
    let t = s.body.text();
    for &(at, c) in &p.labels {
        if let Some((from, _)) = s.body.cols(ri, at, crate::edit::next(t, at).max(at + 1)) {
            line = overlay(line, from, c, style(Paint::Label));
        }
    }
    line
}

/// 줄의 화면 열 col 칸에 글자 하나를 덮어 쓴다 (넓은 글자 위면 남는 칸은 빈칸, 줄이 짧으면 빈칸을 채워서)
fn overlay(line: Line<'static>, col: usize, c: char, style: Style) -> Line<'static> {
    let line_style = line.style;
    let mut out: Vec<Span<'static>> = vec![];
    let mut at = 0;
    let mut done = false;
    for sp in line.spans {
        for ch in sp.content.chars() {
            let w = crate::wrap::char_width(ch);
            if !done && at <= col && col < at + w.max(1) {
                out.push(Span::styled(format!("{c}{}", " ".repeat(w.saturating_sub(1))), sp.style.patch(style)));
                done = true;
            } else {
                out.push(Span::styled(ch.to_string(), sp.style));
            }
            at += w;
        }
    }
    if !done {
        out.push(Span::raw(" ".repeat(col.saturating_sub(at))));
        out.push(Span::styled(c.to_string(), style));
    }
    Line::from(out).style(line_style)
}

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
pub(crate) mod tests {
    use super::*;
    use ratatui::style::Color;
    use crate::model::tests::{fixture, raw};
    use porchr_proto::{ContentChunk, EventBody, Plan, PlanEntry, PlanEntryPriority, SessionStatePatch};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use unicode_width::UnicodeWidthStr;

    /// 녹화의 도구 경로는 /work/sandbox 로 가려 두었다
    pub(crate) const CWD: &str = "/work/sandbox";

    /// 대화 창 줄 캐시의 블록마다 줄 (블록의 판 → 줄의 자리)
    fn cached_blocks(s: &UiState) -> HashMap<u64, *const Vec<ScreenRow>> {
        s.rows_cache.blocks.iter().map(|(g, (r, _))| (*g, Rc::as_ptr(r))).collect()
    }

    /// 글 조각 하나에는 그 블록만 다시 만든다: 다른 블록의 줄은 담아 둔 그대로 (porchr-ui#29: 블록 목록이 바뀌면 모든 블록을 다시 만들었다).
    /// 블록 밖의 것(모델 목록 …)이 바뀌면 모두 다시
    #[test]
    fn a_chunk_rebuilds_only_the_block_it_changed() {
        let mut s = crate::long_session::long_state(1);
        screen(&mut s, 100, 30);
        let before = cached_blocks(&s);
        let n = s.transcript.items.len();
        assert!(n > 20 && before.len() == n, "블록마다 줄을 담는다: {} / {n}", before.len());
        let ev = raw(s.transcript.last_seq + 1, EventBody::AgentMessageChunk(ContentChunk::text("새 글 조각", Some("chunk".into()))));
        s.apply_event(&porchr_proto::RawEvent { session_id: s.session_id.clone(), ..ev });
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("새 글 조각"), "{scr}");
        let after = cached_blocks(&s);
        // 다시 만든 블록: 판이 새것이거나 줄의 자리가 바뀐 것
        let rebuilt: Vec<usize> = (0..s.transcript.items.len())
            .filter(|&i| {
                let g = s.transcript.items.generation_of(i).unwrap();
                before.get(&g) != after.get(&g)
            })
            .collect();
        assert_eq!(rebuilt, vec![s.transcript.items.len() - 1], "새 블록(또는 길어진 마지막 블록)만 다시 만든다");
        // 모델 목록이 바뀌면 (spec 줄의 모델 표시 이름) 모든 블록을 다시
        s.transcript.models = vec![serde_json::from_value(serde_json::json!({ "value": "m", "displayName": "M" })).unwrap()];
        screen(&mut s, 100, 30);
        let again = cached_blocks(&s);
        assert!(after.iter().all(|(g, p)| again.get(g) != Some(p)), "블록 밖의 것이 바뀌면 다시 만든다");
    }

    /// 세션 목록이 바뀌면(다른 세션이 도는 중 ↔ 쉼) 세션 줄을 그리는 블록(조율 도구 블록)만 다시 만든다. 그런 블록이 없으면 본문 버퍼도
    /// 그대로 (porchr-ui#40: 세션 목록의 판이 모든 블록의 열쇠에 있어 보이는 window마다 대화 전체를 다시 만들었다)
    #[test]
    fn a_session_list_change_rebuilds_only_blocks_that_show_sessions() {
        use porchr_proto::{SessionState, ToolCallStatus};
        let info = |state| crate::sessions::tests::info("peer-0001", state, 1, 1);
        let mut s = crate::long_session::long_state(1);
        s.sessions.set_all(vec![info(SessionState::Running)]);
        screen(&mut s, 100, 30);
        let built = s.body.built();
        s.sessions.set_all(vec![info(SessionState::Idle)]);
        screen(&mut s, 100, 30);
        assert_eq!(s.body.built(), built, "세션 줄을 그리는 블록이 없다: 다시 만들지 않는다");
        // 조율 도구 블록 (session_wait: 기다리는 세션의 이름·상태)
        let mut t = crate::model::ToolItem::new("w1".into(), "기다리기".into());
        t.name = Some("mcp__porchr__session_wait".into());
        t.status = ToolCallStatus::Completed;
        t.raw_input = Some(serde_json::json!({ "session_ids": ["peer-0001"] }));
        t.output = Some("다 끝났다".into());
        s.transcript.items.push(Item::Tool(t));
        screen(&mut s, 100, 30);
        let before = cached_blocks(&s);
        s.sessions.set_all(vec![info(SessionState::Running)]);
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("도는 중"), "{scr}");
        let after = cached_blocks(&s);
        let rebuilt: Vec<usize> = (0..s.transcript.items.len())
            .filter(|&i| {
                let g = s.transcript.items.generation_of(i).unwrap();
                before.get(&g) != after.get(&g)
            })
            .collect();
        assert_eq!(rebuilt, vec![s.transcript.items.len() - 1], "세션 줄을 그리는 블록만");
    }

    /// stop_at_first_permission: 첫 권한 요청 뒤 awaiting_permission 상태가 된 곳에서 멈춘다
    pub(crate) fn state_with(name: &str, stop_at_first_permission: bool) -> UiState {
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

    pub(crate) fn push(s: &mut UiState, body: EventBody) {
        let seq = s.transcript.last_seq + 1;
        s.apply_event(&raw(seq, body));
    }

    /// 시험용 Lua 창: 버퍼 줄과 창 설정
    fn lua_win(s: &UiState, name: &str, lines: &[&str], cfg: crate::panel::WinCfg, prompt: Option<&str>) {
        use crate::panel::{Chunk, PLine, Prompt};
        let mut p = s.panels.borrow_mut();
        let b = p.buf_create();
        p.set_lines(b, 0, -1, lines.iter().map(|t| PLine { chunks: vec![Chunk::plain(*t)], data: None, line_hl: None }).collect()).unwrap();
        let prompt = prompt.map(|t| {
            let mut input = crate::input::TextInput::default();
            input.set_text(t);
            Prompt { input, prefix: vec![Chunk::plain("> ")], bottom: false, line: None, multiline: false, wrap: false, body_hl: None, ellipsis: false, on_change: None, on_submit: None, on_paste: None }
        });
        p.win_open(name, b, cfg, prompt).unwrap();
    }

    /// 한 줄 글 받는 줄이 넘치면 앞을 잘라 커서(끝)가 보이게, `ellipsis`면 자른 자리에 `…` (세션 찾기 창의 긴 말)
    #[test]
    fn lua_prompt_ellipsis_marks_the_cut_front() {
        use crate::panel::{Anchor, Border, Dim, Float, Relative, WinCfg};
        for ellipsis in [false, true] {
            let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
            let fl = Float { relative: Relative::Screen, row: 0, col: 0, width: Dim::Cells(20), height: Dim::Cells(3), max_height: None, anchor: Anchor::Center, zindex: 50 };
            lua_win(&s, "pick", &[], WinCfg { float: Some(fl), border: Border::Single, ..Default::default() }, Some(&format!("{}끝말", "가".repeat(20))));
            s.panels.borrow_mut().win_mut(WinName::intern("pick")).unwrap().prompt.as_mut().unwrap().ellipsis = ellipsis;
            s.set_focus(WinName::intern("pick"));
            let mut t = Terminal::new(TestBackend::new(40, 10)).unwrap();
            t.draw(|f| draw(f, &mut s)).unwrap();
            let out = screen(&mut s, 40, 10);
            let row = out.lines().find(|l| l.contains("끝말")).unwrap_or_else(|| panic!("{out}"));
            let inner = row.split('│').nth(1).unwrap();
            assert!(inner.starts_with(if ellipsis { "> …가" } else { "> 가" }), "{ellipsis}: {row}");
            assert!(str_width(inner) <= 18, "글 칸 안: {row}");
            let c = t.get_cursor_position().unwrap();
            assert_eq!(c.x as usize, str_width(&row[..row.find("끝말").unwrap()]) + 4, "{ellipsis}: 터미널 커서는 친 글 끝");
        }
    }

    /// 떠 있는 Lua 창 (플러그인 API 3): 둥근 테두리·제목·바닥 글, 위 줄 글 받는 줄, 줄은 창 폭에서 잘린다,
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

    /// 여러 줄 글 받는 줄만 있는 떠 있는 창: 글 칸 폭으로 감고, 높이는 감은 줄 수(`max_height`까지),
    /// 커서 줄이 보이게 넘기고, 첫 글 줄 다음 줄들은 `body_hl`. 가운데 위쪽(`upper`)은 남는 칸의 1/3
    #[test]
    fn lua_multiline_prompt_wraps_scrolls_and_styles_the_body() {
        use crate::panel::{Anchor, Border, Dim, Float, Relative, WinCfg};
        let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        let fl = Float { relative: Relative::Screen, row: 0, col: 0, width: Dim::Cells(14), height: Dim::Content, max_height: Some(3), anchor: Anchor::Upper, zindex: 50 };
        lua_win(&s, "edit", &[], WinCfg { float: Some(fl), border: Border::Single, padding: [0, 1, 0, 1], ..Default::default() }, Some(""));
        let n = WinName::intern("edit");
        {
            let mut p = s.panels.borrow_mut();
            let pr = p.win_mut(n).unwrap().prompt.as_mut().unwrap();
            pr.prefix.clear();
            pr.multiline = true;
            pr.body_hl = Some("Dim".into());
            pr.input.set_text("가나다라마바\n자세히 한 줄");
        }
        s.set_focus(n);
        let mut t = Terminal::new(TestBackend::new(40, 20)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let out = screen(&mut s, 40, 20);
        let text: Vec<&str> = out.lines().collect();
        // 글 칸 폭 10: 첫 줄 "가나다라마"(10칸) + "바", 자세히 "자세히 한 " + "줄" = 4줄 → 높이 3까지, 커서(끝)가 보이게 아래 3줄
        let top = text.iter().position(|l| l.contains('┌')).unwrap();
        assert_eq!(top, (20 - 5) / 3, "가운데 위쪽: (20 - 5) / 3\n{out}");
        assert!(text[top + 1].contains("│ 바") && text[top + 2].contains("│ 자세히 한") && text[top + 3].contains("│ 줄"), "감고 커서 줄이 보이게:\n{out}");
        let c = t.get_cursor_position().unwrap();
        assert_eq!((c.y as usize, c.x), (top + 3, (40 - 14) / 2 + 2 + 2), "커서는 끝 줄 '줄' 뒤");
        let buf = t.backend().buffer().clone();
        let x = (40 - 14) / 2 + 2;
        assert_eq!(buf[(x as u16, (top + 2) as u16)].fg, crate::theme::hl(crate::theme::Hl::Dim).fg.unwrap_or_default(), "자세히 줄은 body_hl");
        assert_ne!(buf[(x as u16, (top + 1) as u16)].style(), buf[(x as u16, (top + 2) as u16)].style(), "첫 글 줄(감긴 줄도)은 꾸미지 않는다");
    }

    /// 터무니없는 padding·터미널 커서 자리에도 패닉 없이, 줄의 제어 문자는 그리지 않는다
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

    /// `relative = "cursor"`는 처음 놓을 때 정해 둔 기준 자리를 쓴다 (지난 프레임의 터미널 커서를 프레임마다 따라가지 않는다)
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
            p.set_lines(b, 0, -1, vec![crate::panel::PLine { chunks: vec![crate::panel::Chunk::plain("가나다라마바사아자차카")], data: None, line_hl: None }]).unwrap();
            p.win_mut(n).unwrap().cfg.wrap = true;
        }
        let out = screen(&mut s, 40, 12);
        assert!(out.contains("│가나다라마│") && out.contains("│바사아자차│") && out.contains("│카"), "감는다:\n{out}");
    }

    /// 줄 꾸밈(`line_hl`)은 줄 끝까지 칠한다. 커서 줄이 그 위에 덮인다: 커서 줄 이름표가 바탕을 정하면 커서 줄 바탕이 이기고,
    /// 정하지 않으면(terminal 테마) 줄 꾸밈 바탕이 남는다 (세션 트리의 지금 세션 줄, porchr-code#2)
    #[test]
    fn lua_window_line_hl_paints_to_the_end_under_the_cursor_line() {
        use crate::panel::{Anchor, Border, Chunk, Dim, Float, PLine, Relative, WinCfg};
        let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        let fl = Float { relative: Relative::Screen, row: 0, col: 0, width: Dim::Cells(12), height: Dim::Cells(5), max_height: None, anchor: Anchor::NW, zindex: 50 };
        lua_win(&s, "lh", &["a", "b", "c"], WinCfg { float: Some(fl), border: Border::Single, cursorline: true, ..Default::default() }, None);
        let n = WinName::intern("lh");
        {
            let mut p = s.panels.borrow_mut();
            let b = p.win(n).unwrap().buf;
            p.set_lines(b, 1, 2, vec![PLine { chunks: vec![Chunk::plain("b")], data: None, line_hl: Some("Search".into()) }]).unwrap();
        }
        s.set_focus(n);
        let bg = |s: &mut UiState, x: u16, y: u16| {
            let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 12)).unwrap();
            t.draw(|f| draw(f, s)).unwrap();
            t.backend().buffer()[(x, y)].bg
        };
        let theme = crate::theme::Catalog::for_tests().get("catppuccin-mocha").unwrap().theme.clone();
        crate::theme::set_current(theme);
        let (search, cursor) = (crate::theme::hl_name("Search").bg.unwrap(), crate::theme::hl_name("TreeCursorLine").bg.unwrap());
        assert_eq!(bg(&mut s, 9, 2), search, "줄 꾸밈은 줄 끝까지");
        assert_eq!(bg(&mut s, 9, 1), cursor, "커서 줄");
        assert_eq!(bg(&mut s, 9, 3), crate::theme::hl_name("NormalFloat").bg.unwrap(), "다른 줄은 그대로");
        s.handle_n(crate::keymap::Action::WinCursorDown, None);
        assert_eq!(bg(&mut s, 9, 2), cursor, "커서가 그 줄 위면 커서 줄 바탕이 이긴다");
        crate::theme::set_current(crate::theme::test_terminal());
        assert_eq!(crate::theme::hl_name("TreeCursorLine").bg, None, "terminal 테마는 커서 줄 바탕을 정하지 않는다");
        assert_eq!(Some(bg(&mut s, 9, 2)), crate::theme::hl_name("Search").bg, "그러면 커서 줄 위에서도 줄 꾸밈 바탕이 남는다");
    }

    /// 대화 창 링크 칸이 백엔드에 넘어간다: 블록 여백 뒤 열, id = 블록.링크, 넓은 글자의 뒤 칸은 빼고
    #[test]
    fn transcript_links_reach_the_backend() {
        let mut s = UiState::new("9da9b80e-0000".into(), CWD.into(), None);
        s.transcript.items.push(Item::User { text: "질문".into(), message_id: None, images: vec![] });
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
        // 클릭으로 열 칸은 넓은 글자의 뒤 칸까지 ("문서"의 두 글자)
        let mut halves: Vec<(u16, u16)> = s.link_map.keys().filter(|p| !m.contains_key(p)).copied().collect();
        halves.sort();
        assert_eq!(halves, vec![(x + 1, y), (x + 3, y)], "넓은 글자의 뒤 칸");
        assert!(m.iter().all(|(p, k)| s.link_map.get(p) == Some(k)));
        // OSC 8을 꺼도 클릭으로 열 칸은 남긴다 (porchr#37), 백엔드에는 넘기지 않는다
        s.hyperlinks = None;
        shared.lock().unwrap().clear();
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert!(s.link_cells.is_empty() && shared.lock().unwrap().is_empty());
        assert_eq!(s.link_map.len(), m.len() + 2);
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
        assert_eq!(s.link_map.keys().copied().collect::<Vec<_>>(), vec![(0, 0)], "덮인 칸은 클릭으로도 열지 않는다");
        // 넓은 글자의 뒤 칸은 빈 칸과 같아 떠 있는 창의 빈 칸이 덮어도 달라 보이지 않는다: 앞 칸을 따른다
        let mut buf = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 6, 1));
        buf[(0, 0)].set_symbol("치");
        buf[(2, 0)].set_symbol("안");
        let rec = |buf: &ratatui::buffer::Buffer| (0..4).map(|x| ((x, 0), key.clone(), buf[(x, 0)].clone())).collect::<Vec<_>>();
        s.link_cells = rec(&buf);
        publish_links(&buf, &mut s);
        let mut cells: Vec<(u16, u16)> = s.link_map.keys().copied().collect();
        cells.sort();
        assert_eq!(cells, vec![(0, 0), (1, 0), (2, 0), (3, 0)], "덮이지 않았으면 뒤 칸도 클릭으로 연다");
        let mut osc: Vec<(u16, u16)> = shared.lock().unwrap().keys().copied().collect();
        osc.sort();
        assert_eq!(osc, vec![(0, 0), (2, 0)], "OSC 8에는 앞 칸만");
        // 떠 있는 창의 빈 칸이 "치"를 덮었다 (Clear 뒤 빈 칸): 그 뒤 칸도 뺀다
        s.link_cells = rec(&buf);
        buf[(0, 0)].reset();
        publish_links(&buf, &mut s);
        let mut cells: Vec<(u16, u16)> = s.link_map.keys().copied().collect();
        cells.sort();
        assert_eq!(cells, vec![(2, 0), (3, 0)], "앞 칸이 덮이면 뒤 칸도 덮였다");
        assert!(shared.lock().unwrap().keys().all(|p| *p == (2, 0)));
        // 떠 있는 창의 링크 조각이 "치" 앞 칸에서 끝나고 그 뒤는 창의 빈 칸: 같은 자리에 기록이 둘이어도 뒤 칸은 대화 창 링크의 앞 칸을 따른다
        let mut buf = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 6, 1));
        buf[(0, 0)].set_symbol("치");
        let mut cells = rec(&buf)[..2].to_vec();
        buf[(0, 0)].reset();
        buf[(0, 0)].set_symbol("x");
        let float = std::sync::Arc::new(crate::hyperlink::LinkKey::new("float", "https://float.x"));
        cells.push(((0, 0), float.clone(), buf[(0, 0)].clone()));
        s.link_cells = cells;
        publish_links(&buf, &mut s);
        assert_eq!(s.link_map.len(), 1, "{:?}", s.link_map);
        assert_eq!(s.link_map.get(&(0, 0)), Some(&float), "떠 있는 창 조각의 링크만");
        assert_eq!(shared.lock().unwrap().get(&(0, 0)), Some(&float));
    }

    /// 머리줄 (줄 번호, 줄): ` · <label>`이 든 마지막 줄 (세션 이름, 또는 이름 칸이 비었을 때 권한 모드 뒤의 세션 id 8자, porchr-ui#9)
    pub(crate) fn header_of<'a>(scr: &'a str, label: &str) -> (usize, &'a str) {
        let mark = format!(" · {label}");
        scr.lines().enumerate().filter(|(_, l)| l.contains(&mark)).last().unwrap_or_else(|| panic!("머리줄({label})이 없다\n{scr}"))
    }

    /// 이어받음 줄·앞 대화 블록 : 앞 대화는 처음에 접히고(머리 줄에 CLI 이름·마지막 압축 뒤·줄 수), 펴면 CLI가 내보낸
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

    /// 엔진 자신의 머리(답 창의 `❯ 1. [ ] ` 등)는 좁아도 줄이지 않는다 (줄이기는 꾸미기 고리가 준 머리에만)
    #[test]
    fn engine_heads_are_not_cut_on_narrow_rows() {
        let rows = head_rows(vec![Span::raw("❯ 1. [ ] ")], "고르기", 16, Style::new());
        assert!(rows[0].line.to_string().starts_with("❯ 1. [ ] "), "{:?}", rows[0].line.to_string());
    }

    #[test]
    fn multiturn_screen() {
        let mut s = state_with("multiturn", false);
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("❯ 암호는 '바나나'야."), "{scr}");
        assert!(scr.contains("바나나"), "{scr}");
        // 턴 끝 줄의 기본 모양(✻ Worked …)은 화면 플러그인 (code_transcript_tests.rs). 플러그인이 없으면 엔진의 최소 줄
        assert!(scr.contains("턴 끝 (end_turn) · "), "{scr}");
        // 머리줄·바닥 줄은 화면 플러그인 (code_statusline_tests.rs). 플러그인이 없으면 머리줄 자리에 엔진의 최소 상태 한 줄
        assert!(header_of(&scr, "idle").1.starts_with("9da9b80e · idle"), "{scr}");
    }

    #[test]
    fn nfd_hangul_is_drawn_composed_but_text_stays() {
        // Finder가 만든 NFD 한글(보 = ᄇ + ᅩ)은 그릴 때만 완성형으로 (tmux 3.5a가 풀어진 모음을 한 칸씩 센다)
        let nfd = "[\u{1107}\u{1169}\u{1100}\u{1169}\u{1109}\u{1165}_\u{110E}\u{116C}\u{110C}\u{1169}\u{11BC}.txt]";
        let old = "\u{1100}\u{119E}"; // 옛한글 ᄀ + ᆞ: 합칠 완성형이 없다
        let old_final = "\u{1100}\u{1161}\u{11F0}"; // ᄀ + ᅡ + 옛 끝소리 ᇰ: 반만 합치면(가 + ᇰ) tmux가 여전히 민다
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
        screen(&mut s, 100, 30);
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
        assert!(scr.contains("9da9b80e · idle · manual"), "승인 뒤 바뀐 권한 모드가 머리줄 자리에 (Claude Code의 default는 manual로, 최소 상태 줄)\n{scr}");
    }

    /// 최소 상태 줄: 에이전트를 띄우기 전이면 코어가 알린 처음 띄울 때 넘길 권한 모드
    #[test]
    fn minimal_status_shows_the_launch_mode_before_the_agent_starts() {
        let mut s = UiState::new("abcd1234-0000".into(), "/w".into(), None);
        let mut me = crate::sessions::tests::info("abcd1234-0000", SessionState::Idle, 1, 1);
        me.launch_permission_mode = Some(porchr_proto::EffectiveMode { mode: "plan".into(), origin: porchr_proto::ValueOrigin::Config });
        s.sessions.set_all(vec![me]);
        let scr = screen(&mut s, 80, 10);
        assert!(scr.contains("abcd1234 · idle · plan"), "{scr}");
    }

    /// 여러 파일을 고치는 요청 하나 (Codex): 지우는 파일은 내용의 첫 곳에 가리지 않는다
    #[test]
    fn a_request_that_deletes_files_says_so() {
        let diff = |path: &str, old: Option<&str>, new: &str| porchr_proto::ToolCallContent::Diff(porchr_proto::Diff { path: path.into(), old_text: old.map(Into::into), new_text: new.into() });
        let ask = |content: Vec<porchr_proto::ToolCallContent>, deletes: &[&str], input: serde_json::Value| {
            let t: ToolCallUpdate = serde_json::from_value(serde_json::json!({"toolCallId": "c", "kind": "edit", "rawInput": input, "_meta": {"porchr": {"deletes": deletes}}})).unwrap();
            let t = ToolCallUpdate { content: Some(content), ..t };
            (permission_deletes(&t, "/w").join(","), permission_detail(&t))
        };
        let mixed = vec![diff("/w/a", None, "one"), diff("/w/keep", Some("x"), ""), diff("/w/b", Some("1"), "2")];
        assert_eq!(ask(mixed, &["/w/keep"], serde_json::json!({"reason": "정리"})), ("keep".into(), "까닭: 정리\n쓸 내용 (외 1곳): one".into()));
        assert_eq!(ask(vec![diff("/w/keep", Some("x"), "")], &["/w/keep"], serde_json::json!({"reason": null, "grantRoot": null})), ("keep".into(), String::new()));
        assert_eq!(ask(vec![diff("/w/a", Some("한 줄"), "")], &[], serde_json::json!({})), (String::new(), "바꿀 것: 한 줄 → ".into()), "비우는 고치기는 지우기가 아니다");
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
        let mut s = state_with("question", true);
        let mut me = crate::sessions::tests::info(&s.session_id, SessionState::Running, 1, 1);
        me.agent = "codex".into();
        s.sessions.set_all(vec![me]);
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("┌ Codex의 질문 "), "{scr}");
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

    pub(crate) fn with_sessions(s: &mut UiState) {
        use crate::sessions::tests::{info, perm};
        let mut me = info(&s.session_id, SessionState::Idle, 1, 5);
        me.title = Some("지금 세션 이름".into());
        let mut other = info("bbbbbbbb-2", SessionState::AwaitingPermission, 2, 9);
        other.title = Some("다른 일".into());
        other.pending_permissions.push(perm("r"));
        s.sessions.set_all(vec![me, other, info("cccccccc-3", SessionState::Running, 3, 7)]);
    }

    #[test]
    fn theme_paints_background_floats_and_search() {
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
        // 떠 있는 창은 NormalFloat 바탕, 양옆 한 칸과 바깥은 Normal (떠 있는 Lua 창: 고르기 창, 엔진이 칠한다)
        lua_win(&s, "pick", &["고르기 창"], crate::panel::WinCfg {
                float: Some(crate::panel::Float { relative: crate::panel::Relative::Screen, row: 0, col: 0, width: crate::panel::Dim::Cells(60), height: crate::panel::Dim::Cells(10), max_height: None, anchor: crate::panel::Anchor::Center, zindex: 100 }),
                border: crate::panel::Border::Single,
                ..Default::default()
            }, None);
        t.draw(|f| draw(f, &mut s)).unwrap();
        let buf = t.backend().buffer();
        let floats = buf.content().iter().filter(|c| c.bg == mantle).count();
        assert!(floats > 100, "고르기 창 바탕: {floats}칸");
        assert_eq!(buf.cell((0, 0)).unwrap().bg, base);
        assert_eq!(buf.cell((1, 12)).unwrap().bg, base, "고르기 창 왼쪽 바깥 칸");
        s.panels.borrow_mut().win_close(WinName::intern("pick"));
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

    /// `[ui] transparent`: true면 Normal 바탕은 칠하지 않고, 떠 있는 창·찾기 칠하기 바탕은 그대로. "all"이면 떠 있는 창 바탕도 칠하지 않는다
    #[test]
    fn transparent_skips_the_normal_background_only() {
        use crate::theme::Transparent;
        let mut s = state_with("multiturn", false);
        with_sessions(&mut s);
        assert!(s.set_theme("catppuccin-mocha"));
        crate::theme::set_transparent(Transparent::Normal);
        let (base, mantle) = (Color::Rgb(0x1e, 0x1e, 0x2e), Color::Rgb(0x18, 0x18, 0x25));
        let mut t = Terminal::new(TestBackend::new(100, 24)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let painted = |t: &Terminal<TestBackend>, c: Color| t.backend().buffer().content().iter().filter(|x| x.bg == c).count();
        assert_eq!(painted(&t, base), 0, "Normal 바탕(base)을 칠한 칸이 없다");
        assert_eq!(t.backend().buffer().cell((0, 0)).unwrap().bg, Color::Reset);
        assert_eq!(crate::theme::hl(Hl::Normal).fg, crate::theme::current().style(Hl::Normal).fg, "글 색은 그대로");
        lua_win(&s, "pick", &["고르기 창"], crate::panel::WinCfg {
                float: Some(crate::panel::Float { relative: crate::panel::Relative::Screen, row: 0, col: 0, width: crate::panel::Dim::Cells(60), height: crate::panel::Dim::Cells(10), max_height: None, anchor: crate::panel::Anchor::Center, zindex: 100 }),
                border: crate::panel::Border::Single,
                ..Default::default()
            }, None);
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert!(painted(&t, mantle) > 100, "떠 있는 창 바탕은 그대로");
        // "all": 떠 있는 창 바탕(NormalFloat mantle, 그것을 따라간 Pmenu)도. 다른 바탕(Visual surface1)은 그대로, 글 색도 그대로
        crate::theme::set_transparent(Transparent::All);
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert_eq!((painted(&t, base), painted(&t, mantle)), (0, 0), "Normal·NormalFloat 바탕을 칠한 칸이 없다");
        assert_eq!(crate::theme::hl(Hl::Pmenu).bg, Some(Color::Reset), "NormalFloat을 따라간 이름표도");
        assert_eq!(crate::theme::hl(Hl::Visual).bg, crate::theme::current().style(Hl::Visual).bg, "고른 줄 바탕은 그대로");
        assert_eq!(crate::theme::hl(Hl::NormalFloat).fg, crate::theme::current().style(Hl::NormalFloat).fg, "글 색은 그대로");
        crate::theme::set_transparent(Transparent::Off);
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert!(painted(&t, base) > 0, "끄면 다시 칠한다");
        assert!(s.set_theme("terminal"));
    }


    #[test]
    fn nerd_icons_replace_glyphs_and_keep_widths() {
        crate::icons::use_test_nerd(true);
        let mut s = state_with("permission", true);
        with_sessions(&mut s);
        let scr = screen(&mut s, 120, 30);
        crate::icons::use_test_nerd(false);
        assert!(scr.contains("\u{f023} 권한 요청 · Write"), "권한 요청 블록\n{scr}");
        assert!(scr.contains("\u{f252} \u{f040} Write"), "도구 블록: 상태 + 종류(고치기)\n{scr}");
        assert!(scr.contains("❯ target.txt"), "사용자 글 머리표는 아이콘 세트와 상관없이 ❯ (porchr-ui#8)\n{scr}");
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 120, "넘친 줄: {line}");
        }
        let scr = screen(&mut s, 120, 30);
        assert!(scr.contains("⚑ 권한 요청"), "plain으로 돌아온다 (진행 줄의 답 대기 아이콘은 화면 플러그인 것)\n{scr}");
    }

    #[test]
    fn input_area_grows_to_half_and_scrolls_with_scrolloff() {
        let mut s = state_with("multiturn", false);
        let text: String = (0..40).map(|i| format!("줄{i}")).collect::<Vec<_>>().join("\n");
        s.input.insert_str(&text);
        // 높이 30: 입력창 + 머리줄은 15줄까지 → 입력창 안 12줄 (테두리 2, 머리줄 1)
        let scr = screen(&mut s, 100, 30);
        let lines: Vec<&str> = scr.lines().collect();
        assert!(lines[15].starts_with("┌ 입력"), "입력창 위 테두리는 화면 절반에서\n{scr}");
        assert_eq!(s.input_view().height, 12);
        assert!(lines[28].starts_with("└") && header_of(&scr, "idle").0 == 29, "{scr}");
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

    /// 빈 대화 창 (대화가 시작되기 전): 포커스가 있으면 안내 줄 앞에 ▌, 글자 커서(플러그인 normal)면 첫 줄 첫 칸(여백 2칸 뒤)에 터미널 커서
    #[test]
    fn empty_transcript_shows_focus_and_cursor() {
        let mut s = UiState::new("s".into(), CWD.into(), None);
        s.transcript_pad_top = 0;
        let mut t = Terminal::new(TestBackend::new(60, 21)).unwrap();
        let sym = |t: &Terminal<TestBackend>, x: u16| t.backend().buffer().cell((x, 0)).unwrap().symbol().to_string();
        // 그리기 전에 커서를 구석에 둔다: 그리기가 커서를 놓지 않으면(숨기면) 그 자리 그대로다
        let draw_from_corner = |t: &mut Terminal<TestBackend>, s: &mut UiState| {
            t.set_cursor_position(Position::new(59, 20)).unwrap();
            t.draw(|f| draw(f, s)).unwrap();
        };
        draw_from_corner(&mut t, &mut s);
        assert_eq!((sym(&t, 0), sym(&t, 1), sym(&t, 2)), (" ".into(), " ".into(), "질".into()), "입력창에 있으면 ▌ 없이 안내 줄");
        // 블록 단위 (내장 키맵·normal 조작): ▌로 포커스가 보이고, 터미널 커서는 놓지 않는다 (블록이 있는 대화 창과 같다)
        s.set_focus(WinName::TRANSCRIPT);
        draw_from_corner(&mut t, &mut s);
        assert_eq!((sym(&t, 0), sym(&t, 2)), ("▌".into(), "질".into()));
        assert_eq!(t.backend().buffer().cell((0, 0)).unwrap().fg, crate::theme::hl(Hl::BlockBar).fg.unwrap_or(Color::Reset), "고른 블록의 ▌와 같은 색");
        assert_eq!(t.get_cursor_position().unwrap(), Position::new(59, 20), "블록 단위는 터미널 커서를 놓지 않는다");
        // 글자 커서 (플러그인 normal): 빈 버퍼의 nvim처럼 첫 줄 첫 칸
        s.vi_normal = true;
        s.cursor_shape = crate::state::CursorShape::Block;
        draw_from_corner(&mut t, &mut s);
        assert_eq!(sym(&t, 0), "▌");
        assert_eq!(t.get_cursor_position().unwrap(), Position::new(2, 0), "첫 줄 첫 칸 (블록 여백 2칸 뒤)");
        // 움직이는 키는 아무것도 하지 않는다 (빈 본문)
        use crate::edit::Motion;
        for m in [Motion::Down, Motion::LastLine, Motion::FirstLine, Motion::Right] {
            s.handle_n(crate::keymap::Action::Motion(m), None);
        }
        draw_from_corner(&mut t, &mut s);
        assert_eq!(t.get_cursor_position().unwrap(), Position::new(2, 0), "j G gg l 뒤에도 그 자리");
        // 입력창으로 돌아오면 ▌가 없다
        s.set_focus(WinName::INPUT);
        draw_from_corner(&mut t, &mut s);
        assert_eq!(sym(&t, 0), " ");
    }

    /// 본문 글자 커서: 터미널 커서 자리, scrolloff, 고른 범위 뒤집기, 복사한 곳 칠하기, 반 화면, 맨 아래 따라가기
    #[test]
    fn body_cursor_selection_flash_and_scrolloff() {
        use crate::edit::{Cmd, Motion, Operator, VisualKind};
        use crate::keymap::Action;
        let mut s = UiState::new("s".into(), CWD.into(), None);
        s.transcript.items = crate::tracked::TrackedVec::from((0..30).map(|i| Item::User { text: format!("질문 {i:02}"), message_id: None, images: vec![] }).collect::<Vec<_>>());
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
        // 화면 스크롤 (screen.rs): Ctrl+y는 맨 위 한 줄, zt는 커서 줄을 위에서 scrolloff 줄로, L은 아래에서 scrolloff, H는 위에서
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
        s.transcript.items.push(Item::User { text: "새 질문".into(), message_id: None, images: vec![] });
        t.draw(|f| draw(f, &mut s)).unwrap();
        assert!(s.body.text()[s.body.cursor()..].starts_with("새 질문"), "맨 아래 줄을 따라간다");
        assert_eq!(s.selected, 30);
        s.handle(Action::Motion(Motion::Up));
        s.transcript.items.push(Item::User { text: "또".into(), message_id: None, images: vec![] });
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

    /// 백그라운드 작업: Claude Code 2.1.319 기록의 모양
    pub(crate) fn bg_task(id: &str, ty: &str, sub: Option<&str>, desc: &str, tool: Option<&str>, progress: Option<(u64, u64)>) -> porchr_proto::BackgroundTask {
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

    /// Claude Code 자체의 세션끼리 메시지로 받은 글 (`agent_output` `peer_message`)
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
        assert!(s.transcript.is_turn_start(at), "받은 글은 턴을 연다 (턴 점프)");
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
        assert!(!s.transcript.is_turn_start(second), "턴 가운데 온 받은 글은 턴을 가르지 않는다");
        // 같은 세션 안 백그라운드 서브에이전트가 보낸 글·끝 보고, 글 조각으로 온 글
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
        assert!(scr.contains("→ delivered to session ab12cd34-0000"), "보내기는 접혀 있어도 결과 첫 줄(전함·대기·잡아 둠)을 남긴다\n{scr}");
        let send = s.transcript.items.iter().rposition(|i| matches!(i, Item::Tool(t) if t.id == "t2")).unwrap();
        let Item::Tool(sent) = &s.transcript.items[send] else { unreachable!() };
        assert_eq!(sent.session_targets(), vec!["ab12cd34-0000".to_string()], "에이전트가 준 앞부분 ab12 대신 결과 글의 전체 id");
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
    fn subs_jump_goes_round_the_family() {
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
        // 도는 sub 줄은 화면 플러그인 (code_statusline_tests.rs). main에서는 첫 sub, 도는 sub에서는 다음, 끝이면 main
        assert_eq!(s.handle(Action::SubsJump), Some(Effect::SwitchSession("sub-a".into())));
        let mut in_sub = s.for_session(&s.sessions.get("sub-b").unwrap().clone());
        assert_eq!(in_sub.handle(Action::SubsJump), Some(Effect::SwitchSession("sub-c".into())));
        let mut last = in_sub.for_session(&in_sub.sessions.get("sub-c").unwrap().clone());
        assert_eq!(last.handle(Action::SubsJump), Some(Effect::SwitchSession(me.clone())), "끝이면 main");
        let mut resting = last.for_session(&last.sessions.get("sub-d").unwrap().clone());
        assert_eq!(resting.handle(Action::SubsJump), Some(Effect::SwitchSession("sub-a".into())), "쉬는 sub에서는 첫 도는 sub");
        resting.sessions.set_all(vec![main]);
        assert_eq!(resting.handle(Action::SubsJump), None);
        let scr = screen(&mut resting, 120, 24);
        assert!(scr.contains("이 main의 도는 sub가 없다"), "도는 sub가 없으면 누르면 알린다\n{scr}");
    }

    /// 흐름의 문: 답 창에 앞뒤 단계·보고 전부·보고 파일, "고쳐서 승인"은 $EDITOR로 보고 파일을 열고 닫으면 그 답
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
            sent_after_turn: false,
        }));
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("→ 보고를 고쳐서 승인 (porchr-ui)"), "답은 코어가 준 이름 그대로\n{scr}");
    }

    /// 요청 뒤에 보고 파일을 고쳤으면 답 창은 그 글을 보인다: 승인하면 넘어가는 것은 파일이다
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

    /// 흐름 이어짐 줄과 앞 단계 보고 줄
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
        assert!(scr.contains("── 흐름: 다음 단계(2 \"분석\")는 세션 next-000에서 이어진다 ──"), "가리키는 세션이 목록에 없으면 (Enter)가 없다\n{scr}");
        p.sessions.set_all(vec![info("next-0002", SessionState::Idle, 2, 2)]);
        let scr = screen(&mut p, 120, 10);
        assert!(scr.contains("── 흐름: 다음 단계(2 \"분석\")는 세션 next-000에서 이어진다 (Enter) ──"), "{scr}");
    }

    #[test]
    fn held_mail_asks_with_the_sender_and_the_whole_text() {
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
        let w = &s.sessions.update(news)[0];
        assert_eq!((w.kind, w.text.as_str()), ("held", "세션 main-000 \"일을 나눠\"가 보낸 글 (잡아 둠: 이 세션은 우회 모드다)"), "알림의 사실 (글은 화면 플러그인 notify)");
        push(&mut s, EventBody::PermissionRequest(req));
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains(" 잡아 둔 글 "), "답 창 제목\n{scr}");
        assert!(scr.contains("다섯째 줄"), "답 창에 글 전부 (권한 요청처럼 세 줄로 줄이지 않는다)\n{scr}");
        assert!(scr.contains("1. 전한다") && scr.contains("2. 버린다"), "{scr}");
        assert!(!scr.contains("3. ") && !scr.contains("할 말 쓰기"), "버릴 때 쓴 글은 어디에도 가지 않는다: 답은 코어가 준 둘뿐\n{scr}");
        assert!(scr.contains("PgUp/PgDn 글"), "길면 넘기며 본다는 안내\n{scr}");
        assert!(!scr.contains("fromSessionId"), "입력 JSON은 보이지 않는다\n{scr}");
        assert!(scr.contains("✉ 잡아 둔 글 · 세션 main-000"), "대화의 블록 머리\n{scr}");
        push(&mut s, EventBody::PermissionResolved(PermissionResolved {
            request_id: "porchr-hold-l1".into(),
            decision: Decision::Allow,
            option_id: Some("deliver".into()),
            by: "porchr-ui".into(),
            message: None,
            sent_message: None,
            sent_after_turn: false,
        }));
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("→ 전한다 (porchr-ui)"), "답은 코어가 준 이름 그대로\n{scr}");
        assert!(scr.contains("  다섯째 줄"), "대화에 무엇을 전했는지 글 전부\n{scr}");
        // 트리: 우편함에 기다리는 글 수
        let mut me = info(&s.session_id, SessionState::Running, 1, 1);
        me.queued_messages = 2;
        s.sessions.set_all(vec![me]);
    }

    /// 거절하며 쓴 말: 다음 글로 가면 여기에는 언제 가는지만 (그 말은 보낸 글로 한 번 보인다), 갈 길이 없으면 말과 가지 않았다는 것
    #[test]
    fn words_written_with_a_rejection_show_once() {
        use porchr_proto::{PermissionRequest, PermissionResolved, ToolCallUpdate};
        for later in [true, false] {
            let mut s = state_with("multiturn", false);
            let mut me = crate::sessions::tests::info(&s.session_id.clone(), SessionState::Running, 1, 1);
            me.agent = "grok".into();
            s.sessions.set_all(vec![me]);
            let tool_call = ToolCallUpdate { tool_call_id: "c1".into(), title: Some("셸".into()), ..Default::default() };
            push(&mut s, EventBody::PermissionRequest(PermissionRequest { request_id: "p1".into(), tool_call, options: vec![], meta: None }));
            push(&mut s, EventBody::PermissionResolved(PermissionResolved {
                request_id: "p1".into(),
                decision: Decision::Deny,
                option_id: None,
                by: "porchr-ui".into(),
                message: Some("다른 길로 해 줘".into()),
                sent_message: None,
                sent_after_turn: later,
            }));
            let scr = screen(&mut s, 100, 40);
            assert!(scr.contains("→ 거절 (porchr-ui)"), "{scr}");
            assert_eq!(scr.contains("다른 길로 해 줘"), !later, "{scr}");
            assert_eq!(scr.contains("쓴 말은 이 턴이 끝나면"), later, "{scr}");
            assert_eq!(scr.contains("가지 않았다"), !later, "{scr}");
        }
    }

    pub(crate) fn bg_list(v: Vec<porchr_proto::BackgroundTask>) -> EventBody {
        EventBody::SessionState(SessionStatePatch { background_tasks: Some(v), ..Default::default() })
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
        assert!(matches!(s.goto_hit(&search_hit(None, "x", "x")), HitOutcome::Missing(_)), "seq가 없다");
        // 블록 안에 그 말이 보이지 않으면 블록 처음 (다른 블록으로 넘어가지 않는다)
        let first_agent = s.transcript.items.iter().position(|i| matches!(i, Item::Agent { .. })).unwrap();
        assert_eq!(s.goto_hit(&search_hit(Some(s.transcript.seqs[first_agent]), "없는말", "없는말")), HitOutcome::Done);
        assert_eq!(s.body.item_of(s.body.cursor()), first_agent);
        // 블록에 안 보이는 말(줄여 그린 경로, 줄을 넘은 묶은 말 등)은 / 찾는 글로 두지 않는다 (n이 엉뚱한 곳으로 가지 않게)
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
    fn search_go_goes_here_or_switches_and_waits_for_the_seq() {
        use crate::state::Effect;
        // 세션 찾기 창은 화면 플러그인: 고른 결과로 가기(search.go)만 엔진
        // 이 세션: 바로 간다
        let mut s = normal_drawn("multiturn");
        let second = s.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::User { .. })).nth(1).map(|(i, _)| i).unwrap();
        let mut other = search_hit(Some(3), "다른 세션의 말", "말");
        other.session_id = "bbbbbbbb-2".into();
        let here = search_hit(Some(s.transcript.seqs[second]), "암호가 뭐였지?", "뭐였지");
        assert_eq!(s.search_all_go(here), vec![], "이 세션이면 효과 없이 바로");
        assert!(s.body.text()[s.body.cursor()..].starts_with("뭐였지"));
        assert_eq!(s.pending_hit, None);
        // 다른 세션: 바꾸고, 고른 곳은 그 세션으로 가져간다
        assert_eq!(s.search_all_go(other.clone()), vec![Effect::SwitchSession("bbbbbbbb-2".into())]);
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
    fn search_sessions_word_opens_with_the_word_or_the_selection() {
        use crate::keymap::Action;
        // 세션 찾기 창은 화면 플러그인: 엔진은 말을 만들어 search.sessions{text}를 부른다
        let asked = |s: &mut UiState| s.component_calls.pop().map(|(n, a, q)| (n, a["text"].as_str().map(String::from), q));
        let mut s = normal_drawn("multiturn");
        let second = s.transcript.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::User { .. })).nth(1).map(|(i, _)| i).unwrap();
        s.goto_hit(&search_hit(Some(s.transcript.seqs[second]), "뭐였지", "뭐였지"));
        s.handle(Action::SearchSessionsWord);
        assert_eq!(asked(&mut s), Some(("search.sessions".into(), Some("뭐였지".into()), false)), "커서 낱말 (? 앞까지)");
        // visual로 고른 글: 빈칸이 있으면 "…"로 묶는다
        s.visual_start(crate::edit::VisualKind::Char);
        for _ in 0..6 {
            s.handle(Action::Motion(crate::edit::Motion::Right));
        }
        assert!(s.body.visual_range().is_some());
        s.handle(Action::SearchSessionsWord);
        assert_eq!(asked(&mut s).and_then(|x| x.1).as_deref(), Some("\"뭐였지? 단어\""));
        // 입력창 (normal)
        let mut s = normal_drawn("multiturn");
        s.focus = WinName::INPUT;
        s.input.set_text("porchr 검색 화면");
        s.input.set_cursor("porchr ".len());
        s.handle(Action::SearchSessionsWord);
        assert_eq!(asked(&mut s).and_then(|x| x.1).as_deref(), Some("검색"));
        // 낱말이 없으면 말 없이 (창은 지난 말 그대로 연다)
        s.input.set_text("   ");
        s.input.set_cursor(1);
        s.handle(Action::SearchSessionsWord);
        assert_eq!(asked(&mut s), Some(("search.sessions".into(), None, false)), "지난 말");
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

    /// 확인 창의 긴 설명 줄은 접는다 (전에는 자르면 영어 글의 끝, 휴지통 자리가 안 보였다)
    #[test]
    fn confirm_lines_wrap() {
        let mut s = state_with("multiturn", false);
        let long = "Moves the session to the trash; delete it from there to remove it for good (trash/ in the state folder)";
        s.confirm = Some(crate::overlay::Confirm { title: " 지우기 ".into(), lines: vec![long.into()], ..Default::default() });
        let scr = screen(&mut s, 100, 30);
        assert!(scr.contains("(trash/ in the state folder)"), "{scr}");
        assert!(!scr.contains('…'), "자르지 않는다\n{scr}");
    }

    /// 알림 창 플러그인이 없으면 (엔진 최소판): 맡지 않은 떠 있는 알림 중 새것 하나를 상태 줄 끝에, 창 없이. 주의·오류는
    /// 수준 이름과 굵게, 기록은 없다, 오류는 더 오래 남는다 (알림 창의 모양·색은 화면 묶음 porchr-code notify: code_notify_tests.rs)
    #[test]
    fn notice_levels_in_the_minimal_status_line() {
        let mut s = state_with("multiturn", false);
        s.log("기록만 하는 글");
        let last = |s: &mut UiState| screen(s, 100, 20).lines().last().unwrap().to_string();
        assert!(!last(&mut s).contains("기록만"), "기록은 보이지 않는다");
        s.warn("설정 값이 틀렸다");
        assert!(last(&mut s).contains("· manual · 주의: 설정 값이 틀렸다"), "{}", last(&mut s));
        s.error("보내지 못했다");
        let scr = screen(&mut s, 100, 20);
        let l = scr.lines().last().unwrap();
        assert!(l.contains("· 오류: 보내지 못했다") && !l.contains("설정 값이"), "새것 하나: {l}");
        assert!(!scr.contains("┌ 오류") && !scr.contains("┌ 주의"), "창이 아니다\n{scr}");
        let mut t = Terminal::new(TestBackend::new(100, 20)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let buf = t.backend().buffer();
        let x = (0..100u16).find(|&x| buf.cell((x, 19)).unwrap().symbol() == "오").unwrap();
        let c = buf.cell((x, 19)).unwrap();
        assert!(c.modifier.contains(Modifier::BOLD) && c.fg == Color::Reset, "굵게, 색 없이");
        s.history.iter_mut().for_each(|n| n.at -= crate::state::NOTICE_TTL + std::time::Duration::from_secs(1));
        assert!(last(&mut s).contains("오류: 보내지 못했다"), "오류는 더 오래 남는다");
        s.history.iter_mut().for_each(|n| n.at -= crate::state::ERROR_TTL);
        assert!(!last(&mut s).contains("보내지 못했다") && !last(&mut s).contains("설정 값이"), "떠 있는 시간이 지나면 없다");
        assert_eq!(s.history.len(), 3, "셋 다 지난 알림에 있다");
    }

    #[test]
    fn which_key_is_not_drawn_by_the_engine() {
        use crate::overlay::{WhichEntry, WhichKey};
        let mut s = state_with("multiturn", false);
        let e = |k: &str, l: &str, g| WhichEntry { key: k.into(), label: l.into(), group: g };
        // which-key 창은 화면 플러그인이 그린다 (porchr-code pickers, code_pickers_tests.rs). 엔진은 그리지 않는다
        s.which_key = Some(WhichKey { prefix: "Space".into(), entries: vec![e(",", "세션 고르기", false), e("a", "에이전트", true), e("q", "나가기", true)] });
        let scr = screen(&mut s, 100, 20);
        assert!(!scr.contains("┌ Space ") && !scr.contains("a → +에이전트"), "엔진은 which-key 창을 그리지 않는다\n{scr}");
        s.which_key = None;
    }

    /// 자동 이어 가기 줄. 취소 키는 아직 기다리는 줄에만
    #[test]
    fn auto_continue_lines() {
        use crate::model::tests::auto;
        use porchr_proto::{AutoContinueState as S, AutoContinueStop as R};
        let ev = |e: EventBody| match e {
            EventBody::AutoContinue(a) => a,
            _ => unreachable!(),
        };
        let cx = Cx { cwd: "/", sessions: &[], cancel_key: Some("Ctrl+X"), session_agent: None, decor: None, nested: false, models: &[] };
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
        // 취소 안내는 그 UI의 실제 턴 멈추기 키 (플러그인 없이는 내장 Ctrl+X)
        let s = UiState::new("s".into(), "/".into(), None);
        let (_, k, _) = auto_continue_text(&ev(auto(S::Waiting, Some(1), None)), true, &Cx::of(&s));
        assert!(k.ends_with(" · Ctrl+X 취소"), "{k}");
        // 말이 안 되는 시각에도 멈추지 않는다
        let mut far = ev(auto(S::Waiting, Some(1), None));
        far.resets_at = u64::MAX;
        far.continue_at = None;
        let _ = auto_continue_text(&far, true, &cx);
        // 블록 원문(Y)은 이어 간 줄이면 보낸 글
        let it = Item::AutoContinue { ev: ev(auto(S::Continued, Some(1), None)), live: false };
        assert!(item_source(&it, "/").is_some_and(|t| t.starts_with("Your claude.ai")));
    }

    /// agent spec 줄 (`agent_spec`): 바꾼 줄에 결과가 붙는다. 모델은 그 CLI의 표시 이름, 턴 끝에 보낼 것은 "턴 끝에 바뀜"에서 "턴 끝에 보냄"으로,
    /// 받아들였지만 다르면 CLI가 알린 값(주의 색), 거절이면 CLI 글 그대로. 결과만 온 줄도 그린다
    #[test]
    fn spec_lines() {
        use porchr_proto::{AgentModel, AgentSpecChanged, SpecDelivery, SpecPhase, SpecValues};
        let models = vec![AgentModel {
            value: "opus".into(),
            display_name: Some("Opus 5.5".into()),
            description: None,
            resolved_model: None,
            supports_effort: Some(true),
            effort_levels: vec![],
        }];
        let cx = Cx { cwd: "/", sessions: &[], cancel_key: None, session_agent: Some("claude"), decor: None, nested: false, models: &models };
        let ev = |phase, spec: SpecValues| AgentSpecChanged {
            phase,
            spec,
            previous: None,
            by: None,
            delivery: None,
            reported: None,
            model_differs: false,
            effort_differs: false,
            failed: vec![],
            error: None,
        };
        let v = |m: Option<&str>, e: Option<&str>| SpecValues { model: m.map(String::from), effort: e.map(String::from), permission_mode: None };
        let mut t = crate::model::Transcript::default();
        let mut seq = 0;
        let mut push = |t: &mut crate::model::Transcript, c: AgentSpecChanged| {
            seq += 1;
            let raw = serde_json::json!({ "seq": seq, "sessionId": "s", "ts": 1, "kind": "agent_spec", "payload": c });
            t.apply(&serde_json::from_value(raw).unwrap());
        };
        let req = AgentSpecChanged { by: Some("porchr-ui".into()), delivery: Some(SpecDelivery::TurnEnd), ..ev(SpecPhase::Requested, v(Some("opus"), Some("high"))) };
        push(&mut t, req.clone());
        let line = |t: &crate::model::Transcript| match t.items.last() {
            Some(Item::Spec(sp)) => spec_text(sp, &cx),
            other => panic!("{other:?}"),
        };
        assert_eq!(line(&t), ("모델 → Opus 5.5 · effort high (사용자, 턴 끝에 바뀜)".to_string(), false));
        push(&mut t, AgentSpecChanged { reported: Some(v(Some("claude-opus-5-5"), Some("high"))), ..ev(SpecPhase::Applied, v(Some("opus"), Some("high"))) });
        assert_eq!(t.items.len(), 1, "결과는 바꾼 줄에 붙는다");
        assert_eq!(line(&t), ("모델 → Opus 5.5 · effort high (사용자, 턴 끝에 보냄)".to_string(), false));
        // 받아들였지만 effort가 잘렸다
        push(&mut t, AgentSpecChanged { delivery: Some(SpecDelivery::Now), ..ev(SpecPhase::Requested, v(None, Some("max"))) });
        push(&mut t, AgentSpecChanged { reported: Some(v(Some("claude-opus-5-5"), Some("high"))), effort_differs: true, ..ev(SpecPhase::Applied, v(None, Some("max"))) });
        assert_eq!(line(&t), ("effort → max (사용자) · Claude Code가 알린 값 effort high".to_string(), true));
        // 거절: CLI 글 그대로
        push(&mut t, AgentSpecChanged { delivery: Some(SpecDelivery::Now), ..ev(SpecPhase::Requested, v(Some("nope"), None)) });
        push(&mut t, AgentSpecChanged { failed: vec!["model".into()], error: Some("Unknown model: nope".into()), ..ev(SpecPhase::Rejected, v(Some("opus"), None)) });
        assert_eq!(line(&t), ("모델 → nope (사용자) · Claude Code가 거절해 앞 값으로: Unknown model: nope".to_string(), true));
        // 보낸 뒤 답이 없었다 (rejected · next_launch): 거절·되돌림이 아니라 값이 남아 다음에 띄울 때 간다. 결과는 바꾼 줄에 붙는다
        push(&mut t, AgentSpecChanged { delivery: Some(SpecDelivery::Now), ..ev(SpecPhase::Requested, v(Some("opus"), None)) });
        let n = t.items.len();
        push(&mut t, AgentSpecChanged {
            failed: vec!["model".into()],
            delivery: Some(SpecDelivery::NextLaunch),
            error: Some("에이전트가 모델 바꾸기에 답하지 않았다 (세션에는 바꾼 값이 남고 다음에 띄울 때 넘긴다)".into()),
            ..ev(SpecPhase::Rejected, v(Some("opus"), None))
        });
        assert_eq!(t.items.len(), n, "답 없음 결과도 바꾼 줄에 붙는다");
        assert_eq!(
            line(&t),
            ("모델 → Opus 5.5 (사용자) · 답 없음: 에이전트가 모델 바꾸기에 답하지 않았다 (세션에는 바꾼 값이 남고 다음에 띄울 때 넘긴다)".to_string(), true),
            "코어의 글이 뜻을 다 말한다: 거절해 앞 값으로가 아니다"
        );
        t.items.truncate(n - 1);
        // 다음에 띄울 때, 권한 모드
        push(&mut t, AgentSpecChanged {
            delivery: Some(SpecDelivery::NextLaunch),
            ..ev(SpecPhase::Requested, SpecValues { permission_mode: Some("plan".into()), ..v(Some("x-1"), None) })
        });
        assert_eq!(line(&t).0, "모델 → x-1 · 권한 plan (사용자, 다음에 띄울 때)");
        // 결과만 온 줄 (바꾼 줄 없이: 앞 결과가 다 붙어 있다)
        push(&mut t, AgentSpecChanged { reported: Some(v(Some("m"), None)), model_differs: true, ..ev(SpecPhase::Applied, v(Some("opus"), None)) });
        assert_eq!(t.items.len(), 4, "열린 바꾼 줄(다음에 띄울 때)에 붙는다");
        push(&mut t, AgentSpecChanged { reported: Some(v(Some("m"), None)), model_differs: true, ..ev(SpecPhase::Applied, v(Some("opus"), None)) });
        assert_eq!(t.items.len(), 5);
        assert_eq!(line(&t), ("모델 → Opus 5.5 · Claude Code가 알린 값 모델 m".to_string(), true));
        assert!(item_source(t.items.last().unwrap(), "/").is_none(), "원문은 보이는 글");
        // 한 턴에 두 번 바꾸면 코어가 합쳐 턴 끝에 한 번 보내고 결과도 한 번: 열린 턴 끝 줄 모두에 붙는다
        let mut t = crate::model::Transcript::default();
        push(&mut t, AgentSpecChanged { delivery: Some(SpecDelivery::TurnEnd), ..ev(SpecPhase::Requested, v(Some("opus"), None)) });
        push(&mut t, AgentSpecChanged { delivery: Some(SpecDelivery::TurnEnd), ..ev(SpecPhase::Requested, v(None, Some("low"))) });
        push(&mut t, AgentSpecChanged { reported: Some(v(Some("claude-opus-5-5"), Some("low"))), ..ev(SpecPhase::Applied, v(Some("opus"), Some("low"))) });
        let texts: Vec<String> = t.items.iter().map(|i| match i {
            Item::Spec(sp) => spec_text(sp, &cx).0,
            other => panic!("{other:?}"),
        }).collect();
        assert_eq!(texts, ["모델 → Opus 5.5 (사용자, 턴 끝에 보냄)", "effort → low (사용자, 턴 끝에 보냄)"], "앞 줄이 \"턴 끝에 바뀜\"으로 남지 않는다");
        let texts = |t: &crate::model::Transcript| -> Vec<String> {
            t.items.iter().map(|i| match i {
                Item::Spec(sp) => spec_text(sp, &cx).0,
                other => panic!("{other:?}"),
            }).collect()
        };
        let perm = |m: Option<&str>, p: &str| SpecValues { permission_mode: Some(p.into()), ..v(m, None) };
        // 턴 중에 모델과 권한을 같이 바꾸면 권한은 바로 간다: 권한 결과는 모델이 턴 끝을 기다리는 줄을 닫지 않는다 (따로 한 줄)
        let mut t = crate::model::Transcript::default();
        push(&mut t, AgentSpecChanged { delivery: Some(SpecDelivery::TurnEnd), ..ev(SpecPhase::Requested, v(None, Some("low"))) });
        push(&mut t, AgentSpecChanged { delivery: Some(SpecDelivery::TurnEnd), ..ev(SpecPhase::Requested, perm(Some("opus"), "plan")) });
        push(&mut t, AgentSpecChanged { ..ev(SpecPhase::Applied, perm(None, "plan")) });
        assert_eq!(texts(&t), ["effort → low (사용자, 턴 끝에 바뀜)", "모델 → Opus 5.5 · 권한 plan (사용자, 턴 끝에 바뀜)", "권한 → plan"]);
        push(&mut t, AgentSpecChanged { ..ev(SpecPhase::Applied, v(Some("opus"), Some("low"))) });
        assert_eq!(texts(&t)[..2], ["effort → low (사용자, 턴 끝에 보냄)", "모델 → Opus 5.5 · 권한 plan (사용자, 턴 끝에 보냄)"]);
        // 권한만 바꾼 줄에는 권한 결과가 붙는다
        push(&mut t, AgentSpecChanged { delivery: Some(SpecDelivery::Now), ..ev(SpecPhase::Requested, perm(None, "default")) });
        push(&mut t, AgentSpecChanged { ..ev(SpecPhase::Applied, perm(None, "default")) });
        assert_eq!(t.items.len(), 4);
        // 에이전트가 끝나 코어가 턴 끝에 보낼 것을 다음에 띄울 때로 돌리면 열린 턴 끝 줄을 닫는다 (새 줄 없이), 다음 결과는 거기 붙지 않는다
        let mut t = crate::model::Transcript::default();
        push(&mut t, AgentSpecChanged { delivery: Some(SpecDelivery::TurnEnd), ..ev(SpecPhase::Requested, v(Some("opus"), None)) });
        push(&mut t, AgentSpecChanged { by: Some("core".into()), delivery: Some(SpecDelivery::NextLaunch), ..ev(SpecPhase::Requested, v(Some("opus"), None)) });
        assert_eq!(texts(&t), ["모델 → Opus 5.5 (사용자, 다음에 띄울 때)"]);
        push(&mut t, AgentSpecChanged { reported: Some(v(Some("m"), None)), model_differs: true, ..ev(SpecPhase::Applied, v(Some("opus"), None)) });
        assert_eq!(t.items.len(), 2, "닫힌 줄에는 붙지 않는다");
        // /clear로 가르면 턴 끝에 보내려던 것은 새 세션이 보낸다: 앞 세션의 열린 턴 끝 줄을 닫는다, 뒤 결과는 거기 붙지 않는다
        let mut t = crate::model::Transcript::default();
        push(&mut t, AgentSpecChanged { delivery: Some(SpecDelivery::TurnEnd), ..ev(SpecPhase::Requested, v(Some("opus"), None)) });
        let raw = serde_json::json!({ "seq": 100, "sessionId": "s", "ts": 1, "kind": "session_cleared", "payload": { "clearedTo": "abcdef123456" } });
        t.apply(&serde_json::from_value(raw).unwrap());
        let Item::Spec(sp) = &t.items[0] else { panic!("{:?}", t.items[0]) };
        assert_eq!(spec_text(sp, &cx).0, "모델 → Opus 5.5 (사용자, /clear로 세션 abcdef12에서 보냄)");
    }

    /// spec 바꾸기는 도구 블록처럼 접힌 한 줄 `▸ spec: …`, 펴면 그 글 전부와 그 모델 바꾸기로 Claude Code가 남긴 `/model` 기록 줄 (받은 그대로).
    /// 기록 줄은 따로 한 블록이 되지 않는다. 값이 맞지 않거나 붙일 spec 블록이 없는 기록 줄은 따로 (기록·원본은 그대로: 보이는 곳만 다르다)
    #[test]
    fn spec_block_folds_and_holds_the_model_record() {
        use porchr_proto::{AgentModel, AgentOutputKind, AgentSpecChanged, SpecDelivery, SpecPhase, SpecValues};
        let text_of = |rows: Vec<ScreenRow>| rows.iter().map(|r| r.line.spans.iter().map(|s| s.content.as_ref()).collect::<String>().trim_end().to_string()).collect::<Vec<_>>();
        let models = vec![AgentModel {
            value: "sonnet".into(),
            display_name: Some("Sonnet 5.5".into()),
            description: None,
            resolved_model: None,
            supports_effort: Some(true),
            effort_levels: vec![],
        }];
        let cx = Cx { cwd: "/", sessions: &[], cancel_key: None, session_agent: Some("claude"), decor: None, nested: false, models: &models };
        let mut t = crate::model::Transcript::default();
        let mut seq = 0;
        let mut push = |t: &mut crate::model::Transcript, kind: &str, payload: serde_json::Value| {
            seq += 1;
            let raw = serde_json::json!({ "seq": seq, "sessionId": "s", "ts": 1, "kind": kind, "payload": payload });
            t.apply(&serde_json::from_value(raw).unwrap());
        };
        let spec = |m: &str| SpecValues { model: Some(m.into()), effort: None, permission_mode: None };
        let req = AgentSpecChanged {
            phase: SpecPhase::Requested,
            spec: spec("sonnet"),
            previous: None,
            by: Some("porchr-ui".into()),
            delivery: Some(SpecDelivery::TurnEnd),
            reported: None,
            model_differs: false,
            effort_differs: false,
            failed: vec![],
            error: None,
        };
        push(&mut t, "agent_spec", serde_json::to_value(&req).unwrap());
        push(&mut t, "agent_spec", serde_json::to_value(AgentSpecChanged { phase: SpecPhase::Applied, by: None, delivery: None, ..req.clone() }).unwrap());
        let stdout = "<local-command-stdout>Set model to `sonnet (claude-sonnet-5-5)`</local-command-stdout>";
        let record = |args: &str| serde_json::json!({ "kind": "cli_text", "source": "user", "text": stdout, "raw": { "type": "user", "isReplay": true, "local_command_run": { "command": "model", "args": args } } });
        push(&mut t, "agent_output", record("sonnet"));
        assert_eq!(t.items.len(), 1, "기록 줄은 spec 블록 안에: {:?}", t.items);
        let Item::Spec(sp) = &t.items[0] else { panic!("{:?}", t.items[0]) };
        assert_eq!((sp.records.len(), sp.records[0].kind, sp.records[0].text.as_deref()), (1, AgentOutputKind::CliText, Some(stdout)), "받은 그대로");
        assert!(t.items[0].collapsed() && t.items[0].foldable(), "처음에 접혀 있다");
        let shut = text_of(item_lines(&t.items[0], 80, &cx));
        assert_eq!(shut, vec!["▸ spec: 모델 → Sonnet 5.5 (사용자, 턴 끝에 보냄)".to_string()], "접힌 한 줄");
        assert!(t.items[0].toggle());
        let open = text_of(item_lines(&t.items[0], 120, &cx)).join("\n");
        assert!(open.starts_with("▾ spec: 모델 → Sonnet 5.5 (사용자, 턴 끝에 보냄)"), "{open}");
        assert!(open.contains("  user  <local-command-stdout>Set model to `sonnet (claude-sonnet-5-5)`</local-command-stdout>"), "펴면 기록 줄 그대로: {open}");
        assert!(open.contains("  원래 JSON:") && open.contains("\"local_command_run\""), "따로 한 블록일 때처럼 원래 JSON도: {open}");
        assert_eq!(t.item_at_seq(3), Some(0), "기록 줄의 seq는 그것이 든 spec 블록");
        // 기록 줄이 있는 spec 블록에는 다시 붙이지 않는다, 값이 다른 기록 줄은 따로 한 블록
        push(&mut t, "agent_output", record("sonnet"));
        push(&mut t, "agent_output", record("haiku"));
        assert_eq!(t.items.len(), 3);
        assert!(matches!(&t.items[1], Item::Output(o) if o.text.as_deref() == Some(stdout)) && matches!(&t.items[2], Item::Output(_)));
        // 좁으면 접힌 줄은 자른다 (한 줄)
        let mut t2 = crate::model::Transcript::default();
        push(&mut t2, "agent_spec", serde_json::to_value(&req).unwrap());
        let shut = text_of(item_lines(&t2.items[0], 20, &cx));
        assert_eq!(shut.len(), 1, "{shut:?}");
        // 다음에 띄울 때 넘긴 값(실행 인자)·거절된 값의 블록에는 붙이지 않는다
        let mut t3 = crate::model::Transcript::default();
        push(&mut t3, "agent_spec", serde_json::to_value(AgentSpecChanged { delivery: Some(SpecDelivery::NextLaunch), ..req.clone() }).unwrap());
        push(&mut t3, "agent_spec", serde_json::to_value(AgentSpecChanged { delivery: Some(SpecDelivery::Now), ..req.clone() }).unwrap());
        push(&mut t3, "agent_spec", serde_json::to_value(AgentSpecChanged { phase: SpecPhase::Rejected, by: None, delivery: None, error: Some("no".into()), ..req.clone() }).unwrap());
        push(&mut t3, "agent_output", record("sonnet"));
        assert_eq!(t3.items.len(), 3, "따로 한 블록: {:?}", t3.items);
    }

    #[test]
    fn cancelled_turn_and_narrow_wrap() {
        let mut s = state_with("interrupt", false);
        let scr = screen(&mut s, 40, 20);
        // 기본 모양 `✻ Interrupted after …`는 화면 플러그인 (code_transcript_tests.rs). 엔진의 최소 줄도 오류 수를 붙이고 좁으면 감는다
        assert!(scr.contains("턴 끝 (cancelled)") && scr.contains("오류 1"), "턴 오류 글이 있으면 수를 붙인다 (좁으면 감는다)\n{scr}");
        for line in scr.lines() {
            assert!(UnicodeWidthStr::width(line) <= 40, "넘친 줄: {line}");
        }
    }

    #[test]
    fn minimal_menu_and_cmdline_have_no_colors() {
        use porchr_proto::AvailableCommand;
        let mut s = state_with("multiturn", false);
        assert!(s.set_theme("catppuccin-mocha"));
        s.transcript.commands = vec![AvailableCommand::named("compact"), AvailableCommand::named("context")];
        for c in "/co".chars() {
            s.input.insert_char(c);
        }
        s.completion_refresh();
        let row_of = |b: &ratatui::buffer::Buffer, pat: &str| (0..b.area.height).find(|y| (0..b.area.width).map(|x| b.cell((x, *y)).unwrap().symbol()).collect::<String>().contains(pat));
        let mut t = Terminal::new(TestBackend::new(80, 20)).unwrap();
        t.draw(|f| draw(f, &mut s)).unwrap();
        let b = t.backend().buffer().clone();
        let y = row_of(&b, "/compact").expect("최소판 메뉴");
        let cells: Vec<ratatui::buffer::Cell> = (0..80).map(|x| b.cell((x, y)).unwrap().clone()).collect();
        let slash = cells.iter().position(|c| c.symbol() == "/").unwrap();
        let (c, m, border) = (&cells[slash + 1], &cells[slash + 3], &cells[slash - 2]);
        assert_eq!((c.fg, c.bg), (Color::Reset, Color::Reset), "맞은 글자도 색이 없다: {c:?}");
        assert!(c.modifier.contains(Modifier::BOLD | Modifier::REVERSED), "고른 줄의 맞은 글자는 굵게 뒤집기: {c:?}");
        assert!(m.modifier.contains(Modifier::REVERSED) && !m.modifier.contains(Modifier::BOLD), "고른 줄은 뒤집기: {m:?}");
        assert_eq!((border.symbol(), border.fg, border.bg), ("│", Color::Reset, Color::Reset), "테두리도 색이 없다");
        // 찾기 줄 (머리줄 자리)
        s.completion = None;
        s.input.clear();
        s.search_open(false, None);
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let _ = s.cmdline_key(&KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE));
        t.draw(|f| draw(f, &mut s)).unwrap();
        let b = t.backend().buffer().clone();
        let y = row_of(&b, "/z").expect("최소판 찾기 줄");
        let p = b.cell((0, y)).unwrap();
        assert!(p.symbol() == "/" && p.fg == Color::Reset && p.modifier.contains(Modifier::BOLD), "머리표는 굵게, 색 없이: {p:?}");
        let x = (0..80).rev().find(|x| b.cell((*x, y)).unwrap().symbol() == "]").unwrap();
        let n = b.cell((x, y)).unwrap();
        assert!(n.fg == Color::Reset && n.modifier.contains(Modifier::BOLD), "[없음]은 굵게, 색 없이: {n:?}");
        crate::theme::set_current(crate::theme::test_terminal());
    }

    #[test]
    fn minimal_completion_menu_and_hint() {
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
        // 화면 플러그인이 맡지 않으면 엔진 최소판 메뉴 (같은 글, 색 없이). 설명 창은 없다 (화면 플러그인의 것: code_pickers_tests.rs)
        let scr = screen(&mut s, 100, 24);
        assert!(scr.contains("/compact") && scr.contains("<지시>") && scr.contains("/context") && scr.contains("1/2"), "{scr}");
        s.completion.as_mut().unwrap().selected_at -= crate::complete::DOCS_DELAY;
        let scr = screen(&mut s, 100, 24);
        assert!(!scr.contains("/compact ─") && !scr.contains("인자: <지시>"), "최소판에는 설명 창이 없다\n{scr}");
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
        // 화면보다 후보가 많으면 메뉴를 화면 높이까지 (넘치면 화면 밖에 그리다 멈췄다), 고른 줄은 보인다
        s.transcript.commands = (0..12).map(|i| AvailableCommand::named(format!("cmd{i:02}"))).collect();
        s.input.clear();
        s.input.insert_char('/');
        s.completion_refresh();
        for _ in 0..9 {
            s.completion_action(crate::complete::Compl::Next);
        }
        let scr = screen(&mut s, 40, 10);
        assert!(scr.contains("/cmd09"), "고른 줄이 보인다\n{scr}");
        let scr = screen(&mut s, 40, 6);
        assert!(scr.lines().count() == 6, "{scr}");
    }

    /// `@` 후보의 기준 폴더가 세션 폴더와 다르면 창 제목에: 창을 제목만큼 넓히고, 화면이 좁으면 폴더 앞을 줄인다
    #[test]
    fn file_menu_title_shows_a_folder_other_than_the_session() {
        let mut s = UiState::new("s".into(), CWD.into(), None);
        // 옛 코어의 CLI 후보 (경로가 셸 폴더 기준 상대): 그 폴더를 제목에
        let answer = |cwd: &str| crate::complete::FileAnswer { agent: true, ..crate::complete::FileAnswer::paths("s", "ma", &["main.rs"], Some(cwd)) };
        for c in "@ma".chars() {
            s.input.insert_char(c);
        }
        s.file_answer = Some(answer(CWD));
        s.completion_refresh();
        let scr = screen(&mut s, 80, 20);
        assert!(scr.contains("@main.rs") && !scr.contains("@ ·"), "세션 폴더면 제목이 없다\n{scr}");
        s.file_answer = Some(answer(&format!("{CWD}/porchr-docs/docs/deeper")));
        s.completion = None;
        s.completion_action(crate::complete::Compl::Show);
        let scr = screen(&mut s, 80, 20);
        assert!(scr.contains("┌ @ · ./porchr-docs/docs/deeper ┐"), "창을 제목만큼 넓힌다\n{scr}");
        let scr = screen(&mut s, 24, 12);
        assert!(scr.contains("┌ @ · …s/docs/deeper ┐"), "좁으면 폴더 앞을 줄인다\n{scr}");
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

    /// 작업 과정(Work, porchr#62) 시험의 대화: 끝난 턴 하나(생각·도구·중간 글·도구·마지막 글·턴 끝)와 도는 턴 하나(도는 도구).
    /// 블록: 0 질문, 1 생각, 2 읽기 하나, 3 중간 글, 4 읽기 둘, 5 답 글, 6 턴 끝, 7 둘째 질문, 8 도는 명령. Work는 1..5와 8..9
    fn work_state() -> UiState {
        let mut s = UiState::new("s".into(), CWD.into(), None);
        let tool = |id: &str, title: &str| serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": id, "title": title, "status": "pending"}})).unwrap();
        let done = |id: &str| serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call_update", "payload": {"toolCallId": id, "status": "completed"}})).unwrap();
        let user = |t: &str, id: &str| EventBody::UserMessageChunk(ContentChunk::text(t, Some(id.into())));
        let agent = |t: &str, id: &str| EventBody::AgentMessageChunk(ContentChunk::text(t, Some(id.into())));
        for b in [
            user("질문", "u1"),
            EventBody::AgentThoughtChunk(ContentChunk::text("생각 글", Some("t1".into()))),
            tool("a", "읽기 하나"),
            done("a"),
            agent("중간 글", "m1"),
            tool("b", "읽기 둘"),
            done("b"),
            agent("답 글", "m2"),
            EventBody::TurnEnded(porchr_proto::TurnEnded::new("end_turn", false)),
            user("둘째 질문", "u2"),
            tool("c", "도는 명령"),
        ] {
            push(&mut s, b);
        }
        assert_eq!(s.transcript.items.len(), 9);
        assert_eq!(s.transcript.work_spans(), vec![1..5, 8..9]);
        s
    }

    /// 처음은 펼침(Work가 없던 대화 창 그대로), 접으면 첫 블록 자리에 흐린 한 줄, 숨기면 줄 없이 (턴 끝 줄은 남는다), 숨김을 끄면 Work마다
    /// 펼침·접힘이 그대로 돌아온다
    #[test]
    fn work_folds_to_one_line_and_hides_without_a_line() {
        use crate::keymap::Action;
        let mut s = work_state();
        let plain = screen(&mut s, 80, 40);
        assert!(["질문", "생각", "읽기 하나", "중간 글", "읽기 둘", "답 글", "턴 끝", "도는 명령"].iter().all(|w| plain.contains(w)) && !plain.contains("작업 과정"), "처음은 펼침\n{plain}");
        s.focus = WinName::TRANSCRIPT;
        // 접힌 도구 블록에서 zc: 그 블록은 이미 접혔으니 그 블록이 든 Work를 접는다 (고른 블록은 접힌 줄)
        s.selected = 2;
        s.handle(Action::BlockClose);
        assert_eq!(s.selected, 1, "고른 블록은 접힌 줄로");
        let scr = screen(&mut s, 80, 40);
        assert!(scr.contains("⋯ 작업 과정 · 도구 2 · 생각 1 · 글 1"), "{scr}");
        assert!(!scr.contains("읽기 하나") && !scr.contains("중간 글") && !scr.contains("읽기 둘"), "{scr}");
        assert!(scr.contains("답 글") && scr.contains("턴 끝") && scr.contains("도는 명령"), "마지막 글·턴 끝·다른 Work는 그대로\n{scr}");
        // 접힌 줄은 장식: 본문 글(찾기·복사)이 아니다
        assert!(!s.body.text().contains("작업 과정"), "{:?}", s.body.text());
        // 숨김: 모든 Work가 줄 없이 (자리 줄도, 블록 사이 빈 줄도 하나씩만)
        s.handle(Action::TranscriptToggleWork);
        assert!(s.hide_work);
        let scr = screen(&mut s, 80, 40);
        assert!(!scr.contains("작업 과정 ·") && !scr.contains("읽기") && !scr.contains("생각") && !scr.contains("도는 명령"), "{scr}");
        assert!(scr.contains("질문") && scr.contains("답 글") && scr.contains("턴 끝") && scr.contains("둘째 질문"), "Work 밖은 그대로\n{scr}");
        let rows: Vec<&str> = scr.lines().map(str::trim_end).collect();
        let q = rows.iter().position(|l| l.contains("❯ 질문")).unwrap();
        assert!(rows[q + 1].trim().is_empty() && rows[q + 2].contains("답 글"), "질문과 답 글 사이 빈 줄 하나\n{scr}");
        // 끄면 Work마다 그대로: 앞 Work는 접힌 줄, 도는 Work는 펼침
        s.handle(Action::TranscriptToggleWork);
        let scr = screen(&mut s, 80, 40);
        assert!(!s.hide_work && scr.contains("⋯ 작업 과정 · 도구 2") && scr.contains("도는 명령") && !scr.contains("읽기 하나"), "{scr}");
        // 접힌 줄에서 Enter(block.toggle): 그 Work를 편다
        s.selected = 1;
        s.handle(Action::BlockToggle);
        // (고른 블록 표시 ▌와 알림 줄은 빼고)
        let conv = |scr: &str| scr.lines().take_while(|l| !l.starts_with("┌ 입력")).map(|l| l.replace('▌', " ")).collect::<Vec<_>>();
        assert_eq!(conv(&screen(&mut s, 80, 40)), conv(&plain), "펴면 처음 모양 그대로");
    }

    /// 접힌 줄의 글: 0인 종류는 빼고, 도는 턴의 마지막 Work는 "진행 중", 영어
    #[test]
    fn work_fold_line_counts_kinds_and_shows_a_running_work() {
        use crate::keymap::Action;
        let mut s = work_state();
        s.transcript.status.state = Some(porchr_proto::SessionState::Running);
        s.focus = WinName::TRANSCRIPT;
        s.handle(Action::BlockCloseEvery);
        let scr = screen(&mut s, 80, 40);
        assert!(scr.contains("⋯ 작업 과정 · 도구 2 · 생각 1 · 글 1\n") || scr.contains("⋯ 작업 과정 · 도구 2 · 생각 1 · 글 1 "), "끝난 턴의 Work는 진행 중이 아니다\n{scr}");
        assert!(scr.contains("⋯ 작업 과정 · 도구 1 · 진행 중"), "{scr}");
        s.transcript.status.state = Some(porchr_proto::SessionState::Idle);
        s.transcript.last_seq += 1; // 상태가 바뀌면 이벤트가 온다 (줄을 다시 만든다)
        let scr = screen(&mut s, 80, 40);
        assert!(scr.contains("⋯ 작업 과정 · 도구 1") && !scr.contains("진행 중"), "{scr}");
        let items: Vec<Item> = s.transcript.items[1..5].to_vec();
        let en = |items: &[Item]| {
            porchr_client::lang::pin(porchr_proto::Lang::En);
            let r = work_fold_row(items, false, 80, &Cx::bare(CWD));
            porchr_client::lang::pin(porchr_proto::Lang::Ko);
            r.line.spans.iter().map(|sp| sp.content.to_string()).collect::<String>()
        };
        assert_eq!(en(&items), "⋯ Work · 2 tools · 1 thought · 1 message");
        assert_eq!(en(&items[1..2]), "⋯ Work · 1 tool");
        let plan = Item::Plan { entries: vec![] };
        assert_eq!(en(&[plan.clone(), plan]), "⋯ Work · 2 others");
    }

    /// 블록 이동: 접힌 Work는 한 블록, 숨긴 Work는 없는 블록. 숫자 G도
    #[test]
    fn block_moves_count_a_folded_work_once_and_skip_a_hidden_one() {
        use crate::keymap::Action;
        let mut s = work_state();
        let _ = screen(&mut s, 80, 40);
        s.focus = WinName::TRANSCRIPT;
        s.selected = 3;
        s.handle(Action::BlockCloseAll);
        assert_eq!(s.selected, 1, "zC: 그 블록과 Work를 접는다");
        s.selected = 0;
        s.handle(Action::BlockNext);
        assert_eq!(s.selected, 1, "접힌 줄이 한 블록");
        s.handle(Action::BlockNext);
        assert_eq!(s.selected, 5, "Work의 둘째부터는 건너뛴다");
        s.handle(Action::BlockPrev);
        assert_eq!(s.selected, 1);
        s.handle_n(Action::BlockLast, Some(3));
        assert_eq!(s.selected, 5, "3G: 보이는 블록 셋째");
        s.handle(Action::TranscriptToggleWork);
        s.selected = 0;
        s.handle(Action::BlockNext);
        assert_eq!(s.selected, 5, "숨긴 Work는 없는 블록");
        s.handle(Action::BlockLast);
        assert_eq!(s.selected, 7, "맨 끝의 숨긴 Work도");
        s.selected = 8;
        s.handle(Action::BlockPrev);
        assert_eq!(s.selected, 6);
    }

    /// zc는 그 블록이 접힐 수 있으면 그 블록만, 이미 접혔거나 접을 수 없으면 Work를 접는다. za는 그 블록만. zM zR은 모든 Work도
    #[test]
    fn zc_folds_the_work_after_the_block_and_zm_zr_fold_every_work() {
        use crate::keymap::Action;
        let mut s = work_state();
        let _ = screen(&mut s, 80, 40);
        s.focus = WinName::TRANSCRIPT;
        let folded = |s: &UiState, head: usize| s.transcript.work.folded(s.transcript.block_key(head));
        // 편 도구 블록: zc는 그 블록만 (30줄 단계 → 접힘), 한 번 더면 Work
        s.selected = 2;
        s.handle(Action::BlockToggle);
        assert!(!s.transcript.items[2].collapsed() && !folded(&s, 1), "za는 그 블록만");
        s.handle(Action::BlockClose);
        assert!(s.transcript.items[2].collapsed() && !folded(&s, 1), "zc: 먼저 그 블록");
        s.handle(Action::BlockClose);
        assert!(folded(&s, 1) && s.selected == 1, "이미 접힌 블록의 zc는 Work를 접는다");
        // 접힌 줄에서 zc·zC는 할 것이 없다 (바깥 접기가 없다), zo는 편다
        s.handle(Action::BlockClose);
        s.handle(Action::BlockCloseAll);
        assert!(folded(&s, 1) && s.transcript.items[1].collapsed());
        s.handle(Action::BlockOpen);
        assert!(!folded(&s, 1));
        // 접을 수 없는 블록(중간 글)의 zc
        s.selected = 3;
        s.handle(Action::BlockClose);
        assert!(folded(&s, 1) && s.selected == 1);
        // Work 밖 블록의 zc는 아무것도 하지 않는다
        s.selected = 5;
        s.handle(Action::BlockClose);
        assert_eq!(s.selected, 5);
        // zR: 모든 블록과 모든 Work를 편다, zM: 모두 접는다
        s.handle(Action::BlockOpenEvery);
        assert!(!folded(&s, 1) && !folded(&s, 8) && !s.transcript.items[2].collapsed());
        s.handle(Action::BlockCloseEvery);
        assert!(folded(&s, 1) && folded(&s, 8) && s.transcript.items[2].collapsed());
        assert_eq!(s.selected, 5, "고른 블록이 보이면 그대로");
    }

    /// 글자 커서: zc로 접으면 커서는 접힌 줄, `{ }`·숫자는 접힌 Work를 한 블록으로, 접힌 줄 복사는 Work 블록들의 원문, 숨김을 끄고 켜도
    /// 보이는 블록 안 커서 자리는 그대로, 숨긴 Work 안에 있던 커서는 앞의 보이는 블록으로
    #[test]
    fn work_with_the_text_cursor() {
        use crate::keymap::Action;
        let mut s = work_state();
        s.vi_normal = true;
        let _ = screen(&mut s, 80, 40);
        s.set_focus(WinName::TRANSCRIPT);
        s.body.goto_item(3);
        s.sync_selected();
        s.handle(Action::BlockClose);
        assert_eq!((s.selected, s.body.item_of(s.body.cursor())), (1, 1), "커서는 접힌 줄");
        s.body.goto_item(7);
        s.handle(Action::BlockPrev);
        s.handle(Action::BlockPrev);
        s.handle(Action::BlockPrev);
        assert_eq!(s.selected, 1, "답 글(5) 앞은 접힌 줄");
        s.handle(Action::BlockYank);
        assert!(s.register.text.contains("생각 글") && s.register.text.contains("중간 글"), "{:?}", s.register.text);
        // 숨김을 끄고 켜도 보이는 블록 안 커서 자리는 그대로
        s.body.goto_item(5);
        s.body.motion(crate::edit::Motion::Right, None);
        let here = |s: &UiState| (s.body.item_of(s.body.cursor()), s.body.text()[s.body.cursor()..].lines().next().unwrap_or("").to_string());
        let before = here(&s);
        assert_eq!(before, (5, " 글".to_string()));
        s.handle(Action::TranscriptToggleWork);
        assert_eq!(here(&s), before, "켜도 그 자리");
        s.handle(Action::TranscriptToggleWork);
        assert_eq!(here(&s), before, "끄면 그 자리");
        // 도는 Work 안의 커서: 숨기면 앞의 보이는 블록(둘째 질문)으로
        s.body.goto_item(8);
        s.handle(Action::TranscriptToggleWork);
        assert_eq!(s.body.item_of(s.body.cursor()), 7);
    }

    /// 숨김 동안 찾기가 Work 안에서 맞으면 그 Work만 펼쳐 보인다 (숨김을 끄고 켜면 다시 숨는다). 치는 동안 편 것은 Esc로 되돌린다
    #[test]
    fn search_reveals_only_the_hidden_work_it_matches_in() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut s = work_state();
        s.hide_work = true;
        s.vi_normal = true;
        // 앞 Work는 접혀 있었다: 찾기는 그 Work를 펴서 보인다
        let k = s.transcript.block_key(1);
        s.transcript.work.set_folded(k, true);
        let _ = screen(&mut s, 80, 40);
        s.set_focus(WinName::TRANSCRIPT);
        s.body.goto_item(0);
        let typed = |s: &mut UiState, text: &str| {
            s.search_open(false, None);
            for c in text.chars() {
                s.cmdline_key(&KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
            }
        };
        typed(&mut s, "읽기 둘");
        assert!(screen(&mut s, 80, 40).contains("읽기 둘"), "치는 동안 그 Work를 보인다");
        s.cmdline_key(&KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        let scr = screen(&mut s, 80, 40);
        assert!(!scr.contains("읽기") && !scr.contains("작업 과정 ·"), "Esc면 되돌린다\n{scr}");
        typed(&mut s, "읽기 둘");
        s.cmdline_key(&KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let scr = screen(&mut s, 80, 40);
        assert!(s.hide_work && scr.contains("읽기 하나") && scr.contains("읽기 둘") && scr.contains("중간 글"), "그 Work를 펼쳐 보인다\n{scr}");
        assert!(!scr.contains("도는 명령"), "다른 Work는 숨긴 채\n{scr}");
        assert_eq!(s.body.item_of(s.body.cursor()), 4, "커서는 그 블록");
        s.handle(crate::keymap::Action::TranscriptToggleWork);
        s.handle(crate::keymap::Action::TranscriptToggleWork);
        assert!(!screen(&mut s, 80, 40).contains("읽기"), "숨김을 다시 켜면 다시 숨는다");
    }

    /// 숨김 동안 찾기·뛰기로 편 Work는 숨김을 끄면(켜도) 원래 접힘으로 돌아온다 (그 사이 사용자가 접고 편 것은 그대로). 다른 window가 보이는
    /// 세션(든 상태)의 드러냄도 지운다
    #[test]
    fn revealed_work_goes_back_to_its_fold_when_hiding_toggles() {
        use crate::keymap::Action;
        let mut s = work_state();
        let _ = screen(&mut s, 80, 40);
        let k = s.transcript.block_key(1);
        s.transcript.work.set_folded(k, true);
        s.hide_work = true;
        s.transcript_goto(s.transcript.seqs[3]);
        assert!(!s.transcript.work.folded(k) && screen(&mut s, 80, 40).contains("중간 글"), "뛰면 그 Work를 펼쳐 보인다");
        s.handle(Action::TranscriptToggleWork);
        assert!(!s.hide_work && s.transcript.work.folded(k), "숨김을 끄면 숨기기 전처럼 접힘");
        assert!(screen(&mut s, 80, 40).contains("⋯ 작업 과정 · 도구 2"));
        // 다시 켜고 뛴 뒤 켜 둔 채 끄고 켜도 (다시 숨는다) 접힘으로
        s.handle(Action::TranscriptToggleWork);
        s.transcript_goto(s.transcript.seqs[3]);
        s.handle(Action::TranscriptToggleWork);
        s.handle(Action::TranscriptToggleWork);
        assert!(s.hide_work && s.transcript.work.folded(k) && !s.transcript.work.revealed(k));
        // 드러낸 뒤 사용자가 접고 편 것은 그대로 (펼침)
        s.transcript_goto(s.transcript.seqs[3]);
        s.focus = WinName::TRANSCRIPT;
        s.selected = 3;
        s.handle(Action::BlockClose);
        assert!(s.transcript.work.folded(k));
        s.handle(Action::BlockToggle);
        assert!(!s.transcript.work.folded(k));
        s.handle(Action::TranscriptToggleWork);
        assert!(!s.transcript.work.folded(k), "사용자가 편 것은 그대로");
        // 다른 window가 보이는 세션(든 상태)의 드러냄도 숨김을 끄고 켤 때 지운다
        let mut s = work_state();
        let mut other = work_state();
        let ko = other.transcript.block_key(1);
        other.transcript.work.set_folded(ko, true);
        other.hide_work = true;
        other.show_work_at(2);
        assert!(other.transcript.work.revealed(ko) && !other.transcript.work.folded(ko));
        s.held.insert("other".into(), Box::new(other));
        s.hide_work = true;
        s.handle(Action::TranscriptToggleWork);
        let w = &s.held["other"].transcript.work;
        assert!(!w.revealed(ko) && w.folded(ko), "든 세션의 드러냄도 지우고 접힘으로");
    }

    /// 플러그인 `porchr.transcript.current_block()`은 대화 창의 동작을 지나지 않는다: 그리기 전에 고른 블록이 자란 작업 과정에 들었어도 줄
    /// 있는 블록(숨긴 것이면 앞의 보이는 블록, 접힌 것이면 그 접힌 줄)을 준다 (porchr#62)
    #[test]
    fn current_block_is_a_shown_block() {
        let tool = |id: &str| serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": id, "title": "읽기", "status": "pending"}})).unwrap();
        for hide in [true, false] {
            let mut s = UiState::new("s".into(), CWD.into(), None);
            for b in [EventBody::UserMessageChunk(ContentChunk::text("질문", Some("u1".into()))), tool("a"), EventBody::AgentMessageChunk(ContentChunk::text("지금까지 글", Some("m1".into())))] {
                push(&mut s, b);
            }
            if hide {
                s.hide_work = true;
            } else {
                let k = s.transcript.block_key(1);
                s.transcript.work.set_folded(k, true);
            }
            let _ = screen(&mut s, 80, 30);
            s.focus = WinName::TRANSCRIPT;
            s.selected = 2;
            push(&mut s, tool("b"));
            let (seq, _, item) = s.current_block().unwrap();
            let want = if hide { 0 } else { 1 };
            assert_eq!((item, seq), (want, Some(s.transcript.seqs[want])), "숨김 {hide}");
        }
    }

    /// 도구 없는 도는 턴에서 알림만 든 작업 과정(질문 → 훅 출력 → 흐르는 답 글)의 접힌 줄은 "진행 중"이 아니다: 지금 흐르는 것은 마지막 글이다.
    /// 작업 과정 뒤에 아직 마지막 글이 없을 때만 (porchr#62)
    #[test]
    fn running_mark_only_while_no_last_text_follows() {
        let hook = EventBody::AgentOutput(porchr_proto::AgentOutput { kind: porchr_proto::AgentOutputKind::Hook, source: "s".into(), text: Some("훅 출력".into()), raw: serde_json::Value::Null, meta: None });
        let mut s = UiState::new("s".into(), CWD.into(), None);
        for b in [EventBody::UserMessageChunk(ContentChunk::text("질문", Some("u1".into()))), hook, EventBody::AgentMessageChunk(ContentChunk::text("흐르는 답", Some("m1".into())))] {
            push(&mut s, b);
        }
        assert_eq!(s.transcript.work_spans(), vec![1..2]);
        s.transcript.status.state = Some(porchr_proto::SessionState::Running);
        let k = s.transcript.block_key(1);
        s.transcript.work.set_folded(k, true);
        let scr = screen(&mut s, 80, 30);
        assert!(scr.contains("⋯ 작업 과정 · 기타 1") && !scr.contains("진행 중"), "{scr}");
        // 마지막 글이 아직 없으면(도구 뒤) 진행 중
        let tool = serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": "t1", "title": "읽기", "status": "pending"}})).unwrap();
        push(&mut s, tool);
        let scr = screen(&mut s, 80, 30);
        assert!(scr.contains("· 진행 중"), "{scr}");
    }

    /// 도는 턴에서 고른 블록(지금까지의 마지막 글)이 다음 도구로 자라는 Work에 들면: 숨김이면 그 앞의 보이는 블록, 접힘이면 그 접힌 줄로
    /// 옮긴다 (블록 단위 조작. 줄 없는 블록에 남으면 ▌가 사라지고 Enter는 보이지 않는 블록을, y는 그 블록 하나만, k는 한 칸을 건너뛴다).
    /// 나눈 다른 window의 것은 sessionwin.rs
    #[test]
    fn selected_block_follows_a_growing_work() {
        use crate::keymap::Action;
        let tool = |id: &str, title: &str| serde_json::from_value::<EventBody>(serde_json::json!({"kind": "tool_call", "payload": {"toolCallId": id, "title": title, "status": "pending"}})).unwrap();
        let start = || {
            let mut s = UiState::new("s".into(), CWD.into(), None);
            for b in [EventBody::UserMessageChunk(ContentChunk::text("질문", Some("u1".into()))), tool("a", "읽기 하나"), EventBody::AgentMessageChunk(ContentChunk::text("지금까지 글", Some("m1".into())))] {
                push(&mut s, b);
            }
            s
        };
        // 숨김: 그 앞의 보이는 블록. 그리기 전에 오는 키도 그 블록에서
        let mut s = start();
        s.hide_work = true;
        let _ = screen(&mut s, 80, 30);
        s.focus = WinName::TRANSCRIPT;
        s.selected = 2;
        assert!(!s.is_hidden(2));
        push(&mut s, tool("b", "읽기 둘"));
        s.handle(Action::BlockYank);
        assert_eq!((s.selected, s.register.text.as_str()), (0, "질문\n"), "숨긴 Work에 든 고른 블록은 앞의 보이는 블록으로");
        s.selected = 2;
        assert!(screen(&mut s, 80, 30).contains("▌ ❯ 질문"), "그릴 때도");
        // 접힘: 그 접힌 줄로. Enter는 그 Work를 펴고, y는 그 Work 블록들의 원문
        let mut s = start();
        let k = s.transcript.block_key(1);
        s.transcript.work.set_folded(k, true);
        let _ = screen(&mut s, 80, 30);
        s.focus = WinName::TRANSCRIPT;
        s.selected = 2;
        push(&mut s, tool("b", "읽기 둘"));
        s.handle(Action::BlockYank);
        assert_eq!(s.selected, 1, "접힌 Work에 덮인 고른 블록은 그 접힌 줄로");
        assert!(s.register.text.contains("읽기 하나") && s.register.text.contains("지금까지 글"), "{:?}", s.register.text);
        s.handle(Action::BlockToggle);
        assert!(!s.transcript.work.folded(k), "Enter는 접힌 Work를 편다");
    }

    /// 플러그인 `transcript.jump`·세션 찾기 결과로 접힌·숨긴 Work 안 블록에 가면 그 Work를 보인다
    #[test]
    fn jumping_into_a_work_shows_it() {
        let mut s = work_state();
        let _ = screen(&mut s, 80, 40);
        let k = s.transcript.block_key(1);
        s.transcript.work.set_folded(k, true);
        let seq = s.transcript.seqs[4];
        s.transcript_goto(seq);
        assert!(screen(&mut s, 80, 40).contains("읽기 둘") && s.selected == 4, "접힌 Work를 편다");
        s.hide_work = true;
        let seq = s.transcript.seqs[8];
        s.transcript_goto(seq);
        let scr = screen(&mut s, 80, 40);
        assert!(scr.contains("도는 명령") && !scr.contains("읽기 둘"), "숨김 동안은 그 Work만\n{scr}");
    }

    #[test]
    fn painting_keeps_the_line_style() {
        // 찾기·visual·복사 칠하기가 닿은 줄도 사용자 글 바탕·턴 끝 줄 색을 지킨다
        let bg = Style::new().bg(Color::Indexed(237));
        let l = paint(Line::from("ab").style(bg), (0, 1), Style::new().bg(Color::Yellow));
        assert_eq!(l.style, bg);
        assert_eq!(l.spans[0].style.bg, Some(Color::Yellow));
    }

    /// 사용자 글은 `❯ 글`이 줄 끝까지 바탕 (porchr-ui#8, terminal 테마는 Claude Code 값), 칠한 칸은 본문 글이 아니다.
    /// 턴 끝 줄은 흐린 회색 (줄의 스타일을 대화 창이 그대로 그린다)
    #[test]
    fn user_prompt_fills_the_row_and_turn_end_is_dim() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut s = UiState::new("s".into(), CWD.into(), None);
        s.transcript.items = crate::tracked::TrackedVec::from(vec![
            Item::User { text: "첫 줄\n둘째 줄".into(), message_id: None, images: vec![] },
            Item::TurnEnd { stop_reason: "end_turn".into(), is_error: false, errors: vec![], collapsed: true, took_ms: Some(3_000), at_ms: Some(1_763_400_000_000) },
        ]);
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
        // 턴 끝 줄 (엔진의 최소 줄도 이름표 TurnEnd: terminal 테마의 흐린 회색. 기본 모양은 code_transcript_tests.rs)
        let end = row_of("턴 끝 (end_turn) · 3초");
        let x = (0..60u16).find(|&x| buf.cell((x, end)).unwrap().symbol() == "턴").unwrap();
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
        s.transcript.items = crate::tracked::TrackedVec::from(vec![
            out(K::Hook, "system/hook_response", Some("오늘의 할 일: 시험\n둘째 줄")),
            out(K::Interrupted, "user/text", Some("[Request interrupted by user]")),
            out(K::Stderr, "stderr", Some("Warning: 무엇")),
            out(K::Unlisted, "system/compact_boundary", None),
            out(K::Unlisted, "system/api_retry", None),
            out(K::UnsupportedRequest, "control_request/hook_callback", Some("hook_callback")),
            Item::TurnEnd { stop_reason: "cancelled".into(), is_error: false, errors: vec!["[ede_diagnostic] 무엇".into()], collapsed: true, took_ms: None, at_ms: None },
        ]);
        s.transcript.seqs = (1..=7).collect();
        s.transcript.last_seq = 7;
        let scr = screen(&mut s, 100, 30);
        for want in [
            // 에이전트가 낸 줄의 이름표는 원래 종류(type/subtype) 그대로, porchr가 붙인 말만 번역
            "· system/hook_response · SessionStart:startup  오늘의 할 일: 시험",
            "· user/text  [Request interrupted by user]",
            "· 표준 에러  Warning: 무엇",
            "· system/compact_boundary",
            "· system/api_retry",
            "· control_request/hook_callback  porchr가 오류로 답했다",
            "턴 끝 (cancelled) · 오류 1",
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

    /// 창 이동은 화면 위 자리로 (layout.rs): 아주 낮은 화면에서 답 창이 0줄이어도 건너뛰지 않는다 (기하는 자르지 않는다).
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
        // 트리가 열린 낮은 화면의 창 이동은 화면 플러그인 시험 (code_tree_tests.rs)
    }

    /// 아주 낮고 좁은 화면에서도 버퍼 밖을 그리지 않는다 (고정 크기·입력창 3줄이 화면보다 크면 자리를 화면 안으로 자른다)
    #[test]
    fn tiny_screens_do_not_draw_outside() {
        for name in ["multiturn", "permission"] {
            for focus in [WinName::INPUT, WinName::TRANSCRIPT, WinName::PERMISSION] {
                for (w, h) in [(1u16, 1u16), (20, 2), (80, 3), (80, 4), (120, 5), (131, 6), (80, 7), (101, 8), (30, 1)] {
                    let mut s = state_with(name, name == "permission");
                    s.focus = if s.usable(focus) == focus { focus } else { WinName::INPUT };
                    s.input.insert_str(&"줄\n".repeat(40));
                    screen(&mut s, w, h);
                    screen(&mut s, w, h);
                    // 대화 칸이 0줄로 잘려도 글 폭은 가운데 칸 폭
                    assert_eq!(s.body_view().width, (w as usize).saturating_sub(2).max(4), "{name} {w}x{h}");
                }
            }
        }
    }

    #[test]
    fn selected_block_is_visible_when_scrolled() {
        let mut s = state_with("permission", false);
        s.handle(crate::keymap::Action::FocusNext);
        s.handle(crate::keymap::Action::BlockFirst);
        let scr = screen(&mut s, 80, 12);
        assert!(scr.contains("▌ ❯ target.txt"), "첫 블록이 보여야 한다\n{scr}");
    }

    /// 입력창 제목: 화면 플러그인이 제목을 정하지 않으면 엔진의 최소 제목 ` 입력 ` (모드·누르는 중인 키는 porchr-code statusline,
    /// code_statusline_tests.rs). 테두리는 엔진 기본 한 줄
    #[test]
    fn engine_input_title_is_minimal_without_screen_plugins() {
        let mut s = UiState::new("s".into(), "/".into(), None);
        s.mode_label = Some("NORMAL".into());
        s.showcmd = Some("d2".into());
        let out = screen(&mut s, 60, 16);
        assert!(out.lines().any(|l| l.starts_with("┌ 입력 ─")), "{out}");
        assert!(!out.contains("NORMAL") && !out.contains("d2"), "{out}");
    }

    #[test]
    fn transcript_padding_top_moves_only_transcript() {
        // porchr-ui#1 `porchr.opt.transcript_padding_top`: 대화 창만 위에서 내린다 (트리는 그대로 위 끝까지: code_tree_tests.rs)
        porchr_client::lang::pin(porchr_proto::Lang::Ko);
        let (w, h) = (160u16, 24u16);
        let mut s = state_with("multiturn", false);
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
        let (tw, bw) = (0usize, 0usize);
        let mid = |l: &str| cols(l, tw, w as usize - bw);
        assert_eq!(s.transcript_pad_top, 1, "기본 1 (2026-11-14)");
        s.transcript_pad_top = 0;
        let base = screen(&mut s, w, h);
        let base_h = s.body_view().height;
        let base: Vec<&str> = base.lines().collect();
        assert!(!mid(base[0]).trim().is_empty(), "여백 0: 대화 창 첫 줄이 화면 맨 위\n{}", base.join("\n"));
        s.transcript_pad_top = 1;
        let scr = screen(&mut s, w, h);
        let lines: Vec<&str> = scr.lines().collect();
        assert!(mid(lines[0]).trim().is_empty(), "여백 1: 가운데 칸 맨 위 줄은 빈 줄\n{scr}");
        assert_eq!(mid(lines[1]), mid(base[0]), "대화 창 첫 줄이 한 줄 내려온다\n{scr}");
        assert_eq!(s.body_view().height, base_h - 1, "스크롤 계산(본문 높이)도 여백 뺀 높이");
        assert_eq!(lines[h as usize - 5..], base[h as usize - 5..], "입력창·머리줄·안내 줄은 그대로\n{scr}");
        // 알림 창이 대화 창과 같이 내려오는 것은 화면 묶음 porchr-code notify (code_notify_tests.rs)
        // 범위 끝 3, 낮은 화면: 대화 창에 3줄은 남기고 여백을 줄인다
        s.transcript_pad_top = 3;
        screen(&mut s, w, h);
        assert_eq!(s.body_view().height, base_h - 3);
        s.transcript_pad_top = 0;
        screen(&mut s, w, 10);
        let low_h = s.body_view().height;
        assert!((5..7).contains(&low_h), "낮은 화면의 여백 0 본문 높이 {low_h} (바닥 줄은 화면 플러그인 것이라 없다)");
        s.transcript_pad_top = 3;
        screen(&mut s, w, 10);
        // 대화 창 3줄과 에이전트 줄 자리 1줄을 늘 남긴다: 턴이 시작해 에이전트 줄이 생겨도 여백이 흔들리지 않는다
        assert_eq!(s.body_view().height, 4, "여백은 대화 창 3줄 + 에이전트 줄 자리를 남길 만큼만");
        s.transcript_pad_top = 0;
        screen(&mut s, w, 6);
        let tiny_h = s.body_view().height;
        s.transcript_pad_top = 3;
        screen(&mut s, w, 6);
        assert_eq!(s.body_view().height, tiny_h, "대화 창이 3줄도 안 되면 여백 없음");
    }

    /// 플러그인 `porchr.transcript.jump`·`peek` 뒤 입력창으로 가서 써도 대화 창이 그 메시지에 남는다
    #[test]
    fn transcript_jump_or_peek_keeps_the_view_while_typing() {
        use crate::keymap::Action;
        let mut s = state_with("multiturn", false);
        let seq = s.transcript.seqs[0];
        // 낮은 화면: 대화가 넘쳐서 맨 아래(둘째 턴)만 보인다
        let first = "❯ 암호는 '바나나'야";
        assert!(!screen(&mut s, 140, 12).contains(first));
        // p로 미리 보고 입력창으로 가서 써도 그 블록이 그대로 보인다 (막대도)
        s.transcript_peek(seq);
        assert!(screen(&mut s, 140, 12).contains(&format!("▌ {first}")));
        s.set_focus(WinName::INPUT);
        s.input.insert_str("미리 보며 쓰는 중");
        let scr = screen(&mut s, 140, 12);
        assert!(scr.contains(&format!("▌ {first}")) && scr.contains("미리 보며 쓰는 중"), "입력창으로 가도 미리 본 블록에 남는다\n{scr}");
        // 대화 창에 들어가면 그 블록으로 (미리 보기는 끝)
        s.set_focus(WinName::TRANSCRIPT);
        assert_eq!((s.selected, s.peek), (0, None));
        // Enter로 원래 메시지에 간 뒤 입력창으로 가도 그 자리를 지킨다
        s.set_focus(WinName::INPUT);
        screen(&mut s, 140, 24);
        s.transcript_goto(seq);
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
        s.setup_show(info.clone(), true, false);
        let scr = screen(&mut s, 100, 34);
        assert!(scr.contains("┌ 처음 실행 · 권한 모드 "), "{scr}");
        assert!(scr.contains("claude를 어떤 권한 모드로 띄울까") && scr.contains("--permission-mode로 넘긴다"), "{scr}");
        let mut other = state_with("multiturn", false);
        other.setup_show(AgentSetup { agent: "codex".into(), ..info.clone() }, true, false);
        let codex = screen(&mut other, 100, 34);
        assert!(codex.contains("codex를 어떤 권한 모드로 띄울까") && !codex.contains("--permission-mode"), "그 인자가 없는 CLI\n{codex}");
        let at = |t: &str| scr.lines().position(|l| l.contains(t)).unwrap_or_else(|| panic!("{t} 없음\n{scr}"));
        assert!(at("1. manual  묻는다") < at("2. auto  따져 본다") && at("2. auto") < at("3. bypass  묻지 않는다"), "manual → auto → bypass\n{scr}");
        assert!(at("3. bypass") < at("WARNING: Claude Code") && at("WARNING") < at("sandboxed container/VM"), "bypass 아래에 경고 원문\n{scr}");
        assert!(scr.contains("Claude Code 2.1.319 bypass 경고 창에서 그대로 옮겼다"), "{scr}");
        // (뒤 대화 창의 사용자 글 머리표 ❯는 빼고 본다)
        let choices: Vec<&str> = scr.lines().filter(|l| l.contains(". manual") || l.contains(". auto") || l.contains(". bypass")).collect();
        assert!(choices.len() == 3 && !choices.iter().any(|l| l.contains('❯')), "처음에는 고른 줄이 없다\n{scr}");
        assert!(scr.contains("나중에 바꾸기: porchr setup"), "키가 없으면 CLI만 (내장 키맵)\n{scr}");
        assert!(scr.contains("↑↓·1~3 고르기 · Enter 정하기 · Esc 다음에 다시"), "답이 없으면 Esc는 다음에 켤 때 다시 묻는다\n{scr}");
        let scr = screen(&mut s, 100, 8);
        assert!(scr.contains("창이 작아서") && scr.contains("Esc 다음에 다시"), "작아도 Esc가 하는 일은 같다\n{scr}");
        screen(&mut s, 100, 34);
        s.setup.key(&KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
        let scr = screen(&mut s, 100, 34);
        assert!(scr.contains("❯ 2. auto"), "{scr}");
        info.answer = Some("auto".into());
        info.config_value = Some("plan".into());
        info.needs_choice = false;
        s.setup_show(info, false, true);
        let scr = screen(&mut s, 100, 34);
        assert!(scr.contains("2. auto (지금)"), "지금 답\n{scr}");
        assert!(scr.contains("설정 파일 값(plan)이 이긴다"), "설정 파일이 이기면 맨 위에\n{scr}");
        assert!(scr.contains("Esc 바꾸지 않고 닫기") && !scr.contains("다음에 다시"), "답이 있으면 Esc는 그대로 닫기만 (다시 묻지 않는다)\n{scr}");
        let scr = screen(&mut s, 60, 12);
        assert!(scr.contains("Esc 바꾸지 않고 닫기"), "낮은 화면에서도 바닥 안내는 남는다\n{scr}");
        // 다 보이지 않으면 고르지 못하게. 덜 중요한 줄(안내 글·빈 줄·나중에 바꾸기)부터 뺀다
        let need_full = {
            let scr = screen(&mut s, 100, 40);
            assert!(!s.setup.too_small && scr.contains("porchr가 띄우는 claude"), "{scr}");
            scr.lines().filter(|l| l.contains('│')).count()
        };
        let scr = screen(&mut s, 100, need_full as u16 - 1);
        assert!(!s.setup.too_small, "조금 낮으면 안내 글을 빼고 다 보인다\n{scr}");
        assert!(!scr.contains("porchr가 띄우는 claude") && scr.contains("3. bypass") && scr.contains("sandboxed container/VM") && scr.contains("Esc 바꾸지 않고 닫기"), "{scr}");
        let scr = screen(&mut s, 100, 8);
        assert!(s.setup.too_small, "셋과 경고가 다 들어가지 않으면\n{scr}");
        assert!(scr.contains("창이 작아서") && scr.contains("Esc 바꾸지 않고 닫기"), "까닭과 Esc 안내\n{scr}");
        s.setup.key(&KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE));
        assert_eq!(s.setup.key(&KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), crate::setup::KeyOut::Ignored, "잘린 bypass를 고르지 못한다");
        s.setup.info.as_mut().unwrap().errors = vec!["답 파일을 읽지 못했다".into()];
        let scr = screen(&mut s, 100, 40);
        assert!(scr.contains("답 파일을 읽지 못했다"), "읽지 못한 것을 보인다\n{scr}");
    }
    /// 한 줄로 자르기: 폭 안에서 끝에 …, 글자 모음(결합 부호·ZWJ 그림 글자)은 쪼개지 않는다, 긴 줄도 폭만큼만 센다
    #[test]
    fn truncate_keeps_clusters_and_width() {
        assert_eq!(truncate("짧은 글", 20), "짧은 글");
        assert_eq!(truncate("가나\n다", 20), "가나 다", "줄바꿈은 빈칸으로");
        let cut = truncate(&"가나다라".repeat(500), 11);
        assert_eq!((cut.as_str(), str_width(&cut)), ("가나다라가…", 11));
        let family = "👨\u{200d}👩\u{200d}👧";
        let cut = truncate(&format!("ab{family}{family}cd"), 5);
        assert_eq!(cut, format!("ab{family}…"), "모음을 쪼개지 않는다");
        let e = "e\u{301}";
        assert_eq!(truncate(&format!("{e}{e}{e}{e}"), 3), format!("{e}{e}…"));
    }
}
