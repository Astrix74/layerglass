//! Retrieves the summary, timeline, and changed files from the session index for grouping and
//! pagination in the interface.

use super::Session;
use crate::fs::paths;
use crate::model::{
    SessionCounts, SessionFile, SessionInfo, SessionStep, SessionSummary, SessionTurn, StepFilter,
    StepKind,
};
use crate::redact::mask;
use crate::sessions::index::{Step, kept, tally};
use crate::sessions::{envelope::Envelope, excerpt};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

/// Character budget for list and step titles, excluding any trailing ellipsis.
const TITLE: usize = 160;
/// Maximum characters initially shown for a message in the timeline.
const WORDS: usize = 600;

impl Session {
    /// The same ID the list uses.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// One row in the list.
    pub fn summary(&self) -> SessionSummary {
        let index = &self.index;
        // Use the index after a complete read. Until then, records at the end are more recent than
        // those at the start.
        let ending = (!self.complete).then_some(&self.ending);
        let version = ending.and_then(|end| end.version.as_ref());
        let branch = ending.and_then(|end| end.branch.as_ref());
        let model = ending.and_then(|end| end.model.as_ref());
        let known = index.model.as_ref().or(index.requested.as_ref());
        let model = model.or(known.filter(|_| ending.is_none_or(|end| !end.gap)));
        // Mask before truncating so a partial secret won't escape detection.
        let title = self.source.title(self.found.title.as_deref());
        let title = title
            .or(index.title.as_deref())
            .filter(|name| !Envelope::template_title(name))
            .map(mask)
            .or_else(|| {
                let words = self.purpose();
                let words = words.or_else(|| {
                    let first = &*index.turns.first()?.text;
                    (!Envelope::template_title(first)).then_some(first)
                })?;
                Some(excerpt::paragraph(&mask(words)).to_owned())
            });
        SessionSummary {
            id: self.id.clone(),
            title: excerpt::line(&title.unwrap_or_default(), TITLE),
            folder: self
                .folder()
                .map(|f| self.roots.display(f))
                .unwrap_or_default(),
            started: index.started,
            // During a partial read, check the last few records. Use the file's modification time
            // only if those records also lack a timestamp.
            last_active: if self.complete {
                index.last
            } else {
                let modified = || Some(paths::modified(&self.found.path)? as i64 * 1_000);
                self.ending.last.or_else(modified)
            },
            size: self.source.whole(self.complete),
            version: version.or(index.version.as_ref()).map(|v| mask(v)),
            model: model.map(|m| mask(m)),
            branch: branch.or(index.branch.as_ref()).map(|b| mask(b)),
            subagents: self.children.len() as u32,
            counts: self.complete.then(|| index.counts()),
        }
    }

    /// Counts for the entire session.
    pub fn counts(&self) -> SessionCounts {
        self.index.counts()
    }

    /// Unrecognized record types and their counts.
    pub fn unknown(&self) -> &std::collections::BTreeMap<String, u32> {
        &self.index.unknown
    }

    /// Counts damaged records, including oversized lines and invalid UTF-8 or JSON.
    pub fn damaged(&self) -> u32 {
        self.index.damaged
    }

