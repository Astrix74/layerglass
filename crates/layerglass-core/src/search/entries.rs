//! Describes what the search box can find directly. This includes tools, kinds, items, and files in
//! each displayed setup, plus each project and its own additions. Each entry carries searchable
//! text and a weight for each matching field. The reader core searches file contents. See
//! `lines.rs` for how matching lines are assigned to pages.
//!
//! The interface builds result subtitles showing location and source from IDs. Only IDs and titles
//! are supplied here.

use std::collections::{HashMap, HashSet};

use super::query::{kind_words, tool_words};
use crate::model::declaration::{Content, State};
use crate::model::{
    Bilingual, Declaration, Detail, Field, FileMeta, Found, Item, KindId, KindInfo, Language,
    PluginState, Report, SearchResult, ToolId, Value,
};
use crate::rules::shown_setup;
use crate::{kind_info, setting_sentence, tool_name};

/// Weight for a name match.
const NAME: f64 = 1.0;
/// Weight for a match on another name for a tool or kind.
const OTHER_WORD: f64 = 0.95;
/// Weight for a match on an invocation name, such as a skill's `/command`, a plugin ID, or a hook
/// event.
const COMMAND: f64 = 0.9;
/// Weight for a custom theme label match.
const LABEL: f64 = 0.85;
/// Weight for a detail match, such as an MCP server's command or URL, a keyboard shortcut's context
/// or action, or what a hook runs.
const DETAIL: f64 = 0.75;
/// Weight for a match on the containing file's name.
const FILE_NAME: f64 = 0.7;
/// Weight for a match on the containing file's path.
const FILE_PATH: f64 = 0.5;
/// Weight for a description match, including a file's `description`, a key description, or a field
/// value.
const DESCRIPTION: f64 = 0.45;

/// An entry the search box can find.
pub(super) struct Entry {
    /// The result returned for a match. Scoring fills in the score and match location.
    pub result: SearchResult,
    /// Searchable text paired with the weight multiplier for each match. Empty text is ignored.
    pub fields: Vec<(String, f64)>,
    /// Whether the entry is in use. Only items can be inactive. Tools, kinds, files, and projects
    /// always count as in use. Active items have a small advantage when other scores are equal.
    pub in_use: bool,
}

/// Creates an unscored result with the type of match, tool, and title. Other IDs start empty.
pub(super) fn result(found: Found, tool: ToolId, title: &str) -> SearchResult {
    SearchResult {
        found,
        tool,
        project: None,
        kind: None,
        item: None,
        file: None,
        line: None,
        revision: None,
        title: title.to_owned(),
        score: 0.0,
        hits: Vec::new(),
    }
}

/// Returns the current tool's kind name in the interface language.
fn kind_name(info: &KindInfo, language: Language) -> &str {
    match language {
        Language::En => info.name.en.as_str(),
        Language::Zh => info.name.zh.as_str(),
    }
}

/// Collects all names and masked scalar text in a value for field searches.
fn value_text(value: &Value) -> String {
    let mut words = vec![value.text.as_str()];
    for entry in &value.entries {
        if let Some(name) = &entry.name {
            words.push(name);
        }
        words.push(&entry.text);
    }
    words.join(" ")
}

/// Joins field names and full values from the file into one string with the description weight.
fn field_values(fields: &[Field]) -> (String, f64) {
    let words: Vec<String> = fields
        .iter()
        .map(|field| format!("{} {}", field.name, value_text(&field.value)))
        .collect();
    (words.join(" "), DESCRIPTION)
}

/// Pairs optional text with `weight`.
fn optional(text: Option<&str>, weight: f64) -> (String, f64) {
    (text.unwrap_or_default().to_owned(), weight)
}

/// Makes a key searchable by its description in both English and Chinese.
fn sentence(found: Option<&Bilingual>) -> [(String, f64); 2] {
    match found {
        Some(text) => [
            (text.en.clone(), DESCRIPTION),
            (text.zh.clone(), DESCRIPTION),
        ],
        None => [(String::new(), DESCRIPTION), (String::new(), DESCRIPTION)],
    }
}

