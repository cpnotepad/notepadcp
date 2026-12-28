//! File pickers, conflict-safe saving, close transactions and session recovery.
use crate::{
    app::{Editor, Modal, Side},
    persistence::{self, Backup, MAX_BACKUP, MAX_RECOVERY_DRAFTS},
};
use cpui::{FileDialog, FileDialogOutcome, Ui};
use notepadcp_core::{CopyOverwrite, DiskMarker, Document, Encoding, Eol};
use std::{
    collections::{BTreeSet, VecDeque},
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    #[default]
    Idle,
    Close,
    CloseAll,
    CloseOthers,
    CloseButPinned,
    CloseLeft,
    CloseRight,
    CloseUnchanged,
    CloseSelection,
    Exit,
    SaveAll,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Open,
    Folder,
    SearchRoot,
    SaveAs,
    SaveCopy,
    Export,
    PluginTextImport,
    Background,
    JsonFiles,
    JsonFolder,
    JsonSchema,
    Rename,
    Plugin,
    Program,
    LoadSession,
    SaveSession,
}
const DIALOG: &str = "notepadcp-file-dialog";

impl Editor {
    pub fn poll_files(&mut self, ui: &mut Ui<'_>) {
        let Some(picker) = self.picker else { return };
        // A cancelled export must never consume an old native picker result
        // after a later invocation has prepared a different source snapshot.
        let export_key = format!("{DIALOG}-export-{}", self.export_tools.generation());
        let json_key = format!("{DIALOG}-json-{}", self.json_tools.picker_generation);
        let import_key = format!(
            "{DIALOG}-plugin-import-{}",
            self.plugin_text_import.generation()
        );
        if picker == Picker::PluginTextImport && !self.plugin_text_import_valid() {
            self.cancel_flow();
            self.notify(self.tr(
                "文本导入授权已变化，未读取文件",
                "Text import approval changed; no file read",
            ));
            return;
        }
        let bg_key = format!("{DIALOG}-background-{}", self.background.generation);
        if picker == Picker::Background && !self.background_pick_valid() {
            self.cancel_flow();
            return;
        }
        let dialog_key = if picker == Picker::Background {
            bg_key.as_str()
        } else if picker == Picker::PluginTextImport {
            import_key.as_str()
        } else if matches!(
            picker,
            Picker::JsonFolder | Picker::JsonFiles | Picker::JsonSchema
        ) {
            json_key.as_str()
        } else if picker == Picker::Export {
            export_key.as_str()
        } else {
            DIALOG
        };
        if self.pending_picker {
            self.pending_picker = false;
            let mut dialog = match picker {
                Picker::Open => FileDialog::open_files().title(self.tr("打开文件", "Open files")),
                Picker::Folder => {
                    FileDialog::open_folder().title(self.tr("打开文件夹", "Open folder"))
                }
                Picker::SearchRoot => FileDialog::open_folder()
                    .title(self.tr("选择查找目录", "Choose search directory")),
                Picker::Export => self.export_dialog(),
                Picker::Background => FileDialog::open_file()
                    .title(self.tr("选择编辑区背景图", "Choose editor background image"))
                    .filter("PNG / JPEG", &["png", "jpg", "jpeg"]),
                Picker::PluginTextImport => self.plugin_text_import_dialog(),
                Picker::JsonFiles => FileDialog::open_files()
                    .title(self.tr("选择 JSON 文件", "Choose JSON files"))
                    .filter("JSON", &["json"]),
                Picker::JsonFolder => FileDialog::open_folder()
                    .title(self.tr("选择本地 JSON 目录", "Choose local JSON folder")),
                Picker::JsonSchema => FileDialog::open_file()
                    .title(self.tr("选择 JSON Schema", "Choose JSON Schema"))
                    .filter("JSON", &["json"]),
                Picker::SaveAs => FileDialog::save_file()
                    .title(self.tr("另存为", "Save As"))
                    .file_name(self.tab().name.clone()),
                Picker::SaveCopy => FileDialog::save_file()
                    .title(self.tr("保存副本为", "Save a Copy As"))
                    .file_name(self.tab().name.clone()),
                Picker::Rename => FileDialog::save_file()
                    .title(self.tr("重命名", "Rename"))
                    .file_name(self.tab().name.clone()),
                Picker::LoadSession => FileDialog::open_file()
                    .title(self.tr("载入会话", "Load Session"))
                    .filter(
                        self.tr("文件会话", "File sessions"),
                        &["json", "xml", "nps"],
                    ),
                Picker::SaveSession => FileDialog::save_file()
                    .title(self.tr("保存会话", "Save Session"))
                    .filter("JSON", &["json"])
                    .file_name("NotepadCP.session.json"),
                Picker::Plugin => FileDialog::open_file()
                    .title(self.tr("选择插件描述文件", "Choose plugin manifest"))
                    .filter("JSON", &["json"]),
                Picker::Program => {
                    FileDialog::open_file().title(self.tr("选择可执行文件", "Choose executable"))
                }
            };
            let current = self
                .doc()
                .path()
                .and_then(Path::parent)
                .or(self.workspace.root.as_deref());
            let base = if matches!(
                picker,
                Picker::Open
                    | Picker::SaveAs
                    | Picker::SaveCopy
                    | Picker::Export
                    | Picker::LoadSession
                    | Picker::SaveSession
            ) {
                self.prefs.picker_directory(current)
            } else {
                current
            };
            if let Some(dir) = base {
                dialog = dialog.directory(dir);
            }
            ui.show_file_dialog(dialog_key, dialog);
            return;
        }
        match ui.file_dialog_outcome(dialog_key) {
            Some(FileDialogOutcome::Chosen(paths)) => {
                let paths = paths.to_vec();
                if picker == Picker::Background {
                    self.finish_background_pick(paths);
                } else if picker == Picker::Plugin && paths.len() != 1 {
                    self.cancel_flow();
                    self.market.operation_notice = Some((
                        false,
                        self.tr(
                            "请选择一个 JSON 清单，未读取文件",
                            "Choose exactly one JSON manifest; no file read",
                        )
                        .into(),
                    ));
                } else if picker == Picker::PluginTextImport {
                    self.finish_plugin_text_import(paths);
                } else if picker == Picker::Open {
                    self.picker = None;
                    for p in paths {
                        if self.open_path(&p) {
                            self.remember_picker_directory(&p);
                        }
                    }
                } else if picker == Picker::JsonFiles {
                    self.picker = None;
                    self.pending_picker = false;
                    self.finish_json_picker(picker, paths);
                } else if picker == Picker::Export
                    && self.export_tools.is_plugin_text()
                    && paths.len() != 1
                {
                    // A text export requires exactly one explicit native choice.
                    self.cancel_flow();
                } else if let Some(path) = paths.into_iter().next() {
                    self.picked(ui, path);
                } else {
                    self.cancel_flow();
                }
            }
            Some(FileDialogOutcome::Cancelled) => self.cancel_flow(),
            Some(FileDialogOutcome::Unavailable) => {
                if picker == Picker::Background {
                    self.cancel_flow();
                    self.background.error = self
                        .tr("系统图片选择器不可用", "Native image picker unavailable")
                        .to_owned();
                    return;
                }
                if picker == Picker::Plugin {
                    self.cancel_flow();
                    self.market.operation_notice = Some((
                        false,
                        self.tr(
                            "系统打开对话框不可用，未读取插件清单",
                            "Native open dialog unavailable; no plugin manifest read",
                        )
                        .into(),
                    ));
                    return;
                }
                if picker == Picker::PluginTextImport {
                    self.cancel_flow();
                    self.notify(self.tr(
                        "系统打开对话框不可用，未读取文件",
                        "Native open dialog unavailable; no file read",
                    ));
                    return;
                }
                if picker == Picker::Export && self.export_tools.is_plugin_text() {
                    self.cancel_flow();
                    self.notify(self.tr(
                        "系统保存对话框不可用，未导出文件",
                        "Native save dialog unavailable; no file was exported",
                    ));
                    return;
                }
                self.path_field = if matches!(picker, Picker::SaveAs | Picker::Rename) {
                    self.doc()
                        .path()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                self.prompt(Modal::Path);
            }
            _ => {}
        }
    }

    pub fn open_path(&mut self, path: &Path) -> bool {
        let canonical = match fs::canonicalize(path) {
            Ok(p) => p,
            Err(e) => {
                self.notify(format!("{}: {e}", path.display()));
                return false;
            }
        };
        if let Some(idx) = self.tabs.iter().position(|t| {
            t.doc
                .path()
                .is_some_and(|open| notepadcp_core::same_file(open, &canonical).unwrap_or(false))
        }) {
            self.activate(idx);
            self.prefs.touch(&canonical);
            self.changed_settings = true;
            return true;
        }
        match Document::open(&canonical) {
            Ok(doc) => {
                self.add_doc(doc, &canonical);
                if self
                    .plugins
                    .commands()
                    .any(|c| c.host_tool && c.id == "cpnotepad-json-tools.schema-validate")
                {
                    self.json_validate_open_document();
                }
                self.prefs.touch(&canonical);
                self.changed_settings = true;
                true
            }
            Err(e) => {
                self.notify(format!("{}: {e}", path.display()));
                false
            }
        }
    }

    pub fn open_folder(&mut self, path: &Path) {
        match self.workspace.open(path) {
            Ok(()) => {
                self.side = Side::Folder;
                self.focus_editor = true;
            }
            Err(e) => self.notify(e),
        }
    }

    pub fn exit(&mut self, ui: &mut Ui<'_>) {
        if self.flow != Flow::Idle || self.picker.is_some() || self.closing {
            return;
        }
        match self.try_exit_with_drafts() {
            Some(true) => ui.quit(),
            Some(false) => {}
            None => self.begin_flow(ui, Flow::Exit),
        }
    }

    /// None uses the existing Save / Discard / Cancel flow. A checkpoint failure
    /// cannot become permission to discard any draft.
    pub(crate) fn try_exit_with_drafts(&mut self) -> Option<bool> {
        self.exit_draft_failed = false;
        if self.no_session
            || !self.prefs.restore_drafts_on_exit
            || self.tabs.iter().all(|tab| !tab.dirty())
        {
            return None;
        }
        if let Err(error) = self.persist_dirty_drafts(true) {
            self.exit_draft_failed = true;
            self.report_backup_failure(error);
            return None;
        }
        Some(self.commit_editor_exit(true))
    }

    /// Finish a checkpointed or already-confirmed exit, without saving original documents.
    pub(crate) fn commit_editor_exit(&mut self, keep_drafts: bool) -> bool {
        let settings_saved = self.save_settings();
        if !self.finish_update_exit(settings_saved) {
            return false;
        }
        for idx in 0..self.tabs.len() {
            if !keep_drafts || !self.tabs[idx].dirty() {
                self.remove_snapshot(idx);
            }
        }
        self.exit_draft_failed = false;
        self.closing = true;
        true
    }

    pub fn save_settings(&mut self) -> bool {
        if !self.no_session {
            let session = crate::session::Session::capture(self);
            self.prefs.session = if self.prefs.remember {
                session.files
            } else {
                vec![]
            };
            self.prefs.session_panes = if self.prefs.remember {
                session.panes
            } else {
                None
            };
            self.prefs.active = if self.prefs.remember {
                session.active
            } else {
                None
            };
        }
        if let Err(e) = self.prefs.save(&self.dir) {
            self.notify(format!(
                "{}: {e}",
                self.tr("无法保存设置", "Could not save settings")
            ));
            false
        } else {
            true
        }
    }

    pub fn backup_dirty(&mut self) {
        if self.no_session || !self.prefs.recover || !self.dir.is_absolute() {
            return;
        }
        for idx in 0..self.tabs.len() {
            if !self.tabs[idx].dirty() && self.tabs[idx].snapshot.is_some() {
                self.remove_snapshot(idx);
            }
        }
        if let Err(error) = self.persist_dirty_drafts(false) {
            self.report_backup_failure(error);
        }
    }

    fn report_backup_failure(&mut self, error: io::Error) {
        self.notify(format!(
            "{}: {error}",
            self.tr("无法备份草稿", "Could not back up draft")
        ));
    }

    fn persist_dirty_drafts(&mut self, on_exit: bool) -> io::Result<()> {
        let needs_write = |tab: &crate::app::Tab| {
            tab.dirty() && (on_exit || tab.backed_up != Some(tab.doc.revision()))
        };
        if !self.tabs.iter().any(needs_write) {
            return Ok(());
        }
        let recovery = self.dir.join("recovery");
        if !self.dir.is_absolute() {
            return Err(io::Error::other("Cannot locate the draft folder"));
        }
        private_recovery_dir(&recovery)?;
        // Keep the directory capacity check and writes serialized between editor processes.
        // Individual draft leases are separate and stay held for the life of their tab.
        let _writer = persistence::lease(&recovery.join("recovery-writer"))?;
        let destination = |tab: &crate::app::Tab| {
            tab.snapshot
                .as_ref()
                .filter(|p| p.parent() == Some(recovery.as_path()))
                .cloned()
                .unwrap_or_else(|| {
                    recovery.join(format!("recovery-{}-{}.json", self.session_key, tab.id))
                })
        };
        if on_exit {
            let mut known = BTreeSet::new();
            for entry in fs::read_dir(&recovery)? {
                let path = entry?.path();
                if persistence::is_draft_snapshot(&path) {
                    known.insert(path);
                }
                if known.len() > MAX_RECOVERY_DRAFTS {
                    return Err(io::Error::other("Too many drafts in the recovery folder"));
                }
            }
            known.extend(
                self.tabs
                    .iter()
                    .filter(|tab| needs_write(tab))
                    .map(destination),
            );
            if known.len() > MAX_RECOVERY_DRAFTS {
                return Err(io::Error::other(
                    "Too many drafts to restore at next startup",
                ));
            }
        }
        // Collect destinations before taking a mutable borrow of the tabs.
        let paths: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| needs_write(tab))
            .map(|(idx, tab)| (idx, destination(tab)))
            .collect();
        let mut error = None;
        for (idx, dest) in paths {
            let tab = &mut self.tabs[idx];
            if let Err(failure) = persist_tab_draft(tab, dest, on_exit) {
                if on_exit {
                    return Err(failure);
                }
                // Periodic crash backup remains best-effort across all documents.
                error = Some(failure);
            }
        }
        error.map_or(Ok(()), Err)
    }

