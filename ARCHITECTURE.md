# Architecture

Layerglass uses one Rust core to interpret local files for seven tools. On the Mac, **Improve** can also ask your own coding tool to review selected sessions. It gives the tool permission to edit files only after you accept a suggestion.

[One read](#one-read) · [From review to undo](#from-review-to-undo) · [Where to make a change](#where-to-make-a-change) · [Design trade-offs](#design-trade-offs)

## How the parts work together

Arrows point from the caller to the component it calls. The Windows preview calls the core directly and currently supports only browsing configuration.

```mermaid
flowchart TD
    Mac["Window on macOS"] -->|UniFFI| App["layerglass-app"]
    Win["Window on Windows"] --> Core["layerglass-core"]
    App --> Core
    App --> Review["layerglass-review"]
    Review --> Core
    Review --> Tool["Local coding tool"]
    Review --> Store["Suggestions and backups"]
    Mac -->|Check for updates| Update["Separate updater"]
```

| Entry point | Responsibility |
| --- | --- |
| [Mac client](apps/macos/Layerglass/) | Uses SwiftUI and AppKit to manage windows, navigation and content display. |
| [Windows client](apps/windows/) | Displays configuration with Win32 controls and handles file access on Windows. |
| [App interface](crates/layerglass-app/src/lib.rs) | Exposes the Rust API to Swift and manages read access, file watching and preferences. |
| [Read-only core](crates/layerglass-core/src/lib.rs) | Finds configuration and sessions, reads files according to each tool's rules and explains the results. |
| [Improve backend](crates/layerglass-review/src/lib.rs) | Runs the tool and checks replies. It stores suggestions and backups and tracks edits and undo. |
| [Updater](apps/macos/Updater/) | Uses the network only when you check for updates. It runs separately from the main app that reads configuration. |

## One read

Suppose you find two skills with the same name in an OpenCode project. To explain which one will take effect, Layerglass needs to keep track of both file paths and know which configuration the project uses.

```mermaid
flowchart TD
    A["Choose a scope and tool"] --> B["Find installations, configuration directories and projects"]
    B --> C["Each tool module registers sources and determines precedence"]
    C --> D["Identify shared files and issues"]
    D --> E["Build the report"]
    E --> F["The app saves a snapshot"]
    F --> G["The window displays the list"]
    G -->|Open a source| H["Check access and file version by ID"]
    H -->|Still valid| I["Show the original text with credentials masked"]
    H -->|No longer valid| J["Deny the read"]
```

A **source** is the file or record that contains an item. In one report, the core lists the sources it reads for each tool and the contents it expects the tool to use. It keeps the items it expects the tool to skip and explains why. A missing file affects only conclusions that depend on it.

On the Mac, a **snapshot** holds the report, file IDs and read permissions for one scan. The window displays the list first. When you click **Overridden by**, it opens the file by ID. After a refresh, the window checks the scope and version before replacing the page so an earlier query can't overwrite newer content.

File changes usually trigger a new scan. Layerglass can reread a few independent instruction files on their own. [How configuration is read](docs/specs/reading.md) walks through an example and explains what Layerglass caches and when it refreshes. Sessions have a separate index that retrieves text by step, as described in [How sessions are read and counted](docs/specs/sessions.md). A normal configuration refresh won't interrupt an open session.

## From review to undo

While you browse, the core never writes files, uses the network or starts programs. For a review, the backend collects the selected messages and relevant rules, masks recognized credentials and starts the original tool. The tool may use the network and your quota.

```mermaid
flowchart TD
    A["You request a review or a review is due and has eligible messages"] --> B["Prepare material and mask sensitive content"]
    B --> C["Ask the original tool for a read-only review"]
    C --> D["Check quotes, scope and files"]
    D -->|Usable suggestion| E["You review, discuss or revise the draft"]
    D -->|No usable suggestion| F["Record the result or explain why"]
    E -->|Accept| G["Back up the files in the plan"]
    G -->|Failure| H["Stop the edit"]
    G -->|Success| I["Ask the original tool to edit the files"]
    I --> J["Compare files and record actual changes"]
    J -->|You choose Undo| K["Check locations, backups and current contents"]
    K -->|Safe to restore| L["Restore or merge"]
    K -->|Conflict| M["Explain the conflict and wait for confirmation"]
    K -->|Missing backup| N["Cannot restore"]
```

Sending a message or requesting a draft also runs the tool. Asking to change scope in a message can run it twice in one turn. Editing by hand, switching between saved proposals and restoring old drafts all happen on your Mac. Before each run, the backend reads the environment through a login shell and then starts the tool directly. See [Reviews, edits and undo](docs/security-model.md#reviews-edits-and-undo) in the security model.

An edit can fail after some files have changed. The backend tries to back up files outside the plan but can't guarantee those backups. See [Reviews, edits and undo](docs/specs/reviews.md) for verification and restore criteria and [The Improve pages](docs/specs/suggestions.md) for how to use the window.

## Where to make a change

### Configuration and sessions

Paths are relative to [layerglass-core/src/](crates/layerglass-core/src/).

| What to change | Where to start |
| --- | --- |
| Detect a tool's installation, set its configuration load order or apply its trust rules | The tool's directory under [`tools/`](crates/layerglass-core/src/tools/) |
| Call each tool module, assemble reports and look up files by ID | `scan/` |
| Parse search terms, rank and group items and lines of text | `search/` |
| Register files, list directories, identify paths in commands and specify what to watch | `reading/` |
| Check access and file versions, parse and mask credentials and compare sources with the same name and their references | `sources/` |
| Check for local volumes and limit reads and directory traversal | `fs/` |
| Detect credentials or parse JSON, TOML, YAML and Markdown text | `redact/` and `format/` |
| Use the report to identify projects, shared files and issues and determine precedence for items with the same name | `rules/` |
| Scan sessions, locate steps and expand their contents | `sessions/` and each tool's own `sessions/` |
| Describe arguments, permissions, progress and the reply format for a single command | `agents.rs` and each tool's own `agent.rs` |
| Maintain report types and stable IDs | `model/`. The [tool registry](crates/layerglass-core/src/tools/mod.rs) translates names for persistent storage. |
| Update bilingual descriptions of kinds, settings or fields | The [catalog](crates/layerglass-core/catalog/) holds the descriptions. `catalog/` parses them. |

Tool modules never refer to each other. Follow [Adding a tool](docs/adding-a-tool.md) to add one without branching on tool names in shared code. See [ADR 0001](docs/adr/0001-tool-modules.md) for the direction of dependencies.

### Reviews and edits

Paths are relative to [layerglass-review/](crates/layerglass-review/).

| What to change | Where to start |
| --- | --- |
| Select messages, add context, assign IDs, mask credentials and limit length | `src/material/` |
| Change the instructions sent to the tool for reviews, revisions and accepted suggestions | [`prompts/`](crates/layerglass-review/prompts/) |
| Manage tasks, the queue and progress | `src/reviews.rs` and `src/reviews/` |
| Read the login environment, start the tool and stop the process group after cancellation or timeout | `src/run/` is the only part of the backend that can start programs. |
| Check replies and merge reports of the same problem | `src/verdict/` |
| Back up files, compare versions or undo changes | `src/change/` is the only part of the backend that can write to user files. |
| Store reviews, suggestions, backups and schedules | `src/store/`. See `src/model.rs` for data types. |

### Mac windows and the app interface

Swift directories are relative to [Layerglass/](apps/macos/Layerglass/). The table runs from the highest layer to the lowest. `App` assembles the modules. `Config` and `Improve` are peers and never refer to each other. Shared directories can depend only on directories below them.

On the Rust side, start with [`snapshot.rs`](crates/layerglass-app/src/snapshot.rs) for snapshots, [`watch.rs`](crates/layerglass-app/src/watch.rs) for file watching and [`preferences.rs`](crates/layerglass-app/src/preferences.rs) for preferences.

| What to change | Where to start |
| --- | --- |
| Startup, menus, the settings window and module assembly | `App/` |
| The sidebar, lists, details and search in **Configuration** | `Config/` |
| Sessions, suggestions, results and scheduled reviews | `Improve/` |
| Scope and tool selection | `Scope/` |
| Appearance, language, module switches and last selections shared across windows | `Preferences/` |
| Layout, selection, line numbers and end-of-line annotations for original text | `FileText/` |
| Wrappers for the interfaces Rust generates | `Core/` |
| The toolbar, sidebar and module switching | `Shell/` |
| Shared layout, dimensions, colors, animation and history | `Workspace/` |

**To add a module**, implement [`WindowModule`](apps/macos/Layerglass/Shell/WindowModule.swift) in its own directory. Provide a sidebar, toolbar, pages, search, menus and settings. Wire the module into [`InstalledModules.make`](apps/macos/Layerglass/App/InstalledModules.swift) and add its directory to `modules` in [`check-mac.mjs`](scripts/check-mac.mjs). The shell depends only on the interface. Modules must never refer to each other. Follow [Choosing checks](docs/testing.md#choosing-checks) to verify the layers.

**To troubleshoot window state**, start by distinguishing two lifecycles.

- Each [window](apps/macos/Layerglass/Shell/WindowState.swift) starts modules as needed. Each module has its own `Core`, history and permissions. [`WindowScope`](apps/macos/Layerglass/Scope/WindowScope.swift) passes only the tool, project and configuration selections between modules. Windows with the same read settings can share [scans and file watching](crates/layerglass-app/src/reading.rs).
- All windows share [`ReviewCenter`](apps/macos/Layerglass/Improve/ReviewCenter.swift). Tasks continue after you close a window. Schedules resume after the first screen renders. The [timer](apps/macos/Layerglass/Improve/Schedule/ReviewClock.swift) uses background read access. When a schedule specifies a client, the timer creates a separate temporary `Core` and releases it as soon as it registers the tasks for that run. Turning off **Improve** or quitting the app stops tasks and closes the database.

## Design trade-offs

| Choice | Benefit | Cost |
| --- | --- | --- |
| [Separate reading from execution](docs/security-model.md) | Browsing never runs commands from files. | To edit configuration by hand, you need to return to your editor or the original tool. |
| [Predict behavior from files](docs/adr/0003-one-reading-path.md) | Layerglass can explain which item will take effect even offline. | Launch arguments and temporary permissions can change the actual outcome. |
| Keep snapshots in memory | There's no persistent configuration index to maintain. | Each time you open the app, it has to scan again. |
| [Use your own tool for reviews and edits](docs/adr/0004-improve-module.md) | You keep using your account and model without storing another copy of your secrets. | An expired sign-in or exhausted quota can affect reviews. |
| Share a Rust core across both platforms and use native controls for each interface | There's only one set of tool rules to maintain. | We need to maintain an interface between languages. |
