// Checks the catalog against official sources and preserves handwritten English and Chinese descriptions during
// updates.
//   node scripts/catalog.mjs                 Compares the repository's catalog with the current documentation.
//   node scripts/catalog.mjs --write         Updates items and digests from the documentation, keeps existing
//   descriptions, and sets the verification date to today.
//   node scripts/catalog.mjs --source <sentence>  Computes the word count and digest of an official sentence for the
//   `source` field in `kinds.json`.
//   --from <dir>                             Reads saved pages, schemas, and source code from <dir>/<tool>/.
//
// New items start with empty descriptions. The script lists the official sentences for those items. Checks pass only
// after the descriptions are filled in. The script also lists items whose wording has changed so the author can compare
// the original sentences and decide whether to revise the descriptions. Each kind description in `kinds.json` draws on
// one or two sentences from an official page. The script checks that those sentences are still present.
//
// The script also checks each Codex key's type and allowed values in the Rust code generated from the official schema
// and source.
//
// The default check fetches sources online, so `pnpm check` excludes it.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { antigravityTables } from "./catalog/antigravity.mjs";
import { documentedFields, keybindingRows, settingsRows } from "./catalog/claude.mjs";
import { configRows, hookRows, requirementRows } from "./catalog/codex.mjs";
import { currentShapes, SHAPES } from "./catalog/codex-shapes.mjs";
import { kimiTables } from "./catalog/kimi.mjs";
import { checkKinds, sourceOf } from "./catalog/kinds.mjs";
import { openClawTables } from "./catalog/openclaw.mjs";
import { openCodeTables } from "./catalog/opencode.mjs";
import { claudePage, codexPage, DOCS } from "./catalog/pages.mjs";
import { settingsTable, withNames, withTexts } from "./catalog/texts.mjs";
import { zcodeTables } from "./catalog/zcode.mjs";

/** The catalog directory relative to the repository root. */
const CATALOG = "crates/layerglass-core/catalog";

/**
 * The documentation page and headings that describe the fields of a file or object. The `list` property gives its name
 * in `fields.json`.
 */
const FIELD_TABLES = [
  { list: "skill", page: "skills", headings: ["Frontmatter reference"] },
  { list: "subagent", page: "sub-agents", headings: ["Frontmatter reference"] },
  { list: "outputStyle", page: "output-styles", headings: ["Frontmatter reference"] },
  {
    list: "hook",
    page: "hooks",
    headings: [
      "Common fields",
      "Command hook fields",
      "HTTP hook fields",
      "MCP tool hook fields",
      "Prompt and agent hook fields",
    ],
  },
  { list: "hookEvent", page: "hooks", headings: ["Hook lifecycle"] },
  { list: "languageServer", page: "plugins/manifest-reference", headings: ["lspServers"] },
  { list: "plugin", page: "plugins/manifest-reference", headings: ["Fields"] },
];

/** Writes a table as JSON with one item per line so a single item change affects just one line in the diff. */
export function render(head, lists) {
  const lines = ["{"];
  for (const [k, v] of Object.entries(head)) lines.push(`  ${JSON.stringify(k)}: ${JSON.stringify(v)},`);
  lists.forEach(([name, items], i) => {
    lines.push(`  ${JSON.stringify(name)}: [`);
    items.forEach((item, j) => {
      lines.push(`    ${JSON.stringify(item)}${j < items.length - 1 ? "," : ""}`);
    });
    lines.push(`  ]${i < lists.length - 1 ? "," : ""}`);
  });
  lines.push("}");
  return `${lines.join("\n")}\n`;
}

/** Reports differences between two lists of items keyed by `id`. */
export function changes(before, after, id) {
  const old = new Map(before.map((e) => [e[id], JSON.stringify(e)]));
  const now = new Map(after.map((e) => [e[id], JSON.stringify(e)]));
  const previous = [...old.keys()].filter((k) => now.has(k));
  const current = [...now.keys()].filter((k) => old.has(k));
  return {
    reordered: current.filter((k, i) => previous[i] !== k),
    added: [...now.keys()].filter((k) => !old.has(k)),
    removed: [...old.keys()].filter((k) => !now.has(k)),
    changed: [...now.keys()].filter((k) => old.has(k) && old.get(k) !== now.get(k)),
  };
}

/** Each list includes an item identifier for checking descriptions in the repository one by one. */
async function documentedTables(from, read) {
  const [settingsPage, keybindingsPage, reference, hooks] = await Promise.all([
    claudePage(from, "settings-reference"),
    claudePage(from, "keybindings"),
    codexPage(from, "config-file/config-reference"),
    codexPage(from, "hooks"),
  ]);
  const fields = await Promise.all(
    FIELD_TABLES.map(async ({ list, page, headings }) => ({
      name: list,
      rows: documentedFields(await claudePage(from, page), headings),
      id: "field",
    })),
  );
  const settings = settingsRows(settingsPage);
  const keybindings = keybindingRows(keybindingsPage);
  const requirements = requirementRows(reference);
  return [
    {
      file: "claude-code/settings.json",
      docs: `${DOCS}/{lang}/settings-reference`,
      lists: [
        { name: "topics", topics: settings.topics, id: "id" },
        { name: "keys", rows: settings.keys, id: "key" },
      ],
    },
    {
      file: "claude-code/keybindings.json",
      docs: `${DOCS}/{lang}/keybindings`,
      lists: [
        { name: "contexts", rows: keybindings.contexts, id: "name" },
        { name: "actions", rows: keybindings.actions, id: "action" },
      ],
    },
    { file: "claude-code/fields.json", lists: fields },
    { file: "codex/fields.json", lists: [{ name: "hookEvent", rows: hookRows(hooks), id: "field" }] },
    settingsTable(read, "codex/settings.json", configRows(reference)),
    {
      file: "codex/requirements.json",
      lists: [
        { name: "topics", topics: requirements.topics, id: "id" },
        { name: "keys", rows: requirements.keys, id: "key" },
      ],
    },
    ...(await openCodeTables(from, read)),
    ...(await kimiTables(from, read)),
    ...(await openClawTables(from, read)),
    ...(await zcodeTables(from, read)),
    ...(await antigravityTables(from, read)),
  ];
}

