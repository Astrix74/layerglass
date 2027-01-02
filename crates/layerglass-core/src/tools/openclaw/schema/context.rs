//! Context loaded at agent startup and rules for context compaction during sessions.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-defaults-base.ts>
use super::TEXTS;
use crate::format::shape::{Others, Shape, field};

/// Fields and values for `agents.defaults.startupContext`.
pub(super) const DEFAULT_STARTUP_CONTEXT: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("applyOn", Shape::List(&Shape::Word(&["new", "reset"]), 0)),
        field("dailyMemoryDays", Shape::Whole(1, 14)),
        field("maxFileBytes", Shape::Whole(1, 65_536)),
        field("maxFileChars", Shape::Whole(1, 10_000)),
        field("maxTotalChars", Shape::Whole(1, 50_000)),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.contextPruning`.
pub(super) const DEFAULT_CONTEXT_PRUNING: Shape = Shape::Object(
    &[
        field("mode", Shape::Word(&["off", "cache-ttl"])),
        field("ttl", Shape::Text),
        field(
            "tools",
            Shape::Object(
                &[field("allow", TEXTS), field("deny", TEXTS)],
                Others::Refused,
            ),
        ),
        field("anthropicToolClearing", Shape::Switch),
        field(
            "hardClear",
            Shape::Object(
                &[
                    field("enabled", Shape::Switch),
                    field("placeholder", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.contextHandoff`.
pub(super) const DEFAULT_CONTEXT_HANDOFF: Shape = Shape::Object(
    &[
        field("maxBytes", Shape::OneOf(&[Shape::Count, Shape::Text])),
        field("windowShare", Shape::Between(0.0_f64.next_up(), 1.0)),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.compaction.memoryFlush`.
const DEFAULT_COMPACTION_MEMORY_FLUSH: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("softThresholdTokens", Shape::Count),
        field(
            "forceFlushTranscriptBytes",
            Shape::OneOf(&[Shape::Count, Shape::Text]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.compaction`.
pub(super) const DEFAULT_COMPACTION: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("idle", Shape::Switch),
        field("keepRecentTokens", Shape::PositiveWhole),
        field("postIndexSync", Shape::Word(&["off", "async", "await"])),
        field("timeoutSeconds", Shape::PositiveWhole),
        field("memoryFlush", DEFAULT_COMPACTION_MEMORY_FLUSH),
        field(
            "maxActiveTranscriptBytes",
            Shape::OneOf(&[Shape::Count, Shape::Text]),
        ),
        field("notifyUser", Shape::Switch),
    ],
    Others::Refused,
);
