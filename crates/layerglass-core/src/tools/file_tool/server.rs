//! Extracts connection details from one MCP server's configuration. Leaves unused fields in their
//! original order for the detail column.
use crate::format::json::{Json, Node};
use crate::model::{Field, Value, declaration::ServerContent};
use crate::reading::JsonFile;
use crate::sources::declarations::ServerKeys;

impl ServerKeys {
    /// Excludes a field from the list of unused fields only after reading its value successfully.
    pub(super) fn read(&self, read: &JsonFile<'_>, node: &Node) -> (ServerContent, Vec<Field>) {
        let mut used = Vec::new();
        let mut server = ServerContent {
            default_transport: false,
            transport: take(node, self.transport, &mut used, |v| read.text(Some(v))),
            command: self.command_line(read, node, &mut used),
            url: take(node, self.url, &mut used, |v| read.text(Some(v))),
            env: take(node, self.env, &mut used, |v| object(read, v)),
            headers: take(node, &[self.headers], &mut used, |v| object(read, v)),
        };
        if !self.transport.iter().any(|key| node.get(key).is_some()) {
            server.transport = self.default_transport(node).map(str::to_owned);
            server.default_transport = server.transport.is_some();
        }
        (server, read.fields(node, &used))
    }

    /// Recognizes only one unambiguous form at a time. Avoids guessing the transport when fields
    /// conflict, values are empty or types are wrong.
    fn default_transport(&self, node: &Node) -> Option<&'static str> {
        let command = node.get(self.command);
        let url = self.url.iter().find_map(|key| node.get(key));
        let valid = |value: &Node| value.as_str().is_some_and(|s| !s.trim().is_empty());
        match (command, url) {
            (Some(program), None) if valid(program) => self.command_transport,
            (None, Some(address)) if valid(address) => self.url_transport,
            _ => None,
        }
    }

    /// Joins the program and arguments with spaces. Ignores arguments if the program is invalid and
    /// shows only the program if the argument list is invalid.
    fn command_line(
        &self,
        read: &JsonFile<'_>,
        node: &Node,
        used: &mut Vec<&'static str>,
    ) -> Option<String> {
        let Some(args) = self.args else {
            return take(node, &[self.command], used, |v| {
                let words = words(read, v)?;
                (!words.is_empty()).then(|| words.join(" "))
            });
        };
        let program = take(node, &[self.command], used, |v| read.text(Some(v)))?;
        let mut command = vec![program];
        if let Some(args) = take(node, &[args], used, |v| words(read, v)) {
            command.extend(args);
        }
        Some(command.join(" "))
    }
}

/// Looks up a field, reads it as the required type and records the name actually used on success.
fn take<T>(
    node: &Node,
    names: &[&'static str],
    used: &mut Vec<&'static str>,
    parse: impl FnOnce(&Node) -> Option<T>,
) -> Option<T> {
    let (name, value) = names
        .iter()
        .find_map(|&name| Some((name, node.get(name)?)))?;
    let result = parse(value)?;
    used.push(name);
    Some(result)
}

/// Environment variables and request headers are both key-value maps.
fn object(read: &JsonFile<'_>, node: &Node) -> Option<Value> {
    node.members()?;
    Some(read.value(node))
}

/// Requires all arguments to be strings. Otherwise preserves the entire list for inspection.
fn words(read: &JsonFile<'_>, node: &Node) -> Option<Vec<String>> {
    let Json::Array(items) = &node.value else {
        return None;
    };
    items.iter().map(|item| read.text(Some(item))).collect()
}
