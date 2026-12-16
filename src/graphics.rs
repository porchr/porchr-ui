//! 그림 (kitty graphics protocol)의 터미널 쪽: 그리는 길을 고르고, 그림 자료를 보내고, 프레임마다 놓기를 맞춘다.
//! 플러그인 API(`porchr.image`)와 그림 파일 읽기는 image_api.rs, 어느 칸에 그림이 보이나(덮인 칸 빼기)는 view.rs다.
//!
//! - **그리는 길 (`Mode`):** `Kitty` = 터미널에 바로 놓는다 (`a=p`, 커서 자리에, z가 음수면 글 아래). `Tmux` = tmux 안: tmux는 그림을
//!   모르니 그림 자료만 passthrough(`ESC P tmux; … ESC \`)로 바깥 터미널에 보내고, 화면에는 유니코드 자리 글자(U+10EEEE + 줄·칸 결합
//!   문자, 글자색 = 그림 번호)를 글처럼 쓴다. tmux가 글자처럼 옮기고 지운다 (스크롤·창 바꾸기). 그래서 같은 칸에 글을 둘 수 없다.
//!   `None` = 못 그린다: 글 위 그림 자리는 빈 칸 (빈 상자), 글 아래 그림은 그리지 않는다
//! - **켜기:** `[ui] images = "auto"(기본) | "always" | "never"`. auto는 tmux 밖이면 켤 때 터미널에 묻는다 (`a=q` 물음, XTVERSION, DA1:
//!   DA1 답보다 먼저 그림 답이 오면 그린다. DA1이 올 때까지 2초까지 기다리고(먼 ssh), 그동안 친 키는 버리지 않고 키 읽기가 먼저 낸다).
//!   tmux 안에서는 묻지 않는다: 답이 키로 바뀌어 그 클라이언트의 활성 패인(다른 패인일 수 있다)에
//!   들어간다. 대신 tmux에 `allow-passthrough`(on·all)와 바깥 터미널 이름(`client_termtype`: 자리 글자를 그리는 Ghostty 1.4·kitty 0.28
//!   이상)을 읽는다. always는 묻지 않고 tmux 안이면 `Tmux`, 밖이면 `Kitty`
//! - **tmux 안에서 보내기:** `allow-passthrough on`이면 tmux는 숨은 패인(다른 창·확대한 다른 패인)의 passthrough를, `on`·`all` 모두
//!   copy-mode·choose-tree 중인 패인의 passthrough를 버린다. 그래서 그림 명령(보내기·지우기)은 이 패인이 보낼 수 있을 때 낸다 (못
//!   냈으면 1초마다 다시 본다). 크기가 바뀌거나, 포커스가 들어왔는데 붙은 클라이언트가 바뀌었으면(다른 터미널에서 다시 붙기: tmux는
//!   그 창의 활성 패인에만 알린다) 다시 보낸다
//! - **tmux가 버린 출력:** 클라이언트로 나갈 출력이 한도(가로×세로×8바이트)를 넘으면 tmux는 버퍼를 통째로 버리고 100ms 단위로 막는다
//!   (3.5a `tty.c` `tty_block_maybe`, 막힌 동안 오는 것도 버린다). 글은 막힘이 풀린 뒤 tmux가 다시 그리지만 passthrough는 다시 보내지
//!   않는다. 그래서 한 프레임의 그림 명령은 칸보다 먼저 쓰고 (passthrough가 쌓여 있는 동안은 tmux가 버리지 않는다: `TTY_NOBLOCK`),
//!   그림 명령을 보낸 뒤 이 패인을 보는 클라이언트의 버린 양(`#{client_discarded}`)을 읽어, 늘었으면 더 늘지 않게 된 뒤 모두 다시 보낸다
//! - **tmux 안 글 아래 그림 (자리 글자 닻 + 상대 놓기):** 바로 놓으면 tmux가 그림을 몰라 창 바꾸기·copy-mode·여러 클라이언트에서
//!   남거나 어긋난다. 그래서 1x1 투명 그림을 자리 글자 놓기(`U=1`)로 올리고 화면의 빈 칸 하나에 그 자리 글자(닻)를 글처럼 쓴다. 진짜
//!   그림은 닻의 상대 놓기(`P=닻,Q=1,H=,V=`)로 보이는 직사각형마다 놓는다. 바깥 터미널은 닻 칸이 화면에 있을 때만 그 칸을 기준으로
//!   그리니, 창 바꾸기·copy-mode·떼기/붙기·패인 옮기기 때 tmux가 닻을 옮기거나 지우면 그림도 따른다. 닻 칸은 그 프레임의 빈 칸에서
//!   고른다 (view.rs: 떠 있는 창이 덮으면 옮기고 다시 놓는다). 상대 놓기를 아는 바깥 터미널만 (Ghostty 1.4.0, kitty 0.31.0 이상)
//! - **번호:** 그림 번호의 맨 위 바이트는 프로세스마다 다르다 (tmux 안 여러 패인의 porchr-ui가 바깥 터미널 하나의 그림 번호를 같이
//!   쓴다). 자리 글자는 아래 바이트를 256색 글자색으로, 맨 위 바이트를 셋째 결합 문자로 싣는다 (tmux가 24비트 색을 줄여도 번호가 남게)
//! - **화면 지우기:** Ghostty 1.4.0은 `ESC [2J`에 보이는 놓기와, 놓기가 없어진 그림 자료를 지운다 (kitty도 놓기가 없는 자료를 지운다).
//!   둘 다 가상 놓기(`U=1`)는 남긴다. 그래서 그 둘이면(`Gfx::keep`) 자리 글자가 가리키지 않는 자료에도 가상 놓기를 하나 붙여 두고, ratatui가
//!   크기 바뀜에 화면을 지우면(`clear`) 놓기만 다시 한다. 다른 터미널은 자료를 다시 보내고 다시 놓는다. tmux 안에서는 크기 바뀜·포커스 때
//!   붙은 클라이언트가 바뀌었으면(다른 터미널에서 다시 붙기) 모두 다시 보낸다
//! - 명령마다 `q=2` (터미널이 답하지 않게: 답은 키 입력으로 들어온다)

use ratatui::backend::{Backend, ClearType, WindowSize};
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Rect, Size};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, Write};
use std::sync::{Arc, Mutex};

/// `[ui] images`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Auto,
    Always,
    Never,
}

impl Setting {
    pub fn parse(v: &str) -> Option<Setting> {
        match v {
            "auto" => Some(Setting::Auto),
            "always" => Some(Setting::Always),
            "never" => Some(Setting::Never),
            _ => None,
        }
    }
}

/// 그리는 길 (모듈 설명)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    Kitty,
    Tmux,
    #[default]
    None,
}

impl Mode {
    /// 플러그인에 보이는 이름 (`porchr.image.support().mode`)
    pub fn name(self) -> &'static str {
        match self {
            Mode::Kitty => "kitty",
            Mode::Tmux => "tmux",
            Mode::None => "none",
        }
    }

}

/// 켤 때 고른 길과 글 아래(z < 0)에 그릴 수 있나 (`porchr.image.support()`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Support {
    pub mode: Mode,
    /// `Kitty`는 늘, `Tmux`는 바깥 터미널이 상대 놓기를 알 때 (모듈 설명), `None`은 아니다
    pub under_text: bool,
}

impl Support {
    pub fn new(mode: Mode, under_text: bool) -> Support {
        Support { mode, under_text: under_text && mode != Mode::None }
    }
}

/// 켤 때 고른 길 (플러그인을 읽기 전에 정한다: 읽는 동안 `porchr.image.support()`가 본다)
static SUPPORT: Mutex<Support> = Mutex::new(Support { mode: Mode::None, under_text: false });

pub fn support() -> Support {
    *SUPPORT.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_support(s: Support) {
    *SUPPORT.lock().unwrap_or_else(|e| e.into_inner()) = s;
}

/// 칸 하나의 픽셀 크기 (켤 때와 크기가 바뀔 때 main.rs가 적는다. 0이면 모른다)
static CELL: Mutex<(u16, u16)> = Mutex::new((0, 0));

pub fn cell() -> (u16, u16) {
    *CELL.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_cell(c: (u16, u16)) {
    *CELL.lock().unwrap_or_else(|e| e.into_inner()) = c;
}

/// 읽은 그림 (image_api.rs가 만든다). 크기·프레임 수는 읽을 때 파일 머리에서, 프레임(프레임마다 PNG와 다음 프레임까지의 시간)은 GIF·JPEG·WebP면
/// 뒤 스레드가 푼 뒤에 든다 (그동안 그 그림은 그리지 않는다: 칸은 비어 보인다)
#[derive(Debug)]
pub struct Picture {
    /// 프로세스 안에서 하나뿐인 번호
    pub uid: u64,
    pub path: String,
    pub width: u32,
    pub height: u32,
    /// 프레임 수 (읽을 때 센다)
    pub count: usize,
    /// 푼 프레임. 푸는 동안 비어 있고, 못 풀었으면 까닭 글
    frames: std::sync::OnceLock<Result<Vec<Frame>, String>>,
}

impl Picture {
    /// 프레임이 다 든 그림
    pub fn ready(uid: u64, path: String, width: u32, height: u32, frames: Vec<Frame>) -> Picture {
        let count = frames.len();
        Picture { uid, path, width, height, count, frames: std::sync::OnceLock::from(Ok(frames)) }
    }

    /// 프레임을 뒤에서 푸는 그림 ([`Picture::fill`]로 든다)
    pub fn pending(uid: u64, path: String, width: u32, height: u32, count: usize) -> Picture {
        Picture { uid, path, width, height, count, frames: std::sync::OnceLock::new() }
    }

    /// 푼 프레임 (푸는 중이거나 못 풀었으면 None: 그리지 않는다)
    pub fn frames(&self) -> Option<&[Frame]> {
        self.frames.get().and_then(|r| r.as_deref().ok())
    }

    /// 그릴 수 있다 (프레임이 다 들었다)
    pub fn ready_to_draw(&self) -> bool {
        self.frames().is_some()
    }

    /// 못 풀었다 (그 그림의 놓기는 없는 것처럼: 칸·대화 창 상자 자리를 차지하지 않는다)
    pub fn failed(&self) -> bool {
        self.frames.get().is_some_and(|r| r.is_err())
    }

    /// 못 푼 까닭 (엔진은 풀 때 알린다: image_api.rs `take_failures`)
    #[cfg(test)]
    pub fn error(&self) -> Option<&str> {
        self.frames.get().and_then(|r| r.as_ref().err()).map(String::as_str)
    }

    /// 뒤에서 푼 결과를 넣는다 (한 번만)
    pub fn fill(&self, r: Result<Vec<Frame>, String>) {
        let _ = self.frames.set(r);
    }
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub png: Vec<u8>,
    pub delay_ms: u32,
}

/// 그림에서 쓰는 곳 (픽셀)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Src {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Src {
    pub fn full(w: u32, h: u32) -> Src {
        Src { x: 0, y: 0, w, h }
    }
}

/// 상자에 그림을 맞추는 법 (`fit`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    /// 그림 전체가 상자 안에 들어가게 (비율 그대로, 가운데)
    #[default]
    Contain,
    /// 상자를 채우게 늘인다 (비율이 바뀐다)
    Fill,
    /// 상자를 채우게 (비율 그대로, 넘치는 곳은 가운데를 남기고 자른다)
    Cover,
}

impl Fit {
    pub fn parse(v: &str) -> Option<Fit> {
        match v {
            "contain" => Some(Fit::Contain),
            "fill" => Some(Fit::Fill),
            "cover" => Some(Fit::Cover),
            _ => None,
        }
    }
}

/// `Tmux`에서 글 위 그림을 보내는 모양: 그대로, 쓰는 곳을 잘라 상자 픽셀로 늘이기(fill·cover), 비율을 지켜 상자 픽셀 안으로 줄이기
/// (상자보다 큰 contain)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    Whole,
    Cut(Src),
    Shrink,
}

/// 칸 하나의 픽셀 크기를 모를 때 (터미널이 알려 주지 않는다): 흔한 1:2
pub const DEFAULT_CELL: (u16, u16) = (10, 20);

/// 상자에 맞춘 그림: 상자 안 자리(칸)와 크기(칸), 그림에서 쓰는 곳(픽셀)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fitted {
    pub dx: u16,
    pub dy: u16,
    pub cols: u16,
    pub rows: u16,
    pub src: Src,
}

/// `cols`×`rows` 칸 상자에 `iw`×`ih` 픽셀 그림을 맞춘다. `cell`은 칸의 픽셀 크기 (0이면 `DEFAULT_CELL`)
pub fn fit(how: Fit, cols: u16, rows: u16, cell: (u16, u16), iw: u32, ih: u32) -> Fitted {
    let full = Src::full(iw, ih);
    if cols == 0 || rows == 0 || iw == 0 || ih == 0 {
        return Fitted { dx: 0, dy: 0, cols: 0, rows: 0, src: full };
    }
    let (cw, ch) = if cell.0 == 0 || cell.1 == 0 { DEFAULT_CELL } else { cell };
    let (cw, ch) = (cw as f64, ch as f64);
    let (bw, bh) = (cols as f64 * cw, rows as f64 * ch);
    let (fw, fh) = (iw as f64, ih as f64);
    match how {
        Fit::Fill => Fitted { dx: 0, dy: 0, cols, rows, src: full },
        Fit::Contain => {
            let s = (bw / fw).min(bh / fh);
            let c = ((fw * s / cw).round() as u16).clamp(1, cols);
            let r = ((fh * s / ch).round() as u16).clamp(1, rows);
            Fitted { dx: (cols - c) / 2, dy: (rows - r) / 2, cols: c, rows: r, src: full }
        }
        Fit::Cover => {
            let s = (bw / fw).max(bh / fh);
            let sw = ((bw / s).round() as u32).clamp(1, iw);
            let sh = ((bh / s).round() as u32).clamp(1, ih);
            Fitted { dx: 0, dy: 0, cols, rows, src: Src { x: (iw - sw) / 2, y: (ih - sh) / 2, w: sw, h: sh } }
        }
    }
}

/// 상자(`cols`×`rows` 칸, 그림의 `src`) 안 `ox`,`oy` 칸에서 `w`×`h` 칸이 그림에서 쓰는 곳
pub fn sub_src(src: Src, cols: u16, rows: u16, ox: u16, oy: u16, w: u16, h: u16) -> Src {
    let (cols, rows) = (cols.max(1) as u64, rows.max(1) as u64);
    let at = |base: u32, len: u32, n: u64, of: u64| base as u64 + len as u64 * n / of;
    let (x0, x1) = (at(src.x, src.w, ox as u64, cols), at(src.x, src.w, (ox + w) as u64, cols));
    let (y0, y1) = (at(src.y, src.h, oy as u64, rows), at(src.y, src.h, (oy + h) as u64, rows));
    Src { x: x0 as u32, y: y0 as u32, w: (x1 - x0).max(1) as u32, h: (y1 - y0).max(1) as u32 }
}

/// 그림 하나의 보이는 직사각형과 그 놓기 번호의 아래 바이트 (1부터, 그림 번호마다 255까지). 같은 그림 번호(`key`)가 한 프레임에 두 번
/// 나와도(같은 세션을 보이는 session window 둘의 그림 상자, porchr#51) 놓기 번호가 겹치지 않게 그 번호에서 앞서 쓴 수 다음부터
fn rect_slots(used: &mut HashMap<u64, u32>, w: &Want) -> Vec<(u32, Rect)> {
    let n = used.entry(w.key).or_insert(0);
    let out: Vec<(u32, Rect)> = rects(&w.visible).into_iter().take(255usize.saturating_sub(*n as usize)).enumerate().map(|(k, r)| (*n + k as u32 + 1, r)).collect();
    *n += out.len() as u32;
    out
}

/// 보이는 칸들을 직사각형으로: 줄마다 이어진 토막, 바로 위 줄과 같은 토막이면 그 직사각형을 늘인다
pub fn rects(cells: &[(u16, u16)]) -> Vec<Rect> {
    let mut rows: BTreeMap<u16, Vec<u16>> = BTreeMap::new();
    for &(x, y) in cells {
        rows.entry(y).or_default().push(x);
    }
    let mut done: Vec<Rect> = vec![];
    // (x0, x1) → 아직 아래로 늘일 수 있는 직사각형
    let mut open: HashMap<(u16, u16), Rect> = HashMap::new();
    for (y, mut xs) in rows {
        xs.sort_unstable();
        xs.dedup();
        let mut runs = vec![];
        let mut i = 0;
        while i < xs.len() {
            let mut j = i;
            while j + 1 < xs.len() && xs[j + 1] == xs[j] + 1 {
                j += 1;
            }
            runs.push((xs[i], xs[j] + 1));
            i = j + 1;
        }
        let mut next: HashMap<(u16, u16), Rect> = HashMap::new();
        for run in runs {
            match open.remove(&run) {
                Some(mut r) if r.y + r.height == y => {
                    r.height += 1;
                    next.insert(run, r);
                }
                other => {
                    done.extend(other);
                    next.insert(run, Rect { x: run.0, y, width: run.1 - run.0, height: 1 });
                }
            }
        }
        done.extend(open.into_values());
        open = next;
    }
    done.extend(open.into_values());
    done.sort_by_key(|r| (r.y, r.x));
    done
}

