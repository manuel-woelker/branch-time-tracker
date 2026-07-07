use crate::event::{BranchEvent, EventKind};

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ActiveBranch {
    repository_name: String,
    branch_name: String,
}

impl ActiveBranch {
    pub fn new(repository_name: impl Into<String>, branch_name: impl Into<String>) -> Self {
        Self {
            repository_name: repository_name.into(),
            branch_name: branch_name.into(),
        }
    }

    pub fn repository_name(&self) -> &str {
        &self.repository_name
    }

    pub fn branch_name(&self) -> &str {
        &self.branch_name
    }
}

pub fn active_branches(events: &[BranchEvent]) -> Vec<ActiveBranch> {
    let mut events = events.to_vec();
    events.sort_by_key(BranchEvent::datetime);
    let mut active_branches = Vec::<ActiveBranch>::new();

    for event in events {
        match event.kind() {
            EventKind::StartWatching { branch_name } => {
                set_active_branch(&mut active_branches, event.repository_name(), branch_name)
            }
            EventKind::SwitchBranch { current_branch, .. } => set_active_branch(
                &mut active_branches,
                event.repository_name(),
                current_branch,
            ),
            EventKind::EndWatching => {
                active_branches.retain(|active_branch| {
                    active_branch.repository_name != event.repository_name()
                });
            }
        }
    }

    active_branches
}

fn set_active_branch(
    active_branches: &mut Vec<ActiveBranch>,
    repository_name: &str,
    branch_name: &str,
) {
    if let Some(active_branch) = active_branches
        .iter_mut()
        .find(|active_branch| active_branch.repository_name == repository_name)
    {
        active_branch.branch_name = branch_name.to_owned();
        return;
    }

    active_branches.push(ActiveBranch::new(repository_name, branch_name));
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use crate::event::BranchEvent;

    use super::{ActiveBranch, active_branches};

    #[test]
    fn reconstructs_active_branches_from_events() {
        let events = [
            BranchEvent::start_watching(datetime(9), "repo", "main")
                .expect("event should be valid"),
            BranchEvent::start_watching(datetime(10), "other", "docs")
                .expect("event should be valid"),
            BranchEvent::switch_branch(datetime(11), "repo", "main", "feature")
                .expect("event should be valid"),
        ];

        assert_eq!(
            active_branches(&events),
            vec![
                ActiveBranch::new("repo", "feature"),
                ActiveBranch::new("other", "docs"),
            ]
        );
    }

    #[test]
    fn removes_branches_after_end_watching() {
        let events = [
            BranchEvent::start_watching(datetime(9), "repo", "main")
                .expect("event should be valid"),
            BranchEvent::end_watching(datetime(10), "repo", "main").expect("event should be valid"),
        ];

        assert_eq!(active_branches(&events), Vec::new());
    }

    fn datetime(hour: u32) -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 6, hour, 0, 0)
            .single()
            .expect("test datetime should be valid")
    }
}
