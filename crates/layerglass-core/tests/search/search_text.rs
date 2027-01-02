//! Checks match locations, excluded sources, and result counts for searches in file contents.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::{Scan, scan};

fn default_setup(s: &Scan) -> Vec<String> {
    vec![s.report().tools[0].setups[0].id.clone()]
}

fn find(s: &Scan, words: &[&str]) -> Vec<(u32, String)> {
    let words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
    s.search_text_until(&default_setup(s), &words, None, || false)
        .hits
        .into_iter()
        .map(|hit| (hit.line, hit.text))
        .collect()
}

#[test]
fn finds_a_line_holding_every_word_whatever_its_case() {
    let f = Fixture::new();
    f.home(
        ".claude/CLAUDE.md",
        "# Me\n\nAlways run the Tests first.\nOther line about tests.\n用中文回答\n",
    );
    let s = scan(&f.roots);
    assert_eq!(
        find(&s, &["tests", "ALWAYS"]),
        vec![(3, "Always run the Tests first.".to_owned())]
    );
    assert_eq!(find(&s, &["中文"]), vec![(5, "用中文回答".to_owned())]);
    assert!(find(&s, &["nowhere"]).is_empty());
    assert!(find(&s, &[]).is_empty());
}

#[test]
fn the_text_of_a_file_a_credential_command_uses_is_not_searched() {
    let f = Fixture::new();
    // The script prints a test value that ordinary secret patterns can't detect.
    f.home("bin/key.sh", "#!/bin/sh\necho 9f1c2e7a5b0d\n");
    f.home("bin/notify.sh", "#!/bin/sh\necho done\n");
    f.home(
        ".claude/settings.json",
        r#"{ "apiKeyHelper": "~/bin/key.sh", "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "~/bin/notify.sh" } ] } ] } }"#,
    );
    let s = scan(&f.roots);
    // Search ordinary hook scripts but exclude scripts that produce credentials.
    assert_eq!(find(&s, &["echo"]), vec![(2, "echo done".to_owned())]);
    assert!(find(&s, &["9f1c2e7a5b0d"]).is_empty());
}

#[test]
fn credential_command_aliases_share_search_and_preview_protection_but_independent_files_do_not() {
    let f = Fixture::new();
    let text = format!("echo syntheticvalue\n{}", " ".repeat(17000));
    let helper = f.home("bin/key.sh", &text);
    f.link(&helper, "bin/linked.sh");
    std::fs::hard_link(&helper, f.path("bin/hard.sh")).unwrap();
    f.home("bin/copy.sh", &text);
    f.home(
        ".claude/settings.json",
        r#"{"apiKeyHelper":"~/bin/key.sh"}"#,
    );
    f.home(
        ".claude/CLAUDE.md",
        "[one](../bin/linked.sh) [two](../bin/hard.sh) [copy](../bin/copy.sh)",
    );
    let s = scan(&f.roots);
    for name in ["linked.sh", "hard.sh", "copy.sh"] {
        let meta = s.report().files.iter().find(|m| m.name == name).unwrap();
        assert_eq!(
            s.file_preview(&meta.id).unwrap().is_some(),
            name == "copy.sh"
        );
        assert_eq!(s.read_file(&meta.id).unwrap().text, text);
    }
    assert_eq!(find(&s, &["syntheticvalue"]).len(), 1);
}

#[test]
fn a_value_a_credential_command_reads_from_a_settings_file_is_not_found() {
    let f = Fixture::new();
    // The variable name gives no hint that the value is sensitive, so detection can't rely on the
    // name.
    f.home(
        ".claude/settings.json",
        r#"{ "apiKeyHelper": "jq -r .env.LLM_GATEWAY ~/.claude/settings.json", "env": { "LLM_GATEWAY": "gw9f1c2e7a5b0d" } }"#,
    );
    let s = scan(&f.roots);
    assert!(find(&s, &["gw9f1c2e7a5b0d"]).is_empty());
}

#[test]
fn a_secret_can_never_be_found_or_shown() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{ "env": { "API_TOKEN": "tok_abcdefgh12345678" }, "model": "opus" }"#,
    );
    f.home(".claude/.env", "OTHER=plain-secret-value\n");
    let s = scan(&f.roots);
    assert!(find(&s, &["tok_abcdefgh"]).is_empty());
    // Search can find the variable name, but the actual value must remain masked in matching lines.
    let hits = find(&s, &["API_TOKEN"]);
    assert_eq!(hits.len(), 1);
    assert!(!hits[0].1.contains("tok_abcdefgh"), "{}", hits[0].1);
    assert!(find(&s, &["plain-secret-value"]).is_empty());
}

