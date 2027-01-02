//! Identifies apparent secrets that don't need masking, including variable references, Booleans,
//! numbers under count keys, file paths, ordinary URLs and arguments, and authentication schemes
//! followed only by references. Both line-based and structural JSON matches pass through these
//! checks first.

use std::ops::Range;

use super::patterns::{
    COUNT_WORDS, ENV_REF, EXPIRY_WORD, FILE_WORDS, LONG_PART, QUERY_KEY_NAMES, REFERENCE,
    SCHEME_WORDS, SECRET_NAME, SHORT_PART, SK_KEY,
};

/// Recognizes values that clearly aren't secrets. These include a reference on its own or
/// accompanied only by a path or authentication scheme, a path, a number, a switch word, or a URL
/// with no username or secret-like components. Defaults in references are checked as if written
/// directly.
pub(super) fn plainly_not_secret(value: &str) -> bool {
    // What remains after replacing references with their defaults and removing those without
    // defaults.
    let rest = without_references(value);
    is_only_a_reference(value, &rest)
        || is_path(&rest)
        || rest.parse::<f64>().is_ok()
        || is_switch_word(&rest)
        || is_plain_address(&rest)
}

/// Applies the same checks to the value following a sensitive argument name, using the name for
/// extra context. Exempts numbers only for count arguments and paths only for file arguments. `key`
/// is the argument name and `value` is the value that follows.
pub(super) fn plainly_not_a_secret_argument(key: &str, value: &str) -> bool {
    let rest = without_references(value);
    is_only_a_reference(value, &rest)
        || is_switch_word(&rest)
        || (is_path(&rest) && names_a_file(key))
        || (rest.parse::<f64>().is_ok() && is_count_key(key))
}

/// Replaces `${name:-default}` with its default, removes `$name` and `${name}`, then trims
/// whitespace from both ends.
pub(super) fn without_references(value: &str) -> String {
    let value = value.trim();
    let mut out = String::with_capacity(value.len());
    // The end of the previous reference.
    let mut last = 0;
    for caps in REFERENCE.captures_iter(value) {
        let Some(reference) = caps.whole() else {
            continue;
        };
        out.push_str(&value[last..reference.range.start]);
        out.push_str(caps.name("default").map_or("", |default| default.text));
        last = reference.range.end;
    }
    out.push_str(&value[last..]);
    out.trim().to_owned()
}

/// Checks whether removing references leaves nothing or the original value consists of an
/// authentication scheme and a bare reference (`Bearer ${TOKEN}`). A default that names an
/// authentication scheme still counts as a literal credential, as in `--password ${A:-basic}`.
pub(super) fn is_only_a_reference(value: &str, rest: &str) -> bool {
    rest.is_empty()
        || value
            .trim()
            .split_once(char::is_whitespace)
            .is_some_and(|(scheme, token)| {
                SCHEME_WORDS.contains(&scheme.to_lowercase().as_str())
                    && ENV_REF.is_match(token.trim())
            })
}

/// Recognizes `true`, `false`, `null`, `none`, and `None` as switch values.
pub(super) fn is_switch_word(value: &str) -> bool {
    matches!(value, "true" | "false" | "null" | "none" | "None")
}

/// Checks whether the argument name contains a word indicating a storage location, such as `file`
/// in `--token-file`.
pub(super) fn names_a_file(key: &str) -> bool {
    words_of(key)
        .iter()
        .any(|word| FILE_WORDS.contains(&word.as_str()))
}

