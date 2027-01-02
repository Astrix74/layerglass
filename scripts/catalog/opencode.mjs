// Extracts keys and fields from the OpenCode settings and terminal schemas, flag registry, and Markdown documentation.
import { fieldRows, plain, sections } from "./markdown.mjs";
import { toolPage, verifiedVersion } from "./pages.mjs";
import { settingsTable } from "./texts.mjs";

const MAPS = new Set(["agent", "mode", "permission", "keybinds"]);

/** Resolves references only within the same schema and preserves descriptions added at the reference site. */
function resolve(doc, node) {
  const seen = new Set();
  while (node?.$ref) {
    const { $ref, ...overrides } = node;
    if (!$ref.startsWith("#/")) return overrides;
    if (seen.has($ref)) throw new Error(`OpenCode: invalid reference ${$ref}`);
    seen.add($ref);
    const target = $ref
      .slice(2)
      .split("/")
      .reduce((value, key) => value?.[key.replaceAll("~1", "/").replaceAll("~0", "~")], doc);
    if (!target) throw new Error(`OpenCode: missing reference ${$ref}`);
    node = { ...target, ...overrides };
  }
  return node;
}

/** Expands the structure of each form a single key can accept. */
function shapes(doc, node) {
  const value = resolve(doc, node);
  const choices = value.anyOf ?? value.oneOf;
  return choices ? choices.flatMap((child) => shapes(doc, child)) : [value];
}

/** Formats types as they appear in the key list. Boolean enum values retain their initial capitals. */
function typeOf(shape) {
  if (Object.keys(shape.properties ?? {}).length) return "object";
  if (shape.additionalProperties) return "map";
  if (shape.enum)
    return shape.enum
      .map((value) => (typeof value === "boolean" ? (value ? "True" : "False") : String(value)))
      .join("/");
  return shape.type ?? "None";
}

/** Uses the type as the basis for the digest when there's no official description. */
function description(doc, node) {
  const forms = shapes(doc, node);
  return (
    resolve(doc, node).description ||
    forms.find((form) => form.description)?.description ||
    [...new Set(forms.map(typeOf).filter((type) => type !== "null"))].join(" | ")
  );
}

/**
 * Lists only a placeholder key for named maps. Preserves both forms when a key accepts a scalar and also has subfields.
 */
export function schemaKeys(doc) {
  const rows = [];
  /** Expands the named child keys of a setting and merges different forms with the same name. */
  function walk(key, node) {
    const last = key.split(".").at(-1);
    const forms = shapes(doc, node);
    const text = description(doc, node);
    if (last === "model") {
      rows.push({ key, text });
      return;
    }
    const children = new Map();
    let scalar = false;
    let map = false;
    for (const form of forms) {
      const fields = Object.entries(form.properties ?? {});
      if (!fields.length && !form.additionalProperties && form.type !== "null") scalar = true;
      if (form.additionalProperties || (fields.length && MAPS.has(last))) map = true;
      if (!MAPS.has(last)) for (const [name, child] of fields) children.set(name, child);
    }
    if (scalar) rows.push({ key, text });
    for (const [name, child] of children) walk(`${key}.${name}`, child);
    if (map) rows.push({ key: `${key}.<name>`, text });
  }
  for (const [key, node] of Object.entries(doc.properties)) if (key !== "$schema") walk(key, node);
  if (!rows.length) throw new Error("OpenCode: no settings found");
  return rows;
}

/**
 * The official schema may lag behind the verified version. Reads only strings from the registry without executing the
 * source.
 */
