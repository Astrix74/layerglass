//! The catalog determines how far to expand settings. Agents, servers, and providers are registered
//! by name. The shared reader extracts fields from the original text.
use super::agents::replaced;
use super::includes::Config;
use super::merged::Node;
use super::problems::{Problems, nearest};
use super::texts::SETTINGS;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact, declarations::Origin};

/// Defaults each agent can replace in full.
const REPLACEABLE: [&str; 3] = ["contextInjection", "model", "skills"];

/// Determines the kind of a setting from its keys, listed from outermost to innermost. Falls back
/// to Settings if there's no dedicated kind.
pub(super) fn kind(path: &[&str]) -> Category {
    match path {
        ["agents", "defaults", key] if names_model(key) => Category::Models,
        ["approvals" | "tools", ..] => Category::Permissions,
        ["gateway", ..] => Category::Gateway,
        ["models", "providers", _, ..] => Category::Providers,
        ["models", ..] => Category::Models,
        _ => Category::Settings,
    }
}

/// Checks whether a key specifies a model, as in `model`, `utilityModel`, and `models`.
fn names_model(key: &str) -> bool {
    let key = key.to_lowercase();
    key.ends_with("model") || key.ends_with("models")
}

/// Lists all settings.
pub(super) fn apply(scan: &mut Discovery<'_>, config: &Config, problems: &Problems) {
    problems.record(scan, &config.root);
    let mut path = Vec::new();
    for (section, node) in config.root.members() {
        if section != "$schema" {
            path.push(section);
            list(scan, config, problems, &mut path, node);
            path.pop();
        }
    }
    providers(scan, config, problems);
}

/// Expands fixed objects according to the catalog. Preserves lists and objects with no child fields
/// in the catalog as written.
fn list<'a>(
    scan: &mut Discovery<'_>,
    config: &Config,
    problems: &Problems,
    path: &mut Vec<&'a str>,
    node: &'a Node,
) {
    let name = path.join(".");
    if problems.covers(path)
        || matches!(
            path.as_slice(),
            ["agents", "entries"]
                | ["models", "providers"]
                | ["mcp", "servers"]
                | ["agents", "defaults", "workspace"]
        )
    {
        return;
    }
    if path.as_slice() == ["nodeHost", "mcp"]
        && node
            .get("servers")
            .is_some_and(|servers| servers.members().next().is_some())
    {
        return;
    }
    if SETTINGS.has_keys_under(path) && node.members().next().is_some() {
        for (key, node) in node.members() {
            path.push(key);
            list(scan, config, problems, path, node);
            path.pop();
        }
        return;
    }
    let mut fact = Fact::new(
        kind(path),
        &name,
        State::Selected,
        Reason::DeclaredHere,
        None,
    );
    fact.documented = Some(path.iter().map(|s| (*s).to_owned()).collect());
    if matches!(
        path.as_slice(),
        ["session", "mainKey"] | ["agents", "list"] | ["agents", "defaults", "workspaceFileMode"]
    ) {
        fact.set(State::Disabled, Reason::NotRead, None);
    }
    if path.as_slice() == ["tts", "enabled"]
        && let Some(new) = config.root.at(&["tts", "auto"])
    {
        fact.set(
            State::Overridden,
            Reason::HigherPriority,
            Some(new.place.file),
        );
    }
    if let ["agents", "defaults", key] = path[..]
        && REPLACEABLE.contains(&key)
        && let Some(place) = replaced(&config.root, key)
    {
        fact.set(State::Overridden, Reason::HigherPriority, Some(place.file));
    }
    // When webhooks are enabled, a missing or blank `hooks.token` prevents Gateway startup even if
    // the main configuration passes validation.
    // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/gateway/hooks.ts#L87-L100>
    if path.as_slice() == ["hooks", "enabled"]
        && node.switch() == Some(true)
        && let Some(hooks) = config.root.get("hooks")
        && hooks
            .get("token")
            .is_none_or(|token| token.text().is_some_and(|s| s.trim().is_empty()))
    {
        if hooks.may_change("token") {
            fact.set(State::Unconfirmed, Reason::IncompleteSource, None);
        } else {
            fact.set(State::Invalid, Reason::InvalidDeclaration, None);
        }
    }
    if let Some(place) = switched_off(&config.root, path) {
        fact.set(State::Disabled, Reason::SwitchedOff, place);
    }
    if fact.state == State::Selected && node.deferred() {
        fact.set(State::Unconfirmed, Reason::RuntimeRequired, None);
    }
    declare(scan, node, fact);
}

