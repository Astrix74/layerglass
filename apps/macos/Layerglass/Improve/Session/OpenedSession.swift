// An open session tracks expanded timeline groups, filters, and detail column content. Steps load a page at a time. The
// detail column reads the body itself.
import Foundation
import Observation

/// An item in the detail column, identified by its index within the session.
enum SessionPanelItem: Hashable {
    case words(UInt32)
    case step(UInt32)
    case file(UInt32)
    case rule(UInt32)
}

/// The session page state. Each session gets a fresh instance.
@MainActor @Observable
final class OpenedSession {
    /// The views on the session page.
    enum Section: Hashable { case timeline, files, rules, info }

    /// The number of steps to fetch from the core at a time.
    private nonisolated static let page: UInt32 = 200

    let id: String
    /// The summary at the top. Until the full record loads, it comes from the list row, which subagent sessions lack.
    private(set) var summary: SessionSummary
    /// Keeps visible content in place while reading more. When reopening after a read failure, waits for all new
    /// content before displaying it.
    enum State: Equatable {
        case reading
        case ready(SessionDetail)
        case failed(String)
    }

    private(set) var state = State.reading
    private let listing: SessionListing

    /// Makes details and search available only after the entire record has loaded.
    var detail: SessionDetail? {
        if case .ready(let detail) = state { return detail }
        return nil
    }

    /// The index updates user message versions along with the timeline. Copying checks the version by group number.
    private(set) var messageVersions: [UInt32: UInt64] = [:]
    /// The rows in the timeline.
    private(set) var rows: [TimelineRow] = []
    /// The last row of each group.
    private(set) var ends = Set<TimelineRow.ID>()
    var section = Section.timeline
    var finding = false
    var query = "" {
        didSet {
            if query != oldValue {
                panel = nil
                whole = []
                search()
            }
        }
    }
    /// The message to scroll to, cleared on arrival.
    private(set) var target: TimelineRow.ID?
    /// The message just scrolled to, highlighted briefly so the user can identify it.
    private(set) var flashed: TimelineRow.ID?
    @ObservationIgnored private var fading: Task<Void, Never>?
    @ObservationIgnored private var matches: [UInt32: SessionMatch]?
    @ObservationIgnored private var searching: Task<Void, Never>?
    @ObservationIgnored private var finder = SessionReading()
    /// Groups the user wants to see in full during search. Other groups list only matching steps.
    @ObservationIgnored private var whole = Set<UInt32>()
    var filter = TimelineFilter.all { didSet { if filter != oldValue { filterChanged() } } }
    /// The contents of the detail column, or `nil` when closed.
    var panel: SessionPanelItem? {
        didSet {
            if panel != oldValue {
                pendingMove = nil
                seeking = nil
            }
            if panel == nil { filled = false }
        }
    }
    @ObservationIgnored private var pendingMove: (turn: UInt32, direction: Int)?
    /// The step to find while reading ahead.
    @ObservationIgnored private var seeking: (turn: UInt32, step: UInt32)?
    var filled = false
    /// Whether the window is so narrow that the detail column must fill it.
    var squeezed = false

    /// When the record is temporarily unreadable, remembers only the page reached and which matching groups were
    /// collapsed. Retains neither old steps nor search result text.
    private struct ReadingPlace {
        let counts: [UInt32: UInt32]
        let collapsedMatches: Set<UInt32>
    }

