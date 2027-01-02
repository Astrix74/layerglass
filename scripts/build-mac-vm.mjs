// Sends uncommitted app sources and offline build dependencies to a disposable clone of the shared template. Retrieves
// only the verified local preview package and its build record.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  cpSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { verifySignature } from "./mac-candidate.mjs";
import { withTestDesktop } from "./mac-guest.mjs";

/**
 * The build depends only on the project directory and the installed Rust toolchain. The template keeps no per-project
 * caches.
 */
const root = fileURLToPath(new URL("../", import.meta.url));
const project = "apps/macos/Layerglass.xcodeproj";
/** The timeout in milliseconds for a cold build targeting both architectures. */
const timeout = 25 * 60 * 1000;
/** Limits the size of the local preview app returned from the build so unexpected output can't exhaust memory. */
const maxZipBytes = 64 * 1024 * 1024;
/** Identifies the exact bytes of the frozen manifest and the returned package. */
const hash = (bytes) => createHash("sha256").update(bytes).digest("hex");

/** Checks each parent directory in turn and rejects links under the root that point to other workspaces. */
function requireFolder(base, folder) {
  let current = base;
  for (const part of folder.split("/")) {
    current = join(current, part);
    if (!lstatSync(current).isDirectory()) throw new Error(`${folder} is not a regular directory.`);
  }
}

/**
 * Only Rust tests read these records. The build skips only known test files. All other inputs still require
 * registration.
 */
const TEST_RECORDS =
  /^crates\/(?:layerglass-core\/tests\/(?:tool_reports\/(?:all|antigravity|claude|codex|kimi|openclaw|opencode|zcode)|native_checks\/(?:antigravity|kimi|opencode|openclaw|zcode))\.json|layerglass-app\/tests\/suggestion_quality\/cases\/[\w-]+\.json|layerglass-review\/tests\/unit\/fixtures\/v\d+\.(?:json|sql))$/;

/**
 * Restricts where each kind of file can appear. Private project settings and local configuration stay out of the build
 * even if their extensions match.
 */
function sourceFile(path) {
  if (path.startsWith("apps/macos/Layerglass/")) {
    return (
      path.endsWith(".swift") ||
      /^apps\/macos\/Layerglass\/Resources\/(?:[^/]+\.xcstrings|ThirdPartyLicenses\.txt|.+\.xcassets\/(?:.+\/)?Contents\.json|AppIcon\.icon\/(?:icon\.json|Assets\/[^/]+\.png))$/.test(
        path,
      )
    );
  }
  return (
    path.endsWith(".rs") ||
    /^(crates\/[\w-]+|apps\/windows)\/(Cargo|clippy)\.toml$/.test(path) ||
    path === "apps/windows/resources/Layerglass.png" ||
    /^crates\/layerglass-core\/catalog\/[\w-]+\/(?:kinds|settings|requirements|terminal|agent|fields|keybindings)\.json$/.test(
      path,
    ) ||
    /^crates\/layerglass-review\/prompts\/(?:(?:review|revise|change)\.md|schema\.json)$/.test(path) ||
    path === "crates/layerglass-review/src/store/schema.sql" ||
    path === "apps/macos/Updater/UpdaterApp.swift" ||
    /^crates\/layerglass-app\/tests\/swift\/[\w.-]+\.swift$/.test(path)
  );
}

/**
 * Enumerates build inputs from actual directories. Excludes directory links, unknown files, and personal data from the
 * temporary copy.
 */
export function buildFiles(base) {
  const files = [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "scripts/core-swift.sh",
    "scripts/sparkle.sh",
    `${project}/project.pbxproj`,
    `${project}/xcshareddata/xcschemes/Layerglass.xcscheme`,
    "apps/macos/Layerglass-Info.plist",
    "apps/macos/Layerglass.entitlements",
    "apps/macos/Updater-Info.plist",
    "apps/macos/Updater.entitlements",
  ];
  function visit(folder) {
    requireFolder(base, folder);
    for (const entry of readdirSync(join(base, folder), { withFileTypes: true })) {
      if (entry.name === ".DS_Store") continue;
      const path = join(folder, entry.name);
      if (entry.name.startsWith(".") || /[\r\n\\]/.test(path) || entry.isSymbolicLink()) {
        throw new Error(`Can't verify build input ${path}.`);
      }
      if (entry.isFile() && TEST_RECORDS.test(path)) continue;
      if (entry.isDirectory()) visit(path);
      else if (entry.isFile() && sourceFile(path)) files.push(path);
      else throw new Error(`Unregistered build input: ${path}`);
    }
  }
  for (const folder of ["crates", "apps/windows", "apps/macos/Layerglass", "apps/macos/Updater"]) visit(folder);
  return files.sort();
}

