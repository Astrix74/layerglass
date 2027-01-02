//! Validates each provider together with its models. An invalid field affects only its own
//! provider.
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/config/provider.ts>
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/model-compatibility.ts>
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/v1/config/provider.ts>
use super::values::{OBJECT, PAIRS, STRINGS, is_false, object};
use crate::format::shape::{
    Shape::{self, *},
    field, fits, required,
};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// Compares legacy provider IDs and IDs on allow and deny lists using their current names.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/v1/config/migrate.ts#L190-L195>
pub(super) fn legacy_id(id: &str) -> &str {
    match id {
        "azure-cognitive-services" => "azure",
        "google-vertex-anthropic" => "google-vertex",
        _ => id,
    }
}

const INTEGER: Shape = Whole(i64::MIN, i64::MAX);
const NUMBER: Shape = Between(f64::MIN, f64::MAX);
const COMPACTION: Shape = object(&[required("type", Word(&["summary", "native"]))]);
const ENCODING: Shape = Word(&["zstd", "gzip", "none"]);
const CACHE: Shape = object(&[
    field("ttl", Text),
    field(
        "warming",
        OneOf(&[
            Switch,
            object(&[field("interval", Text), field("duration", Text)]),
        ]),
    ),
]);
const COMPATIBILITY: Shape = object(&[
    field("reasoningField", Text),
    field("requireReasoning", Switch),
    field(
        "maxTokensField",
        Word(&["max_completion_tokens", "max_tokens"]),
    ),
    field("requireFinishReason", Switch),
    field("requireAssistantAfterTool", Switch),
    field("supportsPromptCacheKey", Switch),
    field("streamUsage", Switch),
    field("cacheFormat", Word(&["anthropic", "alibaba"])),
    field("requireSignature", Switch),
    field("mediaInput", Word(&["assets", "state", "root"])),
]);
const COST: Shape = object(&[
    field(
        "tier",
        object(&[
            required("type", Word(&["context"])),
            required("size", INTEGER),
        ]),
    ),
    required("input", NUMBER),
    required("output", NUMBER),
    field(
        "cache",
        object(&[field("read", NUMBER), field("write", NUMBER)]),
    ),
]);
const CAPABILITIES: Shape = object(&[
    field("tools", Switch),
    field("temperature", Switch),
    field("input", STRINGS),
    field("output", STRINGS),
    field("freeform", List(&Word(&["text", "regex", "lark"]), 0)),
    field("reasoning", object(&[required("supported", Switch)])),
]);
const REALTIME: Shape = object(&[
    required("protocol", Text),
    field("transports", List(&Word(&["webrtc", "websocket"]), 0)),
    field("auth", Word(&["ephemeral", "none", "direct"])),
]);
const MODEL_SETTINGS: Shape = object(&[
    field("compaction", COMPACTION),
    field("cache", CACHE),
    field("encoding", ENCODING),
]);
const VARIANT_SETTINGS: Shape =
    object(&[field("compaction", COMPACTION), field("encoding", ENCODING)]);
const DISCOVERY: Shape = object(&[
    required("format", Word(&["openai", "openrouter", "litellm"])),
    field("path", Text),
]);
const SETTINGS: Shape = object(&[
    field("transport", Word(&["http", "websocket"])),
    field("encoding", ENCODING),
    field(
        "tls",
        object(&[
            required("cert", Text),
            required("key", Text),
            field("passphrase", Text),
        ]),
    ),
    field("compaction", COMPACTION),
    field("cache", CACHE),
]);
const MODEL: Shape = object(&[
    field("name", Text),
    field("modelID", Text),
    field("family", Text),
    field("package", Text),
    field("disabled", Switch),
    field("settings", MODEL_SETTINGS),
    field("type", Text),
    field("releaseDate", Text),
    field("compatibility", COMPATIBILITY),
    field("realtime", REALTIME),
    field("cost", OneOf(&[COST, List(&COST, 0)])),
    field("body", OBJECT),
    field("headers", PAIRS),
    field("capabilities", CAPABILITIES),
    field(
        "limit",
        object(&[
            field("context", INTEGER),
            field("input", INTEGER),
            field("output", INTEGER),
        ]),
    ),
    field(
        "variants",
        List(
            &object(&[
                required("id", Text),
                field("headers", PAIRS),
                field("body", OBJECT),
                field("settings", VARIANT_SETTINGS),
            ]),
            0,
        ),
    ),
]);
const PROVIDER: Shape = object(&[
    field("name", Text),
    field("canonical", Text),
    field("env", STRINGS),
    field("package", Text),
    field("identity", Text),
    field("settings", SETTINGS),
    field("body", OBJECT),
    field("headers", PAIRS),
    field("compatibility", COMPATIBILITY),
    field("discovery", DISCOVERY),
    field("models", Map(&MODEL)),
]);

