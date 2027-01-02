//! Field table for session grouping, reset, and retention rules.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.allowdeny.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.core.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.session-config.ts>
use super::TEXTS;
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `session.sendPolicy.rules.match`.
const SESSION_SEND_POLICY_RULES_MATCH: Shape = Shape::Object(
    &[
        field("channel", Shape::Text),
        field("chatType", Shape::Word(&["direct", "group", "channel"])),
        field("keyPrefix", Shape::Text),
        field("rawKeyPrefix", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `session.sendPolicy.rules`.
const SESSION_SEND_POLICY_RULES: Shape = Shape::Object(
    &[
        required("action", Shape::Word(&["allow", "deny"])),
        field("match", SESSION_SEND_POLICY_RULES_MATCH),
    ],
    Others::Refused,
);

/// Fields and values for `session.sendPolicy`.
pub(super) const SESSION_SEND_POLICY: Shape = Shape::Object(
    &[
        field("default", Shape::Word(&["allow", "deny"])),
        field("rules", Shape::List(&SESSION_SEND_POLICY_RULES, 0)),
    ],
    Others::Refused,
);

/// Fields and values for `session.reset`.
const SESSION_RESET: Shape = Shape::Object(
    &[
        field("mode", Shape::Word(&["none", "daily", "idle"])),
        field("atHour", Shape::Whole(0, 23)),
        field("idleMinutes", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `session.resetByType`.
const SESSION_RESET_BY_TYPE: Shape = Shape::Object(
    &[
        field("direct", SESSION_RESET),
        field("group", SESSION_RESET),
        field("thread", SESSION_RESET),
    ],
    Others::Refused,
);

/// Fields and values for `session.communication`.
const SESSION_COMMUNICATION: Shape = Shape::Object(
    &[
        field("send", Shape::Word(&["always", "ask", "never"])),
        field("receive", Shape::Word(&["always", "ask", "never"])),
    ],
    Others::Refused,
);

/// Fields and values for `session.threadBindings`.
const SESSION_THREAD_BINDINGS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("idleHours", Shape::Between(0.0, f64::MAX)),
        field("maxAgeHours", Shape::Between(0.0, f64::MAX)),
        field("spawnSessions", Shape::Switch),
        field("defaultSpawnContext", Shape::Word(&["isolated", "fork"])),
    ],
    Others::Refused,
);

/// Fields and values for `session.sharing`.
const SESSION_SHARING: Shape = Shape::Object(
    &[
        field("readOnly", Shape::Switch),
        field("suggest", Shape::Switch),
        field("drafts", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `session.maintenance.coldStorage`.
const SESSION_MAINTENANCE_COLD_STORAGE: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("afterDays", Shape::PositiveWhole),
        field("detachArchivedAfterDays", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `session.maintenance`.
const SESSION_MAINTENANCE: Shape = Shape::Object(
    &[
        field("mode", Shape::Word(&["enforce", "warn"])),
        field("coldStorage", SESSION_MAINTENANCE_COLD_STORAGE),
        field(
            "pruneAfter",
            Shape::OneOf(&[Shape::Text, Shape::Between(f64::MIN, f64::MAX)]),
        ),
        field("archiveDashboardAfter", Shape::Scalar),
        field("maxEntries", Shape::PositiveWhole),
        field("preserveRecent", Shape::Scalar),
        field("resetArchiveRetention", Shape::Scalar),
        field("maxDiskBytes", Shape::Scalar),
        field(
            "highWaterBytes",
            Shape::OneOf(&[Shape::Text, Shape::Between(f64::MIN, f64::MAX)]),
        ),
        field(
            "trajectoryMaxBytes",
            Shape::OneOf(&[Shape::Text, Shape::Between(f64::MIN, f64::MAX)]),
        ),
        field("trajectoryArchiveGuard", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `session`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L416>
pub(super) const SESSION: Shape = Shape::Object(
    &[
        field("scope", Shape::Word(&["per-sender", "global"])),
        field(
            "dmScope",
            Shape::Word(&[
                "main",
                "per-peer",
                "per-channel-peer",
                "per-account-channel-peer",
            ]),
        ),
        field("groupScope", Shape::Word(&["main", "per-group"])),
        field("notifyOnCreate", Shape::Switch),
        field("identityLinks", Shape::Map(&TEXTS)),
        field("resetTriggers", TEXTS),
        field("reset", SESSION_RESET),
        field("resetByType", SESSION_RESET_BY_TYPE),
        field("resetByChannel", Shape::Map(&SESSION_RESET)),
        field("store", Shape::Text),
        field("mainKey", Shape::Text),
        field("sendPolicy", SESSION_SEND_POLICY),
        field("communication", SESSION_COMMUNICATION),
        field("threadBindings", SESSION_THREAD_BINDINGS),
        field("sharing", SESSION_SHARING),
        field("maintenance", SESSION_MAINTENANCE),
    ],
    Others::Refused,
);
