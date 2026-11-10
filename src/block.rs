//! 블록 visual (`Ctrl+v`, 로드맵 T-2c). nvim 0.11 ops.c의 블록 연산을 옮겼다.
//!
//! Portions translated, with changes, from Neovim 0.11 `src/nvim/ops.c` (code inherited from Vim:
//! Vim license; Neovim's changes: Apache-2.0). See THIRD-PARTY-NOTICES.md.
//!
//! - 블록은 글 줄 `l0..=l1`과 화면 열 `start..=end`다 (nvim `oap->start_vcol` `end_vcol`). `$`로 고르면 줄마다 줄 끝까지(`max`)
//! - 줄마다 `prep`(nvim `block_prep`)이 블록에 든 글과, 블록 가장자리에 반쯤 걸친 글자(탭·넓은 글자)를 공백 몇 칸으로 셀지 알려 준다.
//!   연산(지우기 `op_delete`, 복사 `block_yank`, `r` `op_replace`, 대소문자 `op_tilde`, 들여쓰기 `shift_block`, `I` `A` `block_insert`,
//!   `c`의 줄마다 넣기 `op_change`, 붙이기 `do_put`)은 그것으로 줄을 고친다
//! - 열은 화면 열이다: 탭은 다음 tabstop(8)까지, 넓은 글자는 2칸 (nvim과 같다). 줄 글은 줄바꿈이 없는 글이다

use crate::edit::{self, Operator, Register};
use unicode_segmentation::UnicodeSegmentation;

/// 블록: 글 줄 `l0..=l1`, 화면 열 `start..=end`. `max`면 줄마다 줄 끝까지 (`$`, `end`는 가장 긴 줄의 폭)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub l0: usize,
    pub l1: usize,
    pub start: usize,
    pub end: usize,
    pub max: bool,
}

impl Block {
    /// 레지스터에 적는 폭 (nvim `y_width + 1`, `getregtype()`의 숫자)
    pub fn reg_width(&self) -> usize {
        let mut w = self.end - self.start;
        if self.max && w > 0 {
            w -= 1;
        }
        w + 1
    }
}

/// `prep`이 무엇을 위해 보는가 (nvim `oap->op_type`에서 `block_prep`이 가르는 것만)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Insert,
    Append,
    Replace,
    LShift,
    Other,
}

/// 줄 하나에서 블록이 덮는 것 (nvim `struct block_def`). 바이트는 줄 안의 자리
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Def {
    /// 블록 글의 처음 바이트와 길이
    pub textcol: usize,
    pub textlen: usize,
    /// 앞·뒤 가장자리에 반쯤 걸친 글자 대신 둘 공백 수
    pub startspaces: usize,
    pub endspaces: usize,
    /// 줄이 블록 끝(또는 처음)에 닿지 않는다
    pub is_short: bool,
    /// 블록 전체가 글자 하나 안이다
    pub is_one_char: bool,
    pub start_vcol: usize,
    pub end_vcol: usize,
    pub start_char_vcols: usize,
    pub end_char_vcols: usize,
    /// 블록 바로 앞의 공백 폭과 글자 수 (들여쓰기 `>`)
    pub pre_whitesp: usize,
    pub pre_whitesp_c: usize,
}

pub use crate::edit::width_at;

fn is_white(g: &str) -> bool {
    g == " " || g == "\t"
}

/// 줄 폭
pub fn line_width(line: &str) -> usize {
    line.graphemes(true).fold(0, |v, g| v + width_at(v, g))
}

/// 줄 안 p(바이트)에 있는 글자의 화면 열 처음·끝 (nvim `getvvcol`). 줄 끝(줄바꿈 자리)이면 둘 다 줄 폭
pub fn vcols(line: &str, p: usize) -> (usize, usize) {
    let mut v = 0;
    for (i, g) in line.grapheme_indices(true) {
        let w = width_at(v, g);
        if i >= p {
            return (v, v + w.max(1) - 1);
        }
        v += w;
    }
    (v, v)
}

