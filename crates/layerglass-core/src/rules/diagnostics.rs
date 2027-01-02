//! Uses evidence already read for a tool or project to locate configuration errors and explain why
//! some details can't be confirmed.

use std::collections::{HashMap, HashSet};

use crate::model::declaration::Reason;
use crate::model::ids;
use crate::model::{
    ConfigurationDiagnostic, Detail, DiagnosticReason, DiagnosticSource, DiagnosticState, FileMeta,
    FileRole, FileState, Kind, KindId, Lines, Project, ProjectConfiguration, ProjectSettings,
    Report, Setup, SetupDiagnostics, SetupFile, ShownSetup,
};

use super::{effective, effective_kinds};

/// Extracts confirmed fields and evidence of references from the original configuration items.
mod entries;
pub(super) use entries::EffectiveReferences;

/// Computes diagnostics only for the configuration currently displayed on each tool page. The
/// project query computes each project's diagnostics when it opens.
pub fn setup_diagnostics(report: &Report, shown: &[ShownSetup]) -> Vec<SetupDiagnostics> {
    setup_results(
        &super::scope::scopes(report, shown, None),
        &file_index(report),
    )
}

/// Uses the scope and file table built by the caller so diagnostics and relationships share one
/// index.
pub(super) fn setup_results(
    views: &[super::scope::Scope<'_>],
    files: &HashMap<&str, &FileMeta>,
) -> Vec<SetupDiagnostics> {
    views
        .iter()
        .map(|view| {
            let setup = view.setup;
            let diagnostics =
                diagnostics(files, &setup.kinds, &setup.files, None, (&setup.id, None));
            SetupDiagnostics {
                facts: crate::model::ScopeFacts::from_scope(&setup.kinds, &diagnostics, None),
                tool: view.tool,
                setup: setup.id.clone(),
                diagnostics,
            }
        })
        .collect()
}

/// Uses the effective kinds computed here for both files and diagnostics on the project page,
/// without recomputing them or reading again.
pub fn project_configuration(
    report: &Report,
    setup: &Setup,
    project: &Project,
) -> ProjectConfiguration {
    let kinds = effective_kinds(setup, project);
    let files = effective::files_for_kinds(setup, project, &kinds);
    configuration(&file_index(report), setup, project, kinds, files)
}

/// Takes kinds and files from the same merge so diagnostics refer to the version shown in the
/// window.
pub(super) fn configuration(
    index: &HashMap<&str, &FileMeta>,
    setup: &Setup,
    project: &Project,
    kinds: Vec<Kind>,
    files: Vec<SetupFile>,
) -> ProjectConfiguration {
    let codex_mcp_project = project.kinds.iter().any(|kind| kind.id == KindId::CodexMcp);
    let diagnostics = diagnostics(
        index,
        &kinds,
        &files,
        project.settings.as_ref(),
        (&setup.id, codex_mcp_project.then_some(project.id.as_str())),
    );
    ProjectConfiguration {
        kinds,
        files,
        settings: project.settings.clone(),
        diagnostics,
    }
}

/// Indexes metadata by registered file ID.
pub(super) fn file_index(report: &Report) -> HashMap<&str, &FileMeta> {
    report
        .files
        .iter()
        .map(|file| (file.id.as_str(), file))
        .collect()
}

/// Checks sources in use first. If several links lead to the same physical file, keeps the path in
/// use.
fn diagnostics(
    files: &HashMap<&str, &FileMeta>,
    kinds: &[Kind],
    scope: &[SetupFile],
    settings: Option<&ProjectSettings>,
    context: (&str, Option<&str>),
) -> Vec<ConfigurationDiagnostic> {
    let declarations = || {
        let items = kinds.iter().flat_map(|kind| &kind.items);
        items.filter_map(|item| match &item.detail {
            Detail::Declaration(fact) => Some((item.file.as_str(), fact)),
            _ => None,
        })
    };
    // A blocked entry point gets one file diagnostic with the original reason. Avoid adding a
    // generic read error.
    let blocked: HashMap<_, _> = declarations()
        .filter_map(|(file, fact)| Some((file, fact.problem?)))
        .collect();
    // If the tool itself skips an oversized file, the item already explains why. Skip the
    // additional notice that we didn't finish reading it.
    let oversized: HashSet<_> = declarations()
        .filter(|(_, fact)| fact.reason == Reason::TooLarge)
        .map(|(file, _)| file)
        .collect();
    // If the tool substitutes placeholders before parsing, a syntax error here may disappear after
    // substitution.
    let undecided: HashSet<_> = declarations()
        .filter(|(_, fact)| fact.reason == Reason::UnsupportedFormat)
        .map(|(file, _)| file)
        .collect();
    let mut owned = HashMap::new();
    let mut unread: HashMap<&str, Vec<KindId>> = HashMap::new();
    for kind in kinds {
        for file in kind
            .files
            .iter()
            .map(String::as_str)
            .chain(kind.items.iter().map(|i| i.file.as_str()))
        {
            owned.entry(file).or_insert(kind.id);
        }
        for file in &kind.unread {
            unread.entry(file).or_default().push(kind.id);
        }
    }
    let mut positions = HashMap::<String, usize>::new();
    let mut out: Vec<ConfigurationDiagnostic> = Vec::new();
    let file_problems = scope
        .iter()
        .filter(|file| !file.idle)
        .chain(scope.iter().filter(|file| file.idle))
        .filter(|file| !file.linked)
        .filter_map(|entry| {
            let file = *files.get(entry.file.as_str())?;
            if file.state == FileState::TooLarge && oversized.contains(file.id.as_str()) {
                return None;
            }
            let affected = unread.get(file.id.as_str()).map_or(&[][..], Vec::as_slice);
            let owner = file
                .role
                .map(role_kind)
                // Another tool may give the same file a special role. This page can link only to
                // kinds belonging to the current tool.
                .filter(|owner| kinds.iter().any(|kind| kind.id == *owner))
                .or_else(|| owned.get(file.id.as_str()).copied())
                .or_else(|| affected.first().copied())
                .or_else(|| {
                    (file.error.is_some() || file.state == FileState::UncheckedDirectory)
                        .then(|| entry.kinds.first().copied())
                        .flatten()
                })?;
            let mut issue = file_diagnostic(file, owner, affected, entry.idle)?;
            if let Some(&problem) = blocked.get(file.id.as_str()) {
                issue.reason = DiagnosticReason::Reference { problem };
                issue.id = ids::id('d', &[&file.id, "blocked"]);
            }
            if undecided.contains(file.id.as_str()) {
                issue.state = DiagnosticState::Unknown;
            }
            // Some kinds have no items precisely because reading the switch failed. In that case we
            // can't infer dependencies from the items.
            if !entry.idle && file.role != Some(FileRole::CodexProfile) {
                for &dependent in consumers(file, owner, settings.is_some()) {
                    if !issue.affected.contains(&dependent)
                        && kinds.iter().any(|k| k.id == dependent)
                    {
                        issue.affected.push(dependent);
                    }
                }
            } else {
                issue.affected.clear();
            }
            Some(issue)
        });
    let definitions = scope
        .iter()
        .filter_map(|entry| {
            let file = *files.get(entry.file.as_str())?;
            let affected = unread.get(file.id.as_str()).map_or(&[][..], Vec::as_slice);
            Some(
                file.definition_issues
                    .iter()
                    // Another tool may also reference the same file in its text. Attribute
                    // structural issues only to the kind that declares the file.
                    .filter(|issue| kinds.iter().any(|kind| kind.id == issue.kind))
                    .filter(move |issue| {
                        issue.contexts.is_empty()
                            || issue.contexts.iter().any(|range| {
                                range.setup == context.0 && range.project.as_deref() == context.1
                            })
                    })
                    .map(move |issue| ConfigurationDiagnostic {
                        id: ids::id('d', &[&file.real, &issue.issue.key]),
                        kind: issue.kind,
                        state: if entry.idle {
                            DiagnosticState::Inactive
                        } else {
                            DiagnosticState::Problem
                        },
                        reason: issue.issue.reason.clone(),
                        target: None,
                        source: DiagnosticSource {
                            file: file.id.clone(),
                            item: issue.item.clone(),
                            lines: issue.issue.written.as_ref().map(|written| written.lines),
                        },
                        related: Vec::new(),
                        aliases: Vec::new(),
                        affected: affected
                            .iter()
                            .copied()
                            .filter(|kind| *kind != issue.kind)
                            .collect(),
                        blocks_configuration: issue.issue.blocks_configuration,
                    }),
            )
        })
        .flatten();
    let (mut blocking, mut lighter): (Vec<_>, Vec<_>) =
        definitions.partition(|issue: &ConfigurationDiagnostic| issue.blocks_configuration);
    lighter.extend(entries::diagnostics(kinds, scope, settings, files));
    for issue in &mut blocking {
        attribute(issue, kinds);
        lighter.retain(|other| !is_same_place(issue, other));
    }
    for diagnostic in file_problems.chain(blocking).chain(lighter) {
        if let Some(&position) = positions.get(&diagnostic.id) {
            let existing = &mut out[position];
            if existing.source.file != diagnostic.source.file
                && !existing.aliases.contains(&diagnostic.source.file)
            {
                existing.aliases.push(diagnostic.source.file);
            }
            for affected in diagnostic.affected {
                if affected != existing.kind && !existing.affected.contains(&affected) {
                    existing.affected.push(affected);
                }
            }
        } else {
            positions.insert(diagnostic.id.clone(), out.len());
            out.push(diagnostic);
        }
    }
    out
}

/// Attributes an issue with no explicit item to the smallest item containing the affected lines so
/// the list can flag the right row.
fn attribute(issue: &mut ConfigurationDiagnostic, kinds: &[Kind]) {
    let (None, Some(lines)) = (&issue.source.item, issue.source.lines) else {
        return;
    };
    let items = kinds
        .iter()
        .filter(|kind| kind.id == issue.kind)
        .flat_map(|kind| &kind.items);
    let around = items.filter_map(|item| {
        let whole = item.lines.filter(|_| item.file == issue.source.file)?;
        (whole.from <= lines.from && lines.to <= whole.to).then_some((whole.to - whole.from, item))
    });
    issue.source.item = around
        .min_by_key(|(length, _)| *length)
        .map(|(_, item)| item.id.clone());
}

/// Checks whether two issues refer to the same location. If the issue blocks the entire
/// configuration, there's no need to report that the individual item is unusable too.
fn is_same_place(issue: &ConfigurationDiagnostic, other: &ConfigurationDiagnostic) -> bool {
    issue.kind == other.kind
        && issue.source.file == other.source.file
        && issue.source.lines.is_some()
        && issue.source.lines == other.source.lines
}

/// Determines indirect dependencies from the role of a native configuration file. Only read
/// failures in the active configuration affect other kinds. A single invalid field or an alternate
/// configuration doesn't affect them.
fn consumers(file: &FileMeta, owner: KindId, project: bool) -> &'static [KindId] {
    use KindId::*;
    match (owner, file.role) {
        // The effective settings supply `instructionFiles`, exclusion rules, and plugin switches.
        // Personal keyboard shortcuts have no bearing on these decisions.
        (
            Settings,
            Some(
                FileRole::UserSettings
                | FileRole::ManagedSettings
                | FileRole::ProjectSettings
                | FileRole::LocalSettings,
            ),
        ) => &[
            ClaudeMd,
            OutputStyles,
            Skills,
            CodeIntelligence,
            Mcp,
            Subagents,
            Workflows,
            Messaging,
            Hooks,
            Plugins,
        ],
        (Settings, Some(FileRole::GlobalConfig)) => &[Mcp],
        (Plugins, None)
            if matches!(
                file.name.as_str(),
                "installed_plugins.json"
                    | "known_marketplaces.json"
                    | "known_marketplaces_claudeai.json"
                    | "marketplace.json"
                    | "plugin.json"
            ) =>
        {
            &[
                OutputStyles,
                Skills,
                CodeIntelligence,
                Mcp,
                Subagents,
                Workflows,
                Hooks,
            ]
        }
        // Codex can discover personal instruction files directly. Project instructions also depend
        // on fallback filenames and the byte budget.
        (
            CodexConfig,
            Some(
                FileRole::CodexConfig
                | FileRole::CodexManagedConfig
                | FileRole::CodexSystemConfig
                | FileRole::CodexProjectConfig,
            ),
        ) => {
            if project {
                &[
                    CodexInstructions,
                    CodexMemories,
                    CodexSkills,
                    CodexMcp,
                    CodexPlugins,
                    CodexHooks,
                ]
            } else {
                &[
                    CodexMemories,
                    CodexSkills,
                    CodexMcp,
                    CodexPlugins,
                    CodexHooks,
                ]
            }
        }
        (CodexConfig, Some(FileRole::CodexRequirements)) => {
            &[CodexSkills, CodexMcp, CodexPlugins, CodexHooks]
        }
        (CodexPlugins, None) if file.name == "plugin.json" => &[CodexSkills, CodexMcp, CodexHooks],
        _ => &[],
    }
}

