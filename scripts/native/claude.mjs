// Runs Claude Code on fictional instruction files and compares the order it reads them in with the order shown on the
// project page.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  realpathSync,
  rmSync,
  symlinkSync,
} from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join } from "node:path";

import { fixture, offline } from "./sandbox.mjs";

/**
 * Selects the CLI from the official installer's local versions directory. The fictional project contains only test
 * data. Native events and Swift output are compared using the same criteria.
 */
export function compareClaude(program, system, approved) {
  const entry = readlinkSync(join(homedir(), ".local/bin/claude"));
  const version = basename(entry);
  assert.equal(dirname(entry), join(homedir(), ".local/share/claude/versions"));
  const native = realpathSync(entry);
  assert.match(version, /^2\.1\.\d+$/);
  const root = mkdtempSync("/private/tmp/layerglass-instructions-");
  try {
    const { home, project, put, page } = fixture(root, program, system);
    const temp = join(root, "temp");
    mkdirSync(temp);
    put(".claude/CLAUDE.md", "Personal\n@~/personal.md\n");
    put("personal.md", "Personal import");
    put("external.md", "Outside working directory");
    put("repo/.claude/rules/.hidden.md", "Hidden");
    put("repo/.claude/rules/.nested/all.md", '---\npaths: ["**"]\n---\nAlways');
    put("repo/.claude/rules/when.md", '---\npaths: ["src/**"]\n---\nLater');
    put("repo/app/.claude/rules/direct.md", "Project");
    put("repo/app/CLAUDE.md", "@skip.md\n@AGENTS.md\n@~/external.md\n");
    put("repo/app/AGENTS.md", "Shared");
    symlinkSync("AGENTS.md", join(project, "skip.md"));
    put(
      ".claude.json",
      JSON.stringify({
        hasCompletedOnboarding: true,
        projects: {
          [project]: {
            hasTrustDialogAccepted: true,
            lastSessionId: "sample",
            hasClaudeMdExternalIncludesApproved: approved,
          },
        },
      }),
    );
    // Native events arrive asynchronously. SessionStart briefly keeps the recording window open before init-only
    // finishes. Fail if there's no evidence.
    const hook = (command) => [{ hooks: [{ type: "command", command }] }];
    put(
      ".claude/settings.json",
      JSON.stringify({
        autoMemoryEnabled: false,
        claudeMdExcludes: ["**/skip.md"],
        hooks: {
          SessionStart: hook("/bin/sleep 1"),
          InstructionsLoaded: hook(`/bin/cat > ${root}/event-$$.json`),
        },
      }),
    );
    // The scanner selects a version from installation records. Use only a placeholder file in the test HOME, with no
    // link to the real directory.
    put(`.local/share/claude/versions/${version}`, "");
    mkdirSync(join(home, ".local/bin"));
    symlinkSync(`../share/claude/versions/${version}`, join(home, ".local/bin/claude"));
    const actual = page("--instructions", approved === undefined ? "missing" : String(approved));
    execFileSync(
      "/usr/bin/sandbox-exec",
      [
        "-p",
        offline(root, native),
        native,
        "--init-only",
        "--strict-mcp-config",
        "--setting-sources",
        "user,project,local",
      ],
      {
        cwd: project,
        timeout: 20000,
        stdio: "ignore",
        env: {
          HOME: home,
          USER: "fixture",
          TMPDIR: temp,
          CLAUDE_CODE_TMPDIR: temp,
          PATH: "/usr/bin:/bin:/usr/sbin:/sbin",
          LANG: "en_US.UTF-8",
          SHELL: "/bin/sh",
          CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
          DISABLE_AUTOUPDATER: "1",
        },
      },
    );
    const events = readdirSync(root)
      .filter((name) => /^event-\d+\.json$/.test(name))
      .map((name) => {
        const event = JSON.parse(readFileSync(join(root, name), "utf8"));
        assert.equal(event.hook_event_name, "InstructionsLoaded");
        assert.ok(event.file_path.startsWith(`${home}/`));
        return `${event.load_reason} ~${event.file_path.slice(home.length)}`;
      })
      .sort();
    // Fix the expected set in advance so the scanner and observer can't appear to agree by missing the same files.
    assert.deepEqual(
      events,
      [
        "session_start ~/.claude/CLAUDE.md",
        "session_start ~/repo/.claude/rules/.hidden.md",
        "session_start ~/repo/.claude/rules/.nested/all.md",
        "session_start ~/repo/app/.claude/rules/direct.md",
        "session_start ~/repo/app/CLAUDE.md",
        "include ~/repo/app/AGENTS.md",
        "include ~/personal.md",
        ...(approved ? ["include ~/external.md"] : []),
      ].sort(),
    );
    assert.deepEqual(actual, events);
    console.log(
      `Claude Code ${version} matches the project page. External includes approved: ${approved}. Checked ${events.length} InstructionsLoaded ${events.length === 1 ? "event" : "events"}.`,
    );
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}
