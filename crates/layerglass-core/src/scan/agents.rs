//! Looks up runnable tools, project directories, and files to back up before editing by their
//! report IDs. An unknown ID yields nothing. The interface supplies no paths.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::Scan;
use crate::agents::Agent;
use crate::fs::paths;
use crate::model::{Detail, FileState, Kind, KindId, Project, Setup, SetupHow, ToolId, ids};

/// The interface receives abbreviated, masked paths. Only the original paths registered during the
/// scan are used to locate programs and projects.
#[derive(Default)]
pub(super) struct AgentPaths {
    clients: HashMap<String, PathBuf>,
    projects: HashMap<String, PathBuf>,
}

impl AgentPaths {
    /// Computes the client ID from the tool and installation target.
    pub(super) fn register_client(&mut self, tool: &str, path: &Path) -> String {
        let id = ids::id('c', &[tool, &path.to_string_lossy()]);
        self.clients.insert(id.clone(), path.to_owned());
        id
    }

    /// Shares one path across setups that list the same project.
    pub(super) fn register_projects<'a>(&mut self, folders: impl Iterator<Item = &'a PathBuf>) {
        for folder in folders {
            self.projects
                .entry(ids::project_id(folder))
                .or_insert_with(|| folder.clone());
        }
    }

    /// Prefers the recorded path but also accepts the ID of the location reached after resolving
    /// links.
    fn project<'a>(&self, setup: &'a Setup, id: &str) -> Option<(&'a Project, PathBuf)> {
        let resolve = |project: &'a Project| {
            let folder = self.projects.get(&project.id)?;
            let real = paths::real_dir(folder)?;
            (project.id == id || ids::project_id(&real) == id).then_some((project, real))
        };
        if let Some(project) = setup.projects.iter().find(|p| p.id == id) {
            return resolve(project);
        }
        setup.projects.iter().find_map(resolve)
    }
}

/// Lists active non-plugin MCP servers without diagnostics for the launcher to disable. Adding a
/// switch for a nonexistent server makes Codex reject the entire configuration.
fn servers(kinds: &[Kind]) -> Vec<String> {
    let mut names: Vec<_> = kinds.iter().flat_map(|kind| &kind.items)
        .filter(|item| item.plugin.is_none() && matches!(&item.detail, Detail::McpServer(server) if server.off.is_none() && server.diagnostic.is_none()))
        .map(|item| item.name.clone()).collect();
    names.sort();
    names.dedup();
    names
}

/// Lists the tool's registered personal locations outside the configuration directory. Omits a
/// location if its top-level directory doesn't exist, since creating it would require granting the
/// tool write access to the entire home folder.
fn personal_places(tool: ToolId, home: &Path) -> Vec<&'static str> {
    let places = tool.descriptor().map_or(&[][..], |info| info.places);
    let written = places.iter().map(|place| place.personal);
    let mut found: Vec<_> = written
        .filter(|place| {
            let first = place.strip_prefix("~/").and_then(|p| p.split('/').next());
            first.is_some_and(|first| paths::real_dir(&home.join(first)).is_some())
        })
        .collect();
    found.dedup();
    found
}

impl Scan {
    /// Prefers the selected client, then looks for a command-line program for the same tool in scan
    /// order. Always uses the setup identified by `setup`.
    pub fn agent(&self, setup: &str, project: Option<&str>) -> Option<Agent> {
        let (tool, settings) = self.agent_setup(setup)?;
        let command = crate::tools::agent_of(tool)?;
        let (_, installation) = ToolId::supported()
            .zip(self.installations())
            .find(|(id, _)| *id == tool)?;
        let paths = &self.index.agent_paths;
        let program = installation.clients.iter().find_map(|client| {
            let program = command.program(paths.clients.get(&client.id)?)?;
            super::installations::executable(&program).then_some(program)
        })?;
        let home = self.index.setup_homes.get(setup)?.clone();
        let servers = match project {
            Some(id) => {
                let (project, _) = paths.project(settings, id)?;
                servers(&crate::rules::effective_kinds(settings, project))
            }
            None => servers(&settings.kinds),
        };
        self.access_current().then_some(Agent {
            tool,
            program,
            home,
            default_home: matches!(settings.how, SetupHow::Default),
            places: personal_places(tool, &self.roots.home),
            servers,
            command,
        })
    }

