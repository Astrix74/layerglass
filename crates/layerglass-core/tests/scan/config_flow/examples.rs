//! Each fictional declaration lives in its tool's directory. Several tools share the same skill.
use crate::fixtures::Fixture;
use layerglass_core::model::ToolId;

pub const SHARED_READERS: &[&str] = &[
    "codex",
    "openCode",
    "zCode",
    "kimiCode",
    "openClaw",
    "antigravityCli",
];
pub const SHARED_SKILL: &str = ".agents/skills/review/SKILL.md";
const REVIEW: &str = "---\nname: review\ndescription: Review changes\nlicense: MIT\n---\nReview.";

pub fn shared(f: &Fixture) {
    f.home(SHARED_SKILL, REVIEW);
}

pub fn populate(id: ToolId, f: &Fixture) {
    let info = id.descriptor().unwrap();
    match info.key {
        "claudeCode" => claude(f),
        "codex" => codex(f),
        "kimiCode" => kimi(f),
        "openCode" => opencode(f),
        "zCode" => zcode(f),
        "openClaw" => openclaw(f),
        "antigravityCli" => antigravity(f),
        _ => {
            let missing: Vec<_> = id.kind_infos().iter().map(|k| &k.name.zh).collect();
            panic!(
                "{} has no sample configuration for these kinds: {missing:?}",
                info.name
            );
        }
    }
}

fn claude(f: &Fixture) {
    let folder = ".claude/plugins/cache/local/example/1.0.0";
    let installed = serde_json::json!({
        "version": 2,
        "plugins": {"example@local": [{
            "scope": "user", "version": "1.0.0", "installPath": f.path(folder)
        }]}
    });
    f.home(
        ".claude/plugins/installed_plugins.json",
        &installed.to_string(),
    );
    f.home(&format!("{folder}/.claude-plugin/plugin.json"),
        r#"{"name":"example","lspServers":{"example":{"command":"test-lsp","extensionToLanguage":{".ex":"example"}}}}"#);
    f.home(
        ".claude/settings.json",
        r#"{
        "enabledPlugins":{"example@local":true},"crossSessionInbound":"hold","outputStyle":"Brief",
        "hooks":{"Stop":[{"hooks":[{"type":"command","command":"fixture-hook"}]}]}
    }"#,
    );
    f.home(
        ".claude.json",
        r#"{"mcpServers":{"sample":{"command":"fixture-server"}}}"#,
    );
    f.home(".claude/rules/review.md", "Check examples.");
    f.home(
        ".claude/output-styles/brief.md",
        "---\nname: Brief\ndescription: Concise\n---\nShort.",
    );
    f.home(
        ".claude/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Review changes\n---\nReview.",
    );
    f.home(
        ".claude/workflows/review.js",
        "export const meta = { name:'review', description:'Check changes' }",
    );
    f.home(&format!("{folder}/skills/review/SKILL.md"), REVIEW);
}

fn codex(f: &Fixture) {
    f.home(
        ".codex/config.toml",
        r#"model = "sample"
[mcp_servers.example]
command = "fixture-server"
[plugins."example@local"]
enabled = true
"#,
    );
    f.home(".codex/AGENTS.md", "Check examples.");
    f.home(".codex/memories/MEMORY.md", "Test.");
    f.home(
        ".codex/agents/reviewer.toml",
        "name='reviewer'\ndescription='Reviews'\ndeveloper_instructions='Review.'",
    );
    f.home(
        ".codex/plugins/cache/local/example/local/.codex-plugin/plugin.json",
        r#"{"name":"example"}"#,
    );
    f.home(
        ".codex/hooks.json",
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"fixture-hook"}]}]}}"#,
    );
    f.home(
        ".codex/rules/example.rules",
        "prefix_rule(pattern = [\"example\"], decision = \"prompt\")\n",
    );
}

