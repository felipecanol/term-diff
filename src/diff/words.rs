//! Pairing of deleted/added lines and word-level (intra-line) diffing.
use super::model::{Hunk, LineKind};
use similar::{ChangeTag, TextDiff};

/// Lines longer than this (in chars) are not word-diffed.
pub const MAX_WORD_DIFF_CHARS: usize = 500;
/// Minimum similarity ratio for a pair to get word-level emphasis.
pub const MIN_SIMILARITY: f32 = 0.30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub changed: bool,
}

/// Indices (into `Hunk::lines`) of a deleted line and the added line it pairs with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinePair {
    pub del: usize,
    pub add: usize,
}

/// Pair the i-th line of each `-` run with the i-th line of the `+` run that follows it.
pub fn pair_lines(hunk: &Hunk) -> Vec<LinePair> {
    let lines = &hunk.lines;
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].kind != LineKind::Del {
            i += 1;
            continue;
        }
        let del_start = i;
        while i < lines.len() && lines[i].kind == LineKind::Del {
            i += 1;
        }
        let add_start = i;
        while i < lines.len() && lines[i].kind == LineKind::Add {
            i += 1;
        }
        let dels = add_start - del_start;
        let adds = i - add_start;
        for k in 0..dels.min(adds) {
            out.push(LinePair {
                del: del_start + k,
                add: add_start + k,
            });
        }
    }
    out
}

fn push(spans: &mut Vec<Span>, text: &str, changed: bool) {
    if let Some(last) = spans.last_mut()
        && last.changed == changed
    {
        last.text.push_str(text);
        return;
    }
    spans.push(Span {
        text: text.to_string(),
        changed,
    });
}

/// Word-level diff of two lines. `None` when the pair is too long or too dissimilar,
/// in which case callers render plain add/del styling.
pub fn word_diff(old: &str, new: &str) -> Option<(Vec<Span>, Vec<Span>)> {
    if old.chars().count() > MAX_WORD_DIFF_CHARS || new.chars().count() > MAX_WORD_DIFF_CHARS {
        return None;
    }
    let diff = TextDiff::from_words(old, new);
    let (mut l, mut r) = (Vec::new(), Vec::new());
    // Similarity over non-whitespace characters only, so shared spaces don't inflate it.
    let (mut eq, mut total) = (0usize, 0usize);
    let nonws = |s: &str| s.chars().filter(|c| !c.is_whitespace()).count();
    for ch in diff.iter_all_changes() {
        let v = ch.value();
        let n = nonws(v);
        match ch.tag() {
            ChangeTag::Equal => {
                eq += 2 * n;
                total += 2 * n;
                push(&mut l, v, false);
                push(&mut r, v, false);
            }
            ChangeTag::Delete => {
                total += n;
                push(&mut l, v, true);
            }
            ChangeTag::Insert => {
                total += n;
                push(&mut r, v, true);
            }
        }
    }
    if total == 0 || (eq as f32 / total as f32) < MIN_SIMILARITY {
        return None;
    }
    Some((l, r))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse::parse_patch;

    fn hunk(body: &str) -> Hunk {
        let p = format!("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,9 +1,9 @@\n{body}");
        parse_patch(&p).remove(0).hunks.remove(0)
    }

    fn changed(spans: &[Span]) -> Vec<&str> {
        spans
            .iter()
            .filter(|s| s.changed)
            .map(|s| s.text.as_str())
            .collect()
    }

    #[test]
    fn pairs_equal_runs_positionally() {
        let h = hunk(" c\n-a1\n-a2\n+b1\n+b2\n c\n");
        assert_eq!(
            pair_lines(&h),
            vec![LinePair { del: 1, add: 3 }, LinePair { del: 2, add: 4 }]
        );
    }

    #[test]
    fn uneven_runs_leave_extras_unpaired() {
        let h = hunk("-a1\n-a2\n-a3\n+b1\n");
        assert_eq!(pair_lines(&h), vec![LinePair { del: 0, add: 3 }]);
        let h = hunk("-a1\n+b1\n+b2\n");
        assert_eq!(pair_lines(&h), vec![LinePair { del: 0, add: 1 }]);
    }

    #[test]
    fn pure_add_or_del_has_no_pairs() {
        assert!(pair_lines(&hunk("+a\n+b\n")).is_empty());
        assert!(pair_lines(&hunk("-a\n-b\n")).is_empty());
        // Add before del is not a pair.
        assert!(pair_lines(&hunk("+a\n-b\n")).is_empty());
    }

    #[test]
    fn word_diff_marks_only_changes() {
        let (l, r) = word_diff("if now > exp {", "if now >= exp - SKEW {").unwrap();
        assert_eq!(changed(&l), vec![">"]);
        assert!(changed(&r).iter().any(|t| t.contains(">=")));
        assert!(changed(&r).iter().any(|t| t.contains("SKEW")));
        // Reassembling spans reproduces the original lines.
        let join = |s: &[Span]| s.iter().map(|x| x.text.as_str()).collect::<String>();
        assert_eq!(join(&l), "if now > exp {");
        assert_eq!(join(&r), "if now >= exp - SKEW {");
    }

    #[test]
    fn dissimilar_lines_are_not_word_diffed() {
        assert!(word_diff("alpha beta gamma delta", "zzz yyy xxx www").is_none());
    }

    #[test]
    fn over_long_lines_are_skipped() {
        let long = "word ".repeat(200);
        assert!(word_diff(&long, &format!("{long}x")).is_none());
    }
}
