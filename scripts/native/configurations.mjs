// Asks Kimi Code, OpenCode, ZCode, OpenClaw, and Antigravity CLI to decide for themselves whether a fictional
// configuration is usable. Each tool specifies where its program and configuration live and how to read the result from
// its output. All programs use a temporary home folder. The sandbox allows only loopback network traffic.
import { execFile, execFileSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { promisify } from "node:util";

import { offline } from "./sandbox.mjs";

/** Each OpenCode check needs a local port. Port numbers start here and increase with each check. */
let port = 45_900;

/**
 * Recent versions of OpenCode discard unknown or invalid values. Any value left in the resulting structure means
 * OpenCode accepted it, so each configuration tests only one form.
 */
export function hasValue(value) {
  return value !== null && typeof value === "object" ? Object.values(value).some(hasValue) : true;
}

/**
 * The five tools. The `program` field gives the default installation path. The `launch` function derives the launch
 * command and program directory from that path.
 */
export const TOOLS = {
  kimi: {
    name: "Kimi Code",
    program: join(homedir(), ".kimi-code/bin/kimi"),
    launch: (program) => ({ command: [program], folder: dirname(program) }),
    version: async (run) => (await run("--version")).match(/\d+\.\d+\.\d+/)[0],
    async accepts(run, put, config) {
      put(".kimi-code/config.toml", `${config}\n`);
      const output = await run("doctor", "config");
      if (output.includes("OK config.toml")) return true;
      if (output.includes("ERROR config.toml")) return false;
      throw new Error(output.slice(0, 200));
    },
  },
  opencode: {
    name: "OpenCode",
    program: join(homedir(), ".opencode/bin/opencode"),
    launch: (program) => ({ command: [program], folder: dirname(program) }),
    version: async (run) => (await run("--version")).match(/\d+\.\d+\.\d+/)[0],
    async accepts(run, put, config) {
      put(".config/opencode/opencode.json", config);
      // The command starts its own background service. Choose a different port to avoid connecting to the service
      // already in use.
      await run("service", "set", "port", String(port++));
      try {
        const layers = JSON.parse(await run("debug", "config"));
        return layers
          .filter((layer) => layer.type === "document" && layer.path?.endsWith("/opencode.json"))
          .some((layer) => hasValue(layer.info));
      } finally {
        await run("service", "stop");
      }
    },
  },
  zcode: {
    name: "ZCode",
    program: "/Applications/ZCode.app/Contents/Resources/glm/zcode.cjs",
    launch: (program) => ({ command: [realpathSync(process.execPath), program], folder: dirname(program) }),
    version: async (_, program) =>
      execFileSync(
        "/usr/bin/plutil",
        ["-extract", "CFBundleShortVersionString", "raw", join(dirname(program), "../../Info.plist")],
        { encoding: "utf8" },
      ).trim(),
    async accepts(run, put, config) {
      // The switch disables skills only when the entire configuration takes effect.
      const skill = put(".zcode/skills/marker/SKILL.md", "---\nname: marker\ndescription: example\n---\nbody\n");
      const data = JSON.parse(config);
      data.skill = { ...data.skill, [skill]: { enable: false } };
      put(".zcode/cli/config.json", JSON.stringify(data));
      const { skills } = JSON.parse(await run("skills", "list", "--json"));
      return !skills.some((item) => item.name === "marker");
    },
  },
  openclaw: {
    name: "OpenClaw",
    // Dependencies may be installed alongside the program.
    launch: (program) => ({ command: [realpathSync(process.execPath), program], folder: dirname(dirname(program)) }),
    version: async (_, program) => JSON.parse(readFileSync(join(dirname(program), "package.json"), "utf8")).version,
    async accepts(run, put, config, files = {}) {
      chmodSync(put(".openclaw/openclaw.json", config), 0o600);
      for (const [name, text] of Object.entries(files)) chmodSync(put(`.openclaw/${name}`, text), 0o600);
      const { valid } = JSON.parse(await run("config", "validate", "--json"));
      if (typeof valid !== "boolean") throw new Error("The tool returned no result.");
      return valid;
    },
  },
  antigravity: {
    name: "Antigravity CLI",
    program: join(homedir(), ".local/bin/agy"),
    launch: (program) => ({ command: [program], folder: dirname(program) }),
    version: async (run) => (await run("--version")).match(/\d+\.\d+\.\d+/)[0],
    async accepts(run, put, config) {
      put(".gemini/antigravity-cli/settings.json", config);
      // Listing agents requires no login. The log identifies invalid keys encountered while reading settings.
      const log = put("agy.log", "");
      await run("--log-file", log, "agents");
      const lines = readFileSync(log, "utf8");
      if (!lines.includes("CLI settings initialized")) throw new Error(lines.slice(0, 200));
      return !lines.includes("failed to load cli settings");
    },
  },
};

/**
 * Creates a temporary home folder and gives `use` helpers for running programs in the sandbox and writing files.
 * Removes the folder afterward and returns the result of `use`.
 */
export async function sandboxed(tool, program, use) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "layerglass-native-")));
  const home = join(root, "home");
  mkdirSync(home);
  const { command, folder } = tool.launch(program);
  const profile = offline(root, command[0], { folder, loopback: true });
  const run = async (...args) => {
    const options = {
      cwd: home,
      timeout: 60_000,
      killSignal: "SIGKILL",
      maxBuffer: 32 * 1024 * 1024,
      env: {
        HOME: home,
        USER: "fixture",
        TMPDIR: root,
        SHELL: "/bin/sh",
        PATH: `${dirname(command[0])}:/usr/bin:/bin`,
        LANG: "en_US.UTF-8",
        TERM: "dumb",
        NO_COLOR: "1",
      },
    };
    const started = promisify(execFile)("/usr/bin/sandbox-exec", ["-p", profile, ...command, ...args], options);
    started.child.stdin.end();
    // Some programs exit with a nonzero status on configuration errors. Their output still contains the result.
    const { stdout, stderr } = await started.catch((error) => {
      if (error.killed || error.stdout === undefined) throw error;
      return error;
    });
    return stdout || stderr;
  };
  const put = (name, text) => {
    const file = join(home, name);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, text);
    return file;
  };
  try {
    return await use(run, put);
  } finally {
    rmSync(root, { recursive: true, force: true, maxRetries: 3 });
  }
}
