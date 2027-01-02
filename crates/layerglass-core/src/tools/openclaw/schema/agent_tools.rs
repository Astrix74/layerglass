//! Field table for individual agents' tool permissions.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-runtime.ts>
use super::{
    TEXTS, TOGGLE, tool_access::CODE_MODE_POLICY, tool_access::EXEC_FIELDS,
    tool_access::SWARM_POLICY, tool_access::TOOLS_BY_PROVIDER, tool_access::TOOLS_ELEVATED,
    tool_access::TOOLS_GITHUB_APP, tool_access::TOOLS_MESSAGE, tool_access::TOOLS_SUBAGENTS,
};
use crate::format::shape::{Field, Others, Shape, field, required};

/// In addition to general execution permissions, an agent can specify which machines may run
/// commands.
const AGENT_TOOLS_EXEC: Shape = Shape::Object(&agent_exec_fields(), Others::Refused);

/// Preserves global field order and appends the agent's machine allow list.
const fn agent_exec_fields() -> [Field; EXEC_FIELDS.len() + 1] {
    let machines = field("allowMachines", Shape::List(&Shape::Utf16Length(1, 48), 0));
    let mut fields = [machines; EXEC_FIELDS.len() + 1];
    fields
        .split_at_mut(EXEC_FIELDS.len())
        .0
        .copy_from_slice(EXEC_FIELDS);
    fields
}

/// Fields and values for `agents.entries.tools.github`.
const AGENT_TOOLS_GITHUB: Shape = Shape::Object(
    &[
        required("profileId", Shape::Text),
        field(
            "gitAuthor",
            Shape::Object(
                &[field("name", Shape::Filled), field("email", Shape::Filled)],
                Others::Refused,
            ),
        ),
        field("kind", Shape::Word(&["oauth"])),
        field("allowInSandbox", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `agents.entries.tools.github`.
const AGENT_TOOLS_GITHUB_APP_INSTALLATION: Shape = Shape::Object(
    &[
        required("profileId", Shape::Text),
        field(
            "gitAuthor",
            Shape::Object(
                &[field("name", Shape::Filled), field("email", Shape::Filled)],
                Others::Refused,
            ),
        ),
        required("kind", Shape::Word(&["app-installation"])),
        required("app", TOOLS_GITHUB_APP),
        field("allowInSandbox", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `agents.entries.tools.github`.
const AGENT_GITHUB_IDENTITY: Shape =
    Shape::OneOf(&[AGENT_TOOLS_GITHUB, AGENT_TOOLS_GITHUB_APP_INSTALLATION]);

/// Fields and values for `agents.entries.tools`.
pub(super) const AGENT_TOOLS: Shape = Shape::Object(
    &[
        field(
            "profile",
            Shape::Word(&["minimal", "coding", "messaging", "full"]),
        ),
        field("allow", TEXTS),
        field("alsoAllow", TEXTS),
        field("deny", TEXTS),
        field("byProvider", Shape::Map(&TOOLS_BY_PROVIDER)),
        field(
            "toolsBySender",
            Shape::Map(&Shape::Object(
                &[
                    field("allow", TEXTS),
                    field("alsoAllow", TEXTS),
                    field("deny", TEXTS),
                ],
                Others::Refused,
            )),
        ),
        field("codeMode", CODE_MODE_POLICY),
        field("swarm", SWARM_POLICY),
        field("elevated", TOOLS_ELEVATED),
        field("exec", AGENT_TOOLS_EXEC),
        field(
            "openclaw",
            Shape::Object(
                &[field("autoApproveChanges", Shape::Switch)],
                Others::Refused,
            ),
        ),
        field("github", AGENT_GITHUB_IDENTITY),
        field(
            "fs",
            Shape::Object(&[field("workspaceOnly", Shape::Switch)], Others::Refused),
        ),
        field("loopDetection", TOGGLE),
        field(
            "agentToAgent",
            Shape::Object(&[field("send", TEXTS)], Others::Refused),
        ),
        field("message", TOOLS_MESSAGE),
        field("sandbox", TOOLS_SUBAGENTS),
    ],
    Others::Refused,
);
