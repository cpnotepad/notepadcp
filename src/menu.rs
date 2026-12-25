//! Shared command catalogue for the menu bar, toolbar, context menu and keyboard.
use crate::{
    app::{Editor, Modal, Side},
    files::Flow,
};
use cpui::{IconName, Key, Shortcut, Ui};
use notepadcp_core::{Encoding, Eol};

macro_rules! commands {
 ($($id:ident => ($zh:literal, $en:literal, $key:literal, $icon:literal)),* $(,)?) => {
  #[derive(Clone,Copy,PartialEq,Eq,Debug)]
  pub enum Cmd{$($id),*}
  impl Cmd{
   pub const ALL:&'static [Cmd]=&[$(Cmd::$id),*];
   pub fn info(self)->(&'static str,&'static str,&'static str,&'static str){match self{$(Self::$id=>($zh,$en,$key,$icon)),*}}
   pub fn label(self,english:bool)->&'static str{let (zh,en,_,_)=self.info();if english{en}else{zh}}
   pub fn key(self)->&'static str{match self{$(Self::$id=>stringify!($id)),*}}
   pub fn icon(self)->&'static str{self.info().3}
   pub fn binding(self)->Option<Shortcut>{
      #[cfg(target_os="macos")]
      {
       let apple=match self {
        Self::Column=>Some("ctrl-alt-c"), Self::FoldAll=>Some("ctrl-alt-0"),
        Self::UnfoldAll=>Some("ctrl-alt-shift-0"), _=>None,
       };
       if let Some(apple)=apple {return Shortcut::parse(apple);}
      }
      Shortcut::parse(self.info().2)
   }
  }
 };
}
commands! {
 New=>("新建","New","mod-n","new"),
 Open=>("打开…","Open…","mod-o","open"),
 Folder=>("打开文件夹为工作区…","Open Folder as Workspace…","","folder"),
 LoadSession=>("载入会话…","Load Session…","",""),
 SaveSession=>("保存会话…","Save Session…","",""),
 Reload=>("从磁盘重新加载","Reload from Disk","",""),
 Save=>("保存","Save","mod-s","save"),
 SaveAs=>("另存为…","Save As…","mod-alt-s","save-as"),
 SaveCopy=>("保存副本为…","Save a Copy As…","",""),
 Rename=>("重命名…","Rename…","",""),
 SaveAll=>("全部保存","Save All","mod-shift-s","save-all"),
 Close=>("关闭","Close","mod-w","close"),
 CloseAll=>("全部关闭","Close All","mod-shift-w","close-all"),
 CloseOthers=>("关闭其他标签","Close All but This","",""),
 CloseButPinned=>("关闭未固定标签","Close All but Pinned","",""),
 CloseLeft=>("关闭左侧标签","Close All to the Left","",""),
 CloseRight=>("关闭右侧标签","Close All to the Right","",""),
 CloseUnchanged=>("关闭未修改标签","Close All Unchanged","",""),
 Reopen=>("重新打开最近关闭的文件","Restore Recent File","mod-shift-t","reopen"),
 Print=>("打印…","Print…","mod-p","print"),
 Exit=>("退出","Exit","alt-f4",""),
 Undo=>("撤销","Undo","mod-z","undo"),
 Redo=>("重做","Redo","mod-y","redo"),
 Cut=>("剪切","Cut","mod-x","cut"),
 Copy=>("复制","Copy","mod-c","copy"),
 Paste=>("粘贴","Paste","mod-v","paste"),
 Delete=>("删除","Delete","delete",""),
 SelectAll=>("全选","Select All","mod-a",""),
 SelectLine=>("选择当前行","Select Current Line","",""),
 CopyPath=>("复制完整路径","Copy Full File Path","",""),
 CopyName=>("复制文件名","Copy File Name","",""),
 CopyFolder=>("复制目录路径","Copy Directory Path","",""),
 Indent=>("增加缩进","Indent","",""),
 Unindent=>("减少缩进","Unindent","shift-tab",""),
 Duplicate=>("复制当前行或选区","Duplicate Current Line / Selection","mod-d",""),
 DeleteLine=>("删除当前行","Delete Current Line","mod-shift-l",""),
 MoveUp=>("上移当前行","Move Up Current Line","mod-shift-up",""),
 MoveDown=>("下移当前行","Move Down Current Line","mod-shift-down",""),
 JoinLines=>("合并行","Join Lines","mod-j",""),
 SortAsc=>("升序排列","Sort Lines Ascending","",""),
 SortDesc=>("降序排列","Sort Lines Descending","",""),
 ReverseLines=>("反转行序","Reverse Line Order","",""),
 RemoveDuplicates=>("删除重复行","Remove Duplicate Lines","",""),
 RemoveEmpty=>("删除空行","Remove Empty Lines","",""),
 Upper=>("转为大写","UPPERCASE","mod-shift-u",""),
 Lower=>("转为小写","lowercase","mod-u",""),
 TitleCase=>("首字母大写","Proper Case","",""),
 SwapCase=>("反转大小写","Invert Case","",""),
 ToggleComment=>("切换行注释","Toggle Line Comment","mod-q",""),
 BlockComment=>("区块注释","Block Comment","mod-shift-q",""),
 TrimEnd=>("清除行尾空白","Trim Trailing Space","",""),
 TrimStart=>("清除行首空白","Trim Leading Space","",""),
 TrimBoth=>("清除首尾空白","Trim Leading and Trailing Space","",""),
 TabsToSpaces=>("制表符转空格","TAB to Space","",""),
 SpacesToTabs=>("空格转制表符","Space to TAB","",""),
 InsertStamp=>("插入日期和时间 (UTC)","Date and Time (UTC)","",""),
 Column=>("列编辑器…","Column Editor…","alt-c",""),
 Complete=>("自动补全","Auto-Completion","mod-space",""),
 ReadOnly=>("只读模式","Read Only","","readonly"),
 Find=>("查找…","Find…","mod-f","find"),
 Replace=>("替换…","Replace…","mod-h","replace"),
 FindFiles=>("在文件中查找…","Find in Files…","mod-shift-f","search-files"),
 FindNext=>("查找下一个","Find Next","f3","next"),
 FindPrev=>("查找上一个","Find Previous","shift-f3","previous"),
 FindSelection=>("查找选区下一个","Find Next Selected","mod-f3",""),
 FindSelectionPrev=>("查找选区上一个","Find Previous Selected","mod-shift-f3",""),
 Goto=>("转到…","Go To…","mod-g",""),
 MatchBrace=>("转到匹配的括号","Go to Matching Brace","mod-b",""),
 Mark=>("标记…","Mark…","mod-m",""),
 Bookmark=>("设置或取消书签","Toggle Bookmark","mod-f2","bookmark"),
 NextBookmark=>("下一个书签","Next Bookmark","f2",""),
 PrevBookmark=>("上一个书签","Previous Bookmark","shift-f2",""),
 ClearBookmarks=>("清除所有书签","Clear All Bookmarks","",""),
 CopyBookmarked=>("复制书签行","Copy Bookmarked Lines","",""),
 DeleteBookmarked=>("删除书签行","Remove Bookmarked Lines","",""),
 KeepBookmarked=>("仅保留书签行","Remove Unmarked Lines","",""),
 InvertBookmarks=>("反转书签","Inverse Bookmark","",""),
 Fullscreen=>("全屏模式","Toggle Full Screen","f11","fullscreen"),
 AlwaysTop=>("窗口置顶","Keep Window on Top","","window-pin"),
 Wrap=>("自动换行","Word Wrap","","wrap"),
 Whitespace=>("显示所有字符","Show All Characters","","whitespace"),
 SpaceMarkers=>("显示空格和制表符","Show Spaces and Tabs","",""),
 EolMarkers=>("显示换行符","Show End of Line","",""),
 Guides=>("显示缩进参考线","Show Indent Guide","","indent-guide"),
 Numbers=>("显示行号","Show Line Numbers","",""),
 ZoomIn=>("放大","Zoom In","mod-=","zoom-in"),
 ZoomOut=>("缩小","Zoom Out","mod--","zoom-out"),
 ZoomReset=>("恢复默认缩放","Restore Default Zoom","mod-0",""),
 Workspace=>("文件夹工作区","Folder as Workspace","","folder"),
 Documents=>("文档列表","Document List","","documents"),
 Symbols=>("函数列表","Function List","","symbols"),
 Split=>("移动到另一视图","Move to Other View","","split"),
 CloneView=>("克隆到另一视图","Clone to Other View","",""),
 SyncVerticalScroll=>("同步垂直滚动","Synchronize Vertical Scrolling","",""),
 SyncHorizontalScroll=>("同步水平滚动","Synchronize Horizontal Scrolling","",""),
 SwitchView=>("切换视图","Switch to Other View","f8",""),
 FoldAll=>("折叠所有层级","Fold All","alt-0",""),
 UnfoldAll=>("展开所有层级","Unfold All","alt-shift-0",""),
 Fold=>("切换当前层级折叠","Toggle Current Level","mod-alt-f",""),
 Summary=>("文档摘要…","Summary…","",""),
 Settings=>("首选项…","Preferences…","mod-,","settings"),
 ThemeSystem=>("跟随系统","Follow System","",""),
 ThemeClassic=>("经典 · 浅色","Classic · Light","",""),
 ThemeClassicDark=>("经典 · 深色","Classic · Dark","",""),
 ThemeModernLight=>("现代 · 浅色","Modern · Light","",""),
 ThemeModern=>("现代 · 深色","Modern · Dark","",""),
 MenuBar=>("显示菜单栏","Show Menu Bar","",""),
 Toolbar=>("显示工具栏","Show Toolbar","",""),
 StatusBar=>("显示状态栏","Show Status Bar","",""),
 Shortcuts=>("快捷键管理…","Shortcut Mapper…","",""),
 Record=>("开始录制","Start Recording","","record"),
 Stop=>("停止录制","Stop Recording","","stop"),
 Play=>("播放宏","Playback","mod-shift-p","play"),
 PlayMany=>("运行宏多次…","Run a Macro Multiple Times…","","play-many"),
 SaveMacro=>("保存已录制的宏…","Save Current Recorded Macro…","","save-macro"),
 Run=>("运行…","Run…","f5","run"),
 Plugins=>("插件管理…","Plugins Admin…","","plugin"),
 Install=>("安装本地插件…","Install Local Plugin…","",""),
 Next=>("下一个文档","Next Document","ctrl-tab",""),
 Previous=>("上一个文档","Previous Document","ctrl-shift-tab",""),
 TabOrderNext=>("转到右侧标签","Next Tab in Order","ctrl-pageup",""),
 TabOrderPrevious=>("转到左侧标签","Previous Tab in Order","ctrl-pagedown",""),
 OpenDocumentsDialog=>("窗口…","Windows…","",""),
 SortTabNameUp=>("名称 A 到 Z","Name A to Z","",""),
 SortTabNameDown=>("名称 Z 到 A","Name Z to A","",""),
 SortTabPathUp=>("路径 A 到 Z","Path A to Z","",""),
 SortTabPathDown=>("路径 Z 到 A","Path Z to A","",""),
 SortTabKindUp=>("类型 A 到 Z","Type A to Z","",""),
 SortTabKindDown=>("类型 Z 到 A","Type Z to A","",""),
 SortTabBytesUp=>("内容从短到长","Content Length Ascending","",""),
 SortTabBytesDown=>("内容从长到短","Content Length Descending","",""),
 SortTabModifiedUp=>("修改时间从旧到新","Modified Time Ascending","",""),
 SortTabModifiedDown=>("修改时间从新到旧","Modified Time Descending","",""),
 MoveTabLeft=>("左移标签","Move Tab Left","ctrl-shift-pageup",""),
 MoveTabRight=>("右移标签","Move Tab Right","ctrl-shift-pagedown",""),
 Pin=>("固定标签页","Pin Tab","","pin"),
 About=>("关于 NotepadCP","About NotepadCP","f1",""),
 CheckUpdate=>("检查更新…","Check for Updates…","",""),
 UserLanguages=>("管理自定义语言…","Manage User Defined Languages…","","language"),
}
use Cmd::*;
pub const TOOLBAR: &[&[Cmd]] = &[
    &[
        New, Open, Save, SaveAs, SaveAll, Close, CloseAll, Reopen, Print,
    ],
    &[Cut, Copy, Paste],
    &[Undo, Redo],
    &[Find, Replace, FindFiles, FindPrev, FindNext],
    &[ZoomIn, ZoomOut],
    &[Wrap, Whitespace, Guides, Bookmark],
    &[Record, Stop, Play, PlayMany, SaveMacro],
    &[Run, Workspace, Documents, Symbols, Split],
    &[AlwaysTop, UserLanguages, Plugins, Settings],
];
pub(crate) const EXTRA_TOOLBAR_ACTIONS: &[Cmd] = &[
    SaveAs,
    Reopen,
    FindPrev,
    FindNext,
    Documents,
    Symbols,
    UserLanguages,
];

