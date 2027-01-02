//! Field table for nodes, service discovery, proxies, and remote execution.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.cloud-workers.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-support.ts>
use super::{FREE, TEXTS, TOGGLE, extensions::MCP_SERVER};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `nodeHost.workerRuns`.
const NODE_HOST_WORKER_RUNS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("folders", Shape::List(&Shape::Utf16Length(1, 4096), 0)),
        field("capacity", Shape::Whole(1, 1_024)),
        field(
            "isolation",
            Shape::Word(&["none", "container", "filesystem"]),
        ),
        field("containerImage", Shape::Filled),
    ],
    Others::Refused,
);

/// Fields and values for `nodeHost.mcp`.
const NODE_HOST_MCP: Shape = Shape::Object(
    &[field("servers", Shape::Map(&MCP_SERVER))],
    Others::Refused,
);

/// Fields and values for `nodeHost`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L380>
pub(super) const NODE_HOST: Shape = Shape::Object(
    &[
        field("autoUpdate", TOGGLE),
        field(
            "agentRuns",
            Shape::Object(&[field("claude", TOGGLE)], Others::Refused),
        ),
        field("workerRuns", NODE_HOST_WORKER_RUNS),
        field(
            "browserProxy",
            Shape::Object(
                &[
                    field("enabled", Shape::Switch),
                    field("allowProfiles", TEXTS),
                ],
                Others::Refused,
            ),
        ),
        field("mcp", NODE_HOST_MCP),
        field("skills", TOGGLE),
    ],
    Others::Refused,
);

/// Fields and values for `discovery`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L519>
pub(super) const DISCOVERY: Shape = Shape::Object(
    &[
        field(
            "wideArea",
            Shape::Object(&[field("domain", Shape::Text)], Others::Refused),
        ),
        field(
            "mdns",
            Shape::Object(
                &[field("mode", Shape::Word(&["off", "minimal", "full"]))],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `proxy`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L599>
pub(super) const PROXY: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("proxyUrl", Shape::Filled),
        field(
            "tls",
            Shape::Object(&[field("caFile", Shape::Filled)], Others::Refused),
        ),
        field(
            "loopbackMode",
            Shape::Word(&["gateway-only", "proxy", "block"]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `acp.stream`.
const ACP_STREAM: Shape = Shape::Object(
    &[
        field("repeatSuppression", Shape::Switch),
        field("deliveryMode", Shape::Word(&["live", "final_only"])),
        field("tagVisibility", Shape::Map(&Shape::Switch)),
    ],
    Others::Refused,
);

/// Fields and values for `acp`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L353>
pub(super) const ACP: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("dispatch", TOGGLE),
        field("backend", Shape::Text),
        field("fallbacks", TEXTS),
        field("defaultAgent", Shape::Text),
        field("allowedAgents", TEXTS),
        field("stream", ACP_STREAM),
        field(
            "runtime",
            Shape::Object(&[field("installCommand", Shape::Text)], Others::Refused),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `cloudWorkers.profiles.workspaceDurability`.
const CLOUD_WORKERS_PROFILES_WORKSPACE_DURABILITY: Shape = Shape::Object(
    &[
        required("mode", Shape::Word(&["retained-disk"])),
        required("computeWindowSeconds", Shape::Whole(1, 9_007_199_254_740)),
    ],
    Others::Refused,
);

/// Fields and values for `cloudWorkers.profiles.workspaceDurability`.
const CLOUD_WORKERS_PROFILES_WORKSPACE_DURABILITY_MIRRORED: Shape = Shape::OneOf(&[
    Shape::Object(
        &[required("mode", Shape::Word(&["mirrored"]))],
        Others::Refused,
    ),
    CLOUD_WORKERS_PROFILES_WORKSPACE_DURABILITY,
]);

/// Fields and values for `cloudWorkers.profiles`.
const CLOUD_WORKERS_PROFILES: Shape = Shape::Object(
    &[
        required("provider", Shape::Filled),
        field("install", Shape::Word(&["bundle", "npm"])),
        field(
            "workspaceDurability",
            CLOUD_WORKERS_PROFILES_WORKSPACE_DURABILITY_MIRRORED,
        ),
        field("suspendAfter", Shape::Text),
        field("readyWorkers", Shape::Count),
        field("settings", FREE),
    ],
    Others::Refused,
);

/// Fields and values for `cloudWorkers`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L535>
pub(super) const CLOUD_WORKERS: Shape = Shape::Object(
    &[
        field("requiredProfile", Shape::Filled),
        field("desktop", Shape::Switch),
        field(
            "preparedPool",
            Shape::Object(&[field("maxTotal", Shape::Count)], Others::Refused),
        ),
        field("projectProfiles", Shape::Map(&Shape::Filled)),
        field("profiles", Shape::Map(&CLOUD_WORKERS_PROFILES)),
    ],
    Others::Refused,
);
