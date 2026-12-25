use crate::{
    app::{Editor, Modal, SearchMode, Side},
    editing::{self, Edit},
    files::{Flow, Picker},
    menu::Cmd,
};
use Cmd::*;
use cpui::Ui;

impl Editor {
    pub fn command(&mut self, ui: &mut Ui<'_>, cmd: Cmd) {
        if self.closing || self.modal != Modal::None || self.picker.is_some() || !self.enabled(cmd)
        {
            return;
        }
        self.focus_editor = true;
        self.completion = None;
        match cmd {
            Column => self.prompt(Modal::Column),
            Complete => self.complete(true),
            New => self.new_tab(),
            Open => self.pick(Picker::Open),
            Folder => self.pick(Picker::Folder),
            LoadSession => self.pick(Picker::LoadSession),
            SaveSession => self.pick(Picker::SaveSession),
            Reload => {
                if self.doc().is_dirty() {
                    self.prompt(Modal::ConfirmRevert)
                } else {
                    self.revert(None)
                }
            }
            Save => self.save(ui),
            SaveAs => self.pick(Picker::SaveAs),
            SaveCopy => self.pick(Picker::SaveCopy),
            Rename => {
                if self.doc().path().is_some() {
                    self.pick(Picker::Rename);
                } else {
                    self.prompt_untitled_name();
                }
            }
            SaveAll => self.begin_flow(ui, Flow::SaveAll),
            Close => self.begin_flow(ui, Flow::Close),
            CloseAll => self.begin_flow(ui, Flow::CloseAll),
            CloseOthers => self.begin_flow(ui, Flow::CloseOthers),
            CloseButPinned => self.begin_flow(ui, Flow::CloseButPinned),
            CloseLeft => self.begin_flow(ui, Flow::CloseLeft),
            CloseRight => self.begin_flow(ui, Flow::CloseRight),
            CloseUnchanged => self.begin_flow(ui, Flow::CloseUnchanged),
            Reopen => {
                if let Some(path) = self.reopen_path().cloned() {
                    self.closed.retain(|p| p != &path);
                    self.open_path(&path);
                }
            }
            Print => {
                self.print_selection = !self.doc().selection().is_empty();
                self.prompt(Modal::Print);
            }
            Exit => self.exit(ui),
            Undo | Redo => {
                self.tab_mut().multi.clear();
                if cmd == Undo {
                    self.doc_mut().undo();
                } else {
                    self.doc_mut().redo();
                }
                self.tab_mut().reveal();
            }
            Copy | Cut => {
                let doc = self.doc();
                if let Some(text) = self.tab().multi.selected(doc) {
                    ui.copy_text(&text);
                    if cmd == Cut {
                        self.apply_edit(Edit::Delete);
                    }
                } else if doc.selection().is_empty() {
                    if !self.prefs.copy_cut_line {
                        return;
                    }
                    let row = doc.line_index(doc.cursor());
                    let mut text = doc.line(row).to_string();
                    text += doc.eol().as_str();
                    ui.copy_text(&text);
                    if cmd == Cut {
                        self.apply_edit(Edit::DeleteLine);
                    }
                } else {
                    ui.copy_text(doc.selected_text());
                    if cmd == Cut {
                        self.apply_edit(Edit::Delete);
                    }
                }
            }
            CopyPath => ui.copy_text(self.tab().caption()),
            CopyName => ui.copy_text(self.visible_tab_name(self.current)),
            CopyFolder => {
                if let Some(path) = self.doc().path().and_then(|p| p.parent()) {
                    ui.copy_text(crate::appearance_io::display_path(path));
                }
            }
            Paste => {
                if let Some(text) = ui.clipboard_text() {
                    self.insert_paste(&text);
                } else {
                    self.notify(self.tr("剪贴板中没有可粘贴的文本", "No text on clipboard"));
                }
            }
            Delete => self.apply_edit(Edit::Delete),
            SelectAll => self.apply_edit(Edit::SelectAll),
            SelectLine => self.apply_edit(Edit::SelectLine),
            Indent => self.apply_edit(Edit::Tab),
            Unindent => self.apply_edit(Edit::Unindent),
            Duplicate => self.apply_edit(Edit::Duplicate),
            DeleteLine => self.apply_edit(Edit::DeleteLine),
            MoveUp => self.apply_edit(Edit::MoveUp),
            MoveDown => self.apply_edit(Edit::MoveDown),
            JoinLines => self.apply_edit(Edit::JoinLines),
            SortAsc => self.apply_edit(Edit::SortAsc),
            SortDesc => self.apply_edit(Edit::SortDesc),
            ReverseLines => self.apply_edit(Edit::ReverseLines),
            RemoveDuplicates => self.apply_edit(Edit::RemoveDuplicates),
            RemoveEmpty => self.apply_edit(Edit::RemoveEmpty),
            Upper => self.apply_edit(Edit::Upper),
            Lower => self.apply_edit(Edit::Lower),
            TitleCase => self.apply_edit(Edit::TitleCase),
            SwapCase => self.apply_edit(Edit::SwapCase),
            ToggleComment => self.apply_edit(Edit::ToggleComment),
            BlockComment => self.apply_edit(Edit::BlockComment),
            TrimEnd => self.apply_edit(Edit::TrimEnd),
            TrimStart => self.apply_edit(Edit::TrimStart),
            TrimBoth => self.apply_edit(Edit::TrimBoth),
            TabsToSpaces => self.apply_edit(Edit::TabsToSpaces),
            SpacesToTabs => self.apply_edit(Edit::SpacesToTabs),
            InsertStamp => self.apply_edit(Edit::InsertStamp),
            ReadOnly => self.tab_mut().read_only = !self.tab().read_only,
            Find => self.start_search(SearchMode::Find),
            Replace => self.start_search(SearchMode::Replace),
            FindFiles => self.start_search(SearchMode::Files),
            FindNext | FindPrev => self.find_next(cmd == FindPrev),
            FindSelection | FindSelectionPrev => self.find_selection(cmd == FindSelectionPrev),
            Goto => {
                self.goto = (self.doc().line_index(self.doc().cursor()) + 1).to_string();
                self.prompt(Modal::GoTo);
            }
            MatchBrace => self.apply_edit(Edit::MatchBrace),
            Mark => self.start_search(SearchMode::Mark),
            Bookmark => {
                let line = self.doc().line_index(self.doc().cursor());
                self.doc_mut().toggle_bookmark(line);
                self.changed_settings = true;
            }
            NextBookmark | PrevBookmark => {
                if let Some(line) = self.doc().next_bookmark(cmd == PrevBookmark) {
                    self.doc_mut().jump(line, 0, false);
                    self.tab_mut().reveal();
                }
            }
            ClearBookmarks => self.doc_mut().clear_bookmarks(),
            CopyBookmarked => ui.copy_text(editing::bookmarked_text(self.doc())),
            DeleteBookmarked => self.apply_edit(Edit::DeleteBookmarked),
            KeepBookmarked => self.apply_edit(Edit::KeepBookmarked),
            InvertBookmarks => self.apply_edit(Edit::InvertBookmarks),
            Fullscreen => {
                self.fullscreen = !self.fullscreen;
                ui.set_fullscreen(self.fullscreen);
            }
            MenuBar => {
                self.prefs.menu_bar = !self.prefs.menu_bar;
                self.menu_revealed = false;
                self.changed_settings = true;
            }
            AlwaysTop => {
                self.always_top = !self.always_top;
                ui.set_always_on_top(self.always_top);
                self.prefs.window_pinned = self.always_top;
                self.changed_settings = true;
            }
            ThemeSystem => self.select_mode(crate::theme::Mode::System),
            ThemeClassic => self.select_family("classic", false),
            ThemeClassicDark => self.select_family("classic", true),
            ThemeModernLight => self.select_family("modern", false),
            ThemeModern => self.select_family("modern", true),
            Wrap | Whitespace | SpaceMarkers | EolMarkers | Guides | Numbers | ZoomIn | ZoomOut
            | ZoomReset | Toolbar | StatusBar => {
                let p = &mut self.prefs;
                match cmd {
                    Wrap => p.wrap = !p.wrap,
                    Whitespace => {
                        let show = !(p.whitespace && p.eol_markers);
                        p.whitespace = show;
                        p.eol_markers = show;
                    }
                    SpaceMarkers => p.whitespace = !p.whitespace,
                    EolMarkers => p.eol_markers = !p.eol_markers,
                    Guides => p.indent_guides = !p.indent_guides,
                    Numbers => p.numbers = !p.numbers,
                    ZoomIn => p.font_size = (p.font_size + 1.).min(48.),
                    ZoomOut => p.font_size = (p.font_size - 1.).max(8.),
                    ZoomReset => p.font_size = crate::appearance_io::DEFAULT_EDITOR_PX,
                    Toolbar => p.toolbar = !p.toolbar,
                    StatusBar => p.status = !p.status,
                    _ => unreachable!(),
                }
                self.apply_settings();
            }
            Workspace | Documents | Symbols => {
                let target = match cmd {
                    Workspace => Side::Folder,
                    Documents => Side::Documents,
                    _ => Side::Symbols,
                };
                self.side = if self.side == target {
                    Side::None
                } else {
                    target
                };
            }
            Split => self.move_to_other_view(),
            CloneView => self.clone_to_other_view(),
            SwitchView => self.switch_editing_view(),
            SyncVerticalScroll => self.sync_vertical_scroll = !self.sync_vertical_scroll,
            SyncHorizontalScroll => self.sync_horizontal_scroll = !self.sync_horizontal_scroll,
            FoldAll | Fold | UnfoldAll => {
                let tab = self.tab_mut();
                let regions = editing::folded_regions(&tab.doc);
                if cmd == UnfoldAll {
                    tab.folded.clear();
                } else if cmd == FoldAll {
                    tab.folded = regions.keys().copied().collect();
                } else {
                    let current = tab.doc.line_index(tab.doc.cursor());
                    if let Some((&line, _)) = regions
                        .range(..=current)
                        .rev()
                        .find(|&(_, end)| *end >= current)
                        && !tab.folded.remove(&line)
                    {
                        tab.folded.insert(line);
                    }
                }
                let current = tab.doc.line_index(tab.doc.cursor());
                if let Some(&line) = tab
                    .folded
                    .iter()
                    .find(|&&l| l < current && regions.get(&l).is_some_and(|end| *end >= current))
                {
                    tab.doc.jump(line, 0, false);
                }
                tab.view.invalidate();
                tab.reveal();
            }
            Summary => self.prompt(Modal::Summary),
            Settings => self.prompt(Modal::Settings),
            Shortcuts => self.prompt(Modal::Shortcuts),
            Record => {
                self.recorded.clear();
                self.recording = true;
            }
            Stop => self.recording = false,
            Play => self.run_macro(self.recorded.clone(), 1),
            PlayMany => self.prompt(Modal::RepeatMacro),
            SaveMacro => {
                self.macro_name.clear();
                self.prompt(Modal::SaveMacro);
            }
            Run => self.prompt(Modal::Run),
            Plugins => self.prompt(Modal::Plugins),
            UserLanguages => {
                self.user_languages.error.clear();
                self.prompt(Modal::UserLanguages);
            }
            Install => self.pick(Picker::Plugin),
            Next | Previous => self.switch_document_immediately(cmd == Next),
            OpenDocumentsDialog => self.open_document_manager(),
            TabOrderNext | TabOrderPrevious => self.step_document_tab(cmd == TabOrderNext),
            SortTabNameUp | SortTabNameDown | SortTabPathUp | SortTabPathDown | SortTabKindUp
            | SortTabKindDown | SortTabBytesUp | SortTabBytesDown | SortTabModifiedUp
            | SortTabModifiedDown => {
                use crate::open_documents::{Field, Order};
                let order = match cmd {
                    SortTabNameUp => Order::new(Field::Name, false),
                    SortTabNameDown => Order::new(Field::Name, true),
                    SortTabPathUp => Order::new(Field::Path, false),
                    SortTabPathDown => Order::new(Field::Path, true),
                    SortTabKindUp => Order::new(Field::Kind, false),
                    SortTabKindDown => Order::new(Field::Kind, true),
                    SortTabBytesUp => Order::new(Field::Bytes, false),
                    SortTabBytesDown => Order::new(Field::Bytes, true),
                    SortTabModifiedUp => Order::new(Field::Modified, false),
                    SortTabModifiedDown => Order::new(Field::Modified, true),
                    _ => unreachable!(),
                };
                self.sort_open_documents(order);
            }
            MoveTabLeft | MoveTabRight => {
                self.move_tab_neighbor(self.active_tab_bar_pane(), cmd == MoveTabRight, false);
            }
            Pin => self.toggle_tab_pin(self.current),
            About => self.prompt(Modal::About),
            CheckUpdate => self.update_action(ui, crate::updates::Action::Check),
        }
        ui.request_repaint();
    }
    pub fn insert_paste(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let clean = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\n', self.doc().eol().as_str());
        let overwrite = self.doc().overwrite();
        self.doc_mut().set_overwrite(false);
        self.apply_edit(Edit::Insert(clean));
        self.doc_mut().set_overwrite(overwrite);
    }
    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len()
            || to >= self.tabs.len()
            || from == to
            || self.tabs[from].pinned != self.tabs[to].pinned
        {
            return;
        }
        let current = self.tab().id;
        let other = self.secondary.map(|i| self.tabs[i].id);
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.tab_strip.revealed = None;
        self.current = self.tabs.iter().position(|t| t.id == current).unwrap();
        self.secondary = other.and_then(|id| self.tabs.iter().position(|t| t.id == id));
        self.changed_settings = true;
    }
    pub fn plugin_command(&mut self, id: &str) {
        if self
            .plugins
            .commands()
            .any(|c| c.id == id && c.input == notepadcp_plugins::CommandInput::PanelState)
        {
            self.notify(self.tr(
                "请从已审核面板的按钮执行此命令。",
                "Use this command's reviewed panel button.",
            ));
            return;
        }
        if self.try_plugin_text_import(id) {
            return;
        }
        if self.try_plugin_clipboard(id) {
            return;
        }
        if self.try_plugin_settings_command(id) {
            return;
        }
        if self.try_document_edit(id) {
            return;
        }
        if self.try_document_replace(id) {
            return;
        }
        if self.try_document_search(id) {
            return;
        }
        if self.try_plugin_text_export(id) {
            return;
        }
        if self.try_context_command(id) {
            return;
        }
        if self.try_event_report(id) {
            return;
        }
        let Some((host, builtin)) = self
            .plugins
            .commands()
            .find(|c| c.id == id)
            .map(|c| (c.host_tool, c.builtin_transform))
        else {
            return;
        };
        // The older market 1.0.0 and untrusted third-party pure JSON actions keep
        // their previous semantics. Only the exact newer reviewed package exposes this tool.
        if matches!(
            id,
            "cpnotepad-json-tools.format" | "cpnotepad-json-tools.minify"
        ) && self
            .plugins
            .commands()
            .any(|c| c.host_tool && c.id == "cpnotepad-json-tools.settings")
            && self.try_json_format(id)
        {
            return;
        }
        if host {
            if id == "cpnotepad-json-tools.tree" && self.toggle_json_tree_dock() {
                return;
            }
            if !self.try_json_tool(id) && !self.try_converter_tool(id) && !self.try_export_tool(id)
            {
                self.notify(self.tr(
                    "当前版本不支持此插件命令",
                    "Plugin command is not supported in this build",
                ));
            }
            return;
        }
        let mut range = self.doc().selection();
        let (export, json) =
            self.plugins
                .commands()
                .find(|c| c.id == id)
                .map_or((false, false), |c| {
                    (
                        c.output == notepadcp_plugins::CommandOutput::NewDocument,
                        c.json_transform,
                    )
                });
        if self.tab().read_only && !export {
            return;
        }
        if json && self.tab().multi.active(self.doc()) {
            self.notify(if self.prefs.english {
                "Select one JSON range at a time."
            } else {
                "请一次选择一个 JSON 片段。"
            });
            return;
        }
        let whole = range.is_empty() && (export || json);
        let caret = self.doc().cursor();
        if whole {
            range = 0..self.doc().text().len();
        }
        // The decoder stores file BOM/encoding separately. For a BOM pasted as
        // text, also leave its original bytes outside the replacement.
        if json && self.doc().text()[range.clone()].starts_with('\u{feff}') {
            range.start += '\u{feff}'.len_utf8();
        }
        let input = &self.doc().text()[range.clone()];
        if json && input.trim_matches([' ', '\t', '\n', '\r']).is_empty() {
            self.notify(if self.prefs.english {
                "No JSON to process. Enter a JSON value first."
            } else {
                "没有可处理的 JSON，请先输入 JSON 内容。"
            });
            return;
        }
        let keep_last_eol = json && whole && input.ends_with(['\r', '\n']);
        let result = if builtin
            && matches!(
                id,
                "cpnotepad-converter.hex-encode" | "cpnotepad-converter.hex-decode"
            ) {
            self.converter_hex_format()
                .and_then(|f| {
                    notepadcp_plugins::mime_converter::transform_with_format(id, input, &f)
                })
                .map_err(notepadcp_plugins::PluginError)
        } else {
            self.plugins.run_command(id, input)
        };
        match result {
            Err(e) => {
                if json && !self.prefs.english {
                    if let Some(reason) = e.0.strip_prefix("invalid JSON: ") {
                        self.notify(format!("JSON 格式有误：{reason}"));
                    } else {
                        self.notify(e.to_string());
                    }
                } else {
                    self.notify(e.to_string());
                }
            }
            Ok(text) if export => {
                self.new_tab();
                if let Err(e) = self.doc_mut().replace_range(0..0, &text) {
                    self.notify(e.to_string());
                    return;
                }
                let _ = self.doc_mut().set_selection(0, text.len());
                self.tab_mut().reveal();
            }
            Ok(mut text) => {
                if json {
                    let eol = self.doc().eol().as_str();
                    if eol != "\n" {
                        text = text.replace('\n', eol);
                    }
                    if keep_last_eol {
                        text.push_str(eol);
                    }
                    if text.len() > notepadcp_plugins::MAX_COMMAND_OUTPUT {
                        self.notify(if self.prefs.english {
                            "Formatted JSON exceeds 1 MiB."
                        } else {
                            "格式化后的 JSON 超过 1 MiB。"
                        });
                        return;
                    }
                }
                let end = range.start + text.len();
                if let Err(e) = self.doc_mut().replace_range(range.clone(), &text) {
                    self.notify(e.to_string());
                    return;
                }
                if whole {
                    let mut pos = caret.min(self.doc().text().len());
                    while !self.doc().text().is_char_boundary(pos) {
                        pos -= 1;
                    }
                    let _ = self.doc_mut().set_selection(pos, pos);
                } else {
                    let _ = self
                        .doc_mut()
                        .set_selection(if range.is_empty() { end } else { range.start }, end);
                }
                self.tab_mut().reveal();
            }
        }
        self.editor_focus();
    }
}
