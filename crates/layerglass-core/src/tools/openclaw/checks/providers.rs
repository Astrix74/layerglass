//! Distinguishes partial settings for built-in model providers from full settings for custom
//! providers.
use super::{Path, at, members};
use serde_json::Value;

/// Providers bundled with OpenClaw. Their settings can omit the address and models.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/model-provider-overlay-ids.ts>
const BUILT_IN_PROVIDERS: &[&str] = &[
    "acp-antigravity",
    "amazon-bedrock",
    "amazon-bedrock-mantle",
    "anthropic",
    "anthropic-vertex",
    "arcee",
    "azure-openai-responses",
    "byteplus",
    "byteplus-plan",
    "cerebras",
    "chutes",
    "claude-cli",
    "clawrouter",
    "cloudflare-ai-gateway",
    "codex",
    "comfy",
    "copilot-proxy",
    "dashscope",
    "deepinfra",
    "deepseek",
    "fal",
    "fireworks",
    "github-copilot",
    "gmi",
    "gmi-cloud",
    "gmicloud",
    "google",
    "google-antigravity",
    "google-gemini-cli",
    "google-vertex",
    "groq",
    "huggingface",
    "kie",
    "kilocode",
    "kimi",
    "kimi-coding",
    "litellm",
    "lmstudio",
    "meta",
    "microsoft-foundry",
    "minimax",
    "minimax-portal",
    "mistral",
    "modelstudio",
    "moonshot",
    "moonshot-ai",
    "moonshotai",
    "novita",
    "novita-ai",
    "novitaai",
    "nvidia",
    "ollama",
    "ollama-cloud",
    "openai",
    "opencode",
    "opencode-go",
    "openrouter",
    "qianfan",
    "qwen",
    "qwen-token-plan",
    "qwencloud",
    "requesty",
    "runway",
    "sglang",
    "stepfun",
    "stepfun-plan",
    "synthetic",
    "tencent-tokenhub",
    "tencent-tokenplan",
    "together",
    "venice",
    "vercel-ai-gateway",
    "vllm",
    "volcengine",
    "volcengine-plan",
    "vydra",
    "x-ai",
    "xai",
    "xiaomi",
    "xiaomi-token-plan",
    "z-ai",
    "z.ai",
    "zai",
];

/// Custom providers require an address and a list of models.
pub(super) fn check(data: &Value, found: &mut Vec<Path>) {
    for (id, provider) in members(data, "/models/providers") {
        if BUILT_IN_PROVIDERS.contains(&id.trim().to_lowercase().as_str()) {
            continue;
        }
        let address = provider.get("baseUrl").and_then(Value::as_str);
        if address.is_none_or(str::is_empty) || !provider.get("models").is_some_and(Value::is_array)
        {
            found.push(at(&["models", "providers", id]));
        }
    }
}
