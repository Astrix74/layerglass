//! Checks that the list covers the catalog keys selected by `documented_keys` and one unknown key.

use crate::fixtures::Fixture;
use crate::listed::{self, as_json, as_toml, documented_keys, unlisted_keys};
use layerglass_core::{model::ToolId, scan};

/// Writes `text` to `file` in the home folder and returns the keys missing from the list.
fn missing(tool: ToolId, file: &str, text: &str) -> Vec<String> {
    let f = Fixture::new();
    f.home(file, text);
    unlisted_keys(&scan(&f.roots), tool, &format!("~/{file}"))
}

#[test]
fn claude_code_lists_every_key() {
    let keys = documented_keys(include_str!("../../catalog/claude-code/settings.json"));
    assert!(keys.len() > 200, "{}", keys.len());
    let file = ".claude/settings.json";
    let rest = missing(ToolId::ClaudeCode, file, &as_json(&keys));
    assert!(rest.is_empty(), "{rest:#?}");
}

#[test]
fn codex_lists_every_key() {
    let keys = documented_keys(include_str!("../../catalog/codex/settings.json"));
    assert!(keys.len() > 200, "{}", keys.len());
    let file = ".codex/config.toml";
    let rest = missing(ToolId::Codex, file, &as_toml(&keys));
    assert!(rest.is_empty(), "{rest:#?}");
}

#[test]
fn zcode_lists_every_key_even_when_the_file_is_ignored() {
    use layerglass_core::{NoPreferences, PreviewDirectory, scan_with_preview};
    use std::sync::Arc;

    let table = include_str!("../../catalog/zcode/settings.json");
    let keys = documented_keys(table);
    let valid = r#"{
  "madeUp": true,
  "model": {
    "main": "sample/main",
    "lite": "sample/lite"
  },
  "provider": {
    "sample": {"kind":"openai","options":{"apiKey":"fixture-key"}}
  },
  "config": {
    "defaultModelSelection": {"providerId":"sample","modelId":"main"}
  },
  "modelStream": {
    "idleTimeoutMs": 60000
  },
  "modelAnomalyGuard": {
    "toolCallWarningThreshold": 5,
    "repeatedToolCallWarningThreshold": 2,
    "maxBudgetWarningsPerTurn": 3,
    "repeatedToolResultWarningThreshold": 0,
    "repetitionLoopMaxResends": 0
  },
  "permission": {
    "mode": "build",
    "allowedTools": ["Read"],
    "disallowedTools": ["Write"],
    "autoApproveHighRisk": false,
    "allowMediumRiskInAuto": false
  },
  "features": {
    "compact": true,
    "rewind": true,
    "subagent": false,
    "skill": true,
    "mcp": true,
    "memory": false
  },
  "memory": {
    "use": true
  },
  "skills": {
    "enabled": true,
    "includeInstructions": true,
    "metadataBudget": 10,
    "roots": ["./shared/skills"],
    "sample": {"enable":true}
  },
  "skill": {
    "sample": {"enable":false}
  },
  "command": {
    "sample": {"enable":false}
  },
  "plugins": {
    "enabled": true,
    "dirs": ["./shared/kit"],
    "enabledPlugins": {
      "sample": true
    },
    "options": {
      "sample": {"level":3}
    },
    "extraKnownMarketplaces": {
      "sample": {"source":{"source":"github","repo":"example/repo"}}
    },
    "suppressedBuiltins": ["sample"],
    "visualizeDefaultOffMigrated": true
  },
  "toolConcurrency": {
    "maxConcurrency": 4
  },
  "hooks": {
    "enabled": true,
    "timeoutMs": 4000,
    "maxOutputBytes": 100
  },
  "ui": {
    "locale": "auto",
    "theme": "dark"
  },
  "logging": {
    "level": "warn",
    "format": "text"
  },
  "network": {
    "httpProxy": "http://proxy.invalid",
    "noProxy": "localhost",
    "caCertFile": "ca.pem",
    "timeout": 5000
  },
  "storage": {
    "dir": "~/.zcode",
    "sessionDbPath": "sessions.db"
  }
}"#;
    let sample: serde_json::Value = serde_json::from_str(valid).unwrap();
    for key in &keys {
        assert!(
            sample.pointer(&format!("/{}", key.join("/"))).is_some(),
            "{key:?}"
        );
    }
    let tool = ToolId::try_from("zCode".to_owned()).unwrap();
    for text in [as_json(&keys), valid.to_owned()] {
        let f = Fixture::new();
        f.home(".zcode/cli/config.json", &text);
        f.home("repo/.zcode/config.json", &text);
        let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
        let scanned = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&grant), |_| {});
        for file in ["~/.zcode/cli/config.json", "~/repo/.zcode/config.json"] {
            let rest = listed::keys_without_entry(&scanned, tool, file);
            assert!(rest.is_empty(), "{file}: {rest:#?}");
            let missing = listed::keys_without_text(&scanned, tool, file, table);
            assert!(missing.is_empty(), "{file}: {missing:#?}");
        }
    }
}