#[test]
fn only_the_setups_asked_for_are_searched() {
    let mut f = Fixture::new();
    f.home(".claude/settings.json", "{}\n");
    f.home(".claude/CLAUDE.md", "in default\n");
    f.home("other/settings.json", "{}\n");
    f.home("other/CLAUDE.md", "in other\n");
    f.roots.added.push(f.path("other"));
    let s = scan(&f.roots);
    let setups = &s.report().tools[0].setups;
    let words = ["in".to_owned()];
    let first = s
        .search_text_until(&[setups[0].id.clone()], &words, None, || false)
        .hits;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].text, "in default");
    let second = s
        .search_text_until(&[setups[1].id.clone()], &words, None, || false)
        .hits;
    assert_eq!(second[0].text, "in other");
    assert_eq!(
        s.search_text_until(
            &[setups[0].id.clone(), setups[1].id.clone()],
            &words,
            None,
            || false
        )
        .hits
        .len(),
        2
    );
    assert!(
        s.search_text_until(&[], &words, None, || false)
            .hits
            .is_empty()
    );
}

#[test]
fn a_file_gives_a_few_lines_and_a_long_line_only_its_part_around_the_word() {
    let f = Fixture::new();
    f.home(".claude/CLAUDE.md", &"needle here\n".repeat(50));
    let long = format!("{}needle{}", "a".repeat(5000), "b".repeat(5000));
    f.home(".claude/rules/long.md", &long);
    let s = scan(&f.roots);
    let hits = find(&s, &["needle"]);
    assert_eq!(hits.iter().filter(|h| h.1 == "needle here").count(), 2);
    let part = hits
        .iter()
        .find(|h| h.1 != "needle here")
        .expect("the long line");
    assert!(part.1.contains("needle"));
    assert!(part.1.chars().count() < 300, "{}", part.1.len());
}

#[test]
fn the_users_own_files_are_searched_before_the_limit_is_reached() {
    let f = Fixture::new();
    // First create a reference file with enough matches to fill the entire result limit. Then check
    // how many results go to the subagent file read later.
    f.home(".claude/skills/big/SKILL.md", "---\nname: big\n---\n");
    for n in 0..150 {
        f.home(
            &format!(".claude/skills/big/ref/{n}.md"),
            "needle one\nneedle two\n",
        );
    }
    f.home(
        ".claude/agents/mine.md",
        "---\nname: mine\n---\nneedle mine\n",
    );
    let s = scan(&f.roots);
    let hits = find(&s, &["needle"]);
    assert!(hits.iter().any(|h| h.1 == "needle mine"), "{}", hits.len());
}

#[test]
fn json_secrets_stay_masked_in_reports_files_and_search_and_reveal_by_revision() {
    for source in [
        r#"{"client-key-data":"CANARY-key"}"#,
        r#"{"auths":{"registry.example":{"auth":"CANARY-auth"}}}"#,
        r#"{"note":"postgres:\/\/me:CANARY-password@db"}"#,
        r#"{"note":"https:\u002f\u002fme:CANARY-password@db"}"#,
        r#"{"command":"echo ${DB_PASSWORD:-ab\\}CANARY-default}"}"#,
        r#"{"password":"CANARY-unclosed"#,
        r#"{"API_KEY":{"nested":["CANARY-list"]},"bad":}"#,
        r#"{"note":"https:\/\/me:CANARY-password@db"#,
    ] {
        let fixture = Fixture::new();
        fixture.home(".claude/settings.json", source);
        let snapshot = scan(&fixture.roots);
        let report = snapshot.report();
        let file = report
            .files
            .iter()
            .find(|file| file.path == "~/.claude/settings.json")
            .expect("settings");
        let view = snapshot.read_file(&file.id).expect("file view");
        assert!(
            !serde_json::to_string(report)
                .expect("report JSON")
                .contains("CANARY")
        );
        assert!(
            !serde_json::to_string(&view)
                .expect("view JSON")
                .contains("CANARY")
        );
        assert!(find(&snapshot, &["CANARY"]).is_empty());
        assert!((0..file.secrets).any(|index| {
            snapshot
                .reveal_secret(&file.id, index, &view.revision)
                .expect("reveal")
                .contains("CANARY")
        }));
        fixture.home(".claude/settings.json", "{}");
        assert!(snapshot.reveal_secret(&file.id, 0, &view.revision).is_err());
    }
}

