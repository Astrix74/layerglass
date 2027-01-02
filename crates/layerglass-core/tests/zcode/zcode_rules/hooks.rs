use super::*;
use layerglass_core::model::declaration::Content;

type Action<'a> = (u32, Option<&'a str>, State, Reason, Option<&'a str>);

fn actions<'a>(c: &'a Reported, file: &str, event: &str) -> Vec<Action<'a>> {
    let file = c.files.iter().find(|f| f.path == file).unwrap();
    c.entries(file)
        .filter(|item| item.name == event)
        .map(|item| {
            let d = declaration(item);
            (
                item.lines.unwrap().from,
                match &d.content {
                    Some(Content::Hook(h)) => h.matcher.as_deref(),
                    _ => None,
                },
                d.state,
                d.reason,
                c.related_path(d),
            )
        })
        .collect()
}

#[test]
fn actions_keep_the_group_matcher_and_their_own_location() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"hooks":{"enabled":true,"events":{"PreToolUse":[
        {"matcher":"Write|Edit","hooks":[
          {"type":"command","command":"first"},
          {"type":"process","command":"second","enabled":false}]},
        {"matcher":"","hooks":[
          {"type":"command","command":"third"}]}
    ]}}}"#,
    );
    let c = personal(&f);
    assert_eq!(
        actions(&c, CONFIG, "PreToolUse"),
        [
            (
                3,
                Some("Write|Edit"),
                State::Selected,
                Reason::DeclaredHere,
                None
            ),
            (
                4,
                Some("Write|Edit"),
                State::Disabled,
                Reason::DeclaredHere,
                None
            ),
            (6, Some(""), State::Selected, Reason::DeclaredHere, None),
        ]
    );
    assert_eq!(c.listed("Hooks").len(), 3);
}

#[test]
fn a_bad_action_rejects_its_file_but_leaves_every_action_visible() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"hooks":{"enabled":true,"events":{"Stop":[
        {"hooks":[
          {"type":"command","command":"first"},
          {"type":"process","command":null}]},
        {"hooks":[
          {"type":"command","command":"third"}]}
    ]}}}"#,
    );
    let c = personal(&f);
    assert_eq!(
        actions(&c, CONFIG, "Stop"),
        [
            (3, None, State::Disabled, Reason::InvalidSibling, None),
            (4, None, State::Invalid, Reason::InvalidDeclaration, None),
            (6, None, State::Disabled, Reason::InvalidSibling, None),
        ]
    );
    assert_eq!(
        fact(&c, CONFIG, "hooks.enabled").reason,
        Reason::InvalidSibling
    );
}

#[test]
fn plugin_actions_only_lose_their_own_bad_group() {
    let f = Fixture::new();
    f.home(
        ".zcode/cli/config.json",
        r#"{"plugins":{"dirs":["./kit"]}}"#,
    );
    let file = "~/repo/kit/.zcode-plugin/plugin.json";
    f.home(
        "repo/kit/.zcode-plugin/plugin.json",
        r#"{"name":"kit","hooks":{"PreToolUse":[
        {"matcher":"Read","hooks":[
          {"type":"command","command":"first"},
          {"type":"process","command":"bad","timeoutMs":1.5}]},
        {"matcher":"Write","note":"extra","hooks":[
          {"type":"command","command":"second","statusMessage":""},
          {"type":"command","command":"third","enabled":false}]}
    ]}}"#,
    );
    f.home(
        "repo/kit/hooks/hooks.json",
        r#"{"hooks":{"Stop":[{"hooks":[
          {"type":"command","command":"a"},
          {"type":"process","command":"b","enabled":false}
    ]}]}}"#,
    );
    let c = project(&f);
    assert_eq!(
        actions(&c, file, "PreToolUse"),
        [
            (
                3,
                Some("Read"),
                State::Disabled,
                Reason::InvalidSibling,
                Some(CONFIG)
            ),
            (
                4,
                Some("Read"),
                State::Invalid,
                Reason::InvalidDeclaration,
                Some(CONFIG)
            ),
            (
                6,
                Some("Write"),
                State::Selected,
                Reason::DeclaredHere,
                Some(CONFIG)
            ),
            (
                7,
                Some("Write"),
                State::Disabled,
                Reason::DeclaredHere,
                Some(CONFIG)
            ),
        ]
    );
    let hooks = "~/repo/kit/hooks/hooks.json";
    assert_eq!(
        actions(&c, hooks, "Stop"),
        [
            (2, None, State::Selected, Reason::DeclaredHere, Some(file)),
            (3, None, State::Disabled, Reason::DeclaredHere, Some(file)),
        ]
    );
    f.home(
        ".zcode/cli/config.json",
        r#"{"plugins":{"enabled":false,"dirs":["./kit"]}}"#,
    );
    let c = project(&f);
    assert_eq!(
        result(&c, hooks, "Stop"),
        ("Disabled", "Switched off", Some(CONFIG))
    );
}

