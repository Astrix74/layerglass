//! Migrates legacy terminal keys before validating the entire configuration. If the migration
//! result is invalid, OpenCode reads the original text again.
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli/src/config/migrate.ts#L37-L100>
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli/src/config/config.ts#L63-L83>
use super::{keybinds, schema::TERMINAL, texts::TEXTS, values::PLUGIN};
use crate::format::shape::fits;
use crate::model::declaration::{Category, Reason::*, State::*};
use crate::sources::{Discovery, Fact, json::Document};
use serde_json::Value;

/// File validation depends on whether the error exists under a current key or appears only after
/// renaming a legacy key.
#[derive(Default)]
struct Terminal {
    entries: Vec<(Fact, bool)>,
    invalid: bool,
    migration_failed: bool,
}

/// Shows only migration candidates for legacy terminal files. Reads no runtime state and leaves
/// files unchanged.
pub(super) fn apply(scan: &mut Discovery<'_>, file: usize, doc: &Document) {
    let old = scan.catalog.paths[file]
        .file_name()
        .is_some_and(|name| name != "cli.json");
    let mut terminal = Terminal {
        invalid: doc.data.get("$schema").is_some_and(|v| !v.is_string()),
        ..Terminal::default()
    };
    for (key, value) in doc.data.as_object().into_iter().flatten() {
        if key != "$schema" {
            terminal.visit(file, doc, &[key], value, old);
        }
    }
    for (mut fact, migrated) in terminal.entries {
        if !old
            && fact.state != Invalid
            && (terminal.invalid || migrated && terminal.migration_failed)
        {
            fact.set(Disabled, InvalidSibling, None);
        }
        if scan.record(file, fact).is_none() {
            break;
        }
    }
}

impl Terminal {
    /// Uses the catalog to determine expansion depth. Dots in shortcut names are part of the name.
    fn visit(&mut self, file: usize, doc: &Document, path: &[&str], value: &Value, old: bool) {
        if self.entries.len() > crate::sources::ENTRY_LIMIT {
            return;
        }
        let table = TEXTS.settings[1].1;
        let container = table.has_keys_under(path);
        if container && let Some(items) = value.as_object().filter(|o| !o.is_empty()) {
            for (key, item) in items {
                let mut next = path.to_vec();
                next.push(key);
                self.visit(file, doc, &next, item, old);
            }
            return;
        }
        if !old && path == ["plugins"] {
            self.plugins(doc, value);
            return;
        }
        let name = path.join(".");
        let mut fact = Fact::new(
            Category::TerminalSettings,
            &name,
            Selected,
            DeclaredHere,
            doc.at(path),
        );
        let mut migrated = false;
        let pattern = table
            .find(path)
            .map(|key| key.written.as_str())
            .unwrap_or(&name);
        if pattern != name {
            fact.documented = Some(pattern.split('.').map(str::to_owned).collect());
        }
        let shape = TERMINAL
            .iter()
            .find(|(key, _)| *key == pattern && key.split('.').count() == path.len())
            .map(|(_, shape)| shape);
        match path {
            _ if old => fact.set(Declared, LoadingNotChecked, None),
            ["keybinds", key] => {
                if let Some(target) = keybinds::target(key) {
                    let current = doc.data.get("keybinds").and_then(|v| v.get(target));
                    if target != *key && current.is_some() {
                        fact.set(Overridden, HigherPriority, Some(file));
                    } else {
                        migrated = target != *key;
                        if value != false && !shape.is_some_and(|s| fits(value, s, &mut vec![])) {
                            fact.set(Invalid, InvalidDeclaration, None);
                            if migrated {
                                self.migration_failed = true;
                            } else {
                                self.invalid = true;
                            }
                        } else if !migrated && keybinds::has_legacy(&doc.data, target) {
                            fact.set(Selected, HigherPriority, Some(file));
                        }
                    }
                } else {
                    fact.set(Disabled, NotRead, None);
                }
            }
            ["terminal", "copy_on_select"] => {
                fact.documented = Some(vec!["terminal".into(), "copy".into()]);
                if !shape.is_some_and(|s| fits(value, s, &mut vec![])) {
                    fact.set(Invalid, InvalidDeclaration, None);
                } else if doc.data.pointer("/terminal/copy").is_some() {
                    fact.set(Overridden, HigherPriority, Some(file));
                } else {
                    migrated = true;
                }
            }
            _ if container && !value.is_object()
                || shape.is_some_and(|s| !fits(value, s, &mut vec![])) =>
            {
                self.invalid = true;
                fact.set(Invalid, InvalidDeclaration, None);
            }
            ["tabs", "enabled"] if doc.data.pointer("/tabs/mode").is_some() => {
                fact.set(Overridden, HigherPriority, Some(file))
            }
            ["tabs", "mode"] if doc.data.pointer("/tabs/enabled").is_some() => {
                fact.set(Selected, HigherPriority, Some(file))
            }
            ["terminal", "copy"]
                if doc
                    .data
                    .pointer("/terminal/copy_on_select")
                    .is_some_and(Value::is_boolean) =>
            {
                fact.set(Selected, HigherPriority, Some(file))
            }
            _ if shape.is_none() => fact.set(Declared, LoadingNotChecked, None),
            _ => {}
        }
        self.entries.push((fact, migrated));
    }

    /// Lists terminal plugins individually by package name. A format error invalidates all terminal
    /// settings.
    fn plugins(&mut self, doc: &Document, value: &Value) {
        if let Some(items) = value.as_array().filter(|a| !a.is_empty()) {
            for (i, item) in items.iter().enumerate() {
                if self.entries.len() > crate::sources::ENTRY_LIMIT {
                    break;
                }
                let package = item
                    .as_str()
                    .or_else(|| item.get("package")?.as_str())
                    .unwrap_or("plugins");
                let mut fact = Fact::new(
                    Category::Plugins,
                    package,
                    Declared,
                    LoadingNotChecked,
                    doc.at(&["plugins", &i.to_string()]),
                );
                if !fits(item, &PLUGIN, &mut vec![]) {
                    self.invalid = true;
                    fact.set(Invalid, InvalidDeclaration, None);
                }
                self.entries.push((fact, false));
            }

            return;
        }
        let mut fact = Fact::new(
            Category::Plugins,
            "plugins",
            Declared,
            LoadingNotChecked,
            doc.at(&["plugins"]),
        );
        if !value.is_array() {
            fact.set(Invalid, InvalidDeclaration, None);
            self.invalid = true;
        }
        self.entries.push((fact, false));
    }
}
