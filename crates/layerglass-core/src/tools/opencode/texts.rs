//! Loads OpenCode descriptions for kinds, settings, and fields on demand.
use crate::catalog::{fields::FieldTable, kinds::KindTable, settings::SettingsTable};
use crate::model::ConfigDomain;
use crate::tools::Texts;
use std::sync::LazyLock;

static SETTINGS: LazyLock<SettingsTable> = LazyLock::new(|| {
    SettingsTable::read(include_str!("../../../catalog/opencode/settings.json")).unwrap_or_default()
});
static TERMINAL: LazyLock<SettingsTable> = LazyLock::new(|| {
    SettingsTable::read(include_str!("../../../catalog/opencode/terminal.json")).unwrap_or_default()
});
static FIELDS: LazyLock<FieldTable> = LazyLock::new(|| {
    FieldTable::read(include_str!("../../../catalog/opencode/fields.json")).unwrap_or_default()
});

static KINDS: LazyLock<KindTable> = LazyLock::new(|| {
    KindTable::read(include_str!("../../../catalog/opencode/kinds.json")).unwrap_or_default()
});

pub(super) static TEXTS: Texts = Texts {
    kinds: &KINDS,
    settings: &[
        (ConfigDomain::Config, &SETTINGS),
        (ConfigDomain::Terminal, &TERMINAL),
    ],
    fields: Some(&FIELDS),
};
