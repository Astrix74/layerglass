// Samples and evaluates a long-running test. The sampling script periodically records memory, CPU, handles, and live
// objects in the virtual machine. The verification functions use those samples to detect sustained growth.

/**
 * The system leaks command exits with 0 for no leaks and 1 for leaks detected. No other status is valid for acceptance
 * (leaks(1)). Returns a single count only when the report and exit status agree. Missing or conflicting results leave
 * the count blank so idle sample validation rejects the round.
 */
export const leakCountFilter = `
  /leaks? for/ {
    reports++
    if (NF != 9 || $1 != "Process" || $2 != pid ":" || $3 !~ /^[0-9]+$/ ||
        $4 !~ /^leaks?$/ || $5 != "for" || $6 !~ /^[0-9]+$/ ||
        $7 != "total" || $8 != "leaked" || $9 !~ /^bytes?[.]$/) invalid=1
    n=$3; bytes=$6
  }
  $1=="status" { statuses++; if (NF!=2 || $2 !~ /^[01]$/) invalid=1; result=$2 }
  END {
    if (!invalid && reports==1 && statuses==1 &&
        ((result==0 && n==0 && bytes==0) || (result==1 && n>0 && bytes>0))) print n
  }
`;

/**
 * The soak test collects only numeric measurements inside a disposable guest. It records no open paths, command lines,
 * or process environments.
 */
export const monitor = `
  export LC_ALL=C
  (
    target="$(dirname "$1")/Release/Layerglass.app/Contents/MacOS/Layerglass"
    last=0
    while sleep 15; do
      for pid in $(pgrep -x Layerglass); do
        # Skip other copies and test hosts with the same name. Both /tmp paths resolve to the same directory in the guest.
        binary=$(ps -ww -p "$pid" -o comm=)
        [ "\${binary#/private}" = "\${target#/private}" ] || continue
        stats=$(ps -p "$pid" -o rss=,pcpu= | awk 'NF == 2 {print $1, $2}')
        descriptors=$(/usr/sbin/lsof -nP -a -p "$pid" -Ff 2>/dev/null | awk '/^f[0-9]+$/ {n++} END {print n+0}')
        threads=$(ps -M -p "$pid" | awk 'END {print NR-1}')
        if [ -n "$stats" ] && [ "$descriptors" -gt 0 ] && [ "$threads" -gt 0 ]; then
          now=$(date +%s)
          echo "Layerglass sample $now $pid $stats $descriptors $threads"
          [ -s "$1.mark" ] && read -r round since < "$1.mark" || continue
          age=$((now - since))
          # After two warmup rounds, sample once per round after 10 idle seconds. Read CPU and memory use before heap statistics.
          [ "$round" -gt 2 ] && [ "$round" -gt "$last" ] && [ "$age" -ge 10 ] && [ "$age" -le 31 ] || continue
          last=$round
          footprint=$(/usr/bin/vmmap -summary "$pid" 2>/dev/null | awk '/^Physical footprint:/ {print $3}')
          echo "Layerglass idle $now $pid $round $age $stats $descriptors $footprint"
          # Count live objects every five rounds. Keep only totals and discard memory contents and call stacks.
          if [ $((round % 5)) -eq 0 ]; then
            objects=$(/usr/bin/heap --noContent --quiet -s "$pid" 2>/dev/null | awk '
              $1~/^[0-9]+$/ && $2~/^[0-9]+$/ {
                if($4=="NSKeyValueDependency") d=$1
                if($4=="NSKeyValueDependencyContext") c=$1
                if($4~/Layerglass/) {n+=$1; b+=$2}
                if($4=="SwiftUI.PlatformGlassInteractionState") g=$1
              } END {print d,c,n,b,g}')
            leaks=$({ /usr/bin/leaks --noContent --nostacks --quiet "$pid" 2>/dev/null; echo "status $?"; } | awk -v pid="$pid" '${leakCountFilter}')
            echo "Layerglass objects $now $pid $round $objects $leaks"
          fi
        fi
      done
    done
  ) >> "$1" &
  observer=$!
  trap 'kill "$observer" 2>/dev/null || true' EXIT
  shift
  "$@"
`;

function median(points, column) {
  const values = points.map((row) => row[column]).sort((a, b) => a - b);
  const mid = Math.floor(values.length / 2);
  return values.length % 2 === 0 ? (values[mid - 1] + values[mid]) / 2 : values[mid];
}

