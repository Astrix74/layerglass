<p align="center">
  <img src="docs/images/icon.png" width="96" height="96" alt="">
</p>
<h1 align="center">Layerglass</h1>
<p align="center">See which configuration your AI coding tools will use, and turn repeated reminders into rules.</p>
<p align="center">English · <a href="README.zh-CN.md">简体中文</a></p>
<p align="center">
  <a href="docs/install.md"><img alt="macOS 26+" src="https://img.shields.io/badge/macOS-26%2B-24292f"></a>
  <a href="LICENSE"><img alt="GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-blue"></a>
  <a href="https://github.com/Astrix74/layerglass/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Astrix74/layerglass/actions/workflows/ci.yml/badge.svg"></a>
</p>

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/configuration-en-dark.webp">
    <img src="docs/images/configuration-en-light.webp" alt="OpenCode lists a skill as Overridden. The Overridden by field points to the file that takes precedence.">
  </picture>
</p>

Claude Code, Codex and OpenCode each have their own configuration files and loading order, and project settings can override personal ones. Layerglass is a Mac app that brings the rules, skills, MCP servers and hooks of seven tools into one window. It shows which file each one comes from and whether it's expected to take effect.

If you keep repeating the same reminder, such as "this project uses pnpm", ask your tool to review those sessions and draft a rule. It edits your files only after you accept.

[Supported tools](#supported-tools) · [Installation](#installation) · [Privacy](#privacy) · [User guide](docs/guide.md)

## Features

### Inspect your configuration

- **Trace a setting or skill.** Jump to the file that defines it and see what overrides it.
- **Find shared files.** Search with ⌘K and check **Sharing** to see which tools an edit could affect.
- **Catch configuration errors.** Open **Health** to find invalid values, broken links and missing scripts.
- **Revisit a session.** In **Improve**, compare the rules the tool logged with the edits it made and the commands it ran.

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/session-en-dark.webp">
    <img src="docs/images/session-en-light.webp" alt="A session timeline groups file edits, commands and results under the message that prompted them.">
  </picture>
</p>

### Improve your rules

- **Find recurring problems.** Select sessions for your tool to review and follow its suggestions back to your own words.
- **Refine a rule.** Choose a project or global draft when available, then edit it yourself or ask for a rewrite.
- **Review changes.** Inspect the diff after each accepted edit and undo changes that can be safely restored from backup.
- **Schedule reviews.** Each daily or weekly review picks up where the last scheduled check left off.

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/suggestion-en-dark.webp">
    <img src="docs/images/suggestion-en-light.webp" alt="A suggestion card shows the reason, two quotes from earlier sessions, the line to add to CLAUDE.md and the Reject and Accept buttons. In the column beside it, a message asks to mention npx too, and Claude Code answers with a second draft.">
  </picture>
</p>

## Supported tools

With any of the seven tools, you can inspect settings, revisit sessions and turn review suggestions into rule changes. Each name links to that tool's loading order and known limits.

| Tool | Rules checked against | Reviews and edits |
| --- | --- | --- |
| [Claude Code](docs/tools/claude-code.md) | 2.1.358 | Tested with a simulated service, real account pending |
| [Codex](docs/tools/codex.md) | 0.180.0 | Tested with a real account |
| [Kimi Code](docs/tools/kimi.md) | 2.11.0 | Tested with a real account |
| [OpenCode](docs/tools/opencode.md) | 2.6.7 | Tested with a real account |
| [ZCode](docs/tools/zcode.md) | 4.2.1 | Tested with a real account |
| [OpenClaw](docs/tools/openclaw.md) | 2026.12.21 | Tested with a simulated service, real account pending |
| [Antigravity CLI](docs/tools/antigravity.md) | 1.6.4 | Tested with a simulated service, real account pending |

Layerglass works from the files on your Mac. Launch options, environment variables and permissions can change what a live session does.

## Installation

Layerglass runs on macOS 26 or later on Apple silicon and Intel Macs.

> [!NOTE]
> [Build from source](CONTRIBUTING.md#first-build) until the first ZIP is available. Then follow these steps.

1. Download `Layerglass.zip` from the [latest GitHub release](https://github.com/Astrix74/layerglass/releases/latest).
2. [Verify the SHA-256 checksum](docs/install.md#verify-the-checksum). Stop if you don't trust the source or the values differ.
3. Unzip the app, drag it to Applications and open it there.
4. Apple hasn't notarized Layerglass. If macOS can't verify it, follow the [first launch instructions](docs/install.md#first-launch).

## Privacy

- Layerglass reads settings and sessions offline without changing the originals or starting your coding tools.
- Layerglass runs your tool when you start a review, send a message about a suggestion, request a draft or accept a suggestion.
- Your tool may use your quota and send session excerpts, paths and rules to your model provider, including material from other projects.
- When you accept a suggestion, Layerglass backs up the listed files on your Mac and stops if a backup fails.
- Layerglass masks recognized credentials before saving suggestions locally, but file backups may contain unmasked secrets.

## Documentation

Read the [security policy](SECURITY.md) for tool permissions and backup limits, or browse the [documentation index](docs/README.md).

## Contributing

[Report a bug, flag an incorrect rule or suggest a feature](https://github.com/Astrix74/layerglass/issues/new/choose). Please [report vulnerabilities privately](SECURITY.md#reporting-a-vulnerability). To work on the app, see [Contributing](CONTRIBUTING.md).

## License

Layerglass is licensed under [GPL-3.0-only](LICENSE). This independent project has no affiliation with or endorsement from the makers of the tools it supports. Product names belong to their owners.