/// Searches only the descriptions and content shown in the item. For server environment variables
/// and request headers, includes only the names.
fn declaration_fields(name: &str, fact: &Declaration) -> Vec<(String, f64)> {
    let mut fields = Vec::new();
    if let Some(text) = &fact.description {
        fields.push((text.clone(), DESCRIPTION));
    }
    if !fact.fields.is_empty() {
        fields.push(field_values(&fact.fields));
    }
    match &fact.content {
        Some(Content::Setting(setting)) => {
            let description = setting
                .doc_key
                .as_deref()
                .and_then(|key| setting_sentence(fact.tool, setting.domain, key));
            fields.extend(sentence(description));
            fields.push((value_text(&setting.value), DESCRIPTION));
        }
        Some(Content::Value(value)) => fields.push((value_text(value), DESCRIPTION)),
        Some(Content::Server(server)) => {
            fields.push(optional(server.command.as_deref(), DETAIL));
            fields.push(optional(server.url.as_deref(), DETAIL));
            for map in server.env.iter().chain(&server.headers) {
                fields.extend(
                    map.entries
                        .iter()
                        .filter(|entry| entry.depth == 0)
                        .filter_map(|entry| entry.name.as_ref())
                        .map(|name| (name.clone(), DETAIL)),
                );
            }
        }
        Some(Content::Hook(hook)) => {
            fields.push((hook.event.clone(), COMMAND));
            if hook.event != name {
                fields.push((name.to_owned(), COMMAND));
            }
            fields.push(optional(hook.matcher.as_deref(), COMMAND));
            fields.push((hook.runs.clone(), DETAIL));
        }
        None => fields.push(optional(fact.value.as_deref(), DESCRIPTION)),
    }
    fields
}

/// Returns searchable fields beyond the item's name and containing file. All values have secrets
/// masked.
fn item_fields(tool: ToolId, item: &Item) -> Vec<(String, f64)> {
    match &item.detail {
        Detail::Declaration(fact) => declaration_fields(&item.name, fact),
        Detail::Memory(memory) => vec![optional(memory.hint.as_deref(), DESCRIPTION)],
        Detail::Setting(setting) => {
            let mut fields = sentence(setting.topic.as_ref().and_then(|_| {
                setting_sentence(tool, crate::model::ConfigDomain::Config, &setting.key)
            }))
            .to_vec();
            fields.push((value_text(&setting.value), DESCRIPTION));
            fields
        }
        Detail::Keybinding(binding) => vec![
            (binding.context.clone(), DETAIL),
            optional(binding.action.as_deref(), DETAIL),
        ],
        Detail::Theme(theme) => vec![optional(theme.label.as_deref(), LABEL)],
        Detail::Skill(skill) => vec![
            (skill.command.clone(), COMMAND),
            optional(skill.description.as_deref(), DESCRIPTION),
            field_values(&skill.fields),
        ],
        Detail::LanguageServer(server) => {
            vec![
                (server.command.clone(), DETAIL),
                field_values(&server.fields),
            ]
        }
        Detail::Plugin(plugin) => vec![
            (plugin.plugin_id.clone(), COMMAND),
            (plugin.marketplace.clone(), DETAIL),
            optional(plugin.description.as_deref(), DESCRIPTION),
            field_values(&plugin.fields),
        ],
        Detail::OutputStyle(style) => vec![
            optional(style.description.as_deref(), DESCRIPTION),
            field_values(&style.fields),
        ],
        Detail::McpServer(server) => vec![
            optional(server.command.as_deref(), DETAIL),
            optional(server.url.as_deref(), DETAIL),
            field_values(&server.fields),
        ],
        Detail::Subagent(agent) => vec![
            optional(agent.scoped_name.as_deref(), COMMAND),
            optional(agent.description.as_deref(), DESCRIPTION),
            field_values(&agent.fields),
        ],
        Detail::Workflow(workflow) => vec![
            (workflow.command.clone(), COMMAND),
            optional(workflow.description.as_deref(), DESCRIPTION),
            (workflow.phases.join(" "), DESCRIPTION),
        ],
        Detail::Hook(hook) => vec![
            (hook.event.clone(), COMMAND),
            optional(hook.matcher.as_deref(), COMMAND),
            (hook.runs.clone(), DETAIL),
            optional(hook.description.as_deref(), DESCRIPTION),
            field_values(&hook.fields),
        ],
        Detail::ConfigKey(key) => {
            let lookup = |written: &str| setting_sentence(tool, key.domain, written);
            let mut fields = sentence(key.doc_key.as_deref().and_then(lookup)).to_vec();
            fields.push((value_text(&key.value), DESCRIPTION));
            fields
        }
        Detail::Memories(memory) => vec![(memory.folder.path.clone(), FILE_PATH)],
        Detail::CommandRules(rules) => {
            let patterns: Vec<&str> = rules
                .allow
                .iter()
                .chain(&rules.prompt)
                .chain(&rules.forbidden)
                .map(|rule| rule.pattern.as_str())
                .collect();
            vec![(patterns.join(" "), DESCRIPTION)]
        }
    }
}

