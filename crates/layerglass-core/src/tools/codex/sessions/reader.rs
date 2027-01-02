//! Reads Codex records line by line to identify who spoke, what happened and how each step turned
//! out.

use std::path::Path;

use serde_json::value::RawValue;

use super::content::{self, Item, Receiver};
use super::info::{self, Totals};
use super::legacy::History;
use super::records::{Event, Meta, Row, Turn, World};
use super::shell::Commands;
use crate::model::{Speaker, StepKind, StepStatus};
use crate::sessions::{Decoder, Index, Span, Step, excerpt, index::Change, speaker, time};

/// Interprets records one line at a time.
pub(super) struct Reader {
    child: bool,
    /// Whether the reader has already read the session metadata. Subagent files also contain the
    /// parent's metadata, which the reader must ignore.
    started: bool,
    /// The first ordinal that belongs to this session.
    own_from: u64,
    /// A fork shows inherited messages, but the parent session accounts for their usage.
    usage_from: u64,
    totals: Totals,
    history: History,
    commands: Commands,
    /// Older messages lack a turn ID and use the ID from the start event.
    current_turn: String,
    /// The turn containing the user's latest message. Another message in the same turn counts as an
    /// interruption.
    asked_in: String,
}

impl Reader {
    /// Starts reading from the beginning. `child` indicates a subagent session.
    pub(super) fn new(child: bool) -> Self {
        Self {
            child,
            started: false,
            own_from: 0,
            usage_from: 0,
            totals: Totals::default(),
            history: History::default(),
            commands: Commands::default(),
            current_turn: String::new(),
            asked_in: String::new(),
        }
    }
}

impl Decoder for Reader {
    /// Skips inherited subagent history by ordinal. Forks keep inherited messages but count only
    /// new usage.
    fn line(&mut self, line: &str, at: Span, index: &mut Index) {
        let Ok(row) = serde_json::from_str::<Row>(line) else {
            index.damaged += 1;
            return;
        };
        let when = row.timestamp.as_ref().and_then(|t| time::parse(&t.0));
        let Some(payload) = row.payload.map(RawValue::get) else {
            index.unknown(row.kind.as_ref());
            return;
        };
        if row.kind.as_ref() == "session_meta" {
            if !self.started
                && let Ok(meta) = serde_json::from_str::<Meta>(payload)
            {
                self.started = true;
                self.own_from = meta.subagent_history_start_ordinal.unwrap_or(0);
                self.usage_from = meta.forked_from_ordinal_exclusive.unwrap_or(0);
                info::about(&meta, index);
                self.history = meta.history_mode;
                index.info.native_id = meta.id;
                index.folder = Some(meta.cwd);
                index.version = meta.cli_version;
                index.branch = meta.git.and_then(|git| git.branch);
                index.seen(when);
            }
            return;
        }
        if row.ordinal.is_some_and(|ordinal| ordinal < self.own_from) {
            return;
        }
        index.seen(when);
        match row.kind.as_ref() {
            "event_msg" => match serde_json::from_str::<Event>(payload) {
                Ok(event) if event.kind.as_ref() == "token_count" => {
                    if let Some(info) = event.info {
                        let inherited = row.ordinal.is_some_and(|n| n < self.usage_from);
                        self.totals.note(info, inherited, index);
                    }
                }
                Ok(event) => self.event(&event, payload, when, at, index),
                Err(_) => index.damaged += 1,
            },
            "turn_context" => match serde_json::from_str::<Turn>(payload) {
                Ok(turn) => info::settings(&turn, when, at, index),
                Err(_) => index.damaged += 1,
            },
            "world_state" => {
                if let Ok(world) = serde_json::from_str::<World>(payload)
                    && let Some(rules) = world.state.agents_md.filter(|r| !r.text.is_empty())
                {
                    let folder = rules.directory.or_else(|| index.folder.clone());
                    let path = Path::new(&folder.unwrap_or_default()).join("AGENTS.md");
                    index.rule(&path.to_string_lossy(), true, when, at);
                }
            }
            "response_item" if self.history == History::Legacy => {
                self.commands.read(payload, when, at, index);
            }
            "token_usage_record" if row.ordinal.is_none_or(|n| n >= self.usage_from) => {
                self.totals.response(payload, index)
            }
            // Completion events on the timeline already cover the raw model stream, compaction
            // snapshots and agent routing.
            "response_item"
            | "compacted"
            | "token_usage_record"
            | "inter_agent_communication_metadata" => {}
            kind => index.unknown(kind),
        }
    }
}

