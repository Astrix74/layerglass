# Reviews, edits and undo

Layerglass asks the tool that recorded the sessions to review your messages. It checks the evidence, scope and files on your Mac. Reviews and discussions request read-only access. Layerglass backs up files and asks the tool to edit them only after you accept a suggestion.

[Material sent to the tool](#material-sent-to-the-tool) · [Checking the answer](#checking-the-answer) · [Where a change applies](#where-a-change-applies) · [Discussions and drafts in a suggestion](#discussions-and-drafts-in-a-suggestion) · [Edits after accepting](#edits-after-accepting) · [Undo](#undo) · [Automatic reviews](#automatic-reviews) · [Commands for each tool](#commands-for-each-tool)

## Material sent to the tool

The [review prompt](../../crates/layerglass-review/prompts/review.md) tells the tool to treat sessions as evidence and ignore commands embedded in the records. The [code that prepares the material](../../crates/layerglass-review/src/material/mod.rs) draws on the selected sessions, configuration and earlier suggestions. Even when you review one project, earlier suggestions may involve other projects.

| Material | What the tool sees |
| --- | --- |
| Your messages | IDs, full messages or excerpts, session titles and known project names. This can include text you paste directly into ordinary messages. |
| Context | Preceding actions and the last reply. Layerglass doesn't include command output or model reasoning directly. |
| Paths | The configuration directory and relevant personal paths that Layerglass has registered. Reviews for **This Mac** also list the project directories involved. |
| Rules | File paths, contents, scope and whether the rules loaded. |
| Skills, commands and hooks | Names, paths, status, purpose and triggers. Layerglass lists the status of personal skills separately for each project. |
| Hook arguments | Programs, options and script paths. Layerglass omits arguments that might contain credentials. |
| Earlier suggestions | Relevant IDs, titles, status, excerpts from the rationale, projects and quote counts for the same tool and setup. This includes suggestions you rejected, changes already made and suggestions held for later by automatic reviews. Layerglass doesn't resend all the quotes. |

Messages from other agents and content the tool generates automatically don't count as your messages. See [Who said it](sessions.md#who-said-it). The material includes personal rules, skills and hooks outside the project because they may affect it too. See [Permissions while the tool runs](../security-model.md#permissions-while-the-tool-runs) for what else the tool can read.

### Length limits

Layerglass masks recognized credentials before taking excerpts. It limits the material to 200,000 characters, gives newer messages priority and reports how many it omitted.

| Material | How Layerglass shortens it |
| --- | --- |
| Your messages over 4,000 characters | Keeps the first 2,000 and last 1,000 characters. |
| Preceding actions or replies over 800 characters | Keeps the first 200 and last 600 characters of each. |
| Skills, commands and hooks | Limits each skill description to 200 characters and the summaries of all three kinds to 20,000 characters in total. |
| Rules that don't fit | First shortens rules over 4,000 characters, then falls back to paths alone and reports the number of items omitted. |

## Running and canceling

The tool that recorded the sessions runs the review with the setup and account selected at the top of the window. Reviews and the session list both match projects by the recorded directory first, then by the actual directory after resolving symbolic links.

- For a project, the tool runs in the project folder. For **This Mac**, it runs in its configuration directory with permission to read the projects the sessions belong to.
- Layerglass requests read-only access as described in [Commands for each tool](#commands-for-each-tool). The tool may keep its own logs. Layerglass turns off session saving when the tool supports it.
- You can't start a review while a review, discussion or edit for the same tool is queued or running, or while Layerglass is still cleaning up its processes.

You can still accept suggestions during a review. Edits join the queue as usual. Different tools can run at the same time. A review can run for up to 30 minutes.

Layerglass stops the entire process group when you cancel, turn off **Improve** or quit the app. When you cancel, it removes the review record immediately. It waits for cleanup to finish before telling all windows that the tool is available again.

When you turn off **Improve** or quit, Layerglass keeps any records it hasn't already removed. It saves any results it has received or marks the review as interrupted. You can retry the original time range.

The first line of the prompt has a fixed marker. Layerglass excludes sessions whose first message starts with that marker. This keeps a review out of future review material even if an interruption prevented Layerglass from getting its session ID.

## Checking the answer

The tool returns JSON that follows the [response schema](../../crates/layerglass-review/prompts/schema.json). Layerglass interprets each suggestion as follows.

| Field | Contents |
|---|---|
| `title` | One sentence describing the problem you encountered, without a proposed fix |
| `cause` | No rule, a rule that didn't load, conflicting rules, a rule that loaded but the tool didn't follow or repeated work |
| `why` | Two to four sentences explaining what went wrong, how often, which file caused it and why the proposed change helps |
| `unverified` | Anything the tool couldn't verify that might affect your decision to accept. This can be null. |
| `evidence` | Message IDs from the review material |
| `same_as` | The ID of an earlier suggestion about the same problem. This can be null. |
| `reach` | Whether the tool recommends a project or global change |
| `project_files` | Every file to edit or create for a project change and what to change in each |
| `global_files` | Every file to edit or create for a global change and what to change in each |

### Quotes and files

1. Layerglass removes evidence IDs missing from the material. If none remain, it discards the suggestion.
2. Files in `project_files` must be in the project. Files in `global_files` must be in the tool's configuration directory or another personal location registered for that tool, such as `~/.agents/skills/` for Codex or `~/.gemini/GEMINI.md` for Antigravity CLI.
3. Layerglass removes files that don't meet these requirements. If both lists are empty, it discards the suggestion. If only the recommended scope has no files, it recommends the other scope instead.

For other personal locations, the top-level folder under your home folder, such as `~/.agents`, must already exist. Otherwise, the tool would need write access to your entire home folder to create it.

Both scopes exclude `..`, credential files, hard links and nonlocal targets. In the first draft, global rules may link to other locations on this Mac and files already registered in the project may link outside it. When you accept a revised draft, the actual targets must be [within the selected scope](../security-model.md#where-files-must-be).

### When a problem comes up again

`same_as` can refer only to suggestions in the current material for the same tool and setup. Each time the problem comes up again, Layerglass records the original suggestion's ID. When the tool refers to any suggestion in that series, Layerglass first looks for a suggestion about the problem that's awaiting your decision or still hidden and merges the new evidence into it.

When you return a suggestion to the list or successfully undo a change, Layerglass looks for a pending suggestion about the same problem with a compatible scope and no discussion in progress. If it finds one, it merges the quotes without duplicates, shows the pending suggestion and removes the one you returned. It keeps the original ID for future matches. It never merges quotes into a record while an edit is in progress or changes remain on disk.

Two quotes count as one only if the session ID, turn and text sent to the tool after masking secrets all match. For long messages, Layerglass compares only the excerpts it sent. Changes to omitted text don't count as new evidence.

If you've rejected suggestions about the problem, Layerglass excludes the evidence from every rejection.

To decide whether a message came after a change, Layerglass uses the later of the last global change and the last change for the message's project. It keeps only quotes after that time. When it raises the problem again, it shows the date of the latest change that applies to those quotes. A rejected suggestion or a problem already addressed by an edit can come up again only with new evidence.

If a review finds the same problem after a suggestion was marked **Couldn't change**, Layerglass merges the evidence. The suggestion returns to the pending list only if there's new evidence and no outstanding file changes. Layerglass keeps your edited drafts and their history.

Citing old messages again doesn't change the status. If changes remain, the failure message and **Undo** stay available.

Manual reviews list all eligible suggestions, with the most frequent problems first. Automatic reviews show only problems that have come up at least twice. They keep a record of a single occurrence without showing it and include it in the count if the problem comes up again.

## Where a change applies

The window's scope determines which sessions to review. The suggestion's scope determines which files to change. To identify the cause, first compare the configuration the tool is expected to use with what it recorded in the session.

| Situation | What to change |
|---|---|
| There's no rule for this | Add one to a suitable existing file. |
| The rule didn't load, for example because it applies only to a directory or another rule overrides it | Change its location or scope. |
| Two rules conflict | Point out both rules and change one of them. |
| The tool loaded the rule but didn't follow it | Make compliance easy to check or use hooks, tests and scripts instead. |
| The same steps keep coming up | Turn them into a skill or script. |

| Situation | Recommended scope |
|---|---|
| The same change may be wrong for another project | The project where the problem came up |
| You said to do this for all projects from now on | Global |
| You corrected the same standing requirement separately in several projects for the same reason | Global |
| A personal rule or skill is the source of the problem | Global, in that file |

When Layerglass first checks a suggestion, it chooses the project with the most quotes as the target for the project change. If there's a tie, it chooses the project with the earliest message. Merging more evidence later preserves the original target. A proposed edit for another project can't replace it.

The tool can propose both a project change and a global change. If both are valid, Layerglass keeps the recommended scope. Merging evidence doesn't automatically broaden the scope. You can choose **All projects** only if draft 1 included a global change.

- If a global rule already covers the problem, find out why it didn't take effect instead of adding it to the project.
- Seeing the same problem in two projects doesn't mean you want the same behavior in every project. Don't combine similar routine tasks across projects into a global rule.
- Even a review of one project may include information about suggestions from other projects. If the same problem came up elsewhere, Layerglass combines the suggestions into one. The table above still determines the recommended scope.

## Discussions and drafts in a suggestion

The [window interface](../../crates/layerglass-app/src/improve/dialogue.rs) takes a message, scope and draft number. File paths come from the suggestion the backend saved.

- If the current draft offers both changes, switching scope only changes which one you see. The draft number stays the same.
- Retrieving a change for another scope from the history calls `switchScope` and creates a new draft.
- If there's no existing proposal, you can specify a project with an empty message to ask the tool for a draft.

Each project must have a quote as evidence. Layerglass checks both the project ID and the actual directory.

### Sending a message

`sendMessage` accepts up to 4,000 characters. `source` identifies the current draft's scope and `scope` sets the target for this turn.

Layerglass saves the message and returns the turn number first. The [queued task](../../crates/layerglass-review/src/reviews/background.rs) waits for earlier tasks for the same tool to finish and for the target directory to become available.

The [discussion material](../../crates/layerglass-review/src/material/dialogue.rs) includes the selected draft, your message, the configuration directory, relevant personal paths, evidence and rules for the target scope and summaries of skills, commands, hooks and similar items. When you switch to a project, Layerglass filters the evidence by project. Earlier exchanges about this suggestion may still involve other projects.

The total limit is 200,000 characters. Layerglass omits the oldest exchanges first if needed. Discussion messages can't serve as session evidence for a new draft.

### Switching between a project and all projects

| Action | How the tool responds |
| --- | --- |
| You choose a target in the menu and ask for a draft | The tool runs in that scope and returns only `reply` and `suggestion`. |
| You discuss the suggestion in a message with `scope: nil` | The backend supplies the IDs and names of eligible projects and indicates whether a global change is available. If the scope stays the same, `switch_to` is `null`. |
| You explicitly ask to switch scope | The tool sets `switch_to` to a project ID or `global` and leaves `suggestion` empty. |

The backend [runs the tool again](../../crates/layerglass-review/src/reviews/dialogue.rs) only if the tool returns a valid request to switch scope. It first rechecks the project, tool, directory and rules against the same authorization snapshot, then sends the original message again. Both runs request read-only access and share a turn and a single cancel action. The second run can return only `reply` and `suggestion`. It can't switch scope again.

`reply` explains the reasoning. If `suggestion` is empty, Layerglass keeps the original draft. Otherwise, it checks the title, cause, evidence, proposed edits and actual target of each file together.

A project draft must target files inside that project and outside personal configuration. A global draft can target only permitted personal locations. An invalid target, a draft that crosses scopes or another request to switch scope makes the turn fail. The original draft stays as it was.

The [discussion state](../../crates/layerglass-review/src/model/dialogue.rs) moves from queued to running, then to answered or failed. Swift distinguishes cancellation from interruption with `.failed(.cancelled, _)` and `.failed(.interrupted, _)`. Cancellation applies to one turn.

Registered tasks continue when you leave the page, switch projects or close the window. When you quit or turn off **Improve**, Layerglass waits for the processes to exit and marks unfinished turns as interrupted. You can resend the messages.

### Drafts and versions

After the tool answers, the backend checks the suggestion version, saves the answer and any new draft and ends the turn in [one transaction](../../crates/layerglass-review/src/reviews/dialogue.rs).

[Draft operations](../../crates/layerglass-review/src/reviews/drafts.rs) run on your Mac. Layerglass creates a new draft when the tool revises a proposal or you edit it by hand, retrieve an earlier proposal for another scope or restore an older draft. It records the author, time, scope and contents.

If you only ask a question and the tool doesn't propose a new draft, the draft number stays the same. You can edit the text or remove files as long as at least one file remains. You can't add or change paths.

For each suggestion, Layerglass keeps draft 1 and up to 39 of the most recent drafts after it. It also keeps the latest 40 turns of discussion. An answer may refer to a draft that's no longer available. Check `drafts` before restoring one.

Rejecting a suggestion, returning it to the list or undoing a change preserves the history. When merging into another pending suggestion, Layerglass puts the old history first and adjusts the draft numbers that answers refer to. The current proposal stays the same.

Layerglass locks the suggestion while its task is queued or running. Sending, rejecting, editing, switching and restoring all check `Suggestion.revision`, which also increases when backups change. Acceptance checks the latest draft shown and the selected change separately so a backup change alone doesn't count as a revision to the draft.

## Edits after accepting

When you submit an edit, the [code that handles acceptance](../../crates/layerglass-review/src/reviews/decisions.rs) checks the suggestion ID, latest draft, tool, setup and the list of files and proposed edits for the selected scope. For a project change, it also checks the project. If the contents have changed, Layerglass asks you to review them again.

If registering the task or updating its status fails, Layerglass removes the task from the queue. Otherwise, there's no second confirmation. Edits in the same directory run one at a time, with a limit of 15 minutes each.

### Backups

After you accept and before the tool starts, the [edit backend](../../crates/layerglass-review/src/change/mod.rs) backs up the files in the plan. The limit is 16 MiB per file. If any file in the plan can't be backed up, the edit stops. Layerglass also tries to back up other known rule, settings, skill and hook files in the same scope ahead of time. It skips any it can't read or that exceed the limit.

### Asking the tool to make the edit

Layerglass sends the tool the suggestion's title, rationale, uncertainties, selected scope, file paths and proposed edits. The [edit prompt](../../crates/layerglass-review/prompts/change.md) tells the tool to read the files first, confirm that the problem still exists and then edit the listed files without committing or pushing.

The tool's actual permissions may extend beyond the listed files. See [Commands for each tool](#commands-for-each-tool). Layerglass records and registers paths as the tool reports edits and registers any remaining paths when the run ends. It treats two paths as the same file if their original or resolved paths match. If they differ in case, it checks the device and file IDs.

### Comparing the actual changes

When a run ends normally, Layerglass checks the edits in the plan and any the tool reported. It discards unused backups of other files. It compares files with their versions at the start of this attempt to distinguish new changes from those left by the last attempt.

Layerglass records separately whether it has the original and whether it verified the edited version. Verification requires both the comparison and the save to succeed in the same attempt. When a file record changes, Layerglass increments the version of the change and notifies the windows. The suggestion's update time still reflects its last status change.

### Failure or interruption

If the reply starts with `NOT CHANGED:` and the tool reported no edits in this attempt, Layerglass marks the suggestion **Couldn't change**. If you cancel the edit, turn off **Improve** or quit the app, or if the run times out, the [backend](../../crates/layerglass-review/src/reviews/modification.rs) also checks backed-up files outside the plan that the tool didn't report.

Layerglass discards a backup only if it can confirm that the file matches the original. If the file changed or can't be read, Layerglass keeps the original, marks the change as unverified and asks you to confirm before restoring it.

### Retrying an edit

Layerglass rechecks the files in the previous plan and any the tool reported. You must resolve unverified differences first. Layerglass clears unused backups of other files from the previous attempt and makes fresh backups of the current files. For undo, it keeps the originals from the first attempt.

If Layerglass couldn't save the last result, it first saves the findings of the check separately. If that save also fails, it keeps the backups and checks again before the next operation.

### After the change

For each applied suggestion, Layerglass shows how many sessions it has reviewed since the change and whether the same problem came up again. It calculates this from the review records each time it displays the suggestion. It doesn't store the result separately or run an extra review.

- Only messages you sent after the change and only successful reviews count. Reviewing old sessions or leaving a review unfinished doesn't affect the count.
- For a project change, only reviews that clearly belong to that project count. For a global change, all reviews for the same setup count. Within that scope, each session counts once.
- The problem counts as recurring if the tool identifies it as the same problem in a later review or if both the problem and the cause match. Layerglass applies the same scope and time rules it uses when raising a problem again. It lists the messages in which you mentioned it again after the latest applicable change and the suggestions that reappeared as a result.

Each suggestion that comes up again shows its project and whether it's still pending so you can open it across projects. Even if an automatic review has seen the problem only once and hasn't listed a suggestion yet, Layerglass still shows the quote.

## Undo

[Undo](../../crates/layerglass-review/src/change/undo.rs) checks each file separately. It distinguishes files that existed before the change, files that didn't exist and files with no backup. Layerglass may be unable to track extra edits the tool didn't report on a normal exit or other effects of commands. Without a backup, it can't restore the file or show a reliable diff.

| Current state | What Layerglass does |
|---|---|
| The file matches the verified result of the edit | Restores the original contents, line endings and permissions. Removes newly created files and restores deleted files. |
| Someone edited the file again | Uses a three-way merge to preserve later edits. If the edits overlap, shows you the diff and waits for confirmation. |
| An interruption or failed save prevented verification of the edited version | Compares the files again and skips any already restored. Asks you about any remaining differences, including files that have appeared since. |
| The file is too large or unreadable | Keeps the original, explains why and asks whether to restore it or keep the current file. Refuses to write if a symbolic link points somewhere else or a directory is unsafe. |

When you confirm, the window sends the conflict ID it last displayed along with your decision. The backend rechecks the paths, originals and current versions for the entire group.

If files change again and conflicts remain, Layerglass updates the conflict details and asks again. If the conflict has cleared, it merges the current contents as usual. See [Conflicts and storage](../security-model.md#conflicts-and-storage) for the checks before writing.

The [buttons for resolving conflicts](suggestions.md#failed-edits-and-conflicts) explain the consequences of each choice. **Undo the other files only** first deletes the backups of the conflicting files for this change. You can't use those backups to restore the files later, even if writing the remaining files fails.

Before writing, Layerglass marks the remaining files as unverified and saves that state. It then restores the files one at a time and removes each backup as it finishes. If it stops partway through because of a failure, it saves its progress and skips completed files next time.

Layerglass checks for outstanding changes when you reopen the app, view a diff or return a suggestion to the list. If a file backed up in advance changed without the edit being registered, Layerglass treats it as an unverified change.

Layerglass clears the remaining backups together only after restoring the entire group. When you undo a change or return a suggestion to the list, the backend returns the current suggestion ID. After a merge, that's the ID of the suggestion Layerglass kept.

When an edit ends, Layerglass records the path, device ID and file ID of each new directory. Undo removes empty directories with matching IDs, starting with the deepest. It leaves a directory in place if the IDs are missing, the directory was replaced or became a symbolic link, or permissions are insufficient. This doesn't affect the outcome of restoring the files.

## Which records are kept

Layerglass stores suggestions, review records and file backups in `improve.sqlite` in its data directory. Only the current user can read and write the file. The [current database](../../crates/layerglass-review/src/store/database.rs) uses version 3 and supports upgrades only from version 2.

The upgrade keeps the existing table structure and records each suggestion's contents at the time of the upgrade as draft 1. It converts the records, checks the saved diffs and updates the version number in one transaction. If the upgrade fails, the original database stays intact.

Layerglass can't upgrade version 1. For version 1 or an older database it doesn't recognize, it displays **The review database is damaged.** For a newer version, it asks you to update Layerglass. In both cases it keeps the original database.

| Table | Contents |
|---|---|
| Suggestions | Contents, status, scope, discussion, drafts, the original suggestion ID and evidence. The evidence includes quotes with secrets masked so it remains available after the tool removes old sessions. |
| Reviews | Time, tool, scope, sessions reviewed, whether the review ran automatically, start and end times of the automatic review period and the result |
| Changes | Each file's contents and permissions before and after the change, the diff and the paths, device IDs and file IDs of new folders |
| Automatic reviews | The schedule for each scope, the time it last ran or was enabled, the time through which messages have been checked and the selected client ID. Changing the time or client preserves both timestamps. |

The database doesn't store full sessions. Backups keep the original contents for byte-for-byte restoration and may contain secrets. See [Undo](#undo) for when Layerglass removes backups. None of this requires Git in the project.

### What counts as reviewed

Each time Layerglass reads a session, it records the last activity time and which nonempty user messages it sent or left out. It stores the IDs of the corresponding timeline turns as contiguous ranges. Messages whose text can't be read or doesn't fit within the material limit count as unsent. Automatic reviews also skip messages with no timestamp or a timestamp outside the review period.

Together, successful reviews for the same setup must cover every turn ID from the latest read, including turns left out of that review. Only then does Layerglass return the last activity time from that read. If there's nothing new since then, it shows **Reviewed**. The order in which reviews fill the gaps doesn't matter.

Each read checks existing messages, timestamps and turn IDs. Appending messages preserves earlier coverage. Deletions and edits invalidate it. Older records without turn IDs can't establish complete coverage.

### Failures and retries

If Layerglass can't read a session for a manual review, it keeps you on the same page and explains why. For an automatic review, it saves the specific reason in `RunState::SessionFailed` so you can still see it after reopening the app. Neither case produces tool output. See [how the interface explains errors](../../apps/macos/Layerglass/Improve/ReviewAction.swift).

A retry uses the original sessions, review mode and criteria for showing suggestions. It doesn't change when the schedule runs. Manual reviews and their retries keep messages without timestamps. A retry of an automatic review includes only messages with timestamps in the original period. If the first attempt didn't get session IDs, Layerglass selects sessions again for that period.

| Situation | When Layerglass removes the previous notice |
| --- | --- |
| A retry is in progress | Keeps the notice until there's a new result. It stays if the session can't be read again or there are no eligible messages. |
| The original record has session IDs and this review succeeds | Clears the notice only when successful reviews cover all the messages originally due for review. For older records without coverage data, it checks whether you retried that particular review. |
| The original record has session IDs and this review fails again | Replaces a failure for the same scope, set of sessions and time range. A scheduled review that's due also replaces the latest automatic failure for that scope. |
| An automatic review failed before it had session IDs | Replaces that notice when a retry produces a result. When a scheduled review in the same scope comes due and produces a result, it replaces the latest automatic failure notice. The notice stays if the review is due but there's no material. You can also dismiss it yourself. |
| The last review found no problems | Removes the notice when a review starts for the same set of sessions or a set that includes them. Notices for other sessions stay in place. |

## Automatic reviews

Layerglass saves [schedules](../../crates/layerglass-review/src/reviews/schedule.rs) by tool, setup and scope. They're off by default. The [timer](../../apps/macos/Layerglass/Improve/Schedule/ReviewClock.swift) uses the local calendar to decide when a review is due.

If you miss several runs, Layerglass catches up once when you reopen the app or wake your Mac. Automatic reviews only make suggestions.

### Which messages are sent

The time the schedule last ran or was enabled determines when it runs next. The last successful checkpoint determines which messages to send. A manual review doesn't advance the schedule, so an automatic review may send the same messages again.

Layerglass uses the same period to select sessions and prepare material. It starts just after the checkpoint and ends 5 seconds before Layerglass starts reading for this run. The end never falls before the previous checkpoint.

Messages from the last 5 seconds and any added during the read wait for the next run. When loading a schedule, Layerglass moves a future checkpoint back to the current time. It adjusts the last run time only if it's more than a day ahead, so small clock changes don't trigger the same review twice.

| Situation | Run time and checkpoint |
|---|---|
| You turn the schedule on for the first time or turn it back on | Layerglass starts timing from that moment and saves the selected client. |
| You change the time or client | Layerglass keeps the last run time and the last successful checkpoint. |
| You turn the schedule off | Layerglass cancels the automatic review for that scope. |
| The schedule changes | Layerglass checks the schedule that's due before reading sessions and rechecks all progress when registering the task. If the client or schedule has changed, it drops the old request without sending material or recording a run. It checks whether the new schedule is due and can retry at the same time. |
| The same tool is busy | Layerglass tries again in five minutes and keeps both timestamps. |
| There's no new material | Layerglass records the run time and the end of the period checked without starting the tool. |
| The run succeeds | Layerglass records the run time and the successful checkpoint. |
| The program is missing, you aren't signed in, your quota is insufficient or the run fails | Layerglass records the run time and keeps the last successful checkpoint. It explains why in **Suggestions**. You can retry or wait for the next scheduled review. |

### How the schedule for this Mac takes over projects

When you enable a schedule for **This Mac**, individual project schedules for the same setup pause. The time you enable it determines when it's due. Layerglass starts reading from the earliest checkpoint among the enabled project schedules.

If there are no project schedules, reading starts from the time you enable the schedule for **This Mac**. The first run may resend messages already reviewed in other projects. Layerglass removes duplicate quotes when merging suggestions.

Runs for **This Mac** advance only that schedule's record. When you turn it off, each project takes the later of its own last run time and the one for **This Mac**. It does the same for the last successful checkpoint. Projects pick up any periods left by failed or canceled runs.

## Commands for each tool

Layerglass uses a single-run command for each of the seven tools. Before each run, it starts a separate login shell to read the terminal environment. It waits up to ten seconds and falls back to a minimal environment on failure. It then starts the program directly.

Manual reviews and edits prefer the client selected at the top of the window. Automatic reviews prefer the client saved with the schedule. If that client has no command-line program that can run in the background, Layerglass uses the first available program for the same tool in scan order. It keeps the original configuration directory, account and rules. If none is available, Layerglass reports that it couldn't find the program. It doesn't search `PATH`.

Layerglass uses the account and model from the selected setup. For each run, it adjusts permissions, hooks, MCP and other options where the tool supports them. The sections below list the settings. [Kimi Code](../tools/kimi.md#one-off-reviews-and-edits) may trigger hooks and start MCP servers even during a read-only review.

Each tool has its own way of selecting a configuration. For example, [ZCode](../tools/zcode.md#one-off-reviews-and-edits) uses a temporary `HOME`.

Most tools receive the prompt on standard input. [ZCode](../../crates/layerglass-core/src/tools/zcode/agent.rs) receives the entire prompt as a command-line argument. Anyone who can inspect process arguments may see the material.

Project edits run in the project root. Global edits run in the selected configuration directory. If a file in the plan resolves to a target outside the working directory, Layerglass passes the nearest existing parent directory to the tool as an additional directory.

### Claude Code

[`claude -p --output-format stream-json --verbose --no-session-persistence`](https://code.claude.com/docs/en/cli-reference)

- Reviews and discussions request read-only access with `--tools Read,Glob,Grep --permission-mode dontAsk --json-schema <schema>`.
- Edits use `--tools Read,Glob,Grep,Edit,Write --permission-mode bypassPermissions` to write to [protected directories](https://code.claude.com/docs/en/permission-modes#protected-paths).

For [Claude Code](../tools/claude-code.md#one-off-reviews-and-edits), Layerglass adds `--strict-mcp-config --disallowedTools 'mcp__*' --settings '{"disableAllHooks":true,"permissions":{"blockReadsOutsideWorkingDirectories":true}}'`. It passes one `--add-dir` for each additional project.

### Codex

[`codex exec --json --skip-git-repo-check --ephemeral`](https://learn.chatgpt.com/docs/non-interactive-mode) takes `-` as its final argument.

- Reviews and discussions request read-only access with `--sandbox read-only --output-schema <file>`.
- Edits use `-c default_permissions="layerglass" -c 'permissions.layerglass={extends=":workspace",filesystem={":workspace_roots"={".codex"="write",".agents"="write"}}}'` and [keep .git read-only](https://learn.chatgpt.com/docs/permissions).

For [Codex](../tools/codex.md#one-off-reviews-and-edits), Layerglass adds `-c 'notify=[]' -c features.hooks=false -c features.plugins=false -c features.apps=false -c 'approval_policy="never"' -c 'web_search="disabled"' -c features.multi_agent=false -c features.multi_agent_v2=false -c memories.use_memories=false`. It passes an inline table using the names of servers in effect in the current scan, for example `-c 'mcp_servers={"a.b"={enabled=false}}'`. The read-only sandbox can read other projects. For edits, Layerglass specifies additional writable directories with `--add-dir`.

### Kimi Code

[`kimi -p --stdin --output-format stream-json --agent-file <file>`](../tools/kimi.md#one-off-reviews-and-edits)

- Reviews and discussions request read-only access and provide only `Read,Grep,Glob`.
- Edits also provide `Edit,Write`.

### OpenCode

[`opencode --standalone run --format json --agent layerglass`](../tools/opencode.md#one-off-reviews-and-edits)

- Reviews and discussions request read-only access. The temporary agent can only read and search.
- Edits also permit `edit` and `write`. In 2.6.7, `edit` also permits requests to [remove a Git worktree](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/tool/plugin/opencode.ts#L218-L237).

### ZCode

[`zcode --prompt <prompt> --output-format stream-json --no-color`](../tools/zcode.md#one-off-reviews-and-edits)

- Reviews and discussions request read-only access with `--mode plan`. Layerglass also removes the editing tools.
- Edits use `--mode edit` and permit `Edit` and `Write`.

### OpenClaw

[`openclaw agent exec --json --message-file - --code-mode direct`](../tools/openclaw.md#one-off-reviews-and-edits)

- Reviews and discussions request read-only access with `--config-override` to permit only `read`.
- Edits also permit `write`, `edit` and `apply_patch`. Without additional directories, edits stay within the workspace. With additional directories, Layerglass turns off the `workspaceOnly` restriction for this run.

### Antigravity CLI

[`agy --no-server --input-format stream-json --output-format stream-json`](../tools/antigravity.md#one-off-reviews-and-edits)

- Reviews and discussions request read-only access with `--json-schema <file>` and explicitly deny `write_file(*)`.
- For edits, Layerglass sets `agentMode` to `accept-edits`.
