# Product specifications

**Configuration** uses local files to predict which rules a tool will use. In **Improve**, you can check what happened in actual sessions and decide whether to change those rules.

| What you want to know | Where to look |
| --- | --- |
| What carries over when you switch projects, tools or tabs | [Mac windows and preferences](window.md) |
| How to check effective values, find problems and trace items back to the original text | [Configuration](configuration.md) |
| How Layerglass finds files, determines precedence, checks versions and refreshes results | [How configuration is read](reading.md) |
| How Layerglass reconstructs messages and actions, then calculates usage | [How sessions are read and counted](sessions.md) |
| What the tool receives, which suggestions you can trust and when you can undo changes | [Reviews, edits and undo](reviews.md) |
| How to filter sessions, discuss suggestions, revise drafts and check results | [The Improve pages](suggestions.md) |
| How to install Layerglass and what an update preserves | [Installation and updates](updates.md) |

## Terms

| Term | Meaning |
| --- | --- |
| Scope | **This Mac** or the project you select at the top of the window. In a suggestion, use **Apply to** to choose between project and personal rules. |
| Client | A particular installation of a tool, such as a command-line program or desktop app. |
| Configuration folder | The folder that holds the personal configuration for the tool you're inspecting or running. |
| Source | A file or record you can trace a configuration item back to. Several paths can lead to the same file. |
| Item | A setting, skill or other entry in a configuration list. A tool may skip an item even if it appears in a file. |
| Load decision | Layerglass uses the current scope, load order and trust requirements to predict which copies the tool will use or skip. If it can't tell, it identifies the missing evidence. |
| Report | The sources, load decisions and problems from one scan. |
| Snapshot | The report, file IDs and access permissions for one scan. Layerglass still checks permissions and the file version when you open the original text. |
| Turn | A user message and all replies and actions before the next user message on the timeline. See [Who said it](sessions.md#who-said-it) for which records count as user messages. |
| Draft | A saved version of a suggested change, including its scope and files. Layerglass saves a draft after the initial proposal and after each revision. |

## From specification to verification

[Architecture](../../ARCHITECTURE.md) explains how the code divides up the work. The [Security model](../security-model.md) covers access permissions and the limits of backups. See the [Tool reference](../README.md#tool-reference) for exceptions and the [Roadmap](../roadmap.md) for current support.

For acceptance checks, see [Acceptance: windows and configuration](../acceptance/configuration.md), [Acceptance: sessions, reviews and edits](../acceptance/improve.md) and [Kinds and tests for the seven tools](../acceptance/coverage.md). To verify the final package, follow [Verify the ZIP before upload](../releasing.md#verify-the-zip-before-upload).
