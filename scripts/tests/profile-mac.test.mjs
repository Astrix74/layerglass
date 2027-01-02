// Uses synthetic measurement output to check the statistics. Missing actions, rounds, or timings prevent percentile
// calculation. Results above target are graded according to the rules.
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  coldSummary,
  grade,
  readClientDelivery,
  readClientProfile,
  readProfile,
  readPublication,
  readReference,
  readScroll,
  smooth,
  verdict,
  verifyIsolation,
  verifyObjects,
} from "../profile-mac.mjs";

test("client switching and scoped searches keep four independent distributions", () => {
  const actions = ["client:npm", "query:openCode", "query:claudeCode", "client:macOS"];
  const lines = ["launch 10 20"];
  for (let i = 0; i <= 30; i++) {
    for (const [j, name] of actions.entries()) {
      lines.push(["frame", name, i, i + 1, i + j + 2].join(" "));
    }
  }
  const output = lines.join("\n");
  const { results } = readClientProfile(output);
  assert.deepEqual([...results.keys()], actions);
  for (const [j, name] of actions.entries()) {
    const pairs = results.get(name);
    assert.equal(pairs.length, 30);
    assert.deepEqual(pairs[0], [2, j + 3]);
    assert.deepEqual(pairs[29], [31, j + 32]);
  }
  assert.throws(() => readProfile(output, 31));
  assert.throws(() => readClientProfile(lines.slice(0, -1).join("\n")));
  assert.throws(() => readClientProfile(output.replace("query:openCode 5", "query:claudeCode 5")));
  assert.throws(() => readClientProfile(output.replace("client:macOS 1 2 6", "client:macOS 1 2 1")));
  assert.throws(() => readClientProfile([...lines, lines.at(-1)].join("\n")));
});

test("client delivery separates watcher setup from the two directions", () => {
  const rows = [];
  for (const mode of ["plain", "watched"]) {
    for (let round = 0; round <= 30; round++) {
      rows.push([mode, "cli", round, round + 1, 2].join(" "), [mode, "desktop", round, round + 2, 1].join(" "));
    }
  }
  const output = rows.join("\n");
  const groups = readClientDelivery(output);
  assert.equal(groups.size, 4);
  for (const points of groups.values()) assert.equal(points.length, 30);
  assert.deepEqual(groups.get("select/delivery-plain-cli")[0], [2, 2]);
  assert.deepEqual(groups.get("select/delivery-watched-desktop").at(-1), [32, 1]);
  assert.throws(() => readClientDelivery(rows.slice(1).join("\n")));
  assert.throws(() => readClientDelivery(output.replace("watched cli 3 ", "plain cli 3 ")));
  assert.throws(() => readClientDelivery(output.replace("desktop 1 3", "desktop 1 0")));
  assert.throws(() => readClientDelivery(`${output}\n${rows.at(-1)}`));
});

test("scrolling compares the usual and the longest wait after the warm-up round", () => {
  const rows = ["launch 10 20"];
  for (let round = 0; round < 6; round++) {
    rows.push(`scroll down ${round} ${round ? 20 + round : 900}`, `scroll up ${round} ${round ? 40 + round : 900}`);
  }
  const output = rows.join("\n");
  assert.throws(() => readScroll(rows.slice(1).join("\n")));
  assert.throws(() => readScroll(rows.slice(0, -1).join("\n")));
  assert.throws(() => readScroll(output.replace("scroll up 2 42", "scroll up 2 0")));
  assert.throws(() => readScroll(output.replace("scroll up 2 42", "scroll up 2 ")));
  assert.throws(() => readScroll(`${output}\n${rows.at(-1)}`));
  const app = readScroll(output);
  assert.deepEqual(app, { typical: 41, longest: 45 });
  assert.equal(smooth(app, { typical: 24, longest: 30 }), true);
  assert.equal(smooth(app, { typical: 23, longest: 30 }), false);
  assert.equal(smooth({ typical: 30, longest: 120 }, { typical: 30, longest: 60 }), false);
  assert.equal(smooth({ typical: 30, longest: 120 }, { typical: 30, longest: 130 }), true);
});

