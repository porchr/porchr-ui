//! Lua 패널의 버퍼·창 저장소 (플러그인 API 3). 플러그인의 Lua가 바로 바꾸고(`porchr.buf`·`porchr.win`,
//! panel_api.rs) 엔진이 그릴 때 읽는다. UI 상태(`UiState`)를 바꾸는 일만 "쌓고 꺼내기"로 하고, 저장소는 Lua 호출 안에서
//! 바로 바뀌어서 `line_count` 등을 바로 읽어도 맞다. 저장소는 플러그인 호스트가 갖고 `UiState`는 같은 것을 가리키기만 해서 세션을
//! 바꿔도 남는다.
//!
//! 줄 번호는 모두 0부터다 (`porchr.buf.set_lines`의 `start`·`stop`은 nvim과 같고, 창 커서 줄도 같은 번호를 쓴다:
//! `porchr.buf.get_data(b, porchr.win.get_cursor(w))`).

use crate::input::TextInput;
use crate::wins::{WinName, WinView};
use mlua::RegistryKey;
use ratatui::style::Style;
use std::collections::BTreeMap;

/// 줄 조각: 글과 이름표(`"TreeFolder"`) 또는 꾸밈 (`{ fg = "#89b4fa", bold = true }`). 이름표는 그릴 때 테마로 푼다
/// (엔진·테마·`porchr.hl.set` 이름표, 모르는 이름은 꾸밈 없이). 더 붙일 것: `click`(버튼), `anim`(도는 글), `link`(OSC 8)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chunk {
    pub text: String,
    pub hl: Option<String>,
    pub style: Style,
    /// 누르면 부르는 것 (`click = "동작 이름" | fn`)
    pub click: Option<Click>,
    /// 도는 글 (`anim = { frames = {…}, ms = 120 }`): 엔진이 시각으로 칸을 고르고, 화면에 있는 동안만 깨어난다. 글 대신 그린다
    pub anim: Option<Anim>,
    /// 하이퍼링크 (`link = "https://…"`, http(s)만): 대화 창 링크와 같은 OSC 8
    pub link: Option<String>,
}

/// 버튼이 부르는 것: 동작 이름(등록한 Lua 동작이나 엔진 동작, 누를 때 푼다) 또는 Lua 함수(`fn(ev)`)
#[derive(Debug, Clone)]
pub enum Click {
    Action(String),
    Lua(std::rc::Rc<RegistryKey>),
}

impl PartialEq for Click {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Click::Action(a), Click::Action(b)) => a == b,
            (Click::Lua(a), Click::Lua(b)) => std::rc::Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Anim {
    pub frames: Vec<String>,
    pub ms: u64,
}

impl Anim {
    /// 지금 칸 (모든 도는 글이 같은 시각으로 돈다: 엔진의 도는 아이콘과 같은 시작)
    pub fn frame(&self) -> &str {
        let i = crate::icons::tick(self.ms) % self.frames.len().max(1);
        self.frames.get(i).map(String::as_str).unwrap_or("")
    }
}

impl Chunk {
    pub fn plain(text: impl Into<String>) -> Chunk {
        Chunk { text: text.into(), ..Default::default() }
    }
}

/// 마지막 그림에서 Lua 창의 화면 줄 하나 (마우스 누르기로 줄·조각을 찾는다): 창, 화면 줄, 버퍼 줄, 조각마다 (시작 칸, 끝 칸, 조각 번호)
#[derive(Debug, Clone, PartialEq)]
pub struct ClickRow {
    pub win: WinName,
    pub y: u16,
    /// 글 칸의 왼쪽 끝 (누른 칸의 `col`은 여기부터)
    pub x: u16,
    pub line: usize,
    pub chunks: Vec<(u16, u16, usize)>,
}

/// 버퍼의 줄 하나: 조각들과 플러그인이 붙인 값(`data`: 아무 Lua 값, 엔진은 들고만 있다)
#[derive(Default)]
pub struct PLine {
    pub chunks: Vec<Chunk>,
    pub data: Option<RegistryKey>,
    /// 줄 끝까지 칠하는 꾸밈 (`line_hl = "이름표"`, 세션 트리의 지금 세션 줄 바탕처럼 포커스와 상관없이 보일 줄). 조각의 꾸밈이 그 위에,
    /// 창의 커서 줄(`cursorline`)이 그 위에 덮인다: 커서 줄 이름표가 바탕을 정하면 커서 줄 바탕이 이긴다
    pub line_hl: Option<String>,
}

impl PLine {
    pub fn text(&self) -> String {
        self.chunks.iter().map(|c| c.text.as_str()).collect()
    }
}

