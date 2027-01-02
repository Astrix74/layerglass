//! Reads CLAUDE.md from a temporary home folder to check imports, ordinary links, and rule files.
// Creates fixtures, pipes, and test directories only under the temporary root.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use crate::fixtures::Fixture;
use layerglass_core::model::{
    Detail, FileState, Group, Item, MarkKind, Memory, Report, Source, UseHow, UseState,
};
use layerglass_core::{Scan, scan};

fn items(report: &Report) -> &[Item] {
    &report.tools[0].setups[0].kinds[0].items
}

fn memory(item: &Item) -> &Memory {
    match &item.detail {
        Detail::Memory(m) => m,
        other => panic!("{} isn't an instruction file: {other:?}", item.name),
    }
}

fn by_name<'a>(report: &'a Report, name: &str) -> &'a Item {
    items(report)
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("no item {name}"))
}

fn path_of<'a>(report: &'a Report, file: &str) -> &'a str {
    &report
        .files
        .iter()
        .find(|f| f.id == file)
        .expect("file")
        .path
}

#[test]
fn personal_claude_md_lists_imports_right_after_it() {
    let fx = Fixture::new();
    let policy = fx.home(
        ".agent-workflow/POLICY.md",
        "# Working Agreement\n\nBe brief.\n",
    );
    fx.home("notes/style.md", "# Style\n");
    fx.home("guide.md", "# Guide\n");
    fx.home(
        ".claude/CLAUDE.md",
        &format!(
            "# Personal preferences\n\n@{}\nSee @~/notes/style.md and [the guide](../guide.md).\n",
            policy.display()
        ),
    );
    let s = scan(&fx.roots);
    let r = s.report();
    let names: Vec<_> = items(r).iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["CLAUDE.md", "POLICY.md", "style.md"]);

    let top = by_name(r, "CLAUDE.md");
    assert_eq!(
        (top.group, top.source, memory(top).hint.as_deref()),
        (Group::ClaudeMd, Source::User, Some("Personal preferences"))
    );
    assert_eq!(memory(top).parent, None);
    let hows: Vec<_> = memory(top).uses.iter().map(|u| (u.how, u.state)).collect();
    assert_eq!(
        hows,
        [
            (UseHow::Import, UseState::Found),
            (UseHow::Import, UseState::Found),
            (UseHow::Link, UseState::Found)
        ]
    );
    // An ordinary link's target can open separately but doesn't load with CLAUDE.md.
    assert_eq!(memory(top).uses[2].item, None);
    assert_eq!(
        path_of(r, memory(top).uses[2].file.as_deref().expect("file")),
        "~/guide.md"
    );

    let imported = by_name(r, "POLICY.md");
    assert_eq!(memory(imported).parent.as_deref(), Some(top.id.as_str()));
    assert_eq!(memory(imported).hint.as_deref(), Some("Working Agreement"));
    assert_eq!(
        memory(top).uses[0].item.as_deref(),
        Some(imported.id.as_str())
    );
    assert_eq!(path_of(r, &imported.file), "~/.agent-workflow/POLICY.md");
}

#[test]
fn missing_paths_are_reported_but_mentions_are_not() {
    let fx = Fixture::new();
    fx.home(
        ".claude/CLAUDE.md",
        "Ask @team first. Read @docs/old-notes.md and [x](gone.md).\n",
    );
    let s = scan(&fx.roots);
    let top = by_name(s.report(), "CLAUDE.md");
    let uses: Vec<_> = memory(top)
        .uses
        .iter()
        .map(|u| (u.text.as_str(), u.state))
        .collect();
    assert_eq!(
        uses,
        [
            ("@docs/old-notes.md", UseState::Missing),
            ("gone.md", UseState::Missing)
        ]
    );
}

#[test]
fn an_import_through_a_symlink_loop_is_missing_not_on_the_network() {
    let fx = Fixture::new();
    let a = fx.path(".claude/loop-a.md");
    let b = fx.path(".claude/loop-b.md");
    fx.home(".claude/CLAUDE.md", "Read @loop-a.md first.\n");
    fx.link(&b, ".claude/loop-a.md");
    fx.link(&a, ".claude/loop-b.md");
    let s = scan(&fx.roots);
    let top = by_name(s.report(), "CLAUDE.md");
    let uses: Vec<_> = memory(top)
        .uses
        .iter()
        .map(|u| (u.text.as_str(), u.state))
        .collect();
    assert_eq!(uses, [("@loop-a.md", UseState::Missing)]);
}

