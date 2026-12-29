# Design

## Context

Greenfield repository (only an OpenSpec scaffold). Motivation and scope: see `proposal.md`. Behavior contracts: see `specs/`. The primary constraints are fast startup, high-quality diff rendering, a UI that never blocks, and zero required AI configuration.

## Goals / Non-Goals

**Goals:**
- Sub-50 ms time to first frame on a typical repository.
- Pure, I/O-free core (state update, diff parsing, export, cache keys) that is unit-testable without a terminal.
- One prompt builder shared by Copy for AI and Explain.

**Non-Goals:**
- Reimplementing Git diff algorithms or reading the object database directly.
- An async runtime.
- HTTP AI clients (the `Explainer` trait leaves room for them later).

## Decisions

### Stack: Rust + Ratatui + crossterm
Ratatui's immediate-mode, cell-buffer rendering redraws only changed cells, which keeps large side-by-side diffs with per-character styling smooth. Single static binary.
*Alternatives:* Go/Bubble Tea (string-based frames slow down on big side-by-side views), TS/Ink and Python/Textual (100+ ms interpreter startup).

### Git access: shell out to the `git` CLI
Respects user config, rename detection, and exact `A..B` / `A...B` semantics. Commands used:
- File list + stats: `git diff --raw -z --numstat <args>` (parsed together, NUL-separated for safe paths).
- Per-file patch on demand: `git diff --no-color --no-ext-diff -p <args> -- <path>`; `-w` added when ignore-whitespace is on.
- Working tree: `git diff HEAD` (staged + unstaged) plus `git ls-files --others --exclude-standard` for untracked, rendered as synthetic all-added diffs; repos without commits diff against the empty tree.
- Commits: `git log --format=%H%x00%h%x00%an%x00%at%x00%s -z`, paged in batches of 500 as the picker scrolls.
- Refs: `git for-each-ref refs/heads refs/remotes`.
- Always run with `--no-pager`, `GIT_OPTIONAL_LOCKS=0`, and `-c core.quotepath=off`.
*Alternatives:* `git2` (libgit2), which adds a C dependency and drifts from CLI behavior; `gix`, which still has incomplete diff/rename support.

### Lazy loading per file
Startup loads only the file list and stats; patches load when a file is selected (and the next file is prefetched). Per-file truncation at 5,000 lines / 1 MB.

### Concurrency: threads + mpsc, Elm-style loop
```
 input thread --Msg::Key/Mouse/Resize--+
 worker pool  --Msg::PatchLoaded/...---+--> UI loop: update(&mut State, Msg) -> Vec<Cmd>
 ai worker    --Msg::AiDone/AiError----+             render(&State)
                                                     dispatch(Cmd) -> workers
```
`update` is a pure function returning commands; IO happens only in `dispatch`. Responses carry a request generation id so stale results (e.g. after a mode switch) are dropped.
*Alternative:* tokio, rejected for binary size and startup cost.

### Diff model and parsing
`FileDiff { old_path, new_path, status, binary, hunks, truncated }`, `Hunk { header, old_start, old_len, new_start, new_len, lines }`, `Line { kind: Context|Add|Del|NoNewline, old_no, new_no, text }`. The parser handles `\ No newline at end of file`, mode-only changes, renames/copies, and `Binary files ... differ`.

### Word-level diff and side-by-side alignment
Within each hunk, runs of consecutive `-` lines followed by `+` lines are paired 1:1 by position. `similar` computes word-level ops for each pair, skipping pairs over 500 chars or below a 30% similarity ratio, which render as plain add/del. Side-by-side alignment reuses the same pairing, padding the shorter side.

### Syntax highlighting
`syntect` with the default syntax set loaded lazily on a background thread at startup. Lines are highlighted per file and cached; diff background colors are layered under syntax foreground colors. Until highlighting is ready, diff-only coloring is shown.

### Export (Copy for AI)
`export::snippet(ctx, selection, template) -> String` is pure. A visual range is sliced per hunk and a new `@@` header is synthesized from the first and last line numbers on each side. The fence length is `max(3, longest backtick run + 1)`. The line range label uses new-side numbers, or old-side numbers labeled "(old)" when the selection has no new-side lines.

### AI explain
```rust
trait Explainer: Send + Sync {
    fn id(&self) -> String;                       // e.g. "cmd:claude -p"
    fn explain(&self, prompt: &str, cancel: &CancelToken) -> Result<String>;
}
```
`CommandExplainer` spawns `$SHELL -c <command>`, writes the prompt to stdin, then reads stdout and stderr on separate threads. It polls the cancel token and timeout and kills the process group on cancel or timeout. Cache key = `sha256(explainer.id() | TEMPLATE_VERSION | prompt)` as hex. The memory cache is a `HashMap`. The disk cache (opt-in) stores one file per key under `$XDG_CACHE_HOME/term_diff/explain/`. One request runs at a time, and a new request supersedes any pending one.

### Clipboard
`arboard` first; on failure (headless or SSH) the tool writes an OSC 52 sequence to the terminal, wrapped for tmux when `$TMUX` is set.

### Configuration
`$XDG_CONFIG_HOME/term_diff/config.toml` (default `~/.config/term_diff/config.toml`):
```toml
[explain]
command = "claude -p"     # unset => explain disabled
timeout_secs = 60
disk_cache = false

[[templates]]
name = "review"
prefix = "Explain this diff, potential bugs, and edge cases:"

[ui]
side_by_side = false
theme = "base16-ocean.dark"
```

### Keymap as data
A single static table `(key, context, action, description)` drives input dispatch, the bottom bar, and the `?` modal, so the three cannot drift apart.

### Layout
```
+------------------------------------------------------------+
| header: comparison label | file counts | +add -del | flags |
+---------------+--------------------------------------------+
| files (30%,   | diff (unified / side-by-side)              |
|  min 24 cols) |                                            |
+---------------+--------------------------------------------+
| AI drawer (toggle, ~30% height)                            |
+------------------------------------------------------------+
| keybar / toast                                             |
+------------------------------------------------------------+
```
The commit picker, branch picker, mode menu, and help screen are centered modal overlays.

## Risks / Trade-offs

- [Spawning `git` per action adds latency on huge repos] → Lazy per-file loading, prefetch of the next file, paged `git log`.
- [syntect syntax set load time (~20-40 ms)] → Load on a background thread; render diff colors first.
- [Positional -/+ pairing mismatches lines in heavily rewritten hunks] → Similarity threshold falls back to plain add/del; good enough for v1.
- [Arbitrary shell command for explain] → The command is user-configured only, never derived from repo content. The prompt goes to stdin and is never interpolated into the command line.
- [Private code sent to an AI tool] → Explain runs only on an explicit keypress, and the disk cache is opt-in.
- [OSC 52 unsupported in some terminals] → The toast states which clipboard path was used, so silent failures are visible.
- [Untracked large/binary files in working-tree mode] → Use the same binary detection (NUL byte in the first 8 KB) and truncation rules.

## Migration Plan

Not applicable: new standalone binary. Installation is via `cargo install --path .`, with release binaries possible later.

## Open Questions

- Default color theme for light terminals (auto-detect vs. a config flag). This does not affect specs or tasks.
