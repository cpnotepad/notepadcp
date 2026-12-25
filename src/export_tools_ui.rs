// SPDX-License-Identifier: MIT
//! Explicit host actions for the built-in source export tool.
use crate::plugin_text_export::{TextExportAuthorization, text_export_target};
#[cfg(test)]
use crate::tests::first_party_command_dispatch_tests::matrix_clipboard as rich_clipboard;
use crate::{
    app::{Editor, Modal},
    files::{Flow, Picker},
};
use cpui::{Color, FileDialog};
use notepadcp_core::{CopyOverwrite, Document, ProtectedExportFile};
#[cfg(not(test))]
use notepadcp_platform::rich_clipboard;
use notepadcp_plugins::{Highlight, TokenKind};
use std::{
    fmt::Write as _,
    ops::Range,
    path::{Path, PathBuf},
};

const MAX_SOURCE: usize = 2 * 1024 * 1024;
const MAX_RENDERED: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Html,
    Rtf,
    Text,
}
impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Rtf => "rtf",
            Self::Text => "txt",
        }
    }
}
struct Pending {
    format: Format,
    name: String,
    bytes: String,
    protected: Vec<ProtectedExportFile>,
    authorization: Option<TextExportAuthorization>,
}
#[derive(Default)]
pub struct ExportToolsState {
    pending: Option<Pending>,
    overwrite: Option<CopyOverwrite>,
    generation: u64,
}
impl ExportToolsState {
    pub fn cancel(&mut self) {
        self.pending = None;
        self.overwrite = None;
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn has_overwrite(&self) -> bool {
        self.overwrite.is_some()
    }
    pub(crate) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn is_plugin_text(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.format == Format::Text)
    }
}

struct Style {
    background: u32,
    colors: [u32; 16],
    classic: bool,
    tab_width: usize,
}

fn rgb(c: Color) -> u32 {
    let component = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
    (component(c.r) << 16) | (component(c.g) << 8) | component(c.b)
}
fn token_index(kind: TokenKind) -> usize {
    match kind {
        TokenKind::Keyword => 1,
        TokenKind::String => 2,
        TokenKind::Comment => 3,
        TokenKind::Number => 4,
        TokenKind::Markup => 5,
        TokenKind::MarkdownHeading => 6,
        TokenKind::MarkdownLink => 7,
        TokenKind::MarkdownDestination => 8,
        TokenKind::MarkdownStrong => 9,
        TokenKind::MarkdownEmphasis => 10,
        TokenKind::MarkdownStrongEmphasis => 11,
        TokenKind::MarkdownStrike => 12,
        TokenKind::MarkdownMarker => 13,
        TokenKind::MarkdownFence => 14,
        TokenKind::Operator => 15,
    }
}

