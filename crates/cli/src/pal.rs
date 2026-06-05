use std::fmt::Debug;
use std::path::Path;
use std::sync::Arc;

pub trait Pal: Debug + Send + Sync + 'static {
    fn read_file_to_string(&self, path: &Path) -> std::io::Result<String>;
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
