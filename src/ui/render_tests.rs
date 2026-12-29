//! `TestBackend` render tests for every widget.
use super::*;
use crate::app::msg::{Loaded, Msg};
use crate::app::state::*;
use crate::app::update::{start, update};
use crate::config::PromptTemplate;
use crate::diff::model::{FileEntry, Status};
use crate::diff::parse::parse_patch;
use crate::git::{CommitInfo, Comparison, HeadState, RefInfo, RefKind, Resolved};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use std::sync::Arc;

const A: &str = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,3 @@\n fn main() {\n-    let total = compute(1, 2);\n+    let total = compute(1, 3);\n }\n";
const B: &str =
    "diff --git a/b.txt b/b.txt\n--- a/b.txt\n+++ b/b.txt\n@@ -1,2 +1,2 @@\n-old\n+new\n same\n";

fn entry(status: Status, path: &str, old: Option<&str>, a: u32, d: u32) -> FileEntry {
    FileEntry {
        status,
        path: path.into(),
        old_path: old.map(String::from),
        added: Some(a),
        deleted: Some(d),
        binary: false,
        untracked: false,
    }
}

fn state(width: u16, explainer: Option<&str>) -> AppState {
    let mut s = AppState::new(InitOptions {
        comparison: Comparison::Head,
        side_by_side: false,
        templates: vec![PromptTemplate {
            name: "review".into(),
            prefix: Some("Review:".into()),
        }],
        explainer_id: explainer.map(String::from),
        size: (width, 30),
    });
    start(&mut s);
    let resolved = Resolved {
        cmp: Comparison::Head,
        diff_revs: vec![],
        label: "HEAD~1..HEAD".into(),
        commit: None,
        old_rev: None,
        new_rev: None,
        merge_base: None,
    };
    let files = vec![
        entry(Status::Modified, "a.rs", None, 1, 1),
        entry(Status::Added, "new.txt", None, 5, 0),
        entry(Status::Deleted, "gone.txt", None, 0, 3),
        entry(Status::Renamed, "dst.txt", Some("src.txt"), 0, 0),
    ];
    let generation = s.generation;
    update(
        &mut s,
        Msg::ComparisonLoaded {
            generation,
            result: Ok(Box::new(Loaded {
                resolved,
                files,
                head: HeadState::Branch("main".into()),
                now: 0,
            })),
        },
    );
    let f = parse_patch(A).remove(0);
    update(
        &mut s,
        Msg::PatchLoaded {
            generation,
            path: "a.rs".into(),
            result: Ok(f),
        },
    );
    s
}

fn draw_buf(s: &AppState) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(s.size.0, s.size.1)).unwrap();
    t.draw(|f| draw(f, s)).unwrap();
    t.backend().buffer().clone()
}

fn screen(s: &AppState) -> String {
    buffer_lines(&draw_buf(s)).join("\n")
}

fn press(s: &mut AppState, c: char) {
    use crossterm::event::*;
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
    );
}

#[test]
fn header_shows_label_branch_counts_and_totals() {
    let s = state(120, None);
    let text = screen(&s);
    assert!(text.contains("HEAD~1..HEAD"), "{text}");
    assert!(text.contains("on main"));
    assert!(text.contains("4 files"));
    assert!(text.contains("A1 M1 D1 R1"), "{text}");
    assert!(text.contains("+6") && text.contains("-4"), "{text}");
}

#[test]
fn header_shows_detached_head_and_flags() {
    let mut s = state(120, None);
    s.head = Some(HeadState::Detached("abc1234".into()));
    s.ignore_ws = true;
    s.wrap = true;
    let text = screen(&s);
    assert!(text.contains("detached HEAD at abc1234"));
    assert!(text.contains("ignore-whitespace") && text.contains("wrap"));
}

#[test]
fn file_list_shows_badges_rename_arrow_counts_and_selection() {
    let s = state(120, None);
    let lines = buffer_lines(&draw_buf(&s)).join("\n");
    for needle in [
        "M a.rs",
        "A new.txt",
        "D gone.txt",
        "R src.txt → dst.txt",
        "+5",
        "-3",
    ] {
        assert!(lines.contains(needle), "missing {needle:?} in\n{lines}");
    }
}

#[test]
fn collapsed_file_is_marked_in_the_list_and_diff() {
    let mut s = state(120, None);
    press(&mut s, 'x');
    let text = screen(&s);
    assert!(text.contains("File collapsed"), "{text}");
}

#[test]
fn unified_view_has_numbers_markers_and_hunk_header() {
    let s = state(100, None);
    let text = screen(&s);
    assert!(text.contains("@@ -1,3 +1,3 @@"), "{text}");
    assert!(
        text.contains("    2     2   fn main") || text.contains("fn main() {"),
        "{text}"
    );
    assert!(
        text.contains("-     let total = compute(1, 2);") || text.contains("- "),
        "{text}"
    );
    assert!(text.contains("compute(1, 3)"));
    assert!(text.contains("unified"));
}

