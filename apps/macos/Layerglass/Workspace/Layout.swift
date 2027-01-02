// Shared dimensions and counts for all modules. Each meaningful number has a name here. Colors live in `Colors.swift`
// and animations in `Motion.swift`.

import CoreGraphics

/// Numeric constants for the interface.
enum Layout {
    /// The minimum window width that fits the sidebar and main column side by side while keeping the scope and search
    /// buttons visible.
    static let windowMinWidth: CGFloat = 900
    /// The minimum window height, allowing 52 points for the toolbar and 520 for content.
    static let windowMinHeight: CGFloat = 572
    /// The toolbar button height. The standard system toolbar is 52 points high with 36-point buttons. Module controls
    /// align with those buttons.
    static let toolbarControlHeight: CGFloat = 36
    /// The total width above the page reserved for Back, Forward, Search, Settings, and the gaps between them,
    /// excluding module controls.
    static let toolbarReserve: CGFloat = 212
    /// The width the window controls and sidebar toggle take up above the page when the sidebar collapses.
    static let windowControlsWidth: CGFloat = 148
    /// The minimum readable page width. If an open detail column would leave less room in a narrow window,
    /// `PanelColumn` overlays it on the page.
    static let pageMinWidth: CGFloat = 420
    static let sidebarMinWidth: CGFloat = 220
    static let sidebarIdealWidth: CGFloat = 260
    /// Kind names are short, so a wider sidebar would only take space away from the page.
    static let sidebarMaxWidth: CGFloat = 340
    /// Long kind names can wrap to two lines to leave room for the icon and count.
    static let sidebarKindLines = 2
    /// The minimum height of a setup row in Overview. Rows without provider information on the right reserve the same
    /// height as those with it.
    static let overviewRowHeight: CGFloat = 26
    /// The opacity that keeps secondary text legible on both pages and cards.
    static let supportingTextOpacity: Double = 0.78
    static let pagePadding: CGFloat = 32
    /// The detail column is narrower than the page and uses less padding.
    static let panelPadding: CGFloat = 24
    /// The maximum content width of the main column. In wider windows, the header and cards stay centered at this width
    /// to keep lines short.
    static let pageWidth: CGFloat = 920
    static let rowSpacing: CGFloat = 8
    /// The gap between closely related elements, such as an icon and its name, a name and the small text beside it, or
    /// adjacent rows in a group.
    static let tightSpacing: CGFloat = 4
    static let sectionSpacing: CGFloat = 22
    /// The width of the name column in lists. Descriptions start at the same position in every row.
    static let nameColumnWidth: CGFloat = 200
    /// The width reserved for the reading order number before an instructions file. The name column shrinks by the same
    /// amount to keep descriptions aligned.
    static let orderColumnWidth: CGFloat = 12
    /// The column width for settings keys and keyboard shortcut names. Key names tend to be longer than skill names.
    static let keyColumnWidth: CGFloat = 260
    /// The page width below which lists use a narrower name column.
    static let narrowPageWidth: CGFloat = 640
    /// The fraction of the original name column width to retain on narrow pages.
    static let narrowColumnRatio: CGFloat = 0.65
    /// The additional indent of an imported file relative to the file that imports it, applied once per level.
    static let importIndent: CGFloat = 16
    /// The minimum width of a number at the top of the session information. Wide windows fit six in a row.
    static let figureMinWidth: CGFloat = 116
    static let headerIconSize: CGFloat = 34
    static let tagPadding: CGFloat = 6
    /// The text size as a fraction of the tool badge's side length.
    static let badgeTextRatio: CGFloat = 0.38
    /// The corner radius as a fraction of the tool badge's side length.
    static let badgeCornerRatio: CGFloat = 0.25
    /// On Apple's icon grid, the rounded square in a system app icon spans only 824/1024 of the image, with transparent
    /// margins. Enlarging an app icon by the reciprocal of that fraction makes its square the same size as a badge with
    /// initials.
    static let appIconScale: CGFloat = 1024.0 / 824.0
    static let sidebarGap: CGFloat = 8
    static let offOpacity: Double = 0.5
    static let pageIconSize: CGFloat = 52
    static let tagTint: Double = 0.15
    /// The side length of a sidebar icon or a tool badge of the same size.
    static let sidebarBadgeSize: CGFloat = 20
    /// How far the center of a small badge sits above the text baseline in a list row. An offset of roughly half the
    /// body text height centers the badge on the text.
    static let badgeBaseline: CGFloat = 4
    /// The size of the small badges that identify other tools associated with a file or item.
    static let miniBadgeSize: CGFloat = 14
    /// The inset on all four sides of a card's rows. A selected or hovered row has a rounded background that stays this
    /// far from the card edges.
    static let cardInset: CGFloat = 4
    static let rowCornerRadius: CGFloat = 10
    /// The card's corner radius. Row backgrounds sit `cardInset` inside the card, so the radii must differ by the same
    /// amount to keep the corners concentric.
    static let cardCornerRadius: CGFloat = rowCornerRadius + cardInset
    /// The horizontal padding inside a card. Row dividers start at the same inset.
    static let cardPadding: CGFloat = 16
    /// The padding above and below each card row. A single line of text with padding is about 38 points high.
    static let cardRowPadding: CGFloat = 11
    static let cardTitleGap: CGFloat = 8
    /// The extra space revealed above and below a focused row, enough to see neighboring rows past a date heading.
    static let focusMargin: CGFloat = 80
    /// The maximum width for paragraphs such as descriptions at the top of a kind or page. Wider lines are tiring to
    /// read.
    static let readableWidth: CGFloat = 760
    /// Extra line spacing for paragraphs in Improve keeps multiline Chinese descriptions and replies from looking
    /// cramped.
    static let proseLineSpacing: CGFloat = 3
    /// The approximate width of a digit. The largest line number in the displayed section determines the gutter width.
    static let digitWidth: CGFloat = 8
    static let highlightTint: Double = 0.22
    /// The maximum width of an end-of-line description in the full file view. Longer descriptions are truncated and
    /// appear in full in a tooltip on hover.
    static let lineLabelWidth: CGFloat = 180
    static let factColumnGap: CGFloat = 12
    /// The gap between rows in a detail facts card. Whitespace separates the rows without divider lines.
    static let factRowGap: CGFloat = 10
    static let hoverTint: Double = 0.05
    static let panelIconSize: CGFloat = 16
    static let panelIdealWidth: CGFloat = 480
    /// Leaves room for the proposed files beside the discussion.
    static let discussionWidth: CGFloat = 380
    /// The margin to the left of even the longest message from the user, which makes the speaker clear.
    static let bubbleMargin: CGFloat = 72
    static let panelMinWidth: CGFloat = 340
    /// The distance the detail column slides in from the right when it opens.
    static let panelArrival: CGFloat = 24
    /// The scope picker shows all projects up to this count. Longer lists scroll within an area of height
    /// `scopeListHeight`.
    static let scopeRowsShown = 6
    static let scopeListHeight: CGFloat = 300
    /// The maximum width when dragging the divider. Use "Fill the window" for more space.
    static let panelMaxWidth: CGFloat = 900
    /// The total width of the draggable area on both sides of the detail divider. The line sits in the center of the
    /// hit area.
    static let panelEdgeWidth: CGFloat = 16
    /// The amount VoiceOver adjusts the detail column width in one step.
    static let panelWidthStep: CGFloat = 40
    /// Above this file count, subfolders start collapsed so the detail column initially shows only the top level. This
    /// keeps a long file list from pushing the path and fields down.
    static let openFolderUpTo = 12
    static let selectedTint: Double = 0.14
    /// In "Source files", folders with at most this many files start expanded. Larger folders start collapsed.
    static let openFilesUpTo = 8
    /// If the description below the detail title exceeds this length, only its first few lines appear initially. Each
    /// unit is half a Chinese character. Chinese characters count as two units and letters as one.
    static let longNote = 260
    /// The number of lines shown initially for a long description. Clicking "More" expands it.
    static let noteLines = 4
    /// The gap between a name and the gray text below it, such as the name and path in a page header.
    static let titleGap: CGFloat = 2
    static let headerGap: CGFloat = 12
    /// The space for padding on both sides of the tool menu text and the system's up and down arrows.
    static let toolMenuChrome: CGFloat = 40
    /// The padding above and below each line in the full file view keeps adjacent lines apart.
    static let fileLinePadding: CGFloat = 1
    /// At or above this UTF-16 length, lay out the first screenful immediately and fill in the remaining height in
    /// batches between passes of the main event loop.
    static let fileLayoutThreshold = 48 * 1024
    /// When a compact configuration line has more descriptions than this, the menu groups them in source order.
    static let fileNotesPerMenu = 48
    /// The maximum number of UTF-16 code units requested from TextKit in each subsequent layout batch.
    static let fileLayoutBatch = 4096
    /// The delay until the next frame before laying out another batch, giving scrolling and window resizing priority.
    static let fileLayoutDelay = 0.016
    /// The height of a typical window, used to prepare content before the host window's size is known.
    static let initialFileViewport: CGFloat = 800