#[test]
fn imports_stop_after_four_hops() {
    let fx = Fixture::new();
    for n in 1..=5 {
        fx.home(&format!("chain/{n}.md"), &format!("# {n}\n@{}.md\n", n + 1));
    }
    fx.home("chain/6.md", "# 6\n");
    fx.home(".claude/CLAUDE.md", "@~/chain/1.md\n");
    let s = scan(&fx.roots);
    let names: Vec<_> = items(s.report()).iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["CLAUDE.md", "1.md", "2.md", "3.md", "4.md"]);
    let fourth = by_name(s.report(), "4.md");
    assert_eq!(memory(fourth).uses[0].state, UseState::TooDeep);
    // Targets can still open beyond the import depth limit. The interface should show the tool's
    // loading limit.
    assert!(memory(fourth).uses[0].file.is_some());
}

#[test]
fn an_import_cycle_points_back_instead_of_looping() {
    let fx = Fixture::new();
    fx.home("a.md", "# A\n@b.md\n");
    fx.home("b.md", "# B\n@a.md\n");
    fx.home(".claude/CLAUDE.md", "@~/a.md\n");
    let s = scan(&fx.roots);
    let names: Vec<_> = items(s.report()).iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["CLAUDE.md", "a.md", "b.md"]);
    let a = by_name(s.report(), "a.md");
    let b = by_name(s.report(), "b.md");
    assert_eq!(memory(b).uses[0].item.as_deref(), Some(a.id.as_str()));
}

#[test]
fn rules_come_from_subfolders_and_symlinks_with_their_paths() {
    let fx = Fixture::new();
    fx.home(".claude/rules/writing.md", "# Writing\n- short sentences\n");
    fx.home(
        ".claude/rules/lang/rust.md",
        "---\npaths:\n  - \"**/*.rs\"\n---\n\n# Rust\n",
    );
    let shared = fx.home(
        "shared-rules/review.md",
        "---\npaths: [\"src/**\"]\n---\n# Review\n",
    );
    fx.link(&shared, ".claude/rules/review.md");
    // A directory link back to the rules directory mustn't trap the scan in a loop.
    fx.link(&fx.path(".claude/rules"), ".claude/rules/lang/loop");
    fx.home(".claude/rules/.hidden.md", "# hidden\n");
    fx.home(".claude/rules/notes.txt", "not a rule\n");
    let s = scan(&fx.roots);
    let r = s.report();
    let rules: Vec<_> = items(r)
        .iter()
        .filter(|i| i.group == Group::Rules)
        .map(|i| i.name.as_str())
        .collect();
    // Claude Code 2.1.345 reports hidden rules in `InstructionsLoaded`. Other configuration
    // directories have their own discovery rules.
    assert_eq!(rules, [".hidden.md", "rust.md", "review.md", "writing.md"]);
    assert_eq!(memory(by_name(r, "rust.md")).paths, ["**/*.rs"]);
    assert_eq!(memory(by_name(r, "review.md")).paths, ["src/**"]);
    assert!(memory(by_name(r, "writing.md")).paths.is_empty());
    let review = r
        .files
        .iter()
        .find(|f| f.id == by_name(r, "review.md").file)
        .expect("file");
    assert_eq!(review.link_to.as_deref(), Some("~/shared-rules/review.md"));
}

#[test]
fn the_administrators_file_comes_first() {
    let fx = Fixture::new();
    fx.system(
        "Library/Application Support/ClaudeCode/CLAUDE.md",
        "# Company rules\n",
    );
    fx.home(".claude/CLAUDE.md", "# Mine\n");
    let s = scan(&fx.roots);
    let r = s.report();
    let first = &items(r)[0];
    assert_eq!(
        (first.source, memory(first).hint.as_deref()),
        (Source::Managed, Some("Company rules"))
    );
    assert_eq!(
        path_of(r, &first.file),
        "/Library/Application Support/ClaudeCode/CLAUDE.md"
    );
}

