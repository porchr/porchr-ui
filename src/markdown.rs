//! Markdown → 화면 줄 (p1-plan 단계 2, F3). 파서는 pulldown-cmark(CommonMark + 표·취소선·할 일 목록), 그리기는 여기서 한다.
//!
//! - 스트리밍 중에는 메시지 전체를 다시 그린다 (닫히지 않은 `**`는 닫힐 때까지 글자 그대로, 닫히지 않은 코드 블록은 끝까지 코드).
//!   같은 글·폭이면 view.rs가 캐시를 쓴다
//! - 색은 이름표(theme.rs `Md…`)로 칠한다. terminal 테마에서는 제목은 굵게(H1은 밑줄도), 인라인 코드는 노랑, 코드 블록은 왼쪽 막대,
//!   인용은 막대 + 흐리게
//! - 줄바꿈 하나(soft break)도 줄을 바꾼다. 에이전트는 숫자 목록 같은 것을 줄마다 쓰는데, CommonMark대로 이으면 한 줄로 붙는다
//! - 표가 폭보다 넓으면 행마다 "머리: 값"으로 세로로 푼다. 칸 안의 굵게·인라인 코드 같은 스타일은 그대로 둔다
//! - 한글·한자·가나 옆의 `*` 강조와 `__` 굵게·`~~` 취소선은 CommonMark보다 너그럽게 받는다 (`cjk_friendly`)
//! - 구문 강조는 하지 않는다 (0.1.0 뒤)
//! - 링크 (로드맵 U-h): 링크 글·보이는 ` (주소)`·표 안 링크 글과 글 속 맨 주소(`http(s)://…`)의 칸을 줄마다 남긴다
//!   (`ScreenRow::links`, 한 링크는 한 번호). 대화 창이 그 칸에 OSC 8 하이퍼링크를 싣는다 (hyperlink.rs). 주소가
//!   `http://`·`https://`가 아니면 남기지 않는다 (상대 경로·`mailto:` 등은 지금처럼 글만)

use crate::wrap::{char_width, str_width, wrap_spans, RowLink, ScreenRow, Seg};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use crate::theme::{hl, Hl};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

pub fn render(text: &str, width: usize, base: Style) -> Vec<Line<'static>> {
    render_rows(text, width, base).into_iter().map(|r| r.line).collect()
}

/// `render`와 같고, 줄마다 장식 폭과 감긴 줄 정보를 같이 낸다 (본문 버퍼, 묶음 D-2).
/// 장식: 인용 막대, 코드 막대, 목록 들여쓰기, 감긴 줄 들여쓰기. 목록 표시(`•` `1.`)는 글로 친다 (사용자 결정 2026-11-04)
pub fn render_rows(text: &str, width: usize, base: Style) -> Vec<ScreenRow> {
    let mut r = Renderer::new(width.max(4), base);
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let (text, joiner) = cjk_friendly(text);
    r.joiner = joiner;
    for ev in Parser::new_ext(&text, opts) {
        r.event(ev);
    }
    r.finish()
}

/// 장식 (인용·코드 막대, 목록 표시, 구분선, 표 선)
fn dim() -> Style {
    hl(Hl::MdDeco)
}

fn spans_width(v: &[Span]) -> usize {
    v.iter().map(|s| str_width(&s.content)).sum()
}

/// 파서에 넘기기 전에 끼워 넣고, 그릴 때 빼는 문장부호. 글에 없는 것 중 앞의 것을 쓴다 (글에 원래 있는 것은 빼지 않는다).
/// 모두 글에 있으면 끼우지 않는다. 모두 CommonMark가 문장부호로 보는 것(Unicode Po)이고 거의 쓰지 않는 것이다:
/// 거꾸로 된 물음표, 거꾸로 된 쉼표, 중세 쉼표
const JOINERS: [char; 3] = ['\u{2E2E}', '\u{2E41}', '\u{2E4C}'];

/// 한중일 글자 옆의 `*` 강조와 `__` 굵게·`~~` 취소선을 받게 한다 (markdown-it·remark의 cjk-friendly와 같은 뜻).
///
/// CommonMark는 문장부호 바로 뒤에서 닫는 `**`가 글자 앞에 오면 닫지 않는다. 그래서 `**굵게(설명)**을`의
/// `**`가 글자 그대로 보인다. 조사가 붙는 한국어에서 흔하다. 문장부호와 한중일 글자 사이에 낀 묶음이면
/// 글자 쪽에 문장부호 하나(끼우는 문자)를 끼워서 양쪽 다 문장부호가 되게 한다. 그러면 열 수도 닫을 수도 있다.
/// `_`·`~`는 겹친 묶음만 다룬다 (홑 것은 CommonMark·GFM 그대로). 낱말 가운데 `_`(한글_한글)는 그대로 강조가 아니다
/// (CommonMark·cjk-friendly 규격과 같다). 돌려주는 것은 고친 글과 끼운 문자
fn cjk_friendly(text: &str) -> (Cow<'_, str>, Option<char>) {
    let is_delim = |c: char| matches!(c, '*' | '_' | '~');
    if !text.contains(is_delim) {
        return (Cow::Borrowed(text), None);
    }
    let Some(joiner) = JOINERS.into_iter().find(|j| !text.contains(*j)) else { return (Cow::Borrowed(text), None) };
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 16);
    let mut i = 0;
    let mut changed = false;
    while i < chars.len() {
        let d = chars[i];
        if !is_delim(d) {
            out.push(d);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i] == d {
            i += 1;
        }
        let prev = start.checked_sub(1).map(|j| chars[j]);
        let next = chars.get(i).copied();
        // `_`·`~`는 겹친 묶음(`__` 굵게, `~~` 취소선)만. 홑 `~`는 한국어 물결표(네~?, 10분~(…))로 흔하고, 홑 `_`는 식별자에 흔해서
        // 끼우면 둘이 짝을 지어 글자가 사라진다 (검토 R1)
        let doubled = d == '*' || i - start >= 2;
        let (before, after) = match (prev, next) {
            (Some(p), Some(n)) if doubled => (is_cjk(p) && is_punct(n), is_punct(p) && is_cjk(n)),
            _ => (false, false),
        };
        if before {
            out.push(joiner);
        }
        out.extend(&chars[start..i]);
        if after {
            out.push(joiner);
        }
        changed |= before || after;
    }
    if !changed {
        return (Cow::Borrowed(text), None);
    }
    (Cow::Owned(out), Some(joiner))
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF | 0x3040..=0x30FF | 0x3130..=0x318F | 0x31F0..=0x31FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFF66..=0xFF9F | 0x20000..=0x3134F)
}

/// CommonMark의 문장부호에 가깝게: ASCII 문장부호, 그 밖에는 글자·숫자·공백·제어 문자가 아닌 것
fn is_punct(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_punctuation();
    }
    !c.is_alphanumeric() && !c.is_whitespace() && !c.is_control()
}

/// 끼워 넣은 문자를 뺀다 (`cjk_friendly`. 끼우지 않았으면 그대로)
fn clean(t: &str, joiner: Option<char>) -> Cow<'_, str> {
    match joiner {
        Some(j) if t.contains(j) => Cow::Owned(t.replace(j, "")),
        _ => Cow::Borrowed(t),
    }
}

