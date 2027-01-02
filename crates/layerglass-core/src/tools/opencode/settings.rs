//! Maps legacy forms in a file to current comparison units. Invalid declarations remain visible at
//! their original locations without overriding earlier values.
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/normalize.ts>
use super::{
    definitions::Definitions,
    precedence::Comparison,
    rows::{self, Row},
    schema::Mode,
};
use crate::model::declaration::{Category, Reason::*, Scope, State::*};
use crate::sources::{Discovery, Fact, declarations::Origin, json::Document};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Compares each personal setup or project separately. Version 1.x retains its original scalar
/// rules.
#[derive(Default)]
pub(super) struct Settings {
    comparison: Comparison,
    old: HashMap<&'static str, Origin>,
    order: u32,
}

/// Compares verified 1.x keys in order, with legacy names before current names.
const LEGACY: &[&str] = &[
    "model",
    "small_model",
    "default_agent",
    "theme",
    "autoupdate",
    "share",
    "snapshot",
    "update",
    "snapshots",
    "agents.title.model",
    "username",
];

impl Settings {
    /// Keeps declarations for each key in file registration order.
    pub(super) fn apply(
        &mut self,
        scan: &mut Discovery<'_>,
        file: usize,
        doc: &Document,
        definitions: &mut Definitions,
    ) {
        self.order += 1;
        scan.catalog.files[file].position = Some(self.order);
        let legacy = super::legacy(scan.version);
        let mut rows = rows::collect(doc, legacy);
        if legacy {
            self.legacy(scan, file, doc);
            for row in rows {
                if !LEGACY.contains(&row.name.as_str()) {
                    let mut fact = row.fact;
                    fact.set(Declared, LoadingNotChecked, None);
                    scan.record(file, fact);
                }
            }
            return;
        }
        normalize(&mut rows, doc, file);
        let scope = scan.catalog.files[file].scope;
        for mut row in rows {
            let mode = row.mode;
            if experimental(&row) {
                self.comparison.experimental(file);
            }
            if matches!(mode, Mode::Update) && scope != Scope::Personal
                || matches!(mode, Mode::Relay) && matches!(scope, Scope::Project | Scope::Parent)
            {
                row.fact.set(Disabled, NotRead, None);
            }
            let applies = row.fact.state == Selected;
            let Some(at) = scan.record(file, row.fact) else {
                self.missing(scan, file);
                break;
            };
            if applies {
                if matches!(mode, Mode::Title) {
                    definitions.small_model(scan, doc, at);
                } else {
                    self.comparison.add(
                        at,
                        mode,
                        &row.name,
                        row.id,
                        row.value.get("disabled").and_then(Value::as_bool),
                    );
                }
            }
        }
    }

    /// An unreadable source affects only earlier settings it could replace.
    pub(super) fn missing(&mut self, scan: &mut Discovery<'_>, file: usize) {
        self.comparison
            .missing(file, scan.catalog.files[file].scope);
        for &at in self.old.values() {
            scan.fact(at).set(Unconfirmed, IncompleteSource, Some(file));
        }
    }

    /// Writes back results by comparison unit once all files are registered.
    pub(super) fn finish(self, scan: &mut Discovery<'_>, pending: bool) {
        self.comparison.finish(scan, pending);
    }

    /// Version 1.x doesn't discard invalid scalars individually, so it's unclear whether earlier
    /// values still apply.
    fn legacy(&mut self, scan: &mut Discovery<'_>, file: usize, doc: &Document) {
        for &key in LEGACY {
            let pointer = format!("/{}", key.replace('.', "/"));
            let Some(value) = doc.data.pointer(&pointer) else {
                continue;
            };
            let canonical = match key {
                "autoupdate" => "update",
                "snapshot" => "snapshots",
                "small_model" => "agents.title.model",
                _ => key,
            };
            let valid = match key {
                "snapshot" | "snapshots" => value.is_boolean(),
                "autoupdate" => value.is_boolean() || value == "notify",
                "update" => matches!(value.as_str(), Some("auto" | "notify" | "disable")),
                "model" | "agents.title.model" => value.is_string() || value.is_object(),
                _ => value.is_string(),
            };
            let mut fact = Fact::new(
                Category::Settings,
                key,
                Selected,
                DeclaredHere,
                doc.at_pointer(&pointer),
            );
            if !valid {
                if let Some(&prev) = self.old.get(canonical) {
                    scan.fact(prev)
                        .set(Unconfirmed, UnsupportedFormat, Some(file));
                }
                fact.set(Unconfirmed, UnsupportedFormat, None);
                scan.record(file, fact);
                continue;
            }
            if let Some(&prev) = self.old.get(canonical) {
                scan.fact(prev).set(Overridden, HigherPriority, Some(file));
                fact.set(Selected, HigherPriority, Some(prev.file));
            }
            if let Some(at) = scan.record(file, fact) {
                self.old.insert(canonical, at);
            }
        }
    }
}

/// Determines how much is discarded when one field is invalid. Each experimental generation option
/// counts as a complete value.
fn atomic(name: &str) -> Option<&str> {
    let top = name.split('.').next()?;
    match top {
        "media" | "attachment" | "tool_output" | "websearch" | "worktree" | "warming"
        | "enterprise" => Some(top),
        "experimental" => ["experimental.video_generate", "experimental.image_generate"]
            .into_iter()
            .find(|key| name.starts_with(key)),
        _ => None,
    }
}

/// Handles invalid blocks, media overrides within a file, and the updater's special rules for
/// legacy keys.
fn normalize(rows: &mut [Row<'_>], doc: &Document, file: usize) {
    let broken: HashSet<String> = rows
        .iter()
        .filter(|r| r.fact.state == Invalid)
        .filter_map(|r| atomic(&r.name).map(str::to_owned))
        .collect();
    let media = doc.data.get("media").is_some_and(Value::is_object) && !broken.contains("media");
    let attachment =
        doc.data.get("attachment").is_some_and(Value::is_object) && !broken.contains("attachment");
    for row in rows {
        if row.fact.state == Invalid {
            continue;
        }
        if atomic(&row.name).is_some_and(|group| broken.contains(group)) {
            row.fact.set(Disabled, InvalidSibling, None);
        } else if row.name == "autoupdate" && doc.data.get("update").is_some()
            || media && row.name.starts_with("attachment.") && row.fact.state == Selected
        {
            row.fact.set(Overridden, HigherPriority, Some(file));
        } else if media
            && attachment
            && row.name.starts_with("media.")
            && row.fact.state == Selected
        {
            row.fact.set(Selected, HigherPriority, Some(file));
        }
    }
}

/// Only experimental settings OpenCode accepts can replace the previous table of flags.
pub(super) fn experimental(row: &Row<'_>) -> bool {
    let mode = row.mode;
    (row.name == "experimental" || row.name.starts_with("experimental."))
        && (row.fact.state == Selected
            || matches!(mode, Mode::InactiveFlag) && row.fact.state == Disabled)
        && !matches!(mode, Mode::LegacyTimeout | Mode::Append(_))
}
