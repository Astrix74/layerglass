//! Discovers plugins in skills directories and checks whether they can load. Reads the personal and
//! current working directories separately. Excludes directory plugins in ancestors from project
//! plugins. See
//! <https://code.claude.com/docs/en/plugins/loading#plugins-shared-through-a-repository>.

use std::path::Path;

use super::{Declared, Parts, Registry, SKILLS_DIR, plugin, records};
use crate::model::PluginState;
use crate::reading::Builder;
use crate::tools::claude::settings::Effective;
use crate::tools::claude::settings::rules::customization;
use crate::{fs::walk, model::ids};

/// Where the directory plugin was found. Terminal and Desktop use different locations in worktrees.
/// The status stays unknown when the launch method is unclear.
#[derive(Clone, Copy)]
pub(super) enum DirectoryOrigin {
    /// The skills directory in the tool's personal configuration directory.
    Personal,
    /// The current working directory, including its own trust status and whether the launch
    /// location is known.
    Project {
        /// The working directory meets the project's own trust requirements.
        trusted: bool,
        /// Terminal and Desktop read different locations, and the current launch method is unknown.
        context_unknown: bool,
    },
}

/// Reads plugin manifests from one fixed skills directory. Keeps plugin details when managed policy
/// restricts loading and allows the root SKILL.md to fall back to an ordinary skill.
pub(super) fn read(
    skills: &Path,
    effective: &Effective,
    origin: DirectoryOrigin,
    b: &mut Builder,
) -> Registry {
    let mut switches = records::switches(effective, b);
    let mut plugins = Vec::new();
    let mut skill_folders = Vec::new();
    for dir in walk::folders_in(skills) {
        b.idle(true);
        let manifest = Declared::manifest(&dir, b);
        b.idle(false);
        let Some(manifest) = manifest else {
            continue;
        };
        let Some(name) = manifest.name() else {
            continue;
        };
        let id = format!("{name}@{SKILLS_DIR}");
        let switch = switches.remove(&id).unwrap_or_default();
        let mut found = plugin(Parts {
            id,
            name,
            marketplace: SKILLS_DIR.to_owned(),
            version: None,
            at: None,
            root: Some(dir.clone()),
            checked_installation: true,
            manifest: Some(manifest),
            entry: None,
            switch,
        });
        if let DirectoryOrigin::Project { .. } = origin {
            found.repository = true;
            found.item = ids::id('i', &["projectPlugin", &found.id, &Builder::key(&dir)]);
        }
        if customization::directory_plugins_blocked(effective) {
            found.state = PluginState::Restricted;
            found.asleep = false;
        } else {
            skill_folders.push(dir);
            if found.state == PluginState::On {
                match origin {
                    DirectoryOrigin::Personal => {}
                    DirectoryOrigin::Project { trusted: false, .. } => {
                        found.state = PluginState::Untrusted
                    }
                    DirectoryOrigin::Project {
                        context_unknown: true,
                        ..
                    } => found.state = PluginState::ContextUnknown,
                    DirectoryOrigin::Project { .. } => {}
                }
            }
        }
        plugins.push(found);
    }
    Registry {
        plugins,
        skill_folders,
    }
}

/// Rechecks project directory eligibility after activating dependencies so plugins with
/// defaultEnabled:false can't bypass their own trust and session location requirements.
pub(super) fn gate(plugins: &mut [super::Plugin], trusted: bool, context_unknown: bool) {
    for plugin in plugins {
        if plugin.repository && plugin.state == PluginState::On {
            if !trusted {
                plugin.state = PluginState::Untrusted;
            } else if context_unknown {
                plugin.state = PluginState::ContextUnknown;
            }
        }
    }
}
