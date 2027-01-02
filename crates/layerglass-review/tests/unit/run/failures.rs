#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::programs::{TOOLS, client};
use super::*;

fn failures(tool: &str) -> [&'static str; 3] {
    match tool {
        "claude" => [
            r#"{"type":"result","subtype":"error_during_execution","is_error":true,"api_error_status":401,"result":"sign-in required"}"#,
            r#"{"type":"result","subtype":"success","is_error":true,"api_error_type":"rate_limit_error","result":"available at 12:30"}"#,
            r#"{"type":"system","subtype":"api_error","error":{"message":"Network is unreachable"}}"#,
        ],
        "codex" => [
            r#"{"type":"turn.failed","error":{"message":"401 Unauthorized"}}"#,
            r#"{"type":"turn.failed","error":{"message":"You have hit your usage limit. Retry at 12:30"}}"#,
            r#"{"type":"turn.failed","error":{"message":"Network is unreachable"}}"#,
        ],
        "opencode" => [
            r#"{"type":"error","error":{"type":"provider.auth","message":"denied"}}"#,
            r#"{"type":"error","error":{"status":429,"message":"retry at 12:30"}}"#,
            r#"{"type":"error","error":{"message":"Network is unreachable"}}"#,
        ],
        "zcode" => [
            r#"{"type":"turn.failed","payload":{"error":{"attribution":{"reason":"auth_failed"},"message":"denied"}}}"#,
            r#"{"type":"turn.failed","payload":{"error":{"attribution":{"reason":"quota_exceeded"},"message":"retry at 12:30"}}}"#,
            r#"{"type":"turn.failed","payload":{"error":{"message":"Network is unreachable"}}}"#,
        ],
        "kimi" => [
            r#"{"type":"error","message":"No model configured. Run /login"}"#,
            r#"{"type":"error","message":"Quota exceeded until 12:30"}"#,
            r#"{"type":"error","message":"Network is unreachable"}"#,
        ],
        "openclaw" => [
            r#"{"ok":false,"status":"error","error":{"kind":"auth","message":"denied"}}"#,
            r#"{"ok":false,"status":"error","error":{"kind":"rate_limit","message":"retry at 12:30"}}"#,
            r#"{"ok":false,"status":"error","error":{"kind":"provider","message":"Network is unreachable"}}"#,
        ],
        "agy" => [
            r#"{"event":"result","result":{"status":"ERROR","error":"not logged in"}}"#,
            r#"{"event":"result","result":{"status":"ERROR","error":"RESOURCE_EXHAUSTED until 12:30"}}"#,
            r#"{"event":"result","result":{"status":"ERROR","error":"Network is unreachable"}}"#,
        ],
        _ => unreachable!(),
    }
}

#[test]
fn seven_clients_report_auth_limits_connectivity_timeout_and_incomplete_output() {
    for (tool, code, settings) in TOOLS {
        let (_dir, agent) = client(tool, code, settings, "exit 1");
        let mut j = job(&agent);
        j.task.kind = TaskKind::Review;
        let [auth, limit, offline] = failures(tool);
        for (event, reason, detail) in [
            (auth, FailureReason::SignedOut, ""),
            (limit, FailureReason::LimitReached, "12:30"),
            (offline, FailureReason::Offline, "Network is unreachable"),
            ("{broken event", FailureReason::Unreadable, ""),
        ] {
            executable(
                &agent.program,
                &format!("cat >/dev/null\nprintf '%s\\n' '{event}'"),
            );
            let error = run(&j, &Cancel::default(), &mut |_| {}).unwrap_err();
            assert_eq!(error.reason, reason, "{tool}: {error:?}");
            assert!(error.detail.contains(detail), "{tool}: {error:?}");
        }
        executable(&agent.program, "exec sleep 30");
        j.limit = Duration::from_millis(150);
        let error = run(&j, &Cancel::default(), &mut |_| {}).unwrap_err();
        assert_eq!(error.reason, FailureReason::TimedOut, "{tool}");
    }
}

