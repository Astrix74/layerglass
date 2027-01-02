// Organizes scanned skills into a list for the kind. Names, sources, disabled states and overrides come from the
// current snapshot. Selecting a row opens details by item ID.

import Foundation

extension KindSections {
    /// Groups skills by source. Claude Code and Codex store skills in different locations, so each group shows the
    /// corresponding path beside its name.
    static func skills(_ kind: Kind, setup: Setup, index: ReportIndex) -> [ListSection] {
        let places: SourcePlaces
        if kind.id == .codexSkills {
            places = SourcePlaces(
                managed: "\(Places.codexSystem)/skills", user: Places.codexUserSkills, project: [".agents/skills", ".codex/skills"],
                apart: [
                    .codexOldSkills: "\(setup.home)/skills",
                    .codexBundledSkills: "\(setup.home)/skills/.system",
                    .codexPrompts: "\(setup.home)/prompts",
                ])
        } else {
            places = SourcePlaces(
                managed: "\(Places.claudeManaged)/.claude/skills", user: "\(setup.home)/skills",
                project: [".claude/skills", ".claude/commands"], synced: "\(setup.home)/skills/synced",
                apart: [.commands: "\(setup.home)/commands"])
        }
        return SourceGroups.sections(kind.items, places: places, prefix: "\(kind.id)", index: index) { item in
            skillRow(item, access: index.access(item.id))
        }
    }

    /// A row for one skill, command or custom prompt.
    static func skillRow(_ item: Item, access: SkillAccess) -> ItemRow {
        guard case .skill(let skill) = item.detail else { return ItemRow(id: item.id, name: item.name) }
        var tags: [RowTag] = []
        if skill.diagnostic != nil { tags.append(RowTag(text: String(localized: "Invalid declaration"), style: .warn)) }
        if skill.blockedByPolicy || access == .neither { tags.append(RowTag(text: String(localized: "No effect"), style: .warn)) }
        // The front matter specifies who can invoke the skill. The core recognizes the documented forms
        // (`Skill.manualOnly`, `Skill.claudeOnly`).
        if access == .manual {
            tags.append(RowTag(text: String(localized: "Manual only")))
        }
        if access == .automatic {
            tags.append(RowTag(text: String(localized: "Claude only")))
        }
        // Show the value from `skillOverrides` verbatim. A value of `on` means nothing changed.
        if let visibility = skill.visibility, visibility != "on" {
            tags.append(RowTag(text: visibility, style: .mono))
        }
        if skill.replacedBy != nil {
            tags.append(RowTag(text: String(localized: "Won't run"), style: .warn))
        }
        return ItemRow(
            id: item.id, name: item.name, hint: skill.description ?? "", tags: tags,
            off: access == .unavailable)
    }
}
