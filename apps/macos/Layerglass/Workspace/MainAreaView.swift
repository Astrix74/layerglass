// The area to the right of the sidebar contains the current page and, when open, the detail column to its right. The
// window consists of the sidebar, the toolbar, and this area. Opening, closing, filling, or restoring the detail column
// affects only this area. The sidebar, scope picker, and search stay in place.
//
// This area lays out its own detail column because the system inspector (`.inspector`) can only sit on the right.
// Filling the window with an inspector would require removing it, drawing a separate detail view in the middle, then
// reinstalling the inspector on restore. Rebuilding both the page and the detail view would lose scroll positions and
// expanded values and cause the system to lay out the sidebar and toolbar again. A custom column keeps the same detail
// view throughout. Filling the window just widens it over the untouched page. `PanelColumn` calculates the widths.

import SwiftUI

/// Lets each module provide a page and resizable detail view in one viewport. By default, closing the detail view
/// removes its entire view tree.
struct MainAreaView<Page: View, Detail: View>: View {
    /// The width available for this layout pass.
    let room: CGFloat
    /// The detail view receives hits and accessibility focus only while open.
    let open: Bool
    /// Whether the user chose to fill the window, independent of automatic overlay in narrow windows.
    let filled: Bool
    /// Skips the transition animation when the final layout needs to appear immediately.
    let immediate: Bool
    /// Keeps an empty viewport only for modules that can remove their own content and tasks. Other modules leave no
    /// hidden views or shortcuts when closed.
    var keepsEmptyViewport = false
    /// The width to use until the user adjusts the divider.
    var startingWidth = Layout.panelIdealWidth
    /// Tells the module whether the current width allows a return to the side-by-side layout.
    @Binding var squeezed: Bool
    /// The main content supplied by the module.
    @ViewBuilder let page: Page
    /// Lets the module show the selection or an empty container in the same viewport.
    @ViewBuilder let detail: (DetailLayout) -> Detail
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var adjustedWidth: CGFloat?
    @State private var motion = DetailMotion()
    /// The width of the detail content at the start of a drag. Keeps that layout during the drag and rewraps at the
    /// final width on release.
    @State private var draggingWidth: CGFloat?

    /// Only Configuration reuses the empty viewport after the detail view first opens. Closing the view also removes
    /// its header and shortcuts.
    @State private var hasPanel = false

    /// Divides the available window width between the page and the detail column according to the user's choices and
    /// the state of the detail view.
    var body: some View {
        let wanted = adjustedWidth ?? startingWidth
        let column = PanelColumn.split(
            room: room, wanted: wanted, open: open, filled: filled)
        // The page's scroll view always fills the area, with the detail column over its right side. This keeps the same
        // scroll view under the buttons at the right end of the toolbar. Replacing it causes the system to rebuild the
        // entire toolbar glass group and retain records of the old glass until the window closes.
        ZStack(alignment: .trailing) {
            page
                .environment(\.isNarrowPage, column.page < Layout.narrowPageWidth)
                // In the side-by-side layout, both the body and the scrollbar make room for the detail column in a
                // single layout pass on open or close. Keep that margin when the detail column fills the window so
                // restoring it requires no new layout of the body.
                // https://developer.apple.com/documentation/swiftui/contentmarginplacement/automatic
                .contentMargins(.trailing, max(0, room - column.page))
                .frame(width: room, alignment: .leading)
                .clipShape(ColumnClip())
                .contentShape(Rectangle())
                .accessibilityElement(children: .contain)
                // When the detail column covers the page, VoiceOver must skip the page and Tab must skip its buttons.
                // Wait to disable the controls while the column widens and part of the page is still visible, since
                // disabled controls turn gray.
                .accessibilityHidden(true, isEnabled: column.covers)
                .allowsHitTesting(!column.covers)
                .disabled(column.covers && !motion.widening)
                // Disable and re-enable controls immediately so they don't fade to gray and back with the detail
                // animation.
                .animation(nil, value: column.covers && !motion.widening)
            if open || (keepsEmptyViewport && hasPanel) {
                // Even when reusing the viewport, prevent hidden controls from responding to shortcuts and pointer
                // events.
                let width = open ? column.panel : PanelColumn.clamped(wanted, room: room)
                detail(
                    DetailLayout(
                        fullWidth: room, motion: motion,
                        draggingWidth: draggingWidth, reduceMotion: reduceMotion)
                )
                .frame(width: width)
                .contentShape(Rectangle())
                .accessibilityElement(children: .contain)
                .overlay(alignment: .leading) {
                    if open && !column.covers {
                        PanelEdge(wanted: $adjustedWidth, draggingWidth: $draggingWidth, shown: width, room: room)
                            .offset(x: -Layout.panelEdgeWidth / 2)
                    }
                }
                .panelArrival(open: open, immediate: immediate)
                .disabled(!open)
                .opacity(open ? 1 : 0)
                .allowsHitTesting(open)
                .accessibilityHidden(true, isEnabled: !open)
                .onAppear { if keepsEmptyViewport { hasPanel = true } }
                .onDisappear { motion.stop() }
                .transition(.identity)
            }
        }
        // Use the page background on both sides of the divider and in gaps during the fill animation.
        .background(Color.page)
        .onChange(of: column.squeezed, initial: true) { squeezed = column.squeezed }
        // Set the page and detail widths in one step to avoid laying them out on every frame. Only the rendered view
        // slides in on open (see `panelArrival`). The header button and shortcut toggle the width through the same
        // binding. The main viewport's `DetailMotion` manages the fill and restore animations.
        .animation(nil, value: open)
        // Navigation from search or Sharing lays out the destination page before locating the item. Use the final
        // layout for this jump and keep the open and close animations for ordinary browsing. See Apple's SwiftUI
        // documentation for the rules governing `Transaction`.
        .transaction { transaction in
            if immediate {
                transaction.animation = nil
                transaction.disablesAnimations = true
            }
        }
    }
}

