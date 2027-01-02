#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
use super::*;
use crate::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
use tempfile::TempDir;

struct Copy(TempDir, PathBuf);
impl AsRef<Path> for Copy {
    fn as_ref(&self) -> &Path {
        assert!(self.0.path().exists());
        &self.1
    }
}

#[derive(Default)]
struct Copies {
    attempts: AtomicUsize,
    corrupt: bool,
    change: Option<PathBuf>,
}

impl SessionCloner for Copies {
    fn copy(
        &self,
        mut db: &File,
        wal: Option<&File>,
    ) -> Result<Box<dyn AsRef<Path> + Send>, SessionError> {
        self.attempts.fetch_add(1, Ordering::Relaxed);
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("copy.db");
        if self.corrupt {
            fs::write(&path, "broken database")?;
        } else {
            io::copy(&mut db, &mut File::create(&path)?)?;
        }
        if let Some(mut wal) = wal {
            io::copy(&mut wal, &mut File::create(dir.path().join("copy.db-wal"))?)?;
        }
        if let Some(path) = &self.change {
            use std::io::Write;
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?
                .write_all(b"x")?;
        }
        Ok(Box::new(Copy(dir, path)))
    }
}

fn local() -> ReadScope {
    ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]))
}

fn verify(path: &Path) {
    let files = || {
        let mut files = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|f| {
                let file = f.unwrap();
                (
                    file.file_name(),
                    file.metadata().unwrap().modified().unwrap(),
                    fs::read(file.path()).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        files.sort();
        files
    };
    let before = files();
    let db = Opened::new(path, &Copies::default()).unwrap();
    let copy = db.copy_path().to_owned();
    assert_eq!(
        db.conn
            .query_row("SELECT value FROM fixture", [], |row| row
                .get::<_, String>(0))
            .unwrap(),
        "recent"
    );
    assert!(db.conn.execute("DELETE FROM fixture", []).is_err());
    drop(db);
    assert!(!copy.exists());
    assert_eq!(files(), before);
}

#[test]
fn reads_live_wal_clean_close_and_uncheckpointed_shutdown_without_touching_originals() {
    let _scope = local();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("example.db");
    let live = Connection::open(&path).unwrap();
    live.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE fixture(value); INSERT INTO fixture VALUES('recent');").unwrap();
    verify(&path);
    let crash = tempfile::tempdir().unwrap();
    for name in ["example.db", "example.db-wal"] {
        fs::copy(dir.path().join(name), crash.path().join(name)).unwrap();
    }
    drop(live);
    verify(&path);
    verify(&crash.path().join("example.db"));
}

#[test]
fn retries_changed_wal_or_main_and_bad_copies_but_does_not_copy_without_mounts() {
    let _scope = local();
    for name in [None, Some("file.db"), Some("file.db-wal")] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.db");
        Connection::open(&path)
            .unwrap()
            .execute("CREATE TABLE fixture(value)", [])
            .unwrap();
        let copies = Copies {
            change: name.map(|s| dir.path().join(s)),
            corrupt: name.is_none(),
            ..Default::default()
        };
        assert!(matches!(
            Opened::new(&path, &copies),
            Err(SessionError::Busy)
        ));
        assert_eq!(copies.attempts.load(Ordering::Relaxed), ATTEMPTS);
        let _denied = ReadScope::new(None);
        assert!(Opened::new(&path, &copies).is_err());
        assert_eq!(copies.attempts.load(Ordering::Relaxed), ATTEMPTS);
    }
}
