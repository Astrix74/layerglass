//! Slash commands supplied by plugins use the form `plugin ID:command`. The command name comes from
//! `name` in the front matter or, if omitted, the file's path relative to the command directory.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/commands.ts>
use super::header::{self, Reading};
use super::plugins::Plugins;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact};

/// Registers the decision for each command file.
pub(super) fn apply(scan: &mut Discovery<'_>, plugins: &Plugins) {
    // Sort by command names derived from paths before loading. After front matter renames commands,
    // the first matching command runs.
    // <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manifest.ts#L445-L465>
    let mut commands: Vec<_> = plugins.commands.iter().collect();
    commands.sort_by_key(|command| (command.plugin, &command.name));
    let mut first = std::collections::HashMap::new();
    for command in commands {
        let file = command.file;
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
            continue;
        }
        let plugin = &plugins.list[command.plugin];
        let mut name = command.name.clone();
        let mut line = None;
        let (state, reason, related) = match header::command(scan, file, &command.name) {
            Reading::Valid(declared) => {
                name = declared.name;
                line = declared.line;
                let used = (State::Selected, Reason::DeclaredHere, None);
                plugin.closed.unwrap_or(used)
            }
            Reading::Invalid(wrong) => {
                line = wrong;
                (State::Invalid, Reason::InvalidDeclaration, None)
            }
            Reading::Unclear => {
                scan.catalog.incomplete = true;
                (State::Unconfirmed, Reason::IncompleteSource, None)
            }
        };
        let name = format!("{}:{name}", plugin.id);
        let mut fact = Fact::new(Category::Commands, &name, state, reason, line);
        fact.invocation(Some(format!("/{}", fact.key)), None, &[]);
        fact.related = related.map(|other| other as u32);
        if state == State::Selected {
            let used = *first.entry(name).or_insert(file);
            if used != file {
                fact.set(State::Overridden, Reason::HigherPriority, Some(used));
            }
        }
        scan.record(file, fact);
    }
}
