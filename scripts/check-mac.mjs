// Builds the macOS app and test programs, checks the directory layers, interface text, and measurement programs, and
// runs tests on a separate Tart desktop by default. UI tests launch the Release candidate in a temporary home folder
// the runner creates. Every string Swift displays must have a Chinese translation in Localizable.xcstrings, and the
// catalog must contain only strings still in use. During compilation, Xcode writes strings extracted from each Swift
// file to a matching .stringsdata file. This check reads those files. It requires a Mac with Xcode, so it runs
// separately as `pnpm check:mac` and is excluded from `pnpm check`.
//
//   node scripts/check-mac.mjs

import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, statSync } from "node:fs";
import { availableParallelism } from "node:os";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { bindApp, buildCandidate, verifyBaseline } from "./mac-candidate.mjs";
import { meters, probe } from "./mac-meters.mjs";

/** The repository root containing the Xcode project, app sources, and string catalog. */
const root = fileURLToPath(new URL("../", import.meta.url));
/**
 * Spotlight excludes the build directory for the test host and runner so they don't appear in search results alongside
 * the Release build used day to day.
 */
const derived = join(root, "apps/macos/Build/DerivedData.noindex");
/** Test builds use a dedicated host that receives a temporary configuration root at launch. */
const testConfiguration = "Test";
/** The root of the app's Swift sources included in the interface string check. */
const sources = join(root, "apps/macos/Layerglass");
/** The English and Chinese string catalog checked against each interface string extracted from the current build. */
const catalogPath = join(root, "apps/macos/Layerglass/Resources/Localizable.xcstrings");
/** The language required for every string in addition to the English in the source. */
const TRANSLATED = "zh-Hans";

/**
 * Finds discrepancies between the strings the code displays (`extracted`) and the catalog. Reports missing Chinese
 * translations and strings no longer displayed anywhere. A Chinese translation counts only if the catalog contains a
 * value marked `translated`. When the English changes, Xcode marks the entry `new` or `needs_review`.
 */
export function stringProblems(extracted, catalog) {
  const strings = catalog.strings ?? {};
  const untranslated = [...extracted]
    .filter((key) => {
      const unit = strings[key]?.localizations?.[TRANSLATED]?.stringUnit;
      return !unit?.value || unit.state !== "translated";
    })
    .sort();
  const unused = Object.keys(strings)
    .filter((key) => !extracted.has(key))
    .sort();
  return { untranslated, unused };
}

/**
 * Returns the .stringsdata filenames in `names` that correspond to Swift files still in the app. The build directory
 * persists between builds and may contain data from deleted or renamed Swift files. Their strings no longer appear in
 * the app and must be excluded. The `swiftNames` set contains each Swift filename without its extension.
 */
export function currentStringsData(names, swiftNames) {
  return names.filter((name) => name.endsWith(".stringsdata") && swiftNames.has(basename(name, ".stringsdata")));
}

/** The name of every Swift file under `dir` without the `.swift` extension. */
function swiftNames(dir) {
  const names = new Set();
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) for (const inner of swiftNames(path)) names.add(inner);
    else if (name.endsWith(".swift")) names.add(basename(name, ".swift"));
  }
  return names;
}

/**
 * Returns the name of the architecture directory containing the most recent .stringsdata file. Test builds target only
 * this Mac's architecture, so another architecture's directory can still hold strings from an earlier build. Each entry
 * in `folders` gives the directory's `name` and the time its newest .stringsdata file was written, `modified`. Returns
 * `undefined` if there are no directories.
 */
export function lastBuilt(folders) {
  let newest;
  for (const folder of folders) if (!newest || folder.modified > newest.modified) newest = folder;
  return newest?.name;
}

