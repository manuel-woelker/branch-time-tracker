use std::error::Error;
use std::fmt::{Display, Formatter};
use std::io::{Stdout, stdout};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Local, NaiveDate, Utc};
use crossterm::event::{Event, KeyCode, poll, read};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Cell, Clear, List, ListItem, Paragraph, Row, Table};
use ratatui::{Frame, Terminal};

use crate::branch_event_row::parse_branch_event_row;
use crate::database::KeyValuePair;
use crate::event::{BranchEvent, EventKind};
use crate::summary::{DailyBranchSummary, summarize_events};
use crate::tracking_engine::{TrackingEngine, TrackingEngineError};

const UI_TICK: StdDuration = StdDuration::from_millis(100);

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct UiState {
    now: DateTime<Utc>,
    summaries: Vec<DailyBranchSummary>,
    selected_date: Option<NaiveDate>,
    event_rows: Vec<KeyValuePair>,
    current_branches: Vec<CurrentBranchState>,
    view_mode: UiViewMode,
}

impl UiState {
    pub fn new(
        now: DateTime<Utc>,
        summaries: Vec<DailyBranchSummary>,
        selected_date: Option<NaiveDate>,
    ) -> Self {
        Self {
            now,
            summaries,
            selected_date,
            event_rows: Vec::new(),
            current_branches: Vec::new(),
            view_mode: UiViewMode::Summary,
        }
    }

    pub fn with_event_rows(mut self, event_rows: Vec<KeyValuePair>) -> Self {
        self.event_rows = event_rows;
        self
    }

    fn with_current_branches(mut self, current_branches: Vec<CurrentBranchState>) -> Self {
        self.current_branches = current_branches;
        self
    }

