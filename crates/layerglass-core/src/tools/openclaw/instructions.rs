//! Workspace bootstrap files enter the agent's context in order. OpenClaw no longer reads the
//! legacy files `TOOLS.md` and `HEARTBEAT.md`. The Gateway runs `BOOT.md` at startup only if the
//! `boot-md` hook is enabled. Layerglass skips registration of the private memory file `MEMORY.md`.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/workspace-bootstrap-policy.ts>
mod patterns;
use super::agents::Roster;
use super::hooks::Selection;
use super::includes::Config;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact, references::MAX_INCLUDES};

/// Bootstrap files in the order they enter the context.
const FILES: [&str; 5] = [
    "AGENTS.md",
    "SOUL.md",
    "IDENTITY.md",
    "USER.md",
    "BOOTSTRAP.md",
];

/// Legacy bootstrap files.
const RETIRED: [&str; 2] = ["TOOLS.md", "HEARTBEAT.md"];

/// The file the Gateway runs at startup and the hook that runs it.
const BOOT: (&str, &str) = ("BOOT.md", "boot-md");

/// The hook that appends extra bootstrap files.
const EXTRA: &str = "bootstrap-extra-files";

/// Character limit per bootstrap file. `bootstrapMaxChars` can override it.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/embedded-agent-helpers/bootstrap-limits.ts>
const FILE_CHARS: u64 = 20_000;

/// `USER.md` has a separate, lower limit.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/bootstrap-budget.ts>
const USER_CHARS: u64 = 4_000;

/// Registers bootstrap files for the current workspace. `workspace` is its index in the list.
pub(super) fn collect(
    scan: &mut Discovery<'_>,
    config: &Config,
    selection: &Selection,
    roster: &Roster,
    workspace: usize,
) {
    let mut users = roster
        .agents
        .iter()
        .filter(|agent| agent.workspace == Some(workspace));
    let mut budgets: Vec<_> = users
        .clone()
        .filter(|agent| agent.silent.is_none())
        .map(|agent| Budget::new(config, &agent.name))
        .collect();
    let silent = users
        .find_map(|a| a.silent.as_ref())
        .filter(|_| budgets.is_empty());
    let fixed = FILES.map(|name| scan.register_file_index(name, Category::Instructions));
    let mut added = Vec::new();
    let extra = extra(scan, config, selection, &mut added);
    let slots = fixed.into_iter().chain(added.into_iter().map(Some));
    scan.instruction_order(
        slots
            .clone()
            .flatten()
            .filter(|&i| scan.catalog.files[i].problem.is_none())
            .collect(),
    );
    for (index, slot) in slots.enumerate() {
        if index == FILES.len() {
            // Private memory files precede extra files. Deduct only their maximum possible length
            // without reading them.
            for budget in &mut budgets {
                budget.least = budget.least.saturating_sub(budget.file);
            }
        }
        let Some(file) = slot else {
            let path = scan.root.join(FILES[index]);
            if FILES[index] != "USER.md" {
                let length = format!("[MISSING] Expected at: {}", path.display())
                    .encode_utf16()
                    .count() as u64;
                for budget in &mut budgets {
                    budget.missing(length, FILES[index] == "BOOTSTRAP.md");
                }
            }
            continue;
        };
        let user = scan.catalog.paths[file].ends_with("USER.md");
        let length = scan
            .source(file)
            .map(|text| text.trim_end().encode_utf16().count() as u64);
        let verdict = budgets
            .iter_mut()
            .map(|b| b.take(length, user))
            .reduce(|a, b| {
                if a == b {
                    a
                } else {
                    (State::Unconfirmed, Reason::RuntimeRequired)
                }
            });
        let source = extra.filter(|(first, _)| file >= *first).map(|(_, at)| at);
        if let Some(source) = source {
            scan.catalog.files[file].declared_by = Some(scan.catalog.files[source].path.clone());
        }
        let Some(fact) = scan.catalog.files[file].facts.last_mut() else {
            continue;
        };
        if let Some(place) = silent {
            fact.set(State::Disabled, Reason::SwitchedOff, Some(place.file));
        } else if let Some((state, reason)) = verdict {
            fact.set(state, reason, None);
        }
    }
    for name in RETIRED {
        if let Some(file) = scan.register_file_index(name, Category::Instructions) {
            record(scan, file, State::Disabled, Reason::NotRead, None);
        }
    }
    let (name, hook) = BOOT;
    if let Some(file) = scan.register_file_index(name, Category::Instructions) {
        match selection.built_in(hook) {
            Ok(()) => record(scan, file, State::Selected, Reason::DeclaredHere, None),
            Err(source) => record(scan, file, State::Disabled, Reason::SwitchedOff, source),
        }
    }
}

