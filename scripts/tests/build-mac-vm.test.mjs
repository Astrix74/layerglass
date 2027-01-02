// Verifies which build inputs are allowed using a separate source tree and sample offline dependencies. The tests never
// run a real virtual machine or modify the template.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { buildFiles, checkEntries, excludeTarget, manifest } from "../build-mac-vm.mjs";

function tree(t) {
  const base = mkdtempSync(join(tmpdir(), "layerglass-input-"));
  t.after(() => rmSync(base, { recursive: true, force: true }));
  const put = (path, text = "fixture") => {
    mkdirSync(dirname(join(base, path)), { recursive: true });
    writeFileSync(join(base, path), text);
  };
  put("crates/layerglass-core/src/lib.rs");
  put("apps/windows/Cargo.toml");
  put("apps/macos/Layerglass/App/LayerglassApp.swift");
  put("apps/macos/Updater/UpdaterApp.swift");
  return { base, put };
}

test("captures the app sources without personal Xcode settings, host build artifacts or credentials", () => {
  const files = buildFiles(".");
  assert.ok(files.includes("crates/layerglass-core/src/lib.rs"));
  assert.ok(files.includes("crates/layerglass-review/prompts/revise.md"));
  assert.ok(files.includes("apps/macos/Layerglass/App/LayerglassApp.swift"));
  assert.doesNotMatch(manifest(".", files), /xcuserdata|\.cargo\/|\.git\/|\/Build\/|\/target\//);
});

test("includes each tool catalog in the build manifest and rejects other file names", (t) => {
  const { base, put } = tree(t);
  const catalog = "crates/layerglass-core/catalog/new-tool";
  const tables = ["kinds.json", "settings.json", "requirements.json", "terminal.json", "fields.json"].map((file) =>
    join(catalog, file),
  );
  for (const path of tables) put(path);
  const files = buildFiles(base);
  for (const path of tables) assert.ok(files.includes(path), path);
  put(join(catalog, "other.json"));
  assert.throws(() => buildFiles(base), /Unregistered/);
});

test("rejects a kind catalog outside a tool directory", (t) => {
  const { base, put } = tree(t);
  put("crates/layerglass-core/catalog/kinds.json");
  assert.throws(() => buildFiles(base), /Unregistered/);
});

test("sends every file referenced by the app build settings to the virtual machine", () => {
  const files = buildFiles(".");
  const project = readFileSync("apps/macos/Layerglass.xcodeproj/project.pbxproj", "utf8");
  const named = [...project.matchAll(/\b(?:CODE_SIGN_ENTITLEMENTS|INFOPLIST_FILE) = "?([^";]+)"?;/g)].map(
    ([, name]) => name,
  );
  // Only the test program uses the UI test entitlements file. App packaging excludes it.
  const used = new Set(named.filter((name) => !name.startsWith("LayerglassUITests")));
  assert.ok(used.size > 0);
  for (const name of used) assert.ok(files.includes(`apps/macos/${name}`), name);
});

test("excludes test records and rejects unknown files and symbolic links in the same directory", (t) => {
  const { base, put } = tree(t);
  const reports = "crates/layerglass-core/tests/tool_reports";
  const before = buildFiles(base);
  put(join(reports, "all.json"));
  put("crates/layerglass-core/tests/native_checks/kimi.json");
  put("crates/layerglass-review/tests/unit/fixtures/v1.sql");
  assert.deepEqual(buildFiles(base), before);
  put(join(reports, "other.json"));
  assert.throws(() => buildFiles(base), /Unregistered/);
  rmSync(join(base, reports, "other.json"));
  symlinkSync("all.json", join(base, reports, "kimi.json"));
  assert.throws(() => buildFiles(base), /Can't verify/);
});

test("tracks new files and uncommitted edits in the source manifest and ignores docs and build caches", (t) => {
  const { base, put } = tree(t);
  for (const path of buildFiles(base)) put(path);
  const initial = manifest(base, buildFiles(base));
  put("README.md");
  put("apps/macos/Build/cache.json");
  assert.equal(manifest(base, buildFiles(base)), initial);
  put("crates/layerglass-core/src/lib.rs", "changed");
  const changed = manifest(base, buildFiles(base));
  assert.notEqual(changed, initial);
  put("crates/layerglass-core/src/another.rs");
  assert.notEqual(manifest(base, buildFiles(base)), changed);
});

test("keeps unrelated files and symbolic links to source directories or input ancestors out of the archive", (t) => {
  const { base, put } = tree(t);
  put("crates/settings.json");
  assert.throws(() => buildFiles(base), /Unregistered/);
  rmSync(join(base, "crates/settings.json"));
  symlinkSync(join(base, "crates"), join(base, "scripts"));
  assert.throws(() => manifest(base, ["scripts/core-swift.sh"]), /not a regular directory/);
  rmSync(join(base, "apps/windows"), { recursive: true });
  symlinkSync(join(base, "crates"), join(base, "apps/windows"));
  assert.throws(() => buildFiles(base), /not a regular directory/);
});

test("keeps Windows packages for offline Cargo builds when filtering Rust cross-compilation targets", (t) => {
  const { base, put } = tree(t);
  const name = "1.95.0-aarch64-apple-darwin";
  const windows = "vendor/winapi-i686-pc-windows-gnu-0.4.0/Cargo.toml";
  const target = `${name}/lib/rustlib/x86_64-pc-windows-gnu/lib/example`;
  put(windows);
  put(target);
  const opts = { cwd: base, encoding: "utf8", env: { ...process.env, COPYFILE_DISABLE: "1" } };
  execFileSync("tar", ["-cf", "test.tar", excludeTarget(name), "vendor", name], opts);
  const entries = execFileSync("tar", ["-tf", "test.tar"], opts).split("\n");
  assert.ok(entries.includes(windows));
  assert.ok(!entries.includes(target));
});

test("requires one main executable and rejects extra entries and parent paths in the returned archive", () => {
  const binary = "Layerglass.app/Contents/MacOS/Layerglass";
  checkEntries(["Layerglass.app/", binary]);
  for (const invalid of [[], [binary, binary], [binary, "Other.app/"], [binary, "Layerglass.app/../extra"]]) {
    assert.throws(() => checkEntries(invalid));
  }
});