/// Checks whether a string is long and contains digits or uppercase letters, making it look more
/// like a secret than a word.
pub(super) fn looks_like_a_key(part: &str) -> bool {
    part.len() >= LONG_PART
        && part
            .chars()
            .any(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
}

/// Checks for a path starting with `~/`, `./`, `../`, or `/`. Base64 secrets can also start with
/// `/`, so the check excludes values containing `=` or `+`. It also excludes a single component
/// that looks like a secret.
pub(super) fn is_path(value: &str) -> bool {
    // Strip the leading `~/`, `./`, `../`, or `/`. Without one of these prefixes, the value isn't a
    // path.
    let rest = ["~/", "./", "../", "/"]
        .iter()
        .find_map(|start| value.strip_prefix(start));
    // Require no `=` or `+` and either another `/` indicating multiple components or a single
    // component that doesn't look like a secret.
    rest.is_some_and(|rest| {
        !value.contains(['=', '+']) && (rest.contains('/') || !looks_like_a_key(rest))
    })
}

/// Checks for an ordinary URL starting with `http://` or `https://`, with no username (no `@`), no
/// path component resembling a secret, and only ordinary query parameters. URLs can contain secrets
/// in the query or in a path component, as webhook URLs do.
pub(super) fn is_plain_address(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    // Split the path from the query.
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    // Skip the first path component, which is the hostname (`skip(1)`).
    !rest.contains('@')
        && !path.split('/').skip(1).any(looks_like_a_key)
        && query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .all(is_plain_parameter)
}

/// Checks whether a `name=value` query parameter is ordinary. Neither name nor value may resemble a
/// secret, and the name mustn't indicate credentials, as `key` or `sig` would.
pub(super) fn is_plain_parameter(pair: &str) -> bool {
    let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
    !sensitive_parameter(name) && !looks_like_a_key(value)
}

/// Decodes URL percent escapes in a parameter name and checks both the original and decoded names.
fn sensitive_parameter(name: &str) -> bool {
    let sensitive = |name: &str| {
        SECRET_NAME.is_match(name) || QUERY_KEY_NAMES.contains(&name.to_ascii_lowercase().as_str())
    };
    if sensitive(name) {
        return true;
    }
    if !name.contains('%') {
        return false;
    }
    let mut bytes = name.bytes();
    let mut decoded = Vec::with_capacity(name.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let mut next = bytes.clone();
            if let (Some(a), Some(b)) = (next.next(), next.next())
                && let (Some(a), Some(b)) = ((a as char).to_digit(16), (b as char).to_digit(16))
            {
                decoded.push((a * 16 + b) as u8);
                bytes = next;
                continue;
            }
        }
        decoded.push(byte);
    }
    sensitive(&String::from_utf8_lossy(&decoded))
}

/// Checks ordinary links only for login credentials and sensitive query parameter names so long
/// documentation paths and version numbers can be shown as written.
pub(super) fn credential_url(value: &str) -> bool {
    let Some((scheme, address)) = value.trim().split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return false;
    }
    let address = address.split('#').next().unwrap_or_default();
    let (path, query) = address.split_once('?').unwrap_or((address, ""));
    path.split('/')
        .next()
        .and_then(|host| host.rsplit_once('@'))
        .is_some_and(|(login, _)| login.contains(':'))
        || query
            .split('&')
            .any(|pair| sensitive_parameter(pair.split('=').next().unwrap_or_default()))
}

/// Returns the API key in a match of [`SK_KEY`], or nothing if it's an ordinary word such as
/// `task-list-for-the-next-release`. A key can also follow the word, as in `task-sk-…`.
pub(super) fn sk_key(text: &str, found: Range<usize>) -> Option<Range<usize>> {
    if !ends_a_word(text, &found) {
        return Some(found);
    }
    let word = &text[found.clone()];
    let (at, _) = word
        .match_indices("sk-")
        .skip(1)
        .find(|&(at, _)| !word.as_bytes()[at - 1].is_ascii_alphabetic())?;
    SK_KEY
        .is_match(&word[at..])
        .then_some(found.start + at..found.end)
}

/// Checks whether the `sk-` at the start of a match ends an ordinary word. The character before it
/// must be a letter that isn't part of an escape like `\n`. The parts between dashes and
/// underscores must be words or numbers, except for a few characters such as `v2` or `api03`. In a
/// key, the other parts add up.
fn ends_a_word(text: &str, found: &Range<usize>) -> bool {
    let ordinary = |part: &&str| {
        part.len() < LONG_PART
            && (part.bytes().all(|b| b.is_ascii_digit())
                || part.bytes().all(|b| b.is_ascii_uppercase())
                || part.bytes().skip(1).all(|b| b.is_ascii_lowercase()))
    };
    let parts = text[found.clone()].split(['-', '_']).skip(1);
    let others = parts.filter(|part| !ordinary(part));
    let mut before = text[..found.start].bytes().rev();
    before.next().is_some_and(|b| b.is_ascii_alphabetic())
        && before.next() != Some(b'\\')
        && others.map(str::len).sum::<usize>() < SHORT_PART
}

/// Looks past the first character for signs of encoding uncommon in ordinary words, including
/// uppercase letters, digits, and the base64 symbols `+`, `/`, and `=`.
pub(super) fn looks_encoded(word: &str) -> bool {
    word.chars()
        .skip(1)
        .any(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '+' | '/' | '='))
}

