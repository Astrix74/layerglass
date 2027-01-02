use super::*;
use serde_json::json;

/// Checks a value and returns the error location if it doesn't match.
fn check(value: Value, shape: &Shape) -> Result<(), String> {
    let mut path = Vec::new();
    if fits(&value, shape, &mut path) {
        assert!(
            path.is_empty(),
            "the path should be empty after a match, but still contains {path:?}"
        );
        Ok(())
    } else {
        Err(path.join("."))
    }
}

#[test]
fn ranges_include_both_ends_and_whole_numbers_reject_fractions() {
    let shape = Shape::Whole(1, 600);
    for (value, valid) in [
        (json!(1), true),
        (json!(600), true),
        (json!(2.0), true),
        (json!(0), false),
        (json!(601), false),
        (json!(1.5), false),
        (json!("1"), false),
    ] {
        assert_eq!(check(value.clone(), &shape).is_ok(), valid, "{value}");
    }
    let shape = Shape::Between(0.5, 0.99);
    for (value, valid) in [
        (json!(0.5), true),
        (json!(0.99), true),
        (json!(1), false),
        (json!(0.4), false),
    ] {
        assert_eq!(check(value.clone(), &shape).is_ok(), valid, "{value}");
    }
}

#[test]
fn a_choice_reports_the_closest_alternative() {
    const CHOICE: Shape = Shape::OneOf(&[
        Shape::Text,
        Shape::Object(
            &[
                required("kind", Shape::Word(&["a"])),
                field("size", Shape::Count),
            ],
            Others::Refused,
        ),
    ]);
    let map = Shape::Map(&CHOICE);
    assert_eq!(check(json!({"x": "text"}), &map), Ok(()));
    assert_eq!(check(json!({"x": {"kind": "a", "size": 1}}), &map), Ok(()));
    // For an object, report the error on the specific field that failed validation.
    let wrong = json!({"x": {"kind": "a", "size": -1}});
    assert_eq!(check(wrong, &map), Err("x.size".to_owned()));
    let extra = json!({"x": {"kind": "a", "more": 1}});
    assert_eq!(check(extra, &map), Err("x.more".to_owned()));
    assert_eq!(check(json!({"x": 1}), &map), Err("x".to_owned()));
}

#[test]
fn a_named_choice_is_checked_by_its_own_fields() {
    const CHOICE: Shape = Shape::Tagged(
        "type",
        &[
            (
                "run",
                Shape::Object(&[required("command", Shape::Text)], Others::Refused),
            ),
            ("ask", Shape::Object(&[], Others::Refused)),
        ],
    );
    let words = ["run", "ask"].map(|text| Expected::Word { text: text.into() });
    let field = |name: &str| vec![Expected::Field { name: name.into() }];
    for (value, place, wanted) in [
        (json!({"type": "run"}), "", field("command")),
        (json!({"command": "x"}), "", field("type")),
        (json!({"type": "other"}), "type", words.to_vec()),
        (json!({"type": 1}), "type", words.to_vec()),
        (
            json!({"type": "run", "command": 1}),
            "command",
            vec![Expected::Text],
        ),
        (json!(1), "", vec![Expected::Table]),
    ] {
        assert_eq!(
            check(value.clone(), &CHOICE),
            Err(place.to_owned()),
            "{value}"
        );
        let path: Vec<_> = place.split_terminator('.').map(str::to_owned).collect();
        let at = path.first().map_or(&value, |key| &value[key]);
        assert_eq!(expected(&CHOICE, &path, at), wanted, "{value}");
    }
}

#[test]
fn a_missing_field_points_at_its_parent() {
    const ITEM: Shape = Shape::Object(&[required("event", Shape::Filled)], Others::Ignored);
    let list = Shape::List(&ITEM, 0);
    assert_eq!(check(json!([{"event": "a", "more": 1}]), &list), Ok(()));
    assert_eq!(
        check(json!([{"event": "a"}, {}]), &list),
        Err("1".to_owned())
    );
    let empty = json!([{"event": ""}]);
    assert_eq!(check(empty, &list), Err("0.event".to_owned()));
}

#[test]
fn unknown_keys_are_told_apart_from_wrong_values() {
    const ENTRY: Shape = Shape::Object(&[field("on", Shape::Switch)], Others::Refused);
    const ROOT: Shape = Shape::Object(
        &[
            field("entries", Shape::Map(&ENTRY)),
            field("either", Shape::OneOf(&[Shape::Text, ENTRY])),
        ],
        Others::Refused,
    );
    let known = |path: &[&str]| {
        let path: Vec<_> = path.iter().map(|key| (*key).to_owned()).collect();
        describes(&ROOT, &path)
    };
    for path in [
        &["entries", "a", "on"][..],
        &["entries", "a"],
        &["either", "on"],
    ] {
        assert!(known(path), "{path:?}");
    }
    for path in [
        &["more"][..],
        &["entries", "a", "more"],
        &["either", "more"],
    ] {
        assert!(!known(path), "{path:?}");
    }
}

#[test]
fn a_nullable_value_is_checked_when_it_is_written() {
    const LIMIT: Shape = Shape::Object(
        &[field("max", Shape::Nullable(&Shape::PositiveWhole))],
        Others::Refused,
    );
    assert_eq!(check(json!({"max": null}), &LIMIT), Ok(()));
    assert_eq!(check(json!({"max": 1}), &LIMIT), Ok(()));
    assert_eq!(check(json!({"max": 0}), &LIMIT), Err("max".to_owned()));
}

