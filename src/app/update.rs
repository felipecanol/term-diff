//! The pure state transition: `update(&mut AppState, Msg) -> Vec<Cmd>`.
//! No I/O happens here; side effects are returned as `Cmd`s for the runtime to run.
use super::keymap::{self, Action, Ctx};
use super::msg::{Cmd, CopyMethod, Msg};
use super::state::*;
use crate::ai::ExplainError;
use crate::ai::cache::cache_key;
use crate::diff::layout::{self, Row};
use crate::export::snippet::{ExportContext, Scope, explain_prompt, snippet};
use crate::git::log::filter_commits;
use crate::git::{Comparison, DiffOpts};
use crate::ui::layout as geo;
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use std::sync::Arc;

/// Stop auto-paging commits for a filter after this many.
pub const FILTER_SCAN_CAP: usize = 5_000;
const WHEEL_STEP: usize = 3;

pub fn update(s: &mut AppState, msg: Msg) -> Vec<Cmd> {
    let cmds = update_inner(s, msg);
    sync_drawer(s);
    cmds
}

/// Keep the drawer showing the selected file's own explanation: stash the one that was on
/// screen and restore the one for the newly selected file (or an empty drawer).
fn sync_drawer(s: &mut AppState) {
    let cur = s.selected_path().map(String::from);
    if cur == s.drawer_path {
        return;
    }
    if let Some(old) = s.drawer_path.take()
        && (s.drawer.status != DrawerStatus::Idle || s.last_explain.is_some())
    {
        s.explanations.insert(
            old,
            Stashed {
                target: std::mem::take(&mut s.drawer.target),
                status: std::mem::replace(&mut s.drawer.status, DrawerStatus::Idle),
                scroll: s.drawer.scroll,
                last: s.last_explain.take(),
            },
        );
    }
    let restored = cur.as_ref().and_then(|p| s.explanations.remove(p));
    match restored {
        Some(e) => {
            s.drawer.target = e.target;
            s.drawer.status = e.status;
            s.drawer.scroll = e.scroll;
            s.last_explain = e.last;
        }
        None => {
            s.drawer.target.clear();
            s.drawer.status = DrawerStatus::Idle;
            s.drawer.scroll = 0;
            s.last_explain = None;
        }
    }
    s.drawer_path = cur;
}

/// Set the status of `path`'s explanation, wherever it currently lives. Returns whether that
/// file's drawer is the one on screen.
fn set_explain_status(
    s: &mut AppState,
    path: &str,
    status: DrawerStatus,
    reset_scroll: bool,
) -> bool {
    if s.drawer_path.as_deref() == Some(path) {
        s.drawer.status = status;
        if reset_scroll {
            s.drawer.scroll = 0;
        }
        true
    } else {
        if let Some(e) = s.explanations.get_mut(path) {
            e.status = status;
            if reset_scroll {
                e.scroll = 0;
            }
        }
        false
    }
}

fn update_inner(s: &mut AppState, msg: Msg) -> Vec<Cmd> {
    match msg {
        Msg::Key(k) => on_key(s, k),
        Msg::Mouse(m) => on_mouse(s, m),
        Msg::Resize(w, h) => {
            reflow(s, |s| s.size = (w, h));
            vec![]
        }
        Msg::Tick => {
            if let Some(t) = &mut s.toast {
                t.ttl = t.ttl.saturating_sub(1);
                if t.ttl == 0 {
                    s.toast = None;
                }
            }
            vec![]
        }
        Msg::ComparisonLoaded { generation, result } => on_comparison(s, generation, result),
        Msg::PatchLoaded {
            generation,
            path,
            result,
        } => on_patch(s, generation, path, result),
        Msg::Highlighted {
            generation,
            path,
            hl,
        } => {
            if generation == s.generation {
                s.highlights.insert(path, hl);
            }
            vec![]
        }
        Msg::CommitsLoaded {
            generation,
            skip,
            result,
        } => on_commits(s, generation, skip, result),
        Msg::RefsLoaded { generation, result } => {
            if let Some(Overlay::Branches(p)) = &mut s.overlay
                && p.generation == generation
            {
                p.loading = false;
                match result {
                    Ok(refs) => p.refs = refs,
                    Err(e) => p.error = Some(e),
                }
            }
            vec![]
        }
        Msg::AiDone { req, result } => on_ai_done(s, req, result),
        Msg::Copied { what, result } => {
            match result {
                Ok(CopyMethod::Clipboard) => {
                    toast(s, format!("Copied {what} to clipboard"), ToastKind::Info)
                }
                Ok(CopyMethod::Osc52) => toast(
                    s,
                    format!("Copied {what} via terminal (OSC 52)"),
                    ToastKind::Info,
                ),
                Err(e) => toast(s, format!("Copy failed: {e}"), ToastKind::Error),
            }
            vec![]
        }
    }
}

/// Initial command: load the starting comparison.
pub fn start(s: &mut AppState) -> Vec<Cmd> {
    let cmp = s.requested.clone();
    start_load(s, cmp)
}

// ---------------------------------------------------------------- helpers

pub fn toast(s: &mut AppState, text: impl Into<String>, kind: ToastKind) {
    s.toast = Some(Toast {
        text: text.into(),
        kind,
        ttl: TOAST_TICKS,
    });
}

fn opts(s: &AppState) -> DiffOpts {
    DiffOpts {
        ignore_whitespace: s.ignore_ws,
        ..DiffOpts::default()
    }
}

fn start_load(s: &mut AppState, cmp: Comparison) -> Vec<Cmd> {
    s.generation += 1;
    s.loading = true;
    s.requested = cmp.clone();
    s.pending_jump = None;
    vec![Cmd::LoadComparison {
        generation: s.generation,
        cmp,
        opts: opts(s),
    }]
}

fn current_cmp(s: &AppState) -> Comparison {
    s.resolved
        .as_ref()
        .map(|r| r.cmp.clone())
        .unwrap_or_else(|| s.requested.clone())
}

fn reload_keeping_position(s: &mut AppState) -> Vec<Cmd> {
    s.restore_path = s.selected_path().map(str::to_string);
    s.pending_cursor = Some(s.cursor);
    s.visual = None;
    let cmp = current_cmp(s);
    start_load(s, cmp)
}

fn rebuild_rows(s: &mut AppState) {
    s.rows = match s.current_file() {
        Some(f) if !s.is_collapsed() => layout::rows(f, s.effective_view()),
        _ => vec![],
    };
    s.cursor = s.cursor.min(s.rows.len().saturating_sub(1));
    s.scroll = s.scroll.min(s.rows.len().saturating_sub(1));
}

/// Where the cursor is, independent of the row layout: `(hunk, line)`.
fn anchor(s: &AppState) -> Option<(usize, Option<usize>)> {
    let r = s.rows.get(s.cursor)?;
    Some((r.hunk(), r.lines().first().copied()))
}

fn restore_anchor(s: &mut AppState, a: Option<(usize, Option<usize>)>) {
    let Some((h, l)) = a else { return };
    let found = s
        .rows
        .iter()
        .position(|r| r.hunk() == h && l.is_some_and(|l| r.lines().contains(&l)))
        .or_else(|| {
            s.rows
                .iter()
                .position(|r| matches!(r, Row::HunkHeader(x) if *x == h))
        });
    s.cursor = found.unwrap_or(0);
}

/// Apply a change that alters row layout (view mode, width) while keeping the cursor on the same line.
fn reflow(s: &mut AppState, f: impl FnOnce(&mut AppState)) {
    let a = anchor(s);
    f(s);
    s.visual = None;
    rebuild_rows(s);
    restore_anchor(s, a);
    ensure_visible(s);
}

fn ensure_visible(s: &mut AppState) {
    let h = s.diff_view_height().max(1);
    if s.rows.is_empty() {
        s.cursor = 0;
        s.scroll = 0;
        return;
    }
    s.cursor = s.cursor.min(s.rows.len() - 1);
    if s.cursor < s.scroll {
        s.scroll = s.cursor;
        return;
    }
    // Advance scroll until the cursor row fits entirely.
    while s.scroll < s.cursor {
        let used: usize = (s.scroll..=s.cursor).map(|i| s.row_height(i)).sum();
        if used <= h {
            break;
        }
        s.scroll += 1;
    }
}

fn ensure_file_visible(s: &mut AppState) {
    let h = s.files_view_height().max(1);
    if s.selected < s.files_scroll {
        s.files_scroll = s.selected;
    } else if s.selected >= s.files_scroll + h {
        s.files_scroll = s.selected + 1 - h;
    }
}

fn set_cursor(s: &mut AppState, row: usize, to_top: bool) {
    s.cursor = row.min(s.rows.len().saturating_sub(1));
    if to_top {
        s.scroll = s.cursor;
    }
    ensure_visible(s);
}

fn move_cursor(s: &mut AppState, delta: isize) {
    if s.rows.is_empty() {
        return;
    }
    let max = s.rows.len() as isize - 1;
    s.cursor = (s.cursor as isize + delta).clamp(0, max) as usize;
    ensure_visible(s);
}

// ---------------------------------------------------------------- loading

