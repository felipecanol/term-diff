//! Display rows for a file diff. The cursor, selection and renderer all work on these rows.
use super::model::*;
use super::sbs;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    Unified,
    Side,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    HunkHeader(usize),
    Unified {
        hunk: usize,
        line: usize,
    },
    Side {
        hunk: usize,
        left: Option<usize>,
        right: Option<usize>,
    },
}

impl Row {
    pub fn hunk(&self) -> usize {
        match *self {
            Row::HunkHeader(h) => h,
            Row::Unified { hunk, .. } | Row::Side { hunk, .. } => hunk,
        }
    }

    /// Line indices (within the hunk) this row displays. Empty for hunk headers.
    pub fn lines(&self) -> Vec<usize> {
        match *self {
            Row::HunkHeader(_) => vec![],
            Row::Unified { line, .. } => vec![line],
            Row::Side { left, right, .. } => {
                let mut v: Vec<usize> = left.into_iter().chain(right).collect();
                v.dedup();
                v
            }
        }
    }
}

pub fn rows(file: &FileDiff, view: ViewMode) -> Vec<Row> {
    let mut out = Vec::new();
    for (h, hunk) in file.hunks.iter().enumerate() {
        out.push(Row::HunkHeader(h));
        match view {
            ViewMode::Unified => {
                out.extend((0..hunk.lines.len()).map(|line| Row::Unified { hunk: h, line }));
            }
            ViewMode::Side => {
                out.extend(sbs::align(hunk).into_iter().map(|r| Row::Side {
                    hunk: h,
                    left: r.left,
                    right: r.right,
                }));
            }
        }
    }
    out
}

/// Indices of hunk-header rows.
pub fn hunk_starts(rows: &[Row]) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, r)| matches!(r, Row::HunkHeader(_)))
        .map(|(i, _)| i)
        .collect()
}

pub const TAB_WIDTH: usize = 4;

/// Text as displayed: tabs expanded, carriage returns dropped.
pub fn display_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut col = 0;
    for c in s.chars() {
        match c {
            '\t' => {
                let n = TAB_WIDTH - col % TAB_WIDTH;
                out.extend(std::iter::repeat_n(' ', n));
                col += n;
            }
            '\r' => {}
            c => {
                out.push(c);
                col += 1;
            }
        }
    }
    out
}

/// Screen lines a row occupies when wrapping at `width` columns.
pub fn wrapped_height(text: &str, width: usize) -> usize {
    if width == 0 {
        return 1;
    }
    let n = display_text(text).chars().count();
    n.max(1).div_ceil(width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse::parse_patch;

    fn file() -> FileDiff {
        parse_patch("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n c\n-a\n+b\n@@ -9 +9 @@\n-x\n+y\n").remove(0)
    }

    #[test]
    fn unified_rows_include_headers() {
        let r = rows(&file(), ViewMode::Unified);
        assert_eq!(r.len(), 2 + 3 + 2);
        assert_eq!(hunk_starts(&r), vec![0, 4]);
        assert_eq!(r[1], Row::Unified { hunk: 0, line: 0 });
    }

    #[test]
    fn side_rows_pair_changes() {
        let r = rows(&file(), ViewMode::Side);
        // header, context, (-a|+b), header, (-x|+y)
        assert_eq!(r.len(), 5);
        assert_eq!(
            r[2],
            Row::Side {
                hunk: 0,
                left: Some(1),
                right: Some(2)
            }
        );
        assert_eq!(r[2].lines(), vec![1, 2]);
        assert_eq!(r[1].lines(), vec![0]);
    }

    #[test]
    fn tabs_and_wrapping() {
        assert_eq!(display_text("a\tb"), "a   b");
        assert_eq!(display_text("\tx"), "    x");
        assert_eq!(wrapped_height("", 10), 1);
        assert_eq!(wrapped_height("abcdefghij", 10), 1);
        assert_eq!(wrapped_height("abcdefghijk", 10), 2);
    }
}
