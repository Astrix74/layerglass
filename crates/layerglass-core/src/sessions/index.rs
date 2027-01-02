//! The index keeps summaries and source locations for each turn and step. It reads the full text on
//! expansion. Each summary has a length limit, so index size grows with the record count.

use std::collections::{BTreeMap, HashMap};

use std::hash::{DefaultHasher, Hash, Hasher};

use super::{command, envelope::Envelope, excerpt, speaker as origin};
use crate::model::{
    ModelUse, SessionCounts, SessionInfo, Speaker, StepFilter, StepKind, StepStatus, StepTally,
};
use crate::redact::mask;

/// The record's byte range in the original file or row key in this database copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Span {
    Line { at: u64, len: u32 },
    Row(i64),
}

/// A message and the steps from `first_step` up to the next message.
pub(crate) struct Turn {
    pub speaker: Speaker,
    /// A task assigned by another agent. It spans the whole session, so it can serve as the title.
    pub task: bool,
    /// Identifies a nonempty user message before truncation. Used only to check whether the
    /// original group number still points to the same message.
    pub input: Option<u64>,
    pub time: Option<i64>,
    /// The opening excerpt before masking secrets.
    pub text: Box<str>,
    pub fragments: Vec<crate::model::MessageFragment>,
    pub shortened: bool,
    /// The record and block index of this message. Set to `None` if the session starts before
    /// anyone speaks.
    pub at: Option<(Span, usize)>,
    pub first_step: usize,
    pub tokens: Option<crate::model::TokenUse>,
    pub duration: Option<u64>,
}

impl Turn {
    /// Indicates whether this message explains what the session is about. The list stops reading at
    /// the first such message and uses it for the title.
    pub(crate) fn names_session(&self) -> bool {
        (self.speaker.is_user() || self.task) && !self.text.is_empty()
    }
}

/// A single step.
pub(crate) struct Step {
    pub kind: StepKind,
    pub tool: Box<str>,
    /// Title excerpt before general masking. Commands naming credential files use an outline.
    pub title: Box<str>,
    /// The reply exceeds the length retained in the index, so searches need to reread it.
    pub shortened: bool,
    /// When a line contains several text blocks, expansion and search use only the block for this
    /// step.
    pub block: usize,
    pub time: Option<i64>,
    pub duration: Option<u64>,
    pub status: StepStatus,
    pub exit_code: Option<i32>,
    /// Counts of lines added and deleted.
    pub lines: Option<(u32, u32)>,
    /// The number of files changed.
    pub files: u32,
    pub has_content: bool,
    /// The tool's ID for the subagent session.
    pub child: Option<Box<str>>,
    /// The ID the tool assigns to this call, used to locate it within a line.
    pub call_id: Box<str>,
    pub call: Span,
    pub result: Option<Span>,
    /// Hook, background task, or subagent records associated with the action.
    pub related: Vec<Span>,
    /// A supplemental record for local viewing only. It mustn't add to the material used for
    /// review.
    pub display_only: bool,
    pub sensitive: bool,
    pub used: Vec<(crate::model::UsedKind, Box<str>)>,
}

impl Step {
    /// Creates a step as it starts. The caller fills in the remaining fields.
    pub(crate) fn new(kind: StepKind, title: &str, time: Option<i64>, call: Span) -> Self {
        // Commands appear in titles and search. Arguments may contain data written to credential
        // files.
        let outline = (kind == StepKind::Command)
            .then(|| command::outline(title))
            .flatten();
        Self {
            kind,
            tool: "".into(),
            shortened: title.trim().len() > excerpt::KEPT,
            title: excerpt::keep(outline.as_deref().unwrap_or(title)),
            block: 0,
            time,
            duration: None,
            status: StepStatus::Done,
            exit_code: None,
            lines: None,
            files: 0,
            has_content: false,
            child: None,
            call_id: "".into(),
            call,
            result: None,
            related: Vec::new(),
            display_only: false,
            sensitive: outline.is_some(),
            used: Vec::new(),
        }
    }

    /// Locates the call, result, and associated records.
    pub(crate) fn places(&self) -> impl Iterator<Item = Span> + '_ {
        let related = self.related.iter().copied();
        [Some(self.call), self.result]
            .into_iter()
            .flatten()
            .chain(related)
    }
}

/// Changes to one file during this session.
#[derive(Default)]
pub(crate) struct File {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub created: bool,
    pub deleted: bool,
    pub steps: Vec<u32>,
}

/// What a single change did to one file.
#[derive(Default)]
pub(crate) struct Change {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub created: bool,
    pub deleted: bool,
}

/// A rule the record explicitly identifies as loaded.
pub(crate) struct Rule {
    pub path: String,
    pub time: Option<i64>,
    pub at: Span,
    /// The content combines several files.
    pub combined: bool,
}