/** Merges a list with the items in the repository. */
function merged({ topics, rows, id, manualTopics }, committed) {
  if (topics) return withNames(topics, committed);
  const result = withTexts(rows, id, committed);
  if (manualTopics) {
    const ungrouped = rows.filter((row) => !row.topic);
    result.missing = result.missing.filter((item) => !ungrouped.some((row) => row.key === item.name));
    for (const { key, text } of ungrouped) result.missing.push({ name: key, text, needsTopic: true });
  }
  return result;
}

/**
 * Checks all catalog tables and reports differences. Writes only after reading and parsing every page so a failure
 * along the way leaves the repository's tables intact.
 */
async function run() {
  const args = process.argv.slice(2);
  const option = (name) => {
    const at = args.indexOf(name);
    if (at < 0) return null;
    if (!args[at + 1])
      throw new Error("Usage: node scripts/catalog.mjs [--write] [--from <dir>] | --source <sentence>");
    return args[at + 1];
  };
  const sentence = option("--source");
  if (sentence) {
    console.log(JSON.stringify(sourceOf(sentence)));
    return;
  }
  const from = option("--from");
  const write = args.includes("--write");
  const root = fileURLToPath(new URL("../", import.meta.url));
  const catalog = join(root, CATALOG);
  const checked = new Date().toISOString().slice(0, 10);
  // The tables contain handwritten descriptions. Stop if a table can't be read so an empty table can't overwrite it.
  const read = (file) => JSON.parse(readFileSync(join(catalog, file), "utf8"));
  const tables = (await documentedTables(from, read)).map(({ file, docs, lists }) => {
    const committed = read(file);
    return {
      file,
      head: docs ? { docs, checked } : { checked },
      lists: lists.map((list) => {
        const before = committed[list.name] ?? [];
        return { ...list, ...merged(list, before), before };
      }),
    };
  });
  const kindTables = [];
  for (const dir of readdirSync(catalog, { withFileTypes: true })) {
    if (!dir.isDirectory()) continue;
    const file = `${dir.name}/kinds.json`;
    kindTables.push({ file, stale: await checkKinds(from, dir.name, read(file)) });
  }
  const shapes = await currentShapes(from);
  const sameShapes = readFileSync(join(root, SHAPES), "utf8") === shapes;

  let differs = !sameShapes;
  let unfinished = false;
  const manual = new Map();
  for (const { file, head, lists } of tables) {
    const tool = file.split("/")[0];
    for (const { rows } of lists) {
      const count = rows?.filter((row) => row.text === null).length;
      if (count) manual.set(tool, (manual.get(tool) ?? 0) + count);
    }
    for (const { name, items, before, id, missing, reworded } of lists) {
      const found = Object.entries(changes(before, items, id)).filter(([, names]) => names.length);
      console.log(`${file} ${name}: ${items.length}, ${found.length ? "changed" : "no change"}`);
      for (const [what, names] of found) console.log(`  ${what}: ${names.join(", ")}`);
      for (const { name: item, text } of reworded) console.log(`  reworded, check our text: ${item}\n    ${text}`);
      for (const { name: item, text, needsTopic } of missing) {
        const label = needsTopic ? "needs a group and our text" : "needs our text";
        console.log(`  ${label}: ${item}\n    ${text}`);
      }
      if (found.length) differs = true;
      if (missing.length) unfinished = true;
    }
    if (write) {
      const text = render(
        head,
        lists.map(({ name, items }) => [name, items]),
      );
      writeFileSync(join(catalog, file), text);
    }
  }
  console.log(`${SHAPES}: ${sameShapes ? "no change" : "changed"}`);
  if (write) writeFileSync(join(root, SHAPES), shapes);
  for (const [tool, count] of manual)
    console.log(
      `${tool}: ${count} ${count === 1 ? "key has" : "keys have"} no official description. Check ${count === 1 ? "it" : "them"} manually.`,
    );
  for (const { file, stale } of kindTables) {
    if (stale.length) unfinished = true;
    console.log(`${file}: ${stale.length ? `${stale.length} no longer supported by the docs` : "no change"}`);
    for (const { kind, fact } of stale) console.log(`  ${kind}: ${fact.en}\n    ${fact.link}`);
    if (write && !stale.length) {
      const path = join(catalog, file);
      writeFileSync(path, readFileSync(path, "utf8").replace(/"checked": "[^"]*"/, `"checked": "${checked}"`));
    }
  }
  if (write) console.log(`Wrote the tables, checked ${checked}. Review the changes before committing.`);
  if (unfinished) {
    console.error(`Some texts in ${CATALOG} still need to be written or checked by hand.`);
    process.exitCode = 1;
  } else if (differs && !write) {
    console.error("The docs changed since the tables were checked. Run pnpm catalog:update and review the change.");
    process.exitCode = 1;
  }
}

if (import.meta.main) {
  run().catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
