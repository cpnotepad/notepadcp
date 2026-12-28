use crate::{
    chrome::Icons,
    editing::Edit,
    files::{Flow, Picker},
    persistence::Preferences,
    view::View,
    workspace::{Hit, SearchJob, Workspace},
};
use cpui::{App, Frame, Rect, Ui, Window};
use notepadcp_core::{Document, Encoding, Eol, SearchOptions};
use notepadcp_plugins::{Highlight, PluginManager};
use std::{
    collections::BTreeSet,
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

static NEXT_SESSION_KEY: AtomicU64 = AtomicU64::new(0);

#[derive(Default, Copy, Clone, PartialEq, Eq, Debug)]
pub enum Side {
    #[default]
    None,
    Folder,
    Documents,
    Symbols,
    Plugin,
    Converter,
    JsonTree,
}
#[derive(Default, Copy, Clone, PartialEq, Eq, Debug)]
pub enum Modal {
    #[default]
    None,
    Column,
    ConfirmClose,
    OpenDocuments,
    UntitledName,
    ConfirmReplaceOpen,
    PluginReplacePreview,
    PluginEditPreview,
    PluginClipboardPreview,
    ConfirmSaveAs,
    ConfirmRevert,
    ConfirmExternalReload,
    ConfirmPlugin,
    ReviewPlugin,
    SessionPlan,
    Settings,
    Plugins,
    JsonTools,
    ConverterTools,
    Background,
    About,
    ConfirmUpdate,
    Run,
    Print,
    SaveMacro,
    RepeatMacro,
    Summary,
    Shortcuts,
    Path,
    GoTo,
    ChooseLanguage,
    UserLanguages,
    EditUserLanguage,
    RemoveUserLanguage,
    ChooseEncoding,
    ChooseEol,
    Statistics,
}
#[derive(Default, Copy, Clone, PartialEq, Eq, Debug)]
pub enum SearchMode {
    #[default]
    Hidden,
    Find,
    Replace,
    Files,
    Mark,
}
#[derive(Default)]
pub struct Search {
    pub bookmark_matches: bool,
    pub extended: bool,
    pub dot_all: bool,
    pub feedback: String,
    pub selection_scope: Option<crate::search::SelectionScope>,
    pub result_page: usize,
    pub mode: SearchMode,
    pub value: String,
    pub replacement: String,
    pub options: SearchOptions,
    pub focus: bool,
    pub files: String,
    pub recursive: bool,
    pub job: Option<SearchJob>,
    pub hits: Vec<Hit>,
    pub results: bool,
    pub report: String,
    pub marked: Vec<Range<usize>>,
    pub marked_tab: Option<(u64, u64)>,
}
pub struct Tab {
    pub id: u64,
    pub doc: Document,
    pub name: String,
    pub custom_name: Option<String>,
    pub language: Option<String>,
    pub read_only: bool,
    pub pinned: bool,
    pub view: View,
    pub multi: crate::multi::Multi,
    pub event_report: bool,
    pub syntax: Vec<Highlight>,
    pub syntax_rev: Option<(u64, String)>,
    pub snapshot: Option<PathBuf>,
    pub lease: Option<std::fs::File>,
    pub backed_up: Option<u64>,
    pub exit_draft_snapshot: bool,
    pub folded: BTreeSet<usize>,
    pub view_owner: usize,
    pub clone_view: Option<crate::dual_view::CloneView>,
}
impl Tab {
    pub fn new(id: u64, doc: Document, name: String) -> Self {
        Self {
            id,
            doc,
            name,
            custom_name: None,
            language: None,
            read_only: false,
            pinned: false,
            view: View::default(),
            multi: Default::default(),
            event_report: false,
            syntax: vec![],
            syntax_rev: None,
            snapshot: None,
            lease: None,
            backed_up: None,
            exit_draft_snapshot: false,
            folded: BTreeSet::new(),
            view_owner: 0,
            clone_view: None,
        }
    }
    pub fn dirty(&self) -> bool {
        self.doc.is_dirty()
    }
    pub fn lang<'a>(&'a self, plugins: &'a PluginManager) -> &'a str {
        self.language
            .as_deref()
            .and_then(|id| {
                if id == crate::markdown::LANGUAGE
                    || crate::markdown::Preset::from_choice(id).is_some()
                {
                    return crate::markdown::available(plugins)
                        .then_some(crate::markdown::LANGUAGE);
                }
                (!id.starts_with(notepadcp_plugins::USER_LANGUAGE_PREFIX)
                    || plugins.languages().any(|language| language.id == id))
                .then_some(id)
            })
            .unwrap_or_else(|| {
                self.doc
                    .path()
                    .and_then(|p| plugins.detect_language(p))
                    .unwrap_or("text")
            })
    }
    pub fn caption(&self) -> String {
        self.doc
            .path()
            .map(crate::appearance_io::display_path)
            .unwrap_or_else(|| self.name.clone())
    }
    pub fn reveal(&mut self) {
        self.view.reveal = true;
        self.view.last_input = Instant::now();
    }
    pub fn update(&mut self, plugins: &PluginManager) {
        let key = (self.doc.revision(), self.lang(plugins).to_string());
        if self.syntax_rev.as_ref() != Some(&key) {
            self.syntax = plugins.highlight_language(&key.1, self.doc.text());
            self.syntax_rev = Some(key);
        }
    }
}

pub struct Editor {
    pub(crate) plugin_text_import: crate::plugin_text_import::TextImportState,
    pub(crate) plugin_edit: Option<crate::plugin_document_edit::PendingEdit>,
    pub(crate) plugin_replace: Option<crate::plugin_document_replace::PendingReplace>,
    pub(crate) plugin_clipboard: Option<crate::plugin_clipboard::PendingClipboard>,
    pub plugin_events: crate::plugin_events::PluginEvents,
    pub json_tools: crate::json_tools_ui::JsonToolsState,
    pub(crate) json_tree_dock: crate::json_tools_ui::JsonTreeDock,
    pub converter_tools: crate::converter_tools_ui::ConverterState,
    pub export_tools: crate::export_tools_ui::ExportToolsState,
    pub tabs: Vec<Tab>,
    pub(crate) document_switcher: crate::document_switcher::Switcher,
    pub current: usize,
    pub next_id: u64,
    pub untitled: u64,
    pub untitled_name_input: String,
    pub untitled_name_target: Option<u64>,
    pub secondary: Option<usize>,
    pub pane_groups: Option<[crate::pane_membership::PaneGroup; 2]>,
    pub right: bool,
    pub ratio: f32,
    pub drag_split: bool,
    pub sync_vertical_scroll: bool,
    pub sync_horizontal_scroll: bool,
    pub icons: Icons,
    pub plugins: PluginManager,
    pub(crate) background: crate::background::State,
    pub market: crate::marketplace::Market,
    pub(crate) user_languages: crate::user_languages::UserLanguages,
    pub prefs: Preferences,
    pub updates: crate::updates::Updates,
    pub dir: PathBuf,
    pub no_session: bool,
    pub next_backup: Instant,
    pub changed_settings: bool,
    pub session_key: String,
    pub completion: Option<crate::completion::Completion>,
    pub search: Search,
    pub workspace: Workspace,
    pub side: Side,
    pub(crate) active_plugin_panel: Option<crate::plugin_panels::PanelKey>,
    pub side_width: f32,
    pub drag_side: bool,
    pub flow_targets: std::collections::VecDeque<u64>,
    pub flow_closing: Vec<u64>,
    pub flow_detach: Vec<(usize, u64)>,
    pub flow_resume_documents: bool,
    pub open_documents: crate::open_documents::Manager,
    pub flow_origin: Option<u64>,
    pub picker_tab: Option<u64>,
    pub flow_pane_active: Option<[Option<u64>; 2]>,
    pub flow_split: Option<(Option<u64>, bool)>,
    pub dialog_encoding: Encoding,
    pub dialog_eol: Eol,
    pub modal: Modal,
    pub show_modal: bool,
    pub picker: Option<Picker>,
    pub pending_picker: bool,
    system_open_files: Vec<PathBuf>,
    #[cfg(windows)]
    shell_requests: Vec<notepadcp_platform::shell_instance::Request>,
    pub flow: Flow,
    pub file_watch: crate::file_watch::Watch,
    pub destination: PathBuf,
    pub copy_overwrite: Option<notepadcp_core::CopyOverwrite>,
    pub path_field: String,
    pub recording: bool,
    pub recorded: Vec<Edit>,
    pub macro_name: String,
    pub run_count: String,
    pub mapper: crate::keymap::Mapper,
    pub column: crate::column::Column,
    pub goto: String,
    pub program: String,
    pub args: String,
    pub print_selection: bool,
    pub plugin_remove: String,
    pub plugin_review: Option<crate::extensions::Review>,
    pub pending_replace_open: Option<crate::replace_open::Plan>,
    pub pending_session: Option<(crate::session::Session, Option<PathBuf>)>,
    pub focus_editor: bool,
    pub title: String,
    pub message: String,
    pub message_until: Instant,
    pub close_request: bool,
    pub exit_draft_failed: bool,
    pub fullscreen: bool,
    pub menu_revealed: bool,
    pub always_top: bool,
    pub context_tab: usize,
    pub drag_tab: Option<u64>,
    pub drag_tab_pane: Option<usize>,
    pub pin_press: Option<u64>,
    pub closed: Vec<PathBuf>,
    pub last_theme: Option<(cpui::Appearance, cpui::Theme, cpui::Theme)>,
    pub dark_now: bool,
    pub(crate) system_dark_now: bool,
    pub last_prefs: Instant,
    pub tab_strip: crate::tab_bar::TabStrip,
    pub tab_paint: crate::tab_bar::RotatedTabPaint,
    pub status_hit: Vec<(f32, f32, Modal)>,
    pub closing: bool,
    pub panel_height: f32,
    pub preference_page: usize,
    pub preference_query: String,
    pub chrome_profile_editor: crate::chrome_preferences::EditProfile,
    pub indentation_language: String,
}
impl Editor {
    pub fn open(dir: PathBuf, no_session: bool, paths: Vec<PathBuf>) -> Self {
        let mut plugins = PluginManager::new();
        let mut prefs = Preferences::read(&dir);
        let failures = if dir.is_absolute() && dir.join("plugins").exists() {
            plugins.load_dir(&dir.join("plugins"))
        } else {
            vec![]
        };
        for (id, fp) in &prefs.plugin_approvals {
            if plugins.approve_existing(id, fp) && !prefs.disabled.contains(id) {
                plugins.set_enabled(id, true);
            }
        }
        for id in &prefs.disabled {
            plugins.set_enabled(id, false);
        }
        let settings_pruned = plugins.prune_plugin_settings(&mut prefs.plugin_settings);
        let mut user_languages = crate::user_languages::UserLanguages::default();
        let language_error = user_languages.load(&dir, &mut plugins).err();
        let dark_now = prefs.theme_choices.mode == crate::theme::Mode::Dark;
        let now = Instant::now();
        let search = Search {
            recursive: prefs.search_recursive,
            extended: prefs.search_dialect == crate::search_dialect::Dialect::Extended,
            dot_all: prefs.search_dot_all,
            options: SearchOptions {
                whole_word: prefs.search_word,
                case_sensitive: prefs.search_case,
                wrap: prefs.search_wrap,
                regex: prefs.search_dialect == crate::search_dialect::Dialect::Regex,
            },
            ..Default::default()
        };
        let always_top = prefs.window_pinned;
        let mut app = Self {
            tabs: vec![],
            document_switcher: Default::default(),
            current: 0,
            next_id: 0,
            untitled: 0,
            untitled_name_input: String::new(),
            untitled_name_target: None,
            secondary: None,
            pane_groups: None,
            right: false,
            ratio: 0.5,
            drag_split: false,
            sync_vertical_scroll: false,
            sync_horizontal_scroll: false,
            icons: Icons::new(),
            plugins,
            background: Default::default(),
            market: Default::default(),
            user_languages,
            prefs,
            updates: crate::updates::Updates::new(&dir),
            dir,
            no_session,
            next_backup: now + Duration::from_secs(4),
            changed_settings: settings_pruned,
            session_key: format!(
                "{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis(),
                NEXT_SESSION_KEY.fetch_add(1, Ordering::Relaxed)
            ),
            completion: None,
            preference_page: 0,
            preference_query: String::new(),
            chrome_profile_editor: Default::default(),
            indentation_language: String::new(),
            pending_replace_open: None,
            pending_session: None,
            search,
            workspace: Workspace::default(),
            side: Side::None,
            active_plugin_panel: None,
            side_width: 225.,
            drag_side: false,
            flow_targets: Default::default(),
            flow_closing: vec![],
            flow_detach: vec![],
            flow_resume_documents: false,
            open_documents: Default::default(),
            flow_origin: None,
            picker_tab: None,
            flow_pane_active: None,
            flow_split: None,
            dialog_encoding: Encoding::default(),
            dialog_eol: Eol::default(),
            modal: Modal::None,
            show_modal: false,
            picker: None,
            pending_picker: false,
            system_open_files: Vec::new(),
            #[cfg(windows)]
            shell_requests: Vec::new(),
            flow: Flow::default(),
            file_watch: crate::file_watch::Watch::new(now),
            destination: PathBuf::new(),
            copy_overwrite: None,
            path_field: String::new(),
            recording: false,
            recorded: vec![],
            macro_name: String::new(),
            run_count: "5".into(),
            mapper: Default::default(),
            column: Default::default(),
            goto: String::new(),
            program: String::new(),
            args: String::new(),
            print_selection: false,
            json_tools: Default::default(),
            json_tree_dock: Default::default(),
            plugin_events: Default::default(),
            plugin_text_import: Default::default(),
            plugin_replace: None,
            plugin_edit: None,
            plugin_clipboard: None,
            converter_tools: Default::default(),
            export_tools: Default::default(),
            plugin_remove: String::new(),
            plugin_review: None,
            focus_editor: true,
            title: String::new(),
            message: String::new(),
            message_until: now,
            close_request: false,
            exit_draft_failed: false,
            fullscreen: false,
            menu_revealed: false,
            always_top,
            context_tab: 0,
            drag_tab: None,
            drag_tab_pane: None,
            pin_press: None,
            closed: vec![],
            last_theme: None,
            dark_now,
            system_dark_now: false,
            last_prefs: now,
            tab_strip: Default::default(),
            tab_paint: Default::default(),
            status_hit: vec![],
            closing: false,
            panel_height: 185.,
        };
        if !no_session && app.prefs.remember && paths.is_empty() {
            app.import_with_panes(
                app.prefs.session.clone(),
                app.prefs.active.clone(),
                app.prefs.session_panes.clone(),
            );
        }
        if !no_session {
            app.recover_drafts();
        }
        for path in paths {
            if path.is_dir() {
                app.open_folder(&path);
            } else {
                app.open_path(&path);
            }
        }
        if app.tabs.is_empty() || (app.prefs.blank_tab_at_startup && app.can_close_tab(app.current))
        {
            app.new_tab();
        }
        if let Some(error) = language_error {
            app.notify(format!(
                "{}: {error}",
                app.tr(
                    "无法载入自定义语言",
                    "Could not load user-defined languages"
                )
            ));
        } else if !failures.is_empty() {
            app.notify(format!(
                "{}: {}",
                app.tr("插件未加载", "Plugin skipped"),
                failures[0]
            ));
        }
        app.sync_background();
        app
    }
    pub fn tr<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.prefs.english { en } else { zh }
    }
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.current]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.current]
    }
    pub fn doc(&self) -> &Document {
        &self.tab().doc
    }
    pub fn doc_mut(&mut self) -> &mut Document {
        &mut self.tab_mut().doc
    }
    pub fn activate(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if index != self.current {
            self.clear_plugin_clipboard_preview();
            self.plugin_edit = None;
        }
        if let Some(groups) = &self.pane_groups {
            let id = self.tabs[index].id;
            let current = usize::from(self.right);
            let pane = if groups[current].ids.contains(&id) {
                current
            } else {
                1 - current
            };
            self.activate_in_pane(index, pane);
            return;
        }
        if index != self.current {
            self.completion = None;
        }
        if index != self.current && self.clone_visible() {
            self.secondary = None;
            self.right = false;
        }
        if index != self.current && self.secondary == Some(index) {
            self.secondary = Some(self.current);
            self.right = !self.right;
        }
        self.current = index;
        if self.tabs[index].clone_view.is_some() && self.secondary != Some(index) {
            self.secondary = Some(index);
            self.right = false;
        }
        self.focus_editor = true;
    }
    pub fn can_close_tab(&self, index: usize) -> bool {
        self.tabs.get(index).is_some_and(|t| {
            t.clone_view.is_some()
                || self.tabs.len() > 1
                || t.doc.path().is_some()
                || t.dirty()
                || t.custom_name.is_some()
                || !t.doc.text().is_empty()
                || t.snapshot.is_some()
        })
    }
    pub fn new_tab(&mut self) {
        self.untitled = self.available_untitled_number();
        let name = format!("{} {}", self.tr("新文件", "new"), self.untitled);
        let eol = match self.prefs.new_line_ending_index() {
            1 => Eol::CrLf,
            2 => Eol::Cr,
            _ => Eol::Lf,
        };
        let encoding = Encoding::ALL[self.prefs.new_encoding.min(Encoding::ALL.len() - 1)];
        let language = self
            .prefs
            .new_language
            .clone()
            .filter(|l| l == "text" || self.plugins.languages().any(|i| i.id == l));
        self.add_tab(Document::new_with_format(eol, encoding), name);
        self.set_tab_language(language);
    }
    pub fn add_tab(&mut self, doc: Document, name: String) {
        self.clear_plugin_clipboard_preview();
        self.plugin_edit = None;
        self.next_id += 1;
        if self.pane_groups.is_none() && self.clone_visible() {
            self.secondary = None;
            self.right = false;
        }
        let mut tab = Tab::new(self.next_id, doc, name);
        tab.apply_indentation(&self.prefs, &self.plugins);
        self.tabs.push(tab);
        self.current = self.tabs.len() - 1;
        self.register_in_pane(self.next_id);
        self.focus_editor = true;
    }
    pub fn add_doc(&mut self, doc: Document, path: &Path) {
        // Let the first successfully opened document take the place of the
        // startup sheet. Never discard a modified, named, pinned or extra tab.
        if self.tabs.len() == 1 && !self.tabs[0].pinned && !self.can_close_tab(0) {
            self.tabs.clear();
            self.pane_groups = None;
            self.current = 0;
            self.secondary = None;
            self.right = false;
            self.tab_strip = Default::default();
            self.context_tab = 0;
            self.drag_tab = None;
        }
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.add_tab(doc, name);
    }
    pub fn set_tab_language(&mut self, language: Option<String>) {
        let tab = &mut self.tabs[self.current];
        if tab.language != language {
            tab.language = language;
            // Refresh draft metadata even when the document bytes did not change.
            tab.backed_up = None;
            tab.apply_indentation(&self.prefs, &self.plugins);
            self.changed_settings = true;
        }
    }
    pub(crate) fn refresh_indentation(&mut self, index: usize) {
        self.tabs[index].apply_indentation(&self.prefs, &self.plugins);
    }
    pub fn apply_settings(&mut self) {
        self.sync_background();
        self.sync_plugin_panel();
        self.sync_converter_panel();
        self.sync_json_tree_dock();
        for t in &mut self.tabs {
            t.apply_indentation(&self.prefs, &self.plugins);
            t.view.invalidate();
            t.syntax_rev = None;
        }
        self.changed_settings = true;
    }
    pub fn notify(&mut self, msg: impl Into<String>) {
        self.message = msg.into();
        self.message_until = Instant::now() + Duration::from_secs(8);
    }
    pub fn prompt(&mut self, mode: Modal) {
        self.completion = None;
        if mode == Modal::Shortcuts {
            self.mapper = Default::default();
        }
        self.modal = mode;
        self.show_modal = true;
    }
    pub fn apply_edit(&mut self, edit: Edit) {
        self.completion = None;
        if self.tab().read_only && edit.mutates() {
            self.notify(self.tr("此文档为只读", "Document is read-only"));
            return;
        }
        if self.tab().multi.active(self.doc()) {
            let tab = self.tab_mut();
            match tab.multi.apply(&mut tab.doc, &edit) {
                Ok(true) => {
                    tab.reveal();
                    self.message.clear();
                    return;
                }
                Ok(false) => (),
                Err(()) => {
                    self.notify(self.tr(
                        "多光标操作超出限制，未修改文档",
                        "Multi-caret edit too large. Document unchanged.",
                    ));
                    return;
                }
            }
        }
        if self.recording && self.recorded.len() < 2000 {
            self.recorded.push(edit.clone());
        }
        let lang = self.tab().lang(&self.plugins).to_owned();
        edit.apply(self.doc_mut(), &lang);
        self.tab_mut().reveal();
        self.message.clear();
    }
    pub fn editor_focus(&mut self) {
        self.focus_editor = true;
    }
    pub fn run_macro(&mut self, ops: Vec<Edit>, times: usize) {
        if self.recording || ops.is_empty() {
            return;
        }
        if ops.len().saturating_mul(times) > 50_000 {
            self.notify(self.tr("宏的操作数过多", "Too many macro operations"));
            return;
        }
        for _ in 0..times {
            for op in &ops {
                if self.doc().text().len() > 64 * 1024 * 1024 {
                    self.notify(self.tr(
                        "宏已停止：文档超过 64 MiB",
                        "Macro stopped: document exceeds 64 MiB",
                    ));
                    return;
                }
                self.apply_edit(op.clone());
            }
        }
        self.focus_editor = true;
    }
    fn editor_surface(&mut self, ui: &mut Ui<'_>) {
        if !self.fullscreen {
            if self.prefs.menu_bar || self.menu_revealed {
                self.menus(ui);
            }
            self.update_banner(ui);
            if self.prefs.toolbar {
                self.toolbar(ui);
            }
        }
        if self.prefs.show_tabs
            && !self.prefs.tab_vertical
            && !self.prefs.tabs_bottom
            && !self.group_bars_visible()
        {
            self.tabs_bar(ui);
        }
        if self.search.mode != SearchMode::Hidden {
            self.search_bar(ui);
        }
        self.panes(ui);
        if self.search.results {
            self.results(ui);
        }
        if self.prefs.show_tabs
            && !self.prefs.tab_vertical
            && self.prefs.tabs_bottom
            && !self.group_bars_visible()
        {
            self.tabs_bar(ui);
        }
        if self.prefs.status {
            self.status_bar(ui);
        }
    }
}
impl App for Editor {
    #[cfg(windows)]
    fn update(&mut self, app: &mut cpui::AppControl<'_>) {
        use notepadcp_platform::shell_instance;
        if self.closing || app.windows().is_empty() {
            shell_instance::stop_accepting();
            if app.windows().is_empty() {
                app.quit();
            }
            return;
        }
        let waker = app.waker();
        shell_instance::set_waker(move || waker.wake());
        if self.shell_requests.len() < 64 {
            let new = shell_instance::drain(64 - self.shell_requests.len());
            if !new.is_empty() {
                self.shell_requests.extend(new);
                app.focus_window(cpui::Window::MAIN);
            }
        }
    }
    fn open_files(&mut self, files: Vec<PathBuf>) {
        self.system_open_files.extend(files);
    }

