import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const ci = readFileSync(new URL("../../.github/workflows/ci.yml", import.meta.url), "utf8");

function step(job) {
  const block = ci.split(`\n  ${job}:\n`)[1].split("run: |\n")[1];
  return block.split(/\n(?= {0,9}\S)/)[0].replace(/^ {10}/gm, "");
}

test("selects CI platforms by file and allows only unselected platforms to skip checks", (t) => {
  const home = mkdtempSync(join(tmpdir(), "layerglass-ci-"));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const run = (script, env) =>
    spawnSync("bash", ["-eo", "pipefail", "-c", script], {
      cwd: home,
      encoding: "utf8",
      env: { HOME: home, PATH: process.env.PATH, ...env },
    });
  for (const [path, macos, windows] of [
    ["scripts/sparkle.sh", true, false],
    ["scripts/core-swift.sh", true, false],
    ["scripts/swift-format.mjs", true, false],
    ["apps/macos/Layerglass/App/Test.swift", true, false],
    ["apps/windows/src/view.rs", false, true],
    ["docs/testing.md", false, false],
    ["", true, true],
  ]) {
    const output = join(home, "outputs");
    const paths = run(
      `git() { if [[ $1 == diff ]]; then [[ -n "$FILE" ]] && printf '%s\\0' "$FILE"; fi; }
 > "$GITHUB_OUTPUT"
 ${step("paths")}`,
      { RUNNER_TEMP: home, GITHUB_OUTPUT: output, BASE: "a".repeat(40), FILE: path },
    );
    assert.equal(paths.status, 0, paths.stderr);
    const outputs = Object.fromEntries(
      readFileSync(output, "utf8")
        .trim()
        .split("\n")
        .map((line) => line.split("=")),
    );
    assert.deepEqual(outputs, { macos: String(macos), windows: String(windows) }, path);
    const needs = {
      paths: { outputs, result: "success" },
      macos: { result: macos ? "success" : "skipped" },
      windows: { result: windows ? "success" : "skipped" },
    };
    const required = () => run(step("required"), { RESULTS: JSON.stringify(needs) });
    const result = required();
    assert.equal(result.status, 0, result.stderr);
    needs.macos.result = macos ? "skipped" : "failure";
    assert.equal(required().status, 1);
  }
});

test("selects Xcode 26.6 on both macOS images and lists the image and installed versions if missing", (t) => {
  const home = mkdtempSync(join(tmpdir(), "layerglass-xcode-"));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const workflow = readFileSync(new URL("../../.github/workflows/macos-app.yml", import.meta.url), "utf8");
  const command = workflow.match(/- run: (.*select-mac-xcode.*)/)[1];
  assert.ok(workflow.indexOf(command) < workflow.indexOf("pnpm lint:swift"));
  const output = join(home, "env");
  writeFileSync(
    join(home, "xcodebuild"),
    `#!/bin/sh
case "$DEVELOPER_DIR" in
 *Xcode_old.app*) echo "Xcode 26.5" ;;
 *Xcode_target.app*) echo "Xcode 26.6.1" ;;
 *) echo "Xcode 26.60" ;;
esac
echo "Build version Test"
`,
    { mode: 0o755 },
  );
  for (const arch of ["ARM64", "X64"]) {
    const apps = join(home, arch);
    const run = () => {
      writeFileSync(output, "");
      return spawnSync("bash", ["-ec", command.replace("/Applications", apps)], {
        encoding: "utf8",
        env: {
          PATH: `${home}:/usr/bin:/bin`,
          HOME: home,
          GITHUB_ENV: output,
          ImageOS: "macos26",
          ImageVersion: "test",
          RUNNER_ARCH: arch,
        },
      });
    };
    for (const version of ["none", "26.5"]) {
      if (version === "26.5")
        for (const name of ["old", "other"])
          mkdirSync(join(apps, `Xcode_${name}.app/Contents/Developer`), { recursive: true });
      const result = run();
      assert.equal(result.status, 1);
      for (const text of ["26.6", "macos26", arch, version]) assert.ok(result.stderr.includes(text), result.stderr);
      assert.equal(readFileSync(output, "utf8"), "");
    }
    const developer = join(apps, "Xcode_target.app/Contents/Developer");
    mkdirSync(developer, { recursive: true });
    const result = run();
    assert.equal(result.status, 0, result.stderr);
    assert.equal(readFileSync(output, "utf8").trim(), `DEVELOPER_DIR=${developer}`);
  }
});
