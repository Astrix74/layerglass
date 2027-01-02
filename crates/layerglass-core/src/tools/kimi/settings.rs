//! Lists every setting in `config.toml`. Kimi validates by section and skips an entire section if
//! any part is invalid. The reader explains the error at its source and marks the other affected
//! items in that section. Managed settings take precedence over user settings with the same name.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/config/configService.ts>
/// Credentials, names and policies for models and providers.
mod models;
use super::configs::{Config, Configs};
use super::policy::Policy;
use super::toml;
use super::{rows, schema, texts::SETTINGS};
use crate::model::declaration::{Reason, State};
use crate::sources::{Discovery, Fact, declarations::Origin};
use serde_json::Value;
use std::collections::HashMap;

/// A setting row with the source and type needed to compare declarations with the same name.
struct Row {
    at: Origin,
    managed: bool,
    object: bool,
}

/// Registers configuration, compares each source by key and applies restrictions last.
pub(super) fn apply(scan: &mut Discovery<'_>, configs: &Configs, policy: &Policy) {
    let mut groups: HashMap<Vec<&str>, Vec<Row>> = HashMap::new();
    for (index, config) in configs.layers.iter().enumerate() {
        scan.catalog.files[config.file].position = Some((index + 1) as u32);
        rows::each(&SETTINGS, &config.doc.data, |path, value| {
            let section = path[0];
            if section == "hooks"
                || matches!(section, "extra_skill_dirs" | "extra_agent_dirs")
                    && config.valid(section).is_some()
            {
                return;
            }
            let entry = Setting { path, value };
            if let Some(at) = entry.record(scan, config, configs, policy) {
                groups.entry(path.to_vec()).or_default().push(Row {
                    at,
                    managed: config.managed,
                    object: value.is_object(),
                });
            }
        });
    }
    for (path, list) in &groups {
        compare(scan, path, list);
    }
    for (path, list) in &groups {
        let Some(row) = list.last() else {
            continue;
        };
        if let ["background", field] = path.as_slice()
            && let Some(current) = groups
                .get(["task", field].as_slice())
                .and_then(|rows| rows.last())
        {
            scan.adopt_last(&[row.at, current.at]);
        }
        if let ["thinking", "keep"] = path.as_slice()
            && let Some(current) = groups
                .get(["model_overrides", "thinking_keep"].as_slice())
                .and_then(|rows| rows.last())
        {
            scan.adopt_last(&[row.at, current.at]);
        }
        for row in list {
            if let Some(file) = configs.unread.filter(|file| *file > row.at.file)
                && scan.fact(row.at).state == State::Selected
            {
                scan.fact(row.at)
                    .set(State::Unconfirmed, Reason::IncompleteSource, Some(file));
            }
        }
    }
}

/// Combines rules and hooks by source first. Across administrator configuration fragments,
/// concatenates only arrays of full rules and arrays of hooks.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPolicyService.ts#L126-L144>
fn compare(scan: &mut Discovery<'_>, path: &[&str], list: &[Row]) {
    let mut active = Vec::new();
    for (index, row) in list.iter().enumerate() {
        let previous = index.checked_sub(1).map(|i| &list[i]);
        if let Some(prev) = previous {
            let combines = match path {
                ["permission", "rules"] => true,
                ["permission", "deny" | "ask" | "allow"] => {
                    !prev.managed || prev.object && row.object
                }
                ["secondary_model", "models", _] if !prev.managed => false,
                _ => prev.object && row.object,
            };
            if !combines {
                let start = usize::from(
                    matches!(path, ["permission", _])
                        && !list[0].managed
                        && prev.managed
                        && path[1] != "dangerous_command_guard",
                );
                active.truncate(start);
            }
        }
        active.push(row.at);
    }
    if let Some(last) = active.last() {
        for row in list {
            if !active.iter().any(|at| at.file == row.at.file) {
                scan.fact(row.at)
                    .set(State::Overridden, Reason::HigherPriority, Some(last.file));
                scan.fact(*last)
                    .set(State::Selected, Reason::HigherPriority, Some(row.at.file));
            }
        }
    }
    for pair in active.windows(2) {
        merge(scan, &pair[..1], &pair[1..]);
    }
}

/// Links each of two declarations that take effect together to the adjacent source.
pub(super) fn merge(scan: &mut Discovery<'_>, lower: &[Origin], upper: &[Origin]) {
    if let (Some(a), Some(b)) = (lower.first(), upper.first()) {
        for &row in lower {
            scan.fact(row)
                .set(State::Selected, Reason::Merged, Some(b.file));
        }
        for &row in upper {
            scan.fact(row)
                .set(State::Selected, Reason::Merged, Some(a.file));
        }
    }
}

