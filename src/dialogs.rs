//! Modal UI. Host actions are dispatched only after an explicit button click.
use std::path::PathBuf;

use cpui::{IconName, Ui};
use notepadcp_core::{Encoding, Eol, encode};
use notepadcp_platform::ProjectLink;
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    app::{Editor, Modal},
    editing::Edit,
    files::Picker,
};

const DIALOG: &str = "notepadcp.active-dialog";

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_PROJECT_LINK: std::cell::Cell<Option<ProjectLink>> = const { std::cell::Cell::new(None) };
}

#[derive(Default)]
enum Action {
    #[default]
    Wait,
    Cancel,
    Accept,
    Discard,
    Program,
    ChooseBackground,
    Install,
    Update(crate::updates::Action),
    ProjectLink(ProjectLink),
    Review(notepadcp_plugins::PluginInfo),
    Uninstall(String),
    Language(Option<String>),
    UserLanguage(crate::user_languages::Choice),
    ManageUserLanguages,
    Documents(crate::open_documents::ManagerAction),
}

fn footer(ui: &mut Ui<'_>, cancel: &str, accept: &str, enabled: bool, dangerous: bool) -> Action {
    ui.separator();
    ui.row().w_fill().justify_end().gap(8).children(|ui| {
        if ui.button(cancel).outline().small().clicked() {
            return Action::Cancel;
        }
        let button = ui.button(accept).small().disabled(!enabled);
        if (if dangerous {
            button.danger()
        } else {
            button.primary()
        })
        .clicked()
        {
            return Action::Accept;
        }
        Action::Wait
    })
}

fn dismiss_button(ui: &mut Ui<'_>, label: &str) -> Action {
    ui.separator();
    ui.row().w_fill().justify_end().children(|ui| {
        if ui.button(label).primary().small().clicked() {
            Action::Cancel
        } else {
            Action::Wait
        }
    })
}

fn stat(ui: &mut Ui<'_>, label: &str, value: impl std::fmt::Display) {
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(8)
        .children(|ui| {
            ui.text(label).muted();
            ui.text(value).font_medium().truncate();
        });
}

fn trim_caption(value: &str) -> String {
    if value.chars().count() <= 52 {
        return value.to_owned();
    }
    let tail = value.chars().rev().take(50).collect::<Vec<_>>();
    format!("…{}", tail.into_iter().rev().collect::<String>())
}

fn goto_value(input: &str) -> Option<(usize, usize)> {
    let (line, col) = input.split_once(':').unwrap_or((input, "1"));
    let line = line.trim().parse::<usize>().ok()?;
    let col = col.trim().parse::<usize>().ok()?;
    Some((line.checked_sub(1)?, col.checked_sub(1)?))
}

fn modal_title(english: bool, mode: Modal) -> &'static str {
    let (zh, en) = match mode {
        Modal::None => ("", ""),
        Modal::Column => ("列编辑器", "Column Editor"),
        Modal::ConfirmClose => ("保存修改？", "Save changes?"),
        Modal::UntitledName => ("重命名标签", "Rename Tab"),
        Modal::OpenDocuments => ("已打开的文档", "Open Documents"),
        Modal::ConfirmReplaceOpen => ("替换已打开的文档？", "Replace in open documents?"),
        Modal::PluginReplacePreview => ("预览插件替换", "Preview plugin replacement"),
        Modal::PluginEditPreview => ("预览插件范围编辑", "Preview plugin range edits"),
        Modal::PluginClipboardPreview => ("预览插件剪贴板内容", "Preview plugin clipboard text"),
        Modal::ConfirmSaveAs => ("覆盖文件？", "Replace existing file?"),
        Modal::ConfirmRevert => ("重新载入文件？", "Reload from disk?"),
        Modal::ConfirmExternalReload => ("磁盘文件已变化", "File changed on disk"),
        Modal::SessionPlan => ("文件会话", "File Session"),
        Modal::ConfirmPlugin => ("卸载插件？", "Uninstall plugin?"),
        Modal::ReviewPlugin => ("审核插件", "Review plugin"),
        Modal::Settings => ("首选项", "Preferences"),
        Modal::JsonTools => ("JSON 工具", "JSON Tools"),
        Modal::Background => ("编辑区背景图", "Editor background image"),
        Modal::ConverterTools => ("转换工具", "Conversion Tools"),
        Modal::Plugins => ("插件管理", "Plugin Manager"),
        Modal::About => ("关于 NotepadCP", "About NotepadCP"),
        Modal::ConfirmUpdate => ("安装更新？", "Install update?"),
        Modal::Run => ("运行程序", "Run program"),
        Modal::Print => ("打印", "Print"),
        Modal::SaveMacro => ("保存录制的宏", "Save recorded macro"),
        Modal::RepeatMacro => ("多次运行宏", "Run macro multiple times"),
        Modal::Summary => ("文档摘要", "Document summary"),
        Modal::Statistics => ("文档统计", "Document statistics"),
        Modal::Shortcuts => ("快捷键管理", "Shortcut Mapper"),
        Modal::Path => ("输入路径", "Enter a path"),
        Modal::GoTo => ("转到行和列", "Go to line and column"),
        Modal::ChooseLanguage => ("语言模式", "Language mode"),
        Modal::UserLanguages => ("自定义语言", "User Defined Language"),
        Modal::EditUserLanguage => ("编辑自定义语言", "Edit User Defined Language"),
        Modal::RemoveUserLanguage => ("删除自定义语言？", "Delete User Defined Language?"),
        Modal::ChooseEncoding => ("转换编码", "Convert encoding"),
        Modal::ChooseEol => ("转换换行符", "Convert line endings"),
    };
    if english { en } else { zh }
}

