use super::super::{Document, Effective, ManagedSource, resolve};
use super::*;
use crate::format::json::{self, Node};
use crate::model::Source;

fn document(node: &Node) -> Document<'_> {
    Document {
        legacy: false,
        tracking: crate::model::SettingTrust::Required,
        file: "managed",
        key: "managed",
        source: Source::Managed,
        managed: Some(ManagedSource::FileGroup),
        order: 0,
        trust: crate::model::SettingTrust::Satisfied,
        covered: true,
        node,
    }
}

fn resolved(node: &Node) -> Effective<'_> {
    resolve(vec![document(node)], None)
}

#[test]
fn malformed_managed_boolean_locks_use_their_restrictive_value() {
    let node = json::parse(r#"{"allowManagedHooksOnly":"bad","allowManagedMcpServersOnly":[],"channelsEnabled":42,"syncClaudeAiSkills":{},"disableRemoteControl":"true","skipWebFetchPreflight":"false"}"#).unwrap();
    let result = resolved(&node);
    for key in [
        "allowManagedHooksOnly",
        "allowManagedMcpServersOnly",
        "disableRemoteControl",
    ] {
        assert_eq!(result.boolean(key), Some(true), "{key}");
    }
    for key in [
        "channelsEnabled",
        "syncClaudeAiSkills",
        "skipWebFetchPreflight",
    ] {
        assert_eq!(result.boolean(key), Some(false), "{key}");
    }
    assert_eq!(
        node.get("allowManagedHooksOnly").unwrap().as_str(),
        Some("bad")
    );
}

#[test]
fn quoted_false_and_null_keep_their_distinct_meanings() {
    let node =
        json::parse(r#"{"allowManagedHooksOnly":"false","allowManagedMcpServersOnly":null}"#)
            .unwrap();
    let result = resolved(&node);
    assert_eq!(result.boolean("allowManagedHooksOnly"), Some(false));
    assert!(result.get(&["allowManagedMcpServersOnly"]).is_none());
}

#[test]
fn disable_all_hooks_drops_invalid_values_instead_of_stopping_managed_hooks() {
    for value in [r#""true""#, r#""false""#, r#""bad""#, "12", "{}", "[]"] {
        let node = json::parse(&format!("{{\"disableAllHooks\":{value}}}")).unwrap();
        assert!(
            resolved(&node).get(&["disableAllHooks"]).is_none(),
            "{value}"
        );
    }
    let node = json::parse(r#"{"disableAllHooks":true}"#).unwrap();
    assert_eq!(resolved(&node).boolean("disableAllHooks"), Some(true));
}

#[test]
fn sandbox_boolean_repairs_preserve_the_startup_exception() {
    let node = json::parse(r#"{"sandbox":{"enabled":"bad","allowUnsandboxedCommands":"bad","failIfUnavailable":"bad","network":{"allowLocalBinding":"true"}}}"#).unwrap();
    let result = resolved(&node);
    assert_eq!(
        result.get(&["sandbox", "enabled"]).and_then(Value::boolean),
        Some(true)
    );
    assert_eq!(
        result
            .get(&["sandbox", "allowUnsandboxedCommands"])
            .and_then(Value::boolean),
        Some(false)
    );
    assert!(result.get(&["sandbox", "failIfUnavailable"]).is_none());
    assert_eq!(
        result
            .get(&["sandbox", "network", "allowLocalBinding"])
            .and_then(Value::boolean),
        Some(true)
    );
    let quoted = json::parse(r#"{"sandbox":{"failIfUnavailable":"true"}}"#).unwrap();
    assert_eq!(
        resolved(&quoted)
            .get(&["sandbox", "failIfUnavailable"])
            .and_then(Value::boolean),
        Some(true)
    );
}

#[test]
fn malformed_enums_use_documented_fallbacks_and_keep_their_original_node() {
    let node = json::parse(r#"{"availableModelsMatch":"bad","crossSessionInbound":true,"disableAutoMode":false,"permissions":{"defaultMode":"bad","disableBypassPermissionsMode":{}}}"#).unwrap();
    let result = resolved(&node);
    assert_eq!(result.text("availableModelsMatch"), Some("exact"));
    assert_eq!(result.text("crossSessionInbound"), Some("refuse"));
    assert_eq!(result.text("disableAutoMode"), Some("disable"));
    assert_eq!(
        result
            .get(&["permissions", "defaultMode"])
            .and_then(Value::text),
        Some("default")
    );
    let lock = result
        .get(&["permissions", "disableBypassPermissionsMode"])
        .unwrap();
    assert_eq!(lock.text(), Some("disable"));
    assert_eq!(lock.document.file, "managed");
    assert!(matches!(lock.node.value, Json::Object(_)));
}

#[test]
fn invalid_allowlists_become_empty_and_bad_entries_are_removed() {
    let node = json::parse(r#"{"allowedMcpServers":false,"availableModels":["first",42,"second"],"allowedProviders":["anthropic","unknown","bedrock",7],"httpHookAllowedEnvVars":["GOOD","1BAD",5],"allowedChannelPlugins":["tool@market",{"plugin":"ok","marketplace":"team"},{"plugin":"bad"}],"allowedHttpHookUrls":42}"#).unwrap();
    let result = resolved(&node);
    for key in ["allowedMcpServers", "allowedHttpHookUrls"] {
        let value = result.get(&[key]).unwrap();
        assert_eq!(value.shape(), Shape::List);
        assert!(value.items.is_empty());
        assert!(value.boolean().is_none());
    }
    assert_eq!(result.strings("availableModels"), ["first", "second"]);
    assert_eq!(result.strings("allowedProviders"), ["anthropic", "bedrock"]);
    assert_eq!(result.strings("httpHookAllowedEnvVars"), ["GOOD", "1BAD"]);
    assert_eq!(
        result.get(&["allowedChannelPlugins"]).unwrap().items.len(),
        2
    );
}

#[test]
fn invalid_denylists_are_dropped_and_valid_subset_is_kept() {
    let node = json::parse(r#"{"deniedMcpServers":true,"deniedModels":[false,"blocked"],"blockedMarketplaces":[{"source":"github","repo":"team/plugins"},{"source":"github"}]}"#).unwrap();
    let result = resolved(&node);
    assert!(result.get(&["deniedMcpServers"]).is_none());
    assert_eq!(result.strings("deniedModels"), ["blocked"]);
    assert_eq!(result.get(&["blockedMarketplaces"]).unwrap().items.len(), 1);
}

#[test]
fn mcp_list_entries_enforce_one_identifier_and_each_lists_name_shape() {
    let node = json::parse(r#"{"allowedMcpServers":[{"serverName":"plain"},{"serverName":"with space"},{"serverCommand":["node","server.js"]},{"serverCommand":[]},{"serverUrl":"https://example.test/*","serverName":"extra"}],"deniedMcpServers":[{"serverName":"claude.ai Slack"},{"serverName":" bad "},{"serverUrl":"https://example.test/*"}]}"#).unwrap();
    let result = resolved(&node);
    assert_eq!(result.get(&["allowedMcpServers"]).unwrap().items.len(), 2);
    assert_eq!(result.get(&["deniedMcpServers"]).unwrap().items.len(), 2);
}

#[test]
fn invalid_plugin_switches_do_not_hide_a_valid_lower_scope() {
    let admin = json::parse(
        r#"{"enabledPlugins":{"ok@market":true,"bad@market":"false","missing-market":true}}"#,
    )
    .unwrap();
    let user = json::parse(r#"{"enabledPlugins":{"bad@market":true}}"#).unwrap();
    let mut personal = document(&user);
    personal.file = "user";
    personal.key = "user";
    personal.source = Source::User;
    personal.managed = None;
    let result = resolve(vec![document(&admin), personal], None);
    let plugins = result.get(&["enabledPlugins"]).unwrap();
    assert_eq!(plugins.members.len(), 2);
    assert_eq!(plugins.get("bad@market").unwrap().document.file, "user");
    assert_eq!(
        plugins.get("bad@market").and_then(Value::boolean),
        Some(true)
    );
}

#[test]
fn invalid_plugin_surface_values_lock_every_surface_and_unknown_entries_lock_none() {
    let scalar = json::parse(r#"{"strictPluginOnlyCustomization":"bad"}"#).unwrap();
    assert_eq!(
        resolved(&scalar).boolean("strictPluginOnlyCustomization"),
        Some(true)
    );
    let list =
        json::parse(r#"{"strictPluginOnlyCustomization":["hooks","future",false]}"#).unwrap();
    assert_eq!(
        resolved(&list).strings("strictPluginOnlyCustomization"),
        ["hooks"]
    );
}

#[test]
fn broken_restrictions_withhold_only_their_own_sources_grants() {
    let node = json::parse(r#"{"permissions":{"deny":"bad","allow":["Bash(*)"],"additionalDirectories":["/tmp"]},"autoMode":{"soft_deny":["keep",false],"allow":["commands"],"environment":["safe"]},"sandbox":{"network":{"deniedDomains":["blocked.test",false],"allowedDomains":["allowed.test"]},"filesystem":{"denyRead":{},"allowRead":["/public"],"allowWrite":["/public"]}}}"#).unwrap();
    let result = resolved(&node);
    for path in [
        &["permissions", "allow"][..],
        &["permissions", "additionalDirectories"],
        &["autoMode", "allow"],
        &["autoMode", "environment"],
        &["sandbox", "network", "allowedDomains"],
        &["sandbox", "filesystem", "allowRead"],
        &["sandbox", "filesystem", "allowWrite"],
    ] {
        assert!(result.get(path).is_none(), "{path:?}");
    }
    assert_eq!(
        result.get(&["autoMode", "soft_deny"]).unwrap().items.len(),
        1
    );
    assert_eq!(
        result
            .get(&["sandbox", "network", "deniedDomains"])
            .unwrap()
            .items
            .len(),
        1
    );
}

#[test]
fn permission_list_entry_repairs_keep_grants_when_the_list_itself_is_readable() {
    let node = json::parse(r#"{"permissions":{"deny":[false,"Read(.env)"],"allow":["Read(*)"]}}"#)
        .unwrap();
    let result = resolved(&node);
    assert_eq!(result.get(&["permissions", "deny"]).unwrap().items.len(), 1);
    assert!(result.get(&["permissions", "allow"]).is_some());
}

#[test]
fn repaired_allowlist_containers_still_merge_with_lower_scope_entries() {
    let admin = json::parse(r#"{"allowedHttpHookUrls":42}"#).unwrap();
    let user = json::parse(r#"{"allowedHttpHookUrls":["https://user.test/*"]}"#).unwrap();
    let mut personal = document(&user);
    personal.source = Source::User;
    personal.managed = None;
    personal.file = "user";
    let result = resolve(vec![document(&admin), personal], None);
    let urls = result.get(&["allowedHttpHookUrls"]).unwrap();
    assert_eq!(urls.shape(), Shape::List);
    assert!(!urls.original);
    assert_eq!(
        result.strings("allowedHttpHookUrls"),
        ["https://user.test/*"]
    );
    assert_eq!(urls.items[0].document.file, "user");
}

#[test]
fn nonmanaged_sources_keep_their_original_types() {
    let node =
        json::parse(r#"{"disableRemoteControl":"invalid","disableAllHooks":"true"}"#).unwrap();
    let mut personal = document(&node);
    personal.source = Source::User;
    personal.managed = None;
    let result = resolve(vec![personal], None);
    assert!(result.boolean("disableRemoteControl").is_none());
    assert!(result.boolean("disableAllHooks").is_none());
    assert_eq!(result.text("disableAllHooks"), Some("true"));
}

#[test]
fn mcp_identity_checks_ignore_unknown_fields_and_keep_the_original_entry() {
    let node = json::parse(r#"{"allowedMcpServers":[{"serverName":"allowed","note":"retained"},{"serverCommand":["node","server.js"],"extra":false},{"note":"missing identity"},{"serverName":"double","serverUrl":"https://example.test"}],"deniedMcpServers":[{"serverName":"blocked","extra":{}}]}"#).unwrap();
    let result = resolved(&node);
    let allowed = result.get(&["allowedMcpServers"]).unwrap();
    assert_eq!(allowed.items.len(), 2);
    assert_eq!(
        allowed.items[0].get("note").and_then(Value::text),
        Some("retained")
    );
    assert_eq!(result.get(&["deniedMcpServers"]).unwrap().items.len(), 1);
}

#[test]
fn false_attribution_remains_a_valid_managed_value() {
    let node = json::parse(r#"{"attribution":false}"#).unwrap();
    let result = resolved(&node);
    let attribution = result.get(&["attribution"]).unwrap();
    assert_eq!(attribution.boolean(), Some(false));
    assert_eq!(attribution.document.file, "managed");
    assert!(attribution.normalized.is_none());
}
