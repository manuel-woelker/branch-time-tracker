use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};

use crate::event::{BranchEvent, EventKind};

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct BranchInterval {
    repository_name: String,
    branch_name: String,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct BranchDurationSummary {
    repository_name: String,
    branch_name: String,
    duration: Duration,
}

impl BranchDurationSummary {
    pub fn repository_name(&self) -> &str {
        &self.repository_name
    }

    pub fn branch_name(&self) -> &str {
        &self.branch_name
    }

    pub fn duration(&self) -> Duration {
        self.duration
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DailyBranchSummary {
    date: NaiveDate,
    first_event_at: Option<DateTime<Utc>>,
    branches: Vec<BranchDurationSummary>,
}

impl DailyBranchSummary {
    pub fn date(&self) -> NaiveDate {
        self.date
    }

    pub fn branches(&self) -> &[BranchDurationSummary] {
        &self.branches
    }

    pub fn first_event_at(&self) -> Option<DateTime<Utc>> {
        self.first_event_at
    }

    pub fn total_duration(&self) -> Duration {
        self.branches
            .iter()
            .map(BranchDurationSummary::duration)
            .sum()
    }
}

pub fn summarize_events(events: &[BranchEvent], now: DateTime<Utc>) -> Vec<DailyBranchSummary> {
    let intervals = branch_intervals(events, now);
    let mut summaries = summarize_intervals(&intervals);
    let first_event_by_date = first_event_by_date(events);

    for summary in &mut summaries {
        summary.first_event_at = first_event_by_date.get(&summary.date).copied();
    }

    summaries
}

pub fn branch_intervals(events: &[BranchEvent], now: DateTime<Utc>) -> Vec<BranchInterval> {
    let mut events = events.to_vec();
    events.sort_by_key(BranchEvent::datetime);

    let mut active_branches = HashMap::<String, ActiveBranch>::new();
    let mut intervals = Vec::new();

    for event in events {
        match event.kind() {
            EventKind::StartWatching { branch_name } => {
                active_branches.insert(
                    event.repository_name().to_owned(),
                    ActiveBranch {
                        branch_name: branch_name.clone(),
                        started_at: event.datetime(),
                    },
                );
            }
            EventKind::SwitchBranch { current_branch, .. } => {
                if let Some(active_branch) = active_branches.remove(event.repository_name()) {
                    push_interval(
                        &mut intervals,
                        event.repository_name(),
                        active_branch.branch_name,
                        active_branch.started_at,
                        event.datetime(),
                    );
                }

                active_branches.insert(
                    event.repository_name().to_owned(),
                    ActiveBranch {
                        branch_name: current_branch.clone(),
                        started_at: event.datetime(),
                    },
                );
            }
            EventKind::EndWatching => {
                if let Some(active_branch) = active_branches.remove(event.repository_name()) {
                    push_interval(
                        &mut intervals,
                        event.repository_name(),
                        active_branch.branch_name,
                        active_branch.started_at,
                        event.datetime(),
                    );
                }
            }
        }
    }

    for (repository_name, active_branch) in active_branches {
        push_interval(
            &mut intervals,
            &repository_name,
            active_branch.branch_name,
            active_branch.started_at,
            now,
        );
    }

    intervals
}

fn summarize_intervals(intervals: &[BranchInterval]) -> Vec<DailyBranchSummary> {
    let mut durations = BTreeMap::<(NaiveDate, String, String), Duration>::new();

    for interval in intervals {
        for (date, duration) in split_interval_by_utc_day(interval.started_at, interval.ended_at) {
            durations
                .entry((
                    date,
                    interval.repository_name.clone(),
                    interval.branch_name.clone(),
                ))
                .and_modify(|existing_duration| *existing_duration += duration)
                .or_insert(duration);
        }
    }

    let mut summaries = BTreeMap::<NaiveDate, Vec<BranchDurationSummary>>::new();

    for ((date, repository_name, branch_name), duration) in durations {
        summaries
            .entry(date)
            .or_default()
            .push(BranchDurationSummary {
                repository_name,
                branch_name,
                duration,
            });
    }

    summaries
        .into_iter()
        .map(|(date, branches)| DailyBranchSummary {
            date,
            first_event_at: None,
            branches,
        })
        .collect()
}

fn first_event_by_date(events: &[BranchEvent]) -> BTreeMap<NaiveDate, DateTime<Utc>> {
    let mut first_events = BTreeMap::new();

    for event in events {
        first_events
            .entry(event.datetime().date_naive())
            .and_modify(|existing_datetime| {
                if event.datetime() < *existing_datetime {
                    *existing_datetime = event.datetime();
                }
            })
            .or_insert_with(|| event.datetime());
    }

    first_events
}

fn split_interval_by_utc_day(
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
) -> Vec<(NaiveDate, Duration)> {
    if ended_at <= started_at {
        return Vec::new();
    }

    let mut cursor = started_at;
    let mut parts = Vec::new();

    while cursor < ended_at {
        let next_midnight = DateTime::<Utc>::from_naive_utc_and_offset(
            cursor
                .date_naive()
                .succ_opt()
                .expect("next day should be representable")
                .and_time(NaiveTime::MIN),
            Utc,
        );
        let part_end = ended_at.min(next_midnight);
        parts.push((cursor.date_naive(), part_end - cursor));
        cursor = part_end;
    }

    parts
}

fn push_interval(
    intervals: &mut Vec<BranchInterval>,
    repository_name: &str,
    branch_name: String,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
) {
    if ended_at <= started_at {
        return;
    }

    intervals.push(BranchInterval {
        repository_name: repository_name.to_owned(),
        branch_name,
        started_at,
        ended_at,
    });
}

#[derive(Debug, Clone)]
struct ActiveBranch {
    branch_name: String,
    started_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, TimeZone, Utc};

    use crate::event::BranchEvent;

    use super::{branch_intervals, summarize_events};

    #[test]
    fn summarizes_single_day_branch_totals() {
        let summaries = summarize_events(
            &[
                BranchEvent::start_watching(datetime(6, 9, 0), "repo", "main")
                    .expect("event should be valid"),
                BranchEvent::end_watching(datetime(6, 11, 30), "repo", "main")
                    .expect("event should be valid"),
            ],
            datetime(6, 12, 0),
        );

        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].date(), date(6));
        assert_eq!(summaries[0].first_event_at(), Some(datetime(6, 9, 0)));
        assert_eq!(summaries[0].branches()[0].repository_name(), "repo");
        assert_eq!(summaries[0].branches()[0].branch_name(), "main");
        assert_eq!(
            summaries[0].branches()[0].duration(),
            Duration::minutes(150)
        );
    }

    #[test]
    fn summarizes_branch_switches() {
        let summaries = summarize_events(
            &[
                BranchEvent::start_watching(datetime(6, 9, 0), "repo", "main")
                    .expect("event should be valid"),
                BranchEvent::switch_branch(datetime(6, 10, 0), "repo", "main", "feature")
                    .expect("event should be valid"),
                BranchEvent::end_watching(datetime(6, 10, 45), "repo", "feature")
                    .expect("event should be valid"),
            ],
            datetime(6, 12, 0),
        );

        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].branches().len(), 2);
        assert_eq!(summaries[0].branches()[0].branch_name(), "feature");
        assert_eq!(summaries[0].branches()[0].duration(), Duration::minutes(45));
        assert_eq!(summaries[0].branches()[1].branch_name(), "main");
        assert_eq!(summaries[0].branches()[1].duration(), Duration::minutes(60));
    }

    #[test]
    fn splits_intervals_across_utc_day_boundaries() {
        let summaries = summarize_events(
            &[
                BranchEvent::start_watching(datetime(6, 23, 30), "repo", "main")
                    .expect("event should be valid"),
                BranchEvent::end_watching(datetime(7, 0, 30), "repo", "main")
                    .expect("event should be valid"),
            ],
            datetime(7, 1, 0),
        );

        assert_eq!(summaries.len(), 2);
        assert_eq!(summaries[0].date(), date(6));
        assert_eq!(summaries[0].branches()[0].duration(), Duration::minutes(30));
        assert_eq!(summaries[1].date(), date(7));
        assert_eq!(summaries[1].branches()[0].duration(), Duration::minutes(30));
    }

    #[test]
    fn uses_current_datetime_for_open_intervals() {
        let summaries = summarize_events(
            &[
                BranchEvent::start_watching(datetime(6, 9, 0), "repo", "main")
                    .expect("event should be valid"),
            ],
            datetime(6, 9, 15),
        );

        assert_eq!(summaries[0].branches()[0].duration(), Duration::minutes(15));
    }

    #[test]
    fn records_first_event_time_for_each_day() {
        let summaries = summarize_events(
            &[
                BranchEvent::start_watching(datetime(6, 10, 30), "repo", "main")
                    .expect("event should be valid"),
                BranchEvent::switch_branch(datetime(6, 9, 15), "repo", "main", "feature")
                    .expect("event should be valid"),
                BranchEvent::switch_branch(datetime(7, 8, 45), "repo", "feature", "main")
                    .expect("event should be valid"),
            ],
            datetime(7, 9, 0),
        );

        assert_eq!(summaries[0].first_event_at(), Some(datetime(6, 9, 15)));
        assert_eq!(summaries[1].first_event_at(), Some(datetime(7, 8, 45)));
    }

    #[test]
    fn exposes_derived_intervals() {
        let intervals = branch_intervals(
            &[
                BranchEvent::start_watching(datetime(6, 9, 0), "repo", "main")
                    .expect("event should be valid"),
                BranchEvent::switch_branch(datetime(6, 10, 0), "repo", "main", "feature")
                    .expect("event should be valid"),
            ],
            datetime(6, 10, 30),
        );

        assert_eq!(intervals.len(), 2);
        assert_eq!(intervals[0].repository_name, "repo");
        assert_eq!(intervals[0].branch_name, "main");
        assert_eq!(intervals[0].started_at, datetime(6, 9, 0));
        assert_eq!(intervals[0].ended_at, datetime(6, 10, 0));
    }

    fn datetime(day: u32, hour: u32, minute: u32) -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, day, hour, minute, 0)
            .single()
            .expect("test datetime should be valid")
    }

    fn date(day: u32) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(2026, 6, day).expect("test date should be valid")
    }
}
