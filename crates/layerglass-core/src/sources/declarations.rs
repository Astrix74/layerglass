//! Records configuration sources, declaration locations, and the tool's decisions. Display names
//! and descriptions already have secrets masked.
use super::{Discovery, ReferenceProblem};
use crate::format::json::Step;
pub(crate) use crate::model::declaration::State;
use crate::model::declaration::{Category, Folder, Reason, RelationKind, Scope};
use crate::redact;

/// Masked evidence suitable for display. The original path and file identity stay in the current
/// scan's index.
#[derive(Clone, Debug)]
pub(crate) struct SourceFile {
    /// The configuration kind corresponding to the Swift string table.
    pub kind: Category,
    /// The declaration's path with the home folder abbreviated.
    pub path: String,
    /// The scope, limited to predefined directory types.
    pub scope: Scope,
    /// The final destination of a symbolic link. This string can't be used to read the file.
    pub target: Option<String>,
    /// A known obstacle to reading the file. A failed identity check also prevents opening it.
    pub problem: Option<ReferenceProblem>,
    /// Links to the higher-priority file when it hides a fallback source provided for
    /// compatibility.
    pub shadowed_by: Option<String>,
    /// The directory where the scan found this file. Configuration files omit this field.
    pub folder: Option<Folder>,
    /// The root directory shared by a plugin manifest and the sources registered with the plugin.
    pub plugin_root: Option<std::path::PathBuf>,
    /// Used only to substitute variables in commands. Grants no access to browse the directory.
    pub plugin_data: Option<std::path::PathBuf>,
    /// The entry is a symbolic link or lies inside a linked folder. A link to the entire directory
    /// doesn't count.
    pub linked: bool,
    /// The description from the front matter with secrets masked.
    pub description: Option<String>,
    /// The upstream configuration that declares this file.
    pub declared_by: Option<String>,
    /// Omits a separate row when there are no items or problems but still lists the file among the
    /// sources. Used for plugin installation records and empty hook files.
    pub quiet: bool,
    /// Merge order within a configuration kind. An absent value excludes this file from ordered
    /// merging.
    pub position: Option<u32>,
    /// The result and related sources for each verified declaration in this file.
    pub facts: Vec<Fact>,
}

/// Field names the tool uses for connection information. When several keys serve the same purpose,
/// the first one present wins in the specified order.
pub(crate) struct ServerKeys {
    pub transport: &'static [&'static str],
    /// The default transport specified by the tool's documentation or source when only a program or
    /// only an address is present.
    pub command_transport: Option<&'static str>,
    pub url_transport: Option<&'static str>,
    pub command: &'static str,
    /// Without a separate arguments field, the program and its arguments share a list.
    pub args: Option<&'static str>,
    pub url: &'static [&'static str],
    pub env: &'static [&'static str],
    pub headers: &'static str,
}

impl Default for ServerKeys {
    /// Most tools specify the command and arguments separately.
    fn default() -> Self {
        Self {
            transport: &["type"],
            command_transport: None,
            url_transport: None,
            command: "command",
            args: Some("args"),
            url: &["url"],
            env: &["env"],
            headers: "headers",
        }
    }
}

/// The location of a declaration within a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum At {
    File,
    /// A syntax error or a field in Markdown front matter.
    Line(u32),
    /// Refers to the whole file, but the line number and source highlight point to one field, such
    /// as `name` in a plugin manifest.
    Field(Vec<Step>),
    /// The path from the root to a key or list item in the source. An empty path points to the root
    /// value of a split file.
    Path(Vec<Step>),
}

impl From<Option<u32>> for At {
    /// Points to the front matter field when its line number is available, or to the entire file
    /// otherwise.
    fn from(line: Option<u32>) -> Self {
        line.map_or(Self::File, Self::Line)
    }
}

impl At {
    /// Uses a manifest field only to locate the plugin. The plugin's content comes from the entire
    /// manifest.
    pub(crate) fn field(self) -> Self {
        match self {
            Self::Path(path) => Self::Field(path),
            other => other,
        }
    }

    /// Uses the fallback location supplied by the rule if this key can't be found.
    pub(crate) fn or_else(self, fallback: impl FnOnce() -> Self) -> Self {
        match self {
            Self::File => fallback(),
            _ => self,
        }
    }
}

/// A rule's conclusion for one item. Related locations become file IDs when the report is built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fact {
    /// The configuration kind, using the same terminology as the file category menu.
    pub kind: Category,
    /// A native field or a verified service or component name.
    pub key: String,
    pub state: State,
    /// The key the native client uses to localize the reason. It must never include interpolated
    /// configuration values.
    pub reason: Reason,
    pub at: At,
    /// The documented key path, segment by segment. Can be omitted when it matches the source
    /// location.
    pub documented: Option<Vec<String>>,
    /// The related declaration's file ID in this snapshot. An ID of 0 is valid.
    pub related: Option<u32>,
    /// The related declaration's position in that file. If absent, the lookup uses its name.
    pub twin: Option<u32>,
    /// The manifest that lists this item. When several manifests list the same file, each gets an
    /// item with a distinct ID based on its manifest.
    pub listed_by: Option<u32>,
    /// The manifest of the plugin that supplies this item. When several plugins inherit the same
    /// manifest, this distinguishes item IDs and declarations with the same name.
    pub owner: Option<u32>,
    /// The manifest responsible for this conclusion when several manifests reference the same file
    /// and share this item.
    pub raised_by: Option<u32>,
    /// Short text the list uses to distinguish items when a declaration has no value of its own.
    pub value: Option<String>,
    /// The description from the configuration with secrets masked.
    pub description: Option<String>,
    /// The event, handler, and run conditions in the hook directory.
    pub hook: Option<Box<crate::model::declaration::HookContent>>,
    pub invocation: Option<Box<crate::model::Invocation>>,
}

