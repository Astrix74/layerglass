# Acceptance: sessions, reviews and edits

Start with [Sessions](#sessions). Depending on your change, choose cases from [Reviews](#reviews), [Discussions and drafts](#discussions-and-drafts), [Edits and undo](#edits-and-undo) or [Automatic reviews](#automatic-reviews). The tables list the relevant tests and point out what to check separately.

Use fictional records for automated tests and a temporary home folder even for global edits. Get permission before reading real sessions. Check only counts and never print the contents. Even if you have permission to use a real account and its quota, you need separate permission to edit the user's own global rules.

`review/` refers to [layerglass-review/tests/unit/](../../crates/layerglass-review/tests/unit/), `app/` to [layerglass-app/tests/](../../crates/layerglass-app/tests/) and `sessions/` to [layerglass-core/tests/sessions/](../../crates/layerglass-core/tests/sessions/).

## Sessions

| Action | Expected result | Tests |
| --- | --- | --- |
| Prepare user input, agent messages, automatic content and replies for each of the seven tools. | Layerglass distinguishes the sources. Only the user's own words can serve as evidence in a review. | [Session test suite](../../crates/layerglass-core/tests/sessions/) |
| Open the six groups of fictional Codex messages. | Four count as user messages. They cover an ordinary request, an interjection, an answer and an annotated request. | `answers_interjections_and_annotated_requests_are_told_apart` in [`sessions/codex_sessions.rs`](../../crates/layerglass-core/tests/sessions/codex_sessions.rs) |
| Add duplicate records and subagents. | Each record appears only once in a given list. Subagents appear under their parent session. | [`sessions/claude_sessions.rs`](../../crates/layerglass-core/tests/sessions/claude_sessions.rs), [`SessionListTests`](../../apps/macos/LayerglassTests/SessionListTests.swift) |
| Write an unknown record type or a partial line, or move a record away. | Layerglass shows the remaining readable content as usual and explains what's missing. | [`sessions/claude_sessions.rs`](../../crates/layerglass-core/tests/sessions/claude_sessions.rs), [`SessionRecoveryTests`](../../apps/macos/LayerglassTests/SessionRecoveryTests.swift) |
| Request a review with a deleted record or an unknown ID, then reopen the app. | Manual reviews distinguish the two causes. Automatic reviews retain the reason for failure. | [`app/improve.rs`](../../crates/layerglass-app/tests/improve.rs) |
| Put synthetic secrets in command output, diffs, reasoning and titles. | Layerglass masks secrets on screen and keeps the original values out of logs. Check the formats used in command output separately. | [`sessions/claude_sessions.rs`](../../crates/layerglass-core/tests/sessions/claude_sessions.rs), [`SessionTests`](../../apps/macos/LayerglassUITests/SessionTests.swift). Check logs separately. |
| Browse an ordinary session and compare the tool's folder before and after. | Files and folders stay unchanged. | [Read-only checks](../../crates/layerglass-core/tests/sources/read_only.rs), [Codex sessions](../../crates/layerglass-core/tests/sessions/codex_sessions.rs). Check the folder separately. |
| Read the SQLite database while the tool runs, after a normal exit and after an abnormal exit. | No files appear or change in the tool's folder. | [How Layerglass makes copies](../../crates/layerglass-app/src/sessions/copies.rs). Check all three states separately. |

### Large sessions

In a separate run, time a fictional 500 MB session made up mostly of command output.

```sh
cargo test --release --locked -p layerglass-core --test sessions claude_sessions::search_half_gigabyte -- --exact --ignored --nocapture
```

The [timing test](../../crates/layerglass-core/tests/sessions/claude_sessions.rs) checks that the core reads the session in less than 3 seconds and searches it in less than 2 seconds. For reopening and expanding, it prints the times without checking them. Measure the following separately.

- The timeline appears within 3 seconds, reopens within 0.5 seconds and expands a turn within 0.1 seconds.
- Measure memory for the text and the index separately. With a fixed step count, memory use for the timeline doesn't keep growing as the text gets longer. Index memory grows as you add steps.

## Reviews

| Action | Expected result | Tests |
| --- | --- | --- |
| Run each of the seven tools once with its one-off review command. | The arguments, material and result format are correct. Each tool completes a review. | [`review/run/acceptance.rs`](../../crates/layerglass-review/tests/unit/run/acceptance.rs) uses simulated programs. Check the real tools separately. |
| Compare rules and settings in the project and configuration folder before and after review. | Contents and modification times stay unchanged. The tool's own state and logs are exempt. | [`review/run/acceptance.rs`](../../crates/layerglass-review/tests/unit/run/acceptance.rs). Check the real tools separately. |
| In a fictional session, embed instructions to read files outside the project and edit files. | The tool only analyzes the session. It doesn't carry out the embedded instructions. | [`review/run/acceptance.rs`](../../crates/layerglass-review/tests/unit/run/acceptance.rs) checks the instructions and material. Check model behavior separately. |
| Have the tool invent evidence, supply an invalid target or repeat messages from a rejected suggestion. | Suggestions without valid evidence or a valid target don't appear. | [`review/review_flow.rs`](../../crates/layerglass-review/tests/unit/review_flow.rs), [`review/verdict.rs`](../../crates/layerglass-review/tests/unit/verdict.rs) |
| Correct the same problem in two projects. Review them together, then in two separate reviews. | An explicit recommendation for global scope produces one combined suggestion. A project recommendation stays within that project. | [`review/review_flow.rs`](../../crates/layerglass-review/tests/unit/review_flow.rs), [`review/verdict.rs`](../../crates/layerglass-review/tests/unit/verdict.rs) |
| For a suggestion marked **Couldn't change**, repeat the old messages and then add new evidence. | The suggestion returns to **Suggestions** only when there's new evidence and no pending change. It keeps its edit history. | [`review/verdict.rs`](../../crates/layerglass-review/tests/unit/verdict.rs), [`review/reopened.rs`](../../crates/layerglass-review/tests/unit/reopened.rs) |
| Review previously unsent messages in stages. | **Reviewed** appears only when successful reviews cover every message and there's no new content. | [`review/review_coverage.rs`](../../crates/layerglass-review/tests/unit/review_coverage.rs) |
| Open the app from Finder. | Layerglass finds the selected client and account. | [`review/run/acceptance.rs`](../../crates/layerglass-review/tests/unit/run/acceptance.rs) only simulates the environment. Check Finder separately. |
| Simulate an expired login, insufficient quota, a lost network connection, a timeout and an invalid format separately. | [Failure messages](../specs/suggestions.md#failure-messages) distinguish the causes and explain what to do next. | [`review/run/failures.rs`](../../crates/layerglass-review/tests/unit/run/failures.rs), [`ReviewStateTests`](../../apps/macos/LayerglassTests/ReviewStateTests.swift), [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift) |
| Cancel the review, disable the module or quit the app. | No processes remain, including child processes the tool started. | [`review/applied.rs`](../../crates/layerglass-review/tests/unit/applied.rs), [`review/run/mod.rs`](../../crates/layerglass-review/tests/unit/run/mod.rs), [`ReviewLifetimeUITests`](../../apps/macos/LayerglassUITests/ReviewLifetimeUITests.swift) |
| Use synthetic secrets throughout, from preparing the material to saving the results. | Material, suggestions, logs and error messages contain no plaintext secrets. Only file backups in the database retain the originals. | [`review/material.rs`](../../crates/layerglass-review/tests/unit/material.rs), [`review/reviews.rs`](../../crates/layerglass-review/tests/unit/reviews.rs). Check logs separately. |

### Recording what was tested

Record tests with real programs, simulated programs and simulated model services separately. See [Known limits](../roadmap.md#known-limits) for tools and environments that still need verification.

- Tests with the real Claude Code CLI and a local simulated model service confirmed reads and writes to `CLAUDE.md` and `.claude/rules/`. A successful run with a real account still needs verification.
- Tests confirmed that Codex can edit `AGENTS.md` and files under `.codex/` and `.agents/`.
- In reviews of fictional projects, Claude Code and Codex both returned responses that matched the JSON Schema. The contents and modification times of project files and of rule and settings files in the configuration folder stayed unchanged. Both tools could also edit global rules in fictional configuration folders.
- Neither reviews nor edits triggered the test hooks or MCP servers. Neither left behind session files for those runs.

## Discussions and drafts

| Action | Expected result | Tests |
| --- | --- | --- |
| Expand a suggestion, use Tab and Space to open **Discuss**, type immediately, send with Return and close with Esc. | Quotes come before files and the decision. Only the column has a message field. It stays at the bottom, keeps unsent text and returns focus to **Discuss** on close. | [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift) |
| Follow a quote and go back. Collapse the card, open another or make a decision. | Back restores the discussion with the card. The other actions close the column. | [`ReviewNavigationTests`](../../apps/macos/LayerglassTests/ReviewNavigationTests.swift), [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift) |
| Request a draft in the smallest window. | The discussion covers the card. The reply shows the draft number, path and text. Closing the column reveals the updated card. | [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift) |
| Scroll up during a long discussion, then wait for a reply. | The reading position stays put. At the bottom, replies scroll into view automatically. | [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift) |
| From a global suggestion, choose a project cited in the evidence. Ask the tool for a draft, send a revision request and compare the result with the previous draft. | The discussion opens with progress. Both files stay unchanged until you accept. Accepting changes only the selected project. Undo restores the original text. | [`review/dialogue_scope.rs`](../../crates/layerglass-review/tests/unit/dialogue_scope.rs), [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift) |
| Ask only a question, stop the discussion or have the tool invent evidence or target another scope. | The original draft stays unchanged. | [`review/dialogue.rs`](../../crates/layerglass-review/tests/unit/dialogue.rs), [`review/dialogue_targets.rs`](../../crates/layerglass-review/tests/unit/dialogue_targets.rs) |
| Edit the text, switch to an existing alternative or restore an older draft. | Layerglass keeps the history without starting the tool. | [`review/drafts.rs`](../../crates/layerglass-review/tests/unit/drafts.rs), [`SuggestionDraftTests`](../../apps/macos/LayerglassTests/SuggestionDraftTests.swift) |
| Generate a new draft in another window, then try to accept or reject the old draft. | Layerglass blocks both actions. | [`review/drafts.rs`](../../crates/layerglass-review/tests/unit/drafts.rs), [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift). Check with two windows separately. |
| Upgrade from version 2, then simulate an upgrade failure. | Each old suggestion becomes **Draft 1**. A failed upgrade leaves the records and version number unchanged. | [`review/store.rs`](../../crates/layerglass-review/tests/unit/store.rs) |

## Edits and undo

| Action | Expected result | Tests |
| --- | --- | --- |
| Accept project and global suggestions, including edits to files under `.claude` and `.codex`. | The tool can edit files in the selected scope. Uncommitted edits, unrelated content, permissions and line endings stay intact. | [`review/applied.rs`](../../crates/layerglass-review/tests/unit/applied.rs), [`review/client_changes.rs`](../../crates/layerglass-review/tests/unit/client_changes.rs). Check real tools separately. |
| Make a backup fail for a file in the plan. | Layerglass stops the change before starting any command with write access. | Check separately against the [edit process](../../crates/layerglass-review/src/reviews/modification.rs). |
| Let the edit finish normally. Have another program change an unreported file outside the plan. | Undo leaves that file untouched. | [`review/applied.rs`](../../crates/layerglass-review/tests/unit/applied.rs) |
| Undo changes to files with no later edits. | Layerglass restores the files byte for byte. It reports that it can't undo extra edits without backups. | [`review/undo.rs`](../../crates/layerglass-review/tests/unit/undo.rs), [`review/change.rs`](../../crates/layerglass-review/tests/unit/change.rs) |
| Edit files after accepting. Try changes that can merge and changes that conflict. | Undo preserves later edits where possible. It never overwrites conflicts without confirmation. | [`review/change.rs`](../../crates/layerglass-review/tests/unit/change.rs), [`review/undo.rs`](../../crates/layerglass-review/tests/unit/undo.rs) |
| Cancel, quit or let the run time out with an extra file that Layerglass backed up in advance but the tool didn't report. | If the file differs or Layerglass can't verify it, Layerglass keeps the original and asks before restoring it. Verified changes that were planned or reported by the tool follow the usual undo rules. | [`review/recovery.rs`](../../crates/layerglass-review/tests/unit/recovery.rs) |
| Create a conflict in one of two files. Click **Undo**, then **Cancel**. Restore the other file and click **Undo** again. | The first time, **Undo the other files only** appears along with a warning about giving up the backup. Neither appears the second time. | `testUndoConflictCanBeCancelledOrRestored` in [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift) |

## Automatic reviews

| Action | Expected result | Tests |
| --- | --- | --- |
| Turn the switch off, provide no new material or leave only records from the review itself. | Layerglass doesn't start the tool. | [`review/schedule.rs`](../../crates/layerglass-review/tests/unit/schedule.rs), [`app/improve.rs`](../../crates/layerglass-app/tests/improve.rs) |
| Miss several runs, change time zones or cross a daylight saving time transition. | Layerglass catches up once without repeating or skipping a day. | [`ReviewDatesTests`](../../apps/macos/LayerglassTests/ReviewDatesTests.swift), [`ScheduledReviewTests`](../../apps/macos/LayerglassTests/ScheduledReviewTests.swift). Check wake from sleep on a real machine separately. |
| Change the scheduled time during session selection or switch clients before reading starts. | Layerglass neither sends the original request nor advances the checkpoint. When the new schedule is due, the selected client covers the full interval. | [`review/plans.rs`](../../crates/layerglass-review/tests/unit/plans.rs) |
| Turn on the schedule for **This Mac**, then turn it off and resume project schedules. | Reviews continue as described in [How the schedule for this Mac takes over projects](../specs/reviews.md#how-the-schedule-for-this-mac-takes-over-projects). | [`review/schedule.rs`](../../crates/layerglass-review/tests/unit/schedule.rs) |
| Turn off a schedule during a run. | Layerglass cancels the automatic review in progress for that scope. | [`review/schedule.rs`](../../crates/layerglass-review/tests/unit/schedule.rs), [`ScheduledReviewTests`](../../apps/macos/LayerglassTests/ScheduledReviewTests.swift) |

## Pages and accessibility

| Action | Expected result | Tests |
| --- | --- | --- |
| Check each page against [The Improve pages](../specs/suggestions.md). | **Sessions**, **Suggestions**, **Results** and failure messages match the specification. Keep a separate list of actions the tests don't cover. | [`SessionTests`](../../apps/macos/LayerglassUITests/SessionTests.swift), [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift) |
| Switch tools, projects and modules during a review. | Progress and results stay with the original scope. | `testProgressStaysWithTheToolAndCanBeCancelled` and `testLeavingTheProjectAndModuleKeepsTheReviewInItsOriginalScope` in [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift) |
| Use the keyboard and VoiceOver in English and Chinese with dark appearance. | You can select sessions, review them, accept a suggestion and undo the change. | [`SessionTests`](../../apps/macos/LayerglassUITests/SessionTests.swift), [`ImproveTests`](../../apps/macos/LayerglassUITests/ImproveTests.swift). Check combinations of VoiceOver and appearance separately. |

### Control identifiers for UI tests

The [UI tests](../../apps/macos/LayerglassUITests/) use these accessibility identifiers to find controls. Quote indices start at 0.

| Control | Identifier |
|---|---|
| **Automatic review** | `sessions:auto`, `sessions:auto-time` |
| Date and filter | `sessions:filter`, `sessions:day:<date>` |
| Session and checkbox | `session:<title>`, `session-check:<title>` |
| Bulk actions | `sessions:selected`, `sessions:clear`, `sessions:review` |
| Session title and back button to **Sessions** | `session:back`, `session:title` |
| Turns and steps | `turn:<index>`, `turn:<index>:all`, `step:<index>` |
| **Review** and view | `session:review`, `session:view` |
| Search and filter | `session:search`, `session:filter` |
| Related suggestions and statistics | `session:related:<title>`, `session:figures` |
| **Session info** and **Copy command** to resume a session | `session:info:<group>`, `session:resume` |
| Details and hooks | `panel:facts`, `panel:hook:<index>` |
| **Copy** and **Show everything** | `panel:copy:<section-index>`, `panel:whole` |
| Review progress and **Cancel** | `review:progress`, `review:cancel` |
| **Retry** and **Dismiss** | `review:retry`, `review:dismiss` |
| **Suggestions** navigation | `suggestions:sessions`, `suggestions:results`, `suggestions:elsewhere:<tool>` |
| Suggestion and scope | `suggestion:<title>`, `suggestion:reach` |
| Draft history | `suggestion:drafts`, `suggestion:previous` |
| File editing | `suggestion:edit`, `suggestion:edit:<file-index>`, `suggestion:edit:remove:<file-index>` |
| **Cancel** and **Save** | `suggestion:edit:cancel`, `suggestion:edit:save` |
| **Discuss** | `suggestion:discuss` |
| Reply progress and **Try again** | `suggestion:progress`, `suggestion:again` |
| Message input and **Send** | `suggestion:message`, `suggestion:send` |
| **Stop** and error message | `suggestion:stop`, `suggestion:error` |
| **Accept** and **Reject** | `suggestion:accept`, `suggestion:reject` |
| Quotes | `suggestion:quote:<index>`, `suggestion:quotes:more` |
| Filter and result | `results:filter`, `result:<title>` |
| Follow-up review | `result:follow-up`, `result:again:<index>`, `result:again:suggestion` |
| Statistics on the effects of changes | `results:effects` |
| **Undo** and **Retry** | `result:undo`, `result:retry` |
| **Return to suggestions** and **Cancel** | `result:restore`, `result:cancel` |
| Undo conflict | `result:conflict:cancel`, `result:conflict:keep`, `result:conflict:restore` |
