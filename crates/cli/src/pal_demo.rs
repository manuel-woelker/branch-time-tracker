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

const DEMO_BRANCHES: &[&str] = &["main", "feature/config", "bugfix/watcher", "main"];
const DEMO_WATCH_INTERVAL: Duration = Duration::from_millis(700);

#[derive(Clone)]
pub struct PalDemo {
    inner: Arc<Mutex<PalDemoInner>>,
}

struct PalDemoInner {
    args: Vec<String>,
    branch_index: usize,
    datetime_index: i64,
}

impl PalDemo {
    pub fn new(args: Vec<String>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(PalDemoInner {
                args,
                branch_index: 0,
                datetime_index: 0,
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
        let base_datetime = Utc
            .with_ymd_and_hms(2026, 6, 6, 9, 0, 0)
            .single()
            .expect("demo datetime should be valid");
        let datetime = base_datetime + ChronoDuration::minutes(inner.datetime_index);
        inner.datetime_index += 1;
        datetime
    }

    fn read_file_to_string(&self, path: &Path) -> std::io::Result<String> {
        if path == Path::new("branch-time-tracker.toml") {
            return Ok(DEMO_CONFIG.to_owned());
        }

        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("demo file '{}' does not exist", path.display()),
        ))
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
}
