// Configuration and Improve share the styling where the main scroll view meets the toolbar.
import SwiftUI

extension View {
    /// Adds a blurred background and divider like Finder's when content scrolls under the toolbar. Removes both at the
    /// top and updates `scrolled` accordingly.
    ///
    /// When `NSHostingView` hosts the page, the default system style has no effect and text shows through beneath the
    /// buttons. The `.hard` style works but stays visible even at the top, so it applies only after scrolling.
    /// https://developer.apple.com/documentation/swiftui/view/scrolledgeeffectstyle(_:for:)
    func toolbarEdge(scrolled: Binding<Bool>) -> some View {
        scrollEdgeEffectStyle(scrolled.wrappedValue ? .hard : .automatic, for: .top)
            .onScrollGeometryChange(for: Bool.self) { geometry in
                geometry.contentOffset.y + geometry.contentInsets.top > 0
            } action: { _, now in
                scrolled.wrappedValue = now
            }
    }
}
