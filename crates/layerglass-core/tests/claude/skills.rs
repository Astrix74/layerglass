//! Checks the tool's directories, declaration fields, and excluded inputs for skills and legacy
//! commands.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, Group, Item, KindId, Report, Skill, Source};
use layerglass_core::scan;

fn skills(report: &Report) -> Vec<&Item> {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Skills)
        .map(|k| k.items.iter().collect())
        .unwrap_or_default()
}

fn named<'a>(items: &[&'a Item], name: &str) -> &'a Item {
    items
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("no item named {name}"))
}

fn skill(item: &Item) -> &Skill {
    match &item.detail {
        Detail::Skill(s) => s,
        other => panic!("not a skill: {other:?}"),
    }
}

#[test]
fn a_personal_skill_says_what_to_type_and_lists_its_fields_and_folder() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/deploy-staging/SKILL.md",
        "---\nname: deploy\ndescription: Ships it\nargument-hint: \"[env]\"\nallowed-tools:\n  - Read\n  - Bash(git:*)\nmetadata:\n  version: 1.2\n---\n\n# Deploy\n",
    );
    f.home(
        ".claude/skills/deploy-staging/scripts/run.sh",
        "#!/bin/sh\n",
    );
    f.home(".claude/skills/not-a-skill/notes.md", "no SKILL.md here\n");
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    assert_eq!(items.len(), 1);
    let item = named(&items, "deploy");
    assert_eq!(item.source, Source::User);
    assert_eq!(item.group, Group::Plain);
    let s = skill(item);
    assert_eq!(s.description.as_deref(), Some("Ships it"));
    assert_eq!(s.command, "/deploy [env]");
    assert_eq!(
        s.fields
            .iter()
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        ["allowed-tools", "metadata"]
    );
    let allowed = &s.fields[0].value;
    assert_eq!(allowed.shape, layerglass_core::model::Shape::List);
    assert_eq!(
        allowed
            .entries
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>(),
        ["Read", "Bash(git:*)"]
    );
    let metadata = &s.fields[1].value;
    assert_eq!(metadata.shape, layerglass_core::model::Shape::Map);
    assert_eq!(metadata.entries[0].name.as_deref(), Some("version"));
    assert_eq!(metadata.entries[0].text, "1.2");
    assert_eq!(
        metadata.entries[0].written.as_ref().expect("source").file,
        item.file
    );
    let folder = s.folder.as_ref().expect("a folder");
    assert_eq!(folder.path, "~/.claude/skills/deploy-staging");
    assert_eq!(folder.files, 2);
    let tree: Vec<(&str, u32)> = folder
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.depth))
        .collect();
    assert_eq!(tree[0], ("scripts", 0));
    assert_eq!(tree.last(), Some(&("SKILL.md", 0)));
}

#[test]
fn a_description_falls_back_to_the_first_line_of_the_body() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/one/SKILL.md",
        "\nUse this for that.\n\nMore.\n",
    );
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    assert_eq!(
        skill(named(&items, "one")).description.as_deref(),
        Some("Use this for that.")
    );
}

#[test]
fn a_symlinked_skill_shows_where_it_goes_and_two_links_to_one_skill_load_once() {
    let f = Fixture::new();
    f.home("shared/thing/SKILL.md", "---\ndescription: Shared\n---\n");
    let target = f.path("shared/thing");
    f.link(&target, ".claude/skills/thing");
    f.link(&target, ".claude/skills/thing-again");
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    assert_eq!(items.len(), 1);
    let s = skill(items[0]);
    let folder = s.folder.as_ref().expect("a folder");
    assert_eq!(folder.path, "~/.claude/skills/thing");
    assert_eq!(folder.link_to.as_deref(), Some("~/shared/thing"));
}

