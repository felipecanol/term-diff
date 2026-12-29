//! Loading file lists and per-file patches for a resolved comparison.
use super::comparison::{Comparison, Resolved};
use super::{Repo, Result};
use crate::diff::model::*;
use crate::diff::parse::{parse_patch, parse_raw_numstat};
use std::path::Path;

pub const MAX_PATCH_LINES: usize = 5_000;
pub const MAX_PATCH_BYTES: usize = 1_048_576;
/// Bytes inspected for NUL when deciding whether a file is binary.
const BINARY_SNIFF: usize = 8_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffOpts {
    pub ignore_whitespace: bool,
    pub max_lines: usize,
    pub max_bytes: usize,
}

impl Default for DiffOpts {
    fn default() -> Self {
        DiffOpts {
            ignore_whitespace: false,
            max_lines: MAX_PATCH_LINES,
            max_bytes: MAX_PATCH_BYTES,
        }
    }
}

impl DiffOpts {
    pub fn unlimited(self) -> Self {
        DiffOpts {
            max_lines: usize::MAX,
            max_bytes: usize::MAX / 2,
            ..self
        }
    }
}

fn base_args(sub: &[&str], opts: DiffOpts, r: &Resolved) -> Vec<String> {
    let mut a: Vec<String> = vec!["diff".into()];
    a.extend(sub.iter().map(|s| s.to_string()));
    a.extend(
        [
            "--no-color",
            "--no-ext-diff",
            "-M",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ]
        .map(String::from),
    );
    if opts.ignore_whitespace {
        a.push("-w".into());
    }
    a.extend(r.diff_revs.iter().cloned());
    a
}

pub fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_SNIFF).any(|&b| b == 0)
}

fn count_lines(bytes: &[u8]) -> u32 {
    if bytes.is_empty() {
        return 0;
    }
    let n = bytes.iter().filter(|&&b| b == b'\n').count() as u32;
    if bytes.last() == Some(&b'\n') {
        n
    } else {
        n + 1
    }
}

/// List changed files (with stats) for a comparison. Untracked files are included in
/// working-tree mode, marked as added.
pub fn list_files(repo: &Repo, r: &Resolved, opts: DiffOpts) -> Result<Vec<FileEntry>> {
    // Always list without `-w` so whitespace-only files stay visible (with zero counts).
    let plain = DiffOpts {
        ignore_whitespace: false,
        ..opts
    };
    let out = repo.run_owned(&base_args(&["--raw", "-z", "--numstat"], plain, r))?;
    let mut entries = parse_raw_numstat(&out);
    if opts.ignore_whitespace {
        let out = repo.run_owned(&base_args(&["--raw", "-z", "--numstat"], opts, r))?;
        let ws = parse_raw_numstat(&out);
        for e in entries.iter_mut().filter(|e| !e.binary) {
            let (a, d) = ws
                .iter()
                .find(|w| w.path == e.path)
                .map(|w| (w.added, w.deleted))
                .unwrap_or((Some(0), Some(0)));
            e.added = a;
            e.deleted = d;
        }
    }

    if r.cmp == Comparison::WorkingTree {
        let out = repo.run(&["ls-files", "--others", "--exclude-standard", "-z"])?;
        for path in out.split('\0').filter(|p| !p.is_empty()) {
            let full = repo.root.join(path);
            let meta = std::fs::metadata(&full);
            let (added, binary) = match meta {
                Ok(m) if m.is_file() && (m.len() as usize) <= MAX_PATCH_BYTES => {
                    let bytes = std::fs::read(&full).unwrap_or_default();
                    if is_binary(&bytes) {
                        (None, true)
                    } else {
                        (Some(count_lines(&bytes)), false)
                    }
                }
                Ok(m) if m.is_file() => {
                    let head = read_head(&full, BINARY_SNIFF);
                    (None, is_binary(&head))
                }
                _ => (None, false),
            };
            entries.push(FileEntry {
                status: Status::Added,
                path: path.to_string(),
                old_path: None,
                added,
                deleted: if binary { None } else { Some(0) },
                binary,
                untracked: true,
            });
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
    }
    Ok(entries)
}

fn read_head(path: &Path, n: usize) -> Vec<u8> {
    use std::io::Read;
    let mut buf = Vec::new();
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(n as u64).read_to_end(&mut buf);
    }
    buf
}

/// Keep at most `max_lines` body lines in total, dropping later hunks.
/// Returns true when anything was cut.
pub fn apply_line_cap(f: &mut FileDiff, max_lines: usize) -> bool {
    let mut budget = max_lines;
    let mut cut = false;
    let mut keep = 0;
    for h in f.hunks.iter_mut() {
        if budget == 0 {
            cut = true;
            break;
        }
        if h.lines.len() > budget {
            h.lines.truncate(budget);
            budget = 0;
            cut = true;
        } else {
            budget -= h.lines.len();
        }
        keep += 1;
    }
    f.hunks.truncate(keep);
    if cut {
        f.truncated = true;
    }
    cut
}

