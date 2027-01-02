// Clones a disposable macOS virtual machine from the shared template, waits for desktop login, transfers files, and
// deletes the clone after use. Window tests, performance measurements, and offline packaging all use this workflow
// without modifying the template, other projects' clones, or host apps.
import { execFileSync, spawn } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { gzipSync } from "node:zlib";

const second = 1000;
export const minute = 60 * second;
/**
 * Large transfers can break the connection, so each chunk is at most 2 MiB. The virtual machine joins the chunks in
 * order.
 */
const chunkSize = 2 * 1024 * 1024;
/**
 * Default command settings display output directly and allow up to 3 minutes. Longer steps specify their own timeouts.
 */
export const normal = { timeout: 3 * minute, stdio: "inherit", killSignal: "SIGKILL" };
/** Captures command output without displaying it. */
export const capture = { stdio: ["ignore", "pipe", "inherit"], encoding: "utf8" };

/** Local Tart commands must never automatically evict other projects' caches. */
function tart(args, options) {
  return execFileSync("tart", args, {
    ...normal,
    env: { ...process.env, TART_NO_AUTO_PRUNE: "1" },
    ...options,
  });
}

/** Waits for automatic login to the graphical session and reads the console user once the Guest Agent is available. */
async function waitForDesktop(guest, runner) {
  const deadline = Date.now() + 3 * minute;
  while (runner.exitCode === null && runner.signalCode === null && Date.now() < deadline) {
    await sleep(2 * second);
    try {
      guest(["/bin/sh", "-c", 'test "$(stat -f %Su /dev/console)" = "$(id -un)"'], {
        stdio: "ignore",
        timeout: 5 * second,
      });
      return;
    } catch {
      // The Guest Agent may still be starting up and have no control socket yet.
    }
  }
  throw new Error("Tart isn't ready. Check automatic login and Guest Agent in the virtual machine.");
}

/**
 * Tests supply paths to archive. Offline builds supply a separate compressed snapshot to avoid unpacking the entire
 * toolchain into memory.
 */
function transferToGuest(guest, vm, paths) {
  const work = guest(["mktemp", "-d", "/private/tmp/layerglass-check.XXXXXXXX"], capture).trim();
  if (!/^\/private\/tmp\/layerglass-check\.[a-zA-Z0-9]+$/.test(work))
    throw new Error("The temporary directory in the virtual machine is invalid.");
  // bsdtar may append block padding when piping a compressed archive. Compress the completed tar archive separately so
  // the receiver can verify the exact bytes.
  const archive = Buffer.isBuffer(paths)
    ? paths
    : gzipSync(
        execFileSync("tar", ["-cf", "-", ...paths], {
          env: { ...process.env, COPYFILE_DISABLE: "1" },
          maxBuffer: 256 * 1024 * 1024,
        }),
      );
  const payload = join(work, "inputs.tar.gz");
  for (let start = 0; start < archive.length; start += chunkSize) {
    tart(["exec", "-i", vm, "/bin/sh", "-c", 'cat >> "$1"', "receive", payload], {
      input: archive.subarray(start, start + chunkSize),
      stdio: ["pipe", "inherit", "inherit"],
    });
  }
  const expected = createHash("sha256").update(archive).digest("hex");
  const received = guest(["shasum", "-a", "256", payload], capture).trim().split(/\s+/)[0];
  if (received !== expected) throw new Error("The build machine and the virtual machine have different build output.");
  guest(["gzip", "-t", payload]);
  guest(["tar", "-xzf", payload, "-C", work]);
  return work;
}

/**
 * Gives each call exclusive use of a temporary headless desktop. XCTest and first-frame measurements share interrupt
 * handling, file transfers, and cleanup.
 */
export async function withTestDesktop(run) {
  const vm = `layerglass-test-${randomUUID()}`;
  const guest = (command, options) => tart(["exec", vm, ...command], options);
  // Several projects share codex-tart. Only the clone with this project's random ID may be started, written to, or
  // deleted.
  tart(["clone", "codex-tart", vm]);
  // A host update or forced termination may prevent `finally` from running. Record this clone's exact name so cleanup
  // by prefix can't accidentally delete another task's clone.
  console.log("Tart created test clone", vm);
  let runner;
  // The child process we're waiting for also receives the terminal interrupt. Let `finally` run so it can remove this
  // clone.
  const interrupt = () => {
    process.exitCode = 130;
    runner?.kill("SIGTERM");
  };
  process.once("SIGINT", interrupt);
  process.once("SIGTERM", interrupt);
  try {
    runner = spawn(
      "tart",
      ["run", "--no-graphics", "--no-clipboard", "--no-audio", "--no-usb-accessories", "--net-host", vm],
      {
        stdio: "inherit",
        env: { ...process.env, TART_NO_AUTO_PRUNE: "1" },
      },
    );
    await waitForDesktop(guest, runner);
    return await run(guest, (paths) => transferToGuest(guest, vm, paths));
  } finally {
    process.off("SIGINT", interrupt);
    process.off("SIGTERM", interrupt);
    // When the synchronous tart stop command returns, Node may still need to reap the child process running tart run.
    // Wait for its exit event before deleting the clone identified by UUID. Otherwise, a test error may leave a zombie
    // process when the runtime shuts down.
    if (runner?.pid && runner.exitCode === null && runner.signalCode === null) {
      const closed = new Promise((resolve) => runner.once("close", resolve));
      try {
        tart(["stop", vm, "--timeout", "20"], { timeout: 30 * second });
      } catch (error) {
        console.error("Couldn't stop the test clone.", error.message);
        process.exitCode = 1;
        runner.kill("SIGKILL");
      }
      // Apply this fallback only to the child process started here. Leave the template, other clones, and the user's
      // sessions alone.
      const timeout = setTimeout(() => {
        console.error("The Tart process kept running after the clone stopped.");
        process.exitCode = 1;
        runner.kill("SIGKILL");
      }, 5 * second);
      try {
        await closed;
      } finally {
        clearTimeout(timeout);
      }
    }
    tart(["delete", vm]);
    console.log("Tart deleted test clone", vm);
  }
}