fn check_opencode(name: &str, contents: &str, table: Option<&str>) {
    let f = Fixture::new();
    let file = format!(".config/opencode/{name}");
    f.home(&file, contents);
    let tool = ToolId::try_from("openCode".to_string()).unwrap();
    let data = scan(&f.roots);
    let rest = listed::keys_without_entry(&data, tool, &format!("~/{file}"));
    assert!(rest.is_empty(), "{rest:#?}");
    if let Some(table) = table {
        let missing = listed::keys_without_text(&data, tool, &format!("~/{file}"), table);
        assert!(missing.is_empty(), "{missing:#?}");
        return;
    }
    let report = data.report();
    let file = report
        .files
        .iter()
        .find(|file| file.path == format!("~/.config/opencode/{name}"))
        .unwrap();
    for item in report
        .tools
        .iter()
        .flat_map(|t| &t.setups)
        .flat_map(|s| &s.kinds)
        .flat_map(|k| &k.items)
        .filter(|i| i.file == file.id)
    {
        let layerglass_core::model::Detail::Declaration(d) = &item.detail else {
            panic!("{}", item.name)
        };
        assert_ne!(
            d.state,
            layerglass_core::model::declaration::State::Invalid,
            "{}",
            item.name
        );
        assert_ne!(
            d.reason,
            layerglass_core::model::declaration::Reason::InvalidSibling,
            "{}",
            item.name
        );
    }
}

#[test]
fn opencode_lists_every_documented_setting() {
    let table = include_str!("../../catalog/opencode/settings.json");
    let keys = documented_keys(table);
    assert!(keys.len() >= 119);
    check_opencode("opencode.json", &as_json(&keys), Some(table));
}

