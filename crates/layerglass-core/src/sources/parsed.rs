//! A parsed text file includes its text, configuration tree, and secret locations. JSON, TOML,
//! YAML, and Markdown front matter share a tree format. At registration, `reading/registration.rs`
//! creates a `Loaded` that supplies readers with the text and parse result. Full-file views, secret
//! reveals, and searches use `parse` to identify the same values. Paging uses it for small
//! nonprivate files when masking or validating JSON5.

use std::cell::OnceCell;
use std::ops::Range;

use super::text;
use super::{
    Masker,
    resource::{ReadPolicy, Source},
};
use crate::format::json::{self, Error, LineIndex, Node};
use crate::format::{markdown, toml, yaml};
use crate::model::{FileState, Lang, ParseError, ParseErrorCode};
use crate::{model::ids, redact};

/// The file's configuration tree or parse error. Absent if there's no structured content.
type Parsed = Option<Result<Node, Error>>;

impl Source {
    /// Parses the body and returns the configuration tree, secret locations, and report
    /// diagnostics. Keeps only diagnostics if JSON5 parsing fails.
    pub(crate) fn parse(
        &self,
        read: &mut text::Read,
    ) -> (Parsed, Vec<Range<usize>>, Option<ParseError>) {
        if read.state != FileState::Text {
            return (None, Vec::new(), None);
        }
        let lang = self.lang();
        let (parsed, secrets) = parse(lang, text::shown(&read.text));
        if let Some(Err(error)) = &parsed {
            if error.code == ParseErrorCode::Empty
                && let Source::Disk {
                    policy: ReadPolicy::Registered(_, Some(entry)),
                    ..
                } = self
                && matches!(
                    entry.format,
                    super::Format::JsonOrBlank | super::Format::JsoncOrBlank
                )
            {
                return (None, secrets, None);
            }
            if lang == Lang::Markdown
                && matches!(
                    self,
                    Source::Disk {
                        policy: ReadPolicy::Registered(..),
                        ..
                    }
                )
            {
                return (None, secrets, None);
            }
            let index = LineIndex::new(text::shown(&read.text));
            let diagnostic = Some(ParseError {
                line: index.line(error.at),
                column: index.column(error.at),
                code: error.code,
            });
            if lang == Lang::Json5 {
                read.state = FileState::Unreadable;
                read.text.clear();
                return (None, Vec::new(), diagnostic);
            }
            return (parsed, secrets, diagnostic);
        }
        (parsed, secrets, None)
    }
}

/// Indicates whether files in this language have a configuration tree. Other code and text support
/// only display and search.
pub(crate) fn structured(lang: Lang) -> bool {
    matches!(
        lang,
        Lang::Json | Lang::Jsonc | Lang::Json5 | Lang::Toml | Lang::Yaml | Lang::Markdown
    )
}

/// Parses file text and locates secrets. The display text `text` omits the final newline. The
/// `lang` parameter selects the parser. JSON, TOML, YAML, and Markdown front matter produce the
/// same kind of tree. Returns the parse result and the byte ranges of secrets. A result of `None`
/// means no parse was attempted. A format error yields `Some(Err)` with a location and reason. On
/// success, the redaction code also checks the tree by field name. JSONC and JSON5 comments are
/// scanned separately. Raw JSON checks use decoded strings and recognizable fields even in damaged
/// files. Counting, masking, and display share the resulting secret numbers.
pub(crate) fn parse(lang: Lang, text: &str) -> (Parsed, Vec<Range<usize>>) {
    let mut parsed = match lang {
        Lang::Json | Lang::Jsonc | Lang::Json5 => Some(json::parse_as(lang, text)),
        Lang::Toml => Some(toml::parse(text)),
        Lang::Markdown => markdown::parse(text),
        Lang::Yaml => Some(yaml::parse(text, 0)),
        _ => None,
    };
    if let Some(Ok(node)) = &mut parsed {
        node.identify(ids::id('n', &["root"]));
    }
    let node = parsed.as_ref().and_then(|p| p.as_ref().ok());
    let secrets = match lang {
        Lang::Jsonc | Lang::Json5 => redact::commented_json(text, node, lang),
        Lang::Toml if node.is_none() => redact::damaged_toml(text),
        _ => redact::secrets(text, node, lang == Lang::Json),
    };
    (parsed, secrets)
}

/// Hashes the displayed text and, for disk files, the resolved path and object or page version. The
/// full file view uses this revision to reject requests to reveal a secret after the source
/// changes.
pub(crate) fn revision(read: &text::Read) -> String {
    let text = text::shown(&read.text);
    match &read.stamp {
        Some(stamp) => {
            // Preserve the reading position when ordinary text is saved unchanged. For credentials
            // and large files, use the full version from paged reads to revoke previous access.
            let version = match read.state {
                FileState::PrivateText | FileState::TooLarge => stamp.page_version(),
                _ => stamp.object_version(),
            };
            ids::id('r', &[text, &stamp.real.to_string_lossy(), &version])
        }
        None => ids::id('r', &[text]),
    }
}

/// A text file from this scan and the data its readers need.
pub(crate) struct Loaded {
    /// The original text with line endings normalized to `\n`.
    text: String,
    /// The configuration parse result for the file or its Markdown front matter.
    json: Parsed,
    /// Byte ranges to mask, found by [`parse`] and relative to the text from [`Loaded::shown`].
    secrets: Vec<Range<usize>>,
    /// Start offsets for each line, computed once on the first line number lookup. Merged
    /// configurations need a lookup for every value.
    lines: OnceCell<Vec<usize>>,
}

impl Loaded {
    /// Groups the original text, parse result, and secret locations at file registration.
    pub(crate) fn new(text: String, json: Parsed, secrets: Vec<Range<usize>>) -> Self {
        Self {
            text,
            json,
            secrets,
            lines: OnceCell::new(),
        }
    }

    /// The original text as read.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Display text without the final newline. All positions and secret ranges are relative to it.
    pub(crate) fn shown(&self) -> &str {
        text::shown(&self.text)
    }

    /// The parsed configuration tree, or `None` if the file lacks structured configuration or has a
    /// format error.
    pub(crate) fn node(&self) -> Option<&Node> {
        self.json.as_ref()?.as_ref().ok()
    }

    /// Provides a masker for report text based on secret locations in the source.
    pub(crate) fn masker(&self) -> Masker<'_> {
        Masker::new(self.shown(), &self.secrets)
    }

    /// Converts positions in [`Loaded::shown`] to line and column numbers.
    pub(crate) fn lines(&self) -> LineIndex<'_> {
        let shown = self.shown();
        LineIndex::counted(shown, self.lines.get_or_init(|| json::line_starts(shown)))
    }

    /// Returns the entire text with all secrets masked. Body summaries and other readers that need
    /// only text get their display content here.
    pub(crate) fn masked_text(&self) -> String {
        self.masker().masked(0..self.shown().len())
    }
}
