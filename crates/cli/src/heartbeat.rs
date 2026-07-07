use std::error::Error;
use std::fmt::{Display, Formatter};
use std::path::Path;

use chrono::{DateTime, Utc};

use crate::pal::Pal;

pub const HEARTBEAT_PATH: &str = ".branch-time-tracker.heartbeat";

pub fn write_heartbeat(pal: &dyn Pal, datetime: DateTime<Utc>) -> std::io::Result<()> {
    pal.write_file(Path::new(HEARTBEAT_PATH), &datetime.to_rfc3339())
}

pub fn read_heartbeat(pal: &dyn Pal) -> ReadHeartbeatResult<Option<DateTime<Utc>>> {
    let value = match pal.read_file_to_string(Path::new(HEARTBEAT_PATH)) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ReadHeartbeatError::Io(error)),
    };
    let datetime = DateTime::parse_from_rfc3339(value.trim())
        .map_err(ReadHeartbeatError::Parse)?
        .with_timezone(&Utc);

    Ok(Some(datetime))
}

pub type ReadHeartbeatResult<T> = Result<T, ReadHeartbeatError>;

#[derive(Debug)]
pub enum ReadHeartbeatError {
    Io(std::io::Error),
    Parse(chrono::ParseError),
}

impl Display for ReadHeartbeatError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadHeartbeatError::Io(source) => {
                write!(formatter, "failed to read heartbeat: {source}")
            }
            ReadHeartbeatError::Parse(source) => {
                write!(formatter, "invalid heartbeat timestamp: {source}")
            }
        }
    }
}

impl Error for ReadHeartbeatError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            ReadHeartbeatError::Io(source) => Some(source),
            ReadHeartbeatError::Parse(source) => Some(source),
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use crate::pal_mock::PalMock;

    use super::{HEARTBEAT_PATH, ReadHeartbeatError, read_heartbeat, write_heartbeat};

    #[test]
    fn writes_and_reads_iso_timestamp() {
        let pal = PalMock::new();
        let datetime = Utc
            .with_ymd_and_hms(2026, 7, 7, 10, 42, 30)
            .single()
            .expect("test datetime should be valid");

        write_heartbeat(&pal, datetime).expect("heartbeat should write");

        assert_eq!(
            pal.file_contents(HEARTBEAT_PATH).as_deref(),
            Some("2026-07-07T10:42:30+00:00")
        );
        assert_eq!(
            read_heartbeat(&pal).expect("heartbeat should parse"),
            Some(datetime)
        );
    }

    #[test]
    fn returns_none_when_heartbeat_does_not_exist() {
        assert_eq!(
            read_heartbeat(&PalMock::new()).expect("missing heartbeat should be allowed"),
            None
        );
    }

    #[test]
    fn rejects_invalid_timestamp() {
        let pal = PalMock::new();
        pal.set_file(HEARTBEAT_PATH, "not-a-timestamp");

        assert!(matches!(
            read_heartbeat(&pal).expect_err("invalid heartbeat should fail"),
            ReadHeartbeatError::Parse(_)
        ));
    }
}