test("a frame run requires every action, both times and an independent warm-up", () => {
  const actions = [
    "Codex",
    "Claude Code",
    "kind:mcp",
    "row:trial",
    "detail:verification",
    "kind:summary",
    "search:open",
    "query",
    "resize",
    "kind:allFiles",
    "file:CLAUDE.md",
    "return:files",
    "refresh",
  ];
  const rows = [0, 1].flatMap((step) => actions.map((name) => ["frame", name, step, step + 1, step + 5].join(" ")));
  const run = ["launch 139 244", ...rows].join("\n");
  const probe = [
    "launch 139 244",
    ...[0, 1, 2, 3].flatMap((i) =>
      actions.flatMap((name) => [["frame", name, i, 1, 4].join(" "), ["objects", name, i, 120, 30, 14, 350].join(" ")]),
    ),
  ].join("\n");
  assert.deepEqual(verifyObjects(probe), {
    diagnosticOnly: true,
    endOfRound: Array(4).fill({ dependencies: 120, contexts: 30, appObjects: 14, appBytes: 350 }),
  });
  assert.throws(() => verifyObjects(probe.replace("120 30", "0 30")));
  assert.throws(() => verifyObjects(probe.replace("objects Codex", "objects query")));
  assert.deepEqual(readProfile(run, 2).results.get("query"), [[2, 6]]);
  assert.deepEqual(readProfile("launch 139 244", 0).launch, [139, 244]);
  for (const data of [
    "",
    run.replace("query 1", "query 0"),
    run.replace(" 2 6", " 2 1"),
    run.replace(" 2 6", " 0 0"),
    `${run}\n${rows[0]}`,
  ]) {
    assert.throws(() => readProfile(data, 2));
  }
});

test("checks the target row, warmup and sample count for each configuration size", () => {
  const output = ["launch 1 2", ...Array.from({ length: 31 }, (_, i) => `frame health-750 ${i} 12 32`)].join("\n");
  assert.equal(readProfile(output, 31, ["health-750"]).results.get("health-750").length, 30);
  assert.throws(() => readProfile(output, 31, ["health-24"]));
  assert.throws(() => readProfile(output, 32, ["health-750"]));
});

test("warms up each size separately and rejects missing rounds, wrong sizes and invalid delivery times", () => {
  const raw = [
    "scan 24 5",
    ...Array.from({ length: 31 }, (_, i) => ["publish", 24, i, 100 + i, 1, 2, 3, 4].join(" ")),
  ].join("\n");
  assert.equal(readPublication(raw, "24").length, 30);
  assert.deepEqual(readPublication(raw, "24")[0], [101, 1, 2, 3, 4]);
  assert.throws(() => readPublication(raw.replace("100 1 2 3 4", "100 1 2 3"), "24"));
  assert.throws(() => readPublication(raw, "250"));
  assert.throws(() => readPublication(raw.replace("24 15 ", "24 17 "), "24"));
  assert.throws(() => readPublication(raw.replace("100 1", "100 -1"), "24"));
});

test("checks only the extra time the app takes when the system control exceeds the target", () => {
  assert.equal(verdict(100, 100), "-");
  assert.equal(verdict(101, 100), "OVER");
  // The system menu takes over 500 milliseconds to close. The delay counts as a system limitation only if the app takes
  // at most 50 milliseconds longer.
  assert.equal(verdict(620, 100, 570), "SYSTEM");
  assert.equal(verdict(621, 100, 570), "OVER");
  // When the native window meets the target, the app can't use that comparison to explain a missed target.
  assert.equal(verdict(130, 100, 90), "OVER");
  assert.equal(verdict(500, null, 90), "-");
});

