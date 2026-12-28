//! Find, replace, mark, and folder-search UI.
use crate::{
    app::{Editor, SearchMode},
    files::Picker,
    search_dialect::{self, Dialect},
    workspace::{self, Hit},
};
use cpui::{Key, Ui};
use notepadcp_core::SearchOptions;
use regex::{Regex, RegexBuilder};
use std::{collections::BTreeSet, ops::Range, path::PathBuf, sync::OnceLock};

pub(crate) const QUERY_MAX: usize = 4096;
/// Batch mutation guard, not a limit on read-only document search.
pub(crate) const REPLACE_DOC_MAX: usize = 8 * 1024 * 1024;
const LOCAL_MAX: usize = 5_000;
const PAGE: usize = 100;
pub(crate) const REPLACE_MAX: usize = 32 * 1024 * 1024;
pub(crate) const OPEN_BYTES: usize = 64 * 1024 * 1024;
pub(crate) const OPEN_DOCS: usize = 1000;
pub(crate) const SCOPED_EDITS: usize = 2048;

#[derive(Clone)]
pub struct SelectionScope {
    pub id: u64,
    pub revision: u64,
    stamp: u64,
    pub range: Range<usize>,
    pub reversed: bool,
}

// Reloading may preserve the tab ID but reset the document's internal revision.
fn content_stamp(value: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}
fn within(r: &Range<usize>, scope: &Range<usize>) -> bool {
    r.start >= scope.start && r.end <= scope.end
}
fn buffer_hits(
    tab: &crate::app::Tab,
    regex: &Regex,
    options: SearchOptions,
    max: usize,
) -> (Vec<Hit>, bool) {
    let path = tab
        .doc
        .path()
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| PathBuf::from(&tab.name));
    let text = tab.doc.text();
    let buffer = Some((tab.id, tab.doc.revision(), content_stamp(text)));
    let mut matches = regex
        .find_iter(text)
        .filter(|m| allowed(text, &m.range(), options));
    let hits = matches
        .by_ref()
        .take(max)
        .map(|m| {
            let line = tab.doc.line_index(m.start());
            Hit {
                path: path.clone(),
                buffer,
                range: m.range(),
                line,
                preview: tab.doc.line(line).chars().take(240).collect(),
            }
        })
        .collect();
    (hits, matches.next().is_some())
}

#[derive(Clone, Copy)]
enum Command {
    Next,
    Previous,
    LocalAll,
    Count,
    OpenTabs,
    ReplaceNext,
    ReplaceAll,
    ReplaceOpen,
    Files,
    Mark,
    Clear,
    Browse,
    Cancel,
    Close,
}

fn word(c: char) -> bool {
    static WORD: OnceLock<Regex> = OnceLock::new();
    WORD.get_or_init(|| Regex::new(r"^\w$").unwrap())
        .is_match(c.encode_utf8(&mut [0; 4]))
}
pub(crate) fn allowed(text: &str, r: &Range<usize>, options: SearchOptions) -> bool {
    !options.whole_word
        || (!text[..r.start].chars().next_back().is_some_and(word)
            && !text[r.end..].chars().next().is_some_and(word))
}
fn regex_for(query: &str, options: SearchOptions) -> Result<Regex, regex::Error> {
    let expression = if options.regex {
        query.to_owned()
    } else {
        regex::escape(query)
    };
    RegexBuilder::new(&expression)
        .case_insensitive(!options.case_sensitive)
        .crlf(true)
        .multi_line(true)
        .size_limit(8 * 1024 * 1024)
        .build()
}
fn scan_in<'a, T>(
    text: &'a str,
    scope: Range<usize>,
    mut next: impl FnMut(usize) -> Option<(Range<usize>, T)> + 'a,
) -> impl Iterator<Item = (Range<usize>, T)> + 'a {
    let mut at = scope.start;
    let mut last_match_end = None;
    std::iter::from_fn(move || {
        while at <= scope.end {
            let (r, item) = next(at)?;
            if r.start > scope.end {
                return None;
            }
            if r.is_empty() {
                at = r.end + text[r.end..].chars().next().map_or(1, char::len_utf8);
                if last_match_end == Some(r.end) {
                    continue;
                }
            } else {
                at = r.end;
            }
            last_match_end = Some(r.end);
            if within(&r, &scope) {
                return Some((r, item));
            }
        }
        None
    })
}
fn bounded_in(
    text: &str,
    regex: &Regex,
    options: SearchOptions,
    scope: Range<usize>,
) -> (Vec<Range<usize>>, bool) {
    let mut iter = scan_in(text, scope, |at| {
        regex.find_at(text, at).map(|m| (m.range(), ()))
    })
    .map(|(r, ())| r)
    .filter(|r| allowed(text, r, options));
    let out = iter.by_ref().take(LOCAL_MAX).collect();
    (out, iter.next().is_some())
}

impl Editor {
    pub fn search_dialect(&self) -> Dialect {
        if self.search.options.regex {
            Dialect::Regex
        } else if self.search.extended {
            Dialect::Extended
        } else {
            Dialect::Normal
        }
    }

