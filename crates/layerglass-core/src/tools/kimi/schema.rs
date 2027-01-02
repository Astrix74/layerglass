//! The field table for `config.toml`. Kimi validates each section separately. A single error
//! invalidates the entire section and leaves other sections unaffected. Field definitions come from
//! each section's `configSection.ts` in the source. For the full list, see
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/config/allSections.ts>.
use super::checks;
use crate::format::shape::{Field, Others, Shape, field, fits, required};
use crate::model::declaration::Category;
use serde_json::Value;

/// A text field with no constraints on its contents.
const TEXT: Shape = Shape::Text;
pub(super) const TEXTS: Shape = Shape::List(&Shape::Text, 0);
/// A list of nonempty strings.
pub(super) const FILLED_TEXTS: Shape = Shape::List(&Shape::Filled, 0);
/// A map from names to strings for request headers and environment variables.
const PAIRS: Shape = Shape::Map(&Shape::Text);
const SWITCHES: Shape = Shape::Map(&Shape::Switch);
/// A positive integer within JavaScript's safe integer range.
const AT_LEAST_ONE: Shape = Shape::PositiveWhole;
/// The MCP timeout in milliseconds, capped at the maximum signed 32-bit integer.
pub(super) const TIMEOUT: Shape = Shape::Whole(1, i32::MAX as i64);

/// An object with a partial field list. Ignores all other fields.
pub(super) const fn object(fields: &'static [Field]) -> Shape {
    Shape::Object(fields, Others::Ignored)
}

const OAUTH: Shape = object(&[
    required("storage", Shape::Word(&["file", "keyring"])),
    required("key", Shape::Filled),
    field("oauth_host", Shape::Filled),
]);

const PROVIDER: Shape = object(&[
    field("display_name", TEXT),
    field(
        "model_source",
        Shape::Word(&["static", "discover", "oauth-catalog"]),
    ),
    field("base_url", TEXT),
    field("search_url", TEXT),
    field("feedback_url", TEXT),
    field("custom_headers", PAIRS),
    field("default_model", TEXT),
    field("type", TEXT),
    field("api_key", TEXT),
    field("api_key_env", TEXT),
    field("oauth", OAUTH),
    field("env", PAIRS),
    field("registry", TEXT),
]);

const REGISTRY: Shape = object(&[
    required("url", Shape::Filled),
    field("api_key", TEXT),
    field("api_key_env", TEXT),
    field("exclude", TEXTS),
]);

/// Model capability fields, also allowed in `overrides`.
const ABILITIES: [Field; 10] = [
    field("max_context_size", AT_LEAST_ONE),
    field("max_input_size", AT_LEAST_ONE),
    field("max_output_size", AT_LEAST_ONE),
    field("capabilities", TEXTS),
    field("display_name", TEXT),
    field("reasoning_key", TEXT),
    field("adaptive_thinking", Shape::Switch),
    field("support_efforts", TEXTS),
    field("default_effort", TEXT),
    field("off_effort", TEXT),
];

/// A model alias. Preserves unlisted fields unchanged.
const MODEL: Shape = object(&[
    field("provider_id", TEXT),
    field("base_url", TEXT),
    field("api_key", TEXT),
    field("oauth", OAUTH),
    field(
        "protocol",
        Shape::Word(&["anthropic", "openai", "openai_responses", "google-genai"]),
    ),
    field("name", TEXT),
    field("aliases", TEXTS),
    field("provider", TEXT),
    field("model", TEXT),
    ABILITIES[0],
    ABILITIES[1],
    ABILITIES[2],
    ABILITIES[3],
    ABILITIES[4],
    ABILITIES[5],
    ABILITIES[6],
    ABILITIES[7],
    ABILITIES[8],
    ABILITIES[9],
    field("beta_api", Shape::Switch),
    field(
        "upgrade",
        object(&[
            required("model", Shape::Filled),
            required("migration_markdown", TEXT),
            field("retirement_at", TEXT),
        ]),
    ),
    field("overrides", object(&ABILITIES)),
]);

