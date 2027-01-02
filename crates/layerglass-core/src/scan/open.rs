//! Opens a file by ID. Rereads the file, masks secrets, marks imports, links, documented keys,
//! items listed under each kind, and format errors, then applies syntax highlighting. The detail
//! pane and full file view both display the resulting `FileView`. These `Scan` methods live
//! separately from the scan itself because they're needed only when a file opens.

use std::path::Path;

use super::Scan;
use super::marks::{self, Spot, Target};
use crate::format::markdown::{self, Ref, RefKind};
use crate::model::{FileState, FileView, KindId, Lang, MarkKind, ToolId};
use crate::sources::{
    Masker,
    resource::{ReadPolicy, Source},
    text,
};
use crate::{Error, format::highlight, fs::paths};

impl Scan {
    /// Returns masked text with marks for secrets, imports, links, documented keys, listed items,
    /// and parse errors other than parser limits. An unknown file ID yields `UnknownFile`. Rereads
    /// must match the registered version. Non-text files return a status and no text.
    pub fn read_file(&self, id: &str) -> Result<FileView, Error> {
        self.read_file_for_tool(id, None)
    }

    /// Opens the same file in the context of a specific tool. Claude Code recognizes Markdown `@`
    /// imports and Codex reads them literally. Without a tool context, uses the file's registered
    /// identity. Both tools follow this scan's IDs, disk versions, and masking rules.
    pub fn read_file_for_tool(&self, id: &str, tool: Option<ToolId>) -> Result<FileView, Error> {
        self.checked_read(id, || {
            let entry = self
                .files
                .get(id)
                .ok_or_else(|| Error::UnknownFile(id.to_owned()))?;
            if let Some(tool) = tool
                && (tool.descriptor().is_none()
                    || (entry.source.registered_scope().is_some()
                        && !self
                            .report
                            .tools
                            .iter()
                            .filter(|t| t.id == tool)
                            .flat_map(|t| &t.setups)
                            .any(|s| {
                                s.files
                                    .iter()
                                    .chain(s.projects.iter().flat_map(|p| &p.files))
                                    .any(|f| f.file == id)
                            })))
            {
                return Err(Error::UnknownFile(id.to_owned()));
            }
            let (read, parsed, secrets) = entry
                .read_current(self.preferences.as_ref())
                .ok_or_else(|| Error::FileChanged {
                    path: entry.source.display(&self.roots),
                })?;
            let text = text::shown(&read.text);
            // Omit text for oversized, binary, private, blocked, or unreadable files.
            if read.state != FileState::Text {
                return Ok(FileView {
                    id: id.to_owned(),
                    revision: entry.revision.clone(),
                    state: read.state,
                    text: String::new(),
                    marks: Vec::new(),
                    tokens: Vec::new(),
                });
            }
            // Imports and links in Markdown files.
            let refs = if entry.lang == Lang::Markdown {
                let mut refs = markdown::refs(text);
                // Use only the selected tool's import rules. Without a selection, use the file's
                // original role.
                let imports = crate::tools::registry()
                    .filter(|a| tool.is_none_or(|t| a.info().code == t.code))
                    .all(|a| a.markdown_imports(entry.role, tool.is_some()));
                if !imports {
                    refs.retain(|r| r.kind != RefKind::Import);
                }
                refs
            } else {
                Vec::new()
            };
            // Mark key descriptions, items listed under each kind, and format errors.
            let mut spots = Vec::new();
            match &parsed {
                Some(Ok(node)) => {
                    // For files with a known role, such as settings files, annotate documented keys
                    // with descriptions and link to any corresponding items.
                    if let Some(role) = entry.role {
                        let masker = Masker::new(text, &secrets);
                        let key = entry.source.key();
                        for label in crate::tools::registry()
                            .flat_map(|a| a.labels(role, &key, node, &masker))
                        {
                            spots.push(Spot {
                                at: label.at,
                                kind: MarkKind::Key,
                                key: label.key,
                                note: label.note,
                                defines: None,
                                // Only items in the report are clickable.
                                item: self.index.items.contains(&label.item).then_some(label.item),
                            });
                        }
                    }
                    // A later definition can replace an earlier one, leaving no row to open. Mark
                    // only items still in the report.
                    let defined = self.index.defined.get(id).into_iter().flatten();
                    for defined in defined.filter(|d| {
                        d.item
                            .as_ref()
                            .is_none_or(|item| self.index.items.contains(item))
                    }) {
                        // Follow the steps in the current file. If the file changed and the
                        // definition can't be found, omit the mark.
                        if let Some(at) = defined.span(node) {
                            let setting = defined.kind == KindId::Settings;
                            spots.push(Spot {
                                at,
                                kind: if setting {
                                    MarkKind::Key
                                } else {
                                    MarkKind::Defines
                                },
                                key: defined.doc.map(|key| key.written.to_owned()),
                                note: defined.doc.map(|key| key.sentence),
                                defines: (!setting).then_some(defined.kind),
                                item: defined.item.clone(),
                            });
                        }
                    }
                }
                // Mark the entire character at the error. Advancing just one byte could end inside
                // a multibyte character at an invalid boundary.
                Some(Err(e)) if !e.code.is_limit() => spots.push(Spot {
                    at: e.at..text
                        .get(e.at..)
                        .and_then(|rest| rest.chars().next())
                        .map_or(e.at, |c| e.at + c.len_utf8()),
                    kind: MarkKind::Error,
                    key: None,
                    note: None,
                    defines: None,
                    item: None,
                }),
                _ => {}
            }
            // Resolve relative paths from the directory containing the file.
            let base = entry.source.disk_path().and_then(Path::parent);
            let (shown, marks) = marks::masked_view(text, &secrets, &refs, &spots, |reference| {
                base.and_then(|base| self.target(reference, base, &entry.source))
            });
            // Highlight the masked text so positions match what the user sees.
            let tokens = highlight::tokens(entry.lang, &shown);
            Ok(FileView {
                id: id.to_owned(),
                revision: entry.revision.clone(),
                state: FileState::Text,
                text: shown,
                marks,
                tokens,
            })
        })
    }

