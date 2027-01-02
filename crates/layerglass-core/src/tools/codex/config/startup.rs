//! Checks for errors that cause Codex to reject the configuration at startup, including retired
//! syntax, unreadable values, and undefined or disallowed providers. For verified CLI versions,
//! also checks for undefined permission profiles and missing files referenced by the keys in
//! `FILE_KEYS`. Shell filters are checked in every layer. Other checks
//! apply only to values still in use after merging, so a project override can resolve a problem in
//! the user's configuration for that project.
//!
//! `tools/codex/mod.rs` and `project.rs` each call `note` once on their own merged result. Each
//! issue appears on the row that specifies the offending value.
//!
//! Based on `core/src/config/mod.rs` and `model-provider-info/src/lib.rs` in Codex 0.180.0
//! (<https://github.com/openai/codex/tree/rust-v0.180.0/codex-rs>).

/// Checks whether the selected permission profile is defined.
mod permissions;

use super::Effective;
use super::merge::Value;
use super::merge::limits::RETIRED_APPROVAL;
use super::merge::providers::allows;
use super::rows::FILE_KEYS;
use super::values;
use crate::format::json::Step;
use crate::model::{
    DefinitionContext, Detail, DiagnosticReason, Kind, KindId, ReferenceProblem, UseState,
};
use crate::reading::{Builder, DefinitionPlace};

/// Retired top-level keys that prevent startup if set to any value.
const RETIRED_KEYS: [&str; 2] = ["profile", "experimental_thread_store_endpoint"];
/// Built-in Codex providers that need no definition in `model_providers`.
const BUILT_IN_PROVIDERS: [&str; 6] = [
    "openai",
    "amazon-bedrock",
    "amazon-bedrock-runtime",
    "gcp",
    "ollama",
    "lmstudio",
];

/// Records settings in `effective` that cause Codex to reject the entire configuration. `version`
/// is the installed CLI version, `context` identifies the setup and project for this merged result,
/// and `rows` holds the settings items from these configuration files.
pub(in crate::tools::codex) fn note(
    effective: &Effective,
    version: Option<&str>,
    context: &DefinitionContext,
    rows: &[&Kind],
    b: &mut Builder,
) {
    for (value, path) in values::shell_errors(effective.files) {
        let reason = DiagnosticReason::RefusedValue {
            key: value.shown_name(),
            place: None,
            expected: vec![crate::model::Expected::Absent],
        };
        record(effective, &value, &path, reason, context, b);
    }
    let Some(config) = effective.resolved() else {
        return;
    };
    let steps = |names: &[&str]| -> Vec<Step> {
        names
            .iter()
            .map(|name| Step::Name((*name).to_owned()))
            .collect()
    };
    let retired: Vec<_> = retired(config)
        .into_iter()
        .map(|(value, names)| (value, steps(&names)))
        .collect();
    let verified = values::verified(version);
    let permissions = verified.then(|| permissions::undefined(effective, config));
    for wrong in values::refused(config, version)
        .into_iter()
        .chain(permissions.flatten())
    {
        if !retired.iter().any(|(_, path)| *path == wrong.path) {
            let (key, place) = written_as(config, &wrong.path);
            let reason = DiagnosticReason::RefusedValue {
                key,
                place,
                expected: wrong.expected,
            };
            record(effective, wrong.value, &wrong.path, reason, context, b);
        }
    }
    let absent = FILE_KEYS.into_iter().filter(|_| verified);
    for (key, value) in absent.filter_map(|key| Some((key, config.get(key)?))) {
        if is_missing(effective, value, key, rows) {
            let reason = DiagnosticReason::Reference {
                problem: ReferenceProblem::Missing,
            };
            record(effective, value, &steps(&[key]), reason, context, b);
        }
    }
    for (value, path) in &retired {
        let reason = DiagnosticReason::PreventsStartup;
        record(effective, value, path, reason, context, b);
    }
    if let Some(value) = unavailable_provider(effective, config) {
        let reason = DiagnosticReason::UnavailableProvider;
        let path = steps(&["model_provider"]);
        record(effective, value, &path, reason, context, b);
    }
}

