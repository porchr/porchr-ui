//! 색 이름표와 테마 (엔진은 이름표 이름·link·색 없는 기본만 갖고, 색은 테마 플러그인이 정한다).
//! 플러그인 제작자를 위한 설명(이름표 API·테마 파일 형식)은 `docs/plugin-api.ko.md`·`docs/plugin-api.md`의 "이름표·테마·아이콘 세트"에도 있다.
//! 여기를 바꾸면 그 문서도 같이 고친다.
//!
//! - **이름표**(nvim highlight group 같은 것): 색을 쓰는 곳마다 이름이 있다. 엔진이 쓰는 이름표는 `Hl`이고 그리는 쪽은 `hl(Hl::Search)`로
//!   지금 스타일을 받는다. 플러그인은 새 이름표를 아무 이름으로나 정한다 (`porchr.hl.set`, `[A-Z][A-Za-z0-9]*`): 그리는 쪽은 [`hl_name`]
//! - **엔진 기본값**: 기본 이름표 13개(`Normal` … `Yank`)는 색 없는 꾸밈(굵게·뒤집기·흐리게)이고, 부품 이름표는 기본 이름표를 따라간다
//!   (nvim `link`). 테마가 없으면(플러그인이 없을 때, 고른 테마가 없을 때) 이것으로 그린다 (최소판)
//! - **이름표마다 이긴 정의** (위가 이긴다): 플러그인이 정한 것(`porchr.hl.set`) > 테마 파일 > 엔진 기본값 > 플러그인 기본값
//!   (`porchr.hl.set(name, { …, default = true })`: nvim `default`처럼 이미 정한 것이 있으면 건드리지 않는다. 부품 플러그인이 자기 이름표의
//!   기본값을 놓아도 테마·사용자 것을 덮지 않는다). 그래서 사용자 `init.lua`의 `porchr.hl.set`은 테마를 바꿔도 남는다
//! - **테마 파일(TOML)**:
//!   ```toml
//!   name = "catppuccin-mocha"   # 없으면 파일 이름
//!   background = "dark"         # "dark" | "light" (고르기 창에 보인다)
//!   desc = { en = "…", ko = "…" } # 선택: 고르기 창의 설명 (글 하나도 된다)
//!   [palette]                   # 선택. [hl]에서 이름으로 쓴다
//!   base = "#1e1e2e"
//!   [hl]
//!   Normal = { fg = "text", bg = "base" }
//!   CurSearch = { fg = "base", bg = "red", bold = true }
//!   TreeFolder = { link = "Info" }          # 다른 이름표를 따라간다
//!   AgentBusy = { link = "Warn", bold = false }  # 따라가면서 조금 바꾼다
//!   ```
//!   - 색: `#rrggbb`, ANSI 이름(`red`, `bright-red`, `dark-gray` …), 0~255, palette 이름, `none`(터미널 기본색)
//!   - 꾸밈: `bold` `italic` `underline` `undercurl`(밑줄로 그린다) `strikethrough` `reverse` `dim`, 밑줄 색 `sp`
//!     (`false`면 따라간 이름표의 꾸밈을 뺀다)
//!   - 적은 이름표는 기본값을 통째로 바꾼다 (nvim `nvim_set_hl`과 같다). 적지 않은 이름표는 기본값. 부품 플러그인의 이름표도 적는다
//!   - 이름표 이름이 아닌 것·모르는 색은 그 항목만 건너뛰고 알린다
//!   - `Normal`에 바탕색(bg)이 있으면 화면 전체를 그 색으로 칠한다 (터미널이 어두워도 밝은 테마를 읽을 수 있게). 떠 있는 창은 `NormalFloat`
//! - **찾는 곳** (이름이 같으면 뒤가 이긴다): 플러그인 폴더의 `themes/*.toml`(기본 테마 셋은 화면 묶음 porchr-code의 theme 플러그인)
//!   → 사용자 `~/.config/porchr/themes/*.toml` (설정 파일 옆 폴더, 읽기만 한다)
//! - **투명 (`[ui] transparent = true`):** `Normal`의 바탕색을 칠하지 않는다 (catppuccin.nvim `transparent_background`와 같은 뜻).
//!   `Normal`과 같은 바탕색을 가진 이름표(따라간 것)도 칠하지 않는다. 다른 바탕색(떠 있는 창 `NormalFloat`, 고른 줄, 찾기 칠하기)은 그대로.
//!   `transparent = "all"`이면 떠 있는 창의 바탕(`NormalFloat`과 같은 바탕색, 그것을 따라간 `Pmenu` 등)도 칠하지 않는다. 고른 줄·찾기 칠하기처럼
//!   다른 바탕색은 그대로 (catppuccin.nvim `float.transparent`와 비슷하지만 테마마다가 아니라 모든 테마에 간다. 테마 하나만이면 그 테마의
//!   `NormalFloat`에 `bg = "none"`). 떠 있는 창은 아래 칸을 지우고 그리므로 대화 글이 비쳐 보이지는 않는다.
//!   창의 불투명도는 터미널이 정한다 (Ghostty `background-opacity`): 칠한 칸에는 터미널이 투명도를 주지 않아서, 칠하지 않아야 비친다
//! - **고르는 순서:** `[ui] theme` > 플러그인 `porchr.opt.theme`(porchr-code theme 플러그인이 `terminal`로 놓는다) > 테마 없음(색 없는 기본).
//!   `theme.pick`(porchr-nvim `Space uC`)·`porchr.theme.set`은 미리 보며 고르고, 고른 것은 이 porchr-ui가 꺼질 때까지만 간다
//!   (porchr는 `~/.config`에 쓰지 않는다)
//! - 지금 테마와 플러그인 이름표는 스레드마다 하나다 (그리기는 메인 스레드에서만 한다)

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
        /// 색 이름표. 이름은 테마 파일과 플러그인 API에 그대로 쓴다 (패널 API도 같은 이름)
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
    // ── 기본 이름표 (테마가 정하는 바탕 색. 엔진 기본값은 색 없는 꾸밈: 테마가 없을 때의 최소판) ──
    /// 보통 글과 바탕. bg가 있으면 화면 전체를 칠한다
    Normal = Def::Style(s());
    /// 떠 있는 창(which-key, 고르기·목록, 알림, 확인)의 글과 바탕
    NormalFloat = link(Hl::Normal);
    /// 흐린 글: 안내, 개수, 구분점, 접힌 결과
    Dim = Def::Style(s().add_modifier(Modifier::DIM));
    /// 눈에 띄게: 포커스 테두리, 키 이름, 사용자 글
    Accent = Def::Style(s().add_modifier(B));
    /// 답을 기다림: 답 대기, 커서 ❯, 답 창, 권한 요청·질문 블록
    Attention = Def::Style(s().add_modifier(B));
    /// 잘 됨: 쉬는 세션, 끝난 도구, 허용, 더한 줄
    Ok = Def::Style(s());
    /// 진행·주의: 도는 세션·도구, 알림, 인라인 코드
    Warn = Def::Style(s());
    /// 실패·위험: 실패한 도구, 거절, 지운 줄, 연결 끊김
    Error = Def::Style(s().add_modifier(B));
    /// 묶음: 폴더, which-key 묶음, 고른 블록 막대
    Info = Def::Style(s());
    /// visual로 고른 범위
    Visual = Def::Style(s().add_modifier(Modifier::REVERSED));
    /// 찾은 곳 (hlsearch)
    Search = Def::Style(s().add_modifier(Modifier::REVERSED));
    /// 커서가 있는 찾은 곳
    CurSearch = Def::Style(s().add_modifier(Modifier::REVERSED.union(B)));
    /// 방금 복사한 곳 (잠깐)
    Yank = Def::Style(s().add_modifier(Modifier::REVERSED));

    // ── 머리줄·진행 줄·작업 줄 (화면 플러그인 porchr-code의 statusline이 그린다. `Header*`·`Permission*`·`Usage*`·`Reset*`·
    //    `Effort*`·`SearchWrap`·`AgentVerb`·`AgentDetail`·`AgentWaiting`·`AgentMode` 이름표는 그 플러그인이 기본값을 놓는다) ──
    /// 세션 상태 (트리, 고르기 창, 머리줄)
    StateIdle = link(Hl::Ok);
    StateRunning = link(Hl::Warn);
    StateWaiting = link(Hl::Attention);
    StateExited = link(Hl::Dim);
    /// 작업 줄·sub 줄의 머리, 사용량 한도 자동 이어 가기를 기다리는 줄
    AgentBusy = link(Hl::Warn);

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
    /// 턴 끝 줄 (엔진의 최소 줄과, 꾸미기 고리 turn_end의 ctx `hl`: 기본 화면 플러그인의 `✻ Worked for 30s · done 3:10 AM`.
    /// terminal 테마는 Claude Code의 흐린 회색 246). 멈춤·오류는 아래 둘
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
    /// 지금 window 안쪽 가장자리의 그림자 (window가 둘 이상일 때 나눔 줄에 닿는 쪽): 바탕색만 쓴다. 나눔 줄 바로 옆 칸. 엔진 기본은 바탕이
    /// 없어 칠하지 않는다 (바탕을 아는 팔레트 테마가 정한다)
    WinShadow = Def::Style(s());
    /// 세로 나눔 줄 옆 둘째 칸과 가로 나눔 줄 옆 한 줄 (칸이 세로로 길어 가로 줄 옆은 한 줄, 옅은 쪽)
    WinShadowFar = Def::Style(s());
    /// 플러그인 Lua 창의 커서 줄 (`cursorline = true`, 플러그인 API 3). 줄 끝까지 칠한다. 트리 커서 줄과 같은 색
    CursorLine = link(Hl::TreeCursorLine);

    // ── 답 창 ──
    AskBorder = link(Hl::Attention);
    AskSelected = link_bold(Hl::Attention);
    /// 답 창 안내 줄, 쓰기 칸 머리표
    AskHint = link(Hl::Attention);

    // ── 세션 트리 (화면 플러그인 porchr-code의 tree가 그린다. 커서 ❯ `TreeCursor`·고른 줄 `TreePicked`는 그 플러그인이
    //    `default = true`로 놓는다. 아래 셋은 엔진의 고르기 창·머리줄도 쓴다) ──
    /// 커서 줄 바탕 (트리에 포커스가 있을 때, neo-tree의 CursorLine). 줄 끝까지 칠한다. terminal 테마는 바탕을 모르니 칠하지 않는다
    /// (Visual의 반전은 칸마다 글자색이 바탕이 되어 줄무늬가 된다). 팔레트가 있는 테마가 정한다
    TreeCursorLine = Def::Style(s());
    TreeFolder = link(Hl::Info);
    /// 지금 세션 이름 (트리, 고르기 창의 "(지금)"). 폴더(`TreeFolder`)·커서(`TreeCursor`)와 다른 색으로
    TreeCurrent = link_bold(Hl::Accent);

    // ── 맥락 보드 (보드 창은 화면 플러그인 porchr-code의 board가 그린다. 칸 제목·머리표·커서 등 `Board*` 이름표는 그 플러그인이
    // 기본값을 놓는다) ──
    /// 대화 창의 보드 도구 호출 한 줄 (`보드 + 결정: …`)
    BoardTool = link(Hl::Info);

    // ── 떠 있는 창 ──
    /// which-key·목록·고르기 창 테두리 (목록·고르기 창은 굵게)
    FloatBorder = link(Hl::Accent);
    /// 떠 있는 창의 안내 줄 ("↑↓ 고르기 · Esc 닫기")
    FloatHint = link(Hl::Accent);
    /// 확인 창 테두리
    ConfirmBorder = link_bold(Hl::Error);
    /// 알림 창 테두리 (수준마다). 글은 NormalFloat. 정보 알림은 묶음 색, 주의·오류는 제목도 그 색
    Notify = link(Hl::Info);
    NotifyWarn = link(Hl::Warn);
    NotifyError = link(Hl::Error);
    /// which-key 창: 키, 묶음(+이름), 설명 (화면 묶음 porchr-code의 pickers가 그린다)
    WhichKey = link_bold(Hl::Accent);
    WhichKeyGroup = link(Hl::Info);
    WhichKeyDesc = Def::Style(s());
    /// 고르기·목록 창의 커서 ❯
    PickerCursor = link(Hl::Attention);
    /// "거르기 ›", 목록 창의 가운데 칸 (키, 테마 이름)
    PickerPrompt = link(Hl::Accent);

    // ── 찾기 줄 (화면 묶음 porchr-code의 statusline이 머리줄 자리에 그린다. 엔진 최소판은 색 없이) ──
    CmdlinePrompt = link_bold(Hl::Accent);
    /// 찾기 줄 [없음]
    NotFound = link(Hl::Error);

    // ── 자동완성 (nvim·blink.cmp와 같은 이름. 메뉴·설명 창은 화면 묶음 porchr-code의 pickers가 그린다.
    //    엔진 최소판 메뉴는 색 없이. 입력창의 흐린 글 ComplHint는 엔진) ──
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

