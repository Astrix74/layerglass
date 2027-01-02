//! Instruction concatenation, size limits, and upward searches.
use super::*;

/// Instruction files in concatenation order.
fn instructions(c: &Reported) -> Vec<(&str, &str, &str)> {
    c.listed("Instructions")
        .into_iter()
        .map(|(path, name)| {
            let fact = fact(c, path, name);
            (path, fact.state.key(), fact.reason.key())
        })
        .collect()
}

#[test]
fn only_the_nearest_project_file_follows_the_global_one() {
    let f = Fixture::new();
    f.home(".zcode/AGENTS.md", "global");
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    f.home("repo/AGENTS.md", "repository");
    f.home("repo/app/AGENTS.md", "application");
    f.home("repo/app/CLAUDE.md", "not read");
    f.home("repo/app/web/.keep", "");
    f.home("AGENTS.md", "outside the repository");
    let global = ("~/.zcode/AGENTS.md", "Selected", "Declared here");
    let c = project_at(&f, "repo/app/web");
    assert_eq!(
        instructions(&c),
        [
            global,
            ("~/repo/app/AGENTS.md", "Selected", "Declared here")
        ]
    );
    // Treat a broken symbolic link as a missing file and continue searching upward.
    f.link(&f.path("missing"), "repo/app/web/AGENTS.md");
    let c = project_at(&f, "repo/app/web");
    assert_eq!(
        instructions(&c)[..2],
        [
            global,
            ("~/repo/app/AGENTS.md", "Selected", "Declared here")
        ]
    );
}

#[test]
fn the_search_stops_at_the_repository_or_continues_without_one() {
    let f = Fixture::new();
    f.home("AGENTS.md", "outside");
    f.home("repo/app/.keep", "");
    // Without a repository, keep searching upward for instructions.
    let c = project_at(&f, "repo/app");
    assert_eq!(
        instructions(&c),
        [("~/AGENTS.md", "Selected", "Declared here")]
    );
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    assert!(instructions(&project_at(&f, "repo/app")).is_empty());
}

#[test]
fn long_instructions_are_truncated_instead_of_ignored() {
    let f = Fixture::new();
    f.home(".zcode/AGENTS.md", &"x".repeat(102_400));
    f.home("repo/AGENTS.md", &"x".repeat(102_401));
    assert_eq!(
        instructions(&project(&f)),
        [
            ("~/.zcode/AGENTS.md", "Selected", "Declared here"),
            ("~/repo/AGENTS.md", "Selected", "Truncated"),
        ]
    );
}

#[test]
fn a_parent_configuration_makes_the_folder_a_project() {
    for marker in ["repo/zcode.json", "repo/.zcode/config.json"] {
        let f = Fixture::new();
        f.home("repo/.git/HEAD", "ref: refs/heads/main");
        f.home("repo/app/.keep", "");
        f.home(marker, r#"{"skills":{}}"#);
        let c = project_at(&f, "repo/app");
        assert!(
            c.files
                .iter()
                .any(|file| file.path == format!("~/{marker}")),
            "{marker}"
        );
    }
    // Without a repository, skip parent directories when looking for configuration files.
    let f = Fixture::new();
    f.home("repo/app/.keep", "");
    f.home("repo/zcode.json", "{}");
    assert!(project_at(&f, "repo/app").files.is_empty());
}
