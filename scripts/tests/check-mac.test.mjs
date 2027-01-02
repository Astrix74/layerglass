// Creates isolated extraction files and string catalogs for the macOS build checks. Verifies that missing translations,
// obsolete strings, and build failures produce distinct results.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";
import {
  currentStringsData,
  expectedCases,
  lastBuilt,
  stringProblems,
  verifySelection,
  verifySummary,
  xcodeSelection,
} from "../check-mac.mjs";
import {
  bridgeDigest,
  candidateInputs,
  digest,
  verificationInputs,
  verifyBaseline,
  verifyHardening,
  verifyReleaseSections,
  verifyUpdater,
} from "../mac-candidate.mjs";
import { meters } from "../mac-meters.mjs";
import { checkAutomation, checkedTestCommand, checkTestBundle } from "../test-mac-vm.mjs";

test("Release uses executable code without coverage counters in each CPU slice", () => {
  const code = "  sectname __text\n   segname __TEXT\n";
  for (const arch of ["arm64", "x86_64"]) {
    verifyReleaseSections(arch, code);
    for (const line of ["segname __LLVM_COV", "sectname __llvm_prf_cnts", "sectname __llvm_covmap"]) {
      assert.throws(() => verifyReleaseSections(arch, code + line), new RegExp(arch));
    }
    assert.throws(() => verifyReleaseSections(arch, ""), /code section/);
  }
});

test("Release must carry the hardened runtime and every declared protection and refuse debuggers", () => {
  const signed = "CodeDirectory v=20500 size=460 flags=0x10002(adhoc,runtime) hashes=3+7 location=embedded\n";
  const released = "CodeDirectory v=20500 size=460 flags=0x10000(runtime) hashes=3+7 location=embedded\n";
  const process = "com.apple.security.hardened-process";
  const declared = { [process]: true, [`${process}.enhanced-security-version-string`]: "2" };
  verifyHardening(signed, { ...declared }, declared);
  verifyHardening(released, { ...declared, "com.example.other": true }, declared);
  assert.throws(() => verifyHardening(signed.replace(",runtime", ""), declared, declared), /Hardened Runtime/);
  // The check must fail even if a declaration disappears from both the source and the build artifact.
  assert.throws(() => verifyHardening(signed, {}, {}), /Enhanced Security/);
  assert.throws(() => verifyHardening(signed, { ...declared, [process]: false }, declared), /Enhanced Security/);
  assert.throws(() => verifyHardening(signed, { [process]: true }, { [process]: true }), /Enhanced Security/);
  assert.throws(
    () =>
      verifyHardening(
        signed,
        { ...declared, [`${process}.hardened-heap`]: false },
        { ...declared, [`${process}.hardened-heap`]: true },
      ),
    /doesn't match/,
  );
  assert.throws(
    () => verifyHardening(signed, { ...declared, [`${process}.enhanced-security-version-string`]: "1" }, declared),
    /enhanced-security-version-string/,
  );
  const debuggable = { ...declared, "com.apple.security.get-task-allow": true };
  assert.throws(() => verifyHardening(signed, debuggable, declared), /debug/);
  const open = { ...declared, "com.apple.security.cs.disable-library-validation": true };
  assert.throws(() => verifyHardening(signed, open, declared), /library validation/);
});

