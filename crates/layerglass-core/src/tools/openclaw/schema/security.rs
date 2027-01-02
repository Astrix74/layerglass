//! Field table for approvals, installation policies, and auditing.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.approvals.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-support.ts>
use super::{TEXT_MAP, TEXTS};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `approvals.exec.targets`.
const APPROVALS_EXEC_TARGETS: Shape = Shape::Object(
    &[
        required("channel", Shape::Filled),
        required("to", Shape::Filled),
        field("accountId", Shape::Text),
        field(
            "threadId",
            Shape::OneOf(&[Shape::Text, Shape::Between(f64::MIN, f64::MAX)]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `approvals.exec`.
const APPROVALS_EXEC: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("mode", Shape::Word(&["session", "targets", "both"])),
        field("agentFilter", TEXTS),
        field("sessionFilter", TEXTS),
        field("targets", Shape::List(&APPROVALS_EXEC_TARGETS, 0)),
    ],
    Others::Refused,
);

/// Fields and values for `approvals.plugin.slack.plugins`.
const APPROVALS_PLUGIN_SLACK_PLUGINS: Shape = Shape::Object(
    &[
        field("approvers", TEXTS),
        field(
            "tools",
            Shape::Map(&Shape::Object(
                &[required("approvers", TEXTS)],
                Others::Refused,
            )),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `approvals.plugin.slack`.
const APPROVALS_PLUGIN_SLACK: Shape = Shape::Object(
    &[
        field("approvers", TEXTS),
        field("plugins", Shape::Map(&APPROVALS_PLUGIN_SLACK_PLUGINS)),
    ],
    Others::Refused,
);

/// Fields and values for `approvals.plugin`.
const APPROVALS_PLUGIN: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("mode", Shape::Word(&["session", "targets", "both"])),
        field("agentFilter", TEXTS),
        field("sessionFilter", TEXTS),
        field("targets", Shape::List(&APPROVALS_EXEC_TARGETS, 0)),
        field("slack", APPROVALS_PLUGIN_SLACK),
    ],
    Others::Refused,
);

/// Fields and values for `approvals`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L415>
pub(super) const APPROVALS: Shape = Shape::Object(
    &[
        field("exec", APPROVALS_EXEC),
        field("plugin", APPROVALS_PLUGIN),
    ],
    Others::Refused,
);

/// Fields and values for `security.audit.suppressions`.
const SECURITY_AUDIT_SUPPRESSIONS: Shape = Shape::Object(
    &[
        required("checkId", Shape::Filled),
        field("titleIncludes", Shape::Filled),
        field("detailIncludes", Shape::Filled),
        field("reason", Shape::Filled),
    ],
    Others::Refused,
);

/// Fields and values for `security.audit`.
const SECURITY_AUDIT: Shape = Shape::Object(
    &[field(
        "suppressions",
        Shape::List(&SECURITY_AUDIT_SUPPRESSIONS, 0),
    )],
    Others::Refused,
);

/// Fields and values for `security.installPolicy.exec`.
const SECURITY_INSTALL_POLICY_EXEC: Shape = Shape::Object(
    &[
        required("source", Shape::Word(&["exec"])),
        required("command", Shape::Filled),
        field("args", TEXTS),
        field("timeoutMs", Shape::PositiveWhole),
        field("noOutputTimeoutMs", Shape::PositiveWhole),
        field("maxOutputBytes", Shape::PositiveWhole),
        field("env", TEXT_MAP),
        field("passEnv", TEXTS),
        field("trustedDirs", TEXTS),
    ],
    Others::Refused,
);

/// Fields and values for `security.installPolicy`.
const SECURITY_INSTALL_POLICY: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field(
            "targets",
            Shape::List(&Shape::Word(&["skill", "plugin"]), 1),
        ),
        field("exec", SECURITY_INSTALL_POLICY_EXEC),
    ],
    Others::Refused,
);

/// Fields and values for `security`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L399>
pub(super) const SECURITY: Shape = Shape::Object(
    &[
        field("audit", SECURITY_AUDIT),
        field("installPolicy", SECURITY_INSTALL_POLICY),
    ],
    Others::Refused,
);
