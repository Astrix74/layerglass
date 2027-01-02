// FileTextCard passes registered files that require paging to this view. FileDetailView can also pass a reference to a
// resource the user selected in a component directory. Each background read sends only the current section to the
// native interface. Refreshing preserves the page number and revokes permission to show unmasked text.

import SwiftUI

/// Resets the reading position when switching files and keeps the page number when refreshing the current file.
struct FilePageView: View {
    /// The registered file ID.
    let file: String
    /// The snapshot that verifies the file revision.
    let snapshot: Snapshot
    /// Also shows the file path when opened from a resource browsed on demand.
    let showPath: Bool

    /// The member the user selected directly from the component directory.
    var resource: ResourceFile? = nil

    /// Keys the paged reader by file identity so switching files resets the reading state.
    var body: some View {
        SectionReader(file: file, snapshot: snapshot, showPath: showPath, resource: resource)
            .id(file)
    }
}

/// Keeps only the current section and allows direct navigation to the first and last pages.
private struct SectionReader: View {
    /// The window's file ID for reading a registered file from the current snapshot.
    let file: String
    /// The version and source ID table for this read, from the snapshot the parent view supplied.
    let snapshot: Snapshot
    /// Shows the location returned by the core above the text when opened directly from a directory member.
    let showPath: Bool
    /// A member reference created when a directory expands on demand. If the reference is present, `resourcePage`
    /// rechecks the parent directory and path.
    let resource: ResourceFile?
    /// Checks returned sections against the window's current snapshot and discards requests issued before the new
    /// snapshot became available.
    @Environment(ConfigurationModel.self) private var model
    /// The index of the section the user currently has selected.
    @State private var index: UInt64 = 0
    /// The disclosure counter when the user last revealed this file. A counter change revokes permission.
    @State private var revealedIn: Int?
    /// Allows unmasked text only while both the disclosure counter and snapshot still match.
    private var reveal: Bool { revealedIn == model.disclosure && model.snapshot === snapshot }
    @State private var page: FilePage?
    /// The last completed request. Text or errors appear only if its identity matches the current request.
    @State private var loaded: Request?
    /// The last read error. Appears only while that request matches the current page and clears on the next successful
    /// read.
    @State private var problem: String?

    /// Changes to the snapshot, page number, or permission to reveal text trigger a new read and suppress results from
    /// older tasks.
    private struct Request: Hashable {
        /// The snapshot identity when the read started.
        let snapshot: ObjectIdentifier
        /// The section index the user selected.
        let index: UInt64
        /// Whether this read can show unmasked file contents. Only requests for unmasked text carry the current
        /// authorization, so a scope change prevents reuse of a revealed page.
        let permission: Int?
    }

    /// Combines the current read conditions. A change cancels the old task and fetches the page again.
    private var request: Request { Request(snapshot: ObjectIdentifier(snapshot), index: index, permission: reveal ? revealedIn : nil) }

    /// Buttons to change pages and reveal or mask the text.
    @ViewBuilder
    private func controls(_ page: FilePage) -> some View {
        if page.count > 1 {
            FileSectionNavigation(index: Int(index), count: Int(page.count)) { index = UInt64($0) }
                .fixedSize()
        }
        if page.masked || reveal {
            Button {
                revealedIn = reveal ? nil : model.disclosure
                // Remove the revealed text from view state as soon as the user hides it.
                self.page = nil
            } label: {
                if reveal { Text("Mask file contents") } else { Text("Show this file’s original text") }
            }
            .fixedSize()
            .revealedByFocus()
        }
    }

    /// Requests a section by snapshot, page number, and permission to reveal text. Shows the result only while the
    /// request remains valid.
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.tightSpacing) {
            if loaded?.snapshot == request.snapshot, let page {
                if showPath { Text(verbatim: page.path).foregroundStyle(.supportingText) }
                // In a narrow column, move the reveal button to the next line so its label doesn't wrap.
                ViewThatFits(in: .horizontal) {
                    HStack { controls(page) }
                    VStack(alignment: .leading, spacing: Layout.tightSpacing) { controls(page) }
                }
            }
            if loaded == request, let problem {
                Text(verbatim: problem).foregroundStyle(.supportingText)
            } else if loaded == request, let page {
                Text(verbatim: page.text)
                    .font(.body.monospaced()).textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                LoadingView()
            }
        }
        .onChange(of: model.disclosure) {
            if revealedIn != nil {
                page = nil
                revealedIn = nil
            }
        }
        .onDisappear {
            page = nil
            revealedIn = nil
            loaded = nil
        }
        .onChange(of: ObjectIdentifier(snapshot)) {
            page = nil
            revealedIn = nil
        }
        .task(id: request) { [request] in
            do {
                let result = try await model.readPage(
                    file, resource: resource, index: request.index,
                    permission: request.permission, snapshot: snapshot)
                // The page, masking, or snapshot may change during a read. Even if an old task already has the bytes,
                // it mustn't overwrite the current window's content.
                guard !Task.isCancelled, model.snapshot === snapshot, request == self.request else { return }
                if result.index != request.index {
                    index = result.index
                    return
                }
                page = result
                problem = nil
            } catch {
                guard !Task.isCancelled, model.snapshot === snapshot, request == self.request else { return }
                page = nil
                problem = errorSentence(error)
            }
            loaded = request
        }
    }
}