    pub fn recover_drafts(&mut self) {
        for (file, snapshot, guard) in persistence::recovered(&self.dir, self.prefs.recover) {
            let enc = Encoding::ALL
                .into_iter()
                .find(|e| e.label() == snapshot.encoding)
                .unwrap_or_default();
            let eol = match snapshot.eol.as_str() {
                "\r\n" => Eol::CrLf,
                "\r" => Eol::Cr,
                _ => Eol::Lf,
            };
            let Ok(mut doc) = Document::restore(snapshot.path, snapshot.text, enc, eol) else {
                continue;
            };
            let replacement = if snapshot.on_exit {
                snapshot
                    .disk_fingerprint
                    .and_then(|expected| self.reattach_draft(&mut doc, expected))
            } else {
                None
            };
            let _ = doc.set_selection(snapshot.cursor, snapshot.cursor);
            for line in snapshot.marks {
                if line < doc.line_count() {
                    doc.toggle_bookmark(line);
                }
            }
            let recovered_name = snapshot
                .name
                .strip_suffix(" · Recovered")
                .or_else(|| snapshot.name.strip_suffix(" · 已恢复"))
                .unwrap_or(&snapshot.name);
            let caption = match doc.path().and_then(Path::file_name) {
                Some(name) => name.to_string_lossy().into_owned(),
                None => format!("{recovered_name} · {}", self.tr("已恢复", "Recovered")),
            };
            let idx = if let Some(idx) = replacement {
                self.tabs[idx].doc = doc;
                self.tabs[idx].syntax_rev = None;
                idx
            } else {
                self.add_tab(doc, caption);
                self.current
            };
            let tab = &mut self.tabs[idx];
            tab.custom_name = snapshot
                .custom_name
                .as_deref()
                .and_then(crate::untitled::clean_label);
            tab.language = snapshot.language.filter(|lang| {
                lang == "text"
                    || (crate::markdown::Preset::from_choice(lang).is_some()
                        && crate::markdown::available(&self.plugins))
                    || self
                        .plugins
                        .languages()
                        .any(|candidate| candidate.id == lang)
            });
            tab.snapshot = Some(file);
            tab.lease = Some(guard);
            tab.backed_up = Some(tab.doc.revision());
            tab.exit_draft_snapshot = snapshot.on_exit;
            tab.reveal();
            self.refresh_indentation(idx);
            self.activate(idx);
        }
    }

