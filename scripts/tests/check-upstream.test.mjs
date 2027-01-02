// Tests the rules in scripts/check-upstream.mjs. Stubs every network request so no real channel is contacted. Covers
// six required cases including a new version, no new version, prereleases, channel failure, a changed response format,
// and a missing verified version. Also checks manual channels, request headers, and registry validation.
import assert from "node:assert/strict";
import { test } from "node:test";
import { compareVersions, parseVersion, readRegistry, runCheck, USER_AGENT } from "../check-upstream.mjs";

/**
 * Creates a fetch stub that returns predefined responses by URL and records the URL and headers of each request. An
 * unregistered URL indicates a test error.
 */
function fakeFetch(responses) {
  const calls = [];
  const impl = async (url, init = {}) => {
    const target = String(url);
    calls.push({ url: target, headers: init.headers ?? {} });
    const handler = responses.get(target);
    if (handler === undefined) throw new Error(`No mock response for ${target}`);
    const value = typeof handler === "function" ? handler() : handler;
    if (value instanceof Error) throw value;
    return value;
  };
  return { impl, calls };
}

/**
 * A stub response with a JSON parser, a status code, and success based on that code. The script reads only these three
 * properties.
 */
const jsonResponse = (body, status = 200) => ({
  ok: status >= 200 && status < 300,
  status,
  json: async () => body,
});

/** Creates a registry entry with a predictable channel and package name so the stub can match it by URL. */
function npmTool(id, verifiedVersion, notes) {
  return {
    id,
    name: id,
    verifiedVersion,
    verifiedAt: "2026-12-01",
    channel: { type: "npm", package: `fixture-${id}` },
    evidence: [],
    notes,
  };
}

const npmUrl = (name) => `https://registry.npmjs.org/-/package/${name}/dist-tags`;

const githubUrl = (repository) => `https://api.github.com/repos/${repository}/releases?per_page=30`;

const githubTool = (id, verifiedVersion, repository) => ({
  id,
  name: id,
  verifiedVersion,
  verifiedAt: "2026-12-01",
  channel: { type: "github-releases", repository },
  evidence: [],
  notes: null,
});

test("parses v prefixes, calendar versions and prereleases and rejects invalid versions", () => {
  assert.deepEqual(parseVersion("v2.6.7"), { major: 2, minor: 6, patch: 7, prerelease: null });
  assert.deepEqual(parseVersion("2026.12.19"), { major: 2026, minor: 12, patch: 19, prerelease: null });
  assert.equal(parseVersion("2.12.0-canary.20261224025742-024c2ec").prerelease, "canary.20261224025742-024c2ec");
  assert.equal(parseVersion("1.6.4+build.1").prerelease, null);
  assert.equal(parseVersion("latest"), null);
  assert.equal(parseVersion("2.6"), null);
  assert.equal(parseVersion(null), null);
});

test("compares version numbers numerically and ranks stable releases above matching prereleases", () => {
  assert.ok(compareVersions(parseVersion("10.0.0"), parseVersion("2.0.0")) > 0);
  assert.equal(compareVersions(parseVersion("2.6.7"), parseVersion("2.6.7")), 0);
  assert.ok(compareVersions(parseVersion("2.6.7"), parseVersion("2.6.7-beta.1")) > 0);
});

test("flags a new version for another check and marks it as needing attention", async () => {
  const responses = new Map([[npmUrl("fixture-claude"), jsonResponse({ latest: "2.1.358" })]]);
  const { impl } = fakeFetch(responses);
  const result = await runCheck({ tools: [npmTool("claude", "2.1.345")] }, { fetchImpl: impl });
  assert.equal(result.tools[0].status, "different");
  assert.equal(result.tools[0].latestVersion, "2.1.358");
  assert.match(result.tools[0].verdict, /Yes \(versions differ\)/);
  assert.ok(result.needsAttention);
});

