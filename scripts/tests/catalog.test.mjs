// Uses sample pages to test parsing of the settings index, keyboard shortcuts, field tables, and Codex configuration
// reference. Also tests merging descriptions and verifying sources for kinds. Finally checks that every catalog item in
// the repository has both English and Chinese descriptions.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { documentedFields, keybindingRows, settingsRows } from "../catalog/claude.mjs";
import { configOptions, configRows, hookRows, requirementRows } from "../catalog/codex.mjs";
import { sourceOf, sourcePages, staleFacts } from "../catalog/kinds.mjs";
import { plain } from "../catalog/markdown.mjs";
import { digest, withNames, withTexts, words } from "../catalog/texts.mjs";
import { changes, render } from "../catalog.mjs";

const page = (index, sections) => ["# All settings", "", "## Settings index", "", ...index, "", ...sections].join("\n");
const row = (key, text, topic, scope) => `| [\`${key}\`](#${key.toLowerCase()}) | ${text} | ${topic} | ${scope} |`;

const SETTINGS = page(
  [
    "| Key | Description | Topic | Scope |",
    "| :- | :- | :- | :- |",
    row("model", "Change the [model](https://x/model.md) Claude Code starts with", "Model and responses", "Any file"),
    row("permissions.allow", "Approve listed tool uses, such as `Bash(git *)`", "Permission settings", "Any file"),
    row("diffTool", "Open diffs in the IDE", "Global config settings", "Global config"),
  ],
  [
    "## Model and responses",
    "### `model`",
    "```bash",
    "# not a heading",
    "## not a section either",
    "```",
    "## Permission settings",
    "### `permissions.allow`",
    "## Global config settings",
    "### `diffTool`",
  ],
);
test("reads each settings key with its topic, scope and official wording", () => {
  const { topics, keys } = settingsRows(SETTINGS);
  assert.deepEqual(topics, [
    { id: "model-and-responses", en: "Model and responses" },
    { id: "permission-settings", en: "Permission settings" },
    { id: "global-config-settings", en: "Global config settings" },
  ]);
  assert.deepEqual(keys[0], {
    key: "model",
    anchor: "model",
    topic: "model-and-responses",
    scope: ["user", "project", "local", "managed"],
    text: "Change the model Claude Code starts with",
  });
  assert.equal(keys[1].text, "Approve listed tool uses, such as Bash(git *)");
  assert.deepEqual(keys[2].scope, ["global"]);
});

test("stops on a settings page it can't place", () => {
  assert.throws(() => settingsRows(SETTINGS.replace("| Any file |", "| Somewhere new |")), /unknown scope/);
  assert.throws(() => settingsRows(SETTINGS.replace("### `diffTool`", "")), /no section/);
  assert.throws(() => settingsRows("# All settings"), /no rows/);
});

test("reads keybinding contexts and actions, keeping the first of two rows with one name", () => {
  const table = (contexts, actions) =>
    ["| Context | Description |", ...contexts, "| Action | Default | Description |", ...actions].join("\n");
  const contexts = ["| `Chat` | Main input |"];
  const actions = ["| `chat:submit` | Enter | Submit it |", "| `chat:submit` | Enter | Again |"];
  assert.deepEqual(keybindingRows(table(contexts, actions)), {
    contexts: [{ name: "Chat", text: "Main input" }],
    actions: [{ action: "chat:submit", text: "Submit it" }],
  });
  assert.throws(() => keybindingRows(table([], actions)), /no contexts/);
  assert.throws(() => keybindingRows(table(contexts, [])), /no actions/);
});

test("writes one entry per line and lists what changed", () => {
  const text = render({ checked: "2026-11-03" }, [["keys", [{ key: "a" }, { key: "b" }]]]);
  assert.equal(text, '{\n  "checked": "2026-11-03",\n  "keys": [\n    {"key":"a"},\n    {"key":"b"}\n  ]\n}\n');
  assert.deepEqual(JSON.parse(text).keys, [{ key: "a" }, { key: "b" }]);
  const c = changes([{ key: "a", en: "x" }, { key: "gone" }], [{ key: "a", en: "y" }, { key: "new" }], "key");
  assert.deepEqual(c, { added: ["new"], removed: ["gone"], changed: ["a"], reordered: [] });
});

test("markdown becomes plain text", () => {
  assert.equal(plain("Use [`/model`](https://x) or **bold** \\| `code`"), "Use /model or bold | code");
});