#[test]
fn an_address_names_its_scheme() {
    for (text, valid) in [
        ("https://example.com/keys", true),
        ("example.com/keys", false),
        ("https://", false),
        ("", false),
    ] {
        assert_eq!(check(json!(text), &Shape::Address).is_ok(), valid, "{text}");
    }
}

#[test]
fn an_integer_is_not_written_as_a_fraction() {
    let shape = Shape::Integer(0, 10);
    for (value, valid) in [
        (json!(0), true),
        (json!(10), true),
        (json!(1.0), false),
        (json!(11), false),
        (json!(-1), false),
    ] {
        assert_eq!(check(value.clone(), &shape).is_ok(), valid, "{value}");
    }
}

/// A configuration for checking the location of each mismatch and the expected value there.
const CONFIG: Shape = Shape::Object(
    &[
        field("mode", Shape::OneOf(&[Shape::Word(&["on", "off"]), ENTRY])),
        field("entries", Shape::Map(&ENTRY)),
        field("list", Shape::List(&Shape::Text, 0)),
        field("limit", Shape::Nullable(&Shape::Count)),
        field("share", Shape::Between(0.0, 0.5)),
    ],
    Others::Ignored,
);
const ENTRY: Shape = Shape::Object(
    &[required("name", Shape::Text), field("on", Shape::Switch)],
    Others::Refused,
);

#[test]
fn every_mismatch_is_listed_with_its_own_position() {
    let data = json!({
        "entries": {"a": {"name": 1, "on": 1}, "b": {"name": "b", "more": 1}, "c": {}},
        "list": ["x", 1],
        "other": 1,
    });
    let places = |limit| -> Vec<_> {
        mismatches(&data, &CONFIG, limit)
            .into_iter()
            .map(|found| (found.path.join("."), found.unknown))
            .collect()
    };
    let all = [
        ("entries.a.name", false),
        ("entries.a.on", false),
        ("entries.b.more", true),
        ("entries.c", false),
        ("list.1", false),
    ]
    .map(|(path, unknown)| (path.to_owned(), unknown));
    assert_eq!(places(10), all);
    assert_eq!(places(2), all[..2]);
}

#[test]
fn a_wrong_value_is_told_what_belongs_there() {
    let word = |text: &str| Expected::Word { text: text.into() };
    let name = Expected::Field {
        name: "name".into(),
    };
    for (path, value, wanted) in [
        (
            "mode",
            json!(1),
            vec![word("on"), word("off"), Expected::Table],
        ),
        (
            "mode",
            json!({}),
            vec![word("on"), word("off"), name.clone()],
        ),
        ("mode.on", json!(1), vec![Expected::Switch]),
        ("entries", json!(1), vec![Expected::Table]),
        ("entries.a", json!({}), vec![name]),
        ("list", json!("x"), vec![Expected::List]),
        ("list.0", json!(1), vec![Expected::Text]),
        (
            "limit",
            json!(-1),
            vec![Expected::Whole {
                least: 0,
                most: i64::MAX,
            }],
        ),
        (
            "share",
            json!(1),
            vec![Expected::Between {
                least: "0".into(),
                most: Some("0.5".into()),
            }],
        ),
        ("entries.a.more", json!(1), vec![]),
    ] {
        let path: Vec<_> = path.split('.').map(str::to_owned).collect();
        assert_eq!(expected(&CONFIG, &path, &value), wanted, "{path:?}");
    }
}

#[test]
fn a_part_that_was_not_read_only_excuses_what_it_could_change() {
    const FILLED: Shape = Shape::List(&Shape::Text, 1);
    const TOKEN: &[Field] = &[required("token", Shape::Text)];
    const NAME: &[Field] = &[required("name", Shape::Text)];
    const AUTH: Shape = Shape::Tagged(
        "mode",
        &[
            ("token", Shape::Object(TOKEN, Others::Refused)),
            ("name", Shape::Object(NAME, Others::Refused)),
        ],
    );
    const FIELDS: &[Field] = &[
        field("port", Shape::Count),
        field("names", FILLED),
        field("auth", AUTH),
    ];
    let shape = Shape::Object(FIELDS, Others::Refused);
    use Extent::{Open, Replaceable, Whole};
    for (data, place, extent, expected) in [
        (json!({"port": "x"}), "port", Whole, vec!["port"]),
        (json!({"port": "x"}), "port", Open, vec!["port"]),
        (json!({"port": "x"}), "port", Replaceable, vec![]),
        (json!({"names": []}), "names", Whole, vec!["names"]),
        (json!({"names": []}), "names", Open, vec![]),
        (json!({"names": [1]}), "names", Open, vec!["names.0"]),
        (json!({"auth": {}}), "auth", Whole, vec!["auth"]),
        (json!({"auth": {}}), "auth", Open, vec![]),
        (json!({"auth": {"mode": "token"}}), "auth", Open, vec![]),
        (
            json!({"auth": {"mode": "x"}}),
            "auth",
            Open,
            vec!["auth.mode"],
        ),
        (
            json!({"auth": {"mode": "x"}}),
            "auth.mode",
            Replaceable,
            vec!["auth"],
        ),
        (json!({"nope": 1}), "", Open, vec!["nope"]),
    ] {
        let found = lasting_mismatches(&data, &shape, 10, &|path| {
            if path.join(".") == place {
                extent
            } else {
                Whole
            }
        });
        let found: Vec<String> = found.iter().map(|m| m.path.join(".")).collect();
        assert_eq!(found, expected, "{data} {place} {extent:?}");
    }
}
