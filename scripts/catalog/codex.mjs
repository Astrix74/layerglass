// Reads configuration keys from the Codex configuration reference and events from the Hooks page. Each item carries the
// official wording in `text`. The `texts.mjs` script computes a digest from it. The table omits the original wording.

import { outsideCode, plain } from "./markdown.mjs";

/**
 * Reads the JavaScript string starting at `at` and decodes escapes into their original characters. The documentation
 * table comes from data in a downloaded page. The parser reads it as text and never executes it.
 */
function stringAt(text, at) {
  const quote = text[at];
  let out = "";
  let i = at + 1;
  for (; i < text.length && text[i] !== quote; i++) {
    if (text[i] === "\\") {
      i++;
      out += { n: "\n", t: "\t" }[text[i]] ?? text[i];
    } else {
      out += text[i];
    }
  }
  return { value: out, end: i + 1 };
}

/**
 * Configuration descriptions may concatenate several JavaScript strings. Recognizes all three quote styles to read the
 * fragments as plain text.
 */
const isQuote = (ch) => ch === '"' || ch === "'" || ch === "`";

/** Extracts each key and its description from `ConfigTable`. */
export function configOptions(section) {
  const out = [];
  for (const m of section.matchAll(/\bkey:\s*(?=")/g)) {
    const key = stringAt(section, m.index + m[0].length);
    let at = section.indexOf("description:", key.end);
    if (at < 0) continue;
    at += "description:".length;
    let description = "";
    for (;;) {
      while (/\s/.test(section[at] ?? "")) at++;
      if (!isQuote(section[at])) break;
      const part = stringAt(section, at);
      description += part.value;
      at = part.end;
      while (/\s/.test(section[at] ?? "")) at++;
      if (section[at] !== "+") break;
      at++;
    }
    out.push({ key: key.value, text: plain(description) });
  }
  return out;
}

/**
 * Reads every key in `config.toml`. Reports an error if either heading is missing to avoid reading an empty section or
 * including administrator requirements.
 */
export function configRows(reference) {
  const start = reference.indexOf("## `config.toml`");
  const end = reference.indexOf("## `requirements.toml`");
  if (start < 0 || end < start) throw new Error("Codex config reference: the `config.toml` section isn't where it was");
  const options = configOptions(reference.slice(start, end));
  if (options.length === 0) throw new Error("Codex config reference: no keys found under `config.toml`");
  return options;
}

/**
 * Groups all administrator requirement keys from `requirements.toml` together. For keys listed more than once, the last
 * occurrence in the documentation takes precedence.
 */
export function requirementRows(reference) {
  const start = reference.indexOf("## `requirements.toml`");
  if (start < 0) throw new Error("Codex config reference: the `requirements.toml` section isn't where it was");
  const options = [...new Map(configOptions(reference.slice(start)).map((option) => [option.key, option])).values()];
  if (options.length === 0) throw new Error("Codex config reference: no keys found under `requirements.toml`");
  const topic = "requirements";
  return {
    topics: [{ id: topic, en: "Requirements" }],
    keys: options.map(({ key, text }) => ({ key, topic, text })),
  };
}

/**
 * Each third-level heading under Hooks covers one or more events. Events in the same section share a digest of its body
 * text.
 */
export function hookRows(page) {
  const rows = [];
  let active = false;
  let names = [];
  let lines = [];
  const finish = () => {
    const text = plain(lines.join(" "));
    if (names.length && !text) throw new Error("Codex Hooks: missing description");
    for (const field of names) rows.push({ field, text });
  };
  for (const line of outsideCode(page)) {
    if (line.startsWith("## ")) {
      if (active) break;
      active = line.trim() === "## Hooks";
    } else if (active && line.startsWith("### ")) {
      finish();
      names = plain(line.slice(4)).split(" and ");
      lines = [];
    } else if (active) lines.push(line);
  }
  finish();
  if (!rows.length) throw new Error("Codex Hooks: no events");
  return rows;
}
