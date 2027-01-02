//! Uses the same deduplicated usage figures for the entire session, each group of replies, and each
//! model.

use super::{
    Index, Step, excerpt,
    index::{Turn, tally},
};
use crate::model::{
    ContextUse, ServerProblem, SessionInfo, Speaker, StepKind, StepStatus, TokenUse, UsedItem,
    UsedKind,
};
use crate::redact::mask;
use std::collections::BTreeMap;

impl TokenUse {
    /// Subtracts the previous values before updating usage for a reply reported more than once.
    pub(crate) fn replace(&mut self, old: Self, next: Self) {
        let update = |sum: u64, old, next| sum.saturating_sub(old).saturating_add(next);
        self.input = update(self.input, old.input, next.input);
        self.output = update(self.output, old.output, next.output);
        self.cached = update(self.cached, old.cached, next.cached);
        if let Some(n) = next.thinking {
            self.thinking = Some(update(
                self.thinking.unwrap_or_default(),
                old.thinking.unwrap_or_default(),
                n,
            ));
        }
    }

    /// Both cached and regular input occupy context. Output already includes reasoning.
    pub(crate) fn size(self) -> u64 {
        self.input
            .saturating_add(self.cached)
            .saturating_add(self.output)
    }
}

impl Index {
    /// Records context usage for this request and any explicit context window limit.
    pub(crate) fn context(&mut self, used: u64, limit: Option<u64>) {
        self.info.context = Some(ContextUse { used, limit });
    }

    /// Applies the same usage to the corresponding group and the entire session.
    pub(crate) fn charge(&mut self, turn: usize, old: TokenUse, next: TokenUse) {
        self.info.tokens.get_or_insert_default().replace(old, next);
        if let Some(turn) = self.turns.get_mut(turn) {
            turn.tokens.get_or_insert_default().replace(old, next);
        }
    }

    /// Starts a new round. When the tool marks the start explicitly, only subsequent messages
    /// belong to this round.
    pub(crate) fn round(&mut self) {
        self.round = (self.turns.len(), self.steps.len());
    }

    /// Records the measured duration when the round ends. If none is recorded, leaves each group to
    /// estimate its own duration. When interjections or answers split a round into groups, each
    /// earlier group runs through its last step, capped at the start of the next group. The final
    /// group gets the remaining time. Adds durations for consecutive rounds in the same group when
    /// the tool continues without waiting for user input.
    pub(crate) fn worked(&mut self, duration: Option<u64>) {
        let (Some(mut remaining), Some(last)) = (duration, self.turns.len().checked_sub(1)) else {
            return;
        };
        let (started, step) = self.round;
        self.round();
        // Use the duration of earlier rounds in this group. If it's missing, estimate it from their
        // steps.
        let turn = &self.turns[last];
        let earlier = (last < started)
            .then(|| turn.elapsed(&self.steps[turn.first_step..step.max(turn.first_step)]))
            .flatten();
        let mut first = last;
        while first > started
            && matches!(
                self.turns[first].speaker,
                Speaker::Interjection | Speaker::Answer
            )
        {
            first -= 1;
        }
        for n in first..last {
            let turn = &self.turns[n];
            let elapsed = turn.elapsed(self.steps_of(n)).unwrap_or_default();
            let until_next = super::message::elapsed(turn.time, self.turns[n + 1].time);
            let used = elapsed.min(until_next.unwrap_or(elapsed)).min(remaining);
            self.turns[n].duration = Some(used);
            remaining -= used;
        }
        self.turns[last].duration = Some(earlier.unwrap_or(0).saturating_add(remaining));
    }

    /// Keeps only the latest failure for each server and clears it after a successful connection.
    pub(crate) fn server(&mut self, name: &str, issue: Option<bool>, detail: &str) {
        if name.is_empty() {
            return;
        }
        let name = mask(name);
        self.info.servers.retain(|v| v.name != name);
        if let Some(needs_sign_in) = issue {
            self.info.servers.push(ServerProblem {
                name,
                needs_sign_in,
                detail: mask(&excerpt::keep(detail)),
            });
        }
    }

