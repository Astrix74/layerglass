//! Checks which subagent files take effect, their declarations and references, and their memory
//! directories.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{
    AgentSkip, Detail, Item, KindId, Report, Source, Subagent, UseHow, UseState,
};
use layerglass_core::scan;

fn agents(report: &Report) -> Vec<&Item> {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Subagents)
        .map(|k| k.items.iter().collect())
        .unwrap_or_default()
}

fn named<'a>(items: &[&'a Item], name: &str) -> &'a Item {
    items
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("no item named {name}"))
}

fn agent(item: &Item) -> &Subagent {
    match &item.detail {
        Detail::Subagent(a) => a,
        other => panic!("not a subagent: {other:?}"),
    }
}

#[test]
fn a_subagent_lists_its_fields_and_leads_to_what_it_preloads_and_remembers() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/style/SKILL.md",
        "---\ndescription: S\n---\n",
    );
    f.home(
        ".claude/agents/review/reviewer.md",
        "---\nname: reviewer\ndescription: Reviews\ntools: Read, Bash\nskills:\n  - style\n  - built-in\nmemory: user\n---\nYou review.\n",
    );
    f.home(".claude/agent-memory/reviewer/MEMORY.md", "# Notes\n");
    f.home(".claude/agent-memory/reviewer/topic.md", "More\n");
    f.home(".claude/agent-memory/gone-agent/old.md", "Old\n");
    f.home(
        ".claude/agents/forgetful.md",
        "---\nname: forgetful\ndescription: F\nmemory: user\n---\n",
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let items = agents(report);
    let reviewer = agent(named(&items, "reviewer"));
    assert_eq!(reviewer.description.as_deref(), Some("Reviews"));
    assert_eq!(reviewer.skip, None);
    let fields: Vec<&str> = reviewer.fields.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(fields, ["tools", "skills", "memory"]);
    assert_eq!(reviewer.uses[0].how, UseHow::Preload);
    assert!(reviewer.uses[0].item.is_some());
    // No local skill has this name, but the reference might still point to a built-in skill.
    assert_eq!(reviewer.uses[1].state, UseState::NameOnly);
    assert_eq!(reviewer.uses[2].how, UseHow::Memory);
    assert_eq!(reviewer.uses[2].state, UseState::Found);
    assert_eq!(
        reviewer.uses[2].text,
        "~/.claude/agent-memory/reviewer/MEMORY.md"
    );
    let forgetful = agent(named(&items, "forgetful"));
    assert_eq!(forgetful.uses[0].state, UseState::Missing);
    // The scan keeps matching memory files even after the last subagent stops declaring their
    // directory.
    for name in ["topic.md", "old.md"] {
        assert!(report.files.iter().any(|m| m.name == name), "{name}");
    }
}

#[test]
fn files_claude_code_skips_say_why() {
    let f = Fixture::new();
    f.home(".claude/agents/notes.md", "# Just notes\n");
    f.home(".claude/agents/nameless.md", "---\ndescription: D\n---\n");
    f.home(
        ".claude/agents/colon.md",
        "---\nname: a:b\ndescription: D\n---\n",
    );
    f.home(
        ".claude/agents/dash.md",
        "---\nname: -x\ndescription: D\n---\n",
    );
    f.home(".claude/agents/undescribed.md", "---\nname: u\n---\n");
    let scan = scan(&f.roots);
    let items = agents(scan.report());
    let skip = |name: &str| agent(named(&items, name)).skip;
    assert_eq!(skip("notes"), Some(AgentSkip::NoName));
    assert_eq!(skip("nameless"), Some(AgentSkip::NoName));
    assert_eq!(skip("a:b"), Some(AgentSkip::BadName));
    assert_eq!(skip("-x"), Some(AgentSkip::BadName));
    assert_eq!(skip("u"), Some(AgentSkip::NoDescription));
}

#[test]
fn a_plugins_subagent_loads_without_a_name_and_some_fields_dont_apply() {
    let f = Fixture::new();
    f.enable_plugin("p@m");
    let root = ".claude/plugins/cache/m/p/1.0.0";
    let install = f.path(root);
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "plugins": {{ "p@m": [{{ "scope": "user", "installPath": "{}" }}] }} }}"#,
            install.display()
        ),
    );
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "tools" }"#,
    );
    f.home(&format!("{root}/agents/plain.md"), "You help.\n");
    f.home(
        &format!("{root}/agents/review/security.md"),
        "---\nname: audit\ndescription: A\npermissionMode: plan\n---\n",
    );
    let scan = scan(&f.roots);
    let items = agents(scan.report());
    let plain = named(&items, "plain");
    assert_eq!(plain.source, Source::Plugin);
    assert_eq!(agent(plain).skip, None);
    assert_eq!(agent(plain).scoped_name.as_deref(), Some("tools:plain"));
    let audit = agent(named(&items, "audit"));
    assert_eq!(audit.scoped_name.as_deref(), Some("tools:review:audit"));
    assert!(
        audit
            .fields
            .iter()
            .any(|field| field.name == "permissionMode"
                && field.ignored == Some(layerglass_core::model::FieldOff::PluginSubagent))
    );
}

#[test]
fn the_administrators_subagents_come_from_the_managed_folder() {
    let f = Fixture::new();
    f.system(
        "Library/Application Support/ClaudeCode/.claude/agents/company.md",
        "---\nname: company\ndescription: C\n---\n",
    );
    let scan = scan(&f.roots);
    let items = agents(scan.report());
    assert_eq!(named(&items, "company").source, Source::Managed);
}

#[test]
fn oversized_project_agent_does_not_shadow_the_personal_agent() {
    let f = Fixture::new();
    f.home(".claude.json",&serde_json::json!({"projects":{f.path("app").to_str().unwrap():{"lastSessionId":"fixture","hasTrustDialogAccepted":true}}}).to_string());
    f.home(
        ".claude/agents/worker.md",
        "---\nname: worker\ndescription: Personal\n---\n",
    );
    f.home(
        "app/.claude/agents/worker.md",
        &format!(
            "---\nname: worker\ndescription: Project\n#{}\n---\n",
            "a".repeat(65536)
        ),
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let setup = &report.tools[0].setups[0];
    let page = layerglass_core::rules::project_configuration(report, setup, &setup.projects[0]);
    let rows = page
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .filter(|i| i.name == "worker")
        .collect::<Vec<_>>();
    let personal = agent(rows.iter().find(|i| i.source == Source::User).unwrap());
    assert_eq!(personal.description.as_deref(), Some("Personal"));
    assert_eq!(personal.skip, None);
    let project = agent(rows.iter().find(|i| i.source == Source::Project).unwrap());
    assert_eq!(project.skip, Some(AgentSkip::HeaderTooLarge));
}
