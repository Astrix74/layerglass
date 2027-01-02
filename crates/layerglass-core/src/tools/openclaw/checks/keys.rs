//! User-defined object keys also have length limits. Diagnostic locations keep list indices and
//! keys separate.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts>
use super::{Path, at, members};
use serde_json::Value;

/// Checks tables that disallow empty keys and validates Gateway role names. Machine name rules
/// cover dynamic SSH node names.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.gateway.ts>
pub(super) fn check(data: &Value, found: &mut Vec<Path>) {
    if data
        .pointer("/gateway/roles/definitions")
        .and_then(Value::as_object)
        .is_some_and(|roles| roles.is_empty())
    {
        found.push(at(&["gateway", "roles", "definitions"]));
    }
    for pointer in [
        "/accessGroups",
        "/cloudWorkers/profiles",
        "/cloudWorkers/projectProfiles",
        "/cron/creators",
        "/gateway/auth/identityScopes",
        "/gateway/roles/definitions",
        "/tools/gatewayPolicy/actions",
    ] {
        for (name, value) in members(data, pointer) {
            let trimmed = name.trim();
            let bad = match pointer {
                "/accessGroups" | "/gateway/auth/identityScopes" => name.is_empty(),
                "/cloudWorkers/profiles" => name.is_empty() || trimmed != name,
                "/gateway/roles/definitions" => {
                    !(1..=128).contains(&trimmed.encode_utf16().count())
                }
                _ => trimmed.is_empty(),
            };
            if bad {
                let mut path: Path = pointer[1..].split('/').map(str::to_owned).collect();
                path.push(name.clone());
                found.push(path);
            }
            if pointer == "/accessGroups" && value.pointer("/members/").is_some() {
                found.push(at(&["accessGroups", name, "members", ""]));
            }
        }
    }
    // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.model-compat.ts#L73-L78>
    for (provider, section) in members(data, "/models/providers") {
        let Some(models) = section.get("models").and_then(Value::as_array) else {
            continue;
        };
        for (n, model) in models.iter().enumerate() {
            for field in ["reasoningEffortMap", "thinkingLevelLabels"] {
                for (key, _) in members(&model["compat"][field], "") {
                    if key.is_empty() {
                        found.push(at(&[
                            "models",
                            "providers",
                            provider,
                            "models",
                            &n.to_string(),
                            "compat",
                            field,
                            key,
                        ]));
                    }
                }
            }
        }
    }
}