fn kimi(f: &Fixture) {
    f.home(".kimi-code/AGENTS.md", "Check examples.");
    f.home(".kimi-code/agents/review.md", REVIEW);
    f.home(
        ".kimi-code/config.toml",
        "default_model = 'sample'\n[[hooks]]\nevent = 'Stop'\ncommand = 'fixture-hook'\n",
    );
    f.home(
        ".kimi-code/mcp.json",
        r#"{"mcpServers":{"sample":{"command":"fixture-server"}}}"#,
    );
    let folder = ".kimi-code/plugins/managed/notes";
    let record = serde_json::json!({
        "plugins":[{"id":"notes","root":f.path(folder),"enabled":true}]
    });
    f.home(".kimi-code/plugins/installed.json", &record.to_string());
    f.home(
        &format!("{folder}/kimi.plugin.json"),
        r#"{"name":"notes","version":"1.0.0","commands":"./commands"}"#,
    );
    f.home(&format!("{folder}/commands/publish.md"), "Publish notes.");
}

fn opencode(f: &Fixture) {
    f.home(".config/opencode/AGENTS.md", "Check examples.");
    f.home(".config/opencode/agents/review.md", REVIEW);
    f.home(".config/opencode/plugins/notes.ts", "export default {}");
    f.home(
        ".config/opencode/plugins/packed/package.json",
        r#"{"name":"packed","version":"1.2.3","description":"package","main":"index.js"}"#,
    );
    f.home(
        ".config/opencode/plugins/packed/index.js",
        "export default {}",
    );
    f.home(
        ".config/opencode/opencode.json",
        r#"{
            "model":"example/test",
            "mcp":{"servers":{"sample":{"type":"local","command":["fixture-server"]}}}
        }"#,
    );
}

fn zcode(f: &Fixture) {
    f.home(".zcode/AGENTS.md", "Check examples.");
    f.home(".zcode/agents/review.md", REVIEW);
    let config = serde_json::json!({
        "model":{"main":"example/test"},
        "mcp":{"servers":{"sample":{"command":"fixture-server"}}},
        "hooks":{"enabled":true,"events":{"Stop":[{"hooks":[{"type":"command","command":"fixture-hook"}]}]}},
        "plugins":{"dirs":[f.path("tools/notes")]}
    });
    f.home(".zcode/cli/config.json", &config.to_string());
    f.home(
        "tools/notes/.zcode-plugin/plugin.json",
        r#"{"name":"notes","version":"1.0.0"}"#,
    );
}

fn openclaw(f: &Fixture) {
    f.home(".openclaw/workspace/AGENTS.md", "Check examples.");
    f.home(
        ".openclaw/openclaw.json",
        r#"{
            gateway:{port:8000},
            agents:{entries:{main:{}}},
            mcp:{servers:{sample:{command:'fixture-server'}}},
            hooks:{internal:{entries:{audit:{}}}},
            plugins:{entries:{notes:{enabled:true}}}
        }"#,
    );
    f.home(
        ".openclaw/hooks/audit/HOOK.md",
        "---\nname: audit\ndescription: Audit\nmetadata: {\"openclaw\":{\"events\":[\"command\"]}}\n---\n",
    );
    f.home(
        ".openclaw/hooks/audit/handler.ts",
        "export default () => {}",
    );
    f.home(
        ".openclaw/extensions/notes/openclaw.plugin.json",
        r#"{"id":"notes","version":"1.0.0","configSchema":{}}"#,
    );
    f.home(".openclaw/extensions/notes/index.ts", "export default {}");
    f.home(
        ".openclaw/extensions/pack/.claude-plugin/plugin.json",
        r#"{"name":"pack"}"#,
    );
    f.home(
        ".openclaw/extensions/pack/.lsp.json",
        r#"{"rust":{"command":"fixture-analyzer"},"remote":{"url":"https://example.invalid"}}"#,
    );
}

fn antigravity(f: &Fixture) {
    f.home(".gemini/GEMINI.md", "Check examples.");
    f.home(
        ".gemini/antigravity-cli/settings.json",
        r#"{"verbosity":"low"}"#,
    );
    f.home(".gemini/config/agents/review.md", REVIEW);
    f.home(
        ".gemini/config/global_workflows/publish.md",
        "Publish notes.",
    );
    f.home(
        ".gemini/config/hooks.json",
        r#"{"audit":{"Stop":[{"command":"fixture-hook"}]}}"#,
    );
    f.home(
        ".gemini/config/mcp_config.json",
        r#"{"mcpServers":{"sample":{"command":"fixture-server"}}}"#,
    );
    f.home(
        ".gemini/config/plugins/notes/plugin.json",
        r#"{"name":"notes","version":"1.0.0"}"#,
    );
}
