//! Field table for Gateway authentication and roles.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.gateway-roles.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.gateway.ts>
use super::{SECRET, TEXTS};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `gateway.auth.identityScopes`.
const GATEWAY_AUTH_IDENTITY_SCOPES: Shape = Shape::Word(&[
    "operator.admin",
    "operator.read",
    "operator.write",
    "operator.cron",
    "operator.sessions.read",
    "operator.session-share.read",
    "operator.session-share.steer",
    "operator.sessions.write",
    "operator.approvals",
    "operator.questions",
    "operator.pairing",
    "operator.talk",
    "operator.talk.secrets",
]);

/// Fields and values for `gateway.auth.rateLimit`.
const GATEWAY_AUTH_RATE_LIMIT: Shape = Shape::Object(
    &[
        field("maxAttempts", Shape::Between(f64::MIN, f64::MAX)),
        field("windowMs", Shape::Between(f64::MIN, f64::MAX)),
        field("lockoutMs", Shape::Between(f64::MIN, f64::MAX)),
        field("exemptLoopback", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.auth.trustedProxy.gitCoauthor`.
const TRUSTED_PROXY_GIT_COAUTHOR: Shape = Shape::Object(
    &[
        required("nameHeader", Shape::Text),
        required("emailHeader", Shape::Text),
        field("emailVerifiedHeader", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.auth.trustedProxy.cloudflareAccessOidc`.
const TRUSTED_PROXY_CLOUDFLARE_ACCESS_OIDC: Shape = Shape::Object(
    &[
        required("issuer", Shape::Text),
        required("providerId", Shape::Filled),
        required("githubAccountIdClaim", Shape::Filled),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.auth.trustedProxy`.
const GATEWAY_AUTH_TRUSTED_PROXY: Shape = Shape::Object(
    &[
        required("userHeader", Shape::Filled),
        field("requiredHeaders", TEXTS),
        field("allowUsers", TEXTS),
        field("allowLoopback", Shape::Switch),
        field(
            "delegation",
            Shape::Object(&[required("credentialFile", Shape::Text)], Others::Refused),
        ),
        field("gitCoauthor", TRUSTED_PROXY_GIT_COAUTHOR),
        field(
            "cloudflareAccessJwt",
            Shape::Object(
                &[
                    required("issuer", Shape::Text),
                    required("audience", Shape::Filled),
                ],
                Others::Refused,
            ),
        ),
        field("cloudflareAccessOidc", TRUSTED_PROXY_CLOUDFLARE_ACCESS_OIDC),
        field(
            "deviceAutoApprove",
            Shape::Object(
                &[
                    field("enabled", Shape::Switch),
                    field("scopes", Shape::List(&Shape::Filled, 0)),
                ],
                Others::Refused,
            ),
        ),
        field("narrowToDeviceGrant", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.auth`.
pub(super) const GATEWAY_AUTH: Shape = Shape::Object(
    &[
        field(
            "mode",
            Shape::Word(&["none", "token", "password", "trusted-proxy"]),
        ),
        field("token", SECRET),
        field("password", SECRET),
        field("allowTailscale", Shape::Switch),
        field(
            "identityScopes",
            Shape::Map(&Shape::List(&GATEWAY_AUTH_IDENTITY_SCOPES, 0)),
        ),
        field("rateLimit", GATEWAY_AUTH_RATE_LIMIT),
        field("trustedProxy", GATEWAY_AUTH_TRUSTED_PROXY),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.roles.definitions.sessions`.
const GATEWAY_ROLES_DEFINITIONS_SESSIONS: Shape = Shape::Object(
    &[
        required(
            "others",
            Shape::Word(&["none", "invited", "view", "suggest", "write"]),
        ),
        field(
            "maxInvitedAccess",
            Shape::Word(&["read", "suggest", "send"]),
        ),
        field(
            "invitedPermission",
            Shape::Word(&["read-only", "guarded", "workspace", "full"]),
        ),
        field("invitedTools", Shape::List(&Shape::Filled, 0)),
        field("invitedAlsoAllow", Shape::List(&Shape::Filled, 0)),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.roles.definitions.modelPolicy`.
const GATEWAY_ROLES_DEFINITIONS_MODEL_POLICY: Shape = Shape::Object(
    &[
        field("sourceAgent", Shape::Filled),
        field("allow", Shape::List(&Shape::Filled, 0)),
        field("deny", Shape::List(&Shape::Filled, 0)),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.roles.definitions`.
const GATEWAY_ROLES_DEFINITIONS: Shape = Shape::Object(
    &[
        required("sessions", GATEWAY_ROLES_DEFINITIONS_SESSIONS),
        field("sandbox", Shape::Word(&["inherit", "required"])),
        required(
            "agents",
            Shape::OneOf(&[Shape::List(&Shape::Filled, 0), Shape::Word(&["*"])]),
        ),
        field(
            "projects",
            Shape::OneOf(&[Shape::List(&Shape::Filled, 0), Shape::Word(&["*"])]),
        ),
        field("workerProfiles", Shape::List(&Shape::Filled, 0)),
        field("modelPolicy", GATEWAY_ROLES_DEFINITIONS_MODEL_POLICY),
        field(
            "accessPrograms",
            Shape::Object(
                &[required(
                    "cyber",
                    Shape::List(&Shape::Word(&["daybreak_blue", "daybreak_red"]), 0),
                )],
                Others::Refused,
            ),
        ),
        required("scopes", Shape::List(&GATEWAY_AUTH_IDENTITY_SCOPES, 0)),
        field("accessPolicyPlugin", Shape::TrimmedUtf16Length(1, 128)),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.roles`.
pub(super) const GATEWAY_ROLES: Shape = Shape::Object(
    &[
        field("default", Shape::TrimmedUtf16Length(1, 128)),
        field(
            "assignments",
            Shape::Object(
                &[field(
                    "byGithubLogin",
                    Shape::Map(&Shape::TrimmedUtf16Length(1, 128)),
                )],
                Others::Refused,
            ),
        ),
        required("definitions", Shape::Map(&GATEWAY_ROLES_DEFINITIONS)),
    ],
    Others::Refused,
);
