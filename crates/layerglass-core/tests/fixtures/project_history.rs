// Writes fictional sessions and sets timestamps only in the temporary home folder.
#![allow(clippy::disallowed_methods)]
use crate::fixtures::Fixture;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

pub fn write_at(path: &Path, text: &str, seconds: u64) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
    std::fs::write(path, text).expect("write");
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
        .expect("set the time");
}

pub fn transcripts_of(f: &Fixture, dir: &Path) -> PathBuf {
    let name: String = dir
        .to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    f.path(".claude/projects").join(name)
}
