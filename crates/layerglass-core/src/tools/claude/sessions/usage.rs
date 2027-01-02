//! Claude Code writes reasoning, tool calls, and text from one reply on separate lines. Keeps the
//! latest reported usage for each reply ID.

use std::collections::HashMap;

use serde::Deserialize;

use super::records::Message;
use crate::model::TokenUse;
use crate::sessions::Index;

/// Lines from one reply may be interleaved with lines from others.
#[derive(Default)]
pub(super) struct Replies(HashMap<Box<str>, Reply>);

/// Information already recorded for a reply. Usage and the model name may appear on different
/// lines.
#[derive(Clone, Copy)]
struct Reply {
    /// The turn where the reply first appears. Usage reported after the user interjects still
    /// counts toward this turn.
    turn: usize,
    charged: Option<TokenUse>,
    /// The index in `info.models`.
    model: Option<usize>,
}

/// Claude tracks newly cached input separately from input read from the cache.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Usage {
    input_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_read_input_tokens: u64,
    output_tokens: u64,
}

impl Replies {
    /// Replaces a reply's previous usage with its latest figures. If the model name appears later,
    /// attributes previously recorded usage to that model too.
    pub(super) fn note(&mut self, message: &Message, index: &mut Index) {
        let id = message.id.as_ref().filter(|id| !id.0.is_empty());
        let known = id.and_then(|id| self.0.get(&*id.0)).copied();
        let known = known.unwrap_or(Reply {
            turn: index.turns.len().saturating_sub(1),
            charged: None,
            model: None,
        });
        let model = known.model.or_else(|| {
            let name = crate::redact::mask(&message.model.as_ref()?.0);
            index.info.models.iter().position(|m| m.name == name)
        });
        let usage = match message
            .usage
            .map(|raw| serde_json::from_str::<Usage>(raw.get()))
        {
            Some(Ok(usage)) => Some(TokenUse {
                input: usage
                    .input_tokens
                    .saturating_add(usage.cache_creation_input_tokens),
                cached: usage.cache_read_input_tokens,
                output: usage.output_tokens,
                thinking: None,
            }),
            Some(Err(_)) => {
                index.damaged += 1;
                None
            }
            None => None,
        };
        let old = known.charged.unwrap_or_default();
        if let Some(current) = usage {
            index.ensure_turn(index.last);
            index.charge(known.turn, old, current);
            index.context(current.size(), None);
        }
        let charged = usage.or(known.charged);
        if let (Some(model), Some(current)) = (model, charged) {
            // When the model name first appears, this reply hasn't yet counted toward that model's
            // usage.
            let counted = known.model.map_or_else(TokenUse::default, |_| old);
            index.info.models[model]
                .tokens
                .get_or_insert_default()
                .replace(counted, current);
        }
        if let Some(id) = id {
            let reply = Reply {
                charged,
                model,
                ..known
            };
            self.0.insert(id.as_ref().into(), reply);
        }
    }
}
