// Checks the swift-format script's source list and behavior without Xcode. Generated bindings stay out of the list.
// Without Xcode, the check fails and formatting skips Swift.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { test } from "node:test";
import { swiftSources, withoutToolOutcome } from "../swift-format.mjs";

/** An app source tree that exists only in a temporary directory. Each test creates and removes its own tree. */
function tree(t, entries) {
  const base = mkdtempSync(join(tmpdir(), "layerglass-swift-format-"));
  t.after(() => rmSync(base, { recursive: true, force: true }));
  for (const path of entries) {
    mkdirSync(dirname(join(base, path)), { recursive: true });
    writeFileSync(join(base, path), "struct Fixture {}\n");
  }
  return base;
}

test("includes handwritten sources and excludes generated bindings and local build directories", (t) => {
  const base = tree(t, [
    "Layerglass/Config/Session/ConfigurationModel.swift",
    "LayerglassTests/AppModelTests.swift",
    "LayerglassUITests/LaunchTests.swift",
    "Benchmarks/Profile.swift",
    "Build/Generated/layerglass_app.swift",
    "Build/DerivedData.noindex/ConfigurationModel.swift",
    ".hidden/Local.swift",
  ]);
  assert.deepEqual(
    swiftSources(base).map((path) => basename(path)),
    ["Profile.swift", "ConfigurationModel.swift", "AppModelTests.swift", "LaunchTests.swift"],
  );
});

test("fails the check and explains why when swift format is missing", () => {
  const outcome = withoutToolOutcome("--check", "xcrun is unavailable");
  assert.equal(outcome.status, 1);
  assert.equal(outcome.stream, "error");
  assert.match(outcome.message, /Swift format check failed.*xcrun is unavailable/);
});

test("skips Swift formatting, explains why and succeeds when swift format is missing", () => {
  const outcome = withoutToolOutcome("--write", "xcrun is unavailable");
  assert.equal(outcome.status, 0);
  assert.equal(outcome.stream, "log");
  assert.match(outcome.message, /Skipping Swift formatting.*xcrun is unavailable/);
});