/**
 * In a window with a system toolbar, the system retains about 0.2 KB of observation data for each view added until the
 * window closes. A soak test round adds about 180 records, depending on the number of buttons and selectable text
 * elements on the pages visited. Total memory use has a separate limit. Exceeding this threshold indicates that pages
 * replaced more views than expected. See the interface appearance section of docs/code-style.md for the reason.
 */
const observationsPerRound = 220;

/**
 * When the scroll area beneath the toolbar buttons changes repeatedly, the system leaves old records behind each time
 * it rebuilds the glass. The count stays flat if the scroll area stays the same.
 */
const glassPerRound = 2;

/** The maximum increase in physical memory footprint in MiB from warmup to the final idle period. */
const growthLimitMiB = 2;

/**
 * Uses idle markers from the same process to check CPU usage and physical memory footprint. Checks live object and file
 * handle counts across four consecutive intervals. Reports incomplete sampling separately from exceeded budgets.
 * Preserves measurements as regression evidence even when a limit is exceeded.
 */
export function verifyIdle(output, pid, rounds) {
  const idle = [],
    heap = [];
  const samples = new Map();
  for (const line of output.trim().split("\n")) {
    const [prefix, type, ...parts] = line.split(" ");
    // The `verifySoak` check validates the full process timeline first. Idle readings can refer only to raw samples
    // with the same timestamp.
    if (prefix === "Layerglass" && type === "sample") {
      const [time, processId, rss, cpu, descriptors] = parts.map(Number);
      if (processId !== pid || samples.has(time)) throw new Error("The process samples disagree.");
      samples.set(time, [rss, cpu, descriptors]);
      continue;
    }
    if (prefix !== "Layerglass" || !["objects", "idle"].includes(type)) throw new Error("Unknown idle sample.");
    const list = type === "objects" ? heap : idle;
    if (list === idle) {
      const size = /^(\d+(?:\.\d+)?)([KMG])$/.exec(parts.pop());
      if (!size) throw new Error("The physical memory footprint is missing.");
      parts.push(String(Number(size[1]) * { K: 1 / 1024, M: 1, G: 1024 }[size[2]]));
    }
    const row = parts.map(Number);
    if (
      parts.length !== (list === idle ? 8 : 9) ||
      !parts.every((v) => /^\d+(\.\d+)?$/.test(v)) ||
      !row.every(Number.isFinite) ||
      row[1] !== pid ||
      !Number.isInteger(row[2]) ||
      row[2] < 3 ||
      row[2] > rounds ||
      (list.length && (row[2] <= list.at(-1)[2] || row[0] <= list.at(-1)[0])) ||
      (list === idle
        ? !samples.get(row[0])?.every((value, index) => value === row[index + 4]) ||
          row[3] < 10 ||
          row[3] > 31 ||
          !row[4] ||
          !row[6] ||
          !row[7]
        : row[2] % 5 ||
          !row.slice(3, 8).every((x) => Number.isInteger(x) && x > 0) ||
          !idle.some(([time, , round]) => time === row[0] && round === row[2]))
    )
      throw new Error("Invalid idle sample.");
    list.push(row);
  }
  if (
    !Number.isInteger(rounds) ||
    rounds < 60 ||
    idle.length < rounds * 0.8 ||
    heap.length < Math.floor(rounds / 5) * 0.8 ||
    idle[0][2] > 6 ||
    idle.at(-1)[2] < rounds - 2 ||
    heap[0][2] > 10 ||
    heap.at(-1)[2] < rounds - 9
  )
    throw new Error("Too few idle samples or complete rounds.");
  const sections = (rows, i) =>
    Array.from({ length: 4 }, (_, q) =>
      median(rows.slice(Math.floor((rows.length * q) / 4), Math.floor((rows.length * (q + 1)) / 4)), i),
    );
  const trends = {
    descriptors: sections(idle, 6),
    dependencies: sections(heap, 3),
    contexts: sections(heap, 4),
    appObjects: sections(heap, 5),
    appBytes: sections(heap, 6),
  };
  // Two of the four interval medians may be equal if values are initially stable and then rise every round in the
  // second half. Also check for consecutive increases over the last five samples.
  const rising = (values) => values.every((v, i) => i === 0 || v > values[i - 1]);
  const growing = [];
  for (const [key, series, column] of [
    ["descriptors", idle, 6],
    ["appObjects", heap, 5],
    ["appBytes", heap, 6],
  ]) {
    const values = trends[key];
    // Consecutive samples may match when one object is added every few actions. Count at least three increases with no
    // decreases in the second half as sustained growth too.
    const tail = series.slice(Math.floor(series.length / 2)).map((row) => row[column]);
    const steps = new Set(tail).size - 1;
    const climbing = steps >= 3 && tail.every((value, i) => i === 0 || value >= tail[i - 1]);
    const finalFive = series.slice(-5).map((row) => row[column]);
    if (rising(values) || climbing || rising(finalFive)) growing.push(key);
  }
  // Judge system records by their average increase per round. They needn't stay perfectly constant.
  const perRound = (column) => (heap.at(-1)[column] - heap[0][column]) / (heap.at(-1)[2] - heap[0][2]);
  const records = { dependencies: perRound(3), contexts: perRound(4), glass: perRound(7) };
  for (const [key, value] of Object.entries(records))
    if (value > (key === "glass" ? glassPerRound : observationsPerRound)) growing.push(key);
  const cpu = median(idle, 5);
  const initialMiB = median(idle.slice(0, 3), 7),
    finalMiB = median(idle.slice(-3), 7);
  const leaks = Math.max(...heap.map((row) => row[8]));
  return {
    rounds,
    samples: idle.length,
    heapSamples: heap.length,
    cpu,
    initialMiB,
    finalMiB,
    leaks,
    trends,
    records,
    growing,
    passed:
      cpu <= 1 &&
      Math.round((finalMiB - initialMiB) * 1024 * 1024) <= growthLimitMiB * 1024 * 1024 &&
      leaks === 0 &&
      !growing.length,
  };
}

