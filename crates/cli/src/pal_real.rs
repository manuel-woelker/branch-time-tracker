use std::path::Path;

use crate::pal::Pal;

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
}
