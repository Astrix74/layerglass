//! Regular expressions and word lists that help `redact/mod.rs` identify secrets in text and locate
//! the ranges to mask. Patterns match one line at a time. The `key` group marks the field name and
//! `value` marks the value to mask.
//!
//! Word boundaries are ASCII, written `(?-u:\b)`. With a Unicode boundary, the fast engine gives up
//! at the first character outside ASCII, and a search through Chinese text takes hundreds of times
//! longer. See `unicode_word_boundary` in
//! <https://docs.rs/regex-automata/latest/regex_automata/hybrid/dfa/struct.Config.html>.

use std::sync::LazyLock;

use super::pattern::{Pattern, Patterns};

/// A key name that suggests a secret. Several patterns below use it. Any of the following forms
/// qualifies.
///
/// - The name contains `token`, `secret`, `password`, `passwd`, `passphrase`, `apikey`,
///   `privatekey`, `accesskey` (the last three allow `_` or `-` between words), `credential`,
///   `authorization`, or `cookie`, ignoring case, or it contains uppercase `_HEADERS`. Other key
///   characters (letters, digits, `_`, `.`, `-`) can appear on either side.
/// - The name ends in `_`, `.`, or `-` followed by `pwd` or `pass`, as in `MYSQL_PWD` or `db_pass`.
/// - The name ends in uppercase `_KEY`, as in `AZURE_OPENAI_KEY` or `GEMINI_KEY`. Providers use
///   these names for environment variables that hold secrets. Lowercase names like `env_key` and
///   `sort_key` identify configuration items whose values aren't secrets, so they don't qualify.
/// - The name is exactly lowercase `pass` or `auth`, or `client-key-data` in certificate
///   configuration.
///
/// Variables that hold request headers often end in `_HEADERS`, as in `ANTHROPIC_CUSTOM_HEADERS`
/// and `OTEL_EXPORTER_OTLP_HEADERS`. Any header can carry credentials regardless of its name. The
/// suffixes `pwd` and `pass` count only as whole words at the end. `PWD` alone means the current
/// directory, and many words contain "pass", including `compass` and `bypass`.
pub(super) const SECRET_KEY: &str = r"(?:[A-Za-z0-9_.-]*(?:(?i:token|secret|password|passwd|passphrase|api[_-]?key|private[_-]?key|access[_-]?key|credential|authorization|cookie)|_HEADERS)[A-Za-z0-9_.-]*|[A-Za-z0-9_.-]*[_.-](?i:pwd|pass)|[A-Za-z0-9_.-]*_KEY|pass|auth|client-key-data)";
/// A key must start a line or follow a character that can't occur in a key name. Since `regex`
/// doesn't support lookbehind, the match includes that character. Only the `value` group is masked,
/// so the extra character doesn't affect masking.
pub(super) const BEFORE: &str = r"(?:^|[^A-Za-z0-9_.-])";

