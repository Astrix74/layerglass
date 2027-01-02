# 0004 The Improve module

Accepted. Session reading stays in the read-only core. A separate backend runs tools, stores suggestions and restores files.

## Context

Improve has to open very long sessions and tell the user's messages apart from automatic ones and those of other agents. A review has to limit how much material it sends, and use the configuration and account the user selected. Static checks in the core forbid writing files, using the network and starting programs.

## Decision

Each of the [three Rust crates](../../ARCHITECTURE.md#how-the-parts-work-together) has its own limits. The app interface gives Swift snapshots and tasks. The core uses the code in each tool module's `sessions/` directory to read records and describes commands in `agent.rs`. Every tool must state whether it supports these two abilities, and a test goes through the registry to check.

The Improve backend runs manual and automatic tasks the same way. [Clippy rules](../../crates/layerglass-review/clippy.toml) restrict processes and file operations. The runner may write the files a command needs to its own temporary directory, and only `change/` may write the user's files. Updates are separate. The app menu opens an independent program for them.

| Choice | Reason |
| --- | --- |
| Keep one directory per tool | Sessions and configuration share internal code. One crate per tool would force those interfaces to become public, and tests already restrict dependencies between directories. |
| Read existing sessions | There's no plugin or hook to install, and older records are available too. |
| Ask a tool the user is signed in to | Calling a model service directly would mean managing keys and costs separately. |
| Use one-off commands | Persistent connections such as ACP and app-server can confirm each write, but would mean implementing three protocols. The user confirms the edit when accepting it, and a one-off command can use the tool's own permission settings. |
| Let the coding tool make the edit | One suggestion may change several files, or even create scripts and tests. Applying a text diff isn't enough. |
| Put the session pages in **Improve** | For now, sessions mainly serve reviews. The reading layer is independent, so the pages can move out if Layerglass adds usage statistics or lets users continue a session in another tool. |

## Consequences

**Browsing belongs to a window, tasks belong to the app.** A window hands over its selection, and each module keeps its own access and history. The app stores and queues discussions, and progress reaches every window through the existing listener. Closing a window doesn't withdraw a registered task. See [window state](../specs/window.md#menus-and-window-state).

**The index stays in memory.** Layerglass reads a session once from start to end and keeps only the position of each step, summaries and counts. It reads the text when a step is expanded. That saves maintaining an index on disk and deciding when it's stale. [SQLite copies](../specs/sessions.md#sqlite-sessions) are released with their connections.

**Suggestions and backups share one database.** Suggestions, quotes, session IDs and changes refer to one another, and accepting a suggestion has to update its status and save backups in one transaction. Reading OpenCode and ZCode sessions already needs SQLite, and rule files are usually tens of kilobytes. [Improve records](../specs/reviews.md#which-records-are-kept) and original files are therefore stored together.

**Undo depends on backups.** Global configuration usually isn't in a repository, and a project may not use Git. If a planned backup fails, the edit stops. Other files are backed up where possible. After a cancellation or an interruption, Layerglass also checks files the tool didn't report. Some [changes may still be impossible to undo](../security-model.md#edit-scope-and-backups).
