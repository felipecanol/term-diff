# Tasks

## 1. Project scaffolding

- [x] 1.1 Create Cargo binary crate `term_diff` with the module layout from design.md (`app/`, `git/`, `diff/`, `export/`, `ai/`, `ui/`, `highlight.rs`, `clipboard.rs`, `config.rs`) and verify `cargo build` succeeds
- [x] 1.2 Add dependencies (ratatui, crossterm, syntect, similar, clap, serde, toml, sha2, arboard) and dev-dependency `tempfile`, then verify `cargo build --release` succeeds
- [x] 1.3 Add a test helper that creates temporary Git repositories with scripted commits/branches and verify a smoke test using it passes

## 2. Diff model and parser

- [x] 2.1 Implement `diff::model` types (FileDiff, Hunk, Line, Status) and verify they compile with derived Debug/Clone/PartialEq
- [x] 2.2 Implement the unified patch parser (hunk headers, line numbering, `\ No newline`, renames, mode-only changes, binary markers) and verify unit tests over fixture patches for each case pass
- [x] 2.3 Implement the `--raw -z --numstat` parser for file list and stats, including paths with spaces/unicode and renames, and verify unit tests pass
- [x] 2.4 Implement -/+ line pairing and word-level spans with the similarity threshold, and verify unit tests cover paired, unpaired, and over-limit lines
- [x] 2.5 Implement side-by-side row alignment from paired lines and verify unit tests for uneven del/add runs pass

## 3. Git layer and comparison modes

- [x] 3.1 Implement the `git::run` wrapper (no pager, optional locks off, quotepath off, error capture), repo detection, and git-missing/non-repo errors, and verify that running the binary outside a repo prints the error and exits non-zero
- [x] 3.2 Implement `Comparison` (WorkingTree, Head, Commit, Range{two/three dot}) with git args and header label generation, including root commit and empty-repo cases, and verify unit tests per variant pass
- [x] 3.3 Implement file-list loading and per-file patch loading with truncation (5,000 lines / 1 MB) and the `-w` option, and verify integration tests against temp repos pass
- [x] 3.4 Implement working-tree untracked files as synthetic added diffs with binary detection, and verify an integration test with an untracked text and binary file passes
- [x] 3.5 Implement paged commit log and ref listing, and detached-HEAD detection, and verify integration tests pass
- [x] 3.6 Implement CLI parsing (positional target `HEAD`/sha/`A..B`/`A...B`, `--worktree`) and default-mode selection, and verify unit tests for target parsing and an integration test for clean vs dirty default pass
- [x] 3.7 Write README sections for installation and CLI usage, and verify each documented command runs as written

## 4. App core and event loop

- [x] 4.1 Implement `AppState`, `Msg`, `Cmd`, and the pure `update` function for navigation (files, hunks, cursor, scroll) with request generation ids, and verify unit tests for next/prev hunk across files and stale-response dropping pass
- [x] 4.2 Implement the input thread, worker dispatch over mpsc, and the main loop with terminal setup/restore (including on panic), and verify the app starts, renders, and quits cleanly with `q`, leaving the terminal restored
- [x] 4.3 Implement the keymap table and verify a unit test asserts that every action has a key and description and that keys do not conflict within a context
- [x] 4.4 Implement config loading from the XDG path with defaults and verify unit tests for missing, partial, and invalid config pass

## 5. UI rendering

- [x] 5.1 Implement layout, header (label, A/M/D/R counts, +/-, detached HEAD, flags), and keybar/toast widgets, and verify with Ratatui `TestBackend` snapshot tests
- [x] 5.2 Implement the file list widget (badges, rename arrows, counts, selection, collapse markers) and verify `TestBackend` tests
- [x] 5.3 Implement the unified diff view (line numbers, hunk separators, add/del/context styles, word emphasis, wrap toggle, binary and truncation banners, loading state), and verify `TestBackend` tests
- [x] 5.4 Implement the side-by-side view with the narrow-terminal fallback to unified, and verify `TestBackend` tests at 100 and 160 columns
- [x] 5.5 Implement lazy syntect highlighting on a background thread with a per-file cache, and verify a unit test that highlighted spans keep diff background colors and that unknown file types fall back without error
- [x] 5.6 Implement mode menu, commit picker (filter), branch picker (base -> target, `..`/`...` toggle), and help modal overlays, and verify `update` unit tests for picker flows and `TestBackend` render tests
- [x] 5.7 Implement mouse wheel scrolling and click-to-select, plus `r` refresh preserving selection, and verify `update` unit tests with synthetic mouse events
- [x] 5.8 Write the README keybindings section, generated from or checked against the keymap table, and verify a test fails if the README table and keymap diverge

## 6. Copy for AI

- [x] 6.1 Implement selection state (hunk default, visual range `v`, whole file) and verify `update` unit tests for each scope, including ranges spanning hunks
- [x] 6.2 Implement `export::snippet` (context line per mode, path and line range with old-side labeling, synthesized hunk headers, fence-length safety, template prefix), and verify unit tests for each spec scenario in `ai-copy`
- [x] 6.3 Implement prompt templates (built-in default, config templates, none) with `Y` cycling, and verify unit tests
- [x] 6.4 Implement clipboard delivery (arboard, then OSC 52 with tmux wrapping) and success/failure toasts, and verify a unit test of the OSC 52 encoding plus a manual check that pasting works on macOS
- [x] 6.5 Write the README "Copy for AI" section with a sample snippet and template config, and verify the sample matches `export::snippet` output in a doc test

## 7. AI explain

- [x] 7.1 Implement the `Explainer` trait and `CommandExplainer` (shell spawn, prompt on stdin, stdout/stderr capture, timeout, process-group kill on cancel), and verify tests that use `cat`, `false`, and `sleep` as commands for the success, failure, and timeout paths
- [x] 7.2 Implement cache keys and the in-memory cache, and verify unit tests that the key is stable for identical input and changes with command, template version, or content
- [x] 7.3 Implement the opt-in disk cache under the XDG cache dir plus regenerate, and verify tests with a temp dir that nothing is written when disabled
- [x] 7.4 Wire `e`/`E` into `update` with the shared prompt builder, a single in-flight request, supersede, and cancel, and verify `update` unit tests that navigation continues while loading and that the not-configured state produces a toast only
- [x] 7.5 Implement the explanation drawer (toggle, independent scroll, target label, loading/error/cancelled states), and verify `TestBackend` tests
- [x] 7.6 Write the README "AI explanations" section (config examples for `claude -p`, `llm`, `ollama run`, privacy notes, disk cache), and verify that the documented config parses in a test

## 8. Integration checks

- [x] 8.1 Run an end-to-end smoke test against a scripted temp repo (each of the four modes loads, header stats are correct, and copy produces the expected snippet), and verify it passes in `cargo test`
- [x] 8.2 Measure time to first frame on a mid-size repository, and verify it is under 50 ms in a release build
- [x] 8.3 Run `cargo clippy -- -D warnings` and `cargo fmt --check`, and verify both pass
- [x] 8.4 Run `openspec validate add-git-diff-tui --strict` and verify it passes

## Workflow follow-up

- Archive the change after implementation and review are complete.
