//! Field table for browser and interface preferences.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-runtime.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{TEXTS, TOGGLE};
use crate::format::shape::{Others, Shape, field};

/// Fields and values for `browser.ssrfPolicy`.
pub(super) const BROWSER_SSRF_POLICY: Shape = Shape::Object(
    &[
        field("dangerouslyAllowPrivateNetwork", Shape::Switch),
        field("allowRfc2544BenchmarkRange", Shape::Switch),
        field("allowIpv6UniqueLocalRange", Shape::Switch),
        field("allowedHostnames", TEXTS),
        field("blockedHostnames", TEXTS),
    ],
    Others::Refused,
);

/// Fields and values for `browser.profiles`.
const BROWSER_PROFILES: Shape = Shape::Object(
    &[
        field(
            "engine",
            Shape::Word(&["chromium", "lightpanda", "kitesurf"]),
        ),
        field("cdpPort", Shape::Whole(1, 65535)),
        field("cdpUrl", Shape::Text),
        field("userDataDir", Shape::Text),
        field("mcpCommand", Shape::Text),
        field("mcpArgs", TEXTS),
        field(
            "driver",
            Shape::Word(&["openclaw", "clawd", "existing-session", "extension"]),
        ),
        field("headless", Shape::Switch),
        field("executablePath", Shape::Text),
        field("attachOnly", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `browser`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L226>
pub(super) const BROWSER: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("allowSystemProfileImport", Shape::Switch),
        field("evaluateEnabled", Shape::Switch),
        field("cdpUrl", Shape::Text),
        field("executablePath", Shape::Text),
        field("headless", Shape::Switch),
        field("noSandbox", Shape::Switch),
        field("attachOnly", Shape::Switch),
        field("defaultProfile", Shape::Text),
        field(
            "snapshotDefaults",
            Shape::Object(
                &[field("mode", Shape::Word(&["efficient"]))],
                Others::Refused,
            ),
        ),
        field("ssrfPolicy", BROWSER_SSRF_POLICY),
        field("profiles", Shape::Map(&BROWSER_PROFILES)),
        field("extraArgs", TEXTS),
        field("tabCleanup", TOGGLE),
        field(
            "extensionRelay",
            Shape::Object(&[field("allowLegacyAuth", Shape::Switch)], Others::Refused),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `ui.prefs.theme`.
const UI_PREFS_THEME: Shape = Shape::Word(&[
    "claw",
    "knot",
    "dash",
    "absolutely",
    "tide",
    "beacon",
    "phosphor",
    "crt",
    "manuscript",
    "rose",
    "miami",
    "custom",
]);

/// Fields and values for `ui.prefs`.
const UI_PREFS: Shape = Shape::Object(
    &[
        field("theme", UI_PREFS_THEME),
        field("themeMode", Shape::Word(&["light", "dark", "system"])),
        field(
            "accent",
            Shape::OneOf(&[Shape::Text, Shape::Word(&["theme"])]),
        ),
        field("locale", Shape::Utf16Length(0, 20)),
        field("chatShowThinking", Shape::Switch),
        field("chatShowToolCalls", Shape::Switch),
        field("chatPersistCommentary", Shape::Switch),
        field(
            "chatSendShortcut",
            Shape::Word(&["enter", "modifier-enter"]),
        ),
        field("chatFollowUpMode", Shape::Word(&["steer", "queue"])),
        field("sidebarEntries", TEXTS),
    ],
    Others::Refused,
);

/// Fields and values for `ui`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L280>
pub(super) const UI: Shape = Shape::Object(
    &[field("seamColor", Shape::Text), field("prefs", UI_PREFS)],
    Others::Refused,
);

/// Fields and values for `surfaces`.
const SURFACES_ENTRY: Shape = Shape::Object(
    &[field(
        "silentReply",
        Shape::Object(
            &[field("group", Shape::Word(&["allow", "disallow"]))],
            Others::Refused,
        ),
    )],
    Others::Refused,
);

/// Fields and values for `surfaces`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L591>
pub(super) const SURFACES: Shape = Shape::Map(&SURFACES_ENTRY);
