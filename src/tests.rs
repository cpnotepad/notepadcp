//! Drive the real CPUI application and custom painting path, without a display server.
//! All documents, preferences, macros and plugin installs live in private temporary directories.
use crate::{
    app::{Editor, Modal, SearchMode, Side},
    editing::Edit,
    files::Picker,
    menu::Cmd,
};
use cpui::{App, Context, FileDialogKind, FrameOutput, Key, Offscreen, Shortcut, Window};
use std::{fs, path::PathBuf};
use tempfile::TempDir;
const SOURCE: &str = r#"//! Small, reusable utilities for a local reading list.
use std::collections::BTreeSet;

#[derive(Debug, Clone)]
pub struct Chapter {
    pub title: String,
    pub pages: u32,
}

impl Chapter {
    // 跳过已读章节，保留原来的顺序。
    pub fn unread(&self, seen: &BTreeSet<String>) -> bool {
        !seen.contains(&self.title)
    }
}

fn main() {
    let shelf = ["The Little Prince", "The Hobbit", "流浪地球"];
    for (index, title) in shelf.iter().enumerate() {
        println!("{}. {}", index + 1, title);
    }
}
"#;
struct Desktop {
    app: Editor,
    ctx: Context,
    surface: Offscreen,
    root: TempDir,
    instant: std::time::Instant,
}
impl Desktop {
    fn new(w: f32, h: f32) -> Self {
        Self::new_at_scale(w, h, 1.)
    }

    fn new_at_scale(w: f32, h: f32, scale: f32) -> Self {
        let root = tempfile::tempdir().unwrap();
        let app = Editor::open(root.path().join("config"), true, vec![]);
        let mut ctx = Context::new(app.skin().ui);
        ctx.set_window_focused(true);
        let surface = Offscreen::with_fonts(w, h, scale, &crate::appearance_io::editor_fonts())
            .expect("CPUI software renderer");
        let mut s = Self {
            app,
            ctx,
            surface,
            root,
            instant: std::time::Instant::now(),
        };
        s.settle();
        s
    }
    fn frame(&mut self) -> FrameOutput {
        self.instant += std::time::Duration::from_millis(64);
        self.ctx.input.time = Some(self.instant);
        self.ctx.frame(&mut self.surface, &mut self.app)
    }
    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame();
        }
    }
    fn shortcut(&mut self, binding: &str) -> FrameOutput {
        let s = Shortcut::parse(binding).unwrap();
        self.ctx.input.command = s.mods.ctrl || s.mods.cmd;
        self.ctx.input.shift = s.mods.shift;
        self.ctx.input.push_shortcut(s);
        let out = self.frame();
        self.ctx.input.shift = false;
        self.ctx.input.command = false;
        out
    }
    fn text(&mut self, value: &str) {
        self.ctx.input.text.push_str(value);
        self.frame();
    }
    fn key(&mut self, key: Key) {
        self.ctx.input.push_key(key);
        self.frame();
    }
    fn click(&mut self, x: f32, y: f32) {
        self.ctx.input.pointer = Some((x, y));
        self.frame();
        self.ctx.input.down = true;
        self.ctx.input.pressed = true;
        self.frame();
        self.ctx.input.down = false;
        self.ctx.input.released = true;
        self.frame();
        self.settle();
    }
    fn snapshot(&mut self, name: &str) {
        for _ in 0..9 {
            self.frame();
        }
        let s = self.surface.snapshot();
        let shade = s.pixels[0];
        assert!(s.pixels.iter().filter(|&&c| c != shade).count() > 2000);
        let Some(dir) = std::env::var_os("NCP_TEST_OUTPUT") else {
            return;
        };
        let out = PathBuf::from(dir);
        fs::create_dir_all(&out).unwrap();
        let png = fs::File::create(out.join(format!("{name}.png"))).unwrap();
        let mut writer = png::Encoder::new(png, s.width, s.height);
        writer.set_color(png::ColorType::Rgb);
        writer.set_depth(png::BitDepth::Eight);
        let rgb: Vec<u8> = s
            .pixels
            .iter()
            .flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8])
            .collect();
        writer
            .write_header()
            .unwrap()
            .write_image_data(&rgb)
            .unwrap();
    }
    fn open(&mut self, name: &str, content: &str) {
        let p = self.root.path().join(name);
        fs::write(&p, content).unwrap();
        assert!(self.app.open_path(&p));
        self.settle();
    }
    fn samples(&mut self) {
        fs::create_dir(self.root.path().join("reading-list")).unwrap();
        self.open(
            "reading-list/README.md",
            "# NotepadCP\n\nA native editor.\n",
        );
        self.open(
            "reading-list/settings.json",
            "{\n    \"theme\": \"modern\"\n}\n",
        );
        self.open("reading-list/main.rs", SOURCE);
        self.app.doc_mut().jump(11, 11, false);
        self.app.doc_mut().toggle_bookmark(4);
        self.app.open_folder(&self.root.path().join("reading-list"));
        self.settle();
    }
}
#[test]
fn native_clean_window_close_persists_preferences_without_a_redraw() {
    for named in [false, true] {
        let mut s = Desktop::new(760., 490.);
        if named {
            s.open("clean.txt", "not changed");
        }
        s.app.prefs.english = true;
        s.app.prefs.line_gap = 7;

        assert!(s.app.close_requested(Window::MAIN));
        assert!(s.app.closing);
        assert_eq!(s.app.flow, crate::files::Flow::Idle);

        // No more CPUI frames: preferences must be committed by the callback.
        let settings: serde_json::Value =
            serde_json::from_slice(&fs::read(s.app.dir.join("preferences.json")).unwrap()).unwrap();
        assert_eq!(settings["english"], true);
        assert_eq!(settings["line_gap"], 7);
        if named {
            assert_eq!(
                fs::read_to_string(s.root.path().join("clean.txt")).unwrap(),
                "not changed"
            );
        }
    }
}

#[test]
fn editor_keyboard_ime_history_and_file_pickers() {
    let mut s = Desktop::new(1100., 680.);
    assert!(s.frame().ime);
    s.ctx.input.preedit = "ni hao".into();
    s.frame();
    assert_eq!(s.app.doc().text(), "");
    s.ctx.input.preedit.clear();
    s.text("你好 📝");
    assert_eq!(s.app.doc().text(), "你好 📝");
    s.key(Key::Enter);
    s.text("second");
    assert!(s.app.doc().text().ends_with("\nsecond"));
    s.shortcut("mod-a");
    assert_eq!(s.app.doc().selected_text(), s.app.doc().text());
    let copied = s.shortcut("mod-c");
    assert_eq!(copied.clipboard.as_deref(), Some(s.app.doc().text()));
    s.text("page");
    assert_eq!(s.app.doc().text(), "page");
    s.shortcut("mod-z");
    assert!(s.app.doc().text().contains("你好"));
    s.shortcut("mod-y");
    assert_eq!(s.app.doc().text(), "page");
    let request = s
        .shortcut("mod-s")
        .file_dialog
        .or_else(|| s.frame().file_dialog);
    let (id, dialog) = request.expect("save as picker");
    assert_eq!(dialog.kind, FileDialogKind::SaveFile);
    let path = s.root.path().join("test.txt");
    s.ctx.input.file_dialog = Some((id, vec![path.clone()]));
    s.frame();
    assert_eq!(fs::read_to_string(&path).unwrap(), "page");
    assert!(!s.app.tab().dirty());
    s.shortcut("mod-n");
    assert_eq!(s.app.tabs.len(), 2);
    let request = s
        .shortcut("mod-o")
        .file_dialog
        .or_else(|| s.frame().file_dialog);
    let (id, _) = request.expect("open picker");
    s.ctx.input.file_dialog = Some((id, vec![path]));
    s.frame();
    assert_eq!(s.app.tabs.len(), 2);
    assert_eq!(s.app.doc().text(), "page");
}
#[test]
fn frame_sizes_themes_dialogs_and_tabs() {
    let mut s = Desktop::new(1190., 700.);
    s.samples();
    assert!(!s.app.tab().syntax.is_empty());
    assert!(s.app.tab().view.rect.w > 700.);
    s.snapshot("classic");
    s.app.select_family("modern", true);
    s.app.apply_settings();
    s.snapshot("modern");
    s.app.start_search(SearchMode::Replace);
    s.app.search.value = "title".into();
    s.app.search.replacement = "label".into();
    s.snapshot("replace");
    s.app.prompt(Modal::Plugins);
    s.snapshot("plugins");
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.modal, Modal::None);
    s.app.prompt(Modal::Settings);
    s.snapshot("settings");
    s.key(Key::Escape);
    s.settle();
    s.app.start_search(SearchMode::Hidden);
    s.app.secondary = Some(1);
    s.app.right = false;
    s.app.side = Side::None;
    s.snapshot("split");
}
#[test]
fn minimum_window_with_file_search_and_modal() {
    let mut s = Desktop::new(640., 390.);
    s.samples();
    s.app.prefs.english = true;
    s.app.side = Side::None;
    s.app.start_search(SearchMode::Files);
    s.snapshot("compact-find");
    s.app.start_search(SearchMode::Hidden);
    s.app.prompt(Modal::Settings);
    s.snapshot("compact-settings");
}
#[test]
fn closing_or_saving_cannot_discard_unsaved_tabs() {
    let mut s = Desktop::new(900., 600.);
    s.text("first");
    s.shortcut("mod-n");
    s.text("second");
    s.shortcut("mod-shift-w");
    s.settle();
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    s.snapshot("close");
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.tabs.len(), 2);
    assert_eq!(s.app.doc().text(), "second");
    // Directly injected widget input does not trigger a native close event.
    s.shortcut("alt-f4");
    s.settle();
    assert_eq!(s.app.modal, Modal::None);
    assert!(!s.app.closing);
    assert!(!s.app.close_requested(Window::MAIN));
    s.settle();
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.tabs.len(), 2);
    assert!(!s.app.closing);
}
#[test]
fn command_shortcuts_are_real() {
    for &cmd in Cmd::ALL {
        if !cmd.info().2.is_empty() {
            assert!(cmd.binding().is_some(), "{cmd:?}");
        }
    }
}
#[test]
fn pointer_scroll_search_and_readonly() {
    let mut s = Desktop::new(890., 510.);
    s.open("sample.rs", &SOURCE.repeat(12));
    let rect = s.app.tab().view.rect;
    s.click(rect.x + 85., rect.y + 48.);
    assert!(s.app.doc().cursor() > 0, "click must place caret");
    s.ctx.input.scroll = 130.;
    s.frame();
    assert!(s.app.tab().view.y > 0.);
    s.shortcut("mod-f");
    s.settle();
    assert_eq!(s.app.search.mode, SearchMode::Find);
    s.text("Chapter");
    assert_eq!(s.app.search.value, "Chapter");
    s.key(Key::Enter);
    s.settle();
    assert_eq!(s.app.doc().selected_text(), "Chapter");
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.search.mode, SearchMode::Hidden);
    s.app.tab_mut().read_only = true;
    s.text("wrong");
    assert_eq!(s.app.doc().text(), SOURCE.repeat(12));
}
#[test]
fn plugin_commands_undo_and_macro_replay() {
    let mut s = Desktop::new(980., 540.);
    s.text("hello");
    s.shortcut("mod-a");
    let id = s
        .app
        .plugins
        .commands()
        .find(|p| p.id.contains("upper"))
        .unwrap()
        .id
        .to_string();
    s.app.plugin_command(&id);
    assert_eq!(s.app.doc().text(), "HELLO");
    s.shortcut("mod-z");
    assert_eq!(s.app.doc().text(), "hello");
    s.app
        .run_macro(vec![Edit::GoEndDoc, Edit::Insert("!".into())], 3);
    assert_eq!(s.app.doc().text(), "hello!!!");
}
#[test]
fn backup_restores_detached_without_altering_file() {
    let mut s = Desktop::new(860., 530.);
    s.app.no_session = false;
    s.open("keep.txt", "old");
    // Do not depend on whether a slow runner gets past the preferences debounce.
    // A recently saved file session legitimately reopens the old disk contents.
    assert!(s.app.save_settings());
    s.shortcut("mod-a");
    s.text("new");
    s.app.backup_dirty();
    let path = s.app.doc().path().unwrap().to_owned();
    let dir = s.app.dir.clone();
    let snapshot = s.app.tab().snapshot.as_ref().expect("draft backup created");
    assert!(snapshot.is_file());
    assert!(s.app.tab().lease.is_some());
    assert!(crate::persistence::recovered(&dir, true).is_empty());
    let other = Editor::open(dir.clone(), false, vec![]);
    assert_eq!(other.tabs.len(), 1);
    assert_eq!(other.doc().path(), Some(path.as_path()));
    assert_eq!(other.doc().text(), "old");
    assert!(!other.doc().is_dirty());
    assert!(other.doc().recovery_source().is_none());
    assert_eq!(fs::read_to_string(&path).unwrap(), "old");
    drop(s.app);
    let restored = Editor::open(dir, false, vec![]);
    assert_eq!(restored.doc().text(), "new");
    assert!(restored.doc().is_dirty());
    assert_eq!(restored.doc().path(), None);
    assert_eq!(fs::read_to_string(path).unwrap(), "old");
}
#[test]
fn native_open_failure_falls_back_to_manual_path() {
    let mut s = Desktop::new(850., 500.);
    s.app.pick(Picker::Open);
    let (id, _) = s.frame().file_dialog.unwrap();
    s.ctx.input.file_dialog_unavailable = Some(id);
    s.settle();
    assert_eq!(s.app.modal, Modal::Path);
    s.key(Key::Escape);
    s.settle();
    assert!(s.app.picker.is_none());
    assert_eq!(s.app.modal, Modal::None);
}

#[test]
fn desktop_open_requests_open_unicode_files_and_defer_while_a_picker_is_active() {
    let mut s = Desktop::new(850., 500.);
    let txt = s.root.path().join("示例 Cafe\u{0301} 📝.txt");
    let md = s.root.path().join("文档 草稿.md");
    fs::write(&txt, "首个文件").unwrap();
    fs::write(&md, "# Markdown").unwrap();

    // AppKit queued a cold-launch multi-file request before the first frame.
    s.app.open_files(vec![txt.clone(), md.clone()]);
    assert!(s.app.doc().path().is_none());
    s.frame();
    assert_eq!(s.app.tabs.len(), 2);
    let expected_md = md.canonicalize().unwrap();
    assert_eq!(s.app.doc().path(), Some(expected_md.as_path()));
    assert_eq!(s.app.doc().text(), "# Markdown");

    // While the picker is live, a desktop request cannot switch its active document.
    s.app.pick(Picker::SaveAs);
    let (id, _) = s.frame().file_dialog.unwrap();
    s.app.open_files(vec![txt.clone(), txt.clone()]);
    s.frame();
    assert_eq!(s.app.doc().path(), Some(expected_md.as_path()));
    s.ctx.input.file_dialog = Some((id, vec![]));
    s.settle();
    assert_eq!(s.app.tabs.len(), 2);
    let expected_txt = txt.canonicalize().unwrap();
    assert_eq!(s.app.doc().path(), Some(expected_txt.as_path()));
    assert_eq!(s.app.doc().text(), "首个文件");
}

#[test]
fn restore_closed_files_lifo_not_last_save() {
    for mru in [true, false] {
        let mut s = Desktop::new(860., 530.);
        s.app.prefs.document_switcher_mru = mru;
        s.open("first.txt", "one");
        s.open("second.txt", "two");
        s.open("third.txt", "three");
        for name in ["first.txt", "second.txt"] {
            let index = s.app.tabs.iter().position(|tab| tab.name == name).unwrap();
            s.app.activate(index);
            s.shortcut("mod-w");
            assert!(!s.app.tabs.iter().any(|t| t.name == name));
        }
        assert_eq!(s.app.doc().text(), "three");
        s.shortcut("mod-shift-t");
        assert_eq!(s.app.doc().text(), "two");
        s.shortcut("mod-shift-t");
        assert_eq!(s.app.doc().text(), "one");
    }
}

#[test]
fn offline_completion_respects_undo_language_and_navigation() {
    let mut s = Desktop::new(930., 520.);
    s.open(
        "chapter.rs",
        "pub struct Chapter { pub title: String }\nstruct Chart;\n",
    );
    s.app.apply_edit(Edit::GoEndDoc);
    s.text("Ch");
    s.shortcut("mod-space");
    s.settle();
    assert_eq!(
        s.app.completion.as_ref().unwrap().words,
        ["Chapter", "Chart"]
    );
    s.key(Key::Down);
    s.snapshot("completion");
    s.key(Key::Tab);
    assert!(s.app.doc().text().ends_with("Chart"));
    s.shortcut("mod-z");
    assert!(
        s.app.doc().text().ends_with("Ch"),
        "{} / focused {} / rev {}",
        s.app.doc().text(),
        s.app.tab().view.focused,
        s.app.doc().revision()
    );
    s.shortcut("mod-a");
    s.text("str");
    s.text("u");
    s.settle();
    assert_eq!(s.app.completion.as_ref().unwrap().words, ["struct"]);
    s.key(Key::Enter);
    assert_eq!(s.app.doc().text(), "struct");
    s.shortcut("mod-z");
    s.shortcut("mod-space");
    s.key(Key::Escape);
    assert!(s.app.completion.is_none());
    assert_eq!(s.app.doc().text(), "stru");
    s.app.tab_mut().read_only = true;
    s.shortcut("mod-space");
    assert!(s.app.completion.is_none());
}

#[test]
fn tab_indents_without_losing_keyboard_focus() {
    let mut s = Desktop::new(840., 520.);
    s.key(Key::Tab);
    s.text("hello");
    assert_eq!(s.app.doc().text(), "\thello");
    s.shortcut("shift-tab");
    s.text("!");
    assert_eq!(s.app.doc().text(), "hello!");
    let first = s.app.tab().id;

    s.shortcut("mod-n");
    s.settle();
    s.text("world");
    let second = s.app.tab().id;
    assert_ne!(first, second);

    // The switcher owns physical Control on every platform, not the
    // platform's generic Mod (Command on macOS and Control elsewhere).
    assert_eq!(Cmd::Next.binding(), Shortcut::parse("ctrl-tab"));
    assert_eq!(Cmd::Previous.binding(), Shortcut::parse("ctrl-shift-tab"));
    s.ctx
        .input
        .push_shortcut(Shortcut::parse("cmd-tab").unwrap());
    s.settle();
    assert_eq!(s.app.tab().id, second);
    assert_eq!(s.app.document_switcher.preview_id(), None);
    assert_eq!(
        s.app.doc().text(),
        "world",
        "a modified system Tab is not text"
    );

    ctrl_tab(&mut s, false, true);
    assert_eq!(s.app.document_switcher.preview_id(), Some(first));
    assert_eq!(s.app.tab().id, second);
    assert_eq!(s.app.doc().text(), "world", "named Tab is not inserted");
    s.ctx.input.command = false;
    s.settle();
    assert_eq!(s.app.document_switcher.preview_id(), None);
    assert_eq!(s.app.tab().id, first);
    s.text("?");
    assert_eq!(s.app.doc().text(), "hello!?");

    ctrl_tab(&mut s, true, true);
    assert_eq!(s.app.document_switcher.preview_id(), Some(second));
    assert_eq!(s.app.tab().id, first);
    s.ctx.input.command = false;
    s.settle();
    assert_eq!(s.app.tab().id, second);
    assert_eq!(s.app.doc().text(), "world");
}

#[test]
fn column_modal_and_repeatable_edit_use_the_same_range() {
    let mut s = Desktop::new(700., 430.);
    s.open("columns.txt", "alpha\nbeta\ngamma\n");
    let binding = Cmd::Column.binding().unwrap();
    #[cfg(target_os = "macos")]
    {
        assert_eq!(binding, Shortcut::parse("ctrl-alt-c").unwrap());
        s.shortcut("alt-c");
        s.text("ç");
        assert_eq!(s.app.modal, Modal::None);
        assert!(s.app.doc().text().starts_with("çalpha"));
        s.shortcut("mod-z");
    }
    assert!(binding.mods.alt);
    s.shortcut(&binding.to_text().unwrap());
    s.settle();
    assert_eq!(s.app.modal, Modal::Column);
    s.app.column.number = true;
    s.snapshot("column-editor");
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.doc().text(), "alpha\nbeta\ngamma\n");
    s.app.apply_edit(Edit::Column(s.app.column.clone()));
    assert_eq!(s.app.doc().text(), "1alpha\n2beta\n3gamma\n");
    s.shortcut("mod-z");
    assert_eq!(s.app.doc().text(), "alpha\nbeta\ngamma\n");
}

#[test]
fn rectangular_selection_renders_copies_and_undoes_as_a_unit() {
    let mut s = Desktop::new(940., 500.);
    s.open("sample.txt", "aaa\nbbb\nccc");
    s.shortcut("alt-shift-down");
    s.shortcut("alt-shift-down");
    s.shortcut("alt-shift-right");
    s.shortcut("alt-shift-right");
    s.settle();
    assert_eq!(s.app.tab().multi.spans.len(), 3);
    s.snapshot("rectangle");
    let copied = s.shortcut("mod-c");
    assert_eq!(copied.clipboard.as_deref(), Some("aa\nbb\ncc"));
    s.text("文");
    s.text("!");
    assert_eq!(s.app.doc().text(), "文!a\n文!b\n文!c");
    s.shortcut("mod-z");
    s.shortcut("mod-z");
    assert_eq!(s.app.doc().text(), "aaa\nbbb\nccc");
    s.shortcut("alt-shift-down");
    s.key(Key::Escape);
    s.text("!");
    assert_eq!(s.app.doc().text().matches('!').count(), 1);
}

#[test]
fn control_click_adds_carets() {
    let mut s = Desktop::new(850., 500.);
    s.open("sample.txt", "one\ntwo\nthree");
    let r = s.app.tab().view.rect;
    s.ctx.input.command = true;
    s.click(r.x + 68., r.y + 29.);
    s.click(r.x + 68., r.y + 52.);
    s.ctx.input.command = false;
    s.text("→");
    assert_eq!(s.app.doc().text(), "→one\n→two\n→three");
}

#[test]
fn custom_bindings_drive_the_real_editor_and_default_is_released() {
    let mut s = Desktop::new(880., 580.);
    s.app
        .prefs
        .shortcuts
        .insert(Cmd::New.key().into(), "mod-shift-k".into());
    s.shortcut("mod-n");
    s.settle();
    assert_eq!(s.app.tabs.len(), 1);
    s.shortcut("mod-shift-k");
    s.settle();
    assert_eq!(s.app.tabs.len(), 2);
    s.app.prompt(Modal::Shortcuts);
    s.snapshot("keymap");
}

#[test]
fn file_session_picker_requires_confirmation_and_cancel_preserves_buffers() {
    let mut s = Desktop::new(640., 390.);
    s.open("working.rs", "const A: i32 = 22;");
    s.text("unsaved");
    let path = s.root.path().join("named.session.json");
    s.app.pick(Picker::SaveSession);
    let (id, picker) = s.frame().file_dialog.unwrap();
    assert_eq!(picker.kind, FileDialogKind::SaveFile);
    s.ctx.input.file_dialog = Some((id, vec![path.clone()]));
    s.settle();
    assert_eq!(s.app.modal, Modal::SessionPlan);
    s.snapshot("session-save");
    assert!(!path.exists());
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.modal, Modal::None);
    assert!(s.app.pending_session.is_none());
    assert!(!path.exists());
    let saved = crate::session::Session::capture(&s.app);
    saved.save(&path).unwrap();
    let mut other = Desktop::new(860., 500.);
    other.text("keep");
    other.app.pick(Picker::LoadSession);
    let (id, picker) = other.frame().file_dialog.unwrap();
    assert_eq!(picker.kind, FileDialogKind::OpenFile);
    other.ctx.input.file_dialog = Some((id, vec![path]));
    other.settle();
    assert_eq!(other.app.modal, Modal::SessionPlan);
    assert_eq!(other.app.tabs.len(), 1);
    other.key(Key::Escape);
    other.settle();
    assert!(other.app.pending_session.is_none());
    assert_eq!(other.app.doc().text(), "keep");
    assert!(other.app.doc().is_dirty());
}

#[test]
fn a_single_blank_tab_is_not_closable_or_renumbered() {
    let mut s = Desktop::new(925., 580.);
    let original = s.app.tab().id;
    let label = s.app.tab().name.clone();
    let number = s.app.untitled;
    assert!(!s.app.enabled(Cmd::Close));
    assert!(!s.app.enabled(Cmd::CloseAll));
    assert!(!s.app.enabled(Cmd::CloseOthers));
    let hit = s.app.tab_strip.hits[0];
    for _ in 0..4 {
        s.click(hit.x + hit.width - 14., 70.);
        s.shortcut("mod-w");
        s.shortcut("mod-shift-w");
        s.shortcut("mod-f4");
        assert_eq!(s.app.tab().id, original);
        assert_eq!(s.app.tab().name, label);
        assert_eq!(s.app.untitled, number);
        assert_eq!(s.app.tabs.len(), 1);
    }
    s.shortcut("mod-n");
    assert!(s.app.enabled(Cmd::CloseOthers));
    s.shortcut("mod-w");
    assert_eq!(s.app.tab().id, original);
    assert_eq!(s.app.untitled, number + 1);
    s.text("This tab should still ask before closing.");
    assert!(s.app.enabled(Cmd::Close));
    s.shortcut("mod-w");
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.tab().id, original);
    assert!(s.app.doc().text().starts_with("This tab"));
    assert!(!s.app.close_requested(Window::MAIN));
    s.settle();
    assert_eq!(s.app.modal, Modal::ConfirmClose);
}

#[test]
fn preferences_sections_render_at_small_size_and_tab_position_is_live() {
    let mut s = Desktop::new(640., 390.);
    s.app.prompt(Modal::Settings);
    s.settle();
    for page in 0..16 {
        s.app.preference_page = page;
        s.settle();
        assert_eq!(s.app.modal, Modal::Settings);
    }
    s.app.preference_page = 6;
    s.snapshot("preferences-new-document");
    s.key(Key::Escape);
    s.settle();
    s.app.prefs.show_tabs = false;
    s.settle();
    let hidden_y = s.app.tab().view.rect.y;
    s.app.prefs.show_tabs = true;
    s.settle();
    let top_y = s.app.tab().view.rect.y;
    assert!(hidden_y < top_y);
    s.app.prefs.tabs_bottom = true;
    s.settle();
    assert_eq!(s.app.tab().view.rect.y, hidden_y);
}

#[test]
fn native_appearance_switches_between_all_four_palettes_and_stays_persisted() {
    use crate::theme::Mode;
    let mut s = Desktop::new(1050., 700.);
    assert_eq!(s.app.theme_choices().mode, Mode::System);
    s.samples();
    s.ctx.set_system_dark(false);
    s.settle();
    assert_eq!(s.app.current_family(false).id, "classic");
    assert_eq!(s.app.skin().set, 0);
    assert!(!s.app.dark_now);
    s.snapshot("appearance-classic-light");
    s.ctx.set_system_dark(true);
    s.snapshot("appearance-modern-dark");
    assert!(s.app.dark_now);
    assert_eq!(s.app.skin().set, 1);
    assert!(s.ctx.theme().is_dark());

    s.app.select_family("classic", true);
    s.snapshot("appearance-classic-dark");
    assert_eq!(s.ctx.appearance(), cpui::Appearance::Dark);
    assert!(s.app.dark_now);
    assert_eq!(s.app.skin().set, 3);
    s.ctx.set_system_dark(false);
    s.settle();
    assert!(s.app.dark_now);

    s.app.select_family("modern", false);
    s.snapshot("appearance-modern-light");
    assert_eq!(s.ctx.appearance(), cpui::Appearance::Light);
    assert!(!s.app.dark_now);
    assert_eq!(s.app.skin().set, 2);
    s.ctx.set_system_dark(true);
    s.settle();
    assert!(!s.app.dark_now);
    assert!(!s.ctx.theme().is_dark());

    // Each half remembers the explicitly chosen family in System mode.
    s.app.select_mode(Mode::System);
    s.snapshot("appearance-system-opposite-pair");
    assert!(s.app.dark_now);
    assert_eq!(s.app.skin().set, 3);
    assert_eq!(s.app.theme_choices().light, "modern");
    assert_eq!(s.app.theme_choices().dark, "classic");
    s.app.save_settings();
    let next = Editor::open(s.app.dir.clone(), true, vec![]);
    assert_eq!(next.theme_choices(), s.app.theme_choices());
    assert!(next.skin_for(true).dark);
    assert_ne!(next.skin_for(false).paper, next.skin_for(true).paper);
}

#[test]
fn readme_bilingual_screenshots_render_both_locales_and_themes() {
    let mut shots = std::collections::BTreeMap::new();
    for (english, suffix, menu_label) in [(true, "en", "File"), (false, "zh-cn", "文件")] {
        let mut s = Desktop::new(1050., 700.);
        s.app.prefs.english = english;
        s.samples();
        s.ctx.set_system_dark(false);
        s.settle();
        assert!(!s.app.dark_now);
        assert_eq!(s.app.current_family(false).id, "classic");
        let a11y = s.ctx.accessibility();
        assert!(
            a11y.nodes
                .iter()
                .any(|(_, n)| n.label() == Some(menu_label))
        );
        s.snapshot(&format!("editor-classic-light-{suffix}"));
        let light_pixels = s.surface.snapshot().pixels.to_vec();

        s.ctx.set_system_dark(true);
        s.settle();
        assert!(s.app.dark_now);
        assert_eq!(s.app.current_family(true).id, "modern");
        s.snapshot(&format!("editor-modern-dark-{suffix}"));
        let dark_pixels = s.surface.snapshot().pixels.to_vec();

        assert_ne!(light_pixels, dark_pixels);
        shots.insert(suffix, (light_pixels, dark_pixels));
    }
    assert_ne!(shots["en"].0, shots["zh-cn"].0);
    assert_ne!(shots["en"].1, shots["zh-cn"].1);
}

#[test]
fn only_current_theme_preferences_and_paired_palettes_are_used() {
    use crate::theme::Mode;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("preferences.json");
    fs::write(
        &file,
        r#"{"theme":"modern","mark_current":false,"new_crlf":true,"font_size_custom":false,"font_size":15,"line_gap":7}"#,
    )
    .unwrap();
    let mut app = Editor::open(dir.path().into(), true, vec![]);
    assert_eq!(app.theme_choices().mode, Mode::System);
    assert_eq!(app.prefs.font_size, 15.);
    assert_eq!(app.prefs.line_gap, 7);
    assert_eq!(
        app.prefs.current_line_indicator(),
        crate::preferences::CurrentLine::Background
    );
    assert_eq!(app.prefs.new_line_ending_index(), u8::from(cfg!(windows)));
    assert!(app.save_settings());
    let prefs: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    for old in ["theme", "mark_current", "new_crlf", "font_size_custom"] {
        assert!(
            prefs.get(old).is_none(),
            "{old} is no longer a serialized preference"
        );
    }
    assert_eq!(prefs["theme_choices"]["mode"], "system");
    let solarized = app.plugins.theme("solarized-dusk").unwrap();
    assert!(solarized.palette(true).is_dark());
    assert!(!solarized.palette(false).is_dark());
    let builtin: serde_json::Value =
        serde_json::from_str(include_str!("../plugins/notepadcp-themes.json")).unwrap();
    let mut old = builtin["themes"][0]["dark"].clone();
    old["id"] = "classic-import".into();
    old["name"] = "Flat palette".into();
    let fixture = serde_json::json!({"format":"notepadcp-plugin","id":"legacy-colors","name":"Legacy Colors","version":"1","permissions":["themes"],"themes":[old]});
    let p = dir.path().join("flat.json");
    fs::write(&p, serde_json::to_vec(&fixture).unwrap()).unwrap();
    let mut manager = notepadcp_plugins::PluginManager::new();
    let installed = dir.path().join("flat-plugins");
    assert!(manager.install(&p, &installed).is_err());
    assert!(!installed.exists());
    assert!(manager.theme("classic-import").is_none());
    assert_eq!(fs::read(&p).unwrap(), serde_json::to_vec(&fixture).unwrap());
}

