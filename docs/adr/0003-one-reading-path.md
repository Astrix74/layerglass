# 0003 One reading path for all seven tools

Accepted. Lists, original text, search and effective values all come from the same version of a file. Each tool keeps its own loading rules.

## Context

If a scan kept only text with its credentials masked, it would be hard to locate keys, show an original value on request or explain a merged result later. The command of one server can be written as a list or split into `command` and `args`. The interface shouldn't have to interpret that again for every tool.

## Decision

`Registered` checks whether a file can be read right now, including access, links, hard links and version. The tool names the syntax, marks where items and fields are and what they mean, and explains whether they're used. Shared code then parses the file, masks secrets, marks up the original text, searches it and displays it.

Two types of item remain. Plugins, managed policies and project approval in Claude Code and Codex need types of their own, because a single status would lose information. The other five tools use `Declaration`. Both types share values, fields, references and views.

## Consequences

- [Taking values by position](../specs/reading.md#taking-values-from-the-original-text) means the interface doesn't need to know a tool's key names. Keys without special rules or descriptions are listed too, and merged results follow the [status of each item](../specs/configuration.md#find-out-why-a-setting-has-no-effect).
- When a file has a syntax error, its text appears only if secrets can be masked reliably. Each tool decides whether Markdown front matter is usable. ZCode, for example, allows an unquoted colon in a description. The [security model](../security-model.md#how-each-format-is-handled) lists the exceptions for each format.
- The five tools that use `Declaration` share the text and version from a single read, although rules and reports still parse it once each. A full scan has to meet the [performance targets](../acceptance/configuration.md#performance).

The [coverage checklist](../acceptance/coverage.md) lists what each tool must provide. If a tool genuinely lacks a feature, document why. Check every change in behavior against the [fixed reports](../testing.md#fixed-reports).
