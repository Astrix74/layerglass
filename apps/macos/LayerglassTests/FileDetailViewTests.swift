// Line numbers refer to the file version at search or scan time. Check the version before reopening the file.

import AppKit
import SwiftUI
import Testing

@testable import Layerglass

private func file(error: ParseError? = nil) -> FileMeta {
    FileMeta(
        id: "f", real: "f", path: "~/settings.json", name: "settings.json", origin: .disk, lang: .json, state: .text,
        lines: 5, bytes: 20, secrets: 0, linkTo: nil, revision: "scanned", role: nil, error: error, definitionIssues: [])
}

@MainActor
struct FileDetailViewTests {
    @Test func changingALinkTargetRebuildsItsMarkAndKeepsTheSelectionInTheSameText() {
        func key(_ kind: MarkKind, target: String?) -> FileTextArea.ContentKey {
            let mark = Mark(
                line: 1, start: 0, end: 9, kind: kind, secret: nil, key: nil, note: nil, defines: nil,
                item: nil, file: target)
            return .init(
                version: "f|same", role: nil, tool: nil, from: 1, highlight: nil, marks: [mark],
                destinations: [], revealed: [])
        }
        let found = key(.import, target: "third")
        let missing = key(.missing, target: nil)
        #expect(found != missing)
        #expect(found.hasSameText(as: missing))
        #expect(found == key(.import, target: "third"))
    }

    @Test func requestedLinesAreMarkedOnlyForTheirOriginalVersion() {
        let detail = FileDetailView(fileID: "f", lines: 2...3, expectedRevision: "searched", userScrolled: false, scrollTo: { _ in })
        #expect(detail.marked(file(), revision: nil) == nil)
        #expect(detail.marked(file(), revision: "scanned") == nil)
        #expect(detail.marked(file(), revision: "changed-before-opening") == nil)
        #expect(detail.marked(file(), revision: "searched") == 2...3)
    }

    @Test func parseErrorLinesAlsoRequireTheScannedVersion() {
        let detail = FileDetailView(fileID: "f", lines: nil, expectedRevision: nil, userScrolled: false, scrollTo: { _ in })
        let broken = file(error: ParseError(line: 4, column: 1, code: .expectedValue))
        #expect(detail.marked(broken, revision: nil) == nil)
        #expect(detail.marked(broken, revision: "changed-before-opening") == nil)
        #expect(detail.marked(broken, revision: "scanned") == 4...4)
    }
}

/// Rescanning a different file leaves this JSON file's content, ID, and version unchanged.
private class TextSnapshot: Snapshot, @unchecked Sendable {
    let source = file()

    override func setupView(shown: [ShownSetup]) -> SetupView {
        SetupView(
            installations: [], preview: nil, scopes: [], projects: [],
            relations: ScopeRelations(usedBy: [], shared: [], sources: []))
    }
    override func windowReport() -> Report { Report(registeredFolders: [], tools: [], files: [source], folderLinks: []) }
    override func filePreview(id: String) throws -> String? {
        #expect(!Thread.isMainThread)
        return nil
    }
    override func readFile(id: String, tool: ToolId?) throws -> FileView {
        #expect(!Thread.isMainThread)
        return FileView(id: id, revision: source.revision, state: .text, text: "{}", marks: [], tokens: [])
    }
}

private final class PreviewSnapshot: TextSnapshot, @unchecked Sendable {
    override func filePreview(id: String) throws -> String? { "first screen" }
    override func readFile(id: String, tool: ToolId?) throws -> FileView {
        Issue.record("The preview lost its permission before the full read")
        throw CancellationError()
    }
}

/// Updates highlighting in a real SwiftUI view in an offscreen window to measure the user's selection and the lifetime
/// of the native text view.
@MainActor private struct HighlightedText: View {
    let content: FileView
    let file: FileMeta
    let state: FileHighlight
    let model: ConfigurationModel

    var body: some View {
        FileTextView(
            view: content, lines: FileLines(view: content), file: file,
            highlight: state.lines
        ).environment(model)
    }
}

