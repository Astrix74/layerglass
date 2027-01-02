import assert from "node:assert/strict";
import { test } from "node:test";
import { antigravityFields, antigravityKeys } from "../catalog/antigravity.mjs";
import { settingsTable, withTexts } from "../catalog/texts.mjs";
import { changes } from "../catalog.mjs";
import { antigravityPages } from "./catalog-fixtures.mjs";

test("Antigravity follows object choices, leaves maps closed and reports schema changes", () => {
  const shape = { description: "Voice", properties: { level: { description: "First" } } };
  const rows = antigravityKeys({
    $defs: { audio: shape },
    properties: { voice: { anyOf: [{ $ref: "#/$defs/audio" }] } },
  });
  const next = antigravityKeys({
    properties: { voice: { description: "Second", additionalProperties: { type: "string" } } },
  });
  assert.deepEqual(changes(rows, next, "key"), {
    added: ["voice.<name>"],
    removed: ["voice.level"],
    changed: ["voice"],
    reordered: [],
  });
  assert.throws(() => antigravityKeys({ properties: {} }), /no settings/);
  assert.throws(() => antigravityKeys({ properties: { x: { $ref: "#/$defs/gone" } } }), /invalid reference/);
});

test("Antigravity combines plugin metadata with skill fields and rejects missing tables", () => {
  const [skills, subagents, hooks, plugins, mcp, releases] = [
    "skills",
    "subagents",
    "hooks",
    "build-plugins",
    "mcp",
    "CHANGELOG",
  ].map((key) => antigravityPages[`${key}.md`]);
  const pages = { skills, subagents, hooks, plugins, mcp, releases };
  assert.equal(antigravityFields(pages).skill.get("extra"), "Label");
  assert.throws(() => antigravityFields({ ...pages, hooks: "" }), /Hook handler/);
});

test("Antigravity keeps the old source for settings outside the schema until documented", () => {
  const keys = [{ key: "mcpServers", topic: "old", en: "Prior", zh: "原有", source: "old" }];
  const list = settingsTable(() => ({ keys }), "settings.json", [], { mcpServers: "settings.md" }).lists[1];
  assert.deepEqual(withTexts(list.rows, "key", keys), { items: keys, missing: [], reworded: [] });
});
