use super::*;

fn roots() -> Roots {
    Roots {
        home: PathBuf::from("/Users/you"),
        user_name: None,
        system: PathBuf::from("/"),
        added: Vec::new(),
    }
}

fn words_with<T>(command: &str, read: impl Fn(&Word) -> T) -> Vec<T> {
    let roots = roots();
    let places = Places {
        source: None,
        roots: &roots,
        relative_to: None,
        variables: vec![
            ("HOME", Some(roots.home.clone())),
            ("CLAUDE_PLUGIN_ROOT", Some("/plugin".into())),
            ("CLAUDE_PLUGIN_DATA", Some("/data".into())),
        ],
    };
    shell_words(command, &places).iter().map(read).collect()
}

fn words(command: &str) -> Vec<String> {
    words_with(command, |w| w.text.clone())
}

#[test]
fn splits_a_command_as_a_shell_does() {
    assert_eq!(
        words(r#"python3 "my script.py" --x='a b' ../y\ z"#),
        ["python3", "my script.py", "--x=a b", "../y z"]
    );
    assert_eq!(words("a | b && c; d"), ["a", "b", "c", "d"]);
    assert_eq!(words("cmd > /tmp/out 2>/dev/null"), ["cmd", "2"]);
    assert_eq!(words("# a comment\ncmd # more\nnext"), ["cmd", "next"]);
}

#[test]
fn knows_which_word_a_shell_would_run() {
    let running = |command: &str| {
        words_with(command, |w| (w.text.clone(), w.runs))
            .into_iter()
            .filter(|(_, runs)| *runs)
            .map(|(text, _)| text)
            .collect::<Vec<_>>()
    };
    assert_eq!(running("/a/x --flag /b/y"), ["/a/x"]);
    assert_eq!(running("a | /b/c arg; d"), ["a", "/b/c", "d"]);
    assert_eq!(running("FOO=1 BAR=2 /a/x /b/y"), ["FOO=1", "BAR=2", "/a/x"]);
    assert_eq!(
        running("if /a/x; then /b/y /c/z; fi"),
        ["if", "/a/x", "then", "/b/y", "fi"]
    );
}

#[test]
fn fills_in_what_it_knows_and_drops_words_it_cant_know() {
    assert_eq!(
        words("$HOME/a ${HOME}/b \"${HOME-}/c\" ${HOME:-x}/d"),
        [
            "/Users/you/a",
            "/Users/you/b",
            "/Users/you/c",
            "/Users/you/d"
        ]
    );
    assert_eq!(
        words(r#"node "${CLAUDE_PLUGIN_ROOT}/x.mjs" $CLAUDE_PLUGIN_DATA/y"#),
        ["node", "/plugin/x.mjs", "/data/y"]
    );
    assert_eq!(words("$OTHER/a ok ${OTHER}/b"), ["ok"]);
    assert_eq!(words("'$HOME/a'"), ["$HOME/a"]);
    // The result of command substitution can't be treated as a known file path.
    assert_eq!(words("$(dirname /a/b)/c next"), ["dirname", "/a/b", "next"]);
}

#[test]
fn with_no_shell_only_what_the_docs_say_is_filled_in() {
    let roots = roots();
    let places = Places {
        source: None,
        roots: &roots,
        relative_to: None,
        variables: vec![
            ("HOME", Some(roots.home.clone())),
            ("CLAUDE_PLUGIN_ROOT", Some("/plugin".into())),
            ("CLAUDE_PLUGIN_DATA", Some("/data".into())),
        ],
    };
    let hook = |w: &str| {
        exact_word(
            w,
            &places,
            NoShell::Placeholders(&["CLAUDE_PROJECT_DIR", "CLAUDE_PLUGIN_ROOT"]),
        )
    };
    assert_eq!(
        hook("${CLAUDE_PLUGIN_ROOT}/a").as_deref(),
        Some("/plugin/a")
    );
    assert_eq!(hook("$HOME/a").as_deref(), Some("$HOME/a"));
    assert_eq!(hook("${HOME}/a").as_deref(), Some("${HOME}/a"));
    assert_eq!(hook("${CLAUDE_PROJECT_DIR}/a"), None);
    let mcp = |w: &str| exact_word(w, &places, NoShell::Variables);
    assert_eq!(mcp("${HOME}/a").as_deref(), Some("/Users/you/a"));
    assert_eq!(mcp("${HOME:-/x}/a").as_deref(), Some("/Users/you/a"));
    assert_eq!(mcp("$HOME/a").as_deref(), Some("$HOME/a"));
    assert_eq!(mcp("${OTHER}/a"), None);
}

#[test]
fn only_absolute_and_home_paths_are_paths_here() {
    let r = roots();
    let r = Places {
        source: None,
        roots: &r,
        relative_to: None,
        variables: vec![],
    };
    assert_eq!(path_in("/a/b", &r, true), Some(PathBuf::from("/a/b")));
    assert_eq!(
        path_in("~/a/../b", &r, true),
        Some(PathBuf::from("/Users/you/b"))
    );
    assert_eq!(path_in("~/a", &r, false), None);
    assert_eq!(value_of("--config=/a/b"), "/a/b");
    assert_eq!(value_of("FOO=/a/b"), "/a/b");
    assert_eq!(value_of("/a=b/c"), "/a=b/c");
    assert_eq!(path_in("./a", &r, true), None);
    assert_eq!(path_in("a/b", &r, true), None);
    assert_eq!(path_in("https://x.dev/a", &r, true), None);
    assert_eq!(path_in("~", &r, true), None);
    // Resolve relative paths in project declarations against the project directory.
    let in_project = Places {
        relative_to: Some(PathBuf::from("/p")),
        ..r
    };
    assert_eq!(
        path_in("./tools/a.sh", &in_project, true),
        Some(PathBuf::from("/p/tools/a.sh"))
    );
    assert_eq!(path_in("npx", &in_project, true), None);
    assert_eq!(path_in("https://x.dev/a", &in_project, true), None);
}

#[test]
fn a_word_that_only_looks_like_a_path_doesnt_count_as_missing() {
    let means = |value: &str, runs: bool| means_a_file(Path::new(value), value, runs);
    assert!(means("/a/script.sh", false));
    assert!(means("/a/tool", true));
    assert!(means("/My Tools/run hook.sh", false));
    assert!(means("/My Tools/run hook", true));
    assert!(!means("/My Tools/", true));
    assert!(!means("/My Tools/*.sh", false));
    assert!(!means("/My Tools/a\nb.sh", false));
    assert!(!means("/tmp/out", false));
    assert!(!means("/api/", false));
    assert!(!means("/a:/b", true));
    assert!(!means("/foo bar/ {print}", false));
}

#[test]
fn the_caller_chooses_variable_names_and_placeholders() {
    let roots = roots();
    let places = Places {
        source: None,
        roots: &roots,
        relative_to: None,
        variables: vec![("EXAMPLE_HOME", Some("/config".into()))],
    };
    let fill = NoShell::Placeholders(&["EXAMPLE_HOME", "EXAMPLE_OTHER"]);
    assert_eq!(
        exact_word("${EXAMPLE_HOME}/a", &places, fill).as_deref(),
        Some("/config/a")
    );
    assert_eq!(exact_word("${EXAMPLE_OTHER}/a", &places, fill), None);
    assert_eq!(
        exact_word("${CLAUDE_CONFIG_DIR}", &places, fill).as_deref(),
        Some("${CLAUDE_CONFIG_DIR}")
    );
    assert_eq!(places.variable("CODEX_HOME"), None);
}
