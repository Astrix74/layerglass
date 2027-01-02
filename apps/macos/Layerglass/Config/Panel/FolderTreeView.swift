// Directories for skills, plugins, and memory. Each expansion reads one batch of members at that level. The view
// locates directories and files only by IDs from the snapshot.

import SwiftUI

/// The resource directory root. Automatically expands known configuration in small directories and reads other members
/// when the user opens them.
struct FolderTreeView: View {
    /// The resource root registered by the snapshot and configuration items found on the initial scan.
    let folder: Folder
    @Environment(ConfigurationModel.self) private var model

    /// Starts on-demand browsing with the current snapshot and registered directory root.
    var body: some View {
        if let snapshot = model.snapshot, let owner = model.panel.current {
            FolderDirectoryView(snapshot: snapshot, id: folder.id, path: [], tree: folder, owner: owner)
                .id(ObjectIdentifier(snapshot))
        }
    }
}

extension FileMeta {
    /// A short note in the source list. Indicates that registered native credentials are masked and other protected
    /// sources can't be opened. Gives separate explanations for format errors, read failures, and file size.
    var unopenedNote: String {
        switch state {
        case .privateText: String(localized: "Contents masked")
        case .sensitive: String(localized: "never opened")
        case .unreadable where error != nil: String(localized: "Contents hidden")
        case .uncheckedDirectory, .unreadable, .invalidPreference, .invalidPlist: String(localized: "can't be read")
        case .text, .tooLarge, .binary: Int64(bytes).formatted(.byteCount(style: .file))
        }
    }

    /// Whether to read the original text in sections. Plists and system preferences require conversion first, so
    /// there's no text to show if they exceed the read limit.
    var readsInSections: Bool {
        origin == .disk && (state == .privateText || state == .tooLarge)
    }

    /// Explains which read restriction applies to the content.
    var unopenedReason: String {
        switch state {
        case .privateText: String(localized: "Contents masked")
        case .tooLarge: String(localized: "The contents exceed the reading limit, so they can’t be shown")
        case .binary: String(localized: "Not a text file: only its name and size are shown")
        case .sensitive: String(localized: "A login key or credential file: never opened")
        case .unreadable where error != nil:
            String(localized: "The contents stay hidden until the format is fixed, because secrets in this file can't be told apart yet.")
        case .uncheckedDirectory, .unreadable, .invalidPreference, .invalidPlist, .text: String(localized: "Can't be read")
        }
    }
}