test("requires no action when versions match", async () => {
  const responses = new Map([[npmUrl("fixture-opencode"), jsonResponse({ latest: "2.6.7" })]]);
  const { impl } = fakeFetch(responses);
  const result = await runCheck({ tools: [npmTool("opencode", "2.6.7")] }, { fetchImpl: impl });
  assert.equal(result.tools[0].status, "same");
  assert.equal(result.needsAttention, false);
});

test("reports a channel failure when the npm latest tag points to a prerelease", async () => {
  const { impl } = fakeFetch(new Map([[npmUrl("fixture-kimi"), jsonResponse({ latest: "2.12.0-beta.1" })]]));
  const result = await runCheck({ tools: [npmTool("kimi", "2.11.0")] }, { fetchImpl: impl });
  assert.equal(result.tools[0].status, "channel-error");
  assert.match(result.tools[0].detail, /prerelease/);
  assert.ok(result.needsAttention);
});

test("distinguishes a timeout while reading the response from a format error", async () => {
  const timedOut = {
    ok: true,
    status: 200,
    json: async () => {
      throw new DOMException("The operation was aborted due to timeout", "TimeoutError");
    },
  };
  const { impl } = fakeFetch(new Map([[npmUrl("fixture-openclaw"), timedOut]]));
  const result = await runCheck({ tools: [npmTool("openclaw", "2026.12.18")] }, { fetchImpl: impl });
  assert.equal(result.tools[0].status, "channel-error");
  assert.equal(result.tools[0].detail, "Timed out reading the response.");
});

test("skips GitHub prereleases by flag or tag and strips the v prefix", async () => {
  const responses = new Map([
    [
      githubUrl("example/cli"),
      jsonResponse([
        { tag_name: "1.7.0-beta.1", prerelease: true },
        { tag_name: "1.7.0-beta.2", prerelease: false },
        { tag_name: "v1.6.4", prerelease: false },
      ]),
    ],
  ]);
  const { impl } = fakeFetch(responses);
  const result = await runCheck({ tools: [githubTool("agy", "1.6.4", "example/cli")] }, { fetchImpl: impl });
  assert.equal(result.tools[0].latestVersion, "1.6.4");
  assert.equal(result.tools[0].status, "same");
});

test("reports a channel failure for an unrecognized version on the latest stable GitHub release", async () => {
  const responses = new Map([
    [githubUrl("example/cli"), jsonResponse([{ tag_name: "nightly-20261224", prerelease: false }])],
  ]);
  const { impl } = fakeFetch(responses);
  const result = await runCheck({ tools: [githubTool("agy", "1.6.4", "example/cli")] }, { fetchImpl: impl });
  assert.equal(result.tools[0].status, "channel-error");
  assert.match(result.tools[0].detail, /Unrecognized version/);
  assert.ok(result.needsAttention);
});

const caskUrl = (name) => `https://formulae.brew.sh/api/cask/${name}.json`;

/** Runs one check with a single cask response and returns the sole result row. */
async function checkCask(response) {
  const { impl } = fakeFetch(new Map([[caskUrl("zcode"), response]]));
  const tool = { ...npmTool("zcode", "4.2.0"), channel: { type: "homebrew-cask", cask: "zcode" } };
  return (await runCheck({ tools: [tool] }, { fetchImpl: impl })).tools[0];
}

test("reads the Homebrew cask version before the comma and flags differences", async () => {
  assert.equal((await checkCask(jsonResponse({ version: "4.2.0" }))).status, "same");
  const row = await checkCask(jsonResponse({ version: "4.2.1,5263520628080640" }));
  assert.equal(row.latestVersion, "4.2.1");
  assert.equal(row.status, "different");
});

test("reports a channel failure for failed cask requests and missing or unstable versions", async () => {
  for (const response of [
    jsonResponse({}, 404),
    jsonResponse({ token: "zcode" }),
    jsonResponse({ version: "latest" }),
    jsonResponse({ version: "4.3.0-beta.1" }),
  ]) {
    const row = await checkCask(response);
    assert.equal(row.status, "channel-error");
    assert.equal(row.latestVersion, null);
  }
});

