//! Finds all content listed by a single item in a manifest's `entries`, filters it, and registers
//! the matches. See <https://antigravity.google/docs/customization-discovery/>.
use super::super::filter::Filter;
use super::super::sources::{Entry, Manifest, SKILL, Sources};
use super::Walk;
use super::places::{Refusal, item};
use crate::fs::{disk, paths};
use crate::model::declaration::{Reason, Scope, State};
use crate::sources::Discovery;
use std::path::{Path, PathBuf};

impl Walk<'_> {
    /// Each element of `entries` points to one item or a directory searched only one level deep.
    pub(super) fn entry(
        &self,
        scan: &mut Discovery<'_>,
        sources: &mut Sources,
        manifest: &Manifest,
        written: &str,
        filters: &[Filter],
    ) -> Result<(), Refusal> {
        const UNREAD: Refusal = (State::Unconfirmed, Reason::IncompleteSource);
        let (path, scope, base) = self.locate(scan, manifest, written)?;
        let mut items = Vec::new();
        // Plugins don't support versioned skill packages.
        let packages = self.owner.is_none();
        if let Some(file) = item(self.kind, &path, packages) {
            let whole = if path.ends_with(SKILL) {
                path.parent().unwrap_or(&path)
            } else {
                &path
            };
            items.push((
                file,
                whole.file_name().map_or_else(PathBuf::new, PathBuf::from),
            ));
        } else {
            if paths::real_dir(&path).is_none() {
                return Err(UNREAD);
            }
            let mut names: Vec<PathBuf> = Vec::new();
            for name in disk::read_dir(&path).map_err(|_| UNREAD)? {
                if scan.remaining == 0 {
                    return Err(UNREAD);
                }
                scan.remaining -= 1;
                names.push(name.map_err(|_| UNREAD)?.into());
            }
            // Deeper content loads only when explicitly specified.
            let nested = filters
                .iter()
                .filter_map(|filter| filter.only.as_ref())
                .flatten();
            for name in nested.filter(|name| name.contains('/')) {
                names.push(name.into());
                names.push(format!("{name}.md").into());
            }
            names.sort();
            names.dedup();
            for local in names {
                let target = scan.roots.resolve(&local.to_string_lossy(), &path);
                if target.starts_with(&path)
                    && let Some(file) = item(self.kind, &target, packages)
                {
                    items.push((file, local));
                }
            }
        }
        for (path, local) in items {
            if filters.iter().all(|filter| filter.accepts(&local)) {
                self.register(scan, sources, manifest, path, local, (scope, &base));
            }
        }
        Ok(())
    }

    /// Registers one item listed by a manifest. For a file already registered elsewhere, adds just
    /// one more item. Plugin manifests come before default directories. The plugin handles
    /// comparisons between duplicates.
    fn register(
        &self,
        scan: &mut Discovery<'_>,
        sources: &mut Sources,
        manifest: &Manifest,
        path: PathBuf,
        local: PathBuf,
        (scope, base): (Scope, &Path),
    ) {
        let file = match scan.catalog.paths.iter().position(|known| *known == path) {
            Some(file) => {
                let listed = |entry: &Entry| {
                    entry.file == file && entry.kind == self.kind && entry.plugin.is_none()
                };
                if self.owner.is_none() && sources.entries.iter().any(listed) {
                    return;
                }
                file
            }
            None => {
                let file = scan.catalog.files.len();
                scan.layer(scope, base.to_path_buf());
                scan.register(path, self.kind, None);
                if scan.catalog.files.len() == file {
                    return;
                }
                scan.declared_by(file, manifest.file);
                file
            }
        };
        // Sources within a plugin share a tier. Their source IDs determine the order.
        let tier = match self.owner {
            Some(_) => self.origin,
            None => self.origin.listed(),
        };
        sources.add(file, self.kind, tier, self.source, local);
        if let Some(entry) = sources.entries.last_mut() {
            entry.listed_by = Some(manifest.file);
        }
    }
}
