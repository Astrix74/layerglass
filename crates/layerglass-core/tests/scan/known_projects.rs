use crate::fixtures::Fixture;
use layerglass_core::{
    NoPreferences, PreviewDirectory, Scan, change_matters,
    model::{Project, Setup, ToolId},
    rules::{effective_kinds, project_rows},
    scan, scan_with_preview,
};
use serde_json::json;
use std::sync::Arc;

fn setup<'a>(snapshot: &'a Scan, name: &str) -> &'a Setup {
    let id = ToolId::try_from(name.to_owned()).unwrap();
    &snapshot
        .report()
        .tools
        .iter()
        .find(|t| t.id == id)
        .unwrap()
        .setups[0]
}

fn project(snapshot: &Scan) -> &Project {
    let [project] = setup(snapshot, "openCode").projects.as_slice() else {
        panic!("expected one OpenCode project")
    };
    project
}

fn known() -> Fixture {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json", r#"{"model":"demo/user"}"#);
    f.home(
        ".claude.json",
        &json!({"projects":{f.path("work").display().to_string():{"lastSessionId":"demo"}}})
            .to_string(),
    );
    f
}

#[test]
fn used_by_claude_or_trusted_by_codex_is_enough_and_the_two_records_share_one_row() {
    for (claude, codex) in [(true, false), (false, true), (true, true)] {
        let f = Fixture::new();
        f.home(".config/opencode/opencode.json", r#"{"model":"demo/user"}"#);
        f.home("work/opencode.json", r#"{"model":"demo/project"}"#);
        let dir = f.path("work").display().to_string();
        if claude {
            f.home(".claude/settings.json", "{}");
            f.home(
                ".claude.json",
                &json!({"projects":{&dir:{"lastSessionId":"demo","hasTrustDialogAccepted":false}}})
                    .to_string(),
            );
        }
        if codex {
            f.home(
                ".codex/config.toml",
                &format!("[projects.'{dir}']\ntrust_level = 'trusted'"),
            );
        }
        let snapshot = scan(&f.roots);
        let p = project(&snapshot);
        assert!(!p.preview && !p.used && p.trust.is_none());
        assert_eq!(p.name, "work");
        assert_eq!(p.path, "~/work");
        assert_eq!(p.id, layerglass_core::project_id(&f.path("work")));
        let personal = setup(&snapshot, "openCode");
        assert!(
            effective_kinds(personal, p)
                .iter()
                .flat_map(|k| &k.items)
                .any(|i| {
                    i.name == "model" && personal.files.iter().any(|file| file.file == i.file)
                })
        );
        assert!(p.kinds.iter().flat_map(|k| &k.items).any(|i| {
            i.name == "model"
                && snapshot
                    .read_file(&i.file)
                    .unwrap()
                    .text
                    .contains("demo/project")
        }));
        let rows = project_rows(snapshot.report(), &[]);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].tools.len(),
            1 + usize::from(claude) + usize::from(codex)
        );
    }
}

#[test]
fn a_shared_file_does_not_identify_a_tool_but_adding_its_own_entry_is_watched() {
    let f = known();
    f.home("work/AGENTS.md", "shared");
    f.home("work/.agents/skills/demo/SKILL.md", "shared");
    f.home(".zcode/cli/config.json", "{}");
    f.home(".kimi-code/config.toml", "");
    f.home(".gemini/antigravity-cli/settings.json", "{}");
    f.home(".openclaw/openclaw.json", "{}");
    let before = scan(&f.roots);
    let watched = before.watch_paths();
    for (name, path) in [
        ("openCode", "opencode.json"),
        ("zCode", ".zcode/config.json"),
        ("kimiCode", ".kimi-code/mcp.json"),
        ("antigravityCli", ".agents/hooks.json"),
    ] {
        assert!(setup(&before, name).projects.is_empty(), "{name}");
        f.home(&format!("work/{path}"), "{}");
        let entry = f.path("work").join(path.split('/').next().unwrap());
        assert!(change_matters(&watched, &entry), "{path}");
    }
    assert!(change_matters(&watched, &f.path("work/.opencode")));
    let after = scan(&f.roots);
    for name in ["openCode", "zCode", "kimiCode", "antigravityCli"] {
        assert_eq!(setup(&after, name).projects.len(), 1, "{name}");
    }
    assert!(setup(&after, "openClaw").projects.is_empty());
}

#[test]
fn gone_untrusted_and_home_aliases_are_skipped() {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json", "{}");
    f.home("work/opencode.json", "{}");
    f.home("opencode.json", "{}");
    f.link(&f.roots.home, "home-alias");
    f.link(f.roots.home.parent().unwrap(), "parent-alias");
    let path = |name| f.path(name).display().to_string();
    f.home(
        ".claude.json",
        &json!({"projects":{
            path("work"):{"hasTrustDialogAccepted":false},
            path("missing"):{"lastSessionId":"demo"},
            path("home-alias"):{"lastSessionId":"demo"},
            path("parent-alias"):{"hasTrustDialogAccepted":true}
        }})
        .to_string(),
    );
    assert!(setup(&scan(&f.roots), "openCode").projects.is_empty());
}

