// Builds the directory tree for AllFilesView from the current setup's file list. Project sources come first. Chains of
// single subdirectories share one row and leaves keep their original file IDs.

import Foundation

/// A file in the list, with its metadata and role on this page.
struct ListedFile: Sendable {
    /// File metadata including the path, line count and error location.
    let meta: FileMeta
    /// The file's kinds and whether it takes effect.
    let setup: SetupFile
    /// The filename or system preference key shown in the tree.
    let name: String
}

/// A folder in the tree.
struct FolderNode: Sendable {
    /// The folder name. Levels containing just one folder share a name, such as `figma/2.3.0`.
    let name: String
    /// The subfolders sorted by name.
    let folders: [FolderNode]
    /// The files in this folder sorted by name.
    let files: [ListedFile]
    /// The total number of files in this folder and its descendants.
    let count: Int
}

/// A group consisting of a top-level folder and the tree beneath it.
struct TopFolder: Sendable {
    /// The displayed directory path or system preferences domain, such as `~/.claude` or `com.openai.codex`.
    let path: String
    /// The tree beneath the top-level folder.
    let tree: FolderNode
}

/// Groups files and builds a tree for each group.
enum FileTree {
    /// The shorthand for the home folder.
    private static let home = "~"
    /// The number of levels below `/` to use as the group name for files outside the home folder, as in
    /// `/Library/Application Support/ClaudeCode`.
    private static let systemDepth = 3

    /// Groups the files in `files` read for this page. Uses `metas` to look up metadata by file ID. Lists the project
    /// and setup folders in `first` ahead of the others in the order given.
    static func topFolders(_ files: [SetupFile], metas: [String: FileMeta], first: [String]) -> [TopFolder] {
        var tops: [String: Branch] = [:]
        for setup in files {
            guard let meta = metas[setup.file] else { continue }
            let top: String
            let names: [String]
            switch meta.origin {
            case .preference(let domain, let key, _):
                top = domain
                names = [key]
            case .disk, .plist:
                top = topFolder(of: meta.path, first: first)
                names = parts(of: meta.path, below: top)
            }
            tops[top, default: Branch(name: "")].add(names[...], meta: meta, setup: setup)
        }
        // Start with the folders in `first`, followed by the home folder itself, folders inside it and then all other
        // locations. Sort by path within each rank.
        let rank = { (path: String) -> Int in
            if let own = first.firstIndex(of: path) { return own }
            return first.count + (path == home ? 0 : path.hasPrefix("\(home)/") ? 1 : 2)
        }
        return tops.sorted { rank($0.key) != rank($1.key) ? rank($0.key) < rank($1.key) : $0.key < $1.key }
            .map { TopFolder(path: $0.key, tree: $0.value.node()) }
    }

    /// Finds the file's group, which can be a folder in `first`, a top-level folder under the home folder, the home
    /// folder itself or a path a few levels below `/`.
    static func topFolder(of path: String, first: [String]) -> String {
        if let own = first.first(where: { path.hasPrefix("\($0)/") }) { return own }
        let parts = path.components(separatedBy: "/")
        if parts.first == home {
            return parts.count > 2 ? parts.prefix(2).joined(separator: "/") : home
        }
        // The first entry in `parts` is the empty name before the first `/`. The last is the filename.
        let folders = parts.dropLast().prefix(systemDepth + 1)
        let joined = folders.joined(separator: "/")
        return joined.isEmpty ? "/" : joined
    }

    /// Returns the components of the file's path relative to its group.
    private static func parts(of path: String, below top: String) -> [String] {
        let rest = top == "/" ? path.dropFirst() : path.dropFirst(top.count + 1)
        return String(rest).components(separatedBy: "/")
    }

    /// Looks up child directories directly by name during construction. Updates only the branch on the path at each
    /// level. Sorts and merges chains of single subdirectories just once.
    private struct Branch {
        /// The directory name at this level. The top-level group supplies the root name separately.
        let name: String
        /// Names support lookup and the array preserves discovery order, including ties in natural sort order.
        var offsets: [String: Int] = [:]
        /// Stores child directories in a flat array so sorting can reuse runs already in order.
        var children: [Branch] = []
        var files: [ListedFile] = []
        var count = 0

        /// The path slice shares the original array. Updates only the current branch in place without copying existing
        /// sibling trees.
        mutating func add(_ parts: ArraySlice<String>, meta: FileMeta, setup: SetupFile) {
            guard let name = parts.first else { return }
            count += 1
            if parts.count == 1 {
                files.append(ListedFile(meta: meta, setup: setup, name: name))
            } else {
                let index = offsets[name] ?? children.count
                if index == children.count {
                    offsets[name] = index
                    children.append(Branch(name: name))
                }
                children[index].add(parts.dropFirst(), meta: meta, setup: setup)
            }
        }

        /// Shows the group root separately. Only directories below the root with one child directory and no files can
        /// merge into a single row.
        func node(named label: String? = nil) -> FolderNode {
            // Spell out the return type. Xcode 26 can't infer the element type for the subsequent sort from a multiline
            // closure.
            let folders = children.map { child -> FolderNode in
                var joined = child.name
                var branch = child
                while branch.files.isEmpty, branch.children.count == 1, let next = branch.children.first {
                    joined += "/" + next.name
                    branch = next
                }
                return branch.node(named: joined)
            }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
            let sorted = files.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
            return FolderNode(name: label ?? name, folders: folders, files: sorted, count: count)
        }
    }
}
