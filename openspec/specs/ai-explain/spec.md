# ai-explain Specification

## Purpose

Provides optional, on-demand plain-language explanations of diff hunks or files through a user-configured AI command, without ever blocking navigation or requiring AI setup to use the tool.

## Requirements

### Requirement: Optional and offline by default
The system SHALL be fully usable with no AI configuration and SHALL NOT make any AI call or network request unless the user explicitly triggers an explanation.

#### Scenario: Not configured
- **WHEN** no explain command is configured and the user presses `e`
- **THEN** a toast explains that AI explain is not configured and references the README, and nothing else happens

#### Scenario: No automatic calls
- **WHEN** the user scrolls and moves between files and hunks with explain configured
- **THEN** no explanation is requested

### Requirement: On-demand trigger per hunk or file
The system SHALL request an explanation for the current hunk with `e` and for the whole current file with `E`.

#### Scenario: Explain hunk
- **WHEN** the user presses `e` on a hunk
- **THEN** an explanation is requested for that hunk only

### Requirement: Command provider
The system SHALL run the configured explain command through the user's shell, write the prompt to its standard input, and use its standard output as the explanation.

#### Scenario: Successful command
- **WHEN** the configured command is `claude -p` and it exits with status 0
- **THEN** its standard output is shown as the explanation

#### Scenario: Command failure
- **WHEN** the command exits with non-zero status
- **THEN** the drawer shows an error state including the exit code and the last lines of standard error

### Requirement: Shared prompt content
The prompt sent to the explain command SHALL be the same Markdown snippet produced by Copy for AI for the same selection, prefixed with an explanation instruction asking for what changed, why it matters, and potential risks in plain language.

#### Scenario: Prompt matches copy
- **WHEN** the user explains a hunk
- **THEN** the prompt body equals the Copy for AI snippet of that hunk, preceded by the explanation instruction

### Requirement: Non-blocking with timeout and cancel
The system SHALL run explanations in the background, keep navigation responsive, enforce a configurable timeout (default 60 seconds), and let the user cancel a running request.

#### Scenario: Navigate while loading
- **WHEN** an explanation is running
- **THEN** the user can move between files and hunks and the drawer shows a loading state for the pending request

#### Scenario: Cancel
- **WHEN** the user presses `Esc` in the drawer while a request runs
- **THEN** the command process is terminated and the drawer shows that the request was cancelled

#### Scenario: Timeout
- **WHEN** the command runs longer than the timeout
- **THEN** the process is terminated and the drawer shows a timeout error

### Requirement: Explanation drawer
The system SHALL render explanations in a toggleable drawer that scrolls independently and indicates which hunk or file the explanation belongs to.

#### Scenario: Toggle drawer
- **WHEN** the user presses the drawer toggle key
- **THEN** the drawer is hidden or shown without discarding its content

### Requirement: In-memory cache
The system SHALL cache explanations in memory keyed by a hash of the command, the prompt template version, and the exact prompt content, and SHALL serve repeated requests from the cache.

#### Scenario: Repeat request
- **WHEN** the user explains the same hunk twice in a session with the same command
- **THEN** the second request is answered immediately from cache without running the command

#### Scenario: Content changed
- **WHEN** the hunk content changes (for example after a refresh)
- **THEN** the cache key differs and a new explanation is requested

### Requirement: Opt-in disk cache
The system SHALL persist explanations to a user cache directory only when disk caching is enabled in configuration, and SHALL force a fresh request when the user asks to regenerate.

#### Scenario: Disk cache disabled by default
- **WHEN** disk caching is not enabled
- **THEN** no explanation content is written to disk

#### Scenario: Regenerate
- **WHEN** the user presses the regenerate key on a cached explanation
- **THEN** the command runs again and the cache entry is replaced
