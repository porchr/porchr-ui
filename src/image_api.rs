//! 플러그인 API 3의 그림 (`porchr.image`): 그림 파일 읽기와 플러그인이 놓은 그림의 저장소. 터미널에 보내고 놓는 것은 graphics.rs,
//! 어느 칸에 보이나는 view.rs (`stamp_images`·`publish_images`)다.
//!
//! - `porchr.image.load(path)` → 그림 번호, 못 읽으면 nil과 까닭 글. PNG·GIF·JPEG·WebP (GIF는 프레임마다 PNG로 바꿔 둔다: 터미널이 돌린다).
//!   파일 머리(크기·프레임 수)와 한도는 바로 보고, 프레임을 푸는 것은 뒤 스레드가 한다 (그동안 그 그림 칸은 비어 보인다. 풀다 난 오류는
//!   엔진이 알리고 그 그림은 그리지 않는다: 놓기는 자리를 차지하지 않고, 그 파일이 그대로면 다음 load는 바로 nil과 까닭 글).
//!   상대 경로는 읽는 중인 플러그인의 시작 파일(`entry`)이 있는 폴더에서 (그 뒤에는 절대 경로를 준다: `info(img).path`).
//!   한도: 파일 64 MiB, 한 변 8192픽셀, GIF 프레임 500개 (다 푼 픽셀 512 MiB)
//! - `porchr.image.info(img)` → `{ width, height, frames, path }` (픽셀), 없으면 nil
//! - `porchr.image.unload(img)` → 있었나. 그 그림의 놓기도 지운다
//! - `porchr.image.place(img, opts)` → 놓기 번호. opts: `win`(창 이름·번호, 엔진 창 `"input"`·`"transcript"`도: 꼭 준다), `row`·`col`
//!   (창 글 칸 안, 0부터, 음수면 위·왼쪽으로 나간다), `width`·`height`(칸 수나 `"50%"`: 창 글 칸의, 없으면 그 자리부터 창 끝까지),
//!   `fit`(`"contain"` 기본·`"fill"`·`"cover"`), `z`(정수, 기본 0: 0 이상은 글 위, 음수는 글 아래, -1073741824보다 작으면 바탕색이 있는 칸 밑)
//!   대화 창(`win = "transcript"`)에서만 `float`(`"left"`·`"right"`): 대화 글이 비켜 흐르는 그림 상자 (boxflow.rs). 상자는 대화 글 안에 붙는다:
//!   `anchor`(`"end"` 기본: 상자 아래 끝이 대화 마지막 줄, `"start"`: 대화 첫 줄, seq 번호: 그 이벤트가 든 블록의 첫 줄)와 `session`(seq를 줄 때
//!   그 세션을 볼 때만, 없으면 어느 세션이든). `row`·`col`은 쓰지 않는다. `width` 기본 `"25%"`, `height` 기본은 그 폭에 그림 비율대로.
//!   `clear = true`면 붙은 블록이 상자 아래 끝까지 차지한다 (다음 블록은 상자 밑 한 줄 뒤에서, `anchor`가 seq·`"start"`일 때만).
//!   `set(id, { float = false })`는 상자를 끈다 (보통 놓기로)
//! - `porchr.image.set(id, opts)` → 있었나 (준 칸만 바꾼다), `porchr.image.remove(id)` → 있었나
//! - `porchr.image.support()` → `{ mode = "kitty"·"tmux"·"none", under_text, cell = { width, height } | nil }`
//! - `porchr.image.background(at, value, opts?)`: 화면 배경(`at = "screen"`)이나 창 배경(`at` = 창 이름, 아직 열리지 않은 창이어도)을 정한다
//!   (background.rs). `value`: 그림 번호, `"screen"`(그 창에 화면 배경이 비친다, 창에서만), `"none"`(배경 없음), nil(정한 것을 지운다: 기본값으로).
//!   opts: `fit`(기본 `"cover"`), `border`(창 배경만, 기본 true: 테두리까지 덮는다). 같은 칸에 다시 정하면 바뀐다 (놓기와 따로, 칸마다 하나).
//!   설정 파일 `[ui.background]`가 이긴다
//!
//! 읽다가 오류가 난 플러그인이 읽거나 놓은 것은 지운다 (`drop_owner`). `porchr.reload()`는 새 저장소로 시작한다 (옛 그림은 다음 그림에 지운다)

use crate::graphics::{Fit, Frame, Picture};
use crate::panel::Panels;
use crate::wins::WinName;
use mlua::{Lua, Table, Value as LuaValue};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

fn rt(msg: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(msg.into())
}

/// 그림 파일 크기의 상한
const MAX_FILE: u64 = 64 << 20;
/// 그림 한 변의 상한 (픽셀)
const MAX_SIDE: u32 = 8192;
/// GIF 프레임 수의 상한
const MAX_FRAMES: usize = 500;
/// GIF 프레임을 다 푼 픽셀 바이트의 상한
const MAX_DECODED: u64 = 512 << 20;

/// 그림 번호 (프로세스 안에서 하나뿐: 다시 읽은 플러그인의 그림과 섞이지 않게)
static NEXT_UID: AtomicU64 = AtomicU64::new(1);

/// 칸 수 또는 창 글 칸의 %
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Len {
    Cells(u16),
    Pct(u16),
}

impl Len {
    pub fn of(self, whole: u16) -> u16 {
        match self {
            Len::Cells(n) => n,
            Len::Pct(p) => (whole as u32 * p as u32 / 100) as u16,
        }
    }
}

/// 그림 상자(`float`)가 붙는 자리
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    End,
    Start,
    Seq(u64),
}

/// 플러그인이 놓은 그림 하나
#[derive(Debug, Clone)]
pub struct Placement {
    pub id: u64,
    pub pic: Arc<Picture>,
    pub win: WinName,
    pub row: i32,
    pub col: i32,
    pub width: Option<Len>,
    pub height: Option<Len>,
    pub fit: Fit,
    pub z: i32,
    /// 대화 글이 비켜 흐르는 상자 (대화 창에서만)
    pub float: Option<crate::boxflow::Side>,
    pub anchor: Anchor,
    /// `anchor`가 seq일 때 그 세션에서만 (없으면 어느 세션이든)
    pub session: Option<String>,
    /// 붙은 블록이 상자 아래 끝까지 차지한다 (다음 블록은 상자 밑에서)
    pub clear: bool,
    owner: Option<usize>,
}

/// 그림 저장소 (Lua 호스트마다 하나, UI 상태와 같이 쓴다)
#[derive(Debug, Default)]
pub struct Images {
    pics: BTreeMap<u64, (Arc<Picture>, Option<usize>)>,
    places: BTreeMap<u64, Placement>,
    next_place: u64,
    /// 플러그인이 정한 화면 배경·창 배경 (`porchr.image.background`, background.rs)
    pub backgrounds: crate::background::Slots,
    /// 읽는 플러그인이 덮거나 지운 앞의 배경 칸 (그 플러그인, 칸 이름, 앞의 것): 그 플러그인이 읽다가 고장 나면 되살린다 (이름표 theme.rs와 같다)
    bg_replaced: Vec<(usize, String, Option<crate::background::Slot>)>,
    /// 읽는 중인 플러그인 (번호, 폴더)
    pub loading: Option<(usize, PathBuf)>,
}

