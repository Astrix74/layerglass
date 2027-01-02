//! The `disableAllHooks` and `allowManagedHooksOnly` settings determine whether a hook runs.
//!
//! After reading all hooks, `hooks/mod.rs` uses `Switches` to mark each affected hook "Doesn't run"
//! and record the reason in `Hook.off`. The tool page uses settings that apply to all projects. The
//! project page also includes the project's own settings files.
//!
//! See <https://code.claude.com/docs/en/settings-reference> (`disableAllHooks` and "What runs under
//! allowManagedHooksOnly").

use crate::model::{Detail, HookOff, Item, Source};
use crate::reading::Builder;
use crate::tools::claude::plugins::Registry;
use crate::tools::claude::settings::Effective;
use crate::tools::claude::settings::rules::Value;
use regex::Regex;

/// The key that disables all hooks.
const DISABLE_ALL: &str = "disableAllHooks";
/// The key that restricts hooks to managed settings and required plugins.
const MANAGED_ONLY: &str = "allowManagedHooksOnly";
/// The URL allow list for HTTP hook destinations in the official settings-reference.
const HTTP_URLS: &str = "allowedHttpHookUrls";

/// Settings that determine whether hooks run. Reads them once and then marks each hook.
///
/// The `disableAllHooks` key disables hooks, but only its value in managed settings can disable
/// managed hooks. The `allowManagedHooksOnly` key allows only managed hooks and hooks from plugins
/// the administrator requires to be enabled (see `disableAllHooks` and "What runs under
/// allowManagedHooksOnly" in settings-reference).
pub(super) struct Switches {
    /// Managed settings set `disableAllHooks` to `true`, disabling even managed hooks.
    managed_off: bool,
    /// Effective `disableAllHooks` disables ordinary hooks. Managed hooks and required plugins use
    /// `managed_off` instead.
    all_off: bool,
    /// Managed settings set `allowManagedHooksOnly` to `true`.
    managed_only: bool,
    /// The administrator limits hooks to managed sources and marketplace plugins.
    plugin_only: bool,
    /// The merged URL allow list for ordinary hooks.
    http: Option<Vec<Regex>>,
    /// Hooks deployed by the administrator use the URL allow list from managed settings.
    managed_http: Option<Vec<Regex>>,
}

impl Switches {
    /// Reads the settings resolved for the current tool or project page.
    pub(super) fn read(effective: &Effective) -> Self {
        Self {
            managed_off: effective.managed_boolean(DISABLE_ALL).unwrap_or(false),
            all_off: effective.boolean(DISABLE_ALL).unwrap_or(false),
            managed_only: effective.managed_boolean(MANAGED_ONLY).unwrap_or(false),
            http: effective.get(&[HTTP_URLS]).map(patterns),
            managed_http: effective
                .managed
                .as_ref()
                .and_then(|root| root.get(HTTP_URLS))
                .map(patterns),
            plugin_only: crate::tools::claude::settings::rules::customization::blocked(
                effective,
                Source::User,
                crate::model::KindId::Hooks,
                false,
            ),
        }
    }

    /// Checks the hook switches before the HTTP allow list. Uses `registry` to identify plugins the
    /// administrator requires.
    fn off(&self, item: &Item, registry: &Registry) -> Option<HookOff> {
        // The hook comes from a plugin the administrator requires to be enabled in settings.
        let forced = item
            .plugin
            .as_ref()
            .is_some_and(|id| registry.plugins.iter().any(|p| p.item == *id && p.forced));
        if item.source == Source::Managed || forced {
            // Only the managed `disableAllHooks` setting can switch off managed and required plugin
            // hooks here.
            self.managed_off.then_some(HookOff::DisableAllHooks)
        } else if self.plugin_only && item.source != Source::Plugin {
            Some(HookOff::PluginOnly)
        } else if self.all_off {
            Some(HookOff::DisableAllHooks)
        } else if self.managed_only && !forced {
            Some(HookOff::AllowManagedHooksOnly)
        } else {
            None
        }
    }

    /// Sets `off` on a hook item according to these settings and returns whether the result
    /// changed. The project page adds only changed items to `restated`. Leaves other kinds of items
    /// untouched and returns `false` for them.
    pub(super) fn mark(&self, item: &mut Item, registry: &Registry, b: &Builder) -> bool {
        if matches!(&item.detail, Detail::Hook(hook) if matches!(hook.off, Some(HookOff::InvalidType | HookOff::ManagedSource)))
        {
            return false;
        }
        let off = self.off(item, registry).or_else(|| self.http_off(item, b));
        match &mut item.detail {
            Detail::Hook(hook) if hook.off != off => {
                hook.off = off;
                true
            }
            _ => false,
        }
    }

    /// Checks restrictions against the URL as written. The masked text in the interface plays no
    /// part in the check.
    fn http_off(&self, item: &Item, b: &Builder) -> Option<HookOff> {
        let Detail::Hook(hook) = &item.detail else {
            return None;
        };
        if hook.handler != "http" {
            return None;
        }
        let patterns = if item.source == Source::Managed {
            self.managed_http.as_ref()
        } else {
            self.http.as_ref()
        }?;
        if patterns.is_empty() {
            return Some(HookOff::HttpUrlBlocked);
        }
        let Some(target) = b
            .written_string(&item.file, &item.id)
            .and_then(|url| url_key(url, false))
        else {
            return Some(HookOff::UnknownHttpUrl);
        };
        (!patterns.iter().any(|pattern| pattern.is_match(&target)))
            .then_some(HookOff::HttpUrlBlocked)
    }
}

/// An asterisk in the allow list matches any length of text. The caller applies no restriction when
/// the list is absent. An empty list matches no URL.
fn patterns(list: &Value<'_>) -> Vec<Regex> {
    list.items
        .iter()
        .filter_map(Value::text)
        .filter_map(|url| url_key(url, true))
        .filter_map(|pattern| {
            let regex = pattern
                .split('*')
                .map(regex::escape)
                .collect::<Vec<_>>()
                .join(".*");
            Regex::new(&format!("^{regex}$")).ok()
        })
        .collect()
}

/// Preserves the URL path and query parameters. Normalizes only the scheme, host, and trailing dot
/// on the host. Leaves URLs that depend on the environment unresolved.
fn url_key(raw: &str, pattern: bool) -> Option<String> {
    if pattern && raw == "*" {
        return Some(raw.to_owned());
    }
    if raw.contains('$') || raw.chars().any(char::is_whitespace) {
        return None;
    }
    let (scheme, rest) = raw.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if !(matches!(scheme.as_str(), "http" | "https") || pattern && scheme == "*") {
        return None;
    }
    let (authority, suffix) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = if authority.starts_with('[') {
        let end = authority.find(']')? + 1;
        authority.split_at(end)
    } else {
        authority
            .rfind(':')
            .map_or((authority, ""), |colon| authority.split_at(colon))
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    // The documented `http://localhost:*` pattern includes any path. Preserve the form without a
    // slash after the wildcard.
    let slash =
        if suffix.starts_with('/') || (pattern && suffix.is_empty() && authority.contains('*')) {
            ""
        } else {
            "/"
        };
    Some(format!("{scheme}://{host}{port}{slash}{suffix}"))
}