// Highlight the complete document (rather than parsing a fragment out of context).
// Clip the actual token ranges to the selected text, including intervening plain text.
fn runs<'a>(
    text: &'a str,
    selected: Range<usize>,
    tokens: &[Highlight],
) -> Result<Vec<(&'a str, usize)>, &'static str> {
    let mut cursor = selected.start;
    if text.get(selected.clone()).is_none() {
        return Err("Invalid export selection");
    }
    let mut result = Vec::new();
    for h in tokens {
        if h.range.end <= cursor {
            continue;
        }
        if h.range.start >= selected.end {
            break;
        }
        let start = h.range.start.max(cursor);
        let end = h.range.end.min(selected.end);
        if start >= end {
            continue;
        }
        let plain = text.get(cursor..start).ok_or("Invalid syntax range")?;
        if !plain.is_empty() {
            result.push((plain, 0));
        }
        result.push((
            text.get(start..end).ok_or("Invalid syntax range")?,
            token_index(h.kind),
        ));
        cursor = end;
    }
    if cursor < selected.end {
        result.push((&text[cursor..selected.end], 0));
    }
    Ok(result)
}
fn html_escape(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\0' => out.push_str("&#xfffd;"),
            _ => out.push(c),
        }
    }
}
fn html_fragment(runs: &[(&str, usize)], style: &Style) -> String {
    let mut out = format!(
        "<pre style=\"margin:0;white-space:pre;tab-size:{};font-family:monospace;background:#{:06x};color:#{:06x}\"><span></span>",
        style.tab_width, style.background, style.colors[0]
    );
    for &(text, n) in runs {
        if n == 0 {
            html_escape(&mut out, text);
            continue;
        }
        let bold = matches!(n, 6 | 9 | 11) || n == 1 && style.classic;
        let italic = matches!(n, 10 | 11);
        let decoration = if n == 12 {
            ";text-decoration:line-through"
        } else if n == 8 {
            ";text-decoration:underline"
        } else {
            ""
        };
        let _ = write!(
            out,
            "<span style=\"color:#{:06x}{}{}{}\">",
            style.colors[n],
            if bold { ";font-weight:bold" } else { "" },
            if italic { ";font-style:italic" } else { "" },
            decoration
        );
        html_escape(&mut out, text);
        out.push_str("</span>");
    }
    out.push_str("</pre>");
    out
}
fn html_document(fragment: &str) -> String {
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>Source export</title></head><body>{fragment}</body></html>\n"
    )
}
fn rtf_escape(out: &mut String, text: &str, last_cr: &mut bool) {
    for c in text.chars() {
        if c == '\n' && *last_cr {
            *last_cr = false;
            continue;
        }
        *last_cr = c == '\r';
        match c {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\n' | '\r' => out.push_str("\\line\n"),
            '\t' => out.push_str("\\tab "),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0; 2];
                for &mut unit in c.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{}?", unit as i16);
                }
            }
        }
    }
}
fn rtf_document(runs: &[(&str, usize)], style: &Style) -> String {
    let mut out = String::from(
        "{\\rtf1\\ansi\\ansicpg1252\\uc1\\deff0{\\fonttbl{\\f0\\fmodern Courier New;}}{\\colortbl;",
    );
    for c in style.colors.into_iter().chain([style.background]) {
        let _ = write!(
            out,
            "\\red{}\\green{}\\blue{};",
            c >> 16 & 255,
            c >> 8 & 255,
            c & 255
        );
    }
    let _ = write!(
        out,
        "}}\\viewkind4\\pard\\f0\\fs22\\deftab{}\\highlight17 ",
        style.tab_width * 132
    );
    let mut last_cr = false;
    for &(text, n) in runs {
        let _ = write!(
            out,
            "\\cf{}\\b{}\\i{}\\strike{}\\ul{} ",
            n + 1,
            (matches!(n, 6 | 9 | 11) || n == 1 && style.classic) as u8,
            matches!(n, 10 | 11) as u8,
            (n == 12) as u8,
            (n == 8) as u8
        );
        rtf_escape(&mut out, text, &mut last_cr);
    }
    out.push('}');
    out
}