/// Background tasks, formerly called `background`.
const TASK: Shape = object(&[
    field("keep_alive_on_exit", Shape::Switch),
    field("bash_auto_background_on_timeout", Shape::Switch),
    field("bash_task_timeout_s", Shape::Count),
    field("kill_grace_period_ms", Shape::Count),
    field("print_wait_ceiling_s", AT_LEAST_ONE),
    field(
        "print_background_mode",
        Shape::Word(&["exit", "drain", "steer"]),
    ),
    field("print_max_turns", AT_LEAST_ONE),
]);

/// Web search and fetch services.
const SERVICE: Shape = object(&[
    field("base_url", TEXT),
    field("api_key", TEXT),
    field("oauth", OAUTH),
    field("custom_headers", PAIRS),
]);

/// A permission rule in `rules` that must explicitly allow, deny or ask.
const RULE: Shape = object(&[
    required("decision", Shape::Word(&["allow", "deny", "ask"])),
    field("scope", SCOPE),
    field("pattern", TEXT),
    field("tool", TEXT),
    field("match", TEXT),
    field("reason", TEXT),
]);

/// A rule in `allow`, `deny` or `ask`. The key supplies the decision.
const SHORT_RULE: Shape = object(&[
    field("scope", SCOPE),
    field("pattern", TEXT),
    field("tool", TEXT),
    field("match", TEXT),
    field("reason", TEXT),
]);

const SCOPE: Shape = Shape::Word(&["turn-override", "session-runtime", "project", "user"]);
const RULES: Shape = Shape::OneOf(&[Shape::List(&RULE, 0), RULE]);
const SHORT_RULES: Shape = Shape::OneOf(&[Shape::List(&SHORT_RULE, 0), SHORT_RULE]);

/// Remote and container environments. The form that specifies a command directly has no `type`.
/// Field names here use camelCase. Names with underscores count as extra fields.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/remote/declaration/remoteEnvironmentDeclaration.ts>
const ENVIRONMENT: Shape = Shape::OneOf(&[
    Shape::Object(
        &[
            required("type", Shape::Word(&["ssh"])),
            required("host", Shape::Filled),
            field("remoteBin", Shape::Filled),
            field("defaultCwd", Shape::Filled),
        ],
        Others::Refused,
    ),
    Shape::Object(
        &[
            required("type", Shape::Word(&["docker"])),
            required("container", Shape::Filled),
            field("context", Shape::Filled),
            field("remoteBin", Shape::Filled),
            field("defaultCwd", Shape::Filled),
        ],
        Others::Refused,
    ),
    Shape::Object(
        &[
            required("command", Shape::Filled),
            field("args", TEXTS),
            field("env", PAIRS),
            field("remoteBin", Shape::Filled),
            field("defaultCwd", Shape::Filled),
        ],
        Others::Refused,
    ),
]);

const HOST: Shape = Shape::Object(
    &[
        required("host", Shape::Filled),
        field("name", Shape::Filled),
        field("enabled", Shape::Switch),
        field("identity_file", Shape::Filled),
        field("remote_bin", Shape::Filled),
    ],
    Others::Refused,
);

/// A hook. Extra fields also count as errors.
pub(super) const HOOK: Shape = Shape::Object(
    &[
        required("event", Shape::Word(EVENTS)),
        field("matcher", TEXT),
        required("command", Shape::Filled),
        field("timeout", Shape::Whole(1, 600)),
    ],
    Others::Refused,
);

/// Events that hooks can listen for.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/externalHooks/hookConfig.ts>
pub(super) const EVENTS: &[&str] = &[
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "PermissionResult",
    "UserPromptSubmit",
    "UserPromptQueued",
    "TurnStarted",
    "Stop",
    "StopFailure",
    "Interrupt",
    "SessionStart",
    "SessionEnd",
    "SessionHeartbeat",
    "SubagentStart",
    "SubagentStop",
    "TaskStarted",
    "PreCompact",
    "PostCompact",
    "Notification",
];

/// The entire `config.toml`, with one section per field.
pub(super) const CONFIG: Shape = object(SECTIONS);

