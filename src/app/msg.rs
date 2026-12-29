//! Everything that can happen to the app (`Msg`) and every side effect it can ask for (`Cmd`).
use crate::ai::ExplainError;
use crate::diff::model::{FileDiff, FileEntry};
use crate::git::{CommitInfo, Comparison, DiffOpts, HeadState, RefInfo, Resolved};
use crate::highlight::FileHighlight;
use crossterm::event::{KeyEvent, MouseEvent};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Loaded {
    pub resolved: Resolved,
    pub files: Vec<FileEntry>,
    pub head: HeadState,
    /// Unix seconds at load time.
    pub now: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiOutput {
    pub text: String,
    pub cached: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyMethod {
    Clipboard,
    Osc52,
}

#[derive(Debug)]
pub enum Msg {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Resize(u16, u16),
    Tick,
    ComparisonLoaded {
        generation: u64,
        result: Result<Box<Loaded>, String>,
    },
    PatchLoaded {
        generation: u64,
        path: String,
        result: Result<FileDiff, String>,
    },
    CommitsLoaded {
        generation: u64,
        skip: usize,
        result: Result<Vec<CommitInfo>, String>,
    },
    RefsLoaded {
        generation: u64,
        result: Result<Vec<RefInfo>, String>,
    },
    Highlighted {
        generation: u64,
        path: String,
        hl: Arc<FileHighlight>,
    },
    AiDone {
        req: u64,
        result: Result<AiOutput, ExplainError>,
    },
    Copied {
        what: String,
        result: Result<CopyMethod, String>,
    },
}

#[derive(Debug, Clone)]
pub enum Cmd {
    LoadComparison {
        generation: u64,
        cmp: Comparison,
        opts: DiffOpts,
    },
    LoadPatch {
        generation: u64,
        entry: FileEntry,
        opts: DiffOpts,
    },
    LoadCommits {
        generation: u64,
        skip: usize,
        limit: usize,
    },
    LoadRefs {
        generation: u64,
    },
    Highlight {
        generation: u64,
        path: String,
        file: Arc<FileDiff>,
    },
    Copy {
        text: String,
        what: String,
    },
    Explain {
        req: u64,
        key: String,
        prompt: String,
        force: bool,
    },
    CancelExplain {
        req: u64,
    },
    Quit,
}
