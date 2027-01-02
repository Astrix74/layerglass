// Measures a fixed Release build on a disposable Tart desktop. Each cold launch uses a fresh clone. Standard
// interactions run consecutively in one window. The runner is independent of the product and XCTest. It reports
// synthetic step names, round numbers, timings, object counts and sizes. No window pixels leave the virtual machine.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { bridgeDigest, digest, verifyBaseline } from "./mac-candidate.mjs";
import { withTestDesktop } from "./mac-guest.mjs";
import { meters, probe } from "./mac-meters.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));
const derived = join(root, "apps/macos/Build/DerivedData.noindex");
const products = join(derived, "Build/Products");
const samples = 30;
const actions = [
  "Codex",
  "Claude Code",
  "kind:mcp",
  "row:trial",
  "detail:verification",
  "kind:summary",
  "search:open",
  "query",
  "resize",
  "kind:allFiles",
  "file:CLAUDE.md",
  "return:files",
  "refresh",
];

/**
 * Maps app actions to their counterparts in a native window. Tool and client switches use a system pop-up menu as the
 * reference. Page changes use the system sidebar. Search, opening files, and other actions without a system equivalent
 * use only their own timings.
 */
const nativeActions = {
  Codex: "Codex",
  "Claude Code": "Claude Code",
  "kind:mcp": "kind:mcp",
  "kind:allFiles": "kind:mcp",
  "kind:summary": "kind:summary",
  "return:files": "kind:summary",
  "client:npm": "Codex",
  "client:macOS": "Claude Code",
};
/**
 * The extra milliseconds the app may take when the native window already exceeds the target, about three frames on a 60
 * Hz display.
 */
const ownTime = 50;
/**
 * Switching tools, changing pages, and opening details use animations. Switching tools uses the page transition. For
 * these actions, content must first be readable within the target time. The check then measures how long the animation
 * takes to settle. Other actions draw in one pass, so both times must meet the target.
 */
const moving = new Set([
  "Codex",
  "Claude Code",
  "kind:mcp",
  "row:trial",
  "kind:summary",
  "kind:allFiles",
  "file:CLAUDE.md",
  "return:files",
]);
/**
 * The maximum time in milliseconds for an animation to settle after the content becomes readable. Uses the system
 * animation default of 0.25 seconds from `NSAnimationContext.duration`.
 */
const settling = 250;

/**
 * Packages the compiled control program as an app with the same signing and system protections as the app under test.
 * Launching a bundle takes about 0.1 seconds longer than running an executable directly in a fresh virtual machine, so
 * both sides need bundles for a fair comparison.
 */
function packControl(scratch) {
  const app = join(scratch, "Control.app");
  const binaries = join(app, "Contents/MacOS");
  mkdirSync(binaries, { recursive: true });
  renameSync(join(scratch, "Control"), join(binaries, "Control"));
  const info = join(app, "Contents/Info.plist");
  execFileSync("plutil", ["-create", "xml1", info]);
  const keys = { CFBundleExecutable: "Control", CFBundleIdentifier: "layerglass.control", CFBundlePackageType: "APPL" };
  for (const [key, value] of Object.entries(keys)) execFileSync("plutil", ["-insert", key, "-string", value, info]);
  const protections = join(root, "apps/macos/Layerglass.entitlements");
  execFileSync("codesign", ["--force", "--sign", "-", "--options", "runtime", "--entitlements", protections, app]);
}

/**
 * Each action has two timings, first when the target content becomes readable and then when it settles. Missing,
 * duplicate, or out-of-order rounds prevent publication of percentiles.
 */