#[test]
fn config_groups_reject_extra_fields_and_empty_messages_but_allow_fractional_timeouts() {
    for (extra, fields, state) in [
        (r#""extra":true,"#, "", State::Invalid),
        ("", r#","statusMessage":"""#, State::Invalid),
        ("", r#","timeoutMs":1.5"#, State::Selected),
    ] {
        let f = Fixture::new();
        f.home(".zcode/cli/config.json",&format!(r#"{{"hooks":{{"enabled":true,"events":{{"Stop":[{{{extra}"hooks":[{{"type":"process","command":"cmd"{fields}}}]}}]}}}}}}"#));
        assert_eq!(fact(&personal(&f), CONFIG, "Stop").state, state);
    }
}

#[test]
fn group_matchers_and_commands_are_shown_once() {
    use layerglass_core::model::FieldOwner;
    let f = Fixture::new();
    let events = r#"{"PreToolUse":[{"matcher":"Read|Write","hooks":[
        {"type":"process","command":"first"},
        {"type":"command","command":"second","enabled":false}
    ]}]}"#;
    f.home(
        ".zcode/cli/config.json",
        &format!(
            r#"{{"plugins":{{"dirs":["./kit"]}},"hooks":{{"enabled":true,"events":{events}}}}}"#
        ),
    );
    f.home(
        "repo/kit/.zcode-plugin/plugin.json",
        &format!(r#"{{"name":"kit","hooks":{events}}}"#),
    );
    let c = project(&f);
    for path in [CONFIG, "~/repo/kit/.zcode-plugin/plugin.json"] {
        let file = c.files.iter().find(|f| f.path == path).unwrap();
        let rows: Vec<_> = c
            .entries(file)
            .filter(|item| item.name == "PreToolUse")
            .map(declaration)
            .collect();
        assert_eq!(rows.len(), 2);
        let second = rows[1];
        assert_eq!(second.owner, Some(FieldOwner::Hook));
        assert!(
            matches!(&second.content,Some(Content::Hook(h)) if h.matcher.as_deref()==Some("Read|Write") && h.runs=="second")
        );
        assert_eq!(
            second
                .fields
                .iter()
                .map(|f| (f.name.as_str(), f.value.text.as_str()))
                .collect::<Vec<_>>(),
            [("enabled", "false")]
        );
    }
}

#[test]
fn an_event_without_groups_takes_no_row() {
    let f = Fixture::new();
    let text =
        format!(r#"{{"hooks":{{"enabled":true,"events":{{"Stop":[],"PreToolUse":{HOOK}}}}}}}"#);
    f.home(".zcode/cli/config.json", &text);
    let c = personal(&f);
    let names: Vec<_> = c
        .listed("Hooks")
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    f.home(
        ".zcode/cli/config.json",
        r#"{"hooks":{"events":{"Later":[],"Stop":3}}}"#,
    );
    let c = personal(&f);
    for name in ["hooks.events.Later", "hooks.events.Stop"] {
        assert_eq!(result(&c, CONFIG, name).0, "Invalid", "{name}");
    }
}
