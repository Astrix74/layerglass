# Configuration

**Configuration** shows what the files say alongside what the tool is likely to use. To find out why a rule has no effect, start in **Overview**, open the relevant kind and follow **Overridden by** or the source path back to the original text.

## Overview

First select a scope and tool as described in [Choosing a scope, tool and configuration](window.md#choosing-a-scope-tool-and-configuration). Open **Overview** under **This Mac** to check the client, version, configuration folder and how Layerglass found it. If you have several clients, switch between them in the toolbar.

The project overview shows the project path and current configuration folder. If the tool recorded trust status and last use, the page header shows them too. The page updates when you switch configuration folders.

| What to check | Where to look |
| --- | --- |
| Did Layerglass find the right installation? | Compare the client, configuration folder and evidence for the version. Without that evidence, you'll see **Unknown version**. |
| Which provider does the tool use? | Check the provider named in the configuration. Without enough evidence, you'll see **Provider unknown**. |
| Which account is signed in? | **Overview** under **This Mac** lists the account, plan and source separately when Layerglass can verify them locally. An account record doesn't prove the subscription is still active. |
| Which problems should I check first? | The three most important issues come first. If there are fewer than three, kinds with incomplete checks follow. |
| Which files do other tools use too? | Three shared files appear first. Open **Sharing** to see every entry. |

An empty list means only that there's nothing to show in the current scope. If Layerglass can't read all the files in full, it shows **Check incomplete**. The sidebar never shows zero for an uncertain count.

## Kinds and details

**Configuration** lists **Overview**, **Health**, **Sharing**, the tool's own kinds and **Source files**, in that order. Kinds with the same name can have different loading rules. Item descriptions come from the file, the catalog or an actual count.

| Kind | Check first | Expand to check |
| --- | --- | --- |
| **Instructions** and **Memory** | Load order and conditions | The importing file, line number and reason for exclusion or pending approval |
| **Settings** | Value and source | Check each layer's value and why it may have been left out. **Value in file** and **Effective value** appear separately only when the merged project value differs from the file. If the result is uncertain, you'll see **Candidate value**. |
| **Skills** | Description, how to invoke the skill and when it takes effect | Entry point, link target and resource folder |
| **MCP** | Name, transport and scope | Address, command, arguments and authentication fields with credentials masked |
| **Hooks** | Event, match conditions, handler type and whether the hook is enabled | Command and referenced files |
| **Plugins** | Status, version and restrictions | Manifest and components the plugin provides. Installation records appear in **Source files**. You'll see a notice here only if there's an error in a record. |
| **Code intelligence** | Languages and programs supported by Claude plugins | Arguments, configuration problems and how to verify the setup |
| Other kinds | Rules, subagents, keyboard shortcuts and other features the tool supports | Descriptions, sources and references |
| **Source files** | Files registered in the current scope, including entries the tool skips or Layerglass has limited access to | Original text, line numbers, reference targets and read limits. Resource folders load a page at a time as needed. |

### Look up a project instruction file

1. Check the load order of personal instructions, instructions from parent folders and project instructions in turn. Open an import to see the parent file and the line that imports it.
2. Compare the original text and the link target. One entry can successfully import `@AGENTS.md` while another alias excludes it. Ordinary Markdown links serve only for navigation.
3. Open [**Sharing**](#sharing) to compare another tool's entry and trust requirements. To see what a tool actually read in a particular session, check [Loaded rules](sessions.md#loaded-rules).

### Find out why a setting has no effect

The tool page lists keys from the file. Even if the catalog has no entry for a key, you can still see its value. When Layerglass finds only the definition and hasn't checked the loading rules yet, the list shows **Not checked** and the details show **Declared**.

The project page shows merged values based on load decisions. Values marked **Selected** count toward the merge. Settings the tool definitely skips appear under **Written, but doesn't count**. Those without enough evidence appear under **Unable to confirm**. Layerglass shows no final value for a key if it can't establish an official merge rule.

The effective value can differ from the original. For example, if an administrator sets `allowManagedHooksOnly` to an invalid value, the tool may use a stricter value. These settings belong to the coding tool. For Layerglass preferences, see [Settings and saving](window.md#settings-and-saving).

### Check servers and language services

Expand **Verify in the original tool** to compare the instructions with the original text. Collapsing it preserves your reading position. The same instructions appear next to the kind heading. They come from the catalog, which follows the official documentation.

- **MCP** connections and authorization need verification in the original tool. For example, use `/mcp` in Claude Code or Codex. An MCP server named "lsp" still belongs under **MCP**.
- **Code intelligence** explains availability, duplicates, conflicts and structural errors by file extension. After working on a file in the language in question, check the tool's diagnostics and the errors page in `/plugin`.

Layerglass doesn't start servers, initiate handshakes, simulate sessions or request credentials.

## Health

One broken file counts as one issue under the file's own kind. Kinds that depend on it keep the values Layerglass could read, show **Unable to confirm** and link back to that file. Normal overrides, disabled items and administrator restrictions don't count as issues.

Warning icons in the sidebar mark the affected kinds. Select an issue to see its impact and a suggested fix in the details pane. If a line number is available, Layerglass jumps straight to that line in the original text. For conflicts involving several files, it lists each location.

| Problem | What Layerglass shows |
| --- | --- |
| Syntax error in JSON, JSONC, JSON5, TOML or YAML | The line, column and cause. Layerglass hides the text if it can't parse JSON5 or the plist is invalid. |
| Unusual Markdown front matter | Layerglass checks it against the individual rules for OpenCode, ZCode, Kimi Code, OpenClaw and Antigravity CLI and still shows the body as usual. |
| Missing permission, oversized file or dependency on the runtime environment | The reason Layerglass can't confirm the result. |
| Broken reference to a local file | Whether the file is missing, the link is broken or the type is wrong. |
| Missing field or invalid value | A message based on the requirements for that hook, MCP server, subagent, plugin or setting. |
| Damaged file in use | A list of results Layerglass can no longer determine. |

After you fix a file in the original tool or your editor, the Mac app refreshes automatically. See [When to refresh](reading.md#when-to-refresh). In the Windows preview, click **Refresh**. Layerglass doesn't fix files or manage plugins for you.

## Sharing

To see whether editing `AGENTS.md` might affect both Claude Code and Codex, first check whether their paths lead to the same file. Then check each tool's conditions for loading it. The same file on disk gets one card. Copies with identical contents get separate cards.

| Label next to the heading | Meaning |
| --- | --- |
| **Expected to apply in multiple tools** | Layerglass expects at least two tools to use the file. |
| **Same file · not confirmed that each tool uses it** | Only one tool may use it, or evidence for another tool may be missing. |

Click an entry to return to the item in that tool and see the original text and any reason the tool skips it. If there's no corresponding item, Layerglass opens the source file. An empty list means only that this check found no shared files.

## Searching and returning to the original text

Press ⌘K to search the current tool by default. **This Mac** searches only the selected configuration folder. Projects also include inherited sources. Select **All scopes** to search across tools and visible projects. Clearing it restores the default scope. A missing tool or a project that's no longer valid never broadens the search automatically.

Names and setting keys come first, followed by matches in the text after Layerglass masks credentials. If names match, the copy in use comes first. Each result identifies the layer or file. A matching line belongs to the file version at the time of the search. If the file changes, Layerglass needs to locate the match again.

- Opening a different page normally takes you to the top. Refreshing the same scope preserves your reading position. Layerglass waits for the width and line layout to settle before jumping to a match. Side by side, the list and details scroll independently. When the text fills the view, the list keeps its position and selection. The details title moves to the column header only after it scrolls out of view.
- Search and project filters preserve names and paths as you type them. While you choose a Pinyin candidate, the input method handles navigation keys. Closing search ends text composition. Earlier requests and late text submissions can't change your next query. Return, VoiceOver and mouse clicks all follow the same result order.
- Back and forward navigation keeps the last 100 locations in the window. The details pane separately keeps the starting point and the last 99 links you followed. When you go back, Layerglass clears the expansion state for items you can no longer reach. When restoring a position, it gives priority to where you just scrolled.
- If the text hasn't changed, Layerglass can preserve the selection. When the report or file version changes, it retrieves the annotations again and masks credentials. You can copy an ordinary file in full as displayed. For paginated files, copy one page at a time.

You can resize the list and details independently. Headings and cards share the same width. Labels and values occupy separate columns and long values wrap. The original text appears in a read-only AppKit view where you can select and copy it. Layerglass masks revealed credentials again when you close the details, change scopes or replace the snapshot.

The Windows preview uses native drop-down menus for tools and projects. The text field filters only the current list. The source button opens the original text by ID with credentials masked.

## Files named in commands

The details pane lists local files a command refers to. You can open them directly. Whether `~` and variables expand depends on how each tool runs commands.

- On a project page, Layerglass resolves relative paths against the folder you opened. A tool page has no open folder, so it keeps only the original text.
- The program itself, devices and directories don't count as file references.
- Layerglass shows **doesn't exist** only for a path in the executable position or an explicit path with a file extension. Strings such as `/api/` don't count as missing files.
- For commands that generate credentials, such as `apiKeyHelper`, you choose when to open a referenced file.

## Limits of static checks

Layerglass predicts results from local files. Check the following in the original tool.

- Launch arguments, environment variables in the terminal and temporary choices made during a session.
- Policies the server currently supplies, account entitlements and whether the local cache is still valid.
- Whether MCP servers can connect, whether they're authorized and what happens when scripts run.
- Built-in skills, subagents and output styles without local files. When a setting selects one, Layerglass shows the selected name.

The end of each page in the [Tool reference](../README.md#tool-reference) describes the differences for that tool.