@MainActor @Observable private final class FileHighlight {
    var lines: ClosedRange<UInt32>?
}

extension FileDetailViewTests {
    @Test func anOpenUnchangedDocumentReleasesThePreviousSnapshotAfterRefresh() async throws {
        let model = ConfigurationModel()
        let source = file()
        await model.replaceSnapshot(TextSnapshot(noHandle: .init()))
        let previous = { [weak old = model.snapshot] in old }
        var loads = 0
        let card = FileTextCard(file: source, onLoad: { _ in loads += 1 }).environment(model)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: 300),
            styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        let host = NSHostingView(rootView: card)
        window.contentView = host
        defer { window.close() }
        for _ in 0..<100 where loads == 0 {
            host.layoutSubtreeIfNeeded()
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(loads == 1 && previous() != nil)
        await model.replaceSnapshot(TextSnapshot(noHandle: .init()))
        for _ in 0..<100 where previous() != nil {
            host.layoutSubtreeIfNeeded()
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(previous() == nil)
        #expect(loads == 1)
    }

    @Test func changingOnlyTheAnnotationsPreservesTheNativeViewAndSelectedText() async throws {
        let state = FileHighlight()
        let content = FileView(id: "f", revision: "scanned", state: .text, text: "first line\nsecond line", marks: [], tokens: [])
        let root = NSHostingView(
            rootView: HighlightedText(
                content: content, file: file(),
                state: state, model: ConfigurationModel()))
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: 300),
            styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = root
        defer { window.close() }
        func text(in view: NSView) -> FileTextNSView? {
            if let text = view as? FileTextNSView { return text }
            return view.subviews.lazy.compactMap { text(in: $0) }.first
        }
        func ready(highlight: ClosedRange<UInt32>?) async throws -> FileTextNSView {
            for _ in 0..<100 {
                root.layoutSubtreeIfNeeded()
                if let text = text(in: root), let key = text.shownKey, key.highlight == highlight { return text }
                try await Task.sleep(for: .milliseconds(10))
            }
            throw CancellationError()
        }
        let original = try await ready(highlight: nil)
        let selection = NSRange(location: 2, length: 5)
        original.setSelectedRange(selection)
        state.lines = 2...2
        let updated = try await ready(highlight: 2...2)
        #expect(updated === original)
        #expect(updated.selectedRange() == selection)
    }
}

extension FileDetailViewTests {
    /// VoiceOver obtains the end-of-line description first and asks for its name and position later.
    @Test func aLineNoteStillAnswersAfterItWasHandedToTheSystem() async throws {
        let mark = Mark(
            line: 2, start: 2, end: 8, kind: .defines, secret: nil, key: nil, note: nil, defines: .mcp,
            item: nil, file: nil)
        let content = FileView(id: "f", revision: "scanned", state: .text, text: "{\n  \"docs\": {}\n}", marks: [mark], tokens: [])
        let root = NSHostingView(
            rootView: HighlightedText(content: content, file: file(), state: FileHighlight(), model: ConfigurationModel()))
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: 300),
            styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = root
        defer { window.close() }
        func note(in view: NSView) -> NSAccessibilityElement? {
            if let text = view as? FileTextNSView {
                return text.accessibilityChildren()?.lazy.compactMap { $0 as? NSAccessibilityElement }
                    .first { $0.accessibilityLabel() == "MCP" }
            }
            return view.subviews.lazy.compactMap { note(in: $0) }.first
        }
        weak var handed: NSAccessibilityElement?
        for _ in 0..<100 where handed == nil {
            root.layoutSubtreeIfNeeded()
            autoreleasepool { handed = note(in: root) }
            try await Task.sleep(for: .milliseconds(10))
        }
        let element = try #require(handed)
        #expect(note(in: root) === element)
        // The distance from the description to the window's right edge. The text area takes several layout passes to
        // fill the window, so wait until it reaches the edge before measuring.
        func margin() async throws -> CGFloat {
            let distance = { window.frame.maxX - element.accessibilityFrame().maxX }
            for _ in 0..<200 where !(0..<60).contains(distance()) {
                root.layoutSubtreeIfNeeded()
                try await Task.sleep(for: .milliseconds(10))
            }
            return distance()
        }
        let wide = try await margin()
        #expect((0..<60).contains(wide))
        #expect(window.frame.contains(element.accessibilityFrame()))
        window.setContentSize(NSSize(width: 400, height: 300))
        let narrow = try await margin()
        #expect(abs(wide - narrow) < 1)
    }
}

