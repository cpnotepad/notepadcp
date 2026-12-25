// SPDX-License-Identifier: MIT
//! Bounded declarative settings. Only the host can set values; a command may
//! explicitly request a JSON snapshot of its own plugin's effective settings.
use super::{error, PluginError, PluginManager, MAX_PLUGINS};
use crate::commands::{toolbar_label_valid, CommandInput, CommandOutput};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_SETTINGS: usize = 8;
const MAX_OPTIONS: usize = 12;
const MAX_INTEGER: i32 = 10_000;

fn setting_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 48
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PluginSettingOption {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum PluginSettingSpec {
    Boolean {
        id: String,
        label: String,
        default: bool,
    },
    Enum {
        id: String,
        label: String,
        options: Vec<PluginSettingOption>,
        default: String,
    },
    Integer {
        id: String,
        label: String,
        min: i32,
        max: i32,
        default: i32,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(untagged)]
pub enum PluginSettingValue {
    Boolean(bool),
    Enum(String),
    Integer(i32),
}

impl PluginSettingSpec {
    pub fn id(&self) -> &str {
        match self {
            Self::Boolean { id, .. } | Self::Enum { id, .. } | Self::Integer { id, .. } => id,
        }
    }
    pub fn label(&self) -> &str {
        match self {
            Self::Boolean { label, .. }
            | Self::Enum { label, .. }
            | Self::Integer { label, .. } => label,
        }
    }
    pub fn default_value(&self) -> PluginSettingValue {
        match self {
            Self::Boolean { default, .. } => PluginSettingValue::Boolean(*default),
            Self::Enum { default, .. } => PluginSettingValue::Enum(default.clone()),
            Self::Integer { default, .. } => PluginSettingValue::Integer(*default),
        }
    }
    pub fn accepts(&self, value: &PluginSettingValue) -> bool {
        match (self, value) {
            (Self::Boolean { .. }, PluginSettingValue::Boolean(_)) => true,
            (Self::Enum { options, .. }, PluginSettingValue::Enum(id)) => {
                options.iter().any(|x| &x.id == id)
            }
            (Self::Integer { min, max, .. }, PluginSettingValue::Integer(value)) => {
                (*min..=*max).contains(value)
            }
            _ => false,
        }
    }
    /// An override belongs to this exact value shape, not merely its type.
    /// Changing an integer range or the enum's actual IDs resets the old
    /// override, even if the previous value happens to remain representable.
    /// Labels, presentation order and defaults don't change the value shape.
    pub fn shape(&self) -> String {
        let shape = match self {
            Self::Boolean { .. } => serde_json::json!(["boolean"]),
            Self::Enum { options, .. } => {
                let ids = options
                    .iter()
                    .map(|option| option.id.as_str())
                    .collect::<BTreeSet<_>>();
                serde_json::json!(["enum", ids])
            }
            Self::Integer { min, max, .. } => serde_json::json!(["integer", min, max]),
        };
        blake3::hash(shape.to_string().as_bytes())
            .to_hex()
            .to_string()
    }
}

pub(super) fn validate(specs: &[PluginSettingSpec]) -> Result<(), PluginError> {
    if specs.len() > MAX_SETTINGS {
        return Err(error("too many plugin settings (maximum 8)"));
    }
    let mut ids = BTreeSet::new();
    let mut labels = BTreeSet::new();
    for spec in specs {
        if !setting_id(spec.id())
            || !toolbar_label_valid(spec.label())
            || !ids.insert(spec.id())
            || !labels.insert(spec.label().trim())
            || !spec.accepts(&spec.default_value())
        {
            return Err(error(
                "invalid plugin setting ID, label, default, or duplicate",
            ));
        }
        match spec {
            PluginSettingSpec::Integer { min, max, .. }
                if *min < -MAX_INTEGER || *max > MAX_INTEGER || min > max =>
            {
                return Err(error(
                    "plugin integer setting range must be within -10000..10000",
                ))
            }
            PluginSettingSpec::Enum { options, .. } => {
                let mut keys = BTreeSet::new();
                let mut labels = BTreeSet::new();
                if options.is_empty()
                    || options.len() > MAX_OPTIONS
                    || options.iter().any(|o| {
                        !setting_id(&o.id)
                            || !toolbar_label_valid(&o.label)
                            || !keys.insert(o.id.as_str())
                            || !labels.insert(o.label.trim())
                    })
                {
                    return Err(error(
                        "invalid plugin enum options (1–12 unique IDs and labels)",
                    ));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Override {
    shape: String,
    value: PluginSettingValue,
}
impl Override {
    fn well_formed(&self) -> bool {
        self.shape.len() == 64
            && self
                .shape
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            && match &self.value {
                PluginSettingValue::Enum(id) => setting_id(id),
                PluginSettingValue::Integer(value) => (-MAX_INTEGER..=MAX_INTEGER).contains(value),
                PluginSettingValue::Boolean(_) => true,
            }
    }
    fn applies(&self, spec: &PluginSettingSpec) -> bool {
        self.shape == spec.shape() && spec.accepts(&self.value)
    }
}

/// Only host-owned local preferences hold overrides. No plugin can obtain
/// this entire store: command execution selects its own namespace internally.
#[derive(Clone, Debug, Default, Serialize, Eq, PartialEq)]
#[serde(transparent)]
pub struct PluginSettingsStore(BTreeMap<String, BTreeMap<String, Override>>);
impl<'de> Deserialize<'de> for PluginSettingsStore {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // A malformed user-edited row must not reset all editor preferences.
        // Preferences limit the entire source file; independently bound this
        // map and discard malformed or suspicious records.
        let raw = serde_json::Value::deserialize(d)?;
        let mut result = BTreeMap::new();
        if let serde_json::Value::Object(plugins) = raw {
            for (plugin, values) in plugins.into_iter().take(MAX_PLUGINS) {
                if !super::id(&plugin) {
                    continue;
                }
                let serde_json::Value::Object(values) = values else {
                    continue;
                };
                let records = values
                    .into_iter()
                    .take(MAX_SETTINGS)
                    .filter_map(|(id, value)| {
                        if !setting_id(&id) {
                            return None;
                        }
                        let record = serde_json::from_value::<Override>(value).ok()?;
                        record.well_formed().then_some((id, record))
                    })
                    .collect::<BTreeMap<_, _>>();
                if !records.is_empty() {
                    result.insert(plugin, records);
                }
            }
        }
        Ok(Self(result))
    }
}
impl PluginSettingsStore {
    pub fn remove_plugin(&mut self, plugin: &str) -> bool {
        self.0.remove(plugin).is_some()
    }
}

#[derive(Clone, Debug)]
pub struct PluginSettingsView {
    pub fingerprint: String,
    pub specs: Vec<PluginSettingSpec>,
    pub values: BTreeMap<String, PluginSettingValue>,
}

fn effective(
    specs: &[PluginSettingSpec],
    stored: Option<&BTreeMap<String, Override>>,
) -> BTreeMap<String, PluginSettingValue> {
    specs
        .iter()
        .map(|spec| {
            let value = stored
                .and_then(|rows| rows.get(spec.id()))
                .filter(|row| row.applies(spec))
                .map(|row| row.value.clone())
                .unwrap_or_else(|| spec.default_value());
            (spec.id().to_owned(), value)
        })
        .collect()
}

impl PluginManager {
    pub fn plugin_settings(
        &self,
        plugin: &str,
        store: &PluginSettingsStore,
    ) -> Option<PluginSettingsView> {
        let entry = self.plugins.get(plugin)?;
        if !entry.enabled || !entry.approved || entry.manifest.settings.is_empty() {
            return None;
        }
        Some(PluginSettingsView {
            fingerprint: entry.fingerprint.clone(),
            specs: entry.manifest.settings.clone(),
            values: effective(&entry.manifest.settings, store.0.get(plugin)),
        })
    }

    /// Called by the actual host settings UI, not by plugin commands.
    pub fn set_plugin_setting(
        &self,
        plugin: &str,
        fingerprint: &str,
        setting: &str,
        value: PluginSettingValue,
        store: &mut PluginSettingsStore,
    ) -> bool {
        let Some(entry) = self.plugins.get(plugin) else {
            return false;
        };
        if !entry.enabled || !entry.approved || entry.fingerprint != fingerprint {
            return false;
        }
        let Some(spec) = entry
            .manifest
            .settings
            .iter()
            .find(|spec| spec.id() == setting)
        else {
            return false;
        };
        if !spec.accepts(&value) {
            return false;
        }
        if value == spec.default_value() {
            if let Some(rows) = store.0.get_mut(plugin) {
                rows.remove(setting);
                if rows.is_empty() {
                    store.0.remove(plugin);
                }
            }
            return true;
        }
        if !store.0.contains_key(plugin) && store.0.len() >= MAX_PLUGINS {
            return false;
        }
        let rows = store.0.entry(plugin.to_owned()).or_default();
        if !rows.contains_key(setting) && rows.len() >= MAX_SETTINGS {
            return false;
        }
        rows.insert(
            setting.to_owned(),
            Override {
                shape: spec.shape(),
                value,
            },
        );
        true
    }

    pub fn reset_plugin_settings(
        &self,
        plugin: &str,
        fingerprint: &str,
        store: &mut PluginSettingsStore,
    ) -> bool {
        let Some(entry) = self.plugins.get(plugin) else {
            return false;
        };
        if !entry.enabled
            || !entry.approved
            || entry.fingerprint != fingerprint
            || entry.manifest.settings.is_empty()
        {
            return false;
        }
        store.remove_plugin(plugin);
        true
    }

    /// Clean orphaned settings and stale shapes after an explicit approval
    /// or upgrade. Revoked/unreviewed packages cannot consume values, and
    /// their untrusted replacement schema cannot delete old local overrides.
    /// Disabled but still reviewed packages retain valid values.
    pub fn prune_plugin_settings(&self, store: &mut PluginSettingsStore) -> bool {
        let before = store.clone();
        store.0.retain(|plugin, rows| {
            let Some(entry) = self.plugins.get(plugin) else {
                return false;
            };
            if !entry.approved {
                return !rows.is_empty();
            }
            rows.retain(|id, value| {
                entry
                    .manifest
                    .settings
                    .iter()
                    .any(|spec| spec.id() == id && value.applies(spec))
            });
            !rows.is_empty()
        });
        *store != before
    }

    /// Only this explicit dispatch can supply current settings, selected by
    /// the command's registered plugin ID (not a plugin-supplied namespace).
    pub fn run_settings_command(
        &self,
        id: &str,
        store: &PluginSettingsStore,
    ) -> Result<String, PluginError> {
        let entry = self
            .plugins
            .values()
            .find(|entry| {
                entry.enabled
                    && entry.approved
                    && entry.manifest.commands.iter().any(|c| c.id == id)
            })
            .ok_or_else(|| error("unknown or disabled plugin command"))?;
        let command = entry
            .manifest
            .commands
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| error("unknown plugin command"))?;
        if command.input != CommandInput::PluginSettings
            || !matches!(
                command.output,
                CommandOutput::Status | CommandOutput::NewDocument
            )
            || !entry
                .manifest
                .permissions
                .iter()
                .any(|p| p == "plugin_settings")
            || entry.manifest.settings.is_empty()
            || command.host_tool()
            || command.builtin_transform()
            || command.event_report()
            || command.search_spec().is_some()
            || command.replace_spec().is_some()
        {
            return Err(error("command is not an approved settings-only action"));
        }
        let json = serde_json::to_string(&effective(
            &entry.manifest.settings,
            store.0.get(&entry.manifest.id),
        ))
        .map_err(|_| error("cannot serialize plugin settings"))?;
        match (&entry.manifest.portable, command.wasm_export()) {
            (Some(module), Some(export)) => module.run(export, &json),
            _ => command.run(&json),
        }
    }
}
