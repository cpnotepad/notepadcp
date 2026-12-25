// SPDX-License-Identifier: MIT
//! Bounded, host-rendered panels. These declarations are inert.
use super::{commands::TextCommand, error, id, CommandInput, PluginError};
#[path = "panel_controls.rs"]
mod controls;
pub use controls::{
    PanelControlOption, PanelControlSpec, PanelControlValue, PanelSession, MAX_PANEL_CONTROLS,
};
use serde::Deserialize;
use std::collections::BTreeSet;

const MAX_PANELS: usize = 2;
const MAX_BUTTONS: usize = 6;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelSpec {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    pub buttons: Vec<String>,
    #[serde(default)]
    pub controls: Vec<PanelControlSpec>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginPanel {
    pub plugin_id: String,
    pub plugin_name: String,
    pub spec: PanelSpec,
}

// Disallow control, direction/formatting overrides, and other invisible
// characters that can make a plugin label look like a host control.
fn safe_text(text: &str, limit: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= limit
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(c,
                  '\u{00ad}'|'\u{034f}'|'\u{061c}'|'\u{180e}'|
                  '\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|
                  '\u{2060}'..='\u{206f}'|'\u{feff}'|'\u{fff9}'..='\u{fffb}'|
                  '\u{e0000}'..='\u{e007f}'
                )
        })
}

pub(super) fn validate(
    plugin_id: &str,
    plugin_name: &str,
    panels: &[PanelSpec],
    commands: &[TextCommand],
) -> Result<(), PluginError> {
    if panels.is_empty() && commands.iter().any(|c| c.input == CommandInput::PanelState) {
        return Err(error("Panel state commands require a declared panel"));
    }
    if panels.is_empty() {
        return Ok(());
    }
    if panels.len() > MAX_PANELS || !safe_text(plugin_name, 64) {
        return Err(error(
            "too many plugin panels or invalid plugin display name",
        ));
    }
    let prefix = format!("{plugin_id}.");
    let mut ids = BTreeSet::new();
    let mut panel_commands = BTreeSet::new();
    for panel in panels {
        if !id(&panel.id)
            || !ids.insert(&panel.id)
            || !safe_text(&panel.label, 64)
            || (!panel.description.is_empty() && !safe_text(&panel.description, 240))
            || panel.buttons.is_empty()
            || panel.buttons.len() > MAX_BUTTONS
        {
            return Err(error("invalid panel definition or panel limits exceeded"));
        }
        controls::validate_controls(&panel.controls)?;
        let mut buttons = BTreeSet::new();
        let mut uses_controls = false;
        for button in &panel.buttons {
            if !button.starts_with(&prefix)
                || !buttons.insert(button)
                || !commands
                    .iter()
                    .any(|cmd| cmd.id == *button && safe_text(&cmd.name, 64))
            {
                return Err(error(
                    "panel buttons require distinct commands from the plugin's own namespace",
                ));
            }
            if commands
                .iter()
                .any(|cmd| cmd.id == *button && cmd.input == CommandInput::PanelState)
            {
                uses_controls = true;
                if panel.controls.is_empty() || !panel_commands.insert(button) {
                    return Err(error(
                        "Panel state commands must belong to exactly one panel with controls",
                    ));
                }
            }
        }
        if !panel.controls.is_empty() && !uses_controls {
            return Err(error("A panel with controls needs a panel_state button"));
        }
    }
    if commands
        .iter()
        .any(|c| c.input == CommandInput::PanelState && !panel_commands.contains(&c.id))
    {
        return Err(error(
            "Every panel state command must be referenced by its panel",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{Manifest, PluginManager};
    use serde_json::{json, Value};

    fn example() -> Value {
        json!({"format":"notepadcp-plugin","id":"example-panel","name":"Example",
            "version":"1.0.0","permissions":["commands","panels"],
            "commands":[{"id":"example-panel.upper","name":"Uppercase","action":{"op":"uppercase"}}],
            "panels":[{"id":"main","label":"Tools","description":"Text tools",
                "buttons":["example-panel.upper"]}]})
    }
    #[test]
    fn panel_validation_rejects_foreign_commands_unknown_layout_and_bounds() {
        let valid = example();
        assert!(Manifest::parse(&serde_json::to_vec(&valid).unwrap()).is_ok());
        for bad in [
            json!([{"id":"main","label":"Tools","buttons":["foreign.upper"]}]),
            json!([{"id":"main","label":"Tools","buttons":["example-panel.upper","example-panel.upper"]}]),
            json!([{"id":"main","label":"Tools","html":"<div>","buttons":["example-panel.upper"]}]),
            json!([{"id":"main","label":"Tools","buttons":[]}]),
            json!([{"id":"main","label":"\u{202e}Tools","buttons":["example-panel.upper"]}]),
            json!([valid["panels"][0], valid["panels"][0], valid["panels"][0]]),
        ] {
            let mut v = valid.clone();
            v["panels"] = bad;
            assert!(Manifest::parse(&serde_json::to_vec(&v).unwrap()).is_err());
        }
        let mut v = valid;
        v["permissions"] = json!(["commands"]);
        assert!(Manifest::parse(&serde_json::to_vec(&v).unwrap()).is_err());
    }

    #[test]
    fn exact_panel_approval_survives_restart_but_not_byte_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("example.json");
        std::fs::write(&path, serde_json::to_vec(&example()).unwrap()).unwrap();
        let mut plugins = PluginManager::new();
        assert!(plugins.load_dir(dir.path()).is_empty());
        let info = plugins.plugins().find(|p| p.id == "example-panel").unwrap();
        assert!(info.needs_approval && !info.enabled);
        assert_eq!(plugins.panels().count(), 0);
        assert!(!plugins.set_enabled("example-panel", true));
        assert!(plugins.approve_existing("example-panel", &info.fingerprint));
        assert!(plugins.set_enabled("example-panel", true));
        assert_eq!(plugins.panels().count(), 1);
        assert_eq!(
            plugins.run_command("example-panel.upper", "abc").unwrap(),
            "ABC"
        );
        assert!(plugins.set_enabled("example-panel", false));
        assert_eq!(plugins.panels().count(), 0);
        std::fs::write(&path, serde_json::to_vec_pretty(&example()).unwrap()).unwrap();
        let mut plugins = PluginManager::new();
        assert!(plugins.load_dir(dir.path()).is_empty());
        assert!(!plugins.approve_existing("example-panel", &info.fingerprint));
        assert_eq!(plugins.panels().count(), 0);
    }
}