impl Images {
    /// 놓은 그림 (놓은 차례)
    pub fn placements(&self) -> impl Iterator<Item = &Placement> {
        self.places.values()
    }

    pub fn has_placements(&self) -> bool {
        !self.places.is_empty()
    }

    /// 아직 쥔 그림 번호 (터미널이 그 자료를 둔다)
    pub fn live(&self) -> std::collections::HashSet<u64> {
        self.pics.keys().copied().collect()
    }

    pub fn drop_owner(&mut self, i: usize) {
        self.pics.retain(|_, (_, o)| *o != Some(i));
        self.places.retain(|_, p| p.owner != Some(i));
        self.backgrounds.retain(|_, b| b.owner != Some(i));
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.bg_replaced).into_iter().partition(|(o, _, _)| *o == i);
        self.bg_replaced = rest;
        for (_, at, old) in mine {
            // 그동안 unload한 그림의 칸은 되살리지 않는다 (저장소에 없는 그림)
            if let Some(old) = old.filter(|o| o.value.pic().is_none_or(|p| self.pics.contains_key(&p.uid))) {
                self.backgrounds.insert(at, old);
            }
        }
    }

    /// 배경 칸 하나를 정하거나(`Some`) 지운다(`None`). 읽는 동안 앞 플러그인의 것을 바꾸면 남겨 둔다 (`drop_owner`가 되살린다)
    fn set_background(&mut self, at: String, slot: Option<crate::background::Slot>) {
        let owner = self.owner();
        let old = match slot {
            Some(slot) => self.backgrounds.insert(at.clone(), slot),
            None => self.backgrounds.remove(&at),
        };
        if let Some(i) = owner {
            if old.as_ref().is_none_or(|o| o.owner != Some(i)) && !self.bg_replaced.iter().any(|(o, n, _)| *o == i && *n == at) {
                self.bg_replaced.push((i, at, old));
            }
        }
    }

    fn owner(&self) -> Option<usize> {
        self.loading.as_ref().map(|(i, _)| *i)
    }

    /// 시험: 만든 그림을 저장소에 넣는다 (그림 번호)
    #[cfg(test)]
    pub fn add(&mut self, pic: Arc<Picture>) -> u64 {
        let uid = pic.uid;
        self.pics.insert(uid, (pic, None));
        uid
    }
}

/// PNG로 (GIF 프레임, tmux 안 fill·cover)
pub fn encode_png(img: &image::RgbaImage) -> Option<Vec<u8>> {
    use image::ImageEncoder;
    let mut out = vec![];
    let enc = image::codecs::png::PngEncoder::new_with_quality(&mut out, image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::Adaptive);
    enc.write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8).ok()?;
    Some(out)
}

/// 뒤에서 풀 픽셀 (파일 바이트)
#[derive(Debug)]
enum Pixels {
    Gif(Vec<u8>),
    /// JPEG·WebP: 한 장으로
    Still(Vec<u8>, image::ImageFormat),
}

/// 파일이 그대로인지 가르는 것 (크기, 고친 때)
type Stamp = (u64, Option<std::time::SystemTime>);

/// 읽은 머리: 그림(PNG면 프레임까지), 뒤에서 풀 픽셀, 정규 경로와 그때의 파일
struct Head {
    pic: Picture,
    pixels: Option<Pixels>,
    canon: PathBuf,
    stamp: Stamp,
}

/// 뒤 스레드에 맡기는 풀기 하나 (그동안 그림을 버렸으면 하지 않는다)
struct Job {
    pic: std::sync::Weak<Picture>,
    pixels: Pixels,
    /// 오류 글에 쓰는 경로
    shown: String,
    /// 못 풀면 기억할 파일 ([`GAVE_UP`])
    canon: PathBuf,
    stamp: Stamp,
}

/// 그림 파일을 연다: 파일을 읽고 머리에서 크기·프레임 수를 읽어 한도를 본다 (못 읽거나 형식·크기·프레임 수가 맞지 않으면 까닭 글, 전에
/// 풀다 틀린 파일이 그대로면 그 까닭 글). PNG는 그대로 프레임 하나 (터미널에 PNG로 보낸다), GIF·JPEG·WebP는 프레임을 풀 일(`Pixels`)을 같이 준다
fn read_head(path: &Path) -> Result<Head, String> {
    let meta = std::fs::metadata(path).map_err(|e| t!("image.read_failed", path = path.display(), error = e).into_owned())?;
    if meta.len() > MAX_FILE {
        return Err(t!("image.too_large", path = path.display()).into_owned());
    }
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let stamp = (meta.len(), meta.modified().ok());
    if let Some(why) = gave_up(&canon, stamp) {
        return Err(why);
    }
    let bytes = std::fs::read(path).map_err(|e| t!("image.read_failed", path = path.display(), error = e).into_owned())?;
    let bad = |e: &dyn std::fmt::Display| t!("image.decode_failed", path = path.display(), error = e).into_owned();
    let too_large = || t!("image.too_large", path = path.display()).into_owned();
    enum Kind {
        Png,
        Gif,
        Still(image::ImageFormat),
    }
    let (width, height, count, kind) = match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Png) => {
            let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png).into_dimensions().map_err(|e| bad(&e))?;
            (w, h, 1, Kind::Png)
        }
        // GIF: 프레임을 풀지 않고 센다 (압축된 자료는 건너뛴다). 크기는 화면 크기 (프레임은 그 판에 겹쳐 그린다)
        Ok(image::ImageFormat::Gif) => {
            let mut opts = gif::DecodeOptions::new();
            opts.skip_frame_decoding(true);
            let mut dec = opts.read_info(std::io::Cursor::new(&bytes)).map_err(|e| bad(&e))?;
            let (w, h) = (u32::from(dec.width()), u32::from(dec.height()));
            let mut n = 0usize;
            while dec.read_next_frame().map_err(|e| bad(&e))?.is_some() {
                n += 1;
                if n > MAX_FRAMES {
                    return Err(t!("image.too_many_frames", path = path.display(), max = MAX_FRAMES).into_owned());
                }
            }
            if n == 0 {
                return Err(bad(&"no frames"));
            }
            if w as u64 * h as u64 * 4 * n as u64 > MAX_DECODED {
                return Err(too_large());
            }
            (w, h, n, Kind::Gif)
        }
        // JPEG·WebP (질문에 붙인 그림 등): 풀어서 PNG 한 장으로 (터미널에 보내는 것은 PNG). 움직이는 WebP는 첫 장면만
        Ok(f @ (image::ImageFormat::Jpeg | image::ImageFormat::WebP)) => {
            let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), f).into_dimensions().map_err(|e| bad(&e))?;
            if w as u64 * h as u64 * 4 > MAX_DECODED {
                return Err(too_large());
            }
            (w, h, 1, Kind::Still(f))
        }
        _ => return Err(t!("image.bad_format", path = path.display()).into_owned()),
    };
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(too_large());
    }
    let shown = canon.to_string_lossy().into_owned();
    let uid = NEXT_UID.fetch_add(1, Ordering::Relaxed);
    let (pic, pixels) = match kind {
        Kind::Png => (Picture::ready(uid, shown, width, height, vec![Frame { png: bytes, delay_ms: 0 }]), None),
        Kind::Gif => (Picture::pending(uid, shown, width, height, count), Some(Pixels::Gif(bytes))),
        Kind::Still(f) => (Picture::pending(uid, shown, width, height, count), Some(Pixels::Still(bytes, f))),
    };
    Ok(Head { pic, pixels, canon, stamp })
}

