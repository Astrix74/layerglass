// A kind appears in the middle column as sections of rows. `KindSections` and the files for each kind determine the
// groups and row text in this model. `KindSectionList` draws them. Keeping grouping and text rules separate from
// rendering lets us test them independently. Text comes only from files, the catalog and calculated counts. See
// "Interface text" in docs/code-style.md.

/// One group of items in the list, such as the "Personal" group, the items from a plugin, the handlers for a hook event
/// or a settings file card.
struct ListSection: Identifiable, Sendable {
    /// The section ID, unique within the page.
    let id: String
    /// The group name, such as "Personal", "Plugin figma" or the timing of a hook event. Settings cards use the file
    /// path.
    var title: String
    /// Gray text beside the group name, such as a folder, plugin version or source of a settings file.
    var detail: String? = nil
    /// When the group name describes when an event occurs, keeps the original event name, such as `SessionStart`, for
    /// comparison with the configuration.
    var hookEvent: String? = nil
    /// Extra information for settings and configuration files, which each get their own card. Other groups use `nil`.
    var card: FileCard? = nil
    var rows: [ListRow]

    /// The count to the right of the group name includes only item rows. Subheadings don't count.
    var count: Int {
        rows.filter { if case .item = $0 { true } else { false } }.count
    }
}

/// Extra information for a settings or configuration file card.
struct FileCard: Sendable {
    /// The file ID the "Whole file" button uses to open the file.
    let file: String
    /// The count on the right, such as "14 keys". The value is `nil` if a file format error prevents counting the
    /// items.
    let count: String?
}

/// One row in the list.
enum ListRow: Identifiable, Sendable {
    case item(ItemRow)
    /// A nonclickable card subheading, such as the "Model and responses" group in the settings reference or a keyboard
    /// shortcut context.
    case heading(Heading)

    /// The row ID. Items use their item ID and subheadings use their own ID.
    var id: String {
        switch self {
        case .item(let row): row.id
        case .heading(let heading): heading.id
        }
    }
}

/// A subheading in a card.
struct Heading: Sendable {
    /// An ID unique within the page.
    let id: String
    /// The subheading text.
    let title: String
    /// The description after the subheading, such as an explanation of a keyboard shortcut context, or `nil` if absent.
    var note: String? = nil
    /// The number of rows under this subheading.
    let count: Int
}

/// An item row shows the name on the left, a short description in the middle and tags and a value on the right.
/// Equality checks let unchanged rows skip redrawing.
struct ItemRow: Sendable, Equatable {
    /// The item ID.
    let id: String
    /// The name of a file, key or skill.
    let name: String
    /// A short description after the name, taken from the file's description or first heading, or from the catalog. The
    /// value is `nil` if the name fills the row, as with a long command.
    var hint: String? = nil
    /// Whether the description comes verbatim from the file, such as an MCP server command, and uses a monospaced font.
    var hintMono = false
    var tags: [RowTag] = []
    /// Hook-specific match, type and source details shown together on one line below the item title.
    var hook: HookRowFacts? = nil
    /// The value at the far right, such as a setting's value or a keyboard shortcut's action.
    var value: String? = nil
    /// Uses a monospaced font for values copied verbatim from a file. Calculated counts such as "3 items" and interface
    /// text such as "Unbound" use the system font.
    var valueMono = false
    /// On project pages, lists overridden values for the same key from other locations before the current value, with a
    /// line through each.
    var lost: [String] = []
    /// Uses a monospaced font for names copied verbatim from a file, such as keys and commands.
    var mono = false
    /// Uses the wider name column for key names.
    var wide = false
    /// The row's indentation depth, used for items such as imported files.
    var depth = 0
    /// Dims the name and value when the item is off or has no effect.
    var off = false
    /// The item's position in read order, used for CLAUDE.md on project pages.
    var number: Int? = nil
}

/// Each hook's match, configured type and source under the event heading.
struct HookRowFacts: Sendable, Equatable {
    /// The match condition from the configured `matcher`. Hooks that don't support match conditions omit it.
    let match: String?
    /// The handler type, such as a command or HTTP request, from the configured `type`. For a folder hook, this is the
    /// handler file inside the folder or an empty string if it can't be found.
    let action: String
    /// The system icon for the handler type.
    let symbol: String
    /// The actual source, such as personal settings, a project, an administrator or a plugin.
    let source: String
    /// The component that must be used before registration, as declared in the front matter.
    let activation: String?
}

/// A tag on the right side of a row.
struct RowTag: Sendable, Hashable {
    /// The tag's appearance.
    enum Style: Sendable, Hashable {
        /// An ordinary description, such as "Manual only".
        case plain
        /// Verbatim text from a file, such as `**/*.rs` or a version number, shown in a monospaced font.
        case mono
        /// A warning that the item has no effect, doesn't run or won't run.
        case warn
        /// An item that's enabled or in use.
        case on
        /// The source of a project page row, such as personal, project, local or auto memory. Each source has its own
        /// color.
        case source(Source)
    }

    /// The tag text.
    let text: String
    var style: Style = .plain
}

/// A hint for an empty kind. Explains where to put items to make them appear or gives a kind-specific explanation when
/// there's no fixed folder.
enum EmptyHint: Sendable, Equatable {
    /// The location where users can put items to make them appear here.
    case place(String)
    /// An explanation specific to the kind, such as code intelligence being available only through plugins.
    case note(String)
}