/// Determines whether to apply the inactive ranking penalty. For declarations, `Selected` and
/// unchecked `Declared` entries avoid it, while `Unconfirmed`, disabled, invalid, and overridden
/// entries receive it.
fn in_use(item: &Item) -> bool {
    match &item.detail {
        // If the load conditions haven't been checked, there's no evidence against use. Rank these
        // items alongside active ones.
        Detail::Declaration(fact) => matches!(fact.state, State::Selected | State::Declared),
        Detail::Memory(memory) => memory.off.is_none(),
        Detail::Skill(skill) => skill.loads(),
        Detail::Plugin(plugin) => plugin.state == PluginState::On,
        Detail::McpServer(server) => server.off.is_none() && server.diagnostic.is_none(),
        Detail::Subagent(agent) => agent.skip.is_none(),
        Detail::Hook(hook) => hook.off.is_none(),
        // These items have no separate switches. When a key occurs in several places, the project
        // page checks the merged value.
        Detail::Setting(_)
        | Detail::Keybinding(_)
        | Detail::Theme(_)
        | Detail::LanguageServer(_)
        | Detail::OutputStyle(_)
        | Detail::Workflow(_)
        | Detail::ConfigKey(_)
        | Detail::Memories(_)
        | Detail::CommandRules(_) => true,
    }
}

/// Builds an entry searchable by name, the fields above, the containing file's name and path, and
/// the name of the plugin that supplied it. `project` is the project page's ID or `None` on a tool
/// page.
fn item_entry(
    item: &Item,
    kind: KindId,
    project: Option<&str>,
    tool: ToolId,
    files: &HashMap<&str, &FileMeta>,
    names: &HashMap<&str, &str>,
) -> Entry {
    let name = if let Detail::Declaration(fact) = &item.detail
        && let Some(Content::Hook(hook)) = &fact.content
    {
        hook.runs
            .lines()
            .next()
            .filter(|line| !line.is_empty())
            .unwrap_or(&item.name)
    } else {
        &item.name
    };
    let mut fields = vec![(name.to_owned(), NAME)];
    fields.extend(item_fields(tool, item));
    if let Some(file) = files.get(item.file.as_str()) {
        fields.push((file.name.clone(), FILE_NAME));
        fields.push((file.path.clone(), FILE_PATH));
    }
    if let Some(plugin) = item.plugin.as_deref().and_then(|id| names.get(id)) {
        fields.push(((*plugin).to_owned(), DESCRIPTION));
    }
    let mut shown = result(Found::Item, tool, name);
    shown.kind = Some(kind);
    shown.item = Some(item.id.clone());
    shown.project = project.map(str::to_owned);
    Entry {
        result: shown,
        fields,
        in_use: in_use(item),
    }
}

