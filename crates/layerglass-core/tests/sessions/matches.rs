use layerglass_core::Session;
use layerglass_core::model::StepFilter;

/// A group of matches with only IDs retained for steps.
#[derive(Debug, PartialEq, Eq)]
pub struct Hit {
    pub turn: u32,
    pub words: bool,
    pub steps: Vec<u32>,
}

pub fn search(session: &Session, query: &str) -> Vec<Hit> {
    let found = session.search(query, StepFilter::All, &|| false);
    found
        .into_iter()
        .map(|hit| Hit {
            turn: hit.turn,
            words: hit.words,
            steps: hit.steps.iter().map(|step| step.number).collect(),
        })
        .collect()
}
