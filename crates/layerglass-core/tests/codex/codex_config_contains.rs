//! Each file's declarations determine which items its configuration rows contain. Plugin switches
//! link to the source row that takes effect.

use crate::fixtures::Fixture;
use layerglass_core::model::{ConfigDomain, Detail, Item, KindId, Setup, ToolId, UseHow};
use layerglass_core::{Scan, scan};

fn setup(scanned: &Scan) -> &Setup {
    &scanned
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0]
}

/// The named table row shown for the specified configuration file.
fn config_row<'a>(scanned: &'a Scan, domain: ConfigDomain, suffix: &str, name: &str) -> &'a Item {
    let configuration = setup(scanned)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexConfig)
        .expect("configuration");
    configuration
        .items
        .iter()
        .find(|item| {
            item.name == name
                && matches!(&item.detail, Detail::ConfigKey(key) if key.domain == domain)
                && scanned
                    .report()
                    .files
                    .iter()
                    .any(|file| file.id == item.file && file.path.ends_with(suffix))
        })
        .expect("configuration row")
}

/// Returns the plugin names in the `plugins` row in scanner order.
fn held_plugins(scanned: &Scan, domain: ConfigDomain, suffix: &str) -> Vec<String> {
    let row = config_row(scanned, domain, suffix, "plugins");
    let Detail::ConfigKey(key) = &row.detail else {
        unreachable!()
    };
    key.uses
        .iter()
        .filter(|usage| usage.how == UseHow::Has)
        .map(|usage| usage.text.clone())
        .collect()
}

/// Creates a plugin with a manifest in the temporary cache.
fn installed(fixture: &Fixture, name: &str) {
    fixture.home(
        &format!(".codex/plugins/cache/market/{name}/1.0.0/.codex-plugin/plugin.json"),
        &format!(r#"{{"name":"{name}","version":"1.0.0"}}"#),
    );
}

/// Checks that both the item and file for a plugin switch point to the expected original
/// configuration row.
fn assert_switch_source(scanned: &Scan, plugin_id: &str, suffix: &str) {
    let plugins = setup(scanned)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexPlugins)
        .expect("plugins");
    let plugin = plugins
        .items
        .iter()
        .find_map(|item| match &item.detail {
            Detail::Plugin(plugin) if plugin.plugin_id == plugin_id => Some(plugin),
            _ => None,
        })
        .expect("plugin");
    let row = config_row(scanned, ConfigDomain::Config, suffix, "plugins");
    assert_eq!(plugin.switches.len(), 1);
    assert_eq!(plugin.switches[0].item.as_ref(), Some(&row.id));
    assert_eq!(plugin.switches[0].file.as_ref(), Some(&row.file));
}

#[test]
fn a_requirement_allowlist_does_not_contain_plugins_from_ordinary_config() {
    let fixture = Fixture::new();
    fixture.home(
        ".codex/config.toml",
        "[plugins.\"allowed@market\"]\nenabled=true\n[plugins.\"unrelated@market\"]\nenabled=true\n",
    );
    fixture.system(
        "etc/codex/requirements.toml",
        "[plugins.\"allowed@market\".mcp_servers.docs.identity]\ncommand=\"node\"\n",
    );
    let scanned = scan(&fixture.roots);
    assert!(held_plugins(&scanned, ConfigDomain::Requirements, "requirements.toml").is_empty());
}

#[test]
fn each_configuration_layer_contains_its_own_plugin_entries() {
    let fixture = Fixture::new();
    fixture.home(
        ".codex/config.toml",
        "[plugins.\"personal@market\"]\nenabled=true\n",
    );
    fixture.system(
        "etc/codex/config.toml",
        "[plugins.\"system@market\"]\nenabled=true\n",
    );
    let scanned = scan(&fixture.roots);
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "~/.codex/config.toml"),
        ["personal"]
    );
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "etc/codex/config.toml"),
        ["system"]
    );
    assert_switch_source(&scanned, "personal@market", "~/.codex/config.toml");
    assert_switch_source(&scanned, "system@market", "etc/codex/config.toml");
}

#[test]
fn the_global_feature_switch_does_not_add_other_plugins_to_the_plugins_table() {
    let fixture = Fixture::new();
    fixture.home(
        ".codex/config.toml",
        "[features]\nplugins=false\n[plugins.\"named@market\"]\nenabled=true\n",
    );
    installed(&fixture, "unrelated");
    let scanned = scan(&fixture.roots);
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "config.toml"),
        ["named"]
    );
}

