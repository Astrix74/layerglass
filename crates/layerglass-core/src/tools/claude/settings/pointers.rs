//! Links from a settings row to items the value selects (themes and output styles), items the key
//! contains (hooks), and files mentioned in commands.
//!
//! In `settings/mod.rs`, `setting` calls `uses_of` for each documented key and stores the result in
//! `Setting.uses`. The user can follow these links from the detail column.
//!
//! Official documentation: <https://code.claude.com/docs/en/settings-reference>,
//! <https://code.claude.com/docs/en/output-styles> ("Built-in output styles"), and
//! <https://code.claude.com/docs/en/terminal-config> ("Create a custom theme").

use std::collections::HashMap;

use crate::format::json::Member;
use crate::fs::paths::Roots;
use crate::model::{Detail, Kind, Use, UseHow, UseState, Value};
use crate::reading::command::{self, Places};
use crate::reading::{Builder, JsonFile};

/// Built-in output styles have no files (see "Built-in output styles" in output-styles). When one
/// is selected, only the value appears.
const BUILT_IN_STYLES: [&str; 5] = ["default", "Proactive", "Concise", "Explanatory", "Learning"];

/// Keys whose values contain a command. Each value is an object with the command in its `command`
/// member (see settings-reference).
const COMMAND_KEYS: [&str; 3] = ["statusLine", "subagentStatusLine", "fileSuggestion"];

/// The member that holds the command in the values of [`COMMAND_KEYS`].
const COMMAND_MEMBER: &str = "command";

/// Keys whose values are commands that generate or refresh credentials. Files they reference may
/// contain credentials, so they appear only when the user clicks to reveal them.
const CREDENTIAL_KEYS: [&str; 5] = [
    "apiKeyHelper",
    "awsAuthRefresh",
    "awsCredentialExport",
    "gcpAuthRefresh",
    "otelHeadersHelper",
];

/// The items and files a settings row can link to.
pub(super) struct Pointed<'a> {
    /// The home and system root directories used to resolve paths in commands.
    pub(super) roots: &'a Roots,
    /// Maps each custom theme's slug to its item ID and file ID.
    pub(super) themes: HashMap<String, (String, String)>,
    /// The output styles already read. `outputStyle` looks them up by name.
    pub(super) styles: &'a Kind,
    /// The hooks already read. `hooks` lists those in the same file.
    pub(super) hooks: &'a Kind,
}

/// Returns the targets of the value for `key`, using the documented spelling of the key. `read` is
/// the containing file, `m` is the key's member, `value` is the display value with secrets masked,
/// and `pointed` holds the possible targets.
///
/// Targets include the custom theme selected by `theme`, the style selected by `outputStyle`
/// (except built-in styles), each hook in `hooks`, and files mentioned in command settings. Files
/// referenced by credential settings appear only when the user clicks to reveal them. Other keys
/// have no targets.
pub(super) fn uses_of(
    key: &str,
    read: &JsonFile,
    m: &Member,
    value: &Value,
    pointed: &Pointed,
    source: crate::model::Source,
    b: &mut Builder,
) -> Vec<Use> {
    // A selected item is `Found` if the lookup succeeds and `Missing` otherwise.
    let select = |found: Option<(String, String)>| Use {
        problem: None,
        written: None,
        how: UseHow::Select,
        text: value.text.clone(),
        state: if found.is_some() {
            UseState::Found
        } else {
            UseState::Missing
        },
        item: found.as_ref().map(|(item, _)| item.clone()),
        file: found.map(|(_, file)| file),
    };
    match key {
        // `custom:<slug>` selects a setup or plugin theme through the shared slug map.
        "theme" => m
            .value
            .as_str()
            .and_then(|v| v.strip_prefix("custom:"))
            .map(|slug| vec![select(pointed.themes.get(slug).cloned())])
            .unwrap_or_default(),
        // Match the name exactly. Built-in styles have no file to link to.
        "outputStyle" => {
            let Some(name) = m.value.as_str().filter(|n| !BUILT_IN_STYLES.contains(n)) else {
                return Vec::new();
            };
            let style = pointed.styles.items.iter().find(|i| i.name == name);
            vec![select(style.map(|i| (i.id.clone(), i.file.clone())))]
        }
        // List each hook in this file as "event · matcher".
        "hooks" => pointed
            .hooks
            .items
            .iter()
            .filter(|i| i.file == read.file)
            .filter_map(|i| {
                let Detail::Hook(hook) = &i.detail else {
                    return None;
                };
                Some(Use {
                    problem: None,
                    written: None,
                    how: UseHow::Has,
                    text: match &hook.matcher {
                        Some(matcher) => format!("{} · {matcher}", hook.event),
                        None => hook.event.clone(),
                    },
                    state: UseState::Found,
                    item: Some(i.id.clone()),
                    file: None,
                })
            })
            .collect(),
        _ => {
            let places = Places {
                source: Places::project_source(source, read.file, b),
                roots: pointed.roots,
                relative_to: b.project_dir.clone(),
                variables: super::super::command_variables(b, None),
            };
            // The key name causes the value to appear masked. Extract only the paths and apply the
            // same masking to them.
            if CREDENTIAL_KEYS.contains(&key) {
                return m.value.as_str().map_or_else(Vec::new, |text| {
                    command::credential_uses(text, None, &places, b)
                });
            }
            if !COMMAND_KEYS.contains(&key) {
                return Vec::new();
            }
            let Some(node) = m.value.get(COMMAND_MEMBER) else {
                return Vec::new();
            };
            let Some(text) = read.text(Some(node)) else {
                return Vec::new();
            };
            let mut uses = command::uses_in_shell(&text, &places, b);
            command::locate(&mut uses, &read.written(node), None);
            uses
        }
    }
}