impl Reader {
    /// Processes a Codex event for the timeline, including interruptions and service errors. Usage
    /// is counted separately.
    fn event(
        &mut self,
        event: &Event,
        payload: &str,
        when: Option<i64>,
        at: Span,
        index: &mut Index,
    ) {
        let item = match event.kind.as_ref() {
            "task_started" | "turn_started" => {
                self.commands = Commands::default();
                self.current_turn = event.turn_id.clone().unwrap_or_default();
                index.round();
                return;
            }
            "thread_settings_applied" => {
                let value = crate::sessions::facts::json(payload);
                let settings = value.get("thread_settings").unwrap_or(&value);
                if let Ok(turn) = serde_json::from_value::<Turn>(settings.clone()) {
                    info::settings(&turn, when, at, index);
                }
                if let Some(provider) = settings["model_provider_id"].as_str() {
                    index.info.provider = Some(crate::redact::mask(provider));
                }
                return;
            }
            "warning" | "deprecation_notice" | "thread_rolled_back" | "thread_goal_updated" => {
                let value = crate::sessions::facts::json(payload);
                let text = event
                    .message
                    .as_deref()
                    .or(value["summary"].as_str())
                    .or(value["goal"]["objective"].as_str())
                    .unwrap_or(event.kind.as_ref());
                crate::sessions::message::prose(index, StepKind::Notice, text, when, at, 0);
                return;
            }
            "item_completed" => {
                let Some(item) = event.item else {
                    index.damaged += 1;
                    return;
                };
                match serde_json::from_str::<Item>(item.get()) {
                    Ok(item) if self.history.completed(&item) => Some(item),
                    Ok(_) => None,
                    Err(_) => {
                        index.unknown(&content::kind(item.get()));
                        None
                    }
                }
            }
            "turn_aborted" => {
                index.worked(crate::sessions::facts::json(payload)["duration_ms"].as_u64());
                self.current_turn.clear();
                index.step(Step::new(StepKind::Interruption, "", when, at));
                return;
            }
            "error" | "stream_error" => {
                let title = event.message.as_deref().unwrap_or_default();
                index.step(Step::new(StepKind::ServiceError, title, when, at));
                return;
            }
            "task_complete" | "turn_complete" => {
                index.worked(crate::sessions::facts::json(payload)["duration_ms"].as_u64());
                self.current_turn.clear();
                if let Some(error) = &event.error {
                    let title = error.message.as_deref().unwrap_or_default();
                    index.step(Step::new(StepKind::ServiceError, title, when, at));
                }
                return;
            }
            "user_message"
            | "agent_message"
            | "agent_reasoning"
            | "agent_reasoning_raw_content"
            | "exec_command_end"
            | "patch_apply_end"
            | "mcp_tool_call_end"
            | "web_search_end"
            | "image_generation_end"
            | "sub_agent_activity"
            | "context_compacted" => {
                let item = self.history.event(event, payload);
                if item.is_none() && self.history != History::Paginated {
                    index.damaged += 1;
                }
                item
            }
            // A reply lists the findings of a review. Codex keeps the other record for approvals.
            "entered_review_mode" | "exited_review_mode" | "raw_response_completed" => None,
            kind => {
                index.unknown(kind);
                None
            }
        };
        if let Some(item) = item {
            index.damaged += u32::from(item.is_incomplete());
            if item.sender().is_some() || matches!(item, Item::UserMessage { .. }) {
                self.message(&item, event, when, at, index);
            } else {
                self.item(item, event, when, at, index);
            }
        }
    }

    /// A message from the user, another agent, a schedule or a hook. In a subagent session, the
    /// parent agent writes what looks like a user message.
    fn message(
        &mut self,
        item: &Item,
        event: &Event,
        when: Option<i64>,
        at: Span,
        index: &mut Index,
    ) {
        let words = item.words();
        let turn = event.turn_id.as_deref().unwrap_or(&self.current_turn);
        let during = !turn.is_empty() && self.asked_in == turn;
        let who = item.sender().or_else(|| speaker::of(&words));
        let who = who.unwrap_or(match (self.child, during) {
            (true, _) => Speaker::Agent,
            (false, true) => Speaker::Interjection,
            (false, false) => Speaker::User,
        });
        self.asked_in = turn.to_owned();
        index.turn(who, &words, when, at);
    }

