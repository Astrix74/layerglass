// Runs the catalog command against a temporary repository and checks exit statuses and results on disk for both success
// and failure.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";

import { SHAPES } from "../catalog/codex-shapes.mjs";
import {
  antigravityPages,
  codexSchema,
  codexSources,
  kimiPages,
  openClawPages,
  zcodePages,
} from "./catalog-fixtures.mjs";

const tables = [
  "openclaw/agent.json",
  "openclaw/settings.json",
  "openclaw/fields.json",
  "zcode/settings.json",
  "zcode/fields.json",
  "kimi/settings.json",
  "kimi/terminal.json",
  "kimi/requirements.json",
  "kimi/fields.json",
  "antigravity/settings.json",
  "antigravity/fields.json",
  "claude-code/settings.json",
  "claude-code/keybindings.json",
  "claude-code/fields.json",
  "codex/settings.json",
  "codex/requirements.json",
  "codex/fields.json",
  "opencode/settings.json",
  "opencode/terminal.json",
  "opencode/fields.json",
];

/**
 * Each test has its own script copy, catalog, and documentation pages, all removed at the end. The `page` helper writes
 * one documentation page, `run` runs the command once, `read` reads one catalog table, and `fill` fills all empty
 * descriptions.
 */
function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), "layerglass-catalog-test-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  cpSync(new URL("../", import.meta.url), join(root, "scripts"), { recursive: true });
  const catalog = join(root, "crates/layerglass-core/catalog");
  const pages = join(root, "pages");
  const put = (path, text) => {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, text);
  };
  const page = (name, text) => put(join(pages, `${name}.md`), text);
  const read = (name) => JSON.parse(readFileSync(join(catalog, name), "utf8"));
  const command = (...args) =>
    spawnSync(process.execPath, [join(root, "scripts/catalog.mjs"), ...args], { encoding: "utf8" });
  const run = (...args) => command(...args, "--from", pages);
  const source = JSON.parse(command("--source", "A server.").stdout);
  for (const name of tables) put(join(catalog, name), "{}\n");
  put(
    join(catalog, "claude-code/kinds.json"),
    JSON.stringify({
      checked: "2000-01-01",
      lang: { en: "en", zh: "zh-CN" },
      kinds: [
        {
          kind: "mcp",
          facts: [{ en: "Ours", zh: "我们的", link: "https://code.claude.com/docs/{lang}/mcp", source }],
        },
      ],
    }).replace('"checked":', '"checked": '),
  );
  for (const tool of ["codex", "opencode", "kimi", "zcode", "openclaw", "antigravity"])
    put(join(catalog, tool, "kinds.json"), '{"checked": "2000-01-01","kinds":[]}');
  const field = (heading) => `## ${heading}\n| Field | Description |\n| :- | :- |\n| \`name\` | A name. |\n`;
  page(
    "claude-code/settings-reference",
    "| [`model`](#model) | Choose a model. | Models | Any file |\n## Models\n### `model`\n",
  );
  page("claude-code/keybindings", "| `Chat` | Chat input |\n| `chat:submit` | Enter | Submit |\n");
  for (const name of ["skills", "sub-agents", "output-styles"])
    page(`claude-code/${name}`, field("Frontmatter reference"));
  const hooks = ["Common", "Command hook", "HTTP hook", "MCP tool hook", "Prompt and agent hook"];
  page("claude-code/hooks", [...hooks.map((name) => `${name} fields`), "Hook lifecycle"].map(field).join("\n"));
  page("claude-code/plugins/manifest-reference", field("lspServers") + field("Fields"));
  page("claude-code/mcp", "A server. More.\n");
  page(
    "codex/config-file/config-reference",
    '## `config.toml`\n{ key: "model", description: "Select a model." }\n## `requirements.toml`\n{ key: "allowed_approval_policies", description: "Allowed policies." }\n',
  );
  put(join(root, SHAPES), "");
  put(join(pages, "codex/core/config.schema.json"), JSON.stringify(codexSchema));
  for (const [path, text] of Object.entries(codexSources)) put(join(pages, "codex", path), text);
  page("codex/hooks", "## Hooks\n### Start\nStarts here.\n## Schemas");
  put(
    join(root, "docs/tools/versions.json"),
    JSON.stringify({
      tools: [
        { id: "codex", verifiedVersion: "1.2.3" },
        { id: "openclaw", verifiedVersion: "1" },
        { id: "zcode", verifiedVersion: "4.2.1" },
        { id: "kimi-code", verifiedVersion: "1.0" },
        { id: "opencode", verifiedVersion: "2.6.7" },
        { id: "antigravity", verifiedVersion: "1.0" },
      ],
    }),
  );
  const map = { additionalProperties: { properties: { description: { type: "string" } } } };
  const properties = {
    agents: map,
    agent: map,
    commands: map,
    command: map,
    providers: map,
    provider: map,
    lsp: map,
    mcp: { properties: { servers: map }, ...map },
  };
  put(join(pages, "opencode/config.json"), JSON.stringify({ properties }));
  put(join(pages, "opencode/cli.json"), JSON.stringify({ properties: { mouse: { type: "boolean" } } }));
  put(join(pages, "opencode/flag.ts"), 'const registry = {\n  demo: "Demo feature",\n} as const');
  page(
    "opencode/skills",
    field("Frontmatter") +
      "| `metadata.opencode/autoinvoke` | Visibility |\n\nBoth license and compatibility are portable.",
  );
  page(
    "opencode/agents",
    "## Locations\nUse name in frontmatter.\n## Formats\n### Markdown\nFrontmatter name sets the ID.",
  );
  for (const [path, text] of Object.entries(antigravityPages)) put(join(pages, "antigravity", path), text);
  for (const [path, text] of Object.entries(kimiPages)) put(join(pages, "kimi", path), text);
  for (const [path, text] of Object.entries(zcodePages)) put(join(pages, "zcode", path), text);
  for (const [path, text] of Object.entries(openClawPages)) put(join(pages, "openclaw", path), text);
  const fill = () => {
    for (const name of tables) {
      const table = read(name);
      if (!/^claude-code\/|^codex\/requirements/.test(name) && table.keys) {
        table.topics = [{ id: "custom", en: "Local", zh: "本地" }];
        for (const key of table.keys) key.topic = "custom";
      }
      for (const row of Object.values(table).filter(Array.isArray).flat())
        if ("zh" in row) Object.assign(row, { en: row.en || "Ours", zh: row.zh || "我们的" });
      put(join(catalog, name), JSON.stringify(table));
    }
  };
  const shapes = () => readFileSync(join(root, SHAPES), "utf8");
  return { catalog, pages, page, put, read, run, fill, shapes };
}

