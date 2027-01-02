# Antigravity CLI

See how trust, manifests and permissions affect which rules, skills and custom agents load.

## At a glance

| Item | Antigravity CLI |
| --- | --- |
| Rules checked against | [Antigravity CLI 1.6.4](versions.json) |
| Personal configuration | `~/.gemini/antigravity-cli/settings.json` and `~/.gemini/config/` |
| Project configuration | `AGENTS.md`, `GEMINI.md` and `.agents/` at each level from the repository root to the directory you open |
| Session records | `conversation_summaries.db` and `brain/<id>/.system_generated/logs/` under `~/.gemini/antigravity-cli/` |
| Which item takes precedence | For skills, the order is CLI-only directories, your personal directory in the repository, the project, `~/.gemini/config`, `~/.agents/skills` and built-in skills. Rules accumulate. |
| [Differences from the tool](#differences-from-the-tool) | Layerglass can't verify organization policies or shared permission rules. The policy file location and the format of shared permission rules aren't public. |

Antigravity CLI isn't open source. Layerglass bases its rules on the official documentation, the [official settings schema](https://antigravity.google/schemas/v1/settings.json), the [changelog at commit `d7c413c4`](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md) and the `agy-customizations` guide bundled with CLI 1.6.4. Where sources disagree, the newer changelog takes precedence. Layerglass marks items it still can't resolve as **Unconfirmed**.

See [`tools/antigravity`](../../crates/layerglass-core/src/tools/antigravity/mod.rs) for the implementation and [`antigravity/antigravity_rules.rs`](../../crates/layerglass-core/tests/antigravity/antigravity_rules.rs) for the tests.

## Sources and precedence

| Source | Contents |
| --- | --- |
| `~/.gemini/antigravity-cli/settings.json` | Personal settings, permission rules and trusted directories |
| `~/.gemini/antigravity-cli/keybindings.json` | Keyboard shortcuts |
| `~/.gemini/antigravity-cli/skills` and `~/.gemini/skills` | Skills only the CLI reads |
| `~/.gemini/AGENTS.md` and `GEMINI.md` | Personal rules |
| `~/.gemini/config/` | Customizations shared with the app, as shown in the next table |
| `~/.gemini/config/config.json` | Plugin switches |
| `~/.agents/skills` | Skills shared with other tools |
| `AGENTS.md`, `GEMINI.md` and `.agents/` at each level from the repository root to the directory you open | Project customizations |
| `.gemini/config.json` at the repository root | `personal_customization_dir` specifies a directory for each user in the repository |

`~/.gemini/config/` and `.agents/` share the same layout.

| Contents | Location |
| --- | --- |
| Rules | `AGENTS.md`, `GEMINI.md` and `rules/*.md` |
| Skills | `skills/<name>/SKILL.md` and `skills/<package>/<version>/SKILL.md` |
| Agents | `agents/<name>.md` and `agents/<name>/agent.md` |
| Plugins | `plugins/<folder>/` |
| Hooks and MCP servers | `hooks.json` and `mcp_config.json` |
| Manifests | `skills.json`, `rules.json`, `agents.json`, `plugins.json` and `workflows.json` |
| Legacy workflows | `workflows/*.md`, plus `global_workflows/*.md` for personal workflows |

`.agent/`, `_agents/` and `_agent/` are aliases for `.agents/`. The CLI doesn't search below the directory you open. Outside a repository, it checks only that directory.

Sources · [Discovery locations](https://antigravity.google/docs/customization-discovery/) · [Settings file](https://antigravity.google/docs/settings/)

## Settings and keyboard shortcuts

- The CLI reads `settings.json` from the personal configuration directory. For objects with fixed keys, Layerglass shows each key by its full path. It keeps each list on one row and lists entries in `customModelsConfig.customModels` by model name.

  Empty objects, boolean values of `statusLine` and `title` and objects of the wrong type stay under the original key. Layerglass hides `$schema` and marks unknown keys as **Declared**.
- Layerglass assumes you choose to continue after a startup error for this launch only. A type or value error resets the entire affected top-level setting to its default. Layerglass marks the offending field as **Invalid** and the other valid fields in that group as **Disabled**. The CLI reads other top-level settings as usual.

  We checked this behavior with CLI 1.6.4 against [270 fictional configurations](../../crates/layerglass-core/tests/native_checks/antigravity.json), one at a time. Entries in `usageIndicators` must be unique. The sandbox proxy requires the address and certificate as a pair, and the username and password as a pair. If either pair is incomplete, the CLI ignores all of `sandboxProxy`.
- The CLI parses string rules in `permissions` individually and skips only those it doesn't recognize. Deny takes precedence over ask, and ask over allow. In strict mode, allow rules can't bypass confirmation. The CLI merges personal, project and shared permissions, giving project permissions precedence. See AG-3 for the undocumented storage format.
- When present, `voice` replaces all of `live`. Setting `enabled` to `false` for the status line or title disables the corresponding script. A custom title command takes precedence over `terminalTitle` even when paused.

  The official settings schema omits `terminalTitle` and `showHeadlessSessions`. In tests with 1.6.4, the title setting took a list of values drawn from `status`, `session` and `project`. The setting for showing headless sessions was a switch.
- If the color scheme names a theme that isn't built in, the CLI looks for a custom theme in `~/.gemini/antigravity-cli/themes/` and falls back to the default colors if it can't find one. Layerglass doesn't read theme files and marks the setting as **Unconfirmed**.
- Light and dark themes apply only to the adaptive color scheme. `vimInsertFirst` applies only in Vim mode. Copying on selection requires the alternate screen. Clearing scrollback on redraw applies only in inline mode. The sandbox proxy requires the terminal sandbox. Whether automatic mode can enable the sandbox depends on the runtime environment.
- Custom models load only if `modelProvider` is `gemini` and `GEMINI_API_KEY` is set. Layerglass doesn't read the key, so it marks custom models as **Unconfirmed** when the provider matches.

  Each model needs a `modelName` in the form `gemini-api://<base_url>/models/<model>`.
- The account stores `enableTelemetry`. If you put `hooks`, `mcpServers` or `enableTelemetry` in personal settings, Layerglass marks them as **Not read** under **Settings**.
- `keybindings.json` overrides the default keys for each action. An empty list disables the action, except for `cli.enter`, `cli.escape` and `cli.exit`, which can't be disabled. The CLI doesn't support the Meta, Hyper or Super modifiers. An invalid binding affects only its action.

Sources · [CLI settings](https://antigravity.google/docs/settings/) · [CLI reference](https://antigravity.google/docs/cli/reference/) · [Settings schema](https://antigravity.google/schemas/v1/settings.json) · [Titles and headless sessions](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L9-L10) · [Keyboard shortcuts](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L42) · [Permission precedence](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L2110)

## Instructions and rules

Open the [context panel](https://antigravity.google/docs/cli/commands/context/?tab=cli) with `/context`. **System files** lists the paths of automatically discovered `GEMINI.md` files and rules. You can run legacy [workflows](https://antigravity.google/docs/migration/workflows-to-skills/) with `/<filename>`, and the model can discover them too. **Workflows** shows only total usage, so you can't check individual workflows there.

- Rules accumulate even when they have the same name. Standalone `AGENTS.md` and `GEMINI.md` files in a directory and files with those names directly in `.agents/` or under a plugin's `rules/` always take effect without needing front matter.
- For every file in the project's `.agents/rules/`, including `AGENTS.md` and `GEMINI.md`, the CLI checks the front matter. The `trigger` must be `always_on`, `model_decision`, `glob` or `manual`.

  If the trigger is missing or invalid, the rule doesn't load. A `glob` trigger requires a pattern in `globs` or the singular `glob`.
- A `manual` rule loads only when you mention it with `@`. The CLI doesn't support rule mentions, so Layerglass marks the rule as **No effect**.
- Prefix a Markdown link with `@`, as in <code>@[Style guide]&#40;docs/style.md&#41;</code>, to insert the target file's body in place of the link. The CLI strips the YAML front matter first.

  Relative paths start in the directory containing the current rule. Each reference to the same file counts separately. Neither `@<filename>` nor an ordinary Markdown link inserts the file body.
- Project rules can't include files outside the workspace through `..`, the home folder, absolute paths or symbolic links that lead outside it. Personal rules can use `~/` to reference files in the home folder. Layerglass reads only files within the scope you've authorized. If it can't read a file safely or a reference is missing, it marks the rule as **Unconfirmed** with the reason **Incomplete source**.
- If an expanded rule exceeds 24,000 bytes, the CLI keeps only the beginning.

Sources · [Rules](https://antigravity.google/docs/rules/) · [Project reference limits](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L340) · [Symbolic link limits](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L23) · [Validation requirements](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L1271)

## Skills and agents

- Run a [skill](https://antigravity.google/docs/skills/?tab=cli) with `/<name>`. Setting `disable-slash-command: true` disables the manual command. The model can still discover the skill automatically.
- For an [agent](https://antigravity.google/docs/subagents/?tab=cli), `mainAgent` determines whether you can select it as the main agent with `/agents`. The `subagent` switch determines whether the model can delegate tasks to it. Both are on by default.
- For duplicate names, `~/.gemini/antigravity-cli/skills` and `~/.gemini/skills` take precedence. Next come your personal directory in the repository, the project, `~/.gemini/config`, `~/.agents/skills` and finally built-in items. Within a scope, standard directories take precedence over manifest entries.
- The order among directory levels within a scope isn't public. Layerglass marks all items with the same name at those levels as **Unconfirmed**.
- A skill requires a `description`. If you omit its name, the CLI uses the directory name. Agents require both `name` and `description` and can't use a built-in agent's name.
- The CLI uses only one version of a skill package. It chooses `stable` if available, otherwise the highest version number.
- Skills and rules in personal directories can be symbolic links. In a project, the CLI loads a linked skill only if the target is in the same project.

Sources · [Name precedence](https://antigravity.google/docs/customization-discovery/) · [Skills](https://antigravity.google/docs/skills/) · [Agents](https://antigravity.google/docs/subagents/) · [Skill packages](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L717) · [Symbolic links](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L217) · Skills that `agy acp` in CLI 1.6.4 lists for links inside and outside a project

## Manifests

- For skill, agent and plugin manifests, Layerglass distinguishes items with the same name by path in the list and shows each field in the details pane. For rule and workflow manifests, it shows each entry's full value, including the path.
- Each item in `entries` specifies a directory or a single item. The CLI searches only one level deep in a directory. List deeper items in `include_only`. Use `inherits` to reference another manifest with the same name.
- `include_only` and `exclude` match names or relative paths literally. They don't support wildcards.
- A top-level `exclude` applies to all sources except the two CLI-only skill directories.
- The CLI resolves relative paths in project manifests from the directory containing `.agents` first. If the target doesn't exist there, it tries the repository root. Personal manifests resolve paths from `~/.gemini/config` and require an absolute path or a path starting with `~` for `inherits`.
- If a location in a manifest doesn't exist yet, Layerglass marks it as **Unconfirmed** and refreshes automatically when you create it.

Sources · [Manifests](https://antigravity.google/docs/customization-discovery/) · [One-level search](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L1477) · [Manifests in parent directories](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L1413)

## Hooks and MCP

- Layerglass shows one row per action in `hooks.json`, keeping the hook name, event and matching condition. It still lists a hook name even if none of its actions can run. Hooks from all files run.

  Put handlers for `PreToolUse` and `PostToolUse` in the group's `hooks` list. List handlers for other events directly.
- Define an MCP server with `command` or `serverUrl`. You can also use `url` for the server address. The default transport is stdio for a command and Streamable HTTP for a URL.

  Set `disabled: true` to disable a server. The CLI creates an empty `mcp_config.json` on first launch. An empty file is valid and means there are no servers.

  The CLI no longer supports `httpUrl` or `sseUrl`.
- [Portable plugins](https://antigravity.google/docs/build-plugins/) read connection details from `mcp.json` and merge in Antigravity settings from `com.google.antigravity/mcp_config.json` by the server's original name. Setting `disabled: true` disables the corresponding server. The CLI ignores servers listed only in the Antigravity configuration.
- If a personal server and a project server share a name, the one already running keeps the name. Layerglass marks both as **Unconfirmed**.

Sources · [Hooks](https://antigravity.google/docs/hooks/) · [MCP](https://antigravity.google/docs/mcp/) · [Settings](https://antigravity.google/docs/settings/) · [Settings schema](https://antigravity.google/schemas/v1/settings.json)

## Plugins

- The CLI looks for `.antigravity-plugin/plugin.json`, `plugin.json` and `.gemini-plugin/plugin.json` in that order. It uses only the first manifest it finds. It looks for components relative to the plugin root even when the manifest is in one of the two dedicated directories.
- When `$schema` in `plugin.json` points to `agent-plugins.org`, the CLI accepts only 1.0.0 and [1.1.0](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L194).

  The specification versions in `mcp.json` and `hooks.json` must match the manifest. Hook support starts with 1.1.0. An unsupported or mismatched version prevents the entire package from loading.
- To decide whether a plugin is enabled, the CLI checks `plugins.<folder>.enabled` in `config.json` first. If there's no entry, it checks `disabled` in the manifest. Plugins whose MCP servers require you to supply variables stay disabled until you enable them.
- The CLI looks for plugin skills in the `skills` field of `plugin.json`, then in `skills.json` at the plugin root and finally in the default `skills/` directory. The first match for a name wins. The CLI ignores a manifest's own `skills` field if the manifest uses the Agent Plugins format.
- The `skills` field in `plugin.json` takes a path or a list of paths relative to the plugin root. Each path can point to `SKILL.md`, a directory containing that file or a directory of such directories.

  If a directory has its own `SKILL.md`, only that skill counts. If a path points directly to a missing `SKILL.md`, the entry loads no skills. Paths and symbolic links must stay inside the plugin directory.
- In the default `skills/` directory, the CLI reads both the top-level `SKILL.md` and the `SKILL.md` in each subdirectory. Plugins don't support versioned skill packages. If `skills` points to a directory containing several versions, each version loads as a separate skill.
- The `skills.json`, `rules.json` and `agents.json` files at the plugin root use the manifest format described above. They add or exclude only that plugin's own items.

  All relative paths start at the plugin root. The `inherits` field also accepts relative paths, with no restriction on the filename. If several plugins reference the same manifest, each expands it separately.
- Agents and skills listed in manifests take precedence over items with the same name in the default directories. A file found through multiple sources or symbolic links counts only once.
- A plugin's skills, agents, rules, hooks and MCP servers load only when the plugin is enabled. Skills appear as `<plugin>:<skill>` and servers as `<plugin>_<server>`.

Sources · [Plugins](https://antigravity.google/docs/plugins/) · [Plugin manifests](https://antigravity.google/docs/build-plugins/) · [Single-skill directories](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L1221) · [Manifests inside plugins](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L1340) · Counts from `agy plugin validate` for each format in CLI 1.6.4 · [Switch locations](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L1885)

## Projects and trust

The first time you run `agy` in a directory, you must trust it before the CLI starts. If you decline, the CLI won't start. It records trusted directories in `trustedWorkspaces`.

Layerglass lists each local project in the trust records that still exists and marks it as **Trusted**. A trust record alone doesn't show whether you've used a project. If any entry isn't a string, the CLI treats the entire trust list as empty. If Layerglass can't read the settings file, it marks project items as **Unconfirmed** and points to that file.

If neither the directory you open nor any of its parents appears on the list, Layerglass marks project items as **Unconfirmed** with the reason **Trust required**.

Sources · [Settings](https://antigravity.google/docs/settings/) · [Trust check at startup](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L318)

## Sessions

Layerglass uses the [official tool parameters](https://antigravity.google/docs/hooks/) to show action descriptions, daemon flags, explicit MCP server names and subagent types. `WaitMsBeforeAsync` specifies how long to wait before switching to asynchronous execution. It can't serve as a command timeout.

Layerglass can't reliably extract a server name from a tool name containing underscores. For older samples, it interprets `Role` as the subagent's name and `Cwd` as the working directory. Both interpretations are inferences. Usage from planning records counts toward both the group and the model.

The official documentation describes how hooks run. We found no basis for reconstructing the result of each run from JSONL.

Layerglass reads titles, workspaces and parent sessions from a copy of `~/.gemini/antigravity-cli/conversation_summaries.db`.

It accepts only local file URIs. Following the [official hooks guide](https://antigravity.google/docs/hooks/), it reads logs from `brain/<id>/.system_generated/logs/`. It looks for `transcript_full.jsonl` first and falls back to `transcript.jsonl`, which may be truncated.

If the CLI creates the full log after you open a session, refreshing still reads the original file. Layerglass can select the full log only after it lists sessions again. The list uses only the summary database to associate sessions with workspaces. Layerglass resumes reading the body at the last byte offset. When the summary database changes, it rechecks the ID and working directory before opening or refreshing a session. Without a summary that links a log to a workspace, Layerglass can't assign the log to a project.

The CLI's source code isn't public. Layerglass identifies user requests, replies, reasoning, models, tools, failures and interruptions based on the [changelog at a pinned revision](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L576), a [sample log format](https://github.com/tether-org-ai/tether-ai/blob/007f6822d4cdab3cc83d795f48a737cb612c16bd/docs/formats/antigravity.md) and [sample action steps](https://github.com/DevXDojo/Opsnook/blob/ba9fed4bf0c470ae2ac29094a542482723967d80/docs/sessions_status_logic/antigravity-cli.md).

Logs lack stable tool call IDs, so Layerglass pairs calls and results by tool name and call order. It assumes the next user input after a question completes is the answer. It also assumes that a history summary indicates compaction and that input token counts include cache reads. We can't confirm the order of results from parallel calls or how the CLI counts cache reads.

Layerglass reads exit codes only from explicit status lines and reconstructs edit diffs only from arguments with both old and new text. It groups subagents by parent session but can't reliably match them to individual calls. We haven't confirmed the entry point, reasoning effort, permission mode, Git information, cost or text of loaded rules.

We checked the summary table and its fields against a database copy. [Fictional fixtures](../../crates/layerglass-core/tests/sessions/antigravity_sessions.rs) cover log events. We haven't verified those events against real sessions.

## One-off reviews and edits

We checked CLI 1.6.4 in an offline virtual machine. In a fictional home folder, we [set `modelProvider` to `gemini`](https://antigravity.google/docs/cli/reference/) and used a fake key and a simulated local Gemini service. This avoided the need for a Google account and kept the sign-in page from opening. We haven't tested with a real account yet.

- The model received the full review prompt, and Layerglass read suggestions from `result.structured_output`. Files were unchanged after the review. The CLI denied forced requests from the model to write files, run commands or write outside the workspace.
- Accepting a suggestion changed the project's `AGENTS.md`. Undo restored it byte for byte. The first prompt includes `[Layerglass task]`. Sessions the tool keeps with that marker don't appear in the list.
- When signed out, the CLI explained the problem within seconds without opening a browser. It reported an invalid key immediately. When the provider rate-limited requests, the CLI retried for about two minutes before failing.

Layerglass sends the prompt as one `user` message through standard input in the [headless command format](https://antigravity.google/docs/cli/headless/). The default automatic mode may allow workspace edits without asking. For this run, Layerglass uses `--settings` to set `toolPermission: request-review`, `allowNonWorkspaceAccess: false` and a [permission](https://antigravity.google/docs/permissions/) deny list. It leaves the model and provider unchanged.

Both reviews and edits deny commands, web requests and MCP calls. Reviews also deny file writes. Layerglass uses `--add-dir` for additional workspaces. To sign in, run `agy login`.

**The CLI has no flag to disable personal hooks and MCP servers.** In tests, user-configured hooks ran and MCP servers started. For MCP servers, the permissions blocked only calls to the tools they provide.

## Differences from the tool

| ID | What Antigravity CLI does | What Layerglass shows |
| --- | --- | --- |
| AG-1 | `--settings`, `--add-dir` and other launch options can change settings and working directories | Uses configuration files and the directory you open |
| AG-2 | Organizations can restrict plugins, MCP and permissions through the admin console or `admin_settings.json` | Skips the file because its location isn't public |
| AG-3 | Permissions also include shared rules and project rules in `~/.gemini/config/projects/` | Lists only key names in `config.json` because the format isn't public |
| AG-4 | The official documentation allows project `skills.json` and `plugins.json` files to reference directories outside the repository. The changelog says the CLI skips them. | Marks them as **Unconfirmed** and doesn't read them |
| AG-5 | Only the app documentation explains whether subdirectories inherit trust from a parent | Applies the same rule to the CLI |
| AG-6 | The official documentation doesn't say whether the CLI expands references inside a referenced file | Reads only direct references and marks the rule as **Unconfirmed** if it finds a nested reference |
| AG-7 | Skills, agents, workflows and MCP tools share a limit of 20,000 tokens. Rules have a separate limit of 20,000 tokens. Beyond the limit, the CLI keeps only names. | Doesn't count tokens |
| AG-8 | Plugins that follow the cross-tool specification use a different `hooks.json` format | Lists the file and indicates that Layerglass hasn't checked the loading conditions |
| AG-10 | Includes built-in skills, agents and plugins | Omits them because they aren't in the user's configuration |
| AG-11 | Enables only one plugin of a given name | Marks all matches as **Unconfirmed** because the selection rule isn't public |
| AG-12 | [Rejects misspelled key names](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L2123) | The full list of valid key names isn't public. To avoid flagging valid keys, Layerglass currently shows even misspelled names as **Selected**. |
| AG-13 | [Plugins that require review](https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md#L103) stay disabled until reviewed | The location of the review status isn't public. Layerglass can't tell whether a plugin is awaiting review and may show it as **Selected**. |
| AG-14 | Loads a plugin's `skills/SKILL.md`. The official documentation doesn't say whether this also applies to personal and project skill directories. | Lists only skills in subdirectories for personal and project skills |
| AG-15 | When a manifest lists the home folder `~` in `entries`, the CLI searches the first level of that folder | Marks the entry as **Unconfirmed** and doesn't scan the home folder or its parents |