#[test]
fn toolbar_scale_and_hidden_tab_controls_apply_to_real_surface() {
    let mut s = Desktop::new(1024., 640.);
    let compact = s.app.tab().view.rect.y;
    s.app.prefs.chrome.light.toolbar_size = crate::chrome_preferences::ToolbarSize::Large;
    s.settle();
    assert!(s.app.tab().view.rect.y > compact);
    s.open("a.txt", "alpha");
    s.open("b.txt", "beta");
    s.settle();
    let count = s.app.tabs.len();
    let hit = s
        .app
        .tab_strip
        .hits
        .iter()
        .find(|e| e.index == s.app.current)
        .copied()
        .unwrap();
    let top = s.app.tab().view.rect.y - 15.;
    s.app.prefs.tab_close_button = false;
    s.click(hit.x + hit.width - 11., top);
    assert_eq!(s.app.tabs.len(), count);
    s.app.prefs.tab_close_button = true;
    s.click(hit.x + hit.width - 11., top);
    assert_eq!(s.app.tabs.len(), count - 1);
    s.app.prefs.edge_column = 60;
    s.app.prefs.bookmark_margin = false;
    s.app.prefs.fold_margin = false;
    s.snapshot("preference-ruler");
}

#[test]
fn opening_first_file_replaces_only_the_pristine_placeholder_and_sets_friendly_title() {
    let mut s = Desktop::new(1000., 620.);
    let placeholder = s.app.tab().id;
    assert!(!s.app.open_path(&s.root.path().join("not-present.txt")));
    assert_eq!(s.app.tab().id, placeholder);
    assert_eq!(s.app.tabs.len(), 1);

    s.app.pick(Picker::Open);
    let (id, _) = s.frame().file_dialog.unwrap();
    s.ctx.input.file_dialog = Some((id, vec![]));
    s.settle();
    assert_eq!(s.app.tab().id, placeholder);
    s.open("first file.rs", "let first = true;");
    assert_eq!(s.app.tabs.len(), 1);
    assert_ne!(s.app.tab().id, placeholder);
    let active = s.app.doc().path().unwrap();
    let path = crate::appearance_io::display_path(active);
    assert_eq!(s.app.title, format!("{path} - NotepadCP"));
    assert!(!s.app.title.starts_with(r"\?"));
    s.app.prefs.show_full_title = false;
    s.settle();
    assert_eq!(s.app.title, "first file.rs - NotepadCP");

    let mut dirty = Desktop::new(950., 598.);
    dirty.text("keep this");
    let id = dirty.app.tab().id;
    dirty.open("second.txt", "opened");
    assert!(
        dirty
            .app
            .tabs
            .iter()
            .any(|tab| tab.id == id && tab.doc.text() == "keep this")
    );
    let mut extra = Desktop::new(950., 598.);
    extra.shortcut("mod-n");
    extra.open("first.txt", "open");
    assert_eq!(extra.app.tabs.len(), 3);
    let mut pinned = Desktop::new(950., 598.);
    pinned.app.tab_mut().pinned = true;
    pinned.open("first.txt", "open");
    assert_eq!(pinned.app.tabs.len(), 2);
    assert!(pinned.app.tabs[0].pinned);
}

#[test]
fn classic_default_editor_type_is_compact_and_explicit_font_and_line_gap_persist() {
    let mut s = Desktop::new(1200., 740.);
    s.samples();
    assert_eq!(s.app.prefs.font_size, 13.);
    let compact = s.app.tab().view.line_height();
    s.snapshot("classic-13px");
    s.app.prefs.font_size = 15.;
    s.app.apply_settings();
    s.settle();
    assert!(s.app.tab().view.line_height() > compact);
    s.snapshot("classic-15px-comparison");
    s.app.prefs.line_gap = 7;
    s.app.prefs.editor_family = "Consolas".into();
    s.app.apply_settings();
    s.settle();
    assert!(s.app.tab().view.line_height() >= 22.);
    s.app.save_settings();
    let next = Editor::open(s.app.dir.clone(), true, vec![]);
    assert_eq!(next.prefs.font_size, 15.);
    assert_eq!(next.prefs.line_gap, 7);
    assert_eq!(next.prefs.editor_family, "Consolas");
    s.shortcut("mod-0");
    assert_eq!(s.app.prefs.font_size, 13.);
}

#[test]
fn actual_wasm_command_requires_review_then_respects_selection_undo_and_revocation() {
    let mut s = Desktop::new(920., 600.);
    let path = s.root.path().join("example-portable.json");
    let body = include_str!("../crates/plugin-sdk/examples/sample-wasm.json");
    fs::write(&path, body).unwrap();
    let command = "sample-wasm.upper-ascii";
    s.app.pick(Picker::Plugin);
    let (id, picker) = s.frame().file_dialog.unwrap();
    assert_eq!(picker.kind, FileDialogKind::OpenFile);
    s.ctx.input.file_dialog = Some((id, vec![path.clone()]));
    s.settle();
    assert_eq!(s.app.modal, Modal::ReviewPlugin);
    assert!(s.app.plugin_review.as_ref().unwrap().info().needs_approval);
    assert!(!s.app.plugins.commands().any(|p| p.id == command));
    assert!(!s.app.dir.join("plugins").exists());
    s.snapshot("plugin-permission-review");
    s.key(Key::Escape);
    s.settle();
    assert!(s.app.plugin_review.is_none());
    assert!(!s.app.dir.join("plugins").exists());
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.modal, Modal::None);
    s.app.inspect_plugin(&path).unwrap();
    s.settle();
    let (button, _) = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, item)| item.label() == Some("允许并安装"))
        .expect("visible approval control");
    assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
        action: cpui::accesskit::Action::Click,
        target_tree: cpui::accesskit::TreeId::ROOT,
        target_node: button,
        data: None,
    }));
    s.settle();
    assert_eq!(s.app.modal, Modal::Plugins);
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.modal, Modal::None);
    assert!(
        s.app
            .plugins
            .commands()
            .any(|p| p.id == command && p.plugin_name == "Sample WebAssembly Tools")
    );
    assert!(s.app.set_plugin_binding(command, "Ctrl+S").is_err());
    s.app.set_plugin_binding(command, "F9").unwrap();
    s.open("selection.txt", "before abc中文 after");
    let start = "before ".len();
    let end = start + "abc中文".len();
    s.app.doc_mut().set_selection(start, end).unwrap();
    s.shortcut("f9");
    assert_eq!(s.app.doc().text(), "before ABC中文 after");
    s.shortcut("mod-z");
    assert_eq!(s.app.doc().text(), "before abc中文 after");
    s.app.save_settings();
    let dir = s.app.dir.clone();
    let next = Editor::open(dir.clone(), true, vec![]);
    assert!(next.plugins.commands().any(|p| p.id == command));
    assert_eq!(next.plugin_binding(command), Shortcut::parse("f9"));
    let installed = dir.join("plugins/plugin-sample-wasm.json");
    fs::write(installed, format!("{body}\n")).unwrap();
    let mut changed = Editor::open(dir, true, vec![]);
    assert!(!changed.plugins.commands().any(|p| p.id == command));
    let info = changed
        .plugins
        .plugins()
        .find(|p| p.id == "sample-wasm")
        .unwrap();
    assert!(info.needs_approval);
    changed.request_plugin_enable(info);
    changed.finish_plugin_review().unwrap();
    assert!(changed.plugins.commands().any(|p| p.id == command));
    changed.remove_plugin("sample-wasm").unwrap();
    assert!(!changed.prefs.plugin_approvals.contains_key("sample-wasm"));
    assert!(!changed.prefs.plugin_shortcuts.contains_key(command));
}

#[test]
fn tab_pin_clicks_close_scopes_and_window_top_are_distinct() {
    use crate::files::Flow;
    let mut s = Desktop::new(1024., 600.);
    let pristine = s.app.tab().id;
    s.shortcut("mod-w");
    assert_eq!(s.app.tab().id, pristine);
    for flow in [
        Flow::Close,
        Flow::CloseAll,
        Flow::CloseOthers,
        Flow::CloseButPinned,
        Flow::CloseLeft,
        Flow::CloseRight,
        Flow::CloseUnchanged,
    ] {
        assert!(s.app.flow_ids(flow).is_empty());
    }
    assert_eq!(s.app.flow_ids(Flow::Exit).len(), 1);
    s.open("one.txt", "one");
    let one = s.app.tab().id;
    s.open("two.txt", "two");
    let two = s.app.tab().id;
    s.settle();
    let hit = s
        .app
        .tab_strip
        .hits
        .iter()
        .find(|h| h.index == s.app.current)
        .copied()
        .unwrap();
    let y = s.app.tab().view.rect.y - 15.;
    s.click(hit.x + 12., y);
    assert_eq!(s.app.tabs[0].id, two);
    assert!(s.app.tabs[0].pinned);
    assert_eq!(s.app.tab().id, two);
    let p = s
        .app
        .tab_strip
        .hits
        .iter()
        .find(|t| t.index == 0)
        .copied()
        .unwrap();
    s.click(p.x + 12., y);
    assert!(s.app.tabs.iter().all(|t| !t.pinned));
    s.app.toggle_tab_pin(s.app.current);
    let i = s.app.tabs.iter().position(|t| t.id == one).unwrap();
    s.app.activate(i);
    assert!(s.app.flow_ids(Flow::CloseLeft).contains(&two));
    assert!(!s.app.flow_ids(Flow::CloseRight).contains(&two));
    assert!(!s.app.flow_ids(Flow::CloseButPinned).contains(&two));
    assert!(s.app.flow_ids(Flow::CloseOthers).contains(&two));
    assert!(s.app.flow_ids(Flow::CloseAll).contains(&two));
    let before = s.app.tabs.iter().map(|t| t.id).collect::<Vec<_>>();
    s.app.move_tab(0, i);
    assert_eq!(before, s.app.tabs.iter().map(|t| t.id).collect::<Vec<_>>());
    s.app.doc_mut().insert("dirty");
    assert!(!s.app.flow_ids(Flow::CloseUnchanged).contains(&one));
    s.app
        .prefs
        .shortcuts
        .insert("CloseButPinned".into(), "mod-alt-y".into());
    s.shortcut("mod-alt-y");
    s.settle();
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    assert_eq!(s.app.tab().id, one);
    s.key(Key::Escape);
    s.settle();
    assert_eq!(before, s.app.tabs.iter().map(|t| t.id).collect::<Vec<_>>());
    s.app
        .prefs
        .shortcuts
        .insert("AlwaysTop".into(), "mod-alt-p".into());
    assert_eq!(s.shortcut("mod-alt-p").always_on_top, Some(true));
    assert!(s.app.prefs.window_pinned);
    s.app.save_settings();
    assert!(Editor::open(s.app.dir.clone(), true, vec![]).always_top);
    assert_eq!(s.shortcut("mod-alt-p").always_on_top, Some(false));
}

#[test]
fn mixed_session_pins_stably_restore_active_and_secondary() {
    use crate::persistence::OpenFile;
    let mut s = Desktop::new(960., 600.);
    s.open("resident.txt", "resident");
    let resident = s.app.tab().id;
    s.app.secondary = Some(s.app.current);
    s.app.new_tab();
    let mut opens = vec![];
    for (name, pinned) in [("a", false), ("b", true), ("c", true), ("d", false)] {
        let p = s.root.path().join(format!("{name}.txt"));
        fs::write(&p, name).unwrap();
        opens.push(OpenFile {
            path: fs::canonicalize(p).unwrap(),
            pinned,
            ..Default::default()
        });
    }
    let active = Some(opens[0].path.clone());
    assert_eq!(s.app.import_tabs(opens, active), 0);
    assert_eq!(s.app.tabs[0].name, "b.txt");
    assert_eq!(s.app.tabs[1].name, "c.txt");
    assert_eq!(s.app.tab().name, "a.txt");
    assert_eq!(s.app.tabs[s.app.secondary.unwrap()].id, resident);
}

#[test]
fn large_document_editor_and_checkpoint_keep_contents_and_navigation() {
    let mut desk = Desktop::new(1140., 760.);
    let line = "log record: 中文 / 123 / ordinary text without wrapping\r\n";
    let source = line.repeat(24 * 1024 * 1024 / line.len());
    desk.app.prefs.wrap = false;
    let path = desk.root.path().join("large-log.txt");
    fs::write(&path, &source).unwrap();
    assert!(desk.app.open_path(&path));
    let now = std::time::Instant::now();
    desk.settle();
    let first = now.elapsed();
    let start = desk.app.doc().text().len() - 16;
    desk.app.doc_mut().set_selection(start, start).unwrap();
    desk.app.tab_mut().reveal();
    desk.settle();
    let now = std::time::Instant::now();
    desk.app
        .doc_mut()
        .move_cursor(notepadcp_core::Movement::WordLeft, false);
    let motion = now.elapsed();
    desk.app.doc_mut().set_selection(0, 0).unwrap();
    desk.app.tab_mut().reveal();
    desk.settle();
    let now = std::time::Instant::now();
    desk.text("新");
    let input = now.elapsed();
    assert!(desk.app.doc().text().starts_with("新log"));
    desk.app.no_session = false;
    desk.app.backup_dirty();
    let snapshot = desk.app.tab().snapshot.as_ref().expect("large draft saved");
    let payload = fs::read(snapshot).unwrap();
    let draft: crate::persistence::Backup = serde_json::from_slice(&payload).unwrap();
    assert_eq!(draft.text, desk.app.doc().text());
    assert!(desk.app.doc_mut().undo());
    assert_eq!(desk.app.doc().text(), source);
    println!(
        "Large doc: first 3 frames {first:?}; ctrl-left {motion:?}; insert with frame {input:?}"
    );
}

#[test]
fn large_document_search_no_byte_ceiling() {
    let mut s = Desktop::new(840., 520.);
    let text = format!("first你{}\r\n末尾😀\nneedle", "x".repeat(9 * 1024 * 1024));
    s.app.tabs[0].doc = notepadcp_core::Document::from_text(text);
    s.app.search.options.regex = true;
    s.app.search.value = "(?m)^末尾😀$".into();
    s.app.find_next(false);
    assert_eq!(s.app.doc().selected_text(), "末尾😀");
    s.app.find_next(true);
    assert_eq!(s.app.doc().selected_text(), "末尾😀");
    s.app.count_matches();
    assert!(s.app.message.starts_with('1'));
    s.app.open_results();
    assert_eq!(s.app.search.hits.len(), 1);
    assert!(s.app.open_search_hit(0));
}
#[test]
fn all_open_search_handles_unsaved_tabs_and_stale_matches_without_switching() {
    let mut s = Desktop::new(840., 520.);
    s.app.doc_mut().insert("青 needle");
    let first = s.app.tab().id;
    s.app.new_tab();
    let second = s.app.tab().id;
    s.app.doc_mut().insert("a needle needle");
    s.app.search.value = "needle".into();
    s.app.open_results();
    assert_eq!(s.app.search.hits.len(), 3);
    assert_eq!(s.app.search.hits[0].buffer.unwrap().0, first);
    assert!(s.app.open_search_hit(0));
    assert_eq!(s.app.doc().selected_text(), "needle");
    assert!(s.app.open_search_hit(1));
    assert_eq!(s.app.tab().id, second);
    s.app.doc_mut().insert("changed");
    s.app.activate(0);
    assert!(!s.app.open_search_hit(1));
    assert_eq!(s.app.tab().id, first);
    // Simulate Revert & Reopen with the same numeric revision and distinct text.
    s.app.tabs[1].doc = notepadcp_core::Document::from_text("a different file");
    s.app.search.hits[1].buffer.as_mut().unwrap().1 = 0;
    assert!(!s.app.open_search_hit(1));
    assert_eq!(s.app.tab().id, first);
    s.app.tabs.pop();
    assert!(!s.app.open_search_hit(2));
    assert_eq!(s.app.tab().id, first);
    s.snapshot("search-all-open-tabs");
}

#[test]
fn selection_scope_counts_and_replaces_captures_in_one_undo_and_fails_closed_if_stale() {
    let mut s = Desktop::new(720., 490.);
    let text = "xy1outside\n乙 x2 x9\nx3 outside";
    s.app.doc_mut().insert(text);
    let start = text.find("乙").unwrap();
    let end = text.find("\nx3").unwrap();
    s.app.doc_mut().set_selection(end, start).unwrap();
    s.app.start_search(SearchMode::Replace);
    s.app.set_selection_scope(true);
    s.app.search.value = r"x(\d)".into();
    s.app.search.options.regex = true;
    s.app.search.replacement = "风$1".into();
    s.app.count_matches();
    assert!(s.app.message.starts_with('2'));
    s.app.replace_query(true);
    assert_eq!(s.app.doc().text(), "xy1outside\n乙 风2 风9\nx3 outside");
    assert_eq!(s.app.doc().selected_text(), "乙 风2 风9");
    assert!(s.app.doc().anchor() > s.app.doc().cursor());
    assert!(s.app.doc_mut().undo());
    assert_eq!(s.app.doc().text(), text);
    // After another edit the armed scope must not silently become a whole-file replacement.
    s.app.doc_mut().set_selection(0, 0).unwrap();
    s.app.doc_mut().insert("!");
    s.app.replace_query(true);
    assert!(s.app.doc().text().ends_with("x3 outside"));
    assert!(!s.app.doc().text().contains("风3"));
    s.snapshot("search-selection");
}

#[test]
fn all_open_results_paginate_and_reveal_a_match_below_the_viewport() {
    let mut s = Desktop::new(850., 550.);
    let text = (0..135)
        .map(|i| format!("row {i} needle\n"))
        .collect::<String>();
    s.app.doc_mut().insert(&text);
    s.app.doc_mut().set_selection(0, 0).unwrap();
    s.app.search.value = "needle".into();
    s.app.open_results();
    s.app.search.result_page = 1;
    s.settle();
    assert_eq!(s.app.search.hits.len(), 135);
    assert_eq!(s.app.search.result_page, 1);
    assert!(s.app.open_search_hit(125));
    s.settle();
    assert_eq!(s.app.doc().line_index(s.app.doc().cursor()), 125);
    assert_eq!(s.app.doc().selected_text(), "needle");
    assert!(s.app.tab().view.y > 0.);
    s.snapshot("search-paginated");
}

#[test]
fn update_preferences_and_about_respect_an_offline_editor_session() {
    let mut s = Desktop::new(900., 630.);
    assert!(s.app.prefs.auto_updates);
    s.app.prefs.auto_updates = false;
    s.app.prefs.ignored_update = "多".repeat(100);
    assert!(s.app.save_settings());
    let reloaded = Editor::open(s.app.dir.clone(), true, vec![]);
    assert!(!reloaded.prefs.auto_updates);
    assert!(reloaded.prefs.ignored_update.is_empty());
    s.app.doc_mut().insert("retain the unsaved edit");
    let _ = s.shortcut("f1");
    s.settle();
    assert_eq!(s.app.modal, Modal::About);
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.modal, Modal::None);
    assert!(!s.app.dir.join("updates").exists());
    assert_eq!(s.app.doc().text(), "retain the unsaved edit");
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn update_about_real_progress_indeterminate_and_cancelled_result() {
    use cpui::accesskit::{Action, ActionRequest, Role, TreeId};
    use notepadcp_updater::StageProgress;
    let mut s = Desktop::new(1000., 750.);
    let finish = s.app.updates.transfer_fixture();
    s.shortcut("f1");
    s.settle();
    let progress = |s: &Desktop| {
        s.ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| n.role() == Role::ProgressIndicator)
            .unwrap()
            .1
            .numeric_value()
    };
    assert_eq!(progress(&s), None);
    s.app.updates.report_fixture(StageProgress::Receiving {
        downloaded: 1_048_576,
        total: Some(4_194_304),
    });
    s.settle();
    assert_eq!(progress(&s), Some(0.25));
    s.snapshot("update-download-progress");
    s.app.updates.report_fixture(StageProgress::Receiving {
        downloaded: 1_048_576,
        total: None,
    });
    s.settle();
    assert_eq!(progress(&s), None);
    s.app.updates.report_fixture(StageProgress::Verifying);
    s.settle();
    assert_eq!(progress(&s), None);
    let node = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, n)| n.role() == Role::Button && n.label() == Some("取消下载"))
        .expect("cancel visible in about")
        .0;
    assert!(s.ctx.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: node,
        data: None
    }));
    s.settle();
    // Cancellation raced a successful final result; it must never be offered.
    finish();
    s.settle();
    assert!(!s.app.update_install_confirmable());
    assert!(
        s.ctx
            .accessibility()
            .nodes
            .into_iter()
            .any(|(_, n)| n.label() == Some("下载更新"))
    );
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn install_confirmation_and_dirty_exit_cancellation_keep_draft_and_disarm_setup() {
    fn click(s: &mut Desktop, text: &str) {
        let (node, _) = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, item)| {
                item.label() == Some(text) && item.role() == cpui::accesskit::Role::Button
            })
            .unwrap_or_else(|| panic!("missing update button: {text}"));
        assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
            action: cpui::accesskit::Action::Click,
            target_tree: cpui::accesskit::TreeId::ROOT,
            target_node: node,
            data: None,
        }));
        s.settle();
    }

    let mut s = Desktop::new(1000., 680.);
    s.open("untouched.txt", "saved");
    s.app.doc_mut().insert("new text");
    let draft = s.app.doc().text().to_owned();
    s.app.updates.use_fixture();
    s.shortcut("f1");
    s.settle();
    assert_eq!(s.app.modal, Modal::About);
    click(&mut s, "安装并退出…");
    assert_eq!(s.app.modal, Modal::ConfirmUpdate);
    assert!(s.app.update_install_confirmable()); // No launch is armed just by opening the dialog.
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.modal, Modal::About);
    assert_eq!(s.app.doc().text(), draft);
    click(&mut s, "安装并退出…");
    click(&mut s, "安装并退出");
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    assert_eq!(s.app.flow, crate::files::Flow::Exit);
    assert!(!s.app.update_install_confirmable()); // Only explicit confirmation arms the install.
    assert!(!s.app.closing);
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.flow, crate::files::Flow::Idle);
    assert!(s.app.update_install_confirmable()); // Cancel leaves the download, not permission.
    assert!(!s.app.closing);
    assert_eq!(s.app.doc().text(), draft);
    assert_eq!(
        fs::read_to_string(s.root.path().join("untouched.txt")).unwrap(),
        "saved"
    );
    // Alt+F4 on Windows is handled by the OS as a close request. Offscreen
    // input does not send WM_CLOSE. Exercise the actual CPUI callback rather
    // than expecting an ordinary synthetic key to dispatch Exit.
    assert!(!s.app.close_requested(Window::MAIN));
    s.settle();
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    assert_eq!(s.app.flow, crate::files::Flow::Exit);
    assert!(s.app.update_install_confirmable()); // Ordinary quit cannot re-arm setup.
    assert!(!s.app.closing);
    click(&mut s, "不保存");
    assert!(s.app.closing);
    assert_eq!(
        fs::read_to_string(s.root.path().join("untouched.txt")).unwrap(),
        "saved"
    );
}

#[test]
fn clone_shares_dirty_buffer_and_undo_but_restores_view_selection() {
    let mut s = Desktop::new(1060., 660.);
    s.text(&"first\n第二行\n".repeat(95));
    let len = s.app.doc().text().len();
    s.app.doc_mut().set_selection(0, 5).unwrap();
    s.app.tab_mut().view.y = 20.;
    let id = s.app.tab().id;

    s.app.clone_to_other_view();
    s.settle();
    assert!(s.app.clone_visible());
    assert_eq!(s.app.tabs.len(), 1);
    assert_eq!(s.app.tab().id, id);
    s.app.doc_mut().set_selection(len, len).unwrap();
    s.app.tab_mut().view.y = 480.;

    s.shortcut("f8");
    assert_eq!(s.app.doc().selection(), 0..5);
    assert!(s.app.tab().view.y < 480.);
    s.shortcut("f8");
    assert_eq!(s.app.doc().cursor(), len);
    assert!(s.app.tab().view.y >= 480.);
    s.text("!");
    s.shortcut("f8");
    assert!(s.app.doc().text().ends_with('!'));
    s.shortcut("mod-z");
    assert_eq!(s.app.doc().text().len(), len);

    s.shortcut("mod-w");
    assert!(!s.app.clone_visible());
    assert_eq!(s.app.tab().id, id);
    assert!(s.app.doc().is_dirty());
    assert_eq!(s.app.modal, Modal::None);
    s.shortcut("mod-w");
    assert_eq!(s.app.modal, Modal::ConfirmClose);
}

#[test]
fn move_changes_view_without_copying_or_discarding_the_buffer() {
    let mut s = Desktop::new(1060., 660.);
    s.text("unsaved");
    let id = s.app.tab().id;
    s.app.move_to_other_view();
    s.settle();
    assert_eq!(s.app.tabs.len(), 2);
    assert_eq!(s.app.tab().id, id);
    assert_eq!(s.app.doc().text(), "unsaved");
    assert!(s.app.right);
    assert!(!s.app.clone_visible());
    s.app.move_to_other_view();
    assert!(!s.app.right);
    assert_eq!(s.app.tab().id, id);
    assert_eq!(s.app.doc().text(), "unsaved");
}

#[test]
fn cloned_file_save_updates_both_views_and_writes_only_one_file() {
    let mut s = Desktop::new(1060., 660.);
    let path = s.root.path().join("shared.txt");
    fs::write(&path, "start").unwrap();
    assert!(s.app.open_path(&path));
    s.app.clone_to_other_view();
    s.settle();
    s.app.doc_mut().set_selection(5, 5).unwrap();
    s.text("新");
    assert!(s.app.doc().is_dirty());
    s.shortcut("f8");
    assert!(s.app.doc().is_dirty());
    s.shortcut("mod-s");
    assert!(!s.app.doc().is_dirty());
    s.shortcut("f8");
    assert!(!s.app.doc().is_dirty());
    assert_eq!(fs::read_to_string(path).unwrap(), "start新");
    assert_eq!(s.app.tabs.len(), 1);
}

#[test]
fn modern_palettes_match_vscode_stable_defaults_and_follow_system() {
    use crate::theme::Mode;
    use cpui::Color;
    let mut s = Desktop::new(1200., 740.);
    s.samples();
    let saved_solarized = s
        .app
        .plugins
        .theme("solarized-dusk")
        .unwrap()
        .palette(true)
        .background;
    s.app.select_family("modern", false);
    s.app.select_family("modern", true);
    s.app.select_mode(Mode::System);
    for (
        dark,
        background,
        foreground,
        title,
        accent,
        sidebar,
        tab_border,
        keyword,
        string,
        number,
    ) in [
        (
            false, 0xffffff, 0x202020, 0xfafafd, 0x0069cc, 0xfafafd, 0x000000, 0xcf222e, 0x0a3069,
            0x098658,
        ),
        (
            true, 0x121314, 0xbbbebf, 0x191a1b, 0x297aa0, 0x191a1b, 0x3994bc, 0xff7b72, 0xa5d6ff,
            0xb5cea8,
        ),
    ] {
        s.ctx.set_system_dark(dark);
        s.settle();
        assert_eq!(s.app.theme_choices().mode, Mode::System);
        assert_eq!(s.app.dark_now, dark);
        let skin = s.app.skin();
        assert_eq!(skin.paper, Color::hex(background));
        assert_eq!(skin.ink, Color::hex(foreground));
        assert_eq!(skin.surface, Color::hex(title));
        assert_eq!(skin.ui.accent, Color::hex(accent));
        assert_eq!(skin.modern.unwrap().sidebar, Color::hex(sidebar));
        assert_eq!(skin.modern.unwrap().tab_break, Color::hex(tab_border));
        let p = s.app.current_family(dark).palette(dark);
        assert_eq!((p.keyword, p.string, p.number), (keyword, string, number));
        s.snapshot(if dark {
            "vscode-dark-2026"
        } else {
            "vscode-light-2026"
        });
    }
    let dark = s.app.plugins.theme("classic").unwrap().palette(true);
    assert_eq!(dark.background, 0x202123);
    assert_eq!(
        s.app
            .plugins
            .theme("solarized-dusk")
            .unwrap()
            .palette(true)
            .background,
        saved_solarized
    );
}

#[test]
fn synchronized_wheel_preserves_offsets_for_clone_and_distinct_buffers() {
    for cloned in [false, true] {
        let mut s = Desktop::new(1060., 660.);
        let input = format!("{}\n", "w".repeat(200)).repeat(100);
        s.app.doc_mut().insert(&input);
        s.app.doc_mut().set_selection(0, 0).unwrap();
        if cloned {
            s.app.clone_to_other_view();
        } else {
            s.app.new_tab();
            s.app.doc_mut().insert(&input);
            s.app.doc_mut().set_selection(0, 0).unwrap();
            s.app.move_to_other_view();
        }
        s.settle();
        let peer = s.app.secondary.unwrap();
        let peer_view = |app: &Editor| {
            let v = if cloned {
                &app.tab().clone_view.as_ref().unwrap().view
            } else {
                &app.tabs[peer].view
            };
            (v.x, v.y)
        };
        s.app.tab_mut().view.y = 100.;
        if cloned {
            s.app.tab_mut().clone_view.as_mut().unwrap().view.y = 150.;
        } else {
            s.app.tabs[peer].view.y = 150.;
        }
        let r = s.app.tab().view.rect;
        s.ctx.input.pointer = Some((r.x + 140., r.y + 70.));
        s.app.sync_vertical_scroll = true;
        s.ctx.input.scroll = 40.;
        s.ctx.input.scroll_x = 30.;
        s.frame();
        assert_eq!(peer_view(&s.app), (0., 190.));
        s.app.sync_vertical_scroll = false;
        s.app.sync_horizontal_scroll = true;
        s.ctx.input.scroll = 40.;
        s.ctx.input.scroll_x = 20.;
        s.frame();
        assert_eq!(peer_view(&s.app), (20., 190.));
        s.app.sync_vertical_scroll = true;
        let before = (s.app.tab().view.y, peer_view(&s.app).1);
        s.click(r.x + r.w - 3., r.y + r.h * 0.56);
        let after = (s.app.tab().view.y, peer_view(&s.app).1);
        assert!(after.0 > before.0);
        assert!(((after.0 - before.0) - (after.1 - before.1)).abs() < 0.1);
        s.ctx.input.pointer = Some((r.x + 140., r.y + 70.));
        s.ctx.input.scroll = -1_000_000.;
        s.frame();
        let expected = (after.1 - after.0).max(0.);
        assert_eq!(s.app.tab().view.y, 0.);
        assert!((peer_view(&s.app).1 - expected).abs() < 0.1);
        s.settle();
        assert!((peer_view(&s.app).1 - expected).abs() < 0.1);
        assert_eq!(s.app.doc().text(), input);
        if cloned {
            assert!(s.app.close_clone_view());
            assert!(!s.app.enabled(Cmd::SyncHorizontalScroll));
            s.app.clone_to_other_view();
            assert!(s.app.checked(Cmd::SyncHorizontalScroll));
        }
    }
}

