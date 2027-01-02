//! Reads the command, event and matcher from the action. The event falls back to the path and the
//! matcher to the enclosing group.
use crate::format::json::{Json, Node, Step};
use crate::model::{Field, declaration::HookContent};
use crate::reading::{JsonFile, hook_handlers};

/// An error location can point to an invalid field within the action. Value lookup still starts at
/// the action itself.
pub(super) fn action_path(path: &[Step]) -> &[Step] {
    if let [Step::Name(key), Step::Place(_), ..] = path
        && key == "hooks"
    {
        return &path[..2];
    }
    path
}

/// Omits text already shown in the action from the field list. Retains the original values of
/// fields with the wrong type.
pub(super) fn read(read: &JsonFile<'_>, path: &[Step], node: &Node) -> (HookContent, Vec<Field>) {
    let group = match path {
        [parent @ .., Step::Name(key), Step::Place(_)]
            if key == "hooks" && matches!(parent.last(), Some(Step::Place(_))) =>
        {
            read.node.at(parent)
        }
        _ => None,
    };
    let mut used = Vec::new();
    let mut take = |key| {
        let text = read.text(node.get(key))?;
        used.push(key);
        Some(text)
    };
    let event = take("event").unwrap_or_else(|| {
        path.iter()
            .rev()
            .find_map(|step| match step {
                Step::Name(name) if name != "hooks" => Some(crate::redact::mask(name)),
                _ => None,
            })
            .unwrap_or_default()
    });
    let direct = take("matcher");
    let mut skip = vec!["hooks"];
    let matcher = direct.or_else(|| {
        let matcher = read.text(group?.get("matcher"))?;
        skip.push("matcher");
        Some(matcher)
    });
    let handler = take("type").unwrap_or_else(|| "command".into());
    let args = node.get("args").filter(|node| {
        handler == "process" && matches!(&node.value,Json::Array(items) if items.iter().all(|item| item.as_str().is_some()))
    });
    let (runs, main) = hook_handlers::runs(
        read,
        node,
        &handler,
        args.filter(|_| node.get("command").and_then(Node::as_str).is_some()),
    );
    if main != "type" && node.get(main).and_then(Node::as_str).is_some() {
        used.push(main);
        if args.is_some() {
            used.push("args");
        }
    }
    let mut fields = read.fields(node, &used);
    if let Some(parent) = group {
        fields.extend(read.fields(parent, &skip));
    }
    (
        HookContent {
            event,
            matcher,
            handler,
            runs,
            requirements: None,
        },
        fields,
    )
}
