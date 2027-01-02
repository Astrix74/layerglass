//! The original configuration, effective keys and hook sources for a project directory. Linked
//! worktrees load hooks only from the corresponding directory in the main checkout. Based on
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs#L1958-L2134>.

use super::config::{self, LayerKeys};
use crate::fs::paths;
use crate::reading::Builder;
use crate::sources::repo::Repo;
use std::path::{Path, PathBuf};

/// The directory and inline hook file in the main checkout that correspond to an enabled
/// configuration layer in the worktree. hooks.json lives in the same directory.
struct MainHooks {
    /// The directory in the main checkout at the same relative path as the project layer.
    folder: PathBuf,
    /// The main checkout's config.toml if it declares hooks or fails to parse.
    file: Option<String>,
}

/// One layer on the path from the root to the working directory. Keeps the project's original files
/// and separately tracks the files that supply hooks in trusted worktrees.
pub(super) struct Layer<'a> {
    pub folder: &'a Path,
    /// Whether this layer can load its .codex configuration.
    pub trusted: bool,
    /// The project's own config.toml with its original values and line numbers.
    file: Option<String>,
    /// When present, the main checkout supplies hooks. Missing declarations there never trigger a
    /// fallback to the worktree.
    main: Option<MainHooks>,
}

impl<'a> Layer<'a> {
    /// Registers the layer's regular configuration and actual hook sources. Doesn't create a layer
    /// from the main checkout if the worktree lacks .codex.
    pub fn read(
        folder: &'a Path,
        trusted: bool,
        repository: Option<&Repo>,
        b: &mut Builder,
    ) -> Self {
        let dot = folder.join(".codex");
        b.idle(!trusted);
        let file = config::project_file(folder, b);
        b.idle(false);
        let counterpart = repository
            .filter(|repo| repo.root != repo.main && paths::real_dir(&dot).is_some())
            .and_then(|repo| {
                folder
                    .strip_prefix(&repo.root)
                    .ok()
                    .map(|rel| repo.main.join(rel))
            });
        let main = counterpart.map(|folder| {
            let file = if trusted {
                watch_hooks(&folder, b);
                config::project_file(&folder, b).filter(|id| {
                    b.loaded(id)
                        .and_then(|loaded| loaded.node())
                        .is_none_or(|node| node.get("hooks").is_some())
                })
            } else {
                None
            };
            MainHooks { folder, file }
        });
        if main.is_none() {
            b.watch_names(dot.clone(), &["hooks.json"]);
        }
        b.watch_names(dot, &["agents", "config.toml", "rules"]);
        Self {
            folder,
            trusted,
            file,
            main,
        }
    }

    /// The original directory, file and keys included in the merge for each configuration. The
    /// worktree's own hook lines remain visible in the original configuration.
    pub fn files(&self) -> impl Iterator<Item = (&Path, &str, LayerKeys)> {
        let keys = if self.main.is_some() {
            LayerKeys::Worktree
        } else {
            LayerKeys::All
        };
        self.file
            .as_deref()
            .map(|id| (self.folder, id, keys))
            .into_iter()
            .chain(self.main.iter().filter_map(|main| {
                Some((
                    main.folder.as_path(),
                    main.file.as_deref()?,
                    LayerKeys::MainHooks,
                ))
            }))
    }

    /// The directory containing the hooks.json that the project actually loads and the ID of the
    /// file that supplies inline hooks in the same layer.
    pub fn hooks(&self) -> (&Path, Option<&str>) {
        self.main
            .as_ref()
            .map_or((self.folder, self.file.as_deref()), |main| {
                (main.folder.as_path(), main.file.as_deref())
            })
    }
}

/// Registers both hook sources in the main checkout. If the corresponding nested directory doesn't
/// exist yet, watches the first missing directory below the nearest existing ancestor.
fn watch_hooks(folder: &Path, b: &mut Builder) {
    let dot = folder.join(".codex");
    if let Some(missing) = dot
        .ancestors()
        .take_while(|dir| paths::real_dir(dir).is_none())
        .last()
    {
        b.watch_named_file(missing.to_path_buf());
    } else {
        b.watch_named_file(dot.clone());
        b.watch_named_file(dot.join("hooks.json"));
        b.watch_named_file(dot.join("config.toml"));
    }
}
