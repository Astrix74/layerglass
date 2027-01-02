//! Codex linked worktrees use hooks from the main checkout. Regular settings and keys projects
//! can't set still appear separately under their actual files.

use crate::fixtures::Fixture;
use layerglass_core::model::{ConfigIgnored, Detail, Item, Kind, KindId, Project, Setup, ToolId};
use layerglass_core::{Scan, change_matters, scan};

fn tool(s: &Scan) -> &Setup {
    &s.report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::Codex)
        .unwrap()
        .setups[0]
}

fn used_project(s: &Scan) -> &Project {
    tool(s)
        .projects
        .iter()
        .find(|project| project.used)
        .unwrap()
}

fn items(kinds: &[Kind], kind: KindId) -> &[Item] {
    kinds
        .iter()
        .find(|k| k.id == kind)
        .map_or(&[], |k| k.items.as_slice())
}

fn runs(kinds: &[Kind]) -> Vec<&str> {
    let mut found: Vec<_> = items(kinds, KindId::CodexHooks)
        .iter()
        .filter_map(|item| match &item.detail {
            Detail::Hook(hook) => Some(hook.runs.as_str()),
            _ => None,
        })
        .collect();
    found.sort_unstable();
    found
}

fn config_row<'a>(s: &'a Scan, kinds: &'a [Kind], file: &str, top: &str) -> &'a Item {
    let file = &s.report().files.iter().find(|f| f.path == file).unwrap().id;
    items(kinds, KindId::CodexConfig)
        .iter()
        .find(|i| &i.file == file && i.name.split('.').next() == Some(top))
        .unwrap()
}

fn ignored(item: &Item) -> Option<ConfigIgnored> {
    match &item.detail {
        Detail::ConfigKey(key) => key.ignored,
        _ => panic!("config key"),
    }
}

fn inline(command: &str) -> String {
    format!("\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype='command'\ncommand='{command}'\n")
}

fn json(command: &str) -> String {
    serde_json::json!({"hooks":{"Stop":[{"hooks":[{"type":"command","command":command}]}]}})
        .to_string()
}

fn record(f: &Fixture, cwd: &str, level: &str, user: &str) {
    f.home(
        ".codex/config.toml",
        &format!(
            "{user}\n[projects.\"{}\"]\ntrust_level='{level}'\n",
            f.path("tree").display()
        ),
    );
    f.home(
        ".codex/archived_sessions/rollout-here.jsonl",
        &serde_json::json!({"type":"session_meta","payload":{"cwd":f.path(cwd)}}).to_string(),
    );
}

fn worktree(f: &Fixture) {
    f.home("main/.git/HEAD", "ref: refs/heads/main\n");
    f.home("tree/.git", "gitdir: ../main/.git/worktrees/tree\n");
    f.home("main/.git/worktrees/tree/gitdir", "../../../../tree/.git\n");
    f.home("main/.git/worktrees/tree/commondir", "../..\n");
}