impl Editor {
    fn language_item(&mut self, ui: &mut Ui<'_>, id: String, name: Option<String>) {
        let name = name.unwrap_or_else(|| self.syntax_name(&id));
        let checked = if id == crate::markdown::LANGUAGE {
            self.tab().markdown_preset(&self.plugins).is_none()
                && self.tab().lang(&self.plugins) == id
        } else if let Some(preset) = crate::markdown::Preset::from_choice(&id) {
            self.tab().markdown_preset(&self.plugins) == Some(preset)
        } else {
            self.tab().lang(&self.plugins) == id
        };
        if ui.menu_item(name).checked(checked).clicked() {
            self.set_tab_language(Some(id));
            self.editor_focus();
        }
    }

    pub fn reopen_path(&self) -> Option<&std::path::PathBuf> {
        self.closed
            .iter()
            .rev()
            .chain(self.prefs.recent.iter())
            .find(|path| {
                !self
                    .tabs
                    .iter()
                    .any(|t| t.doc.path() == Some(path.as_path()))
            })
    }
    pub fn enabled(&self, c: Cmd) -> bool {
        let t = self.tab();
        let doc = &t.doc;
        match c {
            Undo => doc.can_undo() && !t.read_only,
            Redo => doc.can_redo() && !t.read_only,
            Save => !t.read_only && (t.dirty() || doc.path().is_none()),
            SaveSession => self.tabs.iter().any(|t| t.doc.path().is_some()),
            SaveAll => self.tabs.iter().any(|t| t.dirty() && !t.read_only),
            Copy | Cut => {
                (c == Copy || !t.read_only)
                    && (self.prefs.copy_cut_line
                        || !doc.selection().is_empty()
                        || t.multi.selected(doc).is_some())
            }

            Reload | CopyPath | CopyFolder => doc.path().is_some(),
            Rename => {
                doc.path().is_none()
                    || cfg!(any(
                        windows,
                        target_os = "linux",
                        target_os = "android",
                        target_vendor = "apple"
                    ))
            }
            Close | CloseAll => self.can_close_tab(self.current),
            CloseOthers => self.has_flow_targets(crate::files::Flow::CloseOthers),
            CloseButPinned => self.has_flow_targets(crate::files::Flow::CloseButPinned),
            CloseLeft => self.has_flow_targets(crate::files::Flow::CloseLeft),
            CloseRight => self.has_flow_targets(crate::files::Flow::CloseRight),
            CloseUnchanged => self.has_flow_targets(crate::files::Flow::CloseUnchanged),
            Next | Previous => self.has_switchable_documents(),
            TabOrderNext | TabOrderPrevious => self
                .tab_member_neighbor(self.active_tab_bar_pane(), c == TabOrderNext, true)
                .is_some(),
            MoveTabLeft | MoveTabRight => self
                .tab_member_neighbor(self.active_tab_bar_pane(), c == MoveTabRight, false)
                .is_some_and(|(active, other)| self.tabs[active].pinned == self.tabs[other].pinned),
            Pin => self.prefs.tab_pin_controls,
            SwitchView | SyncVerticalScroll | SyncHorizontalScroll => self.secondary.is_some(),
            CloneView => !self.clone_visible(),
            Reopen => self.reopen_path().is_some(),
            Record => !self.recording,
            Stop => self.recording,
            Play | PlayMany | SaveMacro => !self.recording && !self.recorded.is_empty(),
            CopyBookmarked | ClearBookmarks | PrevBookmark | NextBookmark => {
                !doc.bookmarks().is_empty()
            }
            KeepBookmarked | DeleteBookmarked => !t.read_only && !doc.bookmarks().is_empty(),
            Column | Complete | Paste | Delete | Indent | Unindent | Duplicate | DeleteLine
            | MoveUp | MoveDown | JoinLines | SortAsc | SortDesc | ReverseLines
            | RemoveDuplicates | RemoveEmpty | Upper | Lower | TitleCase | SwapCase
            | ToggleComment | BlockComment | TrimEnd | TrimStart | TrimBoth | TabsToSpaces
            | SpacesToTabs | InsertStamp => !t.read_only,
            _ => true,
        }
    }
    pub fn checked(&self, c: Cmd) -> bool {
        match c {
            ReadOnly => self.tab().read_only,
            SyncVerticalScroll => self.secondary.is_some() && self.sync_vertical_scroll,
            SyncHorizontalScroll => self.secondary.is_some() && self.sync_horizontal_scroll,
            Pin => self.tab().pinned,
            Fullscreen => self.fullscreen,
            AlwaysTop => self.always_top,
            Wrap => self.prefs.wrap,
            Whitespace => self.prefs.whitespace && self.prefs.eol_markers,
            SpaceMarkers => self.prefs.whitespace,
            EolMarkers => self.prefs.eol_markers,
            Guides => self.prefs.indent_guides,
            Numbers => self.prefs.numbers,
            Workspace => self.side == Side::Folder,
            Documents => self.side == Side::Documents,
            Symbols => self.side == Side::Symbols,
            Record => self.recording,
            MenuBar => self.prefs.menu_bar,
            Toolbar => self.prefs.toolbar,
            StatusBar => self.prefs.status,
            ThemeSystem => self.theme_choices().mode == crate::theme::Mode::System,
            ThemeClassic => {
                self.theme_choices().mode == crate::theme::Mode::Light
                    && self.current_family(false).id == "classic"
            }
            ThemeClassicDark => {
                self.theme_choices().mode == crate::theme::Mode::Dark
                    && self.current_family(true).id == "classic"
            }
            ThemeModernLight => {
                self.theme_choices().mode == crate::theme::Mode::Light
                    && self.current_family(false).id == "modern"
            }
            ThemeModern => {
                self.theme_choices().mode == crate::theme::Mode::Dark
                    && self.current_family(true).id == "modern"
            }
            _ => false,
        }
    }
    pub fn close_multiple_menu(&mut self, ui: &mut Ui<'_>) {
        ui.submenu(self.tr("关闭多个标签", "Close Multiple Documents"))
            .children(|ui| {
                self.items(
                    ui,
                    &[
                        CloseOthers,
                        CloseButPinned,
                        CloseLeft,
                        CloseRight,
                        CloseUnchanged,
                    ],
                );
            });
    }
    pub fn items(&mut self, ui: &mut Ui<'_>, items: &[Cmd]) {
        for &c in items {
            let label = if c == Cmd::Pin && self.tab().pinned {
                self.tr("取消固定标签页", "Unpin Tab")
            } else {
                c.label(self.prefs.english)
            };
            let item = ui.menu_item(label).disabled(!self.enabled(c));
            let item = if self.checked(c) {
                item.checked(true)
            } else if let Some(icon) = self.icons.get(c.icon(), self.skin().set) {
                item.icon(icon)
            } else {
                item
            };
            let item = if let Some(s) = self.binding(c) {
                item.shortcut(s)
            } else {
                item
            };
            if item.clicked() {
                self.command(ui, c);
            }
        }
    }
    fn group(&mut self, ui: &mut Ui<'_>, zh: &str, en: &str, items: &[Cmd]) {
        ui.submenu(self.tr(zh, en))
            .children(|ui| self.items(ui, items));
    }
    pub(crate) fn recent_file_label(&self, path: &std::path::Path) -> String {
        use unicode_segmentation::UnicodeSegmentation;
        let name = if self.prefs.recent_full_path {
            crate::appearance_io::display_path(path)
        } else {
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned()
        };
        let limit = self.prefs.recent_label_max;
        if limit == 0 || name.graphemes(true).count() <= limit {
            return name;
        }
        let mut text: String = name.graphemes(true).take(limit.saturating_sub(1)).collect();
        text.push('…');
        text
    }

