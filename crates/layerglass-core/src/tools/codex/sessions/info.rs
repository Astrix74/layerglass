//! Reads the runtime environment from the session header and each turn. Tracks usage by request and
//! by cumulative totals.

use serde::Deserialize;
use serde_json::{Value, value::RawValue};

use super::records::{Meta, Turn};
use crate::model::{ModelUse, TokenUse};
use crate::redact::mask;
use crate::sessions::{Index, Span, index::remember};

/// The source and permissions may be enum variants with arguments. Keeps only the name, omitting
/// paths and other argument data.
fn name(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value.get("type")?.as_str())
        .or_else(|| Some(value.as_object()?.keys().next()?.as_str()))
}

/// Shows the client alongside the way the session was opened when both are recorded.
pub(super) fn about(meta: &Meta, index: &mut Index) {
    let mut from = Vec::new();
    for source in [
        meta.originator.as_deref(),
        meta.source.as_ref().and_then(name),
    ]
    .into_iter()
    .flatten()
    {
        remember(&mut from, source);
    }
    if !from.is_empty() {
        index.info.opened_from = Some(from.join(" · "));
    }
    index.info.provider = meta.model_provider.as_deref().map(mask);
    index.info.repository = meta
        .git
        .as_ref()
        .and_then(|g| g.repository_url.as_deref())
        .and_then(repository);
    index.info.commit = meta
        .git
        .as_ref()
        .and_then(|g| g.commit_hash.as_deref())
        .map(mask);
}

/// Records reasoning effort, approval mode and sandbox separately because each can vary for the
/// same model.
pub(super) fn settings(turn: &Turn, when: Option<i64>, at: Span, index: &mut Index) {
    if let Some(model) = &turn.model {
        index.model(model, when, at);
    }
    if let Some(effort) = &turn.effort {
        remember(&mut index.info.efforts, effort);
    }
    for mode in [
        &turn.approval_policy,
        &turn.sandbox_policy,
        &turn.permission_profile,
    ]
    .into_iter()
    .flatten()
    .filter_map(name)
    {
        remember(&mut index.info.permissions, mode);
    }
}

/// A Git remote can be a full URL or take the form user@host:path. Query parameters may contain
/// credentials.
fn repository(raw: &str) -> Option<String> {
    let base = raw.split(['?', '#']).next()?.trim();
    let (scheme, rest) = base.split_once("://").map_or(("", base), |(scheme, rest)| {
        (&base[..scheme.len() + 3], rest)
    });
    let end = rest.find('/').unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next()?;
    if host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }
    Some(mask(&format!("{scheme}{host}{}", &rest[end..])))
}

/// Older versions record only cumulative totals. The difference between consecutive totals gives
/// new usage. The latest entry provides context usage.
#[derive(Deserialize)]
struct Count {
    total_token_usage: Option<Usage>,
    last_token_usage: Option<Usage>,
    model_context_window: Option<u64>,
}

/// Raw input includes cached input. Output includes reasoning.
#[derive(Deserialize, Default, Clone, Copy)]
struct Usage {
    input_tokens: u64,
    #[serde(default)]
    cached_input_tokens: u64,
    output_tokens: u64,
    reasoning_output_tokens: Option<u64>,
    total_tokens: Option<u64>,
}

impl Usage {
    /// Starts counting from zero again when compaction reduces the cumulative total.
    fn since(self, mut prev: Self) -> TokenUse {
        if self.input_tokens < prev.input_tokens || self.output_tokens < prev.output_tokens {
            prev = Self::default();
        }
        let cached = self
            .cached_input_tokens
            .saturating_sub(prev.cached_input_tokens);
        TokenUse {
            input: self
                .input_tokens
                .saturating_sub(prev.input_tokens)
                .saturating_sub(cached),
            cached,
            output: self.output_tokens.saturating_sub(prev.output_tokens),
            thinking: self
                .reasoning_output_tokens
                .map(|v| v.saturating_sub(prev.reasoning_output_tokens.unwrap_or_default())),
        }
    }
}

/// Cumulative usage and individual request IDs already read. Retains them when reading resumes.
#[derive(Default)]
pub(super) struct Totals {
    previous: Option<Usage>,
    responses: std::collections::HashSet<String>,
    itemized: TokenUse,
}

impl Totals {
    /// Newer versions record each request, including context compaction requests that cumulative
    /// totals omit. Uses individual records when available so totals for the session, each group
    /// and each model agree. Uses only model names explicitly recorded on requests.
    pub(super) fn response(&mut self, raw: &str, index: &mut Index) {
        let value = crate::sessions::facts::json(raw);
        if value["thread_id"]
            .as_str()
            .is_some_and(|id| id != index.info.native_id)
        {
            return;
        }
        let Ok(usage) = serde_json::from_value::<Usage>(value["usage"].clone()) else {
            return;
        };
        if let Some(id) = value["response_id"].as_str().filter(|id| !id.is_empty())
            && !self.responses.insert(id.into())
        {
            return;
        }
        let delta = usage.since(Usage::default());
        self.itemized.replace(TokenUse::default(), delta);
        index.ensure_turn(index.last);
        index.charge(index.turns.len() - 1, TokenUse::default(), delta);
        if self.previous.is_none() {
            index.context(usage.total_tokens.unwrap_or_else(|| delta.size()), None);
        }
        if let Some(model) = value["model"].as_str().filter(|s| !s.is_empty()) {
            index.requested = Some(model.into());
            let name = mask(model);
            let models = &mut index.info.models;
            let n = models
                .iter()
                .position(|m| m.name == name)
                .unwrap_or_else(|| {
                    models.push(ModelUse { name, tokens: None });
                    models.len() - 1
                });
            models[n]
                .tokens
                .get_or_insert_default()
                .replace(TokenUse::default(), delta);
        }
    }

    /// Uses the difference between consecutive totals only to fill in usage that individual
    /// requests didn't account for during that interval. Inherited totals in a fork serve only as a
    /// baseline.
    pub(super) fn note(&mut self, raw: &RawValue, inherited: bool, index: &mut Index) {
        let Ok(count) = serde_json::from_str::<Count>(raw.get()) else {
            index.damaged += 1;
            return;
        };
        if !inherited && let Some(last) = count.last_token_usage {
            index.context(
                last.total_tokens
                    .unwrap_or_else(|| last.input_tokens.saturating_add(last.output_tokens)),
                count.model_context_window,
            );
        }
        let Some(next) = count.total_token_usage else {
            return;
        };
        let prev = self.previous.replace(next).unwrap_or_default();
        if inherited {
            return;
        }
        let mut delta = next.since(prev);
        let counted = std::mem::take(&mut self.itemized);
        delta.input = delta.input.saturating_sub(counted.input);
        delta.cached = delta.cached.saturating_sub(counted.cached);
        delta.output = delta.output.saturating_sub(counted.output);
        delta.thinking = delta
            .thinking
            .map(|n| n.saturating_sub(counted.thinking.unwrap_or_default()));
        if delta.size() > 0 || index.info.tokens.is_none() {
            index.ensure_turn(index.last);
            index.charge(index.turns.len() - 1, TokenUse::default(), delta);
        }
    }
}
