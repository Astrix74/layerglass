// Checks that the official sentence behind each description in the kind catalog `catalog/<tool>/kinds.json` still
// appears on its source page. The catalog stores only the sentence's word count and digest.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { linkedPage } from "./pages.mjs";
import { digest, words } from "./texts.mjs";

/** The word count and digest that represent an official sentence in the catalog. */
export function sourceOf(sentence) {
  const list = words(sentence);
  return { words: list.length, digest: digest(list) };
}

/** Both kind descriptions and verification instructions require checks against the original sentences. */
function sentences({ facts, verify }) {
  return verify ? [...facts, verify] : facts;
}

/** Lists each English page used by the kind catalog once. Fills in the language segment from the tool's catalog. */
export function sourcePages(table) {
  return [...new Set(table.kinds.flatMap(sentences).map(({ link }) => pageOf(table, link)))];
}

/** The English page linked from the description, without the section anchor. */
function pageOf(table, link) {
  return (link.split("#")[0] ?? link).replace("{lang}", table.lang?.en ?? "");
}

/**
 * Finds descriptions whose original sentences no longer appear on the page. The `pages` map pairs each URL from
 * `sourcePages` with its Markdown. The check computes a digest for each consecutive sequence of the same number of
 * words. A single match means the sentence is still present.
 */
export function staleFacts(table, pages) {
  const texts = new Map([...pages].map(([url, md]) => [url, words(md)]));
  const holds = ({ link, source }) => {
    const page = texts.get(pageOf(table, link)) ?? [];
    for (let at = 0; at + source.words <= page.length; at++) {
      if (digest(page.slice(at, at + source.words)) === source.digest) return true;
    }
    return false;
  };
  return table.kinds.flatMap((row) =>
    sentences(row)
      .filter((fact) => !holds(fact))
      .map((fact) => ({ kind: row.kind, fact })),
  );
}

/** English documentation roots. Offline copies preserve paths relative to these directories. */
const roots = {
  opencode: "https://opencode.ai/docs/",
  antigravity: "https://antigravity.google/docs/",
  openclaw: "https://docs.openclaw.ai/",
  kimi: "https://moonshotai.github.io/kimi-code/en/",
  zcode: "https://zcode.z.ai/en/docs/",
};
const FETCH_MS = 30_000;

/**
 * Reads the source page for a description. ZCode offers only HTML. The other sites provide Markdown with the same name.
 */
async function kindPage(from, tool, url) {
  if (tool === "claude-code" || tool === "codex") return linkedPage(from, url);
  const root = roots[tool];
  if (!root || !url.startsWith(root)) throw new Error(`${tool}: unexpected docs URL ${url}`);
  const name = url
    .slice(root.length)
    .split("?")[0]
    .replace(/(\/|\.html)$/, "");
  const html = tool === "zcode";
  const file = name + (html ? ".html" : ".md");
  let text;
  if (from) {
    text = readFileSync(join(from, tool, file), "utf8");
  } else {
    const target = html ? url : root + file;
    const response = await fetch(target, { signal: AbortSignal.timeout(FETCH_MS) });
    if (!response.ok) throw new Error(`${target}: HTTP ${response.status}`);
    text = await response.text();
  }
  return html ? text.replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, " ").replace(/<[^>]*>/g, " ") : text;
}

/** Fetches pages from each site one at a time to avoid too many concurrent requests. */
export async function checkKinds(from, tool, table) {
  const pages = new Map();
  for (const url of sourcePages(table)) pages.set(url, await kindPage(from, tool, url));
  return staleFacts(table, pages);
}
