// The sandbox and fictional home folder shared by comparisons with actual command-line programs.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";

/**
 * Native tools read only synthetic configuration. The sandbox blocks access to the network, the user's real home
 * directory, system policy directories, and keychain services. It also blocks opening web pages and writing outside the
 * test root except to `/dev/null`. It permits reads from `folder`, the directory of files bundled with the program. The
 * `loopback` option allows connections to local loopback addresses, including services run by other processes.
 */
export function offline(root, native, { folder, loopback = false } = {}) {
  const extra = [
    ...(folder ? [`(allow file-read* (subpath ${JSON.stringify(folder)}))`, "(allow file-read-metadata)"] : []),
    ...(loopback ? ['(allow network* (local ip "localhost:*") (remote ip "localhost:*"))'] : []),
  ];
  return `(version 1)
(allow default)
(deny network*)
(deny lsopen)
(deny process-exec (literal "/usr/bin/open") (literal "/usr/bin/osascript"))
(deny file-read* (subpath "/Users") (subpath ${JSON.stringify(homedir())}) (subpath "/Library/Application Support/ClaudeCode"))
(deny file-read* (subpath "/private/etc/codex") (subpath "/Library/Managed Preferences"))
(allow file-read* (literal ${JSON.stringify(native)}))
(deny file-write* (require-not (subpath ${JSON.stringify(root)})))
(allow file-write* (literal "/dev/null"))
(deny mach-lookup (global-name "com.apple.securityd"))
${extra.join("\n")}`;
}

/**
 * Gives both sides the same temporary project. Swift reads from a temporary HOME and an empty system root. The native
 * tool receives only a minimal environment.
 */
export function fixture(root, program, system) {
  const home = join(root, "home");
  const repo = join(home, "repo");
  const project = join(repo, "app");
  const put = (name, text) => {
    const file = join(home, name);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, text);
  };
  const page = (flag, ...options) =>
    JSON.parse(
      execFileSync(program, [home, flag, ...options], {
        env: { HOME: home, LAYERGLASS_TEST_SYSTEM_ROOT: system },
        encoding: "utf8",
      }),
    );
  return { home, repo, project, put, page };
}
