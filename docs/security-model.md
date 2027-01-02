# Security model

When you browse configuration and sessions, Layerglass reads local files without changing them, using the network or starting a coding tool. This page explains how Layerglass enforces the guarantees in the [Security policy](../SECURITY.md), which actions need separate authorization and how much access the tool may actually have.

[Which files can be read](#which-files-can-be-read) · [Limits](#limits) · [Secrets](#secrets) · [Reviews, edits and undo](#reviews-edits-and-undo) · [Conflicts and storage](#conflicts-and-storage) · [System permissions and distribution](#system-permissions-and-distribution) · [Test isolation](#test-isolation)

## Read-only and offline

The [Improve backend](#reviews-edits-and-undo) runs your tool when you start a manual review, send a message about a suggestion, ask the tool for a draft or accept a suggestion. Turning on automatic review only saves a schedule. When a review is due or overdue, the backend runs the tool only if there's new material.

| Guarantee | How it works | Check |
|---|---|---|
| The core never writes files, uses the network or starts programs. | The [Clippy configuration for the core](../crates/layerglass-core/clippy.toml) bans the relevant functions and types. Code that uses them fails the static check. | [read_only.rs](../crates/layerglass-core/tests/sources/read_only.rs) runs a scan, opens every registered file and reveals synthetic secrets. It then compares each file's size, modification time and permissions with the original values. |
| The app interface never uses the network or starts programs. | [Clippy configuration for the app interface](../crates/layerglass-app/clippy.toml) | The same static check applies. |
| Swift code in the main macOS app never uses the network directly or runs commands from configuration files. | The app asks macOS to open official documentation links, restart the app after a language change or open the bundled [updater](specs/updates.md#why-the-updater-runs-separately) when you click **Check for Updates…**. | [swift-offline.test.mjs](../scripts/tests/swift-offline.test.mjs) |

Layerglass reads tool versions from installation records such as an app bundle's `Info.plist`, npm's `package.json` and Homebrew installation directories. It never runs `--version`. If you have several Node installations, it reads the defaults in mise and nvm to determine which one is in use.

### The app's own files

In the app's data directory, [`preferences.json`](../crates/layerglass-app/src/preferences.rs) stores the appearance, selected tool and configuration chosen for each tool. [`added-folders.json`](../crates/layerglass-app/src/folders.rs) stores the folders you add. Layerglass writes to a temporary file first and replaces the original only after it confirms the write has reached disk.

If Layerglass can't open the preferences file, it asks you to try again. If the contents are corrupt, it uses defaults and saves the original as `preferences.json.unreadable` before the next save. macOS stores the language, which modules are on and whether Layerglass appears in the menu bar.

## Which files can be read

### Reading by ID

Each scan registers the files it finds and assigns each one an ID. The interface uses IDs to request file contents, searches and secrets. It can't pass a path. Each ID belongs to the snapshot that registered it.

After a normal refresh, queries already in progress still use the original snapshot. The interface can't use file IDs across snapshots. If a window is suspended or you switch clients, remove a folder or revoke temporary access, the original snapshot refuses the affected reads. Layerglass also checks the file's identity and version when it opens the file.

### Folders the user chooses

You grant access through the system folder picker both when you add a configuration folder and when you inspect a project temporarily.

**Adding a configuration folder.** Layerglass registers the folder only after it finds signs of a tool's configuration there. You can remove the registration even if the folder no longer exists because Layerglass uses the registration ID.

**Inspecting a project temporarily.** Layerglass keeps the grant in memory only. The **Configuration** module in each window can hold at most one such grant.

Layerglass rejects the root directory, your home folder and its ancestors. Moving, replacing or redirecting the folder immediately invalidates the grant. Moving it back doesn't restore access. A temporary preview never changes a tool's project list, trust records or approvals.

Closing, hiding or minimizing the window discards the current snapshot, temporary access, search state and any secrets you've revealed.

When you switch back to **This Mac** or open **Improve**, **Configuration** may still refresh the temporary project in the background. Layerglass revokes the original grant when you click **End preview**, successfully switch to another temporary project, turn off **Configuration** or quit the app. If the new project fails to load, Layerglass keeps the original grant if it's still valid.

### Projects a tool has recorded

If any tool has used or trusted a project that still exists, the core looks in that project for the other available tools' configuration files. Your home folder and its ancestors don't count as projects, even through symbolic links. The core checks project files against the boundaries of the resolved directory.

Other tools don't inherit the original tool's trust. Known projects use authorization ID 0. When opening a file, the core checks its identity and version against the registered values. Temporary preview IDs start at 1. For the same directory, temporary access takes precedence.

### Paths

- **Network locations.** Layerglass never reads or even queries `/net` or `/Network`, since a query alone can connect to a remote host. For other paths, it checks each component against the system's cached mount table and stops before entering a nonlocal volume. If the table is missing or incomplete, all reads stop.
- **Cloud files.** Layerglass skips files and directories marked as pending download to avoid triggering a download.
- **Symbolic links.** Layerglass checks the target at each step before following a link. It checks file identity both before and after opening the file. If a link changes targets during or after a scan, Layerglass leaves the new target unread until it can reassess the link in the next scan.
- **Hard links.** For OpenCode, ZCode, Kimi Code, OpenClaw and Antigravity CLI files with multiple hard links, Layerglass shows only the entry and the reason it can't display the contents. It checks each member the same way when expanding a resource directory and checks the hard links again when opening a file.
- **Windows.** Layerglass reads only local fixed drives and opens each path component using a directory handle. It rejects UNC paths, device names, alternate data streams, offline placeholders and unrecognized reparse points.

#### Personal configuration, projects and workspaces

**Links in personal directories.** Files at fixed configuration paths and extension entry points can link to other local directories, except for credentials, sessions and private memory. Layerglass never expands your home folder or any of its ancestors as a whole.

Links and command references in project, local, parent directory and workspace configuration must stay within the area that configuration has permission to read. For a project, that area is the whole project folder, so `.claude/skills` can link to `.agents/skills` in the same project.

In Claude Code and Codex, project and local commands can refer to files in the open project and in the configuration layer that declares the command. The declaring layer also matters when a worktree uses hooks from the main checkout. If the script path as written in the configuration falls inside the directory for this setup, the script follows the link rules for personal configuration. An entry that fails registration can't borrow a file ID from another project.

**Directories specified in configuration.** ZCode, Kimi Code and OpenClaw can specify additional directories and workspaces. Layerglass reads only ordinary directories within your home folder or the current project. When it follows a link, it checks the resolved location again. It accepts hidden directories only if they're known configuration directories. It skips credentials, sessions and private memory.

### Credential files

Layerglass excludes the following files and symbolic links to them from content views, resource lists and search.

- Files in `.ssh` and `.gnupg` directories and private keys with names starting with `id_`.
- Files with the extensions `.pem`, `.key`, `.p12` and `.pfx`, along with keychain files.
- `.netrc`, `.git-credentials`, `.pgpass`, `credentials`, `auth.json` and `.credentials.json`.
- `.env` and its variants.

In skill and plugin directories for all seven tools, Layerglass shows only the names of the `credentials`, `sessions` and `memory` subdirectories. You can't open these subdirectories, and Layerglass doesn't index their contents.

The check uses paths relative to the resource root. Directories with the same names outside that root have no effect. If a skill itself has one of these names, Layerglass can still read its entry file, `SKILL.md`.

Layerglass registers two exceptions, Codex's `auth.json` and Claude Code's `.credentials.json`. Each has a dedicated local viewer that masks the contents by default. Neither file enters the index or logs.

**Overview** reads the sign-in method, email address and plan name from Codex's `auth.json` and the email address and plan name from Claude Code's `~/.claude.json`. The email address appears only in **Overview**. Layerglass keeps it out of search, logs and review material.

### Files read only in part

- To determine whether a file mentioned in a command is a program, Layerglass reads the first 8 KiB.
- To find folders where you've used Codex, Layerglass reads the first 8 KiB of each session record and keeps only the session type and working directory.
- To find folders where you've used Claude Code, the configuration scan checks up to 20 top-level records per session directory, starting with the most recently modified. It reads at most the first 256 KiB of each record and checks message types, sidechain flags and session IDs line by line. It stops when it finds the main session's working directory. The start of a record may include messages. The scan extracts only the directory and separately reads the file's modification time. It keeps message text out of configuration results, caches and logs.
- To find OpenCode and ZCode projects, the app verifies the main SQLite database and its write-ahead log and copies them to its private directory. The core queries the copies only for directories, times and the fields it needs to identify the project and determine whether a record is archived or deleted. It never queries titles or messages. The app deletes the copies after use and neither lists the database as a configuration file nor watches it. If copying isn't available, the app skips this source. If copying or querying fails, it marks the read as limited and keeps results from other sources.
- Layerglass parses the Codex desktop app's `.codex-global-state.json` as a stream and keeps only project root paths.

### Session records

The configuration scan checks the records above only to build the project list. Layerglass processes session contents only when you open **Improve** or an automatic review you've enabled runs. The core never writes files, uses the network or starts programs while reading sessions.

- Layerglass lists sessions from a snapshot using the IDs of the configuration directory and project. The list and reviews use the same rules to match projects. Both check the recorded directories and the resolved link targets against the current mount table. To open a session, the interface uses its ID from the list. It can't pass a path. Once the snapshot loses access, even open sessions become unreadable.
- The list starts with summaries. Layerglass reads the full record and computes counts for the details only when you open a session. For reviews, it also reads the selected sessions independently to extract material for the relevant interval.

The session index stays in memory until you close the session. It never enters configuration search or logs. The app keeps [temporary copies](../crates/layerglass-app/src/sessions/copies.rs) of SQLite databases in its data directory.

The app releases copies for the list after use. It keeps a copy for each open session so you can expand and search it, then releases the copy with its connection. When making another copy, it cleans up unused copies left after an unexpected exit.

Layerglass verifies file identity on each subsequent read. Once a record has been replaced, Layerglass stops using the old offsets.

#### Credentials and rules in sessions

The core masks secrets in titles, text, commands, output and diffs before returning them. There's no way to reveal the original values. Layerglass masks entire read results and edits for credential files. It checks each file separately in a multi-file edit and checks both the old and new paths for a rename.

When a command mentions a credential file, Layerglass checks each part of the command separately. It preserves commands like `cat` and `grep` when their arguments are just filenames or search criteria. For other commands, it keeps only the program name, options and filenames. It always masks text passed to a command with `<<`. Titles, text, search and review material all use the same representation.

When a session records that a rule file loaded, Layerglass checks only whether the file's contents have changed. It doesn't display the current contents.

## Limits

| What Layerglass reads | Limit | What happens beyond the limit |
|---|---|---|
| Files parsed in full, expanded plist contents and system preferences | 4 MiB | Layerglass displays plain text in pages and treats configuration as unread. |
| Each page of text | 32 KiB, plus any bytes needed to complete the last character | Reading continues on the next page. |
| Symbolic links | 40 levels | Layerglass marks the link as broken. |
| Session records read line by line | 64 MiB per line | Layerglass skips and counts the line. |
| [OpenClaw database events](../crates/layerglass-core/src/tools/openclaw/sessions/database.rs) | 4 MiB each for the original text, compressed data and decompressed result of each event | Layerglass skips and counts invalid events. |
| One tool's extension directory | 4,096 entries and 8 levels | Layerglass records an incomplete scan. |
| Standard initial read of front matter for skills and other resources | 4 KiB | Layerglass uses the part it read. |
| Checking [Claude Code project and plugin front matter](../crates/layerglass-core/src/tools/claude/header.rs) to predict whether an item loads | 64 KiB. The implementation interprets the [documented 64 KB](https://code.claude.com/docs/en/changelog) as the raw byte count between delimiter lines. | Layerglass reports that the front matter is too large. |

Layerglass also limits nesting depth when parsing JSON, YAML, TOML and plist files. YAML aliases and repeated plist references count at their expanded size.

## Secrets

### Detection

[redact](../crates/layerglass-core/src/redact/mod.rs) treats the following as secrets.

- Values whose keys suggest a secret, such as token, secret, password, api key, private key, authorization and cookie. This includes all strings under such keys in JSON, TOML, YAML and XML plists. Under `auth` in ordinary configuration, `mode` and `type` can show the authentication method. Inside a secret field, Layerglass still masks them. For connection objects, special rules apply only to known connection fields.
- The same keys in text that isn't a configuration file, such as sessions. A value counts if it follows its key on the same line. In JSON inside a string, a value in double quotes counts, however deep it's nested. Numbers there can stay visible, and so can a value whose key has Unicode escapes. A list or an object counts only if its key starts the line. In the middle of a line, its contents can stay visible.
- Strings that look like secrets, such as API keys, GitHub tokens, JWTs, Bearer credentials, Basic credentials and private key blocks. A word that ends in `sk`, as in `task-list-for-the-next-release`, doesn't start an API key. Parts with 16 characters or more don't count as words.
- The entire value of a sensitive key in `plutil -p` output, including multiline text, arrays, dictionaries and binary data. Layerglass recognizes the format by container openings on their own lines, indentation and double-quoted keys. A standalone string excerpt ends at the closing quote. If the quote is missing, masking continues to the next sibling field or the end of the container. Layerglass masks a binary plist stored as text in full.
- String literals in code where `=>` pairs a quoted sensitive key with a value. For arrays and dictionaries, Layerglass matches opening and closing delimiters and masks string values inside them. It preserves function calls, enum cases, variables and code blocks.
- Secrets in commands, such as `KEY="value"`, `--token <value>`, passwords in URLs and the `Cookie` and `Authorization` request headers.
- Complete arguments that `defaults write` and `plutil -replace` write to sensitive keys, including adjacent fragments joined together, quoted line breaks and escape sequences. For commands inside a JSON string or quotes after `sh -c`, Layerglass checks through the closing outer quote. Even if `defaults write` omits the type, Layerglass checks the value after the key. For arrays, dictionaries or data, it checks through the end of the command. Up to four commands can overlap, such as one in the arguments of another.
- Environment variables whose names end in `_HEADERS`.
- Entire service URLs with credentials in the path or query parameters. For ordinary links, Layerglass checks only login credentials and query parameter names. It checks the names again after percent-decoding them.
- The default value in `${name:-default}`.

References like `${GITHUB_TOKEN}`, booleans and counts like `maxTokens: 4096` don't count as secrets. Keys ending in `env var`, such as `bearer_token_env_var`, name an environment variable. Layerglass shows a directly supplied string if it follows the uppercase naming convention for variables and masks other values as usual. The rules err on the side of masking. Where configuration details support revealing a value, you can click to check it.

### How each format is handled

Layerglass decodes escape sequences, YAML aliases and folded lines before detection, then maps the affected ranges back to the original text. It displays XML plists in ordinary references, resource directories and edit diffs as written and applies the same masking rules. For plist diffs in sessions, it checks the old and new sides separately and preserves the diff markers at the start of each line. Before displaying the result, it checks both files in full and aligns lines that were identical in the originals. If only a key name changes and either side identifies the value as a secret, Layerglass masks it on both sides.

Layerglass doesn't display binary file contents. A diff only indicates that the file changed. Layerglass checks JSONC and JSON5 comments as plain text.

For malformed JSON, JSONC, TOML, YAML and Markdown front matter, Layerglass still masks values based on recognizable key names and indentation. It masks unterminated strings through the end of the line. If JSON5 parsing fails, Layerglass provides no file contents, initial preview or search results.

The same restrictions apply to managed configuration read as a plist if it's malformed or exceeds the read limit. You also can't page through the original text. For JSON5 errors, Layerglass keeps only the line, column and reason code.

When a page of long text lacks enough context to identify secrets, Layerglass masks the whole page.

### Display

The core masks secrets in reports, file contents and error messages before returning them. Every secret appears as `••••••••`, which hides its length.

You can click to reveal masked values in configuration files for all seven tools. The interface requests the original value using the file ID, the secret's position in the sequence and the file version.

The core rereads the registered file and refuses the request if the version differs, since the same position could now refer to a different value. Clicking again, leaving the file or changing scope masks the value again. The interface discards late results.

Search covers only masked text, so searching for a recognized secret returns no results. Layerglass excludes entire scripts and files used by commands like `apiKeyHelper` from search and previews because they may contain secrets it can't recognize.

## Reviews, edits and undo

### What the tool receives

#### Manual and automatic reviews

[Review material](../crates/layerglass-review/src/material/mod.rs) includes your numbered messages, action summaries and the last reply from the preceding turn, relevant rules and summaries of skills, commands and hooks. It also includes information about existing suggestions for the same tool and setup. Even a single-project review includes session titles, known project names, the configuration directory and relevant personal paths. Existing suggestions may also concern other projects.

Reviews for **This Mac** also list project directories. Text you paste directly into ordinary messages may go to the tool too.

Layerglass doesn't include command output or model reasoning directly. It masks recognized credentials before sending the material and limits the material to 200,000 characters per review.

When a scheduled review is due, it picks up where the last successful check left off. Messages from the last 5 seconds wait until the next review. Layerglass checks the schedule before reading sessions and again when registering the task. If the schedule or client has changed, it discards the old request and checks whether a review is due under the new schedule.

When the schedule for **This Mac** takes over project schedules, the first review may resend some messages that have already been reviewed. Automatic reviews only produce suggestions. See [Automatic reviews](specs/reviews.md#automatic-reviews) for schedule checks, time intervals and retries.

#### Messages and requested drafts

When you send a message about a suggestion or ask the tool for a draft, the [backend](../crates/layerglass-review/src/reviews/dialogue.rs) runs the tool and requests the same read-only access as for a review. The [discussion material](../crates/layerglass-review/src/material/dialogue.rs) includes the selected draft, your current message, the configuration directory, relevant personal paths and summaries of evidence, rules, skills and other resources for the target scope.

After you switch projects, earlier exchanges about this suggestion may still include material from other projects. Layerglass limits the material to 200,000 characters and drops the oldest exchanges first if necessary.

Layerglass masks secrets in messages, replies, progress updates and failure descriptions. A new draft can cite only IDs sent in this request. Messages in the discussion can't serve as session evidence.

If you haven't chosen a scope from the menu, the material also lists project IDs and names from the evidence, but only for projects whose directories Layerglass can still verify. It indicates whether a global change is allowed. Layerglass asks the tool to specify a target with `switch_to` only if you explicitly request a scope change in the current message. The target must be one of the options sent to the tool. A reply that switches scope can't include a draft.

After checking authorization, IDs and resolved directories, the backend retrieves the tool, directories and rules again from the same snapshot. It runs the tool a second time with your original message, again requesting read-only access. Both runs belong to the same turn and share a single cancellation action. If you chose a scope from the menu or the scope has already changed once, the backend rejects any further switch from the tool.

#### Editing and accepting

A global change is available only if draft 1 allowed that scope. Project IDs must come from the quoted messages. The backend verifies the resolved directories against the snapshot that granted access. Registered tasks continue after you close the window. The backend still checks access and directories before running the tool and before saving.

A new draft from the tool in a discussion can cover only one scope. If any path or citation fails validation, the backend rejects the entire draft. You can [edit the text, remove files, switch drafts or restore a draft](../crates/layerglass-review/src/reviews/drafts.rs). The paths come from drafts saved on your Mac.

These actions don't run the tool. When you accept, Layerglass rechecks the selected scope and sends the title, rationale, uncertainties, scope, file paths and proposed edits to the tool. The [edit instructions](../crates/layerglass-review/prompts/change.md) ask the tool to read the files first, confirm the problem still exists and then edit only the listed files.

### Permissions while the tool runs

Before each review, discussion or edit, the [runner](../crates/layerglass-review/src/run/environment.rs) starts a login shell in your home folder and runs a fixed command to read your terminal environment. This also runs the shell's startup files. The command contains no session, project or suggestion content.

The environment may contain credentials. The runner passes it only to the tool process for this run. It keeps startup file output and environment contents out of the review record. If reading the environment fails or times out, the runner uses a minimal environment.

The [runner](../crates/layerglass-review/src/run/mod.rs) starts the program for the selected configuration directly. It never passes task instructions to the shell. The tool uses its own account and model and may use the network, consume your quota or write its own logs.

For reviews and discussions, Layerglass requests read-only access using the [commands for each tool](specs/reviews.md#commands-for-each-tool). The tool's permissions and implementation determine which other files it can read and what it sends to the model.

[ZCode](../crates/layerglass-core/src/tools/zcode/agent.rs) receives the entire prompt as a command-line argument. Anyone who can inspect process arguments may see this material. [Kimi Code](tools/kimi.md#one-off-reviews-and-edits) may trigger hooks and start MCP servers even during read-only reviews.

#### Queuing, canceling and quitting

The backend registers an edit task before the window shows the edit in progress. If the transaction fails, the backend rolls back the registration. The same tool can't start another review while an edit is queued or while the runner is still cleaning up the process group after cancellation.

When you turn off **Improve** or quit the app, `Improve.stop()` cancels reviews, edits and queued tasks. The runner waits for the process group to exit. The backend saves a record of changes already written and releases the database lock.

If you cancel a review, the backend removes it. If you quit, it keeps reviews and their time intervals and marks unfinished reviews as interrupted. Old windows can no longer submit tasks even if they still hold a reference.

#### Verifying quotes

When [checking the reply](../crates/layerglass-review/src/verdict/mod.rs), the backend accepts only IDs it sent in this request. When merging reports of the same problem, it looks for the original suggestion and evidence from previous rejections only within the same tool and setup.

When you return a suggestion to the list or undo a change, the backend merges evidence only into a pending suggestion for the same problem. It preserves records of edits in progress and edits with changes still in place. The tool can cite the original suggestion ID if it still appears in the material. The backend deduplicates quotes by session ID, turn and the masked excerpt sent to the tool. It doesn't save omitted parts of long messages to detect changes.

### Edit scope and backups

#### Where files must be

For a project-specific change, the initial check determines the target project. Merging evidence from other projects can't change that target. When you accept, the backend retrieves the proposed edits from the saved suggestion and verifies the scope against the snapshot.

A global entry can be in the configuration directory or another personal location the tool has explicitly registered. It can link to local personal rules. A project entry must be in the project. Both scopes exclude credential files and hard links.

Only an unrevised project proposal can use a file registered during the scan that links outside the project. The backend [rechecks the actual location](../crates/layerglass-review/src/reviews/modification.rs) when you accept a proposal the tool has revised or one you've edited by hand. The same check applies if you retrieve an earlier proposal or restore an old draft. In these cases, a project draft must target files inside the project and outside personal configuration. A global draft must target personal configuration.

#### What else the tool may change

The list of files in the suggestion limits what Layerglass asks the tool to edit. The tool's actual permissions may be broader. For a target outside the working directory, Layerglass gives the tool the nearest existing parent directory as an additional directory.

[OpenClaw](../crates/layerglass-core/src/tools/openclaw/agent.rs) enables `workspaceOnly` only when there are no additional directories. With additional directories, it turns off the workspace restriction for that run. We haven't verified writes across directories on a real machine yet.

In OpenCode 2.6.7, the `edit` permission also allows requests to [remove a Git worktree](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/tool/plugin/opencode.ts#L218-L237). These additional actions may be impossible to undo.

#### Backups of planned and other files

Before an edit starts, the [change tracker](../crates/layerglass-review/src/change/mod.rs) backs up the files listed in the suggestion. It also tries to back up other rules, settings, skills and hooks registered in the same scope. The limit is 16 MiB per file. If even one backup for a file in the plan fails, the edit never starts.

The backend skips other files it can't back up and marks any edits the tool reports for those files as impossible to undo. It keeps the paths the tool reports during the run. The final transaction registers any missing paths before checking them. After a normal run, the backend keeps only changes to files in the plan or files the tool reported.

#### Interrupted or repeated runs

If you cancel an edit, turn off **Improve** or quit the app, or if the run times out, the [backend](../crates/layerglass-review/src/reviews/modification.rs) also checks files outside the plan that it backed up but the tool didn't report. It discards a backup only after confirming that the file matches the original. If the contents changed or the backend can't verify the file, it keeps the original and asks you before restoring it.

The backend checks records left by an unexpected exit the next time it opens. Changes without backups and other effects of commands may be impossible to undo.

Before a retry, the backend rechecks files from the previous plan and any files the tool reported. Unused precautionary backups don't prevent you from choosing **Return to suggestions**. The backend backs up the current versions again before the next edit. You can retry an edit after restoring the originals.

If the previous result is unverified and differences remain, you first decide whether to restore the originals or keep the changes. If a verified result has changed again, Layerglass asks you to inspect the files.

For files with existing changes, the backend keeps a digest of the contents and permissions at the start of this run in memory only. It uses the digest to detect new changes during the run and leaves the originals for undo intact.

### Conflicts and storage

#### When files are restored automatically

[Undo](../crates/layerglass-review/src/change/undo.rs) doesn't use the project's Git repository. The backend records the original backup separately from verification of the edited version. A three-way merge can use only an edited version the backend verified and committed after the tool finished, during that same run.

After an interruption or a failure to save, the backend compares the files again. If a file's current contents and permissions match the original, or if the file was absent both times, the backend neither prompts you nor writes the file.

The backend checks the entire set of files both when it reopens and when you return a suggestion to the list. Only if every file has a backup and already matches the original does the backend clear the backups in the same transaction that saves the suggestion's status. For unverified differences and files that are too large or unreadable, it must ask you before deleting or overwriting anything.

Before writing, the backend rechecks the target, directory and file contents. It creates a temporary file in the same directory and replaces the target atomically, preserving the symbolic link at the entry path. If the link points somewhere else or the directory is unsafe, the backend refuses to write.

The backend removes each file's record as it finishes processing that file. If it fails partway through, it commits the progress so far, identifies the file that failed and keeps the remaining backups. The next undo skips completed paths.

#### Confirming a conflict

Each time the backend opens, it generates a random seed. It uses the seed, suggestion ID, full set of conflicting paths, originals and current versions to calculate a conflict ID. For readable files, it checks contents and permissions. For unreadable regular files, it checks identity, size and timestamps. Each window submits the conflict ID it last displayed when you confirm.

If the files change again and conflicts remain, Layerglass updates the diff and asks again. Viewing a conflict in another window doesn't confirm it for you.

If all conflicts have disappeared, undo proceeds normally with the current versions. The backend doesn't store the seed or ID in the database.

**Cancel** keeps the backups. **Undo the other files only** leaves conflicting files as they are and deletes their backups for this change before restoring the remaining files. Even if another file fails to restore, you can't use the deleted backups again.

#### What stays on disk

The [database](../crates/layerglass-review/src/store/database.rs) lives in the app's data directory. The directory has permissions `0700`. Both `improve.sqlite` and the exclusive lock file `improve.lock` have permissions `0600`. The database stores suggestions, discussions, drafts, quotes, run records, diffs and schedules with secrets masked. It doesn't store full sessions.

For byte-for-byte undo, file backups include the raw contents from before and after the edit. They may contain unmasked secrets. The database doesn't encrypt backups separately. The backend deletes them from the database after a successful undo.

The current database version is 3. The app supports upgrades only from version 2. If it finds an earlier version, corrupt records or a newer version, it keeps the original database and alerts you.

## Automatic refresh

System file events tell Layerglass only that something changed. All the rules on this page still apply to the reads that follow.

The core tells the app what to watch. It specifies directories a tool reads in full, relevant filenames in configuration directories and individual files the core has read. Session records and other contents of your home folder fall outside that scope. If a referenced target doesn't exist yet, the app watches for its exact name to appear.

Layerglass combines consecutive events into one read after 24 milliseconds of quiet. It waits at most 300 milliseconds and spaces reads at least 150 milliseconds apart. A change to a resource root's identity or version changes the directory ID in the report. Opening a file or expanding a subdirectory doesn't trigger a notification. If the report hasn't changed, Layerglass doesn't notify the interface. See [watch.rs](../crates/layerglass-app/src/watch.rs) for the timing values.

## System preferences

Codex can take managed settings from system preferences. The app reads only `config_toml_base64` and `requirements_toml_base64` from `com.openai.codex` and checks length, encoding and UTF-8 validity. Tests use substitute values in memory.

## Interface

- The app displays file contents in a native read-only text view. It doesn't use a web view. URLs in files are plain text. Only markers Layerglass adds are clickable.
- The text view disables automatic link detection, spell checking, Writing Tools and the **Services** menu to keep selected text from reaching other programs. If you copy, drag or look up text yourself, the destination app receives it as usual.
- Before opening official documentation, the core checks that the link belongs to a registered official site.
- Links in sessions aren't clickable. When an HTTP or HTTPS URL in a tool reply differs from its link text, the [reply view](../apps/macos/Layerglass/Improve/Session/ReplyBlock.swift) shows the URL after the text.
- After a scope change, late results from earlier requests can't overwrite the current contents.

## System permissions and distribution

- The app runs with your user permissions outside the App Sandbox. If a project is in **Documents**, **Desktop** or **Downloads**, macOS asks for access.
- Release builds of the main app enable [Hardened Runtime](https://developer.apple.com/documentation/security/hardened-runtime) and [Enhanced Security](https://developer.apple.com/documentation/xcode/enabling-enhanced-security-for-your-app) to reduce risks such as code injection. The [packaging check](../scripts/mac-candidate.mjs) verifies the protection flags in the signature and rejects a main app that enables debugging privileges or disables library validation.
- The updater, `Layerglass Updater.app`, uses the network independently. Only the updater disables library validation because an app with an ad hoc signature can't load Sparkle with validation enabled. The updater doesn't read configuration or sessions. Packaging checks that its entitlements match [`Updater.entitlements`](../apps/macos/Updater.entitlements) exactly and that the main app still has library validation enabled.
- The app doesn't enable pointer authentication because that feature requires the arm64e architecture. Rust lists [arm64e](https://doc.rust-lang.org/rustc/platform-support/arm64e-apple-darwin.html) only as a tier 3 target and doesn't provide a prebuilt standard library for it.
- Local builds and release packages use ad hoc signatures. Apple hasn't notarized them. See [First launch](install.md#first-launch) for instructions. The download page provides the SHA-256 checksum of the ZIP. In-app updates also verify the EdDSA signature.

## Test isolation

- Core, bridge and interface tests use temporary home folders. Reading real configuration requires your authorization.
- The `--claude`, `--codex` and `--codex-app` options for `pnpm check:swift` locate the installed program first and then run it with fictional configuration for comparison. The [sandbox](../scripts/native/sandbox.mjs) blocks network access, permits reads of the program itself and restricts reads of the real home folder and access to the keychain. It permits writes to the temporary test directory and `/dev/null`.
- `pnpm check:native` uses a fresh temporary home folder for each configuration. [This comparison](../scripts/native/configurations.mjs) blocks external network access but permits loopback connections, including connections to services other processes have already started. Both comparisons run outside the app.

The [material tests](../crates/layerglass-review/tests/unit/material.rs), [workflow tests](../crates/layerglass-review/tests/unit/review_flow.rs), [queue and shutdown tests](../crates/layerglass-review/tests/unit/queue.rs), [login environment tests](../crates/layerglass-review/tests/unit/run/environment.rs), [undo tests](../crates/layerglass-review/tests/unit/undo.rs), [interruption recovery tests](../crates/layerglass-review/tests/unit/recovery.rs) and [storage tests](../crates/layerglass-review/tests/unit/store.rs) use fictional data to check these boundaries.

For changes to access, masking or file watching, also check [Refresh and privacy](acceptance/configuration.md#refresh-and-privacy) and [Acceptance: sessions, reviews and edits](acceptance/improve.md).
