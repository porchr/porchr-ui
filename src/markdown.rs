//! Markdown → 줄 (단계 2에서 채운다). 지금은 글을 폭에 맞춰 나누기만 한다.

use crate::wrap::wrap;
use ratatui::style::Style;
use ratatui::text::Line;

pub fn render(text: &str, width: usize, base: Style) -> Vec<Line<'static>> {
    wrap(text, width).into_iter().map(|l| Line::styled(l, base)).collect()
}
