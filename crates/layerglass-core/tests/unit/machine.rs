//! A fictional machine shared by unit tests, with a temporary home folder and system directory. Its
//! read scope includes only local volumes.
#![allow(clippy::disallowed_methods)] // Tests write only in temporary directories.

use std::fs;
use std::path::PathBuf;

use crate::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope, Roots};

pub(crate) struct Machine {
    _folder: tempfile::TempDir,
    _scope: ReadScope,
    pub(crate) roots: Roots,
}

impl Machine {
    pub(crate) fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let base = folder.path().canonicalize().unwrap();
        let roots = Roots {
            home: base.join("home"),
            user_name: None,
            system: base.join("system"),
            added: Vec::new(),
        };
        fs::create_dir_all(&roots.home).unwrap();
        fs::create_dir_all(&roots.system).unwrap();
        let scope = ReadScope::new(Some(vec![MountedVolume {
            path: b"/".to_vec(),
            flags: LOCAL_VOLUME_FLAG,
        }]));
        Self {
            _folder: folder,
            _scope: scope,
            roots,
        }
    }

    pub(crate) fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.roots.home.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}
