// Maintains an incremental Release build and a separate Swift unit test host in the same DerivedData directory. The
// test plan for real windows changes only the UI target, preserving the identities of the Test configuration's unit
// test host, test bundles, and runner.
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  lstatSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { join, relative } from "node:path";
import { isDeepStrictEqual } from "node:util";

const capture = { encoding: "utf8" };
const identifier = "io.github.astrix74.layerglass";
/** System protections declared by the release build. */
const entitlements = new URL("../apps/macos/Layerglass.entitlements", import.meta.url);
/** The updater bundled with the app and the entitlements it declares. */
const updater = "Contents/Helpers/Layerglass Updater.app";
const updaterEntitlements = new URL("../apps/macos/Updater.entitlements", import.meta.url);

/**
 * Computes a digest of inputs and app files by relative path, contents, and permissions. Skips .DS_Store and
 * xcuserdata.
 */
export function digest(root, paths, { sources = false } = {}) {
  const hash = createHash("sha256");
  function add(path) {
    const stat = lstatSync(path);
    // Git tracks only leaf files, executable bits, and links. Empty directories and the umask mustn't invalidate
    // identical sources. Digests for built apps, interfaces, and test bundles must still cover directories and full
    // permissions.
    if (!sources || !stat.isDirectory()) {
      hash.update(JSON.stringify([relative(root, path), sources ? stat.mode & 0o170100 : stat.mode]));
    }
    if (stat.isSymbolicLink()) hash.update(readlinkSync(path));
    else if (stat.isDirectory()) {
      for (const name of readdirSync(path).sort()) {
        if (![".DS_Store", "xcuserdata"].includes(name)) add(join(path, name));
      }
    } else if (stat.isFile()) {
      hash.update(createHash("sha256").update(readFileSync(path)).digest());
    }
  }
  for (const path of paths) add(join(root, path));
  return hash.digest("hex");
}

/**
 * Directs UI tests to the app in `folder`. Changes paths only for verified Xcode UI targets and fails if the test plan
 * has an unexpected structure.
 */
function bindPlan(products, plan, folder) {
  const sdk = execFileSync("xcrun", ["--sdk", "macosx", "--show-sdk-version"], capture).trim();
  const original = join(
    products,
    `Layerglass_Layerglass_macosx${sdk}-${process.arch === "arm64" ? "arm64" : "x86_64"}.xctestrun`,
  );
  copyFileSync(original, plan);
  const target = "TestConfigurations.0.TestTargets.1.";
  const read = (key) => execFileSync("plutil", ["-extract", target + key, "raw", plan], capture).trim();
  if (read("BlueprintName") !== "LayerglassUITests" || read("UITargetAppPath") !== "__TESTROOT__/Test/Layerglass.app") {
    throw new Error("The Xcode test plan specifies an unexpected UI test target.");
  }
  const app = `__TESTROOT__/${folder}/Layerglass.app`;
  for (const [key, value] of [
    ["UITargetAppPath", app],
    ["DependentProductPaths.0", app],
    // Discard automatic system screen recordings even on test failure. Manual screenshots follow the separate policy
    // for user attachments.
    ["SystemAttachmentLifetime", "keepNever"],
    ["BundleIdentifiersForCrashReportEmphasis.0", identifier],
  ]) {
    execFileSync("plutil", ["-replace", target + key, "-string", value, plan]);
    if (read(key) !== value) throw new Error(`The test plan has an unexpected value for ${key}.`);
  }
}

/**
 * Adding a workspace module also requires a rebuild. Tests, benchmarks, and check rules invalidate only the acceptance
 * record.
 */
function crateInputs(root, checks) {
  return readdirSync(join(root, "crates"), { withFileTypes: true })
    .filter((entry) => entry.isDirectory() && !entry.name.startsWith("."))
    .map((entry) => join("crates", entry.name))
    .sort()
    .flatMap((dir) =>
      readdirSync(join(root, dir))
        .filter((name) => !["target", ".DS_Store"].includes(name))
        .filter((name) => ["tests", "benches", "clippy.toml"].includes(name) === checks)
        .sort()
        .map((name) => join(dir, name)),
    );
}