/// 줄·칸 번호를 싣는 결합 문자 (kitty `rowcolumn-diacritics.txt`, 297개: 0번 칸이 U+0305)
pub const DIACRITICS: [char; 297] = [
    '\u{0305}', '\u{030D}', '\u{030E}', '\u{0310}', '\u{0312}', '\u{033D}', '\u{033E}', '\u{033F}', '\u{0346}', '\u{034A}', '\u{034B}', '\u{034C}',
    '\u{0350}', '\u{0351}', '\u{0352}', '\u{0357}', '\u{035B}', '\u{0363}', '\u{0364}', '\u{0365}', '\u{0366}', '\u{0367}', '\u{0368}', '\u{0369}',
    '\u{036A}', '\u{036B}', '\u{036C}', '\u{036D}', '\u{036E}', '\u{036F}', '\u{0483}', '\u{0484}', '\u{0485}', '\u{0486}', '\u{0487}', '\u{0592}',
    '\u{0593}', '\u{0594}', '\u{0595}', '\u{0597}', '\u{0598}', '\u{0599}', '\u{059C}', '\u{059D}', '\u{059E}', '\u{059F}', '\u{05A0}', '\u{05A1}',
    '\u{05A8}', '\u{05A9}', '\u{05AB}', '\u{05AC}', '\u{05AF}', '\u{05C4}', '\u{0610}', '\u{0611}', '\u{0612}', '\u{0613}', '\u{0614}', '\u{0615}',
    '\u{0616}', '\u{0617}', '\u{0657}', '\u{0658}', '\u{0659}', '\u{065A}', '\u{065B}', '\u{065D}', '\u{065E}', '\u{06D6}', '\u{06D7}', '\u{06D8}',
    '\u{06D9}', '\u{06DA}', '\u{06DB}', '\u{06DC}', '\u{06DF}', '\u{06E0}', '\u{06E1}', '\u{06E2}', '\u{06E4}', '\u{06E7}', '\u{06E8}', '\u{06EB}',
    '\u{06EC}', '\u{0730}', '\u{0732}', '\u{0733}', '\u{0735}', '\u{0736}', '\u{073A}', '\u{073D}', '\u{073F}', '\u{0740}', '\u{0741}', '\u{0743}',
    '\u{0745}', '\u{0747}', '\u{0749}', '\u{074A}', '\u{07EB}', '\u{07EC}', '\u{07ED}', '\u{07EE}', '\u{07EF}', '\u{07F0}', '\u{07F1}', '\u{07F3}',
    '\u{0816}', '\u{0817}', '\u{0818}', '\u{0819}', '\u{081B}', '\u{081C}', '\u{081D}', '\u{081E}', '\u{081F}', '\u{0820}', '\u{0821}', '\u{0822}',
    '\u{0823}', '\u{0825}', '\u{0826}', '\u{0827}', '\u{0829}', '\u{082A}', '\u{082B}', '\u{082C}', '\u{082D}', '\u{0951}', '\u{0953}', '\u{0954}',
    '\u{0F82}', '\u{0F83}', '\u{0F86}', '\u{0F87}', '\u{135D}', '\u{135E}', '\u{135F}', '\u{17DD}', '\u{193A}', '\u{1A17}', '\u{1A75}', '\u{1A76}',
    '\u{1A77}', '\u{1A78}', '\u{1A79}', '\u{1A7A}', '\u{1A7B}', '\u{1A7C}', '\u{1B6B}', '\u{1B6D}', '\u{1B6E}', '\u{1B6F}', '\u{1B70}', '\u{1B71}',
    '\u{1B72}', '\u{1B73}', '\u{1CD0}', '\u{1CD1}', '\u{1CD2}', '\u{1CDA}', '\u{1CDB}', '\u{1CE0}', '\u{1DC0}', '\u{1DC1}', '\u{1DC3}', '\u{1DC4}',
    '\u{1DC5}', '\u{1DC6}', '\u{1DC7}', '\u{1DC8}', '\u{1DC9}', '\u{1DCB}', '\u{1DCC}', '\u{1DD1}', '\u{1DD2}', '\u{1DD3}', '\u{1DD4}', '\u{1DD5}',
    '\u{1DD6}', '\u{1DD7}', '\u{1DD8}', '\u{1DD9}', '\u{1DDA}', '\u{1DDB}', '\u{1DDC}', '\u{1DDD}', '\u{1DDE}', '\u{1DDF}', '\u{1DE0}', '\u{1DE1}',
    '\u{1DE2}', '\u{1DE3}', '\u{1DE4}', '\u{1DE5}', '\u{1DE6}', '\u{1DFE}', '\u{20D0}', '\u{20D1}', '\u{20D4}', '\u{20D5}', '\u{20D6}', '\u{20D7}',
    '\u{20DB}', '\u{20DC}', '\u{20E1}', '\u{20E7}', '\u{20E9}', '\u{20F0}', '\u{2CEF}', '\u{2CF0}', '\u{2CF1}', '\u{2DE0}', '\u{2DE1}', '\u{2DE2}',
    '\u{2DE3}', '\u{2DE4}', '\u{2DE5}', '\u{2DE6}', '\u{2DE7}', '\u{2DE8}', '\u{2DE9}', '\u{2DEA}', '\u{2DEB}', '\u{2DEC}', '\u{2DED}', '\u{2DEE}',
    '\u{2DEF}', '\u{2DF0}', '\u{2DF1}', '\u{2DF2}', '\u{2DF3}', '\u{2DF4}', '\u{2DF5}', '\u{2DF6}', '\u{2DF7}', '\u{2DF8}', '\u{2DF9}', '\u{2DFA}',
    '\u{2DFB}', '\u{2DFC}', '\u{2DFD}', '\u{2DFE}', '\u{2DFF}', '\u{A66F}', '\u{A67C}', '\u{A67D}', '\u{A6F0}', '\u{A6F1}', '\u{A8E0}', '\u{A8E1}',
    '\u{A8E2}', '\u{A8E3}', '\u{A8E4}', '\u{A8E5}', '\u{A8E6}', '\u{A8E7}', '\u{A8E8}', '\u{A8E9}', '\u{A8EA}', '\u{A8EB}', '\u{A8EC}', '\u{A8ED}',
    '\u{A8EE}', '\u{A8EF}', '\u{A8F0}', '\u{A8F1}', '\u{AAB0}', '\u{AAB2}', '\u{AAB3}', '\u{AAB7}', '\u{AAB8}', '\u{AABE}', '\u{AABF}', '\u{AAC1}',
    '\u{FE20}', '\u{FE21}', '\u{FE22}', '\u{FE23}', '\u{FE24}', '\u{FE25}', '\u{FE26}', '\u{10A0F}', '\u{10A38}', '\u{1D185}', '\u{1D186}', '\u{1D187}',
    '\u{1D188}', '\u{1D189}', '\u{1D1AA}', '\u{1D1AB}', '\u{1D1AC}', '\u{1D1AD}', '\u{1D242}', '\u{1D243}', '\u{1D244}',
];

/// 자리 글자가 실을 수 있는 줄·칸 수 (결합 문자 수)
pub const MAX_CELLS: u16 = DIACRITICS.len() as u16;

/// 자리 글자
pub const PLACEHOLDER: char = '\u{10EEEE}';

/// 그림 `row`줄 `col`칸의 자리 글자 (셋째 결합 문자 = 그림 번호의 맨 위 바이트)
pub fn placeholder(row: u16, col: u16, high: u8) -> String {
    let d = |n: usize| DIACRITICS[n.min(DIACRITICS.len() - 1)];
    let mut s = String::with_capacity(16);
    s.push(PLACEHOLDER);
    s.push(d(row as usize));
    s.push(d(col as usize));
    s.push(d(high as usize));
    s
}

/// 자리 글자의 글자색에 싣는 아래 바이트 (256색 번호)
pub fn low_byte(id: u32) -> u8 {
    (id & 0xFF) as u8
}

pub fn high_byte(id: u32) -> u8 {
    (id >> 24) as u8
}

/// 한 명령에 싣는 자료 (base64 글자 수, kitty가 권하는 4096)
const CHUNK: usize = 4096;

pub(crate) fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// 그림 명령 하나 (`ESC _ G … ESC \`)
pub fn apc(ctrl: &str, payload: &str) -> String {
    if payload.is_empty() {
        format!("\x1b_G{ctrl}\x1b\\")
    } else {
        format!("\x1b_G{ctrl};{payload}\x1b\\")
    }
}

/// 자료를 실은 명령들: 4096글자씩 나눠 앞 것은 `m=1`, 마지막은 `m=0`. 둘째부터는 `m`·`q`만 (프로토콜이 정한 것)
pub fn with_data(ctrl: &str, data: &[u8]) -> Vec<String> {
    let enc = b64(data);
    let parts: Vec<&str> = if enc.is_empty() { vec![""] } else { enc.as_bytes().chunks(CHUNK).map(|c| std::str::from_utf8(c).unwrap_or("")).collect() };
    let n = parts.len();
    parts
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let m = if i + 1 < n { 1 } else { 0 };
            if i == 0 {
                apc(&format!("{ctrl},m={m}"), p)
            } else {
                apc(&format!("q=2,m={m}"), p)
            }
        })
        .collect()
}

/// tmux passthrough로 감싼다: 안의 ESC는 둘로
pub fn wrap_tmux(s: &str) -> String {
    format!("\x1bPtmux;{}\x1b\\", s.replace('\x1b', "\x1b\x1b"))
}

/// 그림 자료 보내기: 첫 프레임은 `a=t`, 나머지는 `a=f` 프레임(다음 프레임까지 `z` ms), 프레임이 여럿이면 첫 프레임 시간을 정하고 끝없이 돌린다
pub fn transmit(id: u32, frames: &[Frame]) -> Vec<String> {
    let Some(first) = frames.first() else { return vec![] };
    let mut out = with_data(&format!("a=t,f=100,i={id},q=2"), &first.png);
    if frames.len() > 1 {
        for f in &frames[1..] {
            out.extend(with_data(&format!("a=f,f=100,i={id},z={},q=2", f.delay_ms.max(1)), &f.png));
        }
        out.push(apc(&format!("a=a,i={id},r=1,z={},q=2", first.delay_ms.max(1)), ""));
        out.push(apc(&format!("a=a,i={id},s=3,v=1,q=2"), ""));
    }
    out
}

/// 바로 놓기 (커서 자리에, 커서는 옮기지 않는다)
pub fn place_cmd(id: u32, pid: u32, p: &Place) -> String {
    apc(&format!("a=p,i={id},p={pid},c={},r={},x={},y={},w={},h={},z={},C=1,q=2", p.cols, p.rows, p.src.x, p.src.y, p.src.w, p.src.h, p.z), "")
}

/// 자리 글자가 가리킬 놓기 (`U=1`, 놓기 번호 1)
pub fn virtual_cmd(id: u32, cols: u16, rows: u16) -> String {
    apc(&format!("a=p,U=1,i={id},p=1,c={cols},r={rows},C=1,q=2"), "")
}

/// 닻: 1x1 투명 그림을 자리 글자 놓기(`U=1`, 놓기 번호 1)로 올린다 (화면의 닻 칸 = 이 그림의 자리 글자 줄·칸 0)
pub fn anchor_cmd(id: u32) -> String {
    apc(&format!("a=T,U=1,i={id},p=1,f=32,s=1,v=1,c=1,r=1,q=2"), &b64(&[0, 0, 0, 0]))
}

/// 닻(`parent`의 놓기 1)에서 `h`칸 오른쪽·`v`줄 아래에 놓는다 (음수면 왼쪽·위)
pub fn relative_cmd(id: u32, pid: u32, parent: u32, h: i32, v: i32, p: &Place) -> String {
    apc(&format!("a=p,i={id},p={pid},P={parent},Q=1,H={h},V={v},c={},r={},x={},y={},w={},h={},z={},C=1,q=2", p.cols, p.rows, p.src.x, p.src.y, p.src.w, p.src.h, p.z), "")
}

/// 자료를 붙드는 가상 놓기의 번호: 보이는 놓기 번호는 아래 바이트가 1~255라(`rect_slots`) 겹치지 않는다
pub const KEEP_PID: u32 = 0xFFFF_FF00;

/// 자료를 붙드는 가상 놓기 (`Gfx::keep`): 자리 글자가 가리키지 않으니 그려지지 않는다
pub fn keeper_cmd(id: u32) -> String {
    apc(&format!("a=p,U=1,i={id},p={KEEP_PID},c=1,r=1,C=1,q=2"), "")
}

pub fn delete_place_cmd(id: u32, pid: u32) -> String {
    apc(&format!("a=d,d=i,i={id},p={pid},q=2"), "")
}

/// 그림 자료까지 지운다
pub fn delete_image_cmd(id: u32) -> String {
    apc(&format!("a=d,d=I,i={id},q=2"), "")
}

/// 바로 놓은 그림 하나 (화면 칸 자리·크기, 그림에서 쓰는 곳, z)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub x: u16,
    pub y: u16,
    pub cols: u16,
    pub rows: u16,
    pub src: Src,
    pub z: i32,
}

/// 이 프레임에 보일 그림 하나 (view.rs가 만든다)
#[derive(Debug, Clone)]
pub struct Want {
    /// 플러그인 놓기 번호 (`porchr.image.place`가 돌려준 것)
    pub key: u64,
    pub pic: Arc<Picture>,
    pub z: i32,
    /// 맞춘 그림 상자의 화면 자리 (창 밖으로 나간 곳은 음수일 수 있다)와 크기 (칸)
    pub bx: i32,
    pub by: i32,
    pub cols: u16,
    pub rows: u16,
    pub src: Src,
    /// 덮이지 않고 보이는 화면 칸 (`Kitty`, `Tmux`의 글 아래 그림)
    pub visible: Vec<(u16, u16)>,
    /// `Tmux`: 그릴 때 받은 그림 번호 (`Gfx::tmux_id`·`tmux_under_id`)
    pub id: u32,
}

/// 보낸 그림 하나: `Kitty`와 `Tmux`의 글 아래 그림은 그림마다 (크기 0), `Tmux`의 글 위 그림은 그림·상자 크기·쓰는 곳마다 (자리 글자
/// 놓기가 그림 번호마다 하나)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct UpKey {
    uid: u64,
    cols: u16,
    rows: u16,
    shape: Shape,
}

#[derive(Debug, Clone, Copy)]
struct Up {
    id: u32,
    sent: bool,
    used: bool,
}

/// 터미널 쪽 그림 상태 (백엔드와 view가 같이 쓴다)
#[derive(Debug)]
pub struct Gfx {
    pub mode: Mode,
    /// 글 아래(z < 0) 그림을 그리나 (`Support::under_text`)
    pub under_text: bool,
    /// 그림 번호의 맨 위 바이트 (프로세스마다 고른다, 1~255: tmux 안 여러 porchr-ui가 바깥 터미널 하나를 같이 쓴다)
    high: u32,
    next: u32,
    uploads: HashMap<UpKey, Up>,
    /// 터미널에 놓은 것 (`Kitty`의 바로 놓기, `Tmux`의 닻 상대 놓기): (그림 번호, 놓기 번호) → 화면 자리
    shown: HashMap<(u32, u32), Place>,
    /// `Tmux`: 닻 그림 번호 (처음 쓸 때 받는다), 보냈나, 상대 놓기를 놓은 닻 칸, 앞 프레임에 고른 닻 칸 (view.rs가 먼저 본다)
    anchor: Option<u32>,
    anchor_sent: bool,
    anchor_at: Option<(u16, u16)>,
    anchor_pick: Option<(u16, u16)>,
    /// `Tmux`: 이 패인이 보낼 수 없어 이번 프레임의 명령을 미뤘다 (그리는 쪽이 1초 뒤에 다시 그린다)
    waiting: bool,
    /// 터미널에 있을 수 있는 그림 번호 (보낸 적이 있고 아직 지우지 않았다): 지울 때 `sent`와 상관없이 지운다
    on_term: HashSet<u32>,
    /// `Tmux`: 보내지 못해(숨은 패인) 미룬 지우기
    doomed: Vec<u32>,
    /// 다음에 백엔드가 쓸 명령
    pending: String,
    /// 다시 붙었다·버려졌다·(가상 놓기 없이) 화면을 지웠다: 다음 프레임에 자료부터 모두 다시 보내고 놓는다
    cleared: bool,
    /// 화면을 지웠는데 자료는 가상 놓기로 남았다 (`keep`): 다음 프레임에 놓기만 다시 한다
    relayout: bool,
    /// 바깥 터미널이 가상 놓기를 알고 화면 지우기에 남긴다 (`Detected::keep`): 자리 글자가 가리키지 않는 그림 자료(바로 놓기, tmux 안
    /// 글 아래 그림)에 가상 놓기를 하나씩 붙여 둔다. Ghostty 1.4.0은 화면 지우기(ED2)에 보이는 놓기와 놓기가 없어진 자료를 지우고,
    /// kitty도 놓기가 없는 자료를 지운다. 둘 다 가상 놓기는 남긴다 (`graphics_storage.zig` `clearScreen`, kitty `graphics.c`
    /// `clear_filter_func`). 그래서 크기를 바꿀 때마다 그림 자료를 다시 보내지 않는다
    pub keep: bool,
    /// `Tmux`: 지금 그림 명령을 보낼 수 있나 (이 패인이 보이나). 없으면 늘 보낸다 (시험)
    pub can_send: Option<fn() -> bool>,
    /// 마지막으로 "못 보낸다"고 본 때 (그 뒤 1초는 묻지 않는다. "보낸다"는 담아 두지 않는다: 창을 바꾼 바로 뒤의 명령이 버려진다)
    probed: Option<std::time::Instant>,
    /// `Tmux`: 마지막으로 읽은, 이 창을 보고 있는 클라이언트 (pid들: passthrough는 이 패인을 보는 클라이언트에만 간다)
    viewing: HashSet<String>,
    /// `Tmux`: 보낸 그림 자료를 모두 가진 클라이언트. None이면 아직 보낸 것이 없다 (모두 가졌다). 자료를 보낼 때마다 그때 보던
    /// 클라이언트로 좁히고, 모두 다시 보내면 보던 클라이언트로. 보는 클라이언트 중 여기 없는 것이 있으면 모두 다시 보낸다
    have: Option<HashSet<String>>,
    /// `Tmux`: 붙은 클라이언트가 그릴 수 있는지 본다 (`[ui] images = "auto"`: always는 묻지 않고 그린다)
    pub watch_clients: bool,
    /// `Tmux`: 붙은 클라이언트 중 자리 글자를 못 그리는 것이 있거나 붙은 클라이언트가 없다: 그리지 않고 쉰다 ([`Gfx::drawing`])
    paused: bool,
    /// `Tmux`: 이 때까지 0.5초마다 클라이언트를 다시 읽는다 (이름을 모르는 클라이언트가 막 붙었다)
    recheck: Option<std::time::Instant>,
    /// `Tmux`: 마지막으로 읽은 클라이언트 (`clients`는 자료를 가진 클라이언트: 그리는 동안 읽은 것)
    seen: Option<String>,
    /// `Tmux`: 그린 그림이 없어 크기 바뀜·포커스 때 클라이언트를 읽지 않았다
    clients_stale: bool,
    /// 쉬기가 바뀌면 플러그인이 보는 그리는 길(`support()`)도 바꾼다 (main.rs가 켠다. 시험은 전역 값을 건드리지 않는다)
    pub publish: bool,
    /// `Tmux`: 이 패인의 세션에 붙은 클라이언트가 버린 출력의 합 (`#{client_discarded}`). 없으면 보지 않는다 (시험은 바꿔 끼운다)
    pub discard_probe: Option<fn() -> Option<u64>>,
    /// 마지막으로 읽은 버린 양 (그림 명령을 보내기 전에 읽는다)
    discard_seen: Option<u64>,
    /// 다음에 버린 양을 읽을 때 (그림 명령을 쓰고 난 뒤부터 센다)
    discard_due: Option<std::time::Instant>,
    /// 이 프레임에 그림 명령을 냈다: 터미널에 다 쓰면(`note_flushed`) 그때부터 다음 읽기를 센다 (큰 쓰기가 막혀 늦게 끝나도 tmux가
    /// 버린 양을 더할 틈을 둔다)
    discard_armed: bool,
    /// 버린 양이 늘었다: 더 늘지 않게 되면(막힘이 풀렸다) 다시 보낸다
    discard_rising: bool,
    /// 버린 양이 이어서 는 읽기 수 (`MAX_DISCARD_WAITS`면 기다리지 않고 다시 보낸다: 다른 클라이언트가 계속 버리면 끝나지 않는다)
    discard_waits: u8,
    /// 버려져 이어서 다시 보낸 횟수 (`MAX_DISCARD_RESENDS`까지: 계속 버려지면 그만 보낸다)
    discard_resends: u8,
    /// `Tmux`: 이번에 읽을 때까지 그림 자료를 보냈다: 그때 이 패인이 숨었거나 copy-mode면 전송 중간에 끊겼을 수 있다 (tmux는 숨은 패인·
    /// copy-mode 패인의 passthrough를 버린다: 남은 조각이 버려져 그림이 깨진 채로 남는다) → 보일 때 모두 다시 보낸다
    data_in_flight: bool,
    /// `Tmux`: 글 위 그림을 상자 크기로 고치는 일을 뒤에서 (gfxprep.rs). 없으면 그 자리에서 (시험)
    pub prep: Option<crate::gfxprep::Prep>,
}

