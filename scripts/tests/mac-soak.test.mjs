// Uses synthetic samples to check the soak test criteria. Incomplete samples, a change of process, or sustained growth
// in memory or object counts must all fail.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { leakCountFilter, verifyIdle, verifySoak } from "../mac-soak.mjs";

test("leaks rejects incomplete reports and scanner errors even after a clean count", () => {
  const count = (input) =>
    spawnSync("awk", ["-v", "pid=12", leakCountFilter], { encoding: "utf8", input }).stdout.trim();
  const clean = "Process 12: 0 leaks for 0 total leaked bytes.\n";
  const leak = "Process 12: 1 leak for 48 total leaked bytes.\n";
  assert.equal(count(`${clean}status 0\n`), "0");
  assert.equal(count(`${leak}status 1\n`), "1");
  for (const bad of [
    clean,
    "status 0\n",
    "Process 12: 0 leaks for\nstatus 0\n",
    "Process 12: 0 leaks for 48 total leaked bytes.\nstatus 0\n",
    "Process 12: 1 leak for 0 total leaked bytes.\nstatus 1\n",
    "Process 13: 0 leaks for 0 total leaked bytes.\nstatus 0\n",
    `${clean}status 0\nstatus 2\n`,
    `${clean}status 1\n`,
    `${clean}status 2\n`,
    `${leak}status 0\n`,
    `${clean + clean}status 0\n`,
  ]) {
    assert.equal(count(bad), "");
  }
});

test("the stability gate requires an hour of real execution and samples of a single process", () => {
  const summary = { startTime: 96.5, finishTime: 3696.5 };
  const samples = Array.from({ length: 240 }, (_, i) => `Layerglass sample ${100 + i * 15} 501 149920 0.1 6 8`).join(
    "\n",
  );
  const growing = Array.from(
    { length: 240 },
    (_, i) => `Layerglass sample ${100 + i * 15} 501 ${(i === 42 ? 500 : i + 1) * 1024} 0.1 ${i < 60 ? 6 : 8} 9`,
  ).join("\n");
  assert.deepEqual(verifySoak(summary, growing), {
    samples: 240,
    initialMiB: 20.5,
    finalMiB: 220.5,
    peakMiB: 500,
    firstZeroCpu: { samples: 0, medianMiB: null },
    lastZeroCpu: { samples: 0, medianMiB: null },
    medianCpuPercent: 0.1,
    initialDescriptors: 6,
    finalDescriptors: 8,
    peakThreads: 9,
  });
  // The overall median may fall as the share of interactive samples decreases even if memory use rises in zero-CPU
  // samples.
  const mixed = Array.from({ length: 240 }, (_, i) => {
    const idle = i < 120 ? i % 4 === 0 : i % 4 !== 0;
    const rss = idle ? (i < 120 ? 100 : 105) : 130;
    return `Layerglass sample ${100 + i * 15} 501 ${rss * 1024} ${idle ? "0.0" : "4.5"} 6 8`;
  }).join("\n");
  const metrics = verifySoak(summary, mixed);
  assert.ok(metrics.initialMiB > metrics.finalMiB);
  assert.deepEqual(metrics.firstZeroCpu, { samples: 10, medianMiB: 100 });
  assert.deepEqual(metrics.lastZeroCpu, { samples: 30, medianMiB: 105 });
  assert.throws(() => verifySoak(summary, samples.replace(" 149920 ", " 0 ")), /samples/);
  assert.throws(() => verifySoak(summary, samples.replace(" 115 ", " 100 ")), /samples/);
  assert.throws(
    () =>
      verifySoak(
        summary,
        samples
          .split("\n")
          .filter((_, i) => i < 60 || i > 65)
          .join("\n"),
      ),
    /interrupted/,
  );
  assert.throws(() => verifySoak({ ...summary, finishTime: 70 }, samples), /one hour/);
  assert.throws(() => verifySoak(summary, ""), /valid process sample/);
  // Samples from another run can't serve as evidence for this one even if the process ID and duration match.
  assert.throws(() => verifySoak({ startTime: 3700, finishTime: 7300 }, samples), /test interval/);
  assert.throws(() => verifySoak({ ...summary, finishTime: 3900 }, samples), /test interval/);
  assert.throws(() => verifySoak(summary, samples.replace("501 ", "503 ")), /process/);
  assert.throws(() => verifySoak(summary, samples.split("\n").slice(0, 120).join("\n")), /too few/);
});

