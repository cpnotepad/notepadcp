// SPDX-License-Identifier: MIT
//! Foreground, host-owned create-only text file export. The pure command
//! receives only one explicitly selected range, and returns UTF-8 text.
//! It never receives a filesystem path or any file/clipboard API.
use crate::{
    app::{Editor, Modal},
    files::Flow,
};
use notepadcp_plugins::{CommandInput, CommandOutput, MAX_COMMAND_INPUT, MAX_COMMAND_OUTPUT};
use std::path::{Component, Path, PathBuf};

/// Exact enabled and approved manifest at invocation. Re-check before
/// accepting the user's asynchronous picker result.
pub(crate) struct TextExportAuthorization {
    plugin: String,
    command: String,
    fingerprint: String,
    approval_epoch: u64,
}
impl TextExportAuthorization {
    fn capture(editor: &Editor, id: &str) -> Option<Self> {
        let command = editor.plugins.commands().find(|command| {
            command.id == id
                && command.output == CommandOutput::SaveTextFile
                && command.input == CommandInput::Selection
                && !command.host_tool
                && !command.builtin_transform
        })?;
        let info = editor.plugins.plugins().find(|plugin| {
            plugin.id == command.plugin_id
                && plugin.enabled
                && !plugin.needs_approval
                && plugin.permissions.contains("file_export")
                && !plugin.permissions.contains("document_context")
        })?;
        Some(Self {
            plugin: info.id,
            command: command.id.to_owned(),
            fingerprint: info.fingerprint,
            approval_epoch: editor.plugins.approval_epoch(),
        })
    }
    pub(crate) fn valid(&self, editor: &Editor) -> bool {
        Self::capture(editor, &self.command).is_some_and(|current| {
            current.plugin == self.plugin
                && current.fingerprint == self.fingerprint
                && current.approval_epoch == self.approval_epoch
        })
    }
}

impl Editor {
    pub(crate) fn try_plugin_text_export(&mut self, id: &str) -> bool {
        // Never fall through to a replacement/insertion or generic context
        // handler for a file-output command, even if authorization is lost.
        if !self
            .plugins
            .commands()
            .any(|cmd| cmd.id == id && cmd.output == CommandOutput::SaveTextFile)
        {
            return false;
        }
        if self.picker.is_some()
            || self.modal != Modal::None
            || self.flow != Flow::Idle
            || self.export_tools.is_pending()
        {
            return true;
        }
        let Some(authorization) = TextExportAuthorization::capture(self, id) else {
            self.notify(self.tr("插件文件导出未获授权", "Plugin file export is not approved"));
            return true;
        };
        if self.doc().selection().is_empty() || self.tab().multi.active(self.doc()) {
            self.notify(self.tr(
                "请选择一个连续且非空的选区再导出文本",
                "Select one nonempty contiguous range to export text",
            ));
            return true;
        }
        let input = self.doc().selected_text();
        if input.len() > MAX_COMMAND_INPUT {
            self.notify(self.tr("选区超过 256 KiB", "Selection exceeds 256 KiB"));
            return true;
        }
        match self.plugins.run_command(id, input) {
            Err(error) => self.notify(error.to_string()),
            Ok(text) if text.len() > MAX_COMMAND_OUTPUT || text.contains('\0') => {
                self.notify(self.tr(
                    "文本结果包含 NUL 或超过 1 MiB，无法导出",
                    "Text result contains NUL or exceeds 1 MiB and cannot be exported",
                ))
            }
            Ok(text) => self.begin_plugin_text_export(text, authorization),
        }
        true
    }
}

