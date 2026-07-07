use std::fmt::Debug;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use chrono::{DateTime, Utc};

pub trait Pal: Debug + Send + Sync + 'static {
    fn args(&self) -> Vec<String>;

    fn current_datetime(&self) -> DateTime<Utc>;

    fn read_file_to_string(&self, path: &Path) -> std::io::Result<String>;

    fn write_file(&self, path: &Path, contents: &str) -> std::io::Result<()>;

    fn write_stdout_line(&self, line: &str) -> std::io::Result<()>;

    fn write_stderr_line(&self, line: &str) -> std::io::Result<()>;

    fn execute_process(&self, command: &ProcessCommand) -> std::io::Result<ProcessOutput>;

    fn watch_files(
        &self,
        paths: &[PathBuf],
        callback: FileChangeCallback,
    ) -> std::io::Result<Box<dyn FileWatcher>>;
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct FileChangeEvent {
    changed_files: Vec<PathBuf>,
}

impl FileChangeEvent {
    pub fn new(changed_files: Vec<PathBuf>) -> Self {
        Self { changed_files }
    }

    pub fn changed_files(&self) -> &[PathBuf] {
        &self.changed_files
    }
}

pub type FileChangeCallback = Arc<dyn Fn(FileChangeEvent) + Send + Sync + 'static>;

pub trait FileWatcher: Debug + Send {}

#[derive(Debug, Clone, Eq, Hash, PartialEq)]
pub struct ProcessCommand {
    executable: String,
    arguments: Vec<String>,
}

impl ProcessCommand {
    pub fn new(executable: impl Into<String>) -> Self {
        Self {
            executable: executable.into(),
            arguments: Vec::new(),
        }
    }

    pub fn with_argument(mut self, argument: impl Into<String>) -> Self {
        self.arguments.push(argument.into());
        self
    }

    pub fn executable(&self) -> &str {
        &self.executable
    }

    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ProcessOutput {
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl ProcessOutput {
    pub fn new(
        exit_code: Option<i32>,
        stdout: impl Into<String>,
        stderr: impl Into<String>,
    ) -> Self {
        Self {
            exit_code,
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    pub fn stdout(&self) -> &str {
        &self.stdout
    }

    pub fn stderr(&self) -> &str {
        &self.stderr
    }

    pub fn is_success(&self) -> bool {
        self.exit_code == Some(0)
    }
}

#[derive(Debug, Clone)]
pub struct PalHandle(Arc<dyn Pal>);

impl PalHandle {
    pub fn new(pal: impl Pal) -> Self {
        Self(Arc::new(pal))
    }
}

impl From<&PalHandle> for PalHandle {
    fn from(value: &PalHandle) -> Self {
        value.clone()
    }
}

impl std::ops::Deref for PalHandle {
    type Target = dyn Pal;

    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}
