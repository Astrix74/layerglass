# Contributing to Layerglass

Issues are welcome in English or Chinese. Code, comments, documentation and commit messages are in English.

## Report a problem or propose a change

Use the [issue forms](https://github.com/Astrix74/layerglass/issues/new/choose). Replace names, paths and credentials with fictional examples and remove private conversations from screenshots and excerpts. [Report security issues privately](SECURITY.md#reporting-a-vulnerability).

| Topic | What to include |
| --- | --- |
| Bug | Layerglass version or commit, OS version, steps, expected result and actual result. Add the tool version and a minimal configuration if relevant. |
| Incorrect rule | Describe where Layerglass and the tool disagree. Include steps to reproduce or a link to official documentation or source. |
| Larger change | Open an issue first to agree on the behavior. See the [design decisions](docs/adr/) for earlier choices. |

## First build

Install Git, [rustup](https://rustup.rs/) and the versions of Node.js and pnpm in [mise.toml](mise.toml). For a pull request, clone your fork instead of the project URL below and start a short-lived branch from the latest `main`.

```sh
git clone https://github.com/Astrix74/layerglass.git
cd layerglass
pnpm install --frozen-lockfile
```

At the repository root, rustup reads [rust-toolchain.toml](rust-toolchain.toml) and sets up both Apple targets.

### Build the Mac app

1. Install Xcode 26.6 on [macOS Tahoe 26.2 through 26.x](https://developer.apple.com/xcode/system-requirements/). Open Xcode to finish setup.
2. Check that `xcodebuild -version` reports 26.6 or a 26.6 patch release. To select another installation, set `DEVELOPER_DIR` to the full path to its `Contents/Developer` directory.
3. From the repository root, run `pnpm check:mac:build`.

This builds a universal app and checks source dependencies between modules, translations and measurement code. It doesn't run tests. CI [checks installed Xcode versions](scripts/select-mac-xcode.sh) and logs its choice.

**Stop here to verify the build only.** Opening the app reads your local configuration. If you enabled automatic review, a due review can start your coding tool when there are messages to check.

```sh
open apps/macos/Build/DerivedData.noindex/Build/Products/Release/Layerglass.app
```

### Work on the Rust core

For an existing tool, locate its code in the [directory guide](ARCHITECTURE.md#configuration-and-sessions) and match the rule to its tests in the [coverage tables](docs/acceptance/coverage.md#opencode). For OpenCode rules, start with this test suite.

```sh
cargo test --locked -p layerglass-core --test opencode
```

For changes to how Layerglass identifies files shared by multiple tools, run the following tests.

```sh
cargo test --locked -p layerglass-core --test rules rules_shared::
```

## Make a change

- Keep each pull request to one topic. Move code and change behavior in separate pull requests.
- Use temporary home directories and fictional data in tests. Keep personal configurations out of fixtures.
- Cite official documentation or a pinned source revision beside each tool rule and in the tool's page. For new integrations, follow [Adding a tool](docs/adding-a-tool.md).
- The reading core must never write files, use the network or launch programs. See the [security model](docs/security-model.md).
- Provide interface text in English and Simplified Chinese. Follow the [code style](docs/code-style.md) for naming, comments and file organization.
- Explain new dependencies in the root `Cargo.toml` and check their licenses for GPL-3.0-only compatibility. After dependency changes, use [cargo-about](https://github.com/EmbarkStudios/cargo-about) 0.9.3 and run `pnpm licenses:update` to refresh the About window's license list.

## Choose checks

Start with the checks that cover your change and its direct callers. Use `pnpm format` for JavaScript, Rust and Swift.

| Change | Checks |
| --- | --- |
| Bug fix | Reproduce the failure in a test before the fix. Run it again afterward. |
| Refactor | Run tests for the existing behavior. |
| Documentation | Run `pnpm check:docs` and compare both languages where applicable. |
| Swift or bridge | Run `pnpm check:mac:build`. Use `pnpm lint:swift` for Swift formatting and `pnpm check:swift` to test Rust from Swift. |
| Window behavior | Run `pnpm check:mac` with the relevant test class or method. |
| Completed feature | Run `pnpm check`. For Mac UI changes, also run the full `pnpm check:mac` suite. |

`pnpm check` covers linting, default Rust workspace tests with all features enabled, script tests and documentation links. Explicitly ignored tests, including live suggestion reviews, run separately.

UI tests require an Apple silicon Mac, Tart and the `codex-tart` template. Check the setup with `pnpm check:mac:vm`. If it's unavailable, list the missing checks for a maintainer to run and record.

Agents need explicit permission to run UI tests on the current desktop. See the [testing guide](docs/testing.md) for examples.

## Submit a pull request

Name the branch after the type and topic, such as `fix/skill-scan-depth`. Use [Conventional Commits](https://www.conventionalcommits.org/) for commit messages and the pull request title, for example `fix(opencode): limit the skill scan by folder depth`. Explain why the change is needed.

Describe what changed, what you ran and what remains unverified. Someone other than the author must review the change, and CI must pass before merging. Maintainers squash each pull request into one commit on `main`.

By contributing, you license your work under [GPL-3.0-only](LICENSE). All participants must follow the [code of conduct](CODE_OF_CONDUCT.md).
