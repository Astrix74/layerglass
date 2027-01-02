//! Tests where Kimi looks for skills and agents, their formats and switches, and how it handles
//! duplicate names.
use super::*;

/// Front matter for a skill that declares subskills.
fn bundle(name: &str) -> String {
    format!("---\nname: {name}\ndescription: example\nhas-sub-skill: true\n---\nbody")
}

/// Another file takes precedence.
fn under(path: &str) -> (&str, &str, Option<&str>) {
    ("Overridden", "Higher priority", Some(path))
}

#[test]
fn skills_prefer_project_then_personal_then_extra() {
    let f = Fixture::new();
    f.home(".kimi-code/config.toml", "extra_skill_dirs = [\"team\"]\n");
    for dir in [
        ".kimi-code/skills",
        ".agents/skills",
        "repo/.kimi-code/skills",
        "repo/.agents/skills",
        "repo/team",
    ] {
        // Names are case-insensitive.
        let name = if dir.contains("team") { "Lint" } else { "lint" };
        f.home(&format!("{dir}/lint/SKILL.md"), &named(name));
    }
    let c = project(&f);
    let top = "~/repo/.kimi-code/skills/lint/SKILL.md";
    assert_eq!(result(&c, top, "lint").0, "Selected");
    let shared = "~/repo/.agents/skills/lint/SKILL.md";
    assert_eq!(result(&c, shared, "lint"), under(top));
    let own = "~/.kimi-code/skills/lint/SKILL.md";
    assert_eq!(result(&c, own, "lint"), under(top));
    assert_eq!(
        result(&c, "~/.agents/skills/lint/SKILL.md", "lint"),
        under(own)
    );
    assert_eq!(result(&c, "~/repo/team/lint/SKILL.md", "Lint"), under(top));
}

#[test]
fn agents_prefer_project_then_extra_then_personal() {
    let f = Fixture::new();
    f.home(".kimi-code/config.toml", "extra_agent_dirs = [\"team\"]\n");
    f.home(".kimi-code/agents/review.md", &named("review"));
    f.home("repo/team/review.md", &named("review"));
    let c = project(&f);
    let extra = "~/repo/team/review.md";
    assert_eq!(
        result(&c, extra, "review"),
        (
            "Selected",
            "Higher priority",
            Some("~/.kimi-code/agents/review.md")
        )
    );
    assert_eq!(
        result(&c, "~/.kimi-code/agents/review.md", "review"),
        under(extra)
    );

    f.home("repo/.agents/agents/review.md", &named("review"));
    let c = project(&f);
    let own = "~/repo/.agents/agents/review.md";
    assert_eq!(result(&c, own, "review").0, "Selected");
    assert_eq!(result(&c, extra, "review"), under(own));
}

#[test]
fn a_repository_root_provides_extensions_for_its_subfolders() {
    let f = Fixture::new();
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    f.home("repo/.kimi-code/skills/root/SKILL.md", &named("root"));
    f.home("repo/app/.kimi-code/skills/near/SKILL.md", &named("near"));
    let c = project_at(&f, "repo/app");
    assert_eq!(
        result(&c, "~/repo/.kimi-code/skills/root/SKILL.md", "root"),
        HERE
    );
    assert!(!registered(
        &c,
        "~/repo/app/.kimi-code/skills/near/SKILL.md"
    ));
}

#[test]
fn single_files_count_only_at_the_top_and_yield_to_a_folder_of_the_same_name() {
    let f = Fixture::new();
    let dir = ".kimi-code/skills";
    // A standalone file can omit front matter. Its filename supplies the name and its first line of
    // text supplies the description.
    f.home(&format!("{dir}/plain.md"), "\nFirst line\nsecond");
    f.home(&format!("{dir}/lint.md"), &named("lint"));
    f.home(&format!("{dir}/lint/SKILL.md"), &named("other"));
    f.home(&format!("{dir}/SKILL.md"), &named("ignored"));
    f.home(&format!("{dir}/group/notes.md"), &named("notes"));
    f.home(&format!("{dir}/group/deep/SKILL.md"), &named("deep"));
    let c = personal(&f);
    let plain = fact(&c, "~/.kimi-code/skills/plain.md", "plain");
    assert_eq!(plain.state, State::Selected);
    let skills = c.listed("Skills");
    assert!(skills.contains(&("~/.kimi-code/skills/group/deep/SKILL.md", "deep")));
    assert_eq!(skills.len(), 4, "{skills:?}");
    assert_eq!(
        result(&c, "~/.kimi-code/skills/lint.md", "lint"),
        under("~/.kimi-code/skills/lint/SKILL.md")
    );
}

