// Checks settings and fields against the Antigravity CLI settings schema, changelog, and official reference tables.
import { referenceRows, sourceLine } from "./markdown.mjs";
import { toolPage, verifiedVersion } from "./pages.mjs";
import { fieldsTable, settingsTable } from "./texts.mjs";

// The settings page lists only the server file and omits the legacy key in settings.json.
const manual = { mcpServers: "docs/settings.md" };
const changelog = "d7c413c43d8e5c2f995c7e4181aa473fb46fc652";

/** Expands local definitions and optional objects. Stops at user-defined names in named collections. */
export function antigravityKeys(schema) {
  const rows = [];
  /**
   * Resolves references at the current level. The key's own description takes precedence over the referenced
   * definition's description.
   */
  function walk(key, node, parents) {
    const ref = node.$ref ?? node.anyOf?.find((choice) => choice.$ref)?.$ref;
    const shape = ref ? schema.$defs?.[ref.replace(/^#\/\$defs\//, "")] : node;
    if (!shape || parents.includes(shape)) throw new Error(`Antigravity: invalid reference at ${key}`);
    const text = node.description || shape.description;
    if (!text) throw new Error(`Antigravity: missing description for ${key}`);
    rows.push({ key, text });
    for (const [name, child] of Object.entries(shape.properties ?? {}))
      walk(`${key}.${name}`, child, [...parents, shape]);
    if (shape.additionalProperties) rows.push({ key: `${key}.<name>`, text });
  }
  for (const [key, node] of Object.entries(schema.properties ?? {})) if (key !== "$schema") walk(key, node, []);
  if (!rows.length) throw new Error("Antigravity: no settings found");
  return rows;
}

/**
 * Uses the plugin guide and the corresponding version's changelog to fill in fields missing from the main reference
 * tables.
 */
export function antigravityFields({ skills, subagents, hooks, plugins, mcp, releases }) {
  const skill = referenceRows(skills, "Frontmatter fields");
  for (const [field, text] of referenceRows(plugins, "Agent skills")) if (!skill.has(field)) skill.set(field, text);
  skill.set("metadata", sourceLine(releases, /`metadata\.icon`/));
  const subagent = referenceRows(subagents, "Frontmatter configuration (YAML)");
  for (const [field, text] of referenceRows(plugins, "Subagents")) if (!subagent.has(field)) subagent.set(field, text);
  subagent.set("hidden", sourceLine(releases, /`hidden`.*frontmatter/));
  const hook = referenceRows(hooks, "Hook handler configuration");
  const hookEvent = referenceRows(hooks, "Supported events", 1);
  for (const [field, text] of referenceRows(hooks, "Hook definition fields")) {
    if (hookEvent.has(field)) hookEvent.set(field, `${text} ${hookEvent.get(field)}`);
    else hook.set(field, text);
  }
  hook.set("matcher", sourceLine(hooks, /regular expression.*`matcher`/));
  const plugin = referenceRows(plugins, "Field reference");
  plugin.set(
    "extensions",
    `${sourceLine(plugins, /^\s*"extensions":\s*\{/)} ${sourceLine(plugins, /^\s*"com\.google\.antigravity":/)}`,
  );
  const mcpServer = referenceRows(mcp, "MCP configuration properties");
  mcpServer.set("url", sourceLine(mcp, /`serverUrl`.*`url` also works/));
  mcpServer.set("variables", sourceLine(plugins, /Declare `variables`/));
  mcpServer.set("type", sourceLine(plugins, /specify a `type`/));
  return { skill, subagent, hook, hookEvent, plugin, mcpServer };
}

/**
 * The settings schema has no version number, so the script checks the changelog that supplements it against the
 * recorded version.
 */
export async function antigravityTables(from, read) {
  const version = verifiedVersion("antigravity");
  const [config, releases, skills, subagents, hooks, plugins, mcp] = await Promise.all([
    toolPage(from, "antigravity", "settings.json", "https://antigravity.google/schemas/v1/settings.json"),
    toolPage(
      from,
      "antigravity",
      "CHANGELOG.md",
      `https://raw.githubusercontent.com/google-antigravity/antigravity-cli/${changelog}/CHANGELOG.md`,
    ),
    ...["skills", "subagents", "hooks", "build-plugins", "mcp"].map((name) =>
      toolPage(from, "antigravity", `${name}.md`, `https://antigravity.google/docs/${name}.md`),
    ),
  ]);
  if (!releases.split("\n").includes(`## ${version}`)) throw new Error(`Antigravity: check changelog for ${version}`);
  const keys = antigravityKeys(JSON.parse(config));
  for (const key of ["terminalTitle", "showHeadlessSessions"]) {
    if (!keys.some((row) => row.key === key))
      keys.push({ key, text: sourceLine(releases, new RegExp(`\x60${key}\x60`)) });
  }
  return [
    settingsTable(read, "antigravity/settings.json", keys, manual),
    fieldsTable(
      read,
      "antigravity/fields.json",
      antigravityFields({ skills, subagents, hooks, plugins, mcp, releases }),
    ),
  ];
}