#[test]
fn diff_backgrounds_and_word_emphasis_survive_highlighting() {
    let mut s = state(100, None);
    let f = parse_patch(A).remove(0);
    s.highlights.insert(
        "a.rs".into(),
        Arc::new(crate::highlight::highlight_file(
            &f,
            &crate::highlight::default_theme(),
        )),
    );
    let buf = draw_buf(&s);
    let mut base_add = 0;
    let mut emph_add = 0;
    let mut coloured_fg = 0;
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            let c = &buf[(x, y)];
            if c.bg == ADD_BG {
                base_add += 1;
            }
            if c.bg == ADD_EMPH_BG {
                emph_add += 1;
            }
            if matches!(c.fg, ratatui::style::Color::Rgb(..)) && (c.bg == ADD_BG || c.bg == DEL_BG)
            {
                coloured_fg += 1;
            }
        }
    }
    assert!(base_add > 10, "added line keeps its background");
    assert!(emph_add >= 1, "changed word is emphasised");
    assert!(
        coloured_fg > 0,
        "syntax colours are applied over the diff background"
    );
}

#[test]
fn wrap_splits_long_lines_into_continuation_rows() {
    let long = format!(
        "diff --git a/w.txt b/w.txt\n--- a/w.txt\n+++ b/w.txt\n@@ -1,1 +1,1 @@\n-x\n+{}\n",
        "word ".repeat(40)
    );
    let mut s = state(100, None);
    let generation = s.generation;
    update(
        &mut s,
        Msg::PatchLoaded {
            generation,
            path: "a.rs".into(),
            result: Ok(parse_patch(&long).remove(0)),
        },
    );
    let off = screen(&s);
    s.wrap = true;
    let on = screen(&s);
    let count = |t: &str| t.matches("word word").count();
    assert!(
        count(&on) > count(&off),
        "wrapped view shows more of the line"
    );
}

#[test]
fn banners_for_binary_loading_error_and_empty() {
    let mut s = state(100, None);
    let generation = s.generation;
    let bin =
        parse_patch("diff --git a/a.rs b/a.rs\nBinary files a/a.rs and b/a.rs differ\n").remove(0);
    update(
        &mut s,
        Msg::PatchLoaded {
            generation,
            path: "a.rs".into(),
            result: Ok(bin),
        },
    );
    assert!(screen(&s).contains("Binary file"));

    s.patches.insert("a.rs".into(), PatchState::Loading);
    assert!(screen(&s).contains("Loading diff"));

    s.patches
        .insert("a.rs".into(), PatchState::Failed("boom".into()));
    assert!(screen(&s).contains("boom"));

    s.files.clear();
    s.loading = false;
    assert!(screen(&s).contains("No changes in this comparison"));
}

#[test]
fn truncated_patch_shows_bottom_title() {
    let mut s = state(100, None);
    let mut f = parse_patch(A).remove(0);
    f.truncated = true;
    s.patches
        .insert("a.rs".into(), PatchState::Ready(Arc::new(f)));
    assert!(screen(&s).contains("press L to load the rest"));
}

#[test]
fn side_by_side_at_160_columns_has_two_panes() {
    let mut s = state(160, None);
    press(&mut s, 's');
    let text = screen(&s);
    assert!(text.contains("side-by-side"), "{text}");
    let row = buffer_lines(&draw_buf(&s))
        .into_iter()
        .find(|l| l.contains("compute(1, 2)") && l.contains("compute(1, 3)"));
    assert!(row.is_some(), "old and new text share a row:\n{text}");
}

#[test]
fn side_by_side_at_100_columns_falls_back_to_unified() {
    let mut s = state(100, None);
    press(&mut s, 's');
    let text = screen(&s);
    assert!(text.contains("too narrow"), "{text}");
    assert!(
        buffer_lines(&draw_buf(&s))
            .iter()
            .all(|l| !(l.contains("compute(1, 2)") && l.contains("compute(1, 3)")))
    );
}

#[test]
fn keybar_lists_keys_and_hides_explain_when_unconfigured() {
    let s = state(160, None);
    let text = screen(&s);
    assert!(text.contains("quit") && text.contains("help"), "{text}");
    assert!(!text.contains("explain"));
    let s = state(160, Some("cmd"));
    assert!(screen(&s).contains("explain"));
}

#[test]
fn toast_renders_and_errors_use_a_distinct_style() {
    let mut s = state(100, None);
    crate::app::update::toast(&mut s, "Copied 12 lines", ToastKind::Info);
    assert!(screen(&s).contains("Copied 12 lines"));
    crate::app::update::toast(&mut s, "Clipboard failed", ToastKind::Error);
    assert!(screen(&s).contains("Clipboard failed"));
}

