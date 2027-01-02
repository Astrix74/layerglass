#![allow(clippy::disallowed_methods)]
use super::*;
use layerglass_core::{
    PreviewDirectory,
    model::{DiagnosticState, UseHow, UseState},
    rules,
};

fn paths<'a>(c: &'a Reported, name: &str) -> Vec<&'a str> {
    let i = item(c, name);
    assert_eq!(i.uses(), declaration(i).uses);
    i.uses().iter().map(|u| u.text.as_str()).collect()
}

#[test]
fn hooks_expand_known_shell_paths_and_skip_unknown_words() {
    let f = Fixture::new();
    f.home(
        ".kimi-code/config.toml",
        r#"[[hooks]]
event="Stop"
command="node ~/scripts/run.js $HOME/scripts/other.js $UNKNOWN/bad.js ./unknown.js"
"#,
    );
    f.home("scripts/run.js", "script");
    f.home("scripts/other.js", "other");
    let c = read(&f, "Kimi Code", None);
    assert_eq!(
        paths(&c, "Stop"),
        ["~/scripts/run.js", "~/scripts/other.js"]
    );
    let target = row(&c, "Stop").uses[0].file.as_ref().unwrap();
    assert_eq!(c.scan.read_file(target).unwrap().text, "script");
}

#[test]
fn plugin_hooks_resolve_from_the_managed_copy() {
    let f = Fixture::new();
    f.home(".kimi-code/plugins/installed.json",&json!({"plugins":[{"id":"kit","root":f.path(".kimi-code/plugins/managed/kit"),"enabled":true}]}).to_string());
    f.home(".kimi-code/plugins/managed/kit/kimi.plugin.json",r#"{"name":"kit","version":"1.0.0","hooks":[{"event":"Stop","command":"node ./local.js $KIMI_PLUGIN_ROOT/other.js $KIMI_CODE_HOME/shared.js"}],"mcpServers":{"server":{"command":"./bin/run","cwd":"./work","args":["./a.js"]}}}"#);
    let c = read(&f, "Kimi Code", None);
    assert_eq!(
        paths(&c, "Stop"),
        [
            "~/.kimi-code/plugins/managed/kit/local.js",
            "~/.kimi-code/plugins/managed/kit/other.js",
            "~/.kimi-code/shared.js"
        ]
    );
    assert_eq!(
        paths(&c, "plugin-kit:server"),
        [
            "~/.kimi-code/plugins/managed/kit/bin/run",
            "~/.kimi-code/plugins/managed/kit/work/a.js"
        ]
    );
}

#[test]
fn project_commands_use_the_selected_working_directory_and_expire_with_it() {
    let f = Fixture::new();
    f.home("repo/.zcode/config.json",r#"{"hooks":{"enabled":true,"events":{"Stop":[{"hooks":[
        {"type":"process","command":"node","args":["${ZCODE_PROJECT_DIR}/s.js","${CLAUDE_PROJECT_DIR}/t.js","$HOME/no.js","${UNKNOWN}/no.js","~/x.js"]},
        {"type":"command","command":"node ./s.js"}]}]}}}"#);
    f.home("repo/s.js", "script");
    f.home(
        "repo/opencode.json",
        r#"{"mcp":{
            "bin":{"type":"local","command":["node","./first file.js"],"cwd":"tools"},
            "home":{"type":"local","command":["node","./a.js"],"cwd":"~/tools"},
            "unknown":{"type":"local","command":["node","./a.js"],"cwd":"${UNKNOWN}"}
        }}"#,
    );
    f.home("repo/tools/first file.js", "file");
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let c = read(&f, "ZCode", Some(&grant));
    assert_eq!(paths(&c, "Stop"), ["~/repo/s.js", "~/repo/t.js"]);
    let target = row(&c, "Stop").uses[0].file.as_ref().unwrap();
    assert_eq!(c.scan.read_file(target).unwrap().text, "script");
    let oc = read(&f, "OpenCode", Some(&grant));
    assert_eq!(paths(&oc, "bin"), ["~/repo/tools/first file.js"]);
    assert_eq!(row(&oc, "bin").uses[0].state, UseState::Found);
    assert_eq!(paths(&oc, "home"), ["~/tools/a.js"]);
    assert!(paths(&oc, "unknown").is_empty());
    grant.revoke();
    assert!(c.scan.read_file(target).is_err());
}

