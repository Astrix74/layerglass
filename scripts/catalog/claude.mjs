// Reads three kinds of items from the English Claude Code documentation. These are settings reference keys, keyboard
// shortcut contexts and actions, and fields in files and objects. Each item carries the official wording in `text`. The
// `texts.mjs` script computes a digest from it. The table omits the original wording.

import { fieldRows, outsideCode, plain, sections, slug } from "./markdown.mjs";

/** Maps the Scope column in the index to the files where each key can appear. Stops on an unknown value. */
const SCOPES = {
  "Any file": ["user", "project", "local", "managed"],
  User: ["user"],
  Managed: ["managed"],
  "User or managed": ["user", "managed"],
  "User, local, or managed": ["user", "local", "managed"],
  "Global config": ["global"],
};

/** Returns each `## group` in page order with the keys documented under it as "`### \`key\``". */
function topics(md) {
  const out = [];
  for (const line of outsideCode(md)) {
    const h2 = line.match(/^## (.+)$/);
    if (h2) out.push({ heading: plain(h2[1]), keys: [] });
    const h3 = line.match(/^### `([^`]+)`\s*$/);
    if (h3 && out.length) out[out.length - 1].keys.push(h3[1]);
  }
  return out.filter((t) => t.keys.length);
}

/**
 * Matches one settings reference index row and captures the key name, anchor, description, group, and documented scope.
 */
const INDEX_ROW = /^\| \[`([^`]+)`\]\(#([^)]+)\) \| (.*) \| ([^|]+) \| ([^|]+) \|$/;

/** Reads the key, anchor, description, group, and allowed locations from each settings index row exactly as written. */
function indexRows(md) {
  const rows = new Map();
  for (const line of outsideCode(md)) {
    const m = line.match(INDEX_ROW);
    if (!m) continue;
    if (rows.has(m[1])) throw new Error(`the index lists ${m[1]} twice`);
    rows.set(m[1], { anchor: m[2], text: plain(m[3]), topic: plain(m[4]), scope: plain(m[5]) });
  }
  return rows;
}

/**
 * Reads groups and keys from the settings reference in document order. Reports an error if any indexed key lacks a
 * matching group or a recognized scope.
 */
export function settingsRows(md) {
  const rows = indexRows(md);
  if (!rows.size) throw new Error("no rows found in the settings index");
  const topicOf = new Map();
  // Use section headings for group names. The corresponding index column occasionally differs from the heading.
  const list = topics(md).map(({ heading, keys }) => {
    const id = slug(heading);
    for (const key of keys) topicOf.set(key, id);
    return { id, en: heading };
  });
  const keys = [...rows].map(([key, row]) => {
    const scope = SCOPES[row.scope];
    if (!scope) throw new Error(`unknown scope "${row.scope}" for ${key}; add it to SCOPES`);
    const topic = topicOf.get(key);
    if (!topic) throw new Error(`${key} is in the index but has no section`);
    const named = list.find((t) => t.id === topic)?.en;
    if (named !== row.topic)
      console.warn(`note: the index puts ${key} under "${row.topic}", its section is "${named}"`);
    return { key, anchor: row.anchor, topic, scope, text: row.text };
  });
  return { topics: list, keys };
}

/** Matches rows containing a context name followed by a description in the keyboard shortcut documentation. */
const CONTEXT_ROW = /^\| `([A-Z][A-Za-z]+)` \| ([^|]+) \|$/;
/**
 * An action row contains the action name, default shortcut, and description. The catalog uses the name and description.
 */
const ACTION_ROW = /^\| `([a-zA-Z]+:[a-zA-Z0-9]+)` \| ([^|]*) \| (.*) \|$/;

/**
 * Reads contexts and actions from the keyboard shortcuts page. Skips code blocks and uses the first description for
 * rows with the same name.
 */
export function keybindingRows(md) {
  const contexts = new Map();
  const actions = new Map();
  for (const line of outsideCode(md)) {
    const c = line.match(CONTEXT_ROW);
    if (c && !contexts.has(c[1])) contexts.set(c[1], plain(c[2]));
    const a = line.match(ACTION_ROW);
    if (a && !actions.has(a[1])) actions.set(a[1], plain(a[3]));
  }
  if (!contexts.size) throw new Error("no contexts found on the keybindings page");
  if (!actions.size) throw new Error("no actions found on the keybindings page");
  return {
    contexts: [...contexts].map(([name, text]) => ({ name, text })),
    actions: [...actions].map(([action, text]) => ({ action, text })),
  };
}

/**
 * Reads fields under the specified headings in document order. Uses the first description for fields that appear in
 * multiple tables.
 */
export function documentedFields(md, headings) {
  const parts = sections(md);
  const out = new Map();
  for (const heading of headings) {
    const part = parts.find((s) => s.heading === heading);
    if (!part) throw new Error(`no heading "${heading}"`);
    const rows = fieldRows(part.lines);
    if (!rows.size) throw new Error(`no fields under "${heading}"`);
    for (const [field, text] of rows) if (!out.has(field)) out.set(field, text);
  }
  return [...out].map(([field, text]) => ({ field, text }));
}