    /// Lists the group number, timestamp, and full-text identifier of each nonempty user message in
    /// index order. Gaps can still be recorded when the body can't be read.
    pub fn review_inputs(&self) -> impl Iterator<Item = (u32, Option<i64>, u64)> + '_ {
        self.index
            .turns
            .iter()
            .enumerate()
            .filter_map(|(n, turn)| Some((n as u32, turn.time, turn.input?)))
    }

    /// Every group in the timeline.
    pub fn turns(&self) -> Vec<SessionTurn> {
        let index = &self.index;
        (0..index.turns.len())
            .map(|number| {
                let turn = &index.turns[number];
                let steps = index.steps_of(number);
                let masked = mask(&turn.text);
                let (text, cut) = start_chars(&masked, WORDS);
                SessionTurn {
                    number: number as u32,
                    speaker: turn.speaker,
                    time: turn.time,
                    duration: turn.elapsed(steps),
                    text: text.to_owned(),
                    fragments: turn.fragments.clone(),
                    shortened: turn.shortened || cut,
                    reply: steps
                        .iter()
                        .rfind(|step| step.kind == StepKind::Reply)
                        .map(|step| self.step_title(step))
                        .unwrap_or_default(),
                    steps: steps.len() as u32,
                    tally: tally(steps),
                    tokens: turn.tokens.or_else(|| {
                        (index.turns.len() == 1)
                            .then_some(index.info.tokens)
                            .flatten()
                    }),
                }
            })
            .collect()
    }

    /// Returns up to `limit` steps matching `filter` in group `turn`, starting at `from`.
    pub fn steps(&self, turn: u32, filter: StepFilter, from: u32, limit: u32) -> Vec<SessionStep> {
        let turn = turn as usize;
        let first = self.index.turns.get(turn).map_or(0, |t| t.first_step);
        (first..)
            .zip(self.index.steps_of(turn))
            .filter(|(_, step)| kept(step, filter))
            .skip(from as usize)
            .take(limit as usize)
            .map(|(number, step)| self.step(number, turn, step))
            .collect()
    }

    /// Lists every step that changed the file at index `file`. File numbering follows the order in
    /// `files`.
    pub fn file_steps(&self, file: u32) -> Vec<SessionStep> {
        let file = self.index.files.get(file as usize);
        file.into_iter()
            .flat_map(|file| &file.steps)
            .map(|number| {
                let number = *number as usize;
                self.step(
                    number,
                    self.index.turn_of(number),
                    &self.index.steps[number],
                )
            })
            .collect()
    }

    /// A step as shown in the interface.
    pub(super) fn step(&self, number: usize, turn: usize, step: &Step) -> SessionStep {
        SessionStep {
            number: number as u32,
            turn: turn as u32,
            kind: step.kind,
            tool: mask(&step.tool),
            title: self.step_title(step),
            time: step.time,
            duration: step.duration,
            status: step.status,
            exit_code: step.exit_code,
            added: step.lines.map(|l| l.0),
            removed: step.lines.map(|l| l.1),
            files: step.files,
            has_content: step.has_content || step.result.is_some() || !step.related.is_empty(),
            subagent: step
                .child
                .as_deref()
                .and_then(|child| self.children.get(child).cloned()),
            revision: self.revision(step),
        }
    }

    /// Computes a revision from the locations and versions of the call, result, and associated
    /// records. It changes if a subsequent read adds any of them or if any are rewritten.
    fn revision(&self, step: &Step) -> u64 {
        let mut hash = DefaultHasher::new();
        for at in step.places() {
            (at, self.source.version(at)).hash(&mut hash);
        }
        (self.restarts, step.result.is_some()).hash(&mut hash);
        hash.finish()
    }

    /// Contents of the "Session info" tab.
    pub fn info(&self) -> SessionInfo {
        SessionInfo {
            native_id: mask(&self.found.id),
            home: self.roots.display(&self.place.home),
            resume: (!self.child)
                .then(|| self.format.resume(&self.found))
                .and_then(|resume| resume.line(&self.place, self.folder())),
            opened_from: self
                .index
                .info
                .opened_from
                .clone()
                .or_else(|| self.found.client.as_deref().map(mask)),
            ..self.index.summary()
        }
    }

    /// Builds the title used for both expansion and search. Removes the project path and masks
    /// secrets before truncating. Reply titles show only the gist. The detail pane shows the full
    /// text.
    pub(super) fn step_title(&self, step: &Step) -> String {
        let title = mask(&self.shorter(&step.title));
        match step.kind {
            StepKind::Reply => excerpt::line(&excerpt::gist(&title), TITLE),
            _ => excerpt::line(&title, TITLE),
        }
    }

    /// Changed files in order of first modification.
    pub fn files(&self) -> Vec<SessionFile> {
        self.index
            .files
            .iter()
            .map(|file| SessionFile {
                path: self.place(&file.path),
                added: file.added,
                removed: file.removed,
                created: file.created,
                deleted: file.deleted,
                steps: file.steps.clone(),
            })
            .collect()
    }

    /// Shows paths relative to the project for files inside it. Elsewhere, replaces the home folder
    /// with `~`.
    pub(super) fn place(&self, path: &str) -> String {
        let path = Path::new(path);
        match self
            .folder()
            .and_then(|folder| path.strip_prefix(folder).ok())
        {
            Some(inside) if !inside.as_os_str().is_empty() => mask(&inside.to_string_lossy()),
            _ => self.roots.display(path),
        }
    }

    /// Shortens a title using `place` if the entire title is an absolute path.
    fn shorter<'a>(&self, title: &'a str) -> std::borrow::Cow<'a, str> {
        if title.starts_with('/') && !title.contains(['\n', ' ']) {
            return self.place(title).into();
        }
        title.into()
    }
}

/// Takes the first `limit` characters at most, preserving line breaks.
fn start_chars(text: &str, limit: usize) -> (&str, bool) {
    match text.char_indices().nth(limit) {
        Some((at, _)) => (&text[..at], true),
        None => (text, false),
    }
}

/// Reviews use only the original conversation and calls. They exclude extra actions recorded solely
/// in display events.
impl Session {
    /// Selects actions and replies from `turn` for review context. The caller supplies the previous
    /// turn.
    pub fn review_steps(&self, turn: u32) -> Vec<SessionStep> {
        let turn = turn as usize;
        let Some(group) = self.index.turns.get(turn) else {
            return Vec::new();
        };
        self.index
            .steps_of(turn)
            .iter()
            .enumerate()
            .filter(|(_, step)| {
                !step.display_only && (step.kind.is_operation() || step.kind == StepKind::Reply)
            })
            .map(|(n, step)| self.step(group.first_step + n, turn, step))
            .collect()
    }
}
