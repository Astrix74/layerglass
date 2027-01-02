//! MCP servers in plugins have fully qualified names of the form `plugin:name:server`. They can
//! appear in `.mcp.json`, files the manifest specifies, or the manifest's own `mcpServers`. Later
//! declarations replace earlier ones with the same name. An invalid declaration, a disabled server,
//! or a missing option affects only that server.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/mcp.ts>
/// Checks whether variables in server declarations can be resolved.
mod variables;

use self::variables::{Missing, Variables};
use super::super::configs::Loaded;
use super::super::plugins::{Plugin, Plugins, Verdict, Written, location};
use super::super::rules::read;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{
    At, Discovery, Fact,
    json::{Document, pointer},
    mcp::{Decision, Entry, Servers},
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// The key that holds server declarations. A standalone file can omit it and list servers directly.
const SERVERS: &str = "mcpServers";

/// Registers servers from all plugins. Later plugins take precedence over earlier ones. Servers
/// from configuration files come last.
pub(super) fn apply(servers: &mut Servers, scan: &mut Discovery<'_>, plugins: &Plugins) {
    for plugin in &plugins.list {
        let mut sources = Vec::new();
        for written in &plugin.servers {
            let (file, found) = match written {
                Written::Inline(at) => (plugin.file, renamed(plugin, &plugin.manifest, at)),
                Written::File(file) => match read(scan, *file) {
                    Loaded::Used(doc) => (*file, renamed(plugin, &doc, "")),
                    _ => continue,
                },
            };
            match found {
                Ok(doc) => sources.push((file, doc)),
                Err(location) => {
                    let (state, reason) = (State::Invalid, Reason::InvalidDeclaration);
                    let fact = Fact::new(Category::Mcp, SERVERS, state, reason, location);
                    scan.record(file, fact);
                }
            }
        }
        // Within a plugin, resolve duplicate server names before validation. An invalid later
        // declaration doesn't cause a fallback to the earlier one.
        let mut last: HashMap<String, usize> = HashMap::new();
        for (n, (_, doc)) in sources.iter().enumerate() {
            let usable = doc.iter().filter(|(_, (node, _))| node.is_object());
            last.extend(usable.map(|(name, _)| (name.clone(), n)));
        }
        let official = plugins.official_cua(plugin.file);
        let variables = Variables::new(plugin);
        for (n, (file, doc)) in sources.iter().enumerate() {
            let entries = doc
                .iter()
                .map(|(name, (node, at))| (name, node, at.clone()));
            servers.entries(scan, *file, entries, |_, scan, entry| {
                let replaced = last.get(entry.name).filter(|&&other| other != n);
                let replaced = replaced.map(|&other| sources[other].0);
                decide(scan, &entry, plugin, &variables, replaced, official)
            });
        }
    }
}

/// Expands the server names from one source to their full names and preserves their original
/// locations. Returns the error location if the source isn't an object.
fn renamed(plugin: &Plugin, doc: &Document, at: &str) -> Result<BTreeMap<String, (Value, At)>, At> {
    let start = doc.data.pointer(at).filter(|value| value.is_object());
    let start = start.ok_or_else(|| location(doc, at))?;
    let (at, entries) = match start.get(SERVERS).and_then(Value::as_object) {
        Some(entries) => (format!("{at}{}", pointer(&[SERVERS])), Some(entries)),
        None => (at.to_owned(), start.as_object()),
    };
    let mut servers = BTreeMap::new();
    for (name, node) in entries.into_iter().flatten() {
        let full = format!("plugin:{}:{name}", plugin.name);
        let place = location(doc, &format!("{at}{}", pointer(&[name])));
        servers.insert(full, (node.clone(), place));
    }
    Ok(servers)
}

/// Determines the status of one server. `replaced` identifies the file in the same plugin that
/// overrides it. Registers disabled servers directly without comparing names.
fn decide(
    scan: &mut Discovery<'_>,
    entry: &Entry<'_>,
    plugin: &Plugin,
    variables: &Variables<'_>,
    replaced: Option<usize>,
    official: bool,
) -> Option<Decision> {
    let missing = match check(entry.node, variables) {
        Ok(missing) => missing,
        Err(()) => return Some(decision(State::Invalid, Reason::InvalidDeclaration, false)),
    };
    let verdict: Option<Verdict> = if let Some(file) = replaced {
        Some((State::Overridden, Reason::HigherPriority, Some(file)))
    } else if plugin.closed.is_some() {
        plugin.closed
    } else if entry.node.get("enabled") == Some(&Value::Bool(false)) {
        Some((State::Disabled, Reason::DeclaredHere, None))
    } else if missing == Some(Missing::Option) {
        Some((State::Disabled, Reason::OptionRequired, None))
    } else {
        None
    };
    if let Some((state, reason, related)) = verdict {
        let mut fact = Fact::new(Category::Mcp, entry.name, state, reason, entry.at.clone());
        let related = related.filter(|&other| other != entry.file);
        fact.related = related.map(|other| other as u32);
        scan.record(entry.file, fact);
        return None;
    }
    if super::server::retired(entry.name, entry.node, Some(official)) {
        return Some(decision(State::Disabled, Reason::NotRead, true));
    }
    Some(match missing {
        // Only after ZCode starts can we tell whether environment variables and encrypted options
        // have values.
        Some(_) => decision(State::Unconfirmed, Reason::RuntimeRequired, true),
        None => decision(State::Selected, Reason::DeclaredHere, true),
    })
}

/// A decision used to compare servers with the same name.
fn decision(state: State, reason: Reason, valid: bool) -> Decision {
    Decision {
        state,
        reason,
        valid,
        enabled: true,
        inherited: false,
        uncertain: state == State::Unconfirmed,
    }
}

/// Validates the declaration and reports any missing values. When the type is omitted, ZCode infers
/// a local process if there's a command and a network address otherwise.
fn check(node: &Value, variables: &Variables<'_>) -> Result<Option<Missing>, ()> {
    let node = node.as_object().ok_or(())?;
    let text = |key: &str| node.get(key).and_then(Value::as_str);
    let filled = |key: &str| text(key).filter(|text| !text.is_empty()).ok_or(());
    let kind = text("type").unwrap_or(if text("command").is_some() {
        "stdio"
    } else {
        "http"
    });
    // Track whether each string can contain private values. Commands and addresses can't because
    // they're displayed.
    let mut parts: Vec<(&str, bool)> = Vec::new();
    let texts = |key: &str| {
        let values = node.get(key).and_then(Value::as_object);
        values
            .into_iter()
            .flatten()
            .filter_map(|(_, value)| value.as_str())
    };
    match kind {
        "stdio" => {
            parts.push((filled("command")?, false));
            let args = node.get("args").and_then(Value::as_array);
            let args = args.into_iter().flatten().filter_map(Value::as_str);
            parts.extend(args.map(|arg| (arg, false)));
            parts.extend(text("cwd").map(|cwd| (cwd, false)));
            parts.extend(texts("env").map(|value| (value, true)));
        }
        "http" | "sse" => {
            parts.push((filled("url")?, false));
            parts.extend(texts("headers").map(|value| (value, true)));
            if let Some(oauth) = node.get("oauth").and_then(Value::as_object) {
                let text = |key: &str| oauth.get(key).and_then(Value::as_str);
                let required = match text("type") {
                    Some("client_credentials") => ["clientId", "clientSecret"].as_slice(),
                    Some("authorization_code") => &[],
                    _ => return Err(()),
                };
                if required
                    .iter()
                    .any(|key| text(key).is_none_or(str::is_empty))
                {
                    return Err(());
                }
                let fields = ["clientId", "clientName", "redirectPath", "scope"];
                parts.extend(fields.iter().filter_map(|key| Some((text(key)?, false))));
                parts.extend(text("clientSecret").map(|secret| (secret, true)));
            }
        }
        _ => return Err(()),
    }
    let mut missing = None;
    for (text, private) in parts {
        // A missing option always makes the server unusable, so it takes precedence over a value
        // whose presence is unknown.
        missing = missing.max(variables.missing(text, private)?);
    }
    Ok(missing)
}