#[test]
fn extended_search_and_replace_preserve_controls_unicode_and_literal_dollars() {
    use crate::search_dialect::Dialect;
    let mut s = Desktop::new(830., 610.);
    let source = "alpha\r\n中\tfirst\r\n中\tlast";
    s.app.doc_mut().insert(source);
    s.app.doc_mut().set_selection(0, 0).unwrap();
    s.app.start_search(SearchMode::Replace);
    s.app.set_search_dialect(Dialect::Extended);
    s.app.search.value = r"\r\n\u4e2d\t".into();
    s.app.count_matches();
    assert!(s.app.message.starts_with('2'));
    s.app.find_next(false);
    assert_eq!(s.app.doc().selected_text(), "\r\n中\t");
    s.app.search.replacement = r"\n\u4e01\\$1".into();
    s.app.replace_query(true);
    assert_eq!(s.app.doc().text(), "alpha\n丁\\$1first\n丁\\$1last");
    assert!(s.app.doc_mut().undo());
    assert_eq!(s.app.doc().text(), source);
    let revision = s.app.doc().revision();
    s.app.search.replacement = r"\d283".into();
    s.app.replace_query(true);
    assert_eq!(s.app.doc().revision(), revision);
    assert_eq!(s.app.doc().text(), source);
    assert!(s.app.search.feedback.contains("转义"));
    s.settle();
    s.snapshot("find-extended-escape-feedback");
    assert!(s.app.save_settings());
    assert_eq!(
        Editor::open(s.app.dir.clone(), true, vec![]).search_dialect(),
        Dialect::Extended
    );
}

#[test]
fn regex_dot_all_and_literal_selection_use_the_visible_dialect() {
    use crate::search_dialect::Dialect;
    let mut s = Desktop::new(810., 580.);
    let source = "first\r\nraw\\n\r\nlast";
    s.app.doc_mut().insert(source);
    s.app.doc_mut().set_selection(0, 0).unwrap();
    s.app.start_search(SearchMode::Find);
    s.app.set_search_dialect(Dialect::Regex);
    s.app.search.value = "first.*last".into();
    s.app.count_matches();
    assert!(s.app.message.starts_with('0'));
    s.app.search.dot_all = true;
    s.app.count_matches();
    assert!(s.app.message.starts_with('1'));
    s.app.search.value = "(?-s)first.*last".into();
    s.app.count_matches();
    assert!(s.app.message.starts_with('0'));

    s.app.set_search_dialect(Dialect::Normal);
    s.app
        .doc_mut()
        .set_selection(0, "first\r\nraw\\n".len())
        .unwrap();
    s.app.start_search(SearchMode::Find);
    assert_eq!(s.app.search_dialect(), Dialect::Extended);
    assert_eq!(s.app.search.value, r"first\r\nraw\\n");
    s.app.count_matches();
    assert!(s.app.message.starts_with('1'));
}

#[test]
fn file_search_worker_receives_the_decoded_dialect_not_raw_ui_input() {
    use crate::search_dialect::Dialect;
    let mut s = Desktop::new(830., 545.);
    let path = s.root.path().join("scope.txt");
    let original = b"one\r\nline and one\\r\\nline";
    fs::write(&path, original).unwrap();
    s.app.start_search(SearchMode::Files);
    s.app.search.files = s.root.path().to_string_lossy().into_owned();
    s.app.set_search_dialect(Dialect::Extended);
    s.app.search.value = r"one\r\nline".into();
    s.app.run_folder_search();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while s.app.search.job.is_some() && std::time::Instant::now() < until {
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(s.app.search.job.is_none());
    let hit = &s.app.search.hits[0];
    assert_eq!(s.app.search.hits.len(), 1);
    assert_eq!(&original[hit.range.clone()], b"one\r\nline");
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn pane_groups_render_disjoint_clickable_tab_lists_and_restore_their_focus() {
    let mut s = Desktop::new(1220., 700.);
    let first = s.app.tab().id;
    s.text("left keeper");
    s.app.new_tab();
    let moved = s.app.tab().id;
    s.text("move me");
    s.app.move_to_other_view();
    s.app.new_tab();
    let last = s.app.tab().id;
    s.text("right keeper");
    s.settle();

    let indices = |app: &Editor, pane| {
        app.pane_members(pane)
            .into_iter()
            .map(|i| app.tabs[i].id)
            .collect::<Vec<_>>()
    };
    assert_eq!(indices(&s.app, 0), vec![first]);
    assert_eq!(indices(&s.app, 1), vec![moved, last]);
    let groups = s.app.pane_groups.as_ref().unwrap();
    assert_eq!(groups[0].strip.hits.len(), 1);
    assert_eq!(groups[1].strip.hits.len(), 2);
    let left = s.app.tabs[s.app.displayed_in_pane(0).unwrap()].view.rect;
    let right = s.app.tabs[s.app.displayed_in_pane(1).unwrap()].view.rect;
    let offset = groups[1].strip.hits[0].x;
    s.click(right.x + offset + 42., right.y - 12.);
    assert_eq!(s.app.tab().id, moved);
    assert!(s.app.right);
    s.click(left.x + 42., left.y - 12.);
    assert_eq!(s.app.tab().id, first);
    assert!(!s.app.right);
    s.shortcut("f8");
    assert_eq!(s.app.tab().id, moved);
    assert_eq!(s.app.doc().text(), "move me");
    s.app.clone_to_other_view();
    assert_eq!(s.app.tabs.len(), 3);
    assert_eq!(indices(&s.app, 0), vec![first, moved]);
    assert_eq!(indices(&s.app, 1), vec![moved, last]);
    assert!(s.app.clone_visible());
    s.shortcut("mod-w");
    assert_eq!(indices(&s.app, 0), vec![first]);
    assert_eq!(indices(&s.app, 1), vec![moved, last]);
    assert_eq!(s.app.tabs.len(), 3);
    assert_eq!(s.app.modal, Modal::None);
    assert!(s.app.tabs[s.app.document_index(moved).unwrap()].dirty());
    s.settle();
    let current_right = s.app.displayed_in_pane(1).unwrap();
    let right = s.app.tabs[current_right].view.rect;
    let right_hits = &s.app.pane_groups.as_ref().unwrap()[1].strip.hits;
    let a = right_hits[0].x;
    let b = right_hits[1].x;
    let y = right.y - 12.;
    // A real mouse drag within the group may reorder its tabs, never the peer.
    s.ctx.input.pointer = Some((right.x + b + 42., y));
    s.frame();
    s.ctx.input.down = true;
    s.ctx.input.pressed = true;
    s.frame();
    s.ctx.input.pointer = Some((right.x + a + 42., y));
    s.frame();
    s.ctx.input.down = false;
    s.ctx.input.released = true;
    s.frame();
    s.settle();
    assert_eq!(indices(&s.app, 1), vec![last, moved]);
    let hit = s.app.pane_groups.as_ref().unwrap()[1].strip.hits[1];
    s.click(right.x + hit.x + 12., y);
    assert!(s.app.tabs[s.app.document_index(moved).unwrap()].pinned);
    assert_eq!(indices(&s.app, 1), vec![moved, last]);
    assert_eq!(indices(&s.app, 0), vec![first]);
}

#[test]
fn dragging_between_real_pane_bars_moves_one_buffer_and_collapses_existing_clone() {
    let mut s = Desktop::new(1260., 700.);
    s.text("left keeper");
    s.app.new_tab();
    let moving = s.app.tab().id;
    s.text("unsaved moving text");
    s.app.move_to_other_view();
    s.app.new_tab();
    let keeper = s.app.tab().id;
    s.text("right keeper");
    s.settle();
    let drag = |s: &mut Desktop, id, from, to| {
        let pane_rect = |pane| {
            let tab = &s.app.tabs[s.app.displayed_in_pane(pane).unwrap()];
            match (&tab.clone_view, tab.view_owner == pane) {
                (Some(other), false) => other.view.rect,
                _ => tab.view.rect,
            }
        };
        let source = pane_rect(from);
        let target = pane_rect(to);
        let group = &s.app.pane_groups.as_ref().unwrap()[from];
        let hit = group
            .strip
            .hits
            .iter()
            .find(|span| s.app.tabs[span.index].id == id)
            .unwrap();
        s.ctx.input.pointer = Some((source.x + hit.x + 42., source.y - 12.));
        s.frame();
        s.ctx.input.down = true;
        s.ctx.input.pressed = true;
        s.frame();
        s.ctx.input.pointer = Some((target.x + 31., target.y - 12.));
        s.frame();
        s.ctx.input.down = false;
        s.ctx.input.released = true;
        s.frame();
        s.settle();
    };
    let moving_index = s.app.document_index(moving).unwrap();
    s.app.toggle_tab_pin(moving_index);
    s.settle();
    drag(&mut s, moving, 1, 0);
    let panes = s.app.pane_groups.as_ref().unwrap();
    assert_eq!(panes[0].ids[0], moving);
    assert_eq!(panes[1].ids, vec![keeper]);
    assert_eq!(s.app.tabs.len(), 3);
    assert!(!s.app.right);
    assert_eq!(s.app.doc().text(), "unsaved moving text");
    s.app.clone_to_other_view();
    s.settle();
    drag(&mut s, moving, 0, 1);
    let panes = s.app.pane_groups.as_ref().unwrap();
    assert!(!panes[0].ids.contains(&moving));
    assert_eq!(panes[1].ids, vec![moving, keeper]);
    assert_eq!(s.app.tabs.len(), 3);
    assert!(s.app.right);
    assert!(s.app.tab().clone_view.is_none());
    assert!(s.app.doc().is_dirty());
    assert_eq!(s.app.doc().text(), "unsaved moving text");
}

#[test]
fn save_copy_picker_leaves_active_source_savepoint_encoding_and_history_alone() {
    let mut s = Desktop::new(920., 600.);
    let source = s.root.path().join("source.txt");
    let copy = s.root.path().join("副本.txt");
    let original = b"\xef\xbb\xbfstarts\r\n";
    fs::write(&source, original).unwrap();
    assert!(s.app.open_path(&source));
    s.settle();
    let id = s.app.tab().id;
    s.app.doc_mut().jump(1, 0, false);
    s.text("中文");
    s.key(Key::Enter);
    let text = s.app.doc().text().to_owned();
    assert!(text.ends_with("中文\r\n"));
    let recent = s.app.prefs.recent.clone();
    s.app
        .prefs
        .shortcuts
        .insert(Cmd::SaveCopy.key().into(), "mod-shift-k".into());
    let (request, dialog) = s
        .shortcut("mod-shift-k")
        .file_dialog
        .or_else(|| s.frame().file_dialog)
        .unwrap();
    assert_eq!(dialog.kind, FileDialogKind::SaveFile);
    s.ctx.input.file_dialog = Some((request, vec![copy.clone()]));
    s.settle();
    let expected = [b"\xef\xbb\xbf".as_slice(), text.as_bytes()].concat();
    assert_eq!(fs::read(&copy).unwrap(), expected);
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(s.app.tab().id, id);
    assert_eq!(
        s.app.doc().path(),
        Some(source.canonicalize().unwrap().as_path())
    );
    assert!(s.app.doc().is_dirty());
    assert_eq!(s.app.prefs.recent, recent);
    assert_eq!(s.app.tabs.len(), 1);
    s.shortcut("mod-z");
    assert_ne!(s.app.doc().text(), text);

    let (request, _) = s
        .shortcut("mod-shift-k")
        .file_dialog
        .or_else(|| s.frame().file_dialog)
        .unwrap();
    s.ctx.input.file_dialog = Some((request, vec![]));
    s.settle();
    assert_eq!(fs::read(&copy).unwrap(), expected);
    assert!(s.app.picker.is_none());
}

#[test]
fn save_copy_prompts_for_existing_target_and_refuses_open_files_and_aliases() {
    let mut s = Desktop::new(980., 640.);
    s.open("other.txt", "other");
    s.open("source.txt", "source");
    let destination = s.root.path().join("target.txt");
    fs::write(&destination, "original target").unwrap();

    let choose = |s: &mut Desktop, path: &std::path::Path| {
        s.app.pick(Picker::SaveCopy);
        let (id, _) = s.frame().file_dialog.unwrap();
        s.ctx.input.file_dialog = Some((id, vec![path.to_owned()]));
        s.settle();
    };
    let opened = s.root.path().join("other.txt");
    choose(&mut s, &opened);
    assert_eq!(s.app.modal, Modal::None);
    assert_eq!(fs::read_to_string(&opened).unwrap(), "other");
    let source = s.root.path().join("source.txt");
    let alias = s.root.path().join("alias.txt");
    fs::hard_link(&source, &alias).unwrap();
    choose(&mut s, &alias);
    assert_eq!(s.app.modal, Modal::None);
    assert_eq!(fs::read_to_string(&alias).unwrap(), "source");

    // Another still-open document may have been externally renamed. Save
    // Copy must protect its captured identity even if its old path is gone.
    let moved_other = s.root.path().join("other-moved.txt");
    let other_alias = s.root.path().join("other-alias.txt");
    fs::rename(&opened, &moved_other).unwrap();
    fs::hard_link(&moved_other, &other_alias).unwrap();
    choose(&mut s, &other_alias);
    assert_eq!(s.app.modal, Modal::None);
    assert_eq!(fs::read_to_string(&other_alias).unwrap(), "other");
    assert_eq!(fs::read_to_string(&moved_other).unwrap(), "other");

    choose(&mut s, &destination);
    assert_eq!(s.app.modal, Modal::ConfirmSaveAs);
    assert_eq!(fs::read_to_string(&destination).unwrap(), "original target");
    s.key(Key::Escape);
    s.settle();
    assert_eq!(fs::read_to_string(&destination).unwrap(), "original target");
    assert!(s.app.copy_overwrite.is_none());

    let click_replace = |s: &mut Desktop| {
        s.snapshot("confirm-copy");
        let shot = s.surface.snapshot();
        let mut points = Vec::new();
        // The destructive confirmation is a solid red button near the dialog
        // center. Ignore the background chrome, cursor and isolated glyphs.
        for y in shot.height / 3..shot.height * 2 / 3 {
            for x in shot.width / 2..shot.width * 9 / 10 {
                let rgb = shot.pixels[(y * shot.width + x) as usize];
                let [r, g, b] = [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255];
                if r > 140 && r > g + 60 && r > b + 60 {
                    points.push((x, y));
                }
            }
        }
        assert!(points.len() > 100, "confirmation button is visible");
        let min_x = points.iter().map(|p| p.0).min().unwrap();
        let max_x = points.iter().map(|p| p.0).max().unwrap();
        let min_y = points.iter().map(|p| p.1).min().unwrap();
        let max_y = points.iter().map(|p| p.1).max().unwrap();
        s.click((min_x + max_x) as f32 / 2., (min_y + max_y) as f32 / 2.);
    };
    // Confirm through the real modal with the Replace button.
    choose(&mut s, &destination);
    click_replace(&mut s);
    assert_eq!(s.app.modal, Modal::None);
    assert_eq!(fs::read_to_string(&destination).unwrap(), "source");

    choose(&mut s, &destination);
    fs::write(&destination, "external edits").unwrap();
    click_replace(&mut s);
    assert_eq!(fs::read_to_string(&destination).unwrap(), "external edits");
    assert_eq!(fs::read_to_string(&source).unwrap(), "source");
}

#[test]
#[cfg(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple"
))]
fn rename_picker_keeps_dirty_readonly_tab_and_retargets_session_and_save_baseline() {
    let mut s = Desktop::new(980., 640.);
    // The Rename command can change an untitled label, but the actual
    // filesystem Rename picker must still refuse a document with no path.
    assert!(s.app.enabled(Cmd::Rename));
    s.app.pick(Picker::Rename);
    assert!(s.app.picker.is_none());
    assert!(s.frame().file_dialog.is_none());
    s.open("source.txt", "disk text");
    let source = s.root.path().join("source.txt");
    let target = s.root.path().join("改名.txt");
    let occupied = s.root.path().join("owned.txt");
    fs::write(&occupied, "do not replace").unwrap();
    s.text("edit");
    s.app.tab_mut().read_only = true;
    let id = s.app.tab().id;
    let contents = s.app.doc().text().to_owned();
    s.app.pick(Picker::Rename);
    let (request, _) = s.frame().file_dialog.unwrap();
    s.ctx.input.file_dialog = Some((request, vec![]));
    s.settle();
    assert!(source.is_file() && !target.exists());
    assert!(s.app.picker.is_none());
    let choose = |s: &mut Desktop, path: &std::path::Path| {
        s.app.pick(Picker::Rename);
        let (id, picker) = s.frame().file_dialog.unwrap();
        assert_eq!(picker.kind, FileDialogKind::SaveFile);
        s.ctx.input.file_dialog = Some((id, vec![path.to_owned()]));
        s.settle();
    };
    choose(&mut s, &occupied);
    assert_eq!(fs::read_to_string(&occupied).unwrap(), "do not replace");
    assert!(source.is_file());

    fs::write(&source, "external").unwrap();
    choose(&mut s, &target);
    assert!(source.is_file());
    assert!(!target.exists());
    assert_eq!(s.app.doc().text(), contents);
    fs::write(&source, "disk text").unwrap();

    choose(&mut s, &target);
    assert!(!source.exists());
    assert_eq!(fs::read_to_string(&target).unwrap(), "disk text");
    assert_eq!(s.app.tab().id, id);
    assert!(s.app.tab().read_only);
    assert!(s.app.doc().is_dirty() && s.app.doc().can_undo());
    assert_eq!(s.app.doc().text(), contents);
    assert!(s.app.title.contains("改名.txt"));
    let canonical = target.canonicalize().unwrap();
    assert_eq!(
        crate::session::Session::capture(&s.app).active,
        Some(canonical)
    );
    assert!(
        s.app
            .prefs
            .recent
            .iter()
            .all(|p| !p.ends_with("source.txt"))
    );

    s.app.tab_mut().read_only = false;
    s.shortcut("mod-s");
    assert_eq!(fs::read_to_string(&target).unwrap(), contents);
    assert!(!s.app.doc().is_dirty());
}

#[test]
fn cloned_renamed_document_remains_one_undo_session_and_search_buffer() {
    use crate::{files::Picker, session::Session};
    let mut s = Desktop::new(1120., 650.);
    s.open("project.txt", "unique project entry");
    let doc = s.app.tab().id;
    s.app.clone_to_other_view();
    s.settle();
    assert!(s.app.clone_visible());
    s.app.doc_mut().set_selection(0, 0).unwrap();
    s.text("draft: ");
    s.app.search.value = "project".into();
    s.app.open_results();
    assert_eq!(s.app.search.hits.len(), 1);
    assert_eq!(s.app.search.hits[0].buffer.unwrap().0, doc);
    s.app.search.results = false;

    let renamed = s.root.path().join("project-renamed.txt");
    s.app.pick(Picker::Rename);
    let (id, _) = s.frame().file_dialog.expect("native rename picker");
    s.ctx.input.file_dialog = Some((id, vec![renamed.clone()]));
    s.settle();
    assert_eq!(s.app.tabs.len(), 1);
    assert!(s.app.clone_visible());
    assert_eq!(s.app.tab().id, doc);
    assert_eq!(
        s.app.doc().path(),
        Some(renamed.canonicalize().unwrap().as_path())
    );
    assert!(!s.root.path().join("project.txt").exists());
    assert_eq!(
        fs::read_to_string(&renamed).unwrap(),
        "unique project entry"
    );
    assert_eq!(s.app.doc().text(), "draft: unique project entry");
    s.shortcut("f8");
    assert_eq!(s.app.tab().id, doc);
    assert!(s.app.doc_mut().undo());
    assert_eq!(s.app.doc().text(), "unique project entry");

    // Only the shared document identity is persisted, both pane entries remain.
    let data = Session::capture(&s.app);
    assert!(data.panes.is_some());
    assert_eq!(data.files.len(), 1);
    assert_eq!(data.files[0].path, renamed.canonicalize().unwrap());
    s.snapshot("shared-document-in-two-actual-tab-bars");
}

#[test]
fn language_indentation_updates_real_editing_render_and_restart() {
    use crate::preferences::Indentation;
    let mut s = Desktop::new(1000., 620.);
    let rust_profile = Indentation {
        width: 4,
        spaces: true,
        auto_indent: false,
    };
    let py_profile = Indentation {
        width: 8,
        spaces: false,
        auto_indent: true,
    };
    s.app.prefs.set_indentation("rust", Some(rust_profile));
    s.app.prefs.set_indentation("python", Some(py_profile));
    s.app.apply_settings();
    s.open("main.rs", "汉e\u{301}👩‍💻");
    assert_eq!(s.app.doc().tab_width(), 4);
    let end = s.app.doc().text().len();
    s.app.doc_mut().set_selection(end, end).unwrap();
    s.key(Key::Tab);
    assert_eq!(s.app.doc().text(), "汉e\u{301}👩‍💻   ");
    s.shortcut("mod-z");
    assert_eq!(s.app.doc().text(), "汉e\u{301}👩‍💻");

    s.open("main.py", "\t一");
    assert_eq!(s.app.doc().tab_width(), 8);
    let end = s.app.doc().text().len();
    s.app.doc_mut().set_selection(end, end).unwrap();
    s.settle();
    let python_x = s.app.tab().view.caret_xy(s.app.doc()).0;
    let before = s.app.doc().text().to_owned();
    s.app.set_tab_language(Some("rust".into()));
    s.settle();
    assert_eq!(s.app.doc().tab_width(), 4);
    assert!(s.app.tab().view.caret_xy(s.app.doc()).0 + 15. < python_x);
    assert_eq!(s.app.doc().text(), before);
    assert!(!s.app.doc().is_dirty());
    s.key(Key::Enter);
    let sep = s.app.doc().eol().as_str();
    assert_eq!(s.app.doc().text(), format!("{before}{sep}"));
    s.shortcut("mod-z");
    s.app.set_tab_language(None);
    s.key(Key::Enter);
    assert_eq!(s.app.doc().text(), format!("{before}{sep}\t"));
    s.key(Key::Tab);
    assert_eq!(s.app.doc().text(), format!("{before}{sep}\t\t"));

    s.app.prefs.set_indentation("python", None);
    s.app.prefs.set_indentation(
        "",
        Some(Indentation {
            width: 6,
            spaces: true,
            auto_indent: true,
        }),
    );
    s.app.apply_settings();
    assert_eq!(s.app.doc().tab_width(), 6);
    assert_eq!(s.app.tabs[0].doc.tab_width(), 4);
    assert!(s.app.save_settings());
    let cfg = s.root.path().join("config");
    let reopened = Editor::open(
        cfg,
        true,
        vec![s.root.path().join("main.rs"), s.root.path().join("main.py")],
    );
    assert_eq!(reopened.prefs.indentation_for("rust"), rust_profile);
    assert!(!reopened.prefs.language_indentation.contains_key("python"));
    assert_eq!(reopened.tabs[0].doc.tab_width(), 4);
    assert_eq!(reopened.doc().tab_width(), 6);
}

#[test]
fn syntax_plugin_changes_refresh_indentation_without_reopening() {
    use crate::preferences::Indentation;
    let mut s = Desktop::new(920., 620.);
    let custom = Indentation {
        width: 11,
        spaces: false,
        auto_indent: false,
    };
    s.app.prefs.set_indentation("test-fixture", Some(custom));
    s.open("inside.fixture", "  пример");
    let initial = s.app.prefs.tab;
    assert_eq!(s.app.doc().tab_width(), initial);
    let file = s.root.path().join("language-manifest.json");
    fs::write(&file, r#"{"format":"notepadcp-plugin","id":"fixture-syntax","name":"Fixture Syntax","version":"1.0.0","permissions":["syntax"],"languages":[{"id":"test-fixture","extensions":["fixture"],"keywords":["begin"]}]}"#).unwrap();

    s.app.inspect_plugin(&file).unwrap();
    s.app.finish_plugin_review().unwrap();
    assert_eq!(s.app.doc().tab_width(), 11);
    s.app.set_tab_language(Some("test-fixture".into()));
    s.app.remove_plugin("fixture-syntax").unwrap();
    assert_eq!(s.app.doc().tab_width(), initial);
    assert_eq!(s.app.prefs.indentation_for("test-fixture"), custom);
    s.app.inspect_plugin(&file).unwrap();
    s.app.finish_plugin_review().unwrap();
    assert_eq!(s.app.doc().tab_width(), 11);
    assert_eq!(s.app.doc().text(), "  пример");
    assert!(!s.app.doc().is_dirty());
}

#[test]
fn optional_scroll_beyond_end_uses_real_pane_geometry_and_clamps_when_reset() {
    let mut s = Desktop::new(900., 545.);
    let contents = (0..96)
        .map(|i| format!("line {i} · 用中文"))
        .collect::<Vec<_>>()
        .join("\n");
    s.open("scroll.txt", &contents);
    let rect = s.app.tab().view.rect;
    s.ctx.input.pointer = Some((rect.x + 130., rect.y + 70.));
    s.ctx.input.scroll = 1_000_000.;
    s.frame();
    let standard_limit = s.app.tab().view.y;
    assert!(standard_limit > 0.);
    s.app.prefs.scroll_beyond_end = true;
    s.settle();
    s.ctx.input.scroll = 1_000_000.;
    s.frame();
    let expanded_limit = s.app.tab().view.y;
    assert!(expanded_limit > standard_limit + rect.h / 2.);
    assert_eq!(s.app.doc().text(), contents);
    assert!(!s.app.doc().is_dirty());
    s.app.prefs.scroll_beyond_end = false;
    s.settle();
    assert!((s.app.tab().view.y - standard_limit).abs() < 0.1);

    // A single logical line can wrap into multiple visual rows, using the same limit.
    s.app.doc_mut().insert(&"跨行 Word ".repeat(500));
    s.app.prefs.wrap = true;
    s.app.prefs.scroll_beyond_end = true;
    s.app.apply_settings();
    s.settle();
    s.ctx.input.scroll = 1_000_000.;
    s.frame();
    assert!(s.app.tab().view.y > standard_limit);
}

#[test]
fn indentation_settings_fit_compact_editor_and_preserve_selected_profile() {
    use crate::preferences::Indentation;
    let mut s = Desktop::new(620., 405.);
    s.app.prefs.english = true;
    s.app.prefs.set_indentation(
        "rust",
        Some(Indentation {
            width: 2,
            spaces: true,
            auto_indent: false,
        }),
    );
    s.open("main.rs", "fn main() {}");
    s.app.preference_page = 13;
    s.app.indentation_language = "rust".into();
    s.app.prompt(Modal::Settings);
    s.snapshot("indentation-language");
    assert_eq!(s.app.indentation_language, "rust");
    assert_eq!(s.app.prefs.indentation_for("rust").width, 2);
    assert_eq!(s.app.doc().tab_width(), 2);
    let (node, _) = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, item)| {
            item.label() == Some("Use default values")
                && item.role() == cpui::accesskit::Role::CheckBox
        })
        .expect("inheritance checkbox");
    assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
        action: cpui::accesskit::Action::Click,
        target_tree: cpui::accesskit::TreeId::ROOT,
        target_node: node,
        data: None,
    }));
    s.settle();
    assert!(!s.app.prefs.language_indentation.contains_key("rust"));
    assert_eq!(s.app.doc().tab_width(), s.app.prefs.tab);
    assert!(!s.app.doc().is_dirty());
    s.app.prefs.english = false;
    s.app.indentation_language = "text".into();
    s.snapshot("indentation-inherited");
    assert!(!s.app.prefs.language_indentation.contains_key("text"));
}

fn click_accessible_button(s: &mut Desktop, label: &str) {
    let (node, _) = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, item)| {
            item.label() == Some(label) && item.role() == cpui::accesskit::Role::Button
        })
        .unwrap_or_else(|| panic!("missing accessible button {label}"));
    assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
        action: cpui::accesskit::Action::Click,
        target_tree: cpui::accesskit::TreeId::ROOT,
        target_node: node,
        data: None,
    }));
    s.settle();
}

#[test]
fn replace_all_open_buttons_confirm_read_only_and_clone_write_nothing_to_disk() {
    let mut s = Desktop::new(1050., 660.);
    s.app.prefs.english = true;
    let path = s.root.path().join("saved.txt");
    fs::write(&path, "item item").unwrap();
    assert!(s.app.open_path(&path));
    s.app.new_tab();
    s.app.doc_mut().insert("item drafts");
    s.app.clone_to_other_view();
    s.app.new_tab();
    s.app.doc_mut().insert("item protected");
    s.app.tab_mut().read_only = true;
    s.app.activate(1);
    assert!(s.app.clone_visible());
    s.app.start_search(SearchMode::Replace);
    s.app.search.value = "(it)(em)".into();
    s.app.search.replacement = "${2}${1}".into();
    s.app.search.options.regex = true;
    s.settle();
    click_accessible_button(&mut s, "Replace All in All Opened Documents…");
    assert_eq!(s.app.modal, Modal::ConfirmReplaceOpen);
    let plan = s.app.pending_replace_open.as_ref().unwrap();
    assert_eq!(
        (plan.matches, plan.document_count(), plan.skipped_read_only),
        (3, 2, 1)
    );
    click_accessible_button(&mut s, "Cancel");
    assert!(s.app.pending_replace_open.is_none());
    assert_eq!(s.app.tabs[0].doc.text(), "item item");
    click_accessible_button(&mut s, "Replace All in All Opened Documents…");
    click_accessible_button(&mut s, "Confirm Replace All");
    assert_eq!(s.app.tabs[0].doc.text(), "emit emit");
    assert_eq!(s.app.tabs[1].doc.text(), "emit drafts");
    assert_eq!(s.app.tabs[2].doc.text(), "item protected");
    assert_eq!(fs::read_to_string(path).unwrap(), "item item");
    s.app.activate(0);
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.search.mode, SearchMode::Hidden);
    let editor = s.app.tab().view.rect;
    s.click(editor.x + 100., editor.y + 30.);
    assert!(s.app.doc().can_undo());
    s.shortcut("mod-z");
    assert_eq!(s.app.tabs[0].doc.text(), "item item");
    assert_eq!(s.app.tabs[1].doc.text(), "emit drafts");
}

