//! Settings page grouping and bounded, persisted defaults.
use crate::{
    app::{Editor, Tab},
    persistence::Preferences,
};
use cpui::{IconName, Key, Rect, Ui};
use notepadcp_core::Encoding;
use notepadcp_plugins::PluginManager;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CurrentLine {
    None,
    #[default]
    Background,
    Frame,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CaretShape {
    Hidden,
    #[default]
    Thin,
    Medium,
    Thick,
    Block,
    BlockAfter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WrapIndent {
    #[default]
    Default,
    Align,
    Indent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum EolMarkerStyle {
    #[default]
    Badge,
    Plain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Indentation {
    pub width: usize,
    pub spaces: bool,
    pub auto_indent: bool,
}

impl Tab {
    pub(crate) fn apply_indentation(&mut self, prefs: &Preferences, plugins: &PluginManager) {
        let id = self.lang(plugins);
        let profile = if id == "text" || plugins.languages().any(|lang| lang.id == id) {
            prefs.indentation_for(id)
        } else {
            // Manual language overrides are kept for when their plugin returns.
            prefs.default_indentation()
        };
        if self.doc.tab_width() != profile.width {
            self.view.invalidate();
            if let Some(clone) = self.clone_view.as_mut() {
                clone.view.invalidate();
            }
        }
        self.doc.set_tab_width(profile.width);
        self.doc.set_insert_spaces(profile.spaces);
        self.doc.set_auto_indent(profile.auto_indent);
    }
}

impl Preferences {
    pub(crate) fn current_line_indicator(&self) -> CurrentLine {
        self.current_line.unwrap_or_default()
    }

    pub(crate) fn new_line_ending_index(&self) -> u8 {
        self.new_eol.unwrap_or(u8::from(cfg!(windows)))
    }

    pub(crate) fn default_indentation(&self) -> Indentation {
        Indentation {
            width: self.tab,
            spaces: self.spaces,
            auto_indent: self.autoindent,
        }
    }

    pub(crate) fn indentation_for(&self, language: &str) -> Indentation {
        self.language_indentation
            .get(language)
            .copied()
            .unwrap_or_else(|| self.default_indentation())
    }

    pub(crate) fn set_indentation(&mut self, language: &str, profile: Option<Indentation>) {
        match profile {
            Some(profile) if language.is_empty() => {
                self.tab = profile.width.clamp(1, 16);
                self.spaces = profile.spaces;
                self.autoindent = profile.auto_indent;
            }
            Some(mut profile) if crate::extensions::valid_identifier(language) => {
                profile.width = profile.width.clamp(1, 16);
                self.language_indentation
                    .insert(language.to_owned(), profile);
            }
            None => {
                self.language_indentation.remove(language);
            }
            _ => {}
        }
    }

    pub(crate) fn validate_extra(&mut self) {
        self.language_indentation = std::mem::take(&mut self.language_indentation)
            .into_iter()
            .filter(|(lang, _)| crate::extensions::valid_identifier(lang))
            .take(128)
            .map(|(lang, mut profile)| {
                profile.width = profile.width.clamp(1, 16);
                (lang, profile)
            })
            .collect();
        self.chrome.light.validate();
        self.chrome.dark.validate();
        self.tab_max_label = self.tab_max_label.min(256);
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
        self.recent_label_max = self.recent_label_max.min(512);
        self.recent.truncate(self.recent_limit);
        self.folder_mode = self.folder_mode.min(2);
        self.new_eol = self.new_eol.filter(|&n| n <= 2);
        self.new_encoding = self.new_encoding.min(Encoding::ALL.len() - 1);
        self.new_language = self.new_language.take().filter(|s| s.len() <= 64);
        self.completion_chars = self.completion_chars.clamp(1, 8);
        self.auto_pairs.validate();
        self.backup_secs = self.backup_secs.clamp(2, 300);
        self.caret_blink = self.caret_blink.min(2000);
        self.line_frame_width = self.line_frame_width.clamp(1, 4);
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

    fn indentation_preferences(&mut self, ui: &mut Ui<'_>) -> bool {
        let english = self.prefs.english;
        let t = |zh, en| if english { en } else { zh };
        let mut languages = vec![
            (String::new(), t("默认", "Default").to_owned()),
            ("text".into(), t("普通文本", "Normal Text").to_owned()),
        ];
        let mut syntax: Vec<_> = self
            .plugins
            .languages()
            .filter(|lang| lang.id != "text")
            .map(|lang| (lang.id.to_owned(), crate::menu::language_label(lang.id)))
            .collect();
        syntax.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        syntax.dedup_by(|a, b| a.0 == b.0);
        languages.extend(syntax);
        if !languages
            .iter()
            .any(|(id, _)| *id == self.indentation_language)
        {
            self.indentation_language.clear();
        }
        let language_choices: Vec<_> = languages
            .iter()
            .map(|(id, label)| (id.clone(), label.as_str()))
            .collect();
        ui.text(t("缩进配置适用于", "Indentation profile for"))
            .muted();
        ui.select(&mut self.indentation_language, &language_choices);
        let selected = &self.indentation_language;
        let mut changed = false;
        let global = selected.is_empty();
        let mut inherit = !global && !self.prefs.language_indentation.contains_key(selected);
        if !global
            && ui
                .checkbox(&mut inherit, t("使用默认值", "Use default values"))
                .changed()
        {
            let profile = (!inherit).then(|| self.prefs.default_indentation());
            self.prefs.set_indentation(selected, profile);
            changed = true;
        }
        let mut profile = self.prefs.indentation_for(selected);
        ui.text(t("制表宽度", "Tab width")).muted();
        if inherit {
            // Present resolved defaults without creating an override.
            ui.text(format!("{}", profile.width));
            ui.text(if profile.spaces {
                t("按 Tab 插入空格", "Insert spaces for Tab")
            } else {
                t("按 Tab 插入制表符", "Insert tab characters")
            });
            ui.text(if profile.auto_indent {
                t("自动缩进：开", "Auto-indent: on")
            } else {
                t("自动缩进：关", "Auto-indent: off")
            });
        } else {
            let mut edited = ui
                .number_input(&mut profile.width, 1usize..=16)
                .w(100)
                .small()
                .changed();
            edited |= ui
                .checkbox(
                    &mut profile.spaces,
                    t("按 Tab 插入空格", "Insert spaces for Tab"),
                )
                .changed();
            edited |= ui
                .checkbox(&mut profile.auto_indent, t("自动缩进", "Auto-indent"))
                .changed();
            if edited {
                self.prefs.set_indentation(selected, Some(profile));
                changed = true;
            }
        }
        ui.text(t(
            "只影响显示与后续编辑，不会转换已有空格或制表符。",
            "Affects display and future edits without converting existing whitespace.",
        ))
        .muted()
        .text_sm();
        changed
    }

    pub(crate) fn leave_preferences(&mut self, ui: &mut Ui<'_>) {
        self.preference_query.clear();
        self.modal = crate::app::Modal::None;
        self.show_modal = false;
        ui.clear_focus();
        self.editor_focus();
        ui.request_repaint();
    }

    pub(crate) fn preferences_route(&mut self, ui: &mut Ui<'_>) {
        if std::mem::take(&mut self.show_modal) {
            ui.clear_focus();
        }
        let mut theme = ui.theme();
        theme.radius = 6.;
        theme.radius_sm = 4.;
        theme.control_height_sm = 29.;
        theme.muted = theme.surface.mix(theme.foreground, 0.11);
        let back = ui.with_theme(theme, |ui| self.preferences_view(ui));
        if back || ui.key_pressed(Key::Escape) {
            self.leave_preferences(ui);
        }
    }

    fn preferences_view(&mut self, ui: &mut Ui<'_>) -> bool {
        let english = self.prefs.english;
        let t = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let mut changed = false;
        let mut search_changed = false;
        let mut scroll_changed = false;
        let mut surface_changed = false;
        let mut back = false;
        let (w, h) = ui.window_size();
        let narrow = w < 540.;
        let sidebar_width = if narrow {
            150.
        } else if w < 740. {
            206.
        } else {
            228.
        };
        let pad = if narrow {
            12.
        } else if w < 740. {
            16.
        } else {
            30.
        };
        let compact = w - sidebar_width < 570.;
        let colors = ui.theme();
        let shell = colors.surface.mix(colors.foreground, 0.028);
        let rail = colors.surface.mix(colors.foreground, 0.058);
        ui.row().fill().bg(shell).children(|ui| {
            ui.column().w(sidebar_width).h_fill().bg(rail).p(10).gap(7).children(|ui| {
                ui.row().px(1).children(|ui| {
                    back = ui.button(t("返回", "Back")).ghost().small().icon(IconName::ArrowLeft).clicked();
                });
                let query = ui.text_input(&mut self.preference_query)
                    .w_fill().small().icon(IconName::Search).clearable().max_length(100)
                    .aria_label(t("搜索设置", "Search settings"))
                    .placeholder(t("搜索设置", "Find a setting")).response();
                let matches = preference_matches(&self.preference_query);
                if ui.key_pressed_on(&query, Key::Enter) && let Some(&page) = matches.first() {
                    self.preference_page = page;
                    ui.clear_focus();
                }
                {
                    let nav_h = (h - 87.).max(68.);
                    ui.scroll().w_fill().h(nav_h).scrollbar_gutter().children(|ui| {
                        ui.column().w_fill().gap(2).children(|ui| {
                            for (group, title) in GROUPS.iter().enumerate() {
                                let list = matches.iter().copied()
                                    .filter(|&i| SECTIONS[i].group == group).collect::<Vec<_>>();
                                if list.is_empty() { continue; }
                                if self.preference_query.trim().is_empty() {
                                    ui.sidebar_label(t(title.0, title.1));
                                }
                                for page in list {
                                    let section = SECTIONS[page];
                                    ui.key(page, |ui| {
                                        ui.row().w_fill().items_center().gap(1).children(|ui| {
                                            let selected = self.preference_page == page;
                                            ui.canvas(3., 28.).pointer_events_none().paint(|p| {
                                                if selected {
                                                    p.rounded(Rect::new(0., 6., 3., 16.), 1.5, colors.accent);
                                                }
                                            });
                                            ui.sidebar_item(&mut self.preference_page, page, t(section.zh, section.en))
                                                .icon(section.icon).response();
                                        });
                                    });
                                }
                            }
                            if matches.is_empty() {
                                ui.text(t("未找到匹配的设置", "No matching settings")).muted().text_sm().line_clamp(2);
                            }
                        });
                    });
                }
            });
            ui.canvas(1., h).pointer_events_none().paint(|p| {
                p.rect(Rect::new(0., 0., 1., h), colors.border);
            });
            ui.key(self.preference_page, |ui| {
                ui.scroll().w_fill().h(h).scrollbar_gutter().children(|ui| {
                    ui.column().w_fill().max_w(1050.).px(pad).py(pad).gap(13).children(|ui| {
                        let section = SECTIONS[self.preference_page];
                        ui.text(t(section.zh, section.en)).text_size(26).font_semibold().line_clamp(1);
                        ui.text(t(section.hint_zh, section.hint_en)).muted().line_clamp(2);
                        ui.column().w_fill().bg(colors.surface).bordered().rounded(9).p(14).gap(10).children(|ui| {
                        macro_rules! check {
                            ($field:ident,$zh:literal,$en:literal) => {
                                changed |= preference_switch(
                                    ui,
                                    &mut self.prefs.$field,
                                    t($zh, $en),
                                    None,
                                );
                            };
                        }
                        macro_rules! number {
                            ($field:ident,$range:expr,$zh:literal,$en:literal) => {
                                let label = t($zh, $en);
                                changed |= ui.row().w_fill().items_center().gap(9).children(|ui| {
                                    ui.text(label).w_fill().line_clamp(2);
                                    ui.number_input(&mut self.prefs.$field, $range)
                                        .w(100)
                                        .small()
                                        .aria_label(label)
                                        .changed()
                                });
                            };
                        }
                        match self.preference_page {
                            14 => {
                                use crate::file_watch::Mode;
                                ui.text(t("文档切换器", "Document Switcher")).muted();
                                check!(
                                    document_switcher_enabled,
                                    "用 Ctrl+Tab 显示文档切换器",
                                    "Show switcher with Ctrl+Tab"
                                );
                                if self.prefs.document_switcher_enabled {
                                    check!(
                                        document_switcher_mru,
                                        "按最近使用排序",
                                        "Use most recently used order"
                                    );
                                }
                                ui.separator();
                                ui.text(t("文件状态自动检测", "File Status Auto-Detection"))
                                    .muted();
                                changed |= ui
                                    .select(
                                        &mut self.prefs.file_watch_mode,
                                        &[
                                            (Mode::Off, t("关闭", "Disabled")),
                                            (Mode::Active, t("仅当前文档", "Active document only")),
                                            (Mode::All, t("所有打开的文档", "All open documents")),
                                        ],
                                    )
                                    .changed();
                                if self.prefs.file_watch_mode != Mode::Off {
                                    check!(
                                        file_watch_silent,
                                        "没有本地修改时静默重新载入",
                                        "Reload silently only when there are no unsaved edits"
                                    );
                                    check!(
                                        file_watch_tail,
                                        "重新载入后转到最后一行",
                                        "Go to last line after reloading"
                                    );
                                }
                            }
                            0 => changed |= self.general_preferences_rows(ui, narrow),
                            1 => self.theme_preferences(ui, compact, narrow),
                            2 => {
                                check!(toolbar, "显示工具栏", "Show toolbar");
                                ui.separator();
                                ui.text(t("标签栏", "Tab Bar")).font_semibold();
                                check!(show_tabs, "显示标签栏", "Show tab bar");
                                check!(tab_vertical, "左侧纵向标签", "Vertical tabs on the left");
                                check!(tab_multiline, "多行标签", "Wrap tabs into multiple rows");
                                if !self.prefs.tab_vertical {
                                    check!(tabs_bottom, "底部显示标签", "Place tabs at the bottom");
                                }
                                check!(tab_bar_locked, "锁定标签拖动", "Lock tab bar dragging");
                                check!(tab_middle_close, "中键关闭标签", "Middle-click closes tab");
                                check!(tab_double_close, "双击关闭标签", "Double-click closes tab");
                                check!(
                                    exit_on_last_tab,
                                    "关闭最后一个文件时退出",
                                    "Exit when last document closes"
                                );
                                number!(
                                    tab_max_label,
                                    0usize..=256,
                                    "标签名长度（0 不限制）",
                                    "Max. tab label length (0: no limit)"
                                );
                                ui.separator();
                                ui.text(t("标签控件", "Tab Controls")).font_semibold();
                                check!(
                                    tab_close_button,
                                    "显示标签关闭按钮",
                                    "Show tab close buttons"
                                );
                                check!(
                                    tab_pin_controls,
                                    "显示标签固定控件",
                                    "Show tab pin controls"
                                );
                                if self.prefs.tab_pin_controls {
                                    check!(
                                        tab_pinned_icon_only,
                                        "仅对固定标签显示图钉",
                                        "Show a pin only on pinned tabs"
                                    );
                                }
                                if self.prefs.tab_close_button || self.prefs.tab_pin_controls {
                                    check!(
                                        tab_buttons_on_inactive,
                                        "总是显示未选中标签的按钮",
                                        "Always show buttons on inactive tabs"
                                    );
                                }
                                ui.separator();
                                surface_changed |= self.chrome_preferences(ui);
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
                                    changed = true;
                                }
                                number!(
                                    line_gap,
                                    0usize..=12,
                                    "行间距（像素）",
                                    "Line spacing (px)"
                                );
                            }
                            4 => {
                                check!(wrap, "自动换行", "Word wrap");
                                scroll_changed |= ui
                                    .checkbox(
                                        &mut self.prefs.scroll_beyond_end,
                                        t("允许滚动超过最后一行", "Scroll beyond the last line"),
                                    )
                                    .changed();
                                ui.text(t("当前行指示", "Current line indicator")).muted();
                                let mut indicator = self.prefs.current_line_indicator();
                                if ui
                                    .select(
                                        &mut indicator,
                                        &[
                                            (CurrentLine::None, t("不显示", "None")),
                                            (
                                                CurrentLine::Background,
                                                t("背景高亮", "Highlight background"),
                                            ),
                                            (CurrentLine::Frame, t("边框", "Frame")),
                                        ],
                                    )
                                    .changed()
                                {
                                    self.prefs.current_line = Some(indicator);
                                    surface_changed = true;
                                }
                                if indicator == CurrentLine::Frame {
                                    ui.text(t("边框宽度（像素）", "Frame width (px)")).muted();
                                    surface_changed |= ui
                                        .number_input(&mut self.prefs.line_frame_width, 1usize..=4)
                                        .w(100)
                                        .small()
                                        .changed();
                                }
                                ui.text(t("光标宽度与形状", "Caret width and shape"))
                                    .muted();
                                surface_changed |= ui
                                    .select(
                                        &mut self.prefs.caret_shape,
                                        &[
                                            (CaretShape::Thin, "1 px"),
                                            (CaretShape::Medium, "2 px"),
                                            (CaretShape::Thick, "3 px"),
                                            (CaretShape::Block, t("方块（选区内）", "Block")),
                                            (
                                                CaretShape::BlockAfter,
                                                t("方块（选区后）", "Block after"),
                                            ),
                                            (
                                                CaretShape::Hidden,
                                                t("0 px（隐藏）", "0 px (hidden)"),
                                            ),
                                        ],
                                    )
                                    .changed();
                                ui.text(t(
                                    "光标闪烁周期（毫秒，0 为常亮）",
                                    "Caret blink interval (ms, 0 for steady)",
                                ))
                                .muted();
                                surface_changed |= ui
                                    .number_input(&mut self.prefs.caret_blink, 0usize..=2000)
                                    .w(100)
                                    .small()
                                    .changed();
                                check!(
                                    copy_cut_line,
                                    "无选区时复制或剪切整行",
                                    "Copy or cut the current line without a selection"
                                );
                                surface_changed |= ui
                                    .checkbox(
                                        &mut self.prefs.keep_right_click_selection,
                                        t(
                                            "在选区外右键时保留选区",
                                            "Keep selection when right-clicking outside it",
                                        ),
                                    )
                                    .changed();
                                ui.text(t("自动换行缩进", "Wrapped line indentation"))
                                    .muted();
                                surface_changed |= ui
                                    .select(
                                        &mut self.prefs.wrap_indent,
                                        &[
                                            (WrapIndent::Default, t("默认", "Default")),
                                            (
                                                WrapIndent::Align,
                                                t("与原行对齐", "Align to original indentation"),
                                            ),
                                            (
                                                WrapIndent::Indent,
                                                t("多缩进一级", "Indent one level"),
                                            ),
                                        ],
                                    )
                                    .changed();
                                ui.text(t("换行符显示样式", "End-of-line marker style"))
                                    .muted();
                                surface_changed |= ui
                                    .select(
                                        &mut self.prefs.eol_marker_style,
                                        &[
                                            (EolMarkerStyle::Badge, t("标记框", "Badge")),
                                            (EolMarkerStyle::Plain, t("纯文本", "Plain text")),
                                        ],
                                    )
                                    .changed();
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
                                let mut eol = self.prefs.new_line_ending_index();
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
                                check!(
                                    blank_tab_at_startup,
                                    "启动时额外创建一个空白标签",
                                    "Open an additional blank tab at startup"
                                );
                                check!(
                                    untitled_first_line,
                                    "用首行作为未命名标签的名称",
                                    "Use first line as the untitled tab name"
                                );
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
                                    recent_in_submenu,
                                    "在最近文件子菜单中显示",
                                    "Show recent files in a submenu"
                                );
                                number!(
                                    recent_label_max,
                                    0usize..=512,
                                    "菜单标签长度（0 不限制）",
                                    "Recent file label length (0: no limit)"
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
                                changed |= preference_switch(
                                    ui,
                                    &mut self.prefs.restore_drafts_on_exit,
                                    t("退出时保留未保存的草稿", "Keep unsaved drafts on exit"),
                                    Some(t(
                                        "下次启动恢复，不写入原文件。关闭单个标签仍会询问。",
                                        "Restore on the next launch without writing to the original files. Closing a tab still asks.",
                                    )),
                                );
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
                                ui.separator();
                                ui.text(t("自动插入成对字符", "Auto-insert matching pairs"))
                                    .font_semibold();
                                ui.row().gap(12).children(|ui| {
                                    for ((open, close), enabled) in crate::auto_pairs::STANDARD
                                        .into_iter()
                                        .zip(self.prefs.auto_pairs.standard.iter_mut())
                                    {
                                        changed |= ui
                                            .checkbox(enabled, format!("{open}{close}"))
                                            .changed();
                                    }
                                });
                                ui.text(t(
                                    "自定义（每格一个字符）",
                                    "Custom pairs (one character each)",
                                ))
                                .muted()
                                .text_sm();
                                for [open, close] in &mut self.prefs.auto_pairs.custom {
                                    ui.row().gap(6).children(|ui| {
                                        changed |= ui
                                            .text_input(open)
                                            .w(90)
                                            .small()
                                            .max_length(1)
                                            .placeholder(t("左侧", "Opening"))
                                            .changed();
                                        changed |= ui
                                            .text_input(close)
                                            .w(90)
                                            .small()
                                            .max_length(1)
                                            .placeholder(t("右侧", "Closing"))
                                            .changed();
                                    });
                                }
                                changed |= ui
                                    .checkbox(
                                        &mut self.prefs.auto_pairs.markup,
                                        t(
                                            "自动关闭 HTML / XML 标签",
                                            "Close HTML / XML tags automatically",
                                        ),
                                    )
                                    .changed();
                            }
                            12 => {
                                check!(
                                    print_selection_default,
                                    "有选区时默认只打印选区",
                                    "Default to printing selected text"
                                );
                            }
                            13 => changed |= self.indentation_preferences(ui),
                            15 => {
                                ui.text(format!("NotepadCP {}", env!("CARGO_PKG_VERSION"))).font_semibold();
                                ui.text(t("使用 MIT 许可证。基于 Rust 与 CPUI。", "MIT-licensed. Built with Rust and CPUI.")).muted().line_clamp(2);
                                ui.separator();
                                if let Some(link) = self.project_links(ui) {
                                    self.open_project_link(link);
                                }
                                if !self.message.is_empty() {
                                    ui.text(&self.message).muted().text_sm().line_clamp(2);
                                }
                            }
                            _ => {}
                        }
                        });
                    });
                });
            });
        });
        if surface_changed {
            // Paint and pointer preferences apply without resetting scroll or focus.
            self.prefs.validate_extra();
            self.changed_settings = true;
        }
        if scroll_changed {
            // The pane updates its scroll limits each frame. Do not reveal
            // the caret and jump to a different part of the document.
            self.changed_settings = true;
        }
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
        back
    }

    fn general_preferences_rows(&mut self, ui: &mut Ui<'_>, narrow: bool) -> bool {
        let english = self.prefs.english;
        let t = |zh, en| if english { en } else { zh };
        ui.text(t("语言", "Language"))
            .text_sm()
            .muted()
            .font_semibold();
        let mut changed = ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text(t("界面语言", "Interface language")).w_fill();
            ui.select(
                &mut self.prefs.english,
                &[(false, "简体中文"), (true, "English")],
            )
            .w(if narrow { 115. } else { 154. })
            .aria_label(t("界面语言", "Interface language"))
            .changed()
        });
        ui.separator();
        ui.text(t("窗口", "Window"))
            .text_sm()
            .muted()
            .font_semibold();
        changed |= preference_switch(
            ui,
            &mut self.prefs.reduce_memory_when_minimized,
            t("最小化时节省内存", "Reduce memory when minimized"),
            Some(t(
                "只释放可重建的显示缓存，恢复窗口时自动重建。",
                "Discard display caches while minimized and rebuild them when you return.",
            )),
        );
        changed |= preference_switch(
            ui,
            &mut self.prefs.menu_bar,
            t("显示菜单栏", "Show menu bar"),
            Some(t(
                "按 F10 可暂时显示。",
                "Press F10 to reveal it temporarily.",
            )),
        );
        changed |= preference_switch(
            ui,
            &mut self.prefs.menu_quick_actions,
            t("显示菜单栏快捷按钮", "Show menu-bar quick actions"),
            None,
        );
        changed |= preference_switch(
            ui,
            &mut self.prefs.status,
            t("显示状态栏", "Show status bar"),
            None,
        );
        changed |= preference_switch(
            ui,
            &mut self.prefs.show_full_title,
            t("标题显示完整路径", "Show full path in title"),
            None,
        );
        if crate::updates::SUPPORTED {
            ui.separator();
            ui.text(t("更新", "Updates"))
                .text_sm()
                .muted()
                .font_semibold();
            changed |= preference_switch(
                ui,
                &mut self.prefs.auto_updates,
                t("自动检查更新", "Automatically check for updates"),
                None,
            );
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notepadcp_core::Eol;
    #[test]
    fn preference_search_matches_localized_controls_without_empty_false_results() {
        assert_eq!(preference_matches("  WRAPPED line indentation "), vec![4]);
        assert!(preference_matches("换行符").contains(&4));
        assert_eq!(preference_matches("tab label length"), vec![2]);
        assert_eq!(preference_matches("草稿"), vec![10]);
        assert_eq!(preference_matches("github template"), vec![15]);
        assert!(preference_matches("this setting does not exist").is_empty());
    }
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
        app.prefs.chrome.light.compact_tabs = true;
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
        assert!(restarted.prefs.chrome.light.compact_tabs);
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

#[cfg(test)]
mod legacy_indentation_tests {
    use super::*;

    #[test]
    fn old_preferences_keep_global_indentation_and_disabled_past_end_scrolling() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(
            temp.path().join("preferences.json"),
            r#"{"tab":7,"spaces":false,"autoindent":false}"#,
        )
        .unwrap();
        let mut preferences = Preferences::read(temp.path());
        let inherited = Indentation {
            width: 7,
            spaces: false,
            auto_indent: false,
        };
        assert_eq!(preferences.indentation_for("rust"), inherited);
        assert_eq!(preferences.indentation_for("text"), inherited);
        assert!(preferences.language_indentation.is_empty());
        assert!(!preferences.scroll_beyond_end);

        preferences.set_indentation(
            "rust",
            Some(Indentation {
                width: 2,
                ..inherited
            }),
        );
        preferences.set_indentation(
            "text",
            Some(Indentation {
                spaces: true,
                ..inherited
            }),
        );
        preferences.set_indentation(
            "",
            Some(Indentation {
                width: 12,
                ..inherited
            }),
        );
        preferences.set_indentation("rust", None);
        assert_eq!(preferences.indentation_for("rust").width, 12);
        assert_eq!(preferences.indentation_for("text").width, 7);
        assert!(preferences.indentation_for("text").spaces);
    }
}

#[derive(Clone, Copy)]
struct Section {
    group: usize,
    zh: &'static str,
    en: &'static str,
    hint_zh: &'static str,
    hint_en: &'static str,
    terms: &'static str,
    icon: IconName,
}

const GROUPS: &[(&str, &str)] = &[
    ("应用", "Application"),
    ("编辑器", "Editor"),
    ("文件与工具", "Files & tools"),
];

macro_rules! section {
    ($group:literal, $zh:literal, $en:literal, $hint_zh:literal, $hint_en:literal, $terms:literal, $icon:ident) => {
        Section {
            group: $group,
            zh: $zh,
            en: $en,
            hint_zh: $hint_zh,
            hint_en: $hint_en,
            terms: $terms,
            icon: IconName::$icon,
        }
    };
}

const SECTIONS: &[Section] = &[
    section!(
        0,
        "常规",
        "General",
        "配置应用界面、标题栏和更新。",
        "Manage the app interface, window title and updates.",
        "语言 状态栏 菜单栏 更新 完整路径 快捷按钮 最小化 内存 缓存 language status menu toolbar title full path quick actions update minimize memory cache",
        Settings
    ),
    section!(
        0,
        "主题",
        "Themes",
        "选择浅色和深色配色，或随系统自动切换。",
        "Choose light and dark palettes or follow your system.",
        "配色 外观 浅色 深色 主题 appearance light dark mode classic modern palette color",
        Palette
    ),
    section!(
        0,
        "工具栏与标签",
        "Toolbar & tabs",
        "自定义工具栏及文档标签的布局和行为。",
        "Customize the toolbar and document tabs.",
        "关闭 纵向 多行 钉 固定 紧凑 标签 锁定 标签名 长度 tab label length pin close toolbar icon compact wrap indicator drag inactive",
        PanelBottom
    ),
    section!(
        1,
        "编辑 1",
        "Editing 1",
        "设置编辑器字体、字号和行距。",
        "Adjust the editor font, size and spacing.",
        "font typography spacing 字体 字号 行距",
        Type
    ),
    section!(
        1,
        "编辑 2",
        "Editing 2",
        "设置光标、当前行、换行与滚动。",
        "Configure caret, current-line, wrapping and scrolling behavior.",
        "cursor caret wrap wrapped indentation line ending marker style blink copy cut frame selection scroll right click 光标 插入 当前行 行尾 换行符 自动换行缩进 选区 滚动 闪烁 边框 复制 剪切",
        FileCode
    ),
    section!(
        1,
        "边距与标记",
        "Margins & marks",
        "控制行号、书签、折叠和参考线。",
        "Choose visible line numbers, margins, bookmarks and guides.",
        "bookmark fold numbers ruler whitespace spaces tabs indentation guides edge column 书签 折叠 行号 标尺 空白 空格 制表符 缩进参考线",
        Bookmark
    ),
    section!(
        2,
        "新建文档",
        "New document",
        "为新文件设置格式、语言和默认命名。",
        "Set the default format, language and name for new files.",
        "encoding format name new eol line ending encoding 编码 命名 默认 换行",
        FilePlus
    ),
    section!(
        2,
        "默认目录",
        "Default directory",
        "选择打开或保存文件时使用的目录。",
        "Choose the starting folder for opening and saving.",
        "open save path folder 目录 路径 保存 打开",
        FolderOpen
    ),
    section!(
        2,
        "最近文件",
        "Recent files",
        "设置最近文档列表和显示方式。",
        "Manage the size and display of your recent file list.",
        "history clear recent submenu inline full path label length 历史 清除 最近 子菜单 文件名 路径 长度",
        History
    ),
    section!(
        2,
        "查找",
        "Searching",
        "调整搜索匹配及目录扫描的默认值。",
        "Adjust default search matching and folder scanning.",
        "regex search find recursive case wrap filter 正则 搜索 匹配 递归 大小写",
        Search
    ),
    section!(
        2,
        "会话与备份",
        "Session & backup",
        "选择要恢复的内容和草稿备份频率。",
        "Choose what to restore and how often drafts are backed up.",
        "session restore backup recovery draft exit unsaved 恢复 备份 草稿 退出 未保存",
        FileArchive
    ),
    section!(
        1,
        "自动补全",
        "Auto-completion",
        "设置建议和自动配对字符。",
        "Configure suggestions and automatic character pairing.",
        "completion prefix pair quotes html 括号 标签 引号 补全",
        Zap
    ),
    section!(
        2,
        "打印",
        "Print",
        "设置编辑器打印默认值。",
        "Choose the editor's printing defaults.",
        "print selection 打印 选区",
        Printer
    ),
    section!(
        1,
        "缩进",
        "Indentation",
        "设置缩进宽度、空格或制表符。",
        "Manage default and per-language indentation.",
        "indent language tab spaces width 缩进 宽度 制表符 空格 语言",
        AlignLeft
    ),
    section!(
        2,
        "杂项",
        "Miscellaneous",
        "调整文档切换和磁盘文件变化检测。",
        "Configure the document switcher and on-disk change detection.",
        "mru switcher reload file history detection 切换 重新载入 监视 文件状态",
        FileConfig
    ),
    section!(
        0,
        "关于",
        "About",
        "查找项目源代码、插件模板和许可证。",
        "Find the source repositories and license information.",
        "github source repository plugin template license 源码 插件 模板 许可",
        Info
    ),
];

const SECTION_ORDER: &[usize] = &[0, 1, 2, 15, 3, 4, 13, 5, 11, 6, 7, 8, 9, 10, 12, 14];

fn preference_matches(query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    let terms = query.split_whitespace().collect::<Vec<_>>();
    SECTION_ORDER
        .iter()
        .copied()
        .filter(|&index| {
            let s = SECTIONS[index];
            let description =
                format!("{} {} {} {} {}", s.zh, s.en, s.hint_zh, s.hint_en, s.terms).to_lowercase();
            terms.iter().all(|term| description.contains(term))
        })
        .collect()
}

fn preference_switch(ui: &mut Ui<'_>, value: &mut bool, label: &str, hint: Option<&str>) -> bool {
    ui.row()
        .w_fill()
        .min_h(32.)
        .items_center()
        .gap(9)
        .children(|ui| {
            ui.column().w_fill().gap(2).children(|ui| {
                ui.text(label).line_clamp(2);
                if let Some(hint) = hint {
                    ui.text(hint).muted().text_sm().line_clamp(2);
                }
            });
            ui.switch(value, "").aria_label(label).changed()
        })
}
