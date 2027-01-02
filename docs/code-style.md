# Code style

Organize new code by domain and choose names that make each part's purpose clear. `pnpm format` formats Rust and JavaScript. If you have Xcode installed, it also formats Swift with Xcode's `swift format` and the `.swift-format` file at the repository root.

[Names and comments](#names-and-comments) · [Rust](#rust) · [Swift and SwiftUI](#swift-and-swiftui) · [Interface text](#interface-text) · [Interface appearance](#interface-appearance) · [Keyboard and accessibility](#keyboard-and-accessibility)

## Names and comments

- **Name things for what they are.** Name directories and files after what they represent in the product, as in `tools/claude/settings/` and `sources/masker.rs`. Avoid names that tell you little about the contents, such as `components`, `utils`, `common`, `parts` and `misc`.
- **Give each file one responsibility.** Review files longer than about 300 lines. Split them by domain if they have several independent responsibilities. Keep a file together if it does one thing.
- **Name numbers that carry meaning.** Use `const` in Rust. For sizes and colors in Swift, see [Interface appearance](#interface-appearance). You can use a literal for local spacing that appears in one place.
- **Maintain each value in one place.** When two parts of the program need the same value, read it from the same source. For example, the core keeps each tool's catalog in `catalog/<tool>/`. The directory has the same base name as the tool's document under `docs/tools/`. Kind names, descriptions and documentation links go in `kinds.json`. Descriptions of keys and fields go in the other tables in that directory.
- **Leave out speculative code.** Don't add unused parameters, abstractions without callers or branches for future use.

Start each production file, type and function with one or two sentences in English explaining what it does. Comment on fields, constants and code inside functions only when the name doesn't explain why, the approach is surprising or an official rule needs explanation. Link to any official rule you cite.

Name each test after the behavior it checks. If the scenario is complex or an assertion looks surprising, explain the premise in a short comment.

Write comments, documentation and commit messages in natural, complete sentences. Use familiar names. Avoid strings of phrases, nested parentheses and repeated emphasis on "only" and "never". Document current behavior. Keep development history and decision dates in the commit log.

## Rust

- Use edition 2024 and the 1.95 toolchain. Never use `unsafe`. Code must pass `cargo clippy -- -D warnings`. `pnpm check` checks and tests with all features enabled (`--all-features`), including the core's `ffi` feature for Swift.
- Keep UI code out of the core. Default to `pub(crate)` and expose only the items listed in `lib.rs` to other crates.
- Don't panic on malformed files or missing fields. Show the parts you can read as usual. Use `expect` only in tests and for hardcoded regular expressions.
- Prefer the standard library. For a new dependency, give a one-line reason in the root `Cargo.toml`, choose a stable version and confirm that the license permits use in a GPL-3.0 program. After changing dependencies, run `pnpm licenses:update` to refresh the license list that ships with the app.

## Swift and SwiftUI

The Mac client lives in [apps/macos/](../apps/macos/). It uses Swift 6 with strict concurrency checking.

| Responsibility | Where it belongs |
| --- | --- |
| Per-window state for **Configuration** | The `@Observable` model under `Config/Session/` |
| Per-window state for **Improve** | `Improve/ImproveModel.swift` |
| State for one view | Keep it in the view. |
| Reading configuration and finding text | Start from the configuration model. Views don't call the generated interfaces directly. |
| Looking up names and descriptions | Use the wrappers in `Core/`. |
| Scanning configuration, adding folders and starting file watches | Run in the background. Return to the main thread to update the interface when the results arrive. |

In models, list every enum case in a `switch` and omit `default` so the compiler flags new cases. Pass only IDs registered by the snapshot to file queries. For temporary projects, accept only the result of the system dialog. See the [Security model](security-model.md).

## Interface text

Put all interface text in the string tables and provide both English and Simplified Chinese.

- Use everyday words. Avoid jargon such as Auth, Managed, Global and Layer.
- Follow each tool's official documentation for configuration kinds and their names. Use the wording from the official Simplified Chinese documentation when available. Otherwise, translate the names yourself.
- Text on an item must come from its file, the catalog or a calculated number such as a line count or item count. Don't invent descriptions for users or explain what a script does.

Write descriptions in your own words based on official documentation. For each setting or field, explain what it controls in one sentence, such as "The model to use when a session starts". Include defaults and version requirements only when they affect how to interpret it.

Omit the final period in setting and field descriptions. Use complete sentences with punctuation for kind descriptions. See [Maintaining the catalog](adding-a-tool.md#maintaining-the-catalog).

Show each piece of information only once on a screen. In Chinese, put one space between Chinese characters and English text or numbers, as in "第 3 行" (**Line 3**) and "settings.json 第 8–11 行" (**settings.json, lines 8–11**).

## Interface appearance

### Windows and system controls

The [app entry point](../apps/macos/Layerglass/App/LayerglassApp.swift) reads preferences in the background. The first screen doesn't wait for [NSWorkspace](https://developer.apple.com/documentation/appkit/nsworkspace/icon(forfile:)) to return tool icons. Each window uses a [system toolbar](../apps/macos/Layerglass/Shell/WindowToolbar.swift) and a [system split view](../apps/macos/Layerglass/Shell/WindowSplit.swift).

Menus and the toolbar share navigation history and sidebar visibility. See [AppKit window design](https://developer.apple.com/videos/play/wwdc2025/310/) and [SwiftUI controls and materials](https://developer.apple.com/videos/play/wwdc2025/323/).

The [menu bar item](../apps/macos/Layerglass/App/StatusMenu.swift) uses [NSStatusItem](https://developer.apple.com/documentation/appkit/nsstatusitem) and [NSHostingMenu](https://developer.apple.com/documentation/swiftui/nshostingmenu). If the window is minimized, actions wait until the system restores it and it gains focus. Temporary previews use a [system dialog attached to the main window](https://developer.apple.com/documentation/appkit/nssavepanel/beginsheetmodal(for:completionhandler:)). Canceling keeps the previous selection.

### Defaults for a new page

- Use standard SwiftUI and AppKit controls, system materials and text styles. Follow system styles for body text, headings and footnotes. Use a monospaced font for file contents, key names and values. Keep the system font for paths, labels and numbers.
- Define sizes in `Workspace/Layout.swift`. Prefer the system's large size for clickable controls. Make the rounded corners of cards and their inner rows concentric.
- Follow [Apple's toolbar guidelines](https://developer.apple.com/design/human-interface-guidelines/toolbars). Put navigation on the left, scope and tool selection in the middle and search and settings on the right.
- Use system colors or named assets. Use the [global accent color in Xcode](https://developer.apple.com/documentation/bundleresources/information-property-list/nsaccentcolorname) for selected rows and `accentText` for emphasized text and icons on the page.
- Use `supportingText` from `Workspace/Colors.swift` for descriptions, sources and counts. Text contrast must reach 4.5:1 on both light and dark backgrounds. Reserve `.secondary` for decorative icons and always describe status in text too.
- Choose interruptible animations from `Workspace/Motion.swift`. Avoid movement when **Reduce Motion** is on. Change the color immediately on hover so each row doesn't start a fade as the list scrolls. Mask revealed credentials as soon as the user leaves the source.

### Components by task

Paths are relative to [Layerglass/](../apps/macos/Layerglass/). For switching pages, scrolling to the top and restoring selections, see [Searching and returning to the original text](specs/configuration.md#searching-and-returning-to-the-original-text).

| Task | Component | Location |
|---|---|---|
| Keep scrolling, margins and width consistent in the main column of **Configuration** | `WorkspaceScroll` | `Config/Kinds/KindListScroll.swift` |
| Lay out sidebar groups and configuration rows | A native list and `ConfigurationSidebar` | `Shell/WindowView.swift`, `Config/ConfigurationSidebar.swift` |
| Make a whole row clickable | `clickableRow` provides inset backgrounds for hover and selection. | `Workspace/Card.swift` |
| Jump to a source, reference or documentation | Use `actionLink`. The caller checks the destination and permissions. | `Core/ActionLink.swift` |
| Show a list and details side by side or expand the content to fill the available space | `MainAreaView` gives each column its own scrolling viewport. | `Workspace/MainAreaView.swift` |
| Switch between views on a page | `segmentedTabs` sizes controls to fit the text. If space runs out, it switches to small controls and then to a pop-up menu. | `Workspace/SegmentedTabs.swift` |
| Align fact labels and values | `FactsCard` and `FactRow` align labels to the right and values to the left. Values wrap within their column. | `Workspace/FactsCard.swift` |
| Open another page | Place `ForwardArrow` at the end of the row. | `Workspace/ForwardArrow.swift` |
| Expand in place | In `DetailDisclosure`, the leading arrow and title share a button. | `Workspace/DetailDisclosure.swift` |
| Show long names, long values or nested content | `ValueView` stacks content vertically and permits horizontal scrolling when indentation crowds the text. | `Config/Panel/ValueView.swift` |
| Show front matter or manifest fields | `FieldListView` stacks the name, full value, source and description vertically. | `Config/Panel/FieldListView.swift` |
| Display Markdown in replies | `ReplyBlock` parses blocks and `ReplyText` preserves line breaks in code and the structure of tables. SwiftUI's `Text` handles only inline styles. | `Improve/Session/ReplyBlock.swift`, `Improve/Session/ReplyText.swift` |

### Exceptions to system controls

When you add custom drawing or replace a system control, record the location, the limits of the system's default behavior and how you handle them here.

| Location | Reason and approach |
|---|---|
| `Shell/WindowToolbar.swift`, `Shell/WindowSplit.swift` | Windows with toolbars retain drag records for new views. Create the toolbar and both columns once, then update their contents. Avoid [isMovableByWindowBackground](https://developer.apple.com/documentation/appkit/nswindow/ismovablebywindowbackground), which triggers a recalculation of drag regions across the window. |
| `ModuleControls` in `Shell/WindowToolbar.swift` | The system toolbar doesn't adjust its width automatically to fit SwiftUI content, so buttons can end up in the overflow menu. The control measures the available width and truncates long names. |
| `Workspace/ToolbarEdge.swift` | The default edge effect for hosted views lets text show through behind buttons. Explicitly enable the system's blurred background and separator. |
| `Workspace/MainAreaView.swift` | Replacing the scroll area under the toolbar rebuilds the glass and leaves old records behind. Keep the scroll area across the entire main area and use [contentMargins](https://developer.apple.com/documentation/swiftui/contentmarginplacement/automatic) to move both the text and the scrollbar clear of the right column. See [Investigating window overhead](testing.md#investigating-window-overhead) to verify this. |
| `App/WorkspaceHitTesting.swift` | Accessibility sometimes routes clicks in the right column to the left one. Recheck unexpected hits against the screen bounds of the currently visible controls. |
| `Core/ActionLink.swift` | Repeatedly attaching the native link style adds overhead. Reuse the system link color, cursor, keyboard activation and accessibility role for links. |
| `Config/Search/SearchField.swift`, `SearchEditor.swift` | A shared input context can insert a word selected during the last search into a new query. Give each search its own [AppKit field editor](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/TextEditing/Tasks/FieldEditor.html). Share a focus boundary between the field and results. Remove the outline when the window loses focus. |
| `FileText/FileTextNSView.swift`, `FileTextFocus.swift` | Line numbers and descriptions mixed into file contents end up on the clipboard with the text. Draw line numbers, highlights and end-of-line descriptions separately in the read-only text view. Provide descriptions separately to **VoiceOver**. Include imports, masking and end-of-line actions in the Tab order when **Keyboard navigation** is on. |
| `Workspace/FocusScrolling.swift` | SwiftUI scroll areas don't automatically reveal focused items offscreen. `revealedByFocus` uses [scrollToVisible](https://developer.apple.com/documentation/appkit/nsview/scrolltovisible(_:)) to show the current row and its neighbors. `clickableRow`, `textAction` and `actionLink` already do this. Add it to other buttons as needed. |

### Keyboard and accessibility

- Enable [autorecalculatesKeyViewLoop](https://developer.apple.com/documentation/appkit/nswindow/autorecalculateskeyviewloop) on windows the app creates so the system recalculates the Tab order when controls appear or disappear. On macOS 26, the order can still go stale after scrolling a long list. The main window asks the system to recalculate it on every Tab press. After switching pages, use Tab to check new controls. Go through long lists once in each direction. Users should be able to drag the detail divider or adjust it with the arrow keys. The divider should report the width to **VoiceOver**.
- Use [accessibilityHidden(true, isEnabled:)](https://developer.apple.com/documentation/swiftui/view/accessibilityhidden(_:isenabled:)) to hide content based on state. Passing `false` on an outer view can expose a hidden inner scroll area to **VoiceOver** again. Exclude collapsed pages from layout, hit testing and keyboard navigation.
- Include counts in sidebar headings and keep decorative icons from repeating spoken information. `Config/Panel/KeyFacts.swift` groups **Effective value** and **Value in file** separately with their headings for screen readers. Each leaf retains its own source and masking actions.
- [AccessibilityTests](../apps/macos/LayerglassUITests/AccessibilityTests.swift) checks page contrast, hit areas, descriptions and actions. If you're unsure about contrast for small text, verify it against pixels from a real window.

## Icon assets

Use [Icon Composer](https://developer.apple.com/icon-composer/) to maintain the transparent layers, lighting effects and background in `Resources/AppIcon.icon`. The system generates the sizes and appearances. The Windows build embeds an exported image of the same design.
