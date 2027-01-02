# 0002 Repository standards

Accepted. Product behavior, acceptance criteria and measurements of a particular build are kept apart.

## Context

People who use the app need to find out how to install it and where to report a problem. Contributors need to rerun the checks. Maintainers need to verify the package that was actually uploaded. When these are mixed, one test result is easily taken for a lasting guarantee.

## Decision

Each fact lives in one place, and other pages link to it. Code, comments, documentation, commits and pull requests are in English. The app ships in English and Simplified Chinese, so the home page, the installation page and the user guide do too.

| Page | What readers find there |
| --- | --- |
| [Home page](../../README.md) | Purpose, screenshots, supported tools, installation and privacy |
| [Documentation index](../README.md) | Pages by task |
| [Installation](../install.md) | Verifying the download, the first launch, updates and removal |
| [User guide](../guide.md) | Every step from looking up configuration to accepting and undoing a change |
| [Security policy](../../SECURITY.md) | Supported versions, security commitments and private reports |
| [Changelog](../../CHANGELOG.md) | Changes in each version |
| [Contributing](../../CONTRIBUTING.md) | Setup, common commands, and commit and review requirements, in two pages at most |
| [Code of conduct](../../CODE_OF_CONDUCT.md) | Community expectations and how to report misconduct |
| [Architecture](../../ARCHITECTURE.md) | Layers, data flow, directories and constraints |
| [Product specifications](../specs/README.md) | How windows, configuration, reading, sessions, reviews, suggestions and updates work |
| Checklists for [configuration](../acceptance/configuration.md), [Improve](../acceptance/improve.md) and [coverage](../acceptance/coverage.md) | Actions, expected results, tests and what needs a separate check |
| [Security model](../security-model.md) | The full limits on file access, credentials and backups |
| [Tool pages](../tools/) | Each tool's rules, evidence, checked version and known differences |
| [Adding a tool](../adding-a-tool.md) | The steps to add a tool and maintain the catalog |
| [Testing](../testing.md) | Choosing checks, preparing samples, comparing with the real tools, virtual machines and performance |
| [Code style](../code-style.md) | Names, comments, controls and interface text |
| [Design decisions](./) | Long-term choices and their reasons |
| [Release guide](../releasing.md) | Testing the package, signing updates and checking the public download |
| [Roadmap](../roadmap.md) | The current stage, what completes it and what comes next, in one page at most |

Documents describe the current product and code. Test counts, build digests, individual timings and machine details stay in CI artifacts or release records.

The official documentation sites don't grant a license to redistribute their text. The project writes its own descriptions of kinds, settings, shortcuts and fields in both languages, links to the official page and stores a digest of the source. When the upstream wording changes, `pnpm catalog:check` asks for a recheck.

## Consequences

**Tests live apart from the implementation.** Core tests are [grouped](../testing.md#how-core-tests-are-grouped) by responsibility and tool, and each group compiles into one test program to cut linking time. Fictional files verify the official rules, and each test name states the rule.

A test goes in `crates/*/tests/unit/` only when it needs private code. Keep just the test module declaration (for example, `mod tests`) alongside the implementation. Tests that can use the public interface move out over time. Swift unit tests and UI tests live in `LayerglassTests` and `LayerglassUITests`.

**`main` is always ready to release.** Every change comes from a short-lived branch through a pull request. Once [continuous integration](../testing.md#continuous-integration) passes and someone other than the author has reviewed it, the pull request is squashed into one commit and its branch is deleted. Third-party actions are pinned to a commit, a bot proposes dependency updates, and a weekly job [looks for new tool versions](../testing.md#when-a-tool-releases-a-new-version).

**Performance is measured in real use.** Slowdowns on the same machine reveal regressions. Absolute numbers from a virtual machine are only a reference. The [performance targets](../acceptance/configuration.md#performance) keep their own absolute requirements.

**The app ships through regular releases.** It gets updates from the latest regular release, and Sparkle verifies the feed and the package separately. [Installation](../install.md) and the [security model](../security-model.md#system-permissions-and-distribution) cover ad hoc signing, the first launch and system protection.
