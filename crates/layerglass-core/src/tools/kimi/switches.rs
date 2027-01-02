//! Skill switches in `skills.config`. Each entry specifies a skill name or path. Later entries take
//! precedence.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/skillDisablePolicy.ts>
use super::configs::Configs;
use crate::fs::paths;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The skill a switch targets.
enum Target {
    /// A case-insensitive skill name.
    Name(String),
    /// The absolute path to `SKILL.md`. This lookup doesn't expand `~`, so a path written as `~/…`
    /// matches no skills.
    Path(PathBuf),
}

/// All switches in source order.
#[derive(Default)]
pub(super) struct Switches {
    rules: Vec<(Target, bool)>,
    pub file: Option<usize>,
}

impl Switches {
    /// Extracts the effective list of switches.
    pub(super) fn new(configs: &Configs) -> Self {
        let Some((config, list)) = configs.effective(&["skills", "config"]) else {
            return Self::default();
        };
        let rules = list.as_array().into_iter().flatten().filter_map(|item| {
            let text = |key: &str| item.get(key).and_then(Value::as_str);
            let target = match text("name") {
                Some(name) => Target::Name(name.to_lowercase()),
                None => Target::Path(paths::normalize(Path::new(text("path")?))),
            };
            Some((target, item.get("enabled") == Some(&Value::Bool(true))))
        });
        Self {
            rules: rules.collect(),
            file: Some(config.file),
        }
    }

    /// Whether a skill is disabled. `names` lists the names to match, with or without the plugin ID
    /// for plugin skills. `path` is the registered path and `real` is the location after following
    /// links. `resolve` maps another entry point to its actual location.
    pub(super) fn off<'a>(
        &self,
        names: &[&str],
        path: &Path,
        real: &Path,
        resolve: impl Fn(&Path) -> Option<&'a Path>,
    ) -> bool {
        let names: Vec<_> = names.iter().map(|name| name.to_lowercase()).collect();
        let last = self.rules.iter().rev().find(|(target, _)| match target {
            Target::Name(wanted) => names.contains(wanted),
            Target::Path(wanted) => {
                wanted == path || wanted == real || resolve(wanted) == Some(real)
            }
        });
        last.is_some_and(|(_, on)| !on)
    }
}