    fn with_view_mode(mut self, view_mode: UiViewMode) -> Self {
        self.view_mode = view_mode;
        self
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct CurrentBranchState {
    repository_name: String,
    branch_name: String,
}

impl CurrentBranchState {
    fn new(repository_name: impl Into<String>, branch_name: impl Into<String>) -> Self {
        Self {
            repository_name: repository_name.into(),
            branch_name: branch_name.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum UiViewMode {
    Summary,
    Events,
}

pub fn run_tracking_ui_with_shutdown(
    engine: &mut TrackingEngine,
    mut now: impl FnMut() -> DateTime<Utc>,
    shutdown_requested: Arc<AtomicBool>,
) -> RunTrackingUiResult<()> {
    let mut terminal = TerminalGuard::enter()?;
    let mut selected_date = None;
    let mut user_selected_date = false;
    let mut view_mode = UiViewMode::Summary;

    loop {
        if shutdown_requested.load(Ordering::Relaxed) {
            break;
        }

        engine.drain_pending()?;
        let event_rows = engine.stored_event_rows()?;
        let events = event_rows
            .iter()
            .map(parse_branch_event_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(TrackingEngineError::ParseBranchEventRow)?;
        let current_datetime = now();
        let summaries = summarize_events(&events, current_datetime);
        selected_date = if user_selected_date {
            normalize_selected_date(selected_date, &summaries)
        } else {
            newest_date(&summaries)
        };
        let state = UiState::new(current_datetime, summaries, selected_date)
            .with_event_rows(event_rows)
            .with_current_branches(current_branches(&events))
            .with_view_mode(view_mode);
        terminal.draw(|frame| render(frame, &state))?;

        if let Some(event) = next_ui_event(&shutdown_requested)? {
            match ui_command(event) {
                UiCommand::Quit => break,
                UiCommand::SelectNewerDay => {
                    selected_date = move_selected_date(selected_date, &state.summaries, 1);
                    user_selected_date = true;
                }
                UiCommand::SelectOlderDay => {
                    selected_date = move_selected_date(selected_date, &state.summaries, -1);
                    user_selected_date = true;
                }
                UiCommand::ToggleEvents => {
                    view_mode = match view_mode {
                        UiViewMode::Summary => UiViewMode::Events,
                        UiViewMode::Events => UiViewMode::Summary,
                    };
                }
                UiCommand::None => {}
            }
        }
    }

    Ok(())
}

fn next_ui_event(shutdown_requested: &AtomicBool) -> std::io::Result<Option<Event>> {
    next_ui_event_with(shutdown_requested, || poll(UI_TICK), read)
}

fn next_ui_event_with(
    shutdown_requested: &AtomicBool,
    mut poll_event: impl FnMut() -> std::io::Result<bool>,
    mut read_event: impl FnMut() -> std::io::Result<Event>,
) -> std::io::Result<Option<Event>> {
    loop {
        if shutdown_requested.load(Ordering::Relaxed) {
            return Ok(None);
        }

        match poll_event() {
            Ok(false) => return Ok(None),
            Ok(true) => match read_event() {
                Ok(event) => return Ok(Some(event)),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            },
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum UiCommand {
    None,
    Quit,
    SelectNewerDay,
    SelectOlderDay,
    ToggleEvents,
}

fn ui_command(event: Event) -> UiCommand {
    match event {
        Event::Key(key_event) => match key_event.code {
            KeyCode::Char('q') | KeyCode::Esc => UiCommand::Quit,
            KeyCode::Char('e') => UiCommand::ToggleEvents,
            KeyCode::Up => UiCommand::SelectNewerDay,
            KeyCode::Down => UiCommand::SelectOlderDay,
            _ => UiCommand::None,
        },
        _ => UiCommand::None,
    }
}

fn normalize_selected_date(
    selected_date: Option<NaiveDate>,
    summaries: &[DailyBranchSummary],
) -> Option<NaiveDate> {
    if summaries.is_empty() {
        return None;
    }

    match selected_date {
        Some(selected_date)
            if summaries
                .iter()
                .any(|summary| summary.date() == selected_date) =>
        {
            Some(selected_date)
        }
        _ => newest_date(summaries),
    }
}

fn newest_date(summaries: &[DailyBranchSummary]) -> Option<NaiveDate> {
    summaries.last().map(DailyBranchSummary::date)
}

fn move_selected_date(
    selected_date: Option<NaiveDate>,
    summaries: &[DailyBranchSummary],
    direction: isize,
) -> Option<NaiveDate> {
    let selected_date = normalize_selected_date(selected_date, summaries)?;
    let selected_index = summaries
        .iter()
        .position(|summary| summary.date() == selected_date)?;
    let next_index = selected_index
        .saturating_add_signed(direction)
        .min(summaries.len().saturating_sub(1));

    Some(summaries[next_index].date())
}

fn render(frame: &mut Frame<'_>, state: &UiState) {
    frame.render_widget(Clear, frame.area());

    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(3),
            Constraint::Length(1),
        ])
        .split(frame.area());

    frame.render_widget(header(state.now), vertical[0]);
    frame.render_widget(footer(), vertical[2]);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(24), Constraint::Min(40)])
        .split(vertical[1]);

    frame.render_widget(days_panel(state), body[0]);
    match state.view_mode {
        UiViewMode::Summary => render_branches_panel(frame, body[1], state),
        UiViewMode::Events => frame.render_widget(events_list(state), body[1]),
    }
}

fn header(now: DateTime<Utc>) -> Paragraph<'static> {
    let local_now = now.with_timezone(&Local);
    Paragraph::new(format!(
        "branch-time-tracker {:>56}",
        local_now.format("%Y-%m-%d %H:%M %Z")
    ))
}

fn footer() -> Paragraph<'static> {
    Paragraph::new(" up/down days  e events  q quit")
}

fn days_panel(state: &UiState) -> Paragraph<'static> {
    if state.summaries.is_empty() {
        return Paragraph::new("No tracked days").block(panel_block("Days"));
    }

    let lines = state
        .summaries
        .iter()
        .rev()
        .map(|summary| {
            let marker = if Some(summary.date()) == state.selected_date {
                ">"
            } else {
                " "
            };
            Line::from(format!("{marker} {}", summary.date().format("%a %Y-%m-%d")))
        })
        .collect::<Vec<_>>();

    Paragraph::new(lines).block(panel_block("Days"))
}

fn render_branches_panel(frame: &mut Frame<'_>, area: Rect, state: &UiState) {
    frame.render_widget(branches_panel(area, state), area);
}

fn branches_panel(area: Rect, state: &UiState) -> Table<'static> {
    let Some(selected_date) = state.selected_date else {
        return Table::new(
            [Row::new([Cell::from(
                "Start the tracker in a configured repository.",
            )])],
            [Constraint::Percentage(100)],
        )
        .block(panel_block("No events yet"));
    };

    let Some(summary) = state
        .summaries
        .iter()
        .find(|summary| summary.date() == selected_date)
    else {
        return Table::new(
            [Row::new([Cell::from("No branch intervals for this day.")])],
            [Constraint::Percentage(100)],
        )
        .block(panel_block("No intervals"));
    };

    let visible_rows_below_header = area.height.saturating_sub(3) as usize;
    let stats_row_count = 2;
    let branch_row_capacity = visible_rows_below_header.saturating_sub(stats_row_count);
    let mut rows = summary
        .branches()
        .iter()
        .take(branch_row_capacity)
        .map(|branch| {
            Row::new([
                Cell::from(branch.repository_name().to_owned()),
                Cell::from(format_duration(branch.duration())),
                Cell::from(branch.branch_name().to_owned()),
            ])
            .style(branch_row_style(
                state,
                branch.repository_name(),
                branch.branch_name(),
            ))
        })
        .collect::<Vec<_>>();

    let spacer_count = visible_rows_below_header.saturating_sub(rows.len() + stats_row_count);
    rows.extend(std::iter::repeat_with(|| Row::new(["", "", ""])).take(spacer_count));
    rows.push(Row::new([
        Cell::from("Started"),
        Cell::from(format_optional_local_time(summary.first_event_at())),
        Cell::from(""),
    ]));
    rows.push(Row::new([
        Cell::from("Total"),
        Cell::from(format_duration(summary.total_duration())),
        Cell::from(""),
    ]));

    Table::new(
        rows,
        [
            Constraint::Length(22),
            Constraint::Length(10),
            Constraint::Min(16),
        ],
    )
    .header(
        Row::new(["Repository", "Time", "Branch"])
            .style(Style::default().add_modifier(Modifier::BOLD)),
    )
    .block(panel_block(selected_date.to_string()))
}

fn branch_row_style(state: &UiState, repository_name: &str, branch_name: &str) -> Style {
    if is_current_branch(state, repository_name, branch_name) {
        Style::default().fg(Color::Green)
    } else {
        Style::default()
    }
}

fn is_current_branch(state: &UiState, repository_name: &str, branch_name: &str) -> bool {
    state.current_branches.iter().any(|current_branch| {
        current_branch.repository_name == repository_name
            && current_branch.branch_name == branch_name
    })
}

fn current_branches(events: &[BranchEvent]) -> Vec<CurrentBranchState> {
    let mut events = events.to_vec();
    events.sort_by_key(BranchEvent::datetime);
    let mut current_branches = Vec::<CurrentBranchState>::new();

    for event in events {
        match event.kind() {
            EventKind::StartWatching { branch_name } => {
                set_current_branch(&mut current_branches, event.repository_name(), branch_name)
            }
            EventKind::SwitchBranch { current_branch, .. } => set_current_branch(
                &mut current_branches,
                event.repository_name(),
                current_branch,
            ),
            EventKind::EndWatching => {
                current_branches.retain(|current_branch| {
                    current_branch.repository_name != event.repository_name()
                });
            }
        }
    }

    current_branches
}

fn set_current_branch(
    current_branches: &mut Vec<CurrentBranchState>,
    repository_name: &str,
    branch_name: &str,
) {
    if let Some(current_branch) = current_branches
        .iter_mut()
        .find(|current_branch| current_branch.repository_name == repository_name)
    {
        current_branch.branch_name = branch_name.to_owned();
        return;
    }

    current_branches.push(CurrentBranchState::new(repository_name, branch_name));
}

fn events_list(state: &UiState) -> List<'static> {
    if state.event_rows.is_empty() {
        return List::new([ListItem::new("No rows stored in the event database.")])
            .block(panel_block("Events"));
    }

