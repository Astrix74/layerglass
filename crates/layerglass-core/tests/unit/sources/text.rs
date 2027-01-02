use super::*;

#[test]
fn a_key_folder_is_sensitive_however_its_name_is_cased() {
    // The default macOS volume usually ignores case, so these spellings can all point to the actual
    // .ssh and .gnupg directories.
    for path in [
        "/Users/you/.ssh/config",
        "/Users/you/.SSH/config",
        "/Users/you/.Ssh/known_hosts",
        "/Users/you/.GnuPG/pubring.kbx",
    ] {
        assert!(sensitive(Path::new(path)), "{path}");
    }
    // Treat a directory as ordinary when only its name's prefix matches.
    assert!(!sensitive(Path::new("/Users/you/.sshd/notes.md")));
    assert!(!sensitive(Path::new("/Users/you/ssh/notes.md")));
}

#[test]
fn the_host_of_an_address_ends_at_a_backslash() {
    // Under WHATWG URL rules, a backslash can act as a path separator. The actual host here is
    // a.com.
    assert_eq!(
        host_of_url("https://a.com\\@b.com").as_deref(),
        Some("a.com")
    );
    assert_eq!(
        host_of_url("https://user:secret@a.com\\x").as_deref(),
        Some("a.com")
    );
}

#[test]
fn review_diffs_preserve_ordinary_fields_and_mask_secret_values() {
    let path = Path::new("settings.json");
    assert!(!crate::sensitive(path));
    let text = br#"{"model":"example","api_key":"credential-value"}"#;
    let result = crate::masked_file(path, text).unwrap();
    assert!(result.contains("example"));
    assert!(result.contains(crate::redact::MASK));
    assert!(!result.contains("credential-value"));
}

#[test]
fn review_diffs_hide_whole_credential_files() {
    let path = Path::new("auth.json");
    assert!(crate::sensitive(path));
    assert_eq!(
        crate::masked_file(path, br#"{"other":"example"}"#).unwrap(),
        crate::redact::MASK
    );
}

#[test]
fn review_diffs_hide_invalid_json5() {
    assert_eq!(
        crate::masked_file(Path::new("openclaw.json5"), b"{other: 'example'").unwrap(),
        crate::redact::MASK
    );
}

#[test]
fn review_diffs_have_no_text_for_binary_files() {
    let path = Path::new("settings.plist");
    let value = ::plist::Value::Dictionary(
        [(
            "apiKey".to_owned(),
            ::plist::Value::String("credential-value".to_owned()),
        )]
        .into_iter()
        .collect(),
    );
    let mut bytes = Vec::new();
    value.to_writer_binary(&mut bytes).unwrap();
    assert!(crate::masked_file(path, &bytes).is_none());
    assert!(crate::masked_file(path, b"ordinary\0text").is_none());
    let mut xml = Vec::new();
    value.to_writer_xml(&mut xml).unwrap();
    let shown = crate::masked_file(path, &xml).unwrap();
    assert!(shown.contains("apiKey") && !shown.contains("credential-value"));
}
