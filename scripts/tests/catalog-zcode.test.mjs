import assert from "node:assert/strict";
import { test } from "node:test";
import { htmlFields, zcodeKeys, zcodeTables } from "../catalog/zcode.mjs";
import { changes } from "../catalog.mjs";
import { offlineKeys, zcodePages, zcodeSchema } from "./catalog-fixtures.mjs";

test("ZCode reports additions, removals and edits within referenced configuration objects", () => {
  const before = zcodeKeys(zcodeSchema.replace("active:", "old: z.number(),\n  active:"));
  const next = zcodeKeys(zcodeSchema.replace("active: z.boolean()", "new: z.string(),\n  active: z.number()"));
  assert.deepEqual(changes(before, next, "key"), {
    added: ["view.new"],
    removed: ["view.old"],
    changed: ["view.active"],
    reordered: [],
  });
  assert.throws(() => zcodeKeys("throw Error()"), /Missing declaration/);
});

test("ZCode extracts shared HTML cells and refuses absent reference tables", () => {
  const fields = htmlFields("<table><tr><td>one / two</td><td><b>Shared</b></td></tr></table>", "one");
  assert.equal(fields.get("two"), "Shared");
  assert.throws(() => htmlFields("<script>bad()</script>", "one"), /missing table/);
});

test("ZCode preserves the migration marker without a schema row", async (t) => {
  const items = await offlineKeys(t, "zcode", zcodeTables, zcodePages, "plugins.visualizeDefaultOffMigrated");
  assert.equal(items[0].source, "old");
  assert.ok(items.some((r) => r.key === "model.demo"));
});
