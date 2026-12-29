//! Single source of truth for key bindings: drives input handling, the keybar,
//! the help modal and the README table.
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ctx {
    /// Always active in the main view.
    Global,
    /// Main view, file list focused.
    Files,
    /// Main view, diff focused.
    Diff,
    ModeMenu,
    CommitPicker,
    BranchPicker,
    Help,
}

impl Ctx {
    pub fn title(self) -> &'static str {
        match self {
            Ctx::Global => "Global",
            Ctx::Files => "File list",
            Ctx::Diff => "Diff",
            Ctx::ModeMenu => "Mode menu",
            Ctx::CommitPicker => "Commit picker",
            Ctx::BranchPicker => "Branch picker",
            Ctx::Help => "Help",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Quit,
    Help,
    ModeMenu,
    Refresh,
    ToggleFocus,
    ToggleSideBySide,
    ToggleWhitespace,
    ToggleWrap,
    ToggleDrawer,
    CycleTemplate,
    Cancel,
    Up,
    Down,
    PageUp,
    PageDown,
    Top,
    Bottom,
    NextFile,
    PrevFile,
    NextHunk,
    PrevHunk,
    Select,
    ToggleCollapse,
    LoadFull,
    ToggleDots,
    Visual,
    CopyHunk,
    CopyFile,
    ExplainHunk,
    ExplainFile,
    Regenerate,
    DrawerUp,
    DrawerDown,
    DrawerGrow,
    DrawerShrink,
    /// Pick mode N in the mode menu.
    PickMode(u8),
    Backspace,
    ClearFilter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub code: KeyCode,
    pub mods: KeyModifiers,
}

const fn ch(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        mods: KeyModifiers::NONE,
    }
}
const fn code(c: KeyCode) -> Key {
    Key {
        code: c,
        mods: KeyModifiers::NONE,
    }
}
const fn ctrl(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        mods: KeyModifiers::CONTROL,
    }
}

pub struct Binding {
    pub ctx: Ctx,
    pub action: Action,
    pub keys: &'static [Key],
    pub desc: &'static str,
    /// Short label for the keybar; `None` keeps it out of the bar.
    pub bar: Option<&'static str>,
}

const fn b(
    ctx: Ctx,
    action: Action,
    keys: &'static [Key],
    desc: &'static str,
    bar: Option<&'static str>,
) -> Binding {
    Binding {
        ctx,
        action,
        keys,
        desc,
        bar,
    }
}

use Action as A;
use Ctx as C;