fn on_comparison(
    s: &mut AppState,
    generation: u64,
    result: Result<Box<super::msg::Loaded>, String>,
) -> Vec<Cmd> {
    if generation != s.generation {
        return vec![];
    }
    s.loading = false;
    match result {
        Err(e) => {
            s.restore_path = None;
            s.pending_cursor = None;
            if s.resolved.is_none() {
                s.load_error = Some(e);
            } else {
                s.requested = current_cmp(s);
                toast(s, e, ToastKind::Error);
            }
            vec![]
        }
        Ok(l) => {
            let l = *l;
            let mut pre = Vec::new();
            let same = |a: &crate::git::Resolved, b: &crate::git::Resolved| {
                (&a.label, &a.old_rev, &a.new_rev) == (&b.label, &b.old_rev, &b.new_rev)
            };
            if s.resolved
                .as_ref()
                .is_some_and(|old| !same(old, &l.resolved))
            {
                // A different comparison: explanations of the old one no longer apply.
                s.explanations.clear();
                s.drawer.target.clear();
                s.drawer.status = DrawerStatus::Idle;
                s.drawer.scroll = 0;
                s.drawer_path = None;
                s.last_explain = None;
                if let Some(r) = s.inflight.take() {
                    pre.push(Cmd::CancelExplain { req: r.req });
                }
            }
            s.resolved = Some(l.resolved);
            s.head = Some(l.head);
            s.now = l.now;
            s.files = l.files;
            s.load_error = None;
            s.patches.clear();
            s.highlights.clear();
            s.visual = None;
            let restored = s
                .restore_path
                .take()
                .and_then(|p| s.files.iter().position(|f| f.path == p));
            let idx = restored.unwrap_or(0);
            if restored.is_none() {
                // The previously selected file is gone; do not apply its cursor to another file.
                s.pending_cursor = None;
            }
            if s.files.is_empty() {
                s.selected = 0;
                s.rows.clear();
                s.cursor = 0;
                s.scroll = 0;
                s.pending_cursor = None;
                return vec![];
            }
            let keep = s.pending_cursor.take();
            let cmds = select_file(s, idx);
            s.pending_cursor = keep;
            // If the patch is already available (it is not after a clear) apply immediately.
            let mut cmds = cmds;
            cmds.extend(settle(s));
            pre.extend(cmds);
            pre
        }
    }
}

fn select_file(s: &mut AppState, idx: usize) -> Vec<Cmd> {
    if s.files.is_empty() {
        return vec![];
    }
    s.selected = idx.min(s.files.len() - 1);
    s.cursor = 0;
    s.scroll = 0;
    s.visual = None;
    ensure_file_visible(s);
    let mut cmds = Vec::new();
    let entry = s.files[s.selected].clone();
    if !s.patches.contains_key(&entry.path) {
        s.patches.insert(entry.path.clone(), PatchState::Loading);
        cmds.push(Cmd::LoadPatch {
            generation: s.generation,
            entry,
            opts: opts(s),
        });
    }
    cmds.extend(settle(s));
    cmds
}

/// Called whenever the selected file's patch may have become available: rebuild rows and
/// apply any pending jump or cursor restoration.
fn settle(s: &mut AppState) -> Vec<Cmd> {
    rebuild_rows(s);
    if !matches!(
        s.patch(),
        Some(PatchState::Ready(_) | PatchState::Failed(_))
    ) {
        return vec![];
    }
    if let Some(c) = s.pending_cursor.take() {
        set_cursor(s, c, false);
    }
    let Some(j) = s.pending_jump else {
        return vec![];
    };
    let starts = layout::hunk_starts(&s.rows);
    let target = match j {
        Jump::FirstHunk => starts.first(),
        Jump::LastHunk => starts.last(),
    };
    if let Some(&r) = target {
        s.pending_jump = None;
        set_cursor(s, r, true);
        return vec![];
    }
    // No hunks here (binary, rename only, collapsed): keep going in the same direction.
    match j {
        Jump::FirstHunk if s.selected + 1 < s.files.len() => select_file(s, s.selected + 1),
        Jump::LastHunk if s.selected > 0 => select_file(s, s.selected - 1),
        _ => {
            s.pending_jump = None;
            toast(
                s,
                if j == Jump::FirstHunk {
                    "No more hunks"
                } else {
                    "No earlier hunks"
                },
                ToastKind::Info,
            );
            vec![]
        }
    }
}

fn on_patch(
    s: &mut AppState,
    generation: u64,
    path: String,
    result: Result<crate::diff::model::FileDiff, String>,
) -> Vec<Cmd> {
    if generation != s.generation {
        return vec![];
    }
    let mut cmds = Vec::new();
    match result {
        Ok(f) => {
            let f = Arc::new(f);
            if !f.binary && !f.hunks.is_empty() {
                cmds.push(Cmd::Highlight {
                    generation,
                    path: path.clone(),
                    file: f.clone(),
                });
            }
            s.highlights.remove(&path);
            s.patches.insert(path.clone(), PatchState::Ready(f));
        }
        Err(e) => {
            s.patches.insert(path.clone(), PatchState::Failed(e));
        }
    }
    if s.selected_path() == Some(path.as_str()) {
        cmds.extend(settle(s));
    }
    cmds
}

// ---------------------------------------------------------------- keys

fn on_key(s: &mut AppState, ev: KeyEvent) -> Vec<Cmd> {
    if ev.kind == KeyEventKind::Release {
        return vec![];
    }
    if ev.code == KeyCode::Char('c') && ev.modifiers.contains(KeyModifiers::CONTROL) {
        return quit(s);
    }
    if s.overlay.is_some() {
        return on_overlay_key(s, ev);
    }
    let Some(action) = keymap::lookup(&keymap::main_ctxs(s.diff_focused()), &ev) else {
        return vec![];
    };
    on_action(s, action)
}

fn quit(s: &mut AppState) -> Vec<Cmd> {
    s.quit = true;
    let mut cmds = Vec::new();
    if let Some(r) = s.inflight.take() {
        cmds.push(Cmd::CancelExplain { req: r.req });
    }
    cmds.push(Cmd::Quit);
    cmds
}

fn on_action(s: &mut AppState, a: Action) -> Vec<Cmd> {
    let diff = s.diff_focused();
    match a {
        Action::Quit => quit(s),
        Action::Help => {
            s.overlay = Some(Overlay::Help { scroll: 0 });
            vec![]
        }
        Action::ModeMenu => {
            s.overlay = Some(Overlay::ModeMenu {
                sel: s.requested.mode_index(),
            });
            vec![]
        }
        Action::Refresh => {
            toast(s, "Refreshing…", ToastKind::Info);
            reload_keeping_position(s)
        }
        Action::ToggleFocus => {
            s.focus = if diff { Focus::Files } else { Focus::Diff };
            vec![]
        }
        Action::ToggleSideBySide => {
            reflow(s, |s| {
                s.view = if s.view == layout::ViewMode::Side {
                    layout::ViewMode::Unified
                } else {
                    layout::ViewMode::Side
                };
            });
            if s.side_by_side_fallback() {
                toast(
                    s,
                    format!(
                        "Side-by-side needs {} columns; showing unified",
                        geo::SIDE_MIN_WIDTH
                    ),
                    ToastKind::Info,
                );
            }
            vec![]
        }
        Action::ToggleWhitespace => {
            s.ignore_ws = !s.ignore_ws;
            toast(
                s,
                format!(
                    "Ignore whitespace: {}",
                    if s.ignore_ws { "on" } else { "off" }
                ),
                ToastKind::Info,
            );
            reload_keeping_position(s)
        }
        Action::ToggleWrap => {
            s.wrap = !s.wrap;
            let note = if s.effective_view() == layout::ViewMode::Side {
                " (applies to the unified view)"
            } else {
                ""
            };
            toast(
                s,
                format!("Wrap: {}{note}", if s.wrap { "on" } else { "off" }),
                ToastKind::Info,
            );
            ensure_visible(s);
            vec![]
        }
        Action::ToggleDrawer => {
            s.drawer.open = !s.drawer.open;
            ensure_visible(s);
            vec![]
        }
        Action::CycleTemplate => {
            if !s.templates.is_empty() {
                s.template_idx = (s.template_idx + 1) % s.templates.len();
            }
            let name = s
                .current_template()
                .map(|t| t.name.clone())
                .unwrap_or_default();
            toast(s, format!("Prompt template: {name}"), ToastKind::Info);
            vec![]
        }
        Action::Cancel => {
            if s.visual.is_some() {
                s.visual = None;
                vec![]
            } else {
                cancel_explain(s)
            }
        }
        Action::Up => {
            if diff {
                move_cursor(s, -1)
            } else {
                return step_file(s, -1);
            }
            vec![]
        }
        Action::Down => {
            if diff {
                move_cursor(s, 1)
            } else {
                return step_file(s, 1);
            }
            vec![]
        }
        Action::PageUp => {
            let n = s.diff_view_height().max(1) as isize;
            if diff {
                move_cursor(s, -n)
            } else {
                return step_file(s, -n);
            }
            vec![]
        }
        Action::PageDown => {
            let n = s.diff_view_height().max(1) as isize;
            if diff {
                move_cursor(s, n)
            } else {
                return step_file(s, n);
            }
            vec![]
        }
        Action::Top => {
            if diff {
                set_cursor(s, 0, false);
                vec![]
            } else {
                select_file(s, 0)
            }
        }
        Action::Bottom => {
            if diff {
                set_cursor(s, s.rows.len().saturating_sub(1), false);
                vec![]
            } else {
                select_file(s, s.files.len().saturating_sub(1))
            }
        }
        Action::NextFile => step_file(s, 1),
        Action::PrevFile => step_file(s, -1),
        Action::NextHunk => jump_hunk(s, true),
        Action::PrevHunk => jump_hunk(s, false),
        Action::Select => {
            s.focus = if diff { Focus::Files } else { Focus::Diff };
            vec![]
        }
        Action::ToggleCollapse => {
            if let Some(p) = s.selected_path().map(str::to_string) {
                if !s.collapsed.remove(&p) {
                    s.collapsed.insert(p);
                }
                s.visual = None;
                s.cursor = 0;
                s.scroll = 0;
                rebuild_rows(s);
            }
            vec![]
        }
        Action::LoadFull => load_full(s),
        Action::ToggleDots => toggle_dots(s),
        Action::Visual => {
            if s.rows.is_empty() {
                return vec![];
            }
            s.visual = if s.visual.is_some() {
                None
            } else {
                Some(s.cursor)
            };
            vec![]
        }
        Action::CopyHunk => copy(s, false),
        Action::CopyFile => copy(s, true),
        Action::ExplainHunk => explain(s, false),
        Action::ExplainFile => explain(s, true),
        Action::Regenerate => regenerate(s),
        Action::DrawerGrow | Action::DrawerShrink => {
            let cur = s.areas().drawer.map_or(0, |d| d.height);
            if cur == 0 {
                toast(s, "Open the drawer first (d)", ToastKind::Info);
            } else {
                let step = 2i32;
                let want = cur as i32 + if a == Action::DrawerGrow { step } else { -step };
                s.drawer_height = Some(want.clamp(0, u16::MAX as i32) as u16);
                ensure_visible(s);
            }
            vec![]
        }
        Action::DrawerUp => {
            s.drawer.scroll = s.drawer.scroll.saturating_sub(1);
            vec![]
        }
        Action::DrawerDown => {
            s.drawer.scroll = s.drawer.scroll.saturating_add(1);
            vec![]
        }
        // Overlay-only actions.
        Action::PickMode(_) | Action::Backspace | Action::ClearFilter => vec![],
    }
}