/// Finds settings whose master switch is off. Webhooks default to off and plugins to on. The inner
/// option identifies the file that sets the switch and is empty if it's unspecified.
fn switched_off(root: &Node, path: &[&str]) -> Option<Option<usize>> {
    let (switch, default) = match path {
        ["hooks", "internal", "entries", _] | ["hooks", "internal", "load"] => {
            (root.at(&["hooks", "internal", "enabled"]), true)
        }
        ["browser", key] | ["cron", key] | ["acp", key] | ["diagnostics", key]
            if *key != "enabled" =>
        {
            (root.at(&[path[0], "enabled"]), true)
        }
        ["hooks", "enabled" | "internal", ..] | ["plugins", "enabled"] => return None,
        ["hooks", ..] => (root.at(&["hooks", "enabled"]), false),
        ["plugins", ..] => (root.at(&["plugins", "enabled"]), true),
        _ => return None,
    };
    let on = switch.and_then(Node::switch).unwrap_or(default);
    (!on).then(|| switch.map(|switch| switch.place.file))
}

/// Registers one row per provider, using the full path as its name. Shows the connection method and
/// model list in the details.
fn providers(scan: &mut Discovery<'_>, config: &Config, problems: &Problems) {
    let Some(providers) = config.root.at(&["models", "providers"]) else {
        return;
    };
    for (id, provider) in providers.members() {
        let path = ["models", "providers", id];
        let fact = Fact::new(
            Category::Providers,
            &path.join("."),
            State::Selected,
            Reason::DeclaredHere,
            None,
        );
        item(scan, &config.root, problems, &path, provider, fact);
    }
}

/// Registers an item on its own row. If it contains an error, the row points to the offending key.
pub(super) fn item(
    scan: &mut Discovery<'_>,
    root: &Node,
    problems: &Problems,
    path: &[&str],
    node: &Node,
    mut fact: Fact,
) -> Option<Origin> {
    fact.documented = Some(path.iter().map(|s| (*s).to_owned()).collect());
    if let Some(wrong) = problems.inside(path) {
        fact.set(State::Invalid, Reason::InvalidDeclaration, None);
        let place = nearest(root, wrong);
        if place.file == node.place.file {
            fact.at = place.at;
        }
    } else if fact.state == State::Selected && node.deferred() {
        fact.set(State::Unconfirmed, Reason::RuntimeRequired, None);
    }
    declare(scan, node, fact)
}

/// Registers a row in each file that defines this item and returns the row that ultimately takes
/// effect. `fact` holds the merged result. Uses the value's own location if none is specified.
pub(super) fn declare(scan: &mut Discovery<'_>, node: &Node, mut fact: Fact) -> Option<Origin> {
    let place = &node.place;
    let mut lower = Vec::new();
    for at in &node.earlier {
        if at.file != place.file && !lower.contains(&at) {
            lower.push(at);
        }
    }
    let combined = node.plain().is_none();
    let settled = fact.clone();
    if let Some(last) = lower.last()
        && fact.reason == Reason::DeclaredHere
    {
        let reason = if combined {
            Reason::Merged
        } else {
            Reason::HigherPriority
        };
        fact.set(fact.state, reason, Some(last.file));
    }
    fact.at = fact.at.or_else(|| place.at.clone());
    let origin = scan.record(place.file, fact)?;
    for (index, at) in lower.iter().enumerate() {
        let mut fact = settled.clone();
        fact.at = at.at.clone();
        if !combined {
            fact.set(State::Overridden, Reason::HigherPriority, Some(place.file));
        } else if fact.reason == Reason::DeclaredHere {
            fact.set(
                fact.state,
                Reason::Merged,
                Some(lower.get(index + 1).map_or(place.file, |next| next.file)),
            );
        }
        scan.record(at.file, fact);
    }
    Some(origin)
}
