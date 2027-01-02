//! Field table for default agent settings.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-defaults-base.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-defaults.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-runtime.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agents.ts>
use super::context::{
    DEFAULT_COMPACTION, DEFAULT_CONTEXT_HANDOFF, DEFAULT_CONTEXT_PRUNING, DEFAULT_STARTUP_CONTEXT,
};
use super::{FREE, TEXTS, sandbox::DEFAULT_SANDBOX};
use crate::format::shape::{Others, Shape, field};

/// Fields and values for `agents.defaults.imageModel`.
const DEFAULT_IMAGE_MODEL: Shape = Shape::Object(
    &[
        field("primary", Shape::Text),
        field("fallbacks", TEXTS),
        field("timeoutMs", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.imageModel`.
const MEDIA_MODEL: Shape = Shape::OneOf(&[Shape::Text, DEFAULT_IMAGE_MODEL]);

/// Fields and values for `agents.defaults.mediaModels`.
const DEFAULT_MEDIA_MODELS: Shape = Shape::Object(
    &[
        field("image", MEDIA_MODEL),
        field("video", MEDIA_MODEL),
        field("music", MEDIA_MODEL),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.models`.
pub(super) const DEFAULT_MODELS: Shape = Shape::Object(
    &[
        field("alias", Shape::Text),
        field("params", FREE),
        field(
            "agentRuntime",
            Shape::Object(&[field("id", Shape::Text)], Others::Refused),
        ),
        field(
            "pickerRuntimes",
            Shape::BoundedList(&Shape::TrimmedUtf16Length(1, 128), 0, 8),
        ),
        field("codeMode", Shape::Switch),
        field("streaming", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.experimental`.
const DEFAULT_EXPERIMENTAL: Shape = Shape::Object(
    &[
        field("decisionAssistance", Shape::Switch),
        field("usageRankedToolIndex", Shape::Switch),
        field("localModelLean", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.embeddedAgent`.
const DEFAULT_EMBEDDED_AGENT: Shape = Shape::Object(
    &[
        field(
            "projectSettingsPolicy",
            Shape::Word(&["trusted", "sanitize", "ignore"]),
        ),
        field(
            "executionContract",
            Shape::Word(&["default", "strict-agentic"]),
        ),
        field(
            "cyberFailover",
            Shape::Object(
                &[
                    field("mode", Shape::Word(&["auto", "off"])),
                    field("cooloffMs", Shape::PositiveWhole),
                ],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.subagents`.
const DEFAULT_SUBAGENTS: Shape = Shape::Object(
    &[
        field("delegationMode", Shape::Word(&["suggest", "prefer"])),
        field("allowAgents", TEXTS),
        field("maxConcurrent", Shape::PositiveWhole),
        field("maxSpawnDepth", Shape::Whole(1, 5)),
        field("maxChildrenPerAgent", Shape::Whole(1, 100)),
        field("archiveAfterMinutes", Shape::Count),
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
        field("thinking", Shape::Text),
        field("runTimeoutSeconds", Shape::Count),
        field("announceTimeoutMs", Shape::PositiveWhole),
        field("requireAgentId", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.blockStreamingChunk`.
const DEFAULT_BLOCK_STREAMING_CHUNK: Shape = Shape::Object(
    &[
        field("minChars", Shape::PositiveWhole),
        field("maxChars", Shape::PositiveWhole),
        field(
            "breakPreference",
            Shape::Word(&["paragraph", "newline", "sentence"]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.blockStreamingCoalesce`.
const DEFAULT_BLOCK_STREAMING_COALESCE: Shape = Shape::Object(
    &[
        field("minChars", Shape::PositiveWhole),
        field("maxChars", Shape::PositiveWhole),
        field("idleMs", Shape::Count),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults.humanDelay`.
pub(super) const DEFAULT_HUMAN_DELAY: Shape = Shape::Object(
    &[
        field("mode", Shape::Word(&["off", "natural", "custom"])),
        field("minMs", Shape::Count),
        field("maxMs", Shape::Count),
    ],
    Others::Refused,
);

/// Fields and values for `agents.defaults`.
pub(super) const AGENTS_DEFAULTS: Shape = Shape::Object(
    &[
        field("params", FREE),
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
            "modelProfile",
            Shape::OneOf(&[Shape::Text, Shape::Word(&["auto"])]),
        ),
        field(
            "modelSelectionScope",
            Shape::Word(&["session", "agent", "global"]),
        ),
        field(
            "utilityModel",
            Shape::OneOf(&[
                Shape::Text,
                Shape::Object(
                    &[field("primary", Shape::Text), field("fallbacks", TEXTS)],
                    Others::Refused,
                ),
            ]),
        ),
        field("decisionModel", Shape::TrimmedUtf16Length(0, 512)),
        field("imageModel", MEDIA_MODEL),
        field("mediaModels", DEFAULT_MEDIA_MODELS),
        field("voiceModel", MEDIA_MODEL),
        field("pdfModel", MEDIA_MODEL),
        field("pdfMaxMb", Shape::Positive),
        field("pdfMaxPages", Shape::PositiveWhole),
        field("models", Shape::Map(&DEFAULT_MODELS)),
        field(
            "modelPolicy",
            Shape::Object(&[field("allow", TEXTS)], Others::Refused),
        ),
        field("workspace", Shape::Text),
        field(
            "workspaceFileMode",
            Shape::Word(&["0600", "0620", "0640", "0660"]),
        ),
        field("cwd", Shape::Text),
        field("skills", TEXTS),
        field(
            "silentReply",
            Shape::Object(
                &[field("group", Shape::Word(&["allow", "disallow"]))],
                Others::Refused,
            ),
        ),
        field("repoRoot", Shape::Text),
        field("skipBootstrap", Shape::Switch),
        field(
            "skipOptionalBootstrapFiles",
            Shape::List(
                &Shape::Word(&["SOUL.md", "USER.md", "HEARTBEAT.md", "IDENTITY.md"]),
                0,
            ),
        ),
        field(
            "contextInjection",
            Shape::Word(&["always", "continuation-skip", "never"]),
        ),
        field("bootstrapMaxChars", Shape::PositiveWhole),
        field("bootstrapTotalMaxChars", Shape::PositiveWhole),
        field("experimental", DEFAULT_EXPERIMENTAL),
        field("userTimezone", Shape::Text),
        field("startupContext", DEFAULT_STARTUP_CONTEXT),
        field("contextPruning", DEFAULT_CONTEXT_PRUNING),
        field("promptCacheKeepWarm", Shape::Switch),
        field("contextHandoff", DEFAULT_CONTEXT_HANDOFF),
        field("compaction", DEFAULT_COMPACTION),
        field("embeddedAgent", DEFAULT_EMBEDDED_AGENT),
        field(
            "thinkingDefault",
            Shape::Word(&[
                "off",
                "minimal",
                "low",
                "medium",
                "high",
                "xhigh",
                "adaptive",
                "max",
                "ultra",
                "persistent",
            ]),
        ),
        field(
            "fastModeDefault",
            Shape::OneOf(&[Shape::Switch, Shape::Word(&["auto", "ultrafast"])]),
        ),
        field("verboseDefault", Shape::Word(&["off", "on", "full"])),
        field("toolProgressDetail", Shape::Word(&["explain", "raw"])),
        field("reasoningDefault", Shape::Word(&["off", "on", "stream"])),
        field(
            "elevatedDefault",
            Shape::Word(&["off", "on", "ask", "full"]),
        ),
        field("blockStreamingDefault", Shape::Word(&["off", "on"])),
        field(
            "blockStreamingBreak",
            Shape::Word(&["text_end", "message_end"]),
        ),
        field("timeoutSeconds", Shape::Count),
        field("mediaMaxMb", Shape::Positive),
        field("imageMaxDimensionPx", Shape::PositiveWhole),
        field(
            "imageQuality",
            Shape::Word(&["auto", "efficient", "balanced", "high"]),
        ),
        field("typingIntervalSeconds", Shape::PositiveWhole),
        field(
            "systemAgent",
            Shape::Object(&[field("agentId", Shape::Filled)], Others::Refused),
        ),
        field(
            "authInheritance",
            Shape::Object(&[field("agentId", Shape::Filled)], Others::Refused),
        ),
        field(
            "sessionStore",
            Shape::Object(&[field("agentId", Shape::Filled)], Others::Refused),
        ),
        field("cliLiveSessionMinFreeMiB", Shape::Count),
        field("maxConcurrent", Shape::PositiveWhole),
        field("subagents", DEFAULT_SUBAGENTS),
        field(
            "contextLimits",
            Shape::Object(
                &[field("memoryGetMaxChars", Shape::Whole(1, 250_000))],
                Others::Refused,
            ),
        ),
        field("blockStreamingChunk", DEFAULT_BLOCK_STREAMING_CHUNK),
        field("blockStreamingCoalesce", DEFAULT_BLOCK_STREAMING_COALESCE),
        field("humanDelay", DEFAULT_HUMAN_DELAY),
        field(
            "typingMode",
            Shape::Word(&["never", "instant", "thinking", "message"]),
        ),
        field("sandbox", DEFAULT_SANDBOX),
    ],
    Others::Refused,
);
