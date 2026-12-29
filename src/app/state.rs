//! All application state. Mutated only by `update`.
use crate::config::PromptTemplate;
use crate::diff::layout::{self, Row, ViewMode};
use crate::diff::model::{FileDiff, FileEntry, Status};
use crate::git::{CommitInfo, Comparison, HeadState, RefInfo, Resolved};
use crate::highlight::FileHighlight;
use crate::ui::layout as geo;
use ratatui::layout::Rect;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Files,
    Diff,
}

#[derive(Debug, Clone)]
pub enum PatchState {
    Loading,
    Ready(Arc<FileDiff>),
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    /// Remaining ticks.
    pub ttl: u16,
}

pub const TOAST_TICKS: u16 = 30;
pub const COMMIT_PAGE: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawerStatus {
    Idle,
    Loading,
    Ready { text: String, cached: bool },
    Error(String),
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawer {
    pub open: bool,
    pub target: String,
    pub status: DrawerStatus,
    pub scroll: u16,
}

/// A file's explanation while another file is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stashed {
    pub target: String,
    pub status: DrawerStatus,
    pub scroll: u16,
    pub last: Option<ExplainRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainRequest {
    /// File the explanation belongs to.
    pub path: String,
    pub req: u64,
    pub key: String,
    pub prompt: String,
    pub target: String,
}

#[derive(Debug, Clone)]
pub struct CommitPicker {
    pub generation: u64,
    pub filter: String,
    pub commits: Vec<CommitInfo>,
    pub sel: usize,
    pub loading: bool,
    pub exhausted: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchStage {
    Base,
    Target,
}

#[derive(Debug, Clone)]
pub struct BranchPicker {
    pub generation: u64,
    pub stage: BranchStage,
    pub base: Option<String>,
    pub refs: Vec<RefInfo>,
    pub filter: String,
    pub sel: usize,
    pub three_dot: bool,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Overlay {
    ModeMenu { sel: usize },
    Commits(CommitPicker),
    Branches(BranchPicker),
    Help { scroll: u16 },
}

/// A hunk jump waiting for the next file's patch to load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    FirstHunk,
    LastHunk,
}

#[derive(Debug, Clone)]
pub struct InitOptions {
    pub comparison: Comparison,
    pub side_by_side: bool,
    pub templates: Vec<PromptTemplate>,
    /// Id of the configured explainer; `None` when AI explain is not configured.
    pub explainer_id: Option<String>,
    pub size: (u16, u16),
}

#[derive(Debug)]
pub struct AppState {
    /// Bumped whenever file list/patches are invalidated; stale results are dropped.
    pub generation: u64,
    /// Bumped whenever a picker opens or pages, to drop stale picker results.
    pub overlay_generation: u64,
    pub size: (u16, u16),
    pub requested: Comparison,
    pub resolved: Option<Resolved>,
    pub head: Option<HeadState>,
    pub now: i64,
    pub files: Vec<FileEntry>,
    pub loading: bool,
    pub load_error: Option<String>,
    pub selected: usize,
    pub files_scroll: usize,
    pub patches: HashMap<String, PatchState>,
    pub highlights: HashMap<String, Arc<FileHighlight>>,
    pub collapsed: HashSet<String>,
    pub rows: Vec<Row>,
    pub cursor: usize,
    pub scroll: usize,
    pub visual: Option<usize>,
    pub pending_jump: Option<Jump>,
    pub pending_cursor: Option<usize>,
    /// File to reselect after a reload (refresh keeps the selection).
    pub restore_path: Option<String>,
    pub focus: Focus,
    pub view: ViewMode,
    pub wrap: bool,
    pub ignore_ws: bool,
    pub overlay: Option<Overlay>,
    pub toast: Option<Toast>,
    pub templates: Vec<PromptTemplate>,
    pub template_idx: usize,
    pub explainer_id: Option<String>,
    pub drawer: Drawer,
    /// File whose explanation `drawer` currently shows.
    pub drawer_path: Option<String>,
    /// Explanations of the other files, restored when they are selected again.
    pub explanations: HashMap<String, Stashed>,
    /// User-chosen drawer height; `None` picks a size from the terminal height.
    pub drawer_height: Option<u16>,
    /// A mouse drag on the drawer's top border is resizing it.
    pub drawer_drag: bool,
    pub inflight: Option<ExplainRequest>,
    pub last_explain: Option<ExplainRequest>,
    pub next_req: u64,
    pub quit: bool,
}

impl AppState {
    pub fn new(o: InitOptions) -> Self {
        AppState {
            generation: 0,
            overlay_generation: 0,
            size: o.size,
            requested: o.comparison,
            resolved: None,
            head: None,
            now: 0,
            files: vec![],
            loading: true,
            load_error: None,
            selected: 0,
            files_scroll: 0,
            patches: HashMap::new(),
            highlights: HashMap::new(),
            collapsed: HashSet::new(),
            rows: vec![],
            cursor: 0,
            scroll: 0,
            visual: None,
            pending_jump: None,
            pending_cursor: None,
            restore_path: None,
            focus: Focus::Files,
            view: if o.side_by_side {
                ViewMode::Side
            } else {
                ViewMode::Unified
            },
            wrap: false,
            ignore_ws: false,
            overlay: None,
            toast: None,
            templates: o.templates,
            template_idx: 0,
            explainer_id: o.explainer_id,
            drawer: Drawer {
                open: false,
                target: String::new(),
                status: DrawerStatus::Idle,
                scroll: 0,
            },
            drawer_path: None,
            explanations: HashMap::new(),
            drawer_height: None,
            drawer_drag: false,
            inflight: None,
            last_explain: None,
            next_req: 1,
            quit: false,
        }
    }

    pub fn explain_available(&self) -> bool {
        self.explainer_id.is_some()
    }

    pub fn area(&self) -> Rect {
        Rect::new(0, 0, self.size.0, self.size.1)
    }

    pub fn areas(&self) -> geo::Areas {
        geo::compute(self.area(), self.drawer.open, self.drawer_height)
    }

    pub fn diff_view_height(&self) -> usize {
        geo::inner(self.areas().diff).height as usize
    }

    pub fn files_view_height(&self) -> usize {
        geo::inner(self.areas().files).height as usize
    }

    /// Side-by-side only when requested and the terminal is wide enough.
    pub fn effective_view(&self) -> ViewMode {
        if self.view == ViewMode::Side && self.size.0 >= geo::SIDE_MIN_WIDTH {
            ViewMode::Side
        } else {
            ViewMode::Unified
        }
    }

    pub fn side_by_side_fallback(&self) -> bool {
        self.view == ViewMode::Side && self.effective_view() == ViewMode::Unified
    }

    pub fn selected_entry(&self) -> Option<&FileEntry> {
        self.files.get(self.selected)
    }

    pub fn selected_path(&self) -> Option<&str> {
        self.selected_entry().map(|e| e.path.as_str())
    }

    pub fn patch(&self) -> Option<&PatchState> {
        self.patches.get(self.selected_path()?)
    }

    pub fn current_file(&self) -> Option<&Arc<FileDiff>> {
        match self.patch()? {
            PatchState::Ready(f) => Some(f),
            _ => None,
        }
    }

    pub fn is_collapsed(&self) -> bool {
        self.selected_path()
            .is_some_and(|p| self.collapsed.contains(p))
    }

    pub fn current_template(&self) -> Option<&PromptTemplate> {
        self.templates.get(self.template_idx)
    }

    pub fn diff_focused(&self) -> bool {
        self.focus == Focus::Diff
    }

    /// Number of A/M/D/R files and total +/- lines for the header.
    pub fn stats(&self) -> Stats {
        let mut s = Stats::default();
        for f in &self.files {
            match f.status {
                Status::Added => s.added_files += 1,
                Status::Deleted => s.deleted_files += 1,
                Status::Renamed => s.renamed_files += 1,
                _ => s.modified_files += 1,
            }
            s.insertions += f.added.unwrap_or(0) as usize;
            s.deletions += f.deleted.unwrap_or(0) as usize;
        }
        s
    }

    /// Screen lines occupied by display row `idx` at the current width.
    pub fn row_height(&self, idx: usize) -> usize {
        if !self.wrap || self.effective_view() != ViewMode::Unified {
            return 1;
        }
        let (Some(file), Some(row)) = (self.current_file(), self.rows.get(idx)) else {
            return 1;
        };
        let width = (geo::inner(self.areas().diff).width as usize)
            .saturating_sub(geo::UNI_GUTTER)
            .max(1);
        match *row {
            Row::Unified { hunk, line } => file
                .hunks
                .get(hunk)
                .and_then(|h| h.lines.get(line))
                .map_or(1, |l| layout::wrapped_height(&l.text, width)),
            _ => 1,
        }
    }

    /// `(row index, first screen line, height)` for rows visible from `scroll`.
    pub fn visible_rows(&self) -> Vec<(usize, usize, usize)> {
        let h = self.diff_view_height();
        let mut out = Vec::new();
        let mut y = 0;
        let mut i = self.scroll;
        while i < self.rows.len() && y < h {
            let rh = self.row_height(i);
            out.push((i, y, rh));
            y += rh;
            i += 1;
        }
        out
    }

    /// Selected display-row range (inclusive) while a visual selection is active.
    pub fn visual_range(&self) -> Option<(usize, usize)> {
        let a = self.visual?;
        Some((a.min(self.cursor), a.max(self.cursor)))
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub added_files: usize,
    pub modified_files: usize,
    pub deleted_files: usize,
    pub renamed_files: usize,
    pub insertions: usize,
    pub deletions: usize,
}
