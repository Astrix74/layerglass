use crate::fixtures::Fixture;
use layerglass_core::{
    Scan,
    model::{Found, KindId, Language, SearchResult},
    scan,
    search::{read_query, search},
};

fn entries(snapshot: &Scan, query: &str) -> Vec<SearchResult> {
    search(
        snapshot.report(),
        &[],
        &read_query(query),
        &[],
        None,
        Language::En,
    )
    .into_iter()
    .flat_map(|group| group.results)
    .filter(|r| r.found == Found::Item)
    .collect()
}

fn finds(snapshot: &Scan, query: &str, kind: KindId, title: &str) {
    let results = entries(snapshot, query);
    assert!(
        results
            .iter()
            .any(|row| row.kind == Some(kind) && row.title == title),
        "{query}: {results:?}"
    );
}

#[test]
fn server_entries_match_addresses_commands_and_variable_names_but_not_credentials() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"mcp":{"servers":{
            "docs":{"type":"remote","url":"https://manual.example.org/bridge",
                    "headers":{"X-Workspace":"headerpayload","Authorization":"fictionalcredential092318"}},
            "build":{"type":"local","command":["node","toolserver.js"],
                     "environment":{"BUILD_PROFILE":"variablepayload","API_TOKEN":"fictionalcredential092318"}}
        }}}"#,
    );
    f.home(
        ".openclaw/openclaw.json",
        r#"{"mcp":{"servers":{"deploy":{"transport":"stdio","command":"node","args":["deploycommand.js"]}}}}"#,
    );
    let snapshot = scan(&f.roots);
    finds(&snapshot, "deploycommand.js", KindId::Mcp, "deploy");
    for (query, title) in [
        ("manual.example.org", "docs"),
        ("toolserver.js", "build"),
        ("BUILD_PROFILE", "build"),
        ("X-Workspace", "docs"),
    ] {
        finds(&snapshot, query, KindId::Mcp, title);
    }
    for query in [
        "fictionalcredential092318",
        "headerpayload",
        "variablepayload",
    ] {
        assert!(entries(&snapshot, query).is_empty(), "{query}");
    }
    let query = read_query("fictionalcredential092318");
    let report = snapshot.report();
    let files = layerglass_core::search::file_search_setups(report, &[], &query);
    assert!(
        snapshot
            .search_text_until(&files, &query.file_words, None, || false)
            .hits
            .is_empty()
    );
}

#[test]
fn settings_match_their_bilingual_explanations_written_values_and_children() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"model":"example/indigoplanet","watcher":{"ignore":["buildcache"]}}"#,
    );
    let snapshot = scan(&f.roots);
    for query in ["neither session", "会话和代理都没指定", "indigoplanet"] {
        finds(&snapshot, query, KindId::Settings, "model");
    }
    finds(&snapshot, "buildcache", KindId::Settings, "watcher.ignore");
}

#[test]
fn a_declaration_has_no_searchable_internal_status() {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json", r#"{"model":"demo/user"}"#);
    let snapshot = scan(&f.roots);
    for query in ["selected", "declared here", "personal"] {
        assert!(entries(&snapshot, query).is_empty(), "{query}");
    }
}

#[test]
fn descriptions_and_header_names_and_values_lead_to_the_skill() {
    let f = Fixture::new();
    f.home(
        ".config/opencode/skills/review/SKILL.md",
        "---\nname: review\ndescription: concurrency audit\nlicense: ExampleLicense\n---\nBody",
    );
    let snapshot = scan(&f.roots);
    for query in ["concurrency", "license", "ExampleLicense"] {
        finds(&snapshot, query, KindId::Skills, "review");
    }
}

#[test]
fn actions_use_the_first_line_as_the_title_and_match_the_entire_command_and_event() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"hooks":{"enabled":true,"events":{"PreToolUse":[{"matcher":"MagicEditor","hooks":[
        {"type":"command","command":"run validator\ncheck secondphase"},
        {"type":"command","command":"run formatter"}
    ]}]}}}"#,
    );
    let snapshot = scan(&f.roots);
    for query in ["PreToolUse", "MagicEditor", "validator", "secondphase"] {
        finds(&snapshot, query, KindId::Hooks, "run validator");
    }
    finds(&snapshot, "PreToolUse", KindId::Hooks, "run formatter");
    let results = entries(&snapshot, "validator");
    assert!(
        results
            .iter()
            .any(|r| r.title == "run validator" && !r.hits.is_empty())
    );
}

