// Tool badges appear on Overview cards, in tool page headers, search results, Sharing, Improve and Settings. When
// available, use the desktop app's local icon as the system displays it, without bundling it with Layerglass or running
// the app. Otherwise, show the tool's initials in a rounded square using system colors (see "Interface appearance" in
// docs/code-style.md). Window tests in an isolated guest never access the host's applications folder.

import AppKit
import SwiftUI

/// Describes how to draw a tool's badge. Each new tool gets a row in `all`.
struct ToolLook {
    /// The square's color when no app icon is available.
    let tint: Color
    /// The initials in the square when no app icon is available.
    let initials: String
    /// App bundle IDs in the order to search for icons.
    let apps: [String]

    /// One row per tool, keyed by its stable name.
    private static let all: [String: ToolLook] = [
        "claudeCode": .init(tint: .orange, initials: "CC", apps: ["com.anthropic.claudefordesktop"]),
        // ChatGPT with Codex keeps `com.openai.codex`. Fall back to the old ChatGPT app if it's missing.
        "codex": .init(tint: .teal, initials: "CX", apps: ["com.openai.codex", "com.openai.chat"]),
        "kimiCode": .init(tint: .indigo, initials: "KC", apps: ["com.kimi.code.desktop"]),
        "openCode": .init(tint: .brown, initials: "OC", apps: ["ai.opencode.desktop"]),
        "zCode": .init(tint: .blue, initials: "ZC", apps: ["dev.zcode.app"]),
        "openClaw": .init(tint: .red, initials: "OW", apps: ["ai.openclaw.mac"]),
        "antigravityCli": .init(tint: .purple, initials: "AG", apps: ["com.google.antigravity"]),
    ]

    /// Returns the entry for `tool`. Unregistered tools use the system accent color and the uppercase letters in their
    /// names.
    static func of(_ tool: ToolId) -> ToolLook {
        all[tool.description]
            ?? .init(tint: .accentColor, initials: String(tool.name.filter(\.isUppercase).prefix(2)), apps: [])
    }
}

/// Looks up each tool's local app icon once. Badge rendering reads only the results published here.
@MainActor
@Observable
final class ToolIcons {
    /// Icons shared by windows and the settings form for the lifetime of the app.
    static let shared = ToolIcons()
    /// Keeps the badge in system colors if no icon is found.
    private(set) var images: [ToolId: NSImage] = [:]
    /// Reads local app information after the window appears so neither the scan nor the initial display waits for
    /// icons.
    func load() async {
        guard !UnitTestHost.active else { return }
        for tool in ToolId.supported {
            let identifiers = ToolLook.of(tool).apps
            let data = await Task.detached(priority: .utility) {
                Self.iconData(for: identifiers)
            }.value
            guard !Task.isCancelled else { return }
            if let data, let image = NSImage(data: data) { images[tool] = image }
        }
    }

    /// The system supports background queries. Threads exchange only immutable bytes so they never share a mutable
    /// NSImage. See https://developer.apple.com/documentation/appkit/nsworkspace/icon(forfile:).
    nonisolated private static func iconData(for identifiers: [String]) -> Data? {
        for id in identifiers {
            if let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: id), app.isFileURL {
                return NSWorkspace.shared.icon(forFile: app.path(percentEncoded: false)).tiffRepresentation
            }
        }
        return nil
    }
}

/// A tool badge. Tools that aren't installed appear in gray.
struct ToolBadge: View {
    /// The tool the badge represents.
    let tool: ToolId
    var size: CGFloat = Layout.headerIconSize
    /// Whether Layerglass found the tool on this Mac.
    var installed = true
    /// The VoiceOver label. Usually `nil` because the tool name already appears next to the badge and needn't be
    /// repeated. Only badges with a meaning of their own get a label, such as a badge at the end of a row indicating
    /// that Codex also reads the file.
    var label: String? = nil

    /// Shows the tool's local icon when available and the fallback badge otherwise.
    var body: some View {
        Group {
            if let icon = ToolIcons.shared.images[tool] {
                Image(nsImage: icon)
                    .resizable()
                    .interpolation(.high)
                    // System app icons have transparent margins. Draw them a little larger so the rounded square
                    // matches the size of other badges.
                    .frame(width: size * Layout.appIconScale, height: size * Layout.appIconScale)
                    .frame(width: size, height: size)
                    .saturation(installed ? 1 : 0)
                    .opacity(installed ? 1 : Layout.offOpacity)
            } else {
                Text(verbatim: ToolLook.of(tool).initials)
                    .font(.system(size: size * Layout.badgeTextRatio, weight: .bold, design: .rounded))
                    .foregroundStyle(.white)
                    .frame(width: size, height: size)
                    .background(
                        installed ? ToolLook.of(tool).tint : Color.gray,
                        in: RoundedRectangle(cornerRadius: size * Layout.badgeCornerRatio))
            }
        }
        .accessibilityHidden(label == nil)
        .accessibilityLabel(Text(verbatim: label ?? ""))
    }
}
