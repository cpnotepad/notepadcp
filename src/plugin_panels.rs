// SPDX-License-Identifier: MIT
//! Host-owned docked display of approved plugin command panels.
use crate::app::{Editor, Side};
use cpui::Ui;
use notepadcp_plugins::{CommandInput, PanelControlSpec, PanelControlValue, PanelSession};

#[derive(Debug)]
pub(crate) struct PanelKey {
    pub plugin: String,
    pub panel: String,
    session: PanelSession,
    has_controls: bool,
}

impl Editor {
    pub(crate) fn show_plugin_panel(&mut self, plugin: &str, panel: &str) {
        if let Some(session) = self.plugins.open_panel_session(plugin, panel) {
            let has_controls = self
                .plugins
                .panels()
                .find(|p| p.plugin_id == plugin && p.spec.id == panel)
                .is_some_and(|p| !p.spec.controls.is_empty());
            self.active_plugin_panel = Some(PanelKey {
                plugin: plugin.into(),
                panel: panel.into(),
                session,
                has_controls,
            });
            self.side = Side::Plugin;
            self.editor_focus();
        }
    }

    pub(crate) fn plugin_panel_input_focused(&self) -> bool {
        self.side == Side::Plugin
            && !self.tab().view.focused
            && self
                .active_plugin_panel
                .as_ref()
                .is_some_and(|key| key.has_controls)
    }

    pub(crate) fn sync_plugin_panel(&mut self) {
        if self.side != Side::Plugin {
            self.active_plugin_panel = None;
            return;
        }
        if !self
            .active_plugin_panel
            .as_ref()
            .is_some_and(|key| self.plugins.panel_session_current(&key.session))
        {
            self.active_plugin_panel = None;
            self.side = Side::None;
            self.editor_focus();
        }
    }