    pub fn set_search_dialect(&mut self, dialect: Dialect) {
        self.search.options.regex = dialect == Dialect::Regex;
        self.search.extended = dialect == Dialect::Extended;
        self.prefs.search_dialect = dialect;
        self.search.feedback.clear();
        self.changed_settings = true;
    }

    fn set_literal_search(&mut self, value: &str) -> bool {
        let mut dialect = self.search_dialect();
        if dialect == Dialect::Normal && value.contains(['\r', '\n']) {
            dialect = Dialect::Extended;
        }
        let field = search_dialect::encode_literal(value, dialect);
        if field.len() > QUERY_MAX {
            return false;
        }
        if self.search_dialect() != dialect {
            self.set_search_dialect(dialect);
        }
        self.search.value = field;
        true
    }

    pub(crate) fn extended_operand(&mut self, value: &str, is_replacement: bool) -> Option<String> {
        match search_dialect::decode(value) {
            Ok(value) => Some(value),
            Err(err) => {
                let report = match (self.prefs.english, is_replacement) {
                    (true, true) => format!("Invalid replacement escape: {err}"),
                    (true, false) => format!("Invalid search escape: {err}"),
                    (false, true) => "替换内容的转义格式无效，文档未修改".into(),
                    (false, false) => "查找内容的转义格式无效".into(),
                };
                self.search.feedback = report.clone();
                self.notify(report);
                None
            }
        }
    }

    pub fn start_search(&mut self, mode: SearchMode) {
        self.search.mode = mode;
        self.search.feedback.clear();
        if mode == SearchMode::Hidden {
            self.search.focus = false;
            self.search.selection_scope = None;
            self.focus_editor = true;
            return;
        }
        let selection = self.doc().selected_text();
        if !selection.is_empty() && selection.len() <= QUERY_MAX {
            let selection = selection.to_owned();
            self.set_literal_search(&selection);
        }
        self.search.focus = true;
        self.focus_editor = false;
        if mode == SearchMode::Files && self.search.files.is_empty() {
            let p = self
                .workspace
                .root
                .as_deref()
                .or_else(|| self.doc().path().and_then(|p| p.parent()));
            if let Some(p) = p {
                self.search.files = p.to_string_lossy().into_owned();
            }
        }
    }
    pub fn find_next(&mut self, backwards: bool) {
        if self.search.value.is_empty() {
            self.start_search(SearchMode::Find);
            return;
        }
        let Some((query, options, _)) = self.checked_query() else {
            return;
        };
        match self.doc().find(&query, options, backwards) {
            Ok(Some(range)) => {
                let _ = self.doc_mut().set_selection(range.start, range.end);
                self.tab_mut().reveal();
                self.message.clear();
            }
            Ok(None) => self.notify(self.tr("没有更多匹配项", "No further matches")),
            Err(e) => self.notify(e.to_string()),
        }
    }
    pub fn find_selection(&mut self, backwards: bool) {
        let selected = self.doc().selected_text();
        let value = if selected.is_empty() {
            let range = self.doc().word_range(self.doc().cursor());
            &self.doc().text()[range]
        } else {
            selected
        };
        if value.is_empty() || value.len() > QUERY_MAX {
            self.find_next(backwards);
            return;
        }
        let value = value.to_owned();
        if self.set_literal_search(&value) {
            self.find_next(backwards);
        } else {
            self.notify(self.tr(
                "选中文字太长，无法查找",
                "The selected text is too long to search",
            ));
        }
    }
    pub(crate) fn checked_query(&mut self) -> Option<(String, SearchOptions, Regex)> {
        if self.search.value.is_empty() {
            self.notify(self.tr("请输入查找内容", "Enter something to find"));
            return None;
        }
        if self.search.value.len() > QUERY_MAX {
            self.notify(self.tr("查找内容过长", "Search query is too long"));
            return None;
        }
        let raw = self.search.value.clone();
        let mut options = self.search.options;
        let query = match self.search_dialect() {
            Dialect::Normal => raw,
            Dialect::Extended => self.extended_operand(&raw, false)?,
            Dialect::Regex => {
                options.whole_word = false;
                if self.search.dot_all {
                    format!("(?s){raw}")
                } else {
                    raw
                }
            }
        };
        match regex_for(&query, options) {
            Ok(r) => Some((query, options, r)),
            Err(e) => {
                self.notify(format!(
                    "{}: {e}",
                    self.tr("无效的搜索表达式", "Invalid search expression")
                ));
                None
            }
        }
    }

