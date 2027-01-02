//! Lists settings by layer according to the catalog. Preserves each item and its original location
//! even if the entire runtime configuration is invalid.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/schema.ts>
mod model_rules;
mod priority;
mod providers;

use super::configs::{Config, Place, switch};
use super::{plugins, schema, texts::SETTINGS};
use crate::format::shape::{Shape, fits};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact, json::Document, references::MAX_INCLUDES};
use priority::Priority;
pub(super) use providers::providers;
use serde_json::Value;

/// Lists declarations that can be parsed, then resolves overrides in file order.
pub(super) fn apply(
    scan: &mut Discovery<'_>,
    configs: &[&Config],
    has_providers: bool,
    skills_off: Option<usize>,
) {
    let mut priority = Priority::default();
    let closed = configs
        .iter()
        .find(|c| {
            c.place == Place::Personal
                && c.used().and_then(|doc| switch(doc, "/plugins/enabled")) == Some(false)
        })
        .map(|c| c.file);
    for (index, config) in configs.iter().enumerate() {
        scan.catalog.files[config.file].position = Some((index + 1) as u32);
        if config.unknown() {
            priority.unread(scan, config.file);
        }
        let Some(doc) = config.parsed() else { continue };
        let source = Source {
            config,
            doc,
            has_providers,
        };
        for (key, value) in doc.data.as_object().into_iter().flatten() {
            if key != "$schema" {
                source.list(scan, &mut priority, &mut vec![key], value);
            }
        }
        for fact in &mut scan.catalog.files[config.file].facts {
            let off = match fact.kind {
                Category::Skills => skills_off,
                Category::Plugins => closed,
                _ => None,
            };
            if off.is_some() && matches!(fact.state, State::Selected | State::Unconfirmed) {
                fact.set(State::Disabled, Reason::SwitchedOff, off);
            }
        }
    }
    priority.finish(scan, closed);
}

/// A parsed configuration and a flag indicating whether the personal provider file exists for
/// legacy model migration.
struct Source<'a> {
    config: &'a Config,
    doc: &'a Document,
    has_providers: bool,
}

