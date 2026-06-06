use std::error::Error;
use std::fmt::{Display, Formatter};
use std::io::{Stdout, stdout};
use std::time::Duration as StdDuration;

use chrono::{DateTime, NaiveDate, Utc};
use crossterm::event::{Event, KeyCode, poll, read};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table};
use ratatui::{Frame, Terminal};

use crate::summary::{DailyBranchSummary, summarize_events};
use crate::tracking_engine::{TrackingEngine, TrackingEngineError};

const UI_TICK: StdDuration = StdDuration::from_millis(100);

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct UiState {
    now: DateTime<Utc>,
    summaries: Vec<DailyBranchSummary>,
    selected_date: Option<NaiveDate>,
}

impl UiState {
    pub fn new(now: DateTime<Utc>, summaries: Vec<DailyBranchSummary>) -> Self {
        let selected_date = summaries.last().map(DailyBranchSummary::date);

        Self {
            now,
            summaries,
            selected_date,
        }
    }
}

pub fn run_tracking_ui(
    engine: &mut TrackingEngine,
    mut now: impl FnMut() -> DateTime<Utc>,
) -> RunTrackingUiResult<()> {
    let mut terminal = TerminalGuard::enter()?;

    loop {
        engine.drain_pending()?;
        let events = engine.stored_branch_events()?;
        let current_datetime = now();
        let state = UiState::new(
            current_datetime,
            summarize_events(&events, current_datetime),
        );
        terminal.draw(|frame| render(frame, &state))?;

        if poll(UI_TICK)? && should_quit(read()?) {
            break;
        }
    }

    Ok(())
}

fn should_quit(event: Event) -> bool {
    matches!(
        event,
        Event::Key(key_event)
            if matches!(key_event.code, KeyCode::Char('q') | KeyCode::Esc)
    )
}

fn render(frame: &mut Frame<'_>, state: &UiState) {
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
    frame.render_widget(branches_panel(state), body[1]);
}

fn header(now: DateTime<Utc>) -> Paragraph<'static> {
    Paragraph::new(format!(
        "branch-time-tracker {:>56}",
        now.format("%Y-%m-%d %H:%M UTC")
    ))
}

fn footer() -> Paragraph<'static> {
    Paragraph::new(" q quit")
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

fn branches_panel(state: &UiState) -> Table<'static> {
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

    let mut rows = summary
        .branches()
        .iter()
        .map(|branch| {
            Row::new([
                Cell::from(branch.repository_name().to_owned()),
                Cell::from(branch.branch_name().to_owned()),
                Cell::from(format_duration(branch.duration())),
            ])
        })
        .collect::<Vec<_>>();

    rows.push(Row::new(["", "", ""]));
    rows.push(Row::new([
        Cell::from("Total"),
        Cell::from(""),
        Cell::from(format_duration(summary.total_duration())),
    ]));

    Table::new(
        rows,
        [
            Constraint::Length(22),
            Constraint::Min(16),
            Constraint::Length(10),
        ],
    )
    .header(
        Row::new(["Repository", "Branch", "Time"])
            .style(Style::default().add_modifier(Modifier::BOLD)),
    )
    .block(panel_block(selected_date.to_string()))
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

    use crate::event::BranchEvent;
    use crate::summary::summarize_events;

    use super::{UiState, format_duration, render};

    #[test]
    fn renders_empty_state() {
        let mut terminal =
            Terminal::new(TestBackend::new(80, 8)).expect("test terminal should create");
        let state = UiState::new(datetime(14, 32), Vec::new());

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
        let state = UiState::new(datetime(11, 15), summaries);
        let mut terminal =
            Terminal::new(TestBackend::new(80, 10)).expect("test terminal should create");

        terminal
            .draw(|frame| render(frame, &state))
            .expect("render should succeed");

        let output = buffer_to_string(terminal.backend().buffer());
        assert!(output.contains("repo"));
        assert!(output.contains("main"));
        assert!(output.contains("2h 15m"));
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(chrono::Duration::minutes(48)), "48m");
        assert_eq!(format_duration(chrono::Duration::minutes(60)), "1h");
        assert_eq!(format_duration(chrono::Duration::minutes(135)), "2h 15m");
    }

    fn buffer_to_string(buffer: &ratatui::buffer::Buffer) -> String {
        buffer
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    }

    fn datetime(hour: u32, minute: u32) -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 6, hour, minute, 0)
            .single()
            .expect("test datetime should be valid")
    }
}