/// 이름표 하나의 정의: 따라갈 이름표(`link`)와 그 위에 더할 꾸밈. `link`가 없으면 꾸밈이 곧 스타일.
/// 테마 파일 `[hl]`의 한 줄과 플러그인 `porchr.hl.set`이 같은 모양이다
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HlDef {
    pub link: Option<String>,
    pub style: Style,
}

impl Def {
    fn hl_def(self) -> HlDef {
        match self {
            Def::Style(s) => HlDef { link: None, style: s },
            Def::Link(h, s) => HlDef { link: Some(h.name().to_string()), style: s },
        }
    }
}

/// 이름표 이름인가: `[A-Z][A-Za-z0-9]*` (nvim 이름표처럼. 엔진 이름표와 플러그인 이름표가 같은 이름 공간)
pub fn valid_name(name: &str) -> bool {
    let mut c = name.chars();
    c.next().is_some_and(|f| f.is_ascii_uppercase()) && c.all(|x| x.is_ascii_alphanumeric())
}

/// 이름표 하나의 정의 (테마 파일의 `[hl]` 한 줄)
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    fg: Option<String>,
    bg: Option<String>,
    /// 밑줄 색 (nvim `sp`)
    sp: Option<String>,
    link: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    /// 물결 밑줄: 터미널 칸에는 밑줄로 그린다
    undercurl: Option<bool>,
    strikethrough: Option<bool>,
    reverse: Option<bool>,
    dim: Option<bool>,
}

