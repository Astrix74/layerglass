// The scan thread reports installation status first so the window can offer tool selection. The same scan then delivers
// the complete configuration.
import Foundation

/// Swift's implementation of UniFFI startup progress. It doesn't retain the window during the scan.
final class WindowScanProgress: ScanProgress {
    /// A weak reference for scan callbacks so late progress updates are discarded once the window is gone.
    private weak let model: ConfigurationModel?

    /// Records which window should receive progress updates for this scan.
    init(model: ConfigurationModel) { self.model = model }

    /// Publishes the newly verified versions and installation status on the main thread.
    func foundTools(tools: [ToolHeading]) {
        Task { @MainActor [weak model] in model?.receivedStartingTools(tools) }
    }
}
