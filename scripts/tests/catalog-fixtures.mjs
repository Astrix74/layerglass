import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { SOURCES } from "../catalog/codex-shapes.mjs";
import { withTexts } from "../catalog/texts.mjs";

export async function offlineTables(t, tool, tables, pages, keys) {
  const root = mkdtempSync(join(tmpdir(), "catalog-pages-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const [name, content] of Object.entries(pages)) {
    const path = join(root, tool, name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, content);
  }
  return tables(root, (file) => (file.endsWith("/settings.json") ? { keys } : {}));
}

export async function offlineKeys(t, tool, tables, pages, key) {
  const keys = [{ key, topic: "old", en: "Prior", zh: "原有", source: "old" }];
  const result = await offlineTables(t, tool, tables, pages, keys);
  return withTexts(result[0].lists[1].rows, "key", keys).items;
}

export const row = (name, text = "Label") => `| \`${name}\` | ${text} |\n`;
export const section = (name, field = "name") => `## ${name}\n${row(field)}`;

export const antigravityPages = {
  "settings.json": JSON.stringify({ properties: { volume: { description: "Voice level" } } }),
  "CHANGELOG.md":
    "## 1.0\n`terminalTitle` effect\n`showHeadlessSessions` toggle\n`metadata.icon` badge\n`hidden` in frontmatter",
  "skills.md": section("Frontmatter fields"),
  "subagents.md": section("Frontmatter configuration (YAML)"),
  "hooks.md":
    section("Hook definition fields", "Test") +
    section("Supported events", "Test") +
    section("Hook handler configuration", "run") +
    "A regular expression in `matcher`.",
  "build-plugins.md":
    section("Field reference") +
    section("Agent skills", "extra") +
    section("Subagents", "flag") +
    '\n"extensions": {\n"com.google.antigravity": {}\nDeclare `variables` here.\nPlease specify a `type`.',
  "mcp.md": `${section("MCP configuration properties", "command")}\`serverUrl\` or \`url\` also works.`,
};

export const kimiConfig =
  [
    "Top-level fields",
    "model_overrides",
    "thinking",
    "loop_control",
    "auto_review",
    "token_counting",
    "task",
    "subagent",
    "swarm",
    "mcp",
    "identity",
    "tools",
    "read",
    "image",
    "database",
    "watch",
    "Subagent model pool",
    "workspace trust",
    "[workspace]",
    "services",
    "providers",
    "tui.toml",
  ]
    .map((name) => section(name))
    .join("") +
  `
A legacy \`background\` group.
Each entry in the \`providers\` section.
Each entry describes one custom registry.
Each entry in the \`models\` section.
Use \`skills\` here.
\`permission\` sets a value.
Set \`dangerous_command_guard = true\`.
\`environments\` declares names.
The optional top-level \`default\`.
The removed global-search keys.
A \`beta = true\` flag.
`;

export const kimiPolicy = section("[demo]", "limit") + section("Full server definitions");
export const kimiFlag =
  "const DEMO_FLAG_ID = 'demo';\nid: DEMO_FLAG_ID,\ntitle: 'Button',\ndescription: 'Show a button',";
export const kimiPages = {
  "docs/en/configuration/config-files.md": kimiConfig,
  "docs/en/configuration/managed-policy.md": kimiPolicy,
  "docs/en/customization/skills.md": section("Frontmatter Fields"),
  "docs/en/customization/agents.md": section("Agent File Format"),
  "docs/en/customization/hooks.md": section("Configuration") + section("Event Reference"),
  "docs/en/customization/plugins.md": `${section("Plugin Manifest")}## Writing a Command File\n- \`label\` title`,
  "docs/en/release-notes/changelog.md": "`mermaid = 1` in tui.toml",
  ...Object.fromEntries(
    [
      "features/notify/flag",
      "features/tower/flag",
      "features/tower/tower",
      "features/tokenCounting/flag",
      "agent/media/flag",
      "features/autoReview/flag",
      "features/promptPrediction/promptPrediction",
      "app/sessionIndex/flag",
      "features/tuiDom/flag",
    ].map((path, i) => [`packages/agent-core-v2/src/${path}.ts`, i === 0 ? kimiFlag : ""]),
  ),
};

export const codexSources = {
  ...Object.fromEntries(SOURCES.map((path) => [path, ""])),
  "config/src/config_toml.rs": "pub struct ConfigToml {\n    pub level: Option<Level>,\n}\n",
  "config/src/types.rs": "pub enum Level {\n    Low,\n    High,\n}\n",
  "features/src/lib.rs": "pub struct FeaturesToml {\n}\n",
};
export const codexSchema = {
  definitions: { Level: { type: "string", enum: ["low", "high"] } },
  properties: {
    level: { $ref: "#/definitions/Level" },
    features: { type: "object", properties: { demo: { type: "boolean" } } },
  },
};

const object = (name, body = "active: z.boolean(),") => `const ${name} = z.object({\n  ${body}\n});\n`;
const html = (name) => `<table><tr><td><code>${name}</code></td><td>Example</td></tr></table>`;
export const zcodeSchema =
  object("ZCodeConfigFileSchema", "view: viewSchema.optional(),") +
  object("viewSchema") +
  [
    "mcpServerBaseSchema",
    "mcpStdioServerSchema",
    "mcpHttpServerSchema",
    "mcpSseServerSchema",
    "hookProcessSchema",
    "hookCommandSchema",
  ]
    .map((name) => object(name))
    .join("") +
  ".transform((matcher) => matcher)";
export const zcodePages = {
  "apps/zcode-cli/packages/adapters/src/config/schema.ts": zcodeSchema,
  "apps/zcode-cli/packages/bootstrap/src/app/legacy-cli-model-config.ts": object(
    "legacyRootSchema",
    "model: z\n    .object({\n      demo: modelSelectionSchema.optional(),\n    }),\n  provider: z.string(),",
  ),
  "apps/zcode-cli/docs/usage/03-config.md": "旧版本 `model` 与 `provider`。",
  "packages/provider-node/src/provider-config-file-codec.ts": "  defaultModelSelection: modelSelectionSchema,",
  "packages/shared/src/subagent-profile-parser.ts": "  const text = frontmatter.title;",
  "apps/zcode-cli/packages/contracts/src/plugins/index.ts": "/** 插件 UI 支持 ui.surfaces */",
  "packages/provider/src/config/rule-data-schema.ts": `${object("providerConfigRuleSchema")}providerConfigDataSchema.omit({ builtinModelIds: true })`,
  "packages/provider/src/config/provider-data-schema.ts": object("providerConfigDataSchema"),
  "plugin.html": `${html("when_to_use")}${html("argument-hint")}${html("userConfig")}<p>channels and lspServers</p>`,
  "hooks.html": html("SessionStart"),
  "subagents.html": html("thoughtLevel"),
};

const help = (type, key) => `export const FIELD_${type} = {\n  "${key}": "Hint",\n};`;
const note = (key) => `## ${key}\nExample\n`;
const notes = (keys) => keys.split(" ").map(note).join("");
export const openClawPages = {
  "src/config/schema.help.ts": help("HELP", "demo"),
  "src/config/schema.labels.ts": help("LABELS", "toggle"),
  "src/agents/sessions/settings-manager.ts":
    "  mode() {\n    return this.settings.image?.mode ?? 1;\n  }\n  on() {\n    return this.settings.retry?.enabled;\n  }",
  "docs/tools/skills.md": `${section("SKILL.md format")}\`metadata\` can be blank.`,
  "src/skills/discovery/command-specs.ts": "  read(frontmatter.demo)",
  "docs/automation/hooks/writing-hooks.md": "### HOOK.md format\n---\nname: fake\n---",
  "docs/automation/hooks/event-types.md": section("Event types", "stop"),
  "docs/plugins/manifest.md": section("Top-level field reference", "demo"),
  "src/plugins/manifest-types.ts": "  controlUi?: Label;\n  decisionModels?: Value;",
  "src/config/zod-schema.agent-entry-base.ts": object("AgentEntryBaseSchema"),
  "src/config/zod-schema.agent-runtime.ts": object("AgentEntrySchema"),
  "src/config/zod-schema.agents.ts": "AgentEntrySchema.omit({id:true}).extend({default: flag})",
  "src/config/zod-schema.core.ts": object("ModelProviderSchema"),
  "src/config/zod-schema.mcp-server.ts": object("McpServerSchema"),
  "docs/gateway/config-agents/models.md": notes(
    "agents.defaults.params agents.defaults.verboseDefault agents.defaults.toolProgressDetail agents.defaults.reasoningDefault agents.defaults.elevatedDefault",
  ),
  "docs/gateway/config-agents/messages-and-talk.md": notes("tts.auto tts.summaryModel tts.modelOverrides"),
  "docs/gateway/config-agents/workspace-and-bootstrap.md": note("agents.defaults.userTimezone"),
  "docs/gateway/config-agents/heartbeat-compaction-and-streaming.md": notes(
    "agents.defaults.contextPruning agents.defaults.promptCacheKeepWarm",
  ),
  "docs/gateway/config-tools/sessions-and-subagents.md": note("tools.sessions_spawn"),
  "docs/gateway/config-tools/tool-policy.md": notes("tools.toolsBySender tools.gatewayPolicy"),
  "docs/gateway/config-extensions.md": notes("skills.allowBundled skills.entries.<name> skills.install skills.limits"),
  "docs/gateway/config-observability.md": "- `maxFileBytes`: File size",
  "docs/gateway/config-automation.md": note("cron.failureAlert"),
  "docs/gateway/config-secrets-env.md": note("Config includes ($include)"),
};