pub static KEYMAP: &[Binding] = &[
    // Global
    b(
        C::Global,
        A::Quit,
        &[ch('q'), ctrl('c')],
        "Quit",
        Some("quit"),
    ),
    b(
        C::Global,
        A::Help,
        &[ch('?')],
        "Show or hide help",
        Some("help"),
    ),
    b(
        C::Global,
        A::ModeMenu,
        &[ch('m')],
        "Switch comparison mode",
        Some("mode"),
    ),
    b(
        C::Global,
        A::Refresh,
        &[ch('r')],
        "Refresh from disk, keeping selection",
        Some("refresh"),
    ),
    b(
        C::Global,
        A::ToggleFocus,
        &[code(KeyCode::Tab)],
        "Switch focus between file list and diff",
        None,
    ),
    b(
        C::Global,
        A::ToggleSideBySide,
        &[ch('s')],
        "Toggle side-by-side view",
        Some("side-by-side"),
    ),
    b(
        C::Global,
        A::ToggleWhitespace,
        &[ch('w')],
        "Toggle ignoring whitespace changes",
        None,
    ),
    b(
        C::Global,
        A::ToggleWrap,
        &[ch('W')],
        "Toggle line wrap (unified view)",
        None,
    ),
    b(
        C::Global,
        A::ToggleDrawer,
        &[ch('d')],
        "Show or hide the explanation drawer",
        None,
    ),
    b(
        C::Global,
        A::CycleTemplate,
        &[ch('Y')],
        "Cycle the Copy for AI prompt template",
        None,
    ),
    b(
        C::Global,
        A::Cancel,
        &[code(KeyCode::Esc)],
        "Clear selection, cancel explain, or close",
        None,
    ),
    b(C::Global, A::NextFile, &[ch('n')], "Next file", None),
    b(C::Global, A::PrevFile, &[ch('N')], "Previous file", None),
    b(
        C::Global,
        A::NextHunk,
        &[ch(']')],
        "Next hunk (crosses files)",
        Some("hunk"),
    ),
    b(
        C::Global,
        A::PrevHunk,
        &[ch('[')],
        "Previous hunk (crosses files)",
        None,
    ),
    b(
        C::Global,
        A::ExplainHunk,
        &[ch('e')],
        "Explain the current hunk with AI",
        Some("explain"),
    ),
    b(
        C::Global,
        A::ExplainFile,
        &[ch('E')],
        "Explain the whole file with AI",
        None,
    ),
    b(
        C::Global,
        A::Regenerate,
        &[ch('R')],
        "Regenerate the explanation, bypassing the cache",
        None,
    ),
    b(
        C::Global,
        A::DrawerUp,
        &[ch('K')],
        "Scroll the explanation drawer up",
        None,
    ),
    b(
        C::Global,
        A::DrawerDown,
        &[ch('J')],
        "Scroll the explanation drawer down",
        None,
    ),
    b(
        C::Global,
        A::DrawerGrow,
        &[ch('+'), ch('=')],
        "Make the explanation drawer taller",
        None,
    ),
    b(
        C::Global,
        A::DrawerShrink,
        &[ch('-'), ch('_')],
        "Make the explanation drawer shorter",
        None,
    ),
    // File list
    b(
        C::Files,
        A::Up,
        &[ch('k'), code(KeyCode::Up)],
        "Previous file",
        None,
    ),
    b(
        C::Files,
        A::Down,
        &[ch('j'), code(KeyCode::Down)],
        "Next file",
        None,
    ),
    b(
        C::Files,
        A::Top,
        &[ch('g'), code(KeyCode::Home)],
        "First file",
        None,
    ),
    b(
        C::Files,
        A::Bottom,
        &[ch('G'), code(KeyCode::End)],
        "Last file",
        None,
    ),
    b(
        C::Files,
        A::PageUp,
        &[ctrl('u'), code(KeyCode::PageUp)],
        "Page up",
        None,
    ),
    b(
        C::Files,
        A::PageDown,
        &[ctrl('d'), code(KeyCode::PageDown)],
        "Page down",
        None,
    ),
    b(
        C::Files,
        A::Select,
        &[code(KeyCode::Enter), code(KeyCode::Right), ch('l')],
        "Open file in the diff pane",
        None,
    ),
    b(
        C::Files,
        A::ToggleCollapse,
        &[ch('x'), ch(' ')],
        "Collapse or expand the file",
        None,
    ),
    b(
        C::Files,
        A::CopyFile,
        &[ch('c'), ch('y')],
        "Copy the whole file for AI",
        Some("copy"),
    ),
    // Diff
    b(
        C::Diff,
        A::Up,
        &[ch('k'), code(KeyCode::Up)],
        "Move up",
        None,
    ),
    b(
        C::Diff,
        A::Down,
        &[ch('j'), code(KeyCode::Down)],
        "Move down",
        None,
    ),
    b(
        C::Diff,
        A::Top,
        &[ch('g'), code(KeyCode::Home)],
        "Top of file",
        None,
    ),
    b(
        C::Diff,
        A::Bottom,
        &[ch('G'), code(KeyCode::End)],
        "Bottom of file",
        None,
    ),
    b(
        C::Diff,
        A::PageUp,
        &[ctrl('u'), code(KeyCode::PageUp)],
        "Page up",
        None,
    ),
    b(
        C::Diff,
        A::PageDown,
        &[ctrl('d'), code(KeyCode::PageDown)],
        "Page down",
        None,
    ),
    b(
        C::Diff,
        A::Visual,
        &[ch('v')],
        "Start or end a line selection",
        Some("select"),
    ),
    b(
        C::Diff,
        A::CopyHunk,
        &[ch('y')],
        "Copy hunk or selection for AI",
        Some("copy"),
    ),
    b(
        C::Diff,
        A::CopyFile,
        &[ch('c')],
        "Copy the whole file for AI",
        None,
    ),
    b(
        C::Diff,
        A::ToggleCollapse,
        &[ch('x'), ch(' ')],
        "Collapse or expand the file",
        None,
    ),
    b(
        C::Diff,
        A::LoadFull,
        &[ch('L')],
        "Load the rest of a truncated patch",
        None,
    ),
    b(
        C::Diff,
        A::ToggleDots,
        &[ch('.')],
        "Toggle two-dot / three-dot (branch range)",
        None,
    ),
    b(
        C::Diff,
        A::Select,
        &[code(KeyCode::Left), ch('h')],
        "Back to the file list",
        None,
    ),
    // Mode menu
    b(
        C::ModeMenu,
        A::PickMode(0),
        &[ch('0')],
        "Working tree",
        None,
    ),
    b(C::ModeMenu, A::PickMode(1), &[ch('1')], "Last commit", None),
    b(
        C::ModeMenu,
        A::PickMode(2),
        &[ch('2')],
        "Specific commit",
        None,
    ),
    b(
        C::ModeMenu,
        A::PickMode(3),
        &[ch('3')],
        "Branch vs branch",
        None,
    ),
    b(
        C::ModeMenu,
        A::Up,
        &[ch('k'), code(KeyCode::Up)],
        "Previous mode",
        None,
    ),
    b(
        C::ModeMenu,
        A::Down,
        &[ch('j'), code(KeyCode::Down)],
        "Next mode",
        None,
    ),
    b(
        C::ModeMenu,
        A::Select,
        &[code(KeyCode::Enter)],
        "Choose mode",
        None,
    ),
    b(
        C::ModeMenu,
        A::Cancel,
        &[code(KeyCode::Esc), ch('q')],
        "Close",
        None,
    ),
    // Commit picker
    b(
        C::CommitPicker,
        A::Up,
        &[code(KeyCode::Up), ctrl('p')],
        "Previous commit",
        None,
    ),
    b(
        C::CommitPicker,
        A::Down,
        &[code(KeyCode::Down), ctrl('n')],
        "Next commit",
        None,
    ),
    b(
        C::CommitPicker,
        A::PageUp,
        &[code(KeyCode::PageUp)],
        "Page up",
        None,
    ),
    b(
        C::CommitPicker,
        A::PageDown,
        &[code(KeyCode::PageDown)],
        "Page down",
        None,
    ),
    b(
        C::CommitPicker,
        A::Select,
        &[code(KeyCode::Enter)],
        "Compare this commit",
        None,
    ),
    b(
        C::CommitPicker,
        A::Backspace,
        &[code(KeyCode::Backspace)],
        "Delete a filter character",
        None,
    ),
    b(
        C::CommitPicker,
        A::ClearFilter,
        &[ctrl('u')],
        "Clear the filter",
        None,
    ),
    b(
        C::CommitPicker,
        A::Cancel,
        &[code(KeyCode::Esc)],
        "Close",
        None,
    ),
    // Branch picker
    b(
        C::BranchPicker,
        A::Up,
        &[code(KeyCode::Up), ctrl('p')],
        "Previous branch",
        None,
    ),
    b(
        C::BranchPicker,
        A::Down,
        &[code(KeyCode::Down), ctrl('n')],
        "Next branch",
        None,
    ),
    b(
        C::BranchPicker,
        A::PageUp,
        &[code(KeyCode::PageUp)],
        "Page up",
        None,
    ),
    b(
        C::BranchPicker,
        A::PageDown,
        &[code(KeyCode::PageDown)],
        "Page down",
        None,
    ),
    b(
        C::BranchPicker,
        A::Select,
        &[code(KeyCode::Enter)],
        "Choose branch (base, then target)",
        None,
    ),
    b(
        C::BranchPicker,
        A::ToggleDots,
        &[code(KeyCode::Tab)],
        "Toggle two-dot / three-dot",
        None,
    ),
    b(
        C::BranchPicker,
        A::Backspace,
        &[code(KeyCode::Backspace)],
        "Delete a filter character",
        None,
    ),
    b(
        C::BranchPicker,
        A::ClearFilter,
        &[ctrl('u')],
        "Clear the filter",
        None,
    ),
    b(
        C::BranchPicker,
        A::Cancel,
        &[code(KeyCode::Esc)],
        "Close (or back to base)",
        None,
    ),
    // Help
    b(
        C::Help,
        A::Up,
        &[ch('k'), code(KeyCode::Up)],
        "Scroll up",
        None,
    ),
    b(
        C::Help,
        A::Down,
        &[ch('j'), code(KeyCode::Down)],
        "Scroll down",
        None,
    ),
    b(
        C::Help,
        A::Cancel,
        &[code(KeyCode::Esc), ch('?'), ch('q')],
        "Close help",
        None,
    ),
];