    @ObservationIgnored private var interrupted: ReadingPlace?
    /// Expanded groups.
    @ObservationIgnored private var open: Set<UInt32> = []
    /// Groups awaiting steps after a click to expand. Each stores the request number for that click and the animation
    /// to use when it opens.
    @ObservationIgnored private var opening: [UInt32: (request: Int, moving: (() -> Void) -> Void)] = [:]
    @ObservationIgnored private var openings = 0
    /// Steps already read, grouped by turn.
    @ObservationIgnored private var steps: [UInt32: [SessionStep]] = [:]
    @ObservationIgnored private var paging = TimelinePaging()
    /// Outcomes for the timeline rows.
    @ObservationIgnored let outcomes = StepOutcomes()
    /// Reloads the body only when the same item's content changes. Updates to other groups preserve the reading
    /// position in the detail column.
    private(set) var panelRevision = 0
    /// The session open in the core, used by the detail column to read the body.
    @ObservationIgnored private(set) var source: OpenSession?
    @ObservationIgnored private var cancellation = SessionReading()
    @ObservationIgnored private(set) var reading: Task<Void, Never>?

    /// Opens the session with ID `id` in `listing` and starts reading.
    init(id: String, in listing: SessionListing, turn: UInt32? = nil) {
        if let turn { target = .turn(turn) }
        self.id = id
        self.listing = listing
        summary =
            listing.rows.first { $0.id == id }
            ?? SessionSummary(
                id: id, title: "", folder: "", started: nil, lastActive: nil, size: nil, version: nil, model: nil,
                branch: nil, subagents: 0, counts: nil)
        reload()
    }

    /// Waits for the previous read to finish before deciding whether to resume. Gets the session again from the current
    /// list after authorization changes or a read fails.
    func reload(reopen: Bool = false) {
        let previous = reading
        reading = Task {
            await previous?.value
            guard !Task.isCancelled else { return }
            if reopen || source == nil {
                if detail == nil { state = .reading }
                let result = await listing.open(id)
                guard !Task.isCancelled else { return }
                switch result {
                case .opened(let session): source = session
                case .missing: return failed(LayerglassError.SessionGone.sentence)
                case .failed(let reason): return failed(reason)
                }
            }
            await read()
        }
    }

    /// Records that the page has scrolled to the target message.
    func reached(_ row: TimelineRow.ID) {
        target = nil
        flashed = row
        fading?.cancel()
        fading = Task {
            try? await Task.sleep(for: .seconds(Motion.flashHoldSeconds))
            if !Task.isCancelled { flashed = nil }
        }
    }

    /// Stops reading.
    func close() {
        opening = [:]
        cancellation.cancel()
        reading?.cancel()
        searching?.cancel()
        finder.cancel()
        fading?.cancel()
        outcomes.stop()
        source = nil
    }

    /// Reads to the end of the file before replacing the content. Fetches steps again for expanded groups because
    /// actions that had no result may have finished.
    private func read() async {
        guard let source else { return }
        paging.pause()
        defer {
            for turn in paging.resume() where open.contains(turn) { fetch(turn) }
        }
        let stop = cancellation
        let wanted = interrupted?.counts ?? steps.mapValues { UInt32($0.count) }
        let filter = filter
        let result = await Task.detached(priority: .userInitiated) {
            Result { () throws -> (SessionUpdate, [UInt32: [SessionStep]])? in
                guard let update = try source.read(reading: stop) else { return nil }
                let steps = wanted.map { turn, count in
                    (turn, source.steps(turn: turn, filter: filter.steps, from: 0, limit: max(count, Self.page)))
                }
                return (update, Dictionary(uniqueKeysWithValues: steps))
            }
        }.value
        guard self.source === source else { return }
        switch result {
        case .success(let (update, steps)?):
            // On recovery, the old search results are gone. Search the new record first, then give the page the details
            // and filtered rows together.
            if detail == nil, !query.isEmpty {
                search(wait: false)
                while let current = searching {
                    await current.value
                    if current == searching { break }
                }
                guard self.source === source else { return }
            }
            if case .words(let number) = panel, messageVersions[number] != update.messageVersions[number] { panelRevision += 1 }
            messageVersions = update.messageVersions
            install(update.detail, steps: filter == self.filter ? steps : [:])
        case .success(nil):
            break
        case .failure(let error):
            failed(errorSentence(error))
        }
    }