const SECTIONS: &[Field] = &[
    field("default_model", TEXT),
    field("default_provider", TEXT),
    field("default_thinking", Shape::Any),
    field(
        "model_overrides",
        object(&[
            field("temperature", Shape::Any),
            field("top_p", Shape::Any),
            field("max_completion_tokens", Shape::Any),
            field("thinking_keep", Shape::Any),
            field("stream", Shape::Any),
        ]),
    ),
    field(
        "default_permission_mode",
        Shape::Word(&["manual", "auto", "yolo"]),
    ),
    field("default_plan_mode", Shape::Switch),
    field("merge_all_available_skills", Shape::Switch),
    field("builtin_product_skills", Shape::Switch),
    field("cloud_instructions", Shape::Switch),
    field("telemetry", Shape::Switch),
    field("auto_session_title", Shape::Switch),
    field("disable_feedback_survey", Shape::Switch),
    field("extra_skill_dirs", TEXTS),
    field("extra_agent_dirs", TEXTS),
    field(
        "update_channel",
        Shape::Word(&["latest", "canary", "stable"]),
    ),
    field("providers", Shape::Map(&PROVIDER)),
    field("provider_registries", Shape::Map(&REGISTRY)),
    field("models", Shape::Map(&MODEL)),
    field(
        "thinking",
        object(&[
            field("enabled", Shape::Switch),
            field("effort", TEXT),
            field("forced_effort", TEXT),
            field("keep", TEXT),
        ]),
    ),
    field(
        "model_catalog",
        object(&[
            field("refresh_interval_ms", Shape::Count),
            field("refresh_on_start", Shape::Switch),
        ]),
    ),
    field(
        "loop_control",
        object(&[
            field("max_retries_per_step", Shape::Any),
            field("max_steps_per_run", Shape::Any),
            field("max_steps_per_turn", Shape::Count),
            field("max_attempts_per_step", Shape::Count),
            field("max_ralph_iterations", Shape::Whole(-1, i64::MAX)),
            field("reserved_context_size", Shape::Count),
            field("compaction_trigger_ratio", Shape::Between(0.5, 0.99)),
            field("compaction_max_attempts", AT_LEAST_ONE),
        ]),
    ),
    field(
        "auto_review",
        object(&[
            field("model", Shape::Filled),
            field("effort", Shape::Filled),
            field("timeout_ms", Shape::Whole(1000, 120_000)),
        ]),
    ),
    field("task", TASK),
    field("background", TASK),
    field(
        "tools",
        object(&[field("enabled", TEXTS), field("disabled", TEXTS)]),
    ),
    field(
        "skills",
        object(&[field(
            "config",
            Shape::List(
                &object(&[
                    field("name", Shape::Filled),
                    field("path", Shape::Filled),
                    required("enabled", Shape::Switch),
                ]),
                0,
            ),
        )]),
    ),
    field(
        "image",
        object(&[
            field("max_edge_px", AT_LEAST_ONE),
            field("read_byte_budget", AT_LEAST_ONE),
        ]),
    ),
    field(
        "workspace",
        object(&[field("require_trust", Shape::Switch)]),
    ),
    field(
        "services",
        object(&[
            field("moonshot_search", SERVICE),
            field("moonshot_fetch", SERVICE),
        ]),
    ),
    field(
        "permission",
        object(&[
            field("rules", RULES),
            field("deny", SHORT_RULES),
            field("allow", SHORT_RULES),
            field("ask", SHORT_RULES),
            field("dangerous_command_guard", Shape::Switch),
        ]),
    ),
    field(
        "environments",
        Shape::Object(&[field("default", TEXT)], Others::Shaped(&ENVIRONMENT)),
    ),
    field(
        "identity",
        object(&[field("name", TEXT), field("slug", TEXT)]),
    ),
    field(
        "mcp",
        object(&[
            field("startup_timeout_ms", TIMEOUT),
            field("startup_wait_ms", Shape::Count),
            field("tool_timeout_ms", TIMEOUT),
            field("max_stdio_message_bytes", AT_LEAST_ONE),
            field("default_deferred", Shape::Switch),
            field("reconnect_initial_delay_ms", TIMEOUT),
            field("reconnect_max_delay_ms", TIMEOUT),
        ]),
    ),
    field(
        "experimental",
        Shape::Object(
            &[field("cli", SWITCHES), field("desktop", SWITCHES)],
            // The legacy format places switches directly in this section.
            Others::Shaped(&Shape::Switch),
        ),
    ),
    // Kimi doesn't validate the contents of this section.
    field(
        "cron",
        object(&[
            field("debug", Shape::Any),
            field("no_jitter", Shape::Any),
            field("no_stale", Shape::Any),
            field("disabled", Shape::Any),
            field("manual_tick", Shape::Any),
            field("clock", Shape::Any),
            field("poll_interval_ms", Shape::Any),
        ]),
    ),
    field(
        "read",
        object(&[
            field("default_max_chars", AT_LEAST_ONE),
            field("max_chars", AT_LEAST_ONE),
        ]),
    ),
    field(
        "database",
        object(&[
            field("base", Shape::Switch),
            field("global_search", Shape::Any),
            field("search_sync_session_cap", Shape::Any),
            field("search_sync_debounce_ms", Shape::Any),
        ]),
    ),
    field("watch", object(&[field("enabled", Shape::Switch)])),
    field("swarm", object(&[field("timeout_ms", Shape::Count)])),
    field("subagent", object(&[field("timeout_ms", Shape::Count)])),
    field(
        "secondary_model",
        object(&[
            field(
                "models",
                Shape::Map(&Shape::OneOf(&[
                    Shape::Text,
                    object(&[field("description", TEXT), field("effort", TEXT)]),
                ])),
            ),
            field("follow_main", Shape::Switch),
            field("providers", FILLED_TEXTS),
            field("rule", TEXT),
        ]),
    ),
    field(
        "token_counting",
        object(&[required(
            "strategy",
            Shape::Word(&["measured+estimated", "measured", "estimated"]),
        )]),
    ),
    field("hosts", Shape::Map(&HOST)),
    field("hooks", Shape::List(&HOOK, 0)),
];