/// Providers and individual models use the same syntax for cache lifetimes.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/provider.ts#L49-L74>
fn ttl(v: &Value) -> bool {
    static TTL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[0-9]+(ms|s|m|h|d)$").expect("the cache lifetime regex should compile")
    });
    v.pointer("/settings/cache/ttl")
        .and_then(Value::as_str)
        .is_none_or(|s| TTL.is_match(s))
}

/// Models can override provider compatibility options. Reads reasoning controls only when the model
/// explicitly supports reasoning.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/config/provider.ts#L61-L73>
fn model_options(v: &Value) -> bool {
    static DATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[0-9]{4}-[0-9]{2}(-[0-9]{2})?$")
            .expect("the model release date regex should compile")
    });
    const FEATURES: Shape = object(&[
        field("supportsThinkingBlockBinding", Switch),
        field("supportsEffortUpdates", Switch),
        field("supportsSystemUpdates", Switch),
    ]);
    const REASONING: Shape = object(&[
        field("toggle", Switch),
        field("effort", STRINGS),
        field(
            "budget",
            object(&[field("min", INTEGER), field("max", INTEGER)]),
        ),
    ]);
    ttl(v)
        && v.get("releaseDate")
            .and_then(Value::as_str)
            .is_none_or(|s| DATE.is_match(s))
        && v.get("compatibility")
            .is_none_or(|compat| fits(compat, &FEATURES, &mut vec![]))
        && v.pointer("/capabilities/reasoning").is_none_or(|r| {
            r.get("supported") == Some(&Value::Bool(false)) || fits(r, &REASONING, &mut vec![])
        })
}

/// Checks the provider itself, its discovery path, and the syntax for disabling timeouts.
pub(super) fn provider(v: &Value) -> bool {
    fits(v, &PROVIDER, &mut vec![])
        && ttl(v)
        && v.get("models")
            .and_then(Value::as_object)
            .is_none_or(|models| models.values().all(model_options))
        && v.pointer("/discovery/path")
            .and_then(Value::as_str)
            .is_none_or(|s| {
                s.starts_with('/')
                    && !s.starts_with("//")
                    && !s.contains(['\\'])
                    && !s.contains(char::is_whitespace)
            })
        && ["timeout", "headerTimeout", "chunkTimeout"]
            .iter()
            .all(|key| {
                v.get("settings")
                    .and_then(|s| s.get(key))
                    .is_none_or(|v| v.is_number() || is_false(v))
            })
}

/// Legacy providers specify request headers and bodies in `options`. Checks both fields before
/// migration.
pub(super) fn legacy_provider(v: &Value) -> bool {
    const MEDIA: Shape = List(&Word(&["text", "audio", "image", "video", "pdf"]), 0);
    const TIER: Shape = object(&[
        required("input", NUMBER),
        required("output", NUMBER),
        field("cache_read", NUMBER),
        field("cache_write", NUMBER),
    ]);
    const OLD_MODEL: Shape = object(&[
        field("id", Text),
        field("name", Text),
        field("family", Text),
        field("release_date", Text),
        field("attachment", Switch),
        field("reasoning", Switch),
        field("temperature", Switch),
        field("tool_call", Switch),
        field(
            "interleaved",
            OneOf(&[Switch, Text, object(&[required("field", Text)])]),
        ),
        field(
            "cost",
            object(&[
                required("input", NUMBER),
                required("output", NUMBER),
                field("cache_read", NUMBER),
                field("cache_write", NUMBER),
                field("context_over_200k", TIER),
            ]),
        ),
        field(
            "limit",
            object(&[
                field("context", NUMBER),
                field("input", NUMBER),
                field("output", NUMBER),
            ]),
        ),
        field(
            "modalities",
            object(&[field("input", MEDIA), field("output", MEDIA)]),
        ),
        field("experimental", Switch),
        field(
            "provider",
            object(&[field("npm", Text), field("api", Text)]),
        ),
        field("status", Word(&["alpha", "beta", "deprecated", "active"])),
        field("options", OBJECT),
        field("headers", PAIRS),
        field("variants", Map(&object(&[field("disabled", Switch)]))),
    ]);
    const OLD: Shape = object(&[
        field("api", Text),
        field("name", Text),
        field("env", STRINGS),
        field("id", Text),
        field("npm", Text),
        field("whitelist", STRINGS),
        field("blacklist", STRINGS),
        field("models", Map(&OLD_MODEL)),
        field(
            "options",
            object(&[
                field("headers", PAIRS),
                field("body", OBJECT),
                field("apiKey", Text),
                field("baseURL", Text),
                field("enterpriseUrl", Text),
                field("setCacheKey", Switch),
                field("chunkTimeout", PositiveWhole),
            ]),
        ),
    ]);
    fits(v, &OLD, &mut vec![])
        && ["timeout", "headerTimeout"].iter().all(|key| {
            v.get("options")
                .and_then(|s| s.get(key))
                .is_none_or(|v| fits(v, &PositiveWhole, &mut vec![]) || is_false(v))
        })
}
