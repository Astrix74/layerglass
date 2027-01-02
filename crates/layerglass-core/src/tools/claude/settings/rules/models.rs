//! Model lists and per-model options. File precedence determines whether a top-level option or a
//! model's own value wins. Within the same file, the model's value wins. See modelSettings and
//! effortLevel in settings-reference.

use super::{Member, Value};
use crate::model::Source;

/// A model snapshot suffix consists of a hyphen followed by eight digits representing the date.
const SNAPSHOT_SUFFIX_BYTES: usize = 9;

/// Applies model-specific rules to the merged settings. Each leaf retains the location in the file
/// that actually determines its value.
pub(super) fn resolve<'a>(value: &mut Value<'a>, layers: &[Value<'a>]) {
    if let Some(managed) = layers
        .iter()
        .find(|layer| layer.document.source == Source::Managed)
    {
        if let Some(models) = managed.get("availableModels") {
            value.replace(&["availableModels"], models, managed);
        }
        if let Some(enforce) = managed.get("enforceAvailableModels") {
            value.replace(&["enforceAvailableModels"], enforce, managed);
        } else {
            value.remove(&["enforceAvailableModels"]);
        }
    }
    let Some(models) = value
        .members
        .iter_mut()
        .find(|member| member.written.name == "modelSettings")
    else {
        return;
    };
    for model in &mut models.value.members {
        for key in ["effortLevel", "autoCompactWindow"] {
            let chosen = layers.iter().find_map(|layer| {
                let own = layer
                    .get("modelSettings")
                    .and_then(|all| all.get(&model.written.name));
                own.and_then(|settings| {
                    settings
                        .members
                        .iter()
                        .find(|member| member.written.name == key)
                })
                .or_else(|| {
                    (key != "effortLevel"
                        || layer.document.source != Source::User
                        || legacy_effort(&model.written.name))
                    .then(|| {
                        layer
                            .members
                            .iter()
                            .find(|member| member.written.name == key)
                    })
                    .flatten()
                })
            });
            if let Some(chosen) = chosen {
                replace_option(&mut model.value, chosen);
            }
        }
        cap(&mut model.value, layers, &model.written.name);
        models.value.original &= model.value.original;
    }
    value.original &= models.value.original;
}

/// Models for which Claude Code officially retains the user's legacy top-level effort setting. The
/// list for the 5 series was also checked against the `Ne` table in the local installation of
/// Claude Code 2.1.322.
fn legacy_effort(model: &str) -> bool {
    [
        "claude-opus-4",
        "claude-sonnet-4",
        "claude-haiku-4",
        "claude-3",
    ]
    .iter()
    .any(|name| model.starts_with(name))
        || [
            "claude-sonnet-5",
            "claude-opus-5",
            "claude-fable-5",
            "claude-fable-5-1",
            "claude-mythos-5",
            "claude-mythos-5-1",
        ]
        .iter()
        .any(|name| {
            model == *name
                || model.strip_prefix(name).is_some_and(|suffix| {
                    suffix.len() == SNAPSHOT_SUFFIX_BYTES
                        && suffix.starts_with('-')
                        && suffix[1..].bytes().all(|byte| byte.is_ascii_digit())
                })
        })
}

/// Uses each source's cap for the model, falling back to that source's top-level cap if absent.
/// Then takes the lowest cap across sources.
fn cap<'a>(value: &mut Value<'a>, layers: &[Value<'a>], model: &str) {
    let chosen = layers
        .iter()
        .filter_map(|layer| cap_in(layer, model))
        .filter_map(|member| effort(member.value.text()?).map(|rank| (rank, member)))
        .min_by_key(|(rank, _)| *rank);
    if let Some((_, chosen)) = chosen {
        replace_option(value, chosen);
    }
}

/// Returns one source's cap for the given model. A model entry can specify `max` to exempt the
/// model from that source's top-level cap. See
/// <https://code.claude.com/docs/en/settings-reference#maxeffortlevel>.
fn cap_in<'a, 'v>(layer: &'v Value<'a>, model: &str) -> Option<&'v Member<'a>> {
    [
        layer.get("modelSettings").and_then(|all| all.get(model)),
        Some(layer),
    ]
    .into_iter()
    .flatten()
    .find_map(|settings| {
        settings.members.iter().find(|member| {
            member.written.name == "maxEffortLevel"
                && member.value.text().and_then(effort).is_some()
        })
    })
}

/// Replaces a model option with the original member that takes precedence. An unchanged node keeps
/// its identity in the source text. A container moved from elsewhere counts as a synthesized value.
fn replace_option<'a>(value: &mut Value<'a>, chosen: &Member<'a>) {
    if value.get(&chosen.written.name).is_some_and(|current| {
        current.document.key == chosen.value.document.key
            && std::ptr::eq(current.node, chosen.value.node)
    }) {
        return;
    }
    value.original = false;
    if let Some(member) = value
        .members
        .iter_mut()
        .find(|member| member.written.name == chosen.written.name)
    {
        *member = chosen.clone();
    } else {
        value.members.push(chosen.clone());
    }
}

/// Ranks effort values. A smaller number means a stricter cap.
pub(super) fn effort(text: &str) -> Option<usize> {
    ["low", "medium", "high", "xhigh", "max"]
        .iter()
        .position(|level| *level == text)
}

/// Applies each managed source's model overrides to its top-level cap before placing the lowest cap
/// in the shared managed layer. Fills in missing paths from sources that specify the model entry.
/// Each leaf still points to the file that determines the cap.
pub(super) fn managed_caps<'a>(result: &mut Value<'a>, sources: &[Value<'a>]) {
    let mut names = Vec::new();
    for source in sources {
        for model in source
            .get("modelSettings")
            .into_iter()
            .flat_map(|models| &models.members)
            .filter(|model| model.value.get("maxEffortLevel").is_some())
        {
            if !names.contains(&model.written.name.as_str()) {
                names.push(model.written.name.as_str());
            }
        }
    }
    for name in names {
        let path = ["modelSettings", name, "maxEffortLevel"];
        let Some(template) = sources
            .iter()
            .find(|source| source.at_path(&path).is_some())
        else {
            continue;
        };
        let chosen = sources
            .iter()
            .filter_map(|source| cap_in(source, name))
            .filter_map(|member| effort(member.value.text()?).map(|rank| (rank, member)))
            .min_by_key(|(rank, _)| *rank);
        if let Some((_, chosen)) = chosen {
            result.replace(&path, &chosen.value, template);
        }
    }
}
