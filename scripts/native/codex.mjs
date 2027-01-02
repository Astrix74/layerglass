// Runs Codex on fictional settings and compares the results with those on the project page.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { createInterface } from "node:readline";

import { REFUSALS } from "./codex-refusals.mjs";
import { fixture, offline } from "./sandbox.mjs";

/** The CLI bundled with the desktop app. */
const BUNDLED = "/Applications/ChatGPT.app/Contents/Resources/codex-cli";

/**
 * The program to compare and its version. Uses the desktop app's CLI when `bundled` is true and the Homebrew
 * installation otherwise.
 */
function locate(bundled) {
  if (bundled) {
    const { version } = JSON.parse(readFileSync(join(BUNDLED, "codex-package.json"), "utf8"));
    return { native: realpathSync(join(BUNDLED, "bin/codex")), version };
  }
  const link = ["/opt/homebrew", "/usr/local"].find((prefix) => existsSync(join(prefix, "bin/codex")));
  assert.ok(link, "Can't find the Codex CLI installed by Homebrew.");
  const native = realpathSync(join(link, "bin/codex"));
  const version = basename(dirname(dirname(native)));
  assert.match(version, /^\d+\.\d+\.\d+$/);
  assert.equal(native, join(link, "Caskroom/codex", version, "bin/codex"));
  return { native, version };
}

/**
 * Sends a single config/read request over stdio and returns the merged settings. Waits for the response before closing
 * input so the CLI can't exit early. Returns `undefined` if Codex warns that it is using defaults or if it exits with
 * status 1 before replying to `initialize`.
 */
async function readCodex(root, native, version, home, project) {
  const child = spawn(
    "/usr/bin/sandbox-exec",
    ["-p", offline(root, native), native, "app-server", "--listen", "stdio://"],
    {
      cwd: project,
      timeout: 20000,
      killSignal: "SIGKILL",
      stdio: ["pipe", "pipe", "ignore"],
      env: {
        HOME: home,
        CODEX_HOME: join(home, ".codex"),
        USER: "fixture",
        TMPDIR: root,
        SHELL: "/bin/sh",
        PATH: "/usr/bin:/bin:/usr/sbin:/sbin",
        LANG: "en_US.UTF-8",
      },
    },
  );
  const closed = once(child, "close");
  const lines = createInterface({ input: child.stdout });
  const send = (message) => child.stdin.write(`${JSON.stringify(message)}\n`);
  // Report launch failures through the exit status and missing response.
  child.stdin.on("error", () => child.kill());
  let greeted = false;
  let refused = false;
  let reply;
  try {
    send({ id: 1, method: "initialize", params: { clientInfo: { name: "config_test", version: "1" } } });
    for await (const line of lines) {
      const message = JSON.parse(line);
      if (message.method === "configWarning") refused ||= /using defaults/.test(message.params.summary);
      if (message.id === 1) {
        assert.ok(message.result.userAgent.startsWith(`config_test/${version} `));
        greeted = true;
        send({ method: "initialized" });
        send({ id: 2, method: "config/read", params: { cwd: project, includeLayers: true } });
      } else if (message.id === 2) {
        reply = message;
        child.stdin.end();
      }
    }
  } finally {
    if (!reply) child.kill();
  }
  const [exit] = await closed;
  if (refused || (exit === 1 && !greeted)) return undefined;
  assert.equal(exit, 0, "The Codex comparison process exited with an error.");
  assert.ok(reply?.result, "Codex returned no config/read result.");
  return reply.result;
}

/** Checks the results of layered settings first, then checks which forms invalidate the entire configuration. */
export async function compareCodex(program, system, bundled) {
  const { native, version } = locate(bundled);
  await compareLayers(program, system, native, version);
  await compareRefusals(program, native, version);
}

/**
 * Checks whether Codex rejects each configuration and lists all discrepancies together at the end. Runs four checks at
 * a time to reduce the wait.
 */
