#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
use layerglass_core::SessionCloner;
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
use tempfile::TempDir;

#[derive(Default)]
pub struct Copies(pub AtomicUsize, pub std::sync::Mutex<Vec<PathBuf>>);

struct Copy {
    _dir: TempDir,
    path: PathBuf,
}

impl AsRef<Path> for Copy {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl SessionCloner for Copies {
    fn copy(
        &self,
        mut main: &File,
        wal: Option<&File>,
    ) -> Result<Box<dyn AsRef<Path> + Send>, layerglass_core::SessionError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("session.db");
        io::copy(&mut main, &mut File::create(&path)?)?;
        if let Some(mut wal) = wal {
            io::copy(
                &mut wal,
                &mut File::create(dir.path().join("session.db-wal"))?,
            )?;
        }
        self.1.lock().unwrap().push(path.clone());
        Ok(Box::new(Copy { _dir: dir, path }))
    }
}