    /// Prefers an ID under the same authorization in the current setup. Project links can also
    /// point to personal files in this setup.
    pub(super) fn registered_target(&self, path: &Path, scope: &str) -> Option<String> {
        let lookup = |scope: &str| {
            let id = Source::Disk {
                path: path.to_owned(),
                policy: ReadPolicy::Registered(scope.to_owned(), None),
            }
            .id();
            self.files.contains_key(&id).then_some(id)
        };
        lookup(scope).or_else(|| {
            let (setup, grant) = scope.rsplit_once(':')?;
            if grant == "0" {
                return None;
            }
            lookup(&format!("{setup}:0"))
        })
    }

    /// Resolves a reference `r` in a file. `base` is the containing directory for resolving
    /// relative paths. Files that exist but weren't read in this scan, such as imports in a linked
    /// file, are marked but can't be opened without a file ID. Network locations are never checked,
    /// so they appear missing. Returns `None` to leave a mention like `@word` unmarked when it
    /// doesn't look like a path.
    fn target(&self, r: &Ref, base: &Path, source: &Source) -> Option<Target> {
        let path = self.roots.resolve(&r.target, base);
        // Only files registered in this scan have IDs and can be opened.
        let file = source
            .registered_scope()
            .and_then(|scope| self.registered_target(&path, scope))
            .or_else(|| self.index.by_path.get(&path).cloned());
        let exists = file.is_some() || paths::real_file(&path).is_some();
        let kind = match (r.kind, exists) {
            // The link points to a directory.
            (RefKind::Link, false) if paths::real_dir(&path).is_some() => MarkKind::Folder,
            // If the file is missing and the import doesn't look like a path, treat it as a mention
            // and leave it unmarked.
            (RefKind::Import, false) if !markdown::looks_like_path(&r.target) => return None,
            (_, false) => MarkKind::Missing,
            (RefKind::Import, true) => MarkKind::Import,
            (RefKind::Link, true) => MarkKind::Link,
        };
        // When the imported file is itself an item, such as an imported CLAUDE.md, clicking opens
        // that item.
        let item = match kind {
            MarkKind::Import => file
                .as_ref()
                .and_then(|f| self.index.item_of_file.get(f).cloned()),
            _ => None,
        };
        Some(Target { kind, item, file })
    }
}
