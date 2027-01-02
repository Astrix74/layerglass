//! Reads regular local files, checks their format, and prepares text for display and search.
//! Configuration scans use `read` to parse entire files within budget. For program identification
//! and record indexing, `read_start` reads just the beginning. When a user opens a large registered
//! text file, `file_page` reads requested sections against the snapshot version up to the end of
//! the file. Ordinary references undergo credential path checks. Native login files have a
//! dedicated snapshot entry point and are masked by default.

use std::ops::Range;
use std::path::Path;

use crate::format::position::count;
use crate::model::Lang;

/// Shared file checks, bounded byte reads, and text conversion.
mod file;
/// Reads fixed byte ranges and verifies the version on disk after the user opens a file.
mod page;
/// Masking context shared across pages of large text files. Stores no file content.
mod plain_pages;
#[cfg(unix)]
pub(crate) use file::read_child;
pub(crate) use file::{
    FileStamp, Read, bytes, first_line, metadata_only, opened, preview_member, read, read_member,
    read_start, read_stream, stamp, starts_binary,
};
pub(crate) use page::{file_page, private_metadata};
pub(crate) use plain_pages::PlainPrefix;

/// Checks whether a resource entry is in a `memory`, `sessions`, or `credentials` subdirectory.
/// Checks only the relative path below the resource root because the skill itself and outer
/// directories may have these names.
pub(crate) fn private_resource(relative: &Path) -> bool {
    relative.components().any(|part| {
        part.as_os_str().to_str().is_some_and(|name| {
            ["memory", "sessions", "credentials"]
                .iter()
                .any(|reserved| name.eq_ignore_ascii_case(reserved))
        })
    })
}

/// Checks whether a path resembles a credential store. Recognizes SSH, GnuPG, private keys,
/// authentication files, and environment files regardless of filename case. Reads check the entry
/// and real paths separately. The detail interface independently verifies specially registered
/// native login files.
pub fn sensitive(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    // Check every path component for `.ssh` or `.gnupg` regardless of case. The default macOS file
    // system is case-insensitive, so `~/.SSH/config` opens `~/.ssh/config`. Resolving symbolic
    // links preserves each component's spelling instead of using the case on disk.
    let in_folder = path.components().any(|c| {
        c.as_os_str()
            .to_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(".ssh") || s.eq_ignore_ascii_case(".gnupg"))
    });
    // Private keys include `id_rsa` and `id_ed25519`. Exclude public keys ending in `.pub`.
    let key_file = name.starts_with("id_") && !name.ends_with(".pub");
    // Identify certificates, private keys, and keychains by extension.
    let by_type = [".pem", ".key", ".p12", ".pfx", ".keychain", ".keychain-db"]
        .iter()
        .any(|ext| name.ends_with(ext));
    // Identify common credential files by name.
    let by_name = matches!(
        name.as_str(),
        ".netrc"
            | ".git-credentials"
            | ".pgpass"
            | ".credentials.json"
            | "credentials"
            | "auth.json"
    );
    // Match environment files such as `.env`, `.env.local`, and `production.env`.
    let env_file = name == ".env" || name.starts_with(".env.") || name.ends_with(".env");
    in_folder || key_file || by_type || by_name || env_file
}

/// Diffs show only UTF-8 text without null bytes.
fn file_text(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    (!text.contains('\0')).then_some(text)
}

/// Finds secrets across the entire file. Credential files and damaged JSON5 must be masked in full.
fn file_secrets(path: &Path, text: &str) -> Option<Vec<Range<usize>>> {
    let lang = lang(path);
    let (parsed, secrets) = super::parse(lang, text);
    if sensitive(path) || (lang == Lang::Json5 && matches!(parsed, Some(Err(_)))) {
        return None;
    }
    Some(secrets)
}

/// Masks secrets in an added or deleted file. Returns no result for binary files.
pub fn masked_file(path: &Path, bytes: &[u8]) -> Option<String> {
    let text = file_text(bytes)?;
    Some(match file_secrets(path, text) {
        Some(secrets) => super::Masker::new(text, &secrets).masked(0..text.len()),
        None => crate::redact::MASK.to_owned(),
    })
}

/// Aligns identical byte ranges using a diff of the original files. If either file reveals a
/// secret, masks it in both files. Returns no result for binary files.
pub fn masked_file_pair(
    path: &Path,
    before: &[u8],
    after: &[u8],
    align: impl FnOnce(&str, &str) -> Vec<(Range<usize>, Range<usize>)>,
) -> Option<(String, String)> {
    let (before, after) = (file_text(before)?, file_text(after)?);
    let (Some(mut old), Some(mut new)) = (file_secrets(path, before), file_secrets(path, after))
    else {
        return Some((
            crate::redact::MASK.to_owned(),
            crate::redact::MASK.to_owned(),
        ));
    };
    if !old.is_empty() || !new.is_empty() {
        let aligned = align(before, after);
        let from_old = shared(&old, aligned.iter().map(|(a, b)| (a, b)));
        let from_new = shared(&new, aligned.iter().map(|(a, b)| (b, a)));
        old.extend(from_new);
        new.extend(from_old);
    }
    let render = |text: &str, ranges| {
        super::Masker::new(text, &crate::redact::merge(ranges)).masked(0..text.len())
    };
    Some((render(before, old), render(after, new)))
}