impl Editor {
    pub fn dialogs(&mut self, ui: &mut Ui<'_>) {
        let mode = self.modal;
        if mode != Modal::PluginClipboardPreview || !self.plugin_clipboard_valid() {
            self.clear_plugin_clipboard_preview();
        }
        if mode != Modal::PluginEditPreview || !self.plugin_edit_valid() {
            self.plugin_edit = None;
        }
        if mode != Modal::PluginReplacePreview {
            self.plugin_replace = None;
        }
        if mode == Modal::None {
            if ui.is_dialog_open(DIALOG) {
                ui.close_dialog(DIALOG);
            }
            return;
        }
        if std::mem::take(&mut self.show_modal) {
            self.dialog_encoding = self.doc().encoding();
            self.dialog_eol = self.doc().eol();
            if matches!(mode, Modal::Run | Modal::Print | Modal::ChooseEncoding) {
                self.message.clear();
            }
            if mode == Modal::Print {
                self.print_selection =
                    self.prefs.print_selection_default && !self.doc().selection().is_empty();
            }
            ui.open_dialog(DIALOG);
        }
        let english = self.prefs.english;
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let cancel = self.tr("取消", "Cancel");
        let done = self.tr("完成", "Done");
        let mut encoding = self.dialog_encoding;
        let mut eol = self.dialog_eol;
        let gap = if mode == Modal::About && ui.window_size().1 < 450. {
            4
        } else {
            9
        };
        let wide_udl = matches!(
            mode,
            Modal::UserLanguages
                | Modal::EditUserLanguage
                | Modal::Plugins
                | Modal::ReviewPlugin
                | Modal::JsonTools
                | Modal::ConverterTools
                | Modal::PluginEditPreview
                | Modal::PluginReplacePreview
                | Modal::PluginClipboardPreview
        );
        let dialog_width = (ui.window_size().0 - 48.).clamp(250., 660.);
        let dialog = if mode == Modal::About {
            ui.dialog(DIALOG).aria_label(modal_title(english, mode))
        } else {
            ui.dialog(DIALOG).title(modal_title(english, mode))
        };
        let dialog = if wide_udl {
            dialog.w(dialog_width)
        } else {
            dialog
        };
        let result = dialog.children(|ui| {
            ui.column().gap(gap).w_fill().children(|ui| match mode {
                Modal::None => Action::Wait,
                Modal::PluginClipboardPreview => {
                    if self.plugin_clipboard.is_none(){
                        ui.text(tr("选区、文档或授权已变化；请重新调用插件。未请求写入剪贴板。","Selection, document or approval changed; invoke the plugin again. No clipboard write requested.")).w_fill();
                        return dismiss_button(ui,cancel);
                    }
                    self.plugin_clipboard_preview(ui);
                    footer(ui,cancel,tr("复制到系统剪贴板","Copy to system clipboard"),self.plugin_clipboard_valid(),false)
                }
                Modal::PluginEditPreview => {
                    if self.plugin_edit.is_none(){
                        ui.text(tr("文档或授权已变化，未修改。","Document or approval changed. Nothing modified."));
                        return dismiss_button(ui,cancel);
                    }
                    self.plugin_edit_preview(ui);
                    footer(ui,cancel,tr("应用", "Apply"),self.plugin_edit_valid(),true)
                }
                Modal::PluginReplacePreview => {
                    if self.plugin_replace.is_none(){return Action::Cancel;}
                    self.plugin_replace_preview(ui);
                    footer(ui,cancel,tr("应用", "Apply"),self.plugin_replace_valid(),true)
                }
                Modal::ConfirmReplaceOpen => {
                    let Some(plan) = &self.pending_replace_open else { return Action::Cancel; };
                    ui.text(if english {
                        format!("{} matches in {} open documents · {} read-only documents skipped", plan.matches, plan.document_count(), plan.skipped_read_only)
                    } else {
                        format!("{} 个已打开文档中的 {} 处匹配 · 跳过 {} 个只读文档", plan.document_count(), plan.matches, plan.skipped_read_only)
                    }).font_semibold();
                    ui.text(tr("仅替换已打开的可写文档，不会保存文件。每个文档可单独撤销。", "Only writable open documents are changed. Nothing is saved to disk. Undo is available in each document.")).muted();
                    footer(ui, cancel, tr("确认全部替换", "Confirm Replace All"), true, true)
                }
                Modal::ConfirmClose => {
                    ui.text(trim_caption(&self.visible_tab_caption(self.current))).font_semibold().truncate().w_fill();
                    if self.flow == crate::files::Flow::Exit && self.exit_draft_failed {
                        ui.text(tr(
                            "无法保留所有草稿。请保存修改，或取消退出后重试。",
                            "Not all drafts could be kept. Save your changes, or cancel and try again.",
                        )).muted();
                    }
                    ui.text(tr("关闭前是否保存？不保存将丢失未保存的修改。", "Save before closing? Discarding loses unsaved changes.")).muted();
                    ui.separator();
                    ui.row().w_fill().justify_end().gap(7).children(|ui| {
                        if ui.button(cancel).outline().small().clicked() { return Action::Cancel; }
                        if ui.button(tr("不保存", "Discard")).danger().small().clicked() { return Action::Discard; }
                        if ui.button(tr("保存", "Save")).primary().small().clicked() { return Action::Accept; }
                        Action::Wait
                    })
                }
                Modal::ConfirmSaveAs => {
                    ui.text(trim_caption(&self.destination.display().to_string())).font_semibold().truncate().w_fill();
                    ui.text(tr("目标已存在。覆盖后，原文件内容将被替换。", "The destination already exists. Replacing it overwrites its contents.")).muted();
                    footer(ui, cancel, tr("覆盖文件", "Replace file"), true, true)
                }
                Modal::ConfirmExternalReload => {
                    let Some(notice) = &self.file_watch.notice else { return Action::Cancel; };
                    ui.text(trim_caption(&crate::appearance_io::display_path(notice.path()))).font_semibold().truncate().w_fill();
                    if notice.dirty() {
                        ui.text(tr("重新载入会丢弃此文档未保存的修改。", "Reloading discards this document's unsaved edits.")).muted();
                    } else {
                        ui.text(tr("磁盘上的版本已变化。是否重新载入？", "The version on disk changed. Reload it now?")).muted();
                    }
                    let reload = if notice.dirty() { tr("丢弃修改并重新载入", "Discard Edits and Reload") } else { tr("重新载入", "Reload") };
                    footer(ui, tr("保留编辑器版本", "Keep Editor Version"), reload, true, notice.dirty())
                }
                Modal::ConfirmRevert => {
                    ui.text(trim_caption(&self.visible_tab_caption(self.current))).font_semibold().truncate().w_fill();
                    ui.text(tr("重新读取磁盘版本，并丢弃当前未保存的修改。", "Reload the disk version and lose unsaved changes in this tab.")).muted();
                    footer(ui, cancel, tr("重新载入", "Reload"), true, true)
                }
                Modal::ReviewPlugin => {
                    let Some(review)=&self.plugin_review else{return Action::Cancel;};
                    let info=review.info();
                    let height=(ui.window_size().1-160.).clamp(125.,510.);
                    ui.scroll().w_fill().h(height).scrollbar_gutter().children(|ui| {
                    ui.text(&info.name).font_semibold().truncate().w_fill();
                    stat(ui,tr("插件 ID","Plugin ID"),&info.id);
                    if info.permissions.contains("editor_background") {ui.text(tr("只在编辑区显示你手动选择的本地图片，插件不能读取图片、路径或文档。","Displays a manually chosen local image behind the editor. The plugin receives no pixels, path or document content.")).text_sm().w_fill();}
                    stat(ui,tr("插件版本","Plugin version"),&info.version);
                    if let Some(old)=review.previous_info(){
                        ui.text(format!("{}: {} → {}",tr("替换版本","Replace version"),old.version,info.version)).font_semibold().w_fill();
                        let verified=|p:&notepadcp_plugins::PluginInfo| crate::marketplace::Row{
                            installed:Some(p.clone()),entry:self.market.catalog.as_ref().and_then(|c|c.plugins.iter().find(|e|e.id==p.id)).cloned()
                        }.verified_publisher();
                        for (label,p) in [(tr("原版本","Previous manifest"),old),(tr("新版本","New manifest"),info)]{
                            ui.row().w_fill().gap(5).children(|ui|{
                                if verified(p){ui.icon(IconName::ShieldCheck).size(15.);}
                                ui.text(format!("{label}: {}",if verified(p){tr("已核验的确切字节","Exact verified bytes")}else{tr("未核验发布者","Publisher not verified")})).font_medium().w_fill();
                            });
                            ui.text(format!("SHA-256: {}",p.sha256)).mono().text_sm().w_fill().tooltip(&p.sha256);
                        }
                        let added=info.permissions.difference(&old.permissions).cloned().collect::<Vec<_>>().join(", ");
                        let removed=old.permissions.difference(&info.permissions).cloned().collect::<Vec<_>>().join(", ");
                        ui.text(format!("{}: {}",tr("新增权限","Added permissions"),if added.is_empty(){tr("无","None")}else{&added})).text_sm().w_fill();
                        ui.text(format!("{}: {}",tr("移除权限","Removed permissions"),if removed.is_empty(){tr("无","None")}else{&removed})).text_sm().w_fill();
                        ui.text(tr("确认后才替换现有清单。取消或失败保留原版本。新清单按确切字节重新审核。","Only confirmation replaces the installed manifest. Cancellation or failure keeps the old version. The new exact bytes are reviewed independently.")).font_semibold().w_fill();
                    }else if review.installing(){
                        ui.text(format!("SHA-256: {}",info.sha256)).mono().text_sm().w_fill().tooltip(&info.sha256);
                    }
                    if let Some(path)=review.local_path(){
                        ui.text(tr("来源：你选择的本地 JSON 清单","Source: locally selected JSON manifest")).text_sm().font_medium().w_fill();
                        ui.text(path.display().to_string()).text_sm().w_fill().tooltip(path.display().to_string());
                    }
                    if let Some(entry)=review.market(){
                        stat(ui,tr("发布者","Publisher"),&entry.owner);
                        stat(ui,tr("许可证","License"),&entry.license);
                        ui.text(tr("来源：NotepadCP 审核索引","Source: NotepadCP reviewed registry")).text_sm().muted();

                        if review.updating(){ui.text(tr("更新将替换现有清单；失败保留原版本。","This replaces the current manifest; failure retains the existing version.")).text_sm().muted();}
                    }
                    let roles=info.permissions.iter().map(|p|match p.as_str(){
                        "themes"=>tr("主题配色","Theme palettes"),
                        "syntax"=>tr("词法高亮","Syntax highlighting"),
                        "commands"=>tr("显式调用的选区命令","Explicit selection commands"),
                        "events"=>tr("需另行同意的事件计数","Event counts (separate consent)"),
                        "document_replace"=>tr("预览确认的当前文档替换","Preview-confirmed active document replacement"),
                        "document_search"=>tr("当前文档有界查找与选区","Bounded active document search and selection"),
                        "document_context"=>tr("当前文档只读上下文","Read-only active document context"),
                        "panels"=>tr("宿主渲染的停靠面板","Host-rendered docked panels"),
                        "panel_state"=>tr("当前面板字段只读快照","Read-only current panel fields"),
                        "file_import"=>tr("主动选择 UTF-8 文本","Explicit native-picked UTF-8 text"),
                        "file_export"=>tr("主动另存 UTF-8 文本","Explicit UTF-8 text export"),
                        "clipboard_write"=>tr("预览确认后写入系统剪贴板","Preview-confirmed system clipboard write"),
                        "editor_background"=>tr("编辑区背景图","Editor background image"),
                        "plugin_settings"=>tr("本插件的本地配置","This plugin's local settings"),
                        _=>tr("不支持的能力","Unsupported"),
                    }).collect::<Vec<_>>().join(" · ");
                    stat(ui,tr("能力","Capabilities"),roles);
                    if info.command_count>0 {stat(ui,tr("命令","Commands"),info.command_count);}
                    if info.exports_document {ui.text(tr("新文档命令按清单声明的输入范围读取；结果打开独立未保存标签，不修改原文档。","New-document commands use their declared input scope. Results open in a new unsaved tab; the original is unchanged.")).text_sm().muted();}
                    if info.permissions.contains("document_replace") {
                        ui.text(tr("仅主动调用时预览当前文档固定文字替换；必须另行点击应用，最多 256 KiB 范围、2048 处匹配、1 MiB 输出；不会保存文件。","Explicit invocation previews fixed literal replacement in the current document. Apply must be clicked separately; max 256 KiB scope, 2048 matches and 1 MiB output. Never saves files.")).text_sm().muted();
                    }
                    if info.permissions.contains("document_search") {
                        ui.text(tr("仅主动调用时在当前文档或声明选区中查找，最多 256 KiB、2048 个匹配；只改变选区，不编辑正文。","Only explicit invocation searches the active document or declared selection, at most 256 KiB and 2048 matches. Changes selections only, never edits content.")).text_sm().muted();
                    }
                    if info.permissions.contains("document_context") {
                        ui.text(tr("仅主动调用时提供清单声明的当前行、选区或全文（最多 256 KiB），或不含文件名/路径/正文的文档元数据。结果只显示状态或新标签。","Explicit invocation alone supplies the declared current line, selection or document (up to 256 KiB), or metadata without filename, path or contents. Results appear only in status or a new tab.")).text_sm().muted();
                    }
                    if info.permissions.contains("panels") {
                        ui.text(tr("面板显示宿主控件、静态内容及显式命令按钮，不会自动执行、读取文档或打开网页。","Panels show host-owned controls, static content and explicit command buttons; they do not execute, read documents or open web pages automatically.")).text_sm().muted();
                    }
                    if info.permissions.contains("panel_state") {
                        ui.text(tr("面板字段仅保存在当前会话；只有点击所属面板的命令按钮才提供该字段的 JSON 快照。结果只显示状态或新标签，不提供文档内容、文件或剪贴板访问。","Panel fields exist only in the active panel session. Clicking its command button supplies a JSON snapshot of its fields only. Output is status or a new tab; no document contents, file or clipboard access.")).text_sm().muted();
                    }
                    if info.permissions.contains("file_import") {
                        ui.text(tr("仅主动执行并通过系统打开对话框选择单个本地 UTF-8 .txt（最多 256 KiB）时，内容才交给此本地插件转换。不会提供路径，不保存、不上传、不修改原文档。","Only after explicit invocation and selecting one local UTF-8 .txt in the native open dialog (up to 256 KiB) are its contents supplied to this local plugin. No path disclosure, save, upload, or source modification.")).text_sm().muted();
                    }
                    if info.permissions.contains("clipboard_write") {
                        ui.text(tr("仅主动调用一个非空连续选区（最多 256 KiB），结果最多 1 MiB，另行预览并确认才请求复制。插件不能读取或监听剪贴板；系统剪贴板历史可能跨设备同步。","Explicit invocation transforms one nonempty selection (up to 256 KiB); result up to 1 MiB, with separate preview and confirmation before copying. Plugin cannot read or monitor the clipboard; system clipboard history may sync across devices.")).text_sm().muted();
                    }
                    if info.permissions.contains("file_export") {
                        ui.text(tr("仅主动执行时转换一个明确选区（最多 256 KiB），另存新 .txt 文件（最多 1 MiB）。由系统保存对话框选路径，不允许覆盖；插件不能读取文件或获知保存路径。","Explicit invocation converts one selected range (up to 256 KiB) and saves a new .txt file (up to 1 MiB) through the system picker. Never overwrites. The plugin cannot read files or learn the destination.")).text_sm().muted();
                    }
                    if info.permissions.contains("plugin_settings") {
                        ui.text(tr("设置仅含布尔值、有限枚举和小整数，由你在插件管理中修改或重置。只有主动调用声明设置输入的命令时，才提供本插件设置的 JSON；不含正文、路径或其他插件设置，不会自动运行。","Settings are booleans, bounded enums and small integers you edit or reset in Plugins Admin. Only an explicit settings-input command receives its own settings JSON; no document text, path or other plugin settings, and no automatic execution.")).text_sm().muted();
                    }
                    if info.executes_wasm {
                        ui.text(tr("仅当你主动调用命令时，隔离的 WebAssembly 才会收到该命令声明的输入。它不能直接访问文件、网络或进程，也不会自动执行。","Only explicit invocation sends the command’s declared input to isolated WebAssembly. No direct file, network, or process access; never runs automatically.")).muted().text_sm();
                    }else{
                        ui.text(tr("这是数据清单，不包含可执行插件代码。","This is a data manifest and includes no executable plugin code.")).muted().text_sm();
                    }
                    if info.requires_approval() {ui.text(format!("BLAKE3  {}",info.fingerprint)).mono().text_sm().truncate().w_fill();}
                    });
                    let accept=if review.local_path().is_some() && review.updating(){
                        use notepadcp_plugins::ReplacementKind::*;
                        match review.replacement_kind(){
                            Some(Upgrade)=>tr("升级并替换","Upgrade & replace"),
                            Some(Downgrade)=>tr("确认降级","Confirm downgrade"),
                            Some(SameVersion)=>tr("替换相同版本","Replace same version"),
                            _=>tr("审核并替换","Replace (review)"),
                        }
                    }else if review.updating(){tr("允许并更新","Approve and update")}else if review.installing(){tr("允许并安装","Approve and install")}else{tr("允许并启用","Approve and enable")};
                    footer(ui,cancel,accept,true,matches!(review.replacement_kind(),Some(notepadcp_plugins::ReplacementKind::Downgrade)))
                }
                Modal::ConfirmPlugin => {
                    ui.text(&self.plugin_remove).mono().truncate().w_fill();
                    ui.text(tr("只移除这个已安装的清单。文档不会被改动。", "Only this installed manifest is removed; documents are not modified.")).muted();
                    footer(ui, cancel, tr("卸载", "Uninstall"), true, true)
                }
                Modal::SessionPlan => {
                    let Some((session,destination))=&self.pending_session else {return Action::Cancel};
                    let count=session.files.len();
                    let saving=destination.is_some();
                    let action=if saving{tr("保存会话","Save Session")}else{tr("载入会话","Load Session")};
                    ui.text(format!("{action} · {count}")).font_semibold();
                    if let Some(path)=destination {
                        ui.text(path.display().to_string()).mono().truncate().w_fill();
                        ui.text(tr("保存本地文件路径和编辑位置，不包含未保存的文字。", "Saves local paths and positions, not unsaved text.")).muted();
                        if path.exists(){ui.text(tr("将覆盖已有会话文件。","Replaces the existing session file.")).font_semibold();}
                    } else {
                        ui.text(tr("只打开来自可信来源的会话。当前标签不会被替换。", "Load trusted sessions only. Current tabs stay open.")).muted();
                        if let Some(skipped)=session.legacy_skipped {
                            ui.text(tr("Notepad++ 会话只会打开已保存的本地文件，不读取自动备份或网络路径。", "Notepad++ sessions open saved local files only. Backups and network paths aren't read.")).muted().text_sm();
                            if skipped != 0 {
                                ui.text(format!("{} {skipped}",tr("已跳过不支持的条目：", "Unsupported entries skipped:"))).muted().text_sm();
                            }
                        }
                    }
                    let height=(ui.window_size().1 - 260.).clamp(90.,300.);
                    ui.scroll().w_fill().h(height).scrollbar_gutter().children(|ui| {
                        for file in &session.files {
                            ui.text(file.path.display().to_string()).mono().w_fill().text_sm();
                        }
                    });
                    footer(ui,cancel,action,count>0,false)
                }
                Modal::Path => {
                    ui.text(tr("系统选择器不可用时，可直接输入文件或文件夹的完整路径。", "Enter the full path if the system picker is unavailable.")).muted();
                    ui.text_input(&mut self.path_field).autofocus().w_fill();
                    footer(ui, cancel, tr("继续", "Continue"), !self.path_field.trim().is_empty(), false)
                }
                Modal::Column => {
                    let n=crate::column::Column::range(self.doc()).len();
                    ui.text(if english {format!("Insert at the current column on {n} lines")} else {format!("在当前列插入，共 {n} 行")}).muted();
                    ui.row().items_center().gap(8).w_fill().children(|ui| {
                        ui.text(tr("插入内容", "Insert"));
                        ui.select(&mut self.column.number,&[(false,tr("文本","Text")),(true,tr("数字序列","Number sequence"))]);
                    });
                    if self.column.number {
                        ui.row().items_center().gap(8).w_fill().children(|ui| {
                            ui.text(tr("起始", "Start"));
                            ui.text_input(&mut self.column.start).w(85);
                            ui.text(tr("步长", "Step"));
                            ui.text_input(&mut self.column.step).w(68);
                            ui.text(tr("重复", "Repeat"));
                            ui.text_input(&mut self.column.repeat).w(66);
                        });
                        ui.row().items_center().gap(12).w_fill().children(|ui| {
                            ui.select(&mut self.column.base,&[(10,tr("十进制","Decimal")),(16,tr("十六进制","Hexadecimal")),(8,tr("八进制","Octal")),(2,tr("二进制","Binary"))]);
                            ui.checkbox(&mut self.column.pad,tr("前导零","Leading zeros"));
                        });
                    } else {
                        ui.text_input(&mut self.column.text).autofocus().w_fill().placeholder(tr("要插入的文本","Text to insert"));
                    }
                    ui.text(tr("未选择行时，从光标所在行插入到文档末尾。","With no selection, continues from the caret to the last line.")).muted().text_sm();
                    footer(ui,cancel,tr("确定","OK"),!self.tab().read_only && self.column.valid(self.doc()),false)
                }
                Modal::UntitledName => {
                    ui.text(tr("只修改标签名，不会保存或重命名磁盘文件。", "Changes the label only, without saving or renaming a file.")).muted().text_sm();
                    ui.text_input(&mut self.untitled_name_input)
                        .w_fill()
                        .max_length(384)
                        .aria_label(tr("标签名", "Tab name"))
                        .placeholder(tr("留空则使用默认名称", "Leave blank to use the default name"));
                    footer(ui, cancel, tr("应用", "Apply"), true, false)
                }
                Modal::OpenDocuments => self.document_manager_view(ui).map_or(Action::Wait, Action::Documents),
                Modal::Settings => Action::Wait,
                Modal::JsonTools => {self.render_json_tools(ui); Action::Wait},
                Modal::Background => {if self.background_controls(ui) {Action::ChooseBackground} else {dismiss_button(ui,done)}},
                Modal::ConverterTools => {self.render_converter_tools(ui); dismiss_button(ui, done)},
                Modal::Plugins => self.plugins_dialog(ui, done),
                Modal::About => {
                    // Keep the close button outside the scrolling details. Windows can
                    // add a taller updater panel, and fonts in either locale can wrap.
                    let details_height = (ui.window_size().1 - 136.).max(96.);
                    let detail_action = ui.scroll().w_fill().max_h(details_height)
                        .scrollbar(cpui::Scrollbar::Auto).scrollbar_gutter().children(|ui| {
                            ui.column().w_fill().gap(gap).children(|ui| {
                                ui.row().w_fill().items_center().gap(12).children(|ui| {
                                    ui.image(&crate::APP_ICON).size(44, 44).alt(tr("NotepadCP 图标", "NotepadCP icon"));
                                    ui.column().w_fill().gap(3).children(|ui| {
                                        ui.heading("NotepadCP");
                                        ui.text(format!("{}  ·  {}", env!("CARGO_PKG_VERSION"), tr("原生文本编辑器", "Native text editor"))).muted();
                                    });
                                });
                                ui.separator();
                                ui.text(tr("MIT 许可", "MIT License"));
                                ui.text(tr("基于 Rust 与 CPUI 0.3.0。CPUI 以 Apache-2.0 许可分发。", "Built with Rust and CPUI 0.3.0 (Apache-2.0).")).muted();
                                ui.text(tr("许可见 LICENSE；第三方声明见 licenses/THIRD-PARTY-NOTICES.txt。", "See LICENSE and licenses/THIRD-PARTY-NOTICES.txt.")).muted();
                                if !self.message.is_empty() { ui.text(&self.message).muted().text_sm().line_clamp(2); }
                                if let Some(link) = self.project_links(ui) {
                                    Action::ProjectLink(link)
                                } else {
                                    self.update_panel(ui).map_or(Action::Wait, Action::Update)
                                }
                            })
                        });
                    let close = dismiss_button(ui, done);
                    if matches!(detail_action, Action::Wait) { close } else { detail_action }
                }
                Modal::ConfirmUpdate => {
                    ui.text(tr("退出前会逐个询问是否保存未保存的文档。确认后打开安装程序，不会自动重启编辑器。", "You'll be asked to save unsaved documents before closing. Setup opens after confirmation, and the editor won't restart automatically.")).muted();
                    footer(ui, cancel, tr("安装并退出", "Install and Quit"), self.update_install_confirmable(), false)
                }
                Modal::Run => {
                    ui.text(tr("可执行文件（绝对路径）", "Executable (absolute path)")).font_semibold();
                    let browse = ui.row().gap(6).w_fill().children(|ui| {
                        ui.text_input(&mut self.program).w_fill();
                        ui.button(tr("浏览", "Browse")).outline().small().clicked()
                    });
                    ui.text(tr("参数（可选）", "Arguments (optional)")).font_semibold();
                    ui.text_input(&mut self.args).w_fill().placeholder("$(FULL_CURRENT_PATH)");
                    ui.text(tr("不经过 shell。只有传入路径占位符时，程序才会收到当前文档路径。", "Runs directly, without a shell. Path placeholders can pass the current document path.")).muted().text_sm();
                    if !self.message.is_empty() { ui.text(&self.message).muted().text_sm().line_clamp(2); }
                    if browse { Action::Program } else {
                        footer(ui, cancel, tr("运行", "Run"), !self.program.trim().is_empty(), false)
                    }
                }
                Modal::Print => {
                    ui.text(trim_caption(&self.visible_tab_caption(self.current))).font_semibold().truncate().w_fill();
                    ui.text(tr("确认后将打开系统打印流程。", "Continue to the system print flow.")).muted();
                    let selected = !self.doc().selection().is_empty();
                    ui.checkbox(&mut self.print_selection, tr("只打印所选文本", "Print only selected text")).disabled(!selected);
                    if !self.message.is_empty() { ui.text(&self.message).muted().text_sm().line_clamp(2); }
                    footer(ui, cancel, tr("打印", "Print"), true, false)
                }
                Modal::SaveMacro => {
                    ui.text(tr("给录制的宏命名。宏只在本机保存。", "Name the recording. Macros are stored locally.")).muted();
                    ui.text_input(&mut self.macro_name).autofocus().w_fill().placeholder(tr("宏名称", "Macro name"));
                    let valid = self.valid_macro_name();
                    if self.recorded.iter().any(|op| matches!(op, Edit::Insert(_))) {
                        ui.text(tr("录制的文本会写入本机设置；请勿保存含敏感数据的宏。", "Recorded text will be saved in local settings. Avoid storing sensitive content.")).muted().text_sm();
                    }
                    footer(ui, cancel, tr("保存宏", "Save macro"), valid, false)
                }
                Modal::RepeatMacro => {
                    ui.text(tr("执行次数（1–1000）", "Repetitions (1–1000)")).font_semibold();
                    ui.text_input(&mut self.run_count).autofocus().w_fill();
                    let valid = self.run_count.trim().parse::<usize>().ok().is_some_and(|n| n > 0 && n <= 1000);
                    footer(ui, cancel, tr("运行宏", "Run macro"), valid && !self.recorded.is_empty(), false)
                }
                Modal::Summary | Modal::Statistics => {
                    self.doc_stats(ui, mode == Modal::Statistics);
                    dismiss_button(ui, done)
                }
                Modal::Shortcuts => {
                    self.shortcut_mapper(ui);
                    dismiss_button(ui, done)
                }
                Modal::GoTo => {
                    ui.text(tr("输入行号或“行:列”，从 1 开始。例如：42:8。", "Enter a line or line:column, starting at 1. For example: 42:8.")).muted();
                    ui.text_input(&mut self.goto).autofocus().w_fill().placeholder("42:8");
                    let valid = goto_value(&self.goto).is_some_and(|(n, _)| n < self.doc().line_count());
                    footer(ui, cancel, tr("转到", "Go to"), valid, false)
                }
                Modal::ChooseLanguage => {
                    let current = self.tab().language.as_deref();
                    let mut options = vec![
                        (None, tr("自动识别", "Auto-detect").to_owned()),
                        (Some("text".to_owned()), tr("纯文本", "Plain text").to_owned()),
                    ];
                    if let Some(markdown) = self.plugins.languages().find(|l| l.id == crate::markdown::LANGUAGE) {
                        options.push((Some(markdown.id.into()), format!("{}  ·  {}", self.markdown_system_label(), markdown.extensions.join(", "))));
                        options.extend(crate::markdown::Preset::ALL.map(|p| (Some(p.choice().into()), p.menu_label(english))));
                    }
                    options.extend(self.plugins.languages().filter(|l| !matches!(l.id, "text" | crate::markdown::LANGUAGE)).map(|l| {
                        (Some(l.id.to_owned()), format!("{}  ·  {}", self.syntax_name(l.id), l.extensions.join(", ")))
                    }));
                    let mut result = Action::Wait;
                    let h = (ui.window_size().1 - 160.).clamp(190., 462.);
                    ui.scroll().w_fill().h(h).scrollbar_gutter().children(|ui| {
                        for (id, name) in options {
                            let selected = id.as_deref() == current;
                            ui.key(id.as_deref().unwrap_or("automatic"), |ui| {
                                let label = if selected { format!("✓  {name}") } else { name };
                                if ui.button(label).w_fill().small().outline().clicked() {
                                    result = Action::Language(id.clone());
                                }
                            });
                        }
                    });
                    if !matches!(result, Action::Wait) {
                        result
                    } else if ui.button(tr("管理自定义语言…", "Manage User Defined Languages…")).outline().small().clicked() {
                        Action::ManageUserLanguages
                    } else {
                        dismiss_button(ui, cancel)
                    }
                }
                Modal::UserLanguages => {
                    if !self.user_languages.error.is_empty() {
                        ui.text(&self.user_languages.error).muted();
                    }
                    self.user_language_list(ui)
                        .map_or_else(|| dismiss_button(ui, done), Action::UserLanguage)
                }
                Modal::EditUserLanguage => {
                    if !self.user_languages.error.is_empty() {
                        ui.text(&self.user_languages.error).muted();
                    }
                    self.user_languages.edit_fields(ui, english);
                    footer(ui, cancel, tr("保存规则", "Save Rule"), true, false)
                }
                Modal::RemoveUserLanguage => {
                    if !self.user_languages.error.is_empty() {
                        ui.text(&self.user_languages.error).muted();
                    }
                    let name = self.user_languages.pending_remove.as_deref()
                        .map(|id| self.syntax_name(id)).unwrap_or_default();
                    ui.text(name).font_semibold();
                    ui.text(tr("只删除高亮规则，不会改写文档。使用此规则的标签页会改为自动检测。", "Only the highlighting rule is removed. Files are untouched, and tabs using it switch to auto-detect.")).muted();
                    footer(ui, cancel, tr("删除规则", "Delete Rule"), self.user_languages.pending_remove.is_some(), true)
                }
                Modal::ChooseEncoding => {
                    ui.text(tr("只转换保存时的编码，不会重新读取磁盘文件。", "Set the encoding for the next save; does not reopen from disk.")).muted();
                    let options = Encoding::ALL.map(|value| (value, value.label()));
                    let locked = self.tab().read_only;
                    ui.select(&mut encoding, &options).disabled(locked);
                    if !self.message.is_empty() { ui.text(&self.message).muted().text_sm().line_clamp(2); }
                    if locked { ui.text(tr("此文档为只读。", "This document is read-only.")).muted(); }
                    footer(ui, cancel, tr("转换", "Convert"), !locked && encoding != self.doc().encoding(), false)
                }
                Modal::ChooseEol => {
                    ui.text(tr("将文档的换行符统一转换为选定格式。", "Convert all document line endings to the selected format.")).muted();
                    let options = [(Eol::CrLf, "Windows (CRLF)"), (Eol::Lf, "Unix / macOS (LF)"), (Eol::Cr, "Classic Mac (CR)")];
                    let locked = self.tab().read_only;
                    ui.select(&mut eol, &options).disabled(locked);
                    if locked { ui.text(tr("此文档为只读。", "This document is read-only.")).muted(); }
                    footer(ui, cancel, tr("转换", "Convert"), !locked, false)
                }
            })
        });
        if ui.dialog_dismissed(DIALOG) {
            self.dismiss_editor_dialog(mode);
            return;
        }
        let Some(action) = result else {
            return;
        };
        self.dialog_encoding = encoding;
        self.dialog_eol = eol;
        match action {
            Action::Wait => return,
            Action::Cancel => {
                ui.close_dialog(DIALOG);
                self.dismiss_editor_dialog(mode);
                return;
            }
            _ => {}
        }
        // Encoding and EOL select values need to survive between UI frames. Their
        // menu choices are staged in the modal itself rather than in the document.
        self.commit_dialog(ui, mode, action, encoding, eol);
    }

