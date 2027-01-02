# The Improve pages

Select records in **Sessions**, then open **Suggestions** to check the quotes, discuss each suggestion and revise the draft. In **Results**, you can inspect the diff or undo a change. **Clicking Accept queues the file edits immediately. There's no second confirmation.**

[Sessions](#sessions) · [Reading the timeline](#reading-the-timeline) · [Suggestions](#suggestions) · [Results](#results) · [Failure messages](#failure-messages)

- The sidebar count shows how many suggestions await your decision in the current scope. Collapse **Improve** to see the total across all tools and projects. A progress indicator beside **Suggestions** means a tool is reviewing sessions or answering a question. One beside **Results** means a tool is making changes.
- In the session list, ⌘K filters by title, project or branch. In an open session, it searches messages, replies and step titles. Starting a search from **Suggestions** or **Results** takes you back to the list first. Search is unavailable when the current scope has no sessions.
- When you switch tools, projects or setups, the current page switches to the new scope. If a session is open, you return to the list. Going back restores the previous setup, page, expanded items and filters. If Layerglass finds no tools or configurations, the page lists the supported tools.
- With **Keyboard navigation** on in System Settings, Tab moves focus, Space activates the focused control and ⌘↩ starts a review. See [Interface appearance](../code-style.md#interface-appearance) for control styles.

## Sessions

Filter the list, then check the sessions you want to review. Layerglass counts the messages and steps in a session only when you open it. If it can't read the list, it shows **Couldn't read the sessions** and the specific reason.

| Where | What appears |
|---|---|
| Header | An icon and the title **Sessions**, with the configuration folder and session count on the next line |
| Right side of the header | The **Automatic review** switch. When it's on, the schedule appears to its left, for example **Every day 22:00**. Click it to change the schedule in a menu. |
| Below the header | A field to filter by title, project or branch. If you haven't reviewed any sessions in this scope, a sentence below the field explains what a review does. |
| First line of each row | A checkbox, title, pending suggestion count and time. **Reviewed** appears when reviews cover all messages and there's nothing new. |
| Second line of each row | For **This Mac**, the project folder comes first. The line then shows the Git branch, most recent model, subagent count and record size where available. Narrow windows give the project priority and truncate folder and branch names in the middle. |
| Bottom | Once you select sessions, a bar shows the count, for example **2 selected**. It has a button to clear the selection and a **Review** button. It spans the bottom of the window without covering the last row. |

### Selecting and reviewing

1. The list groups sessions by date. Click the checkbox beside a date to select the whole group. A dash indicates a partial selection. Clicking a row's checkbox changes only the selection. Click anywhere else in the row to open the session.
2. Changing the filter keeps your selections. Selected sessions still go to review even if the filter hides them. ⌘A replaces the selection with the current filtered results and Esc clears it. While you're typing in the filter field, ⌘A selects text and Return takes you back to the list.
3. Click **Review** or press ⌘↩. If the review starts, **Suggestions** opens to show progress. If a record was deleted or the database is busy, the current page keeps your selections and explains why the review couldn't start.

You can also press ⌘↩ to review an open session. The shortcut won't start a review while a toolbar popover is open or you're choosing a word from your input method's suggestions. When the same tool is busy, Layerglass disables the button and explains why.

If you cancel in the window where you started the review, it keeps your original selections even if you switched projects or minimized the window in the meantime. Canceling in another window leaves the selections in every window unchanged.

### Setting up automatic reviews

In the schedule menu, choose **Every day** or a day of the week, then pick a time. All times are on the hour. For **This Mac**, the switch controls all projects that use this tool's current setup. If automatic review is already on for **This Mac**, the project switch shows **Enabled for this Mac** beside it. The switch is on and you can't change it in the project.

Tools that don't support reviews have no checkboxes or switch. See [Automatic reviews](reviews.md#automatic-reviews) for how schedules catch up and take over from one another.

## A single session

If Layerglass can't read a session, it shows **Couldn't read this session** and the specific reason. If a [refresh fails](../../apps/macos/Layerglass/Improve/Session/OpenedSession.swift), it removes the old timeline and details pane and stops searching.

Details depend on what the tool recorded. The page omits fields for missing exit codes, durations, costs or hook records.

| Where | What appears |
|---|---|
| Header | Click **Sessions** on the left to return to the list or **Review** on the right to review the current session. |
| Title | Up to two lines, followed by the start and end times, tool name, version and model. For **This Mac**, the project folder appears on a separate line. |
| **Related suggestions** | Appears only when there are suggestions. The first line shows the title and status. The second lists other sessions that mention the same problem. |
| Tabs | **Timeline**, **Files**, **Rules** and **Session info** |

For a session without its own title, Layerglass uses the first paragraph of the first message. It removes backticks around inline code when displaying the title. Clicking **Sessions** in the sidebar also returns you to the list.

Hover over a related suggestion to highlight its title and description together. Click the suggestion to go to its page or a session name to open that session.

### Reading the timeline

Sessions open on **Timeline** by default, with one card per user message. A collapsed card shows your message, the beginning of the tool's last reply and a summary of the turn, for example **5 edits · 4 commands · 1 failed · 5m**. The time appears on the right. The reply preview skips headings and takes the first paragraph of body text. If it ends with a colon, the preview includes the next paragraph too.

Click anywhere on the card to expand it. You'll see more of the message and the tokens used in that turn, followed by each step in chronological order on the same card. Collapsing the card also closes the step you're viewing in the details pane.

Each time the date changes in the record, the new date appears above the next card. Right-click to copy the full message.

The first line of a typical step shows an icon for its kind and the command, file, query or task beside it. The start time on the right includes seconds. If the step failed, was denied or was interrupted, the line shows its status. Failed commands also show the exit code when known.

The second line shows the result and duration, using milliseconds for durations under a second. It also indicates when the record explicitly says there was no output. Thoughts and replies take up to three lines and have no separate result. See [Timeline](sessions.md#timeline) for the fields for each kind of step.

When you expand a card, Layerglass reads the steps first. It waits until each row is visible to read its result. The details pane lays out its contents at its final width before sliding in from the right. A loading indicator appears only if the wait exceeds 150 milliseconds.

**Search and filters**

The search field and filter menu sit at the right end of the tab row. Search checks your messages, step titles and the tool's replies. Only matching turns remain. They expand automatically and show only matching steps. Click **Show all 38 steps** in the last row to see the whole turn. The step open in the details pane stays on screen.

If you change the search term and the open step is no longer in the list, it closes in the details pane. If only your message matches, that's all you see.

You can filter by **Thinking**, **Edits**, **Commands** or **Failures**. With a filter selected, search checks only steps of that kind and skips your messages. The last row reads **Show all 5 steps of this type**.

**Viewing and copying**

Click a step to see its input, output and result on the right. Press ↑ or ↓ to move between steps. If the record includes hooks, **Hooks** at the bottom of the details pane shows how each one ran. Layerglass copies the full record when possible and warns you if it has to truncate it.

- The title identifies the file, query or task. Commands, thoughts and replies use the kind of step as the title. Above the body, the pane shows the time, duration and result, plus any working directory, time limit, sandbox, background status and output location the tool recorded.
- Replies display Markdown headings, lists, quotes, tables and code blocks. Oversized tables appear one row at a time. URLs follow the link text and aren't clickable. Your messages appear as written, with recognized credentials masked.
- Commands, input, output and replies have separate copy buttons. Each section has a 4 MiB limit. If it exceeds the limit, Layerglass shows and copies as much of the beginning as it can read. Before copying the full text, it checks the version of the step or message and discards stale results if the contents changed. If you copy something else while waiting, the later request takes precedence. The earlier request no longer writes to the clipboard or shows a notification.

### Changed files

Each file shows the number of edits and lines added and removed. Expand it to see the diff for each edit and the message that prompted it. Click the message to return to that point in the timeline.

### Loaded rules

Expand a rule to see what it said at the time and [how it compares with the current file](sessions.md#loaded-rules).

### Session info

The top card shows duration, your message count, operations, files changed, tokens and cost. Below the figures are counts of failures, lines added and removed and output tokens. The figures wrap onto multiple lines in narrow windows.

Each group spans a full row. The labels in each group have the same width. Values are left-aligned in the column to the right.

| Group | Contents |
|---|---|
| **Activity** | Start and end times, time spent working, counts of each kind of operation, interruptions, context compactions and model service errors. The group omits events that didn't occur and uses the local date format. |
| **Token usage** | Input, cached, output and reasoning tokens by model, plus context usage for the latest request, the model's limit and the recorded cost |
| **Configuration used** | Uses and failures for each skill, MCP server, subagent and hook, with the most frequently used first. Hooks appear under **Hooks**. For unavailable MCP servers, the group indicates whether the connection failed or you need to sign in. |
| **Subagents** | Each subagent's task, model, time and operation count. Click a row to open that subagent's session. |
| **Execution** | Tool and version, where you opened the session from, configuration folder, provider, models used, reasoning effort and permission mode |
| **Location** | The project folder, Git branch, commit at the time, remote repository and linked pull requests. You can also copy the command to resume the session in Terminal with one click. |
| **Record** | The tool's session ID, record size and count of **Unreadable records** |

Usage without a recorded model gets its own row. A total appears only when there's more than one row. If Layerglass can't distinguish models at all, it shows only the total.

## Suggestions

Before your first review, the page explains where suggestions come from and offers **Choose sessions**. Once you've handled every suggestion, it shows **All suggestions handled** and offers **Results** and **Choose sessions**.

| Where | What appears |
|---|---|
| Review in progress | A progress indicator, **Claude Code is reviewing 2 sessions**, the session title, current step, elapsed time and **Cancel** |
| Incomplete manual review | A warning icon, **The review of 2 sessions didn't finish**, the session title, reason, **Retry** and a close button |
| Incomplete automatic review | The message changes to **The automatic review didn't finish** and includes the time range it checked. |
| No problems found | A close button appears beside **Nothing needs changing in these 2 sessions.** |
| **Pending elsewhere** | The bottom of the page lists pending suggestions outside the current scope, with a count for each tool. Suggestions for the same tool appear under **Other projects**. If there are several setups, the directory appears too. |

Review notices show only the first session title. Hover over it to see all the titles. If there are no suggestions yet, a message below the progress indicator explains that the review runs in the background and you can leave the page.

Click a row under **Pending elsewhere** to see all suggestions for that tool on this Mac.

When you review the same sessions again, the outcome of the retry determines whether the previous notice stays. See [Failures and retries](reviews.md#failures-and-retries).

### How suggestions are ordered

Each suggestion has a card. The most frequent problems come first. The first line shows the title. The second shows how the tool classified the cause and how many sessions were involved. The scope appears on the right when the card is collapsed. While the tool answers, the second line shows progress unless the discussion is open.

Cards start collapsed. A card opens automatically if it's the only suggestion or you came from **Related suggestions** in a session. Once you collapse it yourself, it no longer opens automatically.

After a successful review in the same scope, new suggestions get the label **New suggestion** and those that came up again get **Just updated**. Layerglass skips the labels on the first load when there's nothing to compare against or when all pending suggestions are new. The next successful review or a change of scope updates the labels. A review that finds no problems clears them. Returning or merging suggestions leaves them alone.

During reviews and edits, the progress indicator shows whether the tool is reading, editing or running a command. Layerglass masks secrets in commands and paths first. It displays your home folder as `~` when the path to it ends the title or is followed by `/`.

### Deciding whether to accept

**Why.** Check the tool's explanation against your messages and the file contents before accepting. A separate line beginning with **Couldn't verify:** lists anything the tool says it couldn't check. If the problem came up again after an edit, the card shows the date of the last change.

**What you said.** Each message gets a row, newest first. The card shows three at first. Click to see the rest. Each row shows up to three lines of the quote, the session it came from and the time.

If the quote matches the session title, the row omits the title. If it comes from another project, the row names that project. Click a row to open the session at that message. Layerglass briefly highlights it and expands its steps.

**Files to change.** Each file shows its path and the proposed edit. The heading includes a draft menu when there are several drafts. On the right are **Edit**, **Discuss** and, when there's a choice, the scope control. You can choose any project the quotes came from that Layerglass can still verify. If draft 1 included a global change, you can also choose **All projects**.

If there are exactly two options, both have drafts and there's enough room, they appear side by side. Click either one to switch. Otherwise, a menu indicates when the tool needs to write a draft, for example **app (ask Codex to draft it)**. Choosing that option opens the discussion and runs the tool to draft the change. Layerglass requests read-only access. The tool may use the network and your quota.

**Decision.** If an action failed, the card explains why above the buttons. While the discussion is open, the reason for a message that wasn't sent or a draft that couldn't be changed appears above the message field instead. The target of the edit appears on the left, with **Reject** and **Accept** on the right. **All projects** changes personal rules and may affect other projects that use this setup. Even if you choose a project, check file paths and [link targets](reviews.md#quotes-and-files).

### Discussing and editing a draft

Click **Discuss** to open a side column and start typing. The button counts your messages, for example **Discuss (2)**. A warning icon means the last reply failed. Stopping the tool yourself doesn't trigger this warning. If the tool doesn't support reviews, you can still read an existing discussion.

**Discuss with Claude Code** shows the suggestion title and [the latest messages](reviews.md#drafts-and-versions), oldest first. Your messages align to the right and replies to the left. The column opens at the latest message and follows replies until you scroll up. Replies that produced drafts show their draft numbers. The card beside the column shows the current draft. In a narrow window, or when the column fills the window, it covers the card. The reply that produced the current draft then shows its files and proposed text.

The message field stays at the bottom. You can enter up to 4,000 characters. Press ↩ or click **Send** to send the message. Press ⌥↩ to start a new line. Closing the column with Esc or the close button returns focus to **Discuss**. Unsent text stays available when you reopen the column or leave the page. Opening a quote and going back restores the card and discussion together. Collapsing the card, expanding another or making a decision closes the discussion.

Sending a message runs the tool. Asking to switch scope in a message may run it twice. If Layerglass can't find the command-line program, it shows an error. See [Discussions and drafts in a suggestion](reviews.md#discussions-and-drafts-in-a-suggestion).

While the tool answers, you can type your next message, click **Stop** or leave the page. You can't accept, reject, edit, switch drafts or change scope until the tool finishes. If the reply fails, the discussion explains why and lets you retry. The proposed change stays intact.

Expand the previous draft to compare the two drafts one above the other. Click the draft number and choose an older draft to restore it immediately as a new draft. See [Drafts and versions](reviews.md#drafts-and-versions) for which versions Layerglass keeps. Switching between saved proposals, editing and restoring all happen on your Mac.

Click **Edit** to change the text or remove files. Save or cancel the edit before sending a message. You must keep at least one file and leave paths unchanged. If another window creates a new draft, you must view it before accepting or rejecting the suggestion.

After you accept or reject a suggestion, the card stays in place and shows its status. The sidebar count goes down. After accepting, you can follow progress and inspect the file diffs. After rejecting, you can return the suggestion to the list.

New buttons ignore clicks during the system double-click interval. Reopening the page from the sidebar removes cards you've handled. Going back to the page keeps them.

## Results

If you haven't handled any suggestions, the page explains that results will appear here.

| Where | What appears |
|---|---|
| Filters | **All**, **Changed**, **Couldn't change** and **Rejected**, each with a count. Edits in progress appear only under **All**. |
| Effects | Once the tool has applied a suggestion, a line below the filters shows how many problems have come up again and how many haven't. It also counts those marked **Too early to tell** because you haven't reviewed newer sessions yet. |
| Order | Edits in progress come first. The rest appear in time order. |
| Cards | Cards look the same as in **Suggestions**. Each row shows a status icon, title, result and the files that changed. For three or more files it shows only the count. The scope and time appear on the right. |
| Later reviews | Once you've reviewed newer sessions after a change, the card shows **Hasn't come up again** or **Came up again**. |

Expand a row and choose what to do next based on its status.

| Status | What appears |
|---|---|
| **Making changes** | The current action and **Cancel** |
| **Changed** | Why the tool made the suggestion, what changed (the tool's explanation and each file's diff), **Since this change**, **What you said** and **Undo** |
| **Couldn't change** | Check the reason and any diffs first. You can retry once you've resolved any unverified changes. If no changes remain, you can return the suggestion directly to the list. |
| **Rejected** | The reason, **What you said**, **Files to change** for the scope that the card showed and **Return to suggestions** |

### After the change

**Since this change** shows how many sessions you've reviewed since the edit and whether the problem came up again. See [After the change](reviews.md#after-the-change) for how Layerglass calculates this. If the problem recurs, the card lists the later messages in which you mentioned it. Click a quote to open it just as you would in **Suggestions**. Below the quotes, you can open the resulting suggestion. If it belongs to another project, Layerglass switches to that project. If you haven't reviewed any newer sessions, a message explains that the results will appear here once you do.

### File differences

Above each file's diff are its path and the number of lines added and removed. A border surrounds the diff. Adjacent lines of the same kind form a block and the background color spans the full width of each line. If the diff starts after the first line, a label such as **Line 10** shows where it starts. The diff hides `@@`.

The diff indicates when the file has no final newline. It omits the `--- original` and `+++ modified` lines from the body. Permission changes appear as text, for example **Permissions changed from 0644 to 0755**. Text also indicates when a file was created or deleted.

If the files and their permissions are already as they were before you accepted, the card says so and **Undo** only returns the suggestion to the list. For a file without a backup, the card shows only the path and explains that it can't show the diff or undo the change. Whenever it can't show a change, it explains why instead of leaving a blank space.

### Failed edits and conflicts

If this attempt left no changes, the card lists the files the tool planned to edit. If only changes from the previous attempt remain, the card identifies their source.

If both attempts left changes, the card tells you that some came from the previous attempt. If the source is unclear, check the explanation for each file.

Before dealing with files left by a failed or interrupted edit, see how the backend checks changes in [Edits after accepting](reviews.md#edits-after-accepting). A failed suggestion returns to the pending list with your edited drafts intact when there's new evidence and no outstanding changes.

- Layerglass asks for confirmation if it can't automatically merge later edits or hasn't verified the previous change. The buttons and explanations scroll into view automatically. If a file is too large or unreadable, you may see only the reason for the conflict.
- **Restore to before this change** discards all edits to the conflicting files since you accepted, including any you can't see here. Save a copy of anything you want to keep first. **Cancel** stops the undo and keeps the backups.
- **Undo the other files only** appears only if Layerglass can safely restore other files. It leaves all conflicting files as they are and deletes their backups for this change before undoing the edits to the other files.
- Secondary text above the buttons explains what each choice discards. VoiceOver also reads it aloud.

  > If you undo only the other files, you can't restore the conflicting files from this backup later.

- If files change again while you confirm and conflicts remain, Layerglass updates the conflict details, scrolls the buttons back into view and asks again. If a symbolic link changes target or a directory is unsafe, the app stops writing.

After you undo, return a suggestion to the list or retry, the card stays in place and updates its status. Suggestions you undo or return go back to the pending list. The card tells you if Layerglass merged one into an existing suggestion. Cards reorder when you switch filters or reopen the page from the sidebar. Canceling an undo leaves the original result unchanged.

## Failure messages

| Situation | What appears |
|---|---|
| Layerglass can't read a session | Depending on the cause, you might see **This session is no longer on disk.** Another possible message is **The tool is writing to its session database. Try again in a moment.** Automatic review failures stay in **Suggestions**. |
| You aren't signed in | **Claude Code isn't signed in. Run `claude auth login` in Terminal to sign in, then try again.** |
| You've used up your quota | **Claude Code has reached its usage limit.** If the tool gives a reset time, it appears too. |
| The model service is unreachable | **Couldn't reach the model service for Claude Code. Check your connection and try again.** The masked error appears below in a monospaced font. |
| The program is missing | **Couldn't find the command-line program for Claude Code.** |
| The review times out | **The review didn't finish within 30 minutes.** |
| No files changed | The tool's explanation, if it gave one. Otherwise, **Claude Code didn't change any files.** |
| You stop the task | **You stopped this change.** If you cancel a review, the notice disappears immediately without a message. |
| The app quits or you turn off **Improve** during a task | **This task was still running when Layerglass quit or Improve was turned off.** |
| The reply has the wrong format | **Claude Code didn't reply in the required format.** |
| Other failures | **Claude Code reported an error:** The tool's last error appears below in a monospaced font. If it gave no explanation, the message reads **Claude Code didn't finish.** |
