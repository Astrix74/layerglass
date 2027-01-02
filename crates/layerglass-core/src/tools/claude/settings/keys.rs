//! Determines which settings keys get rows, how to name and identify them, and what to show beside
//! each key in the full file. When the documentation lists keys under a parent such as
//! `permissions`, only the child keys get rows.
//!
//! Both `settings/mod.rs` and `in_project.rs` use `keys_of` to find keys that get rows. When
//! displaying the full file, `scan/open.rs` calls the Claude Code adapter's `labels` method to
//! annotate each key with its description. Plugin and skill switches use `setting_item_id` to link
//! back to their settings rows.
//!
//! See <https://code.claude.com/docs/en/settings-reference>.

use crate::tools::Label;

use crate::format::json::{self, Member, Node};
use crate::model::ids;
use crate::model::{FileRole, Scope};
use crate::sources::Masker;
use crate::tools::claude::texts::SETTINGS;

/// The Scope description for each key allows legacy values from the global configuration file. See
/// <https://code.claude.com/docs/en/settings-reference>.
pub(super) const LEGACY: &[&str] = &[
    "respectGitignore",
    "showTurnDuration",
    "terminalProgressBarEnabled",
    "theme",
    "verbose",
    "teammateMode",
    "agentPushNotifEnabled",
    "inputNeededNotifEnabled",
    "preferredNotifChannel",
    "remoteControlAtStartup",
];

/// A key found while walking a settings file. It either gets its own row or has documented child
/// keys that get rows instead.
pub(crate) struct Found<'n> {
    /// The members along the path from the top of the file to this key.
    pub chain: Vec<&'n Member>,
    /// Whether this key gets its own row. A value of `false` indicates a parent key.
    pub row: bool,
}

impl Found<'_> {
    /// The key itself, the last member of `chain`.
    pub(crate) fn member(&self) -> &Member {
        self.chain[self.chain.len() - 1]
    }

    /// The key in documentation format, such as `permissions.allow`. Returns `None` if any name
    /// contains a dot because the documentation uses dots for nesting.
    pub(crate) fn doc_key(&self) -> Option<String> {
        doc_key(self.chain.iter().map(|m| m.name.as_str()))
    }

    /// The display key. Masks secrets in each name before joining the names with dots.
    pub(crate) fn shown(&self, mask: &Masker) -> String {
        self.chain
            .iter()
            .map(|m| mask.name(m))
            .collect::<Vec<_>>()
            .join(".")
    }
}

/// Joins names into a key in documentation format. Returns `None` if any name contains a dot.
fn doc_key<'s>(names: impl Iterator<Item = &'s str>) -> Option<String> {
    let names: Vec<&str> = names.collect();
    (!names.iter().any(|n| n.contains('.'))).then(|| names.join("."))
}

/// Lists keys in file `node` in declaration order. The file's `role` determines the search. Walks
/// settings files recursively, includes only documented top-level keys from the global
/// configuration file, and skips other files.
pub(crate) fn keys_of(role: FileRole, node: &Node) -> Vec<Found<'_>> {
    let Some(members) = node.members() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match role {
        FileRole::UserSettings
        | FileRole::ManagedSettings
        | FileRole::ProjectSettings
        | FileRole::LocalSettings => walk(members, &[], &mut out),
        // Include only keys documented for this file. The rest is Claude Code's internal state. MCP
        // servers and projects in this file belong to other kinds.
        FileRole::GlobalConfig => {
            for m in json::last_members(members) {
                let global = SETTINGS
                    .get(&m.name)
                    .is_some_and(|k| k.scope.contains(&Scope::Global));
                if (global || LEGACY.contains(&m.name.as_str())) && !m.name.contains('.') {
                    out.push(Found {
                        chain: vec![m],
                        row: true,
                    });
                }
            }
        }
        // Shortcuts and Codex files have their own readers. Skip them here.
        _ => {}
    }
    out
}

/// Walks the hierarchy to find keys that get rows. The current level contains `members`, and
/// `above` holds the members along the path to it. Appends matches to `out`.
fn walk<'n>(members: &'n [Member], above: &[&'n Member], out: &mut Vec<Found<'n>>) {
    for m in json::last_members(members) {
        let mut chain = above.to_vec();
        chain.push(m);
        // The documentation lists child keys under this key.
        let parent =
            SETTINGS.has_keys_under(&chain.iter().map(|c| c.name.as_str()).collect::<Vec<_>>());
        match m.value.members() {
            // Keep parents before their children, all in declaration order.
            Some(inner) if parent => {
                out.push(Found {
                    chain: chain.clone(),
                    row: false,
                });
                walk(inner, &chain, out);
            }
            _ => out.push(Found { chain, row: true }),
        }
    }
}

/// Derives the settings row's item ID from the file path `file_key` and each name along the path to
/// the key. Thus `{"a": {"b": 1}}` and `{"a.b": 1}` identify distinct items.
pub(crate) fn setting_id(file_key: &str, found: &Found) -> String {
    let names: Vec<&str> = found.chain.iter().map(|m| m.name.as_str()).collect();
    setting_item_id(file_key, &names)
}

/// Returns the item ID for links to a top-level or nested key in file `file_key`. The sequence
/// `names` gives the path to the key.
pub(crate) fn setting_item_id(file_key: &str, names: &[&str]) -> String {
    let mut parts = vec!["setting", file_key];
    parts.extend(names);
    ids::id('i', &parts)
}

/// Annotates every key with a list row and every documented parent key in the full file. In
/// shortcuts files, annotates each keystroke with its action. Clicking an earlier binding opens
/// nothing if a later binding overrides it because only the later one has a row. The file path is
/// `file_key`, and `mask` hides secrets in annotation text.
pub(crate) fn labels(role: FileRole, file_key: &str, node: &Node, mask: &Masker) -> Vec<Label> {
    match role {
        FileRole::Keybindings => super::keybindings::labels(file_key, node, mask),
        _ => keys_of(role, node)
            .into_iter()
            .filter(|f| f.row || f.doc_key().is_some_and(|k| SETTINGS.get(&k).is_some()))
            .map(|f| Label {
                at: f.member().name_at.clone(),
                item: setting_id(file_key, &f),
                // A dot in a key name prevents documentation lookup, so omit the description.
                key: f.doc_key().map(|_| f.shown(mask)),
                note: f
                    .doc_key()
                    .and_then(|key| SETTINGS.get(&key))
                    .map(|key| &key.sentence),
            })
            .collect(),
    }
}
