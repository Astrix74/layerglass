//! Checks compatibility only for known versions and strictly validated manifest objects. See
//! <https://code.claude.com/docs/en/plugins/manifest-reference>.
use crate::format::json::{Json, Node};
use crate::model::PluginState;
use semver::{Version, VersionReq};

/// Newer versions may already accept new fields. When the version is unknown, the plugin also keeps
/// its original enabled state.
pub(super) fn state(node: &Node, installed: Option<&str>) -> PluginState {
    let Some(version) = installed.and_then(|s| Version::parse(s.trim_start_matches('v')).ok())
    else {
        return PluginState::On;
    };
    if version <= Version::new(2, 1, 358) && invalid(node) {
        return PluginState::Invalid;
    }
    if let Some(range) = node
        .get("engines")
        .and_then(|n| n.get("claude-code"))
        .and_then(Node::as_str)
        && satisfies(&version, range) == Some(false)
    {
        return PluginState::Incompatible;
    }
    PluginState::On
}

/// In node-semver, spaces indicate intersection, double vertical bars indicate union, and bare
/// versions require equality. See <https://github.com/npm/node-semver#ranges>.
fn satisfies(version: &Version, range: &str) -> Option<bool> {
    for group in range.split("||") {
        let mut terms = Vec::new();
        let mut words = group.split_whitespace();
        while let Some(word) = words.next() {
            if word.contains(',') {
                return None;
            }
            terms.push(if word.starts_with(|c: char| c.is_ascii_digit()) {
                format!("={word}")
            } else if matches!(word, ">" | ">=" | "<" | "<=" | "=" | "^" | "~") {
                format!("{word}{}", words.next()?)
            } else {
                word.to_owned()
            });
        }
        if terms.is_empty() || VersionReq::parse(&terms.join(",")).ok()?.matches(version) {
            return Some(true);
        }
    }
    Some(false)
}

/// Checks keys in strict objects and leaves other types for the tool to interpret.
fn unknown(node: &Node, allowed: &str) -> bool {
    node.members().is_some_and(|fields| {
        fields
            .iter()
            .any(|field| !allowed.split_whitespace().any(|name| name == field.name))
    })
}

/// Manifests and channels share the same options format.
fn options(node: &Node) -> bool {
    let fields = "type title description required default options multiple sensitive min max";
    node.get("userConfig")
        .and_then(Node::members)
        .is_some_and(|options| options.iter().any(|option| unknown(&option.value, fields)))
}

/// Checks only objects written directly in a manifest array.
fn entries(node: Option<&Node>) -> &[Node] {
    match node.map(|node| &node.value) {
        Some(Json::Array(entries)) => entries,
        _ => &[],
    }
}

/// Groups inline language servers by name. Leaves external paths unexpanded in the manifest.
fn servers(node: &Node) -> bool {
    let fields = "command extensionToLanguage args transport env initializationOptions settings workspaceFolder
        startupTimeout shutdownTimeout requestTimeout restartOnCrash maxRestarts diagnostics";
    node.members()
        .is_some_and(|map| map.iter().any(|server| unknown(&server.value, fields)))
}

/// Skips strict validation for unrestricted fields at the top level and in extensions.
fn invalid(node: &Node) -> bool {
    let monitors = node
        .get("experimental")
        .and_then(|n| n.get("monitors"))
        .or_else(|| node.get("monitors"));
    let lsp = node.get("lspServers");
    options(node)
        || entries(node.get("channels"))
            .iter()
            .any(|entry| unknown(entry, "server displayName userConfig") || options(entry))
        || entries(monitors)
            .iter()
            .any(|entry| unknown(entry, "name command description when"))
        || lsp.is_some_and(servers)
        || entries(lsp).iter().any(servers)
}
