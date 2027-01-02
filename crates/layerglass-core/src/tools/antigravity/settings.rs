//! Lists personal settings from the catalog. Errors affect only settings under the same top-level
//! key. Checks shortcuts separately for each action. See
//! <https://antigravity.google/docs/settings/> and
//! <https://antigravity.google/docs/cli/reference/>.
use super::{schema, texts::SETTINGS};
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{Discovery, Fact, json::Document};
use serde_json::Value;

/// Shortcut actions that can't be disabled.
const PROTECTED: [&str; 3] = ["cli.enter", "cli.escape", "cli.exit"];

/// Built-in color themes. See `colorScheme` in the official settings schema.
const THEMES: [&str; 9] = [
    "terminal",
    "light",
    "solarized light",
    "colorblind-friendly light",
    "dark",
    "solarized dark",
    "colorblind-friendly dark",
    "tokyo night",
    "adaptive",
];

/// The kind a setting belongs to.
fn kind(key: &str) -> Category {
    match key {
        "permissions" | "toolPermission" => Category::Permissions,
        "customModelsConfig" | "model" | "modelProvider" | "orchestrator" => Category::Models,
        _ => Category::Settings,
    }
}

/// Flags other fields discarded along with a top-level key when it reverts to its default.
pub(super) fn apply(scan: &mut Discovery<'_>) -> Result<Option<Document>, usize> {
    let Some(file) = scan.register_file_index("settings.json", Category::Settings) else {
        return Ok(None);
    };
    if scan.catalog.files[file].problem.is_some() {
        scan.incomplete_source(file);
        return Err(file);
    }
    let doc = scan.json(file).ok_or(file)?;
    for (key, value) in doc.data.as_object().into_iter().flatten() {
        if key == "$schema" {
            continue;
        }
        let start = scan.catalog.files[file].facts.len();
        if !list(scan, file, &doc, &mut vec![key], value) {
            for fact in &mut scan.catalog.files[file].facts[start..] {
                if !matches!(fact.state, State::Invalid | State::Declared) {
                    fact.set(State::Disabled, Reason::InvalidSibling, None);
                }
            }
        }
    }
    Ok(Some(doc))
}

/// Lists nested keys as long as the catalog defines them. Returns whether the top-level setting can
/// be kept. Checks the remaining items even after an error.
fn list<'a>(
    scan: &mut Discovery<'_>,
    file: usize,
    doc: &Document,
    path: &mut Vec<&'a str>,
    value: &'a Value,
) -> bool {
    if SETTINGS.has_keys_under(path)
        && let Some(children) = value.as_object().filter(|map| !map.is_empty())
    {
        let mut valid = true;
        for (key, child) in children {
            path.push(key);
            valid &= list(scan, file, doc, path, child);
            path.pop();
        }
        return valid;
    }
    let name = path.join(".");
    let mut fact = Fact::new(
        kind(path[0]),
        &name,
        State::Selected,
        Reason::DeclaredHere,
        doc.at(path),
    );
    let mut valid = true;
    if let Some(key) = SETTINGS.find(path) {
        if key.written != name {
            fact.documented = Some(key.written.split('.').map(str::to_owned).collect());
        }
        let data = &doc.data;
        match path.as_slice() {
            ["hooks" | "mcpServers" | "enableTelemetry"] => {
                fact.set(State::Disabled, Reason::NotRead, None)
            }
            ["live", ..] if data.get("voice").is_some() => {
                fact.set(State::Overridden, Reason::HigherPriority, Some(file))
            }
            ["terminalTitle"] if has_title_script(data) => {
                fact.set(State::Overridden, Reason::HigherPriority, Some(file))
            }
            _ if !schema::valid(path, value, data) => {
                valid = false;
                fact.set(State::Invalid, Reason::InvalidDeclaration, None);
            }
            ["permissions", _]
                if value.as_array().is_some_and(|rules| {
                    !rules.is_empty() && !rules.iter().any(schema::permission)
                }) =>
            {
                fact.set(State::Invalid, Reason::InvalidDeclaration, None)
            }
            _ if switched_off(path, data) => {
                fact.set(State::Disabled, Reason::SwitchedOff, Some(file))
            }
            ["customModelsConfig", ..] => {
                fact.set(State::Unconfirmed, Reason::RuntimeRequired, None)
            }
            // Custom themes live in the `themes` directory. The program uses the default colors if
            // the theme is missing. We don't read theme files here.
            ["colorScheme" | "lightColorScheme" | "darkColorScheme"]
                if value.as_str().is_some_and(|name| !THEMES.contains(&name)) =>
            {
                fact.set(State::Unconfirmed, Reason::RuntimeRequired, None)
            }
            ["sandboxProxy", ..] if data["enableTerminalSandbox"] != true => {
                fact.set(State::Unconfirmed, Reason::RuntimeRequired, None)
            }
            _ => {}
        }
    } else {
        fact.set(State::Declared, Reason::LoadingNotChecked, None);
    }
    scan.record(file, fact);
    valid
}

