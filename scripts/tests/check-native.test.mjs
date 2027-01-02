// Checks the native verification script's arguments, interpretation of OpenCode results, and sandbox rules without
// starting any tools.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { parseArguments, written } from "../check-native.mjs";
import { hasValue, TOOLS } from "../native/configurations.mjs";
import { offline } from "../native/sandbox.mjs";

test("accepts default and explicit program paths", () => {
  const { chosen, update } = parseArguments(["kimi", "openclaw=/opt/a=b/openclaw.mjs", "--update"]);
  assert.equal(update, true);
  assert.deepEqual(
    chosen.map(({ key, program }) => [key, program]),
    [
      ["kimi", TOOLS.kimi.program],
      ["openclaw", "/opt/a=b/openclaw.mjs"],
    ],
  );
});

test("explains missing or unknown tools and missing required paths", () => {
  assert.throws(() => parseArguments([]), /Specify a tool/);
  assert.throws(() => parseArguments(["claude"]), /Unknown tool claude/);
  assert.throws(() => parseArguments(["constructor"]), /Unknown tool/);
  assert.throws(() => parseArguments(["openclaw"]), /openclaw=<path>/);
});

test("writes one configuration per line without changing the data", () => {
  const recorded = { program: "Kimi Code 1.0.0", command: "kimi", cases: [{ config: "a" }, { config: "b\nc" }] };
  const text = written(recorded);
  assert.deepEqual(JSON.parse(text), recorded);
  assert.equal(text.split("\n").length, 4);
});

test("ignores empty containers after OpenCode discards invalid values", () => {
  assert.equal(hasValue({ compaction: {} }), false);
  assert.equal(hasValue({ skills: { paths: [] } }), false);
  assert.equal(hasValue({ websearch: false }), true);
  assert.equal(hasValue({ update: null }), true);
});

test("records the program, command and distinct configurations for each tool", () => {
  for (const [key, tool] of Object.entries(TOOLS)) {
    const file = new URL(`../../crates/layerglass-core/tests/native_checks/${key}.json`, import.meta.url);
    const { program, command, cases } = JSON.parse(readFileSync(file, "utf8"));
    assert.ok(program.startsWith(`${tool.name} `) && command, key);
    const distinct = new Set(cases.map((item) => JSON.stringify([item.config, item.files])));
    assert.equal(distinct.size, cases.length, key);
  }
});

test("blocks network access and opening URLs by default and allows loopback only on request", () => {
  const closed = offline("/private/tmp/root", "/opt/tool");
  assert.match(closed, /\(deny network\*\)/);
  assert.match(closed, /\(deny lsopen\)/);
  assert.doesNotMatch(closed, /allow network/);
  const loopback = offline("/private/tmp/root", "/opt/tool", { folder: "/opt", loopback: true });
  assert.match(loopback, /\(allow network\* \(local ip "localhost:\*"\) \(remote ip "localhost:\*"\)\)/);
  assert.match(loopback, /\(allow file-read\* \(subpath "\/opt"\)\)/);
});
