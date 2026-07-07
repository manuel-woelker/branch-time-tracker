use std::collections::HashMap;
use std::fmt::{Debug, Formatter};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, TimeZone, Utc};

use crate::pal::{
    FileChangeCallback, FileChangeEvent, FileWatcher, Pal, ProcessCommand, ProcessOutput,
};

const DEMO_CONFIG: &str = r#"
[[projects]]
name = "demo-repo"
path = "/demo/repo"
"#;

const DEMO_BRANCHES: &[&str] = &[
    "main",
    "feature/config",
    "bugfix/watcher",
    "main",
    "docs/readme",
    "feature/ui",
    "main",
    "release/demo",
];
const DEMO_WATCH_INTERVAL: Duration = Duration::from_millis(700);

#[derive(Clone)]
pub struct PalDemo {
    inner: Arc<Mutex<PalDemoInner>>,
}

struct PalDemoInner {
    args: Vec<String>,
    branch_index: usize,
    datetime_index: i64,
    last_datetime: DateTime<Utc>,
    pending_event_datetime: Option<DateTime<Utc>>,
    files: HashMap<PathBuf, String>,
}

impl PalDemo {
    pub fn new(args: Vec<String>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(PalDemoInner {
                args,
                branch_index: 0,
                datetime_index: 0,
                last_datetime: demo_datetime(2026, 6, 3, 9, 0),
                pending_event_datetime: None,
                files: HashMap::new(),
            })),
        }
    }
}

impl Debug for PalDemo {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("PalDemo").finish_non_exhaustive()
    }
}

impl Pal for PalDemo {
    fn args(&self) -> Vec<String> {
        self.inner
            .lock()
            .expect("demo PAL lock should not be poisoned")
            .args
            .clone()
    }

    fn current_datetime(&self) -> DateTime<Utc> {
        let mut inner = self
            .inner
            .lock()
            .expect("demo PAL lock should not be poisoned");

        if let Some(datetime) = inner.pending_event_datetime.take() {
            inner.last_datetime = datetime;
            return datetime;
        }

        let datetime = inner.last_datetime + ChronoDuration::minutes(inner.datetime_index);
        inner.datetime_index += 1;
        datetime
    }

    fn read_file_to_string(&self, path: &Path) -> std::io::Result<String> {
        if path == Path::new("branch-time-tracker.toml") {
            return Ok(DEMO_CONFIG.to_owned());
        }

        if let Some(contents) = self
            .inner
            .lock()
            .expect("demo PAL lock should not be poisoned")
            .files
            .get(path)
            .cloned()
        {
            return Ok(contents);
        }

        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("demo file '{}' does not exist", path.display()),
        ))
    }

    fn write_file(&self, path: &Path, contents: &str) -> std::io::Result<()> {
        self.inner
            .lock()
            .expect("demo PAL lock should not be poisoned")
            .files
            .insert(path.to_path_buf(), contents.to_owned());
        Ok(())
    }

    fn write_stdout_line(&self, line: &str) -> std::io::Result<()> {
        println!("{line}");
        Ok(())
    }

    fn write_stderr_line(&self, line: &str) -> std::io::Result<()> {
        eprintln!("{line}");
        Ok(())
    }

    fn execute_process(&self, _command: &ProcessCommand) -> std::io::Result<ProcessOutput> {
        let mut inner = self
            .inner
            .lock()
            .expect("demo PAL lock should not be poisoned");
        let branch = DEMO_BRANCHES
            .get(inner.branch_index)
            .or_else(|| DEMO_BRANCHES.last())
            .expect("demo branches should not be empty");
        inner.pending_event_datetime = Some(demo_event_datetime(inner.branch_index));
        inner.branch_index += 1;

        Ok(ProcessOutput::new(Some(0), format!("{branch}\n"), ""))
    }

    fn watch_files(
        &self,
        paths: &[PathBuf],
        callback: FileChangeCallback,
    ) -> std::io::Result<Box<dyn FileWatcher>> {
        Ok(Box::new(DemoFileWatcher::new(paths.to_vec(), callback)))
    }
}

#[derive(Debug)]
struct DemoFileWatcher {
    stop_requested: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DemoFileWatcher {
    fn new(paths: Vec<PathBuf>, callback: FileChangeCallback) -> Self {
        let stop_requested = Arc::new(AtomicBool::new(false));
        let thread_stop_requested = Arc::clone(&stop_requested);
        let thread = thread::spawn(move || {
            for _ in 1..DEMO_BRANCHES.len() {
                thread::sleep(DEMO_WATCH_INTERVAL);

                if thread_stop_requested.load(Ordering::Relaxed) {
                    break;
                }

                callback(FileChangeEvent::new(paths.clone()));
            }
        });

        Self {
            stop_requested,
            thread: Some(thread),
        }
    }
}

impl Drop for DemoFileWatcher {
    fn drop(&mut self) {
        self.stop_requested.store(true, Ordering::Relaxed);

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl FileWatcher for DemoFileWatcher {}

fn demo_event_datetime(index: usize) -> DateTime<Utc> {
    const EVENT_DATETIMES: &[(i32, u32, u32, u32, u32)] = &[
        (2026, 6, 3, 9, 7),
        (2026, 6, 3, 11, 43),
        (2026, 6, 4, 10, 18),
        (2026, 6, 4, 15, 52),
        (2026, 6, 5, 11, 9),
        (2026, 6, 5, 14, 37),
        (2026, 6, 6, 9, 24),
        (2026, 6, 6, 13, 11),
    ];

    let (year, month, day, hour, minute) = EVENT_DATETIMES
        .get(index)
        .copied()
        .or_else(|| EVENT_DATETIMES.last().copied())
        .expect("demo event datetimes should not be empty");

    demo_datetime(year, month, day, hour, minute)
}

fn demo_datetime(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(year, month, day, hour, minute, 0)
        .single()
        .expect("demo datetime should be valid")
}

#[cfg(test)]
mod tests {
    use crate::pal::Pal;

    use super::PalDemo;

    #[test]
    fn provides_static_config_and_synthetic_branch_outputs() {
        let pal = PalDemo::new(Vec::new());

        assert!(
            pal.read_file_to_string(std::path::Path::new("branch-time-tracker.toml"))
                .expect("demo config should load")
                .contains("demo-repo")
        );
        assert_eq!(
            pal.execute_process(&crate::pal::ProcessCommand::new("git"))
                .expect("demo process should run")
                .stdout(),
            "main\n"
        );
        assert_eq!(
            pal.execute_process(&crate::pal::ProcessCommand::new("git"))
                .expect("demo process should run")
                .stdout(),
            "feature/config\n"
        );
    }

    #[test]
    fn provides_synthetic_event_datetimes_across_four_days() {
        let pal = PalDemo::new(Vec::new());

        pal.execute_process(&crate::pal::ProcessCommand::new("git"))
            .expect("demo process should run");
        assert_eq!(
            pal.current_datetime().to_rfc3339(),
            "2026-06-03T09:07:00+00:00"
        );

        for _ in 0..5 {
            pal.execute_process(&crate::pal::ProcessCommand::new("git"))
                .expect("demo process should run");
            pal.current_datetime();
        }

        pal.execute_process(&crate::pal::ProcessCommand::new("git"))
            .expect("demo process should run");
        assert_eq!(
            pal.current_datetime().to_rfc3339(),
            "2026-06-06T09:24:00+00:00"
        );
    }
}
