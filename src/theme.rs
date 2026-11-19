//! 색 이름표와 테마 (묶음 E, ADR-0016, `ui-overhaul.md` 16장).
//!
//! - **이름표**(nvim highlight group 같은 것): 색을 쓰는 곳마다 이름이 있다 (`Hl`). 그리는 쪽은 `hl(Hl::Search)`로 지금 테마의 스타일을 받는다
//! - **기본 이름표 13개**(`Normal` … `Yank`)가 바탕 색이고, **부품 이름표**는 기본값으로 기본 이름표를 따라간다 (nvim `link`).
//!   테마 파일은 기본 이름표만 정해도 되고, 부품 이름표를 하나씩 바꿀 수도 있다
//! - **`terminal` 테마**는 코드 안의 기본값이다. 터미널의 ANSI 16색을 써서 터미널 테마(Ghostty 등)를 따른다. 묶음 E 전과 같은 화면이다.
//!   다만 Claude Code 터미널을 따라간 몇 이름표(진행 줄·턴 끝 줄·사용자 글, porchr#8·porchr-ui#8)는 Claude Code 어두운 테마의 256색 값이다
//!   ([`TERMINAL_CLAUDE_CODE`]). 밝은 터미널이면 `catppuccin-latte`를 고른다. 테마 파일의 기본값은 이것이 아니라 아래 `link` 그대로다
//! - **테마 파일(TOML)**:
//!   ```toml
//!   name = "catppuccin-mocha"   # 없으면 파일 이름
//!   background = "dark"         # "dark" | "light" (고르기 창에 보인다)
//!   [palette]                   # 선택. [hl]에서 이름으로 쓴다
//!   base = "#1e1e2e"
//!   [hl]
//!   Normal = { fg = "text", bg = "base" }
//!   CurSearch = { fg = "base", bg = "red", bold = true }
//!   TreeFolder = { link = "Info" }          # 다른 이름표를 따라간다
//!   AgentBusy = { link = "Warn", bold = false }  # 따라가면서 조금 바꾼다
//!   ```
//!   - 색: `#rrggbb`, ANSI 이름(`red`, `bright-red`, `dark-gray` …), 0~255, palette 이름, `none`(터미널 기본색)
//!   - 꾸밈: `bold` `italic` `underline` `strikethrough` `reverse` (`false`면 따라간 이름표의 꾸밈을 뺀다)
//!   - 적은 이름표는 기본값을 통째로 바꾼다 (nvim `nvim_set_hl`과 같다). 적지 않은 이름표는 기본값
//!   - 모르는 이름표·색은 그 항목만 건너뛰고 알린다
//!   - `Normal`에 바탕색(bg)이 있으면 화면 전체를 그 색으로 칠한다 (터미널이 어두워도 밝은 테마를 읽을 수 있게). 떠 있는 창은 `NormalFloat`
//! - **찾는 곳** (이름이 같으면 뒤가 이긴다): 내장(`terminal`, `catppuccin-mocha`, `catppuccin-latte`) → 플러그인 폴더의 `themes/*.toml`
//!   → 사용자 `~/.config/porchr/themes/*.toml` (설정 파일 옆 폴더, 읽기만 한다. ADR-0008)
//! - **투명 (`[ui] transparent = true`, 로드맵 U-c):** `Normal`의 바탕색을 칠하지 않는다 (catppuccin.nvim `transparent_background`와 같은 뜻).
//!   `Normal`과 같은 바탕색을 가진 이름표(따라간 것)도 칠하지 않는다. 다른 바탕색(떠 있는 창 `NormalFloat`, 고른 줄, 찾기 칠하기)은 그대로.
//!   창의 불투명도는 터미널이 정한다 (Ghostty `background-opacity`): 칠한 칸에는 터미널이 투명도를 주지 않아서, 칠하지 않아야 비친다
//! - **고르는 순서:** `[ui] theme` > 플러그인 `porchr.opt.theme` > `terminal`. `theme.pick`(porchr-nvim `Space uC`)은 미리 보며 고르고,
//!   고른 것은 이 porchr-ui가 꺼질 때까지만 간다 (porchr는 `~/.config`에 쓰지 않는다)
//! - 지금 테마는 스레드마다 하나다 (그리기는 메인 스레드에서만 한다. 시험은 스레드마다 `terminal`로 시작한다)

use ratatui::style::{Color, Modifier, Style};
use serde::Deserialize;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 기본값: 스타일 그대로, 또는 다른 이름표를 따라가고 조금 더한다
#[derive(Debug, Clone, Copy)]
enum Def {
    Style(Style),
    Link(Hl, Style),
}

const fn s() -> Style {
    Style::new()
}
const fn fg(c: Color) -> Style {
    Style::new().fg(c)
}
const fn link(h: Hl) -> Def {
    Def::Link(h, Style::new())
}
const fn link_bold(h: Hl) -> Def {
    Def::Link(h, Style::new().add_modifier(Modifier::BOLD))
}
const B: Modifier = Modifier::BOLD;
const I: Modifier = Modifier::ITALIC;
const U: Modifier = Modifier::UNDERLINED;

