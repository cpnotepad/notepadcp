// SPDX-License-Identifier: MIT
//! User-made data-only syntax rules and the native language editor.
use crate::{app::Editor, menu::language_label, persistence};
use cpui::Ui;
use notepadcp_plugins::{MAX_MANIFEST_BYTES, PluginManager, USER_LANGUAGE_PREFIX, UserLanguage};
use std::{
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const FILE: &str = "user-languages.json";
static ID_SUFFIX: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub(crate) struct UserLanguages {
    pub(crate) entries: Vec<UserLanguage>,
    draft: Draft,
    section: Section,
    pub(crate) pending_remove: Option<String>,
    pub(crate) error: String,
    blocked_file: bool,
}

#[derive(Default)]
struct Draft {
    id: Option<String>,
    name: String,
    extensions: String,
    keywords: String,
    line_comments: String,
    block_starts: String,
    block_ends: String,
    quotes: String,
    case_insensitive: bool,
    disable_numbers: bool,
    operators: String,
    delimiter_starts: String,
    delimiter_ends: String,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Section {
    #[default]
    General,
    Keywords,
    Comments,
    Delimiters,
}

#[derive(Debug)]
pub(crate) enum Choice {
    New,
    Edit(String),
    Apply(String),
    Remove(String),
}

impl From<&UserLanguage> for Draft {
    fn from(rule: &UserLanguage) -> Self {
        Self {
            id: Some(rule.id.clone()),
            name: rule.name.clone(),
            extensions: rule.extensions.join(" "),
            keywords: rule.keywords.iter().cloned().collect::<Vec<_>>().join(" "),
            line_comments: rule.line_comments.join(" "),
            block_starts: rule
                .block_comments
                .iter()
                .map(|p| p[0].as_str())
                .collect::<Vec<_>>()
                .join(" "),
            block_ends: rule
                .block_comments
                .iter()
                .map(|p| p[1].as_str())
                .collect::<Vec<_>>()
                .join(" "),
            quotes: rule.quotes.join(" "),
            case_insensitive: rule.case_insensitive,
            disable_numbers: rule.disable_numbers,
            operators: rule.operators.join(" "),
            delimiter_starts: side(&rule.delimiters, 0),
            delimiter_ends: side(&rule.delimiters, 1),
        }
    }
}

fn side(pairs: &[[String; 2]], i: usize) -> String {
    pairs
        .iter()
        .map(|p| p[i].as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn markers(value: &str) -> Vec<String> {
    value.split_whitespace().map(str::to_owned).collect()
}

fn new_id() -> String {
    let tick = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = ID_SUFFIX.fetch_add(1, Ordering::Relaxed);
    format!("{USER_LANGUAGE_PREFIX}{tick:x}-{sequence:x}")
}

impl Draft {
    fn parse(&self, english: bool) -> Result<UserLanguage, String> {
        let tr = |zh, en| if english { en } else { zh };
        let name = self.name.trim().to_owned();
        let extensions = self
            .extensions
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '，'))
            .map(|value| value.trim_start_matches('.').to_ascii_lowercase())
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>();
        if name.is_empty() || extensions.is_empty() {
            return Err(tr(
                "请输入语言名称和至少一个扩展名。",
                "Enter a name and at least one filename extension.",
            )
            .into());
        }
        let starts = markers(&self.block_starts);
        let ends = markers(&self.block_ends);
        if starts.len() != ends.len() {
            return Err(tr(
                "区块注释的起始符和结束符必须成对。",
                "Block comment starts and ends must form pairs.",
            )
            .into());
        }
        let delimiter_starts = markers(&self.delimiter_starts);
        let delimiter_ends = markers(&self.delimiter_ends);
        if delimiter_starts.len() != delimiter_ends.len() {
            return Err(tr(
                "分隔符的起始符和结束符必须成对。",
                "Delimiter starts and ends must form pairs.",
            )
            .into());
        }
        Ok(UserLanguage {
            id: self.id.clone().unwrap_or_else(new_id),
            name,
            extensions,
            keywords: self
                .keywords
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | '，'))
                .filter(|word| !word.is_empty())
                .map(str::to_owned)
                .collect(),
            case_insensitive: self.case_insensitive,
            line_comments: markers(&self.line_comments),
            block_comments: starts
                .into_iter()
                .zip(ends)
                .map(|(start, end)| [start, end])
                .collect(),
            quotes: markers(&self.quotes),
            operators: markers(&self.operators),
            delimiters: delimiter_starts
                .into_iter()
                .zip(delimiter_ends)
                .map(|(start, end)| [start, end])
                .collect(),
            disable_numbers: self.disable_numbers,
        })
    }
}

