//! Derives evidence for display from effective declarations in the selected configuration or
//! project. App queries and both native clients use it.
use crate::model::{
    ConfigurationDiagnostic, Detail, DiagnosticReason, DiagnosticState, Kind, KindId,
    ProjectSettings, ScopeFacts, Skill, SkillAccess,
};

impl Skill {
    /// Determines whether the skill applies based on the kind's switch, policy, and replacement by
    /// a skill with the same name. Invalid declarations still need format diagnostics.
    pub fn selected(&self) -> bool {
        !self.blocked_by_policy
            && self.visibility.as_deref() != Some("off")
            && self.replaced_by.is_none()
    }

    /// Counts only declarations that load successfully for Sharing.
    pub fn loads(&self) -> bool {
        self.selected() && self.diagnostic.is_none()
    }

    /// Uses front matter and visibility to determine how the skill can be invoked. Restrictions on
    /// manual and model invocation can both apply.
    pub fn access(&self) -> SkillAccess {
        if !self.loads() {
            return SkillAccess::Unavailable;
        }
        let automatic =
            !self.manual_only && self.visibility.as_deref() != Some("user-invocable-only");
        SkillAccess::allowed(!self.claude_only, automatic)
    }
}

impl SkillAccess {
    /// Treats the two ways to invoke a skill independently. Lack of evidence for one doesn't imply
    /// it's forbidden.
    fn allowed(manual: bool, automatic: bool) -> Self {
        match (manual, automatic) {
            (true, true) => SkillAccess::Both,
            (true, false) => SkillAccess::Manual,
            (false, true) => SkillAccess::Automatic,
            (false, false) => SkillAccess::Neither,
        }
    }
}

/// Identifies a fully read MCP server or hook whose command names a file that can't be checked. The
/// total is still known. An unchecked instruction import doesn't qualify because it leaves a file
/// out of the list.
fn names_unchecked_file(issue: &ConfigurationDiagnostic) -> bool {
    issue.source.item.is_some()
        && matches!(issue.reason, DiagnosticReason::Reference { .. })
        && matches!(
            issue.kind,
            KindId::Mcp | KindId::CodexMcp | KindId::Hooks | KindId::CodexHooks
        )
}

impl ScopeFacts {
    /// Uses only the current merge and diagnostic results. A known source error can still leave
    /// totals for other kinds unknown.
    pub fn from_scope(
        kinds: &[Kind],
        issues: &[ConfigurationDiagnostic],
        settings: Option<&ProjectSettings>,
    ) -> Self {
        let mut facts = Self::default();
        for kind in kinds {
            if matches!(kind.id, KindId::ClaudeMd | KindId::CodexInstructions) {
                facts.order = super::read_order(kind);
            }
            if !kind.unread.is_empty()
                || (matches!(kind.id, KindId::Settings | KindId::CodexConfig)
                    && settings.is_some_and(|s| !s.unresolved.is_empty()))
                || issues.iter().any(|d| match d.state {
                    DiagnosticState::Unknown => {
                        d.kind == kind.id && !names_unchecked_file(d)
                            || d.affected.contains(&kind.id)
                    }
                    DiagnosticState::Problem => d.affected.contains(&kind.id),
                    DiagnosticState::Inactive => false,
                })
            {
                facts.incomplete.push(kind.id);
            }
            if matches!(kind.id, KindId::Skills | KindId::CodexSkills) {
                for item in &kind.items {
                    let access = match &item.detail {
                        Detail::Skill(skill) => skill.access(),
                        Detail::Declaration(row) => {
                            let Some(way) = &row.invocation else { continue };
                            let (Some(manual), Some(automatic)) = (way.manual, way.automatic)
                            else {
                                continue;
                            };
                            SkillAccess::allowed(manual, automatic)
                        }
                        _ => continue,
                    };
                    facts.skills.insert(item.id.clone(), access);
                }
            }
        }
        facts
    }
}