    /// Counts failures when returning session information because a step's outcome is known only
    /// when it ends.
    pub(super) fn summary(&self) -> SessionInfo {
        let mut info = self.info.clone();
        info.tally = tally(&self.steps);
        let mut used = BTreeMap::new();
        for item in info.used.drain(..) {
            used.insert((item.kind, item.name.clone()), item);
        }
        for step in &self.steps {
            match step.kind {
                StepKind::Compaction => info.compactions += 1,
                StepKind::ServiceError => info.service_errors += 1,
                _ => {}
            }
            for (kind, name) in &step.used {
                let item = used
                    .entry((*kind, name.to_string()))
                    .or_insert_with(|| UsedItem {
                        kind: *kind,
                        name: name.to_string(),
                        count: 0,
                        failures: 0,
                    });
                item.count += 1;
                item.failures += u32::from(step.status == StepStatus::Failed);
            }
        }
        merge_servers(&mut used);
        info.used = used.into_values().collect();
        info.used
            .sort_by_key(|v| (v.kind, std::cmp::Reverse(v.count)));
        info.working = self
            .turns
            .iter()
            .enumerate()
            .filter_map(|(n, t)| t.elapsed(self.steps_of(n)))
            .reduce(u64::saturating_add);
        info
    }

    /// Counts each hook command separately within an event.
    pub(crate) fn hook(&mut self, event: &str, command: &str, status: StepStatus) {
        // Use the first line of the command to match the configuration items in
        // `reading::hook_handlers`.
        let name = if command.is_empty() {
            mask(event)
        } else {
            mask(command)
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(200)
                .collect()
        };
        self.used(UsedKind::Hook, &name, status == StepStatus::Failed);
    }

    /// Records configuration usage counts reported directly by the tool without creating extra
    /// actions.
    pub(crate) fn used(&mut self, kind: UsedKind, name: &str, failed: bool) {
        if name.trim().is_empty() {
            return;
        }
        let name = mask(&excerpt::keep(name));
        let failed = u32::from(failed);
        if let Some(item) = self
            .info
            .used
            .iter_mut()
            .find(|item| item.name == name && item.kind == kind)
        {
            item.count += 1;
            item.failures += failed;
        } else {
            self.info.used.push(UsedItem {
                kind,
                name,
                count: 1,
                failures: failed,
            });
        }
    }
}

/// Within tool names, server names use `_` in place of characters such as `:`. Merges both forms
/// under the original server name.
fn merge_servers(used: &mut BTreeMap<(UsedKind, String), UsedItem>) {
    let names: Vec<_> = used
        .keys()
        .filter(|(kind, _)| *kind == UsedKind::McpServer)
        .map(|(_, name)| name.clone())
        .collect();
    for name in names {
        let short = name.replace(
            |c: char| !(c.is_ascii_alphanumeric() || "_-".contains(c)),
            "_",
        );
        if short != name
            && let Some(other) = used.remove(&(UsedKind::McpServer, short))
            && let Some(item) = used.get_mut(&(UsedKind::McpServer, name))
        {
            item.count += other.count;
            item.failures += other.failures;
        }
    }
}

impl Turn {
    /// When timing is missing, estimates the duration through the last step other than a hook,
    /// notice, or model change. Reopening the session can add these events much later.
    pub(super) fn elapsed(&self, steps: &[Step]) -> Option<u64> {
        self.duration.or_else(|| {
            let end = steps
                .iter()
                .filter(|s| {
                    !matches!(
                        s.kind,
                        StepKind::Hook | StepKind::Notice | StepKind::ModelChange
                    )
                })
                .filter_map(|s| {
                    s.time?
                        .checked_add(i64::try_from(s.duration.unwrap_or(0)).ok()?)
                })
                .max()?;
            super::message::elapsed(self.time, Some(end))
        })
    }
}

impl Step {
    /// Takes the name from call arguments or results. If the name can't be confirmed, leaves it out
    /// instead of substituting the action title.
    pub(crate) fn uses(&mut self, kind: UsedKind, name: &str) {
        if !name.trim().is_empty() {
            self.used.retain(|(known, _)| *known != kind);
            self.used.push((kind, mask(&excerpt::keep(name)).into()));
        }
    }
}
