// SPDX-License-Identifier: MIT
//! Foreground preview and one-transaction application of approved replacements.
use crate::{
    app::{Editor, Modal},
    files::Flow,
};
use cpui::Ui;
use notepadcp_plugins::{MAX_COMMAND_INPUT, MAX_COMMAND_OUTPUT, ReplaceAuthorization, SearchScope};
use std::ops::Range;

const PREVIEW_COUNT: usize = 4;
const PREVIEW_MATCH_SCALARS: usize = 64;
const CONTEXT_SCALARS: usize = 16;

struct PreviewRow {
    line: usize,
    before: String,
    after: String,
}
pub(crate) struct PendingReplace {
    authorization: ReplaceAuthorization,
    tab_id: u64,
    revision: u64,
    epoch: u64,
    anchor: usize,
    cursor: usize,
    ranges: Vec<Range<usize>>,
    replacement: String,
    matches: usize,
    preview: Vec<PreviewRow>,
}
fn visible(input: &str, limit: usize) -> String {
    let mut out = String::new();
    for c in input.chars().take(limit) {
        match c {
            '\r' => out.push_str("␍"),
            '\n' => out.push_str("␊"),
            '\t' => out.push_str("⇥"),
            c if c.is_control()
                || matches!(c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{2028}'|'\u{2029}') =>
            {
                use std::fmt::Write;
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            _ => out.push(c),
        }
    }
    if input.chars().nth(limit).is_some() {
        out.push('…');
    }
    out
}
impl Editor {
    pub fn try_document_replace(&mut self, id: &str) -> bool {
        let Some(auth) = self.plugins.replacement_authorization(id) else {
            return false;
        };
        if self.picker.is_some() || self.modal != Modal::None || self.flow != Flow::Idle {
            return true;
        }
        self.plugin_replace = None;
        if self.tab().read_only {
            self.notify(self.tr("此文档为只读", "Document is read-only"));
            return true;
        }
        let doc = self.doc();
        if self.tab().multi.active(doc) {
            self.notify(self.tr("请先退出多选区", "Exit multiple selections first"));
            return true;
        }
        let scope_range = match auth.scope {
            SearchScope::Document => 0..doc.text().len(),
            SearchScope::Selection => {
                let selected = doc.selection();
                if selected.is_empty() {
                    self.notify(self.tr(
                        "请先选择一个非空连续范围",
                        "Select one nonempty contiguous range first",
                    ));
                    return true;
                }
                selected
            }
            SearchScope::FromCaret => doc.cursor()..doc.text().len(),
        };
        if scope_range.len() > MAX_COMMAND_INPUT {
            self.notify(self.tr("替换范围超过 256 KiB", "Replacement scope exceeds 256 KiB"));
            return true;
        }
        let scope = &doc.text()[scope_range.clone()];
        let plan = match self.plugins.plan_document_replace(id, auth.scope, scope) {
            Ok(p) => p,
            Err(e) => {
                self.notify(e.to_string());
                return true;
            }
        };
        let mut preview = Vec::new();
        for r in plan.ranges.iter().take(PREVIEW_COUNT) {
            let prefix = scope[..r.start]
                .chars()
                .rev()
                .take(CONTEXT_SCALARS)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<String>();
            let suffix = scope[r.end..]
                .chars()
                .take(CONTEXT_SCALARS)
                .collect::<String>();
            let context = |middle: &str| {
                format!(
                    "{}〔{}〕{}",
                    visible(&prefix, CONTEXT_SCALARS),
                    visible(middle, PREVIEW_MATCH_SCALARS),
                    visible(&suffix, CONTEXT_SCALARS)
                )
            };
            preview.push(PreviewRow {
                line: doc.line_index(scope_range.start + r.start) + 1,
                before: context(&scope[r.clone()]),
                after: context(&plan.replacement),
            });
        }
        let pending = PendingReplace {
            authorization: plan.authorization,
            tab_id: self.tab().id,
            revision: doc.revision(),
            epoch: doc.content_epoch(),
            anchor: doc.anchor(),
            cursor: doc.cursor(),
            ranges: plan
                .ranges
                .into_iter()
                .map(|r| scope_range.start + r.start..scope_range.start + r.end)
                .collect(),
            replacement: plan.replacement,
            matches: plan.matches,
            preview,
        };
        self.plugin_replace = Some(pending);
        self.prompt(Modal::PluginReplacePreview);
        true
    }
    pub(crate) fn plugin_replace_valid(&self) -> bool {
        let Some(p) = &self.plugin_replace else {
            return false;
        };
        self.modal == Modal::PluginReplacePreview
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
                .replacement_authorization(&p.authorization.command)
                .as_ref()
                == Some(&p.authorization)
    }
    pub(crate) fn plugin_replace_preview(&self, ui: &mut Ui<'_>) {
        let Some(p) = &self.plugin_replace else {
            return;
        };
        ui.text(if self.prefs.english {
            format!("{} matches · {} changes", p.matches, p.ranges.len())
        } else {
            format!("{} 处匹配 · {} 处更改", p.matches, p.ranges.len())
        })
        .font_semibold();
        ui.text(self.tr(
            "仅修改当前文档，不会保存文件。所有更改可一次撤销。",
            "Only this document changes. Nothing is saved. Undo all changes in one step.",
        ))
        .muted()
        .text_sm();
        let shown = p.preview.len().min(if ui.window_size().1 < 520. {
            2
        } else {
            PREVIEW_COUNT
        });
        for row in p.preview.iter().take(shown) {
            ui.text(format!("{} {}", self.tr("行", "Line"), row.line))
                .font_semibold()
                .text_sm();
            ui.text(format!("{}: {}", self.tr("替换前", "Before"), row.before))
                .mono()
                .text_sm()
                .line_clamp(2);
            ui.text(format!("{}: {}", self.tr("替换后", "After"), row.after))
                .mono()
                .text_sm()
                .line_clamp(2);
        }
        if p.ranges.len() > shown {
            ui.text(format!(
                "{} {}",
                self.tr("未显示的更改", "Additional changes"),
                p.ranges.len() - shown
            ))
            .muted()
            .text_sm();
        }
        if !self.plugin_replace_valid() {
            ui.text(self.tr(
                "文档或授权已变化，请取消后重新预览。",
                "Document or approval changed; cancel and preview again.",
            ))
            .muted();
        }
    }
    pub(crate) fn apply_plugin_replace(&mut self) {
        if !self.plugin_replace_valid() {
            self.plugin_replace = None;
            self.notify(self.tr(
                "文档或授权已变化，未修改",
                "Document or approval changed. Nothing modified.",
            ));
            return;
        }
        let p = self.plugin_replace.take().unwrap();
        let count = p.ranges.len();
        let edits = p
            .ranges
            .into_iter()
            .map(|r| (r, p.replacement.clone()))
            .collect::<Vec<_>>();
        let tab = self.tab_mut();
        match tab.doc.replace_many(&edits, count - 1, MAX_COMMAND_OUTPUT) {
            Ok(_) => {
                tab.multi.clear();
                tab.reveal();
                self.completion = None;
                self.notify(if self.prefs.english {
                    format!("Replaced {count} matches; not saved")
                } else {
                    format!("已替换 {count} 处，尚未保存")
                });
            }
            Err(e) => self.notify(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Context, Key, Offscreen, Shortcut};
    struct Harness {
        app: Editor,
        ctx: Context,
        surface: Offscreen,
        root: tempfile::TempDir,
        instant: std::time::Instant,
    }
    impl Harness {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("replace.json");
            std::fs::write(
                &path,
                include_str!("../crates/plugin-sdk/examples/sample-document-replace.json"),
            )
            .unwrap();
            let mut app = Editor::open(root.path().join("config"), true, vec![]);
            let source = root.path().join("source.txt");
            std::fs::write(&source, "中文 TODO\r\n42 TODO 123").unwrap();
            assert!(app.open_path(&source));
            app.plugins
                .install(&path, &root.path().join("installed"))
                .unwrap();
            let mut ctx = Context::new(app.skin().ui);
            ctx.set_window_focused(true);
            let surface =
                Offscreen::with_fonts(980., 640., 1., &crate::appearance_io::editor_fonts())
                    .unwrap();
            let mut h = Self {
                app,
                ctx,
                surface,
                root,
                instant: std::time::Instant::now(),
            };
            h.settle();
            h
        }
        fn frame(&mut self) {
            self.instant += std::time::Duration::from_millis(64);
            self.ctx.input.time = Some(self.instant);
            self.ctx.frame(&mut self.surface, &mut self.app);
        }
        fn settle(&mut self) {
            for _ in 0..4 {
                self.frame();
            }
        }
        fn preview(&mut self) {
            self.app.plugin_command("document-replace-demo.todo");
            self.settle();
            assert_eq!(self.app.modal, Modal::PluginReplacePreview);
        }
        fn cancel(&mut self) {
            self.ctx.input.push_key(Key::Escape);
            self.settle();
            assert!(self.app.plugin_replace.is_none());
        }
        fn click_apply(&mut self) {
            self.settle();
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
    fn actual_shortcut_preview_cancel_click_apply_and_one_undo_redo() {
        let mut h = Harness::new();
        let original = h.app.doc().text().to_owned();
        let rev = h.app.doc().revision();
        h.app.tab_mut().view.focused = true;
        let shortcut = Shortcut::parse("mod-shift-j").unwrap();
        h.ctx.input.command = shortcut.mods.ctrl || shortcut.mods.cmd;
        h.ctx.input.shift = true;
        h.ctx.input.push_shortcut(shortcut);
        h.frame();
        h.ctx.input.command = false;
        h.ctx.input.shift = false;
        h.settle();
        assert_eq!(h.app.modal, Modal::PluginReplacePreview);
        assert_eq!(h.app.doc().text(), original);
        let pending = h.app.plugin_replace.as_ref().unwrap();
        assert_eq!(pending.matches, 2);
        assert!(
            pending.preview[0].before.contains("TODO") && pending.preview[0].after.contains("DONE")
        );
        h.cancel();
        assert_eq!(h.app.doc().revision(), rev);
        h.preview();
        assert_eq!(h.app.doc().text(), original);
        h.click_apply();
        assert_eq!(h.app.modal, Modal::None);
        assert_eq!(h.app.doc().text(), original.replace("TODO", "DONE"));
        assert_eq!(
            std::fs::read_to_string(h.root.path().join("source.txt")).unwrap(),
            original
        );
        assert!(h.app.doc().is_dirty());
        assert!(h.app.doc_mut().undo());
        assert_eq!(h.app.doc().text(), original);
        assert!(!h.app.doc_mut().undo());
        assert!(h.app.doc_mut().redo());
        assert_eq!(h.app.doc().text(), original.replace("TODO", "DONE"));
    }
    #[test]
    fn stale_epoch_tab_readonly_and_revoked_then_reapproved_never_apply() {
        let mut h = Harness::new();
        let original = h.app.doc().text().to_owned();
        h.preview();
        h.app.doc_mut().replace_range(0..0, "x").unwrap();
        h.app.doc_mut().undo();
        assert_eq!(h.app.doc().text(), original);
        assert!(!h.app.plugin_replace_valid());
        h.app.apply_plugin_replace();
        assert_eq!(h.app.doc().text(), original);
        h.app.modal = Modal::None;
        h.settle();
        h.preview();
        let info = h
            .app
            .plugins
            .plugins()
            .find(|p| p.id == "document-replace-demo")
            .unwrap();
        assert!(h.app.plugins.revoke_approval(&info.id, &info.fingerprint));
        assert!(h.app.plugins.approve_existing(&info.id, &info.fingerprint));
        assert!(h.app.plugins.set_enabled(&info.id, true));
        assert!(!h.app.plugin_replace_valid());
        h.app.apply_plugin_replace();
        assert_eq!(h.app.doc().text(), original);
        h.app.modal = Modal::None;
        h.settle();
        h.preview();
        h.app.tab_mut().read_only = true;
        assert!(!h.app.plugin_replace_valid());
        h.app.apply_plugin_replace();
        assert_eq!(h.app.doc().text(), original);
        h.app.modal = Modal::None;
        h.settle();
        h.app.plugin_command("document-replace-demo.todo");
        assert!(h.app.plugin_replace.is_none());
        h.app.tab_mut().read_only = false;
        let id = h.app.tab().id;
        h.preview();
        h.app.new_tab();
        assert!(!h.app.plugin_replace_valid());
        h.app.apply_plugin_replace();
        assert!(h.app.doc().text().is_empty());
        assert_eq!(
            h.app.tabs.iter().find(|t| t.id == id).unwrap().doc.text(),
            original
        );
    }
    #[test]
    fn selected_regex_literal_replacement_and_preview_controls() {
        let mut h = Harness::new();
        let source = h.app.doc().text().to_owned();
        let start = source.find("42").unwrap();
        let end = source.find("123").unwrap() + 3;
        h.app.doc_mut().set_selection(start, end).unwrap();
        h.app.plugin_command("document-replace-demo.numbers");
        h.settle();
        assert_eq!(h.app.doc().text(), source);
        h.click_apply();
        assert_eq!(h.app.doc().text(), "中文 TODO\r\n$1 TODO $1");
        assert_eq!(visible("\r\n\t\u{202e}", 64), "␍␊⇥\\u{202e}");
        assert!(visible(&"x".repeat(65), 64).ends_with('…'));
    }
    #[test]
    fn invalid_scope_and_limits_never_open_preview_or_change_selection() {
        let mut h = Harness::new();
        for text in [
            String::new(),
            "no matches".to_owned(),
            "TODO ".repeat(notepadcp_plugins::MAX_DOCUMENT_MATCHES + 1),
            "x".repeat(MAX_COMMAND_INPUT + 1),
        ] {
            h.app.new_tab();
            h.app.doc_mut().replace_range(0..0, &text).unwrap();
            h.app.doc_mut().set_selection(0, text.len().min(1)).unwrap();
            let selection = h.app.doc().selection();
            let revision = h.app.doc().revision();
            h.app.plugin_command("document-replace-demo.todo");
            assert!(h.app.plugin_replace.is_none());
            assert_eq!(h.app.modal, Modal::None);
            assert_eq!(h.app.doc().text(), text);
            assert_eq!(h.app.doc().revision(), revision);
            assert_eq!(h.app.doc().selection(), selection);
        }
    }
}
