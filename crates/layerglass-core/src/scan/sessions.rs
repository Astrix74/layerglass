//! Lists sessions saved by a setup. Accepts setup and project IDs from the report. The
//! configuration directory comes from this scan, so the interface supplies no path.

use super::Scan;
use crate::model::{SessionSummary, SetupHow};
use crate::sessions::{Library, Place, SessionCloner, SessionError, SessionList};
use std::sync::Arc;

impl Scan {
    /// Lists sessions for `setup`, most recently active first. Omitting `project` includes all
    /// projects. An unmatched project ID yields no matches. An unknown setup or unsupported session
    /// format yields `UnknownSetup`. Stops early when `stopped` returns `true`.
    pub fn sessions(
        &self,
        setup: &str,
        project: Option<&str>,
        cloner: Arc<dyn SessionCloner>,
        stopped: &dyn Fn() -> bool,
    ) -> Result<(SessionList, Vec<SessionSummary>), SessionError> {
        let tool = self
            .report
            .tools
            .iter()
            .find(|tool| tool.setups.iter().any(|s| s.id == setup))
            .ok_or(SessionError::UnknownSetup)?;
        let format = crate::tools::sessions_of(tool.id).ok_or(SessionError::UnknownSetup)?;
        let home = self
            .index
            .setup_homes
            .get(setup)
            .ok_or(SessionError::UnknownSetup)?;
        let key = tool.id.descriptor().ok_or(SessionError::UnknownSetup)?.key;
        let settings = tool.setups.iter().find(|s| s.id == setup);
        SessionList::find(
            Library {
                format,
                tool: key,
                place: Place {
                    home: home.clone(),
                    default: settings.is_some_and(|s| matches!(s.how, SetupHow::Default)),
                    redirected: tool
                        .setups
                        .iter()
                        .any(|s| matches!(s.how, SetupHow::Shell { .. })),
                    terminal: self.runs_in_terminal(tool.id),
                },
                roots: &self.roots,
                cloner,
            },
            project,
            crate::agents::MARKER,
            stopped,
        )
    }
}
