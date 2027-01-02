//! Creates tool files in the temporary home folder and installation receipts under the temporary
//! system root. Shared projects and skills let merge tests verify sources across tools.
use crate::fixtures::Fixture;

type Case = (&'static str, &'static str, fn(&Fixture));
pub const CASES: [Case; 7] = [
    ("claude", "claude-code", claude),
    ("codex", "codex", codex),
    ("kimi", "kimi-code", kimi),
    ("opencode", "opencode", opencode),
    ("zcode", "zcode", zcode),
    ("openclaw", "openclaw", openclaw),
    ("antigravity", "antigravity-cli", antigravity),
];

const SKILL: &str = "---\nname: lint\ndescription: check code\n---\nreview";

pub fn prepare(f: &Fixture, case: &str) {
    f.home("repo/AGENTS.md", "project");
    f.home("repo/.git/HEAD", "ref: refs/heads/main\n");
    f.home(".agents/skills/lint/SKILL.md", SKILL);
    f.home("repo/.agents/skills/lint/SKILL.md", SKILL);
    for (name, package, build) in CASES {
        if case != "all" && case != name {
            continue;
        }
        // Use two independent targets without creating or running executables. OpenCode has both
        // desktop and terminal installations. Its rules were checked against 2.x.
        let (version, second) = if name == "opencode" {
            ("2.6.7", "opencode-desktop")
        } else {
            ("1.2.3", package)
        };
        f.system(
            &format!("opt/homebrew/Cellar/{package}/{version}/receipt"),
            "",
        );
        f.system(&format!("usr/local/Caskroom/{second}/2.3.4/receipt"), "");
        build(f);
    }
}

fn claude(f: &Fixture) {
    f.home(".claude/settings.json", r#"{"model":"base","env":{"ANTHROPIC_API_KEY":"fixture-private-key"},"enabledPlugins":{"review@sample":false}}"#);
    f.home(
        ".claude.json",
        r#"{"mcpServers":{"lint":{"command":"check"}},"disabledMcpServers":["lint"]}"#,
    );
    f.home(".claude/CLAUDE.md", "@missing.md");
    f.home("repo/CLAUDE.md", "@AGENTS.md");
    f.home(
        "repo/.claude/settings.json",
        r#"{"model":"project","disabledMcpjsonServers":["audit"]}"#,
    );
    f.home(
        "repo/.mcp.json",
        r#"{"mcpServers":{"audit":{"command":"check"}}}"#,
    );
    f.home("repo/.claude/settings.local.json", "{");
    f.link(&f.path(".agents/skills/lint"), ".claude/skills/lint");
    f.link(&f.path("missing"), ".claude/agents/broken.md");
    f.home("repo/.claude/skills/lint/SKILL.md", SKILL);
}

fn codex(f: &Fixture) {
    f.home(".codex/config.toml", "model='base'\n[mcp_servers.lint]\ncommand='check'\nenabled=false\n[mcp_servers.lint.env]\nAPI_KEY='fixture-private-key'\n");
    f.home(".codex/AGENTS.md", "fallback");
    f.link(&f.home("guide.md", "custom"), ".codex/AGENTS.override.md");
    f.home(".codex/hooks.json", "{");
    f.link(&f.path("missing"), ".codex/agents/broken.toml");
    f.home(
        "repo/.codex/config.toml",
        "model='project'\n[mcp_servers.lint]\ncommand='local'",
    );
}

fn kimi(f: &Fixture) {
    f.home(".kimi-code/config.toml", "api_key='fixture-private-key'");
    f.home(
        ".kimi-code/mcp.json",
        r#"{"mcpServers":{"lint":{"command":"check"},"invalid":{}}}"#,
    );
    f.home(
        "repo/.kimi-code/mcp.json",
        r#"{"mcpServers":{"lint":{"enabled":false}}}"#,
    );
    let root = f.path(".kimi-code/plugins/managed/notes");
    f.home(
        ".kimi-code/plugins/installed.json",
        &serde_json::json!({"plugins":[{"id":"notes","root":root,"enabled":true}]}).to_string(),
    );
    f.home(
        ".kimi-code/plugins/managed/notes/kimi.plugin.json",
        r#"{"name":"notes","version":"1.0.0","skills":"./skills","commands":"./commands","systemPrompt":"Be brief.",
"hooks":[{"event":"Stop","command":"check"}],"mcpServers":{"lint":{"url":"https://example.org/mcp","bearerTokenEnvVar":"TOKEN"}}}"#,
    );
    f.home(
        ".kimi-code/plugins/managed/notes/skills/lint/SKILL.md",
        SKILL,
    );
    f.home(".kimi-code/plugins/managed/notes/commands/tag.md", "Tag it");
    f.home("broken/tui.toml", "");
    f.home("broken/config.toml", "[");
    f.link(
        &f.home(".kimi-code/guide.md", "rules"),
        ".kimi-code/AGENTS.md",
    );
    f.link(&f.path("missing"), ".kimi-code/SYSTEM.md");
}