export function readProfile(output, rounds, expected = actions) {
  const lines = output.trim().split("\n");
  const parse = (line, prefix) => {
    if (!line?.startsWith(prefix)) throw new Error(`Missing or out-of-order sample: ${prefix}`);
    const times = line.slice(prefix.length).split(" ").map(Number);
    if (times.length !== 2 || times.some((time) => !Number.isFinite(time) || time <= 0) || times[1] < times[0])
      throw new Error(`Invalid timing for sample: ${prefix}`);
    return times;
  };
  let window;
  if (lines[0]?.startsWith("window ")) {
    window = Number(lines.shift().slice(7));
    if (!Number.isFinite(window) || window <= 0) throw new Error("The window timing is invalid.");
  }
  const launch = parse(lines.shift(), "launch ");
  const results = new Map();
  for (let step = 0; step < rounds; step++) {
    for (const action of expected) {
      const pair = parse(lines.shift(), `frame ${action} ${step} `);
      if (!results.has(action)) results.set(action, []);
      if (step > 0) results.get(action).push(pair);
    }
  }
  if (lines.length) throw new Error("Found unexpected measurement records.");
  if (window > launch[0]) throw new Error("The tool became available before the window responded to input.");
  return { launch, results, window };
}

/**
 * Measures client switches in both directions in a new OpenCode window and searches in both that window and the
 * original Claude Code window. Warms up each action separately and excludes single-window samples.
 */
export function readClientProfile(output) {
  return readProfile(output, samples + 1, ["client:npm", "query:openCode", "query:claudeCode", "client:macOS"]);
}

/**
 * Observes client selection and delivery through the bridge using the same two-window fixture. Counts each direction
 * separately within each group and rejects missing or out-of-order rounds.
 */
export function readClientDelivery(output) {
  const lines = output.trim().split("\n");
  const results = new Map();
  for (const mode of ["plain", "watched"]) {
    for (let round = 0; round <= samples; round++) {
      for (const target of ["cli", "desktop"]) {
        const prefix = [mode, target, round, ""].join(" ");
        const line = lines.shift();
        const times = line?.slice(prefix.length).split(" ").map(Number);
        if (!line?.startsWith(prefix) || times.length !== 2 || times.some((ms) => !Number.isFinite(ms) || ms <= 0))
          throw new Error("A client delivery sample is missing or invalid.");
        const key = `select/delivery-${mode}-${target}`;
        if (round === 0) results.set(key, []);
        else results.get(key).push(times);
      }
    }
  }
  if (lines.length) throw new Error("Found extra client delivery samples.");
  return results;
}

/**
 * The native control window switches only tools and sidebar categories. Like the app, it starts with one warmup round.
 */
export function readReference(output) {
  return readProfile(output, samples + 1, [...new Set(Object.values(nativeActions))]);
}

/** The number of scrolling rounds, including the first round for warmup. */
const scrollRounds = 6;

/**
 * Reads the longest time the app was unresponsive in each scrolling segment, excluding the first warmup round. The
 * `typical` value is the median across segments and `longest` is the worst case.
 */
export function readScroll(output) {
  const lines = output.trim().split("\n");
  if (!lines.shift()?.startsWith("launch ")) throw new Error("The launch record is missing.");
  const waits = [];
  for (let round = 0; round < scrollRounds; round++) {
    for (const direction of ["down", "up"]) {
      const prefix = ["scroll", direction, round, ""].join(" ");
      const line = lines.shift();
      const wait = Number(line?.slice(prefix.length) || Number.NaN);
      if (!line?.startsWith(prefix) || !(wait > 0)) throw new Error("A scrolling sample is missing or invalid.");
      if (round) waits.push(wait);
    }
  }
  if (lines.length) throw new Error("Found extra scrolling samples.");
  waits.sort((a, b) => a - b);
  return { typical: waits[Math.floor(waits.length / 2)], longest: waits.at(-1) };
}

/**
 * For scrolling to pass, the typical wait can be at most one frame (17 milliseconds) longer than in the native list.
 * The worst wait can't exceed 100 milliseconds unless the native list takes longer, in which case its worst wait sets
 * the limit.
 */
export function smooth(app, native) {
  return app.typical <= native.typical + 17 && app.longest <= Math.max(100, native.longest);
}

/**
 * Checks live objects separately after each action. Only four complete diagnostic rounds can help identify the cause.
 * They can't replace the soak test.
 */
