//! Side-by-side row alignment for a hunk.
use super::model::{Hunk, LineKind};

/// One display row. Each side holds an index into `Hunk::lines`, or `None` for padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub left: Option<usize>,
    pub right: Option<usize>,
}

pub fn align(hunk: &Hunk) -> Vec<Row> {
    let lines = &hunk.lines;
    let mut rows = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        match lines[i].kind {
            LineKind::Context => {
                rows.push(Row {
                    left: Some(i),
                    right: Some(i),
                });
                i += 1;
            }
            LineKind::NoNewline => {
                // Marker with no preceding run (e.g. after context): show on both sides.
                rows.push(Row {
                    left: Some(i),
                    right: Some(i),
                });
                i += 1;
            }
            LineKind::Del | LineKind::Add => {
                let ds = i;
                while i < lines.len() && lines[i].kind == LineKind::Del {
                    i += 1;
                }
                let nd = i - ds;
                // A "\ No newline" marker belongs to the run it follows.
                let del_marker = (nd > 0
                    && i < lines.len()
                    && lines[i].kind == LineKind::NoNewline)
                    .then(|| {
                        i += 1;
                        i - 1
                    });
                let as_ = i;
                while i < lines.len() && lines[i].kind == LineKind::Add {
                    i += 1;
                }
                let na = i - as_;
                let add_marker = (na > 0
                    && i < lines.len()
                    && lines[i].kind == LineKind::NoNewline)
                    .then(|| {
                        i += 1;
                        i - 1
                    });
                for k in 0..nd.max(na) {
                    rows.push(Row {
                        left: (k < nd).then_some(ds + k),
                        right: (k < na).then_some(as_ + k),
                    });
                }
                if del_marker.is_some() || add_marker.is_some() {
                    rows.push(Row {
                        left: del_marker,
                        right: add_marker,
                    });
                }
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse::parse_patch;

    fn hunk(body: &str) -> Hunk {
        let p = format!("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,9 +1,9 @@\n{body}");
        parse_patch(&p).remove(0).hunks.remove(0)
    }

    fn r(l: Option<usize>, rt: Option<usize>) -> Row {
        Row { left: l, right: rt }
    }

    #[test]
    fn context_is_on_both_sides() {
        assert_eq!(
            align(&hunk(" a\n b\n")),
            vec![r(Some(0), Some(0)), r(Some(1), Some(1))]
        );
    }

    #[test]
    fn equal_runs_pair_up() {
        assert_eq!(
            align(&hunk("-a\n-b\n+c\n+d\n")),
            vec![r(Some(0), Some(2)), r(Some(1), Some(3))]
        );
    }

    #[test]
    fn more_deletions_pad_right() {
        assert_eq!(
            align(&hunk("-a\n-b\n-c\n+x\n")),
            vec![r(Some(0), Some(3)), r(Some(1), None), r(Some(2), None)]
        );
    }

    #[test]
    fn more_additions_pad_left() {
        assert_eq!(
            align(&hunk("-a\n+x\n+y\n+z\n")),
            vec![r(Some(0), Some(1)), r(None, Some(2)), r(None, Some(3))]
        );
    }

    #[test]
    fn pure_add_and_del() {
        assert_eq!(
            align(&hunk("+x\n+y\n")),
            vec![r(None, Some(0)), r(None, Some(1))]
        );
        assert_eq!(align(&hunk("-x\n")), vec![r(Some(0), None)]);
    }

    #[test]
    fn no_newline_marker_follows_its_side() {
        let h = hunk("-a\n\\ No newline at end of file\n+b\n");
        assert_eq!(align(&h), vec![r(Some(0), Some(2)), r(Some(1), None)]);
    }

    #[test]
    fn markers_on_both_sides_share_a_row() {
        let h = hunk("-a\n\\ No newline at end of file\n+b\n\\ No newline at end of file\n");
        assert_eq!(align(&h), vec![r(Some(0), Some(2)), r(Some(1), Some(3))]);
    }
}