/** Every string in the Localizable table in the .stringsdata files from the app's latest test build. */
function extractedKeys() {
  const objects = join(
    derived,
    "Build/Intermediates.noindex/Layerglass.build",
    testConfiguration,
    "Layerglass.build/Objects-normal",
  );
  if (!existsSync(objects)) throw new Error(`The build produced no strings directory: ${objects}`);
  const swift = swiftNames(sources);
  const folders = readdirSync(objects).map((name) => {
    const files = currentStringsData(readdirSync(join(objects, name)), swift);
    const modified = Math.max(0, ...files.map((file) => statSync(join(objects, name, file)).mtimeMs));
    return { name, files, modified };
  });
  const arch = lastBuilt(folders);
  const files = folders.find((folder) => folder.name === arch)?.files ?? [];
  if (!files.length) throw new Error("The build produced no .stringsdata files for the app.");
  const keys = new Set();
  for (const name of files) {
    const data = JSON.parse(readFileSync(join(objects, arch, name), "utf8"));
    for (const entry of data.tables?.Localizable ?? []) keys.add(entry.key);
  }
  if (!keys.size) throw new Error("No Localizable strings were extracted from the app.");
  return keys;
}

/**
 * Checks the interface text extracted from this build. Throws an error for missing Chinese translations, obsolete
 * strings, or incomplete extraction output.
 */
function checkStrings() {
  if (!existsSync(catalogPath)) throw new Error(`${catalogPath} is missing`);
  const { untranslated, unused } = stringProblems(extractedKeys(), JSON.parse(readFileSync(catalogPath, "utf8")));
  for (const key of untranslated) console.error(`No ${TRANSLATED} for: ${key}`);
  for (const key of unused) console.error(`Not shown any more: ${key}`);
  if (untranslated.length || unused.length) {
    throw new Error("Fix apps/macos/Layerglass/Resources/Localizable.xcstrings.");
  }
}

/**
 * Checks that Xcode reports a nonempty run in which every test passed. Skipped tests, empty runs, and incomplete
 * summaries all require investigation.
 */
export function verifySummary(summary) {
  const { totalTestCount, passedTests, skippedTests, failedTests, result } = summary;
  if (
    result !== "Passed" ||
    !Number.isSafeInteger(totalTestCount) ||
    totalTestCount <= 0 ||
    passedTests !== totalTestCount ||
    skippedTests !== 0 ||
    failedTests !== 0
  ) {
    throw new Error("Some tests did not pass. Check the summary and test report.");
  }
}

/**
 * Swift Testing filters by function IDs with parentheses. XCTest UI tests use method names. Comparisons between source
 * and reports still use a common ID format.
 */
export function xcodeSelection(selected) {
  return selected.map((id) => (/^-only-testing:LayerglassTests\/\w+\/\w+$/.test(id) ? `${id}()` : id));
}

/**
 * Determines which suite owns each method from top-level suites and their extensions in the Swift source. Filenames
 * don't determine which tests are included.
 */