/// Matches a key followed by a double-quoted value, as in `"OPENAI_API_KEY": "abc-123"` or
/// `password = "abc"`. The key may be quoted. A `:` or `=` separates the key and value, with
/// optional spaces or tabs on either side. The value allows any character except `"`, a backslash,
/// or a newline. It also allows a backslash followed by any character as an escape, so `\"` stays
/// in the value. A closing `"` is required.
pub(super) static QUOTED: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(&quoted_source()));
/// The pattern for [`QUOTED`], also used by [`FIND_SET`].
fn quoted_source() -> String {
    format!(
        r#"(?m){BEFORE}["']?(?P<key>{SECRET_KEY})["']?[ \t]*[:=][ \t]*"(?P<value>(?:[^"\\\n]|\\.)*)""#
    )
}
/// Matches a key followed by a single-quoted value, as in `bearer_token = 'xyz'`. The value allows
/// any character except `'` or a newline. In YAML, `''` represents an escaped single quote and
/// stays in the value. A closing `'` is required.
pub(super) static SINGLE_QUOTED: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(&single_quoted_source()));
/// The pattern for [`SINGLE_QUOTED`], also used by [`FIND_SET`].
fn single_quoted_source() -> String {
    format!(
        r#"(?m){BEFORE}["']?(?P<key>{SECRET_KEY})["']?[ \t]*[:=][ \t]*'(?P<value>(?:[^'\n]|'')*)'"#
    )
}
/// Matches a key and the quote that opens its value inside a JSON or TOML string, as in the command
/// recorded in the permission rule `"Bash(env API_KEY=\"abc\" x)"`. The key may have quotes too
/// (`\"password\"`). JSON in such a string has three backslashes before its quotes, and each
/// further level has more. The `slashes` group holds the ones before the value, and
/// `escaped_value` in `mod.rs` finds where the value ends.
pub(super) static ESCAPED_QUOTED: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(&escaped_quoted_source()));
/// The pattern for [`ESCAPED_QUOTED`], also used by [`FIND_SET`].
fn escaped_quoted_source() -> String {
    format!(r#"(?m){BEFORE}(?P<key>{SECRET_KEY})(?:\\*["'])?[ \t]*[:=][ \t]*(?P<slashes>\\+)""#)
}
/// Matches a truncated single-quoted value in a string such as `"Bash(env API_KEY='ab:*)"`. The
/// value starts after `'`, contains no quotes, and ends just before the closing `"` or the end of
/// the line. [`SINGLE_QUOTED`] handles values with a closing single quote.
pub(super) static CUT_SINGLE_QUOTED: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(&cut_single_quoted_source()));
/// The pattern for [`CUT_SINGLE_QUOTED`], also used by [`FIND_SET`].
fn cut_single_quoted_source() -> String {
    format!(r#"(?m){BEFORE}(?P<key>{SECRET_KEY})[ \t]*[:=][ \t]*'(?P<value>[^'"\n]*)(?:"|$)"#)
}
/// Matches an unquoted value up to whitespace or punctuation that can't belong to it. Paired
/// parentheses and commas immediately followed by more content are exceptions. The key can still be
/// quoted, as in the JSON number `"password": 12345678`. An authentication scheme and its token
/// (`Bearer xyz`) count as one value so the header counts as one secret. The value follows these
/// rules.
///
/// - An optional prefix consists of `bearer`, `basic`, `token`, or `digest` in any case followed by
///   spaces or tabs.
/// - The first character can be a backslash followed by a character other than a double quote or
///   whitespace. Otherwise it must be a character other than whitespace, quotes, backticks, `#`,
///   `,`, `;`, parentheses, brackets, braces, angle brackets, or backslashes.
/// - Subsequent characters exclude whitespace, quotes, `,`, `;`, parentheses, brackets, braces, and
///   angle brackets. They can include `#`, backticks, and backslashes. The pattern also accepts
///   paired parentheses enclosing no whitespace, quotes, or parentheses, as in `ab(cd)ef`, or a
///   comma followed by a value character, as in `abc,def`.
///
/// This also covers arguments with an equals sign like `--password=abc`. Key names allow `-`, so
/// the key is `--password`.
pub(super) static BARE: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(&bare_source()));
/// The pattern for [`BARE`], also used by [`FIND_SET`].
fn bare_source() -> String {
    format!(
        r#"(?m){BEFORE}(?P<key>{SECRET_KEY})["']?[ \t]*[:=][ \t]*(?P<value>(?:(?i:bearer|basic|token|digest)[ \t]+)?(?:\\[^"\s]|[^\s"'`#,;{{}}\[\]()<>\\])(?:[^\s"',;{{}}\[\]()<>]|\([^\s"'()]*\)|,[^\s"',;{{}}\[\]()<>])*)"#
    )
}
/// Matches a YAML-style key at the start of a line. The value can contain spaces and extend to the
/// end of the line. The line may start with indentation and a `-` or `*` list marker. The key must
/// be followed by a colon and at least one space or tab. The value can't start with whitespace, a
/// quote, a backtick, `#`, `,`, `;`, parentheses, brackets, braces, angle brackets, or a backslash.
/// The rest matches lazily to the end of the line, excluding trailing spaces, commas, and
/// semicolons.
pub(super) static WHOLE_LINE: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(&whole_line_source()));
/// The pattern for [`WHOLE_LINE`], also used by [`FIND_SET`].
fn whole_line_source() -> String {
    format!(
        r#"(?m)^[ \t]*(?:[-*][ \t]+)?(?P<key>{SECRET_KEY})[ \t]*:[ \t]+(?P<value>[^\s"'`#,;{{}}\[\]()<>\\][^\n]*?)[ \t,;]*$"#
    )
}
/// Matches the start of a line containing a sensitive YAML field. Supports quoted keys, list items,
/// and explicit `? key` syntax. A multiline scan determines where the value ends.
pub(super) static YAML_VALUE: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(&yaml_value_source()));
/// The pattern for [`YAML_VALUE`], also used by [`FIND_SET`]. An explicit key can have its colon
/// and value on the next line.
fn yaml_value_source() -> String {
    format!(
        r#"(?m)^(?P<prefix>[ \t]*(?:-[ \t]+)*)(?P<explicit>\?[ \t]+)?["']?(?P<key>{SECRET_KEY})["']?[ \t]*(?::[ \t]*(?P<value>[^\r\n]*)|\r?$)"#
    )
}
/// Matches HTTP headers in commands. A quote, backtick, or comment marker `#` precedes `Cookie`,
/// `Set-Cookie`, `Authorization`, or `Proxy-Authorization` in any case to exclude mentions in
/// prose. After the colon and optional spaces or tabs, the value must start with a non-whitespace
/// character. It can include semicolons and spaces and stops at a quote, backtick, backslash, or
/// newline.
pub(super) static HEADER: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(&header_source()));
/// The pattern for [`HEADER`], also used by [`FIND_SET`].
fn header_source() -> String {
    r#"(?m)(?:["'`]|\#[ \t]*)(?P<key>(?i:cookie|set-cookie|authorization|proxy-authorization))[ \t]*:[ \t]*(?P<value>[^\s"'`\\][^"'`\n\\]*)"#.to_owned()
}
/// Matches the value of a command flag whose name suggests a secret, as in `curl --token abc`.
/// Quoted values can contain spaces. The flag appears at the start of a line or after whitespace, a
/// quote, or `(`. It starts with one or two `-` characters. At least one space or tab separates the
/// flag from a value in one of three forms.
///
/// - `double` matches a double-quoted value up to the next quote or backslash. Backslashes can
///   precede the opening quote, as in a command inside nested JSON. An even number of them ends the
///   string instead.
/// - `single` matches a single-quoted value up to the next single quote.
/// - `value` matches one unquoted word. It can't start with `-`, so the second flag in `--password
///   --other` counts as a separate argument.
pub(super) static FLAG: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(&flag_source()));
/// The pattern for [`FLAG`], also used by [`FIND_SET`].
fn flag_source() -> String {
    format!(
        r#"(?m)(?:^|[\s"'(])--?(?P<key>{SECRET_KEY})[ \t]+(?:(?:(?:\\\\)*\\)?"(?P<double>[^"\\\n]*)|'(?P<single>[^'\n]*)|(?P<value>[^\s"'\\<>-][^\s"'\\<>]*))"#
    )
}
/// Reads from the domain name because defaults write can omit the type. A plutil fragment may
/// contain only a key and a typed value.
pub(super) static PLIST_WRITE: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(&plist_write_source()));
/// Matches the start of a write command. The argument scan determines the value boundaries.
fn plist_write_source() -> String {
    format!(
        r#"(?-u:\b)defaults[ \t]+(?:-currentHost[ \t]+)?write(?-u:\b)|{BEFORE}(?P<key>{SECRET_KEY})\\?["']?[ \t]+-(?:string|data|json|xml|integer|float|bool|date)[ \t]+"#
    )
}
/// Matches a password in a URL such as `https://me:abc@example.com`. The pattern starts with the
/// scheme, `://`, a username excluding `/`, whitespace, `:`, `@`, and quotes, then `:` and the
/// password up to `@`. A password can contain `@`, so the pattern matches greedily up to the last
/// `@`. The password in `postgres://u:p@ss@db` is therefore `p@ss`.
pub(super) static URL_PASSWORD: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(&url_password_source()));
/// The pattern for [`URL_PASSWORD`], also used by [`FIND_SET`].
fn url_password_source() -> String {
    r#"[A-Za-z][A-Za-z0-9+.-]*://[^/\s:@"']*:(?P<value>[^/\s"']+)@"#.to_owned()
}
/// Matches a `curl` command from the program name to the end of the line, including lines continued
/// with a backslash. [`CURL_USER`] finds credential options within the command.
pub(super) static CURL: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(&curl_source()));
/// The pattern for [`CURL`], also used by [`FIND_SET`].
fn curl_source() -> String {
    r"(?-u:\b)curl(?-u:\b)(?:\\\r?\n|[^\n])*".to_owned()
}
/// Matches `curl` credential options such as `-u me:abc` and `--user "me:abc"`, or `-U` and
/// `--proxy-user` for a proxy. The password follows the colon. Values take the same three forms as
/// in [`FLAG`]. A short option can combine with others, as in `-su`, or take a value immediately
/// after it. See <https://curl.se/docs/manpage.html#-u>.
pub(super) static CURL_USER: LazyLock<Pattern> = LazyLock::new(|| {
    Pattern::new(
        r#"[\s"']-(?:[A-Za-z]*[uU]|-user|-proxy-user)(?:[ \t]+|=)?(?:(?:(?:\\\\)*\\)?"[^\s:"\\]*:(?P<double>[^"\\\n]+)|'[^\s:']*:(?P<single>[^'\n]+)|[^\s:"'\\]*:(?P<value>[^\s"'\\]+))"#,
    )
});
/// Recognizes API keys starting with `sk-`, such as those from OpenAI and Anthropic. Words such as
/// `task` end in the same letters, so `harmless::sk_key` checks each match.
pub(super) static SK_KEY: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(sk_key_source()));
/// The pattern for [`SK_KEY`], also used by [`FIND_SET`].
fn sk_key_source() -> &'static str {
    "sk-[A-Za-z0-9_-]{20,}"
}
/// Recognizes common secret formats so masking covers secrets even in ordinary fields or free text.
pub(super) static TOKENS: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(&tokens_source()));
/// The pattern for [`TOKENS`], also used by [`FIND_SET`].
fn tokens_source() -> String {
    concat!(
        // GitHub tokens starting with `ghp_`, `gho_`, `ghu_`, `ghs_`, or `ghr_`.
        r"gh[pousr]_[A-Za-z0-9]{20,}",
        // GitHub fine-grained personal access tokens.
        r"|github_pat_[A-Za-z0-9_]{20,}",
        // Slack tokens such as `xoxb-` and `xoxp-`, plus app-level `xapp-` tokens.
        r"|xox[abprs]-[A-Za-z0-9-]{10,}",
        r"|xapp-[A-Za-z0-9-]{10,}",
        // AWS access key IDs start with `AKIA` for long-term credentials and `ASIA` for temporary
        // credentials.
        r"|A[KS]IA[0-9A-Z]{16}",
        // Stripe keys with `sk_live_` or `rk_live_` prefixes and test keys with `_test_`.
        r"|[sr]k_(?:live|test)_[A-Za-z0-9]{16,}",
        // GitLab personal access tokens.
        r"|glpat-[A-Za-z0-9_-]{20,}",
        // npm tokens.
        r"|npm_[A-Za-z0-9]{36}",
        // Hugging Face tokens.
        r"|hf_[A-Za-z0-9]{30,}",
        // Google API keys.
        r"|AIza[0-9A-Za-z_-]{35}",
        // A JWT has three base64url segments separated by `.`. The first encodes JSON starting with
        // `{"`, so it starts with `eyJ`.
        r"|eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    )
    .to_owned()
}
/// Matches credentials after an authentication scheme anywhere in the text, ignoring case. The
/// `value` group captures at least 16 token characters after `Bearer`. The `basic` group captures
/// at least 8 base64 characters after `Basic`. An ordinary word is more common after `basic`, so
/// the code also checks that the text looks encoded before masking it.
pub(super) static SCHEME: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(&scheme_source()));
/// The pattern for [`SCHEME`], also used by [`FIND_SET`].
fn scheme_source() -> String {
    r"(?i:bearer)[ \t]+(?P<value>[A-Za-z0-9._~+/=-]{16,})|(?i:basic)[ \t]+(?P<basic>[A-Za-z0-9+/=]{8,})".to_owned()
}
/// Matches a value consisting entirely of a variable reference such as `$NAME`, `${NAME}`, or
/// `{env:NAME}`. The reference itself isn't a secret.
pub(super) static ENV_REF: LazyLock<Pattern> = LazyLock::new(|| {
    Pattern::new(r"^(?:\$\{?[A-Za-z_][A-Za-z0-9_]*\}?|\{env:[A-Za-z_][A-Za-z0-9_]*\})$")
});
/// These words in a key name indicate that a numeric value is a count rather than a secret, as in
/// `maxTokens` and `token_limit`. Matching uses whole words, so "min" in `admin_password` doesn't
/// count. See `words_of` in `harmless.rs`.
pub(super) const COUNT_WORDS: [&str; 10] = [
    "max", "min", "limit", "budget", "count", "size", "length", "ttl", "timeout", "tokens",
];
/// Words starting with this prefix (`expires`, `expiry`, `expiration`) also classify a numeric
/// value as a count because it represents an expiration time rather than a secret.
pub(super) const EXPIRY_WORD: &str = "expir";
/// Query parameters that carry credentials even though their names don't suggest secrets, such as
/// `sig` in a signed URL.
pub(super) const QUERY_KEY_NAMES: [&str; 6] = ["key", "sig", "signature", "auth", "code", "sas"];
/// These words in an option name indicate that the value gives the location of an item rather than
/// the item itself, as in `--token-file`.
pub(super) const FILE_WORDS: [&str; 5] = ["file", "path", "dir", "store", "helper"];
/// Matches variable references. `$NAME` and `${NAME}` reveal nothing on their own. The default in
/// `${NAME:-default}` counts as a literal value. See "Environment variable expansion in .mcp.json"
/// in the official documentation at <https://code.claude.com/docs/en/mcp>. The `default` group
/// captures the default value.
pub(super) static REFERENCE: LazyLock<Pattern> = LazyLock::new(|| {
    Pattern::new(
        r"\$(?:[A-Za-z_][A-Za-z0-9_]*|\{[A-Za-z_][A-Za-z0-9_]*(?::-(?P<default>[^}]*))?\})",
    )
});
/// Matches the start of a shell variable reference with a default, such as `${name:-` or `${name-`.
/// Also handles `=` (assigns the default when the variable has no value) and `+` (substitutes the
/// alternative when it has a value), with or without a colon. Shell variable names contain only
/// letters, digits, and underscores, so `-` stays outside the name. The pattern excludes `:?` for
/// error messages and `:0:8` for substrings. It stops before the default so it can find the start
/// of each nested reference separately, as in `${A:-${B:-value}}`. `default_span` in `reference.rs`
/// finds the end of the default.
pub(super) static REFERENCE_DEFAULT: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(reference_default_source()));
/// The pattern for [`REFERENCE_DEFAULT`], also used by [`FIND_SET`].
fn reference_default_source() -> &'static str {
    r"\$\{(?P<key>[A-Za-z_][A-Za-z0-9_]*):?[-=+]"
}
/// Authentication scheme names. If only a variable reference follows the scheme (`Bearer
/// ${TOKEN}`), the value as a whole isn't a secret.
pub(super) const SCHEME_WORDS: [&str; 4] = ["bearer", "basic", "token", "digest"];
/// A path or URL segment at least this long that contains a digit or uppercase letter may itself be
/// a secret, as in a webhook URL.
pub(super) const LONG_PART: usize = 16;
/// The parts of a name that aren't words or numbers, such as `v2` or `api03`, are too short to hold
/// a key if all of them together are shorter than this.
pub(super) const SHORT_PART: usize = 8;
/// Matches the opening line of a private key block, `-----BEGIN PRIVATE KEY-----`. It can include
/// words such as `RSA` or `OPENSSH` in the middle and an extra `BLOCK` at the end for PGP private
/// keys.
pub(super) static PEM_BEGIN: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(&pem_begin_source()));
/// The pattern for [`PEM_BEGIN`], also used by [`FIND_SET`].
fn pem_begin_source() -> String {
    r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY( BLOCK)?-----".to_owned()
}
/// Matches the closing line of a private key block in the same format as the opening line.
pub(super) static PEM_END: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(r"-----END [A-Z0-9 ]*PRIVATE KEY( BLOCK)?-----"));