/// Simulates an external replacement before the directory event arrives. Every read must go through version conflict
/// recovery.
private final class ChangedTextSnapshot: Snapshot, @unchecked Sendable {
    override func filePreview(id: String) throws -> String? { throw LayerglassError.FileChanged(path: "source") }
    override func filePage(id: String, index: UInt64, reveal: Bool) throws -> FilePage {
        throw LayerglassError.FileChanged(path: "source")
    }
}

extension FileDetailViewTests {
    @Test func smallFilesArriveWithLinesAndNoIntermediatePreview() async throws {
        let model = ConfigurationModel()
        let snapshot = TextSnapshot(noHandle: .init())
        model.snapshot = snapshot
        let text = try await model.readFile("f", tool: .codex, snapshot: snapshot) { _ in
            Issue.record("Small files do not have a separate preview")
        }
        #expect(text.view.text == "{}")
        #expect(text.lines.lines == ["{}"])
    }

    @Test func changingTheSnapshotDuringPreviewCancelsTheFullRead() async {
        let model = ConfigurationModel()
        let snapshot = PreviewSnapshot(noHandle: .init())
        model.snapshot = snapshot
        await #expect(throws: CancellationError.self) {
            try await model.readFile("f", tool: .codex, snapshot: snapshot) { text in
                #expect(text == "first screen")
                model.snapshot = nil
            }
        }
        #expect(model.snapshot == nil)
    }

    @Test func previewAndPageConflictsScheduleOnlyCurrentSnapshotRefreshes() async {
        let model = ConfigurationModel()
        let snapshot = ChangedTextSnapshot(noHandle: .init())
        model.snapshot = snapshot
        model.reportVersion = 7
        await #expect(throws: LayerglassError.self) {
            try await model.readFile("f", tool: nil, snapshot: snapshot) { _ in }
        }
        #expect(model.refreshedVersion == 7)
        model.reportVersion = 8
        await #expect(throws: LayerglassError.self) {
            try await model.readPage("f", resource: nil, index: 2, permission: nil, snapshot: snapshot)
        }
        #expect(model.refreshedVersion == 8)
        let oldPermission = model.disclosure
        model.endWindowInteraction()
        model.reportVersion = 9
        await #expect(throws: CancellationError.self) {
            try await model.readPage("f", resource: nil, index: 0, permission: oldPermission, snapshot: snapshot)
        }
        model.snapshot = nil
        await #expect(throws: CancellationError.self) {
            try await model.readFile("f", tool: nil, snapshot: snapshot) { _ in }
        }
        #expect(model.refreshedVersion == 8)
    }
}

/// Contains one masked value. Clicking it reveals a fictional original value.
private final class SecretSnapshot: Snapshot, @unchecked Sendable {
    override func setupView(shown: [ShownSetup]) -> SetupView {
        SetupView(
            installations: [], preview: nil, scopes: [], projects: [],
            relations: ScopeRelations(usedBy: [], shared: [], sources: []))
    }
    override func windowReport() -> Report { Report(registeredFolders: [], tools: [], files: [file()], folderLinks: []) }
    override func revealSecret(file: String, index: UInt32, revision: String) throws -> String { "synthetic" }
}

/// Opens the original text in an offscreen window and waits for the expected text to appear.
@MainActor private final class OpenedText {
    let window: NSWindow
    private let root: NSHostingView<HighlightedText>

