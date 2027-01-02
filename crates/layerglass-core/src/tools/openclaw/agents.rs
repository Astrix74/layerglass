//! Maps agents to workspaces. A workspace's instructions, skills and plugins apply only to the
//! agents that use it. See
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-scope-config.ts>
//! and <https://docs.openclaw.ai/concepts/agent-workspace>.
use super::folders;
use super::includes::Config;
use super::merged::{Node, Place};
use super::places::Places;
use super::problems::Problems;
use super::settings;
use crate::fs::paths;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, Fact, declarations::described, references::MAX_INCLUDES};
use std::collections::HashSet;
use std::path::PathBuf;

/// One agent.
pub(super) struct Agent {
    /// The configured name, or `main` if there's no explicit roster.
    pub name: String,
    /// Index in [`Roster::workspaces`]. Even an unreadable default workspace can have an index.
    pub workspace: Option<usize>,
    /// Allowed skill names and where they're specified. Absent when there are no restrictions.
    pub skills: Option<(HashSet<String>, Place)>,
    /// Whether bootstrap files go into the context. If they're excluded, identifies where the
    /// exclusion is set.
    pub silent: Option<Place>,
}

/// The only agent when no roster is specified.
const MAIN: &str = "main";

/// A workspace directory that several agents can share.
#[derive(Clone)]
pub(super) struct Workspace {
    pub dir: PathBuf,
    /// Whether the workspace is the default or explicitly configured.
    pub scope: Scope,
}

/// All agents and their workspaces.
#[derive(Default)]
pub(super) struct Roster {
    /// The roster always contains at least one agent.
    pub agents: Vec<Agent>,
    pub workspaces: Vec<Workspace>,
}

/// The workspace location or the reason it can't be determined.
type Located = Result<PathBuf, Reason>;

/// Lists all agents and registers one row for each agent explicitly configured.
pub(super) fn collect(
    scan: &mut Discovery<'_>,
    config: &Config,
    problems: &Problems,
    places: &Places,
) -> (Roster, Option<Workspace>) {
    let mut roster = Roster::default();
    let root = &config.root;
    let entries: Vec<(&str, &Node)> = root
        .at(&["agents", "entries"])
        .into_iter()
        .flat_map(Node::members)
        .collect();
    let defaults = root.at(&["agents", "defaults"]);
    let moved =
        problems.covers(&["agents", "defaults", "workspace"]) || move_default(scan, root, places);
    if entries.is_empty() {
        let located = shared(scan, defaults, places);
        let workspace = roster.open(scan, located, places).ok().filter(|_| moved);
        roster.agents.push(agent(MAIN, None, defaults, workspace));
        let gateway = workspace.map(|n| roster.workspaces[n].clone());
        return (roster, gateway);
    }
    if entries.len() > MAX_INCLUDES {
        scan.catalog.incomplete = true;
    }
    let sole = entries.len() == 1;
    for (id, entry) in entries.into_iter().take(MAX_INCLUDES) {
        let located = workspace(scan, defaults, places, id, entry, sole);
        let opened = roster.open(scan, located, places);
        let (state, reason) = match &opened {
            Ok(_) => (State::Selected, Reason::DeclaredHere),
            Err(reason) => (State::Unconfirmed, *reason),
        };
        scan.catalog.incomplete |= opened.is_err();
        let mut fact = Fact::new(Category::Agents, id, state, reason, None);
        if !id.is_empty()
            && !id.starts_with('-')
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            fact.invocation(
                Some(format!("openclaw agent --agent {} --message …", fact.key)),
                None,
                &[],
            );
        }
        if let Ok(n) = opened {
            fact.value = Some(scan.roots.display(&roster.workspaces[n].dir));
        }
        fact.description = entry
            .get("description")
            .or_else(|| entry.get("name"))
            .and_then(Node::text)
            .and_then(described);
        let path = ["agents", "entries", id];
        settings::item(scan, root, problems, &path, entry, fact);
        roster
            .agents
            .push(agent(id, Some(entry), defaults, opened.ok()));
    }
    // With one agent, the Gateway looks for hooks in that agent's workspace. With several, it uses
    // the default workspace.
    // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/gateway/server-startup-plugins.ts#L199-L201>
    let gateway = if sole {
        roster
            .agents
            .first()
            .and_then(|agent| agent.workspace)
            .map(|n| roster.workspaces[n].clone())
    } else {
        let mut fallback = Roster::default();
        let located = shared(scan, defaults, places);
        fallback
            .open(scan, located, places)
            .ok()
            .and_then(|_| fallback.workspaces.pop())
    };
    (roster, gateway)
}