/**
 * The same manifest freezes the host inputs, verifies them before and after the guest build, and identifies the
 * uncommitted sources in the build record.
 */
export function manifest(base, files) {
  return files
    .map((path) => {
      requireFolder(base, dirname(path));
      const file = join(base, path);
      if (!lstatSync(file).isFile()) throw new Error(`${path} is not a regular file.`);
      return `${hash(readFileSync(file))}  ${path}\n`;
    })
    .join("");
}

/** Excludes only Windows targets from the Rust toolchain. Keeps all Windows packages in the dependency graph. */
export function excludeTarget(name) {
  return `--exclude=${name}/lib/rustlib/*-pc-windows-*`;
}

/**
 * Cargo collects dependencies offline using the lockfile. Stages only the rustup executable and the pinned compiler,
 * leaving the user's Cargo settings and credentials behind.
 */
function stage(work, files, inputs) {
  const src = join(work, "src");
  for (const path of files) {
    const copy = join(src, path);
    mkdirSync(dirname(copy), { recursive: true });
    copyFileSync(join(root, path), copy);
  }
  if (manifest(src, files) !== inputs) throw new Error("Build inputs changed during the copy.");
  writeFileSync(join(work, "sources.sha256"), inputs);
  execFileSync("cargo", ["vendor", "--offline", "--locked", "--versioned-dirs", "-q", "../vendor"], { cwd: src });
  mkdirSync(join(src, ".cargo"));
  writeFileSync(
    join(src, ".cargo/config.toml"),
    '[net]\noffline = true\n[source.crates-io]\nreplace-with = "vendor"\n[source.vendor]\ndirectory = "../vendor"\n',
  );
  // The guest script finds the archive here, verifies its checksum, and extracts it without using the network.
  execFileSync(join(root, "scripts/sparkle.sh"), [join(work, "sparkle")]);
  cpSync(join(root, "target/sparkle"), join(src, "target/sparkle"), { recursive: true });
  const toolchain = dirname(
    dirname(execFileSync("rustup", ["which", "cargo"], { cwd: root, encoding: "utf8" }).trim()),
  );
  const name = basename(toolchain);
  if (!/^\d+\.\d+\.\d+-aarch64-apple-darwin$/.test(name))
    throw new Error("Use the Rust toolchain pinned for Apple silicon.");
  const cargoHome = process.env.CARGO_HOME || join(homedir(), ".cargo");
  copyFileSync(join(cargoHome, "bin/rustup"), join(work, "rustup"));
  const bundle = join(work, "inputs.tar.gz");
  execFileSync(
    "tar",
    [
      "-czf",
      bundle,
      excludeTarget(name),
      "-C",
      work,
      "src",
      "sources.sha256",
      "vendor",
      "rustup",
      "-C",
      dirname(toolchain),
      name,
    ],
    { env: { ...process.env, COPYFILE_DISABLE: "1" } },
  );
  return { bundle, name };
}

/** Build tools in the guest use this run's directory and skip Cargo settings for other projects in the template. */
const build = `
cd "$1"
export CARGO_HOME="$1/cargo-home" RUSTUP_HOME="$1/rustup-home"
mkdir -p "$CARGO_HOME/bin" "$RUSTUP_HOME/toolchains"
mv "$2" "$RUSTUP_HOME/toolchains/"
mv rustup "$CARGO_HOME/bin/"
export PATH="$CARGO_HOME/bin:/usr/bin:/bin:/usr/sbin:/sbin"
for tool in cargo rustc rustdoc; do ln -s rustup "$CARGO_HOME/bin/$tool"; done
cd src
shasum -a 256 -c ../sources.sha256 --status
xcodebuild -license check
xcodebuild -checkFirstLaunchStatus
{ sw_vers; xcodebuild -version; xcrun swiftc --version; rustc -Vv; cargo -V; } | tee ../tools.txt
rustup target list --installed
cargo metadata --offline --locked --format-version 1 --filter-platform aarch64-apple-darwin --filter-platform x86_64-apple-darwin > /dev/null
echo "Dependencies verified. Starting xcodebuild."
xcodebuild -quiet -project apps/macos/Layerglass.xcodeproj -scheme Layerglass -configuration Release \\
  -destination generic/platform=macOS -derivedDataPath "$1/DerivedData" CARGO_HOME="$CARGO_HOME" RUSTUP_HOME="$RUSTUP_HOME" build
shasum -a 256 -c ../sources.sha256 --status
cd "$1/DerivedData/Build/Products/Release"
codesign --verify --strict -R '=identifier "io.github.astrix74.layerglass"' Layerglass.app
lipo -archs Layerglass.app/Contents/MacOS/Layerglass
ditto -c -k --norsrc --keepParent Layerglass.app "$1/Layerglass.zip"
`;

