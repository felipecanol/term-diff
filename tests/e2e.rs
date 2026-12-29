//! End-to-end: drive the real `update` loop against scripted repositories, executing every
//! command the way the runtime does (minus threads and the terminal).
#![allow(dead_code)]
mod common;
use common::TestRepo;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};
use std::collections::VecDeque;
use term_diff::app::msg::{Cmd, CopyMethod, Loaded, Msg};
use term_diff::app::state::{AppState, InitOptions};
use term_diff::app::update::{start, update};
use term_diff::config::Config;
use term_diff::git::load::{list_files, load_patch};
use term_diff::git::{Comparison, Repo, Resolved};

struct Harness {
    repo: Repo,
    state: AppState,
    resolved: Option<Resolved>,
    copied: Vec<String>,
}

impl Harness {
    fn open(r: &TestRepo, cmp: Comparison) -> Harness {
        let state = AppState::new(InitOptions {
            comparison: cmp,
            side_by_side: false,
            templates: Config::default().prompt_templates(),
            explainer_id: None,
            size: (120, 30),
        });
        let mut h = Harness {
            repo: Repo::discover(r.path()).unwrap(),
            state,
            resolved: None,
            copied: vec![],
        };
        let cmds = start(&mut h.state);
        h.run(cmds);
        h
    }

    fn run(&mut self, cmds: Vec<Cmd>) {
        let mut queue: VecDeque<Cmd> = cmds.into();
        while let Some(c) = queue.pop_front() {
            let msg = match c {
                Cmd::LoadComparison {
                    generation,
                    cmp,
                    opts,
                } => {
                    let r = Resolved::new(&self.repo, cmp).expect("resolve");
                    let files = list_files(&self.repo, &r, opts).expect("list");
                    self.resolved = Some(r.clone());
                    let head = self.repo.head_state();
                    Some(Msg::ComparisonLoaded {
                        generation,
                        result: Ok(Box::new(Loaded {
                            resolved: r,
                            files,
                            head,
                            now: 0,
                        })),
                    })
                }
                Cmd::LoadPatch {
                    generation,
                    entry,
                    opts,
                } => {
                    let r = self.resolved.as_ref().expect("resolved before patch");
                    let result = load_patch(&self.repo, r, &entry, opts).map_err(|e| e.to_string());
                    Some(Msg::PatchLoaded {
                        generation,
                        path: entry.path.clone(),
                        result,
                    })
                }
                Cmd::Copy { text, what } => {
                    self.copied.push(text);
                    Some(Msg::Copied {
                        what,
                        result: Ok(CopyMethod::Clipboard),
                    })
                }
                _ => None,
            };
            if let Some(m) = msg {
                queue.extend(update(&mut self.state, m));
            }
        }
    }

    fn key(&mut self, c: char) {
        let mods = if c.is_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        let ev = KeyEvent {
            code: KeyCode::Char(c),
            modifiers: mods,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        };
        let cmds = update(&mut self.state, Msg::Key(ev));
        self.run(cmds);
    }

    fn header(&self) -> String {
        term_diff::ui::header::lines(&self.state)
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn select(&mut self, path: &str) {
        for _ in 0..self.state.files.len() {
            if self.state.files[self.state.selected].path == path {
                return;
            }
            self.key('n');
        }
        panic!("{path} not in file list");
    }
}

/// main: c1 (a, b), c3 (d).  feature (from c1): c2 (a changed, c added).  HEAD = feature.
/// Working tree: b modified, u untracked.
struct Fixture {
    repo: TestRepo,
    c1: String,
}

fn fixture() -> Fixture {
    let r = TestRepo::new();
    let c1 = r.commit("c1", &[("a.txt", "one\ntwo\nthree\n"), ("b.txt", "keep\n")]);
    r.git(&["checkout", "-q", "-b", "feature"]);
    r.commit(
        "c2",
        &[("a.txt", "one\nTWO\nthree\n"), ("c.txt", "new1\nnew2\n")],
    );
    r.git(&["checkout", "-q", "main"]);
    r.commit("c3", &[("d.txt", "main only\n")]);
    r.git(&["checkout", "-q", "feature"]);
    r.write("b.txt", "keep\nmore\n");
    r.write("u.txt", "u\n");
    Fixture { repo: r, c1 }
}

fn assert_stats(
    h: &Harness,
    added: usize,
    modified: usize,
    deleted: usize,
    renamed: usize,
    ins: usize,
    del: usize,
) {
    let s = h.state.stats();
    assert_eq!(
        (
            s.added_files,
            s.modified_files,
            s.deleted_files,
            s.renamed_files,
            s.insertions,
            s.deletions
        ),
        (added, modified, deleted, renamed, ins, del),
        "header: {}",
        h.header()
    );
    let want = format!("A{added} M{modified} D{deleted} R{renamed}");
    assert!(h.header().contains(&want), "header was: {}", h.header());
    assert!(
        h.header().contains(&format!("+{ins}")) && h.header().contains(&format!("-{del}")),
        "{}",
        h.header()
    );
}

#[test]
fn working_tree_mode_includes_untracked_and_counts_correctly() {
    let f = fixture();
    let h = Harness::open(&f.repo, Comparison::WorkingTree);
    let paths: Vec<_> = h.state.files.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, ["b.txt", "u.txt"]);
    assert_stats(&h, 1, 1, 0, 0, 2, 0);
}

