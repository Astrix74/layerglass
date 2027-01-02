//! Cross-checks file precedence, trust, and the instruction byte limit on the Codex project page.
//! Account checks use only temporary, fabricated claims.

use crate::fixtures::Fixture;
use base64::Engine;
use layerglass_core::model::{Detail, KindId, MemoryOff, Provider, ProviderIssue, Setup, ToolId};
use layerglass_core::{Scan, rules, scan};
use serde_json::json;

/// Finds Codex by stable tool ID so adding other tools won't affect this test.
fn setup(scan: &Scan) -> &Setup {
    &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0]
}

#[test]
fn switching_to_override_recomputes_the_winner_and_trust_before_the_byte_limit() {
    let fixture = Fixture::new();
    fixture.home("work/app/AGENTS.md", "base");
    let project = fixture.path("work/app");
    for (name, trust, limit, off) in [
        ("AGENTS.md", "trusted", 4, None),
        ("AGENTS.override.md", "trusted", 4, None),
        (
            "AGENTS.override.md",
            "untrusted",
            0,
            Some(MemoryOff::Untrusted),
        ),
        (
            "AGENTS.override.md",
            "trusted",
            0,
            Some(MemoryOff::ByteLimit),
        ),
        ("AGENTS.override.md", "trusted", 4, None),
    ] {
        if name == "AGENTS.override.md" {
            fixture.home("work/app/AGENTS.override.md", "new\nnext\n");
        }
        fixture.home(
            ".codex/config.toml",
            &format!(
                "project_doc_max_bytes = {limit}\n[projects.{}]\ntrust_level = \"{trust}\"\n",
                json!(project)
            ),
        );
        let scanned = scan(&fixture.roots);
        let setup = setup(&scanned);
        let page = rules::project_configuration(scanned.report(), setup, &setup.projects[0]);
        let instructions = page
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexInstructions)
            .expect("instructions");
        let [entry] = instructions.items.as_slice() else {
            panic!("exactly one project instruction candidate")
        };
        assert_eq!(entry.name, name);
        let Detail::Memory(memory) = &entry.detail else {
            panic!("memory")
        };
        assert_eq!(memory.off, off);
        assert_eq!(
            entry.lines.map(|lines| lines.to),
            off.is_none().then_some(1)
        );
        let order = rules::read_order(instructions);
        assert_eq!(order.idle.contains(&entry.id), off.is_some());
        assert_eq!(order.now.len(), usize::from(off.is_none()));
        let required: &[&str] = if name == "AGENTS.md" {
            &["AGENTS.md"]
        } else {
            &["AGENTS.md", "AGENTS.override.md"]
        };
        for candidate in required {
            let path = format!("~/work/app/{candidate}");
            let file = scanned
                .report()
                .files
                .iter()
                .find(|file| file.path == path)
                .unwrap_or_else(|| panic!("missing registered source {path}"));
            let listed = page
                .files
                .iter()
                .find(|row| row.file == file.id)
                .unwrap_or_else(|| panic!("missing project source {path}"));
            assert_eq!(file.id == entry.file, *candidate == name, "{path}");
            assert_eq!(listed.idle, *candidate != name || off.is_some(), "{path}");
        }
    }
}

#[test]
fn unknown_plan_and_unknown_login_mode_stay_distinct_without_exposing_the_claim() {
    let fixture = Fixture::new();
    fixture.home(".codex/config.toml", "");
    for (mode, plan, expected, issue) in [
        (
            "chatgpt",
            "synthetic-private-plan",
            Some(Provider::AccountRecord { plan: None }),
            None,
        ),
        ("other", "plus", None, Some(ProviderIssue::Unknown)),
    ] {
        let body = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(json!({"https://api.openai.com/auth":{"chatgpt_plan_type": plan}}).to_string());
        fixture.home(
            ".codex/auth.json",
            &json!({"auth_mode": mode, "tokens": {"id_token": format!("fixture.{body}.sample")}})
                .to_string(),
        );
        let scanned = scan(&fixture.roots);
        let setup = setup(&scanned);
        assert_eq!(setup.provider, expected);
        assert_eq!(setup.provider_issue, issue);
        let report = format!("{:?}", scanned.report());
        assert!(!report.contains("synthetic-private-plan"));
        assert!(!report.contains(&body));
        assert!(!report.contains("ChatGPT Plus"));
        assert!(
            scanned
                .search_text_until(std::slice::from_ref(&setup.id), &[body], None, || false)
                .hits
                .is_empty()
        );
    }
}
