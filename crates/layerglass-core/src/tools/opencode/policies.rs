//! OpenCode 2.x merges configuration before removing resources by policy. Among ordinary files,
//! those loaded earlier take precedence. Within a file, the last matching statement wins.
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/managed-policy.ts#L10-L43>
use super::{extensions, providers::legacy_id, wildcard::matches};
use crate::format::json::Step;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{At, Discovery, Fact};
use regex::Regex;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path, sync::LazyLock};

/// Only the main configuration can supply policies, server plugins, or web search providers during
/// a scan.
#[derive(Default)]
pub(super) struct Policies {
    statements: Vec<Statement>,
    gaps: Vec<usize>,
    search: BTreeMap<usize, String>,
    /// Plugin package names or paths listed in settings, indexed by file, whether the key is the
    /// legacy `plugin`, and list position.
    plugins: BTreeMap<(usize, bool, usize), String>,
}

/// Each rule handles one action. Variables make a match possible but uncertain.
struct Statement {
    file: usize,
    action: &'static str,
    resource: String,
    deny: bool,
    conditional: bool,
}

/// Numbers are statement positions in priority order. When two independent actions can disable a
/// resource, a definite denial takes precedence.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Decision {
    Allow(usize),
    Runtime(usize),
    Deny(usize),
}

impl Decision {
    /// A potential match needs runtime confirmation only if it could change the outcome.
    fn update(&mut self, index: usize, rule: &Statement, possible: bool) {
        if possible || rule.conditional {
            if matches!(self, Self::Runtime(_)) || rule.deny != matches!(self, Self::Deny(_)) {
                *self = Self::Runtime(index);
            }
        } else if rule.deny {
            *self = Self::Deny(index);
        } else {
            *self = Self::Allow(index);
        }
    }
}

impl Policies {
    /// Converts legacy provider lists to policies, then appends experimental and current policy
    /// statements. Discards invalid entries individually.
    /// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/normalize.ts#L449-L494>
    pub(super) fn read(&mut self, file: usize, data: &Value) {
        for (name, deny) in [("enabled_providers", false), ("disabled_providers", true)] {
            if let Some(items) = data[name].as_array() {
                if !deny && (items.is_empty() || items.iter().any(Value::is_string)) {
                    self.add(file, "provider.use", "*", "deny");
                }
                for id in items.iter().filter_map(Value::as_str) {
                    self.add(
                        file,
                        "provider.use",
                        legacy_id(id),
                        if deny { "deny" } else { "allow" },
                    );
                }
            }
        }
        for list in [&data["experimental"]["policies"], &data["policies"]] {
            for item in list.as_array().into_iter().flatten() {
                if let (Some(action), Some(resource), Some(effect)) = (
                    item["action"].as_str(),
                    item["resource"].as_str(),
                    item["effect"].as_str(),
                ) {
                    self.add(file, action, resource, effect);
                }
            }
        }
        if let Some(id) = data["websearch"]["provider"]
            .as_str()
            .filter(|id| *id != "random")
        {
            self.search.insert(file, id.to_owned());
        }
        for name in ["plugin", "plugins"] {
            for (i, item) in data[name].as_array().into_iter().flatten().enumerate() {
                let target = match item {
                    Value::String(s) if s.starts_with('-') => continue,
                    Value::String(s) => Some(s.as_str()),
                    Value::Array(_) => item[0].as_str(),
                    _ => item["package"].as_str(),
                };
                if let Some(spec) = target
                    && spec != "*"
                    && !spec.ends_with(".*")
                    && !spec.starts_with("opencode.")
                {
                    self.plugins
                        .insert((file, name == "plugin", i), spec.to_owned());
                }
            }
        }
    }

