//! Expands directories declared in the `skills` setting. Dynamic declarations can't extend read
//! access. Remote URLs are never fetched.
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/skill.ts>
use super::extensions::Extensions;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, Fact, json::Document, references::MAX_INCLUDES};
use std::path::Path;

/// Hidden directories that configured paths may pass through. All are configuration directories for
/// known tools.
pub(super) const HIDDEN: &[&str] = &[".agents", ".claude", ".codex", ".opencode"];

impl Extensions {
    /// Directories declared in `skills` load after all configuration directories. The legacy form
    /// is `{paths, urls}`. The new form is a list. Expands only regular directories inside the
    /// current project, configuration directories, or home folder.
    pub(super) fn configured(&mut self, scan: &mut Discovery<'_>, file: usize, doc: &Document) {
        let Some(value) = doc.data.get("skills") else {
            return;
        };
        let note = |name: &str, state, reason, location| {
            Fact::new(Category::Skills, name, state, reason, location)
        };
        let lists = match value.as_object() {
            Some(groups) => ["paths", "urls"]
                .iter()
                .filter_map(|key| Some((format!("/skills/{key}"), groups.get(*key)?)))
                .collect(),
            None => vec![("/skills".to_owned(), value)],
        };
        for (path, list) in lists {
            let Some(items) = list.as_array() else {
                scan.record(
                    file,
                    note(
                        path.trim_start_matches('/').replace('/', ".").as_str(),
                        State::Invalid,
                        Reason::InvalidDeclaration,
                        doc.at_pointer(&path),
                    ),
                );
                continue;
            };
            if items.len() > MAX_INCLUDES {
                scan.incomplete_source(file);
            }
            for (n, item) in items.iter().take(MAX_INCLUDES).enumerate() {
                let (state, reason) = match item.as_str() {
                    None => (State::Invalid, Reason::InvalidDeclaration),
                    Some(url) if url.starts_with("http://") || url.starts_with("https://") => {
                        (State::Unconfirmed, Reason::RuntimeRequired)
                    }
                    Some(name) => match self.configured_directory(scan, file, name) {
                        Ok(()) => (State::Selected, Reason::DeclaredHere),
                        Err(reason) => (State::Unconfirmed, reason),
                    },
                };
                scan.catalog.incomplete |= state == State::Unconfirmed;
                scan.record(
                    file,
                    note(
                        item.as_str().unwrap_or("skills"),
                        state,
                        reason,
                        doc.at_pointer(&format!("{path}/{n}")),
                    ),
                );
            }
        }
    }

    /// Checks and registers a declared skill directory. Returns the reason if it can't be read.
    fn configured_directory(
        &mut self,
        scan: &mut Discovery<'_>,
        file: usize,
        name: &str,
    ) -> Result<(), Reason> {
        let absolute = name.starts_with("~/") || Path::new(name).is_absolute();
        if scan.project.is_none() && !absolute {
            // Relative paths depend on where OpenCode starts. The Personal page has no startup
            // directory.
            return Err(Reason::EntryPointRequired);
        }
        let home = scan.roots.home.clone();
        let root = scan.roots.resolve(name, scan.project.unwrap_or(&home));
        if name.contains(['$', '{']) {
            return Err(Reason::OutsideScope);
        }
        let bases: Vec<_> = [
            scan.project.map(|dir| (Scope::Project, dir)),
            scan.home.map(|dir| (Scope::Configured, dir)),
            Some((Scope::Configured, home.as_path())),
        ]
        .into_iter()
        .flatten()
        .collect();
        let scope = scan.declared_folder(&root, &bases, HIDDEN)?;
        let first = scan.catalog.files.len();
        scan.layer(scope, root);
        self.skills(scan, "");
        scan.declared_by(first, file);
        Ok(())
    }
}
