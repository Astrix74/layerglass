// Extracts settings, legacy forms, and item fields from ZCode configuration declarations and the official HTML
// reference tables.
import { sourceLine } from "./markdown.mjs";
import { toolPage, verifiedVersion } from "./pages.mjs";
import { declaredFields, fieldsTable, settingsTable } from "./texts.mjs";

const revision = "82a618d43999f50b22115cfba5d602ec2c6b9e8b";
const cli = "apps/zcode-cli/packages";
const manual = { "plugins.visualizeDefaultOffMigrated": `${cli}/adapters/src/config/file-config.adapter.ts` };

/**
 * Expands objects referenced by the configuration entry point one level deep. Keeps one placeholder for each collection
 * of user-defined names.
 */
export function zcodeKeys(schema) {
  const rows = [];
  for (const [group, value] of declaredFields(schema, "ZCodeConfigFileSchema")) {
    if (group === "$schema" || group === "mcp") continue;
    const name = value.match(/^(\w+Schema)\.optional\(\)/)?.[1];
    if (name === "skillCommandOverridesSchema") {
      rows.push({ key: `${group}.<name>`, text: sourceLine(schema, /^const skillCommandOverridesSchema =/) });
    } else if (name) {
      for (const [field, text] of declaredFields(schema, name)) {
        if (group === "hooks" && field === "events") continue;
        const suffix = /^z\s*\.record\(/.test(text) ? ".<name>" : "";
        rows.push({ key: `${group}.${field}${suffix}`, text });
      }
      if (group === "skills")
        rows.push({ key: "skills.<name>", text: sourceLine(schema, /\.catchall\(skillToggleSchema\)/) });
    } else rows.push({ key: group, text: value });
  }
  if (!rows.length) throw new Error("ZCode: no settings");
  return rows;
}

/**
 * Reads legacy model selections using the first migration's logic. New selections are stored separately in the provider
 * file.
 */
function modelKeys(legacy, usage, codec) {
  const migration = sourceLine(usage, /^旧.*`model`.*`provider`/);
  const old = declaredFields(legacy, "legacyRootSchema");
  if (!old.has("provider") || !old.has("model")) throw new Error("ZCode: missing legacy model configuration");
  const rows = [
    { key: "provider.<name>", text: `${migration} ${old.get("provider")}` },
    { key: "model", text: migration },
  ];
  for (const [, field, text] of old.get("model").matchAll(/^\s+(\w+): (modelSelectionSchema.*)/gm))
    rows.push({ key: `model.${field}`, text });
  rows.push({
    key: "config.defaultModelSelection",
    text: sourceLine(codec, /^\s*defaultModelSelection: modelSelectionSchema/),
  });
  return rows;
}

/** The official site offers only HTML. Reads visible cells and paragraphs and ignores page scripts. */
function visible(html) {
  return html
    .replace(/<[^>]*>/g, "")
    .replaceAll("&quot;", '"')
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&amp;", "&")
    .trim();
}

/** Locates a table by a representative field in it. Gives each name separated by a slash its own entry. */
export function htmlFields(html, marker) {
  for (const [, table] of html.matchAll(/<table\b[^>]*>([\s\S]*?)<\/table>/g)) {
    const fields = new Map();
    for (const [, row] of table.matchAll(/<tr\b[^>]*>([\s\S]*?)<\/tr>/g)) {
      const cells = Array.from(row.matchAll(/<td\b[^>]*>([\s\S]*?)<\/td>/g), (m) => visible(m[1]));
      if (cells.length < 2) continue;
      for (const name of cells[0].split(/\s*\/\s*/)) fields.set(name, cells.slice(1).join(" ").trim());
    }
    if (fields.has(marker)) return fields;
  }
  throw new Error(`ZCode: missing table for ${marker}`);
}

/** Combines multiple actions or connection methods. Fields with the same name retain the constraints for each form. */
function variants(schema, names) {
  const entries = new Map();
  for (const name of names)
    for (const [field, text] of declaredFields(schema, name)) {
      entries.set(field, entries.has(field) ? `${entries.get(field)} ${text}` : text);
    }
  return entries;
}

/**
 * Checks the documentation for plugins, hooks, and subagents and fills in missing fields from the actual declarations.
 */
export function zcodeFields({ schema, pluginDoc, hookDoc, agentDoc, parser, contracts, rules, providerData }) {
  const skill = htmlFields(pluginDoc, "when_to_use");
  const command = htmlFields(pluginDoc, "argument-hint");
  const plugin = htmlFields(pluginDoc, "userConfig");
  const ignored = sourceLine(visibleParagraphs(pluginDoc), /channels.*lspServers/);
  for (const name of ["channels", "lspServers", "outputStyles", "settings"])
    if (ignored.includes(name)) plugin.set(name, ignored);
  plugin.set("ui", sourceLine(contracts, /插件 UI.*ui\.surfaces/));
  const subagent = htmlFields(agentDoc, "thoughtLevel");
  for (const [line, field] of parser.matchAll(/^ +.*\bfrontmatter\.(\w+).*$/gm))
    if (!subagent.has(field)) subagent.set(field, line);
  const hook = variants(schema, ["hookProcessSchema", "hookCommandSchema"]);
  hook.set("matcher", sourceLine(schema, /\.transform\(\(matcher\)/));
  const notes = visibleParagraphs(hookDoc);
  for (const field of ["enabled", "async", "timeout", "timeoutMs", "statusMessage", "onError"]) {
    if (hook.has(field)) hook.set(field, sourceLine(notes, new RegExp(`\\b${field}\\b`)));
  }
  const hookEvent = htmlFields(hookDoc, "SessionStart");
  const mcpServer = variants(schema, [
    "mcpServerBaseSchema",
    "mcpStdioServerSchema",
    "mcpHttpServerSchema",
    "mcpSseServerSchema",
  ]);
  for (const [line, field] of schema.matchAll(/^ *delete server\.(\w+);/gm))
    if (!mcpServer.has(field)) mcpServer.set(field, line);
  const provider = declaredFields(rules, "providerConfigRuleSchema");
  const omitted = sourceLine(rules, /providerConfigDataSchema\.omit\(\{ builtinModelIds/);
  for (const [field, text] of declaredFields(providerData, "providerConfigDataSchema")) {
    if (!omitted.includes(`${field}: true`)) provider.set(`config.${field}`, text);
  }
  return { skill, command, subagent, hook, hookEvent, plugin, mcpServer, provider };
}

/** Places each paragraph on its own line to help locate descriptions outside tables. */
function visibleParagraphs(html) {
  return Array.from(html.matchAll(/<(p|li)\b[^>]*>([\s\S]*?)<\/\1>/g), (m) => visible(m[2])).join("\n");
}

/** Version 4.2.1 has no public tag, so the script uses the 4.2.0 source specified in the version record. */
export async function zcodeTables(from, read) {
  if (verifiedVersion("zcode") !== "4.2.1") throw new Error("ZCode: verify the source revision for this version");
  const files = [
    `${cli}/adapters/src/config/schema.ts`,
    `${cli}/bootstrap/src/app/legacy-cli-model-config.ts`,
    "apps/zcode-cli/docs/usage/03-config.md",
    "packages/provider-node/src/provider-config-file-codec.ts",
    "packages/shared/src/subagent-profile-parser.ts",
    `${cli}/contracts/src/plugins/index.ts`,
    "packages/provider/src/config/rule-data-schema.ts",
    "packages/provider/src/config/provider-data-schema.ts",
  ];
  const [schema, legacy, usage, codec, parser, contracts, rules, providerData, pluginDoc, hookDoc, agentDoc] =
    await Promise.all([
      ...files.map((path) =>
        toolPage(from, "zcode", path, `https://raw.githubusercontent.com/zai-org/ZCode/${revision}/${path}`),
      ),
      ...["plugin", "hooks", "subagents"].map((name) =>
        toolPage(from, "zcode", `${name}.html`, `https://zcode.z.ai/cn/docs/${name}`),
      ),
    ]);
  const fields = zcodeFields({ schema, pluginDoc, hookDoc, agentDoc, parser, contracts, rules, providerData });
  return [
    settingsTable(read, "zcode/settings.json", [...zcodeKeys(schema), ...modelKeys(legacy, usage, codec)], manual),
    fieldsTable(read, "zcode/fields.json", fields),
  ];
}
