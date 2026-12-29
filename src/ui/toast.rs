//! Transient message shown above the key bar.
use super::ellipsize;
use crate::app::state::{AppState, ToastKind};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

pub fn rect(area: Rect, text: &str) -> Rect {
    let w = (text.chars().count() as u16 + 4)
        .min(area.width.saturating_sub(2))
        .max(4)
        .min(area.width);
    let h = 3.min(area.height);
    let y = area.y + area.height.saturating_sub(h + 1);
    Rect::new(area.x + area.width.saturating_sub(w + 1), y, w, h)
}

pub fn render(f: &mut Frame, area: Rect, s: &AppState) {
    let Some(t) = &s.toast else { return };
    let r = rect(area, &t.text);
    let color = if t.kind == ToastKind::Error {
        Color::Red
    } else {
        Color::Green
    };
    f.render_widget(Clear, r);
    let text = ellipsize(&t.text, r.width.saturating_sub(4) as usize);
    f.render_widget(
        Paragraph::new(text).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(color)),
        ),
        r,
    );
}
