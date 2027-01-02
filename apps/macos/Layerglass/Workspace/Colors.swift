// Shared styles for pages, cards, overlays, accented text, and supporting text. SwiftUI supplies the system appearance
// and Increase Contrast setting.

import SwiftUI

extension Color {
    /// The background beneath the cards on tool pages, project pages, and Overview. It is light gray in light mode and
    /// dark gray in dark mode.
    static let page = Color("PageBackground")
    /// Cards are white in light mode and slightly lighter than the page background in dark mode.
    static let card = Color("CardBackground")
    /// The translucent dark overlay that covers the window while the search field is open. It is more opaque in dark
    /// mode than in light mode.
    static let scrim = Color("Scrim")
    /// The accent color for text, icons, and subtle backgrounds. The system accent color sits behind white text on
    /// selected rows, so it is fairly dark in dark mode. Text directly on the page uses this brighter color.
    static let accentText = Color("AccentText")
}

/// Supporting text such as descriptions, sources, and counts is lighter than body text. It maintains a contrast ratio
/// of at least 4.5:1 on both pages and cards. The system's `.secondary` provides only about 4:1 on light backgrounds,
/// so reserve it for decorative icons such as arrows. With Increase Contrast enabled, use the fully opaque body text
/// color.
struct SupportingText: ShapeStyle {
    func resolve(in environment: EnvironmentValues) -> Color {
        .primary.opacity(environment.colorSchemeContrast == .increased ? 1 : Layout.supportingTextOpacity)
    }
}

extension ShapeStyle where Self == SupportingText {
    /// Text within a group that must stay readable and distinct from the system's disabled state.
    static var supportingText: Self { SupportingText() }
}
