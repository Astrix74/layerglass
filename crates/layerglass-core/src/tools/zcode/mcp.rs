//! Sessions load plugins first, then project configurations from farthest to nearest. Personal
//! configuration then overrides MCP servers of the same name.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/app/dynamic-mcp-config.ts#L32-L51>
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/mcp/config-loader.ts#L60-L87>
/// Servers supplied by plugins.
mod provided;

use super::configs::{self, Config, Loaded, Place};
use super::directories::Sources;
use super::server;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{
    Discovery, Fact,
    json::Document,
    mcp::{Decision, Servers},
};

/// The path to servers in ZCode's native configuration.
const NATIVE: &str = "/mcp/servers";
const COMPATIBLE: &str = "/mcpServers";

/// Gaps in project configuration don't affect personal servers. A compatibility file supplements
/// only its own level and only when the corresponding configuration has no valid servers.
pub(super) fn apply(scan: &mut Discovery<'_>, sources: &Sources) {
    let mut servers = Servers::default();
    servers.drops_invalid = true;
    servers.user_first = true;
    provided::apply(&mut servers, scan, &sources.plugins);
    let mut current = None;
    for config in &sources.project {
        native(&mut servers, scan, config, true);
        if config.place == Place::Current {
            current = Some(config);
        }
    }
    if let Some(file) = sources.project_mcp {
        compatible(&mut servers, scan, current, file, true);
    }
    let personal = sources.personal.as_ref();
    if let Some(config) = personal {
        native(&mut servers, scan, config, false);
    }
    if let Some(file) = sources.personal_mcp {
        compatible(&mut servers, scan, personal, file, false);
    }
    servers.finish(scan);
}

/// Uses a server list only if the entire configuration passes validation.
fn native(servers: &mut Servers, scan: &mut Discovery<'_>, config: &Config, project: bool) {
    if config.unknown() {
        servers.missing = Some(config.file);
    }
    if let Some(doc) = config.used() {
        group(servers, scan, config.file, doc, NATIVE, project, false);
    }
}

/// Reads the compatibility configuration at the same location. When the native list is usable,
/// identifies it as the overriding source.
fn compatible(
    servers: &mut Servers,
    scan: &mut Discovery<'_>,
    config: Option<&Config>,
    file: usize,
    project: bool,
) {
    if let Some(config) = config
        && config
            .used()
            .and_then(|doc| doc.data.pointer(NATIVE))
            .and_then(serde_json::Value::as_object)
            .is_some_and(|entries| entries.values().any(|node| server::check(node).valid))
    {
        scan.catalog.files[file].shadowed_by = Some(scan.catalog.files[config.file].path.clone());
        let mut fact = Fact::new(
            Category::Mcp,
            Category::Mcp.key(),
            State::Overridden,
            Reason::IgnoredCompatibilityFile,
            None,
        );
        fact.related = Some(config.file as u32);
        scan.record(file, fact);
        return;
    }
    if scan.catalog.files[file].problem.is_some() {
        scan.incomplete_source(file);
        servers.missing = Some(file);
    } else if let Loaded::Used(doc) = configs::json(scan, file) {
        group(
            servers,
            scan,
            file,
            &doc,
            COMPATIBLE,
            project,
            config.is_some_and(Config::unknown),
        );
    }
}

/// Invalid declarations don't override servers with the same name. Project declarations require
/// trust. Disabled items still take part in the comparison.
fn group(
    servers: &mut Servers,
    scan: &mut Discovery<'_>,
    file: usize,
    doc: &Document,
    pointer: &str,
    project: bool,
    uncertain: bool,
) {
    servers.group(scan, file, doc, pointer, None, |_, _, entry| {
        let check = server::check(entry.node);
        let retired = server::retired(entry.name, entry.node, None);
        let (state, reason) = if uncertain {
            (State::Unconfirmed, Reason::IncompleteSource)
        } else if retired {
            (State::Disabled, Reason::NotRead)
        } else if project && check.enabled {
            (State::Unconfirmed, Reason::TrustRequired)
        } else {
            (State::Selected, Reason::DeclaredHere)
        };
        Some(Decision {
            state,
            reason,
            valid: check.valid,
            enabled: check.enabled && !retired,
            inherited: false,
            uncertain,
        })
    });
}
