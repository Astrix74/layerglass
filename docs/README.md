# Layerglass documentation

## Use Layerglass

- [Overview](../README.md) shows the app, the tools it supports and which versions we checked.
- [Installation](install.md) walks you through verifying the ZIP, opening the app, updating and removing local data.
- [User guide](guide.md) explains how to trace a setting, revisit a session, review suggestions and undo changes.
- [Security policy](../SECURITY.md) explains when your tool runs, what it receives and how to report a vulnerability privately.
- [Changelog](../CHANGELOG.md) lists changes you'll see in each release.
- [Roadmap](roadmap.md) covers current limits, remaining release checks and future work.

## Understand how it works

- The [product specifications](specs/README.md) describe how the app should behave. The [configuration](acceptance/configuration.md), [Improve](acceptance/improve.md) and [coverage](acceptance/coverage.md) checklists say how each part is tested.
- [Architecture](../ARCHITECTURE.md) traces configuration reads, reviews and undo operations through the native clients and Rust libraries.
- [Security model](security-model.md) explains how file access, credential masking and backups are enforced and tested.

### Tool reference

Each page documents sources, precedence and known gaps.

| Tool | When to use this page |
| --- | --- |
| [Claude Code](tools/claude-code.md) | Trace instructions, memory and managed settings across directories. |
| [Codex](tools/codex.md) | Check project trust, instruction files and command rules. |
| [Kimi Code](tools/kimi.md) | Check project discovery, plugins and administrator policies. |
| [OpenCode](tools/opencode.md) | Compare configuration sources and resolve duplicate skills or commands. |
| [ZCode](tools/zcode.md) | Trace model and provider settings back to their files. |
| [OpenClaw](tools/openclaw.md) | Check which workspace and skills belong to an agent. |
| [Antigravity CLI](tools/antigravity.md) | Check how trust, manifests and rules affect loading. |

## Contribute

- [Contributing](../CONTRIBUTING.md) explains how to build the app, report a bug and submit a pull request.
- [Code of conduct](../CODE_OF_CONDUCT.md) describes community expectations and how to report misconduct.
- [Code style](code-style.md) covers naming, file layout, accessibility and interface text.
- [Adding a tool](adding-a-tool.md) explains how to document a tool's behavior, implement its rules and test them.
- [Testing](testing.md) helps you choose checks, compare results with a tool and run Mac UI tests.

### Design decisions

These records explain the reasons behind the project's structure.

- [One module per tool](adr/0001-tool-modules.md) explains where tool-specific rules belong.
- [Repository standards](adr/0002-repository-standards.md) describe how the project organizes documentation, tests and releases.
- [Shared reading path](adr/0003-one-reading-path.md) explains how search and file views use the same sources.
- [Improve](adr/0004-improve-module.md) explains why reviews and edits run separately from browsing.

## Maintain and release

- The [version list](tools/versions.json) records the versions checked, update sources and supporting evidence.
- [Catalog maintenance](adding-a-tool.md#maintaining-the-catalog) covers updating bilingual descriptions when upstream settings change.
- [Mac release guide](releasing.md) takes you from testing the final ZIP to signing updates and verifying the public download.
