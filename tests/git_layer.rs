#![allow(dead_code)]
mod common;
use common::TestRepo;
use std::process::Command;
use term_diff::diff::model::*;
use term_diff::git::comparison::*;
use term_diff::git::load::*;
use term_diff::git::log::*;
use term_diff::git::refs::*;
use term_diff::git::*;

fn repo(r: &TestRepo) -> Repo {
    Repo::discover(r.path()).unwrap()
}

fn files(r: &TestRepo, cmp: Comparison) -> (Resolved, Vec<FileEntry>) {
    let repo = repo(r);
    let res = Resolved::new(&repo, cmp).unwrap();
    let e = list_files(&repo, &res, DiffOpts::default()).unwrap();
    (res, e)
}

#[test]
fn binary_outside_repo_exits_nonzero_with_message() {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_term_diff"))
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("not a Git repository"), "stderr was: {err}");
}

#[test]
fn binary_with_bad_ref_names_the_ref() {
    let r = TestRepo::new();
    r.commit("one", &[("a", "1\n")]);
    let out = Command::new(env!("CARGO_BIN_EXE_term_diff"))
        .arg("no-such-ref")
        .current_dir(r.path())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no-such-ref"));
}

#[test]
fn discover_fails_outside_repo() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        Repo::discover(dir.path()),
        Err(GitError::NotARepo(_))
    ));
}

#[test]
fn working_tree_has_staged_unstaged_untracked() {
    let r = TestRepo::new();
    r.commit("base", &[("tracked.txt", "a\nb\n"), ("staged.txt", "x\n")]);
    r.write("staged.txt", "x\ny\n");
    r.git(&["add", "staged.txt"]);
    r.write("tracked.txt", "a\nB\n");
    r.write("new file.txt", "hello\n");
    let (_, e) = files(&r, Comparison::WorkingTree);
    let by = |p: &str| {
        e.iter()
            .find(|x| x.path == p)
            .unwrap_or_else(|| panic!("missing {p}: {e:?}"))
    };
    assert_eq!(by("tracked.txt").status, Status::Modified);
    assert_eq!(by("staged.txt").added, Some(1));
    let u = by("new file.txt");
    assert!(u.untracked);
    assert_eq!((u.status, u.added), (Status::Added, Some(1)));
}

#[test]
fn clean_working_tree_is_empty() {
    let r = TestRepo::new();
    r.commit("base", &[("a", "1\n")]);
    assert!(files(&r, Comparison::WorkingTree).1.is_empty());
}

#[test]
fn untracked_text_and_binary_patches() {
    let r = TestRepo::new();
    r.commit("base", &[("a", "1\n")]);
    r.write("u.txt", "one\ntwo\n");
    r.write_bytes("u.bin", b"\0\x01\x02\x03");
    let repo = repo(&r);
    let res = Resolved::new(&repo, Comparison::WorkingTree).unwrap();
    let e = list_files(&repo, &res, DiffOpts::default()).unwrap();
    let txt = e.iter().find(|x| x.path == "u.txt").unwrap();
    let bin = e.iter().find(|x| x.path == "u.bin").unwrap();
    assert!(bin.binary && !txt.binary);
    let f = load_patch(&repo, &res, txt, DiffOpts::default()).unwrap();
    assert_eq!(f.added(), 2);
    let f = load_patch(&repo, &res, bin, DiffOpts::default()).unwrap();
    assert!(f.binary);
    assert_eq!(f.binary_sizes, Some((None, Some(4))));
}

#[test]
fn head_and_commit_modes_show_that_commits_changes() {
    let r = TestRepo::new();
    let first = r.commit("first", &[("a.txt", "1\n"), ("b.txt", "b\n")]);
    r.commit("second", &[("a.txt", "1\n2\n")]);
    let (res, e) = files(&r, Comparison::Head);
    assert_eq!(res.label, "HEAD~1..HEAD");
    assert_eq!(res.commit.as_ref().unwrap().subject, "second");
    assert_eq!(e.len(), 1);
    assert_eq!(
        (e[0].path.as_str(), e[0].added, e[0].deleted),
        ("a.txt", Some(1), Some(0))
    );
    // Root commit shows all files as added.
    let (res, e) = files(&r, Comparison::Commit(first[..10].to_string()));
    assert_eq!(res.label, format!("commit {}", &first[..7]));
    assert_eq!(e.len(), 2);
    assert!(e.iter().all(|x| x.status == Status::Added));
}

#[test]
fn root_head_labels_itself() {
    let r = TestRepo::new();
    r.commit("only", &[("a", "1\n")]);
    let (res, e) = files(&r, Comparison::Head);
    assert_eq!(res.label, "HEAD (root commit)");
    assert_eq!(e.len(), 1);
}

