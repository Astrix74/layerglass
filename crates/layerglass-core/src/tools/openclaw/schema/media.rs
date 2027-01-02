//! Field table for rules governing how tools handle media and links.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agent-runtime.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.core.ts>
use super::{
    SECRET, TEXT_MAP, TEXTS, requests::PROVIDER_REQUEST_PROXY_TLS, requests::REQUEST_AUTH,
    requests::REQUEST_PROXY, sessions::SESSION_SEND_POLICY,
};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `tools.media.models.request`.
const TOOLS_MEDIA_MODELS_REQUEST: Shape = Shape::Object(
    &[
        field("headers", Shape::Map(&SECRET)),
        field("auth", REQUEST_AUTH),
        field("proxy", REQUEST_PROXY),
        field("tls", PROVIDER_REQUEST_PROXY_TLS),
    ],
    Others::Refused,
);

/// Fields and values for `tools.media.models`.
const TOOLS_MEDIA_MODELS: Shape = Shape::Object(
    &[
        field("provider", Shape::Text),
        field("model", Shape::Text),
        field(
            "capabilities",
            Shape::List(&Shape::Word(&["image", "audio", "video"]), 0),
        ),
        field("type", Shape::Word(&["provider", "cli"])),
        field("command", Shape::Text),
        field("args", TEXTS),
        field("maxChars", Shape::PositiveWhole),
        field("maxBytes", Shape::PositiveWhole),
        field("prompt", Shape::Text),
        field("timeoutSeconds", Shape::PositiveWhole),
        field("language", Shape::Text),
        field(
            "providerOptions",
            Shape::Map(&Shape::Map(&Shape::OneOf(&[
                Shape::Text,
                Shape::Between(f64::MIN, f64::MAX),
                Shape::Switch,
                TEXTS,
            ]))),
        ),
        field("baseUrl", Shape::Text),
        field("headers", TEXT_MAP),
        field("request", TOOLS_MEDIA_MODELS_REQUEST),
        field("profile", Shape::Text),
        field("preferredProfile", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `tools.media.image.attachments`.
const TOOLS_MEDIA_IMAGE_ATTACHMENTS: Shape = Shape::Object(
    &[
        field("mode", Shape::Word(&["first", "all"])),
        field("maxAttachments", Shape::PositiveWhole),
        field("prefer", Shape::Word(&["first", "last", "path", "url"])),
    ],
    Others::Refused,
);

/// Fields and values for `tools.media.image`.
const TOOLS_MEDIA_IMAGE: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("preferredModel", Shape::Filled),
        field("scope", SESSION_SEND_POLICY),
        field("maxBytes", Shape::PositiveWhole),
        field("maxChars", Shape::PositiveWhole),
        field("prompt", Shape::Text),
        field("timeoutSeconds", Shape::PositiveWhole),
        field("language", Shape::Text),
        field(
            "providerOptions",
            Shape::Map(&Shape::Map(&Shape::OneOf(&[
                Shape::Text,
                Shape::Between(f64::MIN, f64::MAX),
                Shape::Switch,
                TEXTS,
            ]))),
        ),
        field("baseUrl", Shape::Text),
        field("headers", TEXT_MAP),
        field("request", TOOLS_MEDIA_MODELS_REQUEST),
        field("attachments", TOOLS_MEDIA_IMAGE_ATTACHMENTS),
    ],
    Others::Refused,
);

/// Fields and values for `tools.media.audio`.
const TOOLS_MEDIA_AUDIO: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("preferredModel", Shape::Filled),
        field("scope", SESSION_SEND_POLICY),
        field("maxBytes", Shape::PositiveWhole),
        field("maxChars", Shape::PositiveWhole),
        field("prompt", Shape::Text),
        field("timeoutSeconds", Shape::PositiveWhole),
        field("language", Shape::Text),
        field(
            "providerOptions",
            Shape::Map(&Shape::Map(&Shape::OneOf(&[
                Shape::Text,
                Shape::Between(f64::MIN, f64::MAX),
                Shape::Switch,
                TEXTS,
            ]))),
        ),
        field("baseUrl", Shape::Text),
        field("headers", TEXT_MAP),
        field("request", TOOLS_MEDIA_MODELS_REQUEST),
        field("attachments", TOOLS_MEDIA_IMAGE_ATTACHMENTS),
        field("echoTranscript", Shape::Switch),
        field("echoFormat", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `tools.media`.
pub(super) const TOOLS_MEDIA: Shape = Shape::Object(
    &[
        field("models", Shape::List(&TOOLS_MEDIA_MODELS, 0)),
        field("concurrency", Shape::PositiveWhole),
        field("image", TOOLS_MEDIA_IMAGE),
        field("audio", TOOLS_MEDIA_AUDIO),
        field("video", TOOLS_MEDIA_IMAGE),
    ],
    Others::Refused,
);

/// Fields and values for `tools.links.models`.
const TOOLS_LINKS_MODELS: Shape = Shape::Object(
    &[
        field("type", Shape::Word(&["cli"])),
        required("command", Shape::Filled),
        field("args", TEXTS),
        field("timeoutSeconds", Shape::PositiveWhole),
    ],
    Others::Refused,
);

/// Fields and values for `tools.links`.
pub(super) const TOOLS_LINKS: Shape = Shape::Object(
    &[
        field("enabled", Shape::Switch),
        field("scope", SESSION_SEND_POLICY),
        field("maxLinks", Shape::PositiveWhole),
        field("timeoutSeconds", Shape::PositiveWhole),
        field("models", Shape::List(&TOOLS_LINKS_MODELS, 0)),
    ],
    Others::Refused,
);