impl Editor {
    /// Caller must verify that this ID is an enabled, trusted built-in host command.
    pub fn try_export_tool(&mut self, id: &str) -> bool {
        let (format, save, copy_html, copy_rtf) = match id {
            "cpnotepad-export-tools.html" => (Format::Html, false, false, false),
            "cpnotepad-export-tools.rtf" => (Format::Rtf, false, false, false),
            "cpnotepad-export-tools.save-html" => (Format::Html, true, false, false),
            "cpnotepad-export-tools.save-rtf" => (Format::Rtf, true, false, false),
            "cpnotepad-export-tools.copy-html" => (Format::Html, false, true, false),
            "cpnotepad-export-tools.copy-rtf" => (Format::Rtf, false, false, true),
            "cpnotepad-export-tools.copy-all" => (Format::Html, false, true, true),
            _ => return false,
        };
        if self.picker.is_some()
            || self.modal != Modal::None
            || self.flow != Flow::Idle
            || self.export_tools.pending.is_some()
        {
            return true;
        }
        if self.tab().multi.active(self.doc()) {
            self.notify(self.tr(
                "请一次选择一个连续范围",
                "Select one contiguous range to export",
            ));
            return true;
        }
        let result = self.render_export(format, copy_html, copy_rtf);
        match result {
            Err(e) => self.notify(e),
            Ok((plain, html, rtf)) if copy_html || copy_rtf => {
                match rich_clipboard::copy(&plain, html.as_deref(), rtf.as_deref()) {
                    Ok(()) => self
                        .notify(self.tr("已复制富文本及纯文本", "Rich text and plain text copied")),
                    Err(e) => self.notify(format!(
                        "{}: {e}",
                        self.tr("未完成富文本复制", "Rich clipboard copy not completed")
                    )),
                }
            }
            Ok((_, html, rtf)) => {
                let bytes = match format {
                    Format::Html => html_document(&html.unwrap()),
                    Format::Rtf => rtf.unwrap(),
                    Format::Text => unreachable!("pure text uses its own explicit command"),
                };
                if save {
                    let name = self.tab().name.clone();
                    // Never suggest a path that can silently replace the source.
                    let name = format!("{name}.{}", format.extension());
                    self.export_tools.pending = Some(Pending {
                        name,
                        format,
                        bytes,
                        protected: self.export_guards(),
                        authorization: None,
                    });
                    self.export_tools.generation = self.export_tools.generation.wrapping_add(1);
                    self.pick(Picker::Export);
                } else {
                    self.new_tab();
                    if let Err(e) = self.doc_mut().replace_range(0..0, &bytes) {
                        self.notify(e.to_string());
                    } else {
                        let _ = self.doc_mut().set_selection(0, bytes.len());
                        self.tab_mut().reveal();
                    }
                }
            }
        }
        true
    }
    fn render_export(
        &self,
        format: Format,
        html: bool,
        rtf: bool,
    ) -> Result<(String, Option<String>, Option<String>), String> {
        let text = self.doc().text();
        let mut range = self.doc().selection();
        if range.is_empty() {
            range = 0..text.len();
        }
        if range.len() > MAX_SOURCE || text.len() > MAX_SOURCE {
            return Err(self
                .tr(
                    "源文档超过 2 MiB 的富文本导出限制",
                    "Source exceeds the 2 MiB rich export limit",
                )
                .into());
        }
        let tab = self.tab();
        let markdown = self.markdown_document_palette(tab);
        let (skin, palette) = markdown.unwrap_or_else(|| (self.skin(), self.current_palette()));
        let base = [
            skin.ink,
            Color::hex(palette.keyword),
            Color::hex(palette.string),
            Color::hex(palette.comment),
            Color::hex(palette.number),
            Color::hex(palette.markup),
        ];
        let inks = self
            .resolved_markdown_preset(tab)
            .unwrap_or_else(|| crate::markdown::Preset::from_system(skin.dark))
            .inks();
        let colors = std::array::from_fn(|i| {
            let ink = if i == 15 {
                Color::hex(palette.accent)
            } else {
                base.get(i).copied().unwrap_or_else(|| inks[i - 6])
            };
            rgb(if markdown.is_some() {
                crate::chrome_preferences::highlight_ink(ink, skin.paper)
            } else {
                ink
            })
        });
        let style = Style {
            background: rgb(skin.paper),
            colors,
            classic: skin.classic,
            tab_width: self.doc().tab_width(),
        };
        let tokens = self
            .plugins
            .highlight_language(tab.lang(&self.plugins), text);
        let segments = runs(text, range.clone(), &tokens).map_err(str::to_owned)?;
        let html =
            (html || !rtf && format == Format::Html).then(|| html_fragment(&segments, &style));
        let rtf = (rtf || !html.is_some() && format == Format::Rtf)
            .then(|| rtf_document(&segments, &style));
        if html.as_ref().is_some_and(|v| v.len() > MAX_RENDERED)
            || rtf.as_ref().is_some_and(|v| v.len() > MAX_RENDERED)
        {
            return Err("Rich export output exceeds limit".into());
        }
        Ok((text[range].to_owned(), html, rtf))
    }
    fn export_guards(&self) -> Vec<ProtectedExportFile> {
        self.tabs
            .iter()
            .filter_map(|tab| tab.doc.export_file_guard())
            .collect()
    }

