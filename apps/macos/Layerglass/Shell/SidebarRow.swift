// Each sidebar row's title announces the count and status. The visible number doesn't receive focus separately.
import SwiftUI

/// Places warnings beside the title and progress or check status on the right. The containing module handles selection
/// and gestures.
struct SidebarRow<Badge: View, Status: View>: View {
    let symbol: String
    let title: Text
    let identifier: String
    let count: Int?
    var spokenTitle: Text?
    var spokenValue: Text?
    @ViewBuilder let badge: Badge
    @ViewBuilder let status: Status

    var body: some View {
        HStack(spacing: Layout.sidebarGap) {
            Image(systemName: symbol)
                .frame(width: Layout.sidebarBadgeSize)
                .accessibilityHidden(true)
            title.lineLimit(Layout.sidebarKindLines)
                .fontWeight(.medium)
                .accessibilityLabel(spokenTitle ?? title)
                .accessibilityValue(spokenValue ?? Text(verbatim: count?.formatted() ?? ""))
                .accessibilityIdentifier(identifier)
            badge
            Spacer(minLength: Layout.tightSpacing)
            status.accessibilityHidden(true)
            if let count {
                Text(count, format: .number).font(.callout.monospacedDigit()).fixedSize().accessibilityHidden(true)
            }
        }
    }
}
