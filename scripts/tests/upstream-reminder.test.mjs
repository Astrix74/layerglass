import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const title = "Review upstream tool versions";
const body = "<!-- layerglass:upstream-versions -->";
const bot = { number: 101, title, body, user: { login: "github-actions[bot]" } };
const human = { ...bot, number: 1, user: { login: "contributor" } };

function update(t, pages, needsAttention = true) {
  const home = mkdtempSync(join(tmpdir(), "layerglass-reminder-"));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const summary = join(home, "summary");
  const actions = join(home, "actions");
  writeFileSync(actions, "");
  writeFileSync(join(home, "upstream-results.json"), JSON.stringify({ markdown: "report", needsAttention }));
  writeFileSync(
    join(home, "gh"),
    `#!/bin/sh
case "$1 $2" in
 "issue list") echo 1 ;;
 "api "*)
  case "$*" in *--paginate*--slurp*) ;; *) exit 3 ;; esac
  [ "$PAGES" != null ] || exit 4
  printf '%s' "$PAGES" ;;
 *) printf '%s\\n' "$*" >> "$HOME/actions" ;;
esac
`,
    { mode: 0o755 },
  );
  const workflow = readFileSync(new URL("../../.github/workflows/upstream.yml", import.meta.url), "utf8");
  const script = workflow.split("run: ").at(-1).replace(/^\|\n/, "");
  const result = spawnSync("bash", ["-eo", "pipefail", "-c", script], {
    encoding: "utf8",
    env: {
      PATH: `${home}:${process.env.PATH}`,
      HOME: home,
      GITHUB_STEP_SUMMARY: summary,
      RUNNER_TEMP: home,
      PAGES: JSON.stringify(pages),
    },
  });
  return { ...result, actions: readFileSync(actions, "utf8"), summary: readFileSync(summary, "utf8") };
}

test("updates and closes a bot reminder on page two and ignores human issues and pull requests with the same title", (t) => {
  const pages = [[human, { ...bot, number: 2, pull_request: {} }, { ...bot, number: 3, title: "other" }], [bot]];
  const edited = update(t, pages);
  assert.equal(edited.status, 0, edited.stderr);
  assert.match(edited.actions, /^issue edit 101 /);
  assert.ok(edited.actions.includes(body));
  assert.match(update(t, pages, false).actions, /^issue close 101 /);
});
test("creates a marked reminder when only a human issue matches and writes nothing when checks pass", (t) => {
  const created = update(t, [[human]]);
  assert.match(created.actions, /^issue create /);
  assert.ok(created.actions.includes(body));
  assert.equal(update(t, [[human]], false).actions, "");
});
test("keeps the summary and leaves issues untouched if the query fails or multiple reminders match", (t) => {
  for (const pages of [null, [[bot], [{ ...bot, number: 102 }]]]) {
    const result = update(t, pages);
    assert.equal(result.status, 1);
    assert.equal(result.actions, "");
    assert.match(result.summary, /report/);
    assert.match(result.summary, /query failed|multiple/);
  }
});
test("requires maintainer confirmation for a matching bot issue without a marker", (t) => {
  const result = update(t, [[{ ...bot, body: "report" }]]);
  assert.equal(result.actions, "");
  assert.match(result.summary, /#101/);
});
