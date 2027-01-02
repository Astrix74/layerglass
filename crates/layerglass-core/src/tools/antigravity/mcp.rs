//! MCP servers are declared under `mcpServers` in `mcp_config.json`. When personal and project
//! files declare servers with the same name, the one already running keeps the name. The files
//! alone can't tell us which one that is. Plugin server names include the plugin name to avoid
//! conflicts. See <https://antigravity.google/docs/mcp/> and
//! <https://antigravity.google/docs/settings/>.
use super::sources::Sources;
use super::standing::Standing;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact, declarations::Origin, mcp::address};
use serde_json::Value;
use std::collections::BTreeMap;

const SERVERS: &str = "mcpServers";

/// Registers one row per server before comparing servers with the same name.
pub(super) fn apply(scan: &mut Discovery<'_>, sources: &Sources, standing: &Standing) {
    let mut groups: BTreeMap<String, Vec<Origin>> = BTreeMap::new();
    // Unreadable files may contain servers with the same name.
    let mut unread = None;
    for (shared, overlay) in &sources.servers {
        let file = shared.file;
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
            unread = unread.or(Some(file));
            continue;
        }
        if scan.source(file).is_some_and(|raw| raw.trim().is_empty()) {
            let name = Category::Mcp.key();
            let fact = Fact::new(Category::Mcp, name, State::Disabled, Reason::Empty, None);
            scan.record(file, fact);
            continue;
        }
        let Some(doc) = scan.json(file) else {
            unread = unread.or(Some(file));
            continue;
        };
        let Some(servers) = doc.data.get(SERVERS) else {
            continue;
        };
        let Some(servers) = servers.as_object() else {
            let location = doc.at(&[SERVERS]);
            let fact = Fact::new(
                Category::Mcp,
                SERVERS,
                State::Invalid,
                Reason::InvalidDeclaration,
                location,
            );
            scan.record(file, fact);
            continue;
        };
        let extra = overlay.map(|file| (file, scan.json(file)));
        for (key, server) in servers {
            let name = match &shared.plugin {
                Some((plugin, _)) => format!("{plugin}_{key}"),
                None => key.clone(),
            };
            let location = doc.at(&[SERVERS, key]);
            let mut fact = Fact::new(
                Category::Mcp,
                &name,
                State::Selected,
                Reason::DeclaredHere,
                location,
            );
            // The connection comes from mcp.json. Dedicated configuration can only supplement a
            // previously declared server of the same name with fields such as whether it's enabled.
            // See <https://antigravity.google/docs/build-plugins/>.
            let patch = extra
                .as_ref()
                .and_then(|(_, doc)| doc.as_ref()?.data.get(SERVERS)?.get(key));
            let disabled = patch.and_then(|p| p.get("disabled"));
            judge(&mut fact, server, disabled);
            if let Some((source, doc)) = &extra {
                if doc.is_none() && fact.state == State::Selected {
                    fact.set(State::Unconfirmed, Reason::IncompleteSource, Some(*source));
                } else if disabled == Some(&Value::Bool(true)) {
                    fact.set(State::Disabled, Reason::SwitchedOff, Some(*source));
                } else if patch.is_some() && fact.state == State::Selected {
                    fact.set(State::Selected, Reason::Merged, Some(*source));
                }
            }
            if fact.state == State::Selected {
                standing.document(&mut fact, shared);
            }
            let competes = matches!(fact.state, State::Selected | State::Unconfirmed);
            let Some(at) = scan.record(file, fact) else {
                return;
            };
            if competes {
                groups.entry(name).or_default().push(at);
            }
        }
    }
    for group in groups.values() {
        if let [only] = group[..] {
            if let Some(file) = unread
                && scan.fact(only).state == State::Selected
            {
                scan.fact(only)
                    .set(State::Unconfirmed, Reason::IncompleteSource, Some(file));
            }
            continue;
        }
        for (n, &at) in group.iter().enumerate() {
            let other = group[usize::from(n == 0)].file;
            scan.fact(at)
                .set(State::Unconfirmed, Reason::RuntimeRequired, Some(other));
        }
    }
}

/// Checks how a server connects and whether it's disabled. A declaration can specify either a
/// command or an address. Support for `httpUrl` and `sseUrl` has ended.
fn judge(fact: &mut Fact, server: &Value, disabled: Option<&Value>) {
    let command = address(server, "command");
    let remote = address(server, "serverUrl") || address(server, "url");
    match disabled.or_else(|| server.get("disabled")) {
        Some(Value::Bool(true)) => fact.set(State::Disabled, Reason::DeclaredHere, None),
        Some(Value::Bool(false)) | None if !command && !remote => {
            fact.set(State::Invalid, Reason::MissingConnection, None);
        }
        Some(Value::Bool(false)) | None if command && remote => {
            // The documentation requires exactly one and doesn't say which takes precedence if both
            // are present.
            fact.set(State::Unconfirmed, Reason::InvalidDeclaration, None);
        }
        Some(Value::Bool(false)) | None => {}
        Some(_) => fact.set(State::Invalid, Reason::InvalidDeclaration, None),
    }
}
