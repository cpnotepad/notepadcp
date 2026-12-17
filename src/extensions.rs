//! Local review, stable command registration and user-controlled plugin bindings.
use crate::app::{Editor, Modal};
use cpui::{Shortcut, Ui};
use notepadcp_plugins::{PluginInfo, PluginInstall};
use std::{collections::BTreeMap, path::Path};

pub enum Review {
    Install(Box<PluginInstall>),
    Enable(PluginInfo),
}
impl Review {
    pub fn info(&self) -> &PluginInfo {
        match self {
            Self::Install(p) => p.info(),
            Self::Enable(p) => p,
        }
    }
    pub fn installing(&self) -> bool {
        matches!(self, Self::Install(_))
    }
}

impl Editor {
    pub fn inspect_plugin(&mut self, path: &Path) -> Result<(), String> {
        if !self.dir.is_absolute() {
            return Err(self
                .tr(
                    "配置目录不可用",
                    "No absolute configuration directory is available",
                )
                .into());
        }
        let ready = self
            .plugins
            .prepare_install(path)
            .map_err(|e| e.to_string())?;
        self.plugin_review = Some(Review::Install(Box::new(ready)));
        self.prompt(Modal::ReviewPlugin);
        Ok(())
    }
    pub fn request_plugin_enable(&mut self, info: PluginInfo) {
        self.plugin_review = Some(Review::Enable(info));
        self.prompt(Modal::ReviewPlugin);
    }
    pub fn finish_plugin_review(&mut self) -> Result<(), String> {
        let review = self.plugin_review.take().ok_or("No manifest to approve")?;
        let info = review.info().clone();
        let installed = review.installing();
        match review {
            Review::Install(reviewed) => {
                self.plugins
                    .install_prepared(*reviewed, &self.dir.join("plugins"))
                    .map_err(|e| e.to_string())?;
            }
            Review::Enable(info) => {
                if !self.plugins.approve_existing(&info.id, &info.fingerprint)
                    || !self.plugins.set_enabled(&info.id, true)
                {
                    return Err(self
                        .tr(
                            "清单已变化，重启并重新审核",
                            "The manifest has changed; restart and review the current file",
                        )
                        .into());
                }
            }
        }
        self.prefs.disabled.retain(|id| id != &info.id);
        if info.api_version == 2 {
            self.prefs
                .plugin_approvals
                .insert(info.id, info.fingerprint);
        }
        self.apply_settings();
        self.save_settings();
        self.notify(if installed {
            self.tr("插件已安装", "Plugin installed")
        } else {
            self.tr("插件已启用", "Plugin enabled")
        });
        Ok(())
    }
    pub fn remove_plugin(&mut self, id: &str) -> Result<(), notepadcp_plugins::PluginError> {
        let commands = self.plugins.command_ids_for(id);
        self.plugins.uninstall(id)?;
        self.prefs.disabled.retain(|p| p != id);
        self.prefs.plugin_approvals.remove(id);
        for command in commands {
            self.prefs.plugin_shortcuts.remove(&command);
        }
        self.apply_settings();
        self.save_settings();
        Ok(())
    }
    pub fn plugins_menu(&mut self, ui: &mut Ui<'_>) {
        let mut groups: BTreeMap<(String, String), Vec<_>> = BTreeMap::new();
        for command in self.plugins.commands() {
            groups
                .entry((command.plugin_id.into(), command.plugin_name.into()))
                .or_default()
                .push((
                    command.id.to_owned(),
                    command.name.to_owned(),
                    self.plugin_binding(command.id),
                ));
        }
        for ((id, name), commands) in groups {
            ui.key(id, |ui| {
                ui.submenu(name).children(|ui| {
                    for (command, label, key) in commands {
                        ui.key(&command, |ui| {
                            let item = ui.menu_item(label).disabled(self.tab().read_only);
                            let item = if let Some(key) = key {
                                item.shortcut(key)
                            } else {
                                item
                            };
                            if item.clicked() {
                                self.editor_focus();
                                self.plugin_command(&command);
                            }
                        });
                    }
                });
            });
        }
    }
    pub fn plugin_shortcut_pressed(&self, ui: &Ui<'_>) -> Option<String> {
        if !self.tab().view.focused || self.tab().read_only {
            return None;
        }
        self.plugins
            .commands()
            .find(|c| {
                self.plugin_binding(c.id)
                    .is_some_and(|s| ui.shortcut_pressed(s))
            })
            .map(|x| x.id.to_owned())
    }
    pub fn plugin_binding(&self, id: &str) -> Option<Shortcut> {
        let chord = crate::keymap::safe_shortcut(self.prefs.plugin_shortcuts.get(id)?)?;
        if self.regular_binding_exists(chord) {
            return None;
        }
        // A manually edited profile with two owners uses deterministic precedence.
        if self.plugins.commands().any(|c| {
            c.id < id
                && self
                    .prefs
                    .plugin_shortcuts
                    .get(c.id)
                    .and_then(|s| crate::keymap::safe_shortcut(s))
                    == Some(chord)
        }) {
            return None;
        }
        Some(chord)
    }
    fn regular_binding_exists(&self, chord: Shortcut) -> bool {
        crate::menu::Cmd::ALL
            .iter()
            .any(|&c| self.binding(c) == Some(chord))
    }
    pub fn set_plugin_binding(&mut self, id: &str, value: &str) -> Result<(), String> {
        if !self.plugins.commands().any(|c| c.id == id) {
            return Err(self
                .tr("插件命令不可用", "Plugin command is unavailable")
                .into());
        }
        if value.trim().is_empty() {
            self.prefs.plugin_shortcuts.remove(id);
        } else {
            let chord = crate::keymap::safe_shortcut(value)
                .ok_or(self.tr("请选择有效组合键", "Use a valid command shortcut"))?;
            if self.regular_binding_exists(chord)
                || self
                    .plugins
                    .commands()
                    .any(|c| c.id != id && self.plugin_binding(c.id) == Some(chord))
            {
                return Err(self
                    .tr("快捷键已被占用", "Shortcut is already assigned")
                    .into());
            }
            if self.prefs.plugin_shortcuts.len() >= 128
                && !self.prefs.plugin_shortcuts.contains_key(id)
            {
                return Err(self
                    .tr("插件快捷键数量已达上限", "Plugin shortcut limit reached")
                    .into());
            }
            self.prefs
                .plugin_shortcuts
                .insert(id.into(), chord.to_text().unwrap());
        }
        self.changed_settings = true;
        Ok(())
    }
}

pub fn valid_identifier(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
}