pub struct Buf {
    pub lines: Vec<PLine>,
    /// 만든 플러그인 (읽는 동안만 안다: 그 플러그인이 고장 나면 같이 지운다)
    owner: Option<usize>,
}

/// 창 커서: 엔진이 줄 커서를 갖고 `win.cursor_*` 동작이 옮긴다 / 플러그인이 갖는다(`set_cursor`·`reveal`) / 없다
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorMode {
    Engine,
    Plugin,
    None,
}

/// 테두리: 없음, 한 줄, 둥근, 굵은, 여덟 글자 (nvim 차례: 왼쪽 위·위·오른쪽 위·오른쪽·오른쪽 아래·아래·왼쪽 아래·왼쪽)
#[derive(Debug, Clone, PartialEq)]
pub enum Border {
    None,
    Single,
    Rounded,
    Thick,
    Custom([&'static str; 8]),
}

/// 떠 있는 창의 폭·높이: 칸 수, 화면(기준 창)의 %, 줄 수(높이만)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dim {
    Cells(u16),
    Pct(u16),
    Content,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    NW,
    NE,
    SW,
    SE,
    Center,
    /// 가운데 위쪽: 가로는 가운데, 세로는 남는 칸의 1/3 (엔진의 고르기·확인·이름 창과 같은 자리)
    Upper,
}

/// 떠 있는 창의 자리 기준: 화면, 터미널 커서, 이름 붙은 창
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Relative {
    Screen,
    Cursor,
    Win(WinName),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Float {
    pub relative: Relative,
    pub row: i32,
    pub col: i32,
    pub width: Dim,
    pub height: Dim,
    /// 높이 `"content"`의 상한
    pub max_height: Option<u16>,
    pub anchor: Anchor,
    /// 클수록 위 (같으면 늦게 연 것이 위)
    pub zindex: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitlePos {
    Left,
    Center,
    Right,
}

/// 창 설정 (`porchr.win.open`·`set_config`의 칸). 테두리·제목·여백·이름표 바꾸기는 모든 창의 설정이다
#[derive(Debug, Clone)]
pub struct WinCfg {
    /// None이면 붙은 창 (자리는 배치가 정한다)
    pub float: Option<Float>,
    pub border: Border,
    pub title: Vec<Chunk>,
    pub title_pos: TitlePos,
    pub footer: Vec<Chunk>,
    pub footer_pos: TitlePos,
    /// 위 오른쪽 아래 왼쪽
    pub padding: [u16; 4],
    /// 이 창 안에서 이름표 바꾸기 (nvim winhighlight): (원래 이름, 쓸 이름)
    pub winhl: Vec<(String, String)>,
    pub cursor: CursorMode,
    /// 커서 줄을 `CursorLine`으로 칠한다 (줄 끝까지)
    pub cursorline: bool,
    pub wrap: bool,
    pub scrolloff: u16,
    pub focusable: bool,
    /// 포커스가 있으면 이 창 키맵·글 받는 줄 밖의 키를 삼킨다 (고르기 창)
    pub modal: bool,
    /// Tab 차례 (작은 것 먼저, None이면 Tab이 들르지 않는다)
    pub tab: Option<u16>,
    /// 이 창의 키맵을 숫자 접두·자모 바꾸기·연산자보다 먼저 본다 (modal처럼). 묶지 않은 키는 삼키지 않고 보통 차례로 간다 (답 창)
    pub keys_first: bool,
    /// 배치의 `"content"`가 셀 글 줄 수 (없으면 버퍼 줄 수 + 글 받는 줄). 보이는 만큼만 줄을 채우는 창이 다 보이면 몇 줄인지 알린다 (답 창의 본문 넘기기)
    pub content_height: Option<u16>,
    /// 붙은 창이 모든 탭에 보인다 (buffer 줄처럼 탭과 상관없는 줄). 아니면 붙은 창은 연 탭에 속한다 (porchr#46)
    pub all_tabs: bool,
}

impl Default for WinCfg {
    fn default() -> Self {
        WinCfg {
            float: None,
            border: Border::None,
            title: vec![],
            title_pos: TitlePos::Left,
            footer: vec![],
            footer_pos: TitlePos::Left,
            padding: [0; 4],
            winhl: vec![],
            cursor: CursorMode::Engine,
            cursorline: false,
            wrap: false,
            scrolloff: 0,
            focusable: true,
            modal: false,
            tab: None,
            keys_first: false,
            content_height: None,
            all_tabs: false,
        }
    }
}

impl WinCfg {
    /// 테두리 두께 (한쪽)
    pub fn border_cells(&self) -> u16 {
        if self.border == Border::None {
            0
        } else {
            1
        }
    }

    /// 틀 안 (테두리·여백을 뺀 자리). 모자라면 0칸
    pub fn inside(&self, r: ratatui::layout::Rect) -> ratatui::layout::Rect {
        // 자리가 없으면 (배치에 없다·숨었다) 0칸. 높이만 0인 자리(낮은 화면의 대화 창)는 자리 줄을 남긴다
        if r == ratatui::layout::Rect::default() {
            return r;
        }
        let b = self.border_cells();
        let x = r.x.saturating_add(b + self.padding[3]);
        let y = r.y.saturating_add(b + self.padding[0]);
        ratatui::layout::Rect::new(x, y, r.width.saturating_sub(self.frame_h()), r.height.saturating_sub(self.frame_v()))
    }

    /// 글 칸 밖의 세로 칸 (테두리 + 위·아래 여백)
    pub fn frame_v(&self) -> u16 {
        (2 * self.border_cells()).saturating_add(self.padding[0]).saturating_add(self.padding[2])
    }

    /// 글 칸 밖의 가로 칸 (테두리 + 오른쪽·왼쪽 여백)
    pub fn frame_h(&self) -> u16 {
        (2 * self.border_cells()).saturating_add(self.padding[1]).saturating_add(self.padding[3])
    }
}

/// 글 받는 줄 (거르기·이름·글 칸을 하나로). 키는 엔진이 받는다: 글자(한글 조합 그대로), 지우기, 커서, 붙여넣기
pub struct Prompt {
    pub input: TextInput,
    pub prefix: Vec<Chunk>,
    /// 창의 아래 줄이면 true (기본은 위 줄)
    pub bottom: bool,
    /// 버퍼의 이 줄 앞에 (`row = n`, n ≥ 1: 위 n줄 아래. 답 창의 글 받는 칸). None이면 `bottom`대로 위·아래 줄
    pub line: Option<usize>,
    /// Alt·Shift+Enter·Ctrl+J로 줄바꿈, ↑↓는 글 줄 사이. 글 칸 폭으로 감고 커서가 보이게 넘긴다
    pub multiline: bool,
    /// 줄바꿈 키는 받지 않고 글 칸 폭으로 감기만 한다 (`multiline`이면 늘 감는다)
    pub wrap: bool,
    /// 여러 줄이면 첫 글 줄 다음 줄들의 이름표 (보드 더하기 창의 자세히처럼 "첫 줄 = 제목, 다음 줄 = 본문")
    pub body_hl: Option<String>,
    /// 한 줄 글 받는 줄이 넘쳐 앞을 자르면 그 자리에 `…` (세션 찾기 창처럼 "앞이 더 있다"를 보인다)
    pub ellipsis: bool,
    pub on_change: Option<RegistryKey>,
    pub on_submit: Option<RegistryKey>,
    /// 붙여 넣은 글을 넣기 전에 다듬는다 `fn(글) → 글|nil` (터미널에서 복사한 경로·세션 id의 끝 줄바꿈 떼기 등).
    /// nil이면 그대로. 한 줄 글 받는 줄은 그 뒤에도 줄바꿈을 빈칸으로
    pub on_paste: Option<RegistryKey>,
}

impl Prompt {
    /// 머리 조각의 폭
    pub fn prefix_width(&self) -> usize {
        self.prefix.iter().map(|c| crate::wrap::str_width(&c.text)).sum()
    }

    /// 여러 줄 글 받는 줄의 화면 줄과 커서 (화면 줄, 칸): 글 칸 폭 `width`에서 머리 폭을 뺀 폭으로 감는다 (입력창과 같은 감기)
    pub fn layout(&self, width: usize) -> (Vec<String>, (usize, usize)) {
        self.input.layout(width.saturating_sub(self.prefix_width()).max(2))
    }

    /// 첫 글 줄이 화면 몇 줄인가 (그 아래가 `body_hl`)
    pub fn head_rows(&self, width: usize) -> usize {
        let mut t = TextInput::default();
        t.set_text(self.input.text().split('\n').next().unwrap_or(""));
        t.layout(width.saturating_sub(self.prefix_width()).max(2)).0.len().max(1)
    }

    /// 감아서 그리나 (여러 줄이거나 `wrap`)
    pub fn wraps(&self) -> bool {
        self.multiline || self.wrap
    }

    /// 원하는 줄 수: 한 줄이면 1, 여러 줄·감기면 감은 줄 수
    pub fn want_rows(&self, width: usize) -> usize {
        if self.wraps() {
            self.layout(width).0.len().max(1)
        } else {
            1
        }
    }

    /// 창 안에서 차지하는 줄 수. 여러 줄이면 감은 줄 수, 창에 다른 줄이 있으면 창 높이의 반까지 (`alone`: 글 받는 줄만 있는 창이면
    /// 창 높이까지)
    pub fn rows(&self, inner_h: u16, inner_w: u16, alone: bool) -> u16 {
        if inner_h == 0 {
            return 0;
        }
        let cap = if alone { inner_h } else { (inner_h / 2).max(1) };
        (self.want_rows(inner_w as usize).min(u16::MAX as usize) as u16).clamp(1, cap)
    }
}

pub struct PWin {
    pub id: u32,
    pub name: WinName,
    pub buf: u32,
    pub cfg: WinCfg,
    /// 커서 줄 (0부터)
    pub cursor: usize,
    pub hidden: bool,
    pub prompt: Option<Prompt>,
    /// 마지막으로 푼 글 칸의 크기와 맨 위 줄 (`porchr.win.get_view`)
    pub view: WinView,
    /// 마지막으로 배치를 풀었을 때 화면 자리 (틀까지)와 틀 안 (테두리·여백 안). 자리가 없으면 0칸 (`porchr.win.get_view`의 `rect`·`inner`,
    /// 다른 창 옆에 떠 있는 창을 놓을 때)
    pub rect: ratatui::layout::Rect,
    pub inner: ratatui::layout::Rect,
    /// 플러그인이 놓은 터미널 커서 (글 칸 안의 줄, 칸)
    pub term_cursor: Option<(u16, u16)>,
    /// 마지막으로 배치를 풀었을 때 화면에 자리가 있었나 (None: 아직 풀지 않았다). 자리가 없는 창은 포커스를 받지 않는다
    pub placed: Option<bool>,
    /// 마지막으로 배치를 풀었을 때 떠 있는 창이었나 (`float` 설정이거나 배치의 `float_if`, `porchr.win.get_view`)
    pub floating: bool,
    /// `relative = "cursor"` 떠 있는 창의 기준 자리: 처음 놓을 때의 터미널 커서로 정해 두고 움직이지 않는다
    pub cursor_anchor: Option<(u16, u16)>,
    /// 창을 누르면 (`on_click = fn(ev)`, 누른 조각에 `click`이 없을 때)
    pub on_click: Option<std::rc::Rc<RegistryKey>>,
    /// 연 플러그인 (읽는 동안만 안다)
    owner: Option<usize>,
}

impl PWin {
    /// 연 탭에 속하는 창: 붙은 창 (떠 있지 않다) 가운데 `all_tabs`가 아닌 것 (porchr#46)
    pub fn tab_bound(&self) -> bool {
        self.cfg.float.is_none() && !self.cfg.all_tabs
    }
}

/// 엔진 창(입력창 `input`·대화 창 `transcript`)의 틀 (`porchr.win.set_config("input"|"transcript", …)`).
/// 글은 엔진이 채우고 플러그인은 틀(테두리·제목·바닥 글·여백·이름표 바꾸기)만 정한다
#[derive(Debug, Clone)]
pub struct EngineFrame {
    pub cfg: WinCfg,
    /// 제목을 플러그인이 정했나 (아니면 엔진의 기본 제목: 입력창 ` 입력 `)
    pub title: bool,
    /// 엔진이 쓰지 않는 마우스 단추(오른쪽·가운데)로 누르면 (`on_click = fn(ev)`, mouse.rs)
    pub on_click: Option<std::rc::Rc<RegistryKey>>,
}

impl EngineFrame {
    /// 엔진 기본 틀: 입력창은 한 줄 테두리, 대화 창은 틀 없음 (위 여백은 배치의 `pad_top`)
    pub fn default_for(n: WinName) -> Self {
        let border = if n == WinName::INPUT { Border::Single } else { Border::None };
        EngineFrame { cfg: WinCfg { border, ..WinCfg::default() }, title: false, on_click: None }
    }
}

#[derive(Default)]
pub struct Panels {
    bufs: BTreeMap<u32, Buf>,
    next_buf: u32,
    /// 열린 창 (연 차례: 같은 z 차례면 늦게 연 것이 위)
    wins: Vec<PWin>,
    next_win: u32,
    /// 다른 탭에 속한 붙은 창 (탭 번호마다, porchr#46): 그 탭으로 가면 되살린다. 이름으로도 번호로도 찾지 못한다
    stashed: BTreeMap<u32, Vec<PWin>>,
    /// 지금 읽는 플러그인 (차례 번호)
    pub loading: Option<usize>,
    /// 배치 함수 (`porchr.layout.set`, 마지막으로 부른 것이 이긴다)
    pub layout_fn: Option<RegistryKey>,
    /// 배치 함수가 마지막으로 돌려준 나무 (None이면 엔진의 내장 기본 배치). 함수는 화면 크기가 바뀔 때, 창이 열리고 닫히고
    /// 숨을 때, `porchr.layout.refresh()` 때만 부르고, 나무를 크기로 푸는 것은 고리마다 한다
    pub tree: Option<crate::layout::Node>,
    /// 그 나무를 받은 화면 크기
    pub tree_screen: Option<(u16, u16)>,
    /// 배치 함수를 다시 부를 때다
    pub layout_dirty: bool,
    /// 배치 함수를 정한 플러그인, 지금 읽는 플러그인이 바꾸기 전의 것 (그 플러그인이 고장 나면 되살린다)
    layout_owner: Option<usize>,
    layout_prev: Option<(Option<RegistryKey>, Option<usize>)>,
    /// 플러그인이 정한 엔진 창의 틀 (없으면 엔진 기본)
    engine: BTreeMap<WinName, EngineFrame>,
    /// 엔진 창(입력창·대화 창)의 마지막 화면 자리와 틀 안 (`porchr.win.get_view("transcript")`). 없으면 0칸
    pub engine_rects: BTreeMap<WinName, (ratatui::layout::Rect, ratatui::layout::Rect)>,
    /// 엔진 창 틀을 마지막으로 정한 플러그인, 지금 읽는 플러그인이 바꾸기 전의 것 (그 플러그인이 고장 나면 되살린다)
    engine_owner: BTreeMap<WinName, Option<usize>>,
    engine_prev: BTreeMap<WinName, (Option<EngineFrame>, Option<usize>)>,
}

impl Panels {
    pub fn buf_create(&mut self) -> u32 {
        self.next_buf += 1;
        self.bufs.insert(self.next_buf, Buf { lines: vec![], owner: self.loading });
        self.next_buf
    }

    pub fn buf(&self, id: u32) -> Option<&Buf> {
        self.bufs.get(&id)
    }

    pub fn buf_delete(&mut self, id: u32) -> bool {
        self.bufs.remove(&id).is_some()
    }

    /// 줄 바꾸기 (nvim `nvim_buf_set_lines`): `[start, stop)`을 `lines`로. 음수는 끝에서 (-1 = 마지막 줄 뒤). 범위를 벗어나면 오류
    pub fn set_lines(&mut self, id: u32, start: i64, stop: i64, lines: Vec<PLine>) -> Result<(), String> {
        let b = self.bufs.get_mut(&id).ok_or_else(|| no_buf(id))?;
        let (s, e) = span(b.lines.len(), start, stop)?;
        b.lines.splice(s..e, lines);
        Ok(())
    }

    /// `[start, stop)`의 줄 글
    pub fn get_lines(&self, id: u32, start: i64, stop: i64) -> Result<Vec<String>, String> {
        let b = self.bufs.get(&id).ok_or_else(|| no_buf(id))?;
        let (s, e) = span(b.lines.len(), start, stop)?;
        Ok(b.lines[s..e].iter().map(PLine::text).collect())
    }
}

impl Panels {
    /// 창을 연다. 이름은 하나뿐이어야 하고 엔진·내장 부품 창 이름은 쓸 수 없다
    pub fn win_open(&mut self, name: &str, buf: u32, cfg: WinCfg, prompt: Option<Prompt>) -> Result<u32, String> {
        if name.is_empty() {
            return Err(t!("panel.win_needs_name").into_owned());
        }
        let n = WinName::intern(name);
        if n.is_builtin() {
            return Err(t!("panel.win_builtin_name", name = name).into_owned());
        }
        if self.win(n).is_some() {
            return Err(t!("panel.win_name_taken", name = name).into_owned());
        }
        if !self.bufs.contains_key(&buf) {
            return Err(no_buf(buf));
        }
        self.next_win += 1;
        self.layout_dirty = true;
        self.wins.push(PWin { id: self.next_win, name: n, buf, cfg, cursor: 0, hidden: false, prompt, view: WinView::default(), rect: Default::default(), inner: Default::default(), term_cursor: None, placed: None, floating: false, cursor_anchor: None, on_click: None, owner: self.loading });
        Ok(self.next_win)
    }

    pub fn win(&self, n: WinName) -> Option<&PWin> {
        self.wins.iter().find(|w| w.name == n)
    }

    pub fn win_mut(&mut self, n: WinName) -> Option<&mut PWin> {
        self.wins.iter_mut().find(|w| w.name == n)
    }

    pub fn win_by_id(&self, id: u32) -> Option<&PWin> {
        self.wins.iter().find(|w| w.id == id)
    }

    /// 창을 닫는다. 닫은 창 이름
    pub fn win_close(&mut self, n: WinName) -> Option<WinName> {
        let i = self.wins.iter().position(|w| w.name == n)?;
        self.layout_dirty = true;
        Some(self.wins.remove(i).name)
    }

    /// 열린 창 모두 (연 차례)
    pub fn wins(&self) -> &[PWin] {
        &self.wins
    }

    /// 탭을 바꾼다 (porchr#46): 떠나는 탭 `from`의 붙은 창(`tab_bound`)을 치워 두고 들어오는 탭 `to`의 것을 되살린다 (같은 번호 그대로).
    /// 떠 있는 창·`all_tabs` 창은 그대로
    pub fn switch_tab(&mut self, from: u32, to: u32) {
        if from == to {
            return;
        }
        let (away, keep): (Vec<PWin>, Vec<PWin>) = std::mem::take(&mut self.wins).into_iter().partition(PWin::tab_bound);
        self.wins = keep;
        if !away.is_empty() {
            self.stashed.insert(from, away);
        }
        if let Some(back) = self.stashed.remove(&to) {
            // 붙은 창은 떠 있는 창보다 앞에 (그리는 차례: 떠 있는 창이 위)
            self.wins.splice(0..0, back);
        }
        self.layout_dirty = true;
        self.forget_places();
    }

    /// 닫은 탭의 붙은 창을 버린다
    pub fn drop_tab(&mut self, id: u32) {
        self.stashed.remove(&id);
    }

    /// 그 탭에 치워 둔 창 이름 (시험)
    #[cfg(test)]
    pub fn stashed_names(&self, tab: u32) -> Vec<WinName> {
        self.stashed.get(&tab).map(|v| v.iter().map(|w| w.name).collect()).unwrap_or_default()
    }

    /// 포커스를 받을 수 있나 (열렸고 숨지 않았고 focusable이고 화면에 자리가 있다: 배치에 놓였거나 떠 있는 창)
    pub fn focus_ok(&self, n: WinName) -> bool {
        self.win(n).is_some_and(|w| !w.hidden && w.cfg.focusable && w.placed != Some(false))
    }

    pub fn tab(&self, n: WinName) -> Option<u16> {
        self.win(n).and_then(|w| w.cfg.tab)
    }

    /// 배치 함수를 정한다 (마지막으로 부른 것이 이긴다)
    pub fn set_layout_fn(&mut self, k: RegistryKey) {
        let old = self.layout_fn.replace(k);
        let old_owner = std::mem::replace(&mut self.layout_owner, self.loading);
        if self.loading.is_some() && self.layout_prev.is_none() {
            self.layout_prev = Some((old, old_owner));
        }
        self.layout_dirty = true;
        self.forget_places();
    }

    /// 모든 창의 자리를 "모름"으로 (배치 함수를 바꾸거나 다시 부를 때: 다시 보인 창이 그리기 전에도 포커스를 받게)
    pub fn forget_places(&mut self) {
        for w in &mut self.wins {
            w.placed = None;
        }
    }

    /// 엔진 창의 틀 (플러그인이 정하지 않았으면 엔진 기본)
    pub fn engine_frame(&self, n: WinName) -> EngineFrame {
        self.engine.get(&n).cloned().unwrap_or_else(|| EngineFrame::default_for(n))
    }

    /// 엔진 창의 틀을 정한다 (`set_config`). 읽는 동안이면 바꾸기 전 것을 적어 둔다 (그 플러그인이 고장 나면 되살린다)
    pub fn set_engine_frame(&mut self, n: WinName, f: EngineFrame) {
        let old = self.engine.insert(n, f);
        let old_owner = self.engine_owner.insert(n, self.loading).flatten();
        if self.loading.is_some() {
            self.engine_prev.entry(n).or_insert((old, old_owner));
        }
    }

    /// 플러그인 하나를 읽기 시작한다
    pub fn begin_plugin(&mut self, i: usize) {
        self.loading = Some(i);
        self.layout_prev = None;
        self.engine_prev.clear();
    }

    /// 읽다가 고장 난 플러그인이 연 창·만든 버퍼·정한 배치 함수를 되돌린다
    pub fn drop_owner(&mut self, i: usize) {
        self.wins.retain(|w| w.owner != Some(i));
        for v in self.stashed.values_mut() {
            v.retain(|w| w.owner != Some(i));
        }
        self.bufs.retain(|_, b| b.owner != Some(i));
        if self.layout_owner == Some(i) {
            if let Some((k, o)) = self.layout_prev.take() {
                self.layout_fn = k;
                self.layout_owner = o;
            }
        }
        // 그 플러그인이 바꾼 엔진 창 틀은 읽기 전 것으로 (읽기 전에 아무도 정하지 않았으면 엔진 기본)
        for (n, (f, o)) in std::mem::take(&mut self.engine_prev) {
            if self.engine_owner.get(&n).copied().flatten() == Some(i) {
                match f {
                    Some(f) => self.engine.insert(n, f),
                    None => self.engine.remove(&n),
                };
                self.engine_owner.insert(n, o);
            }
        }
        self.layout_dirty = true;
    }

    /// 창 버퍼의 줄 수 (버퍼가 지워졌으면 0)
    pub fn line_count(&self, n: WinName) -> usize {
        self.win(n).and_then(|w| self.bufs.get(&w.buf)).map(|b| b.lines.len()).unwrap_or(0)
    }

    /// 창 버퍼의 줄 (버퍼가 지워졌으면 빈 것)
    pub fn lines_of(&self, w: &PWin) -> &[PLine] {
        self.bufs.get(&w.buf).map(|b| b.lines.as_slice()).unwrap_or(&[])
    }

    /// 커서를 그 줄로 (줄 수 안으로), 보이는 곳을 따라 옮긴다 (scrolloff)
    pub fn set_cursor(&mut self, n: WinName, row: usize) {
        let count = self.line_count(n);
        if let Some(w) = self.win_mut(n) {
            w.cursor = row.min(count.saturating_sub(1));
            follow_cursor(w);
        }
    }

    /// 이 줄들이 보이게 스크롤한다 (플러그인 커서: 항목이 여러 줄)
    pub fn reveal(&mut self, n: WinName, first: usize, last: usize) {
        if let Some(w) = self.win_mut(n) {
            let h = w.view.height.max(1);
            let (first, last) = (first.min(last), first.max(last));
            if first < w.view.top {
                w.view.top = first;
            } else if last >= w.view.top + h {
                w.view.top = (last + 1 - h).min(first);
            }
        }
    }
}

/// 커서 줄이 scrolloff를 두고 보이게 맨 위 줄을 옮긴다 (창 높이를 모르면 그대로)
pub fn follow_cursor(w: &mut PWin) {
    let h = w.view.height;
    if h == 0 {
        return;
    }
    let so = (w.cfg.scrolloff as usize).min(h.saturating_sub(1) / 2);
    if w.cursor < w.view.top + so {
        w.view.top = w.cursor.saturating_sub(so);
    } else if w.cursor + so >= w.view.top + h {
        w.view.top = w.cursor + so + 1 - h;
    }
}

/// 테두리 글자처럼 `&'static str`이 있어야 하는 짧은 글: 같은 글은 한 번만 남긴다 (ratatui 테두리 모음)
pub fn static_str(s: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static SET: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut set = SET.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = set.get(s) {
        return x;
    }
    let leaked: &'static str = Box::leak(s.to_string().into_boxed_str());
    set.insert(leaked);
    leaked
}

fn no_buf(id: u32) -> String {
    t!("panel.no_buf", id = id).into_owned()
}

/// nvim 범위 → 줄 위치 (끝은 뺀다)
fn span(len: usize, start: i64, stop: i64) -> Result<(usize, usize), String> {
    let at = |i: i64| if i < 0 { len as i64 + 1 + i } else { i };
    let (s, e) = (at(start), at(stop));
    if s < 0 || e < s || e > len as i64 {
        return Err(t!("panel.bad_range", start = start, stop = stop, len = len).into_owned());
    }
    Ok((s as usize, e as usize))
}

/// `porchr.str.truncate`: 폭에 맞춰 뒤를 자르고 `tail`(기본 "…")을 붙인다 (한글은 두 칸, 글자 모음은 한 덩어리)
pub fn truncate(s: &str, width: usize, tail: &str) -> String {
    use crate::wrap::{cluster_width, str_width};
    use unicode_segmentation::UnicodeSegmentation;
    if str_width(s) <= width {
        return s.to_string();
    }
    let tw = str_width(tail);
    if tw > width {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 0;
    for g in s.graphemes(true) {
        let gw = cluster_width(g);
        if w + gw + tw > width {
            break;
        }
        w += gw;
        out.push_str(g);
    }
    out.push_str(tail);
    out
}

/// `porchr.str.pad`: 폭까지 뒤에 빈칸을 붙인다 (더 넓으면 그대로)
pub fn pad(s: &str, width: usize) -> String {
    // 화면보다 넓을 일이 없다: 터무니없는 폭으로 메모리를 잡지 않게
    let width = width.min(10_000);
    let w = crate::wrap::str_width(s);
    format!("{s}{}", " ".repeat(width.saturating_sub(w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<PLine> {
        v.iter().map(|t| PLine { chunks: vec![Chunk::plain(*t)], data: None, line_hl: None }).collect()
    }

    #[test]
    fn set_lines_follows_nvim_ranges() {
        let mut p = Panels::default();
        let b = p.buf_create();
        p.set_lines(b, 0, -1, lines(&["a", "b", "c"])).unwrap();
        assert_eq!(p.get_lines(b, 0, -1).unwrap(), ["a", "b", "c"]);
        // 가운데 하나 바꾸기, 끝에 더하기 (-1 = 마지막 줄 뒤), 앞에 끼우기
        p.set_lines(b, 1, 2, lines(&["B", "B2"])).unwrap();
        p.set_lines(b, -1, -1, lines(&["z"])).unwrap();
        p.set_lines(b, 0, 0, lines(&["0"])).unwrap();
        assert_eq!(p.get_lines(b, 0, -1).unwrap(), ["0", "a", "B", "B2", "c", "z"]);
        assert_eq!(p.get_lines(b, -3, -1).unwrap(), ["c", "z"]);
        assert!(p.set_lines(b, 3, 2, vec![]).is_err(), "거꾸로 된 범위");
        assert!(p.set_lines(b, 0, 99, vec![]).is_err(), "끝 너머");
        assert!(p.set_lines(99, 0, -1, vec![]).is_err(), "없는 버퍼");
        p.set_lines(b, 0, -1, vec![]).unwrap();
        assert_eq!(p.buf(b).unwrap().lines.len(), 0);
        assert!(p.buf_delete(b) && p.buf(b).is_none());
    }

    #[test]
    fn windows_have_one_name_and_follow_the_cursor() {
        let mut p = Panels::default();
        let b = p.buf_create();
        p.set_lines(b, 0, -1, lines(&["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"])).unwrap();
        let id = p.win_open("side", b, WinCfg::default(), None).unwrap();
        assert!(p.win_open("side", b, WinCfg::default(), None).is_err(), "같은 이름");
        assert!(p.win_open("input", b, WinCfg::default(), None).is_err(), "엔진 창 이름");
        assert!(p.win_open("", b, WinCfg::default(), None).is_err(), "이름 없음");
        assert!(p.win_open("x", 99, WinCfg::default(), None).is_err(), "없는 버퍼");
        let n = WinName::intern("side");
        assert_eq!(p.win_by_id(id).map(|w| w.name), Some(n));
        assert!(p.focus_ok(n));
        p.win_mut(n).unwrap().view = WinView { width: 10, height: 4, top: 0 };
        p.set_cursor(n, 6);
        assert_eq!(p.win(n).unwrap().view.top, 3, "커서가 보이게");
        p.set_cursor(n, 99);
        assert_eq!(p.win(n).unwrap().cursor, 9, "줄 수 안으로");
        p.reveal(n, 0, 1);
        assert_eq!(p.win(n).unwrap().view.top, 0);
        p.reveal(n, 7, 9);
        assert_eq!(p.win(n).unwrap().view.top, 6);
        p.win_mut(n).unwrap().hidden = true;
        assert!(!p.focus_ok(n));
        assert_eq!(p.win_close(n), Some(n));
        assert!(p.win(n).is_none() && p.win_close(n).is_none());
    }

    #[test]
    fn a_broken_plugin_drops_only_its_windows_and_buffers() {
        let mut p = Panels::default();
        p.begin_plugin(0);
        let a = p.buf_create();
        p.win_open("a", a, WinCfg::default(), None).unwrap();
        p.begin_plugin(1);
        let b = p.buf_create();
        p.win_open("b", a, WinCfg::default(), None).unwrap();
        p.drop_owner(1);
        p.loading = None;
        assert!(p.buf(a).is_some() && p.buf(b).is_none());
        assert!(p.win(WinName::intern("a")).is_some() && p.win(WinName::intern("b")).is_none());
    }

    #[test]
    fn truncate_and_pad_count_wide_chars() {
        assert_eq!(truncate("긴 줄은 자른다", 8, "…"), "긴 줄은…");
        assert_eq!(truncate("abc", 3, "…"), "abc");
        assert_eq!(truncate("abcdef", 4, ".."), "ab..");
        assert_eq!(truncate("한글", 3, "…"), "한…");
        assert_eq!(truncate("abc", 0, "…"), "");
        assert_eq!(pad("한a", 5), "한a  ");
        assert_eq!(pad("abcdef", 3), "abcdef");
    }
}