    pub(crate) fn plugin_panel_content(&mut self, ui: &mut Ui<'_>) {
        self.sync_plugin_panel();
        let Some(mut key) = self.active_plugin_panel.take() else {
            return;
        };
        if self.modal != crate::app::Modal::None {
            self.active_plugin_panel = Some(key);
            return;
        }
        let Some(panel) = self
            .plugins
            .panels()
            .find(|p| p.plugin_id == key.plugin && p.spec.id == key.panel)
        else {
            return;
        };
        let cmds: Vec<_> = panel
            .spec
            .buttons
            .iter()
            .filter_map(|id| {
                self.plugins
                    .commands()
                    .find(|cmd| cmd.plugin_id == key.plugin && cmd.id == id)
                    .map(|cmd| {
                        (
                            cmd.id.to_owned(),
                            cmd.name.to_owned(),
                            cmd.host_tool || cmd.output.nonmutating(),
                            cmd.input,
                            cmd.output,
                        )
                    })
            })
            .collect();
        ui.scroll()
            .w_fill()
            .h_fill()
            .scrollbar_gutter()
            .children(|ui| {
                ui.column().w_fill().p(8).gap(8).children(|ui| {
                    // This banner is host text. Plugin data cannot replace any host UI.
                    ui.text(self.tr("插件提供的内容", "Plugin-provided content"))
                        .muted()
                        .text_sm()
                        .w_fill();
                    ui.text(&panel.plugin_name)
                        .font_semibold()
                        .truncate()
                        .w_fill()
                        .tooltip(&panel.plugin_name);
                    ui.text(&panel.plugin_id)
                        .mono()
                        .text_sm()
                        .muted()
                        .truncate()
                        .w_fill();
                    ui.separator();
                    ui.text(&panel.spec.label)
                        .font_semibold()
                        .truncate()
                        .w_fill()
                        .tooltip(&panel.spec.label);
                    if !panel.spec.description.is_empty() {
                        ui.text(&panel.spec.description).text_sm().w_fill();
                    }
                    if key.has_controls {
                        ui.text(self.tr("仅保留在当前面板；只有点击命令按钮才会提供这些字段。", "Kept only in this panel; fields are supplied only when you click a command."))
                            .muted().text_sm().w_fill();
                    }
                    for spec in &panel.spec.controls {
                        let Some(current)=key.session.value(spec.id()).cloned() else { continue };
                        let mut updated=None;
                        ui.key(("panel-control",key.session.widget_id(),spec.id()),|ui|{
                            ui.column().w_fill().gap(3).children(|ui|{
                                let label=spec.label();
                                match (spec,current) {
                                    (PanelControlSpec::Text{max_length,..},PanelControlValue::Text(mut value))=>{
                                        ui.text(label).font_medium().line_clamp(2).w_fill();
                                        if ui.text_input(&mut value).w_fill().max_length(*max_length)
                                            .aria_label(label).changed(){
                                            updated=Some(PanelControlValue::Text(value));
                                        }
                                    }
                                    (PanelControlSpec::Boolean{..},PanelControlValue::Boolean(mut value))=>{
                                        ui.row().w_fill().items_center().gap(4).children(|ui|{
                                            ui.text(label).font_medium().line_clamp(2).w_fill();
                                            if ui.switch(&mut value,"").aria_label(label).changed(){
                                                updated=Some(PanelControlValue::Boolean(value));
                                            }
                                        });
                                    }
                                    (PanelControlSpec::Enum{options,..},PanelControlValue::Enum(mut value))=>{
                                        ui.text(label).font_medium().line_clamp(2).w_fill();
                                        let choices=options.iter().map(|o|(o.id.clone(),o.label.as_str())).collect::<Vec<_>>();
                                        if ui.select(&mut value,&choices).aria_label(label).w_fill().changed(){
                                            updated=Some(PanelControlValue::Enum(value));
                                        }
                                    }
                                    (PanelControlSpec::Integer{min,max,..},PanelControlValue::Integer(mut value))=>{
                                        ui.text(label).font_medium().line_clamp(2).w_fill();
                                        if ui.number_input(&mut value,*min..=*max).small().w_fill().aria_label(label).changed(){
                                            updated=Some(PanelControlValue::Integer(value));
                                        }
                                    }
                                    _=>{}
                                }
                            });
                        });
                        if let Some(value)=updated {
                            if let Err(e)=self.plugins.set_panel_control(&mut key.session,spec.id(),value){
                                self.notify(e.to_string());
                            }
                        }
                    }
                    for (id, name, nonmutating, input, output) in cmds {
                        ui.key(("panel-button",key.session.widget_id(),&id), |ui| {
                            let clicked = ui.button(&name).outline().w_fill()
                                .disabled(self.tab().read_only && !nonmutating)
                                .tooltip(&name).clicked();
                            if clicked && self.plugins.panel_session_current(&key.session) {
                                self.editor_focus();
                                if input==CommandInput::PanelState {
                                    let result=self.plugins.run_panel_command(&key.session,&id).map_err(|e|e.to_string());
                                    self.finish_readonly_plugin_command(&key.plugin,output,result);
                                } else {
                                    self.plugin_command(&id);
                                }
                            }
                        });
                    }
                });
            });
        if self.side == Side::Plugin && self.plugins.panel_session_current(&key.session) {
            self.active_plugin_panel = Some(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::accesskit::{Action, ActionData, ActionRequest, Role, TreeId};
    use serde_json::{Value, json};
    const ID: &str = "sample-panel-controls";
    const CMD: &str = "sample-panel-controls.report";
    const SOURCE: &str = "synthetic selected editor text that must stay private";
    struct Desktop {
        root: tempfile::TempDir,
        app: Editor,
        ctx: cpui::Context,
        surface: cpui::Offscreen,
    }
    impl Desktop {
        fn new(width: f32, height: f32, en: bool) -> Self {
            let root = tempfile::tempdir().unwrap();
            let mut app = Editor::open(root.path().join("profile"), true, vec![]);
            app.prefs.english = en;
            app.select_family("modern", false);
            app.select_family("modern", true);
            app.select_mode(crate::theme::Mode::System);
            let path = root.path().join("panel.json");
            std::fs::write(
                &path,
                include_str!("../crates/plugin-sdk/examples/sample-panel-controls.json"),
            )
            .unwrap();
            app.doc_mut().replace_range(0..0, SOURCE).unwrap();
            app.doc_mut().set_selection(0, SOURCE.len()).unwrap();
            app.inspect_plugin(&path).unwrap();
            let mut ctx = cpui::Context::new(app.skin().ui);
            ctx.set_window_focused(true);
            ctx.set_system_dark(!en);
            let surface = cpui::Offscreen::with_fonts(
                width,
                height,
                1.,
                &crate::appearance_io::editor_fonts(),
            )
            .unwrap();
            let mut s = Self {
                root,
                app,
                ctx,
                surface,
            };
            s.settle();
            s
        }
        fn settle(&mut self) {
            for _ in 0..4 {
                self.ctx.frame(&mut self.surface, &mut self.app);
            }
        }
        fn action(&mut self, label: &str, role: Role, action: Action, data: Option<ActionData>) {
            let target = self
                .ctx
                .accessibility()
                .nodes
                .into_iter()
                .find(|(_, n)| n.label() == Some(label) && n.role() == role)
                .unwrap_or_else(|| panic!("missing {role:?} {label}"))
                .0;
            assert!(self.ctx.accessibility_action(ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: target,
                data
            }));
            self.settle();
        }
        fn click(&mut self, label: &str, role: Role) {
            self.action(label, role, Action::Click, None);
        }
        fn key(&mut self, key: cpui::Key) {
            self.ctx.input.push_key(key);
            self.settle();
        }
        fn accept(&mut self) {
            assert!(self.app.active_plugin_panel.is_none());
            let label = if self.app.prefs.english {
                "Approve and install"
            } else {
                "允许并安装"
            };
            self.click(label, Role::Button);
            self.key(cpui::Key::Escape);
            assert_eq!(self.app.modal, crate::app::Modal::None);
        }
        fn show(&mut self, panel: &str) {
            let menu = if self.app.prefs.english {
                "Plugins"
            } else {
                "插件"
            };
            self.click(menu, Role::MenuItem);
            self.click("Sample Panel Controls", Role::MenuItem);
            let prefix = if self.app.prefs.english {
                "Show panel"
            } else {
                "显示面板"
            };
            // State-only commands must not appear as independent menu actions.
            assert!(!self.ctx.accessibility().nodes.iter().any(|(_, n)| n.role()
                == Role::MenuItem
                && n.label() == Some("Open field snapshot")));
            self.click(&format!("{prefix}: {panel}"), Role::MenuItem);
            assert_eq!(self.app.side, Side::Plugin);
        }
        fn snapshot(&self) -> Value {
            let session = &self.app.active_plugin_panel.as_ref().unwrap().session;
            serde_json::from_str(&self.app.plugins.run_panel_command(session, CMD).unwrap())
                .unwrap()
        }
    }
    #[test]
    fn real_rich_panel_keyboard_and_button_snapshot_no_document_input_or_persistence() {
        let mut s = Desktop::new(950., 680., true);
        s.accept();
        s.app.tab_mut().read_only = true;
        s.show("Test fields");
        assert_eq!(
            s.snapshot(),
            json!({"message":"hello","enabled":false,"mode":"compact","count":2})
        );
        assert!(s.app.tab().view.rect.x >= 150.);
        let revision = s.app.doc().revision();
        s.action(
            "Message",
            Role::TextInput,
            Action::SetValue,
            Some(ActionData::Value("中文😀".into())),
        );
        s.action("Enabled option", Role::Switch, Action::Focus, None);
        s.key(cpui::Key::Space);
        s.action("Mode", Role::ComboBox, Action::Focus, None);
        s.key(cpui::Key::Down);
        s.action("Count", Role::SpinButton, Action::Focus, None);
        s.key(cpui::Key::Up);
        assert_eq!(
            s.snapshot(),
            json!({"message":"中文😀","enabled":true,"mode":"pretty","count":3})
        );
        assert_eq!(s.app.tabs.len(), 1);
        assert_eq!(s.app.doc().revision(), revision);
        assert!(!s.app.message.starts_with("[sample-panel-controls]"));
        assert!(s.app.plugin_binding(CMD).is_none());
        assert!(s.app.set_plugin_binding(CMD, "F9").is_err());
        s.app.plugin_command(CMD);
        assert_eq!(s.app.tabs.len(), 1);
        s.click("Show field status", Role::Button);
        assert!(s.app.message.starts_with("[sample-panel-controls]"));
        assert!(!s.app.message.contains(SOURCE));
        s.click("Open field snapshot", Role::Button);
        let printed: Value = serde_json::from_str(s.app.doc().text()).unwrap();
        assert_eq!(
            printed,
            json!({"message":"中文😀","enabled":true,"mode":"pretty","count":3})
        );
        assert_eq!(s.app.tabs[0].doc.text(), SOURCE);
        assert_eq!(s.app.tabs[0].doc.revision(), revision);
        assert_eq!(s.app.side, Side::Plugin);
        // Opening another panel clears the previous values.
        s.show("Other fields");
        s.show("Test fields");
        assert_eq!(
            s.snapshot(),
            json!({"message":"hello","enabled":false,"mode":"compact","count":2})
        );
        s.action(
            "Message",
            Role::TextInput,
            Action::SetValue,
            Some(ActionData::Value("ephemeral secret".into())),
        );
        // Disable/re-enable between frames still invalidates the prior session.
        assert!(s.app.plugins.set_enabled(ID, false));
        assert!(s.app.plugins.set_enabled(ID, true));
        s.settle();
        assert_eq!(s.app.side, Side::None);
        assert!(s.app.active_plugin_panel.is_none());
        s.show("Test fields");
        assert_eq!(s.snapshot()["message"], "hello");
        s.action(
            "Message",
            Role::TextInput,
            Action::SetValue,
            Some(ActionData::Value("ephemeral".into())),
        );
        s.click("Close plugin panel", Role::Button);
        s.show("Test fields");
        assert_eq!(s.snapshot()["message"], "hello");
        let restarted = Editor::open(s.app.dir.clone(), true, vec![]);
        assert!(restarted.active_plugin_panel.is_none());
        assert_eq!(
            restarted
                .plugins
                .open_panel_session(ID, "form")
                .unwrap()
                .value("message"),
            Some(&PanelControlValue::Text("hello".into()))
        );
        s.app.remove_plugin(ID).unwrap();
        s.settle();
        assert_eq!(s.app.side, Side::None);
        assert!(s.root.path().exists());
    }
    #[test]
    fn narrow_dark_chinese_dock_field_focus_never_modifies_source_on_editor_shortcut() {
        let mut s = Desktop::new(640., 390., false);
        s.accept();
        s.show("Test fields");
        assert!(s.app.dark_now);
        assert!(s.app.tab().view.rect.w > 240.);
        s.action("Message", Role::TextInput, Action::Focus, None);
        assert!(s.app.plugin_panel_input_focused());
        let chord = cpui::Shortcut::parse("mod-d").unwrap();
        s.ctx.input.command = true;
        s.ctx.input.push_shortcut(chord);
        s.settle();
        s.ctx.input.command = false;
        assert_eq!(s.app.doc().text(), SOURCE);
        s.action(
            "Message",
            Role::TextInput,
            Action::SetValue,
            Some(ActionData::Value("输入".into())),
        );
        assert_eq!(s.snapshot()["message"], "输入");
        assert_eq!(s.app.tabs.len(), 1);
        // A click/focus back in the editor restores normal editor input.
        s.app
            .doc_mut()
            .set_selection(SOURCE.len(), SOURCE.len())
            .unwrap();
        s.app.editor_focus();
        s.settle();
        s.ctx.input.text.push_str("Z");
        s.settle();
        assert_eq!(s.app.doc().text(), format!("{SOURCE}Z"));
        assert_eq!(s.app.side, Side::Plugin);
    }
}
