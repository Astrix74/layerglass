//! Field table for storage paths, databases, and desktop hosts.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.database.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.desktop.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{FREE, SECRET};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `database.families`.
const DATABASE_FAMILIES: Shape = Shape::Object(
    &[
        field(
            "state",
            Shape::Object(
                &[required("engine", Shape::Word(&["sqlite", "postgres"]))],
                Others::Refused,
            ),
        ),
        field(
            "agent",
            Shape::Object(
                &[required("engine", Shape::Word(&["sqlite", "postgres"]))],
                Others::Refused,
            ),
        ),
        field(
            "workboard",
            Shape::Object(
                &[required("engine", Shape::Word(&["sqlite", "postgres"]))],
                Others::Refused,
            ),
        ),
        field(
            "logbook",
            Shape::Object(
                &[required("engine", Shape::Word(&["sqlite", "postgres"]))],
                Others::Refused,
            ),
        ),
        field(
            "team-reports",
            Shape::Object(
                &[required("engine", Shape::Word(&["sqlite", "postgres"]))],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `database.postgres`.
const DATABASE_POSTGRES: Shape = Shape::Object(
    &[
        field("connection", SECRET),
        field("schemaPrefix", Shape::Text),
        field("recoveryCaptures", Shape::Word(&["portable", "server"])),
        field(
            "ownership",
            Shape::Word(&["state-directory", "installation"]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `database`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L536>
pub(super) const DATABASE: Shape = Shape::Object(
    &[
        field("engine", Shape::Word(&["sqlite", "postgres"])),
        field("families", DATABASE_FAMILIES),
        field("postgres", DATABASE_POSTGRES),
    ],
    Others::Refused,
);

/// Fields and values for `storage.locations`.
const STORAGE_LOCATIONS: Shape = Shape::Object(
    &[
        required("provider", Shape::Filled),
        required("settings", FREE),
        required(
            "encryption",
            Shape::OneOf(&[
                Shape::Object(&[required("passphrase", SECRET)], Others::Refused),
                Shape::Word(&["none"]),
            ]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `storage`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L537>
pub(super) const STORAGE: Shape = Shape::Object(
    &[field("locations", Shape::Map(&STORAGE_LOCATIONS))],
    Others::Refused,
);

/// Fields and values for `desktop.host`.
const DESKTOP_HOST: Shape = Shape::Object(
    &[
        required("enabled", Shape::Switch),
        field("managed", Shape::Switch),
        field("port", Shape::Whole(1, 65_535)),
        field("passwordFile", Shape::Filled),
    ],
    Others::Refused,
);

/// Fields and values for `desktop`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L538>
pub(super) const DESKTOP: Shape = Shape::Object(&[field("host", DESKTOP_HOST)], Others::Refused);
