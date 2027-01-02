// Checks OpenClaw configuration help, display names, item declarations, and Markdown reference tables.
import { plain, referenceRows, sections, sourceLine } from "./markdown.mjs";
import { toolPage, verifiedVersion } from "./pages.mjs";
import { declaredFields, fieldsTable, settingsTable } from "./texts.mjs";

/** Registers settings found only where they're validated or used, grouped by source file. */
function inferred(file, keys) {
  return Object.fromEntries(keys.split(" ").map((key) => [key, `src/config/zod-schema.${file}.ts`]));
}

const manual = {
  "agents.list": "src/config/implicit-agent-roster.ts",
  "tts.enabled": "src/tts/tts-settings.ts",
  ...inferred(
    "agent-defaults-base",
    "agents.defaults.silentReply agents.defaults.thinkingDefault agents.defaults.blockStreamingDefault agents.defaults.blockStreamingBreak agents.defaults.timeoutSeconds agents.defaults.mediaMaxMb agents.defaults.maxConcurrent",
  ),
  ...inferred("agent-defaults", "agents.defaults.blockStreamingChunk agents.defaults.blockStreamingCoalesce"),
  ...inferred("core", "tts.mode tts.provider tts.maxTextLength tts.timeoutMs secrets.providers secrets.defaults"),
  ...inferred("channels-config", "channels.<name>"),
  ...inferred("root-shape", "accessGroups.<name> cron.triggers browser.extraArgs"),
  ...inferred("gateway", "gateway.github gateway.projects"),
};

/**
 * Reads strings by following imports within the same directory from the help and label entry points. Never evaluates
 * expressions in templates.
 */
