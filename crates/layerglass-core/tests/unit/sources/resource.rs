#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::fs;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::*;
use crate::model::FileState;
use crate::sources::preferences::{MAX_ENCODED_BYTES, NoPreferences};
use crate::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope};

struct Files {
    folder: tempfile::TempDir,
    _scope: ReadScope,
}

impl Files {
    fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
            _scope: ReadScope::new(Some(vec![MountedVolume {
                path: b"/".to_vec(),
                flags: LOCAL_VOLUME_FLAG,
            }])),
        }
    }

    fn read(&self, bytes: &[u8]) -> text::Read {
        let path = self.folder.path().join("settings.plist");
        fs::write(&path, bytes).unwrap();
        Source::Plist(path).read(&NoPreferences)
    }
}

fn preference(encoded: String) -> text::Read {
    Source::read_preference(Some(PreferenceValue {
        value: Some(encoded),
        forced: false,
    }))
}

#[test]
fn malformed_plists_and_non_dictionary_roots_provide_no_content() {
    let files = Files::new();
    for bytes in [
        b"not a plist".as_slice(),
        b"bplist00broken".as_slice(),
        b"<plist><dict><key>unfinished</key></dict></plist>".as_slice(),
        b"<plist><array><string>value</string></array></plist>".as_slice(),
        b"<plist><dict><key>number</key><real>NaN</real></dict></plist>".as_slice(),
    ] {
        let read = files.read(bytes);
        assert_eq!(read.state, FileState::InvalidPlist);
        assert!(read.text.is_empty());
    }
}

#[test]
fn plist_key_order_and_formatting_do_not_change_the_decoded_revision_input() {
    let files = Files::new();
    let a = files
        .read(b"<plist><dict><key>z</key><integer>1</integer><key>a</key><true/></dict></plist>");
    let b = files.read(
        b"<plist>\n<dict>\n<key>a</key><true/>\n<key>z</key><integer>1</integer>\n</dict></plist>",
    );
    assert_eq!(a.state, FileState::Text);
    assert_eq!(a.text, b.text);
    assert_eq!(a.text, "{\n  \"a\": true,\n  \"z\": 1\n}");
}

#[test]
fn plist_raw_bytes_decoded_text_and_repeated_references_are_bounded() {
    let files = Files::new();
    let raw = files.read(&vec![
        b' ';
        crate::fs::read_scope::MAX_FILE_BYTES as usize + 1
    ]);
    assert_eq!(raw.state, FileState::TooLarge);
    assert!(raw.text.is_empty());

    // The original newlines fit within the file size limit, but escaping them for JSON exceeds it.
    let xml = format!(
        "<plist><dict><key>text</key><string>{}</string></dict></plist>",
        "\n".repeat(crate::fs::read_scope::MAX_FILE_BYTES as usize / 2)
    );
    let expanded = files.read(xml.as_bytes());
    assert_eq!(expanded.state, FileState::TooLarge);
    assert!(expanded.text.is_empty());

    // A binary plist reuses one string object. The full parsed tree must still count every
    // reference.
    let repeated = ::plist::Value::Dictionary(
        [(
            "values".to_owned(),
            ::plist::Value::Array(vec![::plist::Value::String("x".repeat(8192)); 1024]),
        )]
        .into_iter()
        .collect(),
    );
    let mut bytes = Vec::new();
    repeated.to_writer_binary(&mut bytes).unwrap();
    assert!(bytes.len() < crate::fs::read_scope::MAX_FILE_BYTES as usize);
    let repeated = files.read(&bytes);
    assert_eq!(repeated.state, FileState::TooLarge);
    assert!(repeated.text.is_empty());
}