    pub(crate) fn begin_plugin_text_export(
        &mut self,
        bytes: String,
        authorization: TextExportAuthorization,
    ) {
        self.export_tools.pending = Some(Pending {
            format: Format::Text,
            name: "plugin-output.txt".into(),
            bytes,
            protected: self.export_guards(),
            authorization: Some(authorization),
        });
        self.export_tools.generation = self.export_tools.generation.wrapping_add(1);
        self.pick(Picker::Export);
    }
    pub fn export_dialog(&self) -> FileDialog {
        let pending = self
            .export_tools
            .pending
            .as_ref()
            .expect("export picker requires snapshot");
        let ext = pending.format.extension();
        let title = match pending.format {
            Format::Text => self.tr(
                "另存新文本文件（不覆盖）",
                "Save new text file (no overwrite)",
            ),
            _ => self.tr("导出源代码", "Export source code"),
        };
        let label = match pending.format {
            Format::Text => "UTF-8 text",
            Format::Html => "HTML",
            Format::Rtf => "RTF",
        };
        FileDialog::save_file()
            .title(title)
            .file_name(pending.name.clone())
            .filter(label, &[ext])
    }
    fn export_destination(&self, pending: &Pending, mut path: PathBuf) -> Result<PathBuf, String> {
        if let Some(authorization) = pending.authorization.as_ref()
            && !authorization.valid(self)
        {
            return Err(self
                .tr(
                    "插件授权已变化，请重新执行导出命令",
                    "Plugin authorization changed; run the export command again",
                )
                .into());
        }
        if path.extension().is_none() {
            path.set_extension(pending.format.extension());
        }
        let path = if pending.format == Format::Text {
            text_export_target(&path)?
        } else {
            let name = path
                .file_name()
                .ok_or_else(|| self.tr("请选择文件路径", "Choose a file path").to_owned())?;
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            std::fs::canonicalize(parent)
                .map_err(|e| e.to_string())?
                .join(name)
        };
        // Keep both the pre-picker identities and the current open set.
        // In particular, closing or renaming the source cannot release
        // the frozen original or a hard-link alias from this export guard.
        for protected in pending.protected.iter() {
            if protected.conflicts(&path).map_err(|e| e.to_string())? {
                return Err(self.tr("目标与原文件或已打开文档相同，或无法验证其身份", "Destination is the source/open document, or its identity cannot be verified").into());
            }
        }
        for protected in self.export_guards() {
            if protected.conflicts(&path).map_err(|e| e.to_string())? {
                return Err(self
                    .tr(
                        "目标与已打开文档相同，或无法验证其身份",
                        "Destination is open in an editor tab, or its identity cannot be verified",
                    )
                    .into());
            }
        }
        Ok(path)
    }
    pub fn finish_export_save(&mut self, path: PathBuf) {
        let Some(pending) = self.export_tools.pending.take() else {
            return;
        };
        let result = (|| -> Result<Option<PathBuf>, String> {
            let path = self.export_destination(&pending, path)?;
            match std::fs::symlink_metadata(&path) {
                Ok(_) if pending.format == Format::Text => {
                    // A third-party command may only create a new .txt file.
                    // Even an OS-native overwrite prompt does not authorize
                    // replacement of existing bytes for this capability.
                    return Err(self.tr("文本导出只能另存新文件，不能覆盖已有目标", "Text export can only save a new file, not overwrite an existing destination").into());
                }
                Ok(meta) if meta.is_file() && meta.len() <= MAX_RENDERED as u64 => {
                    // Native Save dialogs and manual fallback are equivalent.
                    // Independently review identity + bytes before prompting; a
                    // native overwrite prompt alone never authorizes a write.
                    let approved = CopyOverwrite::inspect(&path).map_err(|e| e.to_string())?;
                    self.export_tools.overwrite = Some(approved);
                    self.destination = path;
                    self.prompt(Modal::ConfirmSaveAs);
                    return Ok(None);
                }
                Ok(meta) if meta.is_file() => {
                    return Err(self
                        .tr(
                            "目标文件过大，无法安全确认覆盖",
                            "Destination is too large for safe overwrite review",
                        )
                        .into());
                }
                Ok(_) => {
                    return Err(self
                        .tr("目标不是常规文件", "The destination is not a regular file")
                        .into());
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            }
            Document::from_text(pending.bytes.clone())
                .save_copy(&path, None)
                .map_err(|e| e.to_string())?;
            Ok(Some(path))
        })();
        if matches!(result, Ok(None)) {
            self.export_tools.pending = Some(pending);
            return;
        }
        self.report_export_save(result.map(|p| p.expect("completed export path")));
    }
    pub fn confirm_export_overwrite(&mut self, path: PathBuf) {
        let (Some(pending), Some(overwrite)) = (
            self.export_tools.pending.take(),
            self.export_tools.overwrite.take(),
        ) else {
            self.cancel_flow();
            return;
        };
        let result = (|| -> Result<PathBuf, String> {
            if pending.format == Format::Text {
                return Err(self
                    .tr("文本导出不能覆盖", "Text export cannot overwrite")
                    .into());
            }
            // Recheck aliases (including links/open tabs) immediately before use.
            let path = self.export_destination(&pending, path)?;
            let metadata = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if !metadata.is_file() || metadata.len() > MAX_RENDERED as u64 {
                return Err(self
                    .tr(
                        "目标已变化，请重新导出",
                        "Destination changed; export again",
                    )
                    .into());
            }
            Document::from_text(pending.bytes)
                .save_copy(&path, Some(&overwrite))
                .map_err(|e| e.to_string())?;
            Ok(path)
        })();
        self.report_export_save(result);
    }
    fn report_export_save(&mut self, result: Result<PathBuf, String>) {
        self.cancel_flow();
        match result {
            Ok(path) => self.notify(format!(
                "{} {}",
                self.tr("已导出至", "Exported to"),
                path.display()
            )),
            Err(e) => self.notify(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn style() -> Style {
        Style {
            background: 0xffffff,
            colors: std::array::from_fn(|i| i as u32 * 0x10101),
            classic: true,
            tab_width: 4,
        }
    }
    #[test]
    fn clipped_unicode_ranges_and_markup_are_preserved() {
        let text = "x中文<&😀\r\n\t{\\}y";
        let start = text.find("中").unwrap();
        let end = text.find("y").unwrap();
        let tokens = [Highlight {
            range: 0..text.find("😀").unwrap(),
            kind: TokenKind::Keyword,
        }];
        let r = runs(text, start..end, &tokens).unwrap();
        assert_eq!(r[0], ("中文<&", 1));
        let html = html_document(&html_fragment(&r, &style()));
        assert!(html.contains("中文&lt;&amp;"));
        assert!(html.contains("😀\r\n\t"));
        assert!(html.contains("color:#010101;font-weight:bold"));
        let rtf = rtf_document(&r, &style());
        assert!(rtf.contains("\\u20013?\\u25991?"));
        assert!(rtf.contains("\\u-10179?\\u-8704?"));
        assert_eq!(rtf.matches("\\line\n").count(), 1);
        assert!(rtf.contains("\\tab \\{\\\\\\}"));
        assert!(!rtf.contains('😀'));
    }
    // Real offscreen CPUI dialog requests + native picker responses. File
    // writes happen through the production picker/confirm flow in temp paths.
    struct TestDesktop {
        app: Editor,
        ctx: cpui::Context,
        surface: cpui::Offscreen,
        root: tempfile::TempDir,
        instant: std::time::Instant,
    }
    impl TestDesktop {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("source.rs");
            std::fs::write(
                &path,
                "/* keep-before */\nlet value = \"中文😀<&\";\n/* keep-after */\n",
            )
            .unwrap();
            let mut app = Editor::open(root.path().join("config"), true, vec![]);
            assert!(app.open_path(&path));
            app.tab_mut().read_only = true;
            let text = app.doc().text();
            let start = text.find("let ").unwrap();
            let end = text.find(';').unwrap() + 1;
            app.doc_mut().set_selection(start, end).unwrap();
            let mut ctx = cpui::Context::new(app.skin().ui);
            ctx.set_window_focused(true);
            let surface =
                cpui::Offscreen::with_fonts(980., 640., 1., &crate::appearance_io::editor_fonts())
                    .unwrap();
            let mut this = Self {
                app,
                ctx,
                surface,
                root,
                instant: std::time::Instant::now(),
            };
            this.settle();
            this
        }
        fn frame(&mut self) -> cpui::FrameOutput {
            self.instant += std::time::Duration::from_millis(64);
            self.ctx.input.time = Some(self.instant);
            self.ctx.frame(&mut self.surface, &mut self.app)
        }
        fn settle(&mut self) {
            for _ in 0..3 {
                self.frame();
            }
        }
        fn start(&mut self, id: &str) -> cpui::Id {
            // Exercise the exact production host operation selected by the
            // trusted built-in dispatch (manifest permission tested separately).
            self.app.plugin_command(id);
            assert_eq!(self.app.picker, Some(Picker::Export));
            let (id, dialog) = self.frame().file_dialog.expect("native export save picker");
            assert_eq!(dialog.kind, cpui::FileDialogKind::SaveFile);
            id
        }
        fn choose(&mut self, id: cpui::Id, paths: Vec<PathBuf>) {
            self.ctx.input.file_dialog = Some((id, paths));
            self.settle();
        }
        fn escape(&mut self) {
            self.ctx.input.push_key(cpui::Key::Escape);
            self.settle();
        }
        fn confirm(&mut self) {
            self.settle();
            let shot = self.surface.snapshot();
            let mut min_x = shot.width;
            let mut max_x = 0;
            let mut min_y = shot.height;
            let mut max_y = 0;
            let mut count = 0;
            for y in shot.height / 3..shot.height * 2 / 3 {
                for x in shot.width / 2..shot.width * 9 / 10 {
                    let rgb = shot.pixels[(y * shot.width + x) as usize];
                    let [r, g, b] = [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255];
                    if r > 140 && r > g + 60 && r > b + 60 {
                        count += 1;
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                    }
                }
            }
            assert!(count > 100, "visible explicit destructive confirmation");
            self.ctx.input.pointer =
                Some(((min_x + max_x) as f32 / 2., (min_y + max_y) as f32 / 2.));
            self.frame();
            self.ctx.input.down = true;
            self.ctx.input.pressed = true;
            self.frame();
            self.ctx.input.down = false;
            self.ctx.input.released = true;
            self.settle();
        }
    }

    #[test]
    fn export_actual_picker_freezes_readonly_selection_and_rejects_stale_response() {
        let mut s = TestDesktop::new();
        let source = s.app.doc().path().unwrap().to_owned();
        let original = s.app.doc().text().to_owned();
        let selection = s.app.doc().selection();
        let revision = s.app.doc().revision();
        let tabs = s.app.tabs.len();
        let keyword = s.app.current_palette().keyword;
        let old = s.start("cpnotepad-export-tools.save-html");
        s.choose(old, vec![]);
        assert!(s.app.picker.is_none());
        let html_path = s.root.path().join("selected.html");
        let stale_path = s.root.path().join("stale.html");
        let current = s.start("cpnotepad-export-tools.save-html");
        assert_ne!(old, current);
        s.choose(old, vec![stale_path.clone()]);
        assert!(!stale_path.exists());
        assert_eq!(s.app.picker, Some(Picker::Export));
        // Change selection after invocation; export uses the reviewed snapshot.
        s.app.doc_mut().set_selection(0, 0).unwrap();
        s.choose(current, vec![html_path.clone()]);
        let html = std::fs::read_to_string(html_path).unwrap();
        assert!(html.contains("中文😀&lt;&amp;"));
        assert!(html.contains(&format!("color:#{keyword:06x}")));
        assert!(!html.contains("keep-before") && !html.contains("keep-after"));

        s.app
            .doc_mut()
            .set_selection(selection.start, selection.end)
            .unwrap();
        let rtf_path = s.root.path().join("selected.rtf");
        let current = s.start("cpnotepad-export-tools.save-rtf");
        s.choose(current, vec![rtf_path.clone()]);
        let rtf = std::fs::read_to_string(rtf_path).unwrap();
        assert!(rtf.starts_with("{\\rtf1"));
        assert!(rtf.contains("\\cf2") && rtf.contains("\\cf3"));
        assert!(rtf.contains("\\u20013?\\u25991?\\u-10179?\\u-8704?"));
        assert!(!rtf.contains("keep-before") && !rtf.contains("keep-after"));
        assert_eq!(s.app.doc().text(), original);
        assert_eq!(s.app.doc().revision(), revision);
        assert_eq!(s.app.doc().selection(), selection);
        assert_eq!(s.app.tabs.len(), tabs);
        assert!(s.app.tab().read_only);
        assert!(!s.app.doc().is_dirty());
        assert_eq!(std::fs::read_to_string(source).unwrap(), original);
    }

    /// A separate installed offline reader, not the editor's string assertions.
    /// Pandoc 3.1 may render non-BMP RTF surrogates independently, so that
    /// variant checks BMP mixed-script fidelity; HTML also exercises emoji.
    #[test]
    #[ignore = "optional native Pandoc must be installed"]
    fn exported_files_round_trip_in_independent_pandoc_reader() {
        let mut s = TestDesktop::new();
        let original = s.app.doc().text().to_owned();
        let start = original.find("let ").unwrap();
        for (cmd, ext, end) in [
            (
                "cpnotepad-export-tools.save-html",
                "html",
                original.find(';').unwrap() + 1,
            ),
            (
                "cpnotepad-export-tools.save-rtf",
                "rtf",
                original.find('😀').unwrap(),
            ),
        ] {
            s.app.doc_mut().set_selection(start, end).unwrap();
            let id = s.start(cmd);
            let path = s.root.path().join(format!("interop.{ext}"));
            s.choose(id, vec![path.clone()]);
            let read = std::process::Command::new("pandoc")
                .args(["--sandbox", "--from", ext, "--to", "plain", "--wrap=none"])
                .arg(&path)
                .output()
                .expect("Pandoc executable required");
            assert!(
                read.status.success(),
                "{ext} reader failed: {}",
                String::from_utf8_lossy(&read.stderr)
            );
            // Plain-text writer indents HTML preformatted blocks; only the
            // outer indentation/newline is ignored, not intra-document text.
            assert_eq!(
                String::from_utf8(read.stdout).unwrap().trim(),
                &original[start..end],
                "{ext}"
            );
            assert_eq!(s.app.doc().text(), original);
            assert!(!s.app.doc().is_dirty());
        }
    }

    /// Optional end-to-end file compatibility check; never contacts an office
    /// service or opens a user's profile, file, clipboard, or desktop.
    #[test]
    #[ignore = "optional local LibreOffice Writer must be installed"]
    fn actual_rtf_export_picker_round_trips_supplementary_text_in_writer() {
        let mut s = TestDesktop::new();
        let source = s.app.doc().text().to_owned();
        let selected = s.app.doc().selected_text().to_owned();
        assert!(selected.contains("中文😀"));
        let id = s.start("cpnotepad-export-tools.save-rtf");
        let rtf = s.root.path().join("writer-sample.rtf");
        s.choose(id, vec![rtf.clone()]);
        let profile = s.root.path().join("office-test-profile");
        let output = s.root.path().join("out");
        std::fs::create_dir(&output).unwrap();
        // TestDesktop uses a generated local, ASCII-safe temporary directory.
        let profile_uri = format!("-env:UserInstallation=file://{}", profile.display());
        let status = std::process::Command::new("soffice")
            .arg(profile_uri)
            .args([
                "--headless",
                "--nologo",
                "--norestore",
                "--nodefault",
                "--nolockcheck",
                "--convert-to",
                "txt:Text (encoded):UTF8",
                "--outdir",
            ])
            .arg(&output)
            .arg(&rtf)
            .output()
            .expect("local Writer required");
        assert!(
            status.status.success(),
            "conversion failed: {}",
            String::from_utf8_lossy(&status.stderr)
        );
        let text = std::fs::read_to_string(output.join("writer-sample.txt")).unwrap();
        assert_eq!(
            text.strip_prefix('\u{feff}')
                .unwrap_or(&text)
                .trim_end_matches(['\r', '\n']),
            selected
        );
        assert_eq!(s.app.doc().text(), source);
        assert!(!s.app.doc().is_dirty());
    }

    #[test]
    fn rich_export_frozen_identity_blocks_source_renamed_during_picker() {
        let mut s = TestDesktop::new();
        let source = s.app.doc().path().unwrap().to_owned();
        let original = std::fs::read(&source).unwrap();
        let current = s.start("cpnotepad-export-tools.save-html");
        let moved = s.root.path().join("renamed.rs");
        let alias = s.root.path().join("alias.html");
        std::fs::rename(&source, &moved).unwrap();
        std::fs::hard_link(&moved, &alias).unwrap();
        s.choose(current, vec![alias.clone()]);
        assert_eq!(s.app.modal, Modal::None);
        assert!(!s.app.export_tools.has_overwrite());
        assert_eq!(std::fs::read(&alias).unwrap(), original);
        assert_eq!(std::fs::read(&moved).unwrap(), original);

        // A normal picker path may differ from the document's canonical
        // extended-length path on Windows even after the source is gone.
        let current = s.start("cpnotepad-export-tools.save-html");
        s.choose(
            current,
            vec![s.root.path().join(source.file_name().unwrap())],
        );
        assert_eq!(s.app.modal, Modal::None);
        assert!(!source.exists(), "cannot recreate the source name");
        assert!(!s.app.export_tools.has_overwrite());

        // Neither name/identity guard may arbitrarily block a real new export.
        let target = s.root.path().join("new-export.html");
        let current = s.start("cpnotepad-export-tools.save-html");
        s.choose(current, vec![target.clone()]);
        assert!(
            std::fs::read_to_string(target)
                .unwrap()
                .contains("中文😀&lt;&amp;")
        );
        assert_eq!(std::fs::read(&moved).unwrap(), original);
    }

    #[test]
    fn export_actual_picker_overwrite_requires_explicit_review_and_fresh_identity() {
        let mut s = TestDesktop::new();
        let source = s.app.doc().path().unwrap().to_owned();
        let original = std::fs::read(&source).unwrap();
        let dest = s.root.path().join("target.html");
        std::fs::write(&dest, "keep target").unwrap();
        let choose = |s: &mut TestDesktop, p: &Path| {
            let id = s.start("cpnotepad-export-tools.save-html");
            s.choose(id, vec![p.to_owned()]);
        };
        choose(&mut s, &source);
        assert_eq!(s.app.modal, Modal::None);
        assert_eq!(std::fs::read(&source).unwrap(), original);

        let alias = s.root.path().join("source-alias.html");
        std::fs::hard_link(&source, &alias).unwrap();
        choose(&mut s, &alias);
        assert_eq!(s.app.modal, Modal::None);
        assert_eq!(std::fs::read(&alias).unwrap(), original);

        choose(&mut s, &dest);
        assert_eq!(s.app.modal, Modal::ConfirmSaveAs);
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "keep target");
        s.escape();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "keep target");
        assert!(!s.app.export_tools.has_overwrite());

        choose(&mut s, &dest);
        std::fs::write(&dest, "external edits").unwrap();
        s.confirm();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "external edits");

        choose(&mut s, &dest);
        s.confirm();
        let html = std::fs::read_to_string(&dest).unwrap();
        assert!(html.contains("中文😀&lt;&amp;"));
        assert_eq!(std::fs::read(&source).unwrap(), original);
        assert!(s.app.tab().read_only);
        assert!(!s.app.doc().is_dirty());
    }
}
