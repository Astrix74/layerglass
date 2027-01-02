// Shows which account the tool is signed in to. Sign-in records are independent of the model provider and come entirely
// from local files. Tool or session availability doesn't establish sign-in status.
import SwiftUI

/// The account row in Overview for This Mac. It shows the email address or sign-in method, the source below it, and the
/// plan on the right. Project overviews don't reuse the local account.
struct AccountRow: View {
    let tool: ToolId
    let setup: Setup

    var body: some View {
        HStack(spacing: Layout.rowSpacing) {
            Image(systemName: setup.login?.symbol ?? "person.crop.circle")
                .foregroundStyle(.supportingText)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                if let login = setup.login {
                    Text(verbatim: login.title)
                        .textSelection(.enabled)
                    Text(verbatim: login.detail(in: tool.name))
                        .font(.callout)
                        .foregroundStyle(.supportingText)
                        .fixedSize(horizontal: false, vertical: true)
                } else {
                    Text("Check your sign-in status in \(tool.name).")
                        .foregroundStyle(.supportingText)
                }
            }
            Spacer(minLength: Layout.rowSpacing)
            if let plan = setup.login?.plan {
                Text(verbatim: plan)
                    .font(.callout)
                    .padding(.horizontal, Layout.rowSpacing)
                    .padding(.vertical, Layout.tightSpacing)
                    .background(.quaternary, in: Capsule())
            }
        }
        // Combining accessibility elements drops selectable text, so supply the spoken text for the whole row.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: spoken))
        .accessibilityIdentifier("overview:account")
    }

    /// Lets VoiceOver read the account, source, and plan together.
    private var spoken: String {
        guard let login = setup.login else { return String(localized: "Check your sign-in status in \(tool.name).") }
        return [login.title, login.detail(in: tool.name), login.plan].compactMap(\.self).joined(separator: ", ")
    }
}

/// Formats a sign-in record as two lines of text.
private extension LoginEvidence {
    /// Shows the email address when available. Otherwise shows the sign-in method or explains why the account isn't
    /// visible.
    var title: String {
        switch self {
        case .saved(_, let email?, _): email
        case .saved(method: .apiKey, _, _): String(localized: "API key")
        case .saved: String(localized: "Account without an email")
        case .credentialsFile: String(localized: "Credentials file found")
        case .keyring: String(localized: "Account is in Keychain")
        case .automatic: String(localized: "Account may be in Keychain")
        case .temporary: String(localized: "Sign-in isn’t saved")
        case .missing: String(localized: "No account found in files")
        case .unreadable: String(localized: "Account file couldn’t be read")
        case .unknown: String(localized: "Account format not recognized")
        }
    }

    /// Names the file containing the record. If the account isn't visible, explains why or where to look.
    func detail(in tool: String) -> String {
        switch self {
        case .saved(_, _, let source): String(localized: "From \(source)")
        case .credentialsFile: String(localized: "It holds only keys, so the account isn’t shown. Check it in \(tool).")
        case .keyring: String(localized: "Layerglass doesn’t read Keychain. Check the account in \(tool).")
        case .automatic: String(localized: "\(tool) checks Keychain before files. Check the account in \(tool).")
        case .temporary: String(localized: "\(tool) keeps it only while running.")
        case .missing, .unreadable, .unknown: String(localized: "Check your sign-in status in \(tool).")
        }
    }

    /// The plan specified in the account record.
    var plan: String? {
        if case .saved(method: .accountRecord(let plan), _, _) = self { plan } else { nil }
    }

    /// Uses a key icon for API key sign-in and a person icon otherwise.
    var symbol: String {
        if case .saved(method: .apiKey, _, _) = self { "key" } else { "person.crop.circle" }
    }
}
