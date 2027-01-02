import assert from "node:assert/strict";
import { test } from "node:test";
import { openClawKeys, openClawRecords, openClawTables } from "../catalog/openclaw.mjs";
import { changes } from "../catalog.mjs";
import { offlineKeys, offlineTables, openClawPages } from "./catalog-fixtures.mjs";

test("OpenClaw follows text imports, prefers help to labels and reports additions, removals and edits", async () => {
  const files = {
    ...openClawPages,
    "src/config/schema.help.ts":
      'import { EXTRA_FIELD_HELP } from "./schema.help.extra.js";\nexport const FIELD_HELP = {\n  ...EXTRA_FIELD_HELP,\n};',
    "src/config/schema.help.extra.ts":
      'throw Error();\nexport const EXTRA_FIELD_HELP = {\n  toggle:\n    "New hint",\n  "agents.defaults.test": "Added",\n};',
  };
  const before = openClawKeys(await openClawRecords((name) => openClawPages[name]));
  const after = openClawKeys(await openClawRecords((name) => files[name]));
  assert.deepEqual(changes(before, after, "key"), {
    added: ["agents.defaults.test"],
    removed: ["demo"],
    changed: ["toggle"],
    reordered: [],
  });
  await assert.rejects(
    openClawRecords(() => "broken"),
    /no records/,
  );
  assert.throws(() => openClawKeys(new Map()), /no settings/);
});

test("OpenClaw retains manually checked legacy entries and picks up declaration and manual fields", async (t) => {
  const keys = await offlineKeys(t, "openclaw", openClawTables, openClawPages, "agents.list");
  assert.equal(keys[0].source, "old");
  assert.ok(keys.some((k) => k.key === "logging.maxFileBytes"));
  const [, agentTable, fieldsTable] = await offlineTables(t, "openclaw", openClawTables, openClawPages, []);
  const fields = Object.fromEntries(
    fieldsTable.lists.map(({ name, rows }) => [name, new Map(rows.map((r) => [r.field, r.text]))]),
  );
  const agent = agentTable.lists.find((list) => list.name === "keys");
  assert.deepEqual(
    agent.rows.map((row) => row.key),
    ["image.mode"],
  );
  assert.equal(fields.hook.get("name"), "name: fake");
  assert.equal(fields.provider.get("active"), "z.boolean(),");
  assert.equal(fields.hookEvent.get("stop"), "Label");
});
