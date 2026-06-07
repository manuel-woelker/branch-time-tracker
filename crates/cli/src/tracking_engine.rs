use std::error::Error;
use std::fmt::{Display, Formatter};

use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::branch_event_row::{BranchEventRow, ParseBranchEventRowError, parse_branch_event_row};
use crate::database::{
    BorrowedKeyValuePair, Database, DatabaseError, DatabaseHandle, KeyValuePair,
};
use crate::event::{BranchEvent, BranchEventError};

const ALL_STORED_EVENTS_START_KEY: &str = "";
const ALL_STORED_EVENTS_END_KEY: &str = "\u{10ffff}";

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum EngineEvent {
    BranchEvent { event: BranchEvent },
    Stop,
}

#[derive(Debug)]
pub struct TrackingEngine {
    database: DatabaseHandle,
    sender: Sender<EngineEvent>,
    receiver: Receiver<EngineEvent>,
}

impl TrackingEngine {
    pub fn new(database: DatabaseHandle) -> Self {
        let (sender, receiver) = unbounded();

        Self {
            database,
            sender,
            receiver,
        }
    }

    pub fn sender(&self) -> Sender<EngineEvent> {
        self.sender.clone()
    }

    pub fn run_until_stopped(&mut self) -> TrackingEngineResult<()> {
        while let Ok(event) = self.receiver.recv() {
            let should_stop = self.handle_event(event)?;
            self.emit_stored_events()?;
            if should_stop {
                break;
            }
        }

        Ok(())
    }

    pub fn drain_pending(&mut self) -> TrackingEngineResult<()> {
        while let Ok(event) = self.receiver.try_recv() {
            let should_stop = self.handle_event(event)?;
            if should_stop {
                break;
            }
        }

        Ok(())
    }

    pub fn database(&self) -> &dyn Database {
        &*self.database
    }

    pub fn store_branch_event(&mut self, event: BranchEvent) -> TrackingEngineResult<()> {
        self.handle_event(EngineEvent::BranchEvent { event })?;
        Ok(())
    }

    fn handle_event(&mut self, event: EngineEvent) -> TrackingEngineResult<bool> {
        match event {
            EngineEvent::BranchEvent { event } => {
                let row = BranchEventRow::from_event(&event);
                let pair = BorrowedKeyValuePair::new(row.key(), row.value());
                self.database.store(&[pair])?;
                Ok(false)
            }
            EngineEvent::Stop => Ok(true),
        }
    }

    fn emit_stored_events(&self) -> TrackingEngineResult<()> {
        let events = self
            .database
            .get_range(ALL_STORED_EVENTS_START_KEY, ALL_STORED_EVENTS_END_KEY)?;

        for event in events {
            println!("{}\t{}", event.key(), event.value());
        }

        Ok(())
    }

    pub fn stored_branch_events(&self) -> TrackingEngineResult<Vec<BranchEvent>> {
        self.stored_event_rows()?
            .iter()
            .map(parse_branch_event_row)
            .collect::<Result<Vec<_>, _>>()
            .map_err(TrackingEngineError::ParseBranchEventRow)
    }

    pub fn stored_event_rows(&self) -> TrackingEngineResult<Vec<KeyValuePair>> {
        Ok(self
            .database
            .get_range(ALL_STORED_EVENTS_START_KEY, ALL_STORED_EVENTS_END_KEY)?)
    }
}

pub type TrackingEngineResult<T> = Result<T, TrackingEngineError>;

#[derive(Debug)]
pub enum TrackingEngineError {
    BranchEvent(BranchEventError),
    Database(DatabaseError),
    ParseBranchEventRow(ParseBranchEventRowError),
}

impl Display for TrackingEngineError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            TrackingEngineError::BranchEvent(source) => {
                write!(formatter, "tracking engine branch event error: {source}")
            }
            TrackingEngineError::Database(source) => {
                write!(formatter, "tracking engine database error: {source}")
            }
            TrackingEngineError::ParseBranchEventRow(source) => {
                write!(formatter, "tracking engine event row error: {source}")
            }
        }
    }
}

impl Error for TrackingEngineError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            TrackingEngineError::BranchEvent(source) => Some(source),
            TrackingEngineError::Database(source) => Some(source),
            TrackingEngineError::ParseBranchEventRow(source) => Some(source),
        }
    }
}

impl From<DatabaseError> for TrackingEngineError {
    fn from(value: DatabaseError) -> Self {
        Self::Database(value)
    }
}

impl From<BranchEventError> for TrackingEngineError {
    fn from(value: BranchEventError) -> Self {
        Self::BranchEvent(value)
    }
}

#[cfg(test)]
mod tests {
    use super::{EngineEvent, TrackingEngine};
    use crate::database::{InMemoryDatabase, KeyValuePair};
    use crate::event::BranchEvent;
    use chrono::{TimeZone, Utc};

    #[test]
    fn stores_events_received_through_channel() {
        let mut engine = TrackingEngine::new(Box::new(InMemoryDatabase::new()));
        let sender = engine.sender();

        sender
            .send(EngineEvent::BranchEvent {
                event: BranchEvent::start_watching(test_datetime(9), "repo", "main")
                    .expect("event should be valid"),
            })
            .expect("engine event should send");
        sender
            .send(EngineEvent::BranchEvent {
                event: BranchEvent::switch_branch(test_datetime(10), "repo", "main", "feature")
                    .expect("event should be valid"),
            })
            .expect("engine event should send");

        engine.drain_pending().expect("engine should drain events");

        assert_eq!(
            engine
                .database()
                .get_range("2026-06-06", "2026-06-07")
                .expect("stored events should load"),
            vec![
                KeyValuePair::new("2026-06-06T09:00:00+00:00:repo", "start_watching\tmain"),
                KeyValuePair::new(
                    "2026-06-06T10:00:00+00:00:repo",
                    "switch_branch\tmain\tfeature"
                ),
            ]
        );
    }

    #[test]
    fn stops_when_stop_event_is_received() {
        let mut engine = TrackingEngine::new(Box::new(InMemoryDatabase::new()));
        let sender = engine.sender();

        sender
            .send(EngineEvent::Stop)
            .expect("engine event should send");
        sender
            .send(EngineEvent::BranchEvent {
                event: BranchEvent::start_watching(test_datetime(9), "repo", "main")
                    .expect("event should be valid"),
            })
            .expect("engine event should send");

        engine.drain_pending().expect("engine should stop cleanly");

        assert_eq!(
            engine
                .database()
                .get_range("", "zzzz")
                .expect("range should load"),
            Vec::<KeyValuePair>::new()
        );
    }

    fn test_datetime(hour: u32) -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 6, hour, 0, 0)
            .single()
            .expect("test datetime should be valid")
    }
}
