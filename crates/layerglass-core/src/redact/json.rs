//! Finds secrets using the JSON structure. TOML uses the same tree. Looks for strings at any depth
//! below sensitive keys, credentials in server connection URLs, and values following sensitive
//! flags in command argument lists. Line-based matching misses cases such as API key fragments
//! stored in a list in `~/.claude.json`. When a file parses successfully, `secrets` in `mod.rs`
//! calls `in_json`.

use std::ops::Range;

use super::harmless::{
    SecretKey, credential_url, plainly_not_a_secret_argument, plainly_not_secret,
};
use super::patterns::SECRET_NAME;
use crate::format::json::{Json, Node};

/// Finds secrets in a JSON tree and appends their ranges to `out`. `under` tracks the parent
/// field's sensitivity rules and whether the current object declares a connection under a sensitive
/// name. See [`static_header`] for headers, [`connection_value`] for variables and URLs, and
/// [`flagged_arguments`] for values after sensitive flags.
pub(super) fn in_json(node: &Node, under: Option<(SecretKey, bool)>, out: &mut Vec<Range<usize>>) {
    match &node.value {
        Json::String(value)
            if (under.is_some_and(|(key, _)| !key.harmless(value)) || credential_url(value))
                && !node.string_range().is_empty() =>
        {
            out.push(node.string_range());
        }
        Json::Number(value) => {
            // Unicode escapes can hide key names from patterns applied to the source. Use the
            // decoded key to identify counts and credentials.
            if let Some((key, _)) = under
                && !key.harmless(value)
            {
                out.push(node.start..node.end);
            }
        }
        Json::Array(items) => {
            for item in items {
                in_json(item, under.map(|(key, _)| (key.child(""), false)), out);
            }
        }
        Json::Object(members) => {
            // Objects that connect elsewhere include MCP servers, HTTP hooks, model providers, and
            // telemetry exporters. Their headers and variables may contain credentials regardless
            // of name. The official example at https://code.claude.com/docs/en/managed-mcp uses
            // `X-Records-Key`. Values following sensitive flags may also contain credentials.
            let connects = connects_itself(node);
            for m in members {
                if let (Some((key, _)), Some(value)) = (under, m.value.as_str())
                    && key.is_method(&m.name, value)
                {
                    continue;
                }
                let inherited = under.and_then(|(key, connection)| {
                    (!(connection && connection_field(&m.name)))
                        .then(|| (key.child(&m.name), false))
                });
                let secret = inherited.or_else(|| {
                    SECRET_NAME
                        .is_match(&m.name)
                        .then(|| (SecretKey::new(&m.name), connects_itself(&m.value)))
                });
                // Keep masking values under sensitive fields according to the rules for the entire
                // field. Elsewhere, identify arguments in connection fields and explicit command
                // arrays.
                match (secret.is_none(), m.name.as_str(), &m.value.value) {
                    // A layered file can supply only headers, so don't require a URL at the same
                    // level. A bare variable reference has no static value.
                    (_, "headers" | "http_headers", Json::Object(values)) => {
                        for header in values {
                            static_header(&header.value, out);
                        }
                    }
                    (true, "env" | "environment", Json::Object(values)) if connects => {
                        for value in values {
                            connection_value(&value.value, out);
                        }
                        in_json(&m.value, None, out);
                    }
                    // `serverCommand` in an allow or deny list, Codex `notify`, launchd
                    // `ProgramArguments`, and the array form of `command` all store complete
                    // commands.
                    (
                        true,
                        "serverCommand" | "notify" | "command" | "ProgramArguments",
                        Json::Array(args),
                    ) => {
                        flagged_arguments(args.first(), args, out);
                        in_json(&m.value, None, out);
                    }
                    // Apply the same sensitive argument checks to argument lists in connection
                    // objects.
                    (true, "args", Json::Array(args)) if connects => {
                        let program = members.iter().find(|m| m.name == "command");
                        flagged_arguments(program.map(|m| &m.value), args, out);
                        in_json(&m.value, None, out);
                    }
                    // URLs can also contain secrets.
                    (true, "url" | "base_url" | "endpoint", Json::String(_)) if connects => {
                        connection_value(&m.value, out);
                    }
                    // Search one level deeper for everything else.
                    _ => in_json(&m.value, secret, out),
                }
            }
        }
        // Booleans and `null` represent switches or empty values.
        _ => {}
    }
}

