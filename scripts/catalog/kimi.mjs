// Extracts keys and fields from the reference tables, changelog, and experimental flag definitions shipped with each
// Kimi Code release.
import { referenceRows, sections, sourceLine } from "./markdown.mjs";
import { toolPage, verifiedVersion } from "./pages.mjs";
import { fieldsTable, settingsTable } from "./texts.mjs";

const core = "packages/agent-core-v2/src";
const flagFiles = [
  "features/notify/flag",
  "features/tower/flag",
  "features/tower/tower",
  "features/tokenCounting/flag",
  "agent/media/flag",
  "features/autoReview/flag",
  "features/promptPrediction/promptPrediction",
  "app/sessionIndex/flag",
  "features/tuiDom/flag",
];

/** Groups these keys by source file because their purpose can be inferred only from the code that reads them. */
function inferred(file, names) {
  return Object.fromEntries(names.split(" ").map((name) => [name, `${core}/${file}.ts`]));
}

const manual = {
  ...inferred("features/providerCatalog/catalog/model/catalog-runtime", "default_provider"),
  ...inferred("agent/profile/profileService", "thinking.forced_effort"),
  ...inferred("agent/loop/loopControlConfig", "loop_control.max_ralph_iterations"),
  ...inferred(
    "features/cron/cronService",
    "cron.debug cron.no_jitter cron.no_stale cron.disabled cron.manual_tick cron.clock cron.poll_interval_ms",
  ),
  ...inferred("agent/permissionRules/permissionConfig", "permission.allow permission.deny permission.ask"),
  ...inferred("app/hostsConfig/configSection", "hosts.<name>"),
  ...inferred(
    "features/web/config/configSection",
    "services.moonshot_fetch.oauth.storage services.moonshot_fetch.oauth.key services.moonshot_fetch.oauth.oauth_host services.moonshot_search.oauth.storage services.moonshot_search.oauth.key services.moonshot_search.oauth.oauth_host",
  ),
  "model_catalog.refresh_interval_ms": "packages/kap-server/src/services/modelCatalog/modelCatalogRefreshScheduler.ts",
  "model_catalog.refresh_on_start": "packages/kap-server/src/services/modelCatalog/modelCatalogRefreshScheduler.ts",
};
const manualFields = {
  skill: {
    ...inferred("features/skill/catalog/registry", "isSubSkill"),
    ...inferred("features/skill/catalog/fileSkillDiscovery", "metadata has-sub-skill hasSubSkill"),
  },
  plugin: inferred("features/plugin/app/manifest", "rootSkillFallback"),
  provider: {
    ...inferred("features/providerCatalog/config/configSection", "model_source"),
    ...inferred("features/providerCatalog/catalog/model/catalog", "default_model"),
  },
};

/** Uses the registered flag constants to identify flags and extracts each description from the same definition. */
export function kimiFlags(source) {
  const ids = new Map(Array.from(source.matchAll(/const (\w+_FLAG_ID) = '(\w+)'/g), ([, id, name]) => [id, name]));
  const flags = new Map();
  for (const [, id, text] of source.matchAll(
    /id:\s*(\w+_FLAG_ID),\s*title:\s*'[^'\n]+',\s*description:\s*'([^\n]+)',/g,
  )) {
    if (!ids.has(id)) throw new Error(`Kimi: missing ${id}`);
    flags.set(ids.get(id), text);
  }
  if (!flags.size || flags.size !== ids.size) throw new Error("Kimi: check flag definitions");
  return flags;
}

