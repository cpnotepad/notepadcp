// SPDX-License-Identifier: MIT
//! Host-owned docked display of approved plugin command panels.
use crate::app::{Editor, Side};
use cpui::Ui;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PanelKey {
    pub plugin: String,
    pub panel: String,
}

impl Editor {
    pub(crate) fn show_plugin_panel(&mut self, plugin: &str, panel: &str) {
        if self
            .plugins
            .panels()
            .any(|p| p.plugin_id == plugin && p.spec.id == panel)
        {
            self.active_plugin_panel = Some(PanelKey {
                plugin: plugin.into(),
                panel: panel.into(),
            });
            self.side = Side::Plugin;
            self.editor_focus();
        }
    }

    pub(crate) fn sync_plugin_panel(&mut self) {
        if self.side != Side::Plugin {
            self.active_plugin_panel = None;
            return;
        }
        if !self.active_plugin_panel.as_ref().is_some_and(|key| {
            self.plugins
                .panels()
                .any(|p| p.plugin_id == key.plugin && p.spec.id == key.panel)
        }) {
            self.active_plugin_panel = None;
            self.side = Side::None;
        }
    }

    pub(crate) fn plugin_panel_content(&mut self, ui: &mut Ui<'_>) {
        let Some(key) = self.active_plugin_panel.clone() else {
            return;
        };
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
                    for (id, name, nonmutating) in cmds {
                        ui.key(&id, |ui| {
                            let clicked = ui
                                .button(&name)
                                .outline()
                                .w_fill()
                                .disabled(self.tab().read_only && !nonmutating)
                                .tooltip(&name)
                                .clicked();
                            if clicked {
                                // Revalidate against the live enabled/approved registry;
                                // use the same command and undo path as Plugins menu.
                                self.editor_focus();
                                self.plugin_command(&id);
                            }
                        });
                    }
                });
            });
    }
}
