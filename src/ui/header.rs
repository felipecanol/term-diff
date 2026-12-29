//! Context header: comparison label, branch state, commit info and change stats.
use super::{ACCENT, dim};
use crate::app::state::AppState;
use crate::diff::layout::ViewMode;
use crate::git::HeadState;
use crate::git::log::relative_time;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

pub fn lines(s: &AppState) -> Vec<Line<'static>> {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let mut l1: Vec<Span> = vec![Span::styled(
        "term_diff ",
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    )];
    match &s.resolved {
        Some(r) => l1.push(Span::styled(r.label.clone(), bold)),
        None if s.loading => l1.push(Span::styled("…", bold)),
        None => l1.push(Span::styled(s.requested.label(true), bold)),
    }
    match &s.head {
        Some(HeadState::Branch(b)) => l1.push(Span::styled(format!("  on {b}"), dim())),
        Some(HeadState::Detached(sha)) => l1.push(Span::styled(
            format!("  detached HEAD at {sha}"),
            Style::default().fg(Color::Yellow),
        )),
        Some(HeadState::Unborn) => l1.push(Span::styled(
            "  no commits yet",
            Style::default().fg(Color::Yellow),
        )),
        None => {}
    }
    let mut flags: Vec<String> = vec![];
    if s.ignore_ws {
        flags.push("ignore-whitespace".into());
    }
    if s.wrap {
        flags.push("wrap".into());
    }
    if s.view == ViewMode::Side {
        flags.push(if s.side_by_side_fallback() {
            "side-by-side (too narrow)".into()
        } else {
            "side-by-side".into()
        });
    }
    if let Some(t) = s.current_template() {
        flags.push(format!("prompt: {}", t.name));
    }
    if s.loading {
        flags.push("loading…".into());
    }
    if !flags.is_empty() {
        l1.push(Span::styled(format!("  [{}]", flags.join(" · ")), dim()));
    }

    let st = s.stats();
    let mut l2: Vec<Span> = vec![
        Span::raw(format!(
            "{} file{}  ",
            s.files.len(),
            if s.files.len() == 1 { "" } else { "s" }
        )),
        Span::styled(
            format!("A{}", st.added_files),
            Style::default().fg(Color::Green),
        ),
        Span::raw(" "),
        Span::styled(
            format!("M{}", st.modified_files),
            Style::default().fg(Color::Yellow),
        ),
        Span::raw(" "),
        Span::styled(
            format!("D{}", st.deleted_files),
            Style::default().fg(Color::Red),
        ),
        Span::raw(" "),
        Span::styled(
            format!("R{}", st.renamed_files),
            Style::default().fg(Color::Magenta),
        ),
        Span::raw("  "),
        Span::styled(
            format!("+{}", st.insertions),
            Style::default().fg(Color::Green),
        ),
        Span::raw(" "),
        Span::styled(
            format!("-{}", st.deletions),
            Style::default().fg(Color::Red),
        ),
    ];
    if let Some(c) = s.resolved.as_ref().and_then(|r| r.commit.as_ref()) {
        l2.push(Span::styled(
            format!(
                "   {} {} — {}, {}",
                c.short,
                c.subject,
                c.author,
                relative_time(s.now, c.time)
            ),
            dim(),
        ));
    }
    vec![Line::from(l1), Line::from(l2)]
}

pub fn render(f: &mut Frame, area: Rect, s: &AppState) {
    let block = Block::default().borders(Borders::ALL).border_style(dim());
    f.render_widget(Paragraph::new(lines(s)).block(block), area);
}
