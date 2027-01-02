//! The skills a subagent preloads at startup from `skills` in its front matter and the memory files
//! referenced by `memory` (see "Preload skills into subagents" and "Enable persistent memory" in
//! <https://code.claude.com/docs/en/sub-agents>). Supplies the "Preloads" and "Memory" sections of
//! the detail column.

use std::path::Path;

use super::{LOCAL_MEMORY_FOLDER, MEMORY_FOLDER};
use crate::fs::paths::{self, Roots};
use crate::model::{Detail, Item, Kind, Skill, Use, UseHow, UseState};
use crate::reading::Builder;
use crate::reading::frontmatter::Header;

/// Looks up skills listed in the `skills` front matter field by name in `skills` for preloading at
/// startup. A skill with no match on this Mac may be built in, so only its name appears.
pub(super) fn preloads(head: &Header, skills: &Kind) -> Vec<Use> {
    head.list("skills")
        .into_iter()
        .map(|name| {
            let found = skills.items.iter().find(|i| answers_to(i, &name));
            Use {
                problem: None,
                written: None,
                how: UseHow::Preload,
                state: if found.is_some() {
                    UseState::Found
                } else {
                    UseState::NameOnly
                },
                item: found.map(|i| i.id.clone()),
                file: found.map(|i| i.file.clone()),
                text: name,
            }
        })
        .collect()
}

/// Checks whether `name` matches the skill's own name or, for a plugin skill, `<plugin>:<name>`
/// (the command without the leading `/` or arguments).
fn answers_to(item: &Item, name: &str) -> bool {
    let Detail::Skill(Skill {
        command,
        blocked_by_policy: false,
        diagnostic: None,
        ..
    }) = &item.detail
    else {
        return false;
    };
    item.name == name
        || command
            .split_whitespace()
            .next()
            .and_then(|typed| typed.strip_prefix('/'))
            == Some(name)
}

/// Finds the memory file for the subagent named `name`. As described in "Enable persistent memory"
/// in the official sub-agents documentation, `memory: user` uses `agent-memory/<name>/` under the
/// setup directory `home`, `project` uses the project's `.claude/agent-memory/<name>/`, and `local`
/// uses `.claude/agent-memory-local/<name>/`. Checks the last two only on the project page, where
/// `project` is the project directory. The tool page has no project. The documentation doesn't say
/// which `.claude` directory applies when a session starts in a project subdirectory. This lookup
/// assumes the project directory. Returns a reference to `MEMORY.md` that the user can open if the
/// file exists and that flags a missing file otherwise. Returns `None` if `memory` is absent or has
/// another value.
pub(super) fn memory(
    head: &Header,
    name: &str,
    home: &Path,
    project: Option<&Path>,
    roots: &Roots,
    b: &mut Builder,
) -> Option<Use> {
    let folder = match (head.text("memory").as_deref(), project) {
        (Some("user"), _) => home.join(MEMORY_FOLDER),
        (Some("project"), Some(dir)) => dir.join(".claude").join(MEMORY_FOLDER),
        (Some("local"), Some(dir)) => dir.join(".claude").join(LOCAL_MEMORY_FOLDER),
        _ => return None,
    };
    let path = folder.join(name).join("MEMORY.md");
    let there = paths::real_file(&path).is_some();
    Some(Use {
        problem: None,
        written: None,
        how: UseHow::Memory,
        text: roots.display(&path),
        state: if there {
            UseState::Found
        } else {
            UseState::Missing
        },
        item: None,
        file: there.then(|| b.file(&path)),
    })
}
