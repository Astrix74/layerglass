// Compiles the actual Swift interface and calls it in a temporary home folder. Explicitly adding --claude or --codex
// enables an isolated comparison with the local tool. The --codex-app option uses Codex bundled with the ChatGPT
// desktop app instead. Runs separately from `pnpm check` and requires Xcode. Only the optional comparisons need the
// corresponding CLI. Comparisons cover only the specified synthetic inputs. Actual session behavior remains unknown.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { compareClaude } from "./native/claude.mjs";
import { compareCodex } from "./native/codex.mjs";

/**
 * Native comparisons run only when the developer explicitly selects a tool. They give the product no additional ability
 * to run commands or access the network.
 */
const args = process.argv.slice(2);
if (args.some((flag) => !["--claude", "--codex", "--codex-app"].includes(flag)))
  throw new Error("Only --claude, --codex and --codex-app are supported.");

/** Runs the build and Swift interface checks from the repository root to locate the current commit's source files. */
const root = fileURLToPath(new URL("../", import.meta.url));
/**
 * The temporary directory for this run's generated bindings, test program, and isolated configuration. They're removed
 * together after verification.
 */
const work = mkdtempSync(join(tmpdir(), "layerglass-swift-"));
/**
 * Runs a build or test with the command and arguments passed separately. Preserves output and exit errors. The caller
 * can supply a separate environment for the test program.
 */
const run = (command, args, options = {}) => execFileSync(command, args, { cwd: root, stdio: "inherit", ...options });

try {
  const build = join(work, "build");
  const swift = join(work, "swift");
  run("scripts/core-swift.sh", ["debug", build, swift]);
  const program = join(work, "check");
  const sources = readdirSync(swift).map((name) => join(swift, name));
  run("swiftc", [
    "-swift-version",
    "6",
    "-module-cache-path",
    join(work, "module-cache"),
    "-I",
    join(build, "include"),
    "-L",
    join(build, "lib"),
    "-llayerglass_app",
    // File watching uses FSEvents.
    "-framework",
    "CoreServices",
    ...sources,
    join(root, "apps/macos/Layerglass/Core/MountedVolumes.swift"),
    join(root, "apps/macos/Layerglass/Core/ToolIdentity.swift"),
    join(root, "crates/layerglass-app/tests/swift/mounted_volumes.swift"),
    join(root, "crates/layerglass-app/tests/swift/main.swift"),
    "-o",
    program,
  ]);
  // The home folder contains only one Claude Code file and one Codex folder. Nothing else from this Mac goes into it.
  const home = join(work, "home");
  mkdirSync(join(home, ".claude"), { recursive: true });
  mkdirSync(join(home, ".codex"), { recursive: true });
  writeFileSync(join(home, ".claude/CLAUDE.md"), "# Me\n\nAlways use rust here.\n");
  writeFileSync(join(home, ".codex/config.toml"), "");
  // The program reads from HOME and writes only to the directory passed to it. Both point to the same directory. An
  // empty system root also keeps it from reading this Mac's /Library and /etc.
  const system = join(work, "system");
  mkdirSync(system);
  run(program, [home], { env: { HOME: home, LAYERGLASS_TEST_SYSTEM_ROOT: system } });
  const codex = ["--codex", "--codex-app"].filter((flag) => args.includes(flag));
  for (const flag of codex) await compareCodex(program, system, flag === "--codex-app");
  if (!codex.length) console.log("Skipped the Codex settings comparison. Run pnpm check:swift --codex to include it.");
  if (args.includes("--claude")) {
    for (const approved of [undefined, false, true]) compareClaude(program, system, approved);
  } else console.log("Skipped the Claude Code instructions comparison. Run pnpm check:swift --claude to include it.");
} finally {
  rmSync(work, { recursive: true, force: true });
}