test("the updater carries exactly the permissions written in its entitlements", () => {
  const signed = "CodeDirectory v=20500 size=486 flags=0x10002(adhoc,runtime) hashes=4+7 location=embedded\n";
  const declared = { "com.apple.security.cs.disable-library-validation": true };
  verifyUpdater(signed, { ...declared }, declared);
  assert.throws(() => verifyUpdater(signed.replace(",runtime", ""), declared, declared), /Hardened Runtime/);
  for (const other of [{}, { ...declared, "com.apple.security.get-task-allow": true }])
    assert.throws(() => verifyUpdater(signed, other, declared), /don't match/);
});

test("guest test logs and reports reject credential markers before transfer", (t) => {
  const run = ([command, ...args]) => spawnSync(command, args, { encoding: "utf8" });
  const bundle = mkdtempSync(join(tmpdir(), "layerglass-output-"));
  t.after(() => rmSync(bundle, { recursive: true, force: true }));
  const trace = join(bundle, "summary");
  const clean = run(checkedTestCommand(trace, ["/bin/sh", "-c", "echo '{}'; echo warning >&2"]));
  assert.equal(clean.status, 0);
  assert.deepEqual(JSON.parse(clean.stdout), {});
  assert.equal(clean.stderr, "warning\n");
  assert.equal(run(checkTestBundle(bundle)).status, 0);
  assert.notEqual(run(checkTestBundle(join(bundle, "missing"))).status, 0);
  const failed = run(checkedTestCommand(trace, ["/bin/sh", "-c", "echo synthetic-value; exit 65"]));
  assert.equal(failed.status, 65);
  assert.ok(!failed.stdout.includes("synthetic-value"));
  assert.equal(run(checkTestBundle(bundle)).status, 1);
  for (const marker of [
    "not-a-real-token-synthetic",
    "not-a-real-token-...",
    "fake-personal-secret",
    "fake-project-secret",
    "fake-nested-password",
    "synthetic-token",
    "synthetic-value",
    `ghp_${"A".repeat(36)}`,
    `ghp_${"B".repeat(36)}`,
  ]) {
    const result = run(checkedTestCommand(trace, ["/bin/sh", "-c", 'echo "$1"; echo "$1" >&2', "trace", marker]));
    assert.equal(result.status, 1);
    assert.ok(!(result.stdout + result.stderr).includes(marker));
    writeFileSync(`${trace}.out`, "");
    writeFileSync(`${trace}.err`, "");
    const db = join(bundle, "database.sqlite3");
    writeFileSync(db, Buffer.from(`before\0${marker}\0after`));
    assert.equal(run(checkTestBundle(bundle)).status, 1);
    writeFileSync(db, "masked");
    assert.equal(run(checkTestBundle(bundle)).status, 0);
  }
});

test("idle automation in a configured guest needs no intervention and host settings are never changed", () => {
  const idle = "Automation Mode is disabled.\n";
  const protectedGuest = "This device REQUIRES user authentication to enable Automation Mode.";
  assert.doesNotThrow(() =>
    checkAutomation(`${idle}This device DOES NOT REQUIRE user authentication to enable Automation Mode.`),
  );
  assert.doesNotThrow(() => checkAutomation(`Automation Mode is ENABLED.\n${protectedGuest}`));
  assert.throws(() => checkAutomation(`${idle}${protectedGuest}`), /interactive authentication/);
});

// Checks changes to timers and test inputs independently of the local Xcode installation. Also checks for replaced or
// missing candidate artifacts.
function verifyInputBinding(root, original) {
  const derived = join(root, "derived");
  const products = join(derived, "Build/Products");
  const release = ["Release/Layerglass.app"];
  const tests = ["Test/Layerglass.app", "Test/LayerglassUITests-Runner.app", "Layerglass-Release.xctestrun"];
  for (const name of [
    ...release,
    ...tests,
    "Release/LayerglassCore/include",
    "Release/LayerglassCore/Generated",
    "Release/LayerglassCore/lib/liblayerglass_app.a",
  ])
    mkdirSync(join(products, name), { recursive: true });
  for (const name of [
    "crates/layerglass-core/clippy.toml",
    "crates/layerglass-app/clippy.toml",
    "crates/layerglass-app/tests",
    "apps/macos/Benchmarks",
    "apps/windows",
    "package.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "biome.json",
  ])
    mkdirSync(join(root, name), { recursive: true });
  const candidate = {
    ...original,
    identifier: "io.github.astrix74.layerglass",
    toolchain: "test",
    release: digest(products, release),
    tests: digest(products, tests),
    bridge: bridgeDigest(products),
  };
  writeFileSync(join(derived, "candidate.json"), JSON.stringify(candidate));
  const read = () => verificationInputs(root, derived, "test");
  const before = read();
  const adapter = join(root, "crates/sample");
  mkdirSync(join(adapter, "tests"), { recursive: true });
  const test = join(adapter, "tests/project.rs");
  writeFileSync(test, "test");
  assert.notEqual(read().verification, before.verification);
  unlinkSync(test);
  for (const file of ["rules.json", "lib.rs", "build.rs"]) {
    const input = join(adapter, file);
    writeFileSync(input, "change");
    assert.throws(read, /source/);
    unlinkSync(input);
  }
  const pin = join(root, "inputs.json");
  writeFileSync(pin, JSON.stringify(before));
  const snapshot = digest(root, ["derived"]);
  verifyBaseline(root, derived, pin, "test");
  assert.throws(() => verifyBaseline(root, derived, pin, "new Xcode"), /toolchain/);
  assert.equal(digest(root, ["derived"]), snapshot);
  writeFileSync(join(root, "apps/macos/Benchmarks/Frames.swift"), "meter");
  assert.throws(() => verifyBaseline(root, derived, pin, "test"), /verification/);
  const meter = read();
  assert.notEqual(meter.verification, before.verification);
  writeFileSync(join(root, "apps/windows/main.rs"), "preview");
  assert.notEqual(read().verification, meter.verification);
  for (const [key, path] of [
    ["release", release[0]],
    ["tests", tests[2]],
    ["bridge", "Release/LayerglassCore/include"],
  ]) {
    const file = join(products, path, "extra");
    writeFileSync(file, "changed");
    assert.throws(read, new RegExp(key));
    rmSync(file);
  }
  rmSync(join(products, tests[1]), { recursive: true });
  assert.throws(read, { code: "ENOENT" });
}

test("production, Swift test inputs and Rust fixture changes invalidate only the affected products", (t) => {
  const root = mkdtempSync(join(tmpdir(), "layerglass-input-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  // Create minimal input directories one by one so a missing directory still counts as an error.
  for (const path of [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "crates/layerglass-core/Cargo.toml",
    "crates/layerglass-core/src",
    "crates/layerglass-core/tests",
    "crates/layerglass-core/catalog",
    "crates/layerglass-app/Cargo.toml",
    "crates/layerglass-app/src",
    "crates/uniffi-bindgen",
    "scripts/core-swift.sh",
    "scripts/sparkle.sh",
    "scripts/mac-candidate.mjs",
    "apps/macos/Layerglass.xcodeproj",
    "apps/macos/Layerglass",
    "apps/macos/Layerglass-Info.plist",
    "apps/macos/Layerglass.entitlements",
    "apps/macos/Updater",
    "apps/macos/Updater-Info.plist",
    "apps/macos/Updater.entitlements",
    "apps/macos/LayerglassTests",
    "apps/macos/LayerglassUITests",
    "apps/macos/LayerglassUITests.entitlements",
  ])
    mkdirSync(join(root, path), { recursive: true });
  const original = candidateInputs(root);
  verifyInputBinding(root, original);
  const project = join(root, "apps/macos/Layerglass.xcodeproj");
  const empty = join(project, "project.xcworkspace/xcshareddata/swiftpm/configuration");
  const packageBefore = digest(root, ["apps/macos/Layerglass.xcodeproj"]);
  mkdirSync(empty, { recursive: true });
  chmodSync(empty, 0o700);
  assert.deepEqual(candidateInputs(root), original);
  assert.notEqual(digest(root, ["apps/macos/Layerglass.xcodeproj"]), packageBefore);
  const shared = join(project, "Layerglass.xcscheme");
  writeFileSync(shared, "scheme", { mode: 0o644 });
  const withScheme = candidateInputs(root);
  assert.notEqual(withScheme.source, original.source);
  chmodSync(shared, 0o755);
  assert.notEqual(candidateInputs(root).source, withScheme.source);
  writeFileSync(shared, "updated");
  chmodSync(shared, 0o644);
  assert.notEqual(candidateInputs(root).source, withScheme.source);
  unlinkSync(shared);
  const link = join(project, "active");
  symlinkSync("one", link);
  const firstTarget = candidateInputs(root);
  unlinkSync(link);
  symlinkSync("two", link);
  assert.notEqual(candidateInputs(root).source, firstTarget.source);
  unlinkSync(link);
  writeFileSync(join(root, "crates/layerglass-core/tests/skill.rs"), "test");
  assert.deepEqual(candidateInputs(root), original);
  writeFileSync(join(root, "apps/macos/LayerglassUITests/Skill.swift"), "test");
  const changed = candidateInputs(root);
  assert.equal(changed.source, original.source);
  assert.notEqual(changed.testSource, original.testSource);
  writeFileSync(join(root, "crates/layerglass-core/src/skill.rs"), "code");
  const config = candidateInputs(root);
  assert.notEqual(config.source, original.source);
  writeFileSync(join(root, "crates/layerglass-app/src/lib.rs"), "bridge");
  assert.notEqual(candidateInputs(root).source, config.source);
});

/** A catalog entry with this Chinese, in the state Xcode gives it. */
function entry(value, state = "translated") {
  return { localizations: { "zh-Hans": { stringUnit: { state, value } } } };
}

test("every string the app shows needs its Chinese, and the catalog keeps only strings still shown", () => {
  const catalog = {
    strings: {
      Overview: entry("概览"),
      Tools: { localizations: {} },
      Gone: entry("没了"),
    },
  };
  const shown = new Set(["Overview", "Tools", "Projects"]);
  assert.deepEqual(stringProblems(shown, catalog), { untranslated: ["Projects", "Tools"], unused: ["Gone"] });
});

test("Chinese that Xcode marked for another look doesn't count as translated", () => {
  const catalog = {
    strings: { Overview: entry("概览"), Tools: entry("工具", "needs_review"), Projects: entry("项目", "new") },
  };
  const shown = new Set(["Overview", "Tools", "Projects"]);
  assert.deepEqual(stringProblems(shown, catalog), { untranslated: ["Projects", "Tools"], unused: [] });
});

test("strings left in the build folder by a Swift file that is gone are not counted", () => {
  const inBuildFolder = ["PanelView.stringsdata", "OldView.stringsdata", "PanelView.o", "PanelView.swiftdeps"];
  assert.deepEqual(currentStringsData(inBuildFolder, new Set(["PanelView", "TopFade"])), ["PanelView.stringsdata"]);
});

test("strings are read from the architecture folder the last build wrote", () => {
  const folders = [
    { name: "x86_64", modified: 1_000 },
    { name: "arm64", modified: 2_000 },
  ];
  assert.equal(lastBuilt(folders), "arm64");
  assert.equal(lastBuilt(folders.toReversed()), "arm64");
  assert.equal(lastBuilt([]), undefined);
});

/**
 * Runs the actual check entry point with a fake xcodebuild and minimal build artifacts. All files live in a temporary
 * repository.
 */
function runMac(
  t,
  {
    buildStatus = 0,
    testStatus = 0,
    artifacts = "valid",
    translated = true,
    tests = ["--local"],
    vmStatus = 0,
    baseline,
    count = 2,
    layerStatus = 0,
    meterStatus = 0,
    workspaceStatus = 0,
    extraFolders = [],
    release,
  } = {},
) {
  const root = mkdtempSync(join(tmpdir(), "layerglass-mac-check-test-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const put = (path, text, options) => {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, text, options);
  };
  const folders = [
    "Workspace",
    "Shell",
    "Core",
    "FileText",
    "Preferences",
    "Scope",
    "Config",
    "Improve",
    "App",
    ...extraFolders,
  ];
  for (const name of folders) put(join(root, "apps/macos/Layerglass", name, "Page.swift"), "");
  mkdirSync(join(root, "apps/macos/Build/DerivedData.noindex/Build/Products/Test/LayerglassCore/Generated"), {
    recursive: true,
  });
  const script = join(root, "scripts/check-mac.mjs");
  mkdirSync(dirname(script));
  copyFileSync(new URL("../check-mac.mjs", import.meta.url), script);
  copyFileSync(new URL("../mac-meters.mjs", import.meta.url), join(root, "scripts/mac-meters.mjs"));
  put(
    join(root, "scripts/mac-candidate.mjs"),
    `import {execFileSync} from "node:child_process";
    import {appendFileSync} from "node:fs";
    export function bindApp(derived, app) { appendFileSync("xcode-actions.txt", "bind " + app + "\\n"); return "Layerglass-Provided.xctestrun"; }
    export function verifyBaseline() { throw new Error("unexpected baseline"); }
    export function buildCandidate(root,derived,args,{reuseOnly}) {
      if (!reuseOnly) execFileSync("xcodebuild",[...args,"build-for-testing"],{cwd:root});
      return { plan:"Layerglass-Release.xctestrun", release:"release", tests:"tests" };
    }`,
  );
  put(
    join(root, "scripts/test-mac-vm.mjs"),
    `import { appendFileSync } from "node:fs";
appendFileSync("xcode-actions.txt", "tart " + process.argv.slice(2).join(" ") + "\\n");
process.exitCode = Number(process.env.LAYERGLASS_VM_STATUS);`,
  );
  const bin = join(root, "bin");
  put(
    join(bin, "xcodebuild"),
    `#!/bin/sh
printf '%s\\n' "$*" >> xcode-actions.txt
case "$*" in
  *build-for-testing) exit "$LAYERGLASS_BUILD_STATUS" ;;
  *test-without-building) exit "$LAYERGLASS_TEST_STATUS" ;;
  *) exit 99 ;;
esac
`,
    { mode: 0o755 },
  );
  put(
    join(bin, "xcrun"),
    `#!/bin/sh
if [ "$1" = swiftc ]; then
  case "$*" in
    *Benchmarks/*) printf '%s\\n' "$*" >> meters.txt; exit ${meterStatus} ;;
    *ISOLATED_WORKSPACE*)
      printf '%s\\n' "$*" >> workspace.txt
      case "$*" in *Shell/*) exit 0 ;; *) exit ${workspaceStatus} ;; esac ;;
    *LayerglassCore/include*) printf '%s\\n' "$*" >> layers.txt; exit ${layerStatus} ;;
  esac
  exit 0
fi
if [ "$4" = tests ]; then
  if [ "${count}" = 1 ]; then
    echo '{"testNodes":[{"nodeType":"Unit test bundle","name":"LayerglassTests","children":[{"nodeType":"Test Case","nodeIdentifier":"SearchTests/testResults()","result":"Passed"}]}]}'
    exit 0
  fi
  echo '{"testNodes":[{"nodeType":"Unit test bundle","name":"LayerglassTests","children":[{"nodeType":"Test Case","nodeIdentifier":"SearchTests/testResults()","result":"Passed"}]},{"nodeType":"UI test bundle","name":"LayerglassUITests","children":[{"nodeType":"Test Case","nodeIdentifier":"ProjectPageTests/testPage()","result":"Passed"}]}]}'
  exit 0
fi
echo '{"result":"Passed","totalTestCount":${count},"passedTests":${count},"failedTests":0,"skippedTests":0}'
`,
    { mode: 0o755 },
  );
  put(
    join(root, "apps/macos/LayerglassTests/SearchTests.swift"),
    "struct SearchTests {\n@Test func testResults() {}\n}\n",
  );
  put(
    join(root, "apps/macos/LayerglassUITests/ProjectPageTests.swift"),
    "final class ProjectPageTests: XCTestCase {\nfunc testPage() {}\n}\n",
  );
  const app = join(root, "apps/macos/Layerglass");
  put(join(app, "Screen.swift"), 'Text("Overview")\n');
  put(
    join(app, "Resources/Localizable.xcstrings"),
    JSON.stringify({
      strings: artifacts === "empty" ? {} : { Overview: entry(translated ? "概览" : "") },
    }),
  );
  const objects = join(
    root,
    "apps/macos/Build/DerivedData.noindex/Build/Intermediates.noindex/Layerglass.build/Test/Layerglass.build/Objects-normal/arm64",
  );
  if (artifacts !== "missing") mkdirSync(objects, { recursive: true });
  if (artifacts === "valid" || artifacts === "empty") {
    put(
      join(objects, "Screen.stringsdata"),
      JSON.stringify({ tables: { Localizable: artifacts === "empty" ? [] : [{ key: "Overview" }] } }),
    );
  }
  // The fixture runs in a separate temporary repository and doesn't inherit the caller's candidate.
  const env = { ...process.env };
  delete env.LAYERGLASS_CANDIDATE_FILE;
  delete env.LAYERGLASS_RELEASE_APP;
  if (release !== undefined) env.LAYERGLASS_RELEASE_APP = release;
  if (baseline !== undefined) env.LAYERGLASS_CANDIDATE_FILE = baseline;
  const result = spawnSync(process.execPath, [script, ...tests], {
    cwd: root,
    encoding: "utf8",
    env: {
      ...env,
      PATH: `${bin}:${process.env.PATH}`,
      LAYERGLASS_VM_STATUS: String(vmStatus),
      LAYERGLASS_BUILD_STATUS: String(buildStatus),
      LAYERGLASS_TEST_STATUS: String(testStatus),
    },
  });
  const written = (name) => {
    const path = join(root, name);
    return existsSync(path) ? readFileSync(path, "utf8") : "";
  };
  return {
    ...result,
    actions: written("xcode-actions.txt"),
    layers: written("layers.txt"),
    workspace: written("workspace.txt"),
    meters: written("meters.txt"),
  };
}

test("skips Xcode builds for standalone and read-only checks and rejects an empty baseline path", (t) => {
  const standalone = runMac(t, { tests: ["--workspace"] });
  assert.equal(standalone.status, 0);
  assert.match(standalone.stdout, /PASS Standalone shell/);
  assert.equal(standalone.actions, "");
  const verify = runMac(t, { tests: ["--verify"] });
  assert.equal(verify.status, 0);
  assert.match(verify.stdout, /PASS Interface text/);
  assert.equal(verify.actions, "");
  for (const baseline of ["", "  ", "mismatched.json"]) {
    const locked = runMac(t, { tests: [], baseline });
    assert.equal(locked.status, 1);
    assert.match(locked.stderr, /baseline path can't be empty|unexpected baseline/);
    assert.equal(locked.actions, "");
  }
});

test("a failed UI test still reports the successful string check", (t) => {
  const result = runMac(t, { testStatus: 65 });
  assert.equal(result.status, 1);
  assert.match(result.stdout, /PASS Build/);
  assert.match(result.stdout, /PASS Interface text/);
  assert.match(result.stderr, /FAIL Tests/);
  assert.match(result.actions, /-configuration Test .+ build-for-testing/);
  assert.match(result.actions, /-xctestrun Layerglass-Release\.xctestrun .+ test-without-building/);
});

test("missing and empty extraction artifacts fail the string check and still run tests", (t) => {
  for (const artifacts of ["missing", "no-files", "empty"]) {
    const result = runMac(t, { artifacts });
    assert.equal(result.status, 1, artifacts);
    assert.match(result.stderr, /FAIL Interface text/);
    assert.match(result.stderr, /no strings directory|no \.stringsdata files|No Localizable strings/);
    assert.match(result.stdout, /PASS Tests/);
  }
});

test("compiles Workspace alone and then with Shell and the sample module without the Rust interface", (t) => {
  const { workspace, status } = runMac(t, { tests: ["--workspace"] });
  assert.equal(status, 0);
  const commands = workspace.trim().split("\n");
  assert.equal(commands.length, 2);
  for (const command of commands) {
    assert.match(command, /\/Workspace\/Page\.swift/);
    assert.doesNotMatch(command, /LayerglassCore/);
  }
  assert.equal(commands[0].split(" ").filter((arg) => arg.endsWith(".swift")).length, 1);
  assert.match(commands[1], /\/Shell\/Page\.swift/);
  assert.match(commands[1], /IndependentModule\.swift/);
  const result = runMac(t, { tests: ["--build"], workspaceStatus: 1 });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /FAIL Build/);
  assert.equal(result.actions, "");
});

test("a layer that uses a higher one fails, and so does a folder without a layer", (t) => {
  const upward = runMac(t, { tests: ["--build"], layerStatus: 1 });
  assert.equal(upward.status, 1);
  assert.match(upward.stdout, /PASS Build/);
  assert.match(upward.stderr, /FAIL Module dependencies/);
  const unplaced = runMac(t, { tests: ["--build"], extraFolders: ["Reports"] });
  assert.equal(unplaced.status, 1);
  assert.match(unplaced.stderr, /FAIL Module dependencies: .*Reports/);
});

test("each module is compiled with the shared folders and without the other modules", (t) => {
  const { layers } = runMac(t, { tests: ["--build"] });
  const compiled = layers.trim().split("\n");
  for (const [module, other] of [
    ["Config", "Improve"],
    ["Improve", "Config"],
  ]) {
    const own = compiled.filter((files) => files.includes(`/${module}/Page.swift`));
    assert.equal(own.length, 1, module);
    assert.match(own[0], /\/Scope\/Page\.swift/);
    assert.ok(!own[0].includes(`/${other}/Page.swift`), module);
  }
});

test("type-checks each measurement and rehearsal program with its own Swift build version", (t) => {
  const result = runMac(t, { tests: ["--build"] });
  assert.equal(result.status, 0, result.stderr);
  const commands = result.meters.trim().split("\n");
  assert.equal(commands.length, 4);
  for (const [name, meter] of Object.entries(meters)) {
    const command = commands.find((line) => meter.sources.every((file) => line.includes(file)));
    assert.ok(command, name);
    const versions = [...command.matchAll(/-swift-version (\d+)/g)].map((match) => match[1]);
    assert.deepEqual(versions, [name === "Publication" ? "6" : "5"], name);
    assert.ok(command.includes(meter.options.join(" ")), name);
  }
});

test("a measurement program that no longer compiles with the app fails", (t) => {
  const result = runMac(t, { tests: ["--build"], meterStatus: 1 });
  assert.equal(result.status, 1);
  assert.match(result.stdout, /PASS Module dependencies/);
  assert.match(result.stderr, /FAIL Measurement programs/);
});

test("a string failure still runs the tests", (t) => {
  const result = runMac(t, { translated: false });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /No zh-Hans for: Overview/);
  assert.match(result.stdout, /PASS Tests/);
});

test("a failed build marks strings and tests as not run", (t) => {
  const result = runMac(t, { buildStatus: 65 });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /FAIL Build/);
  assert.match(result.stderr, /NOT_RUN Interface text/);
  assert.match(result.stderr, /NOT_RUN Tests/);
  assert.doesNotMatch(result.actions, /test-without-building/);
});

test("successful build, strings and tests return success", (t) => {
  const result = runMac(t);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /PASS Build/);
  assert.match(result.stdout, /PASS Interface text/);
  assert.match(result.stdout, /PASS Tests/);
});

test("a focused Mac run keeps the string check and filters only the test action", (t) => {
  const tests = ["LayerglassTests", "LayerglassUITests/ProjectPageTests"];
  const result = runMac(t, { tests: ["--local", ...tests] });
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /PASS Interface text/);
  assert.match(result.stdout, /PASS Selected tests/);
  const actions = result.actions.trim().split("\n");
  assert.equal(actions.length, 2);
  assert.doesNotMatch(actions[0], /-only-testing/);
  for (const name of tests) assert.ok(actions[1].includes(`-only-testing:${name} `));
});

