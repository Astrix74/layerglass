//! Field table for text to speech, voice conversations, and transcription.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.core.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-support.ts>
use super::SECRET;
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `tts.personas.providers`.
pub(super) const TTS_PERSONAS_PROVIDERS: Shape =
    Shape::Object(&[field("apiKey", SECRET)], Others::Ignored);

/// Fields and values for `tts.personas`.
pub(super) const TTS_PERSONAS: Shape = Shape::Object(
    &[
        field("label", Shape::Text),
        field("description", Shape::Text),
        field("provider", Shape::Filled),
        field(
            "fallbackPolicy",
            Shape::Word(&["preserve-persona", "provider-defaults", "fail"]),
        ),
        field("providers", Shape::Map(&TTS_PERSONAS_PROVIDERS)),
    ],
    Others::Refused,
);

/// Fields and values for `tts.modelOverrides`.
pub(super) const TTS_MODEL_OVERRIDES: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("allowText", Shape::Switch),
        field("allowProvider", Shape::Switch),
        field("allowVoice", Shape::Switch),
        field("allowModelId", Shape::Switch),
        field("allowVoiceSettings", Shape::Switch),
        field("allowNormalization", Shape::Switch),
        field("allowSeed", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `tts`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L413>
pub(super) const TTS: Shape = Shape::Object(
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
    ],
    Others::Refused,
);

/// Fields and values for `talk.realtime`.
const TALK_REALTIME: Shape = Shape::Object(
    &[
        field("provider", Shape::Text),
        field(
            "providers",
            Shape::Map(&Shape::Object(
                &[
                    field("apiKey", SECRET),
                    field("inputTranscriptionModel", Shape::Text),
                ],
                Others::Ignored,
            )),
        ),
        field("model", Shape::Text),
        field("speakerVoice", Shape::Text),
        field("speakerVoiceId", Shape::Text),
        field("instructions", Shape::Text),
        field(
            "mode",
            Shape::Word(&["realtime", "stt-tts", "transcription"]),
        ),
        field(
            "transport",
            Shape::Word(&[
                "webrtc",
                "provider-websocket",
                "gateway-relay",
                "managed-room",
            ]),
        ),
        field("vadThreshold", Shape::Between(0.0, 1.0)),
        field("silenceDurationMs", Shape::PositiveWhole),
        field("prefixPaddingMs", Shape::Count),
        field("reasoningEffort", Shape::Filled),
        field(
            "brain",
            Shape::Word(&["agent-consult", "direct-tools", "none"]),
        ),
        field(
            "consultRouting",
            Shape::Word(&["provider-direct", "force-agent-consult"]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `talk`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L533>
pub(super) const TALK: Shape = Shape::Object(
    &[
        field("agentId", Shape::Filled),
        field("provider", Shape::Text),
        field(
            "providers",
            Shape::Map(&Shape::Object(&[field("apiKey", SECRET)], Others::Ignored)),
        ),
        field("realtime", TALK_REALTIME),
        field(
            "transcription",
            Shape::Object(&[field("provider", Shape::Filled)], Others::Refused),
        ),
        field(
            "consultThinkingLevel",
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
        field("consultFastMode", Shape::Switch),
        field("speechLocale", Shape::Text),
        field("interruptOnSpeech", Shape::Switch),
        field("silenceTimeoutMs", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `transcripts.autoStart`.
const TRANSCRIPTS_AUTO_START: Shape = Shape::Object(
    &[
        required("providerId", Shape::Filled),
        field("whenOccupied", Shape::Switch),
        field("sessionId", Shape::Filled),
        field("title", Shape::Filled),
        field("accountId", Shape::Filled),
        field("guildId", Shape::Filled),
        field("channelId", Shape::Filled),
        field("meetingUrl", Shape::Filled),
    ],
    Others::Refused,
);

/// Fields and values for `transcripts`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L461>
pub(super) const TRANSCRIPTS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("autoStart", Shape::List(&TRANSCRIPTS_AUTO_START, 0)),
    ],
    Others::Refused,
);
