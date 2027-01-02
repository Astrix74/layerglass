//! Field table for the agent roster, defaults, and channel bindings.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-entry-base.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-runtime.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{
    FREE, TEXTS, agent_tools::AGENT_TOOLS, defaults::AGENTS_DEFAULTS,
    defaults::DEFAULT_HUMAN_DELAY, defaults::DEFAULT_MODELS, memory::MEMORY_SEARCH,
    sandbox::DEFAULT_SANDBOX, speech::TTS_MODEL_OVERRIDES, speech::TTS_PERSONAS,
    speech::TTS_PERSONAS_PROVIDERS,
};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `agents.entries.subagents`.
const AGENT_SUBAGENTS: Shape = Shape::Object(
    &[
        field("delegationMode", Shape::Word(&["suggest", "prefer"])),
        field("allowAgents", TEXTS),
        field("delegateToolsWithoutOwnAllowlist", Shape::Switch),
        field("delegateToolsTo", TEXTS),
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
        field("requireAgentId", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `agents.entries.runtime.acp`.
const AGENT_RUNTIME_ACP: Shape = Shape::Object(
    &[
        field("agent", Shape::Text),
        field("backend", Shape::Text),
        field("mode", Shape::Word(&["persistent", "oneshot"])),
        field("cwd", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `agents.entries.runtime`.
const ACP_RUNTIME: Shape = Shape::Object(
    &[
        required("type", Shape::Word(&["acp"])),
        field("acp", AGENT_RUNTIME_ACP),
    ],
    Others::Refused,
);

/// Fields and values for `agents.entries.runtime`.
const AGENT_RUNTIME: Shape = Shape::OneOf(&[
    Shape::Object(
        &[required("type", Shape::Word(&["embedded"]))],
        Others::Refused,
    ),
    ACP_RUNTIME,
]);

/// Fields and values for `agents.entries.memory`.
const AGENT_MEMORY: Shape = Shape::Object(&[field("search", MEMORY_SEARCH)], Others::Refused);

/// Fields and values for `agents.entries.tts`.
const AGENT_TTS: Shape = Shape::Object(
    &[
        field("auto", Shape::Word(&["off", "always", "inbound", "tagged"])),
        field("enabled", Shape::Switch),
        field("mode", Shape::Word(&["final", "all"])),
        field("provider", Shape::Filled),
        field("persona", Shape::Text),
        field("personas", Shape::Map(&TTS_PERSONAS)),
        field("summaryModel", Shape::Text),
        field("modelOverrides", TTS_MODEL_OVERRIDES),
        field("providers", Shape::Map(&TTS_PERSONAS_PROVIDERS)),
        field("maxTextLength", Shape::PositiveWhole),
        field("timeoutMs", Shape::Whole(1000, 120000)),
        field("prefsPath", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `agents.entries.identity`.
const AGENT_IDENTITY: Shape = Shape::Object(
    &[
        field("name", Shape::Text),
        field("theme", Shape::Text),
        field("emoji", Shape::Text),
        field("avatar", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `agents.entries.groupChat`.
const AGENT_GROUP_CHAT: Shape = Shape::Object(
    &[
        field("mentionPatterns", TEXTS),
        field("historyLimit", Shape::Count),
        field(
            "unmentionedInbound",
            Shape::Word(&["user_request", "room_event"]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `agents.entries`.
const AGENTS_ENTRIES: Shape = Shape::Object(
    &[
        field("name", Shape::Text),
        field("description", Shape::Text),
        field("recommendedPrompts", TEXTS),
        field("workspace", Shape::Text),
        field(
            "workspaceFileMode",
            Shape::Word(&["0600", "0620", "0640", "0660"]),
        ),
        field("cwd", Shape::Text),
        field("agentDir", Shape::Text),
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
        field("models", Shape::Map(&DEFAULT_MODELS)),
        field(
            "modelPolicy",
            Shape::Object(&[field("allow", TEXTS)], Others::Refused),
        ),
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
        field("verboseDefault", Shape::Word(&["off", "on", "full"])),
        field("toolProgressDetail", Shape::Word(&["explain", "raw"])),
        field("reasoningDefault", Shape::Word(&["on", "off", "stream"])),
        field(
            "fastModeDefault",
            Shape::OneOf(&[Shape::Switch, Shape::Word(&["auto", "ultrafast"])]),
        ),
        field(
            "newSessionPermissionMode",
            Shape::Word(&["read-only", "guarded", "workspace", "full"]),
        ),
        field(
            "contextInjection",
            Shape::Word(&["always", "continuation-skip", "never"]),
        ),
        field("bootstrapMaxChars", Shape::PositiveWhole),
        field("bootstrapTotalMaxChars", Shape::PositiveWhole),
        field("sharedUserDir", Shape::Filled),
        field(
            "experimental",
            Shape::Object(&[field("localModelLean", Shape::Switch)], Others::Refused),
        ),
        field("skills", TEXTS),
        field("subagents", AGENT_SUBAGENTS),
        field(
            "embeddedAgent",
            Shape::Object(
                &[field(
                    "executionContract",
                    Shape::Word(&["default", "strict-agentic"]),
                )],
                Others::Refused,
            ),
        ),
        field("params", FREE),
        field("runtime", AGENT_RUNTIME),
        field("nativeRuntimeConsent", Shape::List(&Shape::Filled, 0)),
        field("memory", AGENT_MEMORY),
        field("humanDelay", DEFAULT_HUMAN_DELAY),
        field(
            "typingMode",
            Shape::Word(&["never", "instant", "thinking", "message"]),
        ),
        field("tts", AGENT_TTS),
        field(
            "skillsLimits",
            Shape::Object(
                &[field("maxSkillsPromptChars", Shape::Count)],
                Others::Refused,
            ),
        ),
        field(
            "contextLimits",
            Shape::Object(
                &[field("memoryGetMaxChars", Shape::Whole(1, 250_000))],
                Others::Refused,
            ),
        ),
        field("identity", AGENT_IDENTITY),
        field(
            "publicCard",
            Shape::Object(
                &[
                    field("backgroundColor", Shape::Text),
                    field("artwork", Shape::Utf16Length(0, 349_550)),
                ],
                Others::Refused,
            ),
        ),
        field("groupChat", AGENT_GROUP_CHAT),
        field("sandbox", DEFAULT_SANDBOX),
        field("tools", AGENT_TOOLS),
        field("default", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `agents`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L381>
pub(super) const AGENTS: Shape = Shape::Object(
    &[
        field("ownership", Shape::Word(&["explicit"])),
        field("defaults", AGENTS_DEFAULTS),
        field("entries", Shape::Map(&AGENTS_ENTRIES)),
        field("list", Shape::Any),
    ],
    Others::Refused,
);
