//! 본문(대화 창) 읽기 전용 버퍼.
//!
//! - 글은 화면에 보이는 글에서 줄 앞 장식(블록 머리표 `❯` `✓`, 인용·코드 막대, 감긴 줄 들여쓰기)을 빼고, 화면 폭 때문에
//!   감긴 줄은 다시 이은 것이다 (view.rs가 블록마다 그린 줄로 만든다). 그래서 문단을 `yy`·`V y`로 복사하면 한 줄로 들어간다.
//!   목록 표시(`•` `1.`)는 글로 남긴다 (여러 항목을 복사해도 목록 모양이 남게). 블록 사이에는 빈 줄 하나
//! - 커서·고르기·복사는 입력창과 같은 엔진(input.rs `TextInput`, edit.rs)을 쓴다. 글은 고치지 않는다
//! - `j` `k`는 화면 줄 단위다 (LazyVim이 j/k를 gj/gk로 묶는 것과 같다). 숫자 없는 `gg` `G`도 맨 위·맨 아래 화면 줄.
//!   다른 이동(`w b e 0 ^ $`, 숫자 붙은 `gg` `G`)과 연산자 범위(`yj` `yy`)는 글 줄 단위 (edit.rs 그대로, nvim과 같다)
//! - 블록 visual(`Ctrl+v`)은 화면 줄 × 화면 열(장식 포함)의 네모다: 감긴 문단도 보이는 대로 줄마다 자른다.
//!   `y`는 줄마다 네모에 걸친 글자를 '\n'으로 이어 블록 레지스터로, `zy`는 줄마다 뒤 공백을 뺀다, `$`면 줄마다 끝까지
//! - 커서는 (블록, 블록 안 위치)로 기억해서, 글이 흘러 들어오거나 블록을 접거나 폭이 바뀌어도 같은 글자에 있다.
//!   처음에는 맨 아래 줄에 있고, 커서가 맨 아래 화면 줄이면 새 글을 따라간다 (고르는 중이 아닐 때. 대화 창 밖에서도)

use crate::edit::{self, Motion, Operator, Register, TextObj, VisualKind};
use crate::input::TextInput;
use crate::wrap::str_width;
use std::time::{Duration, Instant};

/// 복사한 곳을 칠해 두는 시간 (LazyVim `vim.highlight.on_yank`)
pub const FLASH: Duration = Duration::from_millis(300);

/// 화면 한 줄이 버퍼 글의 어디인가
#[derive(Debug, Clone, PartialEq)]
pub struct BodyRow {
    /// 이 화면 줄의 글 `[start, end)` (장식을 뺀 글)
    pub start: usize,
    pub end: usize,
    /// 줄 앞 장식의 폭 (블록 여백 2칸 포함). 화면 열 = deco + 글의 폭
    pub deco: usize,
    /// 어느 블록인가 (블록 뒤의 빈 줄은 앞 블록)
    pub item: usize,
    /// 커서가 서지 않는 줄 (대화 창 그림 상자 밑에 더한 빈 줄: 글은 앞 줄 끝과 같은 자리라 커서는 앞 줄에 있다). `j` `k`·화면 스크롤은 건너간다
    pub pad: bool,
    /// 질문 밑 그림 줄이면 (그 질문의 몇째 그림인가 (0부터), 그 줄 글자의 화면 열 `[from, to)`, porchr#35). 그림 줄은 모두 장식이라
    /// 글자 열을 따로 둔다 (마우스는 글자 위만 연다)
    pub image: Option<(usize, (usize, usize))>,
}

/// 글 속 링크 하나 (Markdown 링크 글·보이는 ` (주소)`·표 안 링크 글·맨 주소: 대화 창이 OSC 8을 싣는 칸과 같다). `gx`가 그 안이면 이 주소를 연다
#[derive(Debug, Clone, PartialEq)]
pub struct BodyLink {
    /// 글 `[start, end)` (두 줄로 나뉜 링크는 사이에 버린 공백까지 하나로)
    pub start: usize,
    pub end: usize,
    /// 블록과 그 글 안의 링크 번호 (두 줄로 나뉜 링크를 잇는다)
    item: usize,
    n: u32,
    pub url: std::sync::Arc<str>,
}

/// 본문 버퍼를 만든다 (view.rs). 화면 줄을 위에서부터 차례로 넣는다
#[derive(Debug, Default)]
pub struct BodyBuilder {
    text: String,
    rows: Vec<BodyRow>,
    item_start: Vec<usize>,
    links: Vec<BodyLink>,
}

impl BodyBuilder {
    /// 화면 줄 하나. `joint`가 있으면 앞 줄에서 감겨 넘어온 줄이라 버린 글로 앞 줄에 잇는다. 없으면 새 줄
    pub fn row(&mut self, content: &str, deco: usize, joint: Option<&str>, item: usize) {
        match joint {
            Some(j) if !self.rows.is_empty() => self.text.push_str(j),
            _ if !self.rows.is_empty() => self.text.push('\n'),
            _ => {}
        }
        while self.item_start.len() <= item {
            self.item_start.push(self.text.len());
        }
        let start = self.text.len();
        self.text.push_str(content);
        self.rows.push(BodyRow { start, end: self.text.len(), deco, item, pad: false, image: None });
    }

    /// 마지막으로 넣은 줄이 질문의 `k`째 그림 줄이다 (0부터). `cols`는 그 줄 글자의 화면 열 `[from, to)` (블록 여백 포함)
    pub fn mark_image(&mut self, k: usize, cols: (usize, usize)) {
        if let Some(r) = self.rows.last_mut() {
            r.image = Some((k, cols));
        }
    }

    /// 마지막으로 넣은 줄의 링크 칸 (`ScreenRow::links`). `shift`는 그 칸 열에 더할 폭 (블록 여백): 칸 열을 글 위치로 바꾼다.
    /// 앞 줄에서 이어진 같은 링크(같은 블록·번호, 사이가 공백뿐)는 하나로 잇는다
    pub fn mark_links(&mut self, links: &[crate::wrap::RowLink], shift: usize) {
        use unicode_segmentation::UnicodeSegmentation;
        let Some(r) = self.rows.last() else { return };
        for l in links {
            let (a, b) = (l.start + shift, l.end + shift);
            let (mut w, mut s, mut e) = (r.deco, None, r.end);
            for (i, g) in self.text[r.start..r.end].grapheme_indices(true) {
                if w >= b {
                    e = r.start + i;
                    break;
                }
                let cw = crate::wrap::cluster_width(g);
                if s.is_none() && w + cw > a {
                    s = Some(r.start + i);
                }
                w += cw;
            }
            let Some(s) = s.filter(|s| *s < e) else { continue };
            match self.links.last_mut() {
                Some(p) if p.item == r.item && p.n == l.n && p.url == l.url && p.end <= s && self.text[p.end..s].chars().all(char::is_whitespace) => p.end = e,
                _ => self.links.push(BodyLink { start: s, end: e, item: r.item, n: l.n, url: l.url.clone() }),
            }
        }
    }