    fn recent_file_items(&mut self, ui: &mut Ui<'_>) {
        for path in self.prefs.recent.clone() {
            if ui.menu_item(self.recent_file_label(&path)).clicked() {
                self.open_path(&path);
            }
        }
        ui.menu_separator();
        if ui
            .menu_item(self.tr("清空最近文件", "Clear Recent Files"))
            .clicked()
        {
            self.prefs.recent.clear();
            self.changed_settings = true;
        }
    }

    fn menu_at(&mut self, ui: &mut Ui<'_>, group: usize) {
        match group {
            0 => {
                self.items(ui, &[New, Open, Folder, Reload]);
                ui.menu_separator();
                self.items(ui, &[Save, SaveAs, SaveCopy, SaveAll, Rename]);
                ui.menu_separator();
                self.items(ui, &[Close, CloseAll]);
                self.close_multiple_menu(ui);
                self.items(ui, &[Reopen]);
                ui.menu_separator();
                self.items(ui, &[LoadSession, SaveSession]);
                ui.menu_separator();
                self.items(ui, &[Print]);
                if self.prefs.recent_in_submenu {
                    ui.submenu(self.tr("最近打开", "Recent Files"))
                        .disabled(self.prefs.recent.is_empty())
                        .children(|ui| self.recent_file_items(ui));
                } else if !self.prefs.recent.is_empty() {
                    ui.menu_separator();
                    self.recent_file_items(ui);
                }
                ui.menu_separator();
                self.items(ui, &[Exit]);
            }
            1 => {
                self.items(ui, &[Undo, Redo]);
                ui.menu_separator();
                self.items(
                    ui,
                    &[Cut, Copy, Paste, Delete, SelectAll, SelectLine, Complete],
                );
                ui.menu_separator();
                self.group(
                    ui,
                    "复制到剪贴板",
                    "Copy to Clipboard",
                    &[CopyPath, CopyName, CopyFolder],
                );
                self.group(ui, "缩进", "Indent", &[Indent, Unindent]);
                self.items(ui, &[Column]);
                self.group(
                    ui,
                    "转换大小写",
                    "Convert Case to",
                    &[Upper, Lower, TitleCase, SwapCase],
                );
                self.group(
                    ui,
                    "行操作",
                    "Line Operations",
                    &[
                        Duplicate,
                        DeleteLine,
                        MoveUp,
                        MoveDown,
                        JoinLines,
                        SortAsc,
                        SortDesc,
                        ReverseLines,
                        RemoveDuplicates,
                        RemoveEmpty,
                    ],
                );
                self.group(
                    ui,
                    "注释",
                    "Comment / Uncomment",
                    &[ToggleComment, BlockComment],
                );
                self.group(
                    ui,
                    "空白操作",
                    "Blank Operations",
                    &[TrimEnd, TrimStart, TrimBoth, TabsToSpaces, SpacesToTabs],
                );
                ui.submenu(self.tr("文档格式转换", "EOL Conversion"))
                    .disabled(self.tab().read_only)
                    .children(|ui| {
                        for (format, label) in [
                            (Eol::CrLf, "Windows (CR LF)"),
                            (Eol::Lf, "Unix (LF)"),
                            (Eol::Cr, "Macintosh (CR)"),
                        ] {
                            if ui
                                .menu_item(label)
                                .checked(self.doc().eol() == format)
                                .clicked()
                            {
                                self.doc_mut().set_eol(format);
                                self.tab_mut().reveal();
                                self.editor_focus();
                            }
                        }
                    });
                self.items(ui, &[InsertStamp, ReadOnly]);
            }
            2 => {
                self.items(
                    ui,
                    &[
                        Find,
                        FindNext,
                        FindPrev,
                        FindSelection,
                        FindSelectionPrev,
                        Replace,
                        FindFiles,
                    ],
                );
                ui.menu_separator();
                self.items(ui, &[Goto, MatchBrace, Mark]);
                self.group(
                    ui,
                    "书签",
                    "Bookmark",
                    &[
                        Bookmark,
                        NextBookmark,
                        PrevBookmark,
                        ClearBookmarks,
                        CopyBookmarked,
                        DeleteBookmarked,
                        KeepBookmarked,
                        InvertBookmarks,
                    ],
                );
            }
            3 => {
                self.items(ui, &[AlwaysTop, Fullscreen]);
                ui.menu_separator();
                self.group(
                    ui,
                    "显示符号",
                    "Show Symbol",
                    &[Whitespace, SpaceMarkers, EolMarkers, Guides, Numbers],
                );
                self.group(ui, "缩放", "Zoom", &[ZoomIn, ZoomOut, ZoomReset]);
                self.items(
                    ui,
                    &[Wrap, SwitchView, SyncVerticalScroll, SyncHorizontalScroll],
                );
                self.group(
                    ui,
                    "移动或克隆当前文档",
                    "Move/Clone Current Document",
                    &[Split, CloneView],
                );
                ui.menu_separator();
                self.items(ui, &[Workspace, Documents, Symbols, Summary]);
                ui.menu_separator();
                self.items(ui, &[Fold, FoldAll, UnfoldAll]);
            }
            4 => {
                ui.menu_label(self.tr("转换为", "Convert to"));
                for enc in Encoding::ALL {
                    if ui
                        .menu_item(enc.label())
                        .checked(self.doc().encoding() == enc)
                        .disabled(self.tab().read_only)
                        .clicked()
                    {
                        self.doc_mut().set_encoding(enc);
                        self.editor_focus();
                    }
                }
                ui.menu_separator();
                ui.submenu(self.tr("按指定编码重新打开", "Reopen with Encoding"))
                    .disabled(self.doc().path().is_none() || self.doc().is_dirty())
                    .children(|ui| {
                        for enc in Encoding::ALL {
                            if ui.menu_item(enc.label()).clicked() {
                                self.revert(Some(enc));
                                self.editor_focus();
                            }
                        }
                    });
            }
            5 => {
                if ui
                    .menu_item(self.tr("自动检测", "Autodetect"))
                    .checked(self.tab().language.is_none())
                    .clicked()
                {
                    self.set_tab_language(None);
                    self.editor_focus();
                }
                if ui
                    .menu_item(self.tr("普通文本", "Normal Text"))
                    .checked(self.tab().language.as_deref() == Some("text"))
                    .clicked()
                {
                    self.set_tab_language(Some("text".into()));
                    self.editor_focus();
                }
                ui.menu_separator();
                let languages: Vec<_> = self
                    .plugins
                    .languages()
                    .filter(|l| {
                        self.plugins.user_language_name(l.id).is_none()
                            && l.id != crate::markdown::LANGUAGE
                    })
                    .map(|l| l.id.to_owned())
                    .collect();
                for lang in languages {
                    self.language_item(ui, lang, None);
                }
                ui.menu_separator();
                if crate::markdown::available(&self.plugins) {
                    self.language_item(
                        ui,
                        crate::markdown::LANGUAGE.into(),
                        Some(self.markdown_system_label().into()),
                    );
                    for preset in crate::markdown::Preset::ALL {
                        self.language_item(
                            ui,
                            preset.choice().into(),
                            Some(preset.menu_label(self.prefs.english)),
                        );
                    }
                }
                ui.submenu(self.tr("自定义语言", "User Defined Language"))
                    .children(|ui| {
                        self.items(ui, &[UserLanguages]);
                        let definitions = self
                            .user_languages
                            .entries
                            .iter()
                            .map(|l| (l.id.clone(), l.name.clone()))
                            .collect::<Vec<_>>();
                        if !definitions.is_empty() {
                            ui.menu_separator();
                            for (id, name) in definitions {
                                self.language_item(ui, id, Some(name));
                            }
                        }
                    });
            }
            6 => {
                self.items(ui, &[Settings, Shortcuts]);
                ui.menu_separator();
                ui.submenu(self.tr("界面主题", "Theme")).children(|ui| {
                    self.items(ui, &[ThemeSystem]);
                    ui.menu_separator();
                    self.items(
                        ui,
                        &[
                            ThemeClassic,
                            ThemeClassicDark,
                            ThemeModernLight,
                            ThemeModern,
                        ],
                    );
                    let themes: Vec<_> = self
                        .plugins
                        .themes()
                        .filter(|t| !matches!(t.id.as_str(), "classic" | "modern"))
                        .flat_map(|t| {
                            [false, true]
                                .into_iter()
                                .map(move |dark| (t.id.clone(), t.name.clone(), dark))
                        })
                        .collect();
                    if !themes.is_empty() {
                        ui.menu_separator();
                    }
                    for (id, name, dark) in themes {
                        let mode = if dark {
                            self.tr("深色", "Dark")
                        } else {
                            self.tr("浅色", "Light")
                        };
                        let checked = self.theme_choices().mode == crate::theme::Mode::manual(dark)
                            && self.current_family(dark).id == id;
                        if ui
                            .menu_item(format!("{name} · {mode}"))
                            .checked(checked)
                            .clicked()
                        {
                            self.select_family(&id, dark);
                            self.editor_focus();
                        }
                    }
                });
                self.items(ui, &[MenuBar, Toolbar, StatusBar]);
            }
            7 => {
                self.items(ui, &[Summary, CopyPath, CopyFolder, InsertStamp]);
            }
            8 => {
                self.items(ui, &[Record, Stop, Play, PlayMany, SaveMacro]);
                if !self.prefs.macros.is_empty() {
                    ui.menu_separator();
                    for i in 0..self.prefs.macros.len() {
                        if ui
                            .menu_item(&self.prefs.macros[i].0)
                            .disabled(self.recording)
                            .clicked()
                        {
                            self.run_macro(self.prefs.macros[i].1.clone(), 1);
                        }
                    }
                    ui.submenu(self.tr("删除宏", "Remove Macro"))
                        .children(|ui| {
                            for i in 0..self.prefs.macros.len() {
                                if ui.menu_item(&self.prefs.macros[i].0).clicked() {
                                    self.prefs.macros.remove(i);
                                    self.changed_settings = true;
                                    break;
                                }
                            }
                        });
                }
            }
            9 => self.items(ui, &[Run]),
            10 => {
                self.items(ui, &[Plugins, Install]);
                ui.menu_separator();
                self.plugins_menu(ui);
            }
            11 => {
                ui.submenu(self.tr("排序方式", "Sort By")).children(|ui| {
                    self.items(
                        ui,
                        &[
                            SortTabNameUp,
                            SortTabNameDown,
                            SortTabPathUp,
                            SortTabPathDown,
                            SortTabKindUp,
                            SortTabKindDown,
                            SortTabBytesUp,
                            SortTabBytesDown,
                            SortTabModifiedUp,
                            SortTabModifiedDown,
                        ],
                    );
                });
                self.items(
                    ui,
                    &[
                        OpenDocumentsDialog,
                        Next,
                        Previous,
                        MoveTabLeft,
                        MoveTabRight,
                        Pin,
                        Documents,
                    ],
                );
                ui.menu_separator();
                let pane = self.active_tab_bar_pane();
                for row in self.document_rows(pane).into_iter().take(22) {
                    if ui
                        .menu_item(row.label())
                        .checked(self.tab().id == row.id)
                        .clicked()
                    {
                        self.activate_document_row(pane, row.id);
                    }
                }
            }
            _ => {
                self.items(ui, &[Shortcuts, About]);
                if crate::updates::SUPPORTED {
                    self.items(ui, &[CheckUpdate]);
                }
            }
        }
    }
    pub fn menus(&mut self, ui: &mut Ui<'_>) {
        let names = if self.prefs.english {
            [
                "File", "Edit", "Search", "View", "Encoding", "Language", "Settings", "Tools",
                "Macro", "Run", "Plugins", "Window", "?",
            ]
        } else {
            [
                "文件", "编辑", "搜索", "视图", "编码", "语言", "设置", "工具", "宏", "运行",
                "插件", "窗口", "?",
            ]
        };
        let max = ui.window_size().0
            - if self.prefs.menu_quick_actions {
                105.
            } else {
                40.
            };
        let font = cpui::Font::ui(ui.theme().font_size);
        let mut width = 0.;
        let mut split = names.len();
        for (i, name) in names.iter().enumerate() {
            width += ui.font_system().measure(font, name) + 21.;
            if width > max {
                split = i;
                break;
            }
        }
        ui.menu_bar().children(|ui| {
            for (i, name) in names.iter().take(split).enumerate() {
                ui.menu(name).children(|ui| self.menu_at(ui, i));
            }
            if split < names.len() {
                ui.menu("»").children(|ui| {
                    for (i, name) in names.iter().enumerate().skip(split) {
                        ui.submenu(name).children(|ui| self.menu_at(ui, i));
                    }
                });
            }
            if self.prefs.menu_quick_actions {
                self.menu_quick_actions(ui);
            }
        });
    }

