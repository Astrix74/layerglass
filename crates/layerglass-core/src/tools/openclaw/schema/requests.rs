//! Field table for model and media service request options.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.core.ts>
use super::SECRET;
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `models.providers.request.auth`.
const PROVIDER_REQUEST_AUTH: Shape = Shape::Object(
    &[
        required("mode", Shape::Word(&["header"])),
        required("headerName", Shape::Filled),
        required("value", SECRET),
        field("prefix", Shape::Text),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.request.auth`.
pub(super) const REQUEST_AUTH: Shape = Shape::OneOf(&[
    Shape::Object(
        &[required("mode", Shape::Word(&["provider-default"]))],
        Others::Refused,
    ),
    Shape::Object(
        &[
            required("mode", Shape::Word(&["authorization-bearer"])),
            required("token", SECRET),
        ],
        Others::Refused,
    ),
    PROVIDER_REQUEST_AUTH,
]);

/// Fields and values for `models.providers.request.proxy.tls`.
pub(super) const PROVIDER_REQUEST_PROXY_TLS: Shape = Shape::Object(
    &[
        field("ca", SECRET),
        field("cert", SECRET),
        field("key", SECRET),
        field("passphrase", SECRET),
        field("serverName", Shape::Text),
        field("insecureSkipVerify", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.request.proxy`.
const PROVIDER_REQUEST_PROXY: Shape = Shape::Object(
    &[
        required("mode", Shape::Word(&["env-proxy"])),
        field("tls", PROVIDER_REQUEST_PROXY_TLS),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.request.proxy`.
const PROVIDER_REQUEST_PROXY_EXPLICIT_PROXY: Shape = Shape::Object(
    &[
        required("mode", Shape::Word(&["explicit-proxy"])),
        required("url", Shape::Filled),
        field("tls", PROVIDER_REQUEST_PROXY_TLS),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.request.proxy`.
pub(super) const REQUEST_PROXY: Shape = Shape::OneOf(&[
    PROVIDER_REQUEST_PROXY,
    PROVIDER_REQUEST_PROXY_EXPLICIT_PROXY,
]);
