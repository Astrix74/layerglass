//! Field table for tool options shared by agent and global policies.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-runtime.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.github-identity.ts>
use super::{SECRET, TEXTS, TOGGLE};
use crate::format::shape::{Field, Others, Shape, field, required};

/// Command execution permissions available globally and per agent.
pub(super) const EXEC_FIELDS: &[Field] = &[
    field("host", Shape::Word(&["auto", "sandbox", "gateway", "node"])),
    field(
        "mode",
        Shape::Word(&["deny", "allowlist", "ask", "auto", "full"]),
    ),
    field("security", Shape::Word(&["deny", "allowlist", "full"])),
    field("ask", Shape::Word(&["off", "on-miss", "always"])),
    field("node", Shape::Text),
    field("pathPrepend", TEXTS),
    field("safeBins", TEXTS),
    field("strictInlineEval", Shape::Switch),
    field("commandHighlighting", Shape::Switch),
    field("grantExpiryDays", Shape::Whole(1, 3650)),
    field("safeBinTrustedDirs", TEXTS),
    field("safeBinProfiles", Shape::Map(&TOOLS_EXEC_SAFE_BIN_PROFILES)),
    field("reviewer", TOOLS_EXEC_REVIEWER),
    field("backgroundMs", Shape::PositiveWhole),
    field("approvalRunningNoticeMs", Shape::Count),
    field("timeoutSeconds", Shape::PositiveWhole),
    field("cleanupMs", Shape::PositiveWhole),
    field("notifyOnExit", Shape::Switch),
    field("notifyOnExitEmptySuccess", Shape::Switch),
    field("applyPatch", TOOLS_EXEC_APPLY_PATCH),
];

/// Fields and values for `tools.byProvider`.
pub(super) const TOOLS_BY_PROVIDER: Shape = Shape::Object(
    &[
        field("allow", TEXTS),
        field("alsoAllow", TEXTS),
        field("deny", TEXTS),
        field(
            "profile",
            Shape::Word(&["minimal", "coding", "messaging", "full"]),
        ),
        field(
            "exec",
            Shape::Object(
                &[field(
                    "mode",
                    Shape::Word(&["deny", "allowlist", "ask", "auto", "full"]),
                )],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `tools.github.app`.
pub(super) const TOOLS_GITHUB_APP: Shape = Shape::Object(
    &[
        required("appId", Shape::PositiveWhole),
        required("installationId", Shape::PositiveWhole),
        required("accountId", Shape::PositiveWhole),
        required(
            "repositories",
            Shape::BoundedList(
                &Shape::Object(
                    &[
                        required("id", Shape::PositiveWhole),
                        required("fullName", Shape::Text),
                    ],
                    Others::Refused,
                ),
                1,
                100,
            ),
        ),
        required("permissions", Shape::Map(&Shape::Word(&["read", "write"]))),
        required("privateKey", SECRET),
        required("keyVersion", Shape::TrimmedUtf16Length(1, 256)),
    ],
    Others::Refused,
);

/// Fields and values for `tools.codeMode`.
const TOOLS_CODE_MODE: Shape = Shape::Object(
    &[
        field(
            "enabled",
            Shape::OneOf(&[Shape::Switch, Shape::Word(&["auto"])]),
        ),
        field("executor", Shape::Word(&["node", "quickjs"])),
        field("mode", Shape::Word(&["only"])),
        field("timeoutMs", Shape::PositiveWhole),
        field("memoryLimitBytes", Shape::PositiveWhole),
        field("maxOutputBytes", Shape::PositiveWhole),
        field("maxSnapshotBytes", Shape::PositiveWhole),
        field("maxPendingToolCalls", Shape::PositiveWhole),
        field("snapshotTtlSeconds", Shape::PositiveWhole),
        field("searchDefaultLimit", Shape::PositiveWhole),
        field("maxSearchLimit", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `tools.codeMode`.
pub(super) const CODE_MODE_POLICY: Shape =
    Shape::OneOf(&[Shape::Switch, TOOLS_CODE_MODE, Shape::Word(&["auto"])]);

/// Fields and values for `tools.swarm`.
const TOOLS_SWARM: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("maxConcurrent", Shape::PositiveWhole),
        field("maxChildrenPerGroup", Shape::PositiveWhole),
        field("maxTotalPerGroup", Shape::PositiveWhole),
        field("waitTimeoutSecondsMax", Shape::PositiveWhole),
        field("defaultAgentId", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `tools.swarm`.
pub(super) const SWARM_POLICY: Shape = Shape::OneOf(&[Shape::Switch, TOOLS_SWARM]);

/// Fields and values for `tools.message.crossContext`.
const TOOLS_MESSAGE_CROSS_CONTEXT: Shape = Shape::Object(
    &[
        field("allowWithinProvider", Shape::Switch),
        field("allowAcrossProviders", Shape::Switch),
        field(
            "marker",
            Shape::Object(
                &[
                    field("enabled", Shape::Switch),
                    field("prefix", Shape::Text),
                    field("suffix", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `tools.message`.
pub(super) const TOOLS_MESSAGE: Shape = Shape::Object(
    &[
        field("crossContext", TOOLS_MESSAGE_CROSS_CONTEXT),
        field(
            "actions",
            Shape::Object(&[field("allow", TEXTS)], Others::Refused),
        ),
        field("broadcast", TOGGLE),
    ],
    Others::Refused,
);

/// Fields and values for `tools.elevated`.
pub(super) const TOOLS_ELEVATED: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field(
            "allowFrom",
            Shape::Map(&Shape::List(
                &Shape::OneOf(&[Shape::Text, Shape::Between(f64::MIN, f64::MAX)]),
                0,
            )),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `tools.exec.safeBinProfiles`.
const TOOLS_EXEC_SAFE_BIN_PROFILES: Shape = Shape::Object(
    &[
        field("minPositional", Shape::Count),
        field("maxPositional", Shape::Count),
        field("allowedValueFlags", TEXTS),
        field("deniedFlags", TEXTS),
    ],
    Others::Refused,
);

/// Fields and values for `tools.exec.reviewer`.
const TOOLS_EXEC_REVIEWER: Shape = Shape::Object(
    &[
        field(
            "model",
            Shape::OneOf(&[
                Shape::Text,
                Shape::Object(
                    &[field("primary", Shape::Text), field("fallbacks", TEXTS)],
                    Others::Refused,
                ),
            ]),
        ),
        field(
            "thinking",
            Shape::Word(&["minimal", "low", "medium", "high", "xhigh", "max"]),
        ),
        field("fastMode", Shape::Switch),
        field("timeoutMs", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `tools.exec.applyPatch`.
const TOOLS_EXEC_APPLY_PATCH: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("workspaceOnly", Shape::Switch),
        field("allowModels", TEXTS),
    ],
    Others::Refused,
);

/// Fields and values for `tools.subagents`.
pub(super) const TOOLS_SUBAGENTS: Shape = Shape::Object(
    &[field(
        "tools",
        Shape::Object(
            &[
                field("allow", TEXTS),
                field("alsoAllow", TEXTS),
                field("deny", TEXTS),
            ],
            Others::Refused,
        ),
    )],
    Others::Refused,
);
