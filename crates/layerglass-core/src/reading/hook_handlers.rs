//! Hook handlers follow the structure in the tool's hooks file or settings. Each event contains
//! matcher groups, each with a list of handlers. Claude Code and Codex use the same structure. See
//! "Hook handler fields" at <https://code.claude.com/docs/en/hooks> for Claude Code and "Config
//! shape" at <https://learn.chatgpt.com/docs/hooks> for Codex. Both hook readers use `handlers` to
//! turn an event table into items.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::format::json::{self, Json, Member, Node, Step};
use crate::fs::paths::Roots;
use crate::model::ids;
use crate::model::{
    DefinitionShape, Detail, DiagnosticReason, Group, Hook, HookOff, Item, KindId, Source,
};
use crate::reading::command::{self, NoShell, Places};
use crate::reading::{Builder, Defined, JsonFile};

/// Checks handler configuration structure against each tool's rules.
mod diagnostics;

/// The key for handlers. In settings, `hooks` holds the event table. In each matcher group, `hooks`
/// holds the handler list. Item IDs also use this key.
pub(crate) const HOOKS: &str = "hooks";

/// The character limit for a name in a list row. The detail column shows the full command.
const MAX_NAME: usize = 200;

/// The plugin that supplies a group of handlers.
#[derive(Clone)]
pub(crate) struct PluginOrigin<'a> {
    /// The plugin ID, `<name>@<marketplace>`, used to compute item IDs.
    pub id: &'a str,
    /// The item ID of the plugin's own row. Each handler item records which plugin supplied it.
    pub item: &'a str,
}

/// Distinguishes metadata from events, then applies the event rules to decide whether each matcher
/// group must provide a handler list.
pub(crate) enum Event {
    Metadata,
    Required,
    Optional,
}

/// The source of a group of handlers and the directories available to their commands.
#[derive(Clone)]
pub(crate) struct Origin<'a> {
    /// The tab for these handlers, either Claude Code Hooks or Codex Hooks.
    pub kind: KindId,
    /// Uses the configuration source to decide whether each key denotes an event and whether
    /// matcher groups may omit the list.
    pub event: fn(&str) -> Event,
    /// The fields the tool requires or the reason it can't use this type.
    pub fields: fn(&str) -> Result<&'static [&'static str], DiagnosticReason>,
    /// The source, which can be managed, personal, project, local, or plugin.
    pub source: Source,
    /// The plugin that supplies these handlers, if any.
    pub plugin: Option<PluginOrigin<'a>>,
    /// The `description` alongside the handlers in the hooks file.
    pub description: Option<String>,
    pub variables: Vec<(&'static str, Option<PathBuf>)>,
    /// Which placeholders the tool substitutes itself when passing arguments directly.
    pub exec: NoShell,
}

impl Origin<'_> {
    /// Returns the plugin ID or an empty string if no plugin supplied the handlers.
    fn plugin_id(&self) -> &str {
        self.plugin.as_ref().map_or("", |p| p.id)
    }
}

/// Counts earlier handlers with identical ID components so even exact duplicates get distinct IDs.
/// The key combines the file, event, matcher, and action into a string. The value is the count. The
/// caller creates a fresh map for each file or plugin.
pub(crate) type Repeats = HashMap<String, u32>;