#[test]
fn known_projects_use_the_recorded_path_for_identity_and_real_directory_for_reading() {
    let f = known();
    let outside = f.home("outside.json", r#"{"model":"outside/demo"}"#);
    f.link(&outside, "real/opencode.json");
    f.link(&f.path("real"), "work");
    let snapshot = scan(&f.roots);
    let p = project(&snapshot);
    assert_eq!(p.path, "~/work");
    assert_eq!(p.id, layerglass_core::project_id(&f.path("work")));
    assert_eq!(p.files.len(), 1);
    let view = snapshot.read_file(&p.files[0].file).unwrap();
    assert_eq!(view.state, layerglass_core::model::FileState::Unreadable);
    assert!(view.text.is_empty());
    assert!(
        !serde_json::to_string(snapshot.report())
            .unwrap()
            .contains("outside/demo")
    );
}

#[test]
fn a_preview_replaces_the_known_project_only_until_the_grant_ends() {
    let f = known();
    f.home("work/opencode.json", r#"{"model":"demo/project"}"#);
    let grant = PreviewDirectory::open(&f.path("work"), &f.roots).unwrap();
    let snapshot = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&grant), |_| {});
    let preview = project(&snapshot);
    assert!(preview.preview);
    grant.revoke();
    let after = scan(&f.roots);
    let known = project(&after);
    assert!(!known.preview);
    assert_eq!(preview.id, known.id);
    assert_ne!(preview.files[0].file, known.files[0].file);
    assert!(after.read_file(&known.files[0].file).is_ok());
    assert_eq!(preview.inherited, known.inherited);
}

#[test]
fn project_files_alone_do_not_make_a_tool_available() {
    let f = Fixture::new();
    f.home("work/opencode.json", "{}");
    f.home(
        ".claude.json",
        &json!({"projects":{f.path("work").display().to_string():{"hasTrustDialogAccepted":true}}})
            .to_string(),
    );
    let snapshot = scan(&f.roots);
    let id = ToolId::try_from("openCode".to_owned()).unwrap();
    assert!(
        snapshot
            .report()
            .tools
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .setups
            .is_empty()
    );
}

#[test]
fn an_unreadable_parent_link_cannot_reuse_the_parent_projects_grant() {
    let f = known();
    let target = f.home("work/data.json", r#"{"model":"sharedmarker"}"#);
    f.link(&target, "work/opencode.json");
    f.home("work/nested/opencode.json", r#"{"theme":"blue"}"#);
    for both in [false, true] {
        let mut projects = json!({});
        for path in if both {
            vec!["work", "work/nested"]
        } else {
            vec!["work/nested"]
        } {
            projects[f.path(path).display().to_string()] = json!({"lastSessionId":"fixture"});
        }
        f.home(".claude.json", &json!({"projects":projects}).to_string());
        let s = scan(&f.roots);
        let setup = setup(&s, "openCode");
        let p = setup.projects.iter().find(|p| p.name == "nested").unwrap();
        let page = layerglass_core::rules::project_configuration(s.report(), setup, p);
        let item = page.kinds.iter().flat_map(|k|&k.items).find(|i|matches!(&i.detail,layerglass_core::model::Detail::Declaration(d) if d.problem==Some(layerglass_core::model::ReferenceProblem::OutsideScope))).unwrap();
        assert!(
            s.read_file_for_tool(
                &item.file,
                Some(ToolId::try_from("openCode".to_owned()).unwrap())
            )
            .unwrap()
            .text
            .is_empty()
        );
        if both {
            assert!(
                s.report()
                    .files
                    .iter()
                    .filter(|m| m.path == "~/work/opencode.json")
                    .any(|m| s.read_file(&m.id).unwrap().text.contains("sharedmarker"))
            );
        }
    }
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test only changes modification times of session files in the temporary directory"
)]
fn claude_sessions_add_the_folders_missing_from_its_global_file() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    for name in ["listed", "opened.app", "moved", "late"] {
        f.home(&format!("{name}/README.md"), "demo");
    }
    let path = |name: &str| f.path(name).display().to_string();
    let session = |folder: &str, id: &str, cwd: Option<&str>| {
        let folder = path(folder).replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        let rows = [
            Some(json!({"type":"queue-operation","operation":"enqueue"})),
            cwd.map(
                |cwd| json!({"type":"user","cwd":cwd,"message":{"role":"user","content":"hi"}}),
            ),
            cwd.map(|_| json!({"type":"user","cwd":"/elsewhere"})),
        ];
        let text: String = rows
            .iter()
            .flatten()
            .map(|row| format!("{row}\n"))
            .collect();
        f.home(&format!(".claude/projects/{folder}/{id}.jsonl"), &text)
    };
    session("listed", "a", Some(&path("listed")));
    session("opened.app", "b", Some(&path("opened.app")));
    session("moved", "c", Some(&path("late")));
    session("gone", "d", Some(&path("gone")));
    session("", "e", Some(f.roots.home.to_str().unwrap()));
    let old = session("late", "f", Some(&path("late")));
    std::fs::File::options()
        .write(true)
        .open(old)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(9))
        .unwrap();
    session("late", "g", None);

    let names = |snapshot: &Scan| {
        let projects = &setup(snapshot, "claudeCode").projects;
        assert!(projects.iter().all(|p| p.used && p.last_used.is_some()));
        let late = projects.iter().find(|p| p.name == "late").unwrap();
        assert_eq!(late.last_used, Some(9));
        let mut names: Vec<_> = projects.iter().map(|p| p.name.clone()).collect();
        names.sort();
        names
    };
    assert_eq!(names(&scan(&f.roots)), ["late", "listed", "opened.app"]);
    f.home(
        ".claude.json",
        &json!({"projects":{path("listed"):{"lastSessionId":"a","hasTrustDialogAccepted":true}}})
            .to_string(),
    );
    let snapshot = scan(&f.roots);
    assert_eq!(names(&snapshot), ["late", "listed", "opened.app"]);
    let trusted: Vec<_> = setup(&snapshot, "claudeCode")
        .projects
        .iter()
        .filter(|p| p.trust == Some(true))
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(trusted, ["listed"]);
}
