//! The main configuration and its separate files.
use super::*;

#[test]
fn an_include_is_merged_before_the_keys_beside_it() {
    let f = Fixture::new();
    f.home(
        ".openclaw/a.json5",
        "{url:'https://example.org',headers:{Authorization:'private-key'},requestTimeoutMs:100}",
    );
    f.home(".openclaw/b.json5", "{requestTimeoutMs:500,enabled:true}");
    let c = with_config(
        &f,
        "{mcp:{servers:{docs:{$include:['a.json5','b.json5'],enabled:false}}}}",
    );
    assert!(!c.incomplete);
    // Three sources combine into one server. The last `enabled` value takes precedence.
    assert_eq!(
        result(&c, CONFIG, "docs"),
        ("Disabled", "Merged", Some("~/.openclaw/b.json5"))
    );
    for part in ["~/.openclaw/a.json5", "~/.openclaw/b.json5"] {
        assert_eq!(
            result(&c, part, "docs"),
            (
                "Disabled",
                "Merged",
                Some(if part.ends_with("a.json5") {
                    "~/.openclaw/b.json5"
                } else {
                    CONFIG
                })
            )
        );
    }
    assert!(!format!("{:?}", c.scan.report()).contains("private-key"));
}

#[test]
fn a_single_include_replaces_its_place_and_lists_are_joined() {
    let f = Fixture::new();
    f.home(".openclaw/servers.json", r#"{"docs":{"command":"docs"}}"#);
    f.home(".openclaw/base.json", r#"{"plugins":{"deny":["one"]}}"#);
    for name in ["one", "two"] {
        let dir = format!(".openclaw/extensions/{name}");
        let manifest = format!(r#"{{"id":"{name}","configSchema":{{}}}}"#);
        f.home(&format!("{dir}/openclaw.plugin.json"), &manifest);
        f.home(&format!("{dir}/index.js"), "");
    }
    let c = with_config(
        &f,
        "{$include:'base.json',mcp:{servers:{$include:'./servers.json'}},plugins:{deny:['two']}}",
    );
    assert!(!c.incomplete);
    let docs = fact(&c, "~/.openclaw/servers.json", "docs");
    assert_eq!(docs.state.key(), "Selected");
    // The two lists concatenate, so both plugins are denied.
    for name in ["one", "two"] {
        let path = format!("~/.openclaw/extensions/{name}/openclaw.plugin.json");
        assert_eq!(
            result(&c, &path, name),
            ("Disabled", "Switched off", Some(CONFIG))
        );
    }
}

#[test]
fn a_later_scalar_replaces_the_earlier_one() {
    let f = Fixture::new();
    f.home(".openclaw/base.json", r#"{"gateway":{"port":9000}}"#);
    let c = with_config(&f, "{\n$include:'base.json',\ngateway:{port:8000}\n}");
    assert_eq!(
        result(&c, CONFIG, "gateway.port"),
        ("Selected", "Higher priority", Some("~/.openclaw/base.json"))
    );
    assert_eq!(setting(&c, CONFIG, "gateway.port").text, "8000");
    assert_eq!(line(&c, CONFIG, "gateway.port"), Some(3));
    assert_eq!(
        result(&c, "~/.openclaw/base.json", "gateway.port"),
        ("Overridden", "Higher priority", Some(CONFIG))
    );
}

#[test]
fn a_broken_include_refuses_the_whole_configuration() {
    for (include, files) in [
        // The file is missing.
        ("'missing.json'", &[][..]),
        // The files reference each other.
        (
            "'a.json'",
            &[
                ("a.json", "{$include:'b.json'}"),
                ("b.json", "{$include:'a.json'}"),
            ],
        ),
        // The value has the wrong type.
        ("['a.json',1]", &[("a.json", "{}")]),
        // `~` is a literal directory name and doesn't expand.
        ("'~/.openclaw/a.json'", &[("a.json", "{}")]),
    ] {
        let f = Fixture::new();
        for (name, text) in files {
            f.home(&format!(".openclaw/{name}"), text);
        }
        f.home(".openclaw/skills/demo/SKILL.md", &named("demo"));
        let c = with_config(
            &f,
            &format!("{{logging:{{$include:{include}}},gateway:{{port:1}}}}"),
        );
        let failed = c
            .items
            .iter()
            .find(|item| {
                item.name.ends_with("$include") && declaration(item).state.key() == "Invalid"
            })
            .unwrap_or_else(|| panic!("no explanation for {include}"));
        assert_eq!(declaration(failed).state.key(), "Invalid", "{include}");
        let port = result(&c, CONFIG, "gateway.port");
        assert_eq!(
            (port.0, port.1),
            ("Disabled", "Invalid sibling"),
            "{include}"
        );
        let skill = result(&c, "~/.openclaw/skills/demo/SKILL.md", "demo");
        assert_eq!(
            (skill.0, skill.1),
            ("Disabled", "Invalid sibling"),
            "{include}"
        );
    }
}

#[test]
fn an_include_that_cannot_be_read_leaves_everything_unconfirmed() {
    let f = Fixture::new();
    f.home(".openclaw/credentials/outside.json", "{}");
    f.home(".openclaw/skills/demo/SKILL.md", &named("demo"));
    let c = with_config(&f, "{$include:'credentials/outside.json',gateway:{port:1}}");
    assert!(c.incomplete);
    assert_eq!(
        result(&c, CONFIG, "$include"),
        ("Unconfirmed", "Outside scope", None)
    );
    let port = result(&c, CONFIG, "gateway.port");
    assert_eq!((port.0, port.1), ("Unconfirmed", "Incomplete source"));
    assert_eq!(
        result(&c, "~/.openclaw/skills/demo/SKILL.md", "demo"),
        ("Unconfirmed", "Incomplete source", Some(CONFIG))
    );
    assert_eq!(paths(&c).len(), 2);
}

#[test]
fn a_missing_part_does_not_turn_the_rest_into_errors() {
    for (text, name) in [
        (
            "{$include:'secrets.json',gateway:{bind:'custom',tailscale:{mode:'serve'}}}",
            "gateway.bind",
        ),
        (
            "{gateway:{$include:'secrets.json',bind:'custom',tailscale:{mode:'serve'}}}",
            "gateway.bind",
        ),
        (
            "{$include:'secrets.json',agents:{defaults:{modelPolicy:{allow:['son']}}}}",
            "agents.defaults.modelPolicy",
        ),
        (
            "{agents:{ownership:'explicit',entries:{$include:'secrets.json'}}}",
            "agents.ownership",
        ),
        (
            "{agents:{entries:{$include:'secrets.json'}},talk:{agentId:'helper'}}",
            "talk.agentId",
        ),
        (
            "{models:{providers:{own:{$include:'secrets.json',api:'openai-completions'}}}}",
            "models.providers.own",
        ),
        (
            "{gateway:{auth:{token:{$include:'secrets.json',source:'env'}}}}",
            "gateway.auth.token",
        ),
        ("{mcp:{servers:{docs:{$include:'secrets.json'}}}}", "docs"),
        (
            "{mcp:{servers:{docs:{command:{$include:'secrets.json'}}}}}",
            "docs",
        ),
        (
            "{$include:['list.json','secrets.json'],gateway:{port:42}}",
            "gateway.port",
        ),
        ("{$include:['port.json','secrets.json']}", "gateway.port"),
    ] {
        let f = Fixture::new();
        install(&f, "2026.12.21");
        f.home(".openclaw/secrets.json", "{}");
        f.home(".openclaw/port.json", "{gateway:{port:'abc'}}");
        f.home(".openclaw/list.json", "[]");
        f.home(".openclaw/skills/demo/SKILL.md", &named("demo"));
        let c = with_config(&f, text);
        for name in [name, "demo"] {
            let item = c.items.iter().find(|item| item.name == name).unwrap();
            let fact = declaration(item);
            assert_eq!(
                (fact.state.key(), fact.reason.key()),
                ("Unconfirmed", "Incomplete source"),
                "{text} {name}"
            );
        }
    }
}

#[test]
fn a_usable_configuration_is_not_refused_when_its_secrets_are_kept_apart() {
    for (text, part, name) in [
        (
            "{models:{providers:{openai:{request:{auth:{mode:'authorization-bearer',$include:'FILE'}}}}}}",
            "{token:'demo'}",
            "models.providers.openai",
        ),
        (
            "{bindings:[{type:'acp',agentId:'main',match:{$include:'FILE'}}]}",
            "{channel:'chat',peer:{kind:'direct',id:'1'}}",
            "bindings",
        ),
        (
            "{$include:'FILE',mcp:{servers:{docs:{enabled:true}}}}",
            "{mcp:{servers:{docs:{command:'demo'}}}}",
            "docs",
        ),
        (
            "{$include:'FILE',hooks:{enabled:true}}",
            "{hooks:{token:'demo'}}",
            "hooks.enabled",
        ),
    ] {
        for (file, expected) in [("part.json", "Selected"), ("secrets.json", "Unconfirmed")] {
            let f = Fixture::new();
            install(&f, "2026.12.21");
            f.home(&format!(".openclaw/{file}"), part);
            f.home(".openclaw/skills/demo/SKILL.md", &named("demo"));
            let c = with_config(&f, &text.replace("FILE", file));
            for (path, name) in [(CONFIG, name), ("~/.openclaw/skills/demo/SKILL.md", "demo")] {
                assert_eq!(result(&c, path, name).0, expected, "{text} {file} {name}");
            }
        }
    }
}

#[test]
fn an_error_the_missing_part_cannot_fix_still_refuses_the_configuration() {
    for (text, name) in [
        (
            "{$include:'secrets.json',gateway:{port:'abc'}}",
            "gateway.port",
        ),
        ("{$include:'secrets.json',gateway:{prot:1}}", "gateway.prot"),
        (
            "{channels:{$include:'secrets.json'},gateway:{bind:'lan',tailscale:{mode:'serve'}}}",
            "gateway.bind",
        ),
        ("{$include:['secrets.json','port.json']}", "gateway.port"),
        (
            "{$include:'nested.json',gateway:{port:'abc'}}",
            "gateway.port",
        ),
        (
            "{agents:{entries:{$include:'secrets.json'}},mcp:{servers:{docs:{command:'demo',disabled:true}}}}",
            "docs",
        ),
    ] {
        let f = Fixture::new();
        install(&f, "2026.12.21");
        f.home(".openclaw/port.json", "{gateway:{port:'abc'}}");
        f.home(
            ".openclaw/nested.json",
            "{gateway:{$include:'secrets.json'}}",
        );
        f.home(".openclaw/skills/demo/SKILL.md", &named("demo"));
        let c = with_config(&f, text);
        let found = c
            .items
            .iter()
            .filter(|item| item.name == name)
            .map(|item| declaration(item).state.key())
            .collect::<Vec<_>>();
        assert_eq!(found, ["Invalid"], "{text}");
        assert_eq!(
            state(&c, "~/.openclaw/skills/demo/SKILL.md", "demo"),
            "Disabled / Invalid sibling",
            "{text}"
        );
    }
}

#[test]
fn private_files_are_never_opened_as_includes() {
    let f = Fixture::new();
    for path in [
        "memory/a.json",
        "sessions/a.json",
        "credentials/a.json",
        "secrets.json",
    ] {
        f.home(&format!(".openclaw/{path}"), "{}");
    }
    let c = with_config(
        &f,
        "{$include:['memory/a.json','sessions/a.json','credentials/a.json','secrets.json']}",
    );
    assert!(c.incomplete);
    assert_eq!(paths(&c), [CONFIG]);
}

#[test]
fn one_wrong_value_refuses_the_whole_configuration() {
    for (text, name, at) in [
        ("{\ngateway:{\nport:'8000'}}", "gateway.port", 3),
        ("{\ntools:{\nprofile:'all'}}", "tools.profile", 3),
        (
            "{\nskills:{load:{\nextraDirs:'~/a'}}}",
            "skills.load.extraDirs",
            3,
        ),
        (
            "{\ntools:{allow:['a'],\nalsoAllow:['b']}}",
            "tools.alsoAllow",
            3,
        ),
        (
            "{\ntools:{exec:{ask:'off',\nmode:'full'}}}",
            "tools.exec.mode",
            3,
        ),
        ("{\nagents:{ownership:'explicit'}}", "agents.ownership", 2),
        ("{\nagents:{list:[{id:'a'}]}}", "agents.list", 2),
        ("{\nagents:{entries:{a:{},b:{}}}}", "agents.entries", 2),
        ("{\ntalk:{\nagentId:'nobody'}}", "talk.agentId", 3),
    ] {
        let f = Fixture::new();
        f.home(".openclaw/skills/demo/SKILL.md", &named("demo"));
        let c = with_config(&f, text);
        let wrong = result(&c, CONFIG, name);
        assert_eq!(
            (wrong.0, wrong.1),
            ("Invalid", "Invalid declaration"),
            "{text}"
        );
        assert_eq!(line(&c, CONFIG, name), Some(at), "{text}");
        assert_eq!(
            result(&c, "~/.openclaw/skills/demo/SKILL.md", "demo"),
            ("Disabled", "Invalid sibling", Some(CONFIG)),
            "{text}"
        );
    }
}

#[test]
fn every_mistake_is_listed_at_once() {
    let f = Fixture::new();
    let c = with_config(
        &f,
        "{gateway:{port:0,bind:'here'},models:{mode:'both'},mcp:{servers:{a:{command:1}}}}",
    );
    for name in ["gateway.port", "gateway.bind", "models.mode", "a"] {
        assert_eq!(fact(&c, CONFIG, name).state.key(), "Invalid", "{name}");
    }
}

#[test]
fn unknown_keys_are_mistakes_only_for_a_version_that_was_checked() {
    let text = "{gateway:{prot:8000,port:1}}";
    // The verified version doesn't recognize this key and rejects the entire configuration.
    let f = Fixture::new();
    install(&f, "2026.12.19");
    let c = with_config(&f, text);
    assert_eq!(fact(&c, CONFIG, "gateway.prot").state.key(), "Invalid");
    assert_eq!(
        fact(&c, CONFIG, "gateway.port").reason.key(),
        "Invalid sibling"
    );
    // A newer version may support it. Evaluate the other settings as usual.
    let f = Fixture::new();
    install(&f, "2027.1.3");
    let c = with_config(&f, text);
    assert_eq!(
        result(&c, CONFIG, "gateway.prot"),
        ("Declared", "Loading not checked", None)
    );
    assert_eq!(result(&c, CONFIG, "gateway.port"), HERE);
}

#[test]
fn values_from_the_environment_are_not_mistakes() {
    let f = Fixture::new();
    let c = with_config(
        &f,
        "{gateway:{mode:'${MODE}',port:1},mcp:{servers:{a:{url:'${DOCS_URL}'}}}}",
    );
    assert_eq!(result(&c, CONFIG, "gateway.port"), HERE);
    assert_eq!(
        result(&c, CONFIG, "a"),
        ("Unconfirmed", "Runtime required", None)
    );
}

#[test]
fn a_missing_or_disconnected_configuration_uses_the_defaults() {
    let f = Fixture::new();
    f.home(".openclaw/workspace/AGENTS.md", "rules");
    let c = read(&f, "OpenClaw", None);
    assert_eq!(
        result(&c, "~/.openclaw/workspace/AGENTS.md", "AGENTS.md"),
        HERE
    );
    f.link(&f.path("missing"), ".openclaw/openclaw.json");
    let c = read(&f, "OpenClaw", None);
    assert_eq!(fact(&c, CONFIG, "openclaw.json").state.key(), "Unconfirmed");
    assert_eq!(
        result(&c, "~/.openclaw/workspace/AGENTS.md", "AGENTS.md"),
        HERE
    );
}

#[test]
fn a_malformed_configuration_stops_everything_else() {
    let f = Fixture::new();
    f.home(".openclaw/workspace/AGENTS.md", "rules");
    let refused = ("Disabled", "Invalid sibling", Some(CONFIG));
    for text in ["{", "[]"] {
        let c = with_config(&f, text);
        assert_eq!(
            result(&c, CONFIG, "openclaw.json"),
            ("Invalid", "Malformed file", None),
            "{text}"
        );
        assert_eq!(
            result(&c, "~/.openclaw/workspace/AGENTS.md", "AGENTS.md"),
            refused,
            "{text}"
        );
    }
    f.home(".openclaw/more.json", "{ agents: ");
    let c = with_config(&f, "{ $include: './more.json' }");
    assert_eq!(
        result(&c, "~/.openclaw/more.json", "more.json"),
        ("Invalid", "Malformed file", Some(CONFIG))
    );
    assert_eq!(
        result(&c, "~/.openclaw/workspace/AGENTS.md", "AGENTS.md"),
        refused
    );
}

#[test]
fn december_21_accepts_new_model_costs_and_agent_machine_names() {
    let f = Fixture::new();
    install(&f, "2026.12.21");
    let c = with_config(
        &f,
        "{agents:{defaults:{contextPruning:{anthropicToolClearing:true}},entries:{sam:{tools:{exec:{allowMachines:['build 1']}}}}},models:{providers:{openai:{models:[{id:'x',name:'X',cost:{unpriced:['input']}}]}}},gateway:{port:8000}}",
    );
    assert_eq!(result(&c, CONFIG, "gateway.port"), HERE);
    let c = with_config(
        &f,
        "{tools:{exec:{allowMachines:['build']}},gateway:{port:8000}}",
    );
    assert_eq!(result(&c, CONFIG, "tools.exec.allowMachines").0, "Invalid");
}

#[test]
fn nested_mistakes_refuse_the_merged_config_and_point_at_the_source() {
    for (text, key) in [
        (
            "browser:{profiles:{dev:{driver:'extension',cdpUrl:'ws://localhost'}}}",
            "browser.profiles.dev.cdpUrl",
        ),
        (
            "browser:{profiles:{dev:{headless:true}}}",
            "browser.profiles.dev",
        ),
        (
            "gateway:{nodes:{ssh:{'bad!':{host:'host'}}}}",
            "gateway.nodes.ssh.bad!",
        ),
        (
            "meta:{migrations:{skillWorkshopPlugin:false}}",
            "meta.migrations.skillWorkshopPlugin",
        ),
        ("cron:{sessionRetention:true}", "cron.sessionRetention"),
        ("broadcast:{'chat:desk':['other']}", "broadcast.chat:desk"),
        ("browser:{headless:1}", "browser.headless"),
        (
            "browser:{profiles:{dev:{cdpPort:0}}}",
            "browser.profiles.dev.cdpPort",
        ),
        ("session:{reset:{atHour:24}}", "session.reset.atHour"),
        ("gateway:{auth:{mode:'wrong'}}", "gateway.auth.mode"),
        (
            "gateway:{nodes:{ssh:{build:{host:'host',user:'demo',port:70000}}}}",
            "gateway.nodes.ssh.build.port",
        ),
        (
            "gateway:{controlUi:{experimental:{audioRecordings:1}}}",
            "gateway.controlUi.experimental.audioRecordings",
        ),
        ("logging:{audit:{enabled:1}}", "logging.audit.enabled"),
        ("env:{shellEnv:{timeoutMs:-1}}", "env.shellEnv.timeoutMs"),
        (
            "diagnostics:{otel:{sampleRate:2}}",
            "diagnostics.otel.sampleRate",
        ),
        (
            "ui:{prefs:{chatShowToolCalls:'yes'}}",
            "ui.prefs.chatShowToolCalls",
        ),
        (
            "channels:{defaults:{groupPolicy:42}}",
            "channels.defaults.groupPolicy",
        ),
        ("session:{reset:{hour:1}}", "session.reset.hour"),
        ("update:{auto:{enabled:1}}", "update.auto.enabled"),
        ("logging:{level:'bad'}", "logging.level"),
        ("cron:{triggers:{enabled:0}}", "cron.triggers.enabled"),
        ("desktop:{host:{}}", "desktop.host"),
    ] {
        let f = Fixture::new();
        install(&f, "2026.12.21");
        f.home(".openclaw/part.json", &format!("{{\n{text}\n}}"));
        let c = with_config(&f, "{$include:'part.json',gateway:{port:9000}}");
        let file = "~/.openclaw/part.json";
        assert_eq!(
            result(&c, file, key),
            ("Invalid", "Invalid declaration", Some(CONFIG)),
            "{text}"
        );
        assert_eq!(line(&c, file, key), Some(2));
        assert_eq!(
            result(&c, CONFIG, "gateway.port"),
            ("Disabled", "Invalid sibling", Some(file))
        );
    }
}

#[test]
fn deferred_fields_and_extension_settings_do_not_block_the_gateway() {
    let f = Fixture::new();
    install(&f, "2026.12.21");
    let c = with_config(
        &f,
        "{gateway:{port:1234,auth:{mode:'token',token:{source:'env',provider:'demo',id:'EXAMPLE'}}},session:{reset:{mode:'${RESET_MODE}'}},channels:{demo:{own:true}},plugins:{entries:{demo:{config:{own:42}}}}}",
    );
    assert_eq!(result(&c, CONFIG, "gateway.port"), HERE);
    assert_eq!(
        result(&c, CONFIG, "session.reset"),
        ("Unconfirmed", "Runtime required", None)
    );
}

#[test]
fn errors_beyond_the_twentieth_do_not_look_like_valid_siblings() {
    let f = Fixture::new();
    let fields = (0..30)
        .map(|i| format!("k{i}:42"))
        .collect::<Vec<_>>()
        .join(",");
    let c = with_config(
        &f,
        &format!("{{env:{{vars:{{{fields}}}}},gateway:{{port:1234}}}}"),
    );
    for i in 0..30 {
        assert_eq!(result(&c, CONFIG, &format!("env.vars.k{i}")).0, "Invalid");
    }
    assert_eq!(result(&c, CONFIG, "gateway.port").1, "Invalid sibling");
}

#[test]
fn the_empty_legacy_list_is_discarded_only_for_an_implicit_roster() {
    let f = Fixture::new();
    let c = with_config(&f, "{agents:{list:[]}}");
    assert_eq!(
        result(&c, CONFIG, "agents.list"),
        ("Disabled", "Not read", None)
    );
    let Some(layerglass_core::model::declaration::Content::Setting(setting)) =
        &fact(&c, CONFIG, "agents.list").content
    else {
        panic!()
    };
    assert_eq!(setting.doc_key.as_deref(), Some("agents.list"));
    let c = with_config(&f, "{agents:{list:[],entries:{demo:{}}}}");
    assert_eq!(result(&c, CONFIG, "agents.list").0, "Invalid");
}

#[test]
fn substituted_text_cannot_be_a_boolean_or_number() {
    let f = Fixture::new();
    for (text, name) in [
        (
            "{browser:{enabled:'${DEMO_FLAG:-false}'}}",
            "browser.enabled",
        ),
        (
            "{agents:{defaults:{bootstrapTotalMaxChars:'${LIMIT}'}}}",
            "agents.defaults.bootstrapTotalMaxChars",
        ),
        ("{gateway:{port:'${PORT}'}}", "gateway.port"),
        (
            "{session:{reset:{atHour:'${HOUR}'}}}",
            "session.reset.atHour",
        ),
    ] {
        f.home(".openclaw/example.json", text);
        let c = with_config(&f, "{$include:'example.json',gateway:{mode:'local'}}");
        assert_eq!(
            state(&c, "~/.openclaw/example.json", name),
            "Invalid / Invalid declaration"
        );
        assert_eq!(
            state(&c, CONFIG, "gateway.mode"),
            "Disabled / Invalid sibling"
        );
    }
    let c = with_config(
        &f,
        "{gateway:{mode:'${MODE}',port:1234},agents:{defaults:{model:'${MODEL}'}}}",
    );
    assert_eq!(result(&c, CONFIG, "gateway.port"), HERE);
    assert_eq!(
        state(&c, CONFIG, "gateway.mode"),
        "Unconfirmed / Runtime required"
    );
}

#[test]
fn included_file_size_is_limited_in_bytes() {
    for (extra, expected) in [(1, "Invalid"), (0, "Selected")] {
        let f = Fixture::new();
        let mut text = "{browser:{enabled:true}}".to_owned();
        text.push_str(&" ".repeat(2 * 1024 * 1024 + extra - text.len()));
        f.home(".openclaw/browser.json", &text);
        let c = with_config(&f, "{$include:'browser.json',gateway:{port:1234}}");
        assert_eq!(result(&c, CONFIG, "$include").0, expected);
        if extra == 0 {
            assert_eq!(result(&c, CONFIG, "gateway.port"), HERE);
        } else {
            assert_eq!(
                state(&c, CONFIG, "gateway.port"),
                "Disabled / Invalid sibling"
            );
        }
    }
}

#[test]
fn persistent_agent_hooks_require_a_session_even_when_off() {
    let f = Fixture::new();
    for mapping in [
        "sessionMode:'persistent'",
        "action:'agent',sessionMode:'persistent',sessionKey:' '",
    ] {
        let c = with_config(
            &f,
            &format!("{{hooks:{{mappings:[{{{mapping}}}]}},gateway:{{port:1234}}}}"),
        );
        assert_eq!(
            state(&c, CONFIG, "hooks.mappings"),
            "Invalid / Invalid declaration"
        );
        assert_eq!(
            state(&c, CONFIG, "gateway.port"),
            "Disabled / Invalid sibling"
        );
    }
    for hooks in [
        "mappings:[{sessionMode:'persistent',action:'wake'}]",
        "mappings:[{sessionMode:'persistent',sessionKey:'hook:test'}]",
        "defaultSessionKey:'hook:test',mappings:[{sessionMode:'persistent'}]",
        "mappings:[{sessionMode:'persistent',transform:{module:'test.js'}}]",
        "mappings:[{sessionMode:'isolated'}]",
    ] {
        let c = with_config(&f, &format!("{{hooks:{{{hooks}}},gateway:{{port:1234}}}}"));
        assert_eq!(result(&c, CONFIG, "gateway.port"), HERE, "{hooks}");
    }
}
