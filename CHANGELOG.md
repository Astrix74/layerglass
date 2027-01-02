# Changelog

Layerglass follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/).

## [Unreleased]

First public release.

### Inspect configuration

- Browse personal and project settings for Claude Code, Codex, Kimi Code, OpenCode, ZCode, OpenClaw and Antigravity CLI on macOS.
- Trace settings, instructions, skills, MCP servers, subagents, hooks and plugins to their files. See which entries are likely to load and why others are skipped.
- Follow imports, symbolic links and overrides. Find files shared by several tools.
- See the configured provider and the last account details saved by Claude Code or Codex. If the account is unavailable, the overview explains why or tells you where to check.
- Read setting descriptions in English or Simplified Chinese and follow links to official documentation.
- Locate invalid files, missing scripts and misplaced values. Jump to the source line when available.
- Search one tool or include all tools and projects.

### Revisit sessions

- Filter sessions by project. Search messages, replies and step titles.
- Follow the timeline of messages, reasoning, edits and commands. Inspect recorded output, hooks, durations and exit codes.
- Check working time, tokens by model, cost, changed files and loaded instructions when recorded. See which skills, MCP servers, subagents and hooks ran.
- Copy a command to resume supported sessions in Terminal.

### Improve rules

- Ask the original tool to review selected sessions. Follow each suggestion back to a quote from the conversation.
- Discuss a draft, edit it yourself or restore an earlier version. Choose a project or all projects when available.
- Accept a change, inspect the diff and undo backed-up edits. Check whether later reviews found the same issue.
- Schedule reviews of new activity for one project or an entire tool configuration. You decide which suggestions to accept.

### Privacy and updates

- Recognized credentials stay masked in sessions. You can reveal them in configuration files.
- Use **Check for Updates…** to find and install updates from the app.