#[test]
fn a_linked_skills_folder_is_reported_once_and_does_not_mark_every_skill() {
    let f = Fixture::new();
    f.home(
        "dotfiles/skills/one/SKILL.md",
        "---\ndescription: One\n---\n",
    );
    f.home(
        "dotfiles/skills/two/SKILL.md",
        "---\ndescription: Two\n---\n",
    );
    f.link(&f.path("dotfiles/skills"), ".claude/skills");
    f.home(
        ".claude/agents/own.md",
        "---\nname: own\ndescription: Own\n---\n",
    );
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    assert_eq!(items.len(), 2);
    for item in items {
        assert_eq!(skill(item).folder.as_ref().unwrap().link_to, None);
    }
    let links = &scan.report().folder_links;
    let place = links
        .iter()
        .find(|link| link.path == "~/.claude/skills")
        .unwrap();
    assert_eq!(place.target, "~/dotfiles/skills");
    // Omit directories reached without a symbolic link, the home folder, and its ancestors.
    assert!(
        links
            .iter()
            .all(|link| link.path.starts_with("~/.claude/skills"))
    );
}

#[test]
fn commands_are_named_from_their_path_and_have_no_name_field() {
    let f = Fixture::new();
    f.home(
        ".claude/commands/frontend/component.md",
        "---\nname: ignored\ndescription: Makes one\nargument-hint: [name]\n---\nBody\n",
    );
    f.home(".claude/commands/top.md", "Top body\n");
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    let nested = named(&items, "frontend:component");
    assert_eq!(nested.group, Group::Commands);
    assert_eq!(skill(nested).command, "/frontend:component [name]");
    assert!(skill(nested).folder.is_none());
    assert_eq!(
        skill(named(&items, "top")).description.as_deref(),
        Some("Top body")
    );
}

#[test]
fn the_administrators_skills_come_from_the_managed_folder() {
    let f = Fixture::new();
    f.system(
        "Library/Application Support/ClaudeCode/.claude/skills/policy/SKILL.md",
        "---\ndescription: Company rules\n---\n",
    );
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    assert_eq!(named(&items, "policy").source, Source::Managed);
}

#[test]
fn only_the_signed_in_accounts_synced_skills_count() {
    let f = Fixture::new();
    f.home(
        ".claude.json",
        r#"{ "oauthAccount": { "organizationUuid": "org1", "accountUuid": "acct1" } }"#,
    );
    f.home(
        ".claude/skills/synced/org1_acct1/pdf/SKILL.md",
        "---\nname: pdf\ndescription: Mine\n---\n",
    );
    f.home(
        ".claude/skills/synced/org2_acct2/xlsx/SKILL.md",
        "---\nname: xlsx\ndescription: Someone else's\n---\n",
    );
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["pdf"]);
    assert_eq!(items[0].source, Source::Synced);
}

#[test]
fn no_account_no_synced_skills_and_reserved_names_do_not_load() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/synced/org1_acct1/pdf/SKILL.md",
        "---\nname: pdf\n---\n",
    );
    f.home(
        ".claude/skills/anthropic-skills/SKILL.md",
        "---\nname: nope\n---\n",
    );
    f.home(".claude/commands/anthropic-skills.md", "nope\n");
    let scan = scan(&f.roots);
    assert!(skills(scan.report()).is_empty());
}

#[test]
fn skill_overrides_say_how_visible_a_skill_is_but_not_a_plugins() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/deploy/SKILL.md",
        "---\ndescription: D\n---\n",
    );
    f.home(
        ".claude/settings.json",
        r#"{ "skillOverrides": { "deploy": "off" } }"#,
    );
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    let s = skill(named(&items, "deploy"));
    assert_eq!(s.visibility.as_deref(), Some("off"));
    assert_eq!(s.uses[0].text, "settings.json: off");
    assert!(s.uses[0].item.is_some());
}

#[test]
fn a_secret_in_the_header_stays_masked_wherever_it_is() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/one/SKILL.md",
        "---\ndescription: Uses token: abc123secretvalue\nenv_token: sk-header-demo-1234567890abcdef\nauth:\n  password: hunter2secret\n---\nBody ghp_bodydemotoken1234567890\n",
    );
    let scan = scan(&f.roots);
    let json = serde_json::to_string(scan.report()).expect("json");
    assert!(!json.contains("abc123secretvalue"));
    assert!(!json.contains("sk-header-demo"));
    assert!(!json.contains("hunter2secret"));
    assert!(!json.contains("ghp_bodydemotoken"));
}

