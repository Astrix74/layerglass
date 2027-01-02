//! Reads ZCode configuration and retains invalid content to pinpoint errors.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/file-config.adapter.ts>
use super::schema;
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, State},
};
use crate::sources::{At, Discovery, Fact, json::Document};
use serde_json::Value;

/// The configuration location determines which keys are available and which compatibility file
/// applies.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// `cli/config.json` in the personal directory.
    Personal,
    /// `.zcode/config.json` in the current directory.
    Current,
    /// `zcode.json` in the current directory or project configuration in an ancestor directory.
    Outer,
}

/// The result of reading a configuration file.
pub(super) enum Loaded {
    Used(Document),
    /// The session ignores the entire file. Retains any parseable contents for diagnostics.
    Rejected(Option<Document>),
    /// The file can't be read, so its contents are unknown.
    Unknown,
}

/// A registered configuration file.
pub(super) struct Config {
    pub file: usize,
    pub place: Place,
    pub loaded: Loaded,
}

impl Config {
    /// The contents used for evaluation. Ignored and unreadable files supply none.
    pub(super) fn used(&self) -> Option<&Document> {
        match &self.loaded {
            Loaded::Used(doc) => Some(doc),
            _ => None,
        }
    }

    /// The parsed contents, if available, whether or not the command-line client uses them.
    pub(super) fn parsed(&self) -> Option<&Document> {
        match &self.loaded {
            Loaded::Used(doc) | Loaded::Rejected(Some(doc)) => Some(doc),
            _ => None,
        }
    }

    /// Checks whether the contents are unknown.
    pub(super) fn unknown(&self) -> bool {
        matches!(self.loaded, Loaded::Unknown)
    }
}

/// Registers and reads a configuration file. Returns nothing if the file is missing or the symbolic
/// link is broken. Still reports broken links.
pub(super) fn open(scan: &mut Discovery<'_>, name: &str, place: Place) -> Option<Config> {
    let file = scan.register_file_index(name, Category::Settings)?;
    let loaded = match scan.catalog.files[file].problem {
        // A broken symbolic link counts as a missing file.
        Some(ReferenceProblem::BrokenLink) => {
            scan.incomplete_source(file);
            return None;
        }
        Some(_) => {
            scan.incomplete_source(file);
            Loaded::Unknown
        }
        None => read(scan, file, place != Place::Personal),
    };
    Some(Config {
        file,
        place,
        loaded,
    })
}

/// Parses a JSON file. A syntax error is conclusive, but a read failure leaves the result unknown.
pub(super) fn json(scan: &mut Discovery<'_>, file: usize) -> Loaded {
    if let Some(doc) = scan.json(file) {
        return Loaded::Used(doc);
    }
    if scan.reject_malformed(file) {
        Loaded::Rejected(None)
    } else {
        Loaded::Unknown
    }
}

/// Checks whether the whole configuration is usable first. Then uses each declaration's location to
/// tell whether it's malformed or disabled by an error elsewhere.
fn read(scan: &mut Discovery<'_>, file: usize, project: bool) -> Loaded {
    let doc = match json(scan, file) {
        Loaded::Used(doc) => doc,
        other => return other,
    };
    if schema::valid(&doc.data, project) {
        return Loaded::Used(doc);
    }
    if !doc.data.is_object() {
        scan.record(
            file,
            Fact::new(
                Category::Settings,
                &scan.catalog.entry_name(file),
                State::Invalid,
                Reason::InvalidDeclaration,
                At::Line(1),
            ),
        );
    }
    Loaded::Rejected(Some(doc))
}

/// Returns the switch value, or nothing if the switch is absent.
pub(super) fn switch(doc: &Document, pointer: &str) -> Option<bool> {
    doc.data.pointer(pointer).and_then(Value::as_bool)
}