/// 테마 설명 (고르기 창): 글 하나, 또는 언어마다 `{ en = "…", ko = "…" }`
#[derive(Debug, Clone, PartialEq)]
enum Desc {
    One(String),
    ByLang { en: String, ko: Option<String> },
}

/// 테마: 이름, 바탕 밝기, 설명과 테마 파일이 정한 이름표들. 적지 않은 이름표는 엔진 기본값(색 없는 꾸밈과 link)이나
/// 플러그인이 놓은 기본값(`porchr.hl.set` `default = true`)
#[derive(Debug, Clone)]
pub struct Theme {
    pub name: String,
    /// "dark" | "light" (고르기 창에 보인다)
    pub background: Option<String>,
    desc: Option<Desc>,
    /// 테마 파일 `[hl]`이 정한 것 (이름, 정의)
    defs: Vec<(String, HlDef)>,
    /// 이 테마와 엔진 기본값만으로 푼 엔진 이름표 (플러그인 이름표 빼고. 고르기 창 미리 보기·시험)
    styles: Vec<Style>,
}

impl Theme {
    /// 테마가 없을 때 (플러그인이 없을 때, 고른 테마가 없을 때): 엔진 기본값 그대로, 색 없는 꾸밈
    pub fn empty() -> Self {
        let mut t = Self { name: String::new(), background: None, desc: None, defs: vec![], styles: vec![] };
        t.styles = resolve(&t, &HashMap::new(), &HashMap::new(), &mut vec![]).0;
        t
    }

    /// 이 테마의 엔진 이름표 스타일 (플러그인이 놓은 이름표는 보지 않는다. 그리는 쪽은 [`hl`])
    #[cfg(test)]
    pub fn style(&self, h: Hl) -> Style {
        self.styles[h as usize]
    }

