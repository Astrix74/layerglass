//! Settings, providers, and MCP servers.
use super::*;

#[test]
fn settings_are_listed_with_their_category_and_safe_values() {
    let f = Fixture::new();
    let c = with_config(
        &f,
        "{gateway:{mode:'local',port:8000,auth:{mode:'token',token:'private-token'}},\
          tools:{profile:'coding',deny:['browser']},session:{scope:'global'},\
          hooks:{token:'private-token'},channels:{telegram:{botToken:'private-token'}},\
          meta:{lastTouchedVersion:'2026.12.19'},cron:{enabled:false}}",
    );
    for (name, category, value) in [
        ("gateway.mode", "Gateway", Some("local")),
        ("gateway.port", "Gateway", Some("8000")),
        ("gateway.auth.mode", "Gateway", None),
        ("gateway.auth.token", "Gateway", None),
        ("tools.profile", "Permissions", Some("coding")),
        ("tools.deny", "Permissions", None),
        ("session.scope", "Settings", Some("global")),
        ("cron.enabled", "Settings", Some("false")),
        ("channels.telegram", "Settings", None),
        ("meta.lastTouchedVersion", "Settings", Some("2026.12.19")),
    ] {
        let fact = fact(&c, CONFIG, name);
        assert_eq!(fact.category.key(), category, "{name}");
        if let Some(expected) = value {
            assert_eq!(setting(&c, CONFIG, name).text, expected, "{name}");
        }
        assert_eq!(fact.state.key(), "Selected", "{name}");
    }
    assert!(!format!("{:?}", c.scan.report()).contains("private-token"));
}

#[test]
fn sections_behind_a_closed_switch_do_not_apply() {
    let f = Fixture::new();
    let c = with_config(
        &f,
        "{hooks:{path:'/in',mappings:[]},plugins:{enabled:false,allow:['a']}}",
    );
    // Webhooks are off by default and have no effect if the switch is omitted.
    assert_eq!(
        result(&c, CONFIG, "hooks.mappings"),
        ("Disabled", "Switched off", None)
    );
    let allow = result(&c, CONFIG, "plugins.allow");
    assert_eq!((allow.0, allow.1), ("Disabled", "Switched off"));
    assert_eq!(result(&c, CONFIG, "plugins.enabled"), HERE);
    let c = with_config(&f, "{hooks:{enabled:true,path:'/in'}}");
    assert_eq!(result(&c, CONFIG, "hooks.path"), HERE);
}

#[test]
fn a_default_replaced_by_every_agent_is_overridden() {
    let f = Fixture::new();
    let text = |second: &str| {
        format!(
            "{{agents:{{ownership:'explicit',defaults:{{model:'a/base'}},\
             entries:{{one:{{model:{{primary:'a/one'}}}},two:{second}}}}}}}"
        )
    };
    let c = with_config(&f, &text("{model:'a/two'}"));
    assert_eq!(
        fact(&c, CONFIG, "agents.defaults.model").state.key(),
        "Overridden"
    );
    assert!(
        fact(&c, CONFIG, "one")
            .fields
            .iter()
            .any(|field| field.name == "model")
    );
    // Some agents still use the default.
    let c = with_config(&f, &text("{}"));
    let model = fact(&c, CONFIG, "agents.defaults.model");
    assert_eq!(
        (
            model.state.key(),
            setting(&c, CONFIG, "agents.defaults.model").text.as_str()
        ),
        ("Selected", "a/base")
    );
    assert_eq!(model.category.key(), "Models");
}

#[test]
fn servers_without_a_connection_are_skipped_individually() {
    let f = Fixture::new();
    let c = with_config(
        &f,
        "{mcp:{servers:{local:{command:'run'},\
          web:{url:'https://example.org'},off:{command:'run',enabled:false},none:{}}}}",
    );
    use layerglass_core::model::declaration::Content;
    assert_eq!(result(&c, CONFIG, "local"), HERE);
    assert_eq!(result(&c, CONFIG, "web"), HERE);
    let Some(Content::Server(local)) = &fact(&c, CONFIG, "local").content else {
        panic!()
    };
    assert_eq!(local.command.as_deref(), Some("run"));
    let Some(Content::Server(web)) = &fact(&c, CONFIG, "web").content else {
        panic!()
    };
    assert_eq!(web.url.as_deref(), Some("https://example.org"));
    assert_eq!(
        result(&c, CONFIG, "off"),
        ("Disabled", "Declared here", None)
    );
    // Skip only the server without a connection method. The others work as usual.
    assert_eq!(
        result(&c, CONFIG, "none"),
        ("Invalid", "Missing connection", None)
    );
}

#[test]
fn a_server_with_a_retired_or_wrong_key_refuses_the_configuration() {
    for server in [
        "{command:'run',\ndisabled:true}",
        "{command:'run',\ntimeout:10}",
        "{command:'run',\ncodex:{default_tools_approval_mode:'auto'}}",
        "{\nurl:'example.org'}",
        "{url:'https://example.org',\ntransport:'stdio'}",
        "{url:'https://example.org',\ntransport:'http'}",
        "{command:'run',\nconnectionTimeoutMs:0}",
    ] {
        let f = Fixture::new();
        let c = with_config(
            &f,
            &format!("{{mcp:{{servers:{{ok:{{command:'run'}},bad:{server}}}}}}}"),
        );
        assert_eq!(result(&c, CONFIG, "bad").0, "Invalid", "{server}");
        // Point to the invalid key rather than the server name.
        assert_eq!(line(&c, CONFIG, "bad"), Some(2), "{server}");
        assert_eq!(
            fact(&c, CONFIG, "ok").reason.key(),
            "Invalid sibling",
            "{server}"
        );
    }
}

