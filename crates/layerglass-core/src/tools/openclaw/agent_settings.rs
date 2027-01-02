//! Settings for the built-in agent. User settings come from the agent's directory, followed by
//! enabled Claude Code plugin bundles and then project settings from `.openclaw` in the working
//! directory. Later settings replace earlier ones. The main configuration can skip project settings
//! and override some values. Retired keys in user, project or final settings prevent the session
//! from starting. See
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-project-settings.ts>
//! and
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-project-settings-snapshot.ts>.
/// Descriptions, disabled states and retirement of individual keys.
mod keys;
/// Precedence among settings layers.
mod precedence;

use self::keys::{judge, keys, retired};
use self::precedence::{Stack, combine, patch};
use super::agents::{Agent, Roster};
use super::folders;
use super::includes::Config;
use super::merged::Node;
use super::places::Places;
use super::plugins::{Format, Plugin, Verdict};
use crate::model::ReferenceProblem;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{At, Discovery, Fact, declarations::Origin, json::Document};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;

/// The settings filename for user settings and plugin bundles.
const FILE: &str = "settings.json";

/// The location of project settings in the working directory.
const PROJECT: &str = ".openclaw/settings.json";

/// One layer of settings.
struct Layer {
    file: usize,
    /// The file contents. Uses an empty object for empty or malformed files, just as OpenClaw does.
    data: Value,
    /// Whether the file exists but Layerglass couldn't read its contents.
    unread: bool,
    rows: Vec<Row>,
}

/// One key in a settings layer.
struct Row {
    at: Origin,
    path: Vec<String>,
}

/// The settings directory. If it's unreadable, identifies the configuration that specifies it. The
/// default location has no such configuration.
type Folder = Result<PathBuf, Option<usize>>;

/// A settings layer's position in [`AgentSettings::layers`], absent if unspecified. Handles
/// unreadable directories like [`Folder`].
type Found = Result<Option<usize>, Option<usize>>;

/// Registered settings and the layers each agent uses.
#[derive(Default)]
pub(super) struct AgentSettings {
    layers: Vec<Layer>,
    /// Files already read. Several agents can share them.
    known: HashMap<PathBuf, Option<usize>>,
    /// User and project settings for each agent in [`Roster::agents`] order.
    own: Vec<(Found, Found)>,
    /// Settings from enabled plugin bundles and any workspace restriction on each bundle.
    bundles: Vec<(Option<usize>, usize)>,
}

impl AgentSettings {
    /// Registers user and project settings for each agent.
    pub(super) fn collect(
        scan: &mut Discovery<'_>,
        config: &Config,
        roster: &Roster,
        places: &Places,
    ) -> Self {
        let mut settings = Self::default();
        for agent in &roster.agents {
            let personal = home(scan, config, &agent.name, places)
                .map(|dir| settings.open(scan, Scope::Personal, dir, FILE));
            let project = working(scan, config, roster, agent, places)
                .map(|(scope, dir)| settings.open(scan, scope, dir, PROJECT));
            settings.own.push((personal, project));
        }
        settings
    }

    /// Registers settings supplied by plugin bundles. For disabled bundles, records only the reason
    /// and excludes them from the merge.
    pub(super) fn plugins(&mut self, scan: &mut Discovery<'_>, plugins: &[Plugin]) {
        for plugin in plugins.iter().filter(|p| p.format == Format::Claude) {
            scan.layer(plugin.scope, plugin.folder.clone());
            let Some(layer) = self.read(scan, FILE, plugin.closed) else {
                continue;
            };
            if let Some(manifest) = plugin.file() {
                scan.declared_by(self.layers[layer].file, manifest);
            }
            if plugin.closed.is_none() {
                self.bundles.push((plugin.workspace, layer));
            }
        }
    }

    /// Reads settings from one directory. Registers the same file only once.
    fn open(
        &mut self,
        scan: &mut Discovery<'_>,
        scope: Scope,
        dir: PathBuf,
        name: &str,
    ) -> Option<usize> {
        let path = dir.join(name);
        if let Some(&layer) = self.known.get(&path) {
            return layer;
        }
        scan.layer(scope, dir);
        let layer = self.read(scan, name, None);
        self.known.insert(path, layer);
        layer
    }

    /// Registers a settings file in the current layer and its keys. `closed` gives the decision
    /// when the entire file is unused.
    fn read(
        &mut self,
        scan: &mut Discovery<'_>,
        name: &str,
        closed: Option<Verdict>,
    ) -> Option<usize> {
        let file = scan.catalog.files.len();
        scan.file(name, Category::AgentSettings);
        let problem = scan.catalog.files.get(file)?.problem;
        let mut layer = Layer {
            file,
            data: Value::Object(Map::new()),
            unread: problem.is_some_and(|problem| problem != ReferenceProblem::BrokenLink),
            rows: Vec::new(),
        };
        if problem.is_none() {
            if scan.source(file) == Some("") {
                let empty = (State::Disabled, Reason::Empty, None);
                record(scan, file, FILE, At::File, empty);
            } else if let Some(doc) = scan.json(file) {
                layer.rows = rows(scan, file, &doc, closed);
                layer.data = doc.data;
            } else {
                layer.unread = !scan.reject_malformed(file);
            }
        }
        self.layers.push(layer);
        Some(self.layers.len() - 1)
    }

    /// Merges the settings layers for each agent and records the outcome for each key.
    pub(super) fn settle(self, scan: &mut Discovery<'_>, roster: &Roster, config: &Config) {
        let stacks: Vec<Stack<'_>> = self
            .own
            .iter()
            .zip(&roster.agents)
            .map(|(own, agent)| self.stack(own, agent, config))
            .collect();
        for (n, layer) in self.layers.iter().enumerate() {
            for row in &layer.rows {
                let verdicts: Vec<Verdict> = stacks
                    .iter()
                    .filter_map(|stack| stack.verdict(n, &row.path, config))
                    .collect();
                if let Some((state, reason, related)) = combine(&verdicts) {
                    scan.fact(row.at).set(state, reason, related);
                }
            }
        }
    }