#[test]
fn replace_open_preview_rejects_stale_or_unsafe_batches() {
    for stale in ["text", "query", "read-only", "removed", "selection"] {
        let mut s = Desktop::new(980., 640.);
        s.app.doc_mut().insert("foo before");
        s.app.new_tab();
        s.app.doc_mut().insert("foo second");
        s.app.search.value = "foo".into();
        s.app.search.replacement = "bar".into();
        s.app.plan_replace_open();
        assert!(s.app.pending_replace_open.is_some());
        match stale {
            "text" => s.app.tabs[1].doc.insert("external"),
            "query" => s.app.search.replacement = "new".into(),
            "read-only" => s.app.tabs[1].read_only = true,
            "removed" => {
                s.app.tabs.pop();
                s.app.current = 0;
            }
            _ => {
                s.app.doc_mut().set_selection(0, 3).unwrap();
                s.app.set_selection_scope(true);
            }
        }
        s.app.commit_replace_open();
        assert_eq!(s.app.tabs[0].doc.text(), "foo before");
    }
    let mut s = Desktop::new(980., 640.);
    s.app.doc_mut().insert("foo");
    s.app.search.value = "^".into();
    s.app.search.options.regex = true;
    s.app.plan_replace_open();
    assert!(s.app.pending_replace_open.is_none());
    s.app.search.value = "missing".into();
    s.app.plan_replace_open();
    assert!(s.app.pending_replace_open.is_none());
    assert_eq!(s.app.doc().text(), "foo");

    let mut good = notepadcp_core::Document::from_text("foo".to_owned());
    let mut bad = notepadcp_core::Document::from_text("é".to_owned());
    let good_edits = [(0..3, "bar".into())];
    let bad_edits = [(1..2, "unsafe boundary".into())];
    assert!(
        notepadcp_core::Document::replace_document_group(
            [
                (&mut good, good_edits.as_slice()),
                (&mut bad, bad_edits.as_slice())
            ],
            100
        )
        .is_err()
    );
    assert_eq!(good.text(), "foo");
    assert!(!good.can_undo());
}

#[test]
fn legacy_session_dialog_loads_saved_files_and_keeps_dirty_buffers_and_originals() {
    let mut s = Desktop::new(640., 390.);
    s.app.prefs.english = true;
    s.open("resident.txt", "existing");
    let resident = s.app.tab().id;
    s.app.doc_mut().insert("my edit");
    let resident_draft = s.app.doc().text().to_owned();
    let folder = s.root.path().canonicalize().unwrap();
    let shared = folder.join("Named & pinned.txt");
    let missing = folder.join("not-present.txt");
    let backup = folder.join("automatic-backup.txt");
    let named_text = "0123456789\nBookmark index\nThird line\n";
    fs::write(&shared, named_text).unwrap();
    fs::write(&backup, "private backup should not be opened").unwrap();
    let attr = |p: &std::path::Path| quick_xml::escape::escape(p.to_string_lossy()).into_owned();
    let xml = format!(
        r#"<?xml version="1.0"?>
<NotepadPlus><Session activeView="1">
  <mainView activeIndex="0">
    <File filename="{shared}" startPos="2" endPos="4" tabPinned="yes" userReadOnly="yes" lang="Python" backupFilePath="{backup}"><Mark line="1" /></File>
    <File filename="{missing}" />
    <File filename="new 1" backupFilePath="{backup}" />
    <File filename="\\placeholder.invalid\share\listed.txt" />
  </mainView>
  <subView activeIndex="0"><File filename="{shared}" startPos="8" endPos="5" /></subView>
</Session></NotepadPlus>"#,
        shared = attr(&shared),
        missing = attr(&missing),
        backup = attr(&backup)
    );
    let manifest = folder.join("session.nps");
    fs::write(&manifest, &xml).unwrap();
    let pick = |s: &mut Desktop| {
        s.app.pick(Picker::LoadSession);
        let request = s.frame().file_dialog.unwrap().0;
        s.ctx.input.file_dialog = Some((request, vec![manifest.clone()]));
        s.settle();
        assert_eq!(s.app.modal, Modal::SessionPlan);
        let (plan, _) = s.app.pending_session.as_ref().unwrap();
        assert_eq!(
            plan.files.len(),
            2,
            "preview includes missing named paths without reading them"
        );
        assert_eq!(plan.legacy_skipped, Some(2));
        assert_eq!(s.app.tabs.len(), 1);
        assert_eq!(s.app.doc().text(), resident_draft);
    };
    pick(&mut s);
    s.key(Key::Escape);
    s.settle();
    assert!(s.app.pending_session.is_none());
    assert_eq!(s.app.tabs.len(), 1);
    pick(&mut s);
    s.snapshot("legacy-session-compact-preview");
    click_accessible_button(&mut s, "Load Session");
    assert_eq!(
        s.app.tabs.len(),
        2,
        "duplicated viewport shares the same document"
    );
    assert_eq!(s.app.tab().id, resident);
    assert_eq!(s.app.doc().text(), resident_draft);
    let loaded = s
        .app
        .tabs
        .iter()
        .position(|tab| tab.doc.path() == Some(shared.as_path()))
        .unwrap();
    let tab = &s.app.tabs[loaded];
    let id = tab.id;
    assert!(tab.pinned && tab.read_only);
    assert_eq!(tab.language.as_deref(), Some("python"));
    assert_eq!(tab.doc.bookmarks().iter().copied().collect::<Vec<_>>(), [1]);
    assert_eq!(tab.doc.text(), named_text);
    let groups = s.app.pane_groups.as_ref().unwrap();
    assert!(groups[0].ids.contains(&id) && groups[1].ids.contains(&id));
    s.app.activate_in_pane(loaded, 0);
    assert_eq!((s.app.doc().anchor(), s.app.doc().cursor()), (2, 4));
    s.app.activate_in_pane(loaded, 1);
    assert_eq!((s.app.doc().anchor(), s.app.doc().cursor()), (8, 5));
    assert_eq!(fs::read_to_string(&manifest).unwrap(), xml);
    assert_eq!(fs::read_to_string(&shared).unwrap(), named_text);
    assert_eq!(
        fs::read_to_string(&backup).unwrap(),
        "private backup should not be opened"
    );
    assert_eq!(
        fs::read_to_string(folder.join("resident.txt")).unwrap(),
        "existing"
    );
}

#[test]
fn caret_shape_and_line_indicator_render_and_persist_at_editor_scale() {
    use crate::preferences::{CaretShape, CurrentLine};
    let mut s = Desktop::new(760., 480.);
    s.text("界X");
    s.app.prefs.caret_blink = 0;
    s.app.prefs.current_line = Some(CurrentLine::None);
    s.app.prefs.caret_shape = CaretShape::Hidden;
    s.app.doc_mut().set_selection(0, 0).unwrap();
    s.settle();
    assert!(s.app.tab().view.focused);
    let rect = s.app.tab().view.rect;
    let (caret_x, caret_y) = s.app.tab().view.caret_xy(s.app.doc());
    let height = s.app.tab().view.line_height() as usize;
    let (x, y) = ((caret_x + rect.x) as usize, (caret_y + rect.y) as usize);
    let width = s.surface.snapshot().width as usize;
    let hidden = s.surface.snapshot().pixels.to_vec();
    s.app.prefs.caret_shape = CaretShape::Thick;
    s.settle();
    let thick = s.surface.snapshot().pixels.to_vec();
    s.app.prefs.caret_shape = CaretShape::Block;
    s.settle();
    let block = s.surface.snapshot().pixels.to_vec();
    let changed = |snapshot: &[u32], left: usize, right: usize, top: usize, bottom: usize| {
        (top..bottom)
            .flat_map(|row| (left..right).map(move |col| row * width + col))
            .filter(|&pos| hidden[pos] != snapshot[pos])
            .count()
    };
    let thick_changed = changed(&thick, x, x + 22, y, y + height);
    let block_changed = changed(&block, x, x + 22, y, y + height);
    assert!(thick_changed > 10, "three-pixel bar must be painted");
    assert!(
        block_changed > thick_changed * 2,
        "block must cover the wide glyph"
    );
    s.app.prefs.current_line = Some(CurrentLine::Frame);
    s.app.prefs.line_frame_width = 3;
    s.snapshot("current-line-frame-and-block-caret");
    let frame = s.surface.snapshot();
    assert!(
        changed(frame.pixels.as_slice(), x + 28, x + 150, y, y + height) > 100,
        "current-line frame must paint beyond the glyph itself"
    );
    assert!(s.app.save_settings());
    let reopened = Editor::open(s.app.dir.clone(), true, vec![]);
    assert_eq!(reopened.prefs.caret_shape, CaretShape::Block);
    assert_eq!(reopened.prefs.current_line_indicator(), CurrentLine::Frame);
    assert_eq!(reopened.prefs.line_frame_width, 3);
    let defaults = crate::persistence::Preferences::default();
    assert_eq!(defaults.current_line_indicator(), CurrentLine::Background);
    assert_eq!(defaults.caret_shape, CaretShape::Thin);
}

#[test]
fn right_click_can_preserve_a_selection_without_modifying_the_document() {
    let mut s = Desktop::new(800., 510.);
    s.text("select here");
    let revision = s.app.doc().revision();
    let rect = s.app.tab().view.rect;
    let outside = (rect.x + 180., rect.y + 7.);
    let click = |s: &mut Desktop| {
        s.ctx.input.pointer = Some(outside);
        s.frame();
        s.ctx.input.secondary = true;
        s.settle();
    };
    s.app.prefs.keep_right_click_selection = true;
    s.app.doc_mut().set_selection(0, 6).unwrap();
    click(&mut s);
    assert_eq!(s.app.doc().selection(), 0..6);
    s.key(Key::Escape);
    s.settle();
    s.app.prefs.keep_right_click_selection = false;
    click(&mut s);
    assert!(s.app.doc().selection().is_empty());
    assert_eq!(s.app.doc().revision(), revision);
    assert_eq!(s.app.doc().text(), "select here");
}

fn wait_file_status(s: &mut Desktop, at: std::time::Instant, condition: impl Fn(&Editor) -> bool) {
    for _ in 0..180 {
        s.app.poll_file_status(at);
        if condition(&s.app) {
            s.settle();
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    panic!(
        "file observation did not reach its expected state: {:?}",
        s.app.modal
    );
}

fn file_status_button(s: &mut Desktop, label: &str) {
    let (node, _) = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, item)| {
            item.label() == Some(label) && item.role() == cpui::accesskit::Role::Button
        })
        .unwrap_or_else(|| panic!("missing file-status button {label}"));
    assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
        action: cpui::accesskit::Action::Click,
        target_tree: cpui::accesskit::TreeId::ROOT,
        target_node: node,
        data: None,
    }));
    s.settle();
}

#[test]
fn file_status_prompt_keep_reload_and_stale_confirmation_preserve_drafts() {
    let mut s = Desktop::new(1050., 680.);
    s.app.prefs.english = true;
    let path = s.root.path().join("watched.txt");
    fs::write(&path, "original").unwrap();
    assert!(s.app.open_path(&path));
    let now = std::time::Instant::now() + std::time::Duration::from_secs(5);
    fs::write(&path, "disk revision one").unwrap();
    wait_file_status(&mut s, now, |app| app.modal == Modal::ConfirmExternalReload);
    file_status_button(&mut s, "Keep Editor Version");
    assert_eq!(s.app.doc().text(), "original");
    s.app.doc_mut().insert("draft ");
    assert!(s.app.doc_mut().save().is_err());

    fs::write(&path, "disk revision two, longer").unwrap();
    let later = now + std::time::Duration::from_secs(3);
    wait_file_status(&mut s, later, |app| {
        app.modal == Modal::ConfirmExternalReload
    });
    assert!(s.app.file_watch.notice.as_ref().unwrap().dirty());
    fs::write(&path, "disk revision three, even longer").unwrap();
    file_status_button(&mut s, "Discard Edits and Reload");
    wait_file_status(&mut s, later, |app| app.message.contains("changed again"));
    assert_eq!(s.app.doc().text(), "draft original");
    assert!(s.app.doc().is_dirty());

    wait_file_status(&mut s, later + std::time::Duration::from_secs(3), |app| {
        app.modal == Modal::ConfirmExternalReload
    });
    file_status_button(&mut s, "Discard Edits and Reload");
    wait_file_status(&mut s, later, |app| {
        app.doc().text() == "disk revision three, even longer"
    });
    assert!(!s.app.doc().is_dirty());
}

#[test]
fn file_status_all_mode_reloads_clean_clone_and_off_ignores_another_change() {
    use crate::file_watch::Mode;
    let mut s = Desktop::new(1100., 680.);
    let path = s.root.path().join("watched.txt");
    let other = s.root.path().join("other.txt");
    fs::write(&path, "old\n".repeat(120)).unwrap();
    fs::write(&other, "other").unwrap();
    assert!(s.app.open_path(&path));
    let watched = s.app.tab().id;
    let before_reload = s.app.doc().revision();
    s.app.search.value = "old".into();
    s.app.open_results();
    assert_eq!(s.app.search.hits.len(), 120);
    s.app.doc_mut().set_selection(4, 4).unwrap();
    s.app.clone_to_other_view();
    s.app.doc_mut().set_selection(9, 9).unwrap();
    assert!(s.app.open_path(&other));
    let focused = s.app.tab().id;
    assert_eq!(s.app.prefs.file_watch_mode, Mode::Active);
    s.app.prefs.file_watch_silent = true;
    let start = std::time::Instant::now() + std::time::Duration::from_secs(5);
    s.app.prompt(Modal::About);
    fs::write(&other, "other disk revision").unwrap();
    assert!(s.app.poll_file_status(start).is_none());
    assert_eq!(s.app.doc().text(), "other");
    assert_eq!(s.app.modal, Modal::About);
    s.app.modal = Modal::None;
    s.app.show_modal = false;
    wait_file_status(&mut s, start, |app| {
        app.doc().text() == "other disk revision"
    });
    s.app.prefs.file_watch_mode = Mode::All;
    s.app.poll_file_status(start);
    let replacement = s.root.path().join("replacement.txt");
    let text = "new content\n".repeat(120);
    fs::write(&replacement, &text).unwrap();
    fs::remove_file(&path).unwrap();
    fs::rename(&replacement, &path).unwrap();
    wait_file_status(&mut s, start + std::time::Duration::from_secs(4), |app| {
        app.tabs[app.document_index(watched).unwrap()].doc.text() == text
    });
    assert_eq!(s.app.modal, Modal::None);
    assert_eq!(s.app.tab().id, focused);
    assert!(!s.app.open_search_hit(0));
    assert_eq!(s.app.tab().id, focused);
    let tab = &s.app.tabs[s.app.document_index(watched).unwrap()];
    assert_eq!(tab.id, watched);
    assert!(tab.doc.revision() > before_reload);
    assert!(!tab.doc.is_dirty());
    let positions = (tab.doc.cursor(), tab.clone_view.as_ref().unwrap().caret.1);
    assert!(positions == (4, 9) || positions == (9, 4));

    s.app.prefs.file_watch_tail = true;
    let tail = "one
two
three";
    fs::write(&path, tail).unwrap();
    wait_file_status(&mut s, start + std::time::Duration::from_secs(7), |app| {
        app.tabs[app.document_index(watched).unwrap()].doc.text() == tail
    });
    assert_eq!(
        s.app.tabs[s.app.document_index(watched).unwrap()]
            .doc
            .cursor(),
        tail.len()
    );
    s.app.prefs.file_watch_mode = Mode::Off;
    fs::write(&path, "do not monitor").unwrap();
    for i in 0..4 {
        assert!(
            s.app
                .poll_file_status(start + std::time::Duration::from_secs(10 + i))
                .is_none()
        );
    }
    assert_eq!(
        s.app.tabs[s.app.document_index(watched).unwrap()]
            .doc
            .text(),
        tail
    );
}

#[test]
fn paired_typing_tag_closure_undo_and_ime_use_the_real_editor_input_path() {
    let mut s = Desktop::new(840., 510.);
    s.app.prefs.autocomplete = false;
    s.app.prefs.auto_pairs.standard = [true; 5];
    s.app.prefs.auto_pairs.custom[0] = ["「".into(), "」".into()];
    s.app.prefs.auto_pairs.markup = true;
    s.app.recording = true;
    s.text("(");
    assert_eq!((s.app.doc().text(), s.app.doc().cursor()), ("()", 1));
    assert!(
        matches!(&s.app.recorded[..], [Edit::InsertPair { typed: '(', close }] if close == ")")
    );
    s.app.recording = false;
    s.shortcut("mod-z");
    assert_eq!(s.app.doc().text(), "");
    s.shortcut("mod-y");
    assert_eq!((s.app.doc().text(), s.app.doc().cursor()), ("()", 1));

    s.shortcut("mod-n");
    s.text("don");
    s.text("'");
    s.text("t");
    assert_eq!(s.app.doc().text(), "don't");

    s.shortcut("mod-n");
    s.text("「");
    assert_eq!(
        (s.app.doc().text(), s.app.doc().cursor()),
        ("「」", "「".len())
    );

    s.shortcut("mod-n");
    s.app.tab_mut().language = Some("html".into());
    s.text("<section class=\"demo\"");
    s.text(">");
    let opening = "<section class=\"demo\">";
    assert_eq!(s.app.doc().text(), format!("{opening}</section>"));
    assert_eq!(s.app.doc().cursor(), opening.len());
    s.text("中");
    assert_eq!(s.app.doc().text(), format!("{opening}中</section>"));

    s.shortcut("mod-n");
    s.ctx.input.push_shortcut(Shortcut::command('v'));
    s.text("(");
    assert_eq!(s.app.doc().text(), "(", "single-character paste is literal");
    s.shortcut("mod-n");
    s.ctx.input.preedit = "composition".into();
    s.frame();
    s.ctx.input.preedit.clear();
    s.text("(");
    assert_eq!(
        s.app.doc().text(),
        "(",
        "known composing input stays unchanged"
    );

    s.shortcut("mod-n");
    s.text("x");
    s.app.doc_mut().set_selection(0, 1).unwrap();
    s.text("(");
    assert_eq!(
        s.app.doc().text(),
        "(",
        "matching pairs only run at an insertion caret"
    );
    assert!(s.app.save_settings());
    let saved = Editor::open(s.app.dir.clone(), true, vec![])
        .prefs
        .auto_pairs;
    assert_eq!(saved.standard, [true; 5]);
    assert_eq!(saved.custom[0], ["「", "」"]);
    assert!(saved.markup);
}

fn ctrl_tab(s: &mut Desktop, reverse: bool, held: bool) {
    // Offscreen CPUI uses this input bit as the injectable held-Control
    // state. Native macOS polls physical Control while its popup is open.
    s.ctx.input.command = held;
    s.ctx.input.shift = reverse;
    // Native platforms supply a named key along with its shortcut.
    s.ctx.input.push_key(Key::Tab);
    s.ctx.input.push_shortcut(
        Shortcut::parse(if reverse {
            "ctrl-shift-tab"
        } else {
            "ctrl-tab"
        })
        .unwrap(),
    );
    s.settle();
    s.ctx.input.shift = false;
}

#[test]
fn document_switcher_mru_previews_then_commits_on_control_release() {
    let mut s = Desktop::new(980., 640.);
    s.open("one.txt", "one");
    let one = s.app.tab().id;
    s.open("two.txt", "two");
    let two = s.app.tab().id;
    s.open("three.txt", "three");
    let three = s.app.tab().id;
    s.app.activate(0);
    s.settle();
    s.app.activate(1);
    s.settle();

    ctrl_tab(&mut s, false, true);
    assert_eq!(s.app.document_switcher.preview_id(), Some(one));
    assert_eq!(s.app.tab().id, two);
    s.snapshot("document-switcher-classic");
    ctrl_tab(&mut s, false, true);
    assert_eq!(s.app.document_switcher.preview_id(), Some(three));
    ctrl_tab(&mut s, true, true);
    assert_eq!(s.app.document_switcher.preview_id(), Some(one));
    assert_eq!(s.app.tab().id, two);
    s.ctx.input.command = false;
    s.settle();
    assert_eq!(s.app.document_switcher.preview_id(), None);
    assert_eq!(s.app.tab().id, one);
    assert_eq!(s.app.doc().text(), "one");
    assert!(!s.app.doc().is_dirty());

    ctrl_tab(&mut s, false, false);
    assert_eq!(s.app.tab().id, two);
    assert_eq!(s.app.document_switcher.preview_id(), None);
}

#[test]
fn document_switcher_cancel_is_not_a_close_or_an_editor_edit() {
    let mut s = Desktop::new(910., 610.);
    s.open("left.txt", "left");
    s.open("right.txt", "right");
    let current = s.app.tab().id;
    s.app.doc_mut().insert("draft ");
    let before = s.app.doc().text().to_owned();

    ctrl_tab(&mut s, false, true);
    assert!(s.app.document_switcher.preview_id().is_some());
    s.ctx
        .input
        .push_shortcut(Shortcut::parse("ctrl-w").unwrap());
    s.settle();
    assert_eq!(s.app.document_switcher.preview_id(), None);
    assert_eq!(s.app.tabs.len(), 2);
    assert_eq!(s.app.tab().id, current);
    assert_eq!(s.app.doc().text(), before);

    ctrl_tab(&mut s, false, true);
    s.key(Key::Escape);
    assert!(s.app.document_switcher.preview_id().is_none());
    assert_eq!(s.app.doc().text(), before);

    ctrl_tab(&mut s, false, true);
    s.ctx.set_window_focused(false);
    s.ctx.input.command = false;
    s.settle();
    assert!(s.app.document_switcher.preview_id().is_none());
    s.ctx.set_window_focused(true);
    s.settle();
    assert_eq!(s.app.doc().text(), before);
    assert_eq!(s.app.tab().id, current);
    assert_eq!(
        fs::read_to_string(s.root.path().join("right.txt")).unwrap(),
        "right"
    );
}

#[test]
fn document_switcher_tab_order_includes_both_views_and_can_disable_the_popup() {
    let mut s = Desktop::new(980., 640.);
    s.open("one.txt", "one");
    let one = s.app.tab().id;
    s.open("two.txt", "two");
    let two = s.app.tab().id;
    s.open("three.txt", "three");
    let three = s.app.tab().id;
    s.app.move_to_other_view();
    s.app.prefs.document_switcher_mru = false;
    s.settle();
    assert!(s.app.right);
    ctrl_tab(&mut s, false, true);
    assert_eq!(s.app.document_switcher.preview_id(), Some(one));
    assert_eq!(s.app.tab().id, three);
    ctrl_tab(&mut s, false, true);
    assert_eq!(s.app.document_switcher.preview_id(), Some(two));
    s.ctx.input.command = false;
    s.settle();
    assert!(!s.app.right);
    assert_eq!(s.app.tab().id, two);

    s.app.prefs.document_switcher_enabled = false;
    ctrl_tab(&mut s, false, true);
    assert_eq!(s.app.document_switcher.preview_id(), None);
    assert_eq!(s.app.tab().id, three);
    assert!(s.app.right);
    s.ctx.input.command = false;
    s.settle();
    assert_eq!(s.app.doc().text(), "three");

    s.app.save_settings();
    let app = Editor::open(s.app.dir.clone(), true, vec![]);
    assert!(!app.prefs.document_switcher_enabled);
    assert!(!app.prefs.document_switcher_mru);
}

#[test]
fn document_mru_close_uses_previous_document_without_touching_files() {
    for mru in [true, false] {
        let mut s = Desktop::new(930., 610.);
        s.open("a.txt", "a");
        let a = s.app.tab().id;
        s.open("b.txt", "b");
        s.open("c.txt", "c");
        let c = s.app.tab().id;
        s.app.activate(0);
        s.settle();
        s.app.activate(1);
        s.settle();
        s.app.prefs.document_switcher_mru = mru;
        s.shortcut("mod-w");
        s.settle();
        assert_eq!(s.app.tab().id, if mru { a } else { c });
        assert_eq!(s.app.tabs.len(), 2);
        for title in ["a", "b", "c"] {
            assert_eq!(
                fs::read_to_string(s.root.path().join(format!("{title}.txt"))).unwrap(),
                title
            );
        }
    }
}

#[test]
fn switcher_treats_clone_views_as_separate_presentations() {
    let mut s = Desktop::new(980., 650.);
    s.open("shared.txt", "abc xyz");
    let original = s.app.tab().id;
    s.app.doc_mut().set_selection(0, 3).unwrap();
    s.app.clone_to_other_view();
    s.app.doc_mut().set_selection(4, 7).unwrap();
    s.app.prefs.document_switcher_mru = false;
    s.settle();
    assert!(s.app.right);
    ctrl_tab(&mut s, false, true);
    assert_eq!(s.app.document_switcher.preview_id(), Some(original));
    assert_eq!(s.app.doc().selection(), 4..7);
    s.ctx.input.command = false;
    s.settle();
    assert!(!s.app.right);
    assert_eq!(s.app.tab().id, original);
    assert_eq!(s.app.doc().selection(), 0..3);
    assert_eq!(s.app.tabs.len(), 1);
    assert!(!s.app.doc().is_dirty());
}

#[test]
fn document_switcher_compact_popup_scrolls_and_accepts_an_accessible_click() {
    let mut s = Desktop::new(642., 390.);
    s.app.select_family("modern", true);
    s.app.prefs.document_switcher_mru = false;
    for i in 0..18 {
        s.open(&format!("doc-{i:02}.txt"), "text");
    }
    let active = s.app.tab().id;
    for _ in 0..11 {
        ctrl_tab(&mut s, false, true);
    }
    assert_eq!(
        s.app.document_switcher.preview_id(),
        Some(s.app.tabs[10].id)
    );
    assert_eq!(s.app.tab().id, active);
    s.snapshot("document-switcher-compact-dark");
    let (row, _) = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, node)| {
            node.role() == cpui::accesskit::Role::Button
                && node
                    .label()
                    .is_some_and(|name| name.ends_with("doc-09.txt"))
        })
        .expect("bounded popup renders the preceding row");
    assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
        action: cpui::accesskit::Action::Click,
        target_tree: cpui::accesskit::TreeId::ROOT,
        target_node: row,
        data: None,
    }));
    s.settle();
    assert!(s.app.document_switcher.preview_id().is_none());
    assert_eq!(s.app.tab().name, "doc-09.txt");
    assert_eq!(s.app.tabs.len(), 18);
    assert_eq!(s.app.doc().text(), "text");
}

#[test]
fn tab_bar_drag_lock_preserves_order_but_allows_keyboard_moves() {
    let mut s = Desktop::new(1020., 620.);
    s.open("a.txt", "alpha");
    s.open("b.txt", "beta");
    s.open("c.txt", "gamma");
    s.app.prefs.tab_bar_locked = true;
    s.settle();
    let get = |desk: &Desktop, i: usize| {
        let hit = desk.app.tab_strip.hits[i];
        hit.x + hit.width * 0.5
    };
    let left = get(&s, 0);
    let third = get(&s, 2);
    s.ctx.input.pointer = Some((left, 70.));
    s.frame();
    s.ctx.input.pressed = true;
    s.ctx.input.down = true;
    s.frame();
    s.ctx.input.pressed = false;
    s.ctx.input.pointer = Some((third, 70.));
    s.frame();
    s.ctx.input.down = false;
    s.ctx.input.released = true;
    s.frame();
    s.ctx.input.released = false;
    s.settle();
    assert_eq!(
        s.app
            .tabs
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["a.txt", "b.txt", "c.txt"]
    );

    s.app.activate(1);
    s.settle();
    let caret = s.app.doc().cursor();
    s.ctx.input.push_key(Key::PageUp);
    s.shortcut("ctrl-shift-pageup");
    assert_eq!(
        s.app
            .tabs
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["b.txt", "a.txt", "c.txt"]
    );
    assert_eq!(s.app.tab().name, "b.txt");
    assert_eq!(s.app.doc().cursor(), caret);
    s.app.save_settings();
    assert!(
        Editor::open(s.app.dir.clone(), true, vec![])
            .prefs
            .tab_bar_locked
    );
}

#[test]
fn tab_bar_controls_use_the_same_visibility_for_paint_and_hit_targets() {
    let mut s = Desktop::new(960., 595.);
    s.open("second.txt", "second");
    s.open("current.txt", "current");
    assert!(!s.app.tab_buttons(0, false, false).close);
    assert!(!s.app.tab_buttons(0, false, false).pin);
    assert!(s.app.tab_buttons(0, false, true).close);
    assert!(s.app.tab_buttons(0, false, true).pin);
    assert!(s.app.tab_buttons(1, true, false).close);
    s.app.prefs.tab_buttons_on_inactive = true;
    assert!(s.app.tab_buttons(0, false, false).close);
    s.app.prefs.tab_pinned_icon_only = true;
    assert!(!s.app.tab_buttons(0, false, true).pin);
    s.app.toggle_tab_pin(0);
    assert!(s.app.tab_buttons(0, false, false).pin);

    // Clicking a visually hidden pin area activates the tab, never toggles
    // its underlying pin. The same rule binds the painter and hit testing.
    s.app.prefs.tab_pin_controls = false;
    s.settle();
    let hit = s.app.tab_strip.hits[0];
    s.click(hit.x + 12., 70.);
    assert!(s.app.tabs[0].pinned);
    assert_eq!(s.app.tab().name, "second.txt");

    s.app.prefs.tab_close_button = false;
    s.settle();
    let hit = s.app.tab_strip.hits[1];
    s.click(hit.x + hit.width - 12., 70.);
    assert_eq!(s.app.tabs.len(), 2);
    assert_eq!(s.app.tab().name, "current.txt");
    assert!(!s.app.tab_buttons(1, true, true).close);
    s.app.prefs.chrome.light.alternate_tab_icons = true;
    s.app.prefs.chrome.light.active_tab_indicator = false;
    s.app.prefs.chrome.light.tint_inactive_tabs = false;
    s.snapshot("tab-preferences-alternate-icons");
}

#[test]
fn tab_bar_arrows_scroll_without_switching_or_editing_documents() {
    let mut s = Desktop::new(642., 390.);
    for n in 0..14 {
        s.open(&format!("wide-document-testing-{n}.txt"), "original");
    }
    s.app.activate(0);
    s.settle();
    let active = s.app.tab().id;
    assert_eq!(s.app.tab_strip.first, 0);
    s.click(600., 70.);
    assert_eq!(s.app.tab().id, active);
    assert_eq!(s.app.tab_strip.first, 1);
    s.click(577., 70.);
    assert_eq!(s.app.tab().id, active);
    assert_eq!(s.app.tab_strip.first, 0);
    assert_eq!(s.app.doc().text(), "original");
}

#[test]
fn tab_label_length_counts_graphemes_and_preserves_the_actual_file_name() {
    let mut s = Desktop::new(900., 590.);
    s.open("families-中国.txt", "visible");
    let actual = s.app.tab().name.clone();
    s.app.prefs.tab_max_label = 5;
    assert_eq!(s.app.display_tab_label("a👨‍👩‍👧e\u{301}汉字加.tex"), "a👨‍👩‍👧...");
    assert_eq!(s.app.display_tab_label(&actual), "fa...");
    s.app.prefs.tab_max_label = 2;
    assert_eq!(s.app.display_tab_label(&actual), "..");
    s.app.prefs.tab_max_label = 0;
    assert_eq!(s.app.display_tab_label(&actual), actual);
    assert_eq!(
        s.app.doc().path().unwrap().file_name().unwrap(),
        actual.as_str()
    );
}

