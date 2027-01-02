// Combines items listed in official documentation with Layerglass's own descriptions. A digest tracks which version of
// the official wording each description draws on. The repository stores only the digest of the original sentence. When
// the wording changes, the digest no longer matches and the script flags the description for review.
import { createHash } from "node:crypto";

import { plain } from "./markdown.mjs";

/**
 * The number of hexadecimal digits to keep in the digest. Using 48 bits distinguishes thousands of descriptions while
 * keeping the table rows short.
 */
const DIGEST_LENGTH = 12;

/** The digest of a sequence of words. */
export function digest(list) {
  return createHash("sha256").update(list.join(" ")).digest("hex").slice(0, DIGEST_LENGTH);
}

/**
 * Splits Markdown into words on whitespace. First converts it to plain text and replaces curly quotes with straight
 * ones so formatting changes don't count as wording changes.
 */
export function words(md) {
  return plain(md)
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/[\u201c\u201d]/g, '"')
    .split(" ")
    .filter(Boolean);
}

/**
 * Pairs each documented item with its existing description in the repository. The `rows` parameter contains the
 * documented items, `text` holds the original sentence, `id` names the field that identifies each item, and `committed`
 * contains the existing items. Returns the items to write, those missing descriptions, and those whose source wording
 * has changed and needs review.
 */
export function withTexts(rows, id, committed) {
  const known = new Map(committed.map((row) => [row[id], row]));
  const missing = [];
  const reworded = [];
  const items = rows.map(({ text, ...row }) => {
    const { en = "", zh = "", source } = known.get(row[id]) ?? {};
    const item = { ...row, en, zh, source: text === null ? source : digest(words(text)) };
    if (!en.trim() || !zh.trim()) missing.push({ name: row[id], text });
    else if (source !== item.source) reworded.push({ name: row[id], text });
    return item;
  });
  return { items, missing, reworded };
}

/**
 * Pairs each group with its existing Chinese name in the repository. The English name is the official heading.
 * Layerglass supplies the Chinese translation. Also returns groups still awaiting translation.
 */
export function withNames(topics, committed) {
  const known = new Map(committed.map((topic) => [topic.id, topic.zh]));
  const items = topics.map(({ id, en }) => ({ id, en, zh: known.get(id) ?? "" }));
  const missing = items.filter((topic) => !topic.zh.trim()).map(({ id, en }) => ({ name: id, text: en }));
  return { items, missing, reworded: [] };
}

/** Preserves existing order and grouping. Appends new keys that lack a group. */
export function groupedKeys(rows, keys) {
  const incoming = new Map(rows.map((row) => [row.key, row]));
  const result = [];
  for (const { key, topic } of keys) {
    if (!incoming.has(key)) continue;
    result.push({ key, topic, text: incoming.get(key).text });
    incoming.delete(key);
  }
  for (const { key, text } of incoming.values()) result.push({ key, topic: null, text });
  return result;
}

/** Checks keys against the manually assigned groups and places new keys after existing ones. */
export function settingsTable(read, file, rows, manual = {}) {
  const { topics = [], keys = [] } = read(file);
  const checked = includeManual(rows, keys, "key", manual);
  return {
    file,
    lists: [
      { name: "topics", topics, id: "id" },
      { name: "keys", rows: groupedKeys(checked, keys), id: "key", manualTopics: true },
    ],
  };
}

/**
 * Keeps the original digest for manually verified items until an official description becomes available, then uses the
 * new description.
 */
function includeManual(rows, before, id, manual) {
  const documented = new Set(rows.map((row) => row[id]));
  const kept = before.filter((row) => Object.hasOwn(manual, row[id]) && !documented.has(row[id]));
  return [...rows, ...kept.map((row) => ({ [id]: row[id], text: null }))];
}

/** Preserves the display order of fields and appends new fields at the end of each kind. */
export function fieldsTable(read, file, fields, manual = {}) {
  const committed = read(file);
  const lists = Object.entries(fields).map(([name, entries]) => {
    if (!entries.size) throw new Error(`${file}: no fields in ${name}`);
    const before = committed[name] ?? [];
    const order = new Map(before.map(({ field }, index) => [field, index]));
    const found = Array.from(entries, ([field, text]) => ({ field, text }));
    const rows = includeManual(found, before, "field", manual[name] ?? {});
    rows.sort((a, b) => (order.get(a.field) ?? before.length) - (order.get(b.field) ?? before.length));
    return { name, rows, id: "field" };
  });
  return { file, lists };
}

/**
 * Extracts fields at the same indentation level in a named configuration object along with their declarations.
 * Preserves multiline constraints and descriptions.
 */
export function declaredFields(source, name) {
  const start = new RegExp(`\\bconst ${name}\\s*=\\s*(?:\\w+(?:\\n( +))?\\.\\w+\\()?\\{\\n([\\s\\S]*?)\\n\\1\\}`);
  const block = source.match(start);
  if (!block) throw new Error(`Missing declaration: ${name}`);
  const indent = `${block[1] ?? ""}  `;
  const entries = new Map();
  const pattern = new RegExp(`^${indent}([\\w$]+): (.+(?:\\n${indent}  .+)*)`, "gm");
  for (const [, field, text] of block[2].matchAll(pattern)) entries.set(field, text.trim());
  if (!entries.size) throw new Error(`No fields in ${name}`);
  return entries;
}
