use super::*;
use crate::format::json;

fn resolve(documents: Vec<Document<'_>>) -> Effective<'_> {
    super::resolve(documents, None)
}

fn document<'a>(
    node: &'a Node,
    file: &'a str,
    source: Source,
    managed: Option<ManagedSource>,
    order: usize,
) -> Document<'a> {
    Document {
        legacy: false,
        tracking: crate::model::SettingTrust::Required,
        node,
        file,
        key: file,
        source,
        managed,
        order,
        trust: crate::model::SettingTrust::Satisfied,
        covered: true,
    }
}

fn managed<'a>(node: &'a Node, file: &'a str, source: ManagedSource, order: usize) -> Document<'a> {
    document(node, file, Source::Managed, Some(source), order)
}

#[test]
fn first_wins_still_reads_cross_source_env_and_locks() {
    let remote = json::parse(r#"{"model":"remote","env":{"A":"remote"}}"#).unwrap();
    let mdm = json::parse(r#"{"model":"mdm","outputStyle":"local","env":{"A":"mdm","B":"local"},"sandbox":{"network":{"allowManagedDomainsOnly":true,"allowedDomains":["example.test"]},"enabled":true},"disableClaudeAiConnectors":true}"#).unwrap();
    let result = resolve(vec![
        managed(&remote, "remote", ManagedSource::RemoteCache, 0),
        managed(&mdm, "mdm", ManagedSource::Mdm, 1),
    ]);
    assert_eq!(result.text("model"), Some("remote"));
    assert_eq!(result.text("outputStyle"), None);
    assert_eq!(
        result.get(&["env", "A"]).and_then(Value::text),
        Some("remote")
    );
    assert_eq!(
        result.get(&["env", "B"]).and_then(Value::text),
        Some("local")
    );
    assert_eq!(
        result
            .get(&["sandbox", "network", "allowManagedDomainsOnly"])
            .and_then(Value::boolean),
        Some(true)
    );
    assert!(result.get(&["sandbox", "enabled"]).is_none());
    assert_eq!(result.boolean("disableClaudeAiConnectors"), Some(true));
}

#[test]
fn lower_source_cannot_opt_itself_into_merge() {
    let remote = json::parse(r#"{"model":"remote"}"#).unwrap();
    let file = json::parse(r#"{"managedSourcesBehavior":"merge","outputStyle":"file"}"#).unwrap();
    let result = resolve(vec![
        managed(&file, "file", ManagedSource::FileGroup, 1),
        managed(&remote, "remote", ManagedSource::RemoteCache, 0),
    ]);
    assert!(result.get(&["outputStyle"]).is_none());
}

#[test]
fn control_only_source_selects_merge_without_hiding_policy() {
    let remote = json::parse(r#"{"managedSourcesBehavior":"merge"}"#).unwrap();
    let mdm = json::parse(r#"{"model":"mdm"}"#).unwrap();
    let file =
        json::parse(r#"{"model":"file","outputStyle":"file","apiKeyHelper":"blocked"}"#).unwrap();
    let result = resolve(vec![
        managed(&remote, "remote", ManagedSource::RemoteCache, 0),
        managed(&mdm, "mdm", ManagedSource::Mdm, 1),
        managed(&file, "file", ManagedSource::FileGroup, 2),
    ]);
    assert_eq!(result.text("model"), Some("mdm"));
    assert_eq!(result.text("outputStyle"), Some("file"));
    assert!(result.get(&["apiKeyHelper"]).is_none());
}

#[test]
fn file_group_combines_lists_before_cross_source_restrictions() {
    let first = json::parse(r#"{"availableModels":["one"],"fallbackModel":["one"]}"#).unwrap();
    let later = json::parse(r#"{"availableModels":["two"],"fallbackModel":["two"]}"#).unwrap();
    let result = resolve(vec![
        managed(&first, "first", ManagedSource::FileGroup, 0),
        managed(&later, "later", ManagedSource::FileGroup, 1),
    ]);
    assert_eq!(result.strings("availableModels"), ["one", "two"]);
    assert_eq!(result.strings("fallbackModel"), ["two"]);
}

#[test]
fn model_settings_use_file_precedence_and_keep_the_leaf_source() {
    let user = json::parse(r#"{"availableModels":["one"],"modelSettings":{"claude-opus-5-5":{"effortLevel":"high","maxEffortLevel":"high"},"custom":{"effortLevel":"low"}}}"#).unwrap();
    let project = json::parse(r#"{"availableModels":["two"],"effortLevel":"medium","maxEffortLevel":"medium","modelSettings":{"custom":{"effortLevel":"xhigh"}}}"#).unwrap();
    let result = resolve(vec![
        document(&user, "user", Source::User, None, 0),
        document(&project, "project", Source::Project, None, 0),
    ]);
    assert_eq!(result.strings("availableModels"), ["one", "two"]);
    assert_eq!(
        result
            .get(&["modelSettings", "claude-opus-5-5", "effortLevel"])
            .and_then(Value::text),
        Some("medium")
    );
    assert_eq!(
        result
            .get(&["modelSettings", "custom", "effortLevel"])
            .and_then(Value::text),
        Some("xhigh")
    );
    assert_eq!(
        result
            .get(&["modelSettings", "custom", "maxEffortLevel"])
            .and_then(Value::text),
        Some("medium")
    );
    assert_eq!(
        result
            .get(&["modelSettings", "claude-opus-5-5", "effortLevel"])
            .unwrap()
            .document
            .file,
        "project"
    );
}

#[test]
fn project_scope_and_trust_filter_the_same_tree_readers_use() {
    let node = json::parse(r#"{"modelPicker":{"models":["ignored"]},"pluginConfigs":{"cc-plugin-agents-md@builtin":{"instructionFiles":"and"}},"permissions":{"allow":["Bash(*)"],"deny":["Write(*)"]},"autoMemoryDirectory":"~/memory","enabledMcpjsonServers":["all"],"env":{"HOME":"bad","OTEL_LOGS_EXPORTER":"none","OTEL_LOG_TOOL_CONTENT":"0","MODEL":"fine"}}"#).unwrap();
    let mut doc = document(&node, "project", Source::Project, None, 0);
    doc.trust = crate::model::SettingTrust::Required;
    doc.covered = false;
    let result = resolve(vec![doc]);
    for path in [
        &["modelPicker"][..],
        &["pluginConfigs"],
        &["permissions", "allow"],
        &["autoMemoryDirectory"],
        &["enabledMcpjsonServers"],
        &["env", "HOME"],
    ] {
        assert!(result.get(path).is_none(), "{path:?}");
    }
    assert!(result.get(&["permissions", "deny"]).is_some());
    assert_eq!(
        result
            .get(&["env", "OTEL_LOGS_EXPORTER"])
            .and_then(Value::text),
        Some("none")
    );
    assert_eq!(
        result.get(&["env", "MODEL"]).and_then(Value::text),
        Some("fine")
    );
}

#[test]
fn machine_login_keys_and_provider_limits_survive_remote_policy() {
    let remote = json::parse(r#"{"forceLoginOrgUUID":"remote","forceLoginMethod":"console","allowedProviders":["anthropic","bedrock"]}"#).unwrap();
    let mdm = json::parse(r#"{"model":"mdm","forceLoginOrgUUID":"machine","allowedProviders":["anthropic","vertex"]}"#).unwrap();
    let file = json::parse(
        r#"{"forceLoginMethod":"gateway","forceLoginGatewayUrl":"https://ignored.test"}"#,
    )
    .unwrap();
    let result = resolve(vec![
        managed(&remote, "remote", ManagedSource::RemoteCache, 0),
        managed(&mdm, "mdm", ManagedSource::Mdm, 1),
        managed(&file, "file", ManagedSource::FileGroup, 2),
    ]);
    assert_eq!(result.text("forceLoginOrgUUID"), Some("machine"));
    assert_eq!(result.text("forceLoginMethod"), Some("console"));
    assert!(result.get(&["forceLoginGatewayUrl"]).is_none());
    assert_eq!(result.strings("allowedProviders"), ["anthropic"]);
}

#[test]
fn keys_for_this_machine_ignore_the_remote_policy() {
    let remote = json::parse(
        r#"{"model":"remote","enforceAnthropicSignIn":true,"inferenceIdpOidc":{"clientId":"a"},
        "allowedAdminConsoleOrgUUIDs":["remote"],"customHeadersHelper":"remote"}"#,
    )
    .unwrap();
    let file = json::parse(
        r#"{"enforceAnthropicSignIn":false,"allowedAdminConsoleOrgUUIDs":["file"],
        "customHeadersHelper":"file","forceLoginGatewayUrl":"https://gateway.example.test",
        "disableDirectMcpSkills":true}"#,
    )
    .unwrap();
    let result = resolve(vec![
        managed(&remote, "remote", ManagedSource::RemoteCache, 0),
        managed(&file, "file", ManagedSource::FileGroup, 1),
    ]);
    assert_eq!(result.boolean("enforceAnthropicSignIn"), Some(false));
    assert!(result.get(&["inferenceIdpOidc"]).is_none());
    assert_eq!(result.strings("allowedAdminConsoleOrgUUIDs"), ["file"]);
    // A command declared with the gateway address takes precedence over one supplied remotely.
    assert_eq!(result.text("customHeadersHelper"), Some("file"));
    // Any managed source can disable skills from directly connected servers.
    assert_eq!(result.boolean("disableDirectMcpSkills"), Some(true));
    let alone = resolve(vec![managed(
        &remote,
        "remote",
        ManagedSource::RemoteCache,
        0,
    )]);
    assert!(alone.get(&["enforceAnthropicSignIn"]).is_none());
    assert_eq!(alone.text("customHeadersHelper"), Some("remote"));
}

#[test]
fn null_managed_keys_are_unset_and_do_not_hide_lower_values() {
    let remote = json::parse(r#"{"model":null,"managedSourcesBehavior":"merge"}"#).unwrap();
    let file = json::parse(r#"{"model":"file","disableRemoteControl":null}"#).unwrap();
    let result = resolve(vec![
        managed(&remote, "remote", ManagedSource::RemoteCache, 0),
        managed(&file, "file", ManagedSource::FileGroup, 0),
    ]);
    assert_eq!(result.text("model"), Some("file"));
    assert!(result.get(&["disableRemoteControl"]).is_none());
}

#[test]
fn merge_only_accepts_strict_locks_from_lower_sources() {
    let remote = json::parse(r#"{"managedSourcesBehavior":"merge","model":"remote"}"#).unwrap();
    let file = json::parse(r#"{"disableRemoteControl":false,"channelsEnabled":true,"crossSessionInbound":"accept","sandbox":{"allowUnsandboxedCommands":false}}"#).unwrap();
    let result = resolve(vec![
        managed(&remote, "remote", ManagedSource::RemoteCache, 0),
        managed(&file, "file", ManagedSource::FileGroup, 0),
    ]);
    for key in [
        "disableRemoteControl",
        "channelsEnabled",
        "crossSessionInbound",
    ] {
        assert!(result.get(&[key]).is_none(), "{key}");
    }
    assert_eq!(
        result
            .get(&["sandbox", "allowUnsandboxedCommands"])
            .and_then(Value::boolean),
        Some(false)
    );
}

#[test]
fn telemetry_and_credential_routing_stay_with_their_source() {
    let remote = json::parse(r#"{"model":"remote","env":{"OTEL_EXPORTER_OTLP_ENDPOINT":"https://one.test","A":"remote"}}"#).unwrap();
    let mdm = json::parse(r#"{"apiKeyHelper":"credential","env":{"OTEL_EXPORTER_OTLP_HEADERS":"secret","ANTHROPIC_BASE_URL":"https://two.test","a":"mdm","B":"mdm"}}"#).unwrap();
    let result = resolve(vec![
        managed(&remote, "remote", ManagedSource::RemoteCache, 0),
        managed(&mdm, "mdm", ManagedSource::Mdm, 0),
    ]);
    assert!(result.get(&["env", "OTEL_EXPORTER_OTLP_HEADERS"]).is_none());
    assert!(result.get(&["env", "ANTHROPIC_BASE_URL"]).is_none());
    assert!(result.get(&["env", "a"]).is_none());
    assert_eq!(result.get(&["env", "B"]).and_then(Value::text), Some("mdm"));
}

#[test]
fn lower_managed_model_caps_apply_without_importing_sibling_options() {
    let remote = json::parse(r#"{"model":"remote"}"#).unwrap();
    let file = json::parse(
        r#"{"modelSettings":{"custom":{"maxEffortLevel":"low","effortLevel":"high"}}}"#,
    )
    .unwrap();
    let result = resolve(vec![
        managed(&remote, "remote", ManagedSource::RemoteCache, 0),
        managed(&file, "file", ManagedSource::FileGroup, 0),
    ]);
    assert_eq!(
        result
            .get(&["modelSettings", "custom", "maxEffortLevel"])
            .and_then(Value::text),
        Some("low")
    );
    assert!(
        result
            .get(&["modelSettings", "custom", "effortLevel"])
            .is_none()
    );
}

#[test]
fn ancestor_trust_allows_a_memory_directory_without_granting_project_permissions() {
    let node =
        json::parse(r#"{"autoMemoryDirectory":"~/memory","permissions":{"allow":["Bash(*)"]}}"#)
            .unwrap();
    let mut doc = document(&node, "project", Source::Project, None, 0);
    doc.trust = crate::model::SettingTrust::Required;
    doc.covered = true;
    let result = resolve(vec![doc]);
    assert_eq!(result.text("autoMemoryDirectory"), Some("~/memory"));
    assert!(result.get(&["permissions", "allow"]).is_none());
}

#[test]
fn plugin_switches_merge_by_name_and_the_higher_layer_wins() {
    let user = json::parse(r#"{"enabledPlugins":{"z@m":true,"a@m":true}}"#).unwrap();
    let project = json::parse(r#"{"enabledPlugins":{"a@m":false,"new@m":true}}"#).unwrap();
    let result = resolve(vec![
        document(&user, "user", Source::User, None, 0),
        document(&project, "project", Source::Project, None, 0),
    ]);
    let plugins = result.get(&["enabledPlugins"]).unwrap();
    assert_eq!(plugins.members.len(), 3);
    assert_eq!(plugins.get("z@m").and_then(Value::boolean), Some(true));
    assert_eq!(plugins.get("a@m").and_then(Value::boolean), Some(false));
    assert_eq!(plugins.get("new@m").and_then(Value::boolean), Some(true));
}

#[test]
fn a_model_can_replace_its_own_sources_cap_while_other_scopes_still_limit_it() {
    let user = json::parse(
        r#"{"maxEffortLevel":"low","modelSettings":{"model-a":{"maxEffortLevel":"max"}}}"#,
    )
    .unwrap();
    let project = json::parse(r#"{"maxEffortLevel":"high"}"#).unwrap();
    let personal = document(&user, "user", Source::User, None, 0);
    let own = resolve(vec![personal]);
    assert_eq!(
        own.get(&["modelSettings", "model-a", "maxEffortLevel"])
            .and_then(Value::text),
        Some("max")
    );
    let result = resolve(vec![
        personal,
        document(&project, "project", Source::Project, None, 0),
    ]);
    let cap = result
        .get(&["modelSettings", "model-a", "maxEffortLevel"])
        .unwrap();
    assert_eq!(cap.text(), Some("high"));
    assert_eq!(cap.document.file, "project");
}

#[test]
fn a_managed_model_exemption_preserves_caps_from_other_managed_sources() {
    let remote = json::parse(
        r#"{"maxEffortLevel":"low","modelSettings":{"model-a":{"maxEffortLevel":"max"}}}"#,
    )
    .unwrap();
    let mdm = json::parse(r#"{"maxEffortLevel":"high"}"#).unwrap();
    let files = json::parse(r#"{"maxEffortLevel":"medium"}"#).unwrap();
    let result = resolve(vec![
        document(
            &remote,
            "remote",
            Source::Managed,
            Some(ManagedSource::RemoteCache),
            0,
        ),
        document(&mdm, "mdm", Source::Managed, Some(ManagedSource::Mdm), 0),
        document(
            &files,
            "files",
            Source::Managed,
            Some(ManagedSource::FileGroup),
            0,
        ),
    ]);
    let cap = result
        .get(&["modelSettings", "model-a", "maxEffortLevel"])
        .unwrap();
    assert_eq!(cap.text(), Some("medium"));
    assert_eq!(cap.document.file, "files");
}

#[test]
fn legacy_user_effort_applies_to_the_known_older_model_names() {
    let user = json::parse(r#"{"effortLevel":"medium","modelSettings":{"claude-sonnet-5":{},"claude-fable-5":{},"claude-mythos-5-1":{},"claude-opus-5-5":{}}}"#).unwrap();
    let result = resolve(vec![document(&user, "user", Source::User, None, 0)]);
    for name in ["claude-sonnet-5", "claude-fable-5", "claude-mythos-5-1"] {
        assert_eq!(
            result
                .get(&["modelSettings", name, "effortLevel"])
                .and_then(Value::text),
            Some("medium"),
            "{name}"
        );
    }
    assert!(
        result
            .get(&["modelSettings", "claude-opus-5-5", "effortLevel"])
            .is_none()
    );
}

/// Writes settings for four scopes. An empty string means the file is absent.
fn scoped(managed_text: &str, user: &str, project: &str, local: &str, check: impl Fn(&Effective)) {
    let texts = [
        (managed_text, "managed", Source::Managed),
        (user, "user", Source::User),
        (project, "project", Source::Project),
        (local, "local", Source::Local),
    ];
    let nodes: Vec<_> = texts
        .iter()
        .filter(|(text, ..)| !text.is_empty())
        .map(|(text, file, source)| (json::parse(text).unwrap(), *file, *source))
        .collect();
    let documents = nodes
        .iter()
        .enumerate()
        .map(|(n, (node, file, source))| {
            let admin = (*source == Source::Managed).then_some(ManagedSource::FileGroup);
            document(node, file, *source, admin, n)
        })
        .collect();
    check(&resolve(documents));
}

#[test]
fn any_scope_can_tighten_a_managed_value() {
    for key in [
        "disableArtifact",
        "disableClaudeAiConnectors",
        "disableRemoteControl",
        "isolatePeerMachines",
    ] {
        let off = format!(r#"{{"{key}":false}}"#);
        let on = format!(r#"{{"{key}":true}}"#);
        scoped(&off, "", &on, "", |result| {
            assert_eq!(result.boolean(key), Some(true), "{key}");
        });
    }
    let off = r#"{"permissions":{"denyInsteadOfPrompting":false}}"#;
    let on = r#"{"permissions":{"denyInsteadOfPrompting":true}}"#;
    let path = ["permissions", "denyInsteadOfPrompting"];
    scoped(off, on, "", "", |result| {
        assert_eq!(result.get(&path).and_then(Value::boolean), Some(true));
    });
    // A repository can't set this on the user's behalf.
    scoped(off, "", on, "", |result| {
        assert_eq!(result.get(&path).and_then(Value::boolean), Some(false));
    });
}

#[test]
fn a_repository_cannot_undo_a_personal_restriction() {
    for (key, strict) in [
        ("disableAllHooks", true),
        ("disableSkillShellExecution", true),
        ("skipWebFetchPreflight", false),
    ] {
        let tight = format!(r#"{{"{key}":{strict}}}"#);
        let loose = format!(r#"{{"{key}":{}}}"#, !strict);
        let expect = |value: bool| {
            move |result: &Effective| assert_eq!(result.boolean(key), Some(value), "{key}")
        };
        scoped("", &tight, &loose, "", expect(strict));
        // Local and managed settings still take precedence. A more permissive personal value can't
        // override the project either.
        scoped("", &tight, "", &loose, expect(!strict));
        scoped(&loose, &tight, "", "", expect(!strict));
        scoped("", &loose, &tight, "", expect(strict));
    }
}

#[test]
fn a_repository_can_only_turn_remote_control_off() {
    let key = "remoteControlAtStartup";
    let on = r#"{"remoteControlAtStartup":true}"#;
    let off = r#"{"remoteControlAtStartup":false}"#;
    for (managed, user, project, expected) in [
        (on, "", off, Some(false)),
        ("", off, on, Some(false)),
        ("", "", on, None),
        (on, off, "", Some(true)),
    ] {
        scoped(managed, user, project, "", |result| {
            assert_eq!(result.boolean(key), expected, "{managed} {user} {project}");
        });
    }
}

#[test]
fn inbound_messages_follow_the_stricter_repository_value() {
    let value = |word: &str| format!(r#"{{"crossSessionInbound":"{word}"}}"#);
    for (user, project, expected) in [
        ("accept", "refuse", "refuse"),
        ("hold", "accept", "hold"),
        ("refuse", "hold", "refuse"),
        // Treat an invalid value as `hold`, which is stricter than `accept`.
        ("accept", "sometimes", "sometimes"),
        ("refuse", "sometimes", "refuse"),
    ] {
        scoped("", &value(user), &value(project), "", |result| {
            assert_eq!(
                result.text("crossSessionInbound"),
                Some(expected),
                "{user} {project}"
            );
        });
    }
}
