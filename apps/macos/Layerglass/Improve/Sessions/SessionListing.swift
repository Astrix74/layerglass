// The session list reads only the start and end of each record. Selections belong to the current tool, configuration
// folder, and project.
import Observation
import SwiftUI

/// The list and its read operation. Changing scope stops the previous read and suppresses late results.
@MainActor @Observable
final class SessionListing {
    /// The current stage of loading the list.
    enum State: Equatable {
        case loading
        case ready
        /// Layerglass can't read this tool's sessions yet.
        case unsupported
        case failed(String)
    }

    private(set) var source: ReviewPlace?
    private(set) var state = State.loading
    /// All sessions, most recently used first.
    private(set) var rows: [SessionSummary] = []
    var selected = Set<String>()
    /// Search terms can match different parts of the title, project path, and branch.
    var filter = ""
    var finding = false

    /// The lookup result used to open sessions.
    private(set) var found: FoundSessions?

    /// Keeps old rows available for browsing while authorization updates. Submitting a review requires a valid list.
    var authorized: FoundSessions? {
        guard state == .ready, let found, found.usable() else { return nil }
        return found
    }

    @ObservationIgnored private var snapshot: Snapshot?
    @ObservationIgnored private var cancellation: SessionReading?
    /// The lookup in progress. Opening a session waits for it to finish.
    @ObservationIgnored private(set) var loading: Task<Void, Never>?
    /// The rows that pass the filter.
    var visible: [SessionSummary] {
        let words = filter.split(whereSeparator: \.isWhitespace)
        guard !words.isEmpty else { return rows }
        return rows.filter { row in
            let fields = [row.name, row.title, row.folder, row.branch ?? ""]
            return words.allSatisfy { word in fields.contains { $0.localizedStandardContains(word) } }
        }
    }

    /// Preserves the original selection if a refresh fails, but the hidden list doesn't accept selection changes.
    var canSelect: Bool { state == .ready && !rows.isEmpty }

    /// Binds a checkbox to a session's selection state.
    func selection(_ id: String) -> Binding<Bool> {
        Binding(
            get: { self.selected.contains(id) },
            set: {
                guard self.canSelect else { return }
                if $0 { self.selected.insert(id) } else { self.selected.remove(id) }
            })
    }

    /// Selects only sessions visible after filtering. Typing a filter doesn't clear sessions checked individually.
    @discardableResult
    func selectVisible() -> Bool {
        guard canSelect else { return false }
        selected = Set(visible.map(\.id))
        return true
    }

    /// Handles Esc only when the list has a selection. Otherwise, leaves it to the system.
    @discardableResult
    func clearSelection() -> Bool {
        guard canSelect, !selected.isEmpty else { return false }
        selected = []
        return true
    }

    /// Reselects these sessions. If the list hasn't loaded, remembers them until it loads and then removes any that are
    /// gone.
    func restore(_ sessions: [String]) {
        selected.formUnion(sessions)
        if state == .ready { replaceRows(rows) }
    }

    /// Clears selections that are no longer in the list after a refresh within the same scope.
    func replaceRows(_ rows: [SessionSummary]) {
        self.rows = rows
        state = .ready
        if rows.isEmpty { finding = false }
        selected.formIntersection(rows.map(\.id))
    }

    /// Lists sessions for `source`. If the scope hasn't changed, replaces only the snapshot and keeps the list. If the
    /// old list is no longer usable, reloads it and returns `true` to indicate that any open session must also be
    /// reopened.
    @discardableResult
    func show(_ source: ReviewPlace, from snapshot: Snapshot) -> Bool {
        self.snapshot = snapshot
        guard source != self.source else {
            guard expired else { return false }
            load()
            return true
        }
        close()
        self.snapshot = snapshot
        self.source = source
        filter = ""
        guard readsSessions(tool: source.tool) else {
            state = .unsupported
            return false
        }
        state = .loading
        load()
        return false
    }

    /// Whether the last lookup failed or the window's authorization changed after the list loaded.
    private var expired: Bool {
        if case .failed = state { true } else { found?.usable() == false }
    }

    /// Repeats the lookup and keeps the current list visible until the new results arrive.
    func reload() {
        guard source != nil, state != .unsupported, state != .loading else { return }
        load()
    }

    /// Clears the list and stops all reads. With no scope to list, the page reports that there are no sessions instead
    /// of showing a spinner indefinitely.
    func close() {
        state = .ready
        finding = false
        cancellation?.cancel()
        loading?.cancel()
        loading = nil
        found = nil
        source = nil
        cancellation = nil
        snapshot = nil
        selected = []
        rows = []
    }

    /// Only a successful list read can confirm that an ID no longer exists.
    enum Lookup {
        case opened(OpenSession)
        case missing
        case failed(String)
    }

    /// Opens the session with ID `id`, which may belong to a subagent. Waits for any pending lookup to finish.
    func open(_ id: String) async -> Lookup {
        // Another lookup may have started while we waited.
        while let current = loading {
            await current.value
            if current == loading { break }
        }
        if case .failed(let reason) = state { return .failed(reason) }
        guard let found = authorized else { return .failed(LayerglassError.NotScanned.sentence) }
        guard let session = found.open(id: id) else { return .missing }
        return .opened(session)
    }

    /// Runs the lookup in the background and stops any unfinished previous lookup.
    private func load() {
        guard let source, let snapshot else { return }
        if expired { found = nil }
        cancellation?.cancel()
        let stop = SessionReading()
        cancellation = stop
        loading = Task {
            let result = await Task.detached(priority: .userInitiated) {
                Result { () throws -> (FoundSessions, [SessionSummary]) in
                    let found = try snapshot.sessions(setup: source.setup, project: source.project, reading: stop)
                    return (found, found.rows())
                }
            }.value
            guard cancellation === stop else { return }
            // The window's authorization changed during the lookup. Try again with the new snapshot.
            if self.snapshot !== snapshot, (try? result.get())?.0.usable() != true { return load() }
            switch result {
            case .success(let (found, rows)):
                self.found = found
                replaceRows(rows)
            case .failure(let error):
                finding = false
                found = nil
                state = .failed(errorSentence(error))
            }
        }
    }
}