export function flagRows(doc, source) {
  const registry = source.match(/\bregistry\s*=\s*\{([\s\S]*?)\}\s*as const/)?.[1];
  const flags = new Map();
  for (const [, key, , value] of (registry ?? "").matchAll(/^\s*(\w+):\s*(["'])(.*?)\2,?\s*$/gm)) {
    flags.set(`experimental.${key}`, value);
  }
  if (!flags.size || flags.size !== registry.match(/^\s*\w+:/gm)?.length)
    throw new Error("OpenCode: check the flag registry");
  const rows = schemaKeys(doc);
  for (const row of rows) {
    if (row.text === "boolean" && flags.has(row.key)) row.text = flags.get(row.key);
    flags.delete(row.key);
  }
  return [...rows, ...Array.from(flags, ([key, text]) => ({ key, text }))];
}

/** Lists the current format for each kind of item first, then adds fields unique to older formats. */
export function schemaFields(doc) {
  const p = doc.properties;
  /** Combines fields from all formats, giving descriptions from the current format precedence. */
  const fields = (...maps) => {
    const rows = new Map();
    for (const map of maps.filter(Boolean)) {
      for (const form of shapes(doc, map)) {
        if (!form.additionalProperties) continue;
        for (const entry of shapes(doc, form.additionalProperties)) {
          for (const [field, node] of Object.entries(entry.properties ?? {})) {
            const known = rows.get(field);
            const said = resolve(doc, node).description;
            if (!known || (!known.said && said)) rows.set(field, { said, text: said || description(doc, node) });
          }
        }
      }
    }
    if (!rows.size) throw new Error("OpenCode: no fields found");
    return Array.from(rows, ([field, { text }]) => ({ field, text }));
  };
  return {
    subagent: fields(p.agents, p.agent),
    command: fields(p.commands, p.command),
    mcpServer: fields(p.mcp.properties?.servers, p.mcp),
    provider: fields(p.providers, p.provider),
    languageServer: fields(p.lsp),
  };
}

/**
 * Uses the entire sentence as the basis for the digest of a field described in prose. Stops the update if the sentence
 * is missing.
 */
function sentence(page, heading, pattern, field) {
  const lines = sections(page).find((section) => section.heading === heading)?.lines ?? [];
  const text = plain(lines.join(" "))
    .split(/(?<=\.)\s+/)
    .find((line) => pattern.test(line));
  if (!text) throw new Error(`OpenCode: check ${field} in ${heading}`);
  return text;
}

/** Registers skills by their actual front matter field names. The agent field `name` applies only to Markdown files. */
export function frontmatter(skills, agents) {
  const table = sections(skills).find((section) => section.heading === "Frontmatter");
  const skill = Array.from(fieldRows(table?.lines ?? []), ([name, text]) => ({
    field: name === "metadata.opencode/autoinvoke" ? "metadata" : name,
    text,
  }));
  if (!skill.length) throw new Error("OpenCode: missing Frontmatter table");
  const portability = sentence(skills, "Frontmatter", /\blicense\b.*\bcompatibility\b/, "license and compatibility");
  for (const field of ["license", "compatibility"]) skill.push({ field, text: portability });
  const location = sentence(agents, "Locations", /\bname\b.*frontmatter/i, "agent name");
  const format = sentence(agents, "Markdown", /frontmatter.*\bname\b.*\bID\b/i, "agent name");
  return { skill, name: { field: "name", text: `${location} ${format}` } };
}

/** Selects the source tag from the version record and preserves the grouping in the tool's own catalog. */
export async function openCodeTables(from, read) {
  const version = verifiedVersion("opencode");
  const [config, cli, flags, skills, agents] = await Promise.all([
    toolPage(from, "opencode", "config.json", "https://opencode.ai/config.json"),
    toolPage(from, "opencode", "cli.json", "https://opencode.ai/v2/cli.json"),
    toolPage(
      from,
      "opencode",
      "flag.ts",
      `https://raw.githubusercontent.com/anomalyco/opencode/v${version}/packages/schema/src/config/flag.ts`,
    ),
    toolPage(from, "opencode", "skills.md", "https://opencode.ai/docs/skills.md"),
    toolPage(from, "opencode", "agents.md", "https://opencode.ai/docs/agents.md"),
  ]);
  const doc = JSON.parse(config);
  const { skill, name } = frontmatter(skills, agents);
  const fields = { skill, ...schemaFields(doc) };
  fields.subagent.unshift(name);
  return [
    settingsTable(read, "opencode/settings.json", flagRows(doc, flags)),
    settingsTable(read, "opencode/terminal.json", schemaKeys(JSON.parse(cli))),
    {
      file: "opencode/fields.json",
      lists: Object.entries(fields).map(([name, rows]) => ({ name, rows, id: "field" })),
    },
  ];
}