    init(_ content: FileView, model: ConfigurationModel) {
        root = NSHostingView(rootView: HighlightedText(content: content, file: file(), state: FileHighlight(), model: model))
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: 300), styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = root
    }

    private func text(in view: NSView) -> FileTextNSView? {
        if let text = view as? FileTextNSView { return text }
        return view.subviews.lazy.compactMap { self.text(in: $0) }.first
    }

    func shows(_ matches: (String) -> Bool) async throws -> FileTextNSView {
        for _ in 0..<200 {
            root.layoutSubtreeIfNeeded()
            if let text = text(in: root), matches(text.string) { return text }
            try await Task.sleep(for: .milliseconds(10))
        }
        throw CancellationError()
    }
}

extension FileDetailViewTests {
    private func secret(at start: UInt32) -> Mark {
        Mark(line: 1, start: start, end: start + 3, kind: .secret, secret: 0, key: nil, note: nil, defines: nil, item: nil, file: nil)
    }

    @Test func aPreparedTextStandsInOnlyWhenItShowsNothingMoreThanAllowed() {
        func key(_ revealed: Set<String>, version: String = "f|same") -> FileTextArea.ContentKey {
            .init(
                version: version, role: nil, tool: nil, from: 1, highlight: nil, marks: [], destinations: [], revealed: revealed)
        }
        #expect(key([]).canStand(for: key(["a"])))
        #expect(key(["a"]).canStand(for: key(["a", "b"])))
        #expect(!key(["a"]).canStand(for: key([])))
        #expect(!key(["a", "b"]).canStand(for: key(["a"])))
        #expect(!key([]).canStand(for: key([], version: "f|changed")))
    }

    @Test func showingHidingAndLosingPermissionReuseTheTextView() async throws {
        let model = ConfigurationModel()
        await model.replaceSnapshot(SecretSnapshot(noHandle: .init()))
        let content = FileView(id: "f", revision: "scanned", state: .text, text: "key •••", marks: [secret(at: 4)], tokens: [])
        let opened = OpenedText(content, model: model)
        defer { opened.window.close() }
        let original = try await opened.shows { $0 == "key •••" }
        opened.window.makeFirstResponder(original)
        original.clicked(onLink: "layerglass-mark:0", at: 4)
        #expect(try await opened.shows { $0 == "key synthetic" } === original)
        original.clicked(onLink: "layerglass-mark:0", at: 4)
        #expect(try await opened.shows { $0 == "key •••" } === original)

        original.clicked(onLink: "layerglass-mark:0", at: 4)
        _ = try await opened.shows { $0 == "key synthetic" }
        model.disclosure += 1
        #expect(try await opened.shows { $0 == "key •••" } === original)
        #expect(opened.window.firstResponder === original)
    }

    /// The masked value sits at the end of the first section. Revealing it moves the entire value into the second
    /// section.
    @Test func aValueThatMovesToAnotherSectionKeepsTheKeyboardFocus() async throws {
        let model = ConfigurationModel()
        await model.replaceSnapshot(SecretSnapshot(noHandle: .init()))
        let start = Layout.fileLayoutBatch - 6
        let line = String(repeating: "a", count: start - 1) + " ••• tail"
        let content = FileView(
            id: "f", revision: "scanned", state: .text, text: line, marks: [secret(at: UInt32(start))], tokens: [])
        let opened = OpenedText(content, model: model)
        defer { opened.window.close() }
        let text = try await opened.shows { $0.contains("•••") }
        text.navigatesByKeyboard = { true }
        opened.window.makeFirstResponder(text)
        text.enterByKeyboard(.selectingNext)
        let enter = try #require(
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil,
                characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 0))
        #expect(text.moveFocus(with: enter))
        #expect(try await opened.shows { $0.hasPrefix("synthetic") } === text)
        #expect(text.moveFocus(with: enter))
        #expect(try await opened.shows { $0.hasPrefix("aaa") && $0.contains("•••") } === text)
        #expect(text.focusedStop == .mark(line: 1, start: UInt32(start), kind: .secret))
    }
}
