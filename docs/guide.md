# Layerglass user guide

English · [简体中文](guide.zh-CN.md)

Choose **This Mac** or a project at the top of the window, then pick a coding tool. Open **Configuration** to inspect its files. In **Improve**, you can revisit sessions, ask your tool to review selected conversations and decide whether to change your rules.

[Trace a setting](#trace-a-setting-or-skill) · [Find duplicates](#find-duplicates-and-broken-references) · [Read a session](#revisit-a-session) · [Write a rule](#turn-a-reminder-into-a-rule) · [Undo](#undo-a-change) · [Schedule reviews](#schedule-reviews) · [Shortcuts](#keyboard-shortcuts) · [FAQ](#faq)

## Trace a setting or skill

Suppose you edited the `commit-message` skill for OpenCode, but your commit messages still look the same.

1. Choose the project and OpenCode, then check the project path and configuration folder in **Configuration › Overview**. If you have several clients, check which one is selected in the toolbar.
2. Open **Skills** and find `commit-message`, or press ⌘K to search by name.
3. Select the copy marked **Overridden**, if there is one. Follow the path under **Overridden by** in the details pane.
4. Check whether the `SKILL.md` that takes precedence is the file you edited.

To check the client version, switch to **This Mac** and open **Overview**. A tool you install while Layerglass is open appears when you return to the Layerglass window.

For a setting, start with its value and source. If the details also show an **Effective value**, compare it with **Value in file**. For project instructions, check load order, imports and project trust.

Layerglass predicts what will load from the files on your Mac. Launch options, environment variables and temporary permissions can change the outcome. To check a particular run, [open the session](#revisit-a-session).

## Find duplicates and broken references

| What to look for | Where to look in Configuration |
| --- | --- |
| Another copy of a skill or setting | Press ⌘K, search by name and select **All scopes**. Compare the paths across tools and projects. |
| Other tools affected by an edit | Open **Sharing** and follow each tool's entry. Two tools can point to the same file even if only one loads it. |
| An invalid file or a missing script | Open **Health** and select an issue to see the cause and a suggested fix. Layerglass jumps to the line when available. |

Normal overrides and disabled items don't count as errors. If you see **Check incomplete**, look for files Layerglass couldn't read. Make any fixes in your editor or coding tool and check again after Layerglass refreshes.

## Revisit a session

To find the last edit before a failed test, start with the command that ran it.

1. Open **Improve › Sessions** and press ⌘K to filter by title, project or branch. Click a session title to open **Timeline**.
2. Press ⌘K again and enter a command name such as `pnpm`. Search covers your messages, the tool's replies and step titles.
3. Select the failed command to read its output and exit code. Use the button at the end of the turn, for example **Show all 38 steps**, to see the surrounding steps.
4. Press ↑ to move back a step, or select an edit to see the diff.

| Tab | What you can check |
| --- | --- |
| **Files** | Expand a file to see each edit. Click the message that prompted it to return to the timeline. |
| **Rules** | Read the rules at the time of the session and see whether the files have changed or disappeared since. |
| **Session info** | Check time, token usage by model and cost. For supported sessions, copy the command to resume in Terminal. |

Details depend on what the tool recorded. A rule missing from the record may still have loaded.

## Turn a reminder into a rule

In two different sessions, you reminded Claude Code to use pnpm for this project. Ask it to check for an existing rule before deciding whether to update `CLAUDE.md`.

Reviews, messages and accepted suggestions run your tool and may use your network connection and quota. Layerglass requests read-only access for reviews and discussions. Check [what the tool receives](../SECURITY.md#what-the-tool-receives) before you start.

1. In **Improve › Sessions**, check both sessions. Earlier selections go to review even if you've filtered them out of view. Look for **2 selected** at the bottom before clicking **Review**.
2. Expand a card in **Suggestions**. Read the reason, click a quote under **What you said** to check the original conversation, then compare it with **Files to change**.
3. Switching between saved drafts, editing and restoring drafts all happen locally. Choosing an option marked **ask Claude Code to draft it** opens the discussion and runs the tool immediately. This may use your network connection and quota.
4. Choose the project name for a project rule. If the original suggestion offered **All projects**, that draft targets personal rules. Accepting it may affect other projects using this setup.
5. To cover `npx` too, click **Discuss** and ask for a revision in the side column, or click **Edit** to write it yourself. The reply shows the revised text. Press Esc to return to the card. Expand the previous draft to compare it with the current one. If you click the draft number and select an older version, it immediately becomes a new draft.
6. Check the wording, file paths and link targets before choosing **Accept** or **Reject**. A project file can point outside the project. **Accept queues the edit immediately, with no second confirmation or [per-edit approval in Claude Code](../SECURITY.md#edit-permissions).**

Layerglass backs up the listed files first and stops if a backup fails. Open **Results** to see the actual diff and, after reviewing newer sessions, whether the issue came up again.

## Undo a change

1. In **Improve › Results**, expand the change.
2. Check each file's diff. Even a suggestion marked **Couldn't change** may have left partial edits.
3. Click **Undo**. Layerglass tries to preserve later edits and asks you to resolve conflicts. If a file is too large or unreadable, you may see only the reason for the conflict.

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="images/result-en-dark.webp">
    <img src="images/result-en-light.webp" alt="An accepted suggestion in Results shows the line added to CLAUDE.md, the reason, the original messages and the Undo button.">
  </picture>
</p>

| When edits conflict | What happens |
| --- | --- |
| **Cancel** | Stops the undo and keeps the backups. |
| **Restore to before this change** | Discards all later edits to the conflicting files, including any you can't see here. Save a copy of anything you want to keep first. |
| **Undo the other files only** | Keeps conflicting files as they are and discards their backups for this change before restoring the rest. Those backups are gone even if another file fails to restore. |

The third option appears only if other files can be restored safely. Layerglass can't undo edits without a backup. After undo, the suggestion returns to the pending list.

## Schedule reviews

Each scheduled review picks up where the last successful check left off. A manual review doesn't move that starting point, so the same messages may be sent again. When **This Mac** takes over project schedules, it starts at the earliest project checkpoint and may resend messages already reviewed in other projects.

1. Choose a tool and configuration. Select one project or **This Mac** for every project using that configuration.
2. In **Improve › Sessions**, turn on **Automatic review** at the top right. It's off by default and starts with a daily schedule at 22:00.
3. Click the time next to the switch. Under **Repeat**, pick **Every day** or a day of the week. Under **Time**, pick a local hour.

When a review is due, Layerglass runs the tool only if there are eligible messages. If you miss several runs, Layerglass catches up once when you reopen it. You'll see a suggestion only after the same issue comes up at least twice, and you decide whether to accept it.

If a project says **Enabled for this Mac**, switch to **This Mac** to change the schedule. Turning it off there lets existing project schedules resume.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| ⌘1 / ⌘2 | Switch to Configuration or Improve |
| ⌘K | Search configuration, filter sessions or search an open session |
| ⌘O | Inspect a project temporarily |
| ⌘[ / ⌘] | Go back or forward |
| ⌘N / ⌘T | Open a new window or tab |
| ⌃⌘S / ⌘, | Toggle the sidebar or open Settings |
| ⌘A / Esc | Replace the selection with all filtered sessions or clear it. While typing, ⌘A selects text |
| ⌘↩ | Review the selected sessions or the open session |
| ↑ / ↓ | Move between steps in the timeline |
| ↩ / ⌥↩ | Send a message about a suggestion or insert a line break |

## FAQ

**My project isn't listed. How do I open it?**

Press ⌘O and select its local folder. This leaves your tool's trust settings unchanged.

Layerglass may keep refreshing the folder after you switch to **This Mac**. Click **End preview** to revoke access.

**How do I add a configuration stored elsewhere?**

Press ⌘, to open **Settings**, expand **Folders you added** and click **Add Folder…**. Removing an entry leaves the folder untouched.

**Does a listed MCP server have a working connection?**

Layerglass reads the configuration without testing the connection. Expand **Verify in the original tool** in the server details to check connection and authorization in your tool.

**Why can I read sessions but not review them?**

Browsing uses local records. Reviews need a working command-line program. The **Review** button can appear before Layerglass finds one.

If the selected client doesn't provide one, Layerglass tries other installations of the same tool found during the scan. It may run a different version with your chosen configuration. It doesn't search `PATH` at review time.

In your tool, check your provider's sign-in status or API key and your usage limits. If that tool already has a task queued or running, wait for it to finish.

**Does closing the window stop a review?**

Tasks continue in the background. Click **Cancel** in **Suggestions** to stop a review. Quitting Layerglass or turning off **Improve** stops background tasks.