test("accepts an externally built app only between the local build and UI tests", (t) => {
  const folder = mkdtempSync(join(tmpdir(), "layerglass-provided-"));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const release = join(folder, "Layerglass.app");
  mkdirSync(release);
  const result = runMac(t, { release });
  assert.equal(result.status, 0, result.stderr);
  const [build, bind, run] = result.actions.trimEnd().split("\n");
  assert.match(build, /build-for-testing$/);
  assert.equal(bind, `bind ${release}`);
  assert.match(run, /Layerglass-Provided\.xctestrun.*test-without-building$/);
  for (const wrong of [
    { tests: [] },
    { tests: ["--local", "LayerglassTests"] },
    { release: " " },
    { release: `${release}-missing` },
    { release: "apps/macos/Build/DerivedData.noindex/Build" },
    { release: "apps/macos/build/deriveddata.noindex/Build" },
    { baseline: "baseline.json" },
  ]) {
    const refused = runMac(t, { release, ...wrong });
    assert.notEqual(refused.status, 0);
    assert.equal(refused.actions, "");
  }
});

test("only Swift Testing methods require a trailing pair of parentheses in the Xcode filter", () => {
  const filters = [
    "LayerglassTests",
    "LayerglassTests/Unit",
    "LayerglassTests/Unit/first",
    "LayerglassUITests/Window/testFirst",
  ].map((name) => `-only-testing:${name}`);
  assert.deepEqual(xcodeSelection(filters), [filters[0], filters[1], `${filters[2]}()`, filters[3]]);
});

