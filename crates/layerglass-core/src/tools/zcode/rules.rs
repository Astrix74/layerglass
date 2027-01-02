//! Evaluates ZCode settings, hooks, MCP servers, instructions, and named extensions from registered
//! sources. Each set of rules lives in its own file. This module only determines the order. It
//! interprets configuration files first, then uses their switches to evaluate extensions.
use super::configs::{self, Config, Loaded};
use super::definitions;
use super::directories::Sources;
use super::switches::Switches;
use super::{hooks, mcp, settings};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact};

/// Only the beginning of an instruction file is read if it exceeds this size.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/context/index.ts>
const INSTRUCTION_BYTES: u64 = 100 * 1024;

/// Runs once per personal setup and once per project.
pub(super) fn apply(scan: &mut Discovery<'_>, mut sources: Sources) {
    let gaps = std::mem::take(&mut sources.gaps);
    // Merge personal configuration first, then project configurations from farthest to nearest.
    // Later values take precedence.
    let configs: Vec<&Config> = sources.personal.iter().chain(&sources.project).collect();
    let mut switches = Switches::new(configs.iter().copied(), scan.project);
    settings::apply(
        scan,
        &configs,
        sources.providers.is_some(),
        switches.off(Category::Skills),
    );
    hooks::apply(scan, &configs, &sources.plugins);
    mcp::apply(scan, &sources);
    if let Some(file) = sources.providers
        && let Loaded::Used(doc) = read(scan, file)
    {
        settings::providers(scan, file, &doc);
    }
    instructions(scan, &sources.instructions);

    if let Some(file) = sources.agents_state {
        let state = read(scan, file);
        if matches!(state, Loaded::Used(_)) {
            let fact = Fact::new(
                Category::Settings,
                "disabledAgentIds",
                State::Selected,
                Reason::DeclaredHere,
                None,
            );
            scan.record(file, fact);
        }
        switches.agents_state(file, &state);
    }
    if let Some(file) = switches.off(Category::Mcp) {
        close_servers(scan, file);
    }
    definitions::apply(
        scan,
        &sources.extensions.entries,
        &sources.plugins,
        &switches,
        gaps,
    );
}

/// Reads a JSON state file and explains any gaps caused by read errors.
pub(super) fn read(scan: &mut Discovery<'_>, file: usize) -> Loaded {
    if scan.catalog.files[file].problem.is_some() {
        scan.incomplete_source(file);
        return Loaded::Unknown;
    }
    configs::json(scan, file)
}

/// Concatenates global instructions followed by project instructions.
fn instructions(scan: &mut Discovery<'_>, files: &[usize]) {
    let mut readable = Vec::new();
    for &file in files {
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
        } else {
            readable.push(file);
        }
    }
    scan.instruction_order(readable.clone());
    for file in readable {
        let size = scan.catalog.registry[file]
            .as_ref()
            .map_or(0, |reg| reg.stamp.size);
        if size > INSTRUCTION_BYTES
            && let Some(fact) = scan.catalog.files[file].facts.last_mut()
        {
            fact.set(State::Selected, Reason::Truncated, None);
        }
    }
}

/// Turning off `features.mcp` prevents all server connections. Malformed and overridden
/// declarations keep their own reasons.
fn close_servers(scan: &mut Discovery<'_>, source: usize) {
    for row in &mut scan.catalog.files {
        for fact in &mut row.facts {
            if fact.kind == Category::Mcp
                && matches!(fact.state, State::Selected | State::Unconfirmed)
            {
                fact.set(State::Disabled, Reason::SwitchedOff, Some(source));
            }
        }
    }
}
