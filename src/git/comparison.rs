//! What is being compared, how it maps to git arguments, and how it is labelled.
use super::log::{CommitInfo, commit_info};
use super::{GitError, Repo, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comparison {
    WorkingTree,
    Head,
    /// A commit-ish; normalized to a full SHA once resolved.
    Commit(String),
    Range {
        base: String,
        target: String,
        three_dot: bool,
    },
}

impl Comparison {
    /// Arguments following `git diff` that select the compared content.
    /// Pure so it can be unit tested without a repository.
    pub fn diff_revs(&self, has_parent: bool, has_head: bool, empty_tree: &str) -> Vec<String> {
        let commit = |rev: &str| {
            let old = if has_parent {
                format!("{rev}^1")
            } else {
                empty_tree.to_string()
            };
            vec![old, rev.to_string()]
        };
        match self {
            Comparison::WorkingTree => {
                vec![if has_head {
                    "HEAD".to_string()
                } else {
                    empty_tree.to_string()
                }]
            }
            Comparison::Head => commit("HEAD"),
            Comparison::Commit(sha) => commit(sha),
            Comparison::Range {
                base,
                target,
                three_dot,
            } => {
                let dots = if *three_dot { "..." } else { ".." };
                vec![format!("{base}{dots}{target}")]
            }
        }
    }

    pub fn label(&self, has_parent: bool) -> String {
        match self {
            Comparison::WorkingTree => "working tree".into(),
            Comparison::Head if has_parent => "HEAD~1..HEAD".into(),
            Comparison::Head => "HEAD (root commit)".into(),
            Comparison::Commit(sha) => format!("commit {}", &sha[..sha.len().min(7)]),
            Comparison::Range {
                base,
                target,
                three_dot,
            } => {
                format!("{base}{}{target}", if *three_dot { "..." } else { ".." })
            }
        }
    }

    pub fn mode_index(&self) -> usize {
        match self {
            Comparison::WorkingTree => 0,
            Comparison::Head => 1,
            Comparison::Commit(_) => 2,
            Comparison::Range { .. } => 3,
        }
    }
}

/// Parse a CLI target: `HEAD`, a commit-ish, `A..B` or `A...B` (an empty side means HEAD).
pub fn parse_target(t: &str) -> Comparison {
    let t = t.trim();
    let (split, three) = if let Some(i) = t.find("...") {
        (Some(i), true)
    } else if let Some(i) = t.find("..") {
        (Some(i), false)
    } else {
        (None, false)
    };
    match split {
        Some(i) => {
            let dots = if three { 3 } else { 2 };
            let side = |s: &str| {
                if s.is_empty() {
                    "HEAD".to_string()
                } else {
                    s.to_string()
                }
            };
            Comparison::Range {
                base: side(&t[..i]),
                target: side(&t[i + dots..]),
                three_dot: three,
            }
        }
        None if t == "HEAD" => Comparison::Head,
        None => Comparison::Commit(t.to_string()),
    }
}

/// A comparison resolved against a repository.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub cmp: Comparison,
    pub diff_revs: Vec<String>,
    pub label: String,
    /// Commit being shown (Head / Commit modes).
    pub commit: Option<CommitInfo>,
    /// Concrete revision of the "old" side; `None` means the empty tree.
    pub old_rev: Option<String>,
    /// Concrete revision of the "new" side; `None` means the working tree.
    pub new_rev: Option<String>,
    /// Merge base used for three-dot ranges.
    pub merge_base: Option<String>,
}

impl Resolved {
    pub fn new(repo: &Repo, cmp: Comparison) -> Result<Resolved> {
        let empty = repo.empty_tree();
        match cmp {
            Comparison::WorkingTree => {
                let has_head = repo.has_commits();
                Ok(Resolved {
                    diff_revs: Comparison::WorkingTree.diff_revs(false, has_head, &empty),
                    label: Comparison::WorkingTree.label(false),
                    commit: None,
                    old_rev: has_head.then(|| "HEAD".to_string()),
                    new_rev: None,
                    merge_base: None,
                    cmp: Comparison::WorkingTree,
                })
            }
            Comparison::Head | Comparison::Commit(_) => {
                if !repo.has_commits() {
                    return Err(GitError::NoCommits);
                }
                let (cmp, rev) = match cmp {
                    Comparison::Commit(r) => {
                        let sha = repo.resolve_commit(&r)?;
                        (Comparison::Commit(sha.clone()), sha)
                    }
                    _ => (Comparison::Head, repo.resolve_commit("HEAD")?),
                };
                let has_parent = repo.has_parent(&rev);
                let diff_revs = cmp.diff_revs(has_parent, true, &empty);
                Ok(Resolved {
                    label: cmp.label(has_parent),
                    commit: commit_info(repo, &rev).ok(),
                    old_rev: has_parent.then(|| format!("{rev}^1")),
                    new_rev: Some(rev),
                    merge_base: None,
                    diff_revs,
                    cmp,
                })
            }
            Comparison::Range {
                base,
                target,
                three_dot,
            } => {
                let b = repo.resolve_commit(&base)?;
                let t = repo.resolve_commit(&target)?;
                let mb = if three_dot {
                    Some(repo.merge_base(&b, &t)?)
                } else {
                    None
                };
                let cmp = Comparison::Range {
                    base,
                    target,
                    three_dot,
                };
                Ok(Resolved {
                    diff_revs: cmp.diff_revs(false, true, &empty),
                    label: cmp.label(false),
                    commit: None,
                    old_rev: Some(mb.clone().unwrap_or(b)),
                    new_rev: Some(t),
                    merge_base: mb,
                    cmp,
                })
            }
        }
    }
}

