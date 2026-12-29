//! Command-line interface.
use crate::git::comparison::{Comparison, default_comparison, parse_target};
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug, Clone, Default)]
#[command(
    name = "term_diff",
    version,
    about = "Keyboard-driven Git diff viewer with copy-for-AI and optional AI explanations",
    after_help = "TARGET examples:\n  term_diff              working tree if dirty, else last commit\n  term_diff HEAD         changes introduced by the last commit\n  term_diff abc1234      changes introduced by one commit\n  term_diff main..feat   direct comparison\n  term_diff main...feat  comparison from the merge base"
)]
pub struct Cli {
    /// What to compare: `HEAD`, a commit-ish, `A..B` or `A...B`.
    pub target: Option<String>,

    /// Start in working-tree mode (staged + unstaged + untracked vs HEAD).
    #[arg(short = 'w', long, conflicts_with = "target")]
    pub worktree: bool,

    /// Start in side-by-side view.
    #[arg(short = 's', long)]
    pub side_by_side: bool,

    /// Run as if started in this directory.
    #[arg(short = 'C', value_name = "DIR")]
    pub dir: Option<PathBuf>,
}

impl Cli {
    /// The comparison named on the command line, or `None` when the starting mode should be
    /// chosen from the repository state (working tree if dirty, else last commit).
    pub fn explicit_comparison(&self) -> Option<Comparison> {
        if self.worktree {
            Some(Comparison::WorkingTree)
        } else {
            self.target.as_deref().map(parse_target)
        }
    }

    /// The comparison to open with, before it is resolved against the repository.
    pub fn initial_comparison(&self, repo: &crate::git::Repo) -> Comparison {
        if self.worktree {
            Comparison::WorkingTree
        } else if let Some(t) = &self.target {
            parse_target(t)
        } else {
            default_comparison(repo)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flags_and_target() {
        let c = Cli::try_parse_from(["term_diff", "main...feat", "-s"]).unwrap();
        assert_eq!(c.target.as_deref(), Some("main...feat"));
        assert!(c.side_by_side && !c.worktree);
        let c = Cli::try_parse_from(["term_diff", "--worktree"]).unwrap();
        assert!(c.worktree && c.target.is_none());
    }

    #[test]
    fn worktree_conflicts_with_target() {
        assert!(Cli::try_parse_from(["term_diff", "-w", "HEAD"]).is_err());
    }
}