test("grades readability and settling separately for animations and applies the same target to both otherwise", () => {
  const results = (name, pair, ...rest) =>
    grade(name, Array(30).fill(pair), [100, 100], ...rest).map(({ result }) => result);
  assert.deepEqual(results("row:trial", [80, 330]), ["-", "-"]);
  assert.deepEqual(results("row:trial", [80, 331]), ["-", "OVER"]);
  assert.deepEqual(results("row:trial", [101, 200]), ["OVER", "-"]);
  // Compute settling time within each round. Don't subtract the percentiles of the two columns.
  const rounds = Array.from({ length: 30 }, (_, i) => [40 + i, 40 + i + 200]);
  assert.equal(grade("row:trial", rounds, [100, 100])[1].p95, 200);
  // With Reduce Motion enabled, there's no animation and no extra allowance for settling.
  assert.deepEqual(results("row:trial", [80, 101], undefined, true), ["-", "OVER"]);
  // Switching tools also uses the page transition. Compare time to readable content with the native window and still
  // compute settling time within each round.
  assert.deepEqual(results("Codex", [440, 550], Array(30).fill([400, 400])), ["SYSTEM", "-"]);
  assert.deepEqual(results("Codex", [451, 550], Array(30).fill([400, 400])), ["OVER", "-"]);
  // The page stays in place without animation when the user switches clients. Actions drawn in one pass don't get the
  // extra time allowed for animation.
  assert.deepEqual(results("client:npm", [80, 101]), ["-", "OVER"]);
  assert.deepEqual(results("query", [80, 101]), ["-", "OVER"]);
  // A native window that misses the target can explain only the time to readable content. It can't raise the limit on
  // settling time.
  const native = Array(30).fill([153, 400]);
  assert.deepEqual(results("kind:summary", [164, 415], native), ["SYSTEM", "OVER"]);
});

test("requires complete samples for all four actions in the native control window", () => {
  const names = ["Codex", "Claude Code", "kind:mcp", "kind:summary"];
  const rows = Array.from({ length: 31 }, (_, i) => names.map((name) => `frame ${name} ${i} 12 32`)).flat();
  const output = ["launch 1 2", ...rows].join("\n");
  assert.equal(readReference(output).results.get("kind:summary").length, 30);
  assert.throws(() => readReference(rows.slice(0, -1).join("\n")));
  assert.throws(() => readReference(output.replace("kind:mcp 5", "kind:summary 5")));
});

test("computes cold start gaps per sample and enforces the app limits even with a slow control window", () => {
  const group = (start, extra) => Array.from({ length: 30 }, () => ({ window: 100, launch: [start, start + extra] }));
  const ref = group(1800, 20);
  assert.equal(coldSummary(group(2000, 20), ref).limited, true);
  assert.equal(coldSummary(group(2001, 20), ref).limited, false);
  assert.equal(coldSummary(group(1900, 110), ref).limited, false);
  assert.equal(coldSummary(group(1900, 20), group(900, 10)).limited, false);
  assert.equal(coldSummary(group(900, 30), ref).absolute, true);
  assert.throws(() => coldSummary(ref.slice(1), ref));
  assert.throws(() => coldSummary(group(900, -10), ref));
  assert.throws(() => readProfile("window 10\nlaunch 9 15", 0));
});

test("requires four ordered rounds of live object counts for each diagnostic group", () => {
  const rows = ["tools", "details", "search", "resize", "source", "refresh"].flatMap((name) =>
    Array.from({ length: 4 }, (_, index) => ["objects", name, index, 123, 45, 67, 890].join(" ")),
  );
  const probe = rows.join("\n");
  assert.equal(verifyIsolation(probe).diagnosticOnly, true);
  assert.deepEqual(verifyIsolation(probe).groups.source[3], [123, 45, 67, 890]);
  assert.throws(() => verifyIsolation(probe.replace("objects tools", "objects source")));
  assert.throws(() => verifyIsolation(probe.replace("123", "0")));
  assert.throws(() => verifyIsolation(rows.slice(1).join("\n")));
  assert.throws(() => verifyIsolation([...rows, rows[0]].join("\n")));
});