/// Cheaply check that every ref named by `cmp` exists, so a typo fails before the interface
/// starts. Range sides are resolved concurrently.
pub fn validate_refs(repo: &Repo, cmp: &Comparison) -> Result<()> {
    match cmp {
        Comparison::WorkingTree | Comparison::Head => Ok(()),
        Comparison::Commit(rev) => repo.resolve_commit(rev).map(|_| ()),
        Comparison::Range { base, target, .. } => std::thread::scope(|sc| {
            let b = sc.spawn(|| repo.resolve_commit(base));
            let t = repo.resolve_commit(target);
            b.join().expect("resolve thread").and(t).map(|_| ())
        }),
    }
}

/// Starting mode when no target is given: Working tree if dirty (or no commits yet),
/// otherwise the last commit.
pub fn default_comparison(repo: &Repo) -> Comparison {
    if !repo.has_commits() || repo.is_dirty() {
        Comparison::WorkingTree
    } else {
        Comparison::Head
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const E: &str = "EMPTY";

    #[test]
    fn working_tree_args() {
        assert_eq!(
            Comparison::WorkingTree.diff_revs(false, true, E),
            vec!["HEAD"]
        );
        assert_eq!(Comparison::WorkingTree.diff_revs(false, false, E), vec![E]);
        assert_eq!(Comparison::WorkingTree.label(false), "working tree");
    }

    #[test]
    fn head_args_and_label() {
        assert_eq!(
            Comparison::Head.diff_revs(true, true, E),
            vec!["HEAD^1", "HEAD"]
        );
        assert_eq!(Comparison::Head.diff_revs(false, true, E), vec![E, "HEAD"]);
        assert_eq!(Comparison::Head.label(true), "HEAD~1..HEAD");
        assert_eq!(Comparison::Head.label(false), "HEAD (root commit)");
    }

    #[test]
    fn commit_args_and_label() {
        let c = Comparison::Commit("abcdef1234567".into());
        assert_eq!(
            c.diff_revs(true, true, E),
            vec!["abcdef1234567^1", "abcdef1234567"]
        );
        assert_eq!(c.diff_revs(false, true, E), vec![E, "abcdef1234567"]);
        assert_eq!(c.label(true), "commit abcdef1");
    }

    #[test]
    fn range_args_and_label() {
        let r = |three_dot| Comparison::Range {
            base: "main".into(),
            target: "feature/auth".into(),
            three_dot,
        };
        assert_eq!(
            r(true).diff_revs(false, true, E),
            vec!["main...feature/auth"]
        );
        assert_eq!(
            r(false).diff_revs(false, true, E),
            vec!["main..feature/auth"]
        );
        assert_eq!(r(true).label(false), "main...feature/auth");
        assert_eq!(r(false).label(false), "main..feature/auth");
    }

    #[test]
    fn target_parsing() {
        assert_eq!(parse_target("HEAD"), Comparison::Head);
        assert_eq!(
            parse_target("abc1234"),
            Comparison::Commit("abc1234".into())
        );
        assert_eq!(
            parse_target("main...feat"),
            Comparison::Range {
                base: "main".into(),
                target: "feat".into(),
                three_dot: true
            }
        );
        assert_eq!(
            parse_target("a..b"),
            Comparison::Range {
                base: "a".into(),
                target: "b".into(),
                three_dot: false
            }
        );
        assert_eq!(
            parse_target("main.."),
            Comparison::Range {
                base: "main".into(),
                target: "HEAD".into(),
                three_dot: false
            }
        );
        assert_eq!(
            parse_target("...feat"),
            Comparison::Range {
                base: "HEAD".into(),
                target: "feat".into(),
                three_dot: true
            }
        );
    }
}
