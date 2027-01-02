//! Lists servers provided by the Gateway and nodes separately. Merges definitions of the same
//! server across files before evaluating them. Gateway servers take precedence over plugin servers
//! of the same name.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/mcp-transport-config.ts>
use super::includes::Config;
use super::merged::Node;
use super::problems::Problems;
use super::settings::item;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact};

/// Registers one row per server.
pub(super) fn apply(scan: &mut Discovery<'_>, config: &Config, problems: &Problems) {
    for path in [&["mcp", "servers"][..], &["nodeHost", "mcp", "servers"][..]] {
        register(scan, config, problems, path);
    }
}

/// Reads the same fields for nodes and the Gateway. Only Gateway settings override plugin servers
/// of the same name.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-support.ts#L251>
fn register(scan: &mut Discovery<'_>, config: &Config, problems: &Problems, prefix: &[&str]) {
    let Some(servers) = config.root.at(prefix) else {
        return;
    };
    for (name, server) in servers.members() {
        let written = |key: &str| {
            let text = server.get(key).and_then(Node::text);
            text.is_some_and(|text| !text.trim().is_empty())
        };
        let (state, reason) = if server.get("enabled").and_then(Node::switch) == Some(false) {
            (State::Disabled, Reason::DeclaredHere)
        } else if !written("command") && !written("url") {
            if server.may_change("command") || server.may_change("url") {
                (State::Unconfirmed, Reason::IncompleteSource)
            } else {
                (State::Invalid, Reason::MissingConnection)
            }
        } else {
            (State::Selected, Reason::DeclaredHere)
        };
        let fact = Fact::new(Category::Mcp, name, state, reason, None);
        let mut path = prefix.to_vec();
        path.push(name);
        item(scan, &config.root, problems, &path, server, fact);
    }
}