/**
 * Excludes test sources from the production executable's fingerprint. Includes the workspace lockfile, core
 * directories, and build scripts.
 */
export function candidateInputs(root) {
  const source = digest(
    root,
    [
      "Cargo.toml",
      "Cargo.lock",
      "rust-toolchain.toml",
      ...crateInputs(root, false),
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
    ],
    { sources: true },
  );
  const testSource = digest(
    root,
    ["apps/macos/LayerglassTests", "apps/macos/LayerglassUITests", "apps/macos/LayerglassUITests.entitlements"],
    { sources: true },
  );
  return { source, testSource };
}

/**
 * Per-stage diagnostics link the static library separately. The generated interface and headers must come from the same
 * build as the selected Release.
 */
export function bridgeDigest(products) {
  return digest(join(products, "Release/LayerglassCore"), ["lib/liblayerglass_app.a", "include", "Generated"]);
}

/**
 * Build reuse and independent verification must check the same app, test host, runner, and test plan that actually
 * targets the Release build.
 */
function artifacts(products) {
  return {
    tests: () =>
      digest(products, ["Test/Layerglass.app", "Test/LayerglassUITests-Runner.app", "Layerglass-Release.xctestrun"]),
    release: () => digest(products, ["Release/Layerglass.app"]),
    bridge: () => bridgeDigest(products),
  };
}

/**
 * Reads the toolchain in effect in the repository directory. An in-place Xcode upgrade can leave the installation path
 * unchanged.
 */
function currentToolchain(root) {
  const options = { ...capture, cwd: root };
  return [
    execFileSync("xcodebuild", ["-version"], options),
    execFileSync("xcode-select", ["-p"], options),
    execFileSync("rustc", ["-Vv"], options),
  ].join("");
}

/**
 * Records the inputs to this regression run before and after acceptance checks. Changing only a fixture or timer
 * changes the acceptance record without requiring the app to be relinked.
 */
export function verificationInputs(root, derived, toolchain = currentToolchain(root)) {
  const manifest = JSON.parse(readFileSync(join(derived, "candidate.json"), "utf8"));
  const products = artifacts(join(derived, "Build/Products"));
  const actual = { ...candidateInputs(root), identifier, toolchain };
  for (const [key, read] of Object.entries(products)) actual[key] = read();
  for (const [key, value] of Object.entries(actual)) {
    if (manifest[key] !== value)
      throw new Error(`The current input or output for ${key} differs from the build record.`);
  }
  if (!manifest.toolchain) throw new Error("The build record is missing the toolchain.");
  const verification = digest(
    root,
    [
      ...crateInputs(root, true),
      "apps/macos/Benchmarks",
      "apps/windows",
      "scripts",
      "biome.json",
      "package.json",
      "pnpm-lock.yaml",
      "pnpm-workspace.yaml",
    ],
    { sources: true },
  );
  return { ...actual, verification };
}

/**
 * Reads a separately saved baseline. Any input change during the regression run must stop the process before
 * rebuilding, copying, or starting the guest.
 */
export function verifyBaseline(root, derived, path, toolchain = currentToolchain(root)) {
  const expected = JSON.parse(readFileSync(path, "utf8"));
  const actual = verificationInputs(root, derived, toolchain);
  for (const key of Object.keys(actual)) {
    if (actual[key] !== expected[key]) throw new Error(`The acceptance baseline changed for ${key}.`);
  }
}

/** Missing artifacts trigger a rebuild. A read failure must never count as a cache hit. */
function matches(expected, read) {
  try {
    return expected === read();
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
    return false;
  }
}

/**
 * Checks section names in the actual executable using otool -l. The scheme's coverage preference alone can't establish
 * that both architectures are free of instrumentation.
 */
export function verifyReleaseSections(arch, commands) {
  if (!/^\s*sectname\s+__text\s*$/m.test(commands))
    throw new Error(`The ${arch} Release binary is missing its code section.`);
  if (/^\s*(?:segname|sectname)\s+__(?:LLVM_COV|llvm_(?:prf|cov)\w*)\s*$/m.test(commands)) {
    throw new Error(`The ${arch} Release binary contains coverage instrumentation. Check the compiler flags.`);
  }
}