/** Preserves settings grouped by section, named maps, and obsolete forms no longer in use. */
export function kimiKeys(config, flags) {
  const rows = [];
  const groups =
    "model_overrides thinking loop_control auto_review token_counting task subagent swarm mcp identity tools read image database watch".split(
      " ",
    );
  const sections = new Set([
    ...groups,
    ..."providers models skills workspace services permission environments hooks".split(" "),
  ]);
  for (const [key, text] of referenceRows(config, "Top-level fields")) {
    if (!sections.has(key)) rows.push({ key, text });
  }
  const legacy = sourceLine(config, /legacy `background`/);
  for (const group of groups) {
    for (const [field, text] of referenceRows(config, group)) {
      const key = field.includes(".") || field === "default_thinking" ? field : `${group}.${field}`;
      rows.push({ key, text });
      if (group === "task") rows.push({ key: `background.${field}`, text: `${legacy} ${text}` });
    }
  }
  for (const [field, text] of referenceRows(config, "Subagent model pool"))
    rows.push({ key: `secondary_model.${field}${field === "models" ? ".<name>" : ""}`, text });
  for (const group of ["workspace trust", "[workspace]"])
    for (const [field, text] of referenceRows(config, group)) rows.push({ key: `workspace.${field}`, text });
  for (const [key, pattern] of Object.entries({
    "providers.<name>": /^Each entry in the `providers`/,
    "provider_registries.<name>": /^Each entry describes one custom registry/,
    "models.<name>": /^Each entry in the `models`/,
    "skills.config": /^Use `skills`/,
    "permission.rules": /^`permission` sets/,
    "permission.dangerous_command_guard": /`dangerous_command_guard =/,
    "environments.<name>": /^`environments` declares/,
    "environments.default": /^The optional top-level `default`/,
  }))
    rows.push({ key, text: sourceLine(config, pattern) });
  const removed = sourceLine(config, /^The removed global-search keys/);
  for (const field of ["global_search", "search", "search_sync_session_cap", "search_sync_debounce_ms"])
    rows.push({ key: `database.${field}`, text: removed });
  for (const [field, text] of referenceRows(config, "services")) {
    if (field === "oauth") continue;
    for (const service of ["moonshot_search", "moonshot_fetch"])
      rows.push({ key: `services.${service}.${field}${field === "custom_headers" ? ".<name>" : ""}`, text });
  }
  const beta = sourceLine(config, /`beta = true`/);
  for (const [name, text] of [...flags, ["beta", beta]])
    for (const prefix of ["cli.", "desktop.", ""]) rows.push({ key: `experimental.${prefix}${name}`, text });
  return rows;
}

/**
 * Reads administrator constraints by section in policy.toml and converts bracketed terminal section names to dotted
 * paths.
 */
export function kimiOtherKeys(config, policy, releases) {
  const requirements = [];
  for (const { heading } of sections(policy)) {
    const group = heading.match(/^\[(\w+)\]$/)?.[1];
    if (group)
      for (const [field, text] of referenceRows(policy, heading)) requirements.push({ key: `${group}.${field}`, text });
  }
  if (!requirements.length) throw new Error("Kimi: no policy settings");
  const terminal = Array.from(referenceRows(config, "tui.toml"), ([key, text]) => ({
    key: key.replace(/^\[(\w+)\]/, "$1"),
    text,
  }));
  terminal.push({ key: "markdown.mermaid", text: sourceLine(releases, /`mermaid = .*tui.toml/) });
  return { requirements, terminal };
}

/** The plugin table groups some fields together. Several skill aliases appear in the descriptions. */
export function kimiFields(config, policy, skills, agents, hooks, plugins) {
  const skill = referenceRows(skills, "Frontmatter Fields");
  for (const [field, text] of [...skill]) {
    for (const alias of ["when-to-use", "when_to_use", "disable-model-invocation", "disable_model_invocation"])
      if (text.includes(alias) && field !== alias) skill.set(alias, text);
  }
  const plugin = referenceRows(plugins, "Plugin Manifest");
  if (plugin.has("sessionStart.skill")) {
    plugin.set("sessionStart", plugin.get("sessionStart.skill"));
    plugin.delete("sessionStart.skill");
  }
  const command = new Map();
  const lines = sections(plugins).find((part) => part.heading === "Writing a Command File")?.lines ?? [];
  for (const line of lines) {
    const field = line.match(/^- `([\w-]+)`/)?.[1];
    if (field) command.set(field, line);
  }
  return {
    skill,
    subagent: referenceRows(agents, "Agent File Format"),
    command,
    hook: referenceRows(hooks, "Configuration"),
    hookEvent: referenceRows(hooks, "Event Reference"),
    plugin,
    mcpServer: referenceRows(policy, "Full server definitions"),
    provider: referenceRows(config, "providers"),
  };
}

/**
 * Uses the same release tag for documentation and flag source code. Offline copies follow the repository's directory
 * structure.
 */
export async function kimiTables(from, read) {
  const tag = `@moonshot-ai/kimi-code@${verifiedVersion("kimi-code")}`;
  const files = [
    "configuration/config-files",
    "configuration/managed-policy",
    "customization/skills",
    "customization/agents",
    "customization/hooks",
    "customization/plugins",
    "release-notes/changelog",
  ].map((path) => `docs/en/${path}.md`);
  const [config, policy, skills, agents, hooks, plugins, releases, ...sources] = await Promise.all(
    [...files, ...flagFiles.map((path) => `${core}/${path}.ts`)].map((path) =>
      toolPage(from, "kimi", path, `https://raw.githubusercontent.com/MoonshotAI/kimi-code/${tag}/${path}`),
    ),
  );
  const { requirements, terminal } = kimiOtherKeys(config, policy, releases);
  return [
    settingsTable(read, "kimi/settings.json", kimiKeys(config, kimiFlags(sources.join("\n"))), manual),
    settingsTable(read, "kimi/requirements.json", requirements),
    settingsTable(read, "kimi/terminal.json", terminal, {
      disable_feedback_survey: "apps/kimi-code/src/tui/commands/reload.ts",
    }),
    fieldsTable(read, "kimi/fields.json", kimiFields(config, policy, skills, agents, hooks, plugins), manualFields),
  ];
}