    pub fn search_bar(&mut self, ui: &mut Ui<'_>) {
        if self.modal == crate::app::Modal::None
            && self.picker.is_none()
            && ui.key_pressed(Key::Escape)
        {
            self.start_search(SearchMode::Hidden);
            ui.clear_focus();
            return;
        }
        let theme = ui.theme();
        let panel = self.skin().modern.map_or(theme.surface, |p| p.panel);
        let eng = self.prefs.english;
        let t = |zh: &'static str, en: &'static str| if eng { en } else { zh };
        let mode = self.search.mode;
        let mut change_mode = None;
        let mut command = None;
        let has_query = !self.search.value.is_empty();
        let ro = self.tab().read_only;
        let pending = self.search.job.is_some();
        let focus = std::mem::take(&mut self.search.focus) && self.picker.is_none();
        ui.key("notepadcp.search", |ui| {
            ui.column()
                .w_fill()
                .bg(panel)
                .px(10)
                .py(6)
                .gap(4)
                .children(|ui| {
                    ui.row().w_fill().gap(3).items_center().children(|ui| {
                        for (item, label) in [
                            (SearchMode::Find, t("查找", "Find")),
                            (SearchMode::Replace, t("替换", "Replace")),
                            (SearchMode::Files, t("在文件中查找", "Find in Files")),
                            (SearchMode::Mark, t("标记", "Mark")),
                        ] {
                            let btn = ui.button(label).small();
                            if (if item == mode {
                                btn.primary()
                            } else {
                                btn.ghost()
                            })
                            .clicked()
                            {
                                change_mode = Some(item);
                            }
                        }
                        ui.row().w_fill().children(|_| {});
                        if ui
                            .button("×")
                            .small()
                            .ghost()
                            .aria_label(t("关闭查找", "Close search"))
                            .clicked()
                        {
                            command = Some(Command::Close);
                        }
                    });
                    ui.row().w_fill().gap(5).items_center().children(|ui| {
                        let input = ui
                            .text_input(&mut self.search.value)
                            .small()
                            .w_fill()
                            .max_length(QUERY_MAX)
                            .placeholder(t("输入要查找的内容", "Find what"))
                            .aria_label(t("查找内容", "Find what"))
                            .response();
                        if input.changed() {
                            self.search.feedback.clear();
                        }
                        if focus {
                            ui.focus(&input);
                            if !self.search.value.is_empty() {
                                ui.select_text(&input, 0..self.search.value.len());
                            }
                        }
                        if input.clicked() || input.focused() {
                            self.focus_editor = false;
                        }
                        if input.submitted() {
                            command = Some(match mode {
                                SearchMode::Files => Command::Files,
                                SearchMode::Mark => Command::Mark,
                                _ => Command::Next,
                            });
                        }
                        if matches!(mode, SearchMode::Find | SearchMode::Replace) {
                            if ui
                                .button("↑")
                                .small()
                                .ghost()
                                .aria_label(t("查找上一个", "Find previous"))
                                .tooltip(t("上一个 · Shift+F3", "Previous · Shift+F3"))
                                .disabled(!has_query)
                                .clicked()
                            {
                                command = Some(Command::Previous);
                            }
                            if ui
                                .button(t("下一个", "Next"))
                                .small()
                                .primary()
                                .tooltip("F3")
                                .disabled(!has_query)
                                .clicked()
                            {
                                command = Some(Command::Next);
                            }
                            if ui
                                .button(t("全部查找", "Find All"))
                                .small()
                                .outline()
                                .disabled(!has_query)
                                .clicked()
                            {
                                command = Some(Command::LocalAll);
                            }
                        }
                        if mode == SearchMode::Mark {
                            if ui
                                .button(t("标记全部", "Mark All"))
                                .small()
                                .primary()
                                .disabled(!has_query)
                                .clicked()
                            {
                                command = Some(Command::Mark);
                            }
                            if ui
                                .button(t("清除标记", "Clear Marks"))
                                .small()
                                .ghost()
                                .disabled(self.search.marked.is_empty())
                                .clicked()
                            {
                                command = Some(Command::Clear);
                            }
                        }
                    });
                    if matches!(mode, SearchMode::Find | SearchMode::Replace) {
                        ui.flow().gap(5).children(|ui| {
                            if ui
                                .button(t("计数", "Count"))
                                .small()
                                .outline()
                                .disabled(!has_query)
                                .clicked()
                            {
                                command = Some(Command::Count);
                            }
                            if ui
                                .button(t("查找所有打开的文档", "Find All in Open Documents"))
                                .small()
                                .outline()
                                .disabled(!has_query)
                                .clicked()
                            {
                                command = Some(Command::OpenTabs);
                            }
                        });
                    }
                    if mode == SearchMode::Replace {
                        ui.row().w_fill().gap(5).items_center().children(|ui| {
                            let response = ui
                                .text_input(&mut self.search.replacement)
                                .small()
                                .w_fill()
                                .max_length(QUERY_MAX)
                                .placeholder(t("替换为（可留空）", "Replace with (may be empty)"))
                                .aria_label(t("替换内容", "Replacement"))
                                .response();
                            if response.clicked() || response.focused() {
                                self.focus_editor = false;
                            }
                            if response.submitted() {
                                command = Some(Command::ReplaceNext);
                            }
                            if ui
                                .button(t("替换下一个", "Replace Next"))
                                .small()
                                .outline()
                                .disabled(!has_query || ro)
                                .clicked()
                            {
                                command = Some(Command::ReplaceNext);
                            }
                            if ui
                                .button(t("替换全部", "Replace All"))
                                .small()
                                .primary()
                                .disabled(!has_query || ro)
                                .clicked()
                            {
                                command = Some(Command::ReplaceAll);
                            }
                        });
                        if ui
                            .button(t(
                                "在所有已打开的文档中全部替换…",
                                "Replace All in All Opened Documents…",
                            ))
                            .small()
                            .outline()
                            .disabled(!has_query || self.search.selection_scope.is_some())
                            .clicked()
                        {
                            command = Some(Command::ReplaceOpen);
                        }
                    }
                    if mode == SearchMode::Files {
                        ui.row().w_fill().gap(5).items_center().children(|ui| {
                            let folder = ui
                                .text_input(&mut self.search.files)
                                .small()
                                .w_fill()
                                .placeholder(t("搜索文件夹", "Search directory"))
                                .aria_label(t("搜索文件夹", "Search directory"))
                                .response();
                            if folder.clicked() || folder.focused() {
                                self.focus_editor = false;
                            }
                            if folder.submitted() {
                                command = Some(Command::Files);
                            }
                            if ui.button(t("浏览…", "Browse…")).small().outline().clicked() {
                                command = Some(Command::Browse);
                            }
                            if pending {
                                if ui
                                    .button(t("取消搜索", "Cancel Search"))
                                    .small()
                                    .outline()
                                    .clicked()
                                {
                                    command = Some(Command::Cancel);
                                }
                            } else if ui
                                .button(t("搜索文件", "Search Files"))
                                .small()
                                .primary()
                                .disabled(!has_query)
                                .clicked()
                            {
                                command = Some(Command::Files);
                            }
                        });
                        ui.row().w_fill().gap(7).items_center().children(|ui| {
                            let filters = ui
                                .text_input(&mut self.prefs.file_filter)
                                .small()
                                .w_fill()
                                .max_length(8192)
                                .placeholder(t(
                                    "过滤：*.rs;*.cpp !**/generated.*",
                                    "Filters: *.rs;*.cpp !**/generated.*",
                                ))
                                .aria_label(t("文件过滤", "File filters"))
                                .response();
                            if filters.clicked() || filters.focused() {
                                self.focus_editor = false;
                            }
                            if filters.submitted() {
                                command = Some(Command::Files);
                            }
                            if filters.changed() {
                                self.changed_settings = true;
                            }
                            ui.checkbox(
                                &mut self.search.recursive,
                                t("包含子文件夹", "Include subfolders"),
                            );
                        });
                    }
                    ui.flow().gap(7).children(|ui| {
                        ui.checkbox(
                            &mut self.search.options.case_sensitive,
                            t("区分大小写", "Match case"),
                        );
                        if self.search_dialect() != Dialect::Regex {
                            ui.checkbox(
                                &mut self.search.options.whole_word,
                                t("全词匹配", "Whole word"),
                            );
                        }
                        let mut dialect = self.search_dialect();
                        if ui
                            .select(
                                &mut dialect,
                                &[
                                    (Dialect::Normal, t("普通", "Normal")),
                                    (Dialect::Extended, t("扩展", "Extended")),
                                    (Dialect::Regex, t("正则表达式", "Regular expression")),
                                ],
                            )
                            .small()
                            .w(126.)
                            .changed()
                        {
                            self.set_search_dialect(dialect);
                        }
                        if dialect == Dialect::Regex
                            && ui
                                .checkbox(
                                    &mut self.search.dot_all,
                                    t(". 匹配换行符", ". matches newline"),
                                )
                                .changed()
                        {
                            self.prefs.search_dot_all = self.search.dot_all;
                            self.search.feedback.clear();
                            self.changed_settings = true;
                        }
                        if dialect == Dialect::Extended {
                            ui.text(r"\n \r \t \0 \xNN \uNNNN").text_sm().muted();
                        }
                        if matches!(mode, SearchMode::Find | SearchMode::Replace) {
                            ui.checkbox(&mut self.search.options.wrap, t("循环查找", "Wrap"));
                        }
                        if matches!(
                            mode,
                            SearchMode::Find | SearchMode::Replace | SearchMode::Mark
                        ) {
                            let mut scoped = self.search.selection_scope.is_some();
                            if ui
                                .checkbox(&mut scoped, t("仅限所选内容", "In selection"))
                                .changed()
                            {
                                self.set_selection_scope(scoped);
                            }
                        }
                        if mode == SearchMode::Mark {
                            ui.checkbox(
                                &mut self.search.bookmark_matches,
                                t("书签标记匹配行", "Bookmark matching lines"),
                            );
                        }
                        if mode == SearchMode::Replace && ro {
                            ui.text(t("只读", "Read-only"))
                                .text_sm()
                                .text_color(theme.warning);
                        }
                    });
                    if !self.search.feedback.is_empty() {
                        ui.text(&self.search.feedback).text_sm().muted().truncate();
                    }
                });
            ui.separator();
        });
        if let Some(mode) = change_mode {
            // Switching modes preserves what the user is already typing.
            let dialect = self.search_dialect();
            let query = std::mem::take(&mut self.search.value);
            self.start_search(mode);
            self.search.value = query;
            if self.search_dialect() != dialect {
                self.set_search_dialect(dialect);
            }
        } else if let Some(action) = command {
            match action {
                Command::Next => self.find_next(false),
                Command::Previous => self.find_next(true),
                Command::LocalAll => self.local_results(false),
                Command::Count => self.count_matches(),
                Command::OpenTabs => self.open_results(),
                Command::Mark => self.local_results(true),
                Command::Clear => {
                    self.search.marked.clear();
                    self.search.marked_tab = None;
                    self.notify(t(
                        "已清除搜索高亮，书签不受影响",
                        "Search highlights cleared; bookmarks kept",
                    ));
                }
                Command::ReplaceNext => self.replace_query(false),
                Command::ReplaceAll => self.replace_query(true),
                Command::ReplaceOpen => self.plan_replace_open(),
                Command::Files => {
                    self.run_folder_search();
                    ui.request_repaint();
                }
                Command::Browse => self.pick(Picker::SearchRoot),
                Command::Cancel => {
                    self.search.job = None;
                    self.search.report = t("搜索已取消", "Search cancelled").into();
                }
                Command::Close => {
                    self.start_search(SearchMode::Hidden);
                    ui.clear_focus();
                }
            }
        }
    }