export async function openClawRecords(page) {
  const labels = new Map();
  const help = new Map();
  const files = new Set(["schema.help", "schema.labels"]);
  for (const file of files) {
    const source = await page(`src/config/${file}.ts`);
    const before = files.size;
    for (const [, path] of source.matchAll(/import \{ \w+_FIELD_(?:HELP|LABELS) \} from "\.\/([\w.-]+)\.js"/g))
      files.add(path);
    const projected = source.match(/projectConfigFieldMetadata\((\w+), "(\w+)"\)/);
    if (projected) {
      const [, name, group] = projected;
      for (const [field, body] of declaredFields(source, name)) {
        const text = Array.from(body.matchAll(/\bhelp: (["'])(.+)\1,/g), (m) => m[2]).at(-1);
        if (!text) throw new Error(`OpenClaw: no help for ${group}.${field}`);
        help.set(`${group}.${field}`, text);
      }
      continue;
    }
    const records = source.matchAll(/export const \w*FIELD_(HELP|LABELS)\b[^=]*= \{([\s\S]*?)\n\}/g);
    let found = 0;
    for (const [, type, body] of records) {
      const entries = type === "HELP" ? help : labels;
      const lines = Array.from(body.matchAll(/^ {2}"?([\w.*$[\]-]+)"?:\s*(["'`])(.+)\2,/gm));
      if (lines.length !== (body.match(/^ {2}(?!\.\.\.)\S[^\n]*:/gm) ?? []).length)
        throw new Error(`OpenClaw: check records in ${file}`);
      for (const [, key, , text] of lines) {
        entries.set(key, text);
        found++;
      }
    }
    if (!found && files.size === before) throw new Error(`OpenClaw: no records in ${file}`);
  }
  if (!help.size || !labels.size) throw new Error("OpenClaw: missing help or labels");
  return new Map([...labels, ...help]);
}

/** Prefers dedicated reference sections where available for keys missing from the help table. */
async function referenceKeys(records, page) {
  const docs = {
    "config-agents/models":
      "agents.defaults.params agents.defaults.verboseDefault agents.defaults.toolProgressDetail agents.defaults.reasoningDefault agents.defaults.elevatedDefault",
    "config-agents/messages-and-talk": "tts.auto tts.summaryModel tts.modelOverrides",
    "config-agents/workspace-and-bootstrap": "agents.defaults.userTimezone",
    "config-agents/heartbeat-compaction-and-streaming":
      "agents.defaults.contextPruning agents.defaults.promptCacheKeepWarm",
    "config-tools/sessions-and-subagents": "tools.sessions_spawn",
    "config-tools/tool-policy": "tools.toolsBySender tools.gatewayPolicy",
    "config-extensions": "skills.allowBundled skills.entries.<name> skills.install skills.limits",
    "config-observability": "logging.maxFileBytes",
    "config-automation": "cron.failureAlert",
    "config-secrets-env": "$include",
  };
  for (const [file, keys] of Object.entries(docs)) {
    const md = await page(`docs/gateway/${file}.md`);
    for (const key of keys.split(" ")) {
      if (records.has(key)) continue;
      const title = key === "$include" ? "Config includes ($include)" : key;
      const part = sections(md).find((s) => s.heading === title);
      const field = key.split(".")[1] === "entries" ? "entries" : key.split(".").at(-1);
      const lines = part
        ? part.lines.join("\n").trim().split("\n\n").slice(0, 1)
        : md.split(/\n(?=\S)/).filter((line) => line.startsWith(`- \`${field}\``) || line.startsWith(`- \`${field}.`));
      const text = plain(lines.join(" "));
      if (!text) throw new Error(`OpenClaw: check ${key} in ${file}`);
      records.set(key, text);
    }
  }
}

/**
 * Lists settings to the second level as shown in the interface, with one more level for a few groups. Lists each array
 * and named collection only once.
 */
export function openClawKeys(records) {
  const groups = new Set(["agents.defaults", "gateway.auth", "hooks.internal", "plugins.slots", "skills.load"]);
  const named = ["models.providers", "plugins.entries", "skills.entries", "hooks.internal.entries"];
  const rows = new Map();
  for (const [path, text] of records) {
    const parts = path.split("[]")[0].split(".");
    const pair = parts.slice(0, 2).join(".");
    // Agents and servers each have their own field table. The `tui` and `web` keys appear only in interface metadata.
    if (["agents.entries", "mcp.servers"].includes(pair) || ["tui", "web"].includes(parts[0])) continue;
    const collection = named.find((prefix) => path === prefix || path.startsWith(`${prefix}.`));
    const key = collection
      ? `${collection}.<name>`
      : parts
          .slice(0, groups.has(pair) ? 3 : 2)
          .join(".")
          .replace("*", "<name>");
    if (groups.has(key)) continue;
    const direct = records.get(key) ?? records.get(key.replace("<name>", "*")) ?? records.get(collection);
    rows.set(key, direct ?? [rows.get(key), text].filter(Boolean).join(" "));
  }
  const parents = new Set(Array.from(rows.keys(), (key) => key.split(".").slice(0, -1).join(".")));
  const keys = Array.from(rows, ([key, text]) => ({ key, text })).filter((row) => !parents.has(row.key));
  if (!keys.length) throw new Error("OpenClaw: no settings");
  return keys;
}

/**
 * Lists only built-in agent settings the code reads. The program disables the session's own retries, so the three retry
 * settings have no effect.
 */
export function agentKeys(manager) {
  const unused = new Set(["retry.enabled", "retry.maxRetries", "retry.baseDelayMs"]);
  const rows = new Map();
  for (const [line, path] of manager.matchAll(/^.*\bthis\.settings\.([\w?.]+).*$/gm)) {
    const key = path.replaceAll("?", "");
    if (!unused.has(key) && !rows.has(key)) rows.set(key, line.trim());
  }
  if (!rows.size) throw new Error("OpenClaw: no agent settings");
  return Array.from(rows, ([key, text]) => ({ key, text }));
}

/**
 * Determines fields from the item's configuration declaration. Checks the declaration itself when the help table lacks
 * a description.
 */
function entry(records, prefix, fields) {
  for (const field of fields.keys()) {
    const text = records.get(`${prefix}.*.${field}`);
    if (text) fields.set(field, text);
  }
  return fields;
}

/** Uses separate sources for the fields of skills, commands, hooks, and plugins. */
function openClawFields(
  records,
  [skills, commands, hooks, events, manifest, types, base, runtime, agents, models, servers],
) {
  const skill = referenceRows(skills, "SKILL.md format");
  skill.set("metadata", sourceLine(skills, /`metadata` can be/));
  const command = new Map();
  for (const [line, field] of commands.matchAll(/^ +.*frontmatter(?:\.|\[")([\w-]+).*$/gm)) command.set(field, line);
  const subagent = new Map([
    ...declaredFields(base, "AgentEntryBaseSchema"),
    ...declaredFields(runtime, "AgentEntrySchema"),
  ]);
  subagent.delete("id");
  subagent.set("default", sourceLine(agents, /AgentEntrySchema\.omit.*default:/));
  const hook = new Map();
  const header = hooks.match(/### HOOK\.md format[\s\S]*?\n---\n([\s\S]*?)\n---/)?.[1] ?? "";
  for (const [line, field] of header.matchAll(/^([\w-]+):.*$/gm)) hook.set(field, line);
  const plugin = referenceRows(manifest, "Top-level field reference");
  for (const field of ["controlUi", "decisionModels"])
    if (!plugin.has(field)) plugin.set(field, sourceLine(types, new RegExp(`^  ${field}\\?:`)));
  return {
    skill,
    command,
    subagent: entry(records, "agents.entries", subagent),
    provider: entry(records, "models.providers", declaredFields(models, "ModelProviderSchema")),
    mcpServer: entry(records, "mcp.servers", declaredFields(servers, "McpServerSchema")),
    hook,
    hookEvent: referenceRows(events, "Event types"),
    plugin,
  };
}

/** Uses the same relative paths for source files and documentation from the same version. */
export async function openClawTables(from, read) {
  const version = verifiedVersion("openclaw");
  /** Reads one text file from the local source directory or the corresponding release tag. */
  const page = (path) =>
    toolPage(from, "openclaw", path, `https://raw.githubusercontent.com/openclaw/openclaw/v${version}/${path}`);
  const records = await openClawRecords(page);
  await referenceKeys(records, page);
  const files = [
    "docs/tools/skills.md",
    "src/skills/discovery/command-specs.ts",
    "docs/automation/hooks/writing-hooks.md",
    "docs/automation/hooks/event-types.md",
    "docs/plugins/manifest.md",
    "src/plugins/manifest-types.ts",
    ...["agent-entry-base", "agent-runtime", "agents", "core", "mcp-server"].map(
      (name) => `src/config/zod-schema.${name}.ts`,
    ),
  ];
  const fields = openClawFields(records, await Promise.all(files.map(page)));
  return [
    settingsTable(read, "openclaw/settings.json", openClawKeys(records), manual),
    settingsTable(read, "openclaw/agent.json", agentKeys(await page("src/agents/sessions/settings-manager.ts"))),
    fieldsTable(read, "openclaw/fields.json", fields),
  ];
}