test("reports a channel failure and continues checking the other tools", async () => {
  const responses = new Map([
    [npmUrl("fixture-claude"), jsonResponse({ error: "service unavailable" }, 500)],
    [npmUrl("fixture-opencode"), jsonResponse({ latest: "2.7.0" })],
  ]);
  const { impl } = fakeFetch(responses);
  const result = await runCheck(
    { tools: [npmTool("claude", "2.1.345"), npmTool("opencode", "2.6.7")] },
    { fetchImpl: impl, now: new Date("2026-12-28T03:17:00Z") },
  );
  assert.equal(result.tools[0].status, "channel-error");
  assert.match(result.tools[0].detail, /HTTP 500/);
  assert.match(result.tools[0].verdict, /channel failed/);
  assert.equal(result.tools[1].status, "different");
  assert.ok(result.needsAttention);
  assert.match(result.tableText, /HTTP 500/);
});

test("reports network errors as channel failures", async () => {
  const responses = new Map([[npmUrl("fixture-claude"), () => new Error("fetch failed")]]);
  const { impl } = fakeFetch(responses);
  const result = await runCheck({ tools: [npmTool("claude", "2.1.345")] }, { fetchImpl: impl });
  assert.equal(result.tools[0].status, "channel-error");
  assert.match(result.tools[0].detail, /Request failed: fetch failed/);
});

test("reports unexpected response formats as channel failures", async () => {
  const responses = new Map([
    [npmUrl("fixture-claude"), jsonResponse({ error: "moved" })],
    [githubUrl("example/cli"), jsonResponse({ message: "Not Found" }, 200)],
  ]);
  const { impl } = fakeFetch(responses);
  const result = await runCheck(
    { tools: [npmTool("claude", "2.1.345"), githubTool("agy", "1.6.4", "example/cli")] },
    { fetchImpl: impl },
  );
  assert.equal(result.tools[0].status, "channel-error");
  assert.match(result.tools[0].detail, /latest tag/);
  assert.equal(result.tools[1].status, "channel-error");
  assert.match(result.tools[1].detail, /list of releases/);
  assert.ok(result.needsAttention);
});

test("requests a manual check for a missing verified version without counting a difference", async () => {
  const responses = new Map([[npmUrl("fixture-kimi"), jsonResponse({ latest: "2.11.0" })]]);
  const { impl } = fakeFetch(responses);
  const result = await runCheck(
    { tools: [npmTool("kimi", null, "The evidence records only a source commit, with no version number.")] },
    { fetchImpl: impl },
  );
  assert.equal(result.tools[0].status, "unverified");
  assert.equal(result.tools[0].latestVersion, "2.11.0");
  assert.match(result.tools[0].verdict, /Check manually/);
  assert.equal(result.needsAttention, false);
  assert.match(result.tableText, /The evidence records only a source commit/);
});

test("skips requests for manual channels and asks for a manual check", async () => {
  const responses = new Map([[npmUrl("fixture-claude"), jsonResponse({ latest: "2.1.345" })]]);
  const { impl, calls } = fakeFetch(responses);
  const zcode = {
    id: "zcode",
    name: "ZCode",
    verifiedVersion: "4.2.0",
    verifiedAt: "2026-12-24",
    channel: {
      type: "manual",
      note: "Official releases vary in frequency and have no stable channel.",
      reference: ["https://example.com/download"],
    },
    evidence: [],
    notes: null,
  };
  const result = await runCheck({ tools: [zcode, npmTool("claude", "2.1.345")] }, { fetchImpl: impl });
  assert.equal(result.tools[0].status, "manual");
  assert.equal(result.tools[0].latestVersion, null);
  assert.match(result.tools[0].verdict, /Check manually/);
  assert.equal(result.tools[0].detail, "Official releases vary in frequency and have no stable channel.");
  assert.equal(result.needsAttention, false);
  assert.equal(calls.length, 1);
});