#[test]
fn policy_command_credentials_stay_masked_and_reveal_only_at_the_read_revision() {
    for list in ["allowedMcpServers", "deniedMcpServers"] {
        let fixture = Fixture::new();
        let secret = "policy-command-canary";
        let path = ".claude/settings.json";
        fixture.home(
            path,
            &serde_json::json!({
                list: [{"serverCommand": ["node", "--api-key", secret]}]
            })
            .to_string(),
        );
        let snapshot = scan(&fixture.roots);
        let file = snapshot
            .report()
            .files
            .iter()
            .find(|file| file.path == format!("~/{path}"))
            .unwrap();
        let view = snapshot.read_file(&file.id).unwrap();
        assert!(
            !serde_json::to_string(snapshot.report())
                .unwrap()
                .contains(secret)
        );
        assert!(!view.text.contains(secret));
        assert!(find(&snapshot, &[secret]).is_empty());
        assert!(!find(&snapshot, &["serverCommand"]).is_empty());
        assert_eq!(file.secrets, 1);
        assert_eq!(
            snapshot.reveal_secret(&file.id, 0, &view.revision).unwrap(),
            secret
        );
        fixture.home(path, "{}");
        assert!(snapshot.reveal_secret(&file.id, 0, &view.revision).is_err());
    }
}

#[test]
fn changed_files_are_reported_without_returning_lines_from_the_old_snapshot() {
    let fixture = Fixture::new();
    let location = ".claude/CLAUDE.md";
    fixture.home(location, "needle before scanning\n");
    let first = scan(&fixture.roots);
    let cold = scan(&fixture.roots);
    let words = vec!["needle".to_owned()];
    let first_hits = first
        .search_text_until(&default_setup(&first), &words, None, || false)
        .hits;
    assert_eq!(first_hits[0].line, 1);
    let file = first_hits[0].file.clone();
    fixture.home(location, "another line\nneedle after scanning\n");

    for old in [&first, &cold] {
        let result = old.search_text_until(&default_setup(old), &words, None, || false);
        assert!(result.changed_files);
        assert!(result.hits.is_empty());
        assert!(matches!(
            old.read_file(&file),
            Err(layerglass_core::Error::FileChanged { .. })
        ));
    }

    let fresh = scan(&fixture.roots);
    let hit = &fresh
        .search_text_until(&default_setup(&fresh), &words, None, || false)
        .hits[0];
    assert_eq!(hit.line, 2);
    assert_eq!(hit.revision, fresh.read_file(&file).unwrap().revision);
}

#[test]
fn a_cached_negative_detects_a_new_word_and_a_metadata_change_keeps_a_valid_hit() {
    let fixture = Fixture::new();
    let location = ".claude/CLAUDE.md";
    fixture.home(location, "first word\n");
    let snapshot = scan(&fixture.roots);
    let setups = default_setup(&snapshot);
    assert!(
        snapshot
            .search_text_until(&setups, &["second".to_owned()], None, || false)
            .hits
            .is_empty()
    );
    fixture.home(location, "first word\n");
    let same = snapshot.search_text_until(&setups, &["first".to_owned()], None, || false);
    assert!(!same.changed_files);
    assert_eq!(same.hits.len(), 1);
    fixture.home(location, "second word\n");
    let changed = snapshot.search_text_until(&setups, &["second".to_owned()], None, || false);
    assert!(changed.changed_files);
    assert!(changed.hits.is_empty());
}

#[test]
fn a_replaced_file_with_identical_text_still_requires_a_new_snapshot() {
    let fixture = Fixture::new();
    let written = fixture.home(".claude/CLAUDE.md", "the same words\n");
    let first = scan(&fixture.roots);
    let file = first
        .report()
        .files
        .iter()
        .find(|file| file.path == "~/.claude/CLAUDE.md")
        .unwrap();
    let replacement = fixture.home("replacement.md", "the same words\n");
    std::fs::rename(replacement, written).unwrap();
    assert!(matches!(
        first.read_file(&file.id),
        Err(layerglass_core::Error::FileChanged { .. })
    ));
    let next = scan(&fixture.roots);
    assert_ne!(next.read_file(&file.id).unwrap().revision, file.revision);
}

