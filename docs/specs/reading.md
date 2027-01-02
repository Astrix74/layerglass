# How configuration is read

The core gathers local configuration and visible projects in a single scan. The window gets the list first. When you open a project, the window retrieves its details from the same snapshot. When you open a file, Layerglass checks access permissions and the file version again.

## From two skills with the same name to their files

Take the OpenCode 2.x example in [Trace a setting or skill](../guide.md#trace-a-setting-or-skill). The project inherits two personal skills named `commit-message`. The copy under `~/.config/opencode/skills` shows **Selected** and the one under `~/.agents/skills` shows **Overridden**.

1. The [core scan](../../crates/layerglass-core/src/scan/mod.rs) gathers evidence of installations and records of projects. On macOS, [Reading](../../crates/layerglass-app/src/reading.rs) calls `scan_with_project_databases`. On Windows, [temporary previews](../../apps/windows/src/scope.rs) use `scan_with_preview`.
2. The [tool registry](../../crates/layerglass-core/src/tools/mod.rs) determines which reader handles the configuration. [OpenCode](../../crates/layerglass-core/src/tools/opencode/mod.rs) registers files and applies its [rules for definitions](../../crates/layerglass-core/src/tools/opencode/definitions.rs) to resolve duplicate names. It does this separately for the personal page and each project, so a project override doesn't affect the personal page.
3. The [project rules](../../crates/layerglass-core/src/rules/projects.rs) determine which projects are currently visible. The window first gets the local configuration, file index and project list. The [sidebar](../../apps/macos/Layerglass/Config/Session/SidebarData.swift) records the report version and configuration selected at that point.
4. When you open a project, the window gets the details from the same snapshot without scanning the disk again. It looks up the files and items on both sides of the override in the [item relationships](../../crates/layerglass-core/src/tools/file_tool/relations.rs), then opens the source by ID through the [file API](../../crates/layerglass-app/src/files.rs).

The [list](../../apps/macos/Layerglass/Config/Kinds/DeclarationLabels.swift) and [details](../../apps/macos/Layerglass/Config/Kinds/Details/DeclarationDetail.swift) distinguish finding a definition from verifying precedence. If Layerglass can't read a source that might change the result, only affected items show **Unconfirmed**. For the meaning of each status, see [Find out why a setting has no effect](configuration.md#find-out-why-a-setting-has-no-effect).

## Where projects come from

The core combines existing projects that any of the seven tools has used or trusted. **Configuration** and **Improve** use the same project IDs. Each tool that supports projects checks its own configuration sources and relies only on its own records for trust and last use.

The core reads ordinary records directly from files. For SQLite, the app supplies temporary copies through `SessionCloner`. Each tool adapter queries projects through its `records` method. Without support for making copies, the core can still use ordinary records and directories you open temporarily.

For example, with the default OpenCode setup, Layerglass reads projects and the directories and timestamps of main sessions from the copy. See [Project list](../tools/opencode.md#project-list). The configuration scan needs only enough information to find projects. **Improve** reads session contents on demand. See [How sessions are read and counted](sessions.md).

## Which results survive a change of selection

| Action | What changes |
| --- | --- |
| Switch tools, configuration folders or known projects | Layerglass reuses the report and recalculates project pages, issues and sharing. It discards previous query results and hides any credentials you revealed. |
| Switch clients | Layerglass [rechecks the installation and configuration](../../crates/layerglass-app/src/scan.rs). Once that succeeds, the current window can no longer use the old snapshot. Other windows can keep using it. |
| Add or remove a configuration folder | Layerglass rescans. [Registration IDs](../../crates/layerglass-app/src/folders.rs) are independent of the configuration IDs a scan assigns, so you can remove an entry even after the folder disappears. Removing it revokes the corresponding access. |
| Replace a temporary project | Layerglass [checks the current dialog request, project row and folder identity together](../../crates/layerglass-app/src/project_preview.rs). If the check fails, it keeps the earlier grant if it's still valid. If the original folder is no longer valid either, Layerglass falls back to a normal scan. |

Once you end a preview, an earlier scan can't use a new grant even if you select the same path again. See [Previewing a project temporarily](window.md#previewing-a-project-temporarily).

## Checks when a file is opened

A [snapshot](../../crates/layerglass-app/src/snapshot.rs) keeps a scan, its report and access permissions together. File IDs have meaning within the snapshot that issued them. An ordinary refresh leaves the old snapshot's ID table intact, so pending queries can finish while access remains valid. Queries that cross snapshots must locate the item again in the new report.

| Task | Code | What to check again |
|---|---|---|
| Get content for **This Mac** or a project | [Scope queries](../../crates/layerglass-app/src/rules.rs) | Check the configuration, project ID and access grant for this scan. If the project disappears, the old page can't be restored. |
| Find a setting and its effective value | [Fields and values](../../crates/layerglass-core/src/tools/file_tool/content.rs) | Check the key path, list index or field position. The merged value and the original value in the file each keep their own source. Layerglass gives no final value for loading rules it doesn't implement. |
| Open a file or reveal credentials | [Core reader](../../crates/layerglass-core/src/scan/open.rs) and [app file API](../../crates/layerglass-app/src/files.rs) | At open time, check the access grant, mount, entry point, file identity and version. Revealing credentials also requires a match for the original file version and secret index. |
| Expand a resource folder | [Directory preview](../../crates/layerglass-core/src/reading/folder_tree.rs) and [entry queries](../../crates/layerglass-core/src/scan/directory.rs) | Register the root directory, then read the contents a page at a time. Check the directory version before and after reading each page. The path found during discovery doesn't replace access checks for each entry. |

A file ID locates the entry registered in the current scan. Saving identical text in place can change the timestamp. Layerglass can [reread the full text to verify the version](../../crates/layerglass-core/src/scan/preview.rs). Replacing a file at the same path requires a new scan even if the text is identical. Paginated reads also check [file identity, size and timestamp](../../crates/layerglass-core/src/sources/text/file.rs).

[Directory discovery](../../crates/layerglass-core/src/fs/walk.rs) checks entries one level at a time. Several projects in the same scan can reuse [disk query results](../../crates/layerglass-core/src/sources/observed.rs). Each project still needs its own access checks.

Ordinary text comes with annotations and line numbers. Layerglass delivers paginated files one page at a time. On a parse error, Layerglass keeps any location and cause it can verify and hides text it can't reliably mask. Search and caching use masked text. Plaintext revealed on request stays within the current details pane and snapshot.

## Taking values from the original text

Each tool specifies its configuration syntax. The extension alone doesn't determine it. `Jsonc`, `Json5` and strict JSON share a parser that preserves comments, quotation marks and line numbers. Layerglass converts plist files to JSON for display. Line numbers refer to the converted text.

1. The reader records positions level by level using key names and list indices. Each file in a split configuration starts at its own root. The reader records line numbers directly for syntax errors and Markdown front matter fields.
2. The tool identifies the purpose of each position. For example, a launch command can be a list or split between `command` and `args`. Server addresses, environment variables and request headers each have their own positions, as do hook events, conditions, types and actions.
3. The shared reader extracts line numbers, values and fields and lists the remaining content as ordinary fields. Setting values and MCP connection methods come from `Declaration.content`. If it's absent, the list can use `Declaration.value` to show a plugin version, rule trigger, manifest path or inferred workspace.

See [0003 One reading path for all seven tools](../adr/0003-one-reading-path.md) for how the tools share this reader. The [Security model](../security-model.md) explains what Layerglass can show when parsing fails.

## When to refresh

Each window's **Configuration** module has its own `Core`. Modules and windows with the same read settings share scans and file watchers. Each [window handle](../../crates/layerglass-app/src/window.rs) keeps its own access state. When you switch clients or open a temporary project, Layerglass starts separate scans and watchers as needed. A watcher stops when no module or window still needs it.

### Which changes are watched

The [watcher](../../crates/layerglass-app/src/watch.rs) filters system events by registered files, directories and names. It doesn't poll while idle or watch project databases. Creating a tool's default configuration directory usually doesn't trigger the watcher. Layerglass finds the new directory when it rescans as the window returns to the foreground or the system wakes. On macOS, [direct file notifications](../../crates/layerglass-core/src/scan/config_events.rs) also cover up to 32 registered local settings files.

The underlying handles stay on the [watcher thread](../../crates/layerglass-app/src/watch/vnode.rs). A pipe wakes the thread so the app can join it. See [kevent](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/kevent.2.html), [Rust pipes](https://doc.rust-lang.org/std/io/fn.pipe.html) and [joining a thread](https://doc.rust-lang.org/std/thread/struct.JoinHandle.html).

Layerglass reads again after it first sets up the watch. Once the window starts watching, `lookAgain` on return to the foreground, system wake and [system preference changes](../../apps/macos/Layerglass/Config/Session/SystemPreferenceWatcher.swift) all request a full check through the same queue. If the subscription fails, the window shows a warning. Returning to the foreground still triggers a read. See [Dispatch work items](https://developer.apple.com/documentation/dispatch/dispatchworkitemflags/detached) and [UserDefaults](https://developer.apple.com/documentation/foundation/userdefaults).

### When to rescan

- Layerglass reads after 24 ms without a file event. It groups continuous writes for up to 300 ms and leaves at least 150 ms between the start of one read and the next.
- A [partial reread](../../crates/layerglass-core/src/scan/refresh.rs) is possible when only the body of one standalone Claude instruction file changes in place. The file must keep its identity, have no references before or after the edit and retain the same dependencies.
- Layerglass rescans if several paths are involved, a file is replaced, events are lost or dependencies can't be verified.
- If the report hasn't changed, Layerglass doesn't notify the window. Before [publishing a snapshot](../../apps/macos/Layerglass/Config/Session/SnapshotPublication.swift), it prepares the index and current project in the background, then checks the request sequence number, scope and report version. An older task can't overwrite a newer page.

Turning off the module or suspending the window revokes access. Hiding, minimizing or closing the window also ends temporary previews. See [Menus and window state](window.md#menus-and-window-state).

## Which pages share results

| Page | How it uses the report |
|---|---|
| Projects and kinds | Each page combines inherited values, project configuration, enabled states and trust for the selected setup. Kinds with the same name can follow different rules. |
| [**Source files**](../../apps/macos/Layerglass/Config/AllFiles/FileTree.swift) | Groups entries by selected configuration, including ones the tool skips or Layerglass has limited access to. An entry in the file tree doesn't guarantee access to the original text. |
| [**Health**](../../crates/layerglass-core/src/rules/diagnostics.rs) | Marks affected kinds based on the file at fault. Normal overrides and disabled items don't count as errors. |
| [**Sharing**](../../crates/layerglass-core/src/rules/identities.rs) | Groups entries by actual file identity. Copies with identical bytes appear separately. `SharedSource.applicable` means Layerglass expects at least two tools to use the file. |
| [**Search**](../../crates/layerglass-app/src/search.rs) | A single query returns names and setting keys first, then searches accessible masked text and sorts the results. The query runs again after a refresh. Stale matches can't jump to lines in a new version. |

The [search cache](../../crates/layerglass-core/src/scan/search.rs) holds up to 2,048 entries per snapshot. The combined string capacity for masked text and normalized copies can't exceed 8 MiB. Files that don't fit in the cache are still searchable. For the controls, see [Searching and returning to the original text](configuration.md#searching-and-returning-to-the-original-text).

## Adding a tool or a description

Follow [Adding a tool](../adding-a-tool.md) to implement and verify reading rules. When changing kind names, field descriptions or source digests, see [Maintaining the catalog](../adding-a-tool.md#maintaining-the-catalog).
