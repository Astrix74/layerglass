// Checks upstream versions of the seven supported tools weekly, as described in
// docs/testing.md#when-a-tool-releases-a-new-version. Compares the latest version from each tool's official channel
// with the verified version in docs/tools/versions.json and flags differences for a review of the rules. The four
// channels are the npm registry, GitHub Releases, Homebrew casks, and manual checks for tools without a stable way to
// read versions. A channel failure leaves that tool's status unknown and lets the other checks continue. It doesn't
// establish that the tool is up to date. Versions with a prerelease component and releases marked as prereleases are
// excluded.
//
// The weekly .github/workflows/upstream.yml workflow uses the --json output to maintain a reminder issue. Running `node
// scripts/check-upstream.mjs` locally prints only the comparison table. The script uses only the Node standard library.
// Outgoing requests use a generic User-Agent and include no repository name, username, or email address.
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * The generic User-Agent for outgoing requests. Repository conventions exclude identifying details such as repository
 * names and usernames.
 */
export const USER_AGENT = "upstream-version-check";

/**
 * The timeout in milliseconds for one channel request. A timeout counts as a channel failure without blocking other
 * tools.
 */
const REQUEST_TIMEOUT_MS = 15_000;

/**
 * The number of GitHub releases to fetch per request. The most recent batch is large enough to cover a burst of
 * prereleases.
 */
const GITHUB_RELEASE_PAGE_SIZE = 30;

/**
 * Recognizes both semantic and calendar versions such as 2026.12.19. Parses prerelease and build components in their
 * standard semver positions.
 */
const VERSION_PATTERN =
  /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;

/** The wording for each status in the table column that indicates whether another check is needed. */
const STATUS_TEXT = {
  same: "No (versions match)",
  different: "Yes (versions differ)",
  unverified: "Check manually (no verified version)",
  manual: "Check manually (no stable channel)",
  "channel-error": "Unknown (channel failed)",
};

/**
 * Parses a version string with an optional v prefix, prerelease component such as -canary.1, and build component such
 * as +build. Ignores the build metadata. Returns { major, minor, patch, prerelease }, with a null prerelease for a
 * stable version. Returns null if parsing fails.
 */
export function parseVersion(text) {
  const match = typeof text === "string" ? VERSION_PATTERN.exec(text.trim()) : null;
  if (match === null) return null;
  return {
    major: Number(match[1]),
    minor: Number(match[2]),
    patch: Number(match[3]),
    prerelease: match[4] ?? null,
  };
}

/**
 * Compares parsed versions numerically by major, minor, and patch. On a tie, a stable version ranks above a prerelease
 * under semver rules. Leaves prereleases unordered relative to one another because the caller needs only the latest
 * stable version.
 */
export function compareVersions(left, right) {
  for (const part of ["major", "minor", "patch"]) {
    if (left[part] !== right[part]) return left[part] - right[part];
  }
  if (left.prerelease === null) return right.prerelease === null ? 0 : 1;
  return right.prerelease === null ? -1 : 0;
}

/** Strips a leading v for direct comparison with the version in the registry. */
function normalizeVersion(text) {
  return text.trim().replace(/^v/, "");
}

/**
 * Requests a JSON endpoint. Network errors, timeouts, non-2xx responses, and invalid JSON all throw errors with
 * messages suitable for reporting channel failures.
 */
async function fetchJson(url, headers, fetchImpl) {
  let response;
  try {
    response = await fetchImpl(url, { headers, redirect: "follow", signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS) });
  } catch (cause) {
    throw new Error(`Request failed: ${cause instanceof Error ? cause.message : String(cause)}`);
  }
  if (!response.ok) {
    const hint = response.status === 403 || response.status === 429 ? " (possible rate limit)" : "";
    throw new Error(`HTTP ${response.status}${hint}`);
  }
  try {
    return await response.json();
  } catch (cause) {
    // Apply the same deadline to reading the body. Report timeouts separately from format errors to avoid misleading
    // anyone investigating a failure.
    throw new Error(
      cause?.name === "TimeoutError" ? "Timed out reading the response." : "The response is not valid JSON.",
    );
  }
}

