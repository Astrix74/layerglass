// Headers for kind pages, Source files, and Improve show an icon and title with page actions on the right.
import SwiftUI

/// Shows the same icon as the page's sidebar entry on a rounded background in the accent color.
struct PageHeading<Actions: View>: View {
    let title: String
    let symbol: String
    @ViewBuilder let actions: Actions

    /// Compresses the actions on the right first when space is tight so the title stays intact.
    var body: some View {
        HStack(alignment: .center, spacing: Layout.rowSpacing) {
            Image(systemName: symbol)
                .font(.title3)
                .foregroundStyle(.white)
                .frame(width: Layout.headerIconSize, height: Layout.headerIconSize)
                .background(.tint, in: RoundedRectangle(cornerRadius: Layout.headerIconSize * Layout.badgeCornerRatio))
                .accessibilityHidden(true)
            Text(verbatim: title)
                .font(.title.weight(.semibold))
                .accessibilityAddTraits(.isHeader)
                .fixedSize(horizontal: false, vertical: true)
                .layoutPriority(1)
            Spacer()
            actions
        }
    }
}
