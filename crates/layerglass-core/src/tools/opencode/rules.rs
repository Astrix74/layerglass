//! Evaluates OpenCode settings, MCP servers, instructions, and named extensions in source
//! registration order. Reads settings files according to
//! <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config.ts>. See `settings`,
//! `mcp`, and `definitions` for override rules.
use super::{
    definitions::Definitions, directories::Sources, instructions, mcp, policies::Policies,
    settings::Settings,
};
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, Scope, State},
};
use crate::sources::{Discovery, Fact, json::Document, mcp::Servers};

/// The result of reading one settings file.
enum Loaded {
    Parsed(Document),
    /// OpenCode rejects the whole file. Other sources are unaffected.
    Rejected,
    /// The file is unreadable or its contents depend on variable substitution. Results for other
    /// sources are also uncertain.
    Unknown,
}

/// Runs once per personal setup and once per project. Dynamically added instructions aren't parsed
/// again as part of the original files.
pub(super) fn apply(scan: &mut Discovery<'_>, (mut sources, pending): (Sources, bool)) {
    let legacy = super::legacy(scan.version);
    let mut servers = Servers::default();
    servers.replaces_lower = true;
    servers.drops_invalid = !legacy;
    let mut settings = Settings::default();
    let mut policies = Policies::default();
    let mut definitions = Definitions::default();
    let mut defaults = Vec::new();
    let mut explicit = Vec::new();
    for i in 0..scan.catalog.files.len() {
        let row = &scan.catalog.files[i];
        if row.shadowed_by.is_some() {
            continue;
        }
        let kind = row.kind;
        let problem = row.problem;
        if problem.is_some() {
            scan.incomplete_source(i);
        } else if kind == Category::Instructions {
            defaults.push(i);
        } else if kind == Category::TerminalSettings
            && row.facts.is_empty()
            && let Some(doc) = scan.json(i)
        {
            super::terminal::apply(scan, i, &doc);
        }
        // A broken symbolic link counts as a missing settings file.
        if kind != Category::Settings || problem == Some(ReferenceProblem::BrokenLink) {
            continue;
        }
        let loaded = if problem.is_some() {
            Loaded::Unknown
        } else {
            load(scan, i, legacy)
        };
        match loaded {
            Loaded::Parsed(doc) => {
                settings.apply(scan, i, &doc, &mut definitions);
                instructions::declared(scan, i, &doc, &mut explicit);
                mcp::apply(&mut servers, scan, i, &doc, legacy);
                if !legacy {
                    definitions.settings(scan, i, &doc);
                    policies.read(i, &doc.data);
                }
                sources.extensions.configured(scan, i, &doc);
            }
            Loaded::Rejected => {}
            Loaded::Unknown => {
                settings.missing(scan, i);
                servers.missing = Some(i);
                definitions.unread_settings(i);
                policies.missing(i);
            }
        }
    }
    settings.finish(scan, pending);
    servers.finish(scan);
    order(scan, defaults, explicit, &sources.doubtful, legacy);
    if !legacy {
        for entry in &sources.extensions.entries {
            definitions.markdown(scan, entry);
        }
        definitions.finish(scan);
        policies.apply(scan);
    }
}

/// Parses one settings file. A syntax error makes 2.x skip the entire file and prevents 1.x from
/// starting. OpenCode parses files containing `{env:…}` or `{file:…}` after substitution, so syntax
/// errors here aren't conclusive.
fn load(scan: &mut Discovery<'_>, file: usize, legacy: bool) -> Loaded {
    if scan.catalog.files[file].facts.is_empty()
        && let Some(doc) = scan.json(file)
    {
        return Loaded::Parsed(doc);
    }
    let Some(raw) = scan.source(file) else {
        return Loaded::Unknown;
    };
    if raw.contains("{env:") || raw.contains("{file:") {
        if let Some(fact) = scan.catalog.files[file].facts.last_mut()
            && fact.reason == Reason::Malformed
        {
            fact.set(State::Unconfirmed, Reason::UnsupportedFormat, None);
        }
        return Loaded::Unknown;
    }
    if legacy || !scan.reject_malformed(file) {
        return Loaded::Unknown;
    }
    Loaded::Rejected
}

/// Orders global instructions first, then searches upward from the current project and appends
/// explicitly configured instructions last. Each fallback in `doubtful` depends on another file
/// that couldn't be read.
fn order(
    scan: &mut Discovery<'_>,
    mut files: Vec<usize>,
    explicit: Vec<usize>,
    doubtful: &[(usize, usize)],
    legacy: bool,
) {
    let first = files
        .iter()
        .position(|&i| matches!(scan.catalog.files[i].scope, Scope::Project | Scope::Parent));
    if let Some(start) = first {
        files[start..].reverse();
    }
    // After comparing default candidates, load explicitly matched files in declaration order.
    // <https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/instruction.ts>
    for index in explicit {
        scan.catalog.files[index].shadowed_by = None;
        files.push(index);
    }
    let (skipped, files): (Vec<_>, Vec<_>) = files
        .into_iter()
        .partition(|&i| !legacy && instructions::too_large(scan, i));
    for i in skipped {
        let key = scan.catalog.entry_name(i);
        scan.record(
            i,
            Fact::new(
                Category::Instructions,
                &key,
                State::Disabled,
                Reason::TooLarge,
                None,
            ),
        );
    }
    scan.instruction_order(files);
    for &(file, blocker) in doubtful {
        if let Some(fact) = scan.catalog.files[file].facts.last_mut() {
            fact.set(State::Unconfirmed, Reason::IncompleteSource, Some(blocker));
        }
    }
}