/**
 * Fetches the stable version named by a package's latest tag in the npm registry. Queries only the tags endpoint
 * because the full record includes every past version. OpenClaw's record is already close to 30 MB and the request can
 * time out before the read finishes. The channel fails if the latest tag is missing, can't be parsed, or points to a
 * prerelease.
 */
async function npmLatestVersion(channel, fetchImpl) {
  const url = `https://registry.npmjs.org/-/package/${encodeURIComponent(channel.package)}/dist-tags`;
  const latest = (await fetchJson(url, { "user-agent": USER_AGENT }, fetchImpl))?.latest;
  if (typeof latest !== "string") throw new Error("The response lacks a latest tag. The format may have changed.");
  const parsed = parseVersion(latest);
  if (parsed === null) throw new Error(`Can't parse ${latest} as the version in the latest tag.`);
  if (parsed.prerelease !== null) throw new Error(`The latest tag points to a prerelease (${latest}).`);
  return normalizeVersion(latest);
}

/**
 * Finds the latest stable version on GitHub Releases. Skips releases marked as prereleases and tags with a prerelease
 * component. An unrecognized version on the newest candidate counts as a channel failure so an unknown result can't be
 * mistaken for an up-to-date tool.
 */
async function githubLatestVersion(channel, fetchImpl) {
  const url = `https://api.github.com/repos/${channel.repository}/releases?per_page=${GITHUB_RELEASE_PAGE_SIZE}`;
  const body = await fetchJson(url, { "user-agent": USER_AGENT, accept: "application/vnd.github+json" }, fetchImpl);
  if (!Array.isArray(body)) throw new Error("Expected a list of releases. The response format may have changed.");
  for (const release of body) {
    if (release?.prerelease === true) continue;
    const raw = typeof release?.tag_name === "string" && release.tag_name !== "" ? release.tag_name : release?.name;
    const parsed = parseVersion(raw);
    if (parsed === null)
      throw new Error(`Unrecognized version for the latest stable release: ${JSON.stringify(raw) ?? "missing"}`);
    if (parsed.prerelease !== null) continue;
    return normalizeVersion(raw);
  }
  throw new Error("All recent releases are prereleases.");
}

/**
 * Fetches the current Homebrew cask version. Uses only the part before the comma because a build number may follow it.
 * A prerelease or unrecognized version counts as a channel failure so an unknown result can't be mistaken for an
 * up-to-date tool.
 */
async function homebrewCaskVersion(channel, fetchImpl) {
  const url = `https://formulae.brew.sh/api/cask/${encodeURIComponent(channel.cask)}.json`;
  const body = await fetchJson(url, { "user-agent": USER_AGENT }, fetchImpl);
  if (typeof body?.version !== "string")
    throw new Error("The response lacks a version field. The format may have changed.");
  const text = body.version.split(",")[0];
  const parsed = parseVersion(text);
  if (parsed === null || parsed.prerelease !== null)
    throw new Error(`Expected a stable cask version. Got ${body.version}.`);
  return normalizeVersion(text);
}

/**
 * Queries one tool's registered channel for its latest version. Manual checks send no request. Returns { latest,
 * failure }. On success, `failure` is null and `latest` is the latest stable version or null for manual checks. On
 * failure, `latest` is null and `failure` explains why.
 */
async function queryChannel(tool, fetchImpl) {
  try {
    if (tool.channel.type === "npm") return { latest: await npmLatestVersion(tool.channel, fetchImpl), failure: null };
    if (tool.channel.type === "github-releases") {
      return { latest: await githubLatestVersion(tool.channel, fetchImpl), failure: null };
    }
    if (tool.channel.type === "homebrew-cask") {
      return { latest: await homebrewCaskVersion(tool.channel, fetchImpl), failure: null };
    }
    if (tool.channel.type === "manual") return { latest: null, failure: null };
    throw new Error(`Unsupported channel type: ${tool.channel.type}`);
  } catch (cause) {
    return { latest: null, failure: cause instanceof Error ? cause.message : String(cause) };
  }
}

/**
 * Determines a tool's status from the channel result and registered version and formats one row for the table and issue
 * body.
 */
