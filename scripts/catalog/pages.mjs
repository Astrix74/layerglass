// Reads material from official websites or a local directory when checking the catalog.

import { readFileSync } from "node:fs";
import { join } from "node:path";

/** The base URL for Claude Code documentation, followed by the language and page name. */
export const DOCS = "https://code.claude.com/docs";
/** The base URL for Codex documentation, followed by the page name. */
export const CODEX_DOCS = "https://learn.chatgpt.com/docs";
/**
 * The maximum wait per page in milliseconds. A request fails if the documentation site doesn't respond in time, so the
 * check can't hang indefinitely.
 */
const FETCH_MS = 30_000;

/** Fetches one page of Claude Code documentation. If a directory is supplied, reads `claude-code/<page>.md` from it. */
export function claudePage(from, name) {
  return from ? stored(from, "claude-code", name) : download(`${DOCS}/en/${name}.md`);
}

/** Fetches one page of Codex documentation. If a directory is supplied, reads `codex/<page>.md` from it. */
export function codexPage(from, name) {
  return from ? stored(from, "codex", name) : download(`${CODEX_DOCS}/${name}.md`);
}

/** Fetches the English page containing the target of a catalog link. */
export function linkedPage(from, url) {
  const claude = `${DOCS}/en/`;
  return url.startsWith(claude)
    ? claudePage(from, url.slice(claude.length))
    : codexPage(from, url.slice(CODEX_DOCS.length + 1));
}

/** Reads a saved page from a directory structure that mirrors the URL. */
function stored(from, tool, name) {
  return readFileSync(join(from, tool, `${name}.md`), "utf8");
}

/** Retries once after a connection reset within the original time limit for the page. */
async function download(url) {
  const options = { headers: { "User-Agent": "Mozilla/5.0" }, signal: AbortSignal.timeout(FETCH_MS) };
  for (let attempt = 0; ; attempt++) {
    try {
      const res = await fetch(url, options);
      if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
      return await res.text();
    } catch (error) {
      if (attempt || error.cause?.code !== "ECONNRESET") throw error;
    }
  }
}

/** Selects the source to check based on the version record. */
export function verifiedVersion(id) {
  const versions = JSON.parse(readFileSync(new URL("../../docs/tools/versions.json", import.meta.url), "utf8"));
  return versions.tools.find((tool) => tool.id === id).verifiedVersion;
}

/** Reads material stored in a directory for each tool with its original file extensions. */
export function toolPage(from, tool, name, url) {
  return from ? readFileSync(join(from, tool, name), "utf8") : download(url);
}
