//! Field table for Gateway network connections and remote nodes.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.gateway.ts>
use super::{SECRET, TEXTS, TOGGLE};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `gateway.tailscale`.
pub(super) const GATEWAY_TAILSCALE: Shape = Shape::Object(
    &[
        field("mode", Shape::Word(&["off", "serve", "funnel"])),
        field("preserveFunnel", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.remote`.
pub(super) const GATEWAY_REMOTE: Shape = Shape::Object(
    &[
        field("url", Shape::Text),
        field("transport", Shape::Word(&["ssh", "direct"])),
        field("remotePort", Shape::Whole(1, 65_535)),
        field("token", SECRET),
        field("password", SECRET),
        field("edgeAuth", Shape::Map(&SECRET)),
        field("tlsFingerprint", Shape::Text),
        field("sshTarget", Shape::Text),
        field("sshIdentity", Shape::Text),
        field("sshHostKeyPolicy", Shape::Word(&["strict", "openssh"])),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.tls`.
pub(super) const GATEWAY_TLS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("autoGenerate", Shape::Switch),
        field("certPath", Shape::Text),
        field("keyPath", Shape::Text),
        field("caPath", Shape::Text),
    ],
    Others::Ignored,
);

/// Fields and values for `gateway.http.endpoints.chatCompletions.images`.
const HTTP_CHAT_COMPLETIONS_IMAGES: Shape = Shape::Object(
    &[
        field("allowUrl", Shape::Switch),
        field("urlAllowlist", TEXTS),
        field("allowedMimes", TEXTS),
        field("maxBytes", Shape::PositiveWhole),
        field("maxRedirects", Shape::Count),
        field("timeoutMs", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.http.endpoints.chatCompletions`.
const HTTP_CHAT_COMPLETIONS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("images", HTTP_CHAT_COMPLETIONS_IMAGES),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.http.endpoints.responses.files.pdf`.
const HTTP_RESPONSES_FILES_PDF: Shape = Shape::Object(
    &[
        field("maxPages", Shape::PositiveWhole),
        field("maxPixels", Shape::PositiveWhole),
        field("minTextChars", Shape::Count),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.http.endpoints.responses.files`.
const HTTP_RESPONSES_FILES: Shape = Shape::Object(
    &[
        field("allowUrl", Shape::Switch),
        field("urlAllowlist", TEXTS),
        field("allowedMimes", TEXTS),
        field("maxBytes", Shape::PositiveWhole),
        field("maxRedirects", Shape::Count),
        field("timeoutMs", Shape::PositiveWhole),
        field("maxChars", Shape::PositiveWhole),
        field("pdf", HTTP_RESPONSES_FILES_PDF),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.http.endpoints.responses`.
const HTTP_RESPONSES: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("maxUrlParts", Shape::Count),
        field("files", HTTP_RESPONSES_FILES),
        field("images", HTTP_CHAT_COMPLETIONS_IMAGES),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.http.endpoints`.
const GATEWAY_HTTP_ENDPOINTS: Shape = Shape::Object(
    &[
        field("chatCompletions", HTTP_CHAT_COMPLETIONS),
        field("responses", HTTP_RESPONSES),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.http`.
pub(super) const GATEWAY_HTTP: Shape = Shape::Object(
    &[
        field("endpoints", GATEWAY_HTTP_ENDPOINTS),
        field(
            "securityHeaders",
            Shape::Object(
                &[field(
                    "strictTransportSecurity",
                    Shape::OneOf(&[Shape::Text, Shape::Switch]),
                )],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.push.apns`.
const GATEWAY_PUSH_APNS: Shape = Shape::Object(
    &[field(
        "relay",
        Shape::Object(
            &[
                field("baseUrl", Shape::Text),
                field("timeoutMs", Shape::PositiveWhole),
            ],
            Others::Refused,
        ),
    )],
    Others::Refused,
);

/// Fields and values for `gateway.push`.
pub(super) const GATEWAY_PUSH: Shape =
    Shape::Object(&[field("apns", GATEWAY_PUSH_APNS)], Others::Refused);

/// Fields and values for `gateway.nodes.ssh`.
const GATEWAY_NODES_SSH: Shape = Shape::Object(
    &[
        required("host", Shape::Filled),
        required("user", Shape::Text),
        required("port", Shape::Whole(1, 65535)),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.nodes.pairing.sshVerify`.
const GATEWAY_NODES_PAIRING_SSH_VERIFY: Shape = Shape::Object(
    &[
        field("user", Shape::Text),
        field("identity", Shape::Text),
        field("timeoutMs", Shape::PositiveWhole),
        field("cidrs", TEXTS),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.nodes.pairing.sshVerify`.
const SSH_VERIFICATION: Shape = Shape::OneOf(&[Shape::Switch, GATEWAY_NODES_PAIRING_SSH_VERIFY]);

/// Fields and values for `gateway.nodes.pairing`.
const GATEWAY_NODES_PAIRING: Shape = Shape::Object(
    &[
        field("autoApproveLocal", Shape::Switch),
        field("autoApproveCidrs", TEXTS),
        field("sshVerify", SSH_VERIFICATION),
    ],
    Others::Refused,
);

/// Fields and values for `gateway.nodes`.
pub(super) const GATEWAY_NODES: Shape = Shape::Object(
    &[
        field("ssh", Shape::Map(&GATEWAY_NODES_SSH)),
        field(
            "browser",
            Shape::Object(
                &[
                    field("mode", Shape::Word(&["auto", "manual", "off"])),
                    field("node", Shape::Text),
                ],
                Others::Refused,
            ),
        ),
        field("pairing", GATEWAY_NODES_PAIRING),
        field("pluginTools", TOGGLE),
        field("allowSkills", Shape::Switch),
        field(
            "commands",
            Shape::Object(
                &[field("allow", TEXTS), field("deny", TEXTS)],
                Others::Refused,
            ),
        ),
    ],
    Others::Refused,
);
