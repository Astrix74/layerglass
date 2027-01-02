// Helpers for reading Markdown documentation. They extract plain text, heading anchors, lines outside code blocks,
// sections by heading, and fields from tables.

/** Converts Markdown in tables or headings to plain text, keeping link labels and the text of inline code. */
export function plain(md) {
  return md
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/`([^`]*)`/g, "$1")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/\\([\\`*_{}[\]()#+\-.!|<>~])/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

/** The anchor the documentation uses for a heading, in lowercase with hyphens between words. */
export const slug = (heading) =>
  heading
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");

/**
 * Returns lines outside code blocks. Lines starting with `#` inside a block are code, so they don't count as headings.
 */
export function outsideCode(md) {
  const out = [];
  let fence = null;
  for (const line of md.split("\n")) {
    const m = line.match(/^ {0,3}(`{3,}|~{3,})(.*)$/);
    if (m) {
      const [marks, rest] = [m[1], m[2]];
      if (!fence) fence = marks;
      else if (marks[0] === fence[0] && marks.length >= fence.length && !rest.trim()) fence = null;
      continue;
    }
    if (!fence) out.push(line);
  }
  return out;
}

/** Returns each heading on a page with the lines up to the next heading of any level. */
export function sections(md) {
  const out = [];
  for (const line of outsideCode(md)) {
    const h = line.match(/^#{1,6} (.+)$/);
    if (h) out.push({ heading: plain(h[1]), lines: [] });
    else if (out.length) out[out.length - 1].lines.push(line);
  }
  return out;
}

/** Reads each field name and the text of the last column from the first table in these lines. */
export function fieldRows(lines) {
  const rows = new Map();
  for (const line of lines) {
    if (!line.startsWith("|")) {
      if (rows.size) break;
      continue;
    }
    // A backslash escapes vertical bars inside cells.
    const cells = line.split(/(?<!\\)\|/).map((cell) => cell.trim());
    const name = cells[1]?.match(/^\[?`([^`]+)`(?:\]\([^)]*\))?$/);
    if (name && cells.length >= 4 && !rows.has(name[1])) rows.set(name[1], plain(cells[cells.length - 2]));
  }
  return rows;
}

/**
 * Reads field names formatted as code in the specified section. Fields that share a row each get the same description.
 */
export function referenceRows(page, heading, column = -1) {
  const lines = sections(page).find((part) => part.heading === heading)?.lines ?? [];
  const rows = new Map();
  for (const line of lines) {
    if (!line.startsWith("|")) continue;
    const cells = line.split(/(?<!\\)\|/).slice(1, -1);
    for (const [, name] of (cells[0] ?? "").matchAll(/`([^`]+)`/g)) {
      const text = plain(cells.at(column) ?? "");
      if (cells.length < 2 || !text) throw new Error(`Missing description in ${heading}: ${name}`);
      rows.set(name, rows.has(name) ? `${rows.get(name)} ${text}` : text);
    }
  }
  if (!rows.size) throw new Error(`No fields in ${heading}`);
  return rows;
}

/** Extracts descriptions outside tables. Stops the update if the supporting text is missing. */
export function sourceLine(page, pattern) {
  const line = page.split("\n").find((line) => pattern.test(line));
  if (!line) throw new Error(`Missing source: ${pattern}`);
  return plain(line);
}