#[test]
fn yaml_header_secrets_stay_masked_across_report_file_search_and_revision_checked_reveal() {
    let fixture = Fixture::new();
    let path = ".claude/skills/yaml/SKILL.md";
    fixture.home(path, "---\nname: yaml\nmetadata:\n  token: CANARY-bare\n  password: 'CANARY-quoted'\n  client-key-data: |-\n    CANARY-first\n    CANARY-second\n  note: \"https://user:\\x43ANARY-escaped@example.com\"\n---\nBody\n");
    let snapshot = scan(&fixture.roots);
    let report = snapshot.report();
    let file = report
        .files
        .iter()
        .find(|file| file.path == format!("~/{path}"))
        .expect("skill file");
    assert!(file.error.is_none());
    let view = snapshot.read_file(&file.id).expect("file view");
    assert!(!serde_json::to_string(report).unwrap().contains("CANARY"));
    assert!(!view.text.contains("CANARY"));
    assert!(find(&snapshot, &["CANARY"]).is_empty());
    let revealed: Vec<String> = (0..file.secrets)
        .map(|index| {
            snapshot
                .reveal_secret(&file.id, index, &view.revision)
                .expect("reveal")
        })
        .collect();
    for expected in [
        "CANARY-bare",
        "CANARY-quoted",
        "CANARY-first",
        "CANARY-second",
        "x43ANARY-escaped",
    ] {
        assert!(
            revealed.iter().any(|value| value.contains(expected)),
            "{expected}"
        );
    }
    fixture.home(path, "---\nname: changed\n---\n");
    assert!(snapshot.reveal_secret(&file.id, 0, &view.revision).is_err());
}

#[test]
fn damaged_yaml_keeps_sensitive_literal_and_folded_blocks_masked() {
    for indicator in ["|-", ">+", "|2"] {
        let fixture = Fixture::new();
        fixture.home(".claude/skills/yaml/SKILL.md", &format!("---\nname: yaml\npassword: {indicator}\n  CANARY-first\n  CANARY-second\nvisible: stays\nbroken: [\n---\nBody\n"));
        let snapshot = scan(&fixture.roots);
        let file = snapshot
            .report()
            .files
            .iter()
            .find(|file| file.path.ends_with("/SKILL.md"))
            .unwrap();
        assert!(file.error.is_some());
        let view = snapshot.read_file(&file.id).unwrap();
        assert!(!view.text.contains("CANARY"), "{indicator}");
        assert!(view.text.contains("visible: stays"));
        assert!(find(&snapshot, &["CANARY"]).is_empty());
    }
}

#[test]
fn damaged_yaml_keeps_multiline_sensitive_values_hidden_in_every_reading_path() {
    for field in [
        "password: first\n  CANARY-next",
        "password: \"first\n  CANARY-next",
        "password: 'first\n  CANARY-next",
        "password: &key |\n  CANARY-next",
        "password: !!str >-\n  CANARY-next",
        "password: !!str &key |2\n  CANARY-next",
        "password: &key !!str 'first\n  CANARY-next'",
        "password: \"first\nCANARY-next\"",
        "password: \n  CANARY-next",
        "password: ${MY_PASSWORD}\n  CANARY-next",
        "maxTokens: 12\n  CANARY-next",
        "password: first\n\n  CANARY-next",
        "list:\n  - password: first\n      CANARY-next",
        "? password\n: |\n  CANARY-next",
        "? 'password'\n# comment\n\n: &key !!str >-\n  CANARY-next",
        "password: [CANARY-next, second]",
        "password: {value: CANARY-next}",
        "password: [\n  CANARY-next,\n  second\n]",
        "password: {\n  value: CANARY-next\n}",
        "password: [first, # closing ] is a comment\n  CANARY-next]",
        "password: [\"quoted ]\", {value: CANARY-next}]",
    ] {
        let fixture = Fixture::new();
        let path = ".claude/skills/yaml/SKILL.md";
        fixture.home(
            path,
            &format!(
                "---\nname: yaml\n{field}\nvisible: stays\nbroken: [\n---\nBody remains visible\n"
            ),
        );
        let snapshot = scan(&fixture.roots);
        let file = snapshot
            .report()
            .files
            .iter()
            .find(|file| file.path.ends_with("/SKILL.md"))
            .unwrap();
        assert!(file.error.is_some());
        let report = serde_json::to_string(snapshot.report()).unwrap();
        let view = snapshot.read_file(&file.id).unwrap();
        assert!(!report.contains("CANARY"), "report for {field}");
        assert!(!view.text.contains("CANARY"), "file for {field}");
        assert!(view.text.contains("Body remains visible"));
        assert!(
            find(&snapshot, &["CANARY"]).is_empty(),
            "search for {field}"
        );
        assert!(!find(&snapshot, &["Body remains visible"]).is_empty());
        let revealed = (0..file.secrets)
            .filter_map(|index| snapshot.reveal_secret(&file.id, index, &view.revision).ok())
            .collect::<Vec<_>>();
        assert!(revealed.iter().any(|value| value.contains("CANARY-next")));
        fixture.home(path, "---\nname: changed\n---\n");
        assert!(snapshot.reveal_secret(&file.id, 0, &view.revision).is_err());
    }
}