impl UserLanguages {
    pub(crate) fn load(&mut self, dir: &Path, plugins: &mut PluginManager) -> Result<(), String> {
        let result = self.read(dir, plugins);
        self.blocked_file = result.is_err();
        result
    }

    fn read(&mut self, dir: &Path, plugins: &mut PluginManager) -> Result<(), String> {
        if !dir.is_absolute() {
            return Ok(());
        }
        let path = dir.join(FILE);
        match std::fs::symlink_metadata(&path) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.to_string()),
        }
        let bytes = persistence::bounded_read(&path, MAX_MANIFEST_BYTES as u64)
            .ok_or("User languages file is not a readable regular file (maximum 256 KiB)")?;
        let entries: Vec<UserLanguage> =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let prepared = plugins
            .prepare_user_languages(&entries)
            .map_err(|e| e.to_string())?;
        plugins.apply_user_languages(prepared);
        self.entries = entries;
        Ok(())
    }

    fn replace(
        &mut self,
        dir: &Path,
        plugins: &mut PluginManager,
        entries: Vec<UserLanguage>,
    ) -> Result<(), String> {
        if self.blocked_file {
            return Err("The existing user languages file could not be read; back it up or correct it before saving new rules".into());
        }
        if !dir.is_absolute() {
            return Err("Cannot locate the configuration directory".into());
        }
        let prepared = plugins
            .prepare_user_languages(&entries)
            .map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec_pretty(&entries).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err("User languages exceed 256 KiB".into());
        }
        let destination = dir.join(FILE);
        match std::fs::symlink_metadata(&destination) {
            Ok(meta) if !meta.is_file() => {
                return Err("User languages file is not a regular file".into());
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        persistence::write(&destination, &bytes).map_err(|e| e.to_string())?;
        plugins.apply_user_languages(prepared);
        self.entries = entries;
        Ok(())
    }

    pub(crate) fn start_edit(&mut self, id: Option<&str>) {
        self.draft = id
            .and_then(|id| self.entries.iter().find(|rule| rule.id == id))
            .map(Draft::from)
            .unwrap_or_default();
        self.section = Section::General;
        self.error.clear();
    }

    pub(crate) fn save_draft(
        &mut self,
        dir: &Path,
        plugins: &mut PluginManager,
        english: bool,
    ) -> Result<String, String> {
        let new_rule = self.draft.parse(english)?;
        let id = new_rule.id.clone();
        let mut entries = self.entries.clone();
        if let Some(rule) = entries.iter_mut().find(|rule| rule.id == id) {
            *rule = new_rule;
        } else {
            entries.push(new_rule);
        }
        self.replace(dir, plugins, entries)?;
        Ok(id)
    }

    pub(crate) fn remove(
        &mut self,
        dir: &Path,
        plugins: &mut PluginManager,
        id: &str,
    ) -> Result<(), String> {
        let entries = self
            .entries
            .iter()
            .filter(|rule| rule.id != id)
            .cloned()
            .collect::<Vec<_>>();
        if entries.len() != self.entries.len() {
            self.replace(dir, plugins, entries)
        } else {
            Ok(())
        }
    }

    pub(crate) fn edit_fields(&mut self, ui: &mut Ui<'_>, english: bool) {
        let tr = |zh, en| if english { en } else { zh };
        ui.text(tr("扩展名、关键字和各组分隔符用空格分开。规则只做本地高亮。", "Separate extensions, keywords and delimiters with spaces. Rules only highlight locally.")).muted();
        let sections = [
            (Section::General, tr("基本", "General")),
            (Section::Keywords, tr("关键字", "Keywords")),
            (Section::Comments, tr("注释与数字", "Comments & Numbers")),
            (
                Section::Delimiters,
                tr("运算符与分隔符", "Operators & Delimiters"),
            ),
        ];
        ui.key("udl-section-tabs", |ui| {
            let buttons = |ui: &mut Ui<'_>| {
                for (section, label) in sections {
                    if ui.key(label, |ui| {
                        let button = ui.button(label).small();
                        let appearance = if self.section == section {
                            button.primary()
                        } else {
                            button.outline()
                        };
                        appearance.clicked()
                    }) {
                        self.section = section;
                    }
                }
            };
            if ui.window_size().0 < 700. {
                ui.column().gap(5).children(buttons);
            } else {
                ui.row().w_fill().gap(5).children(buttons);
            }
        });
        let d = &mut self.draft;
        let height = (ui.window_size().1
            - if ui.window_size().0 < 700. {
                298.
            } else {
                236.
            })
        .clamp(120., 338.);
        let t = ui.theme();
        ui.key(self.section as u8, |ui| {
            ui.scroll()
                .w_fill()
                .h(height)
                .scrollbar_gutter()
                .children(|ui| {
                    ui.column().w_fill().bg(t.surface).bordered().rounded(8).p(12).gap(10)
                        .children(|ui| match self.section {
                            Section::General => {
                                ui.text(tr("文件匹配", "File matching")).font_semibold();
                                input(ui, tr("语言名称", "Language name"), &mut d.name, "Example Script");
                                input(ui, tr("扩展名", "Filename extensions"), &mut d.extensions, "example exs");
                                ui.text(tr(
                                    "没有内置规则匹配时按扩展名自动应用；也可手动应用。",
                                    "Applies to unclaimed extensions automatically, or to any tab you select.",
                                )).text_sm().muted();
                            }
                            Section::Keywords => {
                                ui.text(tr("按词匹配", "Word matching")).font_semibold();
                                ui.textarea(&mut d.keywords).w_fill().multiline(5).mono()
                                    .aria_label(tr("关键字", "Keywords"))
                                    .placeholder("begin end let return");
                                let _ = ui.checkbox(
                                    &mut d.case_insensitive,
                                    tr("关键字忽略 ASCII 大小写", "Ignore ASCII case in keywords"),
                                );
                            }
                            Section::Comments => {
                                ui.text(tr("行注释与区块注释", "Line and block comments")).font_semibold();
                                input(ui, tr("行注释符", "Line comment delimiters"), &mut d.line_comments, "// #");
                                input(ui, tr("区块注释起始符", "Block comment starts"), &mut d.block_starts, "/*");
                                input(ui, tr("区块注释结束符", "Block comment ends"), &mut d.block_ends, "*/");
                                let mut numbers = !d.disable_numbers;
                                let _ = ui.checkbox(&mut numbers, tr("高亮数字", "Highlight numbers"));
                                d.disable_numbers = !numbers;
                            }
                            Section::Delimiters => {
                                ui.text(tr("运算符与字符串", "Operators and strings")).font_semibold();
                                input(ui, tr("运算符", "Operators"), &mut d.operators, "=> == +");
                                input(ui, tr("字符串引号", "String quote delimiters"), &mut d.quotes, "\" '");
                                input(ui, tr("分隔符起始", "Delimiter starts"), &mut d.delimiter_starts, "<%");
                                input(ui, tr("分隔符结束", "Delimiter ends"), &mut d.delimiter_ends, "%>");
                                ui.text(tr("按顺序配对，仅在同一行内匹配。", "Pairs match in order and within a single line."))
                                    .text_sm().muted();
                            }
                        });
                });
        });
    }
}