/// Uses whole words in the key name to decide whether a number is a count. Neither `admin_password`
/// nor `ACCOUNT_TOKEN` qualifies despite containing "min" and "count" respectively. Words starting
/// with `expir` also qualify because they indicate expiration times.
pub(super) fn is_count_key(key: &str) -> bool {
    words_of(key)
        .iter()
        .any(|w| COUNT_WORDS.contains(&w.as_str()) || w.starts_with(EXPIRY_WORD))
}

/// Splits a key name into lowercase words. `maxTokens`, `max_tokens`, and `MAX_TOKENS` all yield
/// `max` and `tokens`. Splits at nonalphanumeric characters and between a lowercase letter and a
/// following uppercase letter. Empty words don't affect comparisons.
pub(super) fn words_of(key: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    // Whether the previous character was a lowercase letter.
    let mut last_lower = false;
    for c in key.chars() {
        // Start a new word at a separator.
        if !c.is_ascii_alphanumeric() {
            last_lower = false;
            words.push(String::new());
            continue;
        }
        // Start a new word when an uppercase letter follows a lowercase one, as with `T` in
        // `maxTokens`.
        if c.is_ascii_uppercase() && last_lower {
            words.push(String::new());
        }
        last_lower = c.is_ascii_lowercase();
        // Append to the last word, starting one if necessary.
        match words.last_mut() {
            Some(word) => word.push(c.to_ascii_lowercase()),
            None => words.push(c.to_ascii_lowercase().to_string()),
        }
    }
    words
}

/// Recognizes values that aren't secrets even under a sensitive key. These include empty values,
/// bare variable references, `true`, `false`, `null`, `none`, `None`, `~`, and numbers when the key
/// indicates a count. `key` is the key name and `value` is its value.
pub(super) fn harmless(key: &str, value: &str) -> bool {
    SecretKey::new(key).harmless(value)
}

/// Rules for a sensitive field. Only values consistent with the current field's meaning qualify for
/// an exemption.
#[derive(Clone, Copy)]
pub(super) struct SecretKey {
    /// Whether the field name indicates a count and therefore allows numbers to appear unmasked.
    count: bool,
    /// Whether this field is `auth` or inherits its exemption for authentication methods.
    auth: bool,
    /// The field name ends in `env var`, as in `bearer_token_env_var`, and its value names an
    /// environment variable.
    variable: bool,
}

impl SecretKey {
    /// Classifies the value by the name of the field that directly contains it.
    pub(super) fn new(name: &str) -> Self {
        Self {
            count: is_count_key(name),
            auth: name == "auth",
            variable: words_of(name).ends_with(&["env".to_owned(), "var".to_owned()]),
        }
    }

    /// Carries the authentication method exemption through ordinary configuration layers. Passes
    /// the count exemption only to count members. Arrays inherit no field exemptions.
    pub(super) fn child(self, name: &str) -> Self {
        Self {
            count: self.count && is_count_key(name),
            auth: self.auth && !name.is_empty() && !SECRET_NAME.is_match(name),
            variable: false,
        }
    }

    /// Checks for a `mode` or `type` under `auth`, as in `mode: "token"`. Method names may contain
    /// lowercase ASCII letters, hyphens, and underscores.
    pub(super) fn is_method(self, name: &str, value: &str) -> bool {
        self.auth
            && matches!(name, "mode" | "type")
            && value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || matches!(b, b'-' | b'_'))
    }

    /// Checks whether the value can stay visible as an empty value, a reference, a switch, a count,
    /// or an environment variable name.
    pub(super) fn harmless(self, value: &str) -> bool {
        // A value in prose may be wrapped in backticks. The closing backtick belongs to the
        // surrounding formatting.
        let value = value.trim().trim_end_matches('`');
        value.is_empty()
            || ENV_REF.is_match(value)
            || matches!(value, "true" | "false" | "null" | "none" | "None" | "~")
            || (self.count && value.parse::<f64>().is_ok())
            || (self.variable && is_variable_name(value))
    }
}

/// Requires an uppercase ASCII letter first, then uppercase ASCII letters, digits, or underscores.
/// Rejects names with digits but no underscore because they may be secrets entered by mistake.
fn is_variable_name(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_uppercase())
        && value
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && (value.contains('_') || !value.bytes().any(|b| b.is_ascii_digit()))
}
