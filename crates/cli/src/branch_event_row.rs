use std::error::Error;
use std::fmt::{Display, Formatter};

use chrono::{DateTime, Utc};

use crate::database::KeyValuePair;
use crate::event::{BranchEvent, BranchEventError};

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct BranchEventRow {
    key: String,
    value: String,
}

impl BranchEventRow {
    pub fn from_event(event: &BranchEvent) -> Self {
        Self {
            key: branch_event_key(event),
            value: emit_branch_event_value(event),
        }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

pub fn parse_branch_event_row(row: &KeyValuePair) -> ParseBranchEventRowResult<BranchEvent> {
    let (datetime, repository_name) = parse_branch_event_key(row.key())?;
    parse_branch_event_value(datetime, repository_name, row.value())
}

pub fn branch_event_key(event: &BranchEvent) -> String {
    format!(
        "{}:{}",
        event.datetime().to_rfc3339(),
        event.repository_name()
    )
}

pub fn emit_branch_event_value(event: &BranchEvent) -> String {
    match event.kind() {
        crate::event::EventKind::StartWatching { branch_name } => {
            format!("start_watching\t{branch_name}")
        }
        crate::event::EventKind::SwitchBranch {
            previous_branch,
            current_branch,
        } => {
            format!("switch_branch\t{previous_branch}\t{current_branch}")
        }
        crate::event::EventKind::EndWatching => {
            format!("end_watching\t{}", event.current_branch())
        }
    }
}

fn parse_branch_event_key(key: &str) -> ParseBranchEventRowResult<(DateTime<Utc>, &str)> {
    for (index, _) in key.match_indices(':') {
        let datetime = &key[..index];
        let repository_name = &key[index + 1..];

        if repository_name.is_empty() {
            continue;
        }

        if let Ok(datetime) = DateTime::parse_from_rfc3339(datetime) {
            return Ok((datetime.with_timezone(&Utc), repository_name));
        }
    }

    Err(ParseBranchEventRowError::Key {
        key: key.to_owned(),
    })
}

fn parse_branch_event_value(
    datetime: DateTime<Utc>,
    repository_name: &str,
    value: &str,
) -> ParseBranchEventRowResult<BranchEvent> {
    let parts = value.split('\t').collect::<Vec<_>>();

    match parts.as_slice() {
        ["start_watching", branch_name] => {
            BranchEvent::start_watching(datetime, repository_name, *branch_name)
                .map_err(ParseBranchEventRowError::BranchEvent)
        }
        ["switch_branch", previous_branch, current_branch] => {
            BranchEvent::switch_branch(datetime, repository_name, *previous_branch, *current_branch)
                .map_err(ParseBranchEventRowError::BranchEvent)
        }
        ["end_watching", branch_name] => {
            BranchEvent::end_watching(datetime, repository_name, *branch_name)
                .map_err(ParseBranchEventRowError::BranchEvent)
        }
        _ => Err(ParseBranchEventRowError::Value {
            value: value.to_owned(),
        }),
    }
}

pub type ParseBranchEventRowResult<T> = Result<T, ParseBranchEventRowError>;

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ParseBranchEventRowError {
    Key { key: String },
    Value { value: String },
    BranchEvent(BranchEventError),
}

impl Display for ParseBranchEventRowError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseBranchEventRowError::Key { key } => {
                write!(formatter, "invalid branch event database key '{key}'")
            }
            ParseBranchEventRowError::Value { value } => {
                write!(formatter, "invalid branch event database value '{value}'")
            }
            ParseBranchEventRowError::BranchEvent(source) => {
                write!(formatter, "invalid branch event row: {source}")
            }
        }
    }
}

impl Error for ParseBranchEventRowError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            ParseBranchEventRowError::BranchEvent(source) => Some(source),
            ParseBranchEventRowError::Key { .. } | ParseBranchEventRowError::Value { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use crate::database::KeyValuePair;
    use crate::event::{BranchEvent, EventKind};

    use super::{BranchEventRow, ParseBranchEventRowError, parse_branch_event_row};

    #[test]
    fn emits_and_parses_start_watching_events() {
        let event = BranchEvent::start_watching(datetime(9), "repo", "main")
            .expect("event should be valid");

        let row = BranchEventRow::from_event(&event);
        let parsed = parse_branch_event_row(&KeyValuePair::new(row.key(), row.value()))
            .expect("row should parse");

        assert_eq!(row.value(), "start_watching\tmain");
        assert_eq!(parsed, event);
    }

    #[test]
    fn emits_and_parses_switch_branch_events() {
        let event = BranchEvent::switch_branch(datetime(10), "repo", "main", "feature")
            .expect("event should be valid");

        let row = BranchEventRow::from_event(&event);
        let parsed = parse_branch_event_row(&KeyValuePair::new(row.key(), row.value()))
            .expect("row should parse");

        assert_eq!(row.value(), "switch_branch\tmain\tfeature");
        assert_eq!(parsed, event);
    }

    #[test]
    fn emits_and_parses_end_watching_events() {
        let event = BranchEvent::end_watching(datetime(11), "repo", "feature")
            .expect("event should be valid");

        let row = BranchEventRow::from_event(&event);
        let parsed = parse_branch_event_row(&KeyValuePair::new(row.key(), row.value()))
            .expect("row should parse");

        assert_eq!(row.value(), "end_watching\tfeature");
        assert_eq!(parsed, event);
    }

    #[test]
    fn rejects_malformed_rows() {
        assert_eq!(
            parse_branch_event_row(&KeyValuePair::new("not-a-key", "start_watching\tmain"))
                .expect_err("bad key should fail"),
            ParseBranchEventRowError::Key {
                key: "not-a-key".to_owned()
            }
        );

        assert_eq!(
            parse_branch_event_row(&KeyValuePair::new(
                "2026-06-06T09:00:00+00:00:repo",
                "switch_branch\tmain"
            ))
            .expect_err("bad value should fail"),
            ParseBranchEventRowError::Value {
                value: "switch_branch\tmain".to_owned()
            }
        );
    }

    #[test]
    fn parses_value_kind_into_current_branch() {
        let parsed = parse_branch_event_row(&KeyValuePair::new(
            "2026-06-06T10:00:00+00:00:repo",
            "switch_branch\tmain\tfeature",
        ))
        .expect("row should parse");

        assert_eq!(parsed.current_branch(), "feature");
        assert_eq!(
            parsed.kind(),
            &EventKind::SwitchBranch {
                previous_branch: "main".to_owned(),
                current_branch: "feature".to_owned()
            }
        );
    }

    fn datetime(hour: u32) -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 6, hour, 0, 0)
            .single()
            .expect("test datetime should be valid")
    }
}
