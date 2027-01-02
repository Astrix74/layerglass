// After the weekly check, writes the results to the run summary and maintains the same reminder issue created by the
// bot.
import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";

const title = "Review upstream tool versions";
const marker = "<!-- layerglass:upstream-versions -->";
const author = "github-actions[bot]";

/**
 * Recognizes only reminders created by the bot and carrying the dedicated marker. A maintainer must verify the ID and
 * author of an older reminder first.
 */
function findReminder() {
  let issues;
  try {
    const query = `repos/{owner}/{repo}/issues?state=open&creator=${encodeURIComponent(author)}&per_page=100`;
    const pages = execFileSync("gh", ["api", "--paginate", "--slurp", query], { encoding: "utf8" });
    issues = JSON.parse(pages)
      .flat()
      .filter((issue) => !issue.pull_request && issue.user?.login === author && issue.title === title);
  } catch {
    throw new Error("The upstream reminder query failed. Check the run log.");
  }
  const matches = issues.filter((issue) => issue.body?.startsWith(marker));
  if (matches.length > 1) throw new Error("Found multiple marked reminders. Merge the duplicate issues first.");
  if (!matches.length && issues.length) {
    const numbers = issues.map((issue) => `#${issue.number}`).join(", ");
    throw new Error(
      `Verify the author and number of each bot issue with this title (${numbers}). Add \`${marker}\` at the start of the issue body to keep that reminder.`,
    );
  }
  return matches[0]?.number;
}

/** Closes the original reminder once the problems are resolved, preserving its discussion. */
function update({ markdown, needsAttention }) {
  const number = findReminder();
  if (needsAttention) {
    const action = number ? ["edit", String(number)] : ["create", "--title", title];
    execFileSync("gh", ["issue", ...action, "--body", `${marker}\n\n${markdown}`], { stdio: "inherit" });
  } else if (number) {
    execFileSync(
      "gh",
      [
        "issue",
        "close",
        String(number),
        "--comment",
        "Closing automatically now that all version differences and channel failures are resolved.",
      ],
      {
        stdio: "inherit",
      },
    );
  }
}

const report = JSON.parse(readFileSync(process.argv[2], "utf8"));
const summary = process.env.GITHUB_STEP_SUMMARY;
appendFileSync(summary, `${report.markdown}\n`);
try {
  update(report);
} catch (error) {
  appendFileSync(summary, `\nCould not update the reminder. ${error.message}\n`);
  process.exitCode = 1;
}
