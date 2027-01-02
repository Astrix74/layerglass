// The priority for operations that affect file watching.

import Foundation

/// FSEvents waits synchronously for its watcher thread during scans and folder changes. Runs `work` on a queue at the
/// system's default priority so the window receives the original result or error asynchronously. The Dispatch
/// `detached` flag lets the work inherit the queue's priority.
func withFileWatcherPriority<Value: Sendable, Failure: Error>(
    _ work: @escaping @Sendable () throws(Failure) -> Value
) async throws(Failure) -> Value {
    let result: Result<Value, Failure> = await withCheckedContinuation { continuation in
        DispatchQueue.global(qos: .default).async(flags: .detached) {
            continuation.resume(returning: Result(catching: work))
        }
    }
    return try result.get()
}