#[test]
fn opencode_lists_every_typed_setting() {
    check_opencode(
        "opencode.json",
        r#"{
    "model":"demo/test",
    "warming":{
        "prompt":"ping",
        "interval":"auto",
        "duration":"10 minutes"
    },
    "providers":{
        "demo":{"name":"demo"}
    },
    "identities":{
        "demo":{"type":"command","name":"demo","command":["demo"]}
    },
    "disabled_providers":["demo"],
    "enabled_providers":["demo"],
    "small_model":"demo/small",
    "provider":{
        "old":{"name":"old"}
    },
    "default_agent":"review",
    "agents":{
        "title":{"model":"demo/small"}
    },
    "commands":{
        "test":{"template":"test"}
    },
    "command":{
        "old":{"template":"old"}
    },
    "subagent_depth":1,
    "mode":{
        "chat":{"prompt":"chat"}
    },
    "agent":{
        "build":{"prompt":"build"}
    },
    "skills":{
        "paths":["./shared"],
        "urls":["https://example.invalid/skills"]
    },
    "instructions":["./shared/rules.md"],
    "references":{
        "local":{"path":"./demo"}
    },
    "plugins":[{"package":"demo"}],
    "reference":{
        "old":"./legacy"
    },
    "plugin":[["old",{}]],
    "permissions":[{"action":"read","effect":"allow","resource":"*"}],
    "policies":[{"action":"mcp.use","effect":"deny","resource":"*"}],
    "permission":{
        "bash":"ask"
    },
    "tools":{
        "read":true
    },
    "shell":"demo",
    "watcher":{
        "ignore":["demo"]
    },
    "formatter":{
        "fmt":{"extensions":["rs"]}
    },
    "lsp":{
        "rust":{"command":["demo"]}
    },
    "media":{"image":{
        "auto_resize":true,
        "max_width":200,
        "max_height":300,
        "max_base64_bytes":1024
    }},
    "tool_output":{
        "max_lines":100,
        "max_bytes":2048
    },
    "mcp":{
        "timeout":{
            "startup":100,
            "catalog":200,
            "execution":300
        },
        "servers":{
            "test":{"type":"local","command":["demo"]}
        },
        "old":{"type":"local","command":["demo"]}
    },
    "websearch":{
        "provider":"random"
    },
    "attachment":{"image":{
        "auto_resize":true,
        "max_width":10,
        "max_height":20,
        "max_base64_bytes":400
    }},
    "share":"manual",
    "enterprise":{
        "url":"https://example.invalid"
    },
    "username":"demo",
    "timezone":"UTC",
    "automations":true,
    "snapshots":true,
    "compaction":{
        "auto":true,
        "background":false,
        "keep":{
            "tokens":500
        },
        "buffer":"5%",
        "prune":true,
        "tail_turns":2,
        "preserve_recent_tokens":200,
        "reserved":500
    },
    "worktree":{
        "directory":"./work"
    },
    "snapshot":false,
    "autoshare":true,
    "update":"auto",
    "logLevel":"INFO",
    "server":{
        "port":8000,
        "hostname":"localhost",
        "mdns":true,
        "mdnsDomain":"demo.local",
        "cors":["https://example.invalid"]
    },
    "autoupdate":true,
    "layout":"auto",
    "experimental":{
        "portable_shell_scanner":true,
        "codemode_vm":true,
        "session_tools":true,
        "all_flags":true,
        "todo":true,
        "media_blob":true,
        "session_asset":true,
        "artifacts":true,
        "console_watches":true,
        "model_promotions":true,
        "model_speeds":true,
        "full_codemode":true,
        "codemode_repl":true,
        "codemode_agents":true,
        "machines":true,
        "home_memory":true,
        "project_overlay":true,
        "opencode_api":true,
        "sqlite_fts":true,
        "portkey":true,
        "bifrost":true,
        "browser_stream_tunnel":true,
        "rich_media":true,
        "mcp_apps":true,
        "no_project":true,
        "sidebar_multi_select":true,
        "video_generate":{
            "model":"demo/video",
            "duration":10
        },
        "part_rows":true,
        "image_generate":{
            "model":"demo/image"
        },
        "subagent_depth":2,
        "location_idle_timeout":"60 minutes",
        "machine_relays":false,
        "policies":[{"action":"skill.use","effect":"allow","resource":"demo"}],
        "disable_paste_summary":true,
        "batch_tool":true,
        "openTelemetry":true,
        "primary_tools":["test"],
        "continue_loop_on_deny":true,
        "mcp_timeout":90,
        "subagent_join":true,
        "codemode_shell_timeout":true,
        "compaction_jobs":true,
        "litellm_gateways":true
    },
    "madeUp":true
}"#,
        None,
    );
}

#[test]
fn opencode_lists_every_documented_cli_setting() {
    let table = include_str!("../../catalog/opencode/terminal.json");
    let keys = documented_keys(table);
    assert!(keys.len() >= 65);
    check_opencode("cli.json", &as_json(&keys), Some(table));
}

