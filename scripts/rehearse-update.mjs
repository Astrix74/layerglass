// Rehearses an in-app update in a disposable virtual machine. Updates from an older version to a newer one, then tries
// several cases where installation should fail.
//
//   pnpm check:mac:build && pnpm check:mac:update
//
// Both versions come from the current Release build with different version numbers. They use temporary signing keys and
// an update URL inside the virtual machine. The actual private key and release URL are never needed. The older version
// uses the Chinese interface and saves one preference to check that settings survive the update.
import { execFileSync } from "node:child_process";
import { generateKeyPairSync } from "node:crypto";
import { appendFileSync, cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { verifySignature } from "./mac-candidate.mjs";
import { capture, withTestDesktop } from "./mac-guest.mjs";
import { meters } from "./mac-meters.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));
const release = join(root, "apps/macos/Build/DerivedData.noindex/Build/Products/Release/Layerglass.app");
const identifier = "io.github.astrix74.layerglass";
const updater = `${identifier}.updater`;
const feed = "http://localhost:8765/";
const versions = { old: ["0.0.1", "0"], new: ["99.0", "99"] };

const scratch = mkdtempSync(join(tmpdir(), "layerglass-update-"));
/**
 * Runs a command and returns its output. Uses a temporary home folder as well because Sparkle tools cache files there.
 */
const run = (command, ...args) =>
  execFileSync(command, args, { ...capture, env: { ...process.env, HOME: scratch, CFFIXED_USER_HOME: scratch } });

/** Changes the version number, public key, and update URL, then signs everything again from the inside out. */
function makeVersion(name, publicKey) {
  const [version, build] = versions[name];
  const app = join(scratch, name, "Layerglass.app");
  run("ditto", release, app);
  const helper = join(app, "Contents/Helpers/Layerglass Updater.app");
  for (const [bundle, entitlements] of [
    [helper, "Updater.entitlements"],
    [app, "Layerglass.entitlements"],
  ]) {
    const info = join(bundle, "Contents/Info.plist");
    const values = JSON.parse(run("plutil", "-convert", "json", "-o", "-", info));
    Object.assign(values, {
      CFBundleShortVersionString: version,
      CFBundleVersion: build,
      // Allow local HTTP addresses only for the rehearsal.
      NSAppTransportSecurity: { NSAllowsLocalNetworking: true },
    });
    if (bundle === app) Object.assign(values, { SUPublicEDKey: publicKey, SUFeedURL: `${feed}appcast.xml` });
    writeFileSync(info, JSON.stringify(values));
    run("plutil", "-convert", "xml1", info);
    const rights = join(root, "apps/macos", entitlements);
    run("codesign", "--force", "--sign", "-", "--options", "runtime", "--entitlements", rights, bundle);
  }
  verifySignature(app);
  return app;
}

/**
 * Prepares the older version and four sites for transfer to the virtual machine. One provides a working update and
 * three provide updates that can't be installed.
 */
function prepare() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const raw = (key, field) => Buffer.from(key.export({ format: "jwk" })[field], "base64url").toString("base64");
  makeVersion("old", raw(publicKey, "x"));
  const good = join(scratch, "good");
  const archive = "Layerglass.zip";
  mkdirSync(good);
  run(
    "ditto",
    "-c",
    "-k",
    "--sequesterRsrc",
    "--keepParent",
    makeVersion("new", raw(publicKey, "x")),
    join(good, archive),
  );
  const version = readFileSync(join(root, "scripts/sparkle.sh"), "utf8").match(/^version=(.+)$/m)[1];
  run("tar", "-xf", join(root, `target/sparkle/Sparkle-${version}.tar.xz`), "-C", scratch, "./bin/generate_appcast");
  const secret = join(scratch, "secret");
  writeFileSync(secret, raw(privateKey, "d"), { mode: 0o600 });
  run(join(scratch, "bin/generate_appcast"), "--ed-key-file", secret, "--download-url-prefix", feed, good);
  for (const name of ["changed-archive", "changed-feed", "missing-archive"])
    cpSync(good, join(scratch, name), { recursive: true });
  appendFileSync(join(scratch, "changed-archive", archive), "x");
  const changed = join(scratch, "changed-feed/appcast.xml");
  writeFileSync(changed, readFileSync(changed, "utf8").replace("<title>Layerglass</title>", "<title>Other</title>"));
  rmSync(join(scratch, "missing-archive", archive));
  const { options, sources } = meters.UpdateDriver;
  const output = ["-o", join(scratch, "UpdateDriver")];
  const target = ["-target", `${process.arch === "arm64" ? "arm64" : "x86_64"}-apple-macosx26.0`];
  run("xcrun", "swiftc", "-O", ...target, ...options, ...sources.map((source) => join(root, source)), ...output);
}

