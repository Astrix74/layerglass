//! Field table for MCP, skills, and plugins.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.mcp-server.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-support.ts>
use super::{FREE, SECRET, TEXT_MAP, TEXTS};
use crate::format::shape::{Others, Shape, field};

/// Fields and values for `nodeHost.mcp.servers.oauth`.
const MCP_SERVER_OAUTH: Shape = Shape::Object(
    &[
        field("identity", Shape::Word(&["shared", "per-requester"])),
        field("authProfileId", Shape::Filled),
        field("scope", Shape::Filled),
        field("redirectUrl", Shape::Text),
        field("clientMetadataUrl", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `nodeHost.mcp.servers.toolFilter`.
const MCP_SERVER_TOOL_FILTER: Shape = Shape::Object(
    &[
        field("include", Shape::List(&Shape::Filled, 1)),
        field("exclude", Shape::List(&Shape::Filled, 1)),
    ],
    Others::Refused,
);

/// Fields and values for `nodeHost.mcp.servers.codex`.
const MCP_SERVER_CODEX: Shape = Shape::Object(
    &[
        field("agents", Shape::List(&Shape::Text, 1)),
        field(
            "defaultToolsApprovalMode",
            Shape::Word(&["auto", "prompt", "approve"]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `nodeHost.mcp.servers`.
pub(super) const MCP_SERVER: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("command", Shape::Text),
        field("args", TEXTS),
        field("env", Shape::Map(&Shape::Scalar)),
        field("cwd", Shape::Text),
        field("url", Shape::Filled),
        field(
            "transport",
            Shape::Word(&["stdio", "sse", "streamable-http"]),
        ),
        field("headers", Shape::Map(&Shape::Scalar)),
        field("connectionTimeoutMs", Shape::Positive),
        field("requestTimeoutMs", Shape::Positive),
        field("supportsParallelToolCalls", Shape::Switch),
        field("auth", Shape::Word(&["oauth"])),
        field("oauth", MCP_SERVER_OAUTH),
        field("sslVerify", Shape::Switch),
        field("clientCert", Shape::Text),
        field("clientKey", Shape::Text),
        field("toolFilter", MCP_SERVER_TOOL_FILTER),
        field("codex", MCP_SERVER_CODEX),
    ],
    Others::Ignored,
);

/// Fields and values for `mcp.apps`.
const MCP_APPS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("sandboxOrigin", Shape::Filled),
        field("sandboxPort", Shape::Whole(1, 65535)),
    ],
    Others::Refused,
);

/// Fields and values for `mcp`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L540>
pub(super) const MCP: Shape = Shape::Object(
    &[
        field("sessionIdleTtlMs", Shape::Between(0.0, f64::MAX)),
        field("servers", Shape::Map(&MCP_SERVER)),
        field("apps", MCP_APPS),
    ],
    Others::Refused,
);

/// Fields and values for `skills.install`.
const SKILLS_INSTALL: Shape = Shape::Object(
    &[
        field("preferBrew", Shape::Switch),
        field("nodeManager", Shape::Word(&["npm", "pnpm", "yarn", "bun"])),
        field("allowUploadedArchives", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `skills.limits`.
const SKILLS_LIMITS: Shape = Shape::Object(
    &[
        field("maxCandidatesPerRoot", Shape::PositiveWhole),
        field("maxSkillsLoadedPerSource", Shape::PositiveWhole),
        field("maxSkillsInPrompt", Shape::Count),
        field("maxSkillsPromptChars", Shape::Count),
        field("maxSkillFileBytes", Shape::Count),
    ],
    Others::Refused,
);

/// Fields and values for `skills.entries`.
const SKILLS_ENTRIES: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("apiKey", SECRET),
        field("env", TEXT_MAP),
        field("config", FREE),
    ],
    Others::Refused,
);

/// Fields and values for `skills`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L541>
pub(super) const SKILLS: Shape = Shape::Object(
    &[
        field("allowBundled", TEXTS),
        field(
            "load",
            Shape::Object(
                &[
                    field("extraDirs", TEXTS),
                    field("allowSymlinkTargets", TEXTS),
                    field("watch", Shape::Switch),
                ],
                Others::Refused,
            ),
        ),
        field("install", SKILLS_INSTALL),
        field("limits", SKILLS_LIMITS),
        field("entries", Shape::Map(&SKILLS_ENTRIES)),
    ],
    Others::Refused,
);

/// Fields and values for `plugins.entries.hooks`.
const PLUGINS_ENTRIES_HOOKS: Shape = Shape::Object(
    &[
        field("allowPromptModification", Shape::Switch),
        field("allowConversationAccess", Shape::Switch),
        field("allowModelRequest", Shape::Switch),
        field("timeoutMs", Shape::Whole(1, 600_000)),
        field("timeouts", Shape::Map(&Shape::Whole(1, 600_000))),
    ],
    Others::Refused,
);

/// Fields and values for `plugins.entries.llm`.
const PLUGINS_ENTRIES_LLM: Shape = Shape::Object(
    &[
        field("allowModelOverride", Shape::Switch),
        field("allowedModels", TEXTS),
        field("allowedCompletionModels", TEXTS),
        field("allowAuthProfileOverride", Shape::Switch),
        field("allowAgentIdOverride", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `plugins.entries`.
const PLUGINS_ENTRIES: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("allowMetrics", Shape::Switch),
        field("memoryBackend", Shape::Switch),
        field("hooks", PLUGINS_ENTRIES_HOOKS),
        field(
            "subagent",
            Shape::Object(
                &[
                    field("allowModelOverride", Shape::Switch),
                    field("allowedModels", TEXTS),
                ],
                Others::Refused,
            ),
        ),
        field("llm", PLUGINS_ENTRIES_LLM),
        field("config", FREE),
    ],
    Others::Refused,
);

/// Fields and values for `plugins`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L572>
pub(super) const PLUGINS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("allow", TEXTS),
        field("deny", TEXTS),
        field(
            "load",
            Shape::Object(&[field("paths", TEXTS)], Others::Refused),
        ),
        field(
            "slots",
            Shape::Object(
                &[
                    field("memory", Shape::Text),
                    field("contextEngine", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
        field("entries", Shape::Map(&PLUGINS_ENTRIES)),
    ],
    Others::Refused,
);