#[test]
fn each_worktree_layer_uses_the_matching_main_hook_files_and_keeps_ordinary_config_local() {
    let f = Fixture::new();
    worktree(&f);
    record(&f, "tree/sub", "trusted", &inline("user-inline"));
    f.home(".codex/hooks.json", &json("user-json"));
    f.home(
        "tree/.codex/config.toml",
        &format!(
            "model='worktree'\n[features]\nhooks=true\n{}",
            inline("tree-inline")
        ),
    );
    f.home("tree/.codex/hooks.json", &json("tree-json"));
    f.home("tree/sub/.codex/hooks.json", &json("tree-sub-json"));
    f.home("main/.codex/config.toml", &format!("model='main'\nmodel_instructions_file='extra.md'\n[features]\nhooks=false\n[mcp_servers.main_only]\ncommand='main-only-server'\n{}", inline("main-inline")));
    f.home(
        "main/.codex/extra.md",
        "not a worktree configuration source",
    );
    f.home("main/.codex/hooks.json", &json("main-json"));
    f.home("main/sub/.codex/config.toml", &inline("main-sub-inline"));
    f.home("main/sub/.codex/hooks.json", &json("main-sub-json"));
    let s = scan(&f.roots);
    let project = used_project(&s);
    assert_eq!(
        runs(&project.kinds),
        [
            "main-inline",
            "main-json",
            "main-sub-inline",
            "main-sub-json"
        ]
    );
    assert_eq!(runs(&tool(&s).kinds), ["user-inline", "user-json"]);
    assert!(items(&project.kinds, KindId::CodexMcp).is_empty());
    assert!(
        items(&project.kinds, KindId::CodexHooks)
            .iter()
            .all(|i| matches!(&i.detail, Detail::Hook(h) if h.off.is_none()))
    );
    let keys = &project.settings.as_ref().unwrap().merged;
    assert_eq!(
        keys.iter()
            .find(|key| key.key == "model")
            .unwrap()
            .value
            .as_ref()
            .unwrap()
            .text,
        "worktree"
    );
    let work = config_row(&s, &project.kinds, "~/tree/.codex/config.toml", "hooks");
    assert_eq!(ignored(work), Some(ConfigIgnored::MainCheckoutHooks));
    let hooks = keys.iter().find(|key| key.key == "hooks").unwrap();
    let root = config_row(&s, &project.kinds, "~/main/.codex/config.toml", "hooks");
    let sub = config_row(&s, &project.kinds, "~/main/sub/.codex/config.toml", "hooks");
    let user = config_row(&s, &tool(&s).kinds, "~/.codex/config.toml", "hooks");
    assert_eq!(hooks.winner, sub.id);
    assert_eq!(
        hooks.all,
        [sub.id.clone(), root.id.clone(), user.id.clone()]
    );
    assert_eq!(ignored(root), None);
    assert!(
        matches!(&sub.detail, Detail::ConfigKey(key) if key.uses.len()==1 && key.uses[0].text.contains("main-sub-inline"))
    );
    assert!(
        !s.report()
            .files
            .iter()
            .any(|f| f.path.ends_with("extra.md") || f.path == "~/tree/.codex/hooks.json")
    );
    let watch = s.watch_paths();
    for name in [
        "main/.codex/hooks.json",
        "main/sub/.codex/config.toml",
        "tree/.codex/config.toml",
    ] {
        assert!(change_matters(&watch, &f.path(name)), "{name}");
    }
    assert!(!change_matters(
        &watch,
        &f.path("tree/sub/.codex/hooks.json")
    ));
}

#[test]
fn missing_main_directories_wait_for_creation_and_missing_worktree_layers_do_not_import_main_hooks()
{
    let f = Fixture::new();
    worktree(&f);
    record(&f, "tree/sub/deep", "trusted", "");
    f.home(
        "tree/sub/deep/.codex/config.toml",
        &inline("never-from-worktree"),
    );
    f.home(
        "main/.codex/hooks.json",
        &json("no-corresponding-worktree-layer"),
    );
    let first = scan(&f.roots);
    let project = used_project(&first);
    assert!(runs(&project.kinds).is_empty());
    assert!(
        !project
            .settings
            .as_ref()
            .unwrap()
            .merged
            .iter()
            .any(|key| key.key == "hooks")
    );
    assert!(change_matters(&first.watch_paths(), &f.path("main/sub")));
    let raw = config_row(
        &first,
        &project.kinds,
        "~/tree/sub/deep/.codex/config.toml",
        "hooks",
    );
    assert_eq!(ignored(raw), Some(ConfigIgnored::MainCheckoutHooks));
    f.home("main/sub/deep/.codex/hooks.json", &json("created-in-main"));
    let second = scan(&f.roots);
    assert_eq!(runs(&used_project(&second).kinds), ["created-in-main"]);
    assert!(
        !second
            .report()
            .files
            .iter()
            .any(|f| f.path == "~/main/.codex/hooks.json")
    );
    record(&f, "tree/sub/deep", "untrusted", "");
    let untrusted = scan(&f.roots);
    let project = used_project(&untrusted);
    assert!(runs(&project.kinds).is_empty());
    assert_eq!(
        ignored(config_row(
            &untrusted,
            &project.kinds,
            "~/tree/sub/deep/.codex/config.toml",
            "hooks"
        )),
        Some(ConfigIgnored::Untrusted)
    );
    assert!(
        !untrusted
            .report()
            .files
            .iter()
            .any(|f| f.path.starts_with("~/main/") && f.name == "hooks.json")
    );
}