/// 줄 안에서 화면 열 vc를 덮는 글자 (nvim `coladvance`). 줄이 짧으면 `one_more`(visual)면 줄 끝, 아니면 끝 글자
pub fn coladvance(line: &str, vc: usize, one_more: bool) -> usize {
    let mut v = 0;
    let mut last = 0;
    for (i, g) in line.grapheme_indices(true) {
        let w = width_at(v, g);
        if vc < v + w {
            return i;
        }
        v += w;
        last = i;
    }
    if one_more || line.is_empty() {
        line.len()
    } else {
        last
    }
}

/// 화면 열 vc에서 시작하는 글자의 자리 (nvim `getvpos`가 OK인 때): 글자가 거기서 시작하거나 줄 끝이 거기일 때만
pub fn pos_at_vcol(line: &str, vc: usize) -> Option<usize> {
    let mut v = 0;
    for (i, g) in line.grapheme_indices(true) {
        if v == vc {
            return Some(i);
        }
        if v > vc {
            return None;
        }
        v += width_at(v, g);
    }
    (v == vc).then_some(line.len())
}

fn nth_line(t: &str, l: usize) -> &str {
    let ls = edit::nth_line_start(t, l);
    &t[ls..edit::line_end(t, ls)]
}

/// 두 모서리(글 안 바이트)로 블록을 잡는다 (nvim `get_op_vcol`). `max`면 끝 열은 고른 줄 중 가장 긴 줄의 폭
pub fn block_of(t: &str, a: usize, c: usize, max: bool) -> Block {
    let corner = |p: usize| {
        let ls = edit::line_start(t, p);
        vcols(&t[ls..edit::line_end(t, ls)], p - ls)
    };
    let (la, lc) = (edit::line_of(t, a), edit::line_of(t, c));
    let ((sa, ea), (sc, ec)) = (corner(a), corner(c));
    let (l0, l1) = (la.min(lc), la.max(lc));
    let end = if max { (l0..=l1).map(|l| line_width(nth_line(t, l))).max().unwrap_or(0) } else { ea.max(ec) };
    Block { l0, l1, start: sa.min(sc), end, max }
}

/// 줄 하나에서 블록이 덮는 것 (nvim `block_prep`). `is_del`이면 반쯤 걸친 글자는 블록 글에 넣고 밖의 부분을 공백 수로,
/// 아니면 블록 안의 부분을 공백 수로 센다
pub fn prep(line: &str, b: &Block, op: Op, is_del: bool) -> Def {
    let gs: Vec<(usize, &str)> = line.grapheme_indices(true).collect();
    let at = |k: usize| gs.get(k).map(|x| x.0).unwrap_or(line.len());
    let mut d = Def::default();
    let (mut vcol, mut k, mut incr, mut prev_pstart) = (0, 0, 0, 0);
    while vcol < b.start && k < gs.len() {
        incr = width_at(vcol, gs[k].1);
        vcol += incr;
        if is_white(gs[k].1) {
            d.pre_whitesp += incr;
            d.pre_whitesp_c += 1;
        } else {
            d.pre_whitesp = 0;
            d.pre_whitesp_c = 0;
        }
        prev_pstart = gs[k].0;
        k += 1;
    }
    d.start_vcol = vcol;
    let mut pstart = at(k);
    d.start_char_vcols = incr;
    if d.start_vcol < b.start {
        // 줄이 블록 처음에 닿지 않는다
        d.end_vcol = d.start_vcol;
        d.is_short = true;
        if !is_del || op == Op::Append {
            d.endspaces = b.end - b.start + 1;
        }
    } else {
        d.startspaces = d.start_vcol - b.start;
        if is_del && d.startspaces > 0 {
            d.startspaces = d.start_char_vcols.saturating_sub(d.startspaces);
        }
        let mut pend = pstart;
        d.end_vcol = d.start_vcol;
        if d.end_vcol > b.end {
            // 블록 전체가 글자 하나 안
            d.is_one_char = true;
            match op {
                Op::Insert => d.endspaces = d.start_char_vcols.saturating_sub(d.startspaces),
                Op::Append => {
                    d.startspaces += b.end - b.start + 1;
                    d.endspaces = d.start_char_vcols.saturating_sub(d.startspaces);
                }
                _ => {
                    d.startspaces = b.end - b.start + 1;
                    if is_del && op != Op::LShift {
                        d.startspaces = d.start_char_vcols.saturating_sub(d.start_vcol - b.start);
                        d.endspaces = d.end_vcol - b.end - 1;
                    }
                }
            }
        } else {
            let (mut j, mut v, mut prev_pend) = (k, d.end_vcol, pend);
            while v <= b.end && j < gs.len() {
                prev_pend = gs[j].0;
                incr = width_at(v, gs[j].1);
                v += incr;
                j += 1;
            }
            d.end_vcol = v;
            pend = at(j);
            if d.end_vcol <= b.end && (!is_del || op == Op::Append || op == Op::Replace) {
                // 줄이 블록 끝에 닿지 않는다
                d.is_short = true;
                if op == Op::Append {
                    d.endspaces = b.end - d.end_vcol + 1;
                }
            } else if d.end_vcol > b.end {
                d.endspaces = d.end_vcol - b.end - 1;
                if !is_del && d.endspaces > 0 {
                    d.endspaces = incr - d.endspaces;
                    if pend != pstart {
                        pend = prev_pend;
                    }
                }
            }
        }
        d.end_char_vcols = incr;
        if is_del && d.startspaces > 0 {
            pstart = prev_pstart;
        }
        d.textlen = pend - pstart;
    }
    d.textcol = pstart;
    d
}

