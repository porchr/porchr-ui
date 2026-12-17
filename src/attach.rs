//! 입력창 그림 (cocozzang/porchr#30): 질문에 붙이는 그림과 자리 글 `[Image #N]`.
//!
//! - 붙이는 길 셋: 그림 파일 경로를 붙여 넣는다 (터미널에 파일을 끌어 놓으면 경로를 붙여 넣는다), 클립보드 그림 (`input.paste_image`).
//!   붙이면 입력창 커서 자리에 `[Image #N]`을 넣는다. N은 그 입력창에서 1부터 (보내면 다시 1)
//! - 보낼 때 글에 자리 글이 남은 그림만 글에 처음 나온 차례로 보낸다 (자리 글을 지우면 그 그림은 가지 않는다, 되살리면 다시 간다).
//!   글은 자리 글까지 친 그대로 간다. 그림 바이트는 읽은 그대로 (줄이거나 다시 인코딩하지 않는다)
//! - 형식은 바이트 머리로 본다: PNG·JPEG·GIF·WebP (코어가 받는 것과 같다). 크기 한도도 코어와 같다

use porchr_proto::rpc::{PromptImage, PROMPT_IMAGE_MAX_BYTES};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 입력창에 붙인 그림 하나
#[derive(Clone, PartialEq)]
pub struct InputImage {
    /// 자리 글 번호 (`[Image #n]`)
    pub n: u32,
    pub data: Arc<Vec<u8>>,
    pub mime: &'static str,
    /// 가로×세로 (픽셀, 머리에서 읽는다)
    pub size: Option<(u32, u32)>,
}

impl std::fmt::Debug for InputImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InputImage").field("n", &self.n).field("mime", &self.mime).field("bytes", &self.data.len()).field("size", &self.size).finish()
    }
}

impl InputImage {
    /// 바이트로 만든다: 한도·형식을 본다
    pub fn new(n: u32, bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.len() > PROMPT_IMAGE_MAX_BYTES {
            return Err(t!("attach.too_large", max = PROMPT_IMAGE_MAX_BYTES / (1024 * 1024)).into_owned());
        }
        let mime = sniff(&bytes).ok_or_else(|| t!("attach.not_image").into_owned())?;
        Ok(Self { n, size: dims(&bytes), mime, data: Arc::new(bytes) })
    }

    pub fn name(&self) -> String {
        name(self.n)
    }

    /// 코어에 보내는 모양 (base64)
    pub fn to_prompt(&self) -> PromptImage {
        PromptImage { data: crate::graphics::b64(&self.data), mime_type: self.mime.to_string(), name: Some(self.name()) }
    }
}

/// 자리 글 이름 (`Image #3`). 글에는 `[Image #3]`
pub fn name(n: u32) -> String {
    format!("Image #{n}")
}

pub fn placeholder(n: u32) -> String {
    format!("[{}]", name(n))
}

/// 바이트 머리로 그림 형식
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    match b {
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// 그림의 가로×세로 (머리만 읽는다)
pub fn dims(b: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?.into_dimensions().ok()
}

/// 파일의 가로×세로 (머리만 읽는다)
pub fn file_dims(path: &Path) -> Option<(u32, u32)> {
    image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok()
}

/// 형식의 짧은 이름 (`image/png` → `png`)
pub fn kind(mime: &str) -> &str {
    mime.strip_prefix("image/").unwrap_or(mime)
}

/// 그림 파일을 읽는다 (한도를 넘으면 읽지 않는다)
pub fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|e| t!("attach.read_failed", path = path.display(), error = e).into_owned())?;
    if meta.len() > PROMPT_IMAGE_MAX_BYTES as u64 {
        return Err(t!("attach.too_large", max = PROMPT_IMAGE_MAX_BYTES / (1024 * 1024)).into_owned());
    }
    std::fs::read(path).map_err(|e| t!("attach.read_failed", path = path.display(), error = e).into_owned())
}