test("an xcresult method identifier selects that test and invalid input never starts Xcode", (t) => {
  const method = "LayerglassTests/SearchTests/testResults";
  const selected = runMac(t, { count: 1, tests: [`${method}()`] });
  assert.equal(selected.status, 0, selected.stderr);
  // IDs passed to the guest use the same format as report comparisons. Add parentheses only when invoking xcodebuild.
  assert.ok(selected.actions.endsWith(`-only-testing:${method}\n`));
  for (const bad of ["LayerglassTests/Example()", "-skip-testing:LayerglassTests", "LayerglassTests/A/B/C"]) {
    const result = runMac(t, { tests: [bad] });
    assert.notEqual(result.status, 0);
    assert.equal(result.actions, "");
  }
});

test("plain Mac checks run the full suite in Tart and a guest failure cannot use the host desktop", (t) => {
  for (const vmStatus of [0, 1]) {
    const result = runMac(t, { tests: [], vmStatus });
    assert.equal(result.status, vmStatus);
    assert.match(result.actions, /build-for-testing\ntart .*DerivedData\.noindex\n$/);
    assert.doesNotMatch(result.actions, /test-without-building/);
  }
});

test("build-only checks verify translations without starting any test runner", (t) => {
  for (const translated of [true, false]) {
    const result = runMac(t, { tests: ["--build"], translated });
    assert.equal(result.status, translated ? 0 : 1);
    assert.match(result.stdout, /NOT_RUN Tests/);
    assert.doesNotMatch(result.actions, /test-without-building|^tart /m);
  }
  for (const tests of [["--build", "LayerglassTests"], ["--other"], ["--local", "--vm"]]) {
    assert.equal(runMac(t, { tests }).actions, "");
  }
});