/// Deprecated fields. Kimi suggests renaming them and ignores their values.
const RETIRED: &[&str] = &[
    "loop_control.max_retries_per_step",
    "loop_control.max_steps_per_run",
    "loop_control.max_ralph_iterations",
    "default_thinking",
    "thinking.mode",
    "workspace.additional_dir",
    "database.global_search",
    "database.search",
    "database.search_sync_session_cap",
    "database.search_sync_debounce_ms",
    "experimental.desktop.tui_dom",
];

/// Whether a field is deprecated.
pub(super) fn retired(name: &str) -> bool {
    RETIRED.contains(&name)
}

/// The category for a section. Sections without a dedicated category fall under settings.
pub(super) fn category(section: &str) -> Category {
    match section {
        "providers" | "provider_registries" | "default_provider" => Category::Providers,
        "model_overrides" | "models" | "default_model" | "secondary_model" | "model_catalog" => {
            Category::Models
        }
        "permission" | "default_permission_mode" => Category::Permissions,
        "hooks" => Category::Hooks,
        "extra_skill_dirs" => Category::Skills,
        "extra_agent_dirs" => Category::Agents,
        _ => Category::Settings,
    }
}

/// Checks a section's contents and returns the error path starting with the section name if
/// validation fails. Skips unknown sections.
pub(super) fn mismatch(section: &str, value: &Value) -> Option<Vec<String>> {
    let field = SECTIONS.iter().find(|field| field.name == section)?;
    let mut path = vec![section.to_owned()];
    if !fits(value, &field.shape, &mut path) {
        return Some(path);
    }
    let extra = match section {
        "permission" => checks::rules(value),
        "skills" => checks::switches(value),
        "environments" => checks::environments(value),
        "hosts" => checks::hosts(value),
        _ => None,
    }?;
    path.extend(extra);
    Some(path)
}