async function compareRefusals(program, native, version) {
  const waiting = [...REFUSALS];
  const different = [];
  const worker = async () => {
    for (let sample = waiting.shift(); sample; sample = waiting.shift()) {
      const { personal, project, refused } = sample;
      const root = mkdtempSync("/private/tmp/layerglass-codex-");
      try {
        // Layerglass chooses rules for the installed version, which it reads from the Homebrew directory name.
        const system = join(root, "system");
        mkdirSync(join(system, "opt/homebrew/Caskroom/codex", version), { recursive: true });
        const files = fixture(root, program, system);
        const trust = `[projects."${files.repo}"]\ntrust_level = "trusted"\n`;
        files.put(".codex/config.toml", `${personal}\n${trust}`);
        files.put("repo/.git/HEAD", "ref: refs/heads/main\n");
        if (project !== undefined) files.put("repo/.codex/config.toml", `${project}\n`);
        const place = project === undefined ? files.home : files.repo;
        const real = await readCodex(root, native, version, files.home, place);
        const ours = files.page("--refused", project === undefined ? "personal" : "project");
        if ((real === undefined) !== refused || ours !== refused)
          different.push({ personal, project, codex: real === undefined, layerglass: ours });
      } finally {
        rmSync(root, { recursive: true, force: true });
      }
    }
  };
  // Even if one check fails, wait for the others to finish so they can remove their temporary directories.
  const finished = await Promise.allSettled(Array.from({ length: 4 }, worker));
  for (const { reason } of finished) if (reason) throw reason;
  assert.deepEqual(different, [], "Some results differ. A value of true means Codex rejects the entire configuration.");
  console.log(
    `Codex ${version} matches the diagnostics for ${REFUSALS.length} test ${REFUSALS.length === 1 ? "case" : "cases"}.`,
  );
}

/**
 * Checks which values take precedence across the personal, repository, and subdirectory layers and where they come
 * from. Checks trusted repositories and repositories that aren't trusted separately.
 */
async function compareLayers(program, system, native, version) {
  for (const trust of ["trusted", "untrusted"]) {
    const root = mkdtempSync("/private/tmp/layerglass-codex-");
    try {
      const { home, repo, project, put, page } = fixture(root, program, system);
      put(
        ".codex/config.toml",
        `model = "personal"
model_reasoning_effort = "low"
model_verbosity = "low"
[projects."${repo}"]
trust_level = "${trust}"
`,
      );
      put(
        ".codex/archived_sessions/rollout-one.jsonl",
        JSON.stringify({ type: "session_meta", payload: { cwd: project } }),
      );
      put("repo/.git/HEAD", "ref: refs/heads/main\n");
      put("repo/.codex/config.toml", 'model = "repo"\nmodel_reasoning_effort = "medium"\n');
      put("repo/app/.codex/config.toml", 'model = "child"\n');
      const actual = page("--settings");
      const personal = "~/.codex/config.toml";
      const trusted = trust === "trusted";
      const expected = {
        model: trusted ? ["child", "~/repo/app/.codex/config.toml"] : ["personal", personal],
        model_reasoning_effort: trusted ? ["medium", "~/repo/.codex/config.toml"] : ["low", personal],
        model_verbosity: ["low", personal],
      };
      const { config, origins, layers } = await readCodex(root, native, version, home, project);
      const projectLayers = layers.filter((layer) => layer.name.type === "project");
      assert.equal(projectLayers.length, 2);
      assert.ok(projectLayers.every((layer) => Boolean(layer.disabledReason) === !trusted));
      for (const [key, [value, source]] of Object.entries(expected)) {
        const origin = origins[key].name;
        const file = origin.type === "project" ? join(origin.dotCodexFolder, "config.toml") : origin.file;
        assert.equal(config[key], value, key);
        assert.equal(file, home + source.slice(1), key);
      }
      assert.deepEqual(actual, expected);
      console.log(
        `Codex ${version} (${trust}) matches the values and sources of all three settings on the project page.`,
      );
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
}
