// A scalar value and its reveal button. The value's own `Written` identifies its source. The button checks the file,
// revision, and secret index against the scan snapshot in use at the time of the click. The original value stays in
// this view until the revision changes or the detail view closes (see "Display" in docs/security-model.md).

import SwiftUI

/// Shows text verbatim. If the entire text is a masked value, an eye button beside it reveals the original on click.
struct SecretText: View {
    /// The text, or its mask when hidden.
    let text: String
    /// The index of the masked value in the file, or `nil` for unmasked text.
    let secret: UInt32?
    /// The file the value comes from. If the source leaves the report, the file is nil and the interface keeps the
    /// value masked.
    let file: FileMeta?
    @Environment(ConfigurationModel.self) private var model
    /// The revealed value with its file, revision, and index. Shows it only when all three still match because the same
    /// index may identify a different value after an edit. Discards it on revision changes.
    @State private var shown: (key: String, value: String)?
    /// Identifies the displayed value in the same way as `key`. Revealing it requires a response from the core. If the
    /// identity changes before the response arrives, the view discards the value.
    @State private var showing: String?
    @State private var problem: String?
    /// Cancels pending requests immediately on another click, a page change, or hiding the value.
    @State private var pending: Task<Void, Never>?

    /// Shows masked text by default. On a click, requests the corresponding value from the core for this file revision.
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.tightSpacing) {
            Text(verbatim: revealed ?? text)
                .font(.body.monospaced())
                .textSelection(.enabled)
            if let secret, file != nil {
                let words = revealed == nil ? String(localized: "Show the value") : String(localized: "Hide the value")
                Button {
                    toggle(secret)
                } label: {
                    Image(systemName: revealed == nil ? "eye" : "eye.slash")
                }
                .buttonStyle(.plain)
                .revealedByFocus()
                .help(words)
                .accessibilityLabel(Text(verbatim: words))
            }
            if let problem {
                Text(verbatim: problem)
                    .font(.caption)
                    .foregroundStyle(.orange)
            }
        }
        // Discard the revealed value on a revision change. It belongs to the revision that's no longer on display.
        .onDisappear {
            pending?.cancel()
            pending = nil
            shown = nil
        }
        .onChange(of: key, initial: true) {
            pending?.cancel()
            pending = nil
            showing = key
            shown = nil
            problem = nil
        }
    }

    /// The file, revision, and index of this value, or `nil` for a value that isn't masked.
    private var key: String? {
        guard let file, let secret else { return nil }
        return "\(model.disclosure)|\(file.id)|\(file.revision)|\(secret)"
    }

    /// The original value, available only if the user revealed it and the file and revision still match.
    private var revealed: String? {
        guard let shown, shown.key == key else { return nil }
        return shown.value
    }

    /// Reveals the value or masks it again.
    private func toggle(_ secret: UInt32) {
        pending?.cancel()
        pending = nil
        if revealed != nil {
            shown = nil
            return
        }
        guard let key, let file, let snapshot = model.snapshot else { return }
        pending = Task {
            do {
                let value = try await model.revealSecret(
                    file: file.id, index: secret, revision: file.revision, snapshot: snapshot)
                // Discard the value if the revision changed while we waited.
                guard !Task.isCancelled, key == showing, self.key == key else { return }
                shown = (key, value)
                problem = nil
            } catch {
                // If the revision changed while we waited, discard the message about the previous revision.
                guard !Task.isCancelled, key == showing, self.key == key else { return }
                problem = errorSentence(error)
            }
        }
    }
}