test("sends a generic User-Agent without identifying information", async () => {
  const responses = new Map([
    [npmUrl("fixture-claude"), jsonResponse({ latest: "2.1.345" })],
    [githubUrl("example/cli"), jsonResponse([{ tag_name: "1.6.4", prerelease: false }])],
  ]);
  const { impl, calls } = fakeFetch(responses);
  await runCheck(
    { tools: [npmTool("claude", "2.1.345"), githubTool("agy", "1.6.4", "example/cli")] },
    { fetchImpl: impl },
  );
  assert.equal(calls.length, 2);
  for (const call of calls) {
    assert.equal(call.headers["user-agent"], USER_AGENT);
    assert.equal(call.headers["user-agent"], "upstream-version-check");
    for (const value of Object.values(call.headers)) {
      assert.doesNotMatch(String(value), /layerglass|astrix74|github\.com\//i);
    }
  }
  const npmCall = calls.find((call) => call.url.startsWith("https://registry.npmjs.org/"));
  assert.deepEqual(Object.keys(npmCall.headers), ["user-agent"]);
});

test("includes every tool, the timestamp and next steps in the Markdown report", async () => {
  const responses = new Map([
    [npmUrl("fixture-claude"), jsonResponse({ latest: "2.1.358" })],
    [npmUrl("fixture-kimi"), jsonResponse({ latest: "2.11.0" })],
  ]);
  const { impl } = fakeFetch(responses);
  const result = await runCheck(
    { tools: [npmTool("claude", "2.1.345"), npmTool("kimi", null, "No version recorded")] },
    { fetchImpl: impl, now: new Date("2026-12-28T03:17:00Z") },
  );
  assert.match(result.markdown, /2026-12-28T03:17:00.000Z/);
  assert.match(result.markdown, /claude/);
  assert.match(result.markdown, /kimi/);
  assert.match(result.markdown, /2\.1\.345 \| 2\.1\.358/);
  assert.match(result.markdown, /No version recorded/);
  assert.match(result.markdown, /docs\/tools\/versions\.json/);
});

test("accepts complete registries and rejects malformed ones", () => {
  const wellFormed = JSON.stringify({
    tools: [
      {
        id: "claude-code",
        name: "Claude Code",
        verifiedVersion: "2.1.345",
        verifiedAt: "2026-12-23",
        channel: { type: "npm", package: "@anthropic-ai/claude-code" },
        evidence: ["docs/tools/claude-code.md"],
        notes: "Example note",
      },
    ],
  });
  assert.equal(readRegistry(wellFormed).tools.length, 1);
  for (const [text, pattern] of [
    ["{", /Invalid JSON/],
    ["{}", /tools array/],
    [
      JSON.stringify({
        tools: [{ id: "a", name: "A", verifiedVersion: "1.0.0", verifiedAt: "2026-01-01", evidence: [] }],
      }),
      /missing the channel field/,
    ],
    [
      JSON.stringify({
        tools: [
          {
            id: "a",
            name: "A",
            verifiedVersion: "1.0.0",
            verifiedAt: "2026-01-01",
            evidence: [],
            channel: { type: "gitlab" },
          },
        ],
      }),
      /unsupported channel type/,
    ],
    [
      JSON.stringify({
        tools: [
          {
            id: "a",
            name: "A",
            verifiedVersion: "1.0.0",
            verifiedAt: "2026-01-01",
            evidence: [],
            channel: { type: "npm" },
          },
        ],
      }),
      /missing the package field/,
    ],
    [
      JSON.stringify({
        tools: [
          {
            id: "a",
            name: "A",
            verifiedVersion: 7,
            verifiedAt: "2026-01-01",
            evidence: [],
            channel: { type: "npm", package: "p" },
          },
        ],
      }),
      /verifiedVersion/,
    ],
  ]) {
    assert.throws(() => readRegistry(text), pattern, text);
  }
});
