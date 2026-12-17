//! Settings page grouping and bounded, persisted defaults.
use crate::{app::Editor, persistence::Preferences};
use cpui::Ui;
use notepadcp_core::Encoding;
use std::path::Path;

impl Preferences {
    pub(crate) fn validate_extra(&mut self) {
        self.toolbar_size = self.toolbar_size.min(2);
        if self.ignored_update.len() > 64
            || !self
                .ignored_update
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b'.')
        {
            self.ignored_update.clear();
        }
        self.edge_column = self.edge_column.min(400);
        self.recent_limit = self.recent_limit.min(50);
        self.recent.truncate(self.recent_limit);
        self.folder_mode = self.folder_mode.min(2);
        self.new_eol = self.new_eol.filter(|&n| n <= 2);
        self.new_encoding = self.new_encoding.min(Encoding::ALL.len() - 1);
        self.new_language = self.new_language.take().filter(|s| s.len() <= 64);
        self.completion_chars = self.completion_chars.clamp(1, 8);
        self.backup_secs = self.backup_secs.clamp(2, 300);
        self.caret_blink = self.caret_blink.min(2000);
    }
    pub(crate) fn picker_directory<'a>(&'a self, current: Option<&'a Path>) -> Option<&'a Path> {
        let candidate = match self.folder_mode {
            1 => self.last_directory.as_deref(),
            2 => Some(Path::new(&self.custom_directory)),
            _ => current,
        };
        candidate
            .filter(|p| p.is_absolute() && p.is_dir())
            .or(current)
    }
}
impl Editor {
    pub(crate) fn remember_picker_directory(&mut self, path: &Path) {
        if self.prefs.folder_mode == 1
            && let Some(p) = path.parent().filter(|p| p.is_absolute())
        {
            self.prefs.last_directory = Some(p.to_owned());
            self.changed_settings = true;
        }
    }

