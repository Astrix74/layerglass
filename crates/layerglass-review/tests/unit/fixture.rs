#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use layerglass_core::{
    LOCAL_VOLUME_FLAG, MountedVolume, ReadScope, Roots, agents::*, model::ToolId,
};
use std::path::Path;
use std::sync::Arc;

use crate::{Acceptance, Reading, model::*};

pub(crate) struct JsonLines;

impl layerglass_core::SessionCloner for JsonLines {
    fn copy(
        &self,
        _: &std::fs::File,
        _: Option<&std::fs::File>,
    ) -> Result<Box<dyn AsRef<Path> + Send>, layerglass_core::SessionError> {
        unreachable!()
    }
}

struct TestCommand;

impl AgentCommand for TestCommand {
    fn program(&self, _: &Path) -> Option<std::path::PathBuf> {
        unreachable!()
    }
    fn launch(&self, _: &Task<'_>, _: Option<&Path>, _: &[String]) -> Launch {
        unreachable!()
    }
    fn reader(&self, _: TaskKind) -> Box<dyn OutputReader> {
        unreachable!()
    }
}

pub fn agent(home: &Path) -> Agent {
    Agent {
        tool: ToolId::Codex,
        program: home.join("test"),
        home: home.join(".codex"),
        default_home: true,
        places: Vec::new(),
        servers: Vec::new(),
        command: &TestCommand,
    }
}

pub fn scope() -> ReadScope {
    ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]))
}

pub fn reading(home: &Path) -> Reading {
    Reading {
        roots: Roots {
            home: home.to_owned(),
            system: home.join("system"),
            added: vec![],
            user_name: None,
        },
        scope: Arc::new(scope),
    }
}

pub fn acceptance(home: &Path) -> Acceptance {
    Acceptance {
        suggestion: "s".into(),
        reach: Reach::Project,
        agent: agent(home),
        folder: home.join("project"),
        own_files: Vec::new(),
    }
}

pub fn plan(path: &str) -> PlannedFile {
    PlannedFile {
        path: path.into(),
        change: "use pnpm".into(),
    }
}

pub fn request(home: &Path, name: &str, words: &[&str]) -> crate::Request {
    use serde_json::{Value, json};
    let _scope = scope();
    let folder = home.join(name);
    let agent = agent(home);
    let sessions = agent.home.join("sessions/2026/12/01");
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(agent.home.join("config.toml"), "model = 'test'").unwrap();
    let mut lines = String::new();
    let mut row = |n: usize, kind: &str, payload: Value| {
        let time = format!("2026-12-01T09:{:02}:{:02}.000Z", n / 60, n % 60);
        lines.push_str(
            &json!({"timestamp":time,"ordinal":n,"type":kind,"payload":payload}).to_string(),
        );
        lines.push('\n');
    };
    row(
        0,
        "session_meta",
        json!({"id":name,"cwd":folder,"thread_source":"user"}),
    );
    let mut n = 0;
    for (index, text) in words.iter().enumerate() {
        let mut item = |value: Value| {
            n += 1;
            row(
                n,
                "event_msg",
                json!({"type":"item_completed","turn_id":index.to_string(),"item":value}),
            );
        };
        item(json!({"type":"UserMessage","id":"u","content":[{"type":"text","text":text}]}));
        if index == 0 {
            item(json!({"type":"Reasoning","summary_text":["private thoughts"]}));
            item(
                json!({"type":"CommandExecution","command":["/bin/zsh","-lc","npm test"],"parsed_cmd":[{"type":"unknown"}],"status":"completed","aggregated_output":"private output","cwd":"/private working folder","exit_code":0}),
            );
            item(json!({"type":"AgentMessage","content":[{"type":"Text","text":"Ran npm"}]}));
            n += 1;
            row(
                n,
                "event_msg",
                json!({"type":"warning","message":"private notice"}),
            );
        }
    }
    std::fs::write(sessions.join(format!("rollout-{name}.jsonl")), lines).unwrap();
    let scan = layerglass_core::scan(&reading(home).roots);
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|t| t.id == ToolId::Codex)
        .unwrap()
        .setups[0];
    let project = layerglass_core::project_id(&folder);
    let (list, rows) = scan
        .sessions(&setup.id, Some(&project), Arc::new(JsonLines), &|| false)
        .unwrap();
    let mut session = list.open(&rows[0].id).unwrap();
    session.read(&|| false).unwrap();
    let reviewed = ReviewedSession {
        id: session.id().into(),
        title: name.into(),
        project: Some(ReviewProject {
            id: project.clone(),
            name: name.into(),
        }),
    };
    crate::Request {
        place: ReviewPlace {
            tool: agent.tool,
            setup: setup.id.clone(),
            project: Some(project.clone()),
        },
        agent,
        folders: [(project, folder)].into(),
        sessions: vec![(reviewed, session)],
        known: Known::default(),
        own_files: Default::default(),
        automatic: false,
    }
}

pub fn answer() -> serde_json::Value {
    serde_json::json!({"suggestions":[{"title":"wrong package manager","why":"uses npm","cause":"no_rule",
        "unverified":null,"reach":"project","same_as":null,"evidence":[1],
        "project_files":[{"path":"AGENTS.md","change":"use pnpm"}],
        "global_files":[{"path":"~/.codex/AGENTS.md","change":"always use pnpm"}]}]})
}
