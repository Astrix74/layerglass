//! A setup's "Source files" tab lists every file read for the setup, its kinds, whether it takes
//! effect, and whether only links reference it.
//!
//! The `mod.rs` files and project readers in `tools/claude/` and `tools/codex/` call `files_of`
//! after reading a setup.

use std::collections::HashMap;

use crate::model::{Kind, KindId, SetupFile, UseHow};
use crate::reading::{Builder, Touched};

/// Lists each file read for the setup once, along with its kinds, for the "Source files" tab.
/// Assigns kinds first from cards that show the whole file, such as a settings file, then from
/// items defined in the file. Only if neither applies does it use the kinds that read the file, as
/// with a script run by a hook. The tool's own credentials appear under their setup. Other private
/// keys appear where they're referenced. A file is marked inactive only if it was inactive every
/// time it was requested. `Builder` records `touched` in request order as it reads the setup. For a
/// project, `personal` lists files on the personal page. If the project reads one of those files
/// again without any project item referring to it, the file keeps its kinds from the personal page.
/// Identical entries aren't repeated. When reading the personal page, the caller passes an empty
/// list for `personal`.
pub(crate) fn files_of(
    kinds: &[Kind],
    touched: Vec<Touched>,
    personal: &[SetupFile],
    b: &Builder,
) -> Vec<SetupFile> {
    let personal: HashMap<&str, &SetupFile> = personal
        .iter()
        .map(|file| (file.file.as_str(), file))
        .collect();
    let mut out: Vec<SetupFile> = Vec::new();
    // Maps each file ID to its position in `out`.
    let mut at: HashMap<String, usize> = HashMap::new();
    // The kinds that read each file, one entry per file in `out`.
    let mut readers: Vec<Vec<KindId>> = Vec::new();
    for touch in touched {
        if b.is_sensitive(&touch.file) {
            continue;
        }
        // Add the file to `out` on first encounter and record its position.
        let place = *at.entry(touch.file.clone()).or_insert_with(|| {
            out.push(SetupFile {
                file: touch.file.clone(),
                kinds: Vec::new(),
                idle: true,
                linked: false,
            });
            readers.push(Vec::new());
            out.len() - 1
        });
        // A file takes effect if it applies even once.
        out[place].idle &= touch.idle;
        if let Some(kind) = touch.kind
            && !readers[place].contains(&kind)
        {
            readers[place].push(kind);
        }
    }
    // Add each kind once per file. Skip entries absent from the table, such as blocked references.
    let add = |file: &str, kind: KindId, out: &mut Vec<SetupFile>| {
        if let Some(&place) = at.get(file)
            && !out[place].kinds.contains(&kind)
        {
            out[place].kinds.push(kind);
        }
    };
    // Add kinds from cards first.
    for kind in kinds {
        for file in &kind.files {
            add(file, kind.id, &mut out);
        }
    }
    // Then add kinds with items defined in the file.
    for kind in kinds {
        for item in &kind.items {
            add(&item.file, kind.id, &mut out);
        }
    }
    // If neither applies, use the kinds from the personal page or, if the file isn't there, the
    // kinds that read it.
    let linked = linked_only(kinds);
    for (file, readers) in out.iter_mut().zip(readers) {
        let known = personal.get(file.file.as_str());
        if file.kinds.is_empty() {
            file.kinds = known.map_or(readers, |known| known.kinds.clone());
        }
        file.linked = match linked.get(&file.file) {
            Some(linked) => *linked,
            None => known.is_some_and(|known| known.linked),
        };
    }
    out.retain(|file| personal.get(file.file.as_str()) != Some(&file));
    out
}

/// Checks whether items of these kinds refer to each file only through Markdown links. Linked files
/// load on demand, so a link alone doesn't count as the tool reading the file. According to
/// <https://code.claude.com/docs/en/memory>, only `@` imports load alongside CLAUDE.md. A linked
/// file still counts as usual if it's an item's own file, an import, or a file run by a command.
fn linked_only(kinds: &[Kind]) -> HashMap<String, bool> {
    let mut files: HashMap<String, bool> = HashMap::new();
    for item in kinds.iter().flat_map(|kind| &kind.items) {
        files.insert(item.file.clone(), false);
        for used in item.uses() {
            let Some(file) = &used.file else { continue };
            *files.entry(file.clone()).or_insert(true) &= used.how == UseHow::Link;
        }
    }
    files
}
