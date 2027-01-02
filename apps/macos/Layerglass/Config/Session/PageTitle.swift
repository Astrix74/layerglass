// The project selector, search results, and window title share a project index built for the current scope.

import Foundation

extension ConfigurationModel {
    /// The title follows the working scope. Ordinary kind changes keep the window name stable to avoid repeated updates
    /// to the title and accessibility tree.
    var windowTitle: String {
        // Distinguish identically named projects with the same parent folder hint as the scope selector so users don't
        // have to remember internal IDs.
        if let projectID { return title(of: .project(projectID)) }
        return currentTool?.name ?? title(of: .overview)
    }

    /// Adds the parent folder for projects with the same name. Uses a generic title if the project has left the current
    /// snapshot.
    func title(of page: Page) -> String {
        switch page {
        case .overview:
            return String(localized: "Overview")
        case .tool(let id):
            return id.name
        case .project(let id):
            guard let row = projectRow(id) else { return String(localized: "Project") }
            return row.title(repeated: currentSidebar?.repeatedNames.contains(row.name) == true)
        }
    }
}

extension Page {
    static let overviewSymbol = "square.grid.2x2"
    static let projectSymbol = "folder"
}
