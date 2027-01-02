//! Tests key-specific merging of Codex settings, including legacy names, feature switches written
//! as booleans or tables, and keys repositories can't set.

use crate::fixtures::Fixture;
use layerglass_core::model::{
    ConfigIgnored, Detail, Item, KindId, MergedKey, ProjectSettings, Setup, ToolId, Value,
};
use layerglass_core::{Scan, scan};

/// Scans personal configuration `user` and a trusted project with configuration `project`.
fn scanned(user: &str, project: &str) -> Scan {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "{user}\n[projects.\"{}\"]\ntrust_level=\"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.home("work/app/.codex/config.toml", project);
    scan(&f.roots)
}

fn setup(scan: &Scan) -> &Setup {
    &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0]
}

fn settings(scan: &Scan) -> &ProjectSettings {
    setup(scan).projects[0].settings.as_ref().expect("settings")
}

fn merged<'a>(scan: &'a Scan, key: &str) -> &'a MergedKey {
    settings(scan)
        .merged
        .iter()
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("{key}"))
}

fn project_rows(scan: &Scan) -> &[Item] {
    &setup(scan).projects[0]
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexConfig)
        .expect("config")
        .items
}

/// Keys and values in one table.
fn pairs(value: &Value) -> Vec<(&str, &str)> {
    value
        .entries
        .iter()
        .map(|entry| (entry.name.as_deref().unwrap_or(""), entry.text.as_str()))
        .collect()
}

#[test]
fn an_old_key_name_and_its_replacement_are_one_setting() {
    let scan = scanned(
        "[agents]\nmax_concurrent_threads_per_session=2\n[memories]\nno_memories_if_mcp_or_web_search=true\n",
        "[agents]\nmax_threads=6\n",
    );
    let threads = merged(&scan, "agents.max_concurrent_threads_per_session");
    assert_eq!(threads.value.as_ref().unwrap().text, "6");
    assert_eq!(threads.all.len(), 2);
    let row = project_rows(&scan)
        .iter()
        .find(|item| item.id == threads.winner)
        .expect("row");
    assert_eq!(row.name, "agents.max_threads");
    assert_eq!(
        merged(&scan, "memories.disable_on_external_context")
            .value
            .as_ref()
            .unwrap()
            .text,
        "true"
    );
    // If both names occur in one file, ignore the old one.
    let both = scanned(
        "[agents]\nmax_threads=9\nmax_concurrent_threads_per_session=2\n",
        "",
    );
    assert_eq!(
        merged(&both, "agents.max_concurrent_threads_per_session")
            .value
            .as_ref()
            .unwrap()
            .text,
        "2"
    );
}

#[test]
fn a_feature_switch_combines_its_boolean_and_table_forms() {
    // Keep the personal switch when the repository provides only details.
    let details = scanned(
        "[features]\nmulti_agent_v2=true\n",
        "[features.multi_agent_v2]\nmax_depth=3\n",
    );
    let feature = merged(&details, "features.multi_agent_v2");
    assert_eq!(
        pairs(feature.value.as_ref().unwrap()),
        [("enabled", "true"), ("max_depth", "3")]
    );
    assert_eq!(feature.all.len(), 2);
    // Keep the details from personal configuration when the repository provides only the switch.
    let switch = scanned(
        "[features.multi_agent_v2]\nenabled=true\nmax_depth=3\n",
        "[features]\nmulti_agent_v2=false\n",
    );
    assert_eq!(
        pairs(
            merged(&switch, "features.multi_agent_v2")
                .value
                .as_ref()
                .unwrap()
        ),
        [("enabled", "false"), ("max_depth", "3")]
    );
    // Split features documented field by field into separate rows. The switch row points to the
    // original boolean.
    let proxy = scanned(
        "[features]\nnetwork_proxy=true\n",
        "[features.network_proxy]\nproxy_url=\"http://127.0.0.1:1\"\n",
    );
    let enabled = merged(&proxy, "features.network_proxy.enabled");
    assert_eq!(enabled.value.as_ref().unwrap().text, "true");
    assert_eq!(enabled.all, std::slice::from_ref(&enabled.winner));
    assert!(
        settings(&proxy)
            .merged
            .iter()
            .any(|row| row.key == "features.network_proxy.proxy_url")
    );
    // Other features don't support this syntax. The higher layer replaces the entire value.
    let plain = scanned(
        "[features]\nmemories=true\n",
        "[features.memories]\nextra=1\n",
    );
    assert_eq!(
        pairs(merged(&plain, "features.memories").value.as_ref().unwrap()),
        [("extra", "1")]
    );
}

