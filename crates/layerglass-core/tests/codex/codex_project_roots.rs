//! Configuration discovery requires a Git directory with HEAD to establish the root. Project
//! instructions and skills use the nearest marker. Each scan reads only the temporary home folder.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, KindId, Source, ToolId};
use layerglass_core::{change_matters, scan};

#[test]
fn an_empty_git_marker_bounds_guidance_and_skills_while_config_reads_the_outer_checkout() {
    let f = Fixture::new();
    let root = f.path("repo");
    let cwd = f.path("repo/sub");
    f.home(
        ".codex/config.toml",
        &format!(
            "model='user'\n[projects.\"{}\"]\ntrust_level='trusted'\n",
            root.display()
        ),
    );
    f.home(
        ".codex/archived_sessions/rollout-child.jsonl",
        &serde_json::json!({
            "type":"session_meta", "payload":{"cwd":cwd}
        })
        .to_string(),
    );
    f.home("repo/.git/HEAD", "ref: refs/heads/main\n");
    f.home("repo/.codex/config.toml", "model='outer'\n");
    f.home("repo/AGENTS.md", "outer");
    f.home("repo/sub/AGENTS.md", "inner");
    f.home(
        "repo/.agents/skills/outer/SKILL.md",
        "---\nname: outer\ndescription: outer\n---\n",
    );
    f.home(
        "repo/sub/.agents/skills/inner/SKILL.md",
        "---\nname: inner\ndescription: inner\n---\n",
    );
    // Creates an empty Git marker directory only in the fixture's temporary project.
    #[allow(clippy::disallowed_methods)]
    std::fs::create_dir_all(cwd.join(".git")).unwrap();
    for (head, model, trust) in [(false, "outer", Some(true)), (true, "user", None)] {
        if head {
            f.home("repo/sub/.git/HEAD", "ref: refs/heads/topic\n");
        }
        let s = scan(&f.roots);
        let setup = &s
            .report()
            .tools
            .iter()
            .find(|tool| tool.id == ToolId::Codex)
            .unwrap()
            .setups[0];
        let project = setup.projects.iter().find(|project| project.used).unwrap();
        assert_eq!(project.trust, trust);
        let settings = &project.settings.as_ref().unwrap().merged;
        assert_eq!(
            settings
                .iter()
                .find(|key| key.key == "model")
                .unwrap()
                .value
                .as_ref()
                .unwrap()
                .text,
            model
        );
        let instructions = project
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexInstructions)
            .unwrap();
        let loaded: Vec<_> = instructions
            .items
            .iter()
            .filter(|item| {
                item.source == Source::Project
                    && matches!(&item.detail, Detail::Memory(memory) if memory.off.is_none())
            })
            .map(|item| {
                s.report()
                    .files
                    .iter()
                    .find(|file| file.id == item.file)
                    .unwrap()
                    .path
                    .as_str()
            })
            .collect();
        assert_eq!(loaded, ["~/repo/sub/AGENTS.md"]);
        let skills = project
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexSkills)
            .unwrap();
        assert_eq!(
            skills
                .items
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>(),
            ["inner"]
        );
        assert!(change_matters(&s.watch_paths(), &cwd.join(".git/HEAD")));
    }
}