    fn dismiss_editor_dialog(&mut self, mode: Modal) {
        if mode == Modal::JsonTools {
            self.cancel_json_tools_dialog();
        }
        if mode == Modal::Plugins {
            self.market.cancel();
            self.market.operation_notice = None;
            self.plugin_review = None;
        }
        if matches!(
            mode,
            Modal::ConfirmClose | Modal::ConfirmSaveAs | Modal::ConfirmRevert | Modal::Path
        ) {
            self.cancel_flow();
            return;
        }
        if mode == Modal::UntitledName {
            self.untitled_name_target = None;
            self.untitled_name_input.clear();
        }
        if mode == Modal::PluginEditPreview {
            self.plugin_edit = None;
        }
        if mode == Modal::PluginReplacePreview {
            self.plugin_replace = None;
        }
        if mode == Modal::PluginClipboardPreview {
            self.clear_plugin_clipboard_preview();
        }
        if mode == Modal::ConfirmReplaceOpen {
            self.pending_replace_open = None;
        }
        if mode == Modal::ConfirmExternalReload {
            self.keep_file_status();
        }
        if mode == Modal::SessionPlan {
            self.pending_session = None;
        }
        if mode == Modal::ConfirmUpdate {
            self.updates.cancel_install();
            self.prompt(Modal::About);
            return;
        }
        if matches!(mode, Modal::ConfirmPlugin | Modal::ReviewPlugin) {
            self.plugin_review = None;
            self.market.operation_notice = None;
            self.prompt(Modal::Plugins);
            return;
        }
        if matches!(mode, Modal::EditUserLanguage | Modal::RemoveUserLanguage) {
            self.user_languages.error.clear();
            self.user_languages.pending_remove = None;
            self.prompt(Modal::UserLanguages);
            return;
        }
        self.modal = Modal::None;
        self.show_modal = false;
        self.editor_focus();
    }