    /// 고르기 창의 설명 (지금 언어. 없으면 None)
    pub fn desc(&self) -> Option<String> {
        match self.desc.as_ref()? {
            Desc::One(s) => Some(s.clone()),
            Desc::ByLang { en, ko } => Some(match porchr_client::lang::current() {
                porchr_client::lang::Lang::Ko => ko.clone().unwrap_or_else(|| en.clone()),
                _ => en.clone(),
            }),
        }
    }

    /// 테마 파일을 읽는다. `name`은 파일에 `name`이 없을 때 쓴다. 알릴 것(건너뛴 항목)을 같이 낸다
    pub fn parse(name: &str, text: &str) -> Result<(Self, Vec<String>), String> {
        let table: toml::Table = toml::from_str(text).map_err(|e| t!("theme.not_toml", error = e).into_owned())?;
        let mut warns = vec![];
        let get_str = |k: &str| table.get(k).and_then(|v| v.as_str()).map(String::from);
        let name = get_str("name").unwrap_or_else(|| name.to_string());
        let background = get_str("background");
        let desc = match table.get("desc") {
            None => None,
            Some(toml::Value::String(s)) => Some(Desc::One(s.clone())),
            Some(toml::Value::Table(t)) => match t.get("en").and_then(|v| v.as_str()) {
                Some(en) => Some(Desc::ByLang { en: en.to_string(), ko: t.get("ko").and_then(|v| v.as_str()).map(String::from) }),
                None => {
                    warns.push(t!("theme.bad_desc").into_owned());
                    None
                }
            },
            Some(_) => {
                warns.push(t!("theme.bad_desc").into_owned());
                None
            }
        };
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
        let mut defs: Vec<(String, HlDef)> = vec![];
        if let Some(hl) = table.get("hl").and_then(|v| v.as_table()) {
            for (k, v) in hl {
                // 이름표 이름이면 무엇이든 (플러그인 이름표도: 테마가 부품 플러그인의 색을 정한다)
                if !valid_name(k) {
                    warns.push(t!("theme.bad_hl_name", name = k).into_owned());
                    continue;
                }
                let spec = match Spec::deserialize(v.clone()) {
                    Ok(s) => s,
                    Err(e) => {
                        warns.push(format!("hl.{k}: {e}"));
                        continue;
                    }
                };
                match spec_def(&spec, &palette) {
                    Ok(d) => defs.push((k.clone(), d)),
                    Err(e) => warns.push(format!("hl.{k}: {e}")),
                }
            }
        }
        for k in table.keys() {
            if !matches!(k.as_str(), "name" | "background" | "desc" | "palette" | "hl") {
                warns.push(t!("theme.unknown_key", key = k).into_owned());
            }
        }
        let mut t = Self { name, background, desc, defs, styles: vec![] };
        t.styles = resolve(&t, &HashMap::new(), &HashMap::new(), &mut warns).0;
        Ok((t, warns))
    }

    /// 화면 전체를 칠하나 (`Normal`에 바탕색이 있다)
    #[cfg(test)]
    pub fn paints_background(&self) -> bool {
        self.style(Hl::Normal).bg.is_some_and(|c| c != Color::Reset)
    }
}

