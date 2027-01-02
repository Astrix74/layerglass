//! Uses the Kimi Code skill's type, front matter switches and parent skill to determine how users
//! can invoke it and whether the model can see it.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/types.ts#L87-L96>
use crate::format::json::{Json, Node};
use crate::sources::Fact;

/// The two invocation permissions specified in the front matter.
pub(super) struct Skill {
    manual: bool,
    automatic: bool,
    field: Option<&'static str>,
}

impl Skill {
    /// The last occurrence of `disableModelInvocation` wins across all three spellings.
    /// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/parser.ts#L124-L129>
    pub(super) fn read(kind: Option<&str>, header: Option<&Node>) -> Self {
        if matches!(kind, Some("flow" | "reference")) {
            return Self {
                manual: kind == Some("flow"),
                automatic: false,
                field: Some("type"),
            };
        }
        let keys = [
            "disableModelInvocation",
            "disable-model-invocation",
            "disable_model_invocation",
        ];
        let flag = header
            .and_then(Node::members)
            .unwrap_or_default()
            .iter()
            .rev()
            .find_map(|item| {
                let key = keys.into_iter().find(|key| *key == item.name)?;
                Some((key, matches!(item.value.value, Json::Bool(true))))
            });
        Self {
            manual: true,
            automatic: !flag.is_some_and(|(_, off)| off),
            field: flag.map(|(key, _)| key),
        }
    }

    /// Users invoke child skills directly by their full names. The model's automatic discovery list
    /// omits them. See
    /// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/apps/kimi-code/src/tui/commands/skills.ts#L43-L65>
    /// and
    /// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/registry.ts#L183-L207>.
    pub(super) fn apply(self, fact: &mut Fact, child: bool) {
        let prefix = if child { "/" } else { "/skill:" };
        fact.invocation(
            self.manual.then(|| format!("{prefix}{}", fact.key)),
            Some(self.automatic && !child),
            self.field.as_slice(),
        );
    }
}
