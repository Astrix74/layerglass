// Checks the main app's Swift sources for known networking and process launch APIs. The app reads configuration and
// sessions locally. Browsing sends no requests and runs no commands. Adding network or execution capabilities requires
// updating the product definition and security documentation before changing this list.
import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../", import.meta.url));
/** Scans only the app target. Tests and performance scripts use fixtures and may simulate external behavior. */
const FOLDERS = ["apps/macos/Layerglass"];
const FORBIDDEN = new RegExp(
  [
    // HTTP and network sessions. The pattern also matches related types with prefixes or suffixes, such as NSURLSession
    // and URLSessionConfiguration.
    "URLSession",
    // Connections and listeners in the Network framework.
    "NWConnection",
    "import\\s+Network\\b",
    // A separate updater in the app bundle handles updates. The main app doesn't load Sparkle.
    "import\\s+Sparkle\\b",
    // Process creation through Foundation and POSIX. Negative lookbehind excludes system API calls such as .system( and
    // identifiers ending in Process.
    "(?<![.\\w])Process(?:\\s*\\(|\\.init\\b)",
    "NSTask",
    "posix_spawn",
    "(?<![.\\w])system\\s*\\(",
    "popen\\s*\\(",
    "execv[pe]?\\b",
    "execl[pe]?\\b",
    // Entry points that ask the system to run scripts.
    "NSAppleScript",
  ].join("|"),
);

/** Every Swift file under `dir`. */
function swiftFiles(dir) {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return swiftFiles(path);
    return path.endsWith(".swift") ? [path] : [];
  });
}

test("the known ways of reaching the network or launching a program are recognised", () => {
  for (const line of [
    "let session = URLSession(configuration: options)",
    "let legacy = NSURLSession(configuration: nil)",
    "let stream = NWConnection(host: endpoint, using: .tcp)",
    "import Network",
    "import Sparkle",
    "let task = Process()",
    "let task = Process.init()",
    "let legacy = NSTask()",
    "posix_spawn(&pid, path, nil, nil, argv, environment)",
    "posix_spawnp(&pid, tool, nil, nil, args, environment)",
    'let status = system("/usr/bin/tool")',
    'let file = popen("ls", "r")',
    "execv(path, argv)",
    "execve(path, argv, environment)",
    "let script = NSAppleScript(source: source)",
  ]) {
    assert.ok(FORBIDDEN.test(line), line);
  }
  // Avoid false positives for reading the environment, asking the system to open a document, or choosing a font.
  for (const line of [
    "ProcessInfo.processInfo.environment",
    "NSWorkspace.shared.open(page)",
    ".font(.system(size: size * Layout.badgeTextRatio, weight: .bold))",
    'String(localized: "Executable referenced by the command")',
    "let start = ProcessInfo.processInfo.systemUptime",
  ]) {
    assert.ok(!FORBIDDEN.test(line), line);
  }
});

test("no Swift file in the app opens a connection or starts a program", () => {
  const found = FOLDERS.flatMap((folder) => swiftFiles(join(root, folder)))
    .map((path) => [path.slice(root.length), readFileSync(path, "utf8")])
    .flatMap(([path, source]) => {
      const hit = source.match(FORBIDDEN);
      return hit ? [`${path} (${hit[0]})`] : [];
    });
  assert.deepEqual(found, []);
});
