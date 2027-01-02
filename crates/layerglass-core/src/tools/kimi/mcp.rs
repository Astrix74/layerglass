//! Compares Kimi Code MCP servers. In increasing order of precedence, the sources are installed
//! plugins, the user's `mcp.json`, `.mcp.json` at the repository root, `.kimi-code/mcp.json` in the
//! current directory, administrator plugins and the administrator's `mcp.json`. File entries can
//! define complete connections or adjust only an existing connection's switch and tool list.
//! Plugins must supply complete connections. User and project files load together. If any of these
//! files is invalid, Kimi loads no servers from these files or from plugins. See
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/mcp/app/mcpConfig/configLoader.ts>
//! and
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectMcpConfig/projectMcpConfigService.ts>.
/// The format of each item.
pub(super) mod connection;
/// Servers supplied by plugins.
mod provided;

use super::plugins::{Plugins, Verdict};
use super::policy::Policy;
use super::trust::Trust;
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, State},
};
use crate::sources::{
    Discovery, Fact,
    json::{Document, into_value, pointer},
    mcp::{Decision, Entry, Servers},
};
use connection::{adjusts, connects};
use provided::PLUGIN;
use serde_json::Value;

const SERVERS: &str = "mcpServers";

/// Registered MCP files.
#[derive(Default)]
pub(super) struct Files {
    /// The `mcp.json` file in the user directory.
    pub personal: Option<usize>,
    /// Project files, first from the repository root and then from the current directory. Kimi
    /// loads them only after the user trusts the project.
    pub project: Vec<usize>,
    /// The file supplied by the administrator. It loads independently of the other files.
    pub managed: Option<usize>,
}

/// A file's source, which determines the requirements it must meet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Personal,
    Project,
    Managed,
}

/// The result of reading one file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The file is usable or empty.
    Good,
    /// Invalid syntax or an invalid entry causes Kimi to report an error on load.
    Bad,
    /// The file is unreadable and its contents are unknown.
    Unknown,
}

/// Compares all plugins and files in increasing order of precedence.
pub(super) fn apply(
    scan: &mut Discovery<'_>,
    files: &Files,
    plugins: &Plugins,
    trust: Trust,
    policy: &Policy,
) {
    let mut servers = Servers::default();
    servers.drops_invalid = true;
    let context = Context {
        unread: plugins.unread,
        trust,
        policy,
    };
    let own = files
        .personal
        .map(|file| (file, Place::Personal))
        .into_iter()
        .chain(files.project.iter().map(|&file| (file, Place::Project)));
    // Plugins load together with these files, including plugins supplied by the administrator.
    let mut loaded: Vec<_> = plugins.list.iter().map(|plugin| plugin.file).collect();
    let mut bad = None;
    for plugin in plugins.list.iter().filter(|plugin| !plugin.managed) {
        context.plugin(&mut servers, scan, plugin);
    }
    for (file, place) in own {
        let outcome = context.group(&mut servers, scan, file, place);
        // Kimi skips untrusted project files, so errors found here don't affect the other files.
        if place == Place::Project && !trust.granted() {
            continue;
        }
        loaded.push(file);
        match outcome {
            Outcome::Good => {}
            Outcome::Bad => bad = bad.or(Some(file)),
            Outcome::Unknown => servers.missing = servers.missing.or(Some(file)),
        }
    }
    for plugin in plugins.list.iter().filter(|plugin| plugin.managed) {
        context.plugin(&mut servers, scan, plugin);
    }
    if let Some(bad) = bad {
        unload(scan, &loaded, bad);
    }
    if let Some(file) = files.managed {
        context.group(&mut servers, scan, file, Place::Managed);
    }
    if bad.is_none() {
        servers.finish(scan);
    }
}

/// An error in one file prevents use of all servers loaded with it.
fn unload(scan: &mut Discovery<'_>, files: &[usize], bad: usize) {
    for &file in files {
        for fact in &mut scan.catalog.files[file].facts {
            if fact.kind == Category::Mcp
                && matches!(fact.state, State::Selected | State::Overridden)
            {
                let related = (file != bad).then_some(bad);
                fact.set(State::Disabled, Reason::InvalidSibling, related);
            }
        }
    }
}

/// External conditions needed to evaluate an item.
struct Context<'a> {
    /// The installation record when some plugins couldn't be read in full. Those plugins may supply
    /// additional servers.
    unread: Option<usize>,
    trust: Trust,
    policy: &'a Policy,
}

