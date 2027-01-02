//! Collects global switches for entire features, skills and commands disabled by file, and personal
//! subagents disabled by name. Merging follows
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/config-merger.ts>.
use super::configs::{Config, Loaded, Place, switch};
use super::schema;
use crate::fs::paths;
use crate::model::declaration::Category;
use crate::sources::json::Document;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Switches in personal configuration that disable entire features. The same keys have no effect in
/// project configuration.
const FEATURES: [(Category, &str); 4] = [
    (Category::Skills, "/features/skill"),
    (Category::Skills, "/skills/enabled"),
    (Category::Agents, "/features/subagent"),
    (Category::Mcp, "/features/mcp"),
];

/// The combined effect of all switches in one scan.
#[derive(Default)]
pub(super) struct Switches {
    /// Categories disabled by global switches and the files that set them.
    off: BTreeMap<Category, usize>,
    /// Switches keyed by file path, with the disabled flag and the file that sets it.
    skills: HashMap<PathBuf, (bool, usize)>,
    /// The same path-based switches for commands.
    commands: HashMap<PathBuf, (bool, usize)>,
    /// Disabled personal subagent IDs and the file that lists them.
    agents: Option<(Vec<String>, usize)>,
    /// An unreadable personal configuration that might disable any category.
    unread_personal: Option<usize>,
    /// An unreadable project configuration that might disable skills and commands.
    unread_project: Option<usize>,
    unread_agents: Option<usize>,
}

impl Switches {
    /// Reads configurations in order, starting with personal configuration and then project
    /// configurations from farthest to nearest. Later values take precedence.
    pub(super) fn new<'a>(
        configs: impl Iterator<Item = &'a Config>,
        project: Option<&Path>,
    ) -> Self {
        let mut result = Self::default();
        for config in configs {
            let personal = config.place == Place::Personal;
            if config.unknown() {
                if personal {
                    result.unread_personal = Some(config.file);
                } else {
                    result.unread_project = Some(config.file);
                }
            }
            let Some(doc) = config.used() else {
                continue;
            };
            if personal {
                for (kind, pointer) in FEATURES {
                    if switch(doc, pointer) == Some(false) {
                        result.off.entry(kind).or_insert(config.file);
                    }
                }
            }
            // Within a file, `skills` switches override `skill` switches.
            toggles(&mut result.skills, doc, "skill", config.file, project);
            toggles(&mut result.skills, doc, "skills", config.file, project);
            toggles(&mut result.commands, doc, "command", config.file, project);
        }
        result
    }

    /// Reads the subagent state file. If parsing fails, ZCode treats it as disabling no subagents.
    pub(super) fn agents_state(&mut self, file: usize, state: &Loaded) {
        match state {
            Loaded::Used(doc) => {
                let ids = doc.data.get("disabledAgentIds").and_then(Value::as_array);
                let ids = ids
                    .into_iter()
                    .flatten()
                    .filter_map(|id| id.as_str().map(str::to_owned))
                    .collect();
                self.agents = Some((ids, file));
            }
            Loaded::Rejected(_) => {}
            Loaded::Unknown => self.unread_agents = Some(file),
        }
    }

    /// The file that disables an entire feature.
    pub(super) fn off(&self, kind: Category) -> Option<usize> {
        self.off.get(&kind).copied()
    }

    /// Returns the file that disables a skill. Checks both registered and resolved paths. `alias`
    /// resolves a registered path to its actual path.
    pub(super) fn skill(
        &self,
        path: &Path,
        real: &Path,
        alias: impl Fn(&Path) -> Option<PathBuf>,
    ) -> Option<usize> {
        self.skills.iter().find_map(|(target, &(disabled, file))| {
            let same = target == path
                || target == real
                || alias(target).is_some_and(|target| target == real);
            (disabled && same).then_some(file)
        })
    }

    /// Returns the file that disables a command. Compares only registered paths.
    pub(super) fn command(&self, path: &Path) -> Option<usize> {
        self.commands
            .get(path)
            .and_then(|&(disabled, file)| disabled.then_some(file))
    }

    /// When no project is open, a relative path switch can disable only files whose paths end with
    /// that relative path.
    pub(super) fn possible(&self, kind: Category, path: &Path) -> Option<usize> {
        let toggles = match kind {
            Category::Skills => &self.skills,
            Category::Commands => &self.commands,
            _ => return None,
        };
        toggles
            .iter()
            .filter_map(|(target, &(off, file))| {
                (off && target.is_relative()
                    && !target.as_os_str().is_empty()
                    && path.ends_with(target))
                .then_some(file)
            })
            .max()
    }

    /// Returns the file that disables a personal subagent. Names are case-insensitive.
    pub(super) fn agent(&self, name: &str) -> Option<usize> {
        let id = format!("user:user:{}", name.trim().to_lowercase());
        let (ids, file) = self.agents.as_ref()?;
        ids.contains(&id).then_some(*file)
    }

    /// An unreadable file that might disable a category. `personal` indicates that the item comes
    /// from a personal directory.
    pub(super) fn unread(&self, kind: Category, personal: bool) -> Option<usize> {
        self.unread_personal.or(match kind {
            Category::Agents if personal => self.unread_agents,
            Category::Skills | Category::Commands => self.unread_project,
            _ => None,
        })
    }
}

/// Reads a section of switches keyed by path. Each later entry replaces the earlier one in full, so
/// even omitting `enable` cancels an earlier disable setting.
fn toggles(
    result: &mut HashMap<PathBuf, (bool, usize)>,
    doc: &Document,
    key: &str,
    file: usize,
    project: Option<&Path>,
) {
    let Some(entries) = doc.data.get(key).and_then(Value::as_object) else {
        return;
    };
    for (path, value) in entries {
        let path = if schema::absolute(path) {
            PathBuf::from(path)
        } else if key == "skills" {
            continue;
        } else {
            project.unwrap_or(Path::new("")).join(path)
        };
        let disabled = value.get("enable") == Some(&Value::Bool(false));
        result.insert(paths::normalize(&path), (disabled, file));
    }
}
