//! Reads inline results in batches. Neither the index nor search retains this text.

use super::{Records, Session};
use crate::Error;
use crate::model::{PartKind, StepDetails, StepFact, StepKind, StepPreview};
use crate::redact::{MASK, mask};
use crate::sessions::{Step, excerpt};
use crate::sources::text;

const LINE: usize = 200;
const HOOK_OUTPUT: usize = 32 * 1024;

impl Session {
    /// Reads the records for this step and its associated hooks.
    pub fn details(&self, number: u32) -> Result<StepDetails, Error> {
        let step = self
            .index
            .steps
            .get(number as usize)
            .ok_or_else(|| self.unreadable())?;
        let records = self.reopened()?;
        let (call, result) = self.operation(&records, step)?;
        let result = result.as_deref();
        let private = step.private(&self.format.parts(step, &call, result));
        self.facts(&records, step, &call, result, private)
    }

    /// Tool readers only identify fields. All text bound for the interface is masked here. The
    /// `private` flag means this step touched a credential file.
    fn facts(
        &self,
        records: &Records<'_>,
        step: &Step,
        call: &str,
        result: Option<&str>,
        private: bool,
    ) -> Result<StepDetails, Error> {
        let mut related = Vec::new();
        for at in &step.related {
            related.push(records.one(*at).ok_or_else(|| self.unreadable())?);
        }
        let mut details = self.format.details(step, call, result, &related);
        for fact in &mut details.facts {
            match fact {
                StepFact::Folder { path } | StepFact::SavedOutput { path } => {
                    *path = self.place(path)
                }
                StepFact::Purpose { text }
                | StepFact::ExitMeaning { text }
                | StepFact::Http { text, .. } => {
                    *text = if private { MASK.into() } else { mask(text) }
                }
                StepFact::Server { name } | StepFact::Agent { name } | StepFact::Model { name } => {
                    *name = mask(name)
                }
                _ => {}
            }
        }
        for hook in &mut details.hooks {
            hook.event = mask(&hook.event);
            let sensitive = private || text::names_sensitive(&hook.command);
            hook.command = mask(&hook.command);
            hook.output = if sensitive {
                MASK.into()
            } else {
                mask(&excerpt::before_mask(&hook.output, HOOK_OUTPUT))
            };
        }
        Ok(details)
    }

    /// A batch of steps shares one file or database copy.
    pub fn previews(&self, steps: &[u32]) -> Vec<StepPreview> {
        let Ok(records) = self.reopened() else {
            return Vec::new();
        };
        steps
            .iter()
            .filter_map(|&number| {
                let step = self.index.steps.get(number as usize)?;
                let (call, result) = self.operation(&records, step).ok()?;
                let result = result.as_deref();
                let parts = self.format.parts(step, &call, result);
                let private = step.private(&parts);
                let details = self.facts(&records, step, &call, result, private).ok()?;
                // Previews need the total line count and the last line. Skip the length limit used
                // for expanded text.
                let parts = self.shown_parts(parts, private, usize::MAX);
                let hooks = details.hooks.iter().map(|hook| &hook.output);
                let hooks = hooks.filter(|_| step.kind == StepKind::Hook);
                let output = parts.iter().filter(|p| p.kind == PartKind::Output);
                let lines: Vec<_> = output
                    .map(|p| &p.text)
                    .chain(hooks)
                    .flat_map(|text| text.lines())
                    .collect();
                Some(StepPreview {
                    step: number,
                    line: excerpt::line(telling(&lines, step.kind), LINE),
                    lines: lines.len().try_into().unwrap_or(u32::MAX),
                    facts: details.facts,
                })
            })
            .collect()
    }
}

/// Picks the line that best summarizes the result. Uses the last line for commands and the first
/// for everything else. Prefers lines with text and falls back to lines containing only symbols.
fn telling<'a>(lines: &[&'a str], kind: StepKind) -> &'a str {
    let pick = |wanted: &dyn Fn(&str) -> bool| {
        let mut found = lines.iter().copied().filter(|line| wanted(line));
        if kind == StepKind::Command {
            found.next_back()
        } else {
            found.next()
        }
    };
    pick(&|line| line.contains(char::is_alphanumeric) || line.contains(MASK))
        .or_else(|| pick(&|line| !line.trim().is_empty()))
        .unwrap_or_default()
}
