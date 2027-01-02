//! Plugins add system prompts through `systemPrompt` in the manifest and the file specified by
//! `systemPromptPath`. The default prompt includes them. A custom `SYSTEM.md` must include
//! `${plugin_sections}` or `${base_prompt}` to retain them. Administrator plugin prompts follow the
//! administrator's instructions instead.
//! <https://moonshotai.github.io/kimi-code/en/customization/plugins#system-prompt-instructions>
use super::super::directories::blank;
use super::{Plugin, Plugins, Verdict, manifest};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{At, Discovery, Fact};

const INLINE: &str = "systemPrompt";

/// Maximum size of one prompt. Kimi skips prompts that exceed it.
pub(super) const LIMIT: usize = 32 * 1024;

/// Variables in `SYSTEM.md` for plugin prompts and for the default prompt that already includes
/// them.
const VARIABLES: [&str; 2] = ["${plugin_sections}", "${base_prompt}"];

/// Registers prompts from all plugins. `system` identifies the active `SYSTEM.md`.
pub(in super::super) fn apply(scan: &mut Discovery<'_>, plugins: &Plugins, system: Option<usize>) {
    let replaced = system.filter(|&file| {
        let text = scan.source(file).unwrap_or_default();
        !VARIABLES.iter().any(|name| text.contains(name))
    });
    let standing = |plugin: &Plugin| -> Option<Verdict> {
        let replaced = replaced.filter(|_| !plugin.managed);
        plugin
            .closed
            .or(replaced.map(|file| (State::Overridden, Reason::HigherPriority, Some(file))))
    };
    for plugin in &plugins.list {
        let Some(doc) = &plugin.manifest else {
            continue;
        };
        let Some(prompt) = doc.data.get(INLINE) else {
            continue;
        };
        let verdict = match prompt.as_str() {
            None => Some((State::Invalid, Reason::InvalidDeclaration, None)),
            Some(prompt) => {
                limits(prompt.trim().is_empty(), prompt.trim().len()).or(standing(plugin))
            }
        };
        let location = manifest::location(doc, INLINE);
        declare(scan, plugin.file, INLINE, verdict, location);
    }
    for &(n, file) in &plugins.prompts {
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
            continue;
        }
        let size = scan.catalog.registry[file]
            .as_ref()
            .map_or(0, |reg| reg.stamp.size);
        let empty = blank(scan, file);
        let verdict = limits(empty, size as usize).or(standing(&plugins.list[n]));
        let name = scan.catalog.entry_name(file);
        declare(scan, file, &name, verdict, At::File);
    }
}

/// Skips empty and oversized prompts.
fn limits(empty: bool, size: usize) -> Option<Verdict> {
    if empty {
        Some((State::Disabled, Reason::Empty, None))
    } else if size > LIMIT {
        Some((State::Disabled, Reason::TooLarge, None))
    } else {
        None
    }
}

/// Registers a prompt. The prompt takes effect if there's no decision against it.
fn declare(
    scan: &mut Discovery<'_>,
    file: usize,
    name: &str,
    verdict: Option<Verdict>,
    location: At,
) {
    let (state, reason, related) = verdict.unwrap_or((State::Selected, Reason::DeclaredHere, None));
    let mut fact = Fact::new(Category::SystemPrompt, name, state, reason, location);
    fact.related = related.map(|file| file as u32);
    scan.record(file, fact);
}
