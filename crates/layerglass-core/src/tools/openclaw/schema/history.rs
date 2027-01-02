//! Field table for version history, the setup wizard, updates, and runtime logs.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.logging.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{TEXT_MAP, TEXTS, TOGGLE};
use crate::format::shape::{Others, Shape, field};

/// Fields and values for `meta.migrations`.
const META_MIGRATIONS: Shape = Shape::Object(
    &[
        field("modelPolicyAllowlist", Shape::Switch),
        field("utilityModelSeparation", Shape::Switch),
        field("skillWorkshopPlugin", Shape::Switch),
        field("skillLibraryToolSplit", Shape::Switch),
        field(
            "webhookListeners",
            Shape::OneOf(&[Shape::Map(&Shape::List(&TEXTS, 0)), Shape::Switch]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `meta`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L161>
pub(super) const META: Shape = Shape::Object(
    &[
        field("lastTouchedVersion", Shape::Text),
        field("migrations", META_MIGRATIONS),
    ],
    Others::Refused,
);

/// Fields and values for `wizard`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L188>
pub(super) const WIZARD: Shape = Shape::Object(
    &[
        field("accessMode", Shape::Word(&["full", "guarded"])),
        field("appRecommendations", Shape::Switch),
        field("lastRunAt", Shape::Text),
        field("lastRunVersion", Shape::Text),
        field("lastRunCommit", Shape::Text),
        field("lastRunCommand", Shape::Text),
        field("lastRunMode", Shape::Word(&["local", "remote"])),
        field("securityAcknowledgedAt", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `update`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L202>
pub(super) const UPDATE: Shape = Shape::Object(
    &[
        field(
            "channel",
            Shape::Word(&["stable", "extended-stable", "beta", "dev"]),
        ),
        field("checkOnStart", Shape::Switch),
        field(
            "auto",
            Shape::Object(
                &[
                    field("enabled", Shape::Switch),
                    field("schedule", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `logging.audit`.
const LOGGING_AUDIT: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("executionIdentity", Shape::Switch),
        field("messages", Shape::Word(&["off", "direct", "all"])),
        field("profileChanges", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `logging`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L201>
pub(super) const LOGGING: Shape = Shape::Object(
    &[
        field(
            "level",
            Shape::Word(&["silent", "fatal", "error", "warn", "info", "debug", "trace"]),
        ),
        field("file", Shape::Text),
        field("maxFileBytes", Shape::PositiveWhole),
        field(
            "consoleLevel",
            Shape::Word(&["silent", "fatal", "error", "warn", "info", "debug", "trace"]),
        ),
        field("consoleStyle", Shape::Word(&["pretty", "json"])),
        field("redactPatterns", TEXTS),
        field("audit", LOGGING_AUDIT),
    ],
    Others::Refused,
);

/// Fields and values for `telemetry`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L225>
pub(super) const TELEMETRY: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("consentedAt", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `diagnostics.otel`.
const DIAGNOSTICS_OTEL: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("endpoint", Shape::Text),
        field("tracesEndpoint", Shape::Text),
        field("metricsEndpoint", Shape::Text),
        field("logsEndpoint", Shape::Text),
        field("protocol", Shape::Word(&["http/protobuf"])),
        field("headers", TEXT_MAP),
        field("serviceName", Shape::Text),
        field("metricNamePrefix", Shape::Utf16Length(0, 128)),
        field("traces", Shape::Switch),
        field("metrics", Shape::Switch),
        field("logs", Shape::Switch),
        field("logsExporter", Shape::Word(&["otlp", "stdout", "both"])),
        field("sampleRate", Shape::Between(0.0, 1.0)),
        field("flushIntervalMs", Shape::Count),
        field("captureContent", Shape::Switch),
        field("controlUi", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `diagnostics`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L200>
pub(super) const DIAGNOSTICS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("flags", TEXTS),
        field("otel", DIAGNOSTICS_OTEL),
        field("cacheTrace", TOGGLE),
    ],
    Others::Refused,
);