fn step_file(s: &mut AppState, delta: isize) -> Vec<Cmd> {
    if s.files.is_empty() {
        return vec![];
    }
    let max = s.files.len() as isize - 1;
    let next = (s.selected as isize + delta).clamp(0, max) as usize;
    if next == s.selected {
        return vec![];
    }
    select_file(s, next)
}

fn jump_hunk(s: &mut AppState, forward: bool) -> Vec<Cmd> {
    let starts = layout::hunk_starts(&s.rows);
    let here = if forward {
        starts.iter().copied().find(|&r| r > s.cursor)
    } else {
        starts.iter().rev().copied().find(|&r| r < s.cursor)
    };
    if let Some(r) = here {
        s.visual = None;
        set_cursor(s, r, true);
        return vec![];
    }
    if forward && s.selected + 1 < s.files.len() {
        s.pending_jump = Some(Jump::FirstHunk);
        return select_file(s, s.selected + 1);
    }
    if !forward && s.selected > 0 {
        s.pending_jump = Some(Jump::LastHunk);
        return select_file(s, s.selected - 1);
    }
    toast(
        s,
        if forward {
            "No more hunks"
        } else {
            "No earlier hunks"
        },
        ToastKind::Info,
    );
    vec![]
}

fn load_full(s: &mut AppState) -> Vec<Cmd> {
    let truncated = s.current_file().is_some_and(|f| f.truncated);
    if !truncated {
        toast(s, "This patch is not truncated", ToastKind::Info);
        return vec![];
    }
    let entry = s.files[s.selected].clone();
    s.patches.insert(entry.path.clone(), PatchState::Loading);
    s.pending_cursor = Some(s.cursor);
    rebuild_rows(s);
    vec![Cmd::LoadPatch {
        generation: s.generation,
        entry,
        opts: opts(s).unlimited(),
    }]
}

fn toggle_dots(s: &mut AppState) -> Vec<Cmd> {
    match current_cmp(s) {
        Comparison::Range {
            base,
            target,
            three_dot,
        } => {
            let cmp = Comparison::Range {
                base,
                target,
                three_dot: !three_dot,
            };
            s.restore_path = s.selected_path().map(str::to_string);
            start_load(s, cmp)
        }
        _ => {
            toast(
                s,
                "Two-dot / three-dot applies to branch comparisons",
                ToastKind::Info,
            );
            vec![]
        }
    }
}

// ---------------------------------------------------------------- copy for AI

fn export_ctx(s: &AppState) -> Option<ExportContext> {
    let r = s.resolved.as_ref()?;
    Some(ExportContext {
        label: r.label.clone(),
        commit: r.commit.clone(),
        merge_base: r.merge_base.clone(),
        now: s.now,
    })
}

/// The hunk, visual range or whole file to export. Selected line pairs follow display order.
fn selection_scope(s: &AppState, whole_file: bool) -> Option<Scope> {
    if whole_file {
        return Some(Scope::File);
    }
    if let Some((a, b)) = s.visual_range() {
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for r in s.rows.get(a..=b.min(s.rows.len().saturating_sub(1)))? {
            pairs.extend(r.lines().into_iter().map(|l| (r.hunk(), l)));
        }
        pairs.sort_unstable();
        pairs.dedup();
        if !pairs.is_empty() {
            return Some(Scope::Lines(pairs));
        }
    }
    Some(Scope::Hunk(s.rows.get(s.cursor)?.hunk()))
}

struct Built {
    text: String,
    what: String,
}

fn build(s: &AppState, whole_file: bool, prefix: Option<&str>) -> Result<Built, &'static str> {
    let Some(file) = s.current_file() else {
        return Err(if matches!(s.patch(), Some(PatchState::Loading)) {
            "Diff is still loading"
        } else {
            "Nothing selected"
        });
    };
    let scope = selection_scope(s, whole_file).ok_or("Nothing to copy here")?;
    let ctx = export_ctx(s).ok_or("Nothing loaded yet")?;
    let sn = snippet(&ctx, file, &scope, prefix).ok_or("Nothing to copy for this file")?;
    Ok(Built {
        text: sn.text,
        what: format!("{} ({} {})", sn.what, file.path(), sn.range),
    })
}

fn copy(s: &mut AppState, whole_file: bool) -> Vec<Cmd> {
    let prefix = s.current_template().and_then(|t| t.prefix.clone());
    match build(s, whole_file, prefix.as_deref()) {
        Ok(b) => {
            s.visual = None;
            vec![Cmd::Copy {
                text: b.text,
                what: b.what,
            }]
        }
        Err(m) => {
            toast(s, m, ToastKind::Info);
            vec![]
        }
    }
}

// ---------------------------------------------------------------- AI explain

fn explain(s: &mut AppState, whole_file: bool) -> Vec<Cmd> {
    let Some(id) = s.explainer_id.clone() else {
        toast(
            s,
            "AI explain is not configured. Set [explain] command in the config file (see README).",
            ToastKind::Info,
        );
        return vec![];
    };
    // The explain prompt embeds the same snippet Copy for AI produces, without a template prefix.
    let b = match build(s, whole_file, None) {
        Ok(b) => b,
        Err(m) => {
            toast(s, m, ToastKind::Info);
            return vec![];
        }
    };
    s.visual = None;
    let prompt = explain_prompt(&b.text);
    let key = cache_key(&id, &prompt);
    submit_explain(s, key, prompt, b.what, false)
}

fn regenerate(s: &mut AppState) -> Vec<Cmd> {
    if !s.explain_available() {
        return explain(s, false);
    }
    let Some(last) = s.last_explain.clone() else {
        toast(s, "Nothing to regenerate yet", ToastKind::Info);
        return vec![];
    };
    submit_explain(s, last.key, last.prompt, last.target, true)
}

/// Start a request; a new one supersedes any in flight.
fn submit_explain(
    s: &mut AppState,
    key: String,
    prompt: String,
    target: String,
    force: bool,
) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let path = s.selected_path().unwrap_or_default().to_string();
    if let Some(old) = s.inflight.take() {
        cmds.push(Cmd::CancelExplain { req: old.req });
        if old.path != path {
            set_explain_status(s, &old.path, DrawerStatus::Cancelled, false);
        }
    }
    let req = s.next_req;
    s.next_req += 1;
    s.drawer_path = Some(path.clone());
    let r = ExplainRequest {
        path,
        req,
        key: key.clone(),
        prompt: prompt.clone(),
        target: target.clone(),
    };
    s.inflight = Some(r.clone());
    s.last_explain = Some(r);
    s.drawer = Drawer {
        open: true,
        target,
        status: DrawerStatus::Loading,
        scroll: 0,
    };
    cmds.push(Cmd::Explain {
        req,
        key,
        prompt,
        force,
    });
    cmds
}

fn cancel_explain(s: &mut AppState) -> Vec<Cmd> {
    match s.inflight.take() {
        Some(r) => {
            set_explain_status(s, &r.path, DrawerStatus::Cancelled, false);
            vec![Cmd::CancelExplain { req: r.req }]
        }
        None => vec![],
    }
}

fn on_ai_done(
    s: &mut AppState,
    req: u64,
    result: Result<super::msg::AiOutput, ExplainError>,
) -> Vec<Cmd> {
    // Anything that is not the current request was cancelled or superseded.
    if s.inflight.as_ref().map(|r| r.req) != Some(req) {
        return vec![];
    }
    let path = s.inflight.take().map(|r| r.path).unwrap_or_default();
    match result {
        Ok(o) => {
            let shown = set_explain_status(
                s,
                &path,
                DrawerStatus::Ready {
                    text: o.text,
                    cached: o.cached,
                },
                true,
            );
            if !(shown && s.drawer.open) {
                let msg = if shown {
                    "Explanation ready (press d to view)".to_string()
                } else {
                    format!("Explanation ready for {path}")
                };
                toast(s, msg, ToastKind::Info);
            }
        }
        Err(ExplainError::Cancelled) => {
            set_explain_status(s, &path, DrawerStatus::Cancelled, false);
        }
        Err(e) => {
            let msg = e.to_string();
            let shown = set_explain_status(s, &path, DrawerStatus::Error(msg.clone()), false);
            if !(shown && s.drawer.open) {
                toast(
                    s,
                    format!("Explain failed: {}", msg.lines().next().unwrap_or("")),
                    ToastKind::Error,
                );
            }
        }
    }
    vec![]
}

// ---------------------------------------------------------------- overlays

fn on_overlay_key(s: &mut AppState, ev: KeyEvent) -> Vec<Cmd> {
    let ctx = match s.overlay {
        Some(Overlay::ModeMenu { .. }) => Ctx::ModeMenu,
        Some(Overlay::Commits(_)) => Ctx::CommitPicker,
        Some(Overlay::Branches(_)) => Ctx::BranchPicker,
        Some(Overlay::Help { .. }) => Ctx::Help,
        None => return vec![],
    };
    let Some(action) = keymap::lookup(&[ctx], &ev) else {
        // Unbound printable characters type into the picker filter.
        if let KeyCode::Char(c) = ev.code
            && !ev.modifiers.contains(KeyModifiers::CONTROL)
            && !ev.modifiers.contains(KeyModifiers::ALT)
        {
            return filter_edit(s, |f| f.push(c));
        }
        return vec![];
    };
    match (ctx, action) {
        (Ctx::ModeMenu, Action::Up) => mode_move(s, -1),
        (Ctx::ModeMenu, Action::Down) => mode_move(s, 1),
        (Ctx::ModeMenu, Action::Select) => {
            let sel = if let Some(Overlay::ModeMenu { sel }) = s.overlay {
                sel
            } else {
                0
            };
            choose_mode(s, sel as u8)
        }
        (Ctx::ModeMenu, Action::PickMode(n)) => choose_mode(s, n),
        (Ctx::Help, Action::Up) => help_scroll(s, -1),
        (Ctx::Help, Action::Down) => help_scroll(s, 1),
        (Ctx::BranchPicker, Action::Cancel) => branch_back(s),
        (_, Action::Cancel) => {
            s.overlay = None;
            s.overlay_generation += 1;
            vec![]
        }
        (Ctx::CommitPicker | Ctx::BranchPicker, Action::Up) => picker_move(s, -1),
        (Ctx::CommitPicker | Ctx::BranchPicker, Action::Down) => picker_move(s, 1),
        (Ctx::CommitPicker | Ctx::BranchPicker, Action::PageUp) => picker_move(s, -10),
        (Ctx::CommitPicker | Ctx::BranchPicker, Action::PageDown) => picker_move(s, 10),
        (Ctx::CommitPicker | Ctx::BranchPicker, Action::Backspace) => filter_edit(s, |f| {
            f.pop();
        }),
        (Ctx::CommitPicker | Ctx::BranchPicker, Action::ClearFilter) => {
            filter_edit(s, |f| f.clear())
        }
        (Ctx::CommitPicker, Action::Select) => pick_commit(s),
        (Ctx::BranchPicker, Action::Select) => pick_branch(s),
        (Ctx::BranchPicker, Action::ToggleDots) => {
            if let Some(Overlay::Branches(p)) = &mut s.overlay {
                p.three_dot = !p.three_dot;
            }
            vec![]
        }
        _ => vec![],
    }
}