impl Source<'_> {
    /// Expands fixed objects down to the last level in the catalog. User-defined names count as a
    /// level too.
    fn list<'a>(
        &self,
        scan: &mut Discovery<'_>,
        priority: &mut Priority,
        path: &mut Vec<&'a str>,
        value: &'a Value,
    ) {
        match path.as_slice() {
            ["mcp", "servers"] => return,
            ["hooks", "events"] if value.is_object() => return,
            ["skills", "roots"] | ["plugins", "dirs"]
                if value.as_array().is_some_and(|v| !v.is_empty()) =>
            {
                self.directories(scan, path, value);
                return;
            }
            ["storage", "dir"]
                if self.config.used().is_some()
                    && self.config.place == Place::Personal
                    && value.as_str().is_some_and(|s| !s.trim().is_empty()) =>
            {
                return;
            }
            _ => {}
        }
        if let Some(members) = value.as_object().filter(|obj| !obj.is_empty())
            && (SETTINGS.has_keys_under(path) || path.as_slice() == ["mcp"])
        {
            for (key, child) in members {
                path.push(key);
                self.list(scan, priority, path, child);
                path.pop();
            }
            return;
        }
        let name = path.join(".");
        let kind = match path[0] {
            "permission" => Category::Permissions,
            "provider" => Category::Providers,
            "model" | "modelAnomalyGuard" | "modelStream" => Category::Models,
            "mcp" if path.len() == 1 => Category::Mcp,
            _ => Category::Settings,
        };
        let project = self.config.place != Place::Personal;
        let shape = schema::shape(path, project);
        let (state, reason) = self.status(path, value, shape, scan.project.is_some());
        let mut fact = Fact::new(kind, &name, state, reason, self.doc.at(path));
        if reason == Reason::SwitchedOff {
            fact.set(state, reason, Some(self.config.file));
        }
        if let Some(key) = SETTINGS.find(path)
            && key.written != name
        {
            fact.documented = Some(key.written.split('.').map(str::to_owned).collect());
        }
        if let Some(at) = scan.record(self.config.file, fact)
            && (state == State::Selected || reason == Reason::SwitchedOff)
        {
            priority.record(scan, at, path);
        }
    }

    /// Project configuration drops unsupported settings before validating the remaining values. An
    /// unknown key indicates only that the file contains the item.
    fn status(
        &self,
        path: &[&str],
        value: &Value,
        shape: Option<Shape>,
        opened: bool,
    ) -> (State, Reason) {
        let project = self.config.place != Place::Personal;
        let invalid = (State::Invalid, Reason::InvalidDeclaration);
        let unused = (State::Disabled, Reason::NotRead);
        let selected = (State::Selected, Reason::DeclaredHere);
        let runtime = (State::Unconfirmed, Reason::RuntimeRequired);
        if matches!(
            path,
            ["model"] | ["model", "main" | "lite"] | ["provider"] | ["provider", _]
        ) {
            return if project || self.has_providers || path == ["model", "lite"] {
                unused
            } else {
                runtime
            };
        }
        if path == ["plugins", "dirs"] && project && !value.is_array() {
            return invalid;
        }
        if matches!(path, ["hooks", _] if shape.is_none())
            || (!project && matches!(path, ["plugins", "extraKnownMarketplaces", ""]))
            || shape.is_some_and(|s| !fits(value, &s, &mut Vec::new()))
        {
            return invalid;
        }
        if self.config.used().is_none() {
            return (State::Disabled, Reason::InvalidSibling);
        }
        if path == ["plugins", "visualizeDefaultOffMigrated"] {
            return if value.is_boolean() {
                selected
            } else {
                invalid
            };
        }
        if shape.is_none() {
            return if project
                && (schema::shape(path, false).is_some() || path == ["plugins", "dirs"])
            {
                unused
            } else {
                (State::Declared, Reason::LoadingNotChecked)
            };
        }
        match path {
            ["features", "compact" | "rewind"]
            | ["logging", "level" | "format"]
            | ["permission", "allowMediumRiskInAuto"]
            | ["skills", "includeInstructions"] => unused,
            ["skills", name]
                if SETTINGS
                    .find(path)
                    .is_some_and(|key| key.written == "skills.<name>")
                    && !schema::absolute(name) =>
            {
                unused
            }
            ["skill" | "command", name] if !opened && !schema::absolute(name) => {
                (State::Unconfirmed, Reason::EntryPointRequired)
            }
            ["hooks", "enabled"] if project && value == true => {
                (State::Unconfirmed, Reason::TrustRequired)
            }
            ["memory", "use"] if switch(self.doc, "/features/memory") == Some(false) => {
                (State::Disabled, Reason::SwitchedOff)
            }
            ["plugins", "enabledPlugins", id]
                if value == true && plugins::migrated_switch(&self.doc.data, id) =>
            {
                (State::Disabled, Reason::SwitchedOff)
            }
            _ => selected,
        }
    }

    /// Discovery already registered the directories explored from personal configuration. Adds only
    /// directories from projects or invalid files and those beyond the scan limit.
    fn directories(&self, scan: &mut Discovery<'_>, path: &[&str], value: &Value) {
        let skills = path[0] == "skills";
        let kind = if skills {
            Category::Skills
        } else {
            Category::Plugins
        };
        let project = self.config.place != Place::Personal;
        let used = self.config.used().is_some();
        let skip = if used && !project { MAX_INCLUDES } else { 0 };
        for (n, item) in value
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .skip(skip)
        {
            let dir = item.as_str();
            let (state, reason) = if project && skills {
                (State::Disabled, Reason::NotRead)
            } else if dir
                .is_none_or(|s| !skills && (s.is_empty() || project && s.trim().is_empty()))
            {
                (State::Invalid, Reason::InvalidDeclaration)
            } else if !used {
                (State::Disabled, Reason::InvalidSibling)
            } else if project {
                (State::Unconfirmed, Reason::TrustRequired)
            } else {
                (State::Unconfirmed, Reason::IncompleteSource)
            };
            let name = dir.filter(|s| !s.trim().is_empty());
            let fact = directory(self.doc, kind, n, name, state, reason);
            if scan.record(self.config.file, fact).is_none() {
                break;
            }
        }
    }
}

/// A directory row shows the path as written and uses the parent list's key for its description.
/// Its location still points to the individual list item.
pub(super) fn directory(
    doc: &Document,
    kind: Category,
    n: usize,
    name: Option<&str>,
    state: State,
    reason: Reason,
) -> Fact {
    let path = if kind == Category::Skills {
        ["skills", "roots"]
    } else {
        ["plugins", "dirs"]
    };
    let at = doc.at(&[path[0], path[1], &n.to_string()]);
    let mut fact = Fact::new(kind, name.unwrap_or(&path.join(".")), state, reason, at);
    fact.documented = Some(path.into_iter().map(str::to_owned).collect());
    fact
}