    /// 커서가 서지 않는 빈 줄 (대화 창 그림 상자 밑에 더한 줄): 글은 더하지 않는다
    pub fn pad_row(&mut self, item: usize) {
        let at = self.text.len();
        self.rows.push(BodyRow { start: at, end: at, deco: 2, item, pad: true, image: None });
    }

    /// 만든 글 (블록 하나만 넣었으면 그 블록의 글: 찾기가 접힌 블록을 편 모양으로 찾을 때, view.rs `expanded_text`)
    pub fn into_text(self) -> String {
        self.text
    }
}

#[derive(Debug, Default, Clone)]
pub struct Body {
    buf: TextInput,
    pub rows: Vec<BodyRow>,
    /// 글 속 링크 (글 차례, `gx`)
    links: Vec<BodyLink>,
    /// 블록 i의 글이 시작하는 곳
    item_start: Vec<usize>,
    /// `j` `k`가 지키는 화면 열 (장식 포함). None이면 지금 커서의 열
    want: Option<usize>,
    /// 아직 그리지 않은 블록으로 가라고 했다 (다음에 다시 만들 때 그 블록 처음으로)
    pending_item: Option<usize>,
    /// 복사한 곳 `[s, e)`과 복사한 때. `FLASH` 동안 칠한다
    pub flash: Option<(usize, usize, Instant)>,
    /// 마지막으로 다시 만든 판 (만들 때마다 새 번호, 만든 적 없으면 0). 대화 창이 그린 줄을 다시 쓸 때 이 버퍼가 그 줄로 만든 것인지 본다
    built: u64,
}

impl Body {
    pub fn text(&self) -> &str {
        self.buf.text()
    }

    /// 마지막으로 다시 만든 판 ([`Body::rebuild`]마다 새 번호)
    pub fn built(&self) -> u64 {
        self.built
    }

    /// 아직 그리지 않은 블록으로 가라고 한 것이 남았다 (다음에 다시 만들어야 간다)
    pub fn pending(&self) -> bool {
        self.pending_item.is_some()
    }

    /// 블록이 빠졌다 (되감은 턴, porchr#27. `gone`: 뺀 블록의 옛 번호, 오름차순). 다음에 다시 만들 때 커서는 옛 블록 번호로 새 배치를
    /// 찾으니, 빠진 자리 뒤에 있던 커서는 그 블록의 새 번호(빠진 블록이면 그 앞 남은 블록) 처음으로 가게 둔다. 맨 아래 줄이면 그대로 따라간다.
    /// 빠진 자리에 걸친 고르기는 그만두고, 아직 그리지 않은 블록으로 가라던 것이 그 자리 뒤면 버린다 (다음 턴의 블록이 그 번호를 쓴다)
    pub fn items_cut(&mut self, gone: &[usize]) {
        let Some(&first) = gone.first() else { return };
        let moved = |i: usize| gone.binary_search(&i).err().map(|k| i - k);
        if self.pending_item.is_some_and(|i| i >= first) {
            self.pending_item = None;
        }
        if self.rows.is_empty() {
            return;
        }
        let cur = self.cursor();
        let item = self.item_of(cur);
        if self.visual_range().is_some_and(|(s, e, _)| self.item_of(s) >= first || self.item_of(e) >= first) {
            self.visual_stop();
        }
        if item < first || self.row_of(cur) == self.last_row() {
            return;
        }
        self.pending_item = moved(item).or_else(|| (0..item).rev().find_map(moved));
    }

