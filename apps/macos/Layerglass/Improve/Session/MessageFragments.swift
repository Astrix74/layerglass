// When a client includes selected text, annotations, attachments, or a question in a user message, the timeline formats
// each source separately.
import SwiftUI

/// Shows the request first, then the annotated source text and user comments. Includes only the first group of context
/// when collapsed.
struct MessageFragments: View {
    let fragments: [MessageFragment]
    let open: Bool

    /// Annotation numbering still starts at 1 when there's a separate request.
    private var firstNote: Int {
        if case .request? = fragments.first { return 1 }
        return 0
    }

    var body: some View {
        let visible = open ? fragments.count : min(fragments.count, firstNote + 1)
        VStack(alignment: .leading, spacing: Layout.rowSpacing) {
            ForEach(0..<visible, id: \.self) { index in
                switch fragments[index] {
                case .request(let text):
                    Text(verbatim: text).fontWeight(.medium).lineLimit(open ? nil : 4)
                case .answer(let question, let text):
                    quoted(text) {
                        Label {
                            Text(verbatim: question).lineLimit(open ? nil : 2)
                        } icon: {
                            Image(systemName: "questionmark.bubble")
                        }
                        .font(.callout)
                    }
                case .annotation(let selection, let comment):
                    quoted(comment) {
                        Label("Annotation \(index - firstNote + 1)", systemImage: "quote.opening").font(.callout.weight(.medium))
                        Text(verbatim: selection).font(.callout).lineLimit(open ? nil : 2)
                    }
                case .pasted(let text):
                    quoted("") {
                        Label("Pasted text", systemImage: "doc.on.clipboard").font(.callout.weight(.medium))
                        Text(verbatim: text).font(.callout).lineLimit(open ? nil : 2)
                    }
                case .attachment(let name):
                    HStack(spacing: Layout.tightSpacing) {
                        Image(systemName: "paperclip").accessibilityLabel(Text("Attachment"))
                        Text(verbatim: name).lineLimit(1).truncationMode(.middle)
                    }
                    .font(.callout)
                    .foregroundStyle(.supportingText)
                }
            }
            if fragments.count > visible {
                Text("Show \(fragments.count - visible) more items").font(.callout).foregroundStyle(Color.accentText)
            }
        }
    }

    /// Shows the tool's original text on a light background and the user's words in `own` at the message's usual font
    /// weight. Shows only the original text if the user wrote nothing.
    private func quoted(_ own: String, @ViewBuilder source: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            VStack(alignment: .leading, spacing: Layout.tightSpacing, content: source)
                .foregroundStyle(.supportingText)
                .padding(.horizontal, Layout.cardRowPadding)
                .padding(.vertical, Layout.rowSpacing)
                .background(Color.page, in: RoundedRectangle(cornerRadius: Layout.cardCornerRadius))
            if !own.isEmpty {
                Text(verbatim: own).fontWeight(.medium).lineLimit(open ? nil : 3)
            }
        }
    }
}

/// The core has already identified the speaker for incoming mail and system messages. Replaces the header with a source
/// description only when both opening and closing markers are present.
struct MessageHeading {
    let label: String
    let content: String

    /// Preserves identical markers in user input verbatim.
    init(speaker: Speaker, text: String) {
        if speaker == .agent, let (note, body) = Self.mail(text) {
            label = [speaker.label, note].compactMap(\.self).joined(separator: " · ")
            content = body
            return
        }
        if speaker == .automatic {
            if let body = Self.wrapped(text, tag: "system-reminder") {
                label = String(localized: "System reminder")
                content = body
                return
            }
            if let body = Self.wrapped(text, tag: "environment_context") {
                label = String(localized: "Environment")
                content = body
                return
            }
        }
        label = speaker.label
        content = text
    }

    /// Recognizes Orca's "From: sender (type)" between matching lines of dashes. Strips an optional "Subject: " prefix
    /// and keeps the header if no text remains. Labels completion and escalation by type. Otherwise omits senders
    /// containing `_` or `:` because they usually identify sessions.
    private static func mail(_ text: String) -> (note: String?, body: String)? {
        guard text.hasPrefix("──── From: "), let end = text.firstIndex(where: \.isNewline), text[..<end].hasSuffix(" ────")
        else { return nil }
        var body = text[text.index(after: end)...]
        if body.hasPrefix("Subject: ") { body = body.dropFirst("Subject: ".count) }
        guard !body.isEmpty else { return nil }
        let head = text[..<end].dropFirst("──── From: ".count).dropLast(" ────".count)
        let sender = head.prefix { $0 != "(" }.trimmingCharacters(in: .whitespaces)
        let note: String? =
            if head.contains("(worker_done)") {
                String(localized: "Work finished")
            } else if head.contains("(escalation)") {
                String(localized: "Needs help")
            } else {
                sender.contains(where: { "_:".contains($0) }) ? nil : sender
            }
        return (note, String(body))
    }

    /// Recognizes only a single tag enclosing the entire body.
    private static func wrapped(_ text: String, tag: String) -> String? {
        let start = "<\(tag)>"
        let end = "</\(tag)>"
        guard text.hasPrefix(start), text.hasSuffix(end) else { return nil }
        let body = text.dropFirst(start.count).dropLast(end.count).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty, !body.contains(end) else { return nil }
        return body
    }
}