impl Context<'_> {
    /// Reads a file and compares its servers with lower-priority entries of the same name.
    fn group(
        &self,
        servers: &mut Servers,
        scan: &mut Discovery<'_>,
        file: usize,
        place: Place,
    ) -> Outcome {
        if let Some(problem) = scan.catalog.files[file].problem {
            scan.incomplete_source(file);
            // Treat a broken link as a missing file.
            return match problem {
                ReferenceProblem::BrokenLink => Outcome::Good,
                _ => Outcome::Unknown,
            };
        }
        let Some(raw) = scan.source(file) else {
            scan.incomplete_source(file);
            return Outcome::Unknown;
        };
        let doc = match crate::format::json::parse(raw) {
            Ok(root) if matches!(root.value, crate::format::json::Json::Object(_)) => Document {
                data: into_value(&root),
                root,
            },
            Err(error) if error.code == crate::model::ParseErrorCode::Empty => {
                scan.record(
                    file,
                    Fact::new(
                        Category::Mcp,
                        Category::Mcp.key(),
                        State::Disabled,
                        Reason::Empty,
                        None,
                    ),
                );
                return Outcome::Good;
            }
            _ => {
                scan.catalog.incomplete = true;
                scan.record(
                    file,
                    Fact::new(
                        Category::Mcp,
                        Category::Mcp.key(),
                        State::Invalid,
                        Reason::Malformed,
                        None,
                    ),
                );
                return Outcome::Bad;
            }
        };
        let first = scan.catalog.files[file].facts.len();
        servers.group(
            scan,
            file,
            &doc,
            &pointer(&[SERVERS]),
            None,
            |servers, scan, entry| self.decide(servers, scan, entry, place),
        );
        let wrong = scan.catalog.files[file].facts[first..]
            .iter()
            .any(|fact| fact.reason == Reason::InvalidDeclaration);
        if wrong { Outcome::Bad } else { Outcome::Good }
    }

    /// Evaluates one item. Registers it directly and returns no value if it doesn't compete with
    /// other items of the same name.
    fn decide(
        &self,
        servers: &mut Servers,
        scan: &mut Discovery<'_>,
        entry: Entry<'_>,
        place: Place,
    ) -> Option<Decision> {
        let Entry {
            file, name, node, ..
        } = entry;
        let previous = servers.previous(name).filter(|server| server.valid);
        let connection = connects(node);
        let enabled = node.get("enabled").and_then(Value::as_bool);
        if !connection && !adjusts(node) {
            return Some(invalid(Reason::InvalidDeclaration));
        }
        let own = |state, reason, related| settled(&entry, (state, reason, related));
        if !self.policy.server(name, place == Place::Managed) {
            let fact = own(State::Disabled, Reason::SwitchedOff, self.policy.file());
            scan.record(file, fact);
            return None;
        }
        if place == Place::Project && !self.trust.granted() {
            let (state, reason, related) = self.trust.state();
            let related = related.or(previous.map(|server| server.origin.file));
            scan.record(file, own(state, reason, related));
            return None;
        }
        if connection {
            return Some(complete(enabled.unwrap_or(true)));
        }
        if let Some(lower) = previous {
            return Some(Decision {
                state: State::Selected,
                reason: Reason::InheritedConnection,
                valid: true,
                enabled: enabled.unwrap_or(lower.enabled),
                inherited: true,
                uncertain: false,
            });
        }
        // A lower-priority file may contain this connection. A name prefixed with a plugin ID could
        // also refer to a plugin we haven't read.
        let unread = self.unread.filter(|_| name.starts_with(PLUGIN));
        if let Some(source) = servers.missing.or(unread) {
            let fact = own(State::Unconfirmed, Reason::IncompleteSource, Some(source));
            scan.record(file, fact);
            return None;
        }
        Some(invalid(Reason::MissingConnection))
    }
}

/// A complete, usable connection.
fn complete(enabled: bool) -> Decision {
    Decision {
        state: State::Selected,
        reason: Reason::DeclaredHere,
        valid: true,
        enabled,
        inherited: false,
        uncertain: false,
    }
}

/// An invalid item.
fn invalid(reason: Reason) -> Decision {
    Decision {
        state: State::Invalid,
        reason,
        valid: false,
        enabled: false,
        inherited: false,
        uncertain: false,
    }
}

/// An item excluded from name comparisons because external conditions determine its status.
fn settled(entry: &Entry<'_>, (state, reason, related): Verdict) -> Fact {
    let mut fact = Fact::new(Category::Mcp, entry.name, state, reason, entry.at.clone());
    fact.related = related.map(|file| file as u32);
    fact
}
