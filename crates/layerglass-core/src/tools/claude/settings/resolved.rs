//! Adapts the scan's settings files for the pure rules. Retains `Opened` so the rules can borrow
//! the original tree. Each original node uses its own file's masker for display, so merging
//! preserves both the index used to reveal secrets and the source file.

use super::rules::{self, Document, Effective, ManagedSource, Normalized, Value};
use super::{Files, ProjectFiles};
use crate::model::{Entry, SettingTrust, Source, Value as ShownValue};
use crate::reading::{Builder, Opened};
use crate::tools::claude::project::Trust;
use std::path::Path;

/// A settings file's identity and parsed content for this scan.
pub(crate) struct SourceFile {
    /// The registered file ID. This layer remains even if the read fails.
    pub file: String,
    /// The contents read from the file, shared with `Builder`. Empty if the read fails.
    pub opened: Option<Opened>,
    pub source: Source,
    /// The managed source, absent for ordinary settings.
    pub managed: Option<ManagedSource>,
    pub order: usize,
    /// Whether this file was selected among candidates for the same source. Unselected files keep
    /// their original cards.
    pub selected: bool,
    /// Whether the keys that grant permissions in this settings file meet the trust requirements.
    pub trust: SettingTrust,
    /// Whether local read and write paths qualify for the untracked file exception.
    pub(super) tracking: SettingTrust,
}

impl SourceFile {
    /// Gets the file from the current read by `Builder`. If the read fails, the original card
    /// retains the failure status.
    pub(super) fn new(
        b: &Builder,
        id: &str,
        source: Source,
        managed: Option<ManagedSource>,
        order: usize,
    ) -> Self {
        Self {
            file: id.to_owned(),
            opened: b.open(id),
            source,
            managed,
            order,
            selected: true,
            tracking: SettingTrust::Required,
            trust: SettingTrust::Satisfied,
        }
    }

    /// Each source in the merge must provide an object. Blocking a sensitive target also prevents
    /// fallback to a lower layer.
    pub(super) fn unresolved(&self, b: &Builder) -> bool {
        self.selected && (b.is_broken(&self.file) || self.document(self.trust, false).is_none())
    }

    /// Passes the parsed object to the rules. The caller determines trust according to whether the
    /// scope is shared or local.
    fn document(&self, trust: SettingTrust, covered: bool) -> Option<Document<'_>> {
        if !self.selected {
            return None;
        }
        let opened = self.opened.as_ref()?;
        let node = opened.loaded.node()?;
        node.members()?;
        Some(Document {
            legacy: false,
            tracking: self.tracking,
            file: &opened.file,
            key: &opened.key,
            source: self.source,
            managed: self.managed,
            order: self.order,
            trust,
            covered,
            node,
        })
    }
}

/// Both the tool and project pages use this entry point to resolve their effective settings.
/// `files` and `own` keep the original trees alive.
pub(crate) fn resolve<'a>(
    files: &'a Files,
    own: Option<(&'a ProjectFiles, Trust, &Path, &Path)>,
) -> Effective<'a> {
    let mut documents: Vec<_> = files
        .documents
        .iter()
        .filter_map(|file| {
            let mut doc = file.document(SettingTrust::Satisfied, true)?;
            doc.legacy = files.global.as_ref() == Some(&file.file);
            Some(doc)
        })
        .collect();
    if let Some((own, trust, ..)) = own {
        documents.extend(
            own.documents
                .iter()
                .filter_map(|file| file.document(file.trust, trust.covered())),
        );
    }
    rules::resolve(documents, own.map(|(_, _, home, root)| (home, root)))
}

/// Converts the effective value tree to a complete, masked list in preorder. Each leaf still uses
/// its own file and original node.
pub(crate) fn shown(value: &Value<'_>, b: &Builder) -> Option<ShownValue> {
    let mut shown = scalar(value, b)?;
    descendants(value, &value.node.path_id, 0, b, &mut shown.entries);
    Some(shown)
}

/// Converts the node itself. A synthesized container has no single `Written`. Its immediate child
/// count comes from the effective tree.
fn scalar(value: &Value<'_>, b: &Builder) -> Option<ShownValue> {
    let opened = b.open(value.document.file)?;
    let read = opened.json()?;
    let mut shown = read.scalar(value.node);
    if !value.original {
        shown.written = None;
    }
    if let Some(normalized) = value.normalized {
        // Fixed replacements from the rules contain no secrets from the file and no longer use the
        // original value's reveal button.
        shown.shape = value.shape();
        shown.text = match normalized {
            Normalized::Boolean(value) => value.to_string(),
            Normalized::Text(value) => value.to_owned(),
            Normalized::List => String::new(),
        };
        shown.secret = None;
    }
    shown.count = match shown.shape {
        crate::model::Shape::Map => crate::format::position::count(value.members.len()),
        crate::model::Shape::List => crate::format::position::count(value.items.len()),
        _ => 0,
    };
    Some(shown)
}

/// Appends all descendants to the shared list in preorder. Each member name uses the masker of the
/// file where the name was written.
fn descendants(value: &Value<'_>, parent: &str, depth: u32, b: &Builder, entries: &mut Vec<Entry>) {
    for member in &value.members {
        let name = b
            .open(member.document.file)
            .and_then(|opened| opened.json().map(|read| read.mask.name(member.written)));
        let path = crate::model::ids::id('s', &[parent, &member.written.name]);
        entry(&member.value, &path, name, depth, b, entries);
    }
    for (index, item) in value.items.iter().enumerate() {
        let path = crate::model::ids::id('s', &[parent, &index.to_string()]);
        entry(item, &path, None, depth, b, entries);
    }
}

/// An entry and its descendants. The ID includes the path in the target structure so each use of
/// the same original value across multiple models has a stable ID.
fn entry(
    value: &Value<'_>,
    path: &str,
    name: Option<String>,
    depth: u32,
    b: &Builder,
    entries: &mut Vec<Entry>,
) {
    let Some(shown) = scalar(value, b) else {
        return;
    };
    entries.push(Entry {
        id: crate::model::ids::id('v', &[value.document.file, &value.node.path_id, path]),
        depth,
        name,
        written: shown.written,
        shape: shown.shape,
        text: shown.text,
        secret: shown.secret,
        count: shown.count,
    });
    descendants(value, path, depth + 1, b, entries);
}

/// Lists switches in precedence order. Masks each value with its source file's masker and pairs it
/// with the file's basename.
pub(crate) fn switch_uses(
    effective: &Effective<'_>,
    key: &str,
    name: &str,
    b: &Builder,
) -> Vec<crate::model::Use> {
    effective
        .documents
        .iter()
        .filter(|document| !document.legacy)
        .filter_map(|document| {
            let node = document.node.get(key)?.get(name)?;
            let opened = b.open(document.file)?;
            let read = opened.json()?;
            let value = read.scalar(node).text;
            Some(crate::model::Use {
                problem: None,
                written: None,
                how: crate::model::UseHow::Switch,
                text: format!(
                    "{}: {value}",
                    crate::tools::claude::plugins::file_name(b, document.file)
                ),
                state: crate::model::UseState::Found,
                item: Some(super::setting_item_id(document.key, &[key])),
                file: Some(document.file.to_owned()),
            })
        })
        .collect()
}
