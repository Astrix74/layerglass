//! Field table for provider and model connections, parameters, and pricing.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.core.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{
    FREE, SECRET, TEXT_MAP, TEXTS, compatibility::MODEL_COMPAT,
    requests::PROVIDER_REQUEST_PROXY_TLS, requests::REQUEST_AUTH, requests::REQUEST_PROXY,
};
use crate::format::shape::{Others, Shape, field, required};

/// Fields and values for `models.providers.icon`.
const PROVIDER_ICON: Shape = Shape::OneOf(&[
    Shape::Object(
        &[
            required("source", Shape::Word(&["file"])),
            required("path", Shape::TrimmedUtf16Length(1, 4096)),
        ],
        Others::Refused,
    ),
    Shape::Object(
        &[
            required("source", Shape::Word(&["url"])),
            required("url", Shape::Utf16Length(0, 4096)),
        ],
        Others::Refused,
    ),
    Shape::Object(
        &[
            required("source", Shape::Word(&["builtin"])),
            required("name", Shape::TrimmedUtf16Length(1, 100)),
        ],
        Others::Refused,
    ),
]);

/// Fields and values for `models.providers.api`.
const PROVIDER_API: Shape = Shape::Word(&[
    "openai-completions",
    "openai-responses",
    "openai-chatgpt-responses",
    "anthropic-messages",
    "google-generative-ai",
    "google-interactions",
    "google-vertex",
    "github-copilot",
    "bedrock-converse-stream",
    "ollama",
    "pi-messages",
    "azure-openai-responses",
]);