/// Creates one item per handler, visiting events, matcher groups, then handlers. `events` is the
/// event table, such as the value of `hooks` in settings. `at` holds the steps from the file's root
/// to the table, and `read` is the containing file. If an event appears twice, only the last
/// occurrence counts.
pub(crate) fn handlers(
    roots: &Roots,
    read: &JsonFile,
    events: &Node,
    at: &[Step],
    origin: &Origin,
    repeats: &mut Repeats,
    b: &mut Builder,
) -> Vec<Item> {
    let mut out = Vec::new();
    let Some(members) = events.members() else {
        b.definition_issue(
            read,
            at,
            events,
            origin.kind,
            DiagnosticReason::Structure {
                expected: DefinitionShape::Object,
            },
        );
        return out;
    };
    let places = Places {
        source: Places::project_source(origin.source, read.file, b),
        roots,
        relative_to: b.project_dir.clone(),
        variables: origin.variables.clone(),
    };
    for event in json::last_members(members) {
        let rule = (origin.event)(&event.name);
        if matches!(rule, Event::Metadata) {
            continue;
        }
        let mut event_path = at.to_vec();
        event_path.push(Step::Name(event.name.clone()));
        // Each event's value is a list of matcher groups.
        let Json::Array(groups) = &event.value.value else {
            b.definition_issue(
                read,
                &event_path,
                &event.value,
                origin.kind,
                DiagnosticReason::Structure {
                    expected: DefinitionShape::List,
                },
            );
            continue;
        };
        for (g, group) in groups.iter().enumerate() {
            // Each matcher group's `hooks` holds a list of handlers.
            let Some(Json::Array(list)) = group.get(HOOKS).map(|n| &n.value) else {
                let mut at = event_path.clone();
                at.push(Step::Place(g));
                let field = group.get(HOOKS);
                if matches!(rule, Event::Optional) && field.is_none() && group.members().is_some() {
                    continue;
                }
                let reason = if field.is_some() {
                    DiagnosticReason::Structure {
                        expected: DefinitionShape::List,
                    }
                } else {
                    DiagnosticReason::RequiredFields {
                        fields: vec![HOOKS.to_owned()],
                    }
                };
                b.definition_issue(read, &at, field.unwrap_or(group), origin.kind, reason);
                continue;
            };
            for (h, handler) in list.iter().enumerate() {
                // Follow the event name, group index, `hooks`, and handler index from the file's
                // root to this handler.
                let mut here = event_path.clone();
                here.extend([Step::Place(g), Step::Name(HOOKS.to_owned()), Step::Place(h)]);
                let spot = Spot {
                    group_index: g as u32,
                    handler_index: h as u32,
                    event,
                    group,
                    handler,
                    path: here,
                };
                out.push(item(&places, read, &spot, origin, repeats, b));
            }
        }
    }
    out
}

/// Records the handler's event, matcher group, and path in the source.
struct Spot<'n> {
    /// The array indices of the matcher group and handler in the file.
    group_index: u32,
    /// The handler's index within the matcher group.
    handler_index: u32,
    event: &'n Member,
    group: &'n Node,
    handler: &'n Node,
    /// The steps from the file's root to the handler.
    path: Vec<Step>,
}

/// Returns what the handler runs and the field that specifies it, according to `type`. For `http`,
/// the value is `url`. For `mcp_tool`, it's the server and tool names. Both `prompt` and `agent`
/// use `prompt`. For `command` and `process`, an `args` array keeps the program and arguments
/// separate so order and empty values can be checked against the configuration. Otherwise the
/// command appears as written. Unknown types have no action. All returned text has secrets masked,
/// and field names are static.
pub(crate) fn runs(
    read: &JsonFile,
    handler: &Node,
    kind: &str,
    args: Option<&Node>,
) -> (String, &'static str) {
    // Read a string field, falling back to an empty string if it's absent.
    let text = |name: &str| read.text(handler.get(name)).unwrap_or_default();
    match kind {
        "http" => (text("url"), "url"),
        "mcp_tool" => (format!("{} {}", text("server"), text("tool")), "server"),
        "prompt" | "agent" => (text("prompt"), "prompt"),
        "command" | "process" => {
            let program = text("command");
            let Some(Json::Array(args)) = args.map(|a| &a.value) else {
                return (program, "command");
            };
            let args = args.iter().map(|arg| {
                read.text(Some(arg)).map_or_else(
                    || read.mask.raw(arg),
                    |value| serde_json::Value::String(value).to_string(),
                )
            });
            let words = std::iter::once(serde_json::Value::String(program).to_string())
                .chain(args)
                .collect::<Vec<_>>()
                .join(", ");
            (format!("[{words}]"), "command")
        }
        _ => (String::new(), "type"),
    }
}