/**
 * Each sample contains the time, process ID, resident memory in KiB, CPU percentage, file descriptor count, and thread
 * count. Insufficient samples or a process restart fail the check.
 */
export function verifySoak(summary, output) {
  const elapsed = summary.finishTime - summary.startTime;
  if (!Number.isFinite(elapsed) || elapsed < 3600)
    throw new Error("The virtual machine did not complete one hour of continuous soak testing.");
  const rows = output
    .trim()
    .split("\n")
    .map((line) => {
      if (!/^Layerglass sample (?:\d+ ){3}\d+(?:\.\d+)? \d+ \d+$/.test(line))
        throw new Error("Missing a valid process sample.");
      const point = line.split(" ").slice(2).map(Number);
      if (!point.every(Number.isFinite)) throw new Error("Invalid process sample.");
      return point;
    });
  // Require at least 120 samples spanning at least 59 minutes, with no gap longer than 60 seconds.
  if (
    rows.some(
      ([time, pid, rss, , descriptors, threads], index) =>
        !pid ||
        !rss ||
        !descriptors ||
        !threads ||
        (index > 0 && (time <= rows[index - 1][0] || time - rows[index - 1][0] > 60)),
    )
  )
    throw new Error("Process samples are missing, duplicated or interrupted.");
  if (rows.length < 120 || rows.at(-1)[0] - rows[0][0] < 3540 || new Set(rows.map((row) => row[1])).size !== 1) {
    throw new Error("The process changed or there are too few soak test samples.");
  }
  // Samples and the Xcode summary use the guest clock. Allow up to a minute of difference at each boundary for process
  // startup, exit, and rounding.
  if (Math.abs(rows[0][0] - summary.startTime) > 60 || Math.abs(rows.at(-1)[0] - summary.finishTime) > 60)
    throw new Error("Process samples fall outside the test interval.");
  // Use elapsed time to select the first and last ten minutes. Report only the distributions. RSS includes system and
  // reclaimable memory, so growth alone can't establish a leak.
  const first = rows.filter(([time]) => time - rows[0][0] < 600);
  const last = rows.filter(([time]) => rows.at(-1)[0] - time < 600);
  const rss = (points) => median(points, 2) / 1024;
  // The mix of active and idle samples affects the overall median. Report zero-CPU samples separately without assuming
  // the process was idle.
  const zeroCpu = (points) => {
    const subset = points.filter((row) => row[3] === 0);
    return { samples: subset.length, medianMiB: subset.length ? rss(subset) : null };
  };
  return {
    samples: rows.length,
    initialMiB: rss(first),
    finalMiB: rss(last),
    peakMiB: Math.max(...rows.map((row) => row[2])) / 1024,
    firstZeroCpu: zeroCpu(first),
    lastZeroCpu: zeroCpu(last),
    medianCpuPercent: median(rows, 3),
    initialDescriptors: median(first, 4),
    finalDescriptors: median(last, 4),
    peakThreads: Math.max(...rows.map((row) => row[5])),
  };
}