impl Pixels {
    /// 프레임으로 푼다: GIF는 프레임마다 PNG로 (프레임 시간: 20ms보다 짧으면 브라우저처럼 100ms), JPEG·WebP는 PNG 한 장으로
    fn decode(self, shown: &str) -> Result<Vec<Frame>, String> {
        let bad = |e: &dyn std::fmt::Display| t!("image.decode_failed", path = shown, error = e).into_owned();
        match self {
            Pixels::Gif(bytes) => {
                use image::AnimationDecoder;
                let dec = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes)).map_err(|e| bad(&e))?;
                let mut frames = vec![];
                let mut total = 0u64;
                for f in dec.into_frames() {
                    let f = f.map_err(|e| bad(&e))?;
                    if frames.len() >= MAX_FRAMES {
                        return Err(t!("image.too_many_frames", path = shown, max = MAX_FRAMES).into_owned());
                    }
                    let (num, den) = f.delay().numer_denom_ms();
                    let ms = if den == 0 { 0 } else { num / den };
                    let buf = f.into_buffer();
                    total += buf.width() as u64 * buf.height() as u64 * 4;
                    if total > MAX_DECODED {
                        return Err(t!("image.too_large", path = shown).into_owned());
                    }
                    let png = encode_png(&buf).ok_or_else(|| bad(&"png"))?;
                    frames.push(Frame { png, delay_ms: if ms < 20 { 100 } else { ms } });
                }
                if frames.is_empty() {
                    return Err(bad(&"no frames"));
                }
                Ok(frames)
            }
            Pixels::Still(bytes, f) => {
                let img = image::load_from_memory_with_format(&bytes, f).map_err(|e| bad(&e))?.to_rgba8();
                let png = encode_png(&img).ok_or_else(|| bad(&"png"))?;
                Ok(vec![Frame { png, delay_ms: 0 }])
            }
        }
    }
}

/// 다 풀면 그리는 쪽을 깨운다 (main.rs: 루프가 다시 그린다)
static WAKE: std::sync::Mutex<Option<crate::gfxprep::Wake>> = std::sync::Mutex::new(None);
/// 뒤에서 풀다 난 오류 (그리는 쪽이 알린다: [`take_failures`])
static FAILED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// 풀다 틀린 파일 (정규 경로, 그때의 파일, 까닭 글): 그 파일이 그대로면 다음 `load`는 바로 nil과 까닭 글 (다시 풀어 다시 알리지 않는다)
static GAVE_UP: std::sync::Mutex<Vec<(PathBuf, Stamp, String)>> = std::sync::Mutex::new(Vec::new());
/// 기억하는 틀린 파일 수 (넘으면 오래된 것부터 잊는다)
const GAVE_UP_MAX: usize = 256;
/// 풀기 일꾼의 일 (처음 맡길 때 띄운다. 띄우지 못했으면 None: 그 자리에서 푼다)
static QUEUE: std::sync::OnceLock<Option<Arc<Queue>>> = std::sync::OnceLock::new();

struct Queue {
    jobs: std::sync::Mutex<Vec<Job>>,
    cv: std::sync::Condvar,
}

pub fn set_wake(w: crate::gfxprep::Wake) {
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
}

/// 뒤에서 풀다 난 오류 글 (알릴 것: 그 그림은 그리지 않는다)
pub fn take_failures() -> Vec<String> {
    std::mem::take(&mut *FAILED.lock().unwrap_or_else(|e| e.into_inner()))
}

fn gave_up(canon: &Path, stamp: Stamp) -> Option<String> {
    let g = GAVE_UP.lock().unwrap_or_else(|e| e.into_inner());
    g.iter().find(|(p, s, _)| p == canon && *s == stamp).map(|(_, _, why)| why.clone())
}

/// 일꾼 스레드 하나가 나중에 맡긴 것부터 푼다 (지금 여는 갤러리 그림이 켤 때·다시 받을 때 쌓인 그림 뒤를 기다리지 않게)
fn queue() -> Option<&'static Queue> {
    QUEUE
        .get_or_init(|| {
            let q = Arc::new(Queue { jobs: std::sync::Mutex::new(vec![]), cv: std::sync::Condvar::new() });
            let w = q.clone();
            let spawned = std::thread::Builder::new().name("porchr-image-load".into()).spawn(move || loop {
                let job = {
                    let mut jobs = w.jobs.lock().unwrap_or_else(|e| e.into_inner());
                    while jobs.is_empty() {
                        jobs = w.cv.wait(jobs).unwrap_or_else(|e| e.into_inner());
                    }
                    jobs.pop().expect("일")
                };
                run(job);
            });
            spawned.ok().map(|_| q)
        })
        .as_deref()
}

/// 맡은 풀기 하나: 그동안 버린 그림(unload·다시 읽기)이면 하지 않는다. 풀다 panic이 나도 그 그림만 못 푼 것으로 (일꾼은 남는다). 못 풀었으면
/// 알릴 것에 넣고 그 파일을 기억한다. 끝나면 그리는 쪽을 깨운다
fn run(job: Job) {
    let Some(pic) = job.pic.upgrade() else { return };
    let Job { pixels, shown, canon, stamp, .. } = job;
    DECODING.with(|d| d.set(true));
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pixels.decode(&shown)));
    DECODING.with(|d| d.set(false));
    // 잡은 panic은 훅이 적어 둔 글(메시지·자리)로 알린다
    let r = caught.unwrap_or_else(|_| {
        let why = PANICKED.with(|p| p.take()).unwrap_or_default();
        Err(t!("image.decode_failed", path = shown, error = format!("panic {why}")).into_owned())
    });
    if let Err(e) = &r {
        FAILED.lock().unwrap_or_else(|e| e.into_inner()).push(e.clone());
        let mut g = GAVE_UP.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|(p, _, _)| *p != canon);
        g.push((canon, stamp, e.clone()));
        if g.len() > GAVE_UP_MAX {
            g.remove(0);
        }
    }
    pic.fill(r);
    drop(pic);
    let wake = WAKE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(w) = wake {
        w();
    }
}