/// Trims leading and trailing whitespace and masks secrets in a description. Returns no description
/// if no text remains.
pub(crate) fn described(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| redact::mask(text))
}

impl Fact {
    /// Preserves the spelling of the declaration name while masking any secrets in it.
    pub(crate) fn new(
        kind: Category,
        key: &str,
        state: State,
        reason: Reason,
        at: impl Into<At>,
    ) -> Self {
        Self {
            kind,
            key: redact::mask(key),
            state,
            reason,
            at: at.into(),
            documented: None,
            related: None,
            twin: None,
            listed_by: None,
            owner: None,
            raised_by: None,
            value: None,
            description: None,
            hook: None,
            invocation: None,
        }
    }

    /// Records how the user can invoke the item, whether the model can invoke it on its own, and
    /// the fields that control both. Omits the command when user invocation is disabled.
    pub(crate) fn invocation(
        &mut self,
        command: Option<String>,
        automatic: Option<bool>,
        fields: &[&str],
    ) {
        self.invocation = Some(Box::new(crate::model::Invocation {
            manual: Some(command.is_some()),
            command,
            automatic,
            fields: fields.iter().map(|s| (*s).to_owned()).collect(),
        }));
    }

    /// Describes how the target of `related` relates to this declaration. The `named` flag means
    /// that file contains a declaration with the same name.
    pub(crate) fn relation(&self, named: bool) -> RelationKind {
        match (self.state, self.reason) {
            (State::Overridden, _) => RelationKind::OverriddenBy,
            (_, Reason::Merged | Reason::InheritedConnection) => RelationKind::MergedWith,
            (_, Reason::SwitchedOff) => RelationKind::SwitchedOffBy,
            (_, Reason::ManifestFilter) => RelationKind::Imports,
            (State::Selected | State::Disabled, Reason::HigherPriority) => RelationKind::Overrides,
            (_, Reason::IncompleteSource) => RelationKind::DependsOn,
            _ if named => RelationKind::SameName,
            _ => RelationKind::DependsOn,
        }
    }

    /// Updates only the decision during comparison, preserving the original location and declared
    /// value.
    pub(crate) fn set(&mut self, state: State, reason: Reason, related: Option<usize>) {
        self.state = state;
        self.reason = reason;
        self.related = related.map(|i| i as u32);
        self.twin = None;
    }

    /// Updates the decision after comparing two declarations and links directly to the other
    /// declaration.
    pub(crate) fn against(&mut self, state: State, reason: Reason, other: Origin) {
        self.set(state, reason, Some(other.file));
        self.twin = Some(other.slot as u32);
    }
}

/// A declaration's location during rule evaluation only. Files and items receive stable IDs in the
/// order they're added.
#[derive(Clone, Copy)]
pub(crate) struct Origin {
    pub file: usize,
    slot: usize,
}

impl Discovery<'_> {
    /// Marks coverage as incomplete when the total limit is exceeded and prevents definitive
    /// conclusions from partial matches.
    pub(crate) fn record(&mut self, file: usize, fact: Fact) -> Option<Origin> {
        if self.remaining_facts == 0 {
            self.catalog.incomplete = true;
            return None;
        }
        self.remaining_facts -= 1;
        let facts = &mut self.catalog.files[file].facts;
        let slot = facts.len();
        facts.push(fact);
        Some(Origin { file, slot })
    }

    /// Finds an earlier registered declaration so its higher-priority source can be filled in.
    pub(crate) fn fact(&mut self, at: Origin) -> &mut Fact {
        &mut self.catalog.files[at.file].facts[at.slot]
    }

    /// Prevents the last visible declaration from being treated as final when a file needed to
    /// determine overrides can't be verified.
    pub(crate) fn incomplete_source(&mut self, file: usize) {
        self.catalog.incomplete = true;
        let kind = self.catalog.files[file].kind;
        let reason = match self.catalog.files[file].problem {
            Some(super::ReferenceProblem::OutsideScope) => Reason::LinkOutsideAuthorizedScope,
            Some(super::ReferenceProblem::MultipleLinks) => Reason::MultipleHardLinks,
            _ => Reason::IncompleteSource,
        };
        let fact = Fact::new(kind, kind.key(), State::Unconfirmed, reason, None);
        self.record(file, fact);
    }

    /// Lists instruction files by name in the tool's load order.
    pub(crate) fn instruction_order(&mut self, files: Vec<usize>) {
        for (n, i) in files.into_iter().enumerate() {
            self.catalog.files[i].position = Some((n + 1) as u32);
            let key = self.catalog.entry_name(i);
            self.record(
                i,
                Fact::new(
                    Category::Instructions,
                    &key,
                    State::Selected,
                    Reason::DeclaredHere,
                    None,
                ),
            );
        }
    }
}
