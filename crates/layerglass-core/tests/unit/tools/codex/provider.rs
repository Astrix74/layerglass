use super::*;

#[test]
fn base64url_decodes_with_or_without_padding() {
    assert_eq!(from_base64url("aGk").as_deref(), Some(&b"hi"[..]));
    assert_eq!(from_base64url("aGk=").as_deref(), Some(&b"hi"[..]));
    assert_eq!(from_base64url("a*b"), None);
}

#[test]
fn only_the_middle_of_a_login_token_is_decoded() {
    let login = |token: &str| {
        claims(&json::parse(&format!(r#"{{"tokens":{{"id_token":"{token}"}}}}"#)).unwrap())
    };
    // {"https://api.openai.com/auth":{"chatgpt_plan_type":"plus"}}
    let token =
        "x.eyJodHRwczovL2FwaS5vcGVuYWkuY29tL2F1dGgiOnsiY2hhdGdwdF9wbGFuX3R5cGUiOiJwbHVzIn19.y";
    assert_eq!(
        plan_name(&login(token).unwrap()).as_deref(),
        Some("ChatGPT Plus")
    );
    assert!(login("not a token").is_none());
}

#[test]
fn plans_use_the_names_codex_shows_and_unknown_ones_stay_out() {
    let plan = |value: &str| {
        plan_name(
            &json::parse(&format!(
                r#"{{"{AUTH_CLAIMS}":{{"{PLAN_CLAIM}":"{value}"}}}}"#
            ))
            .unwrap(),
        )
    };
    assert_eq!(plan("prolite").as_deref(), Some("ChatGPT Pro"));
    assert_eq!(plan("pro").as_deref(), Some("ChatGPT Pro (More)"));
    assert_eq!(plan("ent26").as_deref(), Some("ChatGPT Enterprise"));
    assert_eq!(plan("future_plan"), None);
}

#[test]
fn an_email_may_sit_in_the_profile_and_other_text_is_not_an_account() {
    let read = |claims: &str| email(&json::parse(claims).unwrap());
    assert_eq!(
        read(r#"{"email":"me@example.com"}"#).as_deref(),
        Some("me@example.com")
    );
    assert_eq!(
        read(r#"{"https://api.openai.com/profile":{"email":"me@example.com"}}"#).as_deref(),
        Some("me@example.com")
    );
    for text in ["", "me", "me@host", "@example.com", "a@b@c.d", "a b@c.d"] {
        assert_eq!(read(&format!(r#"{{"email":"{text}"}}"#)), None, "{text}");
    }
}
