use std::error::Error;
use std::fmt::{Display, Formatter};

use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::database::{
    BorrowedKeyValuePair, Database, DatabaseError, DatabaseHandle, KeyValuePair,
};

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum EngineEvent {
    Store { pairs: Vec<KeyValuePair> },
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
            if self.handle_event(event)? {
                break;
            }
        }

        Ok(())
    }

    pub fn drain_pending(&mut self) -> TrackingEngineResult<()> {
        while let Ok(event) = self.receiver.try_recv() {
            if self.handle_event(event)? {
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
            EngineEvent::Store { pairs } => {
                let borrowed_pairs = pairs
                    .iter()
                    .map(|pair| BorrowedKeyValuePair::new(pair.key(), pair.value()))
                    .collect::<Vec<_>>();
                self.database.store(&borrowed_pairs)?;
                Ok(false)
            }
            EngineEvent::Stop => Ok(true),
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

    #[test]
    fn stores_events_received_through_channel() {
        let mut engine = TrackingEngine::new(Box::new(InMemoryDatabase::new()));
        let sender = engine.sender();

        sender
            .send(EngineEvent::Store {
                pairs: vec![
                    KeyValuePair::new("2026-06-06T09:00:00Z:repo", "start"),
                    KeyValuePair::new("2026-06-06T10:00:00Z:repo", "switch"),
                ],
            })
            .expect("engine event should send");

        engine.drain_pending().expect("engine should drain events");

        assert_eq!(
            engine
                .database()
                .get_range("2026-06-06", "2026-06-07")
                .expect("stored events should load"),
            vec![
                KeyValuePair::new("2026-06-06T09:00:00Z:repo", "start"),
                KeyValuePair::new("2026-06-06T10:00:00Z:repo", "switch"),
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
            .send(EngineEvent::Store {
                pairs: vec![KeyValuePair::new("after-stop", "ignored")],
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
}