#[test]
fn file_views_mark_imports_links_and_masked_secrets() {
    let fx = Fixture::new();
    fx.home("p.md", "# P\n");
    fx.home(
        ".claude/CLAUDE.md",
        "# 说明\n中文 @~/p.md 和 [链接](../p.md)\nGITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz1234567890\n",
    );
    let s = scan(&fx.roots);
    let top = by_name(s.report(), "CLAUDE.md").clone();
    let view = s.read_file(&top.file).expect("view");
    assert_eq!(view.state, FileState::Text);
    let lines: Vec<&str> = view.text.split('\n').collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2], "GITHUB_TOKEN=••••••••");

    let utf16 = |s: &str| s.encode_utf16().count() as u32;
    let import = view
        .marks
        .iter()
        .find(|m| m.kind == MarkKind::Import)
        .expect("import mark");
    assert_eq!((import.line, import.start), (2, utf16("中文 ")));
    assert_eq!(import.end - import.start, utf16("@~/p.md"));
    assert_eq!(import.item.as_deref(), memory(&top).uses[0].item.as_deref());
    let link = view
        .marks
        .iter()
        .find(|m| m.kind == MarkKind::Link)
        .expect("link mark");
    assert_eq!(link.file, memory(&top).uses[1].file);
    let secret = view
        .marks
        .iter()
        .find(|m| m.kind == MarkKind::Secret)
        .expect("secret mark");
    assert_eq!(
        (secret.line, secret.start, secret.secret),
        (3, utf16("GITHUB_TOKEN="), Some(0))
    );

    assert_eq!(
        s.reveal_secret(&top.file, 0, &view.revision)
            .expect("secret"),
        "ghp_abcdefghijklmnopqrstuvwxyz1234567890"
    );
    assert!(s.reveal_secret(&top.file, 1, &view.revision).is_err());
    assert!(s.read_file("f0000000000000000").is_err());
}

#[test]
fn secrets_never_leave_the_core_unasked() {
    let fx = Fixture::new();
    let canary = "ghp_CANARYabcdefghijklmnopqrstuvwxyz0123";
    fx.home(
        "secrets.md",
        &format!("# Deploy with {canary}\napi_key: canary-value-778899\ntoken {canary}\n"),
    );
    fx.home(
        ".claude/CLAUDE.md",
        &format!("@~/secrets.md\nAuthorization: Bearer {canary}\n"),
    );
    let s = scan(&fx.roots);
    let mut everything = serde_json::to_string(s.report()).expect("json");
    for file in &s.report().files {
        everything
            .push_str(&serde_json::to_string(&s.read_file(&file.id).expect("view")).expect("json"));
    }
    assert!(!everything.contains("CANARY"), "a token shape leaked");
    assert!(
        !everything.contains("canary-value-778899"),
        "a secret-named value leaked"
    );
    let counted: u32 = s.report().files.iter().map(|f| f.secrets).sum();
    assert_eq!(counted, 4);
    // Apply the same masking to file titles in the list as to the body.
    assert_eq!(
        memory(by_name(s.report(), "secrets.md")).hint.as_deref(),
        Some("Deploy with ••••••••")
    );
}

#[test]
fn ids_stay_the_same_when_read_again() {
    let fx = Fixture::new();
    fx.home("p.md", "# P\n");
    fx.home(".claude/CLAUDE.md", "@~/p.md\n");
    fx.home(".claude/rules/a.md", "# A\n");
    let ids = |s: &Scan| {
        let r = s.report();
        let mut all: Vec<String> = items(r).iter().map(|i| i.id.clone()).collect();
        all.extend(r.files.iter().map(|f| f.id.clone()));
        all.push(r.tools[0].setups[0].id.clone());
        all
    };
    let first = ids(&scan(&fx.roots));
    fx.home(".claude/rules/b.md", "# B\n");
    let second = ids(&scan(&fx.roots));
    for id in &first {
        assert!(second.contains(id), "{id} changed");
    }
    let unique: std::collections::HashSet<_> = second.iter().collect();
    assert_eq!(unique.len(), second.len(), "ids repeat");
}

