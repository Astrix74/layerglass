// pnpm check:docs and CI check local links in the repository's documentation without reading the app's Markdown test
// fixtures.
import { execFileSync } from "node:child_process";
import { existsSync, lstatSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";

/** Checks public documentation and GitHub templates. Skips Markdown fixtures in Rust tests. */
function isDocument(path) {
  return (
    /^(?:[^/]+|docs\/.+|\.github\/PULL_REQUEST_TEMPLATE)\.md$/.test(path) ||
    /^\.github\/ISSUE_TEMPLATE\/[^/]+\.ya?ml$/.test(path) ||
    path === "LICENSE"
  );
}

/**
 * Excludes fenced examples. The closing fence must use the same character and be at least as long as the opening fence.
 */
function* prose(content) {
  let fence;
  for (const line of content.split(/\r?\n/)) {
    const marker = line.trimStart().match(/^(`{3,}|~{3,})(.*)$/);
    if (fence) {
      if (marker?.[1].startsWith(fence) && !marker[2].trim()) fence = undefined;
    } else if (marker) {
      fence = marker[1];
    } else {
      yield line;
    }
  }
}

// Inline links and images may include a title. Paths may contain one level of parentheses.
const inlineLink = /\[([^\]]*)\]\(\s*((?:[^\s()]|\([^\s()]*\))+)(?:\s+(?:"[^"]*"|'[^']*'|\([^()]*\)))?\s*\)/g;

// The README uses HTML to center content and switch images between light and dark appearances.
const htmlLink = /<(?:a|img|source)\s[^>]*?\b(?:href|src|srcset)="([^"]+)"/g;

/**
 * Extracts anchors from headings marked with hash signs. Preserves inline code and underscores within words and skips
 * suffixes already taken by duplicate headings.
 */
function addHeading(anchors, title) {
  const base = title
    .replace(inlineLink, "$1")
    .replace(
      /`+[^`]+`+|(?<![\p{L}\p{N}_])(_{1,3})(?=\S)(.+?)(?<!\s)\1(?![\p{L}\p{N}_])/gu,
      (match, _marker, text) => text ?? match,
    )
    .toLowerCase()
    .replace(/[^\p{Letter}\p{Mark}\p{Number}_ -]/gu, "")
    .replaceAll(" ", "-");
  let id = base;
  for (let n = 1; anchors.has(id); n++) id = `${base}-${n}`;
  anchors.add(id);
}

/**
 * Collects all headings and links first so links to later sections on the same page and cross-references between
 * documents can resolve.
 */
function parseDocument(file) {
  const anchors = new Set();
  const urls = [];
  for (const line of prose(readFileSync(file, "utf8"))) {
    const title = line.match(/^ {0,3}#{1,6}\s+(.+)/)?.[1];
    if (title) addHeading(anchors, title.replace(/\s+#+\s*$/, "").trim());
    const text = line.replace(/`+[^`]+`+/g, "");
    // Check single-line reference definitions directly without expanding every reference.
    const reference = text.match(/^ {0,3}\[[^\]]+\]:\s+(\S+)/)?.[1];
    if (reference && !reference.includes(":")) urls.push(reference);
    for (const url of [...text.matchAll(inlineLink)]
      .map((link) => link[2])
      .concat([...text.matchAll(htmlLink)].map((link) => link[1]))) {
      if (!url.includes(":")) urls.push(url);
    }
  }
  return { anchors, urls };
}

/**
 * Documents may link to each other, so deleting or moving one also requires checking incoming links. Checks only
 * relative paths within the repository and never accesses the network. Targets must belong to the repository as well.
 * Ignored build artifacts exist only locally, so links to them break in other people's clones.
 */
export function checkDocuments(cwd = process.cwd()) {
  const output = execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], {
    cwd,
    encoding: "utf8",
    maxBuffer: 32 * 1024 * 1024,
  });
  const files = output.split("\0").filter(Boolean);
  const known = new Set([""]);
  for (const path of files) {
    for (let entry = path; entry !== "."; entry = dirname(entry)) known.add(entry);
  }
  const documents = new Map();
  for (const path of files.filter(isDocument)) {
    const file = join(cwd, path);
    if (lstatSync(file, { throwIfNoEntry: false })?.isFile()) documents.set(path, parseDocument(file));
  }
  const errors = [];
  let links = 0;
  for (const [path, { urls }] of documents) {
    for (const url of urls) {
      const [target, fragment] = url.split("#", 2);
      const file = join(cwd, path);
      const destination = target ? resolve(dirname(file), decodeURIComponent(target)) : file;
      const entry = relative(cwd, destination);
      if (!known.has(entry) || !existsSync(destination)) {
        errors.push(`${path} has a broken local link to ${url}.`);
        continue;
      }
      if (fragment && entry.endsWith(".md") && !documents.get(entry)?.anchors.has(decodeURIComponent(fragment))) {
        errors.push(`${path} links to a missing heading at ${url}.`);
      }
      links++;
    }
  }
  if (errors.length) throw new Error(errors.join("\n"));
  console.log(`Checked ${links} local ${links === 1 ? "link" : "links"}.`);
}

if (import.meta.main) checkDocuments();