/// Visits tools, kinds, items, projects, and files in the selected scope, including tools found
/// only in a visible preview. Lists each file once per tool. Kind titles use `language`.
pub(super) fn visit(
    report: &Report,
    selection: super::SearchSelection<'_>,
    language: Language,
    listed_projects: &HashSet<String>,
    tools: &[ToolId],
    cancelled: &impl Fn() -> bool,
    mut visit: impl FnMut(Entry),
) {
    let files: HashMap<&str, &FileMeta> = report
        .files
        .iter()
        .take_while(|_| !cancelled())
        .map(|file| (file.id.as_str(), file))
        .collect();
    for tool in report
        .tools
        .iter()
        .filter(|tool| tools.is_empty() || tools.contains(&tool.id))
    {
        if cancelled() {
            return;
        }
        let Some(setup) = shown_setup(tool, selection.shown).filter(|_| {
            tool.available()
                || (tool.status == crate::model::ToolStatus::ProjectOnly
                    && !matches!(selection.range, super::SearchRange::Local))
        }) else {
            continue;
        };
        // Project pages support navigation only to merged items. Original source files can still be
        // searched and located independently.
        let effective;
        let mut project_files = None;
        let kinds = if let super::SearchRange::Project(id) = selection.range {
            let Some(project) = crate::rules::project_at(tool, setup, id) else {
                continue;
            };
            effective = crate::rules::effective_kinds(setup, project);
            // Both filename and content matches must point only to sources currently listed for
            // this project. Don't bring back personal references the project replaced.
            project_files = Some(crate::rules::files_for_kinds(setup, project, &effective));
            &effective
        } else {
            &setup.kinds
        };
        let names: HashMap<&str, &str> = kinds
            .iter()
            .filter(|kind| matches!(kind.id, KindId::Plugins | KindId::CodexPlugins))
            .flat_map(|kind| &kind.items)
            .take_while(|_| !cancelled())
            .map(|item| (item.id.as_str(), item.name.as_str()))
            .collect();
        let name = tool_name(tool.id);
        let mut fields = vec![(name.to_owned(), NAME)];
        fields.extend(
            tool_words(tool.id)
                .iter()
                .map(|word| ((*word).to_owned(), OTHER_WORD)),
        );
        let mut target = result(Found::Tool, tool.id, name);
        if tool.status == crate::model::ToolStatus::ProjectOnly {
            let Some(project) = setup
                .projects
                .iter()
                .find(|p| p.preview && listed_projects.contains(&p.id))
            else {
                continue;
            };
            target.project = Some(project.id.clone());
        }
        visit(Entry {
            result: target,
            fields,
            in_use: true,
        });
        for kind in kinds {
            if cancelled() {
                return;
            }
            if let Some(info) = kind_info(tool.id, kind.id) {
                let name = kind_name(info, language);
                let mut fields = vec![(name.to_owned(), NAME)];
                fields.extend(kind_words(info).map(|word| (word.to_owned(), OTHER_WORD)));
                let mut shown = result(Found::Kind, tool.id, name);
                shown.kind = Some(kind.id);
                visit(Entry {
                    result: shown,
                    fields,
                    in_use: true,
                });
            }
            for item in &kind.items {
                if cancelled() {
                    return;
                }
                visit(item_entry(item, kind.id, None, tool.id, &files, &names));
            }
        }
        let mut listed: HashSet<&str> = HashSet::new();
        // A file is searchable by name and path.
        let mut file_entry = |id: &str, project: Option<&str>| -> Option<Entry> {
            let file = files.get(id)?;
            if !listed.insert(file.id.as_str()) {
                return None;
            }
            let mut shown = result(Found::File, tool.id, &file.name);
            shown.file = Some(file.id.clone());
            shown.project = project.map(str::to_owned);
            Some(Entry {
                result: shown,
                fields: vec![(file.name.clone(), NAME), (file.path.clone(), FILE_PATH)],
                in_use: true,
            })
        };
        for file in project_files.as_deref().unwrap_or(&setup.files) {
            if cancelled() {
                return;
            }
            if let Some(entry) = file_entry(&file.file, None) {
                visit(entry);
            }
        }
        for project in &setup.projects {
            if cancelled() {
                return;
            }
            if project.gone
                || !tool.has_project_context()
                || !listed_projects.contains(project.id.as_str())
            {
                continue;
            }
            let mut shown = result(Found::Project, tool.id, &project.name);
            shown.project = Some(project.id.clone());
            visit(Entry {
                result: shown,
                fields: vec![
                    (project.name.clone(), NAME),
                    (project.path.clone(), FILE_PATH),
                ],
                in_use: true,
            });
            for kind in project
                .kinds
                .iter()
                .filter(|_| matches!(selection.range, super::SearchRange::All))
            {
                for item in &kind.items {
                    if cancelled() {
                        return;
                    }
                    visit(item_entry(
                        item,
                        kind.id,
                        Some(&project.id),
                        tool.id,
                        &files,
                        &names,
                    ));
                }
            }
            if project_files.is_some() {
                continue;
            }
            for file in &project.files {
                if cancelled() {
                    return;
                }
                if let Some(entry) = file_entry(&file.file, Some(&project.id)) {
                    visit(entry);
                }
            }
        }
    }
}