test("a successful local Xcode command that executed no tests fails the gate", (t) => {
  const result = runMac(t, { count: 0 });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Some tests did not pass/);
});

test("a passing unit suite cannot hide a missing window case or a misspelled method", (t) => {
  const result = runMac(t, { tests: ["--local", "LayerglassTests", "LayerglassUITests/ProjectPageTests/testMissing"] });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /No passing result for LayerglassUITests\/ProjectPageTests\/testMissing/);
});

test("Xcode needs a complete, nonempty set of passes", () => {
  const passed = { result: "Passed", totalTestCount: 2, passedTests: 2, skippedTests: 0, failedTests: 0 };
  verifySummary(passed);
  for (const delta of [
    { result: "Failed" },
    { skippedTests: 1 },
    { failedTests: 1 },
    { passedTests: 1 },
    { totalTestCount: 0, passedTests: 0 },
  ]) {
    assert.throws(() => verifySummary({ ...passed, ...delta }));
  }
});

test("checks the full Release library, generated interface and headers for timing each stage", (t) => {
  const root = mkdtempSync(join(tmpdir(), "layerglass-bridge-build-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const files = ["lib/liblayerglass_app.a", "Generated/core.swift", "include/module.modulemap"].map((file) =>
    join(root, "Release/LayerglassCore", file),
  );
  for (const file of files) {
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, "original");
  }
  for (const file of files) {
    const before = bridgeDigest(root);
    writeFileSync(file, "different");
    assert.notEqual(before, bridgeDigest(root));
  }
});