test("requires 60 rounds in one process within limits for idle memory, CPU, handles, system records and leaks", () => {
  const series = ({ memory = 52, cpu = 1, growth = 0, leaks = 0, glass = 0 } = {}) => {
    const lines = [];
    for (let i = 3; i <= 60; i++) {
      lines.push(
        ["Layerglass sample", i * 50, 42, 52000, cpu, 19, 5].join(" "),
        ["Layerglass idle", i * 50, 42, i, 18, 52000, cpu, 19, i < 30 ? "51200K" : `${String(memory)}M`].join(" "),
      );
      if (i % 5 === 0)
        lines.push(
          ["Layerglass objects", i * 50, 42, i, 11 + growth * i, 21, 50, 5000, 12 + glass * i, leaks].join(" "),
        );
    }
    return lines.join("\n");
  };
  assert.equal(verifyIdle(series(), 42, 60).passed, true);
  assert.equal(verifyIdle(series({ memory: 64.4 }).replaceAll("51200K", "62.4M"), 42, 60).passed, true);
  assert.throws(() => verifyIdle(series().replace("idle 150", "idle 151"), 42, 60));
  assert.throws(() => verifyIdle(series().replace("52000", "52001"), 42, 60));
  for (const change of [{ memory: 52.1 }, { cpu: 1.2 }, { growth: 221 }, { glass: 3 }, { leaks: 1 }])
    assert.equal(verifyIdle(series(change), 42, 60).passed, false);
  // Measure system records by their increase per round. Only growth above the limit fails.
  const allowed = verifyIdle(series({ growth: 220, glass: 2 }), 42, 60);
  assert.deepEqual([allowed.records.dependencies, allowed.records.glass, allowed.passed], [220, 2, true]);
  assert.deepEqual(verifyIdle(series({ growth: 221 }), 42, 60).growing, ["dependencies"]);
  assert.deepEqual(verifyIdle(series({ glass: 3 }), 42, 60).growing, ["glass"]);
  // The app's own object count mustn't grow steadily, even if growth starts only in the second half.
  const late = series().replace(/(Layerglass objects \d+ 42 (\d+) 11 21 )50 /g, (_, prefix, round) =>
    [prefix, 50 + Math.max(0, Number(round) - 30), " "].join(""),
  );
  assert.deepEqual(verifyIdle(late, 42, 60).growing, ["appObjects"]);
  const stepped = (lastSix) => {
    const counts = [100, 100, 100, 100, 100, 100, ...lastSix];
    const samples = series().replace(/(Layerglass objects \d+ 42 (\d+) 11 21 )50 /g, (_, prefix, round) =>
      [prefix, counts[Number(round) / 5 - 1], " "].join(""),
    );
    return verifyIdle(samples, 42, 60);
  };
  assert.deepEqual(stepped([100, 101, 101, 102, 102, 103]).growing, ["appObjects"]);
  assert.deepEqual(stepped([100, 70, 71, 72, 73, 74]).growing, ["appObjects"]);
  const larger = series().replace(/(Layerglass objects \d+ 42 (\d+) 11 21 50 )5000 /g, (_, prefix, round) =>
    [prefix, 5000 + Number(round), " "].join(""),
  );
  assert.deepEqual(verifyIdle(larger, 42, 60).growing, ["appBytes"]);
  assert.equal(stepped([100, 101, 101, 101, 101, 101]).passed, true);
  assert.equal(stepped([100, 101, 102, 103, 101, 100]).passed, true);
  assert.throws(() => verifyIdle(series(), 42, 59));
  assert.throws(() => verifyIdle(series(), 21, 60));
  assert.throws(() => verifyIdle(series().replace("51200K", ""), 42, 60));
  assert.throws(() => verifyIdle(series().replace(" 18 ", " 1 "), 42, 60));
});