/**
 * Verifies that the app uses Hardened Runtime and Enhanced Security, that each protection declared in
 * `Layerglass.entitlements` has the same value in the signature, and that debugging is disabled. The `details`
 * parameter holds the output of `codesign -dv`, `signed` holds the signed entitlements, and `declared` holds the
 * entitlements declared in the source.
 */
export function verifyHardening(details, signed, declared) {
  if (!/flags=0x[0-9a-f]+\([^)]*\bruntime\b/.test(details))
    throw new Error("The Release build lacks Hardened Runtime.");
  // All other protections depend on the main switch and version. Check both separately to catch declarations
  // accidentally removed from the source.
  const enhanced = "com.apple.security.hardened-process";
  if (signed[enhanced] !== true || !signed[`${enhanced}.enhanced-security-version-string`])
    throw new Error("The Release build lacks Enhanced Security.");
  for (const [name, value] of Object.entries(declared)) {
    if (signed[name] !== value)
      throw new Error(`The Release entitlement ${name} doesn't match Layerglass.entitlements.`);
  }
  // Only the updater needs to load Sparkle without a team ID. Disabling library validation in the main app would let
  // other programs inject code into it.
  if (signed["com.apple.security.cs.disable-library-validation"])
    throw new Error("The Release build disables library validation.");
  // This entitlement lets debuggers and other programs read and write process memory. It belongs only in debug builds.
  if (signed["com.apple.security.get-task-allow"])
    throw new Error("The Release build allows other programs to debug it.");
}

/** Checks that the updater uses Hardened Runtime and has exactly the entitlements listed in `Updater.entitlements`. */
export function verifyUpdater(details, signed, declared) {
  if (!/flags=0x[0-9a-f]+\([^)]*\bruntime\b/.test(details)) throw new Error("The updater lacks Hardened Runtime.");
  if (!isDeepStrictEqual(signed, declared))
    throw new Error("The updater's entitlements don't match Updater.entitlements.");
}

/** Reads a property list into an object. The `input` parameter contains the property list. */
function readPlist(input) {
  return JSON.parse(execFileSync("plutil", ["-convert", "json", "-o", "-", "-"], { input, encoding: "utf8" }));
}

/** Returns the architectures in the executable. Reports an error if either Apple silicon or Intel is missing. */
function verifyArchitectures(binary) {
  const architectures = execFileSync("lipo", ["-archs", binary], capture).trim().split(/\s+/);
  if (!architectures.includes("arm64") || !architectures.includes("x86_64")) {
    throw new Error("The Release build must include both arm64 and x86_64.");
  }
  return architectures;
}

/** The signature details and entitlements for the `arch` slice of `app`. */
function signature(app, arch) {
  // Without an explicit architecture, codesign shows only the host architecture's signature. It writes signature
  // details to standard error and entitlements to standard output. Standard output is empty if there are no
  // entitlements.
  const argv = ["-dv", "--architecture", arch, "--entitlements", "-", "--xml", app];
  const { status, stdout, stderr } = spawnSync("codesign", argv, capture);
  if (status !== 0) throw new Error(`Can't read the signature for the ${arch} slice of ${app}.`);
  return [stderr, stdout ? readPlist(stdout) : {}];
}

/**
 * Checks the signatures, identifiers, and system protections for each architecture of the app and updater. Returns the
 * included architectures. Local candidates and preview packages built in virtual machines must meet the same
 * requirements.
 */
export function verifySignature(app) {
  const helper = join(app, updater);
  // The `--deep` option also checks the updater and its bundled copy of Sparkle.
  for (const [path, name] of [
    [app, identifier],
    [helper, `${identifier}.updater`],
  ])
    execFileSync("codesign", ["--verify", "--deep", "--strict", "-R", `=identifier ${JSON.stringify(name)}`, path]);
  const architectures = verifyArchitectures(join(app, "Contents/MacOS/Layerglass"));
  verifyArchitectures(join(helper, "Contents/MacOS/Layerglass Updater"));
  const [declared, allowed] = [entitlements, updaterEntitlements].map((file) => readPlist(readFileSync(file)));
  for (const arch of architectures) {
    verifyHardening(...signature(app, arch), declared);
    verifyUpdater(...signature(helper, arch), allowed);
  }
  return architectures;
}