#[test]
fn opencode_lists_every_typed_cli_setting() {
    let text = r#"{
    "theme":{
        "name":"test",
        "mode":"dark"
    },
    "animations":true,
    "cursor":{
        "style":"block",
        "blinking":true
    },
    "scroll":{
        "speed":0.1,
        "acceleration":false
    },
    "prompt":{
        "editor":true,
        "paste":"compact",
        "image_preview":true,
        "hints":false
    },
    "mouse":false,
    "session":{
        "sidebar":"auto",
        "scrollbar":true,
        "submit_scroll":"bottom",
        "thinking":"show",
        "grouping":"auto",
        "verbosity":"medium",
        "image_preview":true,
        "tps":true,
        "markdown":"rendered",
        "new_location":"inherit",
        "permissions":"prompt"
    },
    "tabs":{
        "mode":"on",
        "enabled":true,
        "scope":"global",
        "layout":"vertical",
        "indicators":"numbers"
    },
    "diffs":{
        "source":"turn",
        "wrap":"word",
        "tree":false,
        "single":true,
        "fullscreen":true,
        "view":"split"
    },
    "attention":{
        "notifications":true,
        "sound":false,
        "volume":0.5,
        "sound_pack":"default",
        "sounds":{
            "default":"default.wav",
            "question":"question.wav",
            "permission":"permission.wav",
            "error":"error.wav",
            "done":"done.wav",
            "subagent_done":"subagent.wav"
        }
    },
    "highlights":false,
    "terminal":{
        "title":true,
        "copy":"manual"
    },
    "mini":{
        "thinking":"hide",
        "tools":"show",
        "shell_output":"hide",
        "turn_summary":"show",
        "footer":"show",
        "splash":"show",
        "work_spinner":"seed",
        "mono":true,
        "replay":true,
        "replay_limit":30
    },
    "keybinds":{
        "app.exit":{"key":"ctrl+q"}
    },
    "leader":{
        "timeout":100
    },
    "plugins":[{"package":"test","options":{}}],
    "debug":{
        "devtools":true,
        "timing":true,
        "turn_tokens":"verbose"
    },
    "experimental":{
        "demo":true
    },
    "madeUp":true
}"#;
    check_opencode("cli.json", text, None);
}

#[test]
fn kimi_lists_each_documented_and_unknown_key() {
    let f = Fixture::new();
    let tool = ToolId::try_from("kimiCode".to_string()).unwrap();
    let settings = include_str!("../../catalog/kimi/settings.json");
    let terminal = include_str!("../../catalog/kimi/terminal.json");
    let policy = include_str!("../../catalog/kimi/requirements.json");
    let write = |table| as_toml(&documented_keys(table));
    f.home(".kimi-code/config.toml", &write(settings));
    f.home(".kimi-code/tui.toml", &write(terminal));
    f.system(
        "Library/Application Support/Kimi/Code/policy.toml",
        &write(policy),
    );
    let scan = scan(&f.roots);
    for (suffix, table) in [
        ("/config.toml", settings),
        ("/tui.toml", terminal),
        ("/policy.toml", policy),
    ] {
        let file = scan
            .report()
            .files
            .iter()
            .find(|f| f.path.ends_with(suffix))
            .unwrap();
        let missing = listed::keys_without_text(&scan, tool, &file.path, table);
        assert!(missing.is_empty(), "{suffix}: {missing:#?}");
        let rest = listed::keys_without_entry(&scan, tool, &file.path);
        assert!(rest.is_empty(), "{rest:#?}");
    }
}

