# Working on Layerglass

Layerglass shows how AI coding tools are configured and what happened in their sessions. It can also ask the user's own tool to review sessions and suggest changes to their rules. This page is for coding agents. Setup, commands and the steps of a pull request are in [CONTRIBUTING.md](CONTRIBUTING.md).

Before a change, read the part that covers it:

| To change | Read first |
| --- | --- |
| What the app does | [Product specifications](docs/specs/README.md) and [roadmap](docs/roadmap.md) |
| Where code belongs | [Architecture](ARCHITECTURE.md) |
| How a tool's files are read | [That tool's page](docs/tools/) and [Adding a tool](docs/adding-a-tool.md) |
| Names, comments or the interface | [Code style](docs/code-style.md) |

## Changes and authorization

- Start each change from the latest `main` on a short-lived branch named after its type and topic, such as `fix/tab-order`. Nothing is pushed straight to `main`.
- A pull request solves one problem. Moving code and changing behavior go in separate pull requests. Once checks and review pass, it's squashed into one commit and its branch is deleted.
- Write code, comments, docs, commits and pull requests in English. The app and the guides for its users also ship in Simplified Chinese.
- Commits and pull requests carry the user's name. Leave out `Co-Authored-By` and "Generated with" lines for tools.
- Merging, force-pushing, releasing and changing repository settings each need the user's authorization.
- Someone other than the author reviews every change. The user decides whether a feature is accepted.
- Keep the project small. Take up an idea or a review finding only if someone would run into it in ordinary use and it costs them something, such as a crash, lost data, a wrong effective configuration or a failed update. Turn down the rest instead of adding code for rare cases.
- Leave edits that were already in the working tree alone.
- When you finish, stop the processes you started and delete the temporary files, virtual machine clones, worktrees and merged branches you created. Trial builds go in `apps/macos/Build/Preview/`, which keeps only the latest.

## Rules that always hold

- When reading configuration and sessions, the core never writes files, uses the network or starts programs, not even to ask a tool for its version. To read a SQLite session database, the app works on a temporary copy in its own data folder.
- Files are opened by the IDs that a snapshot registered. The interface accepts no arbitrary path or command, and the user hands over a folder through the system dialog.
- Recognizable credentials are masked by default: values under names such as `token` or `password`, known key formats, private keys and authorization headers. Masked values stay out of logs, caches, search and review material, and Layerglass never sends them to an outside service. Don't add patterns that hunt for more credentials in conversations. The app runs on the user's own Mac, and no set of patterns finds every password. The original bytes needed for an exact undo are kept only in a private database that only the current user can read and write.
- Browsing never edits a tool's configuration, installs a component or tests a connection to a service.
- The review backend may start the selected tool when the user requests a review, sends a message about a suggestion, asks for a draft or accepts a suggestion. Changing the scope in a message can run it twice. An automatic review starts the tool only when it's due or overdue and there is new material. Switching drafts, editing by hand and restoring happen on the Mac alone.
- Each run first reads the environment through a login shell, which also runs its startup files. The tool is then started directly, and no task content reaches the shell. The tool may use the network and the user's quota.
- Reviews and discussions ask for read-only access. After the user accepts a suggestion, every file in the plan is backed up before any edit, and a failed backup stops the change. Other files are backed up where possible. Undo checks the actual location and content, and never overwrites a conflict without confirmation.
- Tests use temporary home folders and fictional data. Reading real configuration needs the user's authorization, and the output stays on the machine.
- A statement about how a tool behaves cites official documentation, source at a pinned commit or a reproducible result. Mark anything inferred.

The [security model](docs/security-model.md) explains how these rules are enforced.

## Boundaries

| Location | Responsibility and limits |
| --- | --- |
| `crates/layerglass-core` | Discovery, parsing, rules and diagnostics. Each tool has its own folder and never refers to another, and shared code never branches on a tool's name. Clippy bans functions that write, use the network or start processes |
| `crates/layerglass-review` | The backend of Improve: runs the tool, stores suggestions, makes and undoes changes. Only `run/` may start a login shell or a coding tool, and only `change/` may write the user's files |
| `crates/layerglass-app` | Snapshots, file watching and preferences, offered to Swift through UniFFI. Clippy bans networking and process functions |
| `apps/macos` | Swift 6, SwiftUI and AppKit for macOS 26 and later on Apple silicon and Intel |
| `apps/windows` | Win32 controls and file reading on Windows. The rules come from the core |

- Rust uses edition 2024 and the 1.95 toolchain, without `unsafe`. Swift must compile with Xcode 26.6.
- Prefer the standard library. A new dependency states its purpose in the root `Cargo.toml` and has a license compatible with GPL-3.0-only.
- Use `layerglass` for the product, crates and any future CLI. The app's bundle ID is `io.github.astrix74.layerglass`.
- Keep tests in separate directories from the implementation. In production files, limit test code to conditionally compiled module declarations.
- Interface text goes through the string tables in English and Simplified Chinese and follows the names in official documentation. An item's description comes from its file, the catalog or a count. Never guess what a script does.
- Descriptions of kinds, keys and fields live in `crates/layerglass-core/catalog/`. Write them in your own words from the official documentation. `pnpm catalog:update` refreshes key names and groups, and lists the descriptions to add or recheck.

## Checks

Run only what covers the change and its direct users, following [Choosing checks](docs/testing.md#choosing-checks). Code that already passed doesn't need the same check again for a commit or push. Widen the scope after a failure or when the impact is unclear.

- After a complete feature, run `pnpm check` once. If it touches the Mac interface, also run the full `pnpm check:mac` once.
- After changing how a window behaves, run `pnpm check:mac` with the test class or method in a virtual machine. Compiling alone doesn't count.
- Clone virtual machines from the shared `codex-tart` template. Start and delete only the clones you made, and keep the template and the clones of other projects.
- Use `pnpm check:mac:local` only after the user explicitly allows tests on the current desktop.
- Before a long task, say why it's needed and how long it should take. Report skipped, timed-out and missing checks as such.
