# Roadmap

## Current state

On a Mac, Layerglass shows configuration and sessions for [seven coding tools](../README.md#supported-tools). You can ask the tool that recorded the sessions to review them and edit rules, then inspect the diff and undo changes that have backups. See [Install Layerglass](install.md) for how to get the app today.

We've tested all seven tools with offline simulations. For Codex, Kimi Code, OpenCode and ZCode, we've also used real accounts in fictional projects to test reviews, edits to project rules and undo.

The README lists the versions we checked configuration rules against. Reviews and edits may use different versions. For example, the Codex tests described in [One-off reviews and edits](tools/codex.md#one-off-reviews-and-edits) used the command-line program bundled with ChatGPT.

Follow [Releasing the Mac app](releasing.md) to check the first release in three stages.

| Stage | What to check |
| --- | --- |
| Before the first release | Complete regression tests and the update rehearsal. Verify a fresh installation from the final ZIP. |
| After release | Download the public ZIP again and verify its checksum. |
| At the next release | Upgrade from the first release. Verify that the app is replaced, reopens and retains its data. |

## Known limits

- **Configuration and actual behavior.** Layerglass predicts what will load from local files. The environment, permissions and launch options can change what happens. See the [Tool reference](README.md#tool-reference) for differences between tools. When a version changes, follow [Comparing with the real tools](testing.md#comparing-with-the-real-tools) to check again.
- **Reviews and edits.** We've tested Claude Code, OpenClaw and Antigravity CLI with simulated services. Tests with real accounts are pending. We still need to verify the records OpenClaw leaves during everyday use of the Gateway and whether automatic reviews catch up after a physical Mac wakes from sleep.
- **Switching clients.** On a physical Mac, switching between the OpenCode command-line and desktop clients takes about half a second in either direction, above the target of 100 milliseconds.
- **First launch.** After a fresh virtual machine boots, the app takes more than a second to become interactive on first launch. The extra time compared with an empty window also exceeds the target. We still need to check cold starts on a physical Mac.
- **Reduce Motion.** With this setting on, switching pages in the virtual machine sometimes takes 110 to 170 milliseconds, above the target of 100 milliseconds. A native window takes 70 to 120 milliseconds under the same conditions.
- **Extended use.** After an hour of continuous interaction in the virtual machine, memory use at idle rose by 2.2 MiB, just above the 2 MiB target. We found no leaks. Most of the increase came from records the system toolbar retains until the window closes.
- **Windows.** The client currently offers only a configuration preview. It still needs a way to end a temporary preview. Reading file contents also needs to move to a background thread.

We've accepted the four performance gaps for the first release. They affect client switching, first launch, **Reduce Motion** and extended use. To check again, see [how we measure performance](testing.md#performance) and the [performance targets](acceptance/configuration.md#performance).

## Next steps

- Match actions in sessions to specific configuration items. Show how often skills, MCP servers, hooks and subagents run and when they fail.
- Estimate how much context each configuration item uses at the start of a session.
- Compare how different tools handle the same file and explain which rules conflict and which references no longer work.
- Flag misspelled hook event names and settings keys.

When you extend tool support, follow [Adding a tool](adding-a-tool.md) to verify how the tool reads its files and where Layerglass differs.