/// Deducts the UTF-16 length of bootstrap files separately for each agent. Tracks upper and lower
/// bounds on the remaining budget when the length of the truncation marker or body is uncertain.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/embedded-agent-helpers/bootstrap.ts#L329-L418>
struct Budget {
    file: u64,
    least: u64,
    most: u64,
}

impl Budget {
    /// An agent's own limits take precedence over the defaults.
    fn new(config: &Config, name: &str) -> Self {
        let limit = |key, fallback| {
            config
                .root
                .at(&["agents", "entries", name, key])
                .or_else(|| config.root.at(&["agents", "defaults", key]))
                .and_then(|value| value.plain()?.as_u64())
                .unwrap_or(fallback)
        };
        let total = limit("bootstrapTotalMaxChars", 60_000);
        Self {
            file: limit("bootstrapMaxChars", FILE_CHARS),
            least: total,
            most: total,
        }
    }

    /// The per-file limit also applies to missing file notices. Workspaces that have finished
    /// initialization skip BOOTSTRAP.md.
    /// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/workspace-file-read.ts#L302-L314>
    fn missing(&mut self, length: u64, optional: bool) {
        let used = length.min(self.file);
        self.least = self.least.saturating_sub(used);
        if !optional {
            self.most = self.most.saturating_sub(used);
        }
    }

    /// Stops appending content when fewer than 64 UTF-16 code units remain. Reports inclusion or
    /// truncation only when both estimates agree.
    fn take(&mut self, length: Option<u64>, user: bool) -> (State, Reason) {
        if self.most < 64 {
            return (State::Disabled, Reason::OverLimit);
        }
        let limit = self.file.min(if user { USER_CHARS } else { u64::MAX });
        let lower = self.least.min(limit);
        let upper = self.most.min(limit);
        let uncertain = (State::Unconfirmed, Reason::RuntimeRequired);
        let Some(length) = length else {
            self.least = self.least.saturating_sub(limit);
            return (State::Unconfirmed, Reason::IncompleteSource);
        };
        let result = if self.least < 64 {
            uncertain
        } else if length > upper {
            (State::Selected, Reason::Truncated)
        } else if length <= lower {
            (State::Selected, Reason::DeclaredHere)
        } else {
            uncertain
        };
        self.least = self.least.saturating_sub(length.min(limit));
        if length <= upper {
            self.most -= length;
        }
        result
    }
}

/// Records the result for one file. Unreadable files are handled together later.
fn record(
    scan: &mut Discovery<'_>,
    file: usize,
    state: State,
    reason: Reason,
    related: Option<usize>,
) {
    if scan.catalog.files[file].problem.is_some() {
        return;
    }
    let name = scan.catalog.entry_name(file);
    let mut fact = Fact::new(Category::Instructions, &name, state, reason, None);
    fact.related = related.map(|file| file as u32);
    scan.record(file, fact);
}

/// Registers files appended by the `bootstrap-extra-files` hook and returns the first file's ID and
/// the configuration that lists them. Accepts only files inside the workspace with the same names
/// as bootstrap files. Expands wildcards in match order for each pattern.
fn extra(
    scan: &mut Discovery<'_>,
    config: &Config,
    selection: &Selection,
    used: &mut Vec<usize>,
) -> Option<(usize, usize)> {
    selection.built_in(EXTRA).ok()?;
    let hook = config.root.at(&["hooks", "internal", "entries", EXTRA])?;
    let list = ["paths", "patterns", "files"]
        .iter()
        .filter_map(|key| hook.get(key))
        .find(|list| list.texts().next().is_some())?;
    let first = scan.catalog.files.len();
    for (name, _) in list.texts().take(MAX_INCLUDES) {
        for path in patterns::expand(scan, name) {
            let Ok(local) = path.strip_prefix(&scan.root) else {
                continue;
            };
            if local
                .file_name()
                .is_some_and(|name| FILES.iter().any(|file| name == *file))
                && !scan.catalog.paths.contains(&path)
                && let Some(local) = local.to_str()
            {
                used.extend(scan.register_file_index(local, Category::Instructions));
            }
        }
    }
    Some((first, list.place.file))
}
