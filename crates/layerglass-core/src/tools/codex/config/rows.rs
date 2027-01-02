//! Items on Codex configuration cards. Each table of named items stays together as one item.
//! Annotations in the full file use the same ID to open it.
//!
//! `kind` in `config/mod.rs` calls `rows_of_file` for user, machine, and profile files.
//! `in_project.rs` calls it for project files. `rows/labels.rs` also adds descriptions from the
//! documentation beside the items' nested fields.

/// Items explicitly declared in a configuration table and plugins actually controlled by the
/// default switch.
mod contained;
/// Descriptions from the documentation for keys and nested fields in the full file.
mod labels;
/// Traces an effective field back to its original configuration row, including documented aliases.
mod source;
pub(crate) use labels::labels;
pub(super) use source::{item_id as source_item_id, top_item_id};

use std::path::Path;

use super::merge::keys::ignored_in_project;
use crate::format::json::{self, Json, Member, Node};
use crate::fs::paths::{self, Roots};
use crate::model::ids;
use crate::model::{
    ConfigDomain, ConfigIgnored, ConfigKey, Detail, Group, Item, Kind, Source, Use, UseHow,
    UseState,
};
use crate::reading::Builder;
use crate::reading::command::{self, NoShell, Places};
use crate::sources::Masker;
use crate::tools::codex::texts;

/// Tables of items named by the user. Each table gets one row because its items appear on other
/// tabs.
const NAMED_THINGS: [&str; 9] = [
    "apps",
    "hooks",
    "marketplaces",
    "mcp_servers",
    "model_providers",
    "permissions",
    "plugins",
    "profiles",
    "projects",
];

/// Keys whose values are file paths. Relative paths start at the directory containing the
/// configuration file (see "Project config files" in
/// <https://learn.chatgpt.com/docs/config-file/config-advanced>).
pub(super) const FILE_KEYS: [&str; 3] = [
    "model_instructions_file",
    "model_catalog_json",
    "experimental_compact_prompt_file",
];

/// One row corresponds to one actual member. Parent tables only complete the path.
struct Row<'a> {
    parents: Vec<&'a Member>,
    member: &'a Member,
}

impl<'a> Row<'a> {
    /// Returns the keys leading from the top-level table to this row.
    fn path(&self) -> impl Iterator<Item = &'a Member> + '_ {
        self.parents
            .iter()
            .copied()
            .chain(std::iter::once(self.member))
    }

    /// Returns key names as written in the file for configuration reference and source lookups.
    fn names(&self) -> Vec<&'a str> {
        self.path().map(|member| member.name.as_str()).collect()
    }

    /// Returns the containing top-level table or the key itself if written at the top level.
    fn top(&self) -> &'a Member {
        self.parents.first().copied().unwrap_or(self.member)
    }
}

/// Returns the keys that get rows in file order. Each key is a sequence of members from the top
/// level down.
fn rows(node: &Node, domain: ConfigDomain) -> Vec<Row<'_>> {
    let mut out = Vec::new();
    if let Some(members) = node.members() {
        walk_keys(members, &[], &mut out, domain);
    }
    out
}

/// Splits keys into further rows when the configuration reference lists child keys. Keeps tables of
/// named items intact. The last occurrence of a duplicate key wins.
fn walk_keys<'n>(
    members: &'n [Member],
    above: &[&'n Member],
    out: &mut Vec<Row<'n>>,
    domain: ConfigDomain,
) {
    for m in json::last_members(members) {
        let row = Row {
            parents: above.to_vec(),
            member: m,
        };
        let names = row.names();
        let named = above.is_empty() && NAMED_THINGS.contains(&m.name.as_str());
        match m.value.members() {
            Some(inner)
                if !inner.is_empty()
                    && !named
                    && (texts::table(domain).has_keys_under(&names) || separate_keys(&names)) =>
            {
                let mut chain = row.parents;
                chain.push(m);
                walk_keys(inner, &chain, out, domain);
            }
            _ => out.push(row),
        }
    }
}

/// Returns the item ID for a key's row so other items can link to it. `file_key` is the
/// configuration file's path key, and `names` lists the names from the top level down.
pub(super) fn key_item_id(file_key: &str, names: &[&str]) -> String {
    let mut parts = vec!["codexKey", file_key];
    parts.extend(names);
    ids::id('i', &parts)
}

/// Masks secrets in each segment of the key before joining the segments with `.` for display.
fn shown(row: &Row, mask: &Masker) -> String {
    row.path()
        .map(|m| mask.name(m))
        .collect::<Vec<_>>()
        .join(".")
}

