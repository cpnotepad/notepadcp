// SPDX-License-Identifier: MIT
//! Ephemeral host-owned panel fields and reviewed, button-only read-only input.
use super::{safe_text, PanelSpec};
use crate::{error, id, CommandInput, CommandOutput, PluginError, PluginManager};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

pub const MAX_PANEL_CONTROLS: usize = 8;
const MAX_TEXT_CHARS: usize = 256;
const MAX_OPTIONS: usize = 12;
const MAX_INTEGER: i32 = 10_000;
const MAX_STATE_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelControlOption {
    pub id: String,
    pub label: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum PanelControlSpec {
    Text {
        id: String,
        label: String,
        max_length: usize,
        #[serde(default)]
        default: String,
    },
    Boolean {
        id: String,
        label: String,
        default: bool,
    },
    Enum {
        id: String,
        label: String,
        options: Vec<PanelControlOption>,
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
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PanelControlValue {
    Text(String),
    Boolean(bool),
    Enum(String),
    Integer(i32),
}
impl PanelControlSpec {
    pub fn id(&self) -> &str {
        match self {
            Self::Text { id, .. }
            | Self::Boolean { id, .. }
            | Self::Enum { id, .. }
            | Self::Integer { id, .. } => id,
        }
    }
    pub fn label(&self) -> &str {
        match self {
            Self::Text { label, .. }
            | Self::Boolean { label, .. }
            | Self::Enum { label, .. }
            | Self::Integer { label, .. } => label,
        }
    }
    pub fn default_value(&self) -> PanelControlValue {
        match self {
            Self::Text { default, .. } => PanelControlValue::Text(default.clone()),
            Self::Boolean { default, .. } => PanelControlValue::Boolean(*default),
            Self::Enum { default, .. } => PanelControlValue::Enum(default.clone()),
            Self::Integer { default, .. } => PanelControlValue::Integer(*default),
        }
    }
    fn accepts(&self, value: &PanelControlValue) -> bool {
        match (self, value) {
            (Self::Text { max_length, .. }, PanelControlValue::Text(s)) => {
                s.len() <= MAX_TEXT_CHARS * 4
                    && s.chars().count() <= *max_length
                    && !s.chars().any(char::is_control)
            }
            (Self::Boolean { .. }, PanelControlValue::Boolean(_)) => true,
            (Self::Enum { options, .. }, PanelControlValue::Enum(s)) => {
                options.iter().any(|o| &o.id == s)
            }
            (Self::Integer { min, max, .. }, PanelControlValue::Integer(v)) => {
                (*min..=*max).contains(v)
            }
            _ => false,
        }
    }
}
pub(super) fn validate_controls(specs: &[PanelControlSpec]) -> Result<(), PluginError> {
    if specs.len() > MAX_PANEL_CONTROLS {
        return Err(error("too many panel controls (maximum 8)"));
    }
    let mut ids = BTreeSet::new();
    let mut labels = BTreeSet::new();
    for s in specs {
        if !id(s.id())
            || !safe_text(s.label(), 64)
            || !ids.insert(s.id())
            || !labels.insert(s.label().trim())
            || !s.accepts(&s.default_value())
        {
            return Err(error(
                "invalid or duplicate panel control ID, label or default",
            ));
        }
        match s {
            PanelControlSpec::Text { max_length, .. }
                if !(1..=MAX_TEXT_CHARS).contains(max_length) =>
            {
                return Err(error("panel text length must be 1–256 characters"))
            }
            PanelControlSpec::Integer { min, max, .. }
                if *min < -MAX_INTEGER || *max > MAX_INTEGER || min > max =>
            {
                return Err(error("panel integer range must be within -10000..10000"))
            }
            PanelControlSpec::Enum { options, .. } => {
                let mut ids = BTreeSet::new();
                let mut labels = BTreeSet::new();
                if options.is_empty()
                    || options.len() > MAX_OPTIONS
                    || options.iter().any(|o| {
                        !id(&o.id)
                            || !safe_text(&o.label, 64)
                            || !ids.insert(&o.id)
                            || !labels.insert(o.label.trim())
                    })
                {
                    return Err(error("panel enum requires 1–12 unique options"));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// An opaque host session. Values are never persisted, transferred to another
/// panel, received from a guest, or available to selection/context commands.
#[derive(Debug)]
pub struct PanelSession {
    plugin: String,
    panel: String,
    fingerprint: String,
    epoch: u64,
    widget_id: u64,
    values: BTreeMap<String, PanelControlValue>,
}
impl PanelSession {
    pub fn value(&self, id: &str) -> Option<&PanelControlValue> {
        self.values.get(id)
    }
    pub fn widget_id(&self) -> u64 {
        self.widget_id
    }
}
static NEXT_WIDGET_ID: AtomicU64 = AtomicU64::new(1);

impl PluginManager {
    pub fn open_panel_session(&self, plugin: &str, panel: &str) -> Option<PanelSession> {
        let e = self
            .plugins
            .get(plugin)
            .filter(|e| e.enabled && e.approved)?;
        let spec = e.manifest.panels.iter().find(|p| p.id == panel)?;
        Some(PanelSession {
            plugin: plugin.into(),
            panel: panel.into(),
            fingerprint: e.fingerprint.clone(),
            epoch: self.approval_epoch(),
            widget_id: NEXT_WIDGET_ID.fetch_add(1, Ordering::Relaxed),
            values: spec
                .controls
                .iter()
                .map(|s| (s.id().into(), s.default_value()))
                .collect(),
        })
    }
    fn live_panel<'a>(&'a self, session: &PanelSession) -> Option<&'a PanelSpec> {
        let e = self
            .plugins
            .get(&session.plugin)
            .filter(|e| e.enabled && e.approved)?;
        if session.epoch != self.approval_epoch() || e.fingerprint != session.fingerprint {
            return None;
        }
        e.manifest.panels.iter().find(|p| p.id == session.panel)
    }
    pub fn panel_session_current(&self, session: &PanelSession) -> bool {
        self.live_panel(session).is_some_and(|spec| {
            spec.controls.len() == session.values.len()
                && spec
                    .controls
                    .iter()
                    .all(|s| session.value(s.id()).is_some_and(|v| s.accepts(v)))
        })
    }
    pub fn set_panel_control(
        &self,
        session: &mut PanelSession,
        id: &str,
        value: PanelControlValue,
    ) -> Result<(), PluginError> {
        if !self.panel_session_current(session) {
            return Err(error("Plugin panel changed; reopen it"));
        }
        let spec = self
            .live_panel(session)
            .and_then(|p| p.controls.iter().find(|s| s.id() == id))
            .ok_or_else(|| error("Unknown panel control"))?;
        if !spec.accepts(&value) {
            return Err(error("Invalid panel control value"));
        }
        session.values.insert(id.into(), value);
        Ok(())
    }
    /// Foreground host button dispatch only. Snapshot includes field IDs and
    /// values, never document text, selection, path, credentials or other panels.
    pub fn run_panel_command(
        &self,
        session: &PanelSession,
        command: &str,
    ) -> Result<String, PluginError> {
        if !self.panel_session_current(session) {
            return Err(error("Plugin panel changed; reopen it"));
        }
        let spec = self
            .live_panel(session)
            .ok_or_else(|| error("Plugin panel unavailable"))?;
        if spec.controls.is_empty() || !spec.buttons.iter().any(|b| b == command) {
            return Err(error("Command is not a control-panel button"));
        }
        let manifest = &self
            .plugins
            .get(&session.plugin)
            .ok_or_else(|| error("Plugin unavailable"))?
            .manifest;
        if !manifest.permissions.iter().any(|p| p == "panel_state")
            || manifest.permissions.iter().any(|p| {
                matches!(
                    p.as_str(),
                    "file_import" | "file_export" | "clipboard_write"
                )
            })
        {
            return Err(error("Missing or incompatible panel state permissions"));
        }
        let cmd = manifest
            .commands
            .iter()
            .find(|cmd| cmd.id == command && cmd.input == CommandInput::PanelState)
            .ok_or_else(|| error("Command does not declare this panel state input"))?;
        if !matches!(
            cmd.output,
            CommandOutput::Status | CommandOutput::NewDocument
        ) || cmd.host_tool()
            || cmd.builtin_transform()
            || cmd.event_report()
        {
            return Err(error("Panel state requires a pure read-only command"));
        }
        let input = serde_json::to_string(&session.values)
            .map_err(|_| error("Cannot encode panel state"))?;
        if input.len() > MAX_STATE_BYTES {
            return Err(error("Panel state exceeds 16 KiB"));
        }
        match (&manifest.portable, cmd.wasm_export()) {
            (Some(module), Some(export)) => module.run(export, &input),
            _ => cmd.run(&input),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    const ID: &str = "sample-panel-controls";
    const CMD: &str = "sample-panel-controls.report";
    fn example() -> Value {
        serde_json::from_str(include_str!(
            "../../plugin-sdk/examples/sample-panel-controls.json"
        ))
        .unwrap()
    }
    fn parse(v: &Value) -> bool {
        crate::Manifest::parse(&serde_json::to_vec(v).unwrap()).is_ok()
    }
    #[test]
    fn rich_panels_require_exact_permissions_valid_controls_and_button_only_commands() {
        let good = example();
        assert!(parse(&good));
        for modify in [
            ["commands", "panels"].as_slice(),
            ["commands", "panel_state"].as_slice(),
        ] {
            let mut v = good.clone();
            v["permissions"] = json!(modify);
            assert!(!parse(&v));
        }
        for field in [
            json!({"type":"text","id":"message","label":"Other","max_length":8}),
            json!({"type":"text","id":"new","label":"Message","max_length":8}),
            json!({"type":"text","id":"new","label":"New","max_length":257}),
            json!({"type":"text","id":"new","label":"New","max_length":1,"default":"ab"}),
            json!({"type":"integer","id":"new","label":"New","min":0,"max":10001,"default":0}),
            json!({"type":"enum","id":"new","label":"New","options":[{"id":"a","label":"A"},{"id":"a","label":"B"}],"default":"a"}),
            json!({"type":"html","id":"new","label":"New","html":"<b>bad</b>"}),
        ] {
            let mut v = good.clone();
            v["panels"][0]["controls"]
                .as_array_mut()
                .unwrap()
                .push(field);
            assert!(!parse(&v));
        }
        let mut over = good.clone();
        for i in 0..5 {
            over["panels"][0]["controls"].as_array_mut().unwrap().push(json!({"type":"boolean","id":format!("field-{i}"),"label":format!("Test {i}"),"default":false}));
        }
        assert!(!parse(&over));
        for (field, value) in [
            ("default_shortcut", json!("F9")),
            ("context_menu", json!("editor")),
            ("output", json!("replace_selection")),
            ("output", json!("save_text_file")),
            ("action", json!({"op":"host_tool"})),
        ] {
            let mut v = good.clone();
            v["commands"][0][field] = value;
            assert!(!parse(&v), "{field}");
        }
        let mut hidden = good.clone();
        hidden["panels"][0]["buttons"] = json!(["sample-panel-controls.status"]);
        assert!(!parse(&hidden));
        let mut double = good.clone();
        let mut other = double["panels"][0].clone();
        other["id"] = json!("other");
        double["panels"].as_array_mut().unwrap().push(other);
        assert!(!parse(&double));
        let mut io = good.clone();
        io["permissions"]
            .as_array_mut()
            .unwrap()
            .push(json!("file_export"));
        io["commands"].as_array_mut().unwrap().push(json!({"id":"sample-panel-controls.export","name":"Export","output":"save_text_file","action":{"op":"uppercase"}}));
        assert!(!parse(&io));
    }
    #[test]
    fn approved_session_snapshot_validation_and_revocation_are_ephemeral() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("panel.json");
        std::fs::write(&path, serde_json::to_vec(&example()).unwrap()).unwrap();
        let mut mgr = PluginManager::new();
        assert!(mgr.load_dir(dir.path()).is_empty());
        assert!(mgr.open_panel_session(ID, "form").is_none());
        let fp = mgr.plugins().find(|p| p.id == ID).unwrap().fingerprint;
        assert!(mgr.approve_existing(ID, &fp));
        assert!(mgr.set_enabled(ID, true));
        let mut session = mgr.open_panel_session(ID, "form").unwrap();
        assert!(mgr.run_command(CMD, "document secret").is_err());
        assert!(mgr
            .run_context_command(CMD, CommandInput::PanelState, "document secret")
            .is_err());
        for (field, val) in [
            ("message", PanelControlValue::Text("中文😀".into())),
            ("enabled", PanelControlValue::Boolean(true)),
            ("mode", PanelControlValue::Enum("pretty".into())),
            ("count", PanelControlValue::Integer(9)),
        ] {
            mgr.set_panel_control(&mut session, field, val).unwrap();
        }
        for (field, val) in [
            ("message", PanelControlValue::Text("a".repeat(33))),
            ("message", PanelControlValue::Text("bad\ntext".into())),
            ("enabled", PanelControlValue::Integer(1)),
            ("mode", PanelControlValue::Enum("foreign".into())),
            ("count", PanelControlValue::Integer(11)),
            ("unknown", PanelControlValue::Boolean(true)),
        ] {
            assert!(mgr.set_panel_control(&mut session, field, val).is_err());
        }
        let obj: Value =
            serde_json::from_str(&mgr.run_panel_command(&session, CMD).unwrap()).unwrap();
        assert_eq!(
            obj,
            json!({"message":"中文😀","enabled":true,"mode":"pretty","count":9})
        );
        assert!(mgr
            .run_panel_command(&session, "notepadcp-text-tools.uppercase")
            .is_err());
        assert!(mgr.set_enabled(ID, false));
        assert!(mgr.run_panel_command(&session, CMD).is_err());
        assert!(mgr.set_enabled(ID, true));
        assert!(!mgr.panel_session_current(&session));
        let reset = mgr.open_panel_session(ID, "form").unwrap();
        assert_ne!(session.widget_id(), reset.widget_id());
        assert_eq!(
            reset.value("message"),
            Some(&PanelControlValue::Text("hello".into()))
        );
        mgr.uninstall(ID).unwrap();
        assert!(mgr.run_panel_command(&reset, CMD).is_err());
    }
}
