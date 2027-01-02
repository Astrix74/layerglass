//! Checks production module dependencies against ADR 0001 using explicit Rust paths and crate root
//! re-exports. Doesn't infer method receivers or expand macros.
#[path = "module_boundaries/paths.rs"]
mod paths;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

/// Lists only the layers each layer can use directly, in ADR 0001 order. `rules` and `search`
/// handle only reports, while `format` and `redact` handle only text. None can use layers that read
/// from disk.
fn allowed(layer: &str) -> &'static [&'static str] {
    match layer {
        "scan" => &[
            "search", "tools", "rules", "reading", "sessions", "agents", "sources", "catalog",
            "format", "redact", "fs", "model",
        ],
        "search" => &["tools", "rules", "catalog", "model"],
        "tools" => &[
            "rules", "reading", "sessions", "agents", "sources", "catalog", "format", "redact",
            "fs", "model",
        ],
        "reading" => &["sources", "fs", "format", "redact", "model"],
        "sessions" => &["sources", "fs", "redact", "model"],
        "agents" => &["model"],
        "sources" => &["fs", "format", "redact", "model"],
        "fs" => &["redact", "model"],
        "redact" => &["format", "model"],
        "rules" => &["catalog", "model"],
        "format" | "catalog" => &["model"],
        "model" => &[],
        _ => panic!("unregistered core layer {layer}"),
    }
}

/// Returns "source → target" for a reference that violates the order. Treats each of the seven
/// tools as a unit and identifies the target down to the referenced submodule.
fn dependency(owner: &str, target: &str, modules: &BTreeSet<String>) -> Option<String> {
    let from = owner.split("::").next().unwrap();
    let mut parts = target.split("::");
    let to = parts.next().unwrap();
    if from == to {
        // Only the registry can hold multiple tools. Importing all of `tools` would bypass this
        // restriction too.
        if let Some(name) = owner.strip_prefix("tools::") {
            let peer = parts.next().unwrap_or("*");
            if peer == "*"
                || (peer != name.split("::").next().unwrap()
                    && peer != "info"
                    && modules.contains(&format!("tools::{peer}")))
            {
                panic!(
                    "a tool references another tool or imports the entire registry ({owner} → {target})"
                );
            }
        }
        return None;
    }
    if allowed(from).contains(&to) {
        return None;
    }
    let source = if from == "tools" {
        owner.split("::").take(2).collect::<Vec<_>>().join("::")
    } else {
        owner.to_owned()
    };
    let mut dest = target;
    while !modules.contains(dest) {
        dest = dest
            .rsplit_once("::")
            .unwrap_or_else(|| panic!("can't resolve {target} referenced by {owner}"))
            .0;
    }
    Some(format!("{source} → {dest}"))
}

/// Enumerates source files, including modules compiled only on other platforms. Excludes the public
/// entry point lib.rs from the dependency rules.
fn sources(dir: &Path, prefix: &str, out: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        if !p.is_dir() && p.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let name = p.file_stem().unwrap().to_str().unwrap();
        let module = match (prefix, name) {
            ("", "lib") => continue,
            ("", _) => name.to_string(),
            (_, "mod") => prefix.to_string(),
            _ => format!("{prefix}::{name}"),
        };
        if p.is_dir() {
            sources(&p, &module, out);
        } else {
            allowed(module.split("::").next().unwrap());
            assert!(out.insert(module, fs::read_to_string(p).unwrap()).is_none());
        }
    }
}

#[test]
fn every_layer_uses_only_the_layers_below_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let lib = fs::read_to_string(root.join("lib.rs")).unwrap();
    assert!(
        !paths::tokens(&lib)
            .windows(2)
            .any(|pair| pair[0] == "fn" && pair[1] != "("),
        "functions at the crate root must also belong to a module covered by dependency checks"
    );
    let exports = paths::exports(&lib);
    let mut files = BTreeMap::new();
    sources(&root, "", &mut files);
    let modules = files.keys().cloned().collect::<BTreeSet<_>>();
    let mut actual = BTreeSet::new();
    for (owner, source) in files {
        for path in paths::dependencies(&owner, &source, &exports) {
            if let Some(edge) = dependency(&owner, &path, &modules) {
                actual.insert(edge);
            }
        }
    }
    assert!(
        actual.is_empty(),
        "a lower layer references a higher one. See ADR 0001 for the layer order\n{}",
        actual.into_iter().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn catches_nested_imports_relative_paths_and_direct_calls() {
    let exports = paths::exports("pub use scan::{Builder, open::read as load};");
    let code = r##"
    use crate::{tools::{alpha::Config,beta::Config as Foreign},model::Item};
    use super::super::beta;
    crate::tools::beta::read();
    // crate::tools::beta::ignored();
    let _="crate::tools::beta";
    let _=r#"crate::tools::beta"#;
    crate::load(); crate::Builder::new();
 "##;
    assert_eq!(
        paths::dependencies("tools::alpha::reader", code, &exports),
        [
            "tools::alpha::Config",
            "tools::beta::Config",
            "model::Item",
            "tools::beta",
            "tools::beta::read",
            "scan::open::read",
            "scan::Builder::new"
        ]
    );
    let modules = BTreeSet::from(
        [
            "model",
            "rules",
            "scan",
            "fs",
            "tools::alpha",
            "tools::beta",
        ]
        .map(String::from),
    );
    for peer in ["tools::beta::Config", "tools", "tools::*"] {
        assert!(
            std::panic::catch_unwind(|| dependency("tools::alpha::reader", peer, &modules))
                .is_err()
        );
    }
    for (owner, target) in [
        ("model", "scan::Builder"),
        ("fs", "rules"),
        ("catalog", "fs"),
        ("rules", "fs"),
    ] {
        assert!(dependency(owner, target, &modules).is_some());
    }
    assert!(dependency("tools::alpha", "tools::alpha::read", &modules).is_none());
    assert!(dependency("rules", "catalog::key", &modules).is_none());
}