/**
 * Allows a single app at the root of the preview package. Preserves directory entries and rejects path traversal and
 * duplicate files.
 */
export function checkEntries(entries) {
  const seen = new Set();
  for (const path of entries) {
    if (
      !path.startsWith("Layerglass.app/") ||
      path.includes("\\") ||
      /(^|\/)\.\.?(\/|$)/.test(path) ||
      seen.has(path)
    ) {
      throw new Error("The preview archive contains an unexpected entry.");
    }
    seen.add(path);
  }
  if (!seen.has("Layerglass.app/Contents/MacOS/Layerglass"))
    throw new Error("The preview archive is missing the main executable.");
}

/**
 * Rechecks the ZIP, the extracted app's signature, and both architectures after transfer. Places nothing in the
 * candidate directory until all checks pass.
 */
async function compile(work, bundle, name) {
  return withTestDesktop((guest, transfer) => {
    const remote = transfer(readFileSync(bundle));
    console.log("Offline inputs verified. Building a universal Release in the Tart clone.");
    guest(["/bin/bash", "-euo", "pipefail", "-c", build, "build", remote, name], { timeout });
    const capture = { stdio: ["ignore", "pipe", "inherit"], encoding: "utf8" };
    const expected = guest(["shasum", "-a", "256", join(remote, "Layerglass.zip")], capture).split(/\s+/)[0];
    const zip = guest(["cat", join(remote, "Layerglass.zip")], {
      stdio: ["ignore", "pipe", "inherit"],
      maxBuffer: maxZipBytes,
    });
    if (hash(zip) !== expected) throw new Error("The ZIP checksums on the virtual machine and the host differ.");
    const archive = join(work, "Layerglass.zip");
    writeFileSync(archive, zip);
    checkEntries(execFileSync("unzip", ["-Z1", archive], { encoding: "utf8" }).trimEnd().split("\n"));
    execFileSync("ditto", ["-x", "-k", archive, join(work, "unpack")]);
    const app = join(work, "unpack/Layerglass.app");
    const architectures = verifySignature(app);
    const version = (key) =>
      execFileSync("plutil", ["-extract", key, "raw", join(app, "Contents/Info.plist")], { encoding: "utf8" }).trim();
    return {
      architectures,
      version: version("CFBundleShortVersionString"),
      build: version("CFBundleVersion"),
      sha256: expected,
      tools: guest(["cat", join(remote, "tools.txt")], capture).trim(),
    };
  });
}

/**
 * Publishes only to a separate local directory named by digest, leaving earlier acceptance builds and installed apps
 * untouched.
 */
async function main() {
  const workflow = hash(manifest(root, ["scripts/build-mac-vm.mjs", "scripts/mac-guest.mjs"]));
  const files = buildFiles(root);
  const inputs = manifest(root, files);
  const work = mkdtempSync(join(tmpdir(), "layerglass-vm-"));
  try {
    console.log(
      `Prepared ${files.length} project ${files.length === 1 ? "file" : "files"} for the offline build. Source manifest hash: ${hash(inputs)}`,
    );
    const { bundle, name } = stage(work, files, inputs);
    console.log("Packaged the offline toolchain and dependencies. Starting a disposable clone.");
    const result = await compile(work, bundle, name);
    if (manifest(root, buildFiles(root)) !== inputs)
      throw new Error("Build inputs changed in the worktree. Run a new build.");
    const folder = join(root, "apps/macos/Build/Preview");
    mkdirSync(folder, { recursive: true });
    const out = join(folder, result.sha256.slice(0, 16));
    if (existsSync(out)) throw new Error(`A candidate already exists at ${out}.`);
    const pending = mkdtempSync(join(folder, ".partial-"));
    try {
      copyFileSync(join(work, "Layerglass.zip"), join(pending, "Layerglass.zip"));
      writeFileSync(join(pending, "sources.sha256"), inputs);
      writeFileSync(
        join(pending, "build.json"),
        `${JSON.stringify({ ...result, source: hash(inputs), workflow, template: "codex-tart", verification: "build-only" }, null, 2)}\n`,
      );
      renameSync(pending, out);
    } finally {
      if (existsSync(pending)) rmSync(pending, { recursive: true, force: true });
    }
    console.log("Local preview archive", join(out, "Layerglass.zip"), result);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

if (import.meta.main) await main();
