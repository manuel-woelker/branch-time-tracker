use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Event {
    datetime: DateTime<Utc>,
    repository_name: String,
    current_branch: String,
    kind: EventKind,
}

impl Event {
    pub fn new(
        datetime: DateTime<Utc>,
        repository_name: impl Into<String>,
        current_branch: impl Into<String>,
        kind: EventKind,
    ) -> Self {
        Self {
            datetime,
            repository_name: repository_name.into(),
            current_branch: current_branch.into(),
            kind,
        }
    }

    pub fn start_watching(
        datetime: DateTime<Utc>,
        repository_name: impl Into<String>,
        branch_name: impl Into<String>,
    ) -> Self {
        let branch_name = branch_name.into();
        Self::new(
            datetime,
            repository_name,
            branch_name.clone(),
            EventKind::StartWatching { branch_name },
        )
    }

    pub fn switch_branch(
        datetime: DateTime<Utc>,
        repository_name: impl Into<String>,
        previous_branch: impl Into<String>,
        current_branch: impl Into<String>,
    ) -> Self {
        let previous_branch = previous_branch.into();
        let current_branch = current_branch.into();
        Self::new(
            datetime,
            repository_name,
            current_branch.clone(),
            EventKind::SwitchBranch {
                previous_branch,
                current_branch,
            },
        )
    }

    pub fn end_watching(
        datetime: DateTime<Utc>,
        repository_name: impl Into<String>,
        current_branch: impl Into<String>,
    ) -> Self {
        Self::new(
            datetime,
            repository_name,
            current_branch,
            EventKind::EndWatching,
        )
    }

    pub fn datetime(&self) -> DateTime<Utc> {
        self.datetime
    }

    pub fn repository_name(&self) -> &str {
        &self.repository_name
    }

    pub fn current_branch(&self) -> &str {
        &self.current_branch
    }

    pub fn kind(&self) -> &EventKind {
        &self.kind
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum EventKind {
    StartWatching {
        branch_name: String,
    },
    SwitchBranch {
        previous_branch: String,
        current_branch: String,
    },
    EndWatching,
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use super::{Event, EventKind};

    #[test]
    fn creates_start_watching_event() {
        let datetime = Utc
            .with_ymd_and_hms(2026, 6, 6, 9, 0, 0)
            .single()
            .expect("test datetime should be valid");

        let event = Event::start_watching(datetime, "branch-time-tracker", "main");

        assert_eq!(event.datetime(), datetime);
        assert_eq!(event.repository_name(), "branch-time-tracker");
        assert_eq!(event.current_branch(), "main");
        assert_eq!(
            event.kind(),
            &EventKind::StartWatching {
                branch_name: "main".to_owned()
            }
        );
    }

    #[test]
    fn creates_switch_branch_event() {
        let datetime = Utc
            .with_ymd_and_hms(2026, 6, 6, 10, 0, 0)
            .single()
            .expect("test datetime should be valid");

        let event = Event::switch_branch(datetime, "branch-time-tracker", "main", "feature");

        assert_eq!(event.datetime(), datetime);
        assert_eq!(event.repository_name(), "branch-time-tracker");
        assert_eq!(event.current_branch(), "feature");
        assert_eq!(
            event.kind(),
            &EventKind::SwitchBranch {
                previous_branch: "main".to_owned(),
                current_branch: "feature".to_owned()
            }
        );
    }

    #[test]
    fn creates_end_watching_event() {
        let datetime = Utc
            .with_ymd_and_hms(2026, 6, 6, 11, 0, 0)
            .single()
            .expect("test datetime should be valid");

        let event = Event::end_watching(datetime, "branch-time-tracker", "feature");

        assert_eq!(event.datetime(), datetime);
        assert_eq!(event.repository_name(), "branch-time-tracker");
        assert_eq!(event.current_branch(), "feature");
        assert_eq!(event.kind(), &EventKind::EndWatching);
    }
}
