# term_diff

A fast, keyboard-driven terminal UI for inspecting Git changes: the working tree, the last commit,
any commit, or two branches. Copy a hunk, a line range or a whole file as a Markdown snippet ready to
paste into an AI chat, and optionally ask an AI command to explain a change in plain language.

It works fully offline. AI explanations are optional and only run when you press a key.

## Installation

Requirements: Rust 1.88 or newer and `git` on your `PATH`.

```sh
cargo install --path .
```

This installs the `term_diff` binary into `~/.cargo/bin`. To build without installing:

```sh
cargo build --release   # binary at target/release/term_diff
```

## Usage

Run `term_diff` inside any Git repository.

```sh
term_diff                # working tree if it has changes, otherwise the last commit
term_diff HEAD           # changes introduced by the last commit
term_diff abc1234        # changes introduced by one commit
term_diff main..feature  # direct comparison of two refs
term_diff main...feature # changes on feature since it diverged from main (merge base)
term_diff -w             # working tree: staged + unstaged + untracked vs HEAD
term_diff -C ../other    # run as if started in another directory
```

### Flags

| Flag | Meaning |
| --- | --- |
| `TARGET` | `HEAD`, a commit-ish, `A..B` or `A...B`. An empty side means `HEAD` (`main..`). |
| `-w`, `--worktree` | Start in working-tree mode. Cannot be combined with `TARGET`. |
| `-s`, `--side-by-side` | Start in side-by-side view. |
| `-C <DIR>` | Run as if started in `DIR`. |
| `-h`, `--help` / `-V`, `--version` | Help / version. |

With no target, `term_diff` starts in working-tree mode when the tree has changes (or the repository
has no commits yet) and in last-commit mode otherwise.

### Errors

Outside a Git repository, or when `git` is not installed, or when a target cannot be resolved,
`term_diff` prints a message to stderr and exits with status 2 without starting the interface.

## Keybindings

Press `?` inside the app for the same list. The mouse works too: the wheel scrolls the pane under
the pointer and a click selects a file or moves the diff cursor.

<!-- keymap:start -->
| Context | Keys | Action |
|---|---|---|
| Global | `q / Ctrl-c` | Quit |
| Global | `?` | Show or hide help |
| Global | `m` | Switch comparison mode |
| Global | `r` | Refresh from disk, keeping selection |
| Global | `Tab` | Switch focus between file list and diff |
| Global | `s` | Toggle side-by-side view |
| Global | `w` | Toggle ignoring whitespace changes |
| Global | `W` | Toggle line wrap (unified view) |
| Global | `d` | Show or hide the explanation drawer |
| Global | `Y` | Cycle the Copy for AI prompt template |
| Global | `Esc` | Clear selection, cancel explain, or close |
| Global | `n` | Next file |
| Global | `N` | Previous file |
| Global | `]` | Next hunk (crosses files) |
| Global | `[` | Previous hunk (crosses files) |
| Global | `e` | Explain the current hunk with AI |
| Global | `E` | Explain the whole file with AI |
| Global | `R` | Regenerate the explanation, bypassing the cache |
| Global | `K` | Scroll the explanation drawer up |
| Global | `J` | Scroll the explanation drawer down |
| Global | `+ / =` | Make the explanation drawer taller |
| Global | `- / _` | Make the explanation drawer shorter |
| File list | `k / Up` | Previous file |
| File list | `j / Down` | Next file |
| File list | `g / Home` | First file |
| File list | `G / End` | Last file |
| File list | `Ctrl-u / PgUp` | Page up |
| File list | `Ctrl-d / PgDn` | Page down |
| File list | `Enter / Right / l` | Open file in the diff pane |
| File list | `x / Space` | Collapse or expand the file |
| File list | `c / y` | Copy the whole file for AI |
| Diff | `k / Up` | Move up |
| Diff | `j / Down` | Move down |
| Diff | `g / Home` | Top of file |
| Diff | `G / End` | Bottom of file |
| Diff | `Ctrl-u / PgUp` | Page up |
| Diff | `Ctrl-d / PgDn` | Page down |
| Diff | `v` | Start or end a line selection |
| Diff | `y` | Copy hunk or selection for AI |
| Diff | `c` | Copy the whole file for AI |
| Diff | `x / Space` | Collapse or expand the file |
| Diff | `L` | Load the rest of a truncated patch |
| Diff | `.` | Toggle two-dot / three-dot (branch range) |
| Diff | `Left / h` | Back to the file list |
| Mode menu | `0` | Working tree |
| Mode menu | `1` | Last commit |
| Mode menu | `2` | Specific commit |
| Mode menu | `3` | Branch vs branch |
| Mode menu | `k / Up` | Previous mode |
| Mode menu | `j / Down` | Next mode |
| Mode menu | `Enter` | Choose mode |
| Mode menu | `Esc / q` | Close |
| Commit picker | `Up / Ctrl-p` | Previous commit |
| Commit picker | `Down / Ctrl-n` | Next commit |
| Commit picker | `PgUp` | Page up |
| Commit picker | `PgDn` | Page down |
| Commit picker | `Enter` | Compare this commit |
| Commit picker | `Backspace` | Delete a filter character |
| Commit picker | `Ctrl-u` | Clear the filter |
| Commit picker | `Esc` | Close |
| Branch picker | `Up / Ctrl-p` | Previous branch |
| Branch picker | `Down / Ctrl-n` | Next branch |
| Branch picker | `PgUp` | Page up |
| Branch picker | `PgDn` | Page down |
| Branch picker | `Enter` | Choose branch (base, then target) |
| Branch picker | `Tab` | Toggle two-dot / three-dot |
| Branch picker | `Backspace` | Delete a filter character |
| Branch picker | `Ctrl-u` | Clear the filter |
| Branch picker | `Esc` | Close (or back to base) |
| Help | `k / Up` | Scroll up |
| Help | `j / Down` | Scroll down |
| Help | `Esc / ? / q` | Close help |
<!-- keymap:end -->