/**
 * Checks the sources, toolchain, signatures, and artifacts before repeating tests. A change to the test host doesn't
 * trigger a rebuild of a verified Release.
 */
export function buildCandidate(root, derived, args, { reuseOnly = false } = {}) {
  const products = join(derived, "Build/Products");
  const release = join(products, "Release/Layerglass.app");
  const plan = join(products, "Layerglass-Release.xctestrun");
  const manifest = join(derived, "candidate.json");
  const { source, testSource } = candidateInputs(root);
  const toolchain = currentToolchain(root);
  const { tests: outputs, release: fingerprint, bridge: bindings } = artifacts(products);
  const old = existsSync(manifest) ? JSON.parse(readFileSync(manifest, "utf8")) : null;
  const current = old?.identifier === identifier && old.source === source && old.toolchain === toolchain;
  const reuse = current && matches(old.release, fingerprint) && matches(old.bridge, bindings);
  const reuseTests = current && old.testSource === testSource && matches(old.tests, outputs);
  if (reuseOnly && (!reuse || !reuseTests)) {
    throw new Error(
      "This check can't rebuild the candidate. Run pnpm check:mac:build separately and record a new baseline.",
    );
  }
  const run = (argv) => execFileSync("xcodebuild", argv, { cwd: root, stdio: "inherit" });
  if (!reuse) {
    run([...args.map((v) => (v === "Test" ? "Release" : v)), "-destination", "generic/platform=macOS", "build"]);
  }
  if (!reuseTests) {
    run([...args, "-destination", "platform=macOS", "build-for-testing"]);
    bindPlan(products, plan, "Release");
  }
  const after = candidateInputs(root);
  if (source !== after.source || testSource !== after.testSource)
    throw new Error("The source changed during the build. Run the check again.");
  const binary = join(release, "Contents/MacOS/Layerglass");
  for (const arch of verifySignature(release)) {
    verifyReleaseSections(arch, execFileSync("xcrun", ["otool", "-arch", arch, "-l", binary], capture));
  }
  const releaseHash = fingerprint();
  if (reuse && old.release !== releaseHash) throw new Error("The Release build changed during verification.");
  const bridge = bindings();
  if (reuse && old.bridge !== bridge) throw new Error("The bridge artifacts changed during verification.");
  const tests = outputs();
  if (reuseTests && old.tests !== tests) throw new Error("The test artifacts changed during verification.");
  if (currentToolchain(root) !== toolchain) throw new Error("The toolchain changed during the build.");
  if (!reuse || !reuseTests)
    writeFileSync(
      manifest,
      `${JSON.stringify({ source, testSource, toolchain, release: releaseHash, bridge, tests, identifier }, null, 2)}\n`,
    );
  console.log(reuse ? "Reusing verified Release build" : "Created Release build", releaseHash);
  return { plan, release: releaseHash, tests };
}

/**
 * Checks an app built on another computer against the same signature and architecture requirements, places it in a
 * separate directory, and returns a test plan targeting it. The tests still use locally built programs. The local
 * Release and its test plan remain unchanged.
 */
export function bindApp(derived, app) {
  verifySignature(app);
  const products = join(derived, "Build/Products");
  const copy = join(products, "Provided/Layerglass.app");
  const plan = join(products, "Layerglass-Provided.xctestrun");
  rmSync(copy, { recursive: true, force: true });
  execFileSync("ditto", [app, copy]);
  bindPlan(products, plan, "Provided");
  const info = readPlist(readFileSync(join(copy, "Contents/Info.plist")));
  console.log(`Testing the app built with Xcode ${info.DTXcode} (${info.DTXcodeBuild}) and ${info.DTSDKName}.`);
  return plan;
}

// The acceptance script writes only the verification summary to standard output. Verification must never automatically
// rebuild or modify the candidate.
if (import.meta.main) {
  const root = join(import.meta.dirname, "..");
  console.log(JSON.stringify(verificationInputs(root, join(root, "apps/macos/Build/DerivedData.noindex")), null, 2));
}