/// 그림 명령을 쓴 뒤 버린 양을 읽는 사이 (tmux는 100ms마다 막힘을 풀지 보고 그동안 버린 양을 더한다)
const DISCARD_CHECK: std::time::Duration = std::time::Duration::from_millis(300);
/// 버린 양이 이어서 늘 때 기다리는 읽기 수 (3초)
const MAX_DISCARD_WAITS: u8 = 10;
/// 버려져 이어서 다시 보내는 횟수
const MAX_DISCARD_RESENDS: u8 = 3;

impl Default for Gfx {
    fn default() -> Self {
        Gfx::new(Mode::None, 0)
    }
}

pub type Shared = Arc<Mutex<Gfx>>;

/// 끝나지 않은 조각 받기를 닫는다: 앞 전송이 중간에 끊겼으면(tmux가 숨은 패인의 passthrough를 버렸다) 터미널은 다음 전송을 그 이어짐으로
/// 받는다 (Ghostty 1.4.0 `graphics_exec.zig`). 받는 중이 아니면 빈 그림이라 오류이고 `q=2`라 답이 없다
pub const END_LOAD: &str = "\x1b_Ga=t,q=2,m=0;\x1b\\";

/// 프로세스마다 다른 씨 (그림 번호의 맨 위 바이트와 아래 바이트 시작점)
pub fn seed() -> u32 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let mut x = std::process::id().wrapping_mul(0x9E37_79B1) ^ nanos;
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^ (x >> 13)
}

impl Gfx {
    /// `seed`의 나머지로 맨 위 바이트(1~255)와 아래 바이트 시작점을 고른다 (시험은 작은 수: 맨 위 바이트 = 1 + seed)
    pub fn new(mode: Mode, seed: u32) -> Gfx {
        Gfx {
            mode,
            under_text: mode != Mode::None,
            high: 1 + seed % 255,
            next: (seed / 255) % 255,
            uploads: HashMap::new(),
            shown: HashMap::new(),
            anchor: None,
            anchor_sent: false,
            anchor_at: None,
            anchor_pick: None,
            waiting: false,
            on_term: HashSet::new(),
            doomed: vec![],
            pending: String::new(),
            cleared: false,
            relayout: false,
            keep: false,
            can_send: None,
            probed: None,
            viewing: HashSet::new(),
            have: None,
            watch_clients: false,
            paused: false,
            recheck: None,
            seen: None,
            clients_stale: false,
            publish: false,
            discard_probe: None,
            discard_seen: None,
            discard_due: None,
            discard_armed: false,
            discard_rising: false,
            discard_waits: 0,
            discard_resends: 0,
            data_in_flight: false,
            prep: None,
        }
    }

    /// 새 그림 번호: 맨 위 바이트는 프로세스 것. `Tmux`면 아래 바이트(256색 글자색)가 1~255, 가운데 두 바이트는 0.
    /// 터미널에 남았을 수 있는 번호(지우기를 미뤘다)와 닻 번호는 쓰지 않는다
    fn alloc(&mut self) -> u32 {
        let used: HashSet<u32> = self.uploads.values().map(|u| u.id).chain(self.doomed.iter().copied()).chain(self.anchor).collect();
        let span = if self.mode == Mode::Tmux { 255 } else { 0x00FF_FFFF };
        for _ in 0..span {
            self.next = self.next % span + 1;
            let id = self.high << 24 | self.next;
            if !used.contains(&id) {
                return id;
            }
        }
        self.high << 24 | 1
    }

    /// `Tmux`: 그릴 때 그 그림·크기의 번호 (없으면 새로). 이 프레임에 쓴 것으로 적는다
    pub fn tmux_id(&mut self, uid: u64, cols: u16, rows: u16, shape: Shape) -> u32 {
        let key = UpKey { uid, cols, rows, shape };
        if let Some(u) = self.uploads.get_mut(&key) {
            u.used = true;
            return u.id;
        }
        let id = self.alloc();
        self.uploads.insert(key, Up { id, sent: false, used: true });
        id
    }

    /// `Tmux`: 글 아래 그림의 번호 (그림마다 하나, 그림 전체를 보내고 놓을 때 자른다). 이 프레임에 쓴 것으로 적는다
    pub fn tmux_under_id(&mut self, uid: u64) -> u32 {
        self.tmux_id(uid, 0, 0, Shape::Whole)
    }

    /// `Tmux`: 닻 그림 번호 (닻 칸의 자리 글자에 싣는다)
    pub fn anchor_id(&mut self) -> u32 {
        if let Some(id) = self.anchor {
            return id;
        }
        let id = self.alloc();
        self.anchor = Some(id);
        id
    }

    /// `Tmux`: 앞 프레임에 고른 닻 칸 (그대로 비었으면 그 칸을 다시 쓴다: 옮기면 상대 놓기를 모두 다시 보낸다)
    pub fn anchor_pick(&self) -> Option<(u16, u16)> {
        self.anchor_pick
    }

    /// `Tmux`: 바깥 터미널의 상대 놓기가 기준으로 삼는 닻 칸 (마지막으로 보낸 프레임의 것). 못 보내는 동안 고른 칸이 이것과 다르면
    /// 그 칸에 닻을 쓰지 않는다: 옛 거리로 엉뚱한 자리에 그리느니 보낼 때까지 그리지 않는다
    pub fn anchor_placed(&self) -> Option<(u16, u16)> {
        self.anchor_at
    }

    /// 화면을 지웠다 (백엔드 `clear`: 크기가 바뀌었다). 자료에 가상 놓기를 붙여 두었으면(`keep`) 놓기만 다시 한다. tmux 안에서 크기
    /// 바뀜이 다른 터미널에서 다시 붙은 것이면 `note_clients`(크기 바뀜·포커스 때 붙은 클라이언트를 본다)가 모두 다시 보내게 한다
    pub fn note_cleared(&mut self) {
        if self.keep {
            self.relayout = true;
        } else {
            self.cleared = true;
        }
    }

    /// 붙은 클라이언트를 읽었다 (포커스가 들어왔다·크기가 바뀌었다·2초마다 [`Gfx::watching`]): `Tmux`면 다른 터미널에서 다시 붙었을 수
    /// 있다 (같은 크기면 크기 바뀜이 없고, tmux는 보이는 창의 활성 패인에만 포커스를 알린다). 붙은 클라이언트가 바뀌었을 때만 모두 다시
    /// 보낸다 (`focus-events on`이면 패인·창을 바꿀 때마다 온다). 붙은 클라이언트가 잠깐 없었다가(그 클라이언트가 `switch-client`로 다른
    /// 세션을 보다 돌아왔다) 같은 클라이언트로 돌아온 것은 바뀜이 아니다 (바깥 터미널에 자료가 그대로 있다). 읽지 못했으면(None) 그대로 둔다.
    /// `watch_clients`면 붙은 클라이언트가 그릴 수 있는지도 본다: 하나라도 자리 글자를 못 그리거나 붙은 클라이언트가 없으면 쉬고(빈 칸으로
    /// 그린다, [`Gfx::drawing`]), 모두 그리면 상대 놓기를 다 아는지로 글 아래 그림을 정한다
    pub fn note_clients(&mut self, clients: Option<Clients>) {
        if self.mode != Mode::Tmux {
            return;
        }
        self.clients_stale = false;
        let Some(c) = clients else { return };
        // 이름을 아직 모르는 클라이언트(붙은 직후: tmux가 바깥 터미널의 XTVERSION 답을 받기 전): 곧 다시 읽는다
        if !c.unnamed {
            self.recheck = None;
        } else if self.seen.as_ref() != Some(&c.key) {
            self.recheck = Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
        }
        self.seen = Some(c.key.clone());
        // 이 창을 보는 클라이언트 중 자료를 다 갖지 않은 것(`have`)이 있으면 모두 다시 보낸다: 다른 터미널이 붙었다, 세션 묶음의 다른 창을
        // 보던 클라이언트가 그사이 보낸 자료를 못 받고 이 창으로 왔다. 그리는 동안만 견준다 (쉬는 동안은 보내지 않는다: 다시 그리게 되면
        // 견준다). 클라이언트가 떠나기만 했거나, 다른 세션·창을 보다 그사이 보낸 것 없이 돌아왔으면 그대로
        let drawing = !c.key.is_empty() && !(self.watch_clients && c.draws.is_none());
        if drawing {
            if let Some(have) = &self.have {
                if c.viewing.split(',').any(|p| !p.is_empty() && !have.contains(p)) {
                    self.cleared = true;
                }
            }
        }
        self.set_clients(Some(c));
    }

    /// 그린 그림이 없어 크기 바뀜·포커스 때 클라이언트를 읽지 않았다: 처음 그리기 전에 읽는다 ([`Gfx::clients_stale`])
    pub fn mark_clients_stale(&mut self) {
        if self.mode == Mode::Tmux {
            self.clients_stale = true;
        }
    }

    pub fn clients_stale(&self) -> bool {
        self.clients_stale
    }

    /// 다음 0.5초 tick에 클라이언트를 다시 읽나 (붙은 직후 이름을 모르는 클라이언트가 있으면 3초 동안: 2초를 기다리지 않게)
    pub fn recheck_soon(&mut self) -> bool {
        match self.recheck {
            Some(until) if std::time::Instant::now() < until => true,
            Some(_) => {
                self.recheck = None;
                false
            }
            None => false,
        }
    }

    /// 포커스가 나갔다 (`focus-events on`이면 창을 바꿀 때): 그림 자료를 보내는 중이었고 이 패인이 지금 보낼 수 없으면(숨었다·copy-mode)
    /// 끊겼을 수 있다 → 보이게 되면 모두 다시 보낸다 (보이는 채 다른 패인·다른 앱으로 간 것은 그대로)
    pub fn note_focus_out(&mut self) {
        if self.mode == Mode::Tmux && self.data_in_flight && self.can_send.is_some_and(|f| !f()) {
            self.data_in_flight = false;
            self.cleared = true;
        }
    }

    /// 붙은 클라이언트를 적는다 (켤 때는 이것만: 처음 그릴 때 보낸다). 붙은 클라이언트가 없으면 앞의 것을 그대로 기억한다
    pub fn set_clients(&mut self, clients: Option<Clients>) {
        let Some(c) = clients else { return };
        if self.watch_clients {
            self.paused = c.draws.is_none();
            if let Some(under) = c.draws {
                self.under_text = under;
            }
            // 플러그인이 보는 그리는 길도 (`porchr.image.support()`): 붙은 터미널이 그리지 못할 때만 none (화면 묶음이 빈 그림 상자를 두지
            // 않는다). 붙은 클라이언트가 없거나 막 붙어 이름을 기다리는 동안은 tmux 그대로 (그동안 받은 그림을 플러그인이 버리지 않게: 바뀌어도
            // 플러그인에 알리지 않는다)
            if self.publish {
                let cannot = self.paused && !c.key.is_empty() && self.recheck.is_none();
                let (mode, under) = if cannot { (Mode::None, false) } else { (self.mode, self.under_text) };
                set_support(Support::new(mode, under));
            }
        }
        self.viewing = c.viewing.split(',').filter(|p| !p.is_empty()).map(str::to_string).collect();
        // 떠난 클라이언트는 뺀다 (다시 붙으면 새 pid다)
        if let Some(have) = self.have.as_mut() {
            let attached: HashSet<&str> = c.key.split(',').collect();
            have.retain(|p| attached.contains(p.as_str()));
        }
    }

    /// 지금 그리는 길과 글 아래 그림: 쉬는 동안(`paused`)은 못 그리는 터미널처럼 (글 위 그림은 빈 칸, 글 아래 그림은 없다)
    pub fn drawing(&self) -> (Mode, bool) {
        if self.paused {
            (Mode::None, false)
        } else {
            (self.mode, self.under_text)
        }
    }

    /// tmux 안: 붙은 클라이언트를 2초마다 볼 때 (그린 그림이 있거나 쉬는 중): 보이는 창의 활성 패인이 아닌 porchr-ui, 이미 붙은 클라이언트
    /// 곁에 다른 터미널이 붙은 것은 포커스 알림도 크기 바뀜도 없다
    pub fn watching(&self) -> bool {
        self.mode == Mode::Tmux && (self.paused || !self.on_term.is_empty() || !self.uploads.is_empty())
    }

    /// 그림 번호의 맨 위 바이트 (1~255): tmux 안이면 패인 번호에서 ([`pane_high`])
    pub fn set_high(&mut self, high: u32) {
        self.high = high.clamp(1, 255);
    }

    pub fn take_pending(&mut self) -> String {
        std::mem::take(&mut self.pending)
    }

    fn push(&mut self, cmd: &str) {
        if self.mode == Mode::Tmux {
            self.pending.push_str(&wrap_tmux(cmd));
        } else {
            self.pending.push_str(cmd);
        }
    }

    /// 그림 자료를 보낸다 (끊긴 조각 받기를 먼저 닫는다). `keeper`면 자료를 붙들 가상 놓기도 (`keep`일 때만: 자리 글자가 가리키는
    /// 그림은 제 가상 놓기가 있으니 붙이지 않는다. 가상 놓기가 둘이면 놓기 번호 없는 자리 글자가 어느 것을 쓸지 모른다)
    fn send_image(&mut self, id: u32, frames: &[Frame], keeper: bool) {
        self.push(END_LOAD);
        for c in transmit(id, frames) {
            self.push(&c);
        }
        if keeper && self.keep {
            self.push(&keeper_cmd(id));
        }
        self.on_term.insert(id);
        self.data_in_flight = true;
        // 지금 이 창을 보는 클라이언트만 받는다 (`Tmux`: 모두 다시 보낼 때는 `frame`이 보던 클라이언트로 다시 정한다)
        if self.mode == Mode::Tmux {
            let viewing = &self.viewing;
            match self.have.as_mut() {
                Some(h) => h.retain(|p| viewing.contains(p)),
                None => self.have = Some(viewing.clone()),
            }
        }
    }

    /// 한 프레임: 바라는 그림(`wants`)에 맞춰 보내기·놓기·지우기 명령을 쌓는다. `live`는 플러그인이 아직 쥔 그림 (`Kitty`는 그것만 자료를 둔다).
    /// `anchor`는 `Tmux`에서 이 프레임에 닻 자리 글자를 쓴 칸 (글 아래 그림이 보일 때만)
    pub fn frame(&mut self, wants: &[Want], live: &HashSet<u64>, anchor: Option<(u16, u16)>) {
        self.check_discarded(std::time::Instant::now());
        if self.cleared {
            self.cleared = false;
            self.relayout = false;
            // 모두 다시 보낸다: 지금 보는 클라이언트가 모두 갖게 된다
            if self.mode == Mode::Tmux {
                self.have = Some(self.viewing.clone());
            }
            match self.mode {
                // 터미널이 놓기와 놓기 없는 자료를 지웠다 (그래도 옛 놓기를 지운다: ED2에 놓기를 남기는 터미널이면 유령이 된다)
                Mode::Kitty => {
                    let old: Vec<(u32, u32)> = self.shown.drain().map(|(k, _)| k).collect();
                    for (id, pid) in old {
                        self.push(&delete_place_cmd(id, pid));
                    }
                }
                // 다른 터미널에서 다시 붙었을 수 있다: 닻·자료·놓기를 다시 보낸다. 옛 상대 놓기는 지우기를 따로 내지 않는다 (보내지 못하는
                // 동안 버려질 수 있다). 같은 번호로 자료를 다시 보내면 터미널이 그 그림의 놓기를, 닻을 다시 보내면 거기 매달린 놓기를 지운다
                _ => {
                    self.shown.clear();
                    self.anchor_sent = false;
                    self.anchor_at = None;
                }
            }
            for u in self.uploads.values_mut() {
                u.sent = false;
            }
        } else if std::mem::take(&mut self.relayout) {
            // 자료와 가상 놓기(tmux 안 자리 글자 그림·닻)는 남았다: 놓기만 다시 (화면 지우기가 지웠을 수 있다. 같은 번호로 놓으면 바꾼다)
            if self.mode == Mode::Kitty {
                let old: Vec<(u32, u32)> = self.shown.drain().map(|(k, _)| k).collect();
                for (id, pid) in old {
                    self.push(&delete_place_cmd(id, pid));
                }
            }
            self.shown.clear();
        }
        match self.mode {
            Mode::None => {}
            Mode::Kitty => self.frame_kitty(wants, live),
            Mode::Tmux => self.frame_tmux(wants, anchor),
        }
    }

