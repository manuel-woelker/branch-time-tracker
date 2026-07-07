use std::collections::HashMap;
use std::fmt::{Debug, Formatter};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::SystemTime;

use chrono::{DateTime, Utc};

use crate::pal::{
    FileChangeCallback, FileChangeEvent, FileWatcher, Pal, ProcessCommand, ProcessOutput,
};

#[derive(Clone, Default)]
pub struct PalMock {
    inner: Arc<RwLock<PalMockInner>>,
}

struct PalMockInner {
    args: Vec<String>,
    files: HashMap<PathBuf, String>,
    process_outputs: HashMap<ProcessCommand, ProcessOutput>,
    file_watchers: Vec<MockFileWatcherRegistration>,
    stdout: String,
    stderr: String,
    current_datetime: DateTime<Utc>,
}

impl Default for PalMockInner {
    fn default() -> Self {
        Self {
            args: Vec::new(),
            files: HashMap::new(),
            process_outputs: HashMap::new(),
            file_watchers: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
            current_datetime: DateTime::<Utc>::from(SystemTime::UNIX_EPOCH),
        }
    }
}

struct MockFileWatcherRegistration {
    paths: Vec<PathBuf>,
    callback: FileChangeCallback,
    active: Arc<AtomicBool>,
}

impl Debug for PalMock {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("PalMock").finish_non_exhaustive()
    }
}

impl PalMock {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_file(&self, path: impl Into<PathBuf>, content: impl Into<String>) {
        self.inner
            .write()
            .expect("mock PAL lock should not be poisoned")
            .files
            .insert(path.into(), content.into());
    }

    pub fn file_contents(&self, path: impl AsRef<Path>) -> Option<String> {
        self.inner
            .read()
            .expect("mock PAL lock should not be poisoned")
            .files
            .get(path.as_ref())
            .cloned()
    }

    pub fn set_args(&self, args: impl IntoIterator<Item = impl Into<String>>) {
        self.inner
            .write()
            .expect("mock PAL lock should not be poisoned")
            .args = args.into_iter().map(Into::into).collect();
    }

    pub fn set_current_datetime(&self, current_datetime: DateTime<Utc>) {
        self.inner
            .write()
            .expect("mock PAL lock should not be poisoned")
            .current_datetime = current_datetime;
    }

    pub fn set_process_output(&self, command: ProcessCommand, output: ProcessOutput) {
        self.inner
            .write()
            .expect("mock PAL lock should not be poisoned")
            .process_outputs
            .insert(command, output);
    }

    pub fn trigger_file_change(&self, path: impl Into<PathBuf>) {
        let path = path.into();
        let callbacks = self
            .inner
            .read()
            .expect("mock PAL lock should not be poisoned")
            .file_watchers
            .iter()
            .filter(|watcher| watcher.active.load(Ordering::Relaxed))
            .filter(|watcher| watcher.paths.contains(&path))
            .map(|watcher| Arc::clone(&watcher.callback))
            .collect::<Vec<_>>();

        for callback in callbacks {
            callback(FileChangeEvent::new(vec![path.clone()]));
        }
    }

    pub fn take_stdout(&self) -> String {
        std::mem::take(
            &mut self
                .inner
                .write()
                .expect("mock PAL lock should not be poisoned")
                .stdout,
        )
    }

    pub fn take_stderr(&self) -> String {
        std::mem::take(
            &mut self
                .inner
                .write()
                .expect("mock PAL lock should not be poisoned")
                .stderr,
        )
    }
}

impl Pal for PalMock {
    fn args(&self) -> Vec<String> {
        self.inner
            .read()
            .expect("mock PAL lock should not be poisoned")
            .args
            .clone()
    }

    fn current_datetime(&self) -> DateTime<Utc> {
        self.inner
            .read()
            .expect("mock PAL lock should not be poisoned")
            .current_datetime
    }

