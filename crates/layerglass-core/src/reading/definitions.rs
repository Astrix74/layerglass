//! Tracks what a file defines, where each definition appears, and which definitions have problems.
//! Both full-file line markers and diagnostics get their locations here.

use super::{Builder, JsonFile};
use crate::format::json::{Node, Step};
use crate::model::{
    Bilingual, DefinitionContext, DefinitionDiagnostic, DiagnosticReason, FileDefinitionDiagnostic,
    KindId, ids,
};

/// A settings key listed in the official documentation.
#[derive(Clone, Copy)]
pub(crate) struct DocumentedKey {
    /// The documented spelling, such as `mcp_servers.<id>.command`.
    pub written: &'static str,
    pub sentence: &'static Bilingual,
}

/// A definition listed under a kind and marked on its line in the full file view. The marker uses
/// the steps to reach the definition. If the file changes after the scan, the marker can disappear
/// but won't move to the wrong place.
pub(crate) struct Defined {
    /// The steps from the file's root to the definition. The marker starts at the key name, list
    /// entry, or root value.
    pub path: Vec<Step>,
    /// The ID of the item opened by clicking the marker. Parent settings keys with only a
    /// description and no row of their own use `None`.
    pub item: Option<String>,
    pub kind: KindId,
    /// The documented spelling of this settings key, or `None` if the documentation omits it.
    pub doc: Option<DocumentedKey>,
}

impl Defined {
    /// Creates a definition for an item listed under a kind. The marker shows the kind's name.
    pub(crate) fn entry(path: Vec<Step>, item: String, kind: KindId) -> Self {
        Self {
            path,
            item: Some(item),
            kind,
            doc: None,
        }
    }

    /// Returns the key name's range or the full range of a list entry or root value. The file view
    /// clips the mark to the first line.
    pub(crate) fn span(&self, root: &Node) -> Option<std::ops::Range<usize>> {
        match self.path.last() {
            Some(Step::Name(_)) => Some(root.member_at(&self.path)?.name_at.clone()),
            _ => {
                let node = root.at(&self.path)?;
                Some(node.start..node.end)
            }
        }
    }
}

/// The location of a problematic definition in a file.
pub(crate) struct DefinitionPlace<'a> {
    /// The steps from the root of the file to the definition. Each location is recorded only once.
    pub path: &'a [Step],
    /// The node containing the line to mark.
    pub node: &'a Node,
    /// The containing item's ID, or `None` if no item was created.
    pub item: Option<String>,
}

impl Builder<'_> {
    /// Records a definition listed under a kind in this file. Several setups may read the same
    /// file, such as a plugin file. Marks each location only once, giving priority to markers that
    /// open an item.
    pub(crate) fn define(&mut self, file: &str, defined: Defined) {
        let list = self.defined.entry(file.to_owned()).or_default();
        match list.iter_mut().find(|d| d.path == defined.path) {
            Some(known) if known.item.is_none() => *known = defined,
            Some(_) => {}
            None => list.push(defined),
        }
    }

    /// Preserves the structural location confirmed by the parser when a definition can't produce an
    /// item. Callers supply only fixed fields and reason codes.
    pub(crate) fn definition_issue(
        &mut self,
        read: &JsonFile<'_>,
        path: &[Step],
        node: &Node,
        kind: KindId,
        reason: DiagnosticReason,
    ) {
        let place = DefinitionPlace {
            path,
            node,
            item: None,
        };
        self.definition_issue_in(read, place, kind, reason, None);
    }

    /// Records an error that causes the tool to reject the entire configuration. This can be
    /// determined only after merging. `context` identifies the affected merge result.
    pub(crate) fn blocking_issue(
        &mut self,
        read: &JsonFile<'_>,
        place: DefinitionPlace<'_>,
        kind: KindId,
        reason: DiagnosticReason,
        context: DefinitionContext,
    ) {
        self.record_issue(read, place, kind, reason, Some(context), true);
    }

    /// Uses the scope supplied by the tool for definitions that can be evaluated only after
    /// merging. Combines scopes when the same location appears in multiple projects.
    pub(crate) fn definition_issue_in(
        &mut self,
        read: &JsonFile<'_>,
        place: DefinitionPlace<'_>,
        kind: KindId,
        reason: DiagnosticReason,
        context: Option<DefinitionContext>,
    ) {
        self.record_issue(read, place, kind, reason, context, false);
    }

    /// Records an issue on the file. `blocks` indicates whether the issue makes the entire
    /// configuration unusable. Blocking and nonblocking issues at the same location are recorded
    /// separately.
    fn record_issue(
        &mut self,
        read: &JsonFile<'_>,
        place: DefinitionPlace<'_>,
        kind: KindId,
        reason: DiagnosticReason,
        context: Option<DefinitionContext>,
        blocks: bool,
    ) {
        let DefinitionPlace { path, node, item } = place;
        let effect = if blocks { "configuration" } else { "" };
        let key = ids::id('d', &[&format!("{kind:?}"), &format!("{path:?}"), effect]);
        if let Some(file) = self.metas.iter_mut().find(|file| file.id == read.file) {
            if let Some(previous) = file
                .definition_issues
                .iter_mut()
                .find(|old| old.issue.key == key)
            {
                if let Some(context) = context
                    && !previous.contexts.contains(&context)
                {
                    previous.contexts.push(context);
                }
                return;
            }
            file.definition_issues.push(FileDefinitionDiagnostic {
                kind,
                issue: DefinitionDiagnostic {
                    blocks_configuration: blocks,
                    ..DefinitionDiagnostic::new(key, reason, Some(read.written(node)))
                },
                item,
                contexts: context.into_iter().collect(),
            });
        }
    }
}
