#![allow(clippy::disallowed_methods)]
use super::*;
use layerglass_core::{
    PreviewDirectory,
    model::{Detail, DirectoryRowKind},
};

#[test]
fn skill_and_hook_folders_open_lazily_with_the_original_entry() {
    let f = Fixture::new();
    for (tool, dir, marker) in [
        ("Kimi Code", ".kimi-code/skills/demo", "SKILL.md"),
        ("OpenCode", ".config/opencode/skills/demo", "SKILL.md"),
        ("ZCode", ".zcode/skills/demo", "SKILL.md"),
        ("Antigravity CLI", ".gemini/config/skills/demo", "SKILL.md"),
        ("OpenClaw", ".openclaw/skills/demo", "SKILL.md"),
        ("OpenClaw", ".openclaw/hooks/logger", "HOOK.md"),
    ] {
        let name = dir.rsplit('/').next().unwrap();
        f.home(&format!("{dir}/{marker}"), &format!("---\nname: {name}\ndescription: example\nmetadata: {{\"openclaw\":{{\"events\":[\"command\"]}}}}\n---\nBody"));
        f.home(&format!("{dir}/handler.ts"), "example");
        let c = read(&f, tool, None);
        let i = item(&c, name);
        let folder = declaration(i).contents.as_ref().unwrap();
        assert!(folder.cut && folder.entries.is_empty() && folder.files == 0);
        assert_eq!(folder.path, format!("~/{dir}"));
        assert!(
            c.scan
                .report()
                .files
                .iter()
                .all(|v| !v.path.ends_with("/handler.ts"))
        );
        let page = c.scan.directory_page(&folder.id, 0).unwrap();
        let entry = page.rows.iter().find(|r| r.name == marker).unwrap();
        assert_eq!(entry.report_file.as_ref(), Some(&i.file), "{tool}");
        let extra = page.rows.iter().find(|r| r.name == "handler.ts").unwrap();
        assert_eq!(
            c.scan.file_page(&extra.id, 0, false).unwrap().text,
            "example"
        );
    }
}

#[test]
fn a_plugin_without_a_manifest_opens_its_own_folder() {
    let f = Fixture::new();
    f.home(
        ".openclaw/extensions/loose/skills/lint/SKILL.md",
        "---\nname: lint\ndescription: example\n---\n",
    );
    let c = read(&f, "OpenClaw", None);
    for (name, path) in [
        ("loose", "~/.openclaw/extensions/loose"),
        ("lint", "~/.openclaw/extensions/loose/skills/lint"),
    ] {
        let folder = row(&c, name).contents.as_ref();
        assert_eq!(folder.map(|f| f.path.as_str()), Some(path));
    }
}

#[test]
fn private_and_unavailable_entries_do_not_grant_a_directory() {
    let f = Fixture::new();
    for dir in ["credentials", "sessions", "memory"] {
        f.home(
            &format!(".kimi-code/skills/{dir}/SKILL.md"),
            &format!("---\nname: {dir}\ndescription: example\n---\n"),
        );
    }
    f.home(
        ".kimi-code/skills/flat.md",
        "---\nname: flat\ndescription: example\n---\n",
    );
    let file = f.home(".kimi-code/skills/linked/SKILL.md", "unreadable");
    std::fs::hard_link(file, f.path("other")).unwrap();
    f.link(
        std::path::Path::new("/net/example"),
        ".kimi-code/skills/remote",
    );
    let c = read(&f, "Kimi Code", None);
    for name in ["credentials", "sessions", "memory", "flat"] {
        assert!(row(&c, name).contents.is_none());
    }
    assert!(c.items.iter().all(|i| declaration(i).contents.is_none()));
}

#[test]
fn only_authorized_skill_folders_can_open_during_a_preview() {
    let f = Fixture::new();
    f.home(
        "repo/.agents/skills/own/SKILL.md",
        "---\nname: own\ndescription: example\n---\n",
    );
    f.home(
        "outside/SKILL.md",
        "---\nname: outside\ndescription: example\n---\n",
    );
    f.link(&f.path("outside"), "repo/.agents/skills/alias");
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let c = read(&f, "Antigravity CLI", Some(&grant));
    let folder = row(&c, "own").contents.as_ref().unwrap();
    assert_eq!(
        c.items
            .iter()
            .filter(|i| declaration(i).contents.is_some())
            .count(),
        1
    );
    assert!(c.scan.directory_page(&folder.id, 0).is_ok());
    grant.revoke();
    assert!(c.scan.directory_page(&folder.id, 0).is_err());
}

