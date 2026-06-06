use std::error::Error;
use std::fmt::{Display, Formatter};

use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::database::{BorrowedKeyValuePair, Database, DatabaseError, DatabaseHandle};
use crate::event::{BranchEvent, EventKind};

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
            self.emit_stored_events()?;
            if should_stop {
                break;
            }
        }

        Ok(())
    }

    pub fn database(&self) -> &dyn Database {
        &*self.database
    }

    fn handle_event(&mut self, event: EngineEvent) -> TrackingEngineResult<bool> {
        match event {
            EngineEvent::BranchEvent { event } => {
                let key = branch_event_key(&event);
                let value = branch_event_value(&event);
                let pair = BorrowedKeyValuePair::new(&key, &value);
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
}

fn branch_event_key(event: &BranchEvent) -> String {
    format!(
        "{}:{}",
        event.datetime().to_rfc3339(),
        event.repository_name()
    )
}

fn branch_event_value(event: &BranchEvent) -> String {
    match event.kind() {
        EventKind::StartWatching { branch_name } => {
            format!("start_watching\t{branch_name}")
        }
        EventKind::SwitchBranch {
            previous_branch,
            current_branch,
        } => {
            format!("switch_branch\t{previous_branch}\t{current_branch}")
        }
        EventKind::EndWatching => {
            format!("end_watching\t{}", event.current_branch())
        }
    }
}

pub type TrackingEngineResult<T> = Result<T, TrackingEngineError>;

#[derive(Debug)]
pub enum TrackingEngineError {
    Database(DatabaseError),
}

impl Display for TrackingEngineError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            TrackingEngineError::Database(source) => {
                write!(formatter, "tracking engine database error: {source}")
            }
        }
    }
}

impl Error for TrackingEngineError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            TrackingEngineError::Database(source) => Some(source),
        }
    }
}

impl From<DatabaseError> for TrackingEngineError {
    fn from(value: DatabaseError) -> Self {
        Self::Database(value)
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