    fn frame_kitty(&mut self, wants: &[Want], live: &HashSet<u64>) {
        let mut want: BTreeMap<(u32, u32), Place> = BTreeMap::new();
        let mut used = HashMap::new();
        for w in wants {
            let key = UpKey { uid: w.pic.uid, cols: 0, rows: 0, shape: Shape::Whole };
            let id = match self.uploads.get(&key) {
                Some(u) => u.id,
                None => {
                    let id = self.alloc();
                    self.uploads.insert(key, Up { id, sent: false, used: true });
                    id
                }
            };
            if !self.uploads[&key].sent {
                // 아직 푸는 중이면 보내지 않는다 (그리는 쪽이 이런 그림은 놓지 않는다: 다 풀면 깨워 다시 그린다)
                let Some(frames) = w.pic.frames() else { continue };
                self.send_image(id, frames, true);
                if let Some(u) = self.uploads.get_mut(&key) {
                    u.sent = true;
                }
            }
            for (k, r) in rect_slots(&mut used, w).into_iter() {
                let (ox, oy) = ((r.x as i32 - w.bx).max(0) as u16, (r.y as i32 - w.by).max(0) as u16);
                let src = sub_src(w.src, w.cols, w.rows, ox, oy, r.width, r.height);
                let pid = ((w.key as u32) & 0x00FF_FFFF) << 8 | k;
                want.insert((id, pid), Place { x: r.x, y: r.y, cols: r.width, rows: r.height, src, z: w.z });
            }
        }
        let gone: Vec<(u32, u32)> = self.shown.keys().filter(|k| !want.contains_key(k)).copied().collect();
        for (id, pid) in gone {
            self.shown.remove(&(id, pid));
            self.push(&delete_place_cmd(id, pid));
        }
        let mut places = String::new();
        for (k, p) in want {
            if self.shown.get(&k) != Some(&p) {
                places.push_str(&format!("\x1b[{};{}H", p.y + 1, p.x + 1));
                places.push_str(&place_cmd(k.0, k.1, &p));
                self.shown.insert(k, p);
            }
        }
        if !places.is_empty() {
            // 커서와 글 꾸밈을 지킨다 (ratatui가 아는 커서 자리가 어긋나지 않게)
            self.pending.push_str("\x1b7");
            self.pending.push_str(&places);
            self.pending.push_str("\x1b8");
        }
        let dead: Vec<UpKey> = self.uploads.keys().filter(|k| !live.contains(&k.uid)).copied().collect();
        for k in dead {
            if let Some(u) = self.uploads.remove(&k) {
                self.shown.retain(|(id, _), _| *id != u.id);
                if self.on_term.remove(&u.id) {
                    self.push(&delete_image_cmd(u.id));
                }
            }
        }
    }

    /// `Tmux`: 다음에 버린 양을 읽을 때 (그리는 쪽이 그때 다시 그린다)
    pub fn discard_due(&self) -> Option<std::time::Instant> {
        self.discard_due
    }

    /// `Tmux`: 그림 명령을 보낸 뒤 때가 되면 버린 양을 읽는다. 늘었으면 더 늘지 않을 때까지 기다렸다가 (막힌 동안 보내면 또 버려진다)
    /// 화면을 지운 것처럼 모두 다시 보낸다. 그대로면 끝
    fn check_discarded(&mut self, now: std::time::Instant) {
        let (Some(probe), Some(due)) = (self.discard_probe, self.discard_due) else { return };
        if self.mode != Mode::Tmux || now < due {
            return;
        }
        let Some(v) = probe() else {
            self.discard_due = None;
            self.discard_rising = false;
            self.discard_waits = 0;
            self.data_in_flight = false;
            return;
        };
        // 자료를 보낸 뒤 이 패인이 숨었다·copy-mode: 전송이 중간에 끊겼을 수 있다 (보이게 되면 다시 보낸다: `frame_tmux`가 미룬다)
        if std::mem::take(&mut self.data_in_flight) && self.can_send.is_some_and(|f| !f()) {
            self.cleared = true;
        }
        let before = self.discard_seen.replace(v);
        if before.is_some_and(|b| v > b) && self.discard_waits < MAX_DISCARD_WAITS {
            self.discard_rising = true;
            self.discard_waits += 1;
            self.discard_due = Some(now + DISCARD_CHECK);
            return;
        }
        self.discard_due = None;
        self.discard_waits = 0;
        if !std::mem::take(&mut self.discard_rising) {
            self.discard_resends = 0;
        } else if self.discard_resends < MAX_DISCARD_RESENDS {
            self.discard_resends += 1;
            self.cleared = true;
        }
    }

    /// `Tmux`: 이 프레임에 그림 명령을 냈다 (아직 쓰지 않았다): 버린 양을 읽고 있지 않으면 지금 양을 적고 조금 뒤에 다시 읽는다
    fn note_sent(&mut self, now: std::time::Instant) {
        let Some(probe) = self.discard_probe else { return };
        if self.discard_due.is_none() {
            self.discard_seen = probe();
            self.discard_due = Some(now + DISCARD_CHECK);
            self.discard_armed = true;
        }
    }

    /// 백엔드가 이 프레임을 터미널에 다 썼다: 그림 명령을 냈으면 다음 읽기를 지금부터 센다
    pub fn note_flushed(&mut self, now: std::time::Instant) {
        if std::mem::take(&mut self.discard_armed) && self.discard_due.is_some() {
            self.discard_due = Some(now + DISCARD_CHECK);
        }
    }

    /// `Tmux`: 보내지 못한 그림 자료·지우기·놓기가 있나 (그리는 쪽이 1초 뒤에 다시 그린다)
    pub fn has_unsent(&self) -> bool {
        self.mode == Mode::Tmux && (self.waiting || !self.doomed.is_empty() || self.uploads.values().any(|u| !u.sent))
    }

    /// `Tmux`: 지금 보낼 수 있나 ("못 보낸다"는 1초 동안 그대로)
    fn sendable(&mut self) -> bool {
        let Some(probe) = self.can_send else { return true };
        let now = std::time::Instant::now();
        if self.probed.is_some_and(|at| now.duration_since(at) < std::time::Duration::from_secs(1)) {
            return false;
        }
        let ok = probe();
        self.probed = (!ok).then_some(now);
        ok
    }

    fn frame_tmux(&mut self, wants: &[Want], anchor: Option<(u16, u16)>) {
        self.anchor_pick = anchor;
        // 이 프레임에 그리지 않은 것은 바깥 터미널에서 지운다 (자리 글자가 없으니 보이지 않는다. 다시 놓으면 다시 보낸다).
        // 터미널에 있을 수 있는 번호면 `sent`와 상관없이 (화면을 지운 뒤 다시 보내기 전에 크기가 바뀌었어도)
        let unused: Vec<UpKey> = self.uploads.iter().filter(|(_, u)| !u.used).map(|(k, _)| *k).collect();
        for k in unused {
            if let Some(p) = self.prep.as_mut() {
                p.cancel(&prep_key(&k));
            }
            if let Some(u) = self.uploads.remove(&k) {
                if self.on_term.contains(&u.id) {
                    self.doomed.push(u.id);
                }
            }
        }
        // 글 아래 그림: 보이는 칸의 직사각형마다 닻의 상대 놓기 (`Kitty`의 바로 놓기와 같은 나눔·자르기). 닻이 없으면 놓지 않는다
        let mut want: BTreeMap<(u32, u32), Place> = BTreeMap::new();
        if anchor.is_some() {
            let mut used = HashMap::new();
            for w in wants.iter().filter(|w| w.z < 0) {
                for (k, r) in rect_slots(&mut used, w).into_iter() {
                    let (ox, oy) = ((r.x as i32 - w.bx).max(0) as u16, (r.y as i32 - w.by).max(0) as u16);
                    let src = sub_src(w.src, w.cols, w.rows, ox, oy, r.width, r.height);
                    let pid = ((w.key as u32) & 0x00FF_FFFF) << 8 | k;
                    want.insert((w.id, pid), Place { x: r.x, y: r.y, cols: r.width, rows: r.height, src, z: w.z });
                }
            }
        }
        // 뒤에서 고치는 중인 그림은 끝날 때까지 보낼 것이 없다 (끝나면 깨운다: 그때까지 보낼 수 있나 묻지 않는다)
        let unsent = wants.iter().any(|w| self.uploads.iter().any(|(k, u)| u.id == w.id && !u.sent && !self.prep.as_ref().is_some_and(|p| p.pending(&prep_key(k)))));
        let need_anchor = anchor.is_some() && !self.anchor_sent;
        let moved = anchor != self.anchor_at;
        let replace = moved || want.len() != self.shown.len() || want.iter().any(|(k, p)| self.shown.get(k) != Some(p));
        self.waiting = false;
        if unsent || need_anchor || replace || !self.doomed.is_empty() {
            if self.sendable() {
                self.send_tmux(wants, anchor, want, moved);
                if !self.pending.is_empty() {
                    self.note_sent(std::time::Instant::now());
                }
            } else {
                self.waiting = true;
            }
        }
        for u in self.uploads.values_mut() {
            u.used = false;
        }
        // 그림이 하나도 남지 않았다: 빠진 자료가 있는 클라이언트도 없다
        if self.uploads.is_empty() && self.doomed.is_empty() {
            self.have = None;
        }
    }

    /// `Tmux`: 지우기 → 닻 → 그림 자료(글 위 그림은 자리 글자 놓기) → 상대 놓기 차례로 보낸다
    fn send_tmux(&mut self, wants: &[Want], anchor: Option<(u16, u16)>, want: BTreeMap<(u32, u32), Place>, moved: bool) {
        for id in std::mem::take(&mut self.doomed) {
            self.on_term.remove(&id);
            // 자료를 지우면 터미널이 그 그림의 놓기도 지운다
            self.shown.retain(|(sid, _), _| *sid != id);
            self.push(&delete_image_cmd(id));
        }
        if anchor.is_some() && !self.anchor_sent {
            let aid = self.anchor_id();
            self.push(END_LOAD);
            self.push(&anchor_cmd(aid));
            self.on_term.insert(aid);
            self.anchor_sent = true;
            // 닻을 다시 보내면 터미널이 거기 매달린 상대 놓기를 지운다
            self.shown.clear();
        }
        for w in wants {
            let Some((key, up)) = self.uploads.iter().find(|(_, u)| u.id == w.id).map(|(k, u)| (*k, *u)) else { continue };
            if up.sent {
                continue;
            }
            // 아직 푸는 중이면 보내지 않는다 (다 풀면 깨워 다시 그린다)
            let Some(whole) = w.pic.frames() else { continue };
            let frames = match key.shape {
                Shape::Whole => Arc::new(whole.to_vec()),
                shape => match self.prep.as_mut() {
                    None => Arc::new(reshape(&w.pic, shape, w.cols, w.rows, cell())),
                    Some(p) => match p.get_or_ask(prep_key(&key), &w.pic, cell()) {
                        Some(f) => f,
                        // 뒤에서 고치는 중: 보내지 않은 채로 둔다 (끝나면 깨워 다시 그린다)
                        None => continue,
                    },
                },
            };
            self.send_image(up.id, &frames, w.z < 0);
            if w.z >= 0 {
                self.push(&virtual_cmd(up.id, w.cols, w.rows));
            }
            // 같은 번호로 자료를 다시 보내면 터미널이 그 그림의 놓기를 지운다
            self.shown.retain(|(sid, _), _| *sid != up.id);
            if let Some(u) = self.uploads.get_mut(&key) {
                u.sent = true;
            }
        }
        let gone: Vec<(u32, u32)> = self.shown.keys().filter(|k| !want.contains_key(k)).copied().collect();
        for (id, pid) in gone {
            self.shown.remove(&(id, pid));
            self.push(&delete_place_cmd(id, pid));
        }
        if let (Some((ax, ay)), Some(aid)) = (anchor, self.anchor) {
            for (k, p) in want {
                if moved || self.shown.get(&k) != Some(&p) {
                    self.push(&relative_cmd(k.0, k.1, aid, p.x as i32 - ax as i32, p.y as i32 - ay as i32, &p));
                    self.shown.insert(k, p);
                }
            }
        }
        self.anchor_at = anchor;
    }

    /// 터미널을 떠날 때($EDITOR·끝낼 때): 터미널에 있을 수 있는 그림을 모두 지우는 명령을 돌려주고 잊는다 (돌아오면 화면을 지우고 다시 보낸다)
    pub fn forget_all(&mut self) -> String {
        let mut ids: Vec<u32> = self.on_term.drain().chain(self.doomed.drain(..)).collect();
        ids.sort_unstable();
        ids.dedup();
        self.uploads.clear();
        self.have = None;
        if let Some(p) = self.prep.as_mut() {
            p.clear();
        }
        self.shown.clear();
        self.pending.clear();
        self.anchor_sent = false;
        self.anchor_at = None;
        self.waiting = false;
        self.discard_due = None;
        self.discard_armed = false;
        self.discard_rising = false;
        self.discard_waits = 0;
        self.discard_resends = 0;
        self.data_in_flight = false;
        let mut out = String::new();
        for id in ids {
            let c = delete_image_cmd(id);
            out.push_str(&if self.mode == Mode::Tmux { wrap_tmux(&c) } else { c });
        }
        out
    }
}

fn prep_key(k: &UpKey) -> crate::gfxprep::Key {
    crate::gfxprep::Key { uid: k.uid, cols: k.cols, rows: k.rows, shape: k.shape }
}

/// `Tmux`에서 보내기 전에 그림을 고친다 (뒤 스레드에서: gfxprep.rs). fill·cover(`Cut`): 자리 글자 그림은 터미널이 비율을 지켜 상자에 맞추니(Ghostty 1.4.0
/// `graphics_unicode.zig`), 쓰는 곳을 잘라 상자 비율의 픽셀로 미리 늘인다. 상자보다 큰 contain(`Shrink`): 비율을 지켜 상자 픽셀 안으로
/// 줄인다 (터미널이 전처럼 상자 안 가운데에 맞춘다). 한 변이 4096을 넘으면 비율을 지켜 줄인다
pub(crate) fn reshape(pic: &Picture, shape: Shape, cols: u16, rows: u16, cell: (u16, u16)) -> Vec<Frame> {
    let (cw, ch) = if cell.0 == 0 || cell.1 == 0 { DEFAULT_CELL } else { cell };
    let (bw, bh) = ((cols as f64 * cw as f64).max(1.0), (rows as f64 * ch as f64).max(1.0));
    let (src, w, h) = match shape {
        Shape::Cut(src) => (src, bw, bh),
        _ => {
            let (iw, ih) = (pic.width.max(1) as f64, pic.height.max(1) as f64);
            let s = (bw / iw).min(bh / ih).min(1.0);
            (Src::full(pic.width, pic.height), iw * s, ih * s)
        }
    };
    let cap = (4096.0 / w).min(4096.0 / h).min(1.0);
    let (w, h) = (((w * cap).round() as u32).max(1), ((h * cap).round() as u32).max(1));
    pic.frames()
        .unwrap_or_default()
        .iter()
        .filter_map(|f| {
            let img = image::load_from_memory_with_format(&f.png, image::ImageFormat::Png).ok()?.to_rgba8();
            let cut = image::imageops::crop_imm(&img, src.x, src.y, src.w, src.h).to_image();
            let out = image::imageops::resize(&cut, w, h, image::imageops::FilterType::Triangle);
            Some(Frame { png: crate::image_api::encode_png(&out)?, delay_ms: f.delay_ms })
        })
        .collect()
}

/// 켤 때 고른 것 ([`detect`])
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Detected {
    pub support: Support,
    /// 바깥 터미널이 가상 놓기(`U=1`)를 알고 화면 지우기에 남긴다 (Ghostty 1.4.0, kitty 0.28.0 이상): 그림 자료마다 가상 놓기를 하나
    /// 붙여 두면 화면을 지워도(크기 바뀜) 자료가 남아 놓기만 다시 하면 된다 (`Gfx::keep`). tmux 안은 늘 (그런 터미널에서만 그린다)
    pub keep: bool,
    /// 터미널에 묻는 동안 사용자가 친 키 (답이 아닌 바이트): 버리지 않고 키 읽기 스레드가 먼저 낸다
    pub typed: Vec<u8>,
}

/// 묻는 글: 그림 물음(`a=q`) → XTVERSION(`CSI > q`, 바깥 터미널 이름·판) → DA1. DA1은 모든 터미널이 답하니 그 답이 오면 끝이다
pub fn query() -> String {
    format!("{}\x1b[>q\x1b[c", apc("i=31,s=1,v=1,a=q,t=d,f=24", "AAAA"))
}

/// 켤 때 한 번: 어느 길로 그릴지. auto는 tmux 밖이면 터미널에 묻고 (raw 모드를 켠다: 대체 화면에 들어가기 전), tmux 안이면
/// tmux에 읽는다 (모듈 설명). always는 글 아래 그림도 그린다. tmux 안에서 passthrough가 켜져 있는데 붙은 클라이언트가 없으면
/// (`client_termtype`이 비었다) tmux 길로 두고 클라이언트가 붙을 때 본다 (`Gfx::note_clients`)
pub fn detect(setting: Setting, env: impl Fn(&str) -> Option<String>) -> Detected {
    let in_tmux = env("TMUX").is_some_and(|v| !v.is_empty());
    let plain = |support: Support, keep: bool| Detected { support, keep, ..Default::default() };
    match setting {
        Setting::Never => Detected::default(),
        Setting::Always if in_tmux => plain(Support::new(Mode::Tmux, true), true),
        Setting::Always => plain(Support::new(Mode::Kitty, true), env_term(&env).and_then(|t| term_draws(&t)).is_some()),
        Setting::Auto if in_tmux => match tmux_display(env("TMUX_PANE").as_deref(), "#{allow-passthrough}|#{client_termtype}").and_then(|v| tmux_start(&v)) {
            Some(under) => plain(Support::new(Mode::Tmux, under), true),
            None => Detected::default(),
        },
        Setting::Auto => match ask_terminal(&query()) {
            Some(reply) => {
                let (replies, typed) = split_replies(&reply);
                let term = xtversion(&replies).or_else(|| env_term(&env));
                let support = if answered_kitty(&replies) { Support::new(Mode::Kitty, true) } else { Support::default() };
                Detected { support, keep: support.mode == Mode::Kitty && term.and_then(|t| term_draws(&t)).is_some(), typed }
            }
            None => Detected::default(),
        },
    }
}

/// 환경 변수로 본 바깥 터미널 이름·판 (`TERM_PROGRAM`·`TERM_PROGRAM_VERSION`: Ghostty, `TERM=xterm-kitty`: kitty, 판은 모른다)
fn env_term(env: &impl Fn(&str) -> Option<String>) -> Option<String> {
    match env("TERM_PROGRAM") {
        Some(p) if p.eq_ignore_ascii_case("ghostty") => return Some(format!("ghostty {}", env("TERM_PROGRAM_VERSION").unwrap_or_default())),
        _ => {}
    }
    env("TERM").filter(|t| t == "xterm-kitty").map(|_| "kitty".to_string())
}

