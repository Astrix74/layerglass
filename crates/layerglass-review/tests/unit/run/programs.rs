#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use layerglass_core::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope, Roots, scan};
use rustix::process::{Pid, test_kill_process};

pub(crate) const TOOLS: [(&str, u32, &str); 7] = [
    ("claude", 1, ".claude/settings.json"),
    ("codex", 2, ".codex/config.toml"),
    ("opencode", 3, ".config/opencode/opencode.json"),
    ("zcode", 4, ".zcode/cli/config.json"),
    ("kimi", 5, ".kimi-code/config.toml"),
    ("openclaw", 6, ".openclaw/openclaw.json"),
    ("agy", 7, ".gemini/antigravity-cli/settings.json"),
];

pub(crate) fn client(name: &str, code: u32, settings: &str, body: &str) -> (TempDir, Agent) {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let roots = Roots {
        home: base.join("home"),
        system: base.join("system"),
        user_name: None,
        added: vec![],
    };
    fs::create_dir_all(&roots.system).unwrap();
    let file = roots.home.join(settings);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(
        file,
        if settings.ends_with(".toml") {
            ""
        } else {
            "{}"
        },
    )
    .unwrap();
    executable(&roots.home.join(".local/bin").join(name), body);
    let _scope = ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]));
    let scan = scan(&roots);
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|t| t.id.code == code)
        .unwrap()
        .setups[0];
    let agent = scan.agent(&setup.id, None).unwrap();
    assert_eq!(agent.program, roots.home.join(".local/bin").join(name));
    (dir, agent)
}

pub(crate) fn executable(program: &Path, body: &str) {
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::write(program, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
    fs::set_permissions(program, fs::Permissions::from_mode(0o700)).unwrap();
}

pub(crate) fn run(
    job: &Job<'_>,
    cancel: &Cancel,
    progress: &mut dyn FnMut(Progress),
) -> Result<Answer, RunFailure> {
    crate::run::run_in(job, cancel, progress, Default::default(), Duration::ZERO)
}

pub(crate) fn assert_gone(file: &Path) {
    let pid = Pid::from_raw(fs::read_to_string(file).unwrap().trim().parse().unwrap()).unwrap();
    let start = Instant::now();
    while test_kill_process(pid).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(1));
        thread::sleep(Duration::from_millis(10));
    }
}