    pub(crate) fn set_selection_scope(&mut self, enabled: bool) {
        self.search.feedback.clear();
        if !enabled {
            self.search.selection_scope = None;
            return;
        }
        let d = self.doc();
        let scope = SelectionScope {
            id: self.tab().id,
            revision: d.revision(),
            stamp: content_stamp(d.text()),
            range: d.selection(),
            reversed: d.anchor() > d.cursor(),
        };
        if scope.range.is_empty() {
            self.notify(self.tr("请先在文档中选择内容", "Select text in the document first"));
        } else {
            self.search.selection_scope = Some(scope);
        }
    }

    fn scoped_range(&mut self) -> Option<Range<usize>> {
        let d = self.doc();
        match &self.search.selection_scope {
            None => Some(0..d.text().len()),
            Some(s)
                if s.id == self.tab().id
                    && s.revision == d.revision()
                    && s.stamp == content_stamp(d.text())
                    && !s.range.is_empty()
                    && d.text().get(s.range.clone()).is_some() =>
            {
                Some(s.range.clone())
            }
            _ => {
                let label = self
                    .tr(
                        "所选范围已失效，请重新选择后启用，或取消仅限所选内容",
                        "Selection expired. Select again and re-enable, or turn off In selection.",
                    )
                    .to_string();
                self.search.feedback = label.clone();
                self.notify(label);
                None
            }
        }
    }

