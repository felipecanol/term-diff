//! Build Markdown snippets from diff selections, for pasting into an AI chat.
//! Pure: no I/O. Shared by Copy for AI and AI explain.
use crate::diff::model::*;
use crate::git::log::{CommitInfo, relative_time};

#[derive(Debug, Clone, Default)]
pub struct ExportContext {
    /// Comparison label, e.g. `main...feature/auth`.
    pub label: String,
    pub commit: Option<CommitInfo>,
    pub merge_base: Option<String>,
    /// Unix time used for relative dates.
    pub now: i64,
}

/// What part of a file diff to export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Hunk(usize),
    /// Selected `(hunk, line)` pairs.
    Lines(Vec<(usize, usize)>),
    File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    pub text: String,
    /// Line range label, e.g. `12-20` or `10-12 (old)`.
    pub range: String,
    /// Short description for toasts: `hunk`, `lines` or `file`.
    pub what: &'static str,
}

pub const EXPLAIN_INSTRUCTION: &str = "Explain the following code change in plain, simple language. Cover: what changed, why it matters, and potential risks or edge cases.";

/// Fence long enough that no backtick run inside `content` can close it.
pub fn fence_for(content: &str) -> String {
    let (mut longest, mut run) = (0usize, 0usize);
    for c in content.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat((longest + 1).max(3))
}

fn marker(k: LineKind) -> char {
    match k {
        LineKind::Context => ' ',
        LineKind::Add => '+',
        LineKind::Del => '-',
        LineKind::NoNewline => '\\',
    }
}

fn render_line(l: &Line) -> String {
    match l.kind {
        LineKind::NoNewline => format!("\\ {}", l.text),
        k => format!("{}{}", marker(k), l.text),
    }
}

fn range_str(lo: u32, hi: u32) -> String {
    if lo == hi {
        lo.to_string()
    } else {
        format!("{lo}-{hi}")
    }
}

/// Range label for a set of lines: new-side numbers if any, else old-side marked `(old)`.
fn range_label(lines: &[&Line]) -> String {
    let span = |f: fn(&Line) -> Option<u32>| {
        let nums: Vec<u32> = lines.iter().filter_map(|l| f(l)).collect();
        nums.iter().min().copied().zip(nums.iter().max().copied())
    };
    if let Some((lo, hi)) = span(|l| l.new_no) {
        range_str(lo, hi)
    } else if let Some((lo, hi)) = span(|l| l.old_no) {
        format!("{} (old)", range_str(lo, hi))
    } else {
        String::new()
    }
}

/// Synthesize a hunk header for a subset of a hunk's lines (given as sorted indices).
fn synth_header(h: &Hunk, idx: &[usize]) -> String {
    let sel: Vec<&Line> = idx.iter().map(|&i| &h.lines[i]).collect();
    let old_n = sel.iter().filter(|l| l.old_no.is_some()).count() as u32;
    let new_n = sel.iter().filter(|l| l.new_no.is_some()).count() as u32;
    // Start line: first selected line's number, or (for a side with no lines) the
    // position just before the first selected line, as git does.
    let first = idx[0];
    let before = |f: fn(&Line) -> bool, start: u32| {
        start + h.lines[..first].iter().filter(|l| f(l)).count() as u32 - 1
    };
    let old_start = sel.iter().find_map(|l| l.old_no).unwrap_or_else(|| {
        before(|l| l.old_no.is_some(), h.old_start.max(1)).min(h.old_start + h.old_len)
    });
    let new_start = sel.iter().find_map(|l| l.new_no).unwrap_or_else(|| {
        before(|l| l.new_no.is_some(), h.new_start.max(1)).min(h.new_start + h.new_len)
    });
    let fmt = |s: u32, n: u32| {
        if n == 1 {
            s.to_string()
        } else {
            format!("{s},{n}")
        }
    };
    let section = h
        .header
        .strip_prefix("@@ ")
        .and_then(|r| r.find(" @@").map(|i| r[i + 3..].to_string()))
        .unwrap_or_default();
    format!(
        "@@ -{} +{} @@{}",
        fmt(old_start, old_n),
        fmt(new_start, new_n),
        section
    )
}

