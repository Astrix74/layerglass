// Improve pages in the main window area show read progress, failure details, the session list, and the open session.
import SwiftUI

/// Keeps the list underneath so its scroll position and filters survive a return from a session.
struct ImprovePage: View {
    /// Shows nothing once the module stops.
    let module: ImproveModule
    /// The current width of the main area.
    let width: CGFloat

    /// Shows the session over the list and disables interaction with the list while covered.
    var body: some View {
        if let model = module.model {
            switch model.phase {
            case .loading:
                ReadingProgress()
            case .failed(let reason):
                ContentUnavailableView {
                    Label("Couldn’t read the configuration", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(verbatim: reason)
                } actions: {
                    Button("Retry") { module.restart() }.accessibilityIdentifier("improve:retry")
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .ready:
                ZStack {
                    let covered = model.session != nil || model.place.page != .sessions
                    SessionListPage()
                        .accessibilityHidden(true, isEnabled: covered)
                        .opacity(covered ? 0 : 1)
                        .disabled(covered)
                    switch model.place.page {
                    case .sessions:
                        if let session = model.session {
                            SessionPage(session: session, width: width).id(session.id)
                        }
                    case .suggestions:
                        SuggestionsPage(width: width).id(model.listing.source)
                    case .results:
                        ResultsPage(width: width).id(model.listing.source)
                    }
                }
                .pageArrival(when: model.arrivals)
                .background(Color.page)
                .overlay(alignment: .bottom) {
                    if model.place.page == .sessions { ChangeNotice(changes: model.changes) }
                }
                .environment(model)
                .task { await ToolIcons.shared.load() }
            }
        }
    }
}

/// A header shared by all three pages, with the same icon and name as the sidebar.
struct ImproveHeading<Actions: View>: View {
    let page: ImproveSection
    @ViewBuilder let actions: Actions

    var body: some View {
        PageHeading(title: page.title, symbol: page.symbol) { actions }
    }
}

/// A centered message for empty or unreadable content. Takes the full row because rows in the scroll view align left by
/// default.
struct ImproveNotice<Actions: View>: View {
    let title: LocalizedStringKey
    let symbol: String
    var text: Text?
    @ViewBuilder let actions: Actions

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: symbol)
        } description: {
            text
        } actions: {
            actions
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, Layout.pagePadding)
    }
}

extension ImproveNotice where Actions == EmptyView {
    /// Shows only a message with no follow-up action.
    init(_ title: LocalizedStringKey, symbol: String, text: Text? = nil) {
        self.init(title: title, symbol: symbol, text: text) { EmptyView() }
    }
}

/// No tools are available to view on this Mac yet.
struct NoTools: View {
    var body: some View {
        ImproveNotice(
            "No tools detected", symbol: "magnifyingglass",
            text: Text("Sessions and suggestions appear here after you use one of these tools: \(names)."))
    }

    private var names: String { ToolId.supported.map(\.name).formatted(.list(type: .and)) }
}

/// A centered progress spinner.
struct ReadingProgress: View {
    var body: some View {
        ProgressView()
            .accessibilityLabel("Reading sessions…")
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// A shared scroll view for Improve pages. Centers content at the same maximum width as configuration pages. Creates
/// rows on demand to avoid laying out long lists all at once.
struct ImproveScroll<Content: View>: View {
    @ViewBuilder let content: Content
    @State private var scrolled = false

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) { content }
                .lineSpacing(Layout.proseLineSpacing)
                .frame(maxWidth: Layout.pageWidth, alignment: .leading)
                .frame(maxWidth: .infinity)
                .padding(Layout.pagePadding)
        }
        .toolbarEdge(scrolled: $scrolled)
    }
}
