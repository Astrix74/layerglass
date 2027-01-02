//! Loads descriptions of Codex kinds, settings and fields on demand.
use crate::catalog::{fields::FieldTable, kinds::KindTable, settings::SettingsTable};
use crate::model::ConfigDomain;
use crate::tools::Texts;
use std::sync::LazyLock;

pub(super) static SETTINGS: LazyLock<SettingsTable> = LazyLock::new(|| {
    SettingsTable::read(include_str!("../../../catalog/codex/settings.json")).unwrap_or_default()
});
static REQUIREMENTS: LazyLock<SettingsTable> = LazyLock::new(|| {
    SettingsTable::read(include_str!("../../../catalog/codex/requirements.json"))
        .unwrap_or_default()
});
static KINDS: LazyLock<KindTable> = LazyLock::new(|| {
    KindTable::read(include_str!("../../../catalog/codex/kinds.json")).unwrap_or_default()
});

pub(super) static TEXTS: Texts = Texts {
    kinds: &KINDS,
    settings: &[
        (ConfigDomain::Config, &SETTINGS),
        (ConfigDomain::Requirements, &REQUIREMENTS),
    ],
    fields: Some(&FIELDS),
};

/// Regular Codex configuration and administrator requirements can have keys with the same name.
pub(super) fn table(domain: ConfigDomain) -> &'static SettingsTable {
    match domain {
        ConfigDomain::Requirements => &REQUIREMENTS,
        ConfigDomain::Config => &SETTINGS,
        ConfigDomain::Terminal | ConfigDomain::Agent => {
            unreachable!("Codex has no separate terminal or agent settings files")
        }
    }
}

static FIELDS: LazyLock<FieldTable> = LazyLock::new(|| {
    FieldTable::read(include_str!("../../../catalog/codex/fields.json")).unwrap_or_default()
});

/// Configuration validation and enabled state checks recognize only events listed in the official
/// documentation.
pub(super) fn event_names() -> impl Iterator<Item = &'static str> {
    FIELDS.events.iter().map(|event| event.name.as_str())
}