#[test]
fn folders_inside_a_skill_are_skipped_unless_it_allows_sub_skills() {
    let f = Fixture::new();
    let dir = ".kimi-code/skills";
    f.home(&format!("{dir}/closed/SKILL.md"), &named("closed"));
    f.home(&format!("{dir}/closed/inner/SKILL.md"), &named("inner"));
    f.home(&format!("{dir}/kit/SKILL.md"), &bundle("kit"));
    f.home(&format!("{dir}/kit/tools/fmt/SKILL.md"), &named("fmt"));
    f.home(&format!("{dir}/kit/full/SKILL.md"), &named("kit.full"));
    // A directory whose name starts with a dot can itself be a skill, but its subdirectories aren't
    // searched.
    f.home(&format!("{dir}/.hidden/SKILL.md"), &bundle("hidden"));
    f.home(&format!("{dir}/.hidden/inner/SKILL.md"), &named("inner"));
    let c = personal(&f);
    let mut names: Vec<_> = c
        .listed("Skills")
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["closed", "hidden", "kit", "kit.fmt", "kit.full"]);
    let child = fact(&c, "~/.kimi-code/skills/kit/tools/fmt/SKILL.md", "kit.fmt");
    let way = child.invocation.as_ref().unwrap();
    assert_eq!(way.command.as_deref(), Some("/kit.fmt"));
    assert_eq!(way.automatic, Some(false));
}

#[test]
fn invalid_skills_are_marked_and_do_not_hide_others() {
    let f = Fixture::new();
    for (dir, text) in [
        ("none", "no front matter"),
        ("open", "---\nname: open\ndescription: x\n"),
        ("bare", "---\nname: bare\n---\nbody"),
        (
            "kind",
            "---\nname: kind\ndescription: x\ntype: tool\n---\nbody",
        ),
        ("twice", "---\nname: a\nname: b\ndescription: x\n---\nbody"),
        ("yaml", "---\nname: [\n---\nbody"),
    ] {
        f.home(&format!(".kimi-code/skills/{dir}/SKILL.md"), text);
    }
    f.home(".agents/skills/bare/SKILL.md", &named("bare"));
    f.home(
        ".agents/skills/flow/SKILL.md",
        "---\nname: flow\ndescription: x\ntype: flow\n---\n",
    );
    let c = personal(&f);
    for dir in ["none", "open", "bare", "kind", "twice", "yaml"] {
        let path = format!("~/.kimi-code/skills/{dir}/SKILL.md");
        assert_eq!(result(&c, &path, dir), WRONG, "{dir}");
    }
    assert_eq!(
        line(&c, "~/.kimi-code/skills/kind/SKILL.md", "kind"),
        Some(4)
    );
    assert_eq!(result(&c, "~/.agents/skills/bare/SKILL.md", "bare"), HERE);
    assert_eq!(result(&c, "~/.agents/skills/flow/SKILL.md", "flow"), HERE);
}