#[test]
fn plist_nesting_is_read_up_to_the_limit_and_reported_as_too_large_beyond_it() {
    let files = Files::new();
    let dictionaries = |count: usize| {
        format!(
            "<plist>{}<string>end</string>{}</plist>",
            "<dict><key>nested</key>".repeat(count),
            "</dict>".repeat(count)
        )
    };
    let arrays = |count: usize| {
        format!(
            "<plist><dict><key>nested</key>{}<string>end</string>{}</dict></plist>",
            "<array>".repeat(count),
            "</array>".repeat(count)
        )
    };
    let empty = |count: usize| {
        format!(
            "<plist>{}<dict/>{}</plist>",
            "<dict><key>nested</key>".repeat(count - 1),
            "</dict>".repeat(count - 1)
        )
    };
    for plist in [dictionaries(100), arrays(99), empty(100)] {
        assert_eq!(files.read(plist.as_bytes()).state, FileState::Text);
    }
    // The parser also rejects nesting at 128 levels or more. The result should still identify a
    // size limit violation, not a syntax error.
    for plist in [
        dictionaries(101),
        arrays(100),
        empty(101),
        dictionaries(258),
        arrays(258),
    ] {
        let read = files.read(plist.as_bytes());
        assert_eq!(read.state, FileState::TooLarge);
        assert!(read.text.is_empty());
    }
}

#[test]
fn preferences_require_canonical_base64_and_utf8() {
    for encoded in [
        "YQ", "YQ=", "YQ===", "YR==", "YQ==\n", "Y Q==", "YQ-_", "/w==",
    ] {
        let read = preference(encoded.to_owned());
        assert_eq!(read.state, FileState::InvalidPreference, "{encoded}");
        assert!(read.text.is_empty());
    }
    let read = preference(STANDARD.encode("name = 'temporary'\r\n"));
    assert_eq!(read.state, FileState::Text);
    assert_eq!(read.text, "name = 'temporary'\n");
}

#[test]
fn preferences_bound_both_encoded_and_decoded_lengths() {
    let encoded = preference("a".repeat(MAX_ENCODED_BYTES + 1));
    assert_eq!(encoded.state, FileState::TooLarge);
    assert!(encoded.text.is_empty());
    // The limit and one byte over it have the same Base64 length. Check the decoded size
    // separately.
    let over = STANDARD.encode(vec![
        b'a';
        crate::fs::read_scope::MAX_FILE_BYTES as usize + 1
    ]);
    assert_eq!(over.len(), MAX_ENCODED_BYTES);
    let decoded = preference(over);
    assert_eq!(decoded.state, FileState::TooLarge);
    assert!(decoded.text.is_empty());
    let exact =
        preference(STANDARD.encode(vec![b'a'; crate::fs::read_scope::MAX_FILE_BYTES as usize]));
    assert_eq!(exact.state, FileState::Text);
    assert_eq!(
        exact.text.len(),
        crate::fs::read_scope::MAX_FILE_BYTES as usize
    );
}

#[cfg(unix)]
#[test]
fn plist_and_metadata_sources_keep_credential_and_mount_checks() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;

    let files = Files::new();
    let credential = files.folder.path().join("auth.json");
    fs::write(&credential, b"<plist><dict/></plist>").unwrap();
    let linked = files.folder.path().join("settings.plist");
    symlink(&credential, &linked).unwrap();
    for source in [
        Source::Plist(linked.clone()),
        Source::Disk {
            path: linked,
            policy: ReadPolicy::Metadata,
        },
    ] {
        let read = source.read(&NoPreferences);
        assert_eq!(read.state, FileState::Sensitive);
        assert_eq!(read.bytes, 0);
        assert!(read.text.is_empty());
    }

    let remote = files.folder.path().canonicalize().unwrap().join("remote");
    fs::create_dir_all(&remote).unwrap();
    let path = remote.join("settings.plist");
    fs::write(&path, b"<plist><dict/></plist>").unwrap();
    let _scope = ReadScope::new(Some(vec![
        MountedVolume {
            path: b"/".to_vec(),
            flags: LOCAL_VOLUME_FLAG,
        },
        MountedVolume {
            path: remote.as_os_str().as_bytes().to_vec(),
            flags: 0,
        },
    ]));
    for source in [
        Source::Plist(path.clone()),
        Source::Disk {
            path,
            policy: ReadPolicy::Metadata,
        },
    ] {
        let read = source.read(&NoPreferences);
        assert_eq!(read.state, FileState::Unreadable);
        assert_eq!(read.bytes, 0);
        assert!(read.text.is_empty());
    }
}