    fn read_file_to_string(&self, path: &Path) -> std::io::Result<String> {
        self.inner
            .read()
            .expect("mock PAL lock should not be poisoned")
            .files
            .get(path)
            .cloned()
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("file '{}' does not exist", path.display()),
                )
            })
    }

    fn write_file(&self, path: &Path, contents: &str) -> std::io::Result<()> {
        self.inner
            .write()
            .expect("mock PAL lock should not be poisoned")
            .files
            .insert(path.to_path_buf(), contents.to_owned());
        Ok(())
    }

    fn write_stdout_line(&self, line: &str) -> std::io::Result<()> {
        let mut inner = self
            .inner
            .write()
            .expect("mock PAL lock should not be poisoned");
        inner.stdout.push_str(line);
        inner.stdout.push('\n');
        Ok(())
    }

    fn write_stderr_line(&self, line: &str) -> std::io::Result<()> {
        let mut inner = self
            .inner
            .write()
            .expect("mock PAL lock should not be poisoned");
        inner.stderr.push_str(line);
        inner.stderr.push('\n');
        Ok(())
    }

    fn watch_files(
        &self,
        paths: &[PathBuf],
        callback: FileChangeCallback,
    ) -> std::io::Result<Box<dyn FileWatcher>> {
        let active = Arc::new(AtomicBool::new(true));
        self.inner
            .write()
            .expect("mock PAL lock should not be poisoned")
            .file_watchers
            .push(MockFileWatcherRegistration {
                paths: paths.to_vec(),
                callback,
                active: Arc::clone(&active),
            });

        Ok(Box::new(MockFileWatcher { active }))
    }

    fn execute_process(&self, command: &ProcessCommand) -> std::io::Result<ProcessOutput> {
        self.inner
            .read()
            .expect("mock PAL lock should not be poisoned")
            .process_outputs
            .get(command)
            .cloned()
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("process output for '{command:?}' does not exist"),
                )
            })
    }
}

#[derive(Debug)]
struct MockFileWatcher {
    active: Arc<AtomicBool>,
}

impl Drop for MockFileWatcher {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Relaxed);
    }
}

impl FileWatcher for MockFileWatcher {}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use chrono::{TimeZone, Utc};

    use crate::pal::Pal;

    use super::PalMock;

    #[test]
    fn triggers_watched_file_changes() {
        let pal = PalMock::new();
        let changed_files = Arc::new(Mutex::new(Vec::new()));
        let callback_changed_files = Arc::clone(&changed_files);

        let _watcher = pal
            .watch_files(
                &[PathBuf::from("/repo/.git/HEAD")],
                Arc::new(move |event| {
                    callback_changed_files
                        .lock()
                        .expect("changed files lock should not be poisoned")
                        .extend_from_slice(event.changed_files());
                }),
            )
            .expect("watch should start");

        pal.trigger_file_change("/repo/.git/HEAD");
        pal.trigger_file_change("/repo/.git/refs/heads/main");

        assert_eq!(
            *changed_files
                .lock()
                .expect("changed files lock should not be poisoned"),
            vec![PathBuf::from("/repo/.git/HEAD")]
        );
    }

    #[test]
    fn dropping_watcher_stops_mock_file_change_events() {
        let pal = PalMock::new();
        let changed_files = Arc::new(Mutex::new(Vec::new()));
        let callback_changed_files = Arc::clone(&changed_files);

        let watcher = pal
            .watch_files(
                &[PathBuf::from("/repo/.git/HEAD")],
                Arc::new(move |event| {
                    callback_changed_files
                        .lock()
                        .expect("changed files lock should not be poisoned")
                        .extend_from_slice(event.changed_files());
                }),
            )
            .expect("watch should start");

        drop(watcher);
        pal.trigger_file_change("/repo/.git/HEAD");

        assert!(
            changed_files
                .lock()
                .expect("changed files lock should not be poisoned")
                .is_empty()
        );
    }

    #[test]
    fn returns_configured_current_datetime() {
        let pal = PalMock::new();
        let current_datetime = Utc
            .with_ymd_and_hms(2026, 6, 6, 14, 30, 0)
            .single()
            .expect("test datetime should be valid");
        pal.set_current_datetime(current_datetime);

        assert_eq!(pal.current_datetime(), current_datetime);
    }
}
