// A suggestion includes the files to change, the reason, and the user's quotes. Once it's applied, Results shows only
// the reason, quotes, and actual changes.
import SwiftUI

extension Cause {
    /// Describes the kind of problem the suggestion addresses.
    var label: String {
        switch self {
        case .noRule: String(localized: "There’s no rule for this")
        case .notLoaded: String(localized: "The rule exists but wasn’t loaded")
        case .conflict: String(localized: "The rules contradict each other")
        case .notFollowed: String(localized: "The rule was loaded but not followed")
        case .repeated: String(localized: "The same steps keep coming up")
        }
    }
}

extension ReviewProject {
    /// Appends the folder for projects with identical names, matching the window's project picker.
    func title(in projects: [ProjectRow]) -> String {
        guard let row = projects.first(where: { $0.id == id }) else { return name }
        return row.title(repeated: projects.contains { $0.id != id && $0.name == row.name })
    }
}

extension Suggestion {
    /// Labels each option with its actual target. A project-specific proposal may target the project of another
    /// session.
    func destination(_ reach: Reach, in projects: [ProjectRow]) -> String {
        switch reach {
        case .project: project?.title(in: projects) ?? String(localized: "Project")
        case .global: String(localized: "All projects")
        }
    }

    /// Merging suggestions can change the recommendation or remove a proposal. A choice that's no longer valid can't be
    /// submitted.
    func availableReach(_ choice: Reach?) -> Reach {
        if projectFiles.isEmpty { return .global }
        if globalFiles.isEmpty { return .project }
        return choice ?? recommended
    }

    /// The scope that the user accepted or rejected.
    var decidedReach: Reach { rejectedReach ?? reach }

    /// The two scopes have independent file lists and proposed edits.
    func files(for reach: Reach) -> [PlannedFile] {
        switch reach {
        case .project: projectFiles
        case .global: globalFiles
        }
    }
}

/// The reasons, quotes, and proposed files for a suggestion awaiting a decision or already rejected.
struct SuggestionDetails: View {
    let item: Suggestion
    let reach: Reach
    var body: some View {
        VStack(alignment: .leading, spacing: Layout.sectionSpacing) {
            SuggestionReason(item: item)
            SuggestionQuotes(item: item)
            PlannedFiles(item: item, reach: reach)
        }
    }
}

/// Verified facts, details that couldn't be verified, and when previous changes were made.
struct SuggestionReason: View {
    let item: Suggestion

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.rowSpacing) {
            Text(verbatim: item.why).fixedSize(horizontal: false, vertical: true)
            if let unverified = item.unverified, !unverified.isEmpty {
                Text("Couldn’t verify: \(unverified)").foregroundStyle(.supportingText)
            }
            if let time = item.changedBefore {
                Text("Last changed on \(Date(milliseconds: time).formatted(date: .abbreviated, time: .omitted)).")
                    .foregroundStyle(.supportingText)
            }
        }
        .textSelection(.enabled)
        .frame(maxWidth: Layout.readableWidth, alignment: .leading)
    }
}

/// Each file to change and the proposed edit, with the target scope to the right of the title.
struct PlannedFiles: View {
    let item: Suggestion
    let reach: Reach
    @Environment(ImproveModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: Layout.rowSpacing) {
            HStack(spacing: Layout.headerGap) {
                SectionLabel(text: "Files to change")
                Spacer(minLength: 0)
                Text(verbatim: item.destination(reach, in: model.inventory.projects))
                    .font(.callout).foregroundStyle(.supportingText).lineLimit(1)
            }
            FileProposals(files: item.files(for: reach))
        }
    }
}

/// Uses the same layout for paths and proposed edits in the current and previous drafts.
struct FileProposals: View {
    let files: [PlannedFile]

    var body: some View {
        InsetBox {
            ForEach(files.indices, id: \.self) { index in
                if index > 0 { Divider().padding(.horizontal, Layout.cardRowPadding) }
                PlannedFileRow(file: files[index])
            }
        }
    }
}

/// A file to change and its proposed edit.
private struct PlannedFileRow: View {
    let file: PlannedFile

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Layout.rowSpacing) {
            Image(systemName: "doc.text").foregroundStyle(.secondary).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: Layout.tightSpacing) {
                Text(verbatim: file.path).font(.callout.monospaced()).foregroundStyle(.supportingText)
                    .fixedSize(horizontal: false, vertical: true)
                Text(verbatim: file.change).fixedSize(horizontal: false, vertical: true)
            }
            .textSelection(.enabled)
        }
        .padding(.horizontal, Layout.cardRowPadding)
        .padding(.vertical, Layout.cardRowPadding)
    }
}

/// A heading for a section of the card.
struct SectionLabel: View {
    let text: LocalizedStringKey

    var body: some View {
        Text(text).font(.callout.weight(.medium)).foregroundStyle(.supportingText).accessibilityAddTraits(.isHeader)
    }
}

/// A bounded area inside the card that uses the page background to stand out from the card.
struct InsetBox<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .padding(.vertical, Layout.cardInset)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.page, in: RoundedRectangle(cornerRadius: Layout.cardCornerRadius))
    }
}
