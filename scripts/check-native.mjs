// Rechecks the fictional configurations in crates/layerglass-core/tests/native_checks/ with locally installed copies of
// Kimi Code, OpenCode, ZCode, OpenClaw, and Antigravity CLI. Lists configurations whose results have changed. With
// --update, writes the new results and versions back to the records.
//
// Requires macOS and sandbox-exec. Set OPENCLAW_MJS to the absolute path of the local openclaw.mjs, then run pnpm
// check:native kimi opencode zcode antigravity "openclaw=$OPENCLAW_MJS". To check just one tool, run a command such as
// pnpm check:native kimi.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { sandboxed, TOOLS } from "./native/configurations.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));
const folder = "crates/layerglass-core/tests/native_checks";
/** The number of configurations to check concurrently. */
const PARALLEL = 4;

/** Parses command-line arguments into the tools to check, their executable paths, and whether to write results back. */
export function parseArguments(args) {
  const update = args.includes("--update");
  const chosen = args
    .filter((arg) => arg !== "--update")
    .map((arg) => {
      const [key, ...path] = arg.split("=");
      const tool = Object.hasOwn(TOOLS, key) ? TOOLS[key] : undefined;
      if (!tool) throw new Error(`Unknown tool ${arg}. Choose from ${Object.keys(TOOLS).join(", ")}.`);
      const program = path.join("=") || tool.program;
      if (!program) throw new Error(`${tool.name} has no default installation path. Specify ${key}=<path>.`);
      return { key, tool, program };
    });
  if (!chosen.length) throw new Error(`Specify a tool to check. Choose from ${Object.keys(TOOLS).join(", ")}.`);
  return { chosen, update };
}

/** Formats the record file with one configuration per line so differences are easy to see. */
export function written({ cases, ...head }) {
  const lines = cases.map((item) => JSON.stringify(item)).join(",\n");
  return `${JSON.stringify(head).slice(0, -1)},"cases":[\n${lines}\n]}`;
}

/**
 * Checks every configuration for one tool and returns the configurations with changed results and the program version.
 */
async function check(tool, program, cases) {
  const version = await sandboxed(tool, program, (run) => tool.version(run, program));
  const changed = [];
  const waiting = [...cases];
  const work = async () => {
    for (let item = waiting.shift(); item; item = waiting.shift()) {
      const accepted = await sandboxed(tool, program, (run, put) =>
        tool.accepts(run, put, item.config, item.files),
      ).catch((error) => {
        throw new Error(`${tool.name} returned no result for ${item.config}.\n${error.message}`);
      });
      if (accepted !== item.accepted) changed.push({ item, accepted });
    }
  };
  await Promise.all(Array.from({ length: PARALLEL }, work));
  return { version, changed };
}

if (import.meta.main) {
  const { chosen, update } = parseArguments(process.argv.slice(2));
  let differences = 0;
  for (const { key, tool, program } of chosen) {
    if (!existsSync(program)) throw new Error(`Can't find ${tool.name} at ${program}.`);
    const file = join(root, folder, `${key}.json`);
    const recorded = JSON.parse(readFileSync(file, "utf8"));
    const { version, changed } = await check(tool, realpathSync(program), recorded.cases);
    console.log(
      `Checking ${recorded.cases.length} ${recorded.cases.length === 1 ? "configuration" : "configurations"} with ${tool.name} ${version} against results from ${recorded.program}.`,
    );
    for (const { item, accepted } of changed) {
      const text = [item.config, item.files].filter((part) => part !== undefined);
      console.log(
        `  Now ${accepted ? "accepted" : "rejected"}: ${text.map((part) => JSON.stringify(part)).join(", referenced files: ")}`,
      );
      item.accepted = accepted;
    }
    differences += changed.length;
    if (!update) continue;
    recorded.program = `${tool.name} ${version}`;
    writeFileSync(file, written(recorded));
    execFileSync("pnpm", ["exec", "biome", "format", "--write", file], { cwd: root, stdio: "ignore" });
  }
  if (update) console.log("Updated the records. Run `cargo test -p layerglass-core --test file_tool native_checks::`.");
  else if (differences) {
    console.log(
      `Results changed for ${differences} ${differences === 1 ? "configuration" : "configurations"}. Check the rules, then rerun with --update to save the results.`,
    );
    process.exitCode = 1;
  } else console.log("All results match the records.");
}