/// 블록을 복사한다 (nvim `block_yank`). `trim`이면 줄마다 뒤 공백을 뺀다 (`zy`)
pub fn yank(lines: &[&str], b: &Block, trim: bool) -> Register {
    let out: Vec<String> = (b.l0..=b.l1)
        .map(|l| {
            let line = lines[l];
            let d = prep(line, b, Op::Other, false);
            let text = &line[d.textcol..d.textcol + d.textlen];
            if trim {
                format!("{}{}", " ".repeat(d.startspaces), text.trim_end_matches([' ', '\t']))
            } else {
                format!("{}{}{}", " ".repeat(d.startspaces), text, " ".repeat(d.endspaces))
            }
        })
        .collect();
    Register { text: out.join("\n"), linewise: false, block: Some(b.reg_width()) }
}

/// 블록을 지운다 (nvim `op_delete`의 블록). 반쯤 걸친 글자의 밖 부분은 공백으로 남는다. 첫 줄에서 지웠으면 그 줄의 커서 자리
pub fn delete(lines: &mut [String], b: &Block) -> Option<usize> {
    let mut cur = None;
    for (l, line) in lines.iter_mut().enumerate().take(b.l1 + 1).skip(b.l0) {
        let d = prep(line, b, Op::Other, true);
        if d.textlen == 0 {
            continue;
        }
        if l == b.l0 {
            cur = Some(d.textcol + d.startspaces);
        }
        *line = format!("{}{}{}", &line[..d.textcol], " ".repeat(d.startspaces + d.endspaces), &line[d.textcol + d.textlen..]);
    }
    cur
}

/// `r`: 블록의 글자를 c로 (nvim `op_replace`의 블록). 넓은 글자는 칸의 반만큼, `\n`이면 줄을 나눈다
pub fn replace(lines: &mut Vec<String>, b: &Block, c: char) {
    let cw = crate::wrap::char_width(c);
    let mut l = b.l0;
    let mut last = b.l1;
    while l <= last {
        let line = lines[l].clone();
        let mut d = prep(&line, b, Op::Replace, true);
        if d.textlen == 0 {
            l += 1;
            continue;
        }
        let mut numc = b.end - b.start + 1;
        if d.is_short {
            numc = numc.saturating_sub(b.end - d.end_vcol + 1);
        }
        if cw > 1 {
            if numc & 1 == 1 && !d.is_short {
                d.endspaces += 1;
            }
            numc /= 2;
        }
        let head = format!("{}{}", &line[..d.textcol], " ".repeat(d.startspaces));
        let rest = &line[d.textcol + d.textlen..];
        if c == '\n' {
            lines[l] = head;
            lines.insert(l + 1, rest.to_string());
            last += 1;
            l += 2;
            continue;
        }
        let mut new = head + &c.to_string().repeat(numc);
        if !d.is_short {
            new += &" ".repeat(d.endspaces);
            new += rest;
        }
        lines[l] = new;
        l += 1;
    }
}

