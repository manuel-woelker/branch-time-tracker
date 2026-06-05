use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::pal::{Pal, ProcessCommand, ProcessOutput};

#[derive(Clone, Debug, Default)]
pub struct PalMock {
    inner: Arc<RwLock<PalMockInner>>,
}

#[derive(Debug, Default)]
struct PalMockInner {
    files: HashMap<PathBuf, String>,
    process_outputs: HashMap<ProcessCommand, ProcessOutput>,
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

    pub fn set_process_output(&self, command: ProcessCommand, output: ProcessOutput) {
        self.inner
            .write()
            .expect("mock PAL lock should not be poisoned")
            .process_outputs
            .insert(command, output);
    }
}

impl Pal for PalMock {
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
