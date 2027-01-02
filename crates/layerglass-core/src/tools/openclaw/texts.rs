//! Loads OpenClaw descriptions for kinds, settings, and fields on demand.
use crate::catalog::{fields::FieldTable, kinds::KindTable, settings::SettingsTable};
use crate::model::ConfigDomain;
use crate::tools::Texts;
use std::sync::LazyLock;

pub(super) static SETTINGS: LazyLock<SettingsTable> = LazyLock::new(|| {
    SettingsTable::read(include_str!("../../../catalog/openclaw/settings.json")).unwrap_or_default()
});
pub(super) static AGENT: LazyLock<SettingsTable> = LazyLock::new(|| {
    SettingsTable::read(include_str!("../../../catalog/openclaw/agent.json")).unwrap_or_default()
});
static FIELDS: LazyLock<FieldTable> = LazyLock::new(|| {
    FieldTable::read(include_str!("../../../catalog/openclaw/fields.json")).unwrap_or_default()
});

static KINDS: LazyLock<KindTable> = LazyLock::new(|| {
    KindTable::read(include_str!("../../../catalog/openclaw/kinds.json")).unwrap_or_default()
});

pub(super) static TEXTS: Texts = Texts {
    kinds: &KINDS,
    settings: &[
        (ConfigDomain::Config, &SETTINGS),
        (ConfigDomain::Agent, &AGENT),
    ],
    fields: Some(&FIELDS),
};