fn spec_def(spec: &Spec, palette: &HashMap<String, Color>) -> Result<HlDef, String> {
    let mut st = Style::new();
    if let Some(c) = &spec.fg {
        st = st.fg(parse_color(c, palette)?);
    }
    if let Some(c) = &spec.bg {
        st = st.bg(parse_color(c, palette)?);
    }
    if let Some(c) = &spec.sp {
        st = st.underline_color(parse_color(c, palette)?);
    }
    for (flag, m) in [
        (spec.bold, Modifier::BOLD),
        (spec.italic, Modifier::ITALIC),
        (spec.underline, Modifier::UNDERLINED),
        (spec.undercurl, Modifier::UNDERLINED),
        (spec.strikethrough, Modifier::CROSSED_OUT),
        (spec.reverse, Modifier::REVERSED),
        (spec.dim, Modifier::DIM),
    ] {
        match flag {
            Some(true) => st = st.add_modifier(m),
            Some(false) => st = st.remove_modifier(m),
            None => {}
        }
    }
    match &spec.link {
        Some(l) if valid_name(l) => Ok(HlDef { link: Some(l.clone()), style: st }),
        Some(l) => Err(t!("theme.unknown_link", name = l).into_owned()),
        None => Ok(HlDef { link: None, style: st }),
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

/// 이름표마다 이긴 정의 (위가 이긴다): 플러그인이 정한 것(`porchr.hl.set`) > 테마 파일 > 엔진 기본값 > 플러그인 기본값
/// (`default = true`: nvim `default`처럼 이미 정한 것이 있으면 건드리지 않는다)
fn winners(theme: &Theme, set: &HashMap<String, HlDef>, defaults: &HashMap<String, HlDef>) -> HashMap<String, HlDef> {
    let mut defs: HashMap<String, HlDef> = defaults.clone();
    for h in Hl::ALL {
        defs.insert(h.name().to_string(), h.default_def().hl_def());
    }
    for (k, d) in &theme.defs {
        defs.insert(k.clone(), d.clone());
    }
    for (k, d) in set {
        defs.insert(k.clone(), d.clone());
    }
    defs
}

/// link를 따라가 스타일로 푼다: (엔진 이름표 스타일, 엔진 밖 이름표 스타일). 따라갈 이름표가 없으면 꾸밈 없는 바탕에 더한다.
/// 고리가 있으면 알리고 그 이름표는 꾸밈 없는 스타일
fn resolve(theme: &Theme, set: &HashMap<String, HlDef>, defaults: &HashMap<String, HlDef>, warns: &mut Vec<String>) -> (Vec<Style>, HashMap<String, Style>) {
    fn go(name: &str, defs: &HashMap<String, HlDef>, memo: &mut HashMap<String, Style>, depth: usize, warns: &mut Vec<String>) -> Style {
        if let Some(s) = memo.get(name) {
            return *s;
        }
        let st = match defs.get(name) {
            None => Style::new(),
            Some(HlDef { link: None, style }) => *style,
            Some(HlDef { link: Some(_), .. }) if depth > 64 => {
                warns.push(t!("theme.link_cycle", name = name).into_owned());
                Style::new()
            }
            Some(HlDef { link: Some(l), style }) => go(l, defs, memo, depth + 1, warns).patch(*style),
        };
        memo.insert(name.to_string(), st);
        st
    }
    let defs = winners(theme, set, defaults);
    let mut memo = HashMap::new();
    let engine = Hl::ALL.iter().map(|h| go(h.name(), &defs, &mut memo, 0, warns)).collect();
    let mut names: Vec<&String> = defs.keys().filter(|k| Hl::from_name(k).is_none()).collect();
    names.sort();
    let extra = names.into_iter().map(|k| (k.clone(), go(k, &defs, &mut memo, 0, warns))).collect();
    (engine, extra)
}

/// 플러그인이 놓은 이름표 (`porchr.hl.set`): 정한 것과 기본값(`default = true`). 읽는 동안 정한 플러그인을 적어 두고, 그 플러그인이
/// 고장 나면 그것이 정한 것만 되돌린다 (덮은 앞 플러그인의 것은 되살린다)
/// 정의와 정한 플러그인 (읽는 동안만 안다)
type Owned = (HlDef, Option<usize>);

#[derive(Default)]
struct PluginHls {
    set: HashMap<String, Owned>,
    defaults: HashMap<String, Owned>,
    /// 읽는 플러그인이 덮은 앞의 것: (기본값인가, 이름, 앞의 것)
    replaced: Vec<(bool, String, Option<Owned>)>,
    loading: Option<usize>,
}

/// 지금 그리는 이름표 스타일 (테마 + 플러그인 이름표를 푼 것). 테마·이름표가 바뀌면 다시 푼다
struct Resolved {
    theme: Arc<Theme>,
    engine: Vec<Style>,
    extra: HashMap<String, Style>,
}

thread_local! {
    static CURRENT: RefCell<Arc<Theme>> = RefCell::new(default_theme());
    static TRANSPARENT: Cell<Transparent> = const { Cell::new(Transparent::Off) };
    static PLUGIN: RefCell<PluginHls> = RefCell::new(PluginHls::default());
    static RESOLVED: RefCell<Option<std::rc::Rc<Resolved>>> = const { RefCell::new(None) };
    /// 테마·이름표가 바뀔 때마다 하나씩 는다 (그린 Markdown 캐시를 비울 때를 안다)
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

/// 처음 테마: 없음 (색 없는 기본). 단위 시험은 porchr-code의 `terminal` 테마로 시작한다 (지금 화면과 같은 색을 맞대게)
#[cfg(not(test))]
fn default_theme() -> Arc<Theme> {
    Arc::new(Theme::empty())
}

#[cfg(test)]
fn default_theme() -> Arc<Theme> {
    test_terminal()
}

/// 시험: 화면 묶음 porchr-code의 theme 플러그인 폴더 (옆 저장소. 다른 곳이면 `PORCHR_CODE_DIR`로 알려 준다)
#[cfg(test)]
pub fn code_theme_dir() -> PathBuf {
    let root = match std::env::var_os("PORCHR_CODE_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../porchr-code")),
    };
    let dir = root.join("theme/themes");
    assert!(dir.is_dir(), "porchr-code가 없다: {} (PORCHR_CODE_DIR로 위치를 알려 준다)", dir.display());
    dir
}

/// 시험: porchr-code의 `terminal` 테마
#[cfg(test)]
pub fn test_terminal() -> Arc<Theme> {
    let text = std::fs::read_to_string(code_theme_dir().join("terminal.toml")).expect("terminal.toml");
    let (t, w) = Theme::parse("terminal", &text).expect("terminal.toml을 읽어야 한다");
    assert!(w.is_empty(), "{w:?}");
    Arc::new(t)
}

fn resolved() -> std::rc::Rc<Resolved> {
    RESOLVED.with(|r| {
        if let Some(x) = r.borrow().as_ref() {
            return x.clone();
        }
        let theme = current();
        let (engine, extra) = PLUGIN.with(|p| {
            let p = p.borrow();
            let set = p.set.iter().map(|(k, (d, _))| (k.clone(), d.clone())).collect();
            let defaults = p.defaults.iter().map(|(k, (d, _))| (k.clone(), d.clone())).collect();
            resolve(&theme, &set, &defaults, &mut vec![])
        });
        let x = std::rc::Rc::new(Resolved { theme, engine, extra });
        *r.borrow_mut() = Some(x.clone());
        x
    })
}

fn changed() {
    RESOLVED.with(|r| *r.borrow_mut() = None);
    GENERATION.set(GENERATION.get() + 1);
}

/// `[ui] transparent`: 칠하지 않는 바탕
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transparent {
    /// 다 칠한다 (기본)
    #[default]
    Off,
    /// `true`: `Normal`과 같은 바탕색
    Normal,
    /// `"all"`: 떠 있는 창 바탕(`NormalFloat`과 같은 바탕색)도
    All,
}

/// 투명이면 `Normal`과 같은 바탕색(`"all"`이면 `NormalFloat`과 같은 바탕색도)은 터미널 기본 바탕으로
fn see_through(st: Style, r: &Resolved) -> Style {
    let bg = |h: Hl| r.engine[h as usize].bg;
    let clear = match (TRANSPARENT.get(), st.bg) {
        (_, None) | (Transparent::Off, _) => false,
        (Transparent::Normal, b) => b == bg(Hl::Normal),
        (Transparent::All, b) => b == bg(Hl::Normal) || b == bg(Hl::NormalFloat),
    };
    if clear {
        st.bg(Color::Reset)
    } else {
        st
    }
}

/// 지금 테마에서 이름표의 스타일. 투명이면 `Normal`과 같은 바탕색은 터미널 기본 바탕으로 (`see_through`)
pub fn hl(h: Hl) -> Style {
    let r = resolved();
    see_through(r.engine[h as usize], &r)
}

/// 이름으로 이름표 스타일 (플러그인 Lua 창의 조각, 플러그인 이름표도). 모르는 이름은 꾸밈 없이
pub fn hl_name(name: &str) -> Style {
    if let Some(h) = Hl::from_name(name) {
        return hl(h);
    }
    let r = resolved();
    see_through(r.extra.get(name).copied().unwrap_or_default(), &r)
}

/// 이름표 이름 모두 (엔진 + 테마 파일 + 플러그인, 이름 순): `porchr.hl.list()`
pub fn names() -> Vec<String> {
    let r = resolved();
    let mut v: Vec<String> = Hl::ALL.iter().map(|h| h.name().to_string()).chain(r.extra.keys().cloned()).collect();
    v.sort();
    v
}

/// 이름표의 이긴 정의와 푼 스타일 (`porchr.hl.get`). 모르는 이름이면 None
pub fn lookup(name: &str) -> Option<(HlDef, Style)> {
    let r = resolved();
    let def = PLUGIN.with(|p| {
        let p = p.borrow();
        let set = p.set.iter().map(|(k, (d, _))| (k.clone(), d.clone())).collect();
        let defaults = p.defaults.iter().map(|(k, (d, _))| (k.clone(), d.clone())).collect();
        winners(&r.theme, &set, &defaults).remove(name)
    })?;
    Some((def, hl_name(name)))
}

/// 플러그인이 이름표를 정한다 (`porchr.hl.set`). `default`면 이미 정한 것이 없을 때만 (엔진·테마·앞 플러그인의 것을 덮지 않는다)
pub fn plugin_set(name: &str, def: HlDef, default: bool) -> Result<(), String> {
    if !valid_name(name) {
        return Err(t!("theme.bad_hl_name", name = name).into_owned());
    }
    if def.link.as_deref().is_some_and(|l| !valid_name(l)) {
        return Err(t!("theme.unknown_link", name = def.link.unwrap_or_default()).into_owned());
    }
    PLUGIN.with(|p| {
        let mut p = p.borrow_mut();
        let owner = p.loading;
        let old = if default {
            if p.defaults.contains_key(name) {
                return;
            }
            p.defaults.insert(name.to_string(), (def, owner))
        } else {
            p.set.insert(name.to_string(), (def, owner))
        };
        // 읽는 동안 앞 플러그인의 것을 덮으면 남겨 둔다 (이 플러그인이 고장 나면 되살린다)
        if let Some(i) = owner {
            if old.as_ref().is_none_or(|(_, o)| *o != Some(i)) && !p.replaced.iter().any(|(d, n, _)| *d == default && n == name) {
                p.replaced.push((default, name.to_string(), old));
            }
        }
    });
    changed();
    Ok(())
}

/// 플러그인 하나를 읽기 시작한다 / 다 읽었다 (plugin.rs `load_each`)
pub fn plugin_begin(i: Option<usize>) {
    PLUGIN.with(|p| {
        let mut p = p.borrow_mut();
        p.loading = i;
        p.replaced.clear();
    });
}

/// 읽다가 고장 난 플러그인이 정한 이름표를 되돌린다
pub fn plugin_drop(i: usize) {
    PLUGIN.with(|p| {
        let mut p = p.borrow_mut();
        p.set.retain(|_, (_, o)| *o != Some(i));
        p.defaults.retain(|_, (_, o)| *o != Some(i));
        for (default, name, old) in std::mem::take(&mut p.replaced) {
            if let Some(old) = old {
                let m = if default { &mut p.defaults } else { &mut p.set };
                m.insert(name, old);
            }
        }
    });
    changed();
}

/// 테마·이름표가 바뀐 횟수 (그린 Markdown 캐시를 비울 때)
pub fn generation() -> u64 {
    GENERATION.get()
}

/// `[ui] transparent` (켤 때 main.rs가 한 번). 테마를 바꿔도 그대로 간다
pub fn set_transparent(t: Transparent) {
    TRANSPARENT.set(t);
}

pub fn current() -> Arc<Theme> {
    CURRENT.with(|c| c.borrow().clone())
}

/// 테마를 처음 것(엔진의 색 없는 기본)으로: 다시 읽은 플러그인에 테마가 없을 때
pub fn reset_current() {
    set_current(default_theme());
}

/// 지금 테마를 바꾼다. 그린 Markdown 캐시는 부르는 쪽이 비운다 (`UiState::set_theme`)
pub fn set_current(t: Arc<Theme>) {
    CURRENT.with(|c| *c.borrow_mut() = t);
    changed();
}

/// 플러그인 이름표를 모두 지운다: 플러그인을 다시 읽을 때 (`porchr.reload()`: 새 Lua 상태가 다시 정한다). 시험도 쓴다
/// (스레드마다 따로라 시험 하나 안에서만)
pub fn reset_plugin_hls() {
    PLUGIN.with(|p| *p.borrow_mut() = PluginHls::default());
    changed();
}

/// 테마가 어디서 왔나
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// 플러그인 이름
    Plugin(String),
    /// 사용자 폴더 (`~/.config/porchr/themes/`)
    User,
}

