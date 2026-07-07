# Branch Time Tracker

`branch-time-tracker` is a Rust CLI for tracking how much time is spent on Git branches across configured projects.

The intended workflow is:

1. Define projects or directories in a TOML configuration file.
2. Watch or poll each configured Git working tree.
3. Record changes to the currently checked out branch as timestamped events.
4. Store those events in an embedded key-value store keyed by event date.
5. Extract and analyze the events to calculate time spent per branch per day.
6. Display daily branch time summaries in a terminal UI built with `ratatui`.

## What problem does this solve?

Development time is often split across branches, repositories, reviews, experiments, and interruptions.
This project aims to make branch-level time visible without requiring manual timers.

Instead of asking the user to start and stop sessions, the tracker observes branch changes in configured Git directories and turns those changes into daily summaries.

## How is tracking expected to work?

The tracker will read a TOML configuration file that lists projects or directories to track.
Each configured path should point to a Git working tree.

When the currently checked out branch changes in a tracked directory, the CLI records an event containing at least:

- the event timestamp
- the event date
- the tracked project path or project identifier
- the previous branch, when known
- the current branch

Events are written to an embedded key-value store.
The key space is organized by event date so daily summaries can be extracted efficiently without scanning unrelated history.

## How are interrupted sessions recovered?

While tracking, the CLI writes the current ISO timestamp to `.branch-time-tracker.heartbeat` once per minute.
The file is truncated on each update without an explicit flush or filesystem sync.

On the next startup, the tracker reads that timestamp and closes any branch sessions that are still active in the event database.
This bounds time attributed after a crash or computer shutdown to the last recorded heartbeat.

## What does the configuration look like?

The CLI reads a TOML configuration file with `[[projects]]` entries.
Each project requires a `path`.
The `name` field is optional; when omitted, the name is derived from the last part of the path.

```toml
[[projects]]
name = "branch-time-tracker"
path = "/data/projects/branch-time-tracker"

[[projects]]
path = "/data/projects/ocelot"
```

In this example, the second project is named `ocelot`.

Print the resolved configuration with:

```sh
cargo run -- config ./branch-time-tracker.toml
```

## How are daily summaries produced?

Daily summaries are derived from the event stream.
For each configured project, the analyzer reconstructs branch intervals from consecutive branch-change events and groups elapsed time by date and branch.

The resulting view should answer questions like:

- Which branches did I work on today?
- How much time was spent on each branch?
- Which repositories contributed to that time?
- Where are there gaps or ambiguous intervals?

## How will the UI work?

The default command opens a terminal UI using `ratatui`.
It shows tracked days on the left and branch totals for the selected day on the right.

The first version prioritizes clarity over dashboard flair:

- daily branch totals
- project-level breakdowns
- clear handling for unknown or incomplete intervals
- `q` or `Esc` to quit

## What is implemented today?

The repository currently contains:

- TOML project configuration parsing
- a PAL abstraction for testable file, process, watcher, and time behavior
- Git current-branch detection
- branch event modeling
- persistent `redb` event storage with an in-memory demo backend
- heartbeat-based recovery for interrupted tracking sessions
- tab-delimited branch event row parsing and emitting
- daily UTC branch-time summary calculation
- a basic `ratatui` terminal UI
- a synthetic demo PAL

Run the tracker in this repository with `cargo run`.
It reads `branch-time-tracker.toml` from the current directory.

Try the synthetic demo with `cargo run -- --demo`.

Run repository checks with:

```sh
nao check
```

If `nao` is unavailable, run:

```sh
./scripts/check-code.sh
```