fn mode_move(s: &mut AppState, d: isize) -> Vec<Cmd> {
    if let Some(Overlay::ModeMenu { sel }) = &mut s.overlay {
        *sel = (*sel as isize + d).clamp(0, 3) as usize;
    }
    vec![]
}

fn help_scroll(s: &mut AppState, d: i16) -> Vec<Cmd> {
    if let Some(Overlay::Help { scroll }) = &mut s.overlay {
        *scroll = scroll.saturating_add_signed(d);
    }
    vec![]
}

fn choose_mode(s: &mut AppState, n: u8) -> Vec<Cmd> {
    s.overlay = None;
    match n {
        0 => start_load(s, Comparison::WorkingTree),
        1 => start_load(s, Comparison::Head),
        2 => {
            s.overlay_generation += 1;
            let generation = s.overlay_generation;
            s.overlay = Some(Overlay::Commits(CommitPicker {
                generation,
                filter: String::new(),
                commits: vec![],
                sel: 0,
                loading: true,
                exhausted: false,
                error: None,
            }));
            vec![Cmd::LoadCommits {
                generation,
                skip: 0,
                limit: COMMIT_PAGE,
            }]
        }
        _ => {
            s.overlay_generation += 1;
            let generation = s.overlay_generation;
            let three_dot = match current_cmp(s) {
                Comparison::Range { three_dot, .. } => three_dot,
                _ => true,
            };
            s.overlay = Some(Overlay::Branches(BranchPicker {
                generation,
                stage: BranchStage::Base,
                base: None,
                refs: vec![],
                filter: String::new(),
                sel: 0,
                three_dot,
                loading: true,
                error: None,
            }));
            vec![Cmd::LoadRefs { generation }]
        }
    }
}

pub fn filtered_commits(p: &CommitPicker) -> Vec<usize> {
    filter_commits(&p.commits, &p.filter)
}

pub fn filtered_refs(p: &BranchPicker) -> Vec<usize> {
    let q = p.filter.to_lowercase();
    p.refs
        .iter()
        .enumerate()
        .filter(|(_, r)| q.is_empty() || r.name.to_lowercase().contains(&q))
        .map(|(i, _)| i)
        .collect()
}

fn on_commits(
    s: &mut AppState,
    generation: u64,
    skip: usize,
    result: Result<Vec<crate::git::CommitInfo>, String>,
) -> Vec<Cmd> {
    let Some(Overlay::Commits(p)) = &mut s.overlay else {
        return vec![];
    };
    if p.generation != generation || skip != p.commits.len() {
        return vec![];
    }
    p.loading = false;
    match result {
        Ok(list) => {
            p.exhausted = list.len() < COMMIT_PAGE;
            p.commits.extend(list);
        }
        Err(e) => p.error = Some(e),
    }
    more_commits(s)
}

/// Request the next page when the visible list is running short.
fn more_commits(s: &mut AppState) -> Vec<Cmd> {
    let Some(Overlay::Commits(p)) = &mut s.overlay else {
        return vec![];
    };
    if p.loading || p.exhausted || p.error.is_some() {
        return vec![];
    }
    let n = filtered_commits(p).len();
    let capped = !p.filter.is_empty() && p.commits.len() >= FILTER_SCAN_CAP;
    if capped || n >= p.sel + 15 {
        return vec![];
    }
    p.loading = true;
    vec![Cmd::LoadCommits {
        generation: p.generation,
        skip: p.commits.len(),
        limit: COMMIT_PAGE,
    }]
}

fn picker_move(s: &mut AppState, d: isize) -> Vec<Cmd> {
    match &mut s.overlay {
        Some(Overlay::Commits(p)) => {
            let n = filtered_commits(p).len();
            p.sel = (p.sel as isize + d).clamp(0, n.saturating_sub(1) as isize) as usize;
            more_commits(s)
        }
        Some(Overlay::Branches(p)) => {
            let n = filtered_refs(p).len();
            p.sel = (p.sel as isize + d).clamp(0, n.saturating_sub(1) as isize) as usize;
            vec![]
        }
        _ => vec![],
    }
}

fn filter_edit(s: &mut AppState, f: impl FnOnce(&mut String)) -> Vec<Cmd> {
    match &mut s.overlay {
        Some(Overlay::Commits(p)) => {
            f(&mut p.filter);
            p.sel = 0;
            more_commits(s)
        }
        Some(Overlay::Branches(p)) => {
            f(&mut p.filter);
            p.sel = 0;
            vec![]
        }
        _ => vec![],
    }
}

fn pick_commit(s: &mut AppState) -> Vec<Cmd> {
    let Some(Overlay::Commits(p)) = &s.overlay else {
        return vec![];
    };
    let list = filtered_commits(p);
    let Some(&i) = list.get(p.sel) else {
        return vec![];
    };
    let sha = p.commits[i].sha.clone();
    s.overlay = None;
    start_load(s, Comparison::Commit(sha))
}

fn pick_branch(s: &mut AppState) -> Vec<Cmd> {
    let Some(Overlay::Branches(p)) = &mut s.overlay else {
        return vec![];
    };
    let list = filtered_refs(p);
    let Some(&i) = list.get(p.sel) else {
        return vec![];
    };
    let name = p.refs[i].name.clone();
    match p.stage {
        BranchStage::Base => {
            p.base = Some(name);
            p.stage = BranchStage::Target;
            p.filter.clear();
            p.sel = 0;
            vec![]
        }
        BranchStage::Target => {
            let cmp = Comparison::Range {
                base: p.base.clone().unwrap_or_default(),
                target: name,
                three_dot: p.three_dot,
            };
            s.overlay = None;
            start_load(s, cmp)
        }
    }
}

fn branch_back(s: &mut AppState) -> Vec<Cmd> {
    if let Some(Overlay::Branches(p)) = &mut s.overlay
        && p.stage == BranchStage::Target
    {
        p.stage = BranchStage::Base;
        p.base = None;
        p.filter.clear();
        p.sel = 0;
        return vec![];
    }
    s.overlay = None;
    s.overlay_generation += 1;
    vec![]
}

// ---------------------------------------------------------------- mouse

fn on_mouse(s: &mut AppState, m: MouseEvent) -> Vec<Cmd> {
    if s.overlay.is_some() {
        return vec![];
    }
    let areas = s.areas();
    let (x, y) = (m.column, m.row);
    match m.kind {
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
            let down = m.kind == MouseEventKind::ScrollDown;
            if geo::contains(areas.files, x, y) {
                let max = s.files.len().saturating_sub(s.files_view_height().max(1));
                s.files_scroll = if down {
                    (s.files_scroll + WHEEL_STEP).min(max)
                } else {
                    s.files_scroll.saturating_sub(WHEEL_STEP)
                };
            } else if areas.drawer.is_some_and(|d| geo::contains(d, x, y)) {
                s.drawer.scroll = if down {
                    s.drawer.scroll.saturating_add(WHEEL_STEP as u16)
                } else {
                    s.drawer.scroll.saturating_sub(WHEEL_STEP as u16)
                };
            } else if geo::contains(areas.diff, x, y) {
                let last = s.rows.len().saturating_sub(1);
                s.scroll = if down {
                    (s.scroll + WHEEL_STEP).min(last)
                } else {
                    s.scroll.saturating_sub(WHEEL_STEP)
                };
                keep_cursor_in_view(s);
            }
            vec![]
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if let Some(d) = areas.drawer
                && geo::contains(d, x, y)
            {
                // The top border is the drag handle for resizing.
                s.drawer_drag = y == d.y;
            } else if geo::contains(areas.files, x, y) {
                let inner = geo::inner(areas.files);
                s.focus = Focus::Files;
                if geo::contains(inner, x, y) {
                    let idx = s.files_scroll + (y - inner.y) as usize;
                    if idx < s.files.len() {
                        return select_file(s, idx);
                    }
                }
            } else if geo::contains(areas.diff, x, y) {
                s.focus = Focus::Diff;
                let inner = geo::inner(areas.diff);
                if geo::contains(inner, x, y) {
                    let off = (y - inner.y) as usize;
                    if let Some(&(row, _, _)) = s
                        .visible_rows()
                        .iter()
                        .find(|&&(_, y0, h)| off >= y0 && off < y0 + h)
                    {
                        s.cursor = row;
                    }
                }
            }
            vec![]
        }
        MouseEventKind::Drag(MouseButton::Left) if s.drawer_drag => {
            s.drawer_height = Some(areas.bar.y.saturating_sub(y));
            ensure_visible(s);
            vec![]
        }
        MouseEventKind::Up(MouseButton::Left) => {
            s.drawer_drag = false;
            vec![]
        }
        _ => vec![],
    }
}

