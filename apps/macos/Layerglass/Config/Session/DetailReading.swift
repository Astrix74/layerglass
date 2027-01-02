// Detail views read from the snapshot by ID. Permission to reveal secrets applies only to the current page and detail
// view. Stale files trigger just one refresh request.
import Foundation

extension ConfigurationModel {
    /// Handles cancellation and stale revisions the same way for the first screen, full annotations, and paged reads so
    /// an early first-screen failure can't bypass a refresh.
    private func readDetail<Value: Sendable>(
        _ snapshot: Snapshot,
        operation: @escaping @Sendable () async throws -> Value
    ) async throws -> Value {
        guard self.snapshot === snapshot else { throw CancellationError() }
        let version = reportVersion
        do {
            let task = Task.detached(priority: .userInitiated) {
                try Task.checkCancellation()
                return try await operation()
            }
            let result = try await withTaskCancellationHandler {
                try await task.value
            } onCancel: {
                task.cancel()
            }
            guard !Task.isCancelled, self.snapshot === snapshot else { throw CancellationError() }
            return result
        } catch let error as LayerglassError {
            if case .FileChanged = error, self.snapshot === snapshot, !Task.isCancelled {
                refreshChangedSnapshot(version)
            }
            throw error
        }
    }

    /// Verifies the file, resolves references, and splits lines in one background read. Only large files need a
    /// separate masked first screen sent to the window early.
    func readFile(
        _ id: String, tool: ToolId?, snapshot: Snapshot, previous: (view: FileView, lines: FileLines)? = nil,
        onPreview: (@MainActor @Sendable (String) throws -> Void)? = nil
    ) async throws -> (view: FileView, lines: FileLines) {
        try await readDetail(snapshot) {
            if let onPreview, let text = try snapshot.filePreview(id: id) {
                try await MainActor.run {
                    guard !Task.isCancelled, self.snapshot === snapshot else { throw CancellationError() }
                    try onPreview(text)
                    guard self.snapshot === snapshot else { throw CancellationError() }
                }
            }
            try Task.checkCancellation()
            let view = try snapshot.readFile(id: id, tool: tool)
            try Task.checkCancellation()
            if let previous, previous.view.revision == view.revision, previous.view.marks == view.marks {
                return (view, previous.lines)
            }
            return (view, FileLines(view: view))
        }
    }

    /// Checks permission to display each section before and after reading it. Directory members require a resource
    /// reference registered by the snapshot.
    func readPage(
        _ file: String, resource: ResourceFile?, index: UInt64, permission: Int?,
        snapshot: Snapshot
    ) async throws -> FilePage {
        guard permission == nil || permission == disclosure else { throw CancellationError() }
        let page = try await readDetail(snapshot) {
            func read(_ at: UInt64) throws -> FilePage {
                try Task.checkCancellation()
                if let resource {
                    return try snapshot.resourcePage(file: resource, index: at, reveal: permission != nil)
                }
                return try snapshot.filePage(id: file, index: at, reveal: permission != nil)
            }
            do {
                return try read(index)
            } catch let error as LayerglassError {
                // Stay on the last page if the file shrinks. Let the window display other errors.
                guard case .NotText = error, index > 0 else { throw error }
                let first = try read(0)
                guard index >= first.count else { throw error }
                return first.count == 1 ? first : try read(first.count - 1)
            }
        }
        guard permission == nil || permission == disclosure else { throw CancellationError() }
        return page
    }

    /// Requests a single refresh only for a report still on screen, combining requests from the same batch of stale
    /// files.
    func refreshChangedSnapshot(_ version: Int) {
        guard version == reportVersion, refreshedVersion != version else { return }
        refreshedVersion = version
        lookAgain()
    }

    /// Reads the masked value at `index` in `file` when the user clicks to reveal it. Refuses if the file has changed
    /// since the displayed `revision` (see "Display" in docs/security-model.md). Passes the original value only to the
    /// calling view without retaining it here.
    func revealSecret(file: String, index: UInt32, revision: String, snapshot: Snapshot? = nil) async throws -> String {
        guard let snapshot = snapshot ?? self.snapshot, snapshot === self.snapshot else { throw CancellationError() }
        let permission = disclosure
        let version = reportVersion
        do {
            let task = Task.detached(priority: .userInitiated) {
                try Task.checkCancellation()
                return try snapshot.revealSecret(file: file, index: index, revision: revision)
            }
            let result = try await withTaskCancellationHandler {
                try await task.value
            } onCancel: {
                task.cancel()
            }
            guard !Task.isCancelled, permission == disclosure, self.snapshot === snapshot else { throw CancellationError() }
            return result
        } catch let error as LayerglassError {
            if case .FileChanged = error, permission == disclosure, self.index.files[file]?.revision == revision, !Task.isCancelled {
                refreshChangedSnapshot(version)
            }
            throw error
        }
    }
}
