# What problem are we solving?

The tracker currently records branch events and prints stored rows for temporary visualization.
The next user-facing step is a terminal UI that turns those events into daily branch-time summaries.

The UI should show a list of days and, for each selected day, show how much time was spent on each branch during that day.
The event stream should remain the source of truth.

# What should the first UI show?

The first `ratatui` UI should prioritize a clear operational view over visual polish.

It should show:

- a list of days that have tracked events
- the selected day
- branch totals for the selected day
- enough branch/repository context to understand where the time came from
- clear empty states when no events or no branch intervals exist

The first version can use a simple split layout:

- left pane: days
- right pane: branch totals for the selected day

# What should the UI roughly look like?

Sketch:

```text
branch-time-tracker                                       2026-06-06 14:32 UTC
+-- Days -------------+ +-- 2026-06-06 -------------------------------------+
| > Sat 2026-06-06    | | Repository            Branch                 Time |
|   Fri 2026-06-05    | | branch-time-tracker   main                 2h 15m |
|   Thu 2026-06-04    | | branch-time-tracker   ui-plan                48m  |
|                     | | ocelot                feature/config         31m  |
|                     | |                                                   |
|                     | | Total                                      3h 34m |
+---------------------+ +---------------------------------------------------+
 q quit
```

Empty state:

```text
branch-time-tracker                                       2026-06-06 14:32 UTC
+-- Days -------------+ +-- No events yet ----------------------------------+
| No tracked days      | | Start the tracker in a configured repository.    |
+---------------------+ +---------------------------------------------------+
 q quit
```

The sketch is intentionally plain.
The first implementation should favor readable spacing, stable columns, and predictable keyboard behavior over decorative styling.

# How should events become daily summaries?

Add an analysis layer that converts ordered `BranchEvent` data into intervals.

Recommended model:

- `StartWatching` begins time on its branch
- `SwitchBranch` closes the previous branch interval and begins the current branch interval
- `EndWatching` closes the current branch interval

Daily totals should split intervals across UTC day boundaries because event datetimes are UTC.
For example, an interval from `2026-06-06T23:30Z` to `2026-06-07T00:30Z` should count 30 minutes on each day.

# What event data does the UI need?

The UI needs typed `BranchEvent` values, not only the current temporary tab-delimited database rows.

Keep the current tab-delimited database value format for now, but formalize it behind a small parser/emitter API.
The UI should consume typed `BranchEvent` values from that parser instead of parsing ad hoc strings in rendering code.

The format should remain:

- `start_watching\t<branch>`
- `switch_branch\t<previous_branch>\t<current_branch>`
- `end_watching\t<branch>`

Branch and repository names already reject tab characters, which keeps this format simple enough for the next slice.

# What is in scope?

- Add `ratatui` and terminal backend dependencies.
- Add daily summary domain types.
- Add event-to-summary analysis.
- Add a basic `ratatui` UI screen.
- Wire the existing demo mode into the UI so synthetic branch changes can be seen.
- Keep keyboard handling minimal: quit should be enough for the first slice.

# What is out of scope?

- Persistent embedded database selection.
- Full interactive navigation polish.
- Mouse support.
- Filtering by repository.
- Rich charts, sparklines, or theme work.
- Non-UTC reporting.
- Editing or correcting tracked events.

# What implementation approach should we use?

Add the work in layers:

- `branch_summary` or `summary` module for interval analysis and daily totals
- `ui` module for ratatui rendering
- small bridge from `TrackingEngine` output/state to UI state

Keep `TrackingEngine` responsible for receiving domain messages and storing events.
Keep the UI responsible for rendering already-computed view state.
Do not make the UI own Git, file watching, or database behavior.

# What should the summary types look like?

Suggested types:

- `DailyBranchSummary`
  - `date`
  - `branches`
- `BranchDurationSummary`
  - `repository_name`
  - `branch_name`
  - `duration`
- `BranchInterval`
  - `repository_name`
  - `branch_name`
  - `started_at`
  - `ended_at`

The exact names can change during implementation, but the separation should remain:

- intervals are derived facts
- daily summaries are grouped presentation data
- UI state is rendering/navigation state

# How should unfinished intervals be handled?

Use the current PAL datetime as the temporary end for an open interval while the tracker is running.
This makes the UI useful during an active session.

Completed reports can later use an explicit `EndWatching` event or a chosen report cutoff.

# What is the recommended implementation order?

- [x] Add `ratatui` and terminal backend dependencies.
- [x] Add a tab-delimited branch event emitter for database values.
- [x] Add a tab-delimited branch event parser for database values.
- [x] Add parser/emitter tests for start, switch, and end events.
- [x] Add parser tests for malformed rows.
- [x] Add summary data types for intervals and daily branch totals.
- [x] Implement event stream analysis for start, switch, and end events.
- [x] Split intervals across UTC day boundaries.
- [x] Add colocated tests for single-day branch totals.
- [x] Add colocated tests for branch switches.
- [x] Add colocated tests for intervals that cross UTC day boundaries.
- [x] Add colocated tests for open intervals using current PAL datetime.
- [x] Add a basic ratatui renderer for day list plus branch totals.
- [x] Add a UI command path or make the main tracker path render the UI instead of printing rows.
- [x] Wire demo mode so `cargo run -- --demo` shows synthetic branch switches in the UI.
- [x] Update README usage notes if command behavior changes.
- [x] Run `nao check`.

# How should this be verified?

Automated verification:

- summary tests for event-to-interval conversion
- summary tests for daily grouping and duration totals
- UI rendering tests for empty and populated state where practical
- existing CLI/config/engine tests should continue to pass

Manual verification:

```sh
cargo run -- --demo
```

Expected demo behavior:

- UI opens without requiring a real config file
- synthetic branch events appear
- branch totals update as demo branch switches occur
- quit works cleanly

Repository verification:

```sh
nao check
```

Completed verification:

- `cargo test`
- `nao check`
- `cargo run -- --demo`

# What assumptions and risks matter?

The plan assumes UTC days are the reporting unit.
If users later want local calendar days, that should be a deliberate product choice and likely configurable.

The current database row format is tab-delimited and should remain in place for this work.
The UI should avoid direct coupling to that format by using the parser/emitter API.

Terminal UI tests can become brittle if they assert too much layout detail.
Prefer testing summary calculations heavily and keeping rendering tests focused on important visible text.

The first UI should avoid overengineering.
A simple two-pane display is enough to make the tracker useful and validate the event model.
