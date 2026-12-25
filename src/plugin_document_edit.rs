// SPDX-License-Identifier: MIT
//! One foreground, explicitly confirmed edit transaction; no disk or guest API.
use crate::{
    app::{Editor, Modal},
    files::Flow,
};
use cpui::{Key, Ui};
use notepadcp_plugins::{EditAuthorization, MAX_COMMAND_INPUT, MAX_COMMAND_OUTPUT, SearchScope};
use std::ops::Range;

const CHUNK_SCALARS: usize = 64;

struct ReviewText {
    text: String,
    // Start byte of every 64-scalar page plus final byte; O(1) navigation
    // even for 1 MiB of ASCII, without storing escaped copies.
    offsets: Vec<usize>,
    scalars: usize,
}
impl ReviewText {
    fn new(text: &str) -> Self {
        let mut offsets = Vec::new();
        let mut scalars = 0;
        for (byte, _) in text.char_indices() {
            if scalars % CHUNK_SCALARS == 0 {
                offsets.push(byte);
            }
            scalars += 1;
        }
        offsets.push(text.len());
        Self {
            text: text.to_owned(),
            offsets,
            scalars,
        }
    }
    fn pages(&self) -> usize {
        self.offsets.len().saturating_sub(1).max(1)
    }
    fn chunk(&self, page: usize) -> Option<(Range<usize>, Range<usize>, String)> {
        if self.scalars == 0 || page >= self.pages() {
            return None;
        }
        let bytes = self.offsets[page]..self.offsets[page + 1];
        let start = page * CHUNK_SCALARS;
        let end = (start + CHUNK_SCALARS).min(self.scalars);
        // Explicit tokens prevent literal whitespace, controls, combining
        // marks or direction characters from being invisible or reordering UI.
        // All non-ASCII scalars use Rust's lossless Unicode escape spelling.
        let mut escaped = String::new();
        for (i, c) in self.text[bytes.clone()].chars().enumerate() {
            if i != 0 {
                if i % 4 == 0 {
                    escaped.push('\n');
                } else {
                    escaped.push(' ');
                }
            }
            if c == ' ' {
                escaped.push_str("\\u{20}");
            } else {
                escaped.extend(c.escape_default());
            }
        }
        Some((start..end, bytes, escaped))
    }
}

struct DiffRow {
    range: Range<usize>,
    line: usize,
    before: ReviewText,
    after: ReviewText,
}
impl DiffRow {
    fn pages(&self) -> usize {
        self.before.pages().max(self.after.pages())
    }
}
pub(crate) struct PendingEdit {
    authorization: EditAuthorization,
    tab_id: u64,
    revision: u64,
    epoch: u64,
    anchor: usize,
    cursor: usize,
    edits: Vec<(Range<usize>, String)>,
    preview: Vec<DiffRow>,
    page: usize,
    chunk: usize,
}

