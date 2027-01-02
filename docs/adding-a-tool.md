# Adding a tool

Each tool has its own module in the [core's tools directory](../crates/layerglass-core/src/tools/). The [registry](../crates/layerglass-core/src/tools/mod.rs) connects it to the shared code. First verify where the tool reads its configuration. Then implement the rules for reading files and running the tool. Finally, check the results with a fictional project.

[Find out how the tool reads its files](#1-find-out-how-the-tool-reads-its-files) · [Choose an interface and register the tool](#2-choose-an-interface-and-register-the-tool) · [Read configuration and projects](#3-read-configuration-and-projects) · [Add sessions and one-off commands](#4-add-sessions-and-one-off-commands) · [Verify the behavior](#5-verify-the-behavior) · [Maintaining the catalog](#maintaining-the-catalog)

## 1. Find out how the tool reads its files

For each rule, link to official documentation or source code at a pinned commit. If the source isn't public, say that the rule comes from official documentation. Label any inference as such. Never present it as confirmed.

- Where is the configuration directory and which environment variables can change it?
- Which files supply personal, project, parent directory and administrator settings? Which takes precedence when names match?
- For instructions, skills, subagents, commands, MCP servers, hooks and plugins, how many levels deep does the tool scan? Does it enter hidden directories or follow symbolic links?
- What can disable an item? Check for conditions such as a trust decision, a switch or a missing field.
- How can you tell from files on disk whether the tool is installed and which version it is?

If you can run the tool in isolation, run it once with a fictional home folder and compare the results with the documentation. Don't use real accounts or configurations.

## 2. Choose an interface and register the tool

Declare the module in `tools/mod.rs` and register it in `TOOLS`. See the [sample tool](../crates/layerglass-core/tests/unit/sample_adapter.rs) for a minimal implementation and [ADR 0001](adr/0001-tool-modules.md) for how the interfaces divide the work.

| How the tool loads configuration | Which interface to use |
| --- | --- |
| It registers sources by file and reads them much like [OpenCode](../crates/layerglass-core/src/tools/opencode/mod.rs). | Implement [`FileRules`](../crates/layerglass-core/src/tools/file_tool/mod.rs) and let `FileTool` handle the shared work. |
| It has its own loading process, like Claude Code or Codex. | Implement `ToolAdapter` directly. |

`info` supplies the name, stable ID, official documentation, installation paths and directory markers. Never reuse an ID or preference key after release.

In `info`, `places` lists the tool's kinds in sidebar order and gives the personal and project configuration paths for each one. Layerglass shows these paths as hints when a kind is empty. Don't register paths for kinds available only through plugins.

Override the relevant default methods if the tool has special requirements for environment variables, recognition criteria or file syntax.

## 3. Read configuration and projects

### Record where an item is written

`collect` registers sources in the order the tool reads them, then determines which items take effect. For keys and list items, use `At::Path` to record key names and list indexes as they appear in the original file. Use `At::File` for a whole file and `At::Line` for a single line. A plugin manifest represents the entire plugin. Use `At::Field` to mark the name or the field with an error.

If the documented key differs from the one in the file or the setting lives in a separate file, put the full documented key path in `Fact.documented`.

- Pass `TreeRules` when traversing directories. Specify the depth limit and how to handle hidden directories and links there.
- Keep the code that checks validity, evaluates switches and resolves name conflicts in the tool's own directory. See OpenCode's [definitions.rs](../crates/layerglass-core/src/tools/opencode/definitions.rs).

### Servers, hooks and plugins

The shared code uses the recorded locations to extract values and fields and masks secrets consistently. The default fields for MCP servers are `type`, `command`, `args`, `url`, `env` and `headers`. If the format differs, specify the field names and order in `server_keys`.

If the program and its arguments share one list, set `args` to `None`.

Register each hook action separately and point its location at the action itself. Use `command` to describe whether each kind of command runs through a shell, which variables stand for known directories and where relative paths start. The shared code registers only files it can locate. It never runs the command.

Set `SourceFile.plugin_root` when registering a plugin and the sources it provides. If you can identify the plugin's data directory, set `plugin_data`. Layerglass uses it only to substitute variables in commands. Layerglass lists the contents of skill, hook and plugin folders only when the user expands them.

### Projects and trust

If the tool records projects it has opened or trusted, implement `records` to return each directory, when it was last used and whether the tool trusts it. `collect` uses that trust decision to determine whether project configuration takes effect.

Layerglass gathers the directories recorded by all tools, then uses `project_files` and `project_marker` to check each directory for this tool's project configuration. Here `places` only adds filenames to watch.

If the directory declared by `project_directory` points to a personal setup, Layerglass checks only the tool-specific files listed in `project_files`. For example, if a project's `.claude` links to personal configuration, the directory alone can't establish that this is a project. Even if Layerglass finds no project entry, the setup that recorded the project keeps it in its list.

If the tool stores projects in SQLite, use [`ProjectDatabases::read`](../crates/layerglass-core/src/sessions/database.rs) in `records` to query the copy the app provides. Read only the fields needed to identify local directories, determine when they were used and exclude invalid records. Don't register a watch.

Merge each query's results only after that query succeeds. If no copy is available, keep using the file records.

If you can discover the database independently of a personal configuration directory, implement `has_project_database`. See [OpenCode](../crates/layerglass-core/src/tools/opencode/mod.rs).

### Check the reading boundary

- Tool modules must never refer to one another and lower-level directories must never refer to higher-level ones. [module_boundaries.rs](../crates/layerglass-core/tests/architecture/module_boundaries.rs) checks both rules.
- Never branch on a tool's name in shared code. Let each tool handle differences through its interface.
- Shared files and directories such as `AGENTS.md` and `.agents` don't establish that any particular tool is installed.
- An unreadable source affects only conclusions it could override.
- If Layerglass finds a declaration but doesn't implement the loading rules, show **Declared**. Don't mark the item as **Selected**.
- Omit content if you can't reliably mask its secrets.

## 4. Add sessions and one-off commands

Whichever interface you use, specify whether Layerglass can read the tool's sessions and whether it can run one-off commands with the tool.

`sessions` supplies the format of session records. Implement [`SessionFormat`](../crates/layerglass-core/src/sessions/mod.rs) to describe where to find the records and what each line represents. See [Claude Code](../crates/layerglass-core/src/tools/claude/sessions/format.rs). If Layerglass can't read sessions yet, return `None` and the interface will say so.

`agent` supplies the one-off command for reviews and edits. Implement [`AgentCommand`](../crates/layerglass-core/src/agents.rs) to specify which executable to locate in the installation, how to restrict reviews to read-only access, which tools to enable for edits and how to extract progress and the final response from the output. See [Codex](../crates/layerglass-core/src/tools/codex/agent.rs).

The core only describes the command. `layerglass-review` runs it. Return `None` if the tool has no one-off command.

## 5. Verify the behavior

1. Add a suite of configuration tests for the new tool under `crates/layerglass-core/tests/` and register its modules in the suite's `main.rs`. For every rule, cover the normal case, an unmet condition and an unreadable file. Put shared rules and fictional data in the suites and fixture directory described in [How core tests are grouped](testing.md#how-core-tests-are-grouped).
2. Add a fixed report to [tool_reports](../crates/layerglass-core/tests/tool_reports/).
3. [kind_places.rs](../crates/layerglass-core/tests/catalog/kind_places.rs) puts sample content at every location registered in `places`. It checks that the content appears under the right kind and that the documentation button opens the tool's own website. Add a minimal sample here for each new file format.
4. Use [kind_catalog.rs](../crates/layerglass-core/tests/catalog/kind_catalog.rs) to check that each kind has a name, a description and a link to the tool's documentation.
5. Check symbolic links, overrides by name, copies with identical content and temporary projects. Project results must leave **This Mac** unchanged.
6. In the [`sessions` suite](../crates/layerglass-core/tests/sessions/main.rs), use fictional records to test speakers, steps, usage and edits. If you need to verify the structure of real records, get explicit permission first. Check counts locally without printing the contents.
7. Test command arguments and output in [agents](../crates/layerglass-core/tests/agents/). When you can run the real program, start it with a fictional directory and a local simulated provider. Verify that reviews can't write files and edits can write rule files.

## 6. Check the interface and the docs

- [ ] Run the tests above and check [Fixed reports](testing.md#fixed-reports) and [Kinds and tests for the seven tools](acceptance/coverage.md). In the same project, compare the new tool with existing ones. Check sources, shared files and each tool's effective configuration. Finding a definition alone doesn't mean multiple tools use it.
- [ ] Document rules, evidence and known gaps in [docs/tools/](tools/). Add the version you checked and the channel to query for new releases to the [version records](tools/versions.json).
- [ ] Follow [Maintaining the catalog](#maintaining-the-catalog) below to supply English and Simplified Chinese descriptions. In the tool's `texts.rs`, use `include_str!` and `LazyLock` to embed each table and parse it on demand. Pair each settings table with its `ConfigDomain` in display order. Register the English documentation directory and how to fetch pages in [kinds.mjs](../scripts/catalog/kinds.mjs), then run `pnpm catalog:check`.
- [ ] Register the color, abbreviation and desktop app bundle ID in `ToolLook.all` in [ToolBadge.swift](../apps/macos/Layerglass/Core/ToolBadge.swift). If you add a kind, check both directions of the mapping in [Page.swift](../apps/macos/Layerglass/Config/Session/Page.swift). Then check configuration items, effective values and error recovery in both English and Simplified Chinese.
- [ ] Update the tool lists in the [README](../README.md), [Chinese README](../README.zh-CN.md) and [incorrect rule form](../.github/ISSUE_TEMPLATE/rule.yml).

## Maintaining the catalog

`crates/layerglass-core/catalog/` holds English and Simplified Chinese descriptions of kinds, keys and fields. The compiler embeds them in the program. We write our own descriptions based on official documentation. Keep the original wording out of the repository. The `source` field holds a digest of the official description. When there's no written description, we use the type for OpenCode and the declarations in the source code for some OpenClaw and ZCode fields.

In the JSON, write one sentence in English and one in Simplified Chinese explaining what each key or field controls. Omit the final period. Include conditions and defaults when they affect how to interpret the setting. `pnpm catalog:check` checks the catalog against official sources. `pnpm catalog:update` updates entries and digests, preserves handwritten descriptions and lists entries that need descriptions or review.

### Tables and fields

Each tool's directory has the same base name as its document in `docs/tools/`.

| Table | Contents |
| --- | --- |
| `kinds.json` | Lists kinds in sidebar order. The optional `verify` explains how to check a kind in the original tool. Use the same format and source text check as for a single description in `facts`. |
| `settings.json` | General settings |
| `requirements.json` | Administrator requirements |
| `terminal.json` | Terminal settings |
| `fields.json` | Lists fields under the lower camel case names of `FieldOwner` variants. Skills and commands can have separate lists within a kind. |

Each settings table lists groups in display order in `topics`. Group IDs must be unique within a tool. Set each key's `topic` to its group or to `null` if it has none.

In `keys`, spell key names as documented. Dots mark nesting, `<name>` matches a user-defined name and `[]` marks an array. When a reference page and anchor exist, fill in `docs` and `anchor` so readers can go straight to the key's description.

The tool's `texts.rs` embeds the tables. `ToolInfo.texts` registers file types and display order. Layerglass parses each table on first lookup.

If a tool uses different formats for different settings files, give each format its own table. Layerglass uses `opencode/settings.json` for OpenCode's `opencode.json(c)`, `opencode/terminal.json` for its global `cli.json` and `openclaw/agent.json` for OpenClaw's built-in agent settings.

We maintain the groups and assign each key to a group for OpenCode, Kimi Code, OpenClaw, Antigravity CLI and ZCode.

Updates append new keys to the table. Add their groups and descriptions by hand. If an old key still works, describe its effect and what to use instead. If the tool now ignores it, say it no longer takes effect.

In `fields.json`, `hookEvent` lists events and when they fire in the order the official documentation uses. For Claude Code, use the lifecycle table. For Codex, use each event's section. List two events separately even if they share a section.

### Checking sources

The check script selects source code using `verifiedVersion` in `docs/tools/versions.json`. If you can infer the purpose of a key or field only from its use, register it in the tool's script under the source file that supports the inference.

The check reports how many entries need manual review. Updates preserve the digests for these entries. Once the official sources supply descriptions, the script gives those descriptions precedence.

The same command also checks the type and allowed values of every Codex key. `scripts/catalog/codex-shapes.mjs` generates `tools/codex/config/values/shapes.rs` from the official schema and source code. Don't edit the generated file by hand. If a new version adds a field with a custom parser, the script stops until you read and register that function.

### Checking offline

To check offline, set `CATALOG_DIR` to the absolute path to the reference directory, then run `node scripts/catalog.mjs --from "$CATALOG_DIR"`.

Put each tool's reference material in the subdirectories below. Preserve repository-relative paths for source code and accompanying documentation. The script reads everything as text and stops the update if it can't find a file or read a table.

| Directory | Reference material |
|---|---|
| `claude-code/`, `codex/` | Save the English documentation and pages cited by kind descriptions as Markdown, following the URL paths. Under `codex/`, also include `core/config.schema.json` and the source files listed by the generator from `codex-rs` at tag `rust-v<version>`. |
| `opencode/` | Use the official settings and terminal schemas, the source for experimental flags and the skill and agent documentation. Name the files `config.json`, `cli.json`, `flag.ts`, `skills.md` and `agents.md`. |
| `kimi/` | Use `docs/en/` and `packages/agent-core-v2/src/` at tag `@moonshot-ai/kimi-code@<version>`. Administrator constraints come from `managed-policy.md`. Terminal settings come from `config-files.md` and the changelog. |
| `openclaw/` | Use `src/` and `docs/` at tag `v<version>`. For settings, start with `schema.help.ts`, `schema.labels.ts` and the help text and labels they reference, then check the gateway reference page. The built-in agent's settings come from the keys read in `settings-manager.ts`. Item fields come from reference tables and configuration declarations. |
| `antigravity/` | Use `settings.json`, `skills.md`, `subagents.md`, `hooks.md`, `build-plugins.md` and `mcp.md` from the official site and the matching version of `CHANGELOG.md`. The settings schema and documentation change as the site updates. |
| `zcode/` | No public tag matches 4.2.1. Use `apps/zcode-cli/` and `packages/` from commit `82a618d4` and save the official Chinese pages `plugin.html`, `hooks.html` and `subagents.html`. |

To check kind tables offline, preserve paths relative to each site's English documentation directory and strip query parameters and anchors. Examples include `kimi/customization/agents.md`, `antigravity/rules.md`, `openclaw/tools/skills.md` and `opencode/agents.md`. Save ZCode pages as HTML, for example `zcode/skill.html`. The check strips the tags.

### Kinds, digests and languages

Each tool's `kinds.json` lists its kinds in sidebar order. Even when tools share a kind ID, each can use its own name, documentation page and description. `kind_info` looks up the tool and kind together. Search results also use that tool's name for the kind.

You can narrow a search with any tool's English or Simplified Chinese kind names. If a kind has no page of its own, the documentation button opens the tool's main documentation page.

Use the official name in `name` and point `docs` to the page for that kind. Cite a source for each sentence in `facts`. The `link` points to the relevant section and `source` stores the word count and digest of the original English sentence.

Assign the original English sentence to `SOURCE_TEXT`, then run `node scripts/catalog.mjs --source "$SOURCE_TEXT"` to calculate both.

The check goes through each tool and verifies that the original sentences still appear on the pages. Updates give a new date only to tables that pass. For Claude Code, `themes` also links to the section on custom themes.

If the English and Chinese URLs differ, use `lang` at the top of the table to specify what replaces `{lang}`. For example, Kimi Code uses `en` and `zh`. ZCode uses `en` and `cn`. OpenClaw uses an empty string and `zh-CN/`.

If a section has a different anchor in Chinese, put the Chinese page's anchor in that sentence's `zhAnchor` without the leading `#`. When only an English page exists, omit `{lang}` from the link. Both interface languages then open the same page.
