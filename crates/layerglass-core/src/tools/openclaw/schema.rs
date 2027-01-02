//! Field table for OpenClaw configuration files. OpenClaw strictly validates the entire merged
//! configuration. Even one unknown key or invalid value prevents the Gateway from starting, so
//! Layerglass performs the same check before explaining the contents. Conditions the table can't
//! express live in `checks`.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
/// Tool permissions for individual agents.
mod agent_tools;
/// Agent roster, defaults, and channel bindings.
mod agents;
/// Gateway authentication and roles.
mod authentication;
/// Automated tasks and hooks.
mod automation;
/// Bindings between channels and agents.
mod bindings;
/// Browser and interface preferences.
mod browser;
/// Compatibility options for model APIs.
mod compatibility;
/// Agent context settings.
mod context;
/// Default agent settings.
mod defaults;
/// Environment variables, credentials, and authentication.
mod environment;
/// MCP, skills, and plugins.
mod extensions;
/// Gateway authentication, access, and network settings.
mod gateway;
/// Version history, setup wizard, updates, and runtime logs.
mod history;
/// Rules for how tools handle media and links.
mod media;
/// Memory retrieval and citations.
mod memory;
/// Shared fields for message routing, commands, broadcasts, and channels.
mod messages;
/// Agent and global tool policies.
mod policies;
/// Nodes, service discovery, proxies, and remote execution.
mod remote;
/// Request options for model and media services.
mod requests;
/// Agent sandboxes.
mod sandbox;
/// Approvals, installation policies, and auditing.
mod security;
/// Connections, parameters, and pricing for providers and models.
mod services;
/// Session grouping, reset, and retention rules.
mod sessions;
/// Text to speech, voice conversations, and transcription.
mod speech;
/// Storage paths, databases, and desktop hosts.
mod storage;
/// Tool options shared by agent and global policies.
mod tool_access;
/// Gateway network connections and remote nodes.
mod transport;

use crate::format::shape::{self, ExtentAt, Field, Mismatch, Others, Shape, field, required};
use serde_json::Value;

const TEXTS: Shape = Shape::List(&Shape::Text, 0);
const TEXT_MAP: Shape = Shape::Map(&Shape::Text);
/// An object whose contents depend on the plugin or model.
const FREE: Shape = Shape::Map(&Shape::Any);
const TOGGLE: Shape = Shape::Object(&[field("enabled", Shape::Switch)], Others::Refused);

/// Secrets can be literal values or references to environment variables, files, commands, or secret
/// stores.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.secret-input.ts>
const SECRET: Shape = Shape::OneOf(&[
    Shape::Text,
    Shape::Object(
        &[
            required("source", Shape::Word(&["env", "file", "exec", "store"])),
            required("provider", Shape::Filled),
            required("id", Shape::Filled),
        ],
        Others::Refused,
    ),
]);

const ROOT: Shape = Shape::Object(SECTIONS, Others::Refused);

const SECTIONS: &[Field] = &[
    field("$schema", Shape::Text),
    field("meta", history::META),
    field("env", environment::ENV),
    field("wizard", history::WIZARD),
    field("diagnostics", history::DIAGNOSTICS),
    field("logging", history::LOGGING),
    field("update", history::UPDATE),
    field("telemetry", history::TELEMETRY),
    field("browser", browser::BROWSER),
    field("ui", browser::UI),
    field("secrets", environment::SECRETS),
    field("auth", environment::AUTH),
    field("accessGroups", environment::ACCESS_GROUPS),
    field("acp", remote::ACP),
    field("models", services::MODELS),
    field("nodeHost", remote::NODE_HOST),
    field("agents", agents::AGENTS),
    field("worktreeRoot", Shape::Filled),
    field("repositoryBranchPrefix", Shape::Text),
    field("worktreeAcceleration", Shape::Switch),
    field("worktreeMaxCount", Shape::PositiveWhole),
    field("tools", policies::TOOLS),
    field("security", security::SECURITY),
    field("bindings", bindings::BINDINGS),
    field("broadcast", messages::BROADCAST),
    field("attachments", messages::ATTACHMENTS),
    field("messages", messages::MESSAGES),
    field("tts", speech::TTS),
    field("commands", messages::COMMANDS),
    field("approvals", security::APPROVALS),
    field("session", sessions::SESSION),
    field("cron", automation::CRON),
    field("transcripts", speech::TRANSCRIPTS),
    field("hooks", automation::HOOKS),
    field("channels", messages::CHANNELS),
    field("discovery", remote::DISCOVERY),
    field("talk", speech::TALK),
    field("gateway", gateway::GATEWAY),
    field("cloudWorkers", remote::CLOUD_WORKERS),
    field("database", storage::DATABASE),
    field("storage", storage::STORAGE),
    field("desktop", storage::DESKTOP),
    field("memory", memory::MEMORY),
    field("mcp", extensions::MCP),
    field("skills", extensions::SKILLS),
    field("plugins", extensions::PLUGINS),
    field("surfaces", browser::SURFACES),
    field("proxy", remote::PROXY),
];

/// Finds locations that don't match the field table. `extent` indicates how completely each
/// location was read. Environment variables remain strings after expansion. Before expansion, only
/// fields that reject all strings can be flagged for a type mismatch.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/env-substitution.ts#L103-L147>
pub(super) fn mismatches(data: &Value, extent: ExtentAt<'_>) -> Vec<Mismatch> {
    let mut found = shape::lasting_mismatches(data, &ROOT, crate::sources::ENTRY_LIMIT, extent);
    found.retain(|mismatch| {
        use crate::model::Expected;
        if mismatch.unknown || !at(data, &mismatch.path).is_some_and(|text| text.contains("${")) {
            return true;
        }
        // Legacy database settings and plugin migrations rewrite the input first. Generic types
        // alone can't determine whether extension-specific fields are valid either.
        // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/io.read-helpers.ts#L285-L290>
        if matches!(
            mismatch.path.first().map(String::as_str),
            Some("database" | "channels")
        ) || mismatch
            .path
            .starts_with(&["plugins".into(), "entries".into()])
            && mismatch.path.get(3).is_some_and(|s| s == "config")
        {
            return false;
        }
        let expected = shape::expected(&ROOT, &mismatch.path, &Value::Null);
        !expected.is_empty()
            && expected.iter().all(|kind| {
                matches!(
                    kind,
                    Expected::Switch
                        | Expected::Number
                        | Expected::Positive
                        | Expected::Between { .. }
                        | Expected::Whole { .. }
                        | Expected::List
                        | Expected::Table
                )
            })
    });
    found
}

/// Follows keys and indices to retrieve a string.
fn at<'a>(data: &'a Value, path: &[String]) -> Option<&'a str> {
    path.iter()
        .try_fold(data, |value, key| match value {
            Value::Array(list) => list.get(key.parse::<usize>().ok()?),
            _ => value.get(key),
        })?
        .as_str()
}
