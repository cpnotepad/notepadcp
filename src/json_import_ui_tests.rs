// SPDX-License-Identifier: MIT
//! Real CPUI import surfaces driven with synthetic native-picker/transport results.
use super::*;
use cpui::accesskit::{Action, ActionRequest, Role, TreeId};
use cpui::{Context, FileDialogKind, Offscreen};

struct Desktop {
    root: tempfile::TempDir,
    editor: Editor,
    ctx: Context,
    surface: Offscreen,
}
impl Desktop {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(root.path().join("profile"), true, vec![]);
        editor.prefs.english = true;
        let package = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("official-plugins/packages/cpnotepad-json-tools.json");
        editor
            .plugins
            .install(&package, &editor.dir.join("plugins"))
            .unwrap();
        editor.doc_mut().replace_range(0..0, "unchanged").unwrap();
        let mut ctx = Context::new(editor.skin().ui);
        ctx.set_window_focused(true);
        let surface =
            Offscreen::with_fonts(950., 690., 1., &crate::appearance_io::editor_fonts()).unwrap();
        let mut this = Self {
            root,
            editor,
            ctx,
            surface,
        };
        this.settle();
        this
    }
    fn frame(&mut self) -> cpui::FrameOutput {
        self.ctx.frame(&mut self.surface, &mut self.editor)
    }
    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame();
        }
    }
    fn click(&mut self, label: &str, role: Role) -> cpui::FrameOutput {
        let target = self
            .ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, n)| n.role() == role && n.label() == Some(label))
            .unwrap_or_else(|| panic!("missing {role:?} {label}"))
            .0;
        assert!(self.ctx.accessibility_action(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: target,
            data: None
        }));
        self.frame()
    }
    fn open_menu(&mut self, label: &str) {
        self.click("Plugins", Role::MenuItem);
        self.settle();
        self.click("JSON Tools", Role::MenuItem);
        self.settle();
        self.click(label, Role::MenuItem);
        self.settle();
        assert_eq!(self.editor.modal, Modal::JsonTools);
    }
    fn files(&mut self, paths: Vec<PathBuf>) {
        let mut request = self.click("Choose files…", Role::Button).file_dialog;
        for _ in 0..4 {
            if request.is_none() {
                request = self.frame().file_dialog;
            }
        }
        let (id, kind) = request.expect("native file picker request");
        assert_eq!(kind.kind, FileDialogKind::OpenFiles);
        self.ctx.input.file_dialog = Some((id, paths));
        self.settle();
    }
}
#[test]
fn actual_file_menu_picker_reads_lexical_results_into_new_tab_without_touching_source() {
    let mut d = Desktop::new();
    let p = d.root.path().canonicalize().unwrap().join("中 文 ; a.json");
    let q = d.root.path().canonicalize().unwrap().join("b.json");
    std::fs::write(
        &p,
        br#"{"z":-0,"a":123456789012345678901234567890,"z":1.0e+999,"s":"\u0061\/"}"#,
    )
    .unwrap();
    std::fs::write(&q, br#"[0.000E-2,{"x":"first","x":"second"}]"#).unwrap();
    let expected =
        notepadcp_plugins::json_import::from_paths_lexical(&[p.clone(), q.clone()]).unwrap();
    d.open_menu("Get JSON from files");
    d.files(vec![p.clone(), q.clone()]);
    assert_eq!(d.editor.tabs.len(), 1);
    assert_eq!(d.editor.doc().text(), "unchanged");
    d.click("Read JSON", Role::Button);
    d.settle();
    assert_eq!(d.editor.tabs.len(), 2);
    assert_eq!(d.editor.doc().text(), expected);
    assert_eq!(d.editor.doc().text().matches("\"z\":").count(), 2);
    assert!(d.editor.doc().text().contains("1.0e+999"));
    assert!(d.editor.doc().text().contains(r#""\u0061\/""#));
    assert_eq!(d.editor.tabs[0].doc.text(), "unchanged");
    assert_eq!(d.editor.modal, Modal::None);
    std::fs::write(&q, b"[1,]").unwrap();
    d.open_menu("Get JSON from files");
    d.files(vec![p, q]);
    d.click("Read JSON", Role::Button);
    d.settle();
    assert_eq!(d.editor.tabs.len(), 2);
    assert_eq!(d.editor.doc().text(), expected);
    assert!(d.editor.json_tools.status.contains("File 2"));
}
#[test]
fn actual_url_result_dialog_accepts_canned_lexical_shapes_only_on_open_and_discards_cancelled() {
    let mut d = Desktop::new();
    // The kernel separately tests its injected raw transport for these exact
    // single/multi shapes. Here no endpoint is contacted: inject completion at
    // the worker channel boundary, then drive the real opt-in Open action.
    for result in [
        "{\n  \"z\": -0,\n  \"z\": 6.0e+999,\n  \"s\": \"\\u0061\"\n}",
        "[\n  {\n    \"z\": -0,\n    \"z\": 6.0e+999\n  },\n  true\n]",
    ] {
        let before = d.editor.tabs.len();
        d.open_menu("Get JSON from a public HTTPS API");
        let (tx, rx) = mpsc::channel();
        d.editor.json_tools.fetch_job = Some(rx);
        d.editor.json_tools.discard_fetch = false;
        tx.send(Ok(result.to_owned())).unwrap();
        d.settle();
        assert_eq!(d.editor.tabs.len(), before);
        assert_eq!(d.editor.json_tools.fetched.as_deref(), Some(result));
        d.click("Open in new document", Role::Button);
        d.settle();
        assert_eq!(d.editor.tabs.len(), before + 1);
        assert_eq!(d.editor.doc().text(), result);
        assert_eq!(d.editor.tabs[0].doc.text(), "unchanged");
    }
    let before = d.editor.tabs.len();
    d.open_menu("Get JSON from a public HTTPS API");
    let (tx, rx) = mpsc::channel();
    d.editor.json_tools.fetch_job = Some(rx);
    d.editor.json_tools.discard_fetch = false;
    d.ctx.input.push_key(cpui::Key::Escape);
    d.settle();
    assert_eq!(d.editor.modal, Modal::None);
    assert!(d.editor.json_tools.discard_fetch);
    tx.send(Ok("123".into())).unwrap();
    d.open_menu("Get JSON from a public HTTPS API");
    assert!(d.editor.json_tools.fetched.is_none());
    assert_eq!(d.editor.tabs.len(), before);
    let (tx, rx) = mpsc::channel();
    d.editor.json_tools.fetch_job = Some(rx);
    d.editor.json_tools.discard_fetch = false;
    tx.send(Err("URL 2: Combined input exceeds 1 MiB".into()))
        .unwrap();
    d.settle();
    assert!(d.editor.json_tools.fetched.is_none());
    assert!(d.editor.json_tools.status.contains("Combined input"));
    assert_eq!(d.editor.tabs.len(), before);
}
