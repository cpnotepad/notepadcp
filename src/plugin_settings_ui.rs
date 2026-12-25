// SPDX-License-Identifier: MIT
//! Native, host-owned settings controls and explicit settings-only commands.
use crate::app::Editor;
use cpui::Ui;
use notepadcp_plugins::{CommandInput, PluginSettingSpec, PluginSettingValue};

impl Editor {
    pub(crate) fn try_plugin_settings_command(&mut self, id: &str) -> bool {
        let Some((output, publisher)) = self
            .plugins
            .commands()
            .find(|c| c.id == id && c.input == CommandInput::PluginSettings)
            .map(|c| (c.output, c.plugin_id.to_owned()))
        else {
            return false;
        };
        let result = self
            .plugins
            .run_settings_command(id, &self.prefs.plugin_settings)
            .map_err(|e| e.to_string());
        self.finish_readonly_plugin_command(&publisher, output, result);
        true
    }

    /// Installed detail panel, not a plugin-controlled canvas. Every label
    /// is bounded plain text. No widget change can execute a command.
    pub(crate) fn plugin_settings_ui(&mut self, ui: &mut Ui<'_>, plugin: &str) {
        let heading = self.tr("插件设置", "Plugin settings");
        ui.separator();
        ui.heading(heading).text_size(14.);
        let Some(view) = self
            .plugins
            .plugin_settings(plugin, &self.prefs.plugin_settings)
        else {
            ui.text(self.tr(
                "启用并审核后才能修改或使用本插件的设置。",
                "Enable and review the plugin to edit or use its settings.",
            ))
            .text_sm()
            .muted();
            return;
        };
        let mut changed = false;
        for spec in &view.specs {
            // Stable widget identity; a changed manifest shape/fingerprint
            // cannot accidentally reuse a previous widget's edited value.
            let key = (
                "plugin-setting",
                plugin,
                &view.fingerprint,
                spec.id(),
                spec.shape(),
            );
            let current = view
                .values
                .get(spec.id())
                .cloned()
                .unwrap_or_else(|| spec.default_value());
            let label = spec.label();
            let mut updated = None;
            ui.key(key, |ui| {
                ui.column().w_fill().gap(3).children(|ui| {
                    match (spec, current) {
                        (
                            PluginSettingSpec::Boolean { default, .. },
                            PluginSettingValue::Boolean(mut value),
                        ) => {
                            ui.row().w_fill().items_center().gap(8).children(|ui| {
                                ui.text(label).font_medium().line_clamp(2).w_fill();
                                if ui.switch(&mut value, "").aria_label(label).changed() {
                                    updated = Some(PluginSettingValue::Boolean(value));
                                }
                            });
                            let default = self.tr(
                                if *default {
                                    "默认：启用"
                                } else {
                                    "默认：禁用"
                                },
                                if *default {
                                    "Default: enabled"
                                } else {
                                    "Default: disabled"
                                },
                            );
                            ui.text(default).muted().text_sm();
                        }
                        (
                            PluginSettingSpec::Enum {
                                options, default, ..
                            },
                            PluginSettingValue::Enum(mut value),
                        ) => {
                            ui.text(label).font_medium().line_clamp(2);
                            let choices = options
                                .iter()
                                .map(|o| (o.id.clone(), o.label.as_str()))
                                .collect::<Vec<_>>();
                            if ui
                                .select(&mut value, &choices)
                                .w_fill()
                                .aria_label(label)
                                .changed()
                            {
                                updated = Some(PluginSettingValue::Enum(value));
                            }
                            let label = options
                                .iter()
                                .find(|o| &o.id == default)
                                .map_or(default.as_str(), |o| o.label.as_str());
                            ui.text(format!("{} {label}", self.tr("默认：", "Default:")))
                                .text_sm()
                                .muted()
                                .line_clamp(2);
                        }
                        (
                            PluginSettingSpec::Integer {
                                min, max, default, ..
                            },
                            PluginSettingValue::Integer(mut value),
                        ) => {
                            ui.text(label).font_medium().line_clamp(2);
                            if ui
                                .number_input(&mut value, *min..=*max)
                                .small()
                                .w_fill()
                                .aria_label(label)
                                .changed()
                            {
                                updated = Some(PluginSettingValue::Integer(value));
                            }
                            ui.text(format!(
                                "{} {default} · {min}–{max}",
                                self.tr("默认：", "Default:")
                            ))
                            .text_sm()
                            .muted();
                        }
                        _ => {} // validated schemas always resolve one matching value type
                    }
                });
            });
            if let Some(value) = updated {
                if self.plugins.set_plugin_setting(
                    plugin,
                    &view.fingerprint,
                    spec.id(),
                    value,
                    &mut self.prefs.plugin_settings,
                ) {
                    changed = true;
                } else {
                    self.notify(self.tr(
                        "插件或设置已变化，请重新打开设置",
                        "Plugin or setting changed; reopen its settings",
                    ));
                }
            }
        }
        let reset = self.tr("恢复插件默认设置", "Reset plugin settings to defaults");
        if ui.key(("plugin-settings-reset", plugin, &view.fingerprint), |ui| {
            ui.button(reset).outline().small().w_fill().clicked()
        }) {
            if self.plugins.reset_plugin_settings(
                plugin,
                &view.fingerprint,
                &mut self.prefs.plugin_settings,
            ) {
                changed = true;
            }
        }
        if changed {
            self.changed_settings = true;
            // Same durable local preferences path as the existing plugin
            // review/shortcut controls. A save error is surfaced by the host.
            self.save_settings();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Modal;
    use cpui::{
        Context, Key, Offscreen, Shortcut,
        accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId},
    };
    use serde_json::json;
    use std::{
        fs,
        time::{Duration, Instant},
    };
    const ID: &str = "sample-settings";
    const CMD: &str = "sample-settings.report";
    const SOURCE: &str = "private text that configuration commands must never receive";
    const ENABLED: &str = "Enable sample option";
    const MODE: &str = "Output mode";
    const COUNT: &str = "Repeat count";

    struct Harness {
        editor: Editor,
        ctx: Context,
        surface: Offscreen,
        root: tempfile::TempDir,
        time: Instant,
    }
    impl Harness {
        fn new(width: f32, height: f32) -> Self {
            let root = tempfile::tempdir().unwrap();
            let source = root.path().join("source.txt");
            fs::write(&source, SOURCE).unwrap();
            let mut editor = Editor::open(root.path().join("profile"), true, vec![source]);
            editor.prefs.english = true;
            let mut ctx = Context::new(editor.skin().ui);
            ctx.set_window_focused(true);
            let surface =
                Offscreen::with_fonts(width, height, 1., &crate::appearance_io::editor_fonts())
                    .unwrap();
            let mut s = Self {
                editor,
                ctx,
                surface,
                root,
                time: Instant::now(),
            };
            s.settle();
            s
        }
        fn settle(&mut self) {
            for _ in 0..4 {
                self.time += Duration::from_millis(64);
                self.ctx.input.time = Some(self.time);
                self.ctx.frame(&mut self.surface, &mut self.editor);
            }
        }
        fn node(&self, label: &str, role: Role) -> Option<(NodeId, Node)> {
            self.ctx
                .accessibility()
                .nodes
                .into_iter()
                .find(|(_, node)| node.label() == Some(label) && node.role() == role)
        }
        fn action(&mut self, label: &str, role: Role, action: Action) -> NodeId {
            let id = self
                .node(label, role)
                .unwrap_or_else(|| panic!("missing {role:?} {label}"))
                .0;
            assert!(self.ctx.accessibility_action(ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: id,
                data: None
            }));
            self.settle();
            id
        }
        fn key(&mut self, key: Key) {
            self.ctx.input.push_key(key);
            self.settle();
        }
        fn install(&mut self) {
            let package = self.root.path().join("settings.json");
            fs::write(
                &package,
                include_str!("../crates/plugin-sdk/examples/sample-settings.json"),
            )
            .unwrap();
            self.editor.inspect_plugin(&package).unwrap();
            self.settle();
            assert!(
                self.editor
                    .plugin_review
                    .as_ref()
                    .unwrap()
                    .info()
                    .needs_approval
            );
            assert!(
                self.editor
                    .plugins
                    .plugin_settings(ID, &self.editor.prefs.plugin_settings)
                    .is_none()
            );
            self.action("Approve and install", Role::Button, Action::Click);
            assert_eq!(self.editor.modal, Modal::Plugins);
            self.settle();
        }
        fn values(&self) -> serde_json::Value {
            serde_json::from_str(
                &self
                    .editor
                    .plugins
                    .run_settings_command(CMD, &self.editor.prefs.plugin_settings)
                    .unwrap(),
            )
            .unwrap()
        }
        fn snapshot(&self, name: &str) {
            let Some(output) = std::env::var_os("NCP_TEST_OUTPUT") else {
                return;
            };
            let out = std::path::PathBuf::from(output);
            fs::create_dir_all(&out).unwrap();
            let shot = self.surface.snapshot();
            let png = fs::File::create(out.join(format!("{name}.png"))).unwrap();
            let mut writer = png::Encoder::new(png, shot.width, shot.height);
            writer.set_color(png::ColorType::Rgb);
            writer.set_depth(png::BitDepth::Eight);
            let rgb = shot
                .pixels
                .iter()
                .flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8])
                .collect::<Vec<_>>();
            writer
                .write_header()
                .unwrap()
                .write_image_data(&rgb)
                .unwrap();
        }
    }

    #[test]
    fn real_native_settings_keyboard_review_persist_reset_disable_revoke_and_dispatch() {
        let mut s = Harness::new(1120., 800.);
        let original = s.editor.tab().id;
        let revision = s.editor.doc().revision();
        s.install();
        assert_eq!(s.values(), json!({"enabled":true,"mode":"brief","count":2}));

        let switch = s.action(ENABLED, Role::Switch, Action::Focus);
        assert_eq!(s.ctx.accessibility().focus, switch);
        s.key(Key::Space);
        assert_eq!(s.values()["enabled"], false);
        let combo = s
            .node(MODE, Role::ComboBox)
            .expect("native enum selector")
            .0;
        s.key(Key::Tab);
        assert_eq!(s.ctx.accessibility().focus, combo);
        s.key(Key::Down);
        assert_eq!(s.values()["mode"], "detailed");
        let spin = s
            .node(COUNT, Role::SpinButton)
            .expect("native integer input")
            .0;
        s.key(Key::Tab);
        assert_eq!(s.ctx.accessibility().focus, spin);
        s.key(Key::Up);
        assert_eq!(s.values()["count"], 3);
        assert_eq!(s.editor.tabs.len(), 1);
        assert_eq!(s.editor.tab().id, original);
        assert_eq!(s.editor.doc().revision(), revision);
        assert_eq!(s.editor.doc().text(), SOURCE);
        assert_eq!(s.editor.modal, Modal::Plugins);
        assert!(!s.editor.message.starts_with("[sample-settings]"));
        let expected = json!({"enabled":false,"mode":"detailed","count":3});
        s.snapshot("plugin-settings-native-controls");

        // A second editor loads the actual persisted preference file.
        let restored = Editor::open(s.editor.dir.clone(), true, vec![]);
        let saved: serde_json::Value = serde_json::from_str(
            &restored
                .plugins
                .run_settings_command(CMD, &restored.prefs.plugin_settings)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(saved, expected);
        drop(restored);
        s.action("Enable plugin", Role::Switch, Action::Click);
        assert!(s.node(ENABLED, Role::Switch).is_none());
        assert!(
            s.editor
                .plugins
                .run_settings_command(CMD, &s.editor.prefs.plugin_settings)
                .is_err()
        );
        s.action("Enable plugin", Role::Switch, Action::Click);
        assert_eq!(s.values(), expected);
        s.action(
            "Revoke permissions and disable",
            Role::Button,
            Action::Click,
        );
        assert!(s.node(ENABLED, Role::Switch).is_none());
        assert!(
            s.editor
                .plugins
                .run_settings_command(CMD, &s.editor.prefs.plugin_settings)
                .is_err()
        );
        let restored = Editor::open(s.editor.dir.clone(), true, vec![]);
        assert!(
            restored
                .plugins
                .plugin_settings(ID, &restored.prefs.plugin_settings)
                .is_none()
        );
        assert!(
            serde_json::to_string(&restored.prefs.plugin_settings)
                .unwrap()
                .contains(ID)
        );
        drop(restored);

        s.action("Review to enable…", Role::Button, Action::Click);
        s.action("Approve and enable", Role::Button, Action::Click);
        assert_eq!(s.values(), expected);
        s.action(
            "Reset plugin settings to defaults",
            Role::Button,
            Action::Click,
        );
        assert_eq!(s.values(), json!({"enabled":true,"mode":"brief","count":2}));
        assert!(
            !serde_json::to_string(&s.editor.prefs.plugin_settings)
                .unwrap()
                .contains(ID)
        );

        // Run only on actual command invocation; a read-only source and its
        // document text never become input, even when selected.
        s.key(Key::Escape);
        assert_eq!(s.editor.modal, Modal::None);
        s.editor.tab_mut().read_only = true;
        s.editor.doc_mut().set_selection(0, SOURCE.len()).unwrap();
        s.editor.set_plugin_binding(CMD, "F9").unwrap();
        s.editor.tab_mut().view.focused = true;
        s.ctx.input.push_shortcut(Shortcut::parse("f9").unwrap());
        s.settle();
        assert_ne!(s.editor.tab().id, original);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(s.editor.doc().text()).unwrap(),
            json!({"enabled":true,"mode":"brief","count":2})
        );
        let old = s.editor.document_index(original).unwrap();
        assert_eq!(s.editor.tabs[old].doc.text(), SOURCE);
        assert_eq!(s.editor.tabs[old].doc.revision(), revision);
        let current = s
            .editor
            .plugins
            .plugin_settings(ID, &s.editor.prefs.plugin_settings)
            .unwrap();
        assert!(s.editor.plugins.set_plugin_setting(
            ID,
            &current.fingerprint,
            "count",
            PluginSettingValue::Integer(4),
            &mut s.editor.prefs.plugin_settings
        ));
        s.editor.remove_plugin(ID).unwrap();
        assert!(
            !serde_json::to_string(&s.editor.prefs.plugin_settings)
                .unwrap()
                .contains(ID)
        );
        let reloaded = Editor::open(s.editor.dir.clone(), true, vec![]);
        assert!(
            !serde_json::to_string(&reloaded.prefs.plugin_settings)
                .unwrap()
                .contains(ID)
        );
        assert!(
            reloaded
                .plugins
                .plugin_settings(ID, &reloaded.prefs.plugin_settings)
                .is_none()
        );
    }

    #[test]
    fn narrow_native_settings_accessible_without_widget_overlap() {
        let mut s = Harness::new(480., 680.);
        s.install();
        // In the narrow marketplace the installed list and detail share
        // one existing native scroll area. Reach settings with actual wheel
        // input rather than relying on offscreen accessibility bounds.
        s.ctx.input.pointer = Some((250., 410.));
        s.ctx.input.scroll = 1_000_000.;
        s.settle();
        s.ctx.input.pointer = None;
        s.settle();
        for (label, role) in [
            (ENABLED, Role::Switch),
            (MODE, Role::ComboBox),
            (COUNT, Role::SpinButton),
        ] {
            let (_, node) = s
                .node(label, role)
                .unwrap_or_else(|| panic!("missing narrow control {label}"));
            let bounds = node.bounds().unwrap();
            assert!(
                bounds.x0 >= 0.
                    && bounds.x1 <= 480.
                    && bounds.x1 > bounds.x0
                    && bounds.y0 >= 140.
                    && bounds.y1 <= 534.,
                "narrow {label}: {bounds:?}"
            );
        }
        s.action(ENABLED, Role::Switch, Action::Click);
        assert_eq!(s.values()["enabled"], false);
        s.snapshot("plugin-settings-narrow");
    }
}