    /// Replaces the legacy `integration.use` prefix with the corresponding actions. Variables in
    /// actions and values indicate only a possible match.
    /// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/config/policy.ts#L45-L65>
    fn add(&mut self, file: usize, action: &str, resource: &str, effect: &str) {
        static VARIABLE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\{(?:env|file):[^}]+\}").unwrap());
        let conditional = [action, resource, effect]
            .into_iter()
            .any(|s| VARIABLE.is_match(s));
        let possible = |text: &str, word: &str| {
            text == word
                || VARIABLE.is_match(text) && matches(word, &VARIABLE.replace_all(text, "*"))
        };
        let resource = VARIABLE.replace_all(resource, "*");
        for kind in [
            "provider.use",
            "websearch.use",
            "integration.use",
            "mcp.use",
            "skill.use",
            "plugin.use",
        ] {
            if !possible(action, kind) {
                continue;
            }
            let (kind, target) = match (kind, resource.split_once(':')) {
                ("integration.use", Some(("mcp", rest))) => ("mcp.use", rest),
                ("integration.use", Some(("skill", rest))) => ("skill.use", rest),
                ("integration.use", Some(("plugin", rest))) => ("plugin.use", rest),
                _ => (kind, resource.as_ref()),
            };
            for value in ["allow", "deny"] {
                if possible(effect, value) {
                    self.statements.push(Statement {
                        file,
                        action: kind,
                        resource: target.to_owned(),
                        deny: value == "deny",
                        conditional,
                    });
                }
            }
        }
    }

    /// An unreadable file could allow resources denied by lower-priority files.
    pub(super) fn missing(&mut self, file: usize) {
        self.gaps.push(file);
    }

    /// Moves administrator policies to the front. Managed preferences and system directories take
    /// precedence in reverse load order.
    /// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config.ts#L364-L434>
    pub(super) fn apply(mut self, scan: &mut Discovery<'_>) {
        if self.statements.is_empty() {
            return;
        }
        let priority = |file: usize| match scan.catalog.files[file].scope {
            Scope::Managed | Scope::System => (true, file),
            _ => (false, usize::MAX - file),
        };
        self.statements.sort_by_key(|s| priority(s.file));
        let gap = self.gaps.iter().copied().max_by_key(|&file| priority(file));
        let weaker = self
            .statements
            .partition_point(|s| gap.is_some_and(|file| priority(s.file) < priority(file)));
        for (i, row) in scan.catalog.files.iter_mut().enumerate() {
            for fact in &mut row.facts {
                match self.decision(i, row.kind, &scan.catalog.paths[i], fact) {
                    Decision::Allow(_) => (),
                    Decision::Runtime(n) => fact.set(
                        State::Unconfirmed,
                        Reason::RuntimeRequired,
                        Some(self.statements[n].file),
                    ),
                    Decision::Deny(n) if n < weaker => {
                        fact.set(State::Unconfirmed, Reason::IncompleteSource, gap)
                    }
                    Decision::Deny(n) => fact.set(
                        State::Disabled,
                        Reason::SwitchedOff,
                        Some(self.statements[n].file),
                    ),
                }
            }
        }
    }

    /// For merged resources, updates only items marked "In use". Plugins haven't run, so Layerglass
    /// can only check whether policy blocks a plugin marked "Declared".
    /// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/policy.ts#L48-L96>
    fn decision(&self, file: usize, kind: Category, path: &Path, fact: &Fact) -> Decision {
        let at = match &fact.at {
            At::Path(p) => p.as_slice(),
            _ => &[],
        };
        let (action, id) = match (fact.kind, fact.state, at) {
            (Category::Providers, State::Selected, [Step::Name(key), Step::Name(id)]) => (
                "provider.use",
                if key == "provider" {
                    legacy_id(id)
                } else {
                    id.as_str()
                },
            ),
            (Category::Settings, State::Selected, [Step::Name(key), Step::Name(field)])
                if key == "websearch"
                    && field == "provider"
                    && let Some(id) = self.search.get(&file) =>
            {
                ("websearch.use", id.as_str())
            }
            (Category::Mcp, State::Selected, [.., Step::Name(id)]) => ("mcp.use", id.as_str()),
            (Category::Skills, State::Selected, _) if kind == Category::Skills => {
                ("skill.use", fact.key.as_str())
            }
            (Category::Plugins, State::Declared, _) if kind == Category::Plugins => {
                let target = if path.file_name().and_then(|s| s.to_str()) == Some(&fact.key) {
                    path
                } else {
                    path.parent().unwrap_or(path)
                };
                return self.check("plugin.use", target.to_str(), None);
            }
            (Category::Plugins, State::Declared, [Step::Name(key), Step::Place(i)])
                if let Some(spec) = self.plugins.get(&(file, key == "plugin", *i)) =>
            {
                let target = extensions::plugin_target(path, spec);
                return self.check("plugin.use", target.as_deref(), Some(spec));
            }
            _ => return Decision::Allow(0),
        };
        let direct = self.check(action, Some(id), None);
        if matches!(action, "websearch.use" | "provider.use") {
            direct.max(self.integration(id))
        } else {
            direct
        }
    }

    /// Plugin deny statements also check the original declaration. If the installation source can't
    /// be inferred, a later allow statement might match that source.
    /// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/plugin/module.ts#L50-L77>
    fn check(&self, action: &str, id: Option<&str>, spec: Option<&str>) -> Decision {
        let mut result = Decision::Allow(0);
        for (i, s) in self.statements.iter().enumerate() {
            if s.action != action {
                continue;
            }
            if id.is_some_and(|name| matches(name, &s.resource))
                || s.deny && spec.is_some_and(|name| matches(name, &s.resource))
                || !s.deny && id.is_none() && spec.is_some()
            {
                result.update(i, s, false);
            }
        }
        result
    }

    /// Evaluates cases with and without an account separately. A statement matching only some
    /// accounts needs runtime confirmation if it could change the outcome.
    /// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/managed-policy.ts#L102-L125>
    fn integration(&self, id: &str) -> Decision {
        let mut rules = self
            .statements
            .iter()
            .enumerate()
            .filter(|(_, s)| s.action == "integration.use")
            .peekable();
        if rules.peek().is_none() {
            return Decision::Allow(0);
        }
        let prefix = format!("{id}#");
        let mut bare = Decision::Allow(0);
        let mut account = Decision::Allow(0);
        for (i, s) in rules {
            let pattern = s.resource.as_str();
            if matches(id, pattern) {
                bare.update(i, s, false);
            }
            if pattern.ends_with('*') && matches(&prefix, pattern) {
                account.update(i, s, false);
            } else if pattern
                .split_once('#')
                .is_some_and(|(name, _)| matches(id, name))
                || pattern
                    .split_once(['*', '?'])
                    .is_some_and(|(text, _)| prefix.starts_with(text) || text.starts_with(&prefix))
            {
                account.update(i, s, true);
            }
        }
        match (bare, account) {
            (Decision::Deny(a), Decision::Deny(b)) => Decision::Deny(a.min(b)),
            (Decision::Allow(_), Decision::Allow(_)) => bare,
            (Decision::Allow(a), Decision::Deny(b)) | (Decision::Deny(a), Decision::Allow(b)) => {
                Decision::Runtime(a.max(b))
            }
            (Decision::Runtime(n), _) | (_, Decision::Runtime(n)) => Decision::Runtime(n),
        }
    }
}