Pickers (commit and branch) also accept typed text to filter. In the branch picker `Tab` toggles
between `..` (direct) and `...` (since the merge base).

## Large files

Each file's patch is cut off at 5,000 lines or 1 MiB. Press `L` in the diff pane to load the rest.

## Copy for AI

Select a hunk (the default), a line range (`v`, move, `y`) or a whole file (`c`) and press `y` or
`c`. The selection is copied to the clipboard as Markdown and a toast confirms it. Over SSH,
term_diff goes straight to the OSC 52 terminal escape (wrapped for tmux), which most modern
terminals accept; elsewhere it uses OSC 52 only when the system clipboard is unavailable. OSC 52
copies are limited to about 75 KB of text (100,000 bytes once base64-encoded); larger selections
show an error.

A snippet carries the comparison, the file, the line range (old-side ranges are labelled `(old)`),
the hunk headers and a fenced `diff` block, preceded by the active prompt template:

<!-- sample:start -->
````markdown
Review this change for bugs:

**Comparison:** `main...feature/auth` (merge-base `a1b2c3d`)
**File:** `src/auth/session.rs` (new lines 12-15)

```diff
@@ -10,4 +12,5 @@ fn refresh()
   let ttl = cfg.ttl;
-  if now > exp {
+  if now >= exp - SKEW {
+  // margin
   return refresh(tok);
```
````
<!-- sample:end -->

`Y` cycles prompt templates. The built-in one asks for an explanation of the diff, its potential
bugs and edge cases; the last entry, `none`, copies the snippet without a prompt. Define your own in
`~/.config/term_diff/config.toml` (or `$XDG_CONFIG_HOME/term_diff/config.toml`). They replace the
built-in template; `none` is always kept:

<!-- config:start -->
```toml
[[templates]]
name = "review"
prefix = "Review this change for bugs:"

[[templates]]
name = "tests"
prefix = "Suggest tests for this change:"
```
<!-- config:end -->

## Display options

Set these in the same config file:

<!-- config:start -->
```toml
[ui]
side_by_side = true
theme = "base16-mocha.dark"
```
<!-- config:end -->

| Option | Default | Meaning |
| --- | --- | --- |
| `ui.side_by_side` | `false` | Start in side-by-side view, as with `-s`. |
| `ui.theme` | `base16-ocean.dark` | Syntax highlighting theme. Names are case-sensitive; an unknown one shows a warning and uses the default. |

Bundled themes: `base16-ocean.dark`, `base16-eighties.dark`, `base16-mocha.dark`,
`Solarized (dark)`, `base16-ocean.light`, `InspiredGitHub` and `Solarized (light)`. The theme only
changes the code's text colors. Added and removed lines keep their dark backgrounds, so the light
themes can be hard to read.

## AI explanations

Press `e` to explain the current hunk, or `E` for the whole file. The explanation appears in a
drawer under the diff; keep navigating while it loads, `J`/`K` scroll it, `d` hides it, `Esc`
cancels a running request and `R` regenerates it. Results are cached in memory by command, template
version and content, so asking again is instant.

Every file keeps its own explanation: switching files shows that file's drawer (empty if you have
not asked about it), and coming back restores it. A result that arrives while you are on another
file is kept for its file and announced in a toast. Explanations are forgotten when the comparison
changes. The drawer defaults to about 40% of the height; make it taller or shorter with `+`/`-`,
or drag its top border with the mouse.

AI is entirely optional and works with any program that reads a prompt on stdin and prints the
answer on stdout. Configure the command in the same config file. It runs through your shell, so
pipes and flags work as usual:

<!-- config-claude:start -->
<!-- config:start -->
```toml
[explain]
command = "claude -p"
timeout_secs = 90
```
<!-- config:end -->
<!-- config-claude:end -->

Other tools work the same way:

<!-- config:start -->
```toml
[explain]
command = "llm -m gpt-4o-mini"
```
<!-- config:end -->

<!-- config:start -->
```toml
[explain]
command = "ollama run llama3.1"
disk_cache = true
```
<!-- config:end -->

| Option | Default | Meaning |
| --- | --- | --- |
| `explain.command` | unset | Shell command. Unset hides the explain key and shows a hint in the drawer. |
| `explain.timeout_secs` | `60` | The command is killed (with its child processes) after this long. |
| `explain.disk_cache` | `false` | Also cache explanations on disk under `$XDG_CACHE_HOME/term_diff/explain/` (default `~/.cache/term_diff/explain/`). |

### Privacy

term_diff never contacts a network itself. When you press `e` or `E`, the selected diff and the
instruction are written to the standard input of **your configured command**, which may send them
to a third-party service. Nothing is sent until you ask, and nothing is sent when no command is
configured. The disk cache is off by default; when enabled it stores the explanation text only,
keyed by a hash, and you can delete the directory at any time.

Failures (non-zero exit, timeout, missing command) show in the drawer with the command's stderr, and
never block the rest of the interface.

## License

Licensed under the GNU Affero General Public License, version 3 or later (`AGPL-3.0-or-later`).
See [LICENSE](LICENSE).
