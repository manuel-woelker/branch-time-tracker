use std::path::Path;
use std::process::Command;

use crate::pal::{Pal, ProcessCommand, ProcessOutput};

#[derive(Debug, Default)]
pub struct PalReal;

impl PalReal {
    pub fn new() -> Self {
        Self
    }
}

impl Pal for PalReal {
    fn read_file_to_string(&self, path: &Path) -> std::io::Result<String> {
        std::fs::read_to_string(path)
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
}
