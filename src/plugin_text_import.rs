// SPDX-License-Identifier: MIT
//! Explicit native single-file text import. Pending state cannot be reused by
//! another picker, command, approval generation, or document.
use crate::{
    app::{Editor, Modal},
    files::{Flow, Picker},
};
use cpui::FileDialog;
use notepadcp_plugins::{PickedTextAuthorization, read_picked_text};
use std::path::PathBuf;

#[derive(Default)]
pub(crate) struct TextImportState {
    generation: u64,
    pending: Option<Pending>,
}
struct Pending {
    auth: PickedTextAuthorization,
    tab: u64,
    revision: u64,
    epoch: u64,
}
impl TextImportState {
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
    pub(crate) fn cancel(&mut self) {
        self.pending = None;
    }
}
impl Editor {
    pub(crate) fn try_plugin_text_import(&mut self, id: &str) -> bool {
        let Some(auth) = self.plugins.picked_text_authorization(id) else {
            return false;
        };
        if self.picker.is_some()
            || self.modal != Modal::None
            || self.flow != Flow::Idle
            || self.close_request
            || self.closing
        {
            return true;
        }
        let pending = Pending {
            auth,
            tab: self.tab().id,
            revision: self.doc().revision(),
            epoch: self.doc().content_epoch(),
        };
        self.notify(if self.prefs.english{
            format!("Select one local UTF-8 .txt. Its contents will be supplied to reviewed local plugin [{}].",pending.auth.plugin)
        }else{format!("选择一个本地 UTF-8 .txt；其内容将提供给已审核的本地插件 [{}]。",pending.auth.plugin)});
        self.plugin_text_import.generation = self.plugin_text_import.generation.wrapping_add(1);
        self.plugin_text_import.pending = Some(pending);
        self.pick(Picker::PluginTextImport);
        true
    }
    pub(crate) fn plugin_text_import_valid(&self) -> bool {
        let Some(p) = &self.plugin_text_import.pending else {
            return false;
        };
        self.picker == Some(Picker::PluginTextImport)
            && self.modal == Modal::None
            && self.flow == Flow::Idle
            && !self.close_request
            && !self.closing
            && self.tab().id == p.tab
            && self.doc().revision() == p.revision
            && self.doc().content_epoch() == p.epoch
            && self
                .plugins
                .picked_text_authorization(&p.auth.command)
                .as_ref()
                == Some(&p.auth)
    }
    pub(crate) fn plugin_text_import_dialog(&self) -> FileDialog {
        let plugin = self
            .plugin_text_import
            .pending
            .as_ref()
            .map(|p| p.auth.plugin.as_str())
            .unwrap_or("");
        let title = if self.prefs.english {
            format!("Choose one UTF-8 .txt to supply its contents to local plugin [{plugin}]")
        } else {
            format!("选择一个 UTF-8 .txt，将其内容提供给本地插件 [{plugin}]")
        };
        FileDialog::open_file()
            .title(title)
            .filter("UTF-8 text", &["txt"])
    }
    /// ONLY reached by the matching native dialog's Chosen response. Generic
    /// path entry, file-drop, and old picker generations cannot call this.
    pub(crate) fn finish_plugin_text_import(&mut self, paths: Vec<PathBuf>) {
        if paths.len() != 1 || !self.plugin_text_import_valid() {
            self.cancel_flow();
            self.notify(self.tr(
                "文本导入已取消或权限已变化，未读取文件",
                "Import cancelled or approval changed; no file read",
            ));
            return;
        }
        let auth = self
            .plugin_text_import
            .pending
            .as_ref()
            .unwrap()
            .auth
            .clone();
        let result = read_picked_text(&paths[0], &self.dir)
            .and_then(|text| self.plugins.run_picked_text(&auth, &text));
        // The operation is synchronous; nevertheless check the captured
        // authorization and source state again before presenting any result.
        if !self.plugin_text_import_valid() {
            self.cancel_flow();
            return;
        }
        self.cancel_flow();
        self.finish_readonly_plugin_command(
            &auth.plugin,
            auth.output,
            result.map_err(|e| e.to_string()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Context, FileDialogKind, Id, Offscreen};
    struct Desktop {
        app: Editor,
        ctx: Context,
        surface: Offscreen,
        root: tempfile::TempDir,
    }
    impl Desktop {
        fn new() -> Self {
            let root = tempfile::Builder::new()
                .prefix("ncp-import-")
                .tempdir()
                .unwrap();
            let manifest = root.path().join("demo.json");
            std::fs::write(
                &manifest,
                include_str!("../crates/plugin-sdk/examples/sample-text-import.json"),
            )
            .unwrap();
            let mut app = Editor::open(root.path().join("profile"), true, vec![]);
            app.plugins
                .install(&manifest, &root.path().join("installed"))
                .unwrap();
            app.doc_mut()
                .replace_range(0..0, "original unsaved 😀")
                .unwrap();
            let mut ctx = Context::new(app.skin().ui);
            ctx.set_window_focused(true);
            let surface =
                Offscreen::with_fonts(900., 640., 1., &crate::appearance_io::editor_fonts())
                    .unwrap();
            let mut d = Self {
                app,
                ctx,
                surface,
                root,
            };
            d.settle();
            d
        }
        fn frame(&mut self) -> cpui::FrameOutput {
            self.ctx.frame(&mut self.surface, &mut self.app)
        }
        fn settle(&mut self) {
            for _ in 0..3 {
                self.frame();
            }
        }
        fn start(&mut self, id: &str) -> Id {
            self.app.plugin_command(id);
            let (request, dialog) = self.frame().file_dialog.expect("native open");
            assert_eq!(dialog.kind, FileDialogKind::OpenFile);
            assert!(dialog.title.unwrap().contains("text-import-demo"));
            request
        }
        fn respond(&mut self, id: Id, paths: Vec<PathBuf>) {
            self.ctx.input.file_dialog = Some((id, paths));
            self.settle();
        }
        fn text_file(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.root.path().canonicalize().unwrap().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        }
    }
    #[test]
    fn actual_native_response_only_one_file_and_source_unchanged() {
        let mut d = Desktop::new();
        let file = d.text_file("sample.txt", b"\xef\xbb\xbfhello\r\n");
        let source = d.app.doc().text().to_owned();
        let rev = d.app.doc().revision();
        let source_id = d.app.tab().id;
        let id = d.start("text-import-demo.upper");
        d.respond(id, vec![file.clone()]);
        assert_eq!(d.app.doc().text(), "HELLO\r\n");
        assert!(d.app.doc().path().is_none());
        let original = d.app.tabs.iter().find(|t| t.id == source_id).unwrap();
        assert_eq!(original.doc.text(), source);
        assert_eq!(original.doc.revision(), rev);
        assert_eq!(std::fs::read(&file).unwrap(), b"\xef\xbb\xbfhello\r\n");
        let count = d.app.tabs.len();
        let id = d.start("text-import-demo.status");
        d.respond(id, vec![file.clone()]);
        assert!(d.app.message.contains("Text: hello"));
        assert!(!d.app.message.contains("sample.txt"));
        assert_eq!(d.app.tabs.len(), count);
    }
    #[test]
    fn stale_cancel_unavailable_multi_and_revoked_response_never_import() {
        let mut d = Desktop::new();
        let file = d.text_file("sample.txt", b"SYNTHETIC");
        let source = d.app.doc().text().to_owned();
        let rev = d.app.doc().revision();
        let count = d.app.tabs.len();
        let old = d.start("text-import-demo.upper");
        d.respond(old, vec![]);
        let new = d.start("text-import-demo.upper");
        assert_ne!(old, new);
        d.respond(old, vec![file.clone()]);
        assert_eq!(d.app.picker, Some(Picker::PluginTextImport));
        d.respond(new, vec![file.clone(), file.clone()]);
        assert!(d.app.picker.is_none());
        let id = d.start("text-import-demo.upper");
        d.ctx.input.file_dialog_unavailable = Some(id);
        d.settle();
        assert_eq!(d.app.modal, Modal::None);
        assert!(d.app.picker.is_none());
        let id = d.start("text-import-demo.upper");
        let info = d
            .app
            .plugins
            .plugins()
            .find(|p| p.id == "text-import-demo")
            .unwrap();
        d.app.plugins.revoke_approval(&info.id, &info.fingerprint);
        d.app.plugins.approve_existing(&info.id, &info.fingerprint);
        d.app.plugins.set_enabled(&info.id, true);
        d.respond(id, vec![file.clone()]);
        assert!(d.app.picker.is_none());
        let id = d.start("text-import-demo.upper");
        d.app.doc_mut().replace_range(0..0, "x").unwrap();
        d.app.doc_mut().undo();
        d.respond(id, vec![file.clone()]);
        let id = d.start("text-import-demo.upper");
        let bad = d.text_file("bad.txt", &[255]);
        d.respond(id, vec![bad]);
        assert_eq!(d.app.tabs.len(), count);
        assert_eq!(d.app.doc().text(), source);
        assert_eq!(d.app.doc().revision(), rev);
        assert_eq!(std::fs::read(&file).unwrap(), b"SYNTHETIC");
    }
}