test("reads the fields under each heading once, in the order of the page", () => {
  const table = (heading, rows) => [heading, "", "| Field | Required | Description |", "| :- | :- | :- |", ...rows, ""];
  const md = [
    ...table("## Fields", [
      "| `name` | No | Name shown in the [menu](x.md). Defaults to the folder. |",
      "| [`a-b`](#a-b) | No | One or the other: `x \\| y` |",
    ]),
    ...table("## More fields", ["| `name` | No | Again |", "| `extra` | No | Another |"]),
    "## Empty",
  ].join("\n");
  assert.deepEqual(documentedFields(md, ["Fields", "More fields"]), [
    { field: "name", text: "Name shown in the menu. Defaults to the folder." },
    { field: "a-b", text: "One or the other: x | y" },
    { field: "extra", text: "Another" },
  ]);
  assert.throws(() => documentedFields(md, ["Other"]), /no heading/);
  assert.throws(() => documentedFields(md, ["Empty"]), /no fields/);
});

test("the digest ignores formatting and quote style, and notices a changed word", () => {
  const of = (text) => digest(words(text));
  assert.equal(of("Use **the** [model](x.md)\n`it's` on"), of("Use the model it\u2019s on"));
  assert.notEqual(of("Use the model"), of("Use a model"));
});

test("entries keep our texts, and say which are missing or were reworded", () => {
  const committed = [
    { key: "same", en: "Ours", zh: "我们的", source: digest(words("Official.")) },
    { key: "moved", en: "Ours too", zh: "也是我们的", source: digest(words("Before.")) },
    { key: "half", en: "Only English", zh: " ", source: digest(words("Half.")) },
    { key: "gone", en: "x", zh: "x", source: "x" },
  ];
  const rows = [
    { key: "same", topic: "a", text: "Official." },
    { key: "moved", topic: "a", text: "After." },
    { key: "half", topic: "b", text: "Half." },
    { key: "new", topic: "b", text: "New." },
  ];
  const { items, missing, reworded } = withTexts(rows, "key", committed);
  assert.deepEqual(items[0], { key: "same", topic: "a", en: "Ours", zh: "我们的", source: committed[0].source });
  assert.deepEqual([items[1].en, items[1].source], ["Ours too", digest(words("After."))]);
  assert.deepEqual([items[3].en, items[3].zh], ["", ""]);
  assert.deepEqual(reworded, [{ name: "moved", text: "After." }]);
  assert.deepEqual(missing, [
    { name: "half", text: "Half." },
    { name: "new", text: "New." },
  ]);
  // Use the original sentences only as prompts for review. Keep them out of the table.
  assert.ok(items.every((item) => !("text" in item)));
});

test("topics take the official heading and keep our Chinese name", () => {
  const { items, missing } = withNames(
    [
      { id: "model", en: "Model" },
      { id: "new", en: "New" },
    ],
    [{ id: "model", en: "Old heading", zh: "模型" }],
  );
  assert.deepEqual(items, [
    { id: "model", en: "Model", zh: "模型" },
    { id: "new", en: "New", zh: "" },
  ]);
  assert.deepEqual(missing, [{ name: "new", text: "New" }]);
});

const REFERENCE = [
  "## `config.toml`",
  "<ConfigTable options={[",
  '  { key: "model", type: "string", description: "Model to use (e.g., `gpt`)." },',
  '  { key: "features.hooks", type: "boolean", description:',
  '    "Turn hooks " + "on." },',
  '  { key: "history.persistence", type: "string", description: `Save it.` },',
  '  { key: "elsewhere", type: "string", description: "Found last." },',
  "]} />",
  "## `requirements.toml`",
  '  { key: "not_this", description: "x" },',
].join("\n");

test("reads Codex's options without running the page, joined strings and all", () => {
  assert.deepEqual(configOptions(REFERENCE.slice(0, REFERENCE.indexOf("## `req"))), [
    { key: "model", text: "Model to use (e.g., gpt)." },
    { key: "features.hooks", text: "Turn hooks on." },
    { key: "history.persistence", text: "Save it." },
    { key: "elsewhere", text: "Found last." },
  ]);
});

