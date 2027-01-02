// Checks how the page and detail column share the available width. They sit side by side when space permits. The detail
// column covers the page in a narrow window or when set to fill the window.

import CoreGraphics
import Testing

@testable import Layerglass

struct PanelColumnTests {
    @Test func aClosedPanelLeavesThePageAllTheRoom() {
        let column = PanelColumn.split(room: 1200, wanted: 480, open: false, filled: false)
        #expect(column == PanelColumn(page: 1200, panel: 0, covers: false, squeezed: false))
    }

    @Test func anOpenPanelSitsBesideThePageAtTheWidthTheUserWants() {
        let column = PanelColumn.split(room: 1200, wanted: 480, open: true, filled: false)
        #expect(column == PanelColumn(page: 720, panel: 480, covers: false, squeezed: false))
    }

    @Test func thePanelIsNeverNarrowerOrWiderThanItsLimits() {
        #expect(PanelColumn.split(room: 2000, wanted: 100, open: true, filled: false).panel == Layout.panelMinWidth)
        #expect(PanelColumn.split(room: 2000, wanted: 5000, open: true, filled: false).panel == Layout.panelMaxWidth)
    }

    @Test func aNarrowerWindowTakesWidthFromThePanelBeforeThePageGoesUnderItsMinimum() {
        // The requested detail width is 480. The layout must reserve the main page's minimum width first.
        let column = PanelColumn.split(room: 800, wanted: 480, open: true, filled: false)
        #expect(column.page == Layout.pageMinWidth)
        #expect(column.panel == 800 - Layout.pageMinWidth)
        #expect(!column.covers)
    }

    @Test func aFilledPanelCoversThePageWhichKeepsItsWidthUnderneath() {
        let beside = PanelColumn.split(room: 1200, wanted: 480, open: true, filled: false)
        let filled = PanelColumn.split(room: 1200, wanted: 480, open: true, filled: true)
        #expect(filled.panel == 1200)
        #expect(filled.covers)
        #expect(!filled.squeezed)
        // Switching between full width and the restored width preserves the main page's layout.
        #expect(filled.page == beside.page)
    }

    @Test func aWindowTooNarrowForBothPutsThePanelOverThePage() {
        let least = Layout.pageMinWidth + Layout.panelMinWidth
        // The columns still sit side by side when there's just enough room.
        #expect(!PanelColumn.split(room: least, wanted: 480, open: true, filled: false).covers)
        let column = PanelColumn.split(room: least - 1, wanted: 480, open: true, filled: false)
        #expect(column == PanelColumn(page: least - 1, panel: least - 1, covers: true, squeezed: true))
        // Closing the detail column in the same narrow window gives the page all available width. The layout still
        // reports insufficient space.
        let closed = PanelColumn.split(room: least - 1, wanted: 480, open: false, filled: false)
        #expect(closed == PanelColumn(page: least - 1, panel: 0, covers: false, squeezed: true))
    }

    @Test func beforeTheRoomIsMeasuredNothingIsSqueezedOrCovered() {
        let column = PanelColumn.split(room: 0, wanted: 480, open: true, filled: true)
        #expect(column == PanelColumn(page: 0, panel: 0, covers: false, squeezed: false))
    }

    @Test func aDraggedWidthStaysInsideWhatTheWindowAllows() {
        #expect(PanelColumn.clamped(600, room: 1200) == 600)
        #expect(PanelColumn.clamped(900, room: 1200) == 1200 - Layout.pageMinWidth)
        #expect(PanelColumn.clamped(10, room: 1200) == Layout.panelMinWidth)
        // The detail column should retain a usable width even when there's too little room for both columns side by
        // side.
        #expect(PanelColumn.clamped(600, room: 500) == Layout.panelMinWidth)
    }

    @Test func theAdjustableRangeAlwaysFitsAtLeastOneStep() throws {
        let least = Layout.pageMinWidth + Layout.panelMinWidth
        #expect(PanelColumn.adjustment(room: least - 1) == nil)
        #expect(PanelColumn.adjustment(room: least) == nil)
        for room in stride(from: least + 0.5, through: least + 2 * Layout.panelWidthStep, by: 0.5) {
            let (widths, step) = try #require(PanelColumn.adjustment(room: room))
            #expect(widths.upperBound == room - Layout.pageMinWidth)
            #expect(step > 0 && step <= widths.upperBound - widths.lowerBound)
        }
        let wide = try #require(PanelColumn.adjustment(room: 2000))
        #expect(wide.widths == Layout.panelMinWidth...Layout.panelMaxWidth)
        #expect(wide.step == Layout.panelWidthStep)
    }
}