    /// A matching dirty buffer from another recovered instance wins its own tab,
    /// not the right to replace a draft already bound to the path.
    fn reattach_draft(&self, draft: &mut Document, expected: [u8; 32]) -> Option<usize> {
        let path = draft.recovery_source()?.to_owned();
        if !crate::session::local_path(&path)
            || !notepadcp_platform::safe_watch_file(&path)
            || !notepadcp_core::local_watch_volume(&path)
        {
            return None;
        }
        let index = self
            .tabs
            .iter()
            .position(|tab| tab.doc.path() == Some(&path));
        if index.is_some_and(|idx| self.tabs[idx].dirty()) {
            return None;
        }
        let stamp = DiskMarker::probe(&path)?;
        let original =
            Document::read_watch_file(&path, draft.encoding(), &stamp, MAX_BACKUP as u64).ok()?;
        if !notepadcp_platform::safe_watch_file(&path)
            || DiskMarker::probe(&path).as_ref() != Some(&stamp)
            || !draft.reattach_recovered(&original, expected)
        {
            return None;
        }
        index
    }

    pub fn pick(&mut self, picker: Picker) {
        if self.picker.is_some() || (picker == Picker::Rename && self.doc().path().is_none()) {
            return;
        }
        if picker == Picker::Plugin {
            self.market.operation_notice = None;
            self.plugin_review = None;
        }
        self.modal = Modal::None;
        self.show_modal = false;
        self.picker = Some(picker);
        self.picker_tab = matches!(picker, Picker::SaveAs | Picker::SaveCopy | Picker::Rename)
            .then(|| self.tab().id);
        self.pending_picker = true;
    }