#[test]
fn kimi_lists_every_section_of_valid_settings_and_terminal_preferences() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        r#"
default_model = "chat"
default_provider = "api"
default_plan_mode = true
default_permission_mode = "auto"
merge_all_available_skills = true
builtin_product_skills = false
cloud_instructions = false
telemetry = false
auto_session_title = true
disable_feedback_survey = true
update_channel = "latest"
extra_skill_dirs = ["./shared/skills"]
extra_agent_dirs = ["./shared/agents"]
hooks = [{ event = "Stop", command = "demo" }]
[providers]
api = { type = "openai", display_name = "Example" }
[provider_registries]
team = { url = "https://example.test" }
[models]
chat = { provider = "api", model = "sample", max_context_size = 8192 }
[thinking]
effort = "high"
[model_overrides]
temperature = 0.6
[model_catalog]
refresh_on_start = true
[secondary_model.models]
chat = { description = "Example" }
[loop_control]
max_steps_per_turn = 5
[auto_review]
timeout_ms = 10000
[task]
print_max_turns = 10
[background]
kill_grace_period_ms = 10
[tools]
disabled = ["WebSearch"]
[skills]
config = [{ name = "lint", enabled = false }]
[image]
read_byte_budget = 1000
[workspace]
require_trust = true
[services.moonshot_search]
base_url = "https://search.test"
custom_headers = { region = "local" }
[services.moonshot_fetch.oauth]
storage = "file"
key = "example"
[permission]
allow = [{ pattern = "Read" }]
[environments]
dev = { type = "ssh", host = "demo" }
[identity]
name = "Example"
[mcp]
startup_wait_ms = 10
[experimental.cli]
notify_user = true
beta = false
[experimental.desktop]
tower = true
[cron]
disabled = false
[read]
max_chars = 800
[database]
base = true
[watch]
enabled = false
[swarm]
timeout_ms = 500
[subagent]
timeout_ms = 600
[token_counting]
strategy = "estimated"
[hosts]
remote = { host = "host.test" }
"#,
    );
    f.home(
        ".kimi-code/tui.toml",
        r#"
theme = "auto"
tui_mode = "fullscreen"
copy_on_select = false
wheel_scroll_lines = 2
render_latex = true
disable_paste_burst = false
cache_expiry_hint = true
disable_feedback_survey = false
auto_session_title = true
follow_up_behavior = "queue"
[editor]
command = "vi"
[notifications]
enabled = true
notification_condition = "always"
[upgrade]
auto_install = false
[status_line]
items = ["model"]
command = ""
[markdown]
mermaid = "final"
[transcript]
thinking = "grouped"
tool_call_density = "ungrouped"
"#,
    );
    let scan = scan(&f.roots);
    let tool = ToolId::try_from("kimiCode".to_string()).unwrap();
    for file in ["~/.kimi-code/config.toml", "~/.kimi-code/tui.toml"] {
        let rest = listed::keys_without_entry(&scan, tool, file);
        assert!(rest.is_empty(), "{rest:#?}");
    }
}

