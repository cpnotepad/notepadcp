// SPDX-License-Identifier: MIT
//! Explicit host actions for the built-in source export tool.
use crate::{app::Editor, files::Picker};
use cpui::{Color, FileDialog};
use notepadcp_platform::rich_clipboard;
use notepadcp_plugins::{Highlight, TokenKind};
use std::{fmt::Write as _, io::Write as _, ops::Range, path::PathBuf};

const MAX_SOURCE: usize = 2 * 1024 * 1024;
const MAX_RENDERED: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Html,
    Rtf,
}
impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Rtf => "rtf",
        }
    }
}
struct Pending {
    format: Format,
    name: String,
    bytes: String,
}
#[derive(Default)]
pub struct ExportToolsState {
    pending: Option<Pending>,
}
impl ExportToolsState {
    pub fn cancel(&mut self) {
        self.pending = None;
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
        if self.picker.is_some() {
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
                };
                if save {
                    let name = self.tab().name.clone();
                    // Never suggest a path that can silently replace the source.
                    let name = format!("{name}.{}", format.extension());
                    self.export_tools.pending = Some(Pending {
                        name,
                        format,
                        bytes,
                    });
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
    pub fn export_dialog(&self) -> FileDialog {
        let pending = self
            .export_tools
            .pending
            .as_ref()
            .expect("export picker requires snapshot");
        let ext = pending.format.extension();
        FileDialog::save_file()
            .title(self.tr("导出源代码", "Export source code"))
            .file_name(pending.name.clone())
            .filter(if ext == "html" { "HTML" } else { "RTF" }, &[ext])
    }
    pub fn finish_export_save(&mut self, mut path: PathBuf) {
        let Some(pending) = self.export_tools.pending.take() else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension(pending.format.extension());
        }
        // Native and fallback dialogs share this path. Never overwrite an existing
        // file (even a symlink or the original document) without a separate flow.
        let result = (|| -> std::io::Result<()> {
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| std::path::Path::new("."));
            let mut staged = tempfile::NamedTempFile::new_in(parent)?;
            staged.write_all(pending.bytes.as_bytes())?;
            staged.as_file().sync_all()?;
            staged.persist_noclobber(&path).map_err(|e| e.error)?;
            Ok(())
        })();
        match result {
            Ok(()) => self.notify(format!(
                "{} {}",
                self.tr("已导出至", "Exported to"),
                path.display()
            )),
            Err(e) => self.notify(format!("{}: {e}", path.display())),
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
}
