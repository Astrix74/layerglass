import AppKit
import Testing

@testable import Layerglass

/// Uses a real AppKit editor and input context to check candidate words and verify that closing search clears the field
/// and restores focus.
@MainActor
struct SearchEditorTests {
    @Test func markedChineseTextCommitsAtTheNativeSelectionAndDoesNotSurviveClosing() throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 350, height: 70),
            styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let cell = SearchCell(textCell: "")
        let field = NSTextField()
        let editor = try #require(cell.fieldEditor(for: field))
        #expect(cell.fieldEditor(for: field) === editor)
        editor.frame = window.contentView!.bounds
        window.contentView?.addSubview(editor)
        window.makeKeyAndOrderFront(nil)
        #expect(window.makeFirstResponder(editor))
        let input = try #require(editor.inputContext)
        let client = input.client
        let selected = NSRange(location: NSNotFound, length: 0)
        client.insertText("🔍", replacementRange: selected)
        client.setMarkedText("ceng", selectedRange: NSRange(location: 4, length: 0), replacementRange: selected)
        #expect(client.hasMarkedText() && editor.hasMarkedText())
        #expect(client.markedRange() == NSRange(location: 2, length: 4))
        let caret = client.firstRect(forCharacterRange: client.selectedRange(), actualRange: nil)
        #expect(caret.height > 0)
        client.insertText("层镜", replacementRange: selected)
        #expect(!editor.hasMarkedText())
        #expect(editor.string == "🔍层镜")
        #expect(client.selectedRange() == NSRange(location: 4, length: 0))
        client.doCommand(by: #selector(NSResponder.deleteBackward(_:)))
        #expect(editor.string == "🔍层")
        cell.endSearch()
        #expect(window.firstResponder !== editor)
        #expect(editor.string.isEmpty)
        client.insertText("迟到", replacementRange: selected)
        #expect(editor.string.isEmpty)
        #expect(cell.editor == nil)
        editor.removeFromSuperview()
        let reopened = try #require(cell.fieldEditor(for: field))
        #expect(reopened !== editor)
        reopened.frame = window.contentView!.bounds
        window.contentView?.addSubview(reopened)
        #expect(window.makeFirstResponder(reopened))
        let next = try #require(reopened.inputContext)
        #expect(next !== input)
        #expect(next === reopened.inputContext)
        next.client.insertText("新", replacementRange: selected)
        client.setMarkedText("old", selectedRange: NSRange(location: 3, length: 0), replacementRange: selected)
        client.doCommand(by: #selector(NSResponder.deleteBackward(_:)))
        #expect(reopened.string == "新")
        #expect(!reopened.hasMarkedText())
        #expect(editor.string.isEmpty && !editor.hasMarkedText())
        next.client.setMarkedText("xin", selectedRange: NSRange(location: 3, length: 0), replacementRange: selected)
        #expect(reopened.hasMarkedText())
        cell.endSearch()
        #expect(!reopened.hasMarkedText())
        #expect(reopened.string.isEmpty)
    }
}
