// Quotes supporting the suggestion. Clicking a quote opens its session at that message.
import SwiftUI

/// The quotes a suggestion is based on.
struct SuggestionQuotes: View {
    let item: Suggestion

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.rowSpacing) {
            SectionLabel(text: "What you said")
            QuoteList(quotes: item.quotes, owner: item.id, identifier: "suggestion:quote")
        }
    }
}

/// Shows the newest quotes first, initially displaying three. Expanding reveals the rest. Uses `owner` to remember
/// whether the list is expanded.
struct QuoteList: View {
    private static let first = 3
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    let quotes: [Quote]
    let owner: String
    let identifier: String
    @Environment(ImproveModel.self) private var model

    var body: some View {
        let shown = model.place.look.quoted.contains(owner) ? quotes.count : min(quotes.count, Self.first)
        InsetBox {
            ForEach(0..<shown, id: \.self) { index in
                let quote = quotes[index]
                Button {
                    model.openSource(quote.session, turn: quote.turn)
                } label: {
                    QuoteRow(quote: quote)
                }
                .buttonStyle(.plain).clickableRow()
                .help("Open this message in its session")
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("\(identifier):\(index)")
            }
            if shown < quotes.count {
                Button {
                    Motion.moving(reduce: reduceMotion) { model.look { $0.quoted.insert(owner) } }
                } label: {
                    Text("Show \(quotes.count - shown) more")
                        .font(.callout)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, Layout.cardRowPadding)
                        .padding(.vertical, Layout.rowSpacing)
                        .contentShape(Rectangle())
                }
                .textAction().clickableRow()
                .accessibilityIdentifier("\(identifier)s:more")
            }
        }
    }
}

/// Shows the quote above its source session and time. An arrow on the right indicates that the user can jump to it.
private struct QuoteRow: View {
    let quote: Quote
    @Environment(ImproveModel.self) private var model

    var body: some View {
        HStack(spacing: Layout.headerGap) {
            VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                Text(verbatim: quote.text).lineLimit(3).fixedSize(horizontal: false, vertical: true)
                Text(verbatim: source).font(.callout).foregroundStyle(.supportingText).lineLimit(1).truncationMode(.middle)
            }
            Spacer(minLength: 0)
            ForwardArrow()
        }
        .padding(.horizontal, Layout.cardRowPadding)
        .padding(.vertical, Layout.rowSpacing)
        .contentShape(Rectangle())
    }

    /// Session titles often repeat the first message. Omit a repeated title but keep the time if available and the
    /// project if it differs from the current one.
    private var source: String {
        let name = sessionName(quote.session.title)
        let time = quote.time.map { Date(milliseconds: $0).formatted(.dateTime.month().day().hour().minute()) }
        // Identify the project if it differs from the current one so users can decide whether to change a single
        // project or apply the change globally.
        let elsewhere = quote.session.project.flatMap { $0.id == model.place.project ? nil : $0 }
        let project = elsewhere?.title(in: model.inventory.projects)
        return [quote.repeatsTitle ? nil : name, project, time].compactMap(\.self).joined(separator: " · ")
    }
}

extension Quote {
    /// Whether the session title matches the first paragraph of this message. A trailing "…" indicates truncation, so
    /// only the retained part is compared.
    var repeatsTitle: Bool {
        let opening = text.trimmingCharacters(in: .whitespacesAndNewlines).components(separatedBy: "\n\n").first ?? ""
        let words = sessionName(opening.split(whereSeparator: \.isWhitespace).joined(separator: " "))
        let title = sessionName(session.title)
        return title.hasSuffix("…") ? words.hasPrefix(title.dropLast()) : words == title
    }
}
