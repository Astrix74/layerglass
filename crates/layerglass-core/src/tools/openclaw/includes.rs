//! Reads the main configuration and expands included files at each `$include`. Paths are relative
//! to the referring file and must stay within the main configuration directory. If any include
//! fails, OpenClaw rejects the entire configuration.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/includes.ts>
use super::merged::{Node, Place};
use crate::format::json::Step;
use crate::format::shape::Extent;
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, State},
};
use crate::sources::{At, Discovery, Fact, json::Document, private_path, references::MAX_INCLUDES};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The key that references included files.
const INCLUDE: &str = "$include";

/// Maximum include depth. The main configuration is at depth zero.
const DEPTH: usize = 10;

/// Each included file can be at most 2 MiB.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/includes.ts#L19>
const MAX_INCLUDE_BYTES: u64 = 2 * 1024 * 1024;

/// Whether the entire configuration is usable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Health {
    /// The configuration is usable or absent.
    Good,
    /// Some content couldn't be read, so the result is uncertain. Identifies the affected file.
    Unknown(usize),
    /// OpenClaw rejects the entire configuration. Identifies the file with the error.
    Refused(usize),
}

impl Health {
    /// Records another problem. A confirmed error takes precedence over unreadable content.
    pub(super) fn note(&mut self, other: Self) {
        if matches!(
            (*self, other),
            (Self::Good, _) | (Self::Unknown(_), Self::Refused(_))
        ) {
            *self = other;
        }
    }
}

/// The merged configuration.
pub(super) struct Config {
    /// The main configuration file ID, if configured.
    pub file: Option<usize>,
    /// The merged contents, or an empty object if there's no configuration.
    pub root: Node,
    pub health: Health,
}

/// Registers and reads the main configuration at the current level.
pub(super) fn read(scan: &mut Discovery<'_>, path: PathBuf) -> Config {
    let file = scan.catalog.files.len();
    let missing = Config {
        file: None,
        root: Node::map(BTreeMap::new(), Place { file, at: At::File }),
        health: Health::Good,
    };
    scan.fixed(path.clone(), Category::Settings, None);
    let Some(row) = scan.catalog.files.get(file) else {
        return missing;
    };
    if let Some(problem) = row.problem {
        // A broken symbolic link counts as a missing configuration.
        return Config {
            file: Some(file),
            health: match problem {
                ReferenceProblem::BrokenLink => Health::Good,
                _ => Health::Unknown(file),
            },
            ..missing
        };
    }
    let Some(doc) = scan.json(file) else {
        // A malformed main configuration fails the startup check.
        let health = if scan.reject_malformed(file) {
            Health::Refused(file)
        } else {
            Health::Unknown(file)
        };
        return Config {
            file: Some(file),
            health,
            ..missing
        };
    };
    let mut reader = Reader {
        root: scan.root.clone(),
        read: Vec::new(),
        attempts: 0,
        health: Health::Good,
    };
    let source = Source {
        file,
        doc: Rc::new(doc),
        chain: vec![path],
    };
    let root = reader.visit(scan, &source, &source.doc.data, vec![]);
    Config {
        file: Some(file),
        root,
        health: reader.health,
    }
}

/// A file being expanded.
struct Source {
    file: usize,
    doc: Rc<Document>,
    /// The chain of paths from the main configuration to this file, ending with this file.
    chain: Vec<PathBuf>,
}

/// State tracked during expansion.
struct Reader {
    /// The directory containing the main configuration. Includes can't point outside it.
    root: PathBuf,
    /// Previously read files. The same file can be included more than once.
    read: Vec<(PathBuf, usize, Rc<Document>)>,
    /// The number of references processed. Limits repeated expansion when files refer to one
    /// another.
    attempts: usize,
    health: Health,
}

impl Reader {
    /// Expands a value. Paths start at the root of each included file on entry.
    fn visit(
        &mut self,
        scan: &mut Discovery<'_>,
        source: &Source,
        value: &Value,
        path: Vec<Step>,
    ) -> Node {
        let place = Place {
            file: source.file,
            at: At::Path(path.clone()),
        };
        let child = |step| {
            let mut next = path.clone();
            next.push(step);
            next
        };
        match value {
            Value::Array(items) => {
                let items = items
                    .iter()
                    .enumerate()
                    .map(|(n, item)| self.visit(scan, source, item, child(Step::Place(n))))
                    .collect();
                Node::list(items, place)
            }
            Value::Object(members) => {
                let mut own = BTreeMap::new();
                for (key, value) in members.iter().filter(|(key, _)| *key != INCLUDE) {
                    let at = child(Step::Name(key.clone()));
                    own.insert(key.clone(), self.visit(scan, source, value, at));
                }
                let own = Node::map(own, place);
                match members.get(INCLUDE) {
                    Some(names) => {
                        let at = child(Step::Name(INCLUDE.into()));
                        self.expand(scan, source, names, own, at)
                    }
                    None => own,
                }
            }
            value => Node::single(value.clone(), place),
        }
    }