/// Even a paused script takes precedence over the built-in title. An invalid title setting doesn't
/// enter the comparison. See
/// <https://github.com/google-antigravity/antigravity-cli/blob/d7c413c4/CHANGELOG.md#L9>.
fn has_title_script(data: &Value) -> bool {
    let title = &data["title"];
    title["command"]
        .as_str()
        .is_some_and(|command| !command.is_empty())
        && schema::valid(&["title"], title, data)
}

/// Checks the same file for disabled dependencies. Automatic mode can enable the sandbox on its
/// own. See <https://antigravity.google/docs/settings/>.
fn switched_off(path: &[&str], data: &Value) -> bool {
    match path {
        [top @ ("statusLine" | "title"), child] => {
            *child != "enabled" && data[top]["enabled"] == false
        }
        ["customModelsConfig", ..] => data["modelProvider"] != "gemini",
        ["lightColorScheme" | "darkColorScheme"] => data["colorScheme"] != "adaptive",
        ["permissions", "allow"] => data["toolPermission"] == "strict",
        ["vimInsertFirst"] => data["editorMode"] != "vim",
        ["copyOnSelect"] => data["altScreenMode"] == "never",
        ["clearScrollbackOnResize"] => data["altScreenMode"] == "always",
        ["sandboxProxy", ..] => {
            data["enableTerminalSandbox"] != true
                && matches!(
                    data["agentMode"].as_str(),
                    Some("" | "plan" | "accept-edits")
                )
        }
        _ => false,
    }
}

/// Registers `keybindings.json` at the current level. Each row gives one action and its key
/// bindings. An empty list disables the default bindings.
pub(super) fn shortcuts(scan: &mut Discovery<'_>) {
    let Some(file) = scan.register_file_index("keybindings.json", Category::KeyboardShortcuts)
    else {
        return;
    };
    if scan.catalog.files[file].problem.is_some() {
        scan.incomplete_source(file);
        return;
    }
    let Some(doc) = scan.json(file) else {
        return;
    };
    for (action, keys) in doc.data.as_object().into_iter().flatten() {
        if action == "$schema" {
            continue;
        }
        let location = doc.at(&[action]);
        let mut fact = Fact::new(
            Category::KeyboardShortcuts,
            action,
            State::Selected,
            Reason::DeclaredHere,
            location,
        );
        let keys: Option<Vec<&str>> = keys
            .as_array()
            .and_then(|keys| keys.iter().map(Value::as_str).collect());
        match keys {
            None => fact.set(State::Invalid, Reason::InvalidDeclaration, None),
            Some(keys)
                if (keys.is_empty() && PROTECTED.contains(&action.as_str()))
                    || keys.iter().any(|key| unsupported(key)) =>
            {
                fact.set(State::Invalid, Reason::InvalidDeclaration, None);
            }
            Some(keys) if keys.is_empty() => {
                fact.set(State::Disabled, Reason::DeclaredHere, None);
            }
            Some(_) => {}
        }
        scan.record(file, fact);
    }
}

/// These modifiers are unavailable for custom shortcuts. See
/// <https://github.com/google-antigravity/antigravity-cli/blob/d7c413c4/CHANGELOG.md#L42>.
fn unsupported(key: &str) -> bool {
    key.split('+').any(|part| {
        ["meta", "hyper", "super"]
            .iter()
            .any(|modifier| part.eq_ignore_ascii_case(modifier))
    })
}
