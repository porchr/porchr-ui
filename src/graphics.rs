//! 그림 (kitty graphics protocol)의 터미널 쪽: 그리는 길을 고르고, 그림 자료를 보내고, 프레임마다 놓기를 맞춘다.
//! 플러그인 API(`porchr.image`)와 그림 파일 읽기는 image_api.rs, 어느 칸에 그림이 보이나(덮인 칸 빼기)는 view.rs다.
//!
//! - **그리는 길 (`Mode`):** `Kitty` = 터미널에 바로 놓는다 (`a=p`, 커서 자리에, z가 음수면 글 아래). `Tmux` = tmux 안: tmux는 그림을
//!   모르니 그림 자료만 passthrough(`ESC P tmux; … ESC \`)로 바깥 터미널에 보내고, 화면에는 유니코드 자리 글자(U+10EEEE + 줄·칸 결합
//!   문자, 글자색 = 그림 번호)를 글처럼 쓴다. tmux가 글자처럼 옮기고 지운다 (스크롤·창 바꾸기). 그래서 같은 칸에 글을 둘 수 없다.
//!   `None` = 못 그린다: 글 위 그림 자리는 빈 칸 (빈 상자), 글 아래 그림은 그리지 않는다
//! - **켜기:** `[ui] images = "auto"(기본) | "always" | "never"`. auto는 tmux 밖이면 켤 때 터미널에 묻는다 (`a=q` 물음 뒤 DA1: DA1
//!   답보다 먼저 그림 답이 오면 그린다). tmux 안에서는 묻지 않는다: 답이 키로 바뀌어 그 클라이언트의 활성 패인(다른 패인일 수 있다)에
//!   들어간다. 대신 tmux에 `allow-passthrough`(on·all)와 바깥 터미널 이름(`client_termtype`: 자리 글자를 그리는 Ghostty 1.4·kitty 0.28
//!   이상)을 읽는다. always는 묻지 않고 tmux 안이면 `Tmux`, 밖이면 `Kitty`
//! - **tmux 안에서 보내기:** `allow-passthrough on`이면 tmux는 숨은 패인(다른 창·확대한 다른 패인)의 passthrough를, `on`·`all` 모두
//!   copy-mode·choose-tree 중인 패인의 passthrough를 버린다. 그래서 그림 명령(보내기·지우기)은 이 패인이 보낼 수 있을 때 낸다 (못
//!   냈으면 1초마다 다시 본다). 크기가 바뀌거나, 포커스가 들어왔는데 붙은 클라이언트가 바뀌었으면(다른 터미널에서 다시 붙기: tmux는
//!   그 창의 활성 패인에만 알린다) 다시 보낸다
//! - **글 아래 그림은 tmux 밖에서만:** tmux 안에서 바로 놓으면 tmux가 그림을 몰라 창 바꾸기·copy-mode·여러 클라이언트에서 남거나
//!   어긋난다
//! - **번호:** 그림 번호의 맨 위 바이트는 프로세스마다 다르다 (tmux 안 여러 패인의 porchr-ui가 바깥 터미널 하나의 그림 번호를 같이
//!   쓴다). 자리 글자는 아래 바이트를 256색 글자색으로, 맨 위 바이트를 셋째 결합 문자로 싣는다 (tmux가 24비트 색을 줄여도 번호가 남게)
//! - **화면 지우기:** Ghostty 1.4.0은 `ESC [2J`에 보이는 놓기와, 놓기가 없어진 그림 자료를 지운다. ratatui가 크기 바뀜에 화면을
//!   지우면(`clear`) 바로 놓은 그림은 다시 보내고 다시 놓는다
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

    /// 글 아래(z < 0)에 그릴 수 있나
    pub fn under_text(self) -> bool {
        self == Mode::Kitty
    }
}

/// 켤 때 고른 길 (플러그인을 읽기 전에 정한다: 읽는 동안 `porchr.image.support()`가 본다)
static SUPPORT: Mutex<Mode> = Mutex::new(Mode::None);

