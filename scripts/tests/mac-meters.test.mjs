// Measurement programs drive the app by control ID. A changed ID leaves the program waiting until timeout, so this
// check verifies that each ID still exists.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../apps/macos/", import.meta.url));

/** All Swift source code in a folder. */
const source = (folder) =>
  readdirSync(join(root, folder), { recursive: true })
    .filter((name) => name.endsWith(".swift"))
    .map((name) => readFileSync(join(root, folder, name), "utf8"))
    .join("\n");

/** IDs containing colons in the source. Parts supplied by variables can match any text. */
function identifiers(text) {
  const written = [...text.matchAll(/"([a-z]+:(?:[^"\\]|\\\((?:[^()]|\([^()]*\))*\))*)"/g)].map(([, name]) => name);
  const literal = (part) => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return written.map(
    (name) =>
      new RegExp(
        `^${name
          .split(/\\\((?:[^()]|\([^()]*\))*\)/)
          .map(literal)
          .join(".+")}$`,
      ),
  );
}

test("every control the measurement programs use still exists in the app", () => {
  const used = [
    ...source("Benchmarks").matchAll(/(?:select|expect|find)\("([a-z]+:[^"\\]+)"|next: "([a-z]+:[^"\\]+)"/g),
  ];
  const names = new Set(used.map(([, control, next]) => control ?? next));
  assert.ok(names.size > 10);
  const known = identifiers(source("Layerglass"));
  assert.deepEqual(
    [...names].filter((name) => !known.some((pattern) => pattern.test(name))),
    [],
  );
});
