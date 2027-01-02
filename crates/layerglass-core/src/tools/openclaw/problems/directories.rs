//! Checks directory paths to find avatars outside the workspace and agents sharing a state
//! directory.
use super::super::includes::Config;
use super::super::merged::Node;
use super::super::{agent_settings, agents, places::Places};
use crate::sources::Discovery;

/// An avatar can be an HTTP URL, a data URI, or a path inside the agent's workspace. Compares
/// normalized paths without opening images.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/validation-core.ts#L214-L267>
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/shared/avatar-policy.ts#L19-L54>
pub(super) fn avatars(
    scan: &Discovery<'_>,
    root: &Node,
    places: &Places,
    refused: &mut Vec<Vec<String>>,
) {
    let Some(entries) = root.at(&["agents", "entries"]) else {
        return;
    };
    let defaults = root.at(&["agents", "defaults"]);
    let sole = entries.members().nth(1).is_none();
    for (id, entry) in entries.members() {
        let Some(avatar) = entry
            .at(&["identity", "avatar"])
            .and_then(Node::text)
            .map(str::trim)
        else {
            continue;
        };
        if avatar.is_empty() || avatar.contains("${") {
            continue;
        }
        let scheme = avatar.split_once(':').filter(|(prefix, _)| {
            prefix.starts_with(|c: char| c.is_ascii_alphabetic())
                && prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
        });
        if let Some((protocol, tail)) = scheme
            && (protocol.eq_ignore_ascii_case("data")
                || ((protocol.eq_ignore_ascii_case("http")
                    || protocol.eq_ignore_ascii_case("https"))
                    && tail.starts_with("//")))
        {
            continue;
        }
        let drive = scheme.is_some_and(|(s, tail)| s.len() == 1 && tail.starts_with(['/', '\\']));
        let outside = || {
            agents::workspace(scan, defaults, places, id, entry, sole)
                .is_ok_and(|dir| !scan.roots.resolve(avatar, &dir).starts_with(dir))
        };
        if avatar.starts_with('~') || (scheme.is_some() && !drive) || outside() {
            refused.push(vec![
                "agents".into(),
                "entries".into(),
                id.into(),
                "identity".into(),
                "avatar".into(),
            ]);
        }
    }
}

/// Agents can't share a state directory. Checks the volume's case sensitivity only when directory
/// names match after case folding.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/agent-dirs.ts#L57-L88>
pub(super) fn duplicates(
    scan: &mut Discovery<'_>,
    config: &Config,
    places: &Places,
    refused: &mut Vec<Vec<String>>,
) {
    let Some(entries) = config.root.at(&["agents", "entries"]) else {
        return;
    };
    let mut ids: Vec<_> = entries
        .members()
        .take(crate::sources::references::MAX_INCLUDES)
        .map(|(name, _)| name)
        .collect();
    // Bindings can refer to `main` even when it's absent from the roster. All other IDs must appear
    // in the roster.
    // <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/config/zod-schema.ts#L35-L45>
    if !ids.iter().any(|id| id.eq_ignore_ascii_case("main"))
        && config.root.get("bindings").is_some_and(|bindings| {
            bindings
                .items()
                .iter()
                .any(|b| b.get("agentId").and_then(Node::text) == Some("main"))
        })
    {
        ids.push("main");
    }
    if ids.len() < 2 {
        return;
    }
    let mut seen = std::collections::HashMap::<String, Vec<_>>::new();
    let mut duplicates = std::collections::BTreeSet::new();
    for name in ids {
        let Ok(dir) = agent_settings::home(scan, config, name, places) else {
            continue;
        };
        let Some(dir) = crate::fs::paths::follow(&dir) else {
            continue;
        };
        let group = seen
            .entry(dir.to_string_lossy().to_lowercase())
            .or_default();
        for (other, path) in group.iter() {
            if path == &dir || ignores_case(&dir) {
                duplicates.insert(*other);
                duplicates.insert(name);
                break;
            }
        }
        group.push((name, dir));
    }
    for name in duplicates {
        if entries.get(name).is_none() {
            continue;
        }
        let mut path = vec!["agents".into(), "entries".into(), name.to_owned()];
        if entries.at(&[name, "agentDir"]).is_some() {
            path.push("agentDir".into());
        }
        refused.push(path);
    }
}

/// Opens an existing parent directory using two spellings that differ in case and compares the
/// directory identities to see if both paths resolve to the same place.
/// <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/infra/path-case.ts>
fn ignores_case(dir: &std::path::Path) -> bool {
    use crate::sources::text::FileStamp;
    let stamp = |path: &std::path::Path| {
        let file = crate::fs::read_scope::open_local_directory(path).ok()?;
        FileStamp::from_file(path.to_owned(), &file).ok()
    };
    for ancestor in dir.ancestors() {
        let Some(name) = ancestor.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let other = if name.to_ascii_lowercase() == name {
            name.to_ascii_uppercase()
        } else {
            name.to_ascii_lowercase()
        };
        if other == name {
            continue;
        }
        if let Some(original) = stamp(ancestor) {
            return stamp(&ancestor.with_file_name(other))
                .is_some_and(|alternate| original.identity() == alternate.identity());
        }
    }
    cfg!(any(target_os = "macos", windows))
}