/// Matches JSON member names that trigger secret checks on nested values. The `^` and `$` anchors
/// require the entire name to match [`SECRET_KEY`]. Only names that look like keys qualify. Paths
/// used as names, such as project directories in `~/.claude.json`, don't count.
pub(super) static SECRET_NAME: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::new(&format!("^{SECRET_KEY}$")));

/// Indices of the patterns `redact::find` uses in [`FIND_SET`]. They follow the order in which the
/// set is built below.
pub(super) mod place {
    /// [`super::QUOTED`].
    pub(in crate::redact) const QUOTED: usize = 0;
    /// [`super::SINGLE_QUOTED`].
    pub(in crate::redact) const SINGLE_QUOTED: usize = 1;
    /// [`super::CUT_SINGLE_QUOTED`].
    pub(in crate::redact) const CUT_SINGLE_QUOTED: usize = 2;
    /// [`super::ESCAPED_QUOTED`].
    pub(in crate::redact) const ESCAPED_QUOTED: usize = 3;
    /// [`super::BARE`].
    pub(in crate::redact) const BARE: usize = 4;
    /// [`super::WHOLE_LINE`].
    pub(in crate::redact) const WHOLE_LINE: usize = 5;
    /// [`super::HEADER`].
    pub(in crate::redact) const HEADER: usize = 6;
    /// [`super::FLAG`].
    pub(in crate::redact) const FLAG: usize = 7;
    /// [`super::URL_PASSWORD`].
    pub(in crate::redact) const URL_PASSWORD: usize = 8;
    /// [`super::SCHEME`].
    pub(in crate::redact) const SCHEME: usize = 9;
    /// [`super::TOKENS`].
    pub(in crate::redact) const TOKENS: usize = 10;
    /// [`super::PEM_BEGIN`].
    pub(in crate::redact) const PEM_BEGIN: usize = 11;
    /// [`super::REFERENCE_DEFAULT`].
    pub(in crate::redact) const REFERENCE_DEFAULT: usize = 12;
    /// [`super::YAML_VALUE`].
    pub(in crate::redact) const YAML_VALUE: usize = 13;
    /// [`super::CURL`].
    pub(in crate::redact) const CURL: usize = 14;
    /// A command that writes to a plist.
    pub(in crate::redact) const PLIST_WRITE: usize = 15;
    /// [`super::SK_KEY`].
    pub(in crate::redact) const SK_KEY: usize = 16;
}

