//! Finds errors that make OpenClaw reject the entire configuration and explains them at the
//! offending keys. Errors specific to an agent, server, or provider appear on its own row.
/// Checks that depend on directories on disk.
mod directories;

use super::includes::{Config, Health};
use super::merged::{Node, Place};
use super::schema;
use super::settings::kind;
use super::{checks, places::Places};
use crate::format::shape::Extent;
use crate::model::declaration::{Reason, State};
use crate::sources::{Discovery, Fact, versions};

/// The OpenClaw version used to verify the field table and checks.
pub(super) const VERIFIED: [u32; 3] = [2026, 12, 21];

/// Items with their own rows. Errors appear on those rows.
const ITEMS: [[&str; 2]; 3] = [
    ["agents", "entries"],
    ["mcp", "servers"],
    ["models", "providers"],
];

/// Locations in the merged configuration that don't match the expected format.
pub(super) struct Problems {
    /// Locations with confirmed errors.
    refused: Vec<Vec<String>>,
    /// Keys missing from the field table that the installed version may support.
    unknown: Vec<Vec<String>>,
}

impl Problems {
    /// Checks the entire configuration. Returns no problems if there's no configuration. If
    /// included files couldn't be read, keeps only errors that would persist regardless of their
    /// contents.
    pub(super) fn find(config: &mut Config, scan: &mut Discovery<'_>, places: &Places) -> Self {
        let mut found = Self {
            refused: Vec::new(),
            unknown: Vec::new(),
        };
        if config.file.is_none() {
            return found;
        }
        let data = config.root.value();
        found.refused = checks::conflicts(&data);
        found.refused.retain(|path| complete(&config.root, path));
        // An unknown key is invalid if the installed version is no newer than the verified version.
        let verified = scan
            .version
            .is_some_and(|version| versions::up_to(version, VERIFIED));
        let root = &config.root;
        for problem in schema::mismatches(&data, &|path| extent(root, path)) {
            if found.refused.contains(&problem.path) {
                continue;
            }
            if problem.unknown && !verified {
                found.unknown.push(problem.path);
            } else {
                found.refused.push(problem.path);
            }
        }
        let mut later = Vec::new();
        checks::sandbox::check(&data, &mut later);
        directories::duplicates(scan, config, places, &mut later);
        directories::avatars(scan, &config.root, places, &mut later);
        checks::gateway_and_models(&data, &mut later);
        later.retain(|path| complete(&config.root, path));
        found.refused.extend(later);
        let mut seen = std::collections::HashSet::new();
        found.refused.retain(|path| seen.insert(path.clone()));
        for path in &found.refused {
            let place = nearest(&config.root, path);
            config.health.note(Health::Refused(place.file));
        }
        found
    }

    /// Locates an error within an item identified by its keys from outermost to innermost.
    pub(super) fn inside(&self, item: &[&str]) -> Option<&[String]> {
        self.refused
            .iter()
            .find(|path| {
                path.len() >= item.len() && path.iter().zip(item).all(|(key, own)| key == own)
            })
            .map(Vec::as_slice)
    }

    /// Checks whether this location already has a separate explanation.
    pub(super) fn covers(&self, item: &[&str]) -> bool {
        self.refused
            .iter()
            .chain(&self.unknown)
            .any(|path| path.iter().map(String::as_str).eq(item.iter().copied()))
    }

    /// Registers errors outside individual items and keys that aren't yet recognized.
    pub(super) fn record(&self, scan: &mut Discovery<'_>, root: &Node) {
        for path in &self.refused {
            if !in_item(path) {
                note(scan, root, path, State::Invalid, Reason::InvalidDeclaration);
            }
        }
        for path in &self.unknown {
            note(scan, root, path, State::Declared, Reason::LoadingNotChecked);
        }
    }
}

/// Sections that require checks against the agent roster.
const NEEDS_ROSTER: [&str; 5] = ["agents", "bindings", "broadcast", "gateway", "talk"];

/// Checks whether all inputs to a cross-field error were read. These checks need the affected
/// section and sometimes the agent roster.
fn complete(root: &Node, path: &[String]) -> bool {
    let section = path.first().map_or("", String::as_str);
    let read = |key: &str| match root.get(key) {
        Some(node) => !node.partial(),
        None => root.extent == Extent::Whole,
    };
    read(section) && (!NEEDS_ROSTER.contains(&section) || read("agents"))
}

/// How completely the content at a given path was read.
fn extent(root: &Node, path: &[String]) -> Extent {
    path.iter()
        .try_fold(root, |node, key| child(node, key))
        .map_or(Extent::Whole, |node| node.extent)
}

/// Checks whether the error appears on an item's own row.
fn in_item(path: &[String]) -> bool {
    path.len() > 2 && ITEMS.iter().any(|item| path[..2] == *item)
        || path.len() > 3 && path[..3] == ["nodeHost", "mcp", "servers"]
}

/// Registers a location. List indices make poor names, so the name stops before the first index.
fn note(scan: &mut Discovery<'_>, root: &Node, path: &[String], state: State, reason: Reason) {
    let place = nearest(root, path);
    let name: Vec<&str> = path
        .iter()
        .map(String::as_str)
        .take_while(|key| key.parse::<usize>().is_err())
        .collect();
    let mut fact = Fact::new(kind(&name), &name.join("."), state, reason, place.at);
    fact.documented = Some(path.to_vec());
    scan.record(place.file, fact);
}

/// Finds where a path is defined. Uses the nearest ancestor if the key is missing.
pub(super) fn nearest(root: &Node, path: &[String]) -> Place {
    let mut node = root;
    for key in path {
        match child(node, key) {
            Some(next) => node = next,
            None => break,
        }
    }
    node.place.clone()
}

/// Gets an object member by key or a list item by index.
fn child<'a>(node: &'a Node, key: &str) -> Option<&'a Node> {
    match key.parse::<usize>() {
        Ok(n) if !node.is_map() => node.items().get(n),
        _ => node.get(key),
    }
}