const EXTS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// 붙여 넣은 글이 그림 파일 경로(하나 이상)인가: 그 경로들. 글 전체를 한 경로로 먼저 보고(빈칸이 든 경로를 그대로 붙인 때), 아니면 빈칸으로
/// 나눈 낱말 모두가 그림 파일일 때 (여러 파일을 끌어 놓은 때). 낱말은 셸처럼 `\` 막음과 `'…'`·`"…"`를 푼다 (끌어 놓기가 그렇게 붙인다).
/// `file://` 주소, `~/`, 상대 경로(`base`에서)도. 확장자가 png·jpg·jpeg·gif·webp이고 있는 파일이어야 한다
pub fn pasted_paths(text: &str, base: &Path) -> Option<Vec<PathBuf>> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(p) = image_path(t, base) {
        return Some(vec![p]);
    }
    let words = shell_words(t)?;
    if words.len() == 1 && words[0] == t {
        return None;
    }
    let paths: Option<Vec<PathBuf>> = words.iter().map(|w| image_path(w, base)).collect();
    paths.filter(|p| !p.is_empty())
}

/// 있는 그림 파일인가 (확장자가 png·jpg·jpeg·gif·webp)
pub fn image_file(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.contains(&e.to_ascii_lowercase().as_str())) && p.is_file()
}

/// 낱말 하나가 그림 파일 경로면 그 경로
fn image_path(word: &str, base: &Path) -> Option<PathBuf> {
    let raw = match word.strip_prefix("file://") {
        Some(rest) => percent_decode(rest.strip_prefix("localhost").unwrap_or(rest))?,
        None => word.to_string(),
    };
    let p = match raw.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME")?).join(rest),
        None => base.join(&raw),
    };
    image_file(&p).then_some(p)
}

/// 셸 낱말로 나눈다 (`\` 막음, `'…'`, `"…"`). 닫히지 않은 따옴표면 None
fn shell_words(s: &str) -> Option<Vec<String>> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut has = false;
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                cur.push(it.next()?);
                has = true;
            }
            '\'' => {
                loop {
                    match it.next()? {
                        '\'' => break,
                        c => cur.push(c),
                    }
                }
                has = true;
            }
            '"' => {
                loop {
                    match it.next()? {
                        '"' => break,
                        '\\' => cur.push(it.next()?),
                        c => cur.push(c),
                    }
                }
                has = true;
            }
            c if c.is_whitespace() => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    Some(out)
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// 기록의 그림 조각 주소(`file://…`) → 경로
pub fn uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    Some(PathBuf::from(percent_decode(rest.strip_prefix("localhost").unwrap_or(rest))?))
}

