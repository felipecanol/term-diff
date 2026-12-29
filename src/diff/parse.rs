//! Parsers for unified patches and for `git diff --raw -z --numstat` output.
use super::model::*;

/// Undo git's C-style quoting (`"a\tb"`), returning raw text unchanged when unquoted.
pub fn unquote(s: &str) -> String {
    let s = s.trim_end_matches(['\t']);
    if !(s.len() >= 2 && s.starts_with('"') && s.ends_with('"')) {
        return s.to_string();
    }
    let b = &s.as_bytes()[1..s.len() - 1];
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            i += 1;
            match b[i] {
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                b'r' => out.push(b'\r'),
                b'"' => out.push(b'"'),
                b'\\' => out.push(b'\\'),
                d @ b'0'..=b'7' => {
                    let mut v = (d - b'0') as u32;
                    let mut n = 1;
                    while n < 3 && i + 1 < b.len() && (b'0'..=b'7').contains(&b[i + 1]) {
                        i += 1;
                        v = v * 8 + (b[i] - b'0') as u32;
                        n += 1;
                    }
                    out.push(v as u8);
                }
                other => out.push(other),
            }
        } else {
            out.push(b[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn strip_prefix_path(p: &str) -> String {
    let p = unquote(p);
    if p == "/dev/null" {
        return p;
    }
    p.strip_prefix("a/")
        .or_else(|| p.strip_prefix("b/"))
        .unwrap_or(&p)
        .to_string()
}

/// Split `a/<old> b/<new>` from a `diff --git` line when no better source exists.
fn split_git_header(rest: &str) -> (String, String) {
    if rest.starts_with('"') {
        // Quoted first path: find the closing quote.
        let bytes = rest.as_bytes();
        let mut i = 1;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                break;
            }
            i += 1;
        }
        let first = &rest[..(i + 1).min(rest.len())];
        let second = rest[(i + 1).min(rest.len())..].trim_start();
        return (strip_prefix_path(first), strip_prefix_path(second));
    }
    // Same-path case: "a/P b/P"
    let len = rest.len();
    if len >= 4 && (len - 4).is_multiple_of(2) {
        let n = (len - 4) / 2;
        if rest.is_char_boundary(2 + n) && rest.is_char_boundary(len - n) {
            let left = &rest[2..2 + n];
            let right = &rest[len - n..];
            if rest.starts_with("a/") && left == right && &rest[2 + n..len - n] == " b/" {
                return (left.to_string(), right.to_string());
            }
        }
    }
    match rest.find(" b/") {
        Some(i) => (
            strip_prefix_path(&rest[..i]),
            strip_prefix_path(&rest[i + 1..]),
        ),
        None => (rest.to_string(), rest.to_string()),
    }
}

fn parse_range(s: &str) -> (u32, u32) {
    let s = s.trim_start_matches(['-', '+']);
    let mut it = s.splitn(2, ',');
    let start = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let len = it.next().and_then(|x| x.parse().ok()).unwrap_or(1);
    (start, len)
}

/// Parse `@@ -a,b +c,d @@ section`. Returns (old_start, old_len, new_start, new_len).
fn parse_hunk_header(h: &str) -> Option<(u32, u32, u32, u32)> {
    let rest = h.strip_prefix("@@ ")?;
    let end = rest.find(" @@")?;
    let mut parts = rest[..end].split(' ');
    let (os, ol) = parse_range(parts.next()?);
    let (ns, nl) = parse_range(parts.next()?);
    Some((os, ol, ns, nl))
}

/// Parse a (possibly multi-file) unified patch as produced by `git diff`.
pub fn parse_patch(patch: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut cur: Option<FileDiff> = None;
    let mut hunk: Option<Hunk> = None;
    let (mut old_no, mut new_no) = (0u32, 0u32);
    let (mut old_mode, mut new_mode): (Option<String>, Option<String>) = (None, None);

    fn finish_hunk(cur: &mut Option<FileDiff>, hunk: &mut Option<Hunk>) {
        if let (Some(f), Some(h)) = (cur.as_mut(), hunk.take()) {
            f.hunks.push(h);
        }
    }

    let patch = patch.strip_suffix('\n').unwrap_or(patch);
    if patch.is_empty() {
        return files;
    }
    for raw in patch.split('\n') {
        let line = raw;

        // Inside a hunk, consume body lines first (a body line may start with "--- ").
        if let Some(h) = hunk.as_mut() {
            let consumed_old = h.lines.iter().filter(|l| l.old_no.is_some()).count() as u32;
            let consumed_new = h.lines.iter().filter(|l| l.new_no.is_some()).count() as u32;
            let complete = consumed_old >= h.old_len && consumed_new >= h.new_len;
            let first = line.as_bytes().first().copied();
            if first == Some(b'\\') {
                h.lines.push(Line {
                    kind: LineKind::NoNewline,
                    old_no: None,
                    new_no: None,
                    text: line.trim_start_matches('\\').trim().to_string(),
                });
                continue;
            }
            if !complete {
                match first {
                    Some(b'+') => {
                        h.lines.push(Line {
                            kind: LineKind::Add,
                            old_no: None,
                            new_no: Some(new_no),
                            text: line[1..].to_string(),
                        });
                        new_no += 1;
                        continue;
                    }
                    Some(b'-') => {
                        h.lines.push(Line {
                            kind: LineKind::Del,
                            old_no: Some(old_no),
                            new_no: None,
                            text: line[1..].to_string(),
                        });
                        old_no += 1;
                        continue;
                    }
                    Some(b' ') | None => {
                        // A blank context line may lose its leading space in some tools.
                        h.lines.push(Line {
                            kind: LineKind::Context,
                            old_no: Some(old_no),
                            new_no: Some(new_no),
                            text: line.get(1..).unwrap_or("").to_string(),
                        });
                        old_no += 1;
                        new_no += 1;
                        continue;
                    }
                    _ => {}
                }
            }
        }

        if let Some(rest) = line.strip_prefix("diff --git ") {
            finish_hunk(&mut cur, &mut hunk);
            if let Some(f) = cur.take() {
                files.push(f);
            }
            let (a, b) = split_git_header(rest);
            let mut f = FileDiff::empty(&b);
            f.old_path = Some(a);
            f.new_path = Some(b);
            cur = Some(f);
            old_mode = None;
            new_mode = None;
            continue;
        }
        let Some(f) = cur.as_mut() else { continue };

        if line.starts_with("@@ ") {
            finish_hunk(&mut cur, &mut hunk);
            if let Some((os, ol, ns, nl)) = parse_hunk_header(line) {
                old_no = os;
                new_no = ns;
                hunk = Some(Hunk {
                    header: line.to_string(),
                    old_start: os,
                    old_len: ol,
                    new_start: ns,
                    new_len: nl,
                    lines: vec![],
                });
            }
            continue;
        }
        if let Some(m) = line.strip_prefix("new file mode ") {
            f.status = Status::Added;
            f.old_path = None;
            new_mode = Some(m.to_string());
        } else if let Some(m) = line.strip_prefix("deleted file mode ") {
            f.status = Status::Deleted;
            f.new_path = None;
            old_mode = Some(m.to_string());
        } else if let Some(m) = line.strip_prefix("old mode ") {
            old_mode = Some(m.to_string());
        } else if let Some(m) = line.strip_prefix("new mode ") {
            new_mode = Some(m.to_string());
        } else if let Some(p) = line.strip_prefix("rename from ") {
            f.status = Status::Renamed;
            f.old_path = Some(unquote(p));
        } else if let Some(p) = line.strip_prefix("rename to ") {
            f.status = Status::Renamed;
            f.new_path = Some(unquote(p));
        } else if let Some(p) = line.strip_prefix("copy from ") {
            f.status = Status::Copied;
            f.old_path = Some(unquote(p));
        } else if let Some(p) = line.strip_prefix("copy to ") {
            f.status = Status::Copied;
            f.new_path = Some(unquote(p));
        } else if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
            f.binary = true;
        } else if let Some(p) = line.strip_prefix("--- ") {
            let p = strip_prefix_path(p);
            if p != "/dev/null" {
                f.old_path = Some(p);
            }
        } else if let Some(p) = line.strip_prefix("+++ ") {
            let p = strip_prefix_path(p);
            if p != "/dev/null" {
                f.new_path = Some(p);
            }
        }
        if let (Some(o), Some(n)) = (&old_mode, &new_mode)
            && o != n
            && f.status != Status::Added
            && f.status != Status::Deleted
        {
            f.mode_change = Some((o.clone(), n.clone()));
        }
    }
    finish_hunk(&mut cur, &mut hunk);
    if let Some(f) = cur.take() {
        files.push(f);
    }
    files
}