    let items = state
        .event_rows
        .iter()
        .rev()
        .map(|row| {
            ListItem::new(format!(
                "{}  {}",
                row.key(),
                display_event_value(row.value())
            ))
        })
        .collect::<Vec<_>>();

    List::new(items).block(panel_block("Events"))
}

fn display_event_value(value: &str) -> String {
    value.replace('\t', "  ")
}

fn format_optional_local_time(datetime: Option<DateTime<Utc>>) -> String {
    datetime
        .map(format_local_time)
        .unwrap_or_else(|| "-".to_owned())
}

fn format_local_time(datetime: DateTime<Utc>) -> String {
    datetime.with_timezone(&Local).format("%H:%M").to_string()
}

fn panel_block(title: impl Into<String>) -> Block<'static> {
    Block::default().title(title.into()).borders(Borders::ALL)
}

fn format_duration(duration: chrono::Duration) -> String {
    let total_minutes = duration.num_minutes().max(0);
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;

    if hours == 0 {
        format!("{minutes}m")
    } else if minutes == 0 {
        format!("{hours}h")
    } else {
        format!("{hours}h {minutes}m")
    }
}

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    fn enter() -> std::io::Result<Self> {
        enable_raw_mode()?;
        execute!(stdout(), EnterAlternateScreen)?;
        let terminal = Terminal::new(CrosstermBackend::new(stdout()))?;

        Ok(Self { terminal })
    }

    fn draw<F>(&mut self, render: F) -> std::io::Result<()>
    where
        F: FnOnce(&mut Frame<'_>),
    {
        self.terminal.draw(render)?;
        Ok(())
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}

pub type RunTrackingUiResult<T> = Result<T, RunTrackingUiError>;

#[derive(Debug)]
pub enum RunTrackingUiError {
    Io(std::io::Error),
    TrackingEngine(TrackingEngineError),
}

impl Display for RunTrackingUiError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            RunTrackingUiError::Io(source) => write!(formatter, "terminal UI error: {source}"),
            RunTrackingUiError::TrackingEngine(source) => {
                write!(formatter, "terminal UI tracking error: {source}")
            }
        }
    }
}

