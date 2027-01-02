//! Retrieves messages, steps, and rules by index location, masks secrets, and compares loaded rules
//! with files on disk.

use super::{Records, Session};
use crate::Error;
use crate::model::{PartKind, RuleNow, SessionRule, Speaker, StepKind, StepPart};
use crate::redact::{MASK, mask};
use crate::sessions::index::Rule;
use crate::sessions::{Part, Span, Step, command, envelope::Envelope, excerpt, speaker};
use crate::sources::text;
use std::path::Path;

/// Bytes to read when a step first expands. The limit rises to `WHOLE` when the user requests the
/// full text.
const FIRST: usize = 32 * 1024;
const WHOLE: usize = 4 * 1024 * 1024;

impl Session {
    /// Compares rules the log identifies as loaded with the current files on disk.
    pub fn rules(&self) -> Vec<SessionRule> {
        let file = self.reopened().ok();
        self.index
            .rules
            .iter()
            .enumerate()
            .map(|(number, rule)| SessionRule {
                number: number as u32,
                path: self.place(&rule.path),
                time: rule.time,
                now: self.now(rule, file.as_ref()),
            })
            .collect()
    }

    /// How the rule compares with its version at the time of the session.
    fn now(&self, rule: &Rule, file: Option<&Records<'_>>) -> RuleNow {
        if rule.combined {
            return RuleNow::Combined;
        }
        let read = text::read(Path::new(&rule.path));
        if read.state != crate::model::FileState::Text {
            return RuleNow::Missing;
        }
        let then = file
            .and_then(|file| file.one(rule.at))
            .and_then(|line| self.format.rule(&line, &rule.path));
        if then.is_some_and(|then| then.trim() == read.text.trim()) {
            RuleNow::Same
        } else {
            RuleNow::Changed
        }
    }

    /// Returns rule `number` as recorded at its most recent load.
    pub fn rule_text(&self, number: u32) -> Result<StepPart, Error> {
        let rule = self.index.rules.get(number as usize);
        let rule = rule.ok_or_else(|| self.unreadable())?;
        let line = self.line(rule.at)?;
        let text = self.format.rule(&line, &rule.path);
        Ok(part(
            PartKind::Output,
            None,
            &text.ok_or_else(|| self.unreadable())?,
            WHOLE,
        ))
    }

    /// Reviews include requests, annotations, and answers with their questions for context.
    /// Selected reply text stays out of the user's words.
    pub fn words(&self, turn: u32) -> Result<String, Error> {
        Ok(self.read_message(turn, false)?.text)
    }

    /// Returns message `turn`. If it exceeds `WHOLE`, returns only the beginning and marks it as
    /// truncated.
    pub fn message(&self, turn: u32) -> Result<StepPart, Error> {
        self.read_message(turn, true)
    }

    /// The detail pane and copied text retain quotes. Reviews omit context added by the client.
    fn read_message(&self, turn: u32, with_context: bool) -> Result<StepPart, Error> {
        let turn = self
            .index
            .turns
            .get(turn as usize)
            .ok_or_else(|| self.unreadable())?;
        let words = match turn.at {
            Some((at, block)) => self.format.words(&self.line(at)?, block),
            None => None,
        };
        let raw = words.unwrap_or_default();
        let text = match Envelope::parse(turn.speaker, &raw) {
            Some(message) if with_context => message.display(),
            Some(message) => message.words(),
            None if !with_context && Envelope::unreadable(&raw) => String::new(),
            None if turn.speaker == Speaker::Agent => speaker::written(&raw).to_owned(),
            None => raw,
        };
        Ok(part(PartKind::Prose, None, &text, WHOLE))
    }

    /// Expands step `number`. Each part is capped at `FIRST` bytes by default or `WHOLE` when
    /// `whole` is true.
    pub fn parts(&self, number: u32, whole: bool) -> Result<Vec<StepPart>, Error> {
        let step = self.index.steps.get(number as usize);
        let step = step.ok_or_else(|| self.unreadable())?;
        let records = self.reopened()?;
        let (call, result) = self.operation(&records, step)?;
        let limit = if whole { WHOLE } else { FIRST };
        let parts = self.format.parts(step, &call, result.as_deref());
        let private = step.private(&parts);
        Ok(self.shown_parts(parts, private, limit))
    }

    /// Reads the call and optional result once for this step from the source shared by the batch.
    pub(super) fn operation(
        &self,
        records: &Records<'_>,
        step: &Step,
    ) -> Result<(String, Option<String>), Error> {
        let read = |at| records.one(at).ok_or_else(|| self.unreadable());
        Ok((read(step.call)?, step.result.map(read).transpose()?))
    }

    /// Applies the same masking to the body and preview. The `private` flag means the step touched
    /// a credential file. Diffs with filenames are still checked individually.
    pub(super) fn shown_parts(
        &self,
        parts: Vec<Part>,
        private: bool,
        limit: usize,
    ) -> Vec<StepPart> {
        parts
            .into_iter()
            .map(|found| {
                let hidden = found.holds_credentials().unwrap_or(private);
                let outline = (hidden && found.kind == PartKind::Command)
                    .then(|| command::outline(&found.text))
                    .flatten();
                let text = match &outline {
                    Some(outline) => outline,
                    None if hidden => MASK,
                    None => &found.text,
                };
                let file = found.file.map(|file| self.place(&file));
                let mut shown = part(found.kind, file, text, limit);
                shown.shortened |= found.shortened;
                shown
            })
            .collect()
    }

    /// Reads one line. Refuses to read if the file has been replaced since the last read because
    /// the positions no longer match.
    pub(super) fn line(&self, at: Span) -> Result<String, Error> {
        self.reopened()?.one(at).ok_or_else(|| self.unreadable())
    }
}

/// Masks secrets and limits the length. Reads extra text before masking to catch secrets that span
/// the cutoff.
fn part(kind: PartKind, file: Option<String>, text: &str, limit: usize) -> StepPart {
    let read = limit.saturating_add(8 * 1024);
    let cut = text.len() > read;
    let masked = mask(&excerpt::before_mask(text, read));
    let (text, shortened) = excerpt::start(&masked, limit);
    StepPart {
        kind,
        file,
        text: text.to_owned(),
        shortened: shortened || cut,
    }
}

impl Step {
    /// Checks whether this step touched a credential file. If so, hides output in the body,
    /// preview, facts, and any hooks the step triggered. Checks the title, full arguments, and
    /// changed files. A filename in an ordinary reply doesn't count as a read.
    pub(super) fn private(&self, parts: &[Part]) -> bool {
        let titled = match self.kind {
            StepKind::Command | StepKind::Search => text::names_sensitive(&self.title),
            StepKind::Read | StepKind::Edit => {
                text::sensitive(Path::new(&*self.title)) || text::names_sensitive(&self.title)
            }
            _ => false,
        };
        let part = |p: &Part| {
            p.holds_credentials() == Some(true)
                || (matches!(p.kind, PartKind::Command | PartKind::Input)
                    && text::names_sensitive(&p.text))
        };
        self.sensitive || titled || parts.iter().any(part)
    }
}