export function verifyObjects(output) {
  const rows = output.trim().split("\n");
  readProfile(rows.filter((line) => !line.startsWith("objects ")).join("\n"), 4);
  const endOfRound = [];
  const points = rows.filter((line) => line.startsWith("objects "));
  for (let i = 0; i < 4; i++) {
    for (const name of actions) {
      const row = points.shift();
      const prefix = ["objects", name, i, ""].join(" ");
      const values = row?.slice(prefix.length).split(" ");
      if (!row?.startsWith(prefix) || values.length !== 4 || !values.every((v) => /^[1-9]\d*$/.test(v)))
        throw new Error("The action is missing a live object count.");
      if (name === "refresh") {
        const [dependencies, contexts, appObjects, appBytes] = values.map(Number);
        endOfRound.push({ dependencies, contexts, appObjects, appBytes });
      }
    }
  }
  if (points.length) throw new Error("Found duplicate object counts.");
  return { diagnosticOnly: true, endOfRound };
}

/**
 * Records counts only after the same process returns to Overview. Timings for grouped actions include heap sampling and
 * can't count as interaction or soak test results.
 */
export function verifyIsolation(output) {
  const rows = output.split("\n").filter((row) => row.startsWith("objects "));
  const groups = {};
  for (const group of ["tools", "details", "search", "resize", "source", "refresh"]) {
    groups[group] = [];
    for (let index = 0; index < 4; index++) {
      const prefix = ["objects", group, index, ""].join(" ");
      const row = rows.shift();
      const values = row?.slice(prefix.length).split(" ");
      if (!row?.startsWith(prefix) || values.length !== 4 || !values.every((v) => /^[1-9]\d*$/.test(v)))
        throw new Error("A diagnostic group is missing a live object count.");
      groups[group].push(values.map(Number));
    }
  }
  if (rows.length) throw new Error("Found duplicate samples for a diagnostic group.");
  return { diagnosticOnly: true, groups };
}

/** Returns the quantile at `share` in one column of samples using the nearest rank without interpolation. */
function rank(data, index, share) {
  if (data.length !== samples) throw new Error("Too few samples.");
  return data.map((pair) => pair[index]).sort((a, b) => a - b)[Math.ceil(share * samples) - 1];
}

/**
 * Grades a P95 value. A result within target gets `-`. If the system control also exceeds the target in the same
 * virtual machine and the app takes at most `ownTime` longer, the result is `SYSTEM`. All other results get `OVER`. The
 * `native` parameter is the P95 for the corresponding action in the native window and is omitted when there's no
 * equivalent.
 */
export function verdict(p95, budget, native) {
  if (!budget || p95 <= budget) return "-";
  return native > budget && p95 - native <= ownTime ? "SYSTEM" : "OVER";
}

/**
 * Computes P50 and P95 by nearest rank and grades each column. The `native` parameter holds samples for the
 * corresponding action in the control window. For animated actions, the second column measures the time from readable
 * content to a settled view in each round. With Reduce Motion enabled (`reduced`), there's no animation and both
 * columns use the target time.
 */
export function grade(name, data, budgets, native, reduced = false) {
  const animated = moving.has(name) && !reduced;
  const rows = animated ? data.map(([readable, settled]) => [readable, settled - readable]) : data;
  return budgets.map((budget, index) => {
    const p95 = rank(rows, index, 0.95);
    const result =
      animated && index === 1 ? verdict(p95, settling) : verdict(p95, budget, native && rank(native, index, 0.95));
    return { p50: rank(rows, index, 0.5), p95, result, after: animated && index === 1 };
  });
}

/**
 * Prints the result for one action and explicitly flags any missed targets. Complete samples alone don't count as a
 * pass. A plus sign marks time elapsed after the content becomes readable.
 */
function report(name, data, budgets, native, reduced) {
  const columns = grade(name, data, budgets, native, reduced).map(({ p50, p95, result, after }) => {
    if (result === "OVER") process.exitCode = 1;
    return [...[p50, p95].map((time) => (after ? "+" : "") + time.toFixed(2)), result].join(" ");
  });
  console.log("P50 P95 ms", name, ...columns);
}