/// Contexts consulted, in order, for the main view with the given focus.
pub fn main_ctxs(diff_focused: bool) -> [Ctx; 2] {
    [
        if diff_focused { Ctx::Diff } else { Ctx::Files },
        Ctx::Global,
    ]
}

pub fn normalize(ev: &KeyEvent) -> Key {
    let mut mods = ev.modifiers;
    let mut code = ev.code;
    // Shift is already encoded in the character's case; drop it for letters.
    if let KeyCode::Char(c) = code {
        mods.remove(KeyModifiers::SHIFT);
        if mods.contains(KeyModifiers::CONTROL) {
            code = KeyCode::Char(c.to_ascii_lowercase());
        }
    }
    if code == KeyCode::BackTab {
        code = KeyCode::Tab;
        mods.remove(KeyModifiers::SHIFT);
    }
    Key { code, mods }
}

/// Resolve a key against `ctxs` in priority order.
pub fn lookup(ctxs: &[Ctx], ev: &KeyEvent) -> Option<Action> {
    let k = normalize(ev);
    ctxs.iter().find_map(|c| {
        KEYMAP
            .iter()
            .find(|bd| bd.ctx == *c && bd.keys.contains(&k))
            .map(|bd| bd.action)
    })
}

pub fn key_label(k: &Key) -> String {
    let base = match k.code {
        KeyCode::Char(' ') => "Space".to_string(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Enter => "Enter".into(),
        KeyCode::Esc => "Esc".into(),
        KeyCode::Tab => "Tab".into(),
        KeyCode::Backspace => "Backspace".into(),
        KeyCode::Up => "Up".into(),
        KeyCode::Down => "Down".into(),
        KeyCode::Left => "Left".into(),
        KeyCode::Right => "Right".into(),
        KeyCode::PageUp => "PgUp".into(),
        KeyCode::PageDown => "PgDn".into(),
        KeyCode::Home => "Home".into(),
        KeyCode::End => "End".into(),
        other => format!("{other:?}"),
    };
    if k.mods.contains(KeyModifiers::CONTROL) {
        format!("Ctrl-{base}")
    } else {
        base
    }
}

pub fn keys_label(bd: &Binding) -> String {
    bd.keys
        .iter()
        .map(key_label)
        .collect::<Vec<_>>()
        .join(" / ")
}

pub fn bindings(ctx: Ctx) -> impl Iterator<Item = &'static Binding> {
    KEYMAP.iter().filter(move |bd| bd.ctx == ctx)
}