/// Fields and values for `models.providers.localService`.
const PROVIDER_LOCAL_SERVICE: Shape = Shape::Object(
    &[
        required("command", Shape::Filled),
        field("args", TEXTS),
        field("cwd", Shape::Filled),
        field("env", TEXT_MAP),
        field("healthUrl", Shape::Filled),
        field("readyTimeoutMs", Shape::PositiveWhole),
        field("idleStopMs", Shape::Count),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.request`.
const PROVIDER_REQUEST: Shape = Shape::Object(
    &[
        field("headers", Shape::Map(&SECRET)),
        field("auth", REQUEST_AUTH),
        field("proxy", REQUEST_PROXY),
        field("tls", PROVIDER_REQUEST_PROXY_TLS),
        field("allowPrivateNetwork", Shape::Switch),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.models.cost.tieredPricing`.
const MODEL_COST_TIERED_PRICING: Shape = Shape::Object(
    &[
        required("input", Shape::Between(f64::MIN, f64::MAX)),
        required("output", Shape::Between(f64::MIN, f64::MAX)),
        required("cacheRead", Shape::Between(f64::MIN, f64::MAX)),
        required("cacheWrite", Shape::Between(f64::MIN, f64::MAX)),
        required(
            "range",
            Shape::BoundedList(&Shape::Between(f64::MIN, f64::MAX), 1, 2),
        ),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.models.cost`.
const MODEL_COST: Shape = Shape::Object(
    &[
        field("input", Shape::Between(f64::MIN, f64::MAX)),
        field("output", Shape::Between(f64::MIN, f64::MAX)),
        field("cacheRead", Shape::Between(f64::MIN, f64::MAX)),
        field("cacheWrite", Shape::Between(f64::MIN, f64::MAX)),
        field(
            "unpriced",
            Shape::List(
                &Shape::Word(&["input", "output", "cacheRead", "cacheWrite"]),
                0,
            ),
        ),
        field("tieredPricing", Shape::List(&MODEL_COST_TIERED_PRICING, 0)),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.models.thinkingLevelMap`.
const MODEL_THINKING_LEVEL_MAP: Shape = Shape::Object(
    &[
        field("off", Shape::Nullable(&Shape::Text)),
        field("minimal", Shape::Nullable(&Shape::Text)),
        field("low", Shape::Nullable(&Shape::Text)),
        field("medium", Shape::Nullable(&Shape::Text)),
        field("high", Shape::Nullable(&Shape::Text)),
        field("xhigh", Shape::Nullable(&Shape::Text)),
        field("max", Shape::Nullable(&Shape::Text)),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.models.mediaInput.image`.
const MODEL_MEDIA_INPUT_IMAGE: Shape = Shape::Object(
    &[
        field("maxBytes", Shape::PositiveWhole),
        field("maxPixels", Shape::PositiveWhole),
        field("maxSidePx", Shape::PositiveWhole),
        field("preferredSidePx", Shape::PositiveWhole),
        field("tokenMode", Shape::Word(&["tile", "detail", "provider"])),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.models.mediaInput`.
const MODEL_MEDIA_INPUT: Shape =
    Shape::Object(&[field("image", MODEL_MEDIA_INPUT_IMAGE)], Others::Refused);

/// Fields and values for `models.providers.models`.
const PROVIDER_MODELS: Shape = Shape::Object(
    &[
        required("id", Shape::Filled),
        required("name", Shape::Filled),
        field("api", PROVIDER_API),
        field("baseUrl", Shape::Filled),
        field("reasoning", Shape::Switch),
        field(
            "input",
            Shape::List(&Shape::Word(&["text", "image", "video", "audio"]), 0),
        ),
        field("cost", MODEL_COST),
        field("contextWindow", Shape::Positive),
        field("contextTokens", Shape::PositiveWhole),
        field("maxTokens", Shape::Positive),
        field("thinkingLevelMap", MODEL_THINKING_LEVEL_MAP),
        field("params", FREE),
        field(
            "agentRuntime",
            Shape::Object(&[field("id", Shape::Text)], Others::Refused),
        ),
        field("headers", TEXT_MAP),
        field("compat", MODEL_COMPAT),
        field("mediaInput", MODEL_MEDIA_INPUT),
        field("responseModelEquivalent", Shape::Switch),
        field("metadataSource", Shape::Word(&["models-add"])),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers`.
const MODELS_PROVIDERS: Shape = Shape::Object(
    &[
        field("name", Shape::TrimmedUtf16Length(1, 100)),
        field("icon", PROVIDER_ICON),
        field("baseUrl", Shape::Text),
        field("apiKey", SECRET),
        field(
            "auth",
            Shape::Word(&[
                "api-key",
                "aws-sdk",
                "oauth",
                "token",
                "none",
                "native-command",
            ]),
        ),
        field("api", PROVIDER_API),
        field("maxTokens", Shape::Positive),
        field("timeoutSeconds", Shape::PositiveWhole),
        field("region", Shape::Filled),
        field("injectNumCtxForOpenAICompat", Shape::Switch),
        field("params", FREE),
        field(
            "agentRuntime",
            Shape::Object(&[field("id", Shape::Text)], Others::Refused),
        ),
        field("nativeCodexRouting", Shape::Switch),
        field("localService", PROVIDER_LOCAL_SERVICE),
        field("remote", Shape::Switch),
        field("headers", Shape::Map(&SECRET)),
        field("authHeader", Shape::Switch),
        field("request", PROVIDER_REQUEST),
        field("models", Shape::List(&PROVIDER_MODELS, 0)),
    ],
    Others::Refused,
);

/// Fields and values for `models`.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L379>
pub(super) const MODELS: Shape = Shape::Object(
    &[
        field("mode", Shape::Word(&["merge", "replace"])),
        field("providers", Shape::Map(&MODELS_PROVIDERS)),
        field(
            "catalogRefresh",
            Shape::Object(
                &[field("enabled", Shape::Switch), field("url", Shape::Text)],
                Others::Refused,
            ),
        ),
        field(
            "usage",
            Shape::Object(&[field("cacheTtlMs", Shape::Count)], Others::Refused),
        ),
    ],
    Others::Refused,
);
