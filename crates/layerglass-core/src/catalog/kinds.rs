//! Reads kind names, descriptions, and links to official documentation from each tool's kinds.json.
use serde::Deserialize;

use crate::model::{Bilingual, Fact, KindId, KindInfo};

/// The catalog file format. Catalog parsing tests catch extra or misspelled keys.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(rename = "checked")]
    _checked: String,
    lang: Option<Bilingual>,
    themes: Option<String>,
    kinds: Vec<Row>,
}

/// A kind registered by a tool.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    kind: KindId,
    name: Bilingual,
    docs: String,
    facts: Vec<RowFact>,
    verify: Option<RowFact>,
}

/// A description and the section it comes from. Some documentation sites also translate section
/// headings into Chinese.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RowFact {
    en: String,
    zh: String,
    link: String,
    zh_anchor: Option<String>,
    #[serde(rename = "source")]
    _source: Source,
}

/// The verification script uses the word count and digest to check whether the original source
/// sentence still appears on the official page.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    #[serde(rename = "words")]
    _words: u32,
    #[serde(rename = "digest")]
    _digest: String,
}

/// A tool's kinds and related documentation, parsed from embedded text on first lookup.
#[derive(Default)]
pub(crate) struct KindTable {
    pub rows: Vec<KindInfo>,
    pub themes: Option<Bilingual>,
}

impl KindTable {
    /// Expands links for both languages while reading the catalog. Pages without a language segment
    /// use the same address for both.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let file: File = serde_json::from_str(text).ok()?;
        let page = |written: &str| match &file.lang {
            Some(lang) => localized(written, &lang.en, &lang.zh),
            None => Bilingual {
                en: written.to_owned(),
                zh: written.to_owned(),
            },
        };
        let fact = |fact: RowFact| {
            let mut link = page(&fact.link);
            if let Some(anchor) = fact.zh_anchor {
                link.zh = format!("{}#{anchor}", link.zh.split('#').next().unwrap_or_default());
            }
            Fact {
                text: Bilingual {
                    en: fact.en,
                    zh: fact.zh,
                },
                link,
            }
        };
        let rows = file
            .kinds
            .into_iter()
            .map(|row| KindInfo {
                kind: row.kind,
                name: row.name,
                docs: page(&row.docs),
                facts: row.facts.into_iter().map(fact).collect(),
                verify: row.verify.map(fact),
            })
            .collect();
        Some(Self {
            rows,
            themes: file.themes.as_deref().map(page),
        })
    }

    /// Accepts only kind pages, sections containing descriptions or verification steps, and theme
    /// pages explicitly registered in the catalog.
    pub(crate) fn contains_link(&self, url: &str) -> bool {
        self.themes
            .iter()
            .chain(self.rows.iter().flat_map(|kind| {
                std::iter::once(&kind.docs)
                    .chain(kind.facts.iter().chain(&kind.verify).map(|fact| &fact.link))
            }))
            .any(|page| page.en == url || page.zh == url)
    }
}

/// Builds English and Chinese URLs using the documentation site's language segments.
fn localized(written: &str, en: &str, zh: &str) -> Bilingual {
    Bilingual {
        en: written.replace("{lang}", en),
        zh: written.replace("{lang}", zh),
    }
}

/// Uses Claude Code's documentation language segments for the settings and keyboard shortcut
/// catalogs.
pub(crate) fn link(written: &str) -> Bilingual {
    localized(written, "en", "zh-CN")
}

#[cfg(test)]
#[path = "../../tests/unit/catalog/kinds.rs"]
mod tests;
