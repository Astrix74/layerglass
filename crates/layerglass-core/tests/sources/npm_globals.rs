//! For global npm packages, the version comes from the top level of the manifest. With multiple
//! Node installations, the version manager's default takes precedence.

use crate::fixtures::Fixture;
use layerglass_core::scan;

const MISE: &str = ".local/share/mise/installs/node";
const NVM: &str = ".nvm/versions/node";

/// Places a Codex manifest in the global package directory `folder`.
fn codex(f: &Fixture, folder: &str, version: &str) {
    f.home(
        &format!("{folder}/@openai/codex/package.json"),
        &format!(r#"{{"name":"@openai/codex","version":"{version}"}}"#),
    );
}

/// The default client's version after scanning.
fn version(f: &Fixture) -> Option<String> {
    let scan = scan(&f.roots);
    let codex = &scan.installations()[1];
    assert_eq!(codex.name, "Codex");
    codex.version.clone()
}

/// Installs one copy under each of three Node versions and sets each package version to the
/// corresponding Node major version.
fn three_nodes(f: &Fixture, installs: &str, prefix: &str) {
    for node in ["18.20.4", "22.1.0", "24.3.0"] {
        let major = node.split('.').next().unwrap();
        codex(
            f,
            &format!("{installs}/{prefix}{node}/lib/node_modules"),
            &format!("0.{major}.0"),
        );
    }
}

#[test]
fn the_version_is_the_outermost_field() {
    let f = Fixture::new();
    f.home(
        ".npm-global/lib/node_modules/@openai/codex/package.json",
        r#"{"name":"@openai/codex","engines":{"version":"9.9.9"},"version":"0.180.0"}"#,
    );
    assert_eq!(version(&f).as_deref(), Some("0.180.0"));
}

#[test]
fn mise_uses_the_node_from_its_configuration() {
    let f = Fixture::new();
    three_nodes(&f, MISE, "");
    assert_eq!(version(&f).as_deref(), Some("0.24.0"));
    for written in [
        "node = '22'",
        "node = ['22', '18']",
        "node = { version = '22' }",
        "node = '22.1.0'",
    ] {
        f.home(".config/mise/config.toml", &format!("[tools]\n{written}\n"));
        assert_eq!(version(&f).as_deref(), Some("0.22.0"), "{written}");
    }
    // The alias is a symbolic link created by mise.
    f.link(&f.path(&format!("{MISE}/18.20.4")), &format!("{MISE}/lts"));
    f.home(".config/mise/config.toml", "[tools]\nnode = 'lts'\n");
    assert_eq!(version(&f).as_deref(), Some("0.18.0"));
    // An uninstalled version doesn't affect the order.
    f.home(".config/mise/config.toml", "[tools]\nnode = '../..'\n");
    assert_eq!(version(&f).as_deref(), Some("0.24.0"));
}

#[test]
fn nvm_follows_its_default_alias() {
    let f = Fixture::new();
    three_nodes(&f, NVM, "v");
    f.home(".nvm/alias/lts/*", "lts/jod\n");
    f.home(".nvm/alias/lts/jod", "v22.1.0\n");
    for (alias, expected) in [
        ("18", "0.18.0"),
        ("v22.1", "0.22.0"),
        ("lts/*", "0.22.0"),
        ("node", "0.24.0"),
        ("2", "0.24.0"),
        ("default", "0.24.0"),
        ("../../secret", "0.24.0"),
    ] {
        f.home(".nvm/alias/default", &format!("{alias}\n"));
        assert_eq!(version(&f).as_deref(), Some(expected), "{alias}");
    }
}

#[test]
fn bun_and_pnpm_keep_their_own_global_packages() {
    let f = Fixture::new();
    codex(&f, "Library/pnpm/global/v11/1f2e/node_modules", "0.11.0");
    assert_eq!(version(&f).as_deref(), Some("0.11.0"));
    codex(&f, ".bun/install/global/node_modules", "0.12.0");
    let scan = scan(&f.roots);
    let clients = &scan.installations()[1].clients;
    let versions: Vec<_> = clients
        .iter()
        .filter_map(|client| client.version.as_deref())
        .collect();
    assert_eq!(versions, ["0.12.0", "0.11.0"]);
}
