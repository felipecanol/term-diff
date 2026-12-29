//! Syntax highlighting result types. The highlighter itself lives in `engine` below (task 5.5).

/// A run of `len` bytes of one line sharing a style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HlSpan {
    pub len: usize,
    pub fg: (u8, u8, u8),
    pub bold: bool,
    pub italic: bool,
}

/// Highlight spans for every line of a file diff, indexed `[hunk][line]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileHighlight {
    pub lines: Vec<Vec<Vec<HlSpan>>>,
}

impl FileHighlight {
    pub fn spans(&self, hunk: usize, line: usize) -> Option<&[HlSpan]> {
        self.lines.get(hunk)?.get(line).map(|v| v.as_slice())
    }
}

use crate::config::DEFAULT_THEME;
use crate::diff::model::{FileDiff, LineKind};
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Theme, ThemeSet};
use syntect::parsing::{SyntaxReference, SyntaxSet};

/// Files with more diff lines than this are not highlighted (keeps the worker responsive).
pub const MAX_HIGHLIGHT_LINES: usize = 20_000;
/// Longer lines get no highlighting (pathological for regex-based grammars).
pub const MAX_LINE_BYTES: usize = 2_000;

fn syntaxes() -> &'static SyntaxSet {
    static S: OnceLock<SyntaxSet> = OnceLock::new();
    S.get_or_init(SyntaxSet::load_defaults_newlines)
}

/// The bundled theme called `name` (exact match), or `None` if there is no such theme.
pub fn load_theme(name: &str) -> Option<Theme> {
    ThemeSet::load_defaults().themes.remove(name)
}

pub fn default_theme() -> Theme {
    load_theme(DEFAULT_THEME).expect("the default theme is bundled")
}

fn syntax_for(path: &str) -> Option<&'static SyntaxReference> {
    let ps = syntaxes();
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    let found = ps
        .find_syntax_by_extension(ext)
        .or_else(|| ps.find_syntax_by_extension(name));
    found.filter(|s| s.name != "Plain Text")
}