    fn background_memory_delay(&self) -> Option<Duration> {
        self.prefs
            .reduce_memory_when_minimized
            .then_some(Duration::from_secs(5))
    }

    fn trim_background_memory(&mut self) {
        if self.closing {
            return;
        }
        // UI repaint timers may stop while minimized. Preserve the regular crash recovery and
        // preference save before suspending them. Neither call changes an open document.
        if !self.no_session {
            self.backup_dirty();
        }
        if self.changed_settings {
            self.save_settings();
            self.changed_settings = false;
        }
        for tab in &mut self.tabs {
            tab.syntax = Vec::new();
            tab.syntax_rev = None;
            tab.view.trim_display_cache();
            if let Some(clone) = &mut tab.clone_view {
                clone.view.trim_display_cache();
            }
        }
        self.tab_paint = Default::default();
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.observe_plugin_events();
        if self.closing {
            return;
        }
        let now = Instant::now();
        if self.message_until <= now {
            self.message.clear();
        }
        self.update_appearance(ui);
        self.poll_files(ui);
        self.tick_updates(ui);
        self.tick_market(ui);
        if self.close_request {
            self.close_request = false;
            if self.modal == Modal::Settings {
                self.leave_preferences(ui);
            }
            if self.modal == Modal::None && self.picker.is_none() {
                if self.exit_draft_failed {
                    self.begin_flow(ui, Flow::Exit);
                } else {
                    self.exit(ui);
                }
            }
        }
        if self.closing {
            return;
        }
        if !ui.window_focused() || self.prefs.menu_bar || self.fullscreen {
            self.menu_revealed = false;
        }
        if self.modal == Modal::None && self.picker.is_none() {
            // Keep desktop requests through any Save As / confirmation in progress rather than
            // switching the active document beneath that dialog or silently dropping the files.
            if !self.system_open_files.is_empty() || !ui.dropped_files().is_empty() {
                self.reset_document_switcher();
            }
            #[cfg(windows)]
            {
                let requests = std::mem::take(&mut self.shell_requests);
                if !requests.is_empty() {
                    self.reset_document_switcher();
                    ui.waker().wake();
                }
                for msg in requests {
                    let mut opened = false;
                    for path in msg.paths {
                        if path.is_dir() {
                            self.open_folder(&path);
                            opened = false;
                        } else {
                            opened = self.open_path(&path);
                        }
                    }
                    if opened && let Some(line) = msg.line {
                        self.doc_mut().jump(line.saturating_sub(1), 0, false);
                        self.tab_mut().reveal();
                    }
                }
            }
            for path in std::mem::take(&mut self.system_open_files) {
                self.open_path(&path);
            }
            for p in ui.dropped_files().to_vec() {
                if p.is_dir() {
                    self.open_folder(&p)
                } else {
                    self.open_path(&p);
                }
            }
            if !self.document_switcher_input(ui) && !self.menu_visibility_input(ui) {
                self.shortcuts(ui);
            }
        } else {
            self.reset_document_switcher();
        }
        if self.closing {
            return;
        }
        if let Some(job) = self.search.job.as_mut() {
            if let Some(result) = job.poll() {
                self.search.job = None;
                self.search.result_page = 0;
                self.search.report.clear();
                match result {
                    Err(e) => self.notify(e),
                    Ok(report) => {
                        self.search.report = if self.prefs.english {
                            format!(
                                "{} hits · {} files · {} skipped",
                                report.matches.len(),
                                report.files,
                                report.skipped
                            )
                        } else {
                            format!(
                                "{} 个匹配项 · {} 个文件 · 已跳过 {} 个",
                                report.matches.len(),
                                report.files,
                                report.skipped
                            )
                        };
                        if report.truncated {
                            self.search.report += self.tr(" · 结果已截断", " · Results truncated");
                        }
                        self.search.hits = report.matches;
                        self.search.results = true;
                    }
                }
            } else {
                ui.request_repaint_after(Duration::from_millis(70));
            }
        }
        let title = format!(
            "{}{} - NotepadCP",
            if self.tab().dirty() { "*" } else { "" },
            if self.prefs.show_full_title {
                self.visible_tab_caption(self.current)
            } else {
                self.visible_tab_name(self.current).into_owned()
            }
        );
        if title != self.title {
            ui.set_title(&title);
            self.title = title;
        }
        if self.modal == Modal::Settings {
            self.preferences_route(ui);
        } else {
            self.editor_surface(ui);
        }
        if self.json_lint_needs_gate() {
            let enabled = self
                .plugins
                .commands()
                .any(|c| c.host_tool && c.id == "cpnotepad-json-tools.settings");
            if let Some(delay) = self.poll_json_lint(now, enabled) {
                ui.request_repaint_after(delay);
            }
        }
        if let Some(delay) = self.poll_file_status(now) {
            ui.request_repaint_after(delay);
        }
        if self.modal != Modal::Settings {
            self.document_switcher_view(ui);
            self.dialogs(ui);
        }
        if self.pending_picker || self.show_modal {
            ui.request_repaint();
        }
        if now >= self.next_backup && !self.no_session && !self.closing {
            self.next_backup = now + Duration::from_secs(self.prefs.backup_secs as u64);
            self.backup_dirty();
        }
        if self.changed_settings
            && now.duration_since(self.last_prefs) > Duration::from_millis(500)
            && !self.closing
        {
            self.save_settings();
            self.last_prefs = now;
            self.changed_settings = false;
        }
        self.observe_plugin_events();
        if self.changed_settings || self.tabs.iter().any(Tab::dirty) {
            ui.request_repaint_after(Duration::from_millis(600));
        }
    }
    fn paint(&mut self, tag: u32, f: &mut Frame<'_>, r: Rect) {
        match tag {
            0 | 1 => self.paint_document(tag as usize, f, r),
            2 => self.paint_tabs(f, r),
            3 => self.paint_status(f, r),
            4 | 5 => self.paint_group_tabs(f, r, (tag - 4) as usize),
            _ => {}
        }
    }
    fn close_requested(&mut self, _: Window) -> bool {
        if self.closing {
            return true;
        }

        // Close without waiting for a frame (which may be suspended while minimized).
        // When confirmation is needed, keep the existing native-close dialog route.
        if self.modal == Modal::None && self.picker.is_none() && self.flow == Flow::Idle {
            if let Some(closed) = self.try_exit_with_drafts() {
                return closed;
            }
            if self.tabs.iter().all(|tab| !tab.dirty()) {
                return self.commit_editor_exit(false);
            }
        }

        self.close_request = true;
        false
    }
}