/// Build an all-added diff for an untracked file.
pub fn synthesize_untracked(path: &str, bytes: &[u8], total_len: Option<u64>) -> FileDiff {
    let mut f = FileDiff::empty(path);
    f.status = Status::Added;
    f.old_path = None;
    if is_binary(bytes) {
        f.binary = true;
        f.binary_sizes = Some((None, total_len.or(Some(bytes.len() as u64))));
        return f;
    }
    let text = String::from_utf8_lossy(bytes);
    if text.is_empty() {
        return f;
    }
    let ends_nl = text.ends_with('\n');
    let body = text.strip_suffix('\n').unwrap_or(&text);
    let mut lines: Vec<Line> = body
        .split('\n')
        .enumerate()
        .map(|(i, t)| Line {
            kind: LineKind::Add,
            old_no: None,
            new_no: Some(i as u32 + 1),
            text: t.trim_end_matches('\r').to_string() + if t.ends_with('\r') { "\r" } else { "" },
        })
        .collect();
    let n = lines.len() as u32;
    if !ends_nl {
        lines.push(Line {
            kind: LineKind::NoNewline,
            old_no: None,
            new_no: None,
            text: "No newline at end of file".into(),
        });
    }
    f.hunks.push(Hunk {
        header: format!("@@ -0,0 +1,{n} @@"),
        old_start: 0,
        old_len: 0,
        new_start: 1,
        new_len: n,
        lines,
    });
    f
}

/// Sizes (old, new) of a binary file for display.
pub fn binary_sizes(repo: &Repo, r: &Resolved, e: &FileEntry) -> (Option<u64>, Option<u64>) {
    let old_path = e.old_path.as_deref().unwrap_or(&e.path);
    let old = match (&r.old_rev, e.status) {
        (_, Status::Added) => None,
        (Some(rev), _) => repo.blob_size(rev, old_path),
        (None, _) => None,
    };
    let new = match (&r.new_rev, e.status) {
        (_, Status::Deleted) => None,
        (Some(rev), _) => repo.blob_size(rev, &e.path),
        (None, _) => std::fs::metadata(repo.root.join(&e.path))
            .ok()
            .map(|m| m.len()),
    };
    (old, new)
}

/// Load the diff of one file, applying truncation limits from `opts`.
pub fn load_patch(repo: &Repo, r: &Resolved, e: &FileEntry, opts: DiffOpts) -> Result<FileDiff> {
    if e.untracked {
        let full = repo.root.join(&e.path);
        let len = std::fs::metadata(&full).ok().map(|m| m.len());
        let cap = opts.max_bytes.min(usize::MAX / 2);
        let bytes = if (len.unwrap_or(0) as usize) > cap {
            read_head(&full, cap)
        } else {
            std::fs::read(&full).map_err(|er| super::GitError::Io(format!("{}: {er}", e.path)))?
        };
        let mut f = synthesize_untracked(&e.path, &bytes, len);
        if (len.unwrap_or(0) as usize) > cap && !f.binary {
            f.truncated = true;
        }
        apply_line_cap(&mut f, opts.max_lines);
        return Ok(f);
    }

    let mut args = base_args(&["-p"], opts, r);
    args.push("--".into());
    if let Some(o) = &e.old_path {
        args.push(o.clone());
    }
    args.push(e.path.clone());
    let (bytes, exceeded) = repo.run_limited(&args, opts.max_bytes)?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if exceeded {
        // Drop a trailing partial line.
        match text.rfind('\n') {
            Some(i) => text.truncate(i + 1),
            None => text.clear(),
        }
    }
    let mut f = parse_patch(&text).into_iter().next().unwrap_or_else(|| {
        let mut f = FileDiff::empty(&e.path);
        f.status = e.status;
        f
    });
    if exceeded {
        f.truncated = true;
    }
    apply_line_cap(&mut f, opts.max_lines);
    if f.binary || e.binary {
        f.binary = true;
        f.binary_sizes = Some(binary_sizes(repo, r, e));
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untracked_text_is_all_added() {
        let f = synthesize_untracked("n.txt", b"a\nb\n", None);
        assert_eq!(f.status, Status::Added);
        assert_eq!(f.added(), 2);
        assert_eq!(f.hunks[0].header, "@@ -0,0 +1,2 @@");
        assert_eq!(f.hunks[0].lines[1].new_no, Some(2));
        assert_eq!(f.hunks[0].lines.len(), 2);
    }

    #[test]
    fn untracked_without_trailing_newline_gets_marker() {
        let f = synthesize_untracked("n", b"a\nb", None);
        let l = &f.hunks[0].lines;
        assert_eq!(l.len(), 3);
        assert_eq!(l[2].kind, LineKind::NoNewline);
    }

    #[test]
    fn untracked_binary_and_empty() {
        let f = synthesize_untracked("b", b"ab\0cd", Some(5));
        assert!(f.binary);
        assert_eq!(f.binary_sizes, Some((None, Some(5))));
        let f = synthesize_untracked("e", b"", None);
        assert!(f.hunks.is_empty() && !f.binary);
    }

    #[test]
    fn line_cap_truncates_and_flags() {
        let mut f = synthesize_untracked("n", "x\n".repeat(10).as_bytes(), None);
        assert!(!apply_line_cap(&mut f, 100));
        assert!(!f.truncated);
        assert!(apply_line_cap(&mut f, 4));
        assert!(f.truncated);
        assert_eq!(f.hunks[0].lines.len(), 4);
    }

    #[test]
    fn line_cap_drops_later_hunks() {
        let p =
            "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+b\n@@ -10 +10 @@\n-c\n+d\n";
        let mut f = parse_patch(p).remove(0);
        assert_eq!(f.hunks.len(), 2);
        assert!(apply_line_cap(&mut f, 2));
        assert_eq!(f.hunks.len(), 1);
    }
}