    /// Expands an `$include` and then merges its sibling keys. A single file replaces the directive
    /// in place. Multiple files merge in order.
    fn expand(
        &mut self,
        scan: &mut Discovery<'_>,
        source: &Source,
        names: &Value,
        own: Node,
        path: Vec<Step>,
    ) -> Node {
        let alone = own.members().next().is_none();
        let unread = Node::unread(own.place.clone());
        let join = |included: Node, own| if alone { included } else { included.merge(own) };
        let multiple = names.is_array();
        let names: Option<Vec<&str>> = match names {
            Value::String(name) => Some(vec![name]),
            Value::Array(items) => items.iter().map(Value::as_str).collect(),
            _ => None,
        };
        let Some(names) = names else {
            self.fail(scan, source, path, Failure::Refused);
            return join(unread, own);
        };
        let mut included: Option<Node> = None;
        let mut failed = false;
        for (n, name) in names.into_iter().enumerate() {
            let node = self.include(scan, source, name).unwrap_or_else(|failure| {
                failed = true;
                let mut at = path.clone();
                if multiple {
                    at.push(Step::Place(n));
                }
                self.fail(scan, source, at, failure);
                unread.clone()
            });
            included = Some(match included {
                Some(lower) => lower.merge(node),
                None => node,
            });
        }
        let Some(included) = included else {
            scan.record(
                source.file,
                include_fact(path, State::Selected, Reason::DeclaredHere),
            );
            return own;
        };
        // With sibling keys, the combined contents must be an object. If later content is still
        // unread, the result is uncertain.
        if !alone && !included.is_map() && included.extent != Extent::Replaceable {
            self.fail(scan, source, path, Failure::Refused);
            return join(unread, own);
        }
        if !failed {
            scan.record(
                source.file,
                include_fact(path, State::Selected, Reason::DeclaredHere),
            );
        }
        join(included, own)
    }

    /// Reads one included file.
    fn include(
        &mut self,
        scan: &mut Discovery<'_>,
        source: &Source,
        name: &str,
    ) -> Result<Node, Failure> {
        self.attempts += 1;
        if self.attempts > MAX_INCLUDES {
            return Err(Failure::Unknown(Reason::IncompleteSource));
        }
        let base = source.chain.last().and_then(|path| path.parent());
        // Here `~` is an ordinary directory name.
        let written = match name.strip_prefix('~') {
            Some(_) => format!("./{name}"),
            None => name.to_owned(),
        };
        let path = scan
            .roots
            .resolve(&written, base.unwrap_or_else(|| Path::new("/")));
        if source.chain.contains(&path) || source.chain.len() > DEPTH {
            return Err(Failure::Refused);
        }
        // Apply the default include boundary without probing external directories or reading their
        // files.
        // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/includes.ts#L398-L413>
        if !path.starts_with(&self.root) {
            return Err(Failure::Refused);
        }
        // Skip credentials, sessions, and memory even when the configuration references them.
        if private_path(&path) {
            return Err(Failure::Unknown(Reason::OutsideScope));
        }
        let (file, doc) = self.open(scan, source, &path)?;
        let mut chain = source.chain.clone();
        chain.push(path);
        let source = Source { file, doc, chain };
        Ok(self.visit(scan, &source, &source.doc.data, vec![]))
    }

    /// Registers and parses an included file. Reuses the result if the file was read earlier.
    fn open(
        &mut self,
        scan: &mut Discovery<'_>,
        source: &Source,
        path: &Path,
    ) -> Result<(usize, Rc<Document>), Failure> {
        if let Some((_, file, doc)) = self.read.iter().find(|(known, ..)| known == path) {
            return Ok((*file, doc.clone()));
        }
        let file = scan.catalog.files.len();
        scan.register(path.to_path_buf(), Category::IncludedConfiguration, None);
        let Some(row) = scan.catalog.files.get(file) else {
            return Err(Failure::Refused);
        };
        let problem = row.problem;
        scan.declared_by(file, source.file);
        match problem {
            // OpenClaw rejects a missing target or a file with additional hard links.
            Some(ReferenceProblem::BrokenLink | ReferenceProblem::MultipleLinks) => {
                return Err(Failure::Refused);
            }
            Some(_) => return Err(Failure::Unknown(Reason::IncompleteSource)),
            None => {}
        }
        if scan.catalog.registry[file]
            .as_ref()
            .is_some_and(|reg| reg.stamp.size > MAX_INCLUDE_BYTES)
        {
            return Err(Failure::Refused);
        }
        let Some(doc) = scan.fragment(file) else {
            return Err(if scan.reject_malformed(file) {
                Failure::Refused
            } else {
                Failure::Unknown(Reason::IncompleteSource)
            });
        };
        let doc = Rc::new(doc);
        self.read.push((path.to_path_buf(), file, doc.clone()));
        Ok((file, doc))
    }

    /// Reports an include failure on the line containing `$include`.
    fn fail(
        &mut self,
        scan: &mut Discovery<'_>,
        source: &Source,
        path: Vec<Step>,
        failure: Failure,
    ) {
        let (state, reason, health) = match failure {
            Failure::Refused => (
                State::Invalid,
                Reason::InvalidDeclaration,
                Health::Refused(source.file),
            ),
            Failure::Unknown(reason) => (State::Unconfirmed, reason, Health::Unknown(source.file)),
        };
        self.health.note(health);
        scan.catalog.incomplete |= matches!(failure, Failure::Unknown(_));
        let fact = include_fact(path, state, reason);
        scan.record(source.file, fact);
    }
}

/// Why a reference wasn't expanded.
#[derive(Clone, Copy)]
enum Failure {
    /// The syntax or file fails OpenClaw's requirements and triggers an error.
    Refused,
    /// Layerglass didn't read the file or can't determine its contents.
    Unknown(Reason),
}

/// Any object can contain an include directive. Its description always comes from the top-level key
/// of the same name.
fn include_fact(path: Vec<Step>, state: State, reason: Reason) -> Fact {
    let name = path
        .iter()
        .filter_map(|step| match step {
            Step::Name(n) => Some(n.as_str()),
            Step::Place(_) => None,
        })
        .collect::<Vec<_>>()
        .join(".");
    let mut fact = Fact::new(Category::Settings, &name, state, reason, At::Path(path));
    fact.documented = Some(vec![INCLUDE.into()]);
    fact
}