#[test]
fn exit_on_last_tab_is_opt_in_and_protects_pristine_tabs_and_drafts() {
    let mut s = Desktop::new(960., 595.);
    s.app.prefs.exit_on_last_tab = true;
    let pristine = s.app.tab().id;
    s.shortcut("mod-w");
    assert_eq!(s.app.tab().id, pristine);
    assert!(!s.app.closing);
    s.open("old.txt", "saved on disk");
    s.app.doc_mut().insert("draft ");
    let before = s.app.doc().text().to_owned();
    s.shortcut("mod-w");
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    assert_eq!(s.app.flow, crate::files::Flow::Exit);
    s.key(Key::Escape);
    s.settle();
    assert!(!s.app.closing);
    assert_eq!(s.app.doc().text(), before);
    assert_eq!(
        fs::read_to_string(s.root.path().join("old.txt")).unwrap(),
        "saved on disk"
    );

    let mut clean = Desktop::new(960., 595.);
    clean.open("old.txt", "saved on disk");
    clean.app.prefs.exit_on_last_tab = true;
    clean.shortcut("mod-w");
    assert!(clean.app.closing);
    assert!(clean.app.dir.join("preferences.json").is_file());
    assert_eq!(
        fs::read_to_string(clean.root.path().join("old.txt")).unwrap(),
        "saved on disk"
    );
}

#[test]
fn wrapped_tabs_activate_and_close_the_same_document_in_every_row() {
    let mut s = Desktop::new(770., 640.);
    s.app.prefs.tab_multiline = true;
    for n in 0..10 {
        s.open(
            &format!("sample-tab-with-long-name-{n}.txt"),
            &format!("Document {n}"),
        );
    }
    s.app.activate(0);
    s.settle();
    let strip = &s.app.tab_strip;
    let row_height = strip.geometry.row_height;
    assert!(strip.thickness() >= 2. * row_height);
    assert!(
        strip
            .hits
            .windows(2)
            .all(|pair| pair[0].index + 1 == pair[1].index)
    );
    let target = *strip.hits.iter().find(|span| span.row == 1).unwrap();
    let id = s.app.tabs[target.index].id;
    let expected = s.app.tabs[target.index].doc.text().to_owned();
    let y = s.app.tab().view.rect.y - strip.thickness() + (target.row as f32 + 0.5) * row_height;
    s.click(target.x + 55., y);
    assert_eq!(s.app.tab().id, id);
    assert_eq!(s.app.doc().text(), expected);
    s.snapshot("tab-layout-classic-wrapped");
    s.click(target.x + target.width - 12., y);
    assert!(s.app.document_index(id).is_none());
    assert_eq!(s.app.tabs.len(), 9);
    s.app.prefs.tabs_bottom = true;
    s.settle();
    assert!(s.app.tab_strip.hits.iter().any(|span| span.row == 1));
    let strip_bottom = s.app.tab().view.rect;
    let target = *s
        .app
        .tab_strip
        .hits
        .iter()
        .find(|span| span.row == 1)
        .unwrap();
    let id = s.app.tabs[target.index].id;
    s.click(
        target.x + 50.,
        strip_bottom.y + strip_bottom.h + (target.row as f32 + 0.5) * row_height,
    );
    assert_eq!(s.app.tab().id, id);
}

#[test]
fn vertical_tab_rail_rotates_text_and_routes_click_pin_and_close() {
    let mut s = Desktop::new(850., 650.);
    s.open(
        "读我 readme.txt",
        "Make room for Chinese and English tab labels.",
    );
    s.open("help.txt", "Independent tab");
    let first = s.app.tabs[0].id;
    s.app.prefs.tab_vertical = true;
    s.settle();
    let strip = &s.app.tab_strip;
    assert!(strip.geometry.vertical);
    assert_eq!(strip.hits.len(), 2);
    let first_span = strip.hits[0];
    let rect = s.app.tab().view.rect;
    assert!(rect.x >= strip.geometry.row_height);
    let rail_x = rect.x - strip.geometry.row_height / 2.;
    s.click(rail_x, rect.y + first_span.x + 48.);
    assert_eq!(s.app.tab().id, first);
    s.click(rail_x, rect.y + first_span.x + 12.);
    assert!(s.app.tab().pinned);
    assert_eq!(s.app.tab().id, first);
    s.snapshot("tab-layout-classic-vertical");
    s.click(rail_x, rect.y + first_span.x + first_span.width - 12.);
    assert_eq!(s.app.tab().name, "help.txt");
    assert_eq!(s.app.tabs.len(), 1);
    s.app.save_settings();
    let prefs = Editor::open(s.app.dir.clone(), true, vec![]).prefs;
    assert!(prefs.tab_vertical);
}

#[test]
fn split_vertical_wrap_uses_separate_pane_order_and_drag_targets() {
    let mut s = Desktop::new(1020., 620.);
    for n in 0..7 {
        s.open(
            &format!("workspace-document-with-a-long-label-{n}.txt"),
            &format!("Independent buffer {n}"),
        );
    }
    s.app.move_to_other_view();
    let right_original = s.app.tab().id;
    s.app.prefs.tab_vertical = true;
    s.app.prefs.tab_multiline = true;
    s.settle();
    let left = s.app.tabs[s.app.displayed_in_pane(0).unwrap()].view.rect;
    let right = s.app.tabs[s.app.displayed_in_pane(1).unwrap()].view.rect;
    let left_strip = s.app.tab_strip(Some(0));
    let row_height = left_strip.geometry.row_height;
    assert!(left_strip.thickness() >= row_height * 2.);
    assert_eq!(s.app.tab_strip(Some(1)).hits.len(), 1);
    let span = *left_strip.hits.iter().find(|span| span.row == 1).unwrap();
    let id = s.app.tabs[span.index].id;
    let source = (
        left.x - (span.row as f32 + 0.5) * row_height,
        left.y + span.x + 50.,
    );
    s.click(source.0, source.1);
    assert!(!s.app.right);
    assert_eq!(s.app.tab().id, id);
    s.snapshot("tab-layout-classic-vertical-split");
    s.ctx.input.pointer = Some(source);
    s.ctx.input.down = true;
    s.ctx.input.pressed = true;
    s.frame();
    s.ctx.input.pointer = Some((right.x - row_height / 2., right.y + 50.));
    s.frame();
    s.ctx.input.down = false;
    s.ctx.input.released = true;
    s.frame();
    s.settle();
    let index = s.app.document_index(id).unwrap();
    assert!(!s.app.pane_members(0).contains(&index));
    assert!(s.app.pane_members(1).contains(&index));
    assert!(
        s.app
            .pane_members(1)
            .contains(&s.app.document_index(right_original).unwrap())
    );
    assert!(s.app.right);
    assert_eq!(s.app.tab().id, id);
    assert_eq!(s.app.tabs.len(), 7);
}

#[test]
fn separate_chrome_appearance_profiles_switch_live_without_editing_documents() {
    use crate::chrome_preferences::{EditProfile, ToolbarIcons, ToolbarSize};
    use crate::theme::Mode;

    let mut s = Desktop::new(985., 685.);
    s.open("main.rs", SOURCE);
    s.open("notes.md", "Theme settings");
    s.text(" stay local");
    let caret = s.app.doc().cursor();
    let text = s.app.doc().text().to_owned();
    let id = s.app.tab().id;
    s.app.prefs.chrome.light.toolbar_size = ToolbarSize::Large;
    s.app.prefs.chrome.light.toolbar_icons = ToolbarIcons::Outline;
    s.app.prefs.chrome.light.inactive_tab_color = Some(0xe5f0fe);
    s.app.prefs.chrome.light.active_indicator_color = Some(0x1659bd);
    s.app.prefs.chrome.dark.toolbar_size = ToolbarSize::Compact;
    s.app.prefs.chrome.dark.toolbar_icons = ToolbarIcons::Classic;
    s.app.prefs.chrome.dark.compact_tabs = true;
    s.app.prefs.chrome.dark.alternate_tab_icons = true;
    s.app.prefs.chrome.dark.inactive_tab_color = Some(0x30445b);
    s.app.prefs.chrome.dark.active_indicator_color = Some(0x70b7ff);
    s.app.select_mode(Mode::System);
    s.ctx.set_system_dark(false);
    s.settle();

    let light = s.app.chrome_appearance();
    assert_eq!(light, s.app.prefs.chrome.light);
    assert_eq!(light.toolbar_icons.set(s.app.skin()), 2);
    let light_top = s.app.tab().view.rect.y;
    let light_h = s.app.tab_strip.geometry.row_height;
    let probe = |s: &mut Desktop, rgb| {
        s.ctx.input.pointer = None;
        s.settle();
        let strip = &s.app.tab_strip;
        let hit = strip
            .hits
            .iter()
            .find(|span| span.index == s.app.current)
            .unwrap();
        let ty = if s.app.skin().classic { 1. } else { 4. };
        let row = (s.app.tab().view.rect.y - strip.thickness() + ty + 1.) as usize;
        let top = s.surface.snapshot();
        assert_eq!(
            top.pixels[row * top.width as usize + (hit.x + 12.) as usize] & 0x00ffffff,
            rgb,
        );
    };
    probe(&mut s, 0x1659bd);
    s.snapshot("chrome-profile-01-light");
    s.ctx.set_system_dark(true);
    s.settle();
    let dark = s.app.chrome_appearance();
    assert_eq!(dark, s.app.prefs.chrome.dark);
    assert_eq!(dark.toolbar_icons.set(s.app.skin()), 3);
    assert!(s.app.tab().view.rect.y < light_top);
    assert!(s.app.tab_strip.geometry.row_height < light_h);
    probe(&mut s, 0x70b7ff);
    s.snapshot("chrome-profile-02-dark");

    // Changing which profile the preferences editor refers to does not
    // change system appearance or reset the selection in the open buffer.
    s.app.preference_page = 2;
    s.app.chrome_profile_editor = EditProfile::Light;
    s.app.prompt(Modal::Settings);
    s.settle();
    assert!(s.app.dark_now);
    assert_eq!(s.app.chrome_appearance(), dark);
    s.key(Key::Escape);
    assert_eq!(s.app.tab().id, id);
    assert_eq!(s.app.doc().cursor(), caret);
    assert_eq!(s.app.doc().text(), text);
    assert!(s.app.tab().dirty());
    s.ctx.set_system_dark(false);
    s.settle();
    assert_eq!(s.app.chrome_appearance(), light);

    assert!(s.app.save_settings());
    let reopened = Editor::open(s.app.dir.clone(), true, vec![]);
    assert_eq!(reopened.prefs.chrome.light, light);
    assert_eq!(reopened.prefs.chrome.dark, dark);
    assert_eq!(reopened.theme_choices().mode, Mode::System);
}

#[test]
fn temporary_menu_reveal_keeps_hidden_preference_and_the_original_document() {
    let mut s = Desktop::new(920., 610.);
    s.open("notes.txt", "keep the content");
    s.app.prefs.menu_bar = false;
    s.settle();
    let tab_y = s.app.tab().view.rect.y;
    let id = s.app.tab().id;
    assert!(!s.app.menu_revealed);
    assert!(!s.app.checked(Cmd::MenuBar));
    assert!(crate::keymap::safe_shortcut("f10").is_none());

    s.ctx.input.push_key(Key::F10);
    s.shortcut("f10");
    s.settle();
    assert!(s.app.menu_revealed);
    assert!(s.app.tab().view.rect.y > tab_y);
    assert!(!s.app.prefs.menu_bar);
    s.key(Key::Escape);
    s.settle();
    assert!(!s.app.menu_revealed);
    assert_eq!(s.app.tab().view.rect.y, tab_y);

    s.shortcut("f10");
    s.settle();
    assert!(s.app.menu_revealed);
    s.ctx.set_window_focused(false);
    s.settle();
    assert!(!s.app.menu_revealed);
    assert_eq!(s.app.tab().id, id);
    assert_eq!(s.app.doc().text(), "keep the content");
    assert!(s.app.save_settings());
    let restored = Editor::open(s.app.dir.clone(), true, vec![]);
    assert!(!restored.prefs.menu_bar);
    assert!(!restored.menu_revealed);
}

#[test]
fn menu_bar_quick_actions_create_choose_and_close_without_losing_unsaved_work() {
    let mut s = Desktop::new(920., 610.);
    s.app.prefs.english = true;
    let clean = s.app.tab().id;
    let untitled = s.app.untitled;
    s.settle();
    s.click(905., 12.);
    assert_eq!(s.app.tab().id, clean);
    assert_eq!(s.app.untitled, untitled);
    s.click(857., 12.);
    assert_eq!(s.app.tabs.len(), 2);
    assert_ne!(s.app.tab().id, clean);
    s.click(905., 12.);
    assert_eq!(s.app.tab().id, clean);
    assert_eq!(s.app.tabs.len(), 1);

    s.open("alpha.txt", "alpha");
    s.open("bravo.txt", "bravo");
    s.click(881., 12.);
    let node = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find_map(|(id, n)| {
            (n.role() == cpui::accesskit::Role::MenuItemCheckBox && n.label() == Some("alpha.txt"))
                .then_some(id)
        })
        .expect("Open documents menu has the first file");
    assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
        action: cpui::accesskit::Action::Click,
        target_tree: cpui::accesskit::TreeId::ROOT,
        target_node: node,
        data: None,
    }));
    s.settle();
    assert_eq!(s.app.tab().name, "alpha.txt");
    s.text("unsaved ");
    s.click(905., 12.);
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    assert!(s.app.tab().dirty());
    s.key(Key::Escape);
    s.app.prefs.menu_quick_actions = false;
    s.settle();
    assert!(
        !s.ctx
            .accessibility()
            .nodes
            .iter()
            .any(|(_, n)| { n.label() == Some("List Open Documents") })
    );
    assert_eq!(s.app.tab().name, "alpha.txt");
    assert!(s.app.doc().text().contains("unsaved"));
}

#[test]
fn open_document_sort_is_active_pane_only_and_preserves_pins_and_buffer_identity() {
    use crate::open_documents::{Field, Order};
    let mut s = Desktop::new(980., 620.);
    let z = s.root.path().join("z-last.rs");
    let a = s.root.path().join("a-first.txt");
    let m = s.root.path().join("m-middle.txt");
    for (p, body, age) in [(&z, "z no edits", 500), (&a, "a", 300), (&m, "mid", 100)] {
        fs::write(p, body).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(age))
            .unwrap();
        assert!(s.app.open_path(p));
    }
    s.app.toggle_tab_pin(0);
    let first = s.app.tabs[0].id;
    let current = s.app.tab().id;
    let text = s.app.doc().text().to_owned();
    s.app
        .sort_open_documents(Order::new(Field::Modified, false));
    let names = |s: &Desktop| {
        s.app
            .tabs
            .iter()
            .map(|tab| tab.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&s), ["z-last.rs", "m-middle.txt", "a-first.txt"]);
    assert_eq!(s.app.tab().id, current);
    assert_eq!(s.app.doc().text(), text);
    assert!(s.app.tabs[0].pinned);
    s.app.sort_open_documents(Order::new(Field::Bytes, false));
    assert_eq!(names(&s), ["z-last.rs", "a-first.txt", "m-middle.txt"]);
    s.app.move_to_other_view();
    let right = s.app.tab().id;
    s.app
        .activate_in_pane(s.app.document_index(first).unwrap(), 0);
    let left_before = s.app.pane_groups.as_ref().unwrap()[0].ids.clone();
    s.app.focus_pane(1);
    s.app.sort_open_documents(Order::new(Field::Name, true));
    assert_eq!(s.app.pane_groups.as_ref().unwrap()[0].ids, left_before);
    assert_eq!(s.app.tab().id, right);
    s.app.focus_pane(0);
    s.settle();
    s.ctx.input.push_key(Key::PageUp);
    s.shortcut("ctrl-pageup");
    assert_eq!(s.app.tab().name, "a-first.txt");
    assert_eq!(s.app.doc().cursor(), 0);
    s.ctx.input.push_key(Key::PageDown);
    s.shortcut("ctrl-pagedown");
    assert_eq!(s.app.tab().id, first);
    assert_eq!(fs::read_to_string(z).unwrap(), "z no edits");
    assert_eq!(fs::read_to_string(a).unwrap(), "a");
    assert_eq!(fs::read_to_string(m).unwrap(), "mid");
}

fn click_document_manager_button(desk: &mut Desktop, label: &str) {
    let node = desk
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find_map(|(id, n)| {
            (n.role() == cpui::accesskit::Role::Button && n.label() == Some(label)).then_some(id)
        })
        .unwrap_or_else(|| panic!("missing document manager button: {label}"));
    assert!(
        desk.ctx
            .accessibility_action(cpui::accesskit::ActionRequest {
                action: cpui::accesskit::Action::Click,
                target_tree: cpui::accesskit::TreeId::ROOT,
                target_node: node,
                data: None,
            })
    );
    desk.settle();
}

#[test]
fn open_documents_grid_sorts_then_saves_only_selected_and_confirms_close() {
    let mut s = Desktop::new(760., 570.);
    s.app.prefs.english = true;
    s.open("Zulu.txt", "zz");
    let zulu = s.app.tab().id;
    s.text("unsaved z ");
    s.open("alpha.rs", "fn main() {}");
    let alpha = s.app.tab().id;
    s.text("// saved selected\n");
    let alpha_content = s.app.doc().text().to_owned();
    s.app.open_document_manager();
    s.app.open_documents.sorting = Some(cpui::Sort::ascending(0));
    s.settle();
    s.snapshot("open-documents-manager");
    click_document_manager_button(&mut s, "Sort Tabs");
    assert_eq!(s.app.tabs[0].id, alpha);
    assert_eq!(s.app.tab().id, alpha);
    assert_eq!(s.app.open_documents.selected, [alpha].into_iter().collect());

    click_document_manager_button(&mut s, "Save Selected");
    assert_eq!(s.app.modal, Modal::OpenDocuments);
    assert_eq!(
        fs::read_to_string(s.root.path().join("alpha.rs")).unwrap(),
        alpha_content
    );
    assert_eq!(
        fs::read_to_string(s.root.path().join("Zulu.txt")).unwrap(),
        "zz"
    );
    assert!(s.app.tabs[s.app.document_index(zulu).unwrap()].dirty());

    s.app.open_documents.selected = [alpha, zulu].into_iter().collect();
    s.settle();
    click_document_manager_button(&mut s, "Close Selected");
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    assert_eq!(s.app.tabs.len(), 2);
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.tabs.len(), 2);
    assert_eq!(s.app.modal, Modal::OpenDocuments);
    assert!(s.app.tabs[s.app.document_index(zulu).unwrap()].dirty());

    s.app.open_documents.selected = [alpha].into_iter().collect();
    s.app.open_documents.focused = Some(alpha);
    s.settle();
    click_document_manager_button(&mut s, "Close Selected");
    assert_eq!(s.app.tabs.len(), 1);
    assert_eq!(s.app.tab().id, zulu);
    assert!(s.app.tab().dirty());
}

#[test]
fn open_documents_closing_a_clone_leaves_the_shared_buffer_and_undo_available() {
    let mut s = Desktop::new(920., 610.);
    s.app.prefs.english = true;
    s.open("cloned.txt", "shared text");
    let id = s.app.tab().id;
    s.text("draft ");
    let content = s.app.doc().text().to_owned();
    s.app.clone_to_other_view();
    s.app.new_tab();
    let other = s.app.tab().id;
    s.text("new in right pane");
    s.app.activate_in_pane(s.app.document_index(id).unwrap(), 1);
    s.app.open_document_manager();
    s.settle();
    assert_eq!(s.app.open_documents.pane, Some(1));
    click_document_manager_button(&mut s, "Close Selected");
    assert_eq!(s.app.modal, Modal::OpenDocuments);
    let index = s.app.document_index(id).unwrap();
    assert_eq!(s.app.tabs[index].doc.text(), content);
    assert!(s.app.tabs[index].dirty());
    assert!(s.app.pane_members(0).contains(&index));
    assert!(!s.app.pane_members(1).contains(&index));
    assert_eq!(s.app.tab().id, other);
    s.key(Key::Escape);
    s.settle();
    s.app.activate_in_pane(index, 0);
    s.settle();
    s.shortcut("mod-z");
    assert_eq!(s.app.doc().text(), "shared text");
    assert_eq!(
        fs::read_to_string(s.root.path().join("cloned.txt")).unwrap(),
        "shared text"
    );
}

fn select_editor_menu_item(s: &mut Desktop, menu: &str, item: &str) {
    for label in [menu, item] {
        let node = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find_map(|(id, n)| {
                (n.role() == cpui::accesskit::Role::MenuItem && n.label() == Some(label))
                    .then_some(id)
            })
            .unwrap_or_else(|| panic!("missing menu item: {label}"));
        assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
            action: cpui::accesskit::Action::Click,
            target_tree: cpui::accesskit::TreeId::ROOT,
            target_node: node,
            data: None,
        }));
        s.settle();
    }
}

#[test]
fn lifecycle_history_grant_and_revoke_are_real_menu_actions() {
    let mut s = Desktop::new(1040., 750.);
    s.app.prefs.english = true;
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates/plugin-sdk/examples/sample-event-history.json");
    s.app
        .plugins
        .install(&manifest, &s.app.dir.join("plugins"))
        .unwrap();
    s.settle();
    let id = "lifecycle-history-example";
    assert!(!s.app.plugins.events_granted(id));
    select_editor_menu_item(
        &mut s,
        "Plugins",
        "Lifecycle metadata permission (session only)",
    );
    let click = |s: &mut Desktop, label: &str| {
        let node = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find_map(|(id, n)| (n.label() == Some(label)).then_some(id))
            .unwrap_or_else(|| panic!("missing {label}"));
        assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
            action: cpui::accesskit::Action::Click,
            target_tree: cpui::accesskit::TreeId::ROOT,
            target_node: node,
            data: None
        }));
        s.settle();
    };
    click(
        &mut s,
        "Allow counts and last 64 event categories (no contents or paths): Lifecycle history example",
    );
    assert!(s.app.plugins.events_granted(id));
    s.app
        .doc_mut()
        .replace_range(0..0, "synthetic history fixture")
        .unwrap();
    s.settle();
    s.app.plugin_command("lifecycle-history-example.report");
    s.settle();
    assert!(s.app.tab().event_report);
    let v: serde_json::Value = serde_json::from_str(s.app.doc().text()).unwrap();
    assert_eq!(v["counts"]["document_changed"], 1);
    assert_eq!(v["recent"].as_array().unwrap().len(), 3); // edit, dirty, caret
    assert!(!s.app.doc().text().contains("synthetic history fixture"));
    select_editor_menu_item(
        &mut s,
        "Plugins",
        "Lifecycle metadata permission (session only)",
    );
    click(&mut s, "Revoke event metadata: Lifecycle history example");
    assert!(!s.app.plugins.events_granted(id));
}

#[test]
fn untitled_tab_label_and_manual_alias_preserve_documents_and_undo() {
    let mut s = Desktop::new(860., 610.);
    s.app.prefs.english = true;
    s.app.prefs.untitled_first_line = true;
    let blank_id = s.app.tab().id;
    let ordinal = s.app.untitled;
    assert_eq!(s.app.visible_tab_name(s.app.current), s.app.tab().name);
    assert!(!s.app.can_close_tab(s.app.current));
    s.shortcut("mod-w");
    assert_eq!(s.app.untitled, ordinal);
    assert_eq!(s.app.tab().id, blank_id);
    s.text("  Draft title 🦀  ");
    s.key(Key::Enter);
    s.text("Second line");
    s.settle();
    assert_eq!(s.app.visible_tab_name(s.app.current), "Draft title 🦀");
    assert!(s.app.title.contains("Draft title 🦀"));
    let original = s.app.doc().text().to_owned();
    select_editor_menu_item(&mut s, "File", "Rename…");
    assert_eq!(s.app.modal, Modal::UntitledName);
    s.app.untitled_name_input = "  Personal label  ".into();
    s.settle();
    click_document_manager_button(&mut s, "Apply");
    assert_eq!(s.app.modal, Modal::None);
    assert_eq!(s.app.visible_tab_name(s.app.current), "Personal label");
    assert_eq!(s.app.doc().text(), original);
    assert!(s.app.doc().path().is_none());
    assert!(s.app.tab().dirty());

    select_editor_menu_item(&mut s, "File", "Rename…");
    s.app.untitled_name_input = String::new();
    s.settle();
    click_document_manager_button(&mut s, "Apply");
    assert_eq!(s.app.visible_tab_name(s.app.current), "Draft title 🦀");
    assert_eq!(s.app.doc().text(), original);
    s.shortcut("mod-z");
    assert!(!s.app.doc().text().contains("Second line"));
    s.open("named.txt", "file");
    assert_eq!(s.app.visible_tab_name(s.app.current), "named.txt");
    assert!(s.app.document_index(blank_id).is_some());
    assert_eq!(
        fs::read_to_string(s.root.path().join("named.txt")).unwrap(),
        "file"
    );
    s.snapshot("untitled-labels");
}

#[test]
fn startup_blank_is_opt_in_and_recovery_preserves_custom_untitled_name() {
    let td = tempfile::tempdir().unwrap();
    let path = td.path().join("existing.txt");
    let profile = td.path().join("config");
    fs::write(&path, "existing").unwrap();
    let mut app = Editor::open(profile.clone(), false, vec![path.clone()]);
    assert_eq!(app.tabs.len(), 1);
    app.prefs.blank_tab_at_startup = true;
    app.prefs.untitled_first_line = true;
    assert!(app.save_settings());
    drop(app);

    let mut app = Editor::open(profile.clone(), false, vec![path.clone()]);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(
        app.tabs[0].doc.path().unwrap().file_name(),
        path.file_name()
    );
    assert!(app.doc().path().is_none() && !app.tab().dirty());
    app.doc_mut().insert(
        "confidential fixture draft
second line",
    );
    app.tab_mut().custom_name = Some("Recovery test alias".into());
    app.backup_dirty();
    drop(app);

    let app = Editor::open(profile, false, vec![]);
    let recovered = app
        .tabs
        .iter()
        .position(|tab| tab.doc.text().starts_with("confidential fixture draft"))
        .unwrap();
    assert_eq!(app.visible_tab_name(recovered), "Recovery test alias");
    assert!(app.tabs[recovered].dirty());
    assert_eq!(fs::read_to_string(path).unwrap(), "existing");
}

#[test]
fn copy_and_cut_without_selection_are_optional_and_keep_selected_text_working() {
    let mut s = Desktop::new(820., 560.);
    s.open(
        "selection.txt",
        "alpha
beta",
    );
    s.app.prefs.copy_cut_line = false;
    assert!(s.shortcut("mod-c").clipboard.is_none());
    assert!(s.shortcut("mod-x").clipboard.is_none());
    assert_eq!(
        s.app.doc().text(),
        "alpha
beta"
    );
    s.app.doc_mut().set_selection(0, 5).unwrap();
    assert_eq!(s.shortcut("mod-c").clipboard.as_deref(), Some("alpha"));
    assert_eq!(s.shortcut("mod-x").clipboard.as_deref(), Some("alpha"));
    assert_eq!(
        s.app.doc().text(),
        "
beta"
    );
    s.shortcut("mod-z");
    s.app.doc_mut().set_selection(0, 0).unwrap();
    s.app.prefs.copy_cut_line = true;
    assert_eq!(
        s.shortcut("mod-c").clipboard.as_deref(),
        Some(
            "alpha
"
        )
    );
    assert_eq!(
        s.shortcut("mod-x").clipboard.as_deref(),
        Some(
            "alpha
"
        )
    );
    assert_eq!(s.app.doc().text(), "beta");
    s.shortcut("mod-z");
    assert_eq!(
        s.app.doc().text(),
        "alpha
beta"
    );
    assert_eq!(
        fs::read_to_string(s.root.path().join("selection.txt")).unwrap(),
        "alpha
beta"
    );
}

#[test]
fn short_inline_recent_labels_still_open_the_exact_original_document() {
    let mut s = Desktop::new(840., 580.);
    s.app.prefs.english = true;
    s.open("alpha-中国-and-an-unrelated-tail.txt", "alpha");
    s.open("bravo.txt", "bravo");
    let path = s.root.path().join("alpha-中国-and-an-unrelated-tail.txt");
    s.app.prefs.recent_in_submenu = false;
    s.app.prefs.recent_full_path = false;
    s.app.prefs.recent_label_max = 9;
    let label = s.app.recent_file_label(&path);
    assert_eq!(&label, "alpha-中国…");
    select_editor_menu_item(&mut s, "File", &label);
    assert_eq!(s.app.doc().text(), "alpha");
    assert_eq!(s.app.doc().path().unwrap().file_name(), path.file_name());
    assert_eq!(s.app.tabs.len(), 2);
    assert_eq!(fs::read_to_string(path).unwrap(), "alpha");
    assert!(s.app.save_settings());
    let restored = Editor::open(s.app.dir.clone(), true, vec![]);
    assert!(!restored.prefs.recent_in_submenu);
    assert_eq!(restored.prefs.recent_label_max, 9);
}

#[test]
fn wrap_indent_changes_native_caret_geometry_without_changing_utf8_text() {
    use crate::preferences::WrapIndent;
    let mut s = Desktop::new(805., 565.);
    let source = format!(
        "    fn example() {{ {} }}\n",
        "中 alpha e\u{301} words ".repeat(16)
    );
    s.open("wrap.rs", &source);
    s.app.prefs.wrap = true;
    s.app.prefs.wrap_indent = WrapIndent::Default;
    s.settle();
    // Find the first position that CPUI lays onto the continuation row
    // on this font, viewport and DPI rather than fixing a line byte count.
    let first_y = s.app.tab().view.caret_xy(s.app.doc()).1;
    let mut boundary = None;
    for (i, _) in source.char_indices().skip(1) {
        s.app.doc_mut().set_selection(i, i).unwrap();
        s.frame();
        let (x, y) = s.app.tab().view.caret_xy(s.app.doc());
        if y > first_y + 4. {
            boundary = Some((i, x, y));
            break;
        }
    }
    let (position, left, row_y) = boundary.expect("long line reaches a second screen row");
    s.app.prefs.wrap_indent = WrapIndent::Align;
    s.settle();
    let align = s.app.tab().view.caret_xy(s.app.doc());
    assert!(align.0 > left + 10.);
    assert_eq!(align.1, row_y);
    let region = s.app.tab().view.rect;
    s.click(region.x + align.0 - 5., region.y + align.1 + 7.);
    assert_eq!(
        s.app.doc().cursor(),
        position,
        "clicking the visual indent lands at row start"
    );
    s.snapshot("wrapped-aligned-line");
    s.app.prefs.wrap_indent = WrapIndent::Indent;
    s.settle();
    let extra = s.app.tab().view.caret_xy(s.app.doc());
    assert!(extra.0 > align.0 + 10.);
    assert_eq!(extra.1, row_y);
    assert_eq!(s.app.doc().text(), source);
    assert!(!s.app.tab().dirty());
    assert!(s.app.save_settings());
    let p = Editor::open(s.app.dir.clone(), true, vec![]).prefs;
    assert_eq!(p.wrap_indent, WrapIndent::Indent);
}