/// `~` `u` `U` `g?`: 블록 글의 대소문자 (nvim `op_tilde`의 블록). 바꿨으면 true
pub fn tilde(lines: &mut [String], b: &Block, op: Operator) -> bool {
    let mut changed = false;
    for line in lines.iter_mut().take(b.l1 + 1).skip(b.l0) {
        let d = prep(line, b, Op::Other, false);
        let s = &line[d.textcol..d.textcol + d.textlen];
        let new = edit::map_case(s, op);
        if new != s {
            changed = true;
            *line = format!("{}{}{}", &line[..d.textcol], new, &line[d.textcol + d.textlen..]);
        }
    }
    changed
}

/// `>` `<`: 블록 왼쪽 가장자리에서 total칸 들이거나 내어 쓴다 (nvim `shift_block`, expandtab). 빈 줄·짧은 줄은 그대로
pub fn shift(lines: &mut [String], b: &Block, left: bool, total: usize) {
    for line in lines.iter_mut().take(b.l1 + 1).skip(b.l0) {
        if line.is_empty() {
            continue;
        }
        if let Some(new) = shift_line(line, b, left, total) {
            *line = new;
        }
    }
}

fn shift_line(line: &str, b: &Block, left: bool, total: usize) -> Option<String> {
    let d = prep(line, b, if left { Op::LShift } else { Op::Other }, true);
    if d.is_short {
        return None;
    }
    let g_at = |p: usize| line.get(p..).and_then(|s| s.graphemes(true).next());
    if !left {
        let mut total = total + d.pre_whitesp;
        let mut textstart = d.textcol;
        let mut startspaces = d.startspaces;
        if startspaces > 0 {
            match g_at(textstart) {
                Some(g) if g.len() == 1 => textstart += 1,
                _ => startspaces = 0,
            }
        }
        let mut vcol = d.start_vcol;
        while let Some(g) = g_at(textstart).filter(|g| is_white(g)) {
            let w = width_at(vcol, g);
            total += w;
            vcol += w;
            textstart += g.len();
        }
        let col_pre = d.pre_whitesp_c - usize::from(startspaces != 0);
        let textcol = d.textcol - col_pre;
        return Some(format!("{}{}{}", &line[..textcol], " ".repeat(total), &line[textstart..]));
    }
    let mut non_white = d.textcol;
    if d.startspaces > 0 {
        non_white += g_at(non_white).map(str::len).unwrap_or(0);
    }
    let mut non_white_col = d.start_vcol;
    while let Some(g) = g_at(non_white).filter(|g| is_white(g)) {
        non_white_col += width_at(non_white_col, g);
        non_white += g.len();
    }
    let block_space = non_white_col - b.start;
    let dest = non_white_col - block_space.min(total);
    let mut vce = d.textcol;
    let mut vcw = d.start_vcol;
    if d.startspaces > 0 {
        vcw -= d.start_char_vcols;
    }
    while vcw < dest {
        let Some(g) = g_at(vce) else { break };
        let w = width_at(vcw, g);
        if vcw + w > dest {
            break;
        }
        vcw += w;
        vce += g.len();
    }
    let fill = dest - vcw;
    Some(format!("{}{}{}", &line[..vce], " ".repeat(fill), &line[non_white..]))
}