test("a failed guest only returns a verified archive and removes only the temporary VM", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "layerglass-tart-test-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const stub = (name, body) => writeFileSync(join(dir, name), `#!/bin/sh\n${body}\n`, { mode: 0o755 });
  stub("xcrun", "echo 27.0");
  stub("plutil", "echo LayerglassUITests");
  // Avoid blocks of zeros. Compressing the entire input would shrink them to a single tiny chunk.
  const input = randomBytes(5 * 1024 * 1024);
  writeFileSync(join(dir, "input"), input);
  stub("tar", "cat input");
  stub(
    "tart",
    `echo "$*" >> actions
case "$1" in
  clone) exit "$CLONE_STATUS" ;;
  run) echo $$ > runner; exec sleep 15 ;;
  stop) kill "$(cat runner)" ;;
  delete) if kill -0 "$(cat runner)" 2>/dev/null; then echo "runner still present" >&2; exit 73; fi ;;
  exec)
    case "$3" in
      mktemp) echo /private/tmp/layerglass-check.abcdefgh ;;
      xcodebuild) [ "$4" = -version ] || [ "$4 $5" = "-license check" ] || exit 65 ;;
      xcrun) exit 66 ;;
      shasum) shasum -a 256 received ;;
      /bin/sh) if [ "$6" = test-output ]; then
          if [ "$8" = xcodebuild ]; then exit 65; fi
          if [ "$8" = xcrun ]; then
            if [ -f exposed ] && [ "\${12}" = summary ]; then echo '{"result":"Failed"}'; exit 0; fi
            if [ -f decoded ]; then
              if [ "\${12}" = summary ]; then echo '{"result":"Failed"}'; else cat decoded; fi
              exit 0
            fi
            exit 66
          fi
        fi
        if [ "$6" = check-report ] && [ -f exposed ]; then
          case "$7" in *"$(cat exposed)") exit 1 ;; esac
        fi
        if [ "$6" = report ]; then
          if [ -f truncated ]; then echo incomplete; else echo test-report | gzip -c; fi
        fi ;;
      *) if [ "$2" = -i ]; then tee -a received | wc -c >> chunks; fi ;;
    esac ;;
esac`,
  );
  const products = join(dir, "Build/Products");
  const testFiles = ["Test/Layerglass.app", "Test/LayerglassUITests-Runner.app", "Layerglass-Release.xctestrun"];
  const release = "Release/Layerglass.app";
  for (const file of [release, ...testFiles]) {
    mkdirSync(dirname(join(products, file)), { recursive: true });
    writeFileSync(join(products, file), "app");
  }
  const fingerprints = {
    LAYERGLASS_RELEASE_DIGEST: digest(products, [release]),
    LAYERGLASS_TEST_DIGEST: digest(products, testFiles),
  };
  const run = (status) =>
    spawnSync(
      process.execPath,
      [fileURLToPath(new URL("../test-mac-vm.mjs", import.meta.url)), dir, "-only-testing:LayerglassTests"],
      {
        cwd: dir,
        env: { ...process.env, PATH: `${dir}:/usr/bin:/bin`, ...fingerprints, CLONE_STATUS: String(status) },
        encoding: "utf8",
        timeout: 12000,
      },
    );
  const actions = () => readFileSync(join(dir, "actions"), "utf8");
  assert.equal(run(1).status, 1);
  assert.doesNotMatch(actions(), /delete|run --/);
  const archive = join(dir, "LayerglassResults.noindex");
  const full = join(archive, "full.xcresult.tar.gz");
  writeFileSync(full, "previous");
  writeFileSync(join(products, testFiles[0]), "changed");
  assert.match(run(0).stderr, /test artifacts in the virtual machine changed/);
  assert.ok(!existsSync(join(dir, "received")));
  writeFileSync(join(products, testFiles[0]), "app");
  writeFileSync(join(dir, "actions"), "");
  const result = run(0);
  assert.equal(result.status, 1, result.stderr);
  assert.doesNotMatch(result.stderr, /runner still present|triggerUncaughtException/);
  assert.match(result.stderr, /xcodebuild failed in the virtual machine with exit code 65/);
  assert.match(result.stderr, /xcrun failed in the virtual machine with exit code 66/);
  const log = actions();
  const vm = log.match(/clone codex-tart (layerglass-test-[a-f0-9-]+)\nrun /)?.[1];
  assert.ok(vm, log);
  assert.doesNotMatch(log, /^(?:run|stop|delete|exec) .*\bcodex-tart\b/m);
  assert.deepEqual(
    result.stdout.split("\n").filter((line) => line.includes("test clone")),
    [`Tart created test clone ${vm}`, `Tart deleted test clone ${vm}`],
  );
  assert.match(log, /--no-graphics --no-clipboard --no-audio --no-usb-accessories --net-host/);
  assert.match(log, /-checkFirstLaunchStatus/);
  assert.match(log, /automationmodetool/);
  assert.doesNotMatch(log, /-license accept|DevToolsSecurity -enable|automationmodetool -enable|--dir=/);
  const received = readFileSync(join(dir, "received"));
  assert.deepEqual(gunzipSync(received), input);
  assert.deepEqual(readFileSync(join(dir, "chunks"), "utf8").trim().split(/\s+/).map(Number), [
    2097152,
    2097152,
    received.length - 4194304,
  ]);
  assert.match(log, /gzip -t .*inputs\.tar\.gz/);
  assert.match(log, /-only-testing:LayerglassTests test-without-building/);
  assert.match(log, /xcresulttool get test-results tests/);
  assert.ok(log.endsWith(`stop ${vm} --timeout 20\ndelete ${vm}\n`));
  const failed = join(archive, "failure.xcresult.tar.gz");
  assert.match(result.stderr, /Transfer stopped/);
  assert.doesNotMatch(log, /out\.tar/);
  assert.ok(!existsSync(failed));
  writeFileSync(join(dir, "received"), "");
  for (const invalid of ["", "{", "null", "{}"]) {
    writeFileSync(join(dir, "received"), "");
    writeFileSync(join(dir, "decoded"), invalid);
    const start = actions().length;
    assert.match(run(0).stderr, /Transfer stopped/);
    assert.doesNotMatch(actions().slice(start), /out\.tar/);
    assert.ok(!existsSync(failed));
  }
  writeFileSync(join(dir, "received"), "");
  writeFileSync(join(dir, "decoded"), '{"testNodes":[]}');
  const decoded = run(0);
  assert.equal(decoded.status, 1);
  assert.match(decoded.stderr, /xcodebuild failed in the virtual machine with exit code 65/);
  assert.equal(gunzipSync(readFileSync(failed)).toString(), "test-report\n");
  writeFileSync(join(dir, "received"), "");
  writeFileSync(join(dir, "truncated"), "");
  const interrupted = run(0);
  assert.equal(interrupted.status, 1, interrupted.stderr);
  assert.match(interrupted.stderr, /gzip -t/);
  for (const marker of [".xcresult", "traces"]) {
    writeFileSync(join(dir, "received"), "");
    writeFileSync(join(dir, "exposed"), marker);
    const start = actions().length;
    const refused = run(0);
    assert.equal(refused.status, 1);
    assert.match(refused.stderr, /Transfer stopped/);
    const log = actions().slice(start);
    assert.equal(log.includes("xcresulttool get test-results summary"), marker === "traces");
    assert.equal(log.includes("xcresulttool get test-results tests"), marker === "traces");
    assert.doesNotMatch(log, /out\.tar/);
  }
  assert.equal(readFileSync(full, "utf8"), "previous");
  assert.deepEqual(readdirSync(archive).sort(), ["failure.xcresult.tar.gz", "full.xcresult.tar.gz"]);
  assert.equal(gunzipSync(readFileSync(failed)).toString(), "test-report\n");
});