/// Keeps nested header values out of the displayed source and index even when the format is
/// invalid.
fn static_header(node: &Node, out: &mut Vec<Range<usize>>) {
    use super::harmless::{is_only_a_reference, without_references};
    match &node.value {
        Json::String(s) if !s.is_empty() && !is_only_a_reference(s, &without_references(s)) => {
            out.push(node.string_range())
        }
        Json::Number(_) => out.push(node.start..node.end),
        Json::Array(items) => items.iter().for_each(|v| static_header(v, out)),
        Json::Object(items) => items.iter().for_each(|v| static_header(&v.value, out)),
        _ => {}
    }
}

/// When a server name looks like a secret, only explicit connection parameters can use their own
/// display rules.
fn connection_field(name: &str) -> bool {
    matches!(
        name,
        "command"
            | "args"
            | "url"
            | "base_url"
            | "endpoint"
            | "type"
            | "transport"
            | "cwd"
            | "enabled"
            | "disabled"
            | "timeout"
            | "timeout_ms"
            | "startup_timeout_sec"
            | "tool_timeout_sec"
            | "env"
            | "environment"
            | "headers"
            | "http_headers"
    )
}

/// Checks whether the object itself connects elsewhere by looking for a `command`, `url`,
/// `base_url`, or `endpoint` member.
pub(super) fn connects_itself(node: &Node) -> bool {
    node.members().is_some_and(|members| {
        members
            .iter()
            .any(|m| matches!(m.name.as_str(), "command" | "url" | "base_url" | "endpoint"))
    })
}

/// Masks the text between the quotes of a connection URL or environment variable value unless it
/// clearly isn't a secret.
pub(super) fn connection_value(node: &Node, out: &mut Vec<Range<usize>>) {
    if let Some(value) = node.as_str()
        && !plainly_not_secret(value)
        && !node.string_range().is_empty()
    {
        out.push(node.string_range());
    }
}

/// Finds values following sensitive arguments such as `--api-key`. Examines each adjacent pair. If
/// the first argument's name looks sensitive after stripping leading `-` characters, the next
/// argument may be a secret. `program` is the program being run.
fn flagged_arguments(program: Option<&Node>, args: &[Node], out: &mut Vec<Range<usize>>) {
    // A stdio proxy can put a signed URL in any argument, either on its own or in the form
    // --url=address.
    for arg in args {
        if let Some(value) = arg.as_str() {
            let address = value
                .strip_prefix('-')
                .and_then(|flag| flag.split_once('='))
                .map_or(value, |(_, address)| address);
            if address.contains("://") && !plainly_not_secret(address) {
                out.push(arg.string_range());
            }
        }
    }
    // For commands such as `docker run`, `--user` identifies a user and group. When curl runs
    // inside a container, its `-u` still supplies a username and password.
    let container = program.and_then(Node::as_str).is_some_and(runs_containers)
        && !args
            .iter()
            .any(|arg| arg.as_str().is_some_and(|arg| arg.contains("curl")));
    // `windows(2)` yields each adjacent pair in turn.
    for pair in args.windows(2) {
        let written = pair[0].as_str().unwrap_or("");
        let flag = written.trim_start_matches('-');
        if let Some(value) = pair[1].as_str()
            && (SECRET_NAME.is_match(flag) && !plainly_not_a_secret_argument(flag, value)
                || matches!(written, "-u" | "-U" | "--user" | "--proxy-user")
                    && account_password(value, container))
            && !pair[1].string_range().is_empty()
        {
            out.push(pair[1].string_range());
        }
    }
}

/// Recognizes a program that starts containers, with or without a path.
fn runs_containers(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    matches!(
        name.trim_end_matches(".exe"),
        "docker" | "podman" | "nerdctl" | "container"
    )
}

/// Checks for `account:password` in an argument. Excludes numeric user and group IDs such as
/// `1000:1000` and, when starting containers, user and group pairs such as `node:node` and
/// `node:1000`.
fn account_password(value: &str, container: bool) -> bool {
    let number = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    let Some((name, password)) = value.split_once(':') else {
        return false;
    };
    // Two numeric IDs denote a user and group. For containers, a named user can also have a numeric
    // group. Otherwise a number after a username counts as a password.
    let plain = if number(password) {
        password.is_empty() || number(name)
    } else {
        plainly_not_secret(password) || password.starts_with("//")
    };
    let group = container && (name == password || number(password));
    !(plain || group)
}
