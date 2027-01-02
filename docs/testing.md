# Testing

Start with the checks that cover your change and the code that uses it directly. Widen the scope if a check fails or you find that the change affects more code.

## Choosing checks

| What changed | What to run first |
| --- | --- |
| Documentation or GitHub templates | Run `pnpm check:docs` and review both languages separately where applicable. |
| Configuration rules for one tool | Run the relevant tests from [How core tests are grouped](#how-core-tests-are-grouped), for example `cargo test --locked -p layerglass-core --test opencode`. |
| How Layerglass identifies files shared by multiple tools | `cargo test --locked -p layerglass-core --test rules rules_shared::` |
| File access, credential masking, authorization or file watching | Cover denial, expiration and failure in the core tests, then run `cargo test --locked -p layerglass-app`. |
| Review material, suggestions, schedules or file edits | `cargo test --locked -p layerglass-review` |
| Interfaces or reports exported to Swift | `pnpm check:swift` |
| Swift source | `pnpm lint:swift`, `pnpm check:mac:build` and the relevant test classes |
| Window shell or module boundaries | `pnpm check:workspace` and `pnpm check:mac:build` |
| Window interactions | Run `pnpm check:mac LayerglassUITests/PanelTests` with the relevant class or method in place of the example. |
| Scripts | `pnpm lint:js` and `pnpm test:tooling` |
| Workflows | `actionlint` |

After you finish a set of features, run `pnpm check` once. If you changed the Mac interface, also run the full `pnpm check:mac` suite once. You don't need to repeat checks that passed on the same code just because you commit or push.

- The trailing `::` in `rules_shared::` limits the run to that module so it skips `rules_shared_loading`. To check only [OpenCode policies](acceptance/coverage.md#opencode), run `cargo test --locked -p layerglass-core --test opencode opencode_rules::settings::policies::`.
- `pnpm check:workspace` builds the shell and sample module in isolation. `pnpm check:mac:build` builds from the bottom up, one layer at a time, then builds each module separately to catch dependencies that point the wrong way. Changes to window behavior also need [UI tests](#ui-tests).
- For specific scenarios, see [Acceptance: windows and configuration](acceptance/configuration.md), [Kinds and tests for the seven tools](acceptance/coverage.md) and [Acceptance: sessions, reviews and edits](acceptance/improve.md).

### What the documentation check covers

`pnpm check:docs` checks local links offline in documents at the repository root, `docs/`, the pull request template and issue forms. It skips fenced code blocks and checks relative paths in single-line inline links, images and reference definitions. It also checks anchors that point to headings marked with a hash sign. Inline links can have titles and paths can contain one level of parentheses.

When generating anchors, the check strips common emphasis markers and keeps underscores in words and inline code. Verify multiline links, nested parentheses and complex heading formats on GitHub.

### Continuous integration

On every pull request, CI checks formatting, workflow syntax, dependency advisories, licenses and documentation links. It also runs Clippy, the default Rust workspace tests with all features enabled and the script tests. Clippy and the Rust tests run on macOS runners. For changes to Rust, Swift or build scripts, CI builds the affected macOS or Windows clients. Mac builds also run unit tests.

The macOS build uses [`select-mac-xcode.sh`](../scripts/select-mac-xcode.sh) to check which versions of Xcode the image has installed. It stops if it can't find a 26.6 release. Format checks, Swift compilation and the bridge build share the same developer directory. CI skips UI tests on pull requests.

## Where the tests are

| Location | What the tests check |
|---|---|
| [Core integration tests](../crates/layerglass-core/tests/) | Discovery, parsing, precedence and diagnostics through public interfaces, grouped by responsibility and tool |
| `crates/layerglass-core/tests/unit/` | Rules that need access to private implementation details, in directories that mirror `src/` |
| `crates/layerglass-core/tests/tool_reports/` | Fixed reports for all seven tools. Refactoring must leave them byte-for-byte identical. |
| [Backend for **Improve**](../crates/layerglass-review/tests/unit/) | [Material](../crates/layerglass-review/tests/unit/material.rs), [discussions](../crates/layerglass-review/tests/unit/dialogue.rs), [drafts](../crates/layerglass-review/tests/unit/drafts.rs), [schedules](../crates/layerglass-review/tests/unit/schedule.rs), [edits](../crates/layerglass-review/tests/unit/change.rs), [undo](../crates/layerglass-review/tests/unit/undo.rs) and [recovery after interruption](../crates/layerglass-review/tests/unit/recovery.rs) |
| `crates/layerglass-app/tests/` | Snapshots, file watching, authorization and preferences |
| `apps/macos/LayerglassTests/` | Unit tests for Swift state and layout |
| `apps/macos/LayerglassUITests/` | Interactions with the app in real windows |
| `apps/windows/tests/` | Data used by the Windows interface |
| `scripts/tests/` | Build, check and measurement scripts |

Use temporary home folders and fictional configurations in tests. Name each test after the rule it checks. Before fixing a bug, write a test that reproduces it.

## How core tests are grouped

The core's 18 integration test suites compile separately. Use the directory name as the target after `cargo test --test`. Each suite registers its test modules in its own `main.rs`.

| Behavior to check | Test suites |
|---|---|
| Installation discovery, project scans, refreshes and fixed reports | `scan` |
| Reading directories and files, registering sources and parsing formats | `reading`, `sources`, `format` |
| Rules after merging, search, the catalog and module dependencies | `rules`, `search`, `catalog`, `architecture` |
| Session records, one-off commands and rules shared by file-based tools | `sessions`, `agents`, `file_tool` |
| Configuration rules for each tool, listed in [Coverage by kind](acceptance/coverage.md#coverage-by-kind) | `claude`, `codex`, `kimi`, `opencode`, `zcode`, `openclaw`, `antigravity` |

Add new cases to an existing module in the same suite. If you need a new file, declare it in the suite's `main.rs`. For example, see `mod rules_shared;` in [`rules/main.rs`](../crates/layerglass-core/tests/rules/main.rs).

[`fixtures/`](../crates/layerglass-core/tests/fixtures/) provides shared fictional data and temporary directories. Put cases that need access to private implementation details under [`unit/`](../crates/layerglass-core/tests/unit/), mirroring the source directories.

If tests for file watching suddenly take a dozen seconds or more, you can clear the build cache with `cargo clean --profile dev`. macOS lists the contents of the executable's directory each time it sets up a watch. Once `target/debug/deps` holds over a hundred thousand old files, that takes a long time. This doesn't affect the installed app.

## Fixed reports

The [report tests](../crates/layerglass-core/tests/scan/tool_reports.rs) use temporary home folders and fictional credentials to generate reports, diagnostics and information about shared files. Run `cargo test --locked -p layerglass-core --test scan tool_reports::`. Every result should stay byte-for-byte identical during a refactor.

Only update the files with `LAYERGLASS_UPDATE_REPORTS=1 cargo test --locked -p layerglass-core --test scan tool_reports::` after you deliberately change a rule and verify the differences. Review each change, explain the basis for it and rerun the tests without the environment variable.

## Comparing with the real tools

### Claude Code and Codex

Add one of the following options to `pnpm check:swift` to run the real program with a fictional configuration and compare the results with Layerglass's predictions. The script locates the program first, then runs it in a macOS sandbox. The sandbox permits reads of the program itself, restricts reads from your real home folder and access to the keychain, and blocks network access. It limits writes to the temporary test directory and `/dev/null`.

- `--claude` requires `~/.local/bin/claude` to be a symbolic link whose target is the absolute path to a `2.1.x` version file under `~/.local/share/claude/versions/`.
- `--codex` uses the Homebrew Codex cask and looks for it at `/opt/homebrew/bin/codex` or `/usr/local/bin/codex`.
- `--codex-app` uses the command-line program at `/Applications/ChatGPT.app/Contents/Resources/codex-cli`. The comparison uses 0.180.0-alpha.5.1. The rules follow the source for 0.180.0.

| Tool | What to compare |
|---|---|
| Claude Code | Instructions loaded at startup and hooks declared in the fixture |
| Codex | Merged settings from `config/read` and which forms invalidate the entire configuration |

To check a new Codex release, confirm the version and update `verifiedVersion` in [versions.json](tools/versions.json). Run `pnpm catalog:update` to update the type of each key, then run the comparison. Until you update the catalog for a new version, Layerglass reports only values with the wrong basic type. The comparison lists the configurations where the results differ.

### The other five tools

You can recheck the results for Kimi Code, OpenCode, ZCode, OpenClaw and Antigravity CLI offline. Give each real program a set of fictional configurations and record whether it accepts each one. The results live in `crates/layerglass-core/tests/native_checks/`, one file per tool. Each file starts with the program version and the command used.

- `cargo test --locked -p layerglass-core --test file_tool native_checks::` compares those results with Layerglass's predictions without requiring the tools to be installed. For an intentional difference, explain why in `note`. The test checks that the results do differ.
- To retest one tool on macOS, run `pnpm check:native kimi`. You can also specify the program path, for example `pnpm check:native "kimi=/path/to/kimi"`.
- Before retesting all five tools, set `OPENCLAW_MJS` to the absolute path to the local `openclaw.mjs` entry point. Then run `pnpm check:native kimi opencode zcode antigravity "openclaw=$OPENCLAW_MJS"`.
- By default, the command lists configurations whose results changed. Verify the differences before adding `--update` to save the results, for example `pnpm check:native kimi --update`.

`pnpm check:native` creates a temporary home folder for each configuration. The [sandbox](../scripts/native/sandbox.mjs) blocks external network access but permits connections to services on local loopback addresses, including services that other processes have already started.

Allow installation scripts to run when installing OpenClaw. If you installed it with `--ignore-scripts`, run it once before checking it. Antigravity CLI can read settings without signing in. Its logs identify invalid keys.

To add a configuration, enter `config` and the expected value of `accepted` in the file. Then use `--update` to get the actual result. Test one form per configuration so other errors can't hide the one you're checking. For OpenClaw, you can also use `files` to supply files the configuration references.

### When a tool releases a new version

Other rules follow official documentation and source code. The [tool version records](tools/versions.json) list the versions checked. `node scripts/check-upstream.mjs` lists tools with new releases that need another check. CI runs it weekly. [`upstream-reminder.mjs`](../scripts/upstream-reminder.mjs) writes the results to the run summary. If versions differ or a release channel query fails, the bot opens or updates a single marked issue. It closes the issue when everything is resolved.

## Suggestion quality

This test uses your local Claude Code sign-in and quota. Get the user's permission before running it. Test global edits in a temporary home folder. Editing the user's own global rules requires separate permission.

Each case in `crates/layerglass-app/tests/suggestion_quality/cases/` defines fictional sessions and rules and lists the suggestions to expect, including reasons, scope, files to change and supporting messages. Some cases should yield no suggestions. For example, the user might just be adjusting a design repeatedly, or a complaint might come from a pasted customer support transcript.

```sh
QUALITY_RUNS=3 cargo test --locked -p layerglass-app --test suggestion_quality -- --ignored --nocapture
```

The test follows the app's own steps from scanning and preparing material through checking the response. It doesn't load the user's rules, skills, plugins, hooks or MCP servers and leaves no session behind. It writes material and raw responses only to the local output directory.

- When changing `crates/layerglass-review/prompts/` or review material, run the test before and after the change. Model responses vary slightly, so run each case at least three times before comparing results. The test fails if any case passes fewer than two-thirds of its runs or if the review itself doesn't finish.
- By default, each case runs once and up to six tasks run in parallel. The command above runs each case three times. Set `QUALITY_CASES` to a comma-separated list of case names and `QUALITY_MODEL` to the model you want to use.
- Automated checks use fixed criteria. To judge how clearly the suggestions read, open each `target/suggestion-quality/<case>/<run>/result.md`. Set `QUALITY_OUTPUT` to change the output root.

When you find a real misclassification, reproduce it in a new fictional case before changing the instructions.

## UI tests

`pnpm check:mac` builds the app and runs unit and UI tests in a disposable virtual machine. A full run takes about an hour. Pass a test class or method to run a subset.

The system's **Reduce Motion** setting changes when pages update. Some problems appear only when it's on. Prefix the command with `LAYERGLASS_REDUCE_MOTION=1` to turn it on in the virtual machine before testing. This leaves the host's setting unchanged.

### Testing on macOS 26

The local virtual machine usually runs a newer version of macOS than the oldest one we support. The same interface code can behave differently on the two systems. Before release, manually start [macOS 26 UI tests](../.github/workflows/macos-ui.yml) on GitHub to rerun all UI tests twice on macOS 26, once with **Reduce Motion** on and once with it off.

A separate runner builds the app from the same commit with Xcode 27, the version used for releases. The macOS 26 runner builds the tests with Xcode 26.6 and uses `LAYERGLASS_RELEASE_APP` to point them at that app. Some interface behavior depends on the SDK used to build the app, so test the kind of build users actually download. The runner defaults to a 1024×768 display with **Keyboard navigation** off. The [setup script](../scripts/mac-display.swift) adjusts both before testing.

### Preparing the virtual machine

The virtual machine uses [Tart](https://tart.run/) and requires a Mac with Apple silicon. The script clones the local `codex-tart` template and deletes the clone after testing. Check that the template meets these requirements.

- Install Xcode and Guest Agent, accept the license and complete first-run setup.
- Set the test account to log in automatically, allow XCTest automation, turn on **Keyboard navigation** and disable sleep.
- Assign 4 virtual CPUs and 8 GiB of memory and set the display to 1920 × 1200.
- Keep source code, real accounts, user configurations and private signing keys out of the template.

Run `pnpm check:mac:vm` first to confirm the template is ready. Keep the host awake during tests or the virtual machine will time out. On a laptop, connect power and keep the lid open. You can prefix the command with `caffeinate -ims`.

If the script stops unexpectedly, it may leave a clone named `layerglass-test-<UUID>`. Use `tart list` to confirm it belongs to the test you just ran and has stopped before deleting it with `tart delete`.

### Results and local tests

The script saves results in `apps/macos/Build/DerivedData.noindex/LayerglassResults.noindex/`. It keeps the most recent full run, partial run, soak test and failure separately.

`pnpm check:mac:local` runs directly on the current desktop. UI tests control the mouse and keyboard, so save your work first. Automated agents must get explicit permission from the user before running UI tests on the current desktop.

## Performance

Measure window performance in the virtual machine. Avoid other CPU-intensive tasks during measurements. Measure cold starts and run soak tests only when checking a release candidate or investigating a related problem.

Before timing, check the one-minute load average with `uptime` and wait until it drops below 8. A busy host delays what appears on the virtual display. Switching pages in the same build can take 89 milliseconds on an idle host and over 300 milliseconds on a busy one. If a check fails and you're unsure why, repeat it when the host is idle before drawing conclusions.

### Samples and timing

Use the same Release build and fictional inputs throughout. Use 24 skills for window interactions and set up two OpenCode installations for switching clients. Test at scale with 24, 250 and 750 skills.

Exclude fixture setup and warmup from core timings. Measure opening file contents, looking up shared files, searching and repeated scans separately. Take 30 samples per fixed input. Use the nearest-rank method. Sort from fastest to slowest and take the 15th sample for P50 and the 29th for P95.

Warm up once for routine interactions. For cold starts, skip warmup and create a new virtual machine each time. Alternate which runs first, the app or the control window, and collect 30 samples for each. From the raw samples, calculate separate P95 values for time until the app is in the foreground with the tool selector enabled, time until **Overview** appears and the gap between them. Calculate the gap for each run before taking P95. Don't subtract the two P95 values.

For window timings, record when the content becomes readable and when the display settles. For animated interactions, use `+` to show the extra wait after the content becomes readable. Start timing menu actions when you select an item so the measurement includes the time the menu takes to close.

When switching clients, also check when the new version text settles. Record the absolute time and the script's label from [Performance](acceptance/configuration.md#performance). For example, `verdict(620, 100, 570)` gives `SYSTEM`. Increase the time by just 1 millisecond and `verdict(621, 100, 570)` gives `OVER`. The comparison never replaces the absolute target.

For refresh tests, record repeated replacements, replacements after an idle period and explicit rereads separately. Layerglass doesn't poll while idle. It requests a full check when it returns to the foreground. If the report hasn't changed, Layerglass doesn't notify the window. When a single Claude instructions file changes in place and its dependencies stay the same, Layerglass can [reread just that file](specs/reading.md#when-to-refresh).

### Commands for measuring performance

| Command | What it measures |
|---|---|
| `cargo test --locked --release -p layerglass-core --test scan file_view_performance:: -- --ignored --nocapture --test-threads=1` | Opening files, searching, looking up shared files and rescanning in the core |
| `cargo test --locked --release -p layerglass-app --test watch release_edit_to_snapshot -- --ignored --nocapture` | Time from a file write to the updated report for the window |
| `pnpm check:mac:profile` | Common window interactions and refreshes compared with a native window of the same structure |
| `pnpm check:mac:profile --reduced` | The same interactions with **Reduce Motion** on |
| `pnpm check:mac:profile --clients` | Switching between multiple clients in two windows compared with a native window |
| `pnpm check:mac:profile --scroll` | Continuous scrolling through a long list compared with a native list |
| `pnpm check:mac:profile --scale` | Refreshes with 24, 250 and 750 skills |
| `pnpm check:mac:profile --cadence` | Refreshes after an idle period |
| `pnpm check:mac:profile --cold` | Cold starts compared with an empty window of the same structure |
| `pnpm check:mac:profile --isolate`, `--objects` | Which objects keep accumulating |
| `pnpm check:mac:profile --accessibility` | Interactions with **VoiceOver**, **Increase contrast** and **Reduce Motion** on |
| `pnpm check:mac:profile --translated` | The Intel build running under Rosetta |
| `pnpm check:mac:profile --compile` | Only compiles the measurement program |
| `pnpm check:mac:soak` | Memory, handles and leaks during at least an hour of continuous interaction in one process |

### Investigating window overhead

Compare `windowToolbar` and `toolbarEdge` in `pnpm check:mac:profile --objects` to distinguish app objects from system records that persist until the window closes. Each drag record the system registers for a view takes about 0.2 KB. Rebuilding the toolbar glass leaves about 9 KB of records each time. Enabling window dragging by the background adds recalculation overhead.

Use `--scroll` to check long lists separately. In a sample with 250 rows, a hover fade once dropped the frame rate from 57 to 43 frames per second. See [Interface appearance](code-style.md#interface-appearance) for help choosing components.

## Full regression with one build

Run pre-release checks against the same build. The commands below record the build inputs. Any subsequent change to the source or toolchain stops the checks.

```sh
(
  set -e
  pnpm check:mac:build
  baseline="$(mktemp -d)/inputs.json"
  node scripts/mac-candidate.mjs > "$baseline"
  export LAYERGLASS_CANDIDATE_FILE="$baseline"
  pnpm check
  pnpm check:mac
  node scripts/mac-candidate.mjs | cmp - "$baseline"
)
```

The app is at `apps/macos/Build/DerivedData.noindex/Build/Products/Release/Layerglass.app`. The adjacent `Test` directory contains the test host. Don't distribute it.

The update rehearsal generates temporary versions from this Release build on the host. The virtual machine builds the ZIP for upload separately. The two checks use different artifacts. Record them separately as described in [Releasing the Mac app](releasing.md).