fn input(ui: &mut Ui<'_>, label: &str, value: &mut String, example: &str) {
    ui.key(label, |ui| {
        ui.text(label).text_sm();
        ui.text_input(value)
            .w_fill()
            .aria_label(label)
            .placeholder(example);
    });
}

impl Editor {
    pub(crate) fn syntax_name(&self, id: &str) -> String {
        self.plugins
            .user_language_name(id)
            .map_or_else(|| language_label(id), str::to_owned)
    }

    pub(crate) fn user_language_list(&self, ui: &mut Ui<'_>) -> Option<Choice> {
        if ui
            .button(self.tr("新建语言…", "New Language…"))
            .primary()
            .small()
            .clicked()
        {
            return Some(Choice::New);
        }
        if crate::markdown::available(&self.plugins) {
            let t = ui.theme();
            let english = self.prefs.english;
            let clicked = ui
                .column()
                .w_fill()
                .bg(t.surface)
                .bordered()
                .rounded(8)
                .p(10)
                .gap(5)
                .children(|ui| {
                    ui.text(self.tr("内置 · Markdown", "Built-in · Markdown"))
                        .font_semibold();
                    ui.text(self.tr(
                        "自动按系统浅深色选择，也可只对当前标签固定配色。",
                        "Uses system light/dark automatically, or fix a preset for this tab.",
                    ))
                    .text_sm()
                    .muted();
                    ui.row().gap(6).children(|ui| {
                        crate::markdown::Preset::ALL
                            .into_iter()
                            .find(|p| ui.button(p.label(english)).small().outline().clicked())
                            .map(|p| Choice::Apply(p.choice().into()))
                    })
                });
            if clicked.is_some() {
                return clicked;
            }
        }
        if self.user_languages.entries.is_empty() {
            ui.text(self.tr(
                "还没有自定义语言。新建后即可为文件应用高亮规则。",
                "No user-defined languages yet. Create one to apply its highlighting to files.",
            ))
            .muted();
            return None;
        }
        let height = (ui.window_size().1 - 264.).clamp(78., 324.);
        ui.scroll()
            .w_fill()
            .h(height)
            .scrollbar_gutter()
            .children(|ui| {
                ui.column().w_fill().gap(6).children(|ui| {
                    for rule in &self.user_languages.entries {
                        let choice = ui.key(&rule.id, |ui| {
                            ui.column().w_fill().gap(3).children(|ui| {
                                ui.text(format!(
                                    "{}  ·  {}",
                                    rule.name,
                                    rule.extensions.join(", ")
                                ))
                                .font_semibold()
                                .w_fill()
                                .truncate();
                                ui.row().gap(6).children(|ui| {
                                    if ui
                                        .button(self.tr("应用到此标签", "Apply to This Tab"))
                                        .small()
                                        .outline()
                                        .clicked()
                                    {
                                        Some(Choice::Apply(rule.id.clone()))
                                    } else if ui
                                        .button(self.tr("编辑…", "Edit…"))
                                        .small()
                                        .ghost()
                                        .clicked()
                                    {
                                        Some(Choice::Edit(rule.id.clone()))
                                    } else if ui
                                        .button(self.tr("删除…", "Delete…"))
                                        .small()
                                        .ghost()
                                        .clicked()
                                    {
                                        Some(Choice::Remove(rule.id.clone()))
                                    } else {
                                        None
                                    }
                                })
                            })
                        });
                        if choice.is_some() {
                            return choice;
                        }
                    }
                    None
                })
            })
    }