    pub(crate) fn count_matches(&mut self) {
        let Some((_, opt, re)) = self.checked_query() else {
            return;
        };
        let Some(scope) = self.scoped_range() else {
            return;
        };
        let text = self.doc().text();
        let mut m = scan_in(text, scope, |at| {
            re.find_at(text, at).map(|m| (m.range(), ()))
        })
        .filter(|(r, ())| allowed(text, r, opt));
        let n = m.by_ref().take(100001).count();
        drop(m);
        let label = if n > 100000 {
            self.tr("超过 100000 个匹配项", "More than 100,000 matches")
                .to_string()
        } else if self.prefs.english {
            format!("{n} matches")
        } else {
            format!("{n} 个匹配项")
        };
        self.search.feedback = label.clone();
        self.notify(label);
    }
    pub(crate) fn open_results(&mut self) {
        let Some((_, opt, re)) = self.checked_query() else {
            return;
        };
        let mut hits = Vec::new();
        let mut bytes = 0usize;
        let mut searched = 0usize;
        let mut skipped = 0usize;
        let mut capped = false;
        for (i, tab) in self.tabs.iter().enumerate() {
            let len = tab.doc.text().len();
            if i >= OPEN_DOCS || bytes.saturating_add(len) > OPEN_BYTES {
                skipped += 1;
                capped = true;
                continue;
            }
            let (mut add, more) = buffer_hits(tab, &re, opt, LOCAL_MAX - hits.len());
            searched += 1;
            bytes += len;
            hits.append(&mut add);
            if more || hits.len() == LOCAL_MAX {
                capped |= more || i + 1 < self.tabs.len();
                skipped += self.tabs.len() - i - 1;
                break;
            }
        }
        let mut report = if self.prefs.english {
            format!(
                "{} matches · {searched} open documents · {skipped} skipped",
                hits.len()
            )
        } else {
            format!(
                "{} 个匹配项 · 已查找 {searched} 个打开的文档 · 跳过 {skipped}",
                hits.len()
            )
        };
        if capped {
            report.push_str(self.tr(" · 已达查找上限", " · Search limit reached"));
        }
        self.show_buffer_hits(hits, report);
    }
    fn show_buffer_hits(&mut self, hits: Vec<Hit>, report: String) {
        self.search.job = None;
        self.search.hits = hits;
        self.search.result_page = 0;
        self.search.report = report;
        self.search.results = true;
    }
    fn local_results(&mut self, mark: bool) {
        let Some((_, options, r)) = self.checked_query() else {
            return;
        };
        let (ranges, hits, truncated) = if mark {
            let Some(scope) = self.scoped_range() else {
                return;
            };
            let (ranges, truncated) = bounded_in(self.doc().text(), &r, options, scope);
            (ranges, vec![], truncated)
        } else {
            let (hits, truncated) = buffer_hits(self.tab(), &r, options, LOCAL_MAX);
            (vec![], hits, truncated)
        };
        let count = ranges.len() + hits.len();
        let mut label = if self.prefs.english {
            format!("{count} matches in current document")
        } else {
            format!("当前文档有 {count} 个匹配项")
        };
        if truncated {
            label.push_str(self.tr(" · 结果已截断", " · Results truncated"));
        }
        if mark {
            let id = self.tab().id;
            let revision = self.doc().revision();
            if self.search.bookmark_matches {
                let lines: BTreeSet<_> = ranges
                    .iter()
                    .map(|r| self.doc().line_index(r.start))
                    .collect();
                for l in lines {
                    if !self.doc().bookmarks().contains(&l) {
                        self.doc_mut().toggle_bookmark(l);
                    }
                }
            }
            self.search.marked = ranges;
            self.search.marked_tab = Some((id, revision));
            self.notify(label);
            return;
        }
        self.show_buffer_hits(hits, label);
    }

