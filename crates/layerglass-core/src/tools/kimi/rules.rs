//! Evaluates Kimi Code settings, hooks, MCP servers, plugins, instructions and named extensions
//! from registered sources. Each set of rules lives in its own file. This module sets the order,
//! interpreting configuration and administrator restrictions before evaluating the content they
//! affect.
use super::directories::{Sources, blank};
use super::{commands, definitions, hooks, mcp, plugins, settings, terminal};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact};

/// Runs once for each user setup and once for each project.
pub(super) fn apply(scan: &mut Discovery<'_>, sources: Sources) {
    let Sources {
        configs,
        policy,
        trust,
        plugins,
        ..
    } = sources;
    settings::apply(scan, &configs, &policy);
    if let Some(file) = sources.terminal {
        terminal::apply(scan, file, &configs);
    }
    hooks::apply(scan, &configs, &policy);
    hooks::plugins(scan, &plugins, &policy);
    mcp::apply(scan, &sources.mcp, &plugins, trust, &policy);
    let system = sources.system_prompt.filter(|&file| readable(scan, file));
    plugins::prompts(scan, &plugins, system);
    let used: Vec<_> = sources
        .instructions
        .into_iter()
        .filter(|&file| readable(scan, file))
        .collect();
    scan.instruction_order(used);
    definitions::apply(scan, sources.extensions, &configs, &plugins);
    commands::apply(scan, &plugins);
    super::managed::conclude(scan, &configs, &plugins);
}

/// Checks whether Kimi can use a text file as a whole. Explains why unreadable or blank files are
/// skipped and registers the result for system prompts.
fn readable(scan: &mut Discovery<'_>, file: usize) -> bool {
    let kind = scan.catalog.files[file].kind;
    if scan.catalog.files[file].problem.is_some() {
        scan.incomplete_source(file);
        return false;
    }
    let empty = blank(scan, file);
    let (state, reason) = if empty {
        (State::Disabled, Reason::Empty)
    } else {
        (State::Selected, Reason::DeclaredHere)
    };
    // Concatenation order already shows the order of instructions. Register only unused
    // instructions here.
    if empty || kind == Category::SystemPrompt {
        let name = scan.catalog.entry_name(file);
        scan.record(file, Fact::new(kind, &name, state, reason, None));
    }
    !empty
}