/// `I` `A`: 첫 줄에 친 글 s를 아래 줄들의 블록 앞·뒤에 넣는다 (nvim `block_insert`). `I`는 블록 처음에 닿지 않는 줄을 건너뛰고,
/// `A`는 짧은 줄을 블록 끝까지 공백으로 채운 뒤 넣는다 (`$`면 줄 끝에 바로)
pub fn insert_rest(lines: &mut [String], b: &Block, s: &str, insert: bool) {
    for line in lines.iter_mut().take(b.l1 + 1).skip(b.l0 + 1) {
        let d = prep(line, b, if insert { Op::Insert } else { Op::Append }, true);
        if d.is_short && insert {
            continue;
        }
        let (ts_val, spaces, mut offset);
        if insert {
            ts_val = d.start_char_vcols;
            spaces = d.startspaces;
            offset = d.textcol;
        } else {
            ts_val = d.end_char_vcols;
            if !d.is_short {
                spaces = if d.endspaces > 0 { ts_val.saturating_sub(d.endspaces) } else { 0 };
                offset = d.textcol + d.textlen - usize::from(spaces != 0);
            } else {
                spaces = if b.max { 0 } else { b.end + 1 - d.end_vcol };
                offset = d.textcol + d.textlen;
            }
        }
        if spaces > 0 {
            // 글자 가운데에서 자르지 않게 (nvim utf_head_off)
            offset = edit::snap(line, offset);
        }
        let mut new = format!("{}{}{}", &line[..offset], " ".repeat(spaces), s);
        let mut rest = offset;
        if spaces > 0 && !d.is_short && line[offset..].starts_with('\t') {
            // 탭을 가른다: 남는 칸은 공백으로
            new += &" ".repeat(ts_val - spaces);
            rest += 1;
        }
        new += &line[rest..];
        *line = new;
    }
}

/// `c`: 첫 줄에 친 글 s를 아래 줄들의 블록 자리에 넣는다 (nvim `op_change`의 블록. 지운 뒤의 줄, 블록 처음에 닿지 않는 줄은 건너뛴다)
pub fn change_rest(lines: &mut [String], b: &Block, s: &str) {
    for line in lines.iter_mut().take(b.l1 + 1).skip(b.l0 + 1) {
        let d = prep(line, b, Op::Other, true);
        if !d.is_short {
            line.insert_str(d.textcol, s);
        }
    }
}

/// 블록 레지스터를 붙인 결과: 커서(줄, 바이트), `'[`·`']`(줄, 바이트)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Put {
    pub cursor: (usize, usize),
    pub start: (usize, usize),
    pub end: (usize, usize),
}