thread_local! {
    /// 이 스레드가 그림을 푸는 중이다 ([`run`]): 그동안 난 panic은 잡히니 panic 훅(main.rs)이 터미널을 되돌리지 않는다
    static DECODING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// 푸는 동안 난 panic의 글 (훅이 적고 [`run`]이 알림 글에 쓴다)
    static PANICKED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// 이 스레드가 그림을 푸는 중인가 (panic 훅이 본다)
pub fn decoding() -> bool {
    DECODING.with(|d| d.get())
}

/// panic 훅: 푸는 중에 난 panic의 글을 적어 둔다 (터미널에는 쓰지 않는다)
pub fn note_panic(info: &std::panic::PanicHookInfo) {
    PANICKED.with(|p| *p.borrow_mut() = Some(info.to_string()));
}

/// 그림 파일을 읽는다: 크기·프레임 수와 한도는 바로 보고(못 읽으면 까닭 글), 프레임은 GIF·JPEG·WebP면 뒤 스레드가 푼다 (Lua 부름과 그리는 길을
/// 막지 않게: 프레임 수백 개 GIF는 몇백 ms). 푸는 동안·못 풀었으면 그 그림은 그리지 않는다 (못 푼 것은 엔진이 알린다)
pub fn open(path: &Path) -> Result<Arc<Picture>, String> {
    let head = read_head(path)?;
    let pic = Arc::new(head.pic);
    if let Some(pixels) = head.pixels {
        let job = Job { pic: Arc::downgrade(&pic), pixels, shown: path.display().to_string(), canon: head.canon, stamp: head.stamp };
        match queue() {
            Some(q) => {
                let mut jobs = q.jobs.lock().unwrap_or_else(|e| e.into_inner());
                // 그동안 버린 그림의 일은 파일 바이트를 쥔 채 기다리지 않게 뺀다
                jobs.retain(|j| j.pic.strong_count() > 0);
                jobs.push(job);
                q.cv.notify_one();
            }
            // 일꾼을 띄우지 못했다: 그 자리에서 (전처럼)
            None => run(job),
        }
    }
    Ok(pic)
}

/// 그 자리에서 다 풀어 읽는다 (시험)
#[cfg(test)]
pub fn decode(path: &Path) -> Result<Picture, String> {
    let head = read_head(path)?;
    if let Some(px) = head.pixels {
        head.pic.fill(Ok(px.decode(&path.display().to_string())?));
    }
    Ok(head.pic)
}

/// 뒤에서 푸는 그림이 다 될 때까지 기다린다 (시험)
#[cfg(test)]
pub fn wait_decoded(pic: &Picture) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while pic.frames().is_none() && pic.error().is_none() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// 경로 풀기: 절대 경로, `~/`, 상대 경로는 읽는 중인 플러그인 폴더에서
fn resolve(path: &str, dir: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(rest) = path.strip_prefix("~/") {
        let home = std::env::var_os("HOME").ok_or_else(|| t!("image.no_home").into_owned())?;
        return Ok(PathBuf::from(home).join(rest));
    }
    let p = PathBuf::from(path);
    if p.is_absolute() {
        return Ok(p);
    }
    match dir {
        Some(d) => Ok(d.join(p)),
        None => Err(t!("image.relative_path", path = path).into_owned()),
    }
}

fn len(v: LuaValue, key: &str) -> mlua::Result<Option<Len>> {
    match v {
        LuaValue::Nil => Ok(None),
        LuaValue::Integer(n) if n >= 0 => Ok(Some(Len::Cells(n.min(u16::MAX as i64) as u16))),
        LuaValue::Number(n) if n >= 0.0 => Ok(Some(Len::Cells(n.min(u16::MAX as f64) as u16))),
        LuaValue::String(s) => {
            let s = s.to_string_lossy();
            match s.strip_suffix('%').and_then(|p| p.trim().parse::<u16>().ok()) {
                Some(p) if p <= 100 => Ok(Some(Len::Pct(p))),
                _ => Err(rt(t!("image.bad_size", key = key, value = s))),
            }
        }
        other => Err(rt(t!("image.bad_size", key = key, value = other.type_name()))),
    }
}

fn int(v: LuaValue, key: &str) -> mlua::Result<Option<i64>> {
    match v {
        LuaValue::Nil => Ok(None),
        LuaValue::Integer(n) => Ok(Some(n)),
        LuaValue::Number(n) if n.is_finite() => Ok(Some(n as i64)),
        other => Err(rt(t!("image.bad_value", key = key, value = other.type_name()))),
    }
}

/// 창 가리키기: 엔진 창 이름(`"input"`·`"transcript"`) 또는 Lua 창 이름·번호
fn win_of(panels: &Panels, v: &LuaValue) -> mlua::Result<WinName> {
    if let LuaValue::String(s) = v {
        let s = s.to_string_lossy();
        if s == "input" {
            return Ok(WinName::INPUT);
        }
        if s == "transcript" {
            return Ok(WinName::TRANSCRIPT);
        }
    }
    crate::panel_api::win_ref(panels, v)
}

/// opts의 칸을 놓기에 (준 것만)
fn apply(p: &mut Placement, t: &Table, panels: &Panels) -> mlua::Result<()> {
    for pair in t.clone().pairs::<LuaValue, LuaValue>() {
        let (k, v) = pair?;
        let key = match &k {
            LuaValue::String(s) => s.to_string_lossy(),
            other => return Err(rt(t!("image.bad_key", key = other.type_name()))),
        };
        match key.as_str() {
            "win" => p.win = win_of(panels, &v)?,
            "row" => p.row = int(v, "row")?.unwrap_or(0).clamp(-10_000, 10_000) as i32,
            "col" => p.col = int(v, "col")?.unwrap_or(0).clamp(-10_000, 10_000) as i32,
            "width" => p.width = len(v, "width")?,
            "height" => p.height = len(v, "height")?,
            "z" => p.z = int(v, "z")?.unwrap_or(0).clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            "fit" => {
                p.fit = match &v {
                    LuaValue::Nil => Fit::Contain,
                    LuaValue::String(s) => Fit::parse(&s.to_string_lossy()).ok_or_else(|| rt(t!("image.bad_value", key = "fit", value = s.to_string_lossy())))?,
                    other => return Err(rt(t!("image.bad_value", key = "fit", value = other.type_name()))),
                }
            }
            "float" => {
                p.float = match &v {
                    // false: 상자를 끈다 (set에서. nil은 표에 칸이 없어 바꾸지 않는다)
                    LuaValue::Nil | LuaValue::Boolean(false) => None,
                    LuaValue::String(s) => Some(crate::boxflow::Side::parse(&s.to_string_lossy()).ok_or_else(|| rt(t!("image.bad_value", key = "float", value = s.to_string_lossy())))?),
                    other => return Err(rt(t!("image.bad_value", key = "float", value = other.type_name()))),
                }
            }
            "anchor" => {
                p.anchor = match &v {
                    LuaValue::Nil => Anchor::End,
                    LuaValue::String(s) if s.to_string_lossy() == "end" => Anchor::End,
                    LuaValue::String(s) if s.to_string_lossy() == "start" => Anchor::Start,
                    LuaValue::Integer(n) if *n >= 0 => Anchor::Seq(*n as u64),
                    LuaValue::Number(n) if *n >= 0.0 && n.fract() == 0.0 => Anchor::Seq(*n as u64),
                    LuaValue::String(s) => return Err(rt(t!("image.bad_value", key = "anchor", value = s.to_string_lossy()))),
                    other => return Err(rt(t!("image.bad_value", key = "anchor", value = other.type_name()))),
                }
            }
            "clear" => {
                p.clear = match &v {
                    LuaValue::Nil => false,
                    LuaValue::Boolean(b) => *b,
                    other => return Err(rt(t!("image.bad_value", key = "clear", value = other.type_name()))),
                }
            }
            "session" => {
                p.session = match &v {
                    LuaValue::Nil => None,
                    LuaValue::String(s) => Some(s.to_string_lossy()),
                    other => return Err(rt(t!("image.bad_value", key = "session", value = other.type_name()))),
                }
            }
            other => return Err(rt(t!("image.bad_key", key = other))),
        }
    }
    // 그림 상자는 대화 창에만 (글이 비켜 흐르는 것은 대화 글뿐이다)
    if p.float.is_some() && p.win != WinName::TRANSCRIPT {
        return Err(rt(t!("image.float_transcript_only")));
    }
    Ok(())
}

pub fn install(lua: &Lua, porchr: &Table, images: &Rc<RefCell<Images>>, panels: &Rc<RefCell<Panels>>) -> mlua::Result<()> {
    let t = lua.create_table()?;
    let im = images.clone();
    t.set(
        "load",
        lua.create_function(move |_, path: String| {
            let dir = im.borrow().loading.as_ref().map(|(_, d)| d.clone());
            let res = resolve(&path, dir.as_deref()).and_then(|p| open(&p));
            match res {
                Ok(pic) => {
                    let uid = pic.uid;
                    let mut g = im.borrow_mut();
                    let owner = g.owner();
                    g.pics.insert(uid, (pic, owner));
                    Ok((Some(uid), None))
                }
                Err(e) => Ok((None, Some(e))),
            }
        })?,
    )?;
    let im = images.clone();
    t.set(
        "info",
        lua.create_function(move |lua, img: u64| {
            let g = im.borrow();
            let Some((p, _)) = g.pics.get(&img) else { return Ok(None) };
            let r = lua.create_table()?;
            r.set("width", p.width)?;
            r.set("height", p.height)?;
            r.set("frames", p.count)?;
            r.set("path", p.path.clone())?;
            Ok(Some(r))
        })?,
    )?;
    let im = images.clone();
    t.set(
        "unload",
        lua.create_function(move |_, img: u64| {
            let mut g = im.borrow_mut();
            let had = g.pics.remove(&img).is_some();
            g.places.retain(|_, p| p.pic.uid != img);
            g.backgrounds.retain(|_, b| b.value.pic().is_none_or(|p| p.uid != img));
            Ok(had)
        })?,
    )?;
    let (im, pn) = (images.clone(), panels.clone());
    t.set(
        "place",
        lua.create_function(move |_, (img, opts): (u64, Table)| {
            let pic = im.borrow().pics.get(&img).map(|(p, _)| p.clone()).ok_or_else(|| rt(t!("image.no_image", id = img)))?;
            if opts.get::<LuaValue>("win")?.is_nil() {
                return Err(rt(t!("image.need_win")));
            }
            let mut g = im.borrow_mut();
            g.next_place += 1;
            let owner = g.owner();
            let mut p = Placement { id: g.next_place, pic, win: WinName::TRANSCRIPT, row: 0, col: 0, width: None, height: None, fit: Fit::Contain, z: 0, float: None, anchor: Anchor::End, session: None, clear: false, owner };
            apply(&mut p, &opts, &pn.borrow())?;
            let id = p.id;
            g.places.insert(id, p);
            Ok(id)
        })?,
    )?;
    let (im, pn) = (images.clone(), panels.clone());
    t.set(
        "set",
        lua.create_function(move |_, (id, opts): (u64, Table)| {
            let mut g = im.borrow_mut();
            let Some(p) = g.places.get(&id) else { return Ok(false) };
            // 고칠 때 오류면 그대로 둔다
            let mut next = p.clone();
            apply(&mut next, &opts, &pn.borrow())?;
            g.places.insert(id, next);
            Ok(true)
        })?,
    )?;
    let im = images.clone();
    t.set("remove", lua.create_function(move |_, id: u64| Ok(im.borrow_mut().places.remove(&id).is_some()))?)?;
    let im = images.clone();
    t.set(
        "background",
        lua.create_function(move |_, (at, value, opts): (LuaValue, LuaValue, Option<Table>)| {
            let at = match &at {
                LuaValue::String(s) if !s.to_string_lossy().is_empty() => s.to_string_lossy(),
                other => return Err(rt(t!("image.bad_value", key = "at", value = other.type_name()))),
            };
            let screen = at == crate::background::SCREEN;
            let mut g = im.borrow_mut();
            let value = match &value {
                LuaValue::Nil => {
                    if opts.is_some() {
                        return Err(rt(t!("image.bg_opts_need_image")));
                    }
                    g.set_background(at.to_string(), None);
                    return Ok(());
                }
                LuaValue::Integer(_) | LuaValue::Number(_) => {
                    let id = int(value.clone(), "value")?.unwrap_or(0);
                    let pic = u64::try_from(id).ok().and_then(|id| g.pics.get(&id)).map(|(p, _)| p.clone()).ok_or_else(|| rt(t!("image.no_image", id = id)))?;
                    let (mut fit, mut border) = (Fit::Cover, true);
                    if let Some(o) = &opts {
                        for pair in o.clone().pairs::<LuaValue, LuaValue>() {
                            let (k, v) = pair?;
                            let key = match &k {
                                LuaValue::String(s) => s.to_string_lossy(),
                                other => return Err(rt(t!("image.bad_key", key = other.type_name()))),
                            };
                            match (key.as_str(), &v) {
                                ("fit", LuaValue::String(s)) => fit = Fit::parse(&s.to_string_lossy()).ok_or_else(|| rt(t!("image.bad_value", key = "fit", value = s.to_string_lossy())))?,
                                ("fit", other) => return Err(rt(t!("image.bad_value", key = "fit", value = other.type_name()))),
                                ("border", _) if screen => return Err(rt(t!("image.bg_border_window_only"))),
                                ("border", LuaValue::Boolean(b)) => border = *b,
                                ("border", other) => return Err(rt(t!("image.bad_value", key = "border", value = other.type_name()))),
                                (other, _) => return Err(rt(t!("image.bad_key", key = other))),
                            }
                        }
                    }
                    crate::background::Value::Image { pic, fit, border }
                }
                LuaValue::String(s) => {
                    let w = s.to_string_lossy();
                    if opts.is_some() {
                        return Err(rt(t!("image.bg_opts_need_image")));
                    }
                    match crate::background::Value::word(&w) {
                        Some(crate::background::Value::Screen) if screen => return Err(rt(t!("image.bg_screen_in_screen"))),
                        Some(v) => v,
                        None => return Err(rt(t!("image.bad_value", key = "value", value = w))),
                    }
                }
                other => return Err(rt(t!("image.bad_value", key = "value", value = other.type_name()))),
            };
            let owner = g.owner();
            g.set_background(at.to_string(), Some(crate::background::Slot { value, owner }));
            Ok(())
        })?,
    )?;
    t.set(
        "support",
        lua.create_function(|lua, ()| {
            let m = crate::graphics::support();
            let r = lua.create_table()?;
            r.set("mode", m.mode.name())?;
            r.set("under_text", m.under_text)?;
            let (w, h) = crate::graphics::cell();
            if w > 0 && h > 0 {
                let c = lua.create_table()?;
                c.set("width", w)?;
                c.set("height", h)?;
                r.set("cell", c)?;
            }
            Ok(r)
        })?,
    )?;
    porchr.set("image", t)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]));
        let p = dir.join(name);
        std::fs::write(&p, encode_png(&img).unwrap()).unwrap();
        p
    }

    fn gif(dir: &Path, name: &str, delays: &[u32]) -> PathBuf {
        use image::codecs::gif::{GifEncoder, Repeat};
        let p = dir.join(name);
        let mut out = vec![];
        {
            let mut enc = GifEncoder::new(&mut out);
            enc.set_repeat(Repeat::Infinite).unwrap();
            for (i, d) in delays.iter().enumerate() {
                let buf = image::RgbaImage::from_pixel(6, 4, image::Rgba([(i % 6) as u8 * 40, 0, 0, 255]));
                enc.encode_frame(image::Frame::from_parts(buf, 0, 0, image::Delay::from_numer_denom_ms(*d, 1))).unwrap();
            }
        }
        std::fs::write(&p, out).unwrap();
        p
    }

    /// PNG는 그대로 한 프레임, GIF는 프레임마다 PNG와 시간 (짧은 시간은 100ms)
    #[test]
    fn decodes_png_and_gif() {
        let root = crate::testdir::TestDir::new("image-decode");
        let p = decode(&png(&root, "a.png", 16, 8)).unwrap();
        assert_eq!((p.width, p.height, p.frames().unwrap().len()), (16, 8, 1));
        assert_eq!(&p.frames().unwrap()[0].png[..4], b"\x89PNG");
        let g = decode(&gif(&root, "b.gif", &[50, 0, 120])).unwrap();
        assert_eq!((g.width, g.height), (6, 4));
        assert_eq!(g.frames().unwrap().iter().map(|f| f.delay_ms).collect::<Vec<_>>(), vec![50, 100, 120]);
        assert!(g.frames().unwrap().iter().all(|f| &f.png[..4] == b"\x89PNG"));
        assert_ne!(p.uid, g.uid);
        std::fs::write(&root.join("c.txt"), "hello").unwrap();
        assert!(decode(&&root.join("c.txt")).unwrap_err().contains("PNG"), "모르는 형식");
        assert!(decode(&&root.join("없음.png")).is_err());
    }

    /// 큰 GIF (`frames`장, 색 256개 안이라 만들기는 빠르다)
    fn big_gif(dir: &Path, name: &str, side: u32, frames: u32) -> PathBuf {
        use image::codecs::gif::{GifEncoder, Repeat};
        let p = dir.join(name);
        let mut out = vec![];
        {
            let mut enc = GifEncoder::new_with_speed(&mut out, 30);
            enc.set_repeat(Repeat::Infinite).unwrap();
            for i in 0..frames {
                let buf = image::RgbaImage::from_fn(side, side, |x, y| {
                    let v = ((x + y + i * 7) % 256) as u8;
                    image::Rgba([v, v, v, 255])
                });
                enc.encode_frame(image::Frame::from_parts(buf, 0, 0, image::Delay::from_numer_denom_ms(40, 1))).unwrap();
            }
        }
        std::fs::write(&p, out).unwrap();
        p
    }

    /// `porchr.image.load`는 프레임을 풀지 않고 바로 돌아온다: 크기·프레임 수는 바로 (porchr-ui#18: GIF 프레임을 모두 풀고 PNG로 바꾸는 동안
    /// Lua 부름이, 그래서 그 플러그인을 부른 그리기·이벤트 처리가 멈췄다. 78프레임 GIF 하나가 release로 74ms)
    #[test]
    fn load_returns_before_decoding_frames() {
        let root = crate::testdir::TestDir::new("image-load-fast");
        big_gif(&root, "big.gif", 160, 40);
        let t = std::time::Instant::now();
        decode(&root.join("big.gif")).unwrap();
        let full = t.elapsed();
        let (lua, _, _) = lua_with(&root);
        let t = std::time::Instant::now();
        lua.load("IMG = assert(porchr.image.load('big.gif')); local i = porchr.image.info(IMG); INFO = i.width .. 'x' .. i.height .. ' ' .. i.frames").exec().unwrap();
        let load = t.elapsed();
        assert_eq!(lua.globals().get::<String>("INFO").unwrap(), "160x160 40");
        assert!(load * 5 < full, "load {load:?}, 다 풀기 {full:?}");
    }

    /// 머리만 읽는다: GIF는 프레임을 풀지 않고 세고 한도를 본다 (풀 일을 따로 준다), PNG는 그대로 프레임 하나
    #[test]
    fn head_counts_frames_without_decoding() {
        let root = crate::testdir::TestDir::new("image-head");
        let h = read_head(&gif(&root, "b.gif", &[50, 0, 120])).unwrap();
        assert!(h.pixels.is_some() && h.pic.frames().is_none(), "GIF는 뒤에서 푼다");
        assert_eq!((h.pic.width, h.pic.height, h.pic.count), (6, 4, 3));
        let h = read_head(&png(&root, "a.png", 16, 8)).unwrap();
        assert!(h.pixels.is_none());
        assert_eq!((h.pic.width, h.pic.height, h.pic.count, h.pic.frames().map(<[Frame]>::len)), (16, 8, 1, Some(1)));
        let many = gif(&root, "many.gif", &vec![40; MAX_FRAMES + 1]);
        assert!(read_head(&many).map(|_| ()).unwrap_err().contains(&MAX_FRAMES.to_string()), "프레임 한도는 바로");
    }

    /// 2x2 GIF: 머리·블록 모양은 맞고 압축 자료가 틀렸다 (첫 코드가 아직 없는 번호)
    const BROKEN_GIF: &[u8] = &[
        b'G', b'I', b'F', b'8', b'9', b'a', 2, 0, 2, 0, 0x80, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0x2C, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 0xFF, 0xFF, 0, 0x3B,
    ];

    /// 머리는 맞는데 풀다 틀린 그림: `load`는 그림 번호를 주고, 뒤에서 풀다 난 오류는 엔진이 알린다 (그 그림은 그리지 않는다)
    #[test]
    fn broken_pixels_fail_later_and_are_reported() {
        let root = crate::testdir::TestDir::new("image-late-error");
        std::fs::write(root.join("broken.gif"), BROKEN_GIF).unwrap();
        let pic = open(&root.join("broken.gif")).expect("머리는 맞다");
        assert_eq!((pic.width, pic.height, pic.count), (2, 2, 1));
        wait_decoded(&pic);
        assert!(pic.frames().is_none() && !pic.ready_to_draw());
        assert!(pic.error().is_some_and(|e| e.contains("broken.gif")), "{:?}", pic.error());
        assert!(take_failures().iter().any(|m| m.contains("broken.gif")), "알릴 것");
        // 그 파일이 그대로면 다음 load는 바로 nil과 까닭 글 (다시 풀어 다시 알리지 않는다)
        let again = open(&root.join("broken.gif")).map(|_| ()).unwrap_err();
        assert!(again.contains("broken.gif"), "{again}");
        // 고친 파일은 다시 읽는다
        gif(&root, "broken.gif", &[50]);
        let fixed = open(&root.join("broken.gif")).unwrap();
        wait_decoded(&fixed);
        assert!(fixed.ready_to_draw());
    }

    /// 뒤 스레드가 프레임을 푼다 (프레임 시간까지)
    #[test]
    fn open_decodes_in_the_background() {
        let root = crate::testdir::TestDir::new("image-open");
        let pic = open(&gif(&root, "b.gif", &[50, 0, 120])).unwrap();
        wait_decoded(&pic);
        let f = pic.frames().expect("다 풀었다");
        assert_eq!(f.iter().map(|f| f.delay_ms).collect::<Vec<_>>(), vec![50, 100, 120]);
        assert!(f.iter().all(|f| &f.png[..4] == b"\x89PNG"));
    }

    /// JPEG·WebP(질문에 붙인 그림)는 풀어서 PNG 한 장으로
    #[test]
    fn decodes_jpeg_and_webp_to_one_png() {
        use image::ImageEncoder;
        let root = crate::testdir::TestDir::new("image-decode-jw");
        let img = image::RgbImage::from_pixel(12, 6, image::Rgb([200, 30, 30]));
        let mut jpg = vec![];
        image::codecs::jpeg::JpegEncoder::new(&mut jpg).write_image(img.as_raw(), 12, 6, image::ExtendedColorType::Rgb8).unwrap();
        std::fs::write(root.join("a.jpg"), jpg).unwrap();
        let mut webp = vec![];
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp).write_image(img.as_raw(), 12, 6, image::ExtendedColorType::Rgb8).unwrap();
        std::fs::write(root.join("b.webp"), webp).unwrap();
        for name in ["a.jpg", "b.webp"] {
            let p = decode(&root.join(name)).unwrap();
            assert_eq!((p.width, p.height, p.frames().unwrap().len()), (12, 6, 1), "{name}");
            assert_eq!(&p.frames().unwrap()[0].png[..4], b"\x89PNG", "{name}");
        }
    }

    /// 상대 경로는 읽는 중인 플러그인 폴더에서만
    #[test]
    fn resolves_paths() {
        assert_eq!(resolve("a.png", Some(Path::new("/p"))).unwrap(), PathBuf::from("/p/a.png"));
        assert_eq!(resolve("/x/a.png", None).unwrap(), PathBuf::from("/x/a.png"));
        assert!(resolve("a.png", None).is_err());
    }

    fn lua_with(root: &Path) -> (Lua, Rc<RefCell<Images>>, Rc<RefCell<Panels>>) {
        let lua = Lua::new();
        let porchr = lua.create_table().unwrap();
        let images = Rc::new(RefCell::new(Images::default()));
        let panels = Rc::new(RefCell::new(Panels::default()));
        install(&lua, &porchr, &images, &panels).unwrap();
        lua.globals().set("porchr", porchr).unwrap();
        images.borrow_mut().loading = Some((0, root.to_path_buf()));
        (lua, images, panels)
    }

    /// load·info·place·set·remove·unload
    #[test]
    fn lua_api_round_trip() {
        let root = crate::testdir::TestDir::new("image-lua");
        png(&root, "pic.png", 16, 8);
        let (lua, images, _) = lua_with(&root);
        lua.load(
            r#"
            IMG = assert(porchr.image.load("pic.png"))
            local i = porchr.image.info(IMG)
            INFO = string.format("%dx%d %d", i.width, i.height, i.frames)
            BAD, WHY = porchr.image.load("없음.png")
            ID = porchr.image.place(IMG, { win = "transcript", row = 1, col = -2, width = 12, height = "50%", fit = "cover", z = -5 })
            SET = porchr.image.set(ID, { row = 3 })
            NOSET = porchr.image.set(999, { row = 3 })
            OK1, ERR1 = pcall(porchr.image.place, IMG, { row = 0 })
            ERR1 = tostring(ERR1)
            OK2, ERR2 = pcall(porchr.image.place, IMG, { win = "transcript", fit = "zoom" })
            OK3, ERR3 = pcall(porchr.image.place, 12345, { win = "transcript" })
            OK4 = pcall(porchr.image.set, ID, { width = "120%" })
            S = porchr.image.support().mode
            "#,
        )
        .exec()
        .unwrap();
        let g = lua.globals();
        assert_eq!(g.get::<String>("INFO").unwrap(), "16x8 1");
        assert!(g.get::<LuaValue>("BAD").unwrap().is_nil());
        assert!(g.get::<String>("WHY").unwrap().contains("없음.png"));
        assert!(g.get::<bool>("SET").unwrap());
        assert!(!g.get::<bool>("NOSET").unwrap());
        for k in ["OK1", "OK2", "OK3", "OK4"] {
            assert!(!g.get::<bool>(k).unwrap(), "{k}는 오류");
        }
        assert!(g.get::<String>("ERR1").unwrap().contains("win"));
        assert_eq!(g.get::<String>("S").unwrap(), "none", "시험에서는 그리는 길을 고르지 않았다");
        {
            let im = images.borrow();
            let p: Vec<&Placement> = im.placements().collect();
            assert_eq!(p.len(), 1);
            assert_eq!((p[0].win, p[0].row, p[0].col, p[0].width, p[0].height, p[0].fit, p[0].z), (WinName::TRANSCRIPT, 3, -2, Some(Len::Cells(12)), Some(Len::Pct(50)), Fit::Cover, -5));
        }
        lua.load("R1 = porchr.image.remove(ID); R2 = porchr.image.remove(ID); P2 = porchr.image.place(IMG, { win = 'input' }); U = porchr.image.unload(IMG); U2 = porchr.image.unload(IMG)").exec().unwrap();
        assert!(g.get::<bool>("R1").unwrap() && !g.get::<bool>("R2").unwrap());
        assert!(g.get::<bool>("U").unwrap() && !g.get::<bool>("U2").unwrap());
        assert!(!images.borrow().has_placements(), "unload는 그 그림의 놓기도 지운다");
        assert!(images.borrow().live().is_empty());
    }

    /// 그림 상자: float·anchor·session·clear를 읽고, float는 대화 창에서만
    #[test]
    fn lua_float_fields() {
        let root = crate::testdir::TestDir::new("image-float");
        png(&root, "pic.png", 16, 8);
        let (lua, images, _) = lua_with(&root);
        lua.load(
            r#"
            IMG = assert(porchr.image.load("pic.png"))
            A = porchr.image.place(IMG, { win = "transcript", float = "right", width = 10 })
            B = porchr.image.place(IMG, { win = "transcript", float = "left", anchor = 42, session = "s1", height = 3, clear = true })
            C = porchr.image.place(IMG, { win = "transcript", float = "left", anchor = "start" })
            OK1, ERR1 = pcall(porchr.image.place, IMG, { win = "input", float = "right" })
            ERR1 = tostring(ERR1)
            OK2 = pcall(porchr.image.place, IMG, { win = "transcript", float = "up" })
            OK3 = pcall(porchr.image.place, IMG, { win = "transcript", float = "right", anchor = "middle" })
            OK4 = pcall(porchr.image.place, IMG, { win = "transcript", float = "right", anchor = -1 })
            OK5 = pcall(porchr.image.set, A, { win = "input" })
            OK6 = pcall(porchr.image.set, A, { clear = "yes" })
            SET = porchr.image.set(C, { float = nil, anchor = "end" })
            D = porchr.image.place(IMG, { win = "transcript", float = "right" })
            OFF = porchr.image.set(D, { float = false })
            "#,
        )
        .exec()
        .unwrap();
        let g = lua.globals();
        for k in ["OK1", "OK2", "OK3", "OK4", "OK5", "OK6"] {
            assert!(!g.get::<bool>(k).unwrap(), "{k}는 오류");
        }
        assert!(g.get::<String>("ERR1").unwrap().contains("transcript"));
        assert!(g.get::<bool>("SET").unwrap() && g.get::<bool>("OFF").unwrap());
        use crate::boxflow::Side;
        let im = images.borrow();
        let p: Vec<(Option<Side>, Anchor, Option<String>, bool)> = im.placements().map(|p| (p.float, p.anchor, p.session.clone(), p.clear)).collect();
        assert_eq!(
            p,
            vec![
                (Some(Side::Right), Anchor::End, None, false),
                (Some(Side::Left), Anchor::Seq(42), Some("s1".into()), true),
                (Some(Side::Left), Anchor::End, None, false),
                (None, Anchor::End, None, false)
            ],
            "set에서 nil 칸은 바꾸지 않는다 (pairs에 없다), false는 상자를 끈다, 오류면 그대로"
        );
    }

    /// 읽다가 오류가 난 플러그인이 읽고 놓은 것만 지운다
    #[test]
    fn drop_owner_removes_only_that_plugin() {
        let root = crate::testdir::TestDir::new("image-owner");
        png(&root, "pic.png", 4, 4);
        let (lua, images, _) = lua_with(&root);
        lua.load("A = porchr.image.load('pic.png'); porchr.image.place(A, { win = 'transcript' })").exec().unwrap();
        images.borrow_mut().loading = Some((1, root.to_path_buf()));
        lua.load("B = porchr.image.load('pic.png'); porchr.image.place(B, { win = 'input' })").exec().unwrap();
        images.borrow_mut().loading = None;
        lua.load("C = porchr.image.load('pic.png')").exec().unwrap_or(());
        assert!(lua.globals().get::<LuaValue>("C").unwrap().is_nil(), "읽는 중이 아니면 상대 경로는 못 쓴다");
        images.borrow_mut().drop_owner(1);
        let im = images.borrow();
        assert_eq!(im.live().len(), 1);
        assert_eq!(im.placements().map(|p| p.win).collect::<Vec<_>>(), vec![WinName::TRANSCRIPT]);
    }

    /// porchr.image.background: 칸마다 하나 (다시 정하면 바뀐다), 값·opts 검사, nil은 지운다, unload·읽다가 오류 난 플러그인은 그 칸을 지운다
