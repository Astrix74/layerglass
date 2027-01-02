//! Field table for agent and global tool policies.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-runtime.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{
    TEXT_MAP, TEXTS, TOGGLE, browser::BROWSER_SSRF_POLICY, media::TOOLS_LINKS, media::TOOLS_MEDIA,
    tool_access::CODE_MODE_POLICY, tool_access::EXEC_FIELDS, tool_access::SWARM_POLICY,
    tool_access::TOOLS_BY_PROVIDER, tool_access::TOOLS_ELEVATED, tool_access::TOOLS_GITHUB_APP,
    tool_access::TOOLS_MESSAGE, tool_access::TOOLS_SUBAGENTS,
};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `tools.gatewayPolicy`.
const TOOLS_GATEWAY_POLICY: Shape = Shape::Object(
    &[
        required("allow", Shape::List(&Shape::Filled, 0)),
        field("actions", Shape::Map(&Shape::List(&Shape::Filled, 0))),
        field(
            "automations",
            Shape::Object(
                &[
                    field("scope", Shape::Word(&["caller"])),
                    field("allowCommandJobs", Shape::Switch),
                ],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `tools.web.search.openaiCodex.userLocation`.
const TOOLS_WEB_SEARCH_OPENAI_CODEX_USER_LOCATION: Shape = Shape::Object(
    &[
        field("country", Shape::Text),
        field("region", Shape::Text),
        field("city", Shape::Text),
        field("timezone", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `tools.web.search.openaiCodex`.
const TOOLS_WEB_SEARCH_OPENAI_CODEX: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("mode", Shape::Word(&["cached", "live"])),
        field("allowedDomains", TEXTS),
        field("contextSize", Shape::Word(&["low", "medium", "high"])),
        field("userLocation", TOOLS_WEB_SEARCH_OPENAI_CODEX_USER_LOCATION),
    ],
    Others::Refused,
);

/// Fields and values for `tools.web.search`.
const TOOLS_WEB_SEARCH: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("provider", Shape::Text),
        field("maxResults", Shape::PositiveWhole),
        field("timeoutSeconds", Shape::PositiveWhole),
        field("cacheTtlMinutes", Shape::Between(0.0, f64::MAX)),
        field("openaiCodex", TOOLS_WEB_SEARCH_OPENAI_CODEX),
    ],
    Others::Ignored,
);

/// Fields and values for `tools.web.fetch`.
const TOOLS_WEB_FETCH: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("provider", Shape::Text),
        field("maxChars", Shape::PositiveWhole),
        field("maxCharsCap", Shape::PositiveWhole),
        field("maxResponseBytes", Shape::PositiveWhole),
        field("timeoutSeconds", Shape::PositiveWhole),
        field("cacheTtlMinutes", Shape::Between(0.0, f64::MAX)),
        field("maxRedirects", Shape::Count),
        field("userAgent", Shape::Text),
        field("headers", TEXT_MAP),
        field("readability", Shape::Switch),
        field("useTrustedEnvProxy", Shape::Switch),
        field("ssrfPolicy", BROWSER_SSRF_POLICY),
    ],
    Others::Refused,
);

/// Fields and values for `tools.web`.
const TOOLS_WEB: Shape = Shape::Object(
    &[
        field("search", TOOLS_WEB_SEARCH),
        field("fetch", TOOLS_WEB_FETCH),
    ],
    Others::Refused,
);

/// Fields and values for `tools.github`.
const TOOLS_GITHUB: Shape = Shape::Object(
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
    ],
    Others::Refused,
);

/// Fields and values for `tools.github`.
const TOOLS_GITHUB_APP_INSTALLATION: Shape = Shape::Object(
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
    ],
    Others::Refused,
);

/// Fields and values for `tools.github`.
const GITHUB_IDENTITY: Shape = Shape::OneOf(&[TOOLS_GITHUB, TOOLS_GITHUB_APP_INSTALLATION]);

/// Fields and values for `tools.sessions`.
const TOOLS_SESSIONS: Shape = Shape::Object(
    &[
        field("visibility", Shape::Word(&["self", "tree", "agent", "all"])),
        field("allowThreadTargets", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `tools.toolSearch`.
const TOOLS_TOOL_SEARCH: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("mode", Shape::Word(&["tools", "directory"])),
        field(
            "include",
            Shape::List(
                &Shape::Object(
                    &[
                        field("source", Shape::Word(&["openclaw", "mcp", "client"])),
                        field("name", Shape::Filled),
                    ],
                    Others::Refused,
                ),
                0,
            ),
        ),
        field(
            "exclude",
            Shape::List(
                &Shape::Object(
                    &[
                        field("source", Shape::Word(&["openclaw", "mcp", "client"])),
                        field("name", Shape::Filled),
                    ],
                    Others::Refused,
                ),
                0,
            ),
        ),
        field("searchDefaultLimit", Shape::PositiveWhole),
        field("maxSearchLimit", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `tools.toolSearch`.
const TOOL_SEARCH_POLICY: Shape = Shape::OneOf(&[Shape::Switch, TOOLS_TOOL_SEARCH]);

/// Fields and values for `tools.exec`.
const TOOLS_EXEC: Shape = Shape::Object(EXEC_FIELDS, Others::Refused);

/// Fields and values for `tools.sessions_spawn.attachments`.
const TOOLS_SESSIONS_SPAWN_ATTACHMENTS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("maxTotalBytes", Shape::Between(f64::MIN, f64::MAX)),
        field("maxFiles", Shape::Between(f64::MIN, f64::MAX)),
        field("maxFileBytes", Shape::Between(f64::MIN, f64::MAX)),
        field("retainOnSessionKeep", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `tools.sessions_spawn`.
const TOOLS_SESSIONS_SPAWN: Shape = Shape::Object(
    &[field("attachments", TOOLS_SESSIONS_SPAWN_ATTACHMENTS)],
    Others::Refused,
);

/// Fields and values for `tools`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L398>
pub(super) const TOOLS: Shape = Shape::Object(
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
        field("gatewayPolicy", TOOLS_GATEWAY_POLICY),
        field("web", TOOLS_WEB),
        field("github", GITHUB_IDENTITY),
        field("media", TOOLS_MEDIA),
        field("links", TOOLS_LINKS),
        field("sessions", TOOLS_SESSIONS),
        field("loopDetection", TOGGLE),
        field("toolSearch", TOOL_SEARCH_POLICY),
        field("codeMode", CODE_MODE_POLICY),
        field("swarm", SWARM_POLICY),
        field("message", TOOLS_MESSAGE),
        field(
            "agentToAgent",
            Shape::Object(
                &[field("enabled", Shape::Switch), field("allow", TEXTS)],
                Others::Refused,
            ),
        ),
        field("elevated", TOOLS_ELEVATED),
        field("exec", TOOLS_EXEC),
        field(
            "openclaw",
            Shape::Object(
                &[field("autoApproveChanges", Shape::Switch)],
                Others::Refused,
            ),
        ),
        field(
            "fs",
            Shape::Object(&[field("workspaceOnly", Shape::Switch)], Others::Refused),
        ),
        field("subagents", TOOLS_SUBAGENTS),
        field("sandbox", TOOLS_SUBAGENTS),
        field("sessions_spawn", TOOLS_SESSIONS_SPAWN),
        field("updatePlan", Shape::Switch),
    ],
    Others::Refused,
);