#[test]
fn the_default_plugin_switch_keeps_links_to_the_plugins_it_controls() {
    let fixture = Fixture::new();
    fixture.home(
        ".codex/config.toml",
        "[plugins._default]\nenabled=true\n[plugins.'first@market']\n[plugins.'second@market']\n",
    );
    installed(&fixture, "first");
    installed(&fixture, "second");
    let scanned = scan(&fixture.roots);
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "config.toml"),
        ["first", "second"]
    );
    assert_switch_source(&scanned, "first@market", "config.toml");
    assert_switch_source(&scanned, "second@market", "config.toml");
}

#[test]
fn an_overridden_default_has_no_links_to_plugins_controlled_by_another_layer() {
    let fixture = Fixture::new();
    fixture.system(
        "etc/codex/config.toml",
        "[plugins._default]\nenabled=true\n",
    );
    fixture.home(
        ".codex/config.toml",
        "[plugins._default]\nenabled=false\n[plugins.'first@market']\n",
    );
    installed(&fixture, "first");
    let scanned = scan(&fixture.roots);
    assert!(held_plugins(&scanned, ConfigDomain::Config, "etc/codex/config.toml").is_empty());
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "~/.codex/config.toml"),
        ["first"]
    );
    assert_switch_source(&scanned, "first@market", "~/.codex/config.toml");
}

#[test]
fn a_default_overridden_by_the_feature_switch_does_not_claim_unlisted_plugins() {
    let fixture = Fixture::new();
    fixture.home(
        ".codex/config.toml",
        "[features]\nplugins=false\n[plugins._default]\nenabled=true\n[plugins.\"named@market\"]\nenabled=true\n",
    );
    installed(&fixture, "unrelated");
    let scanned = scan(&fixture.roots);
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "config.toml"),
        ["named"]
    );
}

#[test]
fn an_explicit_plugin_remains_in_each_table_that_declares_it() {
    let fixture = Fixture::new();
    fixture.system(
        "etc/codex/config.toml",
        "[plugins.\"shared@market\"]\nenabled=true\n",
    );
    fixture.home(
        ".codex/config.toml",
        "[plugins.\"shared@market\"]\nenabled=false\n",
    );
    let scanned = scan(&fixture.roots);
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "etc/codex/config.toml"),
        ["shared"]
    );
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "~/.codex/config.toml"),
        ["shared"]
    );
    assert_switch_source(&scanned, "shared@market", "~/.codex/config.toml");
}

#[test]
fn a_merged_plugin_switch_links_to_the_file_that_wrote_enabled() {
    let fixture = Fixture::new();
    fixture.system(
        "etc/codex/config.toml",
        "[plugins.\"shared@market\"]\nenabled=true\n",
    );
    fixture.home(
        ".codex/config.toml",
        "[plugins.\"shared@market\"]\ncustom=\"personal\"\n",
    );
    let scanned = scan(&fixture.roots);
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "etc/codex/config.toml"),
        ["shared"]
    );
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "~/.codex/config.toml"),
        ["shared"]
    );
    assert_switch_source(&scanned, "shared@market", "etc/codex/config.toml");
}

#[test]
fn a_plugin_without_enabled_still_links_to_its_existing_configuration_row() {
    let fixture = Fixture::new();
    fixture.home(
        ".codex/config.toml",
        "[plugins.\"bare@market\"]\ncustom=true\n",
    );
    let scanned = scan(&fixture.roots);
    assert_eq!(
        held_plugins(&scanned, ConfigDomain::Config, "config.toml"),
        ["bare"]
    );
    assert_switch_source(&scanned, "bare@market", "config.toml");
}

#[test]
fn inline_requirement_hooks_keep_their_links_to_declared_handlers() {
    let fixture = Fixture::new();
    fixture.home(".codex/config.toml", "");
    fixture.system(
        "etc/codex/requirements.toml",
        "[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype=\"command\"\ncommand=\"echo required\"\n",
    );
    let scanned = scan(&fixture.roots);
    let row = config_row(
        &scanned,
        ConfigDomain::Requirements,
        "requirements.toml",
        "hooks",
    );
    let hook = setup(&scanned)
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexHooks)
        .expect("hooks")
        .items
        .iter()
        .find(|item| item.file == row.file)
        .expect("inline requirement hook");
    let Detail::ConfigKey(key) = &row.detail else {
        unreachable!()
    };
    let contained: Vec<_> = key
        .uses
        .iter()
        .filter(|usage| usage.how == UseHow::Has)
        .collect();
    assert_eq!(contained.len(), 1);
    assert_eq!(contained[0].item.as_ref(), Some(&hook.id));
}
