// "Sessions" and "Results" share this segmented control for switching views within a page.
import SwiftUI

extension View {
    /// The system sizes the segmented control to its text and won't compress it. If the column is too narrow, switches
    /// to the small size and then to a pop-up menu if it still doesn't fit.
    func segmentedTabs() -> some View {
        let tabs = labelsHidden()
        return ViewThatFits(in: .horizontal) {
            tabs.pickerStyle(.segmented).fixedSize()
            tabs.pickerStyle(.segmented).controlSize(.small).fixedSize()
            tabs.pickerStyle(.menu).fixedSize()
        }
    }
}
