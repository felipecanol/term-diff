//! One-line key hints, derived from the keymap table.
use super::{dim, key_style};
use crate::app::keymap;
use crate::app::state::AppState;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

pub fn entries(s: &AppState) -> Vec<(String, &'static str)> {
    keymap::bar_entries(s.diff_focused())
        .into_iter()
        .filter(|(_, l)| *l != "explain" || s.explain_available())
        .collect()
}

pub fn render(f: &mut Frame, area: Rect, s: &AppState) {
    let mut spans: Vec<Span> = vec![Span::raw(" ")];
    for (k, label) in entries(s) {
        spans.push(Span::styled(k, key_style()));
        spans.push(Span::styled(format!(" {label}  "), dim()));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}
