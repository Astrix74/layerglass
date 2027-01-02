//! Field table for environment variables, credentials, and authentication.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.core.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{TEXT_MAP, TEXTS};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `env`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L177>
pub(super) const ENV: Shape = Shape::Object(
    &[
        field(
            "shellEnv",
            Shape::Object(
                &[
                    field("enabled", Shape::Switch),
                    field("timeoutMs", Shape::Count),
                ],
                Others::Refused,
            ),
        ),
        field("vars", TEXT_MAP),
    ],
    Others::Refused,
);

/// Fields and values for `secrets.egressProxy`.
const SECRETS_EGRESS_PROXY: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("allowedHosts", Shape::BoundedList(&Shape::Filled, 0, 256)),
        field("bypassHosts", Shape::BoundedList(&Shape::Filled, 0, 256)),
    ],
    Others::Refused,
);

/// Allowed fields and limits for reading secrets from files.
const SECRET_FILE: Shape = Shape::Object(
    &[
        required("path", Shape::Filled),
        field("mode", Shape::Word(&["singleValue", "json"])),
        field("timeoutMs", Shape::Whole(1, 120000)),
        field("maxBytes", Shape::Whole(1, 20_971_520)),
    ],
    Others::Refused,
);

/// Allowed fields and limits for retrieving secrets through commands.
const SECRET_COMMAND: Shape = Shape::Object(
    &[
        required("command", Shape::Filled),
        field(
            "args",
            Shape::BoundedList(&Shape::Utf16Length(0, 1024), 0, 128),
        ),
        field("timeoutMs", Shape::Whole(1, 120000)),
        field("noOutputTimeoutMs", Shape::Whole(1, 120000)),
        field("maxOutputBytes", Shape::Whole(1, 20_971_520)),
        field("jsonOnly", Shape::Switch),
        field("env", TEXT_MAP),
        field("passEnv", Shape::BoundedList(&Shape::Text, 0, 128)),
        field("trustedDirs", Shape::BoundedList(&Shape::Filled, 0, 64)),
    ],
    Others::Refused,
);

/// Commands supplied by plugins require both the plugin ID and the integration ID.
const SECRET_PLUGIN: Shape = Shape::Object(
    &[required(
        "pluginIntegration",
        Shape::Object(
            &[
                required("pluginId", Shape::Utf16Length(1, 128)),
                required("integrationId", Shape::Utf16Length(1, 128)),
            ],
            Others::Refused,
        ),
    )],
    Others::Refused,
);

/// Selects the provider by `source` first so errors can point to that provider's fields.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.core.ts#L45-L101>
const SECRETS_PROVIDERS: Shape = Shape::Map(&Shape::Tagged(
    "source",
    &[
        (
            "env",
            Shape::Object(
                &[field("allowlist", Shape::BoundedList(&Shape::Text, 0, 256))],
                Others::Refused,
            ),
        ),
        ("file", SECRET_FILE),
        ("exec", Shape::OneOf(&[SECRET_COMMAND, SECRET_PLUGIN])),
        ("store", Shape::Object(&[], Others::Refused)),
    ],
));

/// Fields and values for `secrets.defaults`.
const SECRETS_DEFAULTS: Shape = Shape::Object(
    &[
        field("env", Shape::Text),
        field("file", Shape::Text),
        field("exec", Shape::Text),
        field("store", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `secrets`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L330>
pub(super) const SECRETS: Shape = Shape::Object(
    &[
        field("egressProxy", SECRETS_EGRESS_PROXY),
        field("providers", SECRETS_PROVIDERS),
        field("defaults", SECRETS_DEFAULTS),
    ],
    Others::Refused,
);

/// Fields and values for `auth.profiles`.
const AUTH_PROFILES: Shape = Shape::Object(
    &[
        required("provider", Shape::Text),
        required(
            "mode",
            Shape::Word(&["api_key", "aws-sdk", "oauth", "token"]),
        ),
        field("email", Shape::Text),
        field("displayName", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `auth`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L331>
pub(super) const AUTH: Shape = Shape::Object(
    &[
        field("profiles", Shape::Map(&AUTH_PROFILES)),
        field("order", Shape::Map(&TEXTS)),
    ],
    Others::Refused,
);

/// Fields and values for `accessGroups`.
const DISCORD_AUDIENCE: Shape = Shape::Object(
    &[
        required("type", Shape::Word(&["discord.channelAudience"])),
        required("guildId", Shape::Filled),
        required("channelId", Shape::Filled),
        field("membership", Shape::Word(&["canViewChannel"])),
    ],
    Others::Refused,
);

/// Fields and values for `accessGroups`.
const MESSAGE_SENDERS: Shape = Shape::Object(
    &[
        required("type", Shape::Word(&["message.senders"])),
        required("members", Shape::Map(&Shape::List(&Shape::Filled, 0))),
    ],
    Others::Refused,
);

/// Fields and values for `accessGroups`.
const ACCESS_GROUP: Shape = Shape::OneOf(&[DISCORD_AUDIENCE, MESSAGE_SENDERS]);

/// Fields and values for `accessGroups`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L352>
pub(super) const ACCESS_GROUPS: Shape = Shape::Map(&ACCESS_GROUP);
