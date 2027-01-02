# Installation and updates

Once Layerglass is released, you can download the Mac app from the GitHub releases page. Layerglass checks for updates only when you choose **Layerglass › Check for Updates…**. The check sends no system information.

## Opening the app for the first time

The release page lists the minimum macOS version, release notes and SHA-256 checksum for `Layerglass.zip`. Verify the source and checksum, unzip the archive, drag `Layerglass.app` to **Applications** and open it from there. On systems set to Simplified Chinese, the app appears as "层镜".

The app uses an ad hoc signature and Apple hasn't notarized it. If macOS displays a warning, follow [First launch](../install.md#first-launch) or [Apple's instructions](https://support.apple.com/zh-cn/guide/mac-help/mh40616/mac).

## What happens during an update

1. If an update is available, you see the release notes first. You can install it, decide later or skip this version.
2. Once you confirm the installation, the updater downloads the update and verifies its signature. It then quits the app, replaces it and reopens it.
3. Your language, appearance, added folders and suggestion history carry over. Temporary project access and any revealed secret values don't carry over.

## Why the updater runs separately

The main app can read secrets and folders you've granted access to, so it stays offline. [Sparkle](https://sparkle-project.org/documentation/) supports [updating an app from another program](https://sparkle-project.org/documentation/bundles/). Layerglass runs Sparkle in a separate program inside the app bundle. That program handles only updates and never reads configuration or sessions.

With an ad hoc signature, macOS library validation prevents Sparkle from loading. Following [Sparkle's instructions](https://sparkle-project.org/documentation/#basic-setup), only the updater that loads Sparkle disables library validation. The main app keeps its protections.

| Component | Responsibility |
| --- | --- |
| [`UpdateCommand.swift`](../../apps/macos/Layerglass/App/UpdateCommand.swift) | The menu command starts the bundled updater and gives it the same interface language as the app. |
| [`Updater/`](../../apps/macos/Updater/) | `Layerglass Updater.app` lives in `Contents/Helpers`. It checks for updates and handles the download, verification and installation. It quits after one update cycle. |
| [`Layerglass-Info.plist`](../../apps/macos/Layerglass-Info.plist) | The updater reads the update URL, public key and switches from this file. |
| [`sparkle.sh`](../../scripts/sparkle.sh) | The script prepares the pinned version of Sparkle before compilation. If the build host has no cached copy or the copy fails verification, the script downloads it again. Only a failed check of the downloaded file stops the build. |

## How an update is verified

The update URL always points to `releases/latest/download/appcast.xml` in the public repository. Configuration files, projects and environment variables can't change it. Both the appcast and the package must carry our EdDSA signature. The updater verifies the package before extracting it. The app identifier in the appcast must also match.

For the steps maintainers follow to check the final package, sign the update and verify the public download, see [Releasing the Mac app](../releasing.md).
