//! Field table for settings shared by message routing, commands, broadcasts, and channels.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.channels-config.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.messages.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{FREE, TEXT_MAP, TEXTS, TOGGLE};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `messages.providerErrorDetails`.
const MESSAGES_PROVIDER_ERROR_DETAILS: Shape = Shape::Object(
    &[
        field("direct", Shape::Switch),
        field("group", Shape::Switch),
        field("history", Shape::Switch),
        field("cronWebhooks", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `messages.groupChat`.
const MESSAGES_GROUP_CHAT: Shape = Shape::Object(
    &[
        field("mentionPatterns", TEXTS),
        field("historyLimit", Shape::Count),
        field(
            "unmentionedInbound",
            Shape::Word(&["user_request", "room_event"]),
        ),
        field(
            "visibleReplies",
            Shape::OneOf(&[Shape::Switch, Shape::Word(&["automatic", "message_tool"])]),
        ),
        field("providerErrorDetails", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `messages.queue`.
const MESSAGES_QUEUE: Shape = Shape::Object(
    &[
        field(
            "mode",
            Shape::Word(&["steer", "followup", "collect", "interrupt"]),
        ),
        field("allowCollaborativeSteering", Shape::Switch),
        field(
            "collaborativeSteeringFallback",
            Shape::Word(&["queue", "reject"]),
        ),
        field(
            "byChannel",
            Shape::Map(&Shape::Word(&["steer", "followup", "collect", "interrupt"])),
        ),
        field("debounceMsByChannel", Shape::Map(&Shape::Count)),
        field("cap", Shape::PositiveWhole),
        field("drop", Shape::Word(&["old", "new", "summarize"])),
    ],
    Others::Refused,
);

/// Fields and values for `messages`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L412>
pub(super) const MESSAGES: Shape = Shape::Object(
    &[
        field(
            "modelFallbackNotices",
            Shape::Word(&["direct", "all", "off"]),
        ),
        field(
            "visibleReplies",
            Shape::OneOf(&[Shape::Switch, Shape::Word(&["automatic", "message_tool"])]),
        ),
        field("providerErrorDetails", MESSAGES_PROVIDER_ERROR_DETAILS),
        field("responsePrefix", Shape::Text),
        field("usageTemplate", Shape::OneOf(&[Shape::Text, FREE])),
        field(
            "responseUsage",
            Shape::OneOf(&[
                Shape::Map(&Shape::Word(&["on", "off", "tokens", "full"])),
                Shape::Word(&["on", "off", "tokens", "full"]),
            ]),
        ),
        field("groupChat", MESSAGES_GROUP_CHAT),
        field("queue", MESSAGES_QUEUE),
        field(
            "inbound",
            Shape::Object(
                &[
                    field("debounceMs", Shape::Count),
                    field("byChannel", Shape::Map(&Shape::Count)),
                ],
                Others::Refused,
            ),
        ),
        field("ackReaction", Shape::Text),
        field(
            "ackReactionScope",
            Shape::Word(&[
                "group-mentions",
                "group-all",
                "direct",
                "all",
                "off",
                "none",
            ]),
        ),
        field("statusReactions", TOGGLE),
    ],
    Others::Refused,
);

/// Fields and values for `commands`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L414>
pub(super) const COMMANDS: Shape = Shape::Object(
    &[
        field(
            "native",
            Shape::OneOf(&[Shape::Switch, Shape::Word(&["auto"])]),
        ),
        field(
            "nativeSkills",
            Shape::OneOf(&[Shape::Switch, Shape::Word(&["auto"])]),
        ),
        field("text", Shape::Switch),
        field("bash", Shape::Switch),
        field("bashForegroundMs", Shape::Whole(0, 30_000)),
        field("config", Shape::Switch),
        field("mcp", Shape::Switch),
        field("plugins", Shape::Switch),
        field("debug", Shape::Switch),
        field("restart", Shape::Switch),
        field(
            "ownerAllowFrom",
            Shape::List(
                &Shape::OneOf(&[Shape::Text, Shape::Between(f64::MIN, f64::MAX)]),
                0,
            ),
        ),
        field(
            "allowFrom",
            Shape::Map(&Shape::List(
                &Shape::OneOf(&[Shape::Text, Shape::Between(f64::MIN, f64::MAX)]),
                0,
            )),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `broadcast.entries`.
const BROADCAST_ENTRIES: Shape = Shape::Object(
    &[
        required("agents", Shape::BoundedList(&Shape::Text, 0, 16)),
        field("mentionGating", Shape::Switch),
        field("maxRounds", Shape::Whole(1, 4)),
        field("maxTurns", Shape::Whole(1, 32)),
    ],
    Others::Refused,
);

/// Fields and values for `broadcast.entries`.
const BROADCAST_TARGET: Shape = Shape::OneOf(&[TEXTS, BROADCAST_ENTRIES]);

/// Fields and values for `broadcast`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L401>
pub(super) const BROADCAST: Shape = Shape::Object(
    &[field("strategy", Shape::Word(&["parallel", "sequential"]))],
    Others::Shaped(&BROADCAST_TARGET),
);

/// Fields and values for `attachments`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L402>
pub(super) const ATTACHMENTS: Shape =
    Shape::Object(&[field("ttlHours", Shape::Whole(1, 168))], Others::Refused);

/// Fields and values for `channels.defaults.botLoopProtection`.
const CHANNELS_DEFAULTS_BOT_LOOP_PROTECTION: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("maxEventsPerWindow", Shape::PositiveWhole),
        field("windowSeconds", Shape::PositiveWhole),
        field("cooldownSeconds", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `channels.defaults.implicitMentions`.
const CHANNELS_DEFAULTS_IMPLICIT_MENTIONS: Shape = Shape::Object(
    &[
        field("replyToBot", Shape::Switch),
        field("quotedBot", Shape::Switch),
        field("threadParticipation", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `channels.defaults`.
const CHANNELS_DEFAULTS: Shape = Shape::Object(
    &[
        field(
            "groupPolicy",
            Shape::Word(&["open", "disabled", "allowlist"]),
        ),
        field(
            "contextVisibility",
            Shape::Word(&["all", "allowlist", "allowlist_quote"]),
        ),
        field("botLoopProtection", CHANNELS_DEFAULTS_BOT_LOOP_PROTECTION),
        field("implicitMentions", CHANNELS_DEFAULTS_IMPLICIT_MENTIONS),
    ],
    Others::Refused,
);

/// Fields and values for `channels`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L518>
pub(super) const CHANNELS: Shape = Shape::Object(
    &[
        field("defaults", CHANNELS_DEFAULTS),
        field("modelByChannel", Shape::Map(&TEXT_MAP)),
    ],
    Others::Ignored,
);
