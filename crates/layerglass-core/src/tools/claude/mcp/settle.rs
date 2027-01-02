//! Determines which servers connect (see "Scope hierarchy and precedence" in mcp and "Provide
//! servers through managed settings" in managed-mcp). For matching names, local servers take
//! precedence over project servers, then personal servers. Plugin server names include the plugin
//! name, so comparisons use destinations. A plugin server duplicates a higher-priority server if
//! their URLs or commands match. Valid managed definitions retain priority by name and destination
//! even when policy disables them. Other disabled servers drop out of the comparison. This is an
//! assumption because the documentation doesn't address servers awaiting approval. When two plugin
//! servers share a destination, the first loaded wins. This is also an assumption because the
//! documentation covers only comparisons with higher-priority sources.
//!
//! After reading all servers, `mcp/mod.rs` for the tool page and `mcp/in_project.rs` for the
//! project page both call `settle` to apply the same rules.
//!
//! See <https://code.claude.com/docs/en/mcp> ("Scope hierarchy and precedence") and
//! <https://code.claude.com/docs/en/managed-mcp> ("Provide servers through managed settings").

use crate::model::{Detail, Item, McpOff, McpServer, Source};
use crate::redact::MASK;

/// Returns the item's MCP server or `None` for other kinds of items.
fn server_of(item: &Item) -> Option<&McpServer> {
    match &item.detail {
        Detail::McpServer(server) => Some(server),
        _ => None,
    }
}

/// Priority for name comparisons. Lower numbers win. Managed servers come first, followed by local,
/// project, and personal servers. Plugins and other sources that skip name comparisons get `None`.
fn rank(source: Source) -> Option<u8> {
    match source {
        Source::Managed => Some(0),
        Source::Local => Some(1),
        Source::Project => Some(2),
        Source::User => Some(3),
        _ => None,
    }
}

/// Returns a comparison key for the server's destination, using the URL if present or the command
/// otherwise. URL differences in scheme or host case, an explicit default port, and a trailing
/// slash don't count. The key is for comparison only and never appears in the interface.
///
/// The report already masks secrets in URLs and commands. Different secrets produce identical
/// masks, so a masked destination returns `None` and never counts as a duplicate.
fn endpoint(server: &McpServer) -> Option<String> {
    let written = server.url.as_ref().or(server.command.as_ref())?;
    if written.contains(MASK) {
        return None;
    }
    let Some(url) = &server.url else {
        return server.command.clone();
    };
    // Compare URLs without `://` as written.
    let Some((scheme, rest)) = url.split_once("://") else {
        return Some(url.clone());
    };
    let scheme = scheme.to_lowercase();
    // Separate `user@host` from the path. Preserve the username and lowercase only the host.
    let (authority, tail) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let (path, suffix) = tail.split_at(tail.find(['?', '#']).unwrap_or(tail.len()));
    let (user, host) = authority
        .rsplit_once('@')
        .map_or(("", authority), |(user, host)| (user, host));
    let host = host.to_lowercase();
    // Remove the scheme's default port.
    let default_port = match scheme.as_str() {
        "https" | "wss" => ":443",
        "http" | "ws" => ":80",
        _ => "",
    };
    let host = match default_port {
        "" => host.as_str(),
        port => host.strip_suffix(port).unwrap_or(&host),
    };
    let path = path.trim_end_matches('/');
    Some(format!("{scheme}://{user}@{host}{path}{suffix}"))
}

/// A server's identity for precedence comparisons. Ordinary servers must be able to load. Managed
/// definitions retain priority even when policy disables them.
struct ServerIdentity {
    name: String,
    /// Priority for name comparisons (see `rank`). Plugins have `None`.
    rank: Option<u8>,
    /// The destination (see `endpoint`).
    endpoint: Option<String>,
}

/// These variables in plugin commands expand to directories specific to each plugin (see
/// "Environment variables" in plugins-reference). Identical commands that use them can therefore
/// reach different destinations.
const PLUGIN_FOLDERS: [&str; 2] = ["${CLAUDE_PLUGIN_ROOT}", "${CLAUDE_PLUGIN_DATA}"];

/// Whether a managed definition retains priority. Structurally invalid entries drop out of the
/// comparison. Other managed definitions still go through list filtering before lower-priority
/// sources.
pub(super) fn managed_definition(item: &Item) -> bool {
    item.source == Source::Managed
        && server_of(item).is_some_and(|server| {
            !matches!(
                server.off,
                Some(McpOff::UrlWithoutType | McpOff::InvalidManaged)
            )
        })
}

/// The identity used to resolve conflicts by name or destination. Even when policy disables a
/// managed definition, it still overrides lower-priority definitions with the same name.
fn identity(item: &Item) -> Option<ServerIdentity> {
    let server = server_of(item)?;
    // Include the plugin in comparisons when commands use plugin directory variables. Identical
    // commands in two plugins refer to each plugin's own files.
    let endpoint = endpoint(server).map(|written| match &item.plugin {
        Some(plugin) if PLUGIN_FOLDERS.iter().any(|v| written.contains(v)) => {
            format!("{written} [{plugin}]")
        }
        _ => written,
    });
    (server.off.is_none() || managed_definition(item)).then(|| ServerIdentity {
        name: item.name.clone(),
        rank: rank(item.source),
        endpoint,
    })
}

/// Marks overridden servers and preserves existing reasons for disabling them. Selects the
/// highest-priority definitions by name, then compares each plugin server's destination with those
/// of the selected definitions and earlier plugins.
pub(super) fn settle(items: &mut [Item]) {
    // First compare loadable ordinary servers and structurally valid managed definitions by name.
    let by_name: Vec<ServerIdentity> = items
        .iter()
        .filter_map(identity)
        .filter(|e| e.rank.is_some())
        .collect();
    for item in items.iter_mut() {
        // Skip name comparisons for plugins.
        let Some(mine) = rank(item.source) else {
            continue;
        };
        // The higher-priority definition claims the name.
        let winner = by_name
            .iter()
            .filter(|e| e.name == item.name && e.rank.is_some_and(|theirs| theirs < mine))
            .min_by_key(|entry| entry.rank);
        if let Detail::McpServer(server) = &mut item.detail
            && server.off.is_none()
            && let Some(winner) = winner
        {
            server.off = Some(if winner.rank == Some(0) {
                McpOff::Replaced
            } else {
                McpOff::Overridden
            });
        }
    }
    // Next compare plugins by destination. Managed definitions retain priority.
    let mut above: Vec<ServerIdentity> = items
        .iter()
        .filter_map(identity)
        .filter(|e| e.rank.is_some())
        .collect();
    for item in items.iter_mut() {
        if rank(item.source).is_some() {
            continue;
        }
        let Some(mine) = identity(item) else {
            continue;
        };
        // Treat two servers as identical only if both destinations are known and match.
        let same = |e: &&ServerIdentity| mine.endpoint.is_some() && e.endpoint == mine.endpoint;
        let off = above.iter().find(same).map(|e| {
            // The reason specific to managed servers explains this case more clearly.
            if e.rank == Some(0) {
                McpOff::Replaced
            } else {
                McpOff::Overridden
            }
        });
        match (&mut item.detail, off) {
            (Detail::McpServer(server), Some(off)) => server.off = Some(off),
            // Keep this plugin server for comparison with later plugins.
            _ => above.push(mine),
        }
    }
}