#[test]
fn opencode_formatters_start_in_the_project_and_language_servers_have_no_known_start() {
    let f = Fixture::new();
    f.home(
        "repo/opencode.json",
        &json!({
            "formatter":{"lint":{"command":["node","tools/my script.js","$FILE"],"extensions":[".x"]}},
            "lsp":{"mine":{"command":["node","./unknown.js",f.path("server.js")],"extensions":[".x"]}}
        })
        .to_string(),
    );
    f.home("repo/tools/my script.js", "format");
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let c = read(&f, "OpenCode", Some(&grant));
    assert_eq!(paths(&c, "formatter.lint"), ["~/repo/tools/my script.js"]);
    assert_eq!(row(&c, "formatter.lint").uses[0].state, UseState::Found);
    assert_eq!(paths(&c, "lsp.mine"), ["~/server.js"]);
}

#[test]
fn zcode_plugin_roots_and_sanitized_data_folders_are_distinct() {
    let f = Fixture::new();
    f.home(ZC, "{}");
    let dir = ".zcode/cli/plugins/cache/market/kit/1";
    f.home(
        ".zcode/cli/plugins/installed_plugins.json",
        &json!({"plugins":{"kit@a b+x🐋":{"installPath":f.path(dir)}}}).to_string(),
    );
    f.home(
        &format!("{dir}/.zcode-plugin/plugin.json"),
        r#"{"name":"kit"}"#,
    );
    f.home(&format!("{dir}/.mcp.json"),r#"{"mcpServers":{"run":{"command":"node","args":["${ZCODE_PLUGIN_ROOT}/run.js","${CLAUDE_PLUGIN_ROOT}/more.js","${ZCODE_PLUGIN_DATA}/a.js","${CLAUDE_PLUGIN_DATA}/b.js"]}}}"#);
    let c = read(&f, "ZCode", None);
    assert_eq!(
        paths(&c, "plugin:kit:run"),
        [
            "~/.zcode/cli/plugins/cache/market/kit/1/run.js",
            "~/.zcode/cli/plugins/cache/market/kit/1/more.js",
            "~/.zcode/cli/plugins/data/kit@a-b-x--/a.js",
            "~/.zcode/cli/plugins/data/kit@a-b-x--/b.js"
        ]
    );
}

#[test]
fn bundle_paths_follow_the_manifest_format() {
    let f = Fixture::new();
    f.home(OW, "{plugins:{enabled:true}}");
    f.home(".openclaw/extensions/kit/plugin.json",r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json","name":"My Kit"}"#);
    f.home(".openclaw/extensions/kit/mcp.json",r#"{"$schema":"https://agent-plugins.org/schemas/1.0.0/mcp.schema.json","mcpServers":{"local":{"type":"stdio","command":"node",
            "cwd":"${PLUGIN_DATA}",
            "args":["${PLUGIN_ROOT}/tool.js","${PLUGIN_DATA}/data.js","./extra.js","${PLUGIN_DATA}/credentials/bad.js"]}}}"#);
    f.home(
        ".openclaw/extensions/pack/.claude-plugin/plugin.json",
        r#"{"name":"pack","mcpServers":"./servers/tools.json"}"#,
    );
    f.home(".openclaw/extensions/pack/servers/tools.json",r#"{"mcpServers":{"other":{"command":"node","args":["${CLAUDE_PLUGIN_ROOT}/tool.js","./local.js"]}}}"#);
    f.home(
        ".openclaw/extensions/pack/.lsp.json",
        &json!({"rust":{"command":"node","args":["./lang.js"],"cwd":f.path("ls")}}).to_string(),
    );
    f.home(".openclaw/plugin-data/my-kit/data.js", "local");
    let c = read(&f, "OpenClaw", None);
    let refs = &row(&c, "local").uses;
    assert_eq!(refs[3].state, UseState::Unavailable);
    assert!(refs[3].file.is_none());
    let data = refs[1].file.as_ref().unwrap();
    assert_eq!(c.scan.read_file(data).unwrap().text, "local");
    assert_eq!(
        paths(&c, "local"),
        [
            "~/.openclaw/extensions/kit/tool.js",
            "~/.openclaw/plugin-data/my-kit/data.js",
            "~/.openclaw/plugin-data/my-kit/extra.js",
            "~/.openclaw/plugin-data/my-kit/credentials/bad.js"
        ]
    );
    assert_eq!(
        paths(&c, "other"),
        [
            "~/.openclaw/extensions/pack/tool.js",
            "~/.openclaw/extensions/pack/servers/local.js"
        ]
    );
    assert_eq!(paths(&c, "rust"), ["~/ls/lang.js"]);
}

#[test]
fn a_script_is_shared_and_missing_files_only_count_for_active_commands() {
    let f = Fixture::new();
    let run = f.home("common/run.sh", "ready");
    f.home(
        AG,
        r#"{"statusLine":{"command":"~/common/run.sh"},"title":{"command":"node ./unknown.js"}}"#,
    );
    f.home(
        ".gemini/config/mcp_config.json",
        &json!({"mcpServers":{
            "on":{"command":"node","args":["./missing.js"],"cwd":f.path("where")},
            "off":{"command":"node","args":[f.path("off.js")],"disabled":true}
        }})
        .to_string(),
    );
    f.home(
        ".kimi-code/mcp.json",
        &json!({"mcpServers":{"shared":{"command":run}}}).to_string(),
    );
    let c = read(&f, "Antigravity CLI", None);
    assert_eq!(paths(&c, "statusLine.command"), ["~/common/run.sh"]);
    assert!(paths(&c, "title.command").is_empty());
    assert_eq!(paths(&c, "on"), ["~/where/missing.js"]);
    for name in ["on", "off"] {
        let u = &row(&c, name).uses[0];
        assert_eq!(u.state, UseState::Missing);
        assert!(u.written.is_some());
    }
    let diagnostics = rules::setup_diagnostics(c.scan.report(), &[]);
    let group = diagnostics
        .iter()
        .find(|g| g.tool == row(&c, "on").tool)
        .unwrap();
    assert!(
        group
            .diagnostics
            .iter()
            .any(|d| d.state == DiagnosticState::Inactive)
    );
    assert!(
        group
            .diagnostics
            .iter()
            .any(|d| d.state == DiagnosticState::Problem)
    );
    let shared = rules::shared_with(c.scan.report(), &[], None);
    let file = row(&c, "statusLine.command").uses[0].file.as_ref().unwrap();
    assert!(shared.iter().any(|s| &s.target == file));
    assert!(shared.iter().any(|s| &s.file == file));
    assert!(shared.iter().any(|s| &s.target == file && &s.file != file));
    std::fs::hard_link(run, f.path("copy.js")).unwrap();
    assert!(c.scan.read_file(file).is_err());
}

#[test]
fn sensitive_duplicate_and_non_text_targets_are_not_read() {
    let f = Fixture::new();
    let private = f.home("sessions/secret.js", "private");
    let link = f.link(&private, "alias.js");
    let duplicate = f.home("twice.js", "duplicate");
    std::fs::hard_link(&duplicate, f.path("other")).unwrap();
    let binary = f.bytes("binary", &[0, 1, 2, 3]);
    f.home("dir/entry", "file");
    f.home(OC,&json!({"mcp":{"refs":{"type":"local","command":["run",private,link,duplicate,binary,f.path("dir")]}}}).to_string());
    let c = read(&f, "OpenCode", None);
    assert_eq!(
        paths(&c, "refs"),
        ["~/sessions/secret.js", "~/alias.js", "~/twice.js"]
    );
    assert!(
        row(&c, "refs")
            .uses
            .iter()
            .all(|u| u.file.is_none() && u.state == UseState::Unavailable)
    );
}

#[test]
fn a_credential_script_can_be_opened_but_is_not_searchable() {
    let f = Fixture::new();
    let path = f.home("helpers/script file.js", "credentialcanary");
    let program = f.bytes("bin/node", &[0, 1]);
    f.home(
        OW,
        &json!({"secrets":{"providers":{"example":{"source":"exec","command":program,"args":[path]}}}}).to_string(),
    );
    let c = read(&f, "OpenClaw", None);
    let u = &row(&c, "secrets.providers").uses[0];
    assert_eq!(u.how, UseHow::Credential);
    let id = u.file.as_ref().unwrap();
    assert_eq!(c.scan.read_file(id).unwrap().text, "credentialcanary");
    let setups = c
        .scan
        .report()
        .tools
        .iter()
        .flat_map(|t| &t.setups)
        .map(|s| s.id.clone())
        .collect::<Vec<_>>();
    assert!(
        c.scan
            .search_text_until(&setups, &["credentialcanary".into()], None, || false)
            .hits
            .is_empty()
    );
}
