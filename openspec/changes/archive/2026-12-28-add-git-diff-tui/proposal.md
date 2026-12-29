# Proposal

## Why

Reviewing changes across the working tree, recent commits, and branches today means juggling `git diff`, `git log`, a pager, and copy-pasting into AI chats by hand. A fast, keyboard-first terminal tool that makes the active comparison obvious, lets you jump between files and hunks, and exports precise diff snippets ready for an AI prompt removes that friction — and an optional, on-demand AI explanation helps readers understand unfamiliar changes without leaving the terminal.

## What Changes

- New Rust binary `term_diff` (Ratatui/crossterm TUI) — greenfield; no existing code is modified.
- Four comparison modes selectable in-UI and via CLI: **Working tree** (staged + unstaged + untracked vs `HEAD`), **Last commit** (`HEAD~1..HEAD`), **Specific commit** (searchable commit picker), **Branch vs branch** (base/target picker with `..` / `...` toggle).
- Context header showing the active comparison label and stats (files changed by status, `+added`, `-deleted`).
- Multi-pane layout: file list with status badges and per-file counts; diff viewer with unified and side-by-side views, syntax highlighting, word-level highlights, line numbers, hunk headers; bottom keybinding bar and `?` help modal.
- Hunk/file navigation, file collapse, whitespace-ignore and wrap toggles, manual refresh.
- Selection of a hunk, line range, or whole file, and **Copy for AI**: Markdown snippet (comparison context, file path, line range, fenced diff, optional prompt template) copied to the clipboard with a toast.
- Optional **AI explain** (`e`) per hunk or file via a user-configured shell command (e.g. `claude -p`); non-blocking, cancellable, cached in memory with opt-in disk cache. The tool is fully functional with no AI configured.
- Graceful handling of binary files, empty diffs, large patches (truncation + load-more), detached HEAD, repos without commits, and non-Git directories.
- `README.md` (install, CLI flags, keybindings, AI configuration) and unit tests for diff parsing, snippet/range extraction, and cache keys.

**Out of scope (v1):** HTTP AI providers (Anthropic/OpenAI clients), staging/editing/committing from the UI, three-way merge conflict views, Windows-specific clipboard testing beyond what the clipboard crate provides.

## Capabilities

### New Capabilities
- `comparison-modes`: selecting what is compared (working tree, last commit, specific commit, branch vs branch), CLI launch targets, default mode, and the context header/stats.
- `diff-viewer`: file list, diff rendering (unified/side-by-side, highlighting, word diff), navigation, toggles, keybinding bar/help, and edge-case handling.
- `ai-copy`: selecting hunks/ranges/files and exporting them as a Markdown snippet for AI prompts to the clipboard.
- `ai-explain`: optional, on-demand AI explanations through a pluggable explainer (command provider in v1), with caching and non-blocking UI states.

### Modified Capabilities
<!-- None: greenfield project. -->

## Impact

- New Cargo project at the repo root (`Cargo.toml`, `src/`, `tests/`).
- Dependencies: `ratatui`, `crossterm`, `syntect`, `similar`, `clap`, `serde`, `toml`, `sha2`, `arboard`.
- Runtime requirement: `git` on `PATH`. AI explanations additionally require a user-provided CLI.
- New user config file `~/.config/term_diff/config.toml` and optional cache directory `~/.cache/term_diff/`.
