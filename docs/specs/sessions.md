# How sessions are read and counted

Layerglass lists sessions from local records first. It counts messages and actions only when you open a session. The timeline, file changes and usage reflect only what the tool recorded. Layerglass doesn't guess missing values.

[The list](#the-list) · [Who said it](#who-said-it) · [Timeline](#timeline) · [Session info](#session-info) · [Records of each tool](#records-of-each-tool) · [Reading and refreshing](#reading-and-refreshing)

## The list

When you select a project, you see only sessions in that project for the current tool and configuration. Choose **This Mac** to browse and review sessions across projects. For the window controls, see [Sessions](suggestions.md#sessions).

- Layerglass sorts sessions by last activity and groups them under **Today**, **Yesterday**, **Previous 7 Days**, **Previous 30 Days** and earlier months.
- The title comes from the name the tool saved. If there's none, Layerglass uses the beginning of the first user message.
- The folder where the session ran determines its project. The project ID matches the one in the project list.
- Subagent sessions appear under the session that started them and don't get separate rows.
- Within a single listing for one setup, Layerglass removes duplicates by file identity and session ID.
- Background sessions the tool starts on its own, such as Codex sessions for automatic approvals, don't appear.
- Reviews and edits that Layerglass starts don't appear and never go back into review.

For records stored one per line, Layerglass first extracts a summary from the beginning and end of the file. It leaves the latest model blank if it can't determine which one the tool used. Scrolling the list doesn't trigger a line-by-line count of the entire session. For sessions in a database, Layerglass gets the size when you open the session. Reviews read the selected records separately.

## Who said it

Tools often label text you didn't write as a user message. Layerglass checks the source of each message as it reads it.

| Source | Timeline | Evidence for review |
|---|---|---|
| Your messages, including ones you send while the tool is working | Visible | Yes |
| Your answers to questions and reasons you give for denying an action | Visible | Yes |
| Messages from other agents, including tasks Orca dispatches | Collapsed and labeled | No |
| Content the tool generates automatically, such as continuation messages, compaction summaries and notices | Collapsed and labeled | No |
| Unknown source | Visible and labeled | No |

Orca prefixes tasks with command instructions for the agent. The timeline starts at the task itself. For mail forwarded by Orca, the timeline shows only who wrote it and what it's about. It omits session IDs and the reply command at the end. If the tool didn't save a title, Layerglass uses the first user message or the assigned task.

When records distinguish pasted or selected text, Layerglass extracts your own requests, answers and annotations as evidence for review. Text pasted directly into an ordinary message may still go to the tool with that message. Layerglass excerpts long messages and indicates how many characters it omitted.

### Questions, selections and attachments

When the tool asks a question, [Codex records the question and answer in the same message](https://github.com/openai/codex/blob/cfbdbdcc4a6308425c91e70d30fca332f1bdd530/codex-rs/context-fragments/src/answered_question.rs). The timeline shows the question on a lightly shaded background with the answer below. The review uses the format "question → answer", as it does for questions from other tools.

Claude Code marks pasted text with numbered tags. The timeline shows it separately from the text you typed. Reviews don't quote it as your own words.

If you select part of a reply and annotate it, the timeline shows the selection and comment separately. Any request you add appears at the top. Only requests and comments you wrote can serve as quotes in a review or supply the default title.

Selections without comments remain visible. Layerglass shows only attachment names and never opens the attachments. When you reference another ChatGPT conversation in Codex, the timeline shows only its title. Text in that conversation doesn't count as something you said here.

Layerglass recognizes messages by format. When a client sends the same format to different tools, the timeline displays it the same way. In addition to Codex reply annotations, the timeline recognizes T3 Code [reply selections](https://github.com/pingdotgg/t3code/blob/f6a26a714cbd31d98535ae6866315717b5d484cb/packages/shared/src/assistantCitations.ts#L143-L169) and [file annotations, attachments and reply references](https://github.com/pingdotgg/t3code/blob/f6a26a714cbd31d98535ae6866315717b5d484cb/packages/shared/src/composerContextReferences.ts#L441-L587).

If an annotation is malformed or reference IDs don't match, Layerglass keeps the original text for viewing. Reviews exclude any text whose source Layerglass can't identify.

## Timeline

A session can include thousands of actions, so the timeline groups them into turns by user message. Each turn starts with the message and a one-line summary, for example **5 edits · 4 commands · 1 failed · 5m**. Expand the turn to see each step in chronological order.

The record determines whether each step shows **Finished**, **Failed**, **Not allowed** or **Interrupted**. Layerglass doesn't infer missing results or exit codes.

| Step | Result in the row | Facts in the details pane |
|---|---|---|
| **Thinking** | Up to three lines | Duration. The pane indicates when the record contains only a summary or the text is encrypted. |
| **Reply** | Up to three lines | Reply text |
| **Read** | First and last lines read and total lines in the file | File size |
| **Search** | Number of matches and files | Search arguments and whether the results are partial |
| **Edit** | Lines added and removed | Diff for each file |
| **Command** | Exit code, last line of output and total line count | Command description, working directory and time limit. The pane shows whether the command timed out, moved to the background or ran in a sandbox. It also explains the exit code and identifies the file holding the full output. |
| **Web** | Status code or result count | Content size |
| **MCP** | First line of output | Server and arguments |
| **Subagent** | First line of the result | Subagent type, model, tokens and action count. You can open the subagent's own timeline. |
| **Hook** | Exit code on failure | Command, exit code, duration and output for each hook |
| Session changes | Token counts before and after compaction and the retry number | Context compaction, model switches, user interruptions, model service errors and notices from the tool |

Hooks triggered by an action appear in that action's details. Hooks unrelated to a particular action, such as those that run at the start or end of a session, get their own step on the timeline. Hooks triggered by the same event share a step.

The row result and the text in the details pane come from the same source. Both mask secrets and sensitive files the same way. The index doesn't keep the full text. Layerglass reads it by position as it lays out steps in the timeline. For long output, it shows the beginning first and reads more on demand.

### What search covers

- Layerglass masks credentials before searching your own words, full tool replies and step titles. Matching ignores case. Search excludes command output, full reasoning text and messages forwarded by other agents.
- Layerglass reads short messages and titles from memory. It reads long messages and replies one at a time by position. Search lists up to 200 matching steps per turn. Expand the whole turn to see all steps.
- Changing the search term or leaving the session stops the current search immediately. For filtering and navigating to a match, see [Reading the timeline](suggestions.md#reading-the-timeline).

## Changed files

The list shows the files the session changed, the number of edits and lines added and removed. Expand a file to see each edit and the message that prompted it. This view uses the tool's records and keeps them separate from the current files on disk. The page explains that the tool may have no record of files a command changed indirectly.

## Loaded rules

Open a rule to see its contents at the time. You can compare it with the current file only if Layerglass can read the text now. A read failure doesn't prove the file was deleted. Codex records several `AGENTS.md` files as a single block, so you can't compare them individually.

A rule missing from the record may still have loaded. The page explains this when the tool recorded no rules at all.

## Session info

### How long a turn lasts

One round of work in the tool's records can span several timeline turns if you interject or answer a question. Conversely, if the tool keeps working for several rounds without another message from you, those rounds share a turn. Interrupted rounds count too.

- When the tool records the duration of a whole round, the turn durations add up to that total. Each turn except the last runs to the end of its last step or the start of the next turn, whichever comes first. The last turn gets the remaining time.
- Without a duration for the whole round, Layerglass estimates each turn from its own steps through the end of the last step. The estimate doesn't extend into the next round. If either the start or end time is missing, Layerglass makes no estimate.

### Models and usage

Models appear in the order the tool first used them. For the latest context size, Layerglass prefers an explicit count. Otherwise it adds ordinary input, cache reads and output. Output already includes reasoning tokens. Tool results, additional facts, hooks and notices are for local viewing only. They stay out of review material.

| Information | Claude Code | Codex |
|---|---|---|
| Where the session started | `entrypoint` | `originator` and `source` |
| Model and reasoning effort | Each reply | `turn_context` for each round |
| Permission mode | `permissionMode` | `approval_policy` and sandbox |
| Git | Branch and pull request associated through `pr-link` | Branch, commit and remote URL |
| Model provider | None | `model_provider` |
| Context usage | `usage` from the latest reply | Latest `token_count` and `model_context_window` |
| Hooks | `hook_*` attachments and `stop_hook_summary` | Runtime events don't appear in the session record |
| Unavailable MCP servers | `deferred_tools_delta` | None |
| Tokens (both exclude subagents) | Sum of `usage` from each reply after deduplication by reply ID | Count each request once, including compaction requests. Fill gaps with increments in `token_count` and count separately after a reset. |
| Cost | `totalCostUSD` from `cost-state` | None |
| Working time | `turn_duration` | `duration_ms` from `task_complete` and `turn_aborted` |
| Usage by model | Layerglass uses the reply ID to update usage for the original turn and model. Usage and model name may appear on different lines. Once Layerglass knows the model, it attributes the reply's full usage to that model. | `token_usage_record` deduplicated by request ID |
| Session changes | Compaction, retries, model switches after a refusal and notices | Compaction, errors, warnings and settings changes |

See [Claude Code](../tools/claude-code.md#sessions) and [Codex](../tools/codex.md#sessions) for how Layerglass handles continuations, branches and duplicates.

| Tool | Usage by turn and model | Working time | Actions and session changes |
|---|---|---|---|
| [Kimi Code](../tools/kimi.md#sessions) | Request usage and step completion events. Cache writes count as ordinary input. | `turn.ended` | Background tasks, subagent results, retries, hook sources and MCP connection failures |
| [OpenCode](../tools/opencode.md#sessions) | Assistant messages and compaction requests. A total alone can't be split across turns. | Calculated per turn | Background execution, timeouts, search counts, truncation, retries and compaction methods |
| [ZCode](../tools/zcode.md#sessions) | Assistant messages, model usage table and step completion records, in that order | `turn_usage` | Command usage table, compaction boundaries, retries and timeline notices |
| [OpenClaw](../tools/openclaw.md#sessions) | Count each reply ID once | Calculated per turn | Command directories, background execution, time limits, subagent models and compaction records |
| [Antigravity CLI](../tools/antigravity.md#sessions) | Planning replies. How the tool counts cached tokens is inferred. | Calculated per turn | Command descriptions, background status and arguments for MCP and subagents |

## Records of each tool

| Tool | Storage | Reasoning | Rules loaded at the time |
|---|---|---|---|
| Claude Code | One JSONL file per session | Text available | Files and contents |
| Codex | One JSONL file per session | Mostly encrypted, with a few summaries | Merged contents |
| Kimi Code | One JSONL file per agent | Text available | No per-file records found |
| OpenCode | SQLite | Text available | Paths and contents in the initial instruction snapshot |
| ZCode | SQLite | Text available | No per-file records found |
| OpenClaw | One SQLite database per agent | Text may be missing | The system prompt report lacks per-file text |
| Antigravity CLI | SQLite summaries and JSONL | Optional text | No per-file records found |

We've checked the structure of local records for Claude Code, Codex, OpenCode and ZCode. For evidence about the other formats and what remains unverified, see [Kimi Code](../tools/kimi.md#sessions), [OpenCode](../tools/opencode.md#sessions), [ZCode](../tools/zcode.md#sessions), [Antigravity CLI](../tools/antigravity.md#sessions) and [OpenClaw](../tools/openclaw.md#sessions).

The [Claude Code documentation](https://code.claude.com/docs/en/sessions#where-transcripts-are-stored) describes the record format as internal and subject to change between versions. The reader must count unfamiliar records and alert you when it encounters them. It must never skip them silently.

## Reading and refreshing

To list projects, the configuration scan reads parts of records or queries database copies for directories and timestamps. Session text stays out of the configuration results. Layerglass starts listing sessions only when you open **Sessions**. It checks for new content when the app returns to the foreground. For the scope of these reads, see [Files read only in part](../security-model.md#files-read-only-in-part).

### Opening a session

- Layerglass streams the session once and builds an in-memory index of positions, times, types, summaries and counts for turns and steps. It reads the text by position when you expand an item.
- When a file grows, Layerglass checks digests of the first and last 4 KiB of the portion it already read. It resumes from the previous position only if both match. A mismatch, a shorter file or a change in file identity triggers a fresh read.
- Layerglass checks the session ID and working directory both on first open and on refresh. If the record was deleted or the ID or directory doesn't match, it reports that the session is no longer on disk. This keeps a stale list from opening a different session. Other read errors also include the reason, such as a busy database. For how manual and automatic reviews handle these errors, see [Failures and retries](reviews.md#failures-and-retries).
- Switching clients or removing a folder invalidates the previous session list. Layerglass lists sessions again from a new snapshot. The previous contents stay visible during a refresh. Once Layerglass confirms that the refresh failed, the page clears the timeline and step details and stops searching.
- The index stays in memory until you close the session. When reading lines or querying database events, Layerglass skips and counts oversized or damaged records. See [Limits](../security-model.md#limits) for each format.

An ordinary configuration refresh preserves read access to an open session. Suspending the window, switching clients or removing the corresponding folder revokes that access.

### Display and truncation

Display, search and review all use text with secrets masked. There's no **Show the value** button. For long text, the index and the full view hold only the beginning. Layerglass masks the text before shortening it and also reads the 16 KiB after the cut, since only what follows may show that a value is a secret, such as the closing quote of a password with spaces. A value that goes on for longer than that counts as data. If the cut falls within a run of non-whitespace ASCII characters, Layerglass replaces the entire run with an ellipsis.

A run longer than 16 KiB may be code or data compressed onto one line. If the excerpt of that run contains a quotation mark, Layerglass keeps the text through the last quotation mark and discards the partial value. If a private key block lacks an end marker, Layerglass masks everything from the opening marker onward.

### SQLite sessions

The app clones only the main SQLite database and `-wal` into Layerglass's private directory. The copy rebuilds `-shm` on its own. [Opening the original database read-only](https://www.sqlite.org/wal.html#read_only_databases) can leave files in the original directory. Opening it as immutable can miss recent writes.

Layerglass checks both files' IDs, sizes and modification times before and after cloning. It makes up to three attempts if either file changes or can't be opened. A size limit applies across volumes and on volumes without copy-on-write support. If the files together exceed 1 GB in either case, Layerglass skips the copy and explains why.

Layerglass deletes the copy as soon as it finishes reading the list. Opening a session creates a separate copy. Expanding items and searching always use the same copy that supplied the index.

On refresh, Layerglass checks the original database and log first and clones them again only if they changed. Replacing the main database triggers a new index. Within the same database, Layerglass rebuilds the index only if the row count or last update time for this session changes. The title refreshes with the copy.

Layerglass releases each copy with its connection. A later clone cleans up copies left by an unexpected exit, skipping any still in use by other windows.