/// A single setting row as defined by the catalog.
struct Setting<'a> {
    path: &'a [&'a str],
    value: &'a Value,
}

impl Setting<'_> {
    /// Uses the original path to locate the setting and the documented spelling to compare it and
    /// look up its description.
    fn record(
        &self,
        scan: &mut Discovery<'_>,
        config: &Config,
        configs: &Configs,
        policy: &Policy,
    ) -> Option<Origin> {
        let path = self.path;
        let name = path.join(".");
        let (state, reason) = if let Some(wrong) = config.broken.get(path[0]) {
            rows::broken(path, wrong, &schema::CONFIG, self.value)
        } else if schema::retired(&name) || !config.managed && ignored_permission(path, self.value)
        {
            (State::Disabled, Reason::NotRead)
        } else if !self.valid() {
            (State::Invalid, Reason::InvalidDeclaration)
        } else {
            rows::status(&SETTINGS, path)
        };
        let mut fact = Fact::new(
            schema::category(path[0]),
            &name,
            state,
            reason,
            toml::at(&config.doc, path),
        );
        fact.documented = Some(path.iter().copied().map(str::to_owned).collect());
        if state == State::Selected {
            self.restrict(&mut fact, config, configs, policy);
            if path[0] == "experimental" {
                super::experimental::resolve(&mut fact, path, configs, scan.desktop);
            }
        }
        let selected = fact.state == State::Selected;
        scan.record(config.file, fact).filter(|_| selected)
    }

    /// Checks parameters without registered section-wide validation against the types their
    /// consumers require.
    fn valid(&self) -> bool {
        match self.path {
            ["model_overrides", "stream"]
            | [
                "cron",
                "debug" | "no_jitter" | "no_stale" | "disabled" | "manual_tick",
            ] => self.value.is_boolean(),
            ["model_overrides", "temperature" | "top_p"] => self.value.is_number(),
            ["model_overrides", "max_completion_tokens"] => self.value.is_i64(),
            ["model_overrides", "thinking_keep"] | ["cron", "clock"] => self.value.is_string(),
            ["cron", "poll_interval_ms"] => self.value.is_u64(),
            _ => true,
        }
    }

    /// Checks administrator restrictions and explains when startup requires credentials from the
    /// environment.
    fn restrict(&self, fact: &mut Fact, config: &Config, configs: &Configs, policy: &Policy) {
        let allowed = match self.path {
            ["models", alias] => configs.model_allowed(alias, policy),
            ["default_model"] => self
                .value
                .as_str()
                .is_none_or(|alias| configs.model_allowed(alias, policy)),
            ["default_permission_mode"] => self
                .value
                .as_str()
                .is_none_or(|mode| policy.permission_mode(mode)),
            ["permission", key] => config.managed || !blocked_permission(key, self.value, policy),
            _ => true,
        };
        if !allowed {
            fact.set(State::Disabled, Reason::SwitchedOff, policy.file());
        } else if let [
            kind @ ("models" | "providers" | "provider_registries"),
            name,
        ] = self.path
        {
            configs.credentials(fact, kind, name);
        }
    }
}

/// Ignores rules in user configuration that apply only to one turn or the current session.
fn ignored_permission(path: &[&str], value: &Value) -> bool {
    matches!(path, ["permission", "rules" | "ask" | "allow" | "deny"])
        && all_rules(value, |rule| {
            matches!(
                rule.get("scope").and_then(Value::as_str),
                Some("turn-override" | "session-runtime")
            )
        })
}

/// The administrator blocks only unmanaged rules that allow calls. A mix that includes deny or ask
/// rules still has effective entries.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/permissionRules/permissionRulesService.ts#L41-L47>
pub(super) fn blocked_permission(key: &str, value: &Value, policy: &Policy) -> bool {
    policy.managed_rules_only()
        && (key == "allow"
            || key == "rules"
                && all_rules(value, |rule| {
                    rule.get("decision").and_then(Value::as_str) == Some("allow")
                }))
}

/// Both full and shorthand rules accept a single table or a list of tables.
fn all_rules(value: &Value, check: impl Fn(&Value) -> bool) -> bool {
    match value.as_array() {
        Some(items) => !items.is_empty() && items.iter().all(check),
        None => check(value),
    }
}