#[test]
fn shared_skill_folders_preserve_scope_and_recheck_members() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/demo/SKILL.md",
        "---\nname: demo\ndescription: test\n---\n",
    );
    let early = f.home(".claude/skills/demo/early.txt", "early");
    let late = f.home(".claude/skills/demo/child/late.txt", "late");
    f.home(".claude/skills/demo/memory/note.txt", "private");
    f.link(
        &f.path(".claude/skills/demo/memory/note.txt"),
        ".claude/skills/demo/alias",
    );
    std::fs::hard_link(early, f.path("early")).unwrap();
    let c = read(&f, "OpenCode", None);
    let open = row(&c, "demo").contents.as_ref().unwrap();
    let claude = c
        .scan
        .report()
        .tools
        .iter()
        .flat_map(|t| &t.setups)
        .flat_map(|s| &s.kinds)
        .flat_map(|k| &k.items)
        .find_map(|i| match &i.detail {
            Detail::Skill(skill) => skill.folder.as_ref(),
            _ => None,
        })
        .unwrap();
    let page = |id: &str| c.scan.directory_page(id, 0).unwrap().rows;
    let find = |id: &str, name: &str| page(id).into_iter().find(|r| r.name == name).unwrap();
    assert_ne!(open.id, claude.id);
    let old = find(&claude.id, "early.txt");
    let new = find(&open.id, "early.txt");
    assert_ne!(old.id, new.id);
    assert_eq!(old.kind, DirectoryRowKind::File);
    assert_eq!(new.kind, DirectoryRowKind::Unavailable);
    assert!(c.scan.file_page(&new.id, 0, false).is_err());
    for name in ["memory", "alias"] {
        let blocked = find(&open.id, name);
        assert_eq!(blocked.kind, DirectoryRowKind::Unavailable);
        assert!(c.scan.directory_page(&blocked.id, 0).is_err());
    }
    let child = find(&open.id, "child");
    let leaf = find(&child.id, "late.txt");
    let saved = c.scan.resource_reference(&open.id, &leaf.id).unwrap();
    assert!(c.scan.resource_reference(&claude.id, &leaf.id).is_err());
    assert_eq!(c.scan.file_page(&leaf.id, 0, false).unwrap().text, "late");
    std::fs::hard_link(late, f.path("late")).unwrap();
    assert!(c.scan.file_page(&leaf.id, 0, false).is_err());
    assert!(c.scan.resource_page(&saved, 0, false).is_err());
    let refreshed = read(&f, "OpenCode", None);
    assert!(refreshed.scan.resource_page(&saved, 0, false).is_err());
}

#[test]
fn nested_plugin_skills_reuse_the_registered_file() {
    let f = Fixture::new();
    f.home(".kimi-code/plugins/installed.json",&json!({"plugins":[{"id":"kit","root":f.path(".kimi-code/plugins/managed/kit"),"enabled":true}]}).to_string());
    f.home(
        ".kimi-code/plugins/managed/kit/kimi.plugin.json",
        r#"{"name":"kit","version":"1.0.0","skills":"./skills"}"#,
    );
    f.home(
        ".kimi-code/plugins/managed/kit/skills/demo/SKILL.md",
        "---\nname: demo\ndescription: test\n---\n",
    );
    let c = read(&f, "Kimi Code", None);
    let mut id = row(&c, "kit").contents.as_ref().unwrap().id.clone();
    for name in ["skills", "demo"] {
        id = c
            .scan
            .directory_page(&id, 0)
            .unwrap()
            .rows
            .into_iter()
            .find(|r| r.name == name)
            .unwrap()
            .id;
    }
    let marker = c.scan.directory_page(&id, 0).unwrap().rows.remove(0);
    assert_eq!(
        marker.report_file.as_ref(),
        Some(&item(&c, "kit:demo").file)
    );
}

#[test]
fn opencode_packages_open_only_their_own_directory() {
    let f = Fixture::new();
    let root = ".config/opencode/plugins";
    f.home(&format!("{root}/standalone.ts"), "export default {}");
    f.home(
        &format!("{root}/notes/package.json"),
        r#"{"name":"notes","version":"1.0.0","main":"index.js"}"#,
    );
    f.home(&format!("{root}/notes/index.js"), "export default {}");
    let c = read(&f, "OpenCode", None);
    assert!(row(&c, "standalone.ts").contents.is_none());
    let folder = row(&c, "notes")
        .contents
        .as_ref()
        .expect("expected a plugin package directory");
    assert_eq!(folder.path, format!("~/{root}/notes"));
    let page = c.scan.directory_page(&folder.id, 0).unwrap();
    let files = page
        .rows
        .iter()
        .map(|r| r.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(files, ["index.js", "package.json"]);
    let _denied = layerglass_core::ReadScope::new(None);
    assert!(c.scan.directory_page(&folder.id, 0).is_err());
}