test("config.toml and requirements.toml each get their own keys", () => {
  assert.deepEqual(
    configRows(REFERENCE).map(({ key }) => key),
    ["model", "features.hooks", "history.persistence", "elsewhere"],
  );
  const requirements = requirementRows(
    `${REFERENCE}\n{ key: "hooks[].path", description: "First." }, { key: "hooks[].path", description: "Last." }`,
  );
  assert.deepEqual(requirements.keys, [
    { key: "not_this", topic: "requirements", text: "x" },
    { key: "hooks[].path", topic: "requirements", text: "Last." },
  ]);
});

test("a Codex reference whose headings moved stops the run instead of giving an empty or mixed table", () => {
  const withoutConfig = REFERENCE.replace("## `config.toml`", "## Configuration");
  const withoutRequirements = REFERENCE.replace("## `requirements.toml`", "## Requirements");
  assert.throws(() => configRows(withoutConfig), /config\.toml/);
  assert.throws(() => configRows(withoutRequirements), /config\.toml/);
  assert.throws(() => requirementRows(withoutRequirements), /requirements\.toml/);
  assert.throws(() => configRows("## `config.toml`\n\nNothing.\n\n## `requirements.toml`\n"), /no keys/);
});

test("a kind's text holds while its page still has the sentence behind it", () => {
  const fact = (sentence, link) => ({ en: "Ours", zh: "我们的", link, source: sourceOf(sentence) });
  const table = {
    lang: { en: "en", zh: "zh-CN" },
    kinds: [
      { kind: "mcp", facts: [fact("Servers start once.", "https://code.claude.com/docs/{lang}/mcp#start")] },
      { kind: "codexMcp", facts: [fact("Each server gets a table.", "https://learn.chatgpt.com/docs/extend/mcp")] },
    ],
  };
  const urls = ["https://code.claude.com/docs/en/mcp", "https://learn.chatgpt.com/docs/extend/mcp"];
  assert.deepEqual(sourcePages(table), urls);
  const stale = (claude, codex) =>
    staleFacts(
      table,
      new Map([
        [urls[0], claude],
        [urls[1], codex],
      ]),
    ).map(({ kind }) => kind);
  assert.deepEqual(stale("# MCP\n\nServers **start**\nonce. More.", "Each server gets a `table`."), []);
  assert.deepEqual(stale("Servers start twice.", "Text. Each server gets a table."), ["mcp"]);
  assert.deepEqual(stale("Servers", ""), ["mcp", "codexMcp"]);
});

const committed = (path) =>
  JSON.parse(readFileSync(new URL(`../../crates/layerglass-core/catalog/${path}`, import.meta.url), "utf8"));

test("every entry in the committed tables has our text in both languages and a digest", () => {
  const files = [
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
  for (const file of files) {
    const { checked, ...table } = committed(file);
    assert.match(checked, /^\d{4}-\d{2}-\d{2}$/);
    const topics = new Set((table.topics ?? []).map((topic) => topic.id));
    for (const [list, rows] of Object.entries(table).filter(([, rows]) => Array.isArray(rows))) {
      assert.ok(rows.length > 0, `${file} ${list}`);
      const incomplete = rows.filter(
        (row) =>
          !row.en.trim() ||
          !row.zh.trim() ||
          (list !== "topics" && !/^[0-9a-f]{12}$/.test(row.source)) ||
          (row.topic && !topics.has(row.topic)),
      );
      assert.deepEqual(incomplete, [], `${file} ${list}`);
    }
  }
  for (const tool of ["claude-code", "codex", "opencode", "kimi", "openclaw", "zcode", "antigravity"])
    for (const { kind, facts, verify } of committed(`${tool}/kinds.json`).kinds)
      for (const { en, zh, source } of verify ? [...facts, verify] : facts)
        assert.ok(en.trim() && zh.trim() && source.words > 0 && /^[0-9a-f]{12}$/.test(source.digest), kind);
});

test("Codex event order and descriptions follow Hooks subsections, including shared headings", () => {
  const page = "## Hooks\n### Start\nStarts here.\n### Before and After\nBoth events.\n## Other\n### End\nOutside.";
  assert.deepEqual(hookRows(page), [
    { field: "Start", text: "Starts here." },
    { field: "Before", text: "Both events." },
    { field: "After", text: "Both events." },
  ]);
  assert.throws(() => hookRows("## Hooks\nNo events."), /Hooks/);
  assert.deepEqual(
    changes([{ field: "Start" }, { field: "End" }], [{ field: "End" }, { field: "Start" }], "field").reordered,
    ["End", "Start"],
  );
});