    /// Removes old details and search controls on a confirmed read failure. Keeps the existing view while reading more.
    private func failed(_ reason: String) {
        if detail != nil {
            interrupted = ReadingPlace(counts: steps.mapValues { UInt32($0.count) }, collapsedMatches: expandedMatches.subtracting(open))
        }
        state = .failed(reason)
        source = nil
        panel = nil
        finding = false
        target = nil
        flashed = nil
        fading?.cancel()
        searching?.cancel()
        finder.cancel()
        matches = nil
        opening = [:]
        paging.reset()
        rows = []
        ends = []
        steps = [:]
        messageVersions = [:]
        outcomes.stop()
    }

    /// Uses the new version as soon as the full read finishes and checks expanded groups and the detail column against
    /// it.
    func install(_ detail: SessionDetail, steps: [UInt32: [SessionStep]]) {
        let refreshing = self.detail != nil
        let turns = Set(detail.turns.map(\.number))
        if !refreshing, interrupted == nil, detail.turns.count == 1 { open.insert(detail.turns[0].number) }
        interrupted = nil
        if case .turn(let number) = target { open.insert(number) }
        open.formIntersection(turns)
        whole.formIntersection(turns)
        opening = opening.filter { turns.contains($0.key) }
        let oldSteps = self.steps
        self.steps = steps.filter { turns.contains($0.key) }
        if let panel, let previous = self.detail {
            updatePanel(panel, from: previous, to: detail, oldSteps: oldSteps)
        }
        if detail != self.detail {
            state = .ready(detail)
            summary = detail.summary
        }
        arrange()
        if let target, !rows.contains(where: { $0.id == target }) { self.target = nil }
        if refreshing, !query.isEmpty { search() }
    }

    /// Checks the group a step belongs to and the paths of files and rules because another item may now occupy the same
    /// index.
    private func updatePanel(_ item: SessionPanelItem, from old: SessionDetail, to next: SessionDetail, oldSteps: [UInt32: [SessionStep]]) {
        switch item {
        case .words(let number):
            guard let before = old.turns.first(where: { $0.number == number }),
                let after = next.turns.first(where: { $0.number == number })
            else {
                panel = nil
                return
            }
            if before.text != after.text || before.shortened != after.shortened || before.speaker != after.speaker { panelRevision += 1 }
        case .step(let number):
            let before = oldSteps.values.lazy.compactMap { $0.first { $0.number == number } }.first
            // If a step appears only in search results, wait for the new results before checking it.
            if before == nil, found(number) != nil { return }
            guard let before, let after = steps[before.turn]?.first(where: { $0.number == number }),
                after.hasContent || after.subagent != nil
            else {
                panel = nil
                return
            }
            if before != after { panelRevision += 1 }
        case .file(let number):
            let index = Int(number)
            guard old.files.indices.contains(index), next.files.indices.contains(index),
                old.files[index].path == next.files[index].path
            else {
                panel = nil
                return
            }
            if old.files[index] != next.files[index] { panelRevision += 1 }
        case .rule(let number):
            guard let before = old.rules.first(where: { $0.number == number }),
                let after = next.rules.first(where: { $0.number == number }), before.path == after.path
            else {
                panel = nil
                return
            }
            if before != after { panelRevision += 1 }
        }
    }
}

extension OpenedSession {
    /// Returns the step numbered `number` among those already read.
    func step(_ number: UInt32) -> SessionStep? {
        steps.values.lazy.compactMap { $0.first { $0.number == number } }.first ?? found(number)
    }

    /// A step from the search results. Its page may not have loaded yet.
    private func found(_ number: UInt32) -> SessionStep? {
        matches?.values.lazy.compactMap { $0.steps.first { $0.number == number } }.first
    }

    /// Reads the step's outcome when it appears on screen.
    func want(_ step: SessionStep) {
        guard let source else { return }
        outcomes.want(step) { source.previews(steps: $0) }
    }