#[test]
fn damaged_toml_keeps_sensitive_tables_and_containers_hidden_in_every_reading_path() {
    for field in [
        "tokens = [\"CANARY-a\", 'CANARY-b']",
        "tokens = [\n  \"CANARY-a\", # closing ] is a comment\n  \"CANARY-b\",\n]",
        "\"api_keys\" = { value = \"CANARY\" }",
        "service . tokens = ['CANARY']",
        "password = \"\"\"\nCANARY\n\"\"\"",
        "password = '''CANARY\nCANARY'''",
        "[credentials]\nvalue = \"CANARY\"",
        "[credentials]\n\n# note\nvalue = CANARY",
        "[ service . 'credentials' ] # note\nvalue = 'CANARY'",
        "[[tokens]]\nvalue = \"CANARY\"",
        "[credentials\nvalue = \"CANARY\"",
        "[credentials]\nvalue \"CANARY\"",
        "[credentials]\nvalue = [\n  [\"CANARY\"],\n]",
        "[credentials]\nvalue = \"\"\"\nCANARY = 1\n[CANARY]\n\"\"\"",
    ] {
        let fixture = Fixture::new();
        let path = ".codex/config.toml";
        fixture.home(
            path,
            &format!("{field}\n[other]\nvisible = \"stays\"\nbroken = [\n"),
        );
        let snapshot = scan(&fixture.roots);
        let file = snapshot
            .report()
            .files
            .iter()
            .find(|file| file.path.ends_with("/config.toml"))
            .unwrap();
        assert!(file.error.is_some());
        let setups: Vec<String> = snapshot
            .report()
            .tools
            .iter()
            .flat_map(|tool| tool.setups.iter().map(|setup| setup.id.clone()))
            .collect();
        let hits = |word: &str| {
            snapshot
                .search_text_until(&setups, &[word.to_owned()], None, || false)
                .hits
        };
        let report = serde_json::to_string(snapshot.report()).unwrap();
        let view = snapshot.read_file(&file.id).unwrap();
        assert!(!report.contains("CANARY"), "report for {field}");
        assert!(!view.text.contains("CANARY"), "file for {field}");
        assert!(view.text.contains("visible = \"stays\""), "{field}");
        assert!(hits("CANARY").is_empty(), "search for {field}");
        assert!(!hits("visible").is_empty());
        let revealed = (0..file.secrets)
            .filter_map(|index| snapshot.reveal_secret(&file.id, index, &view.revision).ok())
            .collect::<Vec<_>>();
        assert!(revealed.iter().any(|value| value.contains("CANARY")));
    }
}

#[test]
fn damaged_toml_keeps_ordinary_tables_and_arrays_readable() {
    for field in [
        "[projects.\"/work/app.token\"]\ntrust_level = \"trusted\"",
        "matrix = [\n  [\"credentials\"],\n]\ntrust_level = \"trusted\"",
        "[credentials]\nvalue = \"CANARY\"\n[profiles.work]\ntrust_level = \"trusted\"",
    ] {
        let fixture = Fixture::new();
        fixture.home(".codex/config.toml", &format!("{field}\nbroken = [\n"));
        let snapshot = scan(&fixture.roots);
        let file = snapshot
            .report()
            .files
            .iter()
            .find(|file| file.path.ends_with("/config.toml"))
            .unwrap();
        let view = snapshot.read_file(&file.id).unwrap();
        assert!(!view.text.contains("CANARY"));
        assert!(
            view.text.contains("trust_level = \"trusted\""),
            "{field}\n{}",
            view.text
        );
    }
}
