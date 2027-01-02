//! Creates a home folder and system root inside a temporary directory. Tests can also put decoys
//! elsewhere in that temporary directory.
// Writes fixtures only in temporary directories.
#![allow(clippy::disallowed_methods, clippy::disallowed_types, dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use layerglass_core::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope, Roots};
use tempfile::TempDir;

pub mod git;

pub struct Fixture {
    _scope: ReadScope,
    _dir: TempDir,
    pub roots: Roots,
}

impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        // On macOS, /var is a symbolic link. Use a canonical path so both directories compare
        // consistently.
        let base = dir.path().canonicalize().expect("canonical temp dir");
        let roots = Roots {
            home: base.join("home"),
            user_name: None,
            system: base.join("system"),
            added: Vec::new(),
        };
        fs::create_dir_all(&roots.home).expect("home");
        fs::create_dir_all(&roots.system).expect("system");
        let scope = ReadScope::new(Some(vec![MountedVolume {
            path: b"/".to_vec(),
            flags: LOCAL_VOLUME_FLAG,
        }]));
        Self {
            _scope: scope,
            _dir: dir,
            roots,
        }
    }

    /// Writes text to a file relative to the home folder and returns its full path.
    pub fn home(&self, rel: &str, text: &str) -> PathBuf {
        write(&self.roots.home.join(rel), text.as_bytes())
    }

    /// Writes text under the temporary system root, for example to simulate native configuration
    /// under /Library.
    pub fn system(&self, rel: &str, text: &str) -> PathBuf {
        write(&self.roots.system.join(rel), text.as_bytes())
    }

    pub fn bytes(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        write(&self.roots.home.join(rel), bytes)
    }

    /// Creates a symbolic link named `link` pointing to `target` in the temporary home folder.
    pub fn link(&self, target: &Path, link: &str) -> PathBuf {
        let link = self.roots.home.join(link);
        fs::create_dir_all(link.parent().expect("parent")).expect("dirs");
        std::os::unix::fs::symlink(target, &link).expect("symlink");
        link
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.roots.home.join(rel)
    }

    /// Explicitly enables a plugin for content tests while preserving the fixture's other settings.
    /// An installation record alone doesn't mean the plugin is enabled.
    pub fn enable_plugin(&self, id: &str) {
        let path = self.path(".claude/settings.json");
        let mut settings: serde_json::Value = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        settings
            .as_object_mut()
            .unwrap()
            .entry("enabledPlugins")
            .or_insert_with(|| serde_json::json!({}))[id] = serde_json::Value::Bool(true);
        self.home(".claude/settings.json", &settings.to_string());
    }
}

fn write(path: &Path, bytes: &[u8]) -> PathBuf {
    fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
    fs::write(path, bytes).expect("write");
    path.to_path_buf()
}