/// 바깥 터미널 이름·판 글(`client_termtype`, XTVERSION: `ghostty 1.4.0`·`kitty(0.36.2)`)이 자리 글자를 그리면(Ghostty 1.4.0, kitty 0.28.0
/// 이상. terminfo.dev 표에서 Ghostty 1.3.1은 자리 글자를 그리지 않았다) 상대 놓기도 아나(글 아래 그림: Ghostty 1.4.0, kitty 0.31.0 이상).
/// 판이 없는 kitty(`TERM=xterm-kitty`)는 0.31.0 이상으로 본다 (자리 글자는 2023년 판부터)
pub fn term_draws(term: &str) -> Option<bool> {
    let term = term.trim().to_ascii_lowercase();
    let name: String = term.chars().take_while(|c| c.is_ascii_alphabetic() || *c == '-').collect();
    let rest = &term[name.len()..];
    let digits: String = rest.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let mut ver = digits.split('.').map(|n| n.parse::<u32>().unwrap_or(0));
    let v = (ver.next().unwrap_or(0), ver.next().unwrap_or(0), ver.next().unwrap_or(0));
    match name.as_str() {
        "ghostty" if v >= (1, 4, 0) => Some(true),
        "kitty" if digits.is_empty() => Some(true),
        "kitty" if v >= (0, 28, 0) => Some(v >= (0, 31, 0)),
        _ => None,
    }
}

/// XTVERSION 답(`ESC P > | 이름 판 ESC \`)의 이름·판
pub fn xtversion(reply: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(reply);
    let start = s.find("\x1bP>|")? + 4;
    let end = s[start..].find("\x1b\\")? + start;
    Some(s[start..end].to_string())
}

/// 읽은 바이트를 답(그림 물음 APC, XTVERSION DCS, DA1 `ESC [ ? … c`)과 그 밖(그동안 친 키)으로 가른다
pub fn split_replies(b: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let (mut replies, mut typed) = (vec![], vec![]);
    let mut i = 0;
    // `ESC \`까지 (없으면 끝까지)
    let st_end = |from: usize| (from..b.len().saturating_sub(1)).find(|&j| b[j] == 0x1b && b[j + 1] == b'\\').map_or(b.len(), |j| j + 2);
    while i < b.len() {
        if b[i] == 0x1b && i + 1 < b.len() && matches!(b[i + 1], b'_' | b'P') {
            let end = st_end(i + 2);
            replies.extend_from_slice(&b[i..end]);
            i = end;
            continue;
        }
        if b[i] == 0x1b && i + 2 < b.len() && b[i + 1] == b'[' && b[i + 2] == b'?' {
            let mut j = i + 3;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b';') {
                j += 1;
            }
            if j < b.len() && b[j] == b'c' {
                replies.extend_from_slice(&b[i..=j]);
                i = j + 1;
                continue;
            }
        }
        typed.push(b[i]);
        i += 1;
    }
    (replies, typed)
}

/// tmux에 형식 하나를 읽는다 (`display -p`, 이 패인 기준). 사용자 tmux 서버는 읽기만 한다
fn tmux_display(pane: Option<&str>, format: &str) -> Option<String> {
    let mut cmd = std::process::Command::new("tmux");
    cmd.arg("display").arg("-p");
    if let Some(p) = pane.filter(|p| !p.is_empty()) {
        cmd.arg("-t").arg(p);
    }
    let out = cmd.arg(format).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// `allow-passthrough|client_termtype`: passthrough가 켜져 있고 바깥 터미널이 자리 글자를 그리면 상대 놓기도 아나 ([`term_draws`])
pub fn tmux_draws(v: &str) -> Option<bool> {
    let (pass, term) = v.split_once('|').unwrap_or((v, ""));
    if !matches!(pass.trim(), "on" | "all" | "1" | "2") {
        return None;
    }
    let term = term.trim();
    // 판 없는 이름(`kitty`)은 tmux가 판을 읽지 못한 것: 모른다
    if !term.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    term_draws(term)
}

/// 켤 때 (tmux 안, auto): passthrough가 켜져 있으면 늘 tmux 길로 둔다. 지금 붙은 클라이언트가 그리지 못하거나(이름이 없거나 모르는 터미널)
/// 붙은 클라이언트가 없으면 쉬다가 그릴 수 있는 터미널이 붙으면 그린다 (`Gfx::note_clients`). 글 아래 그림은 아는 터미널이면 그 판대로,
/// 모르면 그린다고 본다
pub fn tmux_start(v: &str) -> Option<bool> {
    let (pass, _) = v.split_once('|').unwrap_or((v, ""));
    if !matches!(pass.trim(), "on" | "all" | "1" | "2") {
        return None;
    }
    Some(tmux_draws(v).unwrap_or(true))
}

/// tmux 안: 이 패인의 세션에 붙은 클라이언트가 버린 출력 바이트의 합 (`#{client_discarded}`). 읽지 못하면 None
pub fn tmux_discarded() -> Option<u64> {
    let pane = std::env::var("TMUX_PANE").ok().filter(|p| !p.is_empty());
    let mut cmd = std::process::Command::new("tmux");
    cmd.arg("list-clients");
    if let Some(p) = pane {
        cmd.arg("-t").arg(p);
    }
    let out = cmd.arg("-F").arg("#{client_discarded}").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim().parse::<u64>().ok()).sum())
}

/// tmux 안 이 창을 보는 클라이언트 ([`tmux_clients`])
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Clients {
    /// 이 창에 이어진 세션들에 붙은 클라이언트 pid들 (차례대로, 쉼표로)
    pub key: String,
    /// 그중 지금 이 창을 보는 것 (passthrough를 받는 클라이언트)
    pub viewing: String,
    /// 모두 자리 글자를 그리면 상대 놓기(글 아래 그림)도 모두 아나. 하나라도 못 그리거나 붙은 클라이언트가 없으면 None
    pub draws: Option<bool>,
    /// 이름(`client_termtype`)이 빈 클라이언트가 있다 (붙은 직후이거나 XTVERSION에 답하지 않는 터미널)
    pub unnamed: bool,
}

/// 이 패인의 창에 이어진 세션들(세션 묶음 `new -t`이면 여럿)에 붙은 클라이언트와 그중 이 창을 보는 것. 읽지 못하면 None.
/// tmux 한 번: `display -p '#{window_linked_sessions_list}\t#{window_id}' ; list-clients -F …` (클라이언트의 `window_id`는 그 클라이언트가 보는 창)
pub fn tmux_clients() -> Option<Clients> {
    let pane = std::env::var("TMUX_PANE").ok().filter(|p| !p.is_empty());
    let mut cmd = std::process::Command::new("tmux");
    cmd.arg("display").arg("-p");
    if let Some(p) = pane {
        cmd.arg("-t").arg(p);
    }
    cmd.arg("#{window_linked_sessions_list}\t#{window_id}").arg(";").arg("list-clients").arg("-F").arg("#{client_pid}\t#{client_session}\t#{window_id}\t#{client_termtype}");
    let out = cmd.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(parse_clients(&String::from_utf8_lossy(&out.stdout)))
}

/// [`tmux_clients`]의 출력: 첫 줄은 이 창에 이어진 세션 이름들(쉼표로)과 이 창, 그 뒤는 서버의 모든 클라이언트 (pid, 세션, 보는 창,
/// 바깥 터미널 이름·판)
pub fn parse_clients(out: &str) -> Clients {
    let mut lines = out.lines();
    let mut head = lines.next().unwrap_or("").splitn(2, '\t');
    let linked: Vec<&str> = head.next().unwrap_or("").split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    let window = head.next().unwrap_or("").trim();
    let mut pids = vec![];
    let mut viewing = vec![];
    let mut draws = Some(true);
    let mut unnamed = false;
    for l in lines {
        let mut f = l.splitn(4, '\t');
        let (pid, session, win, term) = (f.next().unwrap_or("").trim(), f.next().unwrap_or(""), f.next().unwrap_or("").trim(), f.next().unwrap_or(""));
        if pid.is_empty() || (!linked.is_empty() && !linked.contains(&session)) {
            continue;
        }
        pids.push(pid.to_string());
        if !window.is_empty() && win == window {
            viewing.push(pid.to_string());
        }
        unnamed |= term.trim().is_empty();
        draws = match (draws, tmux_draws(&format!("on|{term}"))) {
            (Some(a), Some(b)) => Some(a && b),
            _ => None,
        };
    }
    if pids.is_empty() {
        draws = None;
    }
    pids.sort();
    viewing.sort();
    Clients { key: pids.join(","), viewing: viewing.join(","), draws, unnamed }
}

/// tmux 안 그림 번호의 맨 위 바이트: 패인 번호(`TMUX_PANE` = `%N`)에서. 패인마다 다르니 바깥 터미널 하나를 같이 쓰는 porchr-ui들의
/// 그림 번호가 겹치지 않는다 (씨로 고르면 255분의 1로 겹쳐, 닻이 겹치면 한쪽이 다른 쪽 배경을 지웠다). 패인 번호가 255 넘게 벌어지면 겹칠 수 있다
pub fn pane_high(pane: Option<&str>) -> Option<u32> {
    let n: u32 = pane?.strip_prefix('%')?.parse().ok()?;
    Some(1 + n % 255)
}

/// tmux 안에서 지금 이 패인의 passthrough가 바깥 터미널까지 가나: copy-mode·choose-tree 중이면 아니다, 그 밖에 `all`이면 늘, `on`이면
/// 이 패인이 보일 때 (이 창을 보는 클라이언트가 있고, 다른 패인을 확대하지 않았다)
pub fn tmux_pane_sendable() -> bool {
    let pane = std::env::var("TMUX_PANE").ok();
    match tmux_display(pane.as_deref(), "#{allow-passthrough}|#{window_active_clients}|#{window_zoomed_flag}|#{pane_active}|#{pane_in_mode}") {
        Some(v) => tmux_sendable(&v),
        None => true,
    }
}

pub fn tmux_sendable(v: &str) -> bool {
    let f: Vec<&str> = v.split('|').map(str::trim).collect();
    if f.len() < 5 {
        return true;
    }
    // copy-mode·choose-tree 중인 패인의 passthrough는 all이어도 버린다 (tmux 3.5a: mode면 패인 없이 써서 보낼 클라이언트를 고르지 못한다)
    if f[4] == "1" {
        return false;
    }
    if matches!(f[0], "all" | "2") {
        return true;
    }
    let clients: u32 = f[1].parse().unwrap_or(0);
    clients > 0 && (f[2] != "1" || f[3] == "1")
}

/// 그림 물음(`i=31`)에 OK로 답했나
pub fn answered_kitty(reply: &[u8]) -> bool {
    let s = String::from_utf8_lossy(reply);
    s.contains("\x1b_Gi=31;OK")
}

/// DA1 답(`ESC [ ? … c`)이 왔나
fn da1_done(b: &[u8]) -> bool {
    let mut i = 0;
    while i + 2 < b.len() {
        if b[i] == 0x1b && b[i + 1] == b'[' && b[i + 2] == b'?' {
            let mut j = i + 3;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b';') {
                j += 1;
            }
            if j < b.len() && b[j] == b'c' {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// 터미널에 묻고 DA1 답까지 읽는다 (2초까지: 먼 ssh도 기다린다. 모든 터미널이 DA1에 답하니 보통은 바로 끝난다). 표준 입력이
/// 터미널이 아니면 None. 2초를 넘겨 온 답은 전처럼 raw 모드를 끈 뒤라 화면에 찍힐 수 있다 (raw를 화면을 띄울 때까지 두면 켜는 동안
/// Ctrl+C로 끊지 못한다)
fn ask_terminal(query: &str) -> Option<Vec<u8>> {
    // SAFETY: isatty는 fd만 본다
    if unsafe { libc::isatty(0) } != 1 {
        return None;
    }
    ratatui::crossterm::terminal::enable_raw_mode().ok()?;
    let mut out = io::stdout();
    let wrote = out.write_all(query.as_bytes()).and_then(|_| out.flush()).is_ok();
    let mut buf = vec![];
    if wrote {
        let start = std::time::Instant::now();
        let limit = std::time::Duration::from_secs(2);
        while !da1_done(&buf) {
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                break;
            }
            let mut pfd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
            // SAFETY: pfd 하나를 넘긴다
            let r = unsafe { libc::poll(&mut pfd, 1, left.as_millis().max(1) as i32) };
            if r <= 0 {
                break;
            }
            let mut tmp = [0u8; 512];
            // SAFETY: tmp 크기만큼 읽는다
            let n = unsafe { libc::read(0, tmp.as_mut_ptr() as *mut libc::c_void, tmp.len()) };
            if n <= 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n as usize]);
        }
    }
    let _ = ratatui::crossterm::terminal::disable_raw_mode();
    wrote.then_some(buf)
}

/// 칸의 픽셀 크기 (터미널이 알려 주면)
pub fn cell_size(ws: &WindowSize) -> (u16, u16) {
    if ws.columns_rows.width == 0 || ws.columns_rows.height == 0 || ws.pixels.width == 0 || ws.pixels.height == 0 {
        return (0, 0);
    }
    (ws.pixels.width / ws.columns_rows.width, ws.pixels.height / ws.columns_rows.height)
}

/// 백엔드를 감싸 그림 명령을 칸 뒤에 쓴다. 화면을 지우면 `Gfx`에 알린다
pub struct GfxBackend<B: Backend + Write> {
    inner: B,
    gfx: Shared,
}

impl<B: Backend + Write> GfxBackend<B> {
    pub fn new(inner: B, gfx: Shared) -> Self {
        Self { inner, gfx }
    }

    fn cleared(&self) {
        if let Ok(mut g) = self.gfx.lock() {
            g.note_cleared();
        }
    }
}

impl<B: Backend + Write> Write for GfxBackend<B> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Write::flush(&mut self.inner)
    }
}