    /// Folder icons are wider than file icons. Equal-width cells keep the names aligned.
    static let treeIconWidth: CGFloat = 18
    static let disclosureWidth: CGFloat = 12
    /// The indent per level of the value tree shows how children relate to their parents.
    static let valueIndent: CGFloat = 16
    /// The minimum text width for deeply nested values. The tree scrolls horizontally when the indentation no longer
    /// fits.
    static let valueMinWidth: CGFloat = 180
    /// The extra indent for files relative to folders at the same level in "Source files". It aligns file names with
    /// folder names.
    static let fileIndent: CGFloat = 16
    static let searchWidth: CGFloat = 680
    static let searchTop: CGFloat = 88
    static let searchFieldHeight: CGFloat = 56
    static let searchCornerRadius: CGFloat = 26
    static let searchFocusWidth: CGFloat = 2
    /// The height beyond which search results scroll.
    static let searchListHeight: CGFloat = 430
    static let searchRowHeight: CGFloat = 42
    static let searchIconWidth: CGFloat = 22
    /// The horizontal padding in a result row, also used between the icon, name, and gray text.
    static let searchRowPadding: CGFloat = 10
    static let searchListPadding: CGFloat = 8
    static let searchListTop: CGFloat = 4
    /// The inset that aligns the input field and the keyboard hints at the bottom with the text in the results.
    static let searchInset: CGFloat = searchListPadding + searchRowPadding
    static let searchRowCornerRadius: CGFloat = 12
    /// The opacity of the accent color behind matching text in a title.
    static let searchMarkTint: Double = 0.24
    /// The opacity of the white highlight behind matches in the selected row, which already uses the accent color as
    /// its background.
    static let searchSelectedMarkTint: Double = 0.28
    /// The opacity of the white text after the name in the selected row.
    static let searchSelectedSubtitle: Double = 0.82
    static let flashTint: Double = 0.26
    static let toastHeight: CGFloat = 40
    static let toastPadding: CGFloat = 16
    static let toastBottom: CGFloat = 20
    static let toastDot: CGFloat = 7
    static let settingsWidth: CGFloat = 520
    /// The delay in milliseconds after typing stops before searching file contents. Name searches run immediately.
    static let textSearchWaitMilliseconds = 120
    /// The maximum number of recently opened pages listed when the search field is empty.
    static let searchRecentPages = 6
}
