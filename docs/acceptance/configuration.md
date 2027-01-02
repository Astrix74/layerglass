# Acceptance: windows and configuration

Choose the scenarios that cover your change. Record the version, inputs, expected and actual results and supporting evidence. If a check fails, keep a case that reproduces the failure and rerun it after the fix. See [Coverage by kind](coverage.md) for each tool's rules.

[Windows and menus](#windows-and-menus) · [Projects and temporary previews](#projects-and-temporary-previews) · [Configuration and original text](#configuration-and-original-text) · [Search and text input](#search-and-text-input) · [Refresh and privacy](#refresh-and-privacy) · [Performance](#performance) · [Delivery checks](#delivery-checks)

The Tests column points to the relevant tests. Where it says "check separately", the automated tests in that row don't establish whether that part passes. Unless otherwise specified, window behavior refers to the Mac app.

In Rust test names, `app/` refers to [layerglass-app/tests/](../../crates/layerglass-app/tests/). Look for the other core tests in [layerglass-core/tests/](../../crates/layerglass-core/tests/).

## Windows and menus

| Action | Expected result | Tests |
| --- | --- | --- |
| Compile the window shell and layout on their own. | They compile without the configuration module or bridge code. | `pnpm check:workspace`, [`SecondModuleTests`](../../apps/macos/LayerglassTests/SecondModuleTests.swift) |
| Open and disable modules, then hide and restore the window. | Pages start on demand. Only previously open pages return. Disabling **Configuration** leaves just an empty viewport in the standalone host. | [`WindowStateTests`](../../apps/macos/LayerglassTests/WindowStateTests.swift), [`WindowModuleTests`](../../apps/macos/LayerglassTests/WindowModuleTests.swift) |
| Launch the app without opening **Improve**. | Enabled schedules resume in the background. | [`ScheduledReviewTests`](../../apps/macos/LayerglassTests/ScheduledReviewTests.swift). Check separately with an actual launch. |
| Go forward and back in the standalone host. | The detail view can reappear after the host removes it. | [`PanelHostingTests`](../../apps/macos/LayerglassTests/PanelHostingTests.swift), [`WorkspaceFoundationTests`](../../apps/macos/LayerglassTests/WorkspaceFoundationTests.swift) |
| Choose another tool before the first scan finishes. | Your new selection stands even if saved preferences or scan progress arrive late. | [`NavigationTests`](../../apps/macos/LayerglassTests/NavigationTests.swift) |
| Shrink the window from its default width to its minimum, then widen it. | The tool stays next to the project. System menus keep their order. The entire **Settings** button stays visible and clickable. | [`WorkspaceWindowTests`](../../apps/macos/LayerglassUITests/WorkspaceWindowTests.swift), [`LookTests`](../../apps/macos/LayerglassUITests/LookTests.swift). Check both languages separately. |
| Collapse a group in **Configuration**, then hide and show the sidebar. | The main area, history and collapsed groups stay as they were. Switching tools expands the group containing the destination. | [`LaunchTests`](../../apps/macos/LayerglassUITests/LaunchTests.swift), [`WorkspaceWindowTests`](../../apps/macos/LayerglassUITests/WorkspaceWindowTests.swift) |
| Switch back and forth between the MCP pages for Claude Code and Codex. | The sidebar selection and server list change together. The old rows disappear. | [`LaunchTests`](../../apps/macos/LayerglassUITests/LaunchTests.swift), [`NavigationTests`](../../apps/macos/LayerglassTests/NavigationTests.swift) |
| Close the window, restore it from the menu bar and reopen the details containing a secret. | You return to the same page with the detail pane initially closed. The secret is masked again. | [`StatusMenuTests`](../../apps/macos/LayerglassUITests/StatusMenuTests.swift), [`PanelTests`](../../apps/macos/LayerglassUITests/PanelTests.swift) |
| Minimize the window and click **Search**. Then hide the window and use the menu or ⌘O to inspect a project. | You can type in the search field immediately. Canceling the folder dialog keeps your place. | [`StatusMenuTests`](../../apps/macos/LayerglassUITests/StatusMenuTests.swift). Check the system dialog separately. |
| Change languages, turn off the menu bar icon and restart. Restore the icon in **Settings** and quit. | The menu follows the language setting. The app remembers the icon setting and removes the icon on quit. | [`StatusMenuTests`](../../apps/macos/LayerglassUITests/StatusMenuTests.swift) |

## Projects and temporary previews

| Action | Expected result | Tests |
| --- | --- | --- |
| Try four cases. Leave only the installation, leave only the configuration, restrict access or remove all evidence of the tool. | Layerglass lists tools based on the available evidence without running them. You can still add a folder or preview a project when it finds no tools. | [`scan/installations.rs`](../../crates/layerglass-core/tests/scan/installations.rs), [`LaunchTests`](../../apps/macos/LayerglassUITests/LaunchTests.swift) |
| Leave only OpenCode, then switch back to Codex once it's available. | The configuration Layerglass found appears immediately. No sources or text from the previous tool remain after the switch. | [`DeclarationTests`](../../apps/macos/LayerglassUITests/DeclarationTests.swift), [`ConfigurationPickerTests`](../../apps/macos/LayerglassUITests/ConfigurationPickerTests.swift) |
| Add and remove configuration folders on this Mac, then hide and reopen the window. | Layerglass checks the disk before restoring available tools and updates the list. It doesn't send repeat notifications if the workspace hasn't changed. | [`app/watch.rs`](../../crates/layerglass-app/tests/watch.rs), [`PanelHostingTests`](../../apps/macos/LayerglassTests/PanelHostingTests.swift) |
| With Claude Code selected under **This Mac**, open a project that has only Codex. | The selected tool, page and sources all belong to Codex. A project with no available tools shows none of the tools from **This Mac**. | [`NavigationTests`](../../apps/macos/LayerglassTests/NavigationTests.swift), [`ProjectStateTests`](../../apps/macos/LayerglassTests/ProjectStateTests.swift) |
| On Windows, make the selected project unavailable. | The project selection clears. The menu for the local machine still lists every tool. | [`projection.rs`](../../apps/windows/tests/projection.rs). Check separately in a real Win32 window. |
| Switch between projects with the same name, change configuration folders or switch to an invalid folder. | Layerglass waits for the new index. It doesn't report anything missing prematurely or show old details, credentials or queries. | [`SnapshotDataTests`](../../apps/macos/LayerglassTests/SnapshotDataTests.swift), [`NavigationTests`](../../apps/macos/LayerglassTests/NavigationTests.swift) |
| Open the same folder using paths with trailing slashes or dot segments. | The project appears once. Its sessions exclude those from neighboring folders. | [`rules/rules_projects.rs`](../../crates/layerglass-core/tests/rules/rules_projects.rs), [`app/scan_and_files/preview.rs`](../../crates/layerglass-app/tests/scan_and_files/preview.rs) |
| Preview a project with no record, one the tool doesn't trust or one it has refused. | Layerglass finds the OpenCode configuration in a parent folder and the Kimi Code configuration at the repository root. It doesn't grant access on the tool's behalf. | [`app/scan_and_files/preview.rs`](../../crates/layerglass-app/tests/scan_and_files/preview.rs), [`SetupsTests`](../../apps/macos/LayerglassUITests/SetupsTests.swift) |
| Switch to **This Mac** and back, cancel the selection or choose an invalid folder. | **This Mac** hides project files. You can return to the original project if it's still valid. Each window keeps at most one preview. | [`app/scan_and_files/preview.rs`](../../crates/layerglass-app/tests/scan_and_files/preview.rs), [`WorkspaceWindowTests`](../../apps/macos/LayerglassUITests/WorkspaceWindowTests.swift) |
| Move the original folder and select an invalid one before the notification arrives. | The original access has expired and can't be restored. | [`app/scan_and_files/preview.rs`](../../crates/layerglass-app/tests/scan_and_files/preview.rs), [`projection.rs`](../../apps/windows/tests/projection.rs) |
| Grant access to the same path again, then try the old button, history and scan. | The old button can't revoke the new grant. The old page can't use it. | [`app/scan_and_files/preview.rs`](../../crates/layerglass-app/tests/scan_and_files/preview.rs), [`NavigationTests`](../../apps/macos/LayerglassTests/NavigationTests.swift) |
| End the preview, replace or move the folder, or restart. | The old snapshot can't read files or show credentials. The tool keeps its own records. Details in other scopes neither close nor reopen. | [`app/scan_and_files/preview.rs`](../../crates/layerglass-app/tests/scan_and_files/preview.rs), [`NavigationTests`](../../apps/macos/LayerglassTests/NavigationTests.swift). Check restart separately. |

## Configuration and original text

| Action | Expected result | Tests |
| --- | --- | --- |
| Inspect Claude Code instructions and excluded aliases. | You can trace the version, ancestor folders, explicit imports, nesting depth and conditions. Aliases don't affect valid imports. | [`claude/claude_md.rs`](../../crates/layerglass-core/tests/claude/claude_md.rs), [`ProjectPageTests`](../../apps/macos/LayerglassUITests/ProjectPageTests.swift). Compare separately with `InstructionsLoaded`. |
| In the same trusted project, try external imports with no approval record, explicit denial and explicit approval. | Layerglass distinguishes personal imports, ordinary rules in ancestor folders and conditional rules that link outside the folder. The import chain and order agree with each file's status. | [`claude/claude_memory_settings.rs`](../../crates/layerglass-core/tests/claude/claude_memory_settings.rs), `pnpm check:swift --claude` |
| Change project trust in Codex, add files in ancestor folders and override files, then exceed the byte limit. | Values reflect trust, load order and the limit. You can open trusted projects even if they have no sessions. | [`codex/codex_project_trust.rs`](../../crates/layerglass-core/tests/codex/codex_project_trust.rs), [`codex/codex_layers.rs`](../../crates/layerglass-core/tests/codex/codex_layers.rs). Compare separately with `config/read`. |
| Change the version of a Codex plugin. | A valid `local` takes precedence. Otherwise Layerglass compares versions using Codex's rules. If mixed tags give no single highest version, Layerglass says it can't confirm the version. | [`codex/codex_plugins.rs`](../../crates/layerglass-core/tests/codex/codex_plugins.rs), [`codex/codex_required_plugins.rs`](../../crates/layerglass-core/tests/codex/codex_required_plugins.rs) |
| After switching versions, check skills, MCP, hooks, sources, issues and search. | Every page uses the same version. | [`codex/codex_plugins.rs`](../../crates/layerglass-core/tests/codex/codex_plugins.rs). Check consistency across pages separately. |
| Compare skills you can invoke manually with Claude-only skills and those blocked by policy, disabled, invalid or overridden. | Layerglass suggests commands only for skills you can invoke manually. Other items retain their sources and original fields. | [`claude/skills.rs`](../../crates/layerglass-core/tests/claude/skills.rs), [`PanelTests`](../../apps/macos/LayerglassUITests/PanelTests.swift) |
| Inspect MCP and language servers. Change which are enabled, overridden or approved. | Layerglass explains unknown programs, incorrect file extensions and partial conflicts separately. It offers no way to probe a server, run a program or send packets. | [`claude/mcp.rs`](../../crates/layerglass-core/tests/claude/mcp.rs), [`claude/plugins.rs`](../../crates/layerglass-core/tests/claude/plugins.rs). Check permissions separately. |
| Create two links to the same file and one copy. | Each link keeps its own entry. The copy stays separate. After you revoke access, the original ID no longer opens the file. | [`scan/tools_side_by_side.rs`](../../crates/layerglass-core/tests/scan/tools_side_by_side.rs), [`app/tools_side_by_side.rs`](../../crates/layerglass-app/tests/tools_side_by_side.rs) |
| Compare three cases. Both tools load the file, only one loads it or there's too little evidence to tell whether the second tool loads it. | Only the first case shows that the file takes effect in both tools. A plain link, an overridden source or a missing project record alone can't establish that both tools load it. | [`rules/rules_shared.rs`](../../crates/layerglass-core/tests/rules/rules_shared.rs), [`rules/rules_shared_loading.rs`](../../crates/layerglass-core/tests/rules/rules_shared_loading.rs) |
| Break the file structure, permissions or enable switch. Add oversized or partly readable files, then fix the problems. | Each issue has an explanation. You can inspect unknown fields. Kinds that depend on the switch, such as **Code intelligence**, don't show a definitive count of zero. Issues disappear after the fix. | [`rules/diagnostics.rs`](../../crates/layerglass-core/tests/rules/diagnostics.rs), [`EmptyHintTests`](../../apps/macos/LayerglassTests/EmptyHintTests.swift), [`RefreshTests`](../../apps/macos/LayerglassUITests/RefreshTests.swift) |
| Open **Overview** with an older Codex account record and a Claude Code account with an unknown organization type. | **Provider** and **Account** appear separately. Only confirmed email addresses, plans and sources appear. If the organization type is unknown, a nonempty `accountUuid` or valid `emailAddress` still shows the account without a plan. An unknown `organizationType` alone can't establish that an account exists. | [`OverviewAccountTests`](../../apps/macos/LayerglassUITests/OverviewAccountTests.swift), [`codex/codex.rs`](../../crates/layerglass-core/tests/codex/codex.rs), [`claude/settings.rs`](../../crates/layerglass-core/tests/claude/settings.rs) |
| Switch to system storage, an unreadable record or an unrecognized format. | Layerglass explains why it can't read the account without assuming you signed out. Email addresses stay out of search, logs and review material. | [`OverviewAccountTests`](../../apps/macos/LayerglassUITests/OverviewAccountTests.swift). Check output separately. |
| Add a nested directory field to the first line of a Codex record. | Layerglass recognizes only the direct `payload.cwd` field of a top-level `session_meta` record. | [`unit/tools/codex/sessions.rs`](../../crates/layerglass-core/tests/unit/tools/codex/sessions.rs) |
| Corrupt Claude settings used in the merge or deny access to a sensitive target. | The provider under **This Mac** doesn't fall back to personal settings. The project page doesn't reuse the provider from **This Mac**. | [`claude/settings.rs`](../../crates/layerglass-core/tests/claude/settings.rs), [`projection.rs`](../../apps/windows/tests/projection.rs). Check **Overview** separately. |

## Navigation and accessibility

| Action | Expected result | Tests |
| --- | --- | --- |
| Switch tools in both directions under **This Mac** and within a project. | The project and corresponding kind stay selected. If only one tool has that kind, the other opens **Overview**. | [`NavigationTests`](../../apps/macos/LayerglassTests/NavigationTests.swift), [`ProjectPageTests`](../../apps/macos/LayerglassUITests/ProjectPageTests.swift) |
| From the first page, go forward and back one step at a time. Then change the selection, move the project away or exceed the history limit. | The tool, sidebar, kind and details agree. Invalid history entries can't be restored. | [`NavigationTests`](../../apps/macos/LayerglassTests/NavigationTests.swift), [`ToolPageTests`](../../apps/macos/LayerglassUITests/ToolPageTests.swift) |
| Change pages or scopes, trigger a refresh from outside the app or jump to a search result. | The main column reuses its scroll view. Changing pages returns you to the top. A refresh within the same scope keeps your place. A stale jump request doesn't affect the new page. | [`KindListScrollTests`](../../apps/macos/LayerglassTests/KindListScrollTests.swift), [`PanelHostingTests`](../../apps/macos/LayerglassTests/PanelHostingTests.swift) |
| Select some original text, then edit another file. | Layerglass keeps the selection and releases the old snapshot without rereading the entire unchanged file. | [`FileDetailViewTests`](../../apps/macos/LayerglassTests/FileDetailViewTests.swift), [`SnapshotDataTests`](../../apps/macos/LayerglassTests/SnapshotDataTests.swift) |
| Follow 500 links in succession, then go back one step at a time. | Layerglass keeps the starting point and the last 99 entries. It keeps reading state only for entries you can still reach. | `longLinkChainsKeepTheRootAndReleaseUnreachableReadingState` in [`PanelStateTests`](../../apps/macos/LayerglassTests/PanelStateTests.swift) |
| Open and resize the detail pane, expand **Verify in the original tool** and close the pane. | List items stop responding to clicks and VoiceOver at the divider. The title doesn't move to the top of the pane too early. You can still close the pane after expanding the section. | [`PanelHostingTests`](../../apps/macos/LayerglassTests/PanelHostingTests.swift), [`PanelFillTests`](../../apps/macos/LayerglassUITests/PanelFillTests.swift), [`WorkspaceTests`](../../apps/macos/LayerglassUITests/WorkspaceTests.swift). Check both languages separately. |
| Close and reopen the detail pane. Repeat with **Reduce Motion** on. | Closing the pane removes its content, interactions and accessibility elements. Reopening it reuses the container and shows the new content. With **Reduce Motion** on, the layout takes effect immediately. | [`PanelHostingTests`](../../apps/macos/LayerglassTests/PanelHostingTests.swift), [`AccessibilityTests`](../../apps/macos/LayerglassUITests/AccessibilityTests.swift) |
| In one window, select an item, check **Sharing**, search, jump to a result, go back and restore your place. | You can complete the sequence in a narrow window, in both languages and in light and dark appearances. **Overview**, details and search have the expected contrast, click targets and control roles. | [`WorkspaceTests`](../../apps/macos/LayerglassUITests/WorkspaceTests.swift), [`LookTests`](../../apps/macos/LayerglassUITests/LookTests.swift), [`AccessibilityTests`](../../apps/macos/LayerglassUITests/AccessibilityTests.swift). Check keyboard navigation and VoiceOver separately. |

## Search and text input

| Action | Expected result | Tests |
| --- | --- | --- |
| Search for a tool, a standalone file and a line of text, then go back. | Names appear first. Selecting a tool opens **Overview**. Selecting a file or line opens the source for the matching version. | [`NavigationTests`](../../apps/macos/LayerglassTests/NavigationTests.swift), [`ResourcePageTests`](../../apps/macos/LayerglassUITests/ResourcePageTests.swift), [`search/rules_search.rs`](../../crates/layerglass-core/tests/search/rules_search.rs) |
| Switch scopes or let the original access expire. | Previous matches disappear. Layerglass searches file contents only after masking credentials. | [`SnapshotDataTests`](../../apps/macos/LayerglassTests/SnapshotDataTests.swift), [`SearchTests`](../../apps/macos/LayerglassUITests/SearchTests.swift), [`app/scan_and_files/preview.rs`](../../crates/layerglass-app/tests/scan_and_files/preview.rs), [`search/search_text.rs`](../../crates/layerglass-core/tests/search/search_text.rs) |
| Compose Chinese text after a multibyte character. Deliver candidate selection and deletion events after closing search. | The selection and committed text are correct. Late events don't change new input. | [`SearchEditorTests`](../../apps/macos/LayerglassTests/SearchEditorTests.swift). Check the position of the candidate window separately. |
| Type a query and immediately press Esc and ⌘K. Press ⌘Z before typing the same query again. | Only the current text and results appear. The detail pane keeps its position. Undo can't bring back the old input. | [`SearchTests`](../../apps/macos/LayerglassUITests/SearchTests.swift) |
| At minimum window height, start on the first result and press ↑ and ↓ across groups, then press Return. | The selection wraps to the last result and back to the first. Return opens the result selected in VoiceOver. The selected row, input field and shortcut hints don't overlap. | [`SearchTests`](../../apps/macos/LayerglassUITests/SearchTests.swift), [`AccessibilityTests`](../../apps/macos/LayerglassUITests/AccessibilityTests.swift). Check VoiceOver separately. |
| Use the editor in multiple windows and close search. | Layerglass returns focus and restores the system text checking options before removing the overlay. Other windows are unaffected. | [`WindowRefreshTests`](../../apps/macos/LayerglassTests/WindowRefreshTests.swift), [`SearchTests`](../../apps/macos/LayerglassUITests/SearchTests.swift). Check multiple windows separately. |

## Refresh and privacy

| Action | Expected result | Tests |
| --- | --- | --- |
| Edit instructions in place, then replace the file, add or remove imports, change volume boundaries or simulate lost events. | A partial refresh matches a full scan. Layerglass rescans if it can't confirm dependencies. Old search results don't point to new files. | [`scan/live_refresh.rs`](../../crates/layerglass-core/tests/scan/live_refresh.rs), [`app/watch.rs`](../../crates/layerglass-app/tests/watch.rs) |
| Once the watch is stable, redirect an intermediate link and then edit the new target. | The correct text appears after each change. Moving the registered folder away and back lets Layerglass find the entry with the same name at the actual target. | [`app/watch.rs`](../../crates/layerglass-app/tests/watch.rs), [`RefreshTests`](../../apps/macos/LayerglassUITests/RefreshTests.swift) |
| Add another tool's configuration, return to the window and write to a nearby session log. | Layerglass finds the new tool when you return. It doesn't watch logs or ancestors of the home folder. Once the window retrieves the latest report, notifications stop until the report changes. | [`app/watch.rs`](../../crates/layerglass-app/tests/watch.rs), [`scan/live_refresh.rs`](../../crates/layerglass-core/tests/scan/live_refresh.rs). Check switching back to a real window separately. |
| Browse, search, expand resources and reveal a fictional secret. | Original files stay unchanged. Layerglass masks credentials by default and reads only local volumes. It doesn't use the network, start programs or accept arbitrary paths. | [`sources/read_only.rs`](../../crates/layerglass-core/tests/sources/read_only.rs), [`unit/fs/paths.rs`](../../crates/layerglass-core/tests/unit/fs/paths.rs). Also check the static restrictions in [Read-only and offline](../security-model.md#read-only-and-offline). |
| Search for a fictional secret. Make the test pass once and fail once. | When nothing matches, neither the message nor the results echo the secret. It stays out of output, logs, exceptions, reports, summaries and test trees. | [`SearchTests`](../../apps/macos/LayerglassUITests/SearchTests.swift), `check-mac.test.mjs`. Check reports separately. |

Paste fictional credentials only in a temporary virtual machine with clipboard sharing off. Use the guest's paste command and clear its clipboard immediately afterward. Never capture the screen while credentials are deliberately visible. Don't keep automatic system attachments even on failure. Check standard output, standard error, reports and the decoded summaries and test trees. If any decoding fails, don't transfer the report bundle back.

## Performance

Follow [Performance](../testing.md#performance) to keep the build and fictional inputs fixed. A run can't pass if samples are missing, duplicated, out of order or too few, or if any duration is zero or negative.

The [timing script](../../scripts/profile-mac.mjs) uses the 95th percentile (P95) of each group of 30 runs. That's the 29th time when you sort them from fastest to slowest. To check a limit that applies to every run, inspect the raw records too.

If the app and the native reference window both exceed the P95 limit and the app is at most 50 ms slower, the script reports `SYSTEM`. It marks other overruns `OVER`. For client switches, keep the absolute times and the script's labels. See [Known limits](../roadmap.md#known-limits) for the gap accepted for the first release.

For animations, subtract the time to readable content from the time to the final frame on each run, then take the P95 of the differences. Anything over 250 ms always gets `OVER`, regardless of the native reference.

### Scanning and refreshing

| Action | Target | How to measure |
| --- | --- | --- |
| Scan about 2,000 configuration files. | A full scan takes ≤ 1 second. An edit appears on screen within 1.2 seconds. | Create and measure a separate sample of this size. |
| Open a second window that reads files the same way. | The second window reuses the first scan. | [`app/windows.rs`](../../crates/layerglass-app/tests/windows.rs) |
| Annotate 10,000 fields. | ≤ 50 ms. | [`scan/file_view_performance.rs`](../../crates/layerglass-core/tests/scan/file_view_performance.rs) |
| Query the merged project configuration, diagnostics and relationships. | ≤ 10 ms. | [`scan/file_view_performance.rs`](../../crates/layerglass-core/tests/scan/file_view_performance.rs) |
| Run a full rescan with 250 and 750 shared skills. | ≤ 1 second for 250 skills and ≤ 3 seconds for 750. | [`scan/file_view_performance.rs`](../../crates/layerglass-core/tests/scan/file_view_performance.rs) |
| Rewrite standalone instructions in place at both sizes. | Every write takes ≤ 500 ms to produce the new title in the window's report. | `release_edit_to_snapshot` in [`app/watch.rs`](../../crates/layerglass-app/tests/watch.rs) checks only P95. Check individual times and screen updates separately. |
| Refresh an ordinary file. | ≤ 500 ms. | Check ordinary files separately. The default timing script measures replacement of a settings file. |
| Replace settings atomically with 24, 250 and 750 Claude skills. | At each size, P95 from the write to the correct **Health** row appearing is ≤ 500 ms. Verify the actual skill count on every run. With corrupt settings, **Skills** shows **Check incomplete**. | `pnpm check:mac:profile --scale` |
| With 24 skills, wait 15 seconds without activity before each write. | The same target still applies. Record consecutive replacements, idle intervals and replacements interleaved with other actions separately. Use an explicit reread only for comparison. | `pnpm check:mac:profile --cadence`. Check interleaved actions separately. |

### Window response

Run `pnpm check:mac:profile` with the options below. Content is **readable** when the old content is gone and the new strokes reach 60% of their final intensity. The view has **settled** when the target area matches the final frame.

A change in sidebar color, a visible background, a completed core query or a typed character appearing on screen doesn't count as readable content. For matching rows, also check the title glyphs. Menu timings include dismissal. When switching tools or changing pages from the sidebar, measure the native reference window too.

| Action | Target | Option |
| --- | --- | --- |
| Switch tools or kinds, return to **Overview** from details, open details or display the first screen of an ordinary file's original text. | P95 time to readable content is ≤ 100 ms. P95 from readable to settled is ≤ 250 ms. | Default |
| Search, jump to a matching row, resize or expand content. | P95 times to readable and settled are each ≤ 100 ms. | Default |
| Repeat with **Reduce Motion** on. | Nothing animates. P95 times to readable and settled are each ≤ 100 ms. | `--reduced` |
| Scroll a list of 250 rows. | The typical wait is at most 17 ms longer than in the native list. The longest wait is no greater than 100 ms or the native list's longest wait, whichever is greater. | `--scroll` |
| Switch both ways between the OpenCode desktop app and standalone CLI. | P95 time for the version text to settle is ≤ 100 ms in each direction. Compare with the versions confirmed during warmup. Only during warmup, check that the desktop app can't see terminal-only files. | `--clients` |
| Search for `trial` in two windows. | P95 time for a matching row is ≤ 100 ms in each window. Check the tool and the glyphs for `trialblue` and `trialgreen` in their respective windows. | `--clients` |

### Cold launch

Run `pnpm check:mac:profile --cold` with a fresh isolated guest each time. The tool selector must be enabled within 1 second and **Overview** visible within 1.5 seconds. For each run, subtract the time to enable the selector from the time to display **Overview**. The P95 of the differences must be ≤ 100 ms.

1. Start timing before launching the process. When you launch the executable directly, the external timer requests foreground status for the app and the reference window separately as each window appears. Include the wait.
2. Record the time to readiness only when the system confirms the app is in the foreground and the tool selector is enabled. As soon as **Overview** appears, verify the window size, foreground status, health row and actual count of 24 skills.
3. If the app exceeds an absolute limit, alternate between the app and a standalone native window with the same structure. Measure each 30 times on the same system with the same resources. The reference window must also be in the foreground and the same size.
4. Keep the raw absolute times. You can list an environmental limit separately as pending verification only if the reference also exceeds the corresponding limit, the app's P95 at each of the two points is at most 200 ms slower than the reference and the internal stages meet their targets.

### Long-running tests

Use `pnpm check:mac:soak`, [`WorkspaceTests`](../../apps/macos/LayerglassUITests/WorkspaceTests.swift) and `mac-soak.mjs` to observe the same process for at least 60 minutes and 60 complete rounds of actions. Verify the app path and process ID in the guest. Sampling must start and end within one minute of the start and end of that XCTest run.

- Median idle CPU usage must be ≤ 1%. The physical memory footprint must grow by ≤ 2 MiB from warmup to the final idle period. Resident memory alone can't establish a pass.
- App objects and handles must show no sustained growth. There must be no confirmed leaks. On average, each round may add ≤ 220 system observation records and ≤ 2 toolbar glass records.
- Check the idle physical footprint, resident memory, live objects and leak roots separately. Investigate medians that rise across all four intervals, continuous growth in the last interval or a second half with at least three increases and no decreases.

Report overhead from automation processes and system frameworks separately. See [Interface appearance](../code-style.md#interface-appearance) for why system records grow and [Investigating window overhead](../testing.md#investigating-window-overhead) to reproduce it.

## Delivery checks

- [ ] Follow [Full regression with one build](../testing.md#full-regression-with-one-build). Record the platform, build inputs, toolchain, fingerprints of the app, test bundle and bridge library, both architectures, signature and test plan.
- [ ] Run `check-mac.test.mjs` and independently compare the build records. Stop if the toolchain, app, tests or verification scripts differ. Timing commands must never rebuild automatically.
- [ ] Use a standalone host for unit tests and Release for window tests. Counts must agree across the source inventory, passing test IDs and summary. There must be no new compiler warnings, no failures and no skipped tests in the delivery run.
- [ ] Clean up processes and copies even on failure. Use temporary folders for development. Check real configurations only with permission and without writing to them. Record engineering checks, personal configuration checks and user acceptance separately.
- [ ] List any checks you didn't run. Mark a check as unverified if access, permission, results or test cases are missing.