#[test]
fn large_and_binary_files_are_listed_but_not_opened() {
    let fx = Fixture::new();
    fx.bytes("bin.md", b"\x00\x01binary");
    fx.home("big.md", &"x".repeat(4 * 1024 * 1024 + 1));
    fx.home(".claude/CLAUDE.md", "@~/bin.md @~/big.md\n");
    let s = scan(&fx.roots);
    let state = |name: &str| {
        s.report()
            .files
            .iter()
            .find(|f| f.name == name)
            .expect("file")
            .state
    };
    assert_eq!(state("bin.md"), FileState::Binary);
    assert_eq!(state("big.md"), FileState::TooLarge);
    let big = s
        .report()
        .files
        .iter()
        .find(|f| f.name == "big.md")
        .expect("file");
    let view = s.read_file(&big.id).expect("view");
    assert_eq!((view.state, view.text.as_str()), (FileState::TooLarge, ""));
}

#[test]
fn version_comes_from_the_install_path() {
    let fx = Fixture::new();
    assert_eq!(scan(&fx.roots).report().tools[0].version, None);
    assert!(!scan(&fx.roots).report().tools[0].available());

    let fx = Fixture::new();
    fx.system(
        "opt/homebrew/lib/node_modules/@anthropic-ai/claude-code/package.json",
        "{\"name\":\"x\",\"version\":\"2.1.200\"}",
    );
    assert_eq!(
        scan(&fx.roots).report().tools[0].version.as_deref(),
        Some("2.1.200")
    );

    fx.system("opt/homebrew/Caskroom/claude-code/2.1.9/claude", "");
    fx.system("opt/homebrew/Caskroom/claude-code/2.1.10/claude", "");
    assert_eq!(
        scan(&fx.roots).report().tools[0].version.as_deref(),
        Some("2.1.10")
    );

    let bin = fx.home(".local/share/claude/versions/2.1.314", "binary");
    fx.link(&bin, ".local/bin/claude");
    let report = scan(&fx.roots);
    assert_eq!(report.report().tools[0].version.as_deref(), Some("2.1.314"));
    let clients = &report.installations()[0].clients;
    assert_eq!(clients[0].version.as_deref(), Some("2.1.314"));
    assert!(
        clients
            .iter()
            .any(|c| c.version.as_deref() == Some("2.1.10"))
    );
    assert!(report.report().tools[0].available());
}

#[test]
fn a_dangling_installer_link_does_not_count_as_installation() {
    let f = Fixture::new();
    f.link(
        &f.path(".local/share/claude/versions/2.1.314"),
        ".local/bin/claude",
    );
    assert_eq!(
        scan(&f.roots).report().tools[0].status,
        layerglass_core::model::ToolStatus::NotFound
    );
}

#[test]
fn a_file_imported_twice_by_one_file_is_one_item() {
    let fx = Fixture::new();
    fx.home("a.md", "# A\n");
    fx.home(".claude/CLAUDE.md", "See @~/a.md and again @~/a.md\n");
    let s = scan(&fx.roots);
    let names: Vec<_> = items(s.report()).iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["CLAUDE.md", "a.md"]);
    let top = by_name(s.report(), "CLAUDE.md");
    assert_eq!(memory(top).uses.len(), 2);
    assert_eq!(memory(top).uses[0].item, memory(top).uses[1].item);
}

#[test]
fn network_locations_are_never_followed() {
    // These links point to /net. Identify the location without accessing the network volume.
    let fx = Fixture::new();
    fx.link(
        std::path::Path::new("/net/layerglass-test-host/CLAUDE.md"),
        ".claude/CLAUDE.md",
    );
    let s = scan(&fx.roots);
    assert!(
        items(s.report()).is_empty(),
        "a CLAUDE.md linked into /net doesn't load"
    );

    let fx = Fixture::new();
    fx.link(
        std::path::Path::new("/Network/Servers/x/notes.md"),
        "notes.md",
    );
    fx.link(
        std::path::Path::new("/net/layerglass-test-host/rules"),
        ".claude/rules/shared",
    );
    fx.home(".claude/CLAUDE.md", "@~/notes.md\n");
    let s = scan(&fx.roots);
    let top = by_name(s.report(), "CLAUDE.md");
    assert_eq!(memory(top).uses[0].state, UseState::Network);
    assert!(items(s.report()).iter().all(|i| i.group != Group::Rules));
}

