//! Explanation drawer: loading, result, error and cancelled states, with independent scroll.
use super::{border_style, dim, ellipsize};
use crate::app::state::{AppState, DrawerStatus};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

pub fn body(s: &AppState) -> (String, Style) {
    match &s.drawer.status {
        DrawerStatus::Idle if !s.explain_available() => (
            "AI explain is not configured. Add an [explain] command to the config file (see the README).".into(),
            dim(),
        ),
        DrawerStatus::Idle => ("No explanation yet. Press e to explain the hunk, E for the whole file.".into(), dim()),
        DrawerStatus::Loading => ("Waiting for the explain command…  (Esc to cancel)".into(), Style::default().fg(Color::Yellow)),
        DrawerStatus::Ready { text, .. } => (text.clone(), Style::default()),
        DrawerStatus::Error(m) => (format!("Explain failed: {m}"), Style::default().fg(Color::Red)),
        DrawerStatus::Cancelled => ("Cancelled.".into(), dim()),
    }
}

pub fn render(f: &mut Frame, area: Rect, s: &AppState) {
    let target = if s.drawer.target.is_empty() {
        String::new()
    } else {
        format!(" — {}", s.drawer.target)
    };
    let title = ellipsize(
        &format!(" Explanation{target} "),
        area.width.saturating_sub(4) as usize,
    );
    let mut block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(border_style(false));
    if let DrawerStatus::Ready { cached: true, .. } = s.drawer.status {
        block = block.title_bottom(" cached · R to regenerate ");
    } else if matches!(s.drawer.status, DrawerStatus::Ready { .. }) {
        block = block.title_bottom(" J/K scroll · R regenerate ");
    }
    let (text, style) = body(s);
    f.render_widget(
        Paragraph::new(text)
            .style(style)
            .wrap(Wrap { trim: false })
            .scroll((s.drawer.scroll, 0))
            .block(block),
        area,
    );
}