pub fn support() -> Mode {
    *SUPPORT.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_support(m: Mode) {
    *SUPPORT.lock().unwrap_or_else(|e| e.into_inner()) = m;
}

/// 칸 하나의 픽셀 크기 (켤 때와 크기가 바뀔 때 main.rs가 적는다. 0이면 모른다)
static CELL: Mutex<(u16, u16)> = Mutex::new((0, 0));

pub fn cell() -> (u16, u16) {
    *CELL.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_cell(c: (u16, u16)) {
    *CELL.lock().unwrap_or_else(|e| e.into_inner()) = c;
}

/// 읽은 그림 (image_api.rs가 만든다). 프레임마다 PNG와 다음 프레임까지의 시간
#[derive(Debug)]
pub struct Picture {
    /// 프로세스 안에서 하나뿐인 번호
    pub uid: u64,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub frames: Vec<Frame>,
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
    /// `Kitty`: 덮이지 않고 보이는 화면 칸
    pub visible: Vec<(u16, u16)>,
    /// `Tmux`: 그릴 때 받은 그림 번호 (`Gfx::tmux_id`)
    pub id: u32,
}

/// 보낸 그림 하나: `Kitty`는 그림마다, `Tmux`는 그림·상자 크기·쓰는 곳마다 (자리 글자 놓기가 그림 번호마다 하나)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct UpKey {
    uid: u64,
    cols: u16,
    rows: u16,
    src: Option<Src>,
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
    /// 그림 번호의 맨 위 바이트 (프로세스마다 고른다, 1~255: tmux 안 여러 porchr-ui가 바깥 터미널 하나를 같이 쓴다)
    high: u32,
    next: u32,
    uploads: HashMap<UpKey, Up>,
    /// 터미널에 바로 놓은 것: (그림 번호, 놓기 번호) → 자리
    shown: HashMap<(u32, u32), Place>,
    /// 터미널에 있을 수 있는 그림 번호 (보낸 적이 있고 아직 지우지 않았다): 지울 때 `sent`와 상관없이 지운다
    on_term: HashSet<u32>,
    /// `Tmux`: 보내지 못해(숨은 패인) 미룬 지우기
    doomed: Vec<u32>,
    /// 다음에 백엔드가 쓸 명령
    pending: String,
    /// 화면을 지웠다·다시 붙었다 (다음 프레임에 다시 보내고 놓는다)
    cleared: bool,
    /// `Tmux`: 지금 그림 명령을 보낼 수 있나 (이 패인이 보이나). 없으면 늘 보낸다 (시험)
    pub can_send: Option<fn() -> bool>,
    /// 마지막으로 "못 보낸다"고 본 때 (그 뒤 1초는 묻지 않는다. "보낸다"는 담아 두지 않는다: 창을 바꾼 바로 뒤의 명령이 버려진다)
    probed: Option<std::time::Instant>,
    /// `Tmux`: 이 세션에 붙은 클라이언트 (포커스가 들어올 때 바뀌었으면 다시 보낸다)
    clients: Option<String>,
}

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
            high: 1 + seed % 255,
            next: (seed / 255) % 255,
            uploads: HashMap::new(),
            shown: HashMap::new(),
            on_term: HashSet::new(),
            doomed: vec![],
            pending: String::new(),
            cleared: false,
            can_send: None,
            probed: None,
            clients: None,
        }
    }

    /// 새 그림 번호: 맨 위 바이트는 프로세스 것. `Tmux`면 아래 바이트(256색 글자색)가 1~255, 가운데 두 바이트는 0.
    /// 터미널에 남았을 수 있는 번호(지우기를 미뤘다)는 쓰지 않는다
    fn alloc(&mut self) -> u32 {
        let used: HashSet<u32> = self.uploads.values().map(|u| u.id).chain(self.doomed.iter().copied()).collect();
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
    pub fn tmux_id(&mut self, uid: u64, cols: u16, rows: u16, src: Option<Src>) -> u32 {
        let key = UpKey { uid, cols, rows, src };
        if let Some(u) = self.uploads.get_mut(&key) {
            u.used = true;
            return u.id;
        }
        let id = self.alloc();
        self.uploads.insert(key, Up { id, sent: false, used: true });
        id
    }

    /// 화면을 지웠다 (백엔드 `clear`)
    pub fn note_cleared(&mut self) {
        self.cleared = true;
    }

    /// 포커스가 들어왔다: `Tmux`면 다른 터미널에서 다시 붙었을 수 있다 (같은 크기면 크기 바뀜이 없다). 붙은 클라이언트(`clients`)가
    /// 바뀌었을 때만 다시 보낸다 (`focus-events on`이면 패인·창을 바꿀 때마다 온다). 클라이언트를 모르면 다시 보낸다
    pub fn note_focus_in(&mut self, clients: Option<String>) {
        if self.mode != Mode::Tmux {
            return;
        }
        if clients.is_none() || clients != self.clients {
            self.cleared = true;
        }
        self.clients = clients;
    }

    /// 켤 때 붙어 있던 클라이언트
    pub fn set_clients(&mut self, clients: Option<String>) {
        self.clients = clients;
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

    /// 그림 자료를 보낸다 (끊긴 조각 받기를 먼저 닫는다)
    fn send_image(&mut self, id: u32, frames: &[Frame]) {
        self.push(END_LOAD);
        for c in transmit(id, frames) {
            self.push(&c);
        }
        self.on_term.insert(id);
    }

    /// 한 프레임: 바라는 그림(`wants`)에 맞춰 보내기·놓기·지우기 명령을 쌓는다. `live`는 플러그인이 아직 쥔 그림 (`Kitty`는 그것만 자료를 둔다)
    pub fn frame(&mut self, wants: &[Want], live: &HashSet<u64>) {
        if self.cleared {
            self.cleared = false;
            // Kitty: 터미널이 놓기와 놓기 없는 자료를 지웠다 (그래도 옛 놓기를 지운다: ED2에 놓기를 남기는 터미널이면 유령이 된다).
            // Tmux: 다른 터미널에서 다시 붙었을 수 있다 (자리 글자 놓기도 다시)
            let old: Vec<(u32, u32)> = self.shown.drain().map(|(k, _)| k).collect();
            for (id, pid) in old {
                self.push(&delete_place_cmd(id, pid));
            }
            for u in self.uploads.values_mut() {
                u.sent = false;
            }
        }
        match self.mode {
            Mode::None => {}
            Mode::Kitty => self.frame_kitty(wants, live),
            Mode::Tmux => self.frame_tmux(wants),
        }
    }

    fn frame_kitty(&mut self, wants: &[Want], live: &HashSet<u64>) {
        let mut want: BTreeMap<(u32, u32), Place> = BTreeMap::new();
        for w in wants {
            let key = UpKey { uid: w.pic.uid, cols: 0, rows: 0, src: None };
            let id = match self.uploads.get(&key) {
                Some(u) => u.id,
                None => {
                    let id = self.alloc();
                    self.uploads.insert(key, Up { id, sent: false, used: true });
                    id
                }
            };
            if !self.uploads[&key].sent {
                self.send_image(id, &w.pic.frames);
                if let Some(u) = self.uploads.get_mut(&key) {
                    u.sent = true;
                }
            }
            for (k, r) in rects(&w.visible).into_iter().take(255).enumerate() {
                let (ox, oy) = ((r.x as i32 - w.bx).max(0) as u16, (r.y as i32 - w.by).max(0) as u16);
                let src = sub_src(w.src, w.cols, w.rows, ox, oy, r.width, r.height);
                let pid = ((w.key as u32) & 0x00FF_FFFF) << 8 | (k as u32 + 1);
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

    /// `Tmux`: 보내지 못한 그림 자료나 지우기가 있나 (그리는 쪽이 1초 뒤에 다시 그린다)
    pub fn has_unsent(&self) -> bool {
        self.mode == Mode::Tmux && (!self.doomed.is_empty() || self.uploads.values().any(|u| !u.sent))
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

    fn frame_tmux(&mut self, wants: &[Want]) {
        // 이 프레임에 그리지 않은 것은 바깥 터미널에서 지운다 (자리 글자가 없으니 보이지 않는다. 다시 놓으면 다시 보낸다).
        // 터미널에 있을 수 있는 번호면 `sent`와 상관없이 (화면을 지운 뒤 다시 보내기 전에 크기가 바뀌었어도)
        let unused: Vec<UpKey> = self.uploads.iter().filter(|(_, u)| !u.used).map(|(k, _)| *k).collect();
        for k in unused {
            if let Some(u) = self.uploads.remove(&k) {
                if self.on_term.contains(&u.id) {
                    self.doomed.push(u.id);
                }
            }
        }
        let unsent = wants.iter().any(|w| self.uploads.values().any(|u| u.id == w.id && !u.sent));
        if (unsent || !self.doomed.is_empty()) && self.sendable() {
            for id in std::mem::take(&mut self.doomed) {
                self.on_term.remove(&id);
                self.push(&delete_image_cmd(id));
            }
            for w in wants {
                let Some((key, up)) = self.uploads.iter().find(|(_, u)| u.id == w.id).map(|(k, u)| (*k, *u)) else { continue };
                if up.sent {
                    continue;
                }
                let frames = match key.src {
                    Some(src) => reshape(&w.pic, src, w.cols, w.rows, cell()),
                    None => w.pic.frames.clone(),
                };
                self.send_image(up.id, &frames);
                self.push(&virtual_cmd(up.id, w.cols, w.rows));
                if let Some(u) = self.uploads.get_mut(&key) {
                    u.sent = true;
                }
            }
        }
        for u in self.uploads.values_mut() {
            u.used = false;
        }
    }

    /// 터미널을 떠날 때($EDITOR·끝낼 때): 터미널에 있을 수 있는 그림을 모두 지우는 명령을 돌려주고 잊는다 (돌아오면 화면을 지우고 다시 보낸다)
    pub fn forget_all(&mut self) -> String {
        let mut ids: Vec<u32> = self.on_term.drain().chain(self.doomed.drain(..)).collect();
        ids.sort_unstable();
        ids.dedup();
        self.uploads.clear();
        self.shown.clear();
        self.pending.clear();
        let mut out = String::new();
        for id in ids {
            let c = delete_image_cmd(id);
            out.push_str(&if self.mode == Mode::Tmux { wrap_tmux(&c) } else { c });
        }
        out
    }
}

/// `Tmux`에서 fill·cover: 자리 글자 그림은 터미널이 비율을 지켜 상자에 맞추니(Ghostty 1.4.0 `graphics_unicode.zig`), 쓰는 곳을 잘라
/// 상자 비율의 픽셀로 미리 늘인다
fn reshape(pic: &Picture, src: Src, cols: u16, rows: u16, cell: (u16, u16)) -> Vec<Frame> {
    let (cw, ch) = if cell.0 == 0 || cell.1 == 0 { DEFAULT_CELL } else { cell };
    let (w, h) = ((cols as u32 * cw as u32).clamp(1, 4096), (rows as u32 * ch as u32).clamp(1, 4096));
    pic.frames
        .iter()
        .filter_map(|f| {
            let img = image::load_from_memory_with_format(&f.png, image::ImageFormat::Png).ok()?.to_rgba8();
            let cut = image::imageops::crop_imm(&img, src.x, src.y, src.w, src.h).to_image();
            let out = image::imageops::resize(&cut, w, h, image::imageops::FilterType::Triangle);
            Some(Frame { png: crate::image_api::encode_png(&out)?, delay_ms: f.delay_ms })
        })
        .collect()
}

/// 켤 때 한 번: 어느 길로 그릴지. auto는 tmux 밖이면 터미널에 묻고 (raw 모드를 잠깐 켠다: 대체 화면에 들어가기 전), tmux 안이면
/// tmux에 읽는다 (모듈 설명)
pub fn detect(setting: Setting, env: impl Fn(&str) -> Option<String>) -> Mode {
    let in_tmux = env("TMUX").is_some_and(|v| !v.is_empty());
    match setting {
        Setting::Never => Mode::None,
        Setting::Always if in_tmux => Mode::Tmux,
        Setting::Always => Mode::Kitty,
        Setting::Auto if in_tmux => match tmux_display(env("TMUX_PANE").as_deref(), "#{allow-passthrough}|#{client_termtype}") {
            Some(v) if tmux_draws(&v) => Mode::Tmux,
            _ => Mode::None,
        },
        Setting::Auto => match ask_terminal(&format!("{}\x1b[c", apc("i=31,s=1,v=1,a=q,t=d,f=24", "AAAA"))) {
            Some(reply) if answered_kitty(&reply) => Mode::Kitty,
            _ => Mode::None,
        },
    }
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

/// `allow-passthrough|client_termtype`: passthrough가 켜져 있고 바깥 터미널이 자리 글자를 그리나 (Ghostty 1.4.0, kitty 0.28.0 이상.
/// terminfo.dev 표에서 Ghostty 1.3.1은 자리 글자를 그리지 않았다)
pub fn tmux_draws(v: &str) -> bool {
    let (pass, term) = v.split_once('|').unwrap_or((v, ""));
    if !matches!(pass.trim(), "on" | "all" | "1" | "2") {
        return false;
    }
    let term = term.trim().to_ascii_lowercase();
    let name: String = term.chars().take_while(|c| c.is_ascii_alphabetic() || *c == '-').collect();
    let rest = &term[name.len()..];
    let digits: String = rest.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let mut ver = digits.split('.').map(|n| n.parse::<u32>().unwrap_or(0));
    let v = (ver.next().unwrap_or(0), ver.next().unwrap_or(0), ver.next().unwrap_or(0));
    match name.as_str() {
        "ghostty" => v >= (1, 4, 0),
        "kitty" => v >= (0, 28, 0),
        _ => false,
    }
}

/// tmux 안: 이 패인의 세션에 붙은 클라이언트 (pid, 줄마다). 읽지 못하면 None
pub fn tmux_clients() -> Option<String> {
    let pane = std::env::var("TMUX_PANE").ok().filter(|p| !p.is_empty());
    let mut cmd = std::process::Command::new("tmux");
    cmd.arg("list-clients");
    if let Some(p) = pane {
        cmd.arg("-t").arg(p);
    }
    let out = cmd.arg("-F").arg("#{client_pid}").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let mut pids: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect();
    pids.sort();
    Some(pids.join(","))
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

/// 터미널에 묻고 DA1 답까지 읽는다 (0.5초까지). 표준 입력이 터미널이 아니면 None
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
        let limit = std::time::Duration::from_millis(500);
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
        self.inner.draw(content)?;
        let cmds = self.gfx.lock().map(|mut g| g.take_pending()).unwrap_or_default();
        if !cmds.is_empty() {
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
        Backend::flush(&mut self.inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pic(uid: u64, frames: usize) -> Arc<Picture> {
        Arc::new(Picture { uid, path: "x.png".into(), width: 16, height: 8, frames: (0..frames).map(|i| Frame { png: vec![i as u8; 5], delay_ms: 40 }).collect() })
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
        let cmds = transmit(9, &p.frames);
        assert!(cmds[0].starts_with("\x1b_Ga=t,f=100,i=9,q=2,m=0;"));
        assert!(cmds[1].starts_with("\x1b_Ga=f,f=100,i=9,z=40,q=2,m=0;"));
        assert!(cmds[2].starts_with("\x1b_Ga=f,f=100,i=9,z=40,q=2,m=0;"));
        assert_eq!(cmds[3], "\x1b_Ga=a,i=9,r=1,z=40,q=2\x1b\\");
        assert_eq!(cmds[4], "\x1b_Ga=a,i=9,s=3,v=1,q=2\x1b\\");
        assert_eq!(transmit(9, &pic(1, 1).frames).len(), 1, "한 프레임이면 돌리지 않는다");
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
        g.frame(&[want(1, &p, grid(2, 1, 4, 2))], &live);
        let out = g.take_pending();
        let id = 1 << 24 | 1;
        assert!(out.starts_with(&format!("{END_LOAD}\x1b_Ga=t,f=100,i={id},q=2,m=0;")), "끊긴 조각 받기를 먼저 닫는다: {out:?}");
        assert!(out.contains(&format!("\x1b7\x1b[2;3H\x1b_Ga=p,i={id},p=257,c=4,r=2,x=0,y=0,w=16,h=8,z=0,C=1,q=2\x1b\\\x1b8")), "{out:?}");
        // 같은 프레임: 아무것도
        g.frame(&[want(1, &p, grid(2, 1, 4, 2))], &live);
        assert_eq!(g.take_pending(), "");
        // 왼쪽 두 칸이 덮였다: 오른쪽 2x2만, 그림의 오른쪽 반
        g.frame(&[want(1, &p, grid(4, 1, 2, 2))], &live);
        let out = g.take_pending();
        assert!(out.contains(&format!("\x1b[2;5H\x1b_Ga=p,i={id},p=257,c=2,r=2,x=8,y=0,w=8,h=8,z=0,C=1,q=2")), "{out:?}");
        assert!(!out.contains("a=t"), "다시 보내지 않는다");
        // 치웠다
        g.frame(&[], &live);
        assert_eq!(g.take_pending(), format!("\x1b_Ga=d,d=i,i={id},p=257,q=2\x1b\\"));
        // 그림을 놓았다(unload): 자료까지
        g.frame(&[], &HashSet::new());
        assert_eq!(g.take_pending(), format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\"));
    }

    /// Kitty: 화면을 지우면 다시 보내고 다시 놓는다 (Ghostty는 ED2에 놓기와 놓기 없는 그림을 지운다)
    #[test]
    fn kitty_resends_after_clear() {
        let mut g = Gfx::new(Mode::Kitty, 0);
        let p = pic(7, 1);
        let live: HashSet<u64> = [7].into();
        g.frame(&[want(1, &p, grid(2, 1, 4, 2))], &live);
        g.take_pending();
        g.note_cleared();
        g.frame(&[want(1, &p, grid(2, 1, 4, 2))], &live);
        let out = g.take_pending();
        assert!(out.contains("a=t,f=100") && out.contains("a=p,i="), "{out:?}");
        assert!(out.starts_with(&delete_place_cmd(1 << 24 | 1, 257)), "옛 놓기도 지운다 (ED2에 놓기를 남기는 터미널): {out:?}");
        assert!(!out.contains("d=I"), "자료는 다시 보낸 것으로 바꾼다");
    }

    /// Tmux: 명령은 passthrough로, 자료를 보내고 자리 글자 놓기(U=1). 그리지 않은 프레임에 자료를 지운다
    #[test]
    fn tmux_uploads_virtual_placement() {
        let mut g = Gfx::new(Mode::Tmux, 4);
        let p = pic(3, 1);
        let id = g.tmux_id(3, 4, 2, None);
        assert_eq!(id, 5 << 24 | 1, "맨 위 바이트는 프로세스 것, 아래 바이트 1부터");
        assert_eq!(g.tmux_id(3, 4, 2, None), id, "같은 그림·크기는 같은 번호");
        let mut w = want(1, &p, vec![]);
        w.id = id;
        g.frame(&[w.clone()], &HashSet::new());
        let out = g.take_pending();
        assert!(out.starts_with(&format!("{}\x1bPtmux;\x1b\x1b_Ga=t,f=100,", wrap_tmux(END_LOAD))), "{out:?}");
        assert!(out.contains(&format!("\x1b\x1b_Ga=p,U=1,i={id},p=1,c=4,r=2,C=1,q=2\x1b\x1b\\\x1b\\")), "{out:?}");
        // 다음 프레임에도 그리면 아무것도
        assert_eq!(g.tmux_id(3, 4, 2, None), id);
        g.frame(&[w.clone()], &HashSet::new());
        assert_eq!(g.take_pending(), "");
        // 그리지 않았다: 지운다
        g.frame(&[], &HashSet::new());
        assert_eq!(g.take_pending(), wrap_tmux(&delete_image_cmd(id)));
        // 다른 크기는 다른 번호
        let id2 = g.tmux_id(3, 6, 3, None);
        assert_ne!(id2 & 0xFF, 0);
        assert_eq!(high_byte(id2), 5);
    }

    /// Tmux 번호의 아래 바이트는 1~255 (256색 글자색, 0은 쓰지 않는다)
    #[test]
    fn tmux_ids_stay_in_one_byte() {
        let mut g = Gfx::new(Mode::Tmux, 0);
        for i in 0..300u64 {
            let id = g.tmux_id(i, 1, 1, None);
            assert!((1..=255).contains(&low_byte(id)), "{id:x}");
            assert_eq!(id & 0x00FF_FF00, 0);
            // 바로 그리지 않은 것으로 지워 번호가 돈다
            g.frame(&[], &HashSet::new());
        }
    }

    /// Tmux: 화면을 지운 뒤(크기 바뀜) 새 크기로 그리면 옛 번호의 자료도 지운다 (다시 보내기 전이라 `sent`가 꺼져 있어도)
    #[test]
    fn tmux_deletes_old_size_after_clear() {
        let mut g = Gfx::new(Mode::Tmux, 0);
        let p = pic(3, 1);
        let mut w = want(1, &p, vec![]);
        w.id = g.tmux_id(3, 4, 2, None);
        let old = w.id;
        g.frame(&[w.clone()], &HashSet::new());
        g.take_pending();
        g.note_cleared();
        let mut w2 = want(1, &p, vec![]);
        (w2.cols, w2.rows) = (6, 3);
        w2.id = g.tmux_id(3, 6, 3, None);
        g.frame(&[w2.clone()], &HashSet::new());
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
        w.id = g.tmux_id(3, 4, 2, None);
        g.frame(&[w.clone()], &HashSet::new());
        g.take_pending();
        OK.store(false, std::sync::atomic::Ordering::Relaxed);
        g.probed = None;
        g.frame(&[], &HashSet::new());
        assert_eq!(g.take_pending(), "", "숨은 동안은 지우기도 버려진다");
        assert!(g.has_unsent());
        let other = g.tmux_id(4, 1, 1, None);
        assert_ne!(other, w.id, "지우기를 미룬 번호는 다시 쓰지 않는다");
        OK.store(true, std::sync::atomic::Ordering::Relaxed);
        g.frame(&[], &HashSet::new());
        assert_eq!(g.take_pending(), "", "못 보낸다는 답은 1초 동안 그대로");
        g.probed = None;
        g.frame(&[], &HashSet::new());
        assert_eq!(g.take_pending(), wrap_tmux(&delete_image_cmd(w.id)));
        // 위에서 번호만 받은 그림(그리지 않았다)은 다음 프레임에 잊는다
        g.frame(&[], &HashSet::new());
        assert!(!g.has_unsent());
        // 포커스: 붙은 클라이언트가 바뀌었을 때만 다시 보낸다 (Kitty는 할 것 없다)
        g.set_clients(Some("100".into()));
        w.id = g.tmux_id(3, 4, 2, None);
        g.frame(&[w.clone()], &HashSet::new());
        g.take_pending();
        g.note_focus_in(Some("100".into()));
        g.tmux_id(3, 4, 2, None);
        g.frame(&[w.clone()], &HashSet::new());
        assert_eq!(g.take_pending(), "", "같은 클라이언트 (패인·창을 바꿨을 뿐)");
        g.note_focus_in(Some("100,200".into()));
        g.tmux_id(3, 4, 2, None);
        g.frame(&[w], &HashSet::new());
        assert!(g.take_pending().contains("a=t,f=100"), "다른 터미널이 붙었다");
        let mut k = Gfx::new(Mode::Kitty, 0);
        k.note_focus_in(None);
        assert!(!k.cleared);
    }

    /// 맨 위 바이트는 씨로 1~255, 아래 바이트 시작점도 씨로
    #[test]
    fn seed_picks_high_byte_and_start() {
        assert_eq!(high_byte(Gfx::new(Mode::Tmux, 254).tmux_id(1, 1, 1, None)), 255);
        assert_eq!(high_byte(Gfx::new(Mode::Tmux, 255).tmux_id(1, 1, 1, None)), 1);
        assert_eq!(low_byte(Gfx::new(Mode::Tmux, 255 * 10).tmux_id(1, 1, 1, None)), 11);
        assert!(placeholder(296, 296, 255).len() <= 21, "tmux 칸 하나의 UTF-8 한도");
    }

    /// 떠날 때 보낸 그림을 모두 지운다
    #[test]
    fn forget_all_deletes_sent() {
        let mut g = Gfx::new(Mode::Kitty, 0);
        let p = pic(7, 1);
        g.frame(&[want(1, &p, grid(0, 0, 1, 1))], &[7].into());
        g.take_pending();
        assert_eq!(g.forget_all(), format!("\x1b_Ga=d,d=I,i={},q=2\x1b\\", 1 << 24 | 1));
        assert_eq!(g.forget_all(), "");
    }

    /// tmux 안: passthrough가 켜져 있고 바깥 터미널이 자리 글자를 그릴 때만. 보낼 수 있나 (on이면 보이는 패인·copy-mode 아닐 때)
    #[test]
    fn tmux_probes() {
        assert!(tmux_draws("on|ghostty 1.4.0"));
        assert!(tmux_draws("all|ghostty 1.5.2"));
        assert!(!tmux_draws("all|ghostty 1.3.1"), "1.3.1은 자리 글자를 그리지 않았다");
        assert!(!tmux_draws("off|ghostty 1.4.0"));
        assert!(tmux_draws("on|kitty(0.36.2)"));
        assert!(!tmux_draws("on|kitty(0.27.1)"));
        assert!(!tmux_draws("on|WezTerm 20240203"));
        assert!(!tmux_draws("on|"));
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
        w.id = g.tmux_id(3, 4, 2, None);
        g.frame(&[w.clone()], &HashSet::new());
        assert_eq!(g.take_pending(), "");
        assert!(g.has_unsent());
        OK.store(true, std::sync::atomic::Ordering::Relaxed);
        g.probed = None;
        g.tmux_id(3, 4, 2, None);
        g.frame(&[w.clone()], &HashSet::new());
        assert!(g.take_pending().contains("a=t,f=100"));
        assert!(!g.has_unsent());
        g.note_cleared();
        g.tmux_id(3, 4, 2, None);
        g.frame(&[w], &HashSet::new());
        assert!(g.take_pending().contains("U=1"), "화면을 지운 뒤 다시 보낸다");
    }

    /// 묻기: always는 tmux 안이면 Tmux, never는 None. 답 읽기
    #[test]
    fn settings_and_replies() {
        let tmux = |k: &str| (k == "TMUX").then(|| "/tmp/tmux-1/default,1,0".to_string());
        let plain = |_: &str| None;
        assert_eq!(detect(Setting::Always, tmux), Mode::Tmux);
        assert_eq!(detect(Setting::Always, plain), Mode::Kitty);
        assert_eq!(detect(Setting::Never, tmux), Mode::None);
        assert!(answered_kitty(b"\x1b_Gi=31;OK\x1b\\\x1b[?62;22c"));
        assert!(!answered_kitty(b"\x1b[?62;22c"));
        assert!(!answered_kitty(b"\x1b_Gi=31;ENOTSUPPORTED:x\x1b\\"));
        assert!(da1_done(b"xx\x1b[?1;2c"));
        assert!(!da1_done(b"\x1b[?1;2"));
        assert_eq!(Setting::parse("auto"), Some(Setting::Auto));
        assert_eq!(Setting::parse("yes"), None);
    }
}
