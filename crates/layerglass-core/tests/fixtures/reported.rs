//! Selects one tool from a full scan of the temporary home folder. Preserves the report's IDs,
//! declarations, file order, and results recalculated for each project.
// Create the tool-specific directory if missing so a shared file can be tested in isolation.
#![allow(clippy::disallowed_methods)]
#![allow(dead_code)] // Each test binary compiles its own copy and uses only part of it.

use crate::fixtures::Fixture;
use layerglass_core::{
    NoPreferences, PreviewDirectory, Scan,
    model::{Declaration, Detail, FileMeta, Item, ToolId},
    rules, scan_with_preview, tool_name,
};
use std::sync::Arc;

/// Stores only the report's original objects. File contents always open by ID through the scan that
/// created the report.
pub struct Reported {
    pub scan: Scan,
    pub files: Vec<FileMeta>,
    pub items: Vec<Item>,
    pub incomplete: bool,
}

/// A shared file alone can't identify the tool. Adds an empty tool-specific directory to the
/// fixture to select the rules under test.
pub fn read(f: &Fixture, tool: &str, preview: Option<&PreviewDirectory>) -> Reported {
    let id = ToolId::supported()
        .find(|&id| tool_name(id) == tool)
        .unwrap();
    let home = f.path(id.descriptor().unwrap().root);
    if !home.exists() {
        std::fs::create_dir_all(home).unwrap();
    }
    let scan = scan_with_preview(&f.roots, Arc::new(NoPreferences), preview, |_| {});
    let incomplete = scan
        .installations()
        .iter()
        .find(|h| h.name == tool)
        .unwrap()
        .restricted;
    let report = scan.report();
    let setup = &report.tools.iter().find(|t| t.id == id).unwrap().setups[0];
    let project = setup.projects.first();
    let files = setup
        .files
        .iter()
        .chain(project.into_iter().flat_map(|p| &p.files))
        .map(|file| {
            report
                .files
                .iter()
                .find(|m| m.id == file.file)
                .unwrap()
                .clone()
        })
        .collect();
    let kinds = match project {
        Some(project) => rules::effective_kinds(setup, project),
        None => setup.kinds.clone(),
    };
    let items = kinds.into_iter().flat_map(|k| k.items).collect();
    Reported {
        scan,
        files,
        items,
        incomplete,
    }
}

pub fn declaration(item: &Item) -> &Declaration {
    let Detail::Declaration(d) = &item.detail else {
        panic!("missing declaration for {}", item.name)
    };
    d
}

/// The file targeted by the most direct relationship.
pub fn related(fact: &Declaration) -> Option<&str> {
    fact.relations
        .first()
        .map(|relation| relation.file.as_str())
}

impl Reported {
    pub fn result<'a>(&'a self, fact: &'a Declaration) -> (&'a str, &'a str, Option<&'a str>) {
        let path = self.related_path(fact);
        (fact.state.key(), fact.reason.key(), path)
    }

    pub fn listed(&self, category: &str) -> Vec<(&str, &str)> {
        self.items
            .iter()
            .filter(|item| declaration(item).category.key() == category)
            .map(|item| {
                let file = self.files.iter().find(|file| file.id == item.file).unwrap();
                (file.path.as_str(), item.name.as_str())
            })
            .collect()
    }

    /// A failed registration can expose the error state but must never return any original text.
    pub fn blocked(&self, file: &FileMeta) -> bool {
        let view = self.scan.read_file(&file.id).unwrap();
        view.state == layerglass_core::model::FileState::Unreadable && view.text.is_empty()
    }

    pub fn entries(&self, file: &FileMeta) -> impl Iterator<Item = &Item> {
        let id = file.id.clone();
        self.items.iter().filter(move |i| i.file == id)
    }

    pub fn first(&self, file: &FileMeta) -> &Declaration {
        declaration(self.entries(file).next().unwrap())
    }

    pub fn related_path(&self, fact: &Declaration) -> Option<&str> {
        let id = related(fact)?;
        Some(&self.files.iter().find(|m| m.id == id).unwrap().path)
    }
}
