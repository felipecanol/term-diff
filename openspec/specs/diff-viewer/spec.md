# diff-viewer Specification

## Purpose

Defines how changed files and their diffs are presented and navigated in the terminal: layout, file list, diff rendering, navigation, view toggles, keybinding help, and handling of unusual content.

## Requirements

### Requirement: Multi-pane layout
The system SHALL render a header, a left file pane, a main diff pane, and a bottom keybinding bar, and SHALL re-layout when the terminal is resized.

#### Scenario: Terminal resize
- **WHEN** the user resizes the terminal
- **THEN** all panes are redrawn to fit the new size without losing the current file, scroll position, or selection

### Requirement: File list
The file pane SHALL list every changed file with a status badge (`A`, `M`, `D`, `R`), its path (showing `old -> new` for renames), and its added/deleted line counts.

#### Scenario: Renamed file
- **WHEN** a comparison contains a file renamed from `a.rs` to `b.rs` with 3 added lines
- **THEN** the file list shows `R`, `a.rs -> b.rs`, and `+3`

#### Scenario: Selecting a file
- **WHEN** the user moves the selection in the file list
- **THEN** the diff pane shows the diff of the selected file

### Requirement: Unified diff view
The system SHALL render diffs in a unified view by default, with old and new line numbers, hunk headers visually separated, additions in green, deletions in red, and context lines in a neutral style.

#### Scenario: Rendering a hunk
- **WHEN** a file with one modified hunk is displayed
- **THEN** the hunk header is shown on its own separated line and each line shows its old and/or new line number with color by change type

### Requirement: Side-by-side view
The system SHALL offer a side-by-side view, toggled by a key, that aligns old lines on the left and new lines on the right.

#### Scenario: Toggle side-by-side
- **WHEN** the user presses `s` in a terminal at least 120 columns wide
- **THEN** the diff is shown side by side with deletions paired to their corresponding additions

#### Scenario: Narrow terminal
- **WHEN** side-by-side is enabled and the terminal is narrower than 120 columns
- **THEN** the diff falls back to unified view and the status bar indicates the fallback

### Requirement: Syntax and word-level highlighting
The system SHALL syntax-highlight diff content based on file type and SHALL emphasize the changed words within paired deleted/added lines.

#### Scenario: Word-level change
- **WHEN** a line changes from `if now > exp {` to `if now >= exp - SKEW {`
- **THEN** only the differing segments are rendered with the stronger emphasis on each side

#### Scenario: Unknown file type
- **WHEN** the file type has no known syntax
- **THEN** the diff is shown with diff coloring only and no error

### Requirement: Hunk and file navigation
The system SHALL let the user jump to the next/previous hunk and next/previous file with dedicated keys.

#### Scenario: Next hunk across files
- **WHEN** the cursor is on the last hunk of a file and the user presses `]`
- **THEN** the view moves to the first hunk of the next file

### Requirement: Collapse and expand files
The system SHALL let the user collapse a file's diff to its header and expand it again.

#### Scenario: Collapse
- **WHEN** the user presses the collapse key on an expanded file
- **THEN** only the file header line is shown for that file

### Requirement: Whitespace and wrap toggles
The system SHALL provide toggles to ignore whitespace-only changes and to wrap long lines, and SHALL show their state in the status bar.

#### Scenario: Ignore whitespace
- **WHEN** the user enables ignore-whitespace on a file whose only change is indentation
- **THEN** the diff is recomputed and the file reports no visible changes

### Requirement: Keybinding bar and help modal
The system SHALL show a compact bar of the most relevant keys for the current context and a `?` modal listing all keybindings, generated from the same keymap.

#### Scenario: Open help
- **WHEN** the user presses `?`
- **THEN** a modal lists every keybinding with its description and closes on `?` or `Esc`

### Requirement: Mouse support
The system SHALL support mouse wheel scrolling and click-to-select in the file list and diff pane, while every action remains reachable by keyboard.

#### Scenario: Click a file
- **WHEN** the user clicks a file in the file list
- **THEN** that file becomes selected and its diff is shown

### Requirement: Binary files
The system SHALL show binary files in the file list and render a placeholder with old and new sizes instead of a textual diff.

#### Scenario: Binary file selected
- **WHEN** the user selects a changed PNG file
- **THEN** the diff pane shows that the file is binary along with its old and new sizes

### Requirement: Large patch truncation
The system SHALL truncate a single file's patch above 5,000 lines or 1 MB, show a banner explaining the truncation, and load the remainder on request.

#### Scenario: Load more
- **WHEN** a truncated file is displayed and the user presses `L`
- **THEN** the full patch is loaded and the banner is removed

### Requirement: Responsive UI
The system SHALL keep accepting input and redrawing while Git commands, patch loading, or highlighting are in progress, showing a loading indicator for content not yet available.

#### Scenario: Slow diff
- **WHEN** a file's patch takes noticeable time to load
- **THEN** the user can still move in the file list and the diff pane shows a loading indicator until the patch arrives