/// Parse the combined output of `git diff --raw -z --numstat` into file entries.
pub fn parse_raw_numstat(out: &str) -> Vec<FileEntry> {
    let mut tokens = out.split('\0').peekable();
    let mut entries: Vec<FileEntry> = Vec::new();
    type StatRow = (Option<u32>, Option<u32>, bool, Option<String>, String);
    let mut stats: Vec<StatRow> = Vec::new();

    while let Some(tok) = tokens.next() {
        if tok.is_empty() {
            continue;
        }
        if let Some(meta) = tok.strip_prefix(':') {
            // ":old_mode new_mode old_sha new_sha STATUS"
            let status_field = meta.split(' ').nth(4).unwrap_or("M");
            let letter = status_field.chars().next().unwrap_or('M');
            let status = Status::from_letter(letter);
            let first = tokens.next().unwrap_or("").to_string();
            let (old_path, path) = if matches!(status, Status::Renamed | Status::Copied) {
                let second = tokens.next().unwrap_or("").to_string();
                (Some(first), second)
            } else {
                (None, first)
            };
            entries.push(FileEntry {
                status,
                path,
                old_path,
                added: None,
                deleted: None,
                binary: false,
                untracked: false,
            });
        } else if tok.matches('\t').count() >= 2 {
            let mut parts = tok.splitn(3, '\t');
            let a = parts.next().unwrap_or("");
            let d = parts.next().unwrap_or("");
            let p = parts.next().unwrap_or("");
            let binary = a == "-" && d == "-";
            let (old, path) = if p.is_empty() {
                let o = tokens.next().unwrap_or("").to_string();
                let n = tokens.next().unwrap_or("").to_string();
                (Some(o), n)
            } else {
                (None, p.to_string())
            };
            stats.push((a.parse().ok(), d.parse().ok(), binary, old, path));
        }
    }
    for e in entries.iter_mut() {
        if let Some((a, d, bin, _, _)) = stats.iter().find(|s| s.4 == e.path) {
            e.added = *a;
            e.deleted = *d;
            e.binary = *bin;
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = "diff --git a/src/a.rs b/src/a.rs\nindex 111..222 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,4 @@ fn main()\n keep\n-old\n+new\n+extra\n tail\n@@ -20,2 +21,2 @@\n x\n-y\n+z\n";

    #[test]
    fn parses_hunks_and_numbers() {
        let f = parse_patch(SIMPLE);
        assert_eq!(f.len(), 1);
        let f = &f[0];
        assert_eq!(f.path(), "src/a.rs");
        assert_eq!(f.status, Status::Modified);
        assert_eq!(f.hunks.len(), 2);
        let h = &f.hunks[0];
        assert_eq!(
            (h.old_start, h.old_len, h.new_start, h.new_len),
            (1, 3, 1, 4)
        );
        assert_eq!(h.header, "@@ -1,3 +1,4 @@ fn main()");
        assert_eq!(h.lines.len(), 5);
        assert_eq!(h.lines[1].kind, LineKind::Del);
        assert_eq!((h.lines[1].old_no, h.lines[1].new_no), (Some(2), None));
        assert_eq!((h.lines[2].old_no, h.lines[2].new_no), (None, Some(2)));
        assert_eq!((h.lines[4].old_no, h.lines[4].new_no), (Some(3), Some(4)));
        assert_eq!((f.added(), f.deleted()), (3, 2));
        assert_eq!(f.hunks[1].lines[0].new_no, Some(21));
    }

    #[test]
    fn no_newline_marker() {
        let p = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n";
        let f = &parse_patch(p)[0];
        let l = &f.hunks[0].lines;
        assert_eq!(l.len(), 3);
        assert_eq!(l[1].kind, LineKind::NoNewline);
        assert_eq!(l[2].kind, LineKind::Add);
    }

    #[test]
    fn body_line_starting_with_dashes_is_not_a_header() {
        // Deleted line whose content is "-- x" appears as "--- x".
        let p = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,2 +1,1 @@\n--- x\n keep\n";
        let f = &parse_patch(p)[0];
        assert_eq!(f.hunks[0].lines[0].kind, LineKind::Del);
        assert_eq!(f.hunks[0].lines[0].text, "-- x");
        assert_eq!(f.path(), "f");
    }

    #[test]
    fn rename_with_changes() {
        let p = "diff --git a/old.rs b/new.rs\nsimilarity index 80%\nrename from old.rs\nrename to new.rs\nindex 1..2 100644\n--- a/old.rs\n+++ b/new.rs\n@@ -1 +1,2 @@\n a\n+b\n";
        let f = &parse_patch(p)[0];
        assert_eq!(f.status, Status::Renamed);
        assert_eq!(f.old_path.as_deref(), Some("old.rs"));
        assert_eq!(f.new_path.as_deref(), Some("new.rs"));
        assert_eq!(f.added(), 1);
    }

    #[test]
    fn pure_rename_has_no_hunks() {
        let p = "diff --git a/a b/b\nsimilarity index 100%\nrename from a\nrename to b\n";
        let f = &parse_patch(p)[0];
        assert_eq!(f.status, Status::Renamed);
        assert!(f.hunks.is_empty());
    }

    #[test]
    fn mode_only_change() {
        let p = "diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n";
        let f = &parse_patch(p)[0];
        assert_eq!(f.mode_change, Some(("100644".into(), "100755".into())));
        assert!(f.hunks.is_empty());
        assert_eq!(f.path(), "run.sh");
    }

    #[test]
    fn binary_marker() {
        let p = "diff --git a/i.png b/i.png\nindex 1..2 100644\nBinary files a/i.png and b/i.png differ\n";
        let f = &parse_patch(p)[0];
        assert!(f.binary);
        assert!(f.hunks.is_empty());
    }

    #[test]
    fn new_and_deleted_files() {
        let p = "diff --git a/n b/n\nnew file mode 100644\nindex 0..1\n--- /dev/null\n+++ b/n\n@@ -0,0 +1 @@\n+hi\ndiff --git a/d b/d\ndeleted file mode 100644\nindex 1..0\n--- a/d\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n";
        let f = parse_patch(p);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].status, Status::Added);
        assert_eq!(f[0].path(), "n");
        assert_eq!(f[1].status, Status::Deleted);
        assert_eq!(f[1].path(), "d");
    }

    #[test]
    fn paths_with_spaces_and_unicode() {
        let p = "diff --git a/my dir/ñandú file.txt b/my dir/ñandú file.txt\nindex 1..2 100644\n--- a/my dir/ñandú file.txt\n+++ b/my dir/ñandú file.txt\n@@ -1 +1 @@\n-a\n+b\n";
        assert_eq!(parse_patch(p)[0].path(), "my dir/ñandú file.txt");
        // Header-only (no ---/+++): relies on the same-path split.
        let p2 = "diff --git a/my dir/x y.sh b/my dir/x y.sh\nold mode 100644\nnew mode 100755\n";
        assert_eq!(parse_patch(p2)[0].path(), "my dir/x y.sh");
    }

    #[test]
    fn unquote_handles_escapes() {
        assert_eq!(unquote("\"a\\tb\""), "a\tb");
        assert_eq!(unquote("\"\\303\\261\""), "ñ");
        assert_eq!(unquote("plain"), "plain");
    }

    #[test]
    fn empty_and_garbage_input() {
        assert!(parse_patch("").is_empty());
        assert!(parse_patch("hello\nworld\n").is_empty());
    }

    #[test]
    fn raw_numstat_basic() {
        let out = ":000000 100644 0000000 8ba3a16 A\0add.txt\0:100644 100644 6c612ad b02020b M\0img.png\0:100644 100644 587be6b 587be6b R100\0old.rs\0new.rs\0:100644 100644 de98044 7be73ce M\0sp ace.txt\0\
1\t0\tadd.txt\0-\t-\timg.png\x000\t0\t\0old.rs\0new.rs\x001\t1\tsp ace.txt\0";
        let e = parse_raw_numstat(out);
        assert_eq!(e.len(), 4);
        assert_eq!(
            (e[0].status, e[0].path.as_str(), e[0].added),
            (Status::Added, "add.txt", Some(1))
        );
        assert!(e[1].binary);
        assert_eq!(e[1].added, None);
        assert_eq!(e[2].status, Status::Renamed);
        assert_eq!(e[2].old_path.as_deref(), Some("old.rs"));
        assert_eq!(e[2].label(), "old.rs -> new.rs");
        assert_eq!(e[3].path, "sp ace.txt");
        assert_eq!((e[3].added, e[3].deleted), (Some(1), Some(1)));
    }
}
