//! An eighth test adapter registers just one project file to verify that the shared interface needs
//! no tool-specific branches.
#![allow(clippy::disallowed_methods)]
use crate::{
    model::{Language, ToolId},
    rules, *,
};
use std::sync::Arc;

pub(super) const SAMPLE: crate::tools::ToolInfo = crate::tools::ToolInfo {
    texts: None,
    code: 700,
    name: "Sample",
    key: "sample",
    aliases: &["sample"],
    docs: crate::tools::DocsPage::english("https://example.invalid/"),
    root: ".sample",
    project_files: &[".sample-settings.json"],
    command: "sample",
    extra_bins: &[],
    desktop_brew: &[],
    desktop_cli: None,
    config_env: None,
    folder_markers: &[],
    desktop: &[],
    bundle_id: None,
    client_preference: crate::tools::ClientPreference::DiscoveryOrder,
    brew: &[],
    npm: &[],
    places: &[],
};

/// Requires only rules and a registry entry. The scanner needs no changes.
pub(super) struct Sample;
impl crate::tools::FileRules for Sample {
    fn info(&self) -> &'static crate::tools::ToolInfo {
        &SAMPLE
    }
    fn sessions(&self) -> Option<&'static dyn crate::sessions::SessionFormat> {
        None
    }
    fn agent(&self) -> Option<&'static dyn crate::agents::AgentCommand> {
        None
    }
    fn collect(
        &self,
        scan: &mut crate::sources::Discovery<'_>,
        _record: Option<&crate::tools::ProjectRecord>,
    ) {
        use crate::model::declaration::{Category, Reason, Scope, State};
        use crate::sources::Fact;
        if let Some(project) = scan.project {
            scan.layer(Scope::Project, project.into());
            for file in SAMPLE.project_files {
                scan.file(file, Category::Settings);
            }
            for i in 0..scan.catalog.files.len() {
                if scan.catalog.files[i].problem.is_some() {
                    scan.incomplete_source(i);
                } else if let Some(doc) = scan.json(i) {
                    for key in doc.data.as_object().into_iter().flat_map(|map| map.keys()) {
                        let at = doc.at(&[key]);
                        scan.record(
                            i,
                            Fact::new(
                                Category::Settings,
                                key,
                                State::Selected,
                                Reason::DeclaredHere,
                                at,
                            ),
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_project_only_adapter_can_refresh_search_diagnose_and_revoke() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let roots = Roots {
        home: base.join("home"),
        system: base.join("system"),
        user_name: None,
        added: vec![],
    };
    let _scope = ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]));
    let repo = roots.home.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&roots.system).unwrap();
    let file = repo.join(SAMPLE.project_files[0]);
    std::fs::write(&file, "{").unwrap();
    let access = PreviewDirectory::open(&repo, &roots).unwrap();
    let read = || scan_with_preview(&roots, Arc::new(NoPreferences), Some(&access), |_| {});
    let old = read();
    assert_eq!(ToolId::supported().count(), 8);
    let id = ToolId::try_from("sample".to_owned()).unwrap();
    let page = rules::project_view(old.report(), &[], id, &access.id())
        .unwrap()
        .0;
    assert!(!page.diagnostics.is_empty());
    assert!(change_matters(&old.watch_paths(), &file));
    std::fs::write(
        &file,
        r#"{"option":"visible-phrase","token":"private-example-value"}"#,
    )
    .unwrap();
    assert!(old.read_file(&page.files[0].file).is_err());
    let current = read();
    let report = current.report();
    let entry = report.tools.iter().find(|t| t.id == id).unwrap();
    assert_eq!(entry.status, model::ToolStatus::ProjectOnly);
    assert!(!entry.available());
    let setup = &entry.setups[0];
    let source = &setup.projects[0].files[0].file;
    assert!(
        rules::project_view(report, &[], id, &access.id())
            .unwrap()
            .0
            .diagnostics
            .is_empty()
    );
    let all = search::search(
        report,
        &[],
        &search::read_query("sample"),
        &[],
        Some(id),
        Language::En,
    );
    assert!(!all.is_empty());
    assert!(
        all.iter()
            .flat_map(|g| &g.results)
            .filter(|row| row.tool == id)
            .all(|row| row.project.as_ref() == Some(&access.id()))
    );
    let query = search::read_query("sample visible-phrase");
    assert_eq!(query.tools, vec![id]);
    let hits = current
        .search_text_until(
            std::slice::from_ref(&setup.id),
            &query.file_words,
            None,
            || false,
        )
        .hits;
    assert!(!hits.is_empty());
    let result = search::search(report, &[], &query, &hits, Some(id), Language::En);
    assert!(
        result
            .iter()
            .flat_map(|g| &g.results)
            .any(|r| r.tool == id && r.file.as_ref() == Some(source))
    );
    let view = current.read_file_for_tool(source, Some(id)).unwrap();
    assert!(view.text.contains("visible-phrase"));
    assert!(!view.text.contains("private-example-value"));
    access.revoke();
    assert!(current.read_file(source).is_err());
    assert!(
        current
            .search_text_until(
                std::slice::from_ref(&setup.id),
                &query.file_words,
                None,
                || false
            )
            .hits
            .is_empty()
    );
}

#[test]
fn tool_ids_keep_their_numeric_codes_and_persisted_names() {
    use crate::model::ToolId;
    for (tool, code, key) in [
        (ToolId::ClaudeCode, 1, "claudeCode"),
        (ToolId::Codex, 2, "codex"),
    ] {
        assert_eq!(tool.code, code);
        assert_eq!(String::from(tool), key);
        assert_eq!(ToolId::try_from(key.to_owned()), Ok(tool));
    }
}
