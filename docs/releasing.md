# Releasing the Mac app

Use the same `Layerglass.zip` for acceptance checks, signing the update and uploading the release. Use the host's Release build only for regression tests and the update rehearsal. The virtual machine builds the release package separately.

The package supports both Apple silicon and Intel. It has an ad hoc signature and enables Hardened Runtime. Apple hasn't notarized it. The app gets updates from the latest GitHub release that isn't a prerelease. See [Installation and updates](specs/updates.md) for how signing works.

## The first release

- [ ] In the installation sections of the [English README](../README.md#installation) and [Chinese README](../README.zh-CN.md#安装), remove the `> [!NOTE]` marker and the instruction to build from source first. Keep the download and verification steps.
- [ ] Remove the same `> [!NOTE]` block from both the [English installation guide](install.md) and the [Chinese installation guide](install.zh-CN.md).
- [ ] Update the [Roadmap](roadmap.md). Replace the first release preparations with the released version and a download link. Keep the checks for the next public upgrade.
- [x] The private key for signing updates has a backup. Keep signing with the private key that matches the existing public key.

## Prepare the version

- [ ] In the [Xcode project](../apps/macos/Layerglass.xcodeproj/project.pbxproj), make sure `MARKETING_VERSION` and `CURRENT_PROJECT_VERSION` match across the main app and the updater. Sparkle compares builds by `CURRENT_PROJECT_VERSION`. Increase it for every release.
- [ ] Record the version, date and changes users will see in the [Changelog](../CHANGELOG.md).
- [ ] Verify the scope of support in the [Product specifications](specs/README.md) and the [security policy](../SECURITY.md). If we still maintain only the latest code, keep that qualification.
- [ ] Check the source and package contents for this release. Exclude personal paths, real sessions, credentials and private keys. Follow [First build](../CONTRIBUTING.md#first-build) from a fresh clone and check the CI results for the same commit.
- [ ] Use an account without maintainer access to check the repository's [private reporting form on GitHub](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/report-privately). Verify that you can open it from **Security › Report a vulnerability**, the [security policy](../SECURITY.md) and the [issue chooser](../.github/ISSUE_TEMPLATE/config.yml).
- [ ] Preview all three issue forms. Use a fictional Windows bug, an incorrect rule and a feature request to check the required fields and privacy reminders. Check the link for reporting misconduct to GitHub in the [code of conduct](../CODE_OF_CONDUCT.md).

## Regression tests and update rehearsal

- [ ] Record the commit, tag and toolchain. Check the host's Release build as described in [Full regression with one build](testing.md#full-regression-with-one-build).
- [ ] Manually run [macOS 26 UI tests](../.github/workflows/macos-ui.yml) on the same commit. Verify that both UI test runs pass on the oldest supported system.
- [ ] Run `pnpm check:mac:update`. For a standalone rehearsal, run `pnpm check:mac:build && pnpm check:mac:update` on the same commit to avoid using an old build.
- [ ] Record separate results for reopening after an upgrade, preserving preferences and checking for updates when the app is already up to date. Also record results for a modified appcast, a modified ZIP and a missing ZIP.

The [rehearsal script](../scripts/rehearse-update.mjs) takes the app from the host's `DerivedData.noindex`, replaces the version, public key and update URL, then re-signs the app ad hoc and packages it. It uses a temporary key to sign the update package and appcast. The script can check only the requests the local server receives. Check interrupted downloads, other outbound connections and the final download separately.

## Verify the ZIP before upload

- [ ] Before the first build, run `cargo fetch --locked` on the host to prepare the Rust dependencies.
- [ ] Run `pnpm build:mac:vm` on the same commit. If the host's Sparkle cache is missing or fails verification, the script [downloads Sparkle again](../scripts/sparkle.sh). The entire build inside the virtual machine runs offline.
- [ ] Use the [build script](../scripts/build-mac-vm.mjs) to check both architectures, the signature, entitlements and the ZIP checksums on the guest and host. A result of `build-only` confirms only that the build finished. The app still needs testing.
- [ ] Get `Layerglass.zip` from the directory under `apps/macos/Build/Preview/` named after the first 16 characters of the checksum. Record the actual path and the `version`, `build`, `architectures` and full `sha256` from `build.json` in that directory. See `sources.sha256` for the build inputs.
- [ ] Complete each check below in a clean virtual machine. Repeat the acceptance checks if you rebuild the ZIP.

- [ ] Keep the quarantine flag on the download. Follow the instructions in both languages in the README and installation guide. Verify that you can check the source and checksum. Confirm that the first launch prompt, steps to open the app in macOS, minimum system version, architectures and app version match the documentation.
- [ ] Use fictional projects and sessions, then reopen the app. Check that it retains the language, appearance, registered folders and suggestion history. Verify that temporary access has expired and previously revealed secrets are hidden again.
- [ ] Start an edit in a fictional project. Ask the app to quit while it can save preferences normally. Check that it waits for the tool to stop before quitting. Reopen the app and verify that you can see the interruption and any edits already made.
- [ ] In an isolated environment, make the app fail to save pending preference changes. Ask the app to quit during an edit and click **Cancel** in the prompt. Verify that the app and the editing task both keep running.
- [ ] While the app still can't save preferences, trigger a quit through the actual update process. Click **Cancel** in the prompt. Verify that the old version keeps running and the updater leaves the app in place. This check requires a real update.
- [ ] In a separate update test, simulate a connection dropping partway through the download. Installation should stop and the original app should remain usable.
- [ ] Independently monitor network access during launch, browsing and update checks. Browsing should make no network requests. Checking for updates should access release assets without sending configuration, paths or account information.

- [ ] For each check, record the environment, result and reason for any omission. In the first release notes, group sanitized performance measurements and the scope of hands-on tool testing by commit and environment. Keep results that missed targets and comparisons with the native reference window. Preserve labels showing when tests used **Reduce Motion** or a simulated service.

## Sign the update

Keep the private key in the maintainer's login keychain. Never put it in the repository, a template, logs, CI or the app. If you lose it, installed versions won't be able to verify the next update.

- [ ] Check [`SUPublicEDKey`](../apps/macos/Layerglass-Info.plist) against its private key and confirm that the offline backup still works. Use `generate_keys --account layerglass` only to generate the first key. Before changing keys, rehearse an upgrade from the old version to the new one.
- [ ] Put the ZIP that passed acceptance checks and the release notes, `Layerglass.md`, in an empty directory. On the computer that holds the private key, use the tools from the [pinned version](../scripts/sparkle.sh) of the [Sparkle distribution](https://github.com/sparkle-project/Sparkle/releases). Run the following command in that directory, replacing the example tag with this release's tag.

```sh
generate_appcast --account layerglass --embed-release-notes \
  --download-url-prefix https://github.com/Astrix74/layerglass/releases/download/v0.1.0/ .
```

- [ ] Check the app identifier, build number, download URL and signature in `appcast.xml`.

## Publish and verify

- [ ] Create a draft GitHub release and upload the appcast and the ZIP that passed acceptance checks. List the full SHA-256 checksum next to the ZIP. Include the minimum system version, installation steps from both READMEs and release notes.
- [ ] Confirm that GitHub treats this as the [latest release](https://docs.github.com/en/rest/releases/releases#get-the-latest-release). Prereleases don't appear at the `releases/latest` URL the app checks.
- [ ] Download the files again from the public URLs and compare the ZIP checksum and appcast with the originals.
- [ ] If there's a previous public version, upgrade from it to this release. Verify that the app is replaced, reopens and retains its data. For the first release, record "No previous public version" and check the first public upgrade with the next release.
- [ ] Leave published files unchanged. If you find a problem, publish a fix with a higher version number.
