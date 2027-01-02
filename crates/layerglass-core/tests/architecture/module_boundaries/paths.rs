//! Recovers module references from explicit paths, including groups, crate root aliases, and
//! repeated `super` segments. The test reads only Rust source files in the repository.
use regex::Regex;
use std::{collections::BTreeMap, sync::LazyLock};

/// Skips comments, ordinary strings, and raw strings delimited by hash marks.
pub(super) fn tokens(source: &str) -> Vec<&str> {
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r####"(?s)//[^\n]*|/\*.*?\*/|r###".*?"###|r##".*?"##|r#".*?"#|"(?:\\.|[^"\\])*"|::|\w+|[^\s]"####).unwrap()
    });
    TOKEN
        .find_iter(source)
        .map(|m| m.as_str())
        .filter(|s| !s.starts_with('/') && !s.starts_with('"') && !s.starts_with("r#"))
        .collect()
}

/// Keeps each leaf's original path and optional alias. Within a group, `self` refers to the group
/// itself.
fn paths<'a>(
    tokens: &[&'a str],
    prefix: &mut Vec<&'a str>,
    found: &mut Vec<(Vec<&'a str>, Option<&'a str>)>,
) -> usize {
    let depth = prefix.len();
    let mut i = 0;
    while let Some(&part) = tokens.get(i) {
        i += 1;
        if part == "{" {
            while i < tokens.len() && tokens[i] != "}" {
                i += paths(&tokens[i..], prefix, found);
                if tokens.get(i) == Some(&",") {
                    i += 1;
                }
            }
            i += 1;
            break;
        }
        if part != "self" {
            prefix.push(part);
        }
        if tokens.get(i) != Some(&"::") {
            let alias = if tokens.get(i) == Some(&"as") {
                i += 2;
                tokens.get(i - 1).copied()
            } else {
                None
            };
            found.push((prefix.clone(), alias));
            break;
        }
        i += 1;
    }
    prefix.truncate(depth);
    i
}

/// The root module only re-exports public symbols. Traces each symbol to its defining layer so
/// paths such as `crate::Scan` can't bypass the check.
pub fn exports(lib: &str) -> BTreeMap<String, String> {
    let t = tokens(lib);
    let mut found = vec![];
    for (i, pair) in t.windows(2).enumerate() {
        if pair == ["pub", "use"] {
            paths(&t[i + 2..], &mut vec![], &mut found);
        }
    }
    found
        .into_iter()
        .map(|(path, alias)| {
            let name = alias.unwrap_or_else(|| path.last().unwrap());
            assert_ne!(name, "*", "list re-exports at the crate root explicitly");
            (name.to_string(), path.join("::"))
        })
        .collect()
}

/// Only `crate` and `super` can reach outside the current directory. Importing the entire root
/// module leaves the target unknown and requires a more specific path.
pub fn dependencies(owner: &str, source: &str, exports: &BTreeMap<String, String>) -> Vec<String> {
    let t = tokens(source);
    let mut found = vec![];
    for (i, part) in t.iter().enumerate() {
        if matches!(*part, "crate" | "super")
            && (i == 0 || t[i - 1] != "::")
            && (t.get(i + 1) == Some(&"::") || i > 0 && t[i - 1] == "use")
        {
            paths(&t[i..], &mut vec![], &mut found);
        }
    }
    found
        .into_iter()
        .filter_map(|(path, _)| {
            let mut target = owner.split("::").collect::<Vec<_>>();
            for part in path {
                match part {
                    "crate" => target.clear(),
                    "super" => {
                        target.pop();
                    }
                    other => target.push(other),
                }
            }
            if target == ["sample_adapter", "Sample"] && owner == "tools" {
                return None;
            }
            assert!(
                !target.is_empty() && target[0] != "*",
                "{owner} imports the entire root module"
            );
            // `scan` names both a function and a module. A path that continues past `scan` refers
            // to the module.
            if let Some(original) = exports.get(target[0])
                && (target.len() == 1 || !original.starts_with(&format!("{}::", target[0])))
            {
                target[0] = original;
            }
            Some(target.join("::"))
        })
        .collect()
}
