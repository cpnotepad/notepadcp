//! Modal UI. Host actions are dispatched only after an explicit button click.
use std::path::PathBuf;

use cpui::Ui;
use notepadcp_core::{Encoding, Eol, encode};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    app::{Editor, Modal},
    editing::Edit,
    files::Picker,
};

const DIALOG: &str = "notepadcp.active-dialog";

#[derive(Default)]
enum Action {
    #[default]
    Wait,
    Cancel,
    Accept,
    Discard,
    Program,
    Install,
    Uninstall(String),
    Language(Option<String>),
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
        Modal::ConfirmSaveAs => ("覆盖文件？", "Replace existing file?"),
        Modal::ConfirmRevert => ("重新载入文件？", "Reload from disk?"),
        Modal::SessionPlan => ("文件会话", "File Session"),
        Modal::ConfirmPlugin => ("卸载插件？", "Uninstall plugin?"),
        Modal::Settings => ("首选项", "Preferences"),
        Modal::Plugins => ("插件管理", "Plugin Manager"),
        Modal::About => ("关于 NotepadCP", "About NotepadCP"),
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
        Modal::ChooseEncoding => ("转换编码", "Convert encoding"),
        Modal::ChooseEol => ("转换换行符", "Convert line endings"),
    };
    if english { en } else { zh }
}

