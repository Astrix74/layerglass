//! Field table for agent sandboxes.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-defaults.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-runtime.ts>
use super::{SECRET, TEXT_MAP, TEXTS};
use crate::format::shape::{Others, Shape, field};

/// Fields and values for `agents.defaults.sandbox.docker.ulimits`.
const DEFAULT_SANDBOX_DOCKER_ULIMITS: Shape = Shape::OneOf(&[
    Shape::Text,
    Shape::Between(f64::MIN, f64::MAX),
    Shape::Object(
        &[field("soft", Shape::Count), field("hard", Shape::Count)],
        Others::Refused,
    ),
]);

/// Fields and values for `agents.defaults.sandbox.docker`.
const DEFAULT_SANDBOX_DOCKER: Shape = Shape::Object(
    &[
        field("image", Shape::Text),
        field("containerPrefix", Shape::Text),
        field("workdir", Shape::Text),
        field("readOnlyRoot", Shape::Switch),
        field("tmpfs", TEXTS),
        field("network", Shape::Text),
        field("user", Shape::Text),
        field("capDrop", TEXTS),
        field("env", TEXT_MAP),
        field("setupCommand", Shape::OneOf(&[Shape::Text, TEXTS])),
        field("pidsLimit", Shape::PositiveWhole),
        field(
            "memory",
            Shape::OneOf(&[Shape::Text, Shape::Between(f64::MIN, f64::MAX)]),
        ),
        field(
            "memorySwap",
            Shape::OneOf(&[Shape::Text, Shape::Between(f64::MIN, f64::MAX)]),
        ),
        field("cpus", Shape::Positive),
        field("gpus", Shape::Filled),
        field("ulimits", Shape::Map(&DEFAULT_SANDBOX_DOCKER_ULIMITS)),
        field("seccompProfile", Shape::Text),
        field("apparmorProfile", Shape::Text),
        field("dns", TEXTS),
        field("extraHosts", TEXTS),
        field("binds", TEXTS),
        field("dangerouslyAllowReservedContainerTargets", Shape::Switch),
        field("dangerouslyAllowExternalBindSources", Shape::Switch),
        field("dangerouslyAllowContainerNamespaceJoin", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.sandbox.ssh`.
const DEFAULT_SANDBOX_SSH: Shape = Shape::Object(
    &[
        field("target", Shape::Filled),
        field("command", Shape::Filled),
        field("workspaceRoot", Shape::Filled),
        field("strictHostKeyChecking", Shape::Switch),
        field("updateHostKeys", Shape::Switch),
        field("identityFile", Shape::Filled),
        field("certificateFile", Shape::Filled),
        field("knownHostsFile", Shape::Filled),
        field("identityData", SECRET),
        field("certificateData", SECRET),
        field("knownHostsData", SECRET),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.sandbox.browser`.
const DEFAULT_SANDBOX_BROWSER: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("image", Shape::Text),
        field("containerPrefix", Shape::Text),
        field("network", Shape::Text),
        field("cdpPort", Shape::PositiveWhole),
        field("cdpSourceRange", Shape::Text),
        field("vncPort", Shape::PositiveWhole),
        field("noVncPort", Shape::PositiveWhole),
        field("headless", Shape::Switch),
        field("noVncEnabled", Shape::Switch),
        field("allowHostControl", Shape::Switch),
        field("autoStart", Shape::Switch),
        field("autoStartTimeoutMs", Shape::PositiveWhole),
        field("binds", TEXTS),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.sandbox`.
pub(super) const DEFAULT_SANDBOX: Shape = Shape::Object(
    &[
        field("mode", Shape::Word(&["off", "non-main", "all"])),
        field("backend", Shape::Filled),
        field("dangerous_network_mode", Shape::Switch),
        field("workspaceAccess", Shape::Word(&["none", "ro", "rw"])),
        field("sessionToolsVisibility", Shape::Word(&["spawned", "all"])),
        field("scope", Shape::Word(&["session", "agent", "shared"])),
        field("workspaceRoot", Shape::Text),
        field("docker", DEFAULT_SANDBOX_DOCKER),
        field("ssh", DEFAULT_SANDBOX_SSH),
        field("browser", DEFAULT_SANDBOX_BROWSER),
        field(
            "prune",
            Shape::Object(
                &[
                    field("idleHours", Shape::Count),
                    field("maxAgeDays", Shape::Count),
                ],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);