    pub fn picked(&mut self, ui: &mut Ui<'_>, path: PathBuf) {
        let Some(picker) = self.picker.take() else {
            return;
        };
        self.pending_picker = false;
        self.modal = Modal::None;
        self.show_modal = false;
        if path.as_os_str().is_empty() {
            self.cancel_flow();
            return;
        }
        match picker {
            Picker::Open => {
                if self.open_path(&path) {
                    self.remember_picker_directory(&path);
                }
            }
            Picker::Folder => self.open_folder(&path),
            Picker::LoadSession => {
                match crate::session::Session::read_import(&path, self.tab().view.line_height()) {
                    Ok(s) => {
                        self.pending_session = Some((s, None));
                        self.prompt(Modal::SessionPlan);
                    }
                    Err(e) => self.notify(e),
                }
            }
            Picker::SaveSession => {
                let s = crate::session::Session::capture(self);
                if s.files.is_empty() {
                    self.notify(self.tr("请先保存一个本地文件", "Save a local document first"));
                } else {
                    self.pending_session = Some((s, Some(path)));
                    self.prompt(Modal::SessionPlan);
                }
            }
            Picker::SearchRoot => match fs::canonicalize(&path) {
                Ok(p) if p.is_dir() => self.search.files = p.display().to_string(),
                _ => self.notify(self.tr("请选择有效目录", "Choose a valid directory")),
            },
            Picker::Plugin => {
                if let Err(e) = self.inspect_plugin(&path) {
                    self.market.operation_notice = Some((false, e));
                    self.prompt(Modal::Plugins);
                }
            }
            Picker::Program => {
                match fs::canonicalize(&path) {
                    Ok(p) if p.is_file() => {
                        if let Some(s) = p.to_str() {
                            self.program = s.to_owned();
                        } else {
                            self.notify(
                                self.tr("路径不是有效的 Unicode 文本", "Path is not valid Unicode"),
                            );
                        }
                    }
                    _ => self.notify(
                        self.tr("请选择有效的可执行文件", "Choose a valid executable file"),
                    ),
                }
                self.prompt(Modal::Run);
            }
            Picker::JsonFiles | Picker::JsonFolder | Picker::JsonSchema => {
                self.finish_json_picker(picker, vec![path])
            }
            Picker::Export => self.finish_export_save(path),
            Picker::Background | Picker::PluginTextImport => self.cancel_flow(),
            Picker::SaveAs => self.save_destination(ui, path, false),
            Picker::SaveCopy => self.copy_destination(path, None),
            Picker::Rename => self.rename_destination(path),
        }
    }

    pub fn save(&mut self, ui: &mut Ui<'_>) {
        if self.picker.is_some() {
            return;
        }
        if self.tab().read_only {
            self.notify(self.tr("此文档为只读", "Document is read-only"));
            self.cancel_flow();
            return;
        }
        if self.doc().path().is_none() {
            self.pick(Picker::SaveAs);
            return;
        }
        match self.doc_mut().save() {
            Ok(()) => {
                self.after_save(ui);
            }
            Err(e) => {
                self.cancel_flow();
                self.notify(e.to_string());
            }
        }
    }

