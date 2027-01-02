# ZCode

See where ZCode stores models and providers and how the desktop app and CLI choose subagents and MCP servers.

## At a glance

| Item | ZCode |
| --- | --- |
| Rules checked against | [ZCode 4.2.1](versions.json) |
| Personal configuration | `~/.zcode/cli/config.json`. For providers and the default model, see `~/.zcode/v2/provider_config.json`. |
| Project configuration | `zcode.json` and `.zcode/config.json` at each directory level |
| Session records | `~/.zcode/cli/db/db.sqlite` |
| Which item takes precedence | The first skill or command found wins. Project subagents override personal ones. Personal MCP servers take precedence in sessions. The order is reversed in settings. |
| [Differences from the tool](#differences-from-the-tool) | Layerglass doesn't scan project `plugins.dirs`. If the client is unknown and the two clients would load different subagents, Layerglass shows **Unconfirmed** and **Entry point required** for the affected subagents. |

We checked the official documentation and [changelog](https://zcode.z.ai/cn/changelog). ZCode hasn't published the source for 4.2.1, and the changelog lists no changes to configuration file rules. Where the documentation and implementation disagree, Layerglass follows the public source for 4.2.0 at `82a618d4`.

See [`tools/zcode`](../../crates/layerglass-core/src/tools/zcode/mod.rs) for the implementation and [`zcode/zcode_rules.rs`](../../crates/layerglass-core/tests/zcode/zcode_rules.rs) for the tests.

## Sources and precedence

| Source | Contents |
| --- | --- |
| `~/.zcode/cli/config.json` | Personal settings, hooks, MCP servers, plugins and switches |
| `~/.zcode/AGENTS.md` | Global instructions |
| `~/.zcode/skills`, `commands` and `agents` | Personal skills, commands and subagents |
| `~/.zcode/v2/provider_config.json` | Custom providers and the default model, with secrets masked |
| `~/.zcode/v2/agents-state.json` | Disabled personal subagents |
| `~/.agents/skills`, `commands` and `mcp.json` | Skills, commands and MCP servers shared with other tools |
| `zcode.json` and `.zcode/config.json` at each directory level | Project configuration. ZCode reads the files in the order shown within each directory. |
| `.zcode/skills`, `.zcode/commands`, `.agents/skills` and `.agents/commands` at each directory level | Project skills and commands |
| `.zcode/agents` and `.agents/mcp.json` in the current directory | Project subagents and MCP servers in the compatibility format |
| `installed_plugins.json` and the bundled plugin manifest `bundled-marketplace.json` in `~/.zcode/cli/plugins` | Installed plugins and their directories |
| Plugin directories and `plugins.dirs` in the personal configuration | Plugin manifests, skills, commands, subagents, hooks and MCP servers |

"Each directory level" includes the current directory and its parents up to the nearest Git repository root. Outside a repository, it covers only the current directory.

Sources · [Project configuration lookup](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/workspace-hook-config.ts) · [Skill sources](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/skills/roots.ts) · [Command sources](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/commands/roots.ts) · [Configuration guide](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/docs/usage/03-config.md)

## Settings

The [settings catalog](../../crates/layerglass-core/catalog/zcode/settings.json) breaks fixed keys down to the last level, such as `features.memory`. For names you supply, Layerglass shows one item per provider, plugin ID, marketplace, skill file path or command file path.

Layerglass keeps each list in a single item. The only exceptions are `skills.roots` and `plugins.dirs`. Each path appears as written under **Skills** or **Plugins**. Switches appear under **Settings**. MCP servers and hook actions each have their own category.

The [field catalog](../../crates/layerglass-core/catalog/zcode/fields.json) lists the fields for each kind of item and the supported hook events.

- Configuration files must use strict JSON without comments. A syntax error prevents Layerglass from reading any declarations. If the file parses but fails validation, the session ignores the entire runtime configuration. Layerglass marks the offending items as **Invalid** and explains that the error in the same file disables the other items. An invalid MCP server affects only that server.
- Layerglass hides `$schema`. Ordinary unknown keys don't affect loading and appear only as **Declared**. ZCode strictly validates hook objects, event names and groups in configuration files. It checks custom keys under `skills` as per-file switches.
- Projects can set `mcp`, `hooks`, `skill`, `command`, `plugins.enabledPlugins` and `plugins.dirs`.

  Under the plural `skills`, ZCode keeps only switches keyed by absolute path. It removes other settings before validation, so errors in them can't invalidate the project configuration. For project plugin directories, ZCode keeps only nonblank strings and requires trust before loading them.
- ZCode merges personal configuration first, then project files from the repository root down to the current directory. It replaces skill and command switches by path and plugin switches by ID. Later entries take precedence. Even an empty switch object replaces the earlier one. If Layerglass can't read a file that could override an item, it marks only the affected items as **Unconfirmed**.
- When `features.memory` is off, `memory.use` has no effect. Based on the [runtime configuration](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/app/runtime-config.ts#L104-L176), [permission service](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/core/src/permission/service.ts#L803-L811) and [logging implementation](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/logging/index.ts#L143-L170), we infer that ZCode still validates `features.compact`, `features.rewind`, `skills.includeInstructions`, `permission.allowMediumRiskInAuto`, `logging.level` and `logging.format`. We found no code that uses them at runtime, so Layerglass shows them as **Not read**.

Sources · [Schema](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/schema.ts) · [File reader](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/file-config.adapter.ts) · [Merge rules](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/config-merger.ts)

## Models and providers

- `v2/provider_config.json` uses `schemaVersion: 1`. Each provider in `config.providerConfigRules.providerRules` has its own entry and must have a unique ID.

  Layerglass lists `config.defaultModelSelection` separately. It requires a nonblank `providerId` and `modelId` and can include a reasoning effort level.

  Errors in the structure, provider rules or default model affect the entire file. Layerglass checks the structure of the rules and model lists without connecting to providers or testing credentials.
- ZCode attempts a one-time import of the legacy `model` and `provider` settings from the personal configuration only if this file is missing. Whether the import succeeds depends on the next launch. ZCode skips the import if the file exists, even if it's corrupt. It migrates only the main model and never uses `model.lite` as the default. It always ignores the legacy settings in projects.

Sources · [Current file format](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/provider-node/src/provider-config-file-codec.ts#L18-L81) · [Rule validation](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/provider/src/config/rule-data-schema.ts#L61-L157) · [Personal provider fields](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/provider/src/config/provider-data-schema.ts#L28-L98) · [Existing file check](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/provider-node/src/personal-provider-config-repository.ts#L130-L139) · [Initial import](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/app/legacy-cli-personal-provider-config-importer.ts#L133-L161)

## Instructions

ZCode appends project instructions to global instructions. It uses only the nearest project `AGENTS.md`, searching from the current directory up to the repository root. Outside a repository, it keeps searching up the directory tree. For files larger than 100 KiB, it reads only the first 100 KiB.

Sources · [Instructions guide](https://zcode.z.ai/cn/docs/agents) · [Lookup and reading](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/context/index.ts)

## Skills, commands and subagents

| Kind | Location | Name | Precedence for duplicate names |
| --- | --- | --- | --- |
| Skill | `SKILL.md` in the skills directory itself or its immediate subdirectories | `name` in the front matter, or the directory name if there's no front matter | A call by name uses the first match |
| Command | `*.md` up to twelve levels below the commands directory | Lowercase relative path with `:` between components, such as `team:review` | The first match wins |
| Subagent | `.md` and `.markdown` files directly in the `agents` directory | Case-sensitive `name` in the front matter | The project copy replaces the personal one |

- Use [`$<name>`](https://zcode.z.ai/en/docs/skill) to select a skill, [`/<name>`](https://zcode.z.ai/en/docs/commands) to run a command and [`@<name>`](https://zcode.z.ai/en/docs/subagents) to select a subagent. The model can also choose a skill based on the task or delegate the task to a subagent.
- ZCode looks for skills and commands in `skills.roots` (skills only), `~/.zcode` and `~/.agents`, then searches upward from the current directory. At each level it checks `.zcode` before `.agents`. If two items in the same directory have the same name, the result depends on the order the file system returns them in. Layerglass marks them as **Unconfirmed**.
- If a skill has front matter, it must include `name` and `description`. The documentation requires lowercase names, but the implementation accepts uppercase letters. ZCode truncates long descriptions to 1024 characters.

  If a command has no description, ZCode uses the first line of the body. Subagents must have front matter with `name` and `description`. The only accepted form of `mcpServers` is a list of names. ZCode skips files that don't meet these requirements.
- ZCode parses front matter line by line without a standard YAML parser. For example, a description can contain an unquoted colon.
- Skills and commands can be symbolic links. ZCode skips subagent files that are symbolic links. If the `agents` directory itself is a symbolic link, only the CLI reads it.
- To disable one skill or command, set `"enable": false` under its absolute file path in `skill`, `skills` or `command`. If both skill settings occur in the same file, `skills` takes precedence over `skill`. Disabled items no longer compete with other items of the same name.
- `skill` and `command` also accept paths relative to the process's working directory. When you open a project, Layerglass uses the selected directory. With no project open, it marks files whose paths end in the relative path as **Unconfirmed**.
- `skills.enabled`, `features.skill` and `features.subagent` can disable an entire kind of item. These switches take effect only in the personal configuration.
- `storage.dir` relocates subagents, their state file and plugins. Skills and commands stay in `~/.zcode`.

Sources · [Skills guide](https://zcode.z.ai/cn/docs/skill) · [Skill scan](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/skills/scan.ts) · [Skill loading](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/skills/index.ts) · [Command loading](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/commands/index.ts) · [Subagent loading](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/subagents.ts) · [Subagent front matter](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/subagent-profile-parser.ts) · [Storage directory](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/subagents/subagentStorage.ts)

## MCP

Define servers under `mcp.servers` in the configuration. All project servers require trust. [Local servers with only a `command` use stdio](https://zcode.z.ai/en/docs/mcp-services). Remote servers support HTTP and SSE. If you omit `type`, [ZCode uses HTTP](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/schema.ts#L412-L422). Layerglass identifies it as the default in the details pane.

Desktop and CLI sessions read project files from the farthest directory to the nearest, then read the personal configuration last. Each later server replaces the entire earlier entry with the same name. Even a disabled personal server blocks a project server of the same name. When checking connection status, the settings page [gives the project server precedence](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/docs/issues/mcp-settings-legacy/03-same-name-server-precedence-mismatch.md), the reverse of the order in sessions.

Sessions ignore an invalid configuration file in full. ZCode checks each server separately and rejects entries with extra fields. If the personal configuration or the current directory's `.zcode/config.json` has no valid servers, ZCode falls back to the corresponding `.agents/mcp.json`.

After merging, ZCode skips [retired local computer use servers](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/mcp-config.ts#L169-L194). It identifies them by name, plugin ID, command or arguments. This doesn't affect `node_repl` or network servers.

Setting `features.mcp: false` in the personal configuration disables all servers.

Sources · [MCP guide](https://zcode.z.ai/cn/docs/mcp-services) · [CLI loading](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/mcp/config-loader.ts) · [Desktop loading](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/mcp-sync/mcpSyncService.ts) · [Differences between settings and sessions](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/docs/issues/mcp-settings-legacy/03-same-name-server-precedence-mismatch.md)

## Hooks

- Define events under `hooks.events`. ZCode appends hooks from personal configuration, trusted projects and enabled plugins in that order. Layerglass shows one row per action, with the event as its name and the group's `matcher` as its condition. Setting `enabled: false` on an action disables only that action.
- The hook documentation says an empty string invalidates the file. The configuration code treats an empty `matcher` as omitted. For actions in configuration files, `timeoutMs` must be positive and `statusMessage` can't be empty. Plugins require `timeoutMs` to be a positive integer in milliseconds. They accept empty status text and extra group fields. An error drops only that group.
- For each of `hooks.timeoutMs` and `hooks.maxOutputBytes`, the last explicit value wins.
- Hooks are off by default. The master switch turns on if any participating configuration sets `hooks.enabled: true`. Setting it to `false` disables only the hooks in that file.
- An enabled plugin with hooks also turns on the master switch. Personal hooks then run too if the personal configuration omits `hooks.enabled`.
- Project hooks require trust and a configuration that turns on the master switch.

Sources · [Hooks guide](https://zcode.z.ai/cn/docs/hooks) · [Configuration validation](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/schema.ts#L239-L295) · [Plugin validation](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/contracts/src/hooks/index.ts#L393-L423) · [Workspace settings](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/config-factory.ts#L312-L329) · [Merge rules and switches](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/workspace-hook-config.ts)

## Plugins

ZCode looks for plugins in the order below. The ID takes the form "manifest name@marketplace". For duplicate IDs, the first match wins.

| Order | Source | Default when no switch is set |
| --- | --- | --- |
| 1 | `plugins.dirs` in the personal configuration, with one plugin directory per entry | Enabled |
| 2 | Bundled plugins listed in `bundled-marketplace.json` | The subset listed in the documentation is enabled |
| 3 | Plugins installed from a marketplace and listed in `installed_plugins.json` | Only plugins whose full IDs appear on the [official list of plugins enabled by default](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts) are enabled |

- Marketplace records in object form require text on both sides of `@`. If the primary record is missing, ZCode reads `.installed_plugins.json.backup`. When [`.installed_plugins.json.transaction.json`](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/atomic-directory.ts#L62-L89) exists, the choice of record depends on whether the process writing it is still running. Layerglass marks the affected plugins as **Unconfirmed**.
- `plugins.enabledPlugins` turns individual plugins on or off. In the personal configuration, `plugins.enabled: false` disables all plugins. `plugins.suppressedBuiltins` excludes bundled plugins. You can still use a copy of the same plugin installed later from a marketplace.
- The old official ID `zcode-cua@zcode-plugins-official` and the new ID `computer-use@zcode-plugins-official` refer to the same plugin. Within a file, switches and options under the [new ID](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/schema.ts#L480-L514) take precedence.
- ZCode [migrates the visualization plugin](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/config/config-factory.ts#L178-L214) separately in each file. If a switch for `visualize@zcode-plugins-official` exists and `plugins.visualizeDefaultOffMigrated` isn't `true`, ZCode turns that switch off at startup before merging the files in configuration order.
- ZCode looks for `.zcode-plugin/plugin.json`, `.claude-plugin/plugin.json` and `.codex-plugin/plugin.json` in that order. It uses only the first manifest it finds. If that manifest is invalid, the entire plugin fails to load.
- Paths in the manifest are relative to the plugin directory and must stay inside it. The plugin documentation lists paths and inline objects together for components, but [skills](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/index.ts#L674-L704) and [subagents](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/subagents.ts#L112-L130) accept only paths.

| Component | Location | Names and precedence |
| --- | --- | --- |
| Skills | The manifest's `skills` field or, if omitted, the `skills` directory. A directory with its own `SKILL.md` counts as a single skill. ZCode doesn't follow symbolic links. | `<plugin>:<skill>` avoids conflicts with personal and project skills |
| Commands | The `commands` directory and the manifest's `commands` field. The manifest can also define commands inline. ZCode skips a command if the manifest, front matter and body all lack a description. For generated commands, it checks the switch for `generated-commands/<command-name>.md` under the plugin's data directory. | Names omit the plugin name. Personal and project commands take precedence. |
| Subagents | The `agents` directory and the manifest's `agents` field. ZCode checks only `.md` files directly in those directories. | `<plugin>:<subagent>` |
| Hooks | `hooks/hooks.json` and the manifest's `hooks` field | ZCode appends all hooks and skips unsupported events. Errors affect only the group that contains them. |
| MCP | `.mcp.json` followed by the manifest's `mcpServers` field, which overrides earlier entries | `plugin:<plugin>:<server>`. A configuration entry with the same name can replace it. |

ZCode replaces `${user_config.<name>}` in a server definition with the option you supplied or its default. If neither exists, it disables the server. For environment variables and encrypted options, the value's availability depends on what ZCode finds at startup. Layerglass marks the server as **Unconfirmed**.

Sources · [Plugins guide](https://zcode.z.ai/cn/docs/plugin) · [Plugin loading](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/index.ts) · [Bundled plugins](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/official-marketplace.ts) · [Plugins enabled by default](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts) · [Plugin servers](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/plugins/mcp.ts) · [Master switch for hooks](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/app/runtime-config.ts)

## Project list

Layerglass combines local projects from the three sources below. It lists each existing directory once, using the most recent update time. It queries only temporary copies of databases and doesn't read titles or messages. If it can't read one source, it still uses the others.

- In the desktop app's [`v2/tasks-index.sqlite`](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/paths.ts#L258-L261), Layerglass uses the [project and root tables](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/project-storage/schema.ts#L3-L21) to list every root with a `host_id` of `local`.

  Old records can't bring back roots that belong only to deleted projects. For [tasks](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/project-storage/project-repository.ts#L129-L134), Layerglass uses `workspace_path`, including for unclassified tasks with an actual working directory. It excludes archived or deleted tasks and tasks in deleted projects. It also skips CLI records with those IDs.
- From the CLI's `cli/db/db.sqlite`, Layerglass uses only standalone sessions that are neither archived nor deleted. It [keeps forks and skips attached tasks](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/sessions.ts#L143-L152). It takes the [owning project](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/docs/git/worktree.md#L609) from `owner_project_path` and falls back to `directory` if [an older table lacks that column](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/storage/session-store/migrations.ts#L1113-L1117) or the value is empty.

  Session filters still match the directory where the session ran. For a managed worktree, that directory can differ from the owning project.
- Layerglass also includes `recentProjects` and `lastWorkspaceSession` from the [legacy settings file](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/project-storage/migrate-projects.ts#L103-L112) `v2/setting.json`.

  From the last workspace, Layerglass includes only projects with `kind` set to `local`. An entry still counts as a project if it omits `workspacePurpose`. When database copying is unavailable, Layerglass uses only this file.

Layerglass excludes remote workspaces, directories marked as conversations and [system task directories under `workspace/`](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/project-storage/migrate-projects.ts#L136-L154) in ZCode's data directory, including the [shared conversation directory](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/paths.ts#L94-L97). These records don't appear as configuration sources.

Sources · [Recent projects](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/services/src/setting/settingService.ts#L504-L510) · [Workspace types](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/validationAppSettings.ts#L139-L157)

## Sessions

Following the [session schema](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/storage/session-store/schema.baseline.sql#L270-L327), Layerglass looks up work time in `turn_usage` by user message ID. It looks up duration, exit code, output size in bytes and the truncation flag in `tool_usage` by call ID.

If an assistant message lacks usage data, Layerglass checks the corresponding completed model request first, then `step-finish` if data is still missing. The assistant message also takes precedence for cost. Layerglass can read older databases without usage tables.

[Compaction boundaries](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/contracts/src/compact/index.ts) and the corresponding timeline events supply token counts before and after compaction. Layerglass identifies automatic or manual compaction only when the record says which triggered it. It reads retries from `attempt`. Local records included a description, time limit and background flag for Bash. We found no results for individual hook runs in the session message format.

Layerglass reads the default database `~/.zcode/cli/db/db.sqlite` described in the [sessions guide](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/docs/usage/06-sessions.md). It doesn't infer other locations from configuration or environment variables. It reads messages and blocks in the order the [message repository](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/messages.ts) uses. Layerglass checks the [task type](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/sessions.ts) to identify subtasks, groups them under their parent sessions and lists forks as separate sessions. It omits deleted sessions.

Layerglass uses [message origins, reasoning and timeline events](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts) to distinguish user, agent and automatic messages. It reads answers from completed [AskUserQuestion](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/core/src/tool/handlers/ask-user-question.ts) inputs. It keeps choices and the user's notes in question order and skips option previews.

Layerglass takes command exit codes only from an explicit status or an `Exit code` line. For edits, it uses the actual diff from the [display data](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/contracts/src/tools/tool-result-metadata.ts). It links subagents using the [runner's ID rules](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/core/src/subagent/runner.ts). The version comes from the session and the Git branch from the environment snapshot. Assistant messages supply the model, reasoning effort, cost and usage. Layerglass skips duplicate usage at the end of a step.

Following [ZCode's usage accounting](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/core/src/runtime/methods/turn-model-step-usage.ts), Layerglass subtracts cache reads from input tokens. We haven't found enough data to reconstruct individual rules loaded, permission mode, entry point or Git commit. For older records without structured diffs, Layerglass can show only the input and result.

We checked the schemas for sessions, messages and blocks against a database copy and sampled input, model, usage, reasoning and tool fields. See the [fictional fixtures](../../crates/layerglass-core/tests/sessions/zcode_sessions.rs).

## One-off reviews and edits

Layerglass runs `Contents/Resources/glm/zcode.cjs` from the app bundle. This requires Node. The same bundle's `Contents/Resources/config/provider/zcode-builtin.json` specifies the built-in provider.

[One-off runs](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/docs/usage/13-automation.md) accept the prompt only through `--prompt`. The prompt may be visible in the process list, and the system's argument length limit applies. `--disallowed-tools` removes commands, browser actions, subagents, cross-session actions and other unrelated operations.

Layerglass tracks progress through `scheduled` events in `tool.updated` and takes the answer from the last `result.response`.

Following [ZCode's separation of runtime settings and credentials](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/docs/usage/03-config.md), Layerglass disables MCP, plugins, hooks, skills, subagents and memory in `.zcode/cli/config.json` under a temporary `HOME`.

`ZCODE_DATA_BASE_DIR` points to the parent of the selected configuration directory. `ZCODE_PERSONAL_PROVIDER_CONFIG_FILE` points to `v2/provider_config.json` inside the selected configuration directory.

The desktop app and CLI [share a login](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/docs/design/v2/auth-login.md). Layerglass directs you to sign in through the app.

We tested version 0.18.4 bundled with the app using fictional directories and a simulated local provider. Setting only `ZCODE_STORAGE_DIR` still started personal hooks and MCP servers. With a temporary home folder, none of the test markers fired.

ZCode used the model and provider from the test configuration. It denied writes during review. During edits, it could write to `AGENTS.md`, `.zcode/rules/demo.md` and the global `AGENTS.md`.

The session database was in the temporary directory. Layerglass removed it when it cleaned up the task. When the provider returned 401, Layerglass received `turn.failed`.

With a real account and a fictional project, we ran one review, accepted one suggestion and undid the change. The review changed no files and created none in the home folder. Accepting the suggestion changed only `AGENTS.md`. Undo restored it byte for byte. During review, ZCode reads its own memory for the project. If the rule is already there, ZCode doesn't suggest it again.

[Connection error detection](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/model/failure-inspection.ts#L264-L273) covers `ECONNREFUSED`, `EAI_AGAIN` and `ENOTFOUND`. [Model request errors](https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/model/failure-classifier.ts#L303-L325) distinguish proxy connection failures from network connection failures. The network error reads `Network connection failed for the provider request.`

## Differences from the tool

| ID | What ZCode does | What Layerglass shows |
| --- | --- | --- |
| ZC-1 | `skills.roots` and `storage.dir` can point to any local directory | Reads only regular directories inside the project or home folder and marks others as **Unconfirmed** |
| ZC-2 | Loads project `plugins.dirs` after you grant trust | Explains that trust is required and doesn't scan these directories |
| ZC-3 | Built-in commands and subagents reserve some names. Built-in skills are compiled into the program. | Omits these items because they aren't in the local configuration |
| ZC-4 | Environment variables such as `ZCODE_STORAGE_DIR` and launch options change directories and settings | Reads the default locations |
| ZC-5 | The official documentation says ZCode reads project instructions only from `AGENTS.md` at the workspace root. The code searches upward one level at a time. | Follows the source code |
| ZC-6 | The desktop settings page lists deeper skills and offers to import legacy hooks from `.claude/settings.json` | Omits these items because ZCode doesn't load them |
| ZC-7 | Scans all cached versions of bundled plugins if `bundled-marketplace.json` is missing or malformed. Version 4.2 writes this file at every launch. | Lists bundled plugins only from this file |
| ZC-8 | You can omit the plugin name when calling a plugin subagent with a unique name | Shows only the full name |
| ZC-9 | Rejects the entire personal model file if a `map` expression is invalid | Checks all other structures but only checks that `map` has content |
| ZC-10 | If a personal skill already has a `<plugin>:` prefix and matches a plugin skill's full name, ZCode sorts by original name before matching. The plugin skill may take precedence. | Compares full names and sources, giving the personal skill precedence |
| ZC-11 | For a skill directory six levels below the plugin root, ZCode can't find the parent manifest and can use only the original name | Still shows the call name with the plugin prefix |
| ZC-12 | Follows links to project skills and commands at any location | Reads targets inside the project. Marks entries that lead outside it as **Unconfirmed**. |
