import assert from "node:assert/strict";
import { test } from "node:test";
import { kimiFields, kimiFlags, kimiKeys, kimiOtherKeys, kimiTables } from "../catalog/kimi.mjs";
import { changes } from "../catalog.mjs";
import { kimiConfig, kimiFlag, kimiPages, kimiPolicy, offlineKeys, row } from "./catalog-fixtures.mjs";

test("Kimi detects changed, removed and new settings, including legacy sections", () => {
  const flags = kimiFlags(kimiFlag);
  const before = kimiKeys(kimiConfig, flags);
  const after = kimiKeys(kimiConfig.replace(row("name"), row("new")), kimiFlags(kimiFlag.replace("Show", "Hide")));
  const delta = changes(before, after, "key");
  assert.deepEqual(delta.added, ["new"]);
  assert.deepEqual(delta.removed, ["name"]);
  assert.deepEqual(delta.changed, ["experimental.cli.demo", "experimental.desktop.demo", "experimental.demo"]);
  assert.ok(before.some((r) => r.key === "background.name"));
  assert.throws(() => kimiKeys("missing", flags), /Top-level/);
  assert.throws(() => kimiFlags("throw Error()"), /flag/);
});

test("Kimi keeps policy and terminal keys separate and expands plugin and skill aliases", () => {
  const { terminal, requirements } = kimiOtherKeys(
    kimiConfig,
    kimiPolicy,
    kimiPages["docs/en/release-notes/changelog.md"],
  );
  assert.equal(requirements[0].key, "demo.limit");
  assert.equal(terminal[1].key, "markdown.mermaid");
  const [skills, agents, hooks, plugins] = ["skills", "agents", "hooks", "plugins"].map(
    (name) => kimiPages[`docs/en/customization/${name}.md`],
  );
  const fields = kimiFields(
    kimiConfig,
    kimiPolicy,
    skills + row("whenToUse", "Also accepts when_to_use"),
    agents,
    hooks,
    plugins,
  );
  assert.equal(fields.command.get("label"), "- `label` title");
  assert.ok(fields.skill.has("when_to_use"));
  assert.throws(() => kimiOtherKeys(kimiConfig, "", ""), /policy/);
});

test("Kimi keeps the digest of a setting inferred from the provider lookup", async (t) => {
  const items = await offlineKeys(t, "kimi", kimiTables, kimiPages, "default_provider");
  assert.equal(items[0].source, "old");
  assert.equal(items[0].topic, "old");
  assert.equal(items[1].topic, null);
});