    fn save_destination(&mut self, ui: &mut Ui<'_>, path: PathBuf, overwrite: bool) {
        let Some(index) = self
            .picker_tab
            .and_then(|id| self.tabs.iter().position(|t| t.id == id))
        else {
            self.cancel_flow();
            return;
        };
        self.activate(index);
        let Some(name) = path.file_name().map(|n| n.to_owned()) else {
            self.cancel_flow();
            self.notify(self.tr("请选择文件路径", "Choose a file path"));
            return;
        };
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let path = match fs::canonicalize(parent) {
            Ok(p) => p.join(name),
            Err(e) => {
                self.cancel_flow();
                self.notify(e.to_string());
                return;
            }
        };
        if self
            .tabs
            .iter()
            .enumerate()
            .any(|(i, t)| i != index && t.doc.path() == Some(path.as_path()))
        {
            self.cancel_flow();
            self.notify(self.tr(
                "目标文件已在另一个标签页打开",
                "The destination is open in another tab",
            ));
            return;
        }
        let is_current = self.doc().path() == Some(path.as_path());
        if !is_current && !overwrite {
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_file() => {
                    self.destination = path;
                    self.prompt(Modal::ConfirmSaveAs);
                    return;
                }
                Ok(_) => {
                    self.cancel_flow();
                    self.notify(
                        self.tr("目标不是常规文件", "The destination is not a regular file"),
                    );
                    return;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => {
                    self.cancel_flow();
                    self.notify(e.to_string());
                    return;
                }
            }
        }
        if is_current && self.tab().read_only {
            self.cancel_flow();
            self.notify(self.tr("此文档为只读", "Document is read-only"));
            return;
        }
        let result = if overwrite {
            self.doc_mut().save_as_overwrite(&path)
        } else {
            self.doc_mut().save_as(&path)
        };
        match result {
            Ok(()) => {
                self.remember_picker_directory(&path);
                self.after_save(ui);
            }
            Err(e) => {
                self.cancel_flow();
                self.notify(e.to_string());
            }
        }
    }

    fn safe_file_destination(&self, path: &Path) -> Result<(usize, PathBuf), String> {
        let index = self
            .picker_tab
            .and_then(|id| self.tabs.iter().position(|t| t.id == id))
            .ok_or_else(|| {
                self.tr("原标签页已关闭", "The original tab was closed")
                    .to_owned()
            })?;
        let name = path
            .file_name()
            .ok_or_else(|| self.tr("请选择文件路径", "Choose a file path").to_owned())?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let path = fs::canonicalize(parent)
            .map_err(|e| e.to_string())?
            .join(name);
        // Compare the original and current identities, not just the live
        // path: an open document may have been externally renamed. Never
        // treat a hard link to its original bytes as a different file.
        for (i, tab) in self.tabs.iter().enumerate() {
            if let Some(protected) = tab.doc.export_file_guard()
                && protected.conflicts(&path).map_err(|e| e.to_string())?
            {
                return Err(if i == index {
                    self.tr("目标与原文件相同", "The destination is the original file")
                } else {
                    self.tr(
                        "目标文件已在另一个标签页打开",
                        "The destination is open in another tab",
                    )
                }
                .to_owned());
            }
        }
        Ok((index, path))
    }

