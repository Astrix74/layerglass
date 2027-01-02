//! Field table for model API compatibility options.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.core.ts>
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.model-compat.ts>
use super::TEXTS;
use crate::format::shape::{Others, Shape, field};

/// Fields and values for `models.providers.models.compat.openRouterRouting.max_price`.
const MODEL_COMPAT_OPEN_ROUTER_ROUTING_MAX_PRICE: Shape = Shape::Object(
    &[
        field(
            "prompt",
            Shape::OneOf(&[Shape::Between(f64::MIN, f64::MAX), Shape::Text]),
        ),
        field(
            "completion",
            Shape::OneOf(&[Shape::Between(f64::MIN, f64::MAX), Shape::Text]),
        ),
        field(
            "image",
            Shape::OneOf(&[Shape::Between(f64::MIN, f64::MAX), Shape::Text]),
        ),
        field(
            "audio",
            Shape::OneOf(&[Shape::Between(f64::MIN, f64::MAX), Shape::Text]),
        ),
        field(
            "request",
            Shape::OneOf(&[Shape::Between(f64::MIN, f64::MAX), Shape::Text]),
        ),
    ],
    Others::Refused,
);

/// Fields and values for
/// `models.providers.models.compat.openRouterRouting.preferred_min_throughput`.
const PERCENTILES: Shape = Shape::Object(
    &[
        field("p50", Shape::Between(f64::MIN, f64::MAX)),
        field("p75", Shape::Between(f64::MIN, f64::MAX)),
        field("p90", Shape::Between(f64::MIN, f64::MAX)),
        field("p99", Shape::Between(f64::MIN, f64::MAX)),
    ],
    Others::Refused,
);

/// Fields and values for
/// `models.providers.models.compat.openRouterRouting.preferred_min_throughput`.
const ROUTING_PREFERENCE: Shape = Shape::OneOf(&[Shape::Between(f64::MIN, f64::MAX), PERCENTILES]);

/// Fields and values for `models.providers.models.compat.openRouterRouting`.
const MODEL_COMPAT_OPEN_ROUTER_ROUTING: Shape = Shape::Object(
    &[
        field("allow_fallbacks", Shape::Switch),
        field("require_parameters", Shape::Switch),
        field("data_collection", Shape::Word(&["deny", "allow"])),
        field("zdr", Shape::Switch),
        field("enforce_distillable_text", Shape::Switch),
        field("order", TEXTS),
        field("only", TEXTS),
        field("ignore", TEXTS),
        field("quantizations", TEXTS),
        field(
            "sort",
            Shape::OneOf(&[
                Shape::Text,
                Shape::Object(
                    &[
                        field("by", Shape::Text),
                        field("partition", Shape::Nullable(&Shape::Text)),
                    ],
                    Others::Refused,
                ),
            ]),
        ),
        field("max_price", MODEL_COMPAT_OPEN_ROUTER_ROUTING_MAX_PRICE),
        field("preferred_min_throughput", ROUTING_PREFERENCE),
        field("preferred_max_latency", ROUTING_PREFERENCE),
    ],
    Others::Refused,
);

/// Fields and values for `models.providers.models.compat`.
pub(super) const MODEL_COMPAT: Shape = Shape::Object(
    &[
        field("supportsStore", Shape::Switch),
        field("supportsPromptCacheKey", Shape::Switch),
        field("supportsResponsesContinuation", Shape::Switch),
        field("supportsDeveloperRole", Shape::Switch),
        field("supportsReasoningEffort", Shape::Switch),
        field("supportsTemperature", Shape::Switch),
        field("supportsInstructions", Shape::Switch),
        field("cachesInstructions", Shape::Switch),
        field("supportsUsageInStreaming", Shape::Switch),
        field("supportsTools", Shape::Switch),
        field("codeMode", Shape::Word(&["preferred", "capable"])),
        field("supportsStrictMode", Shape::Switch),
        field("supportsJsonSchemaResponseFormat", Shape::Switch),
        field("requiresStringContent", Shape::Switch),
        field("strictMessageKeys", Shape::Switch),
        field(
            "visibleReasoningDetailTypes",
            Shape::List(&Shape::Filled, 0),
        ),
        field("supportedReasoningEfforts", Shape::List(&Shape::Filled, 0)),
        field("reasoningEffortMap", Shape::Map(&Shape::Filled)),
        field("defaultThinkingLevel", Shape::Filled),
        field("thinkingLevels", Shape::List(&Shape::Filled, 0)),
        field("adaptiveThinking", Shape::Switch),
        field("thinkingRequired", Shape::Switch),
        field("thinkingLevelLabels", Shape::Map(&Shape::Filled)),
        field(
            "maxTokensField",
            Shape::Word(&["max_completion_tokens", "max_tokens"]),
        ),
        field("seedField", Shape::Word(&["seed", "random_seed"])),
        field("emitsDsmlToolCalls", Shape::Switch),
        field("requiresTypedUnionBranches", Shape::Switch),
        field("requiresNonEmptyUserOrAssistantMessage", Shape::Switch),
        field(
            "thinkingFormat",
            Shape::Word(&[
                "openai",
                "openrouter",
                "deepseek",
                "together",
                "qwen",
                "qwen-chat-template",
                "zai",
            ]),
        ),
        field("requiresToolResultName", Shape::Switch),
        field("requiresAssistantAfterToolResult", Shape::Switch),
        field("requiresThinkingAsText", Shape::Switch),
        field("requiresReasoningContentOnAssistantMessages", Shape::Switch),
        field("toolSchemaProfile", Shape::Text),
        field(
            "unsupportedToolSchemaKeywords",
            Shape::List(&Shape::Filled, 0),
        ),
        field("toolCallArgumentsEncoding", Shape::Text),
        field("requiresOpenAiAnthropicToolPayload", Shape::Switch),
        field("openRouterRouting", MODEL_COMPAT_OPEN_ROUTER_ROUTING),
        field(
            "vercelGatewayRouting",
            Shape::Object(
                &[field("only", TEXTS), field("order", TEXTS)],
                Others::Refused,
            ),
        ),
        field("zaiToolStream", Shape::Switch),
        field("cacheControlFormat", Shape::Word(&["anthropic"])),
        field("cacheControlSystemOnly", Shape::Switch),
        field("cacheControlSharedSystem", Shape::Switch),
        field("sendSessionAffinityHeaders", Shape::Switch),
        field("sendSessionIdHeader", Shape::Switch),
        field("supportsEagerToolInputStreaming", Shape::Switch),
        field("supportsLongCacheRetention", Shape::Switch),
    ],
    Others::Refused,
);