/**
 * Uses separate bridge samples only to identify causes. Adding percentiles from individual stages can't substitute for
 * measuring the window.
 */
export function readPublication(output, group) {
  const lines = output.trim().split("\n");
  const row = (prefix, count) => {
    const line = lines.shift();
    const times = line?.slice(prefix.length).split(" ").map(Number);
    if (
      !line?.startsWith(prefix) ||
      times.length !== count ||
      !times.every((time) => Number.isFinite(time) && time > 0)
    )
      throw new Error("Invalid timing for a snapshot delivery stage.");
    return times;
  };
  row(`scan ${group} `, 1);
  const rows = [];
  for (let i = 0; i <= samples; i++) {
    const point = row(["publish", group, i, ""].join(" "), 5);
    if (i > 0) rows.push(point);
  }
  if (lines.length) throw new Error("Found extra snapshot delivery records.");
  return rows;
}

/**
 * Checks the order of launch stages in each independent guest, then computes differences between paired timestamps from
 * that guest.
 */
export function coldSummary(app, control) {
  const measure = (rows) => {
    if (rows.length !== samples) throw new Error("Missing independent cold start samples.");
    const points = rows.map(({ window, launch: [enabled, ready] }) => {
      if (![window, enabled, ready].every((n) => Number.isFinite(n) && n > 0) || enabled < window || ready < enabled)
        throw new Error("The launch stages are out of order.");
      return [window, enabled, ready, ready - enabled];
    });
    return points[0].map((_, i) => points.map((p) => p[i]).sort((a, b) => a - b)[Math.ceil(samples * 0.95) - 1]);
  };
  const actual = measure(app);
  const reference = measure(control);
  const absolute = actual[1] <= 1000 && actual[2] <= 1500;
  const internal = actual[3] <= 100;
  const limited =
    !absolute &&
    internal &&
    (actual[1] <= 1000 || reference[1] > 1000) &&
    (actual[2] <= 1500 || reference[2] > 1500) &&
    actual[1] - reference[1] <= 200 &&
    actual[2] - reference[2] <= 200;
  return { actual, reference, absolute, internal, limited };
}

/**
 * Uses the build entry point to verify the current artifacts and compiles the external timer separately. The guest
 * receives the Release build and the measurement programs needed for this run.
 */