    fn menu_quick_actions(&mut self, ui: &mut Ui<'_>) {
        ui.spacer();
        if menu_quick_button(
            ui,
            IconName::Plus,
            self.tr("新建文档", "New Document"),
            false,
        )
        .clicked()
        {
            self.command(ui, New);
        }
        let dropdown = menu_quick_button(
            ui,
            IconName::ChevronDown,
            self.tr("列出已打开文档", "List Open Documents"),
            false,
        );
        ui.dropdown_menu(&dropdown).children(|ui| {
            let pane = self.active_tab_bar_pane();
            let members = pane.map_or_else(
                || (0..self.tabs.len()).collect(),
                |side| self.pane_members(side),
            );
            for i in members.iter().copied().take(22) {
                let tab = &self.tabs[i];
                let name = self.visible_tab_name(i);
                let label = if tab.dirty() {
                    format!("*{name}")
                } else {
                    name.into_owned()
                };
                if ui.menu_item(label).checked(i == self.current).clicked() {
                    if let Some(side) = pane {
                        self.activate_in_pane(i, side);
                    } else {
                        self.activate(i);
                    }
                    self.editor_focus();
                }
            }
            if members.len() > 22 {
                ui.menu_separator();
                self.items(ui, &[OpenDocumentsDialog]);
            }
        });
        if menu_quick_button(
            ui,
            IconName::Close,
            self.tr("关闭当前文档", "Close Current Document"),
            !self.enabled(Close),
        )
        .clicked()
        {
            self.command(ui, Close);
        }
    }