/// Turns one handler into an item. Computes a stable ID, records its location for the line marker
/// in the full file view, finds files its command uses, and lists the remaining fields.
fn item(
    places: &Places,
    read: &JsonFile,
    spot: &Spot,
    origin: &Origin,
    repeats: &mut Repeats,
    b: &mut Builder,
) -> Item {
    let handler = spot.handler;
    // Keep the required type as written. All fields remain visible even if the type is missing or
    // unknown.
    let kind = read.text(handler.get("type")).unwrap_or_default();
    let valid = matches!(
        kind.as_str(),
        "command" | "http" | "mcp_tool" | "prompt" | "agent"
    );
    let (text, main) = runs(read, handler, &kind, handler.get("args"));
    let event = read.mask.name(spot.event);
    let matcher = read.text(spot.group.get("matcher"));
    // Leave the file position out of the ID so moving a hook doesn't change its identity.
    // Distinguish identical handlers by the number of earlier copies. Separate the parts with `\0`.
    let key = format!(
        "{}\0{event}\0{}\0{kind}\0{text}",
        read.key,
        matcher.as_deref().unwrap_or("")
    );
    // The first occurrence starts at 0.
    let nth = repeats.entry(key).or_insert(0);
    let id = ids::id(
        'i',
        &[
            HOOKS,
            origin.plugin_id(),
            read.key,
            &event,
            matcher.as_deref().unwrap_or(""),
            &kind,
            &text,
            &nth.to_string(),
        ],
    );
    *nth += 1;
    // In the full file view, mark the item on the field that specifies what runs.
    let mut path = spot.path.clone();
    if handler.get(main).is_some() {
        path.push(Step::Name(main.to_owned()));
    }
    b.define(read.file, Defined::entry(path, id.clone(), origin.kind));
    // Look for file references only in commands.
    let mut uses = if kind == "command" {
        match handler.get("args").map(|a| &a.value) {
            // With `args`, pass the program and arguments word by word without a shell. See "Exec
            // form and shell form" at https://code.claude.com/docs/en/hooks.
            Some(Json::Array(args)) => {
                let mut words = vec![read.text(handler.get("command")).unwrap_or_default()];
                words.extend(
                    args.iter()
                        .map(|arg| read.text(Some(arg)).unwrap_or_default()),
                );
                command::uses_in_exact(&words, origin.exec, places, b)
            }
            // Without `args`, the shell reads the entire command.
            _ => command::uses_in_shell(&text, places, b),
        }
    } else {
        Vec::new()
    };
    if let Some(command) = handler.get("command") {
        let script = read.written_argument(handler.get("args"), 0);
        command::locate(&mut uses, &read.written(command), script.as_ref());
    }
    let definition = ids::id('d', &[read.key, &format!("{:?}", spot.path)]);
    let diagnostic = diagnostics::definition(definition.clone(), read, handler, origin);
    // Skip fields already covered and the field that specifies what runs.
    let skip: &[&str] = match kind.as_str() {
        "command" => &["type", "command", "args"],
        "http" => &["type", "url"],
        "mcp_tool" => &["type", "server", "tool"],
        "prompt" | "agent" => &["type", "prompt"],
        _ => &[],
    };
    let title = if text.is_empty() {
        if kind.is_empty() { &event } else { &kind }
    } else {
        &text
    };
    Item {
        id,
        group: Group::Plain,
        source: origin.source,
        plugin: origin.plugin.as_ref().map(|p| p.item.to_owned()),
        // The first line of the action, limited to `MAX_NAME` characters.
        name: title
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(MAX_NAME)
            .collect(),
        file: read.file.to_owned(),
        // The lines spanned by the entire handler.
        lines: Some(read.lines_of_node(handler)),
        detail: Detail::Hook(Hook {
            group_index: spot.group_index,
            handler_index: spot.handler_index,
            definition,
            diagnostic,
            event,
            matcher,
            handler: kind,
            runs: text,
            description: origin.description.clone(),
            context: None,
            fields: read.fields(handler, skip),
            uses,
            // For valid types, each reader goes on to check the settings switches.
            off: (!valid).then_some(HookOff::InvalidType),
        }),
    }
}