impl Editor {
    pub fn dialogs(&mut self, ui: &mut Ui<'_>) {
        let mode = self.modal;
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
                self.print_selection = !self.doc().selection().is_empty();
            }
            ui.open_dialog(DIALOG);
        }
        let english = self.prefs.english;
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let cancel = self.tr("取消", "Cancel");
        let done = self.tr("完成", "Done");
        let mut encoding = self.dialog_encoding;
        let mut eol = self.dialog_eol;
        let result = ui.dialog(DIALOG).title(modal_title(english, mode)).children(|ui| {
            ui.column().gap(9).w_fill().children(|ui| match mode {
                Modal::None => Action::Wait,
                Modal::ConfirmClose => {
                    ui.text(trim_caption(&self.tab().caption())).font_semibold().truncate().w_fill();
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
                Modal::ConfirmRevert => {
                    ui.text(trim_caption(&self.tab().caption())).font_semibold().truncate().w_fill();
                    ui.text(tr("重新读取磁盘版本，并丢弃当前未保存的修改。", "Reload the disk version and lose unsaved changes in this tab.")).muted();
                    footer(ui, cancel, tr("重新载入", "Reload"), true, true)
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
                Modal::Settings => self.settings_dialog(ui, done),
                Modal::Plugins => self.plugins_dialog(ui, done),
                Modal::About => {
                    ui.heading("NotepadCP");
                    ui.text(format!("{}  ·  {}", env!("CARGO_PKG_VERSION"), tr("原生文本编辑器", "Native text editor"))).muted();
                    ui.separator();
                    ui.text("GNU General Public License v3.0 only");
                    ui.text(tr("基于 Rust 与 CPUI 0.3.0。CPUI 以 Apache-2.0 许可分发。", "Built with Rust and CPUI 0.3.0 (Apache-2.0).")).muted();
                    ui.text(tr("第三方声明见 licenses/CPUI-NOTICE。", "See licenses/CPUI-NOTICE for third-party credits.")).muted();
                    dismiss_button(ui, done)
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
                    ui.text(trim_caption(&self.tab().caption())).font_semibold().truncate().w_fill();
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
                    options.extend(self.plugins.languages().filter(|l| l.id != "text").map(|l| {
                        (Some(l.id.to_owned()), format!("{}  ·  {}", l.id, l.extensions.join(", ")))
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
                    if matches!(result, Action::Wait) { dismiss_button(ui, cancel) } else { result }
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
        if matches!(
            mode,
            Modal::ConfirmClose | Modal::ConfirmSaveAs | Modal::ConfirmRevert | Modal::Path
        ) {
            self.cancel_flow();
            return;
        }
        if mode == Modal::SessionPlan {
            self.pending_session = None;
        }
        if mode == Modal::ConfirmPlugin {
            self.prompt(Modal::Plugins);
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
            Action::Discard if mode == Modal::ConfirmClose => {
                ui.close_dialog(DIALOG);
                self.answer_close(ui, false);
            }
            Action::Language(value) => {
                self.tab_mut().language = value;
                self.tab_mut().syntax_rev = None;
                close(self, ui);
            }
            Action::Uninstall(id) => {
                self.plugin_remove = id;
                ui.close_dialog(DIALOG);
                self.prompt(Modal::ConfirmPlugin);
            }
            Action::Program | Action::Install => {
                close(self, ui);
                self.pick(if matches!(action, Action::Program) {
                    Picker::Program
                } else {
                    Picker::Plugin
                });
            }
            Action::Accept => match mode {
                Modal::SessionPlan => {
                    close(self, ui);
                    if let Some((session, destination)) = self.pending_session.take() {
                        if let Some(p) = destination {
                            match session.save(&p) {
                                Ok(()) => self.notify(self.tr("会话已保存", "Session saved")),
                                Err(e) => self.notify(e),
                            }
                        } else {
                            let skipped = self.import_tabs(session.files, session.active);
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
                Modal::ConfirmClose => {
                    ui.close_dialog(DIALOG);
                    self.answer_close(ui, true);
                }
                Modal::ConfirmSaveAs => {
                    ui.close_dialog(DIALOG);
                    self.confirm_overwrite(ui);
                }
                Modal::ConfirmRevert => {
                    close(self, ui);
                    self.revert(None);
                }
                Modal::ConfirmPlugin => {
                    let id = self.plugin_remove.clone();
                    let result = self.plugins.uninstall(&id);
                    if result.is_ok() {
                        self.prefs.disabled.retain(|value| value != &id);
                        self.normalize_dialog_theme();
                        self.apply_settings();
                    }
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

    fn normalize_dialog_theme(&mut self) {
        if !self
            .plugins
            .themes()
            .any(|theme| theme.id == self.prefs.theme)
        {
            self.prefs.theme = "classic".into();
        }
    }

    fn settings_dialog(&mut self, ui: &mut Ui<'_>, done: &str) -> Action {
        let english = self.prefs.english;
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let themes = self
            .plugins
            .themes()
            .map(|theme| (theme.id.clone(), theme.name.clone()))
            .collect::<Vec<_>>();
        let languages = [(false, "简体中文"), (true, "English")];
        let mut changed = false;
        let h = (ui.window_size().1 - 160.).clamp(200., 460.);
        ui.scroll().h(h).w_fill().scrollbar_gutter().children(|ui| {
            ui.column().gap(5).w_fill().children(|ui| {
                ui.text(tr("外观与语言", "Appearance & language"))
                    .font_semibold();
                ui.row().items_center().gap(8).children(|ui| {
                    ui.text(tr("主题", "Theme")).w(62);
                    changed |= ui.select(&mut self.prefs.theme, &themes).changed();
                });
                ui.row().items_center().gap(8).children(|ui| {
                    ui.text(tr("语言", "Language")).w(62);
                    changed |= ui.select(&mut self.prefs.english, &languages).changed();
                });
                ui.row().gap(8).children(|ui| {
                    changed |= ui
                        .checkbox(&mut self.prefs.toolbar, tr("工具栏", "Toolbar"))
                        .changed();
                    changed |= ui
                        .checkbox(&mut self.prefs.status, tr("状态栏", "Status bar"))
                        .changed();
                    changed |= ui
                        .checkbox(&mut self.prefs.numbers, tr("行号", "Line numbers"))
                        .changed();
                });
                ui.separator();
                ui.text(tr("编辑体验", "Editing")).font_semibold();
                changed |= ui
                    .checkbox(
                        &mut self.prefs.autocomplete,
                        tr("自动补全词语", "Suggest words as I type"),
                    )
                    .changed();
                ui.row().items_center().gap(8).children(|ui| {
                    ui.text(tr("字号", "Font size"));
                    changed |= ui
                        .number_input(&mut self.prefs.font_size, 8.0..=48.0)
                        .small()
                        .w(85)
                        .changed();
                    ui.text(tr("制表宽度", "Tab width"));
                    changed |= ui
                        .number_input(&mut self.prefs.tab, 1usize..=16)
                        .small()
                        .w(76)
                        .changed();
                });
                changed |= ui
                    .checkbox(&mut self.prefs.wrap, tr("自动换行", "Word wrap"))
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.prefs.spaces,
                        tr("按 Tab 插入空格", "Insert spaces for Tab"),
                    )
                    .changed();
                changed |= ui
                    .checkbox(&mut self.prefs.autoindent, tr("自动缩进", "Auto-indent"))
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.prefs.whitespace,
                        tr("显示空白字符", "Show whitespace"),
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.prefs.indent_guides,
                        tr("显示缩进参考线", "Show indent guides"),
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.prefs.mark_current,
                        tr("高亮当前行", "Highlight current line"),
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.prefs.highlight_word,
                        tr("高亮所选词语", "Highlight selected word"),
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.prefs.new_crlf,
                        tr("新文档使用 CRLF", "Use CRLF for new files"),
                    )
                    .changed();
                ui.separator();
                ui.text(tr("会话与恢复", "Session & recovery"))
                    .font_semibold();
                changed |= ui
                    .checkbox(
                        &mut self.prefs.remember,
                        tr("重新打开上次会话", "Reopen last session"),
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.prefs.recover,
                        tr("启用本地恢复快照", "Keep local recovery snapshots"),
                    )
                    .changed();
                ui.text(tr(
                    "首选项更改会立即应用。",
                    "Preferences are applied immediately.",
                ))
                .muted()
                .text_sm();
            });
        });
        if changed {
            self.apply_settings();
        }
        dismiss_button(ui, done)
    }

    fn plugins_dialog(&mut self, ui: &mut Ui<'_>, done: &str) -> Action {
        let english = self.prefs.english;
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let mut action = Action::Wait;
        ui.text(tr(
            "支持 JSON 主题、语法与文本转换。不运行代码，也没有网络或文件权限。",
            "JSON themes, syntax and text transforms. No code execution, network, or file access.",
        ))
        .muted()
        .text_sm();
        let h = (ui.window_size().1 - 205.).clamp(156., 295.);
        ui.scroll().h(h).w_fill().scrollbar_gutter().children(|ui| {
            let plugins = self.plugins.plugins().collect::<Vec<_>>();
            for info in plugins {
                ui.key(&info.id, |ui| {
                    ui.column().w_fill().gap(3).py(5).children(|ui| {
                        ui.text(&info.name).font_semibold().w_fill().truncate();
                        ui.text(format!(
                            "{}  ·  {}",
                            info.version,
                            if info.builtin {
                                tr("内置", "Built-in")
                            } else {
                                tr("已安装", "Installed")
                            }
                        ))
                        .muted()
                        .text_sm();
                        ui.row().gap(6).items_center().children(|ui| {
                            let mut enabled = info.enabled;
                            if ui
                                .checkbox(&mut enabled, tr("启用", "Enabled"))
                                .disabled(info.id == "notepadcp-core-themes")
                                .changed()
                            {
                                self.plugins.set_enabled(&info.id, enabled);
                                self.prefs.disabled.retain(|id| id != &info.id);
                                if !enabled {
                                    self.prefs.disabled.push(info.id.clone());
                                }
                                self.normalize_dialog_theme();
                                self.apply_settings();
                            }
                            if !info.builtin
                                && ui
                                    .button(tr("卸载", "Uninstall"))
                                    .outline()
                                    .small()
                                    .clicked()
                            {
                                action = Action::Uninstall(info.id.clone());
                            }
                        });
                    });
                    ui.separator();
                });
            }
        });
        ui.row().w_fill().justify_between().gap(8).children(|ui| {
            if ui
                .button(tr("安装 JSON 清单…", "Install JSON manifest…"))
                .outline()
                .small()
                .clicked()
            {
                action = Action::Install;
            }
            if ui.button(done).small().primary().clicked() {
                action = Action::Cancel;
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
            ui.text(trim_caption(&self.tab().caption()))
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
            stat(ui, tr("语言", "Language"), self.tab().lang(&self.plugins));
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