/**
 * Runs every step inside the virtual machine. Stops at the first unexpected result and displays the text in the update
 * window at that moment.
 */
function rehearse(guest, transfer) {
  const work = transfer([
    "-C",
    scratch,
    "UpdateDriver",
    "old",
    "good",
    "changed-archive",
    "changed-feed",
    "missing-archive",
  ]);
  const app = "/Applications/Layerglass.app";
  const shell = (command) => guest(["/bin/sh", "-c", command], capture).trim();
  const drive = (...args) => guest([`${work}/UpdateDriver`, ...args], capture);
  const step = (name, action) => {
    try {
      action();
      console.log("PASS", name);
    } catch (error) {
      console.log("FAIL", name, "\n", drive(updater, "texts"));
      throw error;
    }
  };
  /** Checks the installed version, verifies that the signature is intact, and confirms that the app is running. */
  const installed = (name) =>
    shell(
      `test "$(plutil -extract CFBundleShortVersionString raw ${app}/Contents/Info.plist)" = ${versions[name][0]} && codesign --verify --deep --strict ${app} && pgrep -x Layerglass`,
    );
  /** Installs the older version, serves `site`, opens the app, then chooses "Check for Updates…". */
  const check = (site) => {
    shell(
      `pkill -f "http.server 8765"; pkill -x Layerglass; pkill -x "Layerglass Updater"; sleep 1; rm -rf ${app}; ditto ${work}/old/Layerglass.app ${app}; (python3 -m http.server 8765 --bind localhost --directory ${work}/${site} >> ${work}/requests.txt 2>&1 &); until nc -z localhost 8765 2>/dev/null; do sleep 0.2; done; open ${app}`,
    );
    drive(identifier, "menu", "检查更新…");
  };
  shell(
    `defaults write ${identifier} AppleLanguages -array zh-Hans; defaults write ${identifier} ShowInMenuBar -bool false`,
  );

  step("Finds and downloads an update, then waits for confirmation to install it.", () => {
    check("good");
    drive(updater, "press", "安装更新");
    drive(updater, "press", "安装并重启应用");
  });
  step("Reopens the updated app with the same language and preferences.", () => {
    drive(updater, "gone");
    drive(identifier, "wait", "概览");
    installed("new");
    shell(`test "$(defaults read ${identifier} ShowInMenuBar)" = 0`);
  });
  step("Reports that the app is up to date on the next check.", () => {
    drive(identifier, "menu", "检查更新…");
    drive(updater, "wait", "最新版");
    drive(updater, "press", "好");
    drive(updater, "gone");
  });
  for (const [site, name] of [
    ["changed-archive", "the archive has changed"],
    ["missing-archive", "the archive is unavailable"],
    ["changed-feed", "the update feed has changed"],
  ]) {
    step(`Skips installation when ${name} and keeps the old version running.`, () => {
      check(site);
      if (site !== "changed-feed") drive(updater, "press", "安装更新");
      drive(updater, "wait", "错误");
      installed("old");
      drive(updater, "press", "取消更新");
      drive(updater, "gone");
    });
  }
  step("Requests only the update feed and the archive.", () => {
    const requests = shell(`cat ${work}/requests.txt`).match(/"[A-Z]+ [^"]*"/g);
    const other = requests.filter((line) => !/^"GET \/(appcast\.xml|Layerglass\.zip) HTTP/.test(line));
    if (other.length) throw new Error(`Unexpected requests: ${other}`);
  });
}

try {
  prepare();
  await withTestDesktop(rehearse);
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
