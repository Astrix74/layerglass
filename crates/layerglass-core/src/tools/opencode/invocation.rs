//! Determines how to invoke skills, commands, and agents from OpenCode skill IDs, command names,
//! and merged agent modes. <https://opencode.ai/docs/skills/#loading>
//! <https://opencode.ai/docs/agents/#selection>
use crate::model::declaration::Category;
use crate::sources::Fact;
use serde_json::Value;

/// Users select primary agents. Models delegate tasks to subagents.
#[derive(Clone, Copy)]
enum Mode {
    Primary,
    Subagent,
    All,
}

/// When an agent has multiple definitions, each switch takes its last explicit value independently.
#[derive(Default, Clone, Copy)]
pub(super) struct AgentAccess {
    mode: Option<Mode>,
    hidden: Option<bool>,
}

impl AgentAccess {
    /// Preserves earlier values for omitted fields.
    pub(super) fn merge(&mut self, next: Self) {
        self.mode = next.mode.or(self.mode);
        self.hidden = next.hidden.or(self.hidden);
    }

    /// Hidden agents appear in neither the picker nor the delegation list. New agents default to
    /// primary mode only. Agents recreated after removal don't inherit built-in settings.
    /// <https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/plugin/agent.ts#L64-L121>
    pub(super) fn apply(self, fact: &mut Fact, inherits: bool) {
        let id = if inherits { fact.key.as_str() } else { "" };
        let default = match id {
            "explore" | "general" => Mode::Subagent,
            _ => Mode::Primary,
        };
        let mode = self.mode.unwrap_or(default);
        let hidden = self
            .hidden
            .unwrap_or(matches!(id, "title" | "summary" | "compaction"));
        let mut fields = Vec::new();
        if self.mode.is_some() {
            fields.push("mode");
        }
        if self.hidden.is_some() {
            fields.push("hidden");
        }
        fact.invocation(
            (!hidden && !matches!(mode, Mode::Subagent)).then(|| "/agents".into()),
            Some(!hidden && !matches!(mode, Mode::Primary)),
            &fields,
        );
    }
}

/// Evaluates agents after merging their definitions. Each skill and command has a complete
/// definition of its own. Legacy `mode` settings and directories always specify primary agents.
/// <https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/config/normalize.ts#L153-L156>
/// <https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/config/plugin/agent.ts#L192>
pub(super) fn read(fact: &mut Fact, node: &Value, primary: bool) -> AgentAccess {
    match fact.kind {
        Category::Agents => {
            return AgentAccess {
                mode: if primary {
                    Some(Mode::Primary)
                } else {
                    match node.get("mode").and_then(Value::as_str) {
                        Some("primary") => Some(Mode::Primary),
                        Some("subagent") => Some(Mode::Subagent),
                        Some("all") => Some(Mode::All),
                        _ => None,
                    }
                },
                hidden: node.get("hidden").and_then(Value::as_bool),
            };
        }
        Category::Commands => fact.invocation(Some(format!("/{}", fact.key)), None, &[]),
        Category::Skills => skill(fact, node),
        _ => {}
    }
    AgentAccess::default()
}

/// Metadata takes precedence over compatibility switches. Skills without descriptions stay out of
/// the model's skill list.
fn skill(fact: &mut Fact, node: &Value) {
    let auto = node
        .get("metadata")
        .and_then(|m| m.get("opencode/autoinvoke"))
        .and_then(boolean);
    let blocked = node.get("disable-model-invocation").and_then(boolean);
    let (automatic, field) = match (auto, blocked) {
        (Some(on), _) => (on, Some("metadata.opencode/autoinvoke")),
        (_, Some(off)) => (!off, Some("disable-model-invocation")),
        _ => (true, None),
    };
    let described = node
        .get("description")
        .and_then(Value::as_str)
        .is_some_and(|d| !d.is_empty());
    fact.invocation(
        Some(format!("@{}", fact.key)),
        Some(automatic && described),
        field.as_slice(),
    );
}

/// Skill switches accept booleans, numbers, and several string forms.
/// <https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/config/plugin/skill-file.ts#L23-L50>
fn boolean(value: &Value) -> Option<bool> {
    if let Some(on) = value.as_bool() {
        return Some(on);
    }
    if let Some(number) = value.as_f64() {
        return (number == 0.0 || number == 1.0).then_some(number == 1.0);
    }
    match value.as_str()?.trim().to_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}