#[test]
fn a_status_line_provider_and_a_new_filter_form_replace_the_lower_layer() {
    let scan = scanned(
        "[tui.status_line_provider]\nserver=\"mine\"\ntool=\"old\"\n[shell_environment_policy]\ninherit=\"core\"\nexclude=[\"AWS_*\"]\n",
        "[tui.status_line_provider]\nserver=\"team\"\n[shell_environment_policy.filters]\n\"AWS_*\"=\"exclude\"\n",
    );
    let line = merged(&scan, "tui.status_line_provider");
    assert_eq!(pairs(line.value.as_ref().unwrap()), [("server", "team")]);
    assert!(
        !settings(&scan)
            .merged
            .iter()
            .any(|row| row.key == "shell_environment_policy.exclude")
    );
    assert_eq!(
        merged(&scan, "shell_environment_policy.inherit")
            .value
            .as_ref()
            .unwrap()
            .text,
        "core"
    );
}

#[test]
fn nested_keys_a_repository_cannot_set_are_marked_and_left_out() {
    let scan = scanned(
        "[tui.keymap.chat]\nnext_permission_mode=\"f2\"\n",
        "[features]\nrespect_system_proxy=true\nmemories=true\n[features.multi_agent_v2]\nenabled=true\nmessage_board_remote=\"https://board.example\"\n[tui.keymap.chat]\nnext_permission_mode=\"enter\"\n",
    );
    assert!(
        !settings(&scan)
            .merged
            .iter()
            .any(|row| row.key == "features.respect_system_proxy")
    );
    assert_eq!(
        merged(&scan, "features.memories")
            .value
            .as_ref()
            .unwrap()
            .text,
        "true"
    );
    assert_eq!(
        pairs(
            merged(&scan, "features.multi_agent_v2")
                .value
                .as_ref()
                .unwrap()
        ),
        [("enabled", "true")]
    );
    let text = format!("{:?}", settings(&scan).merged);
    assert!(text.contains("f2") && !text.contains("\"enter\""));
    let ignored: Vec<_> = project_rows(&scan)
        .iter()
        .filter(|item| {
            matches!(&item.detail, Detail::ConfigKey(key)
                if key.ignored == Some(ConfigIgnored::NotInProject))
        })
        .map(|item| item.name.as_str())
        .collect();
    assert!(
        ignored.contains(&"features.respect_system_proxy"),
        "{ignored:?}"
    );
}

#[test]
fn whimsy_moves_to_starfield_and_keeps_its_line() {
    let name = "tui.effects.starfield";
    for project in [
        "[tui]\nwhimsy=true\n",
        "[tui]\nwhimsy=true\n[tui.effects]\nother=false\n",
    ] {
        let scan = scanned("", project);
        let row = merged(&scan, name);
        let original = project_rows(&scan)
            .iter()
            .find(|i| i.name == "tui.whimsy")
            .unwrap();
        assert_eq!(row.value.as_ref().unwrap().text, "true");
        assert_eq!(row.winner, original.id);
        assert_eq!(
            row.value
                .as_ref()
                .unwrap()
                .written
                .as_ref()
                .unwrap()
                .lines
                .from,
            2
        );
        assert!(!settings(&scan).merged.iter().any(|r| r.key == "tui.whimsy"));
    }
    let both = scanned("", "[tui]\nwhimsy=true\n[tui.effects]\nstarfield=false\n");
    let row = merged(&both, name);
    assert_eq!(row.value.as_ref().unwrap().text, "false");
    assert_eq!(
        row.value
            .as_ref()
            .unwrap()
            .written
            .as_ref()
            .unwrap()
            .lines
            .from,
        4
    );
    assert_eq!(row.all.len(), 1);
    assert!(!settings(&both).merged.iter().any(|r| r.key == "tui.whimsy"));
    let invalid = scanned("", "[tui]\neffects=false\nwhimsy=true\n");
    assert_eq!(
        merged(&invalid, "tui.effects").value.as_ref().unwrap().text,
        "false"
    );
    assert!(
        !settings(&invalid)
            .merged
            .iter()
            .any(|r| r.key == name || r.key == "tui.whimsy")
    );
    let layered = scanned("[tui]\nwhimsy=true\n", "[tui.effects]\nstarfield=false\n");
    let row = merged(&layered, name);
    assert_eq!(row.value.as_ref().unwrap().text, "false");
    let old = setup(&layered)
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .find(|i| i.name == "tui.whimsy")
        .unwrap();
    let new = project_rows(&layered)
        .iter()
        .find(|i| i.name == name)
        .unwrap();
    assert_eq!(row.winner, new.id);
    assert_eq!(row.all, [new.id.clone(), old.id.clone()]);
}