#[test]
fn a_switched_off_skill_gives_way_to_a_lower_source() {
    let f = Fixture::new();
    let own = f.home("repo/.kimi-code/skills/lint/SKILL.md", &named("lint"));
    f.home(".kimi-code/skills/lint/SKILL.md", &named("lint"));
    f.home(
        ".kimi-code/config.toml",
        &format!("[[skills.config]]\npath = {own:?}\nenabled = false\n"),
    );
    let c = project(&f);
    let path = "~/repo/.kimi-code/skills/lint/SKILL.md";
    assert_eq!(
        result(&c, path, "lint"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
    assert_eq!(
        result(&c, "~/.kimi-code/skills/lint/SKILL.md", "lint"),
        HERE
    );

    // A switch that selects by name applies across all layers. The last entry takes precedence.
    f.home(
        ".kimi-code/config.toml",
        &format!(
            "[[skills.config]]\nname = \"LINT\"\nenabled = false\n\
             [[skills.config]]\npath = {own:?}\nenabled = true\n"
        ),
    );
    let c = project(&f);
    assert_eq!(result(&c, path, "lint").0, "Selected");
    assert_eq!(
        result(&c, "~/.kimi-code/skills/lint/SKILL.md", "lint"),
        ("Disabled", "Switched off", Some(CONFIG))
    );

    // `~` doesn't expand, so the path matches no skills.
    f.home(
        ".kimi-code/config.toml",
        "[[skills.config]]\npath = \"~/repo/.kimi-code/skills/lint/SKILL.md\"\nenabled = false\n",
    );
    assert_eq!(result(&project(&f), path, "lint").0, "Selected");
}

#[test]
fn built_in_agents_are_replaced_only_when_the_file_says_so() {
    let f = Fixture::new();
    let replacing = "---\nname: explore\ndescription: x\noverride: true\n---\nbody";
    f.home("repo/.kimi-code/agents/explore.md", &named("explore"));
    f.home(".kimi-code/agents/explore.md", replacing);
    let c = project(&f);
    assert_eq!(
        result(&c, "~/repo/.kimi-code/agents/explore.md", "explore"),
        ("Overridden", "Built-in first", None)
    );
    // If the higher layer's copy is unusable, try the next layer.
    assert_eq!(
        result(&c, "~/.kimi-code/agents/explore.md", "explore"),
        HERE
    );
}

#[test]
fn agent_files_are_read_in_subfolders_and_checked() {
    let f = Fixture::new();
    let dir = ".kimi-code/agents";
    f.home(
        &format!("{dir}/team/review.md"),
        "---\ndescription: x\n---\nbody",
    );
    for (name, text) in [
        ("Upper", "---\nname: Upper\ndescription: x\n---\nbody"),
        ("empty", "---\nname: empty\ndescription: x\n---\n"),
        (
            "list",
            "---\nname: list\ndescription: x\ntools: [1]\n---\nbody",
        ),
        (
            "switch",
            "---\nname: switch\ndescription: x\noverride: yes\n---\nbody",
        ),
        ("bare", "body only"),
    ] {
        f.home(&format!("{dir}/{name}.md"), text);
    }
    let c = personal(&f);
    assert_eq!(
        result(&c, "~/.kimi-code/agents/team/review.md", "review"),
        HERE
    );
    for name in ["Upper", "empty", "list", "switch", "bare"] {
        let path = format!("~/.kimi-code/agents/{name}.md");
        assert_eq!(result(&c, &path, name), WRONG, "{name}");
    }
}

#[test]
fn extra_folders_follow_the_repository_root_and_explain_what_was_not_read() {
    let f = Fixture::new();
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    f.home("repo/app/README.md", "");
    f.home("repo/team/one/SKILL.md", &named("one"));
    f.home("shared/two/SKILL.md", &named("two"));
    f.home(
        ".kimi-code/config.toml",
        "extra_skill_dirs = [\n  \"team\",\n  \"~/shared\",\n  \"/opt/skills\",\n  \"absent\",\n]\n",
    );
    let c = project_at(&f, "repo/app");
    // Skills in extra directories point back to the configuration that declares them.
    let listed = ("Selected", "Declared here", Some(CONFIG));
    assert_eq!(result(&c, "~/repo/team/one/SKILL.md", "one"), listed);
    assert_eq!(result(&c, "~/shared/two/SKILL.md", "two"), listed);
    let rows: Vec<_> = c
        .items
        .iter()
        .filter(|item| item.file == c.files.iter().find(|file| file.path == CONFIG).unwrap().id)
        .map(|item| {
            let fact = declaration(item);
            let line = item.lines.as_ref().unwrap().from;
            (line, fact.state.key(), fact.reason.key())
        })
        .collect();
    assert_eq!(
        rows,
        [
            (2, "Selected", "Declared here"),
            (3, "Selected", "Declared here"),
            (4, "Unconfirmed", "Outside scope"),
            (5, "Unconfirmed", "Incomplete source"),
        ]
    );
    // The personal page has no repository to resolve relative paths against.
    let c = personal(&f);
    let first = c.items.iter().find(|item| item.name == "team");
    assert_eq!(
        declaration(first.unwrap()).reason,
        Reason::EntryPointRequired
    );
}

#[test]
fn an_unreadable_higher_source_leaves_the_result_open() {
    let f = Fixture::new();
    f.home(".kimi-code/skills/lint/SKILL.md", &named("lint"));
    f.home(".kimi-code/skills/other/SKILL.md", &named("other"));
    let outside = f.home("elsewhere/SKILL.md", &named("lint"));
    f.link(outside.parent().unwrap(), "repo/.kimi-code/skills/lint");
    let c = project(&f);
    let mine = result(&c, "~/.kimi-code/skills/lint/SKILL.md", "lint");
    assert_eq!((mine.0, mine.1), ("Unconfirmed", "Incomplete source"));
    assert_eq!(
        result(&c, "~/.kimi-code/skills/other/SKILL.md", "other"),
        HERE
    );
}

#[test]
fn a_home_folder_that_is_a_repository_is_read_once() {
    let f = Fixture::new();
    f.home(".git/HEAD", "ref: refs/heads/main");
    f.home(".kimi-code/skills/lint/SKILL.md", &named("lint"));
    f.home(".kimi-code/AGENTS.md", "rules");
    f.home("repo/README.md", "");
    let c = project(&f);
    let skill = "~/.kimi-code/skills/lint/SKILL.md";
    assert_eq!(c.files.iter().filter(|file| file.path == skill).count(), 1);
    assert_eq!(result(&c, skill, "lint"), HERE);
    assert_eq!(c.listed("Instructions").len(), 1);
}

#[test]
fn linked_entries_share_the_result_of_the_file_they_point_to() {
    let f = Fixture::new();
    let target = f.home(".agents/skills/demo/SKILL.md", &named("demo"));
    f.link(target.parent().unwrap(), ".kimi-code/skills/demo");
    let c = personal(&f);
    assert_eq!(
        result(&c, "~/.agents/skills/demo/SKILL.md", "demo").0,
        "Selected"
    );
    assert_eq!(
        result(&c, "~/.kimi-code/skills/demo/SKILL.md", "demo").0,
        "Selected"
    );
}

#[test]
fn additional_workspace_uses_project_skill_roots_only() {
    let f = Fixture::new();
    f.home(
        "repo/.kimi-code/local.toml",
        "workspace.additional_dir=['../other/sub','../other']\n",
    );
    f.home("other/.git/HEAD", "ref: refs/heads/example");
    f.home("other/sub/file", "text");
    for path in [
        ".kimi-code/skills/one.md",
        ".agents/skills/two.md",
        "skills/three.md",
        ".agents/agents/four.md",
        "sub/.kimi-code/skills/five.md",
    ] {
        f.home(
            &format!("other/{path}"),
            &named(path.split('/').next_back().unwrap().trim_end_matches(".md")),
        );
    }
    let c = project(&f);
    for (path, name) in [
        (".kimi-code/skills/one.md", "one"),
        (".agents/skills/two.md", "two"),
    ] {
        let source = format!("~/other/{path}");
        assert_eq!(
            result(&c, &source, name),
            (
                "Selected",
                "Declared here",
                Some("~/repo/.kimi-code/local.toml")
            )
        );
        assert_eq!(
            c.listed("Skills")
                .iter()
                .filter(|(_, n)| *n == name)
                .count(),
            1
        );
    }
    for name in ["three", "four", "five"] {
        assert!(!c.items.iter().any(|item| item.name == name));
    }
    f.home(
        "repo/.kimi-code/local.toml",
        "workspace.additional_dir=['/outside/example']\n",
    );
    assert_eq!(
        result(
            &project(&f),
            "~/repo/.kimi-code/local.toml",
            "workspace.additional_dir"
        )
        .0,
        "Unconfirmed"
    );
}

#[test]
fn flat_dot_skills_do_not_enable_hidden_trees_or_hidden_agents() {
    let f = Fixture::new();
    f.home(".kimi-code/skills/.release.md", "body");
    f.home(".kimi-code/skills/sub/.nested.md", "body");
    f.home(".kimi-code/skills/.hidden/inner/SKILL.md", &named("inner"));
    f.home(".kimi-code/agents/.secret.md", &named("secret"));
    let c = personal(&f);
    assert_eq!(
        result(&c, "~/.kimi-code/skills/.release.md", ".release"),
        HERE
    );
    assert_eq!(c.listed("Skills").len(), 1);
    assert!(c.listed("Agents").is_empty());
}

#[test]
fn registry_skills_follow_the_main_root_and_legacy_directories() {
    for kind in ["implicit", "managed"] {
        let f = Fixture::new();
        f.home("repo/.kimi-code/local.toml","workspace.additional_dir=['../legacy','../shared/sub']\npermission.rules=[{decision='allow',pattern='Read'}]");
        f.home("shared/.git/HEAD", "ref: refs/heads/main");
        f.home("shared/sub/file", "");
        f.home("shared/.kimi-code/skills/registry.md", &named("registry"));
        f.home("shared/.agents/skills/other.md", &named("other"));
        f.home("shared/.kimi-code/agents/ignored.md", &named("ignored"));
        f.home("shared/AGENTS.md", "not included");
        f.home("legacy/.kimi-code/skills/old.md", &named("old"));
        for dir in ["repo", "legacy", "shared", "last"] {
            f.home(
                &format!("{dir}/.kimi-code/skills/common.md"),
                &named("common"),
            );
            if dir != "repo" {
                f.home(
                    &format!("{dir}/.kimi-code/skills/order.md"),
                    &named("order"),
                );
            }
        }
        f.home(".kimi-code/projects.json",&serde_json::json!({"schema_version":1,"projects":{"one":{
            "name":"demo","kind":kind,"root":f.path("repo"),"additional_dirs":[f.path("shared/sub"),f.path("shared"),f.path("last")],
            "created_at":"2025-01-01T00:00:00Z","last_opened_at":"2025-01-01T00:00:00Z"
        }},"deleted_project_ids":[]}).to_string());
        trust(&f, "repo");
        for c in [personal(&f), project(&f)] {
            let implicit = kind == "implicit";
            assert_eq!(c.items.iter().any(|i| i.name == "old"), implicit);
            assert_eq!(
                result(
                    &c,
                    "~/repo/.kimi-code/local.toml",
                    "workspace.additional_dir"
                )
                .0,
                if implicit { "Selected" } else { "Disabled" }
            );
            assert_eq!(
                result(&c, "~/repo/.kimi-code/local.toml", "permission.rules").0,
                "Selected"
            );
            for name in ["registry", "other"] {
                assert_eq!(
                    c.items.iter().filter(|i| i.name == name).count(),
                    1,
                    "{kind} {name}"
                );
            }
            assert!(
                !c.files
                    .iter()
                    .any(|file| file.path.ends_with("projects.json")
                        || file.path.ends_with("shared/AGENTS.md")
                        || file.path.ends_with("ignored.md"))
            );
            assert_eq!(
                result(&c, "~/repo/.kimi-code/skills/common.md", "common").0,
                "Selected"
            );
            let first = if implicit { "legacy" } else { "shared" };
            assert_eq!(
                result(
                    &c,
                    &format!("~/{first}/.kimi-code/skills/order.md"),
                    "order"
                )
                .0,
                "Selected"
            );
            assert_eq!(
                result(&c, "~/last/.kimi-code/skills/order.md", "order").0,
                "Overridden"
            );
        }
    }
}

#[test]
fn a_registry_only_workspace_loads_skills_without_local_toml() {
    let f = Fixture::new();
    f.home("repo/file", "");
    f.home("shared/.kimi-code/skills/demo.md", &named("demo"));
    f.home(
        ".kimi-code/projects.json",
        &serde_json::json!({"schema_version":1,"projects":{"one":{
        "name":"demo","kind":"implicit","root":f.path("repo"),"additional_dirs":[f.path("shared")],
        "created_at":"2025-01-01T00:00:00Z","last_opened_at":"2025-01-01T00:00:00Z"
    }},"deleted_project_ids":[]})
        .to_string(),
    );
    let c = personal(&f);
    assert_eq!(
        result(&c, "~/shared/.kimi-code/skills/demo.md", "demo").0,
        "Selected"
    );
}

#[test]
fn disabled_workspace_skill_falls_back_only_across_workspaces() {
    let f = Fixture::new();
    f.home(
        "repo/.kimi-code/local.toml",
        "workspace.additional_dir=['../other','../last']\n",
    );
    let p = f.home("repo/.kimi-code/skills/run.md", "main");
    f.home("repo/.agents/skills/run.md", "same");
    let q = f.home("other/.kimi-code/skills/run.md", "second");
    f.home("last/.agents/skills/run.md", "last");
    f.home(".kimi-code/config.toml",&format!("[[skills.config]]\npath='{}'\nenabled=false\n[[skills.config]]\npath='{}'\nenabled=false\n",p.display(),q.display()));
    let c = project(&f);
    for dir in ["repo", "other"] {
        assert_eq!(
            fact(&c, &format!("~/{dir}/.kimi-code/skills/run.md"), "run").state,
            State::Disabled
        );
    }
    assert_eq!(
        fact(&c, "~/repo/.agents/skills/run.md", "run").state,
        State::Overridden
    );
    assert_eq!(
        fact(&c, "~/last/.agents/skills/run.md", "run").state,
        State::Selected
    );
}

#[test]
fn relative_skill_folders_expand_at_every_workspace_root() {
    let f = Fixture::new();
    f.home(
        "repo/.kimi-code/local.toml",
        "workspace.additional_dir=['../other/sub']\n",
    );
    f.home("other/.git/HEAD", "ref: refs/heads/main");
    f.home("other/sub/readme", "ok");
    f.home("repo/kits/one.md", "one");
    f.home("other/kits/two.md", "two");
    f.home(".kimi-code/config.toml", "extra_skill_dirs=['kits']\n");
    let c = project(&f);
    assert_eq!(fact(&c, "~/repo/kits/one.md", "one").state, State::Selected);
    assert_eq!(
        fact(&c, "~/other/kits/two.md", "two").state,
        State::Selected
    );
}
