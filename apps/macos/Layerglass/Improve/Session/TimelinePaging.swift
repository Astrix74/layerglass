// During a timeline refresh, remember only which groups need another page. Once the new record is in place, resume
// reading from the updated positions.
struct TimelinePaging {
    private var version = 0
    private var paused = false
    private var pending = Set<UInt32>()

    /// Fetches only one page at a time per group. During refresh, retains requests without reading the next page from
    /// the old record.
    mutating func request(_ turn: UInt32) -> Int? {
        guard pending.insert(turn).inserted, !paused else { return nil }
        return version
    }

    /// Rejects results from an old version so they can neither appear on screen nor remove requests for the new
    /// version.
    mutating func finish(_ turn: UInt32, version: Int) -> Bool {
        self.version == version && pending.remove(turn) != nil
    }

    /// Pauses paging until refresh completes because pages already in flight can't be appended to the new record.
    mutating func pause() {
        version += 1
        paused = true
    }

    /// Returns requests left unfinished before the refresh and those added during it.
    mutating func resume() -> Set<UInt32> {
        paused = false
        defer { pending = [] }
        return pending
    }

    /// Drops all previous page requests when the filter changes. A full session read in progress still takes priority.
    mutating func reset() {
        version += 1
        pending = []
    }
}