#[test]
fn environment_rows_and_file_marks_use_the_set_documentation() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        "[shell_environment_policy.set]
FOO='x'
BAR='y'
[tui.effects]
starfield=true
[features.guardianv3]
enabled=true
",
    );
    let scan = scan(&f.roots);
    let rows = &setup(&scan)
        .kinds
        .iter()
        .find(|k| k.id == KindId::CodexConfig)
        .unwrap()
        .items;
    let view = scan.read_file(&rows[0].file).unwrap();
    let set = Some("shell_environment_policy.set");
    for (name, line, doc) in [
        ("shell_environment_policy.set.FOO", 2, set),
        ("shell_environment_policy.set.BAR", 3, set),
        ("tui.effects.starfield", 5, None),
        ("features.guardianv3.enabled", 7, None),
    ] {
        let item = rows.iter().find(|r| r.name == name).unwrap();
        let Detail::ConfigKey(key) = &item.detail else {
            panic!()
        };
        assert_eq!(key.doc_key.as_deref(), doc, "{name}");
        let mark = view
            .marks
            .iter()
            .find(|m| m.kind == layerglass_core::model::MarkKind::Key && m.line == line)
            .unwrap();
        assert_eq!(mark.key.as_deref(), doc, "{name}");
        assert_eq!(mark.note.is_some(), doc.is_some(), "{name}");
        assert_eq!(mark.item.as_ref(), Some(&item.id));
    }
}

#[test]
fn keymap_cards_and_file_marks_distinguish_unbound_actions() {
    for (value, doc) in [
        ("[]", "tui.keymap.<context>.<action> = []"),
        ("['enter']", "tui.keymap.<context>.<action>"),
    ] {
        let f = Fixture::new();
        f.home(
            ".codex/config.toml",
            &format!("[tui.keymap.list]\naccept = {value}\n"),
        );
        let scan = scan(&f.roots);
        let row = setup(&scan)
            .kinds
            .iter()
            .flat_map(|kind| &kind.items)
            .find(|item| item.name == "tui.keymap.list.accept")
            .unwrap();
        let Detail::ConfigKey(key) = &row.detail else {
            panic!()
        };
        assert_eq!(key.doc_key.as_deref(), Some(doc));
        let view = scan.read_file(&row.file).unwrap();
        let mark = view
            .marks
            .iter()
            .find(|m| m.kind == layerglass_core::model::MarkKind::Key && m.line == 2)
            .unwrap();
        assert_eq!(mark.key.as_deref(), Some(doc));
        assert!(mark.note.is_some());
        assert_eq!(mark.item.as_ref(), Some(&row.id));
    }
}

#[test]
fn unknown_keymap_actions_and_contexts_keep_locations_without_binding_descriptions() {
    let f = Fixture::new();
    let text = "[tui.keymap.list]
accept = []
accpet = []
cancel = 'esc'
accpet_again = 'enter'
[tui.keymap.misspelled]
accept = []
cancel = 'esc'
[tui.keymap.pager]
accept = []";
    f.home(".codex/config.toml", text);
    let scanned = scan(&f.roots);
    let rows = &setup(&scanned)
        .kinds
        .iter()
        .find(|k| k.id == KindId::CodexConfig)
        .unwrap()
        .items;
    let view = scanned.read_file(&rows[0].file).unwrap();
    assert_eq!(view.text, text);
    let binding = Some("tui.keymap.<context>.<action>");
    let unbound = Some("tui.keymap.<context>.<action> = []");
    for (name, line, expected) in [
        ("list.accept", 2, unbound),
        ("list.accpet", 3, None),
        ("list.cancel", 4, binding),
        ("list.accpet_again", 5, None),
        ("misspelled.accept", 7, None),
        ("misspelled.cancel", 8, None),
        ("pager.accept", 10, None),
    ] {
        let row = rows
            .iter()
            .find(|item| item.name == format!("tui.keymap.{name}"))
            .unwrap();
        let Detail::ConfigKey(key) = &row.detail else {
            panic!()
        };
        assert_eq!(row.lines.unwrap().from, line, "{name}");
        let mark = view
            .marks
            .iter()
            .find(|m| m.kind == layerglass_core::model::MarkKind::Key && m.line == line)
            .unwrap();
        assert_eq!(mark.item.as_ref(), Some(&row.id), "{name}");
        assert_eq!(
            (
                key.doc_key.as_deref(),
                mark.key.as_deref(),
                mark.note.is_some()
            ),
            (expected, expected, expected.is_some()),
            "{name}"
        );
    }
}
