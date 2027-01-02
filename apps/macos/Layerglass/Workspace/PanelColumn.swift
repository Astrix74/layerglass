// Calculates how to divide the width to the right of the sidebar between the page and the detail column. No drawing
// happens here. `MainAreaView` uses the results for layout, and unit tests exercise the calculations directly
// (`LayerglassTests/PanelColumnTests.swift`). When the detail column is closed, the page takes all the space. Side by
// side, clamp the preferred detail width to leave at least `pageMinWidth` for the page. Filling the window keeps that
// page width underneath so restoring the column requires no new layout. If both columns cannot fit, each takes the
// entire available width.

import CoreGraphics

/// The widths of the page and the detail column.
struct PanelColumn: Equatable {
    /// The page width. The page keeps this width underneath the detail column when covered.
    let page: CGFloat
    /// The detail column width, or 0 when closed.
    let panel: CGFloat
    /// The detail column covers the entire page because the user chose to fill the window or the window is too narrow.
    let covers: Bool
    /// The window is too narrow to fit both columns side by side. The detail column must cover the page, so "Restore"
    /// is unavailable.
    let squeezed: Bool

    /// Divides the available width for the current layout. `room` is the total width to the right of the sidebar, or 0
    /// before measurement. `wanted` is the user's preferred detail column width. `open` indicates whether the column is
    /// open, and `filled` indicates whether the user chose to fill the window.
    static func split(room: CGFloat, wanted: CGFloat, open: Bool, filled: Bool) -> PanelColumn {
        let squeezed = room > 0 && room < Layout.pageMinWidth + Layout.panelMinWidth
        guard open, room > 0 else {
            return PanelColumn(page: room, panel: 0, covers: false, squeezed: squeezed)
        }
        if squeezed {
            return PanelColumn(page: room, panel: room, covers: true, squeezed: true)
        }
        let side = clamped(wanted, room: room)
        // Keep the underlying page at its side-by-side width when the detail column fills the window so the page stays
        // in place on restore.
        return PanelColumn(page: room - side, panel: filled ? room : side, covers: filled, squeezed: false)
    }

    /// Clamps the requested detail width `wanted` between `panelMinWidth` and `panelMaxWidth` while leaving the page at
    /// least `pageMinWidth`. The total width to the right of the sidebar is `room`. Returns `panelMinWidth` when the
    /// window is too narrow for both columns.
    static func clamped(_ wanted: CGFloat, room: CGFloat) -> CGFloat {
        let widest = max(Layout.panelMinWidth, min(Layout.panelMaxWidth, room - Layout.pageMinWidth))
        return min(max(wanted, Layout.panelMinWidth), widest)
    }

    /// The range and step for adjusting width with VoiceOver. Shortens the step to cover the available range in one
    /// move if the range is smaller than a normal step. Returns `nil` if there's no room to adjust. A step larger than
    /// the system slider's range crashes the app.
    static func adjustment(room: CGFloat) -> (widths: ClosedRange<CGFloat>, step: CGFloat)? {
        let widest = clamped(Layout.panelMaxWidth, room: room)
        let spare = widest - Layout.panelMinWidth
        guard spare > 0 else { return nil }
        return (Layout.panelMinWidth...widest, min(Layout.panelWidthStep, spare))
    }
}
