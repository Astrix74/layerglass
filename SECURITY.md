# Security policy

Layerglass reads files that may contain credentials and can ask your coding tools to edit rules. We treat unexpected writes, unexpected program launches and leaked secrets as security bugs.

## Reporting a vulnerability

Choose [**Security › Report a vulnerability**](https://github.com/Astrix74/layerglass/security/advisories/new). Maintainers with access to private advisories can read your report. **If the form is unavailable, keep the details private and out of issues.**

Include the version or commit, reproduction steps and impact. Describe unexpected file reads or writes, program launches, network requests or secrets displayed or stored. Use fictional credentials.

## Supported versions

Layerglass has no stable release yet. Security fixes apply only to the latest code.

## Browsing on your Mac

Browsing settings and sessions works offline and leaves the originals untouched. Layerglass reads versions from installation records without running your tools, commands, hooks, plugins or MCP servers.

Layerglass opens files by IDs assigned during a scan. It skips network volumes and cloud files that still need to download.

Documentation links open in your browser. Only **Check for Updates…** starts the separate updater, which contacts the release site without reading your settings or sessions.

### Credentials

Layerglass masks recognized credentials before search, logging and review. Detection depends on key names, syntax and known formats. A secret without those clues may appear as ordinary text. That isn't a security bug, because browsing stays on your Mac and no set of patterns finds every password.

You can reveal values in configuration files. Copying a revealed value or dragging it to another app shares it with the destination. The session viewer always masks recognized credentials.

## When your coding tool runs

| Action | What happens |
| --- | --- |
| Request a review, send a message about a suggestion, ask for a draft or accept a suggestion | Layerglass runs your tool. A message asking to switch scope can trigger two runs. |
| Edit text, switch between saved drafts or restore a draft | Layerglass handles this locally without starting the tool. |
| Enable automatic review | Layerglass saves a schedule. When a review is due or overdue, the tool runs only if the review period contains eligible messages. You decide whether to accept suggestions. |

The schedule picks up where the last successful check left off. Manual reviews don't advance that point, so the same messages may be sent again. When **This Mac** takes over project schedules, it starts at the earliest project checkpoint and may resend messages already reviewed in other projects.

Before each run, Layerglass reads your environment through a login shell, which runs its startup files. If that fails or times out, Layerglass uses a minimal environment.

Layerglass starts the tool directly and never passes task content to the shell for execution.

Reviews and discussions request read-only access. Your tool may read other files, keep logs, use your account and quota, and send content to your model provider.

Layerglass disables hooks and MCP servers where possible. Antigravity CLI offers limited controls. Kimi Code may run hooks and start MCP servers even during read-only reviews.

## What the tool receives

**Reviews** include message excerpts, preceding actions and replies, relevant rules and summaries of skills, commands and hooks. Earlier suggestions may also be included, even if they concern other projects.

Layerglass doesn't attach command output or model reasoning directly. Text you paste into messages or your tool quotes in replies can still appear in excerpts.

Even a single-project review includes session titles, known project names, the configuration folder and relevant personal paths. Reviews for **This Mac** also list project folders.

**Discussions** include your draft, message, evidence and configuration for the target scope. Prior exchanges may still cover other projects after you switch scope.

**Accepting a suggestion** sends its title, rationale, uncertainties, scope, paths and proposed edits. Layerglass asks the tool to read the files first and edit only those listed.

**ZCode receives the entire prompt as a command-line argument.** Anyone who can inspect process arguments may see this material. See the [review specification](docs/specs/reviews.md).

## Undo for backed-up files

### Edit permissions

Your tool's write permissions may extend beyond the listed files. Check the file list and the targets of symbolic links before you click **Accept**.

- **Claude Code** runs with `--permission-mode bypassPermissions` for accepted edits, skipping per-edit approval. Layerglass lists only `Read`, `Glob`, `Grep`, `Edit` and `Write`. The list excludes `Bash`.
- **OpenClaw** runs without its workspace restriction when it needs additional directories.
- **OpenCode 2.6.7** also allows requests to remove a Git worktree under its edit permission.

### Before and after an edit

- **Listed files.** Layerglass backs up each one before starting the edit. If any file exceeds 16 MiB or a backup fails, the edit stops.
- **Other files.** Layerglass tries to back up other known rule, settings, skill and hook files in scope, skipping any it can't back up.
- **Limits.** Changes without backups, unreported extra edits after a normal run and other effects of commands may be impossible to undo.

After cancellation, interruption or timeout, Layerglass also checks backed-up files outside the plan that the tool didn't report. If a file changed or can't be verified, Layerglass keeps the backup and asks before restoring it. Verified edits that were planned or reported follow the usual undo rules.

### When files conflict

Undo checks the files and asks you to resolve conflicts. **Cancel** keeps the backups.

**Restore to before this change** discards all later edits to the conflicting files, even those you can't see in the app. Save a copy of anything you want to keep first.

**Undo the other files only** leaves conflicting files as they are and discards their backups for this change before restoring the other files. You can't recover the conflicting files from those backups later.

### Local storage

Layerglass stores suggestions, results and backups in `improve.sqlite` [on your Mac](docs/install.md#local-data). The database is restricted to your account and has no separate encryption. Backups preserve the original bytes, including any secrets, and are removed as each file is restored.

**Don't share the entire data folder.** Even when you're just browsing settings, finding OpenCode or ZCode projects may require temporary copies of the full session database and its write-ahead log in `SessionCopies/`. These copies may contain full conversations and unmasked credentials.

Layerglass removes copies after use. If the app quits unexpectedly, it cleans up leftover copies the next time it creates one.

## Platform limits

The Mac app runs with your user permissions, outside the App Sandbox and subject to macOS privacy controls. Release builds enable Hardened Runtime and Enhanced Security.

The app's ad hoc signature doesn't verify the developer's identity. Apple hasn't notarized it. Windows file access rules still need full verification on real machines.

The [security model](docs/security-model.md) covers implementation and tests.
