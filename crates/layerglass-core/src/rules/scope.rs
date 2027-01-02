//! Shares merged kinds and files within a project query. Tool pages only borrow the report.
//! Switching projects or snapshots discards the old results.

use std::borrow::Cow;

use super::{diagnostics, effective, effective_kinds, shared, shown_setup, uses};
use crate::model::{
    Kind, Project, ProjectConfiguration, Report, ScopeRelations, Setup, SetupFile, SharedSource,
    ShownSetup, ToolId,
};

/// Evidence for one tool in the current scope. Tools with no record of a project don't participate
/// in its relationships.
pub(super) struct Scope<'a> {
    pub tool: ToolId,
    pub(super) setup: &'a Setup,
    /// Empty in the "This Mac" scope.
    pub project: Option<&'a Project>,
    pub kinds: Cow<'a, [Kind]>,
    pub files: Cow<'a, [SetupFile]>,
}

/// Computes only the configurations selected for this query. A missing project can't fall back to
/// global results.
pub(super) fn scopes<'a>(
    report: &'a Report,
    shown: &[ShownSetup],
    project: Option<&str>,
) -> Vec<Scope<'a>> {
    report
        .tools
        .iter()
        .filter_map(|tool| {
            if project.is_none() && tool.status == crate::model::ToolStatus::ProjectOnly {
                return None;
            }
            let setup = shown_setup(tool, shown)?;
            let (project, kinds, files) = if let Some(id) = project {
                let here = super::project_at(tool, setup, id)?;
                let kinds = effective_kinds(setup, here);
                let files = effective::files_for_kinds(setup, here, &kinds);
                (Some(here), Cow::Owned(kinds), Cow::Owned(files))
            } else {
                (
                    None,
                    Cow::Borrowed(setup.kinds.as_slice()),
                    Cow::Borrowed(setup.files.as_slice()),
                )
            };
            Some(Scope {
                tool: tool.id,
                setup,
                project,
                kinds,
                files,
            })
        })
        .collect()
}

/// Gets kinds, files, diagnostics, reverse references, and cross-tool relationships together for
/// the project page. Then transfers the selected tool's kinds without copying all the items.
pub fn project_view(
    report: &Report,
    shown: &[ShownSetup],
    tool: ToolId,
    id: &str,
) -> Option<(ProjectConfiguration, ScopeRelations)> {
    let scopes = scopes(report, shown, Some(id));
    let index = diagnostics::file_index(report);
    let relations = relations(report, &scopes, &index);
    let view = scopes.into_iter().find(|view| view.tool == tool)?;
    let config = diagnostics::configuration(
        &index,
        view.setup,
        view.project?,
        view.kinds.into_owned(),
        view.files.into_owned(),
    );
    Some((config, relations))
}

/// Computes relationships for "This Mac" using only personal and managed evidence from the selected
/// configurations.
pub fn setup_relations(report: &Report, shown: &[ShownSetup]) -> ScopeRelations {
    relations(
        report,
        &scopes(report, shown, None),
        &diagnostics::file_index(report),
    )
}

/// Resolves each tool's effective configuration once. Both query types share the file table and
/// borrow the effective kinds.
pub fn setup_context(
    report: &Report,
    shown: &[ShownSetup],
) -> (Vec<crate::model::SetupDiagnostics>, ScopeRelations) {
    let views = scopes(report, shown, None);
    let files = diagnostics::file_index(report);
    (
        diagnostics::setup_results(&views, &files),
        relations(report, &views, &files),
    )
}

/// Groups entries by source ID and checks whether at least two tools use the source.
/// Neither display names nor identical contents establish a match.
fn relations(
    report: &Report,
    views: &[Scope<'_>],
    files: &std::collections::HashMap<&str, &crate::model::FileMeta>,
) -> ScopeRelations {
    let shared = shared::in_scope(report, views, files);
    let entries = views.iter().flat_map(|view| {
        let selected = shared::loaded_files(
            &view.kinds,
            view.project.and_then(|p| p.settings.as_ref()),
            true,
        );
        view.files.iter().filter_map(move |path| {
            let meta = files.get(path.file.as_str())?;
            Some(super::identities::Entry {
                identity: &meta.real,
                tool: view.tool.code,
                file: &path.file,
                selected: !path.idle && !path.linked && selected.contains(path.file.as_str()),
            })
        })
    });
    let items_of = shared::file_items(views);
    let mut sources: Vec<_> = super::identities::shared(entries)
        .into_iter()
        .map(|(real, items)| {
            let mut readers = items.iter().filter(|e| e.selected).map(|e| e.tool);
            let applicable = readers
                .next()
                .is_some_and(|first| readers.any(|tool| tool != first));
            SharedSource {
                real: real.to_owned(),
                applicable,
                entries: items
                    .into_iter()
                    .map(|e| {
                        let item = items_of.get(&(e.tool, e.file));
                        crate::model::SourceEntry {
                            tool: ToolId { code: e.tool },
                            file: e.file.to_owned(),
                            selected: e.selected,
                            item: item.map(|(item, _)| item.id.clone()),
                            kind: item.map(|(_, kind)| *kind),
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    sources.sort_by(|a, b| {
        b.applicable.cmp(&a.applicable).then_with(|| {
            files[a.entries[0].file.as_str()]
                .path
                .cmp(&files[b.entries[0].file.as_str()].path)
        })
    });
    ScopeRelations {
        used_by: uses::in_scope(views),
        shared,
        sources,
    }
}