impl Source {
    pub fn label(&self) -> String {
        match self {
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

/// 쓸 수 있는 테마들 (이름 순, 플러그인의 기본 테마가 맨 앞). porchr-ui 안에는 테마가 없다: 테마 플러그인의 `themes/`와 사용자 폴더
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub entries: Vec<Entry>,
}

impl Catalog {
    /// 플러그인 폴더(`<플러그인>/themes/`) → 사용자 폴더 순으로 읽는다. 이름이 같으면 뒤가 이긴다. 이름 순. 알릴 것을 같이 낸다
    pub fn load(plugin_dirs: &[(String, PathBuf)], user_dir: &Path) -> (Self, Vec<String>) {
        let mut warns = vec![];
        let mut cat = Self::default();
        for (plugin, dir) in plugin_dirs {
            cat.read_dir(dir, Source::Plugin(plugin.clone()), &mut warns);
        }
        cat.read_dir(user_dir, Source::User, &mut warns);
        cat.entries.sort_by(|a, b| a.theme.name.cmp(&b.theme.name));
        (cat, warns)
    }

    /// 이 테마를 맨 앞으로 (플러그인이 놓은 기본 테마 `porchr.opt.theme`: 고르기 창의 첫 줄)
    pub fn put_first(&mut self, name: &str) {
        if let Some(i) = self.entries.iter().position(|e| e.theme.name == name) {
            let e = self.entries.remove(i);
            self.entries.insert(0, e);
        }
    }

    /// 처음 목록: 비었다 (main.rs가 플러그인을 읽은 뒤 채운다). 단위 시험은 porchr-code의 테마 셋
    pub fn initial() -> Self {
        #[cfg(test)]
        return Self::for_tests();
        #[cfg(not(test))]
        Self::default()
    }

    /// 시험: porchr-code의 테마 셋 (`terminal`이 맨 앞, porchr-code theme 플러그인이 기본으로 놓는 것처럼)
    #[cfg(test)]
    pub fn for_tests() -> Self {
        let (mut c, w) = Self::load(&[("porchr-code.theme".into(), code_theme_dir())], Path::new("/없는/폴더"));
        assert!(w.is_empty(), "{w:?}");
        c.put_first("terminal");
        c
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
        let t = test_terminal();
        assert_eq!(t.style(Hl::Normal), Style::new());
        assert_eq!(t.style(Hl::Dim).fg, Some(Color::DarkGray));
        assert_eq!(t.style(Hl::Search), Style::new().bg(Color::Yellow).fg(Color::Black));
        assert_eq!(t.style(Hl::CurSearch).bg, Some(Color::LightRed));
        // 따라가는 이름표: 기본 이름표 색 + 더한 꾸밈
        assert_eq!(t.style(Hl::AskSelected), Style::new().fg(Color::Magenta).add_modifier(Modifier::BOLD));
        assert_eq!(t.style(Hl::Thinking), Style::new().fg(Color::DarkGray).add_modifier(Modifier::ITALIC));
        assert_eq!(t.style(Hl::NormalFloat), Style::new());
        assert!(!t.paints_background());
        assert!(Hl::Yank.is_base() && !Hl::TreeFolder.is_base());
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
            AskSelected = { link = "Warn", bold = false, italic = true }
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
        let aw = t.style(Hl::AskSelected);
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
            lower = { fg = "red" }
            Warn = { fg = "nocolor" }
            Ok = { fg = "red", blink = true }
            Error = { link = "Nope" }
            Dim = { link = "no-name" }
            Info = { link = "Accent" }
            Accent = { link = "Info" }
        "##;
        let (t, w) = Theme::parse("x", src).unwrap();
        assert_eq!(t.name, "고장");
        let all = w.join("\n");
        for needle in ["palette.x", "이름표 이름이 아니다 (대문자 하나, 그다음 영문자·숫자): lower", "hl.Warn", "hl.Ok", "hl.Dim", "모르는 키: colour", "고리"] {
            assert!(all.contains(needle), "{needle}가 알림에 있어야 한다:\n{all}");
        }
        // 엔진이 모르는 이름도 이름표 이름이면 받는다 (부품 플러그인의 이름표), 그것을 따라갈 수도 있다
        assert!(!all.contains("Nope") && !all.contains("hl.Error"), "{all}");
        assert_eq!(t.style(Hl::Error).fg, Some(Color::Red), "Error = link Nope(빨강)");
        assert_eq!(t.style(Hl::Warn), Theme::empty().style(Hl::Warn), "잘못된 항목은 엔진 기본값");
        assert!(Theme::parse("x", "이건 = toml 이 아니다 [").is_err());
    }

    #[test]
    fn code_themes_parse_cleanly_and_paint_background() {
        // 테마는 화면 묶음 porchr-code의 theme 플러그인에 있다 (porchr-ui 안에는 없다)
        let cat = Catalog::for_tests();
        assert_eq!(cat.names(), vec!["terminal", "catppuccin-latte", "catppuccin-mocha"]);
        assert!(cat.entries.iter().all(|e| e.source == Source::Plugin("porchr-code.theme".into())));
        for name in ["catppuccin-mocha", "catppuccin-latte"] {
            let t = &cat.get(name).unwrap().theme;
            assert!(t.paints_background(), "{name}");
            assert!(t.style(Hl::NormalFloat).bg.is_some(), "{name}");
            assert!(matches!(t.style(Hl::Search).bg, Some(Color::Rgb(..))), "{name}");
        }
        assert_eq!(cat.get("catppuccin-mocha").unwrap().theme.background.as_deref(), Some("dark"));
        assert_eq!(cat.get("catppuccin-latte").unwrap().theme.background.as_deref(), Some("light"));
        assert_eq!(cat.get("terminal").unwrap().theme.desc().as_deref(), Some("터미널 색을 따른다 (ANSI 16색)"));
        assert!(Catalog::default().entries.is_empty(), "플러그인이 없으면 테마도 없다");
    }

    /// porchr-code로 옮긴 테마 셋은 porchr-ui 안에 있던 때와 이름표마다 같은 스타일이다 (`fixtures/theme-snapshot.tsv`:
    /// 옮기기 전 판으로 뜬 테마 × 이름표 × 스타일). 테마 색을 일부러 바꾸면 그 줄도 같이 고친다
    #[test]
    fn code_themes_match_the_old_builtin_snapshot() {
        let cat = Catalog::for_tests();
        let snap = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/theme-snapshot.tsv")).unwrap();
        let mut n = 0;
        let mut moved = std::collections::BTreeSet::new();
        for line in snap.lines() {
            let mut f = line.splitn(3, '\t');
            let (theme, name, want) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
            let t = &cat.get(theme).unwrap_or_else(|| panic!("{theme} 테마가 없다")).theme;
            // 부품 플러그인으로 옮긴 이름표는 그 플러그인을 읽고 맞댄다 (트리: code_tree_tests.rs, 보드: code_board_tests.rs, 상태 줄:
            // code_statusline_tests.rs)
            let Some(h) = Hl::from_name(name) else {
                moved.insert(name);
                continue;
            };
            assert_eq!(format!("{:?}", t.style(h)), want, "{theme} {name}");
            n += 1;
        }
        assert_eq!(n, 3 * Hl::ALL.len(), "테마 셋 × 이름표 모두");
        assert_eq!(
            moved.into_iter().collect::<Vec<_>>(),
            [
                "AgentDetail", "AgentMode", "AgentVerb", "AgentWaiting", "BoardCursor", "BoardCustom", "BoardDecision", "BoardDetail", "BoardDone", "BoardNote",
                "BoardQuestion", "BoardSection", "BoardTodo", "BoardTurn", "EffortHigh", "EffortLow", "EffortMax", "EffortMedium", "HeaderAlert", "HeaderText",
                "HeaderTitle", "PermissionAcceptEdits", "PermissionAuto", "PermissionDanger", "PermissionDefault", "PermissionPlan", "ResetFar", "ResetMid",
                "ResetSoon", "SearchWrap", "TreeCursor", "TreePicked", "UsageHigh",
            ],
            "엔진에서 뺀 이름표"
        );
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
        let (cat, w) = Catalog::load(&[("porchr-nvim".into(), pd), ("porchr-code.theme".into(), code_theme_dir())], &ud);
        assert!(w.iter().any(|x| x.contains("broken.toml")), "{w:?}");
        assert_eq!(cat.names(), vec!["catppuccin-latte", "catppuccin-mocha", "mine", "terminal"], "이름 순");
        let mine = cat.get("mine").unwrap();
        assert_eq!(mine.source, Source::User, "사용자 폴더가 플러그인보다 먼저");
        assert_eq!(mine.theme.style(Hl::Accent).fg, Some(Color::Green));
        assert_eq!(cat.get("catppuccin-mocha").unwrap().source, Source::User, "같은 이름의 플러그인 테마를 바꾼다");
        assert!(!cat.get("catppuccin-mocha").unwrap().theme.paints_background());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn no_theme_is_the_colorless_engine_look() {
        // 테마가 없으면 엔진 기본값: 색 없는 꾸밈 (최소판)
        let t = Theme::empty();
        for h in Hl::ALL {
            let st = t.style(*h);
            let colors = [st.fg, st.bg].into_iter().flatten().filter(|c| *c != Color::Reset).count();
            assert_eq!(colors, 0, "{h:?}: {st:?}");
        }
        assert!(t.style(Hl::Dim).add_modifier.contains(Modifier::DIM));
        assert!(t.style(Hl::Visual).add_modifier.contains(Modifier::REVERSED));
        assert!(t.style(Hl::Search).add_modifier.contains(Modifier::REVERSED));
        assert!(t.style(Hl::Accent).add_modifier.contains(Modifier::BOLD));
        assert_eq!(t.style(Hl::Thinking), Style::new().add_modifier(Modifier::DIM | Modifier::ITALIC), "부품 이름표는 기본 이름표를 따라간다");
        assert!(t.desc().is_none() && t.name.is_empty());
    }

    #[test]
    fn current_theme_is_per_thread() {
        assert_eq!(hl(Hl::Accent).fg, Some(Color::Cyan));
        let (t, _) = Theme::parse("t", "[hl]\nAccent = { fg = \"red\" }").unwrap();
        set_current(Arc::new(t));
        assert_eq!(hl(Hl::Accent).fg, Some(Color::Red));
        assert_eq!(current().name, "t");
        std::thread::spawn(|| assert_eq!(hl(Hl::Accent).fg, Some(Color::Cyan), "다른 스레드는 terminal")).join().unwrap();
        set_current(test_terminal());
    }
}
