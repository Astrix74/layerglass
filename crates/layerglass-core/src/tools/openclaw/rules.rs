//! Reads a setup in OpenClaw order. Merges and validates the main configuration, uses it to
//! identify agents and workspaces, determines which plugins are enabled, then evaluates skills,
//! commands, hooks, and servers. Each set of rules lives in its own file. This module only controls
//! the order.
use super::agent_settings::AgentSettings;
use super::agents::{self, Roster};
use super::commands::Commands;
use super::hooks::{Hooks, Selection, Source};
use super::includes::{self, Health};
use super::places::Places;
use super::plugins::{Plugins, contents, servers};
use super::problems::Problems;
use super::skills::{Skills, Tier};
use super::{commands, hooks, instructions, mcp, plugins, settings, skills};
use crate::model::declaration::{Reason, Scope, State};
use crate::sources::Discovery;

const SHARED: &str = ".agents";

/// Runs once per setup.
pub(super) fn collect(scan: &mut Discovery<'_>) {
    let places = Places::find(scan);
    let Some(dir) = places.config.parent() else {
        scan.catalog.incomplete = true;
        return;
    };
    scan.layer(Scope::Personal, dir.to_path_buf());
    let mut config = includes::read(scan, places.config.clone());
    let problems = Problems::find(&mut config, scan, &places);
    settings::apply(scan, &config, &problems);
    mcp::apply(scan, &config, &problems);
    let (roster, gateway) = agents::collect(scan, &config, &problems, &places);
    let selection = Selection::new(&config.root);
    let mut own = AgentSettings::collect(scan, &config, &roster, &places);

    let mut skills = Skills::default();
    let mut hooks = Hooks::default();
    let mut plugins = Plugins::default();
    skills::extra(scan, &mut skills, &config, &places.state);
    hooks.extra(scan, &config, &places.state);
    plugins.extra(scan, &config, &places.state);
    scan.layer(Scope::Personal, places.shared.clone());
    skills.collect(scan, "skills", Tier::Managed, None);
    hooks.collect(scan, "hooks", Source::Shared);
    plugins.shared(scan);
    if places.default {
        scan.layer(Scope::Compatibility, scan.roots.home.join(SHARED));
        skills.collect(scan, "skills", Tier::Personal, None);
    }
    workspaces(scan, &roster, |scan, n| {
        instructions::collect(scan, &config, &selection, &roster, n);
        skills.collect(scan, ".agents/skills", Tier::Project, Some(n));
        skills.collect(scan, "skills", Tier::Workspace, Some(n));
        plugins.workspace(scan, n);
    });

    if let Some(workspace) = gateway {
        scan.layer(workspace.scope, workspace.dir);
        hooks.collect(scan, "hooks", Source::Workspace);
    }

    // Determine which plugins are enabled before comparing their contents with other sources.
    let plugins = plugins::settle(scan, plugins, &config);
    let mut commands = Commands::default();
    let mut lists = contents::Lists {
        skills: &mut skills,
        commands: &mut commands,
        hooks: &mut hooks,
    };
    let first_content = scan.catalog.files.len();
    let sources = contents::collect(scan, &plugins, &mut lists);
    skills::apply(scan, skills, &plugins, &roster, &config);
    commands::apply(scan, commands, &plugins, &roster, &config);
    hooks::apply(scan, hooks, &plugins, &config, &selection);
    own.plugins(scan, &plugins);
    own.settle(scan, &roster, &config);
    servers::apply(scan, &plugins, &sources, &config);
    contents::manifestless(scan, &plugins, first_content);
    for file in 0..scan.catalog.files.len() {
        let row = &scan.catalog.files[file];
        if row.problem.is_some() && row.facts.is_empty() {
            scan.incomplete_source(file);
        }
    }
    conclude(scan, config.health);
}

/// Switches to each workspace in turn.
fn workspaces(
    scan: &mut Discovery<'_>,
    roster: &Roster,
    mut read: impl FnMut(&mut Discovery<'_>, usize),
) {
    for (n, workspace) in roster.workspaces.iter().enumerate() {
        scan.layer(workspace.scope, workspace.dir.clone());
        read(scan, n);
    }
}

/// Applies the overall configuration result to the remaining items. If OpenClaw rejects the
/// configuration, the Gateway doesn't start and nothing loads. Unread content could change switches
/// and workspaces, making earlier results uncertain.
fn conclude(scan: &mut Discovery<'_>, health: Health) {
    let (source, state, reason) = match health {
        Health::Good => return,
        Health::Refused(file) => (file, State::Disabled, Reason::InvalidSibling),
        Health::Unknown(file) => (file, State::Unconfirmed, Reason::IncompleteSource),
    };
    let refused = state == State::Disabled;
    for row in &mut scan.catalog.files {
        for fact in &mut row.facts {
            let open = match fact.state {
                State::Selected => true,
                State::Declared | State::Unconfirmed => refused,
                State::Disabled => !refused && fact.reason == Reason::SwitchedOff,
                State::Overridden | State::Invalid => false,
            };
            // Preserve the reasons for read problems that already point elsewhere.
            let explained = fact.state == State::Unconfirmed
                && matches!(
                    fact.reason,
                    Reason::IncompleteSource
                        | Reason::LinkOutsideAuthorizedScope
                        | Reason::MultipleHardLinks
                        | Reason::OutsideScope
                        | Reason::Malformed
                );
            if open && !explained {
                fact.set(state, reason, Some(source));
            }
        }
    }
}