/// The complete index for one session.
#[derive(Default)]
pub(crate) struct Index {
    pub info: SessionInfo,
    pub folder: Option<String>,
    pub version: Option<String>,
    pub branch: Option<String>,
    /// The name the tool saved in the records. The last one takes precedence.
    pub title: Option<String>,
    pub model: Option<Box<str>>,
    /// The model specified in the latest request. A read limited to the end of the file may miss an
    /// earlier model change.
    pub requested: Option<Box<str>>,
    /// The first group and step of the current round.
    pub round: (usize, usize),
    pub started: Option<i64>,
    pub last: Option<i64>,
    pub turns: Vec<Turn>,
    pub steps: Vec<Step>,
    pub files: Vec<File>,
    pub rules: Vec<Rule>,
    /// Unrecognized record types and their counts.
    pub unknown: BTreeMap<String, u32>,
    pub damaged: u32,
    /// Calls still awaiting results.
    waiting: HashMap<Box<str>, usize>,
    /// Maps each path to its position in `files`.
    by_path: HashMap<String, usize>,
}

impl Index {
    /// Records a timestamp to track the start and end of the session.
    pub(crate) fn seen(&mut self, time: Option<i64>) {
        if time.is_some() {
            self.started = self.started.or(time);
            self.last = self.last.max(time);
        }
    }

    /// Starts a new group of steps.
    pub(crate) fn turn(&mut self, speaker: Speaker, text: &str, time: Option<i64>, at: Span) {
        self.turn_at(speaker, text, time, at, 0);
    }

    /// Also records the block index of each reply when a record contains several replies.
    pub(crate) fn turn_at(
        &mut self,
        speaker: Speaker,
        text: &str,
        time: Option<i64>,
        at: Span,
        block: usize,
    ) {
        let envelope = Envelope::parse(speaker, text);
        let speaker = if matches!(speaker, Speaker::User | Speaker::Interjection)
            && envelope.is_none()
            && Envelope::unreadable(text)
        {
            Speaker::Unknown
        } else {
            speaker
        };
        let words = envelope.as_ref().map(Envelope::words);
        let agent = speaker == Speaker::Agent;
        let task = agent && origin::task(text).is_some();
        let text = match words.as_deref() {
            Some(words) => words,
            None if agent => origin::written(text),
            None => text,
        };
        let kept = excerpt::keep(text);
        let input = (speaker.is_user() && !kept.is_empty()).then(|| {
            let mut hash = DefaultHasher::new();
            (speaker, time, text).hash(&mut hash);
            hash.finish()
        });
        let (fragments, cut) = envelope.map(Envelope::preview).unwrap_or_default();
        self.turns.push(Turn {
            input,
            speaker,
            task,
            time,
            shortened: cut || text.trim().len() > excerpt::KEPT,
            text: kept,
            fragments,
            at: Some((at, block)),
            first_step: self.steps.len(),
            tokens: None,
            duration: None,
        });
    }

    /// Adds a step and returns its index. Creates a group without text first if steps precede the
    /// first message.
    pub(crate) fn step(&mut self, step: Step) -> usize {
        self.ensure_turn(step.time);
        let number = self.steps.len();
        if step.kind == StepKind::Interruption {
            self.info.interruptions = self.info.interruptions.saturating_add(1);
        }
        if step.status == StepStatus::Unfinished && !step.call_id.is_empty() {
            self.waiting.insert(step.call_id.clone(), number);
        }
        self.steps.push(step);
        number
    }

    /// Opening steps and usage need a group even before the first input.
    pub(crate) fn ensure_turn(&mut self, time: Option<i64>) {
        if self.turns.is_empty() {
            self.turns.push(Turn {
                speaker: Speaker::Automatic,
                task: false,
                input: None,
                time,
                text: "".into(),
                fragments: Vec::new(),
                shortened: false,
                at: None,
                first_step: 0,
                tokens: None,
                duration: None,
            });
        }
    }

    /// Returns the step index when the call with ID `call_id` receives a result. The result can
    /// arrive after the user interjects.
    pub(crate) fn finished(&mut self, call_id: &str) -> Option<usize> {
        self.waiting.remove(call_id)
    }

    /// Returns the index of the step for the agent whose session is `child`.
    pub(crate) fn agent(&self, child: &str) -> Option<usize> {
        let of_agent = |step: &Step| step.child.as_deref() == Some(child);
        self.steps.iter().rposition(of_agent)
    }

    /// Takes the step of an agent back to unfinished because the agent got new work.
    pub(crate) fn reopen(&mut self, child: &str) {
        if let Some(number) = self.agent(child) {
            let step = &mut self.steps[number];
            step.status = StepStatus::Unfinished;
            step.duration = None;
            self.waiting.insert(child.into(), number);
        }
    }

    /// Adds a step when the model changes. The first model doesn't count as a change.
    pub(crate) fn model(&mut self, name: &str, time: Option<i64>, at: Span) {
        if name.is_empty() || self.model.as_deref() == Some(name) {
            return;
        }
        let shown = mask(name);
        if !self.info.models.iter().any(|known| known.name == shown) {
            self.info.models.push(ModelUse {
                name: shown,
                tokens: None,
            });
        }
        if self.model.replace(name.into()).is_some() {
            self.step(Step::new(StepKind::ModelChange, name, time, at));
        }
    }

