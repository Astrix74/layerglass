// Converts marks in the current text into end-of-line notes. FileTextNSView positions notes by original file line
// number and shows multiple notes on the same line.

import AppKit

/// A description of one mark in the text. The menu uses key names to distinguish settings on the same line.
struct LineLabel: Equatable {
    /// The official key name. Kind marks have only a description.
    let name: String?
    /// The key description or kind display name.
    let text: String
    /// The ID of an item the user can open on this page.
    let item: String?
    /// The configuration diagnostic's status. Existing end-of-line notes lack this field.
    var diagnostic: DiagnosticState? = nil

    /// The full note shown on hover or read by VoiceOver.
    var description: String { name.map { "\($0)\n\(text)" } ?? text }
}

/// All notes on one physical line. A single note opens directly. Multiple notes share a native menu. Wrapping and
/// copying still follow the original text.
struct LineNotes {
    /// Entries in the order their fields appear in the original text.
    let entries: [LineLabel]

    /// Prefer a confirmed problem, then any diagnostic. Otherwise show a single note or just the count for several
    /// notes to leave room for compact JSON and inline tables.
    var text: String {
        if let issue = entries.first(where: { $0.diagnostic == .problem }) ?? entries.first(where: { $0.diagnostic != nil }) {
            return issue.text
        }
        if entries.count == 1 { return entries[0].text }
        return String(localized: "\(entries.count) items")
    }

    /// Uses the same system warning color as the list when a line has a confirmed problem.
    var warns: Bool { entries.contains { $0.diagnostic == .problem } }
}

extension FileTextNSView {
    /// Builds a native menu for one line. Each entry shows a key name and description. Clicking it opens the
    /// corresponding item on the current page.
    func menu(for notes: LineNotes) -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        let groupSize = Layout.fileNotesPerMenu
        if notes.entries.count <= groupSize {
            appendNotes(notes.entries[...], to: menu)
        } else {
            for start in stride(from: 0, to: notes.entries.count, by: groupSize) {
                let end = min(start + groupSize, notes.entries.count)
                let group = notes.entries[start..<end]
                let item = menu.addItem(withTitle: "\(start + 1)–\(end)", action: nil, keyEquivalent: "")
                item.submenu = FileNotesMenu { [weak self] menu in self?.appendNotes(group, to: menu) }
            }
        }
        return menu
    }

    /// Adds notes for one menu page. Selecting a note uses its source ID to return to the corresponding item.
    private func appendNotes(_ labels: ArraySlice<LineLabel>, to menu: NSMenu) {
        for label in labels {
            let entry = menu.addItem(withTitle: label.name ?? label.text, action: #selector(openNote(_:)), keyEquivalent: "")
            entry.subtitle = label.name == nil ? nil : label.text
            entry.toolTip = label.text
            entry.target = self
            entry.representedObject = label.item
            entry.isEnabled = label.item != nil
        }
    }

    /// Passes the report item ID stored in the menu item back to the detail column.
    @objc private func openNote(_ sender: NSMenuItem) {
        if let item = sender.representedObject as? String { onItem(item) }
    }
}

extension Mark {
    /// Returns the end-of-line text for this mark. Keys use the documented description and kinds use the terminology of
    /// `tool`. A keyboard shortcut bound to a command has no documented description, so it gets no note. Undocumented
    /// keys in settings files show "Not in the docs".
    func lineLabel(role: FileRole?, tool: ToolId?) -> String? {
        switch kind {
        case .defines:
            defines.flatMap { tool?.name(for: $0) }
        case .key:
            note?.current ?? (role == .keybindings ? nil : String(localized: "Not in the docs"))
        case .secret, .import, .link, .folder, .missing, .error:
            nil
        }
    }
}

/// Creates submenu items only when the user expands that group of notes. This avoids creating thousands of native
/// controls on the first click in a long single-line file.
@MainActor private final class FileNotesMenu: NSMenu, NSMenuDelegate {
    /// Loads this submenu's group of notes just before it opens.
    private var loadNotes: ((NSMenu) -> Void)?
    /// Sets the callback that lets the system populate the menu with annotations on demand.
    init(load: @escaping (NSMenu) -> Void) {
        loadNotes = load
        super.init(title: "")
        delegate = self
        autoenablesItems = false
    }
    /// Uses the default system initializer when AppKit decodes the menu.
    required init(coder: NSCoder) { super.init(coder: coder) }
    /// Creates this group's entries on first opening and releases the callback.
    func menuNeedsUpdate(_ menu: NSMenu) {
        loadNotes?(menu)
        loadNotes = nil
    }
}
