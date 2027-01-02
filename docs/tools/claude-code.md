# Claude Code

See which instructions load first, which settings take precedence and what depends on project trust.

## At a glance

| Item | Claude Code |
| --- | --- |
| Rules checked against | [Claude Code 2.1.358](versions.json) |
| Personal configuration | `~/.claude/settings.json` holds settings and hooks. See also `~/.claude.json`. |
| Project configuration | `.claude/`, `CLAUDE.md` and `.mcp.json` |
| Session records | `~/.claude/projects/<project>/*.jsonl` |
| Which item takes precedence | Managed settings usually come first, followed by local, shared project and personal settings. For skills, the order is managed, personal and project. |
| [Differences from the tool](#differences-from-the-tool) | Layerglass reads only the local cache for remote policies. Tests of successful reviews and edits use the real CLI and a simulated gateway. |

Claude Code isn't open source. Layerglass bases its rules on the official documentation and [changelog](https://github.com/anthropics/claude-code/blob/main/CHANGELOG.md). This page identifies undocumented behavior observed only in local tests.

See [`tools/claude`](../../crates/layerglass-core/src/tools/claude/mod.rs) for the implementation, the [Claude Code tests](../../crates/layerglass-core/tests/claude/) for configuration rules and the [session tests](../../crates/layerglass-core/tests/sessions/claude_sessions.rs) for how Layerglass reads sessions.

## Sources and precedence

| Source | Contents |
| --- | --- |
| `~/.claude/settings.json` | Personal settings and hooks |
| `~/.claude.json` | Global configuration, personal MCP servers and each project's trust record and local servers |
| `~/.claude/CLAUDE.md` and `rules/` | Personal instructions and rules |
| `~/.claude/skills/`, `commands/`, `agents/`, `output-styles/` and `workflows/` | Personal skills, legacy commands, subagents, output styles and workflows |
| `~/.claude/skills/synced/` | Skills synced from claude.ai. Only the current account's directory loads. |
| `~/.claude/plugins/` | Installation records, marketplace records and the plugin cache |
| `~/.claude/keybindings.json` and `themes/` | Keyboard shortcuts and themes |
| `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md`, `.claude/` and `.mcp.json` in the project | Project files |
| `/Library/Application Support/ClaudeCode/` | The administrator's `managed-settings.json`, `managed-settings.d/`, `managed-mcp.json`, `CLAUDE.md` and `.claude/` |
| `com.anthropic.claudecode.plist` under `/Library/Managed Preferences/` | Settings from device management |
| `~/.claude/remote-settings.json` | Local cache of settings the organization distributes remotely |

`CLAUDE_CONFIG_DIR` replaces `~/.claude`. Layerglass finds projects in `projects` in `~/.claude.json` and adds folders with session records.

Claude Code may omit a project from `~/.claude.json` when an editor or another app starts it. Layerglass gets these folders from `cwd` near the start of the session record.

Even if a project has no `lastSessionId` in the global file, a verifiable session counts as evidence of use. Sessions don't change trust or approval for external imports.

[Claude Code's credential storage and precedence rules](https://code.claude.com/docs/en/authentication) let you stay signed in while using a custom provider. On macOS, Claude Code can store credentials in Keychain. Layerglass doesn't access Keychain.

After you sign in, Claude Code writes account details to `oauthAccount` in `~/.claude.json`. **Overview** shows the email address from `emailAddress` and uses `organizationType` to identify the plan as Free, Pro, Max, Team or Enterprise. For Max, it gets the tier from `organizationRateLimitTier`.

The official documentation doesn't cover these fields. Layerglass uses the structure observed in files that 2.1.358 wrote locally. It doesn't show the account ID. If these records are missing and `.credentials.json` isn't empty, **Overview** shows only that the file exists. Layerglass doesn't read its contents to determine whether you're signed in.

In each session directory, Layerglass checks up to 20 top-level `.jsonl` files, newest modification time first. It reads each file line by line from the start until it finds the main session's working directory or reaches 256 KiB.

Layerglass accepts only `user`, `assistant`, `attachment` and `system` messages and skips sidechains. If a message has a `sessionId`, it must match the filename without the extension.

`cwd` must be an absolute path and its encoded form must match the session directory name. Otherwise, Layerglass checks the next file. The configuration scan keeps only the directory and excludes message bodies from the results.

Different working directories can have the same encoding, for example two Chinese directory names with the same number of characters. Layerglass uses the latest modification time among matching records as the last use of each working directory. If none of the records it checks identify a directory, it uses the latest modification time in that session directory for projects already in the global file. That timestamp alone never adds a project.

Sources · [Directory guide](https://code.claude.com/docs/en/claude-directory) · [Settings files](https://code.claude.com/docs/en/settings) · [Managed settings locations](https://code.claude.com/docs/en/managed-settings#where-each-mechanism-stores-the-policy)

## Settings

- From highest to lowest, precedence is managed, local, shared project and personal. Claude Code merges objects by key and combines lists, removing duplicates. For `fallbackModel`, `modelPicker` and `spellcheck`, it takes the entire value from the highest layer that sets it. If the administrator supplies an `availableModels` list, only that list applies.
- The [scope reference](https://code.claude.com/docs/en/settings-reference#scopes) also lists ten keys that can fall back to legacy values in `~/.claude.json`. If no managed, local, project or personal setting supplies a valid value, Claude Code uses the legacy value for `respectGitignore`, `showTurnDuration`, `terminalProgressBarEnabled`, `theme`, `verbose`, `teammateMode`, `agentPushNotifEnabled`, `inputNeededNotifEnabled`, `preferredNotifChannel` and `remoteControlAtStartup`. Layerglass infers precedence for the last five from this fallback behavior.
- [Automatic continuation](https://code.claude.com/docs/en/settings-reference#autocontinueatusagelimit) takes `autoContinueAtUsageLimit` from managed or personal settings first. If neither sets it but project or local settings do, Layerglass treats it as off and keeps the original line as the source.
- Claude Code evaluates `modelSettings` for each model. Any layer can lower the cap on reasoning effort.
- Lower layers can tighten some managed settings, including `disableRemoteControl`, `enableArtifact` and `maxEffortLevel`.
- Some values have no effect in project or local settings. Layerglass shows which files can set them.

| Key | Values ignored in projects |
| --- | --- |
| `permissions.defaultMode` | `auto` and `bypassPermissions` |
| `remoteControlAtStartup`, `bashEditDiffEnabled` and `sandbox.allowNestedUserNamespaces` | `true` |
| `sandbox.credentials` | `mask` entries, plus `preset`, `allowPlaintextInject`, `awsPairs` and `sigv4` |
| `spinnerTipsOverride` | Tips other than plain text, plus `tipsFile`, `label` and `excludeDefault` |
| `env` | Variables for configuration directories, system directories, sign-in credentials, telemetry export and similar purposes |

- A repository's `sandbox.filesystem.allowRead` can't grant access to [credentials hidden by default](https://code.claude.com/docs/en/sandbox-reference#credentials-hidden-by-default) unless personal or managed settings set [`sandbox.credentials.preset`](https://code.claude.com/docs/en/settings-reference#sandbox-credentials-preset) to `none`.

  When the administrator [requires a sandbox](https://code.claude.com/docs/en/sandbox-admin-config#repository-settings-under-an-admin-required-sandbox), Claude Code also removes network paths and paths with wildcards except for a trailing `/**`. It excludes paths and their descendants if managed or personal settings block them through `denyRead` rules or [`sandbox.credentials.files`](https://code.claude.com/docs/en/sandbox-reference#credentials-hidden-by-default) entries with `mode` set to `deny`. Layerglass expands [path prefixes](https://code.claude.com/docs/en/settings-reference#sandbox-path-prefixes) before comparing each path.
- If any layer enables [`permissions.blockReadsOutsideWorkingDirectories`](https://code.claude.com/docs/en/settings-reference#sandboxed-commands-under-the-block), the repository's `allowRead` and `allowWrite` have no effect.

  Local settings still apply if Git confirms the file is untracked. Layerglass marks them **Unable to confirm** if it can't read the index. This restriction doesn't apply when filesystem isolation is off or the administrator enables `allowManagedReadPathsOnly`.
- Shared project settings can't reverse a personal setting that turns on `disableAllHooks` or `disableSkillShellExecution` or turns off `skipWebFetchPreflight` or `sandbox.allowUnsandboxedCommands`.
- If `disableAllHooks` stays on after Claude Code merges settings and applies the rules that give personal settings precedence, neither personal nor project commands for the status line or file suggestions run.

Sources · [Settings precedence](https://code.claude.com/docs/en/settings#settings-precedence) · [Keys that can tighten managed settings](https://code.claude.com/docs/en/settings#exceptions-to-managed-settings-precedence) · [Key scopes](https://code.claude.com/docs/en/settings-reference) · [Variables Claude Code ignores in `env`](https://code.claude.com/docs/en/settings-reference#variables-claude-code-ignores-in-env) · [Status line and file suggestions](https://code.claude.com/docs/en/settings-reference#status-line-and-file-suggestion-gates)

## Managed settings

- Remote settings take precedence over device management, which takes precedence over files. By default, Claude Code uses only the highest source. It merges sources when `managedSourcesBehavior` is `merge`.
- Either way, Claude Code always checks all sources for some keys, including sandbox locks, `deniedMcpServers`, `disableClaudeAiConnectors`, `maxEffortLevel` and `env`, which it merges one variable at a time.
- Local sources take precedence for the sign-in method, sign-in organization, gateway address and corporate account sign-in. Remote settings can't supply the last two.
- Claude Code applies the most restrictive value to malformed restrictions. It treats a malformed list as empty and revokes grants from the same source. It ignores an invalid `disableAllHooks` to avoid disabling the administrator's own hooks.
- Switches such as `allowManagedHooksOnly` and `allowManagedPermissionRulesOnly` restrict the corresponding settings to those the administrator supplies. Layerglass shows which switch blocks each value.
- If the administrator requires a sandbox and either forbids retries outside it or allows only managed domains, repository settings that relax the sandbox have no effect.

Sources · [How Claude Code combines managed sources](https://code.claude.com/docs/en/managed-settings#how-claude-code-combines-managed-sources) · [Handling invalid values](https://code.claude.com/docs/en/managed-settings#keys-that-fail-closed) · [Sign-in keys](https://code.claude.com/docs/en/managed-settings#which-managed-source-supplies-login-keys) · [Restrictions on repository sandbox settings](https://code.claude.com/docs/en/sandbox-admin-config#repository-settings-under-an-admin-required-sandbox)

## Instructions and memory

- At startup, Claude Code reads managed, personal and project instructions in that order. It reads project instructions from the highest ancestor down to the directory you opened.
- By default, Claude Code reads `AGENTS.md` only if neither the directory you opened nor any ancestor contains `CLAUDE.md`. The `instructionFiles` field in `pluginConfigs["cc-plugin-agents-md@builtin"]` controls this choice. Only personal and managed settings count.

  Versions before 2.1.277 don't read `AGENTS.md` directly. Before 2.1.285, the plugin ID was `agents-md@builtin`.
- Rules in `.claude/rules/` load at startup if they omit `paths` or specify only `**`. Other rules load when Claude Code works with a matching file. Hidden files and subdirectories count too.
- Claude Code follows `@` imports up to four levels deep. Project instructions need approval to import files outside the directory you opened. Only `true` in `projects["<directory>"].hasClaudeMdExternalIncludesApproved` counts as approval.
- `claudeMdExcludes` matches both the original path and the resolved target of a symbolic link. It can't exclude managed instructions.
- Worktrees of the same repository share auto memory in `~/.claude/projects/<directory>/memory/`. You can change the location with `autoMemoryDirectory`.

Sources · [Instructions and memory](https://code.claude.com/docs/en/memory) · [`AGENTS.md`](https://code.claude.com/docs/en/memory#agents-md) · The behavior of hidden rules and approval records comes from isolated tests with 2.1.345. Run `pnpm check:swift --claude` to repeat them.

## Skills, subagents, output styles and workflows

| Kind | Precedence for the same name |
| --- | --- |
| Skills | Managed skills take precedence over personal skills, then project skills. Within a source, a skill takes precedence over a legacy command with the same name. Plugin skills use `/<plugin>:<skill>` to avoid conflicts. If a synced skill's name is taken, it becomes `/anthropic-skills:<name>`. |
| Subagents | From highest to lowest, precedence is managed, project, personal and plugin. Among project directories, the one closest to the directory you opened takes precedence. Only one valid definition of a given name loads within an `agents/` tree. The documentation doesn't say which one, so Layerglass flags each duplicate. |
| Output styles | Project styles take precedence over personal styles. Plugin styles use `<plugin>:<style>`. A style with `force-for-plugin` takes precedence over the style selected in settings. |
| Workflows | Project workflows take precedence over personal workflows. Plugin workflows include the plugin name. |

- The [2.1.340 changelog](https://code.claude.com/docs/en/changelog#2-1-340) says that project and plugin skills, legacy commands and subagents don't load if their front matter exceeds 64 KB. Layerglass interprets this as 64 KiB (65,536 bytes). This is an inference.

  Layerglass counts only the text between the two `---` lines. Items exactly at the limit still load. Skipped items don't reserve their names.
- `skillOverrides` can hide or disable individual skills. In a skill's front matter, `user-invocable: false` prevents invocation by slash command and `disable-model-invocation: true` limits invocation to manual use.
- Subagents require `name` and `description`. Claude Code skips names that start with `-`, contain `:` or exceed 256 characters. Plugin subagents can omit `name`.
- A subagent's `memory` setting determines its memory directory. `user` uses `~/.claude/agent-memory/`, `project` uses the project's `.claude/agent-memory/` and `local` uses `.claude/agent-memory-local/`.
- For workflows, Layerglass reads only top-level `.js` files. It takes the name and description from `meta` without running the script.

Sources · [Skills with the same name](https://code.claude.com/docs/en/skills#resolve-skills-that-share-a-name) · [Who can invoke a skill](https://code.claude.com/docs/en/skills#control-who-invokes-a-skill) · [Subagent precedence](https://code.claude.com/docs/en/sub-agents#choose-the-subagent-scope) · [Subagents Claude Code skips](https://code.claude.com/docs/en/sub-agents#subagent-files-claude-code-skips) · [Output styles](https://code.claude.com/docs/en/output-styles) · [Workflows](https://code.claude.com/docs/en/workflows)

## MCP

- For servers with the same name, project-local settings take precedence over shared project settings, then personal settings. Claude Code takes the entire entry without merging fields. It identifies duplicate plugin servers and claude.ai connectors by address or command. It ignores case in the scheme and host, default ports and trailing slashes in the path. It preserves case in the username, path, query string and fragment.
- If `managed-mcp.json` exists, only servers in that file load. Servers in the administrator's `managedMcpServers` take precedence over others with the same name or address.
- Servers in `.mcp.json` need approval. Claude Code records decisions in `enabledMcpjsonServers`, `disabledMcpjsonServers` and `enableAllProjectMcpServers`. Until you trust the folder, project settings can deny servers but can't approve them.
- `disabledMcpServers` records servers you disable for a project. Plugin servers use `plugin:<plugin>:<server>`.
- `allowedMcpServers` and `deniedMcpServers` restrict servers by name, full command or address. Without `type`, Claude Code expects a local command, so an entry with only `url` doesn't load.

Sources · [Scope and precedence](https://code.claude.com/docs/en/mcp#scope-hierarchy-and-precedence) · [Approval and trust](https://code.claude.com/docs/en/mcp#project-server-approvals-and-workspace-trust) · [Managed MCP](https://code.claude.com/docs/en/managed-mcp)

## Hooks

- [Hook path placeholders](https://code.claude.com/docs/en/hooks) include `CLAUDE_PROJECT_DIR` for the project directory. Plugins can also use `CLAUDE_PLUGIN_ROOT` and `CLAUDE_PLUGIN_DATA`.

  With `args`, Claude Code substitutes these placeholders directly in the program and its arguments. Shell commands can also resolve `$CLAUDE_CONFIG_DIR` and `$HOME` to the current configuration directory and home folder.
- [Plugin MCP and language servers](https://code.claude.com/docs/en/plugins-reference) use Claude Code's project and plugin directories. If a command references `$CODEX_HOME` or a directory only another tool provides, Layerglass can't determine the script's location.
- Claude Code combines hooks from all settings layers, plugins and the front matter of skills and subagents. It registers hooks in front matter only when it uses the skill or subagent.
- `disableAllHooks` turns off all hooks. Only the administrator can turn off managed hooks and hooks from plugins the administrator requires. `allowManagedHooksOnly` keeps only those two kinds.
- `allowedHttpHookUrls` restricts the addresses HTTP hooks can use. Omitting it leaves addresses unrestricted. An empty list blocks all addresses.
- Without `args`, Claude Code treats the command as a shell command and expands `~`, `$HOME` and `${CLAUDE_PLUGIN_ROOT}`. With `args`, it substitutes only `${CLAUDE_*}`.

Sources · [Hook locations](https://code.claude.com/docs/en/hooks#hook-locations) · [Hooks in front matter](https://code.claude.com/docs/en/hooks#hooks-in-skills-and-agents) · [HTTP addresses](https://code.claude.com/docs/en/settings-reference#allowedhttphookurls)

## Plugins

- `enabledPlugins` controls which plugins load and follows the usual settings precedence. A plugin with an installation record but no switch appears as **No switch written** and doesn't load.
- Claude Code gets plugin locations from `installed_plugins.json`. Without an installation record, a plugin with a relative path in its marketplace entry can load directly from the marketplace directory. If only shared project settings enable a plugin and its marketplace was downloaded, you must install the plugin first.
- The manifest's `engines["claude-code"]` specifies compatible versions. If Layerglass can confirm that the installed version falls outside the range, it shows that the plugin won't load. The version checked also rejects unknown fields in user options, channels, inline language servers and monitors. Unknown top-level fields don't affect loading.
- Claude Code merges the manifest and marketplace entry. If the entry sets `strict: false` and declares components, and the plugin also has its own manifest, the plugin doesn't load.
- A skill folder with `.claude-plugin/plugin.json` counts as a plugin named `<name>@skills-dir`. If it has no switch, Claude Code checks `defaultEnabled`, which defaults to on. For the same name, marketplace plugins take precedence, followed by personal and project plugins.
- Enabling a plugin also enables its dependencies if they have no explicit switch.
- `strictPluginOnlyCustomization` restricts the specified kinds to plugins and managed sources. It also disables all plugins in skill folders.
- When two marketplaces have plugins with the same name, Claude Code keeps ordinary components from both but registers hooks from only one. Plugins the administrator enables take precedence, followed by the order of the switches.
- You can declare language servers in `.lsp.json`, the manifest or a marketplace entry. Extensions must start with a dot. When several servers declare the same extension, Layerglass lists every declaration.

Sources · [Plugin loading](https://code.claude.com/docs/en/plugins/loading) · [Manifests](https://code.claude.com/docs/en/plugins/manifest-reference) · [Language servers](https://code.claude.com/docs/en/plugins/code-intelligence)

## Projects and trust

- Claude Code records trust in `projects["<directory>"].hasTrustDialogAccepted`. For a repository, it uses the repository root. Worktrees use the root of the main checkout. A nested repository has its own trust decision.
- The project itself must be trusted for `permissions.allow`, `permissions.additionalDirectories`, plugin marketplaces, project approvals for MCP servers, hooks in project subagents and plugins in project skill directories to take effect. Trusting only a parent directory isn't enough.
- You normally write `.claude/settings.local.json` yourself, so it doesn't require trust. If Git tracks the file or `.claude` is a symbolic link, Claude Code treats it as part of the repository. Layerglass reads the Git index directly to check whether Git tracks the file. If it can't read the index, it shows **Unable to confirm**.

Sources · [Workspace trust](https://code.claude.com/docs/en/permissions#project-allow-rules-and-workspace-trust) · [Local settings](https://code.claude.com/docs/en/permissions#when-your-local-settings-file-needs-trust) · [What runs before you trust a folder](https://code.claude.com/docs/en/permissions#what-runs-before-you-trust-a-folder)

## Subdirectories and worktrees

| Item | Where Claude Code looks when you start it in a subdirectory or worktree |
| --- | --- |
| `.claude/settings.json` | The directory you opened |
| `.claude/settings.local.json` | The repository root. Worktrees use the root of the main checkout. Claude Code also reads files that earlier versions left in the directory you opened, but the repository root takes precedence. If the repository root is your home folder, Claude Code uses the directory you opened. |
| Skills, subagents, output styles and workflows | Every level from the directory you opened up to the repository root. If a worktree has no `.claude/skills`, Claude Code uses the one in the main checkout. |
| `CLAUDE.md` and rules | The directory you opened and all its ancestors |

Sources · [Settings file locations](https://code.claude.com/docs/en/settings) · [Skills](https://code.claude.com/docs/en/skills#discovery-from-parent-and-nested-directories) · [Subagents](https://code.claude.com/docs/en/sub-agents#choose-the-subagent-scope)

## Sessions

Layerglass reads command descriptions, working directories, time limits, sandbox details, background tasks, timeouts and paths to saved output from call blocks, message headers and `toolUseResult`. Results also show which lines a tool read and how much data it read. For web requests, results include the response status and byte count. For subagents, they include the type, model, usage and number of actions.

These key names come from local observations. Following the [Agent SDK tool results](https://platform.claude.com/docs/en/agent-sdk/typescript#grep), Layerglass reads Grep match counts, Glob file counts and truncation flags separately. It doesn't treat the number of lines returned as the match count.

[Hook outcomes](https://code.claude.com/docs/en/hooks#exit-code-output) depend on the event and output. Layerglass uses attachments to distinguish success, blocking, nonblocking errors and cancellation. It matches hooks to actions by `toolUseID`. **Timeline** groups occurrences of the same event that have no matching action.

A [public sample record](https://github.com/anthropics/claude-code/issues/29233) shows the commands and durations in a stop hook summary. Layerglass infers how error indexes map to commands from the public sample and field names. Silent runs that leave no record don't count.

In local records, `turn_duration` gives the time spent working, `compactMetadata` gives token counts before and after compaction and what triggered it, and `api_error` records retries.

**Timeline** lists model switches after refusals and informational messages separately. Layerglass reads server failures and sign-in requirements from `deferred_tools_delta` and removes them once the connection succeeds.

Claude Code supports [creating pull requests](https://code.claude.com/docs/en/common-workflows#create-pull-requests). Based on local records, Layerglass reads the associated URL from `prUrl` in `pr-link` and lists [HTTPS links that pass validation](../../crates/layerglass-core/tests/sessions/claude_sessions.rs).

Claude Code stores [session files](https://code.claude.com/docs/en/sessions#where-transcripts-are-stored) under `projects/<project>/` in the configuration directory. Subagents have separate `subagents/agent-*.jsonl` files. Layerglass avoids counting `isSidechain` messages in the main session twice.

In local records, `entrypoint` identifies the entry point and `permissionMode` gives the permission mode. Layerglass gets reasoning effort for a reply from `perTurnEffort`, falling back to `effort`.

A reply can span several lines. Layerglass keeps the last `usage` for each `message.id`. It counts cache writes as input and lists cache reads separately. It takes the cost from the last `cost-state` with `totalCostUSD` and makes no estimate if none exists.

To verify this with fictional records, run `cargo test --locked -p layerglass-core --test sessions claude_sessions::session_info_counts_each_reply_once_across_compaction_and_resume -- --exact` from the repository root.

## One-off reviews and edits

**Improve** runs a one-off command (see [Commands for each tool](../specs/reviews.md#commands-for-each-tool)). `--tools` limits built-in tools and excludes Bash even for edits. `--strict-mcp-config` and `--disallowedTools` restrict MCP. `--settings` [disables user hooks](https://code.claude.com/docs/en/hooks#disable-or-remove-hooks).

Policies the administrator enforces still apply. With `bypassPermissions`, Claude Code can write to protected files and may write outside the suggestion's scope.

In a test with 2.1.358, the default configuration and a minimal environment, the service reported that the weekly quota was exhausted. `result.subtype` still read `success`. Check `is_error`, `api_error_status` and `api_error_type` too.

Tests of successful runs used the real CLI and a [local simulated gateway](https://code.claude.com/docs/en/llm-gateway) in a temporary home folder. The gateway returned a `Read` tool call followed by `StructuredOutput`. The value of `result.structured_output` matched the requested format.

For edits, the gateway returned `Read` followed by `Edit`. The tests checked the project's `CLAUDE.md` and `.claude/rules/sample.md` and the fictional configuration directory's `CLAUDE.md`.

The settings and MCP declarations included commands that write markers. Neither reviews nor edits left markers or session records. A successful response with a real account remains unverified.

The [official error guide](https://code.claude.com/docs/en/errors#unable-to-connect-to-api) lists messages for refused connections, DNS failures and proxy connection failures. The same message can carry different error codes, such as `ENOTFOUND` or `FailedToOpenSocket`. Versions before 2.1.227 use `Unable to connect to API` followed by the error code in all cases.

## Differences from the tool

| ID | What Claude Code does | What Layerglass shows |
| --- | --- | --- |
| CC-1 | Environment variables in the terminal and launch options such as `--settings`, `--mcp-config`, `--plugin-dir` and `--setting-sources` can change the result. | Layerglass shows what it finds in the files. |
| CC-2 | Getting remote settings and policy helper results requires network access or running a program. | Layerglass reads remote settings from the local cache and doesn't run the policy helper. |
| CC-3 | Subdirectories of the directory you opened can have their own skills and `CLAUDE.md`. Claude Code loads them when it works with files there. | Layerglass shows only the directory you opened and its ancestors. |
| CC-4 | In a worktree, the terminal and desktop app may load plugins in skill folders from different locations. | Layerglass lists both locations and marks them **Unable to confirm**. |
| CC-5 | Built-in skills, subagents and output styles have no files. | Layerglass shows only the names selected in settings. |
| CC-6 | Plugins and connectors synced from claude.ai depend on the account. | Layerglass omits them. It identifies synced skill directories by the `<organization>_<account>` naming pattern observed locally. |
| CC-7 | The server determines the account's plan and sign-in status. | Layerglass shows the email address and plan Claude Code last saved and names the source file. |
| CC-9 | The sandbox may also exclude paths based on wildcards, managed denials and personal `sandbox.filesystem.ask` settings. It makes exceptions for up to 100 SSH public keys. | Layerglass doesn't translate [read denial rules](https://code.claude.com/docs/en/sandbox-reference) such as `Read(...)`, match wildcards in `denyRead` or infer the effect of managed denials when the sandbox isn't mandatory. It doesn't evaluate personal `ask` settings or cases where the launch directory name contains wildcards. It identifies `*.pub` by path without counting files. It uses `~/.claude/.credentials.json` for the sign-in token path. |
| CC-10 | [`workflowSizeGuideline`](https://code.claude.com/docs/en/settings-reference#workflowsizeguideline) can override the workflow size that `/config` saves in `~/.claude.json`. | The documentation doesn't name the key in the global configuration, so Layerglass doesn't read this legacy value. |
| CC-11 | Only the changelog mentions `lockedEffortLevel`, `pluginRedirects` and `permissions.webFetchAllowRulesSkipAsk`. | Layerglass lists the original values without evaluating their effect. |
| CC-13 | MCP servers defined directly in a project subagent's front matter require trust in the subagent's own folder. | Layerglass lists them among the subagent's fields without checking trust. |
| CC-14 | For project subagents with `project` or `local` memory, the documentation doesn't say which directory applies when you start in a subdirectory. | Layerglass uses the directory you opened. |
| CC-15 | The documentation doesn't say whether servers awaiting approval or subagents that fail to load block lower layers' declarations with the same name. | Layerglass treats those declarations as unblocked. |
| CC-16 | When the two rules for [skills with the same name](https://code.claude.com/docs/en/skills#resolve-skills-that-share-a-name) conflict, the documentation doesn't say whether source precedence or the preference for skills over legacy commands comes first. | Layerglass checks the source first. A personal legacy command takes precedence over a project skill with the same name. |
| CC-17 | If the folder in a plugin's installation record is gone, Claude Code takes the plugin from its cache at the next start. If the cache has no copy of that version either, it installs the plugin again from the local copy of the marketplace. Then it corrects the record. This comes from isolated tests with 2.1.358. | Layerglass shows **Enabled plugin is missing** until the record is correct. |
