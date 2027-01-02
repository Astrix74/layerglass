# Install Layerglass

English · [简体中文](install.zh-CN.md)

## Requirements

Use a Mac with Apple silicon or Intel running macOS 26 or later. The Windows client is an unfinished configuration preview.

## Download

> [!NOTE]
> The first ZIP isn't available yet. [Build from source](../CONTRIBUTING.md#first-build) for now. The following steps are for the release package.

1. Open the project's [latest GitHub release](https://github.com/Astrix74/layerglass/releases/latest).
2. Download `Layerglass.zip`. The **Source code** archives contain the source files.
3. Keep the ZIP until you've verified it.

## Verify the checksum

The SHA-256 checksum tells you whether your copy matches the file listed on the release page.

1. Open Terminal.
2. If the ZIP is in Downloads, run this command.

   ```sh
   shasum -a 256 "$HOME/Downloads/Layerglass.zip"
   ```

   If you saved it elsewhere, enter the command this way.

   1. Type `shasum -a 256` followed by a space.
   2. Drag the ZIP into Terminal.
   3. Press Return.

3. Compare the first 64 characters of the output with the SHA-256 value for `Layerglass.zip` on the same release.

**Stop if you don't trust the source or if any character differs.**

## First launch

Layerglass uses an ad hoc signature, which doesn't verify the developer's identity. Apple hasn't notarized the app.

1. Double-click the verified ZIP to extract the app.
2. Drag `Layerglass.app` to Applications.
3. Open Layerglass from Applications.

**If macOS says the app is damaged, contains malware or will harm your computer, stop.**

If macOS says Apple can't verify the app, continue only if you trust the source and verified the checksum.

1. Click **Done** in the alert. Avoid the blue default button, which moves the app to the Trash.
2. Open **System Settings › Privacy & Security** and scroll down to **Security**. Click **Open Anyway** next to the notice for Layerglass.
3. Click **Open Anyway** again in the next alert, then enter an administrator password or use Touch ID.

After that, Layerglass opens like any other app.

**Open Anyway** is usually available for about an hour after you try to open the app. Try opening it again if the button expires. On a managed Mac, contact your administrator.

Apple explains [why an app may be blocked](https://support.apple.com/102445) and [when you can open it](https://support.apple.com/guide/mac-help/mh40616/mac).

## Update

1. Choose **Layerglass › Check for Updates…** to start a manual check.
2. Read the release notes if an update is available.
3. Choose whether to install now, decide later or skip this version.

The updater verifies the signed update, replaces the app and reopens it. Your preferences, added folders and suggestion history carry over. Temporary project access ends and revealed credentials are hidden again.

## Local data

Layerglass stores its files in `~/Library/Application Support/io.github.astrix74.layerglass/`.

| File or folder | Contents |
| --- | --- |
| `preferences.json` | Appearance, last tool and configuration choices |
| `added-folders.json` | Paths to configuration folders you added |
| `improve.sqlite` | Reviews, suggestions, drafts, schedules, changes and backups for undo. Suggestions store quoted message excerpts, not full sessions. |
| `SessionCopies/` | Temporary copies of the original database and write-ahead log used to find projects or read sessions. These may contain full conversations and unmasked credentials. Layerglass removes them after use and cleans up any copies left by a crash the next time it creates one. |

Backups may contain secrets and have no separate encryption. Don't share the entire data folder. See [Local storage](../SECURITY.md#local-storage).

macOS stores the language, module and menu bar preferences separately.

## Uninstall

1. If you want to reverse an accepted change, [undo it](guide.md#undo-a-change) before removing Layerglass.
2. Choose **Layerglass › Quit Layerglass**.
3. Remove Layerglass from Applications.
4. Optionally, remove the [local data folder](#local-data) if you no longer need the records or backups.

**Deleting the database removes the backups you need to undo changes.** Removing the app doesn't reverse edits to your rules.
