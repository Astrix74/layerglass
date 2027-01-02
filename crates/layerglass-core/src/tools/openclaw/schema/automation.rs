//! Field table for automated tasks and hooks.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.hooks.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{SECRET, TEXT_MAP, TEXTS, TOGGLE, browser::BROWSER_SSRF_POLICY};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `cron.delivery`.
const CRON_DELIVERY: Shape = Shape::Object(
    &[
        field("channel", Shape::Text),
        required("to", Shape::Filled),
        field(
            "threadId",
            Shape::OneOf(&[Shape::Filled, Shape::Whole(i64::MIN, i64::MAX)]),
        ),
        field("accountId", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `cron.failureAlert`.
const CRON_FAILURE_ALERT: Shape = Shape::Object(
    &[
        field(
            "threadId",
            Shape::OneOf(&[Shape::Filled, Shape::Whole(i64::MIN, i64::MAX)]),
        ),
        field("mode", Shape::Word(&["announce", "webhook"])),
        field("accountId", Shape::Text),
        field("channel", Shape::Text),
        field("to", Shape::Text),
        field("enabled", Shape::Switch),
        field("after", Shape::PositiveWhole),
        field("cooldownMs", Shape::Count),
        field("includeSkipped", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `cron.agents.failureAlert`.
const CRON_AGENTS_FAILURE_ALERT: Shape = Shape::Object(
    &[
        field(
            "threadId",
            Shape::OneOf(&[Shape::Filled, Shape::Whole(i64::MIN, i64::MAX)]),
        ),
        field("mode", Shape::Word(&["announce", "webhook"])),
        field("accountId", Shape::Text),
        field("channel", Shape::Text),
        field("to", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `cron.agents`.
const CRON_AGENTS: Shape = Shape::Object(
    &[
        field("delivery", CRON_DELIVERY),
        field("failureAlert", CRON_AGENTS_FAILURE_ALERT),
    ],
    Others::Refused,
);

/// Fields and values for `cron`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L417>
pub(super) const CRON: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("defaultTools", Shape::List(&Shape::Filled, 0)),
        field("skipMissedJobs", Shape::Switch),
        field("labelResults", Shape::Switch),
        field("triggers", TOGGLE),
        field("webhookToken", SECRET),
        field("webhookSsrfPolicy", BROWSER_SSRF_POLICY),
        field(
            "sessionRetention",
            Shape::OneOf(&[Shape::Text, Shape::Switch]),
        ),
        field("delivery", CRON_DELIVERY),
        field("failureAlert", CRON_FAILURE_ALERT),
        field("agents", Shape::Map(&CRON_AGENTS)),
        field("creators", Shape::Map(&CRON_AGENTS)),
    ],
    Others::Refused,
);

/// Fields and values for `hooks.mappings`.
const HOOKS_MAPPINGS: Shape = Shape::Object(
    &[
        field("id", Shape::Text),
        field(
            "match",
            Shape::Object(
                &[field("path", Shape::Text), field("source", Shape::Text)],
                Others::Ignored,
            ),
        ),
        field("action", Shape::Word(&["wake", "agent"])),
        field("wakeMode", Shape::Word(&["now", "next-heartbeat"])),
        field("name", Shape::Text),
        field("agentId", Shape::Text),
        field("sessionKey", Shape::Text),
        field("sessionMode", Shape::Word(&["isolated", "persistent"])),
        field("messageTemplate", Shape::Text),
        field("textTemplate", Shape::Text),
        field("forEach", Shape::Text),
        field("deliver", Shape::Switch),
        field("allowUnsafeExternalContent", Shape::Switch),
        field("channel", Shape::Filled),
        field("to", Shape::Text),
        field("model", Shape::Text),
        field("thinking", Shape::Text),
        field("timeoutSeconds", Shape::PositiveWhole),
        field(
            "transform",
            Shape::Object(
                &[
                    required("module", Shape::Text),
                    field("export", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `hooks.gmail.tailscale`.
const HOOKS_GMAIL_TAILSCALE: Shape = Shape::Object(
    &[
        field("mode", Shape::Word(&["off", "serve", "funnel"])),
        field("path", Shape::Text),
        field("target", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `hooks.gmail`.
const HOOKS_GMAIL: Shape = Shape::Object(
    &[
        field("account", Shape::Text),
        field("label", Shape::Text),
        field("topic", Shape::Text),
        field("subscription", Shape::Text),
        field("pushToken", Shape::Text),
        field("hookUrl", Shape::Text),
        field("includeBody", Shape::Switch),
        field("maxBytes", Shape::PositiveWhole),
        field("renewEveryMinutes", Shape::PositiveWhole),
        field("allowUnsafeExternalContent", Shape::Switch),
        field(
            "serve",
            Shape::Object(
                &[
                    field("bind", Shape::Text),
                    field("port", Shape::PositiveWhole),
                    field("path", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
        field("tailscale", HOOKS_GMAIL_TAILSCALE),
        field("model", Shape::Text),
        field(
            "thinking",
            Shape::Word(&["off", "minimal", "low", "medium", "high"]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `hooks.internal`.
const HOOKS_INTERNAL: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field(
            "entries",
            Shape::Map(&Shape::Object(
                &[field("enabled", Shape::Switch), field("env", TEXT_MAP)],
                Others::Ignored,
            )),
        ),
        field(
            "load",
            Shape::Object(&[field("extraDirs", TEXTS)], Others::Refused),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `hooks`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L480>
pub(super) const HOOKS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("path", Shape::Text),
        field("token", Shape::Text),
        field("defaultSessionKey", Shape::Text),
        field("allowRequestSessionKey", Shape::Switch),
        field("allowedSessionKeyPrefixes", TEXTS),
        field("allowedAgentIds", TEXTS),
        field("presets", TEXTS),
        field("transformsDir", Shape::Text),
        field("mappings", Shape::List(&HOOKS_MAPPINGS, 0)),
        field("gmail", HOOKS_GMAIL),
        field("internal", HOOKS_INTERNAL),
    ],
    Others::Refused,
);
