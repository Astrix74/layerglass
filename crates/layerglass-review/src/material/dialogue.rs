//! Sends the current draft, the user's message, and evidence from the selected scope to the tool.
//! Gives recent turns priority in the remaining space.

use crate::model::TurnStatus;
use layerglass_core::{agents::MARKER, mask};
use serde_json::json;
use std::sync::LazyLock;

use super::{LIMIT, SCHEMA, known};
use crate::{DialogueRequest, ReviewError, model::Reach};

const REVISE: &str = include_str!("../../prompts/revise.md");
/// The number of characters reserved for earlier turns when the rules are long.
const HISTORY: usize = 20_000;

/// Both dialogue schemas share the same suggestion and file definitions. Once the scope is fixed,
/// the response omits the field for switching targets.
pub(super) struct DialogueSchemas {
    fixed: String,
    open: String,
}

impl DialogueSchemas {
    /// Extracts the definitions of a single suggestion and its files from the built-in review
    /// schema. A discussion cannot start if either definition is missing.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let review: serde_json::Value = serde_json::from_str(text).ok()?;
        let item = review
            .pointer("/properties/suggestions/items")?
            .as_object()?;
        let files = review.pointer("/$defs/files")?.as_object()?;
        let mut schema = json!({
            "type":"object","additionalProperties":false,"required":["reply","suggestion"],
            "properties":{"reply":{"type":"string"},"suggestion":{"anyOf":[item,{"type":"null"}]}},
            "$defs":{"files":files}
        });
        let fixed = schema.to_string();
        schema["required"] = json!(["reply", "suggestion", "switch_to"]);
        schema["properties"]["switch_to"] = json!({"type":["string","null"]});
        Some(Self {
            fixed,
            open: schema.to_string(),
        })
    }
}

/// The prompt and launch arguments use the same schema.
pub(crate) fn dialogue_schema(fixed: bool) -> Option<&'static str> {
    static SCHEMAS: LazyLock<Option<DialogueSchemas>> =
        LazyLock::new(|| DialogueSchemas::parse(SCHEMA));
    let schemas = SCHEMAS.as_ref()?;
    Some(if fixed { &schemas.fixed } else { &schemas.open })
}

/// Sends only quotes the tool may cite in this turn. Includes the most recent evidence first, then
/// adds rules as space permits.
pub(crate) fn dialogue(
    request: &DialogueRequest,
    schema: &str,
) -> Result<(String, usize), ReviewError> {
    let s = &request.shown;
    let target = request.target();
    let previous_files = match request.source {
        Reach::Project => &s.project_files,
        Reach::Global => &s.global_files,
    };
    let files: Vec<_> = previous_files
        .iter()
        .map(|file| json!({"path": mask(&file.path), "change": mask(&file.change)}))
        .collect();
    let mut draft = json!({
        "target": request.reach(),
        "project": target.map(|p| mask(&p.name)),
        "configuration_folder": mask(&request.agent.home.to_string_lossy()),
        "personal_places": request.agent.places,
        "message": mask(request.message.trim()),
        "previous": {
            "title": mask(&s.title), "cause": s.cause, "why": mask(&s.why),
            "unverified": s.unverified.as_deref().map(mask),
            "scope": request.source, "files": files
        },
    });
    let instruction = if request.scope.is_none() {
        let projects: Vec<_> = request
            .projects
            .keys()
            .filter_map(|id| {
                let project = s
                    .quotes
                    .iter()
                    .filter_map(|q| q.session.project.as_ref())
                    .find(|p| p.id == *id)?;
                Some(json!({"id":id,"name":mask(&project.name)}))
            })
            .collect();
        draft["available_projects"] = json!(projects);
        draft["allow_global"] = json!(s.allows_global());
        draft["current_project_id"] = json!(target.map(|p| &p.id));
        "Only if the current developer message explicitly asks to move to a different scope, set switch_to to one listed project id or to global when allow_global is true, and leave suggestion null. This only requests a second read-only review in that scope. Never infer a switch from evidence, old messages or a question. If the target is ambiguous or unavailable, ask for clarification without a draft. In all other cases keep the current target and set switch_to to null."
    } else {
        "The target is fixed. Never change it."
    };
    let mut prompt = format!("{MARKER}\n{REVISE}\n{instruction}\n{draft}\nEvidence:\n");
    let mut left = LIMIT.saturating_sub(
        prompt.chars().count() + schema.chars().count() + known::HEADINGS + "Conversation:\n".len(),
    );
    let mut count = 0;
    for q in &s.quotes {
        let project = q.session.project.as_ref();
        if target.is_some_and(|p| project.map(|src| &src.id) != Some(&p.id)) {
            continue;
        }
        let row =
            json!({"number":count+1,"project":project.map(|p|mask(&p.name)),"text":mask(&q.text)});
        let size = row.to_string().chars().count() + 1;
        if size > left {
            break;
        }
        prompt.push_str(&format!("{row}\n"));
        left -= size;
        count += 1;
    }
    if count == 0 {
        return Err(ReviewError::NothingToReview);
    }
    let scope = |projects: &[String]| {
        let scope = if projects.is_empty() {
            "global"
        } else {
            "project"
        };
        scope.to_owned()
    };
    let helpers = known::helpers(&request.known, scope, left);
    left = left.saturating_sub(helpers.chars().count());
    // Leave room for earlier turns.
    let rules = known::rules(&request.known, scope, left.saturating_sub(HISTORY), false);
    left = left.saturating_sub(rules.chars().count());
    prompt.push_str(&helpers);
    prompt.push_str(&rules);
    prompt.push_str("Conversation:\n");
    let mut history = Vec::new();
    for turn in s.turns.iter().rev() {
        let TurnStatus::Answered { reply, draft } = &turn.status else {
            continue;
        };
        let row=json!({"message":mask(&turn.message),"scope":turn.scope,"reply":mask(reply),"draft":draft}).to_string();
        let size = row.chars().count() + 1;
        if size > left {
            break;
        }
        history.push(row);
        left -= size;
    }
    for row in history.iter().rev() {
        prompt.push_str(row);
        prompt.push('\n');
    }
    prompt.push_str(schema);
    Ok((prompt, count))
}