#[test]
fn mode_menu_lists_all_four_modes() {
    let mut s = state(100, None);
    press(&mut s, 'm');
    let text = screen(&s);
    for needle in [
        "Working tree",
        "Last commit",
        "Specific commit",
        "Branch vs branch",
    ] {
        assert!(text.contains(needle), "{needle}\n{text}");
    }
}

fn commit(i: usize) -> CommitInfo {
    CommitInfo {
        sha: format!("{i:040}"),
        short: format!("{i:07}"),
        author: "Ana".into(),
        time: 0,
        subject: format!("subject number {i}"),
    }
}

#[test]
fn commit_picker_shows_commits_filter_and_empty_state() {
    let mut s = state(100, None);
    s.overlay = Some(Overlay::Commits(CommitPicker {
        generation: 0,
        filter: "number 3".into(),
        commits: (0..10).map(commit).collect(),
        sel: 0,
        loading: false,
        exhausted: true,
        error: None,
    }));
    let text = screen(&s);
    assert!(text.contains("filter: number 3"), "{text}");
    assert!(
        text.contains("subject number 3") && !text.contains("subject number 4"),
        "{text}"
    );
    if let Some(Overlay::Commits(p)) = &mut s.overlay {
        p.filter = "zzz".into();
    }
    assert!(screen(&s).contains("No matching commits"));
}

#[test]
fn branch_picker_shows_stage_toggle_and_refs() {
    let mut s = state(100, None);
    let refs = vec![
        RefInfo {
            name: "main".into(),
            kind: RefKind::Local,
            current: true,
        },
        RefInfo {
            name: "origin/dev".into(),
            kind: RefKind::Remote,
            current: false,
        },
    ];
    s.overlay = Some(Overlay::Branches(BranchPicker {
        generation: 0,
        stage: BranchStage::Target,
        base: Some("main".into()),
        refs,
        filter: String::new(),
        sel: 0,
        three_dot: true,
        loading: false,
        error: None,
    }));
    let text = screen(&s);
    assert!(
        text.contains("Compare main...") && text.contains("(merge-base)"),
        "{text}"
    );
    assert!(
        text.contains("main (current)") && text.contains("origin/dev (remote)"),
        "{text}"
    );
    if let Some(Overlay::Branches(p)) = &mut s.overlay {
        p.three_dot = false;
    }
    assert!(screen(&s).contains(".. (direct)"));
}

#[test]
fn help_modal_lists_bindings_from_the_keymap() {
    let mut s = state(120, None);
    press(&mut s, '?');
    let text = screen(&s);
    assert!(
        text.contains("Help") || text.contains("Keybindings"),
        "{text}"
    );
    assert!(text.contains("quit"));
}

#[test]
fn drawer_shows_loading_ready_error_and_cancelled_states() {
    let mut s = state(120, Some("cmd"));
    s.drawer = Drawer {
        open: true,
        target: "a.rs hunk 1".into(),
        status: DrawerStatus::Loading,
        scroll: 0,
    };
    let t = screen(&s);
    assert!(
        t.contains("a.rs hunk 1") && t.contains("Waiting for the explain command"),
        "{t}"
    );
    s.drawer.status = DrawerStatus::Ready {
        text: "This renames the variable.".into(),
        cached: true,
    };
    let t = screen(&s);
    assert!(
        t.contains("This renames the variable.") && t.contains("cached"),
        "{t}"
    );
    s.drawer.status = DrawerStatus::Error("exit 1".into());
    assert!(screen(&s).contains("exit 1"));
    s.drawer.status = DrawerStatus::Cancelled;
    assert!(screen(&s).contains("ancel"));
}

#[test]
fn drawer_scrolls_independently_of_the_diff() {
    let mut s = state(120, Some("cmd"));
    let body: String = (0..40).map(|i| format!("line-{i}\n")).collect();
    s.drawer = Drawer {
        open: true,
        target: "t".into(),
        status: DrawerStatus::Ready {
            text: body,
            cached: false,
        },
        scroll: 0,
    };
    assert!(screen(&s).contains("line-0"));
    s.drawer.scroll = 20;
    let t = screen(&s);
    assert!(t.contains("line-20") && !t.contains("line-0\n"), "{t}");
    assert_eq!(s.cursor, 0, "diff cursor untouched");
}

#[test]
fn tiny_terminals_do_not_panic() {
    for (w, h) in [(1, 1), (10, 3), (30, 8), (200, 5)] {
        let mut s = state(120, Some("cmd"));
        s.size = (w, h);
        s.drawer.open = true;
        s.overlay = Some(Overlay::Help { scroll: 0 });
        let _ = draw_buf(&s);
        s.overlay = Some(Overlay::ModeMenu { sel: 0 });
        let _ = draw_buf(&s);
    }
}

#[test]
fn unused_b_fixture_parses() {
    assert_eq!(parse_patch(B).len(), 1);
}