    pub(crate) fn remove_user_language(&mut self, id: &str) -> Result<(), String> {
        self.user_languages
            .remove(&self.dir, &mut self.plugins, id)?;
        for tab in &mut self.tabs {
            if tab.language.as_deref() == Some(id) {
                tab.language = None;
            }
        }
        if self.prefs.new_language.as_deref() == Some(id) {
            self.prefs.new_language = None;
        }
        self.apply_settings();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notepadcp_plugins::TokenKind;
    use std::path::PathBuf;

    fn example() -> Draft {
        Draft {
            name: "样例语言".into(),
            extensions: ".Example exs".into(),
            keywords: "begin end 类".into(),
            line_comments: "//".into(),
            block_starts: "/*".into(),
            block_ends: "*/".into(),
            quotes: "\" '".into(),
            case_insensitive: true,
            ..Default::default()
        }
    }

    #[test]
    fn syntax_is_persistent_detectable_and_editable_without_changing_id() {
        let dir = tempfile::tempdir().unwrap();
        let mut local = UserLanguages {
            draft: example(),
            ..Default::default()
        };
        let mut registry = PluginManager::new();
        let id = local.save_draft(dir.path(), &mut registry, false).unwrap();
        let code = "BEGIN 'end' /* block */ 类 // comment";
        let pieces = registry
            .highlight_language(&id, code)
            .into_iter()
            .map(|item| (item.kind, &code[item.range]))
            .collect::<Vec<_>>();
        assert_eq!(
            pieces,
            [
                (TokenKind::Keyword, "BEGIN"),
                (TokenKind::String, "'end'"),
                (TokenKind::Comment, "/* block */"),
                (TokenKind::Keyword, "类"),
                (TokenKind::Comment, "// comment"),
            ]
        );
        assert_eq!(
            registry.detect_language(Path::new("one.EXAMPLE")),
            Some(id.as_str())
        );
        let mut reopened = Editor::open(PathBuf::from(dir.path()), true, vec![]);
        assert_eq!(reopened.syntax_name(&id), "样例语言");
        reopened.user_languages.start_edit(Some(&id));
        reopened.user_languages.draft.keywords = "then".into();
        let changed_id = reopened
            .user_languages
            .save_draft(&reopened.dir, &mut reopened.plugins, false)
            .unwrap();
        assert_eq!(changed_id, id);
        assert_eq!(reopened.plugins.keywords(&id).collect::<Vec<_>>(), ["then"]);
        reopened.set_tab_language(Some(id.clone()));
        reopened.remove_user_language(&id).unwrap();
        assert_eq!(reopened.tab().language, None);
        assert!(reopened.plugins.user_language_name(&id).is_none());
        assert!(
            Editor::open(dir.path().to_path_buf(), true, vec![])
                .user_languages
                .entries
                .is_empty()
        );
    }

    #[test]
    fn invalid_rule_or_failed_save_never_changes_the_loaded_rules() {
        let dir = tempfile::tempdir().unwrap();
        let mut local = UserLanguages {
            draft: example(),
            ..Default::default()
        };
        let mut registry = PluginManager::new();
        let current = local.save_draft(dir.path(), &mut registry, true).unwrap();
        let saved = std::fs::read(dir.path().join(FILE)).unwrap();
        local.draft.block_ends.clear();
        assert!(local.save_draft(dir.path(), &mut registry, true).is_err());
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), saved);
        local.draft = example();
        assert!(local.save_draft(dir.path(), &mut registry, true).is_err());
        local.start_edit(Some(&current));
        local.draft.extensions = "rs".into();
        assert_eq!(
            local.save_draft(dir.path(), &mut registry, true).unwrap(),
            current
        );
        assert_eq!(registry.detect_language(Path::new("file.rs")), Some("rust"));
        std::fs::remove_file(dir.path().join(FILE)).unwrap();
        std::fs::create_dir(dir.path().join(FILE)).unwrap();
        assert!(local.remove(dir.path(), &mut registry, &current).is_err());
        assert!(registry.user_language_name(&current).is_some());
    }
}