#[test]
fn ordinary_checkouts_keep_their_hooks_and_only_the_user_layer_can_set_the_two_machine_keys() {
    let f = Fixture::new();
    f.home("tree/.git/HEAD", "ref: refs/heads/main\n");
    let values = |v: &str| {
        format!(
            "experimental_realtime_webrtc_call_base_url='https://{v}.invalid'\n[responses_api_metadata]\nentry='{v}'\n"
        )
    };
    record(&f, "tree", "trusted", &values("user"));
    f.home(
        "tree/.codex/config.toml",
        &(values("project") + &inline("ordinary-inline")),
    );
    f.home("tree/.codex/hooks.json", &json("ordinary-json"));
    let s = scan(&f.roots);
    let project = used_project(&s);
    assert_eq!(runs(&project.kinds), ["ordinary-inline", "ordinary-json"]);
    assert_eq!(
        ignored(config_row(
            &s,
            &project.kinds,
            "~/tree/.codex/config.toml",
            "hooks"
        )),
        None
    );
    for top in [
        "responses_api_metadata",
        "experimental_realtime_webrtc_call_base_url",
    ] {
        let project_row = config_row(&s, &project.kinds, "~/tree/.codex/config.toml", top);
        let user_row = config_row(&s, &tool(&s).kinds, "~/.codex/config.toml", top);
        assert_eq!(ignored(project_row), Some(ConfigIgnored::NotInProject));
        assert_eq!(ignored(user_row), None);
        let key = project
            .settings
            .as_ref()
            .unwrap()
            .merged
            .iter()
            .find(|k| k.key == user_row.name)
            .unwrap();
        assert_eq!(key.winner, user_row.id);
        assert_eq!(key.all.as_slice(), std::slice::from_ref(&user_row.id));
    }
}

#[test]
fn project_hooks_do_not_read_external_link_targets() {
    let f = Fixture::new();
    record(&f, "tree", "trusted", "");
    f.home("tree/.git/HEAD", "ref: refs/heads/main\n");
    f.home("tree/.codex/hooks.json", &json("node ./check.js"));
    let target = f.home("elsewhere/check.js", "private");
    f.link(&target, "tree/check.js");
    let s = scan(&f.roots);
    let hook = &items(&used_project(&s).kinds, KindId::CodexHooks)[0];
    let Detail::Hook(hook) = &hook.detail else {
        panic!()
    };
    let usage = &hook.uses[0];
    assert!(usage.file.is_none());
    assert_eq!(
        usage.problem,
        Some(layerglass_core::model::ReferenceProblem::OutsideScope)
    );
}

#[test]
fn subdirectory_project_hooks_can_read_scripts_at_the_declaring_layer() {
    let f = Fixture::new();
    record(&f, "tree/sub", "trusted", "");
    f.home("tree/.git/HEAD", "ref: refs/heads/main\n");
    f.home("tree/sub/inside.js", "inside");
    let root = f.home("tree/root.js", "root");
    f.home(
        "tree/.codex/hooks.json",
        &json(&format!("node '{}' ./inside.js", root.display())),
    );
    let s = scan(&f.roots);
    let hook = &items(&used_project(&s).kinds, KindId::CodexHooks)[0];
    let uses = hook.uses();
    assert_eq!(uses.len(), 2);
    assert!(uses.iter().all(|u| u.file.is_some()), "{uses:?}");
}

#[test]
fn worktree_project_hooks_can_read_scripts_from_the_main_checkout() {
    let f = Fixture::new();
    worktree(&f);
    record(&f, "tree/sub", "trusted", "");
    f.home("tree/.codex/config.toml", "[features]\nhooks=true\n");
    f.home("tree/sub/inside.js", "inside");
    let root = f.home("main/root.js", "root");
    f.home(
        "main/.codex/hooks.json",
        &json(&format!("node '{}' ./inside.js", root.display())),
    );
    let s = scan(&f.roots);
    let hook = &items(&used_project(&s).kinds, KindId::CodexHooks)[0];
    let uses = hook.uses();
    assert_eq!(uses.len(), 2);
    assert!(uses.iter().all(|u| u.file.is_some()), "{uses:?}");
}