#[test]
fn a_pipe_never_blocks_the_scan() {
    let fx = Fixture::new();
    let dir = fx
        .roots
        .system
        .join("opt/homebrew/lib/node_modules/@anthropic-ai/claude-code");
    std::fs::create_dir_all(&dir).expect("dir");
    let made = std::process::Command::new("mkfifo")
        .arg(dir.join("package.json"))
        .status()
        .expect("mkfifo");
    assert!(made.success());
    fx.home(".claude/CLAUDE.md", "# Mine\n");
    let roots = fx.roots.clone();
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let s = scan(&roots);
        let _ = done.send(s.report().tools[0].version.clone());
    });
    let version = finished
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the scan blocked on a pipe");
    assert_eq!(version, None);
}

#[test]
fn links_to_folders_exist_but_dont_open() {
    let fx = Fixture::new();
    std::fs::create_dir_all(fx.path("docs")).expect("dir");
    fx.home(".claude/CLAUDE.md", "[docs](../docs/)\n");
    let s = scan(&fx.roots);
    let top = by_name(s.report(), "CLAUDE.md").clone();
    assert_eq!(
        (
            memory(&top).uses[0].state,
            memory(&top).uses[0].file.as_deref()
        ),
        (UseState::Folder, None)
    );
    let view = s.read_file(&top.file).expect("view");
    assert_eq!(view.marks[0].kind, MarkKind::Folder);
}

#[test]
fn revealing_after_the_file_changed_is_refused() {
    let fx = Fixture::new();
    let path = fx.home(
        ".claude/CLAUDE.md",
        "GITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz1234567890\n",
    );
    let s = scan(&fx.roots);
    let file = by_name(s.report(), "CLAUDE.md").file.clone();
    let view = s.read_file(&file).expect("view");
    fx.home(
        ".claude/CLAUDE.md",
        "DB_PASSWORD=hunter2-new\nGITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz1234567890\n",
    );
    let refused = s
        .reveal_secret(&file, 0, &view.revision)
        .expect_err("stale revision");
    assert_eq!(refused.code(), "fileChanged");
    assert!(path.exists());
}

#[test]
fn credentials_are_never_opened() {
    let fx = Fixture::new();
    fx.home(
        ".ssh/id_ed25519",
        "-----BEGIN OPENSSH PRIVATE KEY-----\nsecretbody\n-----END OPENSSH PRIVATE KEY-----\n",
    );
    fx.home(".claude/CLAUDE.md", "My [keys](~/.ssh/id_ed25519)\n");
    let s = scan(&fx.roots);
    let key = s
        .report()
        .files
        .iter()
        .find(|f| f.name == "id_ed25519")
        .expect("file");
    assert_eq!(key.state, FileState::Sensitive);
    let view = s.read_file(&key.id).expect("view");
    assert_eq!((view.state, view.text.as_str()), (FileState::Sensitive, ""));
}

#[test]
fn old_mac_line_endings_split_lines_and_mask() {
    let fx = Fixture::new();
    fx.home(".claude/CLAUDE.md", "# Mine\rpassword: hunter2\rend");
    let s = scan(&fx.roots);
    let file = by_name(s.report(), "CLAUDE.md").file.clone();
    let view = s.read_file(&file).expect("view");
    assert_eq!(view.text, "# Mine\npassword: ••••••••\nend");
    assert_eq!(view.marks[0].line, 2);
}

#[test]
fn the_latest_homebrew_cask_has_a_version_too() {
    let fx = Fixture::new();
    fx.system(
        "opt/homebrew/Caskroom/claude-code@latest/2.1.320/claude",
        "",
    );
    assert_eq!(
        scan(&fx.roots).report().tools[0].version.as_deref(),
        Some("2.1.320")
    );
}

