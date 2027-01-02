//! Tests instruction concatenation order and handling of empty files and system prompts.
use super::*;

/// Instructions that take effect, in concatenation order.
fn used(c: &Reported) -> Vec<&str> {
    c.listed("Instructions")
        .into_iter()
        .filter(|(path, name)| fact(c, path, name).state == State::Selected)
        .map(|(path, _)| path)
        .collect()
}

#[test]
fn instructions_join_from_personal_to_the_working_folder() {
    let f = Fixture::new();
    f.home("AGENTS.md", "outside");
    f.home("repo/.git/HEAD", "ref: refs/heads/main");
    for path in [
        ".kimi-code/AGENTS.md",
        ".agents/AGENTS.md",
        "repo/AGENTS.md",
        "repo/.kimi-code/AGENTS.md",
        "repo/app/AGENTS.md",
        "repo/app/.kimi-code/AGENTS.md",
    ] {
        f.home(path, "rules");
    }
    let c = project_at(&f, "repo/app");
    assert_eq!(
        used(&c),
        [
            "~/.kimi-code/AGENTS.md",
            "~/.agents/AGENTS.md",
            "~/repo/.kimi-code/AGENTS.md",
            "~/repo/AGENTS.md",
            "~/repo/app/.kimi-code/AGENTS.md",
            "~/repo/app/AGENTS.md",
        ]
    );
}

#[test]
fn an_empty_or_broken_instruction_file_is_skipped() {
    let f = Fixture::new();
    f.home(".kimi-code/AGENTS.md", " \n\n");
    f.link(&f.path("missing"), "repo/AGENTS.md");
    let c = project(&f);
    assert_eq!(
        result(&c, "~/.kimi-code/AGENTS.md", "AGENTS.md"),
        ("Disabled", "Empty", None)
    );
    assert!(used(&c).is_empty());
}

#[test]
fn a_system_prompt_replaces_the_default_only_when_it_has_text() {
    let f = Fixture::new();
    f.home(".kimi-code/SYSTEM.md", "prompt");
    assert_eq!(
        result(&personal(&f), "~/.kimi-code/SYSTEM.md", "SYSTEM.md"),
        HERE
    );
    f.home(".kimi-code/SYSTEM.md", "\n");
    assert_eq!(
        result(&personal(&f), "~/.kimi-code/SYSTEM.md", "SYSTEM.md"),
        ("Disabled", "Empty", None)
    );
}