    /// Looks for an executable CLI or a desktop client with a linked executable command. A leftover
    /// manifest doesn't count. This check doesn't consult `PATH`.
    pub(super) fn runs_in_terminal(&self, tool: ToolId) -> bool {
        let Some(command) = crate::tools::agent_of(tool) else {
            return false;
        };
        let mut found = ToolId::supported().zip(self.installations());
        found.any(|(id, installation)| {
            id == tool
                && installation.clients.iter().any(|client| {
                    let place = self.index.agent_paths.clients.get(&client.id);
                    let program = place.and_then(|place| command.program(place));
                    (!client.desktop || client.linked_command)
                        && program.is_some_and(|p| super::installations::executable(&p))
                })
        })
    }

    /// Returns the current physical directory of the project with ID `project`, or `None` if the
    /// directory is gone or the setup has no record of it.
    pub fn project_folder(&self, setup: &str, project: &str) -> Option<PathBuf> {
        let (_, settings) = self.agent_setup(setup)?;
        let (_, real) = self.index.agent_paths.project(settings, project)?;
        self.access_current().then_some(real)
    }

    /// Checks authorization and the setup ID. Doesn't accept paths from the interface.
    fn agent_setup(&self, setup: &str) -> Option<(ToolId, &Setup)> {
        if !self.access_current() {
            return None;
        }
        self.report.tools.iter().find_map(|tool| {
            tool.setups
                .iter()
                .find(|s| s.id == setup)
                .map(|s| (tool.id, s))
        })
    }

    /// Returns the tool's own rules, settings, skills, and hook files to back up before edits in
    /// this scope. Excludes login records and sessions.
    pub fn own_files(&self, setup: &str, project: Option<&str>) -> Vec<PathBuf> {
        let Some((setup, project)) = self.rule_scope(setup, project) else {
            return Vec::new();
        };
        let files = project.map_or(&setup.files, |p| &p.files);
        let mut paths = Vec::new();
        for file in files {
            if !file.kinds.iter().any(|kind| {
                matches!(
                    kind,
                    KindId::ClaudeMd
                        | KindId::CodexInstructions
                        | KindId::CodexRules
                        | KindId::Skills
                        | KindId::CodexSkills
                        | KindId::Hooks
                        | KindId::CodexHooks
                        | KindId::Settings
                        | KindId::CodexConfig
                )
            }) {
                continue;
            }
            let Some(entry) = self.files.get(&file.file) else {
                continue;
            };
            let Some(path) = entry.source.disk_path() else {
                continue;
            };
            if entry.credential
                || !matches!(entry.state, FileState::Text | FileState::TooLarge)
                || crate::sources::text::sensitive(path)
            {
                continue;
            }
            let Some(stamp) = &entry.stamp else { continue };
            if crate::sources::text::sensitive(&stamp.real)
                || crate::fs::paths::follow(path).as_ref() != Some(&stamp.real)
            {
                continue;
            }
            paths.push(path.to_owned());
        }
        paths.sort();
        paths.dedup();
        if self.access_current() {
            paths
        } else {
            Vec::new()
        }
    }

    /// Accepts only projects registered under the same setup in the current report. Withholds
    /// source paths when a previous authorization has expired.
    pub(super) fn rule_scope(
        &self,
        setup: &str,
        project: Option<&str>,
    ) -> Option<(&Setup, Option<&Project>)> {
        let (_, setup) = self.agent_setup(setup)?;
        let project = match project {
            Some(id) => Some(self.index.agent_paths.project(setup, id)?.0),
            None => None,
        };
        Some((setup, project))
    }
}
