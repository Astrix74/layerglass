//! Verifies a revision as a whole. The tool can't change the selected scope, fabricate evidence, or
//! replace the entire draft with a list of files that's only partly valid.

use layerglass_core::{Roots, mask, model::FailureReason};

use super::{Allowed, Reach, Suggestion, files};
use crate::{DialogueRequest, model::DraftScope};
use layerglass_core::agents::RunFailure;

/// The tool can reply with or without a new draft, or request a switch to another permitted scope.
pub(crate) enum DialogueAnswer {
    Reply(String, Option<Box<Suggestion>>),
    Switch(DraftScope),
}

/// Uses a required JSON value to distinguish an explicitly empty draft from a reply missing the
/// field.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    reply: String,
    suggestion: serde_json::Value,
    switch_to: Option<String>,
}

/// Accepts only one complete reply. Evidence IDs serve only for verification. The initial review
/// still determines which session each quote belongs to.
pub(crate) fn dialogue(
    request: &DialogueRequest,
    roots: &Roots,
    text: &str,
    evidence: usize,
) -> Result<DialogueAnswer, RunFailure> {
    let invalid = || RunFailure {
        reason: FailureReason::Unreadable,
        detail: String::new(),
    };
    let text = text.trim();
    let text = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .and_then(|body| body.strip_suffix("```"))
        .unwrap_or(text);
    let reply: Reply = serde_json::from_str(text).map_err(|_| invalid())?;
    if reply.reply.trim().is_empty() {
        return Err(invalid());
    }
    if let Some(id) = reply.switch_to {
        let scope = if id == "global" {
            DraftScope::Global
        } else {
            DraftScope::Project { id }
        };
        if !reply.suggestion.is_null() || !request.permits(&scope) {
            return Err(invalid());
        }
        return Ok(DialogueAnswer::Switch(scope));
    }
    let message = mask(reply.reply.trim());
    if reply.suggestion.is_null() {
        return Ok(DialogueAnswer::Reply(message, None));
    }
    let row: super::Proposal = serde_json::from_value(reply.suggestion).map_err(|_| invalid())?;
    let mut edited = request.shown.clone();
    if row.reach != request.reach()
        || row.same_as.as_ref().is_some_and(|id| id != &edited.id)
        || row.title.trim().is_empty()
        || row.why.trim().is_empty()
        || row.evidence.is_empty()
        || row.evidence.iter().any(|value| {
            !value
                .as_u64()
                .is_some_and(|i| (1..=evidence as u64).contains(&i))
        })
    {
        return Err(invalid());
    }
    let (plans, other) = match row.reach {
        Reach::Project => (row.project_files, row.global_files),
        Reach::Global => (row.global_files, row.project_files),
    };
    let count = plans.len();
    if count == 0 || !other.is_empty() {
        return Err(invalid());
    }
    let allowed = Allowed {
        own: &[],
        places: &request.agent.places,
    };
    let plans = files(roots, Some(&request.folder), row.reach, plans, allowed);
    if plans.len() != count
        || !crate::change::within_selection(
            roots,
            &request.agent,
            row.reach,
            &request.folder,
            &plans,
        )
    {
        return Err(invalid());
    }
    match row.reach {
        Reach::Project => {
            edited.project = request.target().cloned();
            edited.project_files = plans;
            edited.global_files.clear();
        }
        Reach::Global => {
            edited.project = None;
            edited.global_files = plans;
            edited.project_files.clear();
        }
    }
    edited.reach = row.reach;
    edited.recommended = row.reach;
    edited.title = mask(row.title.trim());
    edited.why = mask(row.why.trim());
    edited.unverified = row
        .unverified
        .map(|v| mask(v.trim()))
        .filter(|v| !v.is_empty());
    edited.cause = row.cause;
    Ok(DialogueAnswer::Reply(message, Some(Box::new(edited))))
}