#[test]
fn a_custom_provider_needs_an_address_and_models() {
    let f = Fixture::new();
    let c = with_config(
        &f,
        "{models:{providers:{openai:{apiKey:'private-key'},\
          team:{baseUrl:'https://example.org',api:'openai-completions',models:[{id:'m',name:'M'}]}}}}",
    );
    assert_eq!(result(&c, CONFIG, "models.providers.openai"), HERE);
    assert_eq!(result(&c, CONFIG, "models.providers.team"), HERE);
    assert_eq!(
        fact(&c, CONFIG, "models.providers.team")
            .fields
            .iter()
            .find(|x| x.name == "api")
            .unwrap()
            .value
            .text,
        "openai-completions"
    );
    assert!(!format!("{:?}", c.scan.report()).contains("private-key"));
    let c = with_config(
        &f,
        "{models:{providers:{team:{baseUrl:'https://example.org'}}}}",
    );
    assert_eq!(
        fact(&c, CONFIG, "models.providers.team").state.key(),
        "Invalid"
    );
}

#[test]
fn included_and_direct_settings_share_the_documented_key() {
    use layerglass_core::model::declaration::Content;
    let f = Fixture::new();
    f.home(".openclaw/choices.json", "{mode:'token'}");
    let c = with_config(
        &f,
        "{gateway:{auth:{$include:'choices.json',mode:'password'}}}",
    );
    for path in [CONFIG, "~/.openclaw/choices.json"] {
        let Some(Content::Setting(setting)) = &fact(&c, path, "gateway.auth.mode").content else {
            panic!("{path}")
        };
        assert_eq!(setting.doc_key.as_deref(), Some("gateway.auth.mode"));
    }
}

#[test]
fn settings_do_not_create_extra_skills_agents_plugins_or_hooks() {
    let f = Fixture::new();
    let c = with_config(
        &f,
        "{agents:{entries:{sam:{skills:[],model:'x',tools:{}}}},plugins:{entries:{demo:{}}},skills:{entries:{demo:{}}},hooks:{internal:{entries:{demo:{}}}}}",
    );
    for key in [
        "plugins.entries.demo",
        "skills.entries.demo",
        "hooks.internal.entries.demo",
    ] {
        assert_eq!(fact(&c, CONFIG, key).category.key(), "Settings");
    }
    assert_eq!(c.listed("Agents"), [(CONFIG, "sam")]);
    for category in ["Plugins", "Skills", "Hooks"] {
        assert!(c.listed(category).is_empty());
    }
    assert!(
        c.items
            .iter()
            .all(|i| !i.name.starts_with("agents.entries."))
    );
    assert!(
        fact(&c, CONFIG, "sam")
            .fields
            .iter()
            .any(|f| f.name == "model")
    );
}

#[test]
fn ignored_and_runtime_settings_and_a_legacy_override_explain_the_result() {
    let f = Fixture::new();
    let c = with_config(
        &f,
        "{session:{mainKey:'old'},tts:{enabled:true,auto:'off'},gateway:{mode:'${MODE}'},unknown:1}",
    );
    assert_eq!(
        result(&c, CONFIG, "session.mainKey"),
        ("Disabled", "Not read", None)
    );
    assert_eq!(
        result(&c, CONFIG, "tts.enabled"),
        ("Overridden", "Higher priority", Some(CONFIG))
    );
    assert_eq!(
        result(&c, CONFIG, "gateway.mode"),
        ("Unconfirmed", "Runtime required", None)
    );
    assert_eq!(
        result(&c, CONFIG, "unknown"),
        ("Declared", "Loading not checked", None)
    );
}

#[test]
fn node_servers_use_their_own_names_and_mcp_rules() {
    let f = Fixture::new();
    let c = with_config(&f, "{nodeHost:{mcp:{servers:{docs:{command:'run'}}}}}");
    assert_eq!(result(&c, CONFIG, "docs"), HERE);
    assert!(
        !c.listed("Settings")
            .iter()
            .any(|(_, name)| *name == "nodeHost.mcp")
    );
    for text in [
        "' docs ':{command:'run'}",
        "docs:{url:'bad'}",
        "docs:{command:'run',codex:{agents:['_invalid']}}",
        "docs:{url:'https://example.org',oauth:{clientMetadataUrl:'http://example.org/test'}}",
    ] {
        let c = with_config(
            &f,
            &format!("{{nodeHost:{{mcp:{{servers:{{{text}}}}}}},gateway:{{port:1234}}}}"),
        );
        assert_eq!(
            result(&c, CONFIG, "gateway.port").1,
            "Invalid sibling",
            "{text}"
        );
    }
}

#[test]
fn external_hook_token_is_a_gateway_diagnostic_only() {
    let f = Fixture::new();
    for token in ["", ",token:'  '"] {
        let c = with_config(
            &f,
            &format!("{{hooks:{{enabled:true{token}}},gateway:{{port:1234}}}}"),
        );
        assert_eq!(
            state(&c, CONFIG, "hooks.enabled"),
            "Invalid / Invalid declaration"
        );
        assert_eq!(result(&c, CONFIG, "gateway.port"), HERE);
    }
    f.home(".openclaw/token.json", "'test'");
    for token in ["'test'", "'${WEB_TOKEN}'", "{$include:'token.json'}"] {
        let c = with_config(&f, &format!("{{hooks:{{enabled:true,token:{token}}}}}"));
        assert_eq!(result(&c, CONFIG, "hooks.enabled"), HERE);
    }
    assert_eq!(
        result(
            &with_config(&f, "{hooks:{enabled:false}}"),
            CONFIG,
            "hooks.enabled"
        ),
        HERE
    );
}