#[test]
fn whitespace_and_line_end_markers_are_independent_and_never_change_file_bytes() {
    use crate::preferences::{CaretShape, EolMarkerStyle};
    let mut s = Desktop::new(760., 505.);
    s.app.prefs.english = true;
    s.app.prefs.caret_shape = CaretShape::Hidden;
    s.open("symbols.txt", "alpha  beta\r\nsecond line\r\n");
    s.settle();
    let pixels = |s: &mut Desktop| {
        s.settle();
        s.surface.snapshot().pixels.clone()
    };
    let normal = pixels(&mut s);
    s.app.prefs.eol_markers = true;
    let eol = pixels(&mut s);
    assert_ne!(normal, eol);
    assert!(!s.app.prefs.whitespace);
    assert!(s.app.checked(Cmd::EolMarkers));
    assert!(!s.app.checked(Cmd::Whitespace));
    s.app.prefs.eol_marker_style = EolMarkerStyle::Plain;
    let plain = pixels(&mut s);
    assert_ne!(plain, eol);
    assert_ne!(plain, normal);
    s.app.prefs.eol_markers = false;
    s.app.prefs.whitespace = true;
    let spaces = pixels(&mut s);
    assert_ne!(spaces, normal);
    assert_ne!(spaces, plain);
    assert!(s.app.checked(Cmd::SpaceMarkers));
    assert!(!s.app.checked(Cmd::EolMarkers));
    assert_eq!(
        fs::read(s.root.path().join("symbols.txt")).unwrap(),
        b"alpha  beta\r\nsecond line\r\n"
    );
    assert!(!s.app.tab().dirty());
    s.app.prefs.eol_markers = true;
    s.snapshot("whitespace-and-eol");
}

fn proof_rgb(color: cpui::Color) -> u32 {
    let channel = |v: f32| (v * 255.).round() as u32;
    (channel(color.r) << 16) | (channel(color.g) << 8) | channel(color.b)
}

#[test]
fn modern_light_menu_actual_hover_press_and_open_use_readable_opaque_fill() {
    use crate::chrome_preferences::{contrast_ratio, over_surface};
    let mut s = Desktop::new(1120., 660.);
    s.app.prefs.english = true;
    s.app.select_family("modern", false);
    s.open(
        "contrast.rs",
        "// A comment inside the selection\nfn main() { let count = 42; }",
    );
    s.settle();
    let skin = s.app.skin();
    let palette = skin.modern.unwrap();
    assert!(!skin.dark);
    assert_eq!(
        skin.ui.muted,
        over_surface(palette.title, palette.list_hover)
    );
    assert_eq!(skin.ui.muted.a, 1.);
    assert!(contrast_ratio(skin.ui.foreground, skin.ui.muted) > 10.);

    let bounds = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find_map(|(_, node)| {
            (node.label() == Some("Macro") && node.role() == cpui::accesskit::Role::MenuItem)
                .then(|| node.bounds())
                .flatten()
        })
        .expect("Macro menu bounds");
    let point = (
        ((bounds.x0 + bounds.x1) / 2.) as f32,
        ((bounds.y0 + bounds.y1) / 2.) as f32,
    );
    let painted_state = |s: &mut Desktop| {
        s.settle();
        let snap = s.surface.snapshot();
        let fill = proof_rgb(skin.ui.muted);
        let mut matches = 0;
        let mut pure_black = 0;
        for y in bounds.y0.ceil() as usize..bounds.y1.floor() as usize {
            for x in bounds.x0.ceil() as usize..bounds.x1.floor() as usize {
                let value = snap.pixels[y * snap.width as usize + x] & 0xffffff;
                matches += usize::from(value == fill);
                pure_black += usize::from(value == 0);
            }
        }
        assert!(
            matches > 140,
            "actual CPUI menu fill must be present: {matches} pixels"
        );
        assert!(pure_black < 12, "solid black is not the hover fill");
    };
    s.ctx.input.pointer = Some(point);
    painted_state(&mut s);
    s.ctx.input.pressed = true;
    s.ctx.input.down = true;
    s.frame();
    s.ctx.input.down = true;
    painted_state(&mut s);
    s.ctx.input.down = false;
    s.ctx.input.released = true;
    s.settle();
    s.ctx.input.pointer = None;
    painted_state(&mut s);
    assert!(
        s.ctx
            .accessibility()
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Start Recording"))
    );
    s.snapshot("modern-light-menu-contrast");
}

#[test]
fn modern_light_highlights_preserve_legible_syntax_or_darken_only_the_highlighted_ink() {
    use crate::chrome_preferences::{contrast_ratio, highlight_ink, over_surface};
    let mut s = Desktop::new(930., 570.);
    s.app.prefs.english = true;
    s.app.select_family("modern", false);
    s.open(
        "selection.rs",
        "// Highlighted comment and keywords stay readable.\nfn main() { let total = 42; }",
    );
    s.settle();
    let skin = s.app.skin();
    let p = skin.modern.unwrap();
    let theme = s.app.current_palette();
    for layer in [p.selection, p.inactive_selection, p.marked, p.word, p.brace] {
        let bg = over_surface(skin.paper, layer);
        for rgb in [
            theme.foreground,
            theme.comment,
            theme.keyword,
            theme.string,
            theme.number,
            theme.markup,
        ] {
            let before = cpui::Color::hex(rgb);
            let after = highlight_ink(before, bg);
            assert!(contrast_ratio(after, bg) >= 4.5);
            if contrast_ratio(before, bg) >= 4.5 {
                assert_eq!(before, after);
            }
        }
    }
    let comment = cpui::Color::hex(theme.comment);
    let bg = over_surface(skin.paper, p.selection);
    assert!(contrast_ratio(comment, bg) < 4.5);
    assert_ne!(comment, highlight_ink(comment, bg));
    let len = s.app.doc().text().len();
    s.app.doc_mut().set_selection(0, len).unwrap();
    s.snapshot("modern-light-editor-selection-contrast");
    assert!(!s.app.tab().dirty());
}

#[test]
fn vector_tab_controls_use_antialiasing_and_original_hit_targets_at_100_125_150_percent() {
    for (name, family) in [("classic", "classic"), ("modern", "modern")] {
        for (percent, scale) in [(100, 1.), (125, 1.25), (150, 1.5)] {
            let mut s = Desktop::new_at_scale(950., 510., scale);
            s.app.prefs.english = true;
            s.app.select_family(family, false);
            for n in 0..8 {
                s.open(
                    &format!("{n}-vector-tab-doc-with-room.txt"),
                    "tab shape sample",
                );
            }
            s.app.activate(0);
            s.settle();
            let strip = &s.app.tab_strip;
            let row_height = strip.geometry.row_height;
            let pane_rect = s.app.tab().view.rect;
            let y = pane_rect.y - strip.thickness() + row_height / 2.;
            let navigation = s
                .ctx
                .accessibility()
                .nodes
                .into_iter()
                .find_map(|(_, node)| {
                    (node.label() == Some("Documents"))
                        .then(|| node.bounds())
                        .flatten()
                })
                .expect("document tab bar bounds");
            let x = navigation.x1 as f32 - 12.5;
            let first = strip.hits[0];
            let base = proof_rgb(s.app.skin().track);
            let ink = proof_rgb(s.app.skin().muted);
            let snapshot = s.surface.snapshot();
            let mut distinct = std::collections::BTreeSet::new();
            for py in ((y - 6.) * scale).ceil() as usize..((y + 6.) * scale).floor() as usize {
                for px in ((x - 6.) * scale).ceil() as usize..((x + 6.) * scale).floor() as usize {
                    let rgb = snapshot.pixels[py * snapshot.width as usize + px] & 0xffffff;
                    if rgb != base && rgb != ink {
                        distinct.insert(rgb);
                    }
                }
            }
            assert!(
                distinct.len() >= 3,
                "{name} {percent}% should show vector coverage {distinct:?}"
            );
            s.snapshot(&format!("vector-tabs-{name}-{percent}"));
            let id = s.app.tab().id;
            s.click(first.x + 12., y);
            assert_eq!(s.app.tab().id, id);
            assert!(s.app.tab().pinned);
            s.click(x - 25., y);
            assert_eq!(s.app.tab().id, id, "next arrow scrolls, not switches");
            assert!(s.app.tab_strip.first > 0);
            let count = s.app.tabs.len();
            s.click(x, y);
            assert_eq!(s.app.tabs.len(), count + 1);
            let new = s.app.tab().id;
            let hit = *s
                .app
                .tab_strip
                .hits
                .iter()
                .find(|span| s.app.tabs[span.index].id == new)
                .unwrap();
            s.click(hit.x + hit.width - 12., y);
            assert!(s.app.document_index(new).is_none());
            assert_eq!(s.app.tabs.len(), count);
        }
    }
}

#[test]
fn settings_route_navigates_search_results_without_editing_the_active_document() {
    use cpui::accesskit::{Action, ActionRequest, Role, TreeId};
    fn find_node(s: &Desktop, label: &str, role: Role) -> cpui::accesskit::NodeId {
        s.ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, node)| node.label() == Some(label) && node.role() == role)
            .unwrap_or_else(|| panic!("missing {role:?}: {label}"))
            .0
    }
    let mut s = Desktop::new(640., 390.);
    s.app.prefs.english = true;
    s.text("unsaved original");
    let tab = s.app.tab().id;
    s.app.prompt(Modal::Settings);
    s.settle();
    let themes = find_node(&s, "Themes", Role::Link);
    assert!(s.ctx.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: themes,
        data: None,
    }));
    s.settle();
    assert_eq!(s.app.preference_page, 1);
    assert_eq!(s.app.modal, Modal::Settings);
    let bounds = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, node)| node.label() == Some("Search settings"))
        .unwrap()
        .1
        .bounds()
        .unwrap();
    s.click(
        ((bounds.x0 + bounds.x1) / 2.) as f32,
        ((bounds.y0 + bounds.y1) / 2.) as f32,
    );
    s.text("backup");
    s.settle();
    assert_eq!(s.app.preference_query, "backup");
    find_node(&s, "Session & backup", Role::Link);
    assert!(
        !s.ctx
            .accessibility()
            .nodes
            .into_iter()
            .any(|(_, n)| n.role() == Role::Link && n.label() == Some("Themes"))
    );
    s.key(Key::Enter);
    s.settle();
    assert_eq!(s.app.preference_page, 10);
    s.shortcut("mod-w");
    s.text("ignored without editor focus");
    assert_eq!(s.app.tab().id, tab);
    assert_eq!(s.app.doc().text(), "unsaved original");
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.modal, Modal::None);
    assert!(s.app.preference_query.is_empty());
    s.text(" kept");
    assert_eq!(s.app.doc().text(), "unsaved original kept");
}

#[test]
fn about_links_dispatch_only_the_explicit_github_destinations() {
    use cpui::accesskit::{Action, ActionRequest, TreeId};
    use notepadcp_platform::ProjectLink;
    let mut s = Desktop::new(820., 620.);
    s.app.prefs.english = true;
    crate::dialogs::TEST_PROJECT_LINK.with(|last| last.set(None));
    s.app.prompt(Modal::About);
    s.settle();
    assert_eq!(
        crate::dialogs::TEST_PROJECT_LINK.with(|last| last.get()),
        None
    );
    for (name, target, url) in [
        (
            "NotepadCP source code",
            ProjectLink::Source,
            "https://github.com/cpnotepad/notepadcp",
        ),
        (
            "Plugin development template",
            ProjectLink::PluginTemplate,
            "https://github.com/cpnotepad/plugin-template",
        ),
        (
            "Releases and downloads",
            ProjectLink::Releases,
            "https://github.com/cpnotepad/notepadcp/releases",
        ),
    ] {
        let node = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, node)| node.label() == Some(name))
            .unwrap()
            .0;
        assert!(s.ctx.accessibility_action(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: node,
            data: None,
        }));
        s.settle();
        assert_eq!(
            crate::dialogs::TEST_PROJECT_LINK.with(|last| last.take()),
            Some(target)
        );
        assert_eq!(target.url(), url);
        assert_eq!(s.app.modal, Modal::About);
    }
    s.snapshot("settings-modern-about");
}

#[test]
fn settings_themes_show_all_swatches_at_minimum_width_and_at_desktop_size() {
    use cpui::{Appearance, Color};
    for (w, h, dark, suffix) in [
        (420., 580., false, "420-light"),
        (640., 390., false, "640-light"),
        (1180., 820., false, "1180-light"),
        (1180., 820., true, "1180-dark"),
    ] {
        let mut s = Desktop::new(w, h);
        s.app.prefs.english = true;
        s.app.select_family("modern", dark);
        s.app.select_mode(crate::theme::Mode::System);
        s.ctx.set_system_dark(dark);
        s.app.preference_page = 1;
        s.app.prompt(Modal::Settings);
        s.settle();
        assert_eq!(s.ctx.appearance(), Appearance::System);
        let output = s.surface.snapshot();
        let mut swatches = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .filter(|(_, n)| n.label() == Some("Palette preview"))
            .map(|(_, n)| n.bounds().expect("visible palette"))
            .collect::<Vec<_>>();
        swatches.sort_by(|a, b| a.y0.total_cmp(&b.y0));
        assert_eq!(swatches.len(), 2);
        for (preview, mode) in swatches.into_iter().zip([false, true]) {
            assert!(preview.x0 >= 0. && preview.x1 <= w as f64 && preview.width() >= 93.);
            assert!(preview.y0 >= 0. && preview.y1 <= h as f64);
            let palette = s.app.current_family(mode).palette(mode);
            for (i, expected) in [
                palette.background,
                palette.foreground,
                palette.keyword,
                palette.accent,
            ]
            .into_iter()
            .enumerate()
            {
                let x = preview.x0 as usize + 9 + i * 24;
                let y = preview.y0 as usize + 8;
                let pixel = output.pixels[output.width as usize * y + x] & 0xffffff;
                assert_eq!(
                    Color::hex(pixel),
                    Color::hex(expected),
                    "missing palette swatch {i} in {suffix}"
                );
            }
        }
        s.snapshot(&format!("settings-modern-themes-{suffix}"));
        if suffix == "1180-light" {
            s.app.preference_page = 0;
            s.snapshot("settings-modern-general-1180-light");
        }
    }
}

#[test]
fn status_grip_resizes_both_axes_without_stealing_the_overwrite_toggle() {
    use cpui::CursorIcon;
    let (w, h) = (840., 580.);
    for (scale, dark) in [(1., false), (1.25, true), (1.5, false)] {
        let mut s = Desktop::new_at_scale(w, h, scale);
        s.app.prefs.english = true;
        s.app.prefs.status = true;
        s.app.select_mode(crate::theme::Mode::System);
        s.ctx.set_system_dark(dark);
        s.settle();
        let grip = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| n.label() == Some("Resize window"))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let ins = s
            .app
            .status_hit
            .iter()
            .find(|entry| entry.2 == Modal::None)
            .unwrap();
        let ins_x = (ins.0 + ins.1) / 2.;
        assert!((ins.1 - (w - 20.)).abs() < 1.);
        assert!(grip.width() >= 19.);
        s.snapshot(&format!("window-grip-{}", (scale * 100.) as u32));
        s.ctx.input.pointer = Some((w - 7., h - 9.));
        assert_eq!(s.frame().cursor, CursorIcon::ResizeNwse);
        s.ctx.input.pressed = true;
        s.ctx.input.down = true;
        assert_eq!(s.frame().window_size, None);
        s.ctx.input.pointer = Some((w + 59., h + 47.));
        let out = s.frame();
        assert_eq!(out.cursor, CursorIcon::ResizeNwse);
        assert_eq!(out.window_size, Some((w + 66., h + 56.)));
        s.ctx.input.pointer = Some((10., 10.));
        assert_eq!(s.frame().window_size, Some(crate::MIN_WINDOW));
        s.ctx.input.pointer = Some((w - 27., h - 49.));
        assert_eq!(s.frame().window_size, Some((w - 20., h - 40.)));
        s.ctx.input.pointer = Some((ins_x, h - 10.));
        s.ctx.input.down = false;
        s.ctx.input.released = true;
        assert_eq!(s.frame().window_size, None);
        assert!(!s.app.doc().overwrite());
        s.click(ins_x, h - 10.);
        assert!(s.app.doc().overwrite());
        s.click(w - 7., h - 9.);
        assert!(s.app.doc().overwrite());
        assert_eq!(s.app.modal, Modal::None);
    }
}

#[test]
fn status_grip_obeys_window_mode_and_modal_boundaries() {
    let mut s = Desktop::new(820., 560.);
    s.app.prefs.english = true;
    s.app.prefs.status = true;
    let visible = |s: &mut Desktop| {
        s.settle();
        s.ctx
            .accessibility()
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Resize window"))
    };
    assert!(visible(&mut s));
    s.ctx.set_window_maximized(true);
    assert!(!visible(&mut s));
    assert_eq!(s.app.status_hit[0].1, 820.);
    s.ctx.set_window_maximized(false);
    s.app.fullscreen = true;
    assert!(!visible(&mut s));
    s.app.fullscreen = false;
    s.app.prefs.status = false;
    assert!(!visible(&mut s));
    s.app.prefs.status = true;
    assert!(visible(&mut s));
    s.ctx.input.pointer = Some((812., 552.));
    s.frame();
    s.ctx.input.pressed = true;
    s.ctx.input.down = true;
    s.frame();
    s.ctx.set_window_focused(false);
    s.ctx.input.pointer = Some((790., 510.));
    assert_eq!(s.frame().window_size, None);
    s.ctx.input.down = false;
    s.ctx.input.released = true;
    s.frame();
    s.ctx.set_window_focused(true);
    s.app.prompt(Modal::About);
    s.settle();
    s.ctx.input.pointer = Some((812., 552.));
    s.ctx.input.pressed = true;
    s.ctx.input.down = true;
    s.frame();
    s.ctx.input.pointer = Some((740., 490.));
    assert_eq!(s.frame().window_size, None);
}

#[test]
fn about_shows_the_bundled_window_icon_in_both_languages() {
    for (english, dark, width, height) in [(true, false, 820., 620.), (false, true, 640., 390.)] {
        let mut s = Desktop::new(width, height);
        s.app.prefs.english = english;
        s.app.select_mode(crate::theme::Mode::System);
        s.ctx.set_system_dark(dark);
        s.settle();
        s.shortcut("f1");
        assert_eq!(s.app.modal, Modal::About);
        s.settle();
        let label = if english {
            "NotepadCP icon"
        } else {
            "NotepadCP 图标"
        };
        let dialog_title = if english {
            "About NotepadCP"
        } else {
            "关于 NotepadCP"
        };
        let nodes = s.ctx.accessibility().nodes;
        assert!(
            nodes.iter().any(|(_, n)| {
                n.role() == cpui::accesskit::Role::Dialog && n.label() == Some(dialog_title)
            }),
            "About dialog must retain its accessible name"
        );
        assert!(
            !nodes.iter().any(|(_, n)| {
                n.role() == cpui::accesskit::Role::Heading && n.label() == Some(dialog_title)
            }),
            "About dialog must not render a redundant visible dialog title"
        );
        assert!(
            nodes.iter().any(|(_, n)| {
                n.role() == cpui::accesskit::Role::Heading && n.label() == Some("NotepadCP")
            }),
            "About dialog must keep the visible app name heading"
        );
        let icon = &nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .unwrap()
            .1;
        assert_eq!(icon.role(), cpui::accesskit::Role::Image);
        let at = icon.bounds().unwrap();
        assert_eq!((at.width(), at.height()), (44., 44.));
        assert!(at.x0 >= 0. && at.y0 >= 0. && at.x1 <= width as f64 && at.y1 <= height as f64);
        let done = if english { "Done" } else { "完成" };
        let button = nodes
            .iter()
            .find(|(_, node)| node.label() == Some(done))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        assert!(
            button.y1 <= (height - 16.) as f64,
            "Done must be in view: {button:?}"
        );
        s.snapshot(if english {
            "about-en-light"
        } else {
            "about-zh-dark-min"
        });
        s.key(Key::Escape);
        assert_eq!(s.app.modal, Modal::None);
    }
}
#[test]
fn about_details_scroll_without_moving_the_completion_button() {
    let mut s = Desktop::new(640., 350.);
    s.app.prefs.english = false;
    // Exercise overflowing details even on platforms without the Windows
    // updater's larger About section.
    s.app.message = "关于 NotepadCP 的详细状态信息。".repeat(24);
    s.app.prompt(Modal::About);
    // Compare settled layouts, not the subpixel offset of the opening animation.
    for _ in 0..9 {
        s.frame();
    }
    let done_bounds = |s: &Desktop| {
        s.ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| n.label() == Some("完成") && n.role() == cpui::accesskit::Role::Button)
            .and_then(|(_, n)| n.bounds())
            .expect("accessible completion button")
    };
    let icon_bounds = |s: &Desktop| {
        s.ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| n.label() == Some("NotepadCP 图标"))
            .and_then(|(_, n)| n.bounds())
    };
    let before = done_bounds(&s);
    assert!(
        before.y1 <= 334.,
        "Done must keep the bottom margin: {before:?}"
    );
    let icon = icon_bounds(&s).expect("logo initially visible");
    s.ctx.input.pointer = Some((icon.x0 as f32 + 12., icon.y0 as f32 + 12.));
    s.frame();
    s.ctx.input.scroll = 400.;
    s.frame();
    s.settle();
    assert!(
        icon_bounds(&s).is_none_or(|after| after.y0 < icon.y0),
        "details should scroll"
    );
    assert_eq!(done_bounds(&s), before);
    s.click(
        ((before.x0 + before.x1) / 2.) as f32,
        ((before.y0 + before.y1) / 2.) as f32,
    );
    assert_eq!(s.app.modal, Modal::None);
}

#[test]
fn minimizing_preserves_unsaved_text_undo_and_split_view_state() {
    let mut desktop = Desktop::new(960., 640.);
    let editor = &mut desktop.app;
    assert!(editor.background_memory_delay().is_some());
    editor.doc_mut().insert("unsaved text\nsecond line");
    editor.doc_mut().set_selection(1, 5).unwrap();
    editor.clone_to_other_view();
    let tab = editor.tab_mut();
    tab.view.y = 210.;
    tab.view.reveal = false;
    let clone = tab.clone_view.as_mut().expect("active clone view");
    clone.view.y = 495.;
    clone.view.reveal = false;
    let revision = tab.doc.revision();
    editor.trim_background_memory();
    let tab = editor.tab_mut();
    assert!(tab.doc.is_dirty());
    assert_eq!(tab.doc.text(), "unsaved text\nsecond line");
    assert_eq!(tab.doc.revision(), revision);
    assert_eq!((tab.view.y, tab.view.reveal), (210., false));
    let clone = tab.clone_view.as_ref().unwrap();
    assert_eq!((clone.view.y, clone.view.reveal), (495., false));
    assert!(tab.doc.undo());
    assert_eq!(tab.doc.text(), "");
    editor.prefs.reduce_memory_when_minimized = false;
    assert!(editor.background_memory_delay().is_none());
}

#[test]
fn native_quit_restores_fresh_drafts_and_only_reattaches_unchanged_files() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("profile");
    let unchanged = root.path().join("unchanged.txt");
    let changed = root.path().join("changed.txt");
    let missing = root.path().join("missing.txt");
    for path in [&unchanged, &changed, &missing] {
        fs::write(path, "original\n").unwrap();
    }
    fs::create_dir(&profile).unwrap();
    // An old settings file does not have the new key. Independent crash backup
    // can be off without losing drafts on an explicit, successful exit.
    fs::write(profile.join("preferences.json"), br#"{"recover":false}"#).unwrap();
    let mut editor = Editor::open(
        profile.clone(),
        false,
        vec![unchanged.clone(), changed.clone(), missing.clone()],
    );
    assert!(editor.prefs.restore_drafts_on_exit && !editor.prefs.recover);
    for (idx, text) in ["safe draft ", "external draft ", "deleted draft "]
        .into_iter()
        .enumerate()
    {
        editor.activate(idx);
        editor.doc_mut().insert(text);
    }
    editor.new_tab();
    editor.doc_mut().insert("无标题草稿\nlast keystroke");
    editor.tab_mut().custom_name = Some("Draft title".into());
    assert!(!profile.join("recovery").exists());
    assert!(editor.close_requested(Window::MAIN));
    assert!(editor.closing);
    assert_eq!(editor.modal, Modal::None);
    assert!(
        crate::persistence::recovered(&profile, false).is_empty(),
        "a running editor still owns its drafts"
    );
    for path in [&unchanged, &changed, &missing] {
        assert_eq!(fs::read_to_string(path).unwrap(), "original\n");
    }
    drop(editor);
    fs::write(&changed, "external edit\n").unwrap();
    fs::remove_file(&missing).unwrap();

    let unchanged = unchanged.canonicalize().unwrap();
    let changed = changed.canonicalize().unwrap();
    let missing = unchanged.parent().unwrap().join("missing.txt");
    let mut restored = Editor::open(profile.clone(), false, vec![]);
    let idx = restored
        .tabs
        .iter()
        .position(|tab| tab.doc.path() == Some(unchanged.as_path()))
        .unwrap();
    let named = &restored.tabs[idx];
    assert!(named.dirty());
    assert_eq!(named.doc.text(), "safe draft original\n");
    assert_eq!(
        restored
            .tabs
            .iter()
            .filter(|tab| tab.doc.path() == Some(unchanged.as_path()))
            .count(),
        1
    );
    assert_eq!(
        restored
            .tabs
            .iter()
            .find(|tab| tab.doc.path() == Some(changed.as_path()))
            .unwrap()
            .doc
            .text(),
        "external edit\n"
    );
    for (path, text) in [(&changed, "external draft "), (&missing, "deleted draft ")] {
        let recovered = restored
            .tabs
            .iter()
            .find(|tab| tab.doc.recovery_source() == Some(path.as_path()))
            .unwrap();
        assert!(recovered.doc.path().is_none() && recovered.dirty());
        assert!(recovered.doc.text().starts_with(text));
    }
    let untitled = restored
        .tabs
        .iter()
        .find(|tab| tab.custom_name.as_deref() == Some("Draft title"))
        .unwrap();
    assert_eq!(untitled.doc.text(), "无标题草稿\nlast keystroke");
    assert!(untitled.dirty());

    // The normal disk conflict protection remains in effect after reattachment.
    restored.activate(idx);
    fs::write(&unchanged, "edit after restart").unwrap();
    assert!(restored.doc_mut().save().is_err());
    assert_eq!(fs::read_to_string(unchanged).unwrap(), "edit after restart");
    assert_eq!(fs::read_to_string(changed).unwrap(), "external edit\n");
    assert!(!missing.exists());
}

#[test]
fn file_menu_quit_recovers_latest_edits_and_named_save_works_after_restart() {
    let mut s = Desktop::new(1024., 690.);
    let profile = s.app.dir.clone();
    let path = s.root.path().join("working.txt");
    fs::write(&path, "original").unwrap();
    s.app = Editor::open(profile.clone(), false, vec![path.clone()]);
    s.app.prefs.english = true;
    s.text("first ");
    s.app.backup_dirty();
    let snapshot = s.app.tab().snapshot.clone().unwrap();
    assert!(snapshot.is_file());
    // The new close path must checkpoint the current revision even if the
    // already-recorded backup was removed externally.
    fs::remove_file(snapshot).unwrap();
    s.text("latest ");
    select_editor_menu_item(&mut s, "File", "Exit");
    assert!(s.app.closing && s.app.modal == Modal::None);
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    drop(std::mem::replace(
        &mut s.app,
        Editor::open(profile.clone(), true, vec![]),
    ));
    s.app = Editor::open(profile.clone(), false, vec![]);
    assert_eq!(
        s.app.doc().path(),
        Some(path.canonicalize().unwrap().as_path())
    );
    assert_eq!(s.app.doc().text(), "first latest original");
    s.shortcut("mod-s");
    assert!(!s.app.tab().dirty());
    assert!(s.app.tab().snapshot.is_none());
    assert_eq!(fs::read_to_string(path).unwrap(), "first latest original");
    assert!(crate::persistence::recovered(&profile, true).is_empty());
}

#[test]
fn opt_out_setting_persists_and_keeps_existing_close_confirmation() {
    use cpui::accesskit::{Action, ActionRequest, Role, TreeId};
    let mut s = Desktop::new(1024., 690.);
    let profile = s.app.dir.clone();
    s.app = Editor::open(profile.clone(), false, vec![]);
    s.app.prefs.english = true;
    s.text("keep this draft");
    assert!(s.app.prefs.restore_drafts_on_exit);
    // A tab-close request is not the same as quitting the editor.
    s.shortcut("mod-w");
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    s.key(Key::Escape);
    s.app.prompt(Modal::Settings);
    s.app.preference_page = 10;
    s.settle();
    let toggle = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, node)| {
            node.role() == Role::Switch && node.label() == Some("Keep unsaved drafts on exit")
        })
        .expect("draft recovery preference")
        .0;
    assert!(s.ctx.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: toggle,
        data: None,
    }));
    s.settle();
    assert!(!s.app.prefs.restore_drafts_on_exit);
    s.key(Key::Escape);
    s.settle();
    assert!(!s.app.close_requested(Window::MAIN));
    s.settle();
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    assert!(!s.app.exit_draft_failed);
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.doc().text(), "keep this draft");
    assert!(s.app.save_settings());
    assert!(
        !Editor::open(profile, true, vec![])
            .prefs
            .restore_drafts_on_exit
    );
}

#[test]
fn failed_exit_checkpoint_keeps_every_unsaved_buffer_in_the_editor() {
    let mut s = Desktop::new(960., 590.);
    let profile = s.app.dir.clone();
    s.app = Editor::open(profile.clone(), false, vec![]);
    s.app.prefs.recover = false;
    s.text("first unsaved buffer");
    s.shortcut("mod-n");
    s.text("second unsaved buffer");
    let recovery = profile.join("recovery");
    fs::create_dir_all(&recovery).unwrap();
    let failed_dest = recovery.join(format!(
        "recovery-{}-{}.json",
        s.app.session_key,
        s.app.tab().id
    ));
    fs::create_dir(&failed_dest).unwrap();

    assert!(!s.app.close_requested(Window::MAIN));
    s.settle();
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    assert!(s.app.exit_draft_failed && !s.app.closing);
    assert_eq!(s.app.tabs[0].doc.text(), "first unsaved buffer");
    assert_eq!(s.app.tabs[1].doc.text(), "second unsaved buffer");
    assert!(s.app.tabs[0].snapshot.as_ref().unwrap().is_file());
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.modal, Modal::None);
    assert!(!s.app.exit_draft_failed && !s.app.closing);

    fs::remove_dir(failed_dest).unwrap();
    assert!(s.app.close_requested(Window::MAIN));
    drop(std::mem::replace(
        &mut s.app,
        Editor::open(profile.clone(), true, vec![]),
    ));
    let restored = Editor::open(profile, false, vec![]);
    assert!(
        restored
            .tabs
            .iter()
            .any(|tab| tab.doc.text() == "first unsaved buffer")
    );
    assert!(
        restored
            .tabs
            .iter()
            .any(|tab| tab.doc.text() == "second unsaved buffer")
    );
}

#[test]
fn two_editor_instances_keep_both_drafts_without_claiming_the_same_file_twice() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("profile");
    let path = root.path().join("shared.txt");
    fs::write(&path, "shared original").unwrap();
    let path = path.canonicalize().unwrap();
    let mut first = Editor::open(profile.clone(), false, vec![path.clone()]);
    let mut second = Editor::open(profile.clone(), false, vec![path.clone()]);
    first.doc_mut().insert("editor one: ");
    second.doc_mut().insert("editor two: ");
    assert!(first.close_requested(Window::MAIN));
    assert!(second.close_requested(Window::MAIN));
    drop(first);
    drop(second);
    let restored = Editor::open(profile, false, vec![]);
    assert_eq!(
        restored
            .tabs
            .iter()
            .filter(|tab| tab.doc.path() == Some(path.as_path()))
            .count(),
        1
    );
    let edits: std::collections::BTreeSet<_> = restored
        .tabs
        .iter()
        .filter(|tab| tab.dirty())
        .map(|tab| tab.doc.text())
        .collect();
    assert_eq!(
        edits,
        std::collections::BTreeSet::from([
            "editor one: shared original",
            "editor two: shared original"
        ])
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "shared original");
}