/// Splits a configuration file into rows, resolves relative paths from the file's directory, and
/// links items already read for other kinds.
pub(super) fn rows_of_file(
    roots: &Roots,
    folder: &Path,
    id: &str,
    scope: (
        Source,
        ConfigDomain,
        super::LayerKeys,
        Option<&super::merge::Broker>,
    ),
    others: &[&Kind],
    b: &mut Builder,
) -> Vec<Item> {
    let (source, domain, keys, broker) = scope;
    let Some(opened) = b.open(id) else {
        return Vec::new();
    };
    let Some(read) = opened.json() else {
        return Vec::new();
    };
    let places = Places {
        source: Places::project_source(source, id, b),
        roots,
        relative_to: b.project_dir.clone(),
        variables: Vec::new(),
    };
    let mut items = Vec::new();
    for row in rows(read.node, domain) {
        let names = row.names();
        let member = row.member;
        let top = row.top().name.as_str();
        // Read only hook rows from the main checkout. Other keys don't contribute to this project,
        // so skip the files they reference too.
        if keys == super::LayerKeys::MainHooks && !keys.includes(top) {
            continue;
        }
        let item_id = key_item_id(read.key, &names);
        let mut uses = contained::uses(row.top(), domain, others, id, &item_id);
        // Codex passes `notify` arguments to the program as written, without expanding environment
        // variables or plugin placeholders. See
        // <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/hooks/src/registry.rs#L486-L499>.
        if domain == ConfigDomain::Config
            && names == ["notify"]
            && let Json::Array(list) = &member.value.value
        {
            let words: Vec<String> = list
                .iter()
                .map(|arg| read.text(Some(arg)).unwrap_or_default())
                .collect();
            let mut targets =
                command::uses_in_exact(&words, NoShell::Placeholders(&[]), &places, b);
            if let Some(program) = list.first() {
                let script = read.written_argument(Some(&member.value), 1);
                command::locate(&mut targets, &read.written(program), script.as_ref());
            }
            uses.extend(targets);
        }
        // Link keys that specify a file path to that file.
        let file_key = match domain {
            ConfigDomain::Terminal | ConfigDomain::Agent => false,
            ConfigDomain::Config => FILE_KEYS.contains(&top),
            ConfigDomain::Requirements => top == "model_catalog_json",
        };
        if file_key && let Some(written) = member.value.as_str() {
            let shown = read.text(Some(&member.value)).unwrap_or_default();
            uses.push(file_use(roots, folder, written, shown, b));
        }
        items.push(Item {
            id: item_id,
            group: Group::Settings,
            source,
            plugin: None,
            name: shown(&row, &read.mask),
            file: id.to_owned(),
            lines: Some(read.lines_of(member)),
            detail: Detail::ConfigKey(ConfigKey {
                domain,
                doc_key: doc_key(domain, &names, &member.value).map(|key| key.written.clone()),
                documented_below: texts::table(domain).has_keys_under(&names),
                topic: texts::table(domain).topic_of(top).map(str::to_owned),
                value: read.value(&member.value),
                uses,
                // If the project isn't trusted or hooks come from the main checkout,
                // `in_project.rs` substitutes the corresponding reason.
                ignored: (broker
                    .is_some_and(|broker| ignored_in_project(&names, Some(&member.value), broker)))
                .then_some(ConfigIgnored::NotInProject),
            }),
        });
    }
    items
}

/// Returns a reference to the file named by a path setting. `written` is the path as written.
/// Relative paths start at `folder`. Registers an existing file as `Found` and marks an absent file
/// as `Missing`.
fn file_use(roots: &Roots, folder: &Path, written: &str, shown: String, b: &mut Builder) -> Use {
    let path = roots.resolve(written, folder);
    b.watch_file(path.clone());
    let found = paths::real_file(&path).is_some();
    Use {
        problem: None,
        written: None,
        how: UseHow::Select,
        text: shown,
        state: if found {
            UseState::Found
        } else {
            UseState::Missing
        },
        item: None,
        file: found.then(|| b.file(&path)),
    }
}

/// Uses the same grouping as the file rows. Each merged row includes its canonical key path and
/// complete effective value.
pub(super) fn value_rows<'a, 'b>(
    root: &'a super::Value<'b>,
) -> Vec<(Vec<&'b str>, &'a super::Value<'b>)> {
    let mut rows = Vec::new();
    for child in &root.children {
        value_rows_under(child, Vec::new(), &mut rows);
    }
    rows
}

/// Descends into an effective object. Keeps a table of named items on one row and splits other
/// tables by the child keys listed in the official configuration reference.
fn value_rows_under<'a, 'b>(
    value: &'a super::Value<'b>,
    mut names: Vec<&'b str>,
    out: &mut Vec<(Vec<&'b str>, &'a super::Value<'b>)>,
) {
    names.push(value.name());
    let named = names.len() == 1 && NAMED_THINGS.contains(&names[0]);
    if value.node.members().is_some()
        && !value.children.is_empty()
        && !named
        && (texts::SETTINGS.has_keys_under(&names) || separate_keys(&names))
    {
        for child in &value.children {
            value_rows_under(child, names.clone(), out);
        }
    } else {
        out.push((names, value));
    }
}

/// Distinguishes regular bindings from empty lists only for known shortcuts. Environment variables
/// listed by name on separate rows share the description for `set`.
fn doc_key(
    domain: ConfigDomain,
    names: &[&str],
    node: &Node,
) -> Option<&'static crate::catalog::settings::Key> {
    if domain == ConfigDomain::Config
        && let ["tui", "keymap", context, action] = names
    {
        super::values::shortcut_path(context, action)?;
        if matches!(&node.value, Json::Array(values) if values.is_empty()) {
            return texts::table(domain).get("tui.keymap.<context>.<action> = []");
        }
    }
    let path = match names {
        ["shell_environment_policy", "set", _] if domain == ConfigDomain::Config => &names[..2],
        _ => names,
    };
    texts::table(domain).find(path)
}

/// Members of these tables have their own legacy names or project restrictions, so each needs a
/// separate original row and effective value.
fn separate_keys(names: &[&str]) -> bool {
    matches!(
        names,
        ["tui", "effects"] | ["features", "guardianv3"] | ["shell_environment_policy", "set"]
    )
}
