# 0001 One module per tool

Accepted. Each tool explains its own loading rules. Shared code handles restricted reads and puts the results together.

## Context

Claude Code and Codex may load the same skill under different conditions. If precedence, trust and switches lived in shared code, a change in one tool could affect another. And if a file was missed, it would be hard to tell which results could still be trusted.

## Decision

The scanner calls each `ToolAdapter` in the [registry](../../crates/layerglass-core/src/tools/mod.rs). Tool modules never refer to one another. Each tool describes how to recognize its installation, its configuration, projects, sessions and one-off commands. Shared code never branches on a tool's name.

- Claude Code and Codex have their own configuration layers, plugins and project approval, so they implement the interface directly.
- The other five tools register their sources file by file and only implement [`FileRules`](../../crates/layerglass-core/src/tools/file_tool/mod.rs). `FileTool` handles configuration folders, project trust and reports for all of them.

Shared code covers restricted directory traversal, format parsing and comparing MCP servers. Each tool uses `TreeRules` to set the depth, hidden directories and link rules, and decides which item takes precedence when names collide.

## Consequences

[Layering tests](../../crates/layerglass-core/tests/architecture/module_boundaries.rs) check the direction of dependencies between the [core directories](../../ARCHITECTURE.md#configuration-and-sessions).

| Boundary | Why |
| --- | --- |
| `search` may use the tool registry | Search needs the names of the tools. |
| Tools may call `rules` | These rules only look at report data. Tools also use them to compare items with the same name. |
| `scan` hands over to `reading` through `Builder`, and gets `Collected` back after the read | The scanner doesn't need to know file details, and the reading code doesn't need to know a specific tool. |
| `model` depends on no other internal module | Every layer shares its types and stable IDs. |

When a source can't be read, the report records the kinds and the precedence it affects. Only conclusions that the source could override become less certain. Status, reason, scope and content kind reach Swift as enums. The interface turns them into text with exhaustive `switch` statements, so a new reason without a case fails to compile.

To add a tool, follow [Adding a tool](../adding-a-tool.md). When only the structure changes, the [fixed reports](../testing.md#fixed-reports) must match byte for byte.
