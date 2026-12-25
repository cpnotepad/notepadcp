// SPDX-License-Identifier: MIT
//! Reviewed host-owned active-document search and selection.
use crate::{
    app::{Editor, Modal},
    files::Flow,
};
use notepadcp_plugins::{MAX_COMMAND_INPUT, SearchScope};

impl Editor {
    pub fn try_document_search(&mut self, id: &str) -> bool {
        let Some(scope) = self.plugins.document_search_scope(id) else {
            return false;
        };
        if self.picker.is_some() || self.modal != Modal::None || self.flow != Flow::Idle {
            return true;
        }
        let doc = self.doc();
        let tab_id = self.tab().id;
        let revision = doc.revision();
        let selection = doc.selection();
        let (range, next) = match scope {
            SearchScope::Document => (
                0..doc.text().len(),
                if selection.is_empty() {
                    doc.cursor()
                } else {
                    selection.end
                },
            ),
            SearchScope::Selection => {
                if self.tab().multi.active(doc) || selection.is_empty() {
                    self.notify(self.tr(
                        "请先选择一个连续范围",
                        "Select one nonempty contiguous range first",
                    ));
                    return true;
                }
                (selection, 0)
            }
            SearchScope::FromCaret => (doc.cursor()..doc.text().len(), 0),
        };
        if range.len() > MAX_COMMAND_INPUT {
            self.notify(self.tr("查找范围超过 256 KiB", "Search scope exceeds 256 KiB"));
            return true;
        }
        let result = self
            .plugins
            .run_document_search(id, scope, &doc.text()[range.clone()], next);
        match result {
            Err(e) => self.notify(e.to_string()),
            Ok(relative) => {
                let matches = relative
                    .into_iter()
                    .map(|r| range.start + r.start..range.start + r.end)
                    .collect();
                if self.tab().id != tab_id || self.doc().revision() != revision {
                    self.notify(self.tr("文档已变化", "Document changed"));
                    return true;
                }
                let tab = self.tab_mut();
                if tab.multi.select_ranges(&mut tab.doc, matches).is_ok() {
                    tab.reveal();
                    self.editor_focus();
                } else {
                    self.notify(self.tr("选区未改变", "Selection unchanged"));
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Context, Offscreen, Shortcut};
    #[test]
    fn actual_readonly_editor_next_and_select_all_are_explicit_and_nonmutating() {
        let temp = tempfile::tempdir().unwrap();
        let manifest = temp.path().join("search.json");
        std::fs::write(
            &manifest,
            include_str!("../crates/plugin-sdk/examples/sample-document-search.json"),
        )
        .unwrap();
        let source = temp.path().join("source.txt");
        let original = "中文 TODO\r\n42 TODO ７ 123\r\nlast";
        std::fs::write(&source, original).unwrap();
        let mut app = Editor::open(temp.path().join("config"), true, vec![]);
        app.plugins.load_dir(temp.path());
        assert!(app.open_path(&source));
        app.tab_mut().read_only = true;
        app.doc_mut().set_selection(0, 0).unwrap();
        let revision = app.doc().revision();
        app.plugin_command("document-search-demo.all-todo");
        assert!(app.doc().selection().is_empty());
        let info = app
            .plugins
            .plugins()
            .find(|p| p.id == "document-search-demo")
            .unwrap();
        assert!(info.needs_approval);
        assert!(app.plugins.approve_existing(&info.id, &info.fingerprint));
        assert!(app.plugins.set_enabled(&info.id, true));
        let mut ctx = Context::new(app.skin().ui);
        ctx.set_window_focused(true);
        let mut surface =
            Offscreen::with_fonts(900., 600., 1., &crate::appearance_io::editor_fonts()).unwrap();
        for _ in 0..3 {
            ctx.frame(&mut surface, &mut app);
        }
        let mut next = |app: &mut Editor| {
            app.tab_mut().view.focused = true;
            let shortcut = Shortcut::parse("mod-shift-j").unwrap();
            ctx.input.command = shortcut.mods.ctrl || shortcut.mods.cmd;
            ctx.input.shift = true;
            ctx.input.push_shortcut(shortcut);
            ctx.frame(&mut surface, app);
        };
        next(&mut app);
        assert_eq!(app.doc().selection(), 7..11);
        let second = original.rfind("TODO").unwrap();
        next(&mut app);
        assert_eq!(app.doc().selection(), second..second + 4);
        next(&mut app);
        assert_eq!(app.doc().selection(), 7..11);
        app.plugin_command("document-search-demo.all-todo");
        assert!(app.tab().multi.active(app.doc()));
        let spans = app
            .tab()
            .multi
            .spans
            .iter()
            .map(|s| s.range.clone())
            .collect::<Vec<_>>();
        assert_eq!(spans, vec![7..11, second..second + 4]);
        app.plugin_command("document-search-demo.all-todo");
        assert_eq!(
            app.tab()
                .multi
                .spans
                .iter()
                .map(|s| s.range.clone())
                .collect::<Vec<_>>(),
            spans
        );
        app.plugin_command("document-search-demo.numbers");
        assert_eq!(app.tab().multi.spans.len(), 2);
        app.tab_mut().multi.clear();
        let start = original.find("42").unwrap();
        let end = original.find("123").unwrap() + 3;
        app.doc_mut().set_selection(start, end).unwrap();
        app.plugin_command("document-search-demo.numbers");
        assert_eq!(
            app.tab()
                .multi
                .spans
                .iter()
                .map(|s| s.range.clone())
                .collect::<Vec<_>>(),
            vec![start..start + 2, end - 3..end]
        );
        assert_eq!(app.doc().revision(), revision);
        assert_eq!(app.doc().text(), original);
        assert!(!app.doc().is_dirty());
        assert_eq!(std::fs::read_to_string(&source).unwrap(), original);
        assert!(app.plugins.set_enabled(&info.id, false));
        let spans = app
            .tab()
            .multi
            .spans
            .iter()
            .map(|s| s.range.clone())
            .collect::<Vec<_>>();
        app.plugin_command("document-search-demo.all-todo");
        assert_eq!(
            app.tab()
                .multi
                .spans
                .iter()
                .map(|s| s.range.clone())
                .collect::<Vec<_>>(),
            spans
        );
    }
    #[test]
    fn empty_no_result_over_limit_and_excess_matches_leave_selection_untouched() {
        let temp = tempfile::tempdir().unwrap();
        let manifest = temp.path().join("search.json");
        std::fs::write(
            &manifest,
            include_str!("../crates/plugin-sdk/examples/sample-document-search.json"),
        )
        .unwrap();
        let mut app = Editor::open(temp.path().join("config"), true, vec![]);
        app.plugins
            .install(&manifest, &temp.path().join("installed"))
            .unwrap();
        for text in [
            String::new(),
            String::from("no match"),
            "TODO ".repeat(notepadcp_plugins::MAX_DOCUMENT_MATCHES + 1),
            "x".repeat(MAX_COMMAND_INPUT + 1),
        ] {
            app.new_tab();
            app.doc_mut().replace_range(0..0, &text).unwrap();
            let end = text.len().min(1);
            app.doc_mut().set_selection(0, end).unwrap();
            let before = app.doc().selection();
            let revision = app.doc().revision();
            app.plugin_command("document-search-demo.all-todo");
            assert_eq!(app.doc().selection(), before);
            assert!(!app.tab().multi.active(app.doc()));
            assert_eq!(app.doc().text(), text);
            assert_eq!(app.doc().revision(), revision);
        }
    }
}
