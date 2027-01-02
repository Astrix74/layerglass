//! Claude Code settings, with one row per key in managed and user settings files, the global
//! configuration file, and keybindings, plus custom themes.
//!
//! In `tools/claude/mod.rs`, `setup` first calls `files` to register the settings files for this
//! setup because other kinds read switches from them. `resolve` computes a single set of effective
//! settings for both the readers and the project settings table. Finally, `setup` calls `kind` to
//! list the original settings rows, which link to the styles and hooks already read.
//! `in_project.rs` discovers project files and lists their original rows.
//!
//! All text copied from a file into the report, including key names, values, contexts, and actions,
//! passes through that file's [`Masker`](crate::sources::Masker) so the report never shows secrets
//! in plain text.
//!
//! Official documentation: <https://code.claude.com/docs/en/settings>,
//! <https://code.claude.com/docs/en/settings-reference>,
//! <https://code.claude.com/docs/en/managed-settings>,
//! <https://code.claude.com/docs/en/keybindings>, <https://code.claude.com/docs/en/terminal-config>
//! ("Create a custom theme"), and <https://code.claude.com/docs/en/claude-directory>.

/// The project's own settings files and the effective value of a key in that project.
mod in_project;
/// Keybindings, with one row per keystroke.
mod keybindings;
/// Determines which settings keys get rows, their names and IDs, and how to label the file as a
/// whole.
mod keys;
/// Trust requirements for local settings, including checks for Git tracking and symbolic links.
mod local_trust;
/// References from a settings row to items it selects or contains and files mentioned in commands.
mod pointers;
/// Builds the project settings table from the resolved settings and the original rows.
mod project_settings;
/// Each settings source holds its parsed content. Shared rules determine the effective values.
mod resolved;
/// Rules for merging, trusting, and validating settings across sources.
pub(in crate::tools::claude) mod rules;
/// Custom themes, with one row per file.
pub(crate) mod themes;
pub(crate) use project_settings::project_settings;

pub(crate) use resolved::{SourceFile, resolve, switch_uses};
/// Fixed paths and file registration for settings sources.
mod files;
use files::json_files;
pub(crate) use files::{Files, files};
pub(crate) use rules::Effective;

use std::path::Path;

pub(crate) use in_project::{ProjectFiles, in_project, project_files};
pub(crate) use keys::{labels, setting_item_id};

use crate::fs::paths::Roots;
use crate::model::{Detail, FileRole, Group, Item, Kind, KindId, Scope, Setting, Source};
use crate::reading::{Builder, JsonFile};
use crate::tools::claude::texts::SETTINGS;
use keys::{Found, keys_of};
use pointers::{Pointed, uses_of};

/// The Settings tab shows one row per key on each card for settings files, the global configuration
/// file, and keybindings. It also lists custom themes. `files` holds the settings files for this
/// setup, and `home` is its directory. `styles` and `hooks` hold the output styles and hooks
/// already read so keys such as `outputStyle` and `hooks` can link to them. Files that can't be
/// parsed as JSON have a card with no keys.
pub(crate) fn kind(
    files: &Files,
    home: &Path,
    roots: &Roots,
    styles: &Kind,
    hooks: &Kind,
    plugin_items: Vec<Item>,
    b: &mut Builder,
) -> Kind {
    let (themes, mut slugs) = themes::items(b, &home.join("themes"));
    for item in &plugin_items {
        if matches!(&item.detail, Detail::Theme(_)) {
            slugs
                .entry(item.name.clone())
                .or_insert_with(|| (item.id.clone(), item.file.clone()));
        }
    }
    let pointed = Pointed {
        roots,
        themes: slugs,
        styles,
        hooks,
    };
    let mut items = Vec::new();
    for (id, role, source) in &files.cards {
        // Keep the card even if the file can't be parsed.
        let Some(opened) = b.open(id) else {
            continue;
        };
        let Some(read) = opened.json() else {
            continue;
        };
        match role {
            FileRole::Keybindings => items.extend(keybindings::items(&read)),
            _ => {
                // Include only keys that get their own rows. A parent key gets no row if the
                // documentation also lists keys beneath it.
                for found in keys_of(*role, read.node) {
                    if found.row {
                        items.push(setting(&read, *role, *source, &found, &pointed, b));
                    }
                }
            }
        }
    }
    items.extend(themes);
    // The Settings tab shows a card for each malformed file. Other kinds that read these files,
    // such as cross-session messaging and plugins, use this list to explain why they can't list the
    // contents.
    let unread = files
        .managed
        .iter()
        .chain(&files.user)
        .filter(|id| b.is_broken(id))
        .cloned()
        .collect();
    let mut shown_files: Vec<_> = files.cards.iter().map(|(id, ..)| id.clone()).collect();
    for item in &plugin_items {
        if !shown_files.contains(&item.file) {
            shown_files.push(item.file.clone());
        }
    }
    items.extend(plugin_items);
    Kind {
        id: KindId::Settings,
        files: shown_files,
        items,
        unread,
    }
}

