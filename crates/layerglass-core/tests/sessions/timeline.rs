use crate::fixtures::Fixture;
use layerglass_core::model::{SessionStep, SessionSummary, StepFilter};
use layerglass_core::{Session, SessionCloner, SessionList, scan};
use serde_json::Value;
use std::sync::Arc;

pub fn list(
    f: &Fixture,
    name: &str,
    cloner: Arc<dyn SessionCloner>,
) -> (SessionList, Vec<SessionSummary>) {
    let scan = scan(&f.roots);
    let tool = scan
        .report()
        .tools
        .iter()
        .find(|tool| layerglass_core::tool_name(tool.id) == name)
        .unwrap();
    scan.sessions(&tool.setups[0].id, None, cloner, &|| false)
        .unwrap()
}

pub fn open(list: &SessionList, id: &str) -> Session {
    let mut session = list.open(id).unwrap();
    session.read(&|| false).unwrap();
    session
}

pub fn steps(session: &Session) -> Vec<SessionStep> {
    session
        .turns()
        .iter()
        .flat_map(|turn| session.steps(turn.number, StepFilter::All, 0, 100))
        .collect()
}

pub fn lines(rows: &[Value]) -> String {
    rows.iter().map(|v| format!("{v}\n")).collect()
}