/// Registers `agents.defaults.workspace` and checks readability. Returns true without a directory
/// check if the setting is absent or blank.
fn move_default(scan: &mut Discovery<'_>, root: &Node, places: &Places) -> bool {
    let Some(node) = root.at(&["agents", "defaults", "workspace"]) else {
        return true;
    };
    let mut fact = Fact::new(
        Category::Settings,
        "agents.defaults.workspace",
        State::Selected,
        Reason::DeclaredHere,
        None,
    );
    fact.documented = Some(vec!["agents".into(), "defaults".into(), "workspace".into()]);
    let found = match node.text().map(str::trim).filter(|dir| !dir.is_empty()) {
        Some(dir) => folders::locate(scan, dir)
            .and_then(|dir| folders::readable(scan, &dir, Some(&places.state))),
        None => Ok(()),
    };
    if let Some(place) = replaced(root, "workspace") {
        fact.set(State::Overridden, Reason::HigherPriority, Some(place.file));
    } else if let Err(reason) = found {
        scan.catalog.incomplete = true;
        fact.set(State::Unconfirmed, reason, None);
    }
    settings::declare(scan, node, fact);
    found.is_ok()
}

/// The agent's own workspace takes precedence. An agent inherits the default workspace only if it's
/// the sole agent on the roster.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-scope-config.ts#L497-L520>
pub(super) fn workspace(
    scan: &Discovery<'_>,
    defaults: Option<&Node>,
    places: &Places,
    id: &str,
    entry: &Node,
    sole: bool,
) -> Located {
    match written(Some(entry)) {
        Some(dir) => folders::locate(scan, dir),
        None if sole => shared(scan, defaults, places),
        None => separate(scan, defaults, places, &id.to_lowercase()),
    }
}

/// The agent's own settings take precedence. Missing settings use the defaults.
fn agent(
    name: &str,
    entry: Option<&Node>,
    defaults: Option<&Node>,
    workspace: Option<usize>,
) -> Agent {
    let setting = |key: &str| {
        entry
            .and_then(|entry| entry.get(key))
            .or_else(|| defaults.and_then(|defaults| defaults.get(key)))
    };
    Agent {
        name: name.to_owned(),
        workspace,
        skills: setting("skills").map(|list| {
            let names = list.texts().map(|(name, _)| name.to_owned()).collect();
            (names, list.place.clone())
        }),
        silent: setting("contextInjection")
            .filter(|mode| mode.text() == Some("never"))
            .map(|mode| mode.place.clone()),
    }
}

/// The default workspace. The `agents.defaults.workspace` setting can move it.
fn shared(scan: &Discovery<'_>, defaults: Option<&Node>, places: &Places) -> Located {
    match written(defaults) {
        Some(dir) => folders::locate(scan, dir),
        None => Ok(places.workspace.clone()),
    }
}

/// An agent with no explicit workspace that doesn't use the default workspace.
fn separate(scan: &Discovery<'_>, defaults: Option<&Node>, places: &Places, id: &str) -> Located {
    match written(defaults) {
        Some(dir) => Ok(folders::locate(scan, dir)?.join(id)),
        None => Ok(places.state.join(format!("workspace-{id}"))),
    }
}

/// The workspace specified for the agent or in the defaults.
fn written(defaults: Option<&Node>) -> Option<&str> {
    let dir = defaults?.get("workspace")?.text()?.trim();
    (!dir.is_empty()).then_some(dir)
}

impl Roster {
    /// Returns the workspace index. Allows directories that don't exist yet and registers the
    /// default even on read errors so its files can report scope violations.
    fn open(
        &mut self,
        scan: &mut Discovery<'_>,
        located: Located,
        places: &Places,
    ) -> Result<usize, Reason> {
        let dir = located?;
        if let Some(n) = self.workspaces.iter().position(|known| known.dir == dir) {
            return Ok(n);
        }
        let default = dir == places.workspace;
        let linked = paths::real_dir(&dir).is_some_and(|real| real != dir);
        // Both workspace scopes accept only directories reached without following links. Read link
        // targets in the home directory as explicitly configured directories.
        let scope = match folders::readable(scan, &dir, Some(&places.state)) {
            Ok(()) if linked => Scope::Configured,
            // If the default workspace links elsewhere, still register its files so they can report
            // the scope violation.
            _ if default => Scope::DefaultWorkspace,
            Ok(()) => Scope::ConfiguredWorkspace,
            Err(reason) => return Err(reason),
        };
        self.workspaces.push(Workspace { dir, scope });
        Ok(self.workspaces.len() - 1)
    }
}

/// A configured default that no agent uses. The default has no effect if every agent sets its own
/// value for the same key. Returns one location that overrides it.
pub(super) fn replaced(root: &Node, key: &str) -> Option<Place> {
    let mut entries = root.at(&["agents", "entries"])?.members().peekable();
    entries.peek()?;
    let mut last = None;
    for (_, entry) in entries {
        last = Some(entry.get(key)?.place.clone());
    }
    last
}