fn keep_cursor_in_view(s: &mut AppState) {
    let vis = s.visible_rows();
    if let (Some(first), Some(last)) = (vis.first(), vis.last()) {
        s.cursor = s.cursor.clamp(first.0, last.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::msg::{AiOutput, Loaded};
    use crate::config::PromptTemplate;
    use crate::diff::model::{FileEntry, Status};
    use crate::diff::parse::parse_patch;
    use crate::git::{CommitInfo, HeadState, RefInfo, RefKind, Resolved};
    use crossterm::event::KeyEventState;

    const A: &str = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n@@ -20,2 +20,3 @@\n x\n y\n+z\n";
    const B: &str = "diff --git a/b.txt b/b.txt\n--- a/b.txt\n+++ b/b.txt\n@@ -1,2 +1,2 @@\n-old\n+new\n same\n@@ -30,1 +30,2 @@\n k\n+m\n";

    fn entry(path: &str) -> FileEntry {
        FileEntry {
            status: Status::Modified,
            path: path.into(),
            old_path: None,
            added: Some(1),
            deleted: Some(1),
            binary: false,
            untracked: false,
        }
    }

    fn resolved(cmp: Comparison) -> Resolved {
        Resolved {
            cmp,
            diff_revs: vec![],
            label: "main...feature".into(),
            commit: None,
            old_rev: None,
            new_rev: None,
            merge_base: None,
        }
    }

    fn init(explainer: Option<&str>) -> AppState {
        AppState::new(InitOptions {
            comparison: Comparison::Head,
            side_by_side: false,
            templates: vec![
                PromptTemplate {
                    name: "review".into(),
                    prefix: Some("Review this:".into()),
                },
                PromptTemplate {
                    name: "none".into(),
                    prefix: None,
                },
            ],
            explainer_id: explainer.map(String::from),
            size: (100, 30),
        })
    }

    /// State with files a.txt and b.txt loaded, patches ready, a.txt selected.
    fn loaded(explainer: Option<&str>) -> AppState {
        let mut s = init(explainer);
        let cmds = start(&mut s);
        assert!(matches!(cmds[0], Cmd::LoadComparison { .. }));
        let l = Loaded {
            resolved: resolved(Comparison::Head),
            files: vec![entry("a.txt"), entry("b.txt")],
            head: HeadState::Branch("main".into()),
            now: 0,
        };
        let cmds = cmp_loaded(&mut s, Ok(Box::new(l)));
        assert!(matches!(cmds[0], Cmd::LoadPatch { .. }));
        for (path, text) in [("a.txt", A), ("b.txt", B)] {
            let f = parse_patch(text).remove(0);
            s.patches
                .insert(path.into(), PatchState::Ready(Arc::new(f)));
        }
        rebuild_rows(&mut s);
        s
    }

    fn cmp_loaded(s: &mut AppState, result: Result<Box<Loaded>, String>) -> Vec<Cmd> {
        let generation = s.generation;
        update(s, Msg::ComparisonLoaded { generation, result })
    }
    fn patch_loaded(
        s: &mut AppState,
        path: String,
        result: Result<crate::diff::model::FileDiff, String>,
    ) -> Vec<Cmd> {
        let generation = s.generation;
        update(
            s,
            Msg::PatchLoaded {
                generation,
                path,
                result,
            },
        )
    }

    fn key(s: &mut AppState, c: char) -> Vec<Cmd> {
        let mods = if c.is_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        update(
            s,
            Msg::Key(KeyEvent {
                code: KeyCode::Char(c),
                modifiers: mods,
                kind: KeyEventKind::Press,
                state: KeyEventState::NONE,
            }),
        )
    }
    fn code(s: &mut AppState, c: KeyCode) -> Vec<Cmd> {
        update(
            s,
            Msg::Key(KeyEvent {
                code: c,
                modifiers: KeyModifiers::NONE,
                kind: KeyEventKind::Press,
                state: KeyEventState::NONE,
            }),
        )
    }
    fn commit(sha: &str, subject: &str) -> CommitInfo {
        CommitInfo {
            sha: sha.into(),
            short: sha[..4].into(),
            author: "A".into(),
            time: 0,
            subject: subject.into(),
        }
    }
    fn click(s: &mut AppState, x: u16, y: u16) -> Vec<Cmd> {
        update(
            s,
            Msg::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: x,
                row: y,
                modifiers: KeyModifiers::NONE,
            }),
        )
    }
    fn wheel(s: &mut AppState, x: u16, y: u16, down: bool) {
        let kind = if down {
            MouseEventKind::ScrollDown
        } else {
            MouseEventKind::ScrollUp
        };
        update(
            s,
            Msg::Mouse(MouseEvent {
                kind,
                column: x,
                row: y,
                modifiers: KeyModifiers::NONE,
            }),
        );
    }

    // ---- navigation (4.1)

    #[test]
    fn initial_load_selects_first_file_and_requests_its_patch() {
        let mut s = init(None);
        start(&mut s);
        let l = Loaded {
            resolved: resolved(Comparison::Head),
            files: vec![entry("a.txt")],
            head: HeadState::Branch("main".into()),
            now: 0,
        };
        let cmds = cmp_loaded(&mut s, Ok(Box::new(l)));
        assert!(matches!(&cmds[0], Cmd::LoadPatch { entry, .. } if entry.path == "a.txt"));
        assert!(!s.loading);
        assert!(matches!(s.patch(), Some(PatchState::Loading)));
    }

    #[test]
    fn next_hunk_moves_within_then_across_files() {
        let mut s = loaded(None);
        key(&mut s, ']');
        assert_eq!((s.selected, s.rows[s.cursor]), (0, Row::HunkHeader(1)));
        key(&mut s, ']'); // past the last hunk of a.txt: first hunk of b.txt
        assert_eq!(s.selected, 1);
        assert_eq!(s.rows[s.cursor], Row::HunkHeader(0));
        key(&mut s, ']');
        assert_eq!(s.rows[s.cursor], Row::HunkHeader(1));
        key(&mut s, ']'); // nothing further
        assert_eq!(s.selected, 1);
        assert_eq!(s.toast.as_ref().unwrap().text, "No more hunks");
    }

    #[test]
    fn prev_hunk_crosses_files_to_the_last_hunk() {
        let mut s = loaded(None);
        step_file(&mut s, 1);
        assert_eq!(s.cursor, 0);
        key(&mut s, '[');
        assert_eq!(s.selected, 0);
        assert_eq!(s.rows[s.cursor], Row::HunkHeader(1));
        key(&mut s, '[');
        assert_eq!(s.rows[s.cursor], Row::HunkHeader(0));
    }

    #[test]
    fn hunk_jump_waits_for_an_unloaded_patch_then_lands() {
        let mut s = loaded(None);
        s.patches.remove("b.txt");
        key(&mut s, ']');
        let cmds = key(&mut s, ']');
        assert!(matches!(&cmds[..], [Cmd::LoadPatch { entry, .. }] if entry.path == "b.txt"));
        assert_eq!(s.pending_jump, Some(Jump::FirstHunk));
        let f = parse_patch(B).remove(0);
        patch_loaded(&mut s, "b.txt".into(), Ok(f));
        assert_eq!(s.pending_jump, None);
        assert_eq!(s.rows[s.cursor], Row::HunkHeader(0));
    }

    #[test]
    fn hunk_jump_skips_files_without_hunks() {
        let mut s = loaded(None);
        s.files.insert(1, entry("bin.dat"));
        let mut bin = crate::diff::model::FileDiff::empty("bin.dat");
        bin.binary = true;
        s.patches
            .insert("bin.dat".into(), PatchState::Ready(Arc::new(bin)));
        key(&mut s, ']');
        key(&mut s, ']');
        assert_eq!(s.selected_path(), Some("b.txt"));
        assert_eq!(s.rows[s.cursor], Row::HunkHeader(0));
    }

    #[test]
    fn stale_responses_are_dropped() {
        let mut s = loaded(None);
        let old = s.generation;
        let cmds = key(&mut s, 'r');
        assert!(matches!(cmds[0], Cmd::LoadComparison { .. }));
        assert_eq!(s.generation, old + 1);
        // A late comparison and patch from the earlier generation change nothing.
        let l = Loaded {
            resolved: resolved(Comparison::Head),
            files: vec![entry("zzz")],
            head: HeadState::Unborn,
            now: 0,
        };
        update(
            &mut s,
            Msg::ComparisonLoaded {
                generation: old,
                result: Ok(Box::new(l)),
            },
        );
        assert_eq!(s.files.len(), 2);
        assert!(s.loading);
        let f = parse_patch(A).remove(0);
        let before = s.patches.len();
        update(
            &mut s,
            Msg::PatchLoaded {
                generation: old,
                path: "new.txt".into(),
                result: Ok(f),
            },
        );
        assert_eq!(s.patches.len(), before);
    }

    #[test]
    fn refresh_keeps_selected_file_and_cursor() {
        let mut s = loaded(None);
        step_file(&mut s, 1);
        key(&mut s, ']');
        let row = s.cursor;
        key(&mut s, 'r');
        let l = Loaded {
            resolved: resolved(Comparison::Head),
            files: vec![entry("a.txt"), entry("b.txt")],
            head: HeadState::Branch("main".into()),
            now: 0,
        };
        cmp_loaded(&mut s, Ok(Box::new(l)));
        assert_eq!(s.selected_path(), Some("b.txt"));
        patch_loaded(&mut s, "b.txt".into(), Ok(parse_patch(B).remove(0)));
        assert_eq!(s.cursor, row);
    }

    #[test]
    fn refresh_when_file_vanished_falls_back_to_first_file() {
        let mut s = loaded(None);
        step_file(&mut s, 1);
        key(&mut s, 'r');
        let l = Loaded {
            resolved: resolved(Comparison::Head),
            files: vec![entry("a.txt")],
            head: HeadState::Branch("main".into()),
            now: 0,
        };
        cmp_loaded(&mut s, Ok(Box::new(l)));
        assert_eq!(s.selected_path(), Some("a.txt"));
        assert_eq!(s.pending_cursor, None);
    }

    #[test]
    fn load_error_on_first_load_is_shown_and_later_errors_toast() {
        let mut s = init(None);
        start(&mut s);
        cmp_loaded(&mut s, Err("boom".into()));
        assert_eq!(s.load_error.as_deref(), Some("boom"));
        let mut s = loaded(None);
        key(&mut s, 'r');
        cmp_loaded(&mut s, Err("later".into()));
        assert!(s.load_error.is_none());
        assert_eq!(s.toast.as_ref().unwrap().kind, ToastKind::Error);
        assert_eq!(s.files.len(), 2);
    }

    #[test]
    fn cursor_scroll_and_page_movement_stay_in_bounds() {
        let mut s = loaded(None);
        code(&mut s, KeyCode::Tab);
        assert!(s.diff_focused());
        key(&mut s, 'G');
        assert_eq!(s.cursor, s.rows.len() - 1);
        key(&mut s, 'j');
        assert_eq!(s.cursor, s.rows.len() - 1);
        key(&mut s, 'g');
        assert_eq!(s.cursor, 0);
        key(&mut s, 'k');
        assert_eq!(s.cursor, 0);
    }

    #[test]
    fn scrolling_follows_the_cursor_in_a_short_viewport() {
        let mut s = loaded(None);
        s.size = (100, 12);
        code(&mut s, KeyCode::Tab);
        for _ in 0..8 {
            key(&mut s, 'j');
        }
        let h = s.diff_view_height();
        assert!(
            s.cursor >= s.scroll && s.cursor < s.scroll + h,
            "cursor {} scroll {} h {}",
            s.cursor,
            s.scroll,
            h
        );
    }

    #[test]
    fn collapse_hides_rows_and_expand_restores_them() {
        let mut s = loaded(None);
        let n = s.rows.len();
        key(&mut s, 'x');
        assert!(s.rows.is_empty());
        key(&mut s, 'x');
        assert_eq!(s.rows.len(), n);
    }

    #[test]
    fn file_navigation_keys_and_focus() {
        let mut s = loaded(None);
        key(&mut s, 'n');
        assert_eq!(s.selected, 1);
        key(&mut s, 'n');
        assert_eq!(s.selected, 1);
        key(&mut s, 'N');
        assert_eq!(s.selected, 0);
        key(&mut s, 'j');
        assert_eq!(s.selected, 1, "j moves the file list while it has focus");
        code(&mut s, KeyCode::Enter);
        assert!(s.diff_focused());
        key(&mut s, 'q');
        assert!(s.quit);
    }

    #[test]
    fn navigation_continues_while_a_patch_is_loading() {
        let mut s = loaded(None);
        s.patches.remove("b.txt");
        let cmds = key(&mut s, 'n');
        assert!(matches!(&cmds[0], Cmd::LoadPatch { .. }));
        assert!(s.rows.is_empty());
        let cmds = key(&mut s, 'N');
        assert!(cmds.is_empty());
        assert_eq!(s.selected, 0);
        assert!(!s.rows.is_empty());
    }

    // ---- view toggles

    #[test]
    fn side_by_side_falls_back_when_narrow_and_keeps_the_cursor_line() {
        let mut s = loaded(None);
        key(&mut s, 's');
        assert!(s.side_by_side_fallback());
        assert!(s.toast.as_ref().unwrap().text.contains("120"));
        assert_eq!(s.effective_view(), layout::ViewMode::Unified);
        update(&mut s, Msg::Resize(160, 30));
        assert_eq!(s.effective_view(), layout::ViewMode::Side);
        assert!(matches!(s.rows[1], Row::Side { .. }));
        code(&mut s, KeyCode::Tab);
        key(&mut s, 'j');
        key(&mut s, 'j');
        let a = anchor(&s);
        update(&mut s, Msg::Resize(100, 30));
        assert_eq!(s.effective_view(), layout::ViewMode::Unified);
        assert_eq!(anchor(&s).map(|x| x.0), a.map(|x| x.0));
    }

    #[test]
    fn whitespace_toggle_reloads_with_the_option_and_new_generation() {
        let mut s = loaded(None);
        let g = s.generation;
        let cmds = key(&mut s, 'w');
        assert!(s.ignore_ws);
        match &cmds[0] {
            Cmd::LoadComparison {
                generation, opts, ..
            } => {
                assert_eq!(*generation, g + 1);
                assert!(opts.ignore_whitespace);
            }
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn wrap_toggle_flips_state() {
        let mut s = loaded(None);
        key(&mut s, 'W');
        assert!(s.wrap);
        key(&mut s, 'W');
        assert!(!s.wrap);
    }

    #[test]
    fn load_full_requests_an_unlimited_patch_only_for_truncated_files() {
        let mut s = loaded(None);
        code(&mut s, KeyCode::Tab);
        assert!(key(&mut s, 'L').is_empty());
        let mut f = parse_patch(A).remove(0);
        f.truncated = true;
        s.patches
            .insert("a.txt".into(), PatchState::Ready(Arc::new(f)));
        rebuild_rows(&mut s);
        let cmds = key(&mut s, 'L');
        match &cmds[0] {
            Cmd::LoadPatch { opts, .. } => assert_eq!(opts.max_lines, usize::MAX),
            c => panic!("{c:?}"),
        }
    }

    // ---- copy / selection (6.1, 6.3)

    fn copied_text(cmds: &[Cmd]) -> String {
        match &cmds[0] {
            Cmd::Copy { text, .. } => text.clone(),
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn copy_defaults_to_the_hunk_under_the_cursor() {
        let mut s = loaded(None);
        code(&mut s, KeyCode::Tab);
        key(&mut s, 'j'); // inside hunk 0
        let text = copied_text(&key(&mut s, 'y'));
        assert!(text.starts_with("Review this:"), "{text}");
        assert!(text.contains("-two") && text.contains("+TWO"));
        assert!(!text.contains("+z"), "other hunk leaked: {text}");
    }

    #[test]
    fn copy_visual_range_includes_only_selected_lines() {
        let mut s = loaded(None);
        code(&mut s, KeyCode::Tab);
        key(&mut s, 'j');
        key(&mut s, 'j'); // on "-two"
        key(&mut s, 'v');
        key(&mut s, 'j'); // "+TWO"
        let cmds = key(&mut s, 'y');
        let text = copied_text(&cmds);
        assert!(text.contains("-two") && text.contains("+TWO"));
        assert!(!text.contains(" one") && !text.contains(" three"), "{text}");
        assert!(s.visual.is_none(), "selection clears after copy");
    }

    #[test]
    fn copy_range_spanning_hunks_includes_both() {
        let mut s = loaded(None);
        code(&mut s, KeyCode::Tab);
        key(&mut s, 'j'); // " one" in hunk 0
        key(&mut s, 'v');
        key(&mut s, 'G'); // through the end of hunk 1
        let text = copied_text(&key(&mut s, 'y'));
        assert!(text.contains(" one") && text.contains("+z"), "{text}");
        assert_eq!(
            text.matches("\n@@ ").count(),
            2,
            "one header per hunk: {text}"
        );
    }

    #[test]
    fn copy_file_covers_every_hunk_even_from_the_file_list() {
        let mut s = loaded(None);
        let text = copied_text(&key(&mut s, 'c'));
        assert!(text.contains("+TWO") && text.contains("+z"));
    }

    #[test]
    fn esc_clears_visual_selection_first() {
        let mut s = loaded(None);
        code(&mut s, KeyCode::Tab);
        key(&mut s, 'v');
        assert!(s.visual.is_some());
        code(&mut s, KeyCode::Esc);
        assert!(s.visual.is_none());
    }

    #[test]
    fn copy_reports_nothing_to_copy_for_binary_and_loading_files() {
        let mut s = loaded(None);
        s.patches.insert("a.txt".into(), PatchState::Loading);
        rebuild_rows(&mut s);
        assert!(key(&mut s, 'c').is_empty());
        assert!(s.toast.as_ref().unwrap().text.contains("loading"));
    }

    #[test]
    fn template_cycles_and_none_removes_the_prefix() {
        let mut s = loaded(None);
        assert_eq!(s.current_template().unwrap().name, "review");
        key(&mut s, 'Y');
        assert_eq!(s.current_template().unwrap().name, "none");
        assert!(s.toast.as_ref().unwrap().text.contains("none"));
        code(&mut s, KeyCode::Tab);
        key(&mut s, 'j');
        let text = copied_text(&key(&mut s, 'y'));
        assert!(text.starts_with("**Comparison:**"), "{text}");
        key(&mut s, 'Y');
        assert_eq!(s.current_template().unwrap().name, "review");
    }

    #[test]
    fn copied_messages_become_toasts() {
        let mut s = loaded(None);
        update(
            &mut s,
            Msg::Copied {
                what: "hunk".into(),
                result: Ok(CopyMethod::Clipboard),
            },
        );
        assert!(s.toast.as_ref().unwrap().text.contains("Copied hunk"));
        update(
            &mut s,
            Msg::Copied {
                what: "hunk".into(),
                result: Ok(CopyMethod::Osc52),
            },
        );
        assert!(s.toast.as_ref().unwrap().text.contains("OSC 52"));
        update(
            &mut s,
            Msg::Copied {
                what: "hunk".into(),
                result: Err("no display".into()),
            },
        );
        let t = s.toast.as_ref().unwrap();
        assert_eq!(t.kind, ToastKind::Error);
        assert!(t.text.contains("no display"));
    }

    #[test]
    fn toasts_expire_after_their_ticks() {
        let mut s = loaded(None);
        toast(&mut s, "hi", ToastKind::Info);
        for _ in 0..TOAST_TICKS {
            update(&mut s, Msg::Tick);
        }
        assert!(s.toast.is_none());
    }

    // ---- AI explain (7.4)

    #[test]
    fn explain_without_configuration_only_toasts() {
        let mut s = loaded(None);
        assert!(key(&mut s, 'e').is_empty());
        assert!(key(&mut s, 'E').is_empty());
        assert!(s.toast.as_ref().unwrap().text.contains("not configured"));
        assert!(s.inflight.is_none());
        assert!(!s.drawer.open);
    }

    #[test]
    fn explain_hunk_issues_one_request_with_the_shared_prompt() {
        let mut s = loaded(Some("cmd:x"));
        code(&mut s, KeyCode::Tab);
        key(&mut s, 'j');
        let cmds = key(&mut s, 'e');
        let Cmd::Explain {
            req,
            key: k,
            prompt,
            force,
        } = &cmds[0]
        else {
            panic!("{cmds:?}")
        };
        assert!(!force);
        assert_eq!(*req, 1);
        let copy = copied_text(&{
            s.template_idx = 1; // no prefix
            key(&mut s, 'y')
        });
        assert!(
            prompt.ends_with(&copy),
            "explain prompt must embed the copy snippet"
        );
        assert_eq!(k, &cache_key("cmd:x", prompt));
        assert!(s.drawer.open);
        assert_eq!(s.drawer.status, DrawerStatus::Loading);
    }

    #[test]
    fn navigation_continues_while_explain_is_in_flight() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e');
        assert!(s.inflight.is_some());
        code(&mut s, KeyCode::Tab);
        key(&mut s, 'j');
        key(&mut s, ']');
        key(&mut s, 'n');
        assert_eq!(s.selected, 1);
        assert!(s.inflight.is_some());
        // The other file's drawer is its own: empty until it is explained.
        assert_eq!(s.drawer.status, DrawerStatus::Idle);
        key(&mut s, 'N');
        assert_eq!(s.drawer.status, DrawerStatus::Loading);
    }

    fn ai_ok(s: &mut AppState, req: u64, text: &str) {
        update(
            s,
            Msg::AiDone {
                req,
                result: Ok(AiOutput {
                    text: text.into(),
                    cached: false,
                }),
            },
        );
    }

    #[test]
    fn each_file_keeps_its_own_explanation() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e');
        ai_ok(&mut s, 1, "about a");
        key(&mut s, 'n'); // b.txt: nothing requested yet
        assert_eq!(s.drawer.status, DrawerStatus::Idle);
        assert!(s.drawer.target.is_empty());
        assert!(s.last_explain.is_none());
        key(&mut s, 'e');
        ai_ok(&mut s, 2, "about b");
        assert!(matches!(&s.drawer.status, DrawerStatus::Ready { text, .. } if text == "about b"));
        key(&mut s, 'N'); // back to a.txt
        assert!(matches!(&s.drawer.status, DrawerStatus::Ready { text, .. } if text == "about a"));
        assert!(s.drawer.target.contains("a.txt"), "{}", s.drawer.target);
        key(&mut s, 'n');
        assert!(matches!(&s.drawer.status, DrawerStatus::Ready { text, .. } if text == "about b"));
    }

    #[test]
    fn a_result_arriving_after_switching_files_lands_on_its_own_file() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e'); // request 1 for a.txt
        key(&mut s, 'n');
        ai_ok(&mut s, 1, "about a");
        assert_eq!(
            s.drawer.status,
            DrawerStatus::Idle,
            "b.txt must not show a's text"
        );
        assert_eq!(
            s.toast.as_ref().unwrap().text,
            "Explanation ready for a.txt"
        );
        key(&mut s, 'N');
        assert!(matches!(&s.drawer.status, DrawerStatus::Ready { text, .. } if text == "about a"));
    }

    #[test]
    fn regenerate_applies_to_the_selected_files_request() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e');
        ai_ok(&mut s, 1, "about a");
        key(&mut s, 'n');
        assert!(
            key(&mut s, 'R').is_empty(),
            "b.txt has nothing to regenerate yet"
        );
        key(&mut s, 'e');
        ai_ok(&mut s, 2, "about b");
        let cmds = key(&mut s, 'R');
        assert!(
            matches!(&cmds[..], [Cmd::Explain { force: true, .. }]),
            "{cmds:?}"
        );
    }

    #[test]
    fn superseding_from_another_file_marks_the_old_one_cancelled() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e'); // a.txt, loading
        key(&mut s, 'n');
        key(&mut s, 'e'); // b.txt supersedes
        key(&mut s, 'N');
        assert_eq!(s.drawer.status, DrawerStatus::Cancelled);
    }

    #[test]
    fn switching_comparison_forgets_explanations() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e');
        ai_ok(&mut s, 1, "about a");
        let mut l = Loaded {
            resolved: resolved(Comparison::WorkingTree),
            files: vec![entry("a.txt")],
            head: HeadState::Branch("main".into()),
            now: 0,
        };
        l.resolved.label = "Working tree".into();
        s.generation += 1;
        cmp_loaded(&mut s, Ok(Box::new(l)));
        assert_eq!(s.drawer.status, DrawerStatus::Idle);
        assert!(s.explanations.is_empty());
    }

    #[test]
    fn drawer_resizes_with_keys_and_clamps() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, '+');
        assert_eq!(s.toast.as_ref().unwrap().text, "Open the drawer first (d)");
        key(&mut s, 'd');
        let h0 = s.areas().drawer.unwrap().height;
        key(&mut s, '+');
        assert_eq!(s.areas().drawer.unwrap().height, h0 + 2);
        key(&mut s, '-');
        key(&mut s, '-');
        assert_eq!(s.areas().drawer.unwrap().height, h0 - 2);
        for _ in 0..40 {
            key(&mut s, '-');
        }
        assert_eq!(
            s.areas().drawer.unwrap().height,
            crate::ui::layout::DRAWER_MIN
        );
        for _ in 0..100 {
            key(&mut s, '+');
        }
        let a = s.areas();
        assert!(a.diff.height >= crate::ui::layout::DIFF_MIN);
    }

    #[test]
    fn dragging_the_drawer_border_resizes_it() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'd');
        let d = s.areas().drawer.unwrap();
        click(&mut s, d.x + 3, d.y);
        assert!(s.drawer_drag);
        update(
            &mut s,
            Msg::Mouse(MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                column: d.x + 3,
                row: d.y - 4,
                modifiers: KeyModifiers::NONE,
            }),
        );
        assert_eq!(s.areas().drawer.unwrap().height, d.height + 4);
        update(
            &mut s,
            Msg::Mouse(MouseEvent {
                kind: MouseEventKind::Up(MouseButton::Left),
                column: d.x,
                row: d.y,
                modifiers: KeyModifiers::NONE,
            }),
        );
        assert!(!s.drawer_drag);
    }

    #[test]
    fn a_new_request_supersedes_and_cancels_the_old_one() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e');
        let cmds = key(&mut s, 'E');
        assert!(matches!(cmds[0], Cmd::CancelExplain { req: 1 }));
        assert!(matches!(cmds[1], Cmd::Explain { req: 2, .. }));
        // The superseded request's late result is ignored.
        update(
            &mut s,
            Msg::AiDone {
                req: 1,
                result: Ok(AiOutput {
                    text: "old".into(),
                    cached: false,
                }),
            },
        );
        assert_eq!(s.drawer.status, DrawerStatus::Loading);
        update(
            &mut s,
            Msg::AiDone {
                req: 2,
                result: Ok(AiOutput {
                    text: "new".into(),
                    cached: true,
                }),
            },
        );
        assert_eq!(
            s.drawer.status,
            DrawerStatus::Ready {
                text: "new".into(),
                cached: true
            }
        );
        assert!(s.inflight.is_none());
    }

    #[test]
    fn esc_cancels_the_in_flight_explain() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e');
        let cmds = code(&mut s, KeyCode::Esc);
        assert!(matches!(cmds[0], Cmd::CancelExplain { req: 1 }));
        assert_eq!(s.drawer.status, DrawerStatus::Cancelled);
        update(
            &mut s,
            Msg::AiDone {
                req: 1,
                result: Err(ExplainError::Cancelled),
            },
        );
        assert_eq!(s.drawer.status, DrawerStatus::Cancelled);
        assert!(code(&mut s, KeyCode::Esc).is_empty());
    }

    #[test]
    fn explain_failure_and_timeout_show_in_the_drawer() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e');
        update(
            &mut s,
            Msg::AiDone {
                req: 1,
                result: Err(ExplainError::Timeout(std::time::Duration::from_secs(60))),
            },
        );
        match &s.drawer.status {
            DrawerStatus::Error(m) => assert!(m.contains("timed out"), "{m}"),
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn result_arriving_with_drawer_closed_toasts() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e');
        key(&mut s, 'd');
        assert!(!s.drawer.open);
        update(
            &mut s,
            Msg::AiDone {
                req: 1,
                result: Ok(AiOutput {
                    text: "t".into(),
                    cached: false,
                }),
            },
        );
        assert!(s.toast.as_ref().unwrap().text.contains("press d"));
    }

    #[test]
    fn regenerate_resubmits_the_last_request_bypassing_the_cache() {
        let mut s = loaded(Some("cmd:x"));
        assert!(key(&mut s, 'R').is_empty(), "nothing to regenerate yet");
        key(&mut s, 'e');
        update(
            &mut s,
            Msg::AiDone {
                req: 1,
                result: Ok(AiOutput {
                    text: "t".into(),
                    cached: true,
                }),
            },
        );
        let cmds = key(&mut s, 'R');
        assert!(matches!(
            &cmds[0],
            Cmd::Explain {
                req: 2,
                force: true,
                ..
            }
        ));
    }

    #[test]
    fn quitting_cancels_any_in_flight_request() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e');
        let cmds = key(&mut s, 'q');
        assert!(matches!(cmds[0], Cmd::CancelExplain { .. }));
        assert!(matches!(cmds[1], Cmd::Quit));
    }

    #[test]
    fn drawer_scroll_is_independent_of_the_diff() {
        let mut s = loaded(Some("cmd:x"));
        key(&mut s, 'e');
        let cur = s.cursor;
        key(&mut s, 'J');
        key(&mut s, 'J');
        assert_eq!(s.drawer.scroll, 2);
        key(&mut s, 'K');
        assert_eq!(s.drawer.scroll, 1);
        assert_eq!(s.cursor, cur);
    }

    // ---- overlays (5.6)

    #[test]
    fn mode_menu_number_keys_switch_modes() {
        let mut s = loaded(None);
        key(&mut s, 'm');
        assert!(matches!(s.overlay, Some(Overlay::ModeMenu { sel: 1 })));
        let cmds = key(&mut s, '0');
        assert!(s.overlay.is_none());
        assert!(matches!(
            &cmds[0],
            Cmd::LoadComparison {
                cmp: Comparison::WorkingTree,
                ..
            }
        ));
        key(&mut s, 'm');
        let cmds = key(&mut s, '1');
        assert!(matches!(
            &cmds[0],
            Cmd::LoadComparison {
                cmp: Comparison::Head,
                ..
            }
        ));
    }

    #[test]
    fn mode_menu_arrows_and_enter() {
        let mut s = loaded(None);
        key(&mut s, 'm');
        key(&mut s, 'k');
        let cmds = code(&mut s, KeyCode::Enter);
        assert!(matches!(
            &cmds[0],
            Cmd::LoadComparison {
                cmp: Comparison::WorkingTree,
                ..
            }
        ));
        key(&mut s, 'm');
        code(&mut s, KeyCode::Esc);
        assert!(s.overlay.is_none());
    }

    #[test]
    fn commit_picker_flow_filter_and_select() {
        let mut s = loaded(None);
        key(&mut s, 'm');
        let cmds = key(&mut s, '2');
        let Cmd::LoadCommits {
            generation,
            skip: 0,
            limit,
        } = cmds[0]
        else {
            panic!("{cmds:?}")
        };
        assert_eq!(limit, COMMIT_PAGE);
        let list = vec![
            commit("aaaa1111", "fix login bug"),
            commit("bbbb2222", "add search"),
            commit("cccc3333", "fix typo"),
        ];
        update(
            &mut s,
            Msg::CommitsLoaded {
                generation,
                skip: 0,
                result: Ok(list),
            },
        );
        for c in "fix".chars() {
            key(&mut s, c);
        }
        let Some(Overlay::Commits(p)) = &s.overlay else {
            panic!()
        };
        assert_eq!(filtered_commits(p), vec![0, 2]);
        code(&mut s, KeyCode::Down);
        let cmds = code(&mut s, KeyCode::Enter);
        assert!(
            matches!(&cmds[0], Cmd::LoadComparison { cmp: Comparison::Commit(sha), .. } if sha == "cccc3333")
        );
        assert!(s.overlay.is_none());
    }

    #[test]
    fn commit_picker_drops_stale_pages_and_pages_in_more() {
        let mut s = loaded(None);
        key(&mut s, 'm');
        let cmds = key(&mut s, '2');
        let Cmd::LoadCommits { generation, .. } = cmds[0] else {
            panic!()
        };
        let full: Vec<CommitInfo> = (0..COMMIT_PAGE)
            .map(|i| commit(&format!("{i:04}aaaa"), "msg"))
            .collect();
        update(
            &mut s,
            Msg::CommitsLoaded {
                generation: generation + 99,
                skip: 0,
                result: Ok(full.clone()),
            },
        );
        let Some(Overlay::Commits(p)) = &s.overlay else {
            panic!()
        };
        assert!(p.commits.is_empty(), "stale generation ignored");
        // A full first page means there may be more; moving near the end requests the next page.
        let cmds = update(
            &mut s,
            Msg::CommitsLoaded {
                generation,
                skip: 0,
                result: Ok(full),
            },
        );
        assert!(cmds.is_empty(), "list is long enough, no eager paging");
        let mut more = vec![];
        for _ in 0..COMMIT_PAGE - 1 {
            more = code(&mut s, KeyCode::Down);
            if !more.is_empty() {
                break;
            }
        }
        assert!(
            matches!(&more[0], Cmd::LoadCommits { skip: 200, .. }),
            "{more:?}"
        );
    }

    #[test]
    fn commit_picker_shows_errors_and_closes_on_esc() {
        let mut s = loaded(None);
        key(&mut s, 'm');
        let cmds = key(&mut s, '2');
        let Cmd::LoadCommits { generation, .. } = cmds[0] else {
            panic!()
        };
        update(
            &mut s,
            Msg::CommitsLoaded {
                generation,
                skip: 0,
                result: Err("bad".into()),
            },
        );
        let Some(Overlay::Commits(p)) = &s.overlay else {
            panic!()
        };
        assert_eq!(p.error.as_deref(), Some("bad"));
        code(&mut s, KeyCode::Esc);
        assert!(s.overlay.is_none());
    }

    fn refs(names: &[&str]) -> Vec<RefInfo> {
        names
            .iter()
            .map(|n| RefInfo {
                name: (*n).into(),
                kind: RefKind::Local,
                current: false,
            })
            .collect()
    }

    #[test]
    fn branch_picker_base_then_target_defaults_to_three_dot() {
        let mut s = loaded(None);
        key(&mut s, 'm');
        let cmds = key(&mut s, '3');
        let Cmd::LoadRefs { generation } = cmds[0] else {
            panic!()
        };
        update(
            &mut s,
            Msg::RefsLoaded {
                generation,
                result: Ok(refs(&["main", "feature/auth", "dev"])),
            },
        );
        code(&mut s, KeyCode::Enter); // base = main
        let Some(Overlay::Branches(p)) = &s.overlay else {
            panic!()
        };
        assert_eq!(
            (p.stage, p.base.as_deref()),
            (BranchStage::Target, Some("main"))
        );
        for c in "auth".chars() {
            key(&mut s, c);
        }
        let cmds = code(&mut s, KeyCode::Enter);
        match &cmds[0] {
            Cmd::LoadComparison { cmp, .. } => {
                assert_eq!(
                    cmp,
                    &Comparison::Range {
                        base: "main".into(),
                        target: "feature/auth".into(),
                        three_dot: true
                    }
                );
            }
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn branch_picker_tab_toggles_dots_and_esc_goes_back_a_stage() {
        let mut s = loaded(None);
        key(&mut s, 'm');
        let Cmd::LoadRefs { generation } = key(&mut s, '3')[0] else {
            panic!()
        };
        update(
            &mut s,
            Msg::RefsLoaded {
                generation,
                result: Ok(refs(&["main", "dev"])),
            },
        );
        code(&mut s, KeyCode::Tab);
        code(&mut s, KeyCode::Enter);
        code(&mut s, KeyCode::Esc);
        let Some(Overlay::Branches(p)) = &s.overlay else {
            panic!("Esc in target stage goes back")
        };
        assert_eq!(p.stage, BranchStage::Base);
        assert!(!p.three_dot);
        code(&mut s, KeyCode::Enter);
        code(&mut s, KeyCode::Down);
        let cmds = code(&mut s, KeyCode::Enter);
        assert!(matches!(
            &cmds[0],
            Cmd::LoadComparison {
                cmp: Comparison::Range {
                    three_dot: false,
                    ..
                },
                ..
            }
        ));
        key(&mut s, 'm');
        key(&mut s, '3');
        code(&mut s, KeyCode::Esc);
        assert!(s.overlay.is_none());
    }

    #[test]
    fn dot_key_toggles_range_comparison_and_refuses_elsewhere() {
        let mut s = loaded(None);
        code(&mut s, KeyCode::Tab);
        assert!(key(&mut s, '.').is_empty());
        assert!(s.toast.as_ref().unwrap().text.contains("branch"));
        s.resolved = Some(resolved(Comparison::Range {
            base: "main".into(),
            target: "feat".into(),
            three_dot: true,
        }));
        let cmds = key(&mut s, '.');
        assert!(matches!(
            &cmds[0],
            Cmd::LoadComparison {
                cmp: Comparison::Range {
                    three_dot: false,
                    ..
                },
                ..
            }
        ));
    }

    #[test]
    fn help_opens_scrolls_and_closes() {
        let mut s = loaded(None);
        key(&mut s, '?');
        assert!(matches!(s.overlay, Some(Overlay::Help { scroll: 0 })));
        key(&mut s, 'j');
        assert!(matches!(s.overlay, Some(Overlay::Help { scroll: 1 })));
        key(&mut s, '?');
        assert!(s.overlay.is_none());
    }

    #[test]
    fn overlay_swallows_main_keys_but_ctrl_c_always_quits() {
        let mut s = loaded(None);
        key(&mut s, '?');
        key(&mut s, 'n');
        assert_eq!(s.selected, 0);
        let cmds = update(
            &mut s,
            Msg::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        );
        assert!(s.quit);
        assert!(matches!(cmds.last(), Some(Cmd::Quit)));
    }

    // ---- mouse (5.7)

    #[test]
    fn click_on_a_file_selects_it() {
        let mut s = loaded(None);
        let f = s.areas().files;
        // Second file row (inside the border).
        let cmds = click(&mut s, f.x + 2, f.y + 2);
        assert_eq!(s.selected, 1);
        assert!(cmds.is_empty(), "patch already cached");
        assert_eq!(s.focus, Focus::Files);
    }

    #[test]
    fn click_below_the_last_file_changes_nothing() {
        let mut s = loaded(None);
        let f = s.areas().files;
        click(&mut s, f.x + 2, f.y + 10);
        assert_eq!(s.selected, 0);
    }

    #[test]
    fn click_in_the_diff_focuses_it_and_moves_the_cursor() {
        let mut s = loaded(None);
        let d = s.areas().diff;
        click(&mut s, d.x + 5, d.y + 3);
        assert!(s.diff_focused());
        assert_eq!(s.cursor, 2);
    }

    #[test]
    fn wheel_scrolls_the_diff_and_keeps_the_cursor_visible() {
        let mut s = loaded(None);
        s.size = (100, 10);
        let d = s.areas().diff;
        wheel(&mut s, d.x + 5, d.y + 2, true);
        assert_eq!(s.scroll, WHEEL_STEP.min(s.rows.len() - 1));
        assert!(s.cursor >= s.scroll);
        wheel(&mut s, d.x + 5, d.y + 2, false);
        assert_eq!(s.scroll, 0);
    }

    #[test]
    fn wheel_over_the_file_list_scrolls_the_list_not_the_diff() {
        let mut s = loaded(None);
        s.size = (100, 8);
        let before = s.scroll;
        let f = s.areas().files;
        wheel(&mut s, f.x + 1, f.y + 1, true);
        assert_eq!(s.scroll, before);
    }

    #[test]
    fn mouse_is_ignored_while_an_overlay_is_open() {
        let mut s = loaded(None);
        key(&mut s, '?');
        let f = s.areas().files;
        click(&mut s, f.x + 2, f.y + 2);
        assert_eq!(s.selected, 0);
    }

    #[test]
    fn release_events_are_ignored() {
        let mut s = loaded(None);
        let ev = KeyEvent {
            code: KeyCode::Char('n'),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
            state: KeyEventState::NONE,
        };
        update(&mut s, Msg::Key(ev));
        assert_eq!(s.selected, 0);
    }
}
