# Codex

See how project trust affects settings, instructions and command rules and how Layerglass interprets session records.

## At a glance

| Item | Codex |
| --- | --- |
| Rules checked against | [Codex 0.180.0](versions.json) |
| Personal configuration | `~/.codex/config.toml` |
| Project configuration | `.codex/config.toml` at each directory level in a trusted project |
| Session records | `~/.codex/sessions/` and `~/.codex/archived_sessions/` |
| Which item takes precedence | Codex merges machine, personal, trusted project and administrator settings in that order. It reads project settings from the root down to the current directory. Layerglass lists all skills with the same name. |
| [Differences from the tool](#differences-from-the-tool) | Layerglass lists profiles separately. Launch options and cloud requirements can change the result. Layerglass doesn't yet check how multiple settings work together. |

Layerglass bases its rules on the official documentation and the source tagged [`rust-v0.180.0`](https://github.com/openai/codex/tree/rust-v0.180.0). This page identifies behavior observed only in local tests.

To compare results with 0.180.0-alpha.5.1 in the ChatGPT desktop app, run [`pnpm check:swift --codex-app`](../testing.md#comparing-with-the-real-tools). Use `--codex` for the CLI installed through Homebrew.

See [`tools/codex`](../../crates/layerglass-core/src/tools/codex/mod.rs) for the implementation and the [Codex tests](../../crates/layerglass-core/tests/codex/) for configuration rules. There are also tests for [diagnostics](../../crates/layerglass-core/tests/rules/diagnostics.rs), [projects](../../crates/layerglass-core/tests/scan/projects.rs) and [sessions](../../crates/layerglass-core/tests/sessions/codex_sessions.rs).

## Sources and precedence

| Source | Contents |
| --- | --- |
| `~/.codex/config.toml` | Personal settings, project trust records, MCP servers, plugin switches and inline hooks |
| `~/.codex/<name>.config.toml` | The profile you select with `--profile` |
| `~/.codex/AGENTS.override.md` and `AGENTS.md` | Personal instructions |
| `/etc/codex/agents/`, `~/.codex/agents/`, `rules/*.rules` and `hooks.json` | System and personal subagents, command rules and hooks |
| `~/.codex/memories/` and `memories_v2/` | Automatically generated memories |
| `~/.codex/plugins/cache/<marketplace>/<plugin>/<version>/` | Installed plugins |
| `~/.codex/auth.json` | Layerglass reads only the sign-in method, email address and plan name. |
| `~/.agents/skills/` and `/etc/codex/skills/` | Personal and machine-wide skills |
| `~/.codex/skills/` and `prompts/` | Legacy skills directory and custom prompts |
| `AGENTS.override.md`, `AGENTS.md`, `.agents/skills/` and `.codex/` at each level of the project | Project files |
| `/etc/codex/config.toml` and `requirements.toml` | Machine defaults and administrator requirements |
| System preferences for `com.openai.codex` | Settings and requirements from device management. They must be marked as enforced. |

`CODEX_HOME` replaces `~/.codex`. Layerglass finds projects in `projects` in `config.toml`, working directories in session records and `local-projects` in the desktop app's `.codex-global-state.json`. The last two formats are undocumented, so Layerglass reads them based on local observations.

Layerglass recognizes the desktop app only if it finds `Codex.app` or `ChatGPT.app` in the **Applications** folder with the bundle ID `com.openai.codex`.

The app reads its configuration with its bundled CLI. Layerglass gets the CLI version from `Contents/Resources/codex-cli/codex-package.json` in the app bundle. Without this manifest, the version of the rules is unknown. If you also have a standalone CLI, Layerglass uses it by default.

Sources · [Configuration files](https://learn.chatgpt.com/docs/config-file/config-basic) · [Skill locations](https://learn.chatgpt.com/docs/build-skills) · [Managed settings](https://learn.chatgpt.com/docs/enterprise/managed-configuration) · [Sign-in](https://learn.chatgpt.com/docs/auth) · A test on 2026-11-01 confirmed that 0.166 still loads skills from the legacy directory.

**Overview** shows the selected provider separately from the local sign-in record. When `cli_auth_credentials_store` is `keyring`, `auto` or `ephemeral`, Layerglass explains only [how Codex stores credentials](https://learn.chatgpt.com/docs/auth). It doesn't infer the account from a sign-in file that may be left over.

For file storage, Layerglass checks `auth_mode` first. If an older record omits this field or sets it to `null`, Layerglass follows [Codex's sign-in precedence](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/login/src/auth/manager.rs#L1950-L1977) to distinguish API key records from ChatGPT records.

Layerglass shows **Unconfirmed** if the record lacks the required nonempty fields, specifies an unknown method or contains higher-priority credentials that Layerglass doesn't yet support. It gets the email address and plan from [claims in the sign-in token](https://github.com/openai/codex/blob/cfbdbdcc4a6308425c91e70d30fca332f1bdd530/codex-rs/login/src/token_data.rs) and uses [Codex's plan names](https://github.com/openai/codex/blob/cfbdbdcc4a6308425c91e70d30fca332f1bdd530/codex-rs/protocol/src/auth.rs). For example, `prolite` appears as Pro and `pro` as Pro (More).

Layerglass omits unknown plans. It doesn't show tokens or account IDs or verify subscriptions online.

## Settings

- From lowest to highest, precedence is machine, personal, trusted project and administrator. Project settings apply from the root down to the directory you opened. Codex merges tables by key and replaces lists in full.
- When the old and current names for a key appear in the same file, Codex ignores the old name.

| Old name | Current name |
| --- | --- |
| `tui.whimsy` | `tui.effects.starfield`. Codex also ignores the old key if `tui.effects` already has a value other than a table. |
| `features.codex_hooks` | `features.hooks` |
| `memories.no_memories_if_mcp_or_web_search` | `memories.disable_on_external_context` |
| `agents.max_threads` | `agents.max_concurrent_threads_per_session` |

- Project settings for providers, service addresses, sign-in, `notify`, `profile`, `otel` and proxy credentials have no effect. See [`keys.rs`](../../crates/layerglass-core/src/tools/codex/config/merge/keys.rs) for the full list.
- Projects can't use arrays to set `features.guardianv3` or its `housekeeper` or `reviewer` fields. Layerglass explains why for each key using the [project configuration filters](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs#L1462-L1598).
- When Codex [merges configuration](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/merge.rs), overlapping `env` lists cause the higher layer's provider to replace the lower layer's entire provider definition. Layerglass collects the variables that projects can't change from the merged providers.
- Layerglass compares `permissions.<name>.network.domains` and `application.network.domains` by hostname. It ignores case, surrounding whitespace, square brackets, ports and trailing dots. It shows each value as written in the file.

To determine the state of the credential broker, Layerglass merges machine and personal configuration first, then checks administrator requirements. Projects can't change where the broker gets credentials.

| Broker state | Which layer can set it | Restrictions on project keys | Sources |
| --- | --- | --- | --- |
| Configured | Machine or personal configuration sets `features.network_proxy.credential_broker = true`, or `features.credential_masking` is in effect. Administrator requirements take precedence for the latter. | Projects can't set `features.network_proxy` to a boolean or set its `enabled` field. | [Credential broker](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs#L1669-L1743) and [administrator requirements](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs#L1152-L1190) |
| Enabled | Once the broker is configured, `features.network_proxy` in administrator requirements takes precedence over `features.network_proxy.enabled` in the configuration. Credential masking also turns on the broker. An explicit administrator requirement of `network_proxy.enabled = false` always turns it off. | In addition to the restrictions above, projects can't set `features.shell_snapshot` or `shell_environment_policy.experimental_use_profile` or use `shell_environment_policy.set` to change the variables below. | [How network requirements merge across layers](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/requirements_layers/network.rs#L75-L100) and built-in variables for [GitHub](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/network-proxy/src/credential_broker/providers/github.rs) and [OpenAI](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/network-proxy/src/credential_broker/providers/openai.rs) |

For each set of administrator requirements, Layerglass checks `network_proxy`, then the legacy name `experimental_network`, then `permissions.network`. It uses the first table it finds. When it merges layers, the highest layer that sets `enabled` takes precedence.

Protected variables fall into two groups. Layerglass ignores case for `ZDOTDIR` and `BASH_ENV` on every platform. It ignores case only on Windows for the built-in GitHub and OpenAI variables and those that providers specify in `env` and `url_prefix_from_env` under `features.network_proxy.credentials` in trusted configuration.

- Only one setting determines permissions. If different layers set `default_permissions` and `sandbox_mode`, the higher layer takes precedence. If both appear in the same file, Codex uses `default_permissions`.
- You select a profile with a launch option. Layerglass lists profiles separately and leaves them out of the merge.
- Codex [reads the entire merged configuration into a fixed type](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/config/mod.rs#L1770). A single type error, invalid choice from a fixed set or missing required field invalidates the entire configuration. The CLI won't start. The desktop app reports a configuration error and [falls back to defaults](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/app-server/src/lib.rs#L585).

  Layerglass flags the problem on the line where it occurs and explains what to enter there. Most tables ignore unknown keys. Only a few reject them.
- `pnpm catalog:update` generates the type and allowed values for each key from the official [configuration schema](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/config.schema.json) and source code. Newer versions of Codex may recognize more values and fields. If the installed version is newer than the one checked or Layerglass can't find the version, Layerglass reports only basic type errors.
- The built-in GCP provider requires an absolute path for `credential_file`. Keyboard shortcuts can't contain Unicode format characters. Scroll speed must be a finite positive number. MCP timeouts in seconds must fit in a `Duration`.
- The `mitm` table in [network interception rules](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/permissions_toml.rs#L493-L566) rejects unknown keys. Each action needs at least one operation. Placeholders, signing, body replacement and restrictions on protocols or ports require `version = 2`.
- Custom providers must have a `name` and can't set the `aws` field. For the built-in `openai` and Amazon Bedrock providers, you can [change only a few fields](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/config_toml.rs#L1023). You can't redefine `ollama` or `lmstudio`.

  Use `-` to join keys in [keyboard shortcuts](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/tui_keymap.rs#L669), as in `ctrl-a`. Codex checks `shell_environment_policy` separately at each layer. Keys in `filters` must be unique regardless of case.

  You [can't combine](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/shell_environment_policy.rs#L92) `filters` with `exclude` or `include_only`.
- The [configuration parser](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/config_toml.rs) still accepts fields hidden from the schema. For example, it accepts a nonnegative integer for `agents.job_max_runtime_seconds` and ignores the value after reading it.

  You can set `experimental_thread_store` to `local`. If you choose `in_memory`, you must also supply a string `id`.
- Some legacy settings also invalidate the entire configuration. These include `approval_policy = "untrusted"`, `profile`, `experimental_thread_store_endpoint` and a provider's `wire_api = "chat"`.

  The same applies if `model_provider` names a provider that isn't defined or that the administrator doesn't allow.
- If an MCP server lacks a transport or mixes fields from two transports, a hook lacks a `type`, or a command hook lacks a `command`, Layerglass lists the problem under the corresponding kind. It affects the entire configuration. Errors in `hooks.json` or a subagent's or plugin's own files affect only that component.
- A custom permission profile name can't start with `:`. Such a name prevents startup even if you don't select the profile. With `default_permissions`, you can select a built-in profile (`:read-only`, `:workspace` or `:danger-full-access`) or [one you define](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/config/permissions.rs) in `[permissions]`.

  The selected profile and any profile it inherits from must exist. If you include `[permissions]`, you must select a profile unless you use `sandbox_mode` instead.
- `model_instructions_file`, `experimental_compact_prompt_file` and `model_catalog_json` must [point to existing files](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/config/mod.rs#L5298).

Sources · [Settings reference](https://learn.chatgpt.com/docs/config-file/config-reference) · [Merge rules](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/merge.rs) · [Legacy key names](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/key_aliases.rs) · [Keys projects can't set](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs) · [Permission settings](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/permission_config.rs) · [Startup checks](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/config/mod.rs) · [Built-in providers](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/model-provider-info/src/lib.rs)

## Administrator requirements

- Mandatory values in `requirements.toml` override all settings. If the configuration parses successfully, Codex replaces values outside the allow lists with the fallbacks below.

| Allow list | Fallback |
| --- | --- |
| `allowed_approval_policies` and `allowed_approvals_reviewers` | The first item on the list |
| `allowed_sandbox_modes` | `read-only` |
| `allowed_web_search_modes` | The first allowed mode among `cached`, `indexed` and `live`, in that order. If none is allowed, web search is off. |
| `allowed_permission_profiles` | The administrator's `default_permissions`. If the administrator omits it and the list allows both `:workspace` and `:read-only`, Codex uses `:workspace`. |

- When `allowed_model_providers` or `[gateway]` restricts providers, Codex uses only definitions in the requirements. It ignores personal provider definitions and addresses. If you haven't selected a provider, Codex uses the first one on the list.
- If a requirements file has a type error or different sets of requirements specify conflicting hook directories, Layerglass marks the affected results **Unable to confirm**.

Sources · [Managed settings](https://learn.chatgpt.com/docs/enterprise/managed-configuration) · [Allow lists](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/config_requirements.rs) · [Fallbacks](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/config/mod.rs) · [Providers](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/model_provider_requirements.rs)

## Instructions and memory

- For personal instructions, Codex checks `AGENTS.override.md` and then `AGENTS.md`. It uses the first file with content.
- Codex reads project instructions from the root down to the directory you opened, at most one file per level. It looks for `AGENTS.override.md`, then `AGENTS.md`, then the names in `project_doc_fallback_filenames`. If the first file it finds contains only whitespace, that level supplies no instructions.
- Project instructions have a combined limit of 32 KiB. You can change it with `project_doc_max_bytes`. Codex truncates the text at the limit and skips subsequent files.
- Codex doesn't process `@` imports. Layerglass displays `@` in the file as plain text.
- During migration, Codex uses both `memories/` and `memories_v2/`. Layerglass lists both directories.

Sources · [Instructions](https://learn.chatgpt.com/docs/agent-configuration/agents-md) · [How Codex reads instructions](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/agents_md.rs) · [Memory](https://learn.chatgpt.com/docs/customization/memories)

## Skills and subagents

- Layerglass lists all skills with the same name without merging them. For projects, it reads `.agents/skills/` at every level from the project root down to the directory you opened and `.codex/skills/` at each project configuration layer. It skips any directory that matches the Codex home folder.
- Codex searches up to six levels deep in skill directories. Only plugins in the Agent Plugins format limit the search to immediate subdirectories. For older formats, Codex searches recursively as it does for ordinary skill directories, skipping hidden directories. Names can have up to 64 characters.
- You can disable a skill by name or path in `[[skills.config]]`. Only personal settings count. If several entries match, the last one applies. Relative paths start in the directory of the configuration file that specifies them.
- Setting `enabled = false` in `[skills.bundled]` disables all bundled skills. Projects can change this setting.
- Codex reads system subagents first, then personal subagents, then subagents at each trusted project level. At each layer, it checks files referenced by `[agents.<name>]` first. It then reads the remaining TOML files in `agents/` recursively in path order.

  A declaration can supply a missing name or description, and the file can omit `developer_instructions`. Layerglass lists declarations without files only in **Settings**.
- Use [`/subagents` in the CLI](https://learn.chatgpt.com/docs/agent-configuration/subagents#managing-subagents) to see agent threads that have started. Roles you haven't started won't appear there.
- Within a layer, the first valid definition of a given name takes precedence. A higher layer can inherit a description from a lower one. If the higher definition is invalid, the lower one still applies. Automatically discovered files need a name and instructions. Codex also skips them if no source supplies a description. The session that starts the subagent determines `sandbox_mode`, `approval_policy`, `model_provider`, `mcp_servers` and `service_tier`. Values in the subagent file have no effect.

Sources · [Role loading order](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/agent-roles/src/loader.rs) · [Skills](https://learn.chatgpt.com/docs/build-skills) · [Skill discovery](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/ext/skills/src/loader/discovery.rs) · [Custom prompts](https://learn.chatgpt.com/docs/custom-prompts) · [Subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents)

## Plugins and MCP

- For a plugin registered in `[plugins."<plugin>@<marketplace>"]`, Codex checks the plugin's own `enabled` field first, then `plugins._default.enabled`. If neither is set, the plugin is on.

  Layerglass shows **No switch written** for a cached plugin with no registration. When the administrator restricts marketplace sources, an unregistered ordinary marketplace or an empty allow list blocks loading. Managed built-in directories are exempt.
- When a plugin directory contains several versions, Codex prefers `local`, then the highest version. If a mix of version numbers and ordinary names makes the order unclear, Layerglass shows **Unable to confirm**.
- A top-level `plugin.json` takes precedence if it declares the Agent Plugins format. Otherwise, Codex looks for `plugin.json` in `.codex-plugin`, `.claude-plugin` and `.cursor-plugin`, in that order.

  Plugin components don't load if the manifest is missing, uses an unsupported format or fails to parse.
- [MCP arguments in the Agent Plugins format](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/codex-mcp/src/agent_plugin_config.rs#L201-L219) support `${PLUGIN_ROOT}` and `${PLUGIN_DATA}`. The compatibility names for hooks don't apply to MCP. [MCP configuration for ordinary plugins](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/codex-mcp/src/plugin_config.rs#L271-L336) skips this substitution.
- You can define MCP servers in `[mcp_servers]` or a plugin's `mcp.json`. Codex merges servers with the same name across layers by key. If the result contains both `command` and `url`, Layerglass reports a conflict and identifies both sources.
- `plugins."<plugin>".mcp_servers.<name>.enabled` overrides the plugin's setting for that server. If the server's settings include the legacy `ema_auth` field, Codex disables the server even if the value is `false`.
- The administrator's `mcp_servers` list checks both the name and the command or address. Servers that don't match don't load.

Sources · [Plugins](https://learn.chatgpt.com/docs/plugins) · [Version selection](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core-plugin-common/src/installed.rs) · [Manifests](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/plugin-materialization/src/manifest.rs) · [MCP](https://learn.chatgpt.com/docs/extend/mcp) · [MCP fields](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/mcp_types.rs) · [MCP allow lists](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/mcp_requirements.rs)

## Hooks and command rules

- Hook commands [inherit the session environment](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/hooks/src/engine/command_runner.rs#L536-L547). Layerglass resolves `$HOME` to your home folder and `$CODEX_HOME` to the current configuration directory. It leaves unknown variables as written and doesn't guess where the script is. [Notification commands](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/hooks/src/registry.rs#L486-L499) pass arguments directly without substituting variables.
- [Plugin hooks](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/hooks/src/engine/discovery.rs#L331-L339) also provide `PLUGIN_ROOT` and `PLUGIN_DATA`, along with the compatibility names `CLAUDE_PLUGIN_ROOT` and `CLAUDE_PLUGIN_DATA`.

  Both pairs point to the same installation directory and [data directory](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/plugin-materialization/src/store.rs#L126-L152). Ordinary plugins use `plugins/data/<plugin-name>-<marketplace-name>`. Portable plugins use a directory under `plugins/data/agent-plugins` whose name Codex derives from the marketplace and plugin names.
- Codex combines hooks from `hooks.json` and `[hooks]` at every layer and from plugins. If a plugin manifest specifies `hooks`, Codex skips the default `hooks/hooks.json`.
- Setting `hooks = false` in `[features]` turns off all hooks, including managed ones. If the administrator enforces `true`, you can't turn them off. `allow_managed_hooks_only` keeps only managed hooks.
- The `rules/*.rules` files are programs written in a small language. Layerglass reads only `prefix_rule` entries and groups them under **Allowed**, **Asks first** and **Refused**. It never runs the files.

Sources · [Hooks](https://learn.chatgpt.com/docs/hooks) · [Hook discovery](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/hooks/src/engine/discovery.rs) · [Command rules](https://learn.chatgpt.com/docs/agent-configuration/rules)

## Projects and trust

- Codex searches upward from the directory you opened for a marker that identifies the project root. The default marker is `.git`. For settings, the `.git` directory must contain `HEAD`. For instructions and skills, only the nearest marker matters. You can change the marker names with `project_root_markers`. An empty list limits the search to the directory you opened.
- Codex records trust in `projects."<directory>".trust_level`. You can grant trust, deny it or leave it undecided. At each layer, Codex checks the records for that directory, the project root and the main checkout in that order.
- Settings, hooks, subagents and rules in `.codex/` require explicit trust. Codex skips project instructions only if you explicitly deny trust. Trust doesn't affect `.agents/skills/` or `.codex/skills/`.
- A linked worktree uses its own settings and takes hooks from the corresponding location in the main checkout.

Sources · [Project roots](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/project_root_markers.rs) · [How Codex loads configuration layers](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/loader/mod.rs) · [Trust for instructions](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/agents_md.rs) · [Skill directories](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/ext/skills/src/host_roots.rs)

## Sessions

Codex [keeps different records](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/rollout/src/policy.rs#L141-L312) in its older and newer session format. Layerglass reads both and takes each message and action once, from the [completed items](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/protocol/src/items.rs#L62-L94) or from the older events.

| Record | On the timeline | Older format |
| --- | --- | --- |
| A plan from plan mode | A reply. Codex [takes the plan out of the message around it](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/core/src/stream_events_utils.rs#L48-L60). | Yes |
| Questions that the agent asks while it goes on working | Part of the reply, with the answers to choose from | Yes |
| A task from another agent or a scheduled prompt | A message from that agent or from the tool | Yes |
| Text from a hook | A message from the tool | No |
| A call to a tool that the client provides | A step with its arguments, output and error | No |
| A call in the first version of the agent tools | One step per agent, from its launch to the end of its latest work. A failed call gets its own step unless the step of an agent shows the failure. | No |

Codex also saves a copy of each call and message that it sends to the model. In the older format, the last three records exist only in that copy. Layerglass reads the copy for commands alone, so older sessions don't show them.

The start and end of a review don't appear, because [the reply after them](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/core/src/tasks/review.rs#L214-L285) lists the findings. The timeline also leaves out messages that agents send each other during their work. An event or item that Layerglass doesn't know counts under **Unreadable records** in the session's details. Unknown records in the copy for the model don't.

Layerglass keeps the working directory and any explicit exit code for a command, including 0. For legacy shell requests, it also reads the working directory and time limit in milliseconds. It records the server for MCP calls, counts web search results from the results array and shows both standard output and standard error for patches.

In local records, `duration_ms` in the completion event gives the duration of the entire turn. The session header supplies the model provider and Git remote URL. Layerglass strips sign-in details, query parameters and fragments before displaying the URL.

Each request has one [usage record](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/protocol/src/protocol.rs#L2680-L2706), including requests for context compaction. Layerglass removes duplicates by response ID and attributes usage to the corresponding group and model. It calculates the difference between consecutive `total_token_usage` values and subtracts usage already counted for individual requests in that interval. It adds only the remainder to the current group and session totals without guessing the model.

The Codex interface excludes compaction from its running total, so it shows a slightly lower count. Layerglass gets context usage and capacity from `last_token_usage` and `model_context_window` for the latest request.

Under the [persistence rules](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/rollout/src/policy.rs#L235-L255), Codex sends hook and MCP startup status only at runtime. Sandbox settings don't prove that a particular command ran in the sandbox.

Layerglass reads [session information](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/protocol/src/protocol.rs#L3640-L3714) and [settings for each turn](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/protocol/src/protocol.rs#L3819-L3854) from records under `sessions/` and `archived_sessions/`. It combines `originator` and `source` to identify the entry point. In local records, `sandbox_policy.type` gives the sandbox type.

When Layerglass reads [cumulative usage in `token_count`](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/protocol/src/protocol.rs#L2657-L2725), repeated totals don't add to usage. [Context compaction can reset the counters](https://github.com/openai/codex/blob/cc8ab2ea5654c15673ca3095fee461c88429a0c3/codex-rs/exec/src/event_processor_with_jsonl_output.rs#L715-L730). If the input or output total drops, Layerglass infers that a new segment has started and keeps the previous segment's usage. When a fork record identifies the inherited range, Layerglass uses inherited usage as the baseline. It excludes inherited history from a subagent's own timeline.

To verify this with fictional records, run `cargo test --locked -p layerglass-core --test sessions codex_sessions::`. Without a fork boundary or signs of a reset, cumulative counts alone can't distinguish inherited usage.

## One-off reviews and edits

**Improve** runs a one-off command (see [Commands for each tool](../specs/reviews.md#commands-for-each-tool)). It keeps the model and provider from `config.toml`. Because `-c` [merges tables by key](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/merge.rs), passing an empty table can't clear existing servers. Layerglass sets `enabled=false` only for non-plugin MCP servers in effect in that scope at scan time. It disables plugins as a group with the [plugin switch](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core-plugins/src/manager.rs).

Servers added after the scan won't appear on this run's list. Removing a listed server after the scan prevents startup.

The tests used 0.180.0-alpha.5.1 bundled with ChatGPT.

- In a fictional project, the response with `--sandbox read-only` matched the requested format. For edits, a [permission profile that inherits workspace permissions](https://learn.chatgpt.com/docs/permissions) let Codex edit `AGENTS.md`, `.codex/rules/sample.rules` and `.agents/skills/demo/SKILL.md`. The command `test -w .git/synthetic.txt` still returned 1.

  Codex could also edit `AGENTS.md` with a fictional configuration directory as its working directory. These tests used `--ignore-user-config` to isolate personal settings while keeping the existing sign-in. The command Layerglass runs keeps personal settings.
- In a temporary home folder, the tests configured a local simulated provider, a model, two MCP servers named `a.b` and `test server`, a plugin server, hooks and `notify`. Each command wrote a distinct marker when run.

  The control run produced markers for personal servers, the plugin server and notifications. The commands Layerglass uses for reviews and edits both used the specified provider and model. Neither left markers or session records. The simulated provider didn't offer `apply_patch`, so Codex used `exec_command` for the edit.

  Passing an extra server name that doesn't exist makes the command report `invalid transport`.
- For compatibility with older versions, Layerglass uses [`-c` settings](https://developers.openai.com/codex/config-reference/) to disable search, subagents and memory reads. The tool list the simulated provider received contained neither web search nor subagents, and the input contained no test memories. This version warns that the forms used for `web_search` and `memories.use_memories` are deprecated. The task still completed successfully.
- In the [event format](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/exec/src/exec_events.rs), `file_change` lists paths a patch affects. Files a command changes indirectly may have no such record. An `agent_message` can be a progress update, so wait for `turn.completed`. An `item.completed` warning can precede a successful response.

The [HTTP client](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/http-client/src/error.rs#L23-L28) uses `connection failed:` for connection errors and `network error:` for network errors. Request errors from its dependency [reqwest 0.12.28](https://github.com/seanmonstar/reqwest/blob/ef2768a823b28bf00e23e218e034be035b08d770/src/error.rs#L231) include `error sending request`.

Layerglass checks for these messages only after a task fails. If Codex reconnects successfully, Layerglass keeps the response.

## Differences from the tool

| ID | What Codex does | What Layerglass shows |
| --- | --- | --- |
| CX-1 | Environment variables in the terminal and launch options such as `--profile` and `-c` can change the result. | Layerglass shows what it finds in the files and lists profiles separately. |
| CX-2 | Codex doesn't write cloud requirements from the organization or providers from the gateway to the files above. | Layerglass omits them. |
| CX-3 | `remote_sandbox_config` selects a sandbox list by hostname. | Layerglass keeps the values in the file without checking the hostname. |
| CX-4 | You must review new or changed hooks. The documentation doesn't cover the hash in the record. | Layerglass doesn't check whether you've reviewed a hook. |
| CX-5 | Codex ships with built-in skills. You must invoke `match-settings-to-the-task` by name. It also stays out of the picker [when `features.config_tools` is off](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/app-server/src/request_processors/catalog_processor.rs#L632). | Layerglass lists skills from `skills/.system/` based on local observations and marks this skill for manual use only. |
| CX-6 | The server determines the plan. | Layerglass shows the plan recorded in the sign-in token. |
| CX-7 | After checking types, Codex checks that the instructions file isn't empty and that it can read the model catalog. It also checks combinations of settings for the gateway, AWS, telemetry, enterprise sign-in, Guardian, multi-agent wait times, token budgets and MCP OAuth. A failure also invalidates the entire configuration. | Layerglass skips these checks. |
| CX-9 | [Marketplace source restrictions](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core-plugins/src/marketplace_policy.rs) support regular expressions for hostnames and address normalization. | Layerglass confirms only an exact Git URL with a matching ref or an exact local path. If it needs to evaluate a hostname rule or compare different forms of an address, it shows **Unable to confirm** and omits the plugin components. |
| CX-10 | The `application` section of administrator requirements determines some desktop settings. | Layerglass lists the original values without evaluating their effect. |