    pub(crate) fn preferences_view(&mut self, ui: &mut Ui<'_>) {
        let english = self.prefs.english;
        let t = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let pages = [
            t("常规", "General"),
            t("主题", "Themes"),
            t("工具栏与标签", "Toolbar & Tab Bar"),
            t("编辑 1", "Editing 1"),
            t("编辑 2", "Editing 2"),
            t("边距与标记", "Margins & Marks"),
            t("新建文档", "New Document"),
            t("默认目录", "Default Directory"),
            t("最近文件", "Recent Files"),
            t("查找", "Searching"),
            t("会话与备份", "Session & Backup"),
            t("自动补全", "Auto-Completion"),
            t("打印", "Print"),
        ];
        let mut changed = false;
        let mut search_changed = false;
        let h = (ui.window_size().1 - 160.).clamp(165., 440.);
        ui.row().w_fill().gap(14).children(|ui| {
            ui.scroll().w(125.).h(h).scrollbar_gutter().children(|ui| {
                ui.column().w_fill().gap(3).children(|ui| {
                    for (i, label) in pages.iter().enumerate() {
                        let button = ui.button(*label).w_fill().small();
                        if (if self.preference_page == i {
                            button.primary()
                        } else {
                            button.ghost()
                        })
                        .clicked()
                        {
                            self.preference_page = i;
                        }
                    }
                });
            });
            ui.key(self.preference_page, |ui| {
                ui.scroll().w_fill().h(h).scrollbar_gutter().children(|ui| {
                    ui.column().w_fill().gap(8).children(|ui| {
                        ui.text(pages[self.preference_page]).font_semibold();
                        ui.separator();
                        macro_rules! check {
                            ($field:ident,$zh:literal,$en:literal) => {
                                changed |=
                                    ui.checkbox(&mut self.prefs.$field, t($zh, $en)).changed();
                            };
                        }
                        macro_rules! number {
                            ($field:ident,$range:expr,$zh:literal,$en:literal) => {
                                ui.text(t($zh, $en)).muted();
                                changed |= ui
                                    .number_input(&mut self.prefs.$field, $range)
                                    .w(100)
                                    .small()
                                    .changed();
                            };
                        }
                        match self.preference_page {
                            0 => {
                                ui.text(t("界面语言", "Interface language")).muted();
                                changed |= ui
                                    .select(
                                        &mut self.prefs.english,
                                        &[(false, "简体中文"), (true, "English")],
                                    )
                                    .changed();
                                check!(status, "显示状态栏", "Show status bar");
                                check!(
                                    show_full_title,
                                    "标题显示完整路径",
                                    "Show full path in title"
                                );
                                if crate::updates::SUPPORTED {
                                    check!(
                                        auto_updates,
                                        "自动检查更新",
                                        "Automatically check for updates"
                                    );
                                }
                            }
                            1 => self.theme_preferences(ui),
                            2 => {
                                check!(toolbar, "显示工具栏", "Show toolbar");
                                if self.prefs.toolbar {
                                    ui.text(t("工具栏大小", "Toolbar size")).muted();
                                    changed |= ui
                                        .select(
                                            &mut self.prefs.toolbar_size,
                                            &[
                                                (0, t("主题默认", "Theme default")),
                                                (1, t("紧凑", "Compact")),
                                                (2, t("大", "Large")),
                                            ],
                                        )
                                        .changed();
                                }
                                check!(show_tabs, "显示标签栏", "Show tab bar");
                                check!(tabs_bottom, "底部显示标签", "Place tabs at the bottom");
                                check!(compact_tabs, "紧凑标签栏", "Compact tab bar");
                                check!(
                                    tab_close_button,
                                    "显示标签关闭按钮",
                                    "Show tab close buttons"
                                );
                                check!(tab_middle_close, "中键关闭标签", "Middle-click closes tab");
                                check!(tab_double_close, "双击关闭标签", "Double-click closes tab");
                            }
                            3 => {
                                ui.text(t("编辑器等宽字体", "Editor monospace font"))
                                    .muted();
                                let choices = std::iter::once((
                                    String::new(),
                                    t("系统等宽字体", "System monospace"),
                                ))
                                .chain(
                                    crate::appearance_io::EDITOR_FAMILIES
                                        .iter()
                                        .map(|&name| (name.to_string(), name)),
                                )
                                .collect::<Vec<_>>();
                                changed |=
                                    ui.select(&mut self.prefs.editor_family, &choices).changed();
                                ui.text(t(
                                    "字体不存在时使用系统等宽字体。",
                                    "Missing fonts use the system monospace fallback.",
                                ))
                                .text_sm()
                                .muted();
                                ui.text(t("编辑字号", "Editor font size")).muted();
                                if ui
                                    .number_input(&mut self.prefs.font_size, 8.0..=48.0)
                                    .w(100)
                                    .small()
                                    .changed()
                                {
                                    self.prefs.font_size_custom = true;
                                    changed = true;
                                }
                                number!(
                                    line_gap,
                                    0usize..=12,
                                    "行间距（像素）",
                                    "Line spacing (px)"
                                );
                                number!(tab, 1usize..=16, "制表宽度", "Tab width");
                                check!(spaces, "按 Tab 插入空格", "Insert spaces for Tab");
                                check!(autoindent, "自动缩进", "Auto-indent");
                            }
                            4 => {
                                check!(wrap, "自动换行", "Word wrap");
                                check!(mark_current, "高亮当前行", "Highlight current line");
                                number!(
                                    caret_blink,
                                    0usize..=2000,
                                    "光标闪烁周期（毫秒，0 为常亮）",
                                    "Caret blink interval (ms, 0 for steady)"
                                );
                            }
                            5 => {
                                check!(numbers, "显示行号", "Show line numbers");
                                check!(bookmark_margin, "书签边距", "Bookmark margin");
                                check!(fold_margin, "折叠边距", "Fold margin");
                                number!(
                                    edge_column,
                                    0usize..=400,
                                    "列标尺（0 关闭）",
                                    "Vertical edge column (0: hidden)"
                                );
                                check!(whitespace, "显示空白字符", "Show whitespace");
                                check!(indent_guides, "显示缩进参考线", "Show indent guides");
                                check!(highlight_word, "高亮所选词语", "Highlight selected word");
                            }
                            6 => {
                                ui.text(t("换行符", "Line endings")).muted();
                                let old = if self.prefs.new_crlf { 1 } else { 0 };
                                let mut eol = self.prefs.new_eol.unwrap_or(old);
                                if ui
                                    .select(
                                        &mut eol,
                                        &[
                                            (1, "Windows (CRLF)"),
                                            (0, "Unix (LF)"),
                                            (2, "Classic Mac (CR)"),
                                        ],
                                    )
                                    .changed()
                                {
                                    self.prefs.new_eol = Some(eol);
                                    changed = true;
                                }
                                ui.text(t("编码", "Encoding")).muted();
                                let values: Vec<_> = Encoding::ALL
                                    .iter()
                                    .enumerate()
                                    .map(|(i, e)| (i, e.label()))
                                    .collect();
                                changed |=
                                    ui.select(&mut self.prefs.new_encoding, &values).changed();
                                ui.text(t("语言模式", "Language mode")).muted();
                                let mut modes = vec![
                                    (None, t("自动识别", "Automatic").to_owned()),
                                    (Some("text".into()), t("纯文本", "Plain text").into()),
                                ];
                                modes.extend(
                                    self.plugins
                                        .languages()
                                        .map(|l| (Some(l.id.to_owned()), l.id.to_owned())),
                                );
                                changed |=
                                    ui.select(&mut self.prefs.new_language, &modes).changed();
                                ui.text(t("只应用于新文档。", "Only applies to new documents."))
                                    .muted()
                                    .text_sm();
                            }
                            7 => {
                                let modes = [
                                    (0, t("当前文档目录", "Current document folder")),
                                    (1, t("上次使用的目录", "Last used folder")),
                                    (2, t("指定绝对路径", "Specific absolute path")),
                                ];
                                changed |= ui.select(&mut self.prefs.folder_mode, &modes).changed();
                                if self.prefs.folder_mode == 2 {
                                    changed |= ui
                                        .text_input(&mut self.prefs.custom_directory)
                                        .w_fill()
                                        .max_length(1024)
                                        .changed();
                                    ui.text(t(
                                        "找不到指定目录时，使用当前文档目录。",
                                        "When unavailable, use the current document folder.",
                                    ))
                                    .muted()
                                    .text_sm();
                                }
                            }
                            8 => {
                                number!(
                                    recent_limit,
                                    0usize..=50,
                                    "最近文件数量（0 不保留）",
                                    "Recent files limit (0: disabled)"
                                );
                                check!(
                                    recent_full_path,
                                    "菜单显示完整路径",
                                    "Show full paths in menu"
                                );
                                if ui
                                    .button(t("清除历史", "Clear history"))
                                    .small()
                                    .outline()
                                    .clicked()
                                {
                                    self.prefs.recent.clear();
                                    changed = true;
                                }
                            }
                            9 => {
                                ui.text(t(
                                    "以下设置同时用于当前查找面板和下次启动。",
                                    "Applies to the current search panel and the next launch.",
                                ))
                                .muted()
                                .text_sm();
                                search_changed |= ui
                                    .checkbox(
                                        &mut self.prefs.search_case,
                                        t("默认区分大小写", "Match case by default"),
                                    )
                                    .changed();
                                search_changed |= ui
                                    .checkbox(
                                        &mut self.prefs.search_word,
                                        t("默认全词匹配", "Whole words by default"),
                                    )
                                    .changed();
                                search_changed |= ui
                                    .checkbox(
                                        &mut self.prefs.search_wrap,
                                        t("默认循环查找", "Wrap around by default"),
                                    )
                                    .changed();
                                search_changed |= ui
                                    .checkbox(
                                        &mut self.prefs.search_recursive,
                                        t("默认搜索子文件夹", "Search subfolders by default"),
                                    )
                                    .changed();
                            }
                            10 => {
                                check!(remember, "重新打开上次会话", "Reopen last session");
                                check!(
                                    recover,
                                    "启用本地恢复快照",
                                    "Keep local recovery snapshots"
                                );
                                if self.prefs.recover {
                                    number!(
                                        backup_secs,
                                        2usize..=300,
                                        "快照间隔（秒）",
                                        "Snapshot interval (seconds)"
                                    );
                                }
                            }
                            11 => {
                                check!(autocomplete, "键入时建议词语", "Suggest words as I type");
                                if self.prefs.autocomplete {
                                    number!(
                                        completion_chars,
                                        1usize..=8,
                                        "最少输入字符数",
                                        "Minimum prefix characters"
                                    );
                                }
                                ui.text(t(
                                    "可随时用命令手动补全。",
                                    "Manual completion remains available.",
                                ))
                                .muted()
                                .text_sm();
                            }
                            12 => {
                                check!(
                                    print_selection_default,
                                    "有选区时默认只打印选区",
                                    "Default to printing selected text"
                                );
                            }
                            _ => {}
                        }
                    });
                });
            });
        });
        if search_changed {
            self.search.options.whole_word = self.prefs.search_word;
            self.search.options.case_sensitive = self.prefs.search_case;
            self.search.options.wrap = self.prefs.search_wrap;
            self.search.recursive = self.prefs.search_recursive;
        }
        if changed || search_changed {
            self.prefs.validate_extra();
            self.apply_settings();
        }
    }

