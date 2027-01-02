//! Reads commands at their declaration sites and locates files using only directories and variables
//! the rules can resolve.
use super::{FileRules, hook};
use crate::format::json::{self, Json, Node};
use crate::model::{
    Declaration, Use,
    declaration::{Category, Content, Scope},
};
use crate::reading::{
    Builder, JsonFile,
    command::{self, Base, NoShell, Places, Rule},
};
use crate::sources::{At, Fact, SourceFile};
use std::path::Path;

/// The actual location of this configuration and the project open for this scan. The user's setup
/// page has no project directory.
pub(super) struct Commands<'a> {
    pub rules: &'a dyn FileRules,
    pub config: &'a Path,
    pub project: Option<&'a Path>,
    pub source: &'a SourceFile,
    pub entry: Option<&'a crate::sources::Registered>,
}

impl Commands<'_> {
    /// Gets the directory from registered sources without querying the system for unknown
    /// variables.
    fn base(&self, base: Base) -> Option<&Path> {
        match base {
            Base::Project => self.project,
            Base::Config => Some(self.config),
            Base::Plugin => self.source.plugin_root.as_deref(),
            Base::Data => self.source.plugin_data.as_deref(),
            Base::File => self.entry?.path.parent(),
            Base::FileParent => self.entry?.path.parent()?.parent(),
        }
    }

    /// Checks only declarations with command rules. One setting can contain several formatters or
    /// credential providers.
    pub(super) fn uses(
        &self,
        read: &JsonFile,
        fact: &Fact,
        row: &Declaration,
        b: &mut Builder,
    ) -> Vec<Use> {
        let At::Path(path) = &fact.at else {
            return Vec::new();
        };
        let (key, path) = match &row.content {
            Some(Content::Hook(action)) => (action.handler.as_str(), hook::action_path(path)),
            _ if fact.kind == Category::Hooks => return Vec::new(),
            _ => (fact.key.as_str(), path.as_slice()),
        };
        let Some(rule) = self.rules.command(fact.kind, key, self.source) else {
            return Vec::new();
        };
        let Some(node) = read.node.at(path) else {
            return Vec::new();
        };
        if rule.each {
            json::last_members(node.members().unwrap_or_default())
                .into_iter()
                .flat_map(|entry| self.files(read, &entry.value, &rule, b))
                .collect()
        } else {
            self.files(read, node, &rule, b)
        }
    }

    /// Preserves separate source locations for the command field and the first script argument.
    fn files(&self, read: &JsonFile, node: &Node, rule: &Rule, b: &mut Builder) -> Vec<Use> {
        // A shell command can be the entire string value of a declaration. In that case the
        // declaration points to the command itself.
        let whole = rule.shell && node.as_str().is_some();
        let Some(command) = node.get("command").or(whole.then_some(node)) else {
            return Vec::new();
        };
        if rule.credential && node.get("source").and_then(Node::as_str) != Some("exec") {
            return Vec::new();
        }
        let Some(entry) = self.entry else {
            return Vec::new();
        };
        let root = entry.root.as_path();
        let root = match self.source.scope {
            Scope::Project => self.project,
            Scope::Parent => {
                // An ancestor layer may register a hidden configuration directory. Allow a step
                // back only to its immediate parent on the same project path.
                let parent = root
                    .parent()
                    .filter(|dir| self.project.is_some_and(|p| p.starts_with(dir)));
                Some(if self.project.is_some_and(|p| p.starts_with(root)) {
                    root
                } else {
                    parent.unwrap_or(root)
                })
            }
            Scope::ConfiguredWorkspace | Scope::DefaultWorkspace => Some(root),
            _ => None,
        };
        let mut places = Places {
            roots: b.roots(),
            source: Some((read.file, root.map(Path::to_owned))),
            relative_to: rule
                .relative_to
                .and_then(|base| self.base(base))
                .map(Path::to_owned),
            variables: rule
                .variables
                .iter()
                .map(|&(name, base)| (name, self.base(base).map(Path::to_owned)))
                .collect(),
        };
        if rule.shell {
            places
                .variables
                .push(("HOME", Some(places.roots.home.clone())));
            let Some(line) = read.text(Some(command)) else {
                return Vec::new();
            };
            let mut uses = command::uses_in_shell(&line, &places, b);
            command::locate(&mut uses, &read.written(command), None);
            return uses;
        }
        let Some(mut words) = words(read, command, node.get("args"), rule.credential) else {
            return Vec::new();
        };
        if let Some(base) = places.relative_to.as_ref() {
            for (i, word) in words.iter_mut().enumerate() {
                let resolve = if i == 0 {
                    rule.resolve_program
                } else {
                    rule.resolve_args
                };
                if resolve && word.starts_with("./") {
                    *word = base.join(&*word).to_string_lossy().into_owned();
                }
            }
        }
        if let Some(cwd) = rule.cwd.iter().find_map(|key| node.get(key)) {
            places.relative_to = read
                .text(Some(cwd))
                .and_then(|value| places.directory(&value, rule.home_cwd));
        }
        let mut uses = if rule.credential {
            command::credential_uses(&words[0], Some(&words[1..]), &places, b)
        } else {
            command::uses_in_exact(&words, NoShell::Variables, &places, b)
        };
        let (program, script) = match &command.value {
            Json::Array(list) => (
                read.written(&list[0]),
                read.written_argument(Some(command), 1),
            ),
            _ => (
                read.written(command),
                read.written_argument(node.get("args"), 0),
            ),
        };
        command::locate(&mut uses, &program, script.as_ref());
        uses
    }
}

/// Preserves the original boundaries between the program and its arguments. Splitting the assembled
/// display text again would lose those boundaries.
fn words(
    read: &JsonFile,
    command: &Node,
    args: Option<&Node>,
    credential: bool,
) -> Option<Vec<String>> {
    // The entire credential setting is masked. Pass the original text only to `credential_uses` to
    // locate paths. Mask the paths for display too.
    let text = |node: &Node| {
        if credential {
            node.as_str().map(str::to_owned)
        } else {
            read.text(Some(node))
        }
    };
    if let Json::Array(list) = &command.value {
        if list.is_empty() {
            return None;
        }
        return list.iter().map(text).collect();
    }
    let mut words = vec![text(command)?];
    if let Some(Json::Array(list)) = args.map(|node| &node.value) {
        words.extend(list.iter().map(|arg| text(arg).unwrap_or_default()));
    }
    Some(words)
}