macro_rules! groups {
    ($($(#[doc = $doc:literal])* $name:ident = $def:expr;)*) => {
        /// 색 이름표. 이름은 테마 파일과 플러그인 API에 그대로 쓴다 (P3 패널 API도 같은 이름)
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Hl {
            $($(#[doc = $doc])* $name,)*
        }

        impl Hl {
            pub const ALL: &'static [Hl] = &[$(Hl::$name),*];

            pub fn name(self) -> &'static str {
                match self {
                    $(Hl::$name => stringify!($name),)*
                }
            }

            fn default_def(self) -> Def {
                match self {
                    $(Hl::$name => $def,)*
                }
            }
        }
    };
}

groups! {
    // ── 기본 이름표 (테마가 주로 정하는 바탕 색) ──
    /// 보통 글과 바탕. bg가 있으면 화면 전체를 칠한다
    Normal = Def::Style(s());
    /// 떠 있는 창(which-key, 고르기·목록, 알림, 확인)의 글과 바탕
    NormalFloat = link(Hl::Normal);
    /// 흐린 글: 안내, 개수, 구분점, 접힌 결과
    Dim = Def::Style(fg(Color::DarkGray));
    /// 눈에 띄게: 포커스 테두리, 키 이름, 사용자 글
    Accent = Def::Style(fg(Color::Cyan));
    /// 답을 기다림: 답 대기, 커서 ❯, 답 창, 권한 요청·질문 블록
    Attention = Def::Style(fg(Color::Magenta));
    /// 잘 됨: 쉬는 세션, 끝난 도구, 허용, 더한 줄
    Ok = Def::Style(fg(Color::Green));
    /// 진행·주의: 도는 세션·도구, 알림, 인라인 코드
    Warn = Def::Style(fg(Color::Yellow));
    /// 실패·위험: 실패한 도구, 거절, 지운 줄, 연결 끊김
    Error = Def::Style(fg(Color::Red));
    /// 묶음: 폴더, which-key 묶음, 고른 블록 막대
    Info = Def::Style(fg(Color::Blue));
    /// visual로 고른 범위
    Visual = Def::Style(s().add_modifier(Modifier::REVERSED));
    /// 찾은 곳 (hlsearch)
    Search = Def::Style(s().bg(Color::Yellow).fg(Color::Black));
    /// 커서가 있는 찾은 곳
    CurSearch = Def::Style(s().bg(Color::LightRed).fg(Color::Black));
    /// 방금 복사한 곳 (잠깐)
    Yank = Def::Style(s().bg(Color::Yellow).fg(Color::Black));

    // ── 머리줄 ──
    /// 머리줄의 보통 글과 ` | ` (로드맵 U-c). 기본은 보통 글을 따라간다 (터미널 팔레트의 고정 색이면 밝은 터미널에서 안 보인다, 검토 R1).
    /// 내장 catppuccin 둘은 사용자 Claude Code 상태줄처럼 한 톤 가라앉은 색(overlay2)
    HeaderText = link(Hl::Normal);
    /// 맨 앞 모델 이름 `[Opus 5.5]`
    HeaderTitle = link(Hl::HeaderText);
    /// 버전 경고, 코어와 연결 끊김
    HeaderAlert = link_bold(Hl::Error);
    /// 권한 bypassPermissions (머리줄 `⏵⏵ bypass`, porchr-ui#9: 빨강 그대로)
    PermissionDanger = link_bold(Hl::Error);
    /// 머리줄 권한 모드 `⏵⏵ auto` (porchr-ui#9, Claude Code 모드 줄의 노랑. terminal 테마는 256색 220)
    PermissionAuto = link(Hl::Warn);
    /// `⏸ plan` (terminal 테마는 Claude Code의 73)
    PermissionPlan = link(Hl::Accent);
    /// `⏵⏵ acceptEdits` (terminal 테마는 Claude Code의 147)
    PermissionAcceptEdits = link(Hl::Info);
    /// `⏸ manual`(Claude Code의 `default`)과 그 밖의 모드 `⏵ <받은 값>` (terminal 테마는 Claude Code의 246)
    PermissionDefault = link(Hl::Dim);
    /// 문맥 80% 넘음, 한도 창이 경고(`allowed_warning`)
    UsageHigh = link(Hl::Warn);
    /// 한도 창이 풀릴 때까지 남은 시간: 1시간 안 / 12시간 안 / 그 밖 (사용자 Claude Code 상태줄과 같은 셋)
    ResetSoon = link(Hl::Ok);
    ResetMid = link(Hl::Warn);
    ResetFar = link(Hl::Dim);
    /// effort: low / medium / high / 그 위(xhigh·max). 높을수록 눈에 띄게
    EffortLow = link(Hl::Dim);
    EffortMedium = link(Hl::HeaderText);
    EffortHigh = link(Hl::Warn);
    EffortMax = link(Hl::Ok);
    /// 찾기가 끝에서 돌았다 (W)
    SearchWrap = link_bold(Hl::Warn);
    /// 세션 상태 (머리줄, 트리, 고르기 창)
    StateIdle = link(Hl::Ok);
    StateRunning = link(Hl::Warn);
    StateWaiting = link(Hl::Attention);
    StateExited = link(Hl::Dim);

    // ── 에이전트 줄 (진행 줄) ──
    /// 플러그인 문구, MCP 연결 중
    AgentBusy = link(Hl::Warn);
    /// 진행 줄의 도는 글리프와 상태 말 `✻ Thinking…` (Claude Code의 주황, terminal 테마는 256색 174)
    AgentVerb = link(Hl::AgentBusy);
    /// 진행 줄의 괄호 `(9s · ↓ 1.2k tokens)`, 도는 도구, 키 안내, 구분점 (terminal 테마는 Claude Code의 흐린 회색 246)
    AgentDetail = link(Hl::Dim);
    /// 답 대기, 다른 세션 답 대기
    AgentWaiting = link_bold(Hl::Attention);
    /// 입력창이 숨었을 때 보이는 모드
    AgentMode = link_bold(Hl::Accent);

    // ── 대화 블록 ──
    /// 사용자 글 (Claude Code처럼 `❯ 글`이 줄 끝까지 바탕, porchr-ui#8). 글 (terminal 테마는 256색 231)
    UserPrompt = link(Hl::Accent);
    /// 사용자 글의 머리표 `❯` (terminal 테마는 246)
    UserPromptMark = link(Hl::UserPrompt);
    /// 사용자 글 줄의 바탕 (줄 끝까지 칠한다. `[ui] transparent`여도 칠한다: 창 바탕이 아니라 글 바탕이다). terminal 테마는 237, 기본은 없다
    UserPromptBg = Def::Style(s());
    /// 생각 블록
    Thinking = Def::Link(Hl::Dim, s().add_modifier(I));
    /// 도구 상태 머리표
    ToolRunning = link(Hl::Warn);
    ToolDone = link(Hl::Ok);
    ToolFailed = link(Hl::Error);
    /// 도구 제목
    ToolTitle = Def::Style(s().add_modifier(B));
    /// 도구 결과, 명령 앞 `$`, diff 요약
    ToolOutput = link(Hl::Dim);
    DiffAdd = link(Hl::Ok);
    DiffDelete = link(Hl::Error);
    /// 권한 요청·질문 블록 (기다리는 중은 굵게)
    Asking = link(Hl::Attention);
    /// 허용·답함
    Allowed = link(Hl::Ok);
    /// 거절·답하지 않음
    Denied = link(Hl::Error);
    /// 계획 항목
    PlanDone = link(Hl::Ok);
    PlanActive = link(Hl::Warn);
    /// 턴 끝 줄 `✻ Worked for 30s · done 3:10 AM` (terminal 테마는 Claude Code의 흐린 회색 246). 멈춤·오류는 아래 둘
    TurnEnd = link(Hl::Dim);
    TurnCancelled = link(Hl::Warn);
    TurnError = link(Hl::Error);
    /// 오류 블록, 바닥 줄의 연결 끊김
    ErrorMsg = link(Hl::Error);
    /// 고른 블록 왼쪽 막대 ▌
    BlockBar = link(Hl::Info);

    // ── Markdown ──
    MdH1 = Def::Style(s().add_modifier(B.union(U)));
    MdH2 = Def::Style(s().add_modifier(B));
    MdH3 = Def::Style(s().add_modifier(B.union(I)));
    /// 인라인 코드, 수식
    MdCode = link(Hl::Warn);
    /// 코드 블록 안 글
    MdCodeBlock = Def::Style(s());
    /// 인용 안 글
    MdQuote = link(Hl::Dim);
    /// 장식: 인용·코드 막대, 코드 언어, 목록 표시, 구분선, 표 선
    MdDeco = link(Hl::Dim);
    MdLink = Def::Style(s().add_modifier(U));

    // ── 붙은 창 (입력창, 세션 트리) ──
    /// 포커스가 있는 창의 테두리
    WinBorder = link(Hl::Accent);
    /// 포커스가 없는 창의 테두리
    WinBorderNC = link(Hl::Dim);
    /// 플러그인 Lua 창의 커서 줄 (`cursorline = true`, 플러그인 API 3). 줄 끝까지 칠한다. 트리 커서 줄과 같은 색
    CursorLine = link(Hl::TreeCursorLine);

    // ── 답 창 ──
    AskBorder = link(Hl::Attention);
    AskSelected = link_bold(Hl::Attention);
    /// 답 창 안내 줄, 쓰기 칸 머리표
    AskHint = link(Hl::Attention);

    // ── 세션 트리 ──
    TreeCursor = link_bold(Hl::Attention);
    /// 커서 줄 바탕 (트리에 포커스가 있을 때, neo-tree의 CursorLine). 줄 끝까지 칠한다. terminal 테마는 바탕을 모르니 칠하지 않는다
    /// (Visual의 반전은 칸마다 글자색이 바탕이 되어 줄무늬가 된다, 검토 R8). 팔레트가 있는 테마가 정한다
    TreeCursorLine = Def::Style(s());
    /// 여러 개 고르기: 고른 줄 ●, 고르기 중 테두리
    TreePicked = link(Hl::Ok);
    TreeFolder = link(Hl::Info);
    /// 지금 세션 이름 (트리, 고르기 창의 "(지금)"). 폴더(`TreeFolder`)·커서(`TreeCursor`)와 다른 색으로
    TreeCurrent = link_bold(Hl::Accent);

    // ── 맥락 보드 (단계 5-2) ──
    /// 칸 제목 (결정 3, 할 일 2/5)
    BoardSection = link_bold(Hl::Info);
    /// 항목 머리표: 결정, 정할 것, 할 일, 메모
    BoardDecision = link(Hl::Ok);
    BoardQuestion = link(Hl::Attention);
    BoardTodo = link(Hl::Warn);
    BoardNote = link(Hl::Dim);
    /// 사용자 칸의 항목 머리표 (ADR-0021)
    BoardCustom = link(Hl::Info);
    /// 끝난 항목 (머리표와 글)
    BoardDone = link(Hl::Dim);
    /// 항목의 자세히, 오른쪽 턴 번호(#4)
    BoardDetail = link(Hl::Dim);
    BoardTurn = link(Hl::Dim);
    /// 커서 ❯
    BoardCursor = link_bold(Hl::Attention);
    /// 대화 창의 보드 도구 호출 한 줄 (`보드 + 결정: …`)
    BoardTool = link(Hl::Info);

    // ── 떠 있는 창 ──
    /// which-key·목록·고르기 창 테두리 (목록·고르기 창은 굵게)
    FloatBorder = link(Hl::Accent);
    /// 떠 있는 창의 안내 줄 ("↑↓ 고르기 · Esc 닫기")
    FloatHint = link(Hl::Accent);
    /// 확인 창 테두리
    ConfirmBorder = link_bold(Hl::Error);
    /// 알림 창 테두리 (수준마다, 로드맵 8b I7). 글은 NormalFloat. 정보 알림은 묶음 색, 주의·오류는 제목도 그 색
    Notify = link(Hl::Info);
    NotifyWarn = link(Hl::Warn);
    NotifyError = link(Hl::Error);
    /// which-key 창: 키, 묶음(+이름), 설명
    WhichKey = link_bold(Hl::Accent);
    WhichKeyGroup = link(Hl::Info);
    WhichKeyDesc = Def::Style(s());
    /// 고르기·목록 창의 커서 ❯
    PickerCursor = link(Hl::Attention);
    /// "거르기 ›", 목록 창의 가운데 칸 (키, 테마 이름)
    PickerPrompt = link(Hl::Accent);

    // ── 찾기 줄 ──
    CmdlinePrompt = link_bold(Hl::Accent);
    /// 찾기 줄 [없음]
    NotFound = link(Hl::Error);

    // ── 자동완성 (단계 4 F5, nvim·blink.cmp와 같은 이름) ──
    /// 자동완성 창과 설명 창의 글·바탕
    Pmenu = link(Hl::NormalFloat);
    /// 고른 줄
    PmenuSel = link(Hl::Visual);
    /// 친 글과 맞은 글자
    PmenuMatch = link_bold(Hl::Accent);
    /// 인자 힌트·설명·출처 (흐린 칸)
    PmenuExtra = link(Hl::Dim);
    /// 자동완성 창·설명 창 테두리
    PmenuBorder = link(Hl::FloatBorder);
    /// 입력창의 흐린 글: 인자 힌트(`/compact ` 뒤), 낱말의 남은 글자, 다음 질문 추천 (Claude Code와 같다)
    ComplHint = link(Hl::Dim);
}

/// `terminal` 테마에서만 기본값 대신 쓰는 값: Claude Code 2.1.326 터미널 어두운 테마의 256색 (porchr#8·porchr-ui#8).
/// 진행 줄 글리프·상태 말 174, 괄호·키 안내 246, 턴 끝 줄 246, 사용자 글 바탕 237·`❯` 246·글 231.
/// 머리줄 권한 모드는 2.1.327 모드 줄 색 (porchr-ui#9): auto 220, plan 73, acceptEdits 147, manual(default) 246 (bypass는 Claude Code의 211 대신 빨강 그대로)
const TERMINAL_CLAUDE_CODE: &[(Hl, Def)] = &[
    (Hl::PermissionAuto, Def::Style(fg(Color::Indexed(220)))),
    (Hl::PermissionPlan, Def::Style(fg(Color::Indexed(73)))),
    (Hl::PermissionAcceptEdits, Def::Style(fg(Color::Indexed(147)))),
    (Hl::PermissionDefault, Def::Style(fg(Color::Indexed(246)))),
    (Hl::AgentVerb, Def::Style(fg(Color::Indexed(174)))),
    (Hl::AgentDetail, Def::Style(fg(Color::Indexed(246)))),
    (Hl::TurnEnd, Def::Style(fg(Color::Indexed(246)))),
    (Hl::UserPrompt, Def::Style(fg(Color::Indexed(231)))),
    (Hl::UserPromptMark, Def::Style(fg(Color::Indexed(246)))),
    (Hl::UserPromptBg, Def::Style(s().bg(Color::Indexed(237)))),
];

impl Hl {
    pub fn from_name(name: &str) -> Option<Hl> {
        Hl::ALL.iter().copied().find(|h| h.name() == name)
    }

    /// 기본 이름표인가 (테마 파일이 주로 정하는 13개)
    #[cfg(test)]
    pub fn is_base(self) -> bool {
        (self as usize) <= Hl::Yank as usize
    }
}

/// 이름표 하나의 정의 (테마 파일의 `[hl]` 한 줄)
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    fg: Option<String>,
    bg: Option<String>,
    link: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strikethrough: Option<bool>,
    reverse: Option<bool>,
}

/// 풀린 테마: 이름표마다 스타일
#[derive(Debug, Clone)]
pub struct Theme {
    pub name: String,
    /// "dark" | "light" (고르기 창에 보인다)
    pub background: Option<String>,
    styles: Vec<Style>,
}

impl Theme {
    /// 내장 `terminal` 테마 (ANSI 16색, 기본값 그대로)
    pub fn terminal() -> Self {
        let mut defs: Vec<Def> = Hl::ALL.iter().map(|h| h.default_def()).collect();
        for (h, d) in TERMINAL_CLAUDE_CODE {
            defs[*h as usize] = *d;
        }
        Self { name: TERMINAL.into(), background: None, styles: resolve(&defs, &mut vec![]) }
    }

    pub fn style(&self, h: Hl) -> Style {
        self.styles[h as usize]
    }

    /// 테마 파일을 읽는다. `name`은 파일에 `name`이 없을 때 쓴다. 알릴 것(건너뛴 항목)을 같이 낸다
    pub fn parse(name: &str, text: &str) -> Result<(Self, Vec<String>), String> {
        let table: toml::Table = toml::from_str(text).map_err(|e| t!("theme.not_toml", error = e).into_owned())?;
        let mut warns = vec![];
        let get_str = |k: &str| table.get(k).and_then(|v| v.as_str()).map(String::from);
        let name = get_str("name").unwrap_or_else(|| name.to_string());
        let background = get_str("background");
        let mut palette: HashMap<String, Color> = HashMap::new();
        if let Some(p) = table.get("palette").and_then(|v| v.as_table()) {
            for (k, v) in p {
                match v.as_str().map(|c| parse_color(c, &HashMap::new())) {
                    Some(Ok(c)) => {
                        palette.insert(k.clone(), c);
                    }
                    _ => warns.push(t!("theme.palette_not_color", key = k).into_owned()),
                }
            }
        }
        let mut defs: Vec<Def> = Hl::ALL.iter().map(|h| h.default_def()).collect();
        if let Some(hl) = table.get("hl").and_then(|v| v.as_table()) {
            for (k, v) in hl {
                let Some(h) = Hl::from_name(k) else {
                    warns.push(t!("theme.unknown_hl", name = k).into_owned());
                    continue;
                };
                let spec = match Spec::deserialize(v.clone()) {
                    Ok(s) => s,
                    Err(e) => {
                        warns.push(format!("hl.{k}: {e}"));
                        continue;
                    }
                };
                match spec_def(&spec, &palette) {
                    Ok(d) => defs[h as usize] = d,
                    Err(e) => warns.push(format!("hl.{k}: {e}")),
                }
            }
        }
        for k in table.keys() {
            if !matches!(k.as_str(), "name" | "background" | "palette" | "hl") {
                warns.push(t!("theme.unknown_key", key = k).into_owned());
            }
        }
        let styles = resolve(&defs, &mut warns);
        Ok((Self { name, background, styles }, warns))
    }

    /// 화면 전체를 칠하나 (`Normal`에 바탕색이 있다)
    #[cfg(test)]
    pub fn paints_background(&self) -> bool {
        self.style(Hl::Normal).bg.is_some_and(|c| c != Color::Reset)
    }
}

pub const TERMINAL: &str = "terminal";

fn spec_def(spec: &Spec, palette: &HashMap<String, Color>) -> Result<Def, String> {
    let mut st = Style::new();
    if let Some(c) = &spec.fg {
        st = st.fg(parse_color(c, palette)?);
    }
    if let Some(c) = &spec.bg {
        st = st.bg(parse_color(c, palette)?);
    }
    for (flag, m) in [
        (spec.bold, Modifier::BOLD),
        (spec.italic, Modifier::ITALIC),
        (spec.underline, Modifier::UNDERLINED),
        (spec.strikethrough, Modifier::CROSSED_OUT),
        (spec.reverse, Modifier::REVERSED),
    ] {
        match flag {
            Some(true) => st = st.add_modifier(m),
            Some(false) => st = st.remove_modifier(m),
            None => {}
        }
    }
    match &spec.link {
        Some(l) => Hl::from_name(l).map(|h| Def::Link(h, st)).ok_or_else(|| t!("theme.unknown_link", name = l).into_owned()),
        None => Ok(Def::Style(st)),
    }
}

/// 색 글 하나 (`none`, ANSI 이름, 0~255, `#rrggbb`): 플러그인 API의 꾸밈 표 (`{ fg = "#89b4fa" }`, panel_api.rs)
pub fn color(c: &str) -> Result<Color, String> {
    parse_color(c, &HashMap::new())
}

/// 색 하나: palette 이름이 먼저, 그다음 `none`, ANSI 이름·0~255·`#rrggbb` (ratatui)
fn parse_color(c: &str, palette: &HashMap<String, Color>) -> Result<Color, String> {
    if let Some(p) = palette.get(c) {
        return Ok(*p);
    }
    if c.eq_ignore_ascii_case("none") {
        return Ok(Color::Reset);
    }
    c.parse::<Color>().map_err(|_| t!("theme.not_color", value = c).into_owned())
}

/// link를 따라가 스타일로 푼다. 고리가 있으면 알리고 그 이름표는 꾸밈 없는 스타일
fn resolve(defs: &[Def], warns: &mut Vec<String>) -> Vec<Style> {
    fn go(i: usize, defs: &[Def], memo: &mut Vec<Option<Style>>, depth: usize, warns: &mut Vec<String>) -> Style {
        if let Some(s) = memo[i] {
            return s;
        }
        let st = match defs[i] {
            Def::Style(s) => s,
            Def::Link(_, _) if depth > Hl::ALL.len() => {
                warns.push(t!("theme.link_cycle", name = Hl::ALL[i].name()).into_owned());
                Style::new()
            }
            Def::Link(h, extra) => go(h as usize, defs, memo, depth + 1, warns).patch(extra),
        };
        memo[i] = Some(st);
        st
    }
    let mut memo = vec![None; defs.len()];
    (0..defs.len()).map(|i| go(i, defs, &mut memo, 0, warns)).collect()
}

thread_local! {
    static CURRENT: RefCell<Arc<Theme>> = RefCell::new(Arc::new(Theme::terminal()));
    static TRANSPARENT: Cell<bool> = const { Cell::new(false) };
}

/// 지금 테마에서 이름표의 스타일. 투명이면 `Normal`과 같은 바탕색은 터미널 기본 바탕으로
pub fn hl(h: Hl) -> Style {
    CURRENT.with(|c| {
        let t = c.borrow();
        let st = t.style(h);
        if TRANSPARENT.get() && st.bg.is_some() && st.bg == t.style(Hl::Normal).bg {
            st.bg(Color::Reset)
        } else {
            st
        }
    })
}

/// `[ui] transparent` (켤 때 main.rs가 한 번). 테마를 바꿔도 그대로 간다
pub fn set_transparent(on: bool) {
    TRANSPARENT.set(on);
}

pub fn current() -> Arc<Theme> {
    CURRENT.with(|c| c.borrow().clone())
}

/// 지금 테마를 바꾼다. 그린 Markdown 캐시는 부르는 쪽이 비운다 (`UiState::set_theme`)
pub fn set_current(t: Arc<Theme>) {
    CURRENT.with(|c| *c.borrow_mut() = t);
}

/// 테마가 어디서 왔나
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Builtin,
    /// 플러그인 이름
    Plugin(String),
    /// 사용자 폴더 (`~/.config/porchr/themes/`)
    User,
}

impl Source {
    pub fn label(&self) -> String {
        match self {
            Source::Builtin => t!("theme.source_builtin").into_owned(),
            Source::Plugin(p) => t!("theme.source_plugin", name = p).into_owned(),
            Source::User => t!("theme.source_user").into_owned(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub theme: Arc<Theme>,
    pub source: Source,
}

/// 쓸 수 있는 테마들 (이름 순, `terminal`이 맨 앞)
#[derive(Debug, Clone)]
pub struct Catalog {
    pub entries: Vec<Entry>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self::builtin(&mut vec![])
    }
}

/// 내장 테마 파일 (실행 파일 안에 넣는다)
const BUILTIN: &[(&str, &str)] = &[
    ("catppuccin-mocha", include_str!("../themes/catppuccin-mocha.toml")),
    ("catppuccin-latte", include_str!("../themes/catppuccin-latte.toml")),
];

impl Catalog {
    fn builtin(warns: &mut Vec<String>) -> Self {
        let mut entries = vec![Entry { theme: Arc::new(Theme::terminal()), source: Source::Builtin }];
        for (name, text) in BUILTIN {
            match Theme::parse(name, text) {
                Ok((t, w)) => {
                    warns.extend(w.into_iter().map(|w| t!("theme.builtin_warn", name = name, warning = w).into_owned()));
                    entries.push(Entry { theme: Arc::new(t), source: Source::Builtin });
                }
                Err(e) => warns.push(t!("theme.builtin_warn", name = name, warning = e).into_owned()),
            }
        }
        let mut cat = Self { entries };
        cat.sort();
        cat
    }

    /// 이름 순, `terminal`이 맨 앞
    fn sort(&mut self) {
        self.entries.sort_by(|a, b| (a.theme.name != TERMINAL, &a.theme.name).cmp(&(b.theme.name != TERMINAL, &b.theme.name)));
    }

    /// 내장 → 플러그인 폴더(`<플러그인>/themes/`) → 사용자 폴더 순으로 읽는다. 이름이 같으면 뒤가 이긴다. 알릴 것을 같이 낸다
    pub fn load(plugin_dirs: &[(String, PathBuf)], user_dir: &Path) -> (Self, Vec<String>) {
        let mut warns = vec![];
        let mut cat = Self::builtin(&mut warns);
        for (plugin, dir) in plugin_dirs {
            cat.read_dir(dir, Source::Plugin(plugin.clone()), &mut warns);
        }
        cat.read_dir(user_dir, Source::User, &mut warns);
        cat.sort();
        (cat, warns)
    }

    fn read_dir(&mut self, dir: &Path, source: Source, warns: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
        files.sort();
        for p in files {
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let text = match std::fs::read_to_string(&p) {
                Ok(t) => t,
                Err(e) => {
                    warns.push(t!("theme.read_failed", path = p.display(), error = e).into_owned());
                    continue;
                }
            };
            match Theme::parse(&stem, &text) {
                Ok((t, w)) => {
                    warns.extend(w.into_iter().map(|w| t!("theme.file_warn", name = t.name, path = p.display(), warning = w).into_owned()));
                    let e = Entry { theme: Arc::new(t), source: source.clone() };
                    match self.entries.iter_mut().find(|x| x.theme.name == e.theme.name) {
                        Some(old) => *old = e,
                        None => self.entries.push(e),
                    }
                }
                Err(e) => warns.push(t!("theme.file_bad", path = p.display(), error = e).into_owned()),
            }
        }
    }

    pub fn get(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.theme.name == name)
    }

    #[cfg(test)]
    pub fn names(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.theme.name.clone()).collect()
    }
}

/// 플러그인 폴더의 테마 폴더: 시작 파일 옆에 매니페스트가 있는 플러그인(폴더 플러그인)만. (플러그인 이름, `<폴더>/themes`)
pub fn plugin_theme_dirs(sources: &[crate::discover::PluginSource]) -> Vec<(String, PathBuf)> {
    sources
        .iter()
        .filter_map(|s| {
            let dir = s.entry.parent()?;
            dir.join(crate::discover::MANIFEST).is_file().then(|| (s.label.split(' ').next().unwrap_or(&s.label).to_string(), dir.join("themes")))
        })
        .collect()
}

/// 사용자 테마 폴더: 설정 파일 옆 `themes/` (`~/.config/porchr/themes`)
pub fn user_dir(config: &Path) -> PathBuf {
    config.parent().unwrap_or(Path::new(".")).join("themes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_is_the_old_ansi_look() {
        let t = Theme::terminal();
        assert_eq!(t.style(Hl::Normal), Style::new());
        assert_eq!(t.style(Hl::Dim).fg, Some(Color::DarkGray));
        assert_eq!(t.style(Hl::Search), Style::new().bg(Color::Yellow).fg(Color::Black));
        assert_eq!(t.style(Hl::CurSearch).bg, Some(Color::LightRed));
        // 따라가는 이름표: 기본 이름표 색 + 더한 꾸밈
        assert_eq!(t.style(Hl::AgentWaiting), Style::new().fg(Color::Magenta).add_modifier(Modifier::BOLD));
        assert_eq!(t.style(Hl::Thinking), Style::new().fg(Color::DarkGray).add_modifier(Modifier::ITALIC));
        assert_eq!(t.style(Hl::NormalFloat), Style::new());
        assert!(!t.paints_background());
        assert!(Hl::Yank.is_base() && !Hl::HeaderTitle.is_base());
        assert_eq!(Hl::ALL.iter().filter(|h| h.is_base()).count(), 13);
    }

    #[test]
    fn parse_palette_links_and_overrides() {
        let src = r##"
            background = "light"
            [palette]
            base = "#eff1f5"
            red = "#d20f39"
            [hl]
            Normal = { fg = "black", bg = "base" }
            Warn = { fg = "red" }
            AgentWaiting = { link = "Warn", bold = false, italic = true }
            Info = { fg = "12" }
            Dim = { fg = "none" }
        "##;
        let (t, w) = Theme::parse("x", src).unwrap();
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(t.name, "x", "name이 없으면 파일 이름");
        assert_eq!(t.background.as_deref(), Some("light"));
        assert_eq!(t.style(Hl::Normal).bg, Some(Color::Rgb(0xef, 0xf1, 0xf5)));
        assert!(t.paints_background());
        // Warn을 바꾸면 Warn을 따라가는 부품 이름표도 바뀐다
        assert_eq!(t.style(Hl::MdCode).fg, Some(Color::Rgb(0xd2, 0x0f, 0x39)));
        let aw = t.style(Hl::AgentWaiting);
        assert_eq!(aw.fg, Some(Color::Rgb(0xd2, 0x0f, 0x39)));
        assert!(aw.add_modifier.contains(Modifier::ITALIC) && !aw.add_modifier.contains(Modifier::BOLD));
        assert_eq!(t.style(Hl::Info).fg, Some(Color::Indexed(12)));
        assert_eq!(t.style(Hl::Dim).fg, Some(Color::Reset));
        // 적은 이름표는 통째로 바뀐다: AgentBusy(기본 Warn 따라가기)는 그대로 Warn
        assert_eq!(t.style(Hl::AgentBusy).fg, Some(Color::Rgb(0xd2, 0x0f, 0x39)));
    }

    #[test]
    fn bad_entries_are_skipped_and_reported() {
        let src = r##"
            name = "고장"
            colour = 1
            [palette]
            x = "파랑"
            [hl]
            Nope = { fg = "red" }
            Warn = { fg = "nocolor" }
            Ok = { fg = "red", blink = true }
            Error = { link = "Nope" }
            Info = { link = "Accent" }
            Accent = { link = "Info" }
        "##;
        let (t, w) = Theme::parse("x", src).unwrap();
        assert_eq!(t.name, "고장");
        let all = w.join("\n");
        for needle in ["palette.x", "모르는 이름표: Nope", "hl.Warn", "hl.Ok", "hl.Error", "모르는 키: colour", "고리"] {
            assert!(all.contains(needle), "{needle}가 알림에 있어야 한다:\n{all}");
        }
        assert_eq!(t.style(Hl::Warn).fg, Some(Color::Yellow), "잘못된 항목은 기본값");
        assert!(Theme::parse("x", "이건 = toml 이 아니다 [").is_err());
    }

    #[test]
    fn builtin_themes_parse_cleanly_and_paint_background() {
        let (cat, w) = Catalog::load(&[], Path::new("/없는/폴더"));
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(cat.names(), vec!["terminal", "catppuccin-latte", "catppuccin-mocha"]);
        for name in ["catppuccin-mocha", "catppuccin-latte"] {
            let t = &cat.get(name).unwrap().theme;
            assert!(t.paints_background(), "{name}");
            assert!(t.style(Hl::NormalFloat).bg.is_some(), "{name}");
            assert!(matches!(t.style(Hl::Search).bg, Some(Color::Rgb(..))), "{name}");
        }
        assert_eq!(cat.get("catppuccin-mocha").unwrap().theme.background.as_deref(), Some("dark"));
        assert_eq!(cat.get("catppuccin-latte").unwrap().theme.background.as_deref(), Some("light"));
    }

    #[test]
    fn user_and_plugin_dirs_override_by_name() {
        let d = std::env::temp_dir().join(format!("porchr-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (pd, ud) = (d.join("plug/themes"), d.join("user"));
        std::fs::create_dir_all(&pd).unwrap();
        std::fs::create_dir_all(&ud).unwrap();
        std::fs::write(pd.join("mine.toml"), "[hl]\nAccent = { fg = \"red\" }\n").unwrap();
        std::fs::write(ud.join("mine.toml"), "[hl]\nAccent = { fg = \"green\" }\n").unwrap();
        std::fs::write(ud.join("catppuccin-mocha.toml"), "background = \"dark\"\n").unwrap();
        std::fs::write(ud.join("broken.toml"), "[[[").unwrap();
        std::fs::write(ud.join("notes.txt"), "테마 아님").unwrap();
        let (cat, w) = Catalog::load(&[("porchr-nvim".into(), pd)], &ud);
        assert!(w.iter().any(|x| x.contains("broken.toml")), "{w:?}");
        assert_eq!(cat.names(), vec!["terminal", "catppuccin-latte", "catppuccin-mocha", "mine"]);
        let mine = cat.get("mine").unwrap();
        assert_eq!(mine.source, Source::User, "사용자 폴더가 플러그인보다 먼저");
        assert_eq!(mine.theme.style(Hl::Accent).fg, Some(Color::Green));
        assert_eq!(cat.get("catppuccin-mocha").unwrap().source, Source::User, "같은 이름의 내장 테마를 바꾼다");
        assert!(!cat.get("catppuccin-mocha").unwrap().theme.paints_background());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn current_theme_is_per_thread() {
        assert_eq!(hl(Hl::Accent).fg, Some(Color::Cyan));
        let (t, _) = Theme::parse("t", "[hl]\nAccent = { fg = \"red\" }").unwrap();
        set_current(Arc::new(t));
        assert_eq!(hl(Hl::Accent).fg, Some(Color::Red));
        assert_eq!(current().name, "t");
        std::thread::spawn(|| assert_eq!(hl(Hl::Accent).fg, Some(Color::Cyan), "다른 스레드는 terminal")).join().unwrap();
        set_current(Arc::new(Theme::terminal()));
    }
}
