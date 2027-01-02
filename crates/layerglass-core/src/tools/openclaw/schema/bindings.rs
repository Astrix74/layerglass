//! Field table for channel and agent bindings.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agents.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::TEXTS;
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `bindings.match`.
const BINDINGS_MATCH: Shape = Shape::Object(
    &[
        required("channel", Shape::Text),
        field("accountId", Shape::Text),
        field(
            "peer",
            Shape::Object(
                &[
                    required("kind", Shape::Word(&["direct", "group", "channel"])),
                    required("id", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
        field("guildId", Shape::Text),
        field("teamId", Shape::Text),
        field("roles", TEXTS),
    ],
    Others::Refused,
);

/// Fields and values for `bindings.session`.
const BINDINGS_SESSION: Shape = Shape::Object(
    &[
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
    ],
    Others::Refused,
);

/// Fields and values for `bindings`.
const BINDINGS_ENTRY: Shape = Shape::Object(
    &[
        field("type", Shape::Word(&["route"])),
        required("agentId", Shape::Text),
        field("comment", Shape::Text),
        required("match", BINDINGS_MATCH),
        field("session", BINDINGS_SESSION),
    ],
    Others::Refused,
);

/// Fields and values for `bindings.acp`.
const BINDINGS_ACP: Shape = Shape::Object(
    &[
        field("mode", Shape::Word(&["persistent", "oneshot"])),
        field("label", Shape::Text),
        field("cwd", Shape::Text),
        field("backend", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `bindings`.
const BINDINGS_ENTRY_ACP: Shape = Shape::Object(
    &[
        required("type", Shape::Word(&["acp"])),
        required("agentId", Shape::Text),
        field("comment", Shape::Text),
        required("match", BINDINGS_MATCH),
        field("acp", BINDINGS_ACP),
    ],
    Others::Refused,
);

/// Fields and values for `bindings`.
const BINDING: Shape = Shape::OneOf(&[BINDINGS_ENTRY, BINDINGS_ENTRY_ACP]);

/// Fields and values for `bindings`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L400>
pub(super) const BINDINGS: Shape = Shape::List(&BINDING, 0);
