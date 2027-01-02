//! Collects existing rules, skills, and hooks in a scope and records whether they load. The tool
//! receives this information during reviews and when revising suggestions.

use std::path::Path;

use super::Scan;
use crate::agents::{Known, KnownHelper, KnownRule};
use crate::model::declaration::{Category, Content, State};
use crate::model::{
    Declaration, Detail, DiagnosticReason, FileState, Hook, HookOff, Item, Project, Skill,
    SkillAccess, Source,
};
use crate::rules::effective_kinds;
use crate::sessions::command;

impl Scan {
    /// Lists the setup's rules, skills, commands, and hooks. Without a `project` ID, includes only
    /// global entries. Rules can include a reason for not loading. Helpers report availability.
    pub fn known(&self, setup: &str, project: Option<&str>) -> Known {
        let Some((setup, project)) = self.rule_scope(setup, project) else {
            return Known::default();
        };
        let effective;
        let kinds = if let Some(project) = project {
            effective = effective_kinds(setup, project);
            &effective
        } else {
            &setup.kinds
        };
        let mut known = Known::default();
        for item in kinds.iter().flat_map(|kind| &kind.items) {
            // The same file can appear under several kinds.
            let rule = self.known_rule(item, project);
            known
                .rules
                .extend(rule.filter(|rule| !known.rules.contains(rule)));
            let helper = self.known_helper(item, project);
            known
                .helpers
                .extend(helper.filter(|helper| !known.helpers.contains(helper)));
        }
        if self.access_current() {
            known
        } else {
            Known::default()
        }
    }

    /// Returns a rule item's path, load status, and content with secrets masked.
    fn known_rule(&self, item: &Item, project: Option<&Project>) -> Option<KnownRule> {
        let (mut loads, mut note) = loading(item)?;
        let path = self.open_path(item)?;
        let text = match self.read_file(&item.file) {
            Ok(file) if file.state == FileState::Text => {
                // For an embedded prompt, take only the already masked declaration value. Other
                // hooks and services in the manifest aren't part of the rule.
                match &item.detail {
                    Detail::Declaration(d) => match &d.content {
                        Some(Content::Value(value)) => value.text.clone(),
                        Some(Content::Setting(setting)) => setting.value.text.clone(),
                        _ => file.text,
                    },
                    _ => file.text,
                }
            }
            _ => {
                if loads == Some(true) {
                    loads = None;
                }
                if note.is_none() {
                    note = Some("rule text unavailable".into());
                }
                String::new()
            }
        };
        Some(KnownRule {
            path: path.to_owned(),
            shown: self.shown(item, path, project),
            projects: owner(item, project)
                .map(|project| project.id.clone())
                .into_iter()
                .collect(),
            loads,
            note,
            text,
        })
    }

    /// Returns the name, path, and purpose of a skill, command, or hook item.
    fn known_helper(&self, item: &Item, project: Option<&Project>) -> Option<KnownHelper> {
        let helper = helper(item)?;
        let path = self.open_path(item)?;
        Some(KnownHelper {
            shown: self.shown(item, path, project),
            projects: owner(item, project)
                .map(|project| project.id.clone())
                .into_iter()
                .collect(),
            ..helper
        })
    }

    /// Returns the file containing the item. Excludes credential files and sources that aren't on
    /// disk.
    fn open_path(&self, item: &Item) -> Option<&Path> {
        let entry = self.files.get(&item.file)?;
        let path = entry.source.disk_path()?;
        (!entry.credential && !crate::sources::text::sensitive(path)).then_some(path)
    }

    /// Uses `~` for the home folder and relative paths within the project.
    fn shown(&self, item: &Item, path: &Path, project: Option<&Project>) -> String {
        let shown = self.roots.display(path);
        owner(item, project)
            .and_then(|project| Path::new(&shown).strip_prefix(&project.path).ok())
            .map(|relative| relative.to_string_lossy().into_owned())
            .unwrap_or(shown)
    }
}

/// Returns the project where the item is defined. Personal, plugin, and managed content applies to
/// all projects, so those items yield `None`.
fn owner<'a>(item: &Item, project: Option<&'a Project>) -> Option<&'a Project> {
    project.filter(|_| {
        matches!(
            item.source,
            Source::Project | Source::Local | Source::AutoMemory
        )
    })
}

/// Returns whether the declaration loads if its state makes that clear.
fn declared(row: &Declaration) -> Option<bool> {
    match row.state {
        State::Selected => Some(true),
        State::Disabled | State::Overridden | State::Invalid => Some(false),
        State::Declared | State::Unconfirmed => None,
    }
}