    pub(crate) fn replace_query(&mut self, all: bool) {
        self.search.feedback.clear();
        if self.tab().read_only {
            self.notify(self.tr("此文档为只读", "Document is read-only"));
            return;
        }
        let Some((query, options, re)) = self.checked_query() else {
            return;
        };
        if all && self.doc().text().len() > REPLACE_DOC_MAX {
            self.notify(self.tr(
                "批量替换单文档上限为 8 MiB，文档未修改",
                "Bulk replacement is limited to 8 MiB per document; no changes made",
            ));
            return;
        }
        let replacement = self.search.replacement.clone();
        if replacement.len() > QUERY_MAX {
            self.notify(self.tr("替换内容过长", "Replacement is too long"));
            return;
        }
        let replacement = if self.search_dialect() == Dialect::Extended {
            let Some(value) = self.extended_operand(&replacement, true) else {
                return;
            };
            value
        } else {
            replacement
        };
        if all && self.search.selection_scope.is_some() {
            self.replace_in_selection(&re, &replacement, options);
            return;
        }
        if all {
            // Preflight expansion size so a repeated capture or an empty expression cannot create
            // an unbounded output in the core editor. Core then records one undo transaction.
            let text = self.doc().text();
            let mut output = text.len();
            let mut count = 0;
            let mut scratch = String::new();
            for c in re.captures_iter(text) {
                let m = c.get(0).unwrap();
                if !allowed(text, &m.range(), options) {
                    continue;
                }
                scratch.clear();
                let n = if options.regex {
                    if c.get(0)
                        .map_or(0, |m| m.len())
                        .saturating_mul(replacement.bytes().filter(|&b| b == b'$').count())
                        .saturating_add(replacement.len())
                        > REPLACE_MAX
                    {
                        self.notify(self.tr(
                            "替换内容展开后可能过大，请缩小匹配范围",
                            "Expanded replacement may be too large; refine the match",
                        ));
                        return;
                    }
                    c.expand(&replacement, &mut scratch);
                    scratch.len()
                } else {
                    replacement.len()
                };
                output = output.saturating_sub(m.len()).saturating_add(n);
                count += 1;
                if output > REPLACE_MAX || count > 100_000 {
                    self.notify(self.tr(
                        "替换范围过大，请缩小查找范围",
                        "Replacement is too large; refine the search",
                    ));
                    return;
                }
            }
        } else if options.regex && replacement.contains('$') {
            // Cap the worst near-caret captured expansion before invoking the core replace path.
            let text = self.doc().text();
            if re.captures_iter(text).any(|c| {
                // Only unusual large captures warrant expansion during preflight.
                let potential = c
                    .get(0)
                    .map_or(0, |m| m.len())
                    .saturating_mul(replacement.len());
                if potential <= REPLACE_MAX {
                    return false;
                }
                c.get(0)
                    .map_or(0, |m| m.len())
                    .saturating_mul(replacement.bytes().filter(|&b| b == b'$').count())
                    .saturating_add(replacement.len())
                    .saturating_add(text.len())
                    > REPLACE_MAX
            }) {
                self.notify(self.tr("替换内容展开后过大", "Expanded replacement is too large"));
                return;
            }
        }
        let result = if all {
            self.doc_mut().replace_all(&query, &replacement, options)
        } else {
            self.doc_mut()
                .replace_next(&query, &replacement, options, false)
                .map(|r| usize::from(r.is_some()))
        };
        match result {
            Ok(n) => {
                let label = if self.prefs.english {
                    format!("{n} replacements")
                } else {
                    format!("已替换 {n} 处")
                };
                self.notify(label);
                if n > 0 {
                    self.tab_mut().reveal();
                }
            }
            Err(e) => self.notify(e.to_string()),
        }
    }