/// 링크로 남기는 주소: `http://`·`https://` (Claude Code 2.1.327도 이것만 링크로 연다)
fn linkable(url: &str) -> bool {
    let l = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

/// 글 속의 맨 주소 (GFM 자동 링크처럼, `http://`·`https://`로 시작하는 것): 바이트 범위들.
/// 주소는 공백·제어 문자·`<` `>` `"` `` ` ``·한중일 문장부호와 전각 기호(`。` `「` `，` …) 앞에서 끝난다. ASCII 밖의 글자는
/// `/` `=` `#` `?` `&` 바로 뒤면 주소로 받고(`/wiki/한글`, `?q=한글`. 그 뒤로는 공백까지), 낱말에 붙어 있으면 거기서 끝낸다
/// (한국어 조사: `https://a.b에서`, 검토 R1). `/` 바로 뒤가 조사 하나뿐이면(`…:3000/으로 접속`) 그 앞에서 끝낸다 (다시 본 검토 N3).
/// 끝의 문장부호(`. , : ; ! ? * _ ~ '`)와 짝 없는 `)` `]`는 뺀다. 앞 글자가 글자·숫자면(`xhttp://`) 주소가 아니다
fn bare_urls(t: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(rel) = t.get(from..).and_then(|r| r.to_ascii_lowercase().find("http")) {
        let start = from + rel;
        let head = t[start..].get(..8).unwrap_or(&t[start..]).to_ascii_lowercase();
        let skip = if head.starts_with("https://") {
            8
        } else if head.starts_with("http://") {
            7
        } else {
            from = start + 4;
            continue;
        };
        if t[..start].chars().next_back().is_some_and(char::is_alphanumeric) {
            from = start + skip;
            continue;
        }
        let body = &t[start + skip..];
        let mut stop = body.len();
        let (mut prev, mut wide) = ('/', false);
        for (i, c) in body.char_indices() {
            if url_wall(c) || (!c.is_ascii() && !wide && (!matches!(prev, '/' | '=' | '#' | '?' | '&') || prev == '/' && particle_after(&body[i..]))) {
                stop = i;
                break;
            }
            wide |= !c.is_ascii();
            prev = c;
        }
        let mut end = start + skip + stop;
        // 주소는 `//`로 끝나는 머리 뒤에서만 줄어든다 (빼는 글자에 `/`가 없다)
        loop {
            let u = &t[start..end];
            let punct = u.ends_with(['.', ',', ':', ';', '!', '?', '*', '_', '~', '\'']);
            let unpaired = u.ends_with(')') && u.matches(')').count() > u.matches('(').count()
                || u.ends_with(']') && u.matches(']').count() > u.matches('[').count();
            if !(punct || unpaired) {
                break;
            }
            end -= 1;
        }
        if end > start + skip {
            out.push(start..end);
        }
        from = end.max(start + skip);
    }
    out
}

/// 맨 주소가 끝나는 글자: 공백, 제어 문자, `<` `>` `"` `` ` ``, 한중일 문장부호(U+3000~303F)와 전각 기호
fn url_wall(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(c, '<' | '>' | '"' | '`')
        || matches!(c as u32, 0x3000..=0x303F | 0xFF01..=0xFF0F | 0xFF1A..=0xFF20 | 0xFF3B..=0xFF40 | 0xFF5B..=0xFF65)
            // 글자처럼 쓰는 `々` `〆` `〇` `〻`는 벽이 아니다 (`/wiki/佐々木`)
            && !matches!(c, '\u{3005}' | '\u{3006}' | '\u{3007}' | '\u{303B}')
}

/// `/` 바로 뒤의 ASCII 밖 글자 덩이가 한국어 조사 하나뿐인가 (`…:3000/으로 접속`, `github.com/에서`). 한 글자 길이의 쪽 이름(`/wiki/가`)도
/// 조사로 보는 것은 알고 둔다
fn particle_after(rest: &str) -> bool {
    const PARTICLES: [&str; 31] = [
        "에서", "으로", "로", "에", "을", "를", "은", "는", "이", "가", "의", "와", "과", "도", "만", "까지", "부터", "에게", "처럼", "이나", "나",
        "에는", "에도", "으로는", "로는", "이고", "이며", "이에요", "예요", "입니다", "이다",
    ];
    let run: String = rest.chars().take_while(|c| !c.is_ascii() && !url_wall(*c)).collect();
    // 덩이 뒤로 경로가 더 이어지면(`/가/c`) 쪽 이름이다: 글 끝·벽·문장부호 앞일 때만 조사로 본다
    let after = rest[run.len()..].chars().next();
    let ends = after.is_none_or(|c| url_wall(c) || c.is_ascii_punctuation() && !matches!(c, '/' | '?' | '#' | '&' | '=' | '_' | '-' | '~' | '%' | '+'));
    ends && PARTICLES.contains(&run.as_str())
}

/// 링크 글이 주소처럼 보이는데(그 안의 `https://…`·`www.…`) 다른 곳(호스트)을 가리키나: 그러면 링크를 싣지 않는다 (검토 R2·N1).
/// 표 안에서는 주소가 보이지 않아 `[https://good.com](https://evil.com)`이 good.com처럼 보이고 evil.com을 연다. 싣지 않으면 터미널이
/// 보이는 글에서 주소를 찾아 보이는 곳을 연다. 글 속 주소는 맨 주소처럼 찾고(앞뒤 낱말·괄호·그림 글 안도), `www.`는 떼고,
/// `user@`는 넘고 맞댄다. 알고 두는 것: scheme 없는 도메인 글(`[good.com](https://evil.com)`)은 `README.md` 같은 파일 이름과 가를 수 없어 본다
fn misleading(text: &str, url: &str) -> bool {
    let host = |u: &str| -> Option<String> {
        let l = u.trim().to_ascii_lowercase();
        let rest = l.strip_prefix("https://").or_else(|| l.strip_prefix("http://")).or_else(|| l.starts_with("www.").then_some(l.as_str()))?;
        let auth = rest.split(['/', '?', '#', '\\']).next()?;
        let h = auth.rsplit('@').next()?.split(':').next()?;
        Some(h.strip_prefix("www.").unwrap_or(h).to_string())
    };
    let Some(dest) = host(url) else { return false };
    // 글 속 모든 `http://`·`https://`·`www.` 자리에서 (앞 글자에 붙어 있어도: `바로가기https://…`, 다시 본 검토 M1). ASCII 밖 글자(조사)에서 끊는다
    let lower = text.to_ascii_lowercase();
    let mut shown: Vec<&str> = vec![];
    for pat in ["http://", "https://", "www."] {
        let mut from = 0;
        while let Some(i) = lower[from..].find(pat) {
            let rest = &text[from + i..];
            let end = rest.find(|c: char| !c.is_ascii() || url_wall(c) || matches!(c, '(' | ')' | '[' | ']')).unwrap_or(rest.len());
            shown.push(&rest[..end]);
            from += i + pat.len();
        }
    }
    shown.into_iter().filter_map(|u| host(u.trim_end_matches(['.', ',', ':', ';', '!', '?']))).filter(|h| !h.is_empty()).any(|h| h != dest)
}

/// 표 칸 하나: 스타일이 붙은 글 조각들
type Cell = Vec<Seg>;

/// 칸 안의 줄들 (`<br>`이 칸 안에 `\n`을 넣는다)
fn cell_lines(c: &Cell) -> Vec<Cell> {
    let mut lines = vec![Cell::new()];
    for seg in c {
        for (i, part) in seg.text.split('\n').enumerate() {
            if i > 0 {
                lines.push(Cell::new());
            }
            if !part.is_empty() {
                lines.last_mut().expect("한 줄은 있다").push(Seg { text: part.to_string(), ..seg.clone() });
            }
        }
    }
    lines
}

/// 가장 넓은 줄의 폭
fn cell_width(c: &Cell) -> usize {
    cell_lines(c).iter().map(|l| l.iter().map(|s| str_width(&s.text)).sum()).max().unwrap_or(0)
}

/// `<br>`·`<br/>`·`<br />` (대소문자 가리지 않는다): GitHub처럼 줄바꿈으로 그린다 (표현만 바꾼다, PHILOSOPHY 1번)
fn is_br(html: &str) -> bool {
    let t = html.trim();
    let Some(inner) = t.strip_prefix('<').and_then(|t| t.strip_suffix('>')) else { return false };
    inner.trim_end_matches('/').trim().eq_ignore_ascii_case("br")
}

struct ListState {
    /// 번호 목록이면 다음 번호
    next: Option<u64>,
    /// 지금 항목의 표시 ("• ", "3. ")
    marker: String,
}

struct TableState {
    aligns: Vec<Alignment>,
    head: Vec<Cell>,
    rows: Vec<Vec<Cell>>,
    row: Vec<Cell>,
    cell: Cell,
    in_head: bool,
}

struct Renderer {
    width: usize,
    base: Style,
    /// `cjk_friendly`가 끼운 문자 (그릴 때 뺀다)
    joiner: Option<char>,
    out: Vec<ScreenRow>,
    /// 지금 블록에 흘러 들어온 글
    inline: Vec<Seg>,
    /// 링크 밖에서 이어 온 글 (스타일): 파서가 한 글을 여러 Text로 나눠 보내도 맨 주소를 한 번에 찾는다
    run: Option<(String, Style)>,
    styles: Vec<Style>,
    lists: Vec<ListState>,
    /// 열린 인용마다, 그 인용이 시작할 때 열려 있던 목록 수 (줄 앞 막대를 겹친 순서대로 붙이려고)
    quotes: Vec<usize>,
    /// 다음에 내보내는 줄이 목록 항목의 첫 줄인가 (표시를 붙인다)
    item_first: bool,
    need_blank: bool,
    /// 코드 블록 (언어, 글)
    code: Option<(String, String)>,
    table: Option<TableState>,
    /// 열린 링크 (글이 시작한 inline 위치, 표 칸 위치, 링크 번호(남기는 주소일 때), 주소)
    links: Vec<(usize, usize, Option<u32>, String)>,
    /// 링크 번호 → 주소 (빈 주소는 싣지 않는 링크, `misleading`)
    urls: Vec<Arc<str>>,
}

impl Renderer {
    fn new(width: usize, base: Style) -> Self {
        Self {
            width,
            base,
            joiner: None,
            out: vec![],
            inline: vec![],
            run: None,
            styles: vec![],
            lists: vec![],
            quotes: vec![],
            item_first: false,
            need_blank: false,
            code: None,
            table: None,
            links: vec![],
            urls: vec![],
        }
    }

    fn style(&self) -> Style {
        self.styles.last().copied().unwrap_or(self.base)
    }

    fn push_style(&mut self, f: impl FnOnce(Style) -> Style) {
        let s = f(self.style());
        self.styles.push(s);
    }

    fn text(&mut self, t: &str, style: Style) {
        let link = self.links.last().and_then(|(_, _, n, _)| *n);
        self.seg(Seg::linked(t, style, link));
    }

    fn seg(&mut self, seg: Seg) {
        if let Some(tb) = self.table.as_mut() {
            tb.cell.push(Seg { text: seg.text.replace('\n', " "), ..seg });
            return;
        }
        self.inline.push(seg);
    }

    fn new_link(&mut self, url: &str) -> u32 {
        self.urls.push(Arc::from(url));
        (self.urls.len() - 1) as u32
    }

    /// 글 (Text): 링크 안이면 그 링크로, 밖이면 이어 모았다가 맨 주소를 찾는다 (`flush_run`)
    fn plain_text(&mut self, t: &str, style: Style) {
        if !self.links.is_empty() {
            return self.text(t, style);
        }
        match self.run.as_mut() {
            Some((r, st)) if *st == style => r.push_str(t),
            _ => {
                self.flush_run();
                self.run = Some((t.to_string(), style));
            }
        }
    }

    /// 모은 글을 내보낸다. 맨 주소는 링크 번호를 단 조각으로 나누고, 나눈 조각은 앞 조각에 붙인다 (그 사이에서 줄을 감지 않게)
    fn flush_run(&mut self) {
        let Some((t, style)) = self.run.take() else { return };
        let mut at = 0;
        for r in bare_urls(&t) {
            if r.start > at {
                self.seg(Seg { text: t[at..r.start].to_string(), style, link: None, glue: at > 0 });
            }
            let n = self.new_link(&t[r.clone()]);
            self.seg(Seg { text: t[r.clone()].to_string(), style, link: Some(n), glue: r.start > 0 });
            at = r.end;
        }
        if at < t.len() {
            self.seg(Seg { text: t[at..].to_string(), style, link: None, glue: at > 0 });
        }
    }

    /// 블록 앞의 빈 줄
    fn begin_block(&mut self) {
        if self.need_blank && !self.out.is_empty() {
            let (_, _, cont) = self.prefixes(false);
            let w = spans_width(&cont);
            self.out.push(ScreenRow::new(Line::from(cont), w));
        }
        self.need_blank = false;
    }

    /// 줄 앞에 붙는 것: 인용 막대, 목록 들여쓰기·표시를 겹친 순서대로. (첫 줄, 첫 줄의 장식 폭, 다음 줄)
    /// 목록 항목 안의 인용은 들여쓰기 다음에 막대, 인용 안의 목록은 막대 다음에 들여쓰기.
    /// 목록 표시가 맨 뒤에 있으면 글로 친다 (장식 폭에 넣지 않는다. 복사하면 목록 모양이 남는다)
    fn prefixes(&mut self, take_marker: bool) -> (Vec<Span<'static>>, usize, Vec<Span<'static>>) {
        let mut first: Vec<Span<'static>> = vec![];
        let mut cont: Vec<Span<'static>> = vec![];
        let mut marker_w = 0;
        let n = self.lists.len();
        for depth in 0..=n {
            for _ in self.quotes.iter().filter(|&&q| q == depth) {
                first.push(Span::styled("▎ ", dim()));
                cont.push(Span::styled("▎ ", dim()));
                marker_w = 0;
            }
            let Some(l) = self.lists.get(depth) else { continue };
            let pad = " ".repeat(str_width(&l.marker));
            if depth + 1 == n && take_marker && self.item_first {
                first.push(Span::styled(l.marker.clone(), self.base.patch(dim())));
                marker_w = str_width(&l.marker);
            } else {
                first.push(Span::raw(pad.clone()));
            }
            cont.push(Span::raw(pad));
        }
        if take_marker {
            self.item_first = false;
        }
        let deco = spans_width(&first) - marker_w;
        (first, deco, cont)
    }

    fn flush(&mut self) {
        self.flush_run();
        if self.inline.iter().all(|s| s.text.trim().is_empty()) {
            self.inline.clear();
            return;
        }
        self.begin_block();
        let segs = std::mem::take(&mut self.inline);
        let (first, deco, cont) = self.prefixes(true);
        self.out.extend(wrap_spans(&segs, &self.urls, self.width, first, deco, cont));
    }

    fn event(&mut self, ev: Event) {
        if !matches!(ev, Event::Text(_)) {
            self.flush_run();
        }
        if let Some((_, body)) = self.code.as_mut() {
            match ev {
                Event::Text(t) => {
                    body.push_str(&clean(&t, self.joiner));
                    return;
                }
                Event::End(TagEnd::CodeBlock) => {}
                _ => return,
            }
        }
        match ev {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(t) => self.plain_text(&clean(&t, self.joiner), self.style()),
            Event::Code(t) => self.text(&clean(&t, self.joiner), self.style().patch(hl(Hl::MdCode))),
            Event::InlineMath(t) | Event::DisplayMath(t) => self.text(&clean(&t, self.joiner), self.style().patch(hl(Hl::MdCode))),
            Event::Html(t) | Event::InlineHtml(t) if is_br(&t) => {
                let style = self.style();
                match self.table.as_mut() {
                    Some(tb) => tb.cell.push(Seg::new("\n", style)),
                    None => self.text("\n", style),
                }
            }
            Event::Html(t) | Event::InlineHtml(t) => self.text(&clean(&t, self.joiner), dim()),
            Event::SoftBreak | Event::HardBreak => self.text("\n", self.style()),
            Event::Rule => {
                self.flush();
                self.begin_block();
                let (_, _, cont) = self.prefixes(false);
                let used = spans_width(&cont);
                let mut spans = cont;
                spans.push(Span::styled("─".repeat(self.width.saturating_sub(used).max(1)), dim()));
                self.out.push(ScreenRow::new(Line::from(spans), used));
                self.need_blank = true;
            }
            Event::TaskListMarker(done) => self.text(if done { "[x] " } else { "[ ] " }, self.style()),
            Event::FootnoteReference(t) => self.text(&format!("[^{t}]"), dim()),
        }
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Paragraph => {}
            Tag::Heading { level, .. } => {
                self.flush();
                self.push_style(|s| match level {
                    HeadingLevel::H1 => s.patch(hl(Hl::MdH1)),
                    HeadingLevel::H2 => s.patch(hl(Hl::MdH2)),
                    _ => s.patch(hl(Hl::MdH3)),
                });
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.begin_block();
                self.quotes.push(self.lists.len());
                self.push_style(|s| s.patch(hl(Hl::MdQuote)));
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => clean(l.split_whitespace().next().unwrap_or(""), self.joiner).into_owned(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
            }
            Tag::HtmlBlock => self.flush(),
            Tag::List(start) => {
                self.flush();
                if self.lists.is_empty() {
                    self.begin_block();
                }
                self.lists.push(ListState { next: start, marker: String::new() });
            }
            Tag::Item => {
                self.flush();
                let depth = self.lists.len();
                if let Some(l) = self.lists.last_mut() {
                    l.marker = match l.next {
                        Some(n) => {
                            l.next = Some(n + 1);
                            format!("{n}. ")
                        }
                        None => match depth {
                            1 => "• ".into(),
                            2 => "◦ ".into(),
                            _ => "▪ ".into(),
                        },
                    };
                }
                self.item_first = true;
            }
            Tag::Table(aligns) => {
                self.flush();
                self.table = Some(TableState { aligns, head: vec![], rows: vec![], row: vec![], cell: vec![], in_head: false });
            }
            Tag::TableHead => {
                if let Some(t) = self.table.as_mut() {
                    t.in_head = true;
                    t.row.clear();
                }
            }
            Tag::TableRow => {
                if let Some(t) = self.table.as_mut() {
                    t.row.clear();
                }
            }
            Tag::TableCell => {
                if let Some(t) = self.table.as_mut() {
                    t.cell.clear();
                }
            }
            Tag::Emphasis => self.push_style(|s| s.add_modifier(Modifier::ITALIC)),
            Tag::Strong => self.push_style(|s| s.add_modifier(Modifier::BOLD)),
            Tag::Strikethrough => self.push_style(|s| s.add_modifier(Modifier::CROSSED_OUT)),
            Tag::Link { dest_url, .. } => {
                let url = clean(&dest_url, self.joiner).into_owned();
                let n = linkable(&url).then(|| self.new_link(&url));
                let cell_at = self.table.as_ref().map_or(0, |t| t.cell.len());
                self.links.push((self.inline.len(), cell_at, n, url));
                self.push_style(|s| s.patch(hl(Hl::MdLink)));
            }
            Tag::Image { .. } => self.text(&t!("markdown.image"), dim()),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => {
                self.flush();
                self.need_blank = true;
            }
            TagEnd::Heading(_) => {
                self.flush();
                self.styles.pop();
                self.need_blank = true;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quotes.pop();
                self.styles.pop();
                self.need_blank = true;
            }
            TagEnd::CodeBlock => {
                if let Some((lang, body)) = self.code.take() {
                    self.code_block(&lang, &body);
                }
                self.need_blank = true;
            }
            TagEnd::HtmlBlock => {
                self.flush();
                self.need_blank = true;
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
                if self.lists.is_empty() {
                    self.need_blank = true;
                }
            }
            TagEnd::Item => self.flush(),
            TagEnd::Table => {
                if let Some(t) = self.table.take() {
                    self.table_block(t);
                }
                self.need_blank = true;
            }
            TagEnd::TableHead => {
                if let Some(t) = self.table.as_mut() {
                    t.head = std::mem::take(&mut t.row);
                    t.in_head = false;
                }
            }
            TagEnd::TableRow => {
                if let Some(t) = self.table.as_mut() {
                    if !t.in_head {
                        let row = std::mem::take(&mut t.row);
                        t.rows.push(row);
                    }
                }
            }
            TagEnd::TableCell => {
                if let Some(t) = self.table.as_mut() {
                    let mut cell = std::mem::take(&mut t.cell);
                    // 칸 앞뒤 공백을 뺀다 (첫 조각의 앞, 마지막 조각의 뒤)
                    if let Some(s) = cell.first_mut() {
                        s.text = s.text.trim_start().to_string();
                    }
                    if let Some(s) = cell.last_mut() {
                        s.text = s.text.trim_end().to_string();
                    }
                    cell.retain(|s| !s.text.is_empty());
                    t.row.push(cell);
                }
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                self.styles.pop();
            }
            TagEnd::Link => {
                self.styles.pop();
                if let Some((start, cell_at, mut n, url)) = self.links.pop() {
                    let segs = match self.table.as_ref() {
                        Some(t) => t.cell.get(cell_at..).unwrap_or_default(),
                        None => self.inline.get(start..).unwrap_or_default(),
                    };
                    let shown: String = segs.iter().map(|s| s.text.as_str()).collect();
                    if let Some(k) = n.filter(|_| misleading(&shown, &url)) {
                        self.urls[k as usize] = Arc::from("");
                        n = None;
                    }
                    if !url.is_empty() && !url.starts_with('#') && shown.trim() != url && self.table.is_none() {
                        // 보이는 주소도 같은 링크 (링크 글과 그 사이 공백까지 한 링크로 밑줄이 그어진다)
                        self.seg(Seg::linked(format!(" ({url})"), dim(), n));
                    }
                }
            }
            TagEnd::Image => self.text("]", dim()),
            _ => {}
        }
    }

    /// 코드 블록: 언어 이름 한 줄, 코드는 왼쪽 막대. 넘치는 줄은 글자 단위로 나눈다
    fn code_block(&mut self, lang: &str, body: &str) {
        self.begin_block();
        let (_, _, cont) = self.prefixes(false);
        let used = spans_width(&cont);
        let avail = self.width.saturating_sub(used + 2).max(1);
        if !lang.is_empty() {
            let mut spans = cont.clone();
            spans.push(Span::styled("╭ ", dim()));
            spans.push(Span::styled(lang.to_string(), dim()));
            self.out.push(ScreenRow::new(Line::from(spans), used + 2));
        }
        let body = body.strip_suffix('\n').unwrap_or(body);
        for raw in body.split('\n') {
            let raw = raw.replace('\t', "    ");
            let mut piece = String::new();
            let mut w = 0;
            let mut pieces = vec![];
            for ch in raw.chars() {
                let cw = char_width(ch);
                if w + cw > avail && w > 0 {
                    pieces.push(std::mem::take(&mut piece));
                    w = 0;
                }
                piece.push(ch);
                w += cw;
            }
            pieces.push(piece);
            for (k, p) in pieces.into_iter().enumerate() {
                let mut spans = cont.clone();
                spans.push(Span::styled("│ ", dim()));
                spans.push(Span::styled(p, self.base.patch(hl(Hl::MdCodeBlock))));
                // 넘쳐서 나눈 조각은 글자 단위라 버린 글이 없다
                let line = Line::from(spans);
                self.out.push(if k == 0 { ScreenRow::new(line, used + 2) } else { ScreenRow::cont(line, used + 2, "") });
            }
        }
    }

    fn table_block(&mut self, t: TableState) {
        self.begin_block();
        let (_, _, cont) = self.prefixes(false);
        let used = spans_width(&cont);
        let avail = self.width.saturating_sub(used);
        let ncol = t.rows.iter().map(Vec::len).chain(std::iter::once(t.head.len())).max().unwrap_or(0);
        if ncol == 0 {
            return;
        }
        let empty = Cell::new();
        let cell = |row: &'_ Vec<Cell>, c: usize| -> Cell { row.get(c).unwrap_or(&empty).clone() };
        let widths: Vec<usize> = (0..ncol)
            .map(|c| t.rows.iter().chain(std::iter::once(&t.head)).map(|r| cell_width(&cell(r, c))).max().unwrap_or(0).max(1))
            .collect();
        let total = widths.iter().sum::<usize>() + 3 * (ncol - 1);
        let bold = self.base.add_modifier(Modifier::BOLD);
        // 머리 칸은 칸 안의 스타일에 굵게를 더한다
        let head: Vec<Cell> = t.head.iter().map(|c| c.iter().map(|s| Seg { style: s.style.add_modifier(Modifier::BOLD), ..s.clone() }).collect()).collect();
        if total <= avail {
            let base = self.base;
            let urls = &self.urls;
            // 표의 한 행: 칸 안에 줄이 여럿이면(`<br>`) 가장 많은 칸만큼 화면 줄. 칸 안 링크는 그 칸 열에 남긴다
            let row_lines = |row: &Vec<Cell>| -> Vec<ScreenRow> {
                let cells: Vec<Vec<Cell>> = (0..ncol).map(|c| cell_lines(&cell(row, c))).collect();
                let height = cells.iter().map(Vec::len).max().unwrap_or(1);
                (0..height)
                    .map(|i| {
                        let mut spans = cont.clone();
                        let mut col = used;
                        let mut links: Vec<RowLink> = vec![];
                        for (c, w) in widths.iter().enumerate() {
                            if c > 0 {
                                spans.push(Span::styled(" │ ", dim()));
                                col += 3;
                            }
                            let segs = cells[c].get(i).cloned().unwrap_or_default();
                            let gap = w.saturating_sub(cell_width(&segs));
                            let (left, right) = match t.aligns.get(c).copied().unwrap_or(Alignment::None) {
                                Alignment::Right => (gap, 0),
                                Alignment::Center => (gap / 2, gap - gap / 2),
                                _ => (0, gap),
                            };
                            if left > 0 {
                                spans.push(Span::styled(" ".repeat(left), base));
                                col += left;
                            }
                            for s in segs {
                                let sw = str_width(&s.text);
                                if let Some(url) = s.link.and_then(|n| urls.get(n as usize).filter(|u| !u.is_empty()).map(|u| (n, u))) {
                                    match links.last_mut() {
                                        Some(l) if l.n == url.0 && l.end == col => l.end += sw,
                                        _ => links.push(RowLink { start: col, end: col + sw, n: url.0, url: url.1.clone() }),
                                    }
                                }
                                col += sw;
                                spans.push(Span::styled(s.text, s.style));
                            }
                            if right > 0 {
                                spans.push(Span::styled(" ".repeat(right), base));
                                col += right;
                            }
                        }
                        ScreenRow { links, ..ScreenRow::new(Line::from(spans), used) }
                    })
                    .collect()
            };
            let mut rows = row_lines(&head);
            let mut sep = cont.clone();
            sep.push(Span::styled(widths.iter().map(|w| "─".repeat(*w)).collect::<Vec<_>>().join("─┼─"), dim()));
            rows.push(ScreenRow::new(Line::from(sep), used));
            for r in &t.rows {
                rows.extend(row_lines(r));
            }
            self.out.extend(rows);
            return;
        }
        // 넓으면 행마다 "머리: 값"
        for (i, r) in t.rows.iter().enumerate() {
            if i > 0 {
                self.out.push(ScreenRow::new(Line::from(cont.clone()), used));
            }
            for c in 0..ncol {
                let mut segs = cell(&head, c);
                segs.push(Seg::new(": ", bold));
                segs.extend(cell(r, c));
                self.out.extend(wrap_spans(&segs, &self.urls, self.width, cont.clone(), used, cont.clone()));
            }
        }
    }

    fn finish(mut self) -> Vec<ScreenRow> {
        self.flush_run();
        if let Some((lang, body)) = self.code.take() {
            self.code_block(&lang, &body);
        }
        if let Some(t) = self.table.take() {
            self.table_block(t);
        }
        self.flush();
        if self.out.is_empty() {
            self.out.push(ScreenRow::plain(Line::raw("")));
        }
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    fn plain(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect::<String>().trim_end().to_string()).collect()
    }

    fn md(text: &str, width: usize) -> Vec<Line<'static>> {
        render(text, width, Style::new())
    }

    fn style_of(lines: &[Line], text: &str) -> Option<Style> {
        lines.iter().flat_map(|l| l.spans.iter()).find(|s| s.content.contains(text)).map(|s| s.style)
    }

    #[test]
    fn inline_styles_and_paragraphs() {
        let l = md("**굵게** 그리고 *기울임*, `코드`, ~~지움~~\n\n둘째 문단", 60);
        assert_eq!(plain(&l), vec!["굵게 그리고 기울임, 코드, 지움", "", "둘째 문단"]);
        assert!(style_of(&l, "굵게").unwrap().add_modifier.contains(Modifier::BOLD));
        assert!(style_of(&l, "기울임").unwrap().add_modifier.contains(Modifier::ITALIC));
        assert_eq!(style_of(&l, "코드").unwrap().fg, Some(Color::Yellow));
        assert!(style_of(&l, "지움").unwrap().add_modifier.contains(Modifier::CROSSED_OUT));
        assert!(!plain(&l).concat().contains("**"), "표시 글자는 보이지 않는다");
    }

    #[test]
    fn soft_breaks_keep_lines() {
        assert_eq!(plain(&md("1\n2\n3", 20)), vec!["1", "2", "3"]);
    }

    #[test]
    fn headings_lists_and_quotes() {
        let l = md("# 제목\n\n## 둘째\n\n- 하나\n- 둘\n  - 안쪽\n\n1. 첫째\n2. 둘째 항목은 길어서 다음 줄로 넘어간다\n\n> 인용", 24);
        let p = plain(&l);
        assert_eq!(p[0], "제목");
        assert!(style_of(&l, "제목").unwrap().add_modifier.contains(Modifier::UNDERLINED));
        assert!(p.contains(&"• 하나".to_string()) && p.contains(&"  ◦ 안쪽".to_string()), "{p:?}");
        let i = p.iter().position(|x| x.starts_with("2. ")).unwrap();
        assert!(p[i + 1].starts_with("   "), "번호 목록의 다음 줄은 들여 쓴다: {p:?}");
        assert!(p.contains(&"▎ 인용".to_string()), "{p:?}");
        for line in &l {
            assert!(line.width() <= 24, "{line:?}");
        }
    }

    #[test]
    fn code_blocks_keep_text_and_wrap_by_chars() {
        let l = md("앞\n\n```rust\nfn main() {\n    println!(\"**안 굵게**\");\n}\n```\n뒤", 20);
        let p = plain(&l);
        assert!(p.contains(&"╭ rust".to_string()), "{p:?}");
        assert!(p.contains(&"│ fn main() {".to_string()), "{p:?}");
        assert!(p.iter().any(|x| x.contains("**안")), "코드 안의 Markdown은 그대로: {p:?}");
        assert!(p.iter().filter(|x| x.starts_with("│ ")).count() >= 4, "넘치는 줄은 나눈다: {p:?}");
        assert_eq!(p.last().map(String::as_str), Some("뒤"));
        // 스트리밍 중 닫히지 않은 코드 블록
        let p = plain(&md("```\nlet a = 1;", 20));
        assert_eq!(p, vec!["│ let a = 1;"]);
    }

    #[test]
    fn tables_fit_or_unfold() {
        let t = "| 이름 | 값 |\n|---|--:|\n| 가 | 1 |\n| 나나 | 22 |";
        let p = plain(&md(t, 40));
        assert_eq!(p, vec!["이름 │ 값", "─────┼───", "가   │  1", "나나 │ 22"]);
        let p = plain(&md(t, 8));
        assert_eq!(p[0], "이름: 가");
        assert!(p.contains(&"값: 22".to_string()), "{p:?}");
    }

    #[test]
    fn links_tasks_and_rules() {
        let p = plain(&md("[문서](https://a.b) 와 <https://c.d>\n\n- [x] 끝\n- [ ] 아직\n\n---", 60));
        assert_eq!(p[0], "문서 (https://a.b) 와 https://c.d");
        assert!(p.contains(&"• [x] 끝".to_string()) && p.contains(&"• [ ] 아직".to_string()), "{p:?}");
        assert!(p.last().unwrap().starts_with("───"));
    }

    #[test]
    fn emphasis_next_to_cjk_and_punctuation() {
        // 닫는 ** 앞이 문장부호, 뒤가 한글 (CommonMark로는 닫히지 않는다)
        let l = md("**2번(승인하고 편집은 묻지 않기)**을 고르면", 60);
        assert_eq!(plain(&l), vec!["2번(승인하고 편집은 묻지 않기)을 고르면"]);
        assert!(style_of(&l, "승인하고").unwrap().add_modifier.contains(Modifier::BOLD));
        assert!(!style_of(&l, "고르면").unwrap().add_modifier.contains(Modifier::BOLD));
        // 여는 ** 앞이 한글, 뒤가 문장부호
        let l = md("이건**\"인용\"**이다, 저건*(기울임)*이다", 60);
        assert_eq!(plain(&l), vec!["이건\"인용\"이다, 저건(기울임)이다"]);
        assert!(style_of(&l, "인용").unwrap().add_modifier.contains(Modifier::BOLD));
        assert!(style_of(&l, "기울임").unwrap().add_modifier.contains(Modifier::ITALIC));
        // 코드 안은 그대로, 끼운 문자는 어디에도 남지 않는다
        let p = plain(&md("`a)**을` 그리고\n\n```\nx)**을\n```", 60));
        assert_eq!(p[0], "a)**을 그리고");
        assert!(p.contains(&"│ x)**을".to_string()), "{p:?}");
        assert!(!p.concat().contains(JOINERS[0]));
        // 원래 되던 것은 그대로
        assert_eq!(plain(&md("2 * 3 * 4, a**b**c, (참고)**굵게**", 60)), vec!["2 * 3 * 4, abc, (참고)굵게"]);
    }

    #[test]
    fn underscore_and_strikethrough_next_to_cjk_and_punctuation() {
        // __ 와 ~~ 도 ** 와 같다 (로드맵 6-3 T7)
        let l = md("__2번(설명)__을 고르고 ~~지운 것(괄호)~~도", 80);
        assert_eq!(plain(&l), vec!["2번(설명)을 고르고 지운 것(괄호)도"]);
        assert!(style_of(&l, "2번").unwrap().add_modifier.contains(Modifier::BOLD));
        assert!(!style_of(&l, "고르고").unwrap().add_modifier.contains(Modifier::BOLD));
        assert!(style_of(&l, "지운").unwrap().add_modifier.contains(Modifier::CROSSED_OUT));
        assert!(!style_of(&l, "도").unwrap().add_modifier.contains(Modifier::CROSSED_OUT));
        // 여는 쪽: 앞이 한글, 뒤가 문장부호
        let l = md("이건__\"굵게\"__이고 저건~~(취소)~~다", 60);
        assert_eq!(plain(&l), vec!["이건\"굵게\"이고 저건(취소)다"]);
        assert!(style_of(&l, "굵게").unwrap().add_modifier.contains(Modifier::BOLD));
        assert!(style_of(&l, "취소").unwrap().add_modifier.contains(Modifier::CROSSED_OUT));
        // 홑 ~·_는 끼우지 않는다 (검토 R1): 한국어의 물결표(네~, 10분~)·식별자가 짝을 지어 글자가 사라지고 칠해지지 않게.
        // pulldown-cmark는 홑 ~도 취소선으로 본다. 홑 _ 기울임은 CommonMark 그대로 (닫는 쪽이 조사 앞이면 글자 그대로)
        for t in ["네~? 정말요~?", "좋아요~! 고마워요~!", "약 10분~(길면 20분), 1시간~(최대)", "월~(금), 화~(목)", "값_(a)과 값_(b)", "이름_\"x\" 그리고 이름_\"y\"", "_기울임(괄호)_은"] {
            let l = md(t, 80);
            assert_eq!(plain(&l), vec![t.to_string()], "{t}");
            assert!(l.iter().flat_map(|l| l.spans.iter()).all(|s| !s.style.add_modifier.intersects(Modifier::CROSSED_OUT | Modifier::ITALIC)), "{t}");
        }
        // 원래 되던 것은 그대로: 낱말 가운데 _는 강조가 아니다 (snake_case. cjk-friendly 규격도 같다)
        assert_eq!(plain(&md("snake_case_name, 한국어_낱말_가운데, ~~줄~~, (참고)__굵게__", 80)), vec!["snake_case_name, 한국어_낱말_가운데, 줄, (참고)굵게"]);
    }

    #[test]
    fn a_joiner_already_in_the_text_stays() {
        // 글에 원래 있던 U+2E2E(⸮)는 빼지 않는다 (에이전트 출력은 편집하지 않는다, PHILOSOPHY 1번). 끼우는 문자는 글에 없는 것으로
        let l = md("물음⸮ **굵게(설명)**을", 60);
        assert_eq!(plain(&l), vec!["물음⸮ 굵게(설명)을"]);
        assert!(style_of(&l, "굵게").unwrap().add_modifier.contains(Modifier::BOLD));
        // 코드 블록 머리의 말 이름에도 남지 않는다 (검토 R3)
        let p = plain(&md("```한__(x)\ncode\n```", 60));
        assert!(p.iter().any(|l| l.contains("한__(x)")) && !p.concat().contains(JOINERS[0]), "{p:?}");
        // 끼울 문자가 모두 글에 있으면 끼우지 않는다 (CommonMark 그대로)
        let all: String = JOINERS.iter().collect();
        assert_eq!(plain(&md(&format!("{all} **굵게(설명)**을"), 60)), vec![format!("{all} **굵게(설명)**을")]);
    }

    #[test]
    fn quotes_inside_lists_and_lists_inside_quotes() {
        let p = plain(&md("1. 하나\n2. 이렇게 보낸다\n   > 인용 글\n\n> - 안쪽 항목", 40));
        assert!(p.contains(&"   ▎ 인용 글".to_string()), "목록 항목 안의 인용은 들여쓰기 다음에 막대: {p:?}");
        assert!(p.contains(&"▎ • 안쪽 항목".to_string()), "인용 안의 목록은 막대 다음에 표시: {p:?}");
    }

    #[test]
    fn table_cells_keep_inline_styles() {
        let t = "| 요소 | 기대 |\n|---|---|\n| **굵게** / *기울임* | `코드` |";
        let l = md(t, 40);
        assert_eq!(plain(&l), vec!["요소          │ 기대", "──────────────┼─────", "굵게 / 기울임 │ 코드"]);
        assert!(style_of(&l, "요소").unwrap().add_modifier.contains(Modifier::BOLD), "머리는 굵게");
        assert!(style_of(&l, "굵게").unwrap().add_modifier.contains(Modifier::BOLD));
        assert!(style_of(&l, "기울임").unwrap().add_modifier.contains(Modifier::ITALIC));
        assert_eq!(style_of(&l, "코드").unwrap().fg, Some(Color::Yellow));
        // 좁아서 세로로 풀 때도
        let l = md(t, 10);
        assert!(style_of(&l, "기울임").unwrap().add_modifier.contains(Modifier::ITALIC));
        assert_eq!(style_of(&l, "코드").unwrap().fg, Some(Color::Yellow));
    }

    /// 본문 버퍼(묶음 D-2)가 쓰는 장식 폭: 인용·코드 막대와 감긴 줄 들여쓰기는 장식, 목록 표시는 글
    #[test]
    fn rows_mark_decoration_and_keep_list_markers() {
        let rows = render_rows("- 하나는 길어서 감긴다\n\n> 인용\n\n```\nls -la\n```", 12, Style::new());
        let got: Vec<(String, usize, Option<String>)> = rows.iter().map(|r| (r.content(), r.deco, r.joint.clone())).collect();
        assert_eq!(got[0], ("• 하나는".into(), 0, None), "목록 표시는 글 (장식 폭 0)");
        assert_eq!(got[1], ("길어서".into(), 2, Some(" ".into())), "감긴 줄의 들여쓰기는 장식");
        assert!(got.contains(&("인용".into(), 2, None)), "인용 막대는 장식: {got:?}");
        assert!(got.contains(&("ls -la".into(), 2, None)), "코드 막대는 장식: {got:?}");
        let nested = render_rows("1. 첫째\n   - 안쪽", 40, Style::new());
        assert_eq!((nested[1].content(), nested[1].deco), ("◦ 안쪽".into(), 3), "안쪽 목록: 바깥 들여쓰기만 장식");
    }

    /// `<br>`은 줄바꿈 (표 칸 안에서도, GitHub처럼). 다른 HTML은 흐린 글 그대로
    #[test]
    fn br_tags_break_lines_even_in_table_cells() {
        assert_eq!(plain(&md("하나<br>둘<br/>셋<BR />넷", 40)), vec!["하나", "둘", "셋", "넷"]);
        assert_eq!(plain(&md("<b>굵게</b>는 그대로", 40)), vec!["<b>굵게</b>는 그대로"]);
        let t = "| 칸 | 설명 |\n|---|---|\n| 가 | 첫 줄<br>둘째 줄 |\n| 나 | 한 줄 |";
        assert_eq!(plain(&md(t, 40)), vec!["칸 │ 설명", "───┼────────", "가 │ 첫 줄", "   │ 둘째 줄", "나 │ 한 줄"]);
        // 좁아서 세로로 풀 때도 줄바꿈
        let p = plain(&md(t, 11));
        assert!(p.windows(2).any(|w| w[0] == "설명: 첫 줄" && w[1] == "둘째 줄"), "{p:?}");
    }

    /// 줄마다 (줄 번호, 그 줄에서 링크 칸의 글, 번호, 주소) (로드맵 U-h)
    fn links_of(text: &str, width: usize) -> Vec<(usize, String, u32, String)> {
        let rows = render_rows(text, width, Style::new());
        let mut out = vec![];
        for (i, r) in rows.iter().enumerate() {
            let chars: Vec<(usize, char)> = {
                let mut col = 0;
                r.line.spans.iter().flat_map(|s| s.content.chars()).map(|c| {
                    let at = col;
                    col += char_width(c);
                    (at, c)
                }).collect()
            };
            for l in &r.links {
                let t: String = chars.iter().filter(|(c, _)| *c >= l.start && *c < l.end).map(|(_, ch)| *ch).collect();
                out.push((i, t, l.n, l.url.to_string()));
            }
        }
        out
    }

    #[test]
    fn links_keep_their_columns() {
        // 링크 글 + 보이는 주소가 한 링크 (사이 공백도), 링크 뒤 공백은 아니다. 자동 링크(글 = 주소)는 주소만
        let l = links_of("[문서 보기](https://a.b) 와 <https://c.d>", 60);
        assert_eq!(l, vec![(0, "문서 보기 (https://a.b)".into(), 0, "https://a.b".into()), (0, "https://c.d".into(), 1, "https://c.d".into())]);
        // 목록 표시 뒤의 열
        let rows = render_rows("- [a](https://x.y)", 40, Style::new());
        assert_eq!((rows[0].links[0].start, rows[0].links[0].end), (2, 2 + "a (https://x.y)".len()));
        // 두 줄로 나뉜 링크는 줄마다 같은 번호
        let l = links_of("앞 [아주 긴 링크 글이 여기 있다](https://example.com/long/path) 뒤", 34);
        assert!(l.len() == 2 && l.iter().all(|(_, _, n, u)| *n == 0 && u == "https://example.com/long/path"), "{l:?}");
        let joined: String = l.iter().map(|(_, t, _, _)| t.as_str()).collect::<Vec<_>>().join(" ");
        assert_eq!(joined, "아주 긴 링크 글이 여기 있다 (https://example.com/long/path)", "나뉜 곳의 공백만 빠진다");
        // 폭보다 긴 주소는 글자 단위로 나뉘어도 줄마다 이어진다
        let url = format!("https://example.com/{}", "a".repeat(30));
        let l = links_of(&format!("<{url}>"), 12);
        assert_eq!(l.iter().map(|(_, t, _, _)| t.as_str()).collect::<String>(), url);
        assert!(l.iter().all(|(_, _, n, _)| *n == 0));
    }

    #[test]
    fn table_links_and_plain_urls() {
        // 표 안 링크 글 (표에서는 주소를 보이지 않는다)
        let l = links_of("| 이름 | 곳 |\n|---|---|\n| 가 | [문서](https://a.b/x) |", 40);
        assert_eq!(l, vec![(2, "문서".into(), 0, "https://a.b/x".into())]);
        // 좁아서 세로로 풀어도
        let l = links_of("| 이름 | 곳 |\n|---|---|\n| 가 | [문서](https://a.b/x) |", 8);
        assert!(l.iter().any(|(_, t, _, u)| t == "문서" && u == "https://a.b/x"), "{l:?}");
        // 글 속 맨 주소: 끝 문장부호는 빼고, 파서가 나눠 보낸 글(`_`·`&`)도 한 주소
        let l = links_of("보기: https://example.com/a_b?c=1&d=2. 끝", 80);
        assert_eq!(l, vec![(0, "https://example.com/a_b?c=1&d=2".into(), 0, "https://example.com/a_b?c=1&d=2".into())]);
        // 한국어 조사 앞에서 끝난다. 조사와 주소 사이에서는 지금처럼 감지 않는다
        assert_eq!(links_of("https://a.b에서 봐", 40)[0].1, "https://a.b");
        assert_eq!(plain(&md("가 https://a.b에서", 16)), vec!["가", "https://a.b에서"]);
        // 괄호: 짝이 맞으면 남기고, 짝 없는 닫는 괄호는 뺀다
        assert_eq!(links_of("(참고 https://a.b/c_(d))", 40)[0].1, "https://a.b/c_(d)");
        assert_eq!(links_of("(참고 https://a.b)", 40)[0].1, "https://a.b");
        // `/` 바로 뒤가 조사뿐이면 그 앞에서, 한중일 문장부호·전각 기호 앞에서 끝난다 (다시 본 검토 N3)
        assert_eq!(links_of("http://localhost:3000/으로 접속", 60)[0].1, "http://localhost:3000/");
        assert_eq!(links_of("https://github.com/에서 받기", 60)[0].1, "https://github.com/");
        assert_eq!(links_of("https://a.b/한글。다음", 60)[0].1, "https://a.b/한글");
        assert_eq!(links_of("「https://a.b/위키」 참고", 60)[0].1, "https://a.b/위키");
        assert_eq!(links_of("https://a.b/한글，그리고", 60)[0].1, "https://a.b/한글");
        // 글자처럼 쓰는 々는 벽이 아니다, 조사와 같은 한 글자 쪽 이름 뒤로 경로가 이어지면 쪽 이름 (다시 본 검토 M2·M3)
        assert_eq!(links_of("https://ja.wikipedia.org/wiki/佐々木 참고", 60)[0].1, "https://ja.wikipedia.org/wiki/佐々木");
        assert_eq!(links_of("https://a.b/가/c 참고", 60)[0].1, "https://a.b/가/c");
        assert_eq!(links_of("http://localhost:3000/으로. 접속", 60)[0].1, "http://localhost:3000/");
        // 경로·물음 안의 한글은 주소로, 낱말에 붙은 한글은 조사로 (검토 R1). 짝 없는 ]는 뺀다 (검토 R3)
        assert_eq!(links_of("참고 https://ko.wikipedia.org/wiki/한글_문서 를", 60)[0].1, "https://ko.wikipedia.org/wiki/한글_문서");
        assert_eq!(links_of("검색 https://a.b/s?q=한글&x=1 끝", 60)[0].1, "https://a.b/s?q=한글&x=1");
        assert_eq!(links_of("주소 https://a.b/x에서", 60)[0].1, "https://a.b/x");
        assert_eq!(links_of("참고 [https://a.b] 끝", 60)[0].1, "https://a.b");
        assert_eq!(links_of("참고 [보기](https://a.b/[x]) 끝", 60)[0].3, "https://a.b/[x]", "짝이 맞는 []는 남는다");
        // 링크가 아닌 것: 코드 안, 코드 블록, 글자 뒤에 붙은 것, http가 아닌 주소 (보이는 글은 그대로)
        assert!(links_of("`https://a.b` 그리고\n\n```\nhttps://c.d\n```\n\nxhttps://e.f", 40).is_empty());
        let rows = render_rows("[파일](src/a.rs) [메일](mailto:a@b.c)", 60, Style::new());
        assert!(rows[0].links.is_empty());
        assert_eq!(plain(&md("[파일](src/a.rs)", 60)), vec!["파일 (src/a.rs)"]);
        // 보이는 글은 링크가 있어도 그대로
        assert_eq!(plain(&md("[문서](https://a.b) 와 <https://c.d>", 60)), vec!["문서 (https://a.b) 와 https://c.d"]);
    }

    /// 주소처럼 보이는 링크 글이 다른 곳을 가리키면 링크를 싣지 않는다 (검토 R2: 표 안에서는 주소가 보이지 않는다)
    #[test]
    fn misleading_link_text_gets_no_link() {
        assert!(links_of("| 곳 |\n|---|\n| [https://good.com](https://evil.com) |", 40).is_empty());
        assert!(links_of("[https://good.com](https://evil.com)", 60).is_empty());
        assert_eq!(plain(&md("[https://good.com](https://evil.com)", 60)), vec!["https://good.com (https://evil.com)"], "보이는 글은 그대로");
        assert!(links_of("[www.good.com](https://evil.com)", 60).is_empty());
        assert!(links_of("[https://good.com](https://good.com@evil.com)", 60).is_empty(), "user@ 뒤가 호스트");
        // 다른 모양으로 감싸도 (앞 낱말, 괄호, 그림 글, www. 낱말, 다시 본 검토 N1)
        for t in ["[보기 https://good.com](https://evil.com)", "[(https://good.com)](https://evil.com)", "[![https://good.com](x.png)](https://evil.com)", "[보기 www.good.com](https://evil.com)"] {
            assert!(links_of(&format!("| 곳 |\n|---|\n| {t} |"), 60).is_empty(), "{t}");
        }
        // 같은 곳을 가리키면 그대로 (다시 본 검토 N2: 주소 뒤 낱말, 끝 문장부호)
        assert_eq!(links_of("[https://good.com 문서](https://good.com/doc)", 80).len(), 1);
        assert_eq!(links_of("[https://a.b.](https://a.b)", 80).len(), 1);
        // 글자에 붙여 써도 (다시 본 검토 M1). 조사가 붙은 같은 곳은 그대로
        for t in ["[바로가기https://good.com](https://evil.com)", "[xhttps://good.com](https://evil.com)", "[보기www.good.com](https://evil.com)"] {
            assert!(links_of(&format!("| 곳 |\n|---|\n| {t} |"), 60).is_empty(), "{t}");
        }
        assert_eq!(links_of("[https://good.com에서 보기](https://good.com/x)", 80).len(), 1);
        // `\`는 호스트를 끊는다 (다시 본 검토 N4: 브라우저는 `\`를 `/`로 읽는다)
        assert!(links_of("[https://good.com](https://evil.com\\\\@good.com)", 80).is_empty());
        // 같은 곳이면 그대로 (경로가 달라도, www.는 떼고)
        assert_eq!(links_of("[https://github.com/a](https://github.com/a/blob/main)", 80).len(), 1);
        assert_eq!(links_of("| 곳 |\n|---|\n| [https://good.com](https://www.good.com/x) |", 60).len(), 1);
        // 주소처럼 보이지 않는 글은 그대로 링크 (README.md, 문서)
        assert_eq!(links_of("[README.md](https://github.com/a/README.md) [문서](https://x.y)", 80).len(), 2);
    }

    #[test]
    fn unclosed_emphasis_while_streaming() {
        assert_eq!(plain(&md("**아직 안 닫힘", 40)), vec!["**아직 안 닫힘"]);
        assert_eq!(plain(&md("**닫힘**", 40)), vec!["닫힘"]);
    }
}