/// Returns the kind, name, availability, and purpose of a skill, command, or hook. The caller adds
/// the path and project. Other items yield `None`.
fn helper(item: &Item) -> Option<KnownHelper> {
    let known = |kind, name: &str, loads, about| {
        Some(KnownHelper {
            kind,
            name: name.to_owned(),
            shown: String::new(),
            projects: Vec::new(),
            loads,
            about,
        })
    };
    match &item.detail {
        Detail::Skill(skill) => known(
            "skill",
            &item.name,
            Some(usable(skill)),
            skill.description.clone(),
        ),
        Detail::Hook(hook) => {
            let does = action(&hook.handler, &hook.runs);
            let about = match &hook.description {
                Some(description) => format!("{description} ({does})"),
                None => does,
            };
            let name = trigger(&hook.event, hook.matcher.as_deref());
            known("hook", &name, runs(hook), Some(about))
        }
        Detail::Declaration(row) => {
            let kind = match row.category {
                Category::Skills => "skill",
                Category::Commands => "command",
                Category::Hooks => "hook",
                _ => return None,
            };
            if let Some(Content::Hook(hook)) = &row.content {
                let name = trigger(&hook.event, hook.matcher.as_deref());
                let does = action(&hook.handler, &hook.runs);
                let about = row.description.clone().unwrap_or(does);
                return known(kind, &name, declared(row), Some(about));
            }
            // An unparsed hook setting may contain a complete command. Omit its value.
            let value = row.value.clone().filter(|_| kind != "hook");
            known(
                kind,
                &item.name,
                declared(row),
                row.description.clone().or(value),
            )
        }
        _ => None,
    }
}

/// Describes when a hook runs, including the event and any restriction to specific actions.
fn trigger(event: &str, matcher: Option<&str>) -> String {
    match matcher.filter(|matcher| !matcher.is_empty()) {
        Some(matcher) => format!("{event}: {matcher}"),
        None => event.to_owned(),
    }
}

/// Describes what a hook runs. Command arguments can contain passwords, so only the program,
/// options, and script path are shown. URLs can carry credentials, so only the handler type is
/// shown. When settings specify `args` separately, `runs` holds a JSON array of the program and its
/// arguments.
fn action(handler: &str, runs: &str) -> String {
    match handler {
        "command" | "process" => serde_json::from_str::<Vec<String>>(runs)
            .map_or_else(|_| command::summary(runs), |words| command::program(&words))
            .filter(|shown| !shown.is_empty())
            .unwrap_or_else(|| handler.to_owned()),
        "prompt" | "agent" | "mcp_tool" | "module" => format!("{handler}: {runs}"),
        _ => handler.to_owned(),
    }
}

/// Returns true if the user or the model can invoke the skill.
fn usable(skill: &Skill) -> bool {
    !matches!(
        skill.access(),
        SkillAccess::Unavailable | SkillAccess::Neither
    )
}

/// Hooks defined in skills or subagents run only when those components are used. Leaves their
/// status unknown, just as when evidence is missing. Hooks missing required fields and hooks the
/// tool skips don't run.
fn runs(hook: &Hook) -> Option<bool> {
    let found = hook.diagnostic.as_ref().map(|found| &found.reason);
    if let Some(DiagnosticReason::RequiredFields { .. } | DiagnosticReason::SkippedHook) = found {
        return Some(false);
    }
    match hook.off {
        None => (found.is_none() && hook.context.is_none()).then_some(true),
        Some(
            HookOff::UnknownPluginOrder
            | HookOff::UnknownHttpUrl
            | HookOff::UnknownProjectHookTrust
            | HookOff::UnknownConfig
            | HookOff::UnknownRequirements,
        ) => None,
        Some(_) => Some(false),
    }
}

/// Distinguishes explicit disabling, conditional loading, and insufficient evidence in the
/// configuration report.
fn loading(item: &Item) -> Option<(Option<bool>, Option<String>)> {
    match &item.detail {
        Detail::Memory(memory) => {
            if let Some(off) = memory.off {
                return Some((Some(false), Some(format!("{off:?}"))));
            }
            if memory.on_demand {
                let note = if memory.paths.is_empty() {
                    "loaded on demand".into()
                } else {
                    format!("loaded for matching paths: {}", memory.paths.join(", "))
                };
                return Some((None, Some(note)));
            }
            Some((Some(true), None))
        }
        Detail::CommandRules(_) => Some((Some(true), None)),
        Detail::Declaration(d)
            if matches!(
                d.category,
                Category::Rules | Category::Instructions | Category::SystemPrompt
            ) =>
        {
            Some((declared(d), Some(d.reason.key().into())))
        }
        _ => None,
    }
}