impl<B: Backend + Write> Backend for GfxBackend<B> {
    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        let (tmux, cmds) = self.gfx.lock().map(|mut g| (g.mode == Mode::Tmux, g.take_pending())).unwrap_or_default();
        // tmux 안에서는 그림 명령을 칸보다 먼저 쓴다: tmux는 passthrough를 쌓으면 클라이언트 출력 버퍼가 빌 때까지 넘친 출력을 버리지
        // 않는다 (3.5a `tty.c` `TTY_NOBLOCK`). 칸을 먼저 쓰면 큰 그림 상자(자리 글자)가 한도(가로×세로×8바이트)를 넘겨 버퍼를 통째로
        // 버리고 막히고, 뒤이은 그림 명령도 막힌 동안이라 버려진다 (칸은 tmux가 막힘이 풀린 뒤 다시 그리지만 그림 자료는 다시 보내지 않는다)
        if tmux && !cmds.is_empty() {
            self.inner.write_all(cmds.as_bytes())?;
        }
        self.inner.draw(content)?;
        if !tmux && !cmds.is_empty() {
            self.inner.write_all(cmds.as_bytes())?;
        }
        Ok(())
    }

    fn append_lines(&mut self, n: u16) -> io::Result<()> {
        self.inner.append_lines(n)
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        self.inner.hide_cursor()
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        self.inner.show_cursor()
    }

    fn get_cursor_position(&mut self) -> io::Result<Position> {
        self.inner.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
        self.inner.set_cursor_position(position)
    }

    fn clear(&mut self) -> io::Result<()> {
        self.cleared();
        self.inner.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
        if clear_type == ClearType::All {
            self.cleared();
        }
        self.inner.clear_region(clear_type)
    }

    fn size(&self) -> io::Result<Size> {
        self.inner.size()
    }

    fn window_size(&mut self) -> io::Result<WindowSize> {
        self.inner.window_size()
    }

    fn flush(&mut self) -> io::Result<()> {
        Backend::flush(&mut self.inner)?;
        if let Ok(mut g) = self.gfx.lock() {
            g.note_flushed(std::time::Instant::now());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cl(key: &str) -> Clients {
        Clients { key: key.into(), viewing: key.into(), draws: Some(true), ..Default::default() }
    }

    fn pic(uid: u64, frames: usize) -> Arc<Picture> {
        Arc::new(Picture::ready(uid, "x.png".into(), 16, 8, (0..frames).map(|i| Frame { png: vec![i as u8; 5], delay_ms: 40 }).collect()))
    }

    fn want(key: u64, p: &Arc<Picture>, visible: Vec<(u16, u16)>) -> Want {
        Want { key, pic: p.clone(), z: 0, bx: 2, by: 1, cols: 4, rows: 2, src: Src::full(16, 8), visible, id: 0 }
    }

    fn grid(x: u16, y: u16, w: u16, h: u16) -> Vec<(u16, u16)> {
        (y..y + h).flat_map(|yy| (x..x + w).map(move |xx| (xx, yy))).collect()
    }

    /// base64는 표준 (끝 `=` 채움)
    #[test]
    fn base64_standard() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg==");
        assert_eq!(b64(b"fo"), "Zm8=");
        assert_eq!(b64(b"foo"), "Zm9v");
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
        assert_eq!(b64(&[0, 0, 0]), "AAAA");
    }

    /// 자료는 4096글자씩: 앞은 m=1, 마지막 m=0, 둘째부터는 q·m만
    #[test]
    fn chunks_large_payloads() {
        let data = vec![7u8; 3 * 4096 / 4 * 2 + 10];
        let cmds = with_data("a=t,f=100,i=5,q=2", &data);
        assert_eq!(cmds.len(), 3);
        assert!(cmds[0].starts_with("\x1b_Ga=t,f=100,i=5,q=2,m=1;"));
        assert!(cmds[1].starts_with("\x1b_Gq=2,m=1;"));
        assert!(cmds[2].starts_with("\x1b_Gq=2,m=0;"));
        assert!(cmds.iter().all(|c| c.ends_with("\x1b\\")));
        let body: String = cmds.iter().map(|c| c.split_once(';').unwrap().1.trim_end_matches("\x1b\\")).collect();
        assert_eq!(body, b64(&data));
        // 작은 자료는 한 명령
        assert_eq!(with_data("a=t,i=1", b"ab"), vec!["\x1b_Ga=t,i=1,m=0;YWI=\x1b\\".to_string()]);
    }

    /// tmux passthrough: 안의 ESC는 둘로, 끝은 ESC \
    #[test]
    fn tmux_wrap_doubles_escapes() {
        assert_eq!(wrap_tmux("\x1b_Ga=d\x1b\\"), "\x1bPtmux;\x1b\x1b_Ga=d\x1b\x1b\\\x1b\\");
    }

    /// 프레임이 여럿이면 a=f 프레임, 첫 프레임 시간, 끝없이 돌리기
    #[test]
    fn animation_commands() {
        let p = pic(1, 3);
        let cmds = transmit(9, p.frames().unwrap());
        assert!(cmds[0].starts_with("\x1b_Ga=t,f=100,i=9,q=2,m=0;"));
        assert!(cmds[1].starts_with("\x1b_Ga=f,f=100,i=9,z=40,q=2,m=0;"));
        assert!(cmds[2].starts_with("\x1b_Ga=f,f=100,i=9,z=40,q=2,m=0;"));
        assert_eq!(cmds[3], "\x1b_Ga=a,i=9,r=1,z=40,q=2\x1b\\");
        assert_eq!(cmds[4], "\x1b_Ga=a,i=9,s=3,v=1,q=2\x1b\\");
        assert_eq!(transmit(9, pic(1, 1).frames().unwrap()).len(), 1, "한 프레임이면 돌리지 않는다");
    }

    /// 자리 글자: U+10EEEE + 줄·칸·맨 위 바이트 결합 문자, 폭 1칸
    #[test]
    fn placeholder_cells() {
        use unicode_width::UnicodeWidthStr;
        let s = placeholder(0, 2, 5);
        assert_eq!(s.chars().collect::<Vec<_>>(), vec!['\u{10EEEE}', '\u{0305}', '\u{030E}', '\u{033D}']);
        assert_eq!(s.width(), 1);
        assert_eq!(DIACRITICS[296], '\u{1D244}');
        assert!(s.len() <= 21, "tmux 칸 하나의 UTF-8 한도");
        assert!(placeholder(296, 296, 100).len() <= 21);
    }

    /// 맞추기: contain은 비율 그대로 가운데, fill은 상자 그대로, cover는 가운데를 잘라 채운다
    #[test]
    fn fit_modes() {
        // 칸 10x20 픽셀, 상자 12x6칸 = 120x120 픽셀, 그림 16x8 (가로 2배)
        let c = fit(Fit::Contain, 12, 6, (10, 20), 16, 8);
        assert_eq!((c.cols, c.rows, c.dx, c.dy), (12, 3, 0, 1));
        assert_eq!(c.src, Src::full(16, 8));
        let f = fit(Fit::Fill, 12, 6, (10, 20), 16, 8);
        assert_eq!((f.cols, f.rows, f.dx, f.dy), (12, 6, 0, 0));
        let v = fit(Fit::Cover, 12, 6, (10, 20), 16, 8);
        assert_eq!((v.cols, v.rows), (12, 6));
        assert_eq!(v.src, Src { x: 4, y: 0, w: 8, h: 8 });
        // 칸 크기를 모르면 10x20
        assert_eq!(fit(Fit::Contain, 12, 6, (0, 0), 16, 8), c);
        // 빈 상자
        assert_eq!(fit(Fit::Contain, 0, 6, (10, 20), 16, 8).cols, 0);
    }

    /// 상자 안 일부 칸이 그림에서 쓰는 곳 (비례)
    #[test]
    fn sub_source_is_proportional() {
        let src = Src { x: 0, y: 0, w: 120, h: 60 };
        assert_eq!(sub_src(src, 12, 6, 6, 0, 6, 6), Src { x: 60, y: 0, w: 60, h: 60 });
        assert_eq!(sub_src(src, 12, 6, 0, 3, 12, 1), Src { x: 0, y: 30, w: 120, h: 10 });
        assert_eq!(sub_src(Src { x: 10, y: 5, w: 8, h: 8 }, 4, 4, 1, 1, 2, 2), Src { x: 12, y: 7, w: 4, h: 4 });
    }

    /// 보이는 칸 → 직사각형: L자는 둘, 가운데 구멍은 넷
    #[test]
    fn mask_to_rects() {
        assert_eq!(rects(&grid(2, 1, 4, 3)), vec![Rect::new(2, 1, 4, 3)]);
        // 오른쪽 위 2x1이 덮였다: 줄마다 토막이라 위 줄 2칸, 아래 줄 4칸
        let l: Vec<(u16, u16)> = grid(0, 0, 4, 2).into_iter().filter(|&(x, y)| !(y == 0 && x >= 2)).collect();
        assert_eq!(rects(&l), vec![Rect::new(0, 0, 2, 1), Rect::new(0, 1, 4, 1)]);
        let hole: Vec<(u16, u16)> = grid(0, 0, 3, 3).into_iter().filter(|&p| p != (1, 1)).collect();
        assert_eq!(rects(&hole), vec![Rect::new(0, 0, 3, 1), Rect::new(0, 1, 1, 1), Rect::new(2, 1, 1, 1), Rect::new(0, 2, 3, 1)]);
        assert!(rects(&[]).is_empty());
    }

    /// Kitty: 처음 프레임에 보내고 놓는다, 같으면 아무것도, 바뀌면 그 놓기만, 덮이면 나눈다, 치우면 지운다, 그림을 놓으면(unload) 자료도 지운다
    #[test]
    fn kitty_frames_diff_placements() {
        let mut g = Gfx::new(Mode::Kitty, 0);
        let p = pic(7, 1);
        let live: HashSet<u64> = [7].into();
        g.frame(&[want(1, &p, grid(2, 1, 4, 2))], &live, None);
        let out = g.take_pending();
        let id = 1 << 24 | 1;
        assert!(out.starts_with(&format!("{END_LOAD}\x1b_Ga=t,f=100,i={id},q=2,m=0;")), "끊긴 조각 받기를 먼저 닫는다: {out:?}");
        assert!(out.contains(&format!("\x1b7\x1b[2;3H\x1b_Ga=p,i={id},p=257,c=4,r=2,x=0,y=0,w=16,h=8,z=0,C=1,q=2\x1b\\\x1b8")), "{out:?}");
        // 같은 프레임: 아무것도
        g.frame(&[want(1, &p, grid(2, 1, 4, 2))], &live, None);
        assert_eq!(g.take_pending(), "");
        // 왼쪽 두 칸이 덮였다: 오른쪽 2x2만, 그림의 오른쪽 반
        g.frame(&[want(1, &p, grid(4, 1, 2, 2))], &live, None);
        let out = g.take_pending();
        assert!(out.contains(&format!("\x1b[2;5H\x1b_Ga=p,i={id},p=257,c=2,r=2,x=8,y=0,w=8,h=8,z=0,C=1,q=2")), "{out:?}");
        assert!(!out.contains("a=t"), "다시 보내지 않는다");
        // 치웠다
        g.frame(&[], &live, None);
        assert_eq!(g.take_pending(), format!("\x1b_Ga=d,d=i,i={id},p=257,q=2\x1b\\"));
        // 그림을 놓았다(unload): 자료까지
        g.frame(&[], &HashSet::new(), None);
        assert_eq!(g.take_pending(), format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\"));
    }

    /// 같은 그림 번호가 한 프레임에 두 상자로 (같은 세션을 보이는 session window 둘, porchr#51): 놓기 번호가 겹치지 않아 둘 다 놓인다
    #[test]
    fn same_key_in_two_boxes_gets_two_placements() {
        let mut g = Gfx::new(Mode::Kitty, 0);
        let p = pic(7, 1);
        let live: HashSet<u64> = [7].into();
        let mut right = want(1, &p, grid(42, 1, 4, 2));
        right.bx = 42;
        g.frame(&[want(1, &p, grid(2, 1, 4, 2)), right], &live, None);
        let out = g.take_pending();
        assert!(out.contains("\x1b[2;3H") && out.contains("p=257,"), "왼쪽 상자: {out:?}");
        assert!(out.contains("\x1b[2;43H") && out.contains("p=258,"), "오른쪽 상자는 다음 놓기 번호: {out:?}");
        assert_eq!(g.shown.len(), 2);
    }

    /// Kitty: 화면을 지우면 다시 보내고 다시 놓는다 (Ghostty는 ED2에 놓기와 놓기 없는 그림을 지운다)
    #[test]
    fn kitty_resends_after_clear() {
        let mut g = Gfx::new(Mode::Kitty, 0);
        let p = pic(7, 1);
        let live: HashSet<u64> = [7].into();
        g.frame(&[want(1, &p, grid(2, 1, 4, 2))], &live, None);
        g.take_pending();
        g.note_cleared();
        g.frame(&[want(1, &p, grid(2, 1, 4, 2))], &live, None);
        let out = g.take_pending();
        assert!(out.contains("a=t,f=100") && out.contains("a=p,i="), "{out:?}");
        assert!(out.starts_with(&delete_place_cmd(1 << 24 | 1, 257)), "옛 놓기도 지운다 (ED2에 놓기를 남기는 터미널): {out:?}");
        assert!(!out.contains("d=I"), "자료는 다시 보낸 것으로 바꾼다");
    }

    /// Kitty + 가상 놓기를 아는 터미널(`keep`): 자료마다 가상 놓기를 붙이고, 화면을 지워도(크기 바뀜) 자료는 다시 보내지 않고 놓기만
    #[test]
    fn kitty_keeps_data_over_clear() {
        let mut g = Gfx::new(Mode::Kitty, 0);
        g.keep = true;
        let p = pic(7, 1);
        let live: HashSet<u64> = [7].into();
        g.frame(&[want(1, &p, grid(2, 1, 4, 2))], &live, None);
        let out = g.take_pending();
        let id = 1 << 24 | 1;
        assert!(out.contains("a=t,f=100") && out.contains(&keeper_cmd(id)) && out.contains("a=p,i="), "{out:?}");
        g.note_cleared();
        g.frame(&[want(1, &p, grid(2, 1, 5, 2))], &live, None);
        let out = g.take_pending();
        assert!(!out.contains("a=t") && !out.contains("U=1"), "자료·가상 놓기는 남았다: {out:?}");
        assert!(out.contains(&format!("a=p,i={id},p=257,c=5,r=2")), "놓기만 다시 (새 크기로): {out:?}");
        // 같은 크기로 다시 지워도 놓기는 다시 한다 (화면 지우기가 보이는 놓기를 지웠다)
        g.note_cleared();
        g.frame(&[want(1, &p, grid(2, 1, 5, 2))], &live, None);
        assert!(g.take_pending().contains("a=p,i="));
        // 다른 그림이 와도 자료를 보내고 가상 놓기를 붙인다. 플러그인이 놓은 그림을 버리면 자료째 (가상 놓기도) 지운다
        g.frame(&[], &HashSet::new(), None);
        assert!(g.take_pending().contains(&delete_image_cmd(id)));
    }

    /// Tmux + `keep`: 글 아래 그림 자료에 가상 놓기, 크기 바뀜엔 상대 놓기만 다시. 붙은 클라이언트가 바뀌면 모두 다시. 자리 글자 그림에는 붙이지 않는다
    #[test]
    fn tmux_keeps_under_text_data_over_resize() {
        let mut g = Gfx::new(Mode::Tmux, 0);
        g.keep = true;
        g.set_clients(Some(cl("100")));
        let p = pic(3, 1);
        let mut w = want(1, &p, grid(2, 1, 4, 2));
        w.z = -1;
        w.id = g.tmux_under_id(3);
        g.frame(&[w.clone()], &HashSet::new(), Some((9, 5)));
        let out = g.take_pending();
        assert!(out.contains("a=T,U=1") && out.contains(&wrap_tmux(&keeper_cmd(w.id))) && out.contains(",P="), "{out:?}");
        g.note_cleared();
        g.note_clients(Some(cl("100")));
        g.tmux_under_id(3);
        let mut moved = w.clone();
        moved.visible = grid(2, 1, 6, 3);
        g.frame(&[moved.clone()], &HashSet::new(), Some((9, 5)));
        let out = g.take_pending();
        assert!(!out.contains("a=t") && !out.contains("a=T") && !out.contains("U=1"), "자료·닻은 남았다: {out:?}");
        assert!(out.contains("P=") && out.contains("c=6,r=3"), "상대 놓기만 다시: {out:?}");
        g.note_cleared();
        g.note_clients(Some(cl("200")));
        g.tmux_under_id(3);
        g.frame(&[moved], &HashSet::new(), Some((9, 5)));
        let out = g.take_pending();
        assert!(out.contains("a=T,U=1") && out.contains("a=t,f=100") && out.contains(&wrap_tmux(&keeper_cmd(w.id))), "다른 터미널: 모두 다시: {out:?}");
        // 자리 글자 그림: 제 가상 놓기만
        let mut above = want(2, &pic(4, 1), vec![]);
        above.id = g.tmux_id(4, 4, 2, Shape::Whole);
        g.frame(&[above.clone()], &HashSet::new(), None);
        let out = g.take_pending();
        assert!(out.contains(&wrap_tmux(&virtual_cmd(above.id, 4, 2))) && !out.contains(&format!("p={KEEP_PID}")), "{out:?}");
    }

    /// Tmux: 명령은 passthrough로, 자료를 보내고 자리 글자 놓기(U=1). 그리지 않은 프레임에 자료를 지운다
    #[test]
    fn tmux_uploads_virtual_placement() {
        let mut g = Gfx::new(Mode::Tmux, 4);
        let p = pic(3, 1);
        let id = g.tmux_id(3, 4, 2, Shape::Whole);
        assert_eq!(id, 5 << 24 | 1, "맨 위 바이트는 프로세스 것, 아래 바이트 1부터");
        assert_eq!(g.tmux_id(3, 4, 2, Shape::Whole), id, "같은 그림·크기는 같은 번호");
        let mut w = want(1, &p, vec![]);
        w.id = id;
        g.frame(&[w.clone()], &HashSet::new(), None);
        let out = g.take_pending();
        assert!(out.starts_with(&format!("{}\x1bPtmux;\x1b\x1b_Ga=t,f=100,", wrap_tmux(END_LOAD))), "{out:?}");
        assert!(out.contains(&format!("\x1b\x1b_Ga=p,U=1,i={id},p=1,c=4,r=2,C=1,q=2\x1b\x1b\\\x1b\\")), "{out:?}");
        // 다음 프레임에도 그리면 아무것도
        assert_eq!(g.tmux_id(3, 4, 2, Shape::Whole), id);
        g.frame(&[w.clone()], &HashSet::new(), None);
        assert_eq!(g.take_pending(), "");
        // 그리지 않았다: 지운다
        g.frame(&[], &HashSet::new(), None);
        assert_eq!(g.take_pending(), wrap_tmux(&delete_image_cmd(id)));
        // 다른 크기는 다른 번호
        let id2 = g.tmux_id(3, 6, 3, Shape::Whole);
        assert_ne!(id2 & 0xFF, 0);
        assert_eq!(high_byte(id2), 5);
    }

    /// Tmux: 그림 명령을 보내면 보내기 전 버린 양을 읽고, 때가 되면 다시 읽는다. 늘었으면 더 늘지 않을 때까지 기다렸다가 자료와 놓기를
    /// 모두 다시 보낸다 (tmux가 막힌 동안 버린 passthrough는 다시 오지 않는다). 그대로면 끝. 이어서 버려지면 세 번까지만
    #[test]
    fn tmux_resends_what_tmux_discarded() {
        use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
        static DISCARDED: AtomicU64 = AtomicU64::new(1000);
        static READS: AtomicUsize = AtomicUsize::new(0);
        let mut g = Gfx::new(Mode::Tmux, 0);
        g.discard_probe = Some(|| {
            READS.fetch_add(1, Relaxed);
            Some(DISCARDED.load(Relaxed))
        });
        let p = pic(3, 1);
        let mut w = want(1, &p, vec![]);
        let frame = |g: &mut Gfx, w: &mut Want| {
            w.id = g.tmux_id(3, 4, 2, Shape::Whole);
            g.frame(&[w.clone()], &HashSet::new(), None);
            g.take_pending()
        };
        let due = |g: &mut Gfx| g.discard_due = g.discard_due.map(|_| std::time::Instant::now() - std::time::Duration::from_millis(1));
        assert!(frame(&mut g, &mut w).contains("a=t,f=100"));
        assert_eq!((READS.load(Relaxed), g.discard_seen), (1, Some(1000)), "보내기 전에 읽는다");
        assert!(g.discard_due().is_some(), "조금 뒤에 다시 읽는다");
        assert_eq!(frame(&mut g, &mut w), "", "때가 되기 전에는 읽지 않는다");
        assert_eq!(READS.load(Relaxed), 1);
        // 그대로: 끝
        due(&mut g);
        assert_eq!(frame(&mut g, &mut w), "");
        assert_eq!((READS.load(Relaxed), g.discard_due()), (2, None), "버린 양이 그대로면 끝");
        // 다른 그림을 보낸 뒤 tmux가 버렸다: 늘고 있는 동안은 기다리고, 더 늘지 않으면 모두 다시 보낸다
        let q = pic(4, 1);
        let mut w2 = want(2, &q, vec![]);
        w2.id = g.tmux_id(4, 4, 2, Shape::Whole);
        w.id = g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w.clone(), w2.clone()], &HashSet::new(), None);
        assert!(g.take_pending().contains(&format!("i={},", w2.id)));
        DISCARDED.store(90_000, Relaxed);
        let both = |g: &mut Gfx, w: &mut Want, w2: &mut Want| {
            w.id = g.tmux_id(3, 4, 2, Shape::Whole);
            w2.id = g.tmux_id(4, 4, 2, Shape::Whole);
            g.frame(&[w.clone(), w2.clone()], &HashSet::new(), None);
            g.take_pending()
        };
        due(&mut g);
        assert_eq!(both(&mut g, &mut w, &mut w2), "", "늘었다: 막힌 동안이라 아직 보내지 않는다");
        assert!(g.discard_due().is_some(), "다시 읽는다");
        DISCARDED.store(95_000, Relaxed);
        due(&mut g);
        assert_eq!(both(&mut g, &mut w, &mut w2), "", "아직 는다");
        due(&mut g);
        let out = both(&mut g, &mut w, &mut w2);
        assert!(out.contains(&format!("a=t,f=100,i={},", w.id)) && out.contains(&format!("a=t,f=100,i={},", w2.id)), "더 늘지 않으면 모두 다시 보낸다: {out:?}");
        assert!(out.contains(&format!("a=p,U=1,i={},", w.id)), "놓기도: {out:?}");
        // 다시 보낸 것도 버려지면 세 번까지
        for n in 2..=3 {
            DISCARDED.fetch_add(10_000, Relaxed);
            due(&mut g);
            assert_eq!(both(&mut g, &mut w, &mut w2), "");
            due(&mut g);
            assert!(both(&mut g, &mut w, &mut w2).contains("a=t,f=100"), "{n}째 다시 보내기");
        }
        DISCARDED.fetch_add(10_000, Relaxed);
        due(&mut g);
        both(&mut g, &mut w, &mut w2);
        due(&mut g);
        assert_eq!(both(&mut g, &mut w, &mut w2), "", "넷째는 보내지 않는다");
        assert_eq!(g.discard_due(), None);
    }

    /// Tmux: 다른 클라이언트가 계속 버려 버린 양이 이어서 늘면 3초(읽기 열 번)까지 기다리고 다시 보낸다. 읽지 못하면 늘고 있던 것도
    /// 잊는다 (다음 보내기의 그대로인 읽기가 다시 보내지 않는다). 다음 읽기는 백엔드가 다 쓴 때부터 센다
    #[test]
    fn tmux_discard_waits_are_bounded() {
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
        static DISCARDED: AtomicU64 = AtomicU64::new(0);
        static FAIL: AtomicBool = AtomicBool::new(false);
        let mut g = Gfx::new(Mode::Tmux, 0);
        g.discard_probe = Some(|| (!FAIL.load(Relaxed)).then(|| DISCARDED.load(Relaxed)));
        let p = pic(3, 1);
        let mut w = want(1, &p, vec![]);
        let frame = |g: &mut Gfx, w: &mut Want| {
            w.id = g.tmux_id(3, 4, 2, Shape::Whole);
            g.frame(&[w.clone()], &HashSet::new(), None);
            g.take_pending()
        };
        let due = |g: &mut Gfx| g.discard_due = g.discard_due.map(|_| std::time::Instant::now() - std::time::Duration::from_millis(1));
        assert!(frame(&mut g, &mut w).contains("a=t,f=100"));
        let before = g.discard_due().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        g.note_flushed(std::time::Instant::now());
        assert!(g.discard_due().unwrap() > before, "다 쓴 때부터 센다");
        g.note_flushed(std::time::Instant::now() + std::time::Duration::from_secs(9));
        assert!(g.discard_due().unwrap() < before + std::time::Duration::from_secs(1), "그림 명령을 낸 프레임 뒤 한 번만");
        for n in 1..=10 {
            DISCARDED.fetch_add(1000, Relaxed);
            due(&mut g);
            assert_eq!(frame(&mut g, &mut w), "", "{n}째: 늘고 있으면 기다린다");
        }
        DISCARDED.fetch_add(1000, Relaxed);
        due(&mut g);
        assert!(frame(&mut g, &mut w).contains("a=t,f=100"), "열 번 기다렸으면 늘어도 다시 보낸다");
        // 늘고 있는 동안 읽지 못하면 잊는다
        DISCARDED.fetch_add(1000, Relaxed);
        due(&mut g);
        assert_eq!(frame(&mut g, &mut w), "");
        FAIL.store(true, Relaxed);
        due(&mut g);
        assert_eq!(frame(&mut g, &mut w), "");
        assert_eq!(g.discard_due(), None, "읽지 못하면 그만 본다");
        FAIL.store(false, Relaxed);
        w.id = g.tmux_id(4, 4, 2, Shape::Whole);
        let q = pic(4, 1);
        let mut w2 = want(2, &q, vec![]);
        w2.id = g.tmux_id(4, 4, 2, Shape::Whole);
        g.frame(&[w2.clone()], &HashSet::new(), None);
        assert!(g.take_pending().contains(&format!("i={},", w2.id)), "새 그림을 보낸다 (지금 양을 다시 적는다)");
        due(&mut g);
        g.tmux_id(4, 4, 2, Shape::Whole);
        g.frame(&[w2.clone()], &HashSet::new(), None);
        assert_eq!(g.take_pending(), "", "그대로인 읽기는 다시 보내지 않는다 (늘고 있던 것을 잊었다)");
    }

    /// Tmux: 그림 명령을 칸보다 먼저 쓴다 (tmux는 passthrough가 쌓인 동안 넘친 출력을 버리지 않는다). Kitty는 칸 뒤에 (놓기가 칸 위에)
    #[test]
    fn tmux_writes_commands_before_cells() {
        #[derive(Default, Clone)]
        struct Out(Arc<Mutex<Vec<u8>>>);
        impl Write for Out {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        for (mode, first) in [(Mode::Tmux, true), (Mode::Kitty, false)] {
            let out = Out::default();
            let gfx: Shared = Arc::new(Mutex::new(Gfx::new(mode, 0)));
            gfx.lock().unwrap().push("<그림>");
            let mut b = GfxBackend::new(ratatui::backend::CrosstermBackend::new(out.clone()), gfx);
            let cell = Cell::new("칸");
            b.draw([(0u16, 0u16, &cell)].into_iter()).unwrap();
            Backend::flush(&mut b).unwrap();
            let s = String::from_utf8_lossy(&out.0.lock().unwrap()).into_owned();
            let (g, x) = (s.find("<그림>").unwrap(), s.find('칸').unwrap());
            assert_eq!(g < x, first, "{mode:?}: {s:?}");
        }
    }

    /// Tmux 번호의 아래 바이트는 1~255 (256색 글자색, 0은 쓰지 않는다)
    #[test]
    fn tmux_ids_stay_in_one_byte() {
        let mut g = Gfx::new(Mode::Tmux, 0);
        for i in 0..300u64 {
            let id = g.tmux_id(i, 1, 1, Shape::Whole);
            assert!((1..=255).contains(&low_byte(id)), "{id:x}");
            assert_eq!(id & 0x00FF_FF00, 0);
            // 바로 그리지 않은 것으로 지워 번호가 돈다
            g.frame(&[], &HashSet::new(), None);
        }
    }

    /// Tmux: 화면을 지운 뒤(크기 바뀜) 새 크기로 그리면 옛 번호의 자료도 지운다 (다시 보내기 전이라 `sent`가 꺼져 있어도)
    #[test]
    fn tmux_deletes_old_size_after_clear() {
        let mut g = Gfx::new(Mode::Tmux, 0);
        let p = pic(3, 1);
        let mut w = want(1, &p, vec![]);
        w.id = g.tmux_id(3, 4, 2, Shape::Whole);
        let old = w.id;
        g.frame(&[w.clone()], &HashSet::new(), None);
        g.take_pending();
        g.note_cleared();
        let mut w2 = want(1, &p, vec![]);
        (w2.cols, w2.rows) = (6, 3);
        w2.id = g.tmux_id(3, 6, 3, Shape::Whole);
        g.frame(&[w2.clone()], &HashSet::new(), None);
        let out = g.take_pending();
        assert!(out.contains(&wrap_tmux(&delete_image_cmd(old))), "{out:?}");
        assert!(out.contains(&format!("a=p,U=1,i={},p=1,c=6,r=3", w2.id)), "{out:?}");
    }

    /// Tmux: 숨은 동안 그리지 않게 된 그림의 지우기는 미뤘다가 보이면 낸다. 포커스가 들어오면(다시 붙기) 다시 보낸다
    #[test]
    fn tmux_defers_deletes_and_resends_on_focus() {
        static OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
        let mut g = Gfx::new(Mode::Tmux, 0);
        g.can_send = Some(|| OK.load(std::sync::atomic::Ordering::Relaxed));
        let p = pic(3, 1);
        let mut w = want(1, &p, vec![]);
        w.id = g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w.clone()], &HashSet::new(), None);
        g.take_pending();
        OK.store(false, std::sync::atomic::Ordering::Relaxed);
        g.probed = None;
        g.frame(&[], &HashSet::new(), None);
        assert_eq!(g.take_pending(), "", "숨은 동안은 지우기도 버려진다");
        assert!(g.has_unsent());
        let other = g.tmux_id(4, 1, 1, Shape::Whole);
        assert_ne!(other, w.id, "지우기를 미룬 번호는 다시 쓰지 않는다");
        OK.store(true, std::sync::atomic::Ordering::Relaxed);
        g.frame(&[], &HashSet::new(), None);
        assert_eq!(g.take_pending(), "", "못 보낸다는 답은 1초 동안 그대로");
        g.probed = None;
        g.frame(&[], &HashSet::new(), None);
        assert_eq!(g.take_pending(), wrap_tmux(&delete_image_cmd(w.id)));
        // 위에서 번호만 받은 그림(그리지 않았다)은 다음 프레임에 잊는다
        g.frame(&[], &HashSet::new(), None);
        assert!(!g.has_unsent());
        // 포커스: 붙은 클라이언트가 바뀌었을 때만 다시 보낸다 (Kitty는 할 것 없다)
        g.set_clients(Some(cl("100")));
        w.id = g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w.clone()], &HashSet::new(), None);
        g.take_pending();
        g.note_clients(Some(cl("100")));
        g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w.clone()], &HashSet::new(), None);
        assert_eq!(g.take_pending(), "", "같은 클라이언트 (패인·창을 바꿨을 뿐)");
        g.note_clients(Some(cl("100,200")));
        g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w], &HashSet::new(), None);
        assert!(g.take_pending().contains("a=t,f=100"), "다른 터미널이 붙었다");
        let mut k = Gfx::new(Mode::Kitty, 0);
        k.note_clients(None);
        assert!(!k.cleared);
    }

    /// 맨 위 바이트는 씨로 1~255, 아래 바이트 시작점도 씨로
    #[test]
    fn seed_picks_high_byte_and_start() {
        assert_eq!(high_byte(Gfx::new(Mode::Tmux, 254).tmux_id(1, 1, 1, Shape::Whole)), 255);
        assert_eq!(high_byte(Gfx::new(Mode::Tmux, 255).tmux_id(1, 1, 1, Shape::Whole)), 1);
        assert_eq!(low_byte(Gfx::new(Mode::Tmux, 255 * 10).tmux_id(1, 1, 1, Shape::Whole)), 11);
        assert!(placeholder(296, 296, 255).len() <= 21, "tmux 칸 하나의 UTF-8 한도");
    }

    /// 떠날 때 보낸 그림을 모두 지운다
    #[test]
    fn forget_all_deletes_sent() {
        let mut g = Gfx::new(Mode::Kitty, 0);
        let p = pic(7, 1);
        g.frame(&[want(1, &p, grid(0, 0, 1, 1))], &[7].into(), None);
        g.take_pending();
        assert_eq!(g.forget_all(), format!("\x1b_Ga=d,d=I,i={},q=2\x1b\\", 1 << 24 | 1));
        assert_eq!(g.forget_all(), "");
    }

    /// tmux 안: passthrough가 켜져 있고 바깥 터미널이 자리 글자를 그릴 때만. 보낼 수 있나 (on이면 보이는 패인·copy-mode 아닐 때)
    #[test]
    fn tmux_probes() {
        assert_eq!(tmux_draws("on|ghostty 1.4.0"), Some(true), "Ghostty 1.4.0은 자리 글자와 상대 놓기(글 아래 그림)를 안다");
        assert_eq!(tmux_draws("all|ghostty 1.5.2"), Some(true));
        assert_eq!(tmux_draws("all|ghostty 1.3.1"), None, "1.3.1은 자리 글자를 그리지 않았다");
        assert_eq!(tmux_draws("off|ghostty 1.4.0"), None);
        assert_eq!(tmux_draws("on|kitty(0.36.2)"), Some(true));
        assert_eq!(tmux_draws("on|kitty(0.30.1)"), Some(false), "kitty 0.28~0.30은 자리 글자만 (상대 놓기는 0.31부터)");
        assert_eq!(tmux_draws("on|kitty(0.27.1)"), None);
        assert_eq!(tmux_draws("on|WezTerm 20240203"), None);
        assert_eq!(tmux_draws("on|"), None);
        assert!(tmux_sendable("all|0|0|0|0"), "all이면 숨어도 간다");
        assert!(!tmux_sendable("all|1|0|1|1"), "copy-mode는 all이어도 버린다");
        assert!(tmux_sendable("on|1|0|0|0"));
        assert!(!tmux_sendable("on|0|0|1|0"), "이 창을 보는 클라이언트가 없다");
        assert!(!tmux_sendable("on|1|1|0|0"), "다른 패인을 확대했다");
        assert!(tmux_sendable("on|1|1|1|0"), "이 패인을 확대했다");
        assert!(!tmux_sendable("on|1|0|1|1"), "copy-mode");
    }

    /// Tmux: 못 보내는 동안(숨은 패인)은 자리 글자 놓기를 미루고, 보이면 보낸다. 크기가 바뀌면(다시 붙기) 다시 보낸다
    #[test]
    fn tmux_waits_until_sendable() {
        static OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let mut g = Gfx::new(Mode::Tmux, 0);
        g.can_send = Some(|| OK.load(std::sync::atomic::Ordering::Relaxed));
        let p = pic(3, 1);
        let mut w = want(1, &p, vec![]);
        w.id = g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w.clone()], &HashSet::new(), None);
        assert_eq!(g.take_pending(), "");
        assert!(g.has_unsent());
        OK.store(true, std::sync::atomic::Ordering::Relaxed);
        g.probed = None;
        g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w.clone()], &HashSet::new(), None);
        assert!(g.take_pending().contains("a=t,f=100"));
        assert!(!g.has_unsent());
        g.note_cleared();
        g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w], &HashSet::new(), None);
        assert!(g.take_pending().contains("U=1"), "화면을 지운 뒤 다시 보낸다");
    }

    /// Tmux 글 아래 그림: 닻(1x1 투명 그림의 자리 글자 놓기)을 한 번 올리고, 그림 자료는 자리 글자 놓기 없이, 보이는 직사각형마다 닻의
    /// 상대 놓기 (닻 칸에서 떨어진 칸 수). 닻이 옮으면 모두 다시 놓고, 덮이면 보이는 곳만, 닻이 없으면(보이는 칸이 없다) 놓기를 지운다
    #[test]
    fn tmux_under_text_relative_to_anchor() {
        let mut g = Gfx::new(Mode::Tmux, 0);
        let p = pic(3, 1);
        let mut w = want(1, &p, grid(2, 1, 4, 2));
        w.z = -1;
        w.id = g.tmux_under_id(3);
        let aid = g.anchor_id();
        assert_ne!(aid, w.id);
        assert_eq!(high_byte(aid), 1);
        g.frame(&[w.clone()], &HashSet::new(), Some((9, 5)));
        let out = g.take_pending();
        let anchor = wrap_tmux(&anchor_cmd(aid));
        assert!(out.starts_with(&format!("{}{anchor}", wrap_tmux(END_LOAD))), "닻을 먼저: {out:?}");
        assert!(anchor.contains(&format!("a=T,U=1,i={aid},p=1,f=32,s=1,v=1,c=1,r=1,q=2;AAAAAA==")), "{anchor:?}");
        assert!(out.contains(&format!("\x1b\x1b_Ga=t,f=100,i={},q=2,m=0;", w.id)), "그림 자료: {out:?}");
        assert!(!out.contains(&format!("U=1,i={},", w.id)), "글 아래 그림은 자리 글자 놓기가 없다: {out:?}");
        let place = |h: i32, v: i32, rest: &str| format!("a=p,i={},p=257,P={aid},Q=1,H={h},V={v},{rest},C=1,q=2", w.id);
        assert!(out.contains(&place(-7, -4, "c=4,r=2,x=0,y=0,w=16,h=8,z=-1")), "닻(9,5)에서 칸(2,1)까지: {out:?}");
        assert!(out.find("a=T,U=1").unwrap() < out.find(",P=").unwrap(), "닻 → 놓기 차례");
        // 같은 프레임: 아무것도
        g.tmux_under_id(3);
        g.frame(&[w.clone()], &HashSet::new(), Some((9, 5)));
        assert_eq!(g.take_pending(), "");
        // 닻이 옮았다: 자료는 그대로, 놓기만 새 거리로
        g.tmux_under_id(3);
        g.frame(&[w.clone()], &HashSet::new(), Some((0, 9)));
        let out = g.take_pending();
        assert_eq!(out, wrap_tmux(&format!("\x1b_G{}\x1b\\", place(2, -8, "c=4,r=2,x=0,y=0,w=16,h=8,z=-1"))));
        // 왼쪽 두 칸이 덮였다: 오른쪽 2x2만 (그림의 오른쪽 반), 같은 놓기 번호를 바꿔 놓는다
        let mut half = w.clone();
        half.visible = grid(4, 1, 2, 2);
        g.tmux_under_id(3);
        g.frame(&[half.clone()], &HashSet::new(), Some((0, 9)));
        let out = g.take_pending();
        assert!(out.contains(&place(4, -8, "c=2,r=2,x=8,y=0,w=8,h=8,z=-1")), "{out:?}");
        assert!(!out.contains("a=d"), "{out:?}");
        // 가운데 줄만 덮였다: 직사각형 둘 (위·아래), 둘째 놓기 번호 258
        let mut two = w.clone();
        two.visible = grid(2, 1, 4, 1).into_iter().chain(grid(2, 3, 4, 1)).collect();
        two.rows = 3;
        g.tmux_under_id(3);
        g.frame(&[two], &HashSet::new(), Some((0, 9)));
        let out = g.take_pending();
        assert!(out.contains(&format!("a=p,i={},p=258,P={aid},Q=1,H=2,V=-6,c=4,r=1", w.id)), "{out:?}");
        // 다 덮였다(닻 없음): 놓기를 지운다, 자료는 둔다
        g.tmux_under_id(3);
        g.frame(&[half], &HashSet::new(), None);
        let out = g.take_pending();
        assert!(out.contains(&wrap_tmux(&delete_place_cmd(w.id, 257))) && out.contains(&wrap_tmux(&delete_place_cmd(w.id, 258))), "{out:?}");
        assert!(!out.contains("d=I"), "{out:?}");
        // 치웠다: 자료를 지운다 (터미널이 그 놓기도 지운다), 닻은 둔다
        g.frame(&[], &HashSet::new(), None);
        assert_eq!(g.take_pending(), wrap_tmux(&delete_image_cmd(w.id)));
        for i in 10..300u64 {
            assert_ne!(g.tmux_id(i, 1, 1, Shape::Whole), aid, "닻 번호는 다른 그림에 주지 않는다");
            g.frame(&[], &HashSet::new(), None);
        }
        assert_eq!(g.take_pending(), "");
        assert!(g.forget_all().contains(&format!("i={aid},")), "떠날 때 닻도 지운다");
    }

    /// Tmux 글 아래 그림: 못 보내는 동안(숨은 패인·copy-mode)은 닻·자료·놓기를 미루고 1초 뒤 다시 본다. 화면을 지우면(크기 바뀜·다시 붙기)
    /// 닻과 자료를 다시 보내고 다시 놓는다 (옛 놓기는 따로 지우지 않는다: 다시 보내면 터미널이 지운다)
    #[test]
    fn tmux_under_text_waits_and_resends_after_clear() {
        static OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let mut g = Gfx::new(Mode::Tmux, 0);
        g.can_send = Some(|| OK.load(std::sync::atomic::Ordering::Relaxed));
        let p = pic(3, 1);
        let mut w = want(1, &p, grid(2, 1, 4, 2));
        w.z = -1;
        w.id = g.tmux_under_id(3);
        g.frame(&[w.clone()], &HashSet::new(), Some((9, 5)));
        assert_eq!(g.take_pending(), "");
        assert!(g.has_unsent());
        OK.store(true, std::sync::atomic::Ordering::Relaxed);
        g.probed = None;
        g.tmux_under_id(3);
        g.frame(&[w.clone()], &HashSet::new(), Some((9, 5)));
        let out = g.take_pending();
        assert!(out.contains("a=T,U=1") && out.contains("a=t,f=100") && out.contains(",P="), "{out:?}");
        assert!(!g.has_unsent());
        // 보낸 뒤 숨었다: 덮개가 바뀌어도 미룬다
        OK.store(false, std::sync::atomic::Ordering::Relaxed);
        let mut half = w.clone();
        half.visible = grid(4, 1, 2, 2);
        g.tmux_under_id(3);
        g.frame(&[half.clone()], &HashSet::new(), Some((9, 5)));
        assert_eq!(g.take_pending(), "");
        assert!(g.has_unsent(), "미룬 놓기가 있으면 다시 그린다");
        OK.store(true, std::sync::atomic::Ordering::Relaxed);
        g.probed = None;
        g.tmux_under_id(3);
        g.frame(&[half.clone()], &HashSet::new(), Some((9, 5)));
        assert!(g.take_pending().contains("H=-5,V=-4,c=2,r=2,x=8"));
        assert!(!g.has_unsent());
        g.note_cleared();
        g.tmux_under_id(3);
        g.frame(&[half], &HashSet::new(), Some((9, 5)));
        let out = g.take_pending();
        assert!(out.contains("a=T,U=1") && out.contains("a=t,f=100") && out.contains("H=-5,V=-4,c=2,r=2,x=8"), "화면을 지운 뒤 닻·자료·놓기: {out:?}");
        assert!(!out.contains("a=d"), "옛 놓기 지우기는 따로 내지 않는다: {out:?}");
    }

    /// 묻기: always는 tmux 안이면 Tmux, never는 None. 답 읽기
    #[test]
    fn settings_and_replies() {
        let tmux = |k: &str| (k == "TMUX").then(|| "/tmp/tmux-1/default,1,0".to_string());
        let plain = |_: &str| None;
        assert_eq!(detect(Setting::Always, tmux).support, Support { mode: Mode::Tmux, under_text: true });
        assert!(detect(Setting::Always, tmux).keep, "tmux 안은 자리 글자를 그리는 터미널에서만 그리니 늘 가상 놓기를 둔다");
        assert_eq!(detect(Setting::Always, plain).support, Support { mode: Mode::Kitty, under_text: true });
        assert!(!detect(Setting::Always, plain).keep, "모르는 터미널에는 가상 놓기를 보내지 않는다 (모르면 커서 자리에 그릴 수 있다)");
        let ghostty = |k: &str| match k {
            "TERM_PROGRAM" => Some("ghostty".to_string()),
            "TERM_PROGRAM_VERSION" => Some("1.4.0".to_string()),
            _ => None,
        };
        assert!(detect(Setting::Always, ghostty).keep);
        assert_eq!(detect(Setting::Never, tmux).support, Support { mode: Mode::None, under_text: false });
        assert!(!Support::new(Mode::None, true).under_text);
        assert!(answered_kitty(b"\x1b_Gi=31;OK\x1b\\\x1b[?62;22c"));
        assert!(!answered_kitty(b"\x1b[?62;22c"));
        assert!(!answered_kitty(b"\x1b_Gi=31;ENOTSUPPORTED:x\x1b\\"));
        assert!(da1_done(b"xx\x1b[?1;2c"));
        assert!(!da1_done(b"\x1b[?1;2"));
        assert_eq!(Setting::parse("auto"), Some(Setting::Auto));
        assert_eq!(Setting::parse("yes"), None);
    }

    /// 켤 때 묻기의 답 가르기: 그림 답·XTVERSION·DA1은 답, 그 사이에 친 키는 그대로 남긴다
    #[test]
    fn replies_and_typed_keys_split() {
        let (r, typed) = split_replies(b"ab\x1b_Gi=31;OK\x1b\\c\x1bP>|ghostty 1.4.0\x1b\\d\x1b[?62;22c\r\x1b[A");
        assert_eq!(typed, b"abcd\r\x1b[A".to_vec(), "답이 아닌 바이트(친 글자·화살표)는 키로 남는다");
        assert!(answered_kitty(&r));
        assert_eq!(xtversion(&r).as_deref(), Some("ghostty 1.4.0"));
        assert!(da1_done(&r));
        assert_eq!(xtversion(b"\x1bP>|kitty(0.36.2)\x1b\\"), Some("kitty(0.36.2)".to_string()));
        assert_eq!(xtversion(b"\x1b[?62c"), None, "XTVERSION을 모르는 터미널");
        // 끝나지 않은 APC(늦게 오는 중)는 답 쪽에 (키로 내지 않는다)
        let (_, typed) = split_replies(b"x\x1b_Gi=31;O");
        assert_eq!(typed, b"x".to_vec());
    }

    /// Tmux 글 위 fill·cover: 상자 크기로 고치는 일은 뒤에서, 그동안 보내지 않고(보낼 수 있나도 묻지 않는다) 끝나면 보낸다
    #[test]
    fn tmux_reshapes_off_the_draw_path() {
        static WOKE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        static PROBES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let mut g = Gfx::new(Mode::Tmux, 0);
        g.can_send = Some(|| {
            PROBES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            true
        });
        g.prep = Some(crate::gfxprep::Prep::held(Arc::new(|| {
            WOKE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })));
        let png = crate::image_api::encode_png(&image::RgbaImage::from_pixel(40, 20, image::Rgba([9, 9, 9, 255]))).unwrap();
        let p = Arc::new(Picture::ready(5, String::new(), 40, 20, vec![Frame { png, delay_ms: 0 }]));
        let shape = Shape::Cut(Src { x: 10, y: 0, w: 20, h: 20 });
        let mut w = want(1, &p, vec![]);
        w.id = g.tmux_id(5, 4, 2, shape);
        g.frame(&[w.clone()], &HashSet::new(), None);
        assert_eq!(g.take_pending(), "", "고치는 중에는 보내지 않는다");
        assert!(g.has_unsent());
        for _ in 0..3 {
            g.tmux_id(5, 4, 2, shape);
            g.frame(&[w.clone()], &HashSet::new(), None);
            assert_eq!(g.take_pending(), "");
        }
        assert_eq!(PROBES.load(std::sync::atomic::Ordering::SeqCst), 1, "고치는 동안에는 보낼 수 있나 묻지 않는다 (첫 프레임만)");
        g.prep.as_mut().unwrap().go();
        let start = std::time::Instant::now();
        while WOKE.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            assert!(start.elapsed() < std::time::Duration::from_secs(10));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let probes = PROBES.load(std::sync::atomic::Ordering::SeqCst);
        g.tmux_id(5, 4, 2, shape);
        g.frame(&[w.clone()], &HashSet::new(), None);
        let out = g.take_pending();
        assert!(out.contains("a=t,f=100") && out.contains(&wrap_tmux(&virtual_cmd(w.id, 4, 2))), "다 되면 보낸다: {out:?}");
        assert_eq!(probes, 1);
        assert_eq!(g.prep.as_ref().unwrap().runs(), 1, "고치는 동안 그린 프레임들이 일을 다시 부탁하지 않았다");
        assert!(!g.has_unsent());
        // 더 쓰지 않으면 고친 것도 버린다
        g.frame(&[], &HashSet::new(), None);
        assert!(!g.prep.as_ref().unwrap().pending(&prep_key(&UpKey { uid: 5, cols: 4, rows: 2, shape })));
    }

    /// Tmux: 자료를 보낸 뒤 읽을 때 이 패인이 숨었다(창 바꾸기·copy-mode): 전송이 끊겼을 수 있어 보이게 되면 모두 다시 보낸다
    #[test]
    fn tmux_resends_transfer_cut_by_hiding() {
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
        static SHOWN: AtomicBool = AtomicBool::new(true);
        let mut g = Gfx::new(Mode::Tmux, 0);
        g.can_send = Some(|| SHOWN.load(Relaxed));
        g.discard_probe = Some(|| Some(0));
        let p = pic(3, 1);
        let mut w = want(1, &p, vec![]);
        let mut frame = |g: &mut Gfx| {
            w.id = g.tmux_id(3, 4, 2, Shape::Whole);
            g.frame(&[w.clone()], &HashSet::new(), None);
            g.take_pending()
        };
        let due = |g: &mut Gfx| g.discard_due = g.discard_due.map(|_| std::time::Instant::now() - std::time::Duration::from_millis(1));
        assert!(frame(&mut g).contains("a=t,f=100"));
        // 그대로 보이면: 끝
        due(&mut g);
        assert_eq!(frame(&mut g), "");
        assert!(!g.cleared);
        // 다시 보낸 뒤(다시 붙기) 읽기 전에 숨었다
        g.note_clients(Some(cl("200")));
        assert!(frame(&mut g).contains("a=t,f=100"));
        SHOWN.store(false, Relaxed);
        due(&mut g);
        assert_eq!(frame(&mut g), "", "숨은 동안은 보내지 않는다");
        assert!(g.has_unsent(), "보이게 되면 다시 보낸다");
        SHOWN.store(true, Relaxed);
        g.probed = None;
        assert!(frame(&mut g).contains("a=t,f=100"), "보이게 되자 모두 다시");
        // 포커스가 나간 때 자료를 보내는 중이었고 숨었으면 (300ms 안에 돌아와 보이는 것으로 읽혀도) 다시 보낸다
        g.note_focus_out();
        assert!(!g.cleared, "보이는 채 포커스만 나갔다 (다른 패인·다른 앱)");
        SHOWN.store(false, Relaxed);
        g.note_focus_out();
        SHOWN.store(true, Relaxed);
        g.probed = None;
        assert!(frame(&mut g).contains("a=t,f=100"), "창을 바꿨다가 바로 돌아왔다");
        // 다 보낸 것을 본 뒤에 숨은 것은 다시 보내지 않는다
        due(&mut g);
        frame(&mut g);
        SHOWN.store(false, Relaxed);
        frame(&mut g);
        SHOWN.store(true, Relaxed);
        g.probed = None;
        assert!(!frame(&mut g).contains("a=t"));
    }

    /// 붙은 클라이언트: 이 창에 이어진 세션(세션 묶음)의 클라이언트만, 모두 그리면 그린다
    #[test]
    fn clients_of_linked_sessions() {
        let out = "main,main-2\t@0\n10\tmain\t@0\tghostty 1.4.0\n30\tother\t@4\tApple_Terminal\n20\tmain-2\t@1\tkitty(0.30.1)\n";
        assert_eq!(parse_clients(out), Clients { key: "10,20".into(), viewing: "10".into(), draws: Some(false), unnamed: false }, "다른 세션의 클라이언트는 빼고, 세션 묶음의 다른 창을 보는 20은 이 창을 보지 않는다, kitty 0.30은 상대 놓기를 모른다");
        assert_eq!(parse_clients("main\t@0\n10\tmain\t@0\tghostty 1.4.0\n").draws, Some(true));
        let unknown = parse_clients("main\t@0\n10\tmain\t@0\tghostty 1.4.0\n11\tmain\t@0\t\n");
        assert_eq!((unknown.draws, unknown.unnamed), (None, true), "이름을 모르는 클라이언트(Terminal.app 등)가 붙었다");
        assert_eq!(parse_clients("main\t@0\n"), Clients::default(), "붙은 클라이언트가 없다");
        assert_eq!(pane_high(Some("%3")), Some(4));
        assert_eq!(pane_high(Some("%254")), Some(255));
        assert_eq!(pane_high(Some("%255")), Some(1));
        assert_eq!(pane_high(None), None);
    }

    /// 쉬기: 못 그리는 클라이언트가 붙거나 붙은 클라이언트가 없으면 빈 칸으로 그리고, 다시 그릴 수 있게 되면 모두 다시 보낸다
    #[test]
    fn tmux_pauses_for_clients_that_cannot_draw() {
        let mut g = Gfx::new(Mode::Tmux, 0);
        g.watch_clients = true;
        g.set_clients(Some(Clients { key: String::new(), draws: None, ..Default::default() }));
        assert_eq!(g.drawing(), (Mode::None, false), "켤 때 붙은 클라이언트가 없다");
        assert!(g.watching(), "쉬는 동안은 클라이언트를 본다");
        g.note_clients(Some(cl("10")));
        assert_eq!(g.drawing(), (Mode::Tmux, true));
        let p = pic(3, 1);
        let mut w = want(1, &p, vec![]);
        w.id = g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w.clone()], &HashSet::new(), None);
        assert!(g.take_pending().contains("a=t,f=100"));
        g.note_clients(Some(Clients { key: "10,11".into(), draws: None, ..Default::default() }));
        assert_eq!(g.drawing(), (Mode::None, false), "자리 글자를 못 그리는 터미널이 같이 붙었다");
        g.note_clients(Some(Clients { key: "10".into(), draws: Some(false), ..Default::default() }));
        assert_eq!(g.drawing(), (Mode::Tmux, false), "상대 놓기를 모르는 터미널(kitty 0.30)만: 글 아래 그림은 없다");
        g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w.clone()], &HashSet::new(), None);
        assert!(!g.take_pending().contains("a=t"), "쉬다가 자료를 가진 클라이언트만 남았다: 다시 보내지 않는다 (못 그리는 터미널이 떠났을 뿐)");
        // 클라이언트 하나가 떠나기만 했다: 그대로. 새 클라이언트가 붙었다: 모두 다시
        g.note_clients(Some(cl("10,13")));
        g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w.clone()], &HashSet::new(), None);
        assert!(g.take_pending().contains("a=t,f=100"), "새 클라이언트");
        g.note_clients(Some(cl("10")));
        g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w], &HashSet::new(), None);
        assert!(!g.take_pending().contains("a=t"), "하나가 떠났을 뿐");
        g.note_clients(Some(Clients { key: "10".into(), draws: Some(false), ..Default::default() }));
        // 같은 클라이언트가 다른 세션을 보다(`switch-client`) 돌아왔다: 바깥 터미널에 자료가 그대로라 다시 보내지 않는다
        g.note_clients(Some(Clients { key: String::new(), draws: None, ..Default::default() }));
        assert_eq!(g.drawing(), (Mode::None, false));
        g.note_clients(Some(Clients { key: "10".into(), draws: Some(false), ..Default::default() }));
        let mut w2 = want(1, &p, vec![]);
        w2.id = g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w2.clone()], &HashSet::new(), None);
        assert!(!g.take_pending().contains("a=t"), "같은 클라이언트로 돌아왔다");
        // 읽지 못했다(None): 그대로
        g.note_clients(None);
        g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w2.clone()], &HashSet::new(), None);
        assert!(!g.take_pending().contains("a=t"), "읽지 못한 것을 바뀜으로 보지 않는다");
        // 이름을 모르는 클라이언트가 막 붙었다: 곧 다시 읽는다 (3초 동안), 이름을 알면 그만
        g.note_clients(Some(Clients { key: "10,12".into(), viewing: "10,12".into(), draws: None, unnamed: true }));
        assert!(g.recheck_soon());
        g.note_clients(Some(Clients { key: "10,12".into(), viewing: "10,12".into(), draws: None, unnamed: true }));
        assert!(g.recheck_soon(), "같은 클라이언트를 다시 읽어도 3초까지는 이어서");
        g.note_clients(Some(Clients { key: "10,12".into(), viewing: "10,12".into(), draws: Some(true), unnamed: false }));
        assert!(!g.recheck_soon());
        assert_eq!(g.drawing(), (Mode::Tmux, true));
        assert!(g.cleared, "이름을 알게 된 새 클라이언트(12)에는 보낸다");
        // 크기 바뀜·포커스 때 읽지 않았으면 처음 그리기 전에 읽는다 (읽지 못해도 표시는 내린다: 그리기마다 tmux를 띄우지 않게)
        g.mark_clients_stale();
        assert!(g.clients_stale());
        g.note_clients(None);
        assert!(!g.clients_stale());
        // always(`watch_clients` 꺼짐)는 쉬지 않는다
        let mut a = Gfx::new(Mode::Tmux, 0);
        a.note_clients(Some(Clients { key: "10".into(), draws: None, ..Default::default() }));
        assert_eq!(a.drawing(), (Mode::Tmux, true));
    }

    /// 세션 묶음: 다른 창을 보는 클라이언트는 그동안 보낸 자료를 받지 못한다 → 이 창으로 오면 다시 보낸다. 보낸 것 없이 돌아오면 그대로
    #[test]
    fn tmux_resends_to_a_group_client_that_missed_data() {
        let mut g = Gfx::new(Mode::Tmux, 0);
        g.watch_clients = true;
        let both = |viewing: &str| Clients { key: "10,20".into(), viewing: viewing.into(), draws: Some(true), unnamed: false };
        g.set_clients(Some(both("10,20")));
        let p = pic(3, 1);
        let mut w = want(1, &p, vec![]);
        w.id = g.tmux_id(3, 4, 2, Shape::Whole);
        g.frame(&[w.clone()], &HashSet::new(), None);
        assert!(g.take_pending().contains("a=t,f=100"));
        // 20이 다른 창으로 갔다가 그사이 보낸 것 없이 돌아왔다
        g.note_clients(Some(both("10")));
        g.note_clients(Some(both("10,20")));
        assert!(!g.cleared);
        // 20이 다른 창에 있는 동안 새 그림을 보냈다 → 20이 돌아오면 다시
        g.note_clients(Some(both("10")));
        let q = pic(4, 1);
        let mut w2 = want(2, &q, vec![]);
        w.id = g.tmux_id(3, 4, 2, Shape::Whole);
        w2.id = g.tmux_id(4, 4, 2, Shape::Whole);
        g.frame(&[w.clone(), w2.clone()], &HashSet::new(), None);
        assert!(g.take_pending().contains(&format!("i={},", w2.id)));
        g.note_clients(Some(both("10,20")));
        assert!(g.cleared, "20은 새 그림을 받지 못했다");
    }

    /// 바깥 터미널 이름·판: 자리 글자를 그리나, 상대 놓기를 아나
    #[test]
    fn terminal_names() {
        assert_eq!(term_draws("ghostty 1.4.0"), Some(true));
        assert_eq!(term_draws("ghostty 1.3.1"), None);
        assert_eq!(term_draws("kitty(0.30.1)"), Some(false));
        assert_eq!(term_draws("kitty"), Some(true), "판 없는 kitty(TERM=xterm-kitty)는 새 판으로 본다");
        assert_eq!(term_draws("WezTerm 20240203"), None);
        assert_eq!(tmux_draws("on|kitty"), None, "tmux가 판을 읽지 못한 kitty는 모른다");
        assert_eq!(tmux_start("on|"), Some(true), "붙은 클라이언트가 없으면 tmux 길로 두고 붙을 때 본다");
        assert_eq!(tmux_start("off|"), None);
        assert_eq!(tmux_start("on|ghostty 1.3.1"), Some(true), "그리지 못하는 클라이언트만 붙어 있어도 tmux 길로 두고 쉰다 (그릴 수 있는 터미널이 붙으면 그린다)");
        assert_eq!(tmux_start("on|kitty(0.30.1)"), Some(false));
    }
}
