use super::{find, mask};
use crate::format::json;

fn json_secrets(text: &str) -> Vec<&str> {
    let node = json::parse(text).expect("valid JSON");
    super::secrets(text, Some(&node), true)
        .into_iter()
        .map(|r| &text[r])
        .collect()
}

#[test]
fn masks_strings_under_secret_named_json_keys_at_any_depth() {
    let text = r#"{
  "customApiKeyResponses": { "approved": ["a1b2c3d4e5"], "rejected": [] },
  "mcpServers": { "x": { "url": "https://x.dev", "headers": { "Authorization": "Bearer abc" }, "env": { "DIR": "/etc/x" } } },
  "env": { "GITHUB_TOKEN": "gh-secret", "CLAUDE_CODE_MAX_OUTPUT_TOKENS": "64000", "REF": "${GITHUB_TOKEN}" },
  "projects": { "/Users/you/token-service": { "allowedTools": ["Bash"] } }
}"#;
    assert_eq!(
        json_secrets(text),
        ["a1b2c3d4e5", "Bearer abc", "gh-secret"]
    );
}

#[test]
fn command_arrays_mask_flag_values_and_still_visit_nested_fields() {
    for field in ["serverCommand", "notify", "command", "args"] {
        let text = format!(
            r#"{{"url":"https://example.com","{field}":["node","--api-key","array-canary","--max-tokens","4096",{{"apiKey":"nested-canary"}}]}}"#
        );
        assert_eq!(json_secrets(&text), ["array-canary", "nested-canary"]);
    }
    for argument in ["${API_KEY}", "false", ""] {
        let text = format!(r#"{{"serverCommand":["node","--api-key","{argument}"]}}"#);
        assert!(json_secrets(&text).is_empty(), "{argument}");
    }
}

fn secrets(text: &str) -> Vec<&str> {
    find(text).into_iter().map(|r| &text[r]).collect()
}

#[test]
fn finds_values_of_secret_named_keys() {
    assert_eq!(secrets(r#""OPENAI_API_KEY": "abc-123","#), ["abc-123"]);
    assert_eq!(secrets("bearer_token = 'xyz'"), ["xyz"]);
    assert_eq!(secrets("export GITHUB_TOKEN=abcdef\n"), ["abcdef"]);
    assert_eq!(secrets("  password: hunter2\n"), ["hunter2"]);
    assert_eq!(secrets(r#""Authorization": "Basic Zm9v""#), ["Basic Zm9v"]);
    assert_eq!(
        secrets("Authorization: Bearer abcdefghijklmnop1234"),
        ["Bearer abcdefghijklmnop1234"]
    );
}

#[test]
fn finds_keys_inside_lists_links_and_quotes() {
    assert_eq!(secrets("- password: hunter2"), ["hunter2"]);
    assert_eq!(secrets("* API_TOKEN=tok123"), ["tok123"]);
    assert_eq!(secrets("[token=abcdefsecret](../p.md)"), ["abcdefsecret"]);
    assert_eq!(secrets("export API_KEY=abc#def # note"), ["abc#def"]);
    assert_eq!(secrets(r#""password": "ab\"cd""#), [r#"ab\"cd"#]);
    assert_eq!(secrets("password: 12345678"), ["12345678"]);
}

#[test]
fn finds_a_value_in_escaped_quotes_inside_a_string() {
    // Build a permission rule that stores a command using the native settings.local.json syntax.
    assert_eq!(
        secrets(r#""Bash(env API_SECRET=\"dev only\" DB_PASSWORD=\"abc\" x)""#),
        ["dev only", "abc"]
    );
    assert_eq!(
        secrets(r#""Bash(curl -d {\"password\":\"hunter2\"})""#),
        ["hunter2"]
    );
    // Truncate the input so the read ends inside a string value.
    assert_eq!(
        secrets(r#""Bash(env API_KEY=\"cut short:*)""#),
        ["cut short:*)"]
    );
    assert!(secrets(r#""Bash(env API_KEY=\"$API_KEY\" x)""#).is_empty());
    assert_eq!(mask(r#"TOKEN=\"abc\""#), r#"TOKEN=\"••••••••\""#);
}

/// Writes text the way a JSON string holds it. Each level puts a backslash before every quote and
/// backslash of the one inside it.
fn nest(text: &str) -> String {
    text.replace('\\', r"\\")
        .replace('"', r#"\""#)
        .replace('\n', r"\n")
}

/// Checks that only `value` is masked in `text`, and the same after nesting both up to four times.
fn assert_found_at_any_depth(text: &str, value: &str) {
    let (mut text, mut value) = (text.to_owned(), value.to_owned());
    for depth in 0..5 {
        assert_eq!(secrets(&text), [value.as_str()], "depth {depth}: {text}");
        (text, value) = (nest(&text), nest(&value));
    }
}

#[test]
fn finds_a_field_at_any_depth_of_nested_json() {
    let field = |value: &str| format!(r#"{{"password":"{value}","next":"stays"}}"#);
    // The second password contains a quote, and the third ends with a backslash.
    for password in ["hunter2", r#"ab\"cd"#, r"ab\\"] {
        assert_found_at_any_depth(&field(password), password);
    }
    // A reference stays visible.
    assert!(secrets(&nest(&nest(&field("$DB_PASSWORD")))).is_empty());
    // The quote after an escaped backslash ends the string, so the text after it isn't a value.
    assert_eq!(
        secrets(r#"{"path":"C:\\token=\\","next":"stays"}"#),
        [r"\\"]
    );
    // The inner value is cut, and the outer string ends with fewer backslashes.
    assert_eq!(
        secrets(r#"{\"log\":\"{\\\"password\\\":\\\"hunter2\",\"next\":\"stays\"}"#),
        ["hunter2"]
    );
    // The first value ends at the quote that opens the second.
    assert_eq!(
        secrets(r#"API_KEY=\"password: "hunter2"\""#),
        ["password: ", "hunter2"]
    );
}

#[test]
fn finds_the_whole_argument_of_a_command_at_any_depth() {
    for (command, value) in [
        (r#"x --token "dev only" y"#, "dev only"),
        (r#"x --token "ab\"cd" y"#, r#"ab\"cd"#),
        (r#"mysql --password "pa\$\$w0rd" shop"#, r"pa\$\$w0rd"),
        (r"mysql --password pa\$\$w0rd shop", r"pa\$\$w0rd"),
        (r#"curl -u "me:dev only" https://x"#, "dev only"),
        (r#"curl -u "me:pa\$\$w0rd" https://x"#, r"pa\$\$w0rd"),
        (r"curl -u me:pa\$\$w0rd https://x", r"pa\$\$w0rd"),
        (r#"curl -u me:"dev only" https://x"#, "dev only"),
        (r"curl -u me:'dev only' https://x", "dev only"),
        // An unquoted word ends with its line.
        ("x --token abc\necho OK", "abc"),
        ("curl -u me:abc\necho OK", "abc"),
        // The user name can have a domain.
        (r#"curl -u "SHOP\me:hunter2" https://x"#, "hunter2"),
        (r"curl -u SHOP\\me:hunter2 https://x", "hunter2"),
    ] {
        assert_found_at_any_depth(command, value);
    }
}

#[test]
fn a_quote_that_ends_a_value_opens_another_only_if_a_value_follows() {
    for (text, value) in [
        (
            r#"password="abc token=" status=200 user="Ada""#,
            "abc token=",
        ),
        (r#"API_KEY="token=" echo "done""#, "token="),
        (r#"{"password":"token=","next":"ok"}"#, "token="),
        (r#"{\"password\":\"token=\",\"next\":\"ok\"}"#, "token="),
    ] {
        assert_eq!(secrets(text), [value], "{text}");
    }
    // The first string ends with a name, so the search mistakes its last quote for an opening one.
    let text = r#"goto("/login#token=") password="hunter2""#;
    assert!(secrets(text).contains(&"hunter2"), "{text}");
}

#[test]
fn a_quoted_value_that_is_cut_ends_with_its_line() {
    for start in [
        r#"export API_KEY=""#,
        r#"{"user":"me","password":""#,
        r#"{"log":"{\"password\":\""#,
        r#"x --token ""#,
        r#"curl -u "me:"#,
    ] {
        let text = format!("{start}dev only \\\nthe next line");
        assert_eq!(secrets(&text), [r"dev only \"], "{text}");
    }
    // This quote closes a string that ends with a name.
    for text in [
        r#"await page.goto("/login#token=")"#,
        r#"grep -n "a\"b\|API_KEY=" ~/shop/.env.example"#,
    ] {
        assert!(secrets(text).is_empty(), "{text}");
    }
}

#[test]
fn finds_a_flags_argument_in_a_command() {
    assert_eq!(secrets("curl --token abc123 https://x"), ["abc123"]);
    assert_eq!(secrets(r#""Bash(x --api-key \"abc\" y)""#), ["abc"]);
    assert_eq!(secrets("mysql --password=abc"), ["abc"]);
    for text in [
        "x --max-tokens 4096",
        "x --token \"$TOKEN\"",
        "x --token-file ~/.config/t",
        "x --password --other",
        "- password is required",
    ] {
        assert!(find(text).is_empty(), "{text}");
    }
}

#[test]
fn finds_the_password_in_an_address() {
    assert_eq!(
        secrets("git remote add o https://me:s3cret@github.com/x.git"),
        ["s3cret"]
    );
    assert_eq!(secrets(r#""postgres://u:p4ss@db:5432/app""#), ["p4ss"]);
    for text in [
        "http://localhost:3000/@scope/x",
        "ssh://git@github.com:22/x.git",
        "https://me:${TOKEN}@github.com",
    ] {
        assert!(find(text).is_empty(), "{text}");
    }
}

#[test]
fn a_number_is_a_count_only_by_the_words_in_its_key() {
    assert_eq!(secrets("admin_password: 12345678"), ["12345678"]);
    assert_eq!(secrets("ACCOUNT_TOKEN=99887766"), ["99887766"]);
    assert_eq!(secrets("MINIO_SECRET_KEY=12345678"), ["12345678"]);
    for text in [
        "maxTokens: 4096",
        "token_limit = 200",
        "CLAUDE_CODE_MAX_OUTPUT_TOKENS=64000",
        "tokenTTL: 3600",
        "`maxTokens: 4096` is a count",
        "token_expires_in: 3600",
    ] {
        assert!(find(text).is_empty(), "{text}");
    }
}

#[test]
fn a_variable_that_carries_headers_is_secret() {
    assert_eq!(
        json_secrets(
            r#"{ "env": { "OTEL_EXPORTER_OTLP_HEADERS": "x-honeycomb-team=abc123", "ANTHROPIC_CUSTOM_HEADERS": "X-Records-Key: abc123", "OTEL_METRICS_EXPORTER": "otlp" } }"#
        ),
        ["x-honeycomb-team=abc123", "X-Records-Key: abc123"]
    );
    assert_eq!(
        secrets("export OTEL_EXPORTER_OTLP_HEADERS=x-honeycomb-team=abc123"),
        ["x-honeycomb-team=abc123"]
    );
}

/// A fictional Slack webhook URL. Splitting it in two avoids false positives from the hosting
/// platform's secret scanner.
const SLACK_HOOK: &str = concat!(
    "https://hooks.slack",
    ".com/services/T00000000/B00000000/XXXXXXXXXXXXXXXXXXXXXXXX"
);

#[test]
fn what_a_server_connects_with_is_masked_unless_it_plainly_isnt_secret() {
    let masked = |value: &str| {
        let text = format!(r#"{{ "command": "x", "env": {{ "V": "{value}" }} }}"#);
        !json_secrets(&text).is_empty()
    };
    for secret in [
        SLACK_HOOK,
        "https://example.com/x?key=abc",
        "https://me:abc@example.com",
        "httpAbc123Secret",
        "/aB3+xY0==",
        "/AbCdEfGhIjKlMnOpQrStUv",
        "Bearer abc123${SUFFIX}",
        "plain-value",
    ] {
        assert!(masked(secret), "{secret}");
    }
    for plain in [
        "https://api.example.com/v1",
        "/etc/x/y.pem",
        "~/notes",
        "./data",
        "${TOKEN}",
        "Bearer ${TOKEN}",
        "${CLAUDE_PLUGIN_ROOT}/bin/server",
        "8080",
        "true",
    ] {
        assert!(!masked(plain), "{plain}");
    }
}

#[test]
fn a_private_key_on_one_line_is_masked_and_the_rest_of_the_file_isnt() {
    let text = "{\n  \"SA\": \"-----BEGIN PRIVATE KEY-----\\nMIIEabc\\n-----END PRIVATE KEY-----\\n\",\n  \"model\": \"opus\"\n}\n";
    assert_eq!(secrets(text), ["\\nMIIEabc\\n"]);
    assert!(mask(text).contains("\"model\": \"opus\""));
}

#[test]
fn a_value_with_spaces_or_a_cookies_parts_is_masked_whole() {
    assert_eq!(
        secrets("password: correct horse battery"),
        ["correct horse battery"]
    );
    assert_eq!(secrets("- token: a b  "), ["a b"]);
    assert_eq!(
        secrets(r#"curl -H "Cookie: a=1; session=xyz" https://x"#),
        ["a=1; session=xyz"]
    );
    assert_eq!(secrets("API_SECRET=ab(cd)ef"), ["ab(cd)ef"]);
    assert_eq!(secrets("Bash(API_KEY=abc)"), ["abc"]);
    assert_eq!(secrets("run API_KEY=abc then more"), ["abc"]);
}

#[test]
fn basic_is_a_scheme_only_before_something_encoded() {
    for text in [
        "Use basic authentication",
        "basic instructions",
        "Basic concepts",
    ] {
        assert!(find(text).is_empty(), "{text}");
    }
    assert_eq!(secrets("Basic dXNlcjpwYXNz"), ["dXNlcjpwYXNz"]);
}

#[test]
fn a_default_in_a_reference_counts_like_anything_written_there() {
    let masked = |value: &str| {
        let text = format!(r#"{{ "command": "x", "env": {{ "V": "{value}" }} }}"#);
        !json_secrets(&text).is_empty()
    };
    assert!(masked("${K:-abc123realsecret}"));
    assert!(masked("Bearer ${K:-abc123}"));
    assert!(!masked("${K}"));
    assert!(!masked("${API_BASE_URL:-https://api.example.com}/mcp"));
    assert_eq!(secrets("x --token ${T:-abc}"), ["${T:-abc}"]);
    assert_eq!(secrets("https://me:${P:-abc}@x.dev"), ["${P:-abc}"]);
    assert!(secrets("https://me:${P}@x.dev").is_empty());
}

#[test]
fn an_address_that_connects_can_hold_a_key() {
    let masks = |url: &str| {
        let text = format!(r#"{{ "url": "{url}" }}"#);
        !json_secrets(&text).is_empty()
    };
    assert!(masks(SLACK_HOOK));
    assert!(masks("https://x.dev/mcp?key=abc"));
    assert!(masks("https://x.dev/mcp?id=AbCdEfGh12345678XyZ"));
    assert!(!masks(
        "https://mcp.context7.com/mcp?client=claude-code-plugin"
    ));
    assert!(!masks("https://mcp.context7.com/mcp"));
    assert!(!masks(
        "https://github.com/anthropics/claude-plugins-official.git"
    ));
}

#[test]
fn a_header_in_backticks_or_a_comment_is_masked_whole_and_prose_isnt_a_header() {
    assert_eq!(secrets("`Cookie: a=1; session=xyz`"), ["a=1; session=xyz"]);
    assert_eq!(secrets("# Cookie: a=1; session=xyz"), ["a=1; session=xyz"]);
    assert!(secrets("`Cookie:` headers run to the closing quote").is_empty());
}

#[test]
fn a_value_that_isnt_quoted_after_a_key_that_is_is_masked() {
    assert_eq!(
        json_secrets(r#"{ "admin_password": 12345678 }"#),
        ["12345678"]
    );
    assert_eq!(secrets(r#""password": abc123"#), ["abc123"]);
    assert!(json_secrets(r#"{ "maxTokens": 4096 }"#).is_empty());
}

#[test]
fn a_flag_named_for_a_secret_says_more_than_its_argument_looks() {
    assert_eq!(secrets("mysql --password 12345678"), ["12345678"]);
    assert_eq!(secrets("x --password /aBc"), ["/aBc"]);
    assert_eq!(
        secrets(r#"x --password "correct horse" y"#),
        ["correct horse"]
    );
    assert_eq!(
        json_secrets(r#"{ "command": "x", "args": ["--pin-token", "987654"] }"#),
        ["987654"]
    );
    assert!(secrets("x --token-file /etc/x/token").is_empty());
}

#[test]
fn a_single_quoted_value_cut_short_is_masked() {
    assert_eq!(
        secrets(r#""Bash(env API_KEY='cut short:*)""#),
        ["cut short:*)"]
    );
}

#[test]
fn more_of_a_value_and_more_names_for_a_password() {
    assert_eq!(secrets("postgres://u:p@ss@db/x"), ["p@ss"]);
    assert_eq!(secrets("API_KEY=abc,def"), ["abc,def"]);
    assert_eq!(secrets("MYSQL_PWD=abc"), ["abc"]);
    assert_eq!(secrets("db_pass: abc"), ["abc"]);
    assert_eq!(secrets("passphrase = abc"), ["abc"]);
    for text in ["PWD=/work", "compass: north", "bypass=1"] {
        assert!(find(text).is_empty(), "{text}");
    }
}

#[test]
fn a_server_named_like_a_secret_is_only_named_that() {
    let text = r#"{ "mcpServers": { "secret-manager": { "command": "node", "args": ["./x.mjs"], "env": { "API_TOKEN": "abc" } } } }"#;
    assert_eq!(json_secrets(text), ["abc"]);
}

#[test]
fn keeps_references_counts_and_ordinary_text() {
    for text in [
        r#""GITHUB_TOKEN": "${GITHUB_TOKEN}""#,
        "GITHUB_TOKEN=$GITHUB_TOKEN",
        r#""maxTokens": 4096"#,
        "maxOutputTokens = 8192",
        r#""CLAUDE_CODE_MAX_OUTPUT_TOKENS": "64000""#,
        r#""model": "claude-opus""#,
        "token_limit: null",
        "- Never expose credentials, tokens, or personal data.",
    ] {
        assert!(find(text).is_empty(), "{text}");
    }
}

#[test]
fn finds_token_shapes_anywhere() {
    let text =
        "see ghp_abcdefghijklmnopqrstuvwxyz123456 here\nuse Bearer abcdefghijklmnop1234 then";
    assert_eq!(
        secrets(text),
        [
            "ghp_abcdefghijklmnopqrstuvwxyz123456",
            "abcdefghijklmnop1234"
        ]
    );
}

#[test]
fn masks_a_private_key_body_line_by_line() {
    let text = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\n  AAAABBBB\n-----END OPENSSH PRIVATE KEY-----\n";
    assert_eq!(secrets(text), ["b3BlbnNzaC1rZXk", "AAAABBBB"]);
}

#[test]
fn overlapping_matches_count_once_and_mask_replaces_them() {
    assert_eq!(
        secrets(r#""API_KEY": "sk-abcdefghijklmnopqrstuvwxyz""#),
        ["sk-abcdefghijklmnopqrstuvwxyz"]
    );
    assert_eq!(
        mask("# Deploy with ghp_abcdefghijklmnopqrstuvwxyz123456"),
        "# Deploy with ••••••••"
    );
}

#[test]
fn finds_the_token_shapes_of_more_services() {
    // Split test tokens so external scanners don't mistake literal test values for real
    // credentials.
    for token in [
        concat!("xapp", "-1-A0123456789-abcdefghij"),
        concat!("ASIA", "ABCDEFGHIJKLMNOP"),
        concat!("sk_", "live_abcdefghijklmnop1234"),
        concat!("rk_", "test_abcdefghijklmnop1234"),
        concat!("glpat", "-abcdefghijklmnopqrst"),
        concat!("npm", "_abcdefghijklmnopqrstuvwxyz0123456789"),
        concat!("hf", "_abcdefghijklmnopqrstuvwxyz0123"),
    ] {
        let text = format!("deploy with {token} today");
        assert_eq!(secrets(&text), [token], "{token}");
    }
    // Leave ordinary words unchanged when only their prefixes resemble secrets.
    for text in [
        "the npm_config_registry variable",
        "ASIA is a continent",
        "sk_live_ is Stripe's prefix",
        "run hf_hub_download",
    ] {
        assert!(find(text).is_empty(), "{text}");
    }
}

#[test]
fn a_word_that_ends_in_sk_does_not_start_a_key() {
    for text in [
        "task-list-for-the-next-release",
        "~/.claude/skills/risk-assessment-for-new-projects/SKILL.md",
        "Disk-Usage-Report-For-Every-Volume",
        "task-2026-12-30-move-the-parser-to-v2",
        "task-README-for-the-API-v2-and-api03",
    ] {
        assert!(secrets(text).is_empty(), "{text}");
    }
    // The letter before the key belongs to an escape, or the key follows a word without a space.
    for (text, key) in [
        (
            r#"{"text":"first line\nsk-abcdefghijklmnopqrstuvwxyz"}"#,
            "sk-abcdefghijklmnopqrstuvwxyz",
        ),
        (
            "keysk-a1b2c3d4e5f6a7b8c9d0e1f2",
            "sk-a1b2c3d4e5f6a7b8c9d0e1f2",
        ),
        (
            "risk-or-v1-a1b2c3d4e5f6a7b8c9d0e1f2",
            "sk-or-v1-a1b2c3d4e5f6a7b8c9d0e1f2",
        ),
        (
            "Bearersk-AjT5tk0_rK8LQcV-H9j5Wo-I5Sxg11_RP",
            "sk-AjT5tk0_rK8LQcV-H9j5Wo-I5Sxg11_RP",
        ),
        // No word is this long.
        ("Bearersk-XFQKTEYIBPRHMALZGWVN", "sk-XFQKTEYIBPRHMALZGWVN"),
        ("Bearersk-xfqkteyibprhmalzgwvn", "sk-xfqkteyibprhmalzgwvn"),
        // Another key follows the word.
        (
            "task-xoxb-1234567890-abcdefghij",
            "xoxb-1234567890-abcdefghij",
        ),
        ("task-sk-abcdefghij-klmnopqrst", "sk-abcdefghij-klmnopqrst"),
    ] {
        assert_eq!(secrets(text), [key], "{text}");
    }
}

#[test]
fn a_name_inside_a_reference_is_not_a_key_and_only_a_default_written_there_is_masked() {
    // The script uses another variable as the default. Preserve bare variable references to avoid
    // breaking the command.
    for text in [
        r#": "${ORCA_AGENT_LAUNCH_TOKEN:=${ORCA_AGENT_LAUNCH:-}}""#,
        "echo ${API_TOKEN:-}",
        "echo ${API_TOKEN:?not set}",
        "echo ${API_TOKEN:0:8}",
    ] {
        assert!(find(text).is_empty(), "{text}");
    }
    // An explicit default is part of the value. Preserve the parameter expansion operator before
    // it.
    assert_eq!(
        secrets("export T=${API_TOKEN:-abc123realsecret}"),
        ["abc123realsecret"]
    );
    // Check the masking range for parameter expansion without a colon and for quoted literal
    // defaults too.
    assert_eq!(
        secrets("echo ${API_TOKEN=abc123realsecret}"),
        ["abc123realsecret"]
    );
    assert_eq!(
        secrets(r#"echo "${API_TOKEN="abc123realsecret"}""#),
        ["abc123realsecret"]
    );
    assert_eq!(
        secrets(r#"echo ${API_TOKEN:-"abc123realsecret"}"#),
        ["abc123realsecret"]
    );
    assert_eq!(
        secrets("echo ${API_TOKEN:-'abc123realsecret'}"),
        ["abc123realsecret"]
    );
    assert_eq!(secrets("echo ${API_TOKEN:-日本語の秘密}"), ["日本語の秘密"]);
    // Apply the same rules without a colon when the default is empty or contains only variable
    // references.
    assert!(find("echo ${API_TOKEN=$OTHER}").is_empty());
    // Cover legacy parameter expansion with a minus or plus sign and no colon.
    assert_eq!(secrets("echo ${DB_PASSWORD-hunter2xyz}"), ["hunter2xyz"]);
    assert_eq!(secrets("echo ${DB_PASSWORD+hunter2xyz}"), ["hunter2xyz"]);
    // Locate the actual value even when JSON escapes quotes inside the hook command.
    assert_eq!(
        secrets(r#""command": "run ${API_KEY:-\"sk-local-abc\"} now""#),
        ["sk-local-abc"]
    );
    assert_eq!(
        secrets(r#"echo ${DB_PASSWORD:-"hunter2\"xyz"}"#),
        [r#"hunter2\"xyz"#]
    );
    // Ordinary variable names can keep their nonsensitive defaults.
    assert!(find("echo ${EDITOR-vim} ${LOG_LEVEL:-debug}").is_empty());
}

#[test]
fn a_default_inside_another_reference_is_found_and_a_quoted_one_runs_to_its_closing_quote() {
    // When a default contains another reference with its own default, inspect the inner reference
    // too.
    assert_eq!(
        secrets("echo ${A:-${API_TOKEN:-hunter2xyz}}"),
        ["hunter2xyz"]
    );
    // The inner variable has an ordinary name, but its literal becomes the outer secret's value.
    // Mask the entire default.
    assert_eq!(
        secrets("echo ${API_TOKEN:-${OTHER:-hunter2xyz}}"),
        ["${OTHER:-hunter2xyz}"]
    );
    // Neither variable name suggests sensitive content.
    assert!(find("echo ${A:-${B:-plainvalue}}").is_empty());
    // A closing brace inside quotes belongs to the value and mustn't end parameter expansion early.
    assert_eq!(secrets(r#"echo ${DB_PASSWORD:-"a}b"}"#), ["a}b"]);
    assert_eq!(secrets("echo ${DB_PASSWORD:-'a}b'}"), ["a}b"]);
    assert_eq!(
        secrets(r#""command": "run ${DB_PASSWORD:-\"a}b\"} now""#),
        ["a}b"]
    );
    // Even when an unquoted default contains variable references, read through to the outer closing
    // brace.
    assert_eq!(
        secrets("echo ${API_TOKEN:-abc${X}def} rest"),
        ["abc${X}def"]
    );
    // Text between the closing quote and the closing brace still belongs to the same default.
    assert_eq!(secrets(r#"echo ${DB_PASSWORD:-"abc"def}"#), [r#"abc"def"#]);
    assert_eq!(
        secrets(r#"echo ${API_TOKEN:-"x"${OTHER:-hunter2xyz}}"#),
        [r#"x"${OTHER:-hunter2xyz}"#]
    );
    // When a default starts with a variable reference followed by a literal, the literal is part of
    // the supplied value too.
    assert_eq!(
        secrets("echo ${API_TOKEN:-${USER}hunter2pass}"),
        ["${USER}hunter2pass"]
    );
    assert_eq!(
        secrets("echo ${API_TOKEN:-${OTHER:-x}tail}"),
        ["${OTHER:-x}tail"]
    );
    // An ordinary count can be shown, but mask it when it serves as a nested secret's literal
    // default.
    assert!(find("echo ${MAX_TOKENS:-4096}").is_empty());
    assert_eq!(
        secrets("echo ${MAX_TOKENS:-${ANTHROPIC_API_KEY:-12345678}}"),
        ["${ANTHROPIC_API_KEY:-12345678}"]
    );
    // Leave plain text after a variable reference unchanged.
    assert_eq!(
        secrets("echo ${API_TOKEN:-hunter2xyz} --flag"),
        ["hunter2xyz"]
    );
}

#[test]
fn a_long_line_of_unclosed_references_is_read_in_one_pass() {
    // Fit fifty thousand consecutive unclosed references within the normal full-text parsing limit.
    // Check that the masker doesn't rescan to the same line ending for every reference.
    for (piece, masked) in [("${A_TOKEN:-", 0), ("${A_TOKEN:-x", 1)] {
        let line = piece.repeat(50_000);
        let started = std::time::Instant::now();
        assert_eq!(find(&line).len(), masked, "{piece}");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "{piece} took {:?}",
            started.elapsed()
        );
    }
}

#[test]
fn text_in_any_language_is_read_quickly() {
    // One Unicode word boundary among the patterns makes this take several seconds.
    let text =
        "构建完成，测试也通过了。接下来读取配置，看看哪些规则会用在这个文件夹。\n".repeat(80_000);
    let started = std::time::Instant::now();
    assert!(find(&text).is_empty());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_variable_whose_name_ends_in_key_is_a_secret() {
    // These model providers store secrets in variables such as `AZURE_OPENAI_KEY`,
    // `OPENROUTER_KEY`, and `GEMINI_KEY`.
    assert_eq!(
        secrets(r#""AZURE_OPENAI_KEY": "0123456789abcdef0123""#),
        ["0123456789abcdef0123"]
    );
    assert_eq!(
        secrets("export GEMINI_KEY=0123456789abcdef0123"),
        ["0123456789abcdef0123"]
    );
    // A lowercase configuration key ending in "key" may just name another key. For example, Codex's
    // `env_key` stores an environment variable name.
    assert!(find(r#"env_key = "OPENAI_API_KEY""#).is_empty());
    assert!(find(r#""sort_key": "name""#).is_empty());
}

#[test]
fn masks_embedded_private_keys_and_registry_credentials() {
    for text in [
        r#"{"client-key-data":"canary-key"}"#,
        r#"{"auths":{"registry.example":{"auth":"canary-auth"}}}"#,
    ] {
        assert_eq!(json_secrets(text).len(), 1);
    }
}

#[test]
fn how_to_sign_in_is_shown_next_to_the_credentials() {
    let text = r#"{"gateway":{"auth":{"mode":"token","token":"canary-a","password":"canary-b"}},
  "auth":{"profiles":{"me":{"type":"api_key","key":"canary-c"}}}}"#;
    assert_eq!(json_secrets(text), ["canary-a", "canary-b", "canary-c"]);
    for text in [
        r#"{"auth":"canary"}"#,
        r#"{"auth":{"mode":"Canary1"}}"#,
        r#"{"auth":{"mode":["canary"]}}"#,
        r#"{"auth":{"name":"canary"}}"#,
        r#"{"token":{"type":"canary"}}"#,
    ] {
        assert_eq!(json_secrets(text).len(), 1, "{text}");
    }
}

#[test]
fn the_name_of_a_variable_is_shown_and_a_token_written_in_its_place_is_masked() {
    for text in [
        r#"{"bearerTokenEnvVar":"MY_SERVICE_TOKEN"}"#,
        r#"{"bearer_token_env_var":"TOKEN"}"#,
    ] {
        assert!(json_secrets(text).is_empty(), "{text}");
    }
    assert!(secrets("bearer_token_env_var = \"REMOTE_TOKEN\"").is_empty());
    for value in [
        "canary-value",
        "Canary_Value",
        "JBSWY3DPEHPK3PXP",
        "AKIAIOSFODNN7EXAMPLE",
    ] {
        let text = format!(r#"{{"bearerTokenEnvVar":"{value}"}}"#);
        assert_eq!(json_secrets(&text), [value]);
    }
    // Keep masking the value when the key doesn't indicate that it names a variable.
    assert_eq!(
        json_secrets(r#"{"bearerToken":"MY_SERVICE_TOKEN"}"#),
        ["MY_SERVICE_TOKEN"]
    );
}

#[test]
fn escaped_defaults_keep_literal_dollars_and_positional_suffixes() {
    assert_eq!(secrets(r"${DB_PASSWORD:-\$HOME}"), [r"\$HOME"]);
    assert_eq!(secrets("${DB_PASSWORD:-'$HOME'}"), ["$HOME"]);
    assert!(secrets(r#"${DB_PASSWORD:-\"$HOME\"}"#).is_empty());
    assert_eq!(secrets("${API_KEY:-$1abc}"), ["$1abc"]);
    for word in ["basic", "Bearer", "token", "digest"] {
        let text = format!("x --password ${{A:-{word}}}");
        assert_eq!(secrets(&text), [format!("${{A:-{word}}}")]);
    }
}

#[test]
fn json_escapes_keep_the_entire_secret_covered() {
    for (text, secret) in [
        (r#"{"note":"postgres:\/\/me:canary@db"}"#, "canary"),
        (
            r#"{"command":"echo ${DB_PASSWORD:-ab\\}canary}"}"#,
            r"ab\\}canary",
        ),
        (r#"{"note":"https:\u002f\u002fme:canary@db"}"#, "canary"),
    ] {
        assert!(
            json_secrets(text)
                .iter()
                .any(|found| found.contains(secret)),
            "{text}"
        );
    }
}

#[test]
fn damaged_json_keeps_secrets_under_keys_and_containers_masked() {
    for (text, secret) in [
        (r#"{"password":"canary"#, "canary"),
        (r#"{"API_KEY":["canary"],"bad":}"#, "canary"),
        (r#"{"API_KEY":{"nested":["canary"]},"bad":}"#, "canary"),
        (r#"{"pass\u0077ord":["canary"],"bad":}"#, "canary"),
        (r#"{"note":"https:\/\/me:canary@db"#, "canary"),
    ] {
        let (_, ranges) = crate::sources::parse(crate::model::Lang::Json, text);
        assert!(
            ranges
                .iter()
                .any(|range| text[range.clone()].contains(secret)),
            "{text}"
        );
    }
    assert_eq!(json_secrets(r#"{"pass\u0077ord":12345678}"#), ["12345678"]);
    assert!(json_secrets(r#"{"max\u0054okens":4096}"#).is_empty());
}

#[test]
fn json_escape_positions_preserve_unicode_and_separate_secrets() {
    let text = r#"{"note":"中文\ud83d\ude00 https:\/\/me:first@db and https:\/\/me:second@db"}"#;
    assert_eq!(json_secrets(text), ["first", "second"]);
    let text = r#"{"password":["hidden"],"ordinary":"visible","bad":}"#;
    let (_, ranges) = crate::sources::parse(crate::model::Lang::Json, text);
    assert_eq!(
        ranges
            .into_iter()
            .map(|range| &text[range])
            .collect::<Vec<_>>(),
        ["hidden"]
    );
}

#[test]
fn damaged_json_classifies_long_keys_once_for_all_descendants() {
    let source = format!(
        r#"{{"password{}": [{}],"bad":}}"#,
        "x".repeat(20_000),
        vec!["12345678"; 5_000].join(",")
    );
    let started = std::time::Instant::now();
    let (_, ranges) = crate::sources::parse(crate::model::Lang::Json, &source);
    assert_eq!(ranges.len(), 5_000);
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn yaml_sensitive_blocks_stop_at_siblings_and_keep_reference_only_blocks() {
    let text = "- 'password': |-\n    CANARY-one\n    # CANARY-two\n  next: visible\n\"token\": >-\n ${TOKEN}\nvisible: still here\n";
    let masked = mask(text);
    assert!(!masked.contains("CANARY"));
    assert!(masked.contains("next: visible"));
    assert!(masked.contains("${TOKEN}"));
    assert!(masked.contains("visible: still here"));
}

#[test]
fn yaml_multiline_values_keep_utf8_and_quoted_escape_boundaries() {
    let text = "password: \"你好\\\"\n  CANARY-one\"\nvisible: 中文\ntoken: 'first''part\n  CANARY-two'\nnext: stays\n";
    let masked = mask(text);
    assert!(!masked.contains("CANARY"));
    assert!(masked.contains("visible: 中文"));
    assert!(masked.contains("next: stays"));
    assert!(
        find(text)
            .iter()
            .all(|range| !text[range.clone()].contains('\n'))
    );
}

#[test]
fn yaml_multiline_harmless_checks_consider_the_entire_value() {
    for text in ["token: ${TOKEN}\n  CANARY", "maxTokens: 12\n  CANARY"] {
        assert!(!mask(text).contains("CANARY"));
    }
    let text = "password: '${TOKEN}'\nmaxTokens: 12\nnext: visible";
    assert_eq!(mask(text), text);
}

#[test]
fn separate_static_http_headers_hide_custom_and_numeric_values() {
    let text = r#"{"http_headers":{"X-Records-Key":"synthetic-marker","X-Test":"12345678","Ref":"${TOKEN}"}}"#;
    assert_eq!(json_secrets(text), ["synthetic-marker", "12345678"]);
}

#[test]
fn only_direct_secret_exceptions_survive_decoding() {
    let text = r#"{"tokens":{"password":12345,"max":4096},"auth":{"type":"token","secret":{"mode":"private"}},"bearer_token_env_var":"API_TOKEN"}"#;
    assert_eq!(json_secrets(text), ["12345", "private"]);
    let text = r#"{"secret-manager":{"command":"node","url":"https://x.invalid/","cwd":"/tmp","type":"stdio","transport":"stdio","environment":{"PATH":"/usr/bin","KEY":"synthetic-private"},"value":"hidden"},"docs":"https://x.invalid/docs/aBc123456789012345678901234567890"}"#;
    assert_eq!(json_secrets(text), ["synthetic-private", "hidden"]);
}

#[test]
fn toml_credentials_with_a_connection_keep_private_members() {
    let text = "[credentials]\nurl = 'https://x.invalid/'\nvalue = 'hidden'\n";
    let node = crate::format::toml::parse(text).unwrap();
    assert!(
        super::secrets(text, Some(&node), false)
            .iter()
            .any(|r| text[r.clone()].contains("hidden"))
    );
}

#[test]
fn yaml_connection_with_encoded_query_key_is_private() {
    let text = "url: https://x.invalid/?api%5Fkey=hidden\n";
    let node = crate::format::yaml::parse(text, 0).unwrap();
    assert!(
        super::secrets(text, Some(&node), false)
            .iter()
            .any(|r| text[r.clone()].contains("hidden"))
    );
}

#[test]
fn a_curl_account_hides_only_its_password() {
    for (command, password) in [
        ("curl -u me:abc-1 https://a.example", "abc-1"),
        ("curl -sSu me:abc https://a.example", "abc"),
        ("curl -ume:abc https://a.example", "abc"),
        ("curl https://a.example --user=me:abc", "abc"),
        (r#"curl --user "me:a b c" https://a.example"#, "a b c"),
        (r#"{"command":"curl -u \"me:abc\" x"}"#, "abc"),
        ("curl -s --proxy-user 'me:abc' https://a.example", "abc"),
        ("cat x && curl -U me:p:q x", "p:q"),
        ("curl -s \\\n  -u me:abc \\\n  https://a.example", "abc"),
        ("curl -U p:$PROXY -u me:abc https://a.example", "abc"),
        ("先运行curl -u me:abc https://a.example", "abc"),
    ] {
        assert_eq!(secrets(command), [password], "{command}");
    }
    assert_eq!(
        secrets("curl --proxy-user p:abc -u me:def https://a.example"),
        ["abc", "def"]
    );
    // Nothing closes the quote in the first command.
    for text in [
        "先看curl -u 'me:x 的写法，再运行 curl -u 'me:sample one' https://a.example",
        "先看curl -u \"me:x 的写法，再运行 curl -u 'me:sample one' https://a.example",
        "使用curl -u 'me:curl -u \"me:sample one\" https://a.example' https://b.example",
    ] {
        assert!(!mask(text).contains("sample"), "{}", mask(text));
    }
    for command in [
        "curl -u me:$PASSWORD https://a.example",
        "curl --url https://a.example:8080/x",
        "curl -H 'User-Agent: test' https://a.example",
        "docker run -u 1000:1000 image",
        "git push -u origin main",
        "curl https://a.example\ndocker run -u 1000:1000 image",
    ] {
        assert!(secrets(command).is_empty(), "{command}");
    }
}

#[test]
fn an_account_in_a_list_of_arguments_is_masked_but_a_user_id_is_not() {
    let hidden = |program: &str, value: &str| {
        let args = format!(r#""run", "image", "--user", "{value}""#);
        let apart = format!(r#"{{ "command": "{program}", "args": [{args}] }}"#);
        let together = format!(r#"{{ "command": ["{program}", {args}] }}"#);
        let [apart, together] = [apart, together].map(|text| !json_secrets(&text).is_empty());
        assert_eq!(apart, together, "{program} {value}");
        apart
    };
    for account in ["me:abc", "admin:12345678", "admin:admin"] {
        assert!(hidden("uv", account), "{account}");
    }
    for plain in ["1000:1000", "me", "me:", "me:$PASSWORD"] {
        assert!(!hidden("uv", plain), "{plain}");
    }
    for program in ["docker", "/usr/local/bin/podman"] {
        for group in ["node:node", "node:1000", "1000:1000"] {
            assert!(!hidden(program, group), "{program} {group}");
        }
        assert!(hidden(program, "me:abc"));
    }
    let inside = r#"{ "command": "docker", "args": ["run", "curlimages/curl", "-u", "me:1234"] }"#;
    assert!(!json_secrets(inside).is_empty());
}

#[test]
fn xml_plist_keys_mask_their_values_at_any_depth() {
    let text = "<?xml version=\"1.0\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n\t<key>theme</key>\n\t<string>dark</string>\n\t<key>apiKey</key>\n\t<string>plain-value</string>\n\t<key>maxTokens</key><integer>4096</integer>\n\t<key>password</key><integer>12345678</integer>\n\t<key>useToken</key><true/>\n\t<key>TOKEN_REF</key><string>${API_TOKEN}</string>\n\t<key>credentials</key><dict>\n\t\t<key>list</key><array><string>one</string><data>\n\t\tdHdv\n\t\tMg==\n\t\t</data></array>\n\t</dict>\n\t<key>after</key><string>shown</string>\n</dict></plist>\n";
    assert_eq!(
        secrets(text),
        ["plain-value", "12345678", "one", "dHdv", "Mg=="]
    );
    let masked = mask(text);
    assert!(masked.contains("dark") && masked.contains("4096") && masked.contains("shown"));
}

#[test]
fn xml_plist_connections_follow_the_same_rules_as_json() {
    let xml = "<dict><key>url</key><string>https://example.com</string><key>headers</key><dict><key>X-Records-Key</key><string>record-value</string></dict><key>args</key><array><string>--api-key</string><string>argument-value</string></array></dict>";
    let json = r#"{"url":"https://example.com","headers":{"X-Records-Key":"record-value"},"args":["--api-key","argument-value"]}"#;
    assert_eq!(secrets(xml), json_secrets(json));
    // Spaces on either side of a key name are part of the name. Both forms produce the same result.
    let xml = "<dict><key>auth</key><dict><key> mode </key><string>value</string></dict><key> apiKey </key><string>other</string></dict>";
    let json = r#"{"auth":{" mode ":"value"}," apiKey ":"other"}"#;
    assert_eq!(secrets(xml), json_secrets(json));
    let service = "<key>ProgramArguments</key><array><string>/usr/local/bin/serve</string><string>--api-key</string><string>argument-value</string><string>--port</string><string>8080</string></array>";
    assert_eq!(secrets(service), ["argument-value"]);
}

#[test]
fn a_binary_plist_kept_as_text_is_masked_from_its_header() {
    let value = ::plist::Value::Dictionary(
        [(
            "apiKey".to_owned(),
            ::plist::Value::String("hidden".to_owned()),
        )]
        .into_iter()
        .collect(),
    );
    let mut bytes = Vec::new();
    value.to_writer_binary(&mut bytes).unwrap();
    let text = format!("$ cat a.plist\n{}", String::from_utf8_lossy(&bytes));
    let masked = mask(&text);
    assert!(masked.starts_with("$ cat a.plist\nbplist00") && !masked.contains("hidden"));
    let prose = "A binary plist starts with bplist00.\nNothing else here is hidden.";
    assert_eq!(mask(prose), prose);
}

#[test]
fn xml_plist_keys_are_read_through_escapes_comments_and_damage() {
    for text in [
        "<key>api&#75;ey</key><string>hidden</string>",
        "<key>api&#x4B;ey</key ><string >hidden</string>",
        "<key><![CDATA[apiKey]]></key><string>hidden</string>",
        "<key>api<!-- x -->Key</key><string>hidden</string>",
        "<key>apiKey</key>\\n\\t<string>hidden</string>",
        // Cover commented-out key-value pairs, unterminated values, and misplaced tags.
        "<!-- <key>apiKey</key><string>hidden</string> -->",
        "<key>apiKey</key><string>hidden",
        "</dict></array><key>apiKey</key><string>hidden</dict>",
        "<key>apiKey</key><array><array><string>hidden</string>",
        "<array><key>apiKey</key><string>hidden</string></array>",
    ] {
        assert_eq!(secrets(text), ["hidden"], "{text}");
    }
    let commented = "<key>apiKey</key><!-- <string>older</string> --><!-- <string>old</string> --><string>new</string>";
    assert_eq!(secrets(commented), ["older", "old", "new"]);
    let difference = " <key>apiKey</key>\n-<string>old</string>\n+<string>new</string>\n <key>theme</key>\n <string>dark</string>";
    assert_eq!(secrets(difference), ["old", "new"]);
    let several = " <dict>\n-<key>API_KEY</key>\n-<string>old</string>\n-<key>REGION</key>\n+<key>API_KEY</key>\n+<string>new</string>\n+<key>ZONE</key>\n <string>west</string>\n </dict>";
    assert_eq!(secrets(several), ["old", "new"]);
    let paired = " <key>API_KEY</key>\n-<string>old</string>\n-<key>REGION</key>\n+<string>new</string>\n+<key>ZONE</key>\n <string>west</string>";
    assert_eq!(secrets(paired), ["old", "new"]);
    let argument = " <key>ProgramArguments</key>\n <array>\n <string>--api-key</string>\n-<string>old</string>\n+<string>new</string>\n </array>";
    assert_eq!(secrets(argument), ["old", "new"]);
    let cdata = "<key>apiKey</key><string><![CDATA[a</string>b]]></string><key>theme</key><string>c</string>";
    assert_eq!(secrets(cdata), ["<![CDATA[a</string>b]]>"]);
}

#[test]
fn commands_that_print_or_write_a_plist_hide_its_secrets() {
    for text in [
        r#"  "API_KEY" => "hidden""#,
        "'api_key' => 'hidden',",
        "{\n    apiKey = hidden;\n    theme = dark;\n}",
        "defaults write com.example.app apiKey -string hidden",
        "defaults write com.example.app 'apiKey' -string 'hidden'",
        r#"plutil -replace EnvironmentVariables.API_KEY -string "hidden" a.plist"#,
        r#"{"command":"plutil -replace Env.API_KEY -string \"hidden\" a.plist"}"#,
    ] {
        assert_eq!(secrets(text), ["hidden"], "{text}");
    }
    for text in [
        "defaults write com.example.app theme -string dark",
        "defaults write com.example.app apiKey -string \"$API_KEY\"",
        "const shown = theme => 'dark'",
    ] {
        assert!(secrets(text).is_empty(), "{text}");
    }
}

#[test]
fn plist_printed_fields_keep_their_whole_value_until_a_sibling() {
    // On macOS, plutil -p prints quotes and newlines in strings literally.
    for value in [
        "\"sampleA\nsampleB\"",
        "\"sampleA,\nsampleB\"",
        "\"sampleA\",\nsampleB\"",
        "\"sampleA\"sampleB\"",
        "\"sampleA\"sampleB\n sampleB\"",
        "[\n    0 => \"sampleA\"\n    1 => \"sampleB\"\n  ]",
        "{\n    \"name\" => \"sampleA\"\n    \"hint\" => \"sampleB\"\n  }",
        "{length = 7, bytes = 0x73616d706c6541}",
    ] {
        let printed = format!("{{\n  \"API_KEY\" => {value}\n  \"theme\" => \"dark\"\n}}\n");
        for prefix in ["", "+", "-"] {
            let text = printed
                .lines()
                .map(|line| format!("{prefix}{line}\n"))
                .collect::<String>();
            let shown = mask(&text);
            for hidden in ["sampleA", "sampleB", "73616d706c6541"] {
                assert!(!shown.contains(hidden), "{shown}");
            }
            assert!(shown.contains("\"theme\" => \"dark\""), "{shown}");
            assert!(
                shown.lines().all(|line| line.starts_with(prefix)),
                "{shown}"
            );
        }
    }
    let printed = "  \"apiKey\" => \"one\ntwo\"\n  2 => \"second\"\n}\nDone";
    assert!(mask(printed).ends_with("  2 => \"second\"\n}\nDone"));
    assert_eq!(
        mask("\"apiKey\" => \"$TOKEN\"\n}"),
        "\"apiKey\" => \"$TOKEN\"\n}"
    );
}

#[test]
fn plist_arrows_need_quoted_keys_and_preserve_inline_neighbors() {
    for text in [
        r#"tokens.map(token => "word")"#,
        "const style = token => 'syntax-highlight'",
        r#"const mode = auth => "manual""#,
    ] {
        assert_eq!(mask(text), text);
    }
    for text in [
        r#"{ "apiKey" => "sampleA", "theme" => "dark" }"#,
        r#"{ "apiKey" => "sampleA" "theme" => "dark" }"#,
        "['api_key' => 'sampleA', 'theme' => 'dark']",
        r#""apiKey" => "sampleA", "theme" => "dark""#,
        r#"\"apiKey\" => \"sampleA\""#,
    ] {
        assert_eq!(secrets(text), ["sampleA"], "{text}");
    }
    for value in [
        r#"[0 => "sampleA", 1 => "sampleB"]"#,
        r#"{ "name" => "sampleA" }"#,
    ] {
        let text = format!(r#"{{ "apiKey" => {value}, "theme" => "dark" }}"#);
        let shown = mask(&text);
        assert!(
            !shown.contains("sample") && shown.contains("dark"),
            "{shown}"
        );
    }
}

#[test]
fn plist_writes_consume_escaped_adjacent_and_multiline_words() {
    for argument in [
        r#""sampleA\"sampleB""#,
        r#""sampleA\\sampleB""#,
        r"sampleA\ sampleB",
        r#"\"sampleA\ sampleB"#,
        r#"sampleA"sampleB"'sampleC'"#,
        r"'sampleA'\''sampleB'",
        r"'sampleA\'sampleB",
        "'sampleA\nsampleB'",
        "\"sampleA\nsampleB\"",
        r#""sampleA; & | sampleB""#,
    ] {
        for command in [
            "defaults write demo 'apiKey'",
            "plutil -replace Env.API_KEY",
        ] {
            let text = format!("{command} -string {argument} file.plist && echo done");
            let shown = mask(&text);
            assert!(!shown.contains("sample"), "{shown}");
            assert!(shown.ends_with(" file.plist && echo done"), "{shown}");
            assert_eq!(shown.lines().count(), text.lines().count());
        }
    }
}

#[test]
fn plist_writes_allow_implicit_strings_and_hide_every_collection_argument() {
    for command in [
        "defaults write demo apiKey sampleA",
        "defaults -currentHost write demo apiKey sampleA",
        r#"/usr/bin/defaults write "domain with spaces" "API_KEY" "sampleA sampleB""#,
        "defaults write demo password -array sampleA 'sampleB ; more'",
        "defaults write demo password -array-add sampleA sampleB",
        "defaults write demo password -dict name sampleA id sampleB",
        "defaults write demo password -dict-add name sampleA",
        "defaults write demo password -data 'sampleA' sampleB",
        "defaults write demo password -add sampleA sampleB",
        "defaults write demo password -array sampleA \\\n sampleB",
        "defaults write -app Demo apiKey 'sampleA sampleB'",
        "defaults write demo apiKey sampleA; defaults write demo apiKey sampleB",
    ] {
        for end in [
            "; echo done",
            " && echo done",
            " | echo done",
            "\necho done",
        ] {
            let shown = mask(&format!("{command}{end}"));
            assert!(!shown.contains("sample") && shown.ends_with(end), "{shown}");
        }
    }
    for text in [
        "defaults write demo theme light",
        "defaults write demo theme -array light dark",
        "defaults write demo apiKey \"$TOKEN\"",
        "defaults write demo apiKey -array $FIRST ${SECOND}",
        "plutil -replace Env.API_KEY -string \"$TOKEN\" settings.plist",
        "plutil -replace theme -string dark settings.plist",
        "defaults read demo apiKey",
    ] {
        assert_eq!(mask(text), text);
    }
    let command =
        r#"{"command":"plutil -replace Env.API_KEY -string \"sampleA sampleB\" a.plist"}"#;
    assert_eq!(secrets(command), ["sampleA sampleB"]);
    let text = "plutil -replace Env.API_KEY -data sampleA settings.plist";
    assert_eq!(secrets(text), ["sampleA"]);
    let text = "plutil -replace Env.password -integer 121212 settings.plist";
    assert_eq!(secrets(text), ["121212"]);
}

#[test]
fn plist_diff_masks_only_value_lines_on_the_sensitive_side() {
    let text = "-<key>API_KEY</key>\n-<string>sampleA\n+<key>theme</key>\n+<string>dark\n </string>\n <key>region</key><string>west</string>";
    assert_eq!(mask(text), text.replace("sampleA", super::MASK));
    let text = " <key>API_KEY</key>\n <string>sampleA\n-sampleB\n+sampleC\n sampleD</string>";
    assert_eq!(
        mask(text),
        format!(
            " <key>API_KEY</key>\n <string>{0}\n-{0}\n+{0}\n {0}</string>",
            super::MASK
        )
    );
    let text = "-  \"API_KEY\" => \"sampleA\n+  \"theme\" => \"dark\n   sampleB\"\n   \"region\" => \"west\"";
    let shown = mask(text);
    assert!(
        !shown.contains("sample") && shown.contains("+  \"theme\" => \"dark"),
        "{shown}"
    );
    assert!(shown.contains("\"region\" => \"west\""));
}

#[test]
fn plist_php_literals_leave_the_call_and_following_code_visible() {
    let text = "$r = post('/a', [\n    'api_key' => 'sampleA']);\n$x = 1;\necho $x;\nif ($x) {\n    run();\n}";
    assert_eq!(mask(text), text.replace("sampleA", super::MASK));
}

#[test]
fn plist_php_expressions_and_comments_stay_visible() {
    let text = "'password' => env('MAIL_PASSWORD'),\n\n// Timeout in seconds\n'password' => $value,\n'password' => 1234,\n'password' => $user->password(),";
    assert_eq!(mask(text), text);
}

#[test]
fn plist_ruby_literals_stop_before_call_and_hash_endings() {
    for text in [
        "  \"api_key\" => \"sampleA\")\nputs result\nfoo = bar",
        "opts = {\n  \"api_key\" => \"sampleA\"\n}.freeze\nputs result\nfoo = bar",
        "{\n  \"api_key\" => \"sampleA\"\n}.freeze\nputs result\nfoo = bar",
        "{\n  \"api_key\" => \"sampleA\",\n  # other settings\n  \"theme\" => \"dark\"\n}",
        "{\n  \"api_key\" => \"sampleA\",\n  # keep \"plain words\"\n  \"theme\" => \"dark\"\n}",
    ] {
        assert_eq!(mask(text), text.replace("sampleA", super::MASK));
    }
}

#[test]
fn plist_rust_match_arms_leave_enums_and_blocks_visible() {
    for text in [
        "\"password\" => Kind::Secret,",
        "match name {\n    \"password\" => {\n        log(\"attempt\");\n        Kind::Secret\n    }\n    _ => Kind::Text,\n}",
        "match name\n{\n    \"password\" => {\n        log(\"attempt\");\n        Kind::Secret\n    }\n}",
    ] {
        assert_eq!(mask(text), text);
    }
}

#[test]
fn plist_grep_output_stops_at_a_closed_string() {
    for text in [
        "  \"API_KEY\" => \"sampleA\"\nother output\nand more",
        "+  \"API_KEY\" => \"sampleA\"\n+another line\n plain text",
        "  \"API_KEY\" => \"sampleA\\\"suffix\"\nother output",
    ] {
        let expected = text
            .replace("sampleA\\\"suffix", super::MASK)
            .replace("sampleA", super::MASK);
        assert_eq!(mask(text), expected);
    }
    let cut = "  \"API_KEY\" => \"sampleA\nsampleB\"\n  \"theme\" => \"dark\"\nother output";
    assert_eq!(
        mask(cut),
        format!(
            "  \"API_KEY\" => {0}\n{0}\n  \"theme\" => \"dark\"\nother output",
            super::MASK
        )
    );
    let data = "  \"API_KEY\" => {length = 7, bytes = 0x73616d706c6541}\nother output";
    assert_eq!(
        mask(data),
        format!("  \"API_KEY\" => {}\nother output", super::MASK)
    );
}

#[test]
fn plist_code_collections_follow_brackets_and_keep_expressions() {
    for text in [
        "'api_key' => ['sampleA',\n$variable, 123, ['sampleA', env('REF')]\n], 'theme' => 'dark'\necho 'done';",
        "\"password\" => { \"name\" => \"sampleA\",\n    \"value\" => [\"sampleA\", 5] }.freeze\nputs \"done\"",
        "'api_key' => array('sampleA', 'sampleA'), 'theme' => 'dark'",
        "'api_key' => [']sampleA', 'sampleA'], 'other' => 'visible'",
        "'api_key' =>\n  [\n'sampleA',\n  ], 'other' => 'visible'",
        "'api_key' => ['sampleA', // keep 'note' and ]\n'sampleA'], 'other' => 'visible'",
        "'api_key' => [/* ] */ 'sampleA', # keep 'note'\n'sampleA'], 'other' => 'visible'",
        " 'api_key' => ['sampleA\n-sampleA\n+sampleA\n sampleA'], 'theme' => 'dark'",
    ] {
        let expected = text
            .replace("]sampleA", super::MASK)
            .replace("sampleA", super::MASK);
        assert_eq!(mask(text), expected);
    }
}

#[test]
fn plist_writes_inside_quotes_stop_at_the_outer_delimiter() {
    for text in [
        r#"{"command": "defaults write com.x apiKey sampleA", "description": "plain words", "n": "x"}"#,
        "sh -c 'defaults write com.x apiKey sampleA'; ls",
        r#"sh -c "defaults write com.x apiKey sampleA"; ls"#,
        r#"{"command":"plutil -replace Env.API_KEY -string sampleA","description":"plain words"}"#,
        r#"sh -c 'defaults write com.x password -array sampleA "sampleA"'; echo "done""#,
        r#"sh -c 'defaults write com.x apiKey sampleA'; sh -c 'defaults write com.y apiKey sampleA'; ls"#,
        r#"{"command": "defaults write com.x apiKey \"$TOKEN\"", "description": "plain words"}"#,
        // An apostrophe inside a word isn't a quotation mark.
        "It's easy: defaults write com.x apiKey 'sampleA' then ls",
        r#"It's easy: defaults write com.x apiKey "sampleA" then ls"#,
    ] {
        assert_eq!(mask(text), text.replace("sampleA", super::MASK));
    }
}

#[test]
fn plist_writes_keep_joined_quotes_in_the_argument() {
    for (text, argument) in [
        (
            r#"defaults write com.x apiKey sampleA"x y"; ls"#,
            r#"sampleA"x y""#,
        ),
        (
            r#"sh -c 'defaults write com.x apiKey sampleA"x y"'; ls"#,
            r#"sampleA"x y""#,
        ),
        (
            r#"{"command": "defaults write com.x apiKey sampleA\"x y\"", "description": "plain words"}"#,
            r#"sampleA\"x y\""#,
        ),
        (
            r#"plutil -replace Env.API_KEY -string sampleA"x y" f.plist"#,
            r#"sampleA"x y""#,
        ),
    ] {
        assert_eq!(mask(text), text.replace(argument, super::MASK));
    }
}

#[test]
fn a_sentence_can_mention_a_plist_write_before_it_shows_one() {
    for mention in [
        "Use defaults write like ",
        "使用defaults write 命令，例如 ",
        "使用defaults write 命令，例如",
        "defaults write ",
        "Use defaults write x password ",
        "Use defaults write (it's for settings), as in ",
        "使用defaults write \"名字\" \"",
    ] {
        let text = format!("{mention}defaults write com.demo password sampleA");
        let shown = mask(&text);
        assert!(!shown.contains("sampleA"), "{shown}");
    }
    // The name of the settings file is missing.
    assert_eq!(
        secrets("先运行defaults write password -string sampleA"),
        ["sampleA"]
    );
}

#[test]
fn a_plist_write_in_the_arguments_of_another_hides_its_value() {
    let long = "x ".repeat(1_000);
    for text in [
        "defaults write 'defaults write a pass sampleA' pass sampleB",
        "使用defaults write 'defaults write a pass sampleA' pass sampleB",
        "defaults write demo note 'defaults write a pass sampleA'",
        &format!("defaults write 'defaults write a pass sampleA {long}' pass sampleB"),
    ] {
        let shown = mask(text);
        assert!(!shown.contains("sample"), "{shown}");
    }
}

#[test]
fn plist_long_quoted_values_are_scanned_once() {
    let start = std::time::Instant::now();
    let many = r#""a"'b'\ "#.repeat(100_000);
    let text = format!("defaults write demo apiKey -string {many}sampleA; echo done");
    assert!(secrets(&text) == [format!("{many}sampleA")]);
    let printed = format!("  \"apiKey\" => \"{many}sampleB\"\n  \"theme\" => \"dark\"");
    let shown = mask(&printed);
    assert!(!shown.contains("sampleB") && shown.contains("dark"));
    let commands = "sh -c 'defaults write com.x apiKey sampleA'; ".repeat(12_000);
    assert!(mask(&commands) == commands.replace("sampleA", super::MASK));
    find(&r#"curl -u 'me:a -u "me:b -u me:c "#.repeat(40_000));
    // Each of these commands opens a quote that the later ones don't close.
    find(&r#"defaults write '"\'" "#.repeat(50_000));
    find(&r#"defaults write demo '"\'" "#.repeat(40_000));
    find(&"defaults write \\''\n".repeat(50_000));
    let items = format!(
        "'password' => [{}], 'mode' => 'visible'",
        "'sampleA', ".repeat(35_000)
    );
    assert!(mask(&items) == items.replace("sampleA", super::MASK));
    assert!(start.elapsed() < std::time::Duration::from_secs(20));
}

#[test]
fn prose_that_only_mentions_plist_tags_is_left_alone() {
    for text in [
        "Write the name in <key> and the value in <string>.",
        "<key>theme</key><string>dark</string>",
        "Authorization uses <key>",
        "if a <key && b > c",
    ] {
        assert!(secrets(text).is_empty(), "{text}");
    }
}

#[test]
fn deep_or_unfinished_plist_text_is_read_in_one_pass() {
    let deep = format!(
        "<key>theme</key>{}<string>hidden</string>{}<key>next</key><string>shown</string>",
        "<array>".repeat(100_000),
        "</array>".repeat(100_000)
    );
    assert_eq!(secrets(&deep), ["hidden"]);
    let start = std::time::Instant::now();
    for piece in [
        "<key ",
        "<key>",
        "<!--<key>",
        "<string><![CDATA[<key>",
        "<key>a</key>&",
    ] {
        find(&piece.repeat(200_000));
    }
    assert!(start.elapsed() < std::time::Duration::from_secs(20));
}