    /// Expands or collapses a group. The `moving` callback controls whether the change animates. Collapsing a group
    /// also closes details for its steps. Steps usually load in a few milliseconds, so the group opens in one pass
    /// after they load. If they take longer than `Motion.patience`, the group opens first and shows a spinner.
    func toggle(_ turn: UInt32, moving: @escaping (() -> Void) -> Void = { $0() }) {
        if open.contains(turn) {
            return moving {
                self.open.remove(turn)
                if case .step(let number) = self.panel, self.step(number)?.turn == turn { self.panel = nil }
                self.arrange()
            }
        }
        // A second click before the group opens cancels expansion.
        if opening.removeValue(forKey: turn) != nil { return }
        openings += 1
        let request = openings
        opening[turn] = (request, moving)
        let waits = detail?.turns.contains { $0.number == turn && $0.steps > 0 } == true
        guard source != nil, matches == nil, steps[turn] == nil, waits else { return unfold(turn) }
        fetch(turn)
        Task {
            try? await Task.sleep(for: Motion.patience)
            // The user may have canceled and clicked again during the wait. The new request has its own timer.
            if opening[turn]?.request == request { unfold(turn) }
        }
    }

    /// Expands a group waiting for steps. Does nothing if it has already opened or the user canceled expansion.
    private func unfold(_ turn: UInt32) {
        guard let moving = opening.removeValue(forKey: turn)?.moving, detail?.turns.contains(where: { $0.number == turn }) == true else {
            return
        }
        moving {
            self.open.insert(turn)
            self.arrange()
        }
    }

    /// Shows every step in a group during search. If the detail column shows one of those steps, reads through it and
    /// scrolls to it so arrow key navigation can continue.
    func showWhole(_ turn: UInt32) {
        whole.insert(turn)
        arrange()
        if case .step(let number) = panel, step(number)?.turn == turn { seek(number, in: turn) }
    }

    /// Reads through step `number` and scrolls to it.
    private func seek(_ number: UInt32, in turn: UInt32) {
        guard panel == .step(number) else { return }
        if rows.contains(where: { $0.id == .step(number) }) {
            target = .step(number)
        } else if rows.contains(where: { if case .more(turn, _, _) = $0 { true } else { false } }) {
            seeking = (turn, number)
            fetch(turn)
        }
    }

    /// Copies the original text from the record. The timeline trims surrounding whitespace and shows only the start of
    /// long messages. If the read fails or the message is too long to copy in full, opens the detail column to explain
    /// why.
    func copy(_ turn: SessionTurn) {
        guard let source else { return }
        let revision = messageVersions[turn.number]
        let opened = panel
        Task {
            var complete = false
            do {
                let copied = try await Clipboard.copy(isCurrent: {
                    guard self.source === source, self.messageVersions[turn.number] == revision,
                        let current = self.detail?.turns.first(where: { $0.number == turn.number })
                    else { return false }
                    return current.speaker == turn.speaker && current.time == turn.time && current.text == turn.text
                        && current.fragments == turn.fragments && current.shortened == turn.shortened
                }) {
                    let words = try await Task.detached(priority: .userInitiated) {
                        try source.message(turn.number, revision: revision)
                    }.value
                    complete = !words.shortened
                    return words.text.isEmpty ? turn.text : words.text
                }
                if !copied || complete { return }
            } catch is Clipboard.ContentChanged {
                Clipboard.reportChange()
                return
            } catch {
                // Open the detail column to explain the read failure.
            }
            if panel == opened, self.source === source { panel = .words(turn.number) }
        }
    }

    /// Fetches the next page of steps for this group.
    func fetch(_ turn: UInt32) {
        guard let source, let version = paging.request(turn) else { return }
        let (from, filter) = (steps[turn]?.count ?? 0, filter)
        Task {
            let next = await Task.detached(priority: .userInitiated) {
                source.steps(turn: turn, filter: filter.steps, from: UInt32(from), limit: Self.page)
            }.value
            guard paging.finish(turn, version: version), source === self.source, !next.isEmpty,
                detail?.turns.contains(where: { $0.number == turn }) == true
            else { return }
            steps[turn, default: []] += next
            if opening[turn] != nil { unfold(turn) } else { arrange() }
            if let move = pendingMove, move.turn == turn {
                moveStep(by: move.direction)
            }
            if let sought = seeking, sought.turn == turn {
                seeking = nil
                seek(sought.step, in: turn)
            }
        }
    }

