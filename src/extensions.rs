//! Local review, stable command registration and user-controlled plugin bindings.
use crate::app::{Editor, Modal};
use cpui::{Shortcut, Ui};
use notepadcp_plugins::{PluginInfo, PluginInstall};
use std::{collections::BTreeMap, path::Path};

pub enum Review {
    Install(Box<PluginInstall>),
    Market(Box<PluginInstall>, Box<notepadcp_plugins::market::Entry>),
    Enable(PluginInfo),
}
impl Review {
    pub fn info(&self) -> &PluginInfo {
        match self {
            Self::Install(p) | Self::Market(p, _) => p.info(),
            Self::Enable(p) => p,
        }
    }
    pub fn installing(&self) -> bool {
        matches!(self, Self::Install(_) | Self::Market(_, _))
    }
    pub fn updating(&self) -> bool {
        matches!(self,Self::Market(p,_) if p.updating())
    }
    pub fn market(&self) -> Option<&notepadcp_plugins::market::Entry> {
        if let Self::Market(_, entry) = self {
            Some(entry)
        } else {
            None
        }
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
        let updating = review.updating();
        let previous_commands = if updating {
            self.plugins.command_ids_for(&info.id)
        } else {
            vec![]
        };
        match review {
            Review::Install(reviewed) | Review::Market(reviewed, _) => {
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
        if !updating {
            self.prefs.disabled.retain(|id| id != &info.id);
        }
        if info.executes_wasm {
            self.prefs
                .plugin_approvals
                .insert(info.id.clone(), info.fingerprint);
        } else {
            self.prefs.plugin_approvals.remove(&info.id);
        }
        if updating {
            let remaining = self.plugins.command_ids_for(&info.id);
            for id in previous_commands {
                if !remaining.contains(&id) {
                    self.prefs.plugin_shortcuts.remove(&id);
                }
            }
        }
        if installed {
            self.market.select_installed(info.id);
        }
        self.apply_settings();
        self.save_settings();
        self.notify(if updating {
            self.tr("插件已更新", "Plugin updated")
        } else if installed {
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
        self.plugin_event_permissions_menu(ui);
        let mut groups: BTreeMap<(String, String), Vec<_>> = BTreeMap::new();
        for command in self.plugins.commands() {
            groups
                .entry((command.plugin_id.into(), command.plugin_name.into()))
                .or_default()
                .push((
                    command.id.to_owned(),
                    command.name.to_owned(),
                    self.plugin_binding(command.id),
                    command.host_tool
                        || command.output == notepadcp_plugins::CommandOutput::NewDocument,
                ));
        }
        for ((id, name), commands) in groups {
            ui.key(id, |ui| {
                ui.submenu(name).children(|ui| {
                    for (command, label, key, nonmutating_dispatch) in commands {
                        ui.key(&command, |ui| {
                            let item = ui
                                .menu_item(label)
                                .disabled(self.tab().read_only && !nonmutating_dispatch);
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
    /// A per-editor context slot, never an insertion into the host command namespace.
    /// Right-click has already activated its corresponding pane before this menu is built.
    pub fn plugin_context_menu(&mut self, ui: &mut Ui<'_>) {
        let entries: Vec<_> = self
            .plugins
            .commands()
            .filter(|c| c.context_menu.visible(!self.doc().selection().is_empty()))
            .map(|c| {
                (
                    c.id.to_owned(),
                    format!("{} · {}", c.plugin_name, c.name),
                    self.plugin_binding(c.id),
                    self.tab().read_only
                        && !c.host_tool
                        && c.output != notepadcp_plugins::CommandOutput::NewDocument,
                )
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        ui.menu_separator();
        ui.submenu(self.tr("插件命令", "Plugin actions"))
            .children(|ui| {
                // Keep the native editor context menu responsive; every command remains in Plugins.
                for (id, name, key, disabled) in entries.iter().take(12) {
                    ui.key(id, |ui| {
                        let row = ui.menu_item(name).disabled(*disabled);
                        let row = if let Some(key) = key {
                            row.shortcut(*key)
                        } else {
                            row
                        };
                        if row.clicked() {
                            self.editor_focus();
                            self.plugin_command(id);
                        }
                    });
                }
                if entries.len() > 12 {
                    ui.menu_item(self.tr("其余命令请见插件菜单", "More commands in Plugins menu"))
                        .disabled(true);
                }
            });
    }
    pub fn plugin_shortcut_pressed(&self, ui: &Ui<'_>) -> Option<String> {
        if !self.tab().view.focused {
            return None;
        }
        self.plugins
            .commands()
            .find(|c| {
                (!self.tab().read_only
                    || c.host_tool
                    || c.output == notepadcp_plugins::CommandOutput::NewDocument)
                    && self
                        .plugin_binding(c.id)
                        .is_some_and(|s| ui.shortcut_pressed(s))
            })
            .map(|x| x.id.to_owned())
    }
    pub fn plugin_binding(&self, id: &str) -> Option<Shortcut> {
        let command = self.plugins.commands().find(|c| c.id == id)?;
        let candidate = |c: notepadcp_plugins::CommandInfo<'_>| {
            let user = self.prefs.plugin_shortcuts.get(c.id);
            let raw = user.map(String::as_str).or(c.default_shortcut)?;
            crate::keymap::safe_shortcut(raw).map(|key| (key, user.is_some()))
        };
        let (key, mine_is_user) = candidate(command)?;
        if self.regular_binding_exists(key) {
            return None;
        }
        // Explicit assignments win over suggestions. Ties (including an
        // externally changed profile) are deterministic, never package load order.
        if self.plugins.commands().any(|other| {
            other.id != id
                && candidate(other).is_some_and(|(other_key, other_is_user)| {
                    other_key == key
                        && ((other_is_user && !mine_is_user)
                            || (other_is_user == mine_is_user && other.id < id))
                })
        }) {
            return None;
        }
        Some(key)
    }
    pub fn restore_plugin_binding(&mut self, id: &str) {
        self.prefs.plugin_shortcuts.remove(id);
        self.changed_settings = true;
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
        if self.prefs.plugin_shortcuts.len() >= 128 && !self.prefs.plugin_shortcuts.contains_key(id)
        {
            return Err(self
                .tr("插件快捷键数量已达上限", "Plugin shortcut limit reached")
                .into());
        }
        if value.trim().is_empty() {
            // Empty is an explicit opt-out, not "use the manifest default".
            self.prefs.plugin_shortcuts.insert(id.into(), String::new());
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
