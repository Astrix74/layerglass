// Transfers the app and tests built by check-mac to a temporary virtual machine, runs them there, verifies test cases
// and results, and retrieves the test report.
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { closeSync, mkdirSync, mkdtempSync, openSync, renameSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expectedCases, verifySelection, verifySummary, xcodeSelection } from "./check-mac.mjs";
import { digest } from "./mac-candidate.mjs";
import { capture, minute, normal, withTestDesktop } from "./mac-guest.mjs";
import { meters } from "./mac-meters.mjs";
import { monitor, verifyIdle, verifySoak } from "./mac-soak.mjs";

/**
 * Checks only the fixed fake values in the UI fixture. Short prefixes catch truncated XCTest typing records. The app
 * must still mask values independently. Stores the two streams separately for each command. The entire temporary
 * directory is removed with the clone after the guest exits.
 */
const testSecrets =
  "not-a-real-tok|fake-(personal|project)-secr|fake-nested-pass|synthetic-(tok|val)|ghp_(A{36}|B{36})";

/**
 * Forwards raw output only when no marker is detected. Keeps warnings out of JSON and preserves the original exit code
 * on command failure.
 */
export function checkedTestCommand(trace, command) {
  const run = `log=$1; shift
    "$@" > "$log.out" 2> "$log.err"
    status=$?
    LC_ALL=C /usr/bin/grep -aEq '${testSecrets}' "$log.out" "$log.err"
    if [ "$?" -eq 1 ]; then
      cat "$log.out" || exit 1
      cat "$log.err" >&2 || exit 1
    elif [ "$status" -eq 0 ]; then
      exit 1
    fi
    exit "$status"`;
  return ["/bin/sh", "-c", run, "test-output", trace, ...command];
}

/**
 * The search returns 1 when it finds no match. A missing directory, read error, or detected marker fails the test and
 * blocks transfer of the result bundle.
 */
export function checkTestBundle(directory) {
  const verify = `test -d "$1" || exit 2
    LC_ALL=C /usr/bin/grep -aErq '${testSecrets}' "$1"
    test "$?" -eq 1`;
  return ["/bin/sh", "-c", verify, "check-report", directory];
}

/**
 * When requested, enables Reduce Motion in the guest before testing. Tests verify that it's actually enabled when they
 * launch the app.
 */
const reduced = process.env.LAYERGLASS_REDUCE_MOTION === "1";

/**
 * Preserves both test failures and failures to collect evidence. Publishes the archive only after receiving it in full.
 * Never unpacks guest files on the host.
 */
