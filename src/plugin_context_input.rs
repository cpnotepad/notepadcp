// SPDX-License-Identifier: MIT
//! Explicit, read-only active-document context; never a global document API.
use crate::app::Editor;
use notepadcp_plugins::{CommandInput, CommandOutput, MAX_COMMAND_INPUT};

impl Editor {
    fn context_input(&self, kind: CommandInput) -> Result<String, String> {
        let doc = self.doc();
        let selection = doc.selection();
        let cursor = doc.cursor();
        let input = match kind {
            CommandInput::Selection => doc.selected_text(),
            CommandInput::PluginSettings | CommandInput::PickedText | CommandInput::PanelState => {
                return Err("This input requires its dedicated foreground dispatcher".into());
            }
            CommandInput::CurrentLine => doc.line(doc.line_index(cursor)),
            CommandInput::SelectionOrDocument if selection.is_empty() => doc.text(),
            CommandInput::SelectionOrDocument => doc.selected_text(),
            CommandInput::DocumentMetadata => {
                let line = doc.line_index(cursor);
                let column = doc.text()[doc.line_start(line)..cursor.min(doc.line_end(line))]
                    .chars()
                    .count();
                // One fixed schema. Do not include path, title, source text,
                // selected text, history, other documents or environment.
                return serde_json::to_string(&serde_json::json!({
                    "utf8_bytes": doc.text().len(), "line_count":doc.line_count(),
                    "caret":{"byte":cursor,"line":line,"column":column},
                    "selection":{"start_byte":selection.start,"end_byte":selection.end},
                    "eol": match doc.eol() { notepadcp_core::Eol::Lf => "lf", notepadcp_core::Eol::CrLf => "crlf", notepadcp_core::Eol::Cr => "cr" },
                    "encoding":doc.encoding().label(), "read_only":self.tab().read_only
                })).map_err(|e|e.to_string());
            }
        };
        if input.len() > MAX_COMMAND_INPUT {
            return Err(self
                .tr("命令上下文超过 256 KiB", "Command context exceeds 256 KiB")
                .into());
        }
        Ok(input.to_owned())
    }
    pub fn try_context_command(&mut self, id: &str) -> bool {
        let Some((kind, output, publisher)) = self
            .plugins
            .commands()
            .find(|c| c.id == id)
            .map(|c| (c.input, c.output, c.plugin_id.to_owned()))
        else {
            return false;
        };
        if matches!(
            kind,
            CommandInput::PluginSettings | CommandInput::PickedText | CommandInput::PanelState
        ) || kind == CommandInput::Selection && output != CommandOutput::Status
        {
            return false;
        }
        if self.tab().multi.active(self.doc()) {
            self.notify(self.tr(
                "请一次选择一个连续范围",
                "Select one contiguous range at a time",
            ));
            return true;
        }
        let result = self.context_input(kind).and_then(|input| {
            if kind == CommandInput::Selection {
                self.plugins.run_command(id, &input)
            } else {
                self.plugins.run_context_command(id, kind, &input)
            }
            .map_err(|e| e.to_string())
        });
        self.finish_readonly_plugin_command(&publisher, output, result);
        true
    }
    pub(crate) fn finish_readonly_plugin_command(
        &mut self,
        publisher: &str,
        output: CommandOutput,
        result: Result<String, String>,
    ) {
        match result {
            Err(e) => self.notify(e),
            Ok(text) if output == CommandOutput::Status => {
                // No markup or terminal controls; status is bounded independently
                // of the transformation's larger output budget.
                let mut out: String = text
                    .chars()
                    .take(512)
                    .map(|c| if c.is_control() || matches!(c, '\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{2028}'|'\u{2029}') { ' ' } else { c })
                    .collect();
                if text.chars().nth(512).is_some() {
                    out.push('…');
                }
                self.notify(format!("[{publisher}] {out}"));
            }
            Ok(text) if output == CommandOutput::NewDocument => {
                self.new_tab();
                if let Err(e) = self.doc_mut().replace_range(0..0, &text) {
                    self.notify(e.to_string());
                } else {
                    self.tab_mut().reveal();
                }
            }
            Ok(_) => self.notify("Read-only plugin commands cannot replace source text"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Context, Offscreen, Shortcut};
    #[test]
    fn reviewed_context_executes_via_real_editor_with_unicode_and_crlf() {
        let temp = tempfile::tempdir().unwrap();
        let manifest = temp.path().join("context.json");
        std::fs::write(&manifest,r#"{"format":"notepadcp-plugin","id":"context-demo","name":"Context demo","version":"1","permissions":["commands","document_context"],"commands":[{"id":"context-demo.line","name":"Line","input":"current_line","output":"status","default_shortcut":"mod-shift-j","action":{"op":"uppercase"}},{"id":"context-demo.meta","name":"Metadata","input":"document_metadata","output":"new_document","action":{"op":"wrap","before":"","after":""}},{"id":"context-demo.whole","name":"Whole","input":"selection_or_document","output":"new_document","action":{"op":"wrap","before":"","after":""}}]}"#).unwrap();
        let source = temp.path().join("private-name.txt");
        let original = "first\r\n中文😀ab\u{202e}ok\r\nlast";
        std::fs::write(&source, original).unwrap();
        let mut app = Editor::open(temp.path().join("config"), true, vec![]);
        app.plugins
            .install(&manifest, &temp.path().join("installed"))
            .unwrap();
        assert!(app.open_path(&source));
        app.tab_mut().read_only = true;
        let caret = original.find("ab").unwrap();
        app.doc_mut().set_selection(caret, caret).unwrap();
        // Execute a real declared shortcut through the CPUI key path, including
        // nonmutating status commands in a read-only tab.
        let mut ctx = Context::new(app.skin().ui);
        ctx.set_window_focused(true);
        let mut surface =
            Offscreen::with_fonts(900., 600., 1., &crate::appearance_io::editor_fonts()).unwrap();
        for _ in 0..3 {
            ctx.frame(&mut surface, &mut app);
        }
        app.tab_mut().view.focused = true;
        let shortcut = Shortcut::parse("mod-shift-j").unwrap();
        ctx.input.command = shortcut.mods.ctrl || shortcut.mods.cmd;
        ctx.input.shift = true;
        ctx.input.push_shortcut(shortcut);
        ctx.frame(&mut surface, &mut app);
        assert_eq!(app.message, "[context-demo] 中文😀AB OK");
        assert_eq!(app.doc().text(), original);
        let id = app.tab().id;
        let revision = app.doc().revision();
        app.plugin_command("context-demo.meta");
        let metadata: serde_json::Value = serde_json::from_str(app.doc().text()).unwrap();
        assert_eq!(metadata["utf8_bytes"], original.len());
        assert_eq!(metadata["line_count"], 3);
        assert_eq!(metadata["caret"]["byte"], caret);
        assert_eq!(metadata["caret"]["line"], 1);
        assert_eq!(metadata["caret"]["column"], 3);
        assert_eq!(metadata["eol"], "crlf");
        assert_eq!(metadata["encoding"], "UTF-8");
        assert_eq!(metadata["read_only"], true);
        assert!(!app.doc().text().contains("private-name") && !app.doc().text().contains("中文"));
        let idx = app.tabs.iter().position(|t| t.id == id).unwrap();
        app.activate(idx);
        assert_eq!(app.doc().revision(), revision);
        assert_eq!(app.doc().text(), original);
        app.doc_mut().set_selection(caret, caret + 2).unwrap();
        app.plugin_command("context-demo.whole");
        assert_eq!(app.doc().text(), "ab");
        app.activate(idx);
        app.doc_mut().set_selection(0, 0).unwrap();
        app.plugin_command("context-demo.whole");
        assert_eq!(app.doc().text(), original);
        app.new_tab();
        app.doc_mut()
            .replace_range(0..0, &"x".repeat(MAX_COMMAND_INPUT + 1))
            .unwrap();
        app.doc_mut().set_selection(0, 0).unwrap();
        let id = app.tab().id;
        let revision = app.doc().revision();
        app.plugin_command("context-demo.whole");
        assert_eq!(app.tab().id, id);
        assert_eq!(app.doc().revision(), revision);
        assert!(app.message.contains("256 KiB"));
        assert_eq!(std::fs::read_to_string(&source).unwrap(), original);
    }
}