test("a passing subset of a requested suite cannot masquerade as the whole suite", (t) => {
  const app = mkdtempSync(join(tmpdir(), "layerglass-case-list-"));
  t.after(() => rmSync(app, { recursive: true, force: true }));
  const suite = "LayerglassTests/QueryTests";
  mkdirSync(join(app, "LayerglassTests"));
  writeFileSync(join(app, `${suite}.swift`), "struct QueryTests {\n@Test func first() {}\n@Test func second() {}\n}\n");
  const tree = {
    testNodes: [
      {
        nodeType: "Unit test bundle",
        name: "LayerglassTests",
        children: [{ nodeType: "Test Case", result: "Passed", nodeIdentifier: "QueryTests/first()" }],
      },
    ],
  };
  const check = (id) => verifySelection(tree, [id], expectedCases([id], app));
  assert.throws(() => check(suite), /second/);
  const method = `${suite}/first`;
  check(method);
  assert.throws(() => verifySelection(tree, [method], [method], 2), /test count/);
  const cases = tree.testNodes[0].children;
  cases.push({ ...cases[0] });
  assert.throws(() => check(method), /test count/);
});

test("a second suite and an extension in the same Swift file use the declared test names", (t) => {
  const app = mkdtempSync(join(tmpdir(), "layerglass-suites-"));
  t.after(() => rmSync(app, { recursive: true, force: true }));
  const folder = join(app, "LayerglassTests");
  mkdirSync(folder);
  writeFileSync(
    join(folder, "ValueRowsTests.swift"),
    `struct ValueRowsTests {
    @Test func rows() {}
}
@MainActor
struct ValueExpansionMemoryTests {
    @Test func forget() {}
}
extension ValueRowsTests {
    @MainActor @Test func expanded() {}
}
`,
  );
  assert.deepEqual(expectedCases(["-only-testing:LayerglassTests"], app), [
    "LayerglassTests/ValueRowsTests/rows",
    "LayerglassTests/ValueExpansionMemoryTests/forget",
    "LayerglassTests/ValueRowsTests/expanded",
  ]);
  assert.deepEqual(expectedCases(["-only-testing:LayerglassTests/ValueExpansionMemoryTests"], app), [
    "LayerglassTests/ValueExpansionMemoryTests/forget",
  ]);
});
