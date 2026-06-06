use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct BranchEvent {
    datetime: DateTime<Utc>,
    repository_name: String,
    current_branch: String,
    kind: EventKind,
}

impl BranchEvent {
    pub fn new(
        datetime: DateTime<Utc>,
        repository_name: impl Into<String>,
        current_branch: impl Into<String>,
        kind: EventKind,
    ) -> BranchEventResult<Self> {
        let repository_name = repository_name.into();
        let current_branch = current_branch.into();
        validate_no_tabs("repository name", &repository_name)?;
        validate_no_tabs("current branch", &current_branch)?;
        validate_event_kind(&kind)?;

        Ok(Self {
            datetime,
            repository_name,
            current_branch,
            kind,
        })
    }

    pub fn start_watching(
        datetime: DateTime<Utc>,
        repository_name: impl Into<String>,
        branch_name: impl Into<String>,
    ) -> BranchEventResult<Self> {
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
    ) -> BranchEventResult<Self> {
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
    ) -> BranchEventResult<Self> {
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

pub type BranchEventResult<T> = Result<T, BranchEventError>;

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum BranchEventError {
    TabCharacter { field_name: &'static str },
}

impl std::fmt::Display for BranchEventError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BranchEventError::TabCharacter { field_name } => {
                write!(formatter, "{field_name} must not contain tab characters")
            }
        }
    }
}

impl std::error::Error for BranchEventError {}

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

fn validate_event_kind(kind: &EventKind) -> BranchEventResult<()> {
    match kind {
        EventKind::StartWatching { branch_name } => {
            validate_no_tabs("branch name", branch_name)?;
        }
        EventKind::SwitchBranch {
            previous_branch,
            current_branch,
        } => {
            validate_no_tabs("previous branch", previous_branch)?;
            validate_no_tabs("current branch", current_branch)?;
        }
        EventKind::EndWatching => {}
    }

    Ok(())
}

fn validate_no_tabs(field_name: &'static str, value: &str) -> BranchEventResult<()> {
    if value.contains('\t') {
        return Err(BranchEventError::TabCharacter { field_name });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use super::{BranchEvent, BranchEventError, EventKind};

    #[test]
    fn creates_start_watching_event() {
        let datetime = Utc
            .with_ymd_and_hms(2026, 6, 6, 9, 0, 0)
            .single()
            .expect("test datetime should be valid");

        let event = BranchEvent::start_watching(datetime, "branch-time-tracker", "main")
            .expect("event should be valid");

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

        let event = BranchEvent::switch_branch(datetime, "branch-time-tracker", "main", "feature")
            .expect("event should be valid");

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

        let event = BranchEvent::end_watching(datetime, "branch-time-tracker", "feature")
            .expect("event should be valid");

        assert_eq!(event.datetime(), datetime);
        assert_eq!(event.repository_name(), "branch-time-tracker");
        assert_eq!(event.current_branch(), "feature");
        assert_eq!(event.kind(), &EventKind::EndWatching);
    }

    #[test]
    fn rejects_tab_characters_in_branch_names() {
        let error = BranchEvent::start_watching(datetime(), "branch-time-tracker", "feat\tbad")
            .expect_err("branch name with tab should fail");

        assert_eq!(
            error,
            BranchEventError::TabCharacter {
                field_name: "current branch"
            }
        );

        let error =
            BranchEvent::switch_branch(datetime(), "branch-time-tracker", "main\tbad", "feature")
                .expect_err("previous branch with tab should fail");

        assert_eq!(
            error,
            BranchEventError::TabCharacter {
                field_name: "previous branch"
            }
        );
    }

    fn datetime() -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 6, 9, 0, 0)
            .single()
            .expect("test datetime should be valid")
    }
}
