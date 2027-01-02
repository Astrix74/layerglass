// Coordinates background opening with retirement on the main thread. The caller starts one open operation per instance.
// Retirement prevents late registration and hands back a registered core at most once.
import Synchronization

/// Moves from unopened to open to retired, never backward.
final class OpenedCore: Sendable {
    /// The core's current state.
    private enum State {
        case waiting
        case opened(Core)
        case retired
    }

    private let state = Mutex(State.waiting)

    /// The active core, or `nil` before opening or after retirement.
    var core: Core? {
        state.withLock { if case .opened(let core) = $0 { core } else { nil } }
    }

    /// Opens the core with `make` and registers it. Skips opening if the window has retired and skips registration if
    /// it retires during opening. Throws in either case so no read follows.
    func open(_ make: () throws -> Core) throws -> Core {
        try state.withLock { if case .retired = $0 { throw CancellationError() } }
        let core = try make()
        try state.withLock {
            if case .retired = $0 { throw CancellationError() }
            $0 = .opened(core)
        }
        return core
    }

    /// Retires the window and hands back the core for cleanup. Returns `nil` if the core never opened or was already
    /// handed back.
    func retire() -> Core? {
        state.withLock { current in
            defer { current = .retired }
            return if case .opened(let core) = current { core } else { nil }
        }
    }
}