    /// Records a file change in step `step` and adds the line counts to that step's totals.
    pub(crate) fn change(&mut self, step: usize, change: Change) {
        self.steps[step].sensitive |=
            crate::sources::text::sensitive(std::path::Path::new(&change.path));
        self.info.added = self.info.added.saturating_add(change.added);
        self.info.removed = self.info.removed.saturating_add(change.removed);
        let lines = self.steps[step].lines.get_or_insert((0, 0));
        lines.0 = lines.0.saturating_add(change.added);
        lines.1 = lines.1.saturating_add(change.removed);
        let at = *self.by_path.entry(change.path.clone()).or_insert_with(|| {
            self.files.push(File {
                path: change.path,
                created: change.created,
                ..File::default()
            });
            self.files.len() - 1
        });
        let file = &mut self.files[at];
        file.added = file.added.saturating_add(change.added);
        file.removed = file.removed.saturating_add(change.removed);
        file.deleted = change.deleted;
        let step = step as u32;
        if file.steps.last() != Some(&step) {
            file.steps.push(step);
            self.steps[step as usize].files += 1;
        }
    }

    /// The tool may reload the same rule after context compaction. Both the timestamp and content
    /// come from the latest load.
    pub(crate) fn rule(&mut self, path: &str, combined: bool, time: Option<i64>, at: Span) {
        if let Some(known) = self.rules.iter_mut().find(|rule| rule.path == path) {
            known.at = at;
            known.time = time;
            known.combined = combined;
            return;
        }
        self.rules.push(Rule {
            path: path.to_owned(),
            time,
            at,
            combined,
        });
    }

    /// Records an unrecognized record type.
    pub(crate) fn unknown(&mut self, kind: &str) {
        *self
            .unknown
            .entry(excerpt::line(&mask(kind), 60))
            .or_default() += 1;
    }

    /// Returns the steps in group `turn`.
    pub(crate) fn steps_of(&self, turn: usize) -> &[Step] {
        let Some(start) = self.turns.get(turn).map(|t| t.first_step) else {
            return &[];
        };
        let end = self
            .turns
            .get(turn + 1)
            .map_or(self.steps.len(), |next| next.first_step);
        &self.steps[start..end]
    }

    /// Returns the group that contains step `step`.
    pub(crate) fn turn_of(&self, step: usize) -> usize {
        self.turns
            .partition_point(|turn| turn.first_step <= step)
            .saturating_sub(1)
    }

    /// Counts for the entire session.
    pub(crate) fn counts(&self) -> SessionCounts {
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let operations = || self.steps.iter().filter(|step| step.kind.is_operation());
        SessionCounts {
            messages: count(self.turns.iter().filter(|t| t.speaker.is_user()).count()),
            operations: count(operations().count()),
            failures: count(operations().filter(|s| failed(s)).count()),
            changed_files: count(self.files.len()),
        }
    }
}

/// Lists each setting used in the session once, in order of first appearance.
pub(crate) fn remember(values: &mut Vec<String>, value: &str) {
    if !value.trim().is_empty() && !values.iter().any(|known| known == value) {
        let shown = mask(value);
        if !values.contains(&shown) {
            values.push(shown);
        }
    }
}

/// Indicates whether the interface marks a step as failed. Denials and interruptions by the user
/// don't count as failures.
fn failed(step: &Step) -> bool {
    step.status == StepStatus::Failed
}

/// Indicates whether to show this step under `filter`, consistent with the corresponding count in
/// `tally`.
pub(crate) fn kept(step: &Step, filter: StepFilter) -> bool {
    match filter {
        StepFilter::All => true,
        StepFilter::Thinking => step.kind == StepKind::Thinking,
        StepFilter::Edits => step.kind == StepKind::Edit,
        StepFilter::Commands => step.kind == StepKind::Command,
        StepFilter::Failures => step.kind.is_operation() && failed(step),
    }
}

/// Counts the steps of each kind in a group.
pub(crate) fn tally(steps: &[Step]) -> StepTally {
    let mut out = StepTally::default();
    for step in steps {
        let slot = match step.kind {
            StepKind::Thinking => &mut out.thinking,
            StepKind::Reply => &mut out.replies,
            StepKind::Read => &mut out.reads,
            StepKind::Search => &mut out.searches,
            StepKind::Edit => &mut out.edits,
            StepKind::Command => &mut out.commands,
            StepKind::Web => &mut out.web,
            StepKind::Mcp => &mut out.mcp,
            StepKind::Subagent => &mut out.subagents,
            StepKind::Other => &mut out.other,
            StepKind::Compaction
            | StepKind::ModelChange
            | StepKind::Interruption
            | StepKind::ServiceError
            | StepKind::Hook
            | StepKind::Notice => continue,
        };
        *slot += 1;
        out.failures += u32::from(kept(step, StepFilter::Failures));
    }
    out
}