/// 블록 레지스터를 (cl, cc)에 붙인다 (nvim `do_put`의 블록). `after`면 커서 글자 뒤, `inner`면 줄마다 뒤를 공백으로 채우지 않는다 (`zp`),
/// `cursend`면 커서는 붙인 것 뒤로 (`gp`). 글이 모자라면 줄을 더한다
#[allow(clippy::too_many_arguments)]
pub fn put(lines: &mut Vec<String>, cl: usize, cc: usize, reg: &[&str], width: usize, after: bool, count: usize, inner: bool, cursend: bool) -> Put {
    let count = count.max(1);
    let first = &lines[cl];
    let mut cur_col = cc.min(first.len());
    let col = if after && cur_col < first.len() {
        let (_, e) = vcols(first, cur_col);
        cur_col = edit::next(first, cur_col);
        e + 1
    } else {
        vcols(first, cur_col).0
    };
    let mut end = (cl, 0);
    for (i, y) in reg.iter().enumerate() {
        let l = cl + i;
        if l >= lines.len() {
            lines.push(String::new());
        }
        let old = lines[l].clone();
        let gs: Vec<(usize, &str)> = old.grapheme_indices(true).collect();
        let (mut vcol, mut k, mut incr) = (0, 0, 0);
        while vcol < col && k < gs.len() {
            incr = width_at(vcol, gs[k].1);
            vcol += incr;
            k += 1;
        }
        let mut textcol = gs.get(k).map(|x| x.0).unwrap_or(old.len());
        let shortline = vcol < col || (vcol == col && textcol == old.len());
        let (mut startspaces, mut endspaces, mut delcount) = (0, 0, 0);
        if vcol < col {
            startspaces = col - vcol;
        } else if vcol > col {
            // 블록 자리가 글자 가운데: 탭이면 둘로 가르고, 다른 글자는 블록 뒤로 밀린다
            endspaces = vcol - col;
            startspaces = incr - endspaces;
            textcol = gs[k - 1].0;
            if gs[k - 1].1 == "\t" {
                delcount = 1;
            } else {
                endspaces = 0;
            }
        }
        let spaces = if inner { 0 } else { width.saturating_sub(y.graphemes(true).map(|g| width_at(0, g)).sum()) };
        let mut new = format!("{}{}", &old[..textcol], " ".repeat(startspaces));
        let mut totlen = startspaces + endspaces;
        for j in 0..count {
            new += y;
            totlen += y.len();
            if (j + 1 < count || !shortline) && spaces > 0 {
                new += &" ".repeat(spaces);
                totlen += spaces;
            }
        }
        new += &" ".repeat(endspaces);
        new += &old[textcol + delcount..];
        lines[l] = new;
        if i == 0 {
            cur_col += startspaces;
        }
        end = (l, (textcol + totlen).saturating_sub(1));
    }
    let start = (cl, cur_col);
    let cursor = if cursend {
        let (l, c) = end;
        (l, (c + 1).min(lines[l].len()))
    } else {
        (cl, cur_col)
    };
    Put { cursor, start, end }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(l0: usize, l1: usize, start: usize, end: usize) -> Block {
        Block { l0, l1, start, end, max: false }
    }

    fn owned(t: &str) -> Vec<String> {
        t.split('\n').map(String::from).collect()
    }

    #[test]
    fn columns_count_tabs_and_wide_chars() {
        assert_eq!(vcols("a\tb", 1), (1, 7), "탭은 다음 tabstop까지");
        assert_eq!(vcols("가나", 3), (2, 3), "넓은 글자는 2칸");
        assert_eq!(vcols("ab", 2), (2, 2), "줄 끝은 줄 폭");
        assert_eq!((coladvance("가나", 3, false), coladvance("ab", 5, false), coladvance("ab", 5, true)), (3, 1, 2));
        assert_eq!((pos_at_vcol("가나", 2), pos_at_vcol("가나", 1), pos_at_vcol("가나", 4)), (Some(3), None, Some(6)));
        let t = "abcd\nef\nijkl";
        assert_eq!(block_of(t, 1, 11, false), b(0, 2, 1, 3));
        assert_eq!(block_of(t, 1, 6, true).end, 4, "`$`: 가장 긴 줄의 폭");
    }

    #[test]
    fn prep_marks_cut_wide_chars_and_short_lines() {
        // 블록 열 1~2: '가'(0~1)의 뒤 반과 '나'(2~3)의 앞 반
        let d = prep("가나다", &b(0, 0, 1, 2), Op::Other, false);
        assert_eq!((d.textcol, d.textlen, d.startspaces, d.endspaces), (3, 0, 1, 1), "복사: 걸친 반쪽은 공백 하나씩");
        let d = prep("가나다", &b(0, 0, 1, 2), Op::Other, true);
        assert_eq!((d.textcol, d.textlen, d.startspaces, d.endspaces), (0, 6, 1, 1), "지우기: 걸친 글자는 지우고 밖 반쪽은 공백");
        let d = prep("ab", &b(0, 0, 4, 5), Op::Other, false);
        assert!(d.is_short);
        assert_eq!(d.endspaces, 2, "짧은 줄의 복사는 블록 폭만큼 공백");
    }

    #[test]
    fn delete_yank_replace_and_put() {
        let mut ls = owned("abcd\ne\nijkl");
        let blk = b(0, 2, 2, 2);
        let refs: Vec<&str> = ls.iter().map(String::as_str).collect();
        assert_eq!(yank(&refs, &blk, false).text, "c\n \nk");
        assert_eq!(delete(&mut ls, &blk), Some(2));
        assert_eq!(ls, ["abd", "e", "ijl"]);
        let mut ls = owned("abcd\nef\nijkl");
        replace(&mut ls, &b(0, 2, 1, 2), 'X');
        assert_eq!(ls, ["aXXd", "eX", "iXXl"]);
        let mut ls = owned("abcd\nefgh");
        let p = put(&mut ls, 1, 2, &["cd", "gh"], 2, true, 1, false, false);
        assert_eq!(ls, ["abcd", "efgcdh", "   gh"]);
        assert_eq!(p.cursor, (1, 3));
    }
}
