//! One action catalogue backs the menu, tooltip, visible mapper and key dispatcher.
use crate::{app::Editor, menu::Cmd};
use cpui::{Shortcut, Ui};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Mapper {
    pub filter: String,
    editing: Option<Cmd>,
    plugin_mode: bool,
    editing_plugin: Option<String>,
    value: String,
    error: String,
}
impl Cmd {
    fn reserved(self) -> bool {
        use Cmd::*;
        matches!(
            self,
            Cut | Copy
                | Paste
                | Delete
                | Undo
                | Redo
                | SelectAll
                | Unindent
                | Exit
                | MoveUp
                | MoveDown
                | Previous
                | Next
                | MoveTabLeft
                | MoveTabRight
                | TabOrderNext
                | TabOrderPrevious
        )
    }
}

pub(crate) fn safe_shortcut(input: &str) -> Option<Shortcut> {
    if input.len() > 52 {
        return None;
    }
    let raw = input
        .trim()
        .to_ascii_lowercase()
        .replace("ctrl+", "mod-")
        .replace("control+", "ctrl-")
        .replace("command+", "mod-")
        .replace("option+", "alt-")
        .replace('+', "-");
    let shortcut = Shortcut::parse(&raw)?;
    let text = shortcut.to_text()?;
    let key = text.split('-').next_back().unwrap_or("");
    let function = key
        .strip_prefix('f')
        .and_then(|f| f.parse::<u32>().ok())
        .is_some_and(|n| (1..=12).contains(&n));
    let printable = key.len() == 1 || key == "space" || text.ends_with("--");
    if !(function || (printable && (shortcut.mods.ctrl || shortcut.mods.cmd || shortcut.mods.alt)))
    {
        return None;
    }
    // On macOS, an Option-only character is text (for instance Option+C inserts ç).
    // Refuse custom bindings that would claim a printable system input chord.
    if cfg!(target_os = "macos")
        && printable
        && shortcut.mods.alt
        && !shortcut.mods.ctrl
        && !shortcut.mods.cmd
    {
        return None;
    }
    if ["mod-shift-z", "mod-f4", "alt-f4", "mod-alt-shift-s", "f10"]
        .into_iter()
        .any(|s| Shortcut::parse(s) == Some(shortcut))
    {
        return None;
    }
    Some(shortcut)
}
fn resolve(changes: &BTreeMap<String, String>, cmd: Cmd) -> Option<Shortcut> {
    if !cmd.reserved()
        && let Some(key) = changes.get(cmd.key())
    {
        if key.is_empty() {
            return None;
        }
        if let Some(shortcut) = safe_shortcut(key) {
            return Some(shortcut);
        }
    }
    cmd.binding()
}

pub fn validated(saved: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    // Clearing and reassigning a key is valid. Never allow a malformed profile to
    // replace a standard editing key (or let two live actions share one shortcut).
    for &cmd in Cmd::ALL {
        if !cmd.reserved()
            && let Some(key) = saved.get(cmd.key())
            && (key.is_empty() || safe_shortcut(key).is_some())
        {
            map.insert(cmd.key().into(), key.clone());
        }
    }
    loop {
        let mut used = vec![];
        let mut remove = None;
        for &cmd in Cmd::ALL {
            let Some(binding) = resolve(&map, cmd) else {
                continue;
            };
            if let Some((_, previous)) = used.iter().find(|(k, _)| *k == binding) {
                remove = Some(if map.contains_key(cmd.key()) {
                    cmd
                } else {
                    *previous
                });
                break;
            }
            used.push((binding, cmd));
        }
        let Some(cmd) = remove else { break };
        if map.remove(cmd.key()).is_none() {
            break;
        }
    }
    map
}