async function run(mode) {
  if (
    process.argv.length > 3 ||
    (mode &&
      ![
        "--compile",
        "--clients",
        "--cold",
        "--translated",
        "--scale",
        "--cadence",
        "--objects",
        "--isolate",
        "--accessibility",
        "--reduced",
        "--scroll",
      ].includes(mode))
  )
    throw new Error(
      "Run without flags for standard interactions, or choose --compile, --clients, --scale, --cadence, --objects, --isolate, --accessibility, --reduced, --scroll, --cold or --translated.",
    );
  execFileSync(process.execPath, ["scripts/check-mac.mjs", "--verify"], { cwd: root, stdio: "inherit" });
  const { release, bridge } = JSON.parse(readFileSync(join(derived, "candidate.json"), "utf8"));
  const scratch = mkdtempSync(join(derived, "profile-"));
  const launches = [],
    controls = [];
  // CI only compiles the standalone entry points and runs offline counterexamples. It never accesses the current
  // desktop.
  const compile = mode === "--compile";
  const target = compile && process.arch === "x64" ? "x86_64-apple-macosx26.0" : "arm64-apple-macosx26.0";
  const cold = compile || mode === "--cold";
  // Compare common actions, client switches, and cold launches with the native window.
  const reduced = mode === "--reduced";
  const menus = !mode || reduced || mode === "--clients";
  const scroll = mode === "--scroll";
  const native = cold || menus || scroll;
  const sizes = mode === "--scale" ? ["24", "250", "750"] : mode === "--cadence" ? ["24"] : null;
  const single = mode === "--translated" || mode === "--accessibility";
  /**
   * Compiles one measurement program in this run's temporary directory. The `extra` parameter supplies additional
   * options and source files.
   */
  const build = (name, extra = []) => {
    const { options, sources } = meters[name];
    const cache = join(derived, "ModuleCache.noindex");
    const fixed = ["-O", "-warnings-as-errors", "-target", target, "-module-cache-path", cache];
    const output = ["-o", join(scratch, name)];
    execFileSync("xcrun", ["swiftc", ...fixed, ...options, ...extra, ...sources, ...output], {
      cwd: root,
      stdio: "inherit",
    });
  };
  try {
    build("Profile", compile || mode === "--objects" ? probe : []);
    // The in-memory counterexamples check only frame classification. They open no windows, read no configuration, and
    // grant no screen recording access.
    execFileSync(join(scratch, "Profile"), ["--check-frames"], { stdio: "inherit" });
    if (native) {
      build("Control");
      packControl(scratch);
    }
    const built = ["Profile", ...(native ? ["Control.app"] : [])];
    if (compile || sizes || mode === "--clients") {
      const core = join(products, "Release/LayerglassCore");
      if (bridgeDigest(products) !== bridge)
        throw new Error("The diagnostic program and the Release build use different bridge artifacts.");
      build("Publication", [
        "-I",
        join(core, "include"),
        "-L",
        join(core, "lib"),
        "-llayerglass_app",
        "-framework",
        "CoreServices",
        join(core, "Generated/layerglass_app.swift"),
        join(core, "Generated/layerglass_core.swift"),
        join(core, "Generated/layerglass_review.swift"),
      ]);
      if (bridgeDigest(products) !== bridge)
        throw new Error("The core changed while the diagnostic program was compiling.");
      console.log("Release bridge", bridge);
      built.push("Publication");
    }
    console.log("candidate", release, "meter", digest(scratch, built));
    if (compile) return;
    for (let i = 0; i < (cold ? samples : 1); i++) {
      // Alternate the order for each pair. Launch only one program per fresh guest so the other program can't warm up
      // system libraries.
      const order = cold ? (i % 2 === 0 ? ["--cold", "--control"] : ["--control", "--cold"]) : [mode];
      for (const step of order) {
        if (process.exitCode === 130) throw new Error("Timing canceled.");
        await withTestDesktop((guest, transfer) => {
          if (release !== digest(products, ["Release/Layerglass.app"]))
            throw new Error("The candidate changed before measurement.");
          const work = transfer(["-C", products, "Release/Layerglass.app", "-C", scratch, ...built]);
          if (release !== digest(products, ["Release/Layerglass.app"]))
            throw new Error("The candidate changed during measurement.");
          guest(["sleep", "10"]);
          if (step === "--accessibility") {
            for (const option of ["--contrast", "--motion", "--voice"]) guest([join(work, "Profile"), option]);
          }
          if (reduced) guest([join(work, "Profile"), "--motion"]);
          for (const group of sizes ?? [step]) {
            const mode = step === "--cadence" ? step : group;
            const output = guest([join(work, "Profile"), ...(mode ? [mode] : [])], {
              timeout: 15 * 60_000,
              stdio: ["ignore", "pipe", "inherit"],
              encoding: "utf8",
            });
            console.log("sample", i + 1, mode ?? "workspace", release);
            console.log(output.trim());
            if (step === "--isolate") {
              console.log("Object groups", JSON.stringify(verifyIsolation(output)));
              continue;
            }
            if (step === "--objects") {
              console.log("Object trend", JSON.stringify(verifyObjects(output)));
              continue;
            }
            if (scroll) {
              const raw = guest([join(work, "Profile"), "--scroll-reference"], {
                timeout: 5 * 60_000,
                stdio: ["ignore", "pipe", "inherit"],
                encoding: "utf8",
              });
              console.log(raw.trim());
              const [app, system] = [output, raw].map(readScroll);
              const passed = smooth(app, system);
              if (!passed) process.exitCode = 1;
              for (const [name, { typical, longest }] of Object.entries({ app, native: system }))
                console.log("scroll", name, `typical ${typical.toFixed(1)} ms`, `longest ${longest.toFixed(1)} ms`);
              console.log(passed ? "PASS Scrolling" : "OVER Scrolling");
              continue;
            }
            const parsed =
              step === "--clients"
                ? readClientProfile(output)
                : readProfile(output, cold ? 0 : single ? 1 : samples + 1, sizes ? [`health-${group}`] : actions);
            if (cold) (step === "--control" ? controls : launches).push(parsed);
            else if (!single) {
              // Once the app measurements finish and the app exits, measure the native window in the same virtual
              // machine.
              let reference;
              if (menus) {
                const raw = guest([join(work, "Profile"), "--reference"], {
                  timeout: 15 * 60_000,
                  stdio: ["ignore", "pipe", "inherit"],
                  encoding: "utf8",
                });
                reference = readReference(raw).results;
                for (const [name, rows] of reference) report(`native/${name}`, rows, [null, null]);
              }
              for (const [name, rows] of parsed.results) {
                const budget = name === "refresh" || name.startsWith("health-") ? 500 : 100;
                report(name, rows, [budget, budget], reference?.get(nativeActions[name]), reduced);
              }
            }
          }
          if (step === "--objects") {
            // Split views and toolbars change which objects the window observes. Use a new process and window for each
            // comparison to avoid carrying over state from the previous group.
            for (const control of [
              "text",
              "selection",
              "button",
              "reuse",
              "scroll",
              "split",
              "toolbar",
              "retained",
              "emptySidebar",
              "parallelList",
              "horizontal",
              "windowToolbar",
              "titleAccessory",
              "toolbarEdge",
              "hosted",
            ]) {
              guest([join(work, "Profile"), "--native-observers", control], { timeout: 2 * 60_000 });
            }
          }
          // Start diagnostics only after all window timings are complete so an independent core scan can't interfere
          // with the frames being measured.
          if (step === "--clients") {
            const home = join(work, "Sample");
            const raw = guest(
              [
                "/usr/bin/env",
                "-i",
                `HOME=${home}`,
                `CFFIXED_USER_HOME=${home}`,
                "PATH=/usr/bin:/bin",
                join(work, "Publication"),
                "clients",
              ],
              { timeout: 5 * 60_000, stdio: ["ignore", "pipe", "inherit"], encoding: "utf8" },
            );
            console.log(raw.trim());
            for (const [name, points] of readClientDelivery(raw)) report(name, points, [null, null]);
          }
          if (sizes) {
            const runs = sizes.map((amount) => [amount, "1s"]);
            if (step === "--cadence") runs.push(["24", "15s"], ["24", "15s-requested"]);
            for (const [amount, interval] of runs) {
              const home = join(work, `Sample-${amount}`);
              console.log("Publication", amount, interval);
              const output = guest(
                [
                  "/usr/bin/env",
                  "-i",
                  `HOME=${home}`,
                  `CFFIXED_USER_HOME=${home}`,
                  "PATH=/usr/bin:/bin",
                  join(work, "Publication"),
                  amount,
                  interval,
                ],
                { timeout: 15 * 60_000, stdio: ["ignore", "pipe", "inherit"], encoding: "utf8" },
              );
              console.log(output.trim());
              report(`notice/diff/report/scope/index-${amount}-${interval}`, readPublication(output, amount), [
                null,
                null,
                null,
                null,
                null,
              ]);
            }
          }
        });
      }
    }
    if (cold) {
      const summary = coldSummary(launches, controls);
      console.log("cold P95 ms [window, interactive, overview, delta]", JSON.stringify(summary));
      if (!summary.absolute || !summary.internal) process.exitCode = 1;
    }
  } finally {
    rmSync(scratch, { recursive: true, force: true });
    const baseline = process.env.LAYERGLASS_CANDIDATE_FILE;
    if (baseline) verifyBaseline(root, derived, baseline);
  }
}

if (import.meta.main) await run(process.argv[2]);