fn render_review_text(
    ui: &mut Ui<'_>,
    english: bool,
    title: &str,
    review: &ReviewText,
    page: usize,
) {
    let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
    ui.text(format!(
        "{} · {} {} · {} {}",
        title,
        review.scalars,
        tr("码点", "codepoints"),
        review.text.len(),
        tr("字节", "bytes")
    ))
    .font_semibold()
    .text_sm()
    .w_fill();
    if let Some((scalars, bytes, escaped)) = review.chunk(page) {
        ui.text(format!(
            "{} {}..{} · {} {}..{}",
            tr("码点", "Codepoints"),
            scalars.start,
            scalars.end,
            tr("字节", "bytes"),
            bytes.start,
            bytes.end
        ))
        .text_sm()
        .muted()
        .w_fill();
        // No ellipsis or clamping; both axes scroll if the dialog is narrow.
        ui.text(escaped).mono().text_sm();
    } else {
        ui.text(if review.scalars == 0 {
            tr("（空文本）", "(empty text)")
        } else {
            tr("（此侧已结束）", "(end of this side)")
        })
        .muted()
        .text_sm();
    }
}
impl Editor {
    pub(crate) fn try_document_edit(&mut self, id: &str) -> bool {
        let Some(auth) = self.plugins.edit_authorization(id) else {
            return false;
        };
        if self.closing
            || self.picker.is_some()
            || self.modal != Modal::None
            || self.flow != Flow::Idle
        {
            return true;
        }
        self.plugin_edit = None;
        if self.recording || self.tab().read_only || self.tab().multi.active(self.doc()) {
            self.notify(self.tr("文档只读、录制宏或存在多选区，无法编辑","Plugin edit requires a writable document, no macro recording or multiple selections"));
            return true;
        }
        let doc = self.doc();
        let scope = match auth.scope {
            SearchScope::Document => 0..doc.text().len(),
            SearchScope::Selection => doc.selection(),
            SearchScope::FromCaret => doc.cursor()..doc.text().len(),
        };
        if scope.len() > MAX_COMMAND_INPUT
            || (auth.scope == SearchScope::Selection && scope.is_empty())
        {
            self.notify(self.tr(
                "请选择非空连续范围；最大 256 KiB",
                "Select a nonempty contiguous range; scope is limited to 256 KiB",
            ));
            return true;
        }
        let plan = match self
            .plugins
            .plan_document_edit(id, auth.scope, &doc.text()[scope.clone()])
        {
            Ok(plan) => plan,
            Err(e) => {
                self.notify(e.to_string());
                return true;
            }
        };
        let edits: Vec<_> = plan
            .edits
            .into_iter()
            .map(|(r, v)| (scope.start + r.start..scope.start + r.end, v))
            .collect();
        let preview = edits
            .iter()
            .map(|(r, v)| DiffRow {
                range: r.clone(),
                line: doc.line_index(r.start) + 1,
                before: ReviewText::new(&doc.text()[r.clone()]),
                after: ReviewText::new(v),
            })
            .collect();
        self.plugin_edit = Some(PendingEdit {
            authorization: plan.authorization,
            tab_id: self.tab().id,
            revision: doc.revision(),
            epoch: doc.content_epoch(),
            anchor: doc.anchor(),
            cursor: doc.cursor(),
            edits,
            preview,
            page: 0,
            chunk: 0,
        });
        self.prompt(Modal::PluginEditPreview);
        true
    }
    pub(crate) fn plugin_edit_valid(&self) -> bool {
        let Some(p) = &self.plugin_edit else {
            return false;
        };
        self.modal == Modal::PluginEditPreview
            && !self.closing
            && !self.recording
            && self.picker.is_none()
            && self.flow == Flow::Idle
            && self.tab().id == p.tab_id
            && !self.tab().read_only
            && !self.tab().multi.active(self.doc())
            && self.doc().revision() == p.revision
            && self.doc().content_epoch() == p.epoch
            && self.doc().anchor() == p.anchor
            && self.doc().cursor() == p.cursor
            && self
                .plugins
                .edit_authorization(&p.authorization.command)
                .as_ref()
                == Some(&p.authorization)
    }
    pub(crate) fn plugin_edit_preview(&mut self, ui: &mut Ui<'_>) {
        let english = self.prefs.english;
        let valid = self.plugin_edit_valid();
        let Some(p) = self.plugin_edit.as_mut() else {
            return;
        };
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        ui.text(format!(
            "{} ({}) · {} {}",
            p.authorization.plugin_name,
            p.authorization.plugin,
            p.edits.len(),
            tr("处更改", "changes")
        ))
        .font_semibold()
        .line_clamp(2);
        ui.text(tr("逐片核对全部文本：空格/控制及非 ASCII 字符转义，码点间以空格分隔。未保存；可一次撤销。",
            "Review every piece: spaces, controls and non-ASCII are escaped; tokens are separated by spaces. Not saved; one Undo.")).muted().text_sm().w_fill();

        // Keyboard navigation is scoped to this modal and consumed before
        // editor/other widgets; arrow and paging buttons mirror the same state.
        if ui.take_key(Key::Up) && p.page > 0 {
            p.page -= 1;
            p.chunk = 0;
        }
        if ui.take_key(Key::Down) && p.page + 1 < p.preview.len() {
            p.page += 1;
            p.chunk = 0;
        }
        let pages = p.preview[p.page].pages();
        if (ui.take_key(Key::Left) | ui.take_key(Key::PageUp)) && p.chunk > 0 {
            p.chunk -= 1;
        }
        if (ui.take_key(Key::Right) | ui.take_key(Key::PageDown)) && p.chunk + 1 < pages {
            p.chunk += 1;
        }
        if ui.take_key(Key::Home) {
            p.chunk = 0;
        }
        if ui.take_key(Key::End) {
            p.chunk = pages - 1;
        }

        ui.row().gap(6).children(|ui| {
            if ui
                .button(tr("上一项", "Prev edit"))
                .small()
                .disabled(p.page == 0)
                .clicked()
            {
                p.page -= 1;
                p.chunk = 0;
            }
            ui.text(format!("{}/{}", p.page + 1, p.preview.len()))
                .text_sm();
            if ui
                .button(tr("下一项", "Next edit"))
                .small()
                .disabled(p.page + 1 >= p.preview.len())
                .clicked()
            {
                p.page += 1;
                p.chunk = 0;
            }
        });
        let row = &p.preview[p.page];
        let pages = row.pages();
        ui.text(format!(
            "{} {} · {} {}..{}",
            tr("行", "Line"),
            row.line,
            tr("文档字节", "Document bytes"),
            row.range.start,
            row.range.end
        ))
        .text_sm()
        .font_semibold()
        .w_fill();
        ui.row().gap(6).children(|ui| {
            if ui
                .button(tr("上一片", "Prev part"))
                .small()
                .disabled(p.chunk == 0)
                .clicked()
            {
                p.chunk -= 1;
            }
            ui.text(format!("{}/{}", p.chunk + 1, pages)).text_sm();
            if ui
                .button(tr("下一片", "Next part"))
                .small()
                .disabled(p.chunk + 1 >= pages)
                .clicked()
            {
                p.chunk += 1;
            }
        });
        // A bounded, scrollable viewport guarantees no tail is clipped even
        // for 64 escaped 10-character scalars on the narrowest dialog.
        let height = (ui.window_size().1 - 310.).clamp(90., 240.);
        ui.scroll()
            .both_axes()
            .w_fill()
            .h(height)
            .scrollbar_gutter()
            .children(|ui| {
                render_review_text(ui, english, tr("更改前", "Before"), &row.before, p.chunk);
                ui.separator();
                render_review_text(ui, english, tr("更改后", "After"), &row.after, p.chunk);
            });
        ui.text(tr(
            "↑/↓ 切换编辑 · ←/→ 切换片段 · Home/End 首尾",
            "↑/↓ edits · ←/→ parts · Home/End first/last",
        ))
        .muted()
        .text_sm()
        .w_fill();
        if !valid {
            ui.text(tr(
                "文档或授权已变化，请取消并重新预览。",
                "Document or approval changed. Cancel and preview again.",
            ))
            .muted();
        }
    }
    pub(crate) fn apply_plugin_edit(&mut self) {
        if !self.plugin_edit_valid() {
            self.plugin_edit = None;
            self.notify(self.tr(
                "文档或授权已变化，未修改",
                "Document or approval changed. Nothing modified.",
            ));
            return;
        }
        let p = self.plugin_edit.take().unwrap();
        let count = p.edits.len();
        let tab = self.tab_mut();
        match tab
            .doc
            .replace_many(&p.edits, count - 1, MAX_COMMAND_OUTPUT)
        {
            Ok(_) => {
                tab.multi.clear();
                tab.reveal();
                self.completion = None;
                self.notify(if self.prefs.english {
                    format!("Applied {count} edits; not saved")
                } else {
                    format!("已应用 {count} 处编辑，尚未保存")
                });
            }
            Err(e) => self.notify(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Context, Key, Offscreen};
    struct Harness {
        editor: Editor,
        ctx: Context,
        surface: Offscreen,
        _root: tempfile::TempDir,
        now: std::time::Instant,
    }
    impl Harness {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("plugin.json");
            std::fs::write(
                &path,
                include_str!("../crates/plugin-sdk/examples/sample-document-edit.json"),
            )
            .unwrap();
            let mut editor = Editor::open(root.path().join("config"), true, vec![]);
            editor
                .plugins
                .install(&path, &root.path().join("plugins"))
                .unwrap();
            editor.doc_mut().replace_range(0..0, "a中文z").unwrap();
            editor.doc_mut().set_selection(1, 7).unwrap();
            let mut ctx = Context::new(editor.skin().ui);
            ctx.set_window_focused(true);
            let surface =
                Offscreen::with_fonts(980., 640., 1., &crate::appearance_io::editor_fonts())
                    .unwrap();
            let mut h = Self {
                editor,
                ctx,
                surface,
                _root: root,
                now: std::time::Instant::now(),
            };
            h.settle();
            h
        }
        fn frame(&mut self) {
            self.now += std::time::Duration::from_millis(64);
            self.ctx.input.time = Some(self.now);
            self.ctx.frame(&mut self.surface, &mut self.editor);
        }
        fn settle(&mut self) {
            for _ in 0..4 {
                self.frame();
            }
        }
        fn preview(&mut self) {
            self.editor.plugin_command("document-edit-demo.fixed");
            self.settle();
            assert_eq!(self.editor.modal, Modal::PluginEditPreview);
        }
        fn cancel(&mut self) {
            self.ctx.input.push_key(Key::Escape);
            self.settle();
            assert!(self.editor.plugin_edit.is_none());
        }
        fn click_apply(&mut self) {
            let shot = self.surface.snapshot();
            let mut points = Vec::new();
            for y in shot.height / 3..shot.height * 9 / 10 {
                for x in shot.width / 2..shot.width * 9 / 10 {
                    let rgb = shot.pixels[(y * shot.width + x) as usize];
                    let [r, g, b] = [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255];
                    if r > 140 && r > g + 60 && r > b + 60 {
                        points.push((x, y));
                    }
                }
            }
            assert!(points.len() > 100, "explicit Apply button visible");
            let x = (points.iter().map(|p| p.0).min().unwrap()
                + points.iter().map(|p| p.0).max().unwrap()) as f32
                / 2.;
            let y = (points.iter().map(|p| p.1).min().unwrap()
                + points.iter().map(|p| p.1).max().unwrap()) as f32
                / 2.;
            self.ctx.input.pointer = Some((x, y));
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
    fn preview_cancel_apply_one_undo() {
        let mut h = Harness::new();
        let rev = h.editor.doc().revision();
        h.preview();
        assert_eq!(h.editor.doc().text(), "a中文z");
        h.cancel();
        assert_eq!(h.editor.doc().revision(), rev);
        h.preview();
        assert_eq!(h.editor.plugin_edit.as_ref().unwrap().edits.len(), 2);
        h.click_apply();
        assert_eq!(h.editor.modal, Modal::None);
        assert_eq!(h.editor.doc().text(), "a好文!z");
        assert!(h.editor.doc_mut().undo());
        assert_eq!(h.editor.doc().text(), "a中文z");
        assert!(h.editor.doc_mut().redo());
        assert_eq!(h.editor.doc().text(), "a好文!z");
    }
    #[test]
    fn stale_selection_and_approval_and_writable_only() {
        let mut h = Harness::new();
        h.preview();
        h.editor.doc_mut().set_selection(0, 7).unwrap();
        assert!(!h.editor.plugin_edit_valid());
        h.editor.apply_plugin_edit();
        assert_eq!(h.editor.doc().text(), "a中文z");
        h.cancel();
        h.editor.doc_mut().set_selection(1, 7).unwrap();
        h.preview();
        let info = h
            .editor
            .plugins
            .plugins()
            .find(|p| p.id == "document-edit-demo")
            .unwrap();
        assert!(
            h.editor
                .plugins
                .revoke_approval(&info.id, &info.fingerprint)
        );
        assert!(
            h.editor
                .plugins
                .approve_existing(&info.id, &info.fingerprint)
        );
        assert!(h.editor.plugins.set_enabled(&info.id, true));
        assert!(!h.editor.plugin_edit_valid());
        h.editor.apply_plugin_edit();
        assert_eq!(h.editor.doc().text(), "a中文z");
        h.cancel();
        h.editor.tab_mut().read_only = true;
        h.editor.plugin_command("document-edit-demo.fixed");
        assert!(h.editor.plugin_edit.is_none());
        h.editor.tab_mut().read_only = false;
        h.editor.recording = true;
        h.editor.plugin_command("document-edit-demo.fixed");
        assert!(h.editor.plugin_edit.is_none());
        assert_eq!(h.editor.doc().text(), "a中文z");
    }
    #[test]
    fn long_review_pages_show_every_escaped_scalar_and_tail_via_keyboard() {
        use serde_json::json;
        let mut h = Harness::new();
        let before = format!("{}\u{202e}{}\n\u{2067}", "a".repeat(64), "中".repeat(65));
        let after = format!("{}\t{}\u{202e}Z", "b".repeat(63), "文".repeat(66));
        let source = h._root.path().join("long.json");
        let manifest = json!({"format":"notepadcp-plugin","id":"long-demo","name":"Long reviewed edit",
        "version":"1.0.0","permissions":["commands","document_edit"],"commands":[
        {"id":"long-demo.edit","name":"Preview long change","output":"preview_edit",
         "action":{"op":"edit_ranges","scope":"selection","edits":[
            {"start":0,"end":before.len(),"replacement":after}
        ]}}]});
        std::fs::write(&source, manifest.to_string()).unwrap();
        h.editor
            .plugins
            .install(&source, &h._root.path().join("long-installed"))
            .unwrap();
        h.editor.doc_mut().replace_range(0..8, &before).unwrap();
        h.editor.doc_mut().set_selection(0, before.len()).unwrap();
        // Exercise a genuinely narrow native offscreen layout and real modal key events.
        h.surface =
            Offscreen::with_fonts(360., 440., 1., &crate::appearance_io::editor_fonts()).unwrap();
        h.editor.plugin_command("long-demo.edit");
        h.settle();
        assert_eq!(h.editor.modal, Modal::PluginEditPreview);
        let p = h.editor.plugin_edit.as_ref().unwrap();
        assert_eq!(p.chunk, 0);
        let row = &p.preview[0];
        assert_eq!(row.pages(), 3);
        assert_eq!(row.before.scalars, before.chars().count());
        assert_eq!(row.after.scalars, after.chars().count());
        assert!(row.after.chunk(0).unwrap().2.contains("\\t"));
        assert!(!row.before.chunk(0).unwrap().2.contains("202e"));
        h.ctx.input.push_key(Key::Right);
        h.settle();
        let p = h.editor.plugin_edit.as_ref().unwrap();
        assert_eq!(p.chunk, 1);
        assert!(
            p.preview[0]
                .before
                .chunk(1)
                .unwrap()
                .2
                .contains("\\u{202e}")
        );
        h.ctx.input.push_key(Key::End);
        h.settle();
        let p = h.editor.plugin_edit.as_ref().unwrap();
        assert_eq!(p.chunk, 2);
        let row = &p.preview[0];
        let (scalars, bytes, escaped) = row.before.chunk(p.chunk).unwrap();
        assert_eq!(scalars.end, before.chars().count());
        assert_eq!(bytes.end, before.len());
        assert!(escaped.contains("\\n") && escaped.contains("\\u{2067}"));
        let (_, bytes, escaped) = row.after.chunk(p.chunk).unwrap();
        assert_eq!(bytes.end, after.len());
        assert!(escaped.contains("\\u{202e}") && escaped.ends_with('Z'));
        h.ctx.input.push_key(Key::Left);
        h.settle();
        assert_eq!(h.editor.plugin_edit.as_ref().unwrap().chunk, 1);
        h.ctx.input.push_key(Key::Home);
        h.settle();
        assert_eq!(h.editor.plugin_edit.as_ref().unwrap().chunk, 0);
        h.cancel();
        assert_eq!(h.editor.doc().text(), before);
    }
}
