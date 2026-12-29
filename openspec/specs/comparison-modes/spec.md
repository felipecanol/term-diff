# comparison-modes Specification

## Purpose

Defines what the tool compares: the working tree, the last commit, any specific commit, or two branches, how the user selects and launches into each comparison, and how the active comparison is summarized on screen.

## Requirements

### Requirement: Working tree comparison
The system SHALL provide a Working tree mode that shows staged, unstaged, and untracked changes relative to `HEAD`.

#### Scenario: Dirty working tree
- **WHEN** the user selects Working tree mode and the repository has modified, staged, and untracked files
- **THEN** all three kinds of change appear in the file list, with untracked files shown as added

#### Scenario: Clean working tree
- **WHEN** the user selects Working tree mode and there are no changes
- **THEN** the diff area shows a "No changes" message instead of an empty pane

### Requirement: Manual refresh
The system SHALL re-read the active comparison from Git when the user presses the refresh key, preserving the selected file when it still exists.

#### Scenario: File edited while viewing
- **WHEN** the user edits a file outside the tool and presses `r` in Working tree mode
- **THEN** the updated diff is shown and the same file remains selected

### Requirement: Last commit comparison
The system SHALL provide a Last commit mode showing the changes introduced by `HEAD`.

#### Scenario: Inspect HEAD
- **WHEN** the user selects Last commit mode
- **THEN** the diff shows `HEAD~1..HEAD` changes and the header labels the comparison with the short SHA and subject of `HEAD`

#### Scenario: Root commit
- **WHEN** `HEAD` has no parent
- **THEN** the diff shows the full contents of the root commit as added files

### Requirement: Specific commit comparison
The system SHALL provide a commit picker listing commits with short hash, author, relative time, and subject, and SHALL show the selected commit's changes against its first parent.

#### Scenario: Pick a commit
- **WHEN** the user opens the commit picker and selects a commit
- **THEN** the diff view shows that commit's changes and the header shows `commit <short-sha>` with its subject

#### Scenario: Filter commits
- **WHEN** the user types text into the commit picker filter
- **THEN** only commits whose hash, author, or subject contain the text (case-insensitive) are listed

### Requirement: Branch comparison
The system SHALL provide a Branch mode where the user picks a base and a target ref from local and remote branches and sees the diff between them.

#### Scenario: Pick base and target
- **WHEN** the user picks `main` as base and `feature/auth` as target
- **THEN** the diff view shows the changes between them and the header shows `main...feature/auth`

### Requirement: Two-dot and three-dot toggle
In Branch mode the system SHALL let the user toggle between a merge-base comparison (`A...B`, the default) and a direct comparison (`A..B`).

#### Scenario: Toggle to two-dot
- **WHEN** the user presses the range toggle key in Branch mode
- **THEN** the diff is recomputed as a direct comparison and the header label changes from `A...B` to `A..B`

### Requirement: In-app mode switcher
The system SHALL offer a mode switcher, reachable from any view, that lists all four modes and switches to the chosen one.

#### Scenario: Switch modes by key
- **WHEN** the user presses `m` and then `2`
- **THEN** the commit picker opens

### Requirement: CLI launch target
The system SHALL accept an optional positional target that selects the starting comparison: `HEAD`, a commit-ish, `A..B`, or `A...B`, plus a flag to start in Working tree mode.

#### Scenario: Launch into a range
- **WHEN** the user runs `term_diff main...feature/auth`
- **THEN** the tool opens directly in Branch mode with that three-dot comparison

#### Scenario: Launch into a commit
- **WHEN** the user runs `term_diff abc1234`
- **THEN** the tool opens in Specific commit mode showing commit `abc1234`

#### Scenario: Invalid target
- **WHEN** the target does not resolve to a commit or valid range
- **THEN** the tool exits with a non-zero status and a message naming the unresolved ref

### Requirement: Default starting mode
When no target is given, the system SHALL start in Working tree mode if the working tree has changes, and in Last commit mode otherwise.

#### Scenario: Clean repository launch
- **WHEN** the user runs `term_diff` with no arguments in a clean repository
- **THEN** the tool opens in Last commit mode

#### Scenario: Repository without commits
- **WHEN** the user runs `term_diff` in a repository with no commits
- **THEN** the tool opens in Working tree mode and the commit-based modes report that no commits exist

### Requirement: Context header
The system SHALL display a header showing the active comparison label, the number of files changed broken down by status (added, modified, deleted, renamed), and total added and deleted lines.

#### Scenario: Header stats
- **WHEN** a comparison changes 3 added, 8 modified, and 1 deleted file with 340 added and 87 deleted lines
- **THEN** the header shows the comparison label, `12 files (A3 M8 D1)`, `+340`, and `-87`

#### Scenario: Detached HEAD
- **WHEN** the repository is in detached HEAD state
- **THEN** the header indicates detached HEAD with the short SHA instead of a branch name

### Requirement: Non-Git directory
The system SHALL exit with a clear error message and non-zero status when launched outside a Git repository or when `git` is not available.

#### Scenario: Outside a repository
- **WHEN** the user runs `term_diff` in a directory that is not inside a Git repository
- **THEN** the tool prints an error stating it is not a Git repository and exits without entering the TUI