#[test]
fn antigravity_lists_every_setting_and_shortcut_at_its_own_key() {
    let table = include_str!("../../catalog/antigravity/settings.json");
    let keys = documented_keys(table);
    let mut wrong = serde_json::from_str::<serde_json::Value>(&as_json(&keys)).unwrap();
    for key in &keys {
        let mut value = &mut wrong;
        for part in key {
            value = &mut value[part];
        }
        *value = serde_json::Value::Null;
    }
    let valid = r#"{
  "madeUp": true,
  "model": "sample",
  "modelProvider": "gemini",
  "customModelsConfig": {
    "customModels": {
      "sample": {"modelName":"gemini-api://api.example.org/models/sample","maxTokens":512,"modelFeatures":{"supportsPdf":true}}
    }
  },
  "gcp": {
    "project": "sample",
    "location": "global"
  },
  "orchestrator": {
    "planner": "fast",
    "executor": "slow"
  },
  "usageIndicators": ["context","quota","reset"],
  "useG1Credits": false,
  "allowNonWorkspaceAccess": false,
  "artifactReviewPolicy": "agent-decides",
  "toolPermission": "request-review",
  "trustedWorkspaces": ["~/repo"],
  "enableTerminalSandbox": true,
  "sandboxProxy": {
    "http": {
      "address": "proxy.example.org:1234",
      "certFile": "/example.crt",
      "username": "sample",
      "password": "fixture-private-key"
    }
  },
  "permissions": {
    "allow": ["command(ls)"],
    "ask": ["command(cat)"],
    "deny": ["command(rm)"]
  },
  "agentMode": "auto",
  "agentViewOnStart": true,
  "hideActiveItems": false,
  "pickerGrouping": "grouped",
  "queuedMessages": "queue",
  "sharedServer": "auto-start",
  "showHeadlessSessions": true,
  "hooks": {},
  "mcpServers": {},
  "altScreenMode": "default",
  "clearScrollbackOnResize": true,
  "colorScheme": "adaptive",
  "lightColorScheme": "light",
  "darkColorScheme": "dark",
  "runningLightSpeed": "medium",
  "showThinking": true,
  "useTerminalCursor": false,
  "verbosity": "high",
  "statusLine": {
    "type": "command",
    "command": "sample",
    "padding": 1,
    "enabled": true,
    "stack_with_default": false
  },
  "title": {
    "type": "command",
    "command": "test",
    "enabled": true
  },
  "terminalTitle": [],
  "copyOnSelect": true,
  "disableSlashCommands": true,
  "editor": "auto",
  "editorMode": "vim",
  "historySize": -1,
  "vimInsertFirst": false,
  "voice": {
    "voiceMode": "live",
    "voice": "Fola",
    "fullDuplex": true,
    "volume": 20,
    "playbackSpeed": 1.5
  },
  "live": {
    "voiceMode": "dictation",
    "voice": "Arlo",
    "fullDuplex": false,
    "volume": 80,
    "playbackSpeed": 1
  },
  "enableTelemetry": false,
  "notifications": true,
  "showTips": false,
  "showFeedbackSurvey": true
}"#;
    let tool = ToolId::try_from("antigravityCli".to_owned()).unwrap();
    for text in [&serde_json::to_string_pretty(&wrong).unwrap(), valid] {
        let f = Fixture::new();
        let config = "~/.gemini/antigravity-cli/settings.json";
        let shortcuts = "~/.gemini/antigravity-cli/keybindings.json";
        f.home(&config[2..], text);
        f.home(
            &shortcuts[2..],
            "{\n\"cli.enter\": [\"enter\"],\n\"edit.open_editor\": []\n}",
        );
        let scan = scan(&f.roots);
        for file in [config, shortcuts] {
            let rest = listed::keys_without_entry(&scan, tool, file);
            assert!(rest.is_empty(), "{rest:#?}");
        }
        let rest = listed::keys_without_text(&scan, tool, config, table);
        assert!(rest.is_empty(), "{rest:#?}");
        assert!(
            !serde_json::to_string(scan.report())
                .unwrap()
                .contains("fixture-private-key")
        );
    }
}

#[test]
fn openclaw_lists_every_setting_even_in_a_refused_config() {
    let table = include_str!("../../catalog/openclaw/settings.json");
    let tool = ToolId::try_from("openClaw".to_owned()).unwrap();
    let f = Fixture::new();
    f.home(".openclaw/openclaw.json", &as_json(&documented_keys(table)));
    let scanned = scan(&f.roots);
    let path = "~/.openclaw/openclaw.json";
    let rest = listed::keys_without_entry(&scanned, tool, path);
    let missing = listed::keys_without_text(&scanned, tool, path, table);
    assert!(
        rest.is_empty() && missing.is_empty(),
        "{rest:#?} {missing:#?}"
    );
}