    fn copy_destination(&mut self, path: PathBuf, overwrite: Option<CopyOverwrite>) {
        let result = (|| {
            let (index, path) = self.safe_file_destination(&path)?;
            if overwrite.is_none() {
                match fs::symlink_metadata(&path) {
                    Ok(metadata) if metadata.is_file() => {
                        self.copy_overwrite =
                            Some(CopyOverwrite::inspect(&path).map_err(|e| e.to_string())?);
                        self.destination = path;
                        self.prompt(Modal::ConfirmSaveAs);
                        return Ok(false);
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Ok(_) => {
                        return Err(self
                            .tr("目标不是常规文件", "The destination is not a regular file")
                            .to_owned());
                    }
                    Err(e) => return Err(e.to_string()),
                }
            }
            self.tabs[index]
                .doc
                .save_copy(&path, overwrite.as_ref())
                .map_err(|e| e.to_string())?;
            Ok(true)
        })();
        match result {
            Ok(false) => {}
            Ok(true) => {
                self.cancel_flow();
                self.notify(self.tr("已保存副本", "Copy saved"));
            }
            Err(e) => {
                self.cancel_flow();
                self.notify(e);
            }
        }
    }

    fn rename_destination(&mut self, path: PathBuf) {
        let result = (|| {
            let (index, target) = self.safe_file_destination(&path)?;
            let previous = self.tabs[index]
                .doc
                .path()
                .map(Path::to_path_buf)
                .ok_or_else(|| {
                    self.tr("此文档尚未保存", "This document has not been saved")
                        .to_owned()
                })?;
            self.tabs[index]
                .doc
                .rename_file(&target)
                .map_err(|e| e.to_string())?;
            let tab = &mut self.tabs[index];
            tab.name = target
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            tab.syntax_rev = None;
            tab.backed_up = None;
            self.refresh_indentation(index);
            self.prefs.recent.retain(|p| p != &previous);
            self.closed.retain(|p| p != &previous);
            self.prefs.touch(&target);
            self.remember_picker_directory(&target);
            self.changed_settings = true;
            Ok::<_, String>(())
        })();
        self.cancel_flow();
        match result {
            Ok(()) => self.notify(self.tr("已重命名文件", "File renamed")),
            Err(e) => self.notify(e),
        }
    }

    pub fn confirm_overwrite(&mut self, ui: &mut Ui<'_>) {
        if self.modal != Modal::ConfirmSaveAs || self.destination.as_os_str().is_empty() {
            return;
        }
        let path = std::mem::take(&mut self.destination);
        self.modal = Modal::None;
        self.show_modal = false;
        if self.export_tools.has_overwrite() {
            self.confirm_export_overwrite(path);
        } else if let Some(overwrite) = self.copy_overwrite.take() {
            self.copy_destination(path, Some(overwrite));
        } else {
            self.save_destination(ui, path, true);
        }
    }

    fn after_save(&mut self, ui: &mut Ui<'_>) {
        self.record_plugin_save();
        self.picker_tab = None;
        self.modal = Modal::None;
        self.show_modal = false;
        let path = self.doc().path().map(Path::to_path_buf);
        if let Some(path) = path {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            self.tab_mut().name = name;
            self.tab_mut().custom_name = None;
            self.tab_mut().syntax_rev = None;
            self.refresh_indentation(self.current);
            self.prefs.touch(&path);
            self.changed_settings = true;
        }
        self.remove_snapshot(self.current);
        if self.flow != Flow::Idle {
            self.flow_targets.pop_front();
            self.continue_flow(ui);
        } else {
            self.focus_editor = true;
            self.notify(self.tr("已保存", "Saved"));
        }
    }

    pub fn begin_flow(&mut self, ui: &mut Ui<'_>, flow: Flow) {
        if flow == Flow::Idle || self.flow != Flow::Idle || self.picker.is_some() {
            return;
        }
        if flow == Flow::Close && self.close_clone_view() {
            return;
        }
        self.start_flow(ui, flow, self.flow_ids(flow), Vec::new(), false);
    }

    pub(crate) fn begin_document_selection(
        &mut self,
        ui: &mut Ui<'_>,
        pane: Option<usize>,
        ids: &[u64],
        save: bool,
    ) {
        if self.flow != Flow::Idle || self.picker.is_some() {
            return;
        }
        let wanted: BTreeSet<_> = ids.iter().copied().collect();
        let members = self.visible_document_indices(pane);
        let mut targets = VecDeque::new();
        let mut detach = Vec::new();
        for index in members {
            let tab = &self.tabs[index];
            if !wanted.contains(&tab.id) {
                continue;
            }
            if save {
                if tab.dirty() && !tab.read_only {
                    targets.push_back(tab.id);
                }
            } else if self.can_close_tab(index) {
                if let Some(side) = pane
                    && self
                        .pane_groups
                        .as_ref()
                        .is_some_and(|groups| groups[1 - side].ids.contains(&tab.id))
                {
                    detach.push((side, tab.id));
                } else {
                    targets.push_back(tab.id);
                }
            }
        }
        let flow = if save {
            Flow::SaveAll
        } else {
            Flow::CloseSelection
        };
        self.start_flow(ui, flow, targets, detach, true);
    }

    fn start_flow(
        &mut self,
        ui: &mut Ui<'_>,
        flow: Flow,
        targets: VecDeque<u64>,
        detach: Vec<(usize, u64)>,
        resume_documents: bool,
    ) {
        if targets.is_empty() && detach.is_empty() && flow != Flow::Exit {
            if resume_documents {
                self.return_to_document_manager();
            }
            return;
        }
        // An untouched, sole unnamed tab never produces a close target.
        // Real last-document exits still pass through the same dirty confirmation.
        let flow = if self.prefs.exit_on_last_tab
            && targets.len() == self.tabs.len()
            && flow != Flow::SaveAll
        {
            Flow::Exit
        } else {
            flow
        };
        self.flow_origin = Some(self.tab().id);
        self.flow_pane_active = self
            .pane_groups
            .as_ref()
            .map(|g| [g[0].active, g[1].active]);
        self.flow_split = Some((
            self.secondary.and_then(|s| self.tabs.get(s)).map(|t| t.id),
            self.right,
        ));
        self.flow_targets = targets;
        self.flow_detach = detach;
        self.flow_resume_documents = resume_documents;
        self.flow_closing = if flow == Flow::SaveAll {
            vec![]
        } else {
            self.flow_targets.iter().copied().collect()
        };
        self.flow = flow;
        self.continue_flow(ui);
    }

    fn continue_flow(&mut self, ui: &mut Ui<'_>) {
        while let Some(&id) = self.flow_targets.front() {
            let Some(idx) = self.tabs.iter().position(|t| t.id == id) else {
                self.flow_targets.pop_front();
                continue;
            };
            if !self.tabs[idx].dirty() {
                self.flow_targets.pop_front();
                continue;
            }
            self.activate(idx);
            if self.flow == Flow::SaveAll {
                if self.tab().read_only {
                    self.cancel_flow();
                    self.notify(self.tr("此文档为只读", "Document is read-only"));
                    return;
                }
                if self.doc().path().is_none() {
                    self.pick(Picker::SaveAs);
                    return;
                }
                // Iterate named saves rather than recursively nesting a frame per tab.
                if let Err(e) = self.doc_mut().save() {
                    self.cancel_flow();
                    self.notify(e.to_string());
                    return;
                }
                let path = self.doc().path().unwrap().to_path_buf();
                self.prefs.touch(&path);
                self.remove_snapshot(idx);
                self.changed_settings = true;
                self.flow_targets.pop_front();
                continue;
            }
            self.prompt(Modal::ConfirmClose);
            return;
        }
        let flow = self.flow;
        let to_close = std::mem::take(&mut self.flow_closing);
        let detach = std::mem::take(&mut self.flow_detach);
        let resume = std::mem::take(&mut self.flow_resume_documents);
        self.restore_flow_focus();
        self.flow = Flow::Idle;
        self.modal = Modal::None;
        self.show_modal = false;
        if flow == Flow::Exit {
            if self.commit_editor_exit(false) {
                ui.quit();
            }
            return;
        }
        if let Some(side) = detach.first().map(|&(side, _)| side) {
            for (view, id) in detach {
                self.detach_clone_presentation(view, id);
            }
            self.sync_pane_projection(side);
        }
        if !to_close.is_empty() {
            let old = self.current;
            let active = self.tab().id;
            let secondary = self.secondary.and_then(|i| self.tabs.get(i)).map(|t| t.id);
            let close: BTreeSet<_> = to_close.into_iter().collect();
            let preferred = close
                .contains(&active)
                .then(|| self.document_after_close(&close))
                .flatten();
            for idx in 0..self.tabs.len() {
                if close.contains(&self.tabs[idx].id) {
                    if let Some(path) = self.tabs[idx].doc.path() {
                        self.closed.retain(|p| p != path);
                        self.closed.push(path.to_path_buf());
                        if self.closed.len() > 20 {
                            self.closed.remove(0);
                        }
                    }
                    self.remove_snapshot(idx);
                }
            }
            self.tabs.retain(|t| !close.contains(&t.id));
            if self.tabs.is_empty() {
                self.pane_groups = None;
            }
            if self.tabs.is_empty() {
                self.secondary = None;
                self.right = false;
                self.new_tab();
            } else {
                self.current = self
                    .tabs
                    .iter()
                    .position(|t| t.id == active)
                    .unwrap_or_else(|| old.min(self.tabs.len() - 1));
                self.secondary = secondary
                    .and_then(|id| self.tabs.iter().position(|t| t.id == id))
                    .filter(|&i| i != self.current || self.tabs[i].clone_view.is_some());
                if self.secondary.is_none() {
                    self.right = false;
                }
            }
            self.prune_pane_groups();
            if let Some(target) = preferred {
                self.activate_switcher_target(target);
            }
            self.tab_strip.first = self.tab_strip.first.min(self.tabs.len() - 1);
            self.context_tab = self.context_tab.min(self.tabs.len() - 1);
            self.changed_settings = true;
        }
        if resume {
            self.return_to_document_manager();
        } else {
            self.focus_editor = true;
        }
    }

    pub fn answer_close(&mut self, ui: &mut Ui<'_>, save: bool) {
        if self.flow == Flow::Idle
            || self.flow == Flow::SaveAll
            || self.flow_targets.front() != Some(&self.tab().id)
        {
            return;
        }
        self.modal = Modal::None;
        self.show_modal = false;
        if save {
            self.save(ui);
        } else {
            self.flow_targets.pop_front();
            self.continue_flow(ui);
        }
    }

    pub fn cancel_flow(&mut self) {
        self.export_tools.cancel();
        self.background.pending = None;
        self.plugin_text_import.cancel();
        self.updates.cancel_install();
        self.exit_draft_failed = false;
        let reopen = match self.picker {
            Some(Picker::Program) => Modal::Run,
            Some(Picker::Background) => Modal::Background,
            Some(Picker::Plugin) => Modal::Plugins,
            Some(Picker::JsonFiles | Picker::JsonFolder | Picker::JsonSchema) => Modal::JsonTools,
            _ => Modal::None,
        };
        self.picker = None;
        self.picker_tab = None;
        self.pending_picker = false;
        self.destination.clear();
        self.copy_overwrite = None;
        self.flow_targets.clear();
        self.flow_closing.clear();
        self.flow_detach.clear();
        let resume = std::mem::take(&mut self.flow_resume_documents);
        self.flow = Flow::Idle;
        self.modal = Modal::None;
        self.show_modal = false;
        self.restore_flow_focus();
        if reopen != Modal::None {
            self.prompt(reopen);
        } else if resume {
            self.return_to_document_manager();
        } else {
            self.focus_editor = true;
        }
    }

    fn restore_flow_focus(&mut self) {
        if let Some(id) = self.flow_origin.take()
            && let Some(idx) = self.tabs.iter().position(|t| t.id == id)
        {
            self.current = idx;
        }
        let saved_pane_active = self.flow_pane_active.take();
        if let Some((secondary, right)) = self.flow_split.take() {
            self.secondary = secondary.and_then(|id| self.tabs.iter().position(|t| t.id == id));
            self.right = self.secondary.is_some() && right;
        }
        if let (Some(saved), Some(groups)) = (saved_pane_active, &mut self.pane_groups) {
            for (side, active) in saved.into_iter().enumerate() {
                groups[side].active = active;
            }
            self.sync_pane_projection(usize::from(self.right));
        }
    }

    pub fn revert(&mut self, encoding: Option<Encoding>) {
        let Some(path) = self.doc().path().map(Path::to_path_buf) else {
            self.notify(self.tr("此文档尚未保存", "This document has not been saved"));
            return;
        };
        let encoding = encoding.unwrap_or_else(|| self.doc().encoding());
        match Document::open_with_encoding(&path, encoding) {
            Ok(mut doc) => {
                if let Err(error) = doc.continue_reloaded_revision(self.doc()) {
                    self.notify(error.to_string());
                    return;
                }
                let line = self.doc().line_index(self.doc().cursor());
                let cursor = self.doc().cursor();
                if doc.set_selection(cursor, cursor).is_err() {
                    doc.jump(line, 0, false);
                }
                for &line in self.doc().bookmarks() {
                    doc.toggle_bookmark(line);
                }
                let tab = self.tab_mut();
                tab.doc = doc;
                tab.syntax_rev = None;
                tab.folded.clear();
                tab.view.invalidate();
                tab.reveal();
                self.clear_reloaded_view_state(self.current);
                self.refresh_indentation(self.current);
                self.remove_snapshot(self.current);
                self.changed_settings = true;
                self.notify(self.tr("已从磁盘重新载入", "Reloaded from disk"));
            }
            Err(e) => self.notify(e.to_string()),
        }
    }

    /// Reload the existing buffer in place without changing its document ID,
    /// either group's membership, focus, or the scroll of a sibling view.
    pub(crate) fn reload_observed(&mut self, index: usize, mut doc: Document, tail: bool) {
        if let Err(error) = doc.continue_reloaded_revision(&self.tabs[index].doc) {
            self.notify(error.to_string());
            return;
        }
        let tab = &mut self.tabs[index];
        let caret = if tail {
            doc.text().len()
        } else {
            doc.view_position(tab.doc.cursor())
        };
        let anchor = if tail {
            caret
        } else {
            doc.view_position(tab.doc.anchor())
        };
        let _ = doc.set_selection(anchor, caret);
        for &line in tab.doc.bookmarks() {
            if line < doc.line_count() {
                doc.toggle_bookmark(line);
            }
        }
        if let Some(clone) = &mut tab.clone_view {
            clone.caret.0 = doc.view_position(clone.caret.0);
            clone.caret.1 = doc.view_position(clone.caret.1);
            clone.caret.2 = None;
            clone.folded.clear();
            clone.multi.clear();
            clone.view.invalidate();
            clone.view.reveal = false;
        }
        tab.doc = doc;
        tab.folded.clear();
        tab.multi.clear();
        tab.syntax_rev = None;
        tab.view.invalidate();
        tab.view.reveal = tail;
        self.clear_reloaded_view_state(index);
        self.refresh_indentation(index);
        self.remove_snapshot(index);
        self.changed_settings = true;
        self.notify(self.tr("已从磁盘重新载入", "Reloaded from disk"));
    }

    fn clear_reloaded_view_state(&mut self, index: usize) {
        let id = self.tabs[index].id;
        if index == self.current {
            self.completion = None;
        }
        if self
            .search
            .marked_tab
            .is_some_and(|(marked, _)| marked == id)
        {
            self.search.marked.clear();
            self.search.marked_tab = None;
        }
        if self
            .search
            .selection_scope
            .as_ref()
            .is_some_and(|scope| scope.id == id)
        {
            self.search.selection_scope = None;
        }
    }

    fn remove_snapshot(&mut self, index: usize) {
        let Some(path) = self.tabs[index].snapshot.clone() else {
            return;
        };
        if path.parent() != Some(self.dir.join("recovery").as_path()) {
            return;
        }
        match fs::remove_file(&path) {
            Ok(()) => {
                self.tabs[index].snapshot = None;
                self.tabs[index].lease = None;
                let _ = fs::remove_file(path.with_extension("lock"));
                self.tabs[index].backed_up = None;
                self.tabs[index].exit_draft_snapshot = false;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.tabs[index].snapshot = None;
                self.tabs[index].lease = None;
                let _ = fs::remove_file(path.with_extension("lock"));
                self.tabs[index].backed_up = None;
                self.tabs[index].exit_draft_snapshot = false;
            }
            Err(e) => self.notify(format!(
                "{}: {e}",
                self.tr("无法删除草稿备份", "Could not remove draft backup")
            )),
        }
    }
}

fn persist_tab_draft(tab: &mut crate::app::Tab, dest: PathBuf, on_exit: bool) -> io::Result<()> {
    if tab.doc.text().len() > MAX_BACKUP {
        return Err(io::Error::other("Draft is too large for recovery"));
    }
    let backup = Backup {
        on_exit: on_exit || tab.exit_draft_snapshot,
        disk_fingerprint: tab.doc.disk_fingerprint(),
        language: tab.language.clone(),
        name: tab.name.clone(),
        custom_name: tab.custom_name.clone(),
        text: tab.doc.text().to_owned(),
        cursor: tab.doc.cursor(),
        encoding: tab.doc.encoding().label().into(),
        eol: tab.doc.eol().as_str().into(),
        path: tab
            .doc
            .path()
            .or(tab.doc.recovery_source())
            .map(Path::to_path_buf),
        marks: tab.doc.bookmarks().iter().copied().collect(),
    };
    let data = serde_json::to_vec(&backup)?;
    if data.len() > MAX_BACKUP {
        return Err(io::Error::other("Serialized draft exceeds 64 MiB"));
    }
    let new_lease = if tab.lease.is_none() {
        Some(persistence::lease(&dest)?)
    } else {
        None
    };
    persistence::write(&dest, &data)?;
    if let Some(lease) = new_lease {
        tab.lease = Some(lease);
    }
    tab.snapshot = Some(dest);
    tab.backed_up = Some(tab.doc.revision());
    tab.exit_draft_snapshot = backup.on_exit;
    Ok(())
}

fn private_recovery_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(io::Error::other("Not a private recovery directory"));
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn recovery_directory_and_snapshot_are_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let backup_dir = dir.path().join("data/recovery");
        private_recovery_dir(&backup_dir).unwrap();
        assert_eq!(
            fs::metadata(&backup_dir).unwrap().permissions().mode() & 0o077,
            0
        );
        let backup = backup_dir.join("test.json");
        persistence::write(&backup, b"private").unwrap();
        assert_eq!(
            fs::metadata(&backup).unwrap().permissions().mode() & 0o077,
            0
        );
    }

    #[test]
    fn recovery_refuses_symlinked_destination() {
        let dir = tempfile::tempdir().unwrap();
        let recovery = dir.path().join("recovery");
        symlink(dir.path(), &recovery).unwrap();
        assert!(private_recovery_dir(&recovery).is_err());
    }
}