/// 글의 자리 글 번호 (`[Image #N]`), 처음 나온 차례로 한 번씩
pub fn placeholders(text: &str) -> Vec<u32> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(i) = rest.find("[Image #") {
        rest = &rest[i + "[Image #".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && rest[digits.len()..].starts_with(']') {
            if let Ok(n) = digits.parse::<u32>() {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
    }
    out
}

/// 클립보드에서 읽은 그림
#[derive(Debug, PartialEq)]
pub enum Clip {
    Bytes(Vec<u8>),
    /// 클립보드에 파일들(Finder에서 복사한 파일, 복사한 차례)이 있다
    Files(Vec<PathBuf>),
}

/// macOS 클립보드 읽기 (`osascript`에 줄마다 `-e`): 복사한 파일 주소를 모두 (`NSPasteboard`의 파일 URL: `«class furl»`은 첫 파일
/// 하나만 준다) 줄마다 `file:<경로>`로, 없으면 그림(`«class PNGf»`)
#[cfg(target_os = "macos")]
const OSASCRIPT: &[&str] = &[
    "use framework \"AppKit\"",
    "use scripting additions",
    "set pb to current application's NSPasteboard's generalPasteboard()",
    "set only to current application's NSDictionary's dictionaryWithObject:true forKey:(current application's NSPasteboardURLReadingFileURLsOnlyKey)",
    "set urls to pb's readObjectsForClasses:{current application's NSURL} options:only",
    "set out to \"\"",
    "if urls is not missing value then",
    "repeat with p in ((urls's valueForKey:\"path\") as list)",
    "set out to out & \"file:\" & p & linefeed",
    "end repeat",
    "end if",
    "if out is not \"\" then return out",
    "try",
    "return the clipboard as «class PNGf»",
    "end try",
    "return \"\"",
];

/// 클립보드의 그림을 읽는다 (뒤에서 부른다: 명령이 도는 동안 기다린다). macOS는 `osascript`로 먼저 복사한 파일들(`NSPasteboard`의 파일 URL), 없으면
/// 그림(`«class PNGf»`: 화면 갈무리 등. Claude Code 터미널과 같은 길), Linux는 Wayland면 `wl-paste`, 아니면 `xclip`의 `image/png`.
/// 읽기만 하고 클립보드를 바꾸지 않는다. SSH로 붙었으면 읽지 않는다 (그 컴퓨터의 클립보드가 사용자의 것이 아니다)
pub fn read_clipboard() -> Result<Clip, String> {
    if crate::clipboard::remote() {
        return Err(t!("attach.clip_remote").into_owned());
    }
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("osascript")
            .args(OSASCRIPT.iter().flat_map(|l| ["-e", l]))
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .map_err(|e| t!("attach.clip_tool", tool = "osascript", error = e).into_owned())?;
        parse_osascript(&String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let (tool, args): (&str, &[&str]) = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            ("wl-paste", &["--no-newline", "--type", "image/png"])
        } else {
            ("xclip", &["-selection", "clipboard", "-t", "image/png", "-o"])
        };
        let out = std::process::Command::new(tool)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .map_err(|e| t!("attach.clip_tool", tool = tool, error = e).into_owned())?;
        if out.status.success() && sniff(&out.stdout).is_some() {
            Ok(Clip::Bytes(out.stdout))
        } else {
            Err(t!("attach.clip_empty").into_owned())
        }
    }
}

/// osascript가 낸 것: 줄마다 `file:<경로>`(복사한 파일들), `«data PNGf<16진수>»`(그림), 빈 글(그림 없음)
pub fn parse_osascript(out: &str) -> Result<Clip, String> {
    let out = out.trim_end_matches(['\n', '\r']);
    if out.starts_with("file:") {
        let files: Vec<PathBuf> = out.lines().filter_map(|l| l.strip_prefix("file:")).filter(|p| !p.is_empty()).map(PathBuf::from).collect();
        return if files.is_empty() { Err(t!("attach.clip_empty").into_owned()) } else { Ok(Clip::Files(files)) };
    }
    let Some(i) = out.find("PNGf") else { return Err(t!("attach.clip_empty").into_owned()) };
    let hex = out[i + 4..].trim_end().trim_end_matches('»');
    if hex.len() % 2 != 0 {
        return Err(t!("attach.clip_empty").into_owned());
    }
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|k| hex.get(k..k + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
    match bytes {
        Some(b) if !b.is_empty() => Ok(Clip::Bytes(b)),
        _ => Err(t!("attach.clip_empty").into_owned()),
    }
}

/// 보낼 그림: 글에 자리 글이 남은 것만, 글에 처음 나온 차례로
pub fn for_text<'a>(images: &'a [Arc<InputImage>], text: &str) -> Vec<&'a Arc<InputImage>> {
    placeholders(text).into_iter().filter_map(|n| images.iter().find(|i| i.n == n)).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 시험용 PNG (단색)
    pub fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([255, 0, 0, 255]));
        crate::image_api::encode_png(&img).unwrap()
    }

    #[test]
    fn sniffs_the_four_kinds() {
        assert_eq!(sniff(&png(2, 2)), Some("image/png"));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(sniff(b"GIF89a.."), Some("image/gif"));
        assert_eq!(sniff(b"RIFF\x10\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff(b"BM......"), None, "BMP는 받지 않는다");
        let i = InputImage::new(1, png(16, 8)).unwrap();
        assert_eq!((i.mime, i.size, i.name()), ("image/png", Some((16, 8)), "Image #1".to_string()));
        assert!(InputImage::new(1, b"hello".to_vec()).is_err());
    }

    #[test]
    fn pasted_paths_take_escaped_quoted_and_several() {
        let d = crate::testdir::TestDir::new("attach-paths");
        let dir = d.join("img dir");
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("red 1.png");
        let b = d.join("b.JPG");
        std::fs::write(&a, png(2, 2)).unwrap();
        std::fs::write(&b, [0xFF, 0xD8, 0xFF]).unwrap();
        std::fs::write(d.join("notes.txt"), "x").unwrap();
        let base: &Path = &d;
        let ad = a.display().to_string();
        assert_eq!(pasted_paths(&ad, base), Some(vec![a.clone()]), "빈칸이 든 경로 그대로");
        assert_eq!(pasted_paths(&format!(" {}\n", ad.replace(' ', "\\ ")), base), Some(vec![a.clone()]), "끌어 놓기: \\ 막음");
        assert_eq!(pasted_paths(&format!("'{ad}' {}", b.display()), base), Some(vec![a.clone(), b.clone()]), "여러 파일, 따옴표");
        assert_eq!(pasted_paths(&format!("file://{}", ad.replace(' ', "%20")), base), Some(vec![a.clone()]), "file:// 주소");
        assert_eq!(pasted_paths("b.JPG", base), Some(vec![b.clone()]), "상대 경로는 세션 폴더에서, 확장자는 대소문자 상관없이");
        assert_eq!(pasted_paths("notes.txt", base), None, "그림이 아닌 파일");
        assert_eq!(pasted_paths(&format!("{} notes.txt", b.display()), base), None, "하나라도 그림이 아니면 글");
        assert_eq!(pasted_paths("없는.png", base), None);
        assert_eq!(pasted_paths("안녕 하세요", base), None);
        assert_eq!(pasted_paths("'열린 따옴표", base), None);
        assert_eq!(pasted_paths("  ", base), None);
    }

    #[test]
    fn placeholders_in_first_order_once() {
        assert_eq!(placeholders("[Image #2] 와 [Image #1] 그리고 [Image #2]"), vec![2, 1]);
        assert_eq!(placeholders("[Image #] [Image #x] [Image #3"), Vec::<u32>::new());
        assert_eq!(placeholders("앞[Image #10]뒤"), vec![10]);
        let imgs: Vec<Arc<InputImage>> = (1..=3).map(|n| Arc::new(InputImage::new(n, png(1, 1)).unwrap())).collect();
        let sent: Vec<u32> = for_text(&imgs, "[Image #3] [Image #1] [Image #9]").iter().map(|i| i.n).collect();
        assert_eq!(sent, vec![3, 1], "지운 자리 글(#2)·없는 번호(#9)는 보내지 않는다");
    }

    #[test]
    fn osascript_answers() {
        assert_eq!(parse_osascript("file:/Users/a/b c.png\n"), Ok(Clip::Files(vec![PathBuf::from("/Users/a/b c.png")])));
        assert_eq!(parse_osascript("file:/a/1.png\nfile:/a/2.jpg\n\n"), Ok(Clip::Files(vec![PathBuf::from("/a/1.png"), PathBuf::from("/a/2.jpg")])), "여러 파일은 줄마다");
        assert_eq!(parse_osascript("«data PNGf89504E47»\n"), Ok(Clip::Bytes(vec![0x89, 0x50, 0x4E, 0x47])));
        assert!(parse_osascript("\n").is_err());
        assert!(parse_osascript("file:\n").is_err());
        assert!(parse_osascript("«data PNGf8950Z»").is_err());
    }

    #[test]
    fn uri_paths() {
        assert_eq!(uri_path("file:///a/b%20c/1.png"), Some(PathBuf::from("/a/b c/1.png")));
        assert_eq!(uri_path("file://localhost/x.png"), Some(PathBuf::from("/x.png")));
        assert_eq!(uri_path("https://x/y.png"), None);
    }

    use crate::state::{Effect, UiState};
    use porchr_proto::{ContentBlock, ContentChunk, EventBody, RawEvent, ResourceLink};

    fn raw(seq: u64, body: EventBody) -> RawEvent {
        let v = serde_json::to_value(porchr_proto::Event { seq, session_id: "s".into(), ts: seq * 1000, body }).unwrap();
        serde_json::from_value(v).unwrap()
    }

    fn link(path: &Path, name: &str) -> EventBody {
        let uri = format!("file://{}", path.display().to_string().replace(' ', "%20"));
        EventBody::UserMessageChunk(ContentChunk {
            content: ContentBlock::ResourceLink(ResourceLink { uri, name: name.into(), mime_type: Some("image/png".into()) }),
            message_id: None,
            meta: None,
        })
    }

    /// 붙여 넣은 그림 경로 → 자리 글, 보낼 때는 글에 남은 자리 글의 그림만 (지우면 빠지고, 그림이 아닌 경로·한도를 넘는 파일은 글로)
    #[test]
    fn pasted_image_paths_become_placeholders_and_only_kept_ones_are_sent() {
        let d = crate::testdir::TestDir::new("attach-paste");
        let a = d.join("a.png");
        std::fs::write(&a, png(16, 8)).unwrap();
        std::fs::write(d.join("b c.png"), png(4, 4)).unwrap();
        std::fs::write(d.join("notes.txt"), "x").unwrap();
        // 한도를 넘는 그림 (빈 칸으로 늘인 파일: 크기만 본다)
        std::fs::File::create(d.join("big.png")).unwrap().set_len(PROMPT_IMAGE_MAX_BYTES as u64 + 1).unwrap();
        let mut st = UiState::new("s".into(), d.display().to_string(), None);
        st.paste("무엇? ");
        st.paste(&a.display().to_string());
        st.paste(" ");
        st.paste("b\\ c.png");
        assert_eq!(st.input.text(), "무엇? [Image #1] [Image #2]", "절대 경로·끌어 놓기 모양(\\ 막음) 상대 경로 모두 자리 글로");
        let sent: Vec<PromptImage> = st.input.images_for(st.input.text()).iter().map(|i| i.to_prompt()).collect();
        assert_eq!(sent.iter().map(|p| p.name.clone().unwrap()).collect::<Vec<_>>(), ["Image #1", "Image #2"]);
        assert_eq!(sent[0].data, crate::graphics::b64(&std::fs::read(&a).unwrap()), "바이트 그대로");
        assert_eq!(sent[0].mime_type, "image/png");
        st.input.replace_all("무엇? [Image #2]".into(), None, false);
        assert_eq!(st.input.images_for(st.input.text()).iter().map(|i| i.n).collect::<Vec<_>>(), [2], "자리 글을 지운 그림은 가지 않는다");
        st.input.replace_all(String::new(), None, false);
        st.paste("notes.txt");
        assert_eq!(st.input.text(), "notes.txt", "그림이 아닌 파일 경로는 글");
        st.input.replace_all(String::new(), None, false);
        st.paste("big.png");
        assert_eq!(st.input.text(), "big.png", "읽지 못한 그림은 알리고 글로");
        assert!(st.history.last().is_some_and(|n| n.msg.contains("big.png")), "{:?}", st.history.last());
        assert_eq!(st.input.next_image(), 3, "번호는 이 입력에서 다시 쓰지 않는다");
        st.input.clear();
        assert_eq!(st.input.next_image(), 1, "보내서 비우면 다시 1부터");
    }

    /// `input.paste_image`: 입력창에서만 뒤에서 읽는다. 읽은 것은 그 세션일 때만 붙인다 (그림·클립보드의 그림 파일), 그림이 없으면 알림
    #[test]
    fn clipboard_image_action_and_answers() {
        let d = crate::testdir::TestDir::new("attach-clip");
        let f = d.join("shot.png");
        std::fs::write(&f, png(3, 2)).unwrap();
        std::fs::write(d.join("notes.txt"), "x").unwrap();
        let mut st = UiState::new("s".into(), d.display().to_string(), None);
        assert_eq!(st.handle(crate::keymap::Action::PasteImage), Some(Effect::ReadClipboardImage));
        st.attach_clip("s", Ok(Clip::Bytes(png(2, 2))));
        st.attach_clip("other", Ok(Clip::Bytes(png(2, 2))));
        st.attach_clip("s", Ok(Clip::Files(vec![f.clone()])));
        assert_eq!(st.input.text(), "[Image #1][Image #2]", "다른 세션에서 읽은 것은 버린다");
        let before = st.history.len();
        st.attach_clip("s", Err(t!("attach.clip_empty").into_owned()));
        st.attach_clip("s", Ok(Clip::Files(vec![d.join("notes.txt")])));
        assert_eq!(st.input.text(), "[Image #1][Image #2]");
        assert_eq!(st.history.len(), before + 2, "그림이 없다·그림이 아닌 파일은 알린다");
        // Finder에서 여러 그림 파일을 복사했으면 파일마다 (복사한 차례로)
        let g = d.join("two.png");
        std::fs::write(&g, png(4, 4)).unwrap();
        st.attach_clip("s", Ok(Clip::Files(vec![g.clone(), f.clone()])));
        assert_eq!(st.input.text(), "[Image #1][Image #2][Image #3] [Image #4]");
        let sizes: Vec<_> = st.input.images_for(st.input.text()).iter().map(|i| i.size).collect();
        assert_eq!(sizes[2..], [Some((4, 4)), Some((3, 2))]);
        // 하나라도 그림이 아니면 아무것도 붙이지 않고 알린다
        st.attach_clip("s", Ok(Clip::Files(vec![g, d.join("notes.txt")])));
        assert_eq!(st.input.text(), "[Image #1][Image #2][Image #3] [Image #4]");
        assert_eq!(st.history.len(), before + 3);
        st.set_focus(crate::wins::WinName::TRANSCRIPT);
        assert_eq!(st.handle(crate::keymap::Action::PasteImage), None, "입력창이 아니면 읽지 않는다");
    }

    /// Cmd+V 붙여넣기 이벤트 (pasteevent.rs): 복사한 파일들(`text/uri-list`)은 모두 그림 파일일 때 파일마다, 아니면 글(`text/plain`).
    /// 그림 바이트(화면 갈무리)는 입력창에서만
    #[test]
    fn paste_event_files_and_image_bytes() {
        let d = crate::testdir::TestDir::new("attach-event");
        let a = d.join("a b.png");
        let b = d.join("b.gif");
        std::fs::write(&a, png(4, 2)).unwrap();
        std::fs::write(&b, b"GIF89a\x01\x00\x01\x00\x00\x00\x00;").unwrap();
        std::fs::write(d.join("notes.txt"), "x").unwrap();
        let mut st = UiState::new("s".into(), d.display().to_string(), None);
        assert!(image_file(&a) && !image_file(&d.join("notes.txt")) && !image_file(&d.join("없는.png")));
        st.paste_files(&[a.clone(), b.clone()], "글");
        assert_eq!(st.input.text(), "[Image #1] [Image #2]", "그림 파일마다 (복사한 차례)");
        st.paste_files(&[a.clone(), d.join("notes.txt")], " 경로 글");
        assert_eq!(st.input.text(), "[Image #1] [Image #2] 경로 글", "하나라도 그림 파일이 아니면 글");
        st.paste_files(&[], " 빈");
        assert_eq!(st.input.text(), "[Image #1] [Image #2] 경로 글 빈");
        assert!(st.image_target());
        st.paste_image_bytes(png(3, 3));
        assert!(st.input.text().ends_with("빈[Image #3]"), "{}", st.input.text());
        let before = st.history.len();
        st.paste_image_bytes(b"not an image".to_vec());
        assert_eq!(st.history.len(), before + 1, "그림이 아니면 알린다");
        st.set_focus(crate::wins::WinName::TRANSCRIPT);
        assert!(!st.image_target());
        st.paste_image_bytes(png(3, 3));
        assert!(st.history.last().is_some_and(|n| n.msg.contains("입력창")), "입력창이 아니면 알린다");
        assert_eq!(st.input.next_image(), 4, "입력창이 아니면 붙이지 않는다");
    }

    /// 대화 창: 사용자 글 밑에 그림마다 한 줄 (가로×세로·형식, 파일이 없으면 그 말). 그 줄은 장식이라 본문 글(복사·찾기)에 없다
    #[test]
    fn user_block_lists_its_images() {
        let d = crate::testdir::TestDir::new("attach-view");
        let a = d.join("1.png");
        std::fs::write(&a, png(16, 8)).unwrap();
        let mut st = UiState::new("s".into(), d.display().to_string(), None);
        st.apply_event(&raw(1, EventBody::UserMessageChunk(ContentChunk::text("[Image #1] [Image #2] 무엇?", None))));
        st.apply_event(&raw(2, link(&a, "Image #1")));
        st.apply_event(&raw(3, link(&d.join("gone dir/2.png"), "Image #2")));
        assert_eq!(st.transcript.items.len(), 1, "그림 조각은 사용자 블록에 붙는다");
        assert_eq!(st.transcript.item_at_seq(3), Some(0), "그림 조각의 seq는 그 사용자 블록 (그림 상자 anchor)");
        let screen = crate::view::screen(&mut st, 60, 12);
        assert!(screen.contains("❯ [Image #1] [Image #2] 무엇?"), "{screen}");
        assert!(screen.contains("  [Image #1] 16×8 png"), "{screen}");
        assert!(screen.contains("  [Image #2] png · 파일 없음"), "{screen}");
        assert!(!st.body.text().contains("16×8"), "그림 줄은 장식: {:?}", st.body.text());
    }

    /// 그림 줄 (porchr#35): 글자 커서 대화 창에서 그림 줄의 Enter(`block.toggle`)는 화면 플러그인 동작 `image.view{ seq, session, index, images }`를
    /// 부른다 (그 그림부터, 1부터). 질문 글 줄은 부르지 않는다. 블록 단위(모드 없는 조작)면 그림이 붙은 질문 블록의 Enter가 첫 그림부터.
    /// 등록한 플러그인이 없으면 그 그림 파일 경로를 알린다
    #[test]
    fn image_lines_ask_the_screen_plugin_to_view_the_images() {
        use crate::keymap::{Action, WinName};
        let d = crate::testdir::TestDir::new("attach-view-open");
        let (a, b) = (d.join("1.png"), d.join("2.png"));
        std::fs::write(&a, png(16, 8)).unwrap();
        std::fs::write(&b, png(4, 4)).unwrap();
        let mut st = UiState::new("s".into(), d.display().to_string(), None);
        st.apply_event(&raw(5, EventBody::UserMessageChunk(ContentChunk::text("[Image #1] [Image #2] 두 그림", None))));
        st.apply_event(&raw(6, link(&a, "Image #1")));
        st.apply_event(&raw(7, link(&b, "Image #2")));
        let _ = crate::view::screen(&mut st, 60, 12);
        let tagged: Vec<(usize, usize)> = st.body.rows.iter().filter_map(|r| r.image.map(|(k, _)| (r.item, k))).collect();
        assert_eq!(tagged, vec![(0, 0), (0, 1)], "그림 줄마다 그 질문의 몇째 그림인지");
        st.set_focus(WinName::TRANSCRIPT);
        st.vi_normal = true;
        let second = st.body.rows.iter().position(|r| r.image.map(|i| i.0) == Some(1)).unwrap();
        let (from, to) = st.body.rows[second].image.unwrap().1;
        assert_eq!(to - from, crate::wrap::str_width("[Image #2] 4×4 png"), "그림 줄 글자의 화면 열 (마우스는 그 위만 연다)");
        assert_eq!((st.body.image_at(second, from), st.body.image_at(second, to - 1)), (Some((0, 1)), Some((0, 1))));
        assert_eq!((st.body.image_at(second, from - 1), st.body.image_at(second, to)), (None, None), "앞 빈칸·글 끝 뒤는 아니다");
        st.body.goto_row(second, false);
        assert_eq!(st.handle(Action::BlockToggle), None);
        let (name, args, quiet) = st.component_calls.pop().expect("image.view를 부른다");
        assert_eq!((name.as_str(), quiet), ("image.view", false));
        assert_eq!((args["seq"].as_u64(), args["session"].as_str(), args["index"].as_u64()), (Some(5), Some("s"), Some(2)), "{args}");
        let img = &args["images"][0];
        assert_eq!((img["name"].as_str(), img["path"].as_str(), img["mime"].as_str()), (Some("Image #1"), Some(a.to_str().unwrap()), Some("image/png")));
        assert_eq!((img["width"].as_u64(), img["height"].as_u64(), img["missing"].as_bool()), (Some(16), Some(8), Some(false)));
        assert_eq!(args["images"].as_array().map(Vec::len), Some(2));
        // 질문 글 줄의 Enter는 그대로 (사용자 블록은 접지 않는다)
        st.body.goto_row(0, false);
        st.handle(Action::BlockToggle);
        assert!(st.component_calls.is_empty(), "질문 글 줄은 부르지 않는다");
        // 블록 단위: 고른 질문 블록의 Enter가 첫 그림부터
        st.vi_normal = false;
        st.selected = 0;
        st.handle(Action::BlockToggle);
        let (_, args, _) = st.component_calls.pop().expect("블록 단위도 부른다");
        assert_eq!(args["index"].as_u64(), Some(1));
        // 등록한 플러그인이 없으면 그 그림 파일 경로
        st.component_call_missing("image.view", &args);
        assert_eq!(st.history.last().map(|n| n.msg.clone()), Some(format!("[Image #1] {}", a.display())));
        std::fs::remove_file(&a).unwrap();
        let mut gone = args.clone();
        gone["images"][0]["missing"] = serde_json::json!(true);
        st.component_call_missing("image.view", &gone);
        assert!(st.history.last().is_some_and(|n| n.msg.ends_with("· 파일 없음")), "{:?}", st.history.last());
        st.component_call_missing("session.spec", &serde_json::json!({}));
        assert!(st.history.last().is_some_and(|n| n.msg.contains("session.spec")), "다른 동작은 그대로 알린다");
    }

    /// 멈춘 턴을 되감아 글을 입력창에 되돌리면 그 글의 그림도 같은 번호로 (세션 폴더의 파일에서)
    #[test]
    fn rewound_prompt_gets_its_images_back() {
        use porchr_proto::{SessionState, SessionStatePatch, TurnEnded, TurnRewound};
        let d = crate::testdir::TestDir::new("attach-rewind");
        let a = d.join("1.png");
        std::fs::write(&a, png(5, 5)).unwrap();
        let mut st = UiState::new("s".into(), d.display().to_string(), None);
        let running = EventBody::SessionState(SessionStatePatch { state: Some(SessionState::Running), ..Default::default() });
        st.apply_event(&raw(1, running));
        st.apply_event(&raw(2, EventBody::UserMessageChunk(ContentChunk::text("[Image #1] 멈출 글", None))));
        st.apply_event(&raw(3, link(&a, "Image #1")));
        // 턴이 도는 동안 다른 그림을 붙였다가 자리 글만 지웠다: 글은 비었고 그림 #1은 입력창에 남는다
        st.attach_images(vec![png(2, 2)]).unwrap();
        st.input.replace_all(String::new(), None, false);
        assert!(st.cancel_allows_rewind());
        st.apply_event(&raw(4, EventBody::TurnEnded(TurnEnded::new("cancelled", false))));
        st.apply_event(&raw(5, EventBody::TurnRewound(TurnRewound { prompt_seq: 2, text: "[Image #1] 멈출 글".into() })));
        assert_eq!(st.input.text(), "[Image #1] 멈출 글");
        let back = st.input.images_for(st.input.text());
        assert_eq!(back.len(), 1);
        assert_eq!((back[0].n, back[0].data.as_slice()), (1, std::fs::read(&a).unwrap().as_slice()), "되돌린 글의 #1은 되감은 그림 (남아 있던 #1이 아니다)");
        // 되감은 글의 그림 파일이 없으면: 알리고, 남아 있던 같은 번호 그림을 데려가지 않는다
        let mut st = UiState::new("s".into(), d.display().to_string(), None);
        st.apply_event(&raw(1, EventBody::SessionState(SessionStatePatch { state: Some(SessionState::Running), ..Default::default() })));
        st.apply_event(&raw(2, EventBody::UserMessageChunk(ContentChunk::text("stopped [Image #1]", None))));
        st.apply_event(&raw(3, link(&d.join("지운.png"), "Image #1")));
        st.attach_images(vec![png(2, 2)]).unwrap();
        st.input.replace_all(String::new(), None, false);
        assert!(st.cancel_allows_rewind());
        st.apply_event(&raw(4, EventBody::TurnEnded(TurnEnded::new("cancelled", false))));
        st.apply_event(&raw(5, EventBody::TurnRewound(TurnRewound { prompt_seq: 2, text: "stopped [Image #1]".into() })));
        assert_eq!(st.input.text(), "stopped [Image #1]");
        assert!(st.input.images_for(st.input.text()).is_empty(), "남아 있던 #1을 보내지 않는다");
    }
}