impl Error for RunTrackingUiError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            RunTrackingUiError::Io(source) => Some(source),
            RunTrackingUiError::TrackingEngine(source) => Some(source),
        }
    }
}

impl From<std::io::Error> for RunTrackingUiError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<TrackingEngineError> for RunTrackingUiError {
    fn from(value: TrackingEngineError) -> Self {
        Self::TrackingEngine(value)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::event::BranchEvent;
    use crate::summary::summarize_events;

    use super::{UiState, UiViewMode, format_duration, render};

    #[test]
    fn renders_empty_state() {
        let mut terminal =
            Terminal::new(TestBackend::new(80, 8)).expect("test terminal should create");
        let state = UiState::new(datetime(14, 32), Vec::new(), None);

        terminal
            .draw(|frame| render(frame, &state))
            .expect("render should succeed");

        let buffer = terminal.backend().buffer();
        assert!(buffer_to_string(buffer).contains("No tracked days"));
        assert!(buffer_to_string(buffer).contains("Start the tracker"));
    }

    #[test]
    fn renders_populated_state() {
        let event = BranchEvent::start_watching(datetime(9, 0), "repo", "main")
            .expect("event should be valid");
        let summaries = summarize_events(&[event], datetime(11, 15));
        let state = UiState::new(
            datetime(11, 15),
            summaries,
            Some(datetime(11, 15).date_naive()),
        );
        let mut terminal =
            Terminal::new(TestBackend::new(80, 10)).expect("test terminal should create");

        terminal
            .draw(|frame| render(frame, &state))
            .expect("render should succeed");

        let output = buffer_to_string(terminal.backend().buffer());
        assert!(output.contains("repo"));
        assert!(output.contains("main"));
        assert!(output.contains("2h 15m"));
        assert!(output.contains("Started"));
        assert!(output.contains(&super::format_local_time(datetime(9, 0))));
    }

    #[test]
    fn renders_time_column_between_repository_and_branch() {
        let event = BranchEvent::start_watching(datetime(9, 0), "repo", "main")
            .expect("event should be valid");
        let summaries = summarize_events(&[event], datetime(11, 15));
        let state = UiState::new(
            datetime(11, 15),
            summaries,
            Some(datetime(11, 15).date_naive()),
        );
        let mut terminal =
            Terminal::new(TestBackend::new(80, 10)).expect("test terminal should create");

        terminal
            .draw(|frame| render(frame, &state))
            .expect("render should succeed");

        let header = (0..terminal.backend().buffer().area().height)
            .map(|y| buffer_line(terminal.backend().buffer(), y))
            .find(|line| line.contains("Repository"))
            .expect("summary header should render");
        let repository_index = header
            .find("Repository")
            .expect("repository heading should render");
        let time_index = header.find("Time").expect("time heading should render");
        let branch_index = header.find("Branch").expect("branch heading should render");

        assert!(repository_index < time_index);
        assert!(time_index < branch_index);
    }

    #[test]
    fn renders_current_branch_green() {
        let event = BranchEvent::start_watching(datetime(9, 0), "repo", "main")
            .expect("event should be valid");
        let summaries = summarize_events(&[event], datetime(11, 15));
        let state = UiState::new(
            datetime(11, 15),
            summaries,
            Some(datetime(11, 15).date_naive()),
        )
        .with_current_branches(vec![super::CurrentBranchState::new("repo", "main")]);
        let mut terminal =
            Terminal::new(TestBackend::new(80, 10)).expect("test terminal should create");

        terminal
            .draw(|frame| render(frame, &state))
            .expect("render should succeed");

        let buffer = terminal.backend().buffer();
        let row = (0..buffer.area().height)
            .find(|y| {
                let line = buffer_line(buffer, *y);
                line.contains("repo") && line.contains("main")
            })
            .expect("current branch row should render");

        assert!(buffer_line_has_color(buffer, row, Color::Green));
    }

    #[test]
    fn tracks_current_branches_from_events() {
        let events = [
            BranchEvent::start_watching(datetime(9, 0), "repo", "main")
                .expect("event should be valid"),
            BranchEvent::switch_branch(datetime(10, 0), "repo", "main", "feature")
                .expect("event should be valid"),
            BranchEvent::start_watching(datetime(9, 30), "other", "docs")
                .expect("event should be valid"),
        ];

        assert_eq!(
            super::current_branches(&events),
            vec![
                super::CurrentBranchState::new("repo", "feature"),
                super::CurrentBranchState::new("other", "docs"),
            ]
        );
    }

    #[test]
    fn clears_current_branch_after_end_watching() {
        let events = [
            BranchEvent::start_watching(datetime(9, 0), "repo", "main")
                .expect("event should be valid"),
            BranchEvent::end_watching(datetime(10, 0), "repo", "main")
                .expect("event should be valid"),
        ];

        assert_eq!(super::current_branches(&events), Vec::new());
    }

    #[test]
    fn renders_started_and_total_at_bottom_of_summary_panel() {
        let event = BranchEvent::start_watching(datetime(9, 0), "repo", "main")
            .expect("event should be valid");
        let summaries = summarize_events(&[event], datetime(11, 15));
        let state = UiState::new(
            datetime(11, 15),
            summaries,
            Some(datetime(11, 15).date_naive()),
        );
        let mut terminal =
            Terminal::new(TestBackend::new(80, 12)).expect("test terminal should create");

        terminal
            .draw(|frame| render(frame, &state))
            .expect("render should succeed");

        let buffer = terminal.backend().buffer();
        assert!(buffer_line(buffer, 8).contains("Started"));
        assert!(buffer_line(buffer, 9).contains("Total"));
    }

    #[test]
    fn renders_event_rows() {
        let state = UiState::new(datetime(11, 15), Vec::new(), None)
            .with_event_rows(vec![crate::database::KeyValuePair::new(
                "2026-06-06T09:00:00+00:00:repo",
                "start_watching\tmain",
            )])
            .with_view_mode(UiViewMode::Events);
        let mut terminal =
            Terminal::new(TestBackend::new(100, 8)).expect("test terminal should create");

        terminal
            .draw(|frame| render(frame, &state))
            .expect("render should succeed");

        let output = buffer_to_string(terminal.backend().buffer());
        assert!(output.contains("Events"));
        assert!(output.contains("2026-06-06T09:00:00+00:00:repo"));
        assert!(output.contains("start_watching"));
        assert!(output.contains("main"));
        assert!(!output.contains('\t'));
    }

    #[test]
    fn clears_event_list_when_switching_back_to_summary() {
        let event = BranchEvent::start_watching(datetime(9, 0), "repo", "main")
            .expect("event should be valid");
        let summaries = summarize_events(&[event], datetime(11, 15));
        let summary_state = UiState::new(
            datetime(11, 15),
            summaries,
            Some(datetime(11, 15).date_naive()),
        );
        let events_state = UiState::new(datetime(11, 15), Vec::new(), None)
            .with_event_rows(vec![crate::database::KeyValuePair::new(
                "2026-06-06T09:00:00+00:00:repo",
                "start_watching\tmain",
            )])
            .with_view_mode(UiViewMode::Events);
        let mut terminal =
            Terminal::new(TestBackend::new(100, 8)).expect("test terminal should create");

        terminal
            .draw(|frame| render(frame, &events_state))
            .expect("event render should succeed");
        assert!(buffer_to_string(terminal.backend().buffer()).contains("start_watching"));

        terminal
            .draw(|frame| render(frame, &summary_state))
            .expect("summary render should succeed");

        let output = buffer_to_string(terminal.backend().buffer());
        assert!(!output.contains("start_watching"));
        assert!(output.contains("Repository"));
        assert!(output.contains("Total"));
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(chrono::Duration::minutes(48)), "48m");
        assert_eq!(format_duration(chrono::Duration::minutes(60)), "1h");
        assert_eq!(format_duration(chrono::Duration::minutes(135)), "2h 15m");
    }

