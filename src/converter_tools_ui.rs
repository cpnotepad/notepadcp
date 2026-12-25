//! First-party docked Converter panel and Converter/MIME dialogs. Only fixed built-in IDs are dispatched by the host.
use crate::app::{Editor, Modal, Side};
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
    Config,
    MimeAbout,
    ConverterAbout,
}
#[derive(Default)]
pub struct ConverterState {
    tool: Tool,
    panel: ConversionPanel,
    error: String,
    config: String,
}
#[derive(Default)]
struct ConversionPanel {
    values: [String; 5],
    error: String,
    char_escaped: bool,
    input_focused: bool,
}
const TITLES: [&str; 5] = ["ASCII / UTF-8", "Decimal", "Hexadecimal", "Octal", "Binary"];
const TITLES_ZH: [&str; 5] = ["ASCII / UTF-8", "十进制", "十六进制", "八进制", "二进制"];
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
impl ConversionPanel {
    fn edit_value(&mut self, index: usize) {
        self.error.clear();
        self.char_escaped = false;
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
                mime_converter::parse_unsigned_radix(&raw, base)?
            };
            if index != 0 {
                let bytes = n.to_be_bytes();
                let offset = bytes.iter().position(|b| *b != 0).unwrap_or(15);
                self.values[0] = match String::from_utf8(bytes[offset..].to_vec()) {
                    Ok(s) if !s.chars().any(char::is_control) => s,
                    _ => {
                        self.char_escaped = true;
                        bytes[offset..]
                            .iter()
                            .map(|b| format!("\\x{b:02X}"))
                            .collect()
                    }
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
    /// Only the exact built-in reviewed host command can expose this surface.
    pub(crate) fn converter_panel_available(&self) -> bool {
        self.plugins.commands().any(|cmd| {
            cmd.plugin_id == "cpnotepad-converter"
                && cmd.id == "cpnotepad-converter.panel"
                && cmd.host_tool
        })
    }
    pub(crate) fn sync_converter_panel(&mut self) {
        if !self.converter_panel_available() {
            self.converter_tools.panel = Default::default();
            if self.side == Side::Converter {
                self.side = Side::None;
                self.editor_focus();
            }
        } else if self.side != Side::Converter {
            self.converter_tools.panel.input_focused = false;
        }
    }
    pub(crate) fn converter_input_focused(&self) -> bool {
        self.side == Side::Converter
            && self.converter_tools.panel.input_focused
            && !self.tab().view.focused
    }
    /// Invoke only after the installed command's first-party host capability is verified.
    pub fn try_converter_tool(&mut self, id: &str) -> bool {
        if id == "cpnotepad-converter.panel" {
            if !self.converter_panel_available() {
                return false;
            }
            self.side = if self.side == Side::Converter {
                Side::None
            } else {
                Side::Converter
            };
            self.converter_tools.panel.input_focused = false;
            self.editor_focus();
            return true;
        }
        let tool = match id {
            "cpnotepad-mime-tools.about" => Tool::MimeAbout,
            "cpnotepad-converter.about" => Tool::ConverterAbout,
            "cpnotepad-converter.edit-config" => Tool::Config,
            _ => return false,
        };
        self.converter_tools.tool = tool;
        self.converter_tools.error.clear();
        self.converter_tools.config.clear();
        if tool == Tool::Config {
            match read_config(&self.dir) {
                Ok(s) => self.converter_tools.config = s,
                Err(e) => self.converter_tools.error = e,
            }
        }
        self.prompt(Modal::ConverterTools);
        true
    }
    /// Inert, user-operated fields; no document change or automatic selection import.
    pub(crate) fn render_converter_panel(&mut self, ui: &mut Ui<'_>) {
        let en = self.prefs.english;
        let tr = |zh: &'static str, en_text: &'static str| if en { en_text } else { zh };
        let range = self.doc().selection();
        // No implicit multi-range / active-tab substitution.
        let selection_available =
            !range.is_empty() && range.len() <= 16 && !self.tab().multi.active(self.doc());
        let mut use_selection = false;
        let state = &mut self.converter_tools.panel;
        state.input_focused = false;
        let titles = if en { TITLES } else { TITLES_ZH };
        ui.scroll()
            .w_fill()
            .h_fill()
            .scrollbar_gutter()
            .children(|ui| {
                ui.column().w_fill().p(8).gap(7).children(|ui| {
                    ui.text(tr(
                        "编辑任一字段即可转换（128 位无符号）",
                        "Edit any field to convert (unsigned 128-bit).",
                    ))
                    .w_fill()
                    .muted()
                    .text_sm();
                    for (i, title) in titles.iter().enumerate() {
                        ui.key(i, |ui| {
                            ui.column().w_fill().gap(3).children(|ui| {
                                ui.row().w_fill().gap(2).items_center().children(|ui| {
                                    ui.text(*title).truncate().text_sm().font_semibold();
                                    ui.spacer();
                                    if ui
                                        .button(tr("复制", "Copy"))
                                        .small()
                                        .ghost()
                                        .disabled(state.values[i].is_empty())
                                        .aria_label(format!("{} {title}", tr("复制", "Copy")))
                                        .clicked()
                                    {
                                        ui.copy_text(&state.values[i]);
                                    }
                                });
                                let response = ui
                                    .text_input(&mut state.values[i])
                                    .max_length(512)
                                    .aria_label(*title)
                                    .w_fill()
                                    .mono()
                                    .response();
                                state.input_focused |= response.focused();
                                if response.changed() {
                                    state.edit_value(i);
                                }
                                if i == 0 && state.char_escaped {
                                    ui.text(tr(
                                        "非文本字节，以十六进制转义表示",
                                        "Non-text bytes shown as hex escapes.",
                                    ))
                                    .w_fill()
                                    .muted()
                                    .text_sm();
                                }
                            });
                        });
                    }
                    if !state.error.is_empty() {
                        ui.text(match state.error.as_str() {
                            "Panel input is limited to 512 bytes." => tr(
                                "输入最多 512 字节。",
                                "Panel input is limited to 512 bytes.",
                            ),
                            "Numeric rows support up to 16 UTF-8 bytes (128 bits)." => tr(
                                "数字转换最多支持 16 个 UTF-8 字节（128 位）。",
                                "Numeric rows support up to 16 UTF-8 bytes (128 bits).",
                            ),
                            "Invalid or out-of-range unsigned integer" => tr(
                                "无效或超出范围的无符号整数",
                                "Invalid or out-of-range unsigned integer",
                            ),
                            _ => &state.error,
                        })
                        .w_fill()
                        .text_sm()
                        .muted();
                    }
                    if ui
                        .button(tr("读取当前选区", "Use editor selection"))
                        .outline()
                        .small()
                        .w_fill()
                        .disabled(!selection_available)
                        .tooltip(tr(
                            "读取当前文档的单个选区（最多 16 字节）",
                            "Read one selection from the active document (up to 16 bytes).",
                        ))
                        .clicked()
                    {
                        use_selection = true;
                    }
                    if ui
                        .button(tr("清空", "Clear"))
                        .outline()
                        .small()
                        .w_fill()
                        .clicked()
                    {
                        *state = Default::default();
                    }
                });
            });
        if use_selection && selection_available {
            self.converter_tools.panel.values[0] = self.doc().text()[range].to_owned();
            self.converter_tools.panel.edit_value(0);
        }
    }
    pub fn converter_hex_format(&self) -> Result<HexFormat, String> {
        HexFormat::parse(&read_config(&self.dir)?)?.with_line_ending(self.doc().eol().as_str())
    }
    pub fn render_converter_tools(&mut self, ui: &mut Ui<'_>) {
        let en = self.prefs.english;
        let tr = |zh: &'static str, en_text: &'static str| if en { en_text } else { zh };
        let state = &mut self.converter_tools;
        match state.tool {
            Tool::Config => {
                ui.text(tr(
                    "编辑 Converter 配置文件",
                    "Edit Converter Configuration File",
                ))
                .font_semibold();
                ui.text(tr("仅保存本应用的 converter.ini，立即应用。insertSpace、uppercase：0/1；bytesPerLine：0–4096 字节（0 不换行）。默认连续大写，每16字节按文档换行。旧 separator、prefix、suffix 配置仍保留；旧 separator 与 insertSpace 二选一。","Only the app-owned converter.ini is saved and applied immediately. insertSpace, uppercase: 0/1; bytesPerLine: 0–4096 input bytes (0 disables folding). Default: compact uppercase, 16 bytes per document EOL. Legacy separator/prefix/suffix remain supported; choose either separator or insertSpace.")).muted().text_sm();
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
                let package = if state.tool == Tool::MimeAbout {
                    "cpnotepad-mime-tools"
                } else {
                    "cpnotepad-converter"
                };
                if let Some(version) = self.plugins.installed_version(package) {
                    ui.text(format!("{} {version}", tr("插件版本", "Plugin version")))
                        .muted();
                }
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
        let mut p = ConversionPanel::default();
        for (i, s) in ["A", "65", "41", "101", "1000001"].iter().enumerate() {
            p.values[i] = s.to_string();
            p.edit_value(i);
            assert_eq!(
                p.values,
                ["A", "65", "41", "101", "1000001"].map(str::to_owned)
            );
        }
        p.values[2] = "  0Xffffffffffffffffffffffffffffffff  ".into();
        p.edit_value(2);
        assert!(p.error.is_empty());
        assert_eq!(p.values[1], u128::MAX.to_string());
        assert_eq!(p.values[4], "1".repeat(128));
        p.values[3] = "0O377".into();
        p.edit_value(3);
        assert_eq!(p.values[1], "255");
        p.values[4] = "0B101010".into();
        p.edit_value(4);
        assert_eq!(p.values[1], "42");
        p.values[2] = "100000000000000000000000000000000".into();
        p.edit_value(2);
        assert!(!p.error.is_empty());
        assert!(p.values[1].is_empty());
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
        assert_eq!(app.side, Side::Converter);
        assert_eq!(app.modal, Modal::None);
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
        app.converter_tools.config =
            "[ascii2Hex]\ninsertSpace=1\nuppercase=0\nbytesPerLine=2".into();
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
        let format = app.converter_hex_format().unwrap();
        assert_eq!(format.separator, " ");
        assert!(!format.uppercase);
        assert_eq!(format.bytes_per_line, 2);
    }
    #[test]
    fn converter_actual_host_hex_encoding_eol_migration_and_undo() {
        use notepadcp_core::Eol;
        let root = tempfile::tempdir().unwrap();
        let mut app = Editor::open(root.path().join("profile"), true, vec![]);
        let profile = app.dir.clone();
        let input = "abcdefghijklmno中";
        assert_eq!(
            read_config(&profile).unwrap(),
            mime_converter::DEFAULT_CONFIG
        );
        for eol in [Eol::Lf, Eol::CrLf, Eol::Cr] {
            app.new_tab();
            app.doc_mut().replace_range(0..0, input).unwrap();
            app.doc_mut().set_eol(eol);
            app.doc_mut().set_selection(0, input.len()).unwrap();
            let expected = format!("6162636465666768696A6B6C6D6E6FE4{}B8AD", eol.as_str());
            app.plugin_command("cpnotepad-converter.hex-encode");
            assert_eq!(app.doc().text(), expected);
            assert_eq!(app.doc().selection(), 0..expected.len());
            assert!(app.doc_mut().undo());
            assert_eq!(app.doc().text(), input);
            assert!(app.doc_mut().redo());
            assert_eq!(app.doc().text(), expected);
            app.doc_mut().set_selection(0, expected.len()).unwrap();
            app.plugin_command("cpnotepad-converter.hex-decode");
            assert_eq!(app.doc().text(), input);
        }
        // Explicit pre-upgrade profile remains spaced and unwrapped.
        let old = "[ascii2Hex]\nprefix=\nsuffix=\nseparator=space\nuppercase=true\n";
        save_config(&profile, old).unwrap();
        app.new_tab();
        app.doc_mut().replace_range(0..0, "Az!").unwrap();
        app.doc_mut().set_eol(Eol::CrLf);
        app.doc_mut().set_selection(0, 3).unwrap();
        app.plugin_command("cpnotepad-converter.hex-encode");
        assert_eq!(app.doc().text(), "41 7A 21");
        assert_eq!(read_config(&profile).unwrap(), old);
        app.plugin_command("cpnotepad-converter.hex-decode");
        assert_eq!(app.doc().text(), "Az!");
        // New configured spacing, case and column width apply immediately.
        save_config(
            &profile,
            "[ascii2Hex]\ninsertSpace=1\nuppercase=0\nbytesPerLine=2",
        )
        .unwrap();
        app.doc_mut().set_selection(0, 3).unwrap();
        app.plugin_command("cpnotepad-converter.hex-encode");
        assert_eq!(app.doc().text(), "41 7a\r\n21 ");
        app.plugin_command("cpnotepad-converter.hex-decode");
        assert_eq!(app.doc().text(), "Az!");
    }
    #[test]
    fn docked_converter_real_cpui_menu_edit_copy_navigation_and_revoke() {
        use cpui::accesskit::{Action, ActionData, ActionRequest, Role, TreeId};
        fn settle(ctx: &mut cpui::Context, surface: &mut cpui::Offscreen, app: &mut Editor) {
            for _ in 0..4 {
                ctx.frame(surface, app);
            }
        }
        fn action(
            ctx: &mut cpui::Context,
            label: &str,
            role: Role,
            action: Action,
            data: Option<ActionData>,
        ) {
            let node = ctx
                .accessibility()
                .nodes
                .into_iter()
                .find(|(_, n)| n.label() == Some(label) && n.role() == role)
                .unwrap_or_else(|| panic!("missing {role:?} {label}"))
                .0;
            assert!(ctx.accessibility_action(ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: node,
                data
            }));
        }
        fn click(ctx: &mut cpui::Context, label: &str, role: Role) {
            action(ctx, label, role, Action::Click, None);
        }
        fn shortcut(
            ctx: &mut cpui::Context,
            surface: &mut cpui::Offscreen,
            app: &mut Editor,
            value: &str,
        ) {
            let key = cpui::Shortcut::parse(value).unwrap();
            ctx.input.command = key.mods.ctrl || key.mods.cmd;
            ctx.input.shift = key.mods.shift;
            ctx.input.push_shortcut(key);
            ctx.frame(surface, app);
            ctx.input.command = false;
            ctx.input.shift = false;
            settle(ctx, surface, app);
        }
        for (en, dark, width, height) in [(true, false, 1024., 700.), (false, true, 640., 390.)] {
            let root = tempfile::tempdir().unwrap();
            let mut app = Editor::open(root.path().join("profile"), true, vec![]);
            app.prefs.english = en;
            app.select_family("modern", false);
            app.select_family("modern", true);
            app.select_mode(crate::theme::Mode::System);
            let mut ctx = cpui::Context::new(app.skin().ui);
            ctx.set_window_focused(true);
            ctx.set_system_dark(dark);
            let mut surface = cpui::Offscreen::with_fonts(
                width,
                height,
                1.,
                &crate::appearance_io::editor_fonts(),
            )
            .unwrap();
            let file = root.path().join("first.txt");
            std::fs::write(&file, "A").unwrap();
            assert!(app.open_path(&file));
            settle(&mut ctx, &mut surface, &mut app);
            assert_eq!(app.dark_now, dark);
            let menu = if en { "Plugins" } else { "插件" };
            let panel = if en {
                "Conversion panel"
            } else {
                "转换面板"
            };
            click(&mut ctx, menu, Role::MenuItem);
            settle(&mut ctx, &mut surface, &mut app);
            click(&mut ctx, "Text Converter", Role::MenuItem);
            settle(&mut ctx, &mut surface, &mut app);
            click(&mut ctx, panel, Role::MenuItemCheckBox);
            settle(&mut ctx, &mut surface, &mut app);
            assert_eq!(app.side, Side::Converter);
            assert_eq!(app.modal, Modal::None);
            assert!(app.tab().view.rect.x >= 150.);
            assert!(app.tab().view.rect.w > 240.);
            let decimal = if en { "Decimal" } else { "十进制" };
            action(
                &mut ctx,
                decimal,
                Role::TextInput,
                Action::SetValue,
                Some(ActionData::Value("65".into())),
            );
            settle(&mut ctx, &mut surface, &mut app);
            assert_eq!(
                app.converter_tools.panel.values,
                ["A", "65", "41", "101", "1000001"].map(str::to_owned)
            );
            let copy = if en {
                "Copy Decimal"
            } else {
                "复制 十进制"
            };
            click(&mut ctx, copy, Role::Button);
            let output = ctx.frame(&mut surface, &mut app);
            assert_eq!(output.clipboard.as_deref(), Some("65"));
            // Editing a dock field cannot route a document-transform shortcut to the editor.
            action(&mut ctx, decimal, Role::TextInput, Action::Focus, None);
            settle(&mut ctx, &mut surface, &mut app);
            assert!(app.converter_input_focused());
            shortcut(&mut ctx, &mut surface, &mut app, "mod-d");
            assert_eq!(app.doc().text(), "A");
            if en {
                action(
                    &mut ctx,
                    decimal,
                    Role::TextInput,
                    Action::SetValue,
                    Some(ActionData::Value("0".into())),
                );
                settle(&mut ctx, &mut surface, &mut app);
                assert!(app.converter_tools.panel.char_escaped);
                assert_eq!(app.converter_tools.panel.values[0], "\\x00");
                app.doc_mut().set_selection(0, 1).unwrap();
                settle(&mut ctx, &mut surface, &mut app);
                click(&mut ctx, "Use editor selection", Role::Button);
                settle(&mut ctx, &mut surface, &mut app);
                assert_eq!(app.converter_tools.panel.values[1], "65");
                assert_eq!(app.doc().text(), "A");
                assert_eq!(app.doc().selection(), 0..1);
                app.doc_mut().set_selection(1, 1).unwrap();
            }
            // Interaction never replaces the document selection; normal editing remains available.
            assert_eq!(app.doc().text(), "A");
            app.editor_focus();
            settle(&mut ctx, &mut surface, &mut app);
            ctx.input.text.push_str("Z");
            settle(&mut ctx, &mut surface, &mut app);
            assert!(app.doc().text().contains('Z'));
            let first = app.doc().text().to_owned();
            shortcut(&mut ctx, &mut surface, &mut app, "mod-n");
            assert_eq!(app.side, Side::Converter);
            assert_eq!(app.doc().text(), "");
            assert_eq!(app.converter_tools.panel.values[1], "65");
            shortcut(&mut ctx, &mut surface, &mut app, "ctrl-pagedown");
            assert_eq!(app.doc().text(), first);
            assert_eq!(app.side, Side::Converter);
            // Close/re-open retains values, switching panels does not mutate documents.
            let close = if en {
                "Close converter panel"
            } else {
                "关闭转换面板"
            };
            click(&mut ctx, close, Role::Button);
            settle(&mut ctx, &mut surface, &mut app);
            assert_eq!(app.side, Side::None);
            app.plugin_command("cpnotepad-converter.panel");
            settle(&mut ctx, &mut surface, &mut app);
            assert_eq!(app.converter_tools.panel.values[1], "65");
            if en {
                // Native sidebar and generic approved plugin panel are independent slots.
                app.side = Side::Documents;
                settle(&mut ctx, &mut surface, &mut app);
                assert_eq!(app.side, Side::Documents);
                let plugin = root.path().join("sample.json");
                std::fs::write(
                    &plugin,
                    include_str!("../crates/plugin-sdk/examples/sample-panels.json"),
                )
                .unwrap();
                let reviewed = app.plugins.prepare_install(&plugin).unwrap();
                app.plugins
                    .install_prepared(reviewed, &app.dir.join("plugins"))
                    .unwrap();
                app.show_plugin_panel("sample-panels", "case");
                settle(&mut ctx, &mut surface, &mut app);
                assert_eq!(app.side, Side::Plugin);
                app.plugin_command("cpnotepad-converter.panel");
                settle(&mut ctx, &mut surface, &mut app);
                assert_eq!(app.side, Side::Converter);
                assert!(app.active_plugin_panel.is_none());
                assert_eq!(app.converter_tools.panel.values[1], "65");
            }
            assert!(app.plugins.set_enabled("cpnotepad-converter", false));
            app.apply_settings();
            settle(&mut ctx, &mut surface, &mut app);
            assert_eq!(app.side, Side::None);
            assert!(
                app.converter_tools
                    .panel
                    .values
                    .iter()
                    .all(String::is_empty)
            );
            assert!(app.plugins.set_enabled("cpnotepad-converter", true));
            app.plugin_command("cpnotepad-converter.panel");
            settle(&mut ctx, &mut surface, &mut app);
            assert_eq!(app.side, Side::Converter);
            assert_eq!(app.doc().text(), first);
        }
    }
}