/// Both sets of ranges follow source order. Maps only values entirely within identical text to
/// avoid masking a few coincidentally matching characters at the end of a new value.
fn shared<'a>(
    secrets: &[Range<usize>],
    aligned: impl Iterator<Item = (&'a Range<usize>, &'a Range<usize>)>,
) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut secrets = secrets.iter().peekable();
    for (here, there) in aligned {
        while let Some(secret) = secrets.next_if(|s| s.start < here.end) {
            if here.start <= secret.start && secret.end <= here.end {
                let start = there.start + (secret.start - here.start);
                out.push(start..start + secret.len());
            }
        }
    }
    out
}

/// Indicates whether the command or its arguments mention a credential file.
pub(crate) fn names_sensitive(command: &str) -> bool {
    sensitive_names(command).next().is_some()
}

/// Finds credential files named in commands or arguments. Names may appear in quotes, parentheses,
/// command substitutions, wildcard patterns, or forms such as `HEAD:.env`. In code, `process.env`
/// and `import.meta.env` refer to environment variables rather than files.
pub(crate) fn sensitive_names(command: &str) -> impl Iterator<Item = &str> {
    command
        .split(|c: char| c.is_whitespace() || "'\"`|&;<>=()[]{}$,:@*?\\".contains(c))
        .filter(|word| !word.is_empty() && sensitive(Path::new(word)))
        .filter(|word| !["process.env", "import.meta.env"].contains(&word.trim_start_matches('.')))
}

/// Returns editor text with one displayed line per source line. Removes the final newline to avoid
/// an extra blank line.
pub(crate) fn shown(text: &str) -> &str {
    text.strip_suffix('\n').unwrap_or(text)
}

/// Counts lines without counting a final newline as an extra line.
pub(crate) fn line_count(text: &str) -> u32 {
    count(text.lines().count())
}

/// Determines the file language from its extension regardless of case. The core uses it to decide
/// whether to parse JSON or TOML, and the interface uses it to display the file. Files ending in
/// `.jsonc` allow comments and trailing commas. Unknown extensions default to plain text.
pub(crate) fn lang(path: &Path) -> Lang {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" | "mdc" => Lang::Markdown,
        "json" => Lang::Json,
        "jsonc" => Lang::Jsonc,
        "json5" => Lang::Json5,
        "toml" => Lang::Toml,
        "yaml" | "yml" => Lang::Yaml,
        "sh" | "bash" | "zsh" => Lang::Shell,
        "js" | "mjs" | "cjs" | "ts" | "mts" => Lang::Javascript,
        "py" => Lang::Python,
        _ => Lang::Text,
    }
}
/// Extracts a lowercase hostname, removing the scheme, username, password, port, path, and any IPv6
/// brackets. Returns `None` if there's no hostname. Providers show only this name, for example when
/// `ANTHROPIC_BASE_URL` is set. Checks the original text for credentials before converting to
/// lowercase.
pub(crate) fn host_of_url(url: &str) -> Option<String> {
    // Strip the scheme prefix `scheme://`. Without a scheme, use the entire string.
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, r)| r);
    // The authority ends at the first `/`, `?`, or `#`. Count backslashes too. Under WHATWG URL
    // rules, clients treat `\` as `/`, so `https://a.com\@b.com` connects to `a.com`. Showing
    // `b.com` would be misleading.
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    // The username and password precede the last `@`.
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = match host.strip_prefix('[') {
        // For IPv6 addresses such as `[::1]:8080`, take the text inside the brackets.
        Some(v6) => v6.split_once(']').map_or(v6, |(h, _)| h),
        // Strip the port suffix `:port`.
        None => host.split(':').next().unwrap_or(host),
    };
    (!host.is_empty()
        && !host.chars().any(char::is_whitespace)
        && crate::redact::secrets(host, None, false).is_empty())
    .then(|| host.to_ascii_lowercase())
}

#[cfg(test)]
#[path = "../../tests/unit/sources/text.rs"]
mod tests;

/// Paged reads rely only on explicit offsets. Each page holds its own file handle.
fn read_at(file: &std::fs::File, bytes: &mut [u8], offset: u64) -> std::io::Result<usize> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_at(file, bytes, offset)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::FileExt::seek_read(file, bytes, offset)
    }
}