#[test]
fn exit_draft_survives_a_fresh_editor_process_and_no_session_does_not_consume_it() {
    use std::process::Command;
    const PROFILE: &str = "NOTEPADCP_EXIT_DRAFT_TEST_PROFILE";
    const PHASE: &str = "NOTEPADCP_EXIT_DRAFT_TEST_PHASE";
    const TEST: &str =
        "tests::exit_draft_survives_a_fresh_editor_process_and_no_session_does_not_consume_it";
    const DRAFT: &str = "Draft local only: ";

    if let Some(profile) = std::env::var_os(PROFILE) {
        let profile = PathBuf::from(profile);
        let path = profile.parent().unwrap().join("original.txt");
        match std::env::var(PHASE).unwrap().as_str() {
            "quit" => {
                let mut editor = Editor::open(profile, false, vec![path]);
                editor.prefs.recover = false;
                editor.doc_mut().insert(DRAFT);
                assert!(editor.close_requested(Window::MAIN));
                assert!(editor.closing);
                assert_eq!(editor.modal, Modal::None);
            }
            "no-session" => {
                let mut editor = Editor::open(profile, true, vec![]);
                assert_eq!(editor.doc().text(), "");
                editor.doc_mut().insert("temporary separate instance");
                assert!(!editor.close_requested(Window::MAIN));
                assert!(!editor.closing);
            }
            "recover" => {
                let editor = Editor::open(profile, false, vec![]);
                assert_eq!(
                    editor.doc().path(),
                    Some(path.canonicalize().unwrap().as_path())
                );
                assert_eq!(editor.doc().text(), format!("{DRAFT}disk bytes"));
                assert!(editor.doc().is_dirty());
                let idx = editor.current;
                assert!(editor.tabs[idx].snapshot.as_ref().unwrap().exists());
            }
            other => panic!("unrecognized test phase {other}"),
        }
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("original.txt");
    fs::write(&path, "disk bytes").unwrap();
    for phase in ["quit", "no-session", "recover"] {
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--test-threads=1"])
            .env(PROFILE, root.path().join("config"))
            .env(PHASE, phase)
            .output()
            .unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "test phase {phase}: {} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr),
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "disk bytes");
    }
}

#[test]
fn language_menu_creates_and_applies_user_rules_through_native_dialogs() {
    use cpui::accesskit::{Action, ActionData, ActionRequest, Role, TreeId};

    let mut s = Desktop::new(1110., 710.);
    s.app.prefs.english = true;
    s.open("work.example", "begin => <% set 25 %> 17 # note");
    s.settle();
    for label in [
        "Language",
        "User Defined Language",
        "Manage User Defined Languages…",
    ] {
        let (target, _) = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| n.role() == Role::MenuItem && n.label() == Some(label))
            .unwrap_or_else(|| panic!("missing language menu item: {label}"));
        assert!(s.ctx.accessibility_action(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: target,
            data: None,
        }));
        s.settle();
    }
    assert_eq!(s.app.modal, Modal::UserLanguages);
    click_accessible_button(&mut s, "New Language…");
    assert_eq!(s.app.modal, Modal::EditUserLanguage);
    for (section, label, value) in [
        ("General", "Language name", "Example"),
        ("General", "Filename extensions", ".example"),
        ("Keywords", "Keywords", "begin"),
        ("Comments & Numbers", "Line comment delimiters", "#"),
        ("Operators & Delimiters", "Operators", "=>"),
        ("Operators & Delimiters", "Delimiter starts", "<%"),
        ("Operators & Delimiters", "Delimiter ends", "%>"),
    ] {
        let (tab, _) = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| n.role() == Role::Tab && n.label() == Some(section))
            .unwrap_or_else(|| panic!("missing native language rule tab: {section}"));
        assert!(s.ctx.accessibility_action(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: tab,
            data: None,
        }));
        s.settle();
        let (target, _) = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| {
                matches!(n.role(), Role::TextInput | Role::MultilineTextInput)
                    && n.label() == Some(label)
            })
            .unwrap_or_else(|| panic!("missing rule input: {label}"));
        assert!(s.ctx.accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: target,
            data: Some(ActionData::Value(value.into())),
        }));
        s.settle();
    }
    s.snapshot("user-language-operators-and-delimiters");
    click_accessible_button(&mut s, "Save Rule");
    assert_eq!(s.app.modal, Modal::UserLanguages);
    assert!(
        s.app.user_languages.error.is_empty(),
        "{}",
        s.app.user_languages.error
    );
    click_accessible_button(&mut s, "Apply to This Tab");
    assert_eq!(s.app.modal, Modal::None);
    let id = s.app.tab().lang(&s.app.plugins);
    assert_eq!(s.app.syntax_name(id), "Example");
    assert!(s.app.tab().syntax.iter().any(|h| {
        h.kind == notepadcp_plugins::TokenKind::Keyword
            && &s.app.doc().text()[h.range.clone()] == "begin"
    }));
    for (kind, text) in [
        (notepadcp_plugins::TokenKind::Operator, "=>"),
        (notepadcp_plugins::TokenKind::String, "<% set 25 %>"),
        (notepadcp_plugins::TokenKind::Number, "17"),
        (notepadcp_plugins::TokenKind::Comment, "# note"),
    ] {
        assert!(
            s.app
                .tab()
                .syntax
                .iter()
                .any(|h| { h.kind == kind && &s.app.doc().text()[h.range.clone()] == text }),
            "{kind:?} {text}"
        );
    }
    assert!(!s.app.doc().is_dirty());
    assert_eq!(
        fs::read_to_string(s.root.path().join("work.example")).unwrap(),
        "begin => <% set 25 %> 17 # note"
    );
    s.snapshot("user-defined-language-highlighting");
}

#[test]
fn language_rule_pages_are_keyboard_navigable_in_a_narrow_dialog() {
    use cpui::accesskit::{Action, ActionRequest, Role, TreeId};

    let mut s = Desktop::new(510., 485.);
    s.app.prefs.english = true;
    s.app.prompt(Modal::UserLanguages);
    s.settle();
    click_accessible_button(&mut s, "New Language…");
    assert_eq!(s.app.modal, Modal::EditUserLanguage);

    let (tabs, _) = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, node)| {
            node.role() == Role::TabList && node.label() == Some("Language rule sections")
        })
        .expect("labeled native tab list");
    assert!(s.ctx.accessibility_action(ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node: tabs,
        data: None,
    }));
    s.settle();

    for (key, field) in [
        (Key::Right, "Keywords"),
        (Key::End, "Operators"),
        (Key::Left, "Line comment delimiters"),
        (Key::Home, "Language name"),
    ] {
        assert_eq!(s.ctx.accessibility().focus, tabs);
        s.key(key);
        s.settle();
        assert!(
            s.ctx.accessibility().nodes.iter().any(|(_, node)| {
                matches!(node.role(), Role::TextInput | Role::MultilineTextInput)
                    && node.label() == Some(field)
            }),
            "tab key {key:?} should reveal {field}"
        );
    }
    assert_eq!(s.app.modal, Modal::EditUserLanguage);
}

#[test]
fn menu_quick_action_vectors_keep_accessibility_and_coverage_across_themes_and_dpi() {
    use cpui::accesskit::Role;

    for (family, dark) in [
        ("classic", false),
        ("classic", true),
        ("modern", false),
        ("modern", true),
    ] {
        for (percent, scale) in [(100, 1.), (125, 1.25), (150, 1.5)] {
            let mut s = Desktop::new_at_scale(930., 545., scale);
            s.app.prefs.english = true;
            s.app.select_family(family, dark);
            s.open("first.txt", "first");
            s.open("second.txt", "second");
            s.settle();
            let pixels = s.surface.snapshot();
            for name in [
                "New Document",
                "List Open Documents",
                "Close Current Document",
            ] {
                let bounds = s
                    .ctx
                    .accessibility()
                    .nodes
                    .into_iter()
                    .find_map(|(_, n)| {
                        (n.role() == Role::Button && n.label() == Some(name))
                            .then(|| n.bounds())
                            .flatten()
                    })
                    .unwrap_or_else(|| panic!("missing quick action {name}"));
                assert!(
                    (bounds.x1 - bounds.x0 - 22.).abs() < 0.1,
                    "{family} {dark} {percent}% {name} hit rect {bounds:?}"
                );
                let x = ((bounds.x0 + bounds.x1) / 2.) as f32;
                let y = ((bounds.y0 + bounds.y1) / 2.) as f32;
                let mut tones = std::collections::BTreeSet::new();
                for py in ((y - 6.) * scale).ceil() as usize..((y + 6.) * scale).floor() as usize {
                    for px in
                        ((x - 6.) * scale).ceil() as usize..((x + 6.) * scale).floor() as usize
                    {
                        tones.insert(pixels.pixels[py * pixels.width as usize + px] & 0xffffff);
                    }
                }
                assert!(
                    tones.len() >= 4,
                    "{family} {dark} {percent}% {name} lacks antialiased coverage: {tones:?}"
                );
            }
            click_accessible_button(&mut s, "List Open Documents");
            assert!(s.ctx.accessibility().nodes.iter().any(|(_, node)| {
                node.role() == Role::MenuItemCheckBox && node.label() == Some("first.txt")
            }));
            s.key(Key::Escape);
            s.settle();
            let count = s.app.tabs.len();
            click_accessible_button(&mut s, "New Document");
            assert_eq!(s.app.tabs.len(), count + 1);
            click_accessible_button(&mut s, "Close Current Document");
            assert_eq!(s.app.tabs.len(), count);
            if (family == "classic" && !dark) || (family == "modern" && dark) {
                s.snapshot(&format!("quick-menu-vectors-{family}-{percent}"));
            }
        }
    }
}

#[test]
fn markdown_presets_switch_real_editor_colors_from_language_menu_without_retheming_other_tabs() {
    use crate::{
        chrome_preferences::{contrast_ratio, highlight_ink, over_surface},
        markdown::Preset,
    };
    use cpui::{
        Color,
        accesskit::{Action, ActionRequest, Role, TreeId},
    };
    use notepadcp_plugins::TokenKind;

    fn click_menu(s: &mut Desktop, label: &str) {
        let (target, _) = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| {
                matches!(n.role(), Role::MenuItem | Role::MenuItemCheckBox)
                    && n.label() == Some(label)
            })
            .unwrap_or_else(|| panic!("missing menu item {label}"));
        assert!(s.ctx.accessibility_action(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: target,
            data: None,
        }));
        s.settle();
    }

    let mut s = Desktop::new(1120., 710.);
    s.app.prefs.english = true;
    s.app.prefs.current_line = Some(crate::preferences::CurrentLine::Background);
    s.app.select_mode(crate::theme::Mode::System);
    let source = "\n# HEADING AND SECTION\nPlain text with `inline code` and 42\n<!-- comment -->\n[Usage](docs/usage.md) and ![Image](assets/app.png)\n- **Strong** and *emphasis* / ~~struck~~\n> Quoted source\n";
    s.open("README.md", source);
    let markdown = s.app.current;
    s.open("other.rs", "fn other() {}\n");
    let rust = s.app.current;
    s.app.activate(markdown);
    let canonical_spans = |s: &Desktop| {
        s.app
            .tab()
            .syntax
            .iter()
            .map(|h| (h.kind, h.range.clone()))
            .collect::<Vec<_>>()
    };
    let rgb = |c: Color| {
        let channel = |v: f32| (v * 255.).round() as u32;
        channel(c.r) << 16 | channel(c.g) << 8 | channel(c.b)
    };
    let pixel = |s: &Desktop, x: usize, y: usize| {
        let image = s.surface.snapshot();
        image.pixels[y * image.width as usize + x] & 0xffffff
    };
    let status_text = |s: &Desktop, label: &str| {
        assert!(
            s.ctx
                .accessibility()
                .nodes
                .into_iter()
                .any(|(_, n)| n.label() == Some(label))
        );
    };
    for (system_dark, preset) in [(false, Preset::Dark), (true, Preset::Light)] {
        s.ctx.set_system_dark(system_dark);
        s.settle();
        let app_skin = s.app.skin();
        assert_eq!(app_skin.dark, system_dark);
        assert_eq!(s.app.tab().lang(&s.app.plugins), "markdown");
        assert_eq!(s.app.tab().language, None);
        let automatic = s.app.markdown_document_palette(s.app.tab()).unwrap().0;
        assert_eq!(automatic.dark, system_dark);
        assert_eq!(pixel(&s, 370, 430), rgb(automatic.paper));
        assert_eq!(pixel(&s, 390, 701), rgb(app_skin.status));
        let spans = canonical_spans(&s);
        for kind in [
            TokenKind::MarkdownHeading,
            TokenKind::String,
            TokenKind::Comment,
            TokenKind::MarkdownLink,
            TokenKind::MarkdownDestination,
            TokenKind::MarkdownStrong,
            TokenKind::MarkdownEmphasis,
            TokenKind::MarkdownStrike,
            TokenKind::MarkdownMarker,
        ] {
            assert!(spans.iter().any(|(token, _)| *token == kind));
        }

        click_menu(&mut s, "Language");
        click_menu(&mut s, &preset.menu_label(true));
        s.key(Key::Escape); // CPUI keeps checkable menu items open.
        s.settle();
        assert_eq!(s.app.tab().markdown_preset(&s.app.plugins), Some(preset));
        assert_eq!(s.app.tab().lang(&s.app.plugins), "markdown");
        assert_eq!(canonical_spans(&s), spans);
        let (skin, t) = s.app.markdown_document_palette(s.app.tab()).unwrap();
        let t = *t;
        let palette = skin.modern.unwrap();
        assert_ne!(skin.dark, system_dark);
        assert_eq!(pixel(&s, 370, 430), rgb(skin.paper));
        assert_eq!(pixel(&s, 390, 701), rgb(app_skin.status));
        status_text(&s, &format!("Status bar: {}", preset.label(true)));
        assert_eq!(s.app.skin().dark, system_dark);

        let bounds = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find_map(|(_, n)| {
                (n.role() == Role::MultilineTextInput && n.label() == Some("README.md"))
                    .then(|| n.bounds())
                    .flatten()
            })
            .unwrap();
        let line_height = s.app.tab().view.line_height();
        let heading_y = bounds.y0 as usize + line_height.ceil() as usize;
        let count_ink = |s: &Desktop, ink: Color| {
            let ink = rgb(ink);
            let near = |observed: u32| {
                [0, 8, 16]
                    .into_iter()
                    .all(|shift| ((observed >> shift) & 255).abs_diff((ink >> shift) & 255) <= 4)
            };
            (heading_y..heading_y + line_height.ceil() as usize)
                .flat_map(|y| (44..240).map(move |x| (x, y)))
                .filter(|&(x, y)| near(pixel(s, x, y)))
                .count()
        };
        let markup = preset.inks()[0];
        let unselected = highlight_ink(markup, skin.paper);
        assert!(contrast_ratio(unselected, skin.paper) >= 4.5);
        assert!(
            count_ink(&s, unselected) > 10,
            "the rendered heading should have its Markdown ink"
        );

        let end = source[1..].find('\n').unwrap() + 1;
        s.click(300., 430.);
        assert!(s.app.tab().view.focused);
        s.app.doc_mut().set_selection(1, end).unwrap();
        s.settle();
        let line = over_surface(skin.paper, palette.line_highlight);
        let selection = over_surface(line, palette.selection);
        let selected = highlight_ink(markup, selection);
        assert!(contrast_ratio(selected, selection) >= 4.5);
        assert!(
            count_ink(&s, selection) > 24,
            "selection is actually drawn over the new editor background"
        );
        assert!(
            count_ink(&s, selected) > 10,
            "selected Markdown remains legible"
        );
        for under in [skin.paper, line] {
            for layer in [
                palette.selection,
                palette.inactive_selection,
                palette.marked,
                palette.word,
                palette.brace,
            ] {
                let bg = over_surface(under, layer);
                for fg in [t.foreground, t.markup, t.string, t.number, t.comment] {
                    assert!(contrast_ratio(highlight_ink(Color::hex(fg), bg), bg) >= 4.5);
                }
            }
        }
        s.snapshot(if skin.dark {
            "markdown-dark-in-light-app"
        } else {
            "markdown-light-in-dark-app"
        });

        s.app.activate(rust);
        s.settle();
        assert_eq!(s.app.tab().lang(&s.app.plugins), "rust");
        assert!(s.app.markdown_document_palette(s.app.tab()).is_none());
        assert_eq!(pixel(&s, 370, 430), rgb(app_skin.paper));
        s.app.activate(markdown);
        s.settle();
        assert_eq!(s.app.tab().markdown_preset(&s.app.plugins), Some(preset));

        s.click(49., 699.);
        assert_eq!(s.app.modal, Modal::ChooseLanguage);
        click_accessible_button(&mut s, "Markdown · System Light/Dark  ·  md, markdown, mdx");
        assert_eq!(s.app.tab().language.as_deref(), Some("markdown"));
        assert_eq!(pixel(&s, 370, 430), rgb(automatic.paper));
        status_text(
            &s,
            &format!(
                "Status bar: {}",
                Preset::from_system(system_dark).label(true)
            ),
        );
        click_menu(&mut s, "Language");
        click_menu(&mut s, "Autodetect");
        s.key(Key::Escape); // CPUI keeps checkable menu items open.
        s.settle();
        assert_eq!(s.app.tab().language, None);
        assert_eq!(s.app.tab().lang(&s.app.plugins), "markdown");
        assert_eq!(s.app.doc().text(), source);
        assert!(!s.app.doc().is_dirty());
    }

    // A fixed application appearance must not pin an automatically detected
    // Markdown document or affect a manually chosen language in that tab.
    s.app.select_mode(crate::theme::Mode::Light);
    s.ctx.set_system_dark(true);
    s.settle();
    assert!(!s.app.skin().dark);
    assert_eq!(
        s.app.resolved_markdown_preset(s.app.tab()),
        Some(Preset::Dark)
    );
    s.snapshot("markdown-auto-dark-with-light-app");
    s.ctx.set_system_dark(false);
    s.settle();
    assert_eq!(
        s.app.resolved_markdown_preset(s.app.tab()),
        Some(Preset::Light)
    );
    s.app.set_tab_language(Some("text".into()));
    s.settle();
    assert!(s.app.markdown_document_palette(s.app.tab()).is_none());
    s.app.set_tab_language(Some(Preset::Dark.choice().into()));
    s.ctx.set_system_dark(false);
    s.settle();
    assert_eq!(
        s.app.resolved_markdown_preset(s.app.tab()),
        Some(Preset::Dark)
    );
}

#[test]
fn markdown_presets_roundtrip_in_sessions_and_recovered_cleanly_without_changing_files() {
    use crate::markdown::Preset;
    let temp = tempfile::tempdir().unwrap();
    let notes = temp.path().join("notes.md");
    let legacy = temp.path().join("legacy.markdown");
    let profile = temp.path().join("profile");
    fs::write(&notes, "Original notes\n").unwrap();
    fs::write(&legacy, "# Older session\n").unwrap();
    let session = temp.path().join("notes.session.json");
    {
        let mut editor = Editor::open(profile.clone(), false, vec![notes.clone()]);
        editor.set_tab_language(Some(Preset::Dark.choice().into()));
        assert!(editor.open_path(&legacy));
        editor.set_tab_language(Some("markdown".into())); // Older explicit ID is automatic.
        editor.activate(0);
        super::session::Session::capture(&editor)
            .save(&session)
            .unwrap();
        assert!(editor.save_settings());
    }
    {
        let mut editor = Editor::open(profile.clone(), false, vec![]);
        assert_eq!(editor.tabs.len(), 2);
        assert_eq!(
            editor.tab().markdown_preset(&editor.plugins),
            Some(Preset::Dark)
        );
        assert!(
            editor
                .tabs
                .iter()
                .any(|tab| tab.language.as_deref() == Some("markdown")
                    && tab.markdown_preset(&editor.plugins).is_none())
        );
        editor.doc_mut().insert("unsaved ");
        editor.backup_dirty();
        assert!(editor.tab().snapshot.is_some());
        editor.set_tab_language(Some(Preset::Light.choice().into()));
        editor.backup_dirty(); // Palette-only changes should refresh periodic draft metadata.
        assert_eq!(
            serde_json::from_slice::<crate::persistence::Backup>(
                &fs::read(editor.tab().snapshot.as_ref().unwrap()).unwrap()
            )
            .unwrap()
            .language
            .as_deref(),
            Some(Preset::Light.choice())
        );
        assert!(editor.close_requested(Window::MAIN));
    }
    {
        let mut editor = Editor::open(profile, false, vec![]);
        assert_eq!(
            editor.tab().markdown_preset(&editor.plugins),
            Some(Preset::Light)
        );
        assert_eq!(editor.doc().text(), "unsaved Original notes\n");
        assert!(editor.doc().is_dirty());
        let mut separate = Editor::open(temp.path().join("other-profile"), true, vec![]);
        let read = super::session::Session::read(&session).unwrap();
        assert_eq!(separate.import_session(read), 0);
        assert_eq!(
            separate.tab().markdown_preset(&separate.plugins),
            Some(Preset::Dark)
        );
        editor.set_tab_language(None);
        assert!(editor.tab().markdown_preset(&editor.plugins).is_none());
        assert_eq!(editor.tab().lang(&editor.plugins), "markdown");
    }
    assert_eq!(fs::read_to_string(&notes).unwrap(), "Original notes\n");
    assert_eq!(fs::read_to_string(&legacy).unwrap(), "# Older session\n");
}

#[test]
fn marketplace_tabs_verified_badges_install_update_export_and_narrow_layout() {
    use crate::marketplace::Tab;
    use notepadcp_plugins::market::Catalog;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    fn click_label(s: &mut Desktop, label: &str) {
        click_role(s, label, cpui::accesskit::Role::Button);
    }
    fn click_role(s: &mut Desktop, label: &str, role: cpui::accesskit::Role) {
        s.settle();
        let (id, _) = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| n.label() == Some(label) && n.role() == role)
            .unwrap_or_else(|| panic!("missing button {label}"));
        assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
            action: cpui::accesskit::Action::Click,
            target_tree: cpui::accesskit::TreeId::ROOT,
            target_node: id,
            data: None,
        }));
        s.settle();
    }
    let mut s = Desktop::new(1100., 760.);
    s.app.prefs.english = true;
    s.app.select_family("modern", false);
    s.app.apply_settings();
    let packages =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("official-plugins/packages");
    let mut entries = Vec::new();
    // JSON Tools is an installable package; a synthetic second package covers
    // first-install review. The other three tools already exist offline.
    for name in ["cpnotepad-json-tools", "cpnotepad-review-example"] {
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(packages.join("cpnotepad-json-tools.json")).unwrap())
                .unwrap();
        if name == "cpnotepad-review-example" {
            manifest["id"] = json!(name);
            manifest["name"] = json!("Review Example");
            manifest["commands"]
                .as_array_mut()
                .unwrap()
                .retain(|c| c["action"]["op"] != "host_tool");
            for (i, c) in manifest["commands"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .enumerate()
            {
                c["id"] = json!(format!("{name}.command-{i}"));
                c.as_object_mut().unwrap().remove("default_shortcut");
            }
        }
        let version = manifest["version"].as_str().unwrap();
        let bytes = if name == "cpnotepad-json-tools" {
            fs::read(packages.join("cpnotepad-json-tools.json")).unwrap()
        } else {
            serde_json::to_vec(&manifest).unwrap()
        };
        entries.push(json!({"id":name,"name":manifest["name"],"owner":"cpnotepad","official":true,"description":"Portable text transformation","license":"MIT","version":version,"sdk":1,"min_app":"0.3.5","max_app_exclusive":null,"platforms":["all"],"source":format!("https://github.com/cpnotepad/{name}/releases/download/v{version}/{name}.json"),"size":bytes.len(),"sha256":format!("{:x}",Sha256::digest(&bytes)),"status":"active"}));
        s.app.market.fixtures.insert(name.into(), bytes);
    }
    entries.push(json!({"id":"thirdparty-future","name":"Future plugin","owner":"thirdparty","official":false,"description":"Requires newer SDK","license":"MIT","version":"1.0.0","sdk":3,"min_app":"0.3.5","max_app_exclusive":null,"platforms":["all"],"source":"https://github.com/thirdparty/plugin/releases/download/v1.0.0/thirdparty-future.json","size":1,"sha256":"0".repeat(64),"status":"active"}));
    let catalog =
        Catalog::parse(&serde_json::to_vec(&json!({"schema":1,"plugins":entries})).unwrap())
            .unwrap();
    s.app.market.catalog = Some(catalog.clone());
    s.app.prompt(Modal::Plugins);
    s.settle();
    assert_eq!(
        s.app.market.rows(&s.app.plugins).map(|v| v.len()),
        [2, 7, 1]
    );
    assert!(
        s.app.market.rows(&s.app.plugins)[0]
            .iter()
            .all(|r| r.verified_publisher())
    );
    s.snapshot("plugin-market-light");
    let (submit, _) = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, n)| n.label() == Some("Submit plugin"))
        .expect("visible registry submission link");
    assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
        action: cpui::accesskit::Action::Click,
        target_tree: cpui::accesskit::TreeId::ROOT,
        target_node: submit,
        data: None,
    }));
    s.settle();
    crate::dialogs::TEST_PROJECT_LINK.with(|link| {
        assert_eq!(
            link.take(),
            Some(notepadcp_platform::ProjectLink::SubmitPlugin)
        )
    });
    assert_eq!(
        notepadcp_platform::ProjectLink::SubmitPlugin.url(),
        "https://github.com/cpnotepad/plugin-registry/issues/new/choose"
    );
    s.app.market.tab = Tab::Incompatible;
    s.app.market.selected = None;
    s.settle();
    assert!(!s.app.market.rows(&s.app.plugins)[2][0].verified_publisher());
    s.snapshot("plugin-market-incompatible");
    s.app.market.tab = Tab::Available;
    s.app.market.search = "Review Example".into();
    s.app.market.selected = None;
    s.settle();
    assert_eq!(
        s.app.market.selected.as_deref(),
        Some("cpnotepad-review-example")
    );
    click_label(&mut s, "Install…");
    assert_eq!(s.app.modal, Modal::ReviewPlugin);
    assert!(
        !s.app
            .plugins
            .plugins()
            .any(|p| p.id == "cpnotepad-review-example")
    );
    s.snapshot("plugin-market-review");
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.modal, Modal::Plugins);
    s.app.market.tab = Tab::Available;
    s.app.market.search = "Review Example".into();
    s.settle();
    click_label(&mut s, "Install…");
    click_label(&mut s, "Approve and install");
    assert_eq!(s.app.modal, Modal::Plugins);
    assert_eq!(s.app.market.tab, Tab::Installed);
    assert!(
        s.app.market.rows(&s.app.plugins)[1]
            .iter()
            .find(|r| r.id() == "cpnotepad-review-example")
            .unwrap()
            .verified_publisher()
    );
    // A local lookalike cannot inherit the verified badge. Its known newer
    // registry package can still be explicitly reviewed for replacement.
    let json_path = packages.join("cpnotepad-json-tools.json");
    let mut local: serde_json::Value =
        serde_json::from_slice(&fs::read(json_path).unwrap()).unwrap();
    local["version"] = json!("0.9.0");
    local["commands"]
        .as_array_mut()
        .unwrap()
        .retain(|c| c["action"]["op"] != "host_tool");
    let local_path = s.root.path().join("local.json");
    // A byte-modified package cannot take over the first-party toolbar.
    fs::write(&local_path, serde_json::to_vec(&local).unwrap()).unwrap();
    assert!(s.app.plugins.prepare_install(&local_path).is_err());
    // The original 1.0 format has no native host operations or toolbar;
    // installing a selection-only local lookalike must not gain a badge.
    for command in local["commands"].as_array_mut().unwrap() {
        command.as_object_mut().unwrap().remove("toolbar");
    }
    fs::write(&local_path, serde_json::to_vec(&local).unwrap()).unwrap();
    s.app
        .plugins
        .install(&local_path, &s.app.dir.join("plugins"))
        .unwrap();
    let installed = s.app.market.rows(&s.app.plugins);
    let outdated = installed[1]
        .iter()
        .find(|r| r.id() == "cpnotepad-json-tools")
        .unwrap();
    assert!(outdated.update() && !outdated.verified_publisher());
    s.app.market.select_installed("cpnotepad-json-tools".into());
    s.settle();
    s.app.select_family("modern", true);
    s.app.apply_settings();
    s.settle();
    s.snapshot("plugin-market-dark-update");
    // Updating an unselected row must review that exact plugin, not the detail pane.
    s.app.market.select_installed("cpnotepad-mime-tools".into());
    s.settle();
    click_label(&mut s, "Update JSON Tools");
    assert_eq!(s.app.modal, Modal::ReviewPlugin);
    assert_eq!(
        s.app.plugin_review.as_ref().unwrap().info().id,
        "cpnotepad-json-tools"
    );
    click_label(&mut s, "Approve and update");
    assert_eq!(
        s.app
            .plugins
            .plugins()
            .find(|p| p.id == "cpnotepad-json-tools")
            .unwrap()
            .version,
        "1.1.0"
    );
    assert!(
        s.app.market.rows(&s.app.plugins)[1]
            .iter()
            .find(|r| r.id() == "cpnotepad-json-tools")
            .unwrap()
            .verified_publisher()
    );
    let pinned = s.app.market.rows(&s.app.plugins)[1]
        .iter()
        .find(|r| r.id() == "cpnotepad-json-tools")
        .unwrap()
        .clone();
    let mut offline = pinned;
    offline.entry = None;
    assert!(offline.verified_publisher());
    assert!(!offline.installed.unwrap().builtin);
    // A built-in never has a trash button, even though it has the verified badge.
    let builtin_ids: Vec<_> = s
        .app
        .plugins
        .plugins()
        .filter(|p| p.builtin)
        .map(|p| p.id)
        .collect();
    for id in builtin_ids {
        s.app.market.select_installed(id.clone());
        s.settle();
        assert!(
            !s.ctx
                .accessibility()
                .nodes
                .into_iter()
                .any(|(_, n)| n.label() == Some("Uninstall"))
        );
        assert!(s.app.plugins.uninstall(&id).is_err());
    }
    s.app.market.select_installed("cpnotepad-json-tools".into());
    s.settle();
    for enabled in [false, true] {
        click_role(&mut s, "Enable plugin", cpui::accesskit::Role::Switch);
        assert_eq!(
            s.app
                .plugins
                .plugins()
                .find(|p| p.id == "cpnotepad-json-tools")
                .unwrap()
                .enabled,
            enabled
        );
        assert_eq!(
            s.app
                .prefs
                .disabled
                .iter()
                .any(|id| id == "cpnotepad-json-tools"),
            !enabled
        );
    }
    // A verified publisher's installable package is not an embedded built-in.
    s.snapshot("plugin-market-dark-installed");
    click_label(&mut s, "Uninstall");
    assert_eq!(s.app.modal, Modal::ConfirmPlugin);
    click_label(&mut s, "Uninstall");
    assert!(
        !s.app
            .plugins
            .plugins()
            .any(|p| p.id == "cpnotepad-json-tools")
    );
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.modal, Modal::None);
    // Real host export path opens a new unsaved document.
    s.open("original.txt", "<tag>中文");
    let original = s.app.current;
    s.app.plugin_command("cpnotepad-export-tools.html");
    assert_ne!(s.app.current, original);
    assert!(s.app.doc().text().contains("&lt;tag&gt;中文"));
    assert_eq!(s.app.tabs[original].doc.text(), "<tag>中文");
    let mut narrow = Desktop::new_at_scale(480., 650., 1.5);
    narrow.app.market.catalog = Some(catalog);
    narrow.app.prefs.english = false;
    narrow.app.prompt(Modal::Plugins);
    narrow.snapshot("plugin-market-narrow-cn");
    // A long installed plug-in name must not cover the update button, even on
    // a narrow high-DPI window. This is a local test fixture, not a catalog offer.
    let long_name = "JSON tools with an exceptionally long descriptive plugin title";
    local["name"] = json!(long_name);
    let long_path = narrow.root.path().join("long.json");
    fs::write(&long_path, serde_json::to_vec(&local).unwrap()).unwrap();
    narrow
        .app
        .plugins
        .install(&long_path, &narrow.app.dir.join("plugins"))
        .unwrap();
    narrow.app.select_family("modern", true);
    narrow.app.apply_settings();
    narrow
        .app
        .market
        .select_installed("cpnotepad-json-tools".into());
    narrow.settle();
    let nodes = narrow.ctx.accessibility().nodes;
    let title = nodes
        .iter()
        .find(|(_, n)| n.role() == cpui::accesskit::Role::Button && n.label() == Some(long_name))
        .unwrap()
        .1
        .bounds()
        .unwrap();
    let update_label = format!("更新 {long_name}");
    let update = nodes
        .iter()
        .find(|(_, n)| n.label() == Some(&update_label))
        .unwrap()
        .1
        .bounds()
        .unwrap();
    assert!(
        title.x1 <= update.x0,
        "title must not overlap Update: {title:?}, {update:?}"
    );
    assert!(
        update.x1 <= 480.,
        "update must fit within dialog: {update:?}"
    );
    narrow.snapshot("plugin-market-narrow-long-dark");
    narrow.key(Key::Tab);
    narrow.key(Key::Escape);
    narrow.settle();
    assert_eq!(narrow.app.modal, Modal::None);
}