#[test]
fn repo_without_commits() {
    let r = TestRepo::new();
    r.write("a.txt", "x\n");
    r.git(&["add", "a.txt"]);
    r.write("b.txt", "y\n");
    let repo = repo(&r);
    assert_eq!(repo.head_state(), HeadState::Unborn);
    assert_eq!(default_comparison(&repo), Comparison::WorkingTree);
    assert!(matches!(
        Resolved::new(&repo, Comparison::Head),
        Err(GitError::NoCommits)
    ));
    let res = Resolved::new(&repo, Comparison::WorkingTree).unwrap();
    let e = list_files(&repo, &res, DiffOpts::default()).unwrap();
    let paths: Vec<_> = e.iter().map(|x| x.path.as_str()).collect();
    assert_eq!(paths, vec!["a.txt", "b.txt"]);
    assert!(list_commits(&repo, "HEAD", 0, 10).unwrap().is_empty());
}

#[test]
fn rename_is_detected_and_patch_loads_with_both_paths() {
    let r = TestRepo::new();
    let body = "line1\nline2\nline3\nline4\nline5\nline6\n";
    r.commit("base", &[("old.rs", body)]);
    r.git(&["mv", "old.rs", "new.rs"]);
    r.write("new.rs", &format!("{body}extra\n"));
    r.git(&["add", "-A"]);
    r.git(&["commit", "-q", "-m", "rename"]);
    let repo = repo(&r);
    let res = Resolved::new(&repo, Comparison::Head).unwrap();
    let e = list_files(&repo, &res, DiffOpts::default()).unwrap();
    assert_eq!(e.len(), 1);
    assert_eq!(e[0].status, Status::Renamed);
    assert_eq!(e[0].label(), "old.rs -> new.rs");
    let f = load_patch(&repo, &res, &e[0], DiffOpts::default()).unwrap();
    assert_eq!(f.status, Status::Renamed);
    assert_eq!(f.added(), 1);
}

#[test]
fn range_two_dot_vs_three_dot() {
    let r = TestRepo::new();
    r.commit("base", &[("a.txt", "base\n")]);
    r.git(&["checkout", "-q", "-b", "feature"]);
    r.commit("feat", &[("feat.txt", "f\n")]);
    r.git(&["checkout", "-q", "main"]);
    r.commit("main-only", &[("main.txt", "m\n")]);
    let range = |three_dot| Comparison::Range {
        base: "main".into(),
        target: "feature".into(),
        three_dot,
    };
    let (res3, e3) = files(&r, range(true));
    assert_eq!(res3.label, "main...feature");
    assert_eq!(
        e3.iter().map(|x| x.path.as_str()).collect::<Vec<_>>(),
        vec!["feat.txt"]
    );
    let (res2, e2) = files(&r, range(false));
    assert_eq!(res2.label, "main..feature");
    let mut p: Vec<_> = e2.iter().map(|x| x.path.as_str()).collect();
    p.sort();
    assert_eq!(p, vec!["feat.txt", "main.txt"]);
    assert!(res3.merge_base.is_some() && res2.merge_base.is_none());
}

#[test]
fn binary_file_in_commit_reports_sizes() {
    let r = TestRepo::new();
    r.write_bytes("img.png", b"\0\0\0\0\0");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-q", "-m", "bin1"]);
    r.write_bytes("img.png", b"\0\0\0\0\0\0\0\0");
    r.git(&["add", "-A"]);
    r.git(&["commit", "-q", "-m", "bin2"]);
    let repo = repo(&r);
    let res = Resolved::new(&repo, Comparison::Head).unwrap();
    let e = list_files(&repo, &res, DiffOpts::default()).unwrap();
    assert!(e[0].binary);
    let f = load_patch(&repo, &res, &e[0], DiffOpts::default()).unwrap();
    assert!(f.binary && f.hunks.is_empty());
    assert_eq!(f.binary_sizes, Some((Some(5), Some(8))));
}

#[test]
fn large_patch_is_truncated_and_unlimited_loads_all() {
    let r = TestRepo::new();
    r.commit("base", &[("big.txt", "x\n")]);
    let big: String = (0..6000).map(|i| format!("line {i}\n")).collect();
    r.commit("big", &[("big.txt", &big)]);
    let repo = repo(&r);
    let res = Resolved::new(&repo, Comparison::Head).unwrap();
    let e = list_files(&repo, &res, DiffOpts::default()).unwrap();
    let f = load_patch(&repo, &res, &e[0], DiffOpts::default()).unwrap();
    assert!(f.truncated);
    assert_eq!(
        f.hunks.iter().map(|h| h.lines.len()).sum::<usize>(),
        MAX_PATCH_LINES
    );
    let f = load_patch(&repo, &res, &e[0], DiffOpts::default().unlimited()).unwrap();
    assert!(!f.truncated);
    assert_eq!(f.added(), 6000);
}

