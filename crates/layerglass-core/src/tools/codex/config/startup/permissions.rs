//! Checks whether the selected permission profile is defined. `default_permissions` selects a named
//! profile from `[permissions]` or a built-in profile. When profile selection applies, Codex
//! rejects the configuration for unknown names, missing parents, inheritance cycles, or a nonempty
//! profile table without a selection.
//!
//! Based on `core/src/config/permissions.rs` and `config/src/permissions_toml.rs` in Codex 0.180.0
//! (<https://github.com/openai/codex/tree/rust-v0.180.0/codex-rs>).

use super::super::Effective;
use super::super::merge::Value;
use super::super::values::Refused;
use crate::format::json::Step;
use crate::model::Expected;

const SELECTED: &str = "default_permissions";
const TABLE: &str = "permissions";
/// The field that names the permission profile this one extends.
const PARENT: &str = "extends";
/// Built-in permission profiles. The last one can be selected directly but can't be extended.
const BUILT_IN: [&str; 3] = [":read-only", ":workspace", ":danger-full-access"];
/// Keys administrators use to restrict permission profiles. If any is set, managed rules determine
/// which profile to use.
const MANAGED: [&str; 3] = ["allowed_permission_profiles", SELECTED, TABLE];

/// If a selected or inherited permission profile doesn't exist, returns the offending reference and
/// the valid names. `config` retains only the form of permissions that actually applies.
pub(super) fn undefined<'v, 'a>(
    effective: &Effective,
    config: &'v Value<'a>,
) -> Option<Refused<'v, 'a>> {
    // At startup, Codex checks all custom names before deciding whether to keep the sandbox
    // settings or select a permission profile. See
    // <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/config/mod.rs#L5586>.
    if let Some(value) = config.get(TABLE).and_then(|table| {
        table
            .children
            .iter()
            .find(|value| value.name().starts_with(':'))
    }) {
        return Some(Refused {
            value,
            path: vec![Step::Name(TABLE.into()), Step::Name(value.name().into())],
            expected: vec![Expected::Absent],
        });
    }
    let files = effective.files;
    let is_managed = |required: &Value| MANAGED.iter().any(|key| required.get(key).is_some());
    if config.get("sandbox_mode").is_some()
        || effective.required().is_some_and(is_managed)
        || files.requirements_unknown()
        || [SELECTED, TABLE, "sandbox_mode"]
            .into_iter()
            .any(|key| files.config_unreadable_for(key))
    {
        return None;
    }
    let step = |name: &str| Step::Name(name.to_owned());
    let table = config.get(TABLE);
    let defined = table.map_or(&[][..], |table| &table.children);
    let Some(selected) = config.get(SELECTED) else {
        return table
            .filter(|table| !table.children.is_empty())
            .map(|table| Refused {
                value: table,
                path: vec![step(TABLE)],
                expected: vec![Expected::Field {
                    name: SELECTED.to_owned(),
                }],
            });
    };
    // Start with the selected profile and follow `extends` up the chain.
    let mut seen: Vec<&str> = Vec::new();
    let mut written = selected;
    let mut path = vec![step(SELECTED)];
    loop {
        let name = written.as_str()?;
        let built_in = &BUILT_IN[..if seen.is_empty() { 3 } else { 2 }];
        if built_in.contains(&name) {
            return None;
        }
        let profile = defined
            .iter()
            .find(|profile| profile.name() == name && !seen.contains(&name));
        let Some(profile) = profile else {
            let own = defined
                .iter()
                .filter(|profile| !seen.contains(&profile.name()));
            let names = built_in.iter().map(|name| (*name).to_owned());
            let expected = names
                .chain(own.map(Value::shown_name))
                .map(|text| Expected::Word { text })
                .collect();
            return Some(Refused {
                value: written,
                path,
                expected,
            });
        };
        seen.push(name);
        written = profile.get(PARENT)?;
        path = vec![step(TABLE), step(name), step(PARENT)];
    }
}