impl Editor {
    pub fn binding(&self, cmd: Cmd) -> Option<Shortcut> {
        resolve(&self.prefs.shortcuts, cmd)
    }
    fn set_shortcut(&mut self, cmd: Cmd, input: &str) -> bool {
        if cmd.reserved() {
            return false;
        }
        let shortcut = if input.trim().is_empty() {
            None
        } else if let Some(k) = safe_shortcut(input) {
            Some(k)
        } else {
            self.mapper.error = self
                .tr(
                    "请使用组合键或 F1 至 F12，避开系统保留键。",
                    "Use modifiers or F1 to F12. Avoid reserved shortcuts.",
                )
                .into();
            return false;
        };
        if let Some(other) = Cmd::ALL
            .iter()
            .copied()
            .find(|&other| other != cmd && shortcut.is_some() && self.binding(other) == shortcut)
        {
            self.mapper.error = format!(
                "{} {}",
                self.tr("快捷键已被占用：", "Already used by"),
                other.label(self.prefs.english)
            );
            return false;
        }
        if let Some(chord) = shortcut
            && self
                .plugins
                .commands()
                .any(|p| self.plugin_binding(p.id) == Some(chord))
        {
            self.mapper.error = self
                .tr("快捷键已分配给插件", "Shortcut is assigned to a plugin")
                .into();
            return false;
        }
        if cmd.binding() == shortcut {
            self.prefs.shortcuts.remove(cmd.key());
        } else {
            self.prefs.shortcuts.insert(
                cmd.key().into(),
                shortcut.and_then(Shortcut::to_text).unwrap_or_default(),
            );
        }
        self.changed_settings = true;
        self.mapper.editing = None;
        self.mapper.error.clear();
        true
    }
    pub fn shortcut_mapper(&mut self, ui: &mut Ui<'_>) {
        let english = self.prefs.english;
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        if let Some(id) = self.mapper.editing_plugin.clone() {
            let name = self
                .plugins
                .commands()
                .find(|p| p.id == id)
                .map(|p| p.name.to_owned());
            if let Some(name) = name {
                ui.text(name).font_semibold();
                ui.text_input(&mut self.mapper.value)
                    .w_fill()
                    .autofocus()
                    .placeholder("Ctrl+Shift+K");
                ui.text(tr("留空可解除快捷键。", "Leave empty to unbind."))
                    .muted()
                    .text_sm();
                if !self.mapper.error.is_empty() {
                    ui.text(&self.mapper.error).text_sm();
                }
                ui.row().gap(8).w_fill().justify_end().children(|ui| {
                    if ui.button(tr("返回", "Back")).small().ghost().clicked() {
                        self.mapper.editing_plugin = None;
                    }
                    if ui
                        .button(tr("恢复插件默认", "Restore default"))
                        .small()
                        .outline()
                        .clicked()
                    {
                        self.restore_plugin_binding(&id);
                        self.mapper.editing_plugin = None;
                        self.mapper.error.clear();
                    }
                    if ui.button(tr("应用", "Apply")).small().primary().clicked() {
                        match self.set_plugin_binding(&id, &self.mapper.value.clone()) {
                            Ok(()) => {
                                self.mapper.editing_plugin = None;
                                self.mapper.error.clear();
                            }
                            Err(e) => self.mapper.error = e,
                        }
                    }
                });
                return;
            }
            self.mapper.editing_plugin = None;
        }
        if let Some(cmd) = self.mapper.editing {
            ui.text(cmd.label(english)).font_semibold();
            ui.text_input(&mut self.mapper.value)
                .w_fill()
                .autofocus()
                .placeholder("Ctrl+Shift+K");
            ui.text(tr(
                "输入组合键，例如 Ctrl+Shift+K。留空可移除原快捷键。",
                "Example: Ctrl+Shift+K. Leave empty to unbind.",
            ))
            .muted()
            .text_sm();
            if !self.mapper.error.is_empty() {
                ui.text(&self.mapper.error).text_sm();
            }
            ui.row().gap(8).w_fill().justify_end().children(|ui| {
                if ui.button(tr("返回", "Back")).small().ghost().clicked() {
                    self.mapper.editing = None;
                }
                if ui
                    .button(tr("恢复默认", "Default"))
                    .small()
                    .outline()
                    .clicked()
                {
                    self.set_shortcut(
                        cmd,
                        &cmd.binding()
                            .and_then(Shortcut::to_text)
                            .unwrap_or_default(),
                    );
                }
                if ui.button(tr("应用", "Apply")).small().primary().clicked() {
                    self.set_shortcut(cmd, &self.mapper.value.clone());
                }
            });
            return;
        }
        ui.row().items_center().gap(8).children(|ui| {
            for (value, label) in [
                (false, tr("主程序命令", "Editor commands")),
                (true, tr("插件命令", "Plugin commands")),
            ] {
                let button = ui.button(label).small();
                if (if self.mapper.plugin_mode == value {
                    button.primary()
                } else {
                    button.ghost()
                })
                .clicked()
                {
                    self.mapper.plugin_mode = value;
                    self.mapper.filter.clear();
                }
            }
        });
        ui.text_input(&mut self.mapper.filter)
            .w_fill()
            .placeholder(tr("筛选命令或快捷键", "Filter commands or shortcuts"));
        let query = self.mapper.filter.trim().to_lowercase();
        let h = (ui.window_size().1 - 195.).clamp(126., 420.);
        ui.scroll().h(h).w_fill().scrollbar_gutter().children(|ui| {
            if self.mapper.plugin_mode {
                let entries = self
                    .plugins
                    .commands()
                    .filter(|p| p.input != notepadcp_plugins::CommandInput::PanelState)
                    .map(|p| (p.id.to_owned(), p.name.to_owned(), p.plugin_name.to_owned()))
                    .collect::<Vec<_>>();
                for (id, name, plugin) in entries {
                    let key = self
                        .plugin_binding(&id)
                        .map(|k| k.to_string())
                        .unwrap_or_default();
                    if !query.is_empty()
                        && ![&id, &name, &plugin, &key]
                            .iter()
                            .any(|s| s.to_lowercase().contains(&query))
                    {
                        continue;
                    }
                    ui.key(&id, |ui| {
                        ui.row()
                            .items_center()
                            .w_fill()
                            .gap(7)
                            .py(2)
                            .children(|ui| {
                                ui.column().w_fill().gap(1).children(|ui| {
                                    ui.text(&name).truncate().w_fill();
                                    ui.text(&plugin).truncate().w_fill().muted().text_sm();
                                });
                                if !key.is_empty() {
                                    ui.kbd(&key);
                                }
                                if ui
                                    .button(tr("修改", "Edit"))
                                    .small()
                                    .outline()
                                    .w(60)
                                    .clicked()
                                {
                                    self.mapper.editing_plugin = Some(id.clone());
                                    self.mapper.value = self
                                        .plugin_binding(&id)
                                        .and_then(Shortcut::to_text)
                                        .unwrap_or_default();
                                    self.mapper.error.clear();
                                }
                            });
                    });
                }
                return;
            }
            for &cmd in Cmd::ALL {
                let label = cmd.label(english);
                let key = self.binding(cmd).map(|k| k.to_string()).unwrap_or_default();
                if !query.is_empty()
                    && ![cmd.info().0, cmd.info().1, &key]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&query))
                {
                    continue;
                }
                ui.key(cmd.key(), |ui| {
                    ui.row()
                        .items_center()
                        .w_fill()
                        .gap(8)
                        .py(2)
                        .children(|ui| {
                            ui.text(label).w_fill().truncate();
                            if !key.is_empty() {
                                ui.kbd(&key);
                            }
                            if cmd.reserved() {
                                ui.text(tr("固定", "Fixed")).w(60).muted().text_sm();
                            } else if ui
                                .button(tr("修改", "Edit"))
                                .small()
                                .outline()
                                .w(60)
                                .clicked()
                            {
                                self.mapper.editing = Some(cmd);
                                self.mapper.value = self
                                    .binding(cmd)
                                    .and_then(Shortcut::to_text)
                                    .unwrap_or_default();
                                self.mapper.error.clear();
                            }
                        });
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn active_chord_persists_duplicate_is_blocked_and_host_keys_stay_reserved() {
        let root = tempfile::tempdir().unwrap();
        let mut app = Editor::open(root.path().into(), true, vec![]);
        assert!(!app.set_shortcut(Cmd::New, "z"));
        assert!(!app.set_shortcut(Cmd::New, "Ctrl+Z"));
        assert!(!app.set_shortcut(Cmd::New, "Ctrl+S"));
        assert!(!app.set_shortcut(Cmd::Copy, "F10"));
        assert!(app.set_shortcut(Cmd::New, "Ctrl+Shift+K"));
        app.save_settings();
        let mut saved = Editor::open(root.path().into(), true, vec![]);
        assert_eq!(saved.binding(Cmd::New), Shortcut::parse("mod-shift-k"));
        assert!(saved.set_shortcut(Cmd::New, ""));
        assert_eq!(saved.binding(Cmd::New), None);
        assert!(saved.set_shortcut(Cmd::New, "mod-n"));
        assert!(saved.prefs.shortcuts.is_empty());
    }
}
