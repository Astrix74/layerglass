//! Identifies the setup displayed for each tool. The window shows one setup per tool at a time, and
//! rule results cover only that setup.

use crate::model::{Setup, ShownSetup, Tool};

/// Returns the displayed setup for `tool`. Uses the setup named in `shown` if the tool is listed
/// and that setup still exists. Otherwise uses the tool's first setup. Returns `None` if the tool
/// has no setups.
pub fn shown_setup<'r>(tool: &'r Tool, shown: &[ShownSetup]) -> Option<&'r Setup> {
    let wanted = shown
        .iter()
        .find(|s| s.tool == tool.id)
        .map(|s| s.setup.as_str());
    tool.setups
        .iter()
        .find(|setup| Some(setup.id.as_str()) == wanted)
        .or_else(|| tool.setups.first())
}

/// Requires the project to belong to the current tool and configuration. Neither a record with the
/// same name in another tool nor a separate global record can authorize a project query.
pub(crate) fn project_at<'a>(
    tool: &Tool,
    setup: &'a Setup,
    id: &str,
) -> Option<&'a crate::model::Project> {
    if !tool.has_project_context() {
        return None;
    }
    setup.projects.iter().find(|p| p.id == id && !p.gone)
}