function runTests(guest, work, plan, selected, reports) {
  // Freeze the test list for this build. Edits to tests for the next run mustn't change the acceptance criteria for
  // this run.
  const expected = expectedCases(selected);
  const bundle = join(work, "Layerglass.xcresult");
  const errors = [];
  const soak = process.env.LAYERGLASS_TART_SOAK === "1";
  const samples = join(work, "samples");
  const traces = join(work, "traces");
  guest(["mkdir", traces]);

  // Keep separate output for each invocation so the decoded summary and test cases can be checked again before
  // transferring the result bundle.
  const run = (name, command, options) => {
    try {
      return guest(checkedTestCommand(join(traces, name), command), options);
    } catch (error) {
      throw new Error(
        `${command[0]} failed in the virtual machine with exit code ${error.status ?? error.code ?? "unknown"}.`,
      );
    }
  };
  const guardReport = (path) => {
    try {
      guest(checkTestBundle(path));
    } catch {
      throw new AggregateError([
        ...errors,
        new Error("Can't rule out fixture credentials in the test report. Transfer stopped."),
      ]);
    }
  };
  try {
    // Search tests may use the guest's own clipboard only in a disposable guest started with --no-clipboard.
    guest([
      "plutil",
      "-insert",
      "TestConfigurations.0.TestTargets.1.EnvironmentVariables.LAYERGLASS_ISOLATED_PASTE",
      "-string",
      "1",
      plan,
    ]);
    if (reduced) {
      guest([
        "plutil",
        "-insert",
        "TestConfigurations.0.TestTargets.1.EnvironmentVariables.LAYERGLASS_REDUCE_MOTION",
        "-string",
        "true",
        plan,
      ]);
    }
    if (soak) {
      if (selected.length !== 1 || selected[0] !== "-only-testing:LayerglassUITests/WorkspaceTests") {
        throw new Error("The soak test can run only WorkspaceTests.");
      }
      // Modify only the guest's temporary test plan after verifying the archive's SHA-256 digest. Leave the candidate
      // app and host plan unchanged.
      guest([
        "plutil",
        "-insert",
        "TestConfigurations.0.TestTargets.1.EnvironmentVariables.LAYERGLASS_TART_SOAK",
        "-string",
        "1",
        plan,
      ]);
      guest([
        "plutil",
        "-insert",
        "TestConfigurations.0.TestTargets.1.EnvironmentVariables.LAYERGLASS_TART_SOAK_MARK",
        "-string",
        `${samples}.mark`,
        plan,
      ]);
    }
    run(
      "xcode",
      [
        ...(soak ? ["/bin/sh", "-c", monitor, "observe", samples] : []),
        "xcodebuild",
        "-xctestrun",
        plan,
        "-destination",
        "platform=macOS,arch=arm64",
        "-resultBundlePath",
        bundle,
        ...xcodeSelection(selected),
        "test-without-building",
      ],
      // Use this timeout only to detect hangs. A full run and a soak test each take about an hour.
      { timeout: 80 * minute },
    );
  } catch (error) {
    errors.push(error);
  }
  guardReport(bundle);
  // Even when tests fail or summary extraction fails, check the decoded test tree independently before archiving the
  // failure report.
  const decode = (kind) => {
    try {
      return run(kind, ["xcrun", "xcresulttool", "get", "test-results", kind, "--path", bundle], capture);
    } catch (error) {
      errors.push(error);
      return null;
    }
  };
  const summary = decode("summary");
  const tree = decode("tests");
  guardReport(traces);
  // If decoding fails, the credential check can't finish. Leave the results in the guest for removal with the clone.
  let totals, cases;
  try {
    totals = JSON.parse(summary);
    cases = JSON.parse(tree);
    if (typeof totals?.result !== "string" || !Array.isArray(cases?.testNodes)) throw new Error();
  } catch {
    // Malformed output may contain unchecked text. Don't forward excerpts from the parser to the host.
    throw new AggregateError([...errors, new Error("Test result extraction was incomplete. Transfer stopped.")]);
  }
  try {
    console.log(summary);
    verifySummary(totals);
    verifySelection(cases, selected, expected, totals.totalTestCount);
    if (soak) {
      const result = guest(["cat", samples], capture).trim();
      console.log(result);
      const rows = result.split("\n");
      const series = rows.filter((line) => line.startsWith("Layerglass sample "));
      const usage = verifySoak(totals, series.join("\n"));
      console.log("Layerglass resource summary", JSON.stringify(usage));
      const [rounds] = guest(["cat", `${samples}.mark`], capture)
        .trim()
        .split(" ")
        .map(Number);
      const pid = Number(series[0].split(" ")[3]);
      const idle = verifyIdle(result, pid, rounds);
      console.log("Layerglass idle summary", JSON.stringify(idle));
      if (!idle.passed) throw new Error("Idle resource use exceeds the budget or keeps growing.");
    }
  } catch (error) {
    errors.push(error);
  }
  const partial = join(reports, `.${randomUUID()}.partial.tar.gz`);
  try {
    // Keep failure bundles separate. Partial checks mustn't overwrite evidence from full runs or soak tests.
    const kind = errors.length ? "failure" : soak ? "soak" : selected.length ? "selection" : "full";
    const report = join(reports, `${kind}.xcresult.tar.gz`);

    const file = openSync(partial, "wx", 0o600);
    try {
      guest(
        ["/bin/sh", "-ec", 'tar -cf "$1/out.tar" -C "$1" Layerglass.xcresult && gzip -c "$1/out.tar"', "report", work],
        {
          stdio: ["ignore", file, "inherit"],
          timeout: 10 * minute,
        },
      );
    } finally {
      closeSync(file);
    }
    if (!statSync(partial).size) throw new Error("The test report from the virtual machine is empty.");
    // Verify the gzip checksum before publishing so a nonempty but incomplete transfer can't count as acceptance
    // evidence.
    execFileSync("gzip", ["-t", partial], normal);
    renameSync(partial, report);
    console.log("Tart test report", report);
  } catch (error) {
    errors.push(error);
  } finally {
    rmSync(partial, { force: true });
  }
  if (errors.length) throw new AggregateError(errors, "Tests or report checks failed.");
}

/**
 * Automation may be off while idle. Blocks unattended runs only if automation is still disabled and the guest
 * explicitly requires interactive authentication.
 */
