// The copy button and clipboard. Long content appears in separate blocks that can't all be selected at once, so we
// provide a dedicated button.
import SwiftUI

/// Writes to the clipboard. Reading the full text can take time. Skips the write if the user copies something else in
/// the meantime.
@MainActor
enum Clipboard {
    /// Other content replaced the original selection at the same location during the read.
    struct ContentChanged: Error {
        static var message: String { String(localized: "The content changed. Select it again to copy it.") }
    }

    /// Asks the window to prompt the user to select the content again because the original button may have disappeared
    /// along with it.
    static func reportChange() {
        guard let window = NSApp.keyWindow else {
            NSSound.beep()
            return
        }
        let alert = NSAlert()
        alert.messageText = ContentChanged.message
        alert.beginSheetModal(for: window) { _ in }
    }

    /// The sequence number of the latest click on Copy.
    private static var requests = 0

    /// Replaces the clipboard contents with the text just read.
    static func write(_ text: String, to board: NSPasteboard = .general) {
        board.clearContents()
        board.setString(text, forType: .string)
    }

    /// Reads the text and returns whether it was written to the clipboard. Returns `false` even on a read error if the
    /// task was canceled, a newer copy was requested or the clipboard changed. Otherwise propagates read errors and
    /// throws `ContentChanged` if the selection changed.
    static func copy(
        to board: NSPasteboard = .general, isCurrent: () -> Bool = { true }, _ text: @MainActor () async throws -> String
    ) async throws -> Bool {
        requests += 1
        let (request, before) = (requests, board.changeCount)
        var wanted: Bool { request == requests && board.changeCount == before && !Task.isCancelled }
        do {
            let text = try await text()
            guard wanted else { return false }
            guard isCurrent() else { throw ContentChanged() }
            write(text, to: board)
            return true
        } catch {
            guard wanted else { return false }
            throw error
        }
    }
}

/// Copies text to the clipboard and briefly changes the icon to a checkmark before switching back.
struct CopyButton: View {
    /// Tells VoiceOver what the button copies.
    let title: Text
    /// Checks before writing that the content selected at click time is still there.
    var isCurrent: @MainActor () -> Bool = { true }
    /// Fetches the text only after a click. If the fetch fails, throws an error and leaves the clipboard unchanged.
    let text: @MainActor () async throws -> String
    @State private var copied = 0

    var body: some View {
        Button {
            Task {
                do {
                    if try await Clipboard.copy(isCurrent: isCurrent, text) { copied += 1 }
                } catch is Clipboard.ContentChanged {
                    Clipboard.reportChange()
                } catch {
                    NSSound.beep()
                }
            }
        } label: {
            Label {
                title
            } icon: {
                // Stack the icons so switching between them keeps the button the same size and nearby content in place.
                ZStack {
                    Image(systemName: "doc.on.doc").opacity(copied > 0 ? 0 : 1)
                    Image(systemName: "checkmark").opacity(copied > 0 ? 1 : 0)
                }
            }
        }
        .revealedByFocus()
        .task(id: copied) {
            guard copied > 0 else { return }
            try? await Task.sleep(for: .seconds(1.5))
            if !Task.isCancelled { copied = 0 }
        }
    }
}
