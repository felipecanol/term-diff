//! Rendering. Every widget is a pure function of `AppState`.
pub mod diff_view;
pub mod drawer;
pub mod files;
pub mod header;
pub mod help;
pub mod keybar;
pub mod layout;
pub mod picker;
#[cfg(test)]
mod render_tests;
pub mod toast;

use crate::app::state::{AppState, Overlay};
use ratatui::Frame;
use ratatui::style::{Color, Modifier, Style};

pub const ADD_BG: Color = Color::Rgb(18, 52, 28);
pub const ADD_EMPH_BG: Color = Color::Rgb(30, 104, 52);
pub const DEL_BG: Color = Color::Rgb(62, 22, 26);
pub const DEL_EMPH_BG: Color = Color::Rgb(128, 36, 44);
pub const SELECT_BG: Color = Color::Rgb(45, 45, 100);
pub const HUNK_BG: Color = Color::Rgb(28, 36, 52);
pub const PAD_BG: Color = Color::Rgb(26, 26, 26);
pub const DIM: Color = Color::DarkGray;
pub const ACCENT: Color = Color::Cyan;

pub fn dim() -> Style {
    Style::default().fg(DIM)
}

pub fn key_style() -> Style {
    Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD)
}

pub fn border_style(focused: bool) -> Style {
    Style::default().fg(if focused { ACCENT } else { DIM })
}

/// Truncate to `width` chars, ending with an ellipsis when cut.
pub fn ellipsize(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n <= width {
        return s.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut out: String = s.chars().take(width - 1).collect();
    out.push('…');
    out
}

/// Like `ellipsize` but keeps the end (file paths read best from the right).
pub fn ellipsize_start(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n <= width {
        return s.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let tail: String = s.chars().skip(n - (width - 1)).collect();
    format!("…{tail}")
}

pub fn draw(f: &mut Frame, s: &AppState) {
    let a = s.areas();
    header::render(f, a.header, s);
    files::render(f, a.files, s);
    diff_view::render(f, a.diff, s);
    if let Some(d) = a.drawer {
        drawer::render(f, d, s);
    }
    keybar::render(f, a.bar, s);
    match &s.overlay {
        Some(Overlay::ModeMenu { sel }) => picker::render_mode_menu(f, s.area(), *sel),
        Some(Overlay::Commits(p)) => picker::render_commits(f, s.area(), p, s.now),
        Some(Overlay::Branches(p)) => picker::render_branches(f, s.area(), p),
        Some(Overlay::Help { scroll }) => help::render(f, s.area(), *scroll),
        None => {}
    }
    toast::render(f, s.area(), s);
}

/// Test helper: the text of each buffer row.
#[cfg(test)]
pub fn buffer_lines(buf: &ratatui::buffer::Buffer) -> Vec<String> {
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect()
}

#[cfg(test)]
pub fn render_to_lines(s: &AppState) -> Vec<String> {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut t = Terminal::new(TestBackend::new(s.size.0, s.size.1)).unwrap();
    t.draw(|f| draw(f, s)).unwrap();
    buffer_lines(t.backend().buffer())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsize_variants() {
        assert_eq!(ellipsize("abcdef", 4), "abc…");
        assert_eq!(ellipsize("abc", 4), "abc");
        assert_eq!(ellipsize_start("src/a/b/c.rs", 6), "…/c.rs");
        assert_eq!(ellipsize("abc", 0), "");
        assert_eq!(ellipsize("日本語です", 3), "日本…");
    }
}