    /// CPUI exposes the F10 gesture but not a standalone Alt key release.
    /// Don't claim an Alt combination, which may be text input on some layouts.
    pub(crate) fn menu_visibility_input(&mut self, ui: &mut Ui<'_>) -> bool {
        if self.prefs.menu_bar || self.fullscreen || !ui.window_focused() {
            self.menu_revealed = false;
            return false;
        }
        let f10 = Shortcut::parse("f10").is_some_and(|s| ui.input().shortcuts.contains(&s));
        if f10 || ui.take_key(Key::F10) {
            ui.take_key(Key::F10);
            self.menu_revealed = !self.menu_revealed;
            ui.request_repaint();
            return true;
        }
        if self.menu_revealed && ui.take_key(Key::Escape) {
            self.menu_revealed = false;
            self.editor_focus();
            return true;
        }
        false
    }
    pub fn shortcuts(&mut self, ui: &mut Ui<'_>) {
        if self.completion.is_none() && self.fullscreen && ui.key_pressed(Key::Escape) {
            self.command(ui, Fullscreen);
            return;
        }
        if self.search.mode != crate::app::SearchMode::Hidden {
            for c in [Find, Replace, FindFiles, Mark, FindNext, FindPrev, Goto] {
                if self.binding(c).is_some_and(|s| ui.shortcut_pressed(s)) {
                    self.command(ui, c);
                    return;
                }
            }
            if !self.tab().view.focused {
                return;
            }
        }
        for &c in Cmd::ALL {
            // A focused dock field is not the editor. Keep app/document navigation
            // available without routing document transformations to the hidden caret.
            if (self.converter_input_focused()
                || self.json_tree_dock_input_focused()
                || self.plugin_panel_input_focused())
                && !matches!(
                    c,
                    New | Open
                        | Save
                        | SaveAs
                        | SaveAll
                        | Close
                        | Next
                        | Previous
                        | Reopen
                        | Settings
                )
            {
                continue;
            }
            if matches!(
                c,
                Cut | Copy | Paste | Delete | Undo | Redo | SelectAll | Unindent | Exit
            ) {
                continue;
            }
            // The canvas also owns unmodified PageUp/PageDown. Recognize
            // the explicit tab-move chord before that claim and consume only
            // its named key so the buffer cannot move as a side effect.
            let move_tab = matches!(
                c,
                MoveTabLeft | MoveTabRight | TabOrderNext | TabOrderPrevious
            );
            if self.binding(c).is_some_and(|s| {
                if move_tab {
                    ui.input().shortcuts.contains(&s)
                } else {
                    ui.shortcut_pressed(s)
                }
            }) {
                if move_tab {
                    ui.take_key(if matches!(c, MoveTabLeft | TabOrderNext) {
                        Key::PageUp
                    } else {
                        Key::PageDown
                    });
                    if self.enabled(c) {
                        self.command(ui, c);
                    }
                    return;
                }
                if self.enabled(c) {
                    self.command(ui, c);
                    return;
                }
            }
        }
        if let Some(id) = self.plugin_shortcut_pressed(ui) {
            self.plugin_command(&id);
            return;
        }
        if ui.shortcut_pressed(Shortcut::command(Key::F4)) {
            self.begin_flow(ui, Flow::Close);
        }
        if ui.shortcut_pressed(Shortcut::command('s').shift().alt()) {
            self.prompt(Modal::Settings);
        }
    }
}
fn menu_quick_button(
    ui: &mut Ui<'_>,
    icon: IconName,
    label: &str,
    disabled: bool,
) -> cpui::Response {
    // CPUI's icon-only button intentionally forces a square. Use an empty
    // text slot and zero padding/gap instead, preserving the 22-pixel hit
    // width and the original height in both classic and modern menus.
    let mut theme = ui.theme();
    theme.spacing = 0.;
    ui.with_theme(theme, |ui| {
        ui.button("")
            .icon(icon)
            .small()
            .w(22.)
            .ghost()
            .aria_label(label)
            .tab_stop(false)
            .tooltip(label)
            .disabled(disabled)
            .response()
    })
}

pub fn language_label(id: &str) -> String {
    match id {
        "text" => "Normal Text".into(),
        "cpp" => "C++".into(),
        "csharp" => "C#".into(),
        "javascript" => "JavaScript".into(),
        "typescript" => "TypeScript".into(),
        "html" | "css" | "json" | "xml" | "php" | "sql" | "yaml" | "toml" | "c" => {
            id.to_uppercase()
        }
        _ => {
            let mut chars = id.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        }
    }
}