    /// The settings layers an agent uses in order.
    fn stack(
        &self,
        (personal, project): &(Found, Found),
        agent: &Agent,
        config: &Config,
    ) -> Stack<'_> {
        let policy = config.root.at(&[
            "agents",
            "defaults",
            "embeddedAgent",
            "projectSettingsPolicy",
        ]);
        let ignored = policy
            .filter(|policy| policy.text() == Some("ignore"))
            .map(|policy| policy.place.file);
        let bundles = self
            .bundles
            .iter()
            .filter(|(workspace, _)| workspace.is_none() || *workspace == agent.workspace)
            .map(|&(_, layer)| layer);
        let mut order: Vec<usize> = personal.iter().copied().flatten().collect();
        let start = order.len();
        let mut bundle = Value::Object(Map::new());
        for n in bundles {
            patch(&mut bundle, &self.layers[n].data);
            order.push(n);
        }
        let range = start..order.len();
        let own = project.ok().flatten();
        let mut stack = Stack {
            layers: &self.layers,
            ignored: own.zip(ignored),
            bundles: range,
            bundle,
            unknown: [personal, project]
                .into_iter()
                .find_map(|found| found.err()),
            refused: None,
            order,
        };
        let mut merged = personal.ok().flatten().map_or_else(
            || Value::Object(Map::new()),
            |n| self.layers[n].data.clone(),
        );
        patch(&mut merged, &stack.bundle);
        if ignored.is_none()
            && let Some(n) = own
        {
            stack.order.push(n);
            patch(&mut merged, &self.layers[n].data);
        }
        // Check user and project settings separately, even when project settings are unused. Check
        // plugin bundle settings after merging.
        let wrong = |n: &usize| retired(&self.layers[*n].data).next().is_some();
        let mut refused = [personal.ok().flatten(), own]
            .into_iter()
            .flatten()
            .find(wrong);
        if refused.is_none() && retired(&merged).next().is_some() {
            refused = stack.order.iter().copied().rfind(wrong);
        }
        stack.refused = refused.map(|n| self.layers[n].file);
        let unread = stack
            .order
            .iter()
            .copied()
            .chain(own)
            .find(|&n| self.layers[n].unread);
        if let Some(n) = unread {
            stack.unknown = Some(Some(self.layers[n].file));
        }
        stack
    }
}

/// The directory where the agent stores user settings.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-scope-config.ts#L583>
pub(super) fn home(
    scan: &mut Discovery<'_>,
    config: &Config,
    name: &str,
    places: &Places,
) -> Folder {
    if let Some(node) = written(config, &["agents", "entries", name, "agentDir"]) {
        return named(scan, node, places);
    }
    let dir = places
        .state
        .join("agents")
        .join(name.to_lowercase())
        .join("agent");
    match folders::readable(scan, &dir, Some(&places.state)) {
        Ok(()) => Ok(dir),
        Err(_) => Err(None),
    }
}

/// The agent's working directory and its scope. The directory defaults to the workspace.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-scope-config.ts#L522>
fn working(
    scan: &mut Discovery<'_>,
    config: &Config,
    roster: &Roster,
    agent: &Agent,
    places: &Places,
) -> Result<(Scope, PathBuf), Option<usize>> {
    let node = written(config, &["agents", "entries", &agent.name, "cwd"])
        .or_else(|| written(config, &["agents", "defaults", "cwd"]));
    if let Some(node) = node {
        return Ok((Scope::Configured, named(scan, node, places)?));
    }
    let workspace = &roster.workspaces[agent.workspace.ok_or(None)?];
    Ok((workspace.scope, workspace.dir.clone()))
}

/// The directory specified in the main configuration. A blank value counts as absent.
fn written<'a>(config: &'a Config, path: &[&str]) -> Option<&'a Node> {
    let node = config.root.at(path)?;
    (!node.text()?.trim().is_empty()).then_some(node)
}

/// Checks whether the directory specified in the main configuration is readable.
fn named(scan: &mut Discovery<'_>, node: &Node, places: &Places) -> Folder {
    let name = node.text().unwrap_or_default().trim();
    folders::locate(scan, name)
        .and_then(|dir| {
            folders::readable(scan, &dir, Some(&places.state))?;
            Ok(dir)
        })
        .map_err(|_| Some(node.place.file))
}

/// Registers one declaration and its outcome.
fn record(
    scan: &mut Discovery<'_>,
    file: usize,
    name: &str,
    at: At,
    (state, reason, related): Verdict,
) -> Option<Origin> {
    let mut fact = Fact::new(Category::AgentSettings, name, state, reason, at);
    fact.set(state, reason, related);
    scan.record(file, fact)
}

/// Registers every key in a settings layer and returns those included in the merge.
fn rows(
    scan: &mut Discovery<'_>,
    file: usize,
    doc: &Document,
    closed: Option<Verdict>,
) -> Vec<Row> {
    let mut paths = Vec::new();
    keys(&mut Vec::new(), &doc.data, &mut paths);
    let mut rows = Vec::new();
    for path in paths {
        let verdict = closed.unwrap_or_else(|| judge(&path, &doc.data));
        let at = record(scan, file, &path.join("."), doc.at(&path), verdict);
        if let Some(at) = at.filter(|_| verdict.0 == State::Selected) {
            rows.push(Row { at, path });
        }
    }
    rows
}