#[test]
fn named_hooks_match_both_their_name_and_event_and_empty_actions_keep_the_name() {
    let f = Fixture::new();
    f.home(".gemini/antigravity-cli/settings.json", "{}");
    f.home(
        ".gemini/config/hooks.json",
        r#"{"customlint":{"PreToolUse":[{"hooks":[{"command":"report issue"}]}]}}"#,
    );
    f.home(
        ".kimi-code/config.toml",
        "[[hooks]]\nevent='Stop'\ncommand=42\n[[hooks]]\nevent='PostToolUse'\ncommand='audit sk-fake012345678901234567890'\n",
    );
    let snapshot = scan(&f.roots);
    for query in ["PreToolUse", "customlint"] {
        finds(&snapshot, query, KindId::Hooks, "report issue");
    }
    finds(&snapshot, "Stop", KindId::Hooks, "Stop");
    let results = entries(&snapshot, "PostToolUse");
    assert!(results.iter().any(|row| row.title.starts_with("audit ")));
    assert!(results.iter().all(|row| !row.title.contains("fake012345")));
    assert!(entries(&snapshot, "fake012345").is_empty());
}

#[test]
fn settings_in_a_known_project_lead_to_the_project_entry() {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json", "{}");
    f.home("work/opencode.json", r#"{"model":"demo/localplanet"}"#);
    let dir = f.path("work");
    f.home(
        ".codex/config.toml",
        &format!("[projects.'{}']\ntrust_level = 'trusted'", dir.display()),
    );
    let snapshot = scan(&f.roots);
    let id = layerglass_core::project_id(&dir);
    let results = entries(&snapshot, "localplanet");
    assert!(
        results
            .iter()
            .any(|row| row.title == "model" && row.project.as_ref() == Some(&id))
    );
}

#[test]
fn a_project_search_includes_its_referenced_script() {
    use layerglass_core::{NoPreferences, model::ToolId, rules, scan_with_preview};
    use std::sync::Arc;
    let f = Fixture::new();
    f.home(
        "repo/opencode.json",
        r#"{"mcp":{"bin":{"type":"local","command":["node","./run.js"]}}}"#,
    );
    f.home("repo/run.js", "scriptmarker");
    let g = layerglass_core::PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let s = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&g), |_| {});
    let r = s.report();
    let tool = r
        .tools
        .iter()
        .find(|t| t.id == ToolId::try_from("openCode".to_string()).unwrap())
        .unwrap();
    let setup = &tool.setups[0];
    let project = &setup.projects[0];
    let file = &r.files.iter().find(|m| m.name == "run.js").unwrap().id;
    let ids = [setup.id.clone()];
    let words = ["scriptmarker".into()];
    let scope = layerglass_core::search::SearchSelection {
        shown: &[],
        range: layerglass_core::search::SearchRange::Project(&project.id),
    };
    let hits = s
        .search_text_until(&ids, &words, Some(scope), || false)
        .hits;
    let page = rules::project_configuration(r, setup, project);
    let has = |files: &[layerglass_core::model::SetupFile]| files.iter().any(|x| &x.file == file);
    assert_eq!(
        s.search_text_until(&ids, &words, None, || false).hits.len(),
        1
    );
    assert!(has(&project.files));
    assert!(has(&page.files));
    assert_eq!(hits.len(), 1);
}

#[test]
fn explicit_instructions_stay_after_the_project_defaults() {
    use layerglass_core::{NoPreferences, model::ToolId, rules, scan_with_preview};
    use std::sync::Arc;
    let f = Fixture::new();
    f.home(
        ".config/opencode/opencode.json",
        r#"{"instructions":["~/extra.md"]}"#,
    );
    f.home(".config/opencode/AGENTS.md", "user");
    f.home("extra.md", "extra");
    f.home("repo/AGENTS.md", "project");
    let g = layerglass_core::PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let s = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&g), |_| {});
    let r = s.report();
    let t = r
        .tools
        .iter()
        .find(|t| t.id == ToolId::try_from("openCode".to_string()).unwrap())
        .unwrap();
    let setup = &t.setups[0];
    let p = &setup.projects[0];
    let page = rules::project_configuration(r, setup, p);
    let group = page
        .kinds
        .iter()
        .find(|k| k.id == KindId::CodexInstructions)
        .unwrap();
    let paths: Vec<_> = group
        .items
        .iter()
        .map(|i| {
            r.files
                .iter()
                .find(|f| f.id == i.file)
                .unwrap()
                .path
                .as_str()
        })
        .collect();
    assert_eq!(
        paths,
        [
            "~/.config/opencode/AGENTS.md",
            "~/repo/AGENTS.md",
            "~/extra.md"
        ]
    );
}