#[test]
fn a_skill_of_the_same_name_says_which_one_runs() {
    let f = Fixture::new();
    f.system(
        "Library/Application Support/ClaudeCode/.claude/skills/deploy/SKILL.md",
        "---\ndescription: Company\n---\n",
    );
    f.home(
        ".claude/skills/deploy/SKILL.md",
        "---\ndescription: Mine\n---\n",
    );
    f.home(
        ".claude/skills/lint/SKILL.md",
        "---\ndescription: Lint\n---\n",
    );
    f.home(".claude/commands/lint.md", "An old lint\n");
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    let of = |source: Source, group: Group, name: &str| {
        items
            .iter()
            .find(|i| i.source == source && i.group == group && i.name == name)
            .copied()
            .expect("listed")
    };
    let company = of(Source::Managed, Group::Plain, "deploy");
    let mine = of(Source::User, Group::Plain, "deploy");
    assert_eq!(skill(company).replaced_by, None);
    assert_eq!(
        skill(mine).replaced_by.as_deref(),
        Some(company.id.as_str())
    );
    let new = of(Source::User, Group::Plain, "lint");
    let old = of(Source::User, Group::Commands, "lint");
    assert_eq!(skill(new).replaced_by, None);
    assert_eq!(skill(old).replaced_by.as_deref(), Some(new.id.as_str()));
}

#[test]
fn a_synced_skill_runs_under_its_full_name_when_its_short_name_is_taken() {
    let f = Fixture::new();
    f.home(
        ".claude.json",
        r#"{ "oauthAccount": { "organizationUuid": "o", "accountUuid": "a" } }"#,
    );
    f.home(
        ".claude/skills/synced/o_a/pdf/SKILL.md",
        "---\nname: pdf\n---\n",
    );
    f.home(
        ".claude/skills/synced/o_a/docx/SKILL.md",
        "---\nname: docx\n---\n",
    );
    f.home(".claude/skills/PDF/SKILL.md", "---\nname: PDF\n---\n");
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    let synced = |name: &str| {
        items
            .iter()
            .find(|i| i.source == Source::Synced && i.name == name)
            .copied()
            .expect("listed")
    };
    assert_eq!(skill(synced("pdf")).command, "/anthropic-skills:pdf");
    assert_eq!(skill(synced("docx")).command, "/docx");
}

#[test]
fn who_may_invoke_a_skill_reads_every_way_the_docs_allow_a_yes_or_no() {
    let f = Fixture::new();
    for (name, head) in [
        ("plain", ""),
        ("manual", "disable-model-invocation: yes\n"),
        ("manual-on", "disable-model-invocation: ON\n"),
        ("claude", "user-invocable: off\n"),
        ("claude-zero", "user-invocable: 0\n"),
        (
            "both-true",
            "disable-model-invocation: true\nuser-invocable: true\n",
        ),
    ] {
        f.home(
            &format!(".claude/skills/{name}/SKILL.md"),
            &format!("---\nname: {name}\ndescription: d\n{head}---\n"),
        );
    }
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    let flags = |name: &str| {
        let s = skill(named(&items, name));
        (s.manual_only, s.claude_only)
    };
    assert_eq!(flags("plain"), (false, false));
    assert_eq!(flags("manual"), (true, false));
    assert_eq!(flags("manual-on"), (true, false));
    assert_eq!(flags("claude"), (false, true));
    assert_eq!(flags("claude-zero"), (false, true));
    assert_eq!(flags("both-true"), (true, false));
}

#[test]
fn empty_header_values_fall_back_while_quoted_null_remains_text() {
    for (head, expected_name, expected_description) in [
        ("name:\ndescription:", "fallback", "Body description"),
        ("name: null\ndescription: ~", "fallback", "Body description"),
        ("name: \"null\"\ndescription: \"null\"", "null", "null"),
    ] {
        let f = Fixture::new();
        f.home(
            ".claude/skills/fallback/SKILL.md",
            &format!("---\n{head}\n---\nBody description\n"),
        );
        let scan = scan(&f.roots);
        let items = skills(scan.report());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, expected_name);
        assert_eq!(
            skill(items[0]).description.as_deref(),
            Some(expected_description)
        );
    }
}

