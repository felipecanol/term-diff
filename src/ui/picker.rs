//! Overlays: mode menu, commit picker and branch picker.
use super::{ACCENT, dim, ellipsize, key_style, layout::centered};
use crate::app::state::{BranchPicker, BranchStage, CommitPicker};
use crate::app::update::{FILTER_SCAN_CAP, filtered_commits, filtered_refs};
use crate::git::RefKind;
use crate::git::log::relative_time;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

pub const MODES: [(&str, &str); 4] = [
    ("0", "Working tree  (uncommitted changes)"),
    ("1", "Last commit  (HEAD~1..HEAD)"),
    ("2", "Specific commit…"),
    ("3", "Branch vs branch…"),
];

fn selected_style(on: bool) -> Style {
    if on {
        Style::default().add_modifier(Modifier::REVERSED)
    } else {
        Style::default()
    }
}

/// First visible index so that `sel` stays inside a window of `h` rows.
pub fn window_start(sel: usize, len: usize, h: usize) -> usize {
    if h == 0 || len <= h {
        return 0;
    }
    sel.saturating_sub(h / 2).min(len - h)
}

fn frame_block(title: String, bottom: String) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .title(title)
        .title_bottom(bottom)
        .border_style(Style::default().fg(ACCENT))
}

pub fn render_mode_menu(f: &mut Frame, area: Rect, sel: usize) {
    let r = centered(area, 50, 8);
    f.render_widget(Clear, r);
    let lines: Vec<Line> = MODES
        .iter()
        .enumerate()
        .map(|(i, (k, label))| {
            Line::from(vec![
                Span::styled(format!(" {k} "), key_style()),
                Span::styled(format!("{label:<44}"), selected_style(i == sel)),
            ])
        })
        .collect();
    f.render_widget(
        Paragraph::new(lines).block(frame_block(
            " Compare ".into(),
            " 0-3 or Enter · Esc closes ".into(),
        )),
        r,
    );
}

pub fn render_commits(f: &mut Frame, area: Rect, p: &CommitPicker, now: i64) {
    let r = centered(area, 100, area.height.saturating_sub(4));
    f.render_widget(Clear, r);
    let h = r.height.saturating_sub(4) as usize;
    let list = filtered_commits(p);
    let mut lines: Vec<Line> = vec![
        Line::from(vec![
            Span::styled(" filter: ", dim()),
            Span::raw(p.filter.clone()),
            Span::styled("█", dim()),
        ]),
        Line::raw(""),
    ];
    if let Some(e) = &p.error {
        lines.push(Line::styled(
            format!(" {e}"),
            Style::default().fg(Color::Red),
        ));
    } else if list.is_empty() && !p.loading {
        lines.push(Line::styled(" No matching commits", dim()));
    }
    let start = window_start(p.sel, list.len(), h);
    let inner_w = r.width.saturating_sub(2) as usize;
    for (pos, &i) in list.iter().enumerate().skip(start).take(h) {
        let c = &p.commits[i];
        let when = relative_time(now, c.time);
        let meta = format!("{}  {}", c.author, when);
        let subject_w = inner_w.saturating_sub(10 + meta.chars().count() + 3);
        let text = format!(
            " {:<8} {:<sw$} {}",
            c.short,
            ellipsize(&c.subject, subject_w),
            meta,
            sw = subject_w
        );
        lines.push(Line::styled(
            ellipsize(&text, inner_w),
            selected_style(pos == p.sel),
        ));
    }
    let mut status = format!(" {} loaded", p.commits.len());
    if p.loading {
        status.push_str(" · loading…");
    }
    if !p.filter.is_empty() && p.commits.len() >= FILTER_SCAN_CAP && !p.exhausted {
        status.push_str(&format!(" · searched the latest {FILTER_SCAN_CAP}"));
    }
    status.push_str(" · Enter select · Esc close ");
    f.render_widget(
        Paragraph::new(lines).block(frame_block(" Pick a commit ".into(), status)),
        r,
    );
}

pub fn render_branches(f: &mut Frame, area: Rect, p: &BranchPicker) {
    let r = centered(area, 80, area.height.saturating_sub(4));
    f.render_widget(Clear, r);
    let h = r.height.saturating_sub(4) as usize;
    let list = filtered_refs(p);
    let title = match (p.stage, &p.base) {
        (BranchStage::Base, _) => " Pick the base branch ".to_string(),
        (BranchStage::Target, Some(b)) => format!(
            " Compare {b}{}… pick the target ",
            if p.three_dot { "..." } else { ".." }
        ),
        (BranchStage::Target, None) => " Pick the target ".to_string(),
    };
    let dots = if p.three_dot {
        "... (merge-base)"
    } else {
        ".. (direct)"
    };
    let mut lines: Vec<Line> = vec![
        Line::from(vec![
            Span::styled(" filter: ", dim()),
            Span::raw(p.filter.clone()),
            Span::styled("█", dim()),
        ]),
        Line::from(vec![
            Span::styled(" range: ", dim()),
            Span::styled(dots, key_style()),
            Span::styled("  (Tab toggles)", dim()),
        ]),
    ];
    if let Some(e) = &p.error {
        lines.push(Line::styled(
            format!(" {e}"),
            Style::default().fg(Color::Red),
        ));
    } else if p.loading {
        lines.push(Line::styled(" Loading…", dim()));
    } else if list.is_empty() {
        lines.push(Line::styled(" No matching branches", dim()));
    }
    let start = window_start(p.sel, list.len(), h.saturating_sub(1));
    for (pos, &i) in list
        .iter()
        .enumerate()
        .skip(start)
        .take(h.saturating_sub(1))
    {
        let rf = &p.refs[i];
        let tag = match (rf.current, rf.kind) {
            (true, _) => " (current)",
            (_, RefKind::Remote) => " (remote)",
            _ => "",
        };
        lines.push(Line::styled(
            format!(" {}{tag}", rf.name),
            selected_style(pos == p.sel),
        ));
    }
    let bottom = " Enter choose · Esc back/close ".to_string();
    f.render_widget(Paragraph::new(lines).block(frame_block(title, bottom)), r);
}