export function expectedCases(selected, app = join(root, "apps/macos")) {
  const requested = selected.map((arg) => arg.replace(/^-only-testing:/, ""));
  const expected = [];
  for (const target of ["LayerglassTests", "LayerglassUITests"]) {
    if (requested.length && !requested.some((id) => id.split("/")[0] === target)) continue;
    const folder = join(app, target);
    for (const file of readdirSync(folder, { recursive: true }).filter((name) => name.endsWith(".swift"))) {
      const source = readFileSync(join(folder, file), "utf8");
      const test =
        target === "LayerglassTests"
          ? /^\s*(?:@MainActor\s+)?@Test\s+(?:@MainActor\s+)?func\s+(\w+)\s*\(/gm
          : /^\s*(?:@MainActor\s+)?func\s+(test\w+)\s*\(/gm;
      const suites = Array.from(
        source.matchAll(
          /^(?:@MainActor\s+)?(?:(?:private|fileprivate|final)\s+)*(?:class|struct|extension)\s+(\w+)\b/gm,
        ),
      );
      const methods = Array.from(source.matchAll(test), (method) => {
        const suite = suites.findLast((declaration) => declaration.index < method.index);
        if (!suite) throw new Error(`Can't identify the test suite in ${file}.`);
        return [target, suite[1], method[1]].join("/");
      });
      if (!methods.length && file.endsWith("Tests.swift")) throw new Error(`Can't identify test methods in ${file}.`);
      for (const id of methods) {
        if (!requested.length || requested.some((prefix) => id === prefix || id.startsWith(`${prefix}/`)))
          expected.push(id);
      }
    }
  }
  return expected;
}

/**
 * A nonzero summary count may still cover only some filters. Checks each suite and test ID in xcresult and fails if any
 * selected target is missing.
 */
export function verifySelection(tree, selected, expected = expectedCases(selected), total = expected.length) {
  let cases = 0;
  const completed = new Set();
  const visit = (nodes, target) => {
    for (const node of nodes ?? []) {
      if (node.nodeType === "Test Case" && target && node.result === "Passed" && node.nodeIdentifier) {
        const id = node.nodeIdentifier.replace(/\(\)$/, "");
        cases += 1;
        completed.add(target);
        completed.add(`${target}/${id.split("/")[0]}`);
        completed.add(`${target}/${id}`);
      }
      visit(node.children, node.nodeType?.endsWith("test bundle") ? node.name : target);
    }
  };
  visit(tree.testNodes);
  const requested = selected.length
    ? selected.map((arg) => arg.replace(/^-only-testing:/, ""))
    : ["LayerglassTests", "LayerglassUITests"];
  const missing = [...requested, ...expected].filter((test) => !completed.has(test));
  if (missing.length) throw new Error(`No passing result for ${missing.join(", ")}.`);
  // Check the source, passing test records, and summary independently. Reject duplicate runs, unrelated tests, or tests
  // missed by the source parser.
  if (!expected.length || cases !== expected.length || total !== cases || new Set(expected).size !== cases)
    throw new Error("The test count doesn't match the source list or report summary.");
}

/**
 * Runs one check, prints its name and result, and returns whether it passed. Includes the specific reason for any
 * failure.
 */
function check(name, action) {
  try {
    action();
    console.log(`PASS ${name}`);
    return true;
  } catch (error) {
    console.error(`FAIL ${name}: ${error.message}`);
    return false;
  }
}

/**
 * Shared app source directories ordered from the lowest layer to the highest. Each directory may use only the
 * directories before it.
 */
const layers = ["Workspace", "Shell", "Core", "FileText", "Preferences", "Scope"];

/**
 * Window modules can use all shared directories but can't reference one another. The `App` directory assembles the
 * modules and can use everything.
 */
const modules = ["Config", "Improve"];

/** All Swift files under `folder`. */
function swiftFiles(folder) {
  return readdirSync(join(sources, folder), { recursive: true })
    .filter((file) => file.endsWith(".swift"))
    .sort()
    .map((file) => join(sources, folder, file));
}

/**
 * Checks types without producing build artifacts. Compilation fails if `files` uses types from unlisted files. Parallel
 * batches take about two seconds for the entire app.
 */
function typecheck(files, options) {
  const target = process.arch === "arm64" ? "arm64-apple-macosx26.0" : "x86_64-apple-macosx26.0";
  const mode = ["-typecheck", "-enable-batch-mode", `-j${availableParallelism()}`];
  execFileSync("xcrun", ["swiftc", ...mode, "-target", target, ...options, ...files], { cwd: root, stdio: "inherit" });
}

/** App layers use Swift 6. Standalone programs use the language versions from their own builds. */
const appLanguage = ["-swift-version", "6"];

/**
 * Supplies no configuration or generated source files. Swift compilation fails if the window shell or shared layout
 * depends on configuration models, tool types, or snapshots.
 */
function checkWorkspace() {
  const module = join(root, "apps/macos/LayerglassTests/IndependentModule.swift");
  const workspace = swiftFiles("Workspace");
  const options = [...appLanguage, "-warnings-as-errors", "-D", "ISOLATED_WORKSPACE"];
  typecheck(workspace, options);
  typecheck([...workspace, ...swiftFiles("Shell"), module], options);
}

/**
 * Compiles each layer from the bottom up with only its own directory and those below it, then compiles each module
 * separately with the shared directories. Fails on references to higher layers, references between modules, or unlisted
 * directories. Uses the Rust interface from the build that just finished.
 */
function checkLayers() {
  const folders = readdirSync(sources, { withFileTypes: true }).filter((entry) => entry.isDirectory());
  const unplaced = folders
    .map((entry) => entry.name)
    .filter((name) => ![...layers, ...modules, "App", "Resources"].includes(name));
  if (unplaced.length) throw new Error(`List these directories in layers or modules: ${unplaced.join(", ")}`);
  const core = join(derived, "Build/Products", testConfiguration, "LayerglassCore");
  const generated = readdirSync(join(core, "Generated")).map((file) => join(core, "Generated", file));
  // The bottom two layers are checked by `checkWorkspace` without the Rust interface.
  const tops = layers.slice(layers.indexOf("Core")).map((name) => layers.slice(0, layers.indexOf(name) + 1));
  for (const visible of [...tops, ...modules.map((name) => [...layers, name])]) {
    typecheck(
      [...visible.flatMap(swiftFiles), ...generated],
      [...appLanguage, "-suppress-warnings", "-module-name", "Layerglass", "-I", join(core, "include")],
    );
  }
}

/** Performance measurement programs use several app source files and must still compile after the app changes. */
function checkMeters() {
  const core = join(derived, "Build/Products", testConfiguration, "LayerglassCore");
  const generated = readdirSync(join(core, "Generated")).map((file) => join(core, "Generated", file));
  for (const [name, meter] of Object.entries(meters)) {
    const extra = name === "Profile" ? probe : meter.core ? ["-I", join(core, "include"), ...generated] : [];
    typecheck(meter.sources, ["-warnings-as-errors", ...meter.options, ...extra]);
  }
}

/**
 * Builds test artifacts first, then checks strings and runs tests before combining the exit statuses. If the build
 * fails, neither subsequent step has usable artifacts.
 */
function run() {
  // UI tests may use the current desktop only when explicitly run locally. A virtual machine failure must never trigger
  // a local fallback.
  const tests = process.argv.slice(2);
  const mode = tests[0]?.startsWith("--") ? tests.shift() : "--vm";
  if (mode === "--workspace" && !tests.length) {
    if (!check("Standalone shell", checkWorkspace)) process.exitCode = 1;
    return;
  }
  const buildOnly = mode === "--build" || mode === "--verify";
  if (buildOnly ? tests.length : !["--vm", "--local"].includes(mode)) {
    throw new Error("Choose --vm, --local, --workspace or --verify. Use --build to build without running tests.");
  }
  // The local test program drives an app built with a different version of Xcode. CI uses this on macOS 26 to test an
  // app built with the same Xcode version used for releases.
  const foreign = process.env.LAYERGLASS_RELEASE_APP;
  if (foreign !== undefined) {
    if (!foreign.trim()) throw new Error("LAYERGLASS_RELEASE_APP can't be empty.");
    if (mode !== "--local" || process.env.LAYERGLASS_CANDIDATE_FILE !== undefined)
      throw new Error("Use LAYERGLASS_RELEASE_APP only with --local and without an acceptance baseline.");
    if (tests.length && !tests.some((name) => name.startsWith("LayerglassUITests")))
      throw new Error("Only UI tests use LAYERGLASS_RELEASE_APP. Select a test under LayerglassUITests.");
    if (!existsSync(foreign)) throw new Error("Can't find the app specified by LAYERGLASS_RELEASE_APP.");
    // The build rewrites this directory and could replace an app inside it before testing. System path resolution
    // restores the actual case, so different capitalization still matches.
    if (existsSync(derived) && realpathSync.native(foreign).startsWith(`${realpathSync.native(derived)}/`))
      throw new Error("Copy the app outside the local build directory before setting LAYERGLASS_RELEASE_APP.");
  }
  if (tests.some((name) => !/^Layerglass(?:UI)?Tests(?:\/[A-Za-z_]\w*(?:\/[A-Za-z_]\w*(?:\(\))?)?)?$/.test(name))) {
    throw new Error("Specify a test class or method under LayerglassTests or LayerglassUITests.");
  }
  // Method names copied from xcresult include empty parentheses. Convert them to the test identifiers Xcode expects on
  // the command line.
  const selected = tests.map((name) => `-only-testing:${name.replace(/\(\)$/, "")}`);
  const args = [
    "-quiet",
    "-project",
    "apps/macos/Layerglass.xcodeproj",
    "-scheme",
    "Layerglass",
    "-configuration",
    testConfiguration,
    "-derivedDataPath",
    derived,
  ];
  const baseline = process.env.LAYERGLASS_CANDIDATE_FILE;
  let candidate;
  if (
    !check("Build", () => {
      if (baseline !== undefined && !baseline.trim()) throw new Error("The baseline path can't be empty.");
      if (baseline) verifyBaseline(root, derived, baseline);
      checkWorkspace();
      candidate = buildCandidate(root, derived, args, { reuseOnly: !!baseline || mode === "--verify" });
      if (baseline) verifyBaseline(root, derived, baseline);
    })
  ) {
    console.error("NOT_RUN Module dependencies (build failed)");
    console.error("NOT_RUN Interface text (build failed)");
    console.error("NOT_RUN Measurement programs (build failed)");
    console.error("NOT_RUN Tests (build failed)");
    process.exitCode = 1;
    return;
  }
  const layersPassed = check("Module dependencies", checkLayers);
  const stringsPassed = check("Interface text", checkStrings);
  const metersPassed = check("Measurement programs", checkMeters);
  if (buildOnly) {
    console.log(
      "NOT_RUN Tests (only the build, module dependencies, interface text and measurement programs were checked)",
    );
    if (!layersPassed || !stringsPassed || !metersPassed) process.exitCode = 1;
    return;
  }
  const label = selected.length ? `Selected tests: ${tests.join(", ")}` : "Tests";
  const testsPassed = check(label, () => {
    if (mode === "--local") {
      const plan = foreign ? bindApp(derived, foreign) : candidate.plan;
      const expected = expectedCases(selected);
      // Check only the report specified for this run. Xcode may exit with 0 even when filters match nothing or tests
      // are skipped.
      const folder = join(derived, "Logs/Test");
      mkdirSync(folder, { recursive: true });
      const report = join(folder, `layerglass-local-${randomUUID()}.xcresult`);
      console.log("Local test report", report);
      execFileSync(
        "xcodebuild",
        [
          "-quiet",
          "-xctestrun",
          plan,
          "-destination",
          "platform=macOS",
          "-resultBundlePath",
          report,
          ...xcodeSelection(selected),
          "test-without-building",
        ],
        { cwd: root, stdio: "inherit" },
      );
      const summary = JSON.parse(
        execFileSync("xcrun", ["xcresulttool", "get", "test-results", "summary", "--path", report], {
          encoding: "utf8",
        }),
      );
      verifySummary(summary);
      const tree = execFileSync("xcrun", ["xcresulttool", "get", "test-results", "tests", "--path", report], {
        encoding: "utf8",
      });
      verifySelection(JSON.parse(tree), selected, expected, summary.totalTestCount);
      console.log(`Passed ${summary.passedTests}/${summary.totalTestCount}. Skipped ${summary.skippedTests}.`);
      return;
    }
    execFileSync(process.execPath, ["scripts/test-mac-vm.mjs", derived, ...selected], {
      cwd: root,
      stdio: "inherit",
      env: { ...process.env, LAYERGLASS_RELEASE_DIGEST: candidate.release, LAYERGLASS_TEST_DIGEST: candidate.tests },
    });
  });
  if (baseline) verifyBaseline(root, derived, baseline);
  if (!layersPassed || !stringsPassed || !metersPassed || !testsPassed) process.exitCode = 1;
}

if (import.meta.main) run();
