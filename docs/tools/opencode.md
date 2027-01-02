# OpenCode

See which configuration files OpenCode loads first, how it merges extensions with the same name and how policies limit what you can use.

## At a glance

| Item | OpenCode |
| --- | --- |
| Rules checked against | [OpenCode 2.6.7](versions.json) |
| Personal configuration | `opencode.json` and `opencode.jsonc` in `~/.config/opencode/` |
| Project configuration | `opencode.json`, `opencode.jsonc` and `.opencode/` at each directory level |
| Session records | `~/.local/share/opencode/opencode.db` |
| Which item takes precedence | Later sources usually take precedence. OpenCode replaces entire skills and commands, merges subagents field by field and evaluates policies separately. |
| [Differences from the tool](#differences-from-the-tool) | Checks for 1.x cover only 11 configuration keys. Layerglass doesn't yet support the older session tables. |

The rules follow the public source code for 2.x. Source links point to the `v2.6.7` tag.

See [`tools/opencode`](../../crates/layerglass-core/src/tools/opencode/mod.rs) for the implementation and [`opencode/opencode_rules.rs`](../../crates/layerglass-core/tests/opencode/opencode_rules.rs) for the test entry point. [Coverage by kind](../acceptance/coverage.md#opencode) lists the implementation and tests for each rule.

If you have 1.x installed, Layerglass shows the remaining settings only as they appear in the files. It still compares MCP servers and instructions in the order below. It skips policies and leaves precedence unresolved for skills, commands and subagents with the same name. If Layerglass can't determine the version, it uses the rules for 2.x.

## Sources and precedence

OpenCode loads sources from top to bottom. Later sources usually take precedence. [Policies](#policies) follow their own order.

| Order | Source | Contents |
| --- | --- | --- |
| 1 | `~/.claude/skills`, then `.claude/skills` at each project directory level, from farthest to nearest | Skills |
| 2 | `~/.agents/skills`, then `.agents/skills` at each project directory level, from farthest to nearest | Skills |
| 3 | The global configuration directory `~/.config/opencode` | Settings and extensions |
| 4 | `opencode.json` and `opencode.jsonc` directly in each project directory, from farthest to nearest | Settings |
| 5 | `.opencode` at each project directory level, from farthest to nearest | Settings and extensions |
| 6 | `project/<project-id>/` in the global configuration directory, off by default | Settings and extensions |
| 7 | `/Library/Application Support/opencode` | Settings and extensions |
| 8 | `ai.opencode.managed.plist` in `/Library/Managed Preferences`. OpenCode uses only one file, preferring the current user's file over the system-wide file. | Settings |
| 9 | Directories listed under `skills` in settings | Skills |

- In each directory, OpenCode reads `opencode.json` first, then `opencode.jsonc`, then loads the extension directories.
- `OPENCODE_CONFIG_DIR` replaces the entire global configuration directory. If it's unset, OpenCode uses the `opencode` directory under `XDG_CONFIG_HOME`.
- Settings outside the [personal configuration for a specific project](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config.ts#L434-L447) determine whether `experimental.project_overlay` enables that layer. If you don't set it explicitly, `experimental.all_flags` can also turn it on.

  If the personal project directory contains subdirectories, Layerglass checks the repository's `.git/HEAD`, `.git/config`, `.git/config.worktree` and `.git/opencode`.

  [The remote takes precedence over the cached ID](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/project.ts#L392-L407). Layerglass uses cached IDs only in ordinary repositories. The ID must consist solely of letters, digits, hyphens and underscores. If the repository configuration might specify a remote or include other files, or if Layerglass can't determine the ID, it marks settings this layer could override **Unconfirmed**.
- If an ancestor of the project is also a global source, OpenCode loads it only once.

Sources · [Source discovery](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/discovery.ts) · [Load order](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config.ts) · [Global directory](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/util/src/global.ts)

## Settings

Both file extensions allow comments and trailing commas. A leading UTF-8 byte order mark (BOM) doesn't affect parsing. A syntax error causes OpenCode to skip the entire file. Layerglass leaves `{env:…}` and `{file:…}` intact and marks values that depend on substitution **Unconfirmed**.

If part of a later file is missing, Layerglass marks only the settings that file could override **Unconfirmed**.

Each row preserves the spelling in the file. Layerglass expands nested keys listed in the catalog, such as `tool_output.max_lines`. It lists entries in named tables by name and keeps the full key path for providers, such as `providers.team` or `provider.team`.

Layerglass groups plugins, instructions, skills, commands, subagents and MCP servers by kind. It omits `$schema` and marks unknown keys **Declared**.

| Setting | How OpenCode combines files |
| --- | --- |
| `shell`, `model`, `default_agent`, `timezone`, `automations`, `snapshots`, `websearch`, `warming`, `tool_output` | Uses the last valid value in full. For example, if a project sets only `tool_output.max_lines`, OpenCode also stops using your personal `max_bytes`. |
| `media.image`, `compaction`, `mcp.timeout`, `worktree.directory` | Uses the last valid declaration for each field. |
| `providers` | Merges providers with the same name field by field. |
| `references`, `identities` | Replaces the entire entry when names match. Reference names can't be empty or contain slashes, whitespace, backticks or commas. |
| `formatter` | A boolean resets the entire table. Subsequent objects merge by name starting from an empty table. The last explicit `disabled` value determines whether the formatter is off. If it's off, all other declarations with that name point to the file that disabled it. |
| `permissions`, `policies`, `watcher.ignore` | Combines valid entries from every file. |
| Experimental flags, `experimental.part_rows`, `experimental.subagent_depth` | Uses the last valid `experimental` object. An empty object counts. A nonempty object needs at least one known field of the right type. The relocated fields `policies` and `mcp_timeout` don't count. |
| `all_flags`, `image_generate`, `video_generate`, `location_idle_timeout` and `machine_relays` under `experimental` | Uses the last complete value for each setting independently. The server reads relay addresses from the base configuration location. Project-level `machine_relays` has no effect. The `machines` switch still applies per project. |
| `update` | The updater uses the last valid value in the global directory only. It parses the original text directly, so variable references are invalid. |

See [how OpenCode selects the last configuration](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config.ts#L35-L38) and [reads individual settings](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/observers.ts). The rules for [providers](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/provider.ts), [automations](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/automation.ts#L412-L413), [warming](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/plugin/warming.ts#L53), [references](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/reference.ts), [identities](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/identity.ts#L79), [formatters](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/formatter.ts), [MCP timeouts](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/mcp.ts#L41-L45) and [the updater](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli/src/services/updater.ts#L127-L142) come from their implementations.

For experimental settings, see [flags](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/flag/resolve.ts), [message storage](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/session/projector.ts#L365), [subagent depth](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/session/subagent-depth.ts#L13), [images](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/tool/plugin/image-generate.ts#L472-L476), [video](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/tool/plugin/video-generate.ts#L520-L524), [relay addresses](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/server/src/handlers/machine.ts#L98-L111) and [idle timeouts](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/location-activity.ts#L49-L55).

### Older forms in the same file

- A valid `snapshots` value replaces `snapshot`. The entire `media` block replaces `attachment`. If you specify `update`, OpenCode ignores `autoupdate` even when the new value is invalid.
- When names match, entries in `providers` and `references` replace entire entries in `provider` and `reference`. For comparisons, OpenCode treats the legacy provider ID `azure-cognitive-services` as `azure` and `google-vertex-anthropic` as `google-vertex`.
- For permissions, OpenCode applies `tools`, `permission` and `permissions` in order. For policies, it applies `enabled_providers`, `disabled_providers`, `experimental.policies` and `policies` in order.
- `compaction.keep.tokens` takes precedence over `preserve_recent_tokens` and `compaction.buffer` takes precedence over `reserved`.

  A numeric `mcp.timeout` sets the startup, catalog and execution timeouts together. `experimental.mcp_timeout` fills in only missing catalog and execution timeouts. An empty timeout object leaves existing values unchanged.
- `small_model` sets the default model for the `title` subagent in the form `<provider>/<model>`. In the same file, `agent.title.model`, a valid `mode.title` or `agents.title` takes precedence.

  A later file, including a Markdown file, can also override this default by setting a model or disabling the agent.

See [legacy key conversion and error handling](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/normalize.ts), [provider IDs](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/v1/config/migrate.ts#L190-L195), [model references](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/config/model.ts) and [subagents](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/agent.ts#L74-L105).

### Invalid or retired values

For `media`, `attachment`, `tool_output`, `websearch`, `worktree`, `warming` and `enterprise`, one invalid field causes OpenCode to discard the entire setting.

OpenCode validates `compaction`, `mcp.timeout` and `experimental` field by field. It checks lists and named tables entry by entry. Discarded values leave valid values from earlier files in place.

OpenCode can parse `share` (including `autoshare`), `enterprise.url`, `username` and `lsp`. We found no code in 2.6.7 that reads these values.

OpenCode no longer uses the top-level keys `theme`, `logLevel`, `server`, `subagent_depth` and `layout` or the compaction settings `tail_turns` and `prune`.

The experimental settings `automations`, `schedules`, `disable_paste_summary`, `batch_tool`, `openTelemetry`, `primary_tools`, `continue_loop_on_deny`, `portable_shell_scanner`, `codemode_vm` and `session_tools` have no effect.

Release builds always disable `experimental.opencode_api`.

See [field types](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/config.ts), [deprecated experimental settings](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/config/experimental.ts) and [development-only flags](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/config/flag.ts#L64-L65).

## Terminal settings

OpenCode 2.x reads `cli.json` only from the global directory. If the file is missing, OpenCode attempts a one-time migration from the global `tui.json`. Layerglass marks each item in that file **Declared** and never runs the migration.

If `cli.json` exists, OpenCode skips `tui.json`. It ignores `tui.json` in other locations and all `tui.jsonc` files.

- OpenCode validates `cli.json` as a whole. If a value in the current format has the wrong type, Layerglass marks it **Invalid**. The details for other items say **Not used because something loaded with it is invalid**.
- `tabs.mode` takes precedence over `tabs.enabled`. Both must pass validation. `terminal.copy` takes precedence over `terminal.copy_on_select`. Only boolean values of the legacy key `copy_on_select` take part in migration. If the type is wrong, Layerglass marks only that key invalid.
- Layerglass lists keyboard shortcuts by action name. If both the old and new names appear, OpenCode uses the new one. It ignores the removed `app_heap_snapshot` shortcut just like any unknown shortcut.
- If renamed shortcuts fail validation, OpenCode falls back to the original text. Layerglass marks the faulty legacy key invalid. OpenCode discards other legacy keys that depend on the same migration. Keys in the original text that match the current format remain usable.

See [loading and validation](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli/src/config/config.ts#L22-L83), [field types](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/tui/src/config/index.tsx#L19-L273), [older tab settings](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli/src/config/schema.ts#L12-L18), [terminal settings migration](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli/src/config/migrate.ts#L37-L116), [keyboard shortcuts](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/tui/src/config/keybind.ts) and [legacy names](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/tui/src/config/v1/keybind.ts#L251-L414).

## Instructions

- In each directory, OpenCode tries `AGENTS.md` and then `CLAUDE.md`, using only the first file it finds. If the global `AGENTS.md` is missing, it uses `~/.claude/CLAUDE.md`.
- OpenCode skips files larger than 512 KiB and tries the next file in the same group.
- For projects inside your home folder, OpenCode searches upward as far as the home folder. For projects elsewhere, it searches up to the nearest Git or Mercurial repository root. If there's no repository there, it checks only the project itself.
- OpenCode appends `instructions` from settings after the default instructions. It rereads files found in the default search in the order they match explicit instructions. Files the default search didn't select can also load.

  You can specify files, globs or URLs. Globs also match hidden directories. OpenCode uses paths starting with `~/` and absolute paths directly. For relative paths, it searches upward from the directory where you started OpenCode.

Sources · [Instructions](https://opencode.ai/docs/instructions/) · [Discovery and expansion](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/instruction.ts) · [Size limit](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/session/instructions.ts)

## Skills, commands, subagents and plugins

OpenCode accepts singular and plural directory names and loads the singular form first. It sorts entries within each source by full path. Both files and directories can be symbolic links. OpenCode ignores broken links.

| Kind | Location | Name | When names match |
| --- | --- | --- | --- |
| Skills | `SKILL.md` up to six levels below `skill/` or `skills/`, plus other `*.md` files at the first level | The full directory name. Only standalone files lose the `.md` suffix. The `name` in the front matter is for display only. | Replace the entire skill |
| Commands | `*.md` files under `command/` or `commands/`, plus `command` and `commands` in settings | The relative path without `.md`, such as `team/review` | Replace the entire command |
| Subagents | `*.md` files under `agent/` or `agents/`, first-level `*.md` files in `mode/` or `modes/` and `agent`, `mode` or `agents` in settings | The `name` in the front matter, or the relative path if omitted | Merge field by field |
| Plugins | First-level `.ts` files, `.js` files and directories in `plugin/` or `plugins/` | The file or directory name | Layerglass can check whether a policy blocks the plugin. It never runs the plugin. |

- Use [`@<skill-id>`](https://opencode.ai/docs/skills/#loading) to specify a skill and [`/<command-name>`](https://opencode.ai/docs/commands/) to run a command. OpenCode shows the model only those skills that have a description. `metadata.opencode/autoinvoke` [takes precedence over](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/config/plugin/skill-file.ts#L23-L50) `disable-model-invocation`. Access also depends on the selected agent's permissions.
- Choose the primary agent with [`/agents`](https://opencode.ai/docs/cli/tui/). The merged [`mode`](https://opencode.ai/docs/agents/#selection) determines how you can use each agent. With `primary`, it can only serve as the primary agent. With `subagent`, it can only accept delegated work. The `all` mode supports both roles.

  New agents default to `primary`. The legacy [`mode` setting](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/config/normalize.ts#L153-L156) and the [`mode/` and `modes/` directories](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/config/plugin/agent.ts#L192) all define primary agents. When you override a [built-in agent](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/plugin/agent.ts#L64-L121), it keeps its original mode and visibility unless you specify them.

  `hidden: true` hides the agent from both the picker and the delegation list.
- Layerglass looks for entry points in OpenCode's plugin directories. If a `package.json` file exists, you can [expand the package to see its other files](../../crates/layerglass-core/src/tools/opencode/extensions.rs). For standalone scripts, Layerglass shows only the entry point. A file's presence doesn't prove the plugin loaded.
- When OpenCode finds `SKILL.md` in a skill directory, it stops searching that directory's subdirectories. It skips hidden directories, `node_modules`, `.venv`, `venv` and `__pycache__`.
- Empty skill and subagent files don't load. OpenCode validates commands and subagents in settings and front matter individually. Invalid entries leave lower-priority declarations with the same name in place. Subagents in the new format ignore unsupported `color` values.

  OpenCode validates a Markdown subagent against the old format if it contains a field the new format doesn't recognize and all four of `permissions`, `request`, `system` and `disabled` are absent.
- Setting `disabled: true` on a subagent removes all earlier declarations with the same name. Later declarations can recreate it. The old format uses `disable`.
- `skills` accepts a list or the legacy `{paths, urls}` form. Relative directories resolve from the current project.
- OpenCode 1.x uses `.opencode/tools/` for custom tools. In 2.x, plugins provide tools.

Sources · [Skill discovery](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/skill-scan.ts) · [Skill IDs](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/skill-file.ts) · [Skill sources](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/skill.ts) · [Commands](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/command.ts) · [Subagents](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/agent.ts) · [Plugin directories](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/plugin/source-directory.ts) · [Migrating from 1.x](https://opencode.ai/docs/migrate-v1/)

## MCP

- In the new format, declare servers in `mcp.servers` and set `disabled` to true to turn them off. In the old format, declare them directly under `mcp` and set `enabled` to false to turn them off.

  If `mcp.servers` itself declares `type: local` or `type: remote`, it's a server named `servers` in the old format. OpenCode ignores switches from the other format and any extra fields.
- `type` must be `local` or `remote`. A local server requires a list of strings in `command`. A remote server requires a string in `url`. OpenCode checks timeouts, headers, authorization and other fields according to the [transport](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/mcp.ts).
- A higher-priority server replaces the entire lower-priority server with the same name. OpenCode discards invalid entries individually and keeps the lower-priority server.
- In 2.x, OpenCode ignores legacy entries with only `enabled` and no `type`. You can't use them to disable a lower-priority server.

Sources · [MCP servers](https://opencode.ai/docs/mcp-servers/) · [Field conversion](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/normalize.ts)

## Policies

OpenCode 2.x merges configuration first, then filters resources by policy. Managed preferences take precedence, followed by `opencode.jsonc` in the system directory, `opencode.json` in that directory and then ordinary settings files in load order.

[A project can't allow a provider that a global policy blocks](../../crates/layerglass-core/tests/opencode/opencode_rules/policies.rs). Within a file, [the last matching statement takes effect](../../crates/layerglass-core/src/tools/opencode/policies.rs). If nothing matches, OpenCode allows the resource.

Within each file, OpenCode processes `enabled_providers`, `disabled_providers`, `experimental.policies` and `policies` in that order.

An allow list first blocks everything, then allows each listed item. An empty array blocks everything. OpenCode skips a nonempty array with no valid IDs. Other lists also count only valid entries. Patterns match the full resource name. `*` matches any number of characters and `?` matches one. Either slash direction works. A trailing ` *` is optional.

| Action | What OpenCode matches |
| --- | --- |
| `provider.use` | The provider ID. OpenCode converts legacy IDs in older settings and in allow and deny lists before matching. |
| `mcp.use`, `skill.use` | The MCP server name for `mcp.use` and the skill ID for `skill.use` |
| `websearch.use` | The provider set by `websearch.provider`. Random selection and disabled search are unaffected. |
| `integration.use` | For providers and web search, OpenCode checks both the ID and `<id>#<account>`. An explicit denial by any applicable action disables the resource. If the resource starts with a literal `mcp:`, `skill:` or `plugin:` prefix, OpenCode strips the prefix and uses the corresponding dedicated action. If it starts with a variable, OpenCode keeps the original action. |
| `plugin.use` | The absolute path of a local script or directory, or the package name without the version for an ordinary npm package. Deny statements also match the original text in the configuration. |

Relative plugin paths in the main configuration resolve from the directory containing the settings file. OpenCode converts `file://` URLs to local paths. Layerglass keeps the **Declared** status for plugins in `cli.json`, removal strings such as `-<name>`, selectors `*` and `<name>.*` and built-in items starting with `opencode.`.

`tool.use`, `integration.connect` and `experimental.*` control runtime actions. Layerglass only lists the rules.

When a policy blocks a resource, Layerglass marks items that would otherwise be **Selected** and plugins that would otherwise be **Declared** as disabled. The details pane shows **Disabled** or **Disabled for this project** and points to the file that determines the result. If Layerglass can't read a higher-priority file, it marks items that would otherwise be disabled **Unconfirmed** and points to the unreadable file.

If a pattern matching only some accounts or a policy containing `{env:…}` or `{file:…}` could change the result, Layerglass marks the item **Unconfirmed** and points to the policy file. For example, if `integration.use` first blocks `*` and then allows only `opencode#org_1`, Layerglass marks `opencode` **Unconfirmed** and shows all other providers as disabled.

See [policies](https://opencode.ai/docs/policies/), [managed file order](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config.ts#L364-L434), [policy conversion](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/normalize.ts#L449-L494), [legacy prefixes](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/schema/src/config/policy.ts#L45-L65), [match order and accounts](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/managed-policy.ts), [wildcards](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/util/wildcard.ts), [resource filtering](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/policy.ts#L48-L96), [web search](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/websearch.ts#L131-L170), [plugin paths](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/source.ts#L118-L164), [selectors](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/plugin/supervisor.ts#L34-L54) and [plugin matching](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/plugin/module.ts#L50-L77).

## Project list

The default configuration uses `~/.local/share/opencode/opencode.db`. During a scan, Layerglass reads the [project table](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/project/sql.ts#L12-L32) and [session table](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/session/sql.ts#L31-L83) from a temporary copy. It can list projects even if only the database exists and you haven't created a personal configuration yet.

- Layerglass follows OpenCode's [project list](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/project.ts#L278-L285) and skips archived projects and temporary projects with IDs starting with `scratch-`. It takes the project directory from `worktree` and the last active time from `time_active`. If there's no activity time, it falls back to the [update time used by the migration](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/database/migration/20260923013825_project_time_active.ts).
- [Newer versions assign IDs to ordinary directories](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/project.ts#L455-L504). The path `/` under the legacy ID `global` doesn't represent a project. Layerglass supplements the list with the actual working directory `directory` and update time of each unarchived top-level session. This keeps sessions started in other worktrees and subdirectories. For each directory, Layerglass keeps the most recent time.
- If there's no copy or Layerglass doesn't recognize the schema, it still checks configuration in projects recorded by other tools and directories you open temporarily. Building the project list never queries titles or messages.

## Sessions

### Supported databases

Layerglass currently reads the OpenCode 2.x [default database](https://opencode.ai/docs/troubleshooting/) at `~/.local/share/opencode/opencode.db`. It uses separate copies for the session list and session contents. It doesn't yet support alternate databases specified by environment variables or the older 1.x tables.

Layerglass reads `session_v2`, `session_message` and `session_part` according to the [2.6.7 projection](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/session/projector.ts). It sorts by message order and part number and reads both embedded parts and parts stored in a separate table.

### How turns are split

Layerglass uses the [message type](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/schema/src/session-message.ts) to distinguish user messages, automated messages and subagent messages. For questions, it uses only the [answers saved by the question tool](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/tool/plugin/question.ts). Each `idle` marker separates turns. Layerglass treats additional requests between two idle markers as interjections.

### How much of a command or diff can be restored

Layerglass distinguishes exits, timeouts and interruptions using the [command record](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/schema/src/shell.ts#L25-L26) and the [status the tool returns](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/tool/plugin/shell.ts#L176-L192). Timeouts count as failures and show `timeout` in the title. Layerglass can't recover command output that OpenCode truncated when saving it. File changes come from diffs the tool returns. Layerglass can't reconstruct old lines from a write that records only the new contents.

OpenCode measures [command timeouts](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/tool/plugin/shell.ts#L86-L97) in milliseconds. A command may move to the background when the foreground wait limit expires. Layerglass marks a timeout only if the result explicitly reports one. In the local records we examined, metadata also included truncation flags, search counts, output files, skill names and counts of nested operations. A read limit doesn't tell you how many lines the tool actually read. We found no results for individual hook runs in the message structure.

### Usage and loaded rules

Individual [assistant messages and compaction requests](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/schema/src/session-message.ts#L218-L298) supply usage by group and model, the latest context size, retry counts and whether compaction was automatic or manual. The tokens a compaction request consumes don't tell you how much context remains afterward. Without per-message usage, Layerglass keeps the session total but can't divide it among groups. It shows agent and workspace changes separately.

Version and cost come from the summary columns for each session segment. Following OpenCode's [usage definitions](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/session/usage.ts), Layerglass counts cache writes as ordinary input and includes both visible text and reasoning in total output. It reads the model from `id` and the reasoning effort from `variant` in the model reference. The records didn't confirm the launch entry point, permission mode or Git commit.

Layerglass uses the initial instruction map in the [rule snapshot](https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/core/src/session/instruction-state.ts) to recover the files and contents for `core/instructions` and `core/cwd-instructions`. It can't reconstruct individual files from later notifications that record only paths.

We checked the session, message and part table schemas against a database copy and sampled fields for models, tool results, diffs and rules. See the [fictional samples and refresh tests](../../crates/layerglass-core/tests/sessions/opencode_sessions.rs).

## One-off reviews and edits

The 2.6.7 desktop app bundles `OpenCode.app/Contents/Resources/opencode-cli`. You can check it with `test -x /Applications/OpenCode.app/Contents/Resources/opencode-cli`.

Layerglass can also start a separately installed CLI from an npm package or a version directory.

[`--standalone`](https://opencode.ai/docs/cli/) starts a separate service without connecting to your existing background service. Layerglass uses `OPENCODE_CONFIG_CONTENT` to add the agent and [policies](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/config/plugin/policy.ts) for this run, denying `mcp.use` and `plugin.use`.

Layerglass grants `external_directory` access separately for additional directories. It sets `OPENCODE_CONFIG_DIR` to the selected global configuration directory and preserves providers, models and authentication storage.

Layerglass supports only CLIs that recognize the standalone service option. It never falls back to the shared service.

We configured a simulated local provider, an MCP command and a plugin in a fictional home folder and passed instructions to the real CLI through standard input. During review, the model received only `read`, `grep` and `glob`.

When we forced a write request, the CLI reported that the tool didn't exist. The file stayed unchanged. In edit tests, the tool wrote to `AGENTS.md`, `.opencode/rules/demo.md` and the global `AGENTS.md` without triggering the plugin or MCP markers.

[Removing a worktree](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/tool/plugin/opencode.ts#L218-L237) uses the same `edit` permission as writing files. During edits, the client also makes the worktree removal tool available to the model. OpenCode saves the session in `opencode.db` and keeps `[Layerglass task]` in the first instruction.

With a real account in a fictional project, we ran one review, accepted one suggestion and undid the change. The review left files untouched. Acceptance changed only `AGENTS.md`, which matched the original byte for byte after undo. Global rules stayed unchanged.

In the [event stream](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli/src/run/noninteractive.ts), `tool_use` supplied the path and the final `step_finish` had a `reason` of `stop`. When the simulated provider returned 401, the CLI reported a `provider.auth` error.

If the provider is unreachable, OpenCode's [session error conversion](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/core/src/session/to-session-error.ts#L204-L211) adds `Check the network connection.` after the hostname, followed by the underlying error.

## Differences from the tool

| ID | What OpenCode does | What Layerglass shows |
| --- | --- | --- |
| OC-1 | Matches relative `instructions` from the current directory up to the repository root | Searches only within the selected project directory. Marks unmatched instructions **Unconfirmed**. The personal configuration view has no current directory, so it shows **Unconfirmed** and **Entry point required**. |
| OC-2 | Accepts any local directory or URL in `instructions` and `skills` | Reads only regular directories within the project, global configuration directory and home folder. Marks other locations **Unconfirmed**. Project `instructions` must point to files within the project. Global instructions can't use globs to traverse the entire home folder. |
| OC-3 | Matches instruction patterns against files in `node_modules` and linked directories | Skips `node_modules` and reports an incomplete read when it encounters a linked directory. |
| OC-4 | Retries with a more permissive parser if front matter fails to parse | Marks the item and lower-priority declarations with the same name **Unconfirmed**. |
| OC-5 | Merges remote organization configuration, launch options, `OPENCODE_CONFIG_CONTENT` and `OPENCODE_CLI_CONFIG_CONTENT` | Omits these sources because they aren't in local files. |
| OC-6 | Can receive policies from a connected Console workspace. Integration IDs may come from a remote provider or the runtime. Accounts come from credentials. If [npm can't resolve the plugin source](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/util/src/npm.ts#L71-L89), any plugin deny statement blocks loading. | Checks only local policies, compares provider IDs and skips credentials. Marks patterns matching only some accounts **Unconfirmed** when they could change the outcome. For unresolved sources such as aliases, Git references and URLs, shows the plugin as disabled only if the original text matches a deny statement and no later statement allows plugins. Otherwise the plugin stays **Declared**. |
| OC-7 | The [updater](https://github.com/anomalyco/opencode/blob/v2.6.7/packages/cli/src/services/updater.ts#L198-L205) also reads `update` and `autoupdate` in the global `config.json` first. | Compares only the global `opencode.json` and `opencode.jsonc`. |
| OC-8 | Accepts explicit instruction files with other extensions or no extension | Reads only `.md`, `.mdc`, `.markdown` and `.txt` files. Marks other files **Unconfirmed** and explains that the format is unsupported. |
| OC-9 | Follows links in a project to any location | Reads targets inside the project. Marks entries that lead outside it **Unconfirmed**. |