/// Only an inert .txt leaf in an explicitly picked local directory. The
/// native picker is not an authorization to overwrite; the disk layer
/// still performs the actual atomic no-clobber write after this guard.
pub(crate) fn text_export_target(path: &Path) -> Result<PathBuf, String> {
    let invalid = || "Choose a new .txt file in a local folder".to_owned();
    if !crate::session::local_path(path)
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(invalid());
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(invalid)?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .ok_or_else(invalid)?;
    if !ext.eq_ignore_ascii_case("txt")
        || name.ends_with(['.', ' '])
        || name.starts_with('.')
        || name.chars().any(|c| {
            c.is_control() || matches!(c, ':' | '/' | '\\' | '<' | '>' | '"' | '|' | '?' | '*')
        })
    {
        return Err(invalid());
    }
    // DOS device names remain devices despite extensions. Apply this
    // conservative filename restriction on every supported platform.
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "" | "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].into_iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|tail| {
            tail.chars().count() == 1
                && tail
                    .chars()
                    .next()
                    .is_some_and(|c| matches!(c, '1'..='9' | '¹' | '²' | '³'))
        })
    });
    if reserved {
        return Err(invalid());
    }
    let parent = path.parent().ok_or_else(invalid)?;
    let parent = std::fs::canonicalize(parent).map_err(|e| e.to_string())?;
    if !notepadcp_platform::safe_import_directory(&parent)
        || parent.components().any(|part| {
            matches!(part, Component::Normal(s) if [".git",".hg",".svn"].into_iter().any(|blocked| s.to_string_lossy().eq_ignore_ascii_case(blocked)))
        })
    {
        return Err(invalid());
    }
    Ok(parent.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::Picker;
    use cpui::{Context, Offscreen, Shortcut};
    use serde_json::json;
    use std::{
        fs,
        time::{Duration, Instant},
    };

    const ID: &str = "file-export-demo.save";
    const SOURCE: &str = "before ab中文😀 after";
    struct Harness {
        editor: Editor,
        ctx: Context,
        surface: Offscreen,
        root: tempfile::TempDir,
        time: Instant,
    }
    impl Harness {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("source.txt");
            fs::write(&path, SOURCE).unwrap();
            let mut editor = Editor::open(root.path().join("profile"), true, vec![path]);
            editor.prefs.english = true;
            let package = root.path().join("plugin.json");
            fs::write(&package,serde_json::to_vec(&json!({
                "format":"notepadcp-plugin","id":"file-export-demo","name":"File export demo","version":"1",
                "permissions":["commands","file_export"],
                "commands":[
                    {"id":ID,"name":"Save selection","output":"save_text_file","action":{"op":"uppercase"}},
                    {"id":"file-export-demo.json","name":"Save JSON","output":"save_text_file","action":{"op":"json_pretty"}},
                    {"id":"file-export-demo.nul","name":"NUL result","output":"save_text_file","action":{"op":"insert_snippet","text":"nul\u{0}"}}
                ]
            })).unwrap()).unwrap();
            editor.inspect_plugin(&package).unwrap();
            assert!(editor.plugin_review.as_ref().unwrap().info().needs_approval);
            editor.plugin_command(ID);
            assert!(editor.picker.is_none());
            editor.finish_plugin_review().unwrap();
            assert!(
                editor
                    .prefs
                    .plugin_approvals
                    .contains_key("file-export-demo")
            );
            editor.modal = Modal::None;
            editor.show_modal = false;
            editor.set_plugin_binding(ID, "F9").unwrap();
            editor.tab_mut().read_only = true;
            let mut ctx = Context::new(editor.skin().ui);
            ctx.set_window_focused(true);
            let surface =
                Offscreen::with_fonts(900., 540., 1., &crate::appearance_io::editor_fonts())
                    .unwrap();
            let mut s = Self {
                editor,
                ctx,
                surface,
                root,
                time: Instant::now(),
            };
            s.selection();
            s.settle();
            s
        }
        fn frame(&mut self) -> cpui::FrameOutput {
            self.time += Duration::from_millis(64);
            self.ctx.input.time = Some(self.time);
            self.ctx.frame(&mut self.surface, &mut self.editor)
        }
        fn settle(&mut self) {
            for _ in 0..3 {
                self.frame();
            }
        }
        fn selection(&mut self) {
            let start = SOURCE.find("ab").unwrap();
            let end = start + "ab中文😀".len();
            self.editor.doc_mut().set_selection(start, end).unwrap();
        }
        fn start(&mut self, keyboard: bool) -> cpui::Id {
            let initial = if keyboard {
                self.editor.tab_mut().view.focused = true;
                self.ctx.input.push_shortcut(Shortcut::parse("f9").unwrap());
                self.frame().file_dialog
            } else {
                self.editor.plugin_command(ID);
                None
            };
            assert_eq!(self.editor.picker, Some(Picker::Export));
            let (id, dialog) = initial
                .or_else(|| self.frame().file_dialog)
                .expect("native save file picker");
            assert_eq!(dialog.kind, cpui::FileDialogKind::SaveFile);
            id
        }
        fn choose(&mut self, id: cpui::Id, paths: Vec<PathBuf>) {
            self.ctx.input.file_dialog = Some((id, paths));
            self.settle();
        }
        fn unchanged(&self) {
            assert_eq!(self.editor.doc().text(), SOURCE);
            assert!(!self.editor.doc().is_dirty());
            assert!(!self.editor.doc().can_undo());
            assert!(self.editor.tab().read_only);
            let source = self.root.path().join("source.txt");
            if source.exists() {
                assert_eq!(fs::read_to_string(source).unwrap(), SOURCE);
            }
        }
    }
    #[test]
    fn explicit_selection_native_save_readonly_and_frozen_picker_generation() {
        let mut s = Harness::new();
        let revision = s.editor.doc().revision();
        let tabs = s.editor.tabs.len();
        let old = s.start(true);
        s.choose(old, vec![]);
        assert!(s.editor.picker.is_none());
        s.unchanged();

        let active = s.start(true);
        assert_ne!(old, active);
        let stale = s.root.path().join("stale.txt");
        s.choose(old, vec![stale.clone()]);
        assert!(!stale.exists());
        assert_eq!(s.editor.picker, Some(Picker::Export));
        // User changes selection while the native dialog is open. The
        // previously transformed bytes, not the new selection, are saved.
        s.editor.doc_mut().set_selection(0, 0).unwrap();
        let output = s.root.path().join("saved");
        s.choose(active, vec![output.clone()]);
        assert_eq!(
            fs::read(output.with_extension("txt")).unwrap(),
            "AB中文😀".as_bytes()
        );
        assert!(!output.exists());
        assert!(s.editor.doc().selection().is_empty());
        assert_eq!(s.editor.doc().revision(), revision);
        assert_eq!(s.editor.tabs.len(), tabs);
        s.unchanged();
    }

    #[test]
    fn file_output_refuses_existing_original_alias_other_open_and_unsafe_paths() {
        let mut s = Harness::new();
        let existing = s.root.path().join("existing.txt");
        fs::write(&existing, "do not replace").unwrap();
        let source = s.root.path().join("source.txt");
        let hardlink = s.root.path().join("link.txt");
        fs::hard_link(&source, &hardlink).unwrap();
        let other = s.root.path().join("other.txt");
        fs::write(&other, "another open document").unwrap();
        let source_id = s.editor.tab().id;
        assert!(s.editor.open_path(&other));
        s.editor
            .activate(s.editor.document_index(source_id).unwrap());
        s.selection();
        let unsafe_dir = s.root.path().join(".git");
        fs::create_dir(&unsafe_dir).unwrap();
        let vcs = unsafe_dir.join("output.txt");
        let executable = s.root.path().join("output.bat");
        let invalid = s.root.path().join("CON.txt");
        for path in [
            &existing,
            &source,
            &hardlink,
            &other,
            &vcs,
            &executable,
            &invalid,
        ] {
            let id = s.start(false);
            s.choose(id, vec![path.clone()]);
            assert_eq!(s.editor.modal, Modal::None);
            assert!(!s.editor.export_tools.has_overwrite());
            assert!(s.editor.picker.is_none());
            s.unchanged();
        }
        assert_eq!(fs::read_to_string(existing).unwrap(), "do not replace");
        assert_eq!(fs::read_to_string(hardlink).unwrap(), SOURCE);
        assert_eq!(fs::read_to_string(other).unwrap(), "another open document");
        assert!(!vcs.exists() && !executable.exists() && !invalid.exists());
        // Even a removed original filename remains protected by the
        // pre-picker guard; create-only must not recreate it.
        let id = s.start(false);
        fs::remove_file(&source).unwrap();
        s.choose(id, vec![source.clone()]);
        assert!(!source.exists());
        s.unchanged();
    }

    #[test]
    fn unavailable_or_ambiguous_native_picker_cancels_without_manual_path() {
        let mut s = Harness::new();
        let id = s.start(false);
        s.ctx.input.file_dialog_unavailable = Some(id);
        s.settle();
        assert!(s.editor.picker.is_none());
        assert_eq!(s.editor.modal, Modal::None);
        assert!(s.editor.message.contains("Native save dialog unavailable"));
        let out = s.root.path().join("late.txt");
        s.choose(id, vec![out.clone()]);
        assert!(!out.exists());
        let id = s.start(false);
        let a = s.root.path().join("one.txt");
        let b = s.root.path().join("two.txt");
        s.choose(id, vec![a.clone(), b.clone()]);
        assert!(!a.exists() && !b.exists());
        assert!(s.editor.picker.is_none());
        s.unchanged();
    }

    #[test]
    fn plugin_disable_uninstall_and_input_limits_prevent_writes() {
        let mut s = Harness::new();
        let id = s.start(false);
        assert!(s.editor.plugins.set_enabled("file-export-demo", false));
        let output = s.root.path().join("disabled.txt");
        s.choose(id, vec![output.clone()]);
        assert!(!output.exists());
        assert!(s.editor.plugins.set_enabled("file-export-demo", true));
        let id = s.start(false);
        assert!(s.editor.plugins.set_enabled("file-export-demo", false));
        assert!(s.editor.plugins.set_enabled("file-export-demo", true));
        let output = s.root.path().join("re-enabled.txt");
        s.choose(id, vec![output.clone()]);
        assert!(
            !output.exists(),
            "a new activation must not revive a stale save dialog"
        );
        let id = s.start(false);
        s.editor.remove_plugin("file-export-demo").unwrap();
        let output = s.root.path().join("removed.txt");
        s.choose(id, vec![output.clone()]);
        assert!(!output.exists());
        s.unchanged();

        let mut s = Harness::new();
        s.editor.doc_mut().set_selection(0, 0).unwrap();
        s.editor.plugin_command(ID);
        assert!(s.editor.picker.is_none());
        s.selection();
        s.editor.plugin_command("file-export-demo.nul");
        assert!(s.editor.picker.is_none());
        s.unchanged();

        s.editor.new_tab();
        let big = "x".repeat(MAX_COMMAND_INPUT + 1);
        s.editor.doc_mut().replace_range(0..0, &big).unwrap();
        s.editor.doc_mut().set_selection(0, big.len()).unwrap();
        let rev = s.editor.doc().revision();
        s.editor.plugin_command(ID);
        assert!(s.editor.picker.is_none());
        assert_eq!(s.editor.doc().revision(), rev);
        let piece = format!("{}1{}", "[".repeat(100), "]".repeat(100));
        let nested = format!("[{}]", vec![piece; 100].join(","));
        s.editor
            .doc_mut()
            .replace_range(0..big.len(), &nested)
            .unwrap();
        s.editor.doc_mut().set_selection(0, nested.len()).unwrap();
        let rev = s.editor.doc().revision();
        s.editor.plugin_command("file-export-demo.json");
        assert!(s.editor.picker.is_none());
        assert_eq!(s.editor.doc().text(), nested);
        assert_eq!(s.editor.doc().revision(), rev);
    }
}