    /// Discards previously loaded steps when the filter changes. Filtering by step kind expands every group with
    /// content.
    private func filterChanged() {
        steps = [:]
        opening = [:]
        whole = []
        paging.reset()
        panel = nil
        open = filter == .all ? expandedMatches : Set(detail?.turns.map(\.number) ?? [])
        if query.isEmpty { arrange() } else { search(wait: false) }
    }

    /// Lays out the timeline again when expanded groups or loaded steps change.
    private func arrange() {
        guard let turns = detail?.turns else { return }
        let next = filter.rows(turns: turns, open: open, steps: steps, matches: matches, whole: whole)
        guard next != rows else { return }
        rows = next
        ends = TimelineRow.ends(of: next)
    }

    /// Expands every matching group because a match may fall on lines hidden while collapsed.
    private var expandedMatches: Set<UInt32> { matches.map { Set($0.keys) } ?? [] }

    /// Runs only the last query in a burst of typing. New input and closing the page both cancel the current query.
    private func search(wait: Bool = true) {
        searching?.cancel()
        finder.cancel()
        let words = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty, let source else {
            searching = nil
            matches = nil
            arrange()
            return
        }
        let (filter, stop) = (filter.steps, SessionReading())
        finder = stop
        searching = Task {
            if wait { try? await Task.sleep(for: .milliseconds(Layout.textSearchWaitMilliseconds)) }
            guard !Task.isCancelled else { return }
            let hits = await Task.detached(priority: .userInitiated) {
                source.search(query: words, filter: filter, reading: stop)
            }.value
            guard !Task.isCancelled, self.source === source else { return }
            adopt(hits)
        }
    }

    /// Replaces the search results. If the detail column shows a step, checks whether it's still listed and whether it
    /// changed.
    func adopt(_ hits: [SessionMatch]) {
        // Old rows remain visible after a filter change. A step opened during that interval may no longer have content.
        let opened: UInt32? = if case .step(let number) = panel { number } else { nil }
        let before = opened.flatMap(step)
        matches = Dictionary(uniqueKeysWithValues: hits.map { ($0.turn, $0) })
        open.formUnion(expandedMatches.subtracting(interrupted?.collapsedMatches ?? []))
        arrange()
        guard let opened else { return }
        // The step we're reading ahead to find isn't in the layout yet.
        let listed = seeking != nil || rows.contains { $0.id == .step(opened) }
        if let after = step(opened), listed {
            if after != before { panelRevision += 1 }
        } else {
            panel = nil
        }
    }

    /// Jumps back to the timeline from a file change or a suggestion's evidence and reveals the message even if a
    /// filter was active.
    func jump(to number: UInt32) {
        panel = nil
        section = .timeline
        filter = .all
        query = ""
        open.insert(number)
        arrange()
        target = .turn(number)
    }

    /// Moves to the next or previous step that can be opened in the expanded groups.
    func moveStep(by direction: Int) {
        pendingMove = nil
        guard case .step(let number) = panel,
            let index = rows.firstIndex(where: { $0.id == .step(number) })
        else { return }
        var next = index + direction
        while rows.indices.contains(next) {
            switch rows[next] {
            case .step(let step) where step.hasContent || step.subagent != nil:
                panel = .step(step.number)
                target = .step(step.number)
                return
            case .more(let turn, _, _):
                pendingMove = (turn, direction)
                fetch(turn)
                target = rows[next].id
                return
            case .day, .turn, .step, .rest:
                next += direction
            }
        }
    }
}