extension EnvironmentValues {
    /// The page is narrower than `Layout.narrowPageWidth`, usually because the detail column is open. Lists narrow the
    /// name column to make room for descriptions.
    @Entry var isNarrowPage = false
}

/// Clips only the left and right edges. Leaving the top and bottom unclipped lets the page scroll behind the toolbar
/// glass.
private struct ColumnClip: SwiftUI.Shape {
    func path(in rect: CGRect) -> Path { Path(rect.insetBy(dx: 0, dy: -rect.height)) }
}

/// The system divider and drag area at the left edge of the detail column. The hit area spans both sides of the line so
/// a drag can start near the boundary.
private struct PanelEdge: View {
    /// The user's preferred detail column width, updated during a drag.
    @Binding var wanted: CGFloat?
    /// The content width held fixed during a drag. Clears when the drag ends or is canceled, or when the drag area is
    /// removed.
    @Binding var draggingWidth: CGFloat?
    /// The actual width of the detail column. In narrow windows it can be less than `wanted`. Dragging starts from this
    /// width.
    let shown: CGFloat
    /// The total width to the right of the sidebar. `PanelColumn.clamped` limits the detail column to the range this
    /// space allows.
    let room: CGFloat
    /// The starting point of the current drag and the column width at that point. A different starting point identifies
    /// a new drag even if the system interrupted the previous one without sending an end event.
    @State private var drag: (from: CGPoint, width: CGFloat)?
    /// The system resets this to false when the gesture ends or is canceled.
    @GestureState private var dragging = false
    /// Clicking the divider lets the left and right arrow keys adjust the column width.
    @FocusState private var focused: Bool

    /// Provides a hit area for dragging the divider and passes width changes to the parent view.
    var body: some View {
        Color.clear
            .frame(width: Layout.panelEdgeWidth)
            .overlay {
                HStack(spacing: 0) {
                    Spacer(minLength: 0)
                    Divider()
                        .overlay(focused ? Color.accentText : .clear)
                    Spacer(minLength: 0)
                }
                .accessibilityHidden(true)
                .allowsHitTesting(false)
            }
            .contentShape(Rectangle())
            .pointerStyle(.columnResize)
            .gesture(
                // Measure drag distance in window coordinates. The edge moves with the drag, so its own coordinates
                // would cause jitter.
                DragGesture(minimumDistance: 1, coordinateSpace: .global)
                    .updating($dragging) { _, active, _ in active = true }
                    .onChanged { value in
                        if drag?.from != value.startLocation {
                            drag = (value.startLocation, shown)
                            draggingWidth = shown
                        }
                        // Dragging left widens the column.
                        wanted = PanelColumn.clamped((drag?.width ?? shown) - value.translation.width, room: room)
                    }
                    .onEnded { _ in finishDrag() }
            )
            .onChange(of: dragging) { if !dragging { finishDrag() } }
            .onDisappear { finishDrag() }
            .focusable()
            .focused($focused)
            // The line color indicates keyboard focus. The left and right arrow keys still adjust the width.
            .focusEffectDisabled()
            .onTapGesture { focused = true }
            .onKeyPress(.leftArrow) {
                wanted = PanelColumn.clamped(shown + Layout.panelWidthStep, room: room)
                return .handled
            }
            .onKeyPress(.rightArrow) {
                wanted = PanelColumn.clamped(shown - Layout.panelWidthStep, room: room)
                return .handled
            }
            // A native slider gives the custom divider an accessibility role, name, current value, and increment and
            // decrement actions. Use the same layout rules to calculate its range and omit it when there's no room to
            // adjust.
            .accessibilityRepresentation {
                if let adjustment = PanelColumn.adjustment(room: room) {
                    Slider(
                        value: Binding(get: { shown }, set: { wanted = PanelColumn.clamped($0, room: room) }),
                        in: adjustment.widths, step: adjustment.step
                    ) {
                        Text("Panel width")
                    }
                    .accessibilityValue(Text(verbatim: String(Int(shown))))
                    .accessibilityIdentifier("panel:edge")
                }
            }
    }

    /// Releases the fixed width when the drag ends so the existing content reflows at the new width. Preserves the
    /// selection and values already on display.
    private func finishDrag() {
        drag = nil
        draggingWidth = nil
    }
}