#[test]
fn byte_limit_truncates_without_reading_everything() {
    let r = TestRepo::new();
    r.commit("base", &[("w.txt", "x\n")]);
    let wide: String = (0..50)
        .map(|i| format!("{}\n", format!("{i}").repeat(300)))
        .collect();
    r.commit("wide", &[("w.txt", &wide)]);
    let repo = repo(&r);
    let res = Resolved::new(&repo, Comparison::Head).unwrap();
    let e = list_files(&repo, &res, DiffOpts::default()).unwrap();
    let opts = DiffOpts {
        max_bytes: 2000,
        ..DiffOpts::default()
    };
    let f = load_patch(&repo, &res, &e[0], opts).unwrap();
    assert!(f.truncated);
    assert!(f.added() < 50 && f.added() > 0);
}

#[test]
fn ignore_whitespace_hides_indent_only_change() {
    let r = TestRepo::new();
    r.commit("base", &[("f.txt", "a\nb\n")]);
    r.commit("indent", &[("f.txt", "  a\n  b\n")]);
    let repo = repo(&r);
    let res = Resolved::new(&repo, Comparison::Head).unwrap();
    let opts = DiffOpts {
        ignore_whitespace: true,
        ..DiffOpts::default()
    };
    let e = list_files(&repo, &res, opts).unwrap();
    assert_eq!(e.len(), 1, "file stays listed");
    assert_eq!((e[0].added, e[0].deleted), (Some(0), Some(0)));
    let f = load_patch(&repo, &res, &e[0], opts).unwrap();
    assert!(f.hunks.is_empty());
    // Without the option the change is visible.
    let e = list_files(&repo, &res, DiffOpts::default()).unwrap();
    assert_eq!(e[0].added, Some(2));
}

#[test]
fn paths_with_spaces_and_unicode_load() {
    let r = TestRepo::new();
    r.commit("base", &[("dir x/ñandú file.txt", "a\n")]);
    r.commit("edit", &[("dir x/ñandú file.txt", "a\nb\n")]);
    let repo = repo(&r);
    let res = Resolved::new(&repo, Comparison::Head).unwrap();
    let e = list_files(&repo, &res, DiffOpts::default()).unwrap();
    assert_eq!(e[0].path, "dir x/ñandú file.txt");
    let f = load_patch(&repo, &res, &e[0], DiffOpts::default()).unwrap();
    assert_eq!(f.added(), 1);
}

#[test]
fn commit_log_refs_and_head_state() {
    let r = TestRepo::new();
    let a = r.commit("first", &[("a", "1\n")]);
    r.commit("second", &[("a", "2\n")]);
    r.git(&["branch", "other"]);
    let repo = repo(&r);
    let log = list_commits(&repo, "HEAD", 0, 10).unwrap();
    assert_eq!(
        log.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
        vec!["second", "first"]
    );
    assert_eq!(log[0].author, "Test User");
    assert_eq!(list_commits(&repo, "HEAD", 1, 10).unwrap().len(), 1);
    assert_eq!(list_commits(&repo, "HEAD", 0, 1).unwrap().len(), 1);
    let refs = list_refs(&repo).unwrap();
    assert!(refs[0].current && refs[0].name == "main");
    assert!(refs.iter().any(|x| x.name == "other"));
    assert_eq!(repo.head_state(), HeadState::Branch("main".into()));
    r.git(&["checkout", "-q", &a]);
    match repo.head_state() {
        HeadState::Detached(s) => assert!(a.starts_with(&s)),
        other => panic!("expected detached, got {other:?}"),
    }
}

#[test]
fn default_mode_depends_on_dirtiness() {
    let r = TestRepo::new();
    r.commit("base", &[("a", "1\n")]);
    let repo = repo(&r);
    assert_eq!(default_comparison(&repo), Comparison::Head);
    r.write("a", "2\n");
    assert_eq!(default_comparison(&repo), Comparison::WorkingTree);
}

#[test]
fn bad_revisions_error() {
    let r = TestRepo::new();
    r.commit("base", &[("a", "1\n")]);
    let repo = repo(&r);
    match Resolved::new(&repo, Comparison::Commit("nope".into())) {
        Err(GitError::BadRev(s)) => assert_eq!(s, "nope"),
        other => panic!("{other:?}"),
    }
    assert!(Resolved::new(&repo, Comparison::Commit("--output=x".into())).is_err());
}

#[test]
fn missing_directory_is_not_reported_as_missing_git() {
    match Repo::discover(std::path::Path::new("/no/such/dir/xyz")) {
        Err(GitError::Io(m)) => assert!(m.contains("directory not found")),
        other => panic!("{other:?}"),
    }
}
