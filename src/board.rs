//! 맥락 보드의 데이터 쪽 (ADR-0020·0021). 보드 창(칸·항목·커서·접기·더하기/고치기 창)은 화면 플러그인이 그린다 (로드맵 UP-4,
//! porchr-code의 board 플러그인). 엔진에 남은 것: 보드의 칸 차례(`porchr.board_sections()`·`porchr.fetch("board")`·지우기 확인 창이 쓴다),
//! 대화 창의 지금 블록을 보드에 더할 때 미리 채우는 글(`porchr.transcript.current_block()`).

use porchr_proto::{Board, BoardSection, SectionSource};

/// 대화 창에서 블록을 더할 때 미리 채우는 글의 길이 (글자)
pub const BLOCK_TEXT_MAX: usize = 200;
/// visual로 고른 글을 더할 때 미리 채우는 글의 길이 (글자)
pub const SELECTION_TEXT_MAX: usize = 1000;

/// 보드의 칸들 (기본 넷 → 설정 칸 → 세션 칸, ADR-0021). 옛 코어면 기본 넷. 칸이 없는 항목이 있으면 그 칸을 뒤에 더한다
pub fn sections(board: &Board) -> Vec<BoardSection> {
    let mut secs = board.sections();
    for it in &board.items {
        if !secs.iter().any(|s| s.kind == it.kind) {
            secs.push(BoardSection { title: it.kind.title(porchr_client::lang::current()).to_string(), kind: it.kind.clone(), desc: None, source: SectionSource::Session });
        }
    }
    secs
}

/// 미리 채울 글: 줄바꿈과 겹친 빈칸을 빈칸 하나로, 앞뒤 빈칸을 빼고, `max`글자까지 (넘치면 …)
pub fn one_line(s: &str, max: usize) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= max {
        return joined;
    }
    let mut out: String = joined.chars().take(max).collect();
    out.push('…');
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use porchr_proto::{BoardItem, BoardKind};

    pub fn item(id: &str, kind: BoardKind, text: &str, done: bool, seq: Option<u64>) -> BoardItem {
        BoardItem { id: id.into(), kind, text: text.into(), detail: None, done, seq, seq_session: None }
    }

    #[test]
    fn sections_keep_orphan_items() {
        let empty = Board::default();
        assert_eq!(sections(&empty).iter().map(|s| s.kind.name().to_string()).collect::<Vec<_>>(), ["decision", "question", "todo", "note"], "빈 보드도 칸 넷");
        let b = Board { items: vec![item("b1", BoardKind::Custom("고아".into()), "칸 없는 항목", false, None)], ..Default::default() };
        let secs = sections(&b);
        assert_eq!((secs.len(), secs[4].title.as_str(), secs[4].source), (5, "고아", SectionSource::Session), "칸이 없는 항목도 잃지 않는다");
    }

    #[test]
    fn one_line_joins_and_cuts() {
        assert_eq!(one_line("  a\n b  c ", 10), "a b c");
        assert_eq!(one_line("가나다라마", 3), "가나다…");
    }
}