    #[test]
    fn replaces_tabs_in_event_values_for_display() {
        assert_eq!(
            super::display_event_value("switch_branch\tmain\tfeature"),
            "switch_branch  main  feature"
        );
    }

    #[test]
    fn maps_e_to_event_view_toggle() {
        let event = crossterm::event::Event::Key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('e'),
            crossterm::event::KeyModifiers::empty(),
        ));

        assert_eq!(super::ui_command(event), super::UiCommand::ToggleEvents);
    }

    #[test]
    fn exits_event_wait_when_shutdown_interrupts_polling() {
        let shutdown_requested = AtomicBool::new(false);

        let event = super::next_ui_event_with(
            &shutdown_requested,
            || {
                shutdown_requested.store(true, Ordering::Relaxed);
                Err(std::io::Error::from(std::io::ErrorKind::Interrupted))
            },
            || panic!("read should not run"),
        )
        .expect("interrupted polling should be retried");

        assert_eq!(event, None);
    }

    #[test]
    fn moves_selected_date_with_cursor_direction() {
        let summaries = summarize_events(
            &[
                BranchEvent::start_watching(day_datetime(4, 9, 0), "repo", "main")
                    .expect("event should be valid"),
                BranchEvent::switch_branch(day_datetime(5, 9, 0), "repo", "main", "feature")
                    .expect("event should be valid"),
                BranchEvent::switch_branch(day_datetime(6, 9, 0), "repo", "feature", "main")
                    .expect("event should be valid"),
            ],
            day_datetime(6, 10, 0),
        );

        let newest = Some(day_datetime(6, 10, 0).date_naive());
        let middle = Some(day_datetime(5, 10, 0).date_naive());
        let oldest = Some(day_datetime(4, 10, 0).date_naive());

        assert_eq!(super::move_selected_date(newest, &summaries, -1), middle);
        assert_eq!(super::move_selected_date(middle, &summaries, -1), oldest);
        assert_eq!(super::move_selected_date(oldest, &summaries, -1), oldest);
        assert_eq!(super::move_selected_date(oldest, &summaries, 1), middle);
    }

    fn buffer_to_string(buffer: &ratatui::buffer::Buffer) -> String {
        buffer
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    }

    fn buffer_line(buffer: &ratatui::buffer::Buffer, y: u16) -> String {
        (0..buffer.area().width)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
    }

    fn buffer_line_has_color(buffer: &ratatui::buffer::Buffer, y: u16, color: Color) -> bool {
        (0..buffer.area().width).any(|x| buffer[(x, y)].fg == color)
    }

    fn datetime(hour: u32, minute: u32) -> chrono::DateTime<Utc> {
        day_datetime(6, hour, minute)
    }

    fn day_datetime(day: u32, hour: u32, minute: u32) -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, day, hour, minute, 0)
            .single()
            .expect("test datetime should be valid")
    }
}