export function checkAutomation(status) {
  if (
    /Automation Mode is disabled/i.test(status) &&
    /\brequires? user authentication/i.test(status) &&
    !/does not require user authentication/i.test(status)
  ) {
    throw new Error(
      "Enabling automation in the virtual machine requires interactive authentication. Check automation permissions in the template. No host changes are needed.",
    );
  }
}

/**
 * Checks login, licensing, and the runner in the disposable clone. Automation Mode can turn on when XCTest starts and
 * needn't be enabled while idle.
 */
function checkGuest(guest) {
  guest([
    "/bin/sh",
    "-ec",
    `
    /usr/bin/sw_vers
    /usr/bin/xcodebuild -version
    /usr/sbin/DevToolsSecurity -status
    /usr/bin/xcodebuild -license check || {
      echo "The virtual machine has not accepted the Xcode license. Review it in the template. No host changes are needed." >&2
      exit 69
    }
    /usr/bin/xcodebuild -checkFirstLaunchStatus || {
      echo "Finish Xcode first-run setup in the virtual machine template." >&2
      exit 70
    }
    /usr/bin/xcrun --find xcresulttool
    /usr/bin/xcrun --find xctest
    /usr/bin/xcrun --sdk macosx --show-sdk-version
    /bin/df -h /private/tmp
  `,
  ]);
  const status = guest(["/usr/bin/env", "LC_ALL=C", "/usr/bin/automationmodetool"], capture);
  console.log(status.trim());
  checkAutomation(status);
}

/**
 * Uses the measurement program to enable Reduce Motion in the guest's system settings. The host settings stay
 * unchanged.
 */
function reduceMotion(guest, transfer) {
  const scratch = mkdtempSync(join(tmpdir(), "layerglass-motion-"));
  try {
    const { options, sources } = meters.Profile;
    execFileSync("xcrun", ["swiftc", "-O", ...options, ...sources, "-o", join(scratch, "Profile")], {
      cwd: join(import.meta.dirname, ".."),
      stdio: "inherit",
    });
    guest([join(transfer(["-C", scratch, "Profile"]), "Profile"), "--motion"]);
    console.log("Enabled Reduce Motion in the virtual machine.");
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

/**
 * Transfers the test plan, Release app, unit test host and UI runner, plus a helper if Reduce Motion is requested.
 * Mounts no workspace, home folder, or signing material.
 */
async function testInVM(derived, selected) {
  const preflight = derived === "--preflight";
  const products = join(derived, "Build/Products");
  const plan = "Layerglass-Release.xctestrun";
  const testFiles = ["Test/Layerglass.app", "Test/LayerglassUITests-Runner.app", plan];
  // Another build may overwrite artifacts while the guest starts. Check the directories against both fingerprints
  // selected by the parent process before and after packaging.
  const verifyProducts = () => {
    if (
      digest(products, ["Release/Layerglass.app"]) !== process.env.LAYERGLASS_RELEASE_DIGEST ||
      digest(products, testFiles) !== process.env.LAYERGLASS_TEST_DIGEST
    )
      throw new Error("The test artifacts in the virtual machine changed. Run the check again.");
  };
  if (!preflight) {
    const target = "TestConfigurations.0.TestTargets.1";
    const name = execFileSync("plutil", ["-extract", `${target}.BlueprintName`, "raw", join(products, plan)], capture);
    if (name.trim() !== "LayerglassUITests") throw new Error("Check the UI test target in the Xcode test plan.");
  }
  const reports = join(derived, "LayerglassResults.noindex");
  if (!preflight) mkdirSync(reports, { recursive: true, mode: 0o700 });
  await withTestDesktop((guest, transfer) => {
    checkGuest(guest);
    if (preflight) {
      console.log(
        "The virtual machine passed the basic checks. Run pnpm check:mac to verify window access and test results.",
      );
      return;
    }
    if (reduced) reduceMotion(guest, transfer);
    verifyProducts();
    const work = transfer(["-C", products, ...testFiles, "Release/Layerglass.app"]);
    verifyProducts();
    console.log("Tart Release", process.env.LAYERGLASS_RELEASE_DIGEST, "tests", process.env.LAYERGLASS_TEST_DIGEST);
    const guestPlan = join(work, plan);
    runTests(guest, work, guestPlan, selected, reports);
  });
}

if (import.meta.main) {
  try {
    await testInVM(process.argv[2], process.argv.slice(3));
  } catch (error) {
    // Report test errors and evidence collection errors together. Let the event loop finish normally so an uncaught
    // exception can't interrupt cleanup.
    for (const cause of error instanceof AggregateError ? error.errors : [error]) console.error(cause.message);
    process.exitCode = 1;
  }
}
