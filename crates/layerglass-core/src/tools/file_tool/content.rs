//! Reads items at the source locations recorded by the rules. The list already shows names and
//! descriptions, so the detail view adds only the remaining fields.
use super::ServerKeys;
use crate::catalog::settings::{Key, SettingsTable};
use crate::format::json::Step;
use crate::model::{
    ConfigDomain, Declaration, FieldOwner, KindId, Shape, ToolId, Value,
    declaration::{Category, Content, SettingContent},
};
use crate::reading::{Defined, DocumentedKey, JsonFile};
use crate::sources::{At, Fact};

/// Reads manifests and front matter from the root and configuration declarations from their own
/// keys or list entries.
pub(super) fn fill(
    row: &mut Declaration,
    name: &str,
    file: Category,
    fact: &Fact,
    read: &JsonFile<'_>,
    server_keys: &ServerKeys,
) {
    let owner = owner(row.category);
    match &fact.at {
        At::Path(path) => {
            let path = if row.category == Category::Hooks {
                super::hook::action_path(path)
            } else {
                path.as_slice()
            };
            let Some(node) = read.node.at(path) else {
                return;
            };
            match (owner, node.members()) {
                (Some(FieldOwner::McpServer), Some(_)) => {
                    let (server, fields) = server_keys.read(read, node);
                    row.content = Some(Content::Server(server));
                    row.fields = fields;
                }
                (Some(FieldOwner::Provider), Some(_)) => {
                    row.content = Some(value(row, file, fact, path, read.scalar(node)));
                    row.fields = read.fields(node, &[]);
                }
                (Some(FieldOwner::Hook), Some(_))
                    if matches!(path.last(), Some(Step::Place(_))) =>
                {
                    let (hook, fields) = super::hook::read(read, path, node);
                    row.content = Some(Content::Hook(hook));
                    row.fields = fields;
                }
                (Some(_), Some(_)) => row.fields = read.fields(node, &[]),
                _ => row.content = Some(value(row, file, fact, path, read.value(node))),
            }
        }
        _ if row.category == file
            && file.is_file()
            && !matches!(file, Category::Instructions | Category::SystemPrompt) =>
        {
            row.fields = read.fields(read.node, &[]);
        }
        _ => return,
    }
    row.owner = owner;
    row.fields.retain(|field| match field.name.as_str() {
        "name" => field.value.shape != Shape::String || field.value.text != name,
        "description" => row.description.is_none(),
        _ => true,
    });
}

/// Finds catalog entries for a setting key and its ancestors so the source view can show
/// descriptions beside the keys. Skips a key when the documentation lists only its children to
/// avoid labeling it undocumented. Ancestors have no items of their own and also go unmarked when
/// they share a line with a child.
pub(super) fn documented_keys(
    tool: ToolId,
    file: Category,
    fact: &Fact,
    read: &JsonFile<'_>,
    item: &str,
) -> Vec<Defined> {
    let At::Path(path) = &fact.at else {
        return Vec::new();
    };
    let (_, Some(table)) = table(tool, file) else {
        return Vec::new();
    };
    let line = |path: &[Step]| Some(read.line(read.node.member_at(path)?.name_at.start));
    let mut names = names(fact, path);
    let mut found = Vec::new();
    let mut below = None;
    let doc = table.find(&names);
    if doc.is_some() || !table.has_keys_under(&names) {
        below = line(path);
        found.push(Defined {
            path: path.clone(),
            item: Some(item.to_owned()),
            kind: KindId::Settings,
            doc: doc.map(documented),
        });
    }
    for depth in (1..path.len()).rev() {
        if matches!(path[depth], Step::Name(_)) {
            names.pop();
        }
        let above = &path[..depth];
        let at = line(above);
        if let Some(doc) = table.find(&names)
            && at.is_some()
            && at != below
        {
            below = at;
            found.push(Defined {
                path: above.to_vec(),
                item: None,
                kind: KindId::Settings,
                doc: Some(documented(doc)),
            });
        }
    }
    found
}

/// The documented spelling and description used in the annotation.
fn documented(key: &'static Key) -> DocumentedKey {
    DocumentedKey {
        written: &key.written,
        sentence: &key.sentence,
    }
}

/// The catalog to consult for setting keys in this file.
fn table(tool: ToolId, file: Category) -> (ConfigDomain, Option<&'static SettingsTable>) {
    let domain = match file {
        Category::TerminalSettings => ConfigDomain::Terminal,
        Category::AgentSettings => ConfigDomain::Agent,
        Category::Permissions => ConfigDomain::Requirements,
        _ => ConfigDomain::Config,
    };
    let table = (file.group() == KindId::Settings)
        .then(|| tool.settings_table(domain))
        .flatten();
    (domain, table)
}

/// The name segments for a catalog lookup. List entries use the list's key. Aliases and split files
/// use the full names supplied by the rules.
fn names<'a>(fact: &'a Fact, path: &'a [Step]) -> Vec<&'a str> {
    match &fact.documented {
        Some(keys) => keys.iter().map(String::as_str).collect(),
        None => path
            .iter()
            .filter_map(|step| match step {
                Step::Name(name) => Some(name.as_str()),
                Step::Place(_) => None,
            })
            .collect(),
    }
}

/// Attaches the catalog key and group to settings and returns other item values unchanged.
fn value(row: &Declaration, file: Category, fact: &Fact, path: &[Step], value: Value) -> Content {
    let (domain, table) = table(row.tool, file);
    let names = names(fact, path);
    let key = table.and_then(|t| t.find(&names));
    if row.category.group() != KindId::Settings && key.is_none() {
        return Content::Value(value);
    }
    let topic = key
        .and_then(|k| k.topic.clone())
        .or_else(|| table?.topic_of(names.first()?).map(str::to_owned));
    Content::Setting(SettingContent {
        domain,
        doc_key: key.map(|k| k.written.clone()),
        documented_below: key.is_none() && table.is_some_and(|t| t.has_keys_under(&names)),
        topic,
        value,
    })
}

/// The group that describes fields for this kind of item.
fn owner(kind: Category) -> Option<FieldOwner> {
    Some(match kind {
        Category::Skills => FieldOwner::Skill,
        Category::Commands => FieldOwner::Command,
        Category::Agents => FieldOwner::Subagent,
        Category::Hooks => FieldOwner::Hook,
        Category::LanguageServers => FieldOwner::LanguageServer,
        Category::Plugins | Category::Extensions => FieldOwner::Plugin,
        Category::Mcp => FieldOwner::McpServer,
        Category::Providers => FieldOwner::Provider,
        _ => return None,
    })
}
