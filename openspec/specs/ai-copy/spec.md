# ai-copy Specification

## Purpose

Lets users select part of a diff (a hunk, a line range, or a whole file) and copy it to the clipboard as a self-contained Markdown snippet ready to paste into an AI chat.

## Requirements

### Requirement: Selection scopes
The system SHALL support three selection scopes for export: the hunk under the cursor (default), a visual line range, and the entire current file.

#### Scenario: Default hunk selection
- **WHEN** the user presses the copy key without an active visual selection
- **THEN** the hunk under the cursor is exported

#### Scenario: Visual range
- **WHEN** the user presses `v`, moves the cursor across lines, and presses the copy key
- **THEN** only the selected lines are exported, with a synthesized hunk header matching their line ranges

#### Scenario: Whole file
- **WHEN** the user presses the copy-file key
- **THEN** all hunks of the current file are exported

#### Scenario: Range spanning hunks
- **WHEN** a visual range spans two hunks of the same file
- **THEN** the export contains the selected lines of each hunk, each under its own hunk header

### Requirement: Markdown snippet format
The exported snippet SHALL contain, in order: the prompt prefix (if any), the comparison context, the file path with the new-side line range, and the diff in a fenced code block tagged `diff`.

#### Scenario: Branch comparison snippet
- **WHEN** the user copies a hunk of `src/auth/session.rs` covering new lines 12-20 in `main...feature/auth`
- **THEN** the snippet contains `main...feature/auth`, `src/auth/session.rs`, `12-20`, and a fenced `diff` block with the hunk header and lines

#### Scenario: Commit snippet
- **WHEN** the user copies from Specific commit mode
- **THEN** the comparison context includes the short SHA, commit subject, author, and relative date

#### Scenario: Deleted-only range
- **WHEN** the selection contains only deleted lines
- **THEN** the line range is reported using old-side line numbers and labeled as such

### Requirement: Fence safety
The system SHALL choose a code fence longer than any backtick run inside the exported content so the snippet renders correctly.

#### Scenario: Diff containing triple backticks
- **WHEN** the exported lines contain a line with three backticks
- **THEN** the snippet uses a fence of at least four backticks

### Requirement: Prompt templates
The system SHALL support named prompt templates from configuration, a built-in default template, and a no-prefix option, cycled with a key and shown in the status bar.

#### Scenario: Cycle template
- **WHEN** the user presses `Y`
- **THEN** the active template changes to the next one and its name is shown in the status bar

#### Scenario: No configuration
- **WHEN** no templates are configured
- **THEN** the built-in template "Explain this diff, potential bugs, and edge cases:" is used

### Requirement: Clipboard delivery and confirmation
The system SHALL copy the snippet to the system clipboard, falling back to the OSC 52 terminal escape when no system clipboard is available, and SHALL show a brief toast reporting success or failure.

#### Scenario: Successful copy
- **WHEN** the copy succeeds
- **THEN** a toast such as "Copied hunk (12-20) for AI" appears for about two seconds

#### Scenario: Remote session
- **WHEN** no system clipboard is reachable (for example over SSH)
- **THEN** the snippet is sent via OSC 52 and the toast states that the terminal clipboard was used
