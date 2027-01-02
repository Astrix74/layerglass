import assert from "node:assert/strict";
import { test } from "node:test";
import { flagRows, frontmatter, schemaFields, schemaKeys } from "../catalog/opencode.mjs";
import { groupedKeys } from "../catalog/texts.mjs";
import { changes } from "../catalog.mjs";

test("OpenCode keeps scalar alternatives, collapses maps and uses the type when no description exists", () => {
  const schema = {
    $defs: { entry: { type: "object", properties: { startup: { type: "integer" } } } },
    properties: {
      $schema: { type: "string" },
      model: { oneOf: [{ type: "string" }, { $ref: "#/$defs/entry" }] },
      warming: { anyOf: [{ type: "boolean" }, { $ref: "#/$defs/entry" }] },
      agent: { properties: { build: { type: "object" } } },
      mcp: {
        properties: { timeout: { $ref: "#/$defs/entry" }, servers: { additionalProperties: { type: "string" } } },
        additionalProperties: { type: "object" },
      },
    },
  };
  assert.deepEqual(schemaKeys(schema), [
    { key: "model", text: "string | object" },
    { key: "warming", text: "boolean | object" },
    { key: "warming.startup", text: "integer" },
    { key: "agent.<name>", text: "object" },
    { key: "mcp.timeout.startup", text: "integer" },
    { key: "mcp.servers.<name>", text: "map" },
    { key: "mcp.<name>", text: "object" },
  ]);
});

test("OpenCode reads multiline flag literals as text and adds only missing switches", () => {
  const source = 'throw new Error();\nexport const registry = {\n  foo: "First",\n  bar:\n    "Second",\n} as const';
  const keys = flagRows({ properties: { experimental: { properties: { foo: { type: "boolean" } } } } }, source);
  assert.deepEqual(keys, [
    { key: "experimental.foo", text: "First" },
    { key: "experimental.bar", text: "Second" },
  ]);
  assert.throws(() => flagRows({ properties: {} }, "nothing"), /registry/);
});

test("OpenCode field lists combine new and old forms without repeating a name", () => {
  const old = { additionalProperties: { properties: { model: { type: "string" }, variant: { type: "string" } } } };
  const current = {
    additionalProperties: {
      anyOf: [
        { properties: { model: { type: "string", description: "Choice" } } },
        { properties: { request: { type: "object" } } },
      ],
    },
  };
  const config = {
    properties: {
      agents: current,
      agent: old,
      commands: current,
      command: old,
      mcp: { properties: { servers: current }, ...old },
      providers: current,
      provider: old,
      lsp: { anyOf: [{ type: "boolean" }, current] },
    },
  };
  const lists = schemaFields(config);
  assert.deepEqual(lists.subagent, [
    { field: "model", text: "Choice" },
    { field: "request", text: "object" },
    { field: "variant", text: "string" },
  ]);
  assert.deepEqual(lists.languageServer, lists.subagent.slice(0, 2));
  assert.throws(() => frontmatter("## Frontmatter\n| `name` | A label |", ""), /license/);
});

test("OpenCode keeps custom groups, removes vanished keys and leaves new keys ungrouped", () => {
  const keys = [
    { key: "gone", topic: "a" },
    { key: "kept", topic: "b" },
  ];
  const after = groupedKeys(
    [
      { key: "added", text: "string" },
      { key: "kept", text: "boolean" },
    ],
    keys,
  );
  assert.deepEqual(
    after.map(({ key, topic }) => [key, topic]),
    [
      ["kept", "b"],
      ["added", null],
    ],
  );
  const delta = changes(keys, after, "key");
  assert.deepEqual(delta.added, ["added"]);
  assert.deepEqual(delta.removed, ["gone"]);
});