#[test]
fn openclaw_lists_all_sections_and_resolves_split_keys() {
    use layerglass_core::model::{
        Detail,
        declaration::{Content, State},
    };
    let tool = ToolId::try_from("openClaw".to_owned()).unwrap();
    let valid = r#"{
"meta":{
"lastTouchedVersion":"2026.12.21"
},
"env":{
"vars":{"DEMO":"sample"}
},
"wizard":{
"lastRunMode":"local"
},
"diagnostics":{
"enabled":false
},
"logging":{
"level":"info"
},
"update":{
"channel":"stable"
},
"telemetry":{
"enabled":false
},
"browser":{
"headless":true
},
"ui":{
"prefs":{"locale":"en"}
},
"secrets":{
"defaults":{"env":"example"}
},
"auth":{
"profiles":{}
},
"accessGroups":{
"team":{"type":"message.senders","members":{"telegram":["12"]}}
},
"acp":{
"enabled":false
},
"models":{
"providers":{
"sample":{"baseUrl":"https://sample.invalid","models":[]}
}
},
"nodeHost":{
"autoUpdate":{"enabled":false}
},
"agents":{
"defaults":{
"skills":["a"],
"model":"sample/m"
},
"entries":{
"sam":{"model":"sample/m","tools":{},"skills":["a"]}
}
},
"worktreeRoot":"~/trees",
"repositoryBranchPrefix":"demo",
"worktreeAcceleration":true,
"worktreeMaxCount":8,
"tools":{
"profile":"coding"
},
"security":{
"audit":{}
},
"bindings":[],
"broadcast":{
"strategy":"parallel"
},
"attachments":{
"ttlHours":2
},
"messages":{
"ackReaction":"ok"
},
"tts":{
"auto":"off"
},
"commands":{
"text":true
},
"approvals":{
"exec":{"enabled":false}
},
"session":{
"scope":"global"
},
"cron":{
"enabled":true
},
"transcripts":{
"enabled":false
},
"hooks":{
"internal":{
"enabled":true,
"entries":{
"demo":{"enabled":false}
}
}
},
"channels":{
"telegram":{"enabled":false}
},
"discovery":{
"mdns":{"mode":"off"}
},
"talk":{
"agentId":"sam"
},
"gateway":{
"auth":{
"mode":"token"
}
},
"cloudWorkers":{
"profiles":{}
},
"database":{
"engine":"sqlite"
},
"storage":{
"locations":{}
},
"desktop":{
"host":{"enabled":false}
},
"memory":{
"citations":"auto"
},
"mcp":{
"servers":{
"local":{"command":"sample"}
}
},
"skills":{
"load":{
"extraDirs":[]
},
"entries":{
"a":{"enabled":true}
}
},
"plugins":{
"slots":{
"memory":"none"
},
"entries":{
"demo":{"enabled":false}
}
},
"surfaces":{
"chat":{}
},
"proxy":{
"enabled":false
}
}"#;
    let gateway = "{\n\"auth\":{\n\"mode\":\"token\"\n}\n}";
    assert!(valid.contains(gateway));
    for split in [false, true] {
        let f = Fixture::new();
        let mut files = vec!["~/.openclaw/openclaw.json"];
        let mut text = valid.to_owned();
        if split {
            f.home(".openclaw/part.json", gateway);
            text = text.replace(gateway, "{\n\"$include\":\"part.json\"\n}");
            files.push("~/.openclaw/part.json");
        }
        f.home(".openclaw/openclaw.json", &text);
        let scanned = scan(&f.roots);
        for file in files {
            let rest = listed::keys_without_entry(&scanned, tool, file);
            assert!(rest.is_empty(), "{file}: {rest:?}");
        }
        let setup = &scanned
            .report()
            .tools
            .iter()
            .find(|t| t.id == tool)
            .unwrap()
            .setups[0];
        let mut mode = false;
        for item in setup.kinds.iter().flat_map(|kind| &kind.items) {
            let Detail::Declaration(row) = &item.detail else {
                continue;
            };
            assert_ne!(row.state, State::Invalid, "{}", item.name);
            if item.name == "gateway.auth.mode" {
                let Some(Content::Setting(setting)) = &row.content else {
                    panic!()
                };
                assert_eq!(setting.doc_key.as_deref(), Some("gateway.auth.mode"));
                mode = true;
            }
            assert!(!item.name.starts_with("agents.entries."));
        }
        assert!(mode);
    }
}
