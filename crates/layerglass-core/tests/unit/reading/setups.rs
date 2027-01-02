use super::*;

fn roots() -> Roots {
    Roots {
        home: PathBuf::from("/Users/you"),
        user_name: None,
        system: PathBuf::from("/"),
        added: Vec::new(),
    }
}

#[test]
fn a_value_is_a_folder_when_all_of_it_is_known() {
    let r = roots();
    for written in [
        "~/x",
        "\"$HOME/x\"",
        "${HOME}/x",
        "\"${HOME}/x\"",
        "/Users/you/x",
    ] {
        assert_eq!(
            folder_of(written, &r),
            Some(PathBuf::from("/Users/you/x")),
            "{written}"
        );
    }
    // Keep values as written in the configuration without shell expansion.
    for written in [
        "$OTHER/x",
        "relative/x",
        "$HOMEBREW_PREFIX/x",
        "\"~/x\"",
        "'~/x'",
        "'$HOME/x'",
    ] {
        assert_eq!(folder_of(written, &r), None, "{written}");
    }
    assert_eq!(
        folder_of("'/a/$b'", &r),
        Some(PathBuf::from("/a/$b")),
        "single quotes keep a dollar sign"
    );
}

#[test]
fn a_comment_ends_where_a_shell_would_end_it() {
    assert_eq!(without_comment("# all of it"), "");
    assert_eq!(without_comment("export A=1 # B=2"), "export A=1 ");
    assert_eq!(without_comment("A=x#y B=2"), "A=x#y B=2");
    assert_eq!(without_comment("A='x # y' B=2"), "A='x # y' B=2");
    assert_eq!(without_comment("  # indented"), "  ");
}