    fn replace_in_selection(&mut self, re: &Regex, replacement: &str, options: SearchOptions) {
        let Some(scope) = self.scoped_range() else {
            return;
        };
        let reversed = self
            .search
            .selection_scope
            .as_ref()
            .is_some_and(|s| s.reversed);
        let text = self.doc().text();
        let dollars = replacement.bytes().filter(|&b| b == b'$').count();
        let mut size = text.len();
        let mut edits = Vec::new();
        let limit = self.tr(
            "选区替换过大或超过 2048 处，未修改文档",
            "Selection replacement exceeds the size or 2048-edit limit; document unchanged",
        );
        let mut failed = false;
        let matches = scan_in(text, scope.clone(), |at| {
            re.captures_at(text, at)
                .map(|c| (c.get(0).expect("capture zero").range(), c))
        });
        for (r, capture) in matches {
            if !allowed(text, &r, options) {
                continue;
            }
            if edits.len() == SCOPED_EDITS
                || (options.regex
                    && r.len()
                        .saturating_mul(dollars)
                        .saturating_add(replacement.len())
                        > REPLACE_MAX)
            {
                failed = true;
                break;
            }
            let value = if options.regex {
                let mut out = String::new();
                capture.expand(replacement, &mut out);
                out
            } else {
                replacement.to_owned()
            };
            size = size.saturating_sub(r.len()).saturating_add(value.len());
            if size > REPLACE_MAX {
                failed = true;
                break;
            }
            edits.push((r, value));
        }
        if failed {
            self.notify(limit);
            return;
        }
        let count = edits.len();
        if count == 0 {
            self.notify(self.tr("选区内没有匹配项", "No matches in selection"));
            return;
        }
        let last = edits[count - 1].0.end;
        match self.doc_mut().replace_many(&edits, count - 1, REPLACE_MAX) {
            Ok(positions) => {
                let end = positions[count - 1] + scope.end - last;
                let (anchor, cursor) = if reversed {
                    (end, scope.start)
                } else {
                    (scope.start, end)
                };
                let _ = self.doc_mut().set_selection(anchor, cursor);
                self.search.selection_scope = Some(SelectionScope {
                    id: self.tab().id,
                    revision: self.doc().revision(),
                    stamp: content_stamp(self.doc().text()),
                    range: scope.start..end,
                    reversed,
                });
                self.tab_mut().reveal();
                let report = if self.prefs.english {
                    format!("{count} replacements in selection")
                } else {
                    format!("选区内已替换 {count} 处")
                };
                self.notify(report);
            }
            Err(e) => self.notify(e.to_string()),
        }
    }

    pub(crate) fn run_folder_search(&mut self) {
        let Some((query, options, _)) = self.checked_query() else {
            return;
        };
        if self.search.files.trim().is_empty() {
            self.notify(self.tr("请选择搜索文件夹", "Choose a folder to search"));
            self.pick(Picker::SearchRoot);
            return;
        }
        let root = PathBuf::from(&self.search.files);
        self.search.job = Some(workspace::search(
            root,
            query,
            if self.prefs.file_filter.trim() == "*.*" {
                "*".to_owned()
            } else {
                self.prefs.file_filter.clone()
            },
            options,
            self.search.recursive,
        ));
        self.search.results = true;
        self.search.hits.clear();
        self.search.result_page = 0;
        self.search.report = self.tr("正在搜索…", "Searching…").into();
    }