test("new entries are written empty and listed until someone writes their texts", (t) => {
  const { read, run, fill } = fixture(t);
  const first = run("--write");
  assert.equal(first.status, 1, first.stderr);
  assert.match(first.stdout, /needs our text: chat:submit\n {4}Submit/);
  assert.match(first.stderr, /still need to be written/);
  assert.equal(read("claude-code/settings.json").keys[0].en, "");
  assert.equal(run().status, 1);
  fill();
  assert.equal(run("--write").status, 0);
  const again = run();
  assert.equal(again.status, 0, again.stdout + again.stderr);
  for (const name of [...tables, "claude-code/kinds.json", "codex/kinds.json"])
    assert.match(read(name).checked, /^20[2-9]\d-\d{2}-\d{2}$/);
});

test("a reworded entry keeps our text, and is listed until the tables are updated", (t) => {
  const { page, read, run, fill } = fixture(t);
  run("--write");
  fill();
  page("claude-code/keybindings", "| `Chat` | Chat input |\n| `chat:submit` | Enter | Send it now |\n");
  const check = run();
  assert.equal(check.status, 1);
  assert.match(check.stdout, /reworded, check our text: chat:submit\n {4}Send it now/);
  assert.match(check.stderr, /pnpm catalog:update/);
  assert.equal(run("--write").status, 0);
  assert.equal(read("claude-code/keybindings.json").actions[0].en, "Ours");
  assert.equal(run().status, 0);
});

test("a kind whose sentence left the docs keeps its old date and fails", (t) => {
  const { page, read, run, fill } = fixture(t);
  run("--write");
  fill();
  page("claude-code/mcp", "Another sentence.\n");
  const before = read("claude-code/kinds.json");
  const result = run("--write");
  assert.equal(result.status, 1, result.stderr);
  assert.match(result.stdout, /kinds\.json: 1 no longer supported/);
  assert.deepEqual(read("claude-code/kinds.json"), before);
});