/// Header + body lines for one hunk, optionally restricted to selected indices.
fn hunk_block(h: &Hunk, only: Option<&[usize]>) -> (Vec<String>, String) {
    match only {
        None => {
            let refs: Vec<&Line> = h.lines.iter().collect();
            let mut v = vec![h.header.clone()];
            v.extend(h.lines.iter().map(render_line));
            (v, range_label(&refs))
        }
        Some(idx) => {
            // Keep a "\ No newline" marker whose preceding line is selected.
            let mut keep: Vec<usize> = idx.to_vec();
            for &i in idx {
                if h.lines.get(i + 1).map(|l| l.kind) == Some(LineKind::NoNewline) {
                    keep.push(i + 1);
                }
            }
            keep.sort_unstable();
            keep.dedup();
            let body: Vec<&Line> = keep.iter().map(|&i| &h.lines[i]).collect();
            let mut v = vec![synth_header(h, &keep)];
            v.extend(body.iter().map(|l| render_line(l)));
            (v, range_label(&body))
        }
    }
}

fn file_title(f: &FileDiff) -> String {
    match (&f.old_path, &f.new_path, f.status) {
        (Some(o), Some(n), Status::Renamed | Status::Copied) if o != n => format!("{o} -> {n}"),
        _ => f.path().to_string(),
    }
}