    pub fn results(&mut self, ui: &mut Ui<'_>) {
        if self.search.mode == SearchMode::Hidden
            && self.modal == crate::app::Modal::None
            && self.picker.is_none()
            && ui.key_pressed(Key::Escape)
        {
            self.search.job = None;
            self.search.results = false;
            self.focus_editor = true;
            ui.clear_focus();
            return;
        }
        let theme = ui.theme();
        let panel = self.skin().modern.map_or(theme.surface, |p| p.panel);
        let eng = self.prefs.english;
        let t = |zh: &'static str, en: &'static str| if eng { en } else { zh };
        let count = self.search.hits.len();
        let max_page = count.saturating_sub(1) / PAGE;
        self.search.result_page = self.search.result_page.min(max_page);
        let page = self.search.result_page;
        let mut hit = None;
        let mut close = false;
        let mut cancel = false;
        ui.key("notepadcp.results", |ui| {
            ui.separator();
            ui.column().w_fill().bg(panel).children(|ui| {
                ui.row()
                    .w_fill()
                    .items_center()
                    .px(10)
                    .py(3)
                    .gap(8)
                    .children(|ui| {
                        ui.text(t("搜索结果", "Search Results"))
                            .text_sm()
                            .text_color(theme.accent);
                        ui.text(&self.search.report)
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .w_fill();
                        if max_page > 0 {
                            if ui
                                .button("‹")
                                .small()
                                .ghost()
                                .aria_label(t("上一页", "Previous page"))
                                .disabled(page == 0)
                                .clicked()
                            {
                                self.search.result_page -= 1;
                            }
                            ui.text(format!("{}/{}", page + 1, max_page + 1)).text_sm();
                            if ui
                                .button("›")
                                .small()
                                .ghost()
                                .aria_label(t("下一页", "Next page"))
                                .disabled(page == max_page)
                                .clicked()
                            {
                                self.search.result_page += 1;
                            }
                        }
                        if self.search.job.is_some()
                            && ui.button(t("取消", "Cancel")).small().ghost().clicked()
                        {
                            cancel = true;
                        }
                        if ui
                            .button("×")
                            .small()
                            .ghost()
                            .aria_label(t("关闭结果", "Close results"))
                            .clicked()
                        {
                            close = true;
                        }
                    });
                ui.key(page, |ui| {
                    ui.scroll()
                        .w_fill()
                        .h(self.panel_height.max(60.) - 28.)
                        .children(|ui| {
                            if count == 0 && self.search.job.is_none() {
                                ui.row().w_fill().px(10).py(8).children(|ui| {
                                    ui.text(t("没有可跳转的结果", "No results to open"))
                                        .text_sm()
                                        .text_color(theme.muted_foreground);
                                });
                            }
                            for (i, result) in self
                                .search
                                .hits
                                .iter()
                                .enumerate()
                                .skip(page * PAGE)
                                .take(PAGE)
                            {
                                ui.key(i, |ui| {
                                    let short = result
                                        .path
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy();
                                    let row = ui
                                        .row()
                                        .w_fill()
                                        .h(24)
                                        .px(10)
                                        .gap(10)
                                        .items_center()
                                        .hover(|style| style.bg(theme.muted))
                                        .children_with_response(|ui| {
                                            ui.text(format!("{short}:{}", result.line + 1))
                                                .text_sm()
                                                .text_color(theme.accent)
                                                .w(166)
                                                .truncate();
                                            ui.text(&result.preview).text_sm().truncate().w_fill();
                                        })
                                        .1;
                                    if row.clicked() {
                                        hit = Some(i);
                                    }
                                });
                            }
                        });
                });
            });
        });
        if cancel {
            self.search.job = None;
            self.search.report = t("搜索已取消", "Search cancelled").into();
        }
        if close {
            self.search.job = None;
            self.search.results = false;
            self.focus_editor = true;
            ui.clear_focus();
        }
        if let Some(i) = hit
            && self.open_search_hit(i)
        {
            ui.clear_focus();
        }
    }

    pub(crate) fn open_search_hit(&mut self, i: usize) -> bool {
        let Some(result) = self.search.hits.get(i) else {
            return false;
        };
        let (path, range, line, buffer) = (
            result.path.clone(),
            result.range.clone(),
            result.line,
            result.buffer,
        );
        if let Some((id, revision, stamp)) = buffer {
            let Some(index) = self.tabs.iter().position(|t| {
                t.id == id
                    && t.doc.revision() == revision
                    && content_stamp(t.doc.text()) == stamp
                    && t.doc.text().get(range.clone()).is_some()
                    && t.doc.line_index(range.start) == line
            }) else {
                self.notify(self.tr(
                    "文档已关闭或变更，请重新查找",
                    "Document closed or changed; run Find All again",
                ));
                return false;
            };
            self.activate(index);
        } else if !self.open_path(&path) {
            return false;
        }
        let valid = line < self.doc().line_count()
            && self.doc().line_index(range.start) == line
            && self.doc().text().get(range.clone()).is_some()
            && (buffer.is_some() || !self.tab().dirty());
        if valid {
            let _ = self.doc_mut().set_selection(range.start, range.end);
        } else {
            self.doc_mut().jump(line, 0, false);
            self.notify(self.tr(
                "文件内容已变更，已跳转到对应行",
                "File content changed; opened the reported line",
            ));
        }
        self.tab_mut().reveal();
        self.focus_editor = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_and_whole_words_preserve_utf8_offsets() {
        let opt = SearchOptions {
            whole_word: true,
            ..Default::default()
        };
        let text = "éneedle needle NEEDLE needle_";
        let regex = regex_for("needle", opt).unwrap();
        let (hits, truncated) = bounded_in(text, &regex, opt, 0..text.len());
        let slices: Vec<_> = hits.iter().map(|r| &text[r.clone()]).collect();
        assert_eq!(slices, ["needle", "NEEDLE"]);
        assert!(!truncated);
        let opt = SearchOptions::default();
        let literal = bounded_in("x a+b aab", &regex_for("a+b", opt).unwrap(), opt, 0..9).0;
        assert_eq!(literal.len(), 1);
        assert_eq!(literal[0], 2..5);
    }
    #[test]
    fn regex_crlf_anchors_and_cap() {
        let opt = SearchOptions {
            regex: true,
            ..Default::default()
        };
        assert!(regex_for("[", opt).is_err());
        let re = regex_for("^x$", opt).unwrap();
        let text = "x\r\n".repeat(LOCAL_MAX + 1);
        let (hits, truncated) = bounded_in(&text, &re, opt, 0..text.len());
        assert_eq!(hits.len(), LOCAL_MAX);
        assert!(truncated);
        assert_eq!(hits[1], 3..4);
    }
}
