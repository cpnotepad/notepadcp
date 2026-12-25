//! First-party Converter and MIME dialogs. Only fixed built-in IDs are dispatched by the host.
use crate::app::{Editor, Modal};
use cpui::Ui;
use notepadcp_plugins::mime_converter::{self, HexFormat};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Panel,
    Config,
    MimeAbout,
    ConverterAbout,
}
#[derive(Default)]
pub struct ConverterState {
    tool: Tool,
    values: [String; 5],
    error: String,
    config: String,
}
const TITLES: [&str; 5] = ["ASCII / UTF-8", "Decimal", "Hexadecimal", "Octal", "Binary"];
fn config_path(root: &Path, create: bool) -> Result<PathBuf, String> {
    if !root.is_absolute() {
        return Err("Configuration directory is unavailable".into());
    }
    if create {
        fs::create_dir_all(root).map_err(|e| e.to_string())?
    }
    let dir = root.join("plugin-config");
    if create && !dir.exists() {
        fs::create_dir(&dir).map_err(|e| e.to_string())?
    }
    if let Ok(meta) = fs::symlink_metadata(&dir) {
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err("Unsafe plugin configuration directory".into());
        }
        if dir.canonicalize().map_err(|e| e.to_string())?.parent()
            != Some(root.canonicalize().map_err(|e| e.to_string())?.as_path())
        {
            return Err("Plugin config directory is not inside the application profile".into());
        }
    }
    let path = dir.join("converter.ini");
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err("Unsafe converter configuration file".into());
        }
    }
    Ok(path)
}
fn read_config(root: &Path) -> Result<String, String> {
    let path = config_path(root, false)?;
    match fs::File::open(path) {
        Ok(file) => {
            let mut text = String::new();
            file.take(4097)
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            if text.len() > 4096 {
                return Err("Converter configuration exceeds 4 KiB".into());
            };
            Ok(text)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok(mime_converter::DEFAULT_CONFIG.into())
        }
        Err(e) => Err(e.to_string()),
    }
}
fn save_config(root: &Path, text: &str) -> Result<(), String> {
    HexFormat::parse(text)?;
    let path = config_path(root, true)?;
    let mut staged =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("Configuration parent missing")?)
            .map_err(|e| e.to_string())?;
    staged
        .write_all(text.as_bytes())
        .and_then(|_| staged.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    staged.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
impl ConverterState {
    fn edit_value(&mut self, index: usize) {
        self.error.clear();
        let raw = self.values[index].clone();
        for (i, v) in self.values.iter_mut().enumerate() {
            if i != index {
                v.clear()
            }
        }
        if raw.is_empty() {
            return;
        }
        if raw.len() > 512 {
            self.error = "Panel input is limited to 512 bytes.".into();
            return;
        }
        let outcome = (|| -> Result<(), String> {
            // ASCII is interpreted as a big-endian integer; preserve the source bytes.
            let n = if index == 0 {
                if raw.len() > 16 {
                    return Err("Numeric rows support up to 16 UTF-8 bytes (128 bits).".into());
                }
                raw.bytes().fold(0u128, |n, b| (n << 8) | b as u128)
            } else {
                let base = [0, 10, 16, 8, 2][index];
                let s = raw.trim();
                let clean = s
                    .strip_prefix(match index {
                        2 => "0x",
                        3 => "0o",
                        4 => "0b",
                        _ => "\0",
                    })
                    .unwrap_or(s);
                u128::from_str_radix(clean, base)
                    .map_err(|_| "Invalid or out-of-range unsigned integer")?
            };
            if index != 0 {
                let bytes = n.to_be_bytes();
                let offset = bytes.iter().position(|b| *b != 0).unwrap_or(15);
                self.values[0] = match String::from_utf8(bytes[offset..].to_vec()) {
                    Ok(s) if !s.chars().any(char::is_control) => s,
                    _ => bytes[offset..]
                        .iter()
                        .map(|b| format!("\\x{b:02X}"))
                        .collect(),
                }
            }
            for (i, text) in [
                (1, n.to_string()),
                (2, format!("{n:X}")),
                (3, format!("{n:o}")),
                (4, format!("{n:b}")),
            ] {
                if i != index {
                    self.values[i] = text
                }
            }
            Ok(())
        })();
        if let Err(e) = outcome {
            self.error = e
        }
    }
}
impl Editor {
    /// Invoke only after the installed command's first-party host capability is verified.
    pub fn try_converter_tool(&mut self, id: &str) -> bool {
        let tool = match id {
            "cpnotepad-mime-tools.about" => Tool::MimeAbout,
            "cpnotepad-converter.about" => Tool::ConverterAbout,
            "cpnotepad-converter.panel" => Tool::Panel,
            "cpnotepad-converter.edit-config" => Tool::Config,
            _ => return false,
        };
        self.converter_tools = ConverterState {
            tool,
            ..Default::default()
        };
        if tool == Tool::Config {
            match read_config(&self.dir) {
                Ok(s) => self.converter_tools.config = s,
                Err(e) => self.converter_tools.error = e,
            }
        }
        if tool == Tool::Panel {
            let r = self.doc().selection();
            if !r.is_empty() && r.len() <= 512 {
                self.converter_tools.values[0] = self.doc().text()[r].into();
                self.converter_tools.edit_value(0);
            }
        }
        self.prompt(Modal::ConverterTools);
        true
    }
    pub fn converter_hex_format(&self) -> Result<HexFormat, String> {
        HexFormat::parse(&read_config(&self.dir)?)
    }
    pub fn render_converter_tools(&mut self, ui: &mut Ui<'_>) {
        let en = self.prefs.english;
        let tr = |zh: &'static str, en_text: &'static str| if en { en_text } else { zh };
        let state = &mut self.converter_tools;
        match state.tool {
            Tool::Panel => {
                ui.text(tr("转换面板", "Conversion Panel")).font_semibold();
                ui.text(tr(
                    "编辑任一字段，其他字段将同步转换；支持 128 位无符号数。",
                    "Edit any field to update the others. Supports 128-bit unsigned values.",
                ))
                .muted()
                .text_sm();
                for (i, title) in TITLES.iter().enumerate() {
                    let mut changed = false;
                    ui.key(i.to_string(), |ui| {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            ui.text(*title).w(105);
                            changed = ui
                                .text_input(&mut state.values[i])
                                .max_length(512)
                                .aria_label(*title)
                                .w_fill()
                                .mono()
                                .changed();
                            if ui
                                .button(tr("复制", "Copy"))
                                .small()
                                .outline()
                                .disabled(state.values[i].is_empty())
                                .clicked()
                            {
                                ui.copy_text(&state.values[i]);
                            }
                        });
                    });
                    if changed {
                        state.edit_value(i)
                    }
                }
                if !state.error.is_empty() {
                    ui.text(&state.error).muted().text_sm();
                }
                ui.row().w_fill().justify_end().children(|ui| {
                    if ui.button(tr("清空", "Clear")).outline().small().clicked() {
                        *state = ConverterState::default();
                    }
                });
            }
            Tool::Config => {
                ui.text(tr(
                    "编辑 Converter 配置文件",
                    "Edit Converter Configuration File",
                ))
                .font_semibold();
                ui.text(tr("仅保存本应用的 converter.ini。立即用于 ASCII ↔ Hex 转换。separator 可用 space 或 tab。","Only the app-owned converter.ini is saved. Changes apply immediately to ASCII ↔ Hex. Use space or tab as separators.")).muted().text_sm();
                ui.textarea(&mut state.config)
                    .max_length(4096)
                    .aria_label("converter.ini")
                    .mono()
                    .multiline(5)
                    .w_fill();
                if !state.error.is_empty() {
                    ui.text(&state.error).muted().text_sm();
                }
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui
                        .button(tr("恢复默认", "Restore defaults"))
                        .outline()
                        .small()
                        .clicked()
                    {
                        state.config = mime_converter::DEFAULT_CONFIG.into();
                        state.error.clear();
                    }
                    if ui
                        .button(tr("保存配置", "Save configuration"))
                        .primary()
                        .small()
                        .disabled(state.config.len() > 4096)
                        .clicked()
                    {
                        state.error = match save_config(&self.dir, &state.config) {
                            Ok(()) => tr("配置已保存", "Configuration saved").into(),
                            Err(e) => e,
                        };
                    }
                });
            }
            Tool::MimeAbout | Tool::ConverterAbout => {
                ui.text(if state.tool == Tool::MimeAbout {
                    "MIME Tools"
                } else {
                    "Converter"
                })
                .font_semibold();
                ui.text(tr(
                    "NotepadCP 内置插件 · MIT 许可证",
                    "NotepadCP built-in extension · MIT license",
                ))
                .muted();
                ui.text(if state.tool == Tool::MimeAbout {
                    tr(
                        "Base64、URL、Quoted-printable 与 SAML 文本转换。",
                        "Base64, URL, quoted-printable and SAML text conversions.",
                    )
                } else {
                    tr(
                        "UTF-8 文本、十进制、十六进制、八进制和二进制转换。",
                        "UTF-8 text, decimal, hexadecimal, octal and binary conversion.",
                    )
                });
                ui.text(tr(
                    "独立实现，不包含第三方插件源代码。",
                    "Independent implementation; no third-party plugin source code included.",
                ))
                .muted()
                .text_sm();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn configuration_is_owned_and_live() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            read_config(root.path()).unwrap(),
            mime_converter::DEFAULT_CONFIG
        );
        save_config(root.path(), "[ascii2Hex]\nprefix=0x").unwrap();
        assert_eq!(
            HexFormat::parse(&read_config(root.path()).unwrap())
                .unwrap()
                .prefix,
            "0x"
        );
        assert!(save_config(root.path(), "[ascii2Hex]\nuppercase=bad").is_err());
        assert_eq!(
            HexFormat::parse(&read_config(root.path()).unwrap())
                .unwrap()
                .prefix,
            "0x"
        );
    }
    #[test]
    fn converts_from_every_field() {
        let mut p = ConverterState::default();
        for (i, s) in ["A", "65", "41", "101", "1000001"].iter().enumerate() {
            p.values[i] = s.to_string();
            p.edit_value(i);
            assert_eq!(
                p.values,
                ["A", "65", "41", "101", "1000001"].map(str::to_owned)
            );
        }
        p.values[1] = "invalid".into();
        p.edit_value(1);
        assert!(!p.error.is_empty());
        assert!(p.values[0].is_empty());
    }
    #[test]
    fn actual_cpui_panel_and_configuration_render_and_save() {
        let root = tempfile::tempdir().unwrap();
        let mut app = Editor::open(root.path().join("profile"), true, vec![]);
        app.prefs.english = true;
        let mut ctx = cpui::Context::new(app.skin().ui);
        ctx.set_window_focused(true);
        let mut surface =
            cpui::Offscreen::with_fonts(760., 490., 1., &crate::appearance_io::editor_fonts())
                .unwrap();
        assert!(app.try_converter_tool("cpnotepad-converter.panel"));
        for _ in 0..5 {
            ctx.frame(&mut surface, &mut app);
        }
        let labels = ctx
            .accessibility()
            .nodes
            .into_iter()
            .filter_map(|(_, n)| n.label().map(str::to_owned))
            .collect::<Vec<_>>();
        for name in TITLES {
            assert!(labels.iter().any(|label| label == name), "{name}");
        }
        assert!(app.try_converter_tool("cpnotepad-converter.edit-config"));
        app.converter_tools.config = "[ascii2Hex]\nprefix=0x".into();
        for _ in 0..5 {
            ctx.frame(&mut surface, &mut app);
        }
        let id = ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| {
                n.label() == Some("Save configuration") && n.role() == cpui::accesskit::Role::Button
            })
            .unwrap()
            .0;
        assert!(ctx.accessibility_action(cpui::accesskit::ActionRequest {
            action: cpui::accesskit::Action::Click,
            target_tree: cpui::accesskit::TreeId::ROOT,
            target_node: id,
            data: None,
        }));
        for _ in 0..5 {
            ctx.frame(&mut surface, &mut app);
        }
        assert_eq!(app.converter_hex_format().unwrap().prefix, "0x");
    }
}
