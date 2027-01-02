//! Field table for Gateway authentication, access, and network settings.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.gateway.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{
    SECRET, TEXTS, TOGGLE, authentication::GATEWAY_AUTH, authentication::GATEWAY_ROLES,
    transport::GATEWAY_HTTP, transport::GATEWAY_NODES, transport::GATEWAY_PUSH,
    transport::GATEWAY_REMOTE, transport::GATEWAY_TAILSCALE, transport::GATEWAY_TLS,
};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `gateway.resources`.
const GATEWAY_RESOURCES: Shape = Shape::Object(
    &[
        field("profile", Shape::Word(&["auto", "standard", "lean"])),
        field("memoryBudgetMiB", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.sessionControl`.
const GATEWAY_SESSION_CONTROL: Shape = Shape::Object(
    &[
        field("publicationReadEnabled", Shape::Switch),
        field("steeringEnabled", Shape::Switch),
        field("publicationWriteEnabled", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.portals.permanent`.
const GATEWAY_PORTALS_PERMANENT: Shape = Shape::Object(
    &[
        required("port", Shape::Whole(1, 65_535)),
        field("title", Shape::TrimmedUtf16Length(1, 120)),
        field("description", Shape::Utf16Length(0, 1000)),
        field("path", Shape::Text),
        field("icon", Shape::Utf16Length(0, 32_768)),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.portals`.
const GATEWAY_PORTALS: Shape = Shape::Object(
    &[
        field(
            "ingress",
            Shape::Object(
                &[
                    required("domain", Shape::Text),
                    required("port", Shape::Whole(1, 65_535)),
                ],
                Others::Refused,
            ),
        ),
        field("permanent", Shape::Map(&GATEWAY_PORTALS_PERMANENT)),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.openclawId`.
const GATEWAY_OPENCLAW_ID: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("protocol", Shape::Word(&["v1", "v2"])),
        field("issuerUrl", Shape::Text),
        field("clientId", Shape::TrimmedUtf16Length(1, 128)),
        field("discoveryUrl", Shape::Text),
        field("relayUrl", Shape::Text),
        field("relayUrls", Shape::List(&Shape::Text, 1)),
        field("loaderDomain", Shape::Text),
        field("ownerDeviceInactivityDays", Shape::Whole(1, 3650)),
        field("memberDeviceInactivityDays", Shape::Whole(1, 3650)),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.projects`.
const GATEWAY_PROJECTS: Shape = Shape::Object(
    &[
        field(
            "defaultRepository",
            Shape::Object(
                &[
                    required("url", Shape::Filled),
                    field("ref", Shape::TrimmedUtf16Length(1, 255)),
                ],
                Others::Refused,
            ),
        ),
        field("nativeGitHubSearch", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.controlUi.experimental.composerPredictions`.
const GATEWAY_CONTROL_UI_EXPERIMENTAL_COMPOSER_PREDICTIONS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field(
            "model",
            Shape::Word(&["utility", "conversation", "default"]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.controlUi.experimental`.
const GATEWAY_CONTROL_UI_EXPERIMENTAL: Shape = Shape::Object(
    &[
        field("customPlugins", Shape::Switch),
        field("templates", Shape::Switch),
        field("chatBubbles", Shape::Switch),
        field("audioRecordings", Shape::Switch),
        field(
            "composerPredictions",
            GATEWAY_CONTROL_UI_EXPERIMENTAL_COMPOSER_PREDICTIONS,
        ),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.controlUi.environment`.
const GATEWAY_CONTROL_UI_ENVIRONMENT: Shape = Shape::Object(
    &[
        required("label", Shape::TrimmedUtf16Length(1, 24)),
        required(
            "color",
            Shape::Word(&[
                "teal", "amber", "purple", "coral", "pink", "blue", "green", "red", "gray",
            ]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.controlUi`.
const GATEWAY_CONTROL_UI: Shape = Shape::Object(
    &[
        field("dangerouslyDisableDeviceAuth", Shape::Switch),
        field("enabled", Shape::Switch),
        field("basePath", Shape::Text),
        field("experimental", GATEWAY_CONTROL_UI_EXPERIMENTAL),
        field("root", Shape::Text),
        field("environment", GATEWAY_CONTROL_UI_ENVIRONMENT),
        field("communityInvite", Shape::Switch),
        field(
            "newSessionModelDefaults",
            Shape::Word(&["last-used", "configured"]),
        ),
        field(
            "github",
            Shape::Object(
                &[field("host", Shape::Text), field("token", SECRET)],
                Others::Refused,
            ),
        ),
        field("sessionObserver", Shape::Switch),
        field(
            "embedSandbox",
            Shape::Word(&["strict", "scripts", "trusted"]),
        ),
        field("allowExternalEmbedUrls", Shape::Switch),
        field("automaticallyFetchFavicons", Shape::Switch),
        field("allowedOrigins", TEXTS),
        field("dangerouslyAllowHostHeaderOriginFallback", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.terminal`.
const GATEWAY_TERMINAL: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("shell", Shape::Text),
        field("detachedSessionTimeoutSeconds", Shape::Count),
    ],
    Others::Refused,
);

/// Fields and values for `gateway`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L534>
pub(super) const GATEWAY: Shape = Shape::Object(
    &[
        field("resources", GATEWAY_RESOURCES),
        field("sessionControl", GATEWAY_SESSION_CONTROL),
        field("port", Shape::Whole(1, 65_535)),
        field("mode", Shape::Word(&["local", "remote"])),
        field(
            "bind",
            Shape::Word(&["auto", "lan", "loopback", "custom", "tailnet"]),
        ),
        field("customBindHost", Shape::Text),
        field("publicOrigin", Shape::Text),
        field("portals", GATEWAY_PORTALS),
        field("openclawId", GATEWAY_OPENCLAW_ID),
        field(
            "github",
            Shape::Object(
                &[
                    field("host", Shape::Filled),
                    field("apiBaseUrl", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
        field("repositoryIntegration", Shape::Filled),
        field("projects", GATEWAY_PROJECTS),
        field("controlUi", GATEWAY_CONTROL_UI),
        field("uploads", TOGGLE),
        field("cliAgents", TOGGLE),
        field("terminal", GATEWAY_TERMINAL),
        field("auth", GATEWAY_AUTH),
        field("roles", GATEWAY_ROLES),
        field("trustedProxies", TEXTS),
        field("allowRealIpFallback", Shape::Switch),
        field(
            "tools",
            Shape::Object(
                &[field("deny", TEXTS), field("allow", TEXTS)],
                Others::Refused,
            ),
        ),
        field("tailscale", GATEWAY_TAILSCALE),
        field("remote", GATEWAY_REMOTE),
        field(
            "reload",
            Shape::Object(
                &[field("mode", Shape::Word(&["off", "hybrid"]))],
                Others::Refused,
            ),
        ),
        field("tls", GATEWAY_TLS),
        field("http", GATEWAY_HTTP),
        field("push", GATEWAY_PUSH),
        field("nodes", GATEWAY_NODES),
    ],
    Others::Refused,
);
