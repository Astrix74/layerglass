# OpenClaw

See which workspace, instructions and skills each agent uses and which session records the Gateway keeps locally.

## At a glance

| Item | OpenClaw |
| --- | --- |
| Rules checked against | [OpenClaw 2026.12.21](versions.json) |
| Personal configuration | `~/.openclaw/openclaw.json` |
| Project configuration | Opening a project temporarily leaves the main configuration unchanged. The built-in agent also reads `.openclaw/settings.json` in its working directory. Instructions come from the agent's workspace. |
| Session records | `~/.openclaw/agents/<agent>/agent/openclaw-agent.sqlite` |
| Which item takes precedence | Skills in the workspace's `skills` directory take precedence and still block other skills with the same name when disabled. MCP servers in the main configuration take precedence over those from plugins. |
| [Differences from the tool](#differences-from-the-tool) | Layerglass reads only active records from the local Gateway. Checks cover a temporary CLI database and fictional samples. Records from everyday Gateway use still need verification. |

The rules follow the public source code. Source links point to commit `65b513ad` for 2026.12.21.

See [`tools/openclaw`](../../crates/layerglass-core/src/tools/openclaw/mod.rs) for the implementation and [`openclaw/openclaw_rules.rs`](../../crates/layerglass-core/tests/openclaw/openclaw_rules.rs) for the tests.

## Sources and precedence

| Source | Contents |
| --- | --- |
| `~/.openclaw/openclaw.json` | The main configuration covers agents, models, the Gateway, tool policies, MCP servers and switches for skills, hooks and plugins |
| Files referenced by `$include` in the main configuration | Parts of the configuration stored in separate files |
| `~/.openclaw/skills`, `hooks` and `extensions` | Personal skills, hooks and plugins |
| `~/.agents/skills` | Shared skills, read only when OpenClaw uses the default state directory |
| `AGENTS.md`, `SOUL.md`, `IDENTITY.md`, `USER.md` and `BOOTSTRAP.md` in the workspace | Bootstrap files that OpenClaw adds to the agent's context in this order |
| `BOOT.md` in the workspace | Instructions that run when the Gateway starts if the `boot-md` hook is on |
| `skills`, `.agents/skills`, `hooks` and `.openclaw/extensions` in the workspace | Skills, hooks and plugins that apply only to agents using this workspace |
| `~/.openclaw/agents/<id>/agent/settings.json` | Personal settings for one agent. You can change the directory with `agentDir`. |
| `.openclaw/settings.json` in the working directory | Project settings for the agent. The working directory comes from `cwd` and defaults to the workspace. |
| `skills.load.extraDirs`, `hooks.internal.load.extraDirs` and `plugins.load.paths` | Additional directories |
| Plugin directory | The plugin's manifest, skills, commands, hooks, MCP servers and language servers |

`OPENCLAW_STATE_DIR` changes the location of the entire state directory. `OPENCLAW_CONFIG_PATH` sets the path to the main configuration separately. `OPENCLAW_WORKSPACE_DIR` changes the default workspace.

If you start OpenClaw with `--profile`, you can add the corresponding `~/.openclaw-<name>` folder in **Settings**.

Opening a project folder temporarily leaves OpenClaw's main configuration unchanged. Layerglass skips `MEMORY.md`, sessions and credentials when scanning configuration.

Sources · [Agent workspace](https://docs.openclaw.ai/concepts/agent-workspace) · [State directory](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/paths.ts) · [Skill, hook and plugin locations](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/infra/config-dir.ts) · [Bootstrap files](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/workspace-bootstrap-policy.ts)

## Settings

- Layerglass reads the main configuration and files referenced by `$include` as JSON5. It reports syntax errors against the file that contains them, with the line, column and reason. It hides the contents if it can't reliably mask secrets.
- Layerglass expands settings to the second level according to the [catalog](../../crates/layerglass-core/catalog/openclaw/settings.json). It expands `agents.defaults`, `gateway.auth`, `hooks.internal`, `plugins.slots` and `skills.load` one level further.

  Each listed agent, server, provider and channel gets its own row. Switches for skills, plugins and hooks appear in **Settings**. The items themselves appear under their own kinds.
- OpenClaw checks the merged configuration as a whole. The Gateway won't start if the main file or an included file has a syntax error, an invalid field value or an unknown key. Layerglass marks the offending item **Invalid declaration** and the rest **Disabled**. The details pane explains why.
- Layerglass treats an unknown key as an error only if the installed version is at or below the version checked. A newer version may support the key, so Layerglass only says it hasn't checked it yet.
- `$include` accepts one file or a list of files. Paths are relative to the file that contains the reference. OpenClaw doesn't expand `~`. Includes can nest up to 10 levels deep. Each included file must be at most 2 MiB and stay within the directory that contains the main configuration.

  If an include fails, the entire configuration is unusable. Layerglass skips credentials, sessions and memory when resolving `$include`. If an include points to one of these files, Layerglass marks the rest **Unconfirmed**.
- A single file replaces the value at the include site. OpenClaw merges multiple files in order, then merges sibling keys last. It merges objects field by field, appends lists and replaces other values with later ones.
- If Layerglass can't read a file, it uses merge order to determine which errors are certain. A scalar value that comes later is final. If it's invalid, the entire configuration is still unusable. An earlier value may change and the containing object may have more fields. Layerglass marks these **Unconfirmed** instead of reporting invalid or missing values.
- Layerglass checks nested fields, types, required fields, enumerated values, numeric ranges, string lengths and list sizes in each section against the [configuration schema](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts). The port `gateway.port` must be an integer between 1 and 65535 inclusive.

  Layerglass counts UTF-16 code units after trimming leading and trailing whitespace where the field requires it. OpenClaw [substitutes environment variables](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/env-substitution.ts#L103-L147) only after expanding includes. The result is a string. Substitution in a field that accepts only nonstring values such as booleans or numbers invalidates the entire configuration.

  Fields that may accept strings need confirmation at runtime. Layerglass doesn't validate settings defined by individual channels and plugins.

Sources · [Configuration](https://docs.openclaw.ai/gateway/configuration) · [Includes](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/includes.ts) · [Merging](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/infra/deep-merge.ts) · [Schema](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts)

### Checks across fields

In addition to checking the schema, OpenClaw [checks the merged configuration in a specific order](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/validation-core.ts#L442-L527). Layerglass flags errors it can confirm on the corresponding key, agent or server.

- Keys in [`toolsBySender`](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/commands/doctor/shared/legacy-tools-by-sender.ts#L16-L83) must be `*` or [start with `channel:`, `id:`, `e164:`, `username:` or `name:`](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/types.tools.ts#L71-L89). Layerglass checks global settings, individual agents and [groups and channels registered by built-in channels](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/bundled-channel-config-metadata.generated.ts), including settings under individual accounts.
- [ACP bindings](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agents.ts#L128-L152) must specify a nonempty `match.peer.id` that identifies a particular conversation. Ordinary routes can omit `peer`.
- The [sandbox](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/sandbox/config-contract.ts#L6-L54) uses the backend set for the agent, then the default setting, then Docker. Docker and Podman [container environment variables](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/infra/container-env-file.ts#L3-L14) can have only ASCII letters, digits and underscores in their names. Names can't start with a digit. Values can't contain carriage returns, line feeds or null characters. Shared sandboxes use only the defaults. In other sandboxes, the agent's values override defaults with the same name.
- In [Tailscale](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/validation-core.ts#L269-L307) `serve` and `funnel` modes, you can omit `gateway.bind`, set it to `loopback` or set it to `custom` with an IPv4 loopback address in standard dotted decimal notation in `customBindHost`.

  Neither mode accepts `none` for `gateway.auth.mode`.
- [Model lists](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/model-policy-ref.ts#L6-L72) accept configured aliases, `<provider>/<model>`, prefixes with a trailing asterisk (such as `anthropic/*` or `anthropic/claude-*`), `openrouter:auto` and `openrouter:free`.

  Layerglass checks `modelPolicy.allow` for defaults and individual agents. For [Gateway roles](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/validation-core.ts#L309-L364), it checks both `allow` and `deny`. A role takes its source from `sourceAgent`, then the system agent, then the sole agent on the list. A named agent must exist. Available aliases come from the defaults and the corresponding agent.

## Agents and workspaces

Use [`openclaw agent --agent <id> --message …`](https://docs.openclaw.ai/cli/agent) to send a message to a specific agent. The ID comes from `agents.entries`. You need session evidence to confirm actual routing and delegation.

- The [legacy key `agents.list`](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/implicit-agent-roster.ts#L10) is valid only as an empty list with an implicit roster. Any other use invalidates the configuration.
- If you omit `ownership` and the agent list is empty or missing, the only agent is `main`. It uses the default workspace.
- If two agents' [`agentDir` values point to the same directory](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/agent-dirs.ts#L57-L88), the entire configuration is invalid. The comparison includes `main` even if only a binding references it. It resolves symbolic links and ignores case in directory names on case-insensitive volumes.
- [`agents.entries.<id>.default` is retired](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/commands/doctor/shared/legacy-config-migrations.runtime.entries.ts). Both `true` and `false` invalidate the entire configuration. Multiple agents require `agents.ownership: "explicit"`. With that setting, the list can't be empty.
- An agent's own `workspace` takes precedence. Otherwise, a single agent [inherits the default workspace](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-scope-config.ts#L497-L520). With multiple agents, each uses a directory named after its ID under `agents.defaults.workspace`, or `~/.openclaw/workspace-<id>` if you omit that directory.
- [`identity.avatar`](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/validation-core.ts#L214-L267) can be empty, an HTTP(S) URL or a `data:` URI. Local paths resolve from the agent's workspace and must stay inside it after resolving `.` and `..`. [Paths that start with `~` and other URI schemes](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/shared/avatar-policy.ts#L19-L54) invalidate the configuration. Layerglass doesn't open images during a scan.
- Instructions, skills and plugins in a workspace apply only to agents that use it. The Gateway [looks for internal hooks only in the default agent's workspace](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/gateway/server-startup-sidecars.ts#L96-L105). If there's no default agent, it uses `agents.defaults.workspace` or, if unset, the default workspace.
- When `contextInjection` is `never`, OpenClaw leaves bootstrap files out of the context. Otherwise it [counts files against the total budget](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/embedded-agent-helpers/bootstrap.ts#L329-L418) in UTF-16 code units, starting with `AGENTS.md`, then `SOUL.md`, `IDENTITY.md`, `USER.md` and `BOOTSTRAP.md`.

  Placeholders for missing files also count against the budget. A missing `USER.md` has no placeholder. OpenClaw stops adding file contents when fewer than 64 units remain.
- The per-file limit `bootstrapMaxChars` defaults to 20,000. The limit for `USER.md` is at most 4,000. The total limit `bootstrapTotalMaxChars` defaults to 60,000.

  An agent's own limits take precedence. For long files, OpenClaw usually [keeps the beginning and end](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/embedded-agent-helpers/bootstrap.ts#L123-L274). It may also keep a summary of the rules in `AGENTS.md`. Layerglass marks affected files **Unconfirmed** if the length after truncation is uncertain and affects the next file, or if the outcome differs between agents sharing a workspace.
- [`bootstrap-extra-files`](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/workspace.ts#L886) appends bootstrap files from the workspace in configuration order. OpenClaw sorts matches for each glob by path and removes duplicates. Layerglass doesn't register memory files.
- OpenClaw no longer reads the legacy files `TOOLS.md` and `HEARTBEAT.md`.

Sources · [Multiple agents](https://docs.openclaw.ai/concepts/multi-agent) · [Agent roster](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.agents.ts) · [Workspace locations](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-scope-config.ts) · [Character limits](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/bootstrap-budget.ts)

## Settings for the built-in agent

When OpenClaw runs the model itself, it also reads several `settings.json` files. Their format differs from the main configuration.

- OpenClaw first merges [enabled Claude Code plugin bundles](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-project-settings-snapshot.ts#L64-L126) into an empty object. It applies the result over personal settings, then applies project settings last. It merges objects field by field and replaces entire lists and scalar values. In a bundle, `null` can remove only values from earlier bundles. In project settings, `null` can remove personal and bundle values.
- Layerglass expands the keys listed in the [catalog](../../crates/layerglass-core/catalog/openclaw/agent.json). The type definition also includes keys for the theme, editor and `mcpServers`, but [no code reads them](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/sessions/settings-manager.ts). Layerglass marks them **Not read**. The same applies to `shellPath` and `shellCommandPrefix`.
- OpenClaw ignores project settings when `agents.defaults.embeddedAgent.projectSettingsPolicy` is `ignore`. If personal and project settings point to the same file, Layerglass lists it once. Personal settings still take part in the merge.
- If the main configuration sets `enabled` or `keepRecentTokens` under `agents.defaults.compaction`, [the main configuration takes precedence](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-settings.ts#L8).
- OpenClaw has [retired](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/sessions/settings-manager.ts#L14) `queueMode`, `websockets`, the object form of `skills` and `retry.maxDelayMs`. It [checks personal and project settings separately](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-project-settings.ts#L32-L71), even when it ignores project settings. It checks retired keys from bundles only in the final merged settings. If a check fails, the agent can't start a session.
- OpenClaw treats an empty file, a file with a syntax error or a file whose contents aren't an object as absent.
- If agents share settings but the outcome differs, Layerglass marks the settings **Unconfirmed** and points to the file that makes the difference.

Sources · [Configuration migrations](https://docs.openclaw.ai/gateway/doctor/config-migrations) · [Retries](https://docs.openclaw.ai/concepts/retry) · [Where OpenClaw reads settings](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-project-settings-prepared.ts) · [Agent directory](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-scope-config.ts#L583)

## Skills

- Use [`/skill <name>`](https://docs.openclaw.ai/tools/slash-commands) to invoke a skill. `user-invocable: false` disables the user command. `disable-model-invocation: true` removes the skill from the model's prompt. The switches work independently.
- When names match, the workspace's `skills` directory takes precedence, followed by its `.agents/skills`, `~/.agents/skills`, `~/.openclaw/skills`, built-in skills, plugin skills and `skills.load.extraDirs`. Within that last list, later entries take precedence.
- `skills.entries.<name>.enabled: false` disables a skill. It still blocks lower-priority skills with the same name.
- `agents.defaults.skills` and `agents.entries.<id>.skills` match skills by name. An agent's own list replaces the entire default list.
- `SKILL.md` requires a `description`. If you omit the name, OpenClaw uses the directory name. Skills with invalid front matter don't load.
- Layerglass checks operating system and configuration requirements in `metadata.openclaw`. By default, both skills and hooks treat the two browser switches as on. Only hooks treat `workspace.dir` as satisfied by default. Layerglass marks skills that require a program or environment variable **Unconfirmed**.
- If one agent uses a skill and another overrides it with its own skill of the same name, Layerglass marks the shared skill **Unconfirmed** and points to the overriding copy.
- OpenClaw [sorts each source by relative directory name](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/loading/skill-root-discovery.ts#L667) and [loads only the first 200 valid skills](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/loading/skill-root-loader.ts#L244) by default. You can change the limit with `skills.limits.maxSkillsLoadedPerSource`.
- The search extends 6 levels below each source. In additional directories whose name isn't `skills`, it extends only 2 levels.
- Skill directories in personal sources can link elsewhere. In workspaces and additional directories, links must stay within the source unless you list the targets in `skills.load.allowSymlinkTargets`.

Sources · [Skills](https://docs.openclaw.ai/tools/skills) · [Source order](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/loading/workspace-skill-sources.ts) · [Discovery](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/loading/skill-root-discovery.ts) · [Front matter](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/packages/markdown-core/src/frontmatter.ts) · [Runtime requirements](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/shared/config-eval.ts) · [Agent skill lists](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/discovery/agent-filter.ts)

## MCP

The node provides the servers in [`nodeHost.mcp.servers`](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-support.ts#L246). Names can't be empty or have leading or trailing spaces. Layerglass lists these servers separately from Gateway servers.

- The [default transport](https://docs.openclaw.ai/cli/mcp/transports) depends on the declaration. A `command` alone selects stdio. A `url` alone selects SSE. The details pane shows the default.
- Servers in `mcp.servers` take precedence over plugin servers with the same name.
- If you specify both a command and a URL, the Gateway [uses the command](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/mcp-transport-config.ts) and only issues a warning. `openclaw config validate` requires [exactly one](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/validation-plugin-rules.ts#L121-L124). If you omit both, Layerglass flags the missing transport on that server alone.
- OpenClaw has renamed legacy keys such as `disabled`, `timeout` and `workingDirectory`. Using those names invalidates the entire configuration.

Sources · [MCP](https://docs.openclaw.ai/tools/mcp) · [Server schema](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.mcp-server.ts) · [Transports](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/mcp-transport-config.ts)

## Hooks

- By default, an agent handles [persistent session mappings](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.root-shape.ts#L495-L516). Each mapping needs its own `sessionKey`, a `hooks.defaultSessionKey` or a `transform`. Omitting all three invalidates the entire configuration even when webhooks are off. This requirement doesn't apply to `action: "wake"`.
- `hooks.enabled` controls webhooks, which are off by default. Turning them on [requires a token](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/gateway/hooks.ts#L87-L100). If the token is missing or contains only whitespace, the Gateway can't start. Layerglass flags only `hooks.enabled`. The main configuration remains valid.

  `hooks.internal` controls hooks inside the Gateway. The two switches work independently.
- By default, you must name internal hooks in `hooks.internal.entries` for them to load. OpenClaw also considers hooks you haven't listed if you set `enabled: true` without naming any hooks or if you specify additional directories.
- You must set `enabled: true` for each workspace hook. Workspace hooks can't override hooks from other sources with the same name.
- Hooks in additional directories and the configuration directory take precedence over plugin hooks with the same name. When all hooks can load, plugin hooks follow only the plugin's switch. In that case, setting `enabled: false` on an individual plugin hook has no effect.
- Each hook directory needs `HOOK.md` and one of `handler.ts`, `handler.js`, `index.ts` or `index.js`. You must list events in `metadata.openclaw.events`.

  The details pane shows the [first handler found](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/hooks/discovery.ts#L91-L110) in that order. Under `metadata.openclaw.requires`, `bins` lists required programs and `env` lists environment variable names. At least one program in `anyBins` must be present. Layerglass doesn't query the local environment. Hooks in symbolically linked directories don't load.

Sources · [Hooks](https://docs.openclaw.ai/automation/hooks) · [Hook sources](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/hooks/workspace.ts) · [Precedence and switches](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/hooks/policy.ts) · [Selection](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/hooks/configured.ts)

## Plugins

Plugins come from `plugins.load.paths`, the workspace's `.openclaw/extensions` and `~/.openclaw/extensions`. Plugin directories can be symbolic links. OpenClaw loads each directory in just one format, checking in this order.

1. If `openclaw.extensions` in `package.json` lists entry points, the directory is a native plugin with an `openclaw.plugin.json` manifest.
2. A `plugin.json` file in `.codex-plugin`, `.cursor-plugin` or `.claude-plugin` identifies a bundle in the corresponding format.
3. A directory with `openclaw.plugin.json` and an entry point named `index.ts`, `index.js`, `index.mjs` or `index.cjs` is a native plugin. Without an entry point, it doesn't load.
4. A top-level `plugin.json` with `$schema` set to the Agent Plugins 1.0.0 schema identifies an Agent Plugins bundle.
5. Default contents such as `skills`, `commands`, `agents` or `.mcp.json` identify a Claude Code bundle without a manifest. The directory name serves as the ID.

These rules determine which plugins load and which take precedence.

- If a package has multiple [entry points](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/package-entry-resolution.ts#L324), Layerglass shows each as `<id>/<filename without extension>`. Files specified for individual entries in `runtimeExtensions` take precedence. A missing entry point disables the plugin. If you omit the runtime file for a TypeScript entry point from a configured or personal source, OpenClaw looks for a compiled file first.
- The [Unix permission check](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/discovery.ts#L131) covers both the plugin directory and its entry file. The current user or root must own each one. World-writable directories and entry files don't load. OpenClaw skips this check on Windows.
- Native manifests require `id` and `configSchema`. OpenClaw derives bundle IDs from names by converting them to lowercase and replacing spaces and punctuation with hyphens.
- OpenClaw checks `plugins.enabled`, `plugins.deny`, `plugins.entries.<id>.enabled` and `plugins.allow` in that order. Workspace plugins are off by default.
- Only the memory plugin selected by `plugins.slots.memory` is enabled. The default is the built-in `memory-core`.
- For plugins with the same ID, `plugins.load.paths` takes precedence, followed by plugins installed through the CLI and then workspace plugins.
- If a plugin is off, none of its contents load.

Each plugin can provide the following items.

| Contents | Location | When names match |
| --- | --- | --- |
| Skills | Native plugins use only directories listed under `skills` in the manifest. The Codex manifest replaces the default `skills` directory. Claude Code and Cursor manifests add to it. Agent Plugins checks only the first level of `skills`. | Built-in skills take precedence over plugin skills, which take precedence over additional directories. Among plugins, the first match wins. |
| Commands | Claude Code and Cursor use `commands`. Cursor also uses `.cursor/commands`. Each `.md` file defines one command. | OpenClaw converts names to lowercase and replaces characters other than letters and digits with underscores. Type `/<command-name>` to run a command. |
| Hooks | Codex uses the `hooks` directory. Claude Code uses directories listed under `hooks` in the manifest. Each hook is a directory with a `HOOK.md` file. | See Hooks above. |
| MCP | Native manifests use `mcpServers`. Agent Plugins uses `mcp.json`. Other formats use `.mcp.json` and `mcpServers` in the manifest. | OpenClaw merges the file and manifest for each bundle, then excludes servers with `enabled: false`. It merges servers with the same name across bundles field by field. Servers in `mcp.servers` replace those with the same name. |
| Default settings | [`settings.json`](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/agent-project-settings-snapshot.ts#L34) at the root of a Claude Code bundle | See Settings for the built-in agent. |
| LSP servers | Claude Code's `.lsp.json` and the files listed under `lspServers` in the manifest | OpenClaw merges them field by field. |

- Choose **Language servers** in the sidebar to see these declarations. If you specify only a URL, Layerglass flags the missing launch command. [OpenClaw runs only stdio servers](https://docs.openclaw.ai/plugins/bundles#embedded-openclaw-lsp). You can also see unsupported transports with `openclaw plugins inspect <id>`.
- Paths in the manifest must stay within the plugin directory.
- Bundle commands load only if the main configuration specifies at least one setting under `plugins`. If the agent has a skill list, the command must also be on it. Setting `user-invocable: false` in the front matter prevents you from invoking the command directly.
- A native plugin server can use `enabledByConfig` to name the plugin setting that turns it on. The server stays off unless that setting is `true`.
- An Agent Plugins `mcp.json` file must specify its format. Each server needs a `type`. The command must be a program name or a `./` path within the plugin. OpenClaw skips only the invalid entry.
- OpenClaw detects Claude Code's `hooks/hooks.json`, Cursor's `.cursor/hooks.json` and single-file subagents without using them. Layerglass marks them **Not read**.

Sources · [Plugins](https://docs.openclaw.ai/tools/plugin) · [Discovery](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/discovery.ts) · [Activation](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/config-activation-shared.ts) · [Plugin bundles](https://docs.openclaw.ai/plugins/bundles) · [Manifests](https://docs.openclaw.ai/plugins/manifest) · [Bundle formats](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-manifest.ts) · [Commands](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/discovery/command-specs.ts) · [Plugin MCP servers](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-mcp.ts) · [Plugin language servers](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/bundle-lsp.ts) · [Merging with the configuration](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/bundle-mcp-config.ts)

## Sessions

Layerglass reads the working directory, timeout in seconds and background status from [background commands](https://docs.openclaw.ai/background-process). It shows the agent ID and requested model from [subagent requests](https://docs.openclaw.ai/gateway/cloud-workers/dispatching-a-session). Assistant messages supply the model provider and the context of the latest request. Layerglass shows compaction counts, web page status and truncation flags only when the corresponding fields are present. Checks for these fields use only fictional samples. The message structures examined showed no commands or results for individual hook runs.

Following the [official session documentation](https://docs.openclaw.ai/concepts/session), Layerglass reads a copy of the local Gateway's `~/.openclaw/agents/<agent>/agent/openclaw-agent.sqlite`.

Layerglass follows the [database schema](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/state/openclaw-agent-schema.sql) and the [current branch projection](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/sessions/session-accessor.sqlite-projection-read.ts). It reads records in session window and current branch order and uses event sequence numbers to locate details when you expand an event. It omits windows with no active branch records and automated tasks. The session header supplies the working directory. Windows, nodes and events supply the channel or creation method, reasoning effort and privilege elevation level.

Layerglass groups subagents by parent session ID and uses the session key to match each one to the call that started it.

The [event store](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/sessions/transcript-payload.ts#L415-L472) compresses some messages with Zstandard. The [4 MiB limit](../security-model.md#limits) applies separately to each event's original text, compressed data and decompressed contents. Layerglass also checks the actual byte count after decompression.

Layerglass counts oversized, corrupt or missing events and events with a length mismatch as unreadable, then moves on to the next event. It reads only active events in the local database. It skips remote Gateways, agent directories in other locations, the older JSONL format, separate cold archives and sessions held only in memory.

Layerglass distinguishes user, system and cross-session messages by [source](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/sessions/input-provenance.ts). It treats [runtime context](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/packages/llm-core/src/types.ts#L317-L353) as an automated message. [Forwarded subagent results](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/shared/transcript-only-openclaw-assistant.ts#L98-L110) retain their source and don't count as model changes. Layerglass extracts only answers from the [question tool](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/tools/ask-user-tool.ts#L318-L346). It also counts [comments on approval requests](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/bash-tools.exec-approval-request.ts#L71-L82) as answers when you reject a command.

Layerglass shows reasoning and replies separately in [model messages](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/packages/llm-core/src/types.ts). It counts usage once per reply ID and treats cache writes as ordinary input. Costs, exit codes and rejection status appear only when explicitly recorded. Edits show the text replacements. For whole-file writes, Layerglass can't count old lines if the record contains only the new contents.

For patches that span multiple files, Layerglass registers the [files the tool confirms](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/apply-patch.ts#L568-L630) and counts lines added and removed from [each file's patch section](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/apply-patch-parse.ts#L70-L137). It lists only the file if it can't parse the section or if a deletion lacks the original file contents. The system prompt report lacks the full text of rule files at the time of the session. The Git commit and branch remain unconfirmed.

We checked task filtering with the 2026.12.21 CLI and a simulated local model. During the run, `agent exec` wrote to SQLite in a temporary directory. In these checks, normal completion, failure and cancellation all left the configuration directory without any new sessions.

We placed a copy of the live database in the test agent's directory. Layerglass recognized `[Layerglass task]` at the start of the first user message and showed an empty list. Replacing only that marker made one session appear.

Records from everyday Gateway use still need verification. Checks for other event types use [fictional samples](../../crates/layerglass-core/tests/sessions/openclaw_sessions.rs).

## One-off reviews and edits

The [macOS packaging script](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/scripts/package-mac-app.sh#L553-L554) puts the runtime in `OpenClaw.app/Contents/Resources/runtime`. The [official verification script](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/scripts/verify-mac-runtime.mjs#L18-L32) checks Bun, the CLI script and the SQLite library.

Layerglass uses the [same environment](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/scripts/verify-mac-runtime.mjs#L67-L78) and the bundled `bin/bun` to [run](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/scripts/verify-mac-runtime.mjs#L326-L344) `lib/node_modules/openclaw/openclaw.mjs`. It points `OPENCLAW_SQLITE_LIBRARY` to the bundled `lib/libsqlite3.dylib` and sets `OPENCLAW_NO_RESPAWN=1`. If any file is missing, it keeps looking for a standalone CLI.

Layerglass runs [`agent exec`](https://docs.openclaw.ai/cli/agent#agent-exec) locally without going through the Gateway. We checked this with OpenClaw 2026.12.21 from npm, a temporary home folder and a simulated local model service.

The model received the full instructions from standard input as a user message. OpenClaw prepended a timestamp. Layerglass reads suggestions from `final` in the [execution result](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/commands/agent-exec-result.ts).

`toolSummary` lists tools only at the end of the run. It includes failed calls and omits file paths.

Layerglass disables hooks, plugins and tool search for each run. OpenClaw [merges overrides in order and validates the result](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/commands/agent-exec-input.ts#L132-L161). [Merging an empty object preserves existing keys](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/infra/deep-merge.ts#L20-L48), so Layerglass passes `--config-override` twice to set `mcp.servers` to `null` first and then replace it with an empty object.

Neither reviews nor edits triggered the test MCP service, internal hooks or plugins.

- During review, Layerglass allowed only `read`. The model saw `read` and `skills_read`. When it requested `write` and `exec` directly, both replies said the tool couldn't be found. The project files and the rule and settings files in the configuration directory kept their original contents and modification times.
- After acceptance, the model also saw `write`, `edit` and `apply_patch`. It used `edit` to change the project's `AGENTS.md` and `skills/demo/SKILL.md` and the global `~/.openclaw/workspace/AGENTS.md`.

  Layerglass recorded a diff for each file. After undo, each matched the original byte for byte. OpenClaw's configuration doesn't register projects, so the test passed the project directory directly to the **Improve** backend.
- If no account is configured or the service returns 401 or 429, the CLI may report only `exception`. Layerglass uses the original error text to distinguish sign-in problems from quota issues. When the simulated service kept returning 429, the CLI retried 15 times under the default settings before stopping. The summary omitted the time the service gave for recovery.
- When the connection was refused, the program returned `timeout` and exit code 2. The original error explicitly said the connection failed. Layerglass suggests checking the network and keeps the original text. Canceling a review removes the task. Stopping an edit leaves a message explaining that it stopped. If a reply has the wrong format, Layerglass reports that it can't read it.

Layerglass enables `tools.fs.workspaceOnly` for a single workspace. It broadens read access for reviews across projects. If the path to a rule you're editing resolves outside the workspace through a symbolic link, Layerglass disables `workspaceOnly` for that run. The tool can then write outside the workspace, and only the instructions limit which files it edits.

Checks with the actual program still need to cover writes through links across directories, the desktop runtime, real accounts and models that depend on plugins.

## Differences from the tool

| ID | What OpenClaw does | What Layerglass shows |
| --- | --- | --- |
| OW-1 | Records plugins and hooks installed through the CLI in `state/openclaw.sqlite` | Skips this installation database. Marks internal hooks you haven't explicitly named **Unconfirmed**. The same applies to plugins with the same ID in the workspace and configuration directory. |
| OW-2 | Includes built-in skills, hooks and plugins | Lists only those with an explicit switch in the configuration. Leaves precedence over skills with the same name unresolved. |
| OW-3 | Accepts Claude Code bundles without a manifest | Locates the plugin by the first file it can open in the bundle. If there are only empty directories and no file to register, it can't list the plugin separately. |
| OW-4 | Can list several hooks in one directory in `package.json` | Lists the hooks and indicates that it hasn't checked their loading conditions. |
| OW-5 | Accepts workspaces and additional directories anywhere on the machine. Workspace plugins can link elsewhere. | Reads only regular directories under the home folder and skips links that lead outside the workspace. Marks both cases **Unconfirmed**. |
| OW-6 | Can change where it reads files based on `OPENCLAW_HOME`, `OPENCLAW_PROFILE`, `OPENCLAW_INCLUDE_ROOTS` and launch options | Applies the [default include scope](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/includes.ts#L398-L413). Marks includes outside the main configuration directory **Invalid declaration** without opening the target. |
| OW-7 | Lets channels and plugins define their own schemas and has dedicated checks for some fields | Skips custom channel and plugin fields. Doesn't check whether channels exist or whether plugins referenced by slots are installed. Doesn't run [rules plugins register for model parameters](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/schema.ts#L319-L339). May miss some invalid addresses, paths, times and regular expressions. |
| OW-9 | Expands globs in the workspace | Limits the directory depth and scan budget. Skips hidden directories, directory links and private content. |
| OW-10 | Sorts skill directories by the host locale and limits the number of candidate directories | Marks the result **Unconfirmed** if truncation involves non-ASCII names or the candidate directory count exceeds the limit. |
| OW-12 | Sets no size limit on front matter | Reads only the first 4 KiB of the file. Marks longer front matter **Unconfirmed**. |
| OW-14 | Appends `_2` to the second of two commands with the same normalized name. Treats `SKILL.md` in a `commands` directory as both a skill and a command. | Shows both normalized names without the suffix. Lists `SKILL.md` only as a skill. |
| OW-15 | Can use a different working directory for a session or run it through another tool such as Claude Code or Codex | Evaluates the built-in agent's settings using the working directory in the main configuration. |
| OW-16 | The documentation says subagents and output styles load as skills. The [source code](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/skills/loading/skill-root-discovery.ts) recognizes only `SKILL.md`. | Follows the source code and marks individual `.md` files **Not read**. |
| OW-17 | Generates [`models.json`](https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/agents/models-config.core.ts) in the agent directory and preserves providers and addresses you add by hand | Skips this file and lists only providers in the main configuration. |
| OW-18 | Checks relationships between fields, renamed keys and address formats against the entire merged configuration | Marks errors from these checks **Unconfirmed** if an unread `$include` might add more to that section. Still flags errors it can confirm from the schema. |
