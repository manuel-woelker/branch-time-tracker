use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};

use crate::pal::{
    FileChangeCallback, FileChangeEvent, FileWatcher, Pal, ProcessCommand, ProcessOutput,
};

const WATCH_POLL_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
pub struct PalReal;

impl PalReal {
    pub fn new() -> Self {
        Self
    }
}

impl Pal for PalReal {
    fn args(&self) -> Vec<String> {
        std::env::args().skip(1).collect()
    }

    fn current_datetime(&self) -> DateTime<Utc> {
        Utc::now()
    }

    fn read_file_to_string(&self, path: &Path) -> std::io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn write_file(&self, path: &Path, contents: &str) -> std::io::Result<()> {
        std::fs::write(path, contents)
    }

    fn write_stdout_line(&self, line: &str) -> std::io::Result<()> {
        println!("{line}");
        Ok(())
    }

    fn write_stderr_line(&self, line: &str) -> std::io::Result<()> {
        eprintln!("{line}");
        Ok(())
    }

    fn execute_process(&self, command: &ProcessCommand) -> std::io::Result<ProcessOutput> {
        let output = Command::new(command.executable())
            .args(command.arguments())
            .output()?;

        Ok(ProcessOutput::new(
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        ))
    }

    fn watch_files(
        &self,
        paths: &[PathBuf],
        callback: FileChangeCallback,
    ) -> std::io::Result<Box<dyn FileWatcher>> {
        Ok(Box::new(PollingFileWatcher::new(paths.to_vec(), callback)))
    }
}

#[derive(Debug)]
struct PollingFileWatcher {
    stop_requested: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl PollingFileWatcher {
    fn new(paths: Vec<PathBuf>, callback: FileChangeCallback) -> Self {
        let stop_requested = Arc::new(AtomicBool::new(false));
        let thread_stop_requested = Arc::clone(&stop_requested);
        let thread = thread::spawn(move || {
            let mut previous_states = paths
                .iter()
                .map(|path| file_state(path))
                .collect::<Vec<_>>();

            while !thread_stop_requested.load(Ordering::Relaxed) {
                thread::park_timeout(WATCH_POLL_INTERVAL);

                if thread_stop_requested.load(Ordering::Relaxed) {
                    break;
                }

                let mut changed_files = Vec::new();

                for (index, path) in paths.iter().enumerate() {
                    let current_state = file_state(path);
                    if current_state != previous_states[index] {
                        previous_states[index] = current_state;
                        changed_files.push(path.clone());
                    }
                }

                if !changed_files.is_empty() {
                    callback(FileChangeEvent::new(changed_files));
                }
            }
        });

        Self {
            stop_requested,
            thread: Some(thread),
        }
    }
}

impl Drop for PollingFileWatcher {
    fn drop(&mut self) {
        self.stop_requested.store(true, Ordering::Relaxed);

        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

impl FileWatcher for PollingFileWatcher {}

#[derive(Debug, Clone, Eq, PartialEq)]
struct FileState {
    modified_at: Option<SystemTime>,
    length: Option<u64>,
}

fn file_state(path: &Path) -> FileState {
    match std::fs::metadata(path) {
        Ok(metadata) => FileState {
            modified_at: metadata.modified().ok(),
            length: Some(metadata.len()),
        },
        Err(_) => FileState {
            modified_at: None,
            length: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use crate::pal::Pal;

    use super::PalReal;

    #[test]
    fn write_file_truncates_existing_contents() {
        let path = std::env::temp_dir().join(format!(
            "branch-time-tracker-pal-write-test-{}",
            std::process::id()
        ));
        let pal = PalReal::new();

        pal.write_file(&path, "2026-07-07T10:42:30+00:00")
            .expect("initial contents should write");
        pal.write_file(&path, "short")
            .expect("replacement contents should write");

        assert_eq!(
            std::fs::read_to_string(&path).expect("contents should read"),
            "short"
        );
        let _ = std::fs::remove_file(path);
    }
}