    fn commit_dialog(
        &mut self,
        ui: &mut Ui<'_>,
        mode: Modal,
        action: Action,
        encoding: Encoding,
        eol: Eol,
    ) {
        let close = |editor: &mut Editor, ui: &mut Ui<'_>| {
            ui.close_dialog(DIALOG);
            editor.modal = Modal::None;
            editor.editor_focus();
        };
        match action {
            Action::ManageUserLanguages => {
                ui.close_dialog(DIALOG);
                self.user_languages.error.clear();
                self.prompt(Modal::UserLanguages);
            }
            Action::UserLanguage(choice) => {
                use crate::user_languages::Choice;
                match choice {
                    Choice::Apply(id) => {
                        self.set_tab_language(Some(id));
                        close(self, ui);
                    }
                    Choice::New | Choice::Edit(_) => {
                        let id = match &choice {
                            Choice::Edit(id) => Some(id.as_str()),
                            _ => None,
                        };
                        self.user_languages.start_edit(id);
                        ui.close_dialog(DIALOG);
                        self.prompt(Modal::EditUserLanguage);
                    }
                    Choice::Remove(id) => {
                        self.user_languages.error.clear();
                        self.user_languages.pending_remove = Some(id);
                        ui.close_dialog(DIALOG);
                        self.prompt(Modal::RemoveUserLanguage);
                    }
                }
            }
            Action::Accept if mode == Modal::EditUserLanguage => {
                match self.user_languages.save_draft(
                    &self.dir,
                    &mut self.plugins,
                    self.prefs.english,
                ) {
                    Ok(_) => {
                        self.apply_settings();
                        self.user_languages.error.clear();
                        ui.close_dialog(DIALOG);
                        self.prompt(Modal::UserLanguages);
                    }
                    Err(error) => self.user_languages.error = error,
                }
            }
            Action::Accept if mode == Modal::RemoveUserLanguage => {
                if let Some(id) = self.user_languages.pending_remove.clone() {
                    match self.remove_user_language(&id) {
                        Ok(()) => {
                            self.user_languages.error.clear();
                            self.user_languages.pending_remove = None;
                            ui.close_dialog(DIALOG);
                            self.prompt(Modal::UserLanguages);
                        }
                        Err(error) => self.user_languages.error = error,
                    }
                }
            }
            Action::Discard if mode == Modal::ConfirmClose => {
                ui.close_dialog(DIALOG);
                self.answer_close(ui, false);
            }
            Action::Documents(action) => {
                use crate::open_documents::ManagerAction;
                let pane = self.open_documents.pane;
                match action {
                    ManagerAction::Activate(id) => {
                        close(self, ui);
                        self.activate_document_row(pane, id);
                    }
                    ManagerAction::ApplySort(ids) => self.apply_document_order(pane, ids),
                    ManagerAction::Save(ids) => {
                        close(self, ui);
                        self.begin_document_selection(ui, pane, &ids, true);
                    }
                    ManagerAction::Close(ids) => {
                        close(self, ui);
                        self.begin_document_selection(ui, pane, &ids, false);
                    }
                    ManagerAction::Done => close(self, ui),
                }
            }
            Action::Language(value) => {
                self.set_tab_language(value);
                close(self, ui);
            }
            Action::Review(info) => {
                self.market.cancel();
                ui.close_dialog(DIALOG);
                self.request_plugin_enable(info);
            }
            Action::Uninstall(id) => {
                self.market.cancel();
                self.plugin_remove = id;
                ui.close_dialog(DIALOG);
                self.prompt(Modal::ConfirmPlugin);
            }
            Action::Update(action) => self.update_action(ui, action),
            Action::ChooseBackground => {
                ui.close_dialog(DIALOG);
                self.start_background_pick();
            }
            Action::ProjectLink(link) => self.open_project_link(link),
            Action::Program | Action::Install => {
                close(self, ui);
                self.pick(if matches!(action, Action::Program) {
                    Picker::Program
                } else {
                    Picker::Plugin
                });
            }
            Action::Accept => match mode {
                Modal::UntitledName => {
                    self.finish_untitled_name();
                    close(self, ui);
                }
                Modal::ConfirmUpdate => {
                    close(self, ui);
                    self.request_update_exit(ui);
                }
                Modal::SessionPlan => {
                    close(self, ui);
                    if let Some((session, destination)) = self.pending_session.take() {
                        if let Some(p) = destination {
                            match session.save(&p) {
                                Ok(()) => self.notify(self.tr("会话已保存", "Session saved")),
                                Err(e) => self.notify(e),
                            }
                        } else {
                            let skipped = self.import_session(session);
                            self.changed_settings = true;
                            self.notify(if self.prefs.english {
                                format!("Session loaded · {skipped} skipped")
                            } else {
                                format!("会话已载入 · 跳过 {skipped} 个文件")
                            });
                        }
                    }
                }
                Modal::Column if !self.tab().read_only && self.column.valid(self.doc()) => {
                    let was = self.doc().revision();
                    self.apply_edit(Edit::Column(self.column.clone()));
                    close(self, ui);
                    if self.doc().revision() == was {
                        self.notify(self.tr(
                            "操作超出列编辑限制，文档未改动",
                            "Column limit exceeded. Document unchanged.",
                        ));
                    }
                }
                Modal::PluginClipboardPreview => {
                    self.confirm_plugin_clipboard(ui);
                    close(self, ui);
                }
                Modal::PluginEditPreview => {
                    self.apply_plugin_edit();
                    close(self, ui);
                }
                Modal::PluginReplacePreview => {
                    self.apply_plugin_replace();
                    close(self, ui);
                }
                Modal::ConfirmReplaceOpen => {
                    close(self, ui);
                    self.commit_replace_open();
                }
                Modal::ConfirmClose => {
                    ui.close_dialog(DIALOG);
                    self.answer_close(ui, true);
                }
                Modal::ConfirmSaveAs => {
                    ui.close_dialog(DIALOG);
                    self.confirm_overwrite(ui);
                }
                Modal::ConfirmExternalReload => {
                    close(self, ui);
                    self.accept_file_status();
                    ui.request_repaint();
                }
                Modal::ConfirmRevert => {
                    close(self, ui);
                    self.revert(None);
                }
                Modal::ReviewPlugin => {
                    if let Err(e) = self.finish_plugin_review() {
                        self.market.operation_notice = Some((false, e));
                    }
                    ui.close_dialog(DIALOG);
                    self.prompt(Modal::Plugins);
                }
                Modal::ConfirmPlugin => {
                    let id = self.plugin_remove.clone();
                    let result = self.remove_plugin(&id);
                    self.dialog_result(result, self.tr("插件已卸载", "Plugin uninstalled"));
                    ui.close_dialog(DIALOG);
                    self.prompt(Modal::Plugins);
                }
                Modal::Path => {
                    let path = PathBuf::from(&self.path_field);
                    close(self, ui);
                    self.picked(ui, path);
                }
                Modal::Run => {
                    match notepadcp_platform::run(
                        self.program.trim(),
                        &self.args,
                        self.doc().path(),
                    ) {
                        Ok(()) => {
                            close(self, ui);
                            self.notify(self.tr("已启动程序", "Program started"));
                        }
                        Err(err) => self.notify(err),
                    }
                }
                Modal::Print => {
                    let text = if self.print_selection && !self.doc().selection().is_empty() {
                        &self.doc().text()[self.doc().selection()]
                    } else {
                        self.doc().text()
                    };
                    let printed = notepadcp_platform::print(&self.tab().name, text);
                    if printed.is_ok() {
                        close(self, ui);
                    }
                    self.dialog_result(printed, self.tr("已提交打印", "Print request submitted"));
                }
                Modal::SaveMacro if self.valid_macro_name() => {
                    let name = self.macro_name.trim().to_owned();
                    self.prefs.macros.push((name, self.recorded.clone()));
                    self.changed_settings = true;
                    self.macro_name.clear();
                    close(self, ui);
                }
                Modal::RepeatMacro => {
                    if let Ok(count) = self.run_count.trim().parse::<usize>()
                        && (1..=1000).contains(&count)
                    {
                        close(self, ui);
                        self.run_macro(self.recorded.clone(), count);
                    }
                }
                Modal::GoTo => {
                    if let Some((line, col)) =
                        goto_value(&self.goto).filter(|(line, _)| *line < self.doc().line_count())
                    {
                        let start = self.doc().line_start(line);
                        let end = self.doc().line_end(line);
                        let offset = self.doc().text()[start..end]
                            .char_indices()
                            .nth(col)
                            .map_or(end, |(at, _)| start + at);
                        let _ = self.doc_mut().set_selection(offset, offset);
                        self.tab_mut().reveal();
                        close(self, ui);
                    }
                }
                Modal::ChooseEncoding if !self.tab().read_only => {
                    match encode(self.doc().text(), encoding) {
                        Ok(_) => {
                            self.doc_mut().set_encoding(encoding);
                            close(self, ui);
                        }
                        Err(err) => self.notify(err.to_string()),
                    }
                }
                Modal::ChooseEol if !self.tab().read_only => {
                    self.doc_mut().set_eol(eol);
                    self.tab_mut().reveal();
                    close(self, ui);
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn dialog_result<T, E: std::fmt::Display>(&mut self, result: Result<T, E>, success: &str) {
        self.notify(match result {
            Ok(_) => success.to_owned(),
            Err(e) => e.to_string(),
        });
    }

    fn valid_macro_name(&self) -> bool {
        let name = self.macro_name.trim();
        !name.is_empty()
            && name.chars().count() <= 80
            && !self.recording
            && !self.recorded.is_empty()
            && self.prefs.macros.len() < 100
            && !self.prefs.macros.iter().any(|(n, _)| n == name)
    }

    pub(crate) fn project_links(&self, ui: &mut Ui<'_>) -> Option<ProjectLink> {
        ui.text(self.tr("项目链接", "Project links"))
            .font_semibold();
        ui.column().w_fill().gap(4).children(|ui| {
            let mut link = None;
            for (target, label) in [
                (
                    ProjectLink::Source,
                    self.tr("NotepadCP 源码", "NotepadCP source code"),
                ),
                (
                    ProjectLink::PluginTemplate,
                    self.tr("插件开发模板", "Plugin development template"),
                ),
                (
                    ProjectLink::Releases,
                    self.tr("版本下载", "Releases and downloads"),
                ),
            ] {
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    if ui
                        .button(label)
                        .link()
                        .small()
                        .icon_end(IconName::ExternalLink)
                        .tooltip(target.url())
                        .clicked()
                    {
                        link = Some(target);
                    }
                });
            }
            link
        })
    }

    pub(crate) fn open_project_link(&mut self, link: ProjectLink) {
        #[cfg(not(test))]
        if notepadcp_platform::open_project_repository(link).is_err() {
            self.notify(format!(
                "{} {}",
                self.tr(
                    "无法打开默认浏览器。链接：",
                    "Could not open the default browser. Link:"
                ),
                link.url()
            ));
        }
        #[cfg(test)]
        TEST_PROJECT_LINK.with(|last| last.set(Some(link)));
    }

    fn plugins_dialog(&mut self, ui: &mut Ui<'_>, done: &str) -> Action {
        use crate::marketplace::Tab;
        let english = self.prefs.english;
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        self.market.ensure();
        let groups = self.market.rows(&self.plugins);
        let titles = [
            format!("{} ({})", tr("可安装", "Available"), groups[0].len()),
            format!("{} ({})", tr("已安装", "Installed"), groups[1].len()),
            format!("{} ({})", tr("不兼容", "Incompatible"), groups[2].len()),
        ];
        let tabs = [
            (Tab::Available, titles[0].as_str()),
            (Tab::Installed, titles[1].as_str()),
            (Tab::Incompatible, titles[2].as_str()),
        ];
        ui.key("market-tabs", |ui| {
            ui.tabs(&mut self.market.tab, &tabs)
                .line()
                .aria_label(tr("插件市场分类", "Plugin market categories"));
        });
        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text_input(&mut self.market.search)
                .w_fill()
                .max_length(128)
                .placeholder(tr("搜索插件…", "Search plugins…"))
                .aria_label(tr("搜索插件", "Search plugins"));
            if ui
                .button(tr("刷新", "Refresh"))
                .outline()
                .small()
                .disabled(self.market.busy())
                .clicked()
            {
                self.market.refresh();
            }
        });
        if self.market.busy() {
            ui.text(tr(
                "正在安全获取索引或插件…",
                "Fetching the reviewed registry or plugin…",
            ))
            .text_sm()
            .muted();
        }
        let t = ui.theme();
        for (ok, title, text) in self
            .market
            .error
            .as_ref()
            .map(|e| {
                (
                    false,
                    tr("市场请求失败，可重试", "Registry request failed; retry"),
                    e,
                )
            })
            .into_iter()
            .chain(self.market.operation_notice.as_ref().map(|(ok, text)| {
                (
                    *ok,
                    if *ok {
                        tr("操作成功", "Operation completed")
                    } else {
                        tr("操作失败", "Operation failed")
                    },
                    text,
                )
            }))
        {
            ui.column()
                .w_fill()
                .bg(t.surface)
                .bordered()
                .rounded(6)
                .p(8)
                .gap(3)
                .children(|ui| {
                    ui.text(title)
                        .font_semibold()
                        .text_color(if ok { t.success } else { t.danger })
                        .w_fill();
                    ui.text(text).text_sm().w_fill().tooltip(text);
                });
        }
        let index = match self.market.tab {
            Tab::Available => 0,
            Tab::Installed => 1,
            Tab::Incompatible => 2,
        };
        let needle = self.market.search.trim().to_lowercase();
        let rows = groups[index]
            .iter()
            .filter(|r| r.matches(&needle))
            .cloned()
            .collect::<Vec<_>>();
        if !rows
            .iter()
            .any(|r| Some(r.id()) == self.market.selected.as_deref())
        {
            self.market.selected = rows.first().map(|r| r.id().to_owned());
        }
        let current = rows
            .iter()
            .find(|r| Some(r.id()) == self.market.selected.as_deref())
            .cloned();
        let notice_height = if self.market.error.is_some() { 78. } else { 0. }
            + if self.market.operation_notice.is_some() {
                78.
            } else {
                0.
            };
        let height = (ui.window_size().1 - 287. - notice_height).clamp(80., 380.);
        let narrow = ui.window_size().0 < 620.;
        let t = ui.theme();
        let mut action = Action::Wait;
        if rows.is_empty() {
            ui.column()
                .w_fill()
                .bg(t.surface)
                .bordered()
                .rounded(8)
                .p(15)
                .gap(5)
                .children(|ui| {
                    ui.text(if self.market.busy() {
                        tr("正在加载插件", "Loading plugins")
                    } else if !needle.is_empty() {
                        tr("未找到匹配插件", "No matching plugins")
                    } else {
                        match self.market.tab {
                            Tab::Available => tr("暂无可安装插件", "No available plugins"),
                            Tab::Installed => tr("尚未安装插件", "No installed plugins"),
                            Tab::Incompatible => tr("没有不兼容插件", "No incompatible plugins"),
                        }
                    })
                    .font_semibold();
                    ui.text(tr(
                        "可安装本地 JSON 清单，或刷新查看已审核的目录。",
                        "Install a local JSON manifest or refresh the reviewed registry.",
                    ))
                    .text_sm()
                    .muted();
                });
        } else if narrow {
            ui.scroll()
                .h(height)
                .w_fill()
                .scrollbar_gutter()
                .children(|ui| {
                    self.market_list(ui, &rows);
                    if let Some(row) = &current {
                        action = self.market_details(ui, row);
                    }
                });
        } else {
            ui.row().w_fill().gap(10).children(|ui| {
                ui.column()
                    .w(236)
                    .bg(t.surface)
                    .bordered()
                    .rounded(8)
                    .p(5)
                    .children(|ui| {
                        ui.scroll()
                            .w_fill()
                            .h(height)
                            .scrollbar_gutter()
                            .children(|ui| self.market_list(ui, &rows));
                    });
                ui.column()
                    .w_fill()
                    .bg(t.surface)
                    .bordered()
                    .rounded(8)
                    .p(10)
                    .children(|ui| {
                        ui.scroll()
                            .h(height - 10.)
                            .w_fill()
                            .scrollbar_gutter()
                            .children(|ui| {
                                if let Some(row) = &current {
                                    action = self.market_details(ui, row);
                                }
                            });
                    });
            });
        }
        ui.text(tr(
            "仅安装已审核目录或你选择的本地清单。插件只在主动调用时运行。",
            "Install reviewed or local manifests only. Plugins run solely on explicit invocation.",
        ))
        .text_sm()
        .muted()
        .line_clamp(2);
        if ui
            .button(tr("提交插件", "Submit plugin"))
            .link()
            .small()
            .icon_end(IconName::ExternalLink)
            .clicked()
        {
            action = Action::ProjectLink(ProjectLink::SubmitPlugin);
        }
        ui.separator();
        ui.row().w_fill().justify_between().gap(8).children(|ui| {
            if ui
                .button(tr("安装 JSON 清单…", "Install JSON manifest…"))
                .outline()
                .small()
                .clicked()
            {
                self.market.cancel();
                action = Action::Install;
            }
            ui.row().items_center().gap(6).children(|ui| {
                if let Some(row) = &current {
                    if row.installed.is_none() && row.compatibility().is_ok() {
                        if let Some(entry) = &row.entry {
                            if ui
                                .button(tr("安装…", "Install…"))
                                .primary()
                                .small()
                                .disabled(!self.market.ready())
                                .clicked()
                            {
                                self.market.download(entry.clone());
                            }
                        }
                    }
                }
                if ui.button(done).small().outline().clicked() {
                    self.market.cancel();
                    action = Action::Cancel;
                }
            });
        });
        action
    }

    fn market_list(&mut self, ui: &mut Ui<'_>, rows: &[crate::marketplace::Row]) {
        for row in rows {
            let active = Some(row.id()) == self.market.selected.as_deref();
            ui.key(row.id(), |ui| {
                ui.row().w_fill().items_center().gap(4).children(|ui| {
                    let b = ui.button(row.name()).w_fill().small().start_aligned();
                    let b = if row.verified_publisher() {
                        b.icon_end(IconName::ShieldCheck).tooltip(format!(
                            "{} · {}",
                            row.name(),
                            self.tr("已认证发布者", "Verified publisher")
                        ))
                    } else {
                        b.tooltip(row.name())
                    };
                    if (if active { b.primary() } else { b.ghost() }).clicked() {
                        self.market.selected = Some(row.id().into());
                    }
                    if row.update()
                        && let Some(entry) = &row.entry
                    {
                        let label = format!("{} {}", self.tr("更新", "Update"), row.name());
                        if ui
                            .button(self.tr("更新", "Update"))
                            .small()
                            .outline()
                            .aria_label(&label)
                            .tooltip(&label)
                            .disabled(!self.market.ready())
                            .clicked()
                        {
                            self.market.download(entry.clone());
                        }
                    }
                });
                ui.text(format!(
                    "{} · {}",
                    row.version(),
                    if row.update() {
                        self.tr("可更新", "Update available")
                    } else if row.installed.as_ref().is_some_and(|p| p.builtin) {
                        self.tr("内置", "Built-in")
                    } else if row.compatibility().is_err() {
                        self.tr("不兼容", "Incompatible")
                    } else if row.installed.is_some() {
                        self.tr("已安装", "Installed")
                    } else {
                        self.tr("可安装", "Available")
                    }
                ))
                .text_sm()
                .muted()
                .truncate()
                .w_fill();
                ui.separator();
            });
        }
    }

    fn market_details(&mut self, ui: &mut Ui<'_>, row: &crate::marketplace::Row) -> Action {
        use notepadcp_plugins::market::Incompatibility;
        let english = self.prefs.english;
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let mut action = Action::Wait;
        ui.column().w_fill().gap(7).children(|ui| {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .gap(6)
                .children(|ui| {
                    ui.row().w_fill().items_center().gap(5).children(|ui| {
                        ui.heading(row.name()).truncate();
                        if row.verified_publisher() {
                            let accent = ui.theme().accent;
                            ui.icon(IconName::ShieldCheck)
                                .size(18)
                                .text_color(accent)
                                .aria_label(tr("已认证发布者", "Verified publisher"))
                                .tooltip(tr("已认证发布者", "Verified publisher"));
                        }
                    });
                    if let Some(info) = &row.installed {
                        ui.row().items_center().gap(6).children(|ui| {
                            if info.needs_approval {
                                if ui
                                    .button(tr("审核", "Review"))
                                    .outline()
                                    .small()
                                    .aria_label(tr("审核并启用…", "Review to enable…"))
                                    .tooltip(tr("审核并启用…", "Review to enable…"))
                                    .clicked()
                                {
                                    action = Action::Review(info.clone());
                                }
                            } else {
                                let mut enabled = info.enabled;
                                if ui
                                    .switch(&mut enabled, "")
                                    .aria_label(tr("启用插件", "Enable plugin"))
                                    .tooltip(tr("启用插件", "Enable plugin"))
                                    .disabled(info.id == "notepadcp-core-themes")
                                    .changed()
                                {
                                    if self.plugins.set_enabled(&info.id, enabled) {
                                        self.prefs.disabled.retain(|id| id != &info.id);
                                        if !enabled {
                                            self.prefs.disabled.push(info.id.clone());
                                        }
                                        self.apply_settings();
                                    }
                                }
                            }
                            if !info.builtin
                                && ui
                                    .button(tr("卸载", "Uninstall"))
                                    .small()
                                    .ghost()
                                    .icon(IconName::Trash)
                                    .icon_only()
                                    .tooltip(tr("卸载插件", "Uninstall plugin"))
                                    .clicked()
                            {
                                action = Action::Uninstall(info.id.clone());
                            }
                        });
                    }
                });
            ui.text(format!("{} · {}", row.version(), row.id()))
                .text_sm()
                .muted()
                .line_clamp(2);
            if let Some(entry) = &row.entry {
                ui.text(&entry.description).text_sm();
                stat(ui, tr("发布者", "Publisher"), &entry.owner);
                stat(ui, tr("许可证", "License"), &entry.license);
                stat(ui, "SDK", entry.sdk);
                if row.update() {
                    ui.text(format!(
                        "{} {}",
                        tr("可更新至", "Update available:"),
                        entry.version
                    ))
                    .font_semibold();
                }
                if let Err(reason) = row.compatibility() {
                    ui.text(match reason {
                        Incompatibility::Revoked => tr(
                            "此版本已撤销，无法安装或更新。",
                            "This version is revoked and cannot be installed or updated.",
                        ),
                        Incompatibility::Sdk => {
                            tr("插件 SDK 版本不受支持。", "Unsupported plugin SDK version.")
                        }
                        Incompatibility::Platform => tr(
                            "插件不支持当前平台。",
                            "The plugin does not support this platform.",
                        ),
                        Incompatibility::AppVersion => tr(
                            "当前编辑器版本不满足插件要求。",
                            "The editor version is outside the plugin's supported range.",
                        ),
                    })
                    .font_semibold();
                }
                ui.text(tr(
                    "目录来源：已审核，下载时核验 SHA-256。",
                    "Catalog offer: reviewed registry; SHA-256 verified on download.",
                ))
                .text_sm()
                .muted();
                ui.text(&entry.source)
                    .mono()
                    .text_sm()
                    .muted()
                    .line_clamp(2);
            }
            if let Some(info) = &row.installed {
                ui.separator();
                ui.text(format!(
                    "{} · {}",
                    if info.executes_wasm {
                        "Wasm"
                    } else {
                        tr("数据插件", "Data plugin")
                    },
                    info.permissions
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" · ")
                ))
                .text_sm()
                .muted();
                if !info.builtin
                    && info.requires_approval()
                    && !info.needs_approval
                    && ui
                        .button(tr("撤销权限并停用", "Revoke permissions and disable"))
                        .outline()
                        .small()
                        .clicked()
                {
                    self.revoke_plugin_approval(&info.id, &info.fingerprint);
                }
                if info.permissions.contains("plugin_settings") {
                    self.plugin_settings_ui(ui, &info.id);
                }
                if info.builtin {
                    ui.text(tr(
                        "随软件内置，不可卸载",
                        "Built into the editor; cannot be uninstalled.",
                    ))
                    .text_sm()
                    .muted();
                }
            }
        });
        action
    }

    fn doc_stats(&self, ui: &mut Ui<'_>, detailed: bool) {
        let tr = |zh: &'static str, en: &'static str| self.tr(zh, en);
        let doc = self.doc();
        let text = doc.text();
        let selection = &text[doc.selection()];
        if !detailed {
            ui.text(trim_caption(&self.visible_tab_caption(self.current)))
                .font_semibold()
                .truncate()
                .w_fill();
            stat(ui, tr("编码", "Encoding"), doc.encoding().label());
            stat(
                ui,
                tr("换行符", "Line endings"),
                match doc.eol() {
                    Eol::Lf => "LF",
                    Eol::CrLf => "CRLF",
                    Eol::Cr => "CR",
                },
            );
            stat(
                ui,
                tr("语言", "Language"),
                &self.tab_language_label(self.tab()),
            );
        }
        stat(ui, tr("行数", "Lines"), doc.line_count());
        stat(ui, tr("字符数", "Characters"), text.chars().count());
        stat(ui, tr("UTF‑8 字节数", "UTF-8 bytes"), text.len());
        if detailed {
            stat(ui, tr("词数", "Words"), text.unicode_words().count());
            stat(
                ui,
                tr("所选字符", "Selected characters"),
                selection.chars().count(),
            );
            stat(ui, tr("书签", "Bookmarks"), doc.bookmarks().len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::goto_value;

    #[test]
    fn goto_accepts_one_based_line_and_optional_column() {
        assert_eq!(goto_value(" 42 : 8 "), Some((41, 7)));
        assert_eq!(goto_value("1"), Some((0, 0)));
        for invalid in ["", "0", "4:0", "4:", "1:2:3", "oops"] {
            assert_eq!(goto_value(invalid), None);
        }
    }
}