#[test]
fn last_commit_mode() {
    let f = fixture();
    let h = Harness::open(&f.repo, Comparison::Head);
    assert_stats(&h, 1, 1, 0, 0, 3, 1);
    assert!(h.header().contains("on feature"), "{}", h.header());
}

#[test]
fn specific_commit_mode_including_the_root_commit() {
    let f = fixture();
    let h = Harness::open(&f.repo, Comparison::Commit(f.c1.clone()));
    assert_stats(&h, 2, 0, 0, 0, 4, 0);
}

#[test]
fn branch_modes_differ_between_two_and_three_dots() {
    let f = fixture();
    let three = Harness::open(
        &f.repo,
        Comparison::Range {
            base: "main".into(),
            target: "feature".into(),
            three_dot: true,
        },
    );
    assert_stats(&three, 1, 1, 0, 0, 3, 1);
    assert!(
        three.header().contains("main...feature"),
        "{}",
        three.header()
    );
    let two = Harness::open(
        &f.repo,
        Comparison::Range {
            base: "main".into(),
            target: "feature".into(),
            three_dot: false,
        },
    );
    assert_stats(&two, 1, 1, 1, 0, 3, 2);
    assert!(two.header().contains("main..feature"), "{}", two.header());
}

#[test]
fn switching_modes_from_the_menu_reloads() {
    let f = fixture();
    let mut h = Harness::open(&f.repo, Comparison::WorkingTree);
    h.key('m');
    h.key('1');
    assert_stats(&h, 1, 1, 0, 0, 3, 1);
    h.key('m');
    h.key('0');
    assert_stats(&h, 1, 1, 0, 0, 2, 0);
}

#[test]
fn copy_produces_the_expected_snippet_for_file_and_hunk() {
    let f = fixture();
    let mut h = Harness::open(&f.repo, Comparison::Head);
    h.select("a.txt");
    h.key('y'); // file list focus: whole file
    let text = h.copied.pop().expect("something was copied");
    assert!(
        text.starts_with("Explain this diff"),
        "default prompt first:\n{text}"
    );
    assert!(text.contains("**File:** `a.txt`"), "{text}");
    assert!(text.contains("```diff"), "{text}");
    assert!(text.contains("-two") && text.contains("+TWO"), "{text}");
    assert!(!text.contains("c.txt"));

    h.key('l'); // focus the diff, then copy the hunk under the cursor
    h.key('y');
    let hunk = h.copied.pop().expect("hunk copied");
    assert!(
        hunk.contains("-two") && hunk.contains("+TWO") && hunk.contains("@@"),
        "{hunk}"
    );
    assert!(
        h.state
            .toast
            .as_ref()
            .is_some_and(|t| t.text.contains("Copied")),
        "{:?}",
        h.state.toast
    );
}

#[test]
fn copy_of_an_untracked_file_in_working_tree_mode() {
    let f = fixture();
    let mut h = Harness::open(&f.repo, Comparison::WorkingTree);
    h.select("u.txt");
    h.key('y');
    let text = h.copied.pop().expect("copied");
    assert!(
        text.contains("**File:** `u.txt`") && text.contains("+u"),
        "{text}"
    );
}