#[test]
fn a_release_is_newer_than_its_pre_releases_and_pre_releases_compare_by_number() {
    let fx = Fixture::new();
    let version = || scan(&fx.roots).report().tools[0].version.clone();
    fx.system("opt/homebrew/Caskroom/claude-code/2.1.10-beta.1/claude", "");
    fx.system("opt/homebrew/Caskroom/claude-code/2.1.10/claude", "");
    assert_eq!(version().as_deref(), Some("2.1.10"));
    fx.system("opt/homebrew/Caskroom/claude-code/2.1.11-rc.2/claude", "");
    fx.system("opt/homebrew/Caskroom/claude-code/2.1.11-rc.10/claude", "");
    assert_eq!(version().as_deref(), Some("2.1.11-rc.10"));
}

#[test]
fn with_the_package_under_several_nodes_the_newest_node_counts() {
    let fx = Fixture::new();
    let version = || scan(&fx.roots).report().tools[0].version.clone();
    let package = |manager: &str, node: &str, v: &str| {
        fx.home(
            &format!("{manager}/{node}/lib/node_modules/@anthropic-ai/claude-code/package.json"),
            &format!("{{\"name\":\"@anthropic-ai/claude-code\",\"version\":\"{v}\"}}"),
        );
    };
    for (node, v) in [
        ("9.11.2", "1.0.9"),
        ("22.1.0", "1.0.22"),
        ("18.20.4", "1.0.18"),
        ("20.11.1", "1.0.20"),
    ] {
        package(".local/share/mise/installs/node", node, v);
    }
    assert_eq!(version().as_deref(), Some("1.0.22"));
    // nvm version directories start with v. The scan checks mise first.
    let fx = Fixture::new();
    let version = || scan(&fx.roots).report().tools[0].version.clone();
    for (node, v) in [
        ("v9.11.2", "2.0.9"),
        ("v22.1.0", "2.0.22"),
        ("v18.20.4", "2.0.18"),
    ] {
        fx.home(
            &format!(
                ".nvm/versions/node/{node}/lib/node_modules/@anthropic-ai/claude-code/package.json"
            ),
            &format!("{{\"name\":\"@anthropic-ai/claude-code\",\"version\":\"{v}\"}}"),
        );
    }
    assert_eq!(version().as_deref(), Some("2.0.22"));
}

#[test]
fn a_rule_with_a_credential_shaped_filename_is_readable_by_id_and_masked_in_the_report() {
    let f = Fixture::new();
    let token = format!("ghp_{}", "x".repeat(36));
    f.home(&format!(".claude/rules/{token}.md"), "# Rule");
    let s = scan(&f.roots);
    let item = &items(s.report())[0];
    assert!(!serde_json::to_string(s.report()).unwrap().contains(&token));
    assert_eq!(s.read_file(&item.file).unwrap().text, "# Rule");
}

#[test]
fn a_secret_in_an_imports_path_stays_masked() {
    let f = Fixture::new();
    f.home(
        ".claude/CLAUDE.md",
        "@./notes?token=ghp_IMPORTabcdefghijklmnopqrstuvwxyz0123 and [doc](ghp_LINKabcdefghijklmnopqrstuvwxyz012345.md)\n",
    );
    let s = scan(&f.roots);
    let uses = &memory(by_name(s.report(), "CLAUDE.md")).uses;
    assert_eq!(uses.len(), 2);
    assert!(
        uses[0].text.starts_with("@./notes?token="),
        "{}",
        uses[0].text
    );
    let json = serde_json::to_string(s.report()).expect("json");
    assert!(!json.contains("ghp_IMPORT"), "an import's secret leaked");
    assert!(!json.contains("ghp_LINK"), "a link's secret leaked");
}

#[test]
fn all_rules_are_checked_even_after_five_hundred_files_and_eight_subfolders() {
    let fx = Fixture::new();
    for index in 0..500 {
        fx.home(&format!(".claude/rules/rule-{index:03}.md"), "# Rule\n");
    }
    let deep = ".claude/rules/z/one/two/three/four/five/six/seven/eight/nine/last.md";
    fx.home(deep, "@./missing.md\n");
    let data = scan(&fx.roots);
    assert_eq!(items(data.report()).len(), 501);
    let last = by_name(data.report(), "last.md");
    assert_eq!(memory(last).uses[0].state, UseState::Missing);
    let issues = layerglass_core::rules::setup_diagnostics(data.report(), &[]);
    assert!(issues.iter().any(|scope| {
        scope
            .diagnostics
            .iter()
            .any(|issue| issue.source.file == last.file)
    }));
}
