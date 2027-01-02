//! Creates a home folder and system root in the same temporary directory for app API tests. The
//! core reads test data from both locations.
#![allow(dead_code)] // Each test file uses only part of the fixture.

use std::fs;
use std::path::PathBuf;

use layerglass_app::{Core, LayerglassError, MountedVolumes, Preferences};
use layerglass_core::Roots;
use tempfile::TempDir;

pub struct Mac {
    _dir: TempDir,
    pub roots: Roots,
    /// The app's data directory, separate from the simulated user's home folder.
    pub data: PathBuf,
}

impl Mac {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        // On macOS, /var is a symbolic link. Resolve the temporary directory first so both sides
        // compare the same path.
        let base = dir.path().canonicalize().expect("canonical temp dir");
        let roots = Roots {
            home: base.join("home"),
            user_name: None,
            system: base.join("system"),
            added: Vec::new(),
        };
        fs::create_dir_all(&roots.home).expect("home");
        fs::create_dir_all(&roots.system).expect("system");
        let data = base.join("data");
        Self {
            _dir: dir,
            roots,
            data,
        }
    }

    /// Writes text to the specified file under the temporary home folder and returns its full path.
    pub fn home(&self, rel: &str, text: &str) -> PathBuf {
        let path = self.roots.home.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("folders");
        fs::write(&path, text).expect("write");
        path
    }

    /// Returns the full path for a relative location under the temporary home folder.
    pub fn path(&self, rel: &str) -> PathBuf {
        self.roots.home.join(rel)
    }

    /// Creates a core that reads this temporary configuration. Creating another instance with the
    /// same data directory simulates an app restart.
    pub fn core(&self) -> Core {
        Core::with_roots(
            self.roots.clone(),
            self.data.clone(),
            std::sync::Arc::new(LocalVolumes),
        )
    }

    /// Reads preferences as the app does at launch.
    pub fn preferences(&self) -> Preferences {
        layerglass_app::read_preferences(&self.data, &LocalVolumes).expect("preferences")
    }

    /// Saves preferences as if the user had changed settings.
    pub fn save_preferences(&self, value: &Preferences) -> Result<(), LayerglassError> {
        layerglass_app::save_preferences(&self.data, &LocalVolumes, value)
    }
}

pub struct LocalVolumes;

impl MountedVolumes for LocalVolumes {
    fn volumes(&self) -> Option<Vec<layerglass_core::MountedVolume>> {
        Some(vec![layerglass_core::MountedVolume {
            path: b"/".to_vec(),
            flags: layerglass_core::LOCAL_VOLUME_FLAG,
        }])
    }
}
