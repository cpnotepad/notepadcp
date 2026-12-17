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
        let root = tempfile::tempdir().unwrap();
        let app = Editor::open(root.path().join("config"), true, vec![]);
        let mut ctx = Context::new(app.skin().ui);
        ctx.set_window_focused(true);
        let surface = Offscreen::new(w, h, 1.).expect("CPUI software renderer");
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
    s.app.prefs.theme = "modern".into();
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
    s.app.secondary = Some(2);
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
    s.shortcut("mod-a");
    s.text("new");
    s.app.backup_dirty();
    let path = s.app.doc().path().unwrap().to_owned();
    let dir = s.app.dir.clone();
    let other = Editor::open(dir.clone(), false, vec![]);
    assert!(
        other.doc().text().is_empty(),
        "live session drafts must not leak across windows"
    );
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
fn restore_closed_files_lifo_not_last_save() {
    let mut s = Desktop::new(860., 530.);
    s.open("first.txt", "one");
    s.open("second.txt", "two");
    s.open("third.txt", "three");
    s.app.activate(1);
    s.shortcut("mod-w");
    s.shortcut("mod-w");
    assert_eq!(s.app.doc().text(), "three");
    s.shortcut("mod-shift-t");
    assert_eq!(s.app.doc().text(), "two");
    s.shortcut("mod-shift-t");
    assert_eq!(s.app.doc().text(), "one");
}