/// First key label for an action in a context, for keybar hints.
pub fn first_key(ctx: Ctx, action: Action) -> Option<String> {
    bindings(ctx)
        .find(|bd| bd.action == action)
        .and_then(|bd| bd.keys.first())
        .map(key_label)
}

/// Keybar entries for the main view: `(key, label)`.
pub fn bar_entries(diff_focused: bool) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    for ctx in [
        if diff_focused { Ctx::Diff } else { Ctx::Files },
        Ctx::Global,
    ] {
        for bd in bindings(ctx) {
            if let (Some(label), Some(k)) = (bd.bar, bd.keys.first()) {
                out.push((key_label(k), label));
            }
        }
    }
    out
}

/// Markdown table of every binding, as used in the README.
pub fn readme_table() -> String {
    let mut s = String::from("| Context | Keys | Action |\n|---|---|---|\n");
    for bd in KEYMAP {
        let keys = keys_label(bd).replace('|', "\\|");
        s.push_str(&format!(
            "| {} | `{}` | {} |\n",
            bd.ctx.title(),
            keys,
            bd.desc
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_binding_has_keys_and_a_description() {
        for bd in KEYMAP {
            assert!(!bd.keys.is_empty(), "{:?} has no key", bd.action);
            assert!(
                !bd.desc.trim().is_empty(),
                "{:?} has no description",
                bd.action
            );
        }
    }

    #[test]
    fn every_action_is_bound_somewhere() {
        use Action::*;
        let all = [
            Quit,
            Help,
            ModeMenu,
            Refresh,
            ToggleFocus,
            ToggleSideBySide,
            ToggleWhitespace,
            ToggleWrap,
            ToggleDrawer,
            CycleTemplate,
            Cancel,
            Up,
            Down,
            PageUp,
            PageDown,
            Top,
            Bottom,
            NextFile,
            PrevFile,
            NextHunk,
            PrevHunk,
            Select,
            ToggleCollapse,
            LoadFull,
            ToggleDots,
            Visual,
            CopyHunk,
            CopyFile,
            ExplainHunk,
            ExplainFile,
            Regenerate,
            DrawerUp,
            DrawerDown,
            DrawerGrow,
            DrawerShrink,
            PickMode(0),
            PickMode(1),
            PickMode(2),
            PickMode(3),
            Backspace,
            ClearFilter,
        ];
        for a in all {
            assert!(
                KEYMAP.iter().any(|bd| bd.action == a),
                "{a:?} has no binding"
            );
        }
    }

    #[test]
    fn keys_do_not_conflict_within_a_context() {
        // Each lookup chain: main contexts see Global too; overlays stand alone.
        let chains: Vec<Vec<Ctx>> = vec![
            vec![Ctx::Files, Ctx::Global],
            vec![Ctx::Diff, Ctx::Global],
            vec![Ctx::ModeMenu],
            vec![Ctx::CommitPicker],
            vec![Ctx::BranchPicker],
            vec![Ctx::Help],
        ];
        for chain in chains {
            let mut seen: HashSet<Key> = HashSet::new();
            for bd in KEYMAP.iter().filter(|bd| chain.contains(&bd.ctx)) {
                for k in bd.keys {
                    assert!(
                        seen.insert(*k),
                        "key {} bound twice in {:?}",
                        key_label(k),
                        chain
                    );
                }
            }
        }
    }

    #[test]
    fn lookup_prefers_focus_context_and_falls_back_to_global() {
        let ev = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        assert_eq!(lookup(&main_ctxs(true), &ev('v')), Some(Action::Visual));
        assert_eq!(lookup(&main_ctxs(false), &ev('v')), None);
        assert_eq!(lookup(&main_ctxs(false), &ev('q')), Some(Action::Quit));
        assert_eq!(lookup(&main_ctxs(true), &ev(']')), Some(Action::NextHunk));
    }

    #[test]
    fn shifted_letters_and_ctrl_combos_normalize() {
        let shifted = KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::SHIFT);
        assert_eq!(
            lookup(&main_ctxs(true), &shifted),
            Some(Action::CycleTemplate)
        );
        let cd = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL);
        assert_eq!(lookup(&main_ctxs(true), &cd), Some(Action::PageDown));
        let cc = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(lookup(&main_ctxs(true), &cc), Some(Action::Quit));
        let back_tab = KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT);
        assert_eq!(
            lookup(&main_ctxs(true), &back_tab),
            Some(Action::ToggleFocus)
        );
    }

    #[test]
    fn bar_shows_core_hints() {
        let labels: Vec<&str> = bar_entries(true).iter().map(|(_, l)| *l).collect();
        for want in ["quit", "help", "mode", "copy", "explain"] {
            assert!(labels.contains(&want), "missing {want} in {labels:?}");
        }
    }
}
