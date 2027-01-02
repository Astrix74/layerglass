# Kimi Code

See where the project list comes from, how skills and agents load and how administrator policies affect personal settings.

## At a glance

| Item | Kimi Code |
| --- | --- |
| Rules checked against | [Kimi Code 2.11.0](versions.json) |
| Personal configuration | `~/.kimi-code/config.toml` |
| Project configuration | `.kimi-code/local.toml` and `.mcp.json` at the repository root and `.kimi-code/mcp.json` in the current directory. Projects have no separate `config.toml`. |
| Session records | `state.json` and `agents/*/wire.jsonl` under `~/.kimi-code/sessions/<project>/<session>/` |
| Which item takes precedence | Administrator settings take precedence. For skills, the order is managed plugins, the project, personal skills, additional directories and installed plugins. For agents, additional directories come before personal agents. |
| [Differences from the tool](#differences-from-the-tool) | Launch options can change the model and permissions. Local session samples cover only initialization. We checked other events with fixtures based on the source code. |

The rules follow the public source code at the [tagged commit `5ee2c92e`](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/apps/kimi-code/package.json).

See [`tools/kimi`](../../crates/layerglass-core/src/tools/kimi/mod.rs) for the implementation and [`kimi/kimi_rules.rs`](../../crates/layerglass-core/tests/kimi/kimi_rules.rs) for the tests.

## Sources and precedence

| Source | Contents |
| --- | --- |
| `~/.kimi-code/config.toml` | Personal settings, providers, models, permissions, hooks, skill switches and additional directories |
| `~/.kimi-code/tui.toml` | Terminal interface preferences |
| `~/.kimi-code/SYSTEM.md` | Replacement for the default system prompt |
| `~/.kimi-code/AGENTS.md` and `~/.agents/AGENTS.md` | Personal and shared instructions |
| `~/.kimi-code/skills` and `agents`, plus `~/.agents/skills` and `agents` | Personal skills and agents |
| `~/.kimi-code/mcp.json` | Personal MCP servers |
| `~/.kimi-code/plugins/installed.json` | Installed plugins and switches for plugins and individual servers |
| `~/.kimi-code/plugins/managed/` | Plugin copies containing skills, agents, commands, hooks, servers and system prompts |
| `~/.kimi-code/plugins/availability.json` | Client and operating system restrictions cached locally by the plugin marketplace |
| `~/.kimi-code/workspace-trust/` | Project trust records. Layerglass shows only the current project's record. |
| `.kimi-code/skills` and `agents`, plus `.agents/skills` and `agents` at the repository root | Project skills and agents |
| `.mcp.json` at the repository root and `.kimi-code/mcp.json` in the current directory | Project MCP servers |
| `.kimi-code/local.toml` at the repository root | Legacy additional directories and project permission rules |
| `.kimi-code/AGENTS.md` and `AGENTS.md` at each level from the repository root to the current directory | Project instructions |
| `/Library/Application Support/Kimi/Code/` | Administrator-provided `config.toml`, `config.d/*.toml`, `policy.toml`, `AGENTS.md`, `rules/*.md`, `mcp.json` and `plugins/` |

The repository root is the nearest Git repository root or, outside a repository, the current directory. Projects have no separate `config.toml`.

Sources · [Data locations](https://moonshotai.github.io/kimi-code/en/configuration/data-locations) · [Skill sources](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/skillRoots.ts) · [Agent sources](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectAgentProfileLoader/internal/agentRoots.ts) · [local.toml](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/persistence/backends/node-fs/projectLocalConfigService.ts)

## Settings

- Kimi checks each registered section of the personal configuration separately. One error invalidates the entire section. Other sections still apply. Layerglass marks the error as **Invalid declaration** and explains how it affects other items in the section.
- You can write keys in `config.toml` with underscores or in camel case, as in `default_model` or `defaultModel`. Layerglass always shows the first form. For tables with fixed keys, it lists each item by its full path, such as `services.moonshot_search.base_url`.

  Layerglass lists tables with custom names by name and keeps each list in a single item. For keys with no official evidence, it shows only where you declared them.
- When a provider specifies `registry`, Kimi uses the credentials from the registry and ignores the copy of the key stored for that provider. If an API key, an environment variable for the key or OAuth settings conflict, Layerglass flags the affected named entry. Environment variable values need confirmation at runtime.
- Permission rules must be tables, as in `deny = [{ tool = "Bash", match = "rm *" }]`. A plain string such as `"Bash(rm *)"` invalidates the entire `permission` section.
- Define hooks with `[[hooks]]`. If one hook in the personal configuration is invalid, none of the hooks in that file run. When Kimi is idle, you can use the [built-in `/update-config` skill](https://moonshotai.github.io/kimi-code/en/reference/slash-commands.html#built-in-skill-commands). Explicitly ask it to [only explain](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/builtin/update-config.md#L49-L56) the hooks in `config.toml`.

  This skill can also edit your configuration. When [a hook fails](https://moonshotai.github.io/kimi-code/en/customization/hooks.html#return-values), the CLI warns you the first time in a session and only logs subsequent failures.
- `background` is the old name for `task`. For fields with the same name, `task` takes precedence. Kimi no longer reads `max_retries_per_step` or `max_steps_per_run` under `loop_control`.
- `model_overrides.thinking_keep` takes precedence over `thinking.keep`. Experimental features use separate values from `experimental.cli` and `experimental.desktop`. The legacy `experimental` switches fill in missing values. If the result depends on the entry point, Layerglass marks it as **Unconfirmed**.
- If `tui.toml` fails format validation, all terminal preferences revert to their defaults. The number of lines per scroll wheel step, follow-up behavior and session display options can fall back individually. Kimi ignores notification conditions when notifications are off. A custom status line command takes precedence over the list of items. Automatic session titles require both the main configuration and the terminal preferences to allow them. For rating prompts, the main configuration takes precedence.
- In `local.toml`, `workspace.additional_dir` applies only to implicit workspaces. If this field has the wrong format, Kimi ignores the entire file for that workspace.

  A `managed` workspace ignores this legacy field but still checks `permission.rules`. An error in a permission rule affects only that group of rules. Layerglass marks other main configuration keys in the project file as **Not read**.

Sources · [Provider credentials](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/account/src/provider-credential.ts#L19-L81) · [Terminal preferences](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/apps/kimi-code/src/tui/config.ts#L231-L272) · [Experimental switches](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/flag/experimentalConfig.ts#L28-L59) · [Project permission rules](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/permissionRules/projectPermissionRulesService.ts#L65-L74) · [Configuration guide](https://moonshotai.github.io/kimi-code/en/configuration/config-files) · [Reading and validation](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/config/configService.ts) · [Key conversion](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/config/toml.ts) · [Permission rules](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/permissionRules/permissionConfig.ts) · [Hooks](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/externalHooks/hookConfig.ts)

## Administrator policies

- The administrator's `config.toml` and `config.d/*.toml` take precedence over personal configuration. Kimi sorts fragments by filename and validates the configuration only after merging it. It merges tables by field and uses the last array, except for hooks and `permission.rules`, whose arrays it concatenates in order.

  Administrator and personal permission rules both apply. Entries with the same name in `secondary_model.models` replace earlier entries in full.
- `policy.toml` restricts which models, permission modes, hooks, servers and plugins you can use. The `allow_managed_rules_only` setting filters out only allow rules from outside the administrator's configuration. Deny and ask rules still apply. Restricted items point to the policy file. Unknown keys don't block startup.
- The system administrator must own the directories and files. No one else may write to them, and they can't be symbolic links. Kimi skips files that fail these checks.
- A syntax error in a trusted TOML file, an invalid registered section after merging, an invalid policy field or an MCP format error prevents startup. A managed plugin also blocks startup if its manifest is missing, its ID is a duplicate or its manifest format or path is invalid.

  Each inline plugin prompt and each prompt file has a limit of 32 KiB. Administrator instructions, including headings, separators and plugin prompts, have a combined limit of 64 KiB. Layerglass flags the offending items and marks other items that would have taken effect as disabled. The details point to the source of the error.

Sources · [Validation and instruction limits](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPolicyService.ts#L309-L438) · [Managed plugin checks](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPlugins.ts#L108-L331) · [Administrator guide](https://moonshotai.github.io/kimi-code/en/configuration/managed-policy) · [Reading and trust checks](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPolicyService.ts) · [Policy schema](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/policySchema.ts)

## Instructions

Kimi appends instructions without overriding earlier ones. It starts with `~/.kimi-code/AGENTS.md` and `~/.agents/AGENTS.md`, then works down from the repository root to the current directory. At each level it reads `.kimi-code/AGENTS.md` before `AGENTS.md`. Administrator instructions come last.

If `AGENTS.md` is missing or empty, Kimi falls back to `agents.md`.

Sources · [Instructions guide](https://moonshotai.github.io/kimi-code/en/customization/agents.html#instruction-files) · [Lookup and concatenation](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/profile/context.ts)

## Skills and agents

| Kind | Location | Name | Precedence for duplicate names |
| --- | --- | --- | --- |
| Skill | `SKILL.md` at any directory level and `*.md` directly in the skills directory, including files whose names start with a dot | Case-insensitive `name` in the front matter. Top-level files can omit it and use the filename. | Managed plugins, project, personal, `extra_skill_dirs` and installed plugins |
| Agent | `*.md` in the `agents` directory and its subdirectories | `name` in the front matter or the filename. Only lowercase letters, digits and hyphens are valid. | Managed plugins, project, `extra_agent_dirs`, personal and installed plugins |

- Within each level, Kimi checks `.kimi-code` before `.agents` and keeps only the first match. For project skills, it keeps one copy per workspace. If a directory contains both `lint/SKILL.md` and `lint.md`, Kimi reads only the former.
- A `SKILL.md` file requires `name` and `description`. The only valid values for `type` are `prompt`, `inline`, `flow` and `reference`. Agents require a `description` and body text.
- To run a skill manually, enter [`/skill:<name>`](https://moonshotai.github.io/kimi-code/en/customization/skills.html). A `flow` skill runs only on manual invocation. A `reference` skill has no manual command and doesn't appear in the [list of skills the model can call](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/registry.ts#L183-L207). Setting `disableModelInvocation: true` disables automatic invocation. Kimi also accepts `disable-model-invocation` and `disable_model_invocation`. The [last value specified](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/parser.ts#L124-L129) wins.
- Use [`kimi --agent <name>`](https://moonshotai.github.io/kimi-code/en/customization/agents.html#selecting-the-main-agent) to select the main agent for a new session. If the name doesn't exist, Kimi lists the available agents. Whether another agent can delegate a task to it depends on the caller's `subagents` list.
- By default, Kimi skips subdirectories inside a skill directory. Set `has-sub-skill: true` to load the skills inside them too. [Enter `/<parent-skill>.<subskill>` to run one manually](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/apps/kimi-code/src/tui/commands/skills.ts#L43-L65). Kimi doesn't list subskills separately for the model.
- Use `name` or `path` in `[[skills.config]]` to enable or disable skills. Later entries take precedence. If you disable a project skill, Kimi looks for the next enabled workspace skill with the same name before checking lower levels. The `path` must be absolute. Kimi doesn't expand `~`.
- If your agent is named `agent`, `coder`, `explore` or `plan`, it replaces the built-in agent of the same name only if you set `override: true`.
- Layerglass lists each path in `extra_skill_dirs` and `extra_agent_dirs` as written under **Skills** and **Agents**. The `skills.config` switches appear under **Settings**. Kimi resolves relative skill directories from each workspace's repository root, starting with the main workspace and then the additional workspaces. It resolves relative agent directories only from the main repository root.
- `/add-dir` writes additional directories to the project's `additional_dirs` in `projects.json`. Kimi checks the main project first, then `workspace.additional_dir` in the implicit workspace's `local.toml` and finally `additional_dirs` in the recorded order. A `managed` workspace skips the legacy field.
- For each additional directory, Kimi checks `.kimi-code/skills` and then `.agents/skills` at that directory's own repository root. It reads each skill directory only once. The first skill with a given name wins. Additional directories don't supply project instructions, agents or MCP configuration.
- Skills and agents can both be symbolic links.

Sources · [Project-local configuration](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/docs/en/configuration/config-files.md#project-local-configuration) · [Merge order for additional directories](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectDirs/projectDirsService.ts#L125-L135) · [Project skills](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/projectSkills.ts#L88-L103) · [Project skill directories](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/skillRoots.ts#L41-L65) · [Top-level files](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/fileSkillDiscovery.ts#L99-L124) · [Skills guide](https://moonshotai.github.io/kimi-code/en/customization/skills) · [Skill scan](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/fileSkillDiscovery.ts) · [Skill front matter](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/parser.ts) · [Skill switches](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/skill/catalog/skillDisablePolicy.ts) · [Agent scan](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectAgentProfileLoader/internal/agentFileDiscovery.ts) · [Agent front matter](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectAgentProfileLoader/internal/agentFile.ts) · [Agents with the same name](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/session/sessionAgentProfileCatalog/sessionAgentProfileCatalogService.ts)

## MCP

- Define servers under `mcpServers`. Empty files and files containing only whitespace declare no servers. From lowest to highest precedence, the sources are installed plugins, personal configuration, `.mcp.json` at the repository root, `.kimi-code/mcp.json` in the current directory, managed plugins and the administrator's `mcp.json`.
- With only `command`, the connection [defaults to stdio](https://moonshotai.github.io/kimi-code/en/customization/mcp.html). With only `url`, it defaults to HTTP. For SSE, set `transport` explicitly.
- An entry that sets any combination of `enabled`, `deferred`, `enabledTools` and `disabledTools` and no other fields adjusts the lower-level connection with the same name. Omitted fields keep their lower-level values.
- Kimi loads personal and project files together. If any of them has a syntax error or an invalid entry, no servers from those files or plugins load. Kimi loads the administrator's file separately.

Sources · [Empty files](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/mcp/app/mcpConfig/mcpJsonFile.ts#L60-L80) · [MCP guide](https://moonshotai.github.io/kimi-code/en/customization/mcp) · [Reading and merging](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/mcp/app/mcpConfig/configLoader.ts) · [Project files](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectMcpConfig/projectMcpConfigService.ts) · [Entry schema](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/mcpCore/config-schema.ts)

## Plugins

Kimi looks for the manifest in `kimi.plugin.json` in the plugin directory. If that file is missing, it uses `.kimi-plugin/plugin.json`.

| Component | Manifest fields | Name |
| --- | --- | --- |
| Skills | Directories in `skills`, including each directory's own `SKILL.md`. If you omit the field, Kimi uses `SKILL.md` at the plugin root. | `<plugin>:<skill>` |
| Agents | Directories in `agents` or, if omitted, `agents/` | No plugin ID prefix |
| Commands | Directories and `.md` files in `commands` | [Enter `/<plugin>:<command>`](https://moonshotai.github.io/kimi-code/en/customization/plugins.html) or `/<plugin>:<folder>/<command>` for a subdirectory. Kimi sorts by the command name derived from the path. If front matter renames commands to the same name, only the first runs. |
| Hooks | `hooks` | Event name |
| MCP servers | `mcpServers` | `plugin-<plugin>:<server>`. Use this name in configuration files to adjust the server. |
| System prompts | `systemPrompt` and `systemPromptPath` | Field name or filename |

- For installation records with the same ID, Kimi uses the [last record it can read](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manager.ts#L529-L551). If `enabled` is missing, the plugin stays disabled. Kimi uses none of a plugin's contents if the installation record disables it, administrator policy disallows it or the manifest is invalid.
- Manifest paths must start with `./` and stay inside the plugin directory. An error in `skills` or `agents` prevents the entire plugin from loading. An invalid hook or server affects only that item.
- For marketplace plugins, Kimi first matches the marketplace source and catalog ID against the local cache. For installations of unknown origin, the package source must also match. If several records still match and Kimi can't distinguish them, it disables the plugin. Cache restrictions don't apply to custom plugins or plugins without a match. An operating system mismatch disables the plugin. If only client support differs and Layerglass can't identify the entry point, it marks the plugin as **Unconfirmed**.
- A managed plugin takes precedence over an installed plugin with the same ID. If even one file in the managed plugin's directory fails the ownership or permission checks, Kimi skips the entire plugin.
- If you replace the default system prompt with `SYSTEM.md`, include `${plugin_sections}` or `${base_prompt}` to retain plugin prompts.
- After you remove a plugin, Layerglass marks any copies left on disk as **Not read**.

Sources · [Plugins guide](https://moonshotai.github.io/kimi-code/en/customization/plugins) · [Manifest](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manifest.ts) · [Installation and activation](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/manager.ts) · [Marketplace compatibility cache](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/availability.ts#L195-L236) · [Clients and operating systems](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/plugin/app/marketplace.ts#L30-L48) · [Managed plugins](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPlugins.ts)

## Project list

Layerglass reads `projects.json` in the personal configuration directory. For each entry in `projects`, it reads `root` and `last_opened_at`, skipping IDs in `deleted_project_ids`.

Only when the project file is missing does Layerglass fall back to `workspaces` and `deleted_workspace_ids` in `workspaces.json`.

These records supply project locations and the time you last opened each project. They don't appear as configuration sources.

Sources · [Project records and migration from the legacy format](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/project/fileProjectPersistence.ts#L140-L318)

## Projects and trust

The first time you start Kimi in a directory, it asks whether you trust that directory. Without a trust record, Kimi skips project MCP files and ignores permission rules in `local.toml`. Project instructions, skills and agents still apply.

Trust applies to the directory where you start Kimi. Trusting the repository root doesn't cover its subdirectories. To turn off this check, set `[workspace] require_trust = false` in the personal configuration.

Sources · [Trust records](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectTrust/projectTrustStore.ts)

## Sessions

In the supplied record format, `envelope.payload` can wrap display events. Layerglass merges tool messages and display events by call ID. It uses parent call IDs and task IDs to match [background tasks](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/features/task/agent/types.ts) to commands and fill in start and end times, time limits, exit codes and whether a command timed out. Bash inputs specify time limits in seconds and tasks in milliseconds. A success message alone doesn't establish the exit code.

[Per-step usage and retry events](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/loop/turnEvents.ts#L94-L135) provide the context size of the latest request and the number of the failed attempt. When `usage.record` and `turn.step.completed` have identical values in the same turn, Layerglass counts them once. This is an inference.

Layerglass lists subagent usage separately. When a session event shows that Kimi has discovered a server's tools, Layerglass removes that server from the list of failed connections. [Hook records](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/contextMemory/types.ts#L99-L103) identify only the event and whether the hook blocked it. They omit the command, duration and exit code.

Layerglass reads `sessions/<project>/<session>/state.json` and `agents/*/wire.jsonl` from the [documented session directory](https://moonshotai.github.io/kimi-code/en/guides/sessions).

The state file supplies the project, title and client. When opening a session or resuming a read, Layerglass rechecks the ID and working directory in the state file. Subagent IDs apply only within the current session segment. Layerglass counts [input and appended messages](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/wire/turnInput.ts) only once. It uses the [message origin](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/contextMemory/types.ts) to distinguish user messages, agent messages and automatic reminders. Answers and rejection feedback in interaction records count as user messages.

Configuration and permission events supply the model, reasoning effort and permissions. Cache writes count as ordinary input.

Layerglass pairs [tool messages](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/human/message.ts) by call ID. It shows an exit code for [Bash](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/agent/tools/os/bash/bashTool.ts) only when the record gives an explicit exit status. It shows edits as individual replacements. Whole-file writes contain only the new text, so Layerglass can't count lines removed from the original. We found no way to reconstruct individual rules loaded, Git commits or costs. Layerglass doesn't fetch large blocks of content stored separately.

We checked the state, directory, working directory and permission fields in initialization events. For other events, we based the [fictional fixtures](../../crates/layerglass-core/tests/sessions/kimi_sessions.rs) on the [reader at a pinned commit](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/wire/wireService.ts) and the [interface's record types](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/apps/vis/server/src/lib/agent-record-types.ts).

## One-off reviews and edits

[Print mode](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/docs/en/reference/kimi-command.md) defaults to automatic approval. For both reviews and edits, Layerglass specifies the tool list through [`--agent-file`](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/docs/en/customization/agents.md) and excludes commands and subagents. It passes `--add-dir` once per additional directory. It preserves the selected `KIMI_CODE_HOME` and leaves the variable unset for the default location. There's no separate format flag, so Layerglass specifies the response format in the prompt.

We tested 2.11.0 in a fictional home folder with a simulated local OpenAI-compatible provider. During review, the selected model received only tools for reading and searching. When we forced the provider to request `Write`, the client reported that the tool was disabled and the files stayed unchanged.

During edits, Kimi could write to `AGENTS.md`, `.kimi-code/rules/demo.md` and the global `AGENTS.md` in the configuration directory. Tool call arguments are JSON strings in `tool_calls[].function.arguments`. The trailing `session.resume_hint` isn't part of the answer.

[Model error tests](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/core/test/llm/errors.test.ts#L27-L34) confirm that Kimi preserves `connection refused` when a connection is refused. [The same test suite](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/core/test/llm/errors.test.ts#L268-L280) also covers `network connection failed`. These are sample provider responses. We haven't confirmed a standard offline message for print mode.

**The [print command](https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/apps/kimi-code/src/cli/v2/run-v2-print.ts) has no flag to disable personal hooks and MCP servers.** In tests, we saw markers for both the `PreToolUse` hook and MCP startup even though the agent couldn't call MCP tools.

The command saves sessions automatically. The first user prompt retains `[Layerglass task]`. We verified review, editing and undo with a real account in a fictional project.

## Differences from the tool

| ID | What Kimi Code does | What Layerglass shows |
| --- | --- | --- |
| KC-1 | Environment variables other than `KIMI_CODE_HOME` and launch options can change the model, trust, skill directories and MCP configuration | Uses configuration files |
| KC-3 | Includes built-in skills and agents | Omits them because they aren't in the local configuration |
| KC-4 | Additional directories can be anywhere on the local machine | Reads only directories inside the home folder or current project and marks others as **Unconfirmed** |
| KC-8 | A plugin can use `sessionStart` to load one of its skills automatically when a session starts | Shows this in the plugin's fields without a separate indicator in the skill list |
| KC-9 | The official documentation places the project's `.kimi-code/mcp.json` at the repository root. The code reads it from the current directory and also reads `.mcp.json` at the repository root. | Follows the source code |
| KC-10 | Places no size limit on front matter | Reads only the first 4 KiB of the file and marks longer front matter as **Unconfirmed** |
| KC-11 | Follows links in a project to any location | Reads targets inside the project. Marks entries that lead outside it as **Unconfirmed**. |
