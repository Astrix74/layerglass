//! Marks key locations and adds descriptions from the official configuration reference when the
//! user opens a full Codex configuration file. Each table of named items or array occupies a single
//! item on the card. Its fields can have their own descriptions. Clicking a field opens the item
//! containing it.

use crate::tools::Label;

use super::{key_item_id, rows};
use crate::format::json::{self, Json, Node};
use crate::model::{ConfigDomain, FileRole};
use crate::tools::codex::texts;

/// Extracts end-of-line annotations from the parsed file. The file role selects the reference for
/// ordinary configuration or managed requirements. The file's path key determines the corresponding
/// item ID on the card.
pub(crate) fn labels(role: FileRole, file_key: &str, node: &Node) -> Vec<Label> {
    let domain = if role == FileRole::CodexRequirements {
        ConfigDomain::Requirements
    } else {
        ConfigDomain::Config
    };
    let table = texts::table(domain);
    let mut out = Vec::new();
    for row in rows(node, domain) {
        let member = row.member;
        let mut names = row.names();
        let item = key_item_id(file_key, &names);
        let key = super::doc_key(domain, &names, &member.value);
        // In [a.b], a is an implicit parent. Don't put its description on the table header for b.
        let implicit = member.value.members().is_some_and(|children| {
            children.iter().any(|child| {
                child.value.start < member.name_at.start
                    && child.name_at.start >= member.name_at.end
            })
        });
        if (key.is_some() && !implicit) || !table.has_keys_under(&names) {
            out.push(Label {
                at: member.name_at.clone(),
                key: key.map(|key| key.written.clone()),
                note: key.map(|key| &key.sentence),
                item: item.clone(),
            });
        }
        child_labels(&member.value, &mut names, domain, &item, &mut out);
    }
    out
}

/// Expands a value kept intact on the card into its documented fields. All annotations link back to
/// `item`. Field ranges come from the parse tree.
fn child_labels<'a>(
    node: &'a Node,
    names: &mut Vec<&'a str>,
    domain: ConfigDomain,
    item: &str,
    out: &mut Vec<Label>,
) {
    let table = texts::table(domain);
    match &node.value {
        Json::Object(members) if table.has_keys_under(names) => {
            for member in json::last_members(members) {
                names.push(&member.name);
                if let Some(key) = super::doc_key(domain, names, &member.value) {
                    out.push(Label {
                        at: member.name_at.clone(),
                        key: Some(key.written.clone()),
                        note: Some(&key.sentence),
                        item: item.to_owned(),
                    });
                }
                child_labels(&member.value, names, domain, item, out);
                names.pop();
            }
        }
        Json::Array(values) if table.has_keys_under(names) => {
            // The configuration reference uses two array notations. In skills.config.<index>.path
            // the index has its own segment. In rules.prefix_rules[].pattern it goes in brackets
            // after the field name.
            names.push("<index>");
            let indexed = table.has_keys_under(names);
            if !indexed {
                names.pop();
            }
            for value in values {
                child_labels(value, names, domain, item, out);
            }
            if indexed {
                names.pop();
            }
        }
        _ => {}
    }
}