function buildRow(tool, outcome) {
  let status;
  let detail = null;
  if (outcome.failure !== null) {
    status = "channel-error";
    detail = outcome.failure;
  } else if (tool.channel.type === "manual") {
    status = "manual";
    detail = tool.channel.note;
  } else if (tool.verifiedVersion === null) {
    status = "unverified";
    detail = tool.notes;
  } else if (normalizeVersion(outcome.latest) === normalizeVersion(tool.verifiedVersion)) {
    status = "same";
  } else {
    status = "different";
  }
  return {
    id: tool.id,
    name: tool.name,
    verifiedVersion: tool.verifiedVersion,
    verifiedAt: tool.verifiedAt,
    latestVersion: outcome.latest,
    status,
    verdict: STATUS_TEXT[status],
    detail,
  };
}

/**
 * Statuses that need an explanation but don't count as version differences include channel failures, manual checks, and
 * missing verified versions.
 */
function explanatoryRows(rows) {
  return rows.filter((row) => row.status === "channel-error" || row.status === "manual" || row.status === "unverified");
}

/**
 * Tallies the results in a final line so maintainers can see at a glance whether anything needs attention this week.
 */
function summarize(rows) {
  const count = (status) => rows.filter((row) => row.status === status).length;
  return `Rechecks needed: ${count("different")}. Channel failures: ${count("channel-error")}. Manual checks needed: ${
    count("unverified") + count("manual")
  }. Matching versions: ${count("same")}.`;
}

/** Counts double-width characters, including Chinese characters, as two terminal columns for table alignment. */
function displayWidth(text) {
  const wide = /[\u1100-\u115F\u2E80-\u9FFF\uAC00-\uD7AF\uF900-\uFAFF\uFF00-\uFF60]/;
  return [...text].reduce((total, char) => total + (wide.test(char) ? 2 : 1), 0);
}

/** Pads the text on the right with spaces to the requested display width. */
function padDisplay(text, width) {
  return text + " ".repeat(Math.max(0, width - displayWidth(text)));
}

/** Renders the terminal comparison table with its header, result rows, notes, and summary. */
export function renderTable(result) {
  const header = ["Tool", "Verified version", "Latest version", "Recheck needed?"];
  const rows = result.tools.map((row) => [
    row.name,
    row.verifiedVersion ?? "Not recorded",
    row.latestVersion ?? "—",
    row.verdict,
  ]);
  // Size each column to the widest displayed value, including its header. Leave two spaces between columns.
  const lines = [header, ...rows];
  const columnWidths = header.map((_, index) => Math.max(...lines.map((cells) => displayWidth(cells[index]))));
  const table = lines.map((cells) => cells.map((cell, index) => padDisplay(cell, columnWidths[index])).join("  "));
  const notes = explanatoryRows(result.tools).map((row) => `${row.name}: ${row.detail}`);
  return [table.join("\n"), notes.length > 0 ? `\n${notes.join("\n")}` : "", `\n${summarize(result.tools)}`].join("\n");
}

/** Renders the Markdown report for the GitHub issue and run summary. */
export function renderMarkdown(result) {
  const table = [
    "| Tool | Verified version | Latest version | Recheck needed? |",
    "| --- | --- | --- | --- |",
    ...result.tools.map(
      (row) =>
        `| ${row.name} | ${row.verifiedVersion ?? "Not recorded"} | ${row.latestVersion ?? "—"} | ${row.verdict} |`,
    ),
  ].join("\n");
  const notes = explanatoryRows(result.tools).map((row) => `- ${row.name}: ${row.detail}`);
  return [
    `## Upstream tool versions (${result.generatedAt})`,
    "",
    table,
    "",
    ...(notes.length > 0 ? ["Notes", "", ...notes, ""] : []),
    `> ${summarize(result.tools)} For each version difference, recheck the rules for that tool. Update the version and date in docs/tools/versions.json, then close this issue. Generated by scripts/check-upstream.mjs.`,
  ].join("\n");
}