    // Replace only this method with the theme branch's implementation when integrating.
}

#[cfg(test)]
mod tests {
    use super::*;
    use notepadcp_core::Eol;
    #[test]
    fn saved_defaults_apply_only_to_new_documents() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("config");
        let mut app = Editor::open(dir.clone(), true, vec![]);
        assert_eq!(app.doc().encoding(), Encoding::Utf8);
        app.prefs.new_eol = Some(2);
        app.prefs.new_encoding = 2;
        app.prefs.new_language = Some("rust".into());
        app.prefs.search_word = true;
        app.prefs.search_case = true;
        app.prefs.search_wrap = false;
        app.prefs.search_recursive = false;
        app.prefs.backup_secs = 60;
        app.prefs.show_tabs = false;
        app.prefs.compact_tabs = true;
        app.save_settings();
        assert_eq!(app.doc().encoding(), Encoding::Utf8);
        let restarted = Editor::open(dir, true, vec![]);
        assert_eq!(restarted.doc().encoding(), Encoding::Utf16Le);
        assert_eq!(restarted.doc().eol(), Eol::Cr);
        assert!(!restarted.doc().is_dirty());
        assert_eq!(restarted.tab().language.as_deref(), Some("rust"));
        assert!(restarted.search.options.case_sensitive);
        assert!(restarted.search.options.whole_word);
        assert!(!restarted.search.options.wrap);
        assert!(!restarted.search.recursive);
        assert_eq!(restarted.prefs.backup_secs, 60);
        assert!(!restarted.prefs.show_tabs);
        assert!(restarted.prefs.compact_tabs);
    }
    #[test]
    fn directory_fallback_and_recent_disable() {
        let tmp = tempfile::tempdir().unwrap();
        let second = tmp.path().join("selected");
        std::fs::create_dir(&second).unwrap();
        let mut p = Preferences {
            folder_mode: 2,
            custom_directory: "relative".into(),
            recent_limit: 1,
            ..Default::default()
        };
        assert_eq!(p.picker_directory(Some(tmp.path())), Some(tmp.path()));
        p.custom_directory = second.display().to_string();
        assert_eq!(p.picker_directory(Some(tmp.path())), Some(second.as_path()));
        p.folder_mode = 1;
        p.last_directory = Some(second.clone());
        assert_eq!(p.picker_directory(Some(tmp.path())), Some(second.as_path()));
        p.touch(&tmp.path().join("one"));
        let recent = second.join("two");
        p.touch(&recent);
        assert_eq!(p.recent, vec![recent.clone()]);
        p.recent_limit = 0;
        p.validate_extra();
        p.touch(&recent);
        assert!(p.recent.is_empty());
    }
}