/// The cache limit for [`FIND_SET`] scans. With over a dozen patterns combined, the default 2 MiB
/// cache fills, clears, and rebuilds repeatedly within a single scan. This slows a full scan of
/// about 2,000 files by 10%. Measurements show no further speedup beyond 8 MiB. See
/// `hybrid_cache_capacity` in
/// <https://docs.rs/regex-automata/latest/regex_automata/meta/struct.Config.html>.
const FIND_SET_CACHE: usize = 8 * 1024 * 1024;

/// Checks the patterns listed in [`place`] in one pass. Only matching patterns run again to capture
/// groups. Most files contain no secrets, so one pass over this set usually suffices.
/// `plist_text::find` checks plist contents separately.
pub(super) static FIND_SET: LazyLock<Patterns> = LazyLock::new(|| {
    Patterns::new(
        &[
            quoted_source(),
            single_quoted_source(),
            cut_single_quoted_source(),
            escaped_quoted_source(),
            bare_source(),
            whole_line_source(),
            header_source(),
            flag_source(),
            url_password_source(),
            scheme_source(),
            tokens_source(),
            pem_begin_source(),
            reference_default_source().to_owned(),
            yaml_value_source(),
            curl_source(),
            plist_write_source(),
            sk_key_source().to_owned(),
        ],
        FIND_SET_CACHE,
    )
});
