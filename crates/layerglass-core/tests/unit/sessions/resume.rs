use super::*;

fn place(home: &str, default: bool) -> Place {
    Place {
        home: home.into(),
        default,
        redirected: false,
        terminal: true,
    }
}

fn claude(id: &str) -> Resume<'_> {
    Resume {
        command: "claude --resume",
        id,
        home: Some("CLAUDE_CONFIG_DIR"),
    }
}

#[test]
fn the_command_enters_the_folder_and_names_a_custom_home() {
    let folder = Some(Path::new("/work/shop"));
    assert_eq!(
        claude("5f1c").line(&place("/u/.claude", true), folder),
        Some("cd /work/shop && claude --resume 5f1c".into())
    );
    assert_eq!(
        claude("5f1c").line(&place("/u/My Profiles/home", false), folder),
        Some(
            "cd /work/shop && CLAUDE_CONFIG_DIR='/u/My Profiles/home' claude --resume 5f1c".into()
        )
    );
}

#[test]
fn the_default_home_is_used_even_when_the_shell_points_elsewhere() {
    let mut home = place("/u/.claude", true);
    home.redirected = true;
    assert_eq!(
        claude("5f1c").line(&home, None),
        Some("env -u CLAUDE_CONFIG_DIR claude --resume 5f1c".into())
    );
    let without = Resume {
        home: None,
        ..claude("5f1c")
    };
    assert_eq!(
        without.line(&home, None),
        Some("claude --resume 5f1c".into())
    );
}

#[test]
fn names_from_the_record_stay_a_single_word() {
    let home = place("/u/.claude", true);
    assert_eq!(
        claude("a; rm b").line(&home, Some(Path::new("/w/it's $(x)"))),
        Some(r"cd '/w/it'\''s $(x)' && claude --resume 'a; rm b'".into())
    );
    for id in ["", "--yolo", "a\nb", "a\u{1b}[2J"] {
        assert_eq!(claude(id).line(&home, None), None, "{id:?}");
    }
}

#[test]
fn no_command_is_offered_when_it_could_not_work() {
    let mut home = place("/u/.claude", true);
    home.terminal = false;
    assert_eq!(claude("5f1c").line(&home, None), None);
    let without = Resume {
        home: None,
        ..claude("5f1c")
    };
    assert_eq!(without.line(&place("/u/other", false), None), None);
}
