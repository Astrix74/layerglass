//! Timeline search checks short messages and titles directly in the index. It reads long messages
//! and replies by location, one at a time, without scanning command output.

use super::{Records, Session};
use crate::Error;
use crate::model::{PartKind, SessionMatch, StepFilter, StepKind};
use crate::redact::mask;
use crate::sessions::envelope::Envelope;
use crate::sessions::index::{Step, Turn, kept};

/// Maximum number of matching steps listed per group. Expanding the whole group reveals the rest.
const LISTED: usize = 200;

impl Session {
    /// Returns groups where a step matching `filter` contains the query in its title or reply. Also
    /// searches user messages when showing all steps, but excludes them when filtering by kind.
    /// Returns no results if the log is no longer valid or `stopped` is true.
    pub fn search(
        &self,
        query: &str,
        filter: StepFilter,
        stopped: &dyn Fn() -> bool,
    ) -> Vec<SessionMatch> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        self.matches(&query.to_lowercase(), filter, stopped)
            .unwrap_or_default()
    }

    /// Opens the log once per query and collects matching groups and steps in timeline order.
    fn matches(
        &self,
        query: &str,
        filter: StepFilter,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Vec<SessionMatch>, Error> {
        let file = self.reopened()?;
        let mut found = Vec::new();
        for (number, turn) in self.index.turns.iter().enumerate() {
            if stopped() {
                return Ok(Vec::new());
            }
            let words = filter == StepFilter::All
                && turn.speaker.is_user()
                && self.matches_words(&file, turn, query)?;
            let mut steps = Vec::new();
            for (relative, step) in self.index.steps_of(number).iter().enumerate() {
                if stopped() {
                    return Ok(Vec::new());
                }
                if steps.len() == LISTED {
                    break;
                }
                if kept(step, filter)
                    && (self.step_title(step).to_lowercase().contains(query)
                        || (step.kind == StepKind::Reply
                            && self.matches_reply(&file, step, query)?))
                {
                    steps.push(self.step(turn.first_step + relative, number, step));
                }
            }
            if words || !steps.is_empty() {
                found.push(SessionMatch {
                    turn: number as u32,
                    words,
                    steps,
                });
            }
        }
        // The last record can be long enough for the query to change while we read it.
        Ok(if stopped() { Vec::new() } else { found })
    }

    /// Searches full user messages regardless of the interface's display limit.
    fn matches_words(&self, file: &Records<'_>, turn: &Turn, query: &str) -> Result<bool, Error> {
        if !turn.shortened {
            return Ok(mask(&turn.text).to_lowercase().contains(query));
        }
        let (at, block) = turn.at.ok_or_else(|| self.unreadable())?;
        let line = file.one(at).ok_or_else(|| self.unreadable())?;
        let words = self
            .format
            .words(&line, block)
            .ok_or_else(|| self.unreadable())?;
        let words = Envelope::parse(turn.speaker, &words).map_or(words, |message| message.words());
        Ok(mask(&words).to_lowercase().contains(query))
    }

    /// Searches only reply text addressed to the user. Excludes reasoning, commands, and other
    /// tools' arguments on the same line.
    fn matches_reply(&self, file: &Records<'_>, step: &Step, query: &str) -> Result<bool, Error> {
        if !step.shortened {
            return Ok(mask(&step.title).to_lowercase().contains(query));
        }
        let call = file.one(step.call).ok_or_else(|| self.unreadable())?;
        Ok(self
            .format
            .parts(step, &call, None)
            .into_iter()
            .any(|part| {
                part.kind == PartKind::Prose && mask(&part.text).to_lowercase().contains(query)
            }))
    }
}