#[test]
fn empty_yaml_values_point_to_the_colon_or_sequence_marker_that_declares_them() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/empty/SKILL.md",
        "---\nname: empty\nmetadata:\narray:\n  -\n  - end\n---\nBody\n",
    );
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    let fields = &skill(items[0]).fields;
    let metadata = fields
        .iter()
        .find(|field| field.name == "metadata")
        .expect("metadata");
    let array = fields
        .iter()
        .find(|field| field.name == "array")
        .expect("array");
    let empty = metadata.value.written.as_ref().expect("source");
    assert_eq!((empty.lines.from, empty.lines.to), (3, 3));
    let entry = array.value.entries[0].written.as_ref().expect("source");
    assert_eq!((entry.lines.from, entry.lines.to), (5, 5));
}

#[test]
fn flow_keys_and_trailing_empty_entries_keep_their_own_lines_in_the_skill_report() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/edges/SKILL.md",
        "---\nbase: &key before\nflow: {\n  *key :\n  , implicit\n}\narray:\n  - first\n  - # empty\n---\nBody\n",
    );
    let scan = scan(&f.roots);
    let items = skills(scan.report());
    let fields = &skill(items[0]).fields;
    let flow = &fields
        .iter()
        .find(|field| field.name == "flow")
        .unwrap()
        .value;
    let source = flow.written.as_ref().unwrap();
    assert_eq!((source.lines.from, source.lines.to), (3, 6));
    assert_eq!(flow.entries.len(), 2);
    for (entry, expected) in flow.entries.iter().zip([4, 5]) {
        let source = entry.written.as_ref().unwrap();
        assert_eq!((source.lines.from, source.lines.to), (expected, expected));
    }
    let array = &fields
        .iter()
        .find(|field| field.name == "array")
        .unwrap()
        .value;
    assert_eq!(array.entries.len(), 2);
    for (entry, expected) in array.entries.iter().zip([8, 9]) {
        let source = entry.written.as_ref().unwrap();
        assert_eq!((source.lines.from, source.lines.to), (expected, expected));
    }
}

#[test]
fn skill_directory_listing_and_the_known_file_have_independent_permissions() {
    use std::os::unix::fs::PermissionsExt as _;
    let f = Fixture::new();
    let file = f.home(
        ".claude/skills/known/SKILL.md",
        "---\ndescription: Visible\n---\n",
    );
    let dir = file.parent().unwrap();
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o100)).unwrap();
    let limited = scan(&f.roots);
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let item = named(&skills(limited.report()), "known");
    assert_eq!(skill(item).description.as_deref(), Some("Visible"));
    let restored = scan(&f.roots);
    assert!(
        skill(named(&skills(restored.report()), "known"))
            .folder
            .is_some()
    );
}

#[test]
fn replacing_a_skill_by_a_private_link_invalidates_the_old_view_until_recovery() {
    use layerglass_core::model::FileState;
    let f = Fixture::new();
    let path = ".claude/skills/known/SKILL.md";
    let file = f.home(path, "---\ndescription: Local\n---\n");
    let private = f.home(".ssh/notes", "---\ndescription: PrivateMarker\n---\n");
    let before = scan(&f.roots);
    let id = &named(&skills(before.report()), "known").file;
    assert!(before.read_file(id).unwrap().text.contains("Local"));
    std::fs::remove_file(&file).unwrap();
    f.link(&private, path);
    assert!(before.read_file(id).is_err());
    let restricted = scan(&f.roots);
    let entry = restricted
        .report()
        .files
        .iter()
        .find(|row| &row.id == id)
        .unwrap();
    assert_eq!(entry.state, FileState::Sensitive);
    assert!(
        !serde_json::to_string(restricted.report())
            .unwrap()
            .contains("PrivateMarker")
    );
    std::fs::remove_file(&file).unwrap();
    f.home(path, "---\ndescription: Restored\n---\n");
    let after = scan(&f.roots);
    assert_eq!(
        skill(named(&skills(after.report()), "known"))
            .description
            .as_deref(),
        Some("Restored")
    );
}
