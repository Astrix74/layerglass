//! Action count and version constraints for network interception rules. The generated shape table
//! checks field types. See
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/permissions_toml.rs#L493-L566>.
use super::{Refused, Step, Value};
use crate::model::Expected;

/// Locates empty actions, scoped rules missing a version, and conflicting signing or body
/// substitution actions.
pub(super) fn refused<'v, 'a>(config: &'v Value<'a>) -> Vec<Refused<'v, 'a>> {
    let mut issues = Vec::new();
    for profile in config
        .get("permissions")
        .into_iter()
        .flat_map(|p| &p.children)
    {
        let Some(mitm) = profile.at(&["network", "mitm"]) else {
            continue;
        };
        let mut reject = |value: &'v Value<'a>, group: &str, needs_version: bool| {
            let path = [
                "permissions",
                profile.name(),
                "network",
                "mitm",
                group,
                value.name(),
            ];
            let expected = if needs_version {
                vec![Expected::Field {
                    name: "version".into(),
                }]
            } else {
                Vec::new()
            };
            let names = &path[..if needs_version { 4 } else { 6 }];
            issues.push(Refused {
                value: if needs_version { mitm } else { value },
                path: names.iter().map(|s| Step::Name((*s).into())).collect(),
                expected,
            });
        };
        let legacy = mitm.get("version").is_none();
        let actions = mitm.get("actions");
        let mut missing_version = false;
        for action in actions.into_iter().flat_map(|a| &a.children) {
            let scoped = action.get("aws_sigv4").is_some()
                || action.get("body_secret_substitution").is_some();
            let headers = action.get("inject_request_headers");
            if legacy
                && (scoped
                    || headers.is_some_and(|h| {
                        h.children
                            .iter()
                            .any(|field| field.get("placeholder").is_some())
                    }))
            {
                missing_version = true;
            }
            if action.node.members().is_some()
                && !scoped
                && headers.is_none_or(|h| h.children.is_empty())
                && action
                    .get("strip_request_headers")
                    .is_none_or(|h| h.children.is_empty())
            {
                reject(action, "actions", false);
            }
        }
        for hook in mitm.get("hooks").into_iter().flat_map(|h| &h.children) {
            if legacy
                && ["schemes", "ports"]
                    .iter()
                    .any(|key| hook.get(key).is_some_and(|v| !v.children.is_empty()))
            {
                missing_version = true;
            }
            if let Some(selected) = hook.get("action") {
                let conflicting = |key| {
                    selected
                        .children
                        .iter()
                        .filter_map(|name| actions?.get(name.as_str()?)?.get(key))
                        .nth(1)
                        .is_some()
                };
                if selected.children.is_empty()
                    || conflicting("aws_sigv4")
                    || conflicting("body_secret_substitution")
                {
                    reject(hook, "hooks", false);
                }
            }
        }
        if missing_version {
            reject(mitm, "", true);
        }
    }
    issues
}
