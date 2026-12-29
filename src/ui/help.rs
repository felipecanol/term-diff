//! Help modal listing every binding from the keymap table.
use super::{dim, key_style, layout::centered};
use crate::app::keymap::{self, Ctx};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

pub const SECTIONS: [Ctx; 7] = [
    Ctx::Global,
    Ctx::Files,
    Ctx::Diff,
    Ctx::ModeMenu,
    Ctx::CommitPicker,
    Ctx::BranchPicker,
    Ctx::Help,
];

pub fn lines() -> Vec<Line<'static>> {
    let mut out = Vec::new();
    for ctx in SECTIONS {
        out.push(Line::styled(
            ctx.title().to_string(),
            Style::default().add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        ));
        for bd in keymap::bindings(ctx) {
            out.push(Line::from(vec![
                Span::styled(format!("  {:<22}", keymap::keys_label(bd)), key_style()),
                Span::raw(bd.desc),
            ]));
        }
        out.push(Line::raw(""));
    }
    out
}

pub fn render(f: &mut Frame, area: Rect, scroll: u16) {
    let r = centered(area, 78, area.height.saturating_sub(2));
    f.render_widget(Clear, r);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Help ")
        .title_bottom(" j/k scroll · Esc closes ")
        .border_style(dim());
    f.render_widget(Paragraph::new(lines()).scroll((scroll, 0)).block(block), r);
}
