//! File list: status badge, path (rename arrows), +/- counts, selection and collapse markers.
use super::{border_style, dim, ellipsize_start};
use crate::app::state::{AppState, Focus};
use crate::diff::model::{FileEntry, Status};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

pub fn badge_color(s: Status) -> Color {
    match s {
        Status::Added => Color::Green,
        Status::Deleted => Color::Red,
        Status::Renamed => Color::Magenta,
        _ => Color::Yellow,
    }
}

fn counts(e: &FileEntry) -> String {
    if e.binary {
        return "bin".into();
    }
    match (e.added, e.deleted) {
        (Some(a), Some(d)) => format!("+{a} -{d}"),
        _ => String::new(),
    }
}

/// One list row, `width` columns wide.
pub fn row(e: &FileEntry, selected: bool, collapsed: bool, width: usize) -> Line<'static> {
    let marker = if collapsed { "▸" } else { " " };
    let right = counts(e);
    let fixed = 2 + 2 + 1 + right.chars().count(); // marker+space, badge+space, gap before counts
    let name_w = width.saturating_sub(fixed).max(1);
    let label = match (&e.old_path, e.status) {
        (Some(old), Status::Renamed) => {
            // Show the destination path; keep the arrow readable by trimming the source's directory.
            let base = old.rsplit('/').next().unwrap_or(old);
            format!("{base} → {}", e.path)
        }
        _ => e.path.clone(),
    };
    let label = ellipsize_start(&label, name_w);
    let pad = name_w.saturating_sub(label.chars().count());
    let base = if selected {
        Style::default().add_modifier(Modifier::REVERSED)
    } else {
        Style::default()
    };
    Line::from(vec![
        Span::styled(format!("{marker} "), base.fg(Color::Gray)),
        Span::styled(
            format!("{} ", e.status.badge()),
            base.fg(badge_color(e.status)).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("{label}{}", " ".repeat(pad)), base),
        Span::styled(format!(" {right}"), if selected { base } else { dim() }),
    ])
}

pub fn render(f: &mut Frame, area: Rect, s: &AppState) {
    let title = format!(" Files ({}) ", s.files.len());
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(border_style(s.focus == Focus::Files));
    let inner = block.inner(area);
    f.render_widget(block, area);
    if s.files.is_empty() {
        let msg = if s.loading {
            "Loading…"
        } else {
            "No changes"
        };
        f.render_widget(Paragraph::new(msg).style(dim()), inner);
        return;
    }
    let lines: Vec<Line> = s
        .files
        .iter()
        .enumerate()
        .skip(s.files_scroll)
        .take(inner.height as usize)
        .map(|(i, e)| {
            row(
                e,
                i == s.selected,
                s.collapsed.contains(&e.path),
                inner.width as usize,
            )
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}
