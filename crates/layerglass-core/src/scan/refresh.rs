//! Rebuilds metadata and the heading for one registered Claude instruction file with no recorded
//! uses in the old report and no Markdown references in the new text. The watch event identifies
//! the file. Reads use the original snapshot entry. Fall back to a full scan if the update could
//! affect other entries.

use std::path::Path;
use std::sync::Arc;

use super::Scan;
use crate::format::markdown;
use crate::fs::paths::Roots;
use crate::model::{Detail, FileState, Group, Report};
use crate::reading::Builder;

impl Scan {
    /// Returns a new snapshot for a directly registered file that still resolves to the same
    /// readable object. Excludes new files, aliases, rules, and sources shared across tools. UniFFI
    /// doesn't expose this method. Unregistered paths yield `None` before disk access.
    pub fn refresh_file(&self, roots: &Roots, changed: &Path) -> Option<Self> {
        if self.index.preview.is_some()
            || self.index.volumes != crate::fs::read_scope::current_volumes()
            || roots.home != self.roots.home
            || roots.system != self.roots.system
            || roots.user_name != self.roots.user_name
            || roots.added != self.roots.added
        {
            return None;
        }
        let id = self.index.by_path.get(changed)?;
        let entry = self.files.get(id)?;
        let stamp = entry.stamp.as_ref()?;
        if entry.credential
            || entry.state != FileState::Text
            || entry.role.is_some()
            || stamp.real != changed
            || self.index.defined.contains_key(id)
            || !changed.extension()?.eq_ignore_ascii_case("md")
            || self.files.iter().any(|(other, e)| {
                other != id
                    && e.stamp
                        .as_ref()
                        .is_some_and(|s| s.identity() == stamp.identity())
            })
        {
            return None;
        }
        // Only standalone instructions have text that doesn't affect settings, precedence, or size
        // budgets. Exclude entry points reused by other kinds.
        let mut instruction = false;
        for tool in &self.report.tools {
            for setup in &tool.setups {
                for file in setup
                    .files
                    .iter()
                    .chain(setup.projects.iter().flat_map(|p| &p.files))
                    .filter(|f| &f.file == id)
                {
                    if !crate::tools::registry()
                        .any(|a| a.info().code == tool.id.code && a.refresh_heading(&file.kinds))
                    {
                        return None;
                    }
                    instruction = true;
                }
            }
        }
        if !instruction {
            return None;
        }
        let mut builder = Builder::new(&self.roots, Arc::clone(&self.preferences));
        if builder.file(entry.source.disk_path()?) != *id {
            return None;
        }
        let text = builder.text(id)?;
        if !markdown::refs(text).is_empty() {
            return None;
        }
        let heading = crate::redact::heading(text);
        let mut read = builder.finish();
        let fresh = read.entries.remove(id)?;
        if fresh.state != FileState::Text || !stamp.same_object(fresh.stamp.as_ref()?) {
            return None;
        }
        let mut report = self.report.as_ref().clone();
        update_heading(&mut report, id, heading)?;
        let meta = report.files.iter_mut().find(|file| &file.id == id)?;
        if meta.error.is_some() || !meta.definition_issues.is_empty() || meta.link_to.is_some() {
            return None;
        }
        *meta = read.files.pop()?;
        let mut files = self.files.clone();
        files.insert(id.clone(), fresh);
        Some(Self {
            roots: self.roots.clone(),
            preferences: Arc::clone(&self.preferences),
            report: Arc::new(report),
            files,
            directory: self.directory.roots_only(),
            index: Arc::clone(&self.index),
            texts: Default::default(),
        })
    }
}

/// Updates personal items, project items, and items reevaluated for the project together.
/// References in the old text require rebuilding dependencies even if the new text has none.
fn update_heading(report: &mut Report, id: &str, heading: Option<String>) -> Option<()> {
    let mut found = false;
    for setup in report.tools.iter_mut().flat_map(|tool| &mut tool.setups) {
        let items = setup.kinds.iter_mut().flat_map(|kind| &mut kind.items);
        let projects = setup.projects.iter_mut().flat_map(|p| {
            p.kinds
                .iter_mut()
                .flat_map(|kind| &mut kind.items)
                .chain(&mut p.restated)
        });
        for item in items.chain(projects).filter(|i| i.file == id) {
            let Detail::Memory(memory) = &mut item.detail else {
                return None;
            };
            if item.group != Group::ClaudeMd || !memory.uses.is_empty() {
                return None;
            }
            memory.hint.clone_from(&heading);
            found = true;
        }
    }
    found.then_some(())
}