/// Returns the last key along the path and the position of the entry with the error, if any. Masks
/// the key name if it resembles a secret.
fn written_as(config: &Value, path: &[Step]) -> (String, Option<u32>) {
    let last = path.iter().rposition(|step| matches!(step, Step::Name(_)));
    let (named, places) = path.split_at(last.map_or(0, |n| n + 1));
    let key = named.iter().try_fold(config, |value, step| match step {
        Step::Name(name) => value.get(name),
        Step::Place(n) => value.children.get(*n),
    });
    let place = places.first().and_then(|step| match step {
        Step::Place(n) => u32::try_from(n + 1).ok(),
        Step::Name(_) => None,
    });
    (key.map(Value::shown_name).unwrap_or_default(), place)
}

/// Checks whether the file named by `key` is missing. The settings row that specifies the file
/// holds the lookup result.
fn is_missing(effective: &Effective, value: &Value, key: &str, rows: &[&Kind]) -> bool {
    let row = effective.files.source_item(value, &[key]);
    let mut items = rows.iter().flat_map(|kind| &kind.items);
    let item = items.find(|item| Some(&item.id) == row.as_ref());
    item.is_some_and(|item| match &item.detail {
        Detail::ConfigKey(setting) => setting
            .uses
            .iter()
            .any(|file| file.state == UseState::Missing),
        _ => false,
    })
}

/// Returns retired forms with their paths from the top level down.
fn retired<'v, 'a>(config: &'v Value<'a>) -> Vec<(&'v Value<'a>, Vec<&'v str>)> {
    let mut found: Vec<_> = RETIRED_KEYS
        .into_iter()
        .filter_map(|key| Some((config.get(key)?, vec![key])))
        .collect();
    // Skip the retired approval policy check for fallbacks supplied by an allow list.
    if let Some(value) = config
        .get("approval_policy")
        .filter(|value| value.as_str() == Some(RETIRED_APPROVAL) && value.taken_from().is_none())
    {
        found.push((value, vec!["approval_policy"]));
    }
    // Providers now support only the `responses` API.
    for provider in config
        .get("model_providers")
        .into_iter()
        .flat_map(|table| &table.children)
    {
        if let Some(value) = provider
            .get("wire_api")
            .filter(|value| value.as_str() == Some("chat"))
        {
            found.push((value, vec!["model_providers", provider.name(), "wire_api"]));
        }
    }
    found
}

/// Returns the provider selection if the provider is undefined or the administrator disallows it.
/// Returns `None` when a relevant file is unreadable or the server supplies the provider list,
/// since neither case can be resolved locally.
fn unavailable_provider<'v, 'a>(
    effective: &Effective,
    config: &'v Value<'a>,
) -> Option<&'v Value<'a>> {
    let files = effective.files;
    let required = effective.required();
    let from_server = |required: &Value| {
        ["gateway", "config_server"]
            .into_iter()
            .any(|key| required.get(key).is_some())
    };
    if files.requirements_unknown()
        || ["model_provider", "model_providers"]
            .into_iter()
            .any(|key| files.config_unreadable_for(key))
        || required.is_some_and(from_server)
    {
        return None;
    }
    let value = config.get("model_provider")?;
    let id = value.as_str()?;
    let defined = BUILT_IN_PROVIDERS.contains(&id) || config.at(&["model_providers", id]).is_some();
    let allowed = required.is_none_or(|required| allows(required, id));
    (!defined || !allowed).then_some(value)
}

/// Records the issue against the file and settings row that specify `value`. Servers and hooks
/// belong to their own kinds.
fn record(
    effective: &Effective,
    value: &Value,
    path: &[Step],
    reason: DiagnosticReason,
    context: &DefinitionContext,
    b: &mut Builder,
) {
    let read = &value.original;
    let names: Vec<_> = path
        .iter()
        .map_while(|step| match step {
            Step::Name(name) => Some(name.as_str()),
            Step::Place(_) => None,
        })
        .collect();
    let kind = match names.first() {
        Some(&"mcp_servers") => KindId::CodexMcp,
        Some(&"hooks") => KindId::CodexHooks,
        _ => KindId::CodexConfig,
    };
    let row = || effective.files.source_item(value, &names);
    let place = DefinitionPlace {
        path,
        node: value.node,
        item: (kind == KindId::CodexConfig).then(row).flatten(),
    };
    b.blocking_issue(read, place, kind, reason, context.clone());
}