test("verification instructions fail the check when their own source disappears", (t) => {
  const { catalog, page, put, run, read, fill } = fixture(t);
  run("--write");
  fill();
  const table = read("claude-code/kinds.json");
  table.kinds[0].verify = {
    en: "Check server status.",
    zh: "查看服务器状态。",
    link: "https://code.claude.com/docs/{lang}/commands#mcp",
    source: table.kinds[0].facts[0].source,
  };
  put(join(catalog, "claude-code/kinds.json"), JSON.stringify(table, null, 2));
  page("claude-code/commands", "A server.");
  assert.equal(run().status, 0);
  page("claude-code/commands", "Another sentence.");
  const result = run();
  assert.equal(result.status, 1);
  assert.match(result.stdout, /mcp: Check server status\./);
  assert.match(result.stdout, /commands#mcp/);
});

test("a page or table that can't be read leaves every table as it was", (t) => {
  const { catalog, pages, put, run, fill } = fixture(t);
  run("--write");
  fill();
  const contents = () =>
    [...tables, "claude-code/kinds.json", "codex/kinds.json"].map((name) => readFileSync(join(catalog, name), "utf8"));
  const before = contents();
  rmSync(join(pages, "claude-code/mcp.md"));
  const missing = run("--write");
  assert.equal(missing.status, 1);
  assert.match(missing.stderr, /mcp\.md/);
  assert.deepEqual(contents(), before);
  // The table contains handwritten descriptions. Even if it's damaged, never rewrite it as an empty table.
  put(join(catalog, "codex/settings.json"), "{ broken");
  const broken = contents();
  assert.equal(run("--write").status, 1);
  assert.deepEqual(contents(), broken);
});

test("OpenCode updates keep local topics, detect changes in types and identify new and removed keys", (t) => {
  const { pages, read, run, fill, put, page } = fixture(t);
  const first = run("--write");
  assert.match(first.stdout, /needs a group and our text: experimental.demo/);
  assert.equal(read("opencode/fields.json").skill[1].field, "metadata");
  fill();
  const file = "opencode/terminal.json";
  const before = read(file);
  put(
    join(pages, "opencode/cli.json"),
    JSON.stringify({ properties: { mouse: { type: "integer" }, newKey: { type: "boolean" } } }),
  );
  const changed = run("--write");
  assert.match(changed.stdout, /needs a group and our text: newKey/);
  assert.match(changed.stdout, /reworded, check our text: mouse/);
  const after = read(file);
  assert.deepEqual(after.topics, before.topics);
  assert.equal(after.keys[0].topic, "custom");
  assert.equal(after.keys[1].topic, null);
  put(join(pages, "opencode/cli.json"), JSON.stringify({ properties: { newKey: { type: "boolean" } } }));
  assert.match(run().stdout, /removed: mouse/);
  page("opencode/agents", "## Locations\nNot documented.");
  assert.match(run("--write").stderr, /agent name/);
});

test("only a reset connection retries once within the same deadline and uses a generic user agent", async (t) => {
  const { toolPage } = await import("../catalog/pages.mjs");
  const reset = new Error("fetch failed", { cause: { code: "ECONNRESET" } });
  const get = t.mock.method(globalThis, "fetch", async () => {
    throw reset;
  });
  const page = () => toolPage(null, "openclaw", "demo.ts", "https://example.test/demo.ts");
  await assert.rejects(page(), /fetch failed/);
  const calls = get.mock.calls;
  assert.equal(calls.length, 2);
  assert.equal(calls[0].arguments[1].signal, calls[1].arguments[1].signal);
  assert.deepEqual(calls[0].arguments[1].headers, { "User-Agent": "Mozilla/5.0" });
  get.mock.mockImplementation(async () => new Response("", { status: 404 }));
  await assert.rejects(page(), /HTTP 404/);
  assert.equal(get.mock.callCount(), 3);
});

test("each tool checks its own kind sources and only verified tables get a new date", (t) => {
  const { catalog, pages, put, run, read, fill } = fixture(t);
  const table = read("claude-code/kinds.json");
  const fixtures = [
    ["openclaw", "https://docs.openclaw.ai/{lang}tools/mcp", "tools/mcp.md", "A server."],
    [
      "antigravity",
      "https://antigravity.google/docs/mcp/?tab=cli#setup",
      "mcp.md",
      `${antigravityPages["mcp.md"]}\nA server.`,
    ],
    [
      "kimi",
      "https://moonshotai.github.io/kimi-code/{lang}/customization/mcp.html",
      "customization/mcp.md",
      "A server.",
    ],
    ["zcode", "https://zcode.z.ai/{lang}/docs/mcp-services#setup", "mcp-services.html", "<p>A <b>server.</b></p>"],
  ];
  for (const [tool, link, path, contents] of fixtures) {
    table.lang = { en: tool === "openclaw" ? "" : "en", zh: "cn" };
    table.kinds[0].facts[0].link = link;
    put(join(catalog, tool, "kinds.json"), JSON.stringify(table, null, 2));
    put(join(pages, tool, path), contents);
  }
  const first = run("--write");
  for (const [tool] of fixtures) {
    assert.match(first.stdout, new RegExp(`${tool}/kinds.json: no change`), first.stderr);
    assert.notEqual(read(`${tool}/kinds.json`).checked, "2000-01-01");
  }
  fill();
  put(join(pages, "zcode/mcp-services.html"), "<p>Gone.</p><script>A server.</script>");
  const changed = run();
  assert.equal(changed.status, 1);
  assert.match(changed.stdout, /zcode\/kinds\.json: 1 no longer supported/);
  assert.match(changed.stdout, /openclaw\/kinds\.json: no change/);
});

test("the types of Codex values follow the official schema", (t) => {
  const { pages, put, run, fill, shapes } = fixture(t);
  assert.match(run("--write").stdout, /shapes\.rs: changed/);
  fill();
  assert.match(shapes(), /VERIFIED: \[u32; 3\] = \[1, 2, 3\]/);
  assert.match(shapes(), /const LEVEL: Shape = Shape::Word\(&\["low", "high"\]\);/);
  assert.equal(run().status, 0);

  const schema = structuredClone(codexSchema);
  schema.definitions.Level.enum.push("max");
  put(join(pages, "codex/core/config.schema.json"), JSON.stringify(schema));
  const before = shapes();
  const changed = run();
  assert.equal(changed.status, 1);
  assert.match(changed.stdout, /shapes\.rs: changed/);
  assert.equal(shapes(), before);
  assert.equal(run("--write").status, 0);
  assert.match(shapes(), /"max"/);
});
