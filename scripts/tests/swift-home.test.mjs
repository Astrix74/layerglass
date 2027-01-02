// Checks the Mac app, unit tests and UI tests for calls that bypass the temporary home folder and reach the developer's
// real home folder.
import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../", import.meta.url));
const FOLDERS = ["apps/macos/Layerglass", "apps/macos/LayerglassTests", "apps/macos/LayerglassUITests"];
const REAL_HOME = new RegExp(
  [
    "homeDirectoryForCurrentUser",
    // Check both NSHomeDirectory() and NSHomeDirectoryForUser() calls that look up home directories.
    "NSHomeDirectory",
    "NSSearchPathForDirectoriesInDomains",
    "homeDirectory\\(forUser",
    "\\.homeDirectory\\b",
    "expandingTildeInPath",
    // Check FileManager directory lookups using url(for:) and urls(for:).
    "\\.urls?\\(\\s*for:",
    // Check properties that point into the home folder, such as URL.applicationSupportDirectory. Exclude
    // URL.temporaryDirectory.
    "URL\\.(?!temporary)[a-zA-Z]+Directory\\b",
  ].join("|"),
);

/** Every Swift file under `dir`. */
function swiftFiles(dir) {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return swiftFiles(path);
    return path.endsWith(".swift") ? [path] : [];
  });
}

test("the known ways of reaching the real home are recognised", () => {
  for (const line of [
    "FileManager.default.homeDirectoryForCurrentUser",
    "NSHomeDirectory()",
    'FileManager.default.homeDirectory(forUser: "you")',
    'URL.homeDirectory.appending(path: ".claude")',
    '("~/.claude" as NSString).expandingTildeInPath',
    "FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)",
    "try FileManager.default.url(for: .libraryDirectory, in: .userDomainMask, appropriateFor: nil, create: false)",
    "URL.applicationSupportDirectory",
    'URL.libraryDirectory.appending(path: "Preferences")',
    'NSHomeDirectoryForUser("you")',
    "NSSearchPathForDirectoriesInDomains(.libraryDirectory, .userDomainMask, true)",
  ]) {
    assert.ok(REAL_HOME.test(line), line);
  }
  // Exclude app-defined identifiers with the same names to avoid false positives. They have no connection to the system
  // home directory APIs.
  for (const line of [
    "model.title(of: page)",
    "setup.home",
    "NSWorkspace.shared.urlForApplication(withBundleIdentifier: id)",
    "URL.temporaryDirectory",
  ]) {
    assert.ok(!REAL_HOME.test(line), line);
  }
});

test("no Swift file in the app or its tests asks for the real home folder", () => {
  const found = FOLDERS.flatMap((folder) => swiftFiles(join(root, folder)))
    .filter((path) => REAL_HOME.test(readFileSync(path, "utf8")))
    .map((path) => path.slice(root.length));
  assert.deepEqual(found, []);
});