/// Build the Markdown snippet. Returns `None` when there is nothing to export.
pub fn snippet(
    ctx: &ExportContext,
    file: &FileDiff,
    scope: &Scope,
    prefix: Option<&str>,
) -> Option<Snippet> {
    let (blocks, ranges, what): (Vec<Vec<String>>, Vec<String>, &'static str) = match scope {
        Scope::File => {
            if file.hunks.is_empty() && !file.binary {
                return None;
            }
            let mut b = vec![];
            let mut r = vec![];
            for h in &file.hunks {
                let (lines, range) = hunk_block(h, None);
                b.push(lines);
                r.push(range);
            }
            (b, r, "file")
        }
        Scope::Hunk(i) => {
            let h = file.hunks.get(*i)?;
            let (lines, range) = hunk_block(h, None);
            (vec![lines], vec![range], "hunk")
        }
        Scope::Lines(sel) => {
            let mut hunks: Vec<usize> = sel.iter().map(|(h, _)| *h).collect();
            hunks.sort_unstable();
            hunks.dedup();
            let mut b = vec![];
            let mut r = vec![];
            for hi in hunks {
                let h = file.hunks.get(hi)?;
                let mut idx: Vec<usize> = sel
                    .iter()
                    .filter(|(x, l)| *x == hi && *l < h.lines.len())
                    .map(|(_, l)| *l)
                    .collect();
                idx.sort_unstable();
                idx.dedup();
                if idx.is_empty() {
                    continue;
                }
                let (lines, range) = hunk_block(h, Some(&idx));
                b.push(lines);
                r.push(range);
            }
            if b.is_empty() {
                return None;
            }
            (b, r, "lines")
        }
    };

    let range = ranges
        .iter()
        .filter(|r| !r.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = String::new();
    if let Some(p) = prefix.map(str::trim).filter(|p| !p.is_empty()) {
        out.push_str(p);
        out.push_str("\n\n");
    }
    out.push_str(&format!("**Comparison:** `{}`", ctx.label));
    if let Some(mb) = &ctx.merge_base {
        out.push_str(&format!(" (merge-base `{}`)", &mb[..mb.len().min(7)]));
    }
    out.push('\n');
    if let Some(c) = &ctx.commit {
        out.push_str(&format!(
            "**Commit:** `{}` \"{}\" ({}, {})\n",
            c.short,
            c.subject,
            c.author,
            relative_time(ctx.now, c.time)
        ));
    }
    out.push_str(&format!("**File:** `{}`", file_title(file)));
    if !range.is_empty() {
        let label = if range.contains("(old)") {
            "lines"
        } else {
            "new lines"
        };
        out.push_str(&format!(" ({label} {range})"));
    }
    out.push_str("\n\n");

    if file.binary {
        out.push_str("_Binary file changed; no textual diff available._\n");
    } else {
        let body = blocks
            .iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        let fence = fence_for(&body);
        out.push_str(&format!("{fence}diff\n{body}\n{fence}\n"));
    }
    Some(Snippet {
        text: out,
        range,
        what,
    })
}

/// Prompt sent to an explain command: the instruction followed by the same snippet
/// that Copy for AI produces (without a prompt prefix).
pub fn explain_prompt(snippet_text: &str) -> String {
    format!("{EXPLAIN_INSTRUCTION}\n\n{snippet_text}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse::parse_patch;

    const PATCH: &str = "diff --git a/src/auth/session.rs b/src/auth/session.rs\n--- a/src/auth/session.rs\n+++ b/src/auth/session.rs\n@@ -10,4 +12,5 @@ fn refresh()\n   let ttl = cfg.ttl;\n-  if now > exp {\n+  if now >= exp - SKEW {\n+  // margin\n   return refresh(tok);\n@@ -40,2 +45,2 @@\n x\n-y\n+z\n";

    fn file() -> FileDiff {
        parse_patch(PATCH).remove(0)
    }

    fn ctx() -> ExportContext {
        ExportContext {
            label: "main...feature/auth".into(),
            merge_base: Some("a1b2c3d4e5".into()),
            ..Default::default()
        }
    }

    #[test]
    fn hunk_snippet_has_all_parts_in_order() {
        let s = snippet(&ctx(), &file(), &Scope::Hunk(0), Some("Explain this:")).unwrap();
        assert_eq!(s.what, "hunk");
        assert_eq!(s.range, "12-15");
        let t = &s.text;
        let pos = |needle: &str| {
            t.find(needle)
                .unwrap_or_else(|| panic!("missing {needle} in\n{t}"))
        };
        assert!(pos("Explain this:") < pos("main...feature/auth"));
        assert!(pos("main...feature/auth") < pos("src/auth/session.rs"));
        assert!(pos("src/auth/session.rs") < pos("```diff"));
        assert!(t.contains("(merge-base `a1b2c3d`)"));
        assert!(t.contains("(new lines 12-15)"));
        assert!(t.contains("@@ -10,4 +12,5 @@ fn refresh()\n"));
        assert!(t.contains("-  if now > exp {\n+  if now >= exp - SKEW {"));
        assert!(t.ends_with("```\n"));
    }

    #[test]
    fn no_prefix_means_snippet_starts_with_comparison() {
        let s = snippet(&ctx(), &file(), &Scope::Hunk(0), None).unwrap();
        assert!(s.text.starts_with("**Comparison:**"));
        let s = snippet(&ctx(), &file(), &Scope::Hunk(0), Some("   ")).unwrap();
        assert!(s.text.starts_with("**Comparison:**"));
    }

    #[test]
    fn commit_context_has_sha_subject_author_and_age() {
        let mut c = ctx();
        c.label = "commit abc1234".into();
        c.merge_base = None;
        c.now = 1_000_000;
        c.commit = Some(CommitInfo {
            sha: "abc1234ffff".into(),
            short: "abc1234".into(),
            author: "Jane".into(),
            time: 1_000_000 - 2 * 86_400,
            subject: "Fix token expiry".into(),
        });
        let t = snippet(&c, &file(), &Scope::Hunk(0), None).unwrap().text;
        assert!(t.contains("`commit abc1234`"));
        assert!(t.contains("**Commit:** `abc1234` \"Fix token expiry\" (Jane, 2d ago)"));
    }

    #[test]
    fn visual_range_synthesizes_header() {
        // Select "-if now > exp" and "+if now >= ..." (indices 1 and 2).
        let s = snippet(&ctx(), &file(), &Scope::Lines(vec![(0, 1), (0, 2)]), None).unwrap();
        assert_eq!(s.what, "lines");
        assert_eq!(s.range, "13");
        assert!(
            s.text.contains("@@ -11 +13 @@ fn refresh()\n"),
            "{}",
            s.text
        );
        assert!(
            s.text
                .contains("-  if now > exp {\n+  if now >= exp - SKEW {\n```")
        );
        assert!(!s.text.contains("let ttl"));
    }

    #[test]
    fn visual_range_with_context_counts_both_sides() {
        let s = snippet(
            &ctx(),
            &file(),
            &Scope::Lines(vec![(0, 0), (0, 1), (0, 2), (0, 3)]),
            None,
        )
        .unwrap();
        // context(10/12) del(11) add(13) add(14) -> old 2 lines from 10, new 3 lines from 12
        assert!(s.text.contains("@@ -10,2 +12,3 @@"), "{}", s.text);
        assert_eq!(s.range, "12-14");
    }

    #[test]
    fn pure_addition_header_uses_position_before() {
        // Only the "+// margin" line (index 3).
        let s = snippet(&ctx(), &file(), &Scope::Lines(vec![(0, 3)]), None).unwrap();
        assert!(s.text.contains("@@ -11,0 +14 @@"), "{}", s.text);
    }

    #[test]
    fn range_spanning_hunks_has_one_header_each() {
        let sel = vec![(0, 2), (1, 1), (1, 2)];
        let s = snippet(&ctx(), &file(), &Scope::Lines(sel), None).unwrap();
        assert_eq!(s.text.matches("\n@@ ").count(), 2);
        assert_eq!(s.range, "13, 46");
        assert!(s.text.contains("-y\n+z"));
    }

    #[test]
    fn deleted_only_selection_uses_old_numbers() {
        let s = snippet(&ctx(), &file(), &Scope::Lines(vec![(0, 1)]), None).unwrap();
        assert_eq!(s.range, "11 (old)");
        assert!(s.text.contains("(lines 11 (old))"), "{}", s.text);
    }

    #[test]
    fn whole_file_includes_every_hunk() {
        let s = snippet(&ctx(), &file(), &Scope::File, None).unwrap();
        assert_eq!(s.what, "file");
        assert_eq!(s.text.matches("\n@@ ").count(), 2);
        assert_eq!(s.range, "12-15, 45-46");
    }

    #[test]
    fn fence_grows_past_inner_backticks() {
        assert_eq!(fence_for("no ticks"), "```");
        assert_eq!(fence_for("a ``` b"), "````");
        assert_eq!(fence_for("`````x"), "``````");
        let p = "diff --git a/r.md b/r.md\n--- a/r.md\n+++ b/r.md\n@@ -1 +1 @@\n-old\n+```rust\n";
        let f = parse_patch(p).remove(0);
        let t = snippet(&ctx(), &f, &Scope::Hunk(0), None).unwrap().text;
        assert!(t.contains("````diff\n"), "{t}");
        assert!(t.trim_end().ends_with("````"));
    }

    #[test]
    fn no_newline_marker_travels_with_its_line() {
        let p = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n";
        let f = parse_patch(p).remove(0);
        let t = snippet(&ctx(), &f, &Scope::Lines(vec![(0, 0)]), None)
            .unwrap()
            .text;
        assert!(t.contains("-a\n\\ No newline at end of file\n```"), "{t}");
    }

    #[test]
    fn empty_or_invalid_scopes_return_none() {
        let f = FileDiff::empty("x");
        assert!(snippet(&ctx(), &f, &Scope::File, None).is_none());
        assert!(snippet(&ctx(), &file(), &Scope::Hunk(9), None).is_none());
        assert!(snippet(&ctx(), &file(), &Scope::Lines(vec![]), None).is_none());
    }

    #[test]
    fn binary_files_get_a_note_instead_of_a_fence() {
        let mut f = FileDiff::empty("logo.png");
        f.binary = true;
        let t = snippet(&ctx(), &f, &Scope::File, None).unwrap().text;
        assert!(t.contains("Binary file changed"));
        assert!(!t.contains("```"));
    }

    #[test]
    fn rename_title_shows_both_paths() {
        let mut f = file();
        f.status = Status::Renamed;
        f.old_path = Some("old.rs".into());
        f.new_path = Some("new.rs".into());
        let t = snippet(&ctx(), &f, &Scope::Hunk(0), None).unwrap().text;
        assert!(t.contains("`old.rs -> new.rs`"));
    }

    #[test]
    fn explain_prompt_embeds_the_copy_snippet() {
        let s = snippet(&ctx(), &file(), &Scope::Hunk(0), None).unwrap();
        let p = explain_prompt(&s.text);
        assert!(p.starts_with(EXPLAIN_INSTRUCTION));
        assert!(p.ends_with(&s.text));
    }
}