/// (그 플러그인이 덮거나 지운 앞 플러그인의 칸은 되살린다)
    #[test]
    fn background_slots() {
        use crate::background::Value;
        let root = crate::testdir::TestDir::new("image-bg");
        png(&root, "pic.png", 4, 4);
        let (lua, images, _) = lua_with(&root);
        lua.load(
            r#"
            A = porchr.image.load("pic.png")
            B = porchr.image.load("pic.png")
            porchr.image.background("screen", A)
            porchr.image.background("screen", B, { fit = "contain" })
            porchr.image.background("tree", A, { border = false })
            porchr.image.background("not-open-yet", "screen")
            porchr.image.background("input", "none")
        "#,
        )
        .exec()
        .unwrap();
        let (a, b): (u64, u64) = (lua.globals().get("A").unwrap(), lua.globals().get("B").unwrap());
        {
            let im = images.borrow();
            let bg = &im.backgrounds;
            assert_eq!(bg.len(), 4, "칸마다 하나: {bg:?}");
            assert!(matches!(&bg["screen"].value, Value::Image { pic, fit: Fit::Contain, border: true } if pic.uid == b), "다시 정하면 바뀐다");
            assert!(matches!(&bg["tree"].value, Value::Image { pic, fit: Fit::Cover, border: false } if pic.uid == a), "기본 fit = cover");
            assert!(matches!(bg["not-open-yet"].value, Value::Screen), "아직 없는 창 이름이어도");
            assert!(matches!(bg["input"].value, Value::None));
        }
        for bad in [
            r#"porchr.image.background("screen", "screen")"#,
            r#"porchr.image.background("screen", A, { border = true })"#,
            r#"porchr.image.background("tree", "none", { fit = "cover" })"#,
            r#"porchr.image.background("tree", A, { fit = "stretch" })"#,
            r#"porchr.image.background("tree", A, { z = 1 })"#,
            r#"porchr.image.background("tree", 999)"#,
            r#"porchr.image.background("tree", "all")"#,
            r#"porchr.image.background("tree", true)"#,
            r#"porchr.image.background("", A)"#,
            r#"porchr.image.background(3, A)"#,
        ] {
            assert!(lua.load(bad).exec().is_err(), "{bad}");
        }
        assert_eq!(images.borrow().backgrounds.len(), 4, "틀린 부름은 아무것도 바꾸지 않는다");
        lua.load(r#"porchr.image.background("input", nil); porchr.image.unload(A)"#).exec().unwrap();
        {
            let im = images.borrow();
            assert_eq!(im.backgrounds.keys().map(|k| k.as_str()).collect::<Vec<_>>(), vec!["not-open-yet", "screen"], "nil·unload한 그림의 칸은 지운다");
        }
        images.borrow_mut().loading = Some((1, root.to_path_buf()));
        lua.load(r#"porchr.image.background("side", B); porchr.image.background("screen", "none"); porchr.image.background("screen", B); porchr.image.background("not-open-yet", nil)"#)
            .exec()
            .unwrap();
        images.borrow_mut().drop_owner(1);
        let im = images.borrow();
        assert!(!im.backgrounds.contains_key("side"), "읽다가 오류 난 플러그인이 정한 칸은 지운다");
        assert!(
            matches!(&im.backgrounds["screen"].value, Value::Image { pic, fit: Fit::Contain, .. } if pic.uid == b),
            "그 플러그인이 덮은 앞 플러그인의 칸은 되살린다 (두 번 덮어도 처음 것): {:?}",
            im.backgrounds["screen"]
        );
        assert!(matches!(im.backgrounds["not-open-yet"].value, Value::Screen), "그 플러그인이 지운 칸도 되살린다");
        drop(im);
        // 그동안 그 그림을 unload했으면 되살리지 않는다 (저장소에 없는 그림)
        images.borrow_mut().loading = Some((2, root.to_path_buf()));
        lua.load(r#"porchr.image.background("screen", "none"); porchr.image.unload(B)"#).exec().unwrap();
        images.borrow_mut().drop_owner(2);
        assert!(!images.borrow().backgrounds.contains_key("screen"), "unload한 그림의 칸은 되살리지 않는다");
    }
}