/// Attributes the root cause to the settings file's own kind even when the file affects both Hooks
/// and MCP.
fn role_kind(role: FileRole) -> KindId {
    match role {
        FileRole::UserSettings
        | FileRole::ManagedSettings
        | FileRole::GlobalConfig
        | FileRole::Keybindings
        | FileRole::ProjectSettings
        | FileRole::LocalSettings => KindId::Settings,
        FileRole::CodexConfig
        | FileRole::CodexProfile
        | FileRole::CodexProjectConfig
        | FileRole::CodexSystemConfig
        | FileRole::CodexManagedConfig
        | FileRole::CodexRequirements => KindId::CodexConfig,
        FileRole::CodexInstructions => KindId::CodexInstructions,
    }
}

/// Distinguishes a configuration error from an incomplete read by Layerglass. Whether a profile is
/// in use depends on launch arguments.
fn file_diagnostic(
    file: &FileMeta,
    kind: KindId,
    affected: &[KindId],
    idle: bool,
) -> Option<ConfigurationDiagnostic> {
    let (reason, known, rule) = match (file.error, file.state) {
        (Some(error), _) if error.code.is_limit() => (DiagnosticReason::Limit, false, "limit"),
        (Some(error), _) => (DiagnosticReason::Syntax { error }, true, "syntax"),
        (None, FileState::TooLarge) => (DiagnosticReason::Limit, false, "limit"),
        (None, FileState::InvalidPlist) => (DiagnosticReason::InvalidPlist, true, "plist"),
        (None, FileState::InvalidPreference) => {
            (DiagnosticReason::InvalidPreference, true, "preference")
        }
        (None, FileState::UncheckedDirectory | FileState::Unreadable | FileState::Binary) => {
            (DiagnosticReason::Unreadable, false, "unreadable")
        }
        (None, FileState::Text | FileState::PrivateText | FileState::Sensitive) => return None,
    };
    let state = match (known, idle || file.role == Some(FileRole::CodexProfile)) {
        (false, _) => DiagnosticState::Unknown,
        (true, true) => DiagnosticState::Inactive,
        (true, false) => DiagnosticState::Problem,
    };
    // If any active `config.toml` is malformed, Codex rejects the entire configuration.
    // <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs#L738>
    let blocks_configuration = state == DiagnosticState::Problem
        && matches!(reason, DiagnosticReason::Syntax { .. })
        && matches!(
            file.role,
            Some(
                FileRole::CodexConfig
                    | FileRole::CodexSystemConfig
                    | FileRole::CodexManagedConfig
                    | FileRole::CodexProjectConfig
            )
        );
    Some(ConfigurationDiagnostic {
        id: ids::id('d', &[&file.real, &format!("{:?}", file.lang), rule]),
        kind,
        state,
        reason,
        target: None,
        source: DiagnosticSource {
            file: file.id.clone(),
            item: None,
            lines: file.error.map(|error| Lines {
                from: error.line,
                to: error.line,
            }),
        },
        related: Vec::new(),
        aliases: Vec::new(),
        affected: affected
            .iter()
            .copied()
            .filter(|other| *other != kind)
            .collect(),
        blocks_configuration,
    })
}
