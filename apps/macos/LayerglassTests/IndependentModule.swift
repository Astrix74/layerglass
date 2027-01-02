// A second module independent of Configuration. Unit tests install it in a real window. `pnpm check:workspace` also
// uses swiftc to type-check this module with Workspace and Shell. That build omits Configuration and the Rust bridge,
// so any reference to either from the shell fails to compile.
import SwiftUI

#if !ISOLATED_WORKSPACE
@testable import Layerglass
#endif

/// A reading session created when the module starts and released when it stops.
@MainActor @Observable
final class ReadingSession {
    enum Page: Hashable, Sendable { case list, article }
    var history = VisitHistory(Page.list, capacity: 2)
    var squeezed = false
    var searching = false
    var expanded = true
    var visibleArticle: String?
}

/// Uses only its own pages and interface state. Can load in a window, navigate, and close the detail view even without
/// tools or a home folder.
@MainActor @Observable
final class ReadingModule: WindowModule {
    let id: String
    let title = "Library"
    let symbol = "book"
    var enabled = true
    var available: Bool { enabled }
    private(set) var session: ReadingSession?
    /// The number of times the module has started.
    private(set) var starts = 0
    @ObservationIgnored var didStop: (() -> Void)?

    init(id: String) { self.id = id }

    var running: Bool { session != nil }
    var loading: Bool { false }
    func start() {
        guard session == nil, available else { return }
        session = ReadingSession()
        starts += 1
    }
    func stop() {
        guard session != nil else { return }
        session = nil
        didStop?()
    }
    func lookAgain() {}
    func hideSecrets() {}
    func settle() async {}

    var windowTitle: String? { session.map { $0.history.current == .article ? "Article" : "Library" } }
    var canGoBack: Bool { session?.history.canGoBack == true }
    var canGoForward: Bool { session?.history.canGoForward == true }
    func move(by step: Int) { session?.history.move(by: step) }
    var acceptsCommands: Bool { true }
    var searching: Bool {
        get { session?.searching == true }
        set { session?.searching = newValue }
    }
    var expanded: Bool {
        get { session?.expanded == true }
        set { session?.expanded = newValue }
    }
    var selection: Binding<AnyHashable?> {
        let shown = session
        return Binding { [weak shown] in
            shown.map { AnyHashable($0.history.current) }
        } set: { [weak self, weak shown] page in
            guard let shown, self?.session === shown, let page = page?.base as? ReadingSession.Page else { return }
            shown.history.append(page)
        }
    }

    var sidebarRows: AnyView {
        AnyView(
            Text(verbatim: "Article")
                .tag(SidebarItem(module: id, page: ReadingSession.Page.article)))
    }
    var toolbar: AnyView { AnyView(EmptyView()) }
    func page(width: CGFloat) -> AnyView {
        guard let session else { return AnyView(EmptyView()) }
        return AnyView(ReadingPage(session: session, width: width))
    }
    var searchPanel: AnyView { AnyView(Text(verbatim: "Search the library")) }

    var commands: [ModuleCommand] {
        [
            ModuleCommand(title: "Open Article", symbol: "doc.text", key: "") { [weak self] _ in
                self?.session?.history.append(.article)
            }
        ]
    }
    @ObservationIgnored var runCommand: ((ModuleCommand) -> Void)?
    var statusText: String? { nil }
    func settings(show: @escaping () -> Void, close: @escaping () -> Void) -> AnyView {
        AnyView(Section { Text(verbatim: "Library folder") })
    }
}

/// A list and an article using the same shared layout as Configuration.
private struct ReadingPage: View {
    @Bindable var session: ReadingSession
    let width: CGFloat

    var body: some View {
        let reading = session.history.current == .article
        MainAreaView(
            room: width, open: reading, filled: false,
            immediate: false, squeezed: $session.squeezed
        ) {
            Card {
                CardRow { Text(verbatim: "Collection") }
            }
        } detail: { _ in
            FactsCard {
                FactRow(label: "Title") {
                    Text(verbatim: "Article")
                        .onAppear { session.visibleArticle = "Article" }
                        .onDisappear { session.visibleArticle = nil }
                }
            }
        }
    }
}