/**
 * Checks all tools concurrently. Failure for one tool leaves the others unaffected. Returns { generatedAt,
 * needsAttention, tools, tableText, markdown }. Only version differences and channel failures set `needsAttention` to
 * true. Manual checks and missing verified versions don't trigger separate reminders.
 */
export async function runCheck(registry, { fetchImpl = fetch, now = new Date() } = {}) {
  const tools = await Promise.all(
    registry.tools.map(async (tool) => buildRow(tool, await queryChannel(tool, fetchImpl))),
  );
  const needsAttention = tools.some((row) => row.status === "different" || row.status === "channel-error");
  const result = { generatedAt: now.toISOString(), needsAttention, tools };
  return { ...result, tableText: renderTable(result), markdown: renderMarkdown(result) };
}

/**
 * Parses and validates docs/tools/versions.json. Stops with an error on missing fields or incorrect types. A broken
 * registry is a configuration problem the check must expose. Continuing as if a channel had failed would hide it.
 */
export function readRegistry(text) {
  let parsed;
  try {
    parsed = JSON.parse(text);
  } catch (cause) {
    throw new Error(`Invalid JSON in versions.json: ${cause instanceof Error ? cause.message : String(cause)}`);
  }
  if (parsed === null || typeof parsed !== "object" || !Array.isArray(parsed.tools)) {
    throw new Error("versions.json must contain a tools array.");
  }
  parsed.tools.forEach((tool, index) => {
    const at = `Tool ${index + 1}${typeof tool?.id === "string" ? ` (${tool.id})` : ""}`;
    for (const [field, accept] of [
      ["id", (value) => typeof value === "string" && value !== ""],
      ["name", (value) => typeof value === "string" && value !== ""],
      ["verifiedVersion", (value) => value === null || (typeof value === "string" && value !== "")],
      ["verifiedAt", (value) => typeof value === "string" && value !== ""],
      ["evidence", (value) => Array.isArray(value) && value.every((item) => typeof item === "string")],
      ["notes", (value) => value === undefined || typeof value === "string"],
    ]) {
      if (tool === null || typeof tool !== "object" || !accept(tool[field])) {
        throw new Error(`${at} has a missing or invalid ${field} field.`);
      }
    }
    const channel = tool?.channel;
    if (channel === null || typeof channel !== "object") throw new Error(`${at} is missing the channel field.`);
    if (channel.type === "npm" && typeof channel.package !== "string") {
      throw new Error(`${at} is missing the package field for its npm channel.`);
    }
    if (channel.type === "github-releases" && typeof channel.repository !== "string") {
      throw new Error(`${at} is missing the repository field for its github-releases channel.`);
    }
    if (channel.type === "homebrew-cask" && typeof channel.cask !== "string") {
      throw new Error(`${at} is missing the cask field for its homebrew-cask channel.`);
    }
    if (channel.type === "manual" && typeof channel.note !== "string") {
      throw new Error(`${at} is missing the note field for its manual channel.`);
    }
    if (!["npm", "github-releases", "homebrew-cask", "manual"].includes(channel.type)) {
      throw new Error(`${at} has an unsupported channel type (${String(channel.type)}).`);
    }
  });
  return parsed;
}

/**
 * The command-line entry point reads the registry, runs the checks, and prints the comparison table. The --json <path>
 * option also saves machine-readable results for the workflow.
 */
async function main() {
  const args = process.argv.slice(2);
  const jsonIndex = args.indexOf("--json");
  const jsonPath = jsonIndex >= 0 ? args[jsonIndex + 1] : undefined;
  if (jsonIndex >= 0 && (typeof jsonPath !== "string" || jsonPath === "")) {
    console.error("Specify an output file path after --json.");
    process.exitCode = 2;
    return;
  }
  const registryPath = join(dirname(fileURLToPath(import.meta.url)), "..", "docs", "tools", "versions.json");
  const registry = readRegistry(readFileSync(registryPath, "utf8"));
  const result = await runCheck(registry);
  console.log(result.tableText);
  if (jsonPath !== undefined) {
    const { tableText, ...rest } = result;
    writeFileSync(jsonPath, `${JSON.stringify(rest, null, 2)}\n`, "utf8");
  }
}

if (import.meta.main) {
  await main();
}
