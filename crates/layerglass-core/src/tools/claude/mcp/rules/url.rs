//! Matches Claude MCP URL lists. Host matching ignores case and trailing dots. Paths are
//! case-sensitive. Ports follow the official managed-mcp table. An invalid pattern never matches.
//! Except for `*`, a valid pattern gives an unknown result if the server URL can't be parsed.

use regex::Regex;
use std::net::Ipv6Addr;

/// Compares a URL pattern with the actual connection URL using the official rules.
pub(super) fn matches(pattern: &str, actual: &str) -> Option<bool> {
    if pattern == "*" {
        return Some(true);
    }
    let Some(pattern) = Address::read(pattern) else {
        return Some(false);
    };
    let actual = Address::read(actual)?;
    let port = pattern.port.as_deref().unwrap_or_else(|| {
        if pattern.host.contains('*') {
            "*"
        } else {
            default_port(&actual.scheme)
        }
    });
    let actual_port = actual
        .port
        .as_deref()
        .unwrap_or_else(|| default_port(&actual.scheme));
    Some(
        wildcard(&pattern.scheme, &actual.scheme)
            && wildcard(&pattern.host, &actual.host)
            && wildcard(port, actual_port)
            && pattern
                .path
                .is_none_or(|path| wildcard(path, actual.path.unwrap_or("/"))),
    )
}

/// Checks for a valid, fixed HTTPS URL supplied by the administrator. Any port must be a valid
/// decimal port number.
pub(super) fn is_https(text: &str) -> bool {
    Address::read(text).is_some_and(|url| {
        url.scheme == "https"
            && !url.host.contains('*')
            && url
                .port
                .as_deref()
                .is_none_or(|port| port.parse::<u16>().is_ok())
    })
}

/// URL components for list comparisons. The path retains its original case and encoding.
struct Address<'a> {
    /// The lowercase scheme. Lists may use an asterisk.
    scheme: String,
    /// The lowercase host without the trailing dot of a fully qualified domain name. IPv6 addresses
    /// retain their brackets.
    host: String,
    /// The explicit port. If omitted, the scheme and host pattern determine the port.
    port: Option<String>,
    /// The original path. A list entry without a path matches any path.
    path: Option<&'a str>,
}

impl<'a> Address<'a> {
    /// Splits the URL into scheme, host, optional port, and path. User information plays no part in
    /// host matching.
    fn read(text: &'a str) -> Option<Self> {
        if text.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
            return None;
        }
        let (scheme, rest) = text.split_once("://")?;
        if scheme.is_empty()
            || !scheme
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.' | '*'))
        {
            return None;
        }
        let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = rest[..split].rsplit('@').next()?;
        let path = (split < rest.len() && rest.as_bytes()[split] == b'/').then(|| {
            let path = &rest[split..];
            path.split(['?', '#']).next().unwrap_or(path)
        });
        let (host, port) = if authority.starts_with('[') {
            let end = authority.find(']')? + 1;
            let suffix = &authority[end..];
            let port = if suffix.is_empty() {
                None
            } else {
                Some(suffix.strip_prefix(':')?)
            };
            (&authority[..end], port)
        } else {
            authority
                .rsplit_once(':')
                .map_or((authority, None), |(host, port)| (host, Some(port)))
        };
        let host = if let Some(address) = host.strip_prefix('[') {
            // Brackets indicate IPv6 only. The standard library rejects invalid addresses and
            // normalizes compression and case.
            let address = address.strip_suffix(']')?.parse::<Ipv6Addr>().ok()?;
            format!("[{address}]")
        } else {
            if host.is_empty() || host.contains(['/', '\\', ':', '[', ']', '<', '>', '^', '|']) {
                return None;
            }
            host.trim_end_matches('.').to_ascii_lowercase()
        };
        if host.is_empty() {
            return None;
        }
        // Compare ports numerically so 00443 equals 443. An empty port uses the scheme's default.
        // Reserve the asterisk for list patterns.
        let port = match port {
            None | Some("") => None,
            Some("*") => Some("*".to_owned()),
            Some(port) => Some(port.parse::<u16>().ok()?.to_string()),
        };
        Some(Self {
            scheme: scheme.to_ascii_lowercase(),
            host,
            port,
            path,
        })
    }
}

/// The scheme's default port. An empty value for unknown schemes preserves exact comparison.
fn default_port(scheme: &str) -> &'static str {
    match scheme {
        "https" | "wss" => "443",
        "http" | "ws" => "80",
        _ => "",
    }
}

/// Matches an asterisk against any length of text and other characters literally. Escapes regex
/// metacharacters first.
fn wildcard(pattern: &str, actual: &str) -> bool {
    let expression = pattern
        .split('*')
        .map(regex::escape)
        .collect::<Vec<_>>()
        .join(".*");
    Regex::new(&format!("^{expression}$")).is_ok_and(|regex| regex.is_match(actual))
}