    /// Reasoning, replies and individual actions each get their own step.
    fn item(&mut self, item: Item, event: &Event, when: Option<i64>, at: Span, index: &mut Index) {
        if let Item::SubAgentActivity {
            kind,
            agent_thread_id,
            agent_path,
        } = &item
        {
            let time = if kind == "started" {
                event.started_at_ms.or(event.completed_at_ms)
            } else {
                event.completed_at_ms.or(event.started_at_ms)
            };
            return self.agent(kind, agent_thread_id, agent_path, time.or(when), at, index);
        }
        let (start, duration) = event.timing(when, item.duration());
        if matches!(item, Item::EnteredReviewMode {} | Item::ExitedReviewMode {}) {
            return;
        }
        if matches!(item, Item::CollabAgentToolCall { .. })
            && self.collaboration(&item, event, when, at, index)
        {
            return;
        }
        let mut step = Step::new(item.step_kind(), &item.title(), start, at);
        step.duration = duration;
        step.tool = item.tool().into();
        step.has_content = item.has_content();
        if let Item::McpToolCall { server, .. } = &item {
            step.uses(crate::model::UsedKind::McpServer, server);
        }
        step.exit_code = item.exit_code();
        step.status = match item.status() {
            "completed" | "" => StepStatus::Done,
            "failed" => StepStatus::Failed,
            "declined" => StepStatus::Denied,
            "interrupted" => StepStatus::Interrupted,
            "in_progress" => StepStatus::Unfinished,
            _ => StepStatus::Failed,
        };
        if event.kind.as_ref() == "exec_command_end"
            && let Some(id) = &event.call_id
        {
            return self.commands.complete(id, step, index);
        }
        let number = index.step(step);
        for (path, change) in item.changes() {
            let (added, removed) = match &change.content {
                Some(text) => {
                    let lines = text.lines().count().try_into().unwrap_or(u32::MAX);
                    if change.kind == "delete" {
                        (0, lines)
                    } else {
                        (lines, 0)
                    }
                }
                None => {
                    excerpt::changed_lines(change.unified_diff.as_deref().unwrap_or("").lines())
                }
            };
            index.change(
                number,
                Change {
                    path: change.move_path.clone().unwrap_or_else(|| path.clone()),
                    added,
                    removed,
                    created: change.kind == "add",
                    deleted: change.kind == "delete",
                },
            );
        }
    }

    /// Shows a call of an agent tool in the steps of its agents. Returns `false` if the call needs a
    /// step of its own, because it failed and no agent's step can show that.
    fn collaboration(
        &mut self,
        call: &Item,
        event: &Event,
        when: Option<i64>,
        at: Span,
        index: &mut Index,
    ) -> bool {
        let Item::CollabAgentToolCall {
            tool,
            status,
            receiver_thread_ids: threads,
            receiver_agents: agents,
            agents_states: states,
            ..
        } = call
        else {
            return false;
        };
        let failure = match status.as_str() {
            "failed" => Some(StepStatus::Failed),
            "interrupted" => Some(StepStatus::Interrupted),
            _ => None,
        };
        match tool.as_str() {
            "spawn_agent" => {
                let (start, _) = event.timing(when, None);
                for thread in threads {
                    let agent = agents.iter().find(|agent| agent.thread_id == *thread);
                    let name = agent.and_then(Receiver::name).unwrap_or(thread);
                    self.agent("started", thread, name, start, at, index);
                }
            }
            // The state in this call can still be the result of the work before.
            "send_input" if failure.is_none() => {
                threads.iter().for_each(|thread| index.reopen(thread));
                return true;
            }
            "send_input" | "resume_agent" | "wait" | "close_agent" | "send_message"
            | "followup_task" | "interrupt_agent" | "list_agents" => {}
            unknown => {
                index.unknown(unknown);
                return true;
            }
        }
        let end = event.completed_at_ms.or(when);
        for (thread, state) in states {
            self.agent(content::state(state), thread, "", end, at, index);
        }
        if tool == "spawn_agent" {
            return !threads.is_empty();
        }
        // Codex also calls a wait failed when one of several agents is missing, and then it saves
        // only the states of the others.
        failure.is_none()
            || states.iter().any(|(thread, state)| {
                outcome(content::state(state)) == failure
                    && index.agent(thread).map(|n| index.steps[n].status) == failure
            })
    }

    /// A subagent gets one step from launch to completion. Messages exchanged along the way don't
    /// appear separately.
    fn agent(
        &mut self,
        kind: &str,
        thread: &str,
        path: &str,
        when: Option<i64>,
        at: Span,
        index: &mut Index,
    ) {
        if kind == "started" {
            let name = path.rsplit('/').next().unwrap_or(path);
            let mut step = Step::new(StepKind::Subagent, name, when, at);
            step.status = StepStatus::Unfinished;
            step.call_id = thread.into();
            step.child = Some(thread.into());
            step.has_content = true;
            step.uses(crate::model::UsedKind::Subagent, name);
            index.step(step);
        } else if let Some(status) = outcome(kind)
            && let Some(number) = index.finished(thread)
        {
            let step = &mut index.steps[number];
            step.status = status;
            step.duration = step
                .time
                .zip(when)
                .and_then(|(from, to)| u64::try_from(to.checked_sub(from)?).ok());
        }
    }
}

/// How an agent's work ended, or `None` if `state` doesn't say that it did.
fn outcome(state: &str) -> Option<StepStatus> {
    match state {
        "completed" => Some(StepStatus::Done),
        "errored" => Some(StepStatus::Failed),
        "interrupted" | "shutdown" => Some(StepStatus::Interrupted),
        _ => None,
    }
}
