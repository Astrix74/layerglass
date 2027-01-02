//! Checks the source files for output styles and saved workflows and the configuration switch for
//! cross-session messaging.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, Item, KindId, OutputStyle, Report, Source, UseHow, UseState};
use layerglass_core::scan;

fn items(report: &Report, kind: KindId) -> Vec<&Item> {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == kind)
        .map(|k| k.items.iter().collect())
        .unwrap_or_default()
}

fn style(item: &Item) -> &OutputStyle {
    match &item.detail {
        Detail::OutputStyle(s) => s,
        other => panic!("not a style: {other:?}"),
    }
}

fn setting_uses(report: &Report, key: &str) -> Vec<layerglass_core::model::Use> {
    let settings = items(report, KindId::Settings);
    let item = settings.iter().find(|i| i.name == key).expect(key);
    match &item.detail {
        Detail::Setting(s) => s.uses.clone(),
        other => panic!("not a setting: {other:?}"),
    }
}

#[test]
fn the_setting_picks_a_style_by_its_exact_name() {
    let f = Fixture::new();
    f.home(
        ".claude/output-styles/terse.md",
        "---\nname: Terse\ndescription: Short\nkeep-coding-instructions: true\n---\nBe short.\n",
    );
    f.home(".claude/output-styles/other.md", "Other\n");
    f.home(".claude/settings.json", r#"{ "outputStyle": "Terse" }"#);
    let scan = scan(&f.roots);
    let report = scan.report();
    let styles = items(report, KindId::OutputStyles);
    let terse = styles.iter().find(|i| i.name == "Terse").expect("terse");
    assert!(style(terse).in_use);
    assert_eq!(style(terse).description.as_deref(), Some("Short"));
    assert_eq!(style(terse).fields[0].name, "keep-coding-instructions");
    let other = styles
        .iter()
        .find(|i| i.name == "other")
        .expect("by file name");
    assert!(!style(other).in_use);
    let uses = setting_uses(report, "outputStyle");
    assert_eq!(uses[0].how, UseHow::Select);
    assert_eq!(uses[0].item.as_deref(), Some(terse.id.as_str()));
}

#[test]
fn a_built_in_style_points_at_nothing_and_a_wrong_name_says_so() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{ "outputStyle": "Explanatory" }"#,
    );
    let scan_a = scan(&f.roots);
    assert!(setting_uses(scan_a.report(), "outputStyle").is_empty());
    f.home(
        ".claude/settings.json",
        r#"{ "outputStyle": "explanatory" }"#,
    );
    let scan_b = scan(&f.roots);
    assert_eq!(
        setting_uses(scan_b.report(), "outputStyle")[0].state,
        UseState::Missing
    );
}

#[test]
fn a_plugins_style_goes_by_its_plugin_and_can_force_itself() {
    let f = Fixture::new();
    let root = ".claude/plugins/cache/m/p/1.0.0";
    let install = f.path(root);
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "plugins": {{ "p@m": [{{ "scope": "user", "installPath": "{}" }}] }} }}"#,
            install.display()
        ),
    );
    f.home(&format!("{root}/output-styles/a.md"), "---\nname: a\n---\n");
    f.home(
        &format!("{root}/output-styles/b.md"),
        "---\nname: b\nforce-for-plugin: yes\n---\n",
    );
    f.home(".claude/settings.json", r#"{ "outputStyle": "p:a" }"#);
    f.enable_plugin("p@m");
    let scan = scan(&f.roots);
    let report = scan.report();
    let styles = items(report, KindId::OutputStyles);
    let a = styles.iter().find(|i| i.name == "p:a").expect("a");
    assert_eq!(a.source, Source::Plugin);
    // A style that declares `force-for-plugin` takes precedence over the output style selected in
    // the settings file.
    assert!(!style(a).in_use);
    assert!(style(styles.iter().find(|i| i.name == "p:b").expect("b")).in_use);
}

#[test]
fn a_workflow_goes_by_its_meta_and_its_script_stays_as_it_is() {
    let f = Fixture::new();
    f.home(
        ".claude/workflows/x.js",
        "export const meta = {\n  name: 'review',\n  description: 'Review it',\n  phases: [{ title: 'One' }, { title: 'Two' }],\n}\nawait agent('go')\n",
    );
    f.home(".claude/workflows/plain.js", "await agent('go')\n");
    f.home(".claude/workflows/notes.md", "not a workflow\n");
    let scan = scan(&f.roots);
    let list = items(scan.report(), KindId::Workflows);
    let names: Vec<&str> = list.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["plain", "review"]);
    let Detail::Workflow(w) = &list[1].detail else {
        panic!("not a workflow");
    };
    assert_eq!(w.command, "/review");
    assert_eq!(w.description.as_deref(), Some("Review it"));
    assert_eq!(w.phases, ["One", "Two"]);
}

#[test]
fn a_long_workflow_in_a_plugin_keeps_its_name_and_phases() {
    let f = Fixture::new();
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(
        ".claude/plugins/installed_plugins.json",
        &serde_json::json!({ "version": 2, "plugins": { "p@m": [
            { "scope": "user", "installPath": f.path(root), "version": "1.0.0" }
        ] } })
        .to_string(),
    );
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{"name":"p"}"#,
    );
    f.home(
        &format!("{root}/skills/one/SKILL.md"),
        "---\nname: one\ndescription: x\n---\n",
    );
    let meta = "export const meta = { name: 'review', phases: [{ title: 'One' }] }\n";
    f.home(
        &format!("{root}/workflows/x.js"),
        &format!("{meta}{}", "// note\n".repeat(10_000)),
    );
    f.enable_plugin("p@m");
    let scan = scan(&f.roots);
    let list = items(scan.report(), KindId::Workflows);
    let Detail::Workflow(w) = &list[0].detail else {
        panic!("not a workflow");
    };
    assert_eq!((w.command.as_str(), w.phases.len()), ("/p:review", 1));
}

#[test]
fn messaging_lists_its_key_under_an_id_of_its_own() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{ "crossSessionInbound": "hold" }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let list = items(report, KindId::Messaging);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "crossSessionInbound");
    let settings = items(report, KindId::Settings);
    assert_ne!(list[0].id, settings[0].id);
    let mut ids: Vec<&str> = report.tools[0].setups[0]
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .map(|i| i.id.as_str())
        .collect();
    let all = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), all);
}