    pub fn cursor(&self) -> usize {
        self.buf.cursor()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// p가 있는 화면 줄 (커서가 서지 않는 줄은 건너 앞 줄)
    pub fn row_of(&self, p: usize) -> usize {
        let mut r = self.rows.partition_point(|r| r.start <= p).saturating_sub(1);
        while r > 0 && self.rows[r].pad {
            r -= 1;
        }
        r
    }

    /// 화면 줄 r이 질문 밑 그림 줄이면 (블록, 그 질문의 몇째 그림, 0부터)
    pub fn image_of_row(&self, r: usize) -> Option<(usize, usize)> {
        self.rows.get(r).and_then(|x| x.image.map(|(k, _)| (x.item, k)))
    }

    /// 화면 줄 r의 화면 열 col(블록 여백 포함)이 그림 줄의 글자 위면 (블록, 몇째 그림). 앞 빈칸·글 끝 뒤(그 옆에 놓인 그림 상자 자리)는 None
    pub fn image_at(&self, r: usize, col: usize) -> Option<(usize, usize)> {
        let x = self.rows.get(r)?;
        let (k, (from, to)) = x.image?;
        (from..to).contains(&col).then_some((x.item, k))
    }

    /// 글 위치 p를 덮는 링크의 주소 (`gx`: 링크 글 위에서도 그 주소를 연다, porchr#38)
    pub fn link_at(&self, p: usize) -> Option<&str> {
        let i = self.links.partition_point(|l| l.start <= p).checked_sub(1)?;
        let l = &self.links[i];
        (p < l.end).then_some(&*l.url)
    }

    /// p에서 다음·앞 n째 링크의 처음 (`]l` `[l`). 앞으로 갈 때 p가 링크 가운데면 그 링크 처음이 첫째. 모자라면 있는 데까지, 하나도 없으면 None.
    /// 링크는 Markdown 링크 글(보이는 ` (주소)`까지 한 링크)·표 안 링크 글·맨 주소라 처음은 링크 글이나 주소다
    pub fn link_step(&self, p: usize, next: bool, n: usize) -> Option<usize> {
        let n = n.max(1);
        let pick = |it: &mut dyn Iterator<Item = usize>| it.take(n).last();
        if next {
            pick(&mut self.links.iter().map(|l| l.start).filter(|s| *s > p))
        } else {
            pick(&mut self.links.iter().rev().map(|l| l.start).filter(|s| *s < p))
        }
    }

    /// 커서가 설 수 있는 맨 아래 화면 줄
    pub fn last_row(&self) -> usize {
        self.rows.iter().rposition(|r| !r.pad).unwrap_or(0)
    }

    /// 화면 줄 r이 커서가 서지 않는 줄이면 `down` 쪽(없으면 반대쪽)으로 가장 가까운 설 수 있는 줄
    fn real_row(&self, r: usize, down: bool) -> usize {
        let ok = |i: &usize| !self.rows[*i].pad;
        let r = r.min(self.rows.len().saturating_sub(1));
        if self.rows.get(r).is_none_or(|x| !x.pad) {
            return r;
        }
        let below = (r + 1..self.rows.len()).find(ok);
        let above = (0..r).rev().find(ok);
        if down { below.or(above) } else { above.or(below) }.unwrap_or(r)
    }

    /// p가 있는 블록
    pub fn item_of(&self, p: usize) -> usize {
        self.item_start.partition_point(|s| *s <= p).saturating_sub(1)
    }

    /// 블록 i의 글 `[s, e)` (뒤의 빈 줄은 빼고)
    pub fn item_range(&self, i: usize) -> Option<(usize, usize)> {
        let s = *self.item_start.get(i)?;
        let e = self.item_start.get(i + 1).map(|n| n - 2).unwrap_or(self.text().len());
        Some((s, e.max(s)))
    }

    /// 블록 i의 글이 시작하는 곳
    pub fn item_start(&self, i: usize) -> Option<usize> {
        self.item_start.get(i).copied()
    }

    /// 커서를 p로 (찾기·마크로 뛸 때). normal 커서로 맞추고 `j` `k`의 열은 잊는다
    pub fn jump_to(&mut self, p: usize) {
        let p = edit::clamp_normal(self.text(), p.min(self.text().len()));
        self.buf.set_cursor(p);
        self.want = None;
        self.pending_item = None;
    }

    /// 위치 → (블록, 블록 안 위치). 마크와 찾기의 시작 자리 (글이 흘러 들어오거나 접고 펴도 같은 글자)
    pub fn anchor_of(&self, p: usize) -> (usize, usize) {
        self.anchor(p)
    }

    /// (블록, 블록 안 위치) → 지금 글의 위치 (블록이 줄었으면 그 블록 끝으로)
    pub fn pos_of(&self, a: (usize, usize)) -> usize {
        Self::resolve(&self.item_start, self.text(), a)
    }

    /// 화면 줄 `[top, top + h)`가 덮는 글 `[s, e)` (찾은 곳 칠하기는 보이는 곳만 찾는다)
    pub fn visible_range(&self, top: usize, h: usize) -> Option<(usize, usize)> {
        let first = self.rows.get(top)?;
        let last = self.rows.get((top + h).min(self.rows.len()).saturating_sub(1))?;
        Some((first.start, last.end))
    }

    /// p의 화면 열 (장식 포함)
    pub fn col_of(&self, p: usize) -> usize {
        let Some(r) = self.rows.get(self.row_of(p)) else { return 0 };
        r.deco + str_width(&self.text()[r.start..p.max(r.start)])
    }

    /// 고르기를 이 두 자리로 (마우스로 끌어 고를 때, mouse.rs: 시작 자리 `anchor`, 커서 `cursor`)
    pub fn set_visual(&mut self, anchor: usize, cursor: usize, kind: VisualKind) {
        let t = self.text();
        let (a, c) = (edit::clamp_normal(t, anchor.min(t.len())), edit::clamp_normal(t, cursor.min(t.len())));
        self.buf.set_visual(a, c, kind);
        self.want = None;
        self.pending_item = None;
    }

    /// 화면 줄 r에서 화면 열 col을 덮는 글자 (줄이 짧으면 끝 글자, 빈 줄이면 그 자리). 줄 앞 장식(블록 여백·인용 막대·그림 상자 옆
    /// 자리) 위면 그 줄 첫 글자
    pub fn pos_in_row(&self, r: usize, col: usize) -> usize {
        let row = &self.rows[r];
        let mut w = row.deco;
        let mut last = row.start;
        use unicode_segmentation::UnicodeSegmentation;
        for (i, g) in self.text()[row.start..row.end].grapheme_indices(true) {
            let cw = crate::wrap::cluster_width(g);
            last = row.start + i;
            if w + cw > col {
                return last;
            }
            w += cw;
        }
        last
    }

    fn set_row(&mut self, r: usize, want: usize) {
        let p = self.pos_in_row(r, want);
        self.buf.set_cursor(p);
        self.want = Some(want);
    }

    /// 이동. `j` `k`(숫자 없는 `gg` `G`도)는 화면 줄, 나머지는 edit.rs 그대로
    pub fn motion(&mut self, m: Motion, count: Option<usize>) {
        if self.rows.is_empty() {
            return;
        }
        let n = count.unwrap_or(1).max(1);
        let (r, last) = (self.row_of(self.cursor()), self.last_row());
        // 화면 줄 처음·끝·첫 글자·가운데 (`g0` `g$` `g^` `gm`): 본문은 화면 줄을 이미 안다
        let row = &self.rows[r];
        let in_row = &self.text()[row.start..row.end];
        let row_pos = match m {
            Motion::ScreenLineStart => Some(row.start),
            Motion::ScreenLineEnd => Some(in_row.char_indices().next_back().map(|(i, _)| row.start + i).unwrap_or(row.start)),
            Motion::ScreenFirstChar => Some(in_row.char_indices().find(|(_, c)| !edit::is_space(*c)).map(|(i, _)| row.start + i).unwrap_or(row.start)),
            Motion::ScreenMiddle => Some(self.pos_in_row(r, row.deco + str_width(in_row) / 2)),
            _ => None,
        };
        if let Some(p) = row_pos {
            self.buf.set_cursor(p);
            self.want = None;
            return;
        }
        // 커서가 서지 않는 줄은 세지 않고 건너간다
        let step = |from: usize, down: bool| {
            let mut t = from;
            for _ in 0..n {
                let next = if down { (t + 1..=last).find(|i| !self.rows[*i].pad) } else { (0..t).rev().find(|i| !self.rows[*i].pad) };
                match next {
                    Some(x) => t = x,
                    None => break,
                }
            }
            t
        };
        let target = match (m, count) {
            // `j` `k`가 이미 화면 줄이라 `gj` `gk`도 같다
            (Motion::Down | Motion::ScreenDown | Motion::DisplayDown, _) => Some(step(r, true)),
            (Motion::Up | Motion::ScreenUp | Motion::DisplayUp, _) => Some(step(r, false)),
            (Motion::FirstLine, None) => Some(0),
            (Motion::LastLine, None) => Some(last),
            _ => None,
        };
        match target {
            Some(t) => {
                let want = self.want.unwrap_or_else(|| self.col_of(self.cursor()));
                self.set_row(t, want);
            }
            None => {
                self.buf.motion(m, count, true);
                self.want = (m == Motion::LineEnd).then_some(usize::MAX);
            }
        }
    }

    /// 화면 스크롤 (`Ctrl+e` `Ctrl+f` `Ctrl+d` `zt` …, screen.rs): 보이는 곳(`top`)을 옮기고 커서를 그 안으로.
    /// `first`면 커서는 그 줄 첫 글자, 아니면 `j` `k`처럼 화면 열을 지킨다
    pub fn scroll(&mut self, s: crate::screen::Scroll, count: Option<usize>, height: usize, scrolloff: usize, top: &mut usize, first: bool) {
        if self.rows.is_empty() {
            return;
        }
        let v = crate::screen::Viewport { top: *top, height, total: self.rows.len(), scrolloff };
        let r = self.row_of(self.cursor());
        let (t, row) = crate::screen::scroll(v, r, s, count);
        *top = t;
        self.goto_row(row, first);
    }

    /// 화면 줄 r로. `first`면 그 글 줄의 첫 글자 (`H` `M` `L` `z<CR>`), 아니면 화면 열을 지킨다
    pub fn goto_row(&mut self, r: usize, first: bool) {
        if self.rows.is_empty() {
            return;
        }
        // 커서가 서지 않는 줄이면 커서가 가던 쪽으로 (Ctrl+e는 아래, Ctrl+y는 위: 보이는 곳 밖으로 되밀리지 않게)
        let r = self.real_row(r, r > self.row_of(self.cursor()));
        if first {
            let t = self.text();
            let p = edit::first_nonblank(t, edit::line_start(t, self.rows[r].start));
            self.buf.set_cursor(edit::clamp_normal(t, p));
            self.want = None;
        } else if r != self.row_of(self.cursor()) {
            let want = self.want.unwrap_or_else(|| self.col_of(self.cursor()));
            self.set_row(r, want);
        }
    }

    /// 블록 처음으로. 아직 그리지 않은 블록이면 다음에 다시 만들 때
    pub fn goto_item(&mut self, i: usize) {
        match self.item_start.get(i) {
            Some(&p) => {
                self.buf.set_cursor(p);
                self.want = None;
                // 앞서 아직 그리지 않은 블록으로 가라고 했던 것은 낡았다 (다음에 다시 만들 때 커서를 끌어가지 않게)
                self.pending_item = None;
            }
            None => self.pending_item = Some(i),
        }
    }

    /// 블록 끝 줄의 첫 글자로 (`zk` `]z`). 아직 그리지 않은 블록이면 그 블록 처음으로
    pub fn goto_item_end(&mut self, i: usize) {
        match self.item_range(i) {
            Some((s, e)) => {
                let t = self.text();
                // 끝 글자 자리 (e - 1은 한글 글자 가운데였다)
                let q = if e > s { edit::prev(t, e) } else { s };
                let p = edit::clamp_normal(t, edit::first_nonblank(t, edit::line_start(t, q)));
                self.buf.set_cursor(p);
                self.want = None;
            }
            None => self.goto_item(i),
        }
    }


    /// 대화 창에 들어올 때 (그때까지 맨 아래를 보이고 있었다): 기억한 커서가 화면을 움직이지 않고 보이면 그대로,
    /// 아니면 맨 아래 줄 처음으로
    pub fn enter(&mut self, height: usize, scrolloff: usize) {
        if self.rows.is_empty() {
            return;
        }
        let first = self.rows.len().saturating_sub(height);
        if first > 0 && self.row_of(self.cursor()) < first + scrolloff {
            let p = self.rows[self.last_row()].start;
            self.buf.set_cursor(p);
            self.want = None;
        }
    }

    /// 대화 창에 들어올 때 (맨 아래가 아닌 곳을 보이고 있었다): 보이는 곳(`top`부터 `height`줄)은 그대로 두고,
    /// 커서가 그 밖이거나 scrolloff 안쪽이 아니면 보이는 곳 안으로 옮긴다 (그러면 `scroll_for_cursor`가 화면을 움직이지 않는다)
    pub fn enter_view(&mut self, top: usize, height: usize, scrolloff: usize) {
        if self.rows.is_empty() {
            return;
        }
        let last = self.rows.len() - 1;
        let r = self.row_of(self.cursor());
        let lo = if top == 0 { 0 } else { (top + scrolloff).min(last) };
        let bottom = top + height.max(1) - 1;
        let hi = if bottom >= last { last } else { bottom.saturating_sub(scrolloff).max(lo) };
        let t = self.real_row(r.clamp(lo, hi), r < lo);
        if t != r {
            self.buf.set_cursor(self.rows[t].start);
            self.want = None;
        }
    }

    /// 커서 줄이 보이게 맨 위 줄을 정한다 (vim `scrolloff`: 커서 위아래에 늘 몇 줄을 남긴다)
    pub fn scroll_for_cursor(&self, top: usize, height: usize, scrolloff: usize) -> usize {
        let r = self.row_of(self.cursor());
        let h = height.max(1);
        let mut top = top;
        if r < top + scrolloff {
            top = r.saturating_sub(scrolloff);
        }
        if r + scrolloff >= top + h {
            top = r + scrolloff + 1 - h;
        }
        top.min(self.rows.len().saturating_sub(h))
    }

    // ---- visual ----

    pub fn visual_start(&mut self, kind: VisualKind) {
        self.buf.visual_start(kind);
    }

    pub fn visual_stop(&mut self) {
        self.buf.visual_stop();
    }

    pub fn visual(&self) -> Option<VisualKind> {
        self.buf.visual()
    }

    pub fn visual_swap(&mut self) {
        self.buf.visual_swap();
        self.want = None;
    }

    pub fn visual_textobj(&mut self, obj: TextObj, count: Option<usize>) {
        self.buf.visual_textobj(obj, count);
        self.want = None;
    }

    /// 고른 범위 `[s, e)`와 줄 단위인가 (줄 단위면 e는 끝 줄의 줄 끝)
    pub fn visual_range(&self) -> Option<(usize, usize, bool)> {
        self.buf.visual_range()
    }

    // ---- 블록 visual: 화면 줄 × 화면 열 ----

    /// 블록의 네모: 화면 줄 `r0..=r1`, 화면 열 `left..=right`(장식 포함), `$`로 줄마다 끝까지인가
    pub fn block_rect(&self) -> Option<(usize, usize, usize, usize, bool)> {
        let (a, k) = self.buf.visual_anchor()?;
        if k != VisualKind::Block || self.rows.is_empty() {
            return None;
        }
        let span = |p: usize| {
            let s = self.col_of(p);
            let w = edit::char_at(self.text(), p).filter(|c| *c != '\n').map(|_| crate::wrap::cluster_width(&self.text()[p..edit::next(self.text(), p)])).unwrap_or(1);
            (s, s + w.max(1) - 1)
        };
        let c = self.cursor();
        let ((sa, ea), (sc, ec)) = (span(a), span(c));
        let (ra, rc) = (self.row_of(a), self.row_of(c));
        Some((ra.min(rc), ra.max(rc), sa.min(sc), ea.max(ec), self.want == Some(usize::MAX)))
    }

    /// 화면 줄 r에서 블록에 걸친 글 `[s, e)`
    pub fn block_span(&self, r: usize) -> Option<(usize, usize)> {
        let (r0, r1, left, right, max) = self.block_rect()?;
        if r < r0 || r > r1 {
            return None;
        }
        let row = self.rows.get(r)?;
        let mut w = row.deco;
        let mut span: Option<(usize, usize)> = None;
        use unicode_segmentation::UnicodeSegmentation;
        for (i, g) in self.text()[row.start..row.end].grapheme_indices(true) {
            let cw = crate::wrap::cluster_width(g);
            if w + cw.max(1) > left && (max || w <= right) {
                let (s, e) = (row.start + i, row.start + i + g.len());
                span = Some((span.map(|x| x.0).unwrap_or(s), e));
            }
            w += cw;
        }
        span
    }

    /// 블록 글과 레지스터 폭: 줄마다 블록에 걸친 글 (`trim`이면 뒤 공백을 뺀다)
    fn block_text(&self, trim: bool) -> Option<(String, usize)> {
        let (r0, r1, left, right, max) = self.block_rect()?;
        let lines: Vec<&str> = (r0..=r1)
            .map(|r| {
                let t = self.block_span(r).map(|(s, e)| &self.text()[s..e]).unwrap_or("");
                if trim {
                    t.trim_end_matches([' ', '\t'])
                } else {
                    t
                }
            })
            .collect();
        let width = if max {
            (r0..=r1).map(|r| self.rows[r].deco + str_width(&self.text()[self.rows[r].start..self.rows[r].end])).max().unwrap_or(0).saturating_sub(left).max(1)
        } else {
            right - left + 1
        };
        Some((lines.join("\n"), width))
    }

    /// 고른 글 (블록이면 줄마다 블록 글. 찾기가 쓴다)
    pub fn visual_text(&self) -> Option<String> {
        if let Some((t, _)) = self.block_text(false) {
            return Some(t);
        }
        let (a, b, _) = self.visual_range()?;
        Some(self.text()[a..b.min(self.text().len())].to_string())
    }

    /// 블록 visual `O`: 같은 화면 줄의 다른 모서리로 (nvim v_swap_corners를 화면 줄로)
    pub fn visual_swap_corner(&mut self) {
        let Some((_, _, left, right, _)) = self.block_rect() else { return self.visual_swap() };
        let Some((a, _)) = self.buf.visual_anchor() else { return };
        let (ra, rc) = (self.row_of(a), self.row_of(self.cursor()));
        let old = self.cursor();
        let (mut anchor, mut cur, mut want) = (self.pos_in_row(ra, left), self.pos_in_row(rc, right), right);
        if cur == old {
            anchor = self.pos_in_row(ra, right);
            cur = self.pos_in_row(rc, left);
            want = left;
        }
        self.buf.reset_view(self.text().to_string(), cur, Some((anchor, VisualKind::Block)));
        self.want = Some(want);
    }

    // ---- 복사 (y) ----

    fn flash_on(&mut self, s: usize, e: usize) {
        if e > s {
            self.flash = Some((s, e, Instant::now()));
        }
    }

    /// `y` + 이동 (`yw`, `y$`, `yj`는 두 글 줄)
    pub fn yank_motion(&mut self, m: Motion, count: Option<usize>) -> Option<Register> {
        if let Some((s, e, _)) = edit::op_range(self.text(), self.cursor(), m, count, Operator::Yank, 0, 0) {
            self.flash_on(s, e);
        }
        self.want = None;
        self.buf.op_motion(Operator::Yank, m, count).0
    }

    /// `y` + `v`·`V` + 이동 (`yvj`, `s` 이름표: 이동의 끝 글자 넣기·빼기를 뒤집는다, `:h o_v`)
    pub fn yank_forced(&mut self, m: Motion, count: Option<usize>, linewise: bool) -> Option<Register> {
        if let Some((s, e, _)) = edit::op_range_forced(self.text(), self.cursor(), m, count, Operator::Yank, 0, 0, linewise) {
            self.flash_on(s, e);
        }
        self.want = None;
        self.buf.op_motion_forced(Operator::Yank, m, count, linewise).0
    }

    /// `y` + 텍스트 객체 (`yiw`)
    pub fn yank_textobj(&mut self, obj: TextObj, count: Option<usize>) -> Option<Register> {
        if let Some((s, e, _)) = edit::textobj(self.text(), self.cursor(), obj, count.unwrap_or(1)) {
            self.flash_on(s, e);
        }
        self.want = None;
        self.buf.op_textobj(Operator::Yank, obj, count).0
    }

    /// `yy`: 지금 글 줄부터 count줄 (감긴 문단은 통째로 한 줄)
    pub fn yank_lines(&mut self, count: Option<usize>) -> Option<Register> {
        let t = self.text();
        let a = edit::line_of(t, self.cursor());
        let b = (a + count.unwrap_or(1).max(1) - 1).min(edit::line_count(t) - 1);
        let (s, e, _) = edit::lines_range(t, a, b);
        self.flash_on(s, e);
        self.buf.op_lines(Operator::Yank, count).0
    }

    /// visual에서 `y`(`trim`이면 `zy`). 고르기는 끝나고 커서는 고른 범위 처음으로 (블록이면 왼쪽 위 모서리)
    pub fn yank_visual_trim(&mut self, trim: bool) -> Option<Register> {
        if let Some((text, width)) = self.block_text(trim) {
            let (r0, _, left, _, _) = self.block_rect()?;
            let p = self.pos_in_row(r0, left);
            self.buf.visual_stop();
            self.buf.set_cursor(p);
            self.want = None;
            return Some(Register { text, linewise: false, block: Some(width) });
        }
        self.yank_visual()
    }

    /// visual에서 `y`. 고르기는 끝나고 커서는 고른 범위 처음으로
    pub fn yank_visual(&mut self) -> Option<Register> {
        if self.block_rect().is_some() {
            return self.yank_visual_trim(false);
        }
        if let Some((s, e, _)) = self.buf.visual_range() {
            self.flash_on(s, e);
        }
        self.want = None;
        self.buf.op_visual(Operator::Yank, None).0
    }

    /// 블록 원문 복사(`block.yank`)를 칠한다
    pub fn flash_item(&mut self, i: usize) {
        if let Some((s, e)) = self.item_range(i) {
            self.flash_on(s, e);
        }
    }

    /// 칠하기가 끝나는 때 (그때 다시 그린다)
    pub fn flash_deadline(&self) -> Option<Instant> {
        self.flash.map(|(_, _, t)| t + FLASH)
    }

    pub fn clear_expired_flash(&mut self) {
        if self.flash.is_some_and(|(_, _, t)| t.elapsed() >= FLASH) {
            self.flash = None;
        }
    }

    /// 화면 줄 r에서 범위 `[a, b)`가 덮는 화면 열 `[from, to)`. 줄 끝(줄바꿈, 감긴 자리)까지 들면 빈칸 하나를 더한다 (vim과 같다)
    pub fn cols(&self, r: usize, a: usize, b: usize) -> Option<(usize, usize)> {
        let row = self.rows.get(r)?;
        let t = self.text();
        let w = |x: usize| row.deco + str_width(&t[row.start..x]);
        let (s, e) = (a.max(row.start), b.min(row.end));
        let mut range = (s < e).then(|| (w(s), w(e)));
        if b > row.end && a <= row.end {
            let c = w(row.end);
            range = Some((range.map(|x| x.0).unwrap_or(c), c + 1));
        }
        range
    }

    // ---- 다시 만들기 ----

    /// 위치 → (블록, 블록 안 위치)
    fn anchor(&self, p: usize) -> (usize, usize) {
        if self.item_start.is_empty() {
            return (0, p);
        }
        let i = self.item_of(p);
        (i, p - self.item_start[i])
    }

    /// (블록, 블록 안 위치) → 새 글의 위치 (블록이 줄었으면 그 블록 끝으로, 없어졌으면 글 끝으로)
    fn resolve(item_start: &[usize], text: &str, (i, off): (usize, usize)) -> usize {
        let mut p = match item_start.get(i) {
            None if item_start.is_empty() => off.min(text.len()),
            None => text.len(),
            Some(&s) => (s + off).min(item_start.get(i + 1).map(|n| n - 1).unwrap_or(text.len())),
        };
        while !text.is_char_boundary(p) {
            p -= 1;
        }
        p
    }

    /// 새로 그린 줄로 다시 만든다 (그릴 때마다). 커서·고르기·칠하기는 같은 글자에 남는다.
    /// 처음 만들 때는 맨 아래 줄로. `follow`면 커서가 맨 아래 화면 줄일 때 새 맨 아래 줄로 따라간다 (고르는 중이 아닐 때)
    pub fn rebuild(&mut self, b: BodyBuilder, follow: bool) {
        self.built = crate::tracked::fresh();
        let cur = self.cursor();
        let anchor = self.anchor(cur);
        let vis = self.buf.visual_anchor().map(|(a, k)| (self.anchor(a), k));
        let flash = self.flash.map(|(s, e, t)| (self.anchor(s), self.anchor(e), t));
        let on_last = !self.rows.is_empty() && self.row_of(cur) == self.last_row();
        let BodyBuilder { text, rows, item_start, links } = b;
        self.links = links;
        let mut p = Self::resolve(&item_start, &text, anchor);
        let mut goto_last = (follow && on_last && vis.is_none()) || self.rows.is_empty();
        if let Some(i) = self.pending_item.take() {
            match item_start.get(i) {
                Some(&s) => p = s,
                None => self.pending_item = Some(i),
            }
            goto_last = false;
        }
        let vis = vis.map(|(a, k)| (Self::resolve(&item_start, &text, a), k));
        self.flash = flash.map(|(s, e, t)| (Self::resolve(&item_start, &text, s), Self::resolve(&item_start, &text, e), t));
        p = edit::clamp_normal(&text, p);
        self.buf.reset_view(text, p, vis);
        self.rows = rows;
        self.item_start = item_start;
        // 맨 아래 줄이 바뀌었을 때만 따라간다 (열은 사용자가 정한 열, 없으면 줄 처음)
        let last = self.last_row();
        if goto_last && !self.rows.is_empty() && self.row_of(self.cursor()) != last {
            let p = self.pos_in_row(last, self.want.unwrap_or(0));
            self.buf.set_cursor(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 링크 칸(장식부터 센 화면 열)을 글 위치로: 넓은 글자, 블록 여백, 두 줄로 나뉜 링크는 버린 공백까지 하나로 (porchr#38 `gx`)
    #[test]
    fn links_become_text_ranges() {
        use crate::wrap::RowLink;
        let link = |start, end, n, url: &str| RowLink { start, end, n, url: url.into() };
        let mut b = BodyBuilder::default();
        // 인용 막대 2칸 + 블록 여백 2칸: "보기 " 뒤 "링크 글"이 링크 0, 줄 끝까지 이어지는 링크 1
        b.row("보기 링크 글 다음 긴", 4, None, 0);
        b.mark_links(&[link(2 + 5, 2 + 12, 0, "https://a.b"), link(2 + 13, 2 + 20, 1, "https://c.d")], 2);
        b.row("링크 끝 뒤", 4, Some(" "), 0);
        b.mark_links(&[link(2, 2 + 7, 1, "https://c.d")], 2);
        b.row("", 0, None, 0);
        b.row("새 블록 링크", 2, None, 1);
        b.mark_links(&[link(9, 13, 1, "https://e.f")], 2);
        let mut body = Body::default();
        body.rebuild(b, false);
        let t = body.text().to_string();
        let url_at = |needle: &str| body.link_at(t.find(needle).unwrap());
        assert_eq!(url_at("링크 글"), Some("https://a.b"));
        assert_eq!(url_at("글 다음"), Some("https://a.b"), "링크 끝 글자");
        assert_eq!(url_at(" 다음"), None, "링크 뒤 공백");
        assert_eq!(url_at("보기"), None);
        assert_eq!((url_at("다음"), url_at("긴"), url_at(" 링크 끝"), url_at("끝 뒤")), (Some("https://c.d"), Some("https://c.d"), Some("https://c.d"), Some("https://c.d")), "두 줄로 나뉜 링크는 버린 공백까지 하나");
        assert_eq!(url_at(" 뒤"), None);
        assert_eq!(body.link_at(t.rfind("링크").unwrap()), Some("https://e.f"), "다른 블록의 같은 번호는 잇지 않는다");
        assert_eq!(body.link_at(t.find("새 블록").unwrap()), None);
        // 같은 블록·같은 번호라도 주소가 다르면 잇지 않는다
        let mut b = BodyBuilder::default();
        b.row("가", 2, None, 0);
        b.mark_links(&[link(0, 2, 0, "https://a.b")], 2);
        b.row("나", 2, Some(" "), 0);
        b.mark_links(&[link(0, 2, 0, "https://c.d")], 2);
        let mut body = Body::default();
        body.rebuild(b, false);
        let t = body.text().to_string();
        assert_eq!((body.link_at(t.find('가').unwrap()), body.link_at(t.find('나').unwrap())), (Some("https://a.b"), Some("https://c.d")));
        assert_eq!(body.link_at(t.find(' ').unwrap()), None, "사이 공백은 어느 링크도 아니다");
    }

    /// 블록 둘: 첫 블록은 감긴 문단(두 화면 줄)과 짧은 줄, 둘째 블록은 한 줄
    fn sample() -> Body {
        let mut b = BodyBuilder::default();
        b.row("hello wide", 4, None, 0);
        b.row("world", 4, Some(" "), 0);
        b.row("둘째 줄", 4, None, 0);
        b.row("", 0, None, 0);
        b.row("── 턴 끝 ──", 2, None, 1);
        let mut body = Body::default();
        body.rebuild(b, false);
        assert_eq!(body.row_of(body.cursor()), 4, "처음에는 맨 아래 줄");
        body.buf.set_cursor(0);
        body
    }

    #[test]
    fn block_is_a_screen_rectangle_over_wrapped_rows() {
        // "hello wide world"는 두 화면 줄로 감겨 있다 (장식 4칸). 블록은 보이는 대로 화면 줄마다 자른다
        let mut b = sample();
        b.buf.set_cursor(2);
        b.visual_start(VisualKind::Block);
        b.motion(Motion::Down, None);
        b.motion(Motion::Down, None);
        assert_eq!(b.block_rect(), Some((0, 2, 6, 7, false)), "열은 장식을 넣은 화면 열 ('째'가 6~7칸)");
        let spans: Vec<Option<&str>> = (0..3).map(|r| b.block_span(r).map(|(s, e)| &b.text()[s..e])).collect();
        assert_eq!(spans, vec![Some("ll"), Some("rl"), Some("째")], "넓은 글자는 걸치면 든다");
        assert_eq!(b.visual_text().as_deref(), Some("ll\nrl\n째"));
        let r = b.yank_visual().unwrap();
        assert_eq!((r.text.as_str(), r.block), ("ll\nrl\n째", Some(2)));
        assert_eq!((b.visual(), b.cursor()), (None, 2), "고르기는 끝나고 커서는 왼쪽 위로");
        // `$`: 줄마다 끝까지, zy는 뒤 공백 없이
        b.visual_start(VisualKind::Block);
        b.motion(Motion::Down, None);
        b.motion(Motion::LineEnd, None);
        assert!(b.block_rect().is_some_and(|r| r.4));
        assert_eq!(b.yank_visual_trim(true).map(|r| r.text), Some("llo wide\nrld".into()));
    }

    #[test]
    fn text_joins_wrapped_rows_and_rows_map_back() {
        let b = sample();
        assert_eq!(b.text(), "hello wide world\n둘째 줄\n\n── 턴 끝 ──");
        assert_eq!(b.rows.len(), 5);
        assert_eq!((b.row_of(11), b.col_of(11)), (1, 4), "감긴 줄의 첫 글자는 둘째 화면 줄의 장식 다음");
        assert_eq!(b.item_of(b.text().find("──").unwrap()), 1);
        assert_eq!(b.item_range(0), Some((0, b.text().find("\n\n").unwrap())));
    }

    #[test]
    fn j_k_move_screen_rows_keeping_the_column() {
        let mut b = sample();
        b.motion(Motion::WordNext, None);
        assert_eq!(b.cursor(), 6, "w");
        b.motion(Motion::Down, None);
        assert_eq!((b.row_of(b.cursor()), &b.text()[b.cursor()..b.cursor() + 1]), (1, "d"), "j는 감긴 다음 화면 줄로 (짧으면 끝 글자)");
        b.motion(Motion::Down, None);
        assert_eq!(b.row_of(b.cursor()), 2);
        assert!(b.text()[b.cursor()..].starts_with('줄'), "화면 열 10을 지킨다: 한글은 2칸이라 열 9~10의 '줄'");
        b.motion(Motion::LastLine, None);
        assert_eq!(b.row_of(b.cursor()), 4, "G는 맨 아래 화면 줄");
        b.motion(Motion::FirstLine, None);
        assert_eq!(b.row_of(b.cursor()), 0);
        b.motion(Motion::LineEnd, None);
        assert_eq!(&b.text()[b.cursor()..], "d\n둘째 줄\n\n── 턴 끝 ──", "$는 글 줄 끝 (감긴 문단의 끝)");
    }

    #[test]
    fn screen_row_motions_and_finds_use_the_body_rows() {
        let mut b = sample();
        b.motion(Motion::ScreenLineEnd, None);
        assert_eq!(&b.text()[b.cursor()..b.cursor() + 1], "e", "g$는 화면 줄 끝 (감긴 문단의 첫 화면 줄: hello wide)");
        b.motion(Motion::ScreenDown, None);
        assert_eq!(b.row_of(b.cursor()), 1, "gj는 j와 같다");
        b.motion(Motion::ScreenLineStart, None);
        assert_eq!(&b.text()[b.cursor()..b.cursor() + 5], "world");
        b.motion(Motion::FirstLine, None);
        b.motion(Motion::Find(edit::Find { ch: 'w', forward: true, till: false, skip: false, fold: false, motion_forward: true, wrap: false }), Some(2));
        assert_eq!(&b.text()[b.cursor()..b.cursor() + 5], "world", "2fw: 둘째 w (감긴 줄을 이은 글에서 찾는다)");
        let r = b.yank_motion(Motion::Find(edit::Find { ch: 'l', forward: false, till: true, skip: false, fold: false, motion_forward: false, wrap: false }), None).unwrap();
        assert_eq!(r.text, "o wide ", "yTl: 앞의 l(hello) 바로 뒤까지");
    }

    #[test]
    fn yank_copies_joined_text_and_flashes() {
        let mut b = sample();
        let r = b.yank_lines(None).unwrap();
        assert_eq!((r.text.as_str(), r.linewise), ("hello wide world\n", true), "yy는 감긴 문단을 한 줄로");
        assert!(b.flash.is_some());
        b.motion(Motion::Down, None);
        b.motion(Motion::Down, None);
        let r = b.yank_motion(Motion::WordEnd, None).unwrap();
        assert_eq!(r.text, "둘째");
        b.visual_start(VisualKind::Line);
        b.motion(Motion::Up, None);
        let r = b.yank_visual().unwrap();
        assert_eq!(r.text, "hello wide world\n둘째 줄\n");
        assert_eq!((b.visual(), edit::line_of(b.text(), b.cursor())), (None, 0), "고르기는 끝나고 커서는 고른 첫 줄로");
    }

    #[test]
    fn anchor_survives_rewrap_and_growth_and_follows_at_bottom() {
        let mut b = sample();
        let world = b.text().find("world").unwrap();
        b.buf.set_cursor(world);
        // 폭이 넓어져 감긴 줄이 하나로, 앞 블록이 길어진 것과 상관없이 같은 글자
        let mut nb = BodyBuilder::default();
        nb.row("hello wide world", 4, None, 0);
        nb.row("둘째 줄", 4, None, 0);
        nb.row("", 0, None, 0);
        nb.row("── 턴 끝 ──", 2, None, 1);
        b.rebuild(nb, true);
        assert_eq!(&b.text()[b.cursor()..b.cursor() + 5], "world");
        // 맨 아래 줄에 있으면 새 줄을 따라간다
        b.motion(Motion::LastLine, None);
        let mut nb = BodyBuilder::default();
        nb.row("hello wide world", 4, None, 0);
        nb.row("", 0, None, 0);
        nb.row("── 턴 끝 ──", 2, None, 1);
        nb.row("", 0, None, 1);
        nb.row("› 새 질문", 4, None, 2);
        b.rebuild(nb, true);
        assert_eq!(b.row_of(b.cursor()), 4, "맨 아래를 따라간다");
        b.motion(Motion::Up, None);
        let mut nb = BodyBuilder::default();
        nb.row("hello wide world", 4, None, 0);
        nb.row("", 0, None, 0);
        nb.row("── 턴 끝 ──", 2, None, 1);
        nb.row("", 0, None, 1);
        nb.row("› 새 질문", 4, None, 2);
        nb.row("답", 4, None, 3);
        b.rebuild(nb, true);
        assert_eq!(b.row_of(b.cursor()), 3, "맨 아래가 아니면 그대로");
    }

    /// 그림 상자 밑에 더한 줄(커서가 서지 않는 줄): `j` `k`는 건너가고 (전에는 `k`가 더한 줄에 걸렸다), 화면 줄로 가는 이동은
    /// 가던 쪽의 설 수 있는 줄로, 맨 아래 따라가기는 그 위 줄을 맨 아래로 본다
    #[test]
    fn pad_rows_hold_no_cursor() {
        let build = |answer: &str| {
            let mut b = BodyBuilder::default();
            b.row("질문", 2, None, 0); // 0
            b.row("", 2, None, 0); // 1 블록 사이
            b.pad_row(0); // 2
            b.pad_row(0); // 3
            b.row(answer, 2, None, 1); // 4
            b.pad_row(1); // 5 대화 끝
            b
        };
        let mut body = Body::default();
        body.rebuild(build("답"), true);
        let row = |b: &Body| b.row_of(b.cursor());
        assert_eq!((body.last_row(), row(&body)), (4, 4), "처음에는 설 수 있는 맨 아래 줄");
        body.motion(Motion::Up, None);
        assert_eq!(row(&body), 1, "k는 더한 줄을 건너 블록 사이 빈 줄로");
        body.motion(Motion::Up, None);
        assert_eq!(row(&body), 0);
        body.motion(Motion::Down, Some(2));
        assert_eq!(row(&body), 4, "2j: 블록 사이 빈 줄, 답 (더한 줄은 세지 않는다)");
        body.motion(Motion::Down, None);
        assert_eq!(row(&body), 4, "끝의 더한 줄로 가지 않는다");
        body.goto_row(3, false);
        assert_eq!(row(&body), 1, "위로 가다 더한 줄이면 그 위");
        body.goto_row(2, false);
        assert_eq!(row(&body), 4, "아래로 가다 더한 줄이면 그 아래");
        body.goto_row(5, false);
        assert_eq!(row(&body), 4, "끝의 더한 줄이면 위");
        // 맨 아래(4)에 있으면 새 글을 따라간다
        body.rebuild(build("답 더 긴 글"), true);
        assert_eq!(row(&body), 4);
        let mut b = build("답");
        b.row("", 2, None, 1);
        b.row("다음", 2, None, 2);
        body.rebuild(b, true);
        assert_eq!(row(&body), 7, "새 맨 아래 줄로 따라간다");
    }

    /// 블록이 가운데에서 빠지면 (되감은 턴, porchr#27) 빠진 자리 뒤의 커서는 그 블록의 새 번호로, 맨 아래 줄이면 그대로 따라간다
    #[test]
    fn cursor_follows_its_block_when_blocks_before_it_go() {
        let three = |gone_mid: bool| {
            let mut b = BodyBuilder::default();
            b.row("앞 블록", 2, None, 0);
            if !gone_mid {
                b.row("빠질 블록", 2, None, 1);
            }
            let k = if gone_mid { 1 } else { 2 };
            b.row("남을 블록", 2, None, k);
            b.row("마지막 블록", 2, None, k + 1);
            b
        };
        let mut body = Body::default();
        body.rebuild(three(false), false);
        body.goto_item(2);
        body.items_cut(&[1]);
        assert_eq!(body.pending_item, Some(1), "남을 블록의 새 번호");
        body.rebuild(three(true), false);
        assert_eq!(body.item_of(body.cursor()), 1, "다시 만들어도 같은 블록 (남을 블록)");
        assert!(body.text()[body.cursor()..].starts_with("남을 블록"));
        // 맨 아래 줄이면 그대로 따라간다
        let mut body = Body::default();
        body.rebuild(three(false), false);
        body.items_cut(&[1]);
        assert_eq!(body.pending_item, None);
        body.rebuild(three(true), true);
        assert_eq!(body.row_of(body.cursor()) + 1, body.rows.len(), "맨 아래 줄");
    }

    #[test]
    fn blocks_and_entering() {
        // `{` `}`는 state.rs가 고른다 (접힌 작업 과정은 한 줄, 숨긴 작업 과정은 없는 블록으로 센다, porchr#62): 여기는 블록 처음으로 가기만
        let mut b = sample();
        b.goto_item(1);
        assert_eq!(b.cursor(), b.text().find("──").unwrap());
        // 화면 2줄: 맨 아래 2줄만 보이던 화면에 커서(첫 줄)가 없으니 맨 아래 줄로
        b.enter(2, 0);
        assert_eq!(b.row_of(b.cursor()), 4);
        b.goto_item(7);
        assert_eq!(b.pending_item, Some(7), "아직 없는 블록은 다음에");
    }

    #[test]
    fn selection_columns_include_the_line_end_cell() {
        let mut b = sample();
        b.visual_start(VisualKind::Char);
        b.motion(Motion::Down, None);
        let (s, e, _) = b.visual_range().unwrap();
        assert_eq!(b.cols(0, s, e), Some((4, 15)), "첫 화면 줄 끝까지 + 감긴 자리 빈칸 하나");
        assert_eq!(b.cols(1, s, e), Some((4, 5)));
        assert_eq!(b.cols(4, s, e), None);
    }
}