/// A row on the Settings tab for key `found` in file `read`. `role` identifies the type of settings
/// file, `source` identifies its source, and `pointed` holds the possible targets of links from
/// this row.
///
/// Includes the key's group if the documentation lists it. If the documentation allows the key only
/// in other files, shows where it belongs. For example, `autoConnectIde` takes effect only in
/// `~/.claude.json`. Preserves the full structure of the value and the source of each node.
fn setting(
    read: &JsonFile,
    role: FileRole,
    source: Source,
    found: &Found,
    pointed: &Pointed,
    b: &mut Builder,
) -> Item {
    // The documented spelling of the key and its catalog entry.
    let doc = found
        .doc_key()
        .and_then(|k| SETTINGS.get(&k).map(|d| (k, d)));
    // The name the documentation uses for this file.
    let here = match role {
        FileRole::ManagedSettings => Scope::Managed,
        FileRole::GlobalConfig if keys::LEGACY.contains(&found.member().name.as_str()) => {
            Scope::User
        }
        FileRole::GlobalConfig => Scope::Global,
        FileRole::ProjectSettings => Scope::Project,
        FileRole::LocalSettings => Scope::Local,
        _ => Scope::User,
    };
    let m = found.member();
    let names: Vec<_> = found.chain.iter().map(|m| m.name.as_str()).collect();
    // Whether some keys take effect in a repository depends on their values. For example, a project
    // can't set the permission mode to bypass all prompts.
    let decided = matches!(here, Scope::Project | Scope::Local)
        .then(|| rules::counts_in_repository(&names, &m.value))
        .flatten();
    // List the allowed locations if the documentation excludes this file or the value has no effect
    // here.
    let only_in = match decided {
        Some(true) => Vec::new(),
        Some(false) => vec![Scope::User, Scope::Managed],
        None => doc
            .as_ref()
            .filter(|(_, d)| !d.scope.contains(&here))
            .map(|(_, d)| d.scope.clone())
            .unwrap_or_default(),
    };
    let value = read.value(&m.value);
    // Look up targets only for documented keys.
    let uses = match &doc {
        Some((key, _)) => uses_of(key, read, m, &value, pointed, source, b),
        None => Vec::new(),
    };
    let shown = found.shown(&read.mask);
    // Check only managed settings and the switch for incoming cross-session messages. Invalid
    // managed settings are removed or made more restrictive, and the switch determines whether to
    // accept messages.
    let checked = source == Source::Managed || shown == "crossSessionInbound";
    let path: Vec<_> = shown.split('.').collect();
    let valid = !checked || rules::valid_text(&path, &value);
    Item {
        id: keys::setting_id(read.key, found),
        group: Group::Settings,
        source,
        plugin: None,
        name: shown.clone(),
        file: read.file.to_owned(),
        lines: Some(read.lines_of(m)),
        detail: Detail::Setting(Setting {
            key: shown,
            topic: doc.and_then(|(_, d)| d.topic.clone()),
            only_in,
            trust: crate::model::SettingTrust::Satisfied,
            valid,
            value,
            uses,
        }),
    }
}
