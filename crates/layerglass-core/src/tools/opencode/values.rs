//! Fields for named items and strings with specific formats in the main configuration.
//! <https://github.com/anomalyco/opencode/tree/v2.6.7/packages/schema/src/config>
use crate::format::shape::{
    Field, Others,
    Shape::{self, *},
    field, fits, required,
};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// OpenCode ignores undeclared fields when decoding.
pub(super) const fn object(fields: &'static [Field]) -> Shape {
    Object(fields, Others::Ignored)
}

pub(super) const STRINGS: Shape = List(&Text, 0);
pub(super) const PAIRS: Shape = Map(&Text);
pub(super) const OBJECT: Shape = Map(&Any);
pub(super) const PLUGIN: Shape = OneOf(&[
    Text,
    object(&[required("package", Text), field("options", OBJECT)]),
]);
pub(super) const EFFECT: Shape = Word(&["allow", "deny", "ask"]);
pub(super) const PERMISSION: Shape = object(&[
    required("action", Text),
    required("effect", EFFECT),
    required("resource", Text),
]);
pub(super) const POLICY: Shape = object(&[
    required(
        "action",
        Word(&[
            "provider.use",
            "tool.use",
            "experimental.tool.auto",
            "experimental.permission.save",
            "experimental.server.pair",
            "integration.connect",
            "integration.use",
            "mcp.use",
            "skill.use",
            "plugin.use",
            "websearch.use",
        ]),
    ),
    required("resource", Text),
    required("effect", Word(&["allow", "deny"])),
]);
pub(super) const FORMATTER: Shape = object(&[
    field("disabled", Switch),
    field("command", STRINGS),
    field("extensions", STRINGS),
    field("environment", PAIRS),
]);
pub(super) const REFERENCE: Shape = OneOf(&[
    Text,
    object(&[
        required("path", Text),
        field("description", Text),
        field("hidden", Switch),
    ]),
    object(&[
        required("repository", Text),
        field("branch", Text),
        field("description", Text),
        field("hidden", Switch),
    ]),
]);
pub(super) const IDENTITY: Shape = Tagged(
    "type",
    &[
        (
            "command",
            object(&[required("name", Text), required("command", STRINGS)]),
        ),
        (
            "oidc",
            object(&[
                required("name", Text),
                required("issuer", Text),
                required("client_id", Text),
                field("client_secret", Text),
                field("scope", Text),
                field("token", Word(&["access", "id"])),
                field("callback_port", Whole(1, 65535)),
                field("redirect_uri", Text),
            ]),
        ),
    ],
);

/// A legacy permission action can list multiple resource rules. An invalid resource doesn't affect
/// other resources.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/normalize.ts#L585-L610>
pub(super) fn legacy_permission(v: &Value) -> bool {
    let valid = |item: &Value| fits(item, &EFFECT, &mut Vec::new());
    v.as_object().map_or_else(
        || valid(v),
        |rules| rules.is_empty() || rules.values().any(valid),
    )
}

/// Legacy plugins can be specified as a package name or a pair containing a package name and
/// options.
pub(super) fn legacy_plugin(v: &Value) -> bool {
    v.is_string()
        || v.as_array()
            .is_some_and(|a| matches!(a.as_slice(), [Value::String(_), Value::Object(_)]))
}

/// Accepts only the explicit boolean value `false`.
pub(super) fn is_false(v: &Value) -> bool {
    v == false
}

/// A language server can specify just the disable switch. An enabled server requires a command.
pub(super) fn lsp(v: &Value) -> bool {
    const LSP: Shape = object(&[
        required("command", STRINGS),
        field("extensions", STRINGS),
        field("disabled", Switch),
        field("env", PAIRS),
        field("initialization", OBJECT),
    ]);
    v.get("disabled") == Some(&Value::Bool(true)) || fits(v, &LSP, &mut vec![])
}

/// A worktree directory path must remain nonempty after trimming whitespace.
pub(super) fn directory(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}

/// Model shorthand can specify a variant. The model ID itself may contain slashes.
pub(super) fn short_model(v: &Value) -> bool {
    static SHORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[^/#]+/[^#]+(#[^#]+)?$").expect("the model shorthand regex should compile")
    });
    v.as_str().is_some_and(|s| SHORT.is_match(s))
}

/// The new format also accepts an object with separate provider, model, and variant fields.
pub(super) fn model(v: &Value) -> bool {
    let id = |item: &Value| {
        item.as_str()
            .is_some_and(|s| !s.is_empty() && !s.contains('#'))
    };
    short_model(v)
        || v.get("providerID")
            .is_some_and(|p| id(p) && !p.as_str().unwrap_or_default().contains('/'))
            && v.get("model").is_some_and(id)
            && v.get("variant").is_none_or(id)
}

/// The compaction reserve can be a token count or a percentage.
pub(super) fn buffer(v: &Value) -> bool {
    static PERCENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[1-9][0-9]?(\.[0-9]+)?%$")
            .expect("the compaction percentage regex should compile")
    });
    fits(v, &Count, &mut vec![]) || v.as_str().is_some_and(|s| PERCENT.is_match(s))
}

/// A duration with a time unit, such as 30 minutes.
pub(super) fn duration(v: &Value) -> bool {
    static TIME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^-?[0-9]+(\.[0-9]+)? (nanos?|micros?|millis?|seconds?|minutes?|hours?|days?|weeks?)$",
        )
        .expect("the duration regex should compile")
    });
    v.as_str().is_some_and(|s| TIME.is_match(s))
}

/// The warming interval can adjust automatically to the cache lifetime.
pub(super) fn interval(v: &Value) -> bool {
    v == "auto" || duration(v)
}

/// The idle timeout can be disabled.
pub(super) fn idle_timeout(v: &Value) -> bool {
    is_false(v) || duration(v)
}

/// Relay URLs must use HTTP or HTTPS and can't include credentials. Validation never contacts the
/// URL.
pub(super) fn relays(v: &Value) -> bool {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^https?://(\[[0-9a-fA-F:]+\]|[a-zA-Z0-9.-]+)(?::([0-9]+))?(?:[/?#][^\\\x00-\x20\x7f]*)?$").expect("the relay URL regex should compile")
    });
    is_false(v)
        || v.as_array().is_some_and(|a| {
            a.iter().all(|v| {
                v.as_str()
                    .and_then(|s| URL.captures(s))
                    .is_some_and(|caps| {
                        relay_host(&caps[1])
                            && caps
                                .get(2)
                                .is_none_or(|s| s.as_str().parse::<u16>().is_ok_and(|n| n > 0))
                    })
            })
        })
}

/// A relay host must be a standard IP address or domain name. The final domain label can't resemble
/// a numeric address.
/// <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/machine.ts#L97-L110>
fn relay_host(host: &str) -> bool {
    if let Some(ip) = host.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        return ip.parse::<std::net::Ipv6Addr>().is_ok();
    }
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    let last = host.rsplit('.').next().unwrap_or_default();
    host.len() <= 253
        && host.split('.').all(|part| {
            (1..=63).contains(&part.len()) && !part.starts_with('-') && !part.ends_with('-')
        })
        && !last.bytes().all(|b| b.is_ascii_digit())
        && !last
            .strip_prefix("0x")
            .or_else(|| last.strip_prefix("0X"))
            .is_some_and(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
}