#[test]
fn json_tools_selection_document_and_non_destructive_errors_through_editor() {
    let mut s = Desktop::new(900., 600.);
    s.app.prefs.english = true;
    let plugin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("official-plugins/packages/cpnotepad-json-tools.json");
    s.app
        .plugins
        .install(&plugin, &s.app.dir.join("plugins"))
        .unwrap();
    let format = "cpnotepad-json-tools.format";
    let minify = "cpnotepad-json-tools.minify";
    let sort = "cpnotepad-json-tools.sort";
    s.app.set_plugin_binding(format, "F9").unwrap();
    let original = "{\"z\":\"中\",\"a\":1}\r\n";
    s.open("示例.json", &format!("\u{feff}{original}"));
    s.app.doc_mut().set_selection(3, 3).unwrap();
    s.shortcut("f9"); // the same dispatch used by the plugin command
    let pretty = "{\r\n  \"z\": \"中\",\r\n  \"a\": 1\r\n}\r\n";
    assert_eq!(s.app.doc().text(), pretty);
    assert!(s.app.doc().selection().is_empty());
    s.app.doc_mut().save().unwrap();
    assert_eq!(
        fs::read(s.root.path().join("示例.json")).unwrap(),
        format!("\u{feff}{pretty}").as_bytes()
    );
    s.shortcut("mod-z");
    assert_eq!(s.app.doc().text(), original);
    s.app.doc_mut().redo();
    assert_eq!(s.app.doc().text(), pretty);
    s.app.plugin_command(minify);
    assert_eq!(s.app.doc().text(), original);
    s.app.plugin_command(sort);
    assert!(s.app.doc().text().find("\"a\"") < s.app.doc().text().find("\"z\""));
    s.open("fragment.txt", "before [ 3, 2 ] after");
    s.app.doc_mut().set_selection(7, 15).unwrap();
    s.app.plugin_command(minify);
    assert_eq!(s.app.doc().text(), "before [3,2] after");
    assert_eq!(s.app.doc().selected_text(), "[3,2]");
    s.open("invalid.json", "{\n  \"x\": ]\n}");
    let rev = s.app.doc().revision();
    s.app.plugin_command(format);
    assert!(
        s.app.message.contains("line 2, column 8"),
        "{}",
        s.app.message
    );
    assert_eq!(s.app.doc().text(), "{\n  \"x\": ]\n}");
    assert_eq!(s.app.doc().revision(), rev);
    s.open("blank.json", " \r\n\t ");
    s.app.plugin_command(format);
    assert!(s.app.message.contains("No JSON"));
    assert!(!s.app.doc().is_dirty());
    s.app.doc_mut().set_selection(0, 1).unwrap();
    s.app.plugin_command(minify);
    assert_eq!(s.app.doc().selected_text(), " ");
    assert_eq!(s.app.doc().text(), " \r\n\t ");
    s.open("pasted.txt", "text:\u{feff}[ 1 ]");
    s.app
        .doc_mut()
        .set_selection(5, "text:\u{feff}[ 1 ]".len())
        .unwrap();
    s.app.plugin_command(minify);
    assert_eq!(s.app.doc().text(), "text:\u{feff}[1]");
}

#[test]
fn plugin_about_shows_the_installed_version_not_an_upstream_release() {
    let mut s = Desktop::new(920., 640.);
    s.app.prefs.english = true;
    s.app
        .plugins
        .install(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("official-plugins/packages/cpnotepad-json-tools.json"),
            &s.app.dir.join("plugins"),
        )
        .unwrap();
    for id in [
        "cpnotepad-json-tools",
        "cpnotepad-converter",
        "cpnotepad-mime-tools",
    ] {
        let wanted = format!(
            "Plugin version {}",
            s.app.plugins.installed_version(id).unwrap()
        );
        s.app.plugin_command(&format!("{id}.about"));
        s.settle();
        assert!(
            s.ctx
                .accessibility()
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some(wanted.as_str())
                    || n.value() == Some(wanted.as_str())),
            "missing {wanted} for {id}"
        );
        s.app.modal = Modal::None;
        s.settle();
    }
}

#[test]
fn manifest_keys_are_suggestions_and_empty_overrides_persist() {
    let mut s = Desktop::new(700., 500.);
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("official-plugins/packages/cpnotepad-json-tools.json");
    s.app
        .plugins
        .install(&source, &s.app.dir.join("plugins"))
        .unwrap();
    let id = "cpnotepad-json-tools.format";
    let def = crate::keymap::safe_shortcut("Ctrl+Alt+Shift+P").unwrap();
    assert_eq!(s.app.plugin_binding(id), Some(def));
    assert!(s.app.set_plugin_binding(id, "Ctrl+S").is_err());
    s.app.set_plugin_binding(id, "F9").unwrap();
    assert_eq!(s.app.plugin_binding(id), Shortcut::parse("f9"));
    s.app.set_plugin_binding(id, "").unwrap();
    assert!(s.app.plugin_binding(id).is_none());
    s.app.save_settings();
    let mut next = Editor::open(s.app.dir.clone(), true, vec![]);
    assert!(next.plugin_binding(id).is_none());
    assert_eq!(
        next.prefs.plugin_shortcuts.get(id).map(String::as_str),
        Some("")
    );
    next.restore_plugin_binding(id);
    assert_eq!(next.plugin_binding(id), Some(def));
}

#[test]
fn dirty_tab_marker_is_red_only_and_disappears_after_undo_or_save() {
    use crate::chrome_preferences::{contrast_ratio, dirty_tab_ink, inactive_bg};
    for family in ["classic", "modern"] {
        for dark in [false, true] {
            let mut s = Desktop::new(980., 560.);
            s.app.prefs.english = true;
            s.app.select_family(family, dark);
            s.open("before.txt", "first");
            s.open("after.txt", "second");
            s.settle();
            let skin = s.app.skin();
            for bg in [
                skin.modern.map_or(skin.paper, |p| p.tab_on),
                inactive_bg(skin),
                skin.modern.map_or(skin.surface, |p| p.tab_hover),
            ] {
                let marker = dirty_tab_ink(dark, bg);
                assert!(
                    contrast_ratio(marker, bg) >= 4.5,
                    "{family} {dark}: {marker:?} vs {bg:?}"
                );
                assert!(marker.r - marker.g > 0.3 && marker.r - marker.b > 0.3);
            }
            let original = s.app.tab_strip.hits.clone();
            let count_markers = |s: &mut Desktop, index: usize| {
                s.settle();
                let bounds = s
                    .ctx
                    .accessibility()
                    .nodes
                    .into_iter()
                    .find_map(|(_, node)| {
                        (node.label() == Some("Documents"))
                            .then(|| node.bounds())
                            .flatten()
                    })
                    .unwrap();
                let hit = s
                    .app
                    .tab_strip
                    .hits
                    .iter()
                    .find(|span| span.index == index)
                    .unwrap();
                let left = (bounds.x0 + f64::from(hit.x) + 26.) as usize;
                let top = (bounds.y0
                    + f64::from(hit.row as f32 * s.app.tab_strip.geometry.row_height))
                    as usize;
                let right = (bounds.x0 + f64::from(hit.x + hit.width) - 24.) as usize;
                let bottom = top + s.app.tab_strip.geometry.row_height as usize;
                let snap = s.surface.snapshot();
                let mut markers = 0;
                for y in (top + 7)..bottom {
                    for x in left..right {
                        let value = snap.pixels[y * snap.width as usize + x];
                        let r = ((value >> 16) & 255) as i32;
                        let g = ((value >> 8) & 255) as i32;
                        let b = (value & 255) as i32;
                        if r - g > 30 && r - b > 30 {
                            assert!(
                                x < left + 12,
                                "red must be confined to the star: {family} {dark}"
                            );
                            markers += 1;
                        }
                    }
                }
                markers
            };
            assert_eq!(count_markers(&mut s, 0), 0);
            assert_eq!(count_markers(&mut s, 1), 0);
            s.app.tabs[0].doc.insert("!");
            s.app.tabs[1].doc.insert("!");
            assert!(count_markers(&mut s, 0) > 2, "inactive {family} {dark}");
            assert!(count_markers(&mut s, 1) > 2, "selected {family} {dark}");
            assert_eq!(
                s.app.tab_strip.hits, original,
                "no dirty tab geometry changes"
            );
            s.snapshot(&format!(
                "dirty-tabs-{family}-{}",
                if dark { "dark" } else { "light" }
            ));
            assert!(s.app.tabs[0].doc.undo());
            assert_eq!(count_markers(&mut s, 0), 0);
            s.shortcut("mod-s");
            assert!(!s.app.tabs[1].dirty());
            assert_eq!(count_markers(&mut s, 1), 0);
            assert_eq!(s.app.tab_strip.hits, original);
        }
    }
}

#[test]
fn untitled_number_reuse_respects_open_documents_and_close_transactions() {
    let mut s = Desktop::new(980., 580.);
    s.app.prefs.english = true;
    let first = s.app.tab().id;
    // Startup may use the system locale, but still reserves ordinal one.
    assert_eq!(s.app.available_untitled_number(), 2);
    s.shortcut("mod-n");
    assert_eq!(s.app.tab().name, "new 2");
    s.shortcut("mod-w");
    assert_eq!(s.app.tab().id, first);
    s.shortcut("mod-n");
    assert_eq!(s.app.tab().name, "new 2");
    let second = s.app.tab().id;
    s.text("keep this draft");
    s.shortcut("mod-n");
    assert_eq!(s.app.tab().name, "new 3");
    let third = s.app.tab().id;

    s.app.activate(s.app.document_index(first).unwrap());
    s.shortcut("mod-w");
    assert!(s.app.document_index(first).is_none());
    s.shortcut("mod-n");
    assert_eq!(s.app.tab().name, "new 1");
    let reused = s.app.tab().id;
    assert_ne!(reused, first);

    s.app.activate(s.app.document_index(second).unwrap());
    s.shortcut("mod-w");
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    s.key(Key::Escape);
    s.settle();
    assert_eq!(
        s.app.tabs[s.app.document_index(second).unwrap()].doc.text(),
        "keep this draft"
    );
    assert_eq!(s.app.available_untitled_number(), 4);

    s.app.activate(s.app.document_index(second).unwrap());
    let (request, _) = s
        .shortcut("mod-s")
        .file_dialog
        .or_else(|| s.frame().file_dialog)
        .unwrap();
    let saved = s.root.path().join("saved.txt");
    s.ctx.input.file_dialog = Some((request, vec![saved.clone()]));
    s.settle();
    assert_eq!(fs::read_to_string(saved).unwrap(), "keep this draft");
    assert_eq!(
        s.app.tabs[s.app.document_index(second).unwrap()].name,
        "saved.txt"
    );
    s.shortcut("mod-n");
    assert_eq!(s.app.tab().name, "new 2");
    assert_ne!(s.app.tab().id, second);

    s.app.activate(s.app.document_index(third).unwrap());
    s.app.tab_mut().pinned = true;
    s.app.tab_mut().custom_name = Some("new 5".into());
    assert_eq!(s.app.available_untitled_number(), 4);
    s.app.new_tab();
    assert_eq!(s.app.tab().name, "new 4");
    assert_eq!(s.app.available_untitled_number(), 6);
    let discard = s.app.tab().id;
    s.text("throw away");
    s.shortcut("mod-w");
    assert_eq!(s.app.modal, Modal::ConfirmClose);
    click_document_manager_button(&mut s, "Discard");
    assert!(s.app.document_index(discard).is_none());
    assert_eq!(s.app.available_untitled_number(), 4);
    s.app.new_tab();
    assert_eq!(s.app.tab().name, "new 4");
    s.app.prefs.untitled_first_line = true;
    s.text("new 6");
    assert_eq!(s.app.available_untitled_number(), 7);
    s.app.open_path(&s.root.path().join("saved.txt"));
    assert_eq!(s.app.available_untitled_number(), 7);
}

#[test]
fn untitled_number_reuse_counts_recovered_aliases_and_clones_once() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("profile");
    let mut editor = Editor::open(profile.clone(), false, vec![]);
    editor.prefs.english = true;
    editor.doc_mut().insert("first draft");
    editor.tab_mut().custom_name = Some("new 3".into());
    editor.new_tab();
    assert_eq!(editor.tab().name, "new 2");
    editor.doc_mut().insert("second draft");
    editor.clone_to_other_view();
    assert_eq!(editor.available_untitled_number(), 4);
    assert!(editor.close_clone_view());
    assert_eq!(
        editor.available_untitled_number(),
        4,
        "detach is not document close"
    );
    assert!(editor.close_requested(Window::MAIN));
    drop(editor);

    let mut restored = Editor::open(profile, false, vec![]);
    assert_eq!(restored.tabs.len(), 2);
    assert!(
        restored
            .tabs
            .iter()
            .any(|tab| tab.doc.text() == "first draft")
    );
    assert!(
        restored
            .tabs
            .iter()
            .any(|tab| tab.doc.text() == "second draft")
    );
    assert_eq!(restored.available_untitled_number(), 4);
    let actual_file = root.path().join("new 4");
    fs::write(&actual_file, "real file").unwrap();
    assert!(restored.open_path(&actual_file));
    assert_eq!(restored.tab().name, "new 4");
    restored.new_tab();
    assert_eq!(restored.tab().name, "new 5");
    assert_eq!(fs::read_to_string(actual_file).unwrap(), "real file");
}

#[test]
fn plugin_context_selection_uses_real_right_click_and_one_undo() {
    use cpui::accesskit::{Action, ActionRequest, Role, TreeId};
    let mut s = Desktop::new(1000., 680.);
    s.app.prefs.english = true;
    s.app.prefs.keep_right_click_selection = true;
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates/plugin-sdk/examples/context-selection.json");
    s.app
        .plugins
        .install(&sample, &s.app.dir.join("plugins"))
        .unwrap();
    s.text("hi 世界");
    fn context(s: &mut Desktop) {
        let rect = s.app.tab().view.rect;
        s.ctx.input.pointer = Some((rect.x + 90., rect.y + 7.));
        s.frame();
        s.ctx.input.secondary = true;
        s.settle();
    }
    fn menu(s: &mut Desktop, label: &str) -> Option<cpui::accesskit::NodeId> {
        s.ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| n.role() == Role::MenuItem && n.label() == Some(label))
            .map(|(id, _)| id)
    }
    fn choose(s: &mut Desktop, label: &str) {
        let id = menu(s, label).unwrap_or_else(|| panic!("missing {label}"));
        assert!(s.ctx.accessibility_action(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: id,
            data: None
        }));
        s.settle();
    }
    context(&mut s);
    assert!(menu(&mut s, "Plugin actions").is_none());
    s.key(Key::Escape);
    s.settle();
    s.app.doc_mut().set_selection(0, 2).unwrap();
    context(&mut s);
    choose(&mut s, "Plugin actions");
    choose(&mut s, "Context example · Uppercase selection");
    assert_eq!(s.app.doc().text(), "HI 世界");
    s.app.doc_mut().undo();
    assert_eq!(s.app.doc().text(), "hi 世界");
    s.app.doc_mut().set_selection(0, 2).unwrap();
    assert!(s.app.plugins.set_enabled("context-example", false));
    context(&mut s);
    assert!(menu(&mut s, "Plugin actions").is_none());
}

#[test]
fn declarative_plugin_panels_dock_invoke_undo_switch_close_and_revoke() {
    let mut s = Desktop::new(920., 600.);
    s.app.prefs.english = true;
    let path = s.root.path().join("sample-panels.json");
    fs::write(
        &path,
        include_str!("../crates/plugin-sdk/examples/sample-panels.json"),
    )
    .unwrap();
    s.app.inspect_plugin(&path).unwrap();
    s.settle();
    assert!(s.app.plugin_review.as_ref().unwrap().info().needs_approval);
    assert_eq!(s.app.plugins.panels().count(), 0);
    click_accessible_button(&mut s, "Approve and install");
    s.key(Key::Escape);
    s.settle();
    assert_eq!(s.app.plugins.panels().count(), 2);
    assert_eq!(
        Editor::open(s.app.dir.clone(), true, vec![])
            .plugins
            .panels()
            .count(),
        2
    );
    s.open("selection.txt", "abc");
    s.shortcut("mod-a");
    select_editor_menu_item(&mut s, "Plugins", "Sample Panel Tools");
    let panel_menu = s
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, n)| {
            n.label() == Some("Show panel: Letter case")
                && n.role() == cpui::accesskit::Role::MenuItem
        })
        .expect("plugin panel menu item")
        .0;
    assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
        action: cpui::accesskit::Action::Click,
        target_tree: cpui::accesskit::TreeId::ROOT,
        target_node: panel_menu,
        data: None,
    }));
    s.settle();
    assert_eq!(s.app.side, Side::Plugin);
    assert!(s.app.tab().view.rect.x >= 150.);
    click_accessible_button(&mut s, "Uppercase selection");
    assert_eq!(s.app.doc().text(), "ABC");
    s.shortcut("mod-z");
    assert_eq!(s.app.doc().text(), "abc");
    s.snapshot("declarative-plugin-panel");
    s.app.show_plugin_panel("sample-panels", "lines");
    s.settle();
    assert!(
        s.ctx
            .accessibility()
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Number selected lines"))
    );
    assert!(
        !s.ctx
            .accessibility()
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Uppercase selection"))
    );
    // No plugin panel remains after a disable, even when the app is already editing.
    assert!(s.app.plugins.set_enabled("sample-panels", false));
    s.app.apply_settings();
    s.settle();
    assert_eq!(s.app.side, Side::None);
    assert!(s.app.active_plugin_panel.is_none());
    assert!(s.app.plugins.set_enabled("sample-panels", true));
    s.app.show_plugin_panel("sample-panels", "case");
    s.settle();
    click_accessible_button(&mut s, "Close plugin panel");
    assert_eq!(s.app.side, Side::None);
    s.app.show_plugin_panel("sample-panels", "case");
    s.app.remove_plugin("sample-panels").unwrap();
    assert_eq!(s.app.side, Side::None);
}

#[test]
fn revoke_external_plugin_in_actual_manager_requires_review_again_without_deleting_files() {
    let mut s = Desktop::new(1100., 730.);
    s.app.prefs.english = true;
    s.app
        .inspect_plugin(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("crates/plugin-sdk/examples/sample-panels.json"),
        )
        .unwrap();
    s.app.finish_plugin_review().unwrap();
    let id = "sample-panels";
    let p = s.app.plugins.plugins().find(|p| p.id == id).unwrap();
    assert!(!p.needs_approval && p.enabled);
    assert!(!s.app.plugins.revoke_approval(id, "stale"));
    s.app.market.select_installed(id.to_owned());
    s.app.prompt(Modal::Plugins);
    s.settle();
    click_accessible_button(&mut s, "Revoke permissions and disable");
    let p = s.app.plugins.plugins().find(|p| p.id == id).unwrap();
    assert!(p.needs_approval && !p.enabled);
    assert!(s.app.plugins.panels().all(|p| p.plugin_id != id));
    assert!(!s.app.plugins.set_enabled(id, true));
    assert!(!s.app.prefs.plugin_approvals.contains_key(id));
    let restored = Editor::open(s.app.dir.clone(), true, vec![]);
    let p = restored.plugins.plugins().find(|p| p.id == id).unwrap();
    assert!(p.needs_approval && !p.enabled);
}

#[test]
fn real_picker_reviews_local_plugin_replacement_and_preserves_old_until_confirmation() {
    use sha2::{Digest, Sha256};
    use std::path::Path;
    const ID: &str = "cpnotepad-json-tools";
    fn request(s: &mut Desktop) -> cpui::Id {
        s.app.prompt(Modal::Plugins);
        s.settle();
        let (node, _) = s
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, v)| {
                v.role() == cpui::accesskit::Role::Button
                    && v.label() == Some("Install JSON manifest…")
            })
            .unwrap();
        assert!(s.ctx.accessibility_action(cpui::accesskit::ActionRequest {
            action: cpui::accesskit::Action::Click,
            target_tree: cpui::accesskit::TreeId::ROOT,
            target_node: node,
            data: None
        }));
        let (request, dialog) = (0..8)
            .find_map(|_| s.frame().file_dialog)
            .expect("native local-manifest picker");
        assert_eq!(dialog.kind, FileDialogKind::OpenFile);
        request
    }
    fn choose(s: &mut Desktop, path: &Path) {
        let request = request(s);
        s.ctx.input.file_dialog = Some((request, vec![path.to_owned()]));
        s.settle();
    }
    let mut s = Desktop::new(980., 670.);
    s.app.prefs.english = true;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let published = root.join("crates/plugins/tests/fixtures/cpnotepad-json-tools-v1.0.0.json");
    let preview = root.join("official-plugins/packages/cpnotepad-json-tools.json");
    let original = fs::read(&published).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(&original)),
        "2f3da17cef18871379998889494e9308542aae31b657f4344c488038208d69ee"
    );
    for id in [
        "cpnotepad-mime-tools",
        "cpnotepad-converter",
        "cpnotepad-export-tools",
    ] {
        assert!(
            s.app
                .plugins
                .plugins()
                .any(|p| p.id == id && p.builtin && p.enabled)
        );
    }
    assert!(!s.app.plugins.plugins().any(|p| p.id == ID));
    s.open("manual-test.json", r#"{"array":[2,1]}"#);
    let source = s.app.doc().text().to_owned();
    choose(&mut s, &published);
    assert_eq!(s.app.modal, Modal::ReviewPlugin);
    click_accessible_button(&mut s, "Approve and install");
    let installed = s.app.dir.join("plugins/plugin-cpnotepad-json-tools.json");
    assert_eq!(fs::read(&installed).unwrap(), original);
    choose(&mut s, &published);
    assert_eq!(s.app.modal, Modal::Plugins);
    assert!(
        s.app
            .market
            .operation_notice
            .as_ref()
            .is_some_and(|(ok, msg)| !ok && msg.contains("Already installed"))
    );
    assert!(
        s.ctx
            .accessibility()
            .nodes
            .into_iter()
            .any(|(_, n)| n.value().is_some_and(|v| v.contains("Already installed")))
    );
    choose(&mut s, &preview);
    assert_eq!(s.app.modal, Modal::ReviewPlugin);
    assert!(s.app.plugin_review.as_ref().unwrap().updating());
    assert_eq!(
        s.app
            .plugin_review
            .as_ref()
            .unwrap()
            .previous_info()
            .unwrap()
            .version,
        "1.0.0"
    );
    assert_eq!(fs::read(&installed).unwrap(), original);
    click_accessible_button(&mut s, "Cancel");
    assert_eq!(s.app.modal, Modal::Plugins);
    assert!(s.app.market.operation_notice.is_none());
    assert_eq!(fs::read(&installed).unwrap(), original);
    // Changing the old package's authority invalidates the exact review.
    choose(&mut s, &preview);
    assert!(s.app.plugins.set_enabled(ID, false));
    click_accessible_button(&mut s, "Upgrade & replace");
    assert_eq!(s.app.modal, Modal::Plugins);
    assert!(
        s.app
            .market
            .operation_notice
            .as_ref()
            .is_some_and(|(ok, _)| !ok)
    );
    assert_eq!(fs::read(&installed).unwrap(), original);
    assert!(s.app.plugins.set_enabled(ID, true));
    choose(&mut s, &preview);
    assert_eq!(s.app.modal, Modal::ReviewPlugin);
    click_accessible_button(&mut s, "Upgrade & replace");
    assert!(
        s.app
            .market
            .operation_notice
            .as_ref()
            .is_some_and(|(ok, msg)| *ok && msg.contains("1.1.0"))
    );
    assert_eq!(fs::read(&installed).unwrap(), fs::read(&preview).unwrap());
    assert!(
        s.app
            .plugins
            .plugins()
            .any(|p| p.id == ID && p.version == "1.1.0" && p.reviewed_first_party && !p.builtin)
    );
    choose(&mut s, &published);
    assert_eq!(s.app.modal, Modal::ReviewPlugin);
    click_accessible_button(&mut s, "Cancel");
    assert_eq!(fs::read(&installed).unwrap(), fs::read(&preview).unwrap());
    let modified = s.root.path().join("nonexact.json");
    let mut bytes = fs::read(&preview).unwrap();
    bytes.push(b' ');
    fs::write(&modified, bytes).unwrap();
    choose(&mut s, &modified);
    assert_eq!(s.app.modal, Modal::Plugins);
    assert!(
        s.app
            .market
            .operation_notice
            .as_ref()
            .is_some_and(|(ok, _)| !ok)
    );
    let builtin = root.join("official-plugins/packages/cpnotepad-mime-tools.json");
    choose(&mut s, &builtin);
    assert_eq!(s.app.modal, Modal::Plugins);
    assert!(
        s.app
            .market
            .operation_notice
            .as_ref()
            .is_some_and(|(ok, _)| !ok)
    );
    assert_eq!(fs::read(&installed).unwrap(), fs::read(&preview).unwrap());
    assert_eq!(s.app.doc().text(), source);
    assert_eq!(
        fs::read_to_string(s.root.path().join("manual-test.json")).unwrap(),
        source
    );
    // Native failure or cancellation returns to manager, never a raw path prompt.
    let req = request(&mut s);
    s.ctx.input.file_dialog_unavailable = Some(req);
    s.settle();
    assert_eq!(s.app.modal, Modal::Plugins);
    assert!(
        s.app
            .market
            .operation_notice
            .as_ref()
            .is_some_and(|(ok, msg)| !ok && msg.contains("unavailable"))
    );
    assert!(s.app.market.ready());
    let req = request(&mut s);
    s.ctx.input.file_dialog = Some((req, vec![]));
    s.settle();
    assert_eq!(s.app.modal, Modal::Plugins);
    assert!(s.app.market.operation_notice.is_none());
    // An ordinary plugin may be replaced at identical or lower versions only
    // after the corresponding explicit action, and without inherited badges.
    let ordinary = s.root.path().join("ordinary.json");
    let manifest = |version: &str, name: &str| {
        serde_json::json!({
            "format":"notepadcp-plugin","id":"ordinary-local","name":name,
            "version":version,"permissions":["commands"],"commands":[
            {"id":"ordinary-local.upper","name":"Upper","action":{"op":"uppercase"}}]
        })
        .to_string()
    };
    fs::write(&ordinary, manifest("1.0.0", "Ordinary")).unwrap();
    choose(&mut s, &ordinary);
    click_accessible_button(&mut s, "Approve and install");
    fs::write(&ordinary, manifest("1.0.0", "Ordinary changed")).unwrap();
    choose(&mut s, &ordinary);
    assert_eq!(
        s.app.plugin_review.as_ref().unwrap().replacement_kind(),
        Some(notepadcp_plugins::ReplacementKind::SameVersion)
    );
    click_accessible_button(&mut s, "Replace same version");
    assert!(s.app.plugins.plugins().any(|p| p.id == "ordinary-local"
        && p.name == "Ordinary changed"
        && !p.reviewed_first_party));
    fs::write(&ordinary, manifest("0.9.0", "Ordinary downgraded")).unwrap();
    choose(&mut s, &ordinary);
    click_accessible_button(&mut s, "Confirm downgrade");
    assert!(
        s.app
            .plugins
            .plugins()
            .any(|p| p.id == "ordinary-local" && p.version == "0.9.0" && !p.reviewed_first_party)
    );
    fs::write(&ordinary, "{bad").unwrap();
    choose(&mut s, &ordinary);
    assert!(
        s.app
            .market
            .operation_notice
            .as_ref()
            .is_some_and(|(ok, _)| !ok)
    );
    assert!(s.app.market.ready());
    let reopened = Editor::open(s.app.dir.clone(), true, vec![]);
    assert!(
        reopened
            .plugins
            .commands()
            .any(|c| c.id == "cpnotepad-json-tools.tree" && c.host_tool)
    );
}

#[path = "first_party_command_dispatch_tests.rs"]
pub(crate) mod first_party_command_dispatch_tests;

#[test]
fn shell_reopen_preserves_dirty_document_and_hardlink_alias() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("例 子.txt");
    std::fs::write(&file, "disk").unwrap();
    let alias = root.path().join("alias.txt");
    std::fs::hard_link(&file, &alias).unwrap();
    let mut app = Editor::open(root.path().join("profile"), true, vec![file.clone()]);
    app.doc_mut().insert("edited ");
    let id = app.tab().id;
    let before = app.doc().text().to_owned();
    app.new_tab();
    assert!(app.open_path(&alias));
    assert_eq!(app.tab().id, id);
    assert_eq!(app.doc().text(), before);
    let tabs = app.tabs.len();
    assert!(app.open_path(&file));
    assert_eq!(app.tabs.len(), tabs);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "disk");
}