#[test]
fn openclaw_exec_explains_provider_errors_even_when_the_exit_code_means_timeout() {
    let (_dir, agent) = client("openclaw", 6, ".openclaw/openclaw.json", "exit 1");
    let mut job = job(&agent);
    job.task.kind = TaskKind::Review;
    let cases = [
        (
            "No route-compatible authentication source is configured for openai.",
            FailureReason::SignedOut,
        ),
        (
            "The model provider rejected your API key. Check or replace the key OpenClaw uses.",
            FailureReason::SignedOut,
        ),
        (
            "Rate-limit recovery stopped after 1 automatic retry without a completed model response. Check completed work before trying again.",
            FailureReason::LimitReached,
        ),
        (
            "Automatic rate-limit recovery is disabled for this session (retry.provider.maxRetries: 0).",
            FailureReason::LimitReached,
        ),
        (
            "Couldn't connect to the AI service. Check your connection, then try again.",
            FailureReason::Offline,
        ),
        ("Agent run timed out", FailureReason::TimedOut),
        (
            "No model is configured. Choose one in Settings → Models.",
            FailureReason::Other,
        ),
    ];
    for (message, expected) in cases {
        let (status, kind, exit) = match expected {
            FailureReason::TimedOut | FailureReason::Offline => ("timeout", "timeout", 2),
            _ => ("error", "exception", 1),
        };
        let row = serde_json::json!({
            "ok": false, "status": status, "final": "",
            "error": {"kind":kind, "message":message}
        });
        executable(
            &agent.program,
            &format!("cat >/dev/null\ncat <<'END'\n{row:#}\nEND\nexit {exit}"),
        );
        let error = run(&job, &Cancel::default(), &mut |_| {}).unwrap_err();
        assert_eq!(error.detail, message);
        assert_eq!(error.reason, expected, "{message}");
    }
}

#[test]
fn connection_diagnostics_keep_the_original_wording() {
    let (_dir, agent) = client("codex", 2, ".codex/config.toml", "exit 1");
    for message in [
        "getaddrinfo ENOTFOUND model.example",
        "EAI_AGAIN",
        "connect ENETUNREACH",
        "connect ECONNREFUSED",
        "Could not resolve host: model.example",
        "DNS error: lookup failed",
        "error sending request for url (https://model.example)",
        "TypeError: fetch failed",
        "Unable to connect to API",
        "Connection refused",
        "Network connection failed for the provider request.",
        "Can't reach model.example. Check the network connection. (transport)",
        "write: network is down",
        "network error: transport failed",
        "Can't reach the API server (FailedToOpenSocket)",
        "Couldn't connect through your proxy (ERR_PROXY_TUNNEL)",
        "connection failed: service unavailable",
        "http2: client connection lost",
    ] {
        executable(
            &agent.program,
            &format!(
                r#"cat >/dev/null
cat <<'END'
{{"type":"turn.failed","error":{{"message":"{message}"}}}}
END"#
            ),
        );
        let error = execute(&agent).unwrap_err();
        assert_eq!(error.reason, FailureReason::Offline, "{message}");
        assert_eq!(error.detail, message);
    }
}

#[test]
fn stderr_explains_a_generic_failure_without_overriding_a_specific_reason() {
    let (_dir, agent) = client("codex", 2, ".codex/config.toml", "exit 1");
    for (message, reason) in [
        ("request failed", FailureReason::Offline),
        ("401 Unauthorized", FailureReason::SignedOut),
        ("usage limit reached", FailureReason::LimitReached),
    ] {
        executable(
            &agent.program,
            &format!(
                r#"cat >/dev/null
printf '%s\n' 'getaddrinfo ENOTFOUND model.example' 'unrelated warning' >&2
printf '%s\n' '{{"type":"turn.failed","error":{{"message":"{message}"}}}}'"#
            ),
        );
        let error = execute(&agent).unwrap_err();
        assert_eq!(error.reason, reason);
        if reason == FailureReason::Offline {
            assert_eq!(
                error.detail,
                "request failed\ngetaddrinfo ENOTFOUND model.example"
            );
        } else {
            assert_eq!(error.detail, message);
        }
    }
}

#[test]
fn answers_and_echoed_instructions_are_not_connection_diagnostics() {
    let (_dir, agent) = client(
        "codex",
        2,
        ".codex/config.toml",
        r#"cat >/dev/null
echo 'fetch failed' >&2
echo '{"type":"item.completed","item":{"type":"agent_message","text":"Connection refused"}}'
echo '{"type":"turn.completed"}'"#,
    );
    assert_eq!(execute(&agent).unwrap().text, "Connection refused");
    executable(
        &agent.program,
        r#"cat >&2
echo '{"type":"item.completed","item":{"type":"agent_message","text":"fetch failed"}}'
echo '{"type":"turn.failed","error":{"message":"unknown flag MY_ENOTFOUND_SETTING"}}'"#,
    );
    let task = Job {
        prompt: "[Layerglass task] fetch failed\nExplain why the network is unreachable",
        ..job(&agent)
    };
    let error = run(&task, &Cancel::default(), &mut |_| {}).unwrap_err();
    assert_eq!(error.reason, FailureReason::Other);
    assert_eq!(error.detail, "unknown flag MY_ENOTFOUND_SETTING");
}