fn opencode(f: &Fixture) {
    f.home(
        ".config/opencode/opencode.jsonc",
        r#"{ // user
"model":"base","snapshot":true,"token":"fixture-private-key",
"mcp":{"lint":{"type":"local","command":["check"]},"invalid":{}}}"#,
    );
    f.home(".config/opencode/tui.json", "{}");
    f.link(
        &f.home(".config/opencode/guide.md", "rules"),
        ".config/opencode/AGENTS.md",
    );
    f.link(&f.path("missing"), ".config/opencode/agents/broken.md");
    f.home("opencode.json", "{");
    f.home("repo/opencode.json", r#"{"model":"project","instructions":["docs/*.md","../other.md"],"mcp":{"servers":{"lint":{"type":"remote","url":"https://example.invalid","disabled":true}}}}"#);
    f.home("repo/docs/guide.md", "project");
    f.home("repo/.opencode/opencode.jsonc", r#"{"snapshots":false}"#);
    f.system(
        "Library/Application Support/opencode/opencode.json",
        r#"{"model":"managed"}"#,
    );
}

fn zcode(f: &Fixture) {
    f.home(".zcode/cli/config.json", r#"{"token":"fixture-private-key","mcp":{"servers":{"lint":{"command":"check"},"off":{"command":"check","enabled":false}}}}"#);
    f.home(".agents/mcp.json", "{");
    f.home("broken/cli/config.json", "{");
    f.home(
        "repo/.zcode/config.json",
        r#"{"mcp":{"servers":{"lint":{"command":"local"},"invalid":{}}}}"#,
    );
    f.link(&f.home(".zcode/guide.md", "rules"), ".zcode/AGENTS.md");
    f.link(&f.path("missing"), ".zcode/skills/gone");
    f.home(
        "repo/zcode.json",
        r#"{"hooks":{"enabled":true,"events":{"Stop":[{"hooks":[{"type":"command","command":"check"}]}]}}}"#,
    );
    f.home(
        ".zcode/v2/provider_config.json",
        r#"{"config":{"providerConfigRules":{"providerRules":[{"providerId":"team","config":{"apiKey":"fixture-private-key"}}]}}}"#,
    );
    f.home(".zcode/agents/audit.md", SKILL);
    f.home("repo/.zcode/agents/audit.md", SKILL);
    f.home("repo/.zcode/commands/team/ship.md", "ship the release");
    // The bundled `pdf` plugin is on by default. The other plugin is off.
    let store = ".zcode/cli/plugins";
    let official = format!("{store}/cache/zcode-plugins-official");
    let entries = ["pdf", "design"].map(|name| {
        let folder = format!("{official}/{name}/1.0.0");
        f.home(
            &format!("{folder}/.zcode-plugin/plugin.json"),
            &format!(r#"{{"name":"{name}","version":"1.0.0","description":"Work with {name}"}}"#),
        );
        f.home(&format!("{folder}/skills/{name}/SKILL.md"), SKILL);
        serde_json::json!({ "name": name, "cachePath": f.path(&folder) })
    });
    f.home(
        &format!("{official}/pdf/1.0.0/.mcp.json"),
        r#"{"mcpServers":{"viewer":{"command":"node","env":{"API_KEY":"fixture-private-key"}}}}"#,
    );
    let bundled = serde_json::json!({ "version": 1, "manifest": { "plugins": entries } });
    f.home(
        &format!("{store}/marketplaces/zcode-plugins-official/bundled-marketplace.json"),
        &bundled.to_string(),
    );
}

fn openclaw(f: &Fixture) {
    // The tool's own configuration selects the workspace. External projects don't participate. A
    // separate damaged setup tests the failure case.
    f.home(".openclaw/openclaw.json",r#"{ $include:'base.json5', gateway:{ auth:{ token:'fixture-private-key' }, port:8000 }, mcp:{ servers:{ lint:{ enabled:false }, invalid:{} } }, agents:{ entries:{ main:{} } }, hooks:{ internal:{ entries:{ 'session-memory':{} } } }, plugins:{ entries:{ notes:{ enabled:false } } } }"#);
    f.home(
        ".openclaw/base.json5",
        r#"{gateway:{port:9000},mcp:{servers:{lint:{command:'check'}}}}"#,
    );
    f.link(
        &f.home(".openclaw/workspace/guide.md", "rules"),
        ".openclaw/workspace/AGENTS.md",
    );
    f.link(&f.path("missing"), ".openclaw/workspace/SOUL.md");
    f.home(".openclaw/workspace/skills/lint/SKILL.md", SKILL);
    f.home(
        ".openclaw/extensions/notes/openclaw.plugin.json",
        r#"{"id":"notes","configSchema":{}}"#,
    );
    f.home(".openclaw/extensions/notes/index.js", "");
    // The built-in agent's personal and project settings declare the same key.
    f.home(
        ".openclaw/agents/main/agent/settings.json",
        r#"{"transport":"sse","images":{"blockImages":true},"mcpServers":{"docs":{"command":"check","env":{"TOKEN":"fixture-private-key"}}}}"#,
    );
    f.home(
        ".openclaw/workspace/.openclaw/settings.json",
        r#"{"transport":"auto"}"#,
    );
    // A workspace skill takes precedence over a plugin bundle skill with the same name. Commands,
    // servers, and JSON hooks each have their own result.
    let pack = ".openclaw/extensions/pack";
    f.home(
        &format!("{pack}/.claude-plugin/plugin.json"),
        r#"{"name":"pack","description":"Team tools"}"#,
    );
    f.home(&format!("{pack}/skills/lint/SKILL.md"), SKILL);
    f.home(&format!("{pack}/commands/ship.md"), "ship");
    f.home(&format!("{pack}/hooks/hooks.json"), "{}");
    f.home(
        &format!("{pack}/.mcp.json"),
        r#"{"mcpServers":{"lint":{"command":"check"},"notes":{"command":"notes","env":{"TOKEN":"fixture-private-key"}}}}"#,
    );
    f.home("broken/openclaw.json", "{");
}

fn antigravity(f: &Fixture) {
    f.home(
        ".gemini/antigravity-cli/settings.json",
        r#"{"token":"fixture-private-key","hooks":{},"verbosity":"low","trustedWorkspaces":["~/repo"]}"#,
    );
    f.home(
        ".gemini/config/plugins/notes/plugin.json",
        r#"{"name":"notes","version":"1.0.0"}"#,
    );
    f.home(".gemini/config/plugins/notes/skills/lint/SKILL.md", SKILL);
    f.home(
        ".gemini/config/config.json",
        r#"{"plugins":{"notes":{"enabled":false}}}"#,
    );
    f.home(
        ".gemini/config/mcp_config.json",
        r#"{"mcpServers":{"lint":{"command":"check"},"off":{"command":"check","disabled":true}}}"#,
    );
    f.home(
        "repo/.agents/mcp_config.json",
        r#"{"mcpServers":{"lint":{"command":"local"}}}"#,
    );
    f.home(
        "repo/.agents/skills.json",
        r#"{"entries":[{"path":"team"}]}"#,
    );
    f.home("repo/team/lint/SKILL.md", SKILL);
    f.home("repo/.agents/rules.json", "{");
    f.link(&f.home(".gemini/guide.md", "rules"), ".gemini/GEMINI.md");
    f.link(&f.path("missing"), ".gemini/config/hooks.json");
}