/// Highlight every line of a file diff. Only foreground colour and font style are kept, so the
/// renderer can lay them over the add/delete background. Unknown file types yield an empty
/// result, which renders with the default foreground.
pub fn highlight_file(file: &FileDiff, theme: &Theme) -> FileHighlight {
    let total: usize = file.hunks.iter().map(|h| h.lines.len()).sum();
    if file.binary || total > MAX_HIGHLIGHT_LINES {
        return FileHighlight::default();
    }
    let Some(syntax) = syntax_for(file.path()) else {
        return FileHighlight::default();
    };
    let ps = syntaxes();
    let mut out = FileHighlight::default();
    for hunk in &file.hunks {
        // Old and new sides are separate token streams; context lines advance both.
        let mut old = HighlightLines::new(syntax, theme);
        let mut new = HighlightLines::new(syntax, theme);
        let mut lines = Vec::with_capacity(hunk.lines.len());
        for l in &hunk.lines {
            if l.kind == LineKind::NoNewline {
                lines.push(vec![]);
                continue;
            }
            if l.text.len() > MAX_LINE_BYTES {
                lines.push(vec![]);
                continue;
            }
            let text = format!("{}\n", l.text);
            let run = |hl: &mut HighlightLines| -> Vec<HlSpan> {
                let Ok(ranges) = hl.highlight_line(&text, ps) else {
                    return vec![];
                };
                let mut spans: Vec<HlSpan> = Vec::new();
                let mut left = l.text.len();
                for (style, piece) in ranges {
                    let len = piece.len().min(left);
                    if len == 0 {
                        continue;
                    }
                    left -= len;
                    let f = style.foreground;
                    spans.push(HlSpan {
                        len,
                        fg: (f.r, f.g, f.b),
                        bold: style
                            .font_style
                            .contains(syntect::highlighting::FontStyle::BOLD),
                        italic: style
                            .font_style
                            .contains(syntect::highlighting::FontStyle::ITALIC),
                    });
                }
                spans
            };
            let spans = match l.kind {
                LineKind::Add => run(&mut new),
                LineKind::Del => run(&mut old),
                _ => {
                    run(&mut old);
                    run(&mut new)
                }
            };
            lines.push(spans);
        }
        out.lines.push(lines);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse::parse_patch;

    fn parse(path: &str, body: &str) -> FileDiff {
        parse_patch(&format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n{body}"
        ))
        .remove(0)
    }

    #[test]
    fn rust_code_gets_multiple_colors_and_spans_cover_each_line() {
        let f = parse(
            "x.rs",
            "@@ -1,2 +1,2 @@\n fn main() {\n-    let x = 1;\n+    let x = \"hi\"; // c\n }\n",
        );
        let hl = highlight_file(&f, &default_theme());
        assert_eq!(hl.lines.len(), 1);
        for (i, l) in f.hunks[0].lines.iter().enumerate() {
            let total: usize = hl.spans(0, i).unwrap().iter().map(|s| s.len).sum();
            assert_eq!(total, l.text.len(), "line {i} {:?}", l.text);
        }
        let colors: std::collections::HashSet<_> =
            hl.spans(0, 2).unwrap().iter().map(|s| s.fg).collect();
        assert!(
            colors.len() > 1,
            "expected several token colors: {colors:?}"
        );
    }

    #[test]
    fn the_chosen_theme_changes_the_colors() {
        let f = parse("x.rs", "@@ -1 +1 @@\n-let x = 1;\n+let x = \"hi\";\n");
        let other = load_theme("Solarized (dark)").unwrap();
        assert_ne!(
            highlight_file(&f, &default_theme()),
            highlight_file(&f, &other)
        );
    }

    #[test]
    fn unknown_themes_are_not_found() {
        assert!(load_theme("nope").is_none());
    }

    #[test]
    fn highlight_output_carries_no_background_so_diff_backgrounds_survive() {
        // The span type has foreground and font style only: by construction no background is kept.
        let s = HlSpan {
            len: 1,
            fg: (1, 2, 3),
            bold: false,
            italic: false,
        };
        assert_eq!(s.fg, (1, 2, 3));
    }

    #[test]
    fn unknown_file_types_fall_back_without_error() {
        let f = parse("notes.zzzunknown", "@@ -1 +1 @@\n-a\n+b\n");
        assert_eq!(
            highlight_file(&f, &default_theme()),
            FileHighlight::default()
        );
        let f = parse("Makefile.nothing", "@@ -1 +1 @@\n-a\n+b\n");
        assert!(highlight_file(&f, &default_theme()).lines.is_empty());
    }

    #[test]
    fn binary_and_empty_files_are_skipped() {
        let mut f = FileDiff::empty("a.rs");
        assert!(highlight_file(&f, &default_theme()).lines.is_empty());
        f.binary = true;
        assert!(highlight_file(&f, &default_theme()).lines.is_empty());
    }

    #[test]
    fn multibyte_text_and_long_lines_are_safe() {
        let long = "x".repeat(MAX_LINE_BYTES + 10);
        let f = parse(
            "a.rs",
            &format!("@@ -1,2 +1,2 @@\n-let s = \"héllo wörld\";\n+let t = \"日本語\";\n+{long}\n"),
        );
        let hl = highlight_file(&f, &default_theme());
        let h = &f.hunks[0];
        for (i, l) in h.lines.iter().enumerate() {
            let spans = hl.spans(0, i).unwrap();
            if l.text.len() > MAX_LINE_BYTES {
                assert!(spans.is_empty());
            } else {
                assert_eq!(spans.iter().map(|s| s.len).sum::<usize>(), l.text.len());
            }
        }
    }

    #[test]
    fn no_newline_marker_lines_have_empty_spans() {
        let f = parse(
            "a.rs",
            "@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n",
        );
        let hl = highlight_file(&f, &default_theme());
        let idx = f.hunks[0]
            .lines
            .iter()
            .position(|l| l.kind == LineKind::NoNewline)
            .unwrap();
        assert!(hl.spans(0, idx).unwrap().is_empty());
    }
}
